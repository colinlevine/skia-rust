/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.19 C++/Rust FFI bridge (GlobalCache, ResourceProvider,
// ThreadSafeResourceProvider, SharedContext):
// Replaces 4 C++ files under `src/gpu/graphite/`:
//   GlobalCache.cpp
//   ResourceProvider.cpp
//   ThreadSafeResourceProvider.cpp
//   SharedContext.cpp

#include "include/core/SkSamplingOptions.h"
#include "include/core/SkTileMode.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/GlobalResourceStats.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/ComputePipeline.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/GlobalCache.h"
#include "src/gpu/graphite/GpuWorkSubmission.h"
#include "src/gpu/graphite/GraphicsPipeline.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/PipelineCreationTask.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/Resource.h"
#include "src/gpu/graphite/ResourceCache.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/Sampler.h"
#include "src/gpu/graphite/SerializationUtils.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/TextureUtils.h"
#include "src/gpu/graphite/ThreadSafeResourceProvider.h"
#include "src/gpu/graphite/buffer/Buffer.h"
#include "src/sksl/SkSLCompiler.h"

#if defined(SK_ENABLE_SPARSE_STRIPS)
#include "src/gpu/graphite/sparse_strips/MSAA_LUT.h"
#endif

#include <cstddef>
#include <cstdint>
#include <limits>
#include <vector>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(skgpu::graphite::Layout::kInvalid) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Layout::kStd140) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::Layout::kStd140_F16) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::Layout::kStd430) == 3);
static_assert(static_cast<uint8_t>(skgpu::graphite::Layout::kStd430_F16) == 4);
static_assert(static_cast<uint8_t>(skgpu::graphite::Layout::kMetal) == 5);

namespace {

struct RsPipelineStats {
    int32_t graphics_cache_hits;
    int32_t graphics_cache_misses;
    int32_t graphics_cache_additions;
    int32_t graphics_races;
    int32_t graphics_purges;
    uint32_t normal_preempted_by_precompile;
    uint32_t unpreempted_precompile_pipelines;
    uint32_t purged_unused_precompiled_pipelines;
    uint32_t pipeline_uses_in_epoch;
};

static inline skgpu::graphite::GlobalCache::PipelineStats from_rs_stats(const RsPipelineStats& s) {
    skgpu::graphite::GlobalCache::PipelineStats out{};
#if defined(GPU_TEST_UTILS)
    out.fGraphicsCacheHits = s.graphics_cache_hits;
    out.fGraphicsCacheMisses = s.graphics_cache_misses;
    out.fGraphicsCacheAdditions = s.graphics_cache_additions;
    out.fGraphicsRaces = s.graphics_races;
    out.fGraphicsPurges = s.graphics_purges;
#endif
    out.fNormalPreemptedByPrecompile = s.normal_preempted_by_precompile;
    out.fUnpreemptedPrecompilePipelines = s.unpreempted_precompile_pipelines;
    out.fPurgedUnusedPrecompiledPipelines = s.purged_unused_precompiled_pipelines;
    out.fPipelineUsesInEpoch = s.pipeline_uses_in_epoch;
    return out;
}

#if defined(GPU_TEST_UTILS)
constexpr int kGlobalGraphicsPipelineCacheSizeLimit = 1 << 13;
constexpr int kGlobalComputePipelineCacheSizeLimit = 256;
#else
constexpr int kGlobalGraphicsPipelineCacheSizeLimit = 512;
constexpr int kGlobalComputePipelineCacheSizeLimit = 256;
#endif

#if SK_HISTOGRAMS_ENABLED
[[maybe_unused]] static constexpr int kPipelineCreationRaceCount = 4;
#endif

}  // anonymous namespace

extern "C" {

// GlobalCache FFI
void skia_rs_graphite_core_global_cache_create(size_t gc_id);
void skia_rs_graphite_core_global_cache_destroy(size_t gc_id);
RsPipelineStats skia_rs_graphite_core_global_cache_stats(size_t gc_id);
uint16_t skia_rs_graphite_core_global_cache_epoch(size_t gc_id);
void skia_rs_graphite_core_global_cache_force_next_epoch_overflow(size_t gc_id);
void skia_rs_graphite_core_global_cache_on_hit(size_t gc_id,
                                               bool for_precompile,
                                               bool from_precompile,
                                               bool was_used,
                                               uint16_t pipeline_epoch,
                                               bool* out_update_epoch,
                                               uint16_t* out_new_epoch,
                                               bool* out_mark_used);
void skia_rs_graphite_core_global_cache_on_miss(size_t gc_id,
                                                bool want_comp_id,
                                                uint32_t* out_comp_id);
void skia_rs_graphite_core_global_cache_on_added(size_t gc_id,
                                                 bool from_precompile,
                                                 uint16_t* out_mark_epoch,
                                                 bool* out_mark_used);
int32_t skia_rs_graphite_core_global_cache_on_race(size_t gc_id,
                                                   bool winner_from_precompile,
                                                   bool loser_from_precompile);
void skia_rs_graphite_core_global_cache_on_log_purge(size_t gc_id,
                                                     bool from_precompile,
                                                     bool was_used);
void skia_rs_graphite_core_global_cache_on_purged(size_t gc_id);
void skia_rs_graphite_core_global_cache_report_cache_stats(size_t gc_id,
                                                           uint32_t* out_uses,
                                                           bool* out_wrapped);
size_t skia_rs_graphite_core_global_cache_dynamic_samplers(bool supports_clamp_to_border,
                                                           uint32_t* out_descs,
                                                           size_t cap);

// SharedContext & ResourceProvider FFI
uint8_t skia_rs_graphite_core_shared_ctx_binding_layout(bool storage_support,
                                                        uint8_t storage_layout,
                                                        uint8_t uniform_layout);
bool skia_rs_graphite_core_shared_ctx_is_protected(bool protected_support);
bool skia_rs_graphite_core_provider_dimensions_valid(int32_t max_tex_size, int32_t w, int32_t h);
uint16_t skia_rs_graphite_core_provider_build_buffer_key_words(size_t size,
                                                               uint32_t buf_type,
                                                               uint32_t access_pattern,
                                                               uint32_t* out_words);

}  // extern "C"

namespace skgpu::graphite {

// ============================================================================
// 1. GlobalCache (`src/gpu/graphite/GlobalCache.cpp`)
// ============================================================================

GlobalCache::GlobalCache()
        : fGraphicsPipelineCache(kGlobalGraphicsPipelineCacheSizeLimit, this)
        , fComputePipelineCache(kGlobalComputePipelineCacheSizeLimit)
        , fDynamicSamplers({})
#if defined(SK_ENABLE_SPARSE_STRIPS)
        , fMSAAMaskLUT(GenerateMSAALUT())
#endif
{
    skia_rs_graphite_core_global_cache_create(reinterpret_cast<size_t>(this));
}

GlobalCache::~GlobalCache() {
    SkDEBUGCODE(SkAutoSpinlock lock{fSpinLock});
    SkASSERT(fGraphicsPipelineCache.count() == 0);
    SkASSERT(fComputePipelineCache.count() == 0);
    SkASSERT(fStaticResource.empty());
    SkASSERT(fDynamicSamplers[0] == nullptr);
    skia_rs_graphite_core_global_cache_destroy(reinterpret_cast<size_t>(this));
}

void GlobalCache::setPipelineCallback(PipelineCallbackContext context,
                                      PipelineCallback callback,
                                      DeprecatedPipelineCallback deprecatedCallback) {
    SkASSERT(!fPipelineCallbackContext && !fPipelineCallback && !fDeprecatedPipelineCallback);
    fPipelineCallbackContext = context;
    fPipelineCallback = callback;
    fDeprecatedPipelineCallback = deprecatedCallback;
}

void GlobalCache::invokePipelineCallback(ContextOptions::PipelineCacheOp op,
                                         const GraphicsPipeline* pipeline,
                                         sk_sp<SkData> serializedKey) {
    if (fPipelineCallback) {
        (*fPipelineCallback)(fPipelineCallbackContext,
                             op,
                             pipeline->getLabel().c_str(),
                             pipeline->getPipelineInfo().fUniqueKeyHash,
                             pipeline->fromPrecompile(),
                             std::move(serializedKey));
    } else if (fDeprecatedPipelineCallback && serializedKey) {
        (*fDeprecatedPipelineCallback)(fPipelineCallbackContext, std::move(serializedKey));
    }
}

void GlobalCache::deleteResources() {
    SkAutoSpinlock lock{fSpinLock};

    for (int i = 0; i < kNumDynamicSamplers; ++i) {
        fDynamicSamplers[i] = nullptr;
    }
#if defined(GPU_TEST_UTILS)
    fStaticVertexBuffer = nullptr;
#endif

    fGraphicsPipelineCache.reset();
    fComputePipelineCache.reset();
    fStaticResource.clear();
}

bool GlobalCache::initializeDynamicSamplers(ResourceProvider* resourceProvider, const Caps* caps) {
    SkAutoSpinlock lock{fSpinLock};
    SkASSERT(fDynamicSamplers[0] == nullptr);

    const bool supportsClampToBorder = caps->clampToBorderSupport();
    uint32_t descs[kNumDynamicSamplers];
    size_t count = skia_rs_graphite_core_global_cache_dynamic_samplers(
            supportsClampToBorder, descs, kNumDynamicSamplers);

    for (size_t i = 0; i < count; ++i) {
        SamplerDesc dynamicDesc{descs[i], 0, 0};
        SkASSERT(!dynamicDesc.isImmutable() && dynamicDesc.asSpan().size() == 1);
        sk_sp<Sampler> sampler = resourceProvider->findOrCreateCompatibleSampler(dynamicDesc);
        if (!sampler) {
            return false;
        }
        fStaticResource.emplace_back(sampler);
        fDynamicSamplers[dynamicDesc.desc()] = sampler.get();
    }

    return true;
}

void GlobalCache::LogPurge(void* context, const UniqueKey& key, sk_sp<GraphicsPipeline>* p) {
    GlobalCache* gc = static_cast<GlobalCache*>(context);
    skia_rs_graphite_core_global_cache_on_log_purge(
            reinterpret_cast<size_t>(gc), (*p)->fromPrecompile(), (*p)->wasUsed());

#if defined(SK_PIPELINE_LIFETIME_LOGGING)
    static const char* kNames[2][2] = {{"BadPurgedN", "BadPurgedP"}, {"PurgedN", "PurgedP"}};
    TRACE_EVENT_INSTANT2(
            "skia.gpu",
            TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[(*p)->wasUsed()][(*p)->fromPrecompile()])),
            TRACE_EVENT_SCOPE_THREAD,
            "key",
            key.hash(),
            "compilationID",
            (*p)->getPipelineInfo().fCompilationID);
#endif
}

