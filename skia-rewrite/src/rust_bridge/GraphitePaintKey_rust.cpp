/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.20 C++/Rust FFI bridge replacing 3 C++ files under `src/gpu/graphite/`:
//   KeyContext.cpp
//   PaintParamsKey.cpp
//   PaintParams.cpp

#include "include/core/SkColorSpace.h"
#include "include/core/SkShader.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkBlendModeBlender.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/effects/colorfilters/SkColorFilterBase.h"
#include "src/gpu/Blend.h"
#include "src/gpu/DitherUtils.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/KeyContext.h"
#include "src/gpu/graphite/KeyHelpers.h"
#include "src/gpu/graphite/PaintParams.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/ShaderCodeDictionary.h"
#include "src/gpu/graphite/draw/DrawContext.h"
#include "src/gpu/graphite/layout/PipelineData.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>

using namespace skia_private;

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(skgpu::graphite::KeyGenFlags::kDisableSamplingOptimization) == 0x1);
static_assert(static_cast<uint8_t>(skgpu::graphite::KeyGenFlags::kSpecializeColorSpaceXform) == 0x2);
static_assert(static_cast<uint8_t>(skgpu::graphite::KeyGenFlags::kDisableAlphaOnlyImageColorization) == 0x4);
static_assert(static_cast<uint8_t>(skgpu::graphite::KeyGenFlags::kPreferFixedSrcBlend) == 0x8);

static_assert(static_cast<uint8_t>(skgpu::graphite::DstUsage::kNone) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstUsage::kDependsOnDst) == 0b0001);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstUsage::kDstReadRequired) == 0b0010);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstUsage::kAdvancedBlend) == 0b0100);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstUsage::kDstOnlyUsedByRenderer) == 0b1000);

static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kNone) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kSingleChannel) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kLCD) == 2);

namespace {

using BytesCallback = void (*)(void*, const uint8_t*, size_t);
using SnippetLookupCallback = bool (*)(void*, int32_t, const char**, int32_t*, bool*);
using IsUdKnownCallback = bool (*)(void*, int32_t);
using FormatSamplerCallback = void (*)(void*, uint32_t, uint64_t, BytesCallback, void*);

struct KeyFmtCtx {
    const skgpu::graphite::Caps* caps;
    const skgpu::graphite::ShaderCodeDictionary* dict;
};

static bool key_dict_lookup_cb(void* raw_ctx,
                               int32_t id,
                               const char** out_name,
                               int32_t* out_num_children,
                               bool* out_stores_sampler) {
    const auto* ctx = static_cast<const KeyFmtCtx*>(raw_ctx);
    const skgpu::graphite::ShaderSnippet* entry = ctx->dict->getEntry(id);
    if (!entry) {
        return false;
    }
    *out_name = entry->fName;
    *out_num_children = entry->fNumChildren;
    *out_stores_sampler = entry->storesSamplerDescData();
    return true;
}

static bool key_dict_is_ud_known_cb(void* raw_ctx, int32_t id) {
    const auto* ctx = static_cast<const KeyFmtCtx*>(raw_ctx);
    return ctx->dict->isUserDefinedKnownRuntimeEffect(id);
}

static void key_fmt_sampler_cb(void* raw_ctx,
                               uint32_t info_bits,
                               uint64_t format,
                               BytesCallback emit_cb,
                               void* emit_ctx) {
    const auto* ctx = static_cast<const KeyFmtCtx*>(raw_ctx);
    if (!ctx->caps) {
        return;
    }
    skgpu::graphite::ImmutableSamplerInfo info{info_bits, format};
    std::string tmp = ctx->caps->toString(info);
    if (!tmp.empty()) {
        emit_cb(emit_ctx, reinterpret_cast<const uint8_t*>(tmp.data()), tmp.size());
    }
}

static void append_to_skstring(void* ctx, const uint8_t* ptr, size_t len) {
    auto* out = static_cast<SkString*>(ctx);
    out->append(reinterpret_cast<const char*>(ptr), len);
}

}  // anonymous namespace

extern "C" {

// KeyContext
uint8_t skia_rs_graphite_shaders_key_ctx_initial_flags(uint8_t initial_flags,
                                                       bool has_half_int_precision);
uint8_t skia_rs_graphite_shaders_key_ctx_rte_child_flags(bool is_explicit);
uint8_t skia_rs_graphite_shaders_key_ctx_mesh_child_flags();

// PaintParamsKey
int32_t skia_rs_graphite_shaders_encode_data_size(int32_t size);
bool skia_rs_graphite_shaders_key_is_serializable(const int32_t* key_data,
                                                  size_t key_len,
                                                  SnippetLookupCallback lookup_cb,
                                                  IsUdKnownCallback is_ud_known_cb,
                                                  void* ctx);
void skia_rs_graphite_shaders_key_to_string(const int32_t* key_data,
                                            size_t key_len,
                                            int32_t indent,
                                            SnippetLookupCallback lookup_cb,
                                            IsUdKnownCallback is_ud_known_cb,
                                            FormatSamplerCallback fmt_sampler_cb,
                                            void* ctx,
                                            BytesCallback out_cb,
                                            void* out_ctx);

// PaintParams
bool skia_rs_graphite_shaders_should_dither(bool paint_dither,
                                            int32_t dst_color_type,
                                            bool has_image_shader,
                                            bool has_shader,
                                            bool shader_is_constant);
int32_t skia_rs_graphite_shaders_effective_coverage(int32_t renderer_coverage,
                                                    bool has_analytic_clip);
uint8_t skia_rs_graphite_shaders_get_dst_usage(bool has_final_blender,
                                               int32_t final_blend_mode,
                                               int32_t renderer_coverage,
                                               bool has_analytic_clip,
                                               bool can_use_hw_blending);
void skia_rs_graphite_shaders_finalize_blend_and_dst_usage(int32_t final_blend_mode,
                                                           uint8_t base_dst_usage,
                                                           bool is_opaque,
                                                           uint8_t key_gen_flags,
                                                           int32_t* out_blend_mode,
                                                           uint8_t* out_dst_usage,
                                                           bool* out_use_fixed);
bool skia_rs_graphite_shaders_primitive_blend_is_opaque(bool has_mode,
                                                        int32_t prim_blend,
                                                        bool src_is_opaque);

}  // extern "C"

