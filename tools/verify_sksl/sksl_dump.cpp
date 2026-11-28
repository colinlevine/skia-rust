// Differential SkSL compiler harness for Phase 3 verification (`P3.0`).
//
// Compiles every shader in `resources/sksl/` through SkSL's frontend and all 6 active
// codegen backends (GLSL, Metal, SPIR-V, WGSL, PipelineStage, RasterPipeline) plus
// IR description for runtime/mesh shaders, and writes deterministic
// `<rel_path>\t<backend>\t<ok|err>\t<bytes>\t<md5>` rows to an output TSV file.
// Linked against read-only `skia-baseline/out/Original/libskia.a` once to capture
// `baselines/phase3-sksl/sksl_hashes.tsv`, and against `skia-rewrite/out/Rust/libskia.a`
// (+ `libskia_rs_ffi.a`) on every Phase 3 verification run.

#include "include/core/SkStream.h"
#include "src/core/SkMD5.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLStringStream.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLCodeGenTypes.h"
#include "src/sksl/codegen/SkSLGLSLCodeGenerator.h"
#include "src/sksl/codegen/SkSLMetalCodeGenerator.h"
#include "src/sksl/codegen/SkSLPipelineStageCodeGenerator.h"
#include "src/sksl/codegen/SkSLRasterPipelineBuilder.h"
#include "src/sksl/codegen/SkSLRasterPipelineCodeGenerator.h"
#include "src/sksl/codegen/SkSLSPIRVCodeGenerator.h"
#include "src/sksl/codegen/SkSLWGSLCodeGenerator.h"
#include "src/sksl/ir/SkSLFunctionDeclaration.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/tracing/SkSLDebugTracePriv.h"
#include "src/utils/SkShaderUtils.h"

#include <algorithm>
#include <atomic>
#include <climits>
#include <cstdio>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <memory>
#include <optional>
#include <string>
#include <thread>
#include <vector>

namespace fs = std::filesystem;

namespace {

bool ends_with(const std::string& s, const char* suffix) {
    size_t slen = strlen(suffix);
    return s.size() >= slen && s.compare(s.size() - slen, slen, suffix) == 0;
}

bool consume_suffix(std::string* s, const char* suffix) {
    if (!ends_with(*s, suffix)) {
        return false;
    }
    s->resize(s->size() - strlen(suffix));
    return true;
}

std::string md5_hex(const void* data, size_t len) {
    SkMD5 md5;
    if (len > 0) {
        md5.write(data, len);
    }
    SkMD5::Digest d = md5.finish();
    SkString hex = d.toLowercaseHexString();
    return std::string(hex.c_str(), hex.size());
}

std::unique_ptr<SkWStream> as_wstream(SkSL::OutputStream& out) {
    class Adapter final : public SkWStream {
    public:
        explicit Adapter(SkSL::OutputStream& o) : fOut(o) {}
        bool write(const void* buf, size_t size) override {
            fOut.write(buf, size);
            fWritten += size;
            return true;
        }
        void flush() override {}
        size_t bytesWritten() const override { return fWritten; }

    private:
        SkSL::OutputStream& fOut;
        size_t fWritten = 0;
    };
    return std::make_unique<Adapter>(out);
}

// Mirrors `ShaderCapsTestFactory` in `tools/skslc/Main.cpp` so all `/*#pragma settings*/`
// workaround/caps tests exercise their exact ShaderCaps configuration.
class ShaderCapsTestFactory : public SkSL::ShaderCapsFactory {
public:
    static const SkSL::ShaderCaps* CannotUseFractForNegativeValues() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fCanUseFractForNegativeValues = false;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* CannotUseFragCoord() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fCanUseFragCoord = false;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* CannotUseMinAndAbsTogether() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fCanUseMinAndAbsTogether = false;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* CannotUseVoidInSequenceExpressions() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fCanUseVoidInSequenceExpressions = false;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* DualSourceBlending() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fDualSourceBlendingSupport = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* SubgroupSupport() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fSubgroupSupport = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* FramebufferFetchSupport() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fFBFetchSupport = true;
            caps->fFBFetchColorName = "FramebufferFragColor";
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* MustDeclareFragmentFrontFacing() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fMustDeclareFragmentFrontFacing = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* MustForceNegatedAtanParamToFloat() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fMustForceNegatedAtanParamToFloat = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* MustForceNegatedLdexpParamToMultiply() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fMustForceNegatedLdexpParamToMultiply = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* MustGuardDivisionEvenAfterExplicitZeroCheck() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fMustGuardDivisionEvenAfterExplicitZeroCheck = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* NoBuiltinDeterminantSupport() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fBuiltinDeterminantSupport = false;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* NoBuiltinFMASupport() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fBuiltinFMASupport = false;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* NoExternalTextureSupport() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fExternalTextureSupport = false;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* RewriteMatrixComparisons() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fRewriteMatrixComparisons = true;
            caps->fUsesPrecisionModifiers = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* RewriteMatrixVectorMultiply() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fRewriteMatrixVectorMultiply = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* RewriteSwitchStatements() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fRewriteSwitchStatements = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* SampleMaskSupport() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fShaderDerivativeSupport = true;
            caps->fSampleMaskSupport = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* ShaderDerivativeExtensionString() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fShaderDerivativeSupport = true;
            caps->fShaderDerivativeExtensionString = "GL_OES_standard_derivatives";
            caps->fUsesPrecisionModifiers = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* SubgroupMaximalReconvergence() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fSubgroupSupport = true;
            caps->fSubgroupMaximalReconvergence = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* UsesPrecisionModifiers() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 400";
            caps->fUsesPrecisionModifiers = true;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* Version110() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 110";
            caps->fGLSLGeneration = SkSL::GLSLGeneration::k110;
            return caps.release();
        }();
        return sCaps;
    }
    static const SkSL::ShaderCaps* Version450Core() {
        static const SkSL::ShaderCaps* sCaps = [] {
            auto caps = MakeShaderCaps();
            caps->fVersionDeclString = "#version 450 core";
            return caps.release();
        }();
        return sCaps;
    }
};

