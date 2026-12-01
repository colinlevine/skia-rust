/*
 * Copyright 2024 Skia-RS Port
 *
 * Thin C++ bridge for Phase 4A Module P4.12 (`skia-rs-ganesh-tasks`), covering:
 * - GrRenderTask.cpp
 * - GrRenderTaskCluster.cpp
 * - GrBufferTransferRenderTask.cpp
 * - GrBufferUpdateRenderTask.cpp
 * - GrCopyRenderTask.cpp
 * - GrTextureResolveRenderTask.cpp
 * - GrTransferFromRenderTask.cpp
 * - GrWaitRenderTask.cpp
 * - GrWritePixelsRenderTask.cpp
 */

#include "include/core/SkData.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkMacros.h"
#include "src/core/SkTInternalLList.h"
#include "src/gpu/ganesh/GrBufferTransferRenderTask.h"
#include "src/gpu/ganesh/GrBufferUpdateRenderTask.h"
#include "src/gpu/ganesh/GrCopyRenderTask.h"
#include "src/gpu/ganesh/GrDrawingManager.h"
#include "src/gpu/ganesh/GrGpu.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrRenderTask.h"
#include "src/gpu/ganesh/GrRenderTaskCluster.h"
#include "src/gpu/ganesh/GrResourceAllocator.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrTextureProxyPriv.h"
#include "src/gpu/ganesh/GrTextureResolveManager.h"
#include "src/gpu/ganesh/GrTextureResolveRenderTask.h"
#include "src/gpu/ganesh/GrTransferFromRenderTask.h"
#include "src/gpu/ganesh/GrWaitRenderTask.h"
#include "src/gpu/ganesh/GrWritePixelsRenderTask.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);
using FfiDepCountCb = size_t (*)(void* ctx, size_t node_idx);
using FfiDepGetCb = size_t (*)(void* ctx, size_t node_idx, size_t dep_pos);
using FfiDependsOnCb = bool (*)(void* ctx, size_t depender_idx, size_t dependee_idx);

struct FfiMakeClosedPlan {
    bool mark_msaa_dirty;
    bool mark_mipmaps_dirty;
    bool close_and_attach_resolve_task;
    uint32_t new_flags;
};

struct FfiSurfaceDependencyInput {
    bool is_self_read;
    bool has_depended_on_task;
    bool already_depends_on_task;
    bool depended_on_is_resolve_task;
    bool depended_on_is_atlas;
    bool requires_manual_msaa_resolve;
    bool is_msaa_dirty;
    bool requested_mipmapped;
    bool is_texture_proxy;
    bool texture_is_mipmapped;
    bool texture_mipmaps_dirty;
    bool texture_is_deferred;
    bool has_existing_resolve_task;
};

struct FfiSurfaceDependencyPlan {
    bool is_noop;
    bool close_depended_on_task;
    uint32_t resolve_flags;
    bool allocate_resolve_task;
    bool route_to_resolve_task;
    bool add_deferred_proxy;
    bool assert_deferred_proxy_present;
    bool add_task_dependency;
};

struct FfiResolveAddProxyPlan {
    bool has_existing;
    size_t existing_index;
    uint32_t delta_flags;
    uint32_t merged_flags;
    bool capture_msaa_dirty_rect;
    bool mark_mipmaps_clean;
    bool attach_new_proxy;
};

struct FfiClusterTaskInfo {
    size_t num_targets;
    uint64_t first_target_id;
};

inline void irect_to_4(const SkIRect& r, int32_t out[4]) {
    out[0] = r.fLeft;
    out[1] = r.fTop;
    out[2] = r.fRight;
    out[3] = r.fBottom;
}

inline SkIRect irect_from_4(const int32_t r[4]) {
    return SkIRect::MakeLTRB(r[0], r[1], r[2], r[3]);
}

}  // namespace

