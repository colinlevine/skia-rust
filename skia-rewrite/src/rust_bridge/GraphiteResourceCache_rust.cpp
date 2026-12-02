/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.19 C++/Rust FFI bridge (ResourceCache, ScratchResourceManager, ProxyCache):
// Replaces 3 C++ files under `src/gpu/graphite/`:
//   ResourceCache.cpp
//   ScratchResourceManager.cpp
//   ProxyCache.cpp

#include "include/core/SkBitmap.h"
#include "include/core/SkPixelRef.h"
#include "include/gpu/GpuTypes.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkNoDestructor.h"
#include "src/core/SkRandom.h"
#include "src/core/SkTMultiMap.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/GlobalResourceStats.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/graphite/GraphiteResourceKey.h"
#include "src/gpu/graphite/Image_Graphite.h"
#include "src/gpu/graphite/ProxyCache.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/Resource.h"
#include "src/gpu/graphite/ResourceCache.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/ScratchResourceManager.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureUtils.h"

#include <chrono>
#include <cstddef>
#include <cstdint>
#include <vector>

using namespace skia_private;

DECLARE_SKMESSAGEBUS_MESSAGE(skgpu::UniqueKeyInvalidatedMsg_Graphite,
                             uint32_t,
                             /* AllowCopyableMessage= */ true)

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(skgpu::graphite::Shareable::kNo) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Shareable::kScratch) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::Shareable::kYes) == 2);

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

struct RsResourceCacheCounters {
    size_t max_bytes;
    size_t budgeted_bytes;
    size_t purgeable_bytes;
    uint32_t use_token;
    size_t resource_count;
    size_t findable_count;
    size_t purgeable_count;
    size_t nonpurgeable_count;
};

struct RsFindResourceResult {
    bool found;
    size_t handle;
    bool removed_from_map;
    bool budget_changed_to_no;
    bool moved_out_of_purgeable;
    uint8_t new_shareable;
    uint32_t new_use_token;
    size_t gpu_memory_size;
    bool is_protected;
};

struct RsReturnedResourceResult {
    bool shareable_reset_to_no;
    bool added_to_map;
    bool budget_changed_to_yes;
    size_t old_gpu_memory_size;
    size_t new_gpu_memory_size;
    bool size_changed;
    bool budgeted_now;
    bool is_protected;
    uint32_t new_use_token;
    bool moved_to_purgeable;
    bool purged_immediately;
};

struct RsPurgedResourceInfo {
    size_t handle;
    size_t gpu_memory_size;
    bool is_protected;
    bool was_in_purgeable_queue;
    bool was_unbudgeted;
};

using RsTokenUpdateFn = void (*)(void* ctx, size_t handle, uint32_t new_token);
using RsPurgedCb = void (*)(void* ctx, RsPurgedResourceInfo info);

static inline uint64_t time_point_to_ns(skgpu::StdSteadyClock::time_point tp) {
    auto d = std::chrono::duration_cast<std::chrono::nanoseconds>(tp.time_since_epoch()).count();
    return d > 0 ? static_cast<uint64_t>(d) : 0;
}

}  // anonymous namespace

extern "C" {

// ResourceCache FFI
void skia_rs_graphite_core_cache_create(size_t cache_id, size_t max_bytes);
void skia_rs_graphite_core_cache_destroy(size_t cache_id);
void skia_rs_graphite_core_cache_set_max_budget(size_t cache_id,
                                                size_t max_bytes,
                                                RsResourceCacheCounters* out_counters);
uint32_t skia_rs_graphite_core_cache_insert_resource(size_t cache_id,
                                                     size_t handle,
                                                     const uint32_t* key_words,
                                                     size_t key_count,
                                                     size_t gpu_memory_size,
                                                     bool is_protected,
                                                     bool budgeted,
                                                     uint8_t shareable,
                                                     uint64_t now_ns,
                                                     RsTokenUpdateFn token_update_cb,
                                                     void* cb_ctx,
                                                     RsResourceCacheCounters* out_counters);
RsFindResourceResult skia_rs_graphite_core_cache_find_and_ref_resource(
        size_t cache_id,
        const uint32_t* key_words,
        size_t key_count,
        bool budgeted,
        uint8_t shareable,
        const size_t* unavailable_handles,
        size_t unavailable_count,
        bool has_unavailable,
        RsTokenUpdateFn token_update_cb,
        void* cb_ctx,
        RsResourceCacheCounters* out_counters);
RsReturnedResourceResult skia_rs_graphite_core_cache_process_returned_resource(
        size_t cache_id,
        size_t handle,
        bool is_reusable,
        bool is_purgeable,
        size_t new_gpu_memory_size,
        bool delete_asap,
        uint64_t now_ns,
        RsTokenUpdateFn token_update_cb,
        void* cb_ctx,
        RsResourceCacheCounters* out_counters);
void skia_rs_graphite_core_cache_purge_as_needed(size_t cache_id,
                                                 RsPurgedCb purged_cb,
                                                 void* cb_ctx,
                                                 RsResourceCacheCounters* out_counters);
size_t skia_rs_graphite_core_cache_sorted_purgeable(size_t cache_id,
                                                    size_t* out_handles,
                                                    size_t cap);
bool skia_rs_graphite_core_cache_purge_single_purgeable(size_t cache_id,
                                                        size_t handle,
                                                        RsPurgedResourceInfo* out_info,
                                                        RsResourceCacheCounters* out_counters);
void skia_rs_graphite_core_cache_shutdown(size_t cache_id,
                                          RsPurgedCb purged_cb,
                                          void* cb_ctx,
                                          RsResourceCacheCounters* out_counters);
void skia_rs_graphite_core_cache_counters(size_t cache_id,
                                          RsResourceCacheCounters* out_counters);
size_t skia_rs_graphite_core_cache_top_of_purgeable(size_t cache_id);
bool skia_rs_graphite_core_cache_in_purgeable(size_t cache_id, size_t handle);
bool skia_rs_graphite_core_cache_overbudget(size_t cache_id);

// ScratchResourceManager FFI
void skia_rs_graphite_core_scratch_create(size_t mgr_id);
void skia_rs_graphite_core_scratch_destroy(size_t mgr_id);
void skia_rs_graphite_core_scratch_mark_unavailable(size_t mgr_id, size_t tex_handle);
void skia_rs_graphite_core_scratch_return_texture(size_t mgr_id, size_t tex_handle);
void skia_rs_graphite_core_scratch_push_scope(size_t mgr_id);
void skia_rs_graphite_core_scratch_pop_scope(size_t mgr_id);
void skia_rs_graphite_core_scratch_mark_in_use(size_t mgr_id, size_t listener_handle);
size_t skia_rs_graphite_core_scratch_peek_scope_listeners(size_t mgr_id,
                                                          size_t* out_listeners,
                                                          size_t cap);
void skia_rs_graphite_core_scratch_pop_consumed_listeners(size_t mgr_id, size_t count);

// ProxyCache FFI
void skia_rs_graphite_core_proxy_make_bitmap_key_words(uint32_t gen_id,
                                                       int32_t ox,
                                                       int32_t oy,
                                                       int32_t w,
                                                       int32_t h,
                                                       uint32_t* out_words);
bool skia_rs_graphite_core_proxy_should_add_listener(bool pixel_ref_unique);
bool skia_rs_graphite_core_proxy_should_purge(bool has_resource,
                                             uint64_t last_access_ns,
                                             bool has_purge_time,
                                             uint64_t purge_time_ns);

}  // extern "C"

