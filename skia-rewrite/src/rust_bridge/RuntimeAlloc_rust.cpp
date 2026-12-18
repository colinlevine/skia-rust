/*
 * Safe Rust bridge for Phase 6A.1 (`skia-rs-runtime-alloc`), replacing:
 *   1. src/ports/SkMemory_malloc.cpp
 *   2. src/core/SkMalloc.cpp
 *   3. src/core/SkContainers.cpp
 *   4. src/core/SkTDArray.cpp
 *   5. src/core/SkTSearch.cpp
 *   6. src/core/SkArenaAlloc.cpp
 *   7. src/core/SkBlockAllocator.cpp
 *   8. src/core/SkDeque.cpp
 *   9. src/core/SkUtils.cpp
 */

#include "include/private/SkAssert.h"
#include "include/private/SkContainers.h"
#include "include/private/SkDebug.h"
#include "include/private/SkDeque.h"
#include "include/private/SkFeatures.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTo.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlockAllocator.h"
#include "src/core/SkSafetyChecks.h"
#include "src/core/SkTSearch.h"
#include "src/core/SkUtils.h"
#include "src/partition_alloc/raw_ptr_exclusion.h"
#include "src/rust_bridge/gen/skia_rs_runtime_alloc.h"

#include <algorithm>
#include <array>
#include <cassert>
#include <climits>
#include <cstddef>
#include <cstdint>
#include <cstdlib>
#include <cstring>
#include <limits>
#include <new>
#include <utility>

#if defined(SK_BUILD_FOR_ANDROID_FRAMEWORK) && defined(__BIONIC__)
#include <malloc.h>
#endif

#if defined(SK_DEBUG) && defined(SK_BUILD_FOR_WIN)
#include <intrin.h>
#ifndef FAST_FAIL_FATAL_APP_EXIT
#define FAST_FAIL_FATAL_APP_EXIT 7
#endif
#endif

#ifdef SK_DEBUG
#include <vector>
#endif

namespace {

char* runtime_alloc_arena_end_chain(char*) { return nullptr; }

}  // namespace

// ===========================================================================
// 1. SkMemory_malloc.cpp
// ===========================================================================

void sk_abort_no_print() {
#if defined(SK_DEBUG) && defined(SK_BUILD_FOR_WIN)
    __fastfail(FAST_FAIL_FATAL_APP_EXIT);
#elif defined(__clang__)
    __builtin_trap();
#else
    abort();
#endif
}

void sk_out_of_memory(void) {
    SkDEBUGFAIL("sk_out_of_memory");
#if defined(SK_BUILD_FOR_AFL_FUZZ)
    exit(1);
#else
    abort();
#endif
}

void* sk_realloc_throw(void* addr, size_t size) {
    return skia_rs_runtime_alloc_realloc_throw(addr, size);
}

void sk_free(void* p) {
    if (p) {
        skia_rs_runtime_alloc_free(p);
    }
}

void* sk_malloc_flags(size_t size, unsigned flags) {
#if defined(SK_BUILD_FOR_ANDROID_FRAMEWORK) && defined(__BIONIC__)
    if (!(flags & SK_MALLOC_ZERO_INITIALIZE)) {
        (void)mallopt(M_THREAD_DISABLE_MEM_INIT, 1);
    }
    void* p = skia_rs_runtime_alloc_malloc_flags(size, flags);
    if (!(flags & SK_MALLOC_ZERO_INITIALIZE)) {
        (void)mallopt(M_THREAD_DISABLE_MEM_INIT, 0);
    }
    return p;
#else
    return skia_rs_runtime_alloc_malloc_flags(size, flags);
#endif
}

size_t sk_malloc_good_size(size_t size) {
    return skia_rs_runtime_alloc_malloc_good_size(size, alignof(std::max_align_t));
}

// ===========================================================================
// 2. SkMalloc.cpp
// ===========================================================================

void* sk_calloc_throw(size_t count, size_t elemSize) {
    return skia_rs_runtime_alloc_calloc_array_throw(count, elemSize);
}

void* sk_malloc_throw(size_t count, size_t elemSize) {
    return skia_rs_runtime_alloc_malloc_array_throw(count, elemSize);
}

void* sk_realloc_throw(void* buffer, size_t count, size_t elemSize) {
    return skia_rs_runtime_alloc_realloc_array_throw(buffer, count, elemSize);
}