extern "C" {

uint32_t skia_rs_ganesh_tasks_create_unique_id();
uint32_t skia_rs_ganesh_tasks_buffer_task_initial_flags();

void skia_rs_ganesh_tasks_plan_make_closed(
        uint32_t current_flags,
        bool outcome_target_dirty,
        bool target_requires_manual_msaa_resolve,
        bool target_is_mipmapped_texture,
        bool has_texture_resolve_task,
        FfiMakeClosedPlan* out_plan);

void skia_rs_ganesh_tasks_plan_surface_dependency(
        const FfiSurfaceDependencyInput* inp,
        FfiSurfaceDependencyPlan* out_plan);

bool skia_rs_ganesh_tasks_slice_contains_id(const uint64_t* ids, size_t len, uint64_t needle);

bool skia_rs_ganesh_tasks_replace_first_id(
        uint64_t* ids, size_t len, uint64_t to_replace, uint64_t replace_with);

void skia_rs_ganesh_tasks_make_native_irect(
        bool bottom_left_origin, int32_t surface_height, const int32_t* dev_rect4,
        int32_t* out_rect4);

bool skia_rs_ganesh_tasks_validate_copy_rects(
        int32_t dst_width, int32_t dst_height, const int32_t* dst_rect4,
        int32_t src_width, int32_t src_height, const int32_t* src_rect4);

void skia_rs_ganesh_tasks_compute_copy_native_rects(
        bool bottom_left_origin,
        int32_t src_height, const int32_t* src_rect4,
        int32_t dst_height, const int32_t* dst_rect4,
        int32_t* out_src4, int32_t* out_dst4);

void skia_rs_ganesh_tasks_plan_resolve_add_proxy(
        bool has_existing, size_t existing_index, uint32_t existing_flags,
        uint32_t requested_flags, FfiResolveAddProxyPlan* out_plan);

uint32_t skia_rs_ganesh_tasks_clear_msaa_resolve_flag(uint32_t flags);
uint32_t skia_rs_ganesh_tasks_clear_mipmap_resolve_flag(uint32_t flags);

void skia_rs_ganesh_tasks_format_render_task_dump(
        const char* label, const char* indent, const char* task_name, uint32_t unique_id,
        const char* const* target_dumps, size_t target_count,
        bool print_dependencies,
        const uint32_t* dep_ids, size_t dep_count,
        const uint32_t* dependent_ids, size_t dependent_count,
        bool close, FfiStrCallback cb, void* ctx);

bool skia_rs_ganesh_tasks_cluster_render_tasks(
        const FfiClusterTaskInfo* tasks, size_t count,
        FfiDependsOnCb depends_on_cb, void* ctx, size_t* out_order);

bool skia_rs_ganesh_tasks_validate_clustered_order(
        size_t count, const size_t* order,
        FfiDepCountCb dep_count_cb, FfiDepGetCb dep_get_cb, void* ctx);

}  // extern "C"

// ============================================================================
// 1. GrRenderTask
// ============================================================================

uint32_t GrRenderTask::CreateUniqueID() {
    return skia_rs_ganesh_tasks_create_unique_id();
}

GrRenderTask::GrRenderTask()
        : fUniqueID(CreateUniqueID())
        , fFlags(0) {}

void GrRenderTask::disown(GrDrawingManager* drawingMgr) {
    SkASSERT(!fDrawingMgr || drawingMgr == fDrawingMgr);
    SkASSERT(this->isClosed());
    if (this->isSetFlag(kDisowned_Flag)) {
        return;
    }
    SkDEBUGCODE(fDrawingMgr = nullptr);
    this->setFlag(kDisowned_Flag);

    for (const sk_sp<GrSurfaceProxy>& target : fTargets) {
        if (this == drawingMgr->getLastRenderTask(target.get())) {
            drawingMgr->setLastRenderTask(target.get(), nullptr);
        }
    }
}

void GrRenderTask::makeSkippable() {
    SkASSERT(this->isClosed());
    if (!this->isSkippable()) {
        this->setFlag(kSkippable_Flag);
        this->onMakeSkippable();
    }
}

#ifdef SK_DEBUG
GrRenderTask::~GrRenderTask() {
    SkASSERT(this->isSetFlag(kDisowned_Flag));
}

bool GrRenderTask::deferredProxiesAreInstantiated() const {
    for (int i = 0; i < fDeferredProxies.size(); ++i) {
        if (!fDeferredProxies[i]->isInstantiated()) {
            return false;
        }
    }
    return true;
}
#endif

void GrRenderTask::makeClosed(GrRecordingContext* rContext) {
    if (this->isClosed()) {
        return;
    }

    SkIRect targetUpdateBounds;
    ExpectedOutcome outcome = this->onMakeClosed(rContext, &targetUpdateBounds);
    bool targetDirty = (ExpectedOutcome::kTargetDirty == outcome);
    GrSurfaceProxy* proxy = targetDirty ? this->target(0) : nullptr;
    GrTextureProxy* textureProxy = proxy ? proxy->asTextureProxy() : nullptr;

    FfiMakeClosedPlan plan{};
    skia_rs_ganesh_tasks_plan_make_closed(
            fFlags,
            targetDirty,
            proxy && proxy->requiresManualMSAAResolve(),
            textureProxy && skgpu::Mipmapped::kYes == textureProxy->mipmapped(),
            fTextureResolveTask != nullptr,
            &plan);

    if (plan.mark_msaa_dirty) {
        SkASSERT(proxy->asRenderTargetProxy());
        proxy->asRenderTargetProxy()->markMSAADirty(targetUpdateBounds);
    }
    if (plan.mark_mipmaps_dirty) {
        textureProxy->markMipmapsDirty();
    }
    if (plan.close_and_attach_resolve_task) {
        this->addDependency(fTextureResolveTask);
        fTextureResolveTask->makeClosed(rContext);
        fTextureResolveTask = nullptr;
    }

    fFlags = plan.new_flags;
}

bool GrRenderTask::prepare(GrOpFlushState* flushState) {
    for (int i = 0; i < fDeferredProxies.size(); ++i) {
        fDeferredProxies[i]->texPriv().scheduleUpload(flushState);
    }
    return this->onPrepare(flushState);
}

void GrRenderTask::addDependency(GrRenderTask* dependedOn) {
    SkASSERT(!dependedOn->dependsOn(this));
    SkASSERT(!this->dependsOn(dependedOn));

    fDependencies.push_back(dependedOn);
    dependedOn->addDependent(this);

    SkDEBUGCODE(this->validate());
}