namespace skgpu::graphite {

// ============================================================================
// 1. ResourceCache (`src/gpu/graphite/ResourceCache.cpp`)
// ============================================================================

#define ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)

namespace {

static constexpr uint32_t kMaxUseToken = 0xFFFFFFFF;

class Sentinel : public Resource {
public:
    static Resource* Get() {
        static SkNoDestructor<Sentinel> kSentinel{};
        return kSentinel.get();
    }

private:
    template <typename T>
    friend class ::SkNoDestructor;

    Sentinel() : Resource(/*sharedContext=*/nullptr, Ownership::kOwned, /*gpuMemorySize=*/0) {}

    const char* getResourceType() const override { return "Sentinel"; }
    void freeGpuData() override {}
};

struct WrapTokenCtx {
    ResourceCache* cache;
    bool wrapped = false;
};

}  // anonymous namespace

#define SYNC_CACHE_COUNTERS(c)       \
    do {                             \
        fMaxBytes = (c).max_bytes;   \
        fBudgetedBytes = (c).budgeted_bytes;   \
        fPurgeableBytes = (c).purgeable_bytes; \
        fUseToken = (c).use_token;   \
    } while (0)

sk_sp<ResourceCache> ResourceCache::Make(SingleOwner* singleOwner,
                                         uint32_t recorderID,
                                         size_t maxBytes) {
    return sk_sp<ResourceCache>(new ResourceCache(singleOwner, recorderID, maxBytes));
}

ResourceCache::ResourceCache(SingleOwner* singleOwner, uint32_t recorderID, size_t maxBytes)
        : fMaxBytes(maxBytes)
        , fSingleOwner(singleOwner) {
    skia_rs_graphite_core_cache_create(reinterpret_cast<size_t>(this), maxBytes);
    if (recorderID != SK_InvalidGenID) {
        fProxyCache = std::make_unique<ProxyCache>(recorderID);
    }
#if !defined(SK_DEBUG)
    (void)fSingleOwner;
#endif
}

ResourceCache::~ResourceCache() {
    SkASSERT(fReturnQueue.load(std::memory_order_acquire) == Sentinel::Get());
    skia_rs_graphite_core_cache_destroy(reinterpret_cast<size_t>(this));
}

void ResourceCache::shutdown() {
    ASSERT_SINGLE_OWNER

    this->processReturnedResources(Sentinel::Get());

    if (fProxyCache) {
        fProxyCache->purgeAll();
    }

    struct ShutdownCtx {
        ResourceCache* cache;
    } ctx{this};

    RsResourceCacheCounters c{};
    skia_rs_graphite_core_cache_shutdown(
            reinterpret_cast<size_t>(this),
            [](void* vctx, RsPurgedResourceInfo info) {
                ResourceCache* self = static_cast<ShutdownCtx*>(vctx)->cache;
                Resource* r = reinterpret_cast<Resource*>(info.handle);
                SkASSERT(!r->wasDestroyed());
                if (info.was_in_purgeable_queue) {
                    self->removeFromPurgeableQueue(r);
                } else {
                    self->removeFromNonpurgeableArray(r);
                }
                if (r->isAvailableForReuse()) {
                    self->removeFromResourceMap(r);
                }
                if (info.was_unbudgeted) {
                    GlobalResourceStats::RecordResourceBudgetChange(
                            r->isProtected(), r->gpuMemorySize(), Budgeted::kYes);
                }
                GlobalResourceStats::RecordPurgeResource(r->isProtected(), r->gpuMemorySize());
                r->unrefCache();
            },
            &ctx,
            &c);
    SYNC_CACHE_COUNTERS(c);

    GlobalResourceStats::TraceStatsSummary();
    TRACE_EVENT_INSTANT0("skia.gpu.cache", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD);
}

void ResourceCache::insertResource(Resource* resource,
                                   const GraphiteResourceKey& key,
                                   Budgeted budgeted,
                                   Shareable shareable) {
    ASSERT_SINGLE_OWNER
    SkASSERT(resource);
    SkASSERT(key.isValid());
    SkASSERT(shareable == Shareable::kNo || budgeted == Budgeted::kYes);
    SkASSERT(!this->isInCache(resource));
    SkASSERT(!resource->wasDestroyed());
    SkASSERT(!resource->isPurgeable());
    SkASSERT(!resource->key().isValid());
    SkASSERT(resource->ownership() == Ownership::kOwned);

    resource->updateGpuMemorySize();

    if (resource->gpuMemorySize() > 0) {
        this->processReturnedResources();
    }

    resource->registerWithCache(sk_ref_sp(this), key, budgeted, shareable);
    resource->updateAccessTime();

    RsKeyView kv = read_key_view(key);
    WrapTokenCtx wctx{this, false};
    RsResourceCacheCounters c{};
    uint32_t token = skia_rs_graphite_core_cache_insert_resource(
            reinterpret_cast<size_t>(this),
            reinterpret_cast<size_t>(resource),
            kv.words,
            kv.count,
            resource->gpuMemorySize(),
            resource->isProtected() == Protected::kYes,
            budgeted == Budgeted::kYes,
            static_cast<uint8_t>(shareable),
            time_point_to_ns(resource->lastAccessTime()),
            [](void* vctx, size_t h, uint32_t newTok) {
                auto* ctx = static_cast<WrapTokenCtx*>(vctx);
                ctx->wrapped = true;
                ctx->cache->setResourceUseToken(reinterpret_cast<Resource*>(h), newTok);
            },
            &wctx,
            &c);
    if (wctx.wrapped) {
        fPurgeableQueue.sort();
    }

    this->setResourceUseToken(resource, token);
    this->addToNonpurgeableArray(resource);
    SkDEBUGCODE(fCount++;)

    if (resource->shareable() != Shareable::kNo) {
        this->addToResourceMap(resource);
    }

    SYNC_CACHE_COUNTERS(c);

    GlobalResourceStats::RecordNewResource(
            resource->isProtected(), resource->gpuMemorySize(), resource->budgeted());

    this->purgeAsNeeded();
}

Resource* ResourceCache::findAndRefResource(const GraphiteResourceKey& key,
                                            Budgeted budgeted,
                                            Shareable shareable,
                                            std::string_view label,
                                            const ScratchResourceSet* unavailable) {
    ASSERT_SINGLE_OWNER
    SkASSERT(key.isValid());
    SkASSERT(shareable == Shareable::kNo || budgeted == Budgeted::kYes);
    SkASSERT(shareable != Shareable::kScratch || SkToBool(unavailable));

    RsKeyView kv = read_key_view(key);
    std::vector<size_t> unavailVec;
    if (unavailable && !unavailable->empty()) {
        unavailVec.reserve(unavailable->count());
        unavailable->foreach([&](const Resource* r) {
            unavailVec.push_back(reinterpret_cast<size_t>(r));
        });
    }

    auto tryFind = [&](RsResourceCacheCounters* cOut, WrapTokenCtx* wctx) {
        return skia_rs_graphite_core_cache_find_and_ref_resource(
                reinterpret_cast<size_t>(this),
                kv.words,
                kv.count,
                budgeted == Budgeted::kYes,
                static_cast<uint8_t>(shareable),
                unavailVec.empty() ? nullptr : unavailVec.data(),
                unavailVec.size(),
                unavailable != nullptr,
                [](void* vctx, size_t h, uint32_t newTok) {
                    auto* ctx = static_cast<WrapTokenCtx*>(vctx);
                    ctx->wrapped = true;
                    ctx->cache->setResourceUseToken(reinterpret_cast<Resource*>(h), newTok);
                },
                wctx,
                cOut);
    };

    RsResourceCacheCounters c{};
    WrapTokenCtx wctx{this, false};
    RsFindResourceResult res = tryFind(&c, &wctx);
    if (!res.found) {
        if (this->processReturnedResources()) {
            wctx.wrapped = false;
            res = tryFind(&c, &wctx);
        }
    }

    Resource* resource = nullptr;
    if (res.found) {
        resource = reinterpret_cast<Resource*>(res.handle);
        SkASSERT(resource->budgeted() == Budgeted::kYes);
        SkASSERT(resource->key() == key);

        if (wctx.wrapped) {
            fPurgeableQueue.sort();
        }

        if (shareable == Shareable::kNo) {
            SkASSERT(resource->shareable() == Shareable::kNo);
            if (res.removed_from_map) {
                this->removeFromResourceMap(resource);
            }
            if (res.budget_changed_to_no) {
                resource->setBudgeted(Budgeted::kNo);
                GlobalResourceStats::RecordResourceBudgetChange(
                        resource->isProtected(), resource->gpuMemorySize(), Budgeted::kNo);
            }
            resource->setLabel(label);
            resource->synchronizeBackendLabel();
        } else {
            SkASSERT(budgeted == Budgeted::kYes);
            if (shareable == Shareable::kScratch) {
                resource->setLabel(label);
                resource->synchronizeBackendLabel();
            } else {
                SkASSERT(shareable == Shareable::kYes && resource->getLabel() == label);
            }
            resource->setShareable(shareable);
        }

        if (res.moved_out_of_purgeable) {
            this->removeFromPurgeableQueue(resource);
            this->addToNonpurgeableArray(resource);
        }
        resource->initialUsageRef();
        this->setResourceUseToken(resource, res.new_use_token);

        SYNC_CACHE_COUNTERS(c);
        this->validate();
    }

    this->purgeAsNeeded();
    return resource;
}

void ResourceCache::refAndMakeResourceMRU(Resource* resource) {
    SkASSERT(resource);
    SkASSERT(this->isInCache(resource));

    if (this->inPurgeableQueue(resource)) {
        this->removeFromPurgeableQueue(resource);
        this->addToNonpurgeableArray(resource);
    }
    resource->initialUsageRef();
    this->setResourceUseToken(resource, this->getNextUseToken());
    this->validate();
}

void ResourceCache::forceProcessReturnedResources() {
    ASSERT_SINGLE_OWNER
    this->processReturnedResources();
}

bool ResourceCache::returnResource(Resource* resource) {
    SkASSERT(resource && resource->cache() == this);
    SkASSERT(!resource->inReturnQueue() && resource->hasReturnQueueRef());

    Resource* oldHeadPtr = fReturnQueue.load(std::memory_order_relaxed);
    if (oldHeadPtr == Sentinel::Get()) {
        return false;
    }

    if (resource->shouldDeleteASAP() == Resource::DeleteASAP::kNo &&
        resource->requiresPrepareForReturnToCache()) {
        struct TakeRefContext {
            SK_ONLY_STACK_ALLOCATABLE;
            Resource* resource;
            SkDEBUGCODE(bool takeRefActuallyCalled = false;)
        } ctx = {resource};
        bool takeRefCalled = resource->prepareForReturnToCache(
                [](void* ctx) {
                    auto* context = static_cast<TakeRefContext*>(ctx);
                    context->resource->initialUsageRef();
                    context->resource->unrefReturnQueue();
                    SkDEBUGCODE(context->takeRefActuallyCalled = true;)
                },
                &ctx);
        SkASSERT(takeRefCalled == ctx.takeRefActuallyCalled);
        if (takeRefCalled) {
            return true;
        }
    }

    do {
        oldHeadPtr = fReturnQueue.load(std::memory_order_acquire);
        if (oldHeadPtr == Sentinel::Get()) {
            resource->setNextInReturnQueue(nullptr);
            return false;
        } else {
            resource->setNextInReturnQueue(oldHeadPtr ? oldHeadPtr : Sentinel::Get());
        }
    } while (!fReturnQueue.compare_exchange_weak(
            oldHeadPtr, resource, std::memory_order_release, std::memory_order_relaxed));

    return true;
}

bool ResourceCache::processReturnedResources(Resource* queueHead) {
    SkASSERT(queueHead == nullptr || queueHead == Sentinel::Get());
    Resource* oldQueue = fReturnQueue.exchange(queueHead, std::memory_order_acq_rel);
    SkASSERT(oldQueue != Sentinel::Get() || queueHead == Sentinel::Get());

    int returnCount = 0;
    while (oldQueue && oldQueue != Sentinel::Get()) {
        returnCount++;
        oldQueue = this->processReturnedResource(oldQueue);
    }

    TRACE_EVENT_INSTANT1("skia.gpu.cache", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD, "count",
                         returnCount);
    return returnCount > 0;
}

Resource* ResourceCache::processReturnedResource(Resource* resource) {
    SkASSERT(!resource->wasDestroyed());
    SkASSERT(this->isInCache(resource));

    const auto [isReusable, isPurgeable, next] = resource->unrefReturnQueue();

    size_t oldSizeBeforeUpdate = resource->gpuMemorySize();
    resource->updateGpuMemorySize();
    size_t newSize = resource->gpuMemorySize();

    bool deleteASAP = (resource->shouldDeleteASAP() == Resource::DeleteASAP::kYes);
    uint64_t nowNs = 0;
    if (isPurgeable && !deleteASAP) {
        resource->updateAccessTime();
        nowNs = time_point_to_ns(resource->lastAccessTime());
    }

    WrapTokenCtx wctx{this, false};
    RsResourceCacheCounters c{};
    RsReturnedResourceResult res = skia_rs_graphite_core_cache_process_returned_resource(
            reinterpret_cast<size_t>(this),
            reinterpret_cast<size_t>(resource),
            isReusable,
            isPurgeable,
            newSize,
            deleteASAP,
            nowNs,
            [](void* vctx, size_t h, uint32_t newTok) {
                auto* ctx = static_cast<WrapTokenCtx*>(vctx);
                ctx->wrapped = true;
                ctx->cache->setResourceUseToken(reinterpret_cast<Resource*>(h), newTok);
            },
            &wctx,
            &c);
    if (wctx.wrapped) {
        fPurgeableQueue.sort();
    }

    if (res.shareable_reset_to_no) {
        resource->setShareable(Shareable::kNo);
    }
    if (res.added_to_map) {
        this->addToResourceMap(resource);
        if (res.budget_changed_to_yes) {
            resource->setBudgeted(Budgeted::kYes);
            GlobalResourceStats::RecordResourceBudgetChange(
                    resource->isProtected(), oldSizeBeforeUpdate, Budgeted::kYes);
        }
    }
    if (res.size_changed) {
        GlobalResourceStats::RecordResourceUpdatedSize(
                resource->isProtected(),
                newSize,
                oldSizeBeforeUpdate,
                resource->budgeted());
    }

    this->setResourceUseToken(resource, res.new_use_token);
    SYNC_CACHE_COUNTERS(c);

    SkASSERT(this->inNonpurgeableArray(resource));
    if (!isPurgeable) {
        this->validate();
        return next;
    }

    this->removeFromNonpurgeableArray(resource);

    if (res.purged_immediately) {
        TRACE_EVENT_INSTANT1("skia.gpu.cache", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD, "size",
                             resource->gpuMemorySize());
        this->removeFromResourceMap(resource);
        GlobalResourceStats::RecordPurgeResource(resource->isProtected(),
                                                 resource->gpuMemorySize());
        resource->unrefCache();
    } else if (res.moved_to_purgeable) {
        fPurgeableQueue.insert(resource);
        GlobalResourceStats::RecordResourcePurgeable(resource->isProtected(),
                                                     resource->gpuMemorySize());
    }

    this->validate();
    return next;
}

void ResourceCache::addToResourceMap(Resource* resource) {
    SkASSERT(this->isInCache(resource));
    SkASSERT(!resource->isAvailableForReuse());
    SkASSERT(!fResourceMap.has(resource, resource->key()));
    fResourceMap.insert(resource->key(), resource);
    resource->setAvailableForReuse(true);
}

void ResourceCache::removeFromResourceMap(Resource* resource) {
    SkASSERT(this->isInCache(resource));
    SkASSERT(resource->isAvailableForReuse());
    SkASSERT(fResourceMap.has(resource, resource->key()));
    fResourceMap.remove(resource->key(), resource);
    resource->setAvailableForReuse(false);
}

void ResourceCache::addToNonpurgeableArray(Resource* resource) {
    SkASSERT(!this->inNonpurgeableArray(resource));
    int index = fNonpurgeableResources.size();
    *fNonpurgeableResources.append() = resource;
    *resource->accessCacheIndex() = index;
}

void ResourceCache::removeFromNonpurgeableArray(Resource* resource) {
    SkASSERT(this->inNonpurgeableArray(resource));
    int* index = resource->accessCacheIndex();
    Resource* tail = *(SK_UNSAFE_TODO(fNonpurgeableResources.end() - 1));
    SkASSERT(fNonpurgeableResources[*index] == resource);
    fNonpurgeableResources[*index] = tail;
    *tail->accessCacheIndex() = *index;
    fNonpurgeableResources.pop_back();
    *index = -1;
}

void ResourceCache::removeFromPurgeableQueue(Resource* resource) {
    SkASSERT(this->inPurgeableQueue(resource));
    fPurgeableQueue.remove(resource);
    fPurgeableBytes -= resource->gpuMemorySize();
    GlobalResourceStats::RecordResourceNonpurgeable(resource->isProtected(),
                                                    resource->gpuMemorySize());
    *resource->accessCacheIndex() = -1;
}

bool ResourceCache::inPurgeableQueue(const Resource* resource) const {
    return skia_rs_graphite_core_cache_in_purgeable(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(resource));
}

#if defined(SK_DEBUG)
bool ResourceCache::inNonpurgeableArray(const Resource* resource) const {
    int index = *resource->accessCacheIndex();
    return index >= 0 && index < fNonpurgeableResources.size() &&
           fNonpurgeableResources[index] == resource;
}

bool ResourceCache::isInCache(const Resource* resource) const {
    if (this->inPurgeableQueue(resource) || this->inNonpurgeableArray(resource)) {
        SkASSERT(resource->cache() == this);
        SkASSERT(resource->hasCacheRef());
        return true;
    }
    SkASSERT(*resource->accessCacheIndex() == -1);
    return false;
}
#endif

void ResourceCache::purgeResource(Resource* resource) {
    SkASSERT(resource->isPurgeable());

    TRACE_EVENT_INSTANT1("skia.gpu.cache", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD, "size",
                         resource->gpuMemorySize());

    RsPurgedResourceInfo info{};
    RsResourceCacheCounters c{};
    if (resource->shouldDeleteASAP() == Resource::DeleteASAP::kNo) {
        skia_rs_graphite_core_cache_purge_single_purgeable(
                reinterpret_cast<size_t>(this),
                reinterpret_cast<size_t>(resource),
                &info,
                &c);
        this->removeFromPurgeableQueue(resource);
        SYNC_CACHE_COUNTERS(c);
    }

    this->removeFromResourceMap(resource);
    GlobalResourceStats::RecordPurgeResource(resource->isProtected(), resource->gpuMemorySize());
    resource->unrefCache();
}

void ResourceCache::purgeAsNeeded() {
    ASSERT_SINGLE_OWNER

    if (skia_rs_graphite_core_cache_overbudget(reinterpret_cast<size_t>(this)) && fProxyCache) {
        fProxyCache->freeUniquelyHeld();
        this->processReturnedResources();
    }

    struct PurgeCtx {
        ResourceCache* cache;
    } ctx{this};

    RsResourceCacheCounters c{};
    skia_rs_graphite_core_cache_purge_as_needed(
            reinterpret_cast<size_t>(this),
            [](void* vctx, RsPurgedResourceInfo info) {
                ResourceCache* self = static_cast<PurgeCtx*>(vctx)->cache;
                Resource* r = reinterpret_cast<Resource*>(info.handle);
                TRACE_EVENT_INSTANT1("skia.gpu.cache", "purgeResource", TRACE_EVENT_SCOPE_THREAD,
                                     "size", r->gpuMemorySize());
                self->removeFromResourceMap(r);
                self->removeFromPurgeableQueue(r);
                GlobalResourceStats::RecordPurgeResource(r->isProtected(), r->gpuMemorySize());
                r->unrefCache();
            },
            &ctx,
            &c);
    SYNC_CACHE_COUNTERS(c);

    this->validate();
}

void ResourceCache::purgeResourcesNotUsedSince(
        StdSteadyClock::time_point purgeTime,
        std::optional<StdSteadyClock::time_point> quitPurgingTime) {
    ASSERT_SINGLE_OWNER
    this->purgeResources(&purgeTime, quitPurgingTime);
}

void ResourceCache::purgeResources() {
    ASSERT_SINGLE_OWNER
    this->purgeResources(/*purgeTime=*/nullptr, /*quitPurgingTime=*/std::nullopt);
}

void ResourceCache::purgeResources(const StdSteadyClock::time_point* purgeTime,
                                   std::optional<StdSteadyClock::time_point> quitPurgingTime) {
    TRACE_EVENT0("skia.gpu.cache", TRACE_FUNC);
    if (fProxyCache) {
        fProxyCache->purgeProxiesNotUsedSince(purgeTime, quitPurgingTime);
    }
    this->processReturnedResources();

    auto time_remains_before_stop_time = [&]() {
        return !quitPurgingTime.has_value() ||
               skgpu::StdSteadyClock::now() < quitPurgingTime.value();
    };

    if (fPurgeableQueue.count() && purgeTime &&
        fPurgeableQueue.peek()->lastAccessTime() >= *purgeTime) {
        return;
    }
    if (!time_remains_before_stop_time()) {
        return;
    }

    size_t n = skia_rs_graphite_core_cache_sorted_purgeable(
            reinterpret_cast<size_t>(this), nullptr, 0);
    std::vector<size_t> sortedHandles(n);
    if (n > 0) {
        skia_rs_graphite_core_cache_sorted_purgeable(
                reinterpret_cast<size_t>(this), sortedHandles.data(), n);
    }
    fPurgeableQueue.sort();

    SkTDArray<Resource*> resourcesToPurge;
    for (size_t h : sortedHandles) {
        Resource* resource = reinterpret_cast<Resource*>(h);
        const skgpu::StdSteadyClock::time_point resourceTime = resource->lastAccessTime();
        if (purgeTime && resourceTime >= *purgeTime) {
            break;
        }
        SkASSERT(resource->isPurgeable());
        *resourcesToPurge.append() = resource;
    }

    for (int i = 0; i < resourcesToPurge.size(); ++i) {
        this->purgeResource(resourcesToPurge[i]);
        if (!time_remains_before_stop_time()) {
            break;
        }
    }

    this->purgeAsNeeded();
}

uint32_t ResourceCache::getNextUseToken() {
    if (fUseToken == kMaxUseToken) {
        fUseToken = 0;
    }
    return fUseToken++;
}

void ResourceCache::setResourceUseToken(Resource* resource, uint32_t token) {
    if (resource->gpuMemorySize() == 0) {
        token = kMaxUseToken;
    }
    resource->setLastUseToken(token);
}

void ResourceCache::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    ASSERT_SINGLE_OWNER
    for (int i = 0; i < fNonpurgeableResources.size(); ++i) {
        fNonpurgeableResources[i]->dumpMemoryStatistics(traceMemoryDump, false);
    }
    for (int i = 0; i < fPurgeableQueue.count(); ++i) {
        fPurgeableQueue.at(i)->dumpMemoryStatistics(traceMemoryDump, true);
    }
}

