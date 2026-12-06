/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (`skia-rs-graphite-precompile`):
//   PrecompileBlender, PrecompileColorFilter, PrecompileImageFilter,
//   PrecompileMaskFilter, PrecompileRuntimeEffect, PrecompileShader.

#include "include/core/SkColorSpace.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/graphite/precompile/PaintOptions.h"
#include "include/gpu/graphite/precompile/PrecompileBase.h"
#include "include/gpu/graphite/precompile/PrecompileBlender.h"
#include "include/gpu/graphite/precompile/PrecompileColorFilter.h"
#include "include/gpu/graphite/precompile/PrecompileImageFilter.h"
#include "include/gpu/graphite/precompile/PrecompileMaskFilter.h"
#include "include/gpu/graphite/precompile/PrecompileRuntimeEffect.h"
#include "include/gpu/graphite/precompile/PrecompileShader.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkTArray.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkKnownRuntimeEffects.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/effects/colorfilters/SkWorkingFormatColorFilter.h"
#include "src/gpu/Blend.h"
#include "src/gpu/graphite/BuiltInCodeSnippetID.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/InternalDrawTypeFlags.h"
#include "src/gpu/graphite/KeyContext.h"
#include "src/gpu/graphite/KeyHelpers.h"
#include "src/gpu/graphite/PaintParams.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/PrecompileInternal.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/precompile/PrecompileBaseComplete.h"
#include "src/gpu/graphite/precompile/PrecompileBasePriv.h"
#include "src/gpu/graphite/precompile/PrecompileBlenderPriv.h"
#include "src/gpu/graphite/precompile/PrecompileColorFiltersPriv.h"
#include "src/gpu/graphite/precompile/PrecompileImageFilterPriv.h"
#include "src/gpu/graphite/precompile/PrecompileImageFiltersPriv.h"
#include "src/gpu/graphite/precompile/PrecompileImageShader.h"
#include "src/gpu/graphite/precompile/PrecompileShaderPriv.h"
#include "src/gpu/graphite/precompile/PrecompileShadersPriv.h"
#include "src/rust_bridge/gen/skia_rs_graphite_precompile.h"
#include "src/shaders/gradients/SkLinearGradient.h"

#if defined(SK_DEBUG)
#include "src/core/SkMathPriv.h"
#endif

#include <cstddef>
#include <cstdint>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kBlender) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kColorFilter) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kImageFilter) == 2);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kMaskFilter) == 3);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kShader) == 4);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kShader) == 0);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kColorFilter) == 1);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kBlender) == 2);
static_assert(static_cast<int32_t>(SkTileMode::kClamp) == 0);
static_assert(static_cast<int32_t>(SkTileMode::kDecal) == 3);
static_assert(skgpu::graphite::GradientShaderBlocks::GradientData::kNumInternalStorageStops == 8);

namespace {

template <typename T>
skia_private::STArray<16, int32_t> combo_counts(SkSpan<const sk_sp<T>> options) {
    skia_private::STArray<16, int32_t> counts;
    counts.reserve_exact(options.size());
    for (const sk_sp<T>& opt : options) {
        counts.push_back(opt ? opt->priv().numCombinations() : 1);
    }
    return counts;
}

template <typename T>
int sum_combos(SkSpan<const sk_sp<T>> options) {
    auto c = combo_counts<T>(options);
    return skia_rs_graphite_precompile_sum_option_combos(c.data(), c.size());
}

template <typename T>
std::pair<sk_sp<T>, int> select_option(SkSpan<const sk_sp<T>> options, int desired) {
    auto c = combo_counts<T>(options);
    FfiOptionSel sel = skia_rs_graphite_precompile_select_option_index(c.data(), c.size(), desired);
    return sel.found ? std::pair{options[sel.index], sel.child_combo}
                     : std::pair<sk_sp<T>, int>{nullptr, 0};
}

} // anonymous namespace

using namespace SkKnownRuntimeEffects;

namespace skgpu::graphite {

SK_MAKE_BITMASK_OPS(PrecompileShaders::ImageShaderFlags)
SK_MAKE_BITMASK_OPS(PrecompileShaders::YUVImageShaderFlags)

using PrecompileShaders::GradientShaderFlags;
using PrecompileShaders::ImageShaderFlags;
using PrecompileShaders::YUVImageShaderFlags;

// ============================================================================
// PrecompileBlender
// ============================================================================

PrecompileBlender::~PrecompileBlender() = default;

class PrecompileBlendModeBlender final : public PrecompileBlender {
public:
    explicit PrecompileBlendModeBlender(SkBlendMode bm) : fBlendMode(bm) {}
protected:
    std::optional<SkBlendMode> asBlendMode() const final { return fBlendMode; }
    void addToKey(const KeyContext& kc, int combo) const final {
        SkASSERT(combo == 0);
        AddBlendMode(kc, fBlendMode);
    }
private:
    SkBlendMode fBlendMode;
};

sk_sp<PrecompileBlender> PrecompileBlenders::Mode(SkBlendMode bm) {
    return sk_make_sp<PrecompileBlendModeBlender>(bm);
}
sk_sp<PrecompileBlender> PrecompileBlenders::Arithmetic() {
    return PrecompileRuntimeEffects::MakePrecompileBlender(
            sk_ref_sp(GetKnownRuntimeEffect(StableKey::kArithmetic)));
}

PrecompileBlenderList::PrecompileBlenderList(SkSpan<const sk_sp<PrecompileBlender>> blenders) {
    skia_private::STArray<16, BlenderInputDescFfi> descs;
    descs.reserve_exact(blenders.size());
    for (const auto& b : blenders) {
        if (!b) { descs.push_back({true, false, 0, 0}); }
        else if (auto bm = b->priv().asBlendMode()) {
            descs.push_back({false, true, static_cast<int32_t>(*bm), b->priv().numCombinations()});
        } else {
            descs.push_back({false, false, 0, b->priv().numCombinations()});
        }
    }
    skia_private::STArray<16, size_t> fixedIdx;
    fixedIdx.resize_back(blenders.size());
    BlenderListHeaderFfi h = skia_rs_graphite_precompile_blender_list_from_blenders(
            descs.data(), descs.size(), fixedIdx.data());
    fHasPorterDuffBlender = h.has_pd;
    fHasHSLCBlender = h.has_hslc;
    fFixedBlenderEffects.reserve(h.fixed_len);
    for (size_t i = 0; i < h.fixed_len; ++i) {
        fFixedBlenderEffects.push_back(blenders[fixedIdx[i]]);
    }
    fNumCombos = h.num_combos;
}

PrecompileBlenderList::PrecompileBlenderList(SkSpan<const SkBlendMode> blendModes) {
    skia_private::STArray<16, int32_t> modes;
    modes.reserve_exact(blendModes.size());
    for (SkBlendMode bm : blendModes) { modes.push_back(static_cast<int32_t>(bm)); }
    skia_private::STArray<16, size_t> fixedIdx;
    fixedIdx.resize_back(blendModes.size());
    BlenderListHeaderFfi h = skia_rs_graphite_precompile_blender_list_from_modes(
            modes.data(), modes.size(), fixedIdx.data());
    fHasPorterDuffBlender = h.has_pd;
    fHasHSLCBlender = h.has_hslc;
    fFixedBlenderEffects.reserve(h.fixed_len);
    for (size_t i = 0; i < h.fixed_len; ++i) {
        fFixedBlenderEffects.push_back(PrecompileBlenders::Mode(blendModes[fixedIdx[i]]));
    }
    fNumCombos = h.num_combos;
}

std::pair<sk_sp<PrecompileBlender>, int> PrecompileBlenderList::selectOption(int desired) const {
    SkASSERT(desired >= 0 && desired < this->numCombinations());
    auto fixedCombos = combo_counts<PrecompileBlender>(fFixedBlenderEffects);
    FfiIndexedSel sel = skia_rs_graphite_precompile_blender_list_select(
            fHasPorterDuffBlender, fHasHSLCBlender, fixedCombos.data(), fixedCombos.size(), desired);
    if (!sel.found) { SkUNREACHABLE; }
    if (sel.kind == 0) { return {PrecompileBlenders::Mode(SkBlendMode::kSrcOver), 0}; }
    if (sel.kind == 1) { return {PrecompileBlenders::Mode(SkBlendMode::kHue), 0}; }
    return {fFixedBlenderEffects[sel.index], sel.child_combo};
}

// ============================================================================
// PrecompileColorFilter
// ============================================================================

PrecompileColorFilter::~PrecompileColorFilter() = default;

sk_sp<PrecompileColorFilter> PrecompileColorFilter::makeComposed(
        sk_sp<PrecompileColorFilter> inner) const {
    return inner ? PrecompileColorFilters::Compose({{sk_ref_sp(this)}}, {{std::move(inner)}})
                 : sk_ref_sp(this);
}

namespace {

bool is_cf_span_empty(SkSpan<const sk_sp<PrecompileColorFilter>> opts) {
    skia_private::STArray<16, bool> flags;
    flags.reserve_exact(opts.size());
    for (const auto& o : opts) { flags.push_back(o != nullptr); }
    return skia_rs_graphite_precompile_cf_is_empty(flags.data(), flags.size());
}

template <void (*AddBlockFn)(const KeyContext&)>
class StatelessColorFilter final : public PrecompileColorFilter {
    bool isAlphaUnchanged(int) const override { return false; }
    void addToKey(const KeyContext& kc, int combo) const override {
        SkASSERT(combo == 0);
        AddBlockFn(kc);
    }
};

void add_table_cf(const KeyContext& kc) {
    TableColorFilterBlock::AddBlock(kc, TableColorFilterBlock::TableColorFilterData(nullptr));
}
void add_gaussian_cf(const KeyContext& kc) {
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kGaussianColorFilter);
}

} // anonymous namespace