sk_sp<GraphicsPipeline> GlobalCache::findGraphicsPipeline(
        const UniqueKey& key,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t* compilationID) {
    bool forPrecompile =
            SkToBool(pipelineCreationFlags & PipelineCreationFlags::kForPrecompilation);

    sk_sp<GraphicsPipeline> result;
    {
        SkAutoSpinlock lock{fSpinLock};

        sk_sp<GraphicsPipeline>* entry = fGraphicsPipelineCache.find(key);
        if (entry) {
            result = *entry;

            if (result->didAsyncCompilationFail()) SK_UNLIKELY {
                this->removeGraphicsPipeline(result.get());
                return nullptr;
            }

            bool updateEpoch = false;
            uint16_t newEpoch = 0;
            bool markUsed = false;
            skia_rs_graphite_core_global_cache_on_hit(reinterpret_cast<size_t>(this),
                                                      forPrecompile,
                                                      result->fromPrecompile(),
                                                      result->wasUsed(),
                                                      result->epoch(),
                                                      &updateEpoch,
                                                      &newEpoch,
                                                      &markUsed);
            if (updateEpoch) {
                result->markEpoch(newEpoch);
            }
            if (markUsed) {
                result->updateAccessTime();
                result->markUsed();
            }

#if defined(SK_PIPELINE_LIFETIME_LOGGING)
            static const char* kNames[2] = {"CacheHitForN", "CacheHitForP"};
            TRACE_EVENT_INSTANT2("skia.gpu",
                                 TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[forPrecompile])),
                                 TRACE_EVENT_SCOPE_THREAD,
                                 "key",
                                 key.hash(),
                                 "compilationID",
                                 result->getPipelineInfo().fCompilationID);
#endif
        } else {
            skia_rs_graphite_core_global_cache_on_miss(
                    reinterpret_cast<size_t>(this), compilationID != nullptr, compilationID);
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
            if (compilationID) {
                static const char* kNames[2] = {"CacheMissForN", "CacheMissForP"};
                TRACE_EVENT_INSTANT2("skia.gpu",
                                     TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[forPrecompile])),
                                     TRACE_EVENT_SCOPE_THREAD,
                                     "key",
                                     key.hash(),
                                     "compilationID",
                                     *compilationID);
            }
