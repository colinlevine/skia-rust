/*
 * Copyright 2024 Skia-RS Port
 *
 * Thin C++ bridge for Phase 4A Module P4.12 (`skia-rs-ganesh-tasks`), covering:
 * - GrDDLContext.cpp
 * - GrDDLTask.cpp
 * - GrDeferredDisplayList.cpp
 * - GrDeferredDisplayListRecorder.cpp
 */

#include "include/core/SkCanvas.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkString.h"
#include "include/core/SkSurface.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrContextThreadSafeProxy.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkNoncopyable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/GrDeferredDisplayList.h"
#include "include/private/chromium/GrDeferredDisplayListRecorder.h"
#include "include/private/chromium/GrSurfaceCharacterization.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/ganesh/Device.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDDLTask.h"
#include "src/gpu/ganesh/GrDeferredDisplayListPriv.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawingManager.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrRenderTask.h"
#include "src/gpu/ganesh/GrResourceAllocator.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/surface/SkSurface_Ganesh.h"
#include "src/image/SkSurface_Base.h"

#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <utility>
#include <vector>

class GrOpFlushState;
class GrProgramInfo;
class GrResourceProvider;
struct SkIRect;

using namespace skia_private;

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);
using FfiDdlProgramMapEntryCb = void (*)(
        void* ctx, const uint8_t* desc_bytes, size_t desc_len, size_t program_info_ptr);

struct FfiDdlRecorderInitInput {
    bool characterization_valid;
    uint32_t backend;
    bool uses_gl_fbo0;
    bool is_textureable;
    bool vk_rt_supports_input_attachment;
    bool vulkan_secondary_cb_compatible;
    bool bottom_left_origin;
    int32_t sample_count;
    bool caps_msaa_resolves_automatically;
};

struct FfiDdlRecorderInitPlan {
    bool valid;
    uint32_t surface_flags;
    bool include_texture_info;
};

}  // namespace

extern "C" {

bool skia_rs_ganesh_tasks_backend_supports_ddl_program_recording(uint32_t backend);

void* skia_rs_ganesh_tasks_ddl_program_map_new();
void skia_rs_ganesh_tasks_ddl_program_map_free(void* handle);
bool skia_rs_ganesh_tasks_ddl_program_map_add(
        void* handle, const uint8_t* desc_bytes, size_t desc_len, size_t program_info_ptr);
void skia_rs_ganesh_tasks_ddl_program_map_foreach(
        const void* handle, FfiDdlProgramMapEntryCb cb, void* ctx);

void skia_rs_ganesh_tasks_plan_ddl_recorder_init(
        const FfiDdlRecorderInitInput* inp, FfiDdlRecorderInitPlan* out_plan);

bool skia_rs_ganesh_tasks_program_iterator_can_compile(
        bool has_direct_context, int32_t index, size_t program_data_count);

bool skia_rs_ganesh_tasks_program_iterator_done(int32_t index, size_t program_data_count);

void skia_rs_ganesh_tasks_format_ddl_subtask_label(
        int32_t index, int32_t total, FfiStrCallback cb, void* ctx);

}  // extern "C"

// ============================================================================
// 1. GrDDLContext
// ============================================================================

class GrDDLContext final : public GrRecordingContext {
public:
    GrDDLContext(sk_sp<GrContextThreadSafeProxy> proxy)
            : INHERITED(std::move(proxy), true) {}

    ~GrDDLContext() override {}

    void abandonContext() override {
        SkASSERT(0);
        INHERITED::abandonContext();
    }

private:
    void recordProgramInfo(const GrProgramInfo* programInfo) final {
        if (!programInfo) {
            return;
        }

        if (!skia_rs_ganesh_tasks_backend_supports_ddl_program_recording(
                    static_cast<uint32_t>(this->backend()))) {
            return;
        }

        const GrCaps* caps = this->caps();
        GrProgramDesc desc = caps->makeDesc(nullptr, *programInfo);
        if (!desc.isValid()) {
            return;
        }

        fProgramInfoMap.add(desc, programInfo);
    }

    void detachProgramData(TArray<ProgramData>* dst) final {
        SkASSERT(dst->empty());
        fProgramInfoMap.toArray(dst);
    }

    class ProgramInfoMap : public ::SkNoncopyable {
    public:
        ProgramInfoMap() : fRustLru(skia_rs_ganesh_tasks_ddl_program_map_new()) {}
        ~ProgramInfoMap() {
            skia_rs_ganesh_tasks_ddl_program_map_free(fRustLru);
        }

