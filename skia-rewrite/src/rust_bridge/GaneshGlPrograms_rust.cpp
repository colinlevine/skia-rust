/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for Ganesh GL Programs & Builders (`skia-rs-ganesh-gl-gpu` + direct GL procs).

#include "include/core/SkData.h"
#include "include/core/SkFourByteTag.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkAutoLocaleSetter.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkLRUCache.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkWriteBuffer.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrPersistentCacheUtils.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrThreadSafePipelineBuilder.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/gl/GrGLCaps.h"
#include "src/gpu/ganesh/gl/GrGLDefines.h"
#include "src/gpu/ganesh/gl/GrGLGpu.h"
#include "src/gpu/ganesh/gl/GrGLProgram.h"
#include "src/gpu/ganesh/gl/GrGLProgramDataManager.h"
#include "src/gpu/ganesh/gl/GrGLTexture.h"
#include "src/gpu/ganesh/gl/GrGLUniformHandler.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"
#include "src/gpu/ganesh/gl/builders/GrGLProgramBuilder.h"
#include "src/gpu/ganesh/gl/builders/GrGLShaderStringBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_gl_gpu.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLString.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/utils/SkShaderUtils.h"

#include <array>
#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <utility>

class GrTexture;

// ============================================================================
// 1. GrGLGpuProgramCache
// ============================================================================

struct GrGLGpu::ProgramCache::Entry {
    Entry(sk_sp<GrGLProgram> program) : fProgram(std::move(program)) {}
    Entry(const GrGLPrecompiledProgram& precompiledProgram)
            : fPrecompiledProgram(precompiledProgram) {}
    sk_sp<GrGLProgram> fProgram;
    GrGLPrecompiledProgram fPrecompiledProgram;
};

GrGLGpu::ProgramCache::ProgramCache(int runtimeProgramCacheSize) : fMap(runtimeProgramCacheSize) {}
GrGLGpu::ProgramCache::~ProgramCache() = default;

void GrGLGpu::ProgramCache::abandon() {
    fMap.foreach([](const GrProgramDesc*, std::unique_ptr<Entry>* e) {
        if ((*e)->fProgram) {
            (*e)->fProgram->abandon();
        }
    });
    this->reset();
}

void GrGLGpu::ProgramCache::reset() { fMap.reset(); }

sk_sp<GrGLProgram> GrGLGpu::ProgramCache::findOrCreateProgram(GrDirectContext* dContext,
                                                              const GrProgramInfo& programInfo) {
    const GrCaps* caps = dContext->priv().caps();
    GrProgramDesc desc = caps->makeDesc(/*renderTarget=*/nullptr, programInfo);
    if (!desc.isValid()) {
        GrCapsDebugf(caps, "Failed to gl program descriptor!\n");
        return nullptr;
    }
    Stats::ProgramCacheResult stat;
    sk_sp<GrGLProgram> tmp = this->findOrCreateProgramImpl(dContext, desc, programInfo, &stat);
    if (!tmp) {
        fStats.incNumInlineCompilationFailures();
    } else {
        fStats.incNumInlineProgramCacheResult(stat);
    }
    return tmp;
}

sk_sp<GrGLProgram> GrGLGpu::ProgramCache::findOrCreateProgram(GrDirectContext* dContext,
                                                              const GrProgramDesc& desc,
                                                              const GrProgramInfo& programInfo,
                                                              Stats::ProgramCacheResult* stat) {
    sk_sp<GrGLProgram> tmp = this->findOrCreateProgramImpl(dContext, desc, programInfo, stat);
    if (!tmp) {
        fStats.incNumPreCompilationFailures();
    } else {
        fStats.incNumPreProgramCacheResult(*stat);
    }
    return tmp;
}

sk_sp<GrGLProgram> GrGLGpu::ProgramCache::findOrCreateProgramImpl(GrDirectContext* dContext,
                                                                  const GrProgramDesc& desc,
                                                                  const GrProgramInfo& programInfo,
                                                                  Stats::ProgramCacheResult* stat) {
    *stat = Stats::ProgramCacheResult::kHit;
    std::unique_ptr<Entry>* entry = fMap.find(desc);
    uint32_t action = skia_rs_ganesh_gl_gpu_plan_program_cache_lookup(
            entry != nullptr, entry && (*entry)->fProgram != nullptr);
    if (action == 1) {
        const GrGLPrecompiledProgram* pre = &((*entry)->fPrecompiledProgram);
        SkASSERT(pre->fProgramID != 0);
        (*entry)->fProgram = GrGLProgramBuilder::CreateProgram(dContext, desc, programInfo, pre);
        if (!(*entry)->fProgram) {
            SkDEBUGFAIL("Couldn't create program from precompiled program");
            fStats.incNumCompilationFailures();
            return nullptr;
        }
        fStats.incNumPartialCompilationSuccesses();
        *stat = Stats::ProgramCacheResult::kPartial;
    } else if (action == 2) {
        sk_sp<GrGLProgram> program = GrGLProgramBuilder::CreateProgram(dContext, desc, programInfo);
        if (!program) {
            fStats.incNumCompilationFailures();
            return nullptr;
        }
        fStats.incNumCompilationSuccesses();
        entry = fMap.insert(desc, std::make_unique<Entry>(std::move(program)));
        *stat = Stats::ProgramCacheResult::kMiss;
    }
    return (*entry)->fProgram;
}