#endif
        }
    }

    if (result) {
        this->invokePipelineCallback(ContextOptions::PipelineCacheOp::kPipelineFound, result.get());
    }

    return result;
}

std::pair<sk_sp<GraphicsPipeline>, bool> GlobalCache::addGraphicsPipeline(
        const UniqueKey& key, sk_sp<GraphicsPipeline> pipeline) {
    SkAutoSpinlock lock{fSpinLock};

    sk_sp<GraphicsPipeline>* entry = fGraphicsPipelineCache.find(key);
    if (!entry) {
        entry = fGraphicsPipelineCache.insert(key, std::move(pipeline));

        SkASSERT((*entry)->epoch() == 0);
        uint16_t markEpoch = 0;
        bool markUsed = false;
        skia_rs_graphite_core_global_cache_on_added(
                reinterpret_cast<size_t>(this), (*entry)->fromPrecompile(), &markEpoch, &markUsed);

        (*entry)->markEpoch(markEpoch);
        if (markUsed) {
            (*entry)->updateAccessTime();
            (*entry)->markUsed();
        }

#if defined(SK_PIPELINE_LIFETIME_LOGGING)
        static const char* kNames[2] = {"AddedN", "AddedP"};
        TRACE_EVENT_INSTANT2("skia.gpu",
                             TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[(*entry)->fromPrecompile()])),
                             TRACE_EVENT_SCOPE_THREAD,
                             "key",
                             key.hash(),
                             "compilationID",
                             (*entry)->getPipelineInfo().fCompilationID);
#endif

        return {*entry, true};
    } else {
        [[maybe_unused]] int race = skia_rs_graphite_core_global_cache_on_race(
                reinterpret_cast<size_t>(this),
                (*entry)->fromPrecompile(),
                pipeline->fromPrecompile());

#if defined(SK_PIPELINE_LIFETIME_LOGGING)
        static const char* kNames[4] = {
                "NWonRaceOverN", "NWonRaceOverP", "PWonRaceOverN", "PWonRaceOverP"};
        TRACE_EVENT_INSTANT2("skia.gpu",
                             TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[race])),
                             TRACE_EVENT_SCOPE_THREAD,
                             "key",
                             key.hash(),
                             "compilationID",
                             pipeline->getPipelineInfo().fCompilationID);
