/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.7 C++/Rust FFI bridge (Part 2 of 3):
// Replaces 8 C++ files under `src/gpu/ganesh/`:
//   GrProcessor.cpp
//   GrProcessorAnalysis.cpp
//   GrProcessorSet.cpp
//   GrProcessorUnitTest.cpp
//   GrProgramDesc.cpp
//   GrProgramInfo.cpp
//   GrPipeline.cpp
//   GrPaint.cpp

#include "include/core/SkBlendMode.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkRandom.h"
#include "src/core/SkSpinlock.h"
#include "src/gpu/Blend.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrMemoryPool.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProcessor.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrScissorState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrCoverageSetOpXP.h"
#include "src/gpu/ganesh/effects/GrPorterDuffXferProcessor.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"

#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

using BytesOutCb = void (*)(const uint8_t*, size_t, void*);

struct FfiPMColor4f {
    float r;
    float g;
    float b;
    float a;
};

struct FfiProcessorAnalysisColor {
    uint32_t flags;
    FfiPMColor4f color;
};

struct FfiColorFPAnalysisState {
    bool is_opaque;
    bool compatible_with_coverage_as_alpha;
    bool uses_local_coords;
    bool will_read_dst_color;
    bool output_color_known;
    int32_t processors_to_eliminate;
    FfiPMColor4f last_known_output_color;
};

struct FfiProcessorSetFinalizeInputs {
    int32_t coverage_input;
    bool has_color_fp;
    bool has_coverage_fp;
    bool coverage_fp_compat_with_caa;
    bool coverage_fp_uses_coords;
    bool has_clip_fp;
    bool clip_fp_compat_with_caa;
    bool clip_fp_uses_coords;
    int32_t color_fps_to_eliminate;
    bool color_analysis_requires_dst_tex;
    bool color_analysis_compat_with_caa;
    bool color_analysis_uses_local_coords;
    uint32_t xp_analysis_props;
};

struct FfiProcessorSetFinalizeResult {
    bool uses_local_coords;
    bool compatible_with_coverage_as_alpha;
    bool requires_dst_texture;
    bool requires_non_overlapping_draws;
    bool has_color_fragment_processor;
    bool is_initialized;
    bool uses_non_coherent_hw_blending;
    bool unaffected_by_dst_value;
    uint32_t input_color_type;
    bool eliminate_color_fp;
    int32_t output_coverage;
};

extern "C" {
FfiColorFPAnalysisState skia_rs_ganesh_glsl_color_fp_analysis_init(
        FfiProcessorAnalysisColor input);
void skia_rs_ganesh_glsl_color_fp_analysis_step_const(FfiColorFPAnalysisState* state,
                                                      FfiPMColor4f new_output);
void skia_rs_ganesh_glsl_color_fp_analysis_step_non_const(FfiColorFPAnalysisState* state,
                                                          bool preserves_opaque,
                                                          bool compat_with_caa,
                                                          bool uses_sample_coords,
                                                          bool will_read_dst_color);
bool skia_rs_ganesh_glsl_color_fp_analysis_requires_dst_tex(bool will_read_dst_color,
                                                            bool dst_read_in_shader_support);

int32_t skia_rs_ganesh_glsl_compute_output_coverage(int32_t coverage_input,
                                                    bool has_coverage_fp,
                                                    bool has_clip_fp);
void skia_rs_ganesh_glsl_finalize_processor_set(const FfiProcessorSetFinalizeInputs* inputs,
                                                FfiProcessorSetFinalizeResult* out_result);
void skia_rs_ganesh_glsl_dump_processor_set(const char* color_fp_dump,
                                            const char* coverage_fp_dump,
                                            bool is_finalized,
                                            const char* xp_name,
                                            BytesOutCb cb,
                                            void* ctx);

bool skia_rs_ganesh_glsl_paint_is_constant_blended_color(bool is_clear_xp,
                                                         bool is_src_xp,
                                                         bool is_null_xp,
                                                         bool has_color_fp,
                                                         FfiPMColor4f paint_color,
                                                         FfiPMColor4f* out_color);

uint32_t skia_rs_ganesh_glsl_sampler_key(int32_t tex_type, uint16_t swizzle_key);
uint8_t skia_rs_ganesh_glsl_pipeline_init_flags(uint8_t input_flags,
                                                bool has_stencil_clip,
                                                bool scissor_enabled);
uint32_t skia_rs_ganesh_glsl_pipeline_key_flags(uint8_t flags);
void skia_rs_ganesh_glsl_pipeline_dst_texture_uniforms(int32_t tex_type,
                                                       int32_t width,
                                                       int32_t height,
                                                       int32_t offset_x,
                                                       int32_t offset_y,
                                                       float* out_v4);

int32_t skia_rs_ganesh_glsl_program_info_num_samples(int32_t target_num_samples,
                                                     bool uses_msaa_surface,
                                                     int32_t internal_msaa_count);
bool skia_rs_ganesh_glsl_program_info_has_vk_resolve(bool supports_vk_input,
                                                     int32_t target_num_samples,
                                                     bool is_texture_proxy);

int32_t skia_rs_ganesh_glsl_select_alpha_only_view(const bool* is_alpha_flags,
                                                   size_t count,
                                                   size_t pick);
}  // extern "C"

