/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 3 Module P3.4 C++/Rust FFI bridge (Part 2 of 4):
// Replaces src/sksl/SkSLCompiler.cpp.
// All settings finalization, module mapping, optimization/finalization pass
// scheduling, and caret-underline error formatting execute in `#![forbid(unsafe_code)]`
// Rust crate `skia-rs-sksl-parser` (`compiler.rs`).

#include "src/sksl/SkSLCompiler.h"

#include "include/private/SkDebug.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "src/core/SkTraceEvent.h"
#include "src/sksl/SkSLAnalysis.h"
#include "src/sksl/SkSLBuiltinTypes.h"
#include "src/sksl/SkSLContext.h"
#include "src/sksl/SkSLDefines.h"
#include "src/sksl/SkSLInliner.h"
#include "src/sksl/SkSLModule.h"
#include "src/sksl/SkSLModuleLoader.h"
#include "src/sksl/SkSLParser.h"
#include "src/sksl/SkSLPool.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/analysis/SkSLProgramUsage.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLProgramElement.h"  // IWYU pragma: keep
#include "src/sksl/ir/SkSLSymbolTable.h"     // IWYU pragma: keep
#include "src/sksl/transform/SkSLTransform.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

namespace {

struct SkiaRsFinalizedSettings {
    int32_t inline_threshold;
    bool optimize;
    bool remove_dead_functions;
    bool remove_dead_variables;
    bool allow_narrowing_conversions;
};

// Enum & struct layout static_asserts
static_assert(static_cast<int>(SkSL::ProgramKind::kFragment) == 0);
static_assert(static_cast<int>(SkSL::ProgramKind::kVertex) == 1);
static_assert(static_cast<int>(SkSL::ProgramKind::kCompute) == 2);
static_assert(static_cast<int>(SkSL::ProgramKind::kGraphiteFragment) == 3);
static_assert(static_cast<int>(SkSL::ProgramKind::kGraphiteVertex) == 4);
static_assert(static_cast<int>(SkSL::ProgramKind::kRuntimeColorFilter) == 5);
static_assert(static_cast<int>(SkSL::ProgramKind::kRuntimeShader) == 6);
static_assert(static_cast<int>(SkSL::ProgramKind::kRuntimeBlender) == 7);
static_assert(static_cast<int>(SkSL::ProgramKind::kPrivateRuntimeColorFilter) == 8);
static_assert(static_cast<int>(SkSL::ProgramKind::kPrivateRuntimeShader) == 9);
static_assert(static_cast<int>(SkSL::ProgramKind::kPrivateRuntimeBlender) == 10);
static_assert(static_cast<int>(SkSL::ProgramKind::kMeshVertex) == 11);
static_assert(static_cast<int>(SkSL::ProgramKind::kMeshFragment) == 12);

static_assert(static_cast<int>(SkSL::Compiler::OverrideFlag::kDefault) == 0);
static_assert(static_cast<int>(SkSL::Compiler::OverrideFlag::kOff) == 1);
static_assert(static_cast<int>(SkSL::Compiler::OverrideFlag::kOn) == 2);

static_assert(static_cast<int>(SkSL::ModuleType::program) == 0);
static_assert(static_cast<int>(SkSL::ModuleType::unknown) == 1);

static_assert(SkSL::kDefaultInlineThreshold == 50);

static_assert(sizeof(SkiaRsFinalizedSettings) == 8);
static_assert(offsetof(SkiaRsFinalizedSettings, inline_threshold) == 0);
static_assert(offsetof(SkiaRsFinalizedSettings, optimize) == 4);
static_assert(offsetof(SkiaRsFinalizedSettings, remove_dead_functions) == 5);
static_assert(offsetof(SkiaRsFinalizedSettings, remove_dead_variables) == 6);
static_assert(offsetof(SkiaRsFinalizedSettings, allow_narrowing_conversions) == 7);

enum LoaderModuleKind : int32_t {
    kLoaderFragment = 0,
    kLoaderVertex = 1,
    kLoaderCompute = 2,
    kLoaderGraphiteFragment = 3,
    kLoaderGraphiteVertex = 4,
    kLoaderPrivateRTShader = 5,
    kLoaderPublic = 6,
};

enum CompilerPass : int32_t {
    kRunInlinerOnce = 1,
    kEliminateUnreachableCode = 2,
    kLoopEliminateDeadFunctions = 3,
    kLoopEliminateDeadLocalVariables = 4,
    kLoopEliminateDeadGlobalVariables = 5,
    kRenamePrivateSymbols = 6,
    kReplaceConstVarsWithLiterals = 7,
    kLoopEliminateDeadGlobalVariablesPrivateOnly = 8,
    kEliminateEmptyStatements = 9,
    kEliminateUnnecessaryBraces = 10,
    kReplaceSplatCastsWithSwizzles = 11,
    kFindAndDeclareBuiltinFunctions = 12,
    kFindAndDeclareBuiltinVariables = 13,
    kFindAndDeclareBuiltinStructs = 14,
    kDoFinalizationChecks = 15,
    kValidateIndexingForES2IfNoErrors = 16,
    kCheckProgramStructureIfNoErrors = 17,
};

using BytesCallback = void (*)(void* ctx, const uint8_t* ptr, size_t len);

extern "C" {

int32_t skia_rs_sksl_parser_compiler_module_for_program_kind(int8_t kind);

void skia_rs_sksl_parser_compiler_finalize_settings(SkiaRsFinalizedSettings* settings,
                                                    int8_t kind,
                                                    int32_t optimizer_override,
                                                    int32_t inliner_override);

size_t skia_rs_sksl_parser_compiler_program_optimize_plan(bool optimize,
                                                          bool has_errors,
                                                          bool optimize_size,
                                                          int32_t* out_passes,
                                                          size_t capacity);

size_t skia_rs_sksl_parser_compiler_module_minify_plan(int8_t kind,
                                                       bool shrink_symbols,
                                                       int32_t* out_passes,
                                                       size_t capacity);

size_t skia_rs_sksl_parser_compiler_program_finalize_plan(bool strict_es2_mode,
                                                          int32_t* out_passes,
                                                          size_t capacity);

void skia_rs_sksl_parser_compiler_format_error(const uint8_t* msg_ptr,
                                               size_t msg_len,
                                               const uint8_t* src_ptr,
                                               size_t src_len,
                                               bool has_source_ptr,
                                               bool pos_valid,
                                               int32_t start_offset,
                                               int32_t end_offset,
                                               BytesCallback cb,
                                               void* ctx);

void skia_rs_sksl_parser_compiler_format_error_count(int32_t count,
                                                     BytesCallback cb,
                                                     void* ctx);

}  // extern "C"

void append_bytes_cb(void* ctx, const uint8_t* ptr, size_t len) {
    if (ctx && ptr && len > 0) {
        auto* out = static_cast<std::string*>(ctx);
        out->append(reinterpret_cast<const char*>(ptr), len);
    }
}

class AutoProgramConfig {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    AutoProgramConfig(SkSL::Context& context, SkSL::ProgramConfig* config)
            : fContext(context)
            , fOldConfig(context.fConfig) {
        fContext.fConfig = config;
    }

