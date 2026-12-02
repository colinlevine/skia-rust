/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.21 C++/Rust FFI bridge replacing 2 C++ files:
//   src/gpu/graphite/precompile/PaintOption.cpp
//   src/gpu/graphite/precompile/PaintOptions.cpp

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

#include <cstddef>
#include <cstdint>
#include <vector>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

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

struct NormalizedPaintOptionFfi {
    bool replace_final_blender_with_src;
    bool opaque_paint_color;
    bool keep_shader;
    bool keep_color_filter;
    bool has_primitive_blender;
    bool dither;
};

struct FinalBlendDecisionFfi {
    int32_t effective_coverage;
    bool optimize_src_blend;
    int32_t final_blend_mode;
    bool use_fixed_blend_mode;
};

extern "C" {
bool skia_rs_graphite_precompile_select_option_index(const int32_t* counts_ptr,
                                                     size_t counts_len,
                                                     int32_t desired_option,
                                                     size_t* out_index,
                                                     int32_t* out_child_combo);

NormalizedPaintOptionFfi skia_rs_graphite_precompile_normalize_paint_option(
        bool opaque_paint_color,
        bool final_blender_is_clear,
        bool has_shader,
        bool shader_is_constant,
        bool has_color_filter,
        bool has_primitive_blender,
        bool dither);

bool skia_rs_graphite_precompile_should_dither(bool dither_flag,
                                               int32_t dst_color_type,
                                               bool has_shader,
                                               bool shader_is_constant);

int32_t skia_rs_graphite_precompile_decide_prim_color(bool has_primitive_blender,
                                                      bool skip_color_xform,
                                                      int32_t primitive_blend_mode);

bool skia_rs_graphite_precompile_prim_blend_is_opaque(bool src_is_opaque,
                                                      int32_t primitive_blend_mode);

int32_t skia_rs_graphite_precompile_decide_paint_alpha(bool has_shader,
                                                       bool has_primitive_blender,
                                                       bool opaque_paint_color);

int32_t skia_rs_graphite_precompile_effective_coverage(int32_t renderer_coverage,
                                                       bool has_clip_shader,
                                                       bool analytic_clip);

FinalBlendDecisionFfi skia_rs_graphite_precompile_resolve_final_blend(
        int32_t initial_blend_mode,
        bool is_opaque,
        int32_t renderer_coverage,
        bool has_clip_shader,
        bool analytic_clip,
        uint8_t key_gen_flags_bits,
        bool can_use_hw_blending);

int32_t skia_rs_graphite_precompile_decide_clip_mode(bool analytic_clip, bool has_clip_shader);

int32_t skia_rs_graphite_precompile_num_shader_combos(const int32_t* counts, size_t len);
int32_t skia_rs_graphite_precompile_num_cf_combos(const int32_t* counts, size_t len);
int32_t skia_rs_graphite_precompile_num_blend_combos(int32_t num_blend_modes,
                                                     const int32_t* blender_child_combos,
                                                     size_t len);
int32_t skia_rs_graphite_precompile_num_clip_combos(const int32_t* counts, size_t len);
int32_t skia_rs_graphite_precompile_num_total_combos(int32_t num_shaders,
                                                     int32_t num_cfs,
                                                     int32_t num_blends,
                                                     int32_t num_clips);

void skia_rs_graphite_precompile_decompose_paint_combo(int32_t desired,
                                                       int32_t num_clip,
                                                       int32_t num_blend,
                                                       int32_t num_cf,
                                                       int32_t* out_shader,
                                                       int32_t* out_cf,
                                                       int32_t* out_blend,
                                                       int32_t* out_clip);

void skia_rs_graphite_precompile_select_final_blender(size_t num_blend_modes,
                                                      const int32_t* blender_combos,
                                                      size_t num_blenders,
                                                      int32_t desired_blend,
                                                      int32_t* out_kind,
                                                      size_t* out_index,
                                                      int32_t* out_child_combo);

bool skia_rs_graphite_precompile_prefer_fixed_src_blend(uint16_t draw_types, int32_t coverage);
bool skia_rs_graphite_precompile_has_analytic_clip(uint16_t draw_types);
}