inline FfiPMColor4f to_ffi_color(const SkPMColor4f& c) {
    return {c.fR, c.fG, c.fB, c.fA};
}

inline SkPMColor4f from_ffi_color(const FfiPMColor4f& c) {
    return {c.r, c.g, c.b, c.a};
}

void append_to_skstring(const uint8_t* ptr, size_t len, void* ctx) {
    static_cast<SkString*>(ctx)->append(reinterpret_cast<const char*>(ptr), len);
}

#if !defined(SK_ASSUME_SINGLE_GANESH_CONTEXT)
static SkSpinlock gProcessorSpinlock;
#endif
class ProcessorMemoryPoolAccessor {
public:
#if defined(SK_ASSUME_SINGLE_GANESH_CONTEXT)
    ProcessorMemoryPoolAccessor() {}
    ~ProcessorMemoryPoolAccessor() {}
#else
    ProcessorMemoryPoolAccessor() { gProcessorSpinlock.acquire(); }
    ~ProcessorMemoryPoolAccessor() { gProcessorSpinlock.release(); }
#endif

    GrMemoryPool* pool() const {
        static GrMemoryPool* gPool = GrMemoryPool::Make(4096, 4096).release();
        return gPool;
    }
};

}  // namespace

// ============================================================================
// 1. GrProcessor.cpp
// ============================================================================

void* GrProcessor::operator new(size_t size) {
    return ProcessorMemoryPoolAccessor().pool()->allocate(size);
}

void* GrProcessor::operator new(size_t object_size, size_t footer_size) {
    return ProcessorMemoryPoolAccessor().pool()->allocate(object_size + footer_size);
}

void GrProcessor::operator delete(void* target) {
    return ProcessorMemoryPoolAccessor().pool()->release(target);
}

// ============================================================================
// 2. GrProcessorAnalysis.cpp
// ============================================================================

GrColorFragmentProcessorAnalysis::GrColorFragmentProcessorAnalysis(
        const GrProcessorAnalysisColor& input,
        std::unique_ptr<GrFragmentProcessor> const fps[],
        int count) {
    SkPMColor4f knownColor = SK_PMColor4fTRANSPARENT;
    uint32_t flags = 0;
    if (input.isConstant(&knownColor)) {
        flags |= 0x1;
    }
    if (input.isOpaque()) {
        flags |= 0x2;
    }
    FfiColorFPAnalysisState st =
            skia_rs_ganesh_glsl_color_fp_analysis_init({flags, to_ffi_color(knownColor)});

    for (int i = 0; i < count; ++i) {
        const GrFragmentProcessor* fp = fps[i].get();
        SkPMColor4f nextColor;
        if (st.output_color_known &&
            fp->hasConstantOutputForConstantInput(from_ffi_color(st.last_known_output_color),
                                                  &nextColor)) {
            skia_rs_ganesh_glsl_color_fp_analysis_step_const(&st, to_ffi_color(nextColor));
            continue;
        }
        skia_rs_ganesh_glsl_color_fp_analysis_step_non_const(&st,
                                                             fp->preservesOpaqueInput(),
                                                             fp->compatibleWithCoverageAsAlpha(),
                                                             fp->usesSampleCoords(),
                                                             fp->willReadDstColor());
    }

    fIsOpaque = st.is_opaque;
    fCompatibleWithCoverageAsAlpha = st.compatible_with_coverage_as_alpha;
    fUsesLocalCoords = st.uses_local_coords;
    fWillReadDstColor = st.will_read_dst_color;
    fOutputColorKnown = st.output_color_known;
    fProcessorsToEliminate = st.processors_to_eliminate;
    fLastKnownOutputColor = from_ffi_color(st.last_known_output_color);
}

bool GrColorFragmentProcessorAnalysis::requiresDstTexture(const GrCaps& caps) const {
    return skia_rs_ganesh_glsl_color_fp_analysis_requires_dst_tex(
            this->willReadDstColor(), caps.shaderCaps()->fDstReadInShaderSupport);
}

// ============================================================================
// 3. GrProcessorSet.cpp
// ============================================================================

const GrProcessorSet& GrProcessorSet::EmptySet() {
    static GrProcessorSet gEmpty(GrProcessorSet::Empty::kEmpty);
    return gEmpty;
}

GrProcessorSet GrProcessorSet::MakeEmptySet() {
    return GrProcessorSet(GrProcessorSet::Empty::kEmpty);
}

GrProcessorSet::GrProcessorSet(GrPaint&& paint) : fXP(paint.getXPFactory()) {
    fColorFragmentProcessor = std::move(paint.fColorFragmentProcessor);
    fCoverageFragmentProcessor = std::move(paint.fCoverageFragmentProcessor);

    SkDEBUGCODE(paint.fAlive = false;)
}

GrProcessorSet::GrProcessorSet(SkBlendMode mode) : fXP(GrXPFactory::FromBlendMode(mode)) {}

GrProcessorSet::GrProcessorSet(std::unique_ptr<GrFragmentProcessor> colorFP)
        : fXP((const GrXPFactory*)nullptr) {
    SkASSERT(colorFP);
    fColorFragmentProcessor = std::move(colorFP);
}

