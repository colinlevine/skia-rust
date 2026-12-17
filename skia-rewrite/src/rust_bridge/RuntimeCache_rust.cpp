/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for Phase 6A.4 (`skia-rs-runtime-cache`) replacing all 7 files:
//   1. src/lazy/SkDiscardableMemoryPool.cpp
//   2. src/ports/SkDiscardableMemory_none.cpp
//   3. src/core/SkCachedData.cpp
//   4. src/core/SkResourceCache.cpp
//   5. src/core/SkSynchronizedResourceCache.cpp
//   6. src/core/SkYUVPlanesCache.cpp
//   7. src/core/SkCompressedDataUtils.cpp

#include "include/core/SkBitmap.h"
#include "include/core/SkData.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/core/SkTraceMemoryDump.h"
#include "include/core/SkTypes.h"
#include "include/core/SkYUVAPixmaps.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/SkDiscardableMemory.h"
#include "src/core/SkBitmapCache.h"
#include "src/core/SkCachedData.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkContextPriv.h"
#include "src/core/SkMessageBus.h"
#include "src/core/SkResourceCache.h"
#include "src/core/SkSharedState.h"
#include "src/core/SkSynchronizedResourceCache.h"
#include "src/core/SkYUVPlanesCache.h"
#include "src/lazy/SkDiscardableMemoryPool.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/rust_bridge/gen/skia_rs_runtime_cache.h"

#include <cstddef>
#include <cstdint>
#include <iterator>
#include <memory>
#include <utility>
#include <variant>

using namespace skia_private;

#ifndef SK_DISCARDABLEMEMORY_SCALEDIMAGECACHE_COUNT_LIMIT
#define SK_DISCARDABLEMEMORY_SCALEDIMAGECACHE_COUNT_LIMIT 1024
#endif

// ============================================================================
// MessageBus registration for SkResourceCache::PurgeSharedIDMessage
// ============================================================================

DECLARE_SKMESSAGEBUS_MESSAGE(SkResourceCache::PurgeSharedIDMessage, uint32_t, true)

static inline bool SkShouldPostMessageToBus(
        const SkResourceCache::PurgeSharedIDMessage&, uint32_t) {
    return true;
}

// ============================================================================
// Bridge-local helpers (anonymous namespace with unique names for unity builds)
// ============================================================================

namespace {

// --- 1 & 2. DiscardableMemoryPool / PoolDiscardableMemory ---

class RuntimeCachePoolDiscardableMemory final : public SkDiscardableMemory {
public:
    RuntimeCachePoolDiscardableMemory(RuntimeCacheDiscardableBlock* block, void* initialData)
            : fBlock(block), fData(initialData), fLocked(true) {
        SkASSERT(fBlock != nullptr);
    }

    ~RuntimeCachePoolDiscardableMemory() override {
        SkASSERT(!fLocked);  // contract for SkDiscardableMemory
        skia_rs_runtime_cache_discardable_block_free(fBlock);
    }

    bool lock() override {
        SkASSERT(!fLocked);  // contract for SkDiscardableMemory
        void* ptr = nullptr;
        if (skia_rs_runtime_cache_discardable_block_lock(fBlock, &ptr)) {
            fLocked = true;
            fData = ptr;
            return true;
        }
        return false;
    }

    void* data() override {
        SkASSERT(fLocked);  // contract for SkDiscardableMemory
        return fData;
    }

    void unlock() override {
        SkASSERT(fLocked);  // contract for SkDiscardableMemory
        fLocked = false;
        fData = nullptr;
        skia_rs_runtime_cache_discardable_block_unlock(fBlock);
    }

private:
    RuntimeCacheDiscardableBlock* fBlock;
    void* fData;
    bool fLocked;
};

class RuntimeCacheDiscardableMemoryPool final : public SkDiscardableMemoryPool {
public:
    explicit RuntimeCacheDiscardableMemoryPool(size_t budget)
            : fPool(skia_rs_runtime_cache_discardable_pool_new(budget)) {}

    ~RuntimeCacheDiscardableMemoryPool() override {
        skia_rs_runtime_cache_discardable_pool_free(fPool);
    }