class StageCallbacks final : public SkSL::PipelineStage::Callbacks {
public:
    std::string getMangledName(const char* name) override { return std::string(name) + "_0"; }
    std::string declareUniform(const SkSL::VarDeclaration* decl) override {
        fOutput += decl->description();
        return std::string(decl->var()->name());
    }
    void defineFunction(const char* decl, const char* body, bool) override {
        fOutput += std::string(decl) + '{' + body + '}';
    }
    void declareFunction(const char* decl) override { fOutput += decl; }
    void defineStruct(const char* definition) override { fOutput += definition; }
    void declareGlobal(const char* declaration) override { fOutput += declaration; }
    std::string sampleShader(int index, std::string coords) override {
        return "child_" + std::to_string(index) + ".eval(" + coords + ')';
    }
    std::string sampleColorFilter(int index, std::string color) override {
        return "child_" + std::to_string(index) + ".eval(" + color + ')';
    }
    std::string sampleBlender(int index, std::string src, std::string dst) override {
        return "child_" + std::to_string(index) + ".eval(" + src + ", " + dst + ')';
    }
    std::string toLinearSrgb(std::string color) override {
        return "toLinearSrgb(" + color + ')';
    }
    std::string fromLinearSrgb(std::string color) override {
        return "fromLinearSrgb(" + color + ')';
    }
    std::string fOutput;
};

std::optional<SkSL::ProgramKind> kind_for_path(const std::string& p) {
    if (ends_with(p, ".vert")) return SkSL::ProgramKind::kVertex;
    if (ends_with(p, ".frag") || ends_with(p, ".sksl")) return SkSL::ProgramKind::kFragment;
    if (ends_with(p, ".mvert")) return SkSL::ProgramKind::kMeshVertex;
    if (ends_with(p, ".mfrag")) return SkSL::ProgramKind::kMeshFragment;
    if (ends_with(p, ".compute")) return SkSL::ProgramKind::kCompute;
    if (ends_with(p, ".rtb")) return SkSL::ProgramKind::kRuntimeBlender;
    if (ends_with(p, ".rtcf")) return SkSL::ProgramKind::kRuntimeColorFilter;
    if (ends_with(p, ".rts")) return SkSL::ProgramKind::kRuntimeShader;
    if (ends_with(p, ".privrts")) return SkSL::ProgramKind::kPrivateRuntimeShader;
    return std::nullopt;
}