GrProcessorSet::GrProcessorSet(GrProcessorSet&& that)
        : fColorFragmentProcessor(std::move(that.fColorFragmentProcessor))
        , fCoverageFragmentProcessor(std::move(that.fCoverageFragmentProcessor))
        , fXP(std::move(that.fXP))
        , fFlags(that.fFlags) {}

GrProcessorSet::~GrProcessorSet() {
    if (this->isFinalized() && this->xferProcessor()) {
        this->xferProcessor()->unref();
    }
}

#if defined(GPU_TEST_UTILS)
SkString GrProcessorSet::dumpProcessors() const {
    SkString colorDump;
    SkString covDump;
    const char* colorPtr = nullptr;
    const char* covPtr = nullptr;
    if (this->hasColorFragmentProcessor()) {
        colorDump = this->colorFragmentProcessor()->dumpTreeInfo();
        colorPtr = colorDump.c_str();
    }
    if (this->hasCoverageFragmentProcessor()) {
        covDump = this->coverageFragmentProcessor()->dumpTreeInfo();
        covPtr = covDump.c_str();
    }
    const char* xpName = (this->isFinalized() && this->xferProcessor())
                                 ? this->xferProcessor()->name()
                                 : nullptr;
    SkString result;
    skia_rs_ganesh_glsl_dump_processor_set(
            colorPtr, covPtr, this->isFinalized(), xpName, append_to_skstring, &result);
    return result;
}
#endif

bool GrProcessorSet::operator==(const GrProcessorSet& that) const {
    SkASSERT(this->isFinalized());
    SkASSERT(that.isFinalized());
    if (((fFlags ^ that.fFlags) & ~kFinalized_Flag) ||
        this->hasColorFragmentProcessor() != that.hasColorFragmentProcessor() ||
        this->hasCoverageFragmentProcessor() != that.hasCoverageFragmentProcessor()) {
        return false;
    }

    if (this->hasColorFragmentProcessor()) {
        if (!colorFragmentProcessor()->isEqual(*that.colorFragmentProcessor())) {
            return false;
        }
    }

    if (this->hasCoverageFragmentProcessor()) {
        if (!coverageFragmentProcessor()->isEqual(*that.coverageFragmentProcessor())) {
            return false;
        }
    }

    if (!this->xferProcessor() && !that.xferProcessor()) {
        return true;
    }
    const GrXferProcessor& thisXP = this->xferProcessor()
                                            ? *this->xferProcessor()
                                            : GrPorterDuffXPFactory::SimpleSrcOverXP();
    const GrXferProcessor& thatXP = that.xferProcessor()
                                            ? *that.xferProcessor()
                                            : GrPorterDuffXPFactory::SimpleSrcOverXP();
    return thisXP.isEqual(thatXP);
}

GrProcessorSet::Analysis GrProcessorSet::finalize(const GrProcessorAnalysisColor& colorInput,
                                                  const GrProcessorAnalysisCoverage coverageInput,
                                                  const GrAppliedClip* clip,
                                                  const GrUserStencilSettings* userStencil,
                                                  const GrCaps& caps,
                                                  GrClampType clampType,
                                                  SkPMColor4f* overrideInputColor) {
    SkASSERT(!this->isFinalized());

    GrColorFragmentProcessorAnalysis colorAnalysis(
            colorInput, &fColorFragmentProcessor, this->hasColorFragmentProcessor() ? 1 : 0);
    const bool hasCovFP = this->hasCoverageFragmentProcessor();
    const bool hasClipFP = clip && clip->hasCoverageFragmentProcessor();

    int colorFPsToEliminate = colorAnalysis.initialProcessorsToEliminate(overrideInputColor);

    GrProcessorAnalysisCoverage outputCoverage = static_cast<GrProcessorAnalysisCoverage>(
            skia_rs_ganesh_glsl_compute_output_coverage(
                    static_cast<int32_t>(coverageInput), hasCovFP, hasClipFP));

    GrXPFactory::AnalysisProperties props = GrXPFactory::GetAnalysisProperties(
            this->xpFactory(), colorAnalysis.outputColor(), outputCoverage, caps, clampType);

    FfiProcessorSetFinalizeInputs inp{};
    inp.coverage_input = static_cast<int32_t>(coverageInput);
    inp.has_color_fp = this->hasColorFragmentProcessor();
    inp.has_coverage_fp = hasCovFP;
    inp.coverage_fp_compat_with_caa =
            hasCovFP ? fCoverageFragmentProcessor->compatibleWithCoverageAsAlpha() : true;
    inp.coverage_fp_uses_coords =
            hasCovFP ? fCoverageFragmentProcessor->usesSampleCoords() : false;
    inp.has_clip_fp = hasClipFP;
    inp.clip_fp_compat_with_caa =
            hasClipFP ? clip->coverageFragmentProcessor()->compatibleWithCoverageAsAlpha() : true;
    inp.clip_fp_uses_coords =
            hasClipFP ? clip->coverageFragmentProcessor()->usesSampleCoords() : false;
    inp.color_fps_to_eliminate = colorFPsToEliminate;
    inp.color_analysis_requires_dst_tex = colorAnalysis.requiresDstTexture(caps);
    inp.color_analysis_compat_with_caa = colorAnalysis.allProcessorsCompatibleWithCoverageAsAlpha();
    inp.color_analysis_uses_local_coords = colorAnalysis.usesLocalCoords();
    inp.xp_analysis_props = static_cast<uint32_t>(props);

    FfiProcessorSetFinalizeResult res{};
    skia_rs_ganesh_glsl_finalize_processor_set(&inp, &res);

    if (res.eliminate_color_fp) {
        fColorFragmentProcessor = nullptr;
    }

    auto xp = GrXPFactory::MakeXferProcessor(
            this->xpFactory(), colorAnalysis.outputColor(), outputCoverage, caps, clampType);
    fXP.fProcessor = xp.release();
    fFlags |= kFinalized_Flag;

    GrProcessorSet::Analysis analysis;
    analysis.fUsesLocalCoords = res.uses_local_coords;
    analysis.fCompatibleWithCoverageAsAlpha = res.compatible_with_coverage_as_alpha;
    analysis.fRequiresDstTexture = res.requires_dst_texture;
    analysis.fRequiresNonOverlappingDraws = res.requires_non_overlapping_draws;
    analysis.fHasColorFragmentProcessor = res.has_color_fragment_processor;
    analysis.fIsInitialized = res.is_initialized;
    analysis.fUsesNonCoherentHWBlending = res.uses_non_coherent_hw_blending;
    analysis.fUnaffectedByDstValue = res.unaffected_by_dst_value;
    analysis.fInputColorType = static_cast<Analysis::PackedInputColorType>(res.input_color_type);

#ifdef SK_DEBUG
    bool hasXferBarrier =
            fXP.fProcessor &&
            GrXferBarrierType::kNone_GrXferBarrierType != fXP.fProcessor->xferBarrierType(caps);
    bool needsNonOverlappingDraws = analysis.fRequiresDstTexture || hasXferBarrier;
    SkASSERT(analysis.fRequiresNonOverlappingDraws == needsNonOverlappingDraws);
#endif
    return analysis;
}