void ResourceCache::setMaxBudget(size_t bytes) {
    RsResourceCacheCounters c{};
    skia_rs_graphite_core_cache_set_max_budget(reinterpret_cast<size_t>(this), bytes, &c);
    SYNC_CACHE_COUNTERS(c);
    this->processReturnedResources();
    this->purgeAsNeeded();
}

#if defined(SK_DEBUG)
void ResourceCache::validate() const {}
#endif

#if defined(GPU_TEST_UTILS)
int ResourceCache::numFindableResources() const {
    RsResourceCacheCounters c{};
    skia_rs_graphite_core_cache_counters(reinterpret_cast<size_t>(this), &c);
    return static_cast<int>(c.findable_count);
}

Resource* ResourceCache::topOfPurgeableQueue() {
    size_t top = skia_rs_graphite_core_cache_top_of_purgeable(reinterpret_cast<size_t>(this));
    return top ? reinterpret_cast<Resource*>(top) : nullptr;
}

void ResourceCache::visitTextures(
        const std::function<void(const Texture*, bool purgeable)>& func) const {
    for (int i = 0; i < fNonpurgeableResources.size(); ++i) {
        if (const Texture* tex = fNonpurgeableResources[i]->asTexture()) {
            func(tex, /* purgeable= */ false);
        }
    }
    for (int i = 0; i < fPurgeableQueue.count(); ++i) {
        if (const Texture* tex = fPurgeableQueue.at(i)->asTexture()) {
            func(tex, /* purgeable= */ true);
        }
    }
}
#endif