namespace skgpu::graphite {

// ============================================================================
// KeyContext (`src/gpu/graphite/KeyContext.cpp`)
// ============================================================================

KeyContext::KeyContext(const Caps* caps,
                       PaintParamsKeyBuilder* paintParamsKeyBuilder,
                       PipelineDataGatherer* pipelineDataGatherer,
                       ShaderCodeDictionary* dict,
                       sk_sp<RuntimeEffectDictionary> rtEffectDict,
                       const SkColorInfo& dstColorInfo)
        : fCaps(caps)
        , fRecorder(nullptr)
        , fPaintParamsKeyBuilder(paintParamsKeyBuilder)
        , fPipelineDataGatherer(pipelineDataGatherer)
        , fDictionary(dict)
        , fRTEffectDict(std::move(rtEffectDict))
        , fDstColorInfo(dstColorInfo) {}

KeyContext::KeyContext(Recorder* recorder,
                       DrawContext* drawContext,
                       PaintParamsKeyBuilder* paintParamsKeyBuilder,
                       PipelineDataGatherer* pipelineDataGatherer,
                       const SkM44& local2Dev,
                       const SkRect& clipDrawBounds,
                       const SkColorInfo& dstColorInfo,
                       SkEnumBitMask<KeyGenFlags> initialFlags,
                       const SkColor4f& paintColor)
        : fCaps(recorder->priv().caps())
        , fRecorder(recorder)
        , fDC(drawContext)
        , fPaintParamsKeyBuilder(paintParamsKeyBuilder)
        , fPipelineDataGatherer(pipelineDataGatherer)
        , fDictionary(recorder->priv().shaderCodeDictionary())
        , fRTEffectDict(recorder->priv().runtimeEffectDictionary())
        , fLocal2Dev(local2Dev)
        , fClipDrawBounds(clipDrawBounds)
        , fLocalMatrix(nullptr)
        , fDstColorInfo(dstColorInfo)
        , fKeyGenFlags(static_cast<KeyGenFlags>(skia_rs_graphite_shaders_key_ctx_initial_flags(
                  static_cast<uint8_t>(initialFlags.value()),
                  SkMatrixPriv::TranslationHasHalfIntPrecision(fLocal2Dev)))) {
    fPaintColor = PaintParams::Color4fPrepForDst(paintColor, fDstColorInfo).makeOpaque().premul();
    fPaintColor.fA = paintColor.fA;
}

KeyContext::KeyContext(const KeyContext& other, SkEnumBitMask<KeyGenFlags> xtraFlags)
        : fCaps(other.fCaps)
        , fRecorder(other.fRecorder)
        , fDC(other.fDC)
        , fPaintParamsKeyBuilder(other.fPaintParamsKeyBuilder)
        , fPipelineDataGatherer(other.fPipelineDataGatherer)
        , fDictionary(other.fDictionary)
        , fRTEffectDict(other.fRTEffectDict)
        , fLocal2Dev(other.fLocal2Dev)
        , fClipDrawBounds(other.fClipDrawBounds)
        , fLocalMatrix(other.fLocalMatrix)
        , fDstColorInfo(other.fDstColorInfo)
        , fPaintColor(other.fPaintColor)
        , fKeyGenFlags(other.fKeyGenFlags | xtraFlags) {}

KeyContext::~KeyContext() {}

KeyContext& KeyContext::operator=(const KeyContext&) = default;

sk_sp<RuntimeEffectDictionary> KeyContext::rtEffectDict() const { return fRTEffectDict; }

KeyContext KeyContext::forRuntimeEffect(const SkRuntimeEffect* effect, int child) const {
    uint8_t extra = skia_rs_graphite_shaders_key_ctx_rte_child_flags(
            SkRuntimeEffectPriv::ChildSampleUsage(effect, child).isExplicit());
    return this->withExtraFlags(static_cast<KeyGenFlags>(extra));
}

KeyContext KeyContext::forMeshSpecChild() const {
    uint8_t extra = skia_rs_graphite_shaders_key_ctx_mesh_child_flags();
    return this->withExtraFlags(static_cast<KeyGenFlags>(extra));
}

// ============================================================================
// PaintParamsKey (`src/gpu/graphite/PaintParamsKey.cpp`)
// ============================================================================

#ifdef SK_DEBUG
void PaintParamsKeyBuilder::checkReset() {
    SkASSERT(!fLocked);
    SkASSERT(fData.empty());
    SkASSERT(fStack.empty());
    SkASSERT(!fHasError);
}

void PaintParamsKeyBuilder::pushStack(int32_t codeSnippetID) {
    SkASSERT(!fLocked);
    SkASSERT(fDict->isValidID(codeSnippetID));
    SkASSERT(codeSnippetID != (int)BuiltInCodeSnippetID::kError || fHasError);

    if (!fStack.empty()) {
        fStack.back().fNumActualChildren++;
        SkASSERT(fStack.back().fNumActualChildren <= fStack.back().fNumExpectedChildren);
    }

    const ShaderSnippet* snippet = fDict->getEntry(codeSnippetID);
    fStack.push_back({codeSnippetID, snippet->fNumChildren});
}

void PaintParamsKeyBuilder::validateData(size_t dataSize) {
    SkASSERT(dataSize <= PaintParamsKey::kEmbeddedDataSizeLimit);
    SkASSERT(!fLocked);
    SkASSERT(!fStack.empty());
    const ShaderSnippet* snippet = fDict->getEntry(fStack.back().fCodeSnippetID);
    SkASSERT(snippet->storesSamplerDescData());
    SkASSERT(fStack.back().fDataSize < 0);
    fStack.back().fDataSize = SkTo<int>(dataSize);
}

void PaintParamsKeyBuilder::popStack() {
    SkASSERT(!fLocked);
    SkASSERT(!fStack.empty());
    SkASSERT(fStack.back().fNumActualChildren == fStack.back().fNumExpectedChildren);
    const bool expectsData = fDict->getEntry(fStack.back().fCodeSnippetID)->storesSamplerDescData();
    const bool hasData = fStack.back().fDataSize >= 0;
    SkASSERT(expectsData == hasData);
    fStack.pop_back();
}

void PaintParamsKeyBuilder::validateReplacement(int32_t oldCodeSnippetID,
                                                int32_t newCodeSnippetID) {
    SkASSERT(oldCodeSnippetID >= 0 && oldCodeSnippetID < kBuiltInCodeSnippetIDCount);
    SkASSERT(newCodeSnippetID >= 0 && newCodeSnippetID < kBuiltInCodeSnippetIDCount);

    const ShaderSnippet* oldSnippet = fDict->getEntry(oldCodeSnippetID);
    const ShaderSnippet* newSnippet = fDict->getEntry(newCodeSnippetID);

    SkASSERT(oldSnippet->fNumChildren == newSnippet->fNumChildren);
    SkASSERT(oldSnippet->fUniforms.size() == newSnippet->fUniforms.size());
    for (int u = 0; u < oldSnippet->fUniforms.size(); ++u) {
        const Uniform& oldU = oldSnippet->fUniforms[u];
        const Uniform& newU = newSnippet->fUniforms[u];
        SkASSERT(oldU.type() == newU.type());
        SkASSERT(oldU.count() == newU.count());
        SkASSERT(oldU.isPaintColor() == newU.isPaintColor());
    }
    SkASSERT(oldSnippet->fTexturesAndSamplers.size() == newSnippet->fTexturesAndSamplers.size());
    SkASSERT(!oldSnippet->storesSamplerDescData());
    SkASSERT(!newSnippet->storesSamplerDescData());
}
#endif

PaintParamsKey PaintParamsKey::clone(SkArenaAlloc* arena) const {
    int32_t* newData = arena->makeArrayDefault<int32_t>(fData.size());
    SK_UNSAFE_TODO(memcpy(newData, fData.data(), fData.size_bytes()));
    return PaintParamsKey({newData, fData.size()});
}

ShaderNode* PaintParamsKey::createNode(const ShaderCodeDictionary* dict,
                                       int* currentIndex,
                                       SkArenaAlloc* arena) const {
    SkASSERT(*currentIndex < SkTo<int>(fData.size()));
    const int32_t index = (*currentIndex)++;
    const int32_t id = fData[index];
    SkASSERT(id >= 0);

    const ShaderSnippet* entry = dict->getEntry(id);
    if (!entry) {
        SKIA_LOG_E("Unknown snippet ID in key: %d", id);
        return nullptr;
    }

    SkSpan<const uint32_t> dataSpan = {};
    if (entry->storesSamplerDescData()) {
        const int storedDataLengthIdx = (*currentIndex)++;
        SkASSERT(storedDataLengthIdx < SkTo<int>(fData.size()));
        const int dataLength = skia_rs_graphite_shaders_encode_data_size(fData[storedDataLengthIdx]);
        SkASSERT(dataLength >= 0 && dataLength <= kEmbeddedDataSizeLimit);
        SkASSERT(storedDataLengthIdx + dataLength < SkTo<int>(fData.size()));

        SkSpan<const int32_t> signedDataSpan = fData.subspan(storedDataLengthIdx + 1, dataLength);
        dataSpan = {reinterpret_cast<const uint32_t*>(signedDataSpan.data()),
                    static_cast<size_t>(dataLength)};
        *currentIndex += dataLength;
    }

    ShaderNode** childArray = arena->makeArray<ShaderNode*>(entry->fNumChildren);
    for (int i = 0; i < entry->fNumChildren; ++i) {
        ShaderNode* child = this->createNode(dict, currentIndex, arena);
        if (!child) {
            return nullptr;
        }
        SK_UNSAFE_TODO(childArray[i]) = child;
    }

    return arena->make<ShaderNode>(
            entry, SkSpan(childArray, entry->fNumChildren), id, index, dataSpan);
}

bool lift_coord_expressions(SkSpan<ShaderNode*> nodes, int* availableVaryings) {
    bool anyNeedLocalCoords = false;

    for (ShaderNode* node : nodes) {
        bool curNeedsLocalCoords =
                SkToBool(node->requiredFlags() & SnippetRequirementFlags::kLocalCoords);

        if (*availableVaryings > 0 && curNeedsLocalCoords &&
            node->entry()->fLiftableExpressionType ==
                    ShaderSnippet::LiftableExpressionType::kLocalCoords) {
            --*availableVaryings;

#if !defined(SK_USE_LEGACY_UNIFORM_LIFTING_GRAPHITE)
            const bool childNeedsOurCoords =
                    lift_coord_expressions(node->children(), availableVaryings);
            if (!childNeedsOurCoords) {
                node->setOmitExpressionFlag();
            } else {
                node->setLiftExpressionFlag();
            }
#else
            node->setLiftExpressionFlag();
#endif
            curNeedsLocalCoords = false;
            node->unsetLocalCoordsFlag();

#if !defined(SK_USE_LEGACY_UNIFORM_LIFTING_GRAPHITE)
        } else if (*availableVaryings > 0 &&
                   node->requiredFlags() & SnippetRequirementFlags::kPassthroughLocalCoords) {
            const bool entryNeedsLocalCoords = node->entry()->needsLocalCoords();
            const bool childNeedsLocalCoords =
                    lift_coord_expressions(node->children(), availableVaryings);
            curNeedsLocalCoords = entryNeedsLocalCoords || childNeedsLocalCoords;
            if (!curNeedsLocalCoords) {
                node->unsetLocalCoordsFlag();
            }
#endif
        }

        anyNeedLocalCoords |= curNeedsLocalCoords;
    }

    return anyNeedLocalCoords;
}

void lift_color_expressions(SkSpan<ShaderNode*> nodes, int* availableVaryings) {
#if !defined(SK_USE_LEGACY_UNIFORM_LIFTING_GRAPHITE)
    for (ShaderNode* node : nodes) {
        if (*availableVaryings > 0 &&
            node->entry()->fLiftableExpressionType ==
                    ShaderSnippet::LiftableExpressionType::kPriorStageOutput) {
            --*availableVaryings;
            node->setLiftExpressionFlag();
        }
    }
#endif
}

RootNodesInfo PaintParamsKey::getRootNodes(const Caps* caps,
                                           const ShaderCodeDictionary* dict,
                                           const RuntimeEffectDictionary* rteDict,
                                           SkArenaAlloc* arena,
                                           int availableVaryings,
                                           bool canLiftCoords) const {
    const int keySize = SkTo<int>(fData.size());

    RootNodesInfo rootsInfo;
    STArray<4, ShaderNode*> roots;
    STArray<2, ShaderNode*> liftableRoots;
    int currentIndex = 0;
    while (currentIndex < keySize) {
        int32_t blockMarker = fData[currentIndex++];
        if (blockMarker >= 0) {
            return {};
        }
        RootBlockType type = static_cast<RootBlockType>(blockMarker);
        ShaderNode* root = this->createNode(dict, &currentIndex, arena);
        if (!root) {
            return {};
        }
        roots.push_back(root);
        switch (type) {
            case RootBlockType::kSrcColor:
                SkASSERT(!rootsInfo.fSrcColor);
                rootsInfo.fSrcColor = root;
                liftableRoots.push_back(root);
                break;
            case RootBlockType::kFinalBlend:
                SkASSERT(!rootsInfo.fFinalBlend);
                rootsInfo.fFinalBlend = root;
                liftableRoots.push_back(root);
                break;
            case RootBlockType::kClip:
                SkASSERT(!rootsInfo.fClip);
                rootsInfo.fClip = root;
                break;
            case RootBlockType::kMeshShader:
                SkASSERT(!rootsInfo.fMeshShader);
                rootsInfo.fMeshShader = root;
                break;
            default:
                SkUNREACHABLE;
        }
    }

    if (rootsInfo.fMeshShader) {
        rootsInfo.fMeshSpec = rteDict->findMeshSpec(rootsInfo.fMeshShader->codeSnippetId());
        if (!rootsInfo.fMeshSpec) {
            return {};
        }
    }

    if (canLiftCoords) {
        lift_coord_expressions(liftableRoots, &availableVaryings);
    }
    if (caps->storageBufferSupport()) {
        lift_color_expressions(liftableRoots, &availableVaryings);
    }

    const ShaderNode** rootSpan = arena->makeArray<const ShaderNode*>(roots.size());
    SK_UNSAFE_TODO(memcpy(rootSpan, roots.data(), roots.size_bytes()));
    rootsInfo.fRoots = SkSpan(rootSpan, roots.size());
    return rootsInfo;
}

SkString PaintParamsKey::toString(const Caps* caps, const ShaderCodeDictionary* dict) const {
    KeyFmtCtx ctx{caps, dict};
    SkString str;
    skia_rs_graphite_shaders_key_to_string(
            fData.data(),
            fData.size(),
            /*indent=*/-1,
            &key_dict_lookup_cb,
            &key_dict_is_ud_known_cb,
            &key_fmt_sampler_cb,
            &ctx,
            &append_to_skstring,
            &str);
    return str;
}

#ifdef SK_DEBUG
void PaintParamsKey::dump(const Caps* caps,
                          const ShaderCodeDictionary* dict,
                          UniquePaintParamsID id) const {
    const int keySize = SkTo<int>(fData.size());
    SkDebugf("--------------------------------------\n");
    SkDebugf("PaintParamsKey %u (keySize: %d): ", id.asUInt(), keySize);
    const int32_t* data = fData.data();
    for (int i = 0; i < keySize; ++i) {
        SkDebugf("%x ", SK_UNSAFE_TODO((uint32_t)data[i]));
    }
    SkDebugf("\n");

    KeyFmtCtx ctx{caps, dict};
    SkString nodeStr;
    skia_rs_graphite_shaders_key_to_string(
            fData.data(),
            fData.size(),
            /*indent=*/1,
            &key_dict_lookup_cb,
            &key_dict_is_ud_known_cb,
            &key_fmt_sampler_cb,
            &ctx,
            &append_to_skstring,
            &nodeStr);
    SkDebugf("%s", nodeStr.c_str());
}
#endif

bool PaintParamsKey::isSerializable(const ShaderCodeDictionary* dict) const {
    KeyFmtCtx ctx{nullptr, dict};
    return skia_rs_graphite_shaders_key_is_serializable(
            fData.data(),
            fData.size(),
            &key_dict_lookup_cb,
            &key_dict_is_ud_known_cb,
            &ctx);
}

// ============================================================================
// PaintParams & ShadingParams (`src/gpu/graphite/PaintParams.cpp`)
// ============================================================================

namespace {

bool should_dither(const PaintParams& p, SkColorType dstCT) {
    bool hasShader = p.shader() != nullptr;
    bool shaderIsConst = hasShader ? as_SB(p.shader())->isConstant() : false;
    return skia_rs_graphite_shaders_should_dither(
            p.dither(),
            static_cast<int32_t>(dstCT),
            p.imageShader() != nullptr,
            hasShader,
            shaderIsConst);
}

std::pair<const SkBlender*, SkBlendMode> get_final_blend(const SkBlender* blender) {
    if (!blender) {
        return {nullptr, SkBlendMode::kSrcOver};
    }
    auto optionalBlendMode = as_BB(blender)->asBlendMode();
    if (optionalBlendMode.has_value()) {
        return {nullptr, *optionalBlendMode};
    }
    return {blender, SkBlendMode::kSrc};
}

SkEnumBitMask<DstUsage> get_dst_usage(const Caps* caps,
                                      TextureFormat targetFormat,
                                      const PaintParams& paint,
                                      Coverage rendererCoverage,
                                      const SkShader* clipShader,
                                      const NonMSAAClip& nonMSAAClip) {
    const bool hasFinalBlender = paint.finalBlender() != nullptr;
    const bool hasAnalyticClip = clipShader || !nonMSAAClip.isEmpty();
    const SkBlendMode finalBlendMode =
            hasFinalBlender ? SkBlendMode::kSrc : paint.finalBlendMode();
    const Coverage effectiveCoverage = static_cast<Coverage>(
            skia_rs_graphite_shaders_effective_coverage(
                    static_cast<int32_t>(rendererCoverage), hasAnalyticClip));
    const bool canUseHw = hasFinalBlender
            ? false
            : CanUseHardwareBlending(caps, targetFormat, finalBlendMode, effectiveCoverage);
    uint8_t usage = skia_rs_graphite_shaders_get_dst_usage(
            hasFinalBlender,
            static_cast<int32_t>(finalBlendMode),
            static_cast<int32_t>(rendererCoverage),
            hasAnalyticClip,
            canUseHw);
    return static_cast<DstUsage>(usage);
}

}  // anonymous namespace

PaintParams::PaintParams(const SkPaint& paint,
                         const SimpleImage* imageOverride,
                         const SkBlender* primitiveBlender,
                         bool skipColorXform,
                         bool ignoreShader)
        : fColor(paint.getColor4f())
        , fFinalBlend(get_final_blend(paint.getBlender()))
        , fShader(ignoreShader ? nullptr : paint.getShader())
        , fImageShader(imageOverride)
        , fColorFilter(paint.getColorFilter())
        , fPrimitiveBlender(primitiveBlender)
        , fSkipColorXform(skipColorXform)
        , fDither(paint.isDither()) {
    if (fFinalBlend.second == SkBlendMode::kClear) {
        fFinalBlend.second = SkBlendMode::kSrc;
        fColor = SkColors::kTransparent;
        fShader = nullptr;
        fImageShader = nullptr;
        fColorFilter = nullptr;
        fPrimitiveBlender = nullptr;
        fDither = false;
    } else if (!fPrimitiveBlender) {
        SkColor4f constantColor;
        if (fShader && as_SB(fShader)->isConstant(&constantColor)) {
            float origA = fColor.fA;
            fColor = constantColor;
            fColor.fA *= origA;
            fShader = nullptr;
        }
        if (!fShader && !fImageShader && fColorFilter) {
            fColor = fColorFilter->filterColor4f(
                    fColor, sk_srgb_singleton(), sk_srgb_singleton());
            fColorFilter = nullptr;
        }
    }
}

PaintParams::PaintParams(const SkPaint& paint,
                         const SkBlender* primitiveBlender,
                         bool skipColorXform,
                         bool ignoreShader)
        : PaintParams(paint, nullptr, primitiveBlender, skipColorXform, ignoreShader) {}

PaintParams::PaintParams(const SkPaint& paint, const SimpleImage& imageOverride, float xtraAlpha)
        : PaintParams(paint,
                      &imageOverride,
                      nullptr,
                      false,
                      !SkColorTypeIsAlphaOnly(imageOverride.fImage->colorType())) {
    fColor.fA *= xtraAlpha;
}

PaintParams::PaintParams(const SkPaint& paint, const SkColor4f& colorOverride)
        : PaintParams(paint, nullptr, nullptr, false, true) {
    float newAlpha = fColor.fA * colorOverride.fA;
    fColor = colorOverride.withAlpha(newAlpha);
}

PaintParams::PaintParams(const SkColor4f& color, SkBlendMode finalBlendMode)
        : fColor(finalBlendMode == SkBlendMode::kClear ? SkColors::kTransparent : color)
        , fFinalBlend({nullptr, finalBlendMode == SkBlendMode::kClear ? SkBlendMode::kSrc
                                                                      : finalBlendMode})
        , fShader(nullptr)
        , fImageShader(nullptr)
        , fColorFilter(nullptr)
        , fPrimitiveBlender(nullptr)
        , fSkipColorXform(false)
        , fDither(false) {}

PaintParams PaintParams::makeWithPrimitiveColor(const SkBlender* primitiveBlender,
                                                const SkColor4f& primitiveColorOverride) const {
    PaintParams copy = *this;
    copy.fPrimitiveBlender = primitiveBlender;
    copy.fPrimitiveColorOverride = primitiveColorOverride;
    return copy;
}

SkColor4f PaintParams::Color4fPrepForDst(SkColor4f srcColor, const SkColorInfo& dstColorInfo) {
    SkColorSpaceXformSteps steps(sk_srgb_singleton(), kUnpremul_SkAlphaType,
                                 dstColorInfo.colorSpace(), kUnpremul_SkAlphaType);
    SkColor4f result = srcColor;
    steps.apply(result.vec());
    return result;
}

PaintParams PaintParams::makeWithMesh(const SkMesh& mesh) const {
    PaintParams copy = *this;
    copy.fMeshSpec = mesh.spec();
    copy.fMeshChildren = mesh.children();
    copy.fPrimitiveColorSpace = SkMeshSpecificationPriv::ColorSpace(*mesh.spec());
    copy.fPrimitiveAlphaType = SkMeshSpecificationPriv::AlphaType(*mesh.spec());
    return copy;
}

#if defined(SK_DEBUG)
PaintParams PaintParams::MakeOpaque(const PaintParams& paint) {
    PaintParams opaque = paint;
    opaque.fFinalBlend = {nullptr, SkBlendMode::kSrc};
    opaque.fColor = opaque.fColor.makeOpaque();
    return opaque;
}
#endif

ShadingParams::ShadingParams(const Caps* caps,
                             const PaintParams& paint,
                             const NonMSAAClip& nonMSAAClip,
                             const SkShader* clipShader,
                             Coverage coverage,
                             TextureFormat targetFormat)
        : fPaint(paint)
        , fNonMSAAClip(nonMSAAClip)
        , fClipShader(clipShader)
        , fDstUsage(get_dst_usage(caps, targetFormat, paint, coverage, fClipShader, fNonMSAAClip))
#if defined(SK_DEBUG)
        , fCoverage(coverage)
#endif
{}

bool ShadingParams::addPaintColorToKey(const KeyContext& keyContext) const {
    const auto& simpleImage = fPaint.imageShader();
    if (simpleImage) {
        if (fPaint.shader()) {
            SkASSERT(SkColorTypeIsAlphaOnly(simpleImage->fImage->colorType()));
            Blend(keyContext,
                  [&]() { AddFixedBlendMode(keyContext, SkBlendMode::kDstIn); },
                  [&]() {
                      AddToKey(keyContext.withExtraFlags(
                                       KeyGenFlags::kDisableAlphaOnlyImageColorization),
                               *simpleImage);
                  },
                  [&]() { AddToKey(keyContext, fPaint.shader()); });
            return false;
        } else {
            AddToKey(keyContext, *simpleImage);
            return simpleImage->fImage->isOpaque();
        }
    } else if (fPaint.shader()) {
        AddToKey(keyContext, fPaint.shader());
        return fPaint.shader()->isOpaque();
    } else {
        RGBPaintColorBlock::AddBlock(keyContext);
        return true;
    }
}

bool ShadingParams::handlePrimitiveColor(const KeyContext& keyContext) const {
    if (!fPaint.primitiveBlender()) {
        return this->addPaintColorToKey(keyContext);
    }

    std::optional<SkBlendMode> primBlend = as_BB(fPaint.primitiveBlender())->asBlendMode();
    const bool canSkipBlendStep =
            fPaint.skipPrimitiveColorXform() && primBlend == SkBlendMode::kDst;

    std::optional<SkPMColor4f> primColorOverride;
    if (fPaint.primitiveColorOverride()) {
        primColorOverride = PaintParams::Color4fPrepForDst(*fPaint.primitiveColorOverride(),
                                                           keyContext.dstColorInfo())
                                    .premul();
    }

    if (canSkipBlendStep) {
        if (primColorOverride) {
            SolidColorShaderBlock::AddBlock(keyContext, *primColorOverride);
        } else {
            AddPrimitiveColor(keyContext, fPaint.skipPrimitiveColorXform(),
                              fPaint.primitiveColorSpace(), fPaint.primitiveAlphaType());
        }
        return false;
    }

    bool srcIsOpaque = false;
    Blend(keyContext,
          [&]() { AddToKey(keyContext, fPaint.primitiveBlender()); },
          [&]() { srcIsOpaque = this->addPaintColorToKey(keyContext); },
          [&]() {
              if (primColorOverride) {
                  SolidColorShaderBlock::AddBlock(keyContext, *primColorOverride);
              } else {
                  AddPrimitiveColor(keyContext, fPaint.skipPrimitiveColorXform(),
                                    fPaint.primitiveColorSpace(), fPaint.primitiveAlphaType());
              }
          });
    return skia_rs_graphite_shaders_primitive_blend_is_opaque(
            primBlend.has_value(),
            primBlend.has_value() ? static_cast<int32_t>(*primBlend) : 0,
            srcIsOpaque);
}

bool ShadingParams::handlePaintAlpha(const KeyContext& keyContext) const {
    if (!fPaint.shader() && !fPaint.imageShader() && !fPaint.primitiveBlender()) {
        SkPMColor4f paintColor =
                PaintParams::Color4fPrepForDst(fPaint.color(), keyContext.dstColorInfo()).premul();
        SolidColorShaderBlock::AddBlock(keyContext, paintColor);
        return fPaint.color().isOpaque();
    }

    if (!fPaint.color().isOpaque()) {
        Blend(keyContext,
              [&]() { AddFixedBlendMode(keyContext, SkBlendMode::kSrcIn); },
              [&]() { this->handlePrimitiveColor(keyContext); },
              [&]() { AlphaOnlyPaintColorBlock::AddBlock(keyContext); });
        return false;
    } else {
        return this->handlePrimitiveColor(keyContext);
    }
}

bool ShadingParams::handleColorFilter(const KeyContext& keyContext) const {
    if (fPaint.colorFilter()) {
        bool srcIsOpaque = false;
        Compose(keyContext,
                [&]() { srcIsOpaque = this->handlePaintAlpha(keyContext); },
                [&]() { AddToKey(keyContext, fPaint.colorFilter()); });
        return srcIsOpaque && fPaint.colorFilter()->isAlphaUnchanged();
    } else {
        return this->handlePaintAlpha(keyContext);
    }
}

bool ShadingParams::handleDithering(const KeyContext& keyContext) const {
#ifndef SK_IGNORE_GPU_DITHER
    SkColorType ct = keyContext.dstColorInfo().colorType();
    if (should_dither(fPaint, ct)) {
        bool srcIsOpaque = false;
        Compose(keyContext,
                [&]() { srcIsOpaque = this->handleColorFilter(keyContext); },
                [&]() { AddDitherBlock(keyContext, ct); });
        return srcIsOpaque;
    } else
#endif
    {
        return this->handleColorFilter(keyContext);
    }
}

void ShadingParams::handleClipping(const KeyContext& keyContext) const {
    SkASSERT(!fNonMSAAClip.isEmpty() || fClipShader);
    if (!fNonMSAAClip.isEmpty()) {
        if (fClipShader) {
            Blend(keyContext,
                  [&]() { AddFixedBlendMode(keyContext, SkBlendMode::kModulate); },
                  [&]() { AddAnalyticClip(keyContext, fNonMSAAClip); },
                  [&]() { AddToKey(keyContext, fClipShader); });
        } else {
            AddAnalyticClip(keyContext, fNonMSAAClip);
        }
    } else {
        SkASSERT(fClipShader);
        AddToKey(keyContext, fClipShader);
    }
}

std::optional<ShadingParams::Result> ShadingParams::toKey(const KeyContext& keyContext) const {
    SkDEBUGCODE(keyContext.pipelineDataGatherer()->checkReset());
    SkDEBUGCODE(keyContext.paintParamsKeyBuilder()->checkReset());
    SkDEBUGCODE(const Caps* caps = keyContext.caps();)
    SkDEBUGCODE(TextureFormat format = keyContext.drawContext()->target().proxy()->format();)
    SkDEBUGCODE(bool paintDependsOnDst = true;)

    keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kSrcColor);
    bool isOpaque = this->handleDithering(keyContext);

    keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kFinalBlend);
    SkEnumBitMask<DstUsage> dstUsage = fDstUsage;
    if (fPaint.finalBlender()) {
        AddToKey(keyContext, fPaint.finalBlender());
    } else {
        SkBlendMode finalBlendMode = fPaint.finalBlendMode();
        SkASSERT(finalBlendMode != SkBlendMode::kClear);

        int32_t outBlendMode = static_cast<int32_t>(finalBlendMode);
        uint8_t outDstUsage = static_cast<uint8_t>(dstUsage.value());
        bool useFixed = true;
        skia_rs_graphite_shaders_finalize_blend_and_dst_usage(
                static_cast<int32_t>(finalBlendMode),
                static_cast<uint8_t>(dstUsage.value()),
                isOpaque,
                static_cast<uint8_t>(keyContext.flags().value()),
                &outBlendMode,
                &outDstUsage,
                &useFixed);
        finalBlendMode = static_cast<SkBlendMode>(outBlendMode);
        dstUsage = static_cast<DstUsage>(outDstUsage);

        SkDEBUGCODE(paintDependsOnDst = finalBlendMode != SkBlendMode::kSrc;)
        SkDEBUGCODE(isOpaque &= finalBlendMode == SkBlendMode::kSrcOver;)
        if (useFixed) {
            AddFixedBlendMode(keyContext, finalBlendMode);
        } else {
            AddBlendMode(keyContext, finalBlendMode);
        }
    }

    if (fClipShader || !fNonMSAAClip.isEmpty()) {
        keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kClip);
        this->handleClipping(keyContext);
    }

    if (fPaint.meshSpec()) {
        keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kMeshShader);
        MeshShaderBlock::AddBlock(keyContext, fPaint.meshSpec(), fPaint.meshChildren());
    }

    SkASSERT(dstUsage == DstUsage::kNone || (dstUsage & DstUsage::kDependsOnDst));
    SkASSERT(dstUsage != DstUsage::kNone || !(paintDependsOnDst || fClipShader ||
                                              !fNonMSAAClip.isEmpty() ||
                                              fCoverage != Coverage::kNone));
    SkDEBUGCODE(auto dstUsageNoCoverage =
            get_dst_usage(caps, format, fPaint, Coverage::kNone, fClipShader, fNonMSAAClip);)
    SkASSERT(!(dstUsage & DstUsage::kDstOnlyUsedByRenderer) ||
             ((isOpaque || !paintDependsOnDst) && dstUsageNoCoverage == DstUsage::kNone));

    UniquePaintParamsID paintID =
            keyContext.recorder()->priv().shaderCodeDictionary()->findOrCreate(
                    keyContext.paintParamsKeyBuilder());
    if (!paintID.isValid()) {
        return {};
    }
    return Result{paintID, dstUsage};
}