void GrRenderTask::addDependenciesFromOtherTask(GrRenderTask* otherTask) {
    SkASSERT(otherTask);
    for (GrRenderTask* task : otherTask->fDependencies) {
        SkASSERT(task != this);
        if (!this->dependsOn(task)) {
            this->addDependency(task);
        }
    }
}

void GrRenderTask::addDependency(GrDrawingManager* drawingMgr,
                                 GrSurfaceProxy* dependedOn,
                                 skgpu::Mipmapped mipmapped,
                                 GrTextureResolveManager textureResolveManager,
                                 const GrCaps& caps) {
    SkASSERT(!this->isClosed());

    GrRenderTask* dependedOnTask = drawingMgr->getLastRenderTask(dependedOn);
    bool isSelfRead = (dependedOnTask == this);
    if (isSelfRead) {
        SkASSERT(skgpu::Mipmapped::kNo == mipmapped);
        SkASSERT(!dependedOn->requiresManualMSAAResolve());
        SkASSERT(!dependedOn->asTextureProxy() ||
                 !dependedOn->asTextureProxy()->texPriv().isDeferred());
    }

    GrRenderTargetProxy* rtProxy =
            dependedOn->requiresManualMSAAResolve() ? dependedOn->asRenderTargetProxy() : nullptr;
    SkASSERT(!dependedOn->requiresManualMSAAResolve() || rtProxy);

    GrTextureProxy* textureProxy = dependedOn->asTextureProxy();
    if (!isSelfRead && skgpu::Mipmapped::kYes == mipmapped) {
        SkASSERT(textureProxy);
    }

    FfiSurfaceDependencyInput inp{};
    inp.is_self_read = isSelfRead;
    inp.has_depended_on_task = (dependedOnTask != nullptr);
    inp.already_depends_on_task = dependedOnTask && this->dependsOn(dependedOnTask);
    inp.depended_on_is_resolve_task = (dependedOnTask != nullptr &&
                                       fTextureResolveTask == dependedOnTask);
    inp.depended_on_is_atlas = dependedOnTask && dependedOnTask->isSetFlag(kAtlas_Flag);
    inp.requires_manual_msaa_resolve = dependedOn->requiresManualMSAAResolve();
    inp.is_msaa_dirty = rtProxy && rtProxy->isMSAADirty();
    inp.requested_mipmapped = (skgpu::Mipmapped::kYes == mipmapped);
    inp.is_texture_proxy = (textureProxy != nullptr);
    inp.texture_is_mipmapped =
            textureProxy && (skgpu::Mipmapped::kYes == textureProxy->mipmapped());
    inp.texture_mipmaps_dirty = textureProxy && textureProxy->mipmapsAreDirty();
    inp.texture_is_deferred = textureProxy && textureProxy->texPriv().isDeferred();
    inp.has_existing_resolve_task = (fTextureResolveTask != nullptr);

    FfiSurfaceDependencyPlan plan{};
    skia_rs_ganesh_tasks_plan_surface_dependency(&inp, &plan);

    if (plan.is_noop) {
        return;
    }

    if (plan.close_depended_on_task) {
        dependedOnTask->makeClosed(drawingMgr->getContext());
    }

    if (plan.route_to_resolve_task) {
        auto resolveFlags = static_cast<GrSurfaceProxy::ResolveFlags>(plan.resolve_flags);
        if (plan.allocate_resolve_task) {
            fTextureResolveTask = textureResolveManager.newTextureResolveRenderTask(caps);
        }
        fTextureResolveTask->addProxy(drawingMgr, sk_ref_sp(dependedOn), resolveFlags, caps);

        SkASSERT(!dependedOnTask || dependedOnTask->isClosed());
        SkASSERT(drawingMgr->getLastRenderTask(dependedOn) == fTextureResolveTask);
#ifdef SK_DEBUG
        if (dependedOnTask) {
            SkASSERT(fTextureResolveTask->dependsOn(dependedOnTask));
        }
        if (textureProxy && textureProxy->texPriv().isDeferred()) {
            SkASSERT(fTextureResolveTask->fDeferredProxies.back() == textureProxy);
        }
        if (resolveFlags & GrSurfaceProxy::ResolveFlags::kMSAA) {
            if (GrRenderTargetProxy* renderTargetProxy = dependedOn->asRenderTargetProxy()) {
                SkASSERT(!renderTargetProxy->isMSAADirty());
            }
        }
        if (textureProxy && (resolveFlags & GrSurfaceProxy::ResolveFlags::kMipMaps)) {
            SkASSERT(!textureProxy->mipmapsAreDirty());
        }
        SkASSERT(drawingMgr->getLastRenderTask(dependedOn) == fTextureResolveTask);
#endif
        return;
    }

    if (plan.assert_deferred_proxy_present) {
        SkASSERT(std::find(fDeferredProxies.begin(), fDeferredProxies.end(), textureProxy) !=
                 fDeferredProxies.end());
    } else if (plan.add_deferred_proxy) {
        fDeferredProxies.push_back(textureProxy);
    }

    if (plan.add_task_dependency) {
        this->addDependency(dependedOnTask);
    }
}