        void add(const GrProgramDesc& desc, const GrProgramInfo* programInfo) {
            SkASSERT(desc.isValid());
            size_t nextIdx = fEntries.size();
            if (skia_rs_ganesh_tasks_ddl_program_map_add(
                        fRustLru,
                        reinterpret_cast<const uint8_t*>(desc.asKey()),
                        desc.keyLength(),
                        nextIdx)) {
                fEntries.emplace_back(desc, programInfo);
            }
        }

        void toArray(TArray<ProgramData>* dst) {
            struct EmitCtx {
                const std::vector<std::pair<GrProgramDesc, const GrProgramInfo*>>* entries;
                TArray<ProgramData>* dst;
            } emitCtx{&fEntries, dst};

            auto cb = [](void* rawCtx, const uint8_t*, size_t, size_t entryIdx) {
                auto* c = static_cast<EmitCtx*>(rawCtx);
                const auto& entry = (*c->entries)[entryIdx];
                c->dst->emplace_back(
                        std::make_unique<const GrProgramDesc>(entry.first),
                        entry.second);
            };
            skia_rs_ganesh_tasks_ddl_program_map_foreach(fRustLru, cb, &emitCtx);
        }

    private:
        void* fRustLru;
        std::vector<std::pair<GrProgramDesc, const GrProgramInfo*>> fEntries;
    };

    ProgramInfoMap fProgramInfoMap;

    using INHERITED = GrRecordingContext;
};

sk_sp<GrRecordingContext> GrRecordingContextPriv::MakeDDL(sk_sp<GrContextThreadSafeProxy> proxy) {
    sk_sp<GrRecordingContext> context(new GrDDLContext(std::move(proxy)));

    if (!context->init()) {
        return nullptr;
    }
    return context;
}

// ============================================================================
// 2. GrDDLTask
// ============================================================================

GrDDLTask::GrDDLTask(GrDrawingManager* drawingMgr,
                     sk_sp<GrRenderTargetProxy> ddlTarget,
                     sk_sp<const GrDeferredDisplayList> ddl)
        : fDDL(std::move(ddl))
        , fDDLTarget(std::move(ddlTarget)) {
    for (auto& task : fDDL->priv().renderTasks()) {
        SkASSERT(task->isClosed());

        for (int i = 0; i < task->numTargets(); ++i) {
            drawingMgr->setLastRenderTask(task->target(i), task.get());
        }
    }

    this->setFlag(kClosed_Flag);
}

GrDDLTask::~GrDDLTask() {}

void GrDDLTask::endFlush(GrDrawingManager* drawingManager) {
    for (auto& task : fDDL->priv().renderTasks()) {
        task->endFlush(drawingManager);
    }

    INHERITED::endFlush(drawingManager);
}

void GrDDLTask::disown(GrDrawingManager* drawingManager) {
    for (auto& task : fDDL->priv().renderTasks()) {
        task->disown(drawingManager);
    }

    INHERITED::disown(drawingManager);
}

bool GrDDLTask::onIsUsed(GrSurfaceProxy* proxy) const {
    if (proxy == fDDLTarget.get()) {
        return true;
    }

    for (auto& task : fDDL->priv().renderTasks()) {
        if (task->isUsed(proxy)) {
            return true;
        }
    }

    return false;
}

void GrDDLTask::gatherProxyIntervals(GrResourceAllocator* alloc) const {
    alloc->incOps();

    for (auto& task : fDDL->priv().renderTasks()) {
        task->gatherProxyIntervals(alloc);
    }
}

GrRenderTask::ExpectedOutcome GrDDLTask::onMakeClosed(GrRecordingContext*, SkIRect*) {
    SkASSERT(0);
    return ExpectedOutcome::kTargetUnchanged;
}

bool GrDDLTask::onPrepare(GrOpFlushState* flushState) {
    bool allSucceeded = true;
    for (auto& task : fDDL->priv().renderTasks()) {
        allSucceeded &= task->prepare(flushState);
    }
    return allSucceeded;
}

GrRenderTask::ExecutionResult GrDDLTask::onExecute(GrOpFlushState* flushState) {
    ExecutionResult result;
    for (auto& task : fDDL->priv().renderTasks()) {
        ExecutionResult taskResult = task->execute(flushState);
        result.accum(taskResult);
#if !defined(SK_LEGACY_FLUSH_FAILURE)
        if (!taskResult.fAllTasksSuccessful) {
            break;
        }
#endif
    }

    return result;
}

