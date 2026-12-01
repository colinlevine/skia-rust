/*
 * Thin C++ bridge for GrMemoryPool.cpp -> skia-rs-ganesh-core.
 * Compiled unconditionally in :skia (used by both SkSL and Ganesh).
 */

#include "src/gpu/ganesh/GrMemoryPool.h"

#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "src/core/SkBlockAllocator.h"

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <vector>

extern "C" {
void skia_rs_ganesh_core_memory_pool_pin_sizes(
        size_t prealloc_size,
        size_t min_alloc_size,
        size_t min_allowed,
        size_t max_allowed,
        size_t* out_prealloc,
        size_t* out_min_alloc);
size_t skia_rs_ganesh_core_memory_pool_head_inline_bytes(
        size_t prealloc_size,
        size_t allocator_offset,
        size_t allocator_size);
uint32_t skia_rs_ganesh_core_memory_pool_plan_release(
        int32_t current_metadata,
        int32_t* out_new_metadata);
void skia_rs_ganesh_core_memory_pool_format_leaks(
        const int32_t* ids_ptr,
        size_t ids_len,
        void (*cb)(const uint8_t*, size_t, void*),
        void* ctx);
}

std::unique_ptr<GrMemoryPool> GrMemoryPool::Make(size_t preallocSize, size_t minAllocSize) {
    static_assert(sizeof(GrMemoryPool) < GrMemoryPool::kMinAllocationSize);

    skia_rs_ganesh_core_memory_pool_pin_sizes(
            preallocSize, minAllocSize, kMinAllocationSize,
            static_cast<size_t>(SkBlockAllocator::kMaxAllocationSize),
            &preallocSize, &minAllocSize);
    void* mem = operator new(preallocSize);
    return std::unique_ptr<GrMemoryPool>(new (mem) GrMemoryPool(preallocSize, minAllocSize));
}

GrMemoryPool::GrMemoryPool(size_t preallocSize, size_t minAllocSize)
        : fAllocator(SkBlockAllocator::GrowthPolicy::kFixed,
                     minAllocSize,
                     skia_rs_ganesh_core_memory_pool_head_inline_bytes(
                             preallocSize, offsetof(GrMemoryPool, fAllocator),
                             sizeof(SkBlockAllocator))) {
    SkDEBUGCODE(
        fDebug = new Debug;
        fDebug->fAllocationCount = 0;
    )
}

GrMemoryPool::~GrMemoryPool() {
    this->reportLeaks();
    SkASSERT(0 == fDebug->fAllocationCount);
    SkASSERT(this->isEmpty());
    SkDEBUGCODE(delete fDebug;)
}

void GrMemoryPool::reportLeaks() const {
#ifdef SK_DEBUG
    std::vector<int32_t> ids;
    ids.reserve(fDebug->fAllocatedIDs.count());
    for (int id : fDebug->fAllocatedIDs) {
        ids.push_back(id);
    }
    if (!ids.empty()) {
        std::string msg;
        skia_rs_ganesh_core_memory_pool_format_leaks(
                ids.data(), ids.size(),
                [](const uint8_t* ptr, size_t len, void* ctx) {
                    static_cast<std::string*>(ctx)->assign(
                            reinterpret_cast<const char*>(ptr), len);
                },
                &msg);
        SkDebugf("%s", msg.c_str());
    }
#endif
}

void* GrMemoryPool::allocate(size_t size) {
    static_assert(alignof(Header) <= kAlignment);
    SkDEBUGCODE(this->validate();)

    SkBlockAllocator::ByteRange alloc = fAllocator.allocate<kAlignment, sizeof(Header)>(size);

    Header* header = static_cast<Header*>(alloc.fBlock->ptr(alloc.fAlignedOffset - sizeof(Header)));
    header->fStart = alloc.fStart;
    header->fEnd = alloc.fEnd;
    alloc.fBlock->setMetadata(alloc.fBlock->metadata() + 1);

#if defined(SK_SANITIZE_ADDRESS)
    sk_asan_poison_memory_region(&header->fSentinel, sizeof(header->fSentinel));
#elif defined(SK_DEBUG)
    header->fSentinel = SkBlockAllocator::kAssignedMarker;
#endif

#if defined(SK_DEBUG)
    header->fID = [] {
        static std::atomic<int> nextID{1};
        return nextID.fetch_add(1, std::memory_order_relaxed);
    }();
    fDebug->fAllocatedIDs.add(header->fID);
    fDebug->fAllocationCount++;
#endif

    return alloc.fBlock->ptr(alloc.fAlignedOffset);
}

void GrMemoryPool::release(void* p) {
    Header* header = reinterpret_cast<Header*>(reinterpret_cast<intptr_t>(p) - sizeof(Header));

#if defined(SK_SANITIZE_ADDRESS)
    sk_asan_unpoison_memory_region(&header->fSentinel, sizeof(header->fSentinel));
#elif defined(SK_DEBUG)
    SkASSERT(SkBlockAllocator::kAssignedMarker == header->fSentinel);
    header->fSentinel = SkBlockAllocator::kFreedMarker;
#endif

#if defined(SK_DEBUG)
    fDebug->fAllocatedIDs.remove(header->fID);
    fDebug->fAllocationCount--;
#endif

    SkBlockAllocator::Block* block = fAllocator.owningBlock<kAlignment>(header, header->fStart);

#if defined(SK_DEBUG)
    intptr_t alignedOffset = (intptr_t)p - (intptr_t)block;
    SkASSERT(p == block->ptr(alignedOffset));
    memset(p, 0xDD, header->fEnd - alignedOffset);
#endif

    int32_t newAlive = 0;
    uint32_t action = skia_rs_ganesh_core_memory_pool_plan_release(block->metadata(), &newAlive);
    if (action == 0) {
        fAllocator.releaseBlock(block);
    } else {
        block->setMetadata(newAlive);
        block->release(header->fStart, header->fEnd);
    }
}

#ifdef SK_DEBUG
void GrMemoryPool::validate() const {
    fAllocator.validate();

    int allocCount = 0;
    for (const auto* b : fAllocator.blocks()) {
        allocCount += b->metadata();
    }
    SkASSERT(allocCount == fDebug->fAllocationCount);
    SkASSERT(fDebug->fAllocationCount == fDebug->fAllocatedIDs.count());
    SkASSERT(allocCount > 0 || this->isEmpty());
}
#endif