bool GrGLGpu::ProgramCache::precompileShader(GrDirectContext* dContext,
                                             const SkData& key,
                                             const SkData& data) {
    GrProgramDesc desc;
    if (!GrProgramDesc::BuildFromData(&desc, key.data(), key.size())) {
        return false;
    }
    if (fMap.find(desc)) {
        return true;
    }
    GrGLPrecompiledProgram precompiled;
    if (!GrGLProgramBuilder::PrecompileProgram(dContext, &precompiled, data)) {
        return false;
    }
    fMap.insert(desc, std::make_unique<Entry>(precompiled));
    return true;
}

// ============================================================================
// 2. GrGLProgram
// ============================================================================

sk_sp<GrGLProgram> GrGLProgram::Make(
        GrGLGpu* gpu, const GrGLSLBuiltinUniformHandles& builtinUniforms, GrGLuint programID,
        const UniformInfoArray& uniforms, const UniformInfoArray& textureSamplers,
        std::unique_ptr<GrGeometryProcessor::ProgramImpl> gpImpl,
        std::unique_ptr<GrXferProcessor::ProgramImpl> xpImpl,
        std::vector<std::unique_ptr<GrFragmentProcessor::ProgramImpl>> fpImpls,
        std::unique_ptr<Attribute[]> attributes, int vertexAttributeCnt, int instanceAttributeCnt,
        int vertexStride, int instanceStride) {
    sk_sp<GrGLProgram> program(new GrGLProgram(
            gpu, builtinUniforms, programID, uniforms, textureSamplers, std::move(gpImpl),
            std::move(xpImpl), std::move(fpImpls), std::move(attributes), vertexAttributeCnt,
            instanceAttributeCnt, vertexStride, instanceStride));
    gpu->flushProgram(program);
    program->fProgramDataManager.setSamplerUniforms(textureSamplers, 0);
    return program;
}

GrGLProgram::GrGLProgram(
        GrGLGpu* gpu, const GrGLSLBuiltinUniformHandles& builtinUniforms, GrGLuint programID,
        const UniformInfoArray& uniforms, const UniformInfoArray& textureSamplers,
        std::unique_ptr<GrGeometryProcessor::ProgramImpl> gpImpl,
        std::unique_ptr<GrXferProcessor::ProgramImpl> xpImpl,
        std::vector<std::unique_ptr<GrFragmentProcessor::ProgramImpl>> fpImpls,
        std::unique_ptr<Attribute[]> attributes, int vertexAttributeCnt, int instanceAttributeCnt,
        int vertexStride, int instanceStride)
        : fBuiltinUniformHandles(builtinUniforms)
        , fProgramID(programID)
        , fGPImpl(std::move(gpImpl))
        , fXPImpl(std::move(xpImpl))
        , fFPImpls(std::move(fpImpls))
        , fAttributes(std::move(attributes))
        , fVertexAttributeCnt(vertexAttributeCnt)
        , fInstanceAttributeCnt(instanceAttributeCnt)
        , fVertexStride(vertexStride)
        , fInstanceStride(instanceStride)
        , fGpu(gpu)
        , fProgramDataManager(gpu, uniforms)
        , fNumTextureSamplers(textureSamplers.count()) {}

GrGLProgram::~GrGLProgram() {
    if (fProgramID) {
        skia_rs_gl_program_delete(fGpu->rustGl(), fProgramID);
    }
}

void GrGLProgram::abandon() { fProgramID = 0; }

void GrGLProgram::updateUniforms(const GrRenderTarget* renderTarget,
                                 const GrProgramInfo& programInfo) {
    this->setRenderTargetState(renderTarget, programInfo.origin(), programInfo.geomProc());
    fGPImpl->setData(fProgramDataManager, *fGpu->caps()->shaderCaps(), programInfo.geomProc());
    for (int i = 0; i < programInfo.pipeline().numFragmentProcessors(); ++i) {
        const auto& fp = programInfo.pipeline().getFragmentProcessor(i);
        fp.visitWithImpls(
                [&](const GrFragmentProcessor& p, GrFragmentProcessor::ProgramImpl& impl) {
                    impl.setData(fProgramDataManager, p);
                },
                *fFPImpls[i]);
    }
    programInfo.pipeline().setDstTextureUniforms(fProgramDataManager, &fBuiltinUniformHandles);
    fXPImpl->setData(fProgramDataManager, programInfo.pipeline().getXferProcessor());
}

void GrGLProgram::bindTextures(const GrGeometryProcessor& geomProc,
                               const GrSurfaceProxy* const geomProcTextures[],
                               const GrPipeline& pipeline) {
    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        SkASSERT(geomProcTextures[i]->asTextureProxy());
        fGpu->bindTexture(i, geomProc.textureSampler(i).samplerState(),
                          geomProc.textureSampler(i).swizzle(),
                          static_cast<GrGLTexture*>(geomProcTextures[i]->peekTexture()));
    }
    int next = geomProc.numTextureSamplers();
    if (GrTexture* dstTexture = pipeline.peekDstTexture()) {
        fGpu->bindTexture(next++, GrSamplerState::Filter::kNearest,
                          pipeline.dstProxyView().swizzle(),
                          static_cast<GrGLTexture*>(dstTexture));
    }
    pipeline.visitTextureEffects([&](const GrTextureEffect& te) {
        fGpu->bindTexture(next++, te.samplerState(), te.view().swizzle(),
                          static_cast<GrGLTexture*>(te.texture()));
    });
    SkASSERT(next == fNumTextureSamplers);
}

