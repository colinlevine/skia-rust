/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-tasks` (DrawContext, DrawList, DrawListLayer, DrawPass, DrawWriter).

#include "src/gpu/graphite/draw/DrawContext.h"
#include "src/gpu/graphite/draw/DrawList.h"
#include "src/gpu/graphite/draw/DrawListLayer.h"
#include "src/gpu/graphite/draw/DrawPass.h"
#include "src/gpu/graphite/draw/DrawWriter.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkColorType.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/private/SkAssert.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkLog.h"
#include "src/core/SkColorData.h"
#include "src/core/SkSafetyChecks.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/graphite/AtlasProvider.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/ComputePathAtlas.h"
#include "src/gpu/graphite/DrawCommands.h"
#include "src/gpu/graphite/Image_Graphite.h"
#include "src/gpu/graphite/KeyContext.h"
#include "src/gpu/graphite/PaintParams.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/PipelineCreationTask.h"
#include "src/gpu/graphite/PipelineManager.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/Resource.h"  // IWYU pragma: keep
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/gpu/graphite/Texture.h"  // IWYU pragma: keep
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureProxyView.h"
#include "src/gpu/graphite/TextureUtils.h"
#include "src/gpu/graphite/buffer/Buffer.h"
#include "src/gpu/graphite/draw/DrawListBase.h"
#include "src/gpu/graphite/draw/DrawOrder.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/geom/Geometry.h"
#include "src/gpu/graphite/geom/Rect.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/task/ComputeTask.h"
#include "src/gpu/graphite/task/DrawTask.h"
#include "src/gpu/graphite/task/RenderPassTask.h"
#include "src/gpu/graphite/task/Task.h"
#include "src/gpu/graphite/task/UploadTask.h"
#include "src/rust_bridge/gen/skia_rs_graphite_tasks.h"

#include <cstdint>
#include <utility>

namespace {

static_assert(static_cast<int>(kUnknown_SkAlphaType) == 0 &&
              static_cast<int>(kUnpremul_SkAlphaType) == 3);
static_assert(static_cast<uint8_t>(skgpu::graphite::BarrierType::kNone) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::BarrierType::kReadDstFromInput) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::PrimitiveType::kTriangles) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::PrimitiveType::kPoints) == 2);

#ifndef SKIA_RS_U_FfiIRect_anonymous_to_rs_const_SkIRect_02e516
#define SKIA_RS_U_FfiIRect_anonymous_to_rs_const_SkIRect_02e516
inline FfiIRect to_rs(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_const_FfiIRect_a12f75
#define SKIA_RS_U_SkIRect_anonymous_from_rs_const_FfiIRect_a12f75
inline SkIRect from_rs(const FfiIRect& r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#endif

inline BufferBinding to_rs(const skgpu::graphite::BindBufferInfo& b) {
    return {reinterpret_cast<uintptr_t>(b.fBuffer), b.fOffset, b.fSize,
            b.fBuffer ? SkTo<uint32_t>(b.fBuffer->size()) : 0u};
}
inline skgpu::graphite::BindBufferInfo from_rs(const BufferBinding& b) {
    return {reinterpret_cast<const skgpu::graphite::Buffer*>(b.buffer_id), b.offset, b.size};
}

inline void apply_writer_transition(uint32_t transition,
                                    skgpu::graphite::DrawWriter& writer,
                                    const skgpu::graphite::RenderStep& step,
                                    const skgpu::graphite::DrawParams& params) {
    switch (transition) {
        case 1:
            writer.newPipelineState(step.primitiveType(), step.staticDataStride(),
                                    step.appendDataStride(params), step.getRenderStateFlags(),
                                    params.barrierBeforeDraws());
            break;
        case 2: writer.newDynamicState(); break;
        case 3: writer.flush(); break;
        default: break;
    }
}

inline bool check_proxy_ready(const skgpu::graphite::TextureProxy* p) {
    SkASSERT(p->textureInfo().isValid());
    if (p->isInstantiated()) {
        return true;
    }
    if (!skia_rs_graphite_tasks_draw_pass_is_proxy_ready(false, p->isLazy())) {
        SKIA_LOG_W("Cannot sample from an uninstantiated TextureProxy, label %s", p->label());
        return false;
    }
    return true;
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// DrawContext
// ============================================================================

sk_sp<DrawContext> DrawContext::Make(const Caps* caps, sk_sp<TextureProxy> target,
                                     SkISize deviceSize, const SkColorInfo& colorInfo,
                                     const SkSurfaceProps& props, bool allowUnpremul) {
    const bool hasTarget = target != nullptr;
    if (!skia_rs_graphite_tasks_draw_context_validate_make(
                hasTarget, static_cast<int32_t>(colorInfo.alphaType()), allowUnpremul,
                hasTarget && caps->isRenderable(target->textureInfo()),
                hasTarget && AreColorTypeAndFormatCompatible(colorInfo.colorType(), target->format()))) {
        return nullptr;
    }
    SkASSERT(target->isFullyLazy() || (target->dimensions().width() >= deviceSize.width() &&
                                       target->dimensions().height() >= deviceSize.height()));
    return sk_sp<DrawContext>(new DrawContext(caps, std::move(target), SkImageInfo::Make(deviceSize, colorInfo), props));
}

DrawContext::DrawContext(const Caps* caps, sk_sp<TextureProxy> target,
                         const SkImageInfo& ii, const SkSurfaceProps& props)
        : fTarget{target, ReadSwizzleForColorType(ii.colorType(), target->format())}
        , fImageInfo(ii)
        , fSurfaceProps(props)
        , fIsTexturable(caps->isTexturable(fTarget.proxy()->textureInfo()) && !fTarget.proxy()->isFullyLazy())
        , fDstReadStrategy(caps->getDstReadStrategy())
        , fSupportsHardwareAdvancedBlend(caps->supportsHardwareAdvancedBlending())
        , fAdvancedBlendsRequireBarrier(caps->blendEquationSupport() == Caps::BlendEquationSupport::kAdvancedNoncoherent)
        , fCurrentDrawTask(sk_make_sp<DrawTask>(fTarget.refProxy()))
        , fPendingDraws(caps->useDrawListLayer()
                                ? std::unique_ptr<DrawListBase>(std::make_unique<DrawListLayer>(
                                          caps->avoidDepthMode(), caps->storageBufferSupport()))
                                : std::unique_ptr<DrawListBase>(std::make_unique<DrawList>(
                                          caps->avoidDepthMode())))
        , fPendingUploads(std::make_unique<UploadList>())
        , fStorageContext(caps->resourceBindingRequirements(), caps->storageBufferSupport()) {
    SkASSERT(fDstReadStrategy != DstReadStrategy::kNoneRequired);
}

DrawContext::~DrawContext() { SkASSERT(fPendingScratchReads.empty()); }

void DrawContext::clear(const SkColor4f& clearColor) {
    this->resetForClearOrDiscard();
    fPendingDraws->reset(LoadOp::kClear, clearColor);
}

void DrawContext::discard() {
    this->resetForClearOrDiscard();
    fPendingDraws->reset(LoadOp::kDiscard);
}

void DrawContext::resetForClearOrDiscard() {
    SkASSERT(!fTarget.proxy()->isFullyLazy());
    if (fComputePathAtlas) { fComputePathAtlas->reset(); }
}

bool DrawContext::readsTexture(const TextureProxy* texture) const {
    return fPendingDraws->samplesTexture(texture) ||
           !fCurrentDrawTask->visitProxies([texture](const TextureProxy* o) { return texture != o; }, /*readsOnly=*/true);
}

std::pair<DrawParams*, Layer*> DrawContext::recordDraw(
        const Renderer* renderer, const Transform& localToDevice, const Geometry& geometry,
        const Clip& clip, DrawOrder ordering, UniquePaintParamsID paintID,
        SkEnumBitMask<DstUsage> dstUsage, PipelineDataGatherer* gatherer,
        const StrokeStyle* stroke, Layer* lastInsertion) {
    SkASSERTF(SkIRect::MakeSize(this->imageInfo().dimensions()).contains(clip.scissor()),
              "Image %dx%d, scissor %d,%d,%d,%d", this->imageInfo().width(), this->imageInfo().height(),
              clip.scissor().left(), clip.scissor().top(), clip.scissor().right(), clip.scissor().bottom());

    BarrierType barrier = BarrierType::kNone;
    if (SkToBool(dstUsage & (DstUsage::kDstReadRequired | DstUsage::kAdvancedBlend))) {
        barrier = static_cast<BarrierType>(skia_rs_graphite_tasks_draw_context_compute_barrier(
                static_cast<uint8_t>(fDstReadStrategy), static_cast<uint8_t>(dstUsage.value()),
                fSupportsHardwareAdvancedBlend, fAdvancedBlendsRequireBarrier));
    }

    return fPendingDraws->recordDraw(renderer, localToDevice, geometry, clip, ordering, paintID,
                                     dstUsage, barrier, gatherer, &fStorageContext, stroke, lastInsertion);
}

bool DrawContext::recordUpload(Recorder* recorder, const UploadSource& source,
                               std::unique_ptr<ConditionalUploadContext> condContext) {
    return fPendingUploads->recordUpload(recorder, source, std::move(condContext));
}

void DrawContext::recordDependency(sk_sp<Task> task) {
    SkASSERT(task);
    fCurrentDrawTask->addTask(std::move(task));
}

void DrawContext::stageScratchReadDependency(sk_sp<TextureProxy> proxy, sk_sp<Task> task) {
    SkASSERT(proxy && task);
    fPendingScratchReads.push_back({std::move(proxy), std::move(task)});
}

void DrawContext::commitScratchReadDependencies(Recorder* recorder) {
    if (fPendingScratchReads.empty()) { return; }
    SkASSERT(recorder && this->modifiesTarget());
    for (ScratchReadDependency& dep : fPendingScratchReads) {
        recorder->priv().addPendingRead(dep.proxy.get());
        this->recordDependency(std::move(dep.task));
    }
    fPendingScratchReads.clear();
}

PathAtlas* DrawContext::getComputePathAtlas(Recorder* recorder) {
    if (!fComputePathAtlas) {
        fComputePathAtlas = recorder->priv().getOrCreateAtlasProvider()->createComputePathAtlas(recorder);
    }
    return fComputePathAtlas.get();
}

void DrawContext::flush(Recorder* recorder) {
    if (fPendingUploads->size() > 0) {
        TRACE_EVENT_INSTANT1("skia.gpu", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD, "# uploads", fPendingUploads->size());
        fCurrentDrawTask->addTask(UploadTask::Make(fPendingUploads.get()));
        SkASSERT(fPendingUploads->size() == 0);
    }
    if (fComputePathAtlas) {
        ComputeTask::DispatchGroupList dispatches;
        if (fComputePathAtlas->recordDispatches(recorder, &dispatches)) {
            SkASSERT(fPendingDraws->hasCoverageMaskDraws());
            fCurrentDrawTask->addTask(ComputeTask::Make(std::move(dispatches)));
        }
        fComputePathAtlas->reset();
    }

    const SkIRect dstReadRoundOut = fPendingDraws->drawsReadDst()
            ? fPendingDraws->dstReadBounds().makeRoundOut().asSkIRect() : SkIRect::MakeEmpty();

    FfiDrawContextFlushPlan plan = skia_rs_graphite_tasks_draw_context_plan_flush(
            fPendingDraws->modifiesTarget(), fPendingDraws->renderStepCount(), fPendingDraws->avoidDepth(),
            static_cast<uint32_t>(fPendingDraws->depthStencilFlags().value()), fPendingDraws->drawsReadDst(),
            static_cast<uint8_t>(this->dstReadStrategy()), to_rs(dstReadRoundOut));
    if (!plan.should_snap_pass) { return; }

    const bool drawsRequireMSAA = fPendingDraws->drawsRequireMSAA();
    const SkEnumBitMask<DepthStencilFlags> dsFlags = static_cast<DepthStencilFlags>(plan.ds_flags);
    const DstReadStrategy drawPassDstReadStrategy = static_cast<DstReadStrategy>(plan.draw_pass_dst_read_strategy);
    const SkIRect dstCopyBounds = from_rs(plan.dst_copy_bounds);

    std::unique_ptr<DrawPass> pass = fPendingDraws->snapDrawPass(
            recorder, &fStorageContext, this, fTarget.refProxy(), this->imageInfo(),
            drawPassDstReadStrategy, dstCopyBounds);
    SkASSERT(!fPendingDraws->modifiesTarget());
    if (!pass) { return; }
    SkASSERT(fTarget.proxy() == pass->target());

    sk_sp<TextureProxy> dstCopy;
    if (plan.needs_dst_copy) {
        SkASSERT(drawPassDstReadStrategy == DstReadStrategy::kTextureCopy);
        TRACE_EVENT_INSTANT0("skia.gpu", "DrawPass requires dst copy", TRACE_EVENT_SCOPE_THREAD);
        sk_sp<Image> imageCopy = Image::Copy(recorder, this, fTarget, fImageInfo.colorInfo(), dstCopyBounds,
                                             Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kApprox, "DstCopy");
        if (!imageCopy) {
            SKIA_LOG_W("DrawContext::flush Image::Copy failed, draw pass dropped!");
            return;
        }
        dstCopy = imageCopy->textureProxyView().refProxy();
        SkASSERT(dstCopy);
    }

    const Caps* caps = recorder->priv().caps();
    auto [loadOp, storeOp] = pass->ops();
    TextureFormat format = TextureInfoPriv::ViewFormat(fTarget.proxy()->textureInfo());
    auto writeSwizzle = WriteSwizzleForColorType(this->colorInfo().colorType(), format);
    if (!writeSwizzle.has_value()) {
        writeSwizzle = Swizzle::RGBA();
        SKIA_LOG_W("No valid write swizzle for color type %d with format %s",
                   (int)this->colorInfo().colorType(), TextureFormatName(format));
    }
    RenderPassDesc desc = RenderPassDesc::Make(caps, fTarget.proxy()->textureInfo(), loadOp, storeOp,
                                               dsFlags, pass->clearColor(), drawsRequireMSAA,
                                               *writeSwizzle, drawPassDstReadStrategy);

    RenderPassTask::DrawPassList passes;
    passes.emplace_back(std::move(pass));
    fCurrentDrawTask->addTask(RenderPassTask::Make(
            std::move(passes), desc, fTarget.refProxy(), std::move(dstCopy), dstCopyBounds));
    if (fTarget.mipmapped() == Mipmapped::kYes && !GenerateMipmaps(recorder, this, fTarget.refProxy())) {
        SKIA_LOG_W("DrawContext::flush GenerateMipmaps failed, draw pass dropped!");
    }
}

sk_sp<Task> DrawContext::snapDrawTask() {
    if (!fCurrentDrawTask->hasTasks()) { return nullptr; }
    sk_sp<Task> snappedTask = std::move(fCurrentDrawTask);
    fCurrentDrawTask = sk_make_sp<DrawTask>(fTarget.refProxy());
    return snappedTask;
}

// ============================================================================
// DrawList & DrawListLayer
// ============================================================================

#define FINALIZE_AND_RETURN_DRAW_PASS(drawPass, bufferMgr, storageContext, recorder, drawContext) \
    do {                                                                                           \
        if ((bufferMgr)->hasMappingFailed()) {                                                     \
            SKIA_LOG_W("Failed to write necessary vertex/instance data for DrawPass, dropping!");  \
            this->reset(LoadOp::kLoad);                                                            \
            return nullptr;                                                                        \
        }                                                                                          \
        if (storageContext) {                                                                      \
            const bool hasData = !(storageContext)->isEmpty();                                     \
            auto storageRes = (storageContext)->finalize(recorder, drawContext);                   \
            if (hasData && !storageRes) SK_UNLIKELY {                                              \
                SKIA_LOG_W("Failed to write Storage Data for Draw pass, dropping!");               \
                this->reset(LoadOp::kLoad);                                                        \
                return nullptr;                                                                    \
            }                                                                                      \
            if (storageRes) { (drawPass)->setStorageResult(std::move(*storageRes)); }              \
        }                                                                                          \
        (drawPass)->fBounds = fPassBounds.roundOut().asSkIRect();                                  \
        (drawPass)->fPipelineDescs = fPipelineCache.detach();                                      \
        (drawPass)->fSampledTextures = fTextureDataCache.detachTextures();                         \
        TRACE_EVENT_INSTANT2("skia.gpu", "DrawPass Stats", TRACE_EVENT_SCOPE_THREAD,               \
                             "# commands", (drawPass)->fCommandList.count(),                       \
                             "# textures", (drawPass)->fSampledTextures.size());                   \
        this->reset(LoadOp::kLoad);                                                                \
        return drawPass;                                                                           \
    } while (false)

std::pair<DrawParams*, Layer*> DrawList::recordDraw(
        const Renderer* renderer, const Transform& localToDevice, const Geometry& geometry,
        const Clip& clip, DrawOrder ordering, UniquePaintParamsID paintID,
        SkEnumBitMask<DstUsage> dstUsage, BarrierType barrierBeforeDraws,
        PipelineDataGatherer* gatherer, StorageContext* storageContext,
        const StrokeStyle* stroke, Layer*) {
    SkASSERT(localToDevice.valid() && !geometry.isEmpty() && !clip.drawBounds().isEmptyNegativeOrNaN());
    SkASSERT(!(renderer->depthStencilFlags() & DepthStencilFlags::kStencil) ||
             ordering.stencilIndex() != DrawOrder::kUnassigned);
    SkASSERT((!renderer->requiresDepth() && paintID.isValid()) || !fAvoidDepth);

    const Draw& draw = fDraws.emplace_back(renderer, this->deduplicateTransform(localToDevice),
                                           geometry, clip, ordering, barrierBeforeDraws,
                                           SkToBool(dstUsage & DstUsage::kDstReadRequired), stroke);

    fRenderStepCount += renderer->numRenderSteps();
    for (int stepIndex = 0; stepIndex < draw.renderer()->numRenderSteps(); ++stepIndex) {
        const RenderStep* const step = draw.renderer()->steps()[stepIndex];
        const bool performsShading = step->performsShading() && paintID.isValid();
        if (storageContext && step->storageUniformStride() > 0) {
            storageContext->recordAlignment(step->storageUniformStride(), step->storageUniformAlignment());
        }
        gatherer->markOffsetAndAlign(performsShading, step->uniformAlignment());
        GraphicsPipelineCache::Index pipelineIndex = fPipelineCache.insert(
                {step->renderStepID(), performsShading ? paintID : UniquePaintParamsID::Invalid()});
        step->writeUniformsAndTextures(draw.drawParams(), gatherer);
        auto [combinedUniforms, combinedTextures] = gatherer->endCombinedData(performsShading);
        UniformDataCache::Index uniformIndex = combinedUniforms ? fUniformDataCache.insert(combinedUniforms)
                                                                : UniformDataCache::kInvalidIndex;
        TextureDataCache::Index textureIndex = combinedTextures ? fTextureDataCache.insert(combinedTextures)
                                                                : TextureDataCache::kInvalidIndex;
        fSortKeys.push_back({&draw, stepIndex, pipelineIndex, uniformIndex, textureIndex});
        gatherer->rewindForRenderStep();
    }

    fPassBounds.join(clip.drawBounds());
    fRequiresMSAA |= renderer->requiresMSAA();
    fDepthStencilFlags |= renderer->depthStencilFlags();
    if (dstUsage & DstUsage::kDstReadRequired) { fDstReadBounds.join(clip.drawBounds()); }
    SkDEBUGCODE(if (geometry.isCoverageMaskShape()) { fCoverageMaskShapeDrawCount++; })
    return {nullptr, nullptr};
}

std::unique_ptr<DrawPass> DrawList::snapDrawPass(Recorder* recorder, StorageContext* storageContext,
                                                 DrawContext* drawContext, sk_sp<TextureProxy> target,
                                                 const SkImageInfo& targetInfo,
                                                 DstReadStrategy dstReadStrategy,
                                                 const SkIRect& dstCopyBounds) {
    static_assert(sizeof(SortKey) == SkAlignTo(16 + sizeof(void*), alignof(SortKey)));
    skia_rs_graphite_tasks_draw_list_sort_keys(reinterpret_cast<::SortKey*>(fSortKeys.data()), fSortKeys.size());

    TRACE_EVENT0_ALWAYS("skia.gpu", "Snap DrawPass");
    TRACE_EVENT_INSTANT1("skia.gpu", "DrawList Stats", TRACE_EVENT_SCOPE_THREAD, "draw count", fDraws.count());

    std::unique_ptr<DrawPass> drawPass(new DrawPass(target, {fLoadOp, StoreOp::kStore}, fClearColor));
    DrawBufferManager* bufferMgr = recorder->priv().drawBufferManager();
    DrawWriter drawWriter(&drawPass->fCommandList, bufferMgr);
    GraphicsPipelineCache::Index lastPipeline = GraphicsPipelineCache::kInvalidIndex;
    const SkIRect targetBounds = SkIRect::MakeSize(targetInfo.dimensions());
    SkIRect lastScissor = targetBounds;

    SkASSERT(drawPass->fTarget->isFullyLazy() ||
             SkIRect::MakeSize(drawPass->fTarget->dimensions()).contains(lastScissor));
    drawPass->fCommandList.setScissor(lastScissor);

    const bool useStorageBuffers = recorder->priv().caps()->storageBufferSupport();
    UniformTracker uniformTracker(useStorageBuffers);
    if (storageContext) { storageContext->finalizePrecachedStorageData(); }

    const bool rebindTexturesOnPipelineChange = dstReadStrategy == DstReadStrategy::kTextureCopy;
    SkASSERT(dstCopyBounds.isEmpty() || rebindTexturesOnPipelineChange);
    CompressedPaintersOrder priorDrawPaintOrder{};
    drawPass->fPipelineDrawAreas.push_back_n(fPipelineCache.count(), 0.f);
    TextureTracker textureBindingTracker(&fTextureDataCache);

    for (const DrawList::SortKey& key : fSortKeys) {
        const DrawList::Draw& draw = key.draw();
        const RenderStep& renderStep = key.renderStep();
        drawPass->fPipelineDrawAreas[key.pipelineIndex()] += draw.drawParams().drawBounds().area();

        const bool uniformBindingChange = uniformTracker.writeUniforms(fUniformDataCache, bufferMgr, key.uniformIndex());
        const bool texTrackerChanged = textureBindingTracker.setCurrentTextureBindings(key.textureBindingIndex());
        std::optional<SkIRect> newScissor = renderStep.getScissor(draw.drawParams(), lastScissor, targetBounds, dstCopyBounds);

        FfiDrawStepStatePlan stepPlan = skia_rs_graphite_tasks_draw_list_plan_step(
                key.pipelineIndex(), lastPipeline, uniformBindingChange, texTrackerChanged,
                rebindTexturesOnPipelineChange, key.textureBindingIndex(), TextureDataCache::kInvalidIndex,
                newScissor.has_value(), static_cast<uint8_t>(draw.drawParams().barrierBeforeDraws()),
                draw.drawParams().order().paintOrder().bits(), priorDrawPaintOrder.bits());

        apply_writer_transition(stepPlan.writer_transition, drawWriter, renderStep, draw.drawParams());
        if (stepPlan.pipeline_change) {
            drawPass->fCommandList.bindGraphicsPipeline(key.pipelineIndex());
            lastPipeline = key.pipelineIndex();
        }
        if (stepPlan.state_change) {
            if (uniformBindingChange) { uniformTracker.bindUniforms(UniformSlot::kCombinedUniforms, &drawPass->fCommandList); }
            if (stepPlan.texture_bindings_change) { textureBindingTracker.bindTextures(&drawPass->fCommandList); }
            if (newScissor.has_value()) { drawPass->fCommandList.setScissor(*newScissor); lastScissor = *newScissor; }
        }

        renderStep.writeVertices(&drawWriter, storageContext, draw.drawParams(),
                                 useStorageBuffers ? uniformTracker.ssboIndex() : 0);
        if (bufferMgr->hasMappingFailed()) {
            SKIA_LOG_W("Failed to write necessary vertex/instance data for DrawPass, dropping!");
            this->reset(LoadOp::kLoad);
            return nullptr;
        }
        priorDrawPaintOrder = draw.drawParams().order().paintOrder();
    }
    drawWriter.flush();

    FINALIZE_AND_RETURN_DRAW_PASS(drawPass, bufferMgr, storageContext, recorder, drawContext);
}

void DrawList::reset(LoadOp op, SkColor4f clearColor) {
    SK_SCOPED_DISABLE_PARTITION_ALLOC_SAFETY_CHECKS;
    fSortKeys.clear();
    fDraws.reset();
    DrawListBase::reset(op, clearColor);
}

void DrawListLayer::reset(LoadOp loadOp, SkColor4f color) {
    SK_SCOPED_DISABLE_PARTITION_ALLOC_SAFETY_CHECKS;
    DrawListBase::reset(loadOp, color);
    fStorage.reset();
    fLayers.reset();
    fDrawCount = 0;
    fOrderCounter = CompressedPaintersOrder::First();
}

std::pair<Layer*, BindingList*> DrawListLayer::searchBackwards(
        const RenderStep* step, const LayerKey& key, SkEnumBitMask<BoundsFlags> testMask,
        const DrawParams* drawParams, CompressedPaintersOrder stop) {
    Rect::ComplementRect drawBounds{drawParams->drawBounds()};
    Layer* targetLayer = nullptr;
    Layer* current = fLayers.tail();
    for (int limit = 8; limit > 0 && current; --limit) {
        auto result = current->test(drawBounds, testMask);
        if (result & BoundsTestResult::kAllowedInLayer) { targetLayer = current; }
        if (!SkToBool(result & BoundsTestResult::kAllowedBeforeLayer) || current->fOrder == stop) { break; }
        current = current->fPrev;
    }
    SkASSERT(!targetLayer || targetLayer->fOrder >= stop);

    BindingList* targetMatch = nullptr;
    BindingList* forwardMerge = nullptr;
    if (targetLayer) {
        targetMatch = targetLayer->searchBinding(key);
    } else if (key.isSimpleShading() && fLayers.tail()) {
        if ((forwardMerge = fLayers.tail()->searchBinding(key))) {
            if (!forwardMerge->fKey.isEqual(key)) {
                forwardMerge = nullptr;
            } else if (!forwardMerge->fPrev && !forwardMerge->fNext) {
                targetLayer = fLayers.tail();
                targetMatch = forwardMerge;
                forwardMerge = nullptr;
            }
        }
    }

    if (!targetLayer) {
        fOrderCounter = fOrderCounter.next();
        targetLayer = fStorage.make<Layer>(fOrderCounter);
        if (forwardMerge) {
            fLayers.tail()->transfer(forwardMerge, targetLayer);
            targetMatch = forwardMerge;
        }
        fLayers.addToTail(targetLayer);
    }
    if (!targetMatch || !targetMatch->fKey.isEqual(key)) {
        targetMatch = targetLayer->addNewBinding(&fStorage, targetMatch, key, step);
    } else {
        SkASSERT(targetLayer->fBindings.isInList(targetMatch));
    }
    return {targetLayer, targetMatch};
}

BindingList* DrawListLayer::findOrCreateBindingInLayer(Layer* layer, BindingList* parent,
                                                       const RenderStep* step, const LayerKey& key) {
    SkASSERT(layer && (!parent || layer->fBindings.isInList(parent)));
    if (BindingList* match = layer->searchBinding(key, parent)) {
        if (match->fKey.isEqual(key)) { return match; }
        parent = match;
    }
    return layer->addNewBinding(&fStorage, parent, key, step);
}

std::pair<DrawParams*, Layer*> DrawListLayer::recordDraw(
        const Renderer* renderer, const Transform& localToDevice, const Geometry& geometry,
        const Clip& clip, DrawOrder ordering, UniquePaintParamsID paintID,
        SkEnumBitMask<DstUsage> dstUsage, BarrierType barrierBeforeDraws,
        PipelineDataGatherer* gatherer, StorageContext* storageContext,
        const StrokeStyle* stroke, Layer* lastInsertion) {
    SkASSERT(localToDevice.valid() && !geometry.isEmpty() && !clip.drawBounds().isEmptyNegativeOrNaN());
    SkASSERT((!renderer->requiresDepth() && paintID.isValid()) || !fAvoidDepth);

    const int numSteps = renderer->numRenderSteps();
    SkASSERT(numSteps <= Renderer::kMaxRenderSteps);
    uint32_t stepDsFlags[4] = {};
    uint8_t stepShadingBits = 0;
    for (int i = 0; i < numSteps; ++i) {
        const RenderStep* const s = renderer->steps()[i];
        stepDsFlags[i] = static_cast<uint32_t>(s->depthStencilFlags().value());
        if (s->performsShading()) { stepShadingBits |= static_cast<uint8_t>(1u << i); }
    }
    FfiDrawLayerPrep prep = skia_rs_graphite_tasks_draw_list_layer_prepare_draw(
            static_cast<uint32_t>(renderer->depthStencilFlags().value()), paintID.isValid(),
            static_cast<uint8_t>(dstUsage.value()), fAvoidDepth,
            static_cast<uint8_t>(barrierBeforeDraws), numSteps, stepDsFlags, stepShadingBits);
    SkEnumBitMask<BoundsFlags> testMask = static_cast<BoundsFlags>(prep.test_mask);

    DrawParams* drawParams = fStorage.make<DrawParams>(
            this->deduplicateTransform(localToDevice), geometry, clip, ordering, stroke,
            barrierBeforeDraws, SkToBool(dstUsage & DstUsage::kDstReadRequired));

    Layer* insertionLayer = nullptr;
    BindingList* lastStepBinding = nullptr;
    if (prep.can_jump_to_early_layer) {
        SkASSERT(!fAvoidDepth);
        insertionLayer = lastInsertion ? lastInsertion : fLayers.head();
    }

    SkEnumBitMask<BoundsFlags> allLayerMasks;
    for (int stepIndex = numSteps - 1; stepIndex >= 0; --stepIndex) {
        const RenderStep* const step = renderer->steps()[stepIndex];
        const bool performsShading = step->performsShading() && paintID.isValid();
        if (storageContext && step->storageUniformStride() > 0) {
            storageContext->recordAlignment(step->storageUniformStride(), step->storageUniformAlignment());
        }
        gatherer->markOffsetAndAlign(performsShading, step->uniformAlignment());
        GraphicsPipelineCache::Index pipelineIndex = fPipelineCache.insert(
                {step->renderStepID(), performsShading ? paintID : UniquePaintParamsID::Invalid()});
        step->writeUniformsAndTextures(*drawParams, gatherer);
        auto [combinedUniforms, combinedTextures] = gatherer->endCombinedData(performsShading);
        UniformDataCache::Index uniformIndex = combinedUniforms ? fUniformDataCache.insert(combinedUniforms)
                                                                : UniformDataCache::kInvalidIndex;
        TextureDataCache::Index textureIndex = combinedTextures ? fTextureDataCache.insert(combinedTextures)
                                                                : TextureDataCache::kInvalidIndex;

        SkEnumBitMask<BoundsFlags> layerMask = static_cast<BoundsFlags>(prep.step_layer_masks[stepIndex]);
        LayerKey key{pipelineIndex, textureIndex,
                     fStorageBufferSupport ? UniformDataCache::kInvalidIndex : uniformIndex, layerMask};
        allLayerMasks |= layerMask;

        if (!insertionLayer) {
            std::tie(insertionLayer, lastStepBinding) = this->searchBackwards(
                    step, key, testMask, drawParams,
                    lastInsertion ? lastInsertion->fOrder : DrawOrder::kNoIntersection);
        } else {
            lastStepBinding = this->findOrCreateBindingInLayer(insertionLayer, lastStepBinding, step, key);
        }
        SkASSERT(lastStepBinding);
        lastStepBinding->addDraw(&fStorage, drawParams, uniformIndex, /*backToFront=*/prep.depends_on_dst);
        gatherer->rewindForRenderStep();
    }

    SkASSERT(insertionLayer);
    insertionLayer->updateForDraw(drawParams->drawBounds(), allLayerMasks);
    fRenderStepCount += renderer->numRenderSteps();
    fDrawCount++;
    fPassBounds.join(clip.drawBounds());
    fRequiresMSAA |= renderer->requiresMSAA();
    fDepthStencilFlags |= renderer->depthStencilFlags();
    if (dstUsage & DstUsage::kDstReadRequired) { fDstReadBounds.join(clip.drawBounds()); }
    SkDEBUGCODE(if (geometry.isCoverageMaskShape()) { fCoverageMaskShapeDrawCount++; })
    return {drawParams, insertionLayer};
}

std::unique_ptr<DrawPass> DrawListLayer::snapDrawPass(Recorder* recorder, StorageContext* storageContext,
                                                      DrawContext* drawContext, sk_sp<TextureProxy> target,
                                                      const SkImageInfo& targetInfo,
                                                      const DstReadStrategy dstReadStrategy,
                                                      const SkIRect& dstCopyBounds) {
    TRACE_EVENT1_ALWAYS("skia.gpu", "Snap DrawPass", "draw count", fDrawCount);
    std::unique_ptr<DrawPass> drawPass(new DrawPass(target, {fLoadOp, StoreOp::kStore}, fClearColor));
    DrawBufferManager* bufferMgr = recorder->priv().drawBufferManager();
    DrawWriter drawWriter(&drawPass->fCommandList, bufferMgr);
    UniformTracker uniformTracker(fStorageBufferSupport);
    TextureTracker textureBindingTracker(&fTextureDataCache);

    const bool rebindTexturesOnPipelineChange = dstReadStrategy == DstReadStrategy::kTextureCopy;
    SkASSERT(dstCopyBounds.isEmpty() || rebindTexturesOnPipelineChange);
    if (storageContext) { storageContext->finalizePrecachedStorageData(); }

    GraphicsPipelineCache::Index lastPipeline = GraphicsPipelineCache::kInvalidIndex;
    const SkIRect targetBounds = SkIRect::MakeSize(targetInfo.dimensions());
    SkIRect lastScissor = targetBounds;
    SkASSERT(drawPass->fTarget->isFullyLazy() ||
             SkIRect::MakeSize(drawPass->fTarget->dimensions()).contains(lastScissor));
    drawPass->fCommandList.setScissor(lastScissor);
    drawPass->fPipelineDrawAreas.push_back_n(fPipelineCache.count(), 0.f);

    auto recordDraw = [&](const LayerKey& key, const RenderStep* renderStep, const Draw* draw,
                          bool bindingsAreInvariant, bool startOfLayer) -> const Draw* {
        SkASSERT(renderStep && draw);
        const DrawParams& drawParams = *draw->fDrawParams;
        bool texTrackerChanged = !bindingsAreInvariant &&
                textureBindingTracker.setCurrentTextureBindings(key.fTextureIndex);
        bool uniformBindingChange = uniformTracker.writeUniforms(fUniformDataCache, bufferMgr, draw->fUniformIndex);
        drawPass->fPipelineDrawAreas[key.fPipelineIndex] += drawParams.drawBounds().area();
        std::optional<SkIRect> newScissor = renderStep->getScissor(drawParams, lastScissor, targetBounds, dstCopyBounds);

        FfiDrawStepStatePlan stepPlan{};
        if (bindingsAreInvariant) {
            // When bindingsAreInvariant is true, startOfLayer is always false, pipeline_change and
            // texture_bindings_change are false, and writer_transition is NewDynamicState iff
            // uniformBindingChange || newScissor.has_value().
            const bool stateChange = uniformBindingChange || newScissor.has_value();
            stepPlan.state_change = stateChange;
            stepPlan.writer_transition = stateChange ? 2u : 0u;
        } else {
            stepPlan = skia_rs_graphite_tasks_draw_list_layer_plan_step(
                    false, key.fPipelineIndex, lastPipeline, uniformBindingChange,
                    texTrackerChanged, rebindTexturesOnPipelineChange, key.fTextureIndex,
                    TextureDataCache::kInvalidIndex, newScissor.has_value(),
                    static_cast<uint8_t>(drawParams.barrierBeforeDraws()), startOfLayer);
        }

        apply_writer_transition(stepPlan.writer_transition, drawWriter, *renderStep, drawParams);
        if (stepPlan.pipeline_change) {
            drawPass->fCommandList.bindGraphicsPipeline(key.fPipelineIndex);
            lastPipeline = key.fPipelineIndex;
        }
        if (uniformBindingChange) { uniformTracker.bindUniforms(UniformSlot::kCombinedUniforms, &drawPass->fCommandList); }
        if (stepPlan.texture_bindings_change) { textureBindingTracker.bindTextures(&drawPass->fCommandList); }
        if (newScissor.has_value()) { drawPass->fCommandList.setScissor(*newScissor); lastScissor = *newScissor; }

        renderStep->writeVertices(&drawWriter, storageContext, drawParams,
                                  fStorageBufferSupport ? uniformTracker.ssboIndex() : 0);
        return bufferMgr->hasMappingFailed() ? nullptr : draw->fNext;
    };

    for (Layer* layer : fLayers) {
        for (const BindingList* list : layer->fBindings) {
            SkASSERT(list->fHead);
            const Draw* current = recordDraw(list->fKey, list->fStep, list->fHead, false, !list->fPrev);
            while (current) {
                current = recordDraw(list->fKey, list->fStep, current, true, false);
            }
        }
    }
    drawWriter.flush();

    FINALIZE_AND_RETURN_DRAW_PASS(drawPass, bufferMgr, storageContext, recorder, drawContext);
}

// ============================================================================
// DrawPass & DrawWriter
// ============================================================================

DrawPass::DrawPass(sk_sp<TextureProxy> target, std::pair<LoadOp, StoreOp> ops, std::array<float, 4> clearColor)
        : fTarget(std::move(target)), fBounds(SkIRect::MakeEmpty()), fOps(ops), fClearColor(clearColor) {}
DrawPass::~DrawPass() = default;

bool DrawPass::prepareResources(ResourceProvider* resourceProvider,
                                sk_sp<const RuntimeEffectDictionary> runtimeDict,
                                const RenderPassDesc& renderPassDesc) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SharedContext* sharedContext = resourceProvider->sharedContext();
    PipelineManager* pipelineManager = sharedContext->pipelineManager();

    fPipelineHandles.reserve(fPipelineDescs.size());
    for (const GraphicsPipelineDesc& pipelineDesc : fPipelineDescs) {
        fPipelineHandles.push_back(pipelineManager->createHandle(
                sharedContext, runtimeDict, pipelineDesc, renderPassDesc, PipelineCreationFlags::kNone));
    }
    fPipelineDescs.clear();

    for (const auto& tex : fSampledTextures) {
        if (!check_proxy_ready(tex.get())) { return false; }
    }
    return !fStorageFallbackTexture || check_proxy_ready(fStorageFallbackTexture.get());
}

bool DrawPass::addResourceRefs(ResourceProvider* resourceProvider, CommandBuffer* commandBuffer) {
    TRACE_EVENT0_ALWAYS("skia.shaders", "GraphitePipelineUse");
    PipelineManager* pipelineManager = resourceProvider->sharedContext()->pipelineManager();
    SkASSERT(fPipelineHandles.size() == fPipelineDrawAreas.size());

    for (int i = 0; i < fPipelineHandles.size(); ++i) {
        sk_sp<GraphicsPipeline> pipeline = pipelineManager->resolveHandle(fPipelineHandles[i]);
        if (!pipeline) {
            SKIA_LOG_W("Failed to create Pipeline for draw in RenderPass. Dropping draw!");
            return false;
        }
        fStorageBufferStages |= pipeline->storageBufferStages();
        TRACE_EVENT_INSTANT1_ALWAYS("skia.shaders", TRACE_STR_COPY(pipeline->getLabel()),
                                    TRACE_EVENT_SCOPE_THREAD, "area", sk_float_saturate2int(fPipelineDrawAreas[i]));
        commandBuffer->trackResource(std::move(pipeline));
    }
    SkDEBUGCODE(fPipelinesHaveBeenResolved = true;)
    for (const auto& tex : fSampledTextures) { commandBuffer->trackResource(tex->refTexture()); }
    SkASSERT(!fStorageFallbackTexture ||
             (fStorageFallbackTexture->isInstantiated() &&
              commandBuffer->isResourceTracked(fStorageFallbackTexture->texture())));
    return true;
}

void DrawPass::setStorageResult(StorageContextResult result) {
    if (auto* buf = std::get_if<BindBufferInfo>(&result)) {
        fStorageBufferInfo = *buf;
        SkASSERT(fStorageBufferInfo);
    } else {
        fStorageFallbackTexture = std::move(std::get<sk_sp<TextureProxy>>(result));
        SkASSERT(fStorageFallbackTexture);
    }
}

DrawWriter::DrawWriter(DrawPassCommands::List* commandList, DrawBufferManager* bufferManager)
        : fCommandList(commandList), fManager(bufferManager)
        , fRenderState(RenderStateFlags::kNone), fPrimitiveType(PrimitiveType::kTriangles)
        , fStaticStride(0), fAppendStride(0)
        , fAppend({}), fStatic({}), fIndices({}), fBoundAppend({}), fBoundStatic({}), fBoundIndices({})
        , fTemplateCount(0), fPendingCount(0) {
    SkASSERT(commandList && bufferManager);
}

void DrawWriter::flushInternal(BindBufferInfo appendData) {
    FfiDrawWriterFlushPlan plan = skia_rs_graphite_tasks_draw_writer_plan_flush(
            static_cast<uint8_t>(fRenderState.value()), static_cast<uint8_t>(fPrimitiveType),
            static_cast<uint8_t>(fBarrierToIssueBeforeDraws), fStaticStride, fAppendStride,
            fTemplateCount, fPendingCount, to_rs(appendData), to_rs(fStatic), to_rs(fIndices),
            to_rs(fBoundAppend), to_rs(fBoundStatic), to_rs(fBoundIndices));
    if (plan.skipped) { return; }

    if (plan.zero_pad_count != 0) {
        BufferWriter zWriter = fCurrentBuffer.appendMappedWithStride(plan.zero_pad_count);
        SkASSERT(zWriter);
        zWriter.zeroBytes(plan.zero_pad_bytes);
    }
    fBoundAppend = from_rs(plan.new_bound_append);
    if (plan.bind_append) { fCommandList->bindAppendDataBuffer(fBoundAppend); }
    fBoundStatic = from_rs(plan.new_bound_static);
    if (plan.bind_static) { fCommandList->bindStaticDataBuffer(fBoundStatic); }
    fBoundIndices = from_rs(plan.new_bound_indices);
    if (plan.bind_indices) { fCommandList->bindIndexBuffer(fBoundIndices); }

    if (static_cast<BarrierType>(plan.emit_barrier) != BarrierType::kNone) {
        fCommandList->addBarrier(static_cast<BarrierType>(plan.emit_barrier));
    }

    PrimitiveType prim = static_cast<PrimitiveType>(plan.primitive_type);
    switch (plan.draw_kind) {
        case 4:
            SkASSERT((plan.base_instance + plan.instance_count) * fAppendStride <= fBoundAppend.fSize);
            SkASSERT(plan.index_or_vertex_count * sizeof(uint16_t) <= fIndices.fSize);
            fCommandList->drawIndexedInstanced(prim, plan.base_index, plan.index_or_vertex_count,
                                               plan.base_vertex, plan.base_instance, plan.instance_count);
            break;
        case 3:
            SkASSERT((plan.base_instance + plan.instance_count) * fAppendStride <= fBoundAppend.fSize);
            SkASSERT(plan.index_or_vertex_count * fStaticStride <= fStatic.fSize);
            fCommandList->drawInstanced(prim, plan.base_vertex, plan.index_or_vertex_count,
                                        plan.base_instance, plan.instance_count);
            break;
        case 2:
            SkASSERT(plan.index_or_vertex_count * sizeof(uint16_t) <= fIndices.fSize);
            fCommandList->drawIndexed(prim, plan.base_index, plan.index_or_vertex_count, plan.base_vertex);
            break;
        case 1:
            SkASSERT((plan.base_vertex + plan.index_or_vertex_count) * fStaticStride <= fBoundAppend.fSize);
            fCommandList->draw(prim, plan.base_vertex, plan.index_or_vertex_count);
            break;
        default: break;
    }

    if (plan.clear_template_count) { fTemplateCount = 0; }
    fAppend.fOffset += plan.append_offset_delta;
    fPendingCount = 0;
}

}  // namespace skgpu::graphite
