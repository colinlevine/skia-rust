/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-shaders` (RuntimeEffectDictionary, Compute/GraphicsPipeline, PipelineManager, SerializationUtils).

#include "include/core/SkData.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/SwizzlePriv.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ComputePipeline.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/GraphicsPipeline.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/GraphicsPipelineHandle.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/PipelineCreationTask.h"
#include "src/gpu/graphite/PipelineManager.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/SerializationUtils.h"
#include "src/gpu/graphite/ShaderCodeDictionary.h"
#include "src/gpu/graphite/ShaderInfo.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/rust_bridge/gen/skia_rs_graphite_shaders.h"
#include "src/utils/SkShaderUtils.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <type_traits>

static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kUnsupported) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::TextureFormat::kExternal) == 46 &&
              skgpu::graphite::kTextureFormatCount == 52 && skgpu::graphite::kLoadOpCount == 3 &&
              skgpu::graphite::kStoreOpCount == 2 && skgpu::graphite::RenderStep::kNumRenderSteps == 31 &&
              static_cast<uint8_t>(skgpu::graphite::PipelineCreationFlags::kForPrecompilation) == 1);

namespace {

static inline RsSerializedAttachment to_rs_att(const skgpu::graphite::AttachmentDesc& a) {
    return {static_cast<uint8_t>(a.fFormat), static_cast<uint8_t>(a.fLoadOp),
            static_cast<uint8_t>(a.fStoreOp), static_cast<uint8_t>(a.fSampleCount)};
}
static inline skgpu::graphite::AttachmentDesc from_rs_att(const RsSerializedAttachment& a) {
    return {static_cast<skgpu::graphite::TextureFormat>(a.format), static_cast<skgpu::graphite::LoadOp>(a.load_op),
            static_cast<skgpu::graphite::StoreOp>(a.store_op), static_cast<skgpu::graphite::SampleCount>(a.sample_count)};
}
static inline RsSerializedRP to_rs_rp(const skgpu::graphite::RenderPassDesc& rp) {
    return {to_rs_att(rp.fColorAttachment), to_rs_att(rp.fColorResolveAttachment),
            to_rs_att(rp.fDepthStencilAttachment), rp.fWriteSwizzle.asKey(), static_cast<uint8_t>(rp.fSampleCount)};
}

static bool dict_lookup_cb(void* ctx, int32_t id, const char** name, int32_t* nChild, bool* storesSampler) {
    const auto* e = static_cast<const skgpu::graphite::ShaderCodeDictionary*>(ctx)->getEntry(id);
    if (!e) { return false; }
    *name = e->fName; *nChild = e->fNumChildren; *storesSampler = e->storesSamplerDescData();
    return true;
}
static bool dict_is_ud_known_cb(void* ctx, int32_t id) {
    return static_cast<const skgpu::graphite::ShaderCodeDictionary*>(ctx)->isUserDefinedKnownRuntimeEffect(id);
}
static void copy_to_skstring(void* ctx, const uint8_t* p, size_t n) {
    static_cast<SkString*>(ctx)->set(reinterpret_cast<const char*>(p), n);
}
static void copy_to_skdata(void* ctx, const uint8_t* p, size_t n) {
    *static_cast<sk_sp<SkData>*>(ctx) = SkData::MakeWithCopy(p, n);
}
static void copy_to_i32_arr(void* ctx, const int32_t* p, size_t n) {
    auto* out = static_cast<skia_private::STArray<32, int32_t>*>(ctx);
    out->clear();
    out->push_back_n(static_cast<int>(n), p);
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// RuntimeEffectDictionary, ComputePipeline, GraphicsPipeline
// ============================================================================

void RuntimeEffectDictionary::set(int id, sk_sp<const SkRuntimeEffect> effect) {
    SkAutoSpinlock l{fSpinLock};
    SkASSERT(!fDict.find(id) || SkRuntimeEffectPriv::Hash(*fDict[id]) == SkRuntimeEffectPriv::Hash(*effect));
    fDict.set(id, std::move(effect));
}

void RuntimeEffectDictionary::set(int id, sk_sp<const SkMeshSpecification> spec) {
    SkAutoSpinlock l{fSpinLock};
    SkASSERT(!fMeshSpecDict.find(id) || SkMeshSpecificationPriv::Hash(**fMeshSpecDict.find(id)) == SkMeshSpecificationPriv::Hash(*spec));
    fMeshSpecDict.set(id, std::move(spec));
}

ComputePipeline::ComputePipeline(const SharedContext* sc) : Resource(sc, Ownership::kOwned, 0) {}

GraphicsPipeline::GraphicsPipeline(const SharedContext* sc, const PipelineInfo& info, std::string_view label)
        : Resource(sc, Ownership::kOwned, 0, label), fPipelineInfo(info) {}

GraphicsPipeline::~GraphicsPipeline() {
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
    static const char* kNames[2] = {"DeletionN", "DeletionP"};
    TRACE_EVENT_INSTANT2("skia.gpu", TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[this->fromPrecompile()])),
                         TRACE_EVENT_SCOPE_THREAD, "key", this->getPipelineInfo().fUniqueKeyHash,
                         "compilationID", this->getPipelineInfo().fCompilationID);
#endif
}

GraphicsPipeline::PipelineInfo::PipelineInfo(const ShaderInfo& si, SkEnumBitMask<PipelineCreationFlags> flags,
                                             uint32_t uniqueKeyHash, uint32_t compilationID)
        : fDstReadStrategy(si.dstReadStrategy()), fNumFragTexturesAndSamplers(si.numFragmentTexturesAndSamplers())
        , fHasCombinedUniforms(si.hasCombinedUniforms()), fStorageBufferStages(si.storageBufferStages())
        , fUniqueKeyHash(uniqueKeyHash), fCompilationID(compilationID)
        , fFromPrecompile(flags & PipelineCreationFlags::kForPrecompilation) {
#if defined(GPU_TEST_UTILS)
    fSkSLVertexShader = SkShaderUtils::PrettyPrint(si.vertexSkSL());
    fSkSLFragmentShader = SkShaderUtils::PrettyPrint(si.fragmentSkSL());
#endif
}

#if defined(GPU_TEST_UTILS)
SkString GraphicsPipelineDesc::toString(const Caps* caps, ShaderCodeDictionary* dict) const {
    const char* stepName = RenderStep::RenderStepName(fRenderStepID);
    SkString keyStr = dict->lookup(fPaintID).toString(caps, dict), tmp;
    skia_rs_graphite_shaders_format_pipeline_desc(
            reinterpret_cast<const uint8_t*>(stepName), std::strlen(stepName),
            reinterpret_cast<const uint8_t*>(keyStr.c_str()), keyStr.size(), &copy_to_skstring, &tmp);
    return tmp;
}
#endif

// ============================================================================
// SerializationUtils
// ============================================================================

sk_sp<SkData> PipelineDescToData(const Caps*, ShaderCodeDictionary* dict,
                                 const GraphicsPipelineDesc& desc, const RenderPassDesc& rpDesc) {
    PaintParamsKey key = dict->lookup(desc.paintParamsID());
    SkSpan<const int32_t> span = key.isValid() ? key.data() : SkSpan<const int32_t>{};
    RsSerializedRP rp = to_rs_rp(rpDesc);
    sk_sp<SkData> out;
    bool ok = skia_rs_graphite_shaders_serialize_pipeline_desc(
            static_cast<uint32_t>(desc.renderStepID()), span.data(), span.size(), &rp,
            &dict_lookup_cb, &dict_is_ud_known_cb, dict, &copy_to_skdata, &out);
    return ok ? out : nullptr;
}

bool DataToPipelineDesc(const Caps* caps, ShaderCodeDictionary* dict, const SkData* data,
                        GraphicsPipelineDesc* desc, RenderPassDesc* rpDesc) {
    if (!data) { return false; }
    uint32_t stepID = 0;
    RsSerializedRP rp{};
    skia_private::STArray<32, int32_t> words;
    if (!skia_rs_graphite_shaders_deserialize_pipeline_desc(
                static_cast<const uint8_t*>(data->data()), data->size(),
                &dict_lookup_cb, &dict_is_ud_known_cb, dict, &stepID, &rp, &copy_to_i32_arr, &words)) {
        return false;
    }
    UniquePaintParamsID paintID = words.empty()
            ? UniquePaintParamsID::Invalid() : dict->findOrCreate(PaintParamsKey(words));
    *desc = GraphicsPipelineDesc(static_cast<RenderStep::RenderStepID>(stepID), paintID);
    rpDesc->fColorAttachment = from_rs_att(rp.color);
    rpDesc->fColorResolveAttachment = from_rs_att(rp.color_resolve);
    rpDesc->fDepthStencilAttachment = from_rs_att(rp.depth_stencil);
    rpDesc->fWriteSwizzle = SwizzleCtorAccessor::Make(rp.write_swizzle_key);
    rpDesc->fSampleCount = static_cast<SampleCount>(rp.sample_count);
    rpDesc->fDstReadStrategy = caps->getDstReadStrategy();
    return true;
}

bool DataContainsExternalFormat(const Caps*, const ShaderCodeDictionary* dict,
                                const SkData* data, bool* containsExtFormat) {
    if (!data) { return false; }
    bool initial = containsExtFormat ? *containsExtFormat : false, result = initial;
    bool ok = skia_rs_graphite_shaders_data_contains_ext_format(
            static_cast<const uint8_t*>(data->data()), data->size(), initial,
            &dict_lookup_cb, &dict_is_ud_known_cb, const_cast<ShaderCodeDictionary*>(dict), &result);
    if (ok && containsExtFormat) { *containsExtFormat = result; }
    return ok;
}

#if defined(GPU_TEST_UTILS)
void DumpPipelineDesc(const Caps* caps, const char* label, ShaderCodeDictionary* dict,
                      const GraphicsPipelineDesc& desc, const RenderPassDesc& rp) {
    SkDebugf("%s: %s - %s\n", label, desc.toString(caps, dict).c_str(), rp.toPipelineLabel().c_str());
}
bool ComparePipelineDescs(const GraphicsPipelineDesc& a1, const RenderPassDesc& b1,
                          const GraphicsPipelineDesc& a2, const RenderPassDesc& b2) {
    return (a1 == a2) && (b1 == b2);
}
#endif

// ============================================================================
// PipelineManager
// ============================================================================

sk_sp<GraphicsPipeline> GraphicsPipelineHandle::pipelineOrNull() const {
    if (auto* p = std::get_if<sk_sp<GraphicsPipeline>>(&fTaskOrPipeline)) { return *p; }
    const auto& task = std::get<sk_sp<PipelineCreationTask>>(fTaskOrPipeline);
    return task->fCompleted.load(std::memory_order_acquire) ? task->fPipeline : nullptr;
}
GraphicsPipelineHandle::GraphicsPipelineHandle(sk_sp<PipelineCreationTask> t) : fTaskOrPipeline(std::move(t)) {}
GraphicsPipelineHandle::GraphicsPipelineHandle(sk_sp<GraphicsPipeline> p) : fTaskOrPipeline(std::move(p)) {}

PipelineManager::PipelineManager(ExecutorType* executor) : fExecutor(executor) {}
PipelineManager::~PipelineManager() {
    SkDEBUGCODE(SkAutoSpinlock l{fSpinLock};)
    SkASSERT(!fExecutor && fActiveTasks.count() == 0);
}

const UniqueKey& PipelineManager::Traits::GetKey(const sk_sp<PipelineCreationTask>& t) { return t->fPipelineKey; }
uint32_t PipelineManager::Traits::Hash(const UniqueKey& k) { return k.hash(); }

GraphicsPipelineHandle PipelineManager::createHandle(
        SharedContext* sc, sk_sp<const RuntimeEffectDictionary> rtd,
        const GraphicsPipelineDesc& desc, const RenderPassDesc& rp,
        SkEnumBitMask<PipelineCreationFlags> flags) {
    Priority prio = (flags & PipelineCreationFlags::kForPrecompilation)
            ? Priority::kLow : Priority::kHigh;
    UniqueKey key = sc->caps()->makeGraphicsPipelineKey(desc, rp);
    if (auto p = sc->globalCache()->findGraphicsPipeline(key, flags)) {
        return GraphicsPipelineHandle(std::move(p));
    }
    sk_sp<PipelineCreationTask> task = this->findOrCreateTask(sc, std::move(rtd), key, desc, rp, prio);
    bool shouldAdd = (prio == Priority::kHigh && task->isLowPriority())
            ? !task->fIsHighPriority.exchange(true) : !task->fInWorkList.exchange(true);
    if (shouldAdd) { this->addTaskToWorkList(sc, task, prio); }
    return GraphicsPipelineHandle(std::move(task));
}

class PipelineManagerUtils {
public:
    static bool InlineCompile(const sk_sp<PipelineCreationTask>& task) {
        SkASSERT(task);
        if (task->fStarted.exchange(true)) { return false; }
        SkASSERT(task->fSharedContext);
        SharedContext* sc = task->fSharedContext;
        PipelineManager* pm = sc->pipelineManager();
        PipelineCreationFlags flags = task->isLowPriority()
                ? PipelineCreationFlags::kForPrecompilation : PipelineCreationFlags::kNone;
        task->fPipeline = sc->findOrCreateGraphicsPipeline(
                task->fRuntimeDict.get(), task->fPipelineKey, task->fGraphicsPipelineDesc, task->fRenderPassDesc, flags);
        if (!task->fPipeline) { SKIA_LOG_W("Failed to create GraphicsPipeline!"); }
        task->fSharedContext = nullptr;
        task->fCompleted.store(true, std::memory_order_release);
        task->fCompleted.notify_one();
        pm->removeTask(task);
        return true;
    }
    static void InlineCompileWrapper(void* ctx) {
        InlineCompile(sk_sp<PipelineCreationTask>(static_cast<PipelineCreationTask*>(ctx)));
    }
    template <typename ExecT>
    static void AddWork(ExecT* exec, int workList, sk_sp<PipelineCreationTask> task) {
        if constexpr (std::is_same_v<ExecT, SkCallbackExecutor>) {
            exec->add({InlineCompileWrapper, task.release()}, workList);
        } else {
            exec->add([task] { InlineCompile(task); }, workList);
        }
    }
};

void PipelineManager::addTaskToWorkList(SharedContext*, sk_sp<PipelineCreationTask> task, Priority prio) {
    {
        SkAutoSpinlock l{fSpinLock};
        if (fExecutor) {
            int wl = (prio == Priority::kHigh) ? 0 : 1;
            PipelineManagerUtils::AddWork(fExecutor, wl, std::move(task));
            return;
        }
    }
    PipelineManagerUtils::InlineCompile(task);
}

sk_sp<GraphicsPipeline> PipelineManager::resolveHandle(const GraphicsPipelineHandle& handle) {
    if (auto* p = std::get_if<sk_sp<GraphicsPipeline>>(&handle.fTaskOrPipeline)) { return *p; }
    const auto& task = std::get<sk_sp<PipelineCreationTask>>(handle.fTaskOrPipeline);
    this->potentiallyWaitOn(task);
    return task->fPipeline;
}

sk_sp<PipelineCreationTask> PipelineManager::getWork(bool inclInProgress) {
    SkAutoSpinlock l{fSpinLock};
    if (fActiveTasks.count() == 0) { return nullptr; }
    using Iter = typename TaskMap::template Iter<sk_sp<PipelineCreationTask>>;
    for (Iter it = Iter::MakeBegin(&fActiveTasks), end = Iter::MakeEnd(&fActiveTasks); it != end; ++it) {
        if (inclInProgress || !(*it)->fStarted) { return *it; }
    }
    return nullptr;
}

void PipelineManager::wait() {
    while (auto t = this->getWork(false)) { PipelineManagerUtils::InlineCompile(t); }
    while (auto t = this->getWork(true)) { this->potentiallyWaitOn(t); }
}

void PipelineManager::shutDown() {
    {
        SkAutoSpinlock l{fSpinLock};
        fExecutor = nullptr;
    }
    this->wait();
    { SkDEBUGCODE(SkAutoSpinlock l{fSpinLock};) SkASSERT(!fExecutor && fActiveTasks.count() == 0); }
}

#if defined(GPU_TEST_UTILS)
void PipelineManager::wait_TestOnly() { this->wait(); }
PipelineManager::Stats PipelineManager::getStats() const {
    SkAutoSpinlock l{fSpinLock};
    return fStats;
}
#endif

sk_sp<PipelineCreationTask> PipelineManager::findOrCreateTask(
        SharedContext* sc, sk_sp<const RuntimeEffectDictionary> rtd, const UniqueKey& key,
        const GraphicsPipelineDesc& desc, const RenderPassDesc& rp, Priority prio) {
    SkAutoSpinlock l{fSpinLock};
    if (auto* t = fActiveTasks.find(key)) {
#if defined(GPU_TEST_UTILS)
        fStats.fNumPreemptivelyFoundTasks++;
#endif
        return *t;
    }
#if defined(GPU_TEST_UTILS)
    fStats.fNumTasksCreated++;
#endif
    sk_sp<PipelineCreationTask> t(new PipelineCreationTask(sc, std::move(rtd), key, desc, rp, prio == Priority::kHigh));
    fActiveTasks.set(t);
    return t;
}

void PipelineManager::removeTask(const sk_sp<PipelineCreationTask>& task) {
    SkAutoSpinlock l{fSpinLock};
    fActiveTasks.remove(task->fPipelineKey);
}

void PipelineManager::potentiallyWaitOn(const sk_sp<PipelineCreationTask>& task) {
    if (!PipelineManagerUtils::InlineCompile(task)) {
        task->fCompleted.wait(false, std::memory_order_acquire);
    }
}

}  // namespace skgpu::graphite
