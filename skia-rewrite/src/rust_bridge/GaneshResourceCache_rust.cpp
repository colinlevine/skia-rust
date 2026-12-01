/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.6 C++/Rust FFI bridge (Cache, Allocator, Thread-Safe Cache):
// Replaces 4 C++ files under `src/gpu/ganesh/`:
//   GrResourceAllocator.cpp
//   GrResourceCache.cpp
//   GrThreadSafeCache.cpp
//   GrThreadSafePipelineBuilder.cpp

#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkNoncopyable.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkMathPriv.h"
#include "src/core/SkMessageBus.h"
#include "src/core/SkRandom.h"
#include "src/core/SkTSort.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/GlobalResourceStats.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrGpuResourceCacheAccess.h"
#include "src/gpu/ganesh/GrGpuResourcePriv.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrResourceAllocator.h"
#include "src/gpu/ganesh/GrResourceCache.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyPriv.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrThreadSafeCache.h"
#include "src/gpu/ganesh/GrThreadSafePipelineBuilder.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <limits>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

using namespace skia_private;

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(GrBudgetedType::kBudgeted) == 0);
static_assert(static_cast<uint8_t>(GrBudgetedType::kUnbudgetedUncacheable) == 1);
static_assert(static_cast<uint8_t>(GrBudgetedType::kUnbudgetedCacheable) == 2);

namespace {

struct RsKeyView {
    const uint32_t* words = nullptr;
    size_t count = 0;
};

static RsKeyView read_key_view(const skgpu::ResourceKey& key) {
    if (!key.isValid()) {
        return {};
    }
    struct Accessor : public skgpu::ResourceKey {
        static const uint32_t* raw_words(const skgpu::ResourceKey& k) {
            return static_cast<const Accessor&>(k).data() - 2;
        }
    };
    return {Accessor::raw_words(key), key.size() / sizeof(uint32_t)};
}

struct RsPlanProxyQuery {
    bool is_instantiated;
    bool is_lazy;
    bool is_fully_lazy;
    bool is_promise_proxy;
    bool is_render_target_proxy;
    const uint32_t* unique_key_words;
    size_t unique_key_count;
    const uint32_t* scratch_key_words;
    size_t scratch_key_count;
};

struct RsBudgetProxyQuery {
    bool is_budgeted;
    bool is_instantiated;
    bool is_lazy;
    size_t gpu_memory_size;
};

struct RsAssignStep {
    uint8_t kind;
    size_t proxy_handle;
    size_t originating_proxy_handle;
    size_t existing_surface_handle;
};

struct RsTimestampReassign {
    size_t handle;
    uint32_t new_timestamp;
    size_t new_index;
    bool is_purgeable;
};

struct RsResourceCacheCounters {
    size_t bytes;
    int32_t budgeted_count;
    size_t budgeted_bytes;
    size_t purgeable_bytes;
    size_t max_bytes;
    uint32_t timestamp;
    int32_t high_water_count;
    size_t high_water_bytes;
    int32_t budgeted_high_water_count;
    size_t budgeted_high_water_bytes;
};

struct RsResourceCacheStats {
    int32_t total;
    int32_t num_purgeable;
    int32_t num_non_purgeable;
    int32_t scratch;
    int32_t wrapped;
    size_t unbudgeted_size;
    size_t bytes;
    int32_t budgeted_count;
    size_t budgeted_bytes;
    size_t purgeable_bytes;
    size_t max_bytes;
    int32_t high_water_count;
    size_t high_water_bytes;
    int32_t budgeted_high_water_count;
    size_t budgeted_high_water_bytes;
};

struct RsPipelineBuilderStats {
    int32_t shader_compilations;
    int32_t num_inline_compilation_failures;
    int32_t inline_program_cache_stats[3];
    int32_t num_pre_compilation_failures;
    int32_t pre_program_cache_stats[3];
    int32_t num_compilation_failures;
    int32_t num_partial_compilation_successes;
    int32_t num_compilation_successes;
};

using RsQueryProxyFn = void (*)(void*, size_t, RsPlanProxyQuery*);
using RsDoLazyFn = bool (*)(void*, size_t);
using RsQueryRecycleFn = void (*)(void*, size_t, uint32_t, bool*, bool*);
using RsFindExistingFn = size_t (*)(void*, bool, size_t);
using RsQueryBudgetFn = void (*)(void*, size_t, RsBudgetProxyQuery*);
using RsQueryAssignStateFn = void (*)(void*, size_t, bool*, bool*);
using RsUnrefSurfaceFn = void (*)(void*, size_t);
using RsApplyTimestampsFn = void (*)(void*, const RsTimestampReassign*, size_t);
using RsHandleListCb = void (*)(void*, const size_t*, size_t);
using RsBoolCb = bool (*)(void*);
using RsEntryPredCb = bool (*)(void*, size_t);

extern "C" {

// GrResourceAllocator
uint8_t skia_rs_ganesh_res_alloc_add_interval(size_t owner_key,
                                              uint32_t proxy_id,
                                              size_t proxy_handle,
                                              bool can_skip,
                                              bool read_only,
                                              uint32_t start,
                                              uint32_t end,
                                              bool actual_use,
                                              bool allow_recycling);
void skia_rs_ganesh_res_alloc_record_failure(size_t owner_key, bool is_promise_proxy);
bool skia_rs_ganesh_res_alloc_plan_assignment(size_t owner_key,
                                              bool reuse_scratch_textures,
                                              void* ctx,
                                              RsQueryProxyFn query_proxy,
                                              RsDoLazyFn do_lazy,
                                              RsQueryRecycleFn query_recycle,
                                              RsFindExistingFn find_existing);
size_t skia_rs_ganesh_res_alloc_compute_headroom(size_t owner_key,
                                                 void* ctx,
                                                 RsQueryBudgetFn query_budget);
bool skia_rs_ganesh_res_alloc_pop_assign_step(size_t owner_key,
                                              void* ctx,
                                              RsQueryAssignStateFn query_state,
                                              RsAssignStep* out_step);
void skia_rs_ganesh_res_alloc_reset(size_t owner_key, void* ctx, RsUnrefSurfaceFn unref_surface);
void skia_rs_ganesh_res_alloc_destroy(size_t owner_key, void* ctx, RsUnrefSurfaceFn unref_surface);

// GrResourceCache
void skia_rs_ganesh_cache_create(size_t owner_key);
void skia_rs_ganesh_cache_destroy(size_t owner_key);
void skia_rs_ganesh_cache_set_limit(size_t owner_key,
                                    size_t bytes,
                                    RsResourceCacheCounters* out_counters);
void skia_rs_ganesh_cache_change_timestamp(size_t owner_key, uint32_t new_ts);
uint32_t skia_rs_ganesh_cache_insert_resource(size_t owner_key,
                                              size_t handle,
                                              size_t gpu_memory_size,
                                              uint8_t budgeted_type,
                                              bool refs_wrapped_objects,
                                              const uint32_t* scratch_words,
                                              size_t scratch_count,
                                              void* ctx,
                                              RsApplyTimestampsFn apply_ts_cb,
                                              RsResourceCacheCounters* out_counters);
void skia_rs_ganesh_cache_remove_resource(size_t owner_key,
                                          size_t handle,
                                          RsResourceCacheCounters* out_counters);
uint32_t skia_rs_ganesh_cache_make_mru(size_t owner_key,
                                       size_t handle,
                                       void* ctx,
                                       RsApplyTimestampsFn apply_ts_cb,
                                       RsResourceCacheCounters* out_counters);
uint32_t skia_rs_ganesh_cache_next_timestamp(size_t owner_key,
                                             void* ctx,
                                             RsApplyTimestampsFn apply_ts_cb,
                                             uint32_t* out_new_cache_ts);
uint8_t skia_rs_ganesh_cache_mark_purgeable(size_t owner_key,
                                            size_t handle,
                                            int64_t now_ns,
                                            void* ctx,
                                            RsApplyTimestampsFn apply_ts_cb,
                                            uint32_t* out_ts,
                                            RsResourceCacheCounters* out_counters);
void skia_rs_ganesh_cache_set_unique_key(size_t owner_key,
                                         size_t handle,
                                         const uint32_t* words,
                                         size_t count);
void skia_rs_ganesh_cache_remove_unique_key(size_t owner_key, size_t handle);
void skia_rs_ganesh_cache_remove_scratch_key(size_t owner_key, size_t handle);
void skia_rs_ganesh_cache_did_change_budget_status(size_t owner_key,
                                                   size_t handle,
                                                   uint8_t new_budgeted_type,
                                                   RsResourceCacheCounters* out_counters);
bool skia_rs_ganesh_cache_plan_headroom(size_t owner_key,
                                        size_t desired_headroom_bytes,
                                        void* ctx,
                                        RsHandleListCb cb);
void skia_rs_ganesh_cache_plan_purge_scratch_unlocked(size_t owner_key,
                                                      bool has_purge_time,
                                                      int64_t purge_time_ns,
                                                      void* ctx,
                                                      RsHandleListCb cb);
void skia_rs_ganesh_cache_plan_purge_scratch_bytes(size_t owner_key,
                                                   size_t bytes_to_purge,
                                                   void* ctx,
                                                   RsHandleListCb cb);
size_t skia_rs_ganesh_cache_compute_tmp_budget(size_t current_bytes, size_t bytes_to_purge);
size_t skia_rs_ganesh_cache_format_stats(const RsResourceCacheStats* stats,
                                         uint8_t* out_buf,
                                         size_t out_cap);

// GrThreadSafeCache & GrThreadSafePipelineBuilder
void skia_rs_ganesh_ts_cache_create(size_t owner_key);
void skia_rs_ganesh_ts_cache_destroy(size_t owner_key);
int32_t skia_rs_ganesh_ts_cache_num_entries(size_t owner_key);
size_t skia_rs_ganesh_ts_cache_approx_bytes(size_t owner_key);
bool skia_rs_ganesh_ts_cache_has(size_t owner_key, const uint32_t* words, size_t count);
size_t skia_rs_ganesh_ts_cache_find_and_touch(size_t owner_key,
                                              const uint32_t* words,
                                              size_t count,
                                              int64_t now_ns,
                                              uint8_t* out_kind);
size_t skia_rs_ganesh_ts_cache_peek(size_t owner_key,
                                    const uint32_t* words,
                                    size_t count,
                                    uint8_t* out_kind);
bool skia_rs_ganesh_ts_cache_insert_mru(size_t owner_key,
                                        const uint32_t* words,
                                        size_t count,
                                        size_t entry_handle,
                                        uint8_t kind,
                                        int64_t now_ns);
size_t skia_rs_ganesh_ts_cache_remove(size_t owner_key, const uint32_t* words, size_t count);
void skia_rs_ganesh_ts_cache_drop_all(size_t owner_key, void* ctx, RsHandleListCb cb);
void skia_rs_ganesh_ts_cache_drop_unique_lru(size_t owner_key,
                                             void* ctx,
                                             RsBoolCb should_continue,
                                             RsEntryPredCb is_uniquely_held,
                                             RsEntryPredCb on_dropped);
void skia_rs_ganesh_ts_cache_drop_unique_older_than(size_t owner_key,
                                                    int64_t purge_time_ns,
                                                    void* ctx,
                                                    RsEntryPredCb is_uniquely_held,
                                                    RsEntryPredCb on_dropped);
size_t skia_rs_ganesh_pipeline_stats_dump(const RsPipelineBuilderStats* stats,
                                          uint8_t* out_buf,
                                          size_t out_cap);

}  // extern "C"

static int64_t steady_now_ns() {
    return std::chrono::duration_cast<std::chrono::nanoseconds>(
                   skgpu::StdSteadyClock::now().time_since_epoch())
            .count();
}

static int64_t time_point_to_ns(skgpu::StdSteadyClock::time_point tp) {
    return std::chrono::duration_cast<std::chrono::nanoseconds>(tp.time_since_epoch()).count();
}

static void unref_surface_cb(void*, size_t handle) {
    if (handle != 0) {
        reinterpret_cast<GrSurface*>(handle)->unref();
    }
}

}  // namespace