void apply_pragma_settings(const std::string& text,
                           SkSL::ProgramSettings* settings,
                           const SkSL::ShaderCaps** caps,
                           bool* wantDebugTrace) {
    using Factory = ShaderCapsTestFactory;
    static constexpr char kPragma[] = "/*#pragma settings ";
    const char* p = strstr(text.c_str(), kPragma);
    if (!p) return;
    p += strlen(kPragma) - 1;
    const char* end = strstr(p, "*/");
    if (!end) return;
    std::string s(p, static_cast<size_t>(end - p));
    while (!s.empty()) {
        size_t before = s.size();
        if (consume_suffix(&s, " CannotUseFractForNegativeValues")) *caps = Factory::CannotUseFractForNegativeValues();
        if (consume_suffix(&s, " CannotUseFragCoord")) *caps = Factory::CannotUseFragCoord();
        if (consume_suffix(&s, " CannotUseMinAndAbsTogether")) *caps = Factory::CannotUseMinAndAbsTogether();
        if (consume_suffix(&s, " CannotUseVoidInSequenceExpressions")) *caps = Factory::CannotUseVoidInSequenceExpressions();
        if (consume_suffix(&s, " DualSourceBlending")) *caps = Factory::DualSourceBlending();
        if (consume_suffix(&s, " Default")) *caps = Factory::Default();
        if (consume_suffix(&s, " FramebufferFetchSupport")) *caps = Factory::FramebufferFetchSupport();
        if (consume_suffix(&s, " MustGuardDivisionEvenAfterExplicitZeroCheck")) *caps = Factory::MustGuardDivisionEvenAfterExplicitZeroCheck();
        if (consume_suffix(&s, " MustDeclareFragmentFrontFacing")) *caps = Factory::MustDeclareFragmentFrontFacing();
        if (consume_suffix(&s, " MustForceNegatedAtanParamToFloat")) *caps = Factory::MustForceNegatedAtanParamToFloat();
        if (consume_suffix(&s, " MustForceNegatedLdexpParamToMultiply")) *caps = Factory::MustForceNegatedLdexpParamToMultiply();
        if (consume_suffix(&s, " NoBuiltinDeterminantSupport")) *caps = Factory::NoBuiltinDeterminantSupport();
        if (consume_suffix(&s, " NoBuiltinFMASupport")) *caps = Factory::NoBuiltinFMASupport();
        if (consume_suffix(&s, " NoExternalTextureSupport")) *caps = Factory::NoExternalTextureSupport();
        if (consume_suffix(&s, " RewriteSwitchStatements")) *caps = Factory::RewriteSwitchStatements();
        if (consume_suffix(&s, " RewriteMatrixVectorMultiply")) *caps = Factory::RewriteMatrixVectorMultiply();
        if (consume_suffix(&s, " RewriteMatrixComparisons")) *caps = Factory::RewriteMatrixComparisons();
        if (consume_suffix(&s, " SampleMaskSupport")) *caps = Factory::SampleMaskSupport();
        if (consume_suffix(&s, " ShaderDerivativeExtensionString")) *caps = Factory::ShaderDerivativeExtensionString();
        if (consume_suffix(&s, " SubgroupMaximalReconvergence")) *caps = Factory::SubgroupMaximalReconvergence();
        if (consume_suffix(&s, " SubgroupSupport")) *caps = Factory::SubgroupSupport();
        if (consume_suffix(&s, " UsesPrecisionModifiers")) *caps = Factory::UsesPrecisionModifiers();
        if (consume_suffix(&s, " Version110")) *caps = Factory::Version110();
        if (consume_suffix(&s, " Version450Core")) *caps = Factory::Version450Core();
        if (consume_suffix(&s, " AllowNarrowingConversions")) settings->fAllowNarrowingConversions = true;
        if (consume_suffix(&s, " ForceHighPrecision")) settings->fForceHighPrecision = true;
        if (consume_suffix(&s, " NoInline")) settings->fInlineThreshold = 0;
        if (consume_suffix(&s, " NoOptimize")) {
            settings->fOptimize = false;
            settings->fInlineThreshold = 0;
        }
        if (consume_suffix(&s, " NoRTFlip")) settings->fForceNoRTFlip = true;
        if (consume_suffix(&s, " InlineThresholdMax")) settings->fInlineThreshold = INT_MAX;
        if (consume_suffix(&s, " Sharpen")) settings->fSharpenTextures = true;
        if (consume_suffix(&s, " DebugTrace")) {
            settings->fOptimize = false;
            *wantDebugTrace = true;
        }
        if (s.size() == before) {
            size_t sp = s.rfind(' ');
            if (sp == std::string::npos) break;
            s.resize(sp);
        }
    }
}

struct Row {
    std::string rel;
    std::string backend;
    bool ok;
    size_t bytes;
    std::string md5;
};

Row make_row(const std::string& rel, const char* backend, bool ok, const void* data, size_t len) {
    return Row{rel, backend, ok, len, md5_hex(data, len)};
}

