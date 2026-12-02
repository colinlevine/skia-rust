/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.20 C++/Rust FFI bridge replacing 5 C++ files under `src/gpu/graphite/`:
//   RuntimeEffectDictionary.cpp
//   ComputePipeline.cpp
//   GraphicsPipeline.cpp
//   PipelineManager.cpp
//   SerializationUtils.cpp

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
#include "src/utils/SkShaderUtils.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <type_traits>
#include <vector>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kUnsupported) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kExternal) == 46);
static_assert(skgpu::graphite::kTextureFormatCount == 52);
static_assert(skgpu::graphite::kLoadOpCount == 3);
static_assert(skgpu::graphite::kStoreOpCount == 2);
static_assert(skgpu::graphite::RenderStep::kNumRenderSteps == 31);
static_assert(static_cast<uint8_t>(skgpu::graphite::PipelineCreationFlags::kForPrecompilation) == 1);

namespace {

using BytesCallback = void (*)(void*, const uint8_t*, size_t);
using Int32SpanCallback = void (*)(void*, const int32_t*, size_t);
using SnippetLookupCallback = bool (*)(void*, int32_t, const char**, int32_t*, bool*);
using IsUdKnownCallback = bool (*)(void*, int32_t);

struct RsSerializedAttachment {
    uint8_t format;
    uint8_t load_op;
    uint8_t store_op;
    uint8_t sample_count;
};

struct RsSerializedRP {
    RsSerializedAttachment color;
    RsSerializedAttachment color_resolve;
    RsSerializedAttachment depth_stencil;
    uint16_t write_swizzle_key;
    uint8_t sample_count;
};

static inline RsSerializedAttachment to_rs_att(const skgpu::graphite::AttachmentDesc& a) {
    return {
        static_cast<uint8_t>(a.fFormat),
        static_cast<uint8_t>(a.fLoadOp),
        static_cast<uint8_t>(a.fStoreOp),
        static_cast<uint8_t>(a.fSampleCount),
    };
}

static inline skgpu::graphite::AttachmentDesc from_rs_att(const RsSerializedAttachment& a) {
    return {
        static_cast<skgpu::graphite::TextureFormat>(a.format),
        static_cast<skgpu::graphite::LoadOp>(a.load_op),
        static_cast<skgpu::graphite::StoreOp>(a.store_op),
        static_cast<skgpu::graphite::SampleCount>(a.sample_count),
    };
}

static inline RsSerializedRP to_rs_rp(const skgpu::graphite::RenderPassDesc& rp) {
    return {
        to_rs_att(rp.fColorAttachment),
        to_rs_att(rp.fColorResolveAttachment),
        to_rs_att(rp.fDepthStencilAttachment),
        rp.fWriteSwizzle.asKey(),
        static_cast<uint8_t>(rp.fSampleCount),
    };
}

static bool dict_lookup_cb(void* ctx,
                           int32_t id,
                           const char** out_name,
                           int32_t* out_num_children,
                           bool* out_stores_sampler) {
    const auto* dict = static_cast<const skgpu::graphite::ShaderCodeDictionary*>(ctx);
    const skgpu::graphite::ShaderSnippet* entry = dict->getEntry(id);
    if (!entry) {
        return false;
    }
    *out_name = entry->fName;
    *out_num_children = entry->fNumChildren;
    *out_stores_sampler = entry->storesSamplerDescData();
    return true;
}

static bool dict_is_ud_known_cb(void* ctx, int32_t id) {
    const auto* dict = static_cast<const skgpu::graphite::ShaderCodeDictionary*>(ctx);
    return dict->isUserDefinedKnownRuntimeEffect(id);
}

static void copy_to_skstring(void* ctx, const uint8_t* ptr, size_t len) {
    auto* out = static_cast<SkString*>(ctx);
    out->set(reinterpret_cast<const char*>(ptr), len);
}

static void copy_to_skdata(void* ctx, const uint8_t* ptr, size_t len) {
    auto* out = static_cast<sk_sp<SkData>*>(ctx);
    *out = SkData::MakeWithCopy(ptr, len);
}

static void copy_to_i32_vec(void* ctx, const int32_t* ptr, size_t len) {
    auto* out = static_cast<std::vector<int32_t>*>(ctx);
    out->assign(ptr, ptr + len);
}

static inline void unique_key_words(const skgpu::UniqueKey& key, std::vector<uint32_t>& out) {
    out.clear();
    if (!key.isValid()) {
        return;
    }
    const size_t totalWords = key.size() / sizeof(uint32_t);
    const size_t dataCount = totalWords > 2 ? (totalWords - 2) : 0;
    out.reserve(1 + dataCount);
    out.push_back(key.hash());
    if (dataCount > 0) {
        const uint32_t* data = key.data();
        out.insert(out.end(), data, data + dataCount);
    }
}

}  // anonymous namespace