// ============================================================================
// 1. GrResourceAllocator (`src/gpu/ganesh/GrResourceAllocator.cpp`)
// ============================================================================

#ifdef SK_DEBUG
uint32_t GrResourceAllocator::Interval::CreateUniqueID() {
    static std::atomic<uint32_t> nextID{1};
    uint32_t id;
    do {
        id = nextID.fetch_add(1, std::memory_order_relaxed);
    } while (id == SK_InvalidUniqueID);
    return id;
}

uint32_t GrResourceAllocator::Register::CreateUniqueID() {
    static std::atomic<uint32_t> nextID{1};
    uint32_t id;
    do {
        id = nextID.fetch_add(1, std::memory_order_relaxed);
    } while (id == SK_InvalidUniqueID);
    return id;
}
#endif

GrResourceAllocator::~GrResourceAllocator() {
    this->reset();
    skia_rs_ganesh_res_alloc_destroy(
            reinterpret_cast<size_t>(this), nullptr, unref_surface_cb);
}

void GrResourceAllocator::recordFailedInstantiation(const GrSurfaceProxy* proxy) {
    fFailedInstantiation = true;
    if (!proxy->isPromiseProxy()) {
        fFailedNonPromiseInstantiation = true;
    }
    skia_rs_ganesh_res_alloc_record_failure(
            reinterpret_cast<size_t>(this), proxy->isPromiseProxy());
}

void GrResourceAllocator::addInterval(GrSurfaceProxy* proxy,
                                      unsigned int start,
                                      unsigned int end,
                                      ActualUse actualUse,
                                      AllowRecycling allowRecycling
                                      SkDEBUGCODE(, bool isDirectDstRead)) {
    SkASSERT(start <= end);
    SkASSERT(!fAssigned);

    uint8_t outcome = skia_rs_ganesh_res_alloc_add_interval(
            reinterpret_cast<size_t>(this),
            proxy->uniqueID().asUInt(),
            reinterpret_cast<size_t>(proxy),
            proxy->canSkipResourceAllocator(),
            proxy->readOnly(),
            static_cast<uint32_t>(start),
            static_cast<uint32_t>(end),
            actualUse == ActualUse::kYes,
            allowRecycling == AllowRecycling::kYes);

    if (outcome == 1) {  // ReadOnly
        auto resourceProvider = fDContext->priv().resourceProvider();
        if (proxy->isLazy() && !proxy->priv().doLazyInstantiation(resourceProvider)) {
            this->recordFailedInstantiation(proxy);
        } else {
            SkASSERT(proxy->isInstantiated());
        }
    }
}

bool GrResourceAllocator::planAssignment() {
    SkASSERT(!fPlanned && !fAssigned);
    SkDEBUGCODE(fPlanned = true;)

    struct PlanCtx {
        GrResourceAllocator* self;
        GrResourceProvider* rp;
        const GrCaps* caps;
        skgpu::ScratchKey scratchKeyStorage;
    };
    PlanCtx ctx{this, fDContext->priv().resourceProvider(), fDContext->priv().caps(), {}};

    auto query_proxy = [](void* raw, size_t handle, RsPlanProxyQuery* out) {
        auto* c = static_cast<PlanCtx*>(raw);
        auto* proxy = reinterpret_cast<GrSurfaceProxy*>(handle);
        out->is_instantiated = proxy->isInstantiated();
        out->is_lazy = proxy->isLazy();
        out->is_fully_lazy = proxy->isFullyLazy();
        out->is_promise_proxy = proxy->isPromiseProxy();
        out->is_render_target_proxy = proxy->asRenderTargetProxy() != nullptr;
        out->unique_key_words = nullptr;
        out->unique_key_count = 0;
        out->scratch_key_words = nullptr;
        out->scratch_key_count = 0;
        if (!out->is_instantiated && !out->is_lazy) {
            const auto& uk = proxy->getUniqueKey();
            if (uk.isValid()) {
                auto kv = read_key_view(uk);
                out->unique_key_words = kv.words;
                out->unique_key_count = kv.count;
            } else {
                c->scratchKeyStorage.reset();
                proxy->priv().computeScratchKey(*c->caps, &c->scratchKeyStorage);
                auto kv = read_key_view(c->scratchKeyStorage);
                out->scratch_key_words = kv.words;
                out->scratch_key_count = kv.count;
            }
        }
    };

    auto do_lazy = [](void* raw, size_t handle) -> bool {
        auto* c = static_cast<PlanCtx*>(raw);
        auto* proxy = reinterpret_cast<GrSurfaceProxy*>(handle);
        bool ok = proxy->priv().doLazyInstantiation(c->rp);
        if (!ok) {
            c->self->recordFailedInstantiation(proxy);
        }
        return ok;
    };

    auto query_recycle = [](void*,
                            size_t handle,
                            uint32_t known_uses,
                            bool* out_is_rt,
                            bool* out_ref_gt) {
        auto* proxy = reinterpret_cast<GrSurfaceProxy*>(handle);
        *out_is_rt = proxy->asRenderTargetProxy() != nullptr;
        *out_ref_gt = proxy->refCntGreaterThan(static_cast<int>(known_uses));
    };

    auto find_existing = [](void* raw, bool by_scratch, size_t handle) -> size_t {
        auto* c = static_cast<PlanCtx*>(raw);
        auto* proxy = reinterpret_cast<GrSurfaceProxy*>(handle);
        sk_sp<GrSurface> surf;
        if (by_scratch) {
            skgpu::ScratchKey sk;
            proxy->priv().computeScratchKey(*c->caps, &sk);
            if (sk.isValid()) {
                surf = c->rp->findAndRefScratchTexture(sk, "ResourceAllocatorRegister");
            }
        } else {
            surf = c->rp->findByUniqueKey<GrSurface>(proxy->getUniqueKey());
        }
        return reinterpret_cast<size_t>(surf.release());
    };

    bool ok = skia_rs_ganesh_res_alloc_plan_assignment(
            reinterpret_cast<size_t>(this),
            ctx.caps->reuseScratchTextures(),
            &ctx,
            query_proxy,
            do_lazy,
            query_recycle,
            find_existing);
    if (!ok) {
        fFailedInstantiation = true;
    }
    return !fFailedInstantiation;
}