std::vector<Row> process_shader(const fs::path& root, const fs::path& full) {
    std::vector<Row> rows;
    std::string rel = fs::relative(full, root).generic_string();
    auto kindOpt = kind_for_path(rel);
    if (!kindOpt.has_value()) {
        return rows;
    }
    SkSL::ProgramKind kind = *kindOpt;

    std::ifstream in(full, std::ios::binary);
    std::string text((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());

    SkSL::ProgramSettings baseSettings;
    const SkSL::ShaderCaps* caps = SkSL::ShaderCapsFactory::Standalone();
    bool wantDebugTrace = false;
    apply_pragma_settings(text, &baseSettings, &caps, &wantDebugTrace);
    baseSettings.fRTFlipOffset = 16384;
    baseSettings.fRTFlipSet = 0;
    baseSettings.fRTFlipBinding = 0;

    const bool isGpuKind = (kind == SkSL::ProgramKind::kVertex ||
                            kind == SkSL::ProgramKind::kFragment ||
                            kind == SkSL::ProgramKind::kCompute);
    const bool isRuntimeKind = (kind == SkSL::ProgramKind::kRuntimeShader ||
                                kind == SkSL::ProgramKind::kPrivateRuntimeShader ||
                                kind == SkSL::ProgramKind::kRuntimeColorFilter ||
                                kind == SkSL::ProgramKind::kRuntimeBlender);
    const bool isMeshKind = (kind == SkSL::ProgramKind::kMeshVertex ||
                             kind == SkSL::ProgramKind::kMeshFragment);

    if (isGpuKind) {
        // 1. GLSL
        {
            SkSL::Compiler compiler;
            auto prog = compiler.convertProgram(kind, text, baseSettings);
            SkSL::StringStream out;
            if (prog && SkSL::ToGLSL(*prog, caps, out, SkSL::PrettyPrint::kYes)) {
                const std::string& s = out.str();
                rows.push_back(make_row(rel, "glsl", true, s.data(), s.size()));
            } else {
                std::string err = compiler.errorText();
                rows.push_back(make_row(rel, "glsl", false, err.data(), err.size()));
            }
        }

        // 2. Metal
        {
            SkSL::Compiler compiler;
            auto prog = compiler.convertProgram(kind, text, baseSettings);
            SkSL::StringStream out;
            if (prog && SkSL::ToMetal(*prog, caps, out, SkSL::PrettyPrint::kYes)) {
                const std::string& s = out.str();
                rows.push_back(make_row(rel, "metal", true, s.data(), s.size()));
            } else {
                std::string err = compiler.errorText();
                rows.push_back(make_row(rel, "metal", false, err.data(), err.size()));
            }
        }

        // 3. SPIR-V (binary words)
        {
            SkSL::Compiler compiler;
            auto prog = compiler.convertProgram(kind, text, baseSettings);
            std::vector<uint32_t> spirv;
            if (prog && SkSL::ToSPIRV(*prog, caps, &spirv, nullptr)) {
                rows.push_back(make_row(rel, "spirv", true, spirv.data(), spirv.size() * sizeof(uint32_t)));
            } else {
                std::string err = compiler.errorText();
                rows.push_back(make_row(rel, "spirv", false, err.data(), err.size()));
            }
        }

        // 4. WGSL
        {
            SkSL::Compiler compiler;
            SkSL::ProgramSettings wgslSettings = baseSettings;
            wgslSettings.fForceNoRTFlip = true;
            auto prog = compiler.convertProgram(kind, text, wgslSettings);
            SkSL::StringStream out;
            if (prog && SkSL::ToWGSL(*prog, caps, out, SkSL::PrettyPrint::kYes,
                                     SkSL::IncludeSyntheticCode::kYes, nullptr)) {
                const std::string& s = out.str();
                rows.push_back(make_row(rel, "wgsl", true, s.data(), s.size()));
            } else {
                std::string err = compiler.errorText();
                rows.push_back(make_row(rel, "wgsl", false, err.data(), err.size()));
            }
        }
    }

    // 5. PipelineStage (for runtime shaders / color filters / blenders)
    if (isRuntimeKind) {
        SkSL::Compiler compiler;
        auto prog = compiler.convertProgram(kind, text, baseSettings);
        if (prog) {
            StageCallbacks cb;
            SkSL::PipelineStage::ConvertProgram(*prog, "_coords", "_inColor", "_canvasColor", &cb);
            std::string pretty = SkShaderUtils::PrettyPrint(cb.fOutput);
            rows.push_back(make_row(rel, "stage", true, pretty.data(), pretty.size()));
        } else {
            std::string err = compiler.errorText();
            rows.push_back(make_row(rel, "stage", false, err.data(), err.size()));
        }
    }

    // 6. RasterPipeline (for runtime shaders/filters/blenders & .sksl/.frag as private runtime shader)
    if (isRuntimeKind || kind == SkSL::ProgramKind::kFragment) {
        SkSL::Compiler compiler;
        SkSL::ProgramKind rpKind =
                (kind == SkSL::ProgramKind::kFragment) ? SkSL::ProgramKind::kPrivateRuntimeShader : kind;
        SkSL::ProgramSettings rpSettings = baseSettings;
        rpSettings.fMaxVersionAllowed = SkSL::Version::k300;
        auto prog = compiler.convertProgram(rpKind, text, rpSettings);
        if (prog) {
            const SkSL::FunctionDeclaration* mainFn = prog->getFunction("main");
            if (mainFn && mainFn->definition()) {
                SkSL::DebugTracePriv trace;
                auto rp = SkSL::MakeRasterPipelineProgram(*prog, *mainFn->definition(), &trace, wantDebugTrace);
                if (rp) {
                    SkSL::StringStream out;
                    rp->dump(as_wstream(out).get(), /*writeInstructionCount=*/true);
                    const std::string& s = out.str();
                    rows.push_back(make_row(rel, "skrp", true, s.data(), s.size()));
                } else {
                    static const char kUnsup[] = "unsupported";
                    rows.push_back(make_row(rel, "skrp", false, kUnsup, sizeof(kUnsup) - 1));
                }
            } else {
                static const char kNoMain[] = "no-main";
                rows.push_back(make_row(rel, "skrp", false, kNoMain, sizeof(kNoMain) - 1));
            }
        } else {
            std::string err = compiler.errorText();
            rows.push_back(make_row(rel, "skrp", false, err.data(), err.size()));
        }
    }

    // 7. Frontend IR dump for mesh shaders (which don't target GPU/stage/skrp standalone backends)
    if (isMeshKind) {
        SkSL::Compiler compiler;
        auto prog = compiler.convertProgram(kind, text, baseSettings);
        if (prog) {
            std::string desc = prog->description();
            rows.push_back(make_row(rel, "ir", true, desc.data(), desc.size()));
        } else {
            std::string err = compiler.errorText();
            rows.push_back(make_row(rel, "ir", false, err.data(), err.size()));
        }
    }

    return rows;
}

}  // namespace

