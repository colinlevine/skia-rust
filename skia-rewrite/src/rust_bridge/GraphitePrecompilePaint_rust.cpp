/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (`skia-rs-graphite-precompile`):
//   PaintOption, PaintOptions.

#include "include/core/SkBlender.h"
#include "include/gpu/graphite/precompile/PaintOptions.h"
#include "include/gpu/graphite/precompile/PrecompileBlender.h"
#include "include/gpu/graphite/precompile/PrecompileColorFilter.h"
#include "include/gpu/graphite/precompile/PrecompileImageFilter.h"
#include "include/gpu/graphite/precompile/PrecompileMaskFilter.h"
#include "include/gpu/graphite/precompile/PrecompileShader.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/KeyContext.h"
#include "src/gpu/graphite/KeyHelpers.h"
#include "src/gpu/graphite/PaintParams.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/PrecompileInternal.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/ShaderCodeDictionary.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/precompile/PaintOption.h"
#include "src/gpu/graphite/precompile/PaintOptionsPriv.h"
#include "src/gpu/graphite/precompile/PrecompileBaseComplete.h"
#include "src/gpu/graphite/precompile/PrecompileBasePriv.h"
#include "src/gpu/graphite/precompile/PrecompileBlenderPriv.h"
#include "src/gpu/graphite/precompile/PrecompileColorFiltersPriv.h"
#include "src/gpu/graphite/precompile/PrecompileShaderPriv.h"
#include "src/gpu/graphite/precompile/PrecompileShadersPriv.h"
#include "src/rust_bridge/gen/skia_rs_graphite_precompile.h"

#include <cstddef>
#include <cstdint>
#include <vector>

static_assert(static_cast<uint8_t>(skgpu::graphite::KeyGenFlags::kPreferFixedSrcBlend) == 0x8);
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kNone) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kSingleChannel) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::Coverage::kLCD) == 2);
static_assert(static_cast<int32_t>(SkBlendMode::kClear) == 0);
static_assert(static_cast<int32_t>(SkBlendMode::kSrc) == 1);
static_assert(static_cast<int32_t>(SkBlendMode::kDst) == 2);
static_assert(static_cast<int32_t>(SkBlendMode::kSrcOver) == 3);
static_assert(static_cast<int32_t>(SkBlendMode::kLuminosity) == 28);

namespace {

template <typename T, typename Fn>
skia_private::STArray<16, int32_t> collect_counts(SkSpan<const sk_sp<T>> opts, Fn&& fn) {
    skia_private::STArray<16, int32_t> counts;
    counts.reserve_exact(opts.size());
    for (const sk_sp<T>& o : opts) {
        counts.push_back(fn(o));
    }
    return counts;
}

template <typename T>
std::pair<sk_sp<T>, int> select_option_rust(SkSpan<const sk_sp<T>> options, int desired) {
    auto counts = collect_counts<T>(options, [](const sk_sp<T>& o) {
        return o ? o->priv().numCombinations() : 1;
    });
    FfiOptionSel sel = skia_rs_graphite_precompile_select_option_index(
            counts.data(), counts.size(), desired);
    return sel.found ? std::pair{options[sel.index], sel.child_combo}
                     : std::pair<sk_sp<T>, int>{nullptr, 0};
}

} // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// PaintOption
// ============================================================================

