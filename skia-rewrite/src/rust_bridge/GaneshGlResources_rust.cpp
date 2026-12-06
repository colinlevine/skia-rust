/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for Ganesh GL Resources & VAO (`skia-rs-ganesh-gl-gpu` + direct GL procs).

#include "include/core/SkString.h"
#include "include/core/SkTraceMemoryDump.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/SkImageGanesh.h"
#include "include/gpu/ganesh/gl/GrGLBackendSurface.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMalloc.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/ganesh/GrAttachment.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrCpuBuffer.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrGpu.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrGpuResourcePriv.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/gl/GrGLAttachment.h"
#include "src/gpu/ganesh/gl/GrGLBackendSurfacePriv.h"
#include "src/gpu/ganesh/gl/GrGLBuffer.h"
#include "src/gpu/ganesh/gl/GrGLCaps.h"
#include "src/gpu/ganesh/gl/GrGLDefines.h"
#include "src/gpu/ganesh/gl/GrGLFinishCallbacks.h"
#include "src/gpu/ganesh/gl/GrGLGpu.h"
#include "src/gpu/ganesh/gl/GrGLRenderTarget.h"
#include "src/gpu/ganesh/gl/GrGLSemaphore.h"
#include "src/gpu/ganesh/gl/GrGLTexture.h"
#include "src/gpu/ganesh/gl/GrGLTextureRenderTarget.h"
#include "src/gpu/ganesh/gl/GrGLTypesPriv.h"
#include "src/gpu/ganesh/gl/GrGLUtil.h"
#include "src/gpu/ganesh/gl/GrGLVertexArray.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_gl_gpu.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <utility>

namespace {
inline void ensure_vao0_if_index(GrGLGpu* gpu, GrGpuBufferType ty) {
    if (ty == GrGpuBufferType::kIndex) {
        gpu->bindVertexArray(0);
    }
}
inline void set_gl_label(GrGLGpu* gpu, GrGLenum idType, GrGLuint name, const std::string& lbl) {
    if (!lbl.empty()) {
        skia_rs_gl_object_label(gpu->rustGl(), idType, name,
                                reinterpret_cast<const uint8_t*>(lbl.data()), lbl.size());
    }
}
}  // namespace

// ============================================================================
// 1. GrGLAttachment
// ============================================================================

sk_sp<GrGLAttachment> GrGLAttachment::MakeStencil(GrGLGpu* gpu, SkISize dimensions,
                                                  int sampleCnt, GrGLFormat format) {
    GrGLuint rbID = skia_rs_gl_create_attachment_rb(
            gpu->rustGl(), /*is_stencil=*/true, sampleCnt, GrGLFormatToEnum(format),
            dimensions.width(), dimensions.height());
    if (!rbID) {
        return nullptr;
    }
    return sk_sp<GrGLAttachment>(new GrGLAttachment(
            gpu, rbID, dimensions, GrAttachment::UsageFlags::kStencilAttachment,
            sampleCnt, format, "GLAttachmentMakeStencil"));
}

sk_sp<GrGLAttachment> GrGLAttachment::MakeMSAA(GrGLGpu* gpu, SkISize dimensions,
                                               int sampleCnt, GrGLFormat format) {
    GrGLuint rbID = skia_rs_gl_create_attachment_rb(
            gpu->rustGl(), /*is_stencil=*/false, sampleCnt,
            gpu->glCaps().getRenderbufferInternalFormat(format),
            dimensions.width(), dimensions.height());
    if (!rbID) {
        return nullptr;
    }
    return sk_sp<GrGLAttachment>(new GrGLAttachment(
            gpu, rbID, dimensions, GrAttachment::UsageFlags::kColorAttachment,
            sampleCnt, format, "GLAttachmentMakeMSAA"));
}

void GrGLAttachment::onRelease() {
    if (0 != fRenderbufferID) {
        skia_rs_gl_delete_renderbuffer(static_cast<GrGLGpu*>(this->getGpu())->rustGl(),
                                       fRenderbufferID);
        fRenderbufferID = 0;
    }
    INHERITED::onRelease();
}

void GrGLAttachment::onAbandon() {
    fRenderbufferID = 0;
    INHERITED::onAbandon();
}

GrBackendFormat GrGLAttachment::backendFormat() const {
    return GrBackendFormats::MakeGL(GrGLFormatToEnum(fFormat), GR_GL_TEXTURE_NONE);
}

void GrGLAttachment::setMemoryBacking(SkTraceMemoryDump* traceMemoryDump,
                                      const SkString& dumpName) const {
    SkString renderbuffer_id;
    renderbuffer_id.appendU32(this->renderbufferID());
    traceMemoryDump->setMemoryBacking(dumpName.c_str(), "gl_renderbuffer", renderbuffer_id.c_str());
}