class PrecompileComposeColorFilter final : public PrecompileColorFilter {
public:
    PrecompileComposeColorFilter(SkSpan<const sk_sp<PrecompileColorFilter>> outer,
                                 SkSpan<const sk_sp<PrecompileColorFilter>> inner)
            : fOuter(outer.begin(), outer.end()), fInner(inner.begin(), inner.end())
            , fNumOuter(sum_combos<PrecompileColorFilter>(fOuter))
            , fNumInner(sum_combos<PrecompileColorFilter>(fInner)) {}
private:
    int numChildCombinations() const override { return fNumOuter * fNumInner; }
    bool isAlphaUnchanged(int desired) const override {
        FfiPairI32 d = skia_rs_graphite_precompile_decompose_compose_cf(desired, fNumOuter, fNumInner);
        auto [in, inOpt] = select_option<PrecompileColorFilter>(fInner, d.a);
        auto [out, outOpt] = select_option<PrecompileColorFilter>(fOuter, d.b);
        return (!in || in->priv().isAlphaUnchanged(inOpt)) &&
               (!out || out->priv().isAlphaUnchanged(outOpt));
    }
    void addToKey(const KeyContext& kc, int desired) const override {
        FfiPairI32 d = skia_rs_graphite_precompile_decompose_compose_cf(desired, fNumOuter, fNumInner);
        auto [out, outOpt] = select_option<PrecompileColorFilter>(fOuter, d.b);
        auto [in, inOpt] = select_option<PrecompileColorFilter>(fInner, d.a);
        switch (skia_rs_graphite_precompile_decide_compose_cf_action(in != nullptr, out != nullptr)) {
            case 0: kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput); break;
            case 1: out->priv().addToKey(kc, outOpt); break;
            case 2: in->priv().addToKey(kc, inOpt); break;
            case 3: Compose(kc, [&]() { in->priv().addToKey(kc, inOpt); },
                                [&]() { out->priv().addToKey(kc, outOpt); }); break;
            default: SkUNREACHABLE;
        }
    }
    std::vector<sk_sp<PrecompileColorFilter>> fOuter, fInner;
    int fNumOuter, fNumInner;
};

class PrecompileBlendModeColorFilter final : public PrecompileColorFilter {
public:
    explicit PrecompileBlendModeColorFilter(SkSpan<const SkBlendMode> modes) : fBlends(modes) {}
private:
    int numIntrinsicCombinations() const override { return fBlends.numCombinations(); }
    SkBlendMode desiredMode(int d) const {
        auto [b, opt] = fBlends.selectOption(d);
        SkASSERT(opt == 0 && b->priv().asBlendMode().has_value());
        return *b->priv().asBlendMode();
    }
    bool isAlphaUnchanged(int d) const override {
        return skia_rs_graphite_precompile_blend_cf_is_alpha_unchanged(static_cast<int32_t>(desiredMode(d)));
    }
    void addToKey(const KeyContext& kc, int d) const override {
        AddBlendModeColorFilter(kc, desiredMode(d), SK_PMColor4fWHITE);
    }
    PrecompileBlenderList fBlends;
};

class PrecompileMatrixColorFilter final : public PrecompileColorFilter {
public:
    PrecompileMatrixColorFilter(bool hsla, bool clamp) : fInHSLA(hsla), fClamp(clamp) {}
private:
    int numIntrinsicCombinations() const override { return 2; }
    bool isAlphaUnchanged(int d) const override {
        return skia_rs_graphite_precompile_matrix_cf_is_alpha_unchanged(d);
    }
    void addToKey(const KeyContext& kc, int d) const override {
        SkASSERT(d == 0 || d == 1);
        static constexpr float kId[20] = {1,0,0,0,0, 0,1,0,0,0, 0,0,1,0,0, 0,0,0,1,0};
        MatrixColorFilterBlock::AddBlock(kc, {kId, fInHSLA, fClamp});
    }
    bool fInHSLA, fClamp;
};

class PrecompileColorSpaceXformColorFilter final : public PrecompileColorFilter {
public:
    PrecompileColorSpaceXformColorFilter(SkSpan<const sk_sp<SkColorSpace>> src,
                                         SkSpan<const sk_sp<SkColorSpace>> dst)
            : fSrc(src.begin(), src.end()), fDst(dst.begin(), dst.end())
            , fNum(static_cast<int>(src.size() * dst.size())) {}
private:
    int numIntrinsicCombinations() const override { return fNum; }
    bool isAlphaUnchanged(int) const override { return true; }
    void addToKey(const KeyContext& kc, int desired) const override {
        FfiPairI32 p = skia_rs_graphite_precompile_decompose_cs_xform_cf(
                desired, static_cast<int32_t>(fSrc.size()));
        ColorSpaceTransformBlock::AddBlock(
                kc, {fSrc[p.a].get(), kPremul_SkAlphaType, fDst[p.b].get(), kPremul_SkAlphaType});
    }
    std::vector<sk_sp<SkColorSpace>> fSrc, fDst;
    const int fNum;
};