bool GrResourceAllocator::makeBudgetHeadroom() {
    SkASSERT(fPlanned);
    SkASSERT(!fFailedInstantiation);

    auto query_budget = [](void*, size_t handle, RsBudgetProxyQuery* out) {
        auto* proxy = reinterpret_cast<GrSurfaceProxy*>(handle);
        out->is_budgeted = (skgpu::Budgeted::kYes == proxy->isBudgeted());
        out->is_instantiated = proxy->isInstantiated();
        out->is_lazy = proxy->isLazy();
        out->gpu_memory_size = (!out->is_budgeted || out->is_instantiated) ? 0 : proxy->gpuMemorySize();
    };

    size_t additionalBytesNeeded = skia_rs_ganesh_res_alloc_compute_headroom(
            reinterpret_cast<size_t>(this), nullptr, query_budget);
    return fDContext->priv().getResourceCache()->purgeToMakeHeadroom(additionalBytesNeeded);
}

void GrResourceAllocator::reset() {
    SkDEBUGCODE(fPlanned = false;)
    SkDEBUGCODE(fAssigned = false;)
    skia_rs_ganesh_res_alloc_reset(reinterpret_cast<size_t>(this), nullptr, unref_surface_cb);
}

bool GrResourceAllocator::assign() {
    if (fFailedInstantiation) {
        return false;
    }
    SkASSERT(fPlanned && !fAssigned);
    SkDEBUGCODE(fAssigned = true;)
    auto resourceProvider = fDContext->priv().resourceProvider();

    auto query_state = [](void*, size_t handle, bool* out_inst, bool* out_lazy) {
        auto* proxy = reinterpret_cast<GrSurfaceProxy*>(handle);
        *out_inst = proxy->isInstantiated();
        *out_lazy = proxy->isLazy();
    };

    RsAssignStep step{};
    while (skia_rs_ganesh_res_alloc_pop_assign_step(
            reinterpret_cast<size_t>(this), nullptr, query_state, &step)) {
        if (fFailedInstantiation) {
            break;
        }
        if (step.kind == 1) {
            continue;
        }
        auto* proxy = reinterpret_cast<GrSurfaceProxy*>(step.proxy_handle);
        if (step.kind == 2) {
            if (!proxy->priv().doLazyInstantiation(resourceProvider)) {
                this->recordFailedInstantiation(proxy);
            }
            continue;
        }
        if (step.kind == 3) {
            auto* originatingProxy =
                    reinterpret_cast<GrSurfaceProxy*>(step.originating_proxy_handle);
            auto* existingSurface =
                    reinterpret_cast<GrSurface*>(step.existing_surface_handle);

            sk_sp<GrSurface> newSurface;
            if (!existingSurface) {
                if (proxy == originatingProxy) {
                    newSurface = proxy->priv().createSurface(resourceProvider);
                } else {
                    newSurface = sk_ref_sp(originatingProxy->peekSurface());
                }
            }
            if (!existingSurface && !newSurface) {
                this->recordFailedInstantiation(proxy);
                continue;
            }
            GrSurface* surface = newSurface ? newSurface.get() : existingSurface;
            if (skgpu::Budgeted::kYes == proxy->isBudgeted() &&
                GrBudgetedType::kBudgeted != surface->resourcePriv().budgetedType()) {
                surface->resourcePriv().makeBudgeted();
            }
            if (const auto& uniqueKey = proxy->getUniqueKey(); uniqueKey.isValid()) {
                if (!surface->getUniqueKey().isValid()) {
                    resourceProvider->assignUniqueKeyToResource(uniqueKey, surface);
                }
                SkASSERT(surface->getUniqueKey() == uniqueKey);
            }
            proxy->priv().assign(existingSurface ? sk_ref_sp(existingSurface)
                                                 : std::move(newSurface));
        }
    }
    return !fFailedInstantiation;
}

// ============================================================================
// 2. GrResourceCache (`src/gpu/ganesh/GrResourceCache.cpp`)
// ============================================================================

DECLARE_SKMESSAGEBUS_MESSAGE(skgpu::UniqueKeyInvalidatedMessage, uint32_t, true)

DECLARE_SKMESSAGEBUS_MESSAGE(GrResourceCache::UnrefResourceMessage,
                             GrDirectContext::DirectContextID,
                             /*AllowCopyableMessage=*/false)

#define ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)

static skgpu::Protected resource_is_protected(const GrGpuResource* resource) {
    if (const GrSurface* surface = resource->asSurface()) {
        return surface->isProtected() ? skgpu::Protected::kYes : skgpu::Protected::kNo;
    } else {
        return skgpu::Protected::kNo;
    }
}

static skgpu::Budgeted resource_budgeted(const GrGpuResource* resource) {
    return resource->resourcePriv().budgetedType() == GrBudgetedType::kBudgeted
                   ? skgpu::Budgeted::kYes
                   : skgpu::Budgeted::kNo;
}

class GrResourceCache::AutoValidate : ::SkNoncopyable {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    AutoValidate(GrResourceCache* cache) : fCache(cache) { cache->validate(); }
    ~AutoValidate() { fCache->validate(); }

private:
    GrResourceCache* fCache;
};

namespace {

static void sync_cache_counters(const RsResourceCacheCounters& c,
                                size_t& fBytes,
                                int& fBudgetedCount,
                                size_t& fBudgetedBytes,
                                size_t& fPurgeableBytes,
                                size_t& fMaxBytes,
                                uint32_t& fTimestamp
#if GR_CACHE_STATS
                                ,
                                int& fHighWaterCount,
                                size_t& fHighWaterBytes,
                                int& fBudgetedHighWaterCount,
                                size_t& fBudgetedHighWaterBytes
#endif
) {
    fBytes = c.bytes;
    fBudgetedCount = c.budgeted_count;
    fBudgetedBytes = c.budgeted_bytes;
    fPurgeableBytes = c.purgeable_bytes;
    fMaxBytes = c.max_bytes;
    fTimestamp = c.timestamp;
#if GR_CACHE_STATS
    fHighWaterCount = c.high_water_count;
    fHighWaterBytes = c.high_water_bytes;
    fBudgetedHighWaterCount = c.budgeted_high_water_count;
    fBudgetedHighWaterBytes = c.budgeted_high_water_bytes;
#endif
}

struct HandleCollector {
    std::vector<GrGpuResource*> list;
};

static void collect_handles_cb(void* ctx, const size_t* handles, size_t count) {
    auto* hc = static_cast<HandleCollector*>(ctx);
    hc->list.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        hc->list.push_back(reinterpret_cast<GrGpuResource*>(handles[i]));
    }
}

}  // namespace

#if GR_CACHE_STATS
#define SYNC_COUNTERS(c) \
    sync_cache_counters((c), fBytes, fBudgetedCount, fBudgetedBytes, fPurgeableBytes, fMaxBytes, \
                        fTimestamp, fHighWaterCount, fHighWaterBytes, fBudgetedHighWaterCount, \
                        fBudgetedHighWaterBytes)
#else
#define SYNC_COUNTERS(c) \
    sync_cache_counters((c), fBytes, fBudgetedCount, fBudgetedBytes, fPurgeableBytes, fMaxBytes, \
                        fTimestamp)
#endif

GrResourceCache::GrResourceCache(skgpu::SingleOwner* singleOwner,
                                 GrDirectContext::DirectContextID owningContextID,
                                 uint32_t familyID)
        : fInvalidUniqueKeyInbox(familyID)
        , fUnrefResourceInbox(owningContextID)
        , fOwningContextID(owningContextID)
        , fContextUniqueID(familyID)
        , fSingleOwner(singleOwner) {
    SkASSERT(owningContextID.isValid());
    SkASSERT(familyID != SK_InvalidUniqueID);
    skia_rs_ganesh_cache_create(reinterpret_cast<size_t>(this));
}

GrResourceCache::~GrResourceCache() {
    this->releaseAll();
    skia_rs_ganesh_cache_destroy(reinterpret_cast<size_t>(this));
}

void GrResourceCache::setLimit(size_t bytes) {
    RsResourceCacheCounters c{};
    skia_rs_ganesh_cache_set_limit(reinterpret_cast<size_t>(this), bytes, &c);
    SYNC_COUNTERS(c);
    this->purgeAsNeeded();
}

void GrResourceCache::insertResource(GrGpuResource* resource) {
    ASSERT_SINGLE_OWNER
    SkASSERT(resource);
    SkASSERT(!this->isInCache(resource));
    SkASSERT(!resource->wasDestroyed());
    SkASSERT(!resource->resourcePriv().isPurgeable());

    size_t size = resource->gpuMemorySize();
    auto skv = read_key_view(resource->resourcePriv().getScratchKey());

    auto apply_ts = [](void* raw, const RsTimestampReassign* items, size_t count) {
        auto* self = static_cast<GrResourceCache*>(raw);
        // Drain purgeable queue, update timestamps & nonpurgeable order, then reinsert
        SkTDArray<GrGpuResource*> rebuiltP;
        rebuiltP.reserve(self->fPurgeableQueue.count());
        while (self->fPurgeableQueue.count()) {
            self->fPurgeableQueue.pop();
        }
        std::vector<GrGpuResource*> rebuiltNP(self->fNonpurgeableResources.size(), nullptr);
        for (size_t i = 0; i < count; ++i) {
            auto* res = reinterpret_cast<GrGpuResource*>(items[i].handle);
            res->cacheAccess().setTimestamp(items[i].new_timestamp);
            if (items[i].is_purgeable) {
                rebuiltP.push_back(res);
            } else {
                rebuiltNP[items[i].new_index] = res;
                *res->cacheAccess().accessCacheIndex() = SkToInt(items[i].new_index);
            }
        }
        for (size_t i = 0; i < rebuiltNP.size(); ++i) {
            self->fNonpurgeableResources[SkToInt(i)] = rebuiltNP[i];
        }
        for (int i = 0; i < rebuiltP.size(); ++i) {
            self->fPurgeableQueue.insert(rebuiltP[i]);
        }
    };

    RsResourceCacheCounters c{};
    uint32_t ts = skia_rs_ganesh_cache_insert_resource(
            reinterpret_cast<size_t>(this),
            reinterpret_cast<size_t>(resource),
            size,
            static_cast<uint8_t>(resource->resourcePriv().budgetedType()),
            resource->resourcePriv().refsWrappedObjects(),
            skv.words,
            skv.count,
            this,
            apply_ts,
            &c);

    resource->cacheAccess().setTimestamp(ts);
    this->addToNonpurgeableArray(resource);
    SkDEBUGCODE(++fCount;)
    SYNC_COUNTERS(c);

    if (!resource->resourcePriv().refsWrappedObjects()) {
        skgpu::GlobalResourceStats::RecordNewResource(
                resource_is_protected(resource), size, resource_budgeted(resource));
    }
    SkASSERT(!resource->cacheAccess().isUsableAsScratch());
    this->purgeAsNeeded();
}