extern "C" {

// RuntimeEffectDictionary
bool skia_rs_graphite_shaders_rte_dict_set_effect(size_t dict_id, int32_t snippet_id, uint32_t hash);
bool skia_rs_graphite_shaders_rte_dict_set_mesh_spec(size_t dict_id, int32_t snippet_id, uint32_t hash);

// GraphicsPipeline
void skia_rs_graphite_shaders_format_pipeline_desc(const uint8_t* step_name,
                                                   size_t step_len,
                                                   const uint8_t* key_str,
                                                   size_t key_len,
                                                   BytesCallback out_cb,
                                                   void* ctx);

// SerializationUtils
bool skia_rs_graphite_shaders_serialize_pipeline_desc(uint32_t render_step_id,
                                                      const int32_t* paint_key,
                                                      size_t paint_key_len,
                                                      const RsSerializedRP* rp,
                                                      SnippetLookupCallback lookup_cb,
                                                      IsUdKnownCallback is_ud_known_cb,
                                                      void* lookup_ctx,
                                                      BytesCallback out_cb,
                                                      void* out_ctx);
bool skia_rs_graphite_shaders_deserialize_pipeline_desc(const uint8_t* data,
                                                        size_t data_len,
                                                        SnippetLookupCallback lookup_cb,
                                                        IsUdKnownCallback is_ud_known_cb,
                                                        void* lookup_ctx,
                                                        uint32_t* out_step_id,
                                                        RsSerializedRP* out_rp,
                                                        Int32SpanCallback key_cb,
                                                        void* key_ctx);
bool skia_rs_graphite_shaders_data_contains_ext_format(const uint8_t* data,
                                                       size_t data_len,
                                                       bool initial_ext,
                                                       SnippetLookupCallback lookup_cb,
                                                       IsUdKnownCallback is_ud_known_cb,
                                                       void* lookup_ctx,
                                                       bool* out_contains_ext);

// PipelineManager
void skia_rs_graphite_shaders_pm_create(size_t pm_id, bool has_executor);
void skia_rs_graphite_shaders_pm_destroy(size_t pm_id);
int32_t skia_rs_graphite_shaders_pm_priority_from_flags(uint8_t flags);
int32_t skia_rs_graphite_shaders_pm_select_work_list(size_t pm_id, int32_t priority);
bool skia_rs_graphite_shaders_pm_find_or_record_task(size_t pm_id,
                                                     const uint32_t* key,
                                                     size_t key_len,
                                                     uint64_t* out_handle);
void skia_rs_graphite_shaders_pm_insert_task(size_t pm_id,
                                             const uint32_t* key,
                                             size_t key_len,
                                             uint64_t handle);
void skia_rs_graphite_shaders_pm_mark_started(size_t pm_id,
                                              const uint32_t* key,
                                              size_t key_len);
void skia_rs_graphite_shaders_pm_remove_task(size_t pm_id,
                                             const uint32_t* key,
                                             size_t key_len);
bool skia_rs_graphite_shaders_pm_get_work(size_t pm_id,
                                          bool incl_in_progress,
                                          uint64_t* out_handle);
void skia_rs_graphite_shaders_pm_detach_executor(size_t pm_id);
void skia_rs_graphite_shaders_pm_stats(size_t pm_id, int32_t* out_found, int32_t* out_created);

}  // extern "C"