    SkDiscardableMemory* create(size_t bytes) override {
        void* dataPtr = nullptr;
        RuntimeCacheDiscardableBlock* block =
                skia_rs_runtime_cache_discardable_pool_create(fPool, bytes, &dataPtr);
        if (!block) {
            return nullptr;
        }
        return new RuntimeCachePoolDiscardableMemory(block, dataPtr);
    }

    size_t getRAMUsed() override {
        return skia_rs_runtime_cache_discardable_pool_get_ram_used(fPool);
    }

    void setRAMBudget(size_t budget) override {
        skia_rs_runtime_cache_discardable_pool_set_ram_budget(fPool, budget);
    }

    size_t getRAMBudget() override {
        return skia_rs_runtime_cache_discardable_pool_get_ram_budget(fPool);
    }

    void dumpPool() override {
        skia_rs_runtime_cache_discardable_pool_dump(fPool);
    }

#if SK_LAZY_CACHE_STATS
    int getCacheHits() override {
        return skia_rs_runtime_cache_discardable_pool_get_cache_hits(fPool);
    }

    int getCacheMisses() override {
        return skia_rs_runtime_cache_discardable_pool_get_cache_misses(fPool);
    }

    void resetCacheHitsAndMisses() override {
        skia_rs_runtime_cache_discardable_pool_reset_cache_stats(fPool);
    }
#endif

private:
    RuntimeCacheDiscardablePool* fPool;
};

// --- 4. SkResourceCache callbacks ---

bool runtime_cache_can_be_purged(void* recPtr) {
    return static_cast<SkResourceCache::Rec*>(recPtr)->canBePurged();
}

void runtime_cache_post_add_install(void* recPtr, void* payload) {
    static_cast<SkResourceCache::Rec*>(recPtr)->postAddInstall(payload);
}

void runtime_cache_delete_rec(void* recPtr) {
    delete static_cast<SkResourceCache::Rec*>(recPtr);
}

struct RuntimeCacheFindCtx {
    SkResourceCache::FindVisitor visitor;
    void* context;
};

bool runtime_cache_find_trampoline(const void* recPtr, void* rawCtx) {
    auto* ctx = static_cast<RuntimeCacheFindCtx*>(rawCtx);
    return ctx->visitor(*static_cast<const SkResourceCache::Rec*>(recPtr), ctx->context);
}

struct RuntimeCacheVisitCtx {
    SkResourceCache::Visitor visitor;
    void* context;
};

void runtime_cache_visit_trampoline(const void* recPtr, void* rawCtx) {
    auto* ctx = static_cast<RuntimeCacheVisitCtx*>(rawCtx);
    ctx->visitor(*static_cast<const SkResourceCache::Rec*>(recPtr), ctx->context);
}

SkResourceCache* runtime_cache_get_global() {
    return SkContexts::GetGlobalSkContext()->priv().sharedState()->synchronizedResourceCache();
}

void runtime_cache_dump_visitor(const SkResourceCache::Rec& rec, void*) {
    SkDebugf("RC: %12s bytes %9zu  discardable %p\n",
             rec.getCategory(), rec.bytesUsed(), rec.diagnostic_only_getDiscardable());
}

void runtime_cache_trace_dump_visitor(const SkResourceCache::Rec& rec, void* context) {
    SkTraceMemoryDump* dump = static_cast<SkTraceMemoryDump*>(context);
    SkString dumpName = SkStringPrintf("skia/sk_resource_cache/%s_%p", rec.getCategory(), &rec);
    SkDiscardableMemory* discardable = rec.diagnostic_only_getDiscardable();
    if (discardable) {
        dump->setDiscardableMemoryBacking(dumpName.c_str(), *discardable);
        dump->dumpNumericValue(dumpName.c_str(), "discardable_size", "bytes", rec.bytesUsed());
    } else {
        dump->dumpNumericValue(dumpName.c_str(), "size", "bytes", rec.bytesUsed());
        dump->setMemoryBacking(dumpName.c_str(), "malloc", nullptr);
    }
}

// --- 6. SkYUVPlanesCache key & record ---

unsigned gRuntimeCacheYUVPlanesKeyNamespaceLabel;

struct RuntimeCacheYUVValue {
    SkYUVAPixmaps fPixmaps;
    raw_ptr<SkCachedData, DanglingUntriaged> fData;
};

struct RuntimeCacheYUVPlanesKey : public SkResourceCache::Key {
    explicit RuntimeCacheYUVPlanesKey(uint32_t genID) : fGenID(genID) {
        this->init(&gRuntimeCacheYUVPlanesKeyNamespaceLabel,
                   SkMakeResourceCacheSharedIDForBitmap(genID),
                   sizeof(genID));
    }