void GrResourceCache::removeResource(GrGpuResource* resource) {
    ASSERT_SINGLE_OWNER
    this->validate();
    SkASSERT(this->isInCache(resource));

    size_t size = resource->gpuMemorySize();
    if (resource->resourcePriv().isPurgeable()) {
        fPurgeableQueue.remove(resource);
        if (!resource->resourcePriv().refsWrappedObjects()) {
            skgpu::GlobalResourceStats::RecordResourceNonpurgeable(
                    resource_is_protected(resource), size);
        }
    } else {
        this->removeFromNonpurgeableArray(resource);
    }

    SkDEBUGCODE(--fCount;)

    RsResourceCacheCounters c{};
    skia_rs_ganesh_cache_remove_resource(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(resource), &c);
    SYNC_COUNTERS(c);

    if (!resource->resourcePriv().refsWrappedObjects()) {
        if (GrBudgetedType::kBudgeted != resource->resourcePriv().budgetedType()) {
            skgpu::GlobalResourceStats::RecordResourceBudgetChange(
                    resource_is_protected(resource),
                    resource->gpuMemorySize(),
                    skgpu::Budgeted::kYes);
        }
        skgpu::GlobalResourceStats::RecordPurgeResource(resource_is_protected(resource), size);
    }

    if (resource->cacheAccess().isUsableAsScratch()) {
        fScratchMap.remove(resource->resourcePriv().getScratchKey(), resource);
    }
    if (resource->getUniqueKey().isValid()) {
        fUniqueHash.remove(resource->getUniqueKey());
    }
    this->validate();
}

void GrResourceCache::abandonAll() {
    AutoValidate av(this);

    while (!fNonpurgeableResources.empty()) {
        GrGpuResource* back = *(fNonpurgeableResources.end() - 1);
        SkASSERT(!back->wasDestroyed());
        back->cacheAccess().abandon();
    }

    while (fPurgeableQueue.count()) {
        GrGpuResource* top = fPurgeableQueue.peek();
        SkASSERT(!top->wasDestroyed());
        top->cacheAccess().abandon();
    }

    fThreadSafeCache->dropAllRefs();

    skgpu::GlobalResourceStats::TraceStatsSummary();

    SkASSERT(!fScratchMap.count());
    SkASSERT(!fUniqueHash.count());
    SkASSERT(!fCount);
    SkASSERT(!this->getResourceCount());
    SkASSERT(!fBytes);
    SkASSERT(!fBudgetedCount);
    SkASSERT(!fBudgetedBytes);
    SkASSERT(!fPurgeableBytes);
}

void GrResourceCache::releaseAll() {
    AutoValidate av(this);

    fThreadSafeCache->dropAllRefs();
    this->processFreedGpuResources();

    SkASSERT(fProxyProvider);
    SkASSERT(fThreadSafeCache);

    while (!fNonpurgeableResources.empty()) {
        GrGpuResource* back = *(fNonpurgeableResources.end() - 1);
        SkASSERT(!back->wasDestroyed());
        back->cacheAccess().release();
    }

    while (fPurgeableQueue.count()) {
        GrGpuResource* top = fPurgeableQueue.peek();
        SkASSERT(!top->wasDestroyed());
        top->cacheAccess().release();
    }

    skgpu::GlobalResourceStats::TraceStatsSummary();

    SkASSERT(!fScratchMap.count());
    SkASSERT(!fUniqueHash.count());
    SkASSERT(!fCount);
    SkASSERT(!this->getResourceCount());
    SkASSERT(!fBytes);
    SkASSERT(!fBudgetedCount);
    SkASSERT(!fBudgetedBytes);
    SkASSERT(!fPurgeableBytes);
}

void GrResourceCache::refResource(GrGpuResource* resource) {
    SkASSERT(resource);
    SkASSERT(resource->getContext()->priv().getResourceCache() == this);
    if (resource->cacheAccess().hasRef()) {
        resource->ref();
    } else {
        this->refAndMakeResourceMRU(resource);
    }
    this->validate();
}

GrGpuResource* GrResourceCache::findAndRefScratchResource(const skgpu::ScratchKey& scratchKey) {
    SkASSERT(scratchKey.isValid());

    GrGpuResource* resource = fScratchMap.find(scratchKey);
    if (resource) {
        fScratchMap.remove(scratchKey, resource);
        this->refAndMakeResourceMRU(resource);
        this->validate();
    }
    return resource;
}

void GrResourceCache::willRemoveScratchKey(const GrGpuResource* resource) {
    ASSERT_SINGLE_OWNER
    SkASSERT(resource->resourcePriv().getScratchKey().isValid());
    if (resource->cacheAccess().isUsableAsScratch()) {
        fScratchMap.remove(resource->resourcePriv().getScratchKey(), resource);
    }
    skia_rs_ganesh_cache_remove_scratch_key(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(resource));
}

void GrResourceCache::removeUniqueKey(GrGpuResource* resource) {
    ASSERT_SINGLE_OWNER
    if (resource->getUniqueKey().isValid()) {
        SkASSERT(resource == fUniqueHash.find(resource->getUniqueKey()));
        fUniqueHash.remove(resource->getUniqueKey());
    }
    resource->cacheAccess().removeUniqueKey();
    skia_rs_ganesh_cache_remove_unique_key(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(resource));
    if (resource->cacheAccess().isUsableAsScratch()) {
        fScratchMap.insert(resource->resourcePriv().getScratchKey(), resource);
    }
    SkASSERT(!resource->resourcePriv().isPurgeable());
    this->validate();
}

void GrResourceCache::changeUniqueKey(GrGpuResource* resource, const skgpu::UniqueKey& newKey) {
    ASSERT_SINGLE_OWNER
    SkASSERT(resource);
    SkASSERT(this->isInCache(resource));

    if (newKey.isValid()) {
        if (GrGpuResource* old = fUniqueHash.find(newKey)) {
            if (!old->resourcePriv().getScratchKey().isValid() &&
                old->resourcePriv().isPurgeable()) {
                old->cacheAccess().release();
            } else {
                this->refResource(old);
                this->removeUniqueKey(old);
                old->unref();
            }
        }
        SkASSERT(nullptr == fUniqueHash.find(newKey));

        if (resource->getUniqueKey().isValid()) {
            SkASSERT(resource == fUniqueHash.find(resource->getUniqueKey()));
            fUniqueHash.remove(resource->getUniqueKey());
            SkASSERT(nullptr == fUniqueHash.find(resource->getUniqueKey()));
        } else {
            if (resource->cacheAccess().isUsableAsScratch()) {
                fScratchMap.remove(resource->resourcePriv().getScratchKey(), resource);
            }
        }

        resource->cacheAccess().setUniqueKey(newKey);
        fUniqueHash.add(resource);
        auto ukv = read_key_view(newKey);
        skia_rs_ganesh_cache_set_unique_key(reinterpret_cast<size_t>(this),
                                            reinterpret_cast<size_t>(resource),
                                            ukv.words,
                                            ukv.count);
    } else {
        this->removeUniqueKey(resource);
    }

    this->validate();
}

void GrResourceCache::refAndMakeResourceMRU(GrGpuResource* resource) {
    ASSERT_SINGLE_OWNER
    SkASSERT(resource);
    SkASSERT(this->isInCache(resource));

    if (resource->resourcePriv().isPurgeable()) {
        fPurgeableQueue.remove(resource);
        this->addToNonpurgeableArray(resource);

        if (!resource->resourcePriv().refsWrappedObjects()) {
            skgpu::GlobalResourceStats::RecordResourceNonpurgeable(
                    resource_is_protected(resource), resource->gpuMemorySize());
        }
    }
    resource->cacheAccess().ref();

    auto apply_ts = [](void* raw, const RsTimestampReassign* items, size_t count) {
        auto* self = static_cast<GrResourceCache*>(raw);
        SkTDArray<GrGpuResource*> rebuiltP;
        rebuiltP.reserve(self->fPurgeableQueue.count());
        while (self->fPurgeableQueue.count()) {
            self->fPurgeableQueue.pop();
        }
        std::vector<GrGpuResource*> rebuiltNP(self->fNonpurgeableResources.size(), nullptr);
        for (size_t i = 0; i < count; ++i) {
            auto* res = reinterpret_cast<GrGpuResource*>(items[i].handle);
            res->cacheAccess().setTimestamp(items[i].new_timestamp);
            if (items[i].is_purgeable) {
                rebuiltP.push_back(res);
            } else {
                rebuiltNP[items[i].new_index] = res;
                *res->cacheAccess().accessCacheIndex() = SkToInt(items[i].new_index);
            }
        }
        for (size_t i = 0; i < rebuiltNP.size(); ++i) {
            self->fNonpurgeableResources[SkToInt(i)] = rebuiltNP[i];
        }
        for (int i = 0; i < rebuiltP.size(); ++i) {
            self->fPurgeableQueue.insert(rebuiltP[i]);
        }
    };

    RsResourceCacheCounters c{};
    uint32_t ts = skia_rs_ganesh_cache_make_mru(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(resource), this, apply_ts, &c);
    resource->cacheAccess().setTimestamp(ts);
    SYNC_COUNTERS(c);
    this->validate();
}