// ============================================================================
// 2. ScratchResourceManager (`src/gpu/graphite/ScratchResourceManager.cpp`)
// ============================================================================

#if defined(SK_DEBUG)
bool ProxyReadCountMap::hasPendingReads() const {
    bool hasPendingReads = false;
    fCounts.foreach([&hasPendingReads](const TextureProxy*, int proxyReadCount) {
        hasPendingReads |= (proxyReadCount > 0);
    });
    return hasPendingReads;
}
#endif

ScratchResourceManager::ScratchResourceManager(ResourceProvider* resourceProvider,
                                               std::unique_ptr<ProxyReadCountMap> proxyCounts)
        : fResourceProvider(resourceProvider)
        , fProxyReadCounts(std::move(proxyCounts)) {
    SkASSERT(resourceProvider);
    SkASSERT(fProxyReadCounts);
    skia_rs_graphite_core_scratch_create(reinterpret_cast<size_t>(this));
}

ScratchResourceManager::~ScratchResourceManager() {
    SkASSERT(fUnavailable.empty());
    SkASSERT(!fProxyReadCounts->hasPendingReads());
    skia_rs_graphite_core_scratch_destroy(reinterpret_cast<size_t>(this));
}

sk_sp<Texture> ScratchResourceManager::getScratchTexture(SkISize dimensions,
                                                         const TextureInfo& info,
                                                         std::string_view label) {
    sk_sp<Texture> scratchTexture =
            fResourceProvider->findOrCreateScratchTexture(dimensions, info, label, fUnavailable);
    SkASSERT(!fUnavailable.contains(scratchTexture.get()));
    fUnavailable.add(scratchTexture.get());
    skia_rs_graphite_core_scratch_mark_unavailable(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(scratchTexture.get()));
    return scratchTexture;
}