void GrProcessorSet::visitProxies(const GrVisitProxyFunc& func) const {
    if (this->hasColorFragmentProcessor()) {
        fColorFragmentProcessor->visitProxies(func);
    }
    if (this->hasCoverageFragmentProcessor()) {
        fCoverageFragmentProcessor->visitProxies(func);
    }
}

// ============================================================================
// 4. GrProcessorUnitTest.cpp
// ============================================================================

#if defined(GPU_TEST_UTILS)

GrProcessorTestData::GrProcessorTestData(SkRandom* random,
                                         skgpu::ganesh::SurfaceDrawContext* sdc,
                                         int maxTreeDepth,
                                         SkSpan<const ViewInfo> views)
        : GrProcessorTestData(random, sdc, maxTreeDepth, views, /*inputFP=*/nullptr) {}

GrProcessorTestData::GrProcessorTestData(SkRandom* random,
                                         skgpu::ganesh::SurfaceDrawContext* sdc,
                                         int maxTreeDepth,
                                         SkSpan<const ViewInfo> views,
                                         std::unique_ptr<GrFragmentProcessor> inputFP)
        : fRandom(random)
        , fMaxTreeDepth(maxTreeDepth)
        , fContext(sdc->recordingContext())
        , fDrawContext(sdc)
        , fInputFP(std::move(inputFP)) {
    fViews.reset(views);
    fArena = std::make_unique<SkArenaAlloc>(1000);
}

GrProcessorTestData::~GrProcessorTestData() {}

GrProxyProvider* GrProcessorTestData::proxyProvider() { return fContext->priv().proxyProvider(); }

const GrCaps* GrProcessorTestData::caps() { return fContext->priv().caps(); }

std::unique_ptr<GrFragmentProcessor> GrProcessorTestData::inputFP() {
    if (fCurrentTreeDepth == 0) {
        return fInputFP ? fInputFP->clone() : nullptr;
    } else {
        return GrProcessorUnitTest::MakeChildFP(this);
    }
}

GrProcessorTestData::ViewInfo GrProcessorTestData::randomView() {
    SkASSERT(!fViews.empty());
    return fViews[fRandom->nextULessThan(fViews.size())];
}

GrProcessorTestData::ViewInfo GrProcessorTestData::randomAlphaOnlyView() {
    int numAlphaOnly = 0;
    std::unique_ptr<bool[]> flags(new bool[fViews.size()]);
    for (int i = 0; i < fViews.size(); ++i) {
        bool isAlpha = GrColorTypeIsAlphaOnly(std::get<1>(fViews[i]));
        flags[i] = isAlpha;
        if (isAlpha) {
            ++numAlphaOnly;
        }
    }
    SkASSERT(numAlphaOnly);
    int pick = fRandom->nextULessThan(numAlphaOnly);
    int idx = skia_rs_ganesh_glsl_select_alpha_only_view(
            flags.get(), static_cast<size_t>(fViews.size()), static_cast<size_t>(pick));
    SkASSERT(idx >= 0 && idx < fViews.size());
    return fViews[idx];
}

template <class ProcessorSmartPtr>
GrProcessorTestFactory<ProcessorSmartPtr>::GrProcessorTestFactory(MakeProc makeProc,
                                                                  const char* name)
        : fMakeProc(makeProc), fName(name) {
    GetFactories()->push_back(this);
}