    uint32_t fGenID;
};

struct RuntimeCacheYUVPlanesRec final : public SkResourceCache::Rec {
    RuntimeCacheYUVPlanesRec(RuntimeCacheYUVPlanesKey key,
                             SkCachedData* data,
                             const SkYUVAPixmaps& pixmaps)
            : fKey(key) {
        fValue.fData = data;
        fValue.fPixmaps = pixmaps;
        fValue.fData->attachToCacheAndRef();
    }

    ~RuntimeCacheYUVPlanesRec() override {
        fValue.fData->detachFromCacheAndUnref();
    }

    RuntimeCacheYUVPlanesKey fKey;
    RuntimeCacheYUVValue fValue;

    const Key& getKey() const override { return fKey; }
    size_t bytesUsed() const override { return sizeof(*this) + fValue.fData->size(); }
    const char* getCategory() const override { return "yuv-planes"; }
    SkDiscardableMemory* diagnostic_only_getDiscardable() const override {
        return fValue.fData->diagnostic_only_getDiscardable();
    }

    static bool Visitor(const SkResourceCache::Rec& baseRec, void* contextData) {
        const auto& rec = static_cast<const RuntimeCacheYUVPlanesRec&>(baseRec);
        auto* result = static_cast<RuntimeCacheYUVValue*>(contextData);

        SkCachedData* tmpData = rec.fValue.fData;
        tmpData->ref();
        if (nullptr == tmpData->data()) {
            tmpData->unref();
            return false;
        }
        result->fData = tmpData;
        result->fPixmaps = rec.fValue.fPixmaps;
        return true;
    }
};

// --- 7. SkCompressedDataUtils enum mapping ---

RuntimeCacheCompressionType runtime_cache_to_ffi_compression(SkTextureCompressionType type) {
    switch (type) {
        case SkTextureCompressionType::kNone:
            return RuntimeCacheCompressionType_None;
        case SkTextureCompressionType::kETC2_RGB8_UNORM:
            return RuntimeCacheCompressionType_Etc2Rgb8Unorm;
        case SkTextureCompressionType::kBC1_RGB8_UNORM:
            return RuntimeCacheCompressionType_Bc1Rgb8Unorm;
        case SkTextureCompressionType::kBC1_RGBA8_UNORM:
            return RuntimeCacheCompressionType_Bc1Rgba8Unorm;
    }
    SkUNREACHABLE;
}

}  // namespace

// ============================================================================
// 1 & 2. SkDiscardableMemoryPool + SkDiscardableMemory_none
// ============================================================================

sk_sp<SkDiscardableMemoryPool> SkDiscardableMemoryPool::Make(size_t size) {
    return sk_make_sp<RuntimeCacheDiscardableMemoryPool>(size);
}

SkDiscardableMemoryPool* SkGetGlobalDiscardableMemoryPool() {
    // Intentionally leak this global pool, matching upstream Skia.
    static SkDiscardableMemoryPool* global =
            new RuntimeCacheDiscardableMemoryPool(SK_DEFAULT_GLOBAL_DISCARDABLE_MEMORY_POOL_SIZE);
    return global;
}

SkDiscardableMemory* SkDiscardableMemory::Create(size_t bytes) {
    return SkGetGlobalDiscardableMemoryPool()->create(bytes);
}

// ============================================================================
// 3. SkCachedData
// ============================================================================

SkCachedData::SkCachedData(void* data, size_t size)
        : fStorage(std::in_place_type<MallocStorage>, data), fData(data), fSize(size) {}

SkCachedData::SkCachedData(size_t size, SkDiscardableMemory* dm)
        : fStorage(std::in_place_type<DiscardableStorage>, dm)
        , fData(dm ? dm->data() : nullptr)
        , fSize(size) {}

SkCachedData::~SkCachedData() = default;

