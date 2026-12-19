/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-shaders` (KeyContext, PaintParamsKey, PaintParams, ShadingParams).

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
#include "src/rust_bridge/gen/skia_rs_graphite_shaders.h"

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>

using namespace skia_private;

static_assert(static_cast<uint8_t>(skgpu::graphite::KeyGenFlags::kDisableSamplingOptimization) == 0x1 &&
              static_cast<uint8_t>(skgpu::graphite::KeyGenFlags::kPreferFixedSrcBlend) == 0x8);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstUsage::kNone) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::DstUsage::kDstOnlyUsedByRenderer) == 0b1000);
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kNone) == 0 &&
              static_cast<int32_t>(skgpu::graphite::Coverage::kLCD) == 2);

namespace {

struct KeyFmtCtx {
    const skgpu::graphite::Caps* caps;
    const skgpu::graphite::ShaderCodeDictionary* dict;
};

static bool key_dict_lookup_cb(void* raw, int32_t id, const char** name, int32_t* nChild, bool* storesSampler) {
    const auto* e = static_cast<const KeyFmtCtx*>(raw)->dict->getEntry(id);
    if (!e) { return false; }
    *name = e->fName;
    *nChild = e->fNumChildren;
    *storesSampler = e->storesSamplerDescData();
    return true;
}

static bool key_dict_is_ud_known_cb(void* raw, int32_t id) {
    return static_cast<const KeyFmtCtx*>(raw)->dict->isUserDefinedKnownRuntimeEffect(id);
}

static void key_fmt_sampler_cb(void* raw, uint32_t infoBits, uint64_t fmt, BytesCallback emit, void* emitCtx) {
    const auto* ctx = static_cast<const KeyFmtCtx*>(raw);
    if (!ctx->caps) { return; }
    std::string tmp = ctx->caps->toString(skgpu::graphite::ImmutableSamplerInfo{infoBits, fmt});
    if (!tmp.empty()) { emit(emitCtx, reinterpret_cast<const uint8_t*>(tmp.data()), tmp.size()); }
}

static void append_to_skstring(void* ctx, const uint8_t* ptr, size_t len) {
    static_cast<SkString*>(ctx)->append(reinterpret_cast<const char*>(ptr), len);
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// KeyContext
// ============================================================================

KeyContext::KeyContext(const Caps* caps, PaintParamsKeyBuilder* ppkb, PipelineDataGatherer* pdg,
                       ShaderCodeDictionary* dict, sk_sp<RuntimeEffectDictionary> rtd, const SkColorInfo& dstCI)
        : fCaps(caps), fRecorder(nullptr), fPaintParamsKeyBuilder(ppkb), fPipelineDataGatherer(pdg)
        , fDictionary(dict), fRTEffectDict(std::move(rtd)), fDstColorInfo(dstCI) {}

KeyContext::KeyContext(Recorder* recorder, DrawContext* dc, PaintParamsKeyBuilder* ppkb,
                       PipelineDataGatherer* pdg, const SkM44& local2Dev, const SkRect& clipDrawBounds,
                       const SkColorInfo& dstCI, SkEnumBitMask<KeyGenFlags> initialFlags,
                       const SkColor4f& paintColor)
        : fCaps(recorder->priv().caps()), fRecorder(recorder), fDC(dc)
        , fPaintParamsKeyBuilder(ppkb), fPipelineDataGatherer(pdg)
        , fDictionary(recorder->priv().shaderCodeDictionary())
        , fRTEffectDict(recorder->priv().runtimeEffectDictionary())
        , fLocal2Dev(local2Dev), fClipDrawBounds(clipDrawBounds), fLocalMatrix(nullptr), fDstColorInfo(dstCI)
        , fKeyGenFlags(SkMatrixPriv::TranslationHasHalfIntPrecision(fLocal2Dev)
                       ? initialFlags
                       : (initialFlags | KeyGenFlags::kDisableSamplingOptimization)) {
    fPaintColor = PaintParams::Color4fPrepForDst(paintColor, fDstColorInfo).makeOpaque().premul();
    fPaintColor.fA = paintColor.fA;
}

KeyContext::KeyContext(const KeyContext& o, SkEnumBitMask<KeyGenFlags> xtraFlags)
        : fCaps(o.fCaps), fRecorder(o.fRecorder), fDC(o.fDC), fPaintParamsKeyBuilder(o.fPaintParamsKeyBuilder)
        , fPipelineDataGatherer(o.fPipelineDataGatherer), fDictionary(o.fDictionary), fRTEffectDict(o.fRTEffectDict)
        , fLocal2Dev(o.fLocal2Dev), fClipDrawBounds(o.fClipDrawBounds), fLocalMatrix(o.fLocalMatrix)
        , fDstColorInfo(o.fDstColorInfo), fPaintColor(o.fPaintColor), fKeyGenFlags(o.fKeyGenFlags | xtraFlags) {}

KeyContext::~KeyContext() = default;
KeyContext& KeyContext::operator=(const KeyContext&) = default;
sk_sp<RuntimeEffectDictionary> KeyContext::rtEffectDict() const { return fRTEffectDict; }

KeyContext KeyContext::forRuntimeEffect(const SkRuntimeEffect* effect, int child) const {
    SkEnumBitMask<KeyGenFlags> extra = KeyGenFlags::kDisableAlphaOnlyImageColorization;
    if (SkRuntimeEffectPriv::ChildSampleUsage(effect, child).isExplicit()) {
        extra |= KeyGenFlags::kSpecializeColorSpaceXform | KeyGenFlags::kDisableSamplingOptimization;
    }
    return this->withExtraFlags(extra);
}

KeyContext KeyContext::forMeshSpecChild() const {
    return this->withExtraFlags(KeyGenFlags::kDisableAlphaOnlyImageColorization |
                                KeyGenFlags::kDisableSamplingOptimization);
}

// ============================================================================
// PaintParamsKey
// ============================================================================

#ifdef SK_DEBUG
void PaintParamsKeyBuilder::checkReset() {
    SkASSERT(!fLocked && fData.empty() && fStack.empty() && !fHasError);
}
void PaintParamsKeyBuilder::pushStack(int32_t id) {
    SkASSERT(!fLocked && fDict->isValidID(id) && (id != (int)BuiltInCodeSnippetID::kError || fHasError));
    if (!fStack.empty()) {
        fStack.back().fNumActualChildren++;
        SkASSERT(fStack.back().fNumActualChildren <= fStack.back().fNumExpectedChildren);
    }
    fStack.push_back({id, fDict->getEntry(id)->fNumChildren});
}
void PaintParamsKeyBuilder::validateData(size_t dataSize) {
    SkASSERT(dataSize <= PaintParamsKey::kEmbeddedDataSizeLimit && !fLocked && !fStack.empty());
    SkASSERT(fDict->getEntry(fStack.back().fCodeSnippetID)->storesSamplerDescData() && fStack.back().fDataSize < 0);
    fStack.back().fDataSize = SkTo<int>(dataSize);
}
void PaintParamsKeyBuilder::popStack() {
    SkASSERT(!fLocked && !fStack.empty() && fStack.back().fNumActualChildren == fStack.back().fNumExpectedChildren);
    SkASSERT(fDict->getEntry(fStack.back().fCodeSnippetID)->storesSamplerDescData() == (fStack.back().fDataSize >= 0));
    fStack.pop_back();
}
void PaintParamsKeyBuilder::validateReplacement(int32_t oldID, int32_t newID) {
    SkASSERT(oldID >= 0 && oldID < kBuiltInCodeSnippetIDCount && newID >= 0 && newID < kBuiltInCodeSnippetIDCount);
    const ShaderSnippet *o = fDict->getEntry(oldID), *n = fDict->getEntry(newID);
    SkASSERT(o->fNumChildren == n->fNumChildren && o->fUniforms.size() == n->fUniforms.size() &&
             o->fTexturesAndSamplers.size() == n->fTexturesAndSamplers.size() &&
             !o->storesSamplerDescData() && !n->storesSamplerDescData());
    for (int u = 0; u < o->fUniforms.size(); ++u) {
        SkASSERT(o->fUniforms[u].type() == n->fUniforms[u].type() &&
                 o->fUniforms[u].count() == n->fUniforms[u].count() &&
                 o->fUniforms[u].isPaintColor() == n->fUniforms[u].isPaintColor());
    }
}
#endif

PaintParamsKey PaintParamsKey::clone(SkArenaAlloc* arena) const {
    int32_t* d = arena->makeArrayDefault<int32_t>(fData.size());
    SK_UNSAFE_TODO(memcpy(d, fData.data(), fData.size_bytes()));
    return PaintParamsKey({d, fData.size()});
}

ShaderNode* PaintParamsKey::createNode(const ShaderCodeDictionary* dict, int* currentIndex, SkArenaAlloc* arena) const {
    SkASSERT(*currentIndex < SkTo<int>(fData.size()));
    const int32_t index = (*currentIndex)++;
    const int32_t id = fData[index];
    SkASSERT(id >= 0);
    const ShaderSnippet* entry = dict->getEntry(id);
    if (!entry) { SKIA_LOG_E("Unknown snippet ID in key: %d", id); return nullptr; }

    SkSpan<const uint32_t> dataSpan = {};
    if (entry->storesSamplerDescData()) {
        const int lenIdx = (*currentIndex)++;
        SkASSERT(lenIdx < SkTo<int>(fData.size()));
        const int len = -fData[lenIdx] - 1;
        SkASSERT(len >= 0 && len <= kEmbeddedDataSizeLimit && lenIdx + len < SkTo<int>(fData.size()));
        dataSpan = {reinterpret_cast<const uint32_t*>(fData.subspan(lenIdx + 1, len).data()), static_cast<size_t>(len)};
        *currentIndex += len;
    }

    ShaderNode** children = arena->makeArray<ShaderNode*>(entry->fNumChildren);
    for (int i = 0; i < entry->fNumChildren; ++i) {
        ShaderNode* child = this->createNode(dict, currentIndex, arena);
        if (!child) { return nullptr; }
        SK_UNSAFE_TODO(children[i]) = child;
    }
    return arena->make<ShaderNode>(entry, SkSpan(children, entry->fNumChildren), id, index, dataSpan);
}

bool lift_coord_expressions(SkSpan<ShaderNode*> nodes, int* availableVaryings) {
    bool any = false;
    for (ShaderNode* node : nodes) {
        bool cur = SkToBool(node->requiredFlags() & SnippetRequirementFlags::kLocalCoords);
        if (*availableVaryings > 0 && cur &&
            node->entry()->fLiftableExpressionType == ShaderSnippet::LiftableExpressionType::kLocalCoords) {
            --*availableVaryings;
#if !defined(SK_USE_LEGACY_UNIFORM_LIFTING_GRAPHITE)
            if (!lift_coord_expressions(node->children(), availableVaryings)) { node->setOmitExpressionFlag(); }
            else { node->setLiftExpressionFlag(); }
#else
            node->setLiftExpressionFlag();
#endif
            cur = false;
            node->unsetLocalCoordsFlag();
#if !defined(SK_USE_LEGACY_UNIFORM_LIFTING_GRAPHITE)
        } else if (*availableVaryings > 0 && (node->requiredFlags() & SnippetRequirementFlags::kPassthroughLocalCoords)) {
            cur = node->entry()->needsLocalCoords() || lift_coord_expressions(node->children(), availableVaryings);
            if (!cur) { node->unsetLocalCoordsFlag(); }
#endif
        }
        any |= cur;
    }
    return any;
}

void lift_color_expressions(SkSpan<ShaderNode*> nodes, int* availableVaryings) {
#if !defined(SK_USE_LEGACY_UNIFORM_LIFTING_GRAPHITE)
    for (ShaderNode* node : nodes) {
        if (*availableVaryings > 0 &&
            node->entry()->fLiftableExpressionType == ShaderSnippet::LiftableExpressionType::kPriorStageOutput) {
            --*availableVaryings;
            node->setLiftExpressionFlag();
        }
    }
#endif
}

RootNodesInfo PaintParamsKey::getRootNodes(const Caps* caps, const ShaderCodeDictionary* dict,
                                           const RuntimeEffectDictionary* rteDict, SkArenaAlloc* arena,
                                           int availableVaryings, bool canLiftCoords) const {
    const int keySize = SkTo<int>(fData.size());
    RootNodesInfo info;
    STArray<4, ShaderNode*> roots;
    STArray<2, ShaderNode*> liftable;
    int idx = 0;
    while (idx < keySize) {
        int32_t marker = fData[idx++];
        if (marker >= 0) { return {}; }
        ShaderNode* root = this->createNode(dict, &idx, arena);
        if (!root) { return {}; }
        roots.push_back(root);
        switch (static_cast<RootBlockType>(marker)) {
            case RootBlockType::kSrcColor:   SkASSERT(!info.fSrcColor);   info.fSrcColor = root;   liftable.push_back(root); break;
            case RootBlockType::kFinalBlend: SkASSERT(!info.fFinalBlend); info.fFinalBlend = root; liftable.push_back(root); break;
            case RootBlockType::kClip:       SkASSERT(!info.fClip);       info.fClip = root;       break;
            case RootBlockType::kMeshShader: SkASSERT(!info.fMeshShader); info.fMeshShader = root; break;
            default: SkUNREACHABLE;
        }
    }
    if (info.fMeshShader) {
        info.fMeshSpec = rteDict->findMeshSpec(info.fMeshShader->codeSnippetId());
        if (!info.fMeshSpec) { return {}; }
    }
    if (canLiftCoords) { lift_coord_expressions(liftable, &availableVaryings); }
    if (caps->storageBufferSupport()) { lift_color_expressions(liftable, &availableVaryings); }
    const ShaderNode** span = arena->makeArray<const ShaderNode*>(roots.size());
    SK_UNSAFE_TODO(memcpy(span, roots.data(), roots.size_bytes()));
    info.fRoots = SkSpan(span, roots.size());
    return info;
}

SkString PaintParamsKey::toString(const Caps* caps, const ShaderCodeDictionary* dict) const {
    KeyFmtCtx ctx{caps, dict};
    SkString str;
    skia_rs_graphite_shaders_key_to_string(fData.data(), fData.size(), -1,
            &key_dict_lookup_cb, &key_dict_is_ud_known_cb, &key_fmt_sampler_cb, &ctx, &append_to_skstring, &str);
    return str;
}

#ifdef SK_DEBUG
void PaintParamsKey::dump(const Caps* caps, const ShaderCodeDictionary* dict, UniquePaintParamsID id) const {
    SkDebugf("--------------------------------------\nPaintParamsKey %u (keySize: %d): ",
             id.asUInt(), SkTo<int>(fData.size()));
    for (int32_t w : fData) { SkDebugf("%x ", static_cast<uint32_t>(w)); }
    SkDebugf("\n");
    KeyFmtCtx ctx{caps, dict};
    SkString nodeStr;
    skia_rs_graphite_shaders_key_to_string(fData.data(), fData.size(), 1,
            &key_dict_lookup_cb, &key_dict_is_ud_known_cb, &key_fmt_sampler_cb, &ctx, &append_to_skstring, &nodeStr);
    SkDebugf("%s", nodeStr.c_str());
}
#endif

bool PaintParamsKey::isSerializable(const ShaderCodeDictionary* dict) const {
    KeyFmtCtx ctx{nullptr, dict};
    return skia_rs_graphite_shaders_key_is_serializable(
            fData.data(), fData.size(), &key_dict_lookup_cb, &key_dict_is_ud_known_cb, &ctx);
}

// ============================================================================
// PaintParams & ShadingParams
// ============================================================================

namespace {

bool should_dither(const PaintParams& p, SkColorType dstCT) {
    if (!p.dither()) { return false; }
    bool hasShader = p.shader() != nullptr;
    return skia_rs_graphite_shaders_should_dither(
            true, static_cast<int32_t>(dstCT), p.imageShader() != nullptr,
            hasShader, hasShader && as_SB(p.shader())->isConstant());
}

std::pair<const SkBlender*, SkBlendMode> get_final_blend(const SkBlender* blender) {
    if (!blender) { return {nullptr, SkBlendMode::kSrcOver}; }
    if (auto bm = as_BB(blender)->asBlendMode()) { return {nullptr, *bm}; }
    return {blender, SkBlendMode::kSrc};
}

SkEnumBitMask<DstUsage> get_dst_usage(const Caps* caps, TextureFormat targetFormat, const PaintParams& paint,
                                      Coverage coverage, const SkShader* clipShader, const NonMSAAClip& clip) {
    const bool hasFB = paint.finalBlender() != nullptr;
    if (hasFB) {
        return DstUsage::kDependsOnDst | DstUsage::kDstReadRequired;
    }
    const bool hasClip = clipShader || !clip.isEmpty();
    const SkBlendMode bm = paint.finalBlendMode();
    const Coverage eff = (coverage == Coverage::kNone && hasClip) ? Coverage::kSingleChannel : coverage;
    const bool hw = CanUseHardwareBlending(caps, targetFormat, bm, eff);
    return static_cast<DstUsage>(skia_rs_graphite_shaders_get_dst_usage(
            false, static_cast<int32_t>(bm), static_cast<int32_t>(coverage), hasClip, hw));
}

}  // anonymous namespace

PaintParams::PaintParams(const SkPaint& paint, const SimpleImage* imageOverride,
                         const SkBlender* primitiveBlender, bool skipColorXform, bool ignoreShader)
        : fColor(paint.getColor4f()), fFinalBlend(get_final_blend(paint.getBlender()))
        , fShader(ignoreShader ? nullptr : paint.getShader()), fImageShader(imageOverride)
        , fColorFilter(paint.getColorFilter()), fPrimitiveBlender(primitiveBlender)
        , fSkipColorXform(skipColorXform), fDither(paint.isDither()) {
    if (fFinalBlend.second == SkBlendMode::kClear) {
        fFinalBlend.second = SkBlendMode::kSrc;
        fColor = SkColors::kTransparent;
        fShader = nullptr; fImageShader = nullptr; fColorFilter = nullptr; fPrimitiveBlender = nullptr;
        fDither = false;
    } else if (!fPrimitiveBlender) {
        SkColor4f c;
        if (fShader && as_SB(fShader)->isConstant(&c)) {
            float a = fColor.fA; fColor = c; fColor.fA *= a; fShader = nullptr;
        }
        if (!fShader && !fImageShader && fColorFilter) {
            fColor = fColorFilter->filterColor4f(fColor, sk_srgb_singleton(), sk_srgb_singleton());
            fColorFilter = nullptr;
        }
    }
}

PaintParams::PaintParams(const SkPaint& p, const SkBlender* pb, bool skip, bool ignore)
        : PaintParams(p, nullptr, pb, skip, ignore) {}

PaintParams::PaintParams(const SkPaint& p, const SimpleImage& img, float xtraAlpha)
        : PaintParams(p, &img, nullptr, false, !SkColorTypeIsAlphaOnly(img.fImage->colorType())) {
    fColor.fA *= xtraAlpha;
}

PaintParams::PaintParams(const SkPaint& p, const SkColor4f& colorOverride)
        : PaintParams(p, nullptr, nullptr, false, true) {
    fColor = colorOverride.withAlpha(fColor.fA * colorOverride.fA);
}

PaintParams::PaintParams(const SkColor4f& color, SkBlendMode bm)
        : fColor(bm == SkBlendMode::kClear ? SkColors::kTransparent : color)
        , fFinalBlend({nullptr, bm == SkBlendMode::kClear ? SkBlendMode::kSrc : bm})
        , fShader(nullptr), fImageShader(nullptr), fColorFilter(nullptr), fPrimitiveBlender(nullptr)
        , fSkipColorXform(false), fDither(false) {}

PaintParams PaintParams::makeWithPrimitiveColor(const SkBlender* pb, const SkColor4f& override) const {
    PaintParams c = *this; c.fPrimitiveBlender = pb; c.fPrimitiveColorOverride = override; return c;
}

SkColor4f PaintParams::Color4fPrepForDst(SkColor4f srcColor, const SkColorInfo& dstCI) {
    SkColorSpaceXformSteps(sk_srgb_singleton(), kUnpremul_SkAlphaType,
                           dstCI.colorSpace(), kUnpremul_SkAlphaType).apply(srcColor.vec());
    return srcColor;
}

PaintParams PaintParams::makeWithMesh(const SkMesh& mesh) const {
    PaintParams c = *this;
    c.fMeshSpec = mesh.spec();
    c.fMeshChildren = mesh.children();
    c.fPrimitiveColorSpace = SkMeshSpecificationPriv::ColorSpace(*mesh.spec());
    c.fPrimitiveAlphaType = SkMeshSpecificationPriv::AlphaType(*mesh.spec());
    return c;
}

#if defined(SK_DEBUG)
PaintParams PaintParams::MakeOpaque(const PaintParams& paint) {
    PaintParams o = paint;
    o.fFinalBlend = {nullptr, SkBlendMode::kSrc};
    o.fColor = o.fColor.makeOpaque();
    return o;
}
#endif

ShadingParams::ShadingParams(const Caps* caps, const PaintParams& paint, const NonMSAAClip& clip,
                             const SkShader* clipShader, Coverage coverage, TextureFormat targetFormat)
        : fPaint(paint), fNonMSAAClip(clip), fClipShader(clipShader)
        , fDstUsage(get_dst_usage(caps, targetFormat, paint, coverage, fClipShader, fNonMSAAClip))
#if defined(SK_DEBUG)
        , fCoverage(coverage)
#endif
{}

bool ShadingParams::addPaintColorToKey(const KeyContext& kc) const {
    if (const auto& img = fPaint.imageShader()) {
        if (fPaint.shader()) {
            SkASSERT(SkColorTypeIsAlphaOnly(img->fImage->colorType()));
            Blend(kc, [&]() { AddFixedBlendMode(kc, SkBlendMode::kDstIn); },
                  [&]() { AddToKey(kc.withExtraFlags(KeyGenFlags::kDisableAlphaOnlyImageColorization), *img); },
                  [&]() { AddToKey(kc, fPaint.shader()); });
            return false;
        }
        AddToKey(kc, *img);
        return img->fImage->isOpaque();
    }
    if (fPaint.shader()) { AddToKey(kc, fPaint.shader()); return fPaint.shader()->isOpaque(); }
    RGBPaintColorBlock::AddBlock(kc);
    return true;
}

bool ShadingParams::handlePrimitiveColor(const KeyContext& kc) const {
    if (!fPaint.primitiveBlender()) { return this->addPaintColorToKey(kc); }
    auto primBlend = as_BB(fPaint.primitiveBlender())->asBlendMode();
    auto addPrimColor = [&]() {
        if (fPaint.primitiveColorOverride()) {
            SolidColorShaderBlock::AddBlock(kc, PaintParams::Color4fPrepForDst(*fPaint.primitiveColorOverride(), kc.dstColorInfo()).premul());
        } else {
            AddPrimitiveColor(kc, fPaint.skipPrimitiveColorXform(), fPaint.primitiveColorSpace(), fPaint.primitiveAlphaType());
        }
    };
    if (fPaint.skipPrimitiveColorXform() && primBlend == SkBlendMode::kDst) { addPrimColor(); return false; }

    bool srcOpaque = false;
    Blend(kc, [&]() { AddToKey(kc, fPaint.primitiveBlender()); },
          [&]() { srcOpaque = this->addPaintColorToKey(kc); }, addPrimColor);
    if (!srcOpaque || !primBlend.has_value()) { return false; }
    return *primBlend == SkBlendMode::kSrc || *primBlend == SkBlendMode::kSrcOver;
}

bool ShadingParams::handlePaintAlpha(const KeyContext& kc) const {
    if (!fPaint.shader() && !fPaint.imageShader() && !fPaint.primitiveBlender()) {
        SolidColorShaderBlock::AddBlock(kc, PaintParams::Color4fPrepForDst(fPaint.color(), kc.dstColorInfo()).premul());
        return fPaint.color().isOpaque();
    }
    if (!fPaint.color().isOpaque()) {
        Blend(kc, [&]() { AddFixedBlendMode(kc, SkBlendMode::kSrcIn); },
              [&]() { this->handlePrimitiveColor(kc); },
              [&]() { AlphaOnlyPaintColorBlock::AddBlock(kc); });
        return false;
    }
    return this->handlePrimitiveColor(kc);
}

bool ShadingParams::handleColorFilter(const KeyContext& kc) const {
    if (!fPaint.colorFilter()) { return this->handlePaintAlpha(kc); }
    bool srcOpaque = false;
    Compose(kc, [&]() { srcOpaque = this->handlePaintAlpha(kc); }, [&]() { AddToKey(kc, fPaint.colorFilter()); });
    return srcOpaque && fPaint.colorFilter()->isAlphaUnchanged();
}

bool ShadingParams::handleDithering(const KeyContext& kc) const {
#ifndef SK_IGNORE_GPU_DITHER
    if (SkColorType ct = kc.dstColorInfo().colorType(); should_dither(fPaint, ct)) {
        bool srcOpaque = false;
        Compose(kc, [&]() { srcOpaque = this->handleColorFilter(kc); }, [&]() { AddDitherBlock(kc, ct); });
        return srcOpaque;
    }
#endif
    return this->handleColorFilter(kc);
}

void ShadingParams::handleClipping(const KeyContext& kc) const {
    SkASSERT(!fNonMSAAClip.isEmpty() || fClipShader);
    if (!fNonMSAAClip.isEmpty() && fClipShader) {
        Blend(kc, [&]() { AddFixedBlendMode(kc, SkBlendMode::kModulate); },
              [&]() { AddAnalyticClip(kc, fNonMSAAClip); }, [&]() { AddToKey(kc, fClipShader); });
    } else if (!fNonMSAAClip.isEmpty()) {
        AddAnalyticClip(kc, fNonMSAAClip);
    } else {
        AddToKey(kc, fClipShader);
    }
}

std::optional<ShadingParams::Result> ShadingParams::toKey(const KeyContext& kc) const {
    SkDEBUGCODE(kc.pipelineDataGatherer()->checkReset(); kc.paintParamsKeyBuilder()->checkReset();)
    SkDEBUGCODE(const Caps* caps = kc.caps(); TextureFormat format = kc.drawContext()->target().proxy()->format();)
    SkDEBUGCODE(bool paintDependsOnDst = true;)

    kc.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kSrcColor);
    bool isOpaque = this->handleDithering(kc);

    kc.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kFinalBlend);
    SkEnumBitMask<DstUsage> dstUsage = fDstUsage;
    if (fPaint.finalBlender()) {
        AddToKey(kc, fPaint.finalBlender());
    } else {
        SkBlendMode bm = fPaint.finalBlendMode();
        SkASSERT(bm != SkBlendMode::kClear);
        FfiFinalizedBlend fb = skia_rs_graphite_shaders_finalize_blend_and_dst_usage(
                static_cast<int32_t>(bm), static_cast<uint8_t>(dstUsage.value()),
                isOpaque, static_cast<uint8_t>(kc.flags().value()));
        bm = static_cast<SkBlendMode>(fb.blend_mode);
        dstUsage = static_cast<DstUsage>(fb.dst_usage);
        SkDEBUGCODE(paintDependsOnDst = bm != SkBlendMode::kSrc; isOpaque &= bm == SkBlendMode::kSrcOver;)
        if (fb.use_fixed) { AddFixedBlendMode(kc, bm); } else { AddBlendMode(kc, bm); }
    }

    if (fClipShader || !fNonMSAAClip.isEmpty()) {
        kc.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kClip);
        this->handleClipping(kc);
    }
    if (fPaint.meshSpec()) {
        kc.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kMeshShader);
        MeshShaderBlock::AddBlock(kc, fPaint.meshSpec(), fPaint.meshChildren());
    }

    SkASSERT(dstUsage == DstUsage::kNone || (dstUsage & DstUsage::kDependsOnDst));
    SkASSERT(dstUsage != DstUsage::kNone || !(paintDependsOnDst || fClipShader || !fNonMSAAClip.isEmpty() || fCoverage != Coverage::kNone));
    SkDEBUGCODE(auto noCov = get_dst_usage(caps, format, fPaint, Coverage::kNone, fClipShader, fNonMSAAClip);)
    SkASSERT(!(dstUsage & DstUsage::kDstOnlyUsedByRenderer) || ((isOpaque || !paintDependsOnDst) && noCov == DstUsage::kNone));

    UniquePaintParamsID id = kc.recorder()->priv().shaderCodeDictionary()->findOrCreate(kc.paintParamsKeyBuilder());
    return id.isValid() ? std::optional<Result>(Result{id, dstUsage}) : std::nullopt;
}

UniquePaintParamsID ShadingParams::optimizeForOpacity(const KeyContext& kc, UniquePaintParamsID origPaint) const {
    PaintParamsKeyBuilder* b = kc.paintParamsKeyBuilder();
    SkASSERT(*b == kc.recorder()->priv().shaderCodeDictionary()->lookup(origPaint));
    BuiltInCodeSnippetID oldID = b->replaceLastBlock(BuiltInCodeSnippetID::kFixedBlend_Src);
    SkASSERT(oldID == BuiltInCodeSnippetID::kFixedBlend_Src || oldID == BuiltInCodeSnippetID::kFixedBlend_SrcOver);
    if (oldID == BuiltInCodeSnippetID::kFixedBlend_Src) { return origPaint; }
    UniquePaintParamsID opaqueID = kc.recorder()->priv().shaderCodeDictionary()->findOrCreate(b);
    SkASSERT(opaqueID == this->validateOpacityOptimization(kc));
    return opaqueID;
}

#if defined(SK_DEBUG)
UniquePaintParamsID ShadingParams::validateOpacityOptimization(const KeyContext& kc) const {
    ShadingParams opaqueShading{kc.recorder()->priv().caps(), PaintParams::MakeOpaque(fPaint), {}, nullptr,
                                Coverage::kNone, kc.targetFormat()};
    SkASSERT(kc.drawContext()->storageContext());
    const int scSize = kc.drawContext()->storageContext()->size();
    PaintParamsKeyBuilder b{kc.dict()};
    PipelineDataGatherer g{kc.pipelineDataGatherer()->uniformManager()->layout()};
    KeyContext ctx{kc.recorder(), kc.drawContext(), &b, &g, kc.local2Dev(), kc.clipDrawBounds(),
                   kc.dstColorInfo(), kc.flags(), opaqueShading.fPaint.color()};
    auto res = opaqueShading.toKey(ctx);
    SkASSERT(res.has_value() && res->fDstUsage == DstUsage::kNone && kc.drawContext()->storageContext()->size() == scSize);
    g.checkEquivalent(kc.pipelineDataGatherer());
    return res->fPaintID;
}
#endif

}  // namespace skgpu::graphite