void* sk_malloc_canfail(size_t count, size_t elemSize) {
#if defined(SK_BUILD_FOR_FUZZER)
    return sk_malloc_canfail(skia_rs_runtime_alloc_safe_mul(count, elemSize));
#else
    return skia_rs_runtime_alloc_malloc_array_canfail(count, elemSize);
#endif
}

// ===========================================================================
// 3. SkContainers.cpp
// ===========================================================================

SkSpan<std::byte> SkContainerAllocator::allocate(int capacity, double growthFactor) {
    SkASSERT(capacity >= 0);
    SkASSERT(growthFactor >= 1.0);
    SkASSERT_RELEASE(capacity <= fMaxCapacity);

    RuntimeAllocSpan span = skia_rs_runtime_alloc_container_allocate(
            fSizeOfT, fMaxCapacity, capacity, growthFactor, alignof(std::max_align_t));
    return SkSpan(static_cast<std::byte*>(span.data), span.size);
}

size_t SkContainerAllocator::roundUpCapacity(int64_t capacity) const {
    SkASSERT(capacity >= 0);
    return skia_rs_runtime_alloc_container_round_up_capacity(fMaxCapacity, capacity);
}

size_t SkContainerAllocator::growthFactorCapacity(int capacity, double growthFactor) const {
    SkASSERT(capacity >= 0);
    SkASSERT(growthFactor >= 1.0);
    return skia_rs_runtime_alloc_container_growth_factor_capacity(
            fMaxCapacity, capacity, growthFactor);
}

SkSpan<std::byte> sk_allocate_canfail(size_t size) {
#if defined(SK_BUILD_FOR_FUZZER)
    if (size == 0) {
        return {};
    }
    const size_t adjustedSize = sk_malloc_good_size(size);
    void* ptr = sk_malloc_canfail(adjustedSize);
    return SkSpan(static_cast<std::byte*>(ptr), ptr ? adjustedSize : 0);
#else
    RuntimeAllocSpan span =
            skia_rs_runtime_alloc_allocate_canfail(size, alignof(std::max_align_t));
    return SkSpan(static_cast<std::byte*>(span.data), span.size);
#endif
}

SkSpan<std::byte> sk_allocate_throw(size_t size) {
    RuntimeAllocSpan span =
            skia_rs_runtime_alloc_allocate_throw(size, alignof(std::max_align_t));
    return SkSpan(static_cast<std::byte*>(span.data), span.size);
}

void sk_report_container_overflow_and_die() {
    SK_ABORT("Requested capacity is too large.");
}

// ===========================================================================
// 4. SkTDArray.cpp (SkTDStorage)
// ===========================================================================

SkTDStorage::SkTDStorage(int sizeOfT) : fSizeOfT{sizeOfT} {
    static_assert(sizeof(SkTDStorage) == sizeof(RuntimeAllocTDStorage));
    static_assert(offsetof(SkTDStorage, fSizeOfT) == offsetof(RuntimeAllocTDStorage, size_of_t));
    static_assert(offsetof(SkTDStorage, fStorage) == offsetof(RuntimeAllocTDStorage, storage));
    static_assert(offsetof(SkTDStorage, fCapacity) == offsetof(RuntimeAllocTDStorage, capacity));
    static_assert(offsetof(SkTDStorage, fSize) == offsetof(RuntimeAllocTDStorage, size));
    SkASSERT(sizeOfT > 0);
}

SkTDStorage::SkTDStorage(const void* src, int size, int sizeOfT)
        : fSizeOfT{sizeOfT}
        , fCapacity{size}
        , fSize{size} {
    if (size > 0) {
        SkASSERT(sizeOfT > 0);
        SkASSERT(src != nullptr);
        skia_rs_runtime_alloc_td_init_copy(
                reinterpret_cast<RuntimeAllocTDStorage*>(this), src, size);
    }
}

SkTDStorage::SkTDStorage(const SkTDStorage& that)
        : SkTDStorage{that.fStorage, that.fSize, that.fSizeOfT} {}

SkTDStorage& SkTDStorage::operator=(const SkTDStorage& that) {
    skia_rs_runtime_alloc_td_copy_assign(
            reinterpret_cast<RuntimeAllocTDStorage*>(this),
            reinterpret_cast<const RuntimeAllocTDStorage*>(&that));
    return *this;
}

SkTDStorage::SkTDStorage(SkTDStorage&& that)
        : fSizeOfT{that.fSizeOfT}
        , fStorage(std::exchange(that.fStorage, nullptr))
        , fCapacity{that.fCapacity}
        , fSize{that.fSize} {}