void GrGLAttachment::onSetLabel() {
    SkASSERT(fRenderbufferID);
    set_gl_label(static_cast<GrGLGpu*>(this->getGpu()), GR_GL_TEXTURE,
                 fRenderbufferID, this->getLabel());
}

// ============================================================================
// 2. GrGLBuffer
// ============================================================================

sk_sp<GrGLBuffer> GrGLBuffer::Make(GrGLGpu* gpu, size_t size, GrGpuBufferType intendedType,
                                   GrAccessPattern accessPattern) {
    if (!skia_rs_ganesh_gl_gpu_can_create_buffer(
                static_cast<uint32_t>(gpu->glCaps().transferBufferType()),
                static_cast<uint32_t>(intendedType))) {
        return nullptr;
    }
    sk_sp<GrGLBuffer> buffer(
            new GrGLBuffer(gpu, size, intendedType, accessPattern, "MakeGlBuffer"));
    return buffer->bufferID() ? buffer : nullptr;
}

GrGLBuffer::GrGLBuffer(GrGLGpu* gpu, size_t size, GrGpuBufferType intendedType,
                       GrAccessPattern accessPattern, std::string_view label)
        : INHERITED(gpu, size, intendedType, accessPattern, label)
        , fIntendedType(intendedType)
        , fBufferID(0)
        , fUsage(0)
        , fHasAttachedToTexture(false) {
    ensure_vao0_if_index(gpu, fIntendedType);
    fBufferID = skia_rs_gl_create_buffer(gpu->rustGl(), size, static_cast<uint32_t>(intendedType),
                                         static_cast<uint32_t>(accessPattern),
                                         this->uniqueID().asUInt(), &fUsage);
    this->registerWithCache(skgpu::Budgeted::kYes);
    if (!fBufferID) {
        this->resourcePriv().removeScratchKey();
    }
}

inline GrGLGpu* GrGLBuffer::glGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrGLGpu*>(this->getGpu());
}

inline const GrGLCaps& GrGLBuffer::glCaps() const { return this->glGpu()->glCaps(); }

void GrGLBuffer::onRelease() {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    if (!this->wasDestroyed()) {
        if (fBufferID) {
            skia_rs_gl_delete_buffer(this->glGpu()->rustGl(), fBufferID);
            fBufferID = 0;
        }
        fMapPtr = nullptr;
    }
    INHERITED::onRelease();
}

void GrGLBuffer::onAbandon() {
    fBufferID = 0;
    fMapPtr = nullptr;
    INHERITED::onAbandon();
}

void GrGLBuffer::onMap(MapType type) {
    SkASSERT(fBufferID && !this->wasDestroyed() && !this->isMapped());
    ensure_vao0_if_index(this->glGpu(), fIntendedType);
    fMapPtr = skia_rs_gl_map_buffer(this->glGpu()->rustGl(), static_cast<uint32_t>(fIntendedType),
                                    fBufferID, this->uniqueID().asUInt(), fUsage, this->size(),
                                    static_cast<uint32_t>(type));
}

void GrGLBuffer::onUnmap(MapType) {
    SkASSERT(fBufferID);
    ensure_vao0_if_index(this->glGpu(), fIntendedType);
    skia_rs_gl_unmap_buffer(this->glGpu()->rustGl(), static_cast<uint32_t>(fIntendedType),
                            fBufferID, this->uniqueID().asUInt(), fMapPtr);
    fMapPtr = nullptr;
}

bool GrGLBuffer::onClearToZero() {
    SkASSERT(fBufferID);
    this->onMap(GrGpuBuffer::MapType::kWriteDiscard);
    if (fMapPtr) {
        std::memset(fMapPtr, 0, this->size());
        this->onUnmap(GrGpuBuffer::MapType::kWriteDiscard);
        return true;
    }
    void* zeros = sk_calloc_throw(this->size());
    bool result = this->updateData(zeros, 0, this->size(), /*preserve=*/false);
    sk_free(zeros);
    return result;
}

bool GrGLBuffer::onUpdateData(const void* src, size_t offset, size_t size, bool preserve) {
    SkASSERT(fBufferID);
    ensure_vao0_if_index(this->glGpu(), fIntendedType);
    return skia_rs_gl_update_buffer_data(this->glGpu()->rustGl(),
                                         static_cast<uint32_t>(fIntendedType), fBufferID,
                                         this->uniqueID().asUInt(), fUsage, this->size(),
                                         src, offset, size, preserve);
}

void GrGLBuffer::onSetLabel() {
    SkASSERT(fBufferID);
    set_gl_label(this->glGpu(), GR_GL_BUFFER, fBufferID, this->getLabel());
}