void GrGLProgram::setRenderTargetState(const GrRenderTarget* rt, GrSurfaceOrigin origin,
                                       const GrGeometryProcessor&) {
    SkISize dims = rt->dimensions();
    auto plan = skia_rs_ganesh_gl_gpu_plan_rt_state_update(
            static_cast<int32_t>(fRenderTargetState.fRenderTargetOrigin),
            fRenderTargetState.fRenderTargetSize.width(),
            fRenderTargetState.fRenderTargetSize.height(),
            static_cast<int32_t>(origin), dims.width(), dims.height());
    if (plan.dirty) {
        fRenderTargetState.fRenderTargetSize = dims;
        fRenderTargetState.fRenderTargetOrigin = origin;
        fProgramDataManager.set4fv(fBuiltinUniformHandles.fRTAdjustmentUni, 1, plan.rt_adjust);
        if (fBuiltinUniformHandles.fRTFlipUni.isValid()) {
            fProgramDataManager.set2fv(fBuiltinUniformHandles.fRTFlipUni, 1, plan.rt_flip);
        }
    }
}

// ============================================================================
// 3. GrGLProgramDataManager (Direct Rust GL Uniform Dispatch)
// ============================================================================

#define ASSERT_UNI_ARRAY(UNI, COUNT) \
    SkASSERT((COUNT) > 0 &&          \
             ((COUNT) <= (UNI).fArrayCount || \
              (1 == (COUNT) && GrShaderVar::kNonArray == (UNI).fArrayCount)))

GrGLProgramDataManager::GrGLProgramDataManager(GrGLGpu* gpu, const UniformInfoArray& uniforms)
        : fGpu(gpu) {
    fUniforms.push_back_n(uniforms.count());
    int i = 0;
    for (const GLUniformInfo& bu : uniforms.items()) {
        Uniform& u = fUniforms[i++];
        SkASSERT(GrShaderVar::kNonArray == bu.fVariable.getArrayCount() ||
                 bu.fVariable.getArrayCount() > 0);
        SkDEBUGCODE(u.fArrayCount = bu.fVariable.getArrayCount();
                    u.fType = bu.fVariable.getType();)
        u.fLocation = bu.fLocation;
    }
}

void GrGLProgramDataManager::setSamplerUniforms(const UniformInfoArray& samplers,
                                                int startUnit) const {
    int i = 0;
    for (const GLUniformInfo& s : samplers.items()) {
        SkASSERT(s.fVisibility);
        skia_rs_gl_set_uniform_i(fGpu->rustGl(), s.fLocation, 1, i + startUnit, 0, 0, 0);
        ++i;
    }
}

#define DEF_UNI_I(N, T1, T2, ARGS, CALL)                                                  \
    void GrGLProgramDataManager::set##N##i(UniformHandle u, ARGS) const {                 \
        const Uniform& uni = fUniforms[u.toIndex()];                                      \
        SkASSERT((uni.fType == SkSLType::T1 || uni.fType == SkSLType::T2) &&              \
                 uni.fArrayCount == GrShaderVar::kNonArray);                              \
        skia_rs_gl_set_uniform_i(fGpu->rustGl(), uni.fLocation, N, CALL);                 \
    }                                                                                     \
    void GrGLProgramDataManager::set##N##iv(UniformHandle u, int n, const int32_t v[]) const { \
        const Uniform& uni = fUniforms[u.toIndex()];                                      \
        SkASSERT(uni.fType == SkSLType::T1 || uni.fType == SkSLType::T2);                 \
        ASSERT_UNI_ARRAY(uni, n);                                                         \
        skia_rs_gl_set_uniform_iv(fGpu->rustGl(), uni.fLocation, N, n, v);                \
    }
#define DEF_UNI_F(N, T1, T2, ARGS, CALL)                                                  \
    void GrGLProgramDataManager::set##N##f(UniformHandle u, ARGS) const {                 \
        const Uniform& uni = fUniforms[u.toIndex()];                                      \
        SkASSERT((uni.fType == SkSLType::T1 || uni.fType == SkSLType::T2) &&              \
                 uni.fArrayCount == GrShaderVar::kNonArray);                              \
        skia_rs_gl_set_uniform_f(fGpu->rustGl(), uni.fLocation, N, CALL);                 \
    }                                                                                     \
    void GrGLProgramDataManager::set##N##fv(UniformHandle u, int n, const float v[]) const { \
        const Uniform& uni = fUniforms[u.toIndex()];                                      \
        SkASSERT(uni.fType == SkSLType::T1 || uni.fType == SkSLType::T2);                 \
        ASSERT_UNI_ARRAY(uni, n);                                                         \
        skia_rs_gl_set_uniform_fv(fGpu->rustGl(), uni.fLocation, N, n, v);                \
    }

#define P1(T) T v0
#define P2(T) T v0, T v1
#define P3(T) T v0, T v1, T v2
#define P4(T) T v0, T v1, T v2, T v3
#define A1 v0, 0, 0, 0
#define A2 v0, v1, 0, 0
#define A3 v0, v1, v2, 0
#define A4 v0, v1, v2, v3

DEF_UNI_I(1, kInt, kShort, P1(int32_t), A1)
DEF_UNI_I(2, kInt2, kShort2, P2(int32_t), A2)
DEF_UNI_I(3, kInt3, kShort3, P3(int32_t), A3)
DEF_UNI_I(4, kInt4, kShort4, P4(int32_t), A4)
DEF_UNI_F(1, kFloat, kHalf, P1(float), A1)
DEF_UNI_F(2, kFloat2, kHalf2, P2(float), A2)
DEF_UNI_F(3, kFloat3, kHalf3, P3(float), A3)
DEF_UNI_F(4, kFloat4, kHalf4, P4(float), A4)

