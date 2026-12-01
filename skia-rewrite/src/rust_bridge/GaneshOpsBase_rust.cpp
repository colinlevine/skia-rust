/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/ops/GrOp.cpp
 *   - src/gpu/ganesh/ops/GrMeshDrawOp.cpp
 *   - src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.cpp
 *   - src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelperWithStencil.cpp
 *   - src/gpu/ganesh/ops/ClearOp.cpp
 *   - src/gpu/ganesh/ops/DrawableOp.cpp
 *
 * Delegates quad overflow validation, pattern helper vertex counts,
 * fixed-function flag computation, helper compatibility, dump formatting,
 * and ClearOp scissor/buffer combine rules to safe Rust (`skia-rs-ganesh-ops-draw`).
 */

#include "include/core/SkDrawable.h"
#include "include/core/SkRect.h"
#include "include/core/SkString.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMath.h"
#include "include/private/SkTo.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrDstProxyView.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrOpsRenderPass.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/ops/ClearOp.h"
#include "src/gpu/ganesh/ops/DrawableOp.h"
#include "src/gpu/ganesh/ops/GrMeshDrawOp.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelperWithStencil.h"

#include <array>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <utility>

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);

struct FfiClearOpState {
    int32_t scissor_rect[4];
    bool scissor_enabled;
    float color[4];
    bool stencil_inside_mask;
    uint32_t buffer;
};

static void append_to_skstring(void* ctx, const char* data, size_t len) {
    static_cast<SkString*>(ctx)->append(data, len);
}

extern "C" {
bool skia_rs_ganesh_ops_draw_combined_quad_count_will_overflow(uint32_t aa_type,
                                                               bool will_be_upgraded_to_aa,
                                                               int32_t combined_quad_count);
int32_t skia_rs_ganesh_ops_draw_pattern_helper_vertex_count(int32_t vertices_per_repetition,
                                                            int32_t repeat_count);
uint32_t skia_rs_ganesh_ops_draw_simple_helper_fixed_function_flags(uint32_t aa_type);
uint32_t skia_rs_ganesh_ops_draw_simple_helper_with_stencil_fixed_function_flags(uint32_t aa_type,
                                                                                 bool has_stencil);
bool skia_rs_ganesh_ops_draw_simple_helper_is_compatible(bool has_procs_a,
                                                         bool has_procs_b,
                                                         bool procs_equal,
                                                         uint32_t pipeline_flags_a,
                                                         uint32_t pipeline_flags_b,
                                                         uint32_t aa_type_a,
                                                         uint32_t aa_type_b,
                                                         bool ignore_aa_type);
bool skia_rs_ganesh_ops_draw_color_needs_wide(float r, float g, float b, float a);
void skia_rs_ganesh_ops_draw_dump_simple_helper_info(const char* processor_dump,
                                                     uint32_t aa_type,
                                                     uint32_t pipeline_flags,
                                                     FfiStrCallback out_cb,
                                                     void* out_ctx);
void skia_rs_ganesh_ops_draw_dump_simple_helper_with_stencil_info(const char* base_dump,
                                                                  bool has_stencil_ptr,
                                                                  FfiStrCallback out_cb,
                                                                  void* out_ctx);
int32_t skia_rs_ganesh_ops_draw_clear_op_combine(FfiClearOpState* a, const FfiClearOpState* b);
}

}  // anonymous namespace

// ============================================================================
// GrOp
// ============================================================================

std::atomic<uint32_t> GrOp::gCurrOpClassID{GrOp::kIllegalOpID + 1};
std::atomic<uint32_t> GrOp::gCurrOpUniqueID{GrOp::kIllegalOpID + 1};

GrOp::GrOp(uint32_t classID) : fClassID(classID) {
    SkASSERT(classID == SkToU32(fClassID));
    SkASSERT(classID);
    SkDEBUGCODE(fBoundsFlags = kUninitialized_BoundsFlag);
}

GrOp::CombineResult GrOp::combineIfPossible(GrOp* that, SkArenaAlloc* alloc, const GrCaps& caps) {
    SkASSERT(this != that);
    if (this->classID() != that->classID()) {
        return CombineResult::kCannotCombine;
    }
    auto result = this->onCombineIfPossible(that, alloc, caps);
    if (result == CombineResult::kMerged) {
        this->joinBounds(*that);
    }
    return result;
}

