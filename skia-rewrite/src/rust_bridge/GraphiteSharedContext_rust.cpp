/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-core` (GlobalCache, ResourceProvider, ThreadSafeResourceProvider, SharedContext).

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
#include "src/rust_bridge/gen/skia_rs_graphite_core.h"
#include "src/sksl/SkSLCompiler.h"
#if defined(SK_ENABLE_SPARSE_STRIPS)
#include "src/gpu/graphite/sparse_strips/MSAA_LUT.h"
#endif

#include <cstddef>
#include <cstdint>
#include <limits>

static_assert(static_cast<uint8_t>(skgpu::graphite::Layout::kInvalid) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::Layout::kMetal) == 5);

namespace {

static inline skgpu::graphite::GlobalCache::PipelineStats from_rs_stats(const PipelineStats& s) {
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
#else
constexpr int kGlobalGraphicsPipelineCacheSizeLimit = 512;
#endif
constexpr int kGlobalComputePipelineCacheSizeLimit = 256;
#if SK_HISTOGRAMS_ENABLED
[[maybe_unused]] static constexpr int kPipelineCreationRaceCount = 4;
#endif

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// 1. GlobalCache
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
    SkASSERT(fGraphicsPipelineCache.count() == 0 && fComputePipelineCache.count() == 0 &&
             fStaticResource.empty() && fDynamicSamplers[0] == nullptr);
    skia_rs_graphite_core_global_cache_destroy(reinterpret_cast<size_t>(this));
}

void GlobalCache::setPipelineCallback(PipelineCallbackContext ctx, PipelineCallback cb, DeprecatedPipelineCallback depCb) {
    SkASSERT(!fPipelineCallbackContext && !fPipelineCallback && !fDeprecatedPipelineCallback);
    fPipelineCallbackContext = ctx;
    fPipelineCallback = cb;
    fDeprecatedPipelineCallback = depCb;
}

void GlobalCache::invokePipelineCallback(ContextOptions::PipelineCacheOp op,
                                         const GraphicsPipeline* p, sk_sp<SkData> serializedKey) {
    if (fPipelineCallback) {
        (*fPipelineCallback)(fPipelineCallbackContext, op, p->getLabel().c_str(),
                             p->getPipelineInfo().fUniqueKeyHash, p->fromPrecompile(), std::move(serializedKey));
    } else if (fDeprecatedPipelineCallback && serializedKey) {
        (*fDeprecatedPipelineCallback)(fPipelineCallbackContext, std::move(serializedKey));
    }
}

void GlobalCache::deleteResources() {
    SkAutoSpinlock lock{fSpinLock};
    fDynamicSamplers.fill(nullptr);
#if defined(GPU_TEST_UTILS)
    fStaticVertexBuffer = nullptr;
#endif
    fGraphicsPipelineCache.reset();
    fComputePipelineCache.reset();
    fStaticResource.clear();
}

bool GlobalCache::initializeDynamicSamplers(ResourceProvider* rp, const Caps* caps) {
    SkAutoSpinlock lock{fSpinLock};
    SkASSERT(fDynamicSamplers[0] == nullptr);
    uint32_t descs[kNumDynamicSamplers];
    size_t count = skia_rs_graphite_core_global_cache_dynamic_samplers(
            caps->clampToBorderSupport(), descs, kNumDynamicSamplers);
    for (size_t i = 0; i < count; ++i) {
        SamplerDesc d{descs[i], 0, 0};
        SkASSERT(!d.isImmutable() && d.asSpan().size() == 1);
        sk_sp<Sampler> s = rp->findOrCreateCompatibleSampler(d);
        if (!s) { return false; }
        fStaticResource.emplace_back(s);
        fDynamicSamplers[d.desc()] = s.get();
    }
    return true;
}

void GlobalCache::LogPurge(void* ctx, const UniqueKey& key, sk_sp<GraphicsPipeline>* p) {
    skia_rs_graphite_core_global_cache_on_log_purge(
            reinterpret_cast<size_t>(ctx), (*p)->fromPrecompile(), (*p)->wasUsed());
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
    static const char* kNames[2][2] = {{"BadPurgedN", "BadPurgedP"}, {"PurgedN", "PurgedP"}};
    TRACE_EVENT_INSTANT2("skia.gpu", TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[(*p)->wasUsed()][(*p)->fromPrecompile()])),
                         TRACE_EVENT_SCOPE_THREAD, "key", key.hash(), "compilationID", (*p)->getPipelineInfo().fCompilationID);
#endif
}

sk_sp<GraphicsPipeline> GlobalCache::findGraphicsPipeline(
        const UniqueKey& key, SkEnumBitMask<PipelineCreationFlags> flags, uint32_t* compilationID) {
    bool forPrecompile = SkToBool(flags & PipelineCreationFlags::kForPrecompilation);
    sk_sp<GraphicsPipeline> result;
    {
        SkAutoSpinlock lock{fSpinLock};
        if (sk_sp<GraphicsPipeline>* entry = fGraphicsPipelineCache.find(key)) {
            result = *entry;
            if (result->didAsyncCompilationFail()) SK_UNLIKELY {
                this->removeGraphicsPipeline(result.get());
                return nullptr;
            }
            FfiGlobalCacheHit hit = skia_rs_graphite_core_global_cache_on_hit(
                    reinterpret_cast<size_t>(this), forPrecompile,
                    result->fromPrecompile(), result->wasUsed(), result->epoch());
            if (hit.update_epoch) { result->markEpoch(hit.new_epoch); }
            if (hit.mark_used) { result->updateAccessTime(); result->markUsed(); }
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
            static const char* kNames[2] = {"CacheHitForN", "CacheHitForP"};
            TRACE_EVENT_INSTANT2("skia.gpu", TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[forPrecompile])),
                                 TRACE_EVENT_SCOPE_THREAD, "key", key.hash(), "compilationID", result->getPipelineInfo().fCompilationID);
#endif
        } else {
            skia_rs_graphite_core_global_cache_on_miss(
                    reinterpret_cast<size_t>(this), compilationID != nullptr, compilationID);
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
            if (compilationID) {
                static const char* kNames[2] = {"CacheMissForN", "CacheMissForP"};
                TRACE_EVENT_INSTANT2("skia.gpu", TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[forPrecompile])),
                                     TRACE_EVENT_SCOPE_THREAD, "key", key.hash(), "compilationID", *compilationID);
            }
#endif
        }
    }
    if (result) { this->invokePipelineCallback(ContextOptions::PipelineCacheOp::kPipelineFound, result.get()); }
    return result;
}

std::pair<sk_sp<GraphicsPipeline>, bool> GlobalCache::addGraphicsPipeline(
        const UniqueKey& key, sk_sp<GraphicsPipeline> pipeline) {
    SkAutoSpinlock lock{fSpinLock};
    if (sk_sp<GraphicsPipeline>* entry = fGraphicsPipelineCache.find(key)) {
        [[maybe_unused]] int race = skia_rs_graphite_core_global_cache_on_race(
                reinterpret_cast<size_t>(this), (*entry)->fromPrecompile(), pipeline->fromPrecompile());
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
        static const char* kNames[4] = {"NWonRaceOverN", "NWonRaceOverP", "PWonRaceOverN", "PWonRaceOverP"};
        TRACE_EVENT_INSTANT2("skia.gpu", TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[race])),
                             TRACE_EVENT_SCOPE_THREAD, "key", key.hash(), "compilationID", pipeline->getPipelineInfo().fCompilationID);
#endif
        SK_HISTOGRAM_ENUMERATION("Graphite.PipelineCreationRace", race, kPipelineCreationRaceCount);
        return {*entry, false};
    }
    sk_sp<GraphicsPipeline>* entry = fGraphicsPipelineCache.insert(key, std::move(pipeline));
    SkASSERT((*entry)->epoch() == 0);
    FfiGlobalCacheAdded added = skia_rs_graphite_core_global_cache_on_added(
            reinterpret_cast<size_t>(this), (*entry)->fromPrecompile());
    (*entry)->markEpoch(added.mark_epoch);
    if (added.mark_used) { (*entry)->updateAccessTime(); (*entry)->markUsed(); }
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
    static const char* kNames[2] = {"AddedN", "AddedP"};
    TRACE_EVENT_INSTANT2("skia.gpu", TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[(*entry)->fromPrecompile()])),
                         TRACE_EVENT_SCOPE_THREAD, "key", key.hash(), "compilationID", (*entry)->getPipelineInfo().fCompilationID);
#endif
    return {*entry, true};
}

void GlobalCache::removeGraphicsPipeline(const GraphicsPipeline* pipeline) {
    skia_private::STArray<1, skgpu::UniqueKey> toRemove;
    fGraphicsPipelineCache.foreach([&](const UniqueKey* k, const sk_sp<GraphicsPipeline>* p) {
        if (p->get() == pipeline) { toRemove.push_back(*k); }
    });
    SkASSERT(toRemove.size() <= 1);
    for (const UniqueKey& k : toRemove) { fGraphicsPipelineCache.remove(k); }
}

void GlobalCache::purgePipelinesNotUsedSince(StdSteadyClock::time_point purgeTime) {
    SkAutoSpinlock lock{fSpinLock};
    skia_private::TArray<skgpu::UniqueKey> toRemove;
    fGraphicsPipelineCache.foreach([&](const UniqueKey* k, const sk_sp<GraphicsPipeline>* p) {
        if ((*p)->lastAccessTime() < purgeTime) { toRemove.push_back(*k); }
    });
    for (const UniqueKey& k : toRemove) {
        skia_rs_graphite_core_global_cache_on_purged(reinterpret_cast<size_t>(this));
        fGraphicsPipelineCache.remove(k);
    }
}

void GlobalCache::reportPrecompileStats() {
    SkAutoSpinlock lock{fSpinLock};
    uint32_t unusedInCache = 0;
    fGraphicsPipelineCache.foreach([&](const UniqueKey*, const sk_sp<GraphicsPipeline>* p) {
        if (!(*p)->wasUsed()) { SkASSERT((*p)->fromPrecompile()); ++unusedInCache; }
    });
    [[maybe_unused]] ::PipelineStats s = skia_rs_graphite_core_global_cache_stats(reinterpret_cast<size_t>(this));
    SK_HISTOGRAM_CUSTOM_EXACT_LINEAR("Graphite.Precompile.NormalPreemptedByPrecompile", s.normal_preempted_by_precompile, 1, 51, 52);
    SK_HISTOGRAM_CUSTOM_EXACT_LINEAR("Graphite.Precompile.UnpreemptedPrecompilePipelines", s.unpreempted_precompile_pipelines, 100, 150, 52);
    SK_HISTOGRAM_CUSTOM_EXACT_LINEAR("Graphite.Precompile.UnusedPrecompiledPipelines", s.purged_unused_precompiled_pipelines + unusedInCache, 50, 100, 52);
}

void GlobalCache::reportCacheStats() {
    SkAutoSpinlock lock{fSpinLock};
    FfiCacheStatsReport rep = skia_rs_graphite_core_global_cache_report_cache_stats(reinterpret_cast<size_t>(this));
    SK_HISTOGRAM_CUSTOM_EXACT_LINEAR("Graphite.PipelineCache.PipelineUsesInEpoch", rep.uses, 1, 1001, 102);
    if (rep.wrapped) {
        fGraphicsPipelineCache.foreach([](const UniqueKey*, const sk_sp<GraphicsPipeline>* p) { (*p)->markEpoch(0); });
    }
    fEpochCounter = skia_rs_graphite_core_global_cache_epoch(reinterpret_cast<size_t>(this));
}

#if defined(GPU_TEST_UTILS)
int GlobalCache::numGraphicsPipelines() const { SkAutoSpinlock l{fSpinLock}; return fGraphicsPipelineCache.count(); }
void GlobalCache::resetGraphicsPipelines() { SkAutoSpinlock l{fSpinLock}; fGraphicsPipelineCache.reset(); }
void GlobalCache::forEachGraphicsPipeline(const std::function<void(const UniqueKey&, const GraphicsPipeline*)>& fn) {
    SkAutoSpinlock l{fSpinLock};
    fGraphicsPipelineCache.foreach([&](const UniqueKey* k, const sk_sp<GraphicsPipeline>* v) { fn(*k, v->get()); });
}
uint16_t GlobalCache::getEpoch() const {
    SkAutoSpinlock l{fSpinLock};
    return skia_rs_graphite_core_global_cache_epoch(reinterpret_cast<size_t>(this));
}
void GlobalCache::forceNextEpochOverflow() {
    SkAutoSpinlock l{fSpinLock};
    skia_rs_graphite_core_global_cache_force_next_epoch_overflow(reinterpret_cast<size_t>(this));
    fEpochCounter = std::numeric_limits<uint16_t>::max();
}
void GlobalCache::testingOnly_SetStaticVertexInfo(skia_private::TArray<StaticVertexCopyRanges> info, const Buffer* buf) {
    SkAutoSpinlock l{fSpinLock}; fStaticVertexInfo = info; fStaticVertexBuffer = buf;
}
SkSpan<const GlobalCache::StaticVertexCopyRanges> GlobalCache::getStaticVertexCopyRanges() const {
    SkAutoSpinlock l{fSpinLock}; return fStaticVertexInfo;
}
sk_sp<Buffer> GlobalCache::getStaticVertexBuffer() { SkAutoSpinlock l{fSpinLock}; return sk_ref_sp(fStaticVertexBuffer); }
#endif

#if defined(SK_DEBUG)
bool GlobalCache::isResourceTracked(const Resource* resource) const {
    SkAutoSpinlock lock{fSpinLock};
    for (const auto& r : fStaticResource) { if (resource == r.get()) { return true; } }
    return false;
}
#endif

GlobalCache::PipelineStats GlobalCache::getStats() const {
    SkAutoSpinlock l{fSpinLock};
    return from_rs_stats(skia_rs_graphite_core_global_cache_stats(reinterpret_cast<size_t>(this)));
}
sk_sp<ComputePipeline> GlobalCache::findComputePipeline(const UniqueKey& key) {
    SkAutoSpinlock l{fSpinLock};
    auto* e = fComputePipelineCache.find(key);
    return e ? *e : nullptr;
}
sk_sp<ComputePipeline> GlobalCache::addComputePipeline(const UniqueKey& key, sk_sp<ComputePipeline> p) {
    SkAutoSpinlock l{fSpinLock};
    auto* e = fComputePipelineCache.find(key);
    if (!e) { e = fComputePipelineCache.insert(key, std::move(p)); }
    return *e;
}
void GlobalCache::addStaticResource(sk_sp<Resource> r) { SkAutoSpinlock l{fSpinLock}; fStaticResource.push_back(std::move(r)); }

// ============================================================================
// 2. ResourceProvider & ThreadSafeResourceProvider
// ============================================================================

ResourceProvider::ResourceProvider(SharedContext* sc, SingleOwner* so, uint32_t recorderID, size_t budget)
        : fSharedContext(sc), fResourceCache(ResourceCache::Make(so, recorderID, budget)) {}
ResourceProvider::~ResourceProvider() { fResourceCache->shutdown(); }

sk_sp<ComputePipeline> ResourceProvider::findOrCreateComputePipeline(const ComputePipelineDesc& desc) {
    auto gc = fSharedContext->globalCache();
    UniqueKey key = fSharedContext->caps()->makeComputePipelineKey(desc);
    if (auto p = gc->findComputePipeline(key)) { return p; }
    auto p = this->createComputePipeline(desc);
    return p ? gc->addComputePipeline(key, std::move(p)) : nullptr;
}

sk_sp<Texture> ResourceProvider::findOrCreateShareableTexture(SkISize d, const TextureInfo& i, std::string_view l) {
    return this->findOrCreateTexture(d, i, l, Budgeted::kYes, Shareable::kYes);
}
sk_sp<Texture> ResourceProvider::findOrCreateNonShareableTexture(SkISize d, const TextureInfo& i, std::string_view l, Budgeted b) {
    return this->findOrCreateTexture(d, i, l, b, Shareable::kNo);
}
sk_sp<Texture> ResourceProvider::findOrCreateScratchTexture(SkISize d, const TextureInfo& i, std::string_view l,
                                                            const ResourceCache::ScratchResourceSet& u) {
    return this->findOrCreateTexture(d, i, l, Budgeted::kYes, Shareable::kScratch, &u);
}

sk_sp<Texture> ResourceProvider::findOrCreateTexture(SkISize dims, const TextureInfo& info, std::string_view label,
                                                     Budgeted budgeted, Shareable shareable,
                                                     const ResourceCache::ScratchResourceSet* unavailable) {
    SkASSERT((shareable == Shareable::kNo || budgeted == Budgeted::kYes) &&
             (shareable != Shareable::kScratch || SkToBool(unavailable)));
    static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();
    if (!info.isValid()) { return nullptr; }
    GraphiteResourceKey key;
    fSharedContext->caps()->buildKeyForTexture(dims, info, kType, &key);
    if (Resource* r = fResourceCache->findAndRefResource(key, budgeted, shareable, label, unavailable)) {
        return sk_sp<Texture>(static_cast<Texture*>(r));
    }
    if (auto tex = this->createTexture(dims, info, label)) {
        fResourceCache->insertResource(tex.get(), key, budgeted, shareable);
        return tex;
    }
    return nullptr;
}

sk_sp<Texture> ResourceProvider::createWrappedTexture(const BackendTexture& bt, std::string_view label) {
    sk_sp<Texture> tex = this->onCreateWrappedTexture(bt, label);
    SkASSERT(!tex || tex->ownership() == Ownership::kWrapped);
    return tex;
}

sk_sp<Sampler> ResourceProvider::findOrCreateCompatibleSampler(const SamplerDesc& desc) {
    static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();
    GraphiteResourceKey key;
    {
        auto span = desc.asSpan();
        GraphiteResourceKey::Builder b(&key, kType, SkTo<uint16_t>(span.size()));
        for (size_t i = 0; i < span.size(); ++i) { b[i] = span[i]; }
    }
    if (Resource* r = fResourceCache->findAndRefResource(key, Budgeted::kYes, Shareable::kYes)) {
        return sk_sp<Sampler>(static_cast<Sampler*>(r));
    }
    sk_sp<Sampler> s = this->createSampler(desc);
    if (s) { fResourceCache->insertResource(s.get(), key, Budgeted::kYes, Shareable::kYes); }
    return s;
}

sk_sp<Buffer> ResourceProvider::findOrCreateNonShareableBuffer(size_t sz, BufferType t, AccessPattern a, std::string_view l) {
    return this->findOrCreateBuffer(sz, t, a, l, Shareable::kNo);
}
sk_sp<Buffer> ResourceProvider::findOrCreateScratchBuffer(size_t sz, BufferType t, AccessPattern a, std::string_view l,
                                                          const ResourceCache::ScratchResourceSet& u) {
    SkASSERT(a != AccessPattern::kHostVisible);
    return this->findOrCreateBuffer(sz, t, a, l, Shareable::kScratch, &u);
}

sk_sp<Buffer> ResourceProvider::findOrCreateBuffer(size_t size, BufferType type, AccessPattern access,
                                                   std::string_view label, Shareable shareable,
                                                   const ResourceCache::ScratchResourceSet* unavailable) {
    static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();
    GraphiteResourceKey key;
    {
        uint32_t words[3]{};
        uint16_t cnt = skia_rs_graphite_core_provider_build_buffer_key_words(
                size, static_cast<uint32_t>(type), static_cast<uint32_t>(access), words);
        GraphiteResourceKey::Builder b(&key, kType, cnt);
        for (uint16_t i = 0; i < cnt; ++i) { b[i] = words[i]; }
    }
    if (Resource* r = fResourceCache->findAndRefResource(key, Budgeted::kYes, shareable, label, unavailable)) {
        return sk_sp<Buffer>(static_cast<Buffer*>(r));
    }
    if (auto buf = this->createBuffer(size, type, access, label)) {
        fResourceCache->insertResource(buf.get(), key, Budgeted::kYes, shareable);
        return buf;
    }
    return nullptr;
}

BackendTexture ResourceProvider::createBackendTexture(SkISize dims, const TextureInfo& info) {
    const int maxTexSize = fSharedContext->caps()->maxTextureSize();
    if (!skia_rs_graphite_core_provider_dimensions_valid(maxTexSize, dims.width(), dims.height())) {
        SKIA_LOG_W("Call to createBackendTexture has requested dimensions (%d, %d) larger than the"
                   " supported gpu max texture size: %d. Or the dimensions are empty.",
                   dims.fWidth, dims.fHeight, maxTexSize);
        return {};
    }
    auto tex = this->onCreateBackendTexture(dims, info);
    if (tex.isValid()) { GlobalResourceStats::RecordCreateBackendTexture(info.isProtected(), ComputeSize(dims, info)); }
    return tex;
}

#ifdef SK_BUILD_FOR_ANDROID
BackendTexture ResourceProvider::createBackendTexture(AHardwareBuffer* hb, bool isRenderable,
                                                      bool isProtected, SkISize dims, bool fromWindow) const {
    const int maxTexSize = fSharedContext->caps()->maxTextureSize();
    if (!skia_rs_graphite_core_provider_dimensions_valid(maxTexSize, dims.width(), dims.height())) {
        SKIA_LOG_W("Call to createBackendTexture has requested dimensions (%d, %d) larger than the"
                   " supported gpu max texture size: %d. Or the dimensions are empty.",
                   dims.fWidth, dims.fHeight, maxTexSize);
        return {};
    }
    auto tex = this->onCreateBackendTexture(hb, isRenderable, isProtected, dims, fromWindow);
    if (tex.isValid()) {
        GlobalResourceStats::RecordCreateBackendTexture(tex.info().isProtected(), ComputeSize(dims, tex.info()));
    }
    return tex;
}
BackendTexture ResourceProvider::onCreateBackendTexture(AHardwareBuffer*, bool, bool, SkISize, bool) const { return {}; }
#endif

void ResourceProvider::deleteBackendTexture(const BackendTexture& tex) {
    if (tex.isValid()) {
        GlobalResourceStats::RecordDeleteBackendTexture(tex.info().isProtected(), ComputeSize(tex.dimensions(), tex.info()));
    }
    this->onDeleteBackendTexture(tex);
}

void ResourceProvider::freeGpuResources() { this->onFreeGpuResources(); fResourceCache->purgeResources(); }

void ResourceProvider::purgeResourcesNotUsedSince(StdSteadyClock::time_point purgeTime,
                                                  std::optional<std::chrono::microseconds> maxDur) {
    std::optional<StdSteadyClock::time_point> quitTime;
    if (maxDur.has_value()) { quitTime = StdSteadyClock::now() + *maxDur; }
    this->onPurgeResourcesNotUsedSince(purgeTime, quitTime);
    fResourceCache->purgeResourcesNotUsedSince(purgeTime, quitTime);
}

const Caps* ResourceProvider::caps() const { return fSharedContext->caps(); }

ThreadSafeResourceProvider::ThreadSafeResourceProvider(std::unique_ptr<ResourceProvider> rp)
        : fWrappedProvider(std::move(rp)) {}
sk_sp<Sampler> ThreadSafeResourceProvider::findOrCreateCompatibleSampler(const SamplerDesc& desc) {
    SkAutoSpinlock l{fSpinLock};
    sk_sp<Sampler> s = fWrappedProvider->findOrCreateCompatibleSampler(desc);
    SkAssertResult(s->gpuMemorySize() == 0);
    return s;
}
#if defined(SK_DEBUG)
size_t ThreadSafeResourceProvider::getResourceCacheLimit() const { SkAutoSpinlock l{fSpinLock}; return fWrappedProvider->getResourceCacheLimit(); }
size_t ThreadSafeResourceProvider::getResourceCacheCurrentBudgetedBytes() const { SkAutoSpinlock l{fSpinLock}; return fWrappedProvider->getResourceCacheCurrentBudgetedBytes(); }
size_t ThreadSafeResourceProvider::getResourceCacheCurrentPurgeableBytes() const { SkAutoSpinlock l{fSpinLock}; return fWrappedProvider->getResourceCacheCurrentPurgeableBytes(); }
#endif
void ThreadSafeResourceProvider::dumpMemoryStatistics(SkTraceMemoryDump* d) const { SkAutoSpinlock l{fSpinLock}; fWrappedProvider->dumpMemoryStatistics(d); }
void ThreadSafeResourceProvider::freeGpuResources() { SkAutoSpinlock l{fSpinLock}; fWrappedProvider->freeGpuResources(); }
void ThreadSafeResourceProvider::purgeResourcesNotUsedSince(StdSteadyClock::time_point t) { SkAutoSpinlock l{fSpinLock}; fWrappedProvider->purgeResourcesNotUsedSince(t, std::nullopt); }
void ThreadSafeResourceProvider::forceProcessReturnedResources() { SkAutoSpinlock l{fSpinLock}; fWrappedProvider->forceProcessReturnedResources(); }

// ============================================================================
// 3. SharedContext
// ============================================================================

namespace {
static Layout get_binding_layout(const Caps* caps) {
    ResourceBindingRequirements r = caps->resourceBindingRequirements();
    return static_cast<Layout>(skia_rs_graphite_core_shared_ctx_binding_layout(
            caps->storageBufferSupport(), static_cast<uint8_t>(r.fStorageBufferLayout),
            static_cast<uint8_t>(r.fUniformBufferLayout)));
}
[[maybe_unused]] static std::string to_str(const SharedContext* ctx, const GraphicsPipelineDesc& gp, const RenderPassDesc& rp) {
    return GetPipelineLabel(ctx->caps(), ctx->shaderCodeDictionary(), rp,
                            ctx->rendererProvider()->lookup(gp.renderStepID()), gp.paintParamsID());
}
}  // anonymous namespace

SharedContext::SharedContext(std::unique_ptr<const Caps> caps, BackendApi backend, ExecutorType* executor,
                             SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects)
        : fCaps(std::move(caps)), fBackend(backend), fGlobalCache()
        , fShaderDictionary(get_binding_layout(fCaps.get()), userDefinedKnownRuntimeEffects)
        , fPipelineManager(executor) {}
SharedContext::~SharedContext() = default;

Protected SharedContext::isProtected() const {
    return Protected(skia_rs_graphite_core_shared_ctx_is_protected(fCaps->protectedSupport()));
}
void SharedContext::setRendererProvider(std::unique_ptr<RendererProvider> rp) {
    SkASSERT(rp && !fRendererProvider); fRendererProvider = std::move(rp);
}
void SharedContext::setCaptureManager(sk_sp<SkCaptureManager> cm) {
    SkASSERT(cm && !fCaptureManager); fCaptureManager = cm;
}

sk_sp<GraphicsPipeline> SharedContext::findOrCreateGraphicsPipeline(
        const RuntimeEffectDictionary* runtimeDict, const UniqueKey& key,
        const GraphicsPipelineDesc& desc, const RenderPassDesc& rpDesc,
        SkEnumBitMask<PipelineCreationFlags> flags) {
    auto gc = this->globalCache();
    uint32_t compilationID = 0;
    sk_sp<GraphicsPipeline> pipeline = gc->findGraphicsPipeline(key, flags, &compilationID);
    if (!pipeline) {
        TRACE_EVENT1_ALWAYS("skia.shaders", "createGraphicsPipeline", "desc",
                            TRACE_STR_COPY(to_str(this, desc, rpDesc).c_str()));
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
        bool forPrecompile = SkToBool(flags & PipelineCreationFlags::kForPrecompilation);
        static const char* kNames[2] = {"BeginBuildN", "BeginBuildP"};
        TRACE_EVENT_INSTANT2("skia.gpu", TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[forPrecompile])),
                             TRACE_EVENT_SCOPE_THREAD, "key", key.hash(), "compilationID", compilationID);
#endif
        pipeline = this->createGraphicsPipeline(runtimeDict, key, desc, rpDesc, flags, compilationID);
        if (pipeline) {
            bool added;
            std::tie(pipeline, added) = gc->addGraphicsPipeline(key, pipeline);
            if (added && gc->hasPipelineCallback()) {
                gc->invokePipelineCallback(
                        ContextOptions::PipelineCacheOp::kAddingPipeline, pipeline.get(),
                        PipelineDescToData(this->caps(), this->shaderCodeDictionary(), desc, rpDesc));
            }
        }
    }
    return pipeline;
}

#if defined(SK_DEBUG)
size_t SharedContext::getResourceCacheLimit() const { return fThreadSafeResourceProvider->getResourceCacheLimit(); }
size_t SharedContext::getResourceCacheCurrentBudgetedBytes() const { return fThreadSafeResourceProvider->getResourceCacheCurrentBudgetedBytes(); }
size_t SharedContext::getResourceCacheCurrentPurgeableBytes() const { return fThreadSafeResourceProvider->getResourceCacheCurrentPurgeableBytes(); }
#endif
void SharedContext::dumpMemoryStatistics(SkTraceMemoryDump* d) const { fThreadSafeResourceProvider->dumpMemoryStatistics(d); }
void SharedContext::freeGpuResources() { fThreadSafeResourceProvider->freeGpuResources(); }
void SharedContext::purgeResourcesNotUsedSince(StdSteadyClock::time_point t) { fThreadSafeResourceProvider->purgeResourcesNotUsedSince(t); }
void SharedContext::forceProcessReturnedResources() { fThreadSafeResourceProvider->forceProcessReturnedResources(); }

}  // namespace skgpu::graphite