void GrResourceCache::notifyARefCntReachedZero(GrGpuResource* resource,
                                               GrGpuResource::LastRemovedRef removedRef) {
    ASSERT_SINGLE_OWNER
    SkASSERT(resource);
    SkASSERT(!resource->wasDestroyed());
    SkASSERT(this->isInCache(resource));
    SkASSERT(fNonpurgeableResources[*resource->cacheAccess().accessCacheIndex()] == resource);

    if (removedRef == GrGpuResource::LastRemovedRef::kMainRef) {
        if (resource->cacheAccess().isUsableAsScratch()) {
            fScratchMap.insert(resource->resourcePriv().getScratchKey(), resource);
        }
    }

    if (resource->cacheAccess().hasRefOrCommandBufferUsage()) {
        this->validate();
        return;
    }

    if (!resource->resourcePriv().isPurgeable()) {
        resource->cacheAccess().setTimestamp(this->getNextTimestamp());
        this->validate();
        return;
    }

    auto apply_ts = [](void* raw, const RsTimestampReassign* items, size_t count) {
        auto* self = static_cast<GrResourceCache*>(raw);
        SkTDArray<GrGpuResource*> rebuiltP;
        rebuiltP.reserve(self->fPurgeableQueue.count());
        while (self->fPurgeableQueue.count()) {
            self->fPurgeableQueue.pop();
        }
        std::vector<GrGpuResource*> rebuiltNP(self->fNonpurgeableResources.size(), nullptr);
        for (size_t i = 0; i < count; ++i) {
            auto* res = reinterpret_cast<GrGpuResource*>(items[i].handle);
            res->cacheAccess().setTimestamp(items[i].new_timestamp);
            if (items[i].is_purgeable) {
                rebuiltP.push_back(res);
            } else {
                rebuiltNP[items[i].new_index] = res;
                *res->cacheAccess().accessCacheIndex() = SkToInt(items[i].new_index);
            }
        }
        for (size_t i = 0; i < rebuiltNP.size(); ++i) {
            self->fNonpurgeableResources[SkToInt(i)] = rebuiltNP[i];
        }
        for (int i = 0; i < rebuiltP.size(); ++i) {
            self->fPurgeableQueue.insert(rebuiltP[i]);
        }
    };

    SkDEBUGCODE(fNewlyPurgeableResourceForValidation = resource;)
    resource->cacheAccess().setTimeWhenResourceBecomePurgeable();
    int64_t nowNs = time_point_to_ns(resource->cacheAccess().timeWhenResourceBecamePurgeable());

    uint32_t ts = 0;
    RsResourceCacheCounters c{};
    uint8_t action = skia_rs_ganesh_cache_mark_purgeable(
            reinterpret_cast<size_t>(this),
            reinterpret_cast<size_t>(resource),
            nowNs,
            this,
            apply_ts,
            &ts,
            &c);
    SkDEBUGCODE(fNewlyPurgeableResourceForValidation = nullptr;)

    resource->cacheAccess().setTimestamp(ts);
    this->removeFromNonpurgeableArray(resource);
    fPurgeableQueue.insert(resource);
    SYNC_COUNTERS(c);

    if (!resource->resourcePriv().refsWrappedObjects()) {
        skgpu::GlobalResourceStats::RecordResourcePurgeable(
                resource_is_protected(resource), resource->gpuMemorySize());
    }

    if (action == 0) {  // Keep
        return;
    }
    if (action == 1) {  // MakeBudgetedAndKeep
        resource->resourcePriv().makeBudgeted();
        return;
    }

    SkDEBUGCODE(int beforeCount = this->getResourceCount();)
    resource->cacheAccess().release();
    SkASSERT(this->getResourceCount() < beforeCount);
    this->validate();
}

void GrResourceCache::didChangeBudgetStatus(GrGpuResource* resource) {
    ASSERT_SINGLE_OWNER
    SkASSERT(resource);
    SkASSERT(this->isInCache(resource));

    size_t size = resource->gpuMemorySize();
    SkDEBUGCODE(bool wasPurgeable = resource->resourcePriv().isPurgeable());

    RsResourceCacheCounters c{};
    skia_rs_ganesh_cache_did_change_budget_status(
            reinterpret_cast<size_t>(this),
            reinterpret_cast<size_t>(resource),
            static_cast<uint8_t>(resource->resourcePriv().budgetedType()),
            &c);
    SYNC_COUNTERS(c);

    if (resource->resourcePriv().budgetedType() == GrBudgetedType::kBudgeted) {
        if (resource->cacheAccess().isUsableAsScratch()) {
            fScratchMap.insert(resource->resourcePriv().getScratchKey(), resource);
        }
        this->purgeAsNeeded();
    } else {
        SkASSERT(resource->resourcePriv().budgetedType() != GrBudgetedType::kUnbudgetedCacheable);
        if (!resource->cacheAccess().hasRef() && !resource->getUniqueKey().isValid() &&
            resource->resourcePriv().getScratchKey().isValid()) {
            fScratchMap.remove(resource->resourcePriv().getScratchKey(), resource);
        }
    }

    if (!resource->resourcePriv().refsWrappedObjects()) {
        skgpu::GlobalResourceStats::RecordResourceBudgetChange(
                resource_is_protected(resource), size, resource_budgeted(resource));
    }
    SkASSERT(wasPurgeable == resource->resourcePriv().isPurgeable());
    this->validate();
}

void GrResourceCache::purgeAsNeeded() {
    TArray<skgpu::UniqueKeyInvalidatedMessage> invalidKeyMsgs;
    fInvalidUniqueKeyInbox.poll(&invalidKeyMsgs);
    if (!invalidKeyMsgs.empty()) {
        SkASSERT(fProxyProvider);
        for (int i = 0; i < invalidKeyMsgs.size(); ++i) {
            if (invalidKeyMsgs[i].inThreadSafeCache()) {
                fThreadSafeCache->remove(invalidKeyMsgs[i].key());
                SkASSERT(!fThreadSafeCache->has(invalidKeyMsgs[i].key()));
            } else {
                fProxyProvider->processInvalidUniqueKey(
                        invalidKeyMsgs[i].key(),
                        nullptr,
                        GrProxyProvider::InvalidateGPUResource::kYes);
                SkASSERT(!this->findAndRefUniqueResource(invalidKeyMsgs[i].key()));
            }
        }
    }

    this->processFreedGpuResources();

    bool stillOverbudget = this->overBudget();
    while (stillOverbudget && fPurgeableQueue.count()) {
        GrGpuResource* resource = fPurgeableQueue.peek();
        SkASSERT(resource->resourcePriv().isPurgeable());
        resource->cacheAccess().release();
        stillOverbudget = this->overBudget();
    }

    if (stillOverbudget) {
        fThreadSafeCache->dropUniqueRefs(this);
        this->processFreedGpuResources();

        stillOverbudget = this->overBudget();
        while (stillOverbudget && fPurgeableQueue.count()) {
            GrGpuResource* resource = fPurgeableQueue.peek();
            SkASSERT(resource->resourcePriv().isPurgeable());
            resource->cacheAccess().release();
            stillOverbudget = this->overBudget();
        }
    }

    this->validate();
}

void GrResourceCache::purgeUnlockedResources(const skgpu::StdSteadyClock::time_point* purgeTime,
                                             GrPurgeResourceOptions opts) {
    if (opts == GrPurgeResourceOptions::kAllResources) {
        if (purgeTime) {
            fThreadSafeCache->dropUniqueRefsOlderThan(*purgeTime);
        } else {
            fThreadSafeCache->dropUniqueRefs(nullptr);
        }
        this->processFreedGpuResources();

        while (fPurgeableQueue.count()) {
            GrGpuResource* resource = fPurgeableQueue.peek();
            const skgpu::StdSteadyClock::time_point resourceTime =
                    resource->cacheAccess().timeWhenResourceBecamePurgeable();
            if (purgeTime && resourceTime >= *purgeTime) {
                break;
            }
            SkASSERT(resource->resourcePriv().isPurgeable());
            resource->cacheAccess().release();
        }
    } else {
        SkASSERT(opts == GrPurgeResourceOptions::kScratchResourcesOnly);
        HandleCollector hc;
        skia_rs_ganesh_cache_plan_purge_scratch_unlocked(
                reinterpret_cast<size_t>(this),
                purgeTime != nullptr,
                purgeTime ? time_point_to_ns(*purgeTime) : 0,
                &hc,
                collect_handles_cb);
        for (GrGpuResource* res : hc.list) {
            SkASSERT(res->resourcePriv().isPurgeable());
            res->cacheAccess().release();
        }
    }

    this->validate();
}