void GrOp::chainConcat(GrOp::Owner next) {
    SkASSERT(next);
    SkASSERT(this->classID() == next->classID());
    SkASSERT(this->isChainTail());
    SkASSERT(next->isChainHead());
    fNextInChain = std::move(next);
    fNextInChain->fPrevInChain = this;
}

GrOp::Owner GrOp::cutChain() {
    if (fNextInChain) {
        fNextInChain->fPrevInChain = nullptr;
        return std::move(fNextInChain);
    }
    return nullptr;
}

void GrOp::prePrepare(GrRecordingContext* context,
                      const GrSurfaceProxyView& dstView,
                      GrAppliedClip* clip,
                      const GrDstProxyView& dstProxyView,
                      GrXferBarrierFlags renderPassXferBarriers,
                      GrLoadOp colorLoadOp) {
    TRACE_EVENT0_ALWAYS("skia.gpu", TRACE_STR_STATIC(name()));
    this->onPrePrepare(context, dstView, clip, dstProxyView, renderPassXferBarriers, colorLoadOp);
}

bool GrOp::prepare(GrOpFlushState* state) {
    TRACE_EVENT0_ALWAYS("skia.gpu", TRACE_STR_STATIC(name()));
    return this->onPrepare(state);
}

bool GrOp::execute(GrOpFlushState* state, const SkRect& chainBounds) {
    TRACE_EVENT0_ALWAYS("skia.gpu", TRACE_STR_STATIC(name()));
    return this->onExecute(state, chainBounds);
}

#ifdef SK_DEBUG
void GrOp::validateChain(GrOp* expectedTail) const {
    SkASSERT(this->isChainHead());
    uint32_t classID = this->classID();
    const GrOp* op = this;
    while (op) {
        SkASSERT(op == this || (op->prevInChain() && op->prevInChain()->nextInChain() == op));
        SkASSERT(classID == op->classID());
        if (op->nextInChain()) {
            SkASSERT(op->nextInChain()->prevInChain() == op);
            SkASSERT(op != expectedTail);
        } else {
            SkASSERT(!expectedTail || op == expectedTail);
        }
        op = op->nextInChain();
    }
}
#endif

// ============================================================================
// GrMeshDrawOp
// ============================================================================

GrMeshDrawOp::GrMeshDrawOp(uint32_t classID) : INHERITED(classID) {}

bool GrMeshDrawOp::onPrepare(GrOpFlushState* state) { return this->onPrepareDraws(state); }

void GrMeshDrawOp::createProgramInfo(GrMeshDrawTarget* target) {
    this->createProgramInfo(&target->caps(),
                            target->allocator(),
                            target->writeView(),
                            target->usesMSAASurface(),
                            target->detachAppliedClip(),
                            target->dstProxyView(),
                            target->renderPassBarriers(),
                            target->colorLoadOp());
}

bool GrMeshDrawOp::CombinedQuadCountWillOverflow(GrAAType aaType,
                                                 bool willBeUpgradedToAA,
                                                 int combinedQuadCount) {
    return skia_rs_ganesh_ops_draw_combined_quad_count_will_overflow(
            static_cast<uint32_t>(aaType), willBeUpgradedToAA, combinedQuadCount);
}

void GrMeshDrawOp::onPrePrepareDraws(GrRecordingContext* context,
                                     const GrSurfaceProxyView& writeView,
                                     GrAppliedClip* clip,
                                     const GrDstProxyView& dstProxyView,
                                     GrXferBarrierFlags renderPassXferBarriers,
                                     GrLoadOp colorLoadOp) {
    SkArenaAlloc* arena = context->priv().recordTimeAllocator();
    bool usesMSAASurface = writeView.asRenderTargetProxy()->numSamples() > 1;
    GrAppliedClip appliedClip = clip ? std::move(*clip) : GrAppliedClip::Disabled();

    this->createProgramInfo(context->priv().caps(),
                            arena,
                            writeView,
                            usesMSAASurface,
                            std::move(appliedClip),
                            dstProxyView,
                            renderPassXferBarriers,
                            colorLoadOp);

    context->priv().recordProgramInfo(this->programInfo());
}