template <class ProcessorSmartPtr>
ProcessorSmartPtr GrProcessorTestFactory<ProcessorSmartPtr>::Make(GrProcessorTestData* data) {
    VerifyFactoryCount();
    if (GetFactories()->size() == 0) {
        return nullptr;
    }
    uint32_t idx = data->fRandom->nextULessThan(GetFactories()->size());
    return MakeIdx(idx, data);
}

template <class ProcessorSmartPtr>
ProcessorSmartPtr GrProcessorTestFactory<ProcessorSmartPtr>::MakeIdx(int idx,
                                                                     GrProcessorTestData* data) {
    SkASSERT(idx < GetFactories()->size());
    GrProcessorTestFactory<ProcessorSmartPtr>* factory = (*GetFactories())[idx];
    ProcessorSmartPtr processor = factory->fMakeProc(data);
    if (processor == nullptr) {
        SK_ABORT("%s: TestCreate returned null", factory->fName.c_str());
    }
    return processor;
}

template <class ProcessorSmartPtr>
int GrProcessorTestFactory<ProcessorSmartPtr>::Count() {
    return GetFactories()->size();
}

GrXPFactoryTestFactory::GrXPFactoryTestFactory(GetFn* getProc) : fGetProc(getProc) {
    GetFactories()->push_back(this);
}

const GrXPFactory* GrXPFactoryTestFactory::Get(GrProcessorTestData* data) {
    VerifyFactoryCount();
    if (GetFactories()->empty()) {
        return nullptr;
    }
    uint32_t idx = data->fRandom->nextRangeU(0, GetFactories()->size() - 1);
    const GrXPFactory* xpf = (*GetFactories())[idx]->fGetProc(data);
    SkASSERT(xpf);
    return xpf;
}

template <>
TArray<GrFragmentProcessorTestFactory*, true>* GrFragmentProcessorTestFactory::GetFactories() {
    static TArray<GrFragmentProcessorTestFactory*, true> gFactories;
    return &gFactories;
}

template <>
TArray<GrGeometryProcessorTestFactory*, true>* GrGeometryProcessorTestFactory::GetFactories() {
    static TArray<GrGeometryProcessorTestFactory*, true> gFactories;
    return &gFactories;
}

TArray<GrXPFactoryTestFactory*, true>* GrXPFactoryTestFactory::GetFactories() {
    static TArray<GrXPFactoryTestFactory*, true> gFactories;
    return &gFactories;
}

static constexpr int kFPFactoryCount = 10;
static constexpr int kGPFactoryCount = 14;
static constexpr int kXPFactoryCount = 4;

template <> void GrFragmentProcessorTestFactory::VerifyFactoryCount() {
    if (kFPFactoryCount != GetFactories()->size()) {
        SkDebugf("\nExpected %d fragment processor factories, found %d.\n",
                 kFPFactoryCount,
                 GetFactories()->size());
        SK_ABORT("Wrong number of fragment processor factories!");
    }
}

template <> void GrGeometryProcessorTestFactory::VerifyFactoryCount() {
    if (kGPFactoryCount != GetFactories()->size()) {
        SkDebugf("\nExpected %d geometry processor factories, found %d.\n",
                 kGPFactoryCount,
                 GetFactories()->size());
        SK_ABORT("Wrong number of geometry processor factories!");
    }
}

void GrXPFactoryTestFactory::VerifyFactoryCount() {
    if (kXPFactoryCount != GetFactories()->size()) {
        SkDebugf("\nExpected %d xp factory factories, found %d.\n",
                 kXPFactoryCount,
                 GetFactories()->size());
        SK_ABORT("Wrong number of xp factory factories!");
    }
}

std::unique_ptr<GrFragmentProcessor> GrProcessorUnitTest::MakeChildFP(GrProcessorTestData* data) {
    std::unique_ptr<GrFragmentProcessor> fp;

    ++data->fCurrentTreeDepth;
    if (data->fCurrentTreeDepth > data->fMaxTreeDepth) {
        fp = GrFragmentProcessor::MakeColor(SK_PMColor4fTRANSPARENT);
    } else {
        for (;;) {
            fp = GrFragmentProcessorTestFactory::Make(data);
            SkASSERT(fp);
            if (data->fCurrentTreeDepth < data->fMaxTreeDepth ||
                fp->numNonNullChildProcessors() == 0) {
                break;
            }
        }
    }

    --data->fCurrentTreeDepth;
    return fp;
}

std::unique_ptr<GrFragmentProcessor> GrProcessorUnitTest::MakeOptionalChildFP(
        GrProcessorTestData* data) {
    return data->fRandom->nextBool() ? MakeChildFP(data) : nullptr;
}

template class GrProcessorTestFactory<GrGeometryProcessor*>;
template class GrProcessorTestFactory<std::unique_ptr<GrFragmentProcessor>>;

#endif

// ============================================================================
// 5. GrProgramDesc.cpp
// ============================================================================

static constexpr uint32_t kDescClassIDBits = 8;