bool GrResourceCache::purgeToMakeHeadroom(size_t desiredHeadroomBytes) {
    AutoValidate av(this);
    HandleCollector hc;
    if (!skia_rs_ganesh_cache_plan_headroom(
                reinterpret_cast<size_t>(this), desiredHeadroomBytes, &hc, collect_handles_cb)) {
        return false;
    }
    for (GrGpuResource* resource : hc.list) {
        resource->cacheAccess().release();
    }
    return true;
}

void GrResourceCache::purgeUnlockedResources(size_t bytesToPurge, bool preferScratchResources) {
    const size_t tmpByteBudget = skia_rs_ganesh_cache_compute_tmp_budget(fBytes, bytesToPurge);
    bool stillOverbudget = tmpByteBudget < fBytes;

    if (preferScratchResources && bytesToPurge < fPurgeableBytes) {
        HandleCollector hc;
        skia_rs_ganesh_cache_plan_purge_scratch_bytes(
                reinterpret_cast<size_t>(this), bytesToPurge, &hc, collect_handles_cb);
        for (GrGpuResource* res : hc.list) {
            res->cacheAccess().release();
        }
        stillOverbudget = tmpByteBudget < fBytes;
        this->validate();
    }

    if (stillOverbudget) {
        const size_t cachedByteCount = fMaxBytes;
        RsResourceCacheCounters c{};
        skia_rs_ganesh_cache_set_limit(reinterpret_cast<size_t>(this), tmpByteBudget, &c);
        SYNC_COUNTERS(c);
        this->purgeAsNeeded();
        skia_rs_ganesh_cache_set_limit(reinterpret_cast<size_t>(this), cachedByteCount, &c);
        SYNC_COUNTERS(c);
    }
}

void GrResourceCache::processFreedGpuResources() {
    TArray<UnrefResourceMessage> msgs;
    fUnrefResourceInbox.poll(&msgs);
}

void GrResourceCache::addToNonpurgeableArray(GrGpuResource* resource) {
    int index = fNonpurgeableResources.size();
    *fNonpurgeableResources.append() = resource;
    *resource->cacheAccess().accessCacheIndex() = index;
}

void GrResourceCache::removeFromNonpurgeableArray(GrGpuResource* resource) {
    int* index = resource->cacheAccess().accessCacheIndex();
    GrGpuResource* tail = *(fNonpurgeableResources.end() - 1);
    SkASSERT(fNonpurgeableResources[*index] == resource);
    fNonpurgeableResources[*index] = tail;
    *tail->cacheAccess().accessCacheIndex() = *index;
    fNonpurgeableResources.pop_back();
    SkDEBUGCODE(*index = -1);
}

uint32_t GrResourceCache::getNextTimestamp() {
    auto apply_ts = [](void* raw, const RsTimestampReassign* items, size_t count) {
        auto* self = static_cast<GrResourceCache*>(raw);
        SkTDArray<GrGpuResource*> rebuiltP;
        rebuiltP.reserve(self->fPurgeableQueue.count());
        while (self->fPurgeableQueue.count()) {
            self->fPurgeableQueue.pop();
        }
        std::vector<GrGpuResource*> rebuiltNP(self->fNonpurgeableResources.size(), nullptr);
        for (size_t i = 0; i < count; ++i) {
            auto* res = reinterpret_cast<GrGpuResource*>(items[i].handle);
            res->cacheAccess().setTimestamp(items[i].new_timestamp);
            if (items[i].is_purgeable) {
                rebuiltP.push_back(res);
            } else {
                rebuiltNP[items[i].new_index] = res;
                *res->cacheAccess().accessCacheIndex() = SkToInt(items[i].new_index);
            }
        }
        for (size_t i = 0; i < rebuiltNP.size(); ++i) {
            self->fNonpurgeableResources[SkToInt(i)] = rebuiltNP[i];
        }
        for (int i = 0; i < rebuiltP.size(); ++i) {
            self->fPurgeableQueue.insert(rebuiltP[i]);
        }
        self->validate();
    };
    uint32_t newCacheTs = fTimestamp;
    uint32_t ts = skia_rs_ganesh_cache_next_timestamp(
            reinterpret_cast<size_t>(this), this, apply_ts, &newCacheTs);
    fTimestamp = newCacheTs;
    return ts;
}

void GrResourceCache::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    for (int i = 0; i < fNonpurgeableResources.size(); ++i) {
        fNonpurgeableResources[i]->dumpMemoryStatistics(traceMemoryDump);
    }
    for (int i = 0; i < fPurgeableQueue.count(); ++i) {
        fPurgeableQueue.at(i)->dumpMemoryStatistics(traceMemoryDump);
    }
}

#if GR_CACHE_STATS
void GrResourceCache::getStats(Stats* stats) const {
    stats->reset();
    stats->fTotal = this->getResourceCount();
    stats->fNumNonPurgeable = fNonpurgeableResources.size();
    stats->fNumPurgeable = fPurgeableQueue.count();

    for (int i = 0; i < fNonpurgeableResources.size(); ++i) {
        stats->update(fNonpurgeableResources[i]);
    }
    for (int i = 0; i < fPurgeableQueue.count(); ++i) {
        stats->update(fPurgeableQueue.at(i));
    }
}

#if defined(GPU_TEST_UTILS)
void GrResourceCache::dumpStats(SkString* out) const {
    this->validate();
    Stats stats;
    this->getStats(&stats);

    RsResourceCacheStats rs{
            stats.fTotal,
            stats.fNumPurgeable,
            stats.fNumNonPurgeable,
            stats.fScratch,
            stats.fWrapped,
            stats.fUnbudgetedSize,
            fBytes,
            fBudgetedCount,
            fBudgetedBytes,
            fPurgeableBytes,
            fMaxBytes,
            fHighWaterCount,
            fHighWaterBytes,
            fBudgetedHighWaterCount,
            fBudgetedHighWaterBytes,
    };
    size_t len = skia_rs_ganesh_cache_format_stats(&rs, nullptr, 0);
    std::string buf(len, '\0');
    skia_rs_ganesh_cache_format_stats(&rs, reinterpret_cast<uint8_t*>(buf.data()), len);
    out->append(buf.data(), buf.size());
}

void GrResourceCache::dumpStatsKeyValuePairs(TArray<SkString>* keys,
                                             TArray<double>* values) const {
    this->validate();
    Stats stats;
    this->getStats(&stats);
    keys->push_back(SkString("gpu_cache_purgable_entries"));
    values->push_back(stats.fNumPurgeable);
}
#endif
#endif  // GR_CACHE_STATS

#ifdef SK_DEBUG
void GrResourceCache::validate() const {
    static SkRandom gRandom;
    int mask = (SkNextPow2(fCount + 1) >> 5) - 1;
    if (~mask && (gRandom.nextU() & mask)) {
        return;
    }
    size_t bytes = 0;
    size_t budgetedBytes = 0;
    int budgetedCount = 0;
    size_t purgeableBytes = 0;
    for (int i = 0; i < fNonpurgeableResources.size(); ++i) {
        GrGpuResource* r = fNonpurgeableResources[i];
        SkASSERT(!r->resourcePriv().isPurgeable() || fNewlyPurgeableResourceForValidation == r);
        SkASSERT(*r->cacheAccess().accessCacheIndex() == i);
        SkASSERT(!r->wasDestroyed());
        bytes += r->gpuMemorySize();
        if (GrBudgetedType::kBudgeted == r->resourcePriv().budgetedType()) {
            ++budgetedCount;
            budgetedBytes += r->gpuMemorySize();
        }
    }
    for (int i = 0; i < fPurgeableQueue.count(); ++i) {
        GrGpuResource* r = fPurgeableQueue.at(i);
        SkASSERT(r->resourcePriv().isPurgeable());
        SkASSERT(*r->cacheAccess().accessCacheIndex() == i);
        SkASSERT(!r->wasDestroyed());
        bytes += r->gpuMemorySize();
        purgeableBytes += r->gpuMemorySize();
        if (GrBudgetedType::kBudgeted == r->resourcePriv().budgetedType()) {
            ++budgetedCount;
            budgetedBytes += r->gpuMemorySize();
        }
    }
    SkASSERT(fCount == this->getResourceCount());
    SkASSERT(bytes == fBytes);
    SkASSERT(budgetedBytes == fBudgetedBytes);
    SkASSERT(budgetedCount == fBudgetedCount);
    SkASSERT(purgeableBytes == fPurgeableBytes);
}

bool GrResourceCache::isInCache(const GrGpuResource* resource) const {
    int index = *resource->cacheAccess().accessCacheIndex();
    if (index < 0) {
        return false;
    }
    if (index < fPurgeableQueue.count() && fPurgeableQueue.at(index) == resource) {
        return true;
    }
    if (index < fNonpurgeableResources.size() && fNonpurgeableResources[index] == resource) {
        return true;
    }
    SkDEBUGFAIL("Resource index should be -1 or the resource should be in the cache.");
    return false;
}
#endif

#if defined(GPU_TEST_UTILS)
int GrResourceCache::countUniqueKeysWithTag(const char* tag) const {
    int count = 0;
    fUniqueHash.foreach([&](const GrGpuResource& resource) {
        if (0 == strcmp(tag, resource.getUniqueKey().tag())) {
            ++count;
        }
    });
    return count;
}