GrMeshDrawOp::PatternHelper::PatternHelper(GrMeshDrawTarget* target,
                                           GrPrimitiveType primitiveType,
                                           size_t vertexStride,
                                           sk_sp<const GrBuffer> indexBuffer,
                                           int verticesPerRepetition,
                                           int indicesPerRepetition,
                                           int repeatCount,
                                           int maxRepetitions) {
    this->init(target,
               primitiveType,
               vertexStride,
               std::move(indexBuffer),
               verticesPerRepetition,
               indicesPerRepetition,
               repeatCount,
               maxRepetitions);
}

void GrMeshDrawOp::PatternHelper::init(GrMeshDrawTarget* target,
                                       GrPrimitiveType primitiveType,
                                       size_t vertexStride,
                                       sk_sp<const GrBuffer> indexBuffer,
                                       int verticesPerRepetition,
                                       int indicesPerRepetition,
                                       int repeatCount,
                                       int maxRepetitions) {
    SkASSERT(target);
    if (!indexBuffer) {
        return;
    }

    int vertexCount = skia_rs_ganesh_ops_draw_pattern_helper_vertex_count(verticesPerRepetition,
                                                                          repeatCount);
    if (vertexCount < 0) {
        return;
    }

    sk_sp<const GrBuffer> vertexBuffer;
    int firstVertex;
    fVertices = target->makeVertexSpace(vertexStride, vertexCount, &vertexBuffer, &firstVertex);
    if (!fVertices) {
        SkDebugf("Vertices could not be allocated for patterned rendering.");
        return;
    }
    SkASSERT(vertexBuffer);
    fMesh = target->allocMesh();
    fPrimitiveType = primitiveType;

    SkASSERT(maxRepetitions ==
             static_cast<int>(indexBuffer->size() / (sizeof(uint16_t) * indicesPerRepetition)));
    fMesh->setIndexedPatterned(std::move(indexBuffer),
                               indicesPerRepetition,
                               repeatCount,
                               maxRepetitions,
                               std::move(vertexBuffer),
                               verticesPerRepetition,
                               firstVertex);
}

void GrMeshDrawOp::PatternHelper::recordDraw(GrMeshDrawTarget* target,
                                             const GrGeometryProcessor* gp) const {
    target->recordDraw(gp, fMesh, 1, fPrimitiveType);
}

void GrMeshDrawOp::PatternHelper::recordDraw(
        GrMeshDrawTarget* target,
        const GrGeometryProcessor* gp,
        const GrSurfaceProxy* const primProcProxies[]) const {
    target->recordDraw(gp, fMesh, 1, primProcProxies, fPrimitiveType);
}

GrMeshDrawOp::QuadHelper::QuadHelper(GrMeshDrawTarget* target,
                                     size_t vertexStride,
                                     int quadsToDraw) {
    sk_sp<const GrGpuBuffer> indexBuffer = target->resourceProvider()->refNonAAQuadIndexBuffer();
    if (!indexBuffer) {
        SkDebugf("Could not get quad index buffer.");
        return;
    }
    this->init(target,
               GrPrimitiveType::kTriangles,
               vertexStride,
               std::move(indexBuffer),
               GrResourceProvider::NumVertsPerNonAAQuad(),
               GrResourceProvider::NumIndicesPerNonAAQuad(),
               quadsToDraw,
               GrResourceProvider::MaxNumNonAAQuads());
}

// ============================================================================
// GrSimpleMeshDrawOpHelper
// ============================================================================

GrSimpleMeshDrawOpHelper::GrSimpleMeshDrawOpHelper(GrProcessorSet* processorSet,
                                                   GrAAType aaType,
                                                   InputFlags inputFlags)
        : fProcessors(processorSet)
        , fPipelineFlags((GrPipeline::InputFlags)inputFlags)
        , fAAType((int)aaType)
        , fUsesLocalCoords(false)
        , fCompatibleWithCoverageAsAlpha(false) {
    SkDEBUGCODE(fDidAnalysis = false);
    SkDEBUGCODE(fMadePipeline = false);
}

GrSimpleMeshDrawOpHelper::~GrSimpleMeshDrawOpHelper() {
    if (fProcessors) {
        fProcessors->~GrProcessorSet();
    }
}

