/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for Phase 6A.2 (`skia-rs-runtime-sync`) replacing all 11 files:
//   1. src/core/SkSpinlock.cpp
//   2. src/core/SkSemaphore.cpp
//   3. src/core/SkSharedMutex.cpp
//   4. src/core/SkThreadID.cpp
//   5. src/core/SkTime.cpp
//   6. src/core/SkCpu.cpp
//   7. src/core/SkExecutor.cpp
//   8. src/core/SkExecutors.cpp
//   9. src/core/SkTaskGroup.cpp
//  10. src/core/SkIDChangeListener.cpp
//  11. src/core/SkSharedState.cpp

#include "include/core/SkContextOptions.h"
#include "include/core/SkExecutor.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFeatures.h"
#include "include/private/SkIDChangeListener.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnce.h"
#include "include/private/SkSemaphore.h"
#include "include/private/SkThreadAnnotations.h"
#include "include/private/SkThreadID.h"
#include "src/core/SkCpu.h"
#include "src/core/SkExecutors.h"
#include "src/core/SkNoDestructor.h"
#include "src/core/SkSharedMutex.h"
#include "src/core/SkSharedState.h"
#include "src/core/SkSpinlock.h"
#include "src/core/SkStrikeCache.h"
#include "src/core/SkSynchronizedResourceCache.h"
#include "src/core/SkTaskGroup.h"
#include "src/core/SkTime.h"
#include "src/core/SkTypefaceCache.h"
#include "src/rust_bridge/gen/skia_rs_runtime_sync.h"

#if defined(SK_USE_DISCARDABLE_SCALEDIMAGECACHE)
#include "include/private/chromium/SkDiscardableMemory.h"
#endif

#include <atomic>
#include <cinttypes>
#include <cstddef>
#include <cstdint>
#include <functional>
#include <memory>
#include <utility>

static_assert(sizeof(std::atomic<bool>) == sizeof(uint8_t),
              "std::atomic<bool> layout must match uint8_t");
static_assert(sizeof(std::atomic<int>) == sizeof(int32_t),
              "std::atomic<int> layout must match int32_t");
static_assert(sizeof(std::atomic<int32_t>) == sizeof(int32_t),
              "std::atomic<int32_t> layout must match int32_t");

// Verify SkX64 bit flags match skia_rs_runtime_sync::cpu::x64 bit-for-bit.
static_assert(SkX64::SSE1 == (1u << 0));
static_assert(SkX64::SSE2 == (1u << 1));
static_assert(SkX64::SSE3 == (1u << 2));
static_assert(SkX64::SSSE3 == (1u << 3));
static_assert(SkX64::SSE41 == (1u << 4));
static_assert(SkX64::SSE42 == (1u << 5));
static_assert(SkX64::AVX == (1u << 6));
static_assert(SkX64::F16C == (1u << 7));
static_assert(SkX64::FMA == (1u << 8));
static_assert(SkX64::AVX2 == (1u << 9));
static_assert(SkX64::BMI1 == (1u << 10));
static_assert(SkX64::BMI2 == (1u << 11));
static_assert(SkX64::AVX512F == (1u << 12));
static_assert(SkX64::AVX512DQ == (1u << 13));
static_assert(SkX64::AVX512IFMA == (1u << 14));
static_assert(SkX64::AVX512PF == (1u << 15));
static_assert(SkX64::AVX512ER == (1u << 16));
static_assert(SkX64::AVX512CD == (1u << 17));
static_assert(SkX64::AVX512BW == (1u << 18));
static_assert(SkX64::AVX512VL == (1u << 19));
static_assert(SkX64::ERMS == (1u << 20));
static_assert(SkLoongArch::SX == (1u << 0));
static_assert(SkLoongArch::ASX == (1u << 1));

// ============================================================================
// TSan RWLock annotations (matching src/core/SkSharedMutex.cpp)
// ============================================================================