void GrResourceCache::changeTimestamp(uint32_t newTimestamp) {
    fTimestamp = newTimestamp;
    skia_rs_ganesh_cache_change_timestamp(reinterpret_cast<size_t>(this), newTimestamp);
}

void GrResourceCache::visitSurfaces(
        const std::function<void(const GrSurface*, bool purgeable)>& func) const {
    for (int i = 0; i < fNonpurgeableResources.size(); ++i) {
        if (const GrSurface* surf = fNonpurgeableResources[i]->asSurface()) {
            func(surf, /* purgeable= */ false);
        }
    }
    for (int i = 0; i < fPurgeableQueue.count(); ++i) {
        if (const GrSurface* surf = fPurgeableQueue.at(i)->asSurface()) {
            func(surf, /* purgeable= */ true);
        }
    }
}
#endif

// ============================================================================
// 3. GrThreadSafeCache (`src/gpu/ganesh/GrThreadSafeCache.cpp`)
// ============================================================================

GrThreadSafeCache::VertexData::VertexData(sk_sp<GrGpuBuffer> gpuBuffer,
                                          int numVertices,
                                          size_t vertexSize)
        : fNumVertices(numVertices)
        , fVertexSize(vertexSize)
        , fGpuBuffer(std::move(gpuBuffer)) {
    if (fGpuBuffer) {
        if (GrDirectContext* dContext = fGpuBuffer->getContext()) {
            fGpuBufferContextID = dContext->directContextID();
        }
    }
}

GrThreadSafeCache::VertexData::~VertexData() { this->reset(); }

void GrThreadSafeCache::VertexData::setGpuBuffer(sk_sp<GrGpuBuffer> gpuBuffer) {
    SkASSERT(!fGpuBuffer);
    if (gpuBuffer) {
        if (GrDirectContext* dContext = gpuBuffer->getContext()) {
            fGpuBufferContextID = dContext->directContextID();
        }
    }
    fGpuBuffer = std::move(gpuBuffer);
}

void GrThreadSafeCache::VertexData::reset() {
    sk_free(const_cast<void*>(fVertices.get()));
    fVertices = nullptr;
    fNumVertices = 0;
    fVertexSize = 0;
    if (fGpuBuffer) {
        if (fGpuBufferContextID.isValid()) {
            GrResourceCache::ReturnResourceFromThread(std::move(fGpuBuffer), fGpuBufferContextID);
            fGpuBufferContextID = GrDirectContext::DirectContextID();
        }
        fGpuBuffer.reset();
    }
}

GrThreadSafeCache::GrThreadSafeCache() {
    skia_rs_ganesh_ts_cache_create(reinterpret_cast<size_t>(this));
}

GrThreadSafeCache::~GrThreadSafeCache() {
    this->dropAllRefs();
    skia_rs_ganesh_ts_cache_destroy(reinterpret_cast<size_t>(this));
}

#if defined(GPU_TEST_UTILS)
int GrThreadSafeCache::numEntries() const {
    SkAutoSpinlock lock{fSpinLock};
    return skia_rs_ganesh_ts_cache_num_entries(reinterpret_cast<size_t>(this));
}

size_t GrThreadSafeCache::approxBytesUsedForHash() const {
    SkAutoSpinlock lock{fSpinLock};
    return skia_rs_ganesh_ts_cache_approx_bytes(reinterpret_cast<size_t>(this));
}
#endif

void GrThreadSafeCache::dropAllRefs() {
    SkAutoSpinlock lock{fSpinLock};
    struct RecycleCtx {
        GrThreadSafeCache* self;
    } ctx{this};
    auto cb = [](void* raw, const size_t* handles, size_t count) {
        auto* c = static_cast<RecycleCtx*>(raw);
        for (size_t i = 0; i < count; ++i) {
            c->self->recycleEntry(reinterpret_cast<Entry*>(handles[i]));
        }
    };
    skia_rs_ganesh_ts_cache_drop_all(reinterpret_cast<size_t>(this), &ctx, cb);
}

void GrThreadSafeCache::dropUniqueRefs(GrResourceCache* resourceCache) {
    SkAutoSpinlock lock{fSpinLock};
    struct DropCtx {
        GrThreadSafeCache* self;
        GrResourceCache* rc;
    } ctx{this, resourceCache};

    auto should_continue = [](void* raw) -> bool {
        auto* c = static_cast<DropCtx*>(raw);
        return !c->rc || c->rc->overBudget();
    };
    auto is_unique = [](void*, size_t h) -> bool {
        return reinterpret_cast<Entry*>(h)->uniquelyHeld();
    };
    auto on_drop = [](void* raw, size_t h) -> bool {
        auto* c = static_cast<DropCtx*>(raw);
        c->self->recycleEntry(reinterpret_cast<Entry*>(h));
        return true;
    };
    skia_rs_ganesh_ts_cache_drop_unique_lru(
            reinterpret_cast<size_t>(this), &ctx, should_continue, is_unique, on_drop);
}

void GrThreadSafeCache::dropUniqueRefsOlderThan(skgpu::StdSteadyClock::time_point purgeTime) {
    SkAutoSpinlock lock{fSpinLock};
    struct DropCtx {
        GrThreadSafeCache* self;
    } ctx{this};

    auto is_unique = [](void*, size_t h) -> bool {
        return reinterpret_cast<Entry*>(h)->uniquelyHeld();
    };
    auto on_drop = [](void* raw, size_t h) -> bool {
        auto* c = static_cast<DropCtx*>(raw);
        c->self->recycleEntry(reinterpret_cast<Entry*>(h));
        return true;
    };
    skia_rs_ganesh_ts_cache_drop_unique_older_than(
            reinterpret_cast<size_t>(this),
            time_point_to_ns(purgeTime),
            &ctx,
            is_unique,
            on_drop);
}

void GrThreadSafeCache::makeExistingEntryMRU(Entry* entry) {
    entry->fLastAccess = skgpu::StdSteadyClock::now();
}

GrThreadSafeCache::Entry* GrThreadSafeCache::makeNewEntryMRU(Entry* entry) {
    entry->fLastAccess = skgpu::StdSteadyClock::now();
    return entry;
}

std::tuple<GrSurfaceProxyView, sk_sp<SkData>> GrThreadSafeCache::internalFind(
        const skgpu::UniqueKey& key) {
    auto kv = read_key_view(key);
    uint8_t kind = 0;
    size_t h = skia_rs_ganesh_ts_cache_find_and_touch(
            reinterpret_cast<size_t>(this), kv.words, kv.count, steady_now_ns(), &kind);
    if (h != 0) {
        auto* tmp = reinterpret_cast<Entry*>(h);
        return {tmp->view(), tmp->refCustomData()};
    }
    return {};
}

#ifdef SK_DEBUG
bool GrThreadSafeCache::has(const skgpu::UniqueKey& key) {
    SkAutoSpinlock lock{fSpinLock};
    auto kv = read_key_view(key);
    return skia_rs_ganesh_ts_cache_has(reinterpret_cast<size_t>(this), kv.words, kv.count);
}
#endif

GrSurfaceProxyView GrThreadSafeCache::find(const skgpu::UniqueKey& key) {
    SkAutoSpinlock lock{fSpinLock};
    GrSurfaceProxyView view;
    std::tie(view, std::ignore) = this->internalFind(key);
    return view;
}

std::tuple<GrSurfaceProxyView, sk_sp<SkData>> GrThreadSafeCache::findWithData(
        const skgpu::UniqueKey& key) {
    SkAutoSpinlock lock{fSpinLock};
    return this->internalFind(key);
}

GrThreadSafeCache::Entry* GrThreadSafeCache::getEntry(const skgpu::UniqueKey& key,
                                                      const GrSurfaceProxyView& view) {
    Entry* entry;
    if (fFreeEntryList) {
        entry = fFreeEntryList;
        fFreeEntryList = entry->fNext;
        entry->fNext = nullptr;
        entry->set(key, view);
    } else {
        entry = fEntryAllocator.make<Entry>(key, view);
    }
    auto kv = read_key_view(key);
    skia_rs_ganesh_ts_cache_insert_mru(reinterpret_cast<size_t>(this),
                                       kv.words,
                                       kv.count,
                                       reinterpret_cast<size_t>(entry),
                                       /*kind=View*/ 1,
                                       steady_now_ns());
    return this->makeNewEntryMRU(entry);
}

GrThreadSafeCache::Entry* GrThreadSafeCache::getEntry(const skgpu::UniqueKey& key,
                                                      sk_sp<VertexData> vertData) {
    Entry* entry;
    if (fFreeEntryList) {
        entry = fFreeEntryList;
        fFreeEntryList = entry->fNext;
        entry->fNext = nullptr;
        entry->set(key, std::move(vertData));
    } else {
        entry = fEntryAllocator.make<Entry>(key, std::move(vertData));
    }
    auto kv = read_key_view(key);
    skia_rs_ganesh_ts_cache_insert_mru(reinterpret_cast<size_t>(this),
                                       kv.words,
                                       kv.count,
                                       reinterpret_cast<size_t>(entry),
                                       /*kind=VertexData*/ 2,
                                       steady_now_ns());
    return this->makeNewEntryMRU(entry);
}