GrDrawOp::FixedFunctionFlags GrSimpleMeshDrawOpHelper::fixedFunctionFlags() const {
    return static_cast<GrDrawOp::FixedFunctionFlags>(
            skia_rs_ganesh_ops_draw_simple_helper_fixed_function_flags(
                    static_cast<uint32_t>(this->aaType())));
}

bool GrSimpleMeshDrawOpHelper::isCompatible(const GrSimpleMeshDrawOpHelper& that,
                                            const GrCaps& caps,
                                            const SkRect& thisBounds,
                                            const SkRect& thatBounds,
                                            bool ignoreAAType) const {
    bool hasA = SkToBool(fProcessors);
    bool hasB = SkToBool(that.fProcessors);
    bool procsEqual = (hasA && hasB) ? (*fProcessors == *that.fProcessors) : true;
#ifdef SK_DEBUG
    if (ignoreAAType && hasA == hasB && procsEqual) {
        SkASSERT(fAAType == that.fAAType ||
                 GrMeshDrawOp::CanUpgradeAAOnMerge(this->aaType(), that.aaType()));
    }
#endif
    bool result = skia_rs_ganesh_ops_draw_simple_helper_is_compatible(
            hasA,
            hasB,
            procsEqual,
            static_cast<uint32_t>(fPipelineFlags),
            static_cast<uint32_t>(that.fPipelineFlags),
            static_cast<uint32_t>(this->aaType()),
            static_cast<uint32_t>(that.aaType()),
            ignoreAAType);
    SkASSERT(!result || fCompatibleWithCoverageAsAlpha == that.fCompatibleWithCoverageAsAlpha);
    SkASSERT(!result || fUsesLocalCoords == that.fUsesLocalCoords);
    return result;
}

GrProcessorSet::Analysis GrSimpleMeshDrawOpHelper::finalizeProcessors(
        const GrCaps& caps,
        const GrAppliedClip* clip,
        GrClampType clampType,
        GrProcessorAnalysisCoverage geometryCoverage,
        SkPMColor4f* geometryColor,
        bool* wideColor) {
    GrProcessorAnalysisColor color = *geometryColor;
    auto result = this->finalizeProcessors(caps, clip, clampType, geometryCoverage, &color);
    color.isConstant(geometryColor);
    if (wideColor) {
        *wideColor = skia_rs_ganesh_ops_draw_color_needs_wide(
                geometryColor->fR, geometryColor->fG, geometryColor->fB, geometryColor->fA);
    }
    return result;
}

GrProcessorSet::Analysis GrSimpleMeshDrawOpHelper::finalizeProcessors(
        const GrCaps& caps,
        const GrAppliedClip* clip,
        const GrUserStencilSettings* userStencil,
        GrClampType clampType,
        GrProcessorAnalysisCoverage geometryCoverage,
        GrProcessorAnalysisColor* geometryColor) {
    SkDEBUGCODE(fDidAnalysis = true);
    GrProcessorSet::Analysis analysis;
    if (fProcessors) {
        GrProcessorAnalysisCoverage coverage = geometryCoverage;
        if (GrProcessorAnalysisCoverage::kNone == coverage) {
            coverage = (clip && clip->hasCoverageFragmentProcessor())
                               ? GrProcessorAnalysisCoverage::kSingleChannel
                               : GrProcessorAnalysisCoverage::kNone;
        }
        SkPMColor4f overrideColor;
        analysis = fProcessors->finalize(
                *geometryColor, coverage, clip, userStencil, caps, clampType, &overrideColor);
        if (analysis.inputColorIsOverridden()) {
            *geometryColor = overrideColor;
        }
    } else {
        analysis = GrProcessorSet::EmptySetAnalysis();
    }
    fUsesLocalCoords = analysis.usesLocalCoords();
    fCompatibleWithCoverageAsAlpha = analysis.isCompatibleWithCoverageAsAlpha();
    return analysis;
}

const GrPipeline* GrSimpleMeshDrawOpHelper::CreatePipeline(const GrCaps* caps,
                                                           SkArenaAlloc* arena,
                                                           skgpu::Swizzle writeViewSwizzle,
                                                           GrAppliedClip&& appliedClip,
                                                           const GrDstProxyView& dstProxyView,
                                                           GrProcessorSet&& processorSet,
                                                           GrPipeline::InputFlags pipelineFlags) {
    GrPipeline::InitArgs pipelineArgs;
    pipelineArgs.fInputFlags = pipelineFlags;
    pipelineArgs.fCaps = caps;
    pipelineArgs.fDstProxyView = dstProxyView;
    pipelineArgs.fWriteSwizzle = writeViewSwizzle;

    return arena->make<GrPipeline>(
            pipelineArgs, std::move(processorSet), std::move(appliedClip));
}