#undef DEF_UNI_I
#undef DEF_UNI_F
#undef P1
#undef P2
#undef P3
#undef P4
#undef A1
#undef A2
#undef A3
#undef A4

template <int N>
inline void GrGLProgramDataManager::setMatrices(UniformHandle u, int n, const float m[]) const {
    const Uniform& uni = fUniforms[u.toIndex()];
    SkASSERT(static_cast<int>(uni.fType) == static_cast<int>(SkSLType::kFloat2x2) + (N - 2) ||
             static_cast<int>(uni.fType) == static_cast<int>(SkSLType::kHalf2x2) + (N - 2));
    ASSERT_UNI_ARRAY(uni, n);
    skia_rs_gl_set_uniform_matrix_fv(fGpu->rustGl(), uni.fLocation, N, n, m);
}

void GrGLProgramDataManager::setMatrix2f(UniformHandle u, const float m[]) const { this->setMatrices<2>(u, 1, m); }
void GrGLProgramDataManager::setMatrix3f(UniformHandle u, const float m[]) const { this->setMatrices<3>(u, 1, m); }
void GrGLProgramDataManager::setMatrix4f(UniformHandle u, const float m[]) const { this->setMatrices<4>(u, 1, m); }
void GrGLProgramDataManager::setMatrix2fv(UniformHandle u, int n, const float m[]) const { this->setMatrices<2>(u, n, m); }
void GrGLProgramDataManager::setMatrix3fv(UniformHandle u, int n, const float m[]) const { this->setMatrices<3>(u, n, m); }
void GrGLProgramDataManager::setMatrix4fv(UniformHandle u, int n, const float m[]) const { this->setMatrices<4>(u, n, m); }

// ============================================================================
// 4. GrGLUniformHandler
// ============================================================================

bool valid_name(const char* name) { return skia_rs_ganesh_gl_gpu_valid_uniform_name(name); }

GrGLSLUniformHandler::UniformHandle GrGLUniformHandler::internalAddUniformArray(
        const GrProcessor* owner, uint32_t visibility, SkSLType type, const char* name,
        bool mangleName, int arrayCount, const char** outName) {
    SkASSERT(name && strlen(name) && valid_name(name) && 0 != visibility);
    char prefix = static_cast<char>(skia_rs_ganesh_gl_gpu_uniform_name_prefix(name));
    GLUniformInfo info;
    info.fVariable = GrShaderVar{fProgramBuilder->nameVariable(prefix, name, mangleName), type,
                                 GrShaderVar::TypeModifier::Uniform, arrayCount};
    info.fVisibility = visibility;
    info.fOwner = owner;
    info.fRawName = SkString(name);
    info.fLocation = -1;
    fUniforms.push_back(info);
    if (outName) {
        *outName = fUniforms.back().fVariable.c_str();
    }
    return UniformHandle(fUniforms.count() - 1);
}

GrGLSLUniformHandler::SamplerHandle GrGLUniformHandler::addSampler(
        const GrBackendFormat& backendFormat, GrSamplerState, const skgpu::Swizzle& swizzle,
        const char* name, const GrShaderCaps*) {
    SkASSERT(name && strlen(name));
    GLUniformInfo info;
    info.fVariable = GrShaderVar{fProgramBuilder->nameVariable('u', name, true),
                                 SkSLCombinedSamplerTypeForTextureType(backendFormat.textureType())};
    info.fVisibility = kFragment_GrShaderFlag;
    info.fOwner = nullptr;
    info.fRawName = SkString(name);
    info.fLocation = -1;
    fSamplers.push_back(info);
    fSamplerSwizzles.push_back(swizzle);
    SkASSERT(fSamplers.count() == fSamplerSwizzles.size());
    return SamplerHandle(fSamplers.count() - 1);
}

void GrGLUniformHandler::appendUniformDecls(GrShaderFlags visibility, SkString* out) const {
    for (const UniformInfo& u : fUniforms.items()) {
        if (u.fVisibility & visibility) {
            u.fVariable.appendDecl(fProgramBuilder->shaderCaps(), out);
            out->append(";");
        }
    }
    for (const UniformInfo& s : fSamplers.items()) {
        if (s.fVisibility & visibility) {
            s.fVariable.appendDecl(fProgramBuilder->shaderCaps(), out);
            out->append(";\n");
        }
    }
}

namespace {
template <typename Fn>
void for_all_uniform_locs(GrGLProgramDataManager::UniformInfoArray& uniforms,
                          GrGLProgramDataManager::UniformInfoArray& samplers,
                          Fn&& fn) {
    int total = uniforms.count() + samplers.count();
    if (total == 0) {
        return;
    }
    skia_private::STArray<32, const char*> names;
    skia_private::STArray<32, int32_t> locs;
    names.reserve_exact(total);
    locs.reserve_exact(total);
    for (const auto& u : uniforms.items()) { names.push_back(u.fVariable.c_str()); locs.push_back(u.fLocation); }
    for (const auto& s : samplers.items()) { names.push_back(s.fVariable.c_str()); locs.push_back(s.fLocation); }
    fn(names.data(), locs.data(), static_cast<size_t>(total));
    int i = 0;
    for (auto& u : uniforms.items()) { u.fLocation = locs[i++]; }
    for (auto& s : samplers.items()) { s.fLocation = locs[i++]; }
}
}  // namespace