namespace skgpu::graphite {

// ============================================================================
// RuntimeEffectDictionary (`src/gpu/graphite/RuntimeEffectDictionary.cpp`)
// ============================================================================

void RuntimeEffectDictionary::set(int codeSnippetID, sk_sp<const SkRuntimeEffect> effect) {
    SkAutoSpinlock lock{fSpinLock};

    SkDEBUGCODE(bool ok = skia_rs_graphite_shaders_rte_dict_set_effect(
            reinterpret_cast<size_t>(this),
            codeSnippetID,
            SkRuntimeEffectPriv::Hash(*effect));)
    SkASSERT(ok || (!fDict.find(codeSnippetID) || (SkRuntimeEffectPriv::Hash(*fDict[codeSnippetID]) ==
                                                   SkRuntimeEffectPriv::Hash(*effect))));
    fDict.set(codeSnippetID, std::move(effect));
}

void RuntimeEffectDictionary::set(int codeSnippetID, sk_sp<const SkMeshSpecification> spec) {
    SkAutoSpinlock lock{fSpinLock};

    SkDEBUGCODE(bool ok = skia_rs_graphite_shaders_rte_dict_set_mesh_spec(
            reinterpret_cast<size_t>(this),
            codeSnippetID,
            SkMeshSpecificationPriv::Hash(*spec));)
    SkASSERT(ok || (!fMeshSpecDict.find(codeSnippetID) ||
                    SkMeshSpecificationPriv::Hash(**fMeshSpecDict.find(codeSnippetID)) ==
                            SkMeshSpecificationPriv::Hash(*spec)));
    fMeshSpecDict.set(codeSnippetID, std::move(spec));
}

// ============================================================================
// ComputePipeline (`src/gpu/graphite/ComputePipeline.cpp`)
// ============================================================================

ComputePipeline::ComputePipeline(const SharedContext* sharedContext)
        : Resource(sharedContext, Ownership::kOwned, /*gpuMemorySize=*/0) {}

// ============================================================================
// GraphicsPipeline (`src/gpu/graphite/GraphicsPipeline.cpp`)
// ============================================================================

GraphicsPipeline::GraphicsPipeline(const SharedContext* sharedContext,
                                   const PipelineInfo& pipelineInfo,
                                   std::string_view label)
        : Resource(sharedContext, Ownership::kOwned, /*gpuMemorySize=*/0, label)
        , fPipelineInfo(pipelineInfo) {}

GraphicsPipeline::~GraphicsPipeline() {
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
    static const char* kNames[2] = {"DeletionN", "DeletionP"};
    TRACE_EVENT_INSTANT2("skia.gpu",
                         TRACE_STR_STATIC(SK_UNSAFE_TODO(kNames[this->fromPrecompile()])),
                         TRACE_EVENT_SCOPE_THREAD,
                         "key", this->getPipelineInfo().fUniqueKeyHash,
                         "compilationID", this->getPipelineInfo().fCompilationID);
#endif
}

GraphicsPipeline::PipelineInfo::PipelineInfo(
        const ShaderInfo& shaderInfo,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t uniqueKeyHash,
        uint32_t compilationID)
        : fDstReadStrategy(shaderInfo.dstReadStrategy())
        , fNumFragTexturesAndSamplers(shaderInfo.numFragmentTexturesAndSamplers())
        , fHasCombinedUniforms(shaderInfo.hasCombinedUniforms())
        , fStorageBufferStages(shaderInfo.storageBufferStages())
        , fUniqueKeyHash(uniqueKeyHash)
        , fCompilationID(compilationID)
        , fFromPrecompile(pipelineCreationFlags & PipelineCreationFlags::kForPrecompilation) {
#if defined(GPU_TEST_UTILS)
    fSkSLVertexShader = SkShaderUtils::PrettyPrint(shaderInfo.vertexSkSL());
    fSkSLFragmentShader = SkShaderUtils::PrettyPrint(shaderInfo.fragmentSkSL());
#endif
}

#if defined(GPU_TEST_UTILS)
SkString GraphicsPipelineDesc::toString(const Caps* caps, ShaderCodeDictionary* dict) const {
    const char* stepName = RenderStep::RenderStepName(fRenderStepID);
    PaintParamsKey key = dict->lookup(fPaintID);
    SkString keyStr = key.toString(caps, dict);

    SkString tmp;
    skia_rs_graphite_shaders_format_pipeline_desc(
            reinterpret_cast<const uint8_t*>(stepName),
            std::strlen(stepName),
            reinterpret_cast<const uint8_t*>(keyStr.c_str()),
            keyStr.size(),
            &copy_to_skstring,
            &tmp);
    return tmp;
}
#endif

// ============================================================================
// SerializationUtils (`src/gpu/graphite/SerializationUtils.cpp`)
// ============================================================================

sk_sp<SkData> PipelineDescToData(const Caps* /*caps*/,
                                 ShaderCodeDictionary* shaderCodeDictionary,
                                 const GraphicsPipelineDesc& pipelineDesc,
                                 const RenderPassDesc& renderPassDesc) {
    PaintParamsKey key = shaderCodeDictionary->lookup(pipelineDesc.paintParamsID());
    SkSpan<const int32_t> keySpan = key.isValid() ? key.data() : SkSpan<const int32_t>{};
    RsSerializedRP rp = to_rs_rp(renderPassDesc);

    sk_sp<SkData> outData;
    bool ok = skia_rs_graphite_shaders_serialize_pipeline_desc(
            static_cast<uint32_t>(pipelineDesc.renderStepID()),
            keySpan.data(),
            keySpan.size(),
            &rp,
            &dict_lookup_cb,
            &dict_is_ud_known_cb,
            shaderCodeDictionary,
            &copy_to_skdata,
            &outData);
    return ok ? outData : nullptr;
}

bool DataToPipelineDesc(const Caps* caps,
                        ShaderCodeDictionary* shaderCodeDictionary,
                        const SkData* data,
                        GraphicsPipelineDesc* pipelineDesc,
                        RenderPassDesc* renderPassDesc) {
    if (!data) {
        return false;
    }

    uint32_t stepID = 0;
    RsSerializedRP rp{};
    std::vector<int32_t> keyWords;
    bool ok = skia_rs_graphite_shaders_deserialize_pipeline_desc(
            static_cast<const uint8_t*>(data->data()),
            data->size(),
            &dict_lookup_cb,
            &dict_is_ud_known_cb,
            shaderCodeDictionary,
            &stepID,
            &rp,
            &copy_to_i32_vec,
            &keyWords);
    if (!ok) {
        return false;
    }

    UniquePaintParamsID paintParamsID = UniquePaintParamsID::Invalid();
    if (!keyWords.empty()) {
        PaintParamsKey ppk(SkSpan<const int32_t>(keyWords.data(), keyWords.size()));
        paintParamsID = shaderCodeDictionary->findOrCreate(ppk);
    }

    *pipelineDesc = GraphicsPipelineDesc(static_cast<RenderStep::RenderStepID>(stepID),
                                         paintParamsID);
    renderPassDesc->fColorAttachment = from_rs_att(rp.color);
    renderPassDesc->fColorResolveAttachment = from_rs_att(rp.color_resolve);
    renderPassDesc->fDepthStencilAttachment = from_rs_att(rp.depth_stencil);
    renderPassDesc->fWriteSwizzle = SwizzleCtorAccessor::Make(rp.write_swizzle_key);
    renderPassDesc->fSampleCount = static_cast<SampleCount>(rp.sample_count);
    renderPassDesc->fDstReadStrategy = caps->getDstReadStrategy();
    return true;
}

bool DataContainsExternalFormat(const Caps* /*caps*/,
                                const ShaderCodeDictionary* shaderCodeDictionary,
                                const SkData* data,
                                bool* containsExtFormat) {
    if (!data) {
        return false;
    }
    bool initial = containsExtFormat ? *containsExtFormat : false;
    bool result = initial;
    bool ok = skia_rs_graphite_shaders_data_contains_ext_format(
            static_cast<const uint8_t*>(data->data()),
            data->size(),
            initial,
            &dict_lookup_cb,
            &dict_is_ud_known_cb,
            const_cast<ShaderCodeDictionary*>(shaderCodeDictionary),
            &result);
    if (ok && containsExtFormat) {
        *containsExtFormat = result;
    }
    return ok;
}

#if defined(GPU_TEST_UTILS)
void DumpPipelineDesc(const Caps* caps,
                      const char* label,
                      ShaderCodeDictionary* shaderCodeDictionary,
                      const GraphicsPipelineDesc& pipelineDesc,
                      const RenderPassDesc& renderPassDesc) {
    SkString pipelineStr = pipelineDesc.toString(caps, shaderCodeDictionary);
    SkString renderPassStr = renderPassDesc.toPipelineLabel();
    SkDebugf("%s: %s - %s\n", label, pipelineStr.c_str(), renderPassStr.c_str());
}

bool ComparePipelineDescs(const GraphicsPipelineDesc& a1, const RenderPassDesc& b1,
                          const GraphicsPipelineDesc& a2, const RenderPassDesc& b2) {
    return (a1 == a2) && (b1 == b2);
}
#endif

// ============================================================================
// PipelineManager (`src/gpu/graphite/PipelineManager.cpp`)
// ============================================================================

sk_sp<GraphicsPipeline> GraphicsPipelineHandle::pipelineOrNull() const {
    if (std::holds_alternative<sk_sp<GraphicsPipeline>>(fTaskOrPipeline)) {
        return std::get<sk_sp<GraphicsPipeline>>(fTaskOrPipeline);
    }
    const sk_sp<PipelineCreationTask>& task =
            std::get<sk_sp<PipelineCreationTask>>(fTaskOrPipeline);
    if (!task->fCompleted.load(std::memory_order_acquire)) {
        return nullptr;
    }
    return task->fPipeline;
}

GraphicsPipelineHandle::GraphicsPipelineHandle(sk_sp<PipelineCreationTask> task)
        : fTaskOrPipeline(std::move(task)) {}

GraphicsPipelineHandle::GraphicsPipelineHandle(sk_sp<GraphicsPipeline> pipeline)
        : fTaskOrPipeline(std::move(pipeline)) {}

PipelineManager::PipelineManager(ExecutorType* executor) : fExecutor(executor) {
    skia_rs_graphite_shaders_pm_create(reinterpret_cast<size_t>(this), executor != nullptr);
}

PipelineManager::~PipelineManager() {
    {
        SkDEBUGCODE(SkAutoSpinlock lock{fSpinLock};)
        SkASSERT(!fExecutor);
        SkASSERT(fActiveTasks.count() == 0);
    }
    skia_rs_graphite_shaders_pm_destroy(reinterpret_cast<size_t>(this));
}

const UniqueKey& PipelineManager::Traits::GetKey(const sk_sp<PipelineCreationTask>& task) {
    return task->fPipelineKey;
}

uint32_t PipelineManager::Traits::Hash(const UniqueKey& pipelineKey) {
    return pipelineKey.hash();
}

GraphicsPipelineHandle PipelineManager::createHandle(
        SharedContext* sharedContext,
        sk_sp<const RuntimeEffectDictionary> runtimeDict,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags) {
    GlobalCache* globalCache = sharedContext->globalCache();
    const Caps* caps = sharedContext->caps();

    Priority curPriority = static_cast<Priority>(
            skia_rs_graphite_shaders_pm_priority_from_flags(
                    static_cast<uint8_t>(pipelineCreationFlags.value())));

    UniqueKey pipelineKey = caps->makeGraphicsPipelineKey(pipelineDesc, renderPassDesc);

    sk_sp<GraphicsPipeline> pipeline =
            globalCache->findGraphicsPipeline(pipelineKey, pipelineCreationFlags);
    if (pipeline) {
        return GraphicsPipelineHandle(std::move(pipeline));
    }

    sk_sp<PipelineCreationTask> task = this->findOrCreateTask(sharedContext,
                                                              std::move(runtimeDict),
                                                              pipelineKey,
                                                              pipelineDesc,
                                                              renderPassDesc,
                                                              curPriority);

    bool shouldAddToWorkList = false;
    if (curPriority == Priority::kHigh && task->isLowPriority()) {
        shouldAddToWorkList = !task->fIsHighPriority.exchange(true);
    } else {
        shouldAddToWorkList = !task->fInWorkList.exchange(true);
    }

    if (shouldAddToWorkList) {
        this->addTaskToWorkList(sharedContext, task, curPriority);
    }

    return GraphicsPipelineHandle(std::move(task));
}

class PipelineManagerUtils {
public:
    static bool InlineCompile(const sk_sp<PipelineCreationTask>& task) {
        SkASSERT(task);
        if (task->fStarted.exchange(true)) {
            return false;
        }
        SkASSERT(task->fSharedContext);

        SharedContext* sharedContext = task->fSharedContext;
        PipelineManager* pipelineManager = sharedContext->pipelineManager();

        std::vector<uint32_t> kw;
        unique_key_words(task->fPipelineKey, kw);
        skia_rs_graphite_shaders_pm_mark_started(
                reinterpret_cast<size_t>(pipelineManager), kw.data(), kw.size());

        PipelineCreationFlags flags = task->isLowPriority()
                                              ? PipelineCreationFlags::kForPrecompilation
                                              : PipelineCreationFlags::kNone;

        task->fPipeline = sharedContext->findOrCreateGraphicsPipeline(
                task->fRuntimeDict.get(),
                task->fPipelineKey,
                task->fGraphicsPipelineDesc,
                task->fRenderPassDesc,
                flags);

        if (!task->fPipeline) {
            SKIA_LOG_W("Failed to create GraphicsPipeline!");
        }

        task->fSharedContext = nullptr;

        task->fCompleted.store(true, std::memory_order_release);
        task->fCompleted.notify_one();

        pipelineManager->removeTask(task);
        return true;
    }