const GrPipeline* GrSimpleMeshDrawOpHelper::CreatePipeline(GrOpFlushState* flushState,
                                                           GrProcessorSet&& processorSet,
                                                           GrPipeline::InputFlags pipelineFlags) {
    return CreatePipeline(&flushState->caps(),
                          flushState->allocator(),
                          flushState->writeView().swizzle(),
                          flushState->detachAppliedClip(),
                          flushState->dstProxyView(),
                          std::move(processorSet),
                          pipelineFlags);
}

const GrPipeline* GrSimpleMeshDrawOpHelper::createPipeline(GrOpFlushState* flushState) {
    return CreatePipeline(&flushState->caps(),
                          flushState->allocator(),
                          flushState->writeView().swizzle(),
                          flushState->detachAppliedClip(),
                          flushState->dstProxyView(),
                          this->detachProcessorSet(),
                          this->pipelineFlags());
}

const GrPipeline* GrSimpleMeshDrawOpHelper::createPipeline(const GrCaps* caps,
                                                           SkArenaAlloc* arena,
                                                           skgpu::Swizzle writeViewSwizzle,
                                                           GrAppliedClip&& appliedClip,
                                                           const GrDstProxyView& dstProxyView) {
    return GrSimpleMeshDrawOpHelper::CreatePipeline(caps,
                                                    arena,
                                                    writeViewSwizzle,
                                                    std::move(appliedClip),
                                                    dstProxyView,
                                                    this->detachProcessorSet(),
                                                    this->pipelineFlags());
}

GrProgramInfo* GrSimpleMeshDrawOpHelper::CreateProgramInfo(
        const GrCaps* caps,
        SkArenaAlloc* arena,
        const GrSurfaceProxyView& writeView,
        bool usesMSAASurface,
        GrAppliedClip&& appliedClip,
        const GrDstProxyView& dstProxyView,
        GrGeometryProcessor* geometryProcessor,
        GrProcessorSet&& processorSet,
        GrPrimitiveType primitiveType,
        GrXferBarrierFlags renderPassXferBarriers,
        GrLoadOp colorLoadOp,
        GrPipeline::InputFlags pipelineFlags,
        const GrUserStencilSettings* stencilSettings) {
    auto pipeline = CreatePipeline(caps,
                                   arena,
                                   writeView.swizzle(),
                                   std::move(appliedClip),
                                   dstProxyView,
                                   std::move(processorSet),
                                   pipelineFlags);

    return CreateProgramInfo(caps,
                             arena,
                             pipeline,
                             writeView,
                             usesMSAASurface,
                             geometryProcessor,
                             primitiveType,
                             renderPassXferBarriers,
                             colorLoadOp,
                             stencilSettings);
}

GrProgramInfo* GrSimpleMeshDrawOpHelper::CreateProgramInfo(
        const GrCaps* caps,
        SkArenaAlloc* arena,
        const GrPipeline* pipeline,
        const GrSurfaceProxyView& writeView,
        bool usesMSAASurface,
        GrGeometryProcessor* geometryProcessor,
        GrPrimitiveType primitiveType,
        GrXferBarrierFlags xferBarrierFlags,
        GrLoadOp colorLoadOp,
        const GrUserStencilSettings* stencilSettings) {
    return arena->make<GrProgramInfo>(*caps,
                                      writeView,
                                      usesMSAASurface,
                                      pipeline,
                                      stencilSettings,
                                      geometryProcessor,
                                      primitiveType,
                                      xferBarrierFlags,
                                      colorLoadOp);
}