PaintOption::PaintOption(bool opaquePaintColor,
                         const std::pair<sk_sp<PrecompileBlender>, int>& finalBlender,
                         const std::pair<sk_sp<PrecompileShader>, int>& shader,
                         const std::pair<sk_sp<PrecompileColorFilter>, int>& colorFilter,
                         bool hasPrimitiveBlender, SkBlendMode primitiveBlendMode,
                         bool skipColorXform,
                         const std::pair<sk_sp<PrecompileShader>, int>& clipShader,
                         Coverage coverage, TextureFormat targetFormat,
                         bool dither, bool analyticClip)
        : fOpaquePaintColor(opaquePaintColor)
        , fFinalBlender(finalBlender)
        , fShader(shader)
        , fColorFilter(colorFilter)
        , fPrimitiveBlendMode(primitiveBlendMode)
        , fHasPrimitiveBlender(hasPrimitiveBlender)
        , fSkipColorXform(skipColorXform)
        , fClipShader(clipShader)
        , fRendererCoverage(coverage)
        , fTargetFormat(targetFormat)
        , fDither(dither)
        , fAnalyticClip(analyticClip) {
    const bool finalIsClear =
            this->finalBlender() && this->finalBlender()->priv().asBlendMode() == SkBlendMode::kClear;
    const bool hasShader = fShader.first != nullptr;
    const bool shaderConst = (!finalIsClear && !fHasPrimitiveBlender && hasShader)
                                     ? fShader.first->priv().isConstant(fShader.second)
                                     : false;
    NormalizedPaintOptionFfi norm = skia_rs_graphite_precompile_normalize_paint_option(
            fOpaquePaintColor, finalIsClear, hasShader, shaderConst,
            fColorFilter.first != nullptr, fHasPrimitiveBlender, fDither);
    if (norm.replace_final_blender_with_src) {
        fFinalBlender = {PrecompileBlenders::Mode(SkBlendMode::kSrc), 0};
    }
    fOpaquePaintColor = norm.opaque_paint_color;
    if (!norm.keep_shader) { fShader = {nullptr, 0}; }
    if (!norm.keep_color_filter) { fColorFilter = {nullptr, 0}; }
    fHasPrimitiveBlender = norm.has_primitive_blender;
    fDither = norm.dither;
}

void PaintOption::toKey(const KeyContext& keyContext) const {
    SkDEBUGCODE(keyContext.paintParamsKeyBuilder()->checkReset();)
    keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kSrcColor);
    [[maybe_unused]] bool isOpaque = this->handleDithering(keyContext);

    keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kFinalBlend);
    std::optional<SkBlendMode> finalBlendMode =
            this->finalBlender() ? this->finalBlender()->priv().asBlendMode() : SkBlendMode::kSrcOver;
    if (!finalBlendMode) {
        SkASSERT(this->finalBlender());
        fFinalBlender.first->priv().addToKey(keyContext, fFinalBlender.second);
    } else {
        SkASSERT(finalBlendMode != SkBlendMode::kClear);
        const Coverage effCov = static_cast<Coverage>(skia_rs_graphite_precompile_effective_coverage(
                static_cast<int32_t>(fRendererCoverage), fClipShader.first != nullptr, fAnalyticClip));
        const bool canHw = CanUseHardwareBlending(
                keyContext.caps(), fTargetFormat, *finalBlendMode, effCov);
        FinalBlendDecisionFfi dec = skia_rs_graphite_precompile_resolve_final_blend(
                static_cast<int32_t>(*finalBlendMode), isOpaque,
                static_cast<int32_t>(fRendererCoverage), fClipShader.first != nullptr,
                fAnalyticClip, static_cast<uint8_t>(keyContext.flags().value()), canHw);
        const SkBlendMode resolved = static_cast<SkBlendMode>(dec.final_blend_mode);
        if (dec.use_fixed_blend_mode) { AddFixedBlendMode(keyContext, resolved); }
        else                          { AddBlendMode(keyContext, resolved); }
    }

    if (skia_rs_graphite_precompile_decide_clip_mode(fAnalyticClip, fClipShader.first != nullptr) != 0) {
        keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kClip);
        this->handleClipping(keyContext);
    }
}

bool PaintOption::addPaintColorToKey(const KeyContext& keyContext) const {
    if (fShader.first) {
        fShader.first->priv().addToKey(keyContext, fShader.second);
        return fShader.first->priv().isOpaque(fShader.second);
    }
    RGBPaintColorBlock::AddBlock(keyContext);
    return true;
}

bool PaintOption::handlePrimitiveColor(const KeyContext& keyContext) const {
    const int32_t mode = skia_rs_graphite_precompile_decide_prim_color(
            fHasPrimitiveBlender, fSkipColorXform, static_cast<int32_t>(fPrimitiveBlendMode));
    if (mode == 0) { return this->addPaintColorToKey(keyContext); }
    if (mode == 1) { AddPrimitiveColor(keyContext, fSkipColorXform); return false; }

    bool srcIsOpaque = false;
    Blend(keyContext,
          [&]() { AddToKey(keyContext, GetBlendModeSingleton(fPrimitiveBlendMode)); },
          [&]() { srcIsOpaque = this->addPaintColorToKey(keyContext); },
          [&]() { AddPrimitiveColor(keyContext, fSkipColorXform); });
    return skia_rs_graphite_precompile_prim_blend_is_opaque(
            srcIsOpaque, static_cast<int32_t>(fPrimitiveBlendMode));
}