#endif

        SK_HISTOGRAM_ENUMERATION("Graphite.PipelineCreationRace", race, kPipelineCreationRaceCount);
        return {*entry, false};
    }
}

void GlobalCache::removeGraphicsPipeline(const GraphicsPipeline* pipeline) {
    skia_private::STArray<1, skgpu::UniqueKey> toRemove;
    fGraphicsPipelineCache.foreach(
            [&toRemove, pipeline](const UniqueKey* key, const sk_sp<GraphicsPipeline>* inCache) {
                if ((*inCache).get() == pipeline) {
                    toRemove.push_back(*key);
                }
            });

    SkASSERT(toRemove.size() <= 1);
    for (const skgpu::UniqueKey& k : toRemove) {
        fGraphicsPipelineCache.remove(k);
    }
}

void GlobalCache::purgePipelinesNotUsedSince(StdSteadyClock::time_point purgeTime) {
    SkAutoSpinlock lock{fSpinLock};

    skia_private::TArray<skgpu::UniqueKey> toRemove;
    fGraphicsPipelineCache.foreach(
            [&toRemove, purgeTime](const UniqueKey* key, const sk_sp<GraphicsPipeline>* pipeline) {
                if ((*pipeline)->lastAccessTime() < purgeTime) {
                    toRemove.push_back(*key);
                }
            });

    for (const skgpu::UniqueKey& k : toRemove) {
        skia_rs_graphite_core_global_cache_on_purged(reinterpret_cast<size_t>(this));
        fGraphicsPipelineCache.remove(k);
    }
}

void GlobalCache::reportPrecompileStats() {
    SkAutoSpinlock lock{fSpinLock};

    uint32_t numUnusedInCache = 0;
    fGraphicsPipelineCache.foreach(
            [&numUnusedInCache](const UniqueKey*, const sk_sp<GraphicsPipeline>* pipeline) {
                if (!(*pipeline)->wasUsed()) {
                    SkASSERT((*pipeline)->fromPrecompile());
                    ++numUnusedInCache;
                }
            });

    [[maybe_unused]] RsPipelineStats s =
            skia_rs_graphite_core_global_cache_stats(reinterpret_cast<size_t>(this));
    SK_HISTOGRAM_CUSTOM_EXACT_LINEAR("Graphite.Precompile.NormalPreemptedByPrecompile",
                                     s.normal_preempted_by_precompile,
                                     1,
                                     51,
                                     52);
    SK_HISTOGRAM_CUSTOM_EXACT_LINEAR("Graphite.Precompile.UnpreemptedPrecompilePipelines",
                                     s.unpreempted_precompile_pipelines,
                                     100,
                                     150,
                                     52);
    SK_HISTOGRAM_CUSTOM_EXACT_LINEAR("Graphite.Precompile.UnusedPrecompiledPipelines",
                                     s.purged_unused_precompiled_pipelines + numUnusedInCache,
                                     50,
                                     100,
                                     52);
}

void GlobalCache::reportCacheStats() {
    SkAutoSpinlock lock{fSpinLock};

    uint32_t usesInEpoch = 0;
    bool wrapped = false;
    skia_rs_graphite_core_global_cache_report_cache_stats(
            reinterpret_cast<size_t>(this), &usesInEpoch, &wrapped);

    SK_HISTOGRAM_CUSTOM_EXACT_LINEAR(
            "Graphite.PipelineCache.PipelineUsesInEpoch", usesInEpoch, 1, 1001, 102);

    if (wrapped) {
        fGraphicsPipelineCache.foreach([](const UniqueKey*, const sk_sp<GraphicsPipeline>* p) {
            (*p)->markEpoch(0);
        });
    }
    fEpochCounter = skia_rs_graphite_core_global_cache_epoch(reinterpret_cast<size_t>(this));
}

#if defined(GPU_TEST_UTILS)
int GlobalCache::numGraphicsPipelines() const {
    SkAutoSpinlock lock{fSpinLock};
    return fGraphicsPipelineCache.count();
}

void GlobalCache::resetGraphicsPipelines() {
    SkAutoSpinlock lock{fSpinLock};
    fGraphicsPipelineCache.reset();
}

void GlobalCache::forEachGraphicsPipeline(
        const std::function<void(const UniqueKey&, const GraphicsPipeline*)>& fn) {
    SkAutoSpinlock lock{fSpinLock};
    fGraphicsPipelineCache.foreach(
            [&](const UniqueKey* k, const sk_sp<GraphicsPipeline>* v) { fn(*k, v->get()); });
}

uint16_t GlobalCache::getEpoch() const {
    SkAutoSpinlock lock{fSpinLock};
    return skia_rs_graphite_core_global_cache_epoch(reinterpret_cast<size_t>(this));
}