void ScratchResourceManager::returnTexture(sk_sp<Texture> texture) {
    SkASSERT(fUnavailable.contains(texture.get()));
    fUnavailable.remove(texture.get());
    skia_rs_graphite_core_scratch_return_texture(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(texture.get()));
}

void ScratchResourceManager::pushScope() {
    fListenerStack.push_back(nullptr);
    skia_rs_graphite_core_scratch_push_scope(reinterpret_cast<size_t>(this));
}

void ScratchResourceManager::popScope() {
    SkASSERT(!fListenerStack.empty());
    int n = 0;
    while (fListenerStack.fromBack(n)) {
        n++;
    }
    SkASSERT(n < fListenerStack.size() && fListenerStack.fromBack(n) == nullptr);
    fListenerStack.pop_back_n(n + 1);
    skia_rs_graphite_core_scratch_pop_scope(reinterpret_cast<size_t>(this));
}

void ScratchResourceManager::notifyResourcesConsumed() {
    SkASSERT(!fListenerStack.empty());
    size_t count = skia_rs_graphite_core_scratch_peek_scope_listeners(
            reinterpret_cast<size_t>(this), nullptr, 0);
    std::vector<size_t> listeners(count);
    if (count > 0) {
        skia_rs_graphite_core_scratch_peek_scope_listeners(
                reinterpret_cast<size_t>(this), listeners.data(), count);
    }
    for (size_t h : listeners) {
        reinterpret_cast<PendingUseListener*>(h)->onUseCompleted(this);
    }
    if (count > 0) {
        skia_rs_graphite_core_scratch_pop_consumed_listeners(reinterpret_cast<size_t>(this), count);
        fListenerStack.pop_back_n(static_cast<int>(count));
    }
}