SkTDStorage& SkTDStorage::operator=(SkTDStorage&& that) {
    if (this != &that) {
        this->~SkTDStorage();
        new (this) SkTDStorage{std::move(that)};
    }
    return *this;
}

SkTDStorage::~SkTDStorage() {
    if (fStorage) {
        skia_rs_runtime_alloc_td_destroy(reinterpret_cast<RuntimeAllocTDStorage*>(this));
    }
}

void SkTDStorage::reset() {
    const int sizeOfT = fSizeOfT;
    this->~SkTDStorage();
    new (this) SkTDStorage{sizeOfT};
}

void SkTDStorage::swap(SkTDStorage& that) {
    SkASSERT(fSizeOfT == that.fSizeOfT);
    using std::swap;
    swap(fStorage, that.fStorage);
    swap(fCapacity, that.fCapacity);
    swap(fSize, that.fSize);
}

void SkTDStorage::resize(int newSize) {
    SkASSERT(newSize >= 0);
    if (newSize <= fCapacity) {
        fSize = newSize;
        return;
    }
    skia_rs_runtime_alloc_td_resize(reinterpret_cast<RuntimeAllocTDStorage*>(this), newSize);
}

void SkTDStorage::reserve(int newCapacity) {
    SkASSERT(newCapacity >= 0);
    if (newCapacity <= fCapacity) {
        return;
    }
    skia_rs_runtime_alloc_td_reserve(reinterpret_cast<RuntimeAllocTDStorage*>(this), newCapacity);
}

void SkTDStorage::shrink_to_fit() {
    skia_rs_runtime_alloc_td_shrink_to_fit(reinterpret_cast<RuntimeAllocTDStorage*>(this));
}

void SkTDStorage::erase(int index, int count) {
    SkASSERT(count >= 0);
    SkASSERT(fSize >= count);
    SkASSERT(0 <= index && index <= fSize);
    skia_rs_runtime_alloc_td_erase(reinterpret_cast<RuntimeAllocTDStorage*>(this), index, count);
}

void SkTDStorage::removeShuffle(int index) {
    SkASSERT(fSize > 0);
    SkASSERT(0 <= index && index < fSize);
    skia_rs_runtime_alloc_td_remove_shuffle(reinterpret_cast<RuntimeAllocTDStorage*>(this), index);
}

void* SkTDStorage::prepend() {
    return this->insert(/*index=*/0);
}

void SkTDStorage::append() {
    if (fSize < fCapacity) {
        fSize++;
    } else {
        this->insert(fSize);
    }
}

void SkTDStorage::append(int count) {
    SkASSERT(count >= 0);
    if (count >= 0 && fCapacity - fSize >= count) {
        fSize += count;
        return;
    }
    skia_rs_runtime_alloc_td_append_count(reinterpret_cast<RuntimeAllocTDStorage*>(this), count);
}

void* SkTDStorage::append(const void* src, int count) {
    SkASSERT(count >= 0);
    if (count >= 0 && fCapacity - fSize >= count) {
        const int oldSize = fSize;
        fSize += count;
        if (!fStorage) {
            return nullptr;
        }
        void* dst = this->address(oldSize);
        if (count > 0 && src != nullptr) {
            std::memcpy(dst, src, this->bytes(count));
        }
        return dst;
    }
    return this->insert(fSize, count, src);
}

void* SkTDStorage::insert(int index) {
    return this->insert(index, /*count=*/1, nullptr);
}

void* SkTDStorage::insert(int index, int count, const void* src) {
    SkASSERT(0 <= index && index <= fSize);
    SkASSERT(count >= 0);
    return skia_rs_runtime_alloc_td_insert(
            reinterpret_cast<RuntimeAllocTDStorage*>(this), index, count, src);
}

bool operator==(const SkTDStorage& a, const SkTDStorage& b) {
    return skia_rs_runtime_alloc_td_equals(
            reinterpret_cast<const RuntimeAllocTDStorage*>(&a),
            reinterpret_cast<const RuntimeAllocTDStorage*>(&b));
}

int SkTDStorage::calculateSizeOrDie(int delta) {
    int outSize = 0;
    bool ok = skia_rs_runtime_alloc_td_calculate_size(fSize, delta, &outSize);
    SkASSERT_RELEASE(ok);
    return outSize;
}