template <typename T>
std::pair<sk_sp<T>, int> select_option_rust(SkSpan<const sk_sp<T>> options, int desired) {
    skia_private::STArray<16, int32_t> counts;
    counts.reserve_exact(options.size());
    for (const sk_sp<T>& opt : options) {
        counts.push_back(opt ? opt->priv().numCombinations() : 1);
    }
    size_t idx = 0;
    int32_t child = 0;
    if (skia_rs_graphite_precompile_select_option_index(
                counts.data(), counts.size(), desired, &idx, &child)) {
        return {options[idx], child};
    }
    return {nullptr, 0};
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
                         bool hasPrimitiveBlender,
                         SkBlendMode primitiveBlendMode,
                         bool skipColorXform,
                         const std::pair<sk_sp<PrecompileShader>, int>& clipShader,
                         Coverage coverage,
                         TextureFormat targetFormat,
                         bool dither,
                         bool analyticClip)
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
    const bool finalBlenderIsClear =
            this->finalBlender() &&
            this->finalBlender()->priv().asBlendMode() == SkBlendMode::kClear;
    const bool hasShader = fShader.first != nullptr;
    const bool shaderIsConst =
            (!finalBlenderIsClear && !fHasPrimitiveBlender && hasShader)
                    ? fShader.first->priv().isConstant(fShader.second)
                    : false;

    NormalizedPaintOptionFfi norm = skia_rs_graphite_precompile_normalize_paint_option(
            fOpaquePaintColor,
            finalBlenderIsClear,
            hasShader,
            shaderIsConst,
            fColorFilter.first != nullptr,
            fHasPrimitiveBlender,
            fDither);

    if (norm.replace_final_blender_with_src) {
        fFinalBlender = {PrecompileBlenders::Mode(SkBlendMode::kSrc), 0};
    }
    fOpaquePaintColor = norm.opaque_paint_color;
    if (!norm.keep_shader) {
        fShader = {nullptr, 0};
    }
    if (!norm.keep_color_filter) {
        fColorFilter = {nullptr, 0};
    }
    fHasPrimitiveBlender = norm.has_primitive_blender;
    fDither = norm.dither;
}

void PaintOption::toKey(const KeyContext& keyContext) const {
    SkDEBUGCODE(keyContext.paintParamsKeyBuilder()->checkReset();)

    // Root Node 0 is the source color, which is the output of all effects post dithering.
    keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kSrcColor);
    [[maybe_unused]] bool isOpaque = this->handleDithering(keyContext);

    // Root Node 1 is the final blender.
    keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kFinalBlend);
    std::optional<SkBlendMode> finalBlendMode =
            this->finalBlender() ? this->finalBlender()->priv().asBlendMode()
                                 : SkBlendMode::kSrcOver;

    if (!finalBlendMode) {
        SkASSERT(this->finalBlender());
        fFinalBlender.first->priv().addToKey(keyContext, fFinalBlender.second);
    } else {
        SkASSERT(finalBlendMode != SkBlendMode::kClear);

        const Coverage effectiveCoverage = static_cast<Coverage>(
                skia_rs_graphite_precompile_effective_coverage(
                        static_cast<int32_t>(fRendererCoverage),
                        fClipShader.first != nullptr,
                        fAnalyticClip));

        const bool canUseHwBlending = CanUseHardwareBlending(
                keyContext.caps(), fTargetFormat, *finalBlendMode, effectiveCoverage);

        FinalBlendDecisionFfi dec = skia_rs_graphite_precompile_resolve_final_blend(
                static_cast<int32_t>(*finalBlendMode),
                isOpaque,
                static_cast<int32_t>(fRendererCoverage),
                fClipShader.first != nullptr,
                fAnalyticClip,
                static_cast<uint8_t>(keyContext.flags().value()),
                canUseHwBlending);

        const SkBlendMode resolvedMode = static_cast<SkBlendMode>(dec.final_blend_mode);
        if (dec.use_fixed_blend_mode) {
            AddFixedBlendMode(keyContext, resolvedMode);
        } else {
            AddBlendMode(keyContext, resolvedMode);
        }
    }

    // Optional Root Node 2 is the clip.
    if (skia_rs_graphite_precompile_decide_clip_mode(
                fAnalyticClip, fClipShader.first != nullptr) != 0) {
        keyContext.paintParamsKeyBuilder()->addRootBlockHeader(RootBlockType::kClip);
        this->handleClipping(keyContext);
    }
}