    ~AutoProgramConfig() {
        fContext.fConfig = fOldConfig;
    }

    SkSL::Context& fContext;
    SkSL::ProgramConfig* fOldConfig;
};

}  // namespace

namespace SkSL {

Compiler::OverrideFlag Compiler::sOptimizer = OverrideFlag::kDefault;
Compiler::OverrideFlag Compiler::sInliner = OverrideFlag::kDefault;

Compiler::Compiler() : fErrorReporter(this) {
    fContext = std::make_shared<Context>(BuiltinTypes::Get(), fErrorReporter);
}

Compiler::~Compiler() {}

const Module* Compiler::moduleForProgramKind(ProgramKind kind) {
    auto m = ModuleLoader::Get();
    return this->moduleForProgramKind(kind, m);
}

const Module* Compiler::moduleForProgramKind(ProgramKind kind, ModuleLoader& m) {
    switch (skia_rs_sksl_parser_compiler_module_for_program_kind(static_cast<int8_t>(kind))) {
        case kLoaderFragment:         return m.loadFragmentModule(this);
        case kLoaderVertex:           return m.loadVertexModule(this);
        case kLoaderCompute:          return m.loadComputeModule(this);
        case kLoaderGraphiteFragment: return m.loadGraphiteFragmentModule(this);
        case kLoaderGraphiteVertex:   return m.loadGraphiteVertexModule(this);
        case kLoaderPrivateRTShader:  return m.loadPrivateRTShaderModule(this);
        case kLoaderPublic:           return m.loadPublicModule(this);
    }
    SkUNREACHABLE;
}

void Compiler::FinalizeSettings(ProgramSettings* settings, ProgramKind kind) {
    SkiaRsFinalizedSettings rs{};
    rs.inline_threshold = settings->fInlineThreshold;
    rs.optimize = settings->fOptimize;
    rs.remove_dead_functions = settings->fRemoveDeadFunctions;
    rs.remove_dead_variables = settings->fRemoveDeadVariables;
    rs.allow_narrowing_conversions = settings->fAllowNarrowingConversions;

    skia_rs_sksl_parser_compiler_finalize_settings(&rs,
                                                   static_cast<int8_t>(kind),
                                                   static_cast<int32_t>(sOptimizer),
                                                   static_cast<int32_t>(sInliner));

    settings->fInlineThreshold = rs.inline_threshold;
    settings->fOptimize = rs.optimize;
    settings->fRemoveDeadFunctions = rs.remove_dead_functions;
    settings->fRemoveDeadVariables = rs.remove_dead_variables;
    settings->fAllowNarrowingConversions = rs.allow_narrowing_conversions;
}

void Compiler::initializeContext(const SkSL::Module* module,
                                 ProgramKind kind,
                                 ProgramSettings settings,
                                 std::string_view source,
                                 ModuleType moduleType) {
    SkASSERT(!fPool);
    SkASSERT(!fConfig);
    SkASSERT(!fContext->fSymbolTable);
    SkASSERT(!fContext->fConfig);
    SkASSERT(!fContext->fModule);

    this->resetErrors();

    fConfig = std::make_unique<ProgramConfig>();
    fConfig->fModuleType = moduleType;
    fConfig->fSettings = settings;
    fConfig->fKind = kind;

    FinalizeSettings(&fConfig->fSettings, kind);

    if (settings.fUseMemoryPool) {
        fPool = Pool::Create();
        fPool->attachToThread();
    }

    fContext->fConfig = fConfig.get();
    fContext->fModule = module;
    fContext->fErrors->setSource(source);

    fGlobalSymbols = std::make_unique<SymbolTable>(module->fSymbols.get(),
                                                   moduleType != ModuleType::program);
    fGlobalSymbols->markModuleBoundary();
    fContext->fSymbolTable = fGlobalSymbols.get();
}

void Compiler::cleanupContext() {
    fContext->fConfig = nullptr;
    fContext->fModule = nullptr;
    fContext->fErrors->setSource(std::string_view());
    fContext->fSymbolTable = nullptr;

    fConfig = nullptr;
    fGlobalSymbols = nullptr;

    if (fPool) {
        fPool->detachFromThread();
        fPool = nullptr;
    }
}

std::unique_ptr<Module> Compiler::compileModule(ProgramKind kind,
                                                ModuleType moduleType,
                                                std::string moduleSource,
                                                const Module* parentModule,
                                                bool shouldInline) {
    SkASSERT(parentModule);
    SkASSERT(this->errorCount() == 0);

    auto sourcePtr = std::make_unique<std::string>(std::move(moduleSource));

    ProgramSettings settings;
    settings.fUseMemoryPool = false;
    this->initializeContext(parentModule, kind, settings, *sourcePtr, moduleType);

    std::unique_ptr<Module> module = SkSL::Parser(this, settings, kind, std::move(sourcePtr))
                                             .moduleInheritingFrom(parentModule);

    this->cleanupContext();

    if (this->errorCount() != 0) {
        SkDebugf("Unexpected errors compiling %s:\n\n%s\n",
                 ModuleTypeToString(moduleType),
                 this->errorText().c_str());
        return nullptr;
    }
    if (shouldInline) {
        this->optimizeModuleAfterLoading(kind, *module);
    }
    return module;
}

std::unique_ptr<Program> Compiler::convertProgram(ProgramKind kind,
                                                  std::string programSource,
                                                  const ProgramSettings& settings) {
    TRACE_EVENT0("skia.shaders", "SkSL::Compiler::convertProgram");

    auto sourcePtr = std::make_unique<std::string>(std::move(programSource));
    const SkSL::Module* module = this->moduleForProgramKind(kind);

    this->initializeContext(module, kind, settings, *sourcePtr, ModuleType::program);

    std::unique_ptr<Program> program = SkSL::Parser(this, settings, kind, std::move(sourcePtr))
                                               .programInheritingFrom(module);

    this->cleanupContext();
    return program;
}

std::unique_ptr<SkSL::Program> Compiler::releaseProgram(
        std::unique_ptr<std::string> source,
        std::vector<std::unique_ptr<SkSL::ProgramElement>> programElements) {
    Pool* pool = fPool.get();
    auto result = std::make_unique<SkSL::Program>(std::move(source),
                                                  std::move(fConfig),
                                                  fContext,
                                                  std::move(programElements),
                                                  std::move(fGlobalSymbols),
                                                  std::move(fPool));
    fContext->fSymbolTable = nullptr;

    bool success = this->finalize(*result) &&
                   this->optimize(*result);
    if (pool) {
        pool->detachFromThread();
    }
    return success ? std::move(result) : nullptr;
}

bool Compiler::optimizeModuleBeforeMinifying(ProgramKind kind, Module& module, bool shrinkSymbols) {
    SkASSERT(this->errorCount() == 0);

    auto m = SkSL::ModuleLoader::Get();

    ProgramConfig config;
    config.fModuleType = module.fModuleType;
    config.fKind = kind;
    AutoProgramConfig autoConfig(this->context(), &config);

    std::unique_ptr<ProgramUsage> usage = Analysis::GetUsage(module);

    int32_t passes[16];
    size_t count = skia_rs_sksl_parser_compiler_module_minify_plan(
            static_cast<int8_t>(kind), shrinkSymbols, passes, std::size(passes));
    for (size_t i = 0; i < count; ++i) {
        switch (passes[i]) {
            case kRenamePrivateSymbols:
                Transform::RenamePrivateSymbols(this->context(), module, usage.get(), kind);
                break;
            case kReplaceConstVarsWithLiterals:
                Transform::ReplaceConstVarsWithLiterals(module, usage.get());
                break;
            case kEliminateUnreachableCode:
                Transform::EliminateUnreachableCode(module, usage.get());
                break;
            case kLoopEliminateDeadFunctions:
                while (Transform::EliminateDeadFunctions(this->context(), module, usage.get())) {}
                break;
            case kLoopEliminateDeadLocalVariables:
                while (Transform::EliminateDeadLocalVariables(
                        this->context(), module, usage.get())) {}
                break;
            case kLoopEliminateDeadGlobalVariables:
                while (Transform::EliminateDeadGlobalVariables(
                        this->context(), module, usage.get(), /*onlyPrivateGlobals=*/false)) {}
                break;
            case kLoopEliminateDeadGlobalVariablesPrivateOnly:
                while (Transform::EliminateDeadGlobalVariables(
                        this->context(), module, usage.get(), /*onlyPrivateGlobals=*/true)) {}
                break;
            case kEliminateEmptyStatements:
                SkSL::Transform::EliminateEmptyStatements(module);
                break;
            case kEliminateUnnecessaryBraces:
                SkSL::Transform::EliminateUnnecessaryBraces(this->context(), module);
                break;
            case kReplaceSplatCastsWithSwizzles:
                SkSL::Transform::ReplaceSplatCastsWithSwizzles(this->context(), module);
                break;
            default:
                break;
        }
    }

    SkASSERT(*usage == *Analysis::GetUsage(module));
    return this->errorCount() == 0;
}

bool Compiler::optimizeModuleAfterLoading(ProgramKind kind, Module& module) {
    SkASSERT(this->errorCount() == 0);

#ifndef SK_ENABLE_OPTIMIZE_SIZE
    ProgramConfig config;
    config.fModuleType = module.fModuleType;
    config.fKind = kind;
    AutoProgramConfig autoConfig(this->context(), &config);

    std::unique_ptr<ProgramUsage> usage = Analysis::GetUsage(module);

    Inliner inliner(fContext.get());
    while (this->errorCount() == 0) {
        if (!this->runInliner(&inliner, module.fElements, module.fSymbols.get(), usage.get())) {
            break;
        }
    }
    SkASSERT(*usage == *Analysis::GetUsage(module));
#endif

    return this->errorCount() == 0;
}

bool Compiler::optimize(Program& program) {
    if (!program.fConfig->fSettings.fOptimize) {
        return true;
    }

    SkASSERT(!this->errorCount());
#ifdef SK_ENABLE_OPTIMIZE_SIZE
    constexpr bool kOptimizeSize = true;
#else
    constexpr bool kOptimizeSize = false;
#endif

    int32_t passes[8];
    size_t count = skia_rs_sksl_parser_compiler_program_optimize_plan(
            program.fConfig->fSettings.fOptimize,
            this->errorCount() != 0,
            kOptimizeSize,
            passes,
            std::size(passes));
    for (size_t i = 0; i < count; ++i) {
        switch (passes[i]) {
            case kRunInlinerOnce: {
#ifndef SK_ENABLE_OPTIMIZE_SIZE
                Inliner inliner(fContext.get());
                this->runInliner(&inliner, program.fOwnedElements, program.fSymbols.get(),
                                 program.fUsage.get());
#endif
                break;
            }
            case kEliminateUnreachableCode:
                Transform::EliminateUnreachableCode(program);
                break;
            case kLoopEliminateDeadFunctions:
                while (Transform::EliminateDeadFunctions(program)) {}
                break;
            case kLoopEliminateDeadLocalVariables:
                while (Transform::EliminateDeadLocalVariables(program)) {}
                break;
            case kLoopEliminateDeadGlobalVariables:
                while (Transform::EliminateDeadGlobalVariables(program)) {}
                break;
            default:
                break;
        }
    }

    if (count > 0) {
        SkASSERT(*program.usage() == *Analysis::GetUsage(program));
        SkDEBUGCODE(Analysis::CheckSymbolTableCorrectness(program));
    }

    return this->errorCount() == 0;
}

void Compiler::runInliner(Program& program) {
#ifndef SK_ENABLE_OPTIMIZE_SIZE
    AutoProgramConfig autoConfig(this->context(), program.fConfig.get());
    Inliner inliner(fContext.get());
    this->runInliner(&inliner, program.fOwnedElements, program.fSymbols.get(),
                     program.fUsage.get());
#endif
}

bool Compiler::runInliner(Inliner* inliner,
                          const std::vector<std::unique_ptr<ProgramElement>>& elements,
                          SymbolTable* symbols,
                          ProgramUsage* usage) {
#ifdef SK_ENABLE_OPTIMIZE_SIZE
    return true;
#else
    SkASSERT(!fContext->fSymbolTable);
    fContext->fSymbolTable = symbols;

    bool result = inliner->analyze(elements, symbols, usage);

    fContext->fSymbolTable = nullptr;
    return result;
#endif
}

bool Compiler::finalize(Program& program) {
    int32_t passes[8];
    size_t count = skia_rs_sksl_parser_compiler_program_finalize_plan(
            fContext->fConfig->strictES2Mode(), passes, std::size(passes));

    for (size_t i = 0; i < count; ++i) {
        switch (passes[i]) {
            case kFindAndDeclareBuiltinFunctions:
                Transform::FindAndDeclareBuiltinFunctions(program);
                break;
            case kFindAndDeclareBuiltinVariables:
                Transform::FindAndDeclareBuiltinVariables(program);
                break;
            case kFindAndDeclareBuiltinStructs:
                Transform::FindAndDeclareBuiltinStructs(program);
                break;
            case kDoFinalizationChecks:
                Analysis::DoFinalizationChecks(program);
                break;
            case kValidateIndexingForES2IfNoErrors:
                if (this->errorCount() == 0) {
                    for (const auto& pe : program.fOwnedElements) {
                        Analysis::ValidateIndexingForES2(*pe, this->errorReporter());
                    }
                }
                break;
            case kCheckProgramStructureIfNoErrors:
                if (this->errorCount() == 0) {
                    Analysis::CheckProgramStructure(program);
                    SkDEBUGCODE(Analysis::CheckSymbolTableCorrectness(program));
                }
                break;
            default:
                break;
        }
    }

    SkASSERT(*program.usage() == *Analysis::GetUsage(program));
    return this->errorCount() == 0;
}

void Compiler::handleError(std::string_view msg, Position pos) {
    std::string_view src = this->errorReporter().source();
    int32_t startOffset = pos.valid() ? pos.startOffset() : -1;
    int32_t endOffset = pos.valid() ? pos.endOffset() : -1;

    skia_rs_sksl_parser_compiler_format_error(
            reinterpret_cast<const uint8_t*>(msg.data()), msg.size(),
            reinterpret_cast<const uint8_t*>(src.data()), src.size(),
            src.data() != nullptr,
            pos.valid(),
            startOffset,
            endOffset,
            append_bytes_cb,
            &fErrorText);
}

std::string Compiler::errorText(bool showCount) {
    if (showCount) {
        this->writeErrorCount();
    }
    std::string result = fErrorText;
    this->resetErrors();
    return result;
}

void Compiler::writeErrorCount() {
    skia_rs_sksl_parser_compiler_format_error_count(
            this->errorCount(), append_bytes_cb, &fErrorText);
}

}  // namespace SkSL