class PrecompileWithWorkingFormatColorFilter final : public PrecompileColorFilter {
public:
    PrecompileWithWorkingFormatColorFilter(SkSpan<const sk_sp<PrecompileColorFilter>> children,
                                           const skcms_TransferFunction* tf,
                                           const skcms_Matrix3x3* gamut, const SkAlphaType* at)
            : fChildren(children.begin(), children.end())
            , fNumCombos(sum_combos<PrecompileColorFilter>(fChildren))
            , fCalc(tf, gamut, at) {}
private:
    int numChildCombinations() const override { return fNumCombos; }
    bool isAlphaUnchanged(int d) const override {
        auto [child, opt] = select_option<PrecompileColorFilter>(fChildren, d);
        return child->priv().isAlphaUnchanged(opt);
    }
    void addToKey(const KeyContext& kc, int desired) const override {
        const SkColorInfo& dstInfo = kc.dstColorInfo();
        const SkAlphaType dstAT = dstInfo.alphaType();
        const sk_sp<SkColorSpace> dstCS =
                dstInfo.colorSpace() ? dstInfo.refColorSpace() : SkColorSpace::MakeSRGB();
        SkAlphaType workAT;
        sk_sp<SkColorSpace> workCS = fCalc.workingFormat(dstCS, &workAT);
        KeyContext csOpt{kc, KeyGenFlags::kSpecializeColorSpaceXform};
        KeyContext workCtx = csOpt.withColorInfo({dstInfo.colorType(), workAT, workCS});
        Compose(csOpt,
                [&]() {
                    Compose(csOpt,
                            [&]() { ColorSpaceTransformBlock::AddBlock(
                                    csOpt, {dstCS.get(), dstAT, workCS.get(), workAT}); },
                            [&]() { AddToKey<PrecompileColorFilter>(workCtx, fChildren, desired); });
                },
                [&]() { ColorSpaceTransformBlock::AddBlock(
                        csOpt, {workCS.get(), workAT, dstCS.get(), dstAT}); });
    }
    std::vector<sk_sp<PrecompileColorFilter>> fChildren;
    int fNumCombos;
    SkWorkingFormatCalculator fCalc;
};

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Compose(
        SkSpan<const sk_sp<PrecompileColorFilter>> outer,
        SkSpan<const sk_sp<PrecompileColorFilter>> inner) {
    return (is_cf_span_empty(outer) && is_cf_span_empty(inner))
                   ? nullptr
                   : sk_make_sp<PrecompileComposeColorFilter>(outer, inner);
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::Blend() {
    int32_t raw[15] = {};
    size_t n = skia_rs_graphite_precompile_all_blend_modes(raw);
    SkBlendMode modes[15];
    for (size_t i = 0; i < n; ++i) { modes[i] = static_cast<SkBlendMode>(raw[i]); }
    return Blend(SkSpan<const SkBlendMode>(modes, n));
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::Blend(SkSpan<const SkBlendMode> modes) {
    return sk_make_sp<PrecompileBlendModeColorFilter>(modes);
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::Matrix(bool clamp) {
    return sk_make_sp<PrecompileMatrixColorFilter>(false, clamp);
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::HSLAMatrix() {
    return sk_make_sp<PrecompileMatrixColorFilter>(true, true);
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::LinearToSRGBGamma() {
    return PrecompileColorFiltersPriv::ColorSpaceXform(
            {{SkColorSpace::MakeSRGBLinear()}}, {{SkColorSpace::MakeSRGB()}});
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::SRGBToLinearGamma() {
    return PrecompileColorFiltersPriv::ColorSpaceXform(
            {{SkColorSpace::MakeSRGB()}}, {{SkColorSpace::MakeSRGBLinear()}});
}
sk_sp<PrecompileColorFilter> PrecompileColorFiltersPriv::ColorSpaceXform(
        SkSpan<const sk_sp<SkColorSpace>> src, SkSpan<const sk_sp<SkColorSpace>> dst) {
    return sk_make_sp<PrecompileColorSpaceXformColorFilter>(src, dst);
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::Lerp(
        SkSpan<const sk_sp<PrecompileColorFilter>> dsts,
        SkSpan<const sk_sp<PrecompileColorFilter>> srcs) {
    if (dsts.empty() && srcs.empty()) { return nullptr; }
    skia_private::TArray<sk_sp<PrecompileBase>> d, s;
    for (const auto& x : dsts) { d.push_back(x); }
    for (const auto& x : srcs) { s.push_back(x); }
    return PrecompileRuntimeEffects::MakePrecompileColorFilter(
            sk_ref_sp(GetKnownRuntimeEffect(StableKey::kLerp)), {{d, s}});
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::Table() {
    return sk_make_sp<StatelessColorFilter<add_table_cf>>();
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::Lighting() { return Matrix(); }
sk_sp<PrecompileColorFilter> PrecompileColorFilters::HighContrast() {
    auto cf = PrecompileRuntimeEffects::MakePrecompileColorFilter(
            sk_ref_sp(GetKnownRuntimeEffect(StableKey::kHighContrast)));
    if (!cf) { return nullptr; }
    const skcms_TransferFunction kTF = SkNamedTransferFn::kLinear;
    const SkAlphaType kUnpremul = kUnpremul_SkAlphaType;
    return PrecompileColorFiltersPriv::WithWorkingFormat({{std::move(cf)}}, &kTF, nullptr, &kUnpremul);
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::Luma() {
    return PrecompileRuntimeEffects::MakePrecompileColorFilter(
            sk_ref_sp(GetKnownRuntimeEffect(StableKey::kLuma)));
}
sk_sp<PrecompileColorFilter> PrecompileColorFilters::Overdraw() {
    return PrecompileRuntimeEffects::MakePrecompileColorFilter(
            sk_ref_sp(GetKnownRuntimeEffect(StableKey::kOverdraw)));
}
sk_sp<PrecompileColorFilter> PrecompileColorFiltersPriv::Gaussian() {
    return sk_make_sp<StatelessColorFilter<add_gaussian_cf>>();
}
sk_sp<PrecompileColorFilter> PrecompileColorFiltersPriv::WithWorkingFormat(
        SkSpan<const sk_sp<PrecompileColorFilter>> children,
        const skcms_TransferFunction* tf, const skcms_Matrix3x3* gamut, const SkAlphaType* at) {
    return sk_make_sp<PrecompileWithWorkingFormatColorFilter>(children, tf, gamut, at);
}

// ============================================================================
// PrecompileImageFilter & PrecompileMaskFilter
// ============================================================================

PrecompileImageFilter::PrecompileImageFilter(SkSpan<sk_sp<PrecompileImageFilter>> inputs)
        : PrecompileBase(Type::kImageFilter) {
    fInputs.reset(inputs.size());
    for (size_t i = 0; i < inputs.size(); ++i) { fInputs[i] = inputs[i]; }
}
PrecompileImageFilter::~PrecompileImageFilter() = default;

sk_sp<PrecompileColorFilter> PrecompileImageFilter::asAColorFilter() const {
    sk_sp<PrecompileColorFilter> tmp = this->isColorFilterNode();
    if (!tmp || !skia_rs_graphite_precompile_if_can_as_cf(true, this->getInput(0) != nullptr)) {
        return nullptr;
    }
    return tmp;
}

void PrecompileImageFilter::createPipelines(const KeyContext& kc, const RenderPassDesc& rpd,
                                            const PaintOptions::ProcessCombination& cb) {
    this->onCreatePipelines(kc, rpd, cb);
    for (const sk_sp<PrecompileImageFilter>& in : fInputs) {
        if (in) { in->createPipelines(kc, rpd, cb); }
    }
}

namespace {

void run_simple_img_filter_opts(PaintOptions& opts, const KeyContext& kc,
                                const RenderPassDesc& rpd,
                                const PaintOptionsPriv::ProcessCombination& cb) {
    opts.priv().buildCombinations(kc, DrawTypeFlags::kSimpleShape, false,
                                  Coverage::kSingleChannel, rpd, cb);
}

sk_sp<PrecompileShader> no_alpha_no_cubic_img() {
    return PrecompileShaders::Image(ImageShaderFlags::kNoAlphaNoCubic);
}

template <typename Fn>
class LambdaImageFilter final : public PrecompileImageFilter {
public:
    LambdaImageFilter(SkSpan<sk_sp<PrecompileImageFilter>> inputs, Fn fn)
            : PrecompileImageFilter(inputs), fFn(std::move(fn)) {}
private:
    void onCreatePipelines(const KeyContext& kc, const RenderPassDesc& rpd,
                           const PaintOptionsPriv::ProcessCombination& cb) const override {
        fFn(kc, rpd, cb);
    }
    Fn fFn;
};

template <typename Fn>
sk_sp<PrecompileImageFilter> make_if(SkSpan<sk_sp<PrecompileImageFilter>> inputs, Fn&& fn) {
    return sk_make_sp<LambdaImageFilter<std::decay_t<Fn>>>(inputs, std::forward<Fn>(fn));
}

} // anonymous namespace

namespace PrecompileImageFiltersPriv {
void CreateBlurImageFilterPipelines(const KeyContext& kc, const RenderPassDesc& rpd,
                                    const PaintOptionsPriv::ProcessCombination& cb) {
    PaintOptions opts;
    opts.setShaders({{PrecompileShadersPriv::Blur(no_alpha_no_cubic_img())}});
    opts.setBlendModes(SKSPAN_INIT_ONE(SkBlendMode::kSrc));
    run_simple_img_filter_opts(opts, kc, rpd, cb);
}
} // namespace PrecompileImageFiltersPriv

sk_sp<PrecompileImageFilter> PrecompileImageFilters::Arithmetic(
        sk_sp<PrecompileImageFilter> bg, sk_sp<PrecompileImageFilter> fg) {
    return Blend(PrecompileBlenders::Arithmetic(), std::move(bg), std::move(fg));
}
sk_sp<PrecompileImageFilter> PrecompileImageFilters::Blend(
        SkBlendMode bm, sk_sp<PrecompileImageFilter> bg, sk_sp<PrecompileImageFilter> fg) {
    return Blend(PrecompileBlenders::Mode(bm), std::move(bg), std::move(fg));
}
sk_sp<PrecompileImageFilter> PrecompileImageFilters::Blend(
        sk_sp<PrecompileBlender> blender, sk_sp<PrecompileImageFilter> bg,
        sk_sp<PrecompileImageFilter> fg) {
    auto bm = blender ? blender->priv().asBlendMode() : std::nullopt;
    int32_t simp = skia_rs_graphite_precompile_simplify_blend_if(
            blender != nullptr, bm.has_value(), bm ? static_cast<int32_t>(*bm) : 0);
    if (simp == 1) { return fg; }
    if (simp == 2) { return bg; }
    if (simp == 3) { return nullptr; }
    if (!blender) { blender = PrecompileBlenders::Mode(SkBlendMode::kSrcOver); }
    sk_sp<PrecompileImageFilter> inputs[2] = {std::move(bg), std::move(fg)};
    return make_if(inputs, [b = std::move(blender)](const KeyContext& kc, const RenderPassDesc& rpd,
                                                    const PaintOptionsPriv::ProcessCombination& cb) {
        auto img = no_alpha_no_cubic_img();
        PaintOptions opts;
        opts.setShaders({{PrecompileShaders::Blend(SkSpan<const sk_sp<PrecompileBlender>>(&b, 1),
                                                   {{img}}, {{img}})}});
        run_simple_img_filter_opts(opts, kc, rpd, cb);
    });
}
sk_sp<PrecompileImageFilter> PrecompileImageFilters::Blur(sk_sp<PrecompileImageFilter> input) {
    return make_if(SkSpan(&input, 1), PrecompileImageFiltersPriv::CreateBlurImageFilterPipelines);
}

class PrecompileColorFilterImageFilter final : public PrecompileImageFilter {
public:
    PrecompileColorFilterImageFilter(sk_sp<PrecompileColorFilter> cf,
                                     sk_sp<PrecompileImageFilter> input)
            : PrecompileImageFilter(SkSpan(&input, 1)), fCF(std::move(cf)) {}
private:
    sk_sp<PrecompileColorFilter> isColorFilterNode() const override { return fCF; }
    void onCreatePipelines(const KeyContext& kc, const RenderPassDesc& rpd,
                           const PaintOptionsPriv::ProcessCombination& cb) const override {
        PaintOptions opts;
        opts.setShaders({{no_alpha_no_cubic_img()}});
        opts.setColorFilters({{fCF}});
        opts.setBlendModes(SKSPAN_INIT_ONE(SkBlendMode::kDstOut));
        run_simple_img_filter_opts(opts, kc, rpd, cb);
    }
    sk_sp<PrecompileColorFilter> fCF;
};

sk_sp<PrecompileImageFilter> PrecompileImageFilters::ColorFilter(
        sk_sp<PrecompileColorFilter> cf, sk_sp<PrecompileImageFilter> input) {
    auto inputCF = (cf && input) ? input->priv().isColorFilterNode() : nullptr;
    int32_t action = skia_rs_graphite_precompile_decide_cf_if(
            cf != nullptr, input != nullptr, inputCF != nullptr);
    if (action == 0) { return input; }
    if (action == 2) {
        cf = cf->makeComposed(std::move(inputCF));
        input = sk_ref_sp(input->priv().getInput(0));
    }
    return sk_make_sp<PrecompileColorFilterImageFilter>(std::move(cf), std::move(input));
}
sk_sp<PrecompileImageFilter> PrecompileImageFilters::DisplacementMap(sk_sp<PrecompileImageFilter> in) {
    return make_if(SkSpan(&in, 1), [](const KeyContext& kc, const RenderPassDesc& rpd,
                                      const PaintOptionsPriv::ProcessCombination& cb) {
        auto img = no_alpha_no_cubic_img();
        PaintOptions opts;
        opts.setShaders({{PrecompileShadersPriv::Displacement(img, img)}});
        run_simple_img_filter_opts(opts, kc, rpd, cb);
    });
}
sk_sp<PrecompileImageFilter> PrecompileImageFilters::Lighting(sk_sp<PrecompileImageFilter> in) {
    return make_if(SkSpan(&in, 1), [](const KeyContext& kc, const RenderPassDesc& rpd,
                                      const PaintOptionsPriv::ProcessCombination& cb) {
        PaintOptions opts;
        opts.setShaders({{PrecompileShadersPriv::Lighting(no_alpha_no_cubic_img())}});
        run_simple_img_filter_opts(opts, kc, rpd, cb);
    });
}
sk_sp<PrecompileImageFilter> PrecompileImageFilters::MatrixConvolution(sk_sp<PrecompileImageFilter> in) {
    return make_if(SkSpan(&in, 1), [](const KeyContext& kc, const RenderPassDesc& rpd,
                                      const PaintOptionsPriv::ProcessCombination& cb) {
        PaintOptions opts;
        opts.setShaders({{PrecompileShadersPriv::MatrixConvolution(no_alpha_no_cubic_img())}});
        run_simple_img_filter_opts(opts, kc, rpd, cb);
    });
}
sk_sp<PrecompileImageFilter> PrecompileImageFilters::Morphology(sk_sp<PrecompileImageFilter> in) {
    return make_if(SkSpan(&in, 1), [](const KeyContext& kc, const RenderPassDesc& rpd,
                                      const PaintOptionsPriv::ProcessCombination& cb) {
        auto img = no_alpha_no_cubic_img();
        PaintOptions sparse;
        sparse.setShaders({{PrecompileShadersPriv::SparseMorphology(img)}});
        sparse.setBlendModes(SKSPAN_INIT_ONE(SkBlendMode::kSrc));
        run_simple_img_filter_opts(sparse, kc, rpd, cb);
        PaintOptions linear;
        linear.setShaders({{PrecompileShadersPriv::LinearMorphology(std::move(img))}});
        linear.setBlendModes(SKSPAN_INIT_ONE(SkBlendMode::kSrcOver));
        run_simple_img_filter_opts(linear, kc, rpd, cb);
    });
}

PrecompileMaskFilter::~PrecompileMaskFilter() = default;
void PrecompileMaskFilter::addToKey(const KeyContext&, int) const { SkASSERT(false); }

class PrecompileBlurMaskFilter final : public PrecompileMaskFilter {
    void createPipelines(const KeyContext& kc, const PaintOptions& paintOpts,
                         const RenderPassDesc& rpdIn,
                         const PaintOptionsPriv::ProcessCombination& cb) const override {
        const Caps* caps = kc.caps();
        TextureInfo info = caps->getDefaultSampledTextureInfo(
                kAlpha_8_SkColorType, Mipmapped::kNo, Protected::kNo, Renderable::kYes);
        RenderPassDesc covRPD = RenderPassDesc::Make(
                caps, info, LoadOp::kClear, StoreOp::kStore, DepthStencilFlags::kDepth,
                {0,0,0,0}, false, skgpu::Swizzle("a000"), caps->getDstReadStrategy());
        BlurMaskStageFfi stages[3] = {};
        size_t n = skia_rs_graphite_precompile_blur_mask_stages(stages);
        for (size_t i = 0; i < n; ++i) {
            const auto& st = stages[i];
            if (st.kind == 0) {
                PrecompileImageFiltersPriv::CreateBlurImageFilterPipelines(kc, covRPD, cb);
            } else if (st.kind == 1) {
                PaintOptions restore = paintOpts;
                restore.setMaskFilters({});
                restore.priv().buildCombinations(kc, static_cast<DrawTypeFlags>(st.draw_types),
                                                 st.with_primitive_blender,
                                                 static_cast<Coverage>(st.coverage), rpdIn, cb);
            } else {
                PaintOptions cov;
                cov.setShaders({{PrecompileShaders::Color()}});
                SkBlendMode bm = static_cast<SkBlendMode>(st.blend_mode);
                cov.setBlendModes(SKSPAN_INIT_ONE(bm));
                cov.priv().buildCombinations(kc, static_cast<DrawTypeFlags>(st.draw_types),
                                             st.with_primitive_blender,
                                             static_cast<Coverage>(st.coverage), covRPD, cb);
            }
        }
    }
};

sk_sp<PrecompileMaskFilter> PrecompileMaskFilters::Blur() {
    return sk_make_sp<PrecompileBlurMaskFilter>();
}

// ============================================================================
// PrecompileRuntimeEffect
// ============================================================================

namespace {

bool rt_children_valid(SkRuntimeEffect* effect, SkSpan<const PrecompileChildOptions> opts) {
    SkSpan<const SkRuntimeEffect::Child> info = effect->children();
    if (opts.size() != info.size()) { return false; }
    for (size_t i = 0; i < info.size(); ++i) {
        int32_t expected = static_cast<int32_t>(info[i].type);
        for (const auto& c : opts[i]) {
            if (!skia_rs_graphite_precompile_rt_child_matches(
                        expected, c != nullptr, c ? static_cast<int32_t>(c->type()) : 0)) {
                return false;
            }
        }
    }
    return true;
}

template <typename Base>
class PrecompileRTEffectBase : public Base {
public:
    PrecompileRTEffectBase(sk_sp<SkRuntimeEffect> effect,
                           SkSpan<const PrecompileChildOptions> childOpts)
            : fEffect(std::move(effect)) {
        fChildOpts.reserve(childOpts.size());
        fSlotCombos.reserve(childOpts.size());
        for (PrecompileChildOptions c : childOpts) {
            fChildOpts.emplace_back(c.begin(), c.end());
            fSlotCombos.push_back(sum_combos<PrecompileBase>(fChildOpts.back()));
        }
        fTotalCombos = skia_rs_graphite_precompile_rt_total_child_combos(
                fSlotCombos.data(), fSlotCombos.size());
    }
protected:
    int numChildCombinations() const override { return fTotalCombos; }
    void addToKey(const KeyContext& kc, int desired) const override {
        SkSpan<const SkRuntimeEffect::Child> childInfo = fEffect->children();
        if (!RuntimeEffectBlock::BeginBlock(kc, {fEffect})) {
            RuntimeEffectBlock::AddNoOpEffect(kc, fEffect.get());
            return;
        }
        skia_private::STArray<16, int32_t> slots;
        slots.resize_back(fChildOpts.size());
        skia_rs_graphite_precompile_rt_decompose_slots(
                desired, fSlotCombos.data(), fSlotCombos.size(), slots.data());
        for (size_t i = 0; i < fChildOpts.size(); ++i) {
            auto [opt, childOpt] = select_option<PrecompileBase>(fChildOpts[i], slots[i]);
            KeyContext childCtx = kc.forRuntimeEffect(fEffect.get(), i);
            SkASSERT(skia_rs_graphite_precompile_rt_valid_as_child(
                    opt != nullptr, opt ? static_cast<int32_t>(opt->type()) : 0));
            if (opt) {
                opt->priv().addToKey(childCtx, childOpt);
            } else {
                switch (skia_rs_graphite_precompile_rt_child_noop(static_cast<int32_t>(childInfo[i].type))) {
                    case 0: SolidColorShaderBlock::AddBlock(childCtx, SK_PMColor4fTRANSPARENT); break;
                    case 1: kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput); break;
                    case 2: AddFixedBlendMode(childCtx, SkBlendMode::kSrcOver); break;
                    default: SkUNREACHABLE;
                }
            }
        }
        RuntimeEffectBlock::HandleIntrinsics(kc, fEffect.get());
        kc.paintParamsKeyBuilder()->endBlock();
    }
    sk_sp<SkRuntimeEffect> fEffect;
    std::vector<std::vector<sk_sp<PrecompileBase>>> fChildOpts;
    skia_private::TArray<int> fSlotCombos;
    int fTotalCombos;
};

class PrecompileRTShader final : public PrecompileRTEffectBase<PrecompileShader> {
    using PrecompileRTEffectBase::PrecompileRTEffectBase;
    bool isOpaque(int) const override { return SkRuntimeEffectPriv::AlwaysOpaque(fEffect.get()); }
};
class PrecompileRTColorFilter final : public PrecompileRTEffectBase<PrecompileColorFilter> {
    using PrecompileRTEffectBase::PrecompileRTEffectBase;
    bool isAlphaUnchanged(int) const override { return SkRuntimeEffectPriv::IsAlphaUnchanged(fEffect.get()); }
};
class PrecompileRTBlender final : public PrecompileRTEffectBase<PrecompileBlender> {
    using PrecompileRTEffectBase::PrecompileRTEffectBase;
};

} // anonymous namespace

sk_sp<PrecompileShader> PrecompileRuntimeEffects::MakePrecompileShader(
        sk_sp<SkRuntimeEffect> e, SkSpan<const PrecompileChildOptions> opts) {
    return (e && e->allowShader() && rt_children_valid(e.get(), opts))
                   ? sk_make_sp<PrecompileRTShader>(std::move(e), opts) : nullptr;
}
sk_sp<PrecompileColorFilter> PrecompileRuntimeEffects::MakePrecompileColorFilter(
        sk_sp<SkRuntimeEffect> e, SkSpan<const PrecompileChildOptions> opts) {
    return (e && e->allowColorFilter() && rt_children_valid(e.get(), opts))
                   ? sk_make_sp<PrecompileRTColorFilter>(std::move(e), opts) : nullptr;
}
sk_sp<PrecompileBlender> PrecompileRuntimeEffects::MakePrecompileBlender(
        sk_sp<SkRuntimeEffect> e, SkSpan<const PrecompileChildOptions> opts) {
    return (e && e->allowBlender() && rt_children_valid(e.get(), opts))
                   ? sk_make_sp<PrecompileRTBlender>(std::move(e), opts) : nullptr;
}

// ============================================================================
// PrecompileShader
// ============================================================================

PrecompileShader::~PrecompileShader() = default;

sk_sp<PrecompileShader> PrecompileShader::makeWithColorFilter(sk_sp<PrecompileColorFilter> cf) const {
    return cf ? PrecompileShaders::ColorFilter({{sk_ref_sp(this)}}, {{std::move(cf)}}) : sk_ref_sp(this);
}
sk_sp<PrecompileShader> PrecompileShader::makeWithWorkingColorSpace(
        sk_sp<SkColorSpace> inCS, sk_sp<SkColorSpace> outCS) const {
    return (inCS || outCS) ? PrecompileShaders::WorkingColorSpaceExplicit(
                                     {{sk_ref_sp(this)}}, {{{std::move(inCS), std::move(outCS)}}})
                           : sk_ref_sp(this);
}

namespace {

template <void (*AddBlockFn)(const KeyContext&)>
class StatelessShader final : public PrecompileShader {
    bool isOpaque(int) const override { return false; }
    void addToKey(const KeyContext& kc, int d) const override { SkASSERT(d == 0); AddBlockFn(kc); }
};
void add_empty_shader(const KeyContext& kc) { kc.paintParamsKeyBuilder()->addErrorBlock(); }
void add_perlin_shader(const KeyContext& kc) {
    static const PerlinNoiseShaderBlock::PerlinNoiseData kData(
            PerlinNoiseShaderBlock::Type::kFractalNoise, {0.f, 0.f}, 2, {1, 1});
    PerlinNoiseShaderBlock::AddBlock(kc, kData);
}

class PrecompileColorShader final : public PrecompileShader {
    int numIntrinsicCombinations() const override { return 2; }
    bool isConstant(int) const override { return true; }
    bool isOpaque(int d) const override { return skia_rs_graphite_precompile_color_shader_is_opaque(d); }
    void addToKey(const KeyContext& kc, int) const override {
        SolidColorShaderBlock::AddBlock(kc, SK_PMColor4fWHITE);
    }
};

class PrecompileBlendShader final : public PrecompileShader {
public:
    PrecompileBlendShader(PrecompileBlenderList&& blenders,
                          SkSpan<const sk_sp<PrecompileShader>> dsts,
                          SkSpan<const sk_sp<PrecompileShader>> srcs)
            : fBlenders(std::move(blenders)), fDsts(dsts.begin(), dsts.end())
            , fSrcs(srcs.begin(), srcs.end())
            , fNumDst(sum_combos<PrecompileShader>(fDsts))
            , fNumSrc(sum_combos<PrecompileShader>(fSrcs)) {}
private:
    int numChildCombinations() const override { return fBlenders.numCombinations() * fNumDst * fNumSrc; }
    bool isOpaque(int desired) const override {
        FfiTripleI32 d = skia_rs_graphite_precompile_decompose_blend_shader(desired, fNumDst, fNumSrc);
        auto [dst, dOpt] = select_option<PrecompileShader>(fDsts, d.a);
        auto [src, sOpt] = select_option<PrecompileShader>(fSrcs, d.b);
        auto [b, _] = fBlenders.selectOption(d.c);
        if (auto bm = b->priv().asBlendMode()) {
            return skia_rs_graphite_precompile_blend_shader_mode_is_opaque(
                    static_cast<int32_t>(*bm), src->priv().isOpaque(sOpt), dst->priv().isOpaque(dOpt));
        }
        return SkRuntimeEffectPriv::AlwaysOpaque(GetKnownRuntimeEffect(StableKey::kBlend));
    }
    void addToKey(const KeyContext& kc, int desired) const override {
        FfiTripleI32 d = skia_rs_graphite_precompile_decompose_blend_shader(desired, fNumDst, fNumSrc);
        auto [b, bOpt] = fBlenders.selectOption(d.c);
        auto bm = b->priv().asBlendMode();
        if (bm) { BlendComposeBlock::BeginBlock(kc); }
        else    { RuntimeEffectBlock::BeginBlock(kc, {sk_ref_sp(GetKnownRuntimeEffect(StableKey::kBlend))}); }
        AddToKey<PrecompileShader>(kc, fSrcs, d.b);
        AddToKey<PrecompileShader>(kc, fDsts, d.a);
        if (bm) { AddBlendMode(kc, *bm); } else { b->priv().addToKey(kc, bOpt); }
        kc.paintParamsKeyBuilder()->endBlock();
    }
    PrecompileBlenderList fBlenders;
    std::vector<sk_sp<PrecompileShader>> fDsts, fSrcs;
    int fNumDst, fNumSrc;
};

template <bool ForwardConstant, void (*BeginFn)(const KeyContext&)>
class SingleWrapShader final : public PrecompileShader {
public:
    explicit SingleWrapShader(SkSpan<const sk_sp<PrecompileShader>> s)
            : fShaders(s.begin(), s.end()), fNum(sum_combos<PrecompileShader>(fShaders)) {}
private:
    int numChildCombinations() const override { return fNum; }
    bool isConstant(int d) const override {
        if constexpr (ForwardConstant) {
            auto [c, opt] = select_option<PrecompileShader>(fShaders, d);
            return c->priv().isConstant(opt);
        }
        return false;
    }
    bool isOpaque(int d) const override {
        auto [c, opt] = select_option<PrecompileShader>(fShaders, d);
        return c->priv().isOpaque(opt);
    }
    void addToKey(const KeyContext& kc, int d) const override {
        BeginFn(kc);
        AddToKey<PrecompileShader>(kc, fShaders, d);
        kc.paintParamsKeyBuilder()->endBlock();
    }
    std::vector<sk_sp<PrecompileShader>> fShaders;
    int fNum;
};
void begin_coord_clamp(const KeyContext& kc) {
    CoordClampShaderBlock::BeginBlock(kc, CoordClampShaderBlock::CoordClampData({0,0,256,256}));
}
void begin_ctm_lm(const KeyContext& kc) {
    LocalMatrixShaderBlock::BeginBlock(kc, LocalMatrixShaderBlock::LMShaderData(SkMatrix::I()));
}

} // anonymous namespace

sk_sp<PrecompileShader> PrecompileShaders::Empty() {
    return sk_make_sp<StatelessShader<add_empty_shader>>();
}
sk_sp<PrecompileShader> PrecompileShaders::Color() { return sk_make_sp<PrecompileColorShader>(); }
sk_sp<PrecompileShader> PrecompileShaders::Color(sk_sp<SkColorSpace>) {
    return sk_make_sp<PrecompileColorShader>();
}
sk_sp<PrecompileShader> PrecompileShaders::Blend(SkSpan<const sk_sp<PrecompileBlender>> b,
                                                 SkSpan<const sk_sp<PrecompileShader>> d,
                                                 SkSpan<const sk_sp<PrecompileShader>> s) {
    return sk_make_sp<PrecompileBlendShader>(PrecompileBlenderList(b), d, s);
}
sk_sp<PrecompileShader> PrecompileShaders::Blend(SkSpan<const SkBlendMode> bm,
                                                 SkSpan<const sk_sp<PrecompileShader>> d,
                                                 SkSpan<const sk_sp<PrecompileShader>> s) {
    return sk_make_sp<PrecompileBlendShader>(PrecompileBlenderList(bm), d, s);
}
sk_sp<PrecompileShader> PrecompileShaders::CoordClamp(SkSpan<const sk_sp<PrecompileShader>> in) {
    return sk_make_sp<SingleWrapShader<false, begin_coord_clamp>>(in);
}
sk_sp<PrecompileShader> PrecompileShadersPriv::CTM(SkSpan<const sk_sp<PrecompileShader>> in) {
    return sk_make_sp<SingleWrapShader<true, begin_ctm_lm>>(in);
}
sk_sp<PrecompileShader> PrecompileShaders::MakeFractalNoise() {
    return sk_make_sp<StatelessShader<add_perlin_shader>>();
}
sk_sp<PrecompileShader> PrecompileShaders::MakeTurbulence() {
    return sk_make_sp<StatelessShader<add_perlin_shader>>();
}

// ============================================================================
// PrecompileImageShader & PrecompileYUVImageShader
// ============================================================================

PrecompileImageShader::PrecompileImageShader(SkEnumBitMask<ImageShaderFlags> flags,
                                             SkSpan<const SkColorInfo> colorInfos,
                                             SkSpan<const SkTileMode> tileModes, bool raw)
        : fNumExtraSamplingTilingCombos(skia_rs_graphite_precompile_image_extra_combos(flags.value()))
        , fColorInfos([&]() -> std::vector<SkColorInfo> {
            switch (skia_rs_graphite_precompile_image_default_color_infos(
                    !colorInfos.empty(), raw, flags.value())) {
                case 0: return {colorInfos.begin(), colorInfos.end()};
                case 1: return RawImageDefaultColorInfos();
                case 2: return DefaultColorInfos();
                case 3: return NonAlphaOnlyDefaultColorInfos();
                default: SkUNREACHABLE;
            }
        }())
        , fTileModes(tileModes.begin(), tileModes.end())
        , fUseDstColorInfo(!colorInfos.empty())
        , fRaw(raw) {}

void PrecompileImageShader::setImmutableSamplerInfo(const ImmutableSamplerInfo& info) {
    fImmutableSamplerInfo = info;
}
bool PrecompileImageShader::isOpaque(int desired) const {
    return fColorInfos[skia_rs_graphite_precompile_image_color_info_index(
            desired, static_cast<int32_t>(fTileModes.size()), fNumExtraSamplingTilingCombos)].isOpaque();
}
int PrecompileImageShader::numIntrinsicCombinations() const {
    return skia_rs_graphite_precompile_image_num_intrinsic(
            static_cast<int32_t>(fColorInfos.size()), static_cast<int32_t>(fTileModes.size()),
            fNumExtraSamplingTilingCombos);
}
void PrecompileImageShader::addToKey(const KeyContext& kc, int desired) const {
    skia_private::STArray<8, int32_t> rawTM;
    for (SkTileMode tm : fTileModes) { rawTM.push_back(static_cast<int32_t>(tm)); }
    ImageShaderComboParamsFfi p = skia_rs_graphite_precompile_decompose_image_shader(
            desired, rawTM.data(), rawTM.size(), fNumExtraSamplingTilingCombos);
    const SkTileMode tm = static_cast<SkTileMode>(p.tile_mode);
    const ImageShaderBlock::ImageData imgData(
            p.cubic_sampled ? SkSamplingOptions(SkCubicResampler::Mitchell())
                            : SkSamplingOptions(SkFilterMode::kLinear),
            tm, tm, p.hw_tiled ? SkISize::Make(1, 1) : SkISize::Make(2, 2),
            SkRect::MakeWH(1.f, 1.f), fImmutableSamplerInfo);
    const SkColorInfo& ci = fColorInfos[p.color_info_index];
    const bool alphaOnly = SkColorTypeIsAlphaOnly(ci.colorType());
    TextureFormat fmt = TextureInfoPriv::ViewFormat(kc.caps()->getDefaultSampledTextureInfo(
            ci.colorType(), Mipmapped::kNo, Protected::kNo, Renderable::kNo));
    ColorSpaceTransformBlock::ColorSpaceTransformData csData(ReadSwizzleForColorType(ci.colorType(), fmt));
    csData.fIsAlphaOnly = alphaOnly;
    if (!fRaw) {
        const SkColorSpace* dstCS = fUseDstColorInfo ? kc.dstColorInfo().colorSpace() : sk_srgb_singleton();
        SkAlphaType dstAT = fUseDstColorInfo ? kc.dstColorInfo().alphaType() : ci.alphaType();
        csData.fSteps = SkColorSpaceXformSteps(ci.colorSpace(), ci.alphaType(), dstCS, dstAT);
        if (alphaOnly && !(kc.flags() & KeyGenFlags::kDisableAlphaOnlyImageColorization)) {
            Blend(kc, [&]() { AddFixedBlendMode(kc, SkBlendMode::kDstIn); },
                  [&]() { Compose(kc, [&]() { ImageShaderBlock::AddBlock(kc, imgData); },
                                      [&]() { ColorSpaceTransformBlock::AddBlock(kc, csData); }); },
                  [&]() { RGBPaintColorBlock::AddBlock(kc); });
            return;
        }
    }
    Compose(kc, [&]() { ImageShaderBlock::AddBlock(kc, imgData); },
                [&]() { ColorSpaceTransformBlock::AddBlock(kc, csData); });
}

sk_sp<PrecompileShader> PrecompileShaders::Image(ImageShaderFlags flags,
                                                 SkSpan<const SkColorInfo> cis,
                                                 SkSpan<const SkTileMode> tms) {
    return LocalMatrix({{sk_make_sp<PrecompileImageShader>(flags, cis, tms, false)}});
}
sk_sp<PrecompileShader> PrecompileShaders::Image(SkSpan<const SkColorInfo> cis,
                                                 SkSpan<const SkTileMode> tms) {
    return Image(ImageShaderFlags::kAll, cis, tms);
}
sk_sp<PrecompileShader> PrecompileShaders::RawImage(ImageShaderFlags flags,
                                                    SkSpan<const SkColorInfo> cis,
                                                    SkSpan<const SkTileMode> tms) {
    auto nf = static_cast<ImageShaderFlags>(
            skia_rs_graphite_precompile_raw_image_flags(static_cast<uint16_t>(flags)));
    return LocalMatrix({{sk_make_sp<PrecompileImageShader>(nf, cis, tms, true)}});
}

class PrecompileYUVImageShader final : public PrecompileShader {
public:
    PrecompileYUVImageShader(SkEnumBitMask<YUVImageShaderFlags> flags, SkSpan<const SkColorInfo> cis)
            : fColorInfos(!cis.empty() ? std::vector<SkColorInfo>(cis.begin(), cis.end())
                                       : PrecompileImageShader::NonAlphaOnlyDefaultColorInfos())
            , fUseDstCS(!cis.empty())
            , fNumModes(static_cast<int>(
                      skia_rs_graphite_precompile_setup_yuv_tiling_modes(flags.value(), fModes))) {}
private:
    int numIntrinsicCombinations() const override { return fNumModes * static_cast<int>(fColorInfos.size()); }
    bool isOpaque(int desired) const override {
        return fColorInfos[skia_rs_graphite_precompile_decompose_yuv_shader(
                desired, fModes, fNumModes).color_info_index].isOpaque();
    }
    void addToKey(const KeyContext& kc, int desired) const override {
        YuvShaderComboParamsFfi p = skia_rs_graphite_precompile_decompose_yuv_shader(
                desired, fModes, fNumModes);
        YUVImageShaderBlock::ImageData imgData(
                p.cubic_sampled ? SkSamplingOptions(SkCubicResampler::Mitchell()) : SkSamplingOptions(),
                SkTileMode::kClamp, static_cast<SkTileMode>(p.tile_mode_y), {1, 1},
                p.empty_subset ? SkRect::MakeEmpty() : SkRect::MakeWH(1, 1));
        constexpr SkV4 kR{1,0,0,0};
        imgData.fChannelSelect[0] = imgData.fChannelSelect[1] = imgData.fChannelSelect[3] = kR;
        imgData.fChannelSelect[2] = p.force_channel2_swizzle ? SkV4{0,1,0,0} : kR;
        imgData.fYUVtoRGBMatrix.setAll(1,0,0, 0,1,0, 0,0,0);
        imgData.fYUVtoRGBTranslate = {0,0,0};
        const SkColorInfo& ci = fColorInfos[p.color_info_index];
        TextureFormat fmt = TextureInfoPriv::ViewFormat(kc.caps()->getDefaultSampledTextureInfo(
                ci.colorType(), Mipmapped::kNo, Protected::kNo, Renderable::kNo));
        ColorSpaceTransformBlock::ColorSpaceTransformData csData(ReadSwizzleForColorType(ci.colorType(), fmt));
        csData.fSteps = SkColorSpaceXformSteps(
                ci.colorSpace(), ci.alphaType(),
                fUseDstCS ? kc.dstColorInfo().colorSpace() : sk_srgb_singleton(), ci.alphaType());
        Compose(kc, [&]() { YUVImageShaderBlock::AddBlock(kc, imgData); },
                    [&]() { ColorSpaceTransformBlock::AddBlock(kc, csData); });
    }
    const std::vector<SkColorInfo> fColorInfos;
    const bool fUseDstCS;
    int fNumModes;
    int32_t fModes[4];
};

sk_sp<PrecompileShader> PrecompileShaders::YUVImage(YUVImageShaderFlags flags,
                                                    SkSpan<const SkColorInfo> cis) {
    return LocalMatrix({{sk_make_sp<PrecompileYUVImageShader>(flags, cis)}});
}

// ============================================================================
// PrecompileGradientShader, LocalMatrix, ColorFilter, WorkingColorSpace
// ============================================================================

class PrecompileGradientShader final : public PrecompileShader {
public:
    PrecompileGradientShader(SkShaderBase::GradientType type,
                             SkEnumBitMask<GradientShaderFlags> flags,
                             const SkGradient::Interpolation& interp)
            : fType(type), fInterp(interp)
            , fNumStops(static_cast<int>(
                      skia_rs_graphite_precompile_setup_gradient_stops(flags.value(), fStops))) {}
private:
    int numIntrinsicCombinations() const override {
        return skia_rs_graphite_precompile_gradient_num_intrinsic(fNumStops);
    }
    bool isOpaque(int d) const override {
        return skia_rs_graphite_precompile_gradient_is_opaque(d, fNumStops);
    }
    void addToKey(const KeyContext& kc, int d) const override {
        int sc = skia_rs_graphite_precompile_gradient_stop_count(d, fStops, fNumStops);
        GradientShaderBlocks::GradientData gd(fType, sc, kc.caps()->storageBufferSupport());
        constexpr SkPoint pts[2] = {{0,0}, {1,0}};
        constexpr SkColor4f cols[2] = {SkColors::kBlack, SkColors::kWhite};
        constexpr float pos[2] = {0, 1};
        SkLinearGradient sh(pts, {{cols, pos, SkTileMode::kClamp, nullptr}, fInterp});
        SkColor4fXformer xf(&sh, kc.dstColorInfo().colorSpace());
        const SkColorSpace* dstCS = kc.dstColorInfo().colorSpace() ? kc.dstColorInfo().colorSpace()
                                                                   : sk_srgb_singleton();
        ColorSpaceTransformBlock::ColorSpaceTransformData csData(
                xf.fIntermediateColorSpace.get(), kPremul_SkAlphaType, dstCS, kPremul_SkAlphaType);
        Compose(kc, [&]() { GradientShaderBlocks::AddBlock(kc, gd); },
                    [&]() { ColorSpaceTransformBlock::AddBlock(kc, csData); });
    }
    const SkShaderBase::GradientType fType;
    const SkGradient::Interpolation fInterp;
    int fNumStops;
    int32_t fStops[3];
};

sk_sp<PrecompileShader> PrecompileShaders::LinearGradient(
        GradientShaderFlags f, SkGradient::Interpolation i) {
    return LocalMatrix({{sk_make_sp<PrecompileGradientShader>(SkShaderBase::GradientType::kLinear, f, i)}});
}
sk_sp<PrecompileShader> PrecompileShaders::RadialGradient(
        GradientShaderFlags f, SkGradient::Interpolation i) {
    return LocalMatrix({{sk_make_sp<PrecompileGradientShader>(SkShaderBase::GradientType::kRadial, f, i)}});
}
sk_sp<PrecompileShader> PrecompileShaders::SweepGradient(
        GradientShaderFlags f, SkGradient::Interpolation i) {
    return LocalMatrix({{sk_make_sp<PrecompileGradientShader>(SkShaderBase::GradientType::kSweep, f, i)}});
}
sk_sp<PrecompileShader> PrecompileShaders::TwoPointConicalGradient(
        GradientShaderFlags f, SkGradient::Interpolation i) {
    return LocalMatrix({{sk_make_sp<PrecompileGradientShader>(SkShaderBase::GradientType::kConical, f, i)}});
}
sk_sp<PrecompileShader> PrecompileShaders::Picture() {
    return PrecompileShadersPriv::LocalMatrixBothVariants({{Image()}});
}
sk_sp<PrecompileShader> PrecompileShadersPriv::Picture(bool withLM) {
    auto s = PrecompileShaders::Image();
    return withLM ? PrecompileShaders::LocalMatrix({{std::move(s)}}) : s;
}

class PrecompileLocalMatrixShader final : public PrecompileShader {
public:
    enum class Flags { kNone = 0b00, kIsPerspective = 0b01, kIncludeWithOutVariant = 0b10 };
    PrecompileLocalMatrixShader(SkSpan<const sk_sp<PrecompileShader>> wrapped,
                                SkEnumBitMask<Flags> flags = Flags::kNone)
            : fWrapped(wrapped.begin(), wrapped.end())
            , fNum(sum_combos<PrecompileShader>(fWrapped)), fFlags(flags) {}
    SkSpan<const sk_sp<PrecompileShader>> getWrapped() const { return fWrapped; }
    SkEnumBitMask<Flags> getFlags() const { return fFlags; }
private:
    bool isALocalMatrixShader() const override { return true; }
    int numIntrinsicCombinations() const override {
        return skia_rs_graphite_precompile_lm_num_intrinsic(static_cast<uint32_t>(fFlags.value()));
    }
    int numChildCombinations() const override { return fNum; }
    bool isConstant(int d) const override {
        auto [w, opt] = select_option<PrecompileShader>(
                fWrapped, skia_rs_graphite_precompile_decompose_lm(d, fFlags.value()).wrapped);
        return w->priv().isConstant(opt);
    }
    bool isOpaque(int d) const override {
        auto [w, opt] = select_option<PrecompileShader>(
                fWrapped, skia_rs_graphite_precompile_decompose_lm(d, fFlags.value()).wrapped);
        return w->priv().isOpaque(opt);
    }
    void addToKey(const KeyContext& kc, int d) const override {
        FfiLmDecomp lm = skia_rs_graphite_precompile_decompose_lm(d, fFlags.value());
        if (lm.with_lm) {
            SkMatrix m = SkMatrix::I();
            if (fFlags & Flags::kIsPerspective) { m.setPerspX(0.1f); }
            LocalMatrixShaderBlock::BeginBlock(kc, m);
        }
        AddToKey<PrecompileShader>(kc, fWrapped, lm.wrapped);
        if (lm.with_lm) { kc.paintParamsKeyBuilder()->endBlock(); }
    }
    std::vector<sk_sp<PrecompileShader>> fWrapped;
    int fNum;
    SkEnumBitMask<Flags> fFlags;
};

sk_sp<PrecompileShader> PrecompileShaders::LocalMatrix(
        SkSpan<const sk_sp<PrecompileShader>> w, bool isPersp) {
    return sk_make_sp<PrecompileLocalMatrixShader>(
            w, isPersp ? PrecompileLocalMatrixShader::Flags::kIsPerspective
                       : PrecompileLocalMatrixShader::Flags::kNone);
}
sk_sp<PrecompileShader> PrecompileShadersPriv::LocalMatrixBothVariants(
        SkSpan<const sk_sp<PrecompileShader>> w) {
    return sk_make_sp<PrecompileLocalMatrixShader>(
            w, PrecompileLocalMatrixShader::Flags::kIncludeWithOutVariant);
}
sk_sp<PrecompileShader> PrecompileShader::makeWithLocalMatrix(bool isPersp) const {
    if (this->priv().isALocalMatrixShader()) {
        auto* lm = static_cast<const PrecompileLocalMatrixShader*>(this);
        uint32_t nf = 0;
        if (skia_rs_graphite_precompile_collapse_lm_flags(lm->getFlags().value(), isPersp, &nf)) {
            return sk_make_sp<PrecompileLocalMatrixShader>(
                    lm->getWrapped(), static_cast<PrecompileLocalMatrixShader::Flags>(nf));
        }
        return sk_ref_sp(this);
    }
    return PrecompileShaders::LocalMatrix({{sk_ref_sp(this)}}, isPersp);
}

class PrecompileColorFilterShader final : public PrecompileShader {
public:
    PrecompileColorFilterShader(SkSpan<const sk_sp<PrecompileShader>> s,
                                SkSpan<const sk_sp<PrecompileColorFilter>> cf)
            : fShaders(s.begin(), s.end()), fCFs(cf.begin(), cf.end())
            , fNumS(sum_combos<PrecompileShader>(fShaders))
            , fNumCF(sum_combos<PrecompileColorFilter>(fCFs)) {}
private:
    int numChildCombinations() const override { return fNumS * fNumCF; }
    bool isOpaque(int desired) const override {
        FfiPairI32 p = skia_rs_graphite_precompile_decompose_cf_shader(desired, fNumS);
        auto [s, sOpt] = select_option<PrecompileShader>(fShaders, p.a);
        auto [cf, cfOpt] = select_option<PrecompileColorFilter>(fCFs, p.b);
        return s->priv().isOpaque(sOpt) && cf->priv().isAlphaUnchanged(cfOpt);
    }
    void addToKey(const KeyContext& kc, int desired) const override {
        FfiPairI32 p = skia_rs_graphite_precompile_decompose_cf_shader(desired, fNumS);
        Compose(kc, [&]() { AddToKey<PrecompileShader>(kc, fShaders, p.a); },
                    [&]() { AddToKey<PrecompileColorFilter>(kc, fCFs, p.b); });
    }
    std::vector<sk_sp<PrecompileShader>> fShaders;
    std::vector<sk_sp<PrecompileColorFilter>> fCFs;
    int fNumS, fNumCF;
};

sk_sp<PrecompileShader> PrecompileShaders::ColorFilter(
        SkSpan<const sk_sp<PrecompileShader>> s, SkSpan<const sk_sp<PrecompileColorFilter>> cf) {
    return sk_make_sp<PrecompileColorFilterShader>(s, cf);
}

class PrecompileWorkingColorSpaceShader final : public PrecompileShader {
public:
    PrecompileWorkingColorSpaceShader(
            SkSpan<const sk_sp<PrecompileShader>> s,
            SkSpan<const std::pair<sk_sp<SkColorSpace>, sk_sp<SkColorSpace>>> cs)
            : fShaders(s.begin(), s.end()), fCS(cs.begin(), cs.end())
            , fNumS(sum_combos<PrecompileShader>(fShaders)) {
        if (fCS.empty()) { fCS.push_back({nullptr, nullptr}); }
    }
    PrecompileWorkingColorSpaceShader(SkSpan<const sk_sp<PrecompileShader>> s,
                                      SkSpan<const sk_sp<SkColorSpace>> inCS,
                                      SkSpan<const sk_sp<SkColorSpace>> outCS)
            : fShaders(s.begin(), s.end()), fNumS(sum_combos<PrecompileShader>(fShaders)) {
        static const sk_sp<SkColorSpace> kNull;
        if (inCS.empty()) { inCS = {&kNull, 1}; }
        if (outCS.empty()) { outCS = {&kNull, 1}; }
        fCS.reserve(inCS.size() * outCS.size());
        for (const auto& i : inCS) { for (const auto& o : outCS) { fCS.push_back({i, o}); } }
    }
private:
    int numChildCombinations() const override { return fNumS * static_cast<int>(fCS.size()); }
    bool isOpaque(int desired) const override {
        FfiPairI32 p = skia_rs_graphite_precompile_decompose_wcs_shader(desired, fNumS);
        auto [c, opt] = select_option<PrecompileShader>(fShaders, p.a);
        return c->priv().isOpaque(opt);
    }
    void addToKey(const KeyContext& kc, int desired) const override {
        FfiPairI32 p = skia_rs_graphite_precompile_decompose_wcs_shader(desired, fNumS);
        if (!fCS[p.b].first && !fCS[p.b].second) {
            AddToKey<PrecompileShader>(kc, fShaders, p.a);
            return;
        }
        const SkColorInfo& dstInfo = kc.dstColorInfo();
        const SkAlphaType dstAT = dstInfo.alphaType();
        sk_sp<SkColorSpace> dstCS = dstInfo.refColorSpace() ? dstInfo.refColorSpace() : SkColorSpace::MakeSRGB();
        sk_sp<SkColorSpace> inCS = fCS[p.b].first ? fCS[p.b].first : dstCS;
        sk_sp<SkColorSpace> outCS = fCS[p.b].second ? fCS[p.b].second : inCS;
        KeyContext csCtx{kc, KeyGenFlags::kSpecializeColorSpaceXform};
        KeyContext workCtx = csCtx.withColorInfo({dstInfo.colorType(), dstAT, inCS});
        Compose(csCtx, [&]() { AddToKey<PrecompileShader>(workCtx, fShaders, p.a); },
                       [&]() { ColorSpaceTransformBlock::AddBlock(
                               csCtx, {outCS.get(), dstAT, dstCS.get(), dstAT}); });
    }
    std::vector<sk_sp<PrecompileShader>> fShaders;
    std::vector<std::pair<sk_sp<SkColorSpace>, sk_sp<SkColorSpace>>> fCS;
    int fNumS;
};

sk_sp<PrecompileShader> PrecompileShaders::WorkingColorSpace(
        SkSpan<const sk_sp<PrecompileShader>> s, SkSpan<const sk_sp<SkColorSpace>> in,
        SkSpan<const sk_sp<SkColorSpace>> out) {
    return sk_make_sp<PrecompileWorkingColorSpaceShader>(s, in, out);
}
sk_sp<PrecompileShader> PrecompileShaders::WorkingColorSpaceExplicit(
        SkSpan<const sk_sp<PrecompileShader>> s,
        SkSpan<const std::pair<sk_sp<SkColorSpace>, sk_sp<SkColorSpace>>> io) {
    return sk_make_sp<PrecompileWorkingColorSpaceShader>(s, io);
}

// ============================================================================
// Private ImageFilter-backing PrecompileShaders
// ============================================================================

namespace {

class PrecompileBlurShader final : public PrecompileShader {
public:
    explicit PrecompileBlurShader(sk_sp<PrecompileShader> w)
            : fW(std::move(w)), fNum(fW->priv().numCombinations()) {}
private:
    int numIntrinsicCombinations() const override { return 12; }
    int numChildCombinations() const override { return fNum; }
    bool isOpaque(int) const override {
        return SkRuntimeEffectPriv::AlwaysOpaque(GetKnownRuntimeEffect(StableKey::k1DBlur4));
    }
    void addToKey(const KeyContext& kc, int d) const override {
        FfiBlurDecomp b = skia_rs_graphite_precompile_decompose_blur_shader(d);
        const SkRuntimeEffect* e = GetKnownRuntimeEffect(static_cast<StableKey>(b.stable_key));
        RuntimeEffectBlock::BeginBlock(kc, {sk_ref_sp(e)});
        fW->priv().addToKey(kc.forRuntimeEffect(e, 0), b.wrapped);
        kc.paintParamsKeyBuilder()->endBlock();
    }
    sk_sp<PrecompileShader> fW;
    int fNum;
};

class PrecompileMatrixConvolutionShader final : public PrecompileShader {
public:
    explicit PrecompileMatrixConvolutionShader(sk_sp<PrecompileShader> w)
            : fW(std::move(w)), fRaw(PrecompileShaders::RawImage())
            , fNumW(fW->priv().numCombinations()), fNumRaw(fRaw->priv().numCombinations()) {}
private:
    int numIntrinsicCombinations() const override {
        return skia_rs_graphite_precompile_mc_num_intrinsic(fNumRaw);
    }
    int numChildCombinations() const override { return fNumW; }
    bool isOpaque(int) const override {
        return SkRuntimeEffectPriv::AlwaysOpaque(GetKnownRuntimeEffect(StableKey::kMatrixConvUniforms));
    }
    void addToKey(const KeyContext& kc, int d) const override {
        MatrixConvComboParamsFfi p = skia_rs_graphite_precompile_decompose_mc_shader(d, fNumW);
        const SkRuntimeEffect* e = GetKnownRuntimeEffect(static_cast<StableKey>(p.stable_key));
        RuntimeEffectBlock::BeginBlock(kc, {sk_ref_sp(e)});
        fW->priv().addToKey(kc.forRuntimeEffect(e, 0), p.wrapped_combo);
        if (p.uses_texture) { fRaw->priv().addToKey(kc.forRuntimeEffect(e, 1), p.texture_combo); }
        kc.paintParamsKeyBuilder()->endBlock();
    }
    sk_sp<PrecompileShader> fW, fRaw;
    int fNumW, fNumRaw;
};

class PrecompileKnownEffect1Shader final : public PrecompileShader {
public:
    PrecompileKnownEffect1Shader(sk_sp<PrecompileShader> w, StableKey outer,
                                 std::optional<StableKey> inner = std::nullopt)
            : fW(std::move(w)), fNum(fW->priv().numCombinations()), fOuter(outer), fInner(inner) {}
private:
    int numChildCombinations() const override { return fNum; }
    bool isOpaque(int) const override {
        return SkRuntimeEffectPriv::AlwaysOpaque(GetKnownRuntimeEffect(fOuter));
    }
    void addToKey(const KeyContext& kc, int d) const override {
        const SkRuntimeEffect* o = GetKnownRuntimeEffect(fOuter);
        RuntimeEffectBlock::BeginBlock(kc, {sk_ref_sp(o)});
        KeyContext childCtx = kc.forRuntimeEffect(o, 0);
        if (fInner) {
            const SkRuntimeEffect* in = GetKnownRuntimeEffect(*fInner);
            RuntimeEffectBlock::BeginBlock(childCtx, {sk_ref_sp(in)});
            fW->priv().addToKey(childCtx.forRuntimeEffect(in, 0), d);
            kc.paintParamsKeyBuilder()->endBlock();
        } else {
            fW->priv().addToKey(childCtx, d);
        }
        kc.paintParamsKeyBuilder()->endBlock();
    }
    sk_sp<PrecompileShader> fW;
    int fNum;
    StableKey fOuter;
    std::optional<StableKey> fInner;
};

class PrecompileDisplacementShader final : public PrecompileShader {
public:
    PrecompileDisplacementShader(sk_sp<PrecompileShader> disp, sk_sp<PrecompileShader> col)
            : fDisp(std::move(disp)), fCol(std::move(col))
            , fNumD(fDisp->priv().numCombinations()), fNumC(fCol->priv().numCombinations()) {}
private:
    int numChildCombinations() const override { return fNumD * fNumC; }
    bool isOpaque(int) const override {
        return SkRuntimeEffectPriv::AlwaysOpaque(GetKnownRuntimeEffect(StableKey::kDisplacement));
    }
    void addToKey(const KeyContext& kc, int desired) const override {
        FfiPairI32 p = skia_rs_graphite_precompile_decompose_disp_shader(desired, fNumD);
        const SkRuntimeEffect* e = GetKnownRuntimeEffect(StableKey::kDisplacement);
        RuntimeEffectBlock::BeginBlock(kc, {sk_ref_sp(e)});
        fDisp->priv().addToKey(kc.forRuntimeEffect(e, 0), p.a);
        fCol->priv().addToKey(kc.forRuntimeEffect(e, 1), p.b);
        kc.paintParamsKeyBuilder()->endBlock();
    }
    sk_sp<PrecompileShader> fDisp, fCol;
    int fNumD, fNumC;
};

} // anonymous namespace

sk_sp<PrecompileShader> PrecompileShadersPriv::Blur(sk_sp<PrecompileShader> w) {
    return sk_make_sp<PrecompileBlurShader>(std::move(w));
}
sk_sp<PrecompileShader> PrecompileShadersPriv::MatrixConvolution(sk_sp<PrecompileShader> w) {
    return sk_make_sp<PrecompileMatrixConvolutionShader>(std::move(w));
}
sk_sp<PrecompileShader> PrecompileShadersPriv::LinearMorphology(sk_sp<PrecompileShader> w) {
    return sk_make_sp<PrecompileKnownEffect1Shader>(std::move(w), StableKey::kLinearMorphology);
}
sk_sp<PrecompileShader> PrecompileShadersPriv::SparseMorphology(sk_sp<PrecompileShader> w) {
    return sk_make_sp<PrecompileKnownEffect1Shader>(std::move(w), StableKey::kSparseMorphology);
}
sk_sp<PrecompileShader> PrecompileShadersPriv::Displacement(sk_sp<PrecompileShader> d,
                                                            sk_sp<PrecompileShader> c) {
    return sk_make_sp<PrecompileDisplacementShader>(std::move(d), std::move(c));
}
sk_sp<PrecompileShader> PrecompileShadersPriv::Lighting(sk_sp<PrecompileShader> w) {
    return sk_make_sp<PrecompileKnownEffect1Shader>(
            std::move(w), StableKey::kLighting, StableKey::kNormal);
}

} // namespace skgpu::graphite
