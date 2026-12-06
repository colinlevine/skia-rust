/*
 * Copyright 2024 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.24 (`skia-rs-graphite-device`),
// covering: Context, ContextUtils, Recorder, Recording.

#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/gpu/graphite/Recording.h"
#include "src/gpu/graphite/ContextUtils.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/GraphiteTypes.h"
#include "include/gpu/graphite/ImageProvider.h"
#include "include/gpu/graphite/PrecompileContext.h"
#include "include/gpu/graphite/Surface.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkLog.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnce.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/capture/SkCapture.h"
#include "src/capture/SkCaptureManager.h"
#include "src/core/SkAutoPixmapStorage.h"
#include "src/core/SkChecksum.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkConvertPixels.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkRectMemcpy.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkYUVMath.h"
#include "src/cpu/Recorder.h"
#include "src/gpu/AsyncReadTypes.h"
#include "src/gpu/BlendFormula.h"
#include "src/gpu/GlobalResourceStats.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Token.h"
#include "src/gpu/graphite/AtlasProvider.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/ComputeTypes.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/Device.h"
#include "src/gpu/graphite/GlobalCache.h"
#include "src/gpu/graphite/Image_Graphite.h"
#include "src/gpu/graphite/KeyContext.h"
#include "src/gpu/graphite/PaintParams.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/ProxyCache.h"
#include "src/gpu/graphite/QueueManager.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/RecordingPriv.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/Resource.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/ScratchResourceManager.h"
#include "src/gpu/graphite/ShaderCodeDictionary.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/gpu/graphite/Surface_Graphite.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureFormatXferFn.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureProxyView.h"
#include "src/gpu/graphite/TextureUtils.h"
#include "src/gpu/graphite/UniquePaintParamsID.h"
#include "src/gpu/graphite/buffer/Buffer.h"
#include "src/gpu/graphite/buffer/BufferManager.h"
#include "src/gpu/graphite/buffer/ClientMappedBufferManager.h"
#include "src/gpu/graphite/buffer/UploadBufferManager.h"
#include "src/gpu/graphite/compute/ComputeStep.h"
#include "src/gpu/graphite/geom/Geometry.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/gpu/graphite/task/CopyTask.h"
#include "src/gpu/graphite/task/SynchronizeToCpuTask.h"
#include "src/gpu/graphite/task/Task.h"
#include "src/gpu/graphite/task/TaskList.h"
#include "src/gpu/graphite/task/UploadTask.h"
#include "src/image/SkImage_Base.h"
#include "src/image/SkSurface_Base.h"
#include "src/rust_bridge/gen/skia_rs_graphite_device.h"
#include "src/sksl/SkSLGraphiteModules.h"
#include "src/sksl/SkSLString.h"
#include "src/sksl/SkSLUtil.h"
#include "src/text/gpu/StrikeCache.h"
#include "src/text/gpu/TextBlobRedrawCoordinator.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstring>
#include <forward_list>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <unordered_map>
#include <unordered_set>
#include <utility>
#include <vector>

#if defined(GPU_TEST_UTILS)
#include "src/gpu/graphite/ContextOptionsPriv.h"
#include "src/gpu/graphite/RecorderOptionsPriv.h"
#endif

class SkTraceMemoryDump;

namespace {

static_assert(static_cast<uint8_t>(skgpu::graphite::Coverage::kNone) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::Coverage::kLCD) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kNoneRequired) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kFramebufferFetch) == 4);

#ifndef SKIA_RS_U_FfiISize_anonymous_to_rs_isize_SkISize_f66906
#define SKIA_RS_U_FfiISize_anonymous_to_rs_isize_SkISize_f66906
inline FfiISize to_rs_isize(SkISize s) { return {s.width(), s.height()}; }
#endif
inline FfiIPoint to_rs_ipoint(SkIVector p) { return {p.x(), p.y()}; }
#ifndef SKIA_RS_U_FfiIRect_anonymous_to_rs_irect_SkIRect_737495
#define SKIA_RS_U_FfiIRect_anonymous_to_rs_irect_SkIRect_737495
inline FfiIRect to_rs_irect(SkIRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_irect_FfiIRect_0dd9aa
#define SKIA_RS_U_SkIRect_anonymous_from_rs_irect_FfiIRect_0dd9aa
inline SkIRect from_rs_irect(FfiIRect r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#endif
inline const uint8_t* u8_ptr(const char* s) { return reinterpret_cast<const uint8_t*>(s); }

template <typename Fn>
std::string call_str_ffi(Fn&& fn) {
    size_t len = fn(nullptr, 0);
    std::string out(len, '\0');
    fn(reinterpret_cast<uint8_t*>(out.data()), out.size());
    return out;
}

}  // namespace

using namespace skia_private;

namespace skgpu::graphite {

// ============================================================================
// ContextUtils.cpp
// ============================================================================

bool CanUseHardwareBlending(const Caps* caps, TextureFormat targetFormat,
                            SkBlendMode bm, Coverage coverage) {
    return skia_rs_graphite_device_can_use_hardware_blending(
            static_cast<uint8_t>(caps->getDstReadStrategy()),
            caps->supportsHardwareAdvancedBlending(),
            caps->shaderCaps()->fDualSourceBlendingSupport,
            static_cast<uint8_t>(targetFormat), static_cast<int32_t>(bm),
            static_cast<uint8_t>(coverage));
}

void CollectIntrinsicUniforms(const Caps* caps, SkIRect viewport, SkIRect dstReadBounds,
                              UniformManager* uniforms) {
    SkDEBUGCODE(uniforms->setExpectedUniforms(kIntrinsicUniforms, /*isSubstruct=*/false);)
    SkASSERT(!viewport.isEmpty());
    float vp[4], dst[4];
    skia_rs_graphite_device_collect_intrinsic_uniforms(
            caps->ndcYAxisPointsDown(), to_rs_irect(viewport), to_rs_irect(dstReadBounds), vp, dst);
    uniforms->write(SkV4{vp[0], vp[1], vp[2], vp[3]});
    uniforms->write(SkV4{dst[0], dst[1], dst[2], dst[3]});
    SkDEBUGCODE(uniforms->doneWithExpectedUniforms());
}