void GrGLUniformHandler::bindUniformLocations(GrGLuint programID, const GrGLCaps&) {
    for_all_uniform_locs(fUniforms, fSamplers,
                         [&](const char* const* names, int32_t* locs, size_t n) {
                             skia_rs_gl_program_bind_uniforms(this->glGpu()->rustGl(), programID,
                                                              names, locs, n);
                         });
}

void GrGLUniformHandler::getUniformLocations(GrGLuint programID, const GrGLCaps&, bool force) {
    for_all_uniform_locs(fUniforms, fSamplers,
                         [&](const char* const* names, int32_t* locs, size_t n) {
                             skia_rs_gl_program_get_uniforms(this->glGpu()->rustGl(), programID,
                                                             force, names, locs, n);
                         });
}

const GrGLGpu* GrGLUniformHandler::glGpu() const {
    return static_cast<GrGLProgramBuilder*>(fProgramBuilder)->gpu();
}

// ============================================================================
// 5. GrGLShaderStringBuilder
// ============================================================================

namespace {
struct CompileErrCtx {
    GrContextOptions::ShaderErrorHandler* handler;
    bool wasCached;
    bool errored = false;
};
void invoke_compile_err(void* raw, const char* shader, const char* errors) {
    auto* ctx = static_cast<CompileErrCtx*>(raw);
    ctx->errored = true;
    if (ctx->handler) {
        ctx->handler->compileError(shader, errors, ctx->wasCached);
    }
}
}  // namespace

GrGLuint GrGLCompileAndAttachShader(const GrGLContext& glCtx, GrGLuint programId, GrGLenum type,
                                    const SkSL::NativeShader& glsl, bool shaderWasCached,
                                    GrThreadSafePipelineBuilder::Stats* stats,
                                    GrContextOptions::ShaderErrorHandler* errorHandler) {
    TRACE_EVENT0_ALWAYS("skia.shaders", "driver_compile_shader");
    CompileErrCtx ctx{errorHandler, shaderWasCached};
    GrGLuint id = skia_rs_gl_compile_and_attach_shader(
            glCtx.glInterface(), GrGLGpu::GlobalProcs(), programId, type, glsl.fText.c_str(),
            SkToInt(glsl.fText.size()), &invoke_compile_err, &ctx);
    if (id != 0 || ctx.errored) {
        stats->incShaderCompilations();
    }
    return id;
}

bool GrGLCheckLinkStatus(const GrGLGpu* gpu, GrGLuint programID, bool shaderWasCached,
                         GrContextOptions::ShaderErrorHandler* errorHandler,
                         const std::string* sksl[kGrShaderTypeCount],
                         const SkSL::NativeShader glsl[kGrShaderTypeCount]) {
#if defined(SK_DEBUG)
    constexpr bool kIsDebug = true;
#else
    constexpr bool kIsDebug = false;
#endif
    CompileErrCtx ctx{errorHandler, shaderWasCached};
    return skia_rs_gl_check_link_status(
            gpu->rustGl(), programID, kIsDebug,
            sksl ? sksl[kVertex_GrShaderType]->c_str() : nullptr,
            sksl ? sksl[kFragment_GrShaderType]->c_str() : nullptr,
            glsl ? glsl[kVertex_GrShaderType].fText.c_str() : nullptr,
            glsl ? glsl[kFragment_GrShaderType].fText.c_str() : nullptr,
            errorHandler ? &invoke_compile_err : nullptr, &ctx);
}

// ============================================================================
// 6. GrGLProgramBuilder
// ============================================================================

static void cleanup_program(GrGLGpu* gpu, GrGLuint programID,
                            const SkTDArray<GrGLuint>& shaderIDs) {
    skia_rs_gl_program_delete(gpu->rustGl(), programID);
    skia_rs_gl_cleanup_shaders(gpu->rustGl(), shaderIDs.begin(),
                               static_cast<size_t>(shaderIDs.size()));
}

sk_sp<GrGLProgram> GrGLProgramBuilder::CreateProgram(
        GrDirectContext* dContext, const GrProgramDesc& desc, const GrProgramInfo& programInfo,
        const GrGLPrecompiledProgram* precompiledProgram) {
    TRACE_EVENT0_ALWAYS("skia.shaders", "shader_compile");
    SkAutoLocaleSetter als("C");
    GrGLProgramBuilder builder(static_cast<GrGLGpu*>(dContext->priv().getGpu()), desc, programInfo);
    auto persistentCache = dContext->priv().getPersistentCache();
    if (persistentCache && !precompiledProgram) {
        sk_sp<SkData> key = SkData::MakeWithoutCopy(desc.asKey(), desc.keyLength());
        builder.fCached = persistentCache->load(*key);
    }
    return builder.emitAndInstallProcs() ? builder.finalize(precompiledProgram) : nullptr;
}

GrGLProgramBuilder::GrGLProgramBuilder(GrGLGpu* gpu, const GrProgramDesc& desc,
                                       const GrProgramInfo& programInfo)
        : INHERITED(desc, programInfo)
        , fGpu(gpu)
        , fVaryingHandler(this)
        , fUniformHandler(this)
        , fVertexAttributeCnt(0)
        , fInstanceAttributeCnt(0)
        , fVertexStride(0)
        , fInstanceStride(0) {}