void ScratchResourceManager::markResourceInUse(PendingUseListener* listener) {
    SkASSERT(!fListenerStack.empty());
    fListenerStack.push_back(listener);
    skia_rs_graphite_core_scratch_mark_in_use(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(listener));
}

// ============================================================================
// 3. ProxyCache (`src/gpu/graphite/ProxyCache.cpp`)
// ============================================================================

namespace {

void make_bitmap_key(skgpu::UniqueKey* key, const SkBitmap& bm) {
    SkASSERT(key);
    SkIPoint origin = bm.pixelRefOrigin();
    static const skgpu::UniqueKey::Domain kProxyCacheDomain = skgpu::UniqueKey::GenerateDomain();
    uint32_t words[5]{};
    skia_rs_graphite_core_proxy_make_bitmap_key_words(
            bm.pixelRef()->getGenerationID(), origin.x(), origin.y(), bm.width(), bm.height(),
            words);
    skgpu::UniqueKey::Builder builder(key, kProxyCacheDomain, 5, "ProxyCache");
    for (int i = 0; i < 5; ++i) {
        builder[i] = words[i];
    }
}

sk_sp<SkIDChangeListener> make_unique_key_invalidation_listener(const skgpu::UniqueKey& key,
                                                                uint32_t recorderID) {
    class Listener : public SkIDChangeListener {
    public:
        Listener(const skgpu::UniqueKey& key, uint32_t recorderUniqueID)
                : fMsg(key, recorderUniqueID) {}

        void changed() override {
            SkMessageBus<skgpu::UniqueKeyInvalidatedMsg_Graphite, uint32_t>::Post(fMsg);
        }

    private:
        skgpu::UniqueKeyInvalidatedMsg_Graphite fMsg;
    };

    return sk_make_sp<Listener>(key, recorderID);
}

}  // anonymous namespace