#if !defined(__has_feature)
#define RUNTIME_SYNC_HAS_FEATURE(x) 0
#else
#define RUNTIME_SYNC_HAS_FEATURE(x) __has_feature(x)
#endif

#if RUNTIME_SYNC_HAS_FEATURE(thread_sanitizer)
#define RUNTIME_SYNC_ANNOTATE_RWLOCK_CREATE(lock) \
    AnnotateRWLockCreate(__FILE__, __LINE__, lock)
#define RUNTIME_SYNC_ANNOTATE_RWLOCK_DESTROY(lock) \
    AnnotateRWLockDestroy(__FILE__, __LINE__, lock)
#define RUNTIME_SYNC_ANNOTATE_RWLOCK_ACQUIRED(lock, is_w) \
    AnnotateRWLockAcquired(__FILE__, __LINE__, lock, is_w)
#define RUNTIME_SYNC_ANNOTATE_RWLOCK_RELEASED(lock, is_w) \
    AnnotateRWLockReleased(__FILE__, __LINE__, lock, is_w)

#if defined(DYNAMIC_ANNOTATIONS_WANT_ATTRIBUTE_WEAK)
#if defined(__GNUC__)
#define RUNTIME_SYNC_TSAN_WEAK __attribute__((weak))
#else
#error weak annotations are not supported for your compiler
#endif
#else
#define RUNTIME_SYNC_TSAN_WEAK
#endif

extern "C" {
void AnnotateRWLockCreate(const char* file, int line,
                          const volatile void* lock) RUNTIME_SYNC_TSAN_WEAK;
void AnnotateRWLockDestroy(const char* file, int line,
                           const volatile void* lock) RUNTIME_SYNC_TSAN_WEAK;
void AnnotateRWLockAcquired(const char* file, int line,
                            const volatile void* lock, long is_w) RUNTIME_SYNC_TSAN_WEAK;
void AnnotateRWLockReleased(const char* file, int line,
                            const volatile void* lock, long is_w) RUNTIME_SYNC_TSAN_WEAK;
}
#else
#define RUNTIME_SYNC_ANNOTATE_RWLOCK_CREATE(lock)
#define RUNTIME_SYNC_ANNOTATE_RWLOCK_DESTROY(lock)
#define RUNTIME_SYNC_ANNOTATE_RWLOCK_ACQUIRED(lock, is_w)
#define RUNTIME_SYNC_ANNOTATE_RWLOCK_RELEASED(lock, is_w)
#endif

// ============================================================================
// Bridge-local helpers (anonymous namespace with unique names for unity builds)
// ============================================================================

namespace {

void runtime_sync_run_std_fn(void* ctx) {
    auto* fn = static_cast<std::function<void()>*>(ctx);
    (*fn)();
}

void runtime_sync_drop_std_fn(void* ctx) {
    delete static_cast<std::function<void()>*>(ctx);
}

template <typename T>
struct RuntimeSyncWorkTraits;

template <>
struct RuntimeSyncWorkTraits<std::function<void()>> {
    static void Execute(const std::function<void()>& fn) { fn(); }

    static void Enqueue(RuntimeSyncThreadPool* pool, std::function<void()> work, int workList) {
        if (!work) {
            return;
        }
        auto* boxed = new std::function<void()>(std::move(work));
        skia_rs_runtime_sync_thread_pool_add(
                pool, runtime_sync_run_std_fn, runtime_sync_drop_std_fn, boxed, workList);
    }
};

template <>
struct RuntimeSyncWorkTraits<SkExecutorCallbackWork> {
    static void Execute(SkExecutorCallbackWork w) { w.fCallback(w.fContext); }

    static void Enqueue(RuntimeSyncThreadPool* pool, SkExecutorCallbackWork work, int workList) {
        if (!work.fCallback) {
            return;
        }
        skia_rs_runtime_sync_thread_pool_add(
                pool, work.fCallback, nullptr, work.fContext, workList);
    }
};

template <typename ExecutorType>
class RuntimeSyncRustThreadPool final : public ExecutorType {
public:
    using Traits = RuntimeSyncWorkTraits<typename ExecutorType::WorkType>;