const GrCaps* GrGLProgramBuilder::caps() const { return fGpu->caps(); }

bool GrGLProgramBuilder::compileAndAttachShaders(
        const SkSL::NativeShader& glsl, GrGLuint programId, GrGLenum type,
        SkTDArray<GrGLuint>* shaderIds, bool shaderWasCached,
        GrContextOptions::ShaderErrorHandler* errHandler) {
    GrGLuint id = GrGLCompileAndAttachShader(fGpu->glContext(), programId, type, glsl,
                                             shaderWasCached, fGpu->pipelineBuilder()->stats(),
                                             errHandler);
    if (!id) {
        return false;
    }
    *shaderIds->append() = id;
    return true;
}

void GrGLProgramBuilder::computeCountsAndStrides(GrGLuint programID,
                                                 const GrGeometryProcessor& geomProc,
                                                 bool bindAttribLocations) {
    fVertexAttributeCnt = geomProc.numVertexAttributes();
    fInstanceAttributeCnt = geomProc.numInstanceAttributes();
    fAttributes = std::make_unique<GrGLProgram::Attribute[]>(
            fVertexAttributeCnt + fInstanceAttributeCnt);
    auto addAttr = [&](int i, const auto& a) {
        fAttributes[i] = {a.cpuType(), a.gpuType(), *a.offset(), i};
        if (bindAttribLocations) {
            skia_rs_gl_program_bind_attrib(fGpu->rustGl(), programID, i, a.name());
        }
    };
    fVertexStride = geomProc.vertexStride();
    int i = 0;
    for (auto attr : geomProc.vertexAttributes()) { addAttr(i++, attr); }
    fInstanceStride = geomProc.instanceStride();
    for (auto attr : geomProc.instanceAttributes()) { addAttr(i++, attr); }
}

void GrGLProgramBuilder::addInputVars(const SkSL::Program::Interface& interface) {
    if (skia_rs_ganesh_gl_gpu_should_add_rt_flip_uniform(
                interface.fRTFlipUniform, fGpu->glCaps().shaderCaps()->fCanUseFragCoord)) {
        this->addRTFlipUniform(SKSL_RTFLIP_NAME);
    }
}

static constexpr SkFourByteTag kSKSL_Tag = SkSetFourByteTag('S', 'K', 'S', 'L');
static constexpr SkFourByteTag kGLSL_Tag = SkSetFourByteTag('G', 'L', 'S', 'L');
static constexpr SkFourByteTag kGLPB_Tag = SkSetFourByteTag('G', 'L', 'P', 'B');

void GrGLProgramBuilder::storeShaderInCache(const SkSL::Program::Interface& interface,
                                            GrGLuint programID,
                                            const SkSL::NativeShader shaders[], bool isSkSL,
                                            SkSL::ProgramSettings* settings) {
    auto persistentCache = fGpu->getContext()->priv().getPersistentCache();
    uint32_t kind = skia_rs_ganesh_gl_gpu_plan_cache_store_kind(
            persistentCache != nullptr, fGpu->glCaps().programBinarySupport(), isSkSL);
    if (kind == 0) {
        return;
    }
    sk_sp<SkData> key = SkData::MakeWithoutCopy(this->desc().asKey(), this->desc().keyLength());
    SkString description = GrProgramDesc::Describe(fProgramInfo, *fGpu->caps());
    if (kind == 1) {
        int32_t length = skia_rs_gl_program_get_binary_length(fGpu->rustGl(), programID);
        if (length > 0) {
            SkBinaryWriteBuffer writer({});
            writer.writeInt(GrPersistentCacheUtils::GetCurrentVersion());
            writer.writeUInt(kGLPB_Tag);
            writer.writePad32(&interface, sizeof(interface));
            SkAutoSMalloc<2048> binary(length);
            GrGLenum binaryFormat = 0;
            skia_rs_gl_program_get_binary(fGpu->rustGl(), programID, length, &length,
                                          &binaryFormat, binary.get());
            writer.writeUInt(binaryFormat);
            writer.writeInt(length);
            writer.writePad32(binary.get(), length);
            persistentCache->store(*key, *writer.snapshotAsData(), description);
        }
    } else {
        GrPersistentCacheUtils::ShaderMetadata meta;
        meta.fSettings = settings;
        meta.fHasSecondaryColorOutput = fFS.hasSecondaryOutput();
        for (auto a : this->geometryProcessor().vertexAttributes()) { meta.fAttributeNames.emplace_back(a.name()); }
        for (auto a : this->geometryProcessor().instanceAttributes()) { meta.fAttributeNames.emplace_back(a.name()); }
        auto data = GrPersistentCacheUtils::PackCachedShaders(
                kind == 3 ? kSKSL_Tag : kGLSL_Tag, shaders, &interface, 1, &meta);
        persistentCache->store(*key, *data, description);
    }
}