void GrRenderTask::replaceDependency(const GrRenderTask* toReplace, GrRenderTask* replaceWith) {
    std::vector<uint64_t> ids(fDependencies.size());
    for (int i = 0; i < fDependencies.size(); ++i) {
        ids[i] = reinterpret_cast<uintptr_t>(fDependencies[i]);
    }
    if (skia_rs_ganesh_tasks_replace_first_id(
                ids.data(), ids.size(),
                reinterpret_cast<uintptr_t>(toReplace),
                reinterpret_cast<uintptr_t>(replaceWith))) {
        for (int i = 0; i < fDependencies.size(); ++i) {
            fDependencies[i] = reinterpret_cast<GrRenderTask*>(static_cast<uintptr_t>(ids[i]));
        }
        replaceWith->fDependents.push_back(this);
    }
}

void GrRenderTask::replaceDependent(const GrRenderTask* toReplace, GrRenderTask* replaceWith) {
    std::vector<uint64_t> ids(fDependents.size());
    for (int i = 0; i < fDependents.size(); ++i) {
        ids[i] = reinterpret_cast<uintptr_t>(fDependents[i]);
    }
    if (skia_rs_ganesh_tasks_replace_first_id(
                ids.data(), ids.size(),
                reinterpret_cast<uintptr_t>(toReplace),
                reinterpret_cast<uintptr_t>(replaceWith))) {
        for (int i = 0; i < fDependents.size(); ++i) {
            fDependents[i] = reinterpret_cast<GrRenderTask*>(static_cast<uintptr_t>(ids[i]));
        }
        replaceWith->fDependencies.push_back(this);
    }
}

bool GrRenderTask::dependsOn(const GrRenderTask* dependedOn) const {
    if (fDependencies.empty()) {
        return false;
    }
    std::vector<uint64_t> ids(fDependencies.size());
    for (int i = 0; i < fDependencies.size(); ++i) {
        ids[i] = reinterpret_cast<uintptr_t>(fDependencies[i]);
    }
    return skia_rs_ganesh_tasks_slice_contains_id(
            ids.data(), ids.size(), reinterpret_cast<uintptr_t>(dependedOn));
}

void GrRenderTask::addDependent(GrRenderTask* dependent) {
    fDependents.push_back(dependent);
}

#ifdef SK_DEBUG
bool GrRenderTask::isDependent(const GrRenderTask* dependent) const {
    if (fDependents.empty()) {
        return false;
    }
    std::vector<uint64_t> ids(fDependents.size());
    for (int i = 0; i < fDependents.size(); ++i) {
        ids[i] = reinterpret_cast<uintptr_t>(fDependents[i]);
    }
    return skia_rs_ganesh_tasks_slice_contains_id(
            ids.data(), ids.size(), reinterpret_cast<uintptr_t>(dependent));
}

void GrRenderTask::validate() const {
    for (int i = 0; i < fDependencies.size(); ++i) {
        SkASSERT(fDependencies[i]->isDependent(this));
    }
}
#endif

bool GrRenderTask::isInstantiated() const {
    for (const sk_sp<GrSurfaceProxy>& target : fTargets) {
        GrSurfaceProxy* proxy = target.get();
        if (!proxy->isInstantiated()) {
            return false;
        }
        GrSurface* surface = proxy->peekSurface();
        if (surface->wasDestroyed()) {
            return false;
        }
    }
    return true;
}

void GrRenderTask::addTarget(GrDrawingManager* drawingMgr, sk_sp<GrSurfaceProxy> proxy) {
    SkASSERT(proxy);
    SkASSERT(!this->isClosed());
    SkASSERT(!fDrawingMgr || drawingMgr == fDrawingMgr);
    SkDEBUGCODE(fDrawingMgr = drawingMgr);
    drawingMgr->setLastRenderTask(proxy.get(), this);
    proxy->isUsedAsTaskTarget();
    fTargets.emplace_back(std::move(proxy));
}

#if defined(GPU_TEST_UTILS)
void GrRenderTask::dump(const SkString& label,
                        SkString indent,
                        bool printDependencies,
                        bool close) const {
    std::vector<SkString> targetStrs;
    std::vector<const char*> targetPtrs;
    targetStrs.reserve(fTargets.size());
    targetPtrs.reserve(fTargets.size());
    for (const sk_sp<GrSurfaceProxy>& target : fTargets) {
        SkASSERT(target);
        targetStrs.push_back(target->dump());
        targetPtrs.push_back(targetStrs.back().c_str());
    }

    std::vector<uint32_t> depIds(fDependencies.size());
    for (int i = 0; i < fDependencies.size(); ++i) {
        depIds[i] = fDependencies[i]->fUniqueID;
    }
    std::vector<uint32_t> dependentIds(fDependents.size());
    for (int i = 0; i < fDependents.size(); ++i) {
        dependentIds[i] = fDependents[i]->fUniqueID;
    }

    auto emitCb = [](void*, const char* data, size_t len) {
        SkDebugf("%.*s", static_cast<int>(len), data);
    };
    skia_rs_ganesh_tasks_format_render_task_dump(
            label.c_str(),
            indent.c_str(),
            this->name(),
            fUniqueID,
            targetPtrs.data(),
            targetPtrs.size(),
            printDependencies,
            depIds.data(),
            depIds.size(),
            dependentIds.data(),
            dependentIds.size(),
            close,
            emitCb,
            nullptr);
}
#endif