    RuntimeSyncRustThreadPool(RuntimeSyncQueueOrder order,
                              int numWorkLists,
                              int threads,
                              bool allowBorrowing)
            : fPool(skia_rs_runtime_sync_thread_pool_new(
                      order, numWorkLists, threads, allowBorrowing)) {}

    ~RuntimeSyncRustThreadPool() override {
        skia_rs_runtime_sync_thread_pool_free(fPool);
    }

    void add(typename ExecutorType::WorkType work, int workList) override {
        Traits::Enqueue(fPool, std::move(work), workList);
    }

    void add(typename ExecutorType::WorkType work) override {
        this->add(std::move(work), /* workList= */ 0);
    }

    void borrow() override {
        skia_rs_runtime_sync_thread_pool_borrow(fPool);
    }

private:
    RuntimeSyncThreadPool* fPool;
};

template <typename ExecutorType>
class RuntimeSyncTrivialExecutor final : public ExecutorType {
public:
    using Traits = RuntimeSyncWorkTraits<typename ExecutorType::WorkType>;

    void add(typename ExecutorType::WorkType work, int /* workList */) override {
        Traits::Execute(work);
    }

    void add(typename ExecutorType::WorkType work) override {
        Traits::Execute(work);
    }
};

template <typename ExecutorType>
ExecutorType& runtime_sync_trivial_executor() {
    static SkNoDestructor<RuntimeSyncTrivialExecutor<ExecutorType>> executor;
    return *executor;
}

using RuntimeSyncListenerArray = skia_private::STArray<1, sk_sp<SkIDChangeListener>>;

bool runtime_sync_id_listener_should_deregister(void* ctx, size_t idx) {
    auto* arr = static_cast<RuntimeSyncListenerArray*>(ctx);
    return (*arr)[static_cast<int>(idx)]->shouldDeregister();
}

void runtime_sync_id_listener_swap_remove(void* ctx, size_t idx) {
    auto* arr = static_cast<RuntimeSyncListenerArray*>(ctx);
    arr->removeShuffle(static_cast<int>(idx));
}

void runtime_sync_id_listener_notify_changed(void* ctx, size_t idx) {
    auto* arr = static_cast<RuntimeSyncListenerArray*>(ctx);
    (*arr)[static_cast<int>(idx)]->changed();
}

}  // namespace

// ============================================================================
// 1. SkSpinlock (`src/core/SkSpinlock.cpp`)
// ============================================================================

void SkSpinlock::contendedAcquire() {
    SK_POTENTIALLY_BLOCKING_REGION_BEGIN;
    skia_rs_runtime_sync_spinlock_contended_acquire(reinterpret_cast<uint8_t*>(&fLocked));
    SK_POTENTIALLY_BLOCKING_REGION_END;
}

// ============================================================================
// 2. SkSemaphore (`src/core/SkSemaphore.cpp`)
// ============================================================================

SkSemaphore::~SkSemaphore() {
    if (fOSSemaphore) {
        skia_rs_runtime_sync_semaphore_free(reinterpret_cast<RuntimeSyncSemaphore*>(fOSSemaphore));
    }
}

void SkSemaphore::osSignal(int n) {
    fOSSemaphoreOnce([this] {
        fOSSemaphore = reinterpret_cast<OSSemaphore*>(skia_rs_runtime_sync_semaphore_new(0));
    });
    skia_rs_runtime_sync_semaphore_signal(
            reinterpret_cast<RuntimeSyncSemaphore*>(fOSSemaphore), n);
}

void SkSemaphore::osWait() {
    fOSSemaphoreOnce([this] {
        fOSSemaphore = reinterpret_cast<OSSemaphore*>(skia_rs_runtime_sync_semaphore_new(0));
    });
    skia_rs_runtime_sync_semaphore_wait(reinterpret_cast<RuntimeSyncSemaphore*>(fOSSemaphore));
}