void SkTDStorage::moveTail(int to, int tailStart, int tailEnd) {
    SkASSERT(0 <= to && to <= fSize);
    SkASSERT(0 <= tailStart && tailStart <= tailEnd && tailEnd <= fSize);
    skia_rs_runtime_alloc_td_move_tail(
            reinterpret_cast<RuntimeAllocTDStorage*>(this), to, tailStart, tailEnd);
}

void SkTDStorage::copySrc(int dstIndex, const void* src, int count) {
    SkASSERT(count > 0);
    skia_rs_runtime_alloc_td_copy_src(
            reinterpret_cast<RuntimeAllocTDStorage*>(this), dstIndex, src, count);
}

// ===========================================================================
// 5. SkTSearch.cpp
// ===========================================================================

int SkStrSearch(const char* const* base, int count, const char target[],
                size_t target_len, size_t elemSize) {
    SkASSERT(count <= 0 || base != nullptr);
    return skia_rs_runtime_alloc_str_search(base, count, target, target_len, elemSize);
}

int SkStrSearch(const char* const* base, int count, const char target[],
                size_t elemSize) {
    return SkStrSearch(base, count, target, strlen(target), elemSize);
}

int SkStrLCSearch(const char* const* base, int count, const char target[],
                  size_t len, size_t elemSize) {
    SkASSERT(target);
    return skia_rs_runtime_alloc_str_lc_search(base, count, target, len, elemSize);
}

int SkStrLCSearch(const char* const* base, int count, const char target[],
                  size_t elemSize) {
    return SkStrLCSearch(base, count, target, strlen(target), elemSize);
}

SkAutoAsciiToLC::SkAutoAsciiToLC(const char str[], size_t len) {
    skia_rs_runtime_alloc_ascii_to_lc(str, len, fStorage, STORAGE, &fLC, &fLength);
}

SkAutoAsciiToLC::~SkAutoAsciiToLC() {
    skia_rs_runtime_alloc_ascii_to_lc_free(fLC, fStorage);
}

// ===========================================================================
// 6. SkArenaAlloc.cpp
// ===========================================================================

SkArenaAlloc::SkArenaAlloc(char* block, size_t size, size_t firstHeapAllocation)
        : fDtorCursor{block}
        , fCursor{block}
        , fEnd{block + SkToU32(size)}
        , fFibonacciProgression{SkToU32(size), SkToU32(firstHeapAllocation)} {
    if (size < sizeof(Footer)) {
        fEnd = fCursor = fDtorCursor = nullptr;
    }

    if (fCursor != nullptr) {
        this->installFooter(runtime_alloc_arena_end_chain, 0);
        sk_asan_poison_memory_region(fCursor, fEnd - fCursor);
    }
}

SkArenaAlloc::~SkArenaAlloc() {
    RunDtorsOnBlock(fDtorCursor);
}

void SkArenaAlloc::installFooter(FooterAction* action, uint32_t padding) {
    assert(SkTFitsIn<uint8_t>(padding));
    this->installRaw(action);
    this->installRaw(static_cast<uint8_t>(padding));
    fDtorCursor = fCursor;
}

char* SkArenaAlloc::SkipPod(char* footerEnd) {
    char* objEnd = footerEnd - (sizeof(Footer) + sizeof(uint32_t));
    uint32_t skip;
    std::memcpy(&skip, objEnd, sizeof(uint32_t));
    return objEnd - skip;
}

void SkArenaAlloc::RunDtorsOnBlock(char* footerEnd) {
    while (footerEnd != nullptr) {
        FooterAction* action;
        uint8_t       padding;

        memcpy(&action,  footerEnd - sizeof(Footer),  sizeof(action));
        memcpy(&padding, footerEnd - sizeof(padding), sizeof(padding));

        footerEnd = action(footerEnd) - static_cast<ptrdiff_t>(padding);
    }
}

char* SkArenaAlloc::NextBlock(char* footerEnd) {
    char* objEnd = footerEnd - (sizeof(char*) + sizeof(Footer));
    char* next;
    memmove(&next, objEnd, sizeof(char*));
    RunDtorsOnBlock(next);
    sk_free(objEnd);
    return nullptr;
}