// ============================================================================
// 2. GrRenderTaskCluster
// ============================================================================

bool GrClusterRenderTasks(SkSpan<const sk_sp<GrRenderTask>> input,
                          SkTInternalLList<GrRenderTask>* llist) {
    SkASSERT(llist->isEmpty());

    const size_t n = input.size();
    if (n == 0) {
        return false;
    }

    std::vector<FfiClusterTaskInfo> infos(n);
    for (size_t i = 0; i < n; ++i) {
        GrRenderTask* task = input[i].get();
        int numTargets = task->numTargets();
        infos[i].num_targets = static_cast<size_t>(numTargets);
        infos[i].first_target_id =
                numTargets > 0 ? reinterpret_cast<uintptr_t>(task->target(0)) : 0;
    }

    struct ClusterCtx {
        SkSpan<const sk_sp<GrRenderTask>> input;
    } ctx{input};

    auto dependsOnCb = [](void* rawCtx, size_t dependerIdx, size_t dependeeIdx) -> bool {
        auto* c = static_cast<ClusterCtx*>(rawCtx);
        GrRenderTask* depender = c->input[dependerIdx].get();
        GrRenderTask* dependee = c->input[dependeeIdx].get();
        for (int i = 0; i < depender->numTargets(); ++i) {
            if (dependee->isUsed(depender->target(i))) {
                return true;
            }
        }
        return depender->dependsOn(dependee);
    };

    std::vector<size_t> order(n);
    bool didReorder = skia_rs_ganesh_tasks_cluster_render_tasks(
            infos.data(), n, dependsOnCb, &ctx, order.data());

    for (size_t idx : order) {
        llist->addToTail(input[idx].get());
    }

#ifdef SK_DEBUG
    if (didReorder) {
        auto depCountCb = [](void* rawCtx, size_t nodeIdx) -> size_t {
            auto* c = static_cast<ClusterCtx*>(rawCtx);
            return c->input[nodeIdx]->dependencies().size();
        };
        auto depGetCb = [](void* rawCtx, size_t nodeIdx, size_t depPos) -> size_t {
            auto* c = static_cast<ClusterCtx*>(rawCtx);
            GrRenderTask* dep = c->input[nodeIdx]->dependencies()[depPos];
            for (size_t k = 0; k < c->input.size(); ++k) {
                if (c->input[k].get() == dep) {
                    return k;
                }
            }
            return SIZE_MAX;
        };
        SkAssertResult(skia_rs_ganesh_tasks_validate_clustered_order(
                n, order.data(), depCountCb, depGetCb, &ctx));
    }
#endif

    return didReorder;
}

// ============================================================================
// 3. GrBufferTransferRenderTask
// ============================================================================

sk_sp<GrRenderTask> GrBufferTransferRenderTask::Make(sk_sp<GrGpuBuffer> src,
                                                     size_t srcOffset,
                                                     sk_sp<GrGpuBuffer> dst,
                                                     size_t dstOffset,
                                                     size_t size) {
    return sk_sp<GrRenderTask>(new GrBufferTransferRenderTask(std::move(src),
                                                              srcOffset,
                                                              std::move(dst),
                                                              dstOffset,
                                                              size));
}

GrBufferTransferRenderTask::GrBufferTransferRenderTask(sk_sp<GrGpuBuffer> src,
                                                       size_t srcOffset,
                                                       sk_sp<GrGpuBuffer> dst,
                                                       size_t dstOffset,
                                                       size_t size)
        : fSrc(std::move(src))
        , fDst(std::move(dst))
        , fSrcOffset(srcOffset)
        , fDstOffset(dstOffset)
        , fSize(size) {
    this->setFlag(skia_rs_ganesh_tasks_buffer_task_initial_flags());
}

GrBufferTransferRenderTask::~GrBufferTransferRenderTask() = default;

GrRenderTask::ExecutionResult GrBufferTransferRenderTask::onExecute(GrOpFlushState* flushState) {
    bool success = flushState->gpu()->transferFromBufferToBuffer(fSrc,
                                                                 fSrcOffset,
                                                                 fDst,
                                                                 fDstOffset,
                                                                 fSize);
    return ExecutionResult::Ran(success);
}

// ============================================================================
// 4. GrBufferUpdateRenderTask
// ============================================================================

sk_sp<GrRenderTask> GrBufferUpdateRenderTask::Make(sk_sp<SkData> src,
                                                   sk_sp<GrGpuBuffer> dst,
                                                   size_t dstOffset) {
    return sk_sp<GrRenderTask>(new GrBufferUpdateRenderTask(std::move(src),
                                                            std::move(dst),
                                                            dstOffset));
}

GrBufferUpdateRenderTask::GrBufferUpdateRenderTask(sk_sp<SkData> src,
                                                   sk_sp<GrGpuBuffer> dst,
                                                   size_t dstOffset)
        : fSrc(std::move(src))
        , fDst(std::move(dst))
        , fDstOffset(dstOffset) {
    this->setFlag(skia_rs_ganesh_tasks_buffer_task_initial_flags());
}