static void add_geomproc_sampler_keys(skgpu::KeyBuilder* b,
                                      const GrGeometryProcessor& geomProc,
                                      const GrCaps& caps) {
    int numTextureSamplers = geomProc.numTextureSamplers();
    b->add32(numTextureSamplers, "ppNumSamplers");
    for (int i = 0; i < numTextureSamplers; ++i) {
        const GrGeometryProcessor::TextureSampler& sampler = geomProc.textureSampler(i);
        const GrBackendFormat& backendFormat = sampler.backendFormat();

        uint32_t samplerKey = skia_rs_ganesh_glsl_sampler_key(
                static_cast<int32_t>(backendFormat.textureType()), sampler.swizzle().asKey());
        b->add32(samplerKey);

        caps.addExtraSamplerKey(b, sampler.samplerState(), backendFormat);
    }
}

static void gen_geomproc_key(const GrGeometryProcessor& geomProc,
                             const GrCaps& caps,
                             skgpu::KeyBuilder* b) {
    b->appendComment(geomProc.name());
    b->addBits(kDescClassIDBits, geomProc.classID(), "geomProcClassID");

    geomProc.addToKey(*caps.shaderCaps(), b);
    geomProc.getAttributeKey(b);

    add_geomproc_sampler_keys(b, geomProc, caps);
}

static void gen_xp_key(const GrXferProcessor& xp,
                       const GrCaps& caps,
                       const GrProgramInfo& programInfo,
                       skgpu::KeyBuilder* b) {
    b->appendComment(xp.name());
    b->addBits(kDescClassIDBits, xp.classID(), "xpClassID");

    xp.addToKey(*caps.shaderCaps(), b);
    if (xp.willReadDstColor() && (programInfo.pipeline().usesDstTexture() ||
                                  programInfo.pipeline().usesDstInputAttachment())) {
        b->addBool(programInfo.doesWriteStencil(), "doesWriteStencil");
    }
}

static void gen_fp_key(const GrFragmentProcessor& fp,
                       const GrCaps& caps,
                       skgpu::KeyBuilder* b) {
    b->appendComment(fp.name());
    b->addBits(kDescClassIDBits, fp.classID(), "fpClassID");
    b->addBits(GrGeometryProcessor::kCoordTransformKeyBits,
               GrGeometryProcessor::ComputeCoordTransformsKey(fp),
               "fpTransforms");

    if (auto* te = fp.asTextureEffect()) {
        const GrBackendFormat& backendFormat = te->view().proxy()->backendFormat();
        uint32_t samplerKey = skia_rs_ganesh_glsl_sampler_key(
                static_cast<int32_t>(backendFormat.textureType()), te->view().swizzle().asKey());
        b->add32(samplerKey, "fpSamplerKey");
        caps.addExtraSamplerKey(b, te->samplerState(), backendFormat);
    }

    fp.addToKey(*caps.shaderCaps(), b);
    b->add32(fp.numChildProcessors(), "fpNumChildren");

    for (int i = 0; i < fp.numChildProcessors(); ++i) {
        if (auto child = fp.childProcessor(i)) {
            gen_fp_key(*child, caps, b);
        } else {
            b->appendComment("Null");
            b->addBits(kDescClassIDBits, GrProcessor::ClassID::kNull_ClassID, "fpClassID");
        }
    }
}

static void gen_dstTexture_key(const GrCaps& caps,
                               const GrPipeline& pipeline,
                               skgpu::KeyBuilder* b) {
    const GrSurfaceProxyView& dstView = pipeline.dstProxyView();
    if (dstView.proxy()) {
        uint32_t samplerKey = skia_rs_ganesh_glsl_sampler_key(
                static_cast<int32_t>(dstView.proxy()->backendFormat().textureType()),
                dstView.swizzle().asKey());
        b->add32(samplerKey);

        b->addBool(kTopLeft_GrSurfaceOrigin == dstView.origin(), "surfaceOrigin");
        b->addBool(pipeline.usesDstInputAttachment(), "usesDstInputAttachment");
    }
}

static void gen_program_key(skgpu::KeyBuilder* b,
                            const GrProgramInfo& programInfo,
                            const GrCaps& caps) {
    gen_geomproc_key(programInfo.geomProc(), caps, b);

    const GrPipeline& pipeline = programInfo.pipeline();

    gen_dstTexture_key(caps, pipeline, b);

    b->addBits(2, pipeline.numFragmentProcessors(), "numFPs");
    b->addBits(1, pipeline.numColorFragmentProcessors(), "numColorFPs");
    for (int i = 0; i < pipeline.numFragmentProcessors(); ++i) {
        gen_fp_key(pipeline.getFragmentProcessor(i), caps, b);
    }

    gen_xp_key(pipeline.getXferProcessor(), caps, programInfo, b);

    b->addBits(16, pipeline.writeSwizzle().asKey(), "writeSwizzle");
    b->addBool(pipeline.snapVerticesToPixelCenters(), "snapVertices");
    b->addBool((programInfo.primitiveType() == GrPrimitiveType::kPoints), "isPoints");

    b->flush();
}

void GrProgramDesc::Build(GrProgramDesc* desc,
                          const GrProgramInfo& programInfo,
                          const GrCaps& caps) {
    desc->reset();
    skgpu::KeyBuilder b(desc->key());
    gen_program_key(&b, programInfo, caps);
    desc->fInitialKeyLength = desc->keyLength();
}

SkString GrProgramDesc::Describe(const GrProgramInfo& programInfo, const GrCaps& caps) {
    GrProgramDesc desc;
    skgpu::StringKeyBuilder b(desc.key());
    gen_program_key(&b, programInfo, caps);
    b.flush();
    return b.description();
}