void SkArenaAlloc::ensureSpace(uint32_t size, uint32_t alignment) {
    uint32_t minAllocationSize = fFibonacciProgression.nextBlockSize();
    uint32_t allocationSize = 0;
    bool ok = skia_rs_runtime_alloc_arena_compute_block_size(
            size,
            alignment,
            minAllocationSize,
            static_cast<uint32_t>(sizeof(Footer)),
            static_cast<uint32_t>(sizeof(ptrdiff_t)),
            &allocationSize);
    AssertRelease(ok);

    char* newBlock = static_cast<char*>(sk_malloc_throw(allocationSize));

    auto previousDtor = fDtorCursor;
    fCursor = newBlock;
    fDtorCursor = newBlock;
    fEnd = fCursor + allocationSize;

    // poison the unused bytes in the block.
    sk_asan_poison_memory_region(fCursor, fEnd - fCursor);

    this->installRaw(previousDtor);
    this->installFooter(NextBlock, 0);
}

char* SkArenaAlloc::allocObjectWithFooter(uint32_t sizeIncludingFooter, uint32_t alignment) {
    for (;;) {
        RuntimeAllocArenaFooterPlan plan = skia_rs_runtime_alloc_arena_plan_object_with_footer(
                reinterpret_cast<uintptr_t>(fCursor),
                reinterpret_cast<uintptr_t>(fDtorCursor),
                reinterpret_cast<uintptr_t>(fEnd),
                sizeIncludingFooter,
                alignment,
                static_cast<uint32_t>(sizeof(Footer)));
        if (plan.needs_new_block) {
            this->ensureSpace(plan.total_size, alignment);
            continue;
        }
        char* objStart = reinterpret_cast<char*>(plan.obj_start);
        AssertRelease(static_cast<ptrdiff_t>(plan.total_size) <= fEnd - objStart);

        if (plan.needs_skip_footer) {
            this->installRaw(plan.skip_bytes);
            this->installFooter(SkipPod, 0);
        }
        return objStart;
    }
}

SkArenaAllocWithReset::SkArenaAllocWithReset(char* block,
                                             size_t size,
                                             size_t firstHeapAllocation)
        : SkArenaAlloc(block, size, firstHeapAllocation)
        , fFirstBlock{block}
        , fFirstSize{SkToU32(size)}
        , fFirstHeapAllocationSize{SkToU32(firstHeapAllocation)} {}

void SkArenaAllocWithReset::reset() {
    SK_SCOPED_DISABLE_PARTITION_ALLOC_SAFETY_CHECKS;

    char* const    firstBlock              = fFirstBlock;
    const uint32_t firstSize               = fFirstSize;
    const uint32_t firstHeapAllocationSize = fFirstHeapAllocationSize;
    this->~SkArenaAllocWithReset();
    new (this) SkArenaAllocWithReset{firstBlock, firstSize, firstHeapAllocationSize};
}

bool SkArenaAllocWithReset::isEmpty() {
    return this->cursor() == nullptr ||
           (fFirstBlock != nullptr && this->cursor() == fFirstBlock + sizeof(Footer));
}

// SkFibonacci47 is the first 47 Fibonacci numbers. Fib(47) is the largest value less than 2 ^ 32.
std::array<const uint32_t, 47> SkFibonacci47 {
                1,         1,          2,          3,          5,          8,
               13,        21,         34,         55,         89,        144,
              233,       377,        610,        987,       1597,       2584,
             4181,      6765,      10946,      17711,      28657,      46368,
            75025,    121393,     196418,     317811,     514229,     832040,
          1346269,   2178309,    3524578,    5702887,    9227465,   14930352,
         24157817,  39088169,   63245986,  102334155,  165580141,  267914296,
        433494437, 701408733, 1134903170, 1836311903, 2971215073,
};

// ===========================================================================
// 7. SkBlockAllocator.cpp
// ===========================================================================

SkBlockAllocator::SkBlockAllocator(GrowthPolicy policy, size_t blockIncrementBytes,
                                   size_t additionalPreallocBytes)
        : fTail(&fHead)
        , fBlockIncrement(skia_rs_runtime_alloc_block_encode_increment(
                blockIncrementBytes, kAddressAlign))
        , fGrowthPolicy(static_cast<uint64_t>(policy))
        , fN0(0)
        , fN1(1)
        , fHead(/*prev=*/nullptr, static_cast<int>(additionalPreallocBytes + BaseHeadBlockSize())) {
    RuntimeAllocBlockGrowthState st =
            skia_rs_runtime_alloc_block_initial_growth(static_cast<uint32_t>(policy));
    fN0 = st.n0;
    fN1 = st.n1;
    SkASSERT(fBlockIncrement >= 1);
    SkASSERT(additionalPreallocBytes <= kMaxAllocationSize);
}