void GlobalCache::forceNextEpochOverflow() {
    SkAutoSpinlock lock{fSpinLock};
    skia_rs_graphite_core_global_cache_force_next_epoch_overflow(reinterpret_cast<size_t>(this));
    fEpochCounter = std::numeric_limits<uint16_t>::max();
}

void GlobalCache::testingOnly_SetStaticVertexInfo(
        skia_private::TArray<StaticVertexCopyRanges> vertBufferInfo, const Buffer* vertBuffer) {
    SkAutoSpinlock lock{fSpinLock};
    fStaticVertexInfo = vertBufferInfo;
    fStaticVertexBuffer = vertBuffer;
}

SkSpan<const GlobalCache::StaticVertexCopyRanges> GlobalCache::getStaticVertexCopyRanges() const {
    SkAutoSpinlock lock{fSpinLock};
    return SkSpan<const GlobalCache::StaticVertexCopyRanges>(fStaticVertexInfo);
}

sk_sp<Buffer> GlobalCache::getStaticVertexBuffer() {
    SkAutoSpinlock lock{fSpinLock};
    return sk_ref_sp(fStaticVertexBuffer);
}
#endif

#if defined(SK_DEBUG)
bool GlobalCache::isResourceTracked(const Resource* resource) const {
    SkAutoSpinlock lock{fSpinLock};
    for (const sk_sp<Resource>& staticResource : fStaticResource) {
        if (resource == staticResource.get()) {
            return true;
        }
    }
    return false;
}
#endif

GlobalCache::PipelineStats GlobalCache::getStats() const {
    SkAutoSpinlock lock{fSpinLock};
    return from_rs_stats(
            skia_rs_graphite_core_global_cache_stats(reinterpret_cast<size_t>(this)));
}

sk_sp<ComputePipeline> GlobalCache::findComputePipeline(const UniqueKey& key) {
    SkAutoSpinlock lock{fSpinLock};
    sk_sp<ComputePipeline>* entry = fComputePipelineCache.find(key);
    return entry ? *entry : nullptr;
}

sk_sp<ComputePipeline> GlobalCache::addComputePipeline(const UniqueKey& key,
                                                       sk_sp<ComputePipeline> pipeline) {
    SkAutoSpinlock lock{fSpinLock};
    sk_sp<ComputePipeline>* entry = fComputePipelineCache.find(key);
    if (!entry) {
        entry = fComputePipelineCache.insert(key, std::move(pipeline));
    }
    return *entry;
}

void GlobalCache::addStaticResource(sk_sp<Resource> resource) {
    SkAutoSpinlock lock{fSpinLock};
    fStaticResource.push_back(std::move(resource));
}

// ============================================================================
// 2. ResourceProvider (`src/gpu/graphite/ResourceProvider.cpp`)
// ============================================================================

ResourceProvider::ResourceProvider(SharedContext* sharedContext,
                                   SingleOwner* singleOwner,
                                   uint32_t recorderID,
                                   size_t resourceBudget)
        : fSharedContext(sharedContext)
        , fResourceCache(ResourceCache::Make(singleOwner, recorderID, resourceBudget)) {}

ResourceProvider::~ResourceProvider() { fResourceCache->shutdown(); }

sk_sp<ComputePipeline> ResourceProvider::findOrCreateComputePipeline(
        const ComputePipelineDesc& pipelineDesc) {
    auto globalCache = fSharedContext->globalCache();
    UniqueKey pipelineKey = fSharedContext->caps()->makeComputePipelineKey(pipelineDesc);
    sk_sp<ComputePipeline> pipeline = globalCache->findComputePipeline(pipelineKey);
    if (!pipeline) {
        pipeline = this->createComputePipeline(pipelineDesc);
        if (pipeline) {
            pipeline = globalCache->addComputePipeline(pipelineKey, std::move(pipeline));
        }
    }
    return pipeline;
}

sk_sp<Texture> ResourceProvider::findOrCreateShareableTexture(SkISize dimensions,
                                                              const TextureInfo& info,
                                                              std::string_view label) {
    return this->findOrCreateTexture(dimensions, info, label, Budgeted::kYes, Shareable::kYes);
}

sk_sp<Texture> ResourceProvider::findOrCreateNonShareableTexture(SkISize dimensions,
                                                                 const TextureInfo& info,
                                                                 std::string_view label,
                                                                 Budgeted budgeted) {
    return this->findOrCreateTexture(dimensions, info, label, budgeted, Shareable::kNo);
}

sk_sp<Texture> ResourceProvider::findOrCreateScratchTexture(
        SkISize dimensions,
        const TextureInfo& info,
        std::string_view label,
        const ResourceCache::ScratchResourceSet& unavailable) {
    return this->findOrCreateTexture(
            dimensions, info, label, Budgeted::kYes, Shareable::kScratch, &unavailable);
}