GrProgramInfo* GrSimpleMeshDrawOpHelper::createProgramInfo(
        const GrCaps* caps,
        SkArenaAlloc* arena,
        const GrSurfaceProxyView& writeView,
        bool usesMSAASurface,
        GrAppliedClip&& appliedClip,
        const GrDstProxyView& dstProxyView,
        GrGeometryProcessor* gp,
        GrPrimitiveType primType,
        GrXferBarrierFlags renderPassXferBarriers,
        GrLoadOp colorLoadOp) {
    return CreateProgramInfo(caps,
                             arena,
                             writeView,
                             usesMSAASurface,
                             std::move(appliedClip),
                             dstProxyView,
                             gp,
                             this->detachProcessorSet(),
                             primType,
                             renderPassXferBarriers,
                             colorLoadOp,
                             this->pipelineFlags());
}

#if defined(GPU_TEST_UTILS)
SkString GrSimpleMeshDrawOpHelper::dumpInfo() const {
    const GrProcessorSet& processors = fProcessors ? *fProcessors : GrProcessorSet::EmptySet();
    SkString procDump = processors.dumpProcessors();
    SkString result;
    skia_rs_ganesh_ops_draw_dump_simple_helper_info(procDump.c_str(),
                                                    static_cast<uint32_t>(this->aaType()),
                                                    static_cast<uint32_t>(fPipelineFlags),
                                                    append_to_skstring,
                                                    &result);
    return result;
}
#endif

// ============================================================================
// GrSimpleMeshDrawOpHelperWithStencil
// ============================================================================

GrSimpleMeshDrawOpHelperWithStencil::GrSimpleMeshDrawOpHelperWithStencil(
        GrProcessorSet* processorSet,
        GrAAType aaType,
        const GrUserStencilSettings* stencilSettings,
        InputFlags inputFlags)
        : INHERITED(processorSet, aaType, inputFlags)
        , fStencilSettings(stencilSettings ? stencilSettings : &GrUserStencilSettings::kUnused) {}

GrDrawOp::FixedFunctionFlags GrSimpleMeshDrawOpHelperWithStencil::fixedFunctionFlags() const {
    return static_cast<GrDrawOp::FixedFunctionFlags>(
            skia_rs_ganesh_ops_draw_simple_helper_with_stencil_fixed_function_flags(
                    static_cast<uint32_t>(this->aaType()),
                    fStencilSettings != &GrUserStencilSettings::kUnused));
}

GrProcessorSet::Analysis GrSimpleMeshDrawOpHelperWithStencil::finalizeProcessors(
        const GrCaps& caps,
        const GrAppliedClip* clip,
        GrClampType clampType,
        GrProcessorAnalysisCoverage geometryCoverage,
        SkPMColor4f* geometryColor,
        bool* wideColor) {
    GrProcessorAnalysisColor color = *geometryColor;
    auto result = this->finalizeProcessors(caps, clip, clampType, geometryCoverage, &color);
    color.isConstant(geometryColor);
    if (wideColor) {
        *wideColor = skia_rs_ganesh_ops_draw_color_needs_wide(
                geometryColor->fR, geometryColor->fG, geometryColor->fB, geometryColor->fA);
    }
    return result;
}

bool GrSimpleMeshDrawOpHelperWithStencil::isCompatible(
        const GrSimpleMeshDrawOpHelperWithStencil& that,
        const GrCaps& caps,
        const SkRect& thisBounds,
        const SkRect& thatBounds,
        bool ignoreAAType) const {
    return INHERITED::isCompatible(that, caps, thisBounds, thatBounds, ignoreAAType) &&
           fStencilSettings == that.fStencilSettings;
}

GrProgramInfo* GrSimpleMeshDrawOpHelperWithStencil::createProgramInfoWithStencil(
        const GrCaps* caps,
        SkArenaAlloc* arena,
        const GrSurfaceProxyView& writeView,
        bool usesMSAASurface,
        GrAppliedClip&& appliedClip,
        const GrDstProxyView& dstProxyView,
        GrGeometryProcessor* gp,
        GrPrimitiveType primType,
        GrXferBarrierFlags renderPassXferBarriers,
        GrLoadOp colorLoadOp) {
    return CreateProgramInfo(caps,
                             arena,
                             writeView,
                             usesMSAASurface,
                             std::move(appliedClip),
                             dstProxyView,
                             gp,
                             this->detachProcessorSet(),
                             primType,
                             renderPassXferBarriers,
                             colorLoadOp,
                             this->pipelineFlags(),
                             this->stencilSettings());
}