void GrGLBuffer::setMemoryBacking(SkTraceMemoryDump* traceMemoryDump,
                                  const SkString& dumpName) const {
    SkString buffer_id;
    buffer_id.appendU32(this->bufferID());
    traceMemoryDump->setMemoryBacking(dumpName.c_str(), "gl_buffer", buffer_id.c_str());
}

// ============================================================================
// 3. GrGLFinishCallbacks & 4. GrGLSemaphore
// ============================================================================

GrGLFinishCallbacks::GrGLFinishCallbacks(GrGLGpu* gpu) : fGpu(gpu) {}
GrGLFinishCallbacks::~GrGLFinishCallbacks() { this->callAll(true); }

void GrGLFinishCallbacks::add(skgpu::AutoCallback callback, GrGLint timerQuery) {
    SkASSERT(callback);
    fCallbacks.push_back({std::move(callback), fGpu->insertSync(), timerQuery});
}

void GrGLFinishCallbacks::check() {
    while (!fCallbacks.empty() && fGpu->testSync(fCallbacks.front().fSync)) {
        auto& cb = fCallbacks.front();
        auto plan = skia_rs_ganesh_gl_gpu_plan_finish_cb_check_cleanup(cb.fSync != nullptr,
                                                                       cb.fTimerQuery);
        if (plan.delete_sync) {
            fGpu->deleteSync(cb.fSync);
        }
        if (plan.query_timer) {
            skgpu::GpuStats stats{fGpu->getTimerQueryResult(cb.fTimerQuery)};
            if (cb.fCallback.receivesGpuStats()) {
                cb.fCallback.setStats(stats);
            }
        }
        fCallbacks.pop_front();
    }
}

void GrGLFinishCallbacks::callAll(bool doDelete) {
    while (!fCallbacks.empty()) {
        auto& cb = fCallbacks.front();
        auto plan = skia_rs_ganesh_gl_gpu_plan_finish_cb_call_all_cleanup(
                doDelete, cb.fSync != nullptr, cb.fTimerQuery);
        if (plan.delete_sync) {
            fGpu->deleteSync(cb.fSync);
            if (plan.query_timer) {
                skgpu::GpuStats stats{fGpu->getTimerQueryResult(cb.fTimerQuery)};
                if (cb.fCallback.receivesGpuStats()) {
                    cb.fCallback.setStats(stats);
                }
            }
        }
        fCallbacks.pop_front();
    }
}

GrGLSemaphore::GrGLSemaphore(GrGLGpu* gpu, bool isOwned)
        : fGpu(gpu), fSync(nullptr), fIsOwned(isOwned) {}

GrGLSemaphore::~GrGLSemaphore() {
    if (skia_rs_ganesh_gl_gpu_should_delete_semaphore_sync(fSync != nullptr, fIsOwned)) {
        fGpu->deleteSync(fSync);
    }
}

// ============================================================================
// 5. GrGLTexture
// ============================================================================

GrTextureType GrGLTexture::TextureTypeFromTarget(GrGLenum target) {
    int32_t ty = skia_rs_ganesh_gl_gpu_texture_type_from_target(target);
    if (ty < 0) {
        SK_ABORT("Unexpected texture target");
    }
    return static_cast<GrTextureType>(ty);
}

static inline GrGLenum target_from_texture_type(GrTextureType type) {
    GrGLenum target = skia_rs_ganesh_gl_gpu_target_from_texture_type(static_cast<uint32_t>(type));
    if (target == 0) {
        SK_ABORT("Unexpected texture target");
    }
    return target;
}

GrGLTexture::GrGLTexture(GrGLGpu* gpu, skgpu::Budgeted budgeted, const Desc& desc,
                         GrMipmapStatus mipmapStatus, std::string_view label)
        : GrSurface(gpu, desc.fSize, desc.fIsProtected, label)
        , GrTexture(gpu, desc.fSize, desc.fIsProtected, TextureTypeFromTarget(desc.fTarget),
                    mipmapStatus, label)
        , fParameters(sk_make_sp<GrGLTextureParameters>()) {
    this->init(desc);
    this->registerWithCache(budgeted);
    if (GrGLFormatIsCompressed(desc.fFormat)) {
        this->setReadOnly();
    }
}

GrGLTexture::GrGLTexture(GrGLGpu* gpu, const Desc& desc, GrMipmapStatus mipmapStatus,
                         sk_sp<GrGLTextureParameters> parameters, GrWrapCacheable cacheable,
                         GrIOType ioType, std::string_view label)
        : GrSurface(gpu, desc.fSize, desc.fIsProtected, label)
        , GrTexture(gpu, desc.fSize, desc.fIsProtected, TextureTypeFromTarget(desc.fTarget),
                    mipmapStatus, label)
        , fParameters(std::move(parameters)) {
    SkASSERT(fParameters);
    this->init(desc);
    this->registerWithCacheWrapped(cacheable);
    if (ioType == kRead_GrIOType) {
        this->setReadOnly();
    }
}