SkDiscardableMemory* SkCachedData::diagnostic_only_getDiscardable() const {
    if (auto* dm = std::get_if<DiscardableStorage>(&fStorage)) {
        return dm->get();
    }
    return nullptr;
}

class SkCachedData::AutoMutexWritable {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    explicit AutoMutexWritable(const SkCachedData* cd) : fCD(const_cast<SkCachedData*>(cd)) {
        fCD->fMutex.acquire();
        fCD->validate();
    }

    ~AutoMutexWritable() {
        fCD->validate();
        fCD->fMutex.release();
    }

    SkCachedData* get() { return fCD; }
    SkCachedData* operator->() { return fCD; }

private:
    SkCachedData* fCD;
};

void SkCachedData::internalRef(bool fromCache) const {
    AutoMutexWritable(this)->inMutexRef(fromCache);
}

void SkCachedData::internalUnref(bool fromCache) const {
    bool shouldDelete = false;
    {
        AutoMutexWritable amw(this);
        shouldDelete = amw->inMutexUnref(fromCache);
    }
    if (shouldDelete) {
        delete this;
    }
}

void SkCachedData::inMutexRef(bool fromCache) {
    RuntimeCacheCachedDataState state{fRefCnt, fInCache, fIsLocked};
    const RuntimeCacheCachedDataRefResult res =
            skia_rs_runtime_cache_cached_data_ref(&state, fromCache);
    SkASSERT(!res.already_in_cache);
    if (res.should_lock) {
        this->inMutexLock();
    }
    fRefCnt = state.ref_cnt;
    fInCache = state.in_cache;
}

bool SkCachedData::inMutexUnref(bool fromCache) {
    RuntimeCacheCachedDataState state{fRefCnt, fInCache, fIsLocked};
    const RuntimeCacheCachedDataUnrefResult res =
            skia_rs_runtime_cache_cached_data_unref(&state, fromCache);
    SkASSERT(!res.not_in_cache);
    fRefCnt = state.ref_cnt;
    if (res.should_unlock) {
        this->inMutexUnlock();
    }
    fInCache = state.in_cache;
    return res.should_delete;
}

void SkCachedData::inMutexLock() {
    fMutex.assertHeld();

    RuntimeCacheCachedDataState state{fRefCnt, fInCache, fIsLocked};
    const bool valid = skia_rs_runtime_cache_cached_data_lock(&state);
    SkASSERT(valid);
    (void)valid;
    fIsLocked = state.is_locked;

    if (auto* dm = std::get_if<DiscardableStorage>(&fStorage)) {
        if (*dm && (*dm)->lock()) {
            void* ptr = (*dm)->data();
            SkASSERT(ptr);
            this->setData(ptr);
        } else {
            this->setData(nullptr);
        }
    } else if (auto* m = std::get_if<MallocStorage>(&fStorage)) {
        this->setData(m->get());
    }
}

void SkCachedData::inMutexUnlock() {
    fMutex.assertHeld();

    const bool hadData = fData != nullptr;
    RuntimeCacheCachedDataState state{fRefCnt, fInCache, fIsLocked};
    const RuntimeCacheCachedDataUnlockResult res =
            skia_rs_runtime_cache_cached_data_unlock(&state, hadData);
    SkASSERT(res.was_locked);
    fIsLocked = state.is_locked;

    this->setData(nullptr);
    if (auto* dm = std::get_if<DiscardableStorage>(&fStorage)) {
        if (res.should_unlock_discardable && *dm) {
            (*dm)->unlock();
        }
    }
}

#ifdef SK_DEBUG
void SkCachedData::validate() const {
    const RuntimeCacheCachedDataState state{fRefCnt, fInCache, fIsLocked};
    bool isMalloc = false;
    bool dataMatchesMalloc = false;
    if (auto* m = std::get_if<MallocStorage>(&fStorage)) {
        isMalloc = true;
        dataMatchesMalloc = (fData == m->get());
    }
    const bool ok = skia_rs_runtime_cache_cached_data_validate(
            &state, isMalloc, dataMatchesMalloc, fData == nullptr);
    SkASSERT(ok);
}
#endif

// ============================================================================
// 4. SkResourceCache
// ============================================================================