#if defined(GPU_TEST_UTILS)
SkString GrSimpleMeshDrawOpHelperWithStencil::dumpInfo() const {
    SkString base = INHERITED::dumpInfo();
    SkString result;
    skia_rs_ganesh_ops_draw_dump_simple_helper_with_stencil_info(
            base.c_str(), fStencilSettings != nullptr, append_to_skstring, &result);
    return result;
}
#endif

// ============================================================================
// ClearOp & DrawableOp
// ============================================================================

namespace skgpu::ganesh {

GrOp::Owner ClearOp::MakeColor(GrRecordingContext* context,
                               const GrScissorState& scissor,
                               std::array<float, 4> color) {
    return GrOp::Make<ClearOp>(context, Buffer::kColor, scissor, color, false);
}

GrOp::Owner ClearOp::MakeStencilClip(GrRecordingContext* context,
                                     const GrScissorState& scissor,
                                     bool insideMask) {
    return GrOp::Make<ClearOp>(
            context, Buffer::kStencilClip, scissor, std::array<float, 4>(), insideMask);
}

ClearOp::ClearOp(Buffer buffer,
                 const GrScissorState& scissor,
                 std::array<float, 4> color,
                 bool insideMask)
        : GrOp(ClassID())
        , fScissor(scissor)
        , fColor(color)
        , fStencilInsideMask(insideMask)
        , fBuffer(buffer) {
    this->setBounds(SkRect::Make(scissor.rect()), HasAABloat::kNo, IsHairline::kNo);
}

GrOp::CombineResult ClearOp::onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps&) {
    auto other = t->cast<ClearOp>();
    auto to_ffi = [](const ClearOp& op) -> FfiClearOpState {
        SkIRect r = op.fScissor.rect();
        return FfiClearOpState{
                {r.fLeft, r.fTop, r.fRight, r.fBottom},
                op.fScissor.enabled(),
                {op.fColor[0], op.fColor[1], op.fColor[2], op.fColor[3]},
                op.fStencilInsideMask,
                static_cast<uint32_t>(op.fBuffer),
        };
    };
    FfiClearOpState a = to_ffi(*this);
    FfiClearOpState b = to_ffi(*other);
    int32_t res = skia_rs_ganesh_ops_draw_clear_op_combine(&a, &b);
    if (res == static_cast<int32_t>(CombineResult::kMerged)) {
        if (a.scissor_enabled) {
            if (other->fScissor.enabled() &&
                other->fScissor.rect() == SkIRect::MakeLTRB(a.scissor_rect[0],
                                                            a.scissor_rect[1],
                                                            a.scissor_rect[2],
                                                            a.scissor_rect[3])) {
                fScissor = other->fScissor;
            }
        } else {
            fScissor.setDisabled();
        }
        fColor = {a.color[0], a.color[1], a.color[2], a.color[3]};
        fStencilInsideMask = a.stencil_inside_mask;
        fBuffer = static_cast<Buffer>(a.buffer);
    }
    return static_cast<CombineResult>(res);
}

bool ClearOp::onExecute(GrOpFlushState* state, const SkRect& chainBounds) {
    SkASSERT(state->opsRenderPass());
    if (fBuffer & Buffer::kColor) {
        state->opsRenderPass()->clear(fScissor, fColor);
    }
    if (fBuffer & Buffer::kStencilClip) {
        state->opsRenderPass()->clearStencilClip(fScissor, fStencilInsideMask);
    }
    return true;
}

GrOp::Owner DrawableOp::Make(GrRecordingContext* context,
                             std::unique_ptr<SkDrawable::GpuDrawHandler> drawable,
                             const SkRect& bounds) {
    return GrOp::Make<DrawableOp>(context, std::move(drawable), bounds);
}

DrawableOp::DrawableOp(std::unique_ptr<SkDrawable::GpuDrawHandler> drawable, const SkRect& bounds)
        : GrOp(ClassID()), fDrawable(std::move(drawable)) {
    this->setBounds(bounds, HasAABloat::kNo, IsHairline::kNo);
}

bool DrawableOp::onExecute(GrOpFlushState* state, const SkRect& chainBounds) {
    SkASSERT(state->opsRenderPass());
    return state->opsRenderPass()->executeDrawable(std::move(fDrawable));
}

}  // namespace skgpu::ganesh