sk_sp<GrGLProgram> GrGLProgramBuilder::finalize(const GrGLPrecompiledProgram* precompiledProgram) {
    TRACE_EVENT0("skia.shaders", TRACE_FUNC);
    GrGLuint programID = precompiledProgram
                                 ? precompiledProgram->fProgramID
                                 : skia_rs_gl_program_create(
                                           fGpu->rustGl(),
                                           fGpu->getContext()->priv().getPersistentCache() != nullptr,
                                           false);
    if (0 == programID) {
        return nullptr;
    }
    this->finalizeShaders();
    auto errorHandler = fGpu->getContext()->priv().getShaderErrorHandler();
    const GrGeometryProcessor& geomProc = this->geometryProcessor();
    SkSL::ProgramSettings settings;
    settings.fSharpenTextures = fGpu->getContext()->priv().options().fSharpenMipmappedTextures;
    settings.fFragColorIsInOut = this->fragColorIsInOut();

    SkSL::Program::Interface interface;
    SkTDArray<GrGLuint> shadersToDelete;
    bool cached = fCached.get() != nullptr;
    bool usedProgramBinaries = false;
    SkSL::NativeShader glsl[kGrShaderTypeCount];
    std::array<const std::string*, kGrShaderTypeCount> sksl = {
            &fVS.fCompilerString, &fFS.fCompilerString};
    SkSL::NativeShader cached_sksl[kGrShaderTypeCount];

    if (precompiledProgram) {
        this->addInputVars(precompiledProgram->fInterface);
        this->computeCountsAndStrides(programID, geomProc, false);
        usedProgramBinaries = true;
    } else if (cached) {
        TRACE_EVENT0_ALWAYS("skia.shaders", "cache_hit");
        SkReadBuffer reader(fCached->data(), fCached->size());
        uint32_t tagKind = skia_rs_ganesh_gl_gpu_classify_persistent_cache_tag(
                GrPersistentCacheUtils::GetType(&reader));
        switch (tagKind) {
            case 1: {
                if (!fGpu->glCaps().programBinarySupport()) { cached = false; break; }
                reader.readPad32(&interface, sizeof(interface));
                GrGLenum fmt = reader.readUInt();
                GrGLsizei len = reader.readInt();
                const void* bin = reader.skip(len);
                if (!reader.isValid()) { break; }
                if (!skia_rs_ganesh_gl_gpu_can_load_program_binary(
                            fGpu->glCaps().programBinarySupport(), reader.isValid(), len,
                            fGpu->glCaps().programBinaryFormatIsValid(fmt))) {
                    cached = false;
                    break;
                }
                skia_rs_gl_program_load_binary(fGpu->rustGl(), programID, fmt, bin, len);
                cached = GrGLCheckLinkStatus(fGpu, programID, true, nullptr, nullptr, nullptr);
                if (cached) {
                    this->addInputVars(interface);
                    this->computeCountsAndStrides(programID, geomProc, false);
                }
                usedProgramBinaries = cached;
                break;
            }
            case 2:
                GrPersistentCacheUtils::UnpackCachedShaders(&reader, glsl, false, &interface, 1);
                break;
            case 3:
                if (GrPersistentCacheUtils::UnpackCachedShaders(&reader, cached_sksl, false,
                                                                &interface, 1)) {
                    for (int i = 0; i < kGrShaderTypeCount; ++i) { sksl[i] = &cached_sksl[i].fText; }
                }
                break;
            default:
                reader.validate(false);
                break;
        }
        if (!reader.isValid()) { cached = false; }
    }
    if (!usedProgramBinaries) {
        TRACE_EVENT0_ALWAYS("skia.shaders", "cache_miss");
        if (glsl[kFragment_GrShaderType].fText.empty()) {
            if (fFS.fForceHighPrecision) { settings.fForceHighPrecision = true; }
            if (!skgpu::SkSLToGLSL(fGpu->caps()->shaderCaps(), *sksl[kFragment_GrShaderType],
                                   SkSL::ProgramKind::kFragment, settings,
                                   &glsl[kFragment_GrShaderType], &interface, errorHandler)) {
                cleanup_program(fGpu, programID, shadersToDelete);
                return nullptr;
            }
        }
        this->addInputVars(interface);
        if (!this->compileAndAttachShaders(glsl[kFragment_GrShaderType], programID,
                                           GR_GL_FRAGMENT_SHADER, &shadersToDelete, cached,
                                           errorHandler)) {
            cleanup_program(fGpu, programID, shadersToDelete);
            return nullptr;
        }
        if (glsl[kVertex_GrShaderType].fText.empty()) {
            SkSL::Program::Interface unusedInterface;
            if (!skgpu::SkSLToGLSL(fGpu->caps()->shaderCaps(), *sksl[kVertex_GrShaderType],
                                   SkSL::ProgramKind::kVertex, settings,
                                   &glsl[kVertex_GrShaderType], &unusedInterface, errorHandler)) {
                cleanup_program(fGpu, programID, shadersToDelete);
                return nullptr;
            }
        }
        if (!this->compileAndAttachShaders(glsl[kVertex_GrShaderType], programID,
                                           GR_GL_VERTEX_SHADER, &shadersToDelete, cached,
                                           errorHandler)) {
            cleanup_program(fGpu, programID, shadersToDelete);
            return nullptr;
        }
        this->computeCountsAndStrides(programID, geomProc, true);
        this->bindProgramResourceLocations(programID);
        {
            TRACE_EVENT0_ALWAYS("skia.shaders", "driver_link_program");
            skia_rs_gl_program_link(fGpu->rustGl(), programID);
            if (!GrGLCheckLinkStatus(fGpu, programID, cached, errorHandler, sksl.data(), glsl)) {
                cleanup_program(fGpu, programID, shadersToDelete);
                return nullptr;
            }
        }
    }
    this->resolveProgramResourceLocations(programID, usedProgramBinaries);
    skia_rs_gl_cleanup_shaders(fGpu->rustGl(), shadersToDelete.begin(),
                               static_cast<size_t>(shadersToDelete.size()));
    if (skia_rs_ganesh_gl_gpu_should_store_in_persistent_cache(
                cached, precompiledProgram != nullptr,
                fGpu->getContext()->priv().getPersistentCache() != nullptr)) {
        bool isSkSL = false;
        if (fGpu->getContext()->priv().options().fShaderCacheStrategy ==
            GrContextOptions::ShaderCacheStrategy::kSkSL) {
            for (int i = 0; i < kGrShaderTypeCount; ++i) {
                glsl[i].fText = SkShaderUtils::PrettyPrint(*sksl[i]);
            }
            isSkSL = true;
        }
        this->storeShaderInCache(interface, programID, glsl, isSkSL, &settings);
    }
    return this->createProgram(programID);
}