bool SkSemaphore::try_wait() {
    return skia_rs_runtime_sync_semaphore_try_wait_atomic(reinterpret_cast<int32_t*>(&fCount));
}

// ============================================================================
// 3. SkSharedMutex (`src/core/SkSharedMutex.cpp`)
// ============================================================================

#ifdef SK_DEBUG

class SkSharedMutex::ThreadIDSet {
public:
    ThreadIDSet() : fHandle(skia_rs_runtime_sync_shared_mutex_new()) {}
    ~ThreadIDSet() { skia_rs_runtime_sync_shared_mutex_free(fHandle); }

    RuntimeSyncSharedMutex* handle() const { return fHandle; }

private:
    RuntimeSyncSharedMutex* fHandle;
};

SkSharedMutex::SkSharedMutex() : fCurrentShared(new ThreadIDSet) {
    RUNTIME_SYNC_ANNOTATE_RWLOCK_CREATE(this);
}

SkSharedMutex::~SkSharedMutex() {
    RUNTIME_SYNC_ANNOTATE_RWLOCK_DESTROY(this);
}

void SkSharedMutex::acquire() {
    SkThreadID threadID(SkGetThreadID());
    RuntimeSyncSharedMutexStatus status =
            skia_rs_runtime_sync_shared_mutex_acquire(fCurrentShared->handle(), threadID);
    if (status == RuntimeSyncSharedMutexStatus_AlreadyHoldsShared) {
        SkDEBUGFAILF("Thread %" PRIx64 " already has an shared lock\n",
                     static_cast<uint64_t>(threadID));
    } else if (status == RuntimeSyncSharedMutexStatus_AlreadyHoldsExclusive) {
        SkDEBUGFAILF("Thread %" PRIx64 " already has an exclusive lock\n",
                     static_cast<uint64_t>(threadID));
    }
    RUNTIME_SYNC_ANNOTATE_RWLOCK_ACQUIRED(this, 1);
}

void SkSharedMutex::release() {
    RUNTIME_SYNC_ANNOTATE_RWLOCK_RELEASED(this, 1);
    SkThreadID threadID(SkGetThreadID());
    RuntimeSyncSharedMutexStatus status =
            skia_rs_runtime_sync_shared_mutex_release(fCurrentShared->handle(), threadID);
    if (status != RuntimeSyncSharedMutexStatus_Ok) {
        SkDEBUGFAILF("Thread %" PRIx64 " did not have the lock held.\n",
                     static_cast<uint64_t>(threadID));
    }
}

void SkSharedMutex::assertHeld() const {
    SkThreadID threadID(SkGetThreadID());
    SkASSERT(skia_rs_runtime_sync_shared_mutex_is_held(fCurrentShared->handle(), threadID));
}

void SkSharedMutex::acquireShared() {
    SkThreadID threadID(SkGetThreadID());
    RuntimeSyncSharedMutexStatus status =
            skia_rs_runtime_sync_shared_mutex_acquire_shared(fCurrentShared->handle(), threadID);
    if (status == RuntimeSyncSharedMutexStatus_AlreadyWaitingShared) {
        SkDEBUGFAILF("Thread %" PRIx64 " was already waiting!\n",
                     static_cast<uint64_t>(threadID));
    } else if (status == RuntimeSyncSharedMutexStatus_AlreadyHoldsShared) {
        SkDEBUGFAILF("Thread %" PRIx64 " already holds a shared lock!\n",
                     static_cast<uint64_t>(threadID));
    }
    RUNTIME_SYNC_ANNOTATE_RWLOCK_ACQUIRED(this, 0);
}

void SkSharedMutex::releaseShared() {
    RUNTIME_SYNC_ANNOTATE_RWLOCK_RELEASED(this, 0);
    SkThreadID threadID(SkGetThreadID());
    RuntimeSyncSharedMutexStatus status =
            skia_rs_runtime_sync_shared_mutex_release_shared(fCurrentShared->handle(), threadID);
    if (status != RuntimeSyncSharedMutexStatus_Ok) {
        SkDEBUGFAILF("Thread %" PRIx64 " does not hold a shared lock.\n",
                     static_cast<uint64_t>(threadID));
    }
}