// ============================================================================
// 6. GrProgramInfo.cpp
// ============================================================================

GrProgramInfo::GrProgramInfo(const GrCaps& caps,
                             const GrSurfaceProxyView& targetView,
                             bool usesMSAASurface,
                             const GrPipeline* pipeline,
                             const GrUserStencilSettings* userStencilSettings,
                             const GrGeometryProcessor* geomProc,
                             GrPrimitiveType primitiveType,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp)
        : fNeedsStencil(targetView.asRenderTargetProxy()->needsStencil())
        , fBackendFormat(targetView.proxy()->backendFormat())
        , fOrigin(targetView.origin())
        , fTargetHasVkResolveAttachmentWithInput(skia_rs_ganesh_glsl_program_info_has_vk_resolve(
                  targetView.asRenderTargetProxy()->supportsVkInputAttachment(),
                  targetView.asRenderTargetProxy()->numSamples(),
                  targetView.asTextureProxy() != nullptr))
        , fTargetsNumSamples(targetView.asRenderTargetProxy()->numSamples())
        , fPipeline(pipeline)
        , fUserStencilSettings(userStencilSettings)
        , fGeomProc(geomProc)
        , fPrimitiveType(primitiveType)
        , fRenderPassXferBarriers(renderPassXferBarriers)
        , fColorLoadOp(colorLoadOp) {
    SkASSERT(fTargetsNumSamples > 0);
    int internalCount = (fTargetsNumSamples == 1 && usesMSAASurface)
                                ? caps.internalMultisampleCount(this->backendFormat())
                                : fTargetsNumSamples;
    fNumSamples = skia_rs_ganesh_glsl_program_info_num_samples(
            fTargetsNumSamples, usesMSAASurface, internalCount);
    SkDEBUGCODE(this->validate(false);)
}

GrStencilSettings GrProgramInfo::nonGLStencilSettings() const {
    GrStencilSettings stencil;

    if (this->isStencilEnabled()) {
        stencil.reset(*fUserStencilSettings, this->pipeline().hasStencilClip(), 8);
    }

    return stencil;
}

#ifdef SK_DEBUG

void GrProgramInfo::validate(bool flushTime) const {
    if (flushTime) {
        SkASSERT(fPipeline->allProxiesInstantiated());
    }
}

void GrProgramInfo::checkAllInstantiated() const {
    this->pipeline().visitProxies([](GrSurfaceProxy* proxy, skgpu::Mipmapped) {
        SkASSERT(proxy->isInstantiated());
        return true;
    });
}

void GrProgramInfo::checkMSAAAndMIPSAreResolved() const {
    this->pipeline().visitTextureEffects([](const GrTextureEffect& te) {
        GrTexture* tex = te.texture();
        SkASSERT(tex);

        if (te.samplerState().mipmapped() == skgpu::Mipmapped::kYes &&
            (tex->width() != 1 || tex->height() != 1)) {
            SkASSERT(tex->mipmapped() != skgpu::Mipmapped::kYes || !tex->mipmapsAreDirty());
        }
    });
}

#endif

// ============================================================================
// 7. GrPipeline.cpp
// ============================================================================

GrPipeline::GrPipeline(const InitArgs& args,
                       sk_sp<const GrXferProcessor> xferProcessor,
                       const GrAppliedHardClip& hardClip)
        : fDstProxy(args.fDstProxyView)
        , fWindowRectsState(hardClip.windowRectsState())
        , fXferProcessor(std::move(xferProcessor))
        , fWriteSwizzle(args.fWriteSwizzle) {
    fFlags = static_cast<Flags>(skia_rs_ganesh_glsl_pipeline_init_flags(
            static_cast<uint8_t>(args.fInputFlags),
            hardClip.hasStencilClip(),
            hardClip.scissorState().enabled()));
    SkASSERT(this->dstSampleFlags() == GrDstSampleFlags::kNone || this->dstProxyView());
}

GrPipeline::GrPipeline(const InitArgs& args,
                       GrProcessorSet&& processors,
                       GrAppliedClip&& appliedClip)
        : GrPipeline(args, processors.refXferProcessor(), appliedClip.hardClip()) {
    SkASSERT(processors.isFinalized());
    fNumColorProcessors = processors.hasColorFragmentProcessor() ? 1 : 0;
    int numTotalProcessors = fNumColorProcessors +
                             (processors.hasCoverageFragmentProcessor() ? 1 : 0) +
                             (appliedClip.hasCoverageFragmentProcessor() ? 1 : 0);
    fFragmentProcessors.reset(numTotalProcessors);

    int currFPIdx = 0;
    if (processors.hasColorFragmentProcessor()) {
        fFragmentProcessors[currFPIdx++] = processors.detachColorFragmentProcessor();
    }
    if (processors.hasCoverageFragmentProcessor()) {
        fFragmentProcessors[currFPIdx++] = processors.detachCoverageFragmentProcessor();
    }
    if (appliedClip.hasCoverageFragmentProcessor()) {
        fFragmentProcessors[currFPIdx++] = appliedClip.detachCoverageFragmentProcessor();
    }
}