void SkResourceCache::Key::init(void* nameSpace, uint64_t sharedID, size_t dataSize) {
    SkASSERT(SkAlign4(dataSize) == dataSize);

    static constexpr int kUnhashedLocal32s = 2;  // fCount32 + fHash
    static constexpr int kSharedIDLocal32s = 2;  // fSharedID_lo + fSharedID_hi
    static constexpr int kHashedLocal32s = kSharedIDLocal32s + (sizeof(fNamespace) >> 2);
    static constexpr int kLocal32s = kUnhashedLocal32s + kHashedLocal32s;

    static_assert(sizeof(Key) == (kLocal32s << 2), "unaccounted_key_locals");
    static_assert(sizeof(Key) == offsetof(Key, fNamespace) + sizeof(fNamespace),
                  "namespace_field_must_be_last");

    fCount32 = SkToS32(kLocal32s + (dataSize >> 2));
    fSharedID_lo = static_cast<uint32_t>(sharedID & 0xFFFFFFFFu);
    fSharedID_hi = static_cast<uint32_t>(sharedID >> 32);
    fNamespace = nameSpace;
    fHash = skia_rs_runtime_cache_hash32_words(
            this->as32() + kUnhashedLocal32s,
            static_cast<size_t>(fCount32 - kUnhashedLocal32s));
}

class SkResourceCache::Hash {
public:
    explicit Hash(RuntimeCacheResourceCache* cache) : fCache(cache) {}
    ~Hash() {
        if (fCache) {
            skia_rs_runtime_cache_resource_cache_free(fCache);
        }
    }

    RuntimeCacheResourceCache* fCache;
};

void SkResourceCache::init() {
    fHead = nullptr;
    fTail = nullptr;
    fHash = nullptr;
    fTotalBytesUsed = 0;
    fCount = 0;
    fSingleAllocationByteLimit = 0;
    fTotalByteLimit = 0;
    fDiscardableFactory = nullptr;
}

SkResourceCache::SkResourceCache(DiscardableFactory factory)
        : fPurgeSharedIDInbox(SK_InvalidUniqueID) {
    this->init();
    fDiscardableFactory = factory;
    fHash = new Hash(skia_rs_runtime_cache_resource_cache_new(
            factory != nullptr, 0, SK_DISCARDABLEMEMORY_SCALEDIMAGECACHE_COUNT_LIMIT));
}

SkResourceCache::SkResourceCache(size_t byteLimit)
        : fPurgeSharedIDInbox(SK_InvalidUniqueID) {
    this->init();
    fTotalByteLimit = byteLimit;
    fHash = new Hash(skia_rs_runtime_cache_resource_cache_new(
            false, byteLimit, SK_DISCARDABLEMEMORY_SCALEDIMAGECACHE_COUNT_LIMIT));
}

SkResourceCache::~SkResourceCache() {
    if (fHash) {
        skia_rs_runtime_cache_resource_cache_clear(fHash->fCache, runtime_cache_delete_rec);
        delete fHash;
        fHash = nullptr;
    }
}

bool SkResourceCache::find(const Key& key, FindVisitor visitor, void* context) {
    this->checkMessages();

    RuntimeCacheFindCtx ctx{visitor, context};
    const bool found = skia_rs_runtime_cache_resource_cache_find(
            fHash->fCache,
            reinterpret_cast<const uint32_t*>(&key),
            key.size() >> 2,
            runtime_cache_find_trampoline,
            &ctx,
            runtime_cache_can_be_purged,
            runtime_cache_delete_rec);

    const RuntimeCacheResourceStats st = skia_rs_runtime_cache_resource_cache_stats(fHash->fCache);
    fTotalBytesUsed = st.total_bytes_used;
    fCount = st.count;
    return found;
}

void SkResourceCache::add(Rec* rec, void* payload) {
    this->checkMessages();

    SkASSERT(rec);
    const Key& key = rec->getKey();
    skia_rs_runtime_cache_resource_cache_add(
            fHash->fCache,
            reinterpret_cast<const uint32_t*>(&key),
            key.size() >> 2,
            key.getSharedID(),
            rec->bytesUsed(),
            rec,
            payload,
            runtime_cache_can_be_purged,
            runtime_cache_post_add_install,
            runtime_cache_delete_rec);

    const RuntimeCacheResourceStats st = skia_rs_runtime_cache_resource_cache_stats(fHash->fCache);
    fTotalBytesUsed = st.total_bytes_used;
    fCount = st.count;
}