void GrGLProgramBuilder::bindProgramResourceLocations(GrGLuint programID) {
    fUniformHandler.bindUniformLocations(programID, fGpu->glCaps());
    skia_rs_gl_program_bind_frag_data(
            fGpu->rustGl(), programID, GrGLSLFragmentShaderBuilder::DeclaredColorOutputName(),
            fFS.hasSecondaryOutput()
                    ? GrGLSLFragmentShaderBuilder::DeclaredSecondaryColorOutputName()
                    : nullptr);
}

void GrGLProgramBuilder::resolveProgramResourceLocations(GrGLuint programID, bool force) {
    fUniformHandler.getUniformLocations(programID, fGpu->glCaps(), force);
}

sk_sp<GrGLProgram> GrGLProgramBuilder::createProgram(GrGLuint programID) {
    return GrGLProgram::Make(fGpu, fUniformHandles, programID, fUniformHandler.fUniforms,
                             fUniformHandler.fSamplers, std::move(fGPImpl), std::move(fXPImpl),
                             std::move(fFPImpls), std::move(fAttributes), fVertexAttributeCnt,
                             fInstanceAttributeCnt, fVertexStride, fInstanceStride);
}

bool GrGLProgramBuilder::PrecompileProgram(GrDirectContext* dContext,
                                           GrGLPrecompiledProgram* precompiledProgram,
                                           const SkData& cachedData) {
    SkReadBuffer reader(cachedData.data(), cachedData.size());
    if (!skia_rs_ganesh_gl_gpu_precompile_accepts_tag(GrPersistentCacheUtils::GetType(&reader))) {
        return false;
    }
    GrGLGpu* glGpu = static_cast<GrGLGpu*>(dContext->priv().getGpu());
    auto errorHandler = dContext->priv().getShaderErrorHandler();
    SkSL::ProgramSettings settings;
    settings.fSharpenTextures = dContext->priv().options().fSharpenMipmappedTextures;
    GrPersistentCacheUtils::ShaderMetadata meta;
    meta.fSettings = &settings;
    SkSL::NativeShader shaders[kGrShaderTypeCount];
    SkSL::Program::Interface interface;
    if (!GrPersistentCacheUtils::UnpackCachedShaders(&reader, shaders, false, &interface, 1,
                                                     &meta)) {
        return false;
    }
    GrGLuint programID = skia_rs_gl_program_create(glGpu->rustGl(), false, true);
    if (0 == programID) {
        return false;
    }
    SkTDArray<GrGLuint> shadersToDelete;
    auto compileShader = [&](SkSL::ProgramKind kind, const std::string& sksl, GrGLenum type) {
        SkSL::NativeShader glsl;
        SkSL::Program::Interface unused;
        if (!skgpu::SkSLToGLSL(glGpu->caps()->shaderCaps(), sksl, kind, settings, &glsl, &unused,
                               errorHandler)) {
            return false;
        }
        GrGLuint sid = GrGLCompileAndAttachShader(glGpu->glContext(), programID, type, glsl, false,
                                                  glGpu->pipelineBuilder()->stats(), errorHandler);
        if (!sid) { return false; }
        shadersToDelete.push_back(sid);
        return true;
    };
    if (!compileShader(SkSL::ProgramKind::kFragment, shaders[kFragment_GrShaderType].fText,
                       GR_GL_FRAGMENT_SHADER) ||
        !compileShader(SkSL::ProgramKind::kVertex, shaders[kVertex_GrShaderType].fText,
                       GR_GL_VERTEX_SHADER)) {
        cleanup_program(glGpu, programID, shadersToDelete);
        return false;
    }
    for (int i = 0; i < meta.fAttributeNames.size(); ++i) {
        skia_rs_gl_program_bind_attrib(glGpu->rustGl(), programID, i,
                                       meta.fAttributeNames[i].c_str());
    }
    skia_rs_gl_program_bind_frag_data(
            glGpu->rustGl(), programID, GrGLSLFragmentShaderBuilder::DeclaredColorOutputName(),
            meta.fHasSecondaryColorOutput
                    ? GrGLSLFragmentShaderBuilder::DeclaredSecondaryColorOutputName()
                    : nullptr);
    skia_rs_gl_program_link(glGpu->rustGl(), programID);
    if (!GrGLCheckLinkStatus(glGpu, programID, false, nullptr, nullptr, nullptr)) {
        cleanup_program(glGpu, programID, shadersToDelete);
        return false;
    }
    skia_rs_gl_cleanup_shaders(glGpu->rustGl(), shadersToDelete.begin(),
                               static_cast<size_t>(shadersToDelete.size()));
    precompiledProgram->fProgramID = programID;
    precompiledProgram->fInterface = interface;
    return true;
}