void SkSharedMutex::assertHeldShared() const {
    SkThreadID threadID(SkGetThreadID());
    SkASSERT(skia_rs_runtime_sync_shared_mutex_is_held_shared(
            fCurrentShared->handle(), threadID));
}

#else

// Bit-packed atomic counts matching upstream `src/core/SkSharedMutex.cpp`:
// - [0..9]   Shared: active shared lock holders.
// - [10..19] WaitingExclusive: threads holding or waiting for an exclusive lock.
// - [20..29] WaitingShared: readers blocked behind an exclusive lock.
static constexpr int kRuntimeSyncSharedMutexLogThreadCount = 10;

enum : int32_t {
    kRuntimeSyncSharedOffset           = (0 * kRuntimeSyncSharedMutexLogThreadCount),
    kRuntimeSyncWaitingExclusiveOffset = (1 * kRuntimeSyncSharedMutexLogThreadCount),
    kRuntimeSyncWaitingSharedOffset    = (2 * kRuntimeSyncSharedMutexLogThreadCount),
    kRuntimeSyncSharedMask =
            ((1 << kRuntimeSyncSharedMutexLogThreadCount) - 1) << kRuntimeSyncSharedOffset,
    kRuntimeSyncWaitingExclusiveMask = ((1 << kRuntimeSyncSharedMutexLogThreadCount) - 1)
                                       << kRuntimeSyncWaitingExclusiveOffset,
    kRuntimeSyncWaitingSharedMask =
            ((1 << kRuntimeSyncSharedMutexLogThreadCount) - 1) << kRuntimeSyncWaitingSharedOffset,
};

SkSharedMutex::SkSharedMutex() : fQueueCounts(0) {
    RUNTIME_SYNC_ANNOTATE_RWLOCK_CREATE(this);
}

SkSharedMutex::~SkSharedMutex() {
    RUNTIME_SYNC_ANNOTATE_RWLOCK_DESTROY(this);
}

void SkSharedMutex::acquire() {
    // Increment the count of exclusive queue waiters.
    int32_t oldQueueCounts = fQueueCounts.fetch_add(1 << kRuntimeSyncWaitingExclusiveOffset,
                                                    std::memory_order_acquire);

    // If there are no other exclusive waiters and no shared threads are running then run,
    // else wait on the Rust-backed semaphore.
    if ((oldQueueCounts & kRuntimeSyncWaitingExclusiveMask) > 0 ||
        (oldQueueCounts & kRuntimeSyncSharedMask) > 0) {
        fExclusiveQueue.wait();
    }
    RUNTIME_SYNC_ANNOTATE_RWLOCK_ACQUIRED(this, 1);
}

void SkSharedMutex::release() {
    RUNTIME_SYNC_ANNOTATE_RWLOCK_RELEASED(this, 1);

    int32_t oldQueueCounts = fQueueCounts.load(std::memory_order_relaxed);
    int32_t waitingShared;
    int32_t newQueueCounts;
    do {
        newQueueCounts = oldQueueCounts;

        // Decrement exclusive waiters.
        newQueueCounts -= 1 << kRuntimeSyncWaitingExclusiveOffset;

        // The number of threads waiting to acquire a shared lock.
        waitingShared =
                (oldQueueCounts & kRuntimeSyncWaitingSharedMask) >> kRuntimeSyncWaitingSharedOffset;

        // If there are any, move all shared waiters to active shared readers.
        if (waitingShared > 0) {
            newQueueCounts &= ~kRuntimeSyncWaitingSharedMask;
            newQueueCounts |= waitingShared << kRuntimeSyncSharedOffset;
        }
    } while (!fQueueCounts.compare_exchange_strong(oldQueueCounts, newQueueCounts,
                                                   std::memory_order_release,
                                                   std::memory_order_relaxed));

    if (waitingShared > 0) {
        // Run all waiting shared readers.
        fSharedQueue.signal(waitingShared);
    } else if ((newQueueCounts & kRuntimeSyncWaitingExclusiveMask) > 0) {
        // Run a single exclusive waiter.
        fExclusiveQueue.signal();
    }
}