void SkResourceCache::purgeAsNeeded(bool forcePurge) {
    skia_rs_runtime_cache_resource_cache_purge_as_needed(
            fHash->fCache,
            forcePurge,
            runtime_cache_can_be_purged,
            runtime_cache_delete_rec);

    const RuntimeCacheResourceStats st = skia_rs_runtime_cache_resource_cache_stats(fHash->fCache);
    fTotalBytesUsed = st.total_bytes_used;
    fCount = st.count;
}

void SkResourceCache::purgeSharedID(uint64_t sharedID) {
    if (0 == sharedID) {
        return;
    }
    skia_rs_runtime_cache_resource_cache_purge_shared_id(
            fHash->fCache,
            sharedID,
            runtime_cache_can_be_purged,
            runtime_cache_delete_rec);

    const RuntimeCacheResourceStats st = skia_rs_runtime_cache_resource_cache_stats(fHash->fCache);
    fTotalBytesUsed = st.total_bytes_used;
    fCount = st.count;
}

void SkResourceCache::visitAll(Visitor visitor, void* context) {
    RuntimeCacheVisitCtx ctx{visitor, context};
    skia_rs_runtime_cache_resource_cache_visit_all(
            fHash->fCache, runtime_cache_visit_trampoline, &ctx);
}

size_t SkResourceCache::setTotalByteLimit(size_t newLimit) {
    const size_t prev = skia_rs_runtime_cache_resource_cache_set_total_byte_limit(
            fHash->fCache,
            newLimit,
            runtime_cache_can_be_purged,
            runtime_cache_delete_rec);

    const RuntimeCacheResourceStats st = skia_rs_runtime_cache_resource_cache_stats(fHash->fCache);
    fTotalBytesUsed = st.total_bytes_used;
    fTotalByteLimit = st.total_byte_limit;
    fCount = st.count;
    return prev;
}

sk_sp<SkCachedData> SkResourceCache::newCachedData(size_t bytes) {
    this->checkMessages();

    if (fDiscardableFactory) {
        SkDiscardableMemory* dm = fDiscardableFactory(bytes);
        return dm ? sk_sp<SkCachedData>(new SkCachedData(bytes, dm)) : nullptr;
    } else {
        return sk_sp<SkCachedData>(new SkCachedData(sk_malloc_throw(bytes), bytes));
    }
}

#ifdef SK_DEBUG
void SkResourceCache::validate() const {
    SkASSERT(fHash && skia_rs_runtime_cache_resource_cache_validate(fHash->fCache));
}
#endif

void SkResourceCache::dump() const {
    this->validate();

    SkDebugf("SkResourceCache: count=%d bytes=%zu %s\n",
             fCount, fTotalBytesUsed, fDiscardableFactory ? "discardable" : "malloc");
}

size_t SkResourceCache::setSingleAllocationByteLimit(size_t newLimit) {
    const size_t old = skia_rs_runtime_cache_resource_cache_set_single_allocation_byte_limit(
            fHash->fCache, newLimit);
    fSingleAllocationByteLimit = newLimit;
    return old;
}

size_t SkResourceCache::getSingleAllocationByteLimit() const {
    return skia_rs_runtime_cache_resource_cache_get_single_allocation_byte_limit(fHash->fCache);
}

size_t SkResourceCache::getEffectiveSingleAllocationByteLimit() const {
    return skia_rs_runtime_cache_resource_cache_get_effective_single_allocation_byte_limit(
            fHash->fCache);
}

void SkResourceCache::checkMessages() {
    TArray<PurgeSharedIDMessage> msgs;
    fPurgeSharedIDInbox.poll(&msgs);
    for (int i = 0; i < msgs.size(); ++i) {
        this->purgeSharedID(msgs[i].fSharedID);
    }
}

size_t SkResourceCache::GetTotalBytesUsed() {
    return runtime_cache_get_global()->getTotalBytesUsed();
}

size_t SkResourceCache::GetTotalByteLimit() {
    return runtime_cache_get_global()->getTotalByteLimit();
}