sk_sp<Texture> ResourceProvider::findOrCreateTexture(
        SkISize dimensions,
        const TextureInfo& info,
        std::string_view label,
        Budgeted budgeted,
        Shareable shareable,
        const ResourceCache::ScratchResourceSet* unavailable) {
    SkASSERT(shareable == Shareable::kNo || budgeted == Budgeted::kYes);
    SkASSERT(shareable != Shareable::kScratch || SkToBool(unavailable));

    static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();

    if (!info.isValid()) {
        return nullptr;
    }

    GraphiteResourceKey key;
    fSharedContext->caps()->buildKeyForTexture(dimensions, info, kType, &key);

    if (Resource* resource =
                fResourceCache->findAndRefResource(key, budgeted, shareable, label, unavailable)) {
        return sk_sp<Texture>(static_cast<Texture*>(resource));
    }

    if (auto tex = this->createTexture(dimensions, info, label)) {
        fResourceCache->insertResource(tex.get(), key, budgeted, shareable);
        return tex;
    }

    return nullptr;
}

sk_sp<Texture> ResourceProvider::createWrappedTexture(const BackendTexture& backendTexture,
                                                      std::string_view label) {
    sk_sp<Texture> texture = this->onCreateWrappedTexture(backendTexture, label);
    SkASSERT(!texture || texture->ownership() == Ownership::kWrapped);
    return texture;
}

sk_sp<Sampler> ResourceProvider::findOrCreateCompatibleSampler(const SamplerDesc& samplerDesc) {
    static constexpr Budgeted kBudgeted = Budgeted::kYes;
    static constexpr Shareable kShareable = Shareable::kYes;
    static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();

    GraphiteResourceKey key;
    {
        const SkSpan<const uint32_t>& samplerData = samplerDesc.asSpan();
        GraphiteResourceKey::Builder builder(&key, kType, SkTo<uint16_t>(samplerData.size()));
        for (size_t i = 0; i < samplerData.size(); i++) {
            builder[i] = samplerData[i];
        }
    }

    if (Resource* resource = fResourceCache->findAndRefResource(key, kBudgeted, kShareable)) {
        return sk_sp<Sampler>(static_cast<Sampler*>(resource));
    }

    sk_sp<Sampler> sampler = this->createSampler(samplerDesc);
    if (!sampler) {
        return nullptr;
    }

    fResourceCache->insertResource(sampler.get(), key, kBudgeted, kShareable);
    return sampler;
}

sk_sp<Buffer> ResourceProvider::findOrCreateNonShareableBuffer(size_t size,
                                                               BufferType type,
                                                               AccessPattern accessPattern,
                                                               std::string_view label) {
    return this->findOrCreateBuffer(size, type, accessPattern, label, Shareable::kNo);
}

sk_sp<Buffer> ResourceProvider::findOrCreateScratchBuffer(
        size_t size,
        BufferType type,
        AccessPattern access,
        std::string_view label,
        const ResourceCache::ScratchResourceSet& unavailable) {
    SkASSERT(access != AccessPattern::kHostVisible);
    return this->findOrCreateBuffer(size, type, access, label, Shareable::kScratch, &unavailable);
}

sk_sp<Buffer> ResourceProvider::findOrCreateBuffer(
        size_t size,
        BufferType type,
        AccessPattern accessPattern,
        std::string_view label,
        Shareable shareable,
        const ResourceCache::ScratchResourceSet* unavailable) {
    static constexpr Budgeted kBudgeted = Budgeted::kYes;
    static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();

    GraphiteResourceKey key;
    {
        uint32_t words[3]{};
        uint16_t cnt = skia_rs_graphite_core_provider_build_buffer_key_words(
                size, static_cast<uint32_t>(type), static_cast<uint32_t>(accessPattern), words);
        GraphiteResourceKey::Builder builder(&key, kType, cnt);
        for (uint16_t i = 0; i < cnt; ++i) {
            builder[i] = words[i];
        }
    }

    if (Resource* resource = fResourceCache->findAndRefResource(
                key, kBudgeted, shareable, label, unavailable)) {
        return sk_sp<Buffer>(static_cast<Buffer*>(resource));
    }

    if (auto buffer = this->createBuffer(size, type, accessPattern, label)) {
        fResourceCache->insertResource(buffer.get(), key, kBudgeted, shareable);
        return buffer;
    }

    return nullptr;
}

BackendTexture ResourceProvider::createBackendTexture(SkISize dimensions, const TextureInfo& info) {
    const int maxTexSize = fSharedContext->caps()->maxTextureSize();
    if (!skia_rs_graphite_core_provider_dimensions_valid(
                maxTexSize, dimensions.width(), dimensions.height())) {
        SKIA_LOG_W("Call to createBackendTexture has requested dimensions (%d, %d) larger than the"
                   " supported gpu max texture size: %d. Or the dimensions are empty.",
                   dimensions.fWidth, dimensions.fHeight, maxTexSize);
        return {};
    }
    auto tex = this->onCreateBackendTexture(dimensions, info);
    if (tex.isValid()) {
        GlobalResourceStats::RecordCreateBackendTexture(
                info.isProtected(), ComputeSize(dimensions, info));
    }
    return tex;
}