SkBlockAllocator::Block::Block(Block* prev, int allocationSize)
        : fNext(nullptr)
        , fPrev(prev)
        , fSize(allocationSize)
        , fCursor(kDataStart)
        , fMetadata(0)
        , fAllocatorMetadata(0) {
    SkASSERT(allocationSize >= static_cast<int>(sizeof(Block)));
    SkDEBUGCODE(fSentinel = kAssignedMarker;)

    this->poisonRange(kDataStart, fSize);
}

SkBlockAllocator::Block::~Block() {
    this->unpoisonRange(kDataStart, fSize);

    SkASSERT(fSentinel == kAssignedMarker);
    SkDEBUGCODE(fSentinel = kFreedMarker;)
}

size_t SkBlockAllocator::totalSize() const {
    size_t size = offsetof(SkBlockAllocator, fHead) + this->scratchBlockSize();
    for (const Block* b : this->blocks()) {
        size += b->fSize;
    }
    SkASSERT(size >= this->preallocSize());
    return size;
}

size_t SkBlockAllocator::totalUsableSpace() const {
    size_t size = this->scratchBlockSize();
    if (size > 0) {
        size -= kDataStart;
    }
    for (const Block* b : this->blocks()) {
        size += (b->fSize - kDataStart);
    }
    SkASSERT(size >= this->preallocUsableSpace());
    return size;
}

size_t SkBlockAllocator::totalSpaceInUse() const {
    size_t size = 0;
    for (const Block* b : this->blocks()) {
        size += (b->fCursor - kDataStart);
    }
    SkASSERT(size <= this->totalUsableSpace());
    return size;
}

SkBlockAllocator::Block* SkBlockAllocator::findOwningBlock(const void* p) {
    uintptr_t ptr = reinterpret_cast<uintptr_t>(p);
    for (Block* b : this->rblocks()) {
        uintptr_t lowerBound = reinterpret_cast<uintptr_t>(b) + kDataStart;
        uintptr_t upperBound = reinterpret_cast<uintptr_t>(b) + b->fSize;
        if (lowerBound <= ptr && ptr < upperBound) {
            SkASSERT(b->fSentinel == kAssignedMarker);
            return b;
        }
    }
    return nullptr;
}

void SkBlockAllocator::releaseBlock(Block* block) {
    if (block == &fHead) {
        block->fCursor = kDataStart;
        block->fMetadata = 0;
        block->poisonRange(kDataStart, block->fSize);
    } else {
        SkASSERT(block->fPrev);
        block->fPrev->fNext = block->fNext;
        if (block->fNext) {
            SkASSERT(fTail != block);
            block->fNext->fPrev = block->fPrev;
        } else {
            SkASSERT(fTail == block);
            fTail = block->fPrev;
        }

        if (this->scratchBlockSize() < block->fSize) {
            SkASSERT(block != fHead.fPrev);
            if (fHead.fPrev) {
                delete fHead.fPrev;
            }
            block->markAsScratch();
            fHead.fPrev = block;
        } else {
            delete block;
        }
    }

    RuntimeAllocBlockGrowthState st{
        static_cast<uint32_t>(fGrowthPolicy),
        static_cast<uint32_t>(fN0),
        static_cast<uint32_t>(fN1),
    };
    skia_rs_runtime_alloc_block_undo_growth(&st);
    fN0 = st.n0;
    fN1 = st.n1;

    SkASSERT(fN1 >= 1);
}

void SkBlockAllocator::stealHeapBlocks(SkBlockAllocator* other) {
    Block* toSteal = other->fHead.fNext;
    if (toSteal) {
        SkASSERT(other->fTail != &other->fHead);
        toSteal->fPrev = fTail;
        fTail->fNext = toSteal;
        fTail = other->fTail;
        other->fTail = &other->fHead;
        other->fHead.fNext = nullptr;
    }
}

void SkBlockAllocator::reset() {
    for (Block* b : this->rblocks()) {
        if (b == &fHead) {
            fTail = b;
            b->fNext = nullptr;
            b->fCursor = kDataStart;
            b->fMetadata = 0;
            b->fAllocatorMetadata = 0;
            b->poisonRange(kDataStart, b->fSize);
            this->resetScratchSpace();
        } else {
            delete b;
        }
    }
    SkASSERT(fTail == &fHead && fHead.fNext == nullptr && fHead.fPrev == nullptr &&
             fHead.metadata() == 0 && fHead.fCursor == kDataStart);

    RuntimeAllocBlockGrowthState st =
            skia_rs_runtime_alloc_block_initial_growth(static_cast<uint32_t>(fGrowthPolicy));
    fN0 = st.n0;
    fN1 = st.n1;
}

