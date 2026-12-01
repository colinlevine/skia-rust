/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.17 (`skia-rs-ganesh-gl-gpu`) — Resources & VAO:
//   - src/gpu/ganesh/gl/GrGLAttachment.cpp
//   - src/gpu/ganesh/gl/GrGLBuffer.cpp
//   - src/gpu/ganesh/gl/GrGLFinishCallbacks.cpp
//   - src/gpu/ganesh/gl/GrGLRenderTarget.cpp
//   - src/gpu/ganesh/gl/GrGLSemaphore.cpp
//   - src/gpu/ganesh/gl/GrGLTexture.cpp
//   - src/gpu/ganesh/gl/GrGLTextureRenderTarget.cpp
//   - src/gpu/ganesh/gl/GrGLVertexArray.cpp

#include "include/core/SkString.h"
#include "include/core/SkTraceMemoryDump.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/SkImageGanesh.h"
#include "include/gpu/ganesh/gl/GrGLBackendSurface.h"
#include "include/gpu/ganesh/gl/GrGLFunctions.h"
#include "include/gpu/ganesh/gl/GrGLInterface.h"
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

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <string>
#include <utility>

namespace {

struct SkiaRsBufferMapPlan {
    uint32_t method;
    uint32_t invalidate_kind;
    uint32_t access_flags;
};

struct SkiaRsRtBindPlan {
    uint32_t fbo_id;
    bool reconfigure_dmsaa_tex_attachment;
    bool bind_texture0_first;
    bool attach_tex_multisample;
    int32_t tex_sample_count;
    bool new_dmsaa_is_multisample;
    bool bind_stencil;
    bool attach_packed_depth;
};

struct SkiaRsRtResolveBindPlan {
    bool read_use_multisample;
    bool draw_use_multisample;
};

struct SkiaRsRtReleasePlan {
    bool delete_single_fbo;
    bool delete_multisample_fbo;
    bool delete_ms_color_rb;
};

struct SkiaRsFinishCbCleanupPlan {
    bool delete_sync;
    bool query_timer;
};

struct SkiaRsAttribLayout {
    bool normalized;
    uint8_t count;
    uint16_t gl_type;
};
static_assert(sizeof(SkiaRsAttribLayout) == 4);

struct SkiaRsCachedAttribSlot {
    uint32_t vertex_buffer_unique_id;
    bool using_cpu_buffer;
    uint32_t cpu_type;
    int32_t gpu_type;
    int32_t stride;
    size_t offset;
    int32_t divisor;
};

struct SkiaRsAttribSetPlan {
    bool need_pointer_update;
    bool use_float_pointer;
    SkiaRsAttribLayout layout;
    size_t effective_offset;
    bool need_divisor_update;
    SkiaRsCachedAttribSlot updated_slot;
};

struct SkiaRsEnableVertexArraysPlan {
    int32_t enable_start;
    int32_t enable_end;
    int32_t disable_start;
    int32_t disable_end;
    uint32_t primitive_restart_action;
    int32_t new_num_enabled;
    bool new_primitive_restart_enabled;
};

}  // namespace

extern "C" {
uint32_t skia_rs_ganesh_gl_gpu_plan_msaa_rb_storage(uint32_t ms_fbo_type);
uint32_t skia_rs_ganesh_gl_gpu_plan_stencil_rb_storage(int32_t sample_cnt, uint32_t ms_fbo_type);

bool skia_rs_ganesh_gl_gpu_can_create_buffer(uint32_t transfer_buffer_type, uint32_t intended_type);
uint32_t skia_rs_ganesh_gl_gpu_buffer_usage_enum(uint32_t buffer_type,
                                                 uint32_t access_pattern,
                                                 uint32_t transfer_buffer_type);
SkiaRsBufferMapPlan skia_rs_ganesh_gl_gpu_plan_buffer_map(uint32_t map_buffer_type,
                                                          uint32_t invalidate_buffer_type,
                                                          uint32_t map_type);
uint32_t skia_rs_ganesh_gl_gpu_plan_buffer_unmap(uint32_t map_buffer_type);
uint32_t skia_rs_ganesh_gl_gpu_plan_buffer_update_invalidate(bool preserve,
                                                             uint32_t invalidate_buffer_type);

int32_t skia_rs_ganesh_gl_gpu_texture_type_from_target(uint32_t target);
uint32_t skia_rs_ganesh_gl_gpu_target_from_texture_type(uint32_t texture_type);
bool skia_rs_ganesh_gl_gpu_should_delete_texture_on_release(uint32_t tex_id, bool is_borrowed);

uint32_t skia_rs_ganesh_gl_gpu_stencil_bits_to_format(int32_t stencil_bits);
bool skia_rs_ganesh_gl_gpu_rt_is_fbo0_flag(uint32_t multisample_fbo_id,
                                           uint32_t single_sample_fbo_id);
bool skia_rs_ganesh_gl_gpu_rt_can_attempt_stencil(bool is_owned,
                                                  int32_t num_samples,
                                                  bool use_multisample_fbo);
int32_t skia_rs_ganesh_gl_gpu_rt_samples_not_in_texture(int32_t total_memory_samples_per_pixel,
                                                        bool has_texture);
uint32_t skia_rs_ganesh_gl_gpu_plan_ensure_dynamic_msaa(uint32_t multisample_fbo_id,
                                                        int32_t internal_sample_count,
                                                        bool msaa_resolves_automatically,
                                                        bool has_texture);
SkiaRsRtBindPlan skia_rs_ganesh_gl_gpu_plan_rt_bind_internal(
        uint32_t single_sample_fbo_id,
        uint32_t multisample_fbo_id,
        bool use_multisample_fbo,
        bool dmsaa_r2t_is_multisample,
        bool bind_texture0_when_changing_msaa,
        int32_t rt_num_samples,
        int32_t internal_msaa_count,
        bool needs_stencil_bind,
        bool has_stencil_attachment,
        bool stencil_is_packed_depth_stencil);
SkiaRsRtResolveBindPlan skia_rs_ganesh_gl_gpu_plan_rt_bind_for_resolve(uint8_t direction);
SkiaRsRtReleasePlan skia_rs_ganesh_gl_gpu_plan_rt_release(bool is_borrowed,
                                                          uint32_t single_sample_fbo_id,
                                                          uint32_t multisample_fbo_id,
                                                          uint32_t ms_color_rb_id);

bool skia_rs_ganesh_gl_gpu_should_delete_semaphore_sync(bool has_sync, bool is_owned);
SkiaRsFinishCbCleanupPlan skia_rs_ganesh_gl_gpu_plan_finish_cb_check_cleanup(bool has_sync,
                                                                             int32_t timer_query);
SkiaRsFinishCbCleanupPlan skia_rs_ganesh_gl_gpu_plan_finish_cb_call_all_cleanup(
        bool do_delete, bool has_sync, int32_t timer_query);

bool skia_rs_ganesh_gl_gpu_plan_attrib_set(const SkiaRsCachedAttribSlot* current,
                                           bool is_cpu_buffer,
                                           size_t cpu_data_addr,
                                           uint32_t gpu_buffer_unique_id,
                                           uint32_t cpu_type,
                                           int32_t gpu_type,
                                           bool gpu_type_is_float,
                                           int32_t stride,
                                           size_t offset_in_bytes,
                                           int32_t divisor,
                                           bool draw_instanced_support,
                                           SkiaRsAttribSetPlan* out_plan);
SkiaRsEnableVertexArraysPlan skia_rs_ganesh_gl_gpu_plan_enable_vertex_arrays(
        bool enable_state_is_valid,
        int32_t cur_num_enabled,
        int32_t total_attrib_count,
        int32_t desired_enabled_count,
        bool use_primitive_restart_cap,
        bool cur_primitive_restart_enabled,
        bool desired_primitive_restart);
uint32_t skia_rs_ganesh_gl_gpu_plan_vao_bind_index_buffer(bool is_cpu_buffer,
                                                          uint32_t current_index_buffer_uid,
                                                          uint32_t new_gpu_buffer_uid,
                                                          uint32_t* out_new_uid);
}  // extern "C"