int main(int argc, char** argv) {
    if (argc < 3) {
        fprintf(stderr, "Usage: sksl_dump <resources/sksl dir> <output.tsv>\n");
        return 2;
    }
    fs::path root(argv[1]);
    fs::path outPath(argv[2]);

    std::vector<fs::path> files;
    for (const auto& entry : fs::recursive_directory_iterator(root)) {
        if (!entry.is_regular_file()) continue;
        std::string rel = fs::relative(entry.path(), root).generic_string();
        if (kind_for_path(rel).has_value()) {
            files.push_back(entry.path());
        }
    }
    std::sort(files.begin(), files.end());

    // Pre-warm SkSL::ModuleLoader once on main thread before fanning out.
    {
        SkSL::Compiler warmup;
        (void)warmup;
    }

    const size_t numThreads = std::max<size_t>(1, std::min<size_t>(std::thread::hardware_concurrency(), 16));
    std::vector<std::vector<Row>> perFile(files.size());
    std::atomic<size_t> nextIdx{0};

    std::vector<std::thread> workers;
    workers.reserve(numThreads);
    for (size_t t = 0; t < numThreads; ++t) {
        workers.emplace_back([&]() {
            for (;;) {
                size_t i = nextIdx.fetch_add(1);
                if (i >= files.size()) break;
                perFile[i] = process_shader(root, files[i]);
            }
        });
    }
    for (auto& w : workers) {
        w.join();
    }

    FILE* fp = fopen(outPath.c_str(), "wb");
    if (!fp) {
        fprintf(stderr, "Failed to open %s for writing\n", outPath.c_str());
        return 1;
    }
    size_t totalRows = 0;
    size_t okRows = 0;
    for (const auto& vec : perFile) {
        for (const auto& r : vec) {
            fprintf(fp, "%s\t%s\t%s\t%zu\t%s\n",
                    r.rel.c_str(),
                    r.backend.c_str(),
                    r.ok ? "ok" : "err",
                    r.bytes,
                    r.md5.c_str());
            totalRows++;
            if (r.ok) okRows++;
        }
    }
    fclose(fp);
    printf("sksl_dump: %zu shaders -> %zu rows (%zu ok, %zu err) written to %s\n",
           files.size(), totalRows, okRows, totalRows - okRows, outPath.c_str());
    return 0;
}