bool PaintOption::handlePaintAlpha(const KeyContext& keyContext) const {
    const int32_t mode = skia_rs_graphite_precompile_decide_paint_alpha(
            fShader.first != nullptr, fHasPrimitiveBlender, fOpaquePaintColor);
    if (mode == 0) {
        SolidColorShaderBlock::AddBlock(keyContext, SK_PMColor4fWHITE);
        return fOpaquePaintColor;
    }
    if (mode == 1) {
        Blend(keyContext,
              [&]() { AddFixedBlendMode(keyContext, SkBlendMode::kSrcIn); },
              [&]() { this->handlePrimitiveColor(keyContext); },
              [&]() { AlphaOnlyPaintColorBlock::AddBlock(keyContext); });
        return false;
    }
    return this->handlePrimitiveColor(keyContext);
}

bool PaintOption::handleColorFilter(const KeyContext& keyContext) const {
    if (!fColorFilter.first) {
        return this->handlePaintAlpha(keyContext);
    }
    bool srcIsOpaque = false;
    Compose(keyContext,
            [&]() { srcIsOpaque = this->handlePaintAlpha(keyContext); },
            [&]() { fColorFilter.first->priv().addToKey(keyContext, fColorFilter.second); });
    return srcIsOpaque && fColorFilter.first->priv().isAlphaUnchanged(fColorFilter.second);
}

bool PaintOption::shouldDither(SkColorType dstCT) const {
    const bool hasShader = fShader.first != nullptr;
    const bool shaderConst =
            (fDither && hasShader) ? fShader.first->priv().isConstant(fShader.second) : false;
    return skia_rs_graphite_precompile_should_dither(
            fDither, static_cast<int32_t>(dstCT), hasShader, shaderConst);
}

bool PaintOption::handleDithering(const KeyContext& keyContext) const {
#ifndef SK_IGNORE_GPU_DITHER
    SkColorType ct = keyContext.dstColorInfo().colorType();
    if (this->shouldDither(ct)) {
        bool srcIsOpaque = false;
        Compose(keyContext,
                [&]() { srcIsOpaque = this->handleColorFilter(keyContext); },
                [&]() { AddDitherBlock(keyContext, ct); });
        return srcIsOpaque;
    }
#endif
    return this->handleColorFilter(keyContext);
}

void PaintOption::handleClipping(const KeyContext& keyContext) const {
    const int32_t mode = skia_rs_graphite_precompile_decide_clip_mode(
            fAnalyticClip, fClipShader.first != nullptr);
    SkASSERT(mode != 0);
    if (mode == 1 || mode == 3) {
        NonMSAAClip clip{.fAnalyticClip = {.fBounds = {0, 0, 1, 1}}, .fAtlasClip = {}};
        if (mode == 3) {
            Blend(keyContext,
                  [&]() { AddFixedBlendMode(keyContext, SkBlendMode::kModulate); },
                  [&]() { AddAnalyticClip(keyContext, clip); },
                  [&]() { fClipShader.first->priv().addToKey(keyContext, fClipShader.second); });
        } else {
            AddAnalyticClip(keyContext, clip);
        }
    } else {
        SkASSERT(fClipShader.first);
        fClipShader.first->priv().addToKey(keyContext, fClipShader.second);
    }
}

// ============================================================================
// PaintOptions
// ============================================================================

PaintOptions::PaintOptions() = default;
PaintOptions::PaintOptions(const PaintOptions&) = default;
PaintOptions::~PaintOptions() = default;
PaintOptions& PaintOptions::operator=(const PaintOptions&) = default;