#define GL_ALLOC_CALL_GPU(gpu, call)                         \
    [&] {                                                    \
        if ((gpu)->glCaps().skipErrorChecks()) {             \
            GR_GL_CALL((gpu)->glInterface(), call);          \
            return static_cast<GrGLenum>(GR_GL_NO_ERROR);    \
        } else {                                             \
            (gpu)->clearErrorsAndCheckForOOM();              \
            GR_GL_CALL_NOERRCHECK((gpu)->glInterface(), call); \
            return (gpu)->getErrorAndCheckForOOM();          \
        }                                                    \
    }()

// ============================================================================
// 1. GrGLAttachment (`src/gpu/ganesh/gl/GrGLAttachment.cpp`)
// ============================================================================

static bool exec_renderbuffer_storage(GrGLGpu* gpu,
                                      uint32_t storageKind,
                                      int sampleCount,
                                      GrGLenum format,
                                      int width,
                                      int height) {
    GrGLenum error = GR_GL_NO_ERROR;
    switch (storageKind) {
        case 1:  // SingleSample
            error = GL_ALLOC_CALL_GPU(
                    gpu, RenderbufferStorage(GR_GL_RENDERBUFFER, format, width, height));
            break;
        case 2:  // StandardMsaa
            error = GL_ALLOC_CALL_GPU(
                    gpu,
                    RenderbufferStorageMultisample(
                            GR_GL_RENDERBUFFER, sampleCount, format, width, height));
            break;
        case 3:  // AppleMsaa
            error = GL_ALLOC_CALL_GPU(
                    gpu,
                    RenderbufferStorageMultisampleES2APPLE(
                            GR_GL_RENDERBUFFER, sampleCount, format, width, height));
            break;
        case 4:  // ExtMsaa
            error = GL_ALLOC_CALL_GPU(
                    gpu,
                    RenderbufferStorageMultisampleES2EXT(
                            GR_GL_RENDERBUFFER, sampleCount, format, width, height));
            break;
        default:
            SkUNREACHABLE;
    }
    return error == GR_GL_NO_ERROR;
}

sk_sp<GrGLAttachment> GrGLAttachment::MakeStencil(GrGLGpu* gpu,
                                                  SkISize dimensions,
                                                  int sampleCnt,
                                                  GrGLFormat format) {
    GrGLuint rbID = 0;
    GR_GL_CALL(gpu->glInterface(), GenRenderbuffers(1, &rbID));
    if (!rbID) {
        return nullptr;
    }
    GR_GL_CALL(gpu->glInterface(), BindRenderbuffer(GR_GL_RENDERBUFFER, rbID));
    GrGLenum glFmt = GrGLFormatToEnum(format);
    uint32_t storageKind = skia_rs_ganesh_gl_gpu_plan_stencil_rb_storage(
            sampleCnt, static_cast<uint32_t>(gpu->glCaps().msFBOType()));
    if (!exec_renderbuffer_storage(
                gpu, storageKind, sampleCnt, glFmt, dimensions.width(), dimensions.height())) {
        GR_GL_CALL(gpu->glInterface(), DeleteRenderbuffers(1, &rbID));
        return nullptr;
    }

    return sk_sp<GrGLAttachment>(new GrGLAttachment(gpu,
                                                    rbID,
                                                    dimensions,
                                                    GrAttachment::UsageFlags::kStencilAttachment,
                                                    sampleCnt,
                                                    format,
                                                    /*label=*/"GLAttachmentMakeStencil"));
}

sk_sp<GrGLAttachment> GrGLAttachment::MakeMSAA(GrGLGpu* gpu,
                                               SkISize dimensions,
                                               int sampleCnt,
                                               GrGLFormat format) {
    GrGLuint rbID = 0;
    GR_GL_CALL(gpu->glInterface(), GenRenderbuffers(1, &rbID));
    if (!rbID) {
        return nullptr;
    }
    GR_GL_CALL(gpu->glInterface(), BindRenderbuffer(GR_GL_RENDERBUFFER, rbID));
    GrGLenum glFmt = gpu->glCaps().getRenderbufferInternalFormat(format);
    uint32_t storageKind = skia_rs_ganesh_gl_gpu_plan_msaa_rb_storage(
            static_cast<uint32_t>(gpu->glCaps().msFBOType()));
    if (!exec_renderbuffer_storage(
                gpu, storageKind, sampleCnt, glFmt, dimensions.width(), dimensions.height())) {
        GR_GL_CALL(gpu->glInterface(), DeleteRenderbuffers(1, &rbID));
        return nullptr;
    }

    return sk_sp<GrGLAttachment>(new GrGLAttachment(gpu,
                                                    rbID,
                                                    dimensions,
                                                    GrAttachment::UsageFlags::kColorAttachment,
                                                    sampleCnt,
                                                    format,
                                                    /*label=*/"GLAttachmentMakeMSAA"));
}