GrGLTexture::GrGLTexture(GrGLGpu* gpu, const Desc& desc, sk_sp<GrGLTextureParameters> parameters,
                         GrMipmapStatus mipmapStatus, std::string_view label)
        : GrSurface(gpu, desc.fSize, desc.fIsProtected, label)
        , GrTexture(gpu, desc.fSize, desc.fIsProtected, TextureTypeFromTarget(desc.fTarget),
                    mipmapStatus, label) {
    SkASSERT(parameters || desc.fOwnership == GrBackendObjectOwnership::kOwned);
    fParameters = parameters ? std::move(parameters) : sk_make_sp<GrGLTextureParameters>();
    this->init(desc);
}

void GrGLTexture::init(const Desc& desc) {
    SkASSERT(0 != desc.fID && GrGLFormat::kUnknown != desc.fFormat);
    fID = desc.fID;
    fFormat = desc.fFormat;
    fTextureIDOwnership = desc.fOwnership;
}

GrGLenum GrGLTexture::target() const { return target_from_texture_type(this->textureType()); }

void GrGLTexture::onRelease() {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    ATRACE_ANDROID_FRAMEWORK_ALWAYS("Texture release(%u)", this->uniqueID().asUInt());
    if (fID) {
        if (skia_rs_ganesh_gl_gpu_should_delete_texture_on_release(
                    fID, GrBackendObjectOwnership::kBorrowed == fTextureIDOwnership)) {
            skia_rs_gl_delete_texture(static_cast<GrGLGpu*>(this->getGpu())->rustGl(), fID);
        }
        fID = 0;
    }
    INHERITED::onRelease();
}

void GrGLTexture::onAbandon() {
    fID = 0;
    INHERITED::onAbandon();
}

GrBackendTexture GrGLTexture::getBackendTexture() const {
    GrGLTextureInfo info{target_from_texture_type(this->textureType()), fID,
                         GrGLFormatToEnum(fFormat), skgpu::Protected(this->isProtected())};
    return GrBackendTextures::MakeGL(
            this->width(), this->height(), this->mipmapped(), info, fParameters);
}

GrBackendFormat GrGLTexture::backendFormat() const {
    return GrBackendFormats::MakeGL(GrGLFormatToEnum(fFormat),
                                    target_from_texture_type(this->textureType()));
}

sk_sp<GrGLTexture> GrGLTexture::MakeWrapped(GrGLGpu* gpu, GrMipmapStatus mipmapStatus,
                                            const Desc& desc,
                                            sk_sp<GrGLTextureParameters> parameters,
                                            GrWrapCacheable cacheable, GrIOType ioType,
                                            std::string_view label) {
    return sk_sp<GrGLTexture>(new GrGLTexture(
            gpu, desc, mipmapStatus, std::move(parameters), cacheable, ioType, label));
}

bool GrGLTexture::onStealBackendTexture(GrBackendTexture* backendTexture,
                                        SkImages::BackendTextureReleaseProc* releaseProc) {
    *backendTexture = this->getBackendTexture();
    *releaseProc = [](GrBackendTexture) {};
    this->GrGLTexture::onAbandon();
    return true;
}

void GrGLTexture::onSetLabel() {
    SkASSERT(fID && fTextureIDOwnership == GrBackendObjectOwnership::kOwned);
    set_gl_label(static_cast<GrGLGpu*>(this->getGpu()), GR_GL_TEXTURE, fID, this->getLabel());
}

void GrGLTexture::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    if (fTextureIDOwnership == GrBackendObjectOwnership::kBorrowed &&
        !traceMemoryDump->shouldDumpWrappedObjects()) {
        return;
    }
    size_t size = GrSurface::ComputeSize(
            this->backendFormat(), this->dimensions(), 1, this->mipmapped());
    SkString resourceName = this->getResourceName();
    resourceName.append("/texture");
    this->dumpMemoryStatisticsPriv(traceMemoryDump, resourceName, "Texture", size);
    SkString texture_id;
    texture_id.appendU32(this->textureID());
    traceMemoryDump->setMemoryBacking(resourceName.c_str(), "gl_texture", texture_id.c_str());
}

// ============================================================================
// 6. GrGLRenderTarget & 7. GrGLTextureRenderTarget
// ============================================================================