#ifdef SK_BUILD_FOR_ANDROID
BackendTexture ResourceProvider::createBackendTexture(AHardwareBuffer* hardwareBuffer,
                                                      bool isRenderable,
                                                      bool isProtectedContent,
                                                      SkISize dimensions,
                                                      bool fromAndroidWindow) const {
    const int maxTexSize = fSharedContext->caps()->maxTextureSize();
    if (!skia_rs_graphite_core_provider_dimensions_valid(
                maxTexSize, dimensions.width(), dimensions.height())) {
        SKIA_LOG_W("Call to createBackendTexture has requested dimensions (%d, %d) larger than the"
                   " supported gpu max texture size: %d. Or the dimensions are empty.",
                   dimensions.fWidth, dimensions.fHeight, maxTexSize);
        return {};
    }
    auto tex = this->onCreateBackendTexture(
            hardwareBuffer, isRenderable, isProtectedContent, dimensions, fromAndroidWindow);
    if (tex.isValid()) {
        const TextureInfo& info = tex.info();
        GlobalResourceStats::RecordCreateBackendTexture(
                info.isProtected(), ComputeSize(dimensions, info));
    }
    return tex;
}

BackendTexture ResourceProvider::onCreateBackendTexture(AHardwareBuffer*,
                                                        bool,
                                                        bool,
                                                        SkISize,
                                                        bool) const {
    return {};
}
#endif

void ResourceProvider::deleteBackendTexture(const BackendTexture& texture) {
    if (texture.isValid()) {
        GlobalResourceStats::RecordDeleteBackendTexture(
                texture.info().isProtected(), ComputeSize(texture.dimensions(), texture.info()));
    }
    this->onDeleteBackendTexture(texture);
}

void ResourceProvider::freeGpuResources() {
    this->onFreeGpuResources();
    fResourceCache->purgeResources();
}

void ResourceProvider::purgeResourcesNotUsedSince(
        StdSteadyClock::time_point purgeTime,
        std::optional<std::chrono::microseconds> microsMaxPurgingDur) {
    std::optional<StdSteadyClock::time_point> quitPurgingTime;
    if (microsMaxPurgingDur.has_value()) {
        quitPurgingTime = {StdSteadyClock::now() + microsMaxPurgingDur.value()};
    }

    this->onPurgeResourcesNotUsedSince(purgeTime, quitPurgingTime);
    fResourceCache->purgeResourcesNotUsedSince(purgeTime, quitPurgingTime);
}

const Caps* ResourceProvider::caps() const { return fSharedContext->caps(); }

// ============================================================================
// 3. ThreadSafeResourceProvider (`src/gpu/graphite/ThreadSafeResourceProvider.cpp`)
// ============================================================================

ThreadSafeResourceProvider::ThreadSafeResourceProvider(
        std::unique_ptr<ResourceProvider> resourceProvider)
        : fWrappedProvider(std::move(resourceProvider)) {}

sk_sp<Sampler> ThreadSafeResourceProvider::findOrCreateCompatibleSampler(const SamplerDesc& desc) {
    SkAutoSpinlock lock{fSpinLock};
    sk_sp<Sampler> sampler = fWrappedProvider->findOrCreateCompatibleSampler(desc);
    SkAssertResult(sampler->gpuMemorySize() == 0);
    return sampler;
}

#if defined(SK_DEBUG)
size_t ThreadSafeResourceProvider::getResourceCacheLimit() const {
    SkAutoSpinlock lock{fSpinLock};
    return fWrappedProvider->getResourceCacheLimit();
}

size_t ThreadSafeResourceProvider::getResourceCacheCurrentBudgetedBytes() const {
    SkAutoSpinlock lock{fSpinLock};
    return fWrappedProvider->getResourceCacheCurrentBudgetedBytes();
}

size_t ThreadSafeResourceProvider::getResourceCacheCurrentPurgeableBytes() const {
    SkAutoSpinlock lock{fSpinLock};
    return fWrappedProvider->getResourceCacheCurrentPurgeableBytes();
}
#endif

void ThreadSafeResourceProvider::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    SkAutoSpinlock lock{fSpinLock};
    fWrappedProvider->dumpMemoryStatistics(traceMemoryDump);
}

void ThreadSafeResourceProvider::freeGpuResources() {
    SkAutoSpinlock lock{fSpinLock};
    fWrappedProvider->freeGpuResources();
}

void ThreadSafeResourceProvider::purgeResourcesNotUsedSince(StdSteadyClock::time_point purgeTime) {
    SkAutoSpinlock lock{fSpinLock};
    fWrappedProvider->purgeResourcesNotUsedSince(purgeTime, /*microsMaxPurgingDur=*/std::nullopt);
}

void ThreadSafeResourceProvider::forceProcessReturnedResources() {
    SkAutoSpinlock lock{fSpinLock};
    fWrappedProvider->forceProcessReturnedResources();
}

// ============================================================================
// 4. SharedContext (`src/gpu/graphite/SharedContext.cpp`)
// ============================================================================

