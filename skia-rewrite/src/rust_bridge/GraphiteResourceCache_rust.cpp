/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-core` (ResourceCache, ScratchResourceManager, ProxyCache).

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
#include "src/rust_bridge/gen/skia_rs_graphite_core.h"

#include <chrono>
#include <cstddef>
#include <cstdint>

using namespace skia_private;

DECLARE_SKMESSAGEBUS_MESSAGE(skgpu::UniqueKeyInvalidatedMsg_Graphite, uint32_t, true)

static_assert(static_cast<uint8_t>(skgpu::graphite::Shareable::kNo) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::Shareable::kScratch) == 1 &&
              static_cast<uint8_t>(skgpu::graphite::Shareable::kYes) == 2);

namespace {

struct RsKeyView { const uint32_t* words = nullptr; size_t count = 0; };

static RsKeyView read_key_view(const skgpu::ResourceKey& key) {
    if (!key.isValid()) { return {}; }
    struct Accessor : public skgpu::ResourceKey {
        static const uint32_t* raw_words(const skgpu::ResourceKey& k) {
            return static_cast<const Accessor&>(k).data() - 2;
        }
    };
    return {Accessor::raw_words(key), key.size() / sizeof(uint32_t)};
}

static inline uint64_t time_point_to_ns(skgpu::StdSteadyClock::time_point tp) {
    auto d = std::chrono::duration_cast<std::chrono::nanoseconds>(tp.time_since_epoch()).count();
    return d > 0 ? static_cast<uint64_t>(d) : 0;
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// 1. ResourceCache
// ============================================================================

#undef ASSERT_SINGLE_OWNER
#define ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)

namespace {

static constexpr uint32_t kMaxUseToken = 0xFFFFFFFF;

class Sentinel : public Resource {
public:
    static Resource* Get() { static SkNoDestructor<Sentinel> kSentinel{}; return kSentinel.get(); }
private:
    template <typename T> friend class ::SkNoDestructor;
    Sentinel() : Resource(nullptr, Ownership::kOwned, 0) {}
    const char* getResourceType() const override { return "Sentinel"; }
    void freeGpuData() override {}
};

struct WrapTokenCtx { ResourceCache* cache; bool wrapped = false; };

}  // anonymous namespace

#define SYNC_CACHE_COUNTERS(c) do { fMaxBytes = (c).max_bytes; fBudgetedBytes = (c).budgeted_bytes; \
    fPurgeableBytes = (c).purgeable_bytes; fUseToken = (c).use_token; } while (0)

sk_sp<ResourceCache> ResourceCache::Make(SingleOwner* so, uint32_t recorderID, size_t maxBytes) {
    return sk_sp<ResourceCache>(new ResourceCache(so, recorderID, maxBytes));
}

ResourceCache::ResourceCache(SingleOwner* singleOwner, uint32_t recorderID, size_t maxBytes)
        : fMaxBytes(maxBytes), fSingleOwner(singleOwner) {
    skia_rs_graphite_core_cache_create(reinterpret_cast<size_t>(this), maxBytes);
    if (recorderID != SK_InvalidGenID) { fProxyCache = std::make_unique<ProxyCache>(recorderID); }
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
    if (fProxyCache) { fProxyCache->purgeAll(); }
    ResourceCacheCounters c = skia_rs_graphite_core_cache_shutdown(
            reinterpret_cast<size_t>(this),
            [](void* vctx, FfiPurgedResourceInfo info) {
                auto* self = static_cast<ResourceCache*>(vctx);
                auto* r = reinterpret_cast<Resource*>(info.handle);
                SkASSERT(!r->wasDestroyed());
                if (info.was_in_purgeable_queue) { self->removeFromPurgeableQueue(r); }
                else { self->removeFromNonpurgeableArray(r); }
                if (r->isAvailableForReuse()) { self->removeFromResourceMap(r); }
                if (info.was_unbudgeted) {
                    GlobalResourceStats::RecordResourceBudgetChange(r->isProtected(), r->gpuMemorySize(), Budgeted::kYes);
                }
                GlobalResourceStats::RecordPurgeResource(r->isProtected(), r->gpuMemorySize());
                r->unrefCache();
            }, this);
    SYNC_CACHE_COUNTERS(c);
    GlobalResourceStats::TraceStatsSummary();
    TRACE_EVENT_INSTANT0("skia.gpu.cache", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD);
}

void ResourceCache::insertResource(Resource* resource, const GraphiteResourceKey& key,
                                   Budgeted budgeted, Shareable shareable) {
    ASSERT_SINGLE_OWNER
    SkASSERT(resource && key.isValid() && (shareable == Shareable::kNo || budgeted == Budgeted::kYes));
    SkASSERT(!this->isInCache(resource) && !resource->wasDestroyed() && !resource->isPurgeable() &&
             !resource->key().isValid() && resource->ownership() == Ownership::kOwned);

    resource->updateGpuMemorySize();
    if (resource->gpuMemorySize() > 0) { this->processReturnedResources(); }
    resource->registerWithCache(sk_ref_sp(this), key, budgeted, shareable);
    resource->updateAccessTime();

    RsKeyView kv = read_key_view(key);
    WrapTokenCtx wctx{this, false};
    ResourceCacheCounters c{};
    uint32_t token = skia_rs_graphite_core_cache_insert_resource(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(resource), kv.words, kv.count,
            resource->gpuMemorySize(), resource->isProtected() == Protected::kYes, budgeted == Budgeted::kYes,
            static_cast<uint8_t>(shareable), time_point_to_ns(resource->lastAccessTime()),
            [](void* vctx, size_t h, uint32_t t) {
                auto* ctx = static_cast<WrapTokenCtx*>(vctx);
                ctx->wrapped = true;
                ctx->cache->setResourceUseToken(reinterpret_cast<Resource*>(h), t);
            }, &wctx, &c);
    if (wctx.wrapped) { fPurgeableQueue.sort(); }
    this->setResourceUseToken(resource, token);
    this->addToNonpurgeableArray(resource);
    SkDEBUGCODE(fCount++;)
    if (resource->shareable() != Shareable::kNo) { this->addToResourceMap(resource); }
    SYNC_CACHE_COUNTERS(c);
    GlobalResourceStats::RecordNewResource(resource->isProtected(), resource->gpuMemorySize(), resource->budgeted());
    this->purgeAsNeeded();
}

Resource* ResourceCache::findAndRefResource(const GraphiteResourceKey& key, Budgeted budgeted,
                                            Shareable shareable, std::string_view label,
                                            const ScratchResourceSet* unavailable) {
    ASSERT_SINGLE_OWNER
    SkASSERT(key.isValid() && (shareable == Shareable::kNo || budgeted == Budgeted::kYes) &&
             (shareable != Shareable::kScratch || SkToBool(unavailable)));

    RsKeyView kv = read_key_view(key);
    STArray<8, size_t> unavailVec;
    if (unavailable && !unavailable->empty()) {
        unavailVec.reserve_exact(unavailable->count());
        unavailable->foreach([&](const Resource* r) { unavailVec.push_back(reinterpret_cast<size_t>(r)); });
    }

    auto tryFind = [&](ResourceCacheCounters* cOut, WrapTokenCtx* wctx) {
        return skia_rs_graphite_core_cache_find_and_ref_resource(
                reinterpret_cast<size_t>(this), kv.words, kv.count, budgeted == Budgeted::kYes,
                static_cast<uint8_t>(shareable), unavailVec.empty() ? nullptr : unavailVec.data(),
                unavailVec.size(), unavailable != nullptr,
                [](void* vctx, size_t h, uint32_t t) {
                    auto* ctx = static_cast<WrapTokenCtx*>(vctx);
                    ctx->wrapped = true;
                    ctx->cache->setResourceUseToken(reinterpret_cast<Resource*>(h), t);
                }, wctx, cOut);
    };

    ResourceCacheCounters c{};
    WrapTokenCtx wctx{this, false};
    FfiFindResourceResult res = tryFind(&c, &wctx);
    if (!res.found && this->processReturnedResources()) {
        wctx.wrapped = false;
        res = tryFind(&c, &wctx);
    }

    Resource* resource = nullptr;
    if (res.found) {
        resource = reinterpret_cast<Resource*>(res.handle);
        SkASSERT(resource->budgeted() == Budgeted::kYes && resource->key() == key);
        if (wctx.wrapped) { fPurgeableQueue.sort(); }
        if (shareable == Shareable::kNo) {
            SkASSERT(resource->shareable() == Shareable::kNo);
            if (res.removed_from_map) { this->removeFromResourceMap(resource); }
            if (res.budget_changed_to_no) {
                resource->setBudgeted(Budgeted::kNo);
                GlobalResourceStats::RecordResourceBudgetChange(resource->isProtected(), resource->gpuMemorySize(), Budgeted::kNo);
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
    SkASSERT(resource && this->isInCache(resource));
    if (this->inPurgeableQueue(resource)) {
        this->removeFromPurgeableQueue(resource);
        this->addToNonpurgeableArray(resource);
    }
    resource->initialUsageRef();
    this->setResourceUseToken(resource, this->getNextUseToken());
    this->validate();
}

void ResourceCache::forceProcessReturnedResources() { ASSERT_SINGLE_OWNER; this->processReturnedResources(); }

bool ResourceCache::returnResource(Resource* resource) {
    SkASSERT(resource && resource->cache() == this && !resource->inReturnQueue() && resource->hasReturnQueueRef());
    Resource* oldHead = fReturnQueue.load(std::memory_order_relaxed);
    if (oldHead == Sentinel::Get()) { return false; }

    if (resource->shouldDeleteASAP() == Resource::DeleteASAP::kNo && resource->requiresPrepareForReturnToCache()) {
        struct Ctx { SK_ONLY_STACK_ALLOCATABLE; Resource* r; SkDEBUGCODE(bool called = false;) } ctx = {resource};
        bool taken = resource->prepareForReturnToCache([](void* c) {
            auto* x = static_cast<Ctx*>(c);
            x->r->initialUsageRef();
            x->r->unrefReturnQueue();
            SkDEBUGCODE(x->called = true;)
        }, &ctx);
        SkASSERT(taken == ctx.called);
        if (taken) { return true; }
    }

    do {
        oldHead = fReturnQueue.load(std::memory_order_acquire);
        if (oldHead == Sentinel::Get()) { resource->setNextInReturnQueue(nullptr); return false; }
        resource->setNextInReturnQueue(oldHead ? oldHead : Sentinel::Get());
    } while (!fReturnQueue.compare_exchange_weak(oldHead, resource, std::memory_order_release, std::memory_order_relaxed));
    return true;
}

bool ResourceCache::processReturnedResources(Resource* queueHead) {
    SkASSERT(queueHead == nullptr || queueHead == Sentinel::Get());
    Resource* oldQueue = fReturnQueue.exchange(queueHead, std::memory_order_acq_rel);
    SkASSERT(oldQueue != Sentinel::Get() || queueHead == Sentinel::Get());
    int count = 0;
    while (oldQueue && oldQueue != Sentinel::Get()) {
        count++;
        oldQueue = this->processReturnedResource(oldQueue);
    }
    TRACE_EVENT_INSTANT1("skia.gpu.cache", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD, "count", count);
    return count > 0;
}

Resource* ResourceCache::processReturnedResource(Resource* resource) {
    SkASSERT(!resource->wasDestroyed() && this->isInCache(resource));
    const auto [isReusable, isPurgeable, next] = resource->unrefReturnQueue();
    size_t oldSize = resource->gpuMemorySize();
    resource->updateGpuMemorySize();
    size_t newSize = resource->gpuMemorySize();
    bool deleteASAP = (resource->shouldDeleteASAP() == Resource::DeleteASAP::kYes);
    uint64_t nowNs = 0;
    if (isPurgeable && !deleteASAP) {
        resource->updateAccessTime();
        nowNs = time_point_to_ns(resource->lastAccessTime());
    }

    WrapTokenCtx wctx{this, false};
    ResourceCacheCounters c{};
    FfiReturnedResourceResult res = skia_rs_graphite_core_cache_process_returned_resource(
            reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(resource), isReusable,
            isPurgeable, newSize, deleteASAP, nowNs,
            [](void* vctx, size_t h, uint32_t t) {
                auto* ctx = static_cast<WrapTokenCtx*>(vctx);
                ctx->wrapped = true;
                ctx->cache->setResourceUseToken(reinterpret_cast<Resource*>(h), t);
            }, &wctx, &c);
    if (wctx.wrapped) { fPurgeableQueue.sort(); }
    if (res.shareable_reset_to_no) { resource->setShareable(Shareable::kNo); }
    if (res.added_to_map) {
        this->addToResourceMap(resource);
        if (res.budget_changed_to_yes) {
            resource->setBudgeted(Budgeted::kYes);
            GlobalResourceStats::RecordResourceBudgetChange(resource->isProtected(), oldSize, Budgeted::kYes);
        }
    }
    if (res.size_changed) {
        GlobalResourceStats::RecordResourceUpdatedSize(resource->isProtected(), newSize, oldSize, resource->budgeted());
    }
    this->setResourceUseToken(resource, res.new_use_token);
    SYNC_CACHE_COUNTERS(c);

    SkASSERT(this->inNonpurgeableArray(resource));
    if (!isPurgeable) { this->validate(); return next; }
    this->removeFromNonpurgeableArray(resource);
    if (res.purged_immediately) {
        TRACE_EVENT_INSTANT1("skia.gpu.cache", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD, "size", resource->gpuMemorySize());
        this->removeFromResourceMap(resource);
        GlobalResourceStats::RecordPurgeResource(resource->isProtected(), resource->gpuMemorySize());
        resource->unrefCache();
    } else if (res.moved_to_purgeable) {
        fPurgeableQueue.insert(resource);
        GlobalResourceStats::RecordResourcePurgeable(resource->isProtected(), resource->gpuMemorySize());
    }
    this->validate();
    return next;
}

void ResourceCache::addToResourceMap(Resource* r) {
    SkASSERT(this->isInCache(r) && !r->isAvailableForReuse() && !fResourceMap.has(r, r->key()));
    fResourceMap.insert(r->key(), r);
    r->setAvailableForReuse(true);
}

void ResourceCache::removeFromResourceMap(Resource* r) {
    SkASSERT(this->isInCache(r) && r->isAvailableForReuse() && fResourceMap.has(r, r->key()));
    fResourceMap.remove(r->key(), r);
    r->setAvailableForReuse(false);
}

void ResourceCache::addToNonpurgeableArray(Resource* r) {
    SkASSERT(!this->inNonpurgeableArray(r));
    int index = fNonpurgeableResources.size();
    *fNonpurgeableResources.append() = r;
    *r->accessCacheIndex() = index;
}

void ResourceCache::removeFromNonpurgeableArray(Resource* r) {
    SkASSERT(this->inNonpurgeableArray(r));
    int* idx = r->accessCacheIndex();
    Resource* tail = *(SK_UNSAFE_TODO(fNonpurgeableResources.end() - 1));
    SkASSERT(fNonpurgeableResources[*idx] == r);
    fNonpurgeableResources[*idx] = tail;
    *tail->accessCacheIndex() = *idx;
    fNonpurgeableResources.pop_back();
    *idx = -1;
}

void ResourceCache::removeFromPurgeableQueue(Resource* r) {
    SkASSERT(this->inPurgeableQueue(r));
    fPurgeableQueue.remove(r);
    fPurgeableBytes -= r->gpuMemorySize();
    GlobalResourceStats::RecordResourceNonpurgeable(r->isProtected(), r->gpuMemorySize());
    *r->accessCacheIndex() = -1;
}

bool ResourceCache::inPurgeableQueue(const Resource* r) const {
    return skia_rs_graphite_core_cache_in_purgeable(reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(r));
}

#if defined(SK_DEBUG)
bool ResourceCache::inNonpurgeableArray(const Resource* r) const {
    int i = *r->accessCacheIndex();
    return i >= 0 && i < fNonpurgeableResources.size() && fNonpurgeableResources[i] == r;
}
bool ResourceCache::isInCache(const Resource* r) const {
    if (this->inPurgeableQueue(r) || this->inNonpurgeableArray(r)) {
        SkASSERT(r->cache() == this && r->hasCacheRef());
        return true;
    }
    SkASSERT(*r->accessCacheIndex() == -1);
    return false;
}
#endif

void ResourceCache::purgeResource(Resource* r) {
    SkASSERT(r->isPurgeable());
    TRACE_EVENT_INSTANT1("skia.gpu.cache", TRACE_FUNC, TRACE_EVENT_SCOPE_THREAD, "size", r->gpuMemorySize());
    if (r->shouldDeleteASAP() == Resource::DeleteASAP::kNo) {
        FfiPurgedResourceInfo info{};
        ResourceCacheCounters c{};
        skia_rs_graphite_core_cache_purge_single_purgeable(
                reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(r), &info, &c);
        this->removeFromPurgeableQueue(r);
        SYNC_CACHE_COUNTERS(c);
    }
    this->removeFromResourceMap(r);
    GlobalResourceStats::RecordPurgeResource(r->isProtected(), r->gpuMemorySize());
    r->unrefCache();
}

void ResourceCache::purgeAsNeeded() {
    ASSERT_SINGLE_OWNER
    if (fBudgetedBytes <= fMaxBytes) {
        this->validate();
        return;
    }
    if (fProxyCache) {
        fProxyCache->freeUniquelyHeld();
        this->processReturnedResources();
        if (fBudgetedBytes <= fMaxBytes) {
            this->validate();
            return;
        }
    }
    ResourceCacheCounters c = skia_rs_graphite_core_cache_purge_as_needed(
            reinterpret_cast<size_t>(this),
            [](void* vctx, FfiPurgedResourceInfo info) {
                auto* self = static_cast<ResourceCache*>(vctx);
                auto* r = reinterpret_cast<Resource*>(info.handle);
                TRACE_EVENT_INSTANT1("skia.gpu.cache", "purgeResource", TRACE_EVENT_SCOPE_THREAD, "size", r->gpuMemorySize());
                self->removeFromResourceMap(r);
                self->removeFromPurgeableQueue(r);
                GlobalResourceStats::RecordPurgeResource(r->isProtected(), r->gpuMemorySize());
                r->unrefCache();
            }, this);
    SYNC_CACHE_COUNTERS(c);
    this->validate();
}

void ResourceCache::purgeResourcesNotUsedSince(StdSteadyClock::time_point purgeTime,
                                               std::optional<StdSteadyClock::time_point> quitTime) {
    ASSERT_SINGLE_OWNER
    this->purgeResources(&purgeTime, quitTime);
}
void ResourceCache::purgeResources() { ASSERT_SINGLE_OWNER; this->purgeResources(nullptr, std::nullopt); }

void ResourceCache::purgeResources(const StdSteadyClock::time_point* purgeTime,
                                   std::optional<StdSteadyClock::time_point> quitTime) {
    TRACE_EVENT0("skia.gpu.cache", TRACE_FUNC);
    if (fProxyCache) { fProxyCache->purgeProxiesNotUsedSince(purgeTime, quitTime); }
    this->processReturnedResources();
    auto timeLeft = [&]() { return !quitTime.has_value() || StdSteadyClock::now() < *quitTime; };
    if ((fPurgeableQueue.count() && purgeTime && fPurgeableQueue.peek()->lastAccessTime() >= *purgeTime) || !timeLeft()) {
        return;
    }

    size_t n = skia_rs_graphite_core_cache_sorted_purgeable(reinterpret_cast<size_t>(this), nullptr, 0);
    STArray<32, size_t> handles;
    handles.resize(static_cast<int>(n));
    if (n > 0) { skia_rs_graphite_core_cache_sorted_purgeable(reinterpret_cast<size_t>(this), handles.data(), n); }
    fPurgeableQueue.sort();

    SkTDArray<Resource*> toPurge;
    for (size_t h : handles) {
        auto* r = reinterpret_cast<Resource*>(h);
        if (purgeTime && r->lastAccessTime() >= *purgeTime) { break; }
        SkASSERT(r->isPurgeable());
        *toPurge.append() = r;
    }
    for (Resource* r : toPurge) {
        this->purgeResource(r);
        if (!timeLeft()) { break; }
    }
    this->purgeAsNeeded();
}

uint32_t ResourceCache::getNextUseToken() {
    if (fUseToken == kMaxUseToken) { fUseToken = 0; }
    return fUseToken++;
}

void ResourceCache::setResourceUseToken(Resource* r, uint32_t token) {
    r->setLastUseToken(r->gpuMemorySize() == 0 ? kMaxUseToken : token);
}

void ResourceCache::dumpMemoryStatistics(SkTraceMemoryDump* dump) const {
    ASSERT_SINGLE_OWNER
    for (Resource* r : fNonpurgeableResources) { r->dumpMemoryStatistics(dump, false); }
    for (int i = 0; i < fPurgeableQueue.count(); ++i) { fPurgeableQueue.at(i)->dumpMemoryStatistics(dump, true); }
}

void ResourceCache::setMaxBudget(size_t bytes) {
    ResourceCacheCounters c = skia_rs_graphite_core_cache_set_max_budget(reinterpret_cast<size_t>(this), bytes);
    SYNC_CACHE_COUNTERS(c);
    this->processReturnedResources();
    this->purgeAsNeeded();
}

#if defined(SK_DEBUG)
void ResourceCache::validate() const {}
#endif

#if defined(GPU_TEST_UTILS)
int ResourceCache::numFindableResources() const {
    return static_cast<int>(skia_rs_graphite_core_cache_counters(reinterpret_cast<size_t>(this)).findable_count);
}
Resource* ResourceCache::topOfPurgeableQueue() {
    return reinterpret_cast<Resource*>(skia_rs_graphite_core_cache_top_of_purgeable(reinterpret_cast<size_t>(this)));
}
void ResourceCache::visitTextures(const std::function<void(const Texture*, bool)>& fn) const {
    for (Resource* r : fNonpurgeableResources) { if (const Texture* t = r->asTexture()) { fn(t, false); } }
    for (int i = 0; i < fPurgeableQueue.count(); ++i) {
        if (const Texture* t = fPurgeableQueue.at(i)->asTexture()) { fn(t, true); }
    }
}
#endif

// ============================================================================
// 2. ScratchResourceManager
// ============================================================================

#if defined(SK_DEBUG)
bool ProxyReadCountMap::hasPendingReads() const {
    bool has = false;
    fCounts.foreach([&has](const TextureProxy*, int n) { has |= (n > 0); });
    return has;
}
#endif

ScratchResourceManager::ScratchResourceManager(ResourceProvider* rp, std::unique_ptr<ProxyReadCountMap> counts)
        : fResourceProvider(rp), fProxyReadCounts(std::move(counts)) {
    SkASSERT(rp && fProxyReadCounts);
    skia_rs_graphite_core_scratch_create(reinterpret_cast<size_t>(this));
}

ScratchResourceManager::~ScratchResourceManager() {
    SkASSERT(fUnavailable.empty() && !fProxyReadCounts->hasPendingReads());
    skia_rs_graphite_core_scratch_destroy(reinterpret_cast<size_t>(this));
}

sk_sp<Texture> ScratchResourceManager::getScratchTexture(SkISize dims, const TextureInfo& info, std::string_view label) {
    sk_sp<Texture> tex = fResourceProvider->findOrCreateScratchTexture(dims, info, label, fUnavailable);
    SkASSERT(!fUnavailable.contains(tex.get()));
    fUnavailable.add(tex.get());
    skia_rs_graphite_core_scratch_mark_unavailable(reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(tex.get()));
    return tex;
}

void ScratchResourceManager::returnTexture(sk_sp<Texture> tex) {
    SkASSERT(fUnavailable.contains(tex.get()));
    fUnavailable.remove(tex.get());
    skia_rs_graphite_core_scratch_return_texture(reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(tex.get()));
}

void ScratchResourceManager::pushScope() {
    fListenerStack.push_back(nullptr);
    skia_rs_graphite_core_scratch_push_scope(reinterpret_cast<size_t>(this));
}

void ScratchResourceManager::popScope() {
    SkASSERT(!fListenerStack.empty());
    int n = 0;
    while (fListenerStack.fromBack(n)) { n++; }
    SkASSERT(n < fListenerStack.size() && fListenerStack.fromBack(n) == nullptr);
    fListenerStack.pop_back_n(n + 1);
    skia_rs_graphite_core_scratch_pop_scope(reinterpret_cast<size_t>(this));
}

void ScratchResourceManager::notifyResourcesConsumed() {
    SkASSERT(!fListenerStack.empty());
    size_t count = skia_rs_graphite_core_scratch_peek_scope_listeners(reinterpret_cast<size_t>(this), nullptr, 0);
    STArray<8, size_t> listeners;
    listeners.resize(static_cast<int>(count));
    if (count > 0) {
        skia_rs_graphite_core_scratch_peek_scope_listeners(reinterpret_cast<size_t>(this), listeners.data(), count);
    }
    for (size_t h : listeners) { reinterpret_cast<PendingUseListener*>(h)->onUseCompleted(this); }
    if (count > 0) {
        skia_rs_graphite_core_scratch_pop_consumed_listeners(reinterpret_cast<size_t>(this), count);
        fListenerStack.pop_back_n(static_cast<int>(count));
    }
}

void ScratchResourceManager::markResourceInUse(PendingUseListener* listener) {
    SkASSERT(!fListenerStack.empty());
    fListenerStack.push_back(listener);
    skia_rs_graphite_core_scratch_mark_in_use(reinterpret_cast<size_t>(this), reinterpret_cast<size_t>(listener));
}

// ============================================================================
// 3. ProxyCache
// ============================================================================

namespace {

void make_bitmap_key(skgpu::UniqueKey* key, const SkBitmap& bm) {
    SkASSERT(key);
    SkIPoint origin = bm.pixelRefOrigin();
    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    uint32_t words[5]{};
    skia_rs_graphite_core_proxy_make_bitmap_key_words(
            bm.pixelRef()->getGenerationID(), origin.x(), origin.y(), bm.width(), bm.height(), words);
    skgpu::UniqueKey::Builder builder(key, kDomain, 5, "ProxyCache");
    for (int i = 0; i < 5; ++i) { builder[i] = words[i]; }
}

sk_sp<SkIDChangeListener> make_unique_key_invalidation_listener(const skgpu::UniqueKey& key, uint32_t recorderID) {
    class Listener : public SkIDChangeListener {
    public:
        Listener(const skgpu::UniqueKey& k, uint32_t id) : fMsg(k, id) {}
        void changed() override { SkMessageBus<skgpu::UniqueKeyInvalidatedMsg_Graphite, uint32_t>::Post(fMsg); }
    private:
        skgpu::UniqueKeyInvalidatedMsg_Graphite fMsg;
    };
    return sk_make_sp<Listener>(key, recorderID);
}

}  // anonymous namespace

ProxyCache::ProxyCache(uint32_t recorderID) : fInvalidUniqueKeyInbox(recorderID) {
    SkASSERT(recorderID != SK_InvalidGenID);
}
ProxyCache::~ProxyCache() = default;
uint32_t ProxyCache::UniqueKeyHash::operator()(const UniqueKey& key) const { return key.hash(); }

template <typename CreateEntryFn>
sk_sp<TextureProxy> ProxyCache::findOrCreateCacheEntry(const UniqueKey& key, std::string_view label, CreateEntryFn fn) {
    this->processInvalidKeyMsgs();
    if (CacheEntry* cached = fCache.find(key)) {
        SkASSERT(cached->fProxy);
        if (Resource* r = cached->fProxy->texture()) { r->updateAccessTime(); }
        return cached->fProxy;
    }
    CacheEntry entry = fn(label.empty() ? key.tag() : label);
    if (entry.fProxy) { fCache.set(key, entry); }
    return entry.fProxy;
}

sk_sp<TextureProxy> ProxyCache::findOrCreateCachedProxy(Recorder* recorder, const SkBitmap& bm, std::string_view label) {
    skgpu::UniqueKey key;
    make_bitmap_key(&key, bm);
    return this->findOrCreateCachedProxy(recorder, key, &bm,
                                         [](const void* c) { return *static_cast<const SkBitmap*>(c); }, label);
}

sk_sp<TextureProxy> ProxyCache::findOrCreateCachedProxy(Recorder* recorder, const UniqueKey& key,
                                                        GeneratorContext ctx, BitmapGeneratorFn gen,
                                                        std::string_view label) {
    return this->findOrCreateCacheEntry(key, label, [&](std::string_view finalLabel) {
        SkBitmap bm = gen(ctx);
        if (bm.empty()) { return CacheEntry{}; }
        auto view = MakeBitmapProxyView(recorder, bm, nullptr, Mipmapped::kNo, Budgeted::kYes, finalLabel);
        if (!view) { return CacheEntry{}; }
        sk_sp<SkIDChangeListener> listener;
        if (skia_rs_graphite_core_proxy_should_add_listener(bm.pixelRef()->unique())) {
            listener = make_unique_key_invalidation_listener(key, recorder->priv().uniqueID());
            bm.pixelRef()->addGenIDChangeListener(listener);
        }
        return CacheEntry{view.refProxy(), std::move(listener)};
    });
}

sk_sp<TextureProxy> ProxyCache::findOrCreateCachedProxy(Recorder* recorder, const UniqueKey& key,
                                                        GeneratorContext ctx, GPUGeneratorFn fn, std::string_view label) {
    return this->findOrCreateCacheEntry(key, label, [&](std::string_view) {
        sk_sp<Image> img = fn(recorder, ctx);
        if (!img) { return CacheEntry{}; }
        img->textureProxyView().proxy()->instantiate(recorder->priv().resourceProvider());
        img->notifyInUse(recorder, nullptr);
        return CacheEntry{img->textureProxyView().refProxy(), nullptr};
    });
}

void ProxyCache::purgeAll() {
    fCache.foreach([](const UniqueKey&, const CacheEntry* e) {
        if (e->fListener) { e->fListener->markShouldDeregister(); }
    });
    fCache.reset();
}

void ProxyCache::processInvalidKeyMsgs() {
    TArray<skgpu::UniqueKeyInvalidatedMsg_Graphite> msgs;
    fInvalidUniqueKeyInbox.poll(&msgs);
    for (const auto& m : msgs) {
        if (fCache.find(m.key())) { fCache.remove(m.key()); }
    }
}

void ProxyCache::removeEntriesAndListeners(SkSpan<const UniqueKey> toRemove,
                                           std::optional<StdSteadyClock::time_point> quitTime) {
    for (const UniqueKey& k : toRemove) {
        if (CacheEntry* e = fCache.find(k); e->fListener) { e->fListener->markShouldDeregister(); }
        fCache.remove(k);
        if (quitTime.has_value() && StdSteadyClock::now() >= *quitTime) { return; }
    }
}

void ProxyCache::freeUniquelyHeld() {
    this->processInvalidKeyMsgs();
    TArray<UniqueKey> toRemove;
    fCache.foreach([&](const UniqueKey& k, const CacheEntry* e) {
        SkASSERT(e->fProxy);
        if (e->fProxy->unique()) { toRemove.push_back(k); }
    });
    this->removeEntriesAndListeners(toRemove);
}

void ProxyCache::purgeProxiesNotUsedSince(const StdSteadyClock::time_point* purgeTime,
                                          std::optional<StdSteadyClock::time_point> quitTime) {
    this->processInvalidKeyMsgs();
    const bool hasPT = (purgeTime != nullptr);
    const uint64_t ptNs = hasPT ? time_point_to_ns(*purgeTime) : 0;
    TArray<UniqueKey> toRemove;
    fCache.foreach([&](const UniqueKey& k, const CacheEntry* e) {
        SkASSERT(e->fProxy);
        Resource* r = e->fProxy->texture();
        if (skia_rs_graphite_core_proxy_should_purge(
                    r != nullptr, r ? time_point_to_ns(r->lastAccessTime()) : 0, hasPT, ptNs)) {
            toRemove.push_back(k);
        }
    });
    this->removeEntriesAndListeners(toRemove, quitTime);
}

#if defined(GPU_TEST_UTILS)
int ProxyCache::numCached() const { return fCache.count(); }
sk_sp<TextureProxy> ProxyCache::find(const SkBitmap& bm) {
    skgpu::UniqueKey key;
    make_bitmap_key(&key, bm);
    CacheEntry* cached = fCache.find(key);
    SkASSERT(!cached || cached->fProxy);
    return cached ? cached->fProxy : nullptr;
}
void ProxyCache::forceProcessInvalidKeyMsgs() { this->processInvalidKeyMsgs(); }
void ProxyCache::forceFreeUniquelyHeld() { this->freeUniquelyHeld(); }
void ProxyCache::forcePurgeProxiesNotUsedSince(StdSteadyClock::time_point t) { this->purgeProxiesNotUsedSince(&t); }
#endif

}  // namespace skgpu::graphite