GrBufferUpdateRenderTask::~GrBufferUpdateRenderTask() = default;

GrRenderTask::ExecutionResult GrBufferUpdateRenderTask::onExecute(GrOpFlushState*) {
    bool success = fDst->updateData(fSrc->data(), fDstOffset, fSrc->size(), /*preserve=*/true);
    return ExecutionResult::Ran(success);
}

// ============================================================================
// 5. GrCopyRenderTask
// ============================================================================

sk_sp<GrRenderTask> GrCopyRenderTask::Make(GrDrawingManager* drawingMgr,
                                           sk_sp<GrSurfaceProxy> dst,
                                           SkIRect dstRect,
                                           sk_sp<GrSurfaceProxy> src,
                                           SkIRect srcRect,
                                           GrSamplerState::Filter filter,
                                           GrSurfaceOrigin origin) {
    SkASSERT(src);
    SkASSERT(dst);
#ifdef SK_DEBUG
    int32_t dr4[4], sr4[4];
    irect_to_4(dstRect, dr4);
    irect_to_4(srcRect, sr4);
    SkASSERT(skia_rs_ganesh_tasks_validate_copy_rects(
            dst->dimensions().width(), dst->dimensions().height(), dr4,
            src->dimensions().width(), src->dimensions().height(), sr4));
#endif
    return sk_sp<GrRenderTask>(new GrCopyRenderTask(drawingMgr,
                                                    std::move(dst),
                                                    dstRect,
                                                    std::move(src),
                                                    srcRect,
                                                    filter,
                                                    origin));
}

GrCopyRenderTask::GrCopyRenderTask(GrDrawingManager* drawingMgr,
                                   sk_sp<GrSurfaceProxy> dst,
                                   SkIRect dstRect,
                                   sk_sp<GrSurfaceProxy> src,
                                   SkIRect srcRect,
                                   GrSamplerState::Filter filter,
                                   GrSurfaceOrigin origin)
        : fSrc(std::move(src))
        , fSrcRect(srcRect)
        , fDstRect(dstRect)
        , fFilter(filter)
        , fOrigin(origin) {
    this->addTarget(drawingMgr, std::move(dst));
}

void GrCopyRenderTask::gatherProxyIntervals(GrResourceAllocator* alloc) const {
    if (!fSrc) {
        alloc->incOps();
        return;
    }
    alloc->addInterval(fSrc.get(), alloc->curOp(), alloc->curOp(),
                       GrResourceAllocator::ActualUse::kYes,
                       GrResourceAllocator::AllowRecycling::kYes);
    alloc->addInterval(this->target(0), alloc->curOp(), alloc->curOp(),
                       GrResourceAllocator::ActualUse::kYes,
                       GrResourceAllocator::AllowRecycling::kYes);
    alloc->incOps();
}

GrRenderTask::ExpectedOutcome GrCopyRenderTask::onMakeClosed(GrRecordingContext*,
                                                             SkIRect* targetUpdateBounds) {
    SkASSERT(fSrc);
    int32_t dst4[4], out4[4];
    irect_to_4(fDstRect, dst4);
    skia_rs_ganesh_tasks_make_native_irect(
            fOrigin == kBottomLeft_GrSurfaceOrigin,
            this->target(0)->height(),
            dst4,
            out4);
    *targetUpdateBounds = irect_from_4(out4);
    return ExpectedOutcome::kTargetDirty;
}

GrRenderTask::ExecutionResult GrCopyRenderTask::onExecute(GrOpFlushState* flushState) {
    if (!fSrc) {
        return ExecutionResult::RanAndSucceeded();
    }
    GrSurfaceProxy* dstProxy = this->target(0);
    if (!fSrc->isInstantiated() || !dstProxy->isInstantiated()) {
        return ExecutionResult::RanButFailed();
    }
    GrSurface* srcSurface = fSrc->peekSurface();
    GrSurface* dstSurface = dstProxy->peekSurface();
    int32_t srcIn4[4], dstIn4[4], srcOut4[4], dstOut4[4];
    irect_to_4(fSrcRect, srcIn4);
    irect_to_4(fDstRect, dstIn4);
    skia_rs_ganesh_tasks_compute_copy_native_rects(
            fOrigin == kBottomLeft_GrSurfaceOrigin,
            srcSurface->height(), srcIn4,
            dstSurface->height(), dstIn4,
            srcOut4, dstOut4);
    bool success = flushState->gpu()->copySurface(dstSurface, irect_from_4(dstOut4),
                                                  srcSurface, irect_from_4(srcOut4),
                                                  fFilter);
    return ExecutionResult::Ran(success);
}

// ============================================================================
// 6. GrTextureResolveRenderTask
// ============================================================================