namespace {

static Layout get_binding_layout(const Caps* caps) {
    ResourceBindingRequirements reqs = caps->resourceBindingRequirements();
    return static_cast<Layout>(skia_rs_graphite_core_shared_ctx_binding_layout(
            caps->storageBufferSupport(),
            static_cast<uint8_t>(reqs.fStorageBufferLayout),
            static_cast<uint8_t>(reqs.fUniformBufferLayout)));
}

[[maybe_unused]] static std::string to_str(const SharedContext* ctx,
                                           const GraphicsPipelineDesc& gpDesc,
                                           const RenderPassDesc& rpDesc) {
    const ShaderCodeDictionary* dict = ctx->shaderCodeDictionary();
    const RenderStep* step = ctx->rendererProvider()->lookup(gpDesc.renderStepID());
    return GetPipelineLabel(ctx->caps(), dict, rpDesc, step, gpDesc.paintParamsID());
}

}  // anonymous namespace

SharedContext::SharedContext(std::unique_ptr<const Caps> caps,
                             BackendApi backend,
                             ExecutorType* executor,
                             SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects)
        : fCaps(std::move(caps))
        , fBackend(backend)
        , fGlobalCache()
        , fShaderDictionary(get_binding_layout(fCaps.get()), userDefinedKnownRuntimeEffects)
        , fPipelineManager(executor) {}

SharedContext::~SharedContext() {}

Protected SharedContext::isProtected() const {
    return Protected(skia_rs_graphite_core_shared_ctx_is_protected(fCaps->protectedSupport()));
}

void SharedContext::setRendererProvider(std::unique_ptr<RendererProvider> rendererProvider) {
    SkASSERT(rendererProvider && !fRendererProvider);
    fRendererProvider = std::move(rendererProvider);
}

void SharedContext::setCaptureManager(sk_sp<SkCaptureManager> captureManager) {
    SkASSERT(captureManager && !fCaptureManager);
    fCaptureManager = captureManager;
}

sk_sp<GraphicsPipeline> SharedContext::findOrCreateGraphicsPipeline(
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags) {
    auto globalCache = this->globalCache();

    uint32_t compilationID = 0;
    sk_sp<GraphicsPipeline> pipeline =
            globalCache->findGraphicsPipeline(pipelineKey, pipelineCreationFlags, &compilationID);
    if (!pipeline) {
        TRACE_EVENT1_ALWAYS("skia.shaders", "createGraphicsPipeline", "desc",
                            TRACE_STR_COPY(to_str(this, pipelineDesc, renderPassDesc).c_str()));

#if defined(SK_PIPELINE_LIFETIME_LOGGING)
        bool forPrecompile =
                SkToBool(pipelineCreationFlags & PipelineCreationFlags::kForPrecompilation);
        static const char* kNames[2] = {"BeginBuildN", "BeginBuildP"};
        TRACE_EVENT_INSTANT2("skia.gpu",
                             TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[forPrecompile])),
                             TRACE_EVENT_SCOPE_THREAD,
                             "key",
                             pipelineKey.hash(),
                             "compilationID",
                             compilationID);
#endif

        pipeline = this->createGraphicsPipeline(runtimeDict,
                                                pipelineKey,
                                                pipelineDesc,
                                                renderPassDesc,
                                                pipelineCreationFlags,
                                                compilationID);
        if (pipeline) {
            bool addedToCache;
            std::tie(pipeline, addedToCache) =
                    globalCache->addGraphicsPipeline(pipelineKey, pipeline);

            if (addedToCache && globalCache->hasPipelineCallback()) {
                sk_sp<SkData> data = PipelineDescToData(
                        this->caps(), this->shaderCodeDictionary(), pipelineDesc, renderPassDesc);
                globalCache->invokePipelineCallback(
                        ContextOptions::PipelineCacheOp::kAddingPipeline,
                        pipeline.get(),
                        std::move(data));
            }
        }
    }
    return pipeline;
}

#if defined(SK_DEBUG)
size_t SharedContext::getResourceCacheLimit() const {
    return fThreadSafeResourceProvider->getResourceCacheLimit();
}
size_t SharedContext::getResourceCacheCurrentBudgetedBytes() const {
    return fThreadSafeResourceProvider->getResourceCacheCurrentBudgetedBytes();
}
size_t SharedContext::getResourceCacheCurrentPurgeableBytes() const {
    return fThreadSafeResourceProvider->getResourceCacheCurrentPurgeableBytes();
}
#endif

void SharedContext::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    fThreadSafeResourceProvider->dumpMemoryStatistics(traceMemoryDump);
}
void SharedContext::freeGpuResources() { fThreadSafeResourceProvider->freeGpuResources(); }
void SharedContext::purgeResourcesNotUsedSince(StdSteadyClock::time_point purgeTime) {
    fThreadSafeResourceProvider->purgeResourcesNotUsedSince(purgeTime);
}
void SharedContext::forceProcessReturnedResources() {
    fThreadSafeResourceProvider->forceProcessReturnedResources();
}

}  // namespace skgpu::graphite