void GrGLAttachment::onRelease() {
    if (0 != fRenderbufferID) {
        GrGLGpu* gpuGL = static_cast<GrGLGpu*>(this->getGpu());
        const GrGLInterface* gl = gpuGL->glInterface();
        GR_GL_CALL(gl, DeleteRenderbuffers(1, &fRenderbufferID));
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
    if (!this->getLabel().empty()) {
        const std::string label = "_Skia_" + this->getLabel();
        GrGLGpu* glGpu = static_cast<GrGLGpu*>(this->getGpu());
        if (glGpu->glCaps().debugSupport()) {
            GR_GL_CALL(glGpu->glInterface(),
                       ObjectLabel(GR_GL_TEXTURE, fRenderbufferID, -1, label.c_str()));
        }
    }
}

// ============================================================================
// 2. GrGLBuffer (`src/gpu/ganesh/gl/GrGLBuffer.cpp`)
// ============================================================================

static inline GrGLenum exec_invalidate_buffer(GrGLGpu* gpu,
                                              uint32_t invalidateKind,
                                              GrGLenum target,
                                              GrGLenum usage,
                                              GrGLuint bufferID,
                                              size_t bufferSize) {
    switch (invalidateKind) {
        case 0:  // None
            return GR_GL_NO_ERROR;
        case 1:  // NullBufferData
            return GL_ALLOC_CALL_GPU(gpu, BufferData(target, bufferSize, nullptr, usage));
        case 2:  // InvalidateBufferData
            GR_GL_CALL(gpu->glInterface(), InvalidateBufferData(bufferID));
            return GR_GL_NO_ERROR;
        default:
            SkUNREACHABLE;
    }
}

sk_sp<GrGLBuffer> GrGLBuffer::Make(GrGLGpu* gpu,
                                   size_t size,
                                   GrGpuBufferType intendedType,
                                   GrAccessPattern accessPattern) {
    if (!skia_rs_ganesh_gl_gpu_can_create_buffer(
                static_cast<uint32_t>(gpu->glCaps().transferBufferType()),
                static_cast<uint32_t>(intendedType))) {
        return nullptr;
    }

    sk_sp<GrGLBuffer> buffer(
            new GrGLBuffer(gpu, size, intendedType, accessPattern, /*label=*/"MakeGlBuffer"));
    if (0 == buffer->bufferID()) {
        return nullptr;
    }
    return buffer;
}

GrGLBuffer::GrGLBuffer(GrGLGpu* gpu,
                       size_t size,
                       GrGpuBufferType intendedType,
                       GrAccessPattern accessPattern,
                       std::string_view label)
        : INHERITED(gpu, size, intendedType, accessPattern, label)
        , fIntendedType(intendedType)
        , fBufferID(0)
        , fUsage(skia_rs_ganesh_gl_gpu_buffer_usage_enum(
                  static_cast<uint32_t>(intendedType),
                  static_cast<uint32_t>(accessPattern),
                  static_cast<uint32_t>(gpu->glCaps().transferBufferType())))
        , fHasAttachedToTexture(false) {
    GR_GL_CALL(this->glGpu()->glInterface(), GenBuffers(1, &fBufferID));
    if (fBufferID) {
        GrGLenum target = gpu->bindBuffer(fIntendedType, this);
        GrGLenum error = GL_ALLOC_CALL_GPU(
                this->glGpu(), BufferData(target, (GrGLsizeiptr)size, nullptr, fUsage));
        if (error != GR_GL_NO_ERROR) {
            GR_GL_CALL(this->glGpu()->glInterface(), DeleteBuffers(1, &fBufferID));
            fBufferID = 0;
        }
    }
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
            GR_GL_CALL(this->glGpu()->glInterface(), DeleteBuffers(1, &fBufferID));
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
    SkASSERT(fBufferID);
    SkASSERT(!this->wasDestroyed());
    SkASSERT(!this->isMapped());

    SkiaRsBufferMapPlan plan = skia_rs_ganesh_gl_gpu_plan_buffer_map(
            static_cast<uint32_t>(this->glCaps().mapBufferType()),
            static_cast<uint32_t>(this->glCaps().invalidateBufferType()),
            static_cast<uint32_t>(type));
    switch (plan.method) {
        case 0:  // None
            return;
        case 1: {  // MapBuffer
            GrGLenum target = this->glGpu()->bindBuffer(fIntendedType, this);
            if (plan.invalidate_kind != 0) {
                GrGLenum error = exec_invalidate_buffer(this->glGpu(),
                                                        plan.invalidate_kind,
                                                        target,
                                                        fUsage,
                                                        fBufferID,
                                                        this->size());
                if (error != GR_GL_NO_ERROR) {
                    return;
                }
            }
            GR_GL_CALL_RET(this->glGpu()->glInterface(), fMapPtr, MapBuffer(target, plan.access_flags));
            break;
        }
        case 2: {  // MapBufferRange
            GrGLenum target = this->glGpu()->bindBuffer(fIntendedType, this);
            GR_GL_CALL_RET(this->glGpu()->glInterface(),
                           fMapPtr,
                           MapBufferRange(target, 0, this->size(), plan.access_flags));
            break;
        }
        case 3: {  // MapBufferSubData (Chromium)
            GrGLenum target = this->glGpu()->bindBuffer(fIntendedType, this);
            GR_GL_CALL_RET(this->glGpu()->glInterface(),
                           fMapPtr,
                           MapBufferSubData(target, 0, this->size(), plan.access_flags));
            break;
        }
    }
}

void GrGLBuffer::onUnmap(MapType) {
    SkASSERT(fBufferID);
    uint32_t method = skia_rs_ganesh_gl_gpu_plan_buffer_unmap(
            static_cast<uint32_t>(this->glCaps().mapBufferType()));
    switch (method) {
        case 0:
            SkUNREACHABLE;
        case 1: {
            GrGLenum target = this->glGpu()->bindBuffer(fIntendedType, this);
            GR_GL_CALL(this->glGpu()->glInterface(), UnmapBuffer(target));
            break;
        }
        case 2:
            this->glGpu()->bindBuffer(fIntendedType, this);
            GR_GL_CALL(this->glGpu()->glInterface(), UnmapBufferSubData(fMapPtr));
            break;
    }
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
    GrGLenum target = this->glGpu()->bindBuffer(fIntendedType, this);
    uint32_t invKind = skia_rs_ganesh_gl_gpu_plan_buffer_update_invalidate(
            preserve, static_cast<uint32_t>(this->glCaps().invalidateBufferType()));
    if (invKind != 0) {
        GrGLenum error =
                exec_invalidate_buffer(this->glGpu(), invKind, target, fUsage, fBufferID, this->size());
        if (error != GR_GL_NO_ERROR) {
            return false;
        }
    }
    GR_GL_CALL(this->glGpu()->glInterface(), BufferSubData(target, offset, size, src));
    return true;
}

void GrGLBuffer::onSetLabel() {
    SkASSERT(fBufferID);
    if (!this->getLabel().empty()) {
        const std::string label = "_Skia_" + this->getLabel();
        if (this->glGpu()->glCaps().debugSupport()) {
            GR_GL_CALL(this->glGpu()->glInterface(),
                       ObjectLabel(GR_GL_BUFFER, fBufferID, -1, label.c_str()));
        }
    }
}

void GrGLBuffer::setMemoryBacking(SkTraceMemoryDump* traceMemoryDump,
                                  const SkString& dumpName) const {
    SkString buffer_id;
    buffer_id.appendU32(this->bufferID());
    traceMemoryDump->setMemoryBacking(dumpName.c_str(), "gl_buffer", buffer_id.c_str());
}

// ============================================================================
// 3. GrGLFinishCallbacks (`src/gpu/ganesh/gl/GrGLFinishCallbacks.cpp`)
// ============================================================================

GrGLFinishCallbacks::GrGLFinishCallbacks(GrGLGpu* gpu) : fGpu(gpu) {}

GrGLFinishCallbacks::~GrGLFinishCallbacks() { this->callAll(true); }

void GrGLFinishCallbacks::add(skgpu::AutoCallback callback, GrGLint timerQuery) {
    SkASSERT(callback);
    FinishCallback finishCallback;
    finishCallback.fCallback = std::move(callback);
    finishCallback.fSync = fGpu->insertSync();
    finishCallback.fTimerQuery = timerQuery;
    fCallbacks.push_back(std::move(finishCallback));
}

void GrGLFinishCallbacks::check() {
    while (!fCallbacks.empty() && fGpu->testSync(fCallbacks.front().fSync)) {
        auto& finishCallback = fCallbacks.front();
        SkiaRsFinishCbCleanupPlan plan = skia_rs_ganesh_gl_gpu_plan_finish_cb_check_cleanup(
                finishCallback.fSync != nullptr, finishCallback.fTimerQuery);
        if (plan.delete_sync) {
            fGpu->deleteSync(finishCallback.fSync);
        }
        skgpu::GpuStats stats;
        if (plan.query_timer) {
            stats.elapsedTime = fGpu->getTimerQueryResult(finishCallback.fTimerQuery);
            if (finishCallback.fCallback.receivesGpuStats()) {
                finishCallback.fCallback.setStats(stats);
            }
        }
        fCallbacks.pop_front();
    }
}

void GrGLFinishCallbacks::callAll(bool doDelete) {
    while (!fCallbacks.empty()) {
        auto& finishCallback = fCallbacks.front();
        SkiaRsFinishCbCleanupPlan plan = skia_rs_ganesh_gl_gpu_plan_finish_cb_call_all_cleanup(
                doDelete, finishCallback.fSync != nullptr, finishCallback.fTimerQuery);
        skgpu::GpuStats stats;
        if (plan.delete_sync) {
            fGpu->deleteSync(finishCallback.fSync);
            if (plan.query_timer) {
                stats.elapsedTime = fGpu->getTimerQueryResult(finishCallback.fTimerQuery);
                if (finishCallback.fCallback.receivesGpuStats()) {
                    finishCallback.fCallback.setStats(stats);
                }
            }
        }
        fCallbacks.pop_front();
    }
}

// ============================================================================
// 4. GrGLSemaphore (`src/gpu/ganesh/gl/GrGLSemaphore.cpp`)
// ============================================================================

GrGLSemaphore::GrGLSemaphore(GrGLGpu* gpu, bool isOwned)
        : fGpu(gpu), fSync(nullptr), fIsOwned(isOwned) {}

GrGLSemaphore::~GrGLSemaphore() {
    if (skia_rs_ganesh_gl_gpu_should_delete_semaphore_sync(fSync != nullptr, fIsOwned)) {
        fGpu->deleteSync(fSync);
    }
}

// ============================================================================
// 5. GrGLTexture (`src/gpu/ganesh/gl/GrGLTexture.cpp`)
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

GrGLTexture::GrGLTexture(GrGLGpu* gpu,
                         skgpu::Budgeted budgeted,
                         const Desc& desc,
                         GrMipmapStatus mipmapStatus,
                         std::string_view label)
        : GrSurface(gpu, desc.fSize, desc.fIsProtected, label)
        , GrTexture(gpu,
                    desc.fSize,
                    desc.fIsProtected,
                    TextureTypeFromTarget(desc.fTarget),
                    mipmapStatus,
                    label)
        , fParameters(sk_make_sp<GrGLTextureParameters>()) {
    this->init(desc);
    this->registerWithCache(budgeted);
    if (GrGLFormatIsCompressed(desc.fFormat)) {
        this->setReadOnly();
    }
}

GrGLTexture::GrGLTexture(GrGLGpu* gpu,
                         const Desc& desc,
                         GrMipmapStatus mipmapStatus,
                         sk_sp<GrGLTextureParameters> parameters,
                         GrWrapCacheable cacheable,
                         GrIOType ioType,
                         std::string_view label)
        : GrSurface(gpu, desc.fSize, desc.fIsProtected, label)
        , GrTexture(gpu,
                    desc.fSize,
                    desc.fIsProtected,
                    TextureTypeFromTarget(desc.fTarget),
                    mipmapStatus,
                    label)
        , fParameters(std::move(parameters)) {
    SkASSERT(fParameters);
    this->init(desc);
    this->registerWithCacheWrapped(cacheable);
    if (ioType == kRead_GrIOType) {
        this->setReadOnly();
    }
}

GrGLTexture::GrGLTexture(GrGLGpu* gpu,
                         const Desc& desc,
                         sk_sp<GrGLTextureParameters> parameters,
                         GrMipmapStatus mipmapStatus,
                         std::string_view label)
        : GrSurface(gpu, desc.fSize, desc.fIsProtected, label)
        , GrTexture(gpu,
                    desc.fSize,
                    desc.fIsProtected,
                    TextureTypeFromTarget(desc.fTarget),
                    mipmapStatus,
                    label) {
    SkASSERT(parameters || desc.fOwnership == GrBackendObjectOwnership::kOwned);
    fParameters = parameters ? std::move(parameters) : sk_make_sp<GrGLTextureParameters>();
    this->init(desc);
}

void GrGLTexture::init(const Desc& desc) {
    SkASSERT(0 != desc.fID);
    SkASSERT(GrGLFormat::kUnknown != desc.fFormat);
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
            GR_GL_CALL(static_cast<GrGLGpu*>(this->getGpu())->glInterface(), DeleteTextures(1, &fID));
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
    GrGLTextureInfo info;
    info.fTarget = target_from_texture_type(this->textureType());
    info.fID = fID;
    info.fFormat = GrGLFormatToEnum(fFormat);
    info.fProtected = skgpu::Protected(this->isProtected());

    return GrBackendTextures::MakeGL(
            this->width(), this->height(), this->mipmapped(), info, fParameters);
}

GrBackendFormat GrGLTexture::backendFormat() const {
    return GrBackendFormats::MakeGL(GrGLFormatToEnum(fFormat),
                                    target_from_texture_type(this->textureType()));
}

sk_sp<GrGLTexture> GrGLTexture::MakeWrapped(GrGLGpu* gpu,
                                            GrMipmapStatus mipmapStatus,
                                            const Desc& desc,
                                            sk_sp<GrGLTextureParameters> parameters,
                                            GrWrapCacheable cacheable,
                                            GrIOType ioType,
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
    SkASSERT(fID);
    SkASSERT(fTextureIDOwnership == GrBackendObjectOwnership::kOwned);
    if (!this->getLabel().empty()) {
        const std::string label = "_Skia_" + this->getLabel();
        GrGLGpu* glGpu = static_cast<GrGLGpu*>(this->getGpu());
        if (glGpu->glCaps().debugSupport()) {
            GR_GL_CALL(glGpu->glInterface(), ObjectLabel(GR_GL_TEXTURE, fID, -1, label.c_str()));
        }
    }
}

void GrGLTexture::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    bool refsWrappedTextureObjects =
            this->fTextureIDOwnership == GrBackendObjectOwnership::kBorrowed;
    if (refsWrappedTextureObjects && !traceMemoryDump->shouldDumpWrappedObjects()) {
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
// 6. GrGLRenderTarget (`src/gpu/ganesh/gl/GrGLRenderTarget.cpp`)
// ============================================================================

GrGLRenderTarget::GrGLRenderTarget(GrGLGpu* gpu,
                                   const SkISize& dimensions,
                                   GrGLFormat format,
                                   int sampleCount,
                                   const IDs& ids,
                                   sk_sp<GrGLAttachment> stencil,
                                   skgpu::Protected isProtected,
                                   std::string_view label)
        : GrSurface(gpu, dimensions, isProtected, label)
        , GrRenderTarget(gpu, dimensions, sampleCount, isProtected, label, std::move(stencil)) {
    this->init(format, ids);
    this->setFlags(gpu->glCaps(), ids);
    this->registerWithCacheWrapped(GrWrapCacheable::kNo);
}

GrGLRenderTarget::GrGLRenderTarget(GrGLGpu* gpu,
                                   const SkISize& dimensions,
                                   GrGLFormat format,
                                   int sampleCount,
                                   const IDs& ids,
                                   skgpu::Protected isProtected,
                                   std::string_view label)
        : GrSurface(gpu, dimensions, isProtected, label)
        , GrRenderTarget(gpu, dimensions, sampleCount, isProtected, label) {
    this->init(format, ids);
    this->setFlags(gpu->glCaps(), ids);
}

inline void GrGLRenderTarget::setFlags(const GrGLCaps& glCaps, const IDs& idDesc) {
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

// Non-static to match original GrGLRenderTarget.cpp symbol table.
GrGLFormat stencil_bits_to_format(int stencilBits) {
    SkASSERT(stencilBits);
    GrGLFormat fmt = static_cast<GrGLFormat>(skia_rs_ganesh_gl_gpu_stencil_bits_to_format(stencilBits));
    SkASSERT(fmt != GrGLFormat::kUnknown);
    return fmt;
}

sk_sp<GrGLRenderTarget> GrGLRenderTarget::MakeWrapped(GrGLGpu* gpu,
                                                      const SkISize& dimensions,
                                                      GrGLFormat format,
                                                      int sampleCount,
                                                      const IDs& idDesc,
                                                      int stencilBits,
                                                      skgpu::Protected isProtected,
                                                      std::string_view label) {
    sk_sp<GrGLAttachment> sb;
    if (stencilBits) {
        GrGLFormat sFmt = stencil_bits_to_format(stencilBits);
        sb = GrGLAttachment::MakeWrappedRenderBuffer(gpu,
                                                     /*renderbufferID=*/0,
                                                     dimensions,
                                                     GrAttachment::UsageFlags::kStencilAttachment,
                                                     sampleCount,
                                                     sFmt);
    }
    return sk_sp<GrGLRenderTarget>(new GrGLRenderTarget(
            gpu, dimensions, format, sampleCount, idDesc, std::move(sb), isProtected, label));
}

GrBackendRenderTarget GrGLRenderTarget::getBackendRenderTarget() const {
    bool useMultisampleFBO = (this->numSamples() > 1);
    GrGLFramebufferInfo fbi;
    fbi.fFBOID = (useMultisampleFBO) ? fMultisampleFBOID : fSingleSampleFBOID;
    fbi.fFormat = GrGLFormatToEnum(this->format());
    fbi.fProtected = skgpu::Protected(this->isProtected());
    int numStencilBits = 0;
    if (GrAttachment* stencil = this->getStencilAttachment(useMultisampleFBO)) {
        numStencilBits = GrBackendFormatStencilBits(stencil->backendFormat());
    }

    return GrBackendRenderTargets::MakeGL(
            this->width(), this->height(), this->numSamples(), numStencilBits, fbi);
}

GrBackendFormat GrGLRenderTarget::backendFormat() const {
    return GrBackendFormats::MakeGL(GrGLFormatToEnum(fRTFormat), GR_GL_TEXTURE_2D);
}

size_t GrGLRenderTarget::onGpuMemorySize() const {
    return GrSurface::ComputeSize(this->backendFormat(),
                                  this->dimensions(),
                                  fTotalMemorySamplesPerPixel,
                                  skgpu::Mipmapped::kNo);
}

void GrGLRenderTarget::onSetLabel() {
    SkASSERT(fMSColorRenderbufferID);
    SkASSERT(fRTFBOOwnership == GrBackendObjectOwnership::kOwned);
}

bool GrGLRenderTarget::completeStencilAttachment(GrAttachment* stencil, bool useMultisampleFBO) {
    if (this->getStencilAttachment(useMultisampleFBO) != stencil) {
        fNeedsStencilAttachmentBind[useMultisampleFBO] = true;
    }
    return true;
}

bool GrGLRenderTarget::ensureDynamicMSAAAttachment() {
    SkASSERT(this->numSamples() == 1);
    GrResourceProvider* resourceProvider = this->getContext()->priv().resourceProvider();
    const GrCaps& caps = *this->getGpu()->caps();
    int internalSampleCount = caps.internalMultisampleCount(this->backendFormat());

    uint32_t action = skia_rs_ganesh_gl_gpu_plan_ensure_dynamic_msaa(
            fMultisampleFBOID,
            internalSampleCount,
            resourceProvider->caps()->msaaResolvesAutomatically(),
            this->asTexture() != nullptr);
    switch (action) {
        case 0:  // AlreadyReady
            return true;
        case 1:  // Unsupported
            return false;
        case 2:  // ReuseSingleSampleFbo
            SkASSERT(!fDynamicMSAAAttachment);
            fMultisampleFBOID = fSingleSampleFBOID;
            return true;
        case 3: {  // CreateNewFboAndAttachment
            SkASSERT(!fDynamicMSAAAttachment);
            GR_GL_CALL(this->getGLGpu()->glInterface(), GenFramebuffers(1, &fMultisampleFBOID));
            if (!fMultisampleFBOID) {
                return false;
            }
            this->getGLGpu()->bindFramebuffer(GR_GL_FRAMEBUFFER, fMultisampleFBOID);
            fDynamicMSAAAttachment.reset(
                    static_cast<GrGLAttachment*>(resourceProvider->getDiscardableMSAAAttachment(
                            this->dimensions(),
                            this->backendFormat(),
                            internalSampleCount,
                            GrProtected(this->isProtected()),
                            GrMemoryless::kNo).release()));
            if (!fDynamicMSAAAttachment) {
                return false;
            }
            GR_GL_CALL(this->getGLGpu()->glInterface(),
                       FramebufferRenderbuffer(GR_GL_FRAMEBUFFER,
                                               GR_GL_COLOR_ATTACHMENT0,
                                               GR_GL_RENDERBUFFER,
                                               fDynamicMSAAAttachment->renderbufferID()));
            return true;
        }
        default:
            SkUNREACHABLE;
    }
}

void GrGLRenderTarget::bindInternal(GrGLenum fboTarget, bool useMultisampleFBO) {
    GrAttachment* stencil = this->getStencilAttachment(useMultisampleFBO);
    bool stencilPacked = stencil
                                 ? GrGLFormatIsPackedDepthStencil(
                                           static_cast<const GrGLAttachment*>(stencil)->format())
                                 : false;
    int internalMsaa = (this->numSamples() > 1)
                               ? this->numSamples()
                               : this->getGpu()->caps()->internalMultisampleCount(
                                         this->backendFormat());

    SkiaRsRtBindPlan plan = skia_rs_ganesh_gl_gpu_plan_rt_bind_internal(
            fSingleSampleFBOID,
            fMultisampleFBOID,
            useMultisampleFBO,
            fDMSAARenderToTextureFBOIsMultisample,
            this->getGLGpu()->glCaps().bindTexture0WhenChangingTextureFBOMultisampleCount(),
            this->numSamples(),
            internalMsaa,
            fNeedsStencilAttachmentBind[useMultisampleFBO],
            stencil != nullptr,
            stencilPacked);

    this->getGLGpu()->bindFramebuffer(fboTarget, plan.fbo_id);

    if (plan.reconfigure_dmsaa_tex_attachment) {
        auto* glTex = static_cast<GrGLTexture*>(this->asTexture());
        if (plan.bind_texture0_first) {
            GR_GL_CALL(this->getGLGpu()->glInterface(),
                       FramebufferTexture2D(fboTarget,
                                            GR_GL_COLOR_ATTACHMENT0,
                                            GR_GL_TEXTURE_2D,
                                            0,
                                            0));
        }
        if (plan.attach_tex_multisample) {
            GR_GL_CALL(this->getGLGpu()->glInterface(),
                       FramebufferTexture2DMultisample(fboTarget,
                                                       GR_GL_COLOR_ATTACHMENT0,
                                                       glTex->target(),
                                                       glTex->textureID(),
                                                       0,
                                                       plan.tex_sample_count));
        } else {
            GR_GL_CALL(this->getGLGpu()->glInterface(),
                       FramebufferTexture2D(fboTarget,
                                            GR_GL_COLOR_ATTACHMENT0,
                                            glTex->target(),
                                            glTex->textureID(),
                                            0));
        }
        fDMSAARenderToTextureFBOIsMultisample = plan.new_dmsaa_is_multisample;
        fNeedsStencilAttachmentBind[useMultisampleFBO] = true;
    }

    if (plan.bind_stencil) {
        if (stencil) {
            const GrGLAttachment* glStencil = static_cast<const GrGLAttachment*>(stencil);
            GR_GL_CALL(this->getGLGpu()->glInterface(),
                       FramebufferRenderbuffer(fboTarget,
                                               GR_GL_STENCIL_ATTACHMENT,
                                               GR_GL_RENDERBUFFER,
                                               glStencil->renderbufferID()));
            GR_GL_CALL(this->getGLGpu()->glInterface(),
                       FramebufferRenderbuffer(fboTarget,
                                               GR_GL_DEPTH_ATTACHMENT,
                                               GR_GL_RENDERBUFFER,
                                               plan.attach_packed_depth ? glStencil->renderbufferID()
                                                                        : 0));
        } else {
            GR_GL_CALL(this->getGLGpu()->glInterface(),
                       FramebufferRenderbuffer(fboTarget,
                                               GR_GL_STENCIL_ATTACHMENT,
                                               GR_GL_RENDERBUFFER,
                                               0));
            GR_GL_CALL(this->getGLGpu()->glInterface(),
                       FramebufferRenderbuffer(fboTarget,
                                               GR_GL_DEPTH_ATTACHMENT,
                                               GR_GL_RENDERBUFFER,
                                               0));
        }
#ifdef SK_DEBUG
        if (!this->getGLGpu()->glCaps().skipErrorChecks() &&
            !this->getGLGpu()->glCaps().rebindColorAttachmentAfterCheckFramebufferStatus()) {
            GrGLenum status;
            GR_GL_CALL_RET(this->getGLGpu()->glInterface(), status, CheckFramebufferStatus(fboTarget));
            if (status != GR_GL_FRAMEBUFFER_COMPLETE) {
                SkDebugf("WARNING: failed to attach stencil.\n");
            }
        }
#endif
        fNeedsStencilAttachmentBind[useMultisampleFBO] = false;
    }
}

void GrGLRenderTarget::bindForResolve(GrGLGpu::ResolveDirection resolveDirection) {
    SkASSERT(fMultisampleFBOID != 0);
    SkASSERT(!this->isMultisampledRenderToTexture());
    SkASSERT(resolveDirection == GrGLGpu::ResolveDirection::kMSAAToSingle ||
             this->getGLGpu()->glCaps().canResolveSingleToMSAA());

    SkiaRsRtResolveBindPlan plan =
            skia_rs_ganesh_gl_gpu_plan_rt_bind_for_resolve(static_cast<uint8_t>(resolveDirection));
    this->bindInternal(GR_GL_READ_FRAMEBUFFER, plan.read_use_multisample);
    this->bindInternal(GR_GL_DRAW_FRAMEBUFFER, plan.draw_use_multisample);
}

void GrGLRenderTarget::onRelease() {
    SkiaRsRtReleasePlan plan = skia_rs_ganesh_gl_gpu_plan_rt_release(
            GrBackendObjectOwnership::kBorrowed == fRTFBOOwnership,
            fSingleSampleFBOID,
            fMultisampleFBOID,
            fMSColorRenderbufferID);
    if (plan.delete_single_fbo || plan.delete_multisample_fbo || plan.delete_ms_color_rb) {
        GrGLGpu* gpu = this->getGLGpu();
        if (plan.delete_single_fbo) {
            gpu->deleteFramebuffer(fSingleSampleFBOID);
        }
        if (plan.delete_multisample_fbo) {
            gpu->deleteFramebuffer(fMultisampleFBOID);
        }
        if (plan.delete_ms_color_rb) {
            GR_GL_CALL(gpu->glInterface(), DeleteRenderbuffers(1, &fMSColorRenderbufferID));
        }
    }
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
            this->fRTFBOOwnership == GrBackendObjectOwnership::kOwned,
            this->numSamples(),
            useMultisampleFBO);
}

void GrGLRenderTarget::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    bool refsWrappedRenderTargetObjects =
            this->fRTFBOOwnership == GrBackendObjectOwnership::kBorrowed;
    if (refsWrappedRenderTargetObjects && !traceMemoryDump->shouldDumpWrappedObjects()) {
        return;
    }

    int numSamplesNotInTexture = skia_rs_ganesh_gl_gpu_rt_samples_not_in_texture(
            fTotalMemorySamplesPerPixel, this->asTexture() != nullptr);
    if (numSamplesNotInTexture >= 1) {
        size_t size = GrSurface::ComputeSize(this->backendFormat(),
                                             this->dimensions(),
                                             numSamplesNotInTexture,
                                             skgpu::Mipmapped::kNo);

        SkString resourceName = this->getResourceName();
        resourceName.append("/renderbuffer");

        this->dumpMemoryStatisticsPriv(traceMemoryDump, resourceName, "RenderTarget", size);

        SkString renderbuffer_id;
        renderbuffer_id.appendU32(fMSColorRenderbufferID);
        traceMemoryDump->setMemoryBacking(
                resourceName.c_str(), "gl_renderbuffer", renderbuffer_id.c_str());
    }
}

// ============================================================================
// 7. GrGLTextureRenderTarget (`src/gpu/ganesh/gl/GrGLTextureRenderTarget.cpp`)
// ============================================================================

GrGLTextureRenderTarget::GrGLTextureRenderTarget(GrGLGpu* gpu,
                                                 skgpu::Budgeted budgeted,
                                                 int sampleCount,
                                                 const GrGLTexture::Desc& texDesc,
                                                 const GrGLRenderTarget::IDs& rtIDs,
                                                 GrMipmapStatus mipmapStatus,
                                                 std::string_view label)
        : GrSurface(gpu, texDesc.fSize, texDesc.fIsProtected, label)
        , GrGLTexture(gpu, texDesc, nullptr, mipmapStatus, label)
        , GrGLRenderTarget(
                  gpu, texDesc.fSize, texDesc.fFormat, sampleCount, rtIDs, texDesc.fIsProtected, label) {
    this->registerWithCache(budgeted);
}

GrGLTextureRenderTarget::GrGLTextureRenderTarget(GrGLGpu* gpu,
                                                 int sampleCount,
                                                 const GrGLTexture::Desc& texDesc,
                                                 sk_sp<GrGLTextureParameters> parameters,
                                                 const GrGLRenderTarget::IDs& rtIDs,
                                                 GrWrapCacheable cacheable,
                                                 GrMipmapStatus mipmapStatus,
                                                 std::string_view label)
        : GrSurface(gpu, texDesc.fSize, texDesc.fIsProtected, label)
        , GrGLTexture(gpu, texDesc, std::move(parameters), mipmapStatus, label)
        , GrGLRenderTarget(
                  gpu, texDesc.fSize, texDesc.fFormat, sampleCount, rtIDs, texDesc.fIsProtected, label) {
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

bool GrGLTextureRenderTarget::canAttemptStencilAttachment(bool useMultisampleFBO) const {
    SkASSERT(!this->getGpu()->getContext()->priv().caps()->avoidStencilBuffers());
    return true;
}

sk_sp<GrGLTextureRenderTarget> GrGLTextureRenderTarget::MakeWrapped(
        GrGLGpu* gpu,
        int sampleCount,
        const GrGLTexture::Desc& texDesc,
        sk_sp<GrGLTextureParameters> parameters,
        const GrGLRenderTarget::IDs& rtIDs,
        GrWrapCacheable cacheable,
        GrMipmapStatus mipmapStatus,
        std::string_view label) {
    return sk_sp<GrGLTextureRenderTarget>(new GrGLTextureRenderTarget(
            gpu, sampleCount, texDesc, std::move(parameters), rtIDs, cacheable, mipmapStatus, label));
}

size_t GrGLTextureRenderTarget::onGpuMemorySize() const {
    return GrSurface::ComputeSize(
            this->backendFormat(), this->dimensions(), this->totalMemorySamplesPerPixel(), this->mipmapped());
}

void GrGLTextureRenderTarget::onSetLabel() { GrGLTexture::onSetLabel(); }

// ============================================================================
// 8. GrGLVertexArray (`src/gpu/ganesh/gl/GrGLVertexArray.cpp`)
// ============================================================================

void GrGLAttribArrayState::set(GrGLGpu* gpu,
                               int index,
                               const GrBuffer* vertexBuffer,
                               GrVertexAttribType cpuType,
                               SkSLType gpuType,
                               GrGLsizei stride,
                               size_t offsetInBytes,
                               int divisor) {
    SkASSERT(index >= 0 && index < fAttribArrayStates.size());
    SkASSERT(0 == divisor || gpu->caps()->drawInstancedSupport());
    AttribArrayState* array = &fAttribArrayStates[index];

    SkiaRsCachedAttribSlot curSlot{
            array->fVertexBufferUniqueID.asUInt(),
            array->fUsingCpuBuffer,
            static_cast<uint32_t>(cpuType == array->fCPUType ? cpuType : array->fCPUType),
            static_cast<int32_t>(array->fGPUType),
            array->fStride,
            array->fOffset,
            array->fDivisor,
    };
    bool isCpu = vertexBuffer->isCpuBuffer();
    size_t cpuAddr = isCpu ? reinterpret_cast<uintptr_t>(
                                     static_cast<const GrCpuBuffer*>(vertexBuffer)->data())
                           : 0;
    uint32_t gpuUid = isCpu ? 0 : static_cast<const GrGpuBuffer*>(vertexBuffer)->uniqueID().asUInt();

    SkiaRsAttribSetPlan plan;
    bool ok = skia_rs_ganesh_gl_gpu_plan_attrib_set(
            &curSlot,
            isCpu,
            cpuAddr,
            gpuUid,
            static_cast<uint32_t>(cpuType),
            static_cast<int32_t>(gpuType),
            SkSLTypeIsFloatType(gpuType),
            stride,
            offsetInBytes,
            divisor,
            gpu->caps()->drawInstancedSupport(),
            &plan);
    if (!ok) {
        SK_ABORT("Unknown vertex attrib type");
    }

    array->fUsingCpuBuffer = plan.updated_slot.using_cpu_buffer;
    if (!plan.updated_slot.using_cpu_buffer) {
        array->fVertexBufferUniqueID =
                isCpu ? GrGpuResource::UniqueID()
                      : static_cast<const GrGpuBuffer*>(vertexBuffer)->uniqueID();
    }

    if (plan.need_pointer_update) {
        gpu->bindBuffer(GrGpuBufferType::kVertex, vertexBuffer);
        if (plan.use_float_pointer) {
            GR_GL_CALL(gpu->glInterface(),
                       VertexAttribPointer(index,
                                           plan.layout.count,
                                           plan.layout.gl_type,
                                           plan.layout.normalized,
                                           stride,
                                           reinterpret_cast<const GrGLvoid*>(plan.effective_offset)));
        } else {
            SkASSERT(gpu->caps()->shaderCaps()->fIntegerSupport);
            SkASSERT(!plan.layout.normalized);
            GR_GL_CALL(gpu->glInterface(),
                       VertexAttribIPointer(index,
                                            plan.layout.count,
                                            plan.layout.gl_type,
                                            stride,
                                            reinterpret_cast<const GrGLvoid*>(plan.effective_offset)));
        }
        array->fCPUType = cpuType;
        array->fGPUType = gpuType;
        array->fStride = stride;
        array->fOffset = plan.effective_offset;
    }
    if (plan.need_divisor_update) {
        SkASSERT(0 == divisor || 1 == divisor);
        GR_GL_CALL(gpu->glInterface(), VertexAttribDivisor(index, divisor));
        array->fDivisor = plan.updated_slot.divisor;
    }
}

void GrGLAttribArrayState::enableVertexArrays(const GrGLGpu* gpu,
                                              int enabledCount,
                                              GrPrimitiveRestart enablePrimitiveRestart) {
    SkASSERT(enabledCount <= fAttribArrayStates.size());
    SkASSERT(GrPrimitiveRestart::kNo == enablePrimitiveRestart ||
             gpu->caps()->usePrimitiveRestart());

    SkiaRsEnableVertexArraysPlan plan = skia_rs_ganesh_gl_gpu_plan_enable_vertex_arrays(
            fEnableStateIsValid,
            fNumEnabledArrays,
            fAttribArrayStates.size(),
            enabledCount,
            gpu->caps()->usePrimitiveRestart(),
            fPrimitiveRestartEnabled == GrPrimitiveRestart::kYes,
            enablePrimitiveRestart == GrPrimitiveRestart::kYes);

    for (int i = plan.enable_start; i < plan.enable_end; ++i) {
        GR_GL_CALL(gpu->glInterface(), EnableVertexAttribArray(i));
    }
    for (int i = plan.disable_start; i < plan.disable_end; ++i) {
        GR_GL_CALL(gpu->glInterface(), DisableVertexAttribArray(i));
    }
    fNumEnabledArrays = plan.new_num_enabled;

    if (plan.primitive_restart_action == 1) {
        GR_GL_CALL(gpu->glInterface(), Enable(GR_GL_PRIMITIVE_RESTART_FIXED_INDEX));
    } else if (plan.primitive_restart_action == 2) {
        GR_GL_CALL(gpu->glInterface(), Disable(GR_GL_PRIMITIVE_RESTART_FIXED_INDEX));
    }
    fPrimitiveRestartEnabled =
            plan.new_primitive_restart_enabled ? GrPrimitiveRestart::kYes : GrPrimitiveRestart::kNo;
    fEnableStateIsValid = true;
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
    uint32_t gpuUid = isCpu ? 0 : static_cast<const GrGLBuffer*>(ibuff)->uniqueID().asUInt();
    uint32_t nextUid = 0;
    uint32_t action = skia_rs_ganesh_gl_gpu_plan_vao_bind_index_buffer(
            isCpu, fIndexBufferUniqueID.asUInt(), gpuUid, &nextUid);
    if (action == 1) {
        GR_GL_CALL(gpu->glInterface(), BindBuffer(GR_GL_ELEMENT_ARRAY_BUFFER, 0));
    } else if (action == 2) {
        const GrGLBuffer* glBuffer = static_cast<const GrGLBuffer*>(ibuff);
        GR_GL_CALL(gpu->glInterface(), BindBuffer(GR_GL_ELEMENT_ARRAY_BUFFER, glBuffer->bufferID()));
        fIndexBufferUniqueID = glBuffer->uniqueID();
    }
    return state;
}

void GrGLVertexArray::invalidateCachedState() {
    fAttribArrays.invalidate();
    fIndexBufferUniqueID.makeInvalid();
}