void GrTextureResolveRenderTask::addProxy(GrDrawingManager* drawingMgr,
                                          sk_sp<GrSurfaceProxy> proxyRef,
                                          GrSurfaceProxy::ResolveFlags flags,
                                          const GrCaps& caps) {
    GrSurfaceProxy* proxy = proxyRef.get();
    auto found = std::find(fTargets.begin(), fTargets.end(), proxyRef);
    bool hasExisting = (found != fTargets.end());
    size_t existingIdx = hasExisting ? static_cast<size_t>(found - fTargets.begin()) : 0;
    uint32_t existingFlags = hasExisting ? static_cast<uint32_t>(fResolves[existingIdx].fFlags) : 0;

    FfiResolveAddProxyPlan plan{};
    skia_rs_ganesh_tasks_plan_resolve_add_proxy(
            hasExisting, existingIdx, existingFlags, static_cast<uint32_t>(flags), &plan);

    Resolve* resolve;
    if (plan.has_existing) {
        resolve = &fResolves[plan.existing_index];
        resolve->fFlags = static_cast<GrSurfaceProxy::ResolveFlags>(plan.merged_flags);
    } else {
        SkASSERT(!drawingMgr->getLastRenderTask(proxy)
                 || drawingMgr->getLastRenderTask(proxy)->isClosed());
        SkASSERT(GrSurfaceProxy::ResolveFlags::kNone != flags);
        resolve = &fResolves.emplace_back(
                static_cast<GrSurfaceProxy::ResolveFlags>(plan.merged_flags));
    }

    if (plan.capture_msaa_dirty_rect) {
        GrRenderTargetProxy* renderTargetProxy = proxy->asRenderTargetProxy();
        SkASSERT(renderTargetProxy);
        SkASSERT(renderTargetProxy->isMSAADirty());
        resolve->fMSAAResolveRect = renderTargetProxy->msaaDirtyRect();
        renderTargetProxy->markMSAAResolved();
    }

    if (plan.mark_mipmaps_clean) {
        GrTextureProxy* textureProxy = proxy->asTextureProxy();
        SkASSERT(skgpu::Mipmapped::kYes == textureProxy->mipmapped());
        SkASSERT(textureProxy->mipmapsAreDirty());
        textureProxy->markMipmapsClean();
    }

    if (plan.attach_new_proxy) {
        this->addDependency(
                drawingMgr, proxy, skgpu::Mipmapped::kNo, GrTextureResolveManager(nullptr), caps);
        this->addTarget(drawingMgr, GrSurfaceProxyView(std::move(proxyRef)));
    }
}

void GrTextureResolveRenderTask::gatherProxyIntervals(GrResourceAllocator* alloc) const {
    auto fakeOp = alloc->curOp();
    SkASSERT(fResolves.size() == this->numTargets());
    for (const sk_sp<GrSurfaceProxy>& target : fTargets) {
        alloc->addInterval(target.get(), fakeOp, fakeOp, GrResourceAllocator::ActualUse::kYes,
                           GrResourceAllocator::AllowRecycling::kYes);
    }
    alloc->incOps();
}

GrRenderTask::ExecutionResult GrTextureResolveRenderTask::onExecute(GrOpFlushState* flushState) {
    SkASSERT(fResolves.size() == this->numTargets());
    for (int i = 0; i < fResolves.size(); ++i) {
        Resolve& resolve = fResolves[i];
        if (GrSurfaceProxy::ResolveFlags::kMSAA & resolve.fFlags) {
            GrSurfaceProxy* proxy = this->target(i);
            if (GrRenderTarget* renderTarget = proxy->peekRenderTarget()) {
                flushState->gpu()->resolveRenderTarget(renderTarget, resolve.fMSAAResolveRect);
                resolve.fFlags = static_cast<GrSurfaceProxy::ResolveFlags>(
                        skia_rs_ganesh_tasks_clear_msaa_resolve_flag(
                                static_cast<uint32_t>(resolve.fFlags)));
            }
        }
    }
    for (int i = 0; i < fResolves.size(); ++i) {
        Resolve& resolve = fResolves[i];
        if (GrSurfaceProxy::ResolveFlags::kMipMaps & resolve.fFlags) {
            GrTexture* texture = this->target(i)->peekTexture();
            if (texture && (!texture->mipmapsAreDirty() ||
                            flushState->gpu()->regenerateMipMapLevels(texture))) {
                resolve.fFlags = static_cast<GrSurfaceProxy::ResolveFlags>(
                        skia_rs_ganesh_tasks_clear_mipmap_resolve_flag(
                                static_cast<uint32_t>(resolve.fFlags)));
            }
        }
    }

    return ExecutionResult::RanAndSucceeded();
}

void GrTextureResolveRenderTask::endFlush(GrDrawingManager* drawingMgr) {
    SkASSERT(fResolves.size() == this->numTargets());
    for (int i = 0; i < fResolves.size(); ++i) {
        const Resolve& resolve = fResolves[i];
        GrSurfaceProxy* proxy = this->target(i);
        if (GrSurfaceProxy::ResolveFlags::kMSAA & resolve.fFlags) {
            if (GrRenderTargetProxy* rtProxy = proxy->asRenderTargetProxy()) {
                rtProxy->markMSAADirty(resolve.fMSAAResolveRect);
            }
        }
        if (GrSurfaceProxy::ResolveFlags::kMipMaps & resolve.fFlags) {
            if (GrTextureProxy* texProxy = proxy->asTextureProxy()) {
                texProxy->markMipmapsDirty();
            }
        }
    }
    this->GrRenderTask::endFlush(drawingMgr);
}