bool PaintOption::addPaintColorToKey(const KeyContext& keyContext) const {
    if (fShader.first) {
        fShader.first->priv().addToKey(keyContext, fShader.second);
        return fShader.first->priv().isOpaque(fShader.second);
    } else {
        RGBPaintColorBlock::AddBlock(keyContext);
        return true;
    }
}

bool PaintOption::handlePrimitiveColor(const KeyContext& keyContext) const {
    const int32_t mode = skia_rs_graphite_precompile_decide_prim_color(
            fHasPrimitiveBlender,
            fSkipColorXform,
            static_cast<int32_t>(fPrimitiveBlendMode));
    if (mode == 0) {
        return this->addPaintColorToKey(keyContext);
    }
    if (mode == 1) {
        AddPrimitiveColor(keyContext, fSkipColorXform);
        return false;
    }

    bool srcIsOpaque = false;
    Blend(keyContext,
          /* addBlendToKey= */ [&]() -> void {
              AddToKey(keyContext, GetBlendModeSingleton(fPrimitiveBlendMode));
          },
          /* addSrcToKey= */ [&]() -> void {
              srcIsOpaque = this->addPaintColorToKey(keyContext);
          },
          /* addDstToKey= */ [&]() -> void {
              AddPrimitiveColor(keyContext, fSkipColorXform);
          });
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
              /* addBlendToKey= */ [&]() -> void {
                  AddFixedBlendMode(keyContext, SkBlendMode::kSrcIn);
              },
              /* addSrcToKey= */ [&]() -> void {
                  this->handlePrimitiveColor(keyContext);
              },
              /* addDstToKey= */ [&]() -> void {
                  AlphaOnlyPaintColorBlock::AddBlock(keyContext);
              });
        return false;
    }
    return this->handlePrimitiveColor(keyContext);
}

bool PaintOption::handleColorFilter(const KeyContext& keyContext) const {
    if (fColorFilter.first) {
        bool srcIsOpaque = false;
        Compose(keyContext,
                /* addInnerToKey= */ [&]() -> void {
                    srcIsOpaque = this->handlePaintAlpha(keyContext);
                },
                /* addOuterToKey= */ [&]() -> void {
                    fColorFilter.first->priv().addToKey(keyContext, fColorFilter.second);
                });
        return srcIsOpaque && fColorFilter.first->priv().isAlphaUnchanged(fColorFilter.second);
    } else {
        return this->handlePaintAlpha(keyContext);
    }
}

bool PaintOption::shouldDither(SkColorType dstCT) const {
    const bool hasShader = fShader.first != nullptr;
    const bool shaderIsConst =
            (fDither && hasShader) ? fShader.first->priv().isConstant(fShader.second) : false;
    return skia_rs_graphite_precompile_should_dither(
            fDither, static_cast<int32_t>(dstCT), hasShader, shaderIsConst);
}

bool PaintOption::handleDithering(const KeyContext& keyContext) const {
#ifndef SK_IGNORE_GPU_DITHER
    SkColorType ct = keyContext.dstColorInfo().colorType();
    if (this->shouldDither(ct)) {
        bool srcIsOpaque = false;
        Compose(keyContext,
                /* addInnerToKey= */ [&]() -> void {
                    srcIsOpaque = this->handleColorFilter(keyContext);
                },
                /* addOuterToKey= */ [&]() -> void {
                    AddDitherBlock(keyContext, ct);
                });
        return srcIsOpaque;
    } else
#endif
    {
        return this->handleColorFilter(keyContext);
    }
}