ProxyCache::ProxyCache(uint32_t recorderID) : fInvalidUniqueKeyInbox(recorderID) {
    SkASSERT(recorderID != SK_InvalidGenID);
}

ProxyCache::~ProxyCache() {}

uint32_t ProxyCache::UniqueKeyHash::operator()(const UniqueKey& key) const { return key.hash(); }

template <typename CreateEntryFn>
sk_sp<TextureProxy> ProxyCache::findOrCreateCacheEntry(const UniqueKey& key,
                                                       std::string_view label,
                                                       CreateEntryFn fn) {
    this->processInvalidKeyMsgs();

    if (CacheEntry* cached = fCache.find(key)) {
        SkASSERT(cached->fProxy);
        if (Resource* resource = cached->fProxy->texture()) {
            resource->updateAccessTime();
        }
        return cached->fProxy;
    }

    CacheEntry newEntry = fn(label.empty() ? key.tag() : label);
    if (newEntry.fProxy) {
        fCache.set(key, newEntry);
    }
    return newEntry.fProxy;
}

sk_sp<TextureProxy> ProxyCache::findOrCreateCachedProxy(Recorder* recorder,
                                                        const SkBitmap& bitmap,
                                                        std::string_view label) {
    skgpu::UniqueKey key;
    make_bitmap_key(&key, bitmap);
    return this->findOrCreateCachedProxy(
            recorder,
            key,
            &bitmap,
            [](const void* context) { return *static_cast<const SkBitmap*>(context); },
            label);
}