std::string EmitSamplerLayout(const ResourceBindingRequirements& r, int* binding) {
    char buf[128];
    int32_t origB = *binding, b = origB;
    size_t len = skia_rs_graphite_device_emit_sampler_layout(
            r.fSeparateTextureAndSamplerBinding, r.fTextureSamplerSetIdx,
            &b, reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    *binding = b;
    if (len <= sizeof(buf)) return std::string(buf, len);
    int32_t b2 = origB;
    std::string out(len, '\0');
    skia_rs_graphite_device_emit_sampler_layout(
            r.fSeparateTextureAndSamplerBinding, r.fTextureSamplerSetIdx,
            &b2, reinterpret_cast<uint8_t*>(out.data()), out.size());
    return out;
}

std::string GetPipelineLabel(const Caps* caps, const ShaderCodeDictionary* dict,
                             const RenderPassDesc& rpDesc, const RenderStep* step,
                             UniquePaintParamsID paintID) {
    SkString rpStr = rpDesc.toPipelineLabel(), pidStr = dict->idToString(caps, paintID);
    const char* rsName = step->name();
    size_t rsLen = std::strlen(rsName);
    return call_str_ffi([&](uint8_t* p, size_t n) {
        return skia_rs_graphite_device_get_pipeline_label(
                u8_ptr(rpStr.c_str()), rpStr.size(), u8_ptr(rsName), rsLen,
                u8_ptr(pidStr.c_str()), pidStr.size(), p, n);
    });
}

std::string BuildComputeSkSL(const Caps* caps, const ComputeStep* step, BackendApi backend) {
    const auto& br = caps->resourceBindingRequirements();
    std::vector<FfiComputeResourceDecl> decls;
    auto resources = step->resources();
    decls.reserve(resources.size());
    for (const auto& r : resources) {
        decls.push_back({static_cast<uint8_t>(r.fType), u8_ptr(r.fSkSL),
                         r.fSkSL ? std::strlen(r.fSkSL) : 0});
    }
    std::string body = step->computeSkSL();
    const auto lds = step->localDispatchSize();
    return call_str_ffi([&](uint8_t* p, size_t n) {
        return skia_rs_graphite_device_build_compute_sksl(
                lds.fWidth, lds.fHeight, lds.fDepth, decls.data(), decls.size(),
                u8_ptr(body.data()), body.size(), br.fSeparateTextureAndSamplerBinding,
                br.fComputeUsesDistinctIdxRangesForTextures, static_cast<uint32_t>(backend), p, n);
    });
}

// ============================================================================
// Context.cpp
// ============================================================================

#if defined(GPU_TEST_UTILS)
void ContextPriv::disableSmallSizeReadCPUFallback_ForTesting(bool disable) {
    skia_rs_graphite_device_set_disable_small_size_read_cpu_fallback(disable);
}
#endif

#undef ASSERT_SINGLE_OWNER
#define ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(this->singleOwner())
#define ASSERT_SINGLE_OWNER_PRIV SKGPU_ASSERT_SINGLE_OWNER(fRecorder->singleOwner())

Context::ContextID Context::ContextID::Next() {
    return ContextID(skia_rs_graphite_device_next_context_id());
}

Context::Context(sk_sp<SharedContext> sharedContext, std::unique_ptr<QueueManager> queueManager,
                 const ContextOptions& options)
        : fSharedContext(std::move(sharedContext))
        , fQueueManager(std::move(queueManager))
        , fContextID(ContextID::Next()) {
    SkSL::Loader::LoadGraphiteModules();
    fResourceProvider = fSharedContext->makeResourceProvider(
            &fSingleOwner, SK_InvalidGenID, options.fGpuBudgetInBytes);
    fMappedBufferManager = std::make_unique<ClientMappedBufferManager>(this->contextID());
#if defined(GPU_TEST_UTILS)
    if (options.fOptionsPriv) fStoreContextRefInRecorder = options.fOptionsPriv->fStoreContextRefInRecorder;
#endif
    fSharedContext->globalCache()->setPipelineCallback(
            options.fPipelineCallbackContext, options.fPipelineCachingCallback, options.fPipelineCallback);
    if (options.fEnableCapture) fSharedContext->setCaptureManager(sk_make_sp<SkCaptureManager>());
    fPersistentPipelineStorage = options.fPersistentPipelineStorage;
}

Context::~Context() {
    fSharedContext->pipelineManager()->shutDown();
#if defined(GPU_TEST_UTILS)
    SkAutoMutexExclusive lock(fTestingLock);
    for (auto& r : fTrackedRecorders) r->priv().setContext(nullptr);
#endif
}

Context::PixelTransferResult::PixelTransferResult() = default;
Context::PixelTransferResult::PixelTransferResult(const PixelTransferResult&) = default;
Context::PixelTransferResult::PixelTransferResult(PixelTransferResult&&) = default;
Context::PixelTransferResult& Context::PixelTransferResult::operator=(const PixelTransferResult&) = default;
Context::PixelTransferResult::~PixelTransferResult() = default;

bool Context::finishInitialization() {
    SkASSERT(!fSharedContext->rendererProvider());
    if (!fSharedContext->globalCache()->initializeDynamicSamplers(
                fResourceProvider.get(), fSharedContext->caps())) {
        return false;
    }
    StaticBufferManager bm{fResourceProvider.get(), fSharedContext->caps()};
    std::unique_ptr<RendererProvider> renderers{new RendererProvider(fSharedContext->caps(), &bm)};
    auto res = bm.finalize(this, fQueueManager.get(), fSharedContext->globalCache());
    if (res == StaticBufferManager::FinishResult::kFailure) return false;
    if (res == StaticBufferManager::FinishResult::kSuccess && !fQueueManager->submitToGpu({})) {
        SKIA_LOG_W("Failed to submit initial command buffer for Context creation.\n");
        return false;
    }
    fSharedContext->setRendererProvider(std::move(renderers));
    return true;
}

BackendApi Context::backend() const { return fSharedContext->backend(); }

std::unique_ptr<Recorder> Context::makeRecorder(const RecorderOptions& options) {
    ASSERT_SINGLE_OWNER
    std::unique_ptr<Recorder> r(new Recorder(fSharedContext, options, nullptr));
#if defined(GPU_TEST_UTILS)
    if (fStoreContextRefInRecorder) r->priv().setContext(this);
#endif
    return r;
}

std::unique_ptr<PrecompileContext> Context::makePrecompileContext() {
    ASSERT_SINGLE_OWNER
    return std::unique_ptr<PrecompileContext>(new PrecompileContext(fSharedContext));
}

std::unique_ptr<Recorder> Context::makeInternalRecorder() const {
    ASSERT_SINGLE_OWNER
    RecorderOptions opts{};
    opts.fRequireOrderedRecordings = false;
    return std::unique_ptr<Recorder>(new Recorder(fSharedContext, opts, this));
}

InsertStatus Context::insertRecording(const InsertRecordingInfo& info) {
    ASSERT_SINGLE_OWNER
    if (auto* cm = fSharedContext->captureManager(); cm && cm->isCurrentlyCapturing() && info.fRecording) {
        cm->onInsertRecording(info.fRecording->priv().capturedPictures());
    }
    return fQueueManager->addRecording(info, this);
}

bool Context::submit(SubmitInfo submitInfo) {
    ASSERT_SINGLE_OWNER
    auto syncRes = skia_rs_graphite_device_resolve_submit_sync(
            submitInfo.fSync == SyncToCpu::kYes, fSharedContext->caps()->allowCpuSync());
    if (syncRes.unsupported_sync_warning) {
        SKIA_LOG_E("SyncToCpu::kYes not supported with ContextOptions::fNeverYieldToWebGPU. "
                   "The parameter is ignored and no synchronization will occur.");
    }
    submitInfo.fSync = syncRes.effective_sync_to_cpu ? SyncToCpu::kYes : SyncToCpu::kNo;
    bool ok = fQueueManager->submitToGpu(submitInfo);
    this->checkForFinishedWork(submitInfo.fSync);
    return ok;
}

bool Context::hasUnfinishedGpuWork() const { return fQueueManager->hasUnfinishedGpuWork(); }
bool Context::hasPendingGPUWork() const { return fQueueManager->hasPendingGPUWork(); }

namespace {
std::optional<TextureFormatXferFn> make_gpu_to_cpu_xfer(const TextureProxyView& view,
                                                        const SkColorInfo& srcCI,
                                                        const SkColorInfo& dstCI) {
    TextureFormat fmt = TextureInfoPriv::ViewFormat(view.proxy()->textureInfo());
    SkColorSpaceXformSteps steps{srcCI, dstCI};
    return TextureFormatXferFn::MakeGpuToCpu(fmt, view.swizzle(), steps, dstCI.colorType());
}
}  // namespace

template <typename SrcPixels>
struct Context::AsyncParams {
    SK_ONLY_STACK_ALLOCATABLE;
    const SrcPixels* fSrcImage;
    SkIRect          fSrcRect;
    SkImageInfo      fDstImageInfo;
    SkImage::ReadPixelsCallback* fCallback;
    SkImage::ReadPixelsContext   fCallbackContext;

    template <typename S>
    AsyncParams<S> withNewSource(const S* px, const SkIRect& r) const {
        return {px, r, fDstImageInfo, fCallback, fCallbackContext};
    }
    void fail() const { (*fCallback)(fCallbackContext, nullptr); }
    bool validate() const {
        return fSrcImage && skia_rs_graphite_device_validate_async_params(
                true, static_cast<bool>(fSrcImage->isProtected()),
                to_rs_isize(fSrcImage->dimensions()), to_rs_irect(fSrcRect),
                SkImageInfoIsValid(fDstImageInfo));
    }
};

template <typename ReadFn, typename... ExtraArgs>
void Context::asyncRescaleAndReadImpl(ReadFn Context::* asyncRead,
                                      SkImage::RescaleGamma gamma, SkImage::RescaleMode mode,
                                      const AsyncParams<SkImage>& params, ExtraArgs... extra) {
    if (!params.validate() || !as_IB(params.fSrcImage)->isGraphiteBacked()) return params.fail();
    if (params.fSrcRect.size() == params.fDstImageInfo.dimensions()) {
        return (this->*asyncRead)(nullptr, params, extra...);
    }
    auto recorder = this->makeInternalRecorder();
    sk_sp<SkImage> scaled = RescaleImage(
            recorder.get(), static_cast<const Image_Base*>(params.fSrcImage),
            params.fSrcRect, params.fDstImageInfo, gamma, mode);
    if (!scaled) {
        SKIA_LOG_W("AsyncRead failed because rescaling failed");
        return params.fail();
    }
    (this->*asyncRead)(std::move(recorder),
                       params.withNewSource(scaled.get(), params.fDstImageInfo.bounds()), extra...);
}

void Context::asyncRescaleAndReadPixels(const SkImage* src, const SkImageInfo& dstInfo,
                                        const SkIRect& srcRect, SkImage::RescaleGamma gamma,
                                        SkImage::RescaleMode mode,
                                        SkImage::ReadPixelsCallback cb,
                                        SkImage::ReadPixelsContext ctx) {
    this->asyncRescaleAndReadImpl(&Context::asyncReadPixels, gamma, mode,
                                  {src, srcRect, dstInfo, cb, ctx});
}

void Context::asyncRescaleAndReadPixels(const SkSurface* src, const SkImageInfo& dstInfo,
                                        const SkIRect& srcRect, SkImage::RescaleGamma gamma,
                                        SkImage::RescaleMode mode,
                                        SkImage::ReadPixelsCallback cb,
                                        SkImage::ReadPixelsContext ctx) {
    sk_sp<SkImage> img = SkSurfaces::AsImage(sk_ref_sp(src));
    if (!img && src && asConstSB(src)->isGraphiteBacked() &&
        srcRect.size() == dstInfo.dimensions()) {
        TextureProxyView view = static_cast<const Surface*>(src)->target();
        auto xfer = make_gpu_to_cpu_xfer(view, src->imageInfo().colorInfo(), dstInfo.colorInfo());
        if (!xfer) { cb(ctx, nullptr); return; }
        return this->asyncReadTexture(nullptr, {&view, srcRect, dstInfo, cb, ctx}, *xfer);
    }
    this->asyncRescaleAndReadPixels(img.get(), dstInfo, srcRect, gamma, mode, cb, ctx);
}

void Context::asyncReadPixels(std::unique_ptr<Recorder> recorder,
                              const AsyncParams<SkImage>& params) {
    TRACE_EVENT2("skia.gpu", TRACE_FUNC, "width", params.fSrcRect.width(),
                 "height", params.fSrcRect.height());
    const Caps* caps = fSharedContext->caps();
    TextureProxyView view = AsView(params.fSrcImage);
    SkColorInfo srcCI = params.fSrcImage->imageInfo().colorInfo();
    const SkColorInfo& dstCI = params.fDstImageInfo.colorInfo();
    SkIRect srcRect = params.fSrcRect;
    auto xferFn = view ? make_gpu_to_cpu_xfer(view, srcCI, dstCI) : std::nullopt;

#if defined(SK_LEGACY_GRAPHITE_READ_PIXELS_BOTTOM_LEFT_BEHAVIOR)
    const bool isBL = false;
#else
    const bool isBL = view && view.origin() == Origin::kBottomLeft;
#endif
    auto plan = skia_rs_graphite_device_plan_async_read_conversion(
            static_cast<bool>(view), view ? caps->isCopyableSrc(view.proxy()->textureInfo()) : false,
            to_rs_isize(srcRect.size()), isBL, xferFn.has_value(),
            xferFn ? xferFn->isIdentity() : true);
    if (plan.should_attempt_copy_as_draw) {
        if (!recorder) recorder = this->makeInternalRecorder();
        sk_sp<SkImage> conv = CopyAsDraw(
                recorder.get(), nullptr, params.fSrcImage, srcRect, dstCI,
                Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kApprox,
                "AsyncReadPixelsConversionTexture");
        if (conv) {
            view = AsView(conv);
            srcCI = conv->imageInfo().colorInfo();
            srcRect = SkIRect::MakeSize(srcRect.size());
            xferFn = make_gpu_to_cpu_xfer(view, srcCI, dstCI);
        } else if (plan.require_conversion) {
            SKIA_LOG_W("AsyncRead failed because copy-as-drawing into a readable format failed");
            return params.fail();
        }
    }
    if (!xferFn) return params.fail();
    this->asyncReadTexture(std::move(recorder), params.withNewSource(&view, srcRect), *xferFn);
}

void Context::asyncReadTexture(std::unique_ptr<Recorder> recorder,
                               const AsyncParams<TextureProxyView>& params,
                               TextureFormatXferFn xferFn) {
    if (!params.validate()) return params.fail();
    PixelTransferResult tr = this->transferPixels(
            recorder.get(), *params.fSrcImage, params.fDstImageInfo.colorInfo(),
            params.fSrcRect, xferFn);
    if (!tr.fTransferBuffer) return params.fail();
    this->finalizeAsyncReadPixels(std::move(recorder), {&tr, 1},
                                  params.fCallback, params.fCallbackContext);
}

void Context::asyncRescaleAndReadPixelsYUV420(const SkImage* src, SkYUVColorSpace yuvCS,
                                              sk_sp<SkColorSpace> dstCS, const SkIRect& srcRect,
                                              const SkISize& dstSize, SkImage::RescaleGamma gamma,
                                              SkImage::RescaleMode mode,
                                              SkImage::ReadPixelsCallback cb,
                                              SkImage::ReadPixelsContext ctx) {
    auto ii = SkImageInfo::Make(dstSize, kRGBA_8888_SkColorType, kOpaque_SkAlphaType, std::move(dstCS));
    this->asyncRescaleAndReadImpl(&Context::asyncReadPixelsYUV420, gamma, mode,
                                  {src, srcRect, ii, cb, ctx}, yuvCS);
}

void Context::asyncRescaleAndReadPixelsYUV420(const SkSurface* src, SkYUVColorSpace yuvCS,
                                              sk_sp<SkColorSpace> dstCS, const SkIRect& srcRect,
                                              const SkISize& dstSize, SkImage::RescaleGamma gamma,
                                              SkImage::RescaleMode mode,
                                              SkImage::ReadPixelsCallback cb,
                                              SkImage::ReadPixelsContext ctx) {
    sk_sp<SkImage> img = SkSurfaces::AsImage(sk_ref_sp(src));
    this->asyncRescaleAndReadPixelsYUV420(img.get(), yuvCS, std::move(dstCS), srcRect, dstSize,
                                          gamma, mode, cb, ctx);
}

void Context::asyncRescaleAndReadPixelsYUVA420(const SkImage* src, SkYUVColorSpace yuvCS,
                                               sk_sp<SkColorSpace> dstCS, const SkIRect& srcRect,
                                               const SkISize& dstSize, SkImage::RescaleGamma gamma,
                                               SkImage::RescaleMode mode,
                                               SkImage::ReadPixelsCallback cb,
                                               SkImage::ReadPixelsContext ctx) {
    auto ii = SkImageInfo::Make(dstSize, kRGBA_8888_SkColorType, kPremul_SkAlphaType, std::move(dstCS));
    this->asyncRescaleAndReadImpl(&Context::asyncReadPixelsYUV420, gamma, mode,
                                  {src, srcRect, ii, cb, ctx}, yuvCS);
}

void Context::asyncRescaleAndReadPixelsYUVA420(const SkSurface* src, SkYUVColorSpace yuvCS,
                                               sk_sp<SkColorSpace> dstCS, const SkIRect& srcRect,
                                               const SkISize& dstSize, SkImage::RescaleGamma gamma,
                                               SkImage::RescaleMode mode,
                                               SkImage::ReadPixelsCallback cb,
                                               SkImage::ReadPixelsContext ctx) {
    sk_sp<SkImage> img = SkSurfaces::AsImage(sk_ref_sp(src));
    this->asyncRescaleAndReadPixelsYUVA420(img.get(), yuvCS, std::move(dstCS), srcRect, dstSize,
                                           gamma, mode, cb, ctx);
}

void Context::asyncReadPixelsYUV420(std::unique_ptr<Recorder> recorder,
                                    const AsyncParams<SkImage>& params,
                                    SkYUVColorSpace yuvCS) {
    TRACE_EVENT2("skia.gpu", TRACE_FUNC, "width", params.fSrcRect.width(),
                 "height", params.fSrcRect.height());
    if (!recorder) recorder = this->makeInternalRecorder();

    auto copyPlane = [&](SkImageInfo planeInfo, std::string_view label, float rgb2yuv[20],
                         const SkMatrix& texM, PixelTransferResult* out) {
        auto surf = Surface::MakeScratch(recorder.get(), planeInfo, label,
                                         Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kApprox);
        if (!surf) return false;
        SkPaint paint;
        paint.setShader(params.fSrcImage->makeShader(
                SkTileMode::kClamp, SkTileMode::kClamp,
                SkSamplingOptions(SkFilterMode::kLinear, SkMipmapMode::kNone), texM));
        paint.setBlendMode(SkBlendMode::kSrc);
        if (rgb2yuv) paint.setColorFilter(SkColorFilters::Matrix(rgb2yuv));
        surf->getCanvas()->drawPaint(paint);
        Flush(surf);
        auto idXfer = TextureFormatXferFn::MakeIdentity(surf->target().proxy()->format());
        if (!idXfer) return false;
        *out = this->transferPixels(recorder.get(), surf->target(), planeInfo.colorInfo(),
                                    planeInfo.bounds(), *idXfer);
        return SkToBool(out->fTransferBuffer);
    };

    const bool readA = params.fDstImageInfo.colorInfo().alphaType() != kOpaque_SkAlphaType;
    SkImageInfo yaInfo = params.fDstImageInfo.makeColorType(kAlpha_8_SkColorType)
                                             .makeAlphaType(kPremul_SkAlphaType);
    FfiISize uvDims = skia_rs_graphite_device_yuv420_uv_dimensions(to_rs_isize(yaInfo.dimensions()));
    SkImageInfo uvInfo = yaInfo.makeWH(uvDims.width, uvDims.height);
    PixelTransferResult transfers[4];
    float baseM[20], yM[20], uM[20], vM[20];
    SkColorMatrix_RGB2YUV(yuvCS, baseM);
    skia_rs_graphite_device_build_yuv420_plane_matrices(baseM, yM, uM, vM);

    SkMatrix texM = SkMatrix::Translate(-params.fSrcRect.fLeft, -params.fSrcRect.fTop);
    if (!copyPlane(yaInfo, "AsyncReadPixelsYPlane", yM, texM, &transfers[0]) ||
        (readA && !copyPlane(yaInfo, "AsyncReadPixelsAPlane", nullptr, texM, &transfers[3]))) {
        return params.fail();
    }
    texM.postScale(0.5f, 0.5f);
    if (!copyPlane(uvInfo, "AsyncReadPixelsUPlane", uM, texM, &transfers[1]) ||
        !copyPlane(uvInfo, "AsyncReadPixelsVPlane", vM, texM, &transfers[2])) {
        return params.fail();
    }
    this->finalizeAsyncReadPixels(std::move(recorder), {transfers, readA ? 4u : 3u},
                                  params.fCallback, params.fCallbackContext);
}

void Context::finalizeAsyncReadPixels(std::unique_ptr<Recorder> recorder,
                                      SkSpan<PixelTransferResult> results,
                                      SkImage::ReadPixelsCallback cb,
                                      SkImage::ReadPixelsContext ctx) {
    if (recorder) {
        auto rec = recorder->snap();
        if (!rec || !this->insertRecording({rec.get()})) { cb(ctx, nullptr); return; }
    }
    struct AsyncReadFinishContext {
        SkImage::ReadPixelsCallback* fClientCallback;
        SkImage::ReadPixelsContext fClientContext;
        ClientMappedBufferManager* fMappedBufferManager;
        std::array<PixelTransferResult, 4> fTransferResults;
    };
    auto fc = std::make_unique<AsyncReadFinishContext>();
    fc->fClientCallback = cb;
    fc->fClientContext = ctx;
    fc->fMappedBufferManager = fMappedBufferManager.get();

    skia_private::STArray<4, sk_sp<Buffer>> asyncBufs;
    for (size_t i = 0; i < results.size(); ++i) {
        fc->fTransferResults[i] = std::move(results[i]);
        if (fSharedContext->caps()->bufferMapsAreAsync()) {
            asyncBufs.push_back(fc->fTransferResults[i].fTransferBuffer);
        }
    }
    InsertFinishInfo info;
    info.fFinishedContext = fc.release();
    info.fFinishedProc = [](GpuFinishedContext c, CallbackResult status) {
        std::unique_ptr<const AsyncReadFinishContext> context(
                reinterpret_cast<const AsyncReadFinishContext*>(c));
        using Res = skgpu::TAsyncReadResult<Buffer, ContextID, PixelTransferResult>;
        auto* mgr = context->fMappedBufferManager;
        auto res = (status == CallbackResult::kSuccess) ? std::make_unique<Res>(mgr->ownerID()) : nullptr;
        for (const auto& r : context->fTransferResults) {
            if (!r.fTransferBuffer) break;
            if (res && !res->addTransferResult(r, r.fSize, r.fRowBytes, mgr)) res.reset();
            if (!res && r.fTransferBuffer->isUnmappable()) r.fTransferBuffer->unmap();
        }
        (*context->fClientCallback)(context->fClientContext, std::move(res));
    };
    if (!fQueueManager->addFinishInfo(info, fResourceProvider.get(), asyncBufs)) {
        SKIA_LOG_E("Failed to register finish callbacks for asyncReadPixels.");
    }
}

Context::PixelTransferResult Context::transferPixels(Recorder* recorder,
                                                     const TextureProxyView& srcView,
                                                     const SkColorInfo& dstCI,
                                                     const SkIRect& srcRect,
                                                     const TextureFormatXferFn& cpuXferFn) {
    const Caps* caps = fSharedContext->caps();
    if (!srcView || !caps->isCopyableSrc(srcView.proxy()->textureInfo())) return {};
    TextureFormat fmt = TextureInfoPriv::ViewFormat(srcView.proxy()->textureInfo());
    SkSafeMath safe;
    int bpp = TextureFormatBytesPerBlock(fmt);
    size_t alignedRB = caps->getAlignedTextureDataRowBytes(safe.mul(bpp, srcRect.width()), bpp);
    if (!safe.ok()) return {};
#if defined(SK_LEGACY_GRAPHITE_READ_PIXELS_BOTTOM_LEFT_BEHAVIOR)
    const bool isBL = false;
#else
    const bool isBL = (srcView.origin() == Origin::kBottomLeft);
#endif
    auto plan = skia_rs_graphite_device_plan_pixel_transfer(
            static_cast<uint8_t>(fmt), to_rs_isize(srcView.dimensions()), to_rs_irect(srcRect),
            isBL, alignedRB, caps->requiredTransferBufferAlignment());
    if (!plan.valid) return {};
    sk_sp<Buffer> buf = fResourceProvider->findOrCreateNonShareableBuffer(
            plan.buffer_size, BufferType::kXferGpuToCpu, AccessPattern::kHostVisible, "TransferToCpu");
    if (!buf) return {};

    auto addTask = [&](sk_sp<Task> t) {
        if (!t) return false;
        if (!recorder) return fQueueManager->addTask(t.get(), this, fSharedContext->isProtected());
        recorder->priv().add(std::move(t));
        return true;
    };
    if (!addTask(CopyTextureToBufferTask::Make(srcView.refProxy(), from_rs_irect(plan.copy_rect),
                                               buf, 0, plan.row_bytes)) ||
        !addTask(SynchronizeToCpuTask::Make(buf))) {
        return {};
    }

    PixelTransferResult res;
    res.fTransferBuffer = std::move(buf);
    res.fSize = srcRect.size();
    if (cpuXferFn.isIdentity() && !plan.flip_y) {
        res.fRowBytes = plan.row_bytes;
    } else {
        SkImageInfo dstInfo = SkImageInfo::Make(srcRect.size(), dstCI);
        res.fRowBytes = dstInfo.minRowBytes();
        size_t rb = plan.row_bytes;
        bool flipY = plan.flip_y;
        res.fPixelConverter = [cpuXferFn, dstInfo, rb, flipY](void* dst, const void* src) {
            if (flipY) {
                for (int y = 0; y < dstInfo.height(); ++y) {
                    cpuXferFn.run(dstInfo.width(), 1,
                                  SK_UNSAFE_TODO(static_cast<const char*>(src) + (dstInfo.height() - 1 - y) * rb),
                                  rb,
                                  SK_UNSAFE_TODO(static_cast<char*>(dst) + y * dstInfo.minRowBytes()),
                                  dstInfo.minRowBytes());
                }
            } else {
                cpuXferFn.run(dstInfo.width(), dstInfo.height(), src, rb, dst, dstInfo.minRowBytes());
            }
        };
    }
    return res;
}

void Context::checkForFinishedWork(SyncToCpu sync) {
    ASSERT_SINGLE_OWNER
    fQueueManager->checkForFinishedWork(sync);
    fMappedBufferManager->process();
    fResourceProvider->forceProcessReturnedResources();
    fSharedContext->forceProcessReturnedResources();
    GlobalResourceStats::TraceStatsSummary();
}
void Context::checkAsyncWorkCompletion() { this->checkForFinishedWork(SyncToCpu::kNo); }

void Context::deleteBackendTexture(const BackendTexture& tex) {
    ASSERT_SINGLE_OWNER
    if (tex.isValid() && tex.backend() == this->backend()) fResourceProvider->deleteBackendTexture(tex);
}
void Context::freeGpuResources() {
    ASSERT_SINGLE_OWNER
    this->checkAsyncWorkCompletion();
    fResourceProvider->freeGpuResources();
    fSharedContext->freeGpuResources();
}
void Context::performDeferredCleanup(std::chrono::milliseconds msNotUsed,
                                     std::optional<std::chrono::microseconds> maxDur) {
    ASSERT_SINGLE_OWNER
    this->checkAsyncWorkCompletion();
    auto purgeTime = skgpu::StdSteadyClock::now() - msNotUsed;
    fSharedContext->purgeResourcesNotUsedSince(purgeTime);
    fResourceProvider->purgeResourcesNotUsedSince(purgeTime, maxDur);
}

size_t Context::currentBudgetedBytes() const {
    ASSERT_SINGLE_OWNER
    return fResourceProvider->getResourceCacheCurrentBudgetedBytes();
}
size_t Context::currentPurgeableBytes() const {
    ASSERT_SINGLE_OWNER
    return fResourceProvider->getResourceCacheCurrentPurgeableBytes();
}
size_t Context::maxBudgetedBytes() const {
    ASSERT_SINGLE_OWNER
    return fResourceProvider->getResourceCacheLimit();
}
void Context::setMaxBudgetedBytes(size_t b) {
    ASSERT_SINGLE_OWNER
    fResourceProvider->setResourceCacheLimit(b);
}
void Context::dumpMemoryStatistics(SkTraceMemoryDump* d) const {
    ASSERT_SINGLE_OWNER
    fResourceProvider->dumpMemoryStatistics(d);
    fSharedContext->dumpMemoryStatistics(d);
}
bool Context::isDeviceLost() const { return fSharedContext->isDeviceLost(); }
bool Context::oomed() { return fSharedContext->checkAndResetOOMed(); }
int Context::maxTextureSize() const { return fSharedContext->caps()->maxTextureSize(); }
bool Context::supportsProtectedContent() const { return fSharedContext->isProtected() == Protected::kYes; }
GpuStatsFlags Context::supportedGpuStats() const { return fSharedContext->caps()->supportedGpuStats(); }

void Context::syncPipelineData(size_t maxSize) {
    ASSERT_SINGLE_OWNER
    if (fPersistentPipelineStorage) fSharedContext->syncPipelineData(fPersistentPipelineStorage, maxSize);
}
void Context::startCapture() {
    if (auto* cm = fSharedContext->captureManager()) cm->toggleCapture(true);
}
sk_sp<SkCapture> Context::endCapture() {
    if (auto* cm = fSharedContext->captureManager()) {
        cm->toggleCapture(false);
        return cm->getLastCapture();
    }
    return nullptr;
}

bool Context::setMutableState(const BackendTexture& tex, const skgpu::MutableTextureState& state) {
    if (!tex.isValid() || tex.backend() != this->backend() ||
        !state.isValid() || state.backend() != this->backend()) {
        SKIA_LOG_E("Context::setMutableState: Invalid or non-Graphite argument");
        return false;
    }
    if (!fQueueManager->prepareBackendTextureForStateUpdate(tex, &state, fResourceProvider.get())) {
        SKIA_LOG_E("Context::setMutableState: Failed to perform state update for backend texture");
        return false;
    }
    return true;
}

#if defined(GPU_TEST_UTILS)
void Context::deregisterRecorder(const Recorder* r) {
    SkAutoMutexExclusive lock(fTestingLock);
    auto it = std::find(fTrackedRecorders.begin(), fTrackedRecorders.end(), r);
    if (it != fTrackedRecorders.end()) fTrackedRecorders.erase(it);
}

bool ContextPriv::readPixels(const SkPixmap& pm, const TextureProxyView& srcView,
                             const SkImageInfo& srcII, int srcX, int srcY) {
    auto rect = SkIRect::MakeXYWH(srcX, srcY, pm.width(), pm.height());
    struct AsyncCtx { bool called = false; std::unique_ptr<const SkImage::AsyncReadResult> res; } actx;
    auto cb = [](void* c, std::unique_ptr<const SkImage::AsyncReadResult> out) {
        auto* ctx = static_cast<AsyncCtx*>(c);
        ctx->res = std::move(out);
        ctx->called = true;
    };
    const Caps* caps = fContext->fSharedContext->caps();
    const TextureInfo& ti = srcView.proxy()->textureInfo();
    if (caps->isTexturable(ti)) {
        sk_sp<SkImage> img{new Image(srcView, srcII.colorInfo())};
        Context::AsyncParams<SkImage> p{img.get(), rect, pm.info(), cb, &actx};
        if (!p.validate()) p.fail();
        else               fContext->asyncReadPixels(nullptr, p);
    } else if (caps->isCopyableSrc(ti)) {
        auto xfer = make_gpu_to_cpu_xfer(srcView, srcII.colorInfo(), pm.info().colorInfo());
        if (!xfer) return false;
        fContext->asyncReadTexture(nullptr, {&srcView, rect, pm.info(), cb, &actx}, *xfer);
    } else {
        return false;
    }

    if (caps->allowCpuSync()) {
        fContext->submit(SyncToCpu::kYes);
    } else {
        fContext->submit(SyncToCpu::kNo);
        if (fContext->fSharedContext->backend() == BackendApi::kDawn) {
            while (!actx.called) fContext->fSharedContext->deviceTick(fContext);
        } else {
            SK_ABORT("Only Dawn supports non-syncing contexts.");
        }
    }
    if (!actx.res) return false;
    SkRectMemcpy(pm.writable_addr(), pm.rowBytes(), actx.res->data(0), actx.res->rowBytes(0),
                 pm.info().minRowBytes(), pm.height());
    return true;
}
#endif

std::unique_ptr<Context> ContextCtorAccessor::MakeContext(
        sk_sp<SharedContext> sc, std::unique_ptr<QueueManager> qm, const ContextOptions& opts) {
    std::unique_ptr<Context> ctx(new Context(std::move(sc), std::move(qm), opts));
    return (ctx && ctx->finishInitialization()) ? std::move(ctx) : nullptr;
}

// ============================================================================
// Recorder.cpp
// ============================================================================

class DefaultImageProvider final : public ImageProvider {
public:
    static sk_sp<DefaultImageProvider> Make() { return sk_sp(new DefaultImageProvider); }
    sk_sp<SkImage> findOrCreate(Recorder*, const SkImage* img, SkImage::RequiredProperties) override {
        SkASSERT(!as_IB(img)->isGraphiteBacked());
        return nullptr;
    }
private:
    DefaultImageProvider() = default;
};

RecorderOptions::RecorderOptions() = default;
RecorderOptions::RecorderOptions(const RecorderOptions&) = default;
RecorderOptions::~RecorderOptions() = default;

Recorder::Recorder(sk_sp<SharedContext> sc, const RecorderOptions& opts, const Context* ctx)
        : fSharedContext(std::move(sc))
        , fRuntimeEffectDict(sk_make_sp<RuntimeEffectDictionary>())
        , fRootTaskList(new TaskList)
        , fRootUploads(new UploadList)
        , fProxyReadCounts(new ProxyReadCountMap)
        , fUniqueID(skia_rs_graphite_device_next_recorder_id())
        , fRequireOrderedRecordings(opts.fRequireOrderedRecordings.value_or(
                  fSharedContext->caps()->requireOrderedRecordings()))
        , fTokenTracker(std::make_unique<TokenTracker>())
        , fStrikeCache(std::make_unique<sktext::gpu::StrikeCache>())
        , fTextBlobCache(std::make_unique<sktext::gpu::TextBlobRedrawCoordinator>(fUniqueID)) {
    fClientImageProvider = opts.fImageProvider ? opts.fImageProvider : DefaultImageProvider::Make();
    if (ctx) {
        fResourceProvider = ctx->priv().resourceProvider();
    } else {
        fOwnedResourceProvider = fSharedContext->makeResourceProvider(
                this->singleOwner(), fUniqueID, opts.fGpuBudgetInBytes);
        fResourceProvider = fOwnedResourceProvider.get();
    }
    fUploadBufferManager = std::make_unique<UploadBufferManager>(
            fResourceProvider, fSharedContext->caps());
    DrawBufferManager::Options dbmOpts{};
#if defined(GPU_TEST_UTILS)
    if (opts.fRecorderOptionsPriv && opts.fRecorderOptionsPriv->fDbmOptions) {
        dbmOpts = *opts.fRecorderOptionsPriv->fDbmOptions;
    }
#endif
    fDrawBufferManager = std::make_unique<DrawBufferManager>(
            fResourceProvider, fSharedContext->caps(), fUploadBufferManager.get(), dbmOpts);
}

Recorder::~Recorder() {
    ASSERT_SINGLE_OWNER
    for (auto& p : fFinishedProcs) p->setFailureResult();
    for (auto& d : fTrackedDevices) if (d) d->abandonRecorder();
#if defined(GPU_TEST_UTILS)
    if (fContext) fContext->priv().deregisterRecorder(this);
#endif
}

BackendApi Recorder::backend() const { return fSharedContext->backend(); }
skcpu::Recorder* Recorder::cpuRecorder() { return skcpu::Recorder::TODO(); }

std::unique_ptr<Recording> Recorder::snap() {
    TRACE_EVENT0_ALWAYS("skia.gpu", "Snap Recording");
    ASSERT_SINGLE_OWNER
    if (fTargetProxyData) {
        fTargetProxyDevice->setImmutable();
        fTargetProxyDevice.reset();
        fTargetProxyCanvas.reset();
    }
    this->priv().flushTrackedDevices(SK_DUMP_TASKS_CODE("Recorder::Snap"));

    ScratchResourceManager scratchMgr{fResourceProvider, std::move(fProxyReadCounts)};
    std::unique_ptr<Recording> rec(new Recording(
            fNextRecordingID++,
            skia_rs_graphite_device_recording_order_id(fRequireOrderedRecordings, fUniqueID),
            std::move(fTargetProxyData), std::move(fFinishedProcs)));
    if (auto* cm = fSharedContext->captureManager(); cm && cm->isCurrentlyCapturing()) {
        TArray<uint32_t> activeIDs;
        for (const auto& d : fTrackedDevices) {
            if (d && d->target().proxy()) activeIDs.push_back(d->target().proxy()->getPixelStorageId());
        }
        TArray<sk_sp<SkCaptureAsset>> all = std::move(fCapturedPictures);
        for (auto& a : cm->snapDrawTasksForStorageIDs(activeIDs)) all.push_back(std::move(a));
        rec->priv().setCapturedPictures(std::move(all));
    }

    bool valid = fDrawBufferManager->transferToRecording(rec.get());
    fUploadBufferManager->transferToRecording(rec.get());
    if (fRootUploads->size() > 0) {
        sk_sp<Task> ut = UploadTask::Make(fRootUploads.get());
        SK_DUMP_TASKS_CODE(ut->fFlushToken = this->priv().tokenTracker()->currentFlushToken();)
        rec->priv().taskList()->add(std::move(ut));
    }
    rec->priv().taskList()->add(std::move(*fRootTaskList));
    SK_DUMP_TASKS_CODE(this->dumpTasks(rec->priv().taskList()));

    valid &= rec->priv().prepareResources(fResourceProvider, &scratchMgr, fRuntimeEffectDict);
    if (!valid) {
        rec = nullptr;
        if (fAtlasProvider) fAtlasProvider->invalidateAtlases();
    }
    fResourceProvider->forceProcessReturnedResources();
    fRuntimeEffectDict = sk_make_sp<RuntimeEffectDictionary>();
    fProxyReadCounts = std::make_unique<ProxyReadCountMap>();
    for (const auto& d : fTrackedDevices) if (d) d->resetStorageCache();
    if (!fRequireOrderedRecordings && fAtlasProvider) fAtlasProvider->invalidateAtlases();
    for (const auto& kdb : fKeyAndDataBuilders) {
        kdb->first.tryShrinkCapacity();
        kdb->second.tryShrinkCapacity();
    }
    return rec;
}

SkCanvas* Recorder::makeDeferredCanvas(const SkImageInfo& ii, const TextureInfo& ti) {
    if (fTargetProxyCanvas) {
        SKIA_LOG_W("Requested a new deferred canvas before snapping the previous one");
        return nullptr;
    }
    fTargetProxyData = std::make_unique<Recording::LazyProxyData>(
            this->priv().caps(), ii.dimensions(), ti);
    fTargetProxyDevice = Device::Make(
            this, fTargetProxyData->refLazyProxy(), ii.dimensions(), ii.colorInfo(), {}, LoadOp::kLoad);
    fTargetProxyCanvas = std::make_unique<SkCanvas>(fTargetProxyDevice);
    return fTargetProxyCanvas.get();
}

SkCanvas* Recorder::makeCaptureCanvas(SkCanvas* c) {
    return fSharedContext->captureManager() ? fSharedContext->captureManager()->makeCaptureCanvas(c) : nullptr;
}
void Recorder::createCaptureBreakpoint(SkSurface* s) {
    if (auto* cm = fSharedContext->captureManager()) {
        if (auto asset = cm->snapPicture(s); asset && asset->fPicture) {
            fCapturedPictures.push_back(std::move(asset));
        }
    }
}
void Recorder::deregisterCaptureCanvas(SkCanvas* c) {
    if (auto* cm = fSharedContext->captureManager()) cm->deregisterCaptureCanvas(c);
}
void Recorder::registerDevice(sk_sp<Device> d) {
    ASSERT_SINGLE_OWNER
    SkASSERT(d);
    fTrackedDevices.emplace_back(std::move(d));
}
void Recorder::deregisterDevice(const Device* d) {
    ASSERT_SINGLE_OWNER
    for (auto& td : fTrackedDevices) if (td.get() == d) { td = nullptr; break; }
}
int Recorder::maxTextureSize() const { return this->priv().caps()->maxTextureSize(); }

BackendTexture Recorder::createBackendTexture(SkISize dims, const TextureInfo& info) {
    ASSERT_SINGLE_OWNER
    return (info.isValid() && info.backend() == this->backend())
            ? fResourceProvider->createBackendTexture(dims, info) : BackendTexture{};
}

#ifdef SK_BUILD_FOR_ANDROID
BackendTexture Recorder::createBackendTexture(AHardwareBuffer* hb, bool isRenderable,
                                              bool isProtected, SkISize dims,
                                              bool fromAndroidWindow) const {
    if (fSharedContext->backend() != BackendApi::kVulkan) {
        SKIA_LOG_W("Creating an AHardwareBuffer-backed BackendTexture is only supported with Vulkan.");
        return {};
    }
    return fResourceProvider->createBackendTexture(hb, isRenderable, isProtected, dims, fromAndroidWindow);
}
#endif

namespace {
bool finish_backend_tex_upload(Recorder* r, UploadSource& src, const char* dbgMsg) {
    if (!src.isValid()) { SKIA_LOG_E("Recorder::updateBackendTexture: Could not create UploadSource"); return false; }
    if (src.attemptUploadOnhost()) return true;
    UploadInstance u = UploadInstance::Make(r, src, std::make_unique<ImageUploadContext>());
    if (!u.isValid()) { SKIA_LOG_E("Recorder::updateBackendTexture: Could not create UploadInstance"); return false; }
    r->priv().flushTrackedDevices(SK_DUMP_TASKS_CODE(dbgMsg));
    r->priv().add(UploadTask::Make(std::move(u)));
    return true;
}
}  // namespace

bool Recorder::updateBackendTexture(const BackendTexture& bt, const SkPixmap srcData[],
                                    int numLevels, GpuFinishedProc proc, GpuFinishedContext ctx) {
    ASSERT_SINGLE_OWNER
    auto rel = skgpu::RefCntedCallback::Make(proc, ctx);
    if (!skia_rs_graphite_device_validate_update_backend_texture(
                bt.isValid(), bt.backend() == this->backend(), srcData != nullptr, numLevels,
                to_rs_isize(bt.dimensions()), bt.info().mipmapped() == Mipmapped::kYes)) {
        return false;
    }
    sk_sp<Texture> tex = this->priv().resourceProvider()->createWrappedTexture(bt, "");
    if (!tex) return false;
    tex->setReleaseCallback(std::move(rel));
    STArray<16, MipLevel> levels(numLevels);
    for (int i = 0; i < numLevels; ++i) {
        levels.push_back({SK_UNSAFE_TODO(srcData[i].addr()), SK_UNSAFE_TODO(srcData[i].rowBytes())});
    }
    const SkColorInfo& ci = srcData[0].info().colorInfo();
    TextureProxyView view{TextureProxy::Wrap(std::move(tex)),
                          ReadSwizzleForColorType(ci.colorType(), TextureInfoPriv::ViewFormat(bt.info()))};
    UploadSource src = UploadSource::Make(
            this->priv().caps(), std::move(view), ci, ci, levels, SkIRect::MakeSize(bt.dimensions()));
    return finish_backend_tex_upload(this, src, "Recorder::updateBackendTexture");
}

bool Recorder::updateCompressedBackendTexture(const BackendTexture& bt, const void* data,
                                              size_t dataSize, GpuFinishedProc proc,
                                              GpuFinishedContext ctx) {
    ASSERT_SINGLE_OWNER
    auto rel = skgpu::RefCntedCallback::Make(proc, ctx);
    if (!bt.isValid() || bt.backend() != this->backend() || !data) return false;
    sk_sp<Texture> tex = this->priv().resourceProvider()->createWrappedTexture(bt, "");
    if (!tex) return false;
    tex->setReleaseCallback(std::move(rel));
    UploadSource src = UploadSource::MakeCompressed(
            this->priv().caps(), TextureProxy::Wrap(std::move(tex)), data, dataSize);
    return finish_backend_tex_upload(this, src, "Recorder::updateCompressedBackendTexture");
}

void Recorder::deleteBackendTexture(const BackendTexture& tex) {
    ASSERT_SINGLE_OWNER
    if (tex.isValid() && tex.backend() == this->backend()) fResourceProvider->deleteBackendTexture(tex);
}
void Recorder::addFinishInfo(const InsertFinishInfo& info) {
    if (info.fFinishedProc) fFinishedProcs.push_back(RefCntedCallback::Make(info.fFinishedProc, info.fFinishedContext));
}
void Recorder::freeGpuResources() {
    ASSERT_SINGLE_OWNER
    if (fAtlasProvider) fAtlasProvider->freeGpuResources();
    fResourceProvider->freeGpuResources();
    fStrikeCache->freeAll();
}
void Recorder::performDeferredCleanup(std::chrono::milliseconds msNotUsed,
                                      std::optional<std::chrono::microseconds> maxDur) {
    ASSERT_SINGLE_OWNER
    fResourceProvider->purgeResourcesNotUsedSince(skgpu::StdSteadyClock::now() - msNotUsed, maxDur);
}
size_t Recorder::currentBudgetedBytes() const {
    ASSERT_SINGLE_OWNER
    return fResourceProvider->getResourceCacheCurrentBudgetedBytes();
}
size_t Recorder::currentPurgeableBytes() const {
    ASSERT_SINGLE_OWNER
    return fResourceProvider->getResourceCacheCurrentPurgeableBytes();
}
size_t Recorder::maxBudgetedBytes() const {
    ASSERT_SINGLE_OWNER
    return fResourceProvider->getResourceCacheLimit();
}
void Recorder::setMaxBudgetedBytes(size_t b) {
    ASSERT_SINGLE_OWNER
    fResourceProvider->setResourceCacheLimit(b);
}
void Recorder::dumpMemoryStatistics(SkTraceMemoryDump* d) const {
    ASSERT_SINGLE_OWNER
    fResourceProvider->dumpMemoryStatistics(d);
}

#if defined(SK_DUMP_TASKS)
void Recorder::dumpTasks(TaskList* taskList) const {
    ASSERT_SINGLE_OWNER
    SkDebugf("\n=========== RECORDING %u ===========\n", fUniqueID);
    int idx = 0;
    uint64_t lastTok = skgpu::Token::InvalidToken().value();
    taskList->visit([&](const Task* task, bool) {
        if (!task) return;
        uint64_t tok = task->fFlushToken.value();
        if (tok != lastTok) {
            SkDebugf("**** FLUSH TOKEN %llu %s ****\n", tok, fFlushSources[tok - 1]);
            lastTok = tok;
        }
        task->dump(idx++, "");
    });
    SkDebugf("--------------- END ---------------\n");
}
#endif

sk_sp<RuntimeEffectDictionary> RecorderPriv::runtimeEffectDictionary() { return fRecorder->fRuntimeEffectDict; }
void RecorderPriv::addPendingRead(const TextureProxy* p) {
    ASSERT_SINGLE_OWNER_PRIV
    fRecorder->fProxyReadCounts->increment(p);
}
void RecorderPriv::add(sk_sp<Task> task) {
    ASSERT_SINGLE_OWNER_PRIV
    SK_DUMP_TASKS_CODE(task->fFlushToken = fRecorder->fTokenTracker->nextFlushToken();)
    fRecorder->fRootTaskList->add(std::move(task));
}
void RecorderPriv::flushTrackedDevices(const TextureProxy* dep) {
    for (auto& d : fRecorder->fTrackedDevices) {
        if (d && d->hasPendingReads(dep)) d->flushPendingWork(nullptr);
    }
}
void RecorderPriv::flushTrackedDevices(SK_DUMP_TASKS_CODE(const char* flushSource)) {
    ASSERT_SINGLE_OWNER_PRIV
    SkASSERT(!fRecorder->fIsFlushingTrackedDevices);
    SkDEBUGCODE(fRecorder->fIsFlushingTrackedDevices = true);
    for (auto& d : fRecorder->fTrackedDevices) if (d) d->flushPendingWork(nullptr);
    this->tokenTracker()->issueFlushToken();
#if defined(SK_DUMP_TASKS)
    fRecorder->fFlushSources.push_back(flushSource);
#endif
    int i = 0;
    while (i < fRecorder->fTrackedDevices.size()) {
        Device* d = fRecorder->fTrackedDevices[i].get();
        if (!d || !d->recorder() || d->unique()) {
            if (d) d->abandonRecorder();
            fRecorder->fTrackedDevices.removeShuffle(i);
        } else {
            ++i;
        }
    }
    SkDEBUGCODE(fRecorder->fIsFlushingTrackedDevices = false);
}

std::unique_ptr<KeyAndDataBuilder> RecorderPriv::popOrCreateKeyAndDataBuilder() {
    if (!fRecorder->fKeyAndDataBuilders.empty()) {
        auto kdb = std::move(fRecorder->fKeyAndDataBuilders.back());
        fRecorder->fKeyAndDataBuilders.pop_back();
        return kdb;
    }
    const auto& br = this->caps()->resourceBindingRequirements();
    auto layout = this->caps()->storageBufferSupport() ? br.fStorageBufferLayout : br.fUniformBufferLayout;
    return std::make_unique<KeyAndDataBuilder>(
            PipelineDataGatherer(layout), PaintParamsKeyBuilder(this->shaderCodeDictionary()));
}
void RecorderPriv::pushKeyAndDataBuilder(std::unique_ptr<KeyAndDataBuilder> kdb) {
    if (fRecorder->fKeyAndDataBuilders.size() < Recorder::kMaxKeyAndDataBuilders) {
        fRecorder->fKeyAndDataBuilders.push_back(std::move(kdb));
    }
}
sk_sp<TextureProxy> RecorderPriv::CreateCachedProxy(Recorder* r, const SkBitmap& bmp,
                                                    std::string_view label) {
    SkASSERT(!bmp.isNull());
    return r ? r->priv().proxyCache()->findOrCreateCachedProxy(r, bmp, label) : nullptr;
}
size_t RecorderPriv::getResourceCacheLimit() const { return fRecorder->fResourceProvider->getResourceCacheLimit(); }
AtlasProvider* RecorderPriv::getOrCreateAtlasProvider() {
    ASSERT_SINGLE_OWNER_PRIV
    if (!fRecorder->fAtlasProvider) fRecorder->fAtlasProvider = std::make_unique<AtlasProvider>(fRecorder);
    return fRecorder->fAtlasProvider.get();
}
void RecorderPriv::recordAtlasProviderUploads(DrawContext* dc) {
    ASSERT_SINGLE_OWNER_PRIV
    if (fRecorder->fAtlasProvider) fRecorder->fAtlasProvider->recordUploads(dc);
}
void RecorderPriv::compactAtlasProvider() {
    ASSERT_SINGLE_OWNER_PRIV
    if (fRecorder->fAtlasProvider) fRecorder->fAtlasProvider->compact();
}

#if defined(GPU_TEST_UTILS)
bool RecorderPriv::deviceIsRegistered(Device* d) const {
    ASSERT_SINGLE_OWNER_PRIV
    for (const auto& cur : fRecorder->fTrackedDevices) if (d == cur.get()) return true;
    return false;
}
void RecorderPriv::setContext(Context* c) { fRecorder->fContext = c; }
void RecorderPriv::issueFlushToken() { fRecorder->fTokenTracker->issueFlushToken(); }
int RecorderPriv::numRootTasks() const { return fRecorder->fRootTaskList->size(); }
#endif

// ============================================================================
// Recording.cpp
// ============================================================================

Recording::Recording(uint32_t uniqueID, uint32_t recorderID,
                     std::unique_ptr<LazyProxyData> targetProxyData,
                     TArray<sk_sp<RefCntedCallback>>&& finishedProcs)
        : fUniqueID(uniqueID), fRecorderID(recorderID), fRootTaskList(new TaskList)
        , fTargetProxyData(std::move(targetProxyData)), fFinishedProcs(std::move(finishedProcs)) {}
Recording::~Recording() { this->priv().setFailureResultForFinishedProcs(); }

std::size_t Recording::ProxyHash::operator()(const sk_sp<TextureProxy>& p) const {
    return SkGoodHash()(p.get());
}

Recording::LazyProxyData::LazyProxyData(const Caps* caps, SkISize dims, const TextureInfo& ti) {
    auto onInst = [this](ResourceProvider*) { SkASSERT(fTarget); return std::move(fTarget); };
    fTargetProxy = ti.mipmapped() == Mipmapped::kYes
            ? TextureProxy::MakeLazy(caps, dims, ti, Budgeted::kNo, Volatile::kYes, std::move(onInst))
            : TextureProxy::MakeFullyLazy(ti, Budgeted::kNo, Volatile::kYes, std::move(onInst));
}
Recording::LazyProxyData::~LazyProxyData() = default;
TextureProxy* Recording::LazyProxyData::lazyProxy() { return fTargetProxy.get(); }
sk_sp<TextureProxy> Recording::LazyProxyData::refLazyProxy() { return fTargetProxy; }
bool Recording::LazyProxyData::lazyInstantiate(ResourceProvider* rp, sk_sp<Texture> tex) {
    fTarget = std::move(tex);
    return fTargetProxy->lazyInstantiate(rp);
}

bool RecordingPriv::hasNonVolatileLazyProxies() const { return !fRecording->fNonVolatileLazyProxies.empty(); }
bool RecordingPriv::instantiateNonVolatileLazyProxies(ResourceProvider* rp) {
    for (const auto& p : fRecording->fNonVolatileLazyProxies) if (!p->lazyInstantiate(rp)) return false;
    fRecording->fNonVolatileLazyProxies.clear();
    return true;
}
bool RecordingPriv::hasVolatileLazyProxies() const { return !fRecording->fVolatileLazyProxies.empty(); }
bool RecordingPriv::instantiateVolatileLazyProxies(ResourceProvider* rp) {
    for (const auto& p : fRecording->fVolatileLazyProxies) if (!p->lazyInstantiate(rp)) return false;
    return true;
}
void RecordingPriv::deinstantiateVolatileLazyProxies() {
    for (const auto& p : fRecording->fVolatileLazyProxies) p->deinstantiate();
}
void RecordingPriv::setFailureResultForFinishedProcs() {
    for (auto& p : fRecording->fFinishedProcs) p->setFailureResult();
    fRecording->fFinishedProcs.clear();
}
void RecordingPriv::moveFinishedProcsTo(TArray<sk_sp<RefCntedCallback>>& dst) {
    dst.move_back(fRecording->fFinishedProcs);
}
TextureProxy* RecordingPriv::deferredTargetProxy() {
    return fRecording->fTargetProxyData ? fRecording->fTargetProxyData->lazyProxy() : nullptr;
}

const Texture* RecordingPriv::setupDeferredTarget(ResourceProvider* rp, Surface* surf,
                                                  SkIVector trans, SkIRect clip) {
    TextureProxy* st = surf->target().proxy();
    const TextureProxy* tp = fRecording->fTargetProxyData->lazyProxy();
    uint8_t err = skia_rs_graphite_device_validate_deferred_target(
            st->mipmapped() == Mipmapped::kYes, tp->mipmapped() == Mipmapped::kYes,
            tp->isFullyLazy(), to_rs_isize(tp->isFullyLazy() ? SkISize::MakeEmpty() : tp->dimensions()),
            to_rs_isize(st->dimensions()), to_rs_ipoint(trans), to_rs_irect(clip));
    if (err != 0) {
        static constexpr const char* kMsgs[] = {
            "", "Deferred canvas mipmap settings don't match instantiating target's.",
            "Deferred canvas dimensions don't match instantiating target's dimensions.",
            "Replay translation is not allowed when replaying draws to a mipmapped deferred canvas.",
            "Replay clip is not allowed when replaying draws to a mipmapped deferred canvas.",
        };
        if (err < std::size(kMsgs)) SKIA_LOG_E("%s", kMsgs[err]);
        return nullptr;
    }
    if (!fRecording->fTargetProxyData->lazyInstantiate(rp, st->refTexture())) {
        SKIA_LOG_E("Could not instantiate deferred texture proxy.");
        return nullptr;
    }
    return st->texture();
}

bool RecordingPriv::prepareResources(ResourceProvider* rp, ScratchResourceManager* sm,
                                     sk_sp<const RuntimeEffectDictionary> rteDict) {
    Task::Status st = fRecording->fRootTaskList->prepareResources(rp, sm, rteDict);
    if (st == Task::Status::kSuccess) {
        fRecording->fRootTaskList->visitProxies([&](const TextureProxy* p) {
            if (p->isLazy()) {
                (p->isVolatile() ? fRecording->fVolatileLazyProxies
                                 : fRecording->fNonVolatileLazyProxies).insert(sk_ref_sp(p));
            }
            return true;
        }, false);
    }
    return st != Task::Status::kFail;
}

bool RecordingPriv::addCommands(Context* ctx, CommandBuffer* cb, const Texture* replayTarget,
                                SkIVector trans, SkIRect clip) {
    for (const auto& r : fRecording->fExtraResourceRefs) cb->trackResource(r);
    return fRecording->fRootTaskList->addCommands(ctx, cb, {replayTarget, trans, clip}) !=
           Task::Status::kFail;
}
void RecordingPriv::addResourceRef(sk_sp<Resource> r) {
    fRecording->fExtraResourceRefs.push_back(std::move(r));
}

#if defined(GPU_TEST_UTILS)
bool RecordingPriv::isTargetProxyInstantiated() const {
    return fRecording->fTargetProxyData->lazyProxy()->isInstantiated();
}
int RecordingPriv::numVolatilePromiseImages() const { return fRecording->fVolatileLazyProxies.size(); }
int RecordingPriv::numNonVolatilePromiseImages() const { return fRecording->fNonVolatileLazyProxies.size(); }
bool RecordingPriv::hasTasks() const { return fRecording->fRootTaskList->hasTasks(); }
#endif

}  // namespace skgpu::graphite