void PaintOption::handleClipping(const KeyContext& keyContext) const {
    const int32_t mode = skia_rs_graphite_precompile_decide_clip_mode(
            fAnalyticClip, fClipShader.first != nullptr);
    SkASSERT(mode != 0);

    if (mode == 1 || mode == 3) {
        NonMSAAClip clip{
                .fAnalyticClip = {
                        .fBounds = {0, 0, 1, 1},
                },
                .fAtlasClip = {
                        .fMaskBounds = {},
                        .fOutPos = {},
                        .fAtlasTexture = nullptr,
                },
        };
        if (mode == 3) {
            Blend(keyContext,
                  /* addBlendToKey= */ [&]() -> void {
                      AddFixedBlendMode(keyContext, SkBlendMode::kModulate);
                  },
                  /* addSrcToKey= */ [&]() -> void {
                      AddAnalyticClip(keyContext, clip);
                  },
                  /* addDstToKey= */ [&]() -> void {
                      fClipShader.first->priv().addToKey(keyContext, fClipShader.second);
                  });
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

void PaintOptions::setShaders(SkSpan<const sk_sp<PrecompileShader>> shaders) {
    fShaderOptions.clear();
    fShaderOptions.push_back_n(shaders.size(), shaders.data());
}

void PaintOptions::setImageFilters(SkSpan<const sk_sp<PrecompileImageFilter>> imageFilters) {
    fImageFilterOptions.clear();
    fImageFilterOptions.push_back_n(imageFilters.size(), imageFilters.data());
}

void PaintOptions::setMaskFilters(SkSpan<const sk_sp<PrecompileMaskFilter>> maskFilters) {
    fMaskFilterOptions.clear();
    fMaskFilterOptions.push_back_n(maskFilters.size(), maskFilters.data());
}

void PaintOptions::setColorFilters(SkSpan<const sk_sp<PrecompileColorFilter>> colorFilters) {
    fColorFilterOptions.clear();
    fColorFilterOptions.push_back_n(colorFilters.size(), colorFilters.data());
}

void PaintOptions::addColorFilter(sk_sp<PrecompileColorFilter> cf) {
    fColorFilterOptions.push_back(std::move(cf));
}

void PaintOptions::setBlendModes(SkSpan<const SkBlendMode> blendModes) {
    fBlendModeOptions.clear();
    fBlendModeOptions.push_back_n(blendModes.size(), blendModes.data());
}

void PaintOptions::setBlenders(SkSpan<const sk_sp<PrecompileBlender>> blenders) {
    for (const sk_sp<PrecompileBlender>& b : blenders) {
        if (b->priv().asBlendMode().has_value()) {
            fBlendModeOptions.push_back(b->priv().asBlendMode().value());
        } else {
            fBlenderOptions.push_back(b);
        }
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
    skia_private::STArray<16, int32_t> counts;
    counts.reserve_exact(fShaderOptions.size());
    for (const sk_sp<PrecompileShader>& s : fShaderOptions) {
        counts.push_back(s->numCombinations());
    }
    return skia_rs_graphite_precompile_num_shader_combos(counts.data(), counts.size());
}

int PaintOptions::numColorFilterCombinations() const {
    skia_private::STArray<16, int32_t> counts;
    counts.reserve_exact(fColorFilterOptions.size());
    for (const sk_sp<PrecompileColorFilter>& cf : fColorFilterOptions) {
        counts.push_back(cf ? cf->numCombinations() : 1);
    }
    return skia_rs_graphite_precompile_num_cf_combos(counts.data(), counts.size());
}

int PaintOptions::numBlendCombinations() const {
    skia_private::STArray<16, int32_t> counts;
    counts.reserve_exact(fBlenderOptions.size());
    for (const sk_sp<PrecompileBlender>& b : fBlenderOptions) {
        SkASSERT(!b->priv().asBlendMode().has_value());
        counts.push_back(b->priv().numChildCombinations());
    }
    return skia_rs_graphite_precompile_num_blend_combos(
            fBlendModeOptions.size(), counts.data(), counts.size());
}

int PaintOptions::numClipShaderCombinations() const {
    skia_private::STArray<16, int32_t> counts;
    counts.reserve_exact(fClipShaderOptions.size());
    for (const sk_sp<PrecompileShader>& cs : fClipShaderOptions) {
        counts.push_back(cs ? cs->priv().numChildCombinations() : 1);
    }
    return skia_rs_graphite_precompile_num_clip_combos(counts.data(), counts.size());
}

int PaintOptions::numCombinations() const {
    return skia_rs_graphite_precompile_num_total_combos(this->numShaderCombinations(),
                                                       this->numColorFilterCombinations(),
                                                       this->numBlendCombinations(),
                                                       this->numClipShaderCombinations());
}

void PaintOptions::createKey(const KeyContext& keyContext,
                             TextureFormat targetFormat,
                             int desiredCombination,
                             bool addPrimitiveBlender,
                             bool addAnalyticClip,
                             Coverage coverage) const {
    SkASSERT(desiredCombination < this->numCombinations());

    const int numClipShaderCombos = this->numClipShaderCombinations();
    const int numBlendModeCombos = this->numBlendCombinations();
    const int numColorFilterCombos = this->numColorFilterCombinations();

    int32_t desiredShaderCombination = 0;
    int32_t desiredColorFilterCombination = 0;
    int32_t desiredBlendCombination = 0;
    int32_t desiredClipShaderCombination = 0;
    skia_rs_graphite_precompile_decompose_paint_combo(desiredCombination,
                                                      numClipShaderCombos,
                                                      numBlendModeCombos,
                                                      numColorFilterCombos,
                                                      &desiredShaderCombination,
                                                      &desiredColorFilterCombination,
                                                      &desiredBlendCombination,
                                                      &desiredClipShaderCombination);
    SkASSERT(desiredShaderCombination < this->numShaderCombinations());

    auto clipShader = select_option_rust<PrecompileShader>(
            SkSpan(fClipShaderOptions), desiredClipShaderCombination);

    skia_private::STArray<16, int32_t> blenderCombos;
    blenderCombos.reserve_exact(fBlenderOptions.size());
    for (const sk_sp<PrecompileBlender>& b : fBlenderOptions) {
        blenderCombos.push_back(b ? b->priv().numCombinations() : 1);
    }
    int32_t blenderKind = 2;
    size_t blenderIndex = 0;
    int32_t blenderChildCombo = 0;
    skia_rs_graphite_precompile_select_final_blender(fBlendModeOptions.size(),
                                                     blenderCombos.data(),
                                                     blenderCombos.size(),
                                                     desiredBlendCombination,
                                                     &blenderKind,
                                                     &blenderIndex,
                                                     &blenderChildCombo);

    std::pair<sk_sp<PrecompileBlender>, int> finalBlender;
    if (blenderKind == 0) {
        finalBlender = {PrecompileBlenders::Mode(fBlendModeOptions[blenderIndex]), 0};
    } else if (blenderKind == 1 && fBlenderOptions[blenderIndex]) {
        finalBlender = {fBlenderOptions[blenderIndex], blenderChildCombo};
    } else {
        finalBlender = {PrecompileBlenders::Mode(SkBlendMode::kSrcOver), 0};
    }

    PaintOption option(
            fPaintColorIsOpaque,
            finalBlender,
            select_option_rust<PrecompileShader>(SkSpan(fShaderOptions), desiredShaderCombination),
            select_option_rust<PrecompileColorFilter>(SkSpan(fColorFilterOptions),
                                                      desiredColorFilterCombination),
            addPrimitiveBlender,
            fPrimitiveBlendMode,
            fSkipColorXform,
            clipShader,
            coverage,
            targetFormat,
            fDither,
            addAnalyticClip);

    option.toKey(keyContext);
}

namespace {

void create_image_drawing_pipelines_rust(
        const KeyContext& keyContext,
        const PaintOptions& orig,
        const RenderPassDesc& renderPassDesc,
        const PaintOptionsPriv::ProcessCombination& processCombination) {
    PaintOptions imagePaintOptions;

    sk_sp<PrecompileShader> imageShader =
            PrecompileShaders::Image(PrecompileShaders::ImageShaderFlags::kNoAlphaNoCubic);

    imagePaintOptions.setShaders({{imageShader}});
    imagePaintOptions.setBlendModes(orig.getBlendModes());
    imagePaintOptions.setBlenders(orig.getBlenders());
    imagePaintOptions.setColorFilters(orig.getColorFilters());
    imagePaintOptions.priv().addColorFilter(nullptr);

    imagePaintOptions.priv().buildCombinations(keyContext,
                                               DrawTypeFlags::kSimpleShape,
                                               /* withPrimitiveBlender= */ false,
                                               Coverage::kSingleChannel,
                                               renderPassDesc,
                                               processCombination);
}

} // anonymous namespace

void PaintOptions::buildCombinations(const KeyContext& keyContext,
                                     DrawTypeFlags drawTypes,
                                     bool withPrimitiveBlender,
                                     Coverage coverage,
                                     const RenderPassDesc& renderPassDesc,
                                     const ProcessCombination& processCombination) const {
    if (!fImageFilterOptions.empty() || !fMaskFilterOptions.empty()) {
        PaintOptions tmp = *this;

        tmp.setImageFilters({});
        tmp.setMaskFilters({});
        tmp.addBlendMode(SkBlendMode::kSrcOver);

        if (!fImageFilterOptions.empty()) {
            std::vector<sk_sp<PrecompileColorFilter>> newCFs(tmp.fColorFilterOptions.begin(),
                                                             tmp.fColorFilterOptions.end());
            if (newCFs.empty()) {
                newCFs.push_back(nullptr);
            }

            for (const sk_sp<PrecompileImageFilter>& o : fImageFilterOptions) {
                sk_sp<PrecompileColorFilter> imageFiltersCF = o ? o->asAColorFilter() : nullptr;
                if (imageFiltersCF) {
                    if (!tmp.fColorFilterOptions.empty()) {
                        for (const sk_sp<PrecompileColorFilter>& cf : tmp.fColorFilterOptions) {
                            sk_sp<PrecompileColorFilter> newCF = imageFiltersCF->makeComposed(cf);
                            newCFs.push_back(std::move(newCF));
                        }
                    } else {
                        newCFs.push_back(imageFiltersCF);
                    }
                }
            }

            tmp.setColorFilters(newCFs);
        }

        tmp.buildCombinations(keyContext,
                              drawTypes,
                              withPrimitiveBlender,
                              coverage,
                              renderPassDesc,
                              processCombination);

        create_image_drawing_pipelines_rust(keyContext, *this, renderPassDesc, processCombination);

        for (const sk_sp<PrecompileImageFilter>& o : fImageFilterOptions) {
            o->createPipelines(keyContext, renderPassDesc, processCombination);
        }
        for (const sk_sp<PrecompileMaskFilter>& o : fMaskFilterOptions) {
            o->createPipelines(keyContext, *this, renderPassDesc, processCombination);
        }
    } else {
        int numCombinations = this->numCombinations();

        KeyContext finalContext = keyContext;
        if (skia_rs_graphite_precompile_prefer_fixed_src_blend(
                    static_cast<uint16_t>(drawTypes), static_cast<int32_t>(coverage))) {
            finalContext = keyContext.withExtraFlags(KeyGenFlags::kPreferFixedSrcBlend);
        }

        const bool addAnalyticClip =
                skia_rs_graphite_precompile_has_analytic_clip(static_cast<uint16_t>(drawTypes));

        for (int i = 0; i < numCombinations; ++i) {
            keyContext.pipelineDataGatherer()->resetForDraw();
            keyContext.paintParamsKeyBuilder()->resetForDraw();

            this->createKey(finalContext,
                            renderPassDesc.fColorAttachment.fFormat,
                            i,
                            withPrimitiveBlender,
                            addAnalyticClip,
                            coverage);

            UniquePaintParamsID paintID =
                    finalContext.dict()->findOrCreate(finalContext.paintParamsKeyBuilder());

            processCombination(paintID, drawTypes, withPrimitiveBlender, coverage, renderPassDesc);
        }
    }
}

void PaintOptionsPriv::addColorFilter(sk_sp<PrecompileColorFilter> cf) {
    fPaintOptions->addColorFilter(std::move(cf));
}

} // namespace skgpu::graphite