sk_sp<TextureProxy> ProxyCache::findOrCreateCachedProxy(Recorder* recorder,
                                                        const UniqueKey& key,
                                                        GeneratorContext context,
                                                        BitmapGeneratorFn generator,
                                                        std::string_view label) {
    return this->findOrCreateCacheEntry(key, label, [&](std::string_view finalLabel) {
        SkBitmap bitmap = generator(context);
        if (bitmap.empty()) {
            return CacheEntry{};
        }

        auto view = MakeBitmapProxyView(recorder, bitmap, /*mipmapData=*/nullptr, Mipmapped::kNo,
                                        Budgeted::kYes, finalLabel);
        if (!view) {
            return CacheEntry{};
        }
        sk_sp<SkIDChangeListener> listener = nullptr;
        if (skia_rs_graphite_core_proxy_should_add_listener(bitmap.pixelRef()->unique())) {
            listener = make_unique_key_invalidation_listener(key, recorder->priv().uniqueID());
            bitmap.pixelRef()->addGenIDChangeListener(listener);
        }

        return CacheEntry{view.refProxy(), std::move(listener)};
    });
}

sk_sp<TextureProxy> ProxyCache::findOrCreateCachedProxy(Recorder* recorder,
                                                        const UniqueKey& key,
                                                        GeneratorContext context,
                                                        GPUGeneratorFn fn,
                                                        std::string_view label) {
    return this->findOrCreateCacheEntry(key, label, [&](std::string_view /*finalLabel*/) {
        sk_sp<Image> textureImage = fn(recorder, context);
        if (!textureImage) {
            return CacheEntry{};
        }

        textureImage->textureProxyView().proxy()->instantiate(recorder->priv().resourceProvider());
        textureImage->notifyInUse(recorder, /*drawContext=*/nullptr);

        return CacheEntry{textureImage->textureProxyView().refProxy(), /*listener=*/nullptr};
    });
}

void ProxyCache::purgeAll() {
    fCache.foreach([](const skgpu::UniqueKey&, const CacheEntry* entry) {
        if (entry->fListener) {
            entry->fListener->markShouldDeregister();
        }
    });
    fCache.reset();
}

void ProxyCache::processInvalidKeyMsgs() {
    TArray<skgpu::UniqueKeyInvalidatedMsg_Graphite> invalidKeyMsgs;
    fInvalidUniqueKeyInbox.poll(&invalidKeyMsgs);

    if (!invalidKeyMsgs.empty()) {
        for (int i = 0; i < invalidKeyMsgs.size(); ++i) {
            if (fCache.find(invalidKeyMsgs[i].key())) {
                fCache.remove(invalidKeyMsgs[i].key());
            }
        }
    }
}

void ProxyCache::removeEntriesAndListeners(
        SkSpan<const UniqueKey> toRemove,
        std::optional<StdSteadyClock::time_point> quitPurgingTime) {
    auto time_remains_before_stop_time = [&]() {
        return !quitPurgingTime.has_value() ||
               skgpu::StdSteadyClock::now() < quitPurgingTime.value();
    };

    for (const UniqueKey& k : toRemove) {
        CacheEntry* e = fCache.find(k);
        if (e->fListener) {
            e->fListener->markShouldDeregister();
        }
        fCache.remove(k);
        if (!time_remains_before_stop_time()) {
            return;
        }
    }
}

void ProxyCache::freeUniquelyHeld() {
    this->processInvalidKeyMsgs();

    skia_private::TArray<skgpu::UniqueKey> toRemove;
    fCache.foreach([&](const skgpu::UniqueKey& key, const CacheEntry* entry) {
        SkASSERT(entry->fProxy);
        if (entry->fProxy->unique()) {
            toRemove.push_back(key);
        }
    });

    this->removeEntriesAndListeners(toRemove);
}

void ProxyCache::purgeProxiesNotUsedSince(
        const skgpu::StdSteadyClock::time_point* purgeTime,
        std::optional<skgpu::StdSteadyClock::time_point> quitPurgingTime) {
    this->processInvalidKeyMsgs();

    const bool hasPurgeTime = (purgeTime != nullptr);
    const uint64_t purgeTimeNs = hasPurgeTime ? time_point_to_ns(*purgeTime) : 0;

    skia_private::TArray<skgpu::UniqueKey> toRemove;
    fCache.foreach([&](const skgpu::UniqueKey& key, const CacheEntry* entry) {
        SkASSERT(entry->fProxy);
        Resource* resource = entry->fProxy->texture();
        const uint64_t lastAccessNs =
                resource ? time_point_to_ns(resource->lastAccessTime()) : 0;
        if (skia_rs_graphite_core_proxy_should_purge(
                    resource != nullptr, lastAccessNs, hasPurgeTime, purgeTimeNs)) {
            toRemove.push_back(key);
        }
    });

    this->removeEntriesAndListeners(toRemove, quitPurgingTime);
}

#if defined(GPU_TEST_UTILS)
int ProxyCache::numCached() const { return fCache.count(); }

sk_sp<TextureProxy> ProxyCache::find(const SkBitmap& bitmap) {
    skgpu::UniqueKey key;
    make_bitmap_key(&key, bitmap);
    if (CacheEntry* cached = fCache.find(key)) {
        SkASSERT(cached->fProxy);
        return cached->fProxy;
    }
    return nullptr;
}

void ProxyCache::forceProcessInvalidKeyMsgs() { this->processInvalidKeyMsgs(); }
void ProxyCache::forceFreeUniquelyHeld() { this->freeUniquelyHeld(); }
void ProxyCache::forcePurgeProxiesNotUsedSince(skgpu::StdSteadyClock::time_point purgeTime) {
    this->purgeProxiesNotUsedSince(&purgeTime);
}
#endif

}  // namespace skgpu::graphite