void SkBlockAllocator::resetScratchSpace() {
    if (fHead.fPrev) {
        delete fHead.fPrev;
        fHead.fPrev = nullptr;
    }
}

void SkBlockAllocator::addBlock(int minSize, int maxSize) {
    SkASSERT(minSize > static_cast<int>(sizeof(Block)) && minSize <= maxSize);

    int allocSize;
    void* mem = nullptr;
    if (this->scratchBlockSize() >= minSize) {
        SkASSERT(fHead.fPrev->isScratch());
        allocSize = fHead.fPrev->fSize;
        mem = fHead.fPrev;
        fHead.fPrev = nullptr;
    } else {
        RuntimeAllocBlockGrowthState st{
            static_cast<uint32_t>(fGrowthPolicy),
            static_cast<uint32_t>(fN0),
            static_cast<uint32_t>(fN1),
        };
        allocSize = skia_rs_runtime_alloc_block_next_size(
                &st,
                static_cast<uint16_t>(fBlockIncrement),
                static_cast<int32_t>(kAddressAlign),
                minSize,
                maxSize);
        fN0 = st.n0;
        fN1 = st.n1;
    }

    if (!mem) {
        mem = operator new(allocSize);
    }
    fTail->fNext = new (mem) Block(fTail, allocSize);
    fTail = fTail->fNext;
}

#ifdef SK_DEBUG
void SkBlockAllocator::validate() const {
    std::vector<const Block*> blocks;
    const Block* prev = nullptr;
    for (const Block* block : this->blocks()) {
        blocks.push_back(block);

        SkASSERT(kAssignedMarker == block->fSentinel);
        if (block == &fHead) {
            SkASSERT(!prev && (!fHead.fPrev || fHead.fPrev->isScratch()));
        } else {
            SkASSERT(prev == block->fPrev);
        }
        if (prev) {
            SkASSERT(prev->fNext == block);
        }

        SkASSERT(block->fSize >= static_cast<int>(sizeof(Block)));
        SkASSERT(block->fCursor >= kDataStart);
        SkASSERT(block->fCursor <= block->fSize);

        prev = block;
    }
    SkASSERT(prev == fTail);
    SkASSERT(!blocks.empty());
    SkASSERT(blocks[0] == &fHead);

    size_t j = blocks.size();
    for (const Block* b : this->rblocks()) {
        SkASSERT(b == blocks[j - 1]);
        j--;
    }
    SkASSERT(j == 0);
}
#endif

// ===========================================================================
// 8. SkDeque.cpp
// ===========================================================================

struct SkDeque::Block {
    RAW_PTR_EXCLUSION Block* fNext;
    RAW_PTR_EXCLUSION Block* fPrev;
    char* fBegin;
    char* fEnd;
    char* fStop;
};

SkDeque::SkDeque(size_t elemSize, int allocCount) {
    static_assert(sizeof(SkDeque::Block) == sizeof(RuntimeAllocDequeBlock));
    static_assert(offsetof(SkDeque::Block, fNext) == offsetof(RuntimeAllocDequeBlock, next));
    static_assert(offsetof(SkDeque::Block, fPrev) == offsetof(RuntimeAllocDequeBlock, prev));
    static_assert(offsetof(SkDeque::Block, fBegin) == offsetof(RuntimeAllocDequeBlock, begin));
    static_assert(offsetof(SkDeque::Block, fEnd) == offsetof(RuntimeAllocDequeBlock, end));
    static_assert(offsetof(SkDeque::Block, fStop) == offsetof(RuntimeAllocDequeBlock, stop));

    static_assert(sizeof(SkDeque) == sizeof(RuntimeAllocDequeState));
    static_assert(offsetof(SkDeque, fFront) == offsetof(RuntimeAllocDequeState, front));
    static_assert(offsetof(SkDeque, fBack) == offsetof(RuntimeAllocDequeState, back));
    static_assert(offsetof(SkDeque, fFrontBlock) == offsetof(RuntimeAllocDequeState, front_block));
    static_assert(offsetof(SkDeque, fBackBlock) == offsetof(RuntimeAllocDequeState, back_block));
    static_assert(offsetof(SkDeque, fElemSize) == offsetof(RuntimeAllocDequeState, elem_size));
    static_assert(offsetof(SkDeque, fInitialStorage) ==
                  offsetof(RuntimeAllocDequeState, initial_storage));
    static_assert(offsetof(SkDeque, fCount) == offsetof(RuntimeAllocDequeState, count));
    static_assert(offsetof(SkDeque, fAllocCount) == offsetof(RuntimeAllocDequeState, alloc_count));

    SkASSERT(allocCount >= 1);
    skia_rs_runtime_alloc_deque_init(
            reinterpret_cast<RuntimeAllocDequeState*>(this), elemSize, nullptr, 0, allocCount);
}