GrGLRenderTarget::GrGLRenderTarget(GrGLGpu* gpu, const SkISize& dimensions, GrGLFormat format,
                                   int sampleCount, const IDs& ids, sk_sp<GrGLAttachment> stencil,
                                   skgpu::Protected isProtected, std::string_view label)
        : GrSurface(gpu, dimensions, isProtected, label)
        , GrRenderTarget(gpu, dimensions, sampleCount, isProtected, label, std::move(stencil)) {
    this->init(format, ids);
    this->setFlags(gpu->glCaps(), ids);
    this->registerWithCacheWrapped(GrWrapCacheable::kNo);
}

GrGLRenderTarget::GrGLRenderTarget(GrGLGpu* gpu, const SkISize& dimensions, GrGLFormat format,
                                   int sampleCount, const IDs& ids, skgpu::Protected isProtected,
                                   std::string_view label)
        : GrSurface(gpu, dimensions, isProtected, label)
        , GrRenderTarget(gpu, dimensions, sampleCount, isProtected, label) {
    this->init(format, ids);
    this->setFlags(gpu->glCaps(), ids);
}

inline void GrGLRenderTarget::setFlags(const GrGLCaps&, const IDs&) {
    if (skia_rs_ganesh_gl_gpu_rt_is_fbo0_flag(fMultisampleFBOID, fSingleSampleFBOID)) {
        this->setGLRTFBOIDIs0();
    }
}

void GrGLRenderTarget::init(GrGLFormat format, const IDs& idDesc) {
    fMultisampleFBOID = idDesc.fMultisampleFBOID;
    fSingleSampleFBOID = idDesc.fSingleSampleFBOID;
    fMSColorRenderbufferID = idDesc.fMSColorRenderbufferID;
    fRTFBOOwnership = idDesc.fRTFBOOwnership;
    fRTFormat = format;
    fTotalMemorySamplesPerPixel = idDesc.fTotalMemorySamplesPerPixel;
}

GrGLFormat stencil_bits_to_format(int stencilBits) {
    SkASSERT(stencilBits);
    auto fmt = static_cast<GrGLFormat>(skia_rs_ganesh_gl_gpu_stencil_bits_to_format(stencilBits));
    SkASSERT(fmt != GrGLFormat::kUnknown);
    return fmt;
}

sk_sp<GrGLRenderTarget> GrGLRenderTarget::MakeWrapped(GrGLGpu* gpu, const SkISize& dimensions,
                                                      GrGLFormat format, int sampleCount,
                                                      const IDs& idDesc, int stencilBits,
                                                      skgpu::Protected isProtected,
                                                      std::string_view label) {
    sk_sp<GrGLAttachment> sb;
    if (stencilBits) {
        sb = GrGLAttachment::MakeWrappedRenderBuffer(
                gpu, /*renderbufferID=*/0, dimensions,
                GrAttachment::UsageFlags::kStencilAttachment, sampleCount,
                stencil_bits_to_format(stencilBits));
    }
    return sk_sp<GrGLRenderTarget>(new GrGLRenderTarget(
            gpu, dimensions, format, sampleCount, idDesc, std::move(sb), isProtected, label));
}

GrBackendRenderTarget GrGLRenderTarget::getBackendRenderTarget() const {
    bool useMSAA = (this->numSamples() > 1);
    GrGLFramebufferInfo fbi{useMSAA ? fMultisampleFBOID : fSingleSampleFBOID,
                            GrGLFormatToEnum(this->format()),
                            skgpu::Protected(this->isProtected())};
    int numStencilBits = 0;
    if (GrAttachment* stencil = this->getStencilAttachment(useMSAA)) {
        numStencilBits = GrBackendFormatStencilBits(stencil->backendFormat());
    }
    return GrBackendRenderTargets::MakeGL(
            this->width(), this->height(), this->numSamples(), numStencilBits, fbi);
}

GrBackendFormat GrGLRenderTarget::backendFormat() const {
    return GrBackendFormats::MakeGL(GrGLFormatToEnum(fRTFormat), GR_GL_TEXTURE_2D);
}

size_t GrGLRenderTarget::onGpuMemorySize() const {
    return GrSurface::ComputeSize(this->backendFormat(), this->dimensions(),
                                  fTotalMemorySamplesPerPixel, skgpu::Mipmapped::kNo);
}

void GrGLRenderTarget::onSetLabel() {
    SkASSERT(fMSColorRenderbufferID && fRTFBOOwnership == GrBackendObjectOwnership::kOwned);
}

bool GrGLRenderTarget::completeStencilAttachment(GrAttachment* stencil, bool useMultisampleFBO) {
    if (this->getStencilAttachment(useMultisampleFBO) != stencil) {
        fNeedsStencilAttachmentBind[useMultisampleFBO] = true;
    }
    return true;
}