GrXferBarrierType GrPipeline::xferBarrierType(const GrCaps& caps) const {
    if (this->dstSampleFlags() & GrDstSampleFlags::kRequiresTextureBarrier) {
        return kTexture_GrXferBarrierType;
    }
    return this->getXferProcessor().xferBarrierType(caps);
}

GrPipeline::GrPipeline(GrScissorTest scissorTest,
                       sk_sp<const GrXferProcessor> xp,
                       const skgpu::Swizzle& writeSwizzle,
                       InputFlags inputFlags)
        : fWindowRectsState()
        , fFlags(static_cast<Flags>(skia_rs_ganesh_glsl_pipeline_init_flags(
                  static_cast<uint8_t>(inputFlags), false, GrScissorTest::kEnabled == scissorTest)))
        , fXferProcessor(std::move(xp))
        , fWriteSwizzle(writeSwizzle) {}

void GrPipeline::genKey(skgpu::KeyBuilder* b, const GrCaps& caps) const {
    b->add32(skia_rs_ganesh_glsl_pipeline_key_flags(static_cast<uint8_t>(fFlags)), "flags");

    const skgpu::BlendInfo& blendInfo = this->getXferProcessor().getBlendInfo();

    static constexpr uint32_t kBlendCoeffSize = 5;
    static constexpr uint32_t kBlendEquationSize = 5;
    static_assert(static_cast<int>(skgpu::BlendCoeff::kLast) < (1 << kBlendCoeffSize));
    static_assert(static_cast<int>(skgpu::BlendEquation::kLast) < (1 << kBlendEquationSize));

    b->addBool(blendInfo.fWritesColor, "writesColor");
    b->addBits(kBlendCoeffSize, static_cast<int>(blendInfo.fSrcBlend), "srcBlend");
    b->addBits(kBlendCoeffSize, static_cast<int>(blendInfo.fDstBlend), "dstBlend");
    b->addBits(kBlendEquationSize, static_cast<int>(blendInfo.fEquation), "equation");
    b->addBool(this->usesDstInputAttachment(), "inputAttach");
}

void GrPipeline::visitTextureEffects(
        const std::function<void(const GrTextureEffect&)>& func) const {
    for (auto& fp : fFragmentProcessors) {
        fp->visitTextureEffects(func);
    }
}

void GrPipeline::visitProxies(const GrVisitProxyFunc& func) const {
    for (auto& fp : fFragmentProcessors) {
        fp->visitProxies(func);
    }
    if (this->usesDstTexture()) {
        func(this->dstProxyView().proxy(), skgpu::Mipmapped::kNo);
    }
}

void GrPipeline::setDstTextureUniforms(const GrGLSLProgramDataManager& pdm,
                                       GrGLSLBuiltinUniformHandles* fBuiltinUniformHandles) const {
    GrTexture* dstTexture = this->peekDstTexture();

    if (dstTexture) {
        if (fBuiltinUniformHandles->fDstTextureCoordsUni.isValid()) {
            float v4[4] = {};
            skia_rs_ganesh_glsl_pipeline_dst_texture_uniforms(
                    static_cast<int32_t>(dstTexture->textureType()),
                    dstTexture->width(),
                    dstTexture->height(),
                    this->dstTextureOffset().fX,
                    this->dstTextureOffset().fY,
                    v4);
            pdm.set4f(fBuiltinUniformHandles->fDstTextureCoordsUni, v4[0], v4[1], v4[2], v4[3]);
        }
    } else {
        SkASSERT(!fBuiltinUniformHandles->fDstTextureCoordsUni.isValid());
    }
}

// ============================================================================
// 8. GrPaint.cpp
// ============================================================================

GrPaint::GrPaint(const GrPaint& that)
        : fXPFactory(that.fXPFactory), fTrivial(that.fTrivial), fColor(that.fColor) {
    if (that.fColorFragmentProcessor) {
        fColorFragmentProcessor = that.fColorFragmentProcessor->clone();
        SkASSERT(fColorFragmentProcessor);
    }
    if (that.fCoverageFragmentProcessor) {
        fCoverageFragmentProcessor = that.fCoverageFragmentProcessor->clone();
        SkASSERT(fCoverageFragmentProcessor);
    }
}

void GrPaint::setPorterDuffXPFactory(SkBlendMode mode) {
    this->setXPFactory(GrPorterDuffXPFactory::Get(mode));
}

void GrPaint::setCoverageSetOpXPFactory(SkRegion::Op regionOp, bool invertCoverage) {
    this->setXPFactory(GrCoverageSetOpXPFactory::Get(regionOp, invertCoverage));
}

bool GrPaint::isConstantBlendedColor(SkPMColor4f* constantColor) const {
    static const GrXPFactory* kSrc = GrPorterDuffXPFactory::Get(SkBlendMode::kSrc);
    static const GrXPFactory* kClear = GrPorterDuffXPFactory::Get(SkBlendMode::kClear);
    FfiPMColor4f out{};
    if (skia_rs_ganesh_glsl_paint_is_constant_blended_color(kClear == fXPFactory,
                                                            kSrc == fXPFactory,
                                                            fXPFactory == nullptr,
                                                            this->hasColorFragmentProcessor(),
                                                            to_ffi_color(fColor),
                                                            &out)) {
        *constantColor = from_ffi_color(out);
        return true;
    }
    return false;
}