SkDeque::SkDeque(size_t elemSize, void* storage, size_t storageSize, int allocCount) {
    SkASSERT(storageSize == 0 || storage != nullptr);
    SkASSERT(allocCount >= 1);
    skia_rs_runtime_alloc_deque_init(
            reinterpret_cast<RuntimeAllocDequeState*>(this),
            elemSize,
            storage,
            storageSize,
            allocCount);
}

SkDeque::~SkDeque() {
    skia_rs_runtime_alloc_deque_destroy(reinterpret_cast<RuntimeAllocDequeState*>(this));
}

void* SkDeque::push_front() {
    return skia_rs_runtime_alloc_deque_push_front(
            reinterpret_cast<RuntimeAllocDequeState*>(this));
}

void* SkDeque::push_back() {
    return skia_rs_runtime_alloc_deque_push_back(
            reinterpret_cast<RuntimeAllocDequeState*>(this));
}

void SkDeque::pop_front() {
    SkASSERT(fCount > 0);
    skia_rs_runtime_alloc_deque_pop_front(reinterpret_cast<RuntimeAllocDequeState*>(this));
}

void SkDeque::pop_back() {
    SkASSERT(fCount > 0);
    skia_rs_runtime_alloc_deque_pop_back(reinterpret_cast<RuntimeAllocDequeState*>(this));
}

int SkDeque::numBlocksAllocated() const {
    return skia_rs_runtime_alloc_deque_num_blocks_allocated(
            reinterpret_cast<const RuntimeAllocDequeState*>(this));
}

SkDeque::Block* SkDeque::allocateBlock(int allocCount) {
    return reinterpret_cast<Block*>(
            skia_rs_runtime_alloc_deque_allocate_block(fElemSize, allocCount));
}

void SkDeque::freeBlock(Block* block) {
    skia_rs_runtime_alloc_deque_free_block(reinterpret_cast<RuntimeAllocDequeBlock*>(block));
}

SkDeque::Iter::Iter() : fCurBlock(nullptr), fPos(nullptr), fElemSize(0) {
    static_assert(sizeof(SkDeque::Iter) == sizeof(RuntimeAllocDequeIter));
    static_assert(offsetof(SkDeque::Iter, fCurBlock) == offsetof(RuntimeAllocDequeIter, cur_block));
    static_assert(offsetof(SkDeque::Iter, fPos) == offsetof(RuntimeAllocDequeIter, pos));
    static_assert(offsetof(SkDeque::Iter, fElemSize) == offsetof(RuntimeAllocDequeIter, elem_size));
}

SkDeque::Iter::Iter(const SkDeque& d, IterStart startLoc) {
    this->reset(d, startLoc);
}

void* SkDeque::Iter::next() {
    char* pos = fPos;
    if (pos) {
        char* next = pos + fElemSize;
        if (next != fCurBlock->fEnd) {
            fPos = next;
            return pos;
        }
        return skia_rs_runtime_alloc_deque_iter_next(
                reinterpret_cast<RuntimeAllocDequeIter*>(this));
    }
    return nullptr;
}

void* SkDeque::Iter::prev() {
    char* pos = fPos;
    if (pos) {
        if (pos > fCurBlock->fBegin) {
            fPos = pos - fElemSize;
            return pos;
        }
        return skia_rs_runtime_alloc_deque_iter_prev(
                reinterpret_cast<RuntimeAllocDequeIter*>(this));
    }
    return nullptr;
}

void SkDeque::Iter::reset(const SkDeque& d, IterStart startLoc) {
    skia_rs_runtime_alloc_deque_iter_reset(
            reinterpret_cast<RuntimeAllocDequeIter*>(this),
            reinterpret_cast<const RuntimeAllocDequeState*>(&d),
            startLoc != kFront_IterStart);
}

// ===========================================================================
// 9. SkUtils.cpp (SkHexadecimalDigits)
// ===========================================================================

const char SkHexadecimalDigits::gUpper[16] =
    { '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F' };
const char SkHexadecimalDigits::gLower[16] =
    { '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f' };