void SkSharedMutex::acquireShared() {
    int32_t oldQueueCounts = fQueueCounts.load(std::memory_order_relaxed);
    int32_t newQueueCounts;
    do {
        newQueueCounts = oldQueueCounts;
        // If there are waiting exclusives then this shared lock waits, else it runs.
        if ((newQueueCounts & kRuntimeSyncWaitingExclusiveMask) > 0) {
            newQueueCounts += 1 << kRuntimeSyncWaitingSharedOffset;
        } else {
            newQueueCounts += 1 << kRuntimeSyncSharedOffset;
        }
    } while (!fQueueCounts.compare_exchange_strong(oldQueueCounts, newQueueCounts,
                                                   std::memory_order_acquire,
                                                   std::memory_order_relaxed));

    // If there are waiting exclusives, wait until the exclusive holder releases.
    if ((newQueueCounts & kRuntimeSyncWaitingExclusiveMask) > 0) {
        fSharedQueue.wait();
    }
    RUNTIME_SYNC_ANNOTATE_RWLOCK_ACQUIRED(this, 0);
}

void SkSharedMutex::releaseShared() {
    RUNTIME_SYNC_ANNOTATE_RWLOCK_RELEASED(this, 0);

    // Decrement the shared count.
    int32_t oldQueueCounts =
            fQueueCounts.fetch_sub(1 << kRuntimeSyncSharedOffset, std::memory_order_release);

    // If shared count is going to zero (old count == 1) and there are exclusive waiters,
    // wake a single exclusive waiter.
    if (((oldQueueCounts & kRuntimeSyncSharedMask) >> kRuntimeSyncSharedOffset) == 1 &&
        (oldQueueCounts & kRuntimeSyncWaitingExclusiveMask) > 0) {
        fExclusiveQueue.signal();
    }
}

#endif  // SK_DEBUG

// ============================================================================
// 4. SkThreadID (`src/core/SkThreadID.cpp`)
// ============================================================================

SkThreadID SkGetThreadID() {
    return skia_rs_runtime_sync_get_thread_id();
}

// ============================================================================
// 5. SkTime (`src/core/SkTime.cpp`)
// ============================================================================

double SkTime::GetNSecs() {
    return skia_rs_runtime_sync_time_get_nsecs();
}

// ============================================================================
// 6. SkCpu (`src/core/SkCpu.cpp`)
// ============================================================================

uint32_t SkCpu::gCachedFeatures = 0;

void SkCpu::CacheRuntimeFeatures() {
    static SkOnce once;
    once([] { gCachedFeatures = skia_rs_runtime_sync_cpu_detect_features(); });
}

// ============================================================================
// 7 & 8. SkExecutors & SkExecutor (`src/core/SkExecutors.cpp`, `src/core/SkExecutor.cpp`)
// ============================================================================

template <typename ExecutorType>
ExecutorType* SkExecutors<ExecutorType>::gDefaultExecutor = nullptr;

template <typename ExecutorType>
std::unique_ptr<ExecutorType> SkExecutors<ExecutorType>::MakeFIFOThreadPool(
        int threads, bool allowBorrowing) {
    return std::make_unique<RuntimeSyncRustThreadPool<ExecutorType>>(
            RuntimeSyncQueueOrder_Fifo, /* numWorkLists= */ 1, threads, allowBorrowing);
}

template <typename ExecutorType>
std::unique_ptr<ExecutorType> SkExecutors<ExecutorType>::MakeLIFOThreadPool(
        int threads, bool allowBorrowing) {
    return std::make_unique<RuntimeSyncRustThreadPool<ExecutorType>>(
            RuntimeSyncQueueOrder_Lifo, /* numWorkLists= */ 1, threads, allowBorrowing);
}