#ifdef SK_DEBUG
void GrTextureResolveRenderTask::visitProxies_debugOnly(const GrVisitProxyFunc&) const {}
#endif

#if defined(GPU_TEST_UTILS)
GrSurfaceProxy::ResolveFlags
GrTextureResolveRenderTask::flagsForProxy(sk_sp<GrSurfaceProxy> proxy) const {
    if (auto found = std::find(fTargets.begin(), fTargets.end(), proxy);
        found != fTargets.end()) {
        return fResolves[found - fTargets.begin()].fFlags;
    }
    return GrSurfaceProxy::ResolveFlags::kNone;
}
#endif

// ============================================================================
// 7. GrTransferFromRenderTask
// ============================================================================

void GrTransferFromRenderTask::gatherProxyIntervals(GrResourceAllocator* alloc) const {
    alloc->addInterval(fSrcProxy.get(), alloc->curOp(), alloc->curOp(),
                       GrResourceAllocator::ActualUse::kYes,
                       GrResourceAllocator::AllowRecycling::kYes);
    alloc->incOps();
}

GrRenderTask::ExecutionResult GrTransferFromRenderTask::onExecute(GrOpFlushState* flushState) {
    SkASSERT(!fWasExecuted);
    SkDEBUGCODE(fWasExecuted = true;)

    if (!fSrcProxy->isInstantiated()) {
        return ExecutionResult::RanButFailed();
    }
    fExecutionSuccess = flushState->gpu()->transferPixelsFrom(fSrcProxy->peekSurface(),
                                                              fSrcRect,
                                                              fSurfaceColorType,
                                                              fDstColorType,
                                                              fDstBuffer,
                                                              fDstOffset);
    return ExecutionResult::Ran(fExecutionSuccess);
}

// ============================================================================
// 8. GrWaitRenderTask
// ============================================================================

void GrWaitRenderTask::gatherProxyIntervals(GrResourceAllocator* alloc) const {
    SkASSERT(0 == this->numTargets());
    auto fakeOp = alloc->curOp();
    alloc->addInterval(fWaitedOn.proxy(), fakeOp, fakeOp,
                       GrResourceAllocator::ActualUse::kYes,
                       GrResourceAllocator::AllowRecycling::kYes);
    alloc->incOps();
}

GrRenderTask::ExecutionResult GrWaitRenderTask::onExecute(GrOpFlushState* flushState) {
    for (int i = 0; i < fNumSemaphores; ++i) {
        if (fSemaphores[i]) {
            flushState->gpu()->waitSemaphore(fSemaphores[i].get());
        }
    }
    return ExecutionResult::RanAndSucceeded();
}

// ============================================================================
// 9. GrWritePixelsTask (GrWritePixelsRenderTask.cpp)
// ============================================================================

sk_sp<GrRenderTask> GrWritePixelsTask::Make(GrDrawingManager* dm,
                                            sk_sp<GrSurfaceProxy> dst,
                                            SkIRect rect,
                                            GrColorType srcColorType,
                                            GrColorType dstColorType,
                                            const GrMipLevel texels[],
                                            int levelCount) {
    return sk_sp<GrRenderTask>(new GrWritePixelsTask(dm,
                                                     std::move(dst),
                                                     rect,
                                                     srcColorType,
                                                     dstColorType,
                                                     texels,
                                                     levelCount));
}

GrWritePixelsTask::GrWritePixelsTask(GrDrawingManager* dm,
                                     sk_sp<GrSurfaceProxy> dst,
                                     SkIRect rect,
                                     GrColorType srcColorType,
                                     GrColorType dstColorType,
                                     const GrMipLevel texels[],
                                     int levelCount)
        : fRect(rect)
        , fSrcColorType(srcColorType)
        , fDstColorType(dstColorType) {
    this->addTarget(dm, std::move(dst));
    fLevels.reset(levelCount);
    std::copy_n(texels, levelCount, fLevels.get());
}

void GrWritePixelsTask::gatherProxyIntervals(GrResourceAllocator* alloc) const {
    alloc->addInterval(this->target(0), alloc->curOp(), alloc->curOp(),
                       GrResourceAllocator::ActualUse::kYes,
                       GrResourceAllocator::AllowRecycling::kYes);
    alloc->incOps();
}

GrRenderTask::ExpectedOutcome GrWritePixelsTask::onMakeClosed(GrRecordingContext*,
                                                              SkIRect* targetUpdateBounds) {
    *targetUpdateBounds = fRect;
    return ExpectedOutcome::kTargetDirty;
}

GrRenderTask::ExecutionResult GrWritePixelsTask::onExecute(GrOpFlushState* flushState) {
    GrSurfaceProxy* dstProxy = this->target(0);
    if (!dstProxy->isInstantiated()) {
        return ExecutionResult::RanButFailed();
    }
    GrSurface* dstSurface = dstProxy->peekSurface();
    bool success = flushState->gpu()->writePixels(dstSurface,
                                                  fRect,
                                                  fDstColorType,
                                                  fSrcColorType,
                                                  fLevels.get(),
                                                  fLevels.count());
    return ExecutionResult::Ran(success);
}