bool GrGLRenderTarget::ensureDynamicMSAAAttachment() {
    SkASSERT(this->numSamples() == 1);
    GrResourceProvider* rp = this->getContext()->priv().resourceProvider();
    int internalSamples = this->getGpu()->caps()->internalMultisampleCount(this->backendFormat());
    uint32_t action = skia_rs_ganesh_gl_gpu_plan_ensure_dynamic_msaa(
            fMultisampleFBOID, internalSamples, rp->caps()->msaaResolvesAutomatically(),
            this->asTexture() != nullptr);
    switch (action) {
        case 0: return true;
        case 1: return false;
        case 2:
            SkASSERT(!fDynamicMSAAAttachment);
            fMultisampleFBOID = fSingleSampleFBOID;
            return true;
        case 3: {
            SkASSERT(!fDynamicMSAAAttachment);
            fMultisampleFBOID = skia_rs_gl_gen_and_bind_fbo(this->getGLGpu()->rustGl());
            if (!fMultisampleFBOID) {
                return false;
            }
            fDynamicMSAAAttachment.reset(static_cast<GrGLAttachment*>(
                    rp->getDiscardableMSAAAttachment(
                              this->dimensions(), this->backendFormat(), internalSamples,
                              GrProtected(this->isProtected()), GrMemoryless::kNo)
                            .release()));
            if (!fDynamicMSAAAttachment) {
                return false;
            }
            skia_rs_gl_fbo_attach_rb(this->getGLGpu()->rustGl(), GR_GL_COLOR_ATTACHMENT0,
                                     fDynamicMSAAAttachment->renderbufferID());
            return true;
        }
        default: SkUNREACHABLE;
    }
}

void GrGLRenderTarget::bindInternal(GrGLenum fboTarget, bool useMultisampleFBO) {
    GrAttachment* stencil = this->getStencilAttachment(useMultisampleFBO);
    const auto* glStencil = static_cast<const GrGLAttachment*>(stencil);
    const auto* glTex = static_cast<const GrGLTexture*>(this->asTexture());
    int internalMsaa = (this->numSamples() > 1)
                               ? this->numSamples()
                               : this->getGpu()->caps()->internalMultisampleCount(
                                         this->backendFormat());
    skia_rs_gl_rt_bind_internal(
            this->getGLGpu()->rustGl(), fboTarget, fSingleSampleFBOID, fMultisampleFBOID,
            useMultisampleFBO, &fDMSAARenderToTextureFBOIsMultisample, this->numSamples(),
            internalMsaa, glTex ? glTex->target() : 0, glTex ? glTex->textureID() : 0,
            &fNeedsStencilAttachmentBind[useMultisampleFBO], stencil != nullptr,
            glStencil ? glStencil->renderbufferID() : 0,
            glStencil ? GrGLFormatIsPackedDepthStencil(glStencil->format()) : false);
}

void GrGLRenderTarget::bindForResolve(GrGLGpu::ResolveDirection resolveDirection) {
    SkASSERT(fMultisampleFBOID != 0 && !this->isMultisampledRenderToTexture());
    SkASSERT(resolveDirection == GrGLGpu::ResolveDirection::kMSAAToSingle ||
             this->getGLGpu()->glCaps().canResolveSingleToMSAA());
    auto plan = skia_rs_ganesh_gl_gpu_plan_rt_bind_for_resolve(
            static_cast<uint8_t>(resolveDirection));
    this->bindInternal(GR_GL_READ_FRAMEBUFFER, plan.read_use_multisample);
    this->bindInternal(GR_GL_DRAW_FRAMEBUFFER, plan.draw_use_multisample);
}

void GrGLRenderTarget::onRelease() {
    skia_rs_gl_rt_release(this->getGLGpu()->rustGl(),
                          GrBackendObjectOwnership::kBorrowed == fRTFBOOwnership,
                          fSingleSampleFBOID, fMultisampleFBOID, fMSColorRenderbufferID);
    fMultisampleFBOID = kUnresolvableFBOID;
    fSingleSampleFBOID = kUnresolvableFBOID;
    fMSColorRenderbufferID = 0;
    INHERITED::onRelease();
}

void GrGLRenderTarget::onAbandon() {
    fMultisampleFBOID = kUnresolvableFBOID;
    fSingleSampleFBOID = kUnresolvableFBOID;
    fMSColorRenderbufferID = 0;
    INHERITED::onAbandon();
}

GrGLGpu* GrGLRenderTarget::getGLGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrGLGpu*>(this->getGpu());
}

bool GrGLRenderTarget::canAttemptStencilAttachment(bool useMultisampleFBO) const {
    SkASSERT(!this->getGpu()->getContext()->priv().caps()->avoidStencilBuffers());
    return skia_rs_ganesh_gl_gpu_rt_can_attempt_stencil(
            fRTFBOOwnership == GrBackendObjectOwnership::kOwned,
            this->numSamples(), useMultisampleFBO);
}