template <typename ExecutorType>
std::unique_ptr<ExecutorType> SkExecutors<ExecutorType>::MakeMultiListFIFOThreadPool(
        int numWorkLists, int threads, bool allowBorrowing) {
    return std::make_unique<RuntimeSyncRustThreadPool<ExecutorType>>(
            RuntimeSyncQueueOrder_Fifo, numWorkLists, threads, allowBorrowing);
}

template <typename ExecutorType>
std::unique_ptr<ExecutorType> SkExecutors<ExecutorType>::MakeMultiListLIFOThreadPool(
        int numWorkLists, int threads, bool allowBorrowing) {
    return std::make_unique<RuntimeSyncRustThreadPool<ExecutorType>>(
            RuntimeSyncQueueOrder_Lifo, numWorkLists, threads, allowBorrowing);
}

template <typename ExecutorType>
ExecutorType& SkExecutors<ExecutorType>::GetDefault() {
    if (gDefaultExecutor) {
        return *gDefaultExecutor;
    }
    return runtime_sync_trivial_executor<ExecutorType>();
}

template <typename ExecutorType>
void SkExecutors<ExecutorType>::SetDefault(ExecutorType* executor) {
    gDefaultExecutor = executor;
}

template <typename ExecutorType>
SkExecutors<ExecutorType>::Enabler::Enabler(int threads) {
    if (threads) {
        fThreadPool = MakeLIFOThreadPool(threads);
        SetDefault(fThreadPool.get());
    }
}

template <typename ExecutorType>
SkExecutors<ExecutorType>::Enabler::~Enabler() {
    if (fThreadPool) {
        SetDefault(nullptr);
    }
}

template class SkExecutors<SkFunctionalExecutor>;
template class SkExecutors<SkCallbackExecutor>;

void SkExecutor::SetDefault(SkExecutor* executor) {
    SkFunctionalExecutors::SetDefault(executor);
}

template class SK_API SkExecutorBase<std::function<void()>>;
template class SK_API SkExecutorBase<SkExecutorCallbackWork>;

// ============================================================================
// 9. SkTaskGroup (`src/core/SkTaskGroup.cpp`)
// ============================================================================

SkTaskGroup::SkTaskGroup(SkFunctionalExecutor& executor) : fPending(0), fExecutor(executor) {}

void SkTaskGroup::add(std::function<void()> work, int workList) {
    fPending.fetch_add(+1, std::memory_order_relaxed);
    fExecutor->add(
            [this, originalWork{std::move(work)}] {
                originalWork();
                fPending.fetch_add(-1, std::memory_order_release);
            },
            workList);
}

bool SkTaskGroup::done() const {
    return fPending.load(std::memory_order_acquire) == 0;
}

void SkTaskGroup::wait() {
    while (!this->done()) {
        fExecutor->borrow();
    }
}

// ============================================================================
// 10. SkIDChangeListener (`src/core/SkIDChangeListener.cpp`)
// ============================================================================

SkIDChangeListener::SkIDChangeListener() : fShouldDeregister(false) {}

SkIDChangeListener::~SkIDChangeListener() = default;

SkIDChangeListener::List::List() = default;

SkIDChangeListener::List::~List() {
    // No mutex needed during destruction (matching upstream SkIDChangeListener.cpp).
    skia_rs_runtime_sync_id_listener_list_notify(
            static_cast<size_t>(fListeners.size()),
            runtime_sync_id_listener_should_deregister,
            runtime_sync_id_listener_notify_changed,
            &fListeners);
}

void SkIDChangeListener::List::add(sk_sp<SkIDChangeListener> listener) {
    if (!listener) {
        return;
    }
    SkASSERT(!listener->shouldDeregister());

    SkAutoMutexExclusive lock(fMutex);
    skia_rs_runtime_sync_id_listener_list_prune(
            static_cast<size_t>(fListeners.size()),
            runtime_sync_id_listener_should_deregister,
            runtime_sync_id_listener_swap_remove,
            &fListeners);
    fListeners.push_back(std::move(listener));
}