void PaintOptions::setShaders(SkSpan<const sk_sp<PrecompileShader>> s) {
    fShaderOptions.clear(); fShaderOptions.push_back_n(s.size(), s.data());
}
void PaintOptions::setImageFilters(SkSpan<const sk_sp<PrecompileImageFilter>> f) {
    fImageFilterOptions.clear(); fImageFilterOptions.push_back_n(f.size(), f.data());
}
void PaintOptions::setMaskFilters(SkSpan<const sk_sp<PrecompileMaskFilter>> f) {
    fMaskFilterOptions.clear(); fMaskFilterOptions.push_back_n(f.size(), f.data());
}
void PaintOptions::setColorFilters(SkSpan<const sk_sp<PrecompileColorFilter>> f) {
    fColorFilterOptions.clear(); fColorFilterOptions.push_back_n(f.size(), f.data());
}
void PaintOptions::addColorFilter(sk_sp<PrecompileColorFilter> cf) {
    fColorFilterOptions.push_back(std::move(cf));
}
void PaintOptions::setBlendModes(SkSpan<const SkBlendMode> m) {
    fBlendModeOptions.clear(); fBlendModeOptions.push_back_n(m.size(), m.data());
}
void PaintOptions::setBlenders(SkSpan<const sk_sp<PrecompileBlender>> blenders) {
    for (const sk_sp<PrecompileBlender>& b : blenders) {
        if (auto bm = b->priv().asBlendMode()) { fBlendModeOptions.push_back(*bm); }
        else                                   { fBlenderOptions.push_back(b); }
    }
}
void PaintOptions::setClipShaders(SkSpan<const sk_sp<PrecompileShader>> clipShaders) {
    fClipShaderOptions.reserve(2 * clipShaders.size());
    for (const sk_sp<PrecompileShader>& cs : clipShaders) {
        sk_sp<PrecompileShader> withCTM = cs ? PrecompileShadersPriv::CTM({{cs}}) : nullptr;
        sk_sp<PrecompileShader> inverted =
                withCTM ? withCTM->makeWithColorFilter(PrecompileColorFilters::Blend()) : nullptr;
        fClipShaderOptions.emplace_back(std::move(withCTM));
        fClipShaderOptions.emplace_back(std::move(inverted));
    }
}

int PaintOptions::numShaderCombinations() const {
    auto c = collect_counts<PrecompileShader>(fShaderOptions, [](const auto& s) {
        return s->numCombinations();
    });
    return skia_rs_graphite_precompile_num_shader_combos(c.data(), c.size());
}
int PaintOptions::numColorFilterCombinations() const {
    auto c = collect_counts<PrecompileColorFilter>(fColorFilterOptions, [](const auto& cf) {
        return cf ? cf->numCombinations() : 1;
    });
    return skia_rs_graphite_precompile_num_cf_combos(c.data(), c.size());
}
int PaintOptions::numBlendCombinations() const {
    auto c = collect_counts<PrecompileBlender>(fBlenderOptions, [](const auto& b) {
        SkASSERT(!b->priv().asBlendMode().has_value());
        return b->priv().numChildCombinations();
    });
    return skia_rs_graphite_precompile_num_blend_combos(fBlendModeOptions.size(), c.data(), c.size());
}
int PaintOptions::numClipShaderCombinations() const {
    auto c = collect_counts<PrecompileShader>(fClipShaderOptions, [](const auto& cs) {
        return cs ? cs->priv().numChildCombinations() : 1;
    });
    return skia_rs_graphite_precompile_num_clip_combos(c.data(), c.size());
}
int PaintOptions::numCombinations() const {
    return skia_rs_graphite_precompile_num_total_combos(
            this->numShaderCombinations(), this->numColorFilterCombinations(),
            this->numBlendCombinations(), this->numClipShaderCombinations());
}

void PaintOptions::createKey(const KeyContext& keyContext, TextureFormat targetFormat,
                             int desiredCombination, bool addPrimitiveBlender,
                             bool addAnalyticClip, Coverage coverage) const {
    SkASSERT(desiredCombination < this->numCombinations());
    FfiQuadI32 d = skia_rs_graphite_precompile_decompose_paint_combo(
            desiredCombination, this->numClipShaderCombinations(),
            this->numBlendCombinations(), this->numColorFilterCombinations());
    SkASSERT(d.a < this->numShaderCombinations());

    auto bCombos = collect_counts<PrecompileBlender>(fBlenderOptions, [](const auto& b) {
        return b ? b->priv().numCombinations() : 1;
    });
    FfiIndexedSel bSel = skia_rs_graphite_precompile_select_final_blender(
            fBlendModeOptions.size(), bCombos.data(), bCombos.size(), d.c);
    std::pair<sk_sp<PrecompileBlender>, int> finalBlender =
            (bSel.kind == 0) ? std::pair{PrecompileBlenders::Mode(fBlendModeOptions[bSel.index]), 0}
            : (bSel.kind == 1 && fBlenderOptions[bSel.index])
                             ? std::pair{fBlenderOptions[bSel.index], bSel.child_combo}
                             : std::pair{PrecompileBlenders::Mode(SkBlendMode::kSrcOver), 0};

    PaintOption(fPaintColorIsOpaque, finalBlender,
                select_option_rust<PrecompileShader>(SkSpan(fShaderOptions), d.a),
                select_option_rust<PrecompileColorFilter>(SkSpan(fColorFilterOptions), d.b),
                addPrimitiveBlender, fPrimitiveBlendMode, fSkipColorXform,
                select_option_rust<PrecompileShader>(SkSpan(fClipShaderOptions), d.d),
                coverage, targetFormat, fDither, addAnalyticClip)
            .toKey(keyContext);
}