#if defined(GPU_TEST_UTILS)
void GrDDLTask::dump(const SkString& label,
                     SkString indent,
                     bool printDependencies,
                     bool close) const {
    INHERITED::dump(label, indent, printDependencies, false);

    SkDebugf("%sDDL Target: ", indent.c_str());
    if (fDDLTarget) {
        SkString proxyStr = fDDLTarget->dump();
        SkDebugf("%s", proxyStr.c_str());
    }
    SkDebugf("\n");

    SkDebugf("%s%d sub-tasks\n", indent.c_str(), fDDL->priv().numRenderTasks());

    SkString subIndent(indent);
    subIndent.append("    ");

    int index = 0;
    for (auto& task : fDDL->priv().renderTasks()) {
        SkString subLabel;
        auto cb = [](void* ctx, const char* data, size_t len) {
            static_cast<SkString*>(ctx)->set(data, len);
        };
        skia_rs_ganesh_tasks_format_ddl_subtask_label(
                index++, fDDL->priv().numRenderTasks(), cb, &subLabel);
        task->dump(subLabel, subIndent, printDependencies, true);
    }

    if (close) {
        SkDebugf("%s--------------------------------------------------------------\n\n",
                 indent.c_str());
    }
}
#endif

// ============================================================================
// 3. GrDeferredDisplayList
// ============================================================================

GrDeferredDisplayList::GrDeferredDisplayList(const GrSurfaceCharacterization& characterization,
                                             sk_sp<GrRenderTargetProxy> targetProxy,
                                             sk_sp<LazyProxyData> lazyProxyData)
        : fCharacterization(characterization)
        , fArenas(true)
        , fTargetProxy(std::move(targetProxy))
        , fLazyProxyData(std::move(lazyProxyData)) {
    SkASSERT(fTargetProxy->isDDLTarget());
}

GrDeferredDisplayList::~GrDeferredDisplayList() {
#if defined(SK_DEBUG)
    for (auto& renderTask : fRenderTasks) {
        SkASSERT(renderTask->unique());
    }
#endif
}

GrDeferredDisplayList::ProgramIterator::ProgramIterator(GrDirectContext* dContext,
                                                        GrDeferredDisplayList* ddl)
        : fDContext(dContext)
        , fProgramData(ddl->programData())
        , fIndex(0) {}

GrDeferredDisplayList::ProgramIterator::~ProgramIterator() {}

bool GrDeferredDisplayList::ProgramIterator::compile() {
    if (!skia_rs_ganesh_tasks_program_iterator_can_compile(
                fDContext != nullptr, fIndex, fProgramData.size())) {
        return false;
    }

    return fDContext->priv().compile(fProgramData[fIndex].desc(), fProgramData[fIndex].info());
}

bool GrDeferredDisplayList::ProgramIterator::done() const {
    return skia_rs_ganesh_tasks_program_iterator_done(fIndex, fProgramData.size());
}

void GrDeferredDisplayList::ProgramIterator::next() {
    ++fIndex;
}

namespace skgpu::ganesh {

bool DrawDDL(SkSurface* surface, sk_sp<const GrDeferredDisplayList> ddl) {
    if (!surface || !ddl) {
        return false;
    }
    auto sb = asSB(surface);
    if (!sb->isGaneshBacked()) {
        return false;
    }
    auto gs = static_cast<SkSurface_Ganesh*>(surface);
    return gs->draw(ddl);
}

bool DrawDDL(sk_sp<SkSurface> surface, sk_sp<const GrDeferredDisplayList> ddl) {
    return DrawDDL(surface.get(), ddl);
}

}  // namespace skgpu::ganesh

// ============================================================================
// 4. GrDeferredDisplayListRecorder
// ============================================================================

GrDeferredDisplayListRecorder::GrDeferredDisplayListRecorder(const GrSurfaceCharacterization& c)
        : fCharacterization(c) {
    if (fCharacterization.isValid()) {
        fContext = GrRecordingContextPriv::MakeDDL(fCharacterization.refContextInfo());
    }
}

GrDeferredDisplayListRecorder::~GrDeferredDisplayListRecorder() {}