int SkIDChangeListener::List::count() const {
    SkAutoMutexExclusive lock(fMutex);
    return fListeners.size();
}

void SkIDChangeListener::List::changed() {
    SkAutoMutexExclusive lock(fMutex);
    skia_rs_runtime_sync_id_listener_list_notify(
            static_cast<size_t>(fListeners.size()),
            runtime_sync_id_listener_should_deregister,
            runtime_sync_id_listener_notify_changed,
            &fListeners);
    fListeners.clear();
}

void SkIDChangeListener::List::reset() {
    SkAutoMutexExclusive lock(fMutex);
    fListeners.clear();
}

// ============================================================================
// 11. SkSharedState (`src/core/SkSharedState.cpp`)
// ============================================================================

SkSharedState::SkSharedState(const SkContextOptions& options) {
    RuntimeSyncSharedStateConfig rawCfg{
            options.fTypefaceCacheCountLimit,
            options.fFontCacheCountLimit,
            options.fFontCacheLimit,
            options.fResourceCacheTotalByteLimit,
            options.fResourceCacheSingleAllocationByteLimit,
    };
    RuntimeSyncSharedStateConfig cfg =
            skia_rs_runtime_sync_shared_state_normalize_config(&rawCfg);

#if defined(SK_USE_DISCARDABLE_SCALEDIMAGECACHE)
    fResourceCache = std::make_unique<SkSynchronizedResourceCache>(SkDiscardableMemory::Create);
#else
    fResourceCache =
            std::make_unique<SkSynchronizedResourceCache>(cfg.resource_cache_total_byte_limit);
#endif

    fStrikeCache = std::make_unique<SkStrikeCache>();
    fTypefaceCache = std::make_unique<SkTypefaceCache>();
    fTypefaceCacheCountLimit = cfg.typeface_cache_count_limit;

    fResourceCache->setSingleAllocationByteLimit(cfg.resource_cache_single_allocation_byte_limit);
    fStrikeCache->setCacheCountLimit(cfg.font_cache_count_limit);
    fStrikeCache->setCacheSizeLimit(cfg.font_cache_limit);
}

SkSharedState::~SkSharedState() = default;

size_t SkSharedState::fontCacheLimit() const { return fStrikeCache->getCacheSizeLimit(); }

size_t SkSharedState::setFontCacheLimit(size_t bytes) {
    return fStrikeCache->setCacheSizeLimit(bytes);
}

size_t SkSharedState::fontCacheUsed() const { return fStrikeCache->getTotalMemoryUsed(); }

int SkSharedState::fontCacheCountLimit() const { return fStrikeCache->getCacheCountLimit(); }

int SkSharedState::setFontCacheCountLimit(int count) {
    return fStrikeCache->setCacheCountLimit(count);
}

int SkSharedState::fontCacheCountUsed() const { return fStrikeCache->getCacheCountUsed(); }

void SkSharedState::purgeFontCache() { fStrikeCache->purgeAll(); }

void SkSharedState::purgePinnedFontCache() { fStrikeCache->purgePinned(); }

size_t SkSharedState::resourceCacheTotalBytesUsed() const {
    return fResourceCache->getTotalBytesUsed();
}

size_t SkSharedState::resourceCacheTotalByteLimit() const {
    return fResourceCache->getTotalByteLimit();
}

size_t SkSharedState::setResourceCacheTotalByteLimit(size_t newLimit) {
    return fResourceCache->setTotalByteLimit(newLimit);
}

size_t SkSharedState::resourceCacheSingleAllocationByteLimit() const {
    return fResourceCache->getSingleAllocationByteLimit();
}

size_t SkSharedState::setResourceCacheSingleAllocationByteLimit(size_t newLimit) {
    return fResourceCache->setSingleAllocationByteLimit(newLimit);
}

void SkSharedState::purgeResourceCache() { fResourceCache->purgeAll(); }