void GrThreadSafeCache::recycleEntry(Entry* dead) {
    SkASSERT(!dead->fPrev && !dead->fNext && !dead->fList);
    dead->makeEmpty();
    dead->fNext = fFreeEntryList;
    fFreeEntryList = dead;
}

std::tuple<GrSurfaceProxyView, sk_sp<SkData>> GrThreadSafeCache::internalAdd(
        const skgpu::UniqueKey& key, const GrSurfaceProxyView& view) {
    auto kv = read_key_view(key);
    uint8_t kind = 0;
    size_t h = skia_rs_ganesh_ts_cache_peek(
            reinterpret_cast<size_t>(this), kv.words, kv.count, &kind);
    Entry* tmp = reinterpret_cast<Entry*>(h);
    if (!tmp) {
        tmp = this->getEntry(key, view);
    }
    return {tmp->view(), tmp->refCustomData()};
}

GrSurfaceProxyView GrThreadSafeCache::add(const skgpu::UniqueKey& key,
                                          const GrSurfaceProxyView& view) {
    SkAutoSpinlock lock{fSpinLock};
    GrSurfaceProxyView newView;
    std::tie(newView, std::ignore) = this->internalAdd(key, view);
    return newView;
}

std::tuple<GrSurfaceProxyView, sk_sp<SkData>> GrThreadSafeCache::addWithData(
        const skgpu::UniqueKey& key, const GrSurfaceProxyView& view) {
    SkAutoSpinlock lock{fSpinLock};
    return this->internalAdd(key, view);
}

GrSurfaceProxyView GrThreadSafeCache::findOrAdd(const skgpu::UniqueKey& key,
                                                const GrSurfaceProxyView& v) {
    SkAutoSpinlock lock{fSpinLock};
    GrSurfaceProxyView view;
    std::tie(view, std::ignore) = this->internalFind(key);
    if (view) {
        return view;
    }
    std::tie(view, std::ignore) = this->internalAdd(key, v);
    return view;
}

std::tuple<GrSurfaceProxyView, sk_sp<SkData>> GrThreadSafeCache::findOrAddWithData(
        const skgpu::UniqueKey& key, const GrSurfaceProxyView& v) {
    SkAutoSpinlock lock{fSpinLock};
    auto [view, data] = this->internalFind(key);
    if (view) {
        return {std::move(view), std::move(data)};
    }
    return this->internalAdd(key, v);
}

sk_sp<GrThreadSafeCache::VertexData> GrThreadSafeCache::MakeVertexData(const void* vertices,
                                                                       int vertexCount,
                                                                       size_t vertexSize) {
    return sk_sp<VertexData>(new VertexData(vertices, vertexCount, vertexSize));
}

sk_sp<GrThreadSafeCache::VertexData> GrThreadSafeCache::MakeVertexData(sk_sp<GrGpuBuffer> buffer,
                                                                       int vertexCount,
                                                                       size_t vertexSize) {
    return sk_sp<VertexData>(new VertexData(std::move(buffer), vertexCount, vertexSize));
}

std::tuple<sk_sp<GrThreadSafeCache::VertexData>, sk_sp<SkData>>
GrThreadSafeCache::internalFindVerts(const skgpu::UniqueKey& key) {
    auto kv = read_key_view(key);
    uint8_t kind = 0;
    size_t h = skia_rs_ganesh_ts_cache_find_and_touch(
            reinterpret_cast<size_t>(this), kv.words, kv.count, steady_now_ns(), &kind);
    if (h != 0) {
        auto* tmp = reinterpret_cast<Entry*>(h);
        return {tmp->vertexData(), tmp->refCustomData()};
    }
    return {};
}

std::tuple<sk_sp<GrThreadSafeCache::VertexData>, sk_sp<SkData>>
GrThreadSafeCache::findVertsWithData(const skgpu::UniqueKey& key) {
    SkAutoSpinlock lock{fSpinLock};
    return this->internalFindVerts(key);
}

std::tuple<sk_sp<GrThreadSafeCache::VertexData>, sk_sp<SkData>> GrThreadSafeCache::internalAddVerts(
        const skgpu::UniqueKey& key, sk_sp<VertexData> vertData, IsNewerBetter isNewerBetter) {
    auto kv = read_key_view(key);
    uint8_t kind = 0;
    size_t h = skia_rs_ganesh_ts_cache_peek(
            reinterpret_cast<size_t>(this), kv.words, kv.count, &kind);
    Entry* tmp = reinterpret_cast<Entry*>(h);
    if (!tmp) {
        tmp = this->getEntry(key, std::move(vertData));
    } else if (isNewerBetter(tmp->getCustomData(), key.getCustomData())) {
        tmp->set(key, std::move(vertData));
    }
    return {tmp->vertexData(), tmp->refCustomData()};
}

std::tuple<sk_sp<GrThreadSafeCache::VertexData>, sk_sp<SkData>> GrThreadSafeCache::addVertsWithData(
        const skgpu::UniqueKey& key, sk_sp<VertexData> vertData, IsNewerBetter isNewerBetter) {
    SkAutoSpinlock lock{fSpinLock};
    return this->internalAddVerts(key, std::move(vertData), isNewerBetter);
}

void GrThreadSafeCache::remove(const skgpu::UniqueKey& key) {
    SkAutoSpinlock lock{fSpinLock};
    auto kv = read_key_view(key);
    size_t h = skia_rs_ganesh_ts_cache_remove(reinterpret_cast<size_t>(this), kv.words, kv.count);
    if (h != 0) {
        this->recycleEntry(reinterpret_cast<Entry*>(h));
    }
}

std::tuple<GrSurfaceProxyView, sk_sp<GrThreadSafeCache::Trampoline>>
GrThreadSafeCache::CreateLazyView(GrDirectContext* dContext,
                                  GrColorType origCT,
                                  SkISize dimensions,
                                  GrSurfaceOrigin origin,
                                  SkBackingFit fit) {
    GrProxyProvider* proxyProvider = dContext->priv().proxyProvider();
    const GrCaps* caps = dContext->priv().caps();

    constexpr int kSampleCnt = 1;
    auto [newCT, format] = caps->getFallbackColorTypeAndFormat(origCT, kSampleCnt);

    if (newCT == GrColorType::kUnknown) {
        return {GrSurfaceProxyView(nullptr), nullptr};
    }

    sk_sp<Trampoline> trampoline(new Trampoline);
    GrProxyProvider::TextureInfo texInfo{skgpu::Mipmapped::kNo, GrTextureType::k2D};

    sk_sp<GrRenderTargetProxy> proxy = proxyProvider->createLazyRenderTargetProxy(
            [trampoline](
                    GrResourceProvider* resourceProvider,
                    const GrSurfaceProxy::LazySurfaceDesc&) -> GrSurfaceProxy::LazyCallbackResult {
                if (!resourceProvider || !trampoline->fProxy ||
                    !trampoline->fProxy->isInstantiated()) {
                    return GrSurfaceProxy::LazyCallbackResult(nullptr, true);
                }
                SkASSERT(!trampoline->fProxy->peekTexture()->getUniqueKey().isValid());
                return GrSurfaceProxy::LazyCallbackResult(
                        sk_ref_sp(trampoline->fProxy->peekTexture()));
            },
            format,
            dimensions,
            kSampleCnt,
            GrInternalSurfaceFlags::kNone,
            &texInfo,
            GrMipmapStatus::kNotAllocated,
            fit,
            skgpu::Budgeted::kYes,
            GrProtected::kNo,
            /* wrapsVkSecondaryCB */ false,
            GrSurfaceProxy::UseAllocator::kYes);

    skgpu::Swizzle swizzle = dContext->priv().caps()->getReadSwizzle(format, newCT);
    return {{std::move(proxy), origin, swizzle}, std::move(trampoline)};
}

// ============================================================================
// 4. GrThreadSafePipelineBuilder (`src/gpu/ganesh/GrThreadSafePipelineBuilder.cpp`)
// ============================================================================

#if GR_GPU_STATS
#if defined(GPU_TEST_UTILS)
void GrThreadSafePipelineBuilder::Stats::dump(SkString* out) {
    SkASSERT(fNumInlineCompilationFailures == 0);
    SkASSERT(fNumPreCompilationFailures == 0);
    SkASSERT(fNumCompilationFailures == 0);

    RsPipelineBuilderStats rs{
            fShaderCompilations.load(),
            fNumInlineCompilationFailures.load(),
            {fInlineProgramCacheStats[0].load(),
             fInlineProgramCacheStats[1].load(),
             fInlineProgramCacheStats[2].load()},
            fNumPreCompilationFailures.load(),
            {fPreProgramCacheStats[0].load(),
             fPreProgramCacheStats[1].load(),
             fPreProgramCacheStats[2].load()},
            fNumCompilationFailures.load(),
            fNumPartialCompilationSuccesses.load(),
            fNumCompilationSuccesses.load(),
    };
    size_t len = skia_rs_ganesh_pipeline_stats_dump(&rs, nullptr, 0);
    std::string buf(len, '\0');
    skia_rs_ganesh_pipeline_stats_dump(&rs, reinterpret_cast<uint8_t*>(buf.data()), len);
    out->append(buf.data(), buf.size());
}

void GrThreadSafePipelineBuilder::Stats::dumpKeyValuePairs(TArray<SkString>* keys,
                                                           TArray<double>* values) {
    keys->push_back(SkString("shader_compilations"));
    values->push_back(fShaderCompilations);
}
#endif
#endif