size_t SkResourceCache::SetTotalByteLimit(size_t newLimit) {
    return runtime_cache_get_global()->setTotalByteLimit(newLimit);
}

SkResourceCache::DiscardableFactory SkResourceCache::GetDiscardableFactory() {
    return runtime_cache_get_global()->discardableFactory();
}

sk_sp<SkCachedData> SkResourceCache::NewCachedData(size_t bytes) {
    return runtime_cache_get_global()->newCachedData(bytes);
}

void SkResourceCache::Dump() {
    runtime_cache_get_global()->dump();
}

size_t SkResourceCache::SetSingleAllocationByteLimit(size_t size) {
    return runtime_cache_get_global()->setSingleAllocationByteLimit(size);
}

size_t SkResourceCache::GetSingleAllocationByteLimit() {
    return runtime_cache_get_global()->getSingleAllocationByteLimit();
}

size_t SkResourceCache::GetEffectiveSingleAllocationByteLimit() {
    return runtime_cache_get_global()->getEffectiveSingleAllocationByteLimit();
}

void SkResourceCache::PurgeAll() {
    return runtime_cache_get_global()->purgeAll();
}

void SkResourceCache::CheckMessages() {
    return runtime_cache_get_global()->checkMessages();
}

bool SkResourceCache::Find(const Key& key, FindVisitor visitor, void* context) {
    return runtime_cache_get_global()->find(key, visitor, context);
}

void SkResourceCache::Add(Rec* rec, void* payload) {
    runtime_cache_get_global()->add(rec, payload);
}

void SkResourceCache::VisitAll(Visitor visitor, void* context) {
    runtime_cache_get_global()->visitAll(visitor, context);
}

void SkResourceCache::PostPurgeSharedID(uint64_t sharedID) {
    if (sharedID) {
        SkMessageBus<PurgeSharedIDMessage, uint32_t>::Post(PurgeSharedIDMessage(sharedID));
    }
}

void SkResourceCache::TestDumpMemoryStatistics() {
    VisitAll(runtime_cache_dump_visitor, nullptr);
}

void SkResourceCache::DumpMemoryStatistics(SkTraceMemoryDump* dump) {
    VisitAll(runtime_cache_trace_dump_visitor, dump);
}

// ============================================================================
// 5. SkSynchronizedResourceCache
// ============================================================================

SkSynchronizedResourceCache::SkSynchronizedResourceCache(DiscardableFactory fact)
        : SkResourceCache(fact) {}

SkSynchronizedResourceCache::SkSynchronizedResourceCache(size_t byteLimit)
        : SkResourceCache(byteLimit) {}

SkSynchronizedResourceCache::~SkSynchronizedResourceCache() = default;

size_t SkSynchronizedResourceCache::getTotalBytesUsed() const {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::getTotalBytesUsed();
}

size_t SkSynchronizedResourceCache::getTotalByteLimit() const {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::getTotalByteLimit();
}

size_t SkSynchronizedResourceCache::setTotalByteLimit(size_t newLimit) {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::setTotalByteLimit(newLimit);
}

SkResourceCache::DiscardableFactory SkSynchronizedResourceCache::discardableFactory() const {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::discardableFactory();
}

sk_sp<SkCachedData> SkSynchronizedResourceCache::newCachedData(size_t bytes) {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::newCachedData(bytes);
}

void SkSynchronizedResourceCache::dump() const {
    SkAutoMutexExclusive am(fMutex);
    SkResourceCache::dump();
}

size_t SkSynchronizedResourceCache::setSingleAllocationByteLimit(size_t size) {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::setSingleAllocationByteLimit(size);
}

size_t SkSynchronizedResourceCache::getSingleAllocationByteLimit() const {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::getSingleAllocationByteLimit();
}

size_t SkSynchronizedResourceCache::getEffectiveSingleAllocationByteLimit() const {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::getEffectiveSingleAllocationByteLimit();
}

void SkSynchronizedResourceCache::purgeAll() {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::purgeAll();
}

bool SkSynchronizedResourceCache::find(const Key& key, FindVisitor visitor, void* context) {
    SkAutoMutexExclusive am(fMutex);
    return SkResourceCache::find(key, visitor, context);
}

void SkSynchronizedResourceCache::add(Rec* rec, void* payload) {
    SkAutoMutexExclusive am(fMutex);
    SkResourceCache::add(rec, payload);
}