bool GrDeferredDisplayListRecorder::init() {
    SkASSERT(fContext);
    SkASSERT(!fTargetProxy);
    SkASSERT(!fLazyProxyData);
    SkASSERT(!fSurface);

    if (!fCharacterization.isValid()) {
        return false;
    }

    fLazyProxyData = sk_sp<GrDeferredDisplayList::LazyProxyData>(
            new GrDeferredDisplayList::LazyProxyData);

    auto proxyProvider = fContext->priv().proxyProvider();
    const GrCaps* caps = fContext->priv().caps();

    FfiDdlRecorderInitInput inp{};
    inp.characterization_valid = fCharacterization.isValid();
    inp.backend = static_cast<uint32_t>(fContext->backend());
    inp.uses_gl_fbo0 = fCharacterization.usesGLFBO0();
    inp.is_textureable = fCharacterization.isTextureable();
    inp.vk_rt_supports_input_attachment = fCharacterization.vkRTSupportsInputAttachment();
    inp.vulkan_secondary_cb_compatible = fCharacterization.vulkanSecondaryCBCompatible();
    inp.bottom_left_origin = (fCharacterization.origin() == kBottomLeft_GrSurfaceOrigin);
    inp.sample_count = fCharacterization.sampleCount();
    inp.caps_msaa_resolves_automatically = caps->msaaResolvesAutomatically();

    FfiDdlRecorderInitPlan plan{};
    skia_rs_ganesh_tasks_plan_ddl_recorder_init(&inp, &plan);
    if (!plan.valid) {
        return false;
    }

    GrColorType grColorType = SkColorTypeToGrColorType(fCharacterization.colorType());
    GrInternalSurfaceFlags surfaceFlags =
            static_cast<GrInternalSurfaceFlags>(plan.surface_flags);

    static constexpr GrProxyProvider::TextureInfo kTextureInfo{skgpu::Mipmapped::kNo,
                                                               GrTextureType::k2D};
    const GrProxyProvider::TextureInfo* optionalTextureInfo =
            plan.include_texture_info ? &kTextureInfo : nullptr;

    fTargetProxy = proxyProvider->createLazyRenderTargetProxy(
            [lazyProxyData = fLazyProxyData](GrResourceProvider*,
                                             const GrSurfaceProxy::LazySurfaceDesc&) {
                SkASSERT(lazyProxyData->fReplayDest->peekSurface());
                auto surface = sk_ref_sp<GrSurface>(lazyProxyData->fReplayDest->peekSurface());
                return GrSurfaceProxy::LazyCallbackResult(std::move(surface));
            },
            fCharacterization.backendFormat(),
            fCharacterization.dimensions(),
            fCharacterization.sampleCount(),
            surfaceFlags,
            optionalTextureInfo,
            GrMipmapStatus::kNotAllocated,
            SkBackingFit::kExact,
            skgpu::Budgeted::kYes,
            fCharacterization.isProtected(),
            fCharacterization.vulkanSecondaryCBCompatible(),
            GrSurfaceProxy::UseAllocator::kYes);

    if (!fTargetProxy) {
        return false;
    }
    fTargetProxy->priv().setIsDDLTarget();

    auto device = fContext->priv().createDevice(grColorType,
                                                fTargetProxy,
                                                fCharacterization.refColorSpace(),
                                                fCharacterization.origin(),
                                                fCharacterization.surfaceProps(),
                                                skgpu::ganesh::Device::InitContents::kUninit);
    if (!device) {
        return false;
    }

    fSurface = sk_make_sp<SkSurface_Ganesh>(std::move(device));
    return SkToBool(fSurface.get());
}

SkCanvas* GrDeferredDisplayListRecorder::getCanvas() {
    if (!fContext) {
        return nullptr;
    }

    if (!fSurface && !this->init()) {
        return nullptr;
    }

    return fSurface->getCanvas();
}

sk_sp<GrDeferredDisplayList> GrDeferredDisplayListRecorder::detach() {
    if (!fContext || !fTargetProxy) {
        return nullptr;
    }

    if (fSurface) {
        SkCanvas* canvas = fSurface->getCanvas();
        canvas->restoreToCount(0);
    }

    auto ddl = sk_sp<GrDeferredDisplayList>(new GrDeferredDisplayList(fCharacterization,
                                                                      std::move(fTargetProxy),
                                                                      std::move(fLazyProxyData)));

    fContext->priv().moveRenderTasksToDDL(ddl.get());

    fSurface = nullptr;
    return ddl;
}