void PaintOptions::buildCombinations(const KeyContext& keyContext, DrawTypeFlags drawTypes,
                                     bool withPrimitiveBlender, Coverage coverage,
                                     const RenderPassDesc& renderPassDesc,
                                     const ProcessCombination& processCombination) const {
    if (!fImageFilterOptions.empty() || !fMaskFilterOptions.empty()) {
        PaintOptions tmp = *this;
        tmp.setImageFilters({});
        tmp.setMaskFilters({});
        tmp.addBlendMode(SkBlendMode::kSrcOver);
        if (!fImageFilterOptions.empty()) {
            std::vector<sk_sp<PrecompileColorFilter>> newCFs(
                    tmp.fColorFilterOptions.begin(), tmp.fColorFilterOptions.end());
            if (newCFs.empty()) { newCFs.push_back(nullptr); }
            for (const sk_sp<PrecompileImageFilter>& o : fImageFilterOptions) {
                if (sk_sp<PrecompileColorFilter> ifCF = o ? o->asAColorFilter() : nullptr) {
                    if (!tmp.fColorFilterOptions.empty()) {
                        for (const sk_sp<PrecompileColorFilter>& cf : tmp.fColorFilterOptions) {
                            newCFs.push_back(ifCF->makeComposed(cf));
                        }
                    } else {
                        newCFs.push_back(std::move(ifCF));
                    }
                }
            }
            tmp.setColorFilters(newCFs);
        }
        tmp.buildCombinations(keyContext, drawTypes, withPrimitiveBlender, coverage,
                              renderPassDesc, processCombination);

        PaintOptions imgOpts;
        sk_sp<PrecompileShader> imgShader =
                PrecompileShaders::Image(PrecompileShaders::ImageShaderFlags::kNoAlphaNoCubic);
        imgOpts.setShaders({{imgShader}});
        imgOpts.setBlendModes(this->getBlendModes());
        imgOpts.setBlenders(this->getBlenders());
        imgOpts.setColorFilters(this->getColorFilters());
        imgOpts.priv().addColorFilter(nullptr);
        imgOpts.priv().buildCombinations(keyContext, DrawTypeFlags::kSimpleShape, false,
                                         Coverage::kSingleChannel, renderPassDesc, processCombination);

        for (const sk_sp<PrecompileImageFilter>& o : fImageFilterOptions) {
            o->createPipelines(keyContext, renderPassDesc, processCombination);
        }
        for (const sk_sp<PrecompileMaskFilter>& o : fMaskFilterOptions) {
            o->createPipelines(keyContext, *this, renderPassDesc, processCombination);
        }
        return;
    }

    int numCombinations = this->numCombinations();
    KeyContext finalContext = skia_rs_graphite_precompile_prefer_fixed_src_blend(
                                      static_cast<uint16_t>(drawTypes), static_cast<int32_t>(coverage))
                                      ? keyContext.withExtraFlags(KeyGenFlags::kPreferFixedSrcBlend)
                                      : keyContext;
    const bool addAnalyticClip =
            skia_rs_graphite_precompile_has_analytic_clip(static_cast<uint16_t>(drawTypes));

    for (int i = 0; i < numCombinations; ++i) {
        keyContext.pipelineDataGatherer()->resetForDraw();
        keyContext.paintParamsKeyBuilder()->resetForDraw();
        this->createKey(finalContext, renderPassDesc.fColorAttachment.fFormat, i,
                        withPrimitiveBlender, addAnalyticClip, coverage);
        processCombination(finalContext.dict()->findOrCreate(finalContext.paintParamsKeyBuilder()),
                           drawTypes, withPrimitiveBlender, coverage, renderPassDesc);
    }
}

void PaintOptionsPriv::addColorFilter(sk_sp<PrecompileColorFilter> cf) {
    fPaintOptions->addColorFilter(std::move(cf));
}

} // namespace skgpu::graphite