UniquePaintParamsID ShadingParams::optimizeForOpacity(const KeyContext& keyContext,
                                                      UniquePaintParamsID origPaint) const {
    PaintParamsKeyBuilder* builder = keyContext.paintParamsKeyBuilder();
    SkASSERT(*builder == keyContext.recorder()->priv().shaderCodeDictionary()->lookup(origPaint));

    BuiltInCodeSnippetID oldID = builder->replaceLastBlock(BuiltInCodeSnippetID::kFixedBlend_Src);
    SkASSERT(oldID == BuiltInCodeSnippetID::kFixedBlend_Src ||
             oldID == BuiltInCodeSnippetID::kFixedBlend_SrcOver);
    if (oldID == BuiltInCodeSnippetID::kFixedBlend_Src) {
        return origPaint;
    }

    UniquePaintParamsID opaqueID =
            keyContext.recorder()->priv().shaderCodeDictionary()->findOrCreate(builder);
    SkASSERT(opaqueID == this->validateOpacityOptimization(keyContext));
    return opaqueID;
}

#if defined(SK_DEBUG)
UniquePaintParamsID ShadingParams::validateOpacityOptimization(const KeyContext& keyContext) const {
    PaintParams opaquePaint = PaintParams::MakeOpaque(fPaint);
    NonMSAAClip emptyClip{};
    ShadingParams opaqueShading{keyContext.recorder()->priv().caps(),
                                opaquePaint,
                                emptyClip,
                                nullptr,
                                Coverage::kNone,
                                keyContext.targetFormat()};

    SkASSERT(keyContext.drawContext()->storageContext());
    SkDEBUGCODE(const int scSize = keyContext.drawContext()->storageContext()->size());

    const Layout layout = keyContext.pipelineDataGatherer()->uniformManager()->layout();
    PaintParamsKeyBuilder opaqueBuilder{keyContext.dict()};
    PipelineDataGatherer opaqueGatherer{layout};
    KeyContext opaqueContext{keyContext.recorder(),
                             keyContext.drawContext(),
                             &opaqueBuilder,
                             &opaqueGatherer,
                             keyContext.local2Dev(),
                             keyContext.clipDrawBounds(),
                             keyContext.dstColorInfo(),
                             keyContext.flags(),
                             opaqueShading.fPaint.color()};

    auto result = opaqueShading.toKey(opaqueContext);
    SkASSERT(result.has_value());

    auto [actualOpaqueID, actualDstUsage] = *result;
    SkASSERT(actualDstUsage == DstUsage::kNone);
    opaqueGatherer.checkEquivalent(keyContext.pipelineDataGatherer());
    SkASSERT(keyContext.drawContext()->storageContext()->size() == scSize);

    return actualOpaqueID;
}
#endif

}  // namespace skgpu::graphite