void SkSynchronizedResourceCache::visitAll(Visitor visitor, void* context) {
    SkAutoMutexExclusive am(fMutex);
    SkResourceCache::visitAll(visitor, context);
}

// ============================================================================
// 6. SkYUVPlanesCache
// ============================================================================

SkCachedData* SkYUVPlanesCache::FindAndRef(uint32_t genID,
                                           SkYUVAPixmaps* pixmaps,
                                           SkResourceCache* localCache) {
    RuntimeCacheYUVValue result;
    RuntimeCacheYUVPlanesKey key(genID);
    const bool found = localCache
            ? localCache->find(key, RuntimeCacheYUVPlanesRec::Visitor, &result)
            : SkResourceCache::Find(key, RuntimeCacheYUVPlanesRec::Visitor, &result);
    if (!found) {
        return nullptr;
    }
    *pixmaps = result.fPixmaps;
    return result.fData;
}

void SkYUVPlanesCache::Add(uint32_t genID,
                           SkCachedData* data,
                           const SkYUVAPixmaps& pixmaps,
                           SkResourceCache* localCache) {
    RuntimeCacheYUVPlanesKey key(genID);
    auto* rec = new RuntimeCacheYUVPlanesRec(key, data, pixmaps);
    if (localCache) {
        localCache->add(rec);
    } else {
        SkResourceCache::Add(rec);
    }
}

// ============================================================================
// 7. SkCompressedDataUtils
// ============================================================================

bool SkDecompress(sk_sp<SkData> data,
                  SkISize dimensions,
                  SkTextureCompressionType compressionType,
                  SkBitmap* dst) {
    if (compressionType == SkTextureCompressionType::kNone) {
        return false;
    }
    const uint8_t* srcBytes = data ? data->bytes() : nullptr;
    const size_t srcLen = data ? data->size() : 0;
    const int dstW = dst->width();
    const int dstH = dst->height();
    const size_t dstRowBytes = dst->rowBytes();
    uint8_t* dstPixels = static_cast<uint8_t*>(dst->getPixels());
    const size_t dstLen = (dstH > 0 && dstW > 0)
            ? (static_cast<size_t>(dstH - 1) * dstRowBytes + static_cast<size_t>(dstW) * 4)
            : 0;
#ifdef SK_PMCOLOR_IS_BGRA
    constexpr bool kPMColorIsBGRA = true;
#else
    constexpr bool kPMColorIsBGRA = false;
#endif
    return skia_rs_runtime_cache_decompress(
            runtime_cache_to_ffi_compression(compressionType),
            srcBytes,
            srcLen,
            dimensions.width(),
            dimensions.height(),
            dstPixels,
            dstLen,
            dstRowBytes,
            dstW,
            dstH,
            kPMColorIsBGRA);
}

size_t SkCompressedDataSize(SkTextureCompressionType type,
                            SkISize dimensions,
                            TArray<size_t>* individualMipOffsets,
                            bool mipmapped) {
    SkASSERT(!individualMipOffsets || individualMipOffsets->empty());

    size_t offsetsBuf[32];
    size_t mipCount = 0;
    const size_t total = skia_rs_runtime_cache_compressed_data_size(
            runtime_cache_to_ffi_compression(type),
            dimensions.width(),
            dimensions.height(),
            mipmapped,
            individualMipOffsets ? offsetsBuf : nullptr,
            individualMipOffsets ? std::size(offsetsBuf) : 0,
            &mipCount);
    if (individualMipOffsets) {
        for (size_t i = 0; i < mipCount; ++i) {
            individualMipOffsets->push_back(offsetsBuf[i]);
        }
    }
    return total;
}

size_t SkCompressedBlockSize(SkTextureCompressionType type) {
    return skia_rs_runtime_cache_compressed_block_size(runtime_cache_to_ffi_compression(type));
}

size_t SkCompressedFormatDataSize(SkTextureCompressionType compressionType,
                                  SkISize dimensions,
                                  bool mipmapped) {
    return skia_rs_runtime_cache_compressed_format_data_size(
            runtime_cache_to_ffi_compression(compressionType),
            dimensions.width(),
            dimensions.height(),
            mipmapped);
}