void GrGLRenderTarget::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    if (fRTFBOOwnership == GrBackendObjectOwnership::kBorrowed &&
        !traceMemoryDump->shouldDumpWrappedObjects()) {
        return;
    }
    int numSamplesNotInTexture = skia_rs_ganesh_gl_gpu_rt_samples_not_in_texture(
            fTotalMemorySamplesPerPixel, this->asTexture() != nullptr);
    if (numSamplesNotInTexture >= 1) {
        size_t size = GrSurface::ComputeSize(this->backendFormat(), this->dimensions(),
                                             numSamplesNotInTexture, skgpu::Mipmapped::kNo);
        SkString resourceName = this->getResourceName();
        resourceName.append("/renderbuffer");
        this->dumpMemoryStatisticsPriv(traceMemoryDump, resourceName, "RenderTarget", size);
        SkString rb_id;
        rb_id.appendU32(fMSColorRenderbufferID);
        traceMemoryDump->setMemoryBacking(resourceName.c_str(), "gl_renderbuffer", rb_id.c_str());
    }
}

GrGLTextureRenderTarget::GrGLTextureRenderTarget(GrGLGpu* gpu, skgpu::Budgeted budgeted,
                                                 int sampleCount, const GrGLTexture::Desc& texDesc,
                                                 const GrGLRenderTarget::IDs& rtIDs,
                                                 GrMipmapStatus mipmapStatus,
                                                 std::string_view label)
        : GrSurface(gpu, texDesc.fSize, texDesc.fIsProtected, label)
        , GrGLTexture(gpu, texDesc, nullptr, mipmapStatus, label)
        , GrGLRenderTarget(gpu, texDesc.fSize, texDesc.fFormat, sampleCount, rtIDs,
                           texDesc.fIsProtected, label) {
    this->registerWithCache(budgeted);
}

GrGLTextureRenderTarget::GrGLTextureRenderTarget(GrGLGpu* gpu, int sampleCount,
                                                 const GrGLTexture::Desc& texDesc,
                                                 sk_sp<GrGLTextureParameters> parameters,
                                                 const GrGLRenderTarget::IDs& rtIDs,
                                                 GrWrapCacheable cacheable,
                                                 GrMipmapStatus mipmapStatus,
                                                 std::string_view label)
        : GrSurface(gpu, texDesc.fSize, texDesc.fIsProtected, label)
        , GrGLTexture(gpu, texDesc, std::move(parameters), mipmapStatus, label)
        , GrGLRenderTarget(gpu, texDesc.fSize, texDesc.fFormat, sampleCount, rtIDs,
                           texDesc.fIsProtected, label) {
    this->registerWithCacheWrapped(cacheable);
}

void GrGLTextureRenderTarget::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
#ifndef SK_BUILD_FOR_ANDROID_FRAMEWORK
    GrGLRenderTarget::dumpMemoryStatistics(traceMemoryDump);
    GrGLTexture::dumpMemoryStatistics(traceMemoryDump);
#else
    SkString resourceName = this->getResourceName();
    resourceName.append("/texture_renderbuffer");
    this->dumpMemoryStatisticsPriv(
            traceMemoryDump, resourceName, "RenderTarget", this->gpuMemorySize());
#endif
}

bool GrGLTextureRenderTarget::canAttemptStencilAttachment(bool) const {
    SkASSERT(!this->getGpu()->getContext()->priv().caps()->avoidStencilBuffers());
    return true;
}

sk_sp<GrGLTextureRenderTarget> GrGLTextureRenderTarget::MakeWrapped(
        GrGLGpu* gpu, int sampleCount, const GrGLTexture::Desc& texDesc,
        sk_sp<GrGLTextureParameters> parameters, const GrGLRenderTarget::IDs& rtIDs,
        GrWrapCacheable cacheable, GrMipmapStatus mipmapStatus, std::string_view label) {
    return sk_sp<GrGLTextureRenderTarget>(new GrGLTextureRenderTarget(
            gpu, sampleCount, texDesc, std::move(parameters), rtIDs, cacheable,
            mipmapStatus, label));
}

size_t GrGLTextureRenderTarget::onGpuMemorySize() const {
    return GrSurface::ComputeSize(this->backendFormat(), this->dimensions(),
                                  this->totalMemorySamplesPerPixel(), this->mipmapped());
}

void GrGLTextureRenderTarget::onSetLabel() { GrGLTexture::onSetLabel(); }

// ============================================================================
// 8. GrGLVertexArray
// ============================================================================