    static void InlineCompileWrapper(void* context) {
        sk_sp<PipelineCreationTask> task(static_cast<PipelineCreationTask*>(context));
        InlineCompile(task);
    }

    template <typename ExecutorT>
    static void AddWork(ExecutorT* executor, int workList, sk_sp<PipelineCreationTask> task) {
        if constexpr (std::is_same_v<ExecutorT, SkCallbackExecutor>) {
            executor->add({InlineCompileWrapper, task.release()}, workList);
        } else {
            executor->add([task] { InlineCompile(task); }, workList);
        }
    }
};

void PipelineManager::addTaskToWorkList(SharedContext* /*sharedContext*/,
                                        sk_sp<PipelineCreationTask> task,
                                        Priority priority) {
    {
        SkAutoSpinlock lock{fSpinLock};

        int workList = skia_rs_graphite_shaders_pm_select_work_list(
                reinterpret_cast<size_t>(this), static_cast<int32_t>(priority));
        if (fExecutor && workList >= 0) {
            PipelineManagerUtils::AddWork(fExecutor, workList, std::move(task));
            return;
        }
    }

    PipelineManagerUtils::InlineCompile(task);
}

sk_sp<GraphicsPipeline> PipelineManager::resolveHandle(const GraphicsPipelineHandle& handle) {
    if (std::holds_alternative<sk_sp<GraphicsPipeline>>(handle.fTaskOrPipeline)) {
        return std::get<sk_sp<GraphicsPipeline>>(handle.fTaskOrPipeline);
    }

    const sk_sp<PipelineCreationTask>& task =
            std::get<sk_sp<PipelineCreationTask>>(handle.fTaskOrPipeline);
    this->potentiallyWaitOn(task);
    return task->fPipeline;
}

sk_sp<PipelineCreationTask> PipelineManager::getWork(bool inclInProgress) {
    SkAutoSpinlock lock{fSpinLock};

    if (fActiveTasks.count() == 0) {
        return nullptr;
    }

    using TaskMapIter = typename TaskMap::template Iter<sk_sp<PipelineCreationTask>>;

    TaskMapIter end = TaskMapIter::MakeEnd(&fActiveTasks);
    for (TaskMapIter it = TaskMapIter::MakeBegin(&fActiveTasks); it != end; ++it) {
        if (inclInProgress || !(*it)->fStarted) {
            return *it;
        }
    }
    return nullptr;
}

void PipelineManager::wait() {
    while (sk_sp<PipelineCreationTask> task = this->getWork(/*inclInProgress=*/false)) {
        PipelineManagerUtils::InlineCompile(task);
    }
    while (sk_sp<PipelineCreationTask> task = this->getWork(/*inclInProgress=*/true)) {
        this->potentiallyWaitOn(task);
    }
}

void PipelineManager::shutDown() {
    {
        SkAutoSpinlock lock{fSpinLock};
        fExecutor = nullptr;
        skia_rs_graphite_shaders_pm_detach_executor(reinterpret_cast<size_t>(this));
    }
    this->wait();

    {
        SkDEBUGCODE(SkAutoSpinlock lock{fSpinLock};)
        SkASSERT(!fExecutor);
        SkASSERT(fActiveTasks.count() == 0);
    }
}

#if defined(GPU_TEST_UTILS)
void PipelineManager::wait_TestOnly() {
    this->wait();
}

PipelineManager::Stats PipelineManager::getStats() const {
    SkAutoSpinlock lock{fSpinLock};
    Stats out{};
    skia_rs_graphite_shaders_pm_stats(
            reinterpret_cast<size_t>(this),
            &out.fNumPreemptivelyFoundTasks,
            &out.fNumTasksCreated);
    return out;
}
#endif

sk_sp<PipelineCreationTask> PipelineManager::findOrCreateTask(
        SharedContext* sharedContext,
        sk_sp<const RuntimeEffectDictionary> runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        Priority priority) {
    SkAutoSpinlock lock{fSpinLock};

    std::vector<uint32_t> kw;
    unique_key_words(pipelineKey, kw);
    uint64_t existingHandle = 0;

    sk_sp<PipelineCreationTask>* task = fActiveTasks.find(pipelineKey);
    if (task) {
        (void)skia_rs_graphite_shaders_pm_find_or_record_task(
                reinterpret_cast<size_t>(this), kw.data(), kw.size(), &existingHandle);
#if defined(GPU_TEST_UTILS)
        fStats.fNumPreemptivelyFoundTasks++;
#endif
        return *task;
    }

    (void)skia_rs_graphite_shaders_pm_find_or_record_task(
            reinterpret_cast<size_t>(this), kw.data(), kw.size(), &existingHandle);
#if defined(GPU_TEST_UTILS)
    fStats.fNumTasksCreated++;
#endif

    sk_sp<PipelineCreationTask> newTask(new PipelineCreationTask(sharedContext,
                                                                 std::move(runtimeDict),
                                                                 pipelineKey,
                                                                 pipelineDesc,
                                                                 renderPassDesc,
                                                                 priority == Priority::kHigh));
    skia_rs_graphite_shaders_pm_insert_task(
            reinterpret_cast<size_t>(this),
            kw.data(),
            kw.size(),
            reinterpret_cast<uint64_t>(newTask.get()));
    fActiveTasks.set(newTask);
    return newTask;
}

void PipelineManager::removeTask(const sk_sp<PipelineCreationTask>& task) {
    SkAutoSpinlock lock{fSpinLock};

    std::vector<uint32_t> kw;
    unique_key_words(task->fPipelineKey, kw);
    skia_rs_graphite_shaders_pm_remove_task(
            reinterpret_cast<size_t>(this), kw.data(), kw.size());
    fActiveTasks.remove(task->fPipelineKey);
}

void PipelineManager::potentiallyWaitOn(const sk_sp<PipelineCreationTask>& task) {
    if (PipelineManagerUtils::InlineCompile(task)) {
        return;
    }
    task->fCompleted.wait(false, std::memory_order_acquire);
}

}  // namespace skgpu::graphite