void GrGLAttribArrayState::set(GrGLGpu* gpu, int index, const GrBuffer* vertexBuffer,
                               GrVertexAttribType cpuType, SkSLType gpuType,
                               GrGLsizei stride, size_t offsetInBytes, int divisor) {
    SkASSERT(index >= 0 && index < fAttribArrayStates.size());
    SkASSERT(0 == divisor || gpu->caps()->drawInstancedSupport());
    AttribArrayState* array = &fAttribArrayStates[index];
    SkiaRsGlCachedAttribSlot slot{
            array->fVertexBufferUniqueID.asUInt(), array->fUsingCpuBuffer,
            static_cast<uint32_t>(array->fCPUType), static_cast<int32_t>(array->fGPUType),
            array->fStride, array->fOffset, array->fDivisor,
    };
    bool isCpu = vertexBuffer->isCpuBuffer();
    size_t cpuAddr = isCpu ? reinterpret_cast<uintptr_t>(
                                     static_cast<const GrCpuBuffer*>(vertexBuffer)->data())
                           : 0;
    const auto* glBuf = isCpu ? nullptr : static_cast<const GrGLBuffer*>(vertexBuffer);
    if (!skia_rs_gl_attrib_set(gpu->rustGl(), &slot, static_cast<uint32_t>(index), isCpu, cpuAddr,
                               glBuf ? glBuf->bufferID() : 0,
                               glBuf ? glBuf->uniqueID().asUInt() : 0,
                               static_cast<uint32_t>(cpuType), static_cast<int32_t>(gpuType),
                               SkSLTypeIsFloatType(gpuType), stride, offsetInBytes, divisor)) {
        SK_ABORT("Unknown vertex attrib type");
    }
    array->fUsingCpuBuffer = slot.using_cpu_buffer;
    if (!slot.using_cpu_buffer) {
        array->fVertexBufferUniqueID =
                isCpu ? GrGpuResource::UniqueID()
                      : static_cast<const GrGpuBuffer*>(vertexBuffer)->uniqueID();
    }
    array->fCPUType = static_cast<GrVertexAttribType>(slot.cpu_type);
    array->fGPUType = static_cast<SkSLType>(slot.gpu_type);
    array->fStride = slot.stride;
    array->fOffset = slot.offset;
    array->fDivisor = slot.divisor;
}

void GrGLAttribArrayState::enableVertexArrays(const GrGLGpu* gpu, int enabledCount,
                                              GrPrimitiveRestart enablePrimitiveRestart) {
    SkASSERT(enabledCount <= fAttribArrayStates.size());
    SkASSERT(GrPrimitiveRestart::kNo == enablePrimitiveRestart ||
             gpu->caps()->usePrimitiveRestart());
    bool curPrimRestart = (fPrimitiveRestartEnabled == GrPrimitiveRestart::kYes);
    skia_rs_gl_enable_vertex_arrays(gpu->rustGl(), &fEnableStateIsValid, &fNumEnabledArrays,
                                    fAttribArrayStates.size(), enabledCount, &curPrimRestart,
                                    enablePrimitiveRestart == GrPrimitiveRestart::kYes);
    fPrimitiveRestartEnabled = curPrimRestart ? GrPrimitiveRestart::kYes : GrPrimitiveRestart::kNo;
}

GrGLVertexArray::GrGLVertexArray(GrGLint id, int attribCount)
        : fID(id), fAttribArrays(attribCount), fIndexBufferUniqueID(SK_InvalidUniqueID) {}

GrGLAttribArrayState* GrGLVertexArray::bind(GrGLGpu* gpu) {
    if (0 == fID) {
        return nullptr;
    }
    gpu->bindVertexArray(fID);
    return &fAttribArrays;
}

GrGLAttribArrayState* GrGLVertexArray::bindWithIndexBuffer(GrGLGpu* gpu, const GrBuffer* ibuff) {
    GrGLAttribArrayState* state = this->bind(gpu);
    if (!state) {
        return nullptr;
    }
    bool isCpu = ibuff->isCpuBuffer();
    const auto* glBuf = isCpu ? nullptr : static_cast<const GrGLBuffer*>(ibuff);
    uint32_t curUid = fIndexBufferUniqueID.asUInt();
    uint32_t newUid = glBuf ? glBuf->uniqueID().asUInt() : 0;
    skia_rs_gl_vao_bind_index_buffer(gpu->rustGl(), isCpu, &curUid, newUid,
                                     glBuf ? glBuf->bufferID() : 0);
    if (!isCpu && curUid == newUid && glBuf) {
        fIndexBufferUniqueID = glBuf->uniqueID();
    }
    return state;
}

void GrGLVertexArray::invalidateCachedState() {
    fAttribArrays.invalidate();
    fIndexBufferUniqueID.makeInvalid();
}
