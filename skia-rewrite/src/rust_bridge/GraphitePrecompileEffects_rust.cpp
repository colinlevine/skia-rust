/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.21 C++/Rust FFI bridge replacing 6 C++ files:
//   src/gpu/graphite/precompile/PrecompileBlender.cpp
//   src/gpu/graphite/precompile/PrecompileColorFilter.cpp
//   src/gpu/graphite/precompile/PrecompileImageFilter.cpp
//   src/gpu/graphite/precompile/PrecompileMaskFilter.cpp
//   src/gpu/graphite/precompile/PrecompileRuntimeEffect.cpp
//   src/gpu/graphite/precompile/PrecompileShader.cpp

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

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kBlender) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kColorFilter) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kImageFilter) == 2);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kMaskFilter) == 3);
static_assert(static_cast<int32_t>(skgpu::graphite::PrecompileBase::Type::kShader) == 4);

static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kShader) == 0);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kColorFilter) == 1);
static_assert(static_cast<int32_t>(SkRuntimeEffect::ChildType::kBlender) == 2);

static_assert(static_cast<int32_t>(SkTileMode::kClamp) == 0);
static_assert(static_cast<int32_t>(SkTileMode::kRepeat) == 1);
static_assert(static_cast<int32_t>(SkTileMode::kMirror) == 2);
static_assert(static_cast<int32_t>(SkTileMode::kDecal) == 3);

static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::ImageShaderFlags::kCubicSampling) == (1 << 1));
static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::ImageShaderFlags::kIncludeAlphaOnly) == (1 << 2));

static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::YUVImageShaderFlags::kHardwareSamplingNoSwizzle) == (1 << 1));
static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::YUVImageShaderFlags::kHardwareSampling) == (1 << 2));
static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::YUVImageShaderFlags::kShaderBasedSampling) == (1 << 3));
static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::YUVImageShaderFlags::kCubicSampling) == (1 << 4));

static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::GradientShaderFlags::kSmall) == (1 << 1));
static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::GradientShaderFlags::kMedium) == (1 << 2));
static_assert(static_cast<uint16_t>(skgpu::graphite::PrecompileShaders::GradientShaderFlags::kLarge) == (1 << 3));

static_assert(skgpu::graphite::GradientShaderBlocks::GradientData::kNumInternalStorageStops == 8);

namespace {

struct BlenderInputDescFfi {
    bool is_null;
    bool has_blend_mode;
    int32_t blend_mode;
    int32_t num_combinations;
};

struct BlurMaskStageFfi {
    int32_t kind;
    uint16_t draw_types;
    bool with_primitive_blender;
    int32_t coverage;
    int32_t blend_mode;
};

struct ImageShaderComboParamsFfi {
    int32_t color_info_index;
    int32_t tile_mode;
    bool hw_tiled;
    bool cubic_sampled;
};

struct YuvShaderComboParamsFfi {
    int32_t tiling_mode;
    int32_t color_info_index;
    bool cubic_sampled;
    int32_t tile_mode_y;
    bool empty_subset;
    bool force_channel2_swizzle;
};

struct MatrixConvComboParamsFfi {
    uint32_t stable_key;
    int32_t wrapped_combo;
    int32_t texture_combo;
    bool uses_texture;
};

extern "C" {
bool skia_rs_graphite_precompile_select_option_index(const int32_t* counts_ptr,
                                                     size_t counts_len,
                                                     int32_t desired_option,
                                                     size_t* out_index,
                                                     int32_t* out_child_combo);
int32_t skia_rs_graphite_precompile_sum_option_combos(const int32_t* counts_ptr, size_t counts_len);

// Blender
void skia_rs_graphite_precompile_blender_list_from_blenders(const BlenderInputDescFfi* inputs_ptr,
                                                            size_t inputs_len,
                                                            bool* out_has_pd,
                                                            bool* out_has_hslc,
                                                            size_t* out_fixed_indices,
                                                            size_t* out_fixed_len,
                                                            int32_t* out_num_combos);
void skia_rs_graphite_precompile_blender_list_from_modes(const int32_t* modes_ptr,
                                                         size_t modes_len,
                                                         bool* out_has_pd,
                                                         bool* out_has_hslc,
                                                         size_t* out_fixed_indices,
                                                         size_t* out_fixed_len,
                                                         int32_t* out_num_combos);
bool skia_rs_graphite_precompile_blender_list_select(bool has_pd,
                                                     bool has_hslc,
                                                     const int32_t* fixed_combos_ptr,
                                                     size_t fixed_len,
                                                     int32_t desired_combination,
                                                     int32_t* out_kind,
                                                     size_t* out_fixed_index,
                                                     int32_t* out_child_combo);
size_t skia_rs_graphite_precompile_all_blend_modes(int32_t* out_modes);

// ColorFilter
bool skia_rs_graphite_precompile_cf_is_empty(const bool* non_null_flags, size_t len);
void skia_rs_graphite_precompile_decompose_compose_cf(int32_t desired,
                                                      int32_t num_outer,
                                                      int32_t num_inner,
                                                      int32_t* out_inner,
                                                      int32_t* out_outer);
int32_t skia_rs_graphite_precompile_decide_compose_cf_action(bool has_inner, bool has_outer);
bool skia_rs_graphite_precompile_blend_cf_is_alpha_unchanged(int32_t blend_mode);
bool skia_rs_graphite_precompile_matrix_cf_is_alpha_unchanged(int32_t desired);
void skia_rs_graphite_precompile_decompose_cs_xform_cf(int32_t desired,
                                                       int32_t num_src,
                                                       int32_t* out_src,
                                                       int32_t* out_dst);

// ImageFilter
int32_t skia_rs_graphite_precompile_simplify_blend_if(bool has_blender,
                                                      bool has_blend_mode,
                                                      int32_t blend_mode);
int32_t skia_rs_graphite_precompile_decide_cf_if(bool has_cf,
                                                 bool has_input,
                                                 bool input_is_cf_node);
bool skia_rs_graphite_precompile_if_can_as_cf(bool has_cf_node, bool has_input_0);

// MaskFilter
size_t skia_rs_graphite_precompile_blur_mask_stages(BlurMaskStageFfi* out_stages);

// RuntimeEffect
bool skia_rs_graphite_precompile_rt_child_matches(int32_t expected_child_type,
                                                  bool has_opt,
                                                  int32_t actual_base_type);
bool skia_rs_graphite_precompile_rt_valid_as_child(bool has_opt, int32_t actual_base_type);
int32_t skia_rs_graphite_precompile_rt_total_child_combos(const int32_t* slot_counts, size_t len);
void skia_rs_graphite_precompile_rt_decompose_slots(int32_t desired,
                                                    const int32_t* slot_counts,
                                                    size_t len,
                                                    int32_t* out_slot_opts);
int32_t skia_rs_graphite_precompile_rt_child_noop(int32_t child_type);

// Shader
bool skia_rs_graphite_precompile_color_shader_is_opaque(int32_t desired);
void skia_rs_graphite_precompile_decompose_blend_shader(int32_t desired,
                                                        int32_t num_dst,
                                                        int32_t num_src,
                                                        int32_t* out_dst,
                                                        int32_t* out_src,
                                                        int32_t* out_blend);
bool skia_rs_graphite_precompile_blend_shader_mode_is_opaque(int32_t blend_mode,
                                                             bool src_is_opaque,
                                                             bool dst_is_opaque);
int32_t skia_rs_graphite_precompile_image_extra_combos(uint16_t flags);
int32_t skia_rs_graphite_precompile_image_default_color_infos(bool has_client_color_infos,
                                                              bool raw,
                                                              uint16_t flags);
uint16_t skia_rs_graphite_precompile_raw_image_flags(uint16_t flags);
int32_t skia_rs_graphite_precompile_image_num_intrinsic(int32_t num_color_infos,
                                                        int32_t num_tile_modes,
                                                        int32_t num_extra);
int32_t skia_rs_graphite_precompile_image_color_info_index(int32_t desired,
                                                           int32_t num_tile_modes,
                                                           int32_t num_extra);
void skia_rs_graphite_precompile_decompose_image_shader(int32_t desired,
                                                        const int32_t* tile_modes_ptr,
                                                        size_t num_tile_modes,
                                                        int32_t num_extra,
                                                        ImageShaderComboParamsFfi* out_params);
size_t skia_rs_graphite_precompile_setup_yuv_tiling_modes(uint16_t flags, int32_t* out_modes);
void skia_rs_graphite_precompile_decompose_yuv_shader(int32_t desired,
                                                      const int32_t* modes_ptr,
                                                      int32_t num_modes,
                                                      YuvShaderComboParamsFfi* out_params);
size_t skia_rs_graphite_precompile_setup_gradient_stops(uint16_t flags, int32_t* out_stops);
int32_t skia_rs_graphite_precompile_gradient_num_intrinsic(int32_t num_stops);
bool skia_rs_graphite_precompile_gradient_is_opaque(int32_t desired, int32_t num_stops);
int32_t skia_rs_graphite_precompile_gradient_stop_count(int32_t desired,
                                                        const int32_t* stops_ptr,
                                                        int32_t num_stops);
int32_t skia_rs_graphite_precompile_lm_num_intrinsic(uint32_t flags);
void skia_rs_graphite_precompile_decompose_lm(int32_t desired,
                                              uint32_t flags,
                                              bool* out_with_lm,
                                              int32_t* out_wrapped);
bool skia_rs_graphite_precompile_collapse_lm_flags(uint32_t existing_flags,
                                                   bool is_perspective,
                                                   uint32_t* out_new_flags);
void skia_rs_graphite_precompile_decompose_cf_shader(int32_t desired,
                                                     int32_t num_shader,
                                                     int32_t* out_shader,
                                                     int32_t* out_cf);
void skia_rs_graphite_precompile_decompose_wcs_shader(int32_t desired,
                                                      int32_t num_shader,
                                                      int32_t* out_shader,
                                                      int32_t* out_cs);
void skia_rs_graphite_precompile_decompose_blur_shader(int32_t desired,
                                                       uint32_t* out_stable_key,
                                                       int32_t* out_wrapped);
int32_t skia_rs_graphite_precompile_mc_num_intrinsic(int32_t num_raw);
void skia_rs_graphite_precompile_decompose_mc_shader(int32_t desired,
                                                     int32_t num_wrapped,
                                                     MatrixConvComboParamsFfi* out_params);
void skia_rs_graphite_precompile_decompose_disp_shader(int32_t desired,
                                                       int32_t num_disp,
                                                       int32_t* out_disp,
                                                       int32_t* out_color);
}

template <typename T>
int sum_combos_rust(SkSpan<const sk_sp<T>> options) {
    skia_private::STArray<16, int32_t> counts;
    counts.reserve_exact(options.size());
    for (const sk_sp<T>& opt : options) {
        counts.push_back(opt ? opt->priv().numCombinations() : 1);
    }
    return skia_rs_graphite_precompile_sum_option_combos(counts.data(), counts.size());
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
    PrecompileBlendModeBlender(SkBlendMode blendMode) : fBlendMode(blendMode) {}

protected:
    std::optional<SkBlendMode> asBlendMode() const final { return fBlendMode; }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const final {
        SkASSERT(desiredCombination == 0);
        AddBlendMode(keyContext, fBlendMode);
    }

private:
    SkBlendMode fBlendMode;
};

sk_sp<PrecompileBlender> PrecompileBlenders::Mode(SkBlendMode blendMode) {
    return sk_make_sp<PrecompileBlendModeBlender>(blendMode);
}

sk_sp<PrecompileBlender> PrecompileBlenders::Arithmetic() {
    const SkRuntimeEffect* arithmeticEffect =
            GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kArithmetic);
    return PrecompileRuntimeEffects::MakePrecompileBlender(sk_ref_sp(arithmeticEffect));
}

PrecompileBlenderList::PrecompileBlenderList(SkSpan<const sk_sp<PrecompileBlender>> blenders) {
    skia_private::STArray<16, BlenderInputDescFfi> descs;
    descs.reserve_exact(blenders.size());
    for (const auto& b : blenders) {
        if (!b) {
            descs.push_back({true, false, 0, 0});
        } else if (auto bm = b->priv().asBlendMode()) {
            descs.push_back({false, true, static_cast<int32_t>(*bm), b->priv().numCombinations()});
        } else {
            descs.push_back({false, false, 0, b->priv().numCombinations()});
        }
    }

    skia_private::STArray<16, size_t> fixedIndices;
    fixedIndices.resize_back(blenders.size());
    size_t fixedLen = 0;
    int32_t numCombos = 0;
    skia_rs_graphite_precompile_blender_list_from_blenders(descs.data(),
                                                           descs.size(),
                                                           &fHasPorterDuffBlender,
                                                           &fHasHSLCBlender,
                                                           fixedIndices.data(),
                                                           &fixedLen,
                                                           &numCombos);
    fFixedBlenderEffects.reserve(fixedLen);
    for (size_t i = 0; i < fixedLen; ++i) {
        fFixedBlenderEffects.push_back(blenders[fixedIndices[i]]);
    }
    fNumCombos = numCombos;
}

PrecompileBlenderList::PrecompileBlenderList(SkSpan<const SkBlendMode> blendModes) {
    skia_private::STArray<16, int32_t> modes;
    modes.reserve_exact(blendModes.size());
    for (SkBlendMode bm : blendModes) {
        modes.push_back(static_cast<int32_t>(bm));
    }

    skia_private::STArray<16, size_t> fixedIndices;
    fixedIndices.resize_back(blendModes.size());
    size_t fixedLen = 0;
    int32_t numCombos = 0;
    skia_rs_graphite_precompile_blender_list_from_modes(modes.data(),
                                                        modes.size(),
                                                        &fHasPorterDuffBlender,
                                                        &fHasHSLCBlender,
                                                        fixedIndices.data(),
                                                        &fixedLen,
                                                        &numCombos);
    fFixedBlenderEffects.reserve(fixedLen);
    for (size_t i = 0; i < fixedLen; ++i) {
        fFixedBlenderEffects.push_back(PrecompileBlenders::Mode(blendModes[fixedIndices[i]]));
    }
    fNumCombos = numCombos;
}

std::pair<sk_sp<PrecompileBlender>, int> PrecompileBlenderList::selectOption(
        int desiredCombination) const {
    SkASSERT(desiredCombination >= 0 && desiredCombination < this->numCombinations());

    skia_private::STArray<16, int32_t> fixedCombos;
    fixedCombos.reserve_exact(fFixedBlenderEffects.size());
    for (const auto& b : fFixedBlenderEffects) {
        fixedCombos.push_back(b ? b->priv().numCombinations() : 1);
    }

    int32_t kind = 0;
    size_t fixedIndex = 0;
    int32_t childCombo = 0;
    bool ok = skia_rs_graphite_precompile_blender_list_select(fHasPorterDuffBlender,
                                                              fHasHSLCBlender,
                                                              fixedCombos.data(),
                                                              fixedCombos.size(),
                                                              desiredCombination,
                                                              &kind,
                                                              &fixedIndex,
                                                              &childCombo);
    if (!ok) {
        SkUNREACHABLE;
    }

    if (kind == 0) {
        return {PrecompileBlenders::Mode(SkBlendMode::kSrcOver), 0};
    }
    if (kind == 1) {
        return {PrecompileBlenders::Mode(SkBlendMode::kHue), 0};
    }
    sk_sp<PrecompileBlender> option = fFixedBlenderEffects[fixedIndex];
    SkDEBUGCODE(auto bm = option->priv().asBlendMode();)
    SkASSERT(!bm || (*bm > SkBlendMode::kXor && *bm < SkBlendMode::kHue));
    return {option, childCombo};
}

// ============================================================================
// PrecompileColorFilter
// ============================================================================

PrecompileColorFilter::~PrecompileColorFilter() = default;

sk_sp<PrecompileColorFilter> PrecompileColorFilter::makeComposed(
        sk_sp<PrecompileColorFilter> inner) const {
    if (!inner) {
        return sk_ref_sp(this);
    }
    return PrecompileColorFilters::Compose({{sk_ref_sp(this)}}, {{std::move(inner)}});
}

namespace {

bool is_cf_span_empty_rust(SkSpan<const sk_sp<PrecompileColorFilter>> options) {
    skia_private::STArray<16, bool> flags;
    flags.reserve_exact(options.size());
    for (const auto& o : options) {
        flags.push_back(o != nullptr);
    }
    return skia_rs_graphite_precompile_cf_is_empty(flags.data(), flags.size());
}

} // anonymous namespace

class PrecompileComposeColorFilter : public PrecompileColorFilter {
public:
    PrecompileComposeColorFilter(SkSpan<const sk_sp<PrecompileColorFilter>> outerOptions,
                                 SkSpan<const sk_sp<PrecompileColorFilter>> innerOptions)
            : fOuterOptions(outerOptions.begin(), outerOptions.end())
            , fInnerOptions(innerOptions.begin(), innerOptions.end()) {
        fNumOuterCombos = sum_combos_rust<PrecompileColorFilter>(fOuterOptions);
        fNumInnerCombos = sum_combos_rust<PrecompileColorFilter>(fInnerOptions);
    }

private:
    int numChildCombinations() const override { return fNumOuterCombos * fNumInnerCombos; }

    std::pair<int, int> getChildCombinations(int desiredCombination) const {
        SkASSERT(desiredCombination < this->numCombinations());
        int32_t inner = 0;
        int32_t outer = 0;
        skia_rs_graphite_precompile_decompose_compose_cf(
                desiredCombination, fNumOuterCombos, fNumInnerCombos, &inner, &outer);
        return {inner, outer};
    }

    bool isAlphaUnchanged(int desiredCombination) const override {
        auto [desiredInnerCombination, desiredOuterCombination] =
                this->getChildCombinations(desiredCombination);
        auto [inner, innerOption] =
                select_option_rust<PrecompileColorFilter>(fInnerOptions, desiredInnerCombination);
        auto [outer, outerOption] =
                select_option_rust<PrecompileColorFilter>(fOuterOptions, desiredOuterCombination);
        return (!inner || inner->priv().isAlphaUnchanged(innerOption)) &&
               (!outer || outer->priv().isAlphaUnchanged(outerOption));
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        auto [desiredInnerCombination, desiredOuterCombination] =
                this->getChildCombinations(desiredCombination);

        auto [outer, outerChildOptions] =
                select_option_rust<PrecompileColorFilter>(fOuterOptions, desiredOuterCombination);
        auto [inner, innerChildOptions] =
                select_option_rust<PrecompileColorFilter>(fInnerOptions, desiredInnerCombination);

        int32_t action = skia_rs_graphite_precompile_decide_compose_cf_action(
                inner != nullptr, outer != nullptr);
        switch (action) {
            case 0:
                keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
                break;
            case 1:
                outer->priv().addToKey(keyContext, outerChildOptions);
                break;
            case 2:
                inner->priv().addToKey(keyContext, innerChildOptions);
                break;
            case 3:
                Compose(keyContext,
                        /* addInnerToKey= */ [&]() -> void {
                            inner->priv().addToKey(keyContext, innerChildOptions);
                        },
                        /* addOuterToKey= */ [&]() -> void {
                            outer->priv().addToKey(keyContext, outerChildOptions);
                        });
                break;
            default:
                SkUNREACHABLE;
        }
    }

    std::vector<sk_sp<PrecompileColorFilter>> fOuterOptions;
    std::vector<sk_sp<PrecompileColorFilter>> fInnerOptions;

    int fNumOuterCombos;
    int fNumInnerCombos;
};

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Compose(
        SkSpan<const sk_sp<PrecompileColorFilter>> outerOptions,
        SkSpan<const sk_sp<PrecompileColorFilter>> innerOptions) {
    if (is_cf_span_empty_rust(outerOptions) && is_cf_span_empty_rust(innerOptions)) {
        return nullptr;
    }
    return sk_make_sp<PrecompileComposeColorFilter>(outerOptions, innerOptions);
}

class PrecompileBlendModeColorFilter : public PrecompileColorFilter {
public:
    PrecompileBlendModeColorFilter(SkSpan<const SkBlendMode> blendModes)
            : fBlendOptions(blendModes) {}

private:
    int numIntrinsicCombinations() const override { return fBlendOptions.numCombinations(); }

    SkBlendMode getDesiredBlendMode(int desiredCombination) const {
        auto [blender, option] = fBlendOptions.selectOption(desiredCombination);
        SkASSERT(option == 0 && blender->priv().asBlendMode().has_value());
        return *blender->priv().asBlendMode();
    }

    bool isAlphaUnchanged(int desiredCombination) const override {
        SkBlendMode representativeBlendMode = this->getDesiredBlendMode(desiredCombination);
        return skia_rs_graphite_precompile_blend_cf_is_alpha_unchanged(
                static_cast<int32_t>(representativeBlendMode));
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkBlendMode representativeBlendMode = this->getDesiredBlendMode(desiredCombination);
        AddBlendModeColorFilter(keyContext, representativeBlendMode, SK_PMColor4fWHITE);
    }

    PrecompileBlenderList fBlendOptions;
};

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Blend() {
    int32_t rawModes[15] = {};
    size_t count = skia_rs_graphite_precompile_all_blend_modes(rawModes);
    SkBlendMode modes[15];
    for (size_t i = 0; i < count; ++i) {
        modes[i] = static_cast<SkBlendMode>(rawModes[i]);
    }
    return Blend(SkSpan<const SkBlendMode>(modes, count));
}

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Blend(SkSpan<const SkBlendMode> blendModes) {
    return sk_make_sp<PrecompileBlendModeColorFilter>(blendModes);
}

class PrecompileMatrixColorFilter : public PrecompileColorFilter {
public:
    PrecompileMatrixColorFilter(bool inHSLA, bool clamp) : fInHSLA(inHSLA), fClamp(clamp) {}

private:
    int numIntrinsicCombinations() const override { return 2; }

    bool isAlphaUnchanged(int desiredCombination) const override {
        SkASSERT(desiredCombination == 0 || desiredCombination == 1);
        return skia_rs_graphite_precompile_matrix_cf_is_alpha_unchanged(desiredCombination);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination == 0 || desiredCombination == 1);
        static constexpr float kIdentity[20] = {1, 0, 0, 0, 0,
                                                0, 1, 0, 0, 0,
                                                0, 0, 1, 0, 0,
                                                0, 0, 0, 1, 0};
        MatrixColorFilterBlock::MatrixColorFilterData matrixCFData(kIdentity, fInHSLA, fClamp);
        MatrixColorFilterBlock::AddBlock(keyContext, matrixCFData);
    }

    bool fInHSLA;
    bool fClamp;
};

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Matrix(bool clamp) {
    return sk_make_sp<PrecompileMatrixColorFilter>(/*inHSLA=*/false, clamp);
}

sk_sp<PrecompileColorFilter> PrecompileColorFilters::HSLAMatrix() {
    return sk_make_sp<PrecompileMatrixColorFilter>(/*inHSLA=*/true, /*clamp=*/true);
}

class PrecompileColorSpaceXformColorFilter : public PrecompileColorFilter {
public:
    PrecompileColorSpaceXformColorFilter(SkSpan<const sk_sp<SkColorSpace>> src,
                                         SkSpan<const sk_sp<SkColorSpace>> dst)
            : fSrc(src.begin(), src.end())
            , fDst(dst.begin(), dst.end())
            , fNumCombinations(src.size() * dst.size()) {}

private:
    int numIntrinsicCombinations() const override { return fNumCombinations; }

    bool isAlphaUnchanged(int /*desiredCombination*/) const override { return true; }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        int32_t srcCombination = 0;
        int32_t dstCombination = 0;
        skia_rs_graphite_precompile_decompose_cs_xform_cf(
                desiredCombination, static_cast<int32_t>(fSrc.size()), &srcCombination, &dstCombination);
        SkASSERT(dstCombination < static_cast<int>(fDst.size()));

        constexpr SkAlphaType kAlphaType = kPremul_SkAlphaType;

        ColorSpaceTransformBlock::ColorSpaceTransformData csData(
                fSrc[srcCombination].get(), kAlphaType, fDst[dstCombination].get(), kAlphaType);

        ColorSpaceTransformBlock::AddBlock(keyContext, csData);
    }

    std::vector<sk_sp<SkColorSpace>> fSrc;
    std::vector<sk_sp<SkColorSpace>> fDst;

    const int fNumCombinations;
};

sk_sp<PrecompileColorFilter> PrecompileColorFilters::LinearToSRGBGamma() {
    return PrecompileColorFiltersPriv::ColorSpaceXform({{SkColorSpace::MakeSRGBLinear()}},
                                                       {{SkColorSpace::MakeSRGB()}});
}

sk_sp<PrecompileColorFilter> PrecompileColorFilters::SRGBToLinearGamma() {
    return PrecompileColorFiltersPriv::ColorSpaceXform({{SkColorSpace::MakeSRGB()}},
                                                       {{SkColorSpace::MakeSRGBLinear()}});
}

sk_sp<PrecompileColorFilter> PrecompileColorFiltersPriv::ColorSpaceXform(
        SkSpan<const sk_sp<SkColorSpace>> src, SkSpan<const sk_sp<SkColorSpace>> dst) {
    return sk_make_sp<PrecompileColorSpaceXformColorFilter>(src, dst);
}

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Lerp(
        SkSpan<const sk_sp<PrecompileColorFilter>> dstOptions,
        SkSpan<const sk_sp<PrecompileColorFilter>> srcOptions) {
    if (dstOptions.empty() && srcOptions.empty()) {
        return nullptr;
    }

    const SkRuntimeEffect* lerpEffect =
            GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kLerp);

    skia_private::TArray<sk_sp<PrecompileBase>> dsts, srcs;
    dsts.reserve(dstOptions.size());
    for (const sk_sp<PrecompileColorFilter>& d : dstOptions) {
        dsts.push_back(d);
    }

    srcs.reserve(srcOptions.size());
    for (const sk_sp<PrecompileColorFilter>& s : srcOptions) {
        srcs.push_back(s);
    }

    return PrecompileRuntimeEffects::MakePrecompileColorFilter(sk_ref_sp(lerpEffect),
                                                               {{dsts, srcs}});
}

class PrecompileTableColorFilter : public PrecompileColorFilter {
private:
    bool isAlphaUnchanged(int /*desiredCombination*/) const override { return false; }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination == 0);
        TableColorFilterBlock::TableColorFilterData data(/* proxy= */ nullptr);
        TableColorFilterBlock::AddBlock(keyContext, data);
    }
};

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Table() {
    return sk_make_sp<PrecompileTableColorFilter>();
}

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Lighting() {
    return PrecompileColorFilters::Matrix();
}

sk_sp<PrecompileColorFilter> PrecompileColorFilters::HighContrast() {
    const SkRuntimeEffect* highContrastEffect =
            GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kHighContrast);

    sk_sp<PrecompileColorFilter> cf =
            PrecompileRuntimeEffects::MakePrecompileColorFilter(sk_ref_sp(highContrastEffect));
    if (!cf) {
        return nullptr;
    }

    const skcms_TransferFunction kTF = SkNamedTransferFn::kLinear;
    const SkAlphaType kUnpremul = kUnpremul_SkAlphaType;
    return PrecompileColorFiltersPriv::WithWorkingFormat(
            {{std::move(cf)}}, &kTF, /* gamut= */ nullptr, &kUnpremul);
}

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Luma() {
    const SkRuntimeEffect* lumaEffect =
            GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kLuma);
    return PrecompileRuntimeEffects::MakePrecompileColorFilter(sk_ref_sp(lumaEffect));
}

sk_sp<PrecompileColorFilter> PrecompileColorFilters::Overdraw() {
    const SkRuntimeEffect* overdrawEffect =
            GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kOverdraw);
    return PrecompileRuntimeEffects::MakePrecompileColorFilter(sk_ref_sp(overdrawEffect));
}

class PrecompileGaussianColorFilter : public PrecompileColorFilter {
    bool isAlphaUnchanged(int /*desiredCombination*/) const override { return false; }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination == 0);
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kGaussianColorFilter);
    }
};

sk_sp<PrecompileColorFilter> PrecompileColorFiltersPriv::Gaussian() {
    return sk_make_sp<PrecompileGaussianColorFilter>();
}

class PrecompileWithWorkingFormatColorFilter : public PrecompileColorFilter {
public:
    PrecompileWithWorkingFormatColorFilter(SkSpan<const sk_sp<PrecompileColorFilter>> childOptions,
                                           const skcms_TransferFunction* tf,
                                           const skcms_Matrix3x3* gamut,
                                           const SkAlphaType* at)
            : fChildOptions(childOptions.begin(), childOptions.end())
            , fWorkingFormatCalculator(tf, gamut, at) {
        fNumChildCombos = sum_combos_rust<PrecompileColorFilter>(fChildOptions);
    }

private:
    int numChildCombinations() const override { return fNumChildCombos; }

    bool isAlphaUnchanged(int desiredCombination) const override {
        auto [child, childOption] =
                select_option_rust<PrecompileColorFilter>(fChildOptions, desiredCombination);
        return child->priv().isAlphaUnchanged(childOption);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < fNumChildCombos);

        const SkColorInfo& dstInfo = keyContext.dstColorInfo();
        const SkAlphaType dstAT = dstInfo.alphaType();
        const sk_sp<SkColorSpace> dstCS = keyContext.dstColorInfo().colorSpace()
                                                  ? keyContext.dstColorInfo().refColorSpace()
                                                  : SkColorSpace::MakeSRGB();
        SkAlphaType workingAT;
        sk_sp<SkColorSpace> workingCS = fWorkingFormatCalculator.workingFormat(dstCS, &workingAT);

        KeyContext csOptimize{keyContext, KeyGenFlags::kSpecializeColorSpaceXform};
        KeyContext workingContext =
                csOptimize.withColorInfo({dstInfo.colorType(), workingAT, workingCS});

        Compose(csOptimize,
                /* addInnerToKey= */ [&]() -> void {
                    Compose(csOptimize,
                            /* addInnerToKey= */ [&]() -> void {
                                ColorSpaceTransformBlock::ColorSpaceTransformData data1(
                                        dstCS.get(), dstAT, workingCS.get(), workingAT);
                                ColorSpaceTransformBlock::AddBlock(csOptimize, data1);
                            },
                            /* addOuterToKey= */ [&]() -> void {
                                AddToKey<PrecompileColorFilter>(
                                        workingContext, fChildOptions, desiredCombination);
                            });
                },
                /* addOuterToKey= */ [&]() -> void {
                    ColorSpaceTransformBlock::ColorSpaceTransformData data2(
                            workingCS.get(), workingAT, dstCS.get(), dstAT);
                    ColorSpaceTransformBlock::AddBlock(csOptimize, data2);
                });
    }

    std::vector<sk_sp<PrecompileColorFilter>> fChildOptions;
    int fNumChildCombos;
    SkWorkingFormatCalculator fWorkingFormatCalculator;
};

sk_sp<PrecompileColorFilter> PrecompileColorFiltersPriv::WithWorkingFormat(
        SkSpan<const sk_sp<PrecompileColorFilter>> childOptions,
        const skcms_TransferFunction* tf,
        const skcms_Matrix3x3* gamut,
        const SkAlphaType* at) {
    return sk_make_sp<PrecompileWithWorkingFormatColorFilter>(childOptions, tf, gamut, at);
}

// ============================================================================
// PrecompileImageFilter
// ============================================================================

PrecompileImageFilter::PrecompileImageFilter(SkSpan<sk_sp<PrecompileImageFilter>> inputs)
        : PrecompileBase(Type::kImageFilter) {
    fInputs.reset(inputs.size());
    for (size_t i = 0; i < inputs.size(); ++i) {
        fInputs[i] = inputs[i];
    }
}

PrecompileImageFilter::~PrecompileImageFilter() = default;

sk_sp<PrecompileColorFilter> PrecompileImageFilter::asAColorFilter() const {
    sk_sp<PrecompileColorFilter> tmp = this->isColorFilterNode();
    if (!tmp) {
        return nullptr;
    }
    SkASSERT(this->countInputs() == 1);
    if (!skia_rs_graphite_precompile_if_can_as_cf(true, this->getInput(0) != nullptr)) {
        return nullptr;
    }
    return tmp;
}

void PrecompileImageFilter::createPipelines(
        const KeyContext& keyContext,
        const RenderPassDesc& renderPassDesc,
        const PaintOptions::ProcessCombination& processCombination) {
    this->onCreatePipelines(keyContext, renderPassDesc, processCombination);

    for (const sk_sp<PrecompileImageFilter>& input : fInputs) {
        if (input) {
            input->createPipelines(keyContext, renderPassDesc, processCombination);
        }
    }
}

namespace PrecompileImageFiltersPriv {

void CreateBlurImageFilterPipelines(
        const KeyContext& keyContext,
        const RenderPassDesc& renderPassDesc,
        const PaintOptionsPriv::ProcessCombination& processCombination) {
    PaintOptions blurPaintOptions;

    sk_sp<PrecompileShader> imageShader =
            PrecompileShaders::Image(ImageShaderFlags::kNoAlphaNoCubic);

    static const SkBlendMode kBlurBlendModes[] = {SkBlendMode::kSrc};
    blurPaintOptions.setShaders({{PrecompileShadersPriv::Blur(imageShader)}});
    blurPaintOptions.setBlendModes(kBlurBlendModes);

    blurPaintOptions.priv().buildCombinations(keyContext,
                                              DrawTypeFlags::kSimpleShape,
                                              /* withPrimitiveBlender= */ false,
                                              Coverage::kSingleChannel,
                                              renderPassDesc,
                                              processCombination);
}

} // namespace PrecompileImageFiltersPriv

class PrecompileBlendFilterImageFilter : public PrecompileImageFilter {
public:
    PrecompileBlendFilterImageFilter(sk_sp<PrecompileBlender> blender,
                                     SkSpan<sk_sp<PrecompileImageFilter>> inputs)
            : PrecompileImageFilter(std::move(inputs)), fBlender(std::move(blender)) {}

private:
    void onCreatePipelines(
            const KeyContext& keyContext,
            const RenderPassDesc& renderPassDesc,
            const PaintOptionsPriv::ProcessCombination& processCombination) const override {
        PaintOptions paintOptions;

        sk_sp<PrecompileShader> imageShader =
                PrecompileShaders::Image(ImageShaderFlags::kNoAlphaNoCubic);

        sk_sp<PrecompileShader> blendShader = PrecompileShaders::Blend(
                SkSpan<const sk_sp<PrecompileBlender>>(&fBlender, 1),
                {{imageShader}},
                {{imageShader}});

        paintOptions.setShaders({{std::move(blendShader)}});

        paintOptions.priv().buildCombinations(keyContext,
                                              DrawTypeFlags::kSimpleShape,
                                              /* withPrimitiveBlender= */ false,
                                              Coverage::kSingleChannel,
                                              renderPassDesc,
                                              processCombination);
    }

    sk_sp<PrecompileBlender> fBlender;
};

sk_sp<PrecompileImageFilter> PrecompileImageFilters::Arithmetic(
        sk_sp<PrecompileImageFilter> background,
        sk_sp<PrecompileImageFilter> foreground) {
    return Blend(PrecompileBlenders::Arithmetic(), std::move(background), std::move(foreground));
}

sk_sp<PrecompileImageFilter> PrecompileImageFilters::Blend(
        SkBlendMode bm,
        sk_sp<PrecompileImageFilter> background,
        sk_sp<PrecompileImageFilter> foreground) {
    return Blend(PrecompileBlenders::Mode(bm), std::move(background), std::move(foreground));
}

sk_sp<PrecompileImageFilter> PrecompileImageFilters::Blend(
        sk_sp<PrecompileBlender> blender,
        sk_sp<PrecompileImageFilter> background,
        sk_sp<PrecompileImageFilter> foreground) {
    std::optional<SkBlendMode> bm = blender ? blender->priv().asBlendMode() : std::nullopt;
    int32_t simp = skia_rs_graphite_precompile_simplify_blend_if(
            blender != nullptr,
            bm.has_value(),
            bm.has_value() ? static_cast<int32_t>(*bm) : 0);

    if (simp == 1) {
        return foreground;
    } else if (simp == 2) {
        return background;
    } else if (simp == 3) {
        return nullptr;
    }

    if (!blender) {
        blender = PrecompileBlenders::Mode(SkBlendMode::kSrcOver);
    }

    sk_sp<PrecompileImageFilter> inputs[2] = {std::move(background), std::move(foreground)};
    return sk_make_sp<PrecompileBlendFilterImageFilter>(std::move(blender), inputs);
}

class PrecompileBlurImageFilter : public PrecompileImageFilter {
public:
    PrecompileBlurImageFilter(SkSpan<sk_sp<PrecompileImageFilter>> inputs)
            : PrecompileImageFilter(std::move(inputs)) {}

private:
    void onCreatePipelines(
            const KeyContext& keyContext,
            const RenderPassDesc& renderPassDesc,
            const PaintOptionsPriv::ProcessCombination& processCombination) const override {
        PrecompileImageFiltersPriv::CreateBlurImageFilterPipelines(
                keyContext, renderPassDesc, processCombination);
    }
};

sk_sp<PrecompileImageFilter> PrecompileImageFilters::Blur(sk_sp<PrecompileImageFilter> input) {
    return sk_make_sp<PrecompileBlurImageFilter>(SkSpan(&input, 1));
}

class PrecompileColorFilterImageFilter : public PrecompileImageFilter {
public:
    PrecompileColorFilterImageFilter(sk_sp<PrecompileColorFilter> colorFilter,
                                     sk_sp<PrecompileImageFilter> input)
            : PrecompileImageFilter(SkSpan(&input, 1)), fColorFilter(std::move(colorFilter)) {}

private:
    sk_sp<PrecompileColorFilter> isColorFilterNode() const override { return fColorFilter; }

    void onCreatePipelines(
            const KeyContext& keyContext,
            const RenderPassDesc& renderPassDesc,
            const PaintOptionsPriv::ProcessCombination& processCombination) const override {
        PaintOptions paintOptions;

        sk_sp<PrecompileShader> imageShader =
                PrecompileShaders::Image(ImageShaderFlags::kNoAlphaNoCubic);

        static const SkBlendMode kBlendModes[] = {SkBlendMode::kDstOut};
        paintOptions.setShaders({{std::move(imageShader)}});
        paintOptions.setColorFilters({{fColorFilter}});
        paintOptions.setBlendModes(kBlendModes);

        paintOptions.priv().buildCombinations(keyContext,
                                              DrawTypeFlags::kSimpleShape,
                                              /* withPrimitiveBlender= */ false,
                                              Coverage::kSingleChannel,
                                              renderPassDesc,
                                              processCombination);
    }

    sk_sp<PrecompileColorFilter> fColorFilter;
};

sk_sp<PrecompileImageFilter> PrecompileImageFilters::ColorFilter(
        sk_sp<PrecompileColorFilter> colorFilter,
        sk_sp<PrecompileImageFilter> input) {
    sk_sp<PrecompileColorFilter> inputCF =
            (colorFilter && input) ? input->priv().isColorFilterNode() : nullptr;
    int32_t action = skia_rs_graphite_precompile_decide_cf_if(
            colorFilter != nullptr, input != nullptr, inputCF != nullptr);

    if (action == 0) {
        return input;
    }
    if (action == 2) {
        colorFilter = colorFilter->makeComposed(std::move(inputCF));
        input = sk_ref_sp(input->priv().getInput(0));
    }
    return sk_make_sp<PrecompileColorFilterImageFilter>(std::move(colorFilter), std::move(input));
}

class PrecompileDisplacementMapImageFilter : public PrecompileImageFilter {
public:
    PrecompileDisplacementMapImageFilter(SkSpan<sk_sp<PrecompileImageFilter>> inputs)
            : PrecompileImageFilter(std::move(inputs)) {}

private:
    void onCreatePipelines(
            const KeyContext& keyContext,
            const RenderPassDesc& renderPassDesc,
            const PaintOptionsPriv::ProcessCombination& processCombination) const override {
        PaintOptions displacement;

        sk_sp<PrecompileShader> imageShader =
                PrecompileShaders::Image(ImageShaderFlags::kNoAlphaNoCubic);

        displacement.setShaders(
                {{PrecompileShadersPriv::Displacement(imageShader, imageShader)}});

        displacement.priv().buildCombinations(keyContext,
                                              DrawTypeFlags::kSimpleShape,
                                              /* withPrimitiveBlender= */ false,
                                              Coverage::kSingleChannel,
                                              renderPassDesc,
                                              processCombination);
    }
};

sk_sp<PrecompileImageFilter> PrecompileImageFilters::DisplacementMap(
        sk_sp<PrecompileImageFilter> input) {
    return sk_make_sp<PrecompileDisplacementMapImageFilter>(SkSpan(&input, 1));
}

class PrecompileLightingImageFilter : public PrecompileImageFilter {
public:
    PrecompileLightingImageFilter(SkSpan<sk_sp<PrecompileImageFilter>> inputs)
            : PrecompileImageFilter(std::move(inputs)) {}

private:
    void onCreatePipelines(
            const KeyContext& keyContext,
            const RenderPassDesc& renderPassDesc,
            const PaintOptionsPriv::ProcessCombination& processCombination) const override {
        sk_sp<PrecompileShader> imageShader =
                PrecompileShaders::Image(ImageShaderFlags::kNoAlphaNoCubic);

        PaintOptions lighting;
        lighting.setShaders({{PrecompileShadersPriv::Lighting(std::move(imageShader))}});

        lighting.priv().buildCombinations(keyContext,
                                          DrawTypeFlags::kSimpleShape,
                                          /* withPrimitiveBlender= */ false,
                                          Coverage::kSingleChannel,
                                          renderPassDesc,
                                          processCombination);
    }
};

sk_sp<PrecompileImageFilter> PrecompileImageFilters::Lighting(sk_sp<PrecompileImageFilter> input) {
    return sk_make_sp<PrecompileLightingImageFilter>(SkSpan(&input, 1));
}

class PrecompileMatrixConvolutionImageFilter : public PrecompileImageFilter {
public:
    PrecompileMatrixConvolutionImageFilter(SkSpan<sk_sp<PrecompileImageFilter>> inputs)
            : PrecompileImageFilter(std::move(inputs)) {}

private:
    void onCreatePipelines(
            const KeyContext& keyContext,
            const RenderPassDesc& renderPassDesc,
            const PaintOptionsPriv::ProcessCombination& processCombination) const override {
        PaintOptions matrixConv;

        sk_sp<PrecompileShader> imageShader =
                PrecompileShaders::Image(ImageShaderFlags::kNoAlphaNoCubic);

        matrixConv.setShaders({{PrecompileShadersPriv::MatrixConvolution(imageShader)}});

        matrixConv.priv().buildCombinations(keyContext,
                                            DrawTypeFlags::kSimpleShape,
                                            /* withPrimitiveBlender= */ false,
                                            Coverage::kSingleChannel,
                                            renderPassDesc,
                                            processCombination);
    }
};

sk_sp<PrecompileImageFilter> PrecompileImageFilters::MatrixConvolution(
        sk_sp<PrecompileImageFilter> input) {
    return sk_make_sp<PrecompileMatrixConvolutionImageFilter>(SkSpan(&input, 1));
}

class PrecompileMorphologyImageFilter : public PrecompileImageFilter {
public:
    PrecompileMorphologyImageFilter(SkSpan<sk_sp<PrecompileImageFilter>> inputs)
            : PrecompileImageFilter(std::move(inputs)) {}

private:
    void onCreatePipelines(
            const KeyContext& keyContext,
            const RenderPassDesc& renderPassDesc,
            const PaintOptionsPriv::ProcessCombination& processCombination) const override {
        sk_sp<PrecompileShader> imageShader =
                PrecompileShaders::Image(ImageShaderFlags::kNoAlphaNoCubic);

        {
            PaintOptions sparse;
            static const SkBlendMode kBlendModes[] = {SkBlendMode::kSrc};
            sparse.setShaders({{PrecompileShadersPriv::SparseMorphology(imageShader)}});
            sparse.setBlendModes(kBlendModes);

            sparse.priv().buildCombinations(keyContext,
                                            DrawTypeFlags::kSimpleShape,
                                            /* withPrimitiveBlender= */ false,
                                            Coverage::kSingleChannel,
                                            renderPassDesc,
                                            processCombination);
        }

        {
            PaintOptions linear;
            static const SkBlendMode kBlendModes[] = {SkBlendMode::kSrcOver};
            linear.setShaders({{PrecompileShadersPriv::LinearMorphology(std::move(imageShader))}});
            linear.setBlendModes(kBlendModes);

            linear.priv().buildCombinations(keyContext,
                                            DrawTypeFlags::kSimpleShape,
                                            /* withPrimitiveBlender= */ false,
                                            Coverage::kSingleChannel,
                                            renderPassDesc,
                                            processCombination);
        }
    }
};

sk_sp<PrecompileImageFilter> PrecompileImageFilters::Morphology(
        sk_sp<PrecompileImageFilter> input) {
    return sk_make_sp<PrecompileMorphologyImageFilter>(SkSpan(&input, 1));
}

// ============================================================================
// PrecompileMaskFilter
// ============================================================================

PrecompileMaskFilter::~PrecompileMaskFilter() = default;

void PrecompileMaskFilter::addToKey(const KeyContext& /*keyContext*/,
                                    int /*desiredCombination*/) const {
    SkASSERT(false);
}

class PrecompileBlurMaskFilter : public PrecompileMaskFilter {
public:
    PrecompileBlurMaskFilter() {}

private:
    void createPipelines(
            const KeyContext& keyContext,
            const PaintOptions& paintOptions,
            const RenderPassDesc& renderPassDescIn,
            const PaintOptionsPriv::ProcessCombination& processCombination) const override {
        const Caps* caps = keyContext.caps();
        TextureInfo info = caps->getDefaultSampledTextureInfo(
                kAlpha_8_SkColorType, Mipmapped::kNo, Protected::kNo, Renderable::kYes);

        RenderPassDesc coverageRenderPassDesc = RenderPassDesc::Make(
                caps,
                info,
                LoadOp::kClear,
                StoreOp::kStore,
                DepthStencilFlags::kDepth,
                {0.0f, 0.0f, 0.0f, 0.0f},
                /* requiresMSAA= */ false,
                skgpu::Swizzle("a000"),
                caps->getDstReadStrategy());

        BlurMaskStageFfi stages[3] = {};
        size_t numStages = skia_rs_graphite_precompile_blur_mask_stages(stages);

        for (size_t i = 0; i < numStages; ++i) {
            const BlurMaskStageFfi& st = stages[i];
            switch (st.kind) {
                case 0:
                    PrecompileImageFiltersPriv::CreateBlurImageFilterPipelines(
                            keyContext, coverageRenderPassDesc, processCombination);
                    break;
                case 1: {
                    PaintOptions restoreOptions = paintOptions;
                    restoreOptions.setMaskFilters({});
                    restoreOptions.priv().buildCombinations(
                            keyContext,
                            static_cast<DrawTypeFlags>(st.draw_types),
                            st.with_primitive_blender,
                            static_cast<Coverage>(st.coverage),
                            renderPassDescIn,
                            processCombination);
                    break;
                }
                case 2: {
                    PaintOptions coverageOptions;
                    coverageOptions.setShaders({{PrecompileShaders::Color()}});
                    SkBlendMode bm = static_cast<SkBlendMode>(st.blend_mode);
                    coverageOptions.setBlendModes(SKSPAN_INIT_ONE(bm));
                    coverageOptions.priv().buildCombinations(
                            keyContext,
                            static_cast<DrawTypeFlags>(st.draw_types),
                            st.with_primitive_blender,
                            static_cast<Coverage>(st.coverage),
                            coverageRenderPassDesc,
                            processCombination);
                    break;
                }
                default:
                    SkUNREACHABLE;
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

#ifdef SK_DEBUG
bool precompilebase_is_valid_as_child_rust(const PrecompileBase* child) {
    return skia_rs_graphite_precompile_rt_valid_as_child(
            child != nullptr, child ? static_cast<int32_t>(child->type()) : 0);
}
#endif

bool children_are_valid_rust(SkRuntimeEffect* effect,
                             SkSpan<const PrecompileChildOptions> childOptions) {
    SkSpan<const SkRuntimeEffect::Child> childInfo = effect->children();
    if (childOptions.size() != childInfo.size()) {
        return false;
    }

    for (size_t i = 0; i < childInfo.size(); ++i) {
        int32_t expectedType = static_cast<int32_t>(childInfo[i].type);
        for (const sk_sp<PrecompileBase>& childOption : childOptions[i]) {
            if (!skia_rs_graphite_precompile_rt_child_matches(
                        expectedType,
                        childOption != nullptr,
                        childOption ? static_cast<int32_t>(childOption->type()) : 0)) {
                return false;
            }
        }
    }

    return true;
}

} // anonymous namespace

template <typename Base>
class PrecompileRTEffectBase : public Base {
    static_assert(std::is_base_of<PrecompileBase, Base>::value);

public:
    PrecompileRTEffectBase(sk_sp<SkRuntimeEffect> effect,
                           SkSpan<const PrecompileChildOptions> childOptions)
            : fEffect(std::move(effect)) {
        fChildOptions.reserve(childOptions.size());
        for (PrecompileChildOptions c : childOptions) {
            fChildOptions.push_back({c.begin(), c.end()});
        }

        fNumSlotCombinations.reserve(childOptions.size());
        for (const std::vector<sk_sp<PrecompileBase>>& optionSet : fChildOptions) {
            fNumSlotCombinations.push_back(sum_combos_rust<PrecompileBase>(optionSet));
        }
        fNumChildCombinations = skia_rs_graphite_precompile_rt_total_child_combos(
                fNumSlotCombinations.data(), fNumSlotCombinations.size());

        SkASSERT(fChildOptions.size() == fEffect->children().size());
    }

protected:
    int numChildCombinations() const override { return fNumChildCombinations; }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < this->numCombinations());

        SkSpan<const SkRuntimeEffect::Child> childInfo = fEffect->children();

        if (!RuntimeEffectBlock::BeginBlock(keyContext, {fEffect})) {
            RuntimeEffectBlock::AddNoOpEffect(keyContext, fEffect.get());
            return;
        }

        skia_private::STArray<16, int32_t> slotOptions;
        slotOptions.resize_back(fChildOptions.size());
        skia_rs_graphite_precompile_rt_decompose_slots(desiredCombination,
                                                       fNumSlotCombinations.data(),
                                                       fNumSlotCombinations.size(),
                                                       slotOptions.data());

        for (size_t rowIndex = 0; rowIndex < fChildOptions.size(); ++rowIndex) {
            const std::vector<sk_sp<PrecompileBase>>& rowOptions = fChildOptions[rowIndex];
            auto [option, childOptions] =
                    select_option_rust<PrecompileBase>(rowOptions, slotOptions[rowIndex]);

            KeyContext childContext = keyContext.forRuntimeEffect(fEffect.get(), rowIndex);

            SkASSERT(precompilebase_is_valid_as_child_rust(option.get()));
            if (option) {
                option->priv().addToKey(childContext, childOptions);
            } else {
                SkASSERT(childOptions == 0);
                int32_t noop = skia_rs_graphite_precompile_rt_child_noop(
                        static_cast<int32_t>(childInfo[rowIndex].type));
                switch (noop) {
                    case 0:
                        SolidColorShaderBlock::AddBlock(childContext, SK_PMColor4fTRANSPARENT);
                        break;
                    case 1:
                        keyContext.paintParamsKeyBuilder()->addBlock(
                                BuiltInCodeSnippetID::kPriorOutput);
                        break;
                    case 2:
                        AddFixedBlendMode(childContext, SkBlendMode::kSrcOver);
                        break;
                    default:
                        SkUNREACHABLE;
                }
            }
        }

        RuntimeEffectBlock::HandleIntrinsics(keyContext, fEffect.get());

        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    sk_sp<SkRuntimeEffect> fEffect;
    std::vector<std::vector<sk_sp<PrecompileBase>>> fChildOptions;
    skia_private::TArray<int> fNumSlotCombinations;
    int fNumChildCombinations;
};

class PrecompileRTShader : public PrecompileRTEffectBase<PrecompileShader> {
public:
    PrecompileRTShader(sk_sp<SkRuntimeEffect> effect,
                       SkSpan<const PrecompileChildOptions> childOptions)
            : PrecompileRTEffectBase(std::move(effect), childOptions) {}

private:
    bool isOpaque(int /*desiredCombination*/) const override {
        return SkRuntimeEffectPriv::AlwaysOpaque(fEffect.get());
    }
};

class PrecompileRTColorFilter : public PrecompileRTEffectBase<PrecompileColorFilter> {
public:
    PrecompileRTColorFilter(sk_sp<SkRuntimeEffect> effect,
                            SkSpan<const PrecompileChildOptions> childOptions)
            : PrecompileRTEffectBase(std::move(effect), childOptions) {}

private:
    bool isAlphaUnchanged(int /*desiredOption*/) const override {
        return SkRuntimeEffectPriv::IsAlphaUnchanged(fEffect.get());
    }
};

class PrecompileRTBlender : public PrecompileRTEffectBase<PrecompileBlender> {
public:
    PrecompileRTBlender(sk_sp<SkRuntimeEffect> effect,
                        SkSpan<const PrecompileChildOptions> childOptions)
            : PrecompileRTEffectBase(std::move(effect), childOptions) {}
};

sk_sp<PrecompileShader> PrecompileRuntimeEffects::MakePrecompileShader(
        sk_sp<SkRuntimeEffect> effect,
        SkSpan<const PrecompileChildOptions> childOptions) {
    if (!effect || !effect->allowShader()) {
        return nullptr;
    }
    if (!children_are_valid_rust(effect.get(), childOptions)) {
        return nullptr;
    }
    return sk_make_sp<PrecompileRTShader>(std::move(effect), childOptions);
}

sk_sp<PrecompileColorFilter> PrecompileRuntimeEffects::MakePrecompileColorFilter(
        sk_sp<SkRuntimeEffect> effect,
        SkSpan<const PrecompileChildOptions> childOptions) {
    if (!effect || !effect->allowColorFilter()) {
        return nullptr;
    }
    if (!children_are_valid_rust(effect.get(), childOptions)) {
        return nullptr;
    }
    return sk_make_sp<PrecompileRTColorFilter>(std::move(effect), childOptions);
}

sk_sp<PrecompileBlender> PrecompileRuntimeEffects::MakePrecompileBlender(
        sk_sp<SkRuntimeEffect> effect,
        SkSpan<const PrecompileChildOptions> childOptions) {
    if (!effect || !effect->allowBlender()) {
        return nullptr;
    }
    if (!children_are_valid_rust(effect.get(), childOptions)) {
        return nullptr;
    }
    return sk_make_sp<PrecompileRTBlender>(std::move(effect), childOptions);
}

// ============================================================================
// PrecompileShader
// ============================================================================

PrecompileShader::~PrecompileShader() = default;

sk_sp<PrecompileShader> PrecompileShader::makeWithColorFilter(
        sk_sp<PrecompileColorFilter> cf) const {
    if (!cf) {
        return sk_ref_sp(this);
    }
    return PrecompileShaders::ColorFilter({{sk_ref_sp(this)}}, {{std::move(cf)}});
}

sk_sp<PrecompileShader> PrecompileShader::makeWithWorkingColorSpace(
        sk_sp<SkColorSpace> inputCS, sk_sp<SkColorSpace> outputCS) const {
    if (!inputCS && !outputCS) {
        return sk_ref_sp(this);
    }
    return PrecompileShaders::WorkingColorSpaceExplicit(
            {{sk_ref_sp(this)}}, {{{std::move(inputCS), std::move(outputCS)}}});
}

class PrecompileEmptyShader final : public PrecompileShader {
private:
    bool isOpaque(int /*desiredCombination*/) const override { return false; }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination == 0);
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
    }
};

sk_sp<PrecompileShader> PrecompileShaders::Empty() {
    return sk_make_sp<PrecompileEmptyShader>();
}

class PrecompileColorShader final : public PrecompileShader {
private:
    int numIntrinsicCombinations() const override { return 2; }

    bool isConstant(int desiredCombination) const override {
        SkASSERT(desiredCombination == 0 || desiredCombination == 1);
        return true;
    }

    bool isOpaque(int desiredCombination) const override {
        SkASSERT(desiredCombination == 0 || desiredCombination == 1);
        return skia_rs_graphite_precompile_color_shader_is_opaque(desiredCombination);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination == 0 || desiredCombination == 1);
        SolidColorShaderBlock::AddBlock(keyContext, SK_PMColor4fWHITE);
    }
};

sk_sp<PrecompileShader> PrecompileShaders::Color() {
    return sk_make_sp<PrecompileColorShader>();
}

sk_sp<PrecompileShader> PrecompileShaders::Color(sk_sp<SkColorSpace>) {
    return sk_make_sp<PrecompileColorShader>();
}

class PrecompileBlendShader final : public PrecompileShader {
public:
    PrecompileBlendShader(PrecompileBlenderList&& blenders,
                          SkSpan<const sk_sp<PrecompileShader>> dsts,
                          SkSpan<const sk_sp<PrecompileShader>> srcs)
            : fBlenderOptions(std::move(blenders))
            , fDstOptions(dsts.begin(), dsts.end())
            , fSrcOptions(srcs.begin(), srcs.end()) {
        fNumDstCombos = sum_combos_rust<PrecompileShader>(fDstOptions);
        fNumSrcCombos = sum_combos_rust<PrecompileShader>(fSrcOptions);
    }

private:
    int numChildCombinations() const override {
        return fBlenderOptions.numCombinations() * fNumDstCombos * fNumSrcCombos;
    }

    std::tuple<int, int, int> getChildCombinations(int desiredCombination) const {
        SkASSERT(desiredCombination < this->numCombinations());
        int32_t dst = 0;
        int32_t src = 0;
        int32_t blend = 0;
        skia_rs_graphite_precompile_decompose_blend_shader(
                desiredCombination, fNumDstCombos, fNumSrcCombos, &dst, &src, &blend);
        SkASSERT(blend < fBlenderOptions.numCombinations());
        return {dst, src, blend};
    }

    bool isOpaque(int desiredCombination) const override {
        auto [desiredDstCombination, desiredSrcCombination, desiredBlendCombination] =
                this->getChildCombinations(desiredCombination);
        auto [dst, dstCombination] =
                select_option_rust<PrecompileShader>(fDstOptions, desiredDstCombination);
        auto [src, srcCombination] =
                select_option_rust<PrecompileShader>(fSrcOptions, desiredSrcCombination);
        auto [blender, blenderCombination] = fBlenderOptions.selectOption(desiredBlendCombination);
        if (blender->priv().asBlendMode()) {
            const bool srcIsOpaque = src->priv().isOpaque(srcCombination);
            const bool dstIsOpaque = dst->priv().isOpaque(dstCombination);
            return skia_rs_graphite_precompile_blend_shader_mode_is_opaque(
                    static_cast<int32_t>(*blender->priv().asBlendMode()),
                    srcIsOpaque,
                    dstIsOpaque);
        } else {
            const SkRuntimeEffect* blendEffect =
                    GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kBlend);
            return SkRuntimeEffectPriv::AlwaysOpaque(blendEffect);
        }
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        auto [desiredDstCombination, desiredSrcCombination, desiredBlendCombination] =
                this->getChildCombinations(desiredCombination);

        auto [blender, blenderCombination] = fBlenderOptions.selectOption(desiredBlendCombination);
        if (blender->priv().asBlendMode()) {
            BlendComposeBlock::BeginBlock(keyContext);
        } else {
            const SkRuntimeEffect* blendEffect =
                    GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kBlend);
            RuntimeEffectBlock::BeginBlock(keyContext, {sk_ref_sp(blendEffect)});
        }

        AddToKey<PrecompileShader>(keyContext, fSrcOptions, desiredSrcCombination);
        AddToKey<PrecompileShader>(keyContext, fDstOptions, desiredDstCombination);

        if (blender->priv().asBlendMode()) {
            SkASSERT(blenderCombination == 0);
            AddBlendMode(keyContext, *blender->priv().asBlendMode());
        } else {
            blender->priv().addToKey(keyContext, blenderCombination);
        }

        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    PrecompileBlenderList fBlenderOptions;
    std::vector<sk_sp<PrecompileShader>> fDstOptions;
    std::vector<sk_sp<PrecompileShader>> fSrcOptions;

    int fNumDstCombos;
    int fNumSrcCombos;
};

sk_sp<PrecompileShader> PrecompileShaders::Blend(SkSpan<const sk_sp<PrecompileBlender>> blenders,
                                                 SkSpan<const sk_sp<PrecompileShader>> dsts,
                                                 SkSpan<const sk_sp<PrecompileShader>> srcs) {
    return sk_make_sp<PrecompileBlendShader>(PrecompileBlenderList(blenders), dsts, srcs);
}

sk_sp<PrecompileShader> PrecompileShaders::Blend(SkSpan<const SkBlendMode> blendModes,
                                                 SkSpan<const sk_sp<PrecompileShader>> dsts,
                                                 SkSpan<const sk_sp<PrecompileShader>> srcs) {
    return sk_make_sp<PrecompileBlendShader>(PrecompileBlenderList(blendModes), dsts, srcs);
}

class PrecompileCoordClampShader final : public PrecompileShader {
public:
    PrecompileCoordClampShader(SkSpan<const sk_sp<PrecompileShader>> shaders)
            : fShaders(shaders.begin(), shaders.end()) {
        fNumShaderCombos = sum_combos_rust<PrecompileShader>(fShaders);
    }

private:
    int numChildCombinations() const override { return fNumShaderCombos; }

    bool isOpaque(int desiredCombination) const override {
        auto [child, childOption] =
                select_option_rust<PrecompileShader>(fShaders, desiredCombination);
        return child->priv().isOpaque(childOption);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < fNumShaderCombos);

        constexpr SkRect kIgnored{0, 0, 256, 256};
        CoordClampShaderBlock::CoordClampData data(kIgnored);

        CoordClampShaderBlock::BeginBlock(keyContext, data);
        AddToKey<PrecompileShader>(keyContext, fShaders, desiredCombination);
        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    std::vector<sk_sp<PrecompileShader>> fShaders;
    int fNumShaderCombos;
};

sk_sp<PrecompileShader> PrecompileShaders::CoordClamp(SkSpan<const sk_sp<PrecompileShader>> input) {
    return sk_make_sp<PrecompileCoordClampShader>(input);
}

// ============================================================================
// PrecompileImageShader
// ============================================================================

PrecompileImageShader::PrecompileImageShader(SkEnumBitMask<ImageShaderFlags> flags,
                                             SkSpan<const SkColorInfo> colorInfos,
                                             SkSpan<const SkTileMode> tileModes,
                                             bool raw)
        : fNumExtraSamplingTilingCombos(
                  skia_rs_graphite_precompile_image_extra_combos(flags.value()))
        , fColorInfos([&]() -> std::vector<SkColorInfo> {
            int32_t kind = skia_rs_graphite_precompile_image_default_color_infos(
                    !colorInfos.empty(), raw, flags.value());
            switch (kind) {
                case 0:
                    return std::vector<SkColorInfo>(colorInfos.begin(), colorInfos.end());
                case 1:
                    return RawImageDefaultColorInfos();
                case 2:
                    return DefaultColorInfos();
                case 3:
                    return NonAlphaOnlyDefaultColorInfos();
                default:
                    SkUNREACHABLE;
            }
        }())
        , fTileModes(std::vector<SkTileMode>(tileModes.begin(), tileModes.end()))
        , fUseDstColorInfo(!colorInfos.empty())
        , fRaw(raw) {}

void PrecompileImageShader::setImmutableSamplerInfo(const ImmutableSamplerInfo& samplerInfo) {
    fImmutableSamplerInfo = samplerInfo;
}

bool PrecompileImageShader::isOpaque(int desiredCombination) const {
    SkASSERT(this->numChildCombinations() == 1);
    SkASSERT(desiredCombination < this->numIntrinsicCombinations());

    const int desiredColorInfo = skia_rs_graphite_precompile_image_color_info_index(
            desiredCombination,
            static_cast<int32_t>(fTileModes.size()),
            fNumExtraSamplingTilingCombos);
    SkASSERT(desiredColorInfo < static_cast<int>(fColorInfos.size()));

    return fColorInfos[desiredColorInfo].isOpaque();
}

int PrecompileImageShader::numIntrinsicCombinations() const {
    return skia_rs_graphite_precompile_image_num_intrinsic(
            static_cast<int32_t>(fColorInfos.size()),
            static_cast<int32_t>(fTileModes.size()),
            fNumExtraSamplingTilingCombos);
}

void PrecompileImageShader::addToKey(const KeyContext& keyContext, int desiredCombination) const {
    SkASSERT(this->numChildCombinations() == 1);
    SkASSERT(desiredCombination < this->numIntrinsicCombinations());

    skia_private::STArray<8, int32_t> rawTileModes;
    rawTileModes.reserve_exact(fTileModes.size());
    for (SkTileMode tm : fTileModes) {
        rawTileModes.push_back(static_cast<int32_t>(tm));
    }

    ImageShaderComboParamsFfi params = {};
    skia_rs_graphite_precompile_decompose_image_shader(desiredCombination,
                                                       rawTileModes.data(),
                                                       rawTileModes.size(),
                                                       fNumExtraSamplingTilingCombos,
                                                       &params);
    SkASSERT(params.color_info_index < static_cast<int>(fColorInfos.size()));

    static constexpr SkSamplingOptions kDefaultCubicSampling(SkCubicResampler::Mitchell());
    static constexpr SkSamplingOptions kDefaultSampling(SkFilterMode::kLinear);
    static constexpr SkRect kSubset = SkRect::MakeWH(1.0f, 1.0f);
    static constexpr SkISize kHWTileableSize = SkISize::Make(1, 1);
    static constexpr SkISize kShaderTileableSize = SkISize::Make(2, 2);

    const SkTileMode tileMode = static_cast<SkTileMode>(params.tile_mode);
    const SkISize imgSize = params.hw_tiled ? kHWTileableSize : kShaderTileableSize;
    const SkSamplingOptions sampling =
            params.cubic_sampled ? kDefaultCubicSampling : kDefaultSampling;

    const ImageShaderBlock::ImageData imgData(
            sampling, tileMode, tileMode, imgSize, kSubset, fImmutableSamplerInfo);

    const SkColorInfo& colorInfo = fColorInfos[params.color_info_index];
    const bool alphaOnly = SkColorTypeIsAlphaOnly(colorInfo.colorType());

    const Caps* caps = keyContext.caps();
    TextureFormat format = TextureInfoPriv::ViewFormat(caps->getDefaultSampledTextureInfo(
            colorInfo.colorType(), Mipmapped::kNo, Protected::kNo, Renderable::kNo));
    Swizzle readSwizzle = ReadSwizzleForColorType(colorInfo.colorType(), format);

    ColorSpaceTransformBlock::ColorSpaceTransformData colorXformData(readSwizzle);
    colorXformData.fIsAlphaOnly = alphaOnly;

    if (!fRaw) {
        const SkColorSpace* dstColorSpace = sk_srgb_singleton();
        SkAlphaType dstAT = colorInfo.alphaType();
        if (fUseDstColorInfo) {
            dstColorSpace = keyContext.dstColorInfo().colorSpace();
            dstAT = keyContext.dstColorInfo().alphaType();
        }
        colorXformData.fSteps = SkColorSpaceXformSteps(
                colorInfo.colorSpace(), colorInfo.alphaType(), dstColorSpace, dstAT);

        if (alphaOnly && !(keyContext.flags() & KeyGenFlags::kDisableAlphaOnlyImageColorization)) {
            Blend(keyContext,
                  /* addBlendToKey= */ [&]() -> void {
                      AddFixedBlendMode(keyContext, SkBlendMode::kDstIn);
                  },
                  /* addSrcToKey= */ [&]() -> void {
                      Compose(keyContext,
                              /* addInnerToKey= */ [&]() -> void {
                                  ImageShaderBlock::AddBlock(keyContext, imgData);
                              },
                              /* addOuterToKey= */ [&]() -> void {
                                  ColorSpaceTransformBlock::AddBlock(keyContext, colorXformData);
                              });
                  },
                  /* addDstToKey= */ [&]() -> void {
                      RGBPaintColorBlock::AddBlock(keyContext);
                  });
            return;
        }
    }

    Compose(keyContext,
            /* addInnerToKey= */ [&]() -> void {
                ImageShaderBlock::AddBlock(keyContext, imgData);
            },
            /* addOuterToKey= */ [&]() -> void {
                ColorSpaceTransformBlock::AddBlock(keyContext, colorXformData);
            });
}

sk_sp<PrecompileShader> PrecompileShaders::Image(ImageShaderFlags shaderFlags,
                                                 SkSpan<const SkColorInfo> colorInfos,
                                                 SkSpan<const SkTileMode> tileModes) {
    return PrecompileShaders::LocalMatrix({{sk_make_sp<PrecompileImageShader>(
            shaderFlags, colorInfos, tileModes, /* raw= */ false)}});
}

sk_sp<PrecompileShader> PrecompileShaders::Image(SkSpan<const SkColorInfo> colorInfos,
                                                 SkSpan<const SkTileMode> tileModes) {
    return Image(ImageShaderFlags::kAll, colorInfos, tileModes);
}

sk_sp<PrecompileShader> PrecompileShaders::RawImage(ImageShaderFlags shaderFlags,
                                                    SkSpan<const SkColorInfo> colorInfos,
                                                    SkSpan<const SkTileMode> tileModes) {
    SkEnumBitMask<ImageShaderFlags> newFlags = static_cast<ImageShaderFlags>(
            skia_rs_graphite_precompile_raw_image_flags(static_cast<uint16_t>(shaderFlags)));
    return PrecompileShaders::LocalMatrix({{sk_make_sp<PrecompileImageShader>(
            newFlags, colorInfos, tileModes, /* raw= */ true)}});
}

// ============================================================================
// PrecompileYUVImageShader
// ============================================================================

class PrecompileYUVImageShader : public PrecompileShader {
public:
    PrecompileYUVImageShader(SkEnumBitMask<YUVImageShaderFlags> shaderFlags,
                             SkSpan<const SkColorInfo> colorInfos)
            : fColorInfos(!colorInfos.empty()
                                  ? std::vector<SkColorInfo>(colorInfos.begin(), colorInfos.end())
                                  : PrecompileImageShader::NonAlphaOnlyDefaultColorInfos())
            , fUseDstColorSpace(!colorInfos.empty()) {
        fNumTilingModes = static_cast<int>(
                skia_rs_graphite_precompile_setup_yuv_tiling_modes(shaderFlags.value(), fTilingModes));
        SkASSERT(fNumTilingModes == SkPopCount(shaderFlags.value()));
        SkASSERT(fNumTilingModes <= kMaxTilingModes);
    }

private:
    inline static constexpr int kMaxTilingModes = 4;

    int numIntrinsicCombinations() const override {
        return fNumTilingModes * static_cast<int>(fColorInfos.size());
    }

    bool isOpaque(int desiredCombination) const override {
        SkASSERT(desiredCombination < this->numIntrinsicCombinations());
        YuvShaderComboParamsFfi params = {};
        skia_rs_graphite_precompile_decompose_yuv_shader(
                desiredCombination, fTilingModes, fNumTilingModes, &params);
        return fColorInfos[params.color_info_index].isOpaque();
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < this->numIntrinsicCombinations());

        YuvShaderComboParamsFfi params = {};
        skia_rs_graphite_precompile_decompose_yuv_shader(
                desiredCombination, fTilingModes, fNumTilingModes, &params);
        SkASSERT(params.color_info_index < static_cast<int>(fColorInfos.size()));

        static constexpr SkSamplingOptions kDefaultCubicSampling(SkCubicResampler::Mitchell());
        static constexpr SkSamplingOptions kDefaultSampling;

        YUVImageShaderBlock::ImageData imgData(
                params.cubic_sampled ? kDefaultCubicSampling : kDefaultSampling,
                SkTileMode::kClamp,
                static_cast<SkTileMode>(params.tile_mode_y),
                /* imgSize= */ {1, 1},
                /* subset= */ params.empty_subset ? SkRect::MakeEmpty() : SkRect::MakeWH(1, 1));

        static constexpr SkV4 kRedChannel{1.f, 0.f, 0.f, 0.f};
        imgData.fChannelSelect[0] = kRedChannel;
        imgData.fChannelSelect[1] = kRedChannel;
        if (!params.force_channel2_swizzle) {
            imgData.fChannelSelect[2] = kRedChannel;
        } else {
            imgData.fChannelSelect[2] = {0.f, 1.f, 0.f, 0.f};
        }
        imgData.fChannelSelect[3] = kRedChannel;

        imgData.fYUVtoRGBMatrix.setAll(1, 0, 0, 0, 1, 0, 0, 0, 0);
        imgData.fYUVtoRGBTranslate = {0, 0, 0};

        const SkColorInfo& colorInfo = fColorInfos[params.color_info_index];

        const Caps* caps = keyContext.caps();
        TextureFormat format = TextureInfoPriv::ViewFormat(caps->getDefaultSampledTextureInfo(
                colorInfo.colorType(), Mipmapped::kNo, Protected::kNo, Renderable::kNo));
        Swizzle readSwizzle = ReadSwizzleForColorType(colorInfo.colorType(), format);
        ColorSpaceTransformBlock::ColorSpaceTransformData colorXformData(readSwizzle);

        const SkColorSpace* dstColorSpace =
                fUseDstColorSpace ? keyContext.dstColorInfo().colorSpace() : sk_srgb_singleton();
        colorXformData.fSteps = SkColorSpaceXformSteps(
                colorInfo.colorSpace(), colorInfo.alphaType(), dstColorSpace, colorInfo.alphaType());

        Compose(keyContext,
                /* addInnerToKey= */ [&]() -> void {
                    YUVImageShaderBlock::AddBlock(keyContext, imgData);
                },
                /* addOuterToKey= */ [&]() -> void {
                    ColorSpaceTransformBlock::AddBlock(keyContext, colorXformData);
                });
    }

    const std::vector<SkColorInfo> fColorInfos;
    const bool fUseDstColorSpace;
    int fNumTilingModes;
    int32_t fTilingModes[kMaxTilingModes];
};

sk_sp<PrecompileShader> PrecompileShaders::YUVImage(YUVImageShaderFlags shaderFlags,
                                                    SkSpan<const SkColorInfo> colorInfos) {
    return PrecompileShaders::LocalMatrix(
            {{sk_make_sp<PrecompileYUVImageShader>(shaderFlags, colorInfos)}});
}

// ============================================================================
// PrecompilePerlinNoiseShader
// ============================================================================

class PrecompilePerlinNoiseShader final : public PrecompileShader {
public:
    PrecompilePerlinNoiseShader() {}

private:
    bool isOpaque(int /*desiredCombination*/) const override { return false; }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination == 0);
        static const PerlinNoiseShaderBlock::PerlinNoiseData kIgnoredNoiseData(
                PerlinNoiseShaderBlock::Type::kFractalNoise, {0.0f, 0.0f}, 2, {1, 1});
        PerlinNoiseShaderBlock::AddBlock(keyContext, kIgnoredNoiseData);
    }
};

sk_sp<PrecompileShader> PrecompileShaders::MakeFractalNoise() {
    return sk_make_sp<PrecompilePerlinNoiseShader>();
}

sk_sp<PrecompileShader> PrecompileShaders::MakeTurbulence() {
    return sk_make_sp<PrecompilePerlinNoiseShader>();
}

// ============================================================================
// PrecompileGradientShader
// ============================================================================

namespace {

sk_sp<SkColorSpace> get_gradient_intermediate_cs_rust(SkColorSpace* dstColorSpace,
                                                      SkGradient::Interpolation interpolation) {
    constexpr SkPoint pts[2] = {{0.f, 0.f}, {1.f, 0.f}};
    constexpr SkColor4f colors[2] = {SkColors::kBlack, SkColors::kWhite};
    constexpr float pos[2] = {0.f, 1.f};
    SkLinearGradient shader(pts, {{colors, pos, SkTileMode::kClamp, nullptr}, interpolation});

    SkColor4fXformer xformedColors(&shader, dstColorSpace);
    return xformedColors.fIntermediateColorSpace;
}

} // anonymous namespace

class PrecompileGradientShader final : public PrecompileShader {
public:
    PrecompileGradientShader(SkShaderBase::GradientType type,
                             SkEnumBitMask<GradientShaderFlags> flags,
                             const SkGradient::Interpolation& interpolation)
            : fType(type), fInterpolation(interpolation) {
        fNumStopVariants = static_cast<int>(
                skia_rs_graphite_precompile_setup_gradient_stops(flags.value(), fStopVariants));
        SkASSERT(fNumStopVariants == SkPopCount(flags.value()));
        SkASSERT(fNumStopVariants <= kMaxStopVariants);
    }

private:
    inline static constexpr int kMaxStopVariants = 3;

    int numIntrinsicCombinations() const override {
        return skia_rs_graphite_precompile_gradient_num_intrinsic(fNumStopVariants);
    }

    bool isOpaque(int desiredCombination) const override {
        SkASSERT(desiredCombination < this->numIntrinsicCombinations());
        return skia_rs_graphite_precompile_gradient_is_opaque(desiredCombination, fNumStopVariants);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(this->numChildCombinations() == 1);
        SkASSERT(desiredCombination < this->numIntrinsicCombinations());

        bool gradUsesStorage = keyContext.caps()->storageBufferSupport();
        int stopCount = skia_rs_graphite_precompile_gradient_stop_count(
                desiredCombination, fStopVariants, fNumStopVariants);
        GradientShaderBlocks::GradientData gradData(fType, stopCount, gradUsesStorage);

        sk_sp<SkColorSpace> intermediateCS = get_gradient_intermediate_cs_rust(
                keyContext.dstColorInfo().colorSpace(), fInterpolation);
        const SkColorSpace* dstCS = keyContext.dstColorInfo().colorSpace()
                                            ? keyContext.dstColorInfo().colorSpace()
                                            : sk_srgb_singleton();

        ColorSpaceTransformBlock::ColorSpaceTransformData csData(
                intermediateCS.get(), kPremul_SkAlphaType, dstCS, kPremul_SkAlphaType);

        Compose(keyContext,
                /* addInnerToKey= */ [&]() -> void {
                    GradientShaderBlocks::AddBlock(keyContext, gradData);
                },
                /* addOuterToKey= */ [&]() -> void {
                    ColorSpaceTransformBlock::AddBlock(keyContext, csData);
                });
    }

    const SkShaderBase::GradientType fType;
    const SkGradient::Interpolation fInterpolation;

    int fNumStopVariants = 0;
    int32_t fStopVariants[kMaxStopVariants];
};

sk_sp<PrecompileShader> PrecompileShaders::LinearGradient(
        GradientShaderFlags flags, SkGradient::Interpolation interpolation) {
    sk_sp<PrecompileShader> s = sk_make_sp<PrecompileGradientShader>(
            SkShaderBase::GradientType::kLinear, flags, interpolation);
    return PrecompileShaders::LocalMatrix({{std::move(s)}});
}

sk_sp<PrecompileShader> PrecompileShaders::RadialGradient(
        GradientShaderFlags flags, SkGradient::Interpolation interpolation) {
    sk_sp<PrecompileShader> s = sk_make_sp<PrecompileGradientShader>(
            SkShaderBase::GradientType::kRadial, flags, interpolation);
    return PrecompileShaders::LocalMatrix({{std::move(s)}});
}

sk_sp<PrecompileShader> PrecompileShaders::SweepGradient(
        GradientShaderFlags flags, SkGradient::Interpolation interpolation) {
    sk_sp<PrecompileShader> s = sk_make_sp<PrecompileGradientShader>(
            SkShaderBase::GradientType::kSweep, flags, interpolation);
    return PrecompileShaders::LocalMatrix({{std::move(s)}});
}

sk_sp<PrecompileShader> PrecompileShaders::TwoPointConicalGradient(
        GradientShaderFlags flags, SkGradient::Interpolation interpolation) {
    sk_sp<PrecompileShader> s = sk_make_sp<PrecompileGradientShader>(
            SkShaderBase::GradientType::kConical, flags, interpolation);
    return PrecompileShaders::LocalMatrix({{std::move(s)}});
}

// ============================================================================
// Picture & LocalMatrix
// ============================================================================

sk_sp<PrecompileShader> PrecompileShaders::Picture() {
    return PrecompileShadersPriv::LocalMatrixBothVariants({{PrecompileShaders::Image()}});
}

sk_sp<PrecompileShader> PrecompileShadersPriv::Picture(bool withLM) {
    sk_sp<PrecompileShader> s = PrecompileShaders::Image();
    if (withLM) {
        return PrecompileShaders::LocalMatrix({{std::move(s)}});
    }
    return s;
}

class PrecompileLocalMatrixShader final : public PrecompileShader {
public:
    enum class Flags {
        kNone = 0b00,
        kIsPerspective = 0b01,
        kIncludeWithOutVariant = 0b10,
    };

    PrecompileLocalMatrixShader(SkSpan<const sk_sp<PrecompileShader>> wrapped,
                                SkEnumBitMask<Flags> flags = Flags::kNone)
            : fWrapped(wrapped.begin(), wrapped.end()), fFlags(flags) {
        fNumWrappedCombos = sum_combos_rust<PrecompileShader>(fWrapped);
    }

    SkSpan<const sk_sp<PrecompileShader>> getWrapped() const { return fWrapped; }
    SkEnumBitMask<Flags> getFlags() const { return fFlags; }

private:
    bool isALocalMatrixShader() const override { return true; }

    int numIntrinsicCombinations() const override {
        return skia_rs_graphite_precompile_lm_num_intrinsic(static_cast<uint32_t>(fFlags.value()));
    }

    int numChildCombinations() const override { return fNumWrappedCombos; }

    std::pair<bool, int> getChildCombinations(int desiredCombination) const {
        SkASSERT(desiredCombination < this->numCombinations());
        bool withLM = false;
        int32_t wrapped = 0;
        skia_rs_graphite_precompile_decompose_lm(
                desiredCombination, static_cast<uint32_t>(fFlags.value()), &withLM, &wrapped);
        SkASSERT(wrapped < fNumWrappedCombos);
        return {withLM, wrapped};
    }

    bool isConstant(int desiredCombination) const override {
        auto [_, desiredWrappedCombination] = this->getChildCombinations(desiredCombination);
        auto [wrapped, wrappedCombination] =
                select_option_rust<PrecompileShader>(fWrapped, desiredWrappedCombination);
        return wrapped->priv().isConstant(wrappedCombination);
    }

    bool isOpaque(int desiredCombination) const override {
        auto [_, desiredWrappedCombination] = this->getChildCombinations(desiredCombination);
        auto [wrapped, wrappedCombination] =
                select_option_rust<PrecompileShader>(fWrapped, desiredWrappedCombination);
        return wrapped->priv().isOpaque(wrappedCombination);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        auto [withLM, desiredWrappedCombination] = this->getChildCombinations(desiredCombination);

        if (withLM) {
            SkMatrix matrix = SkMatrix::I();
            if (fFlags & Flags::kIsPerspective) {
                matrix.setPerspX(0.1f);
            }
            LocalMatrixShaderBlock::BeginBlock(keyContext, matrix);
        }

        AddToKey<PrecompileShader>(keyContext, fWrapped, desiredWrappedCombination);

        if (withLM) {
            keyContext.paintParamsKeyBuilder()->endBlock();
        }
    }

    std::vector<sk_sp<PrecompileShader>> fWrapped;
    int fNumWrappedCombos;
    SkEnumBitMask<Flags> fFlags;
};

sk_sp<PrecompileShader> PrecompileShaders::LocalMatrix(
        SkSpan<const sk_sp<PrecompileShader>> wrapped, bool isPerspective) {
    return sk_make_sp<PrecompileLocalMatrixShader>(
            std::move(wrapped),
            isPerspective ? PrecompileLocalMatrixShader::Flags::kIsPerspective
                          : PrecompileLocalMatrixShader::Flags::kNone);
}

sk_sp<PrecompileShader> PrecompileShadersPriv::LocalMatrixBothVariants(
        SkSpan<const sk_sp<PrecompileShader>> wrapped) {
    return sk_make_sp<PrecompileLocalMatrixShader>(
            std::move(wrapped), PrecompileLocalMatrixShader::Flags::kIncludeWithOutVariant);
}

sk_sp<PrecompileShader> PrecompileShader::makeWithLocalMatrix(bool isPerspective) const {
    if (this->priv().isALocalMatrixShader()) {
        auto thisAsLMShader = static_cast<const PrecompileLocalMatrixShader*>(this);
        uint32_t newFlags = 0;
        if (skia_rs_graphite_precompile_collapse_lm_flags(
                    static_cast<uint32_t>(thisAsLMShader->getFlags().value()),
                    isPerspective,
                    &newFlags)) {
            return sk_make_sp<PrecompileLocalMatrixShader>(
                    thisAsLMShader->getWrapped(),
                    static_cast<PrecompileLocalMatrixShader::Flags>(newFlags));
        }
        return sk_ref_sp(this);
    }

    return PrecompileShaders::LocalMatrix({{sk_ref_sp(this)}}, isPerspective);
}

// ============================================================================
// PrecompileColorFilterShader
// ============================================================================

class PrecompileColorFilterShader final : public PrecompileShader {
public:
    PrecompileColorFilterShader(SkSpan<const sk_sp<PrecompileShader>> shaders,
                                SkSpan<const sk_sp<PrecompileColorFilter>> colorFilters)
            : fShaders(shaders.begin(), shaders.end())
            , fColorFilters(colorFilters.begin(), colorFilters.end()) {
        fNumShaderCombos = sum_combos_rust<PrecompileShader>(fShaders);
        fNumColorFilterCombos = sum_combos_rust<PrecompileColorFilter>(fColorFilters);
    }

private:
    int numChildCombinations() const override { return fNumShaderCombos * fNumColorFilterCombos; }

    std::pair<int, int> getChildCombinations(int desiredCombination) const {
        SkASSERT(desiredCombination < this->numCombinations());
        int32_t shader = 0;
        int32_t cf = 0;
        skia_rs_graphite_precompile_decompose_cf_shader(
                desiredCombination, fNumShaderCombos, &shader, &cf);
        SkASSERT(cf < fNumColorFilterCombos);
        return {shader, cf};
    }

    bool isOpaque(int desiredCombination) const override {
        auto [desiredShaderCombination, desiredColorFilterCombination] =
                this->getChildCombinations(desiredCombination);
        auto [shader, shaderCombination] =
                select_option_rust<PrecompileShader>(fShaders, desiredShaderCombination);
        auto [filter, filterCombination] = select_option_rust<PrecompileColorFilter>(
                fColorFilters, desiredColorFilterCombination);
        return shader->priv().isOpaque(shaderCombination) &&
               filter->priv().isAlphaUnchanged(filterCombination);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        auto [desiredShaderCombination, desiredColorFilterCombination] =
                this->getChildCombinations(desiredCombination);
        Compose(keyContext,
                /* addInnerToKey= */ [&]() -> void {
                    AddToKey<PrecompileShader>(keyContext, fShaders, desiredShaderCombination);
                },
                /* addOuterToKey= */ [&]() -> void {
                    AddToKey<PrecompileColorFilter>(
                            keyContext, fColorFilters, desiredColorFilterCombination);
                });
    }

    std::vector<sk_sp<PrecompileShader>> fShaders;
    std::vector<sk_sp<PrecompileColorFilter>> fColorFilters;
    int fNumShaderCombos;
    int fNumColorFilterCombos;
};

sk_sp<PrecompileShader> PrecompileShaders::ColorFilter(
        SkSpan<const sk_sp<PrecompileShader>> shaders,
        SkSpan<const sk_sp<PrecompileColorFilter>> colorFilters) {
    return sk_make_sp<PrecompileColorFilterShader>(std::move(shaders), std::move(colorFilters));
}

// ============================================================================
// PrecompileWorkingColorSpaceShader
// ============================================================================

class PrecompileWorkingColorSpaceShader final : public PrecompileShader {
public:
    PrecompileWorkingColorSpaceShader(
            SkSpan<const sk_sp<PrecompileShader>> shaders,
            SkSpan<const std::pair<sk_sp<SkColorSpace>, sk_sp<SkColorSpace>>> colorSpaces)
            : fShaders(shaders.begin(), shaders.end())
            , fColorSpaces(colorSpaces.begin(), colorSpaces.end()) {
        if (colorSpaces.empty()) {
            fColorSpaces.push_back({nullptr, nullptr});
        }
        fNumShaderCombos = sum_combos_rust<PrecompileShader>(fShaders);
    }

    PrecompileWorkingColorSpaceShader(SkSpan<const sk_sp<PrecompileShader>> shaders,
                                      SkSpan<const sk_sp<SkColorSpace>> inputSpaces,
                                      SkSpan<const sk_sp<SkColorSpace>> outputSpaces)
            : fShaders(shaders.begin(), shaders.end()) {
        static const sk_sp<SkColorSpace> kNullCS;
        SkSpan<const sk_sp<SkColorSpace>> nullSpan{&kNullCS, 1};
        if (inputSpaces.empty()) {
            inputSpaces = nullSpan;
        }
        if (outputSpaces.empty()) {
            outputSpaces = nullSpan;
        }

        fColorSpaces.reserve(inputSpaces.size() * outputSpaces.size());
        for (const sk_sp<SkColorSpace>& iCS : inputSpaces) {
            for (const sk_sp<SkColorSpace>& oCS : outputSpaces) {
                fColorSpaces.push_back({iCS, oCS});
            }
        }

        fNumShaderCombos = sum_combos_rust<PrecompileShader>(fShaders);
    }

private:
    int numChildCombinations() const override {
        return fNumShaderCombos * static_cast<int>(fColorSpaces.size());
    }

    bool isOpaque(int desiredCombination) const override {
        int32_t desiredShaderCombination = 0;
        int32_t desiredColorSpaceCombination = 0;
        skia_rs_graphite_precompile_decompose_wcs_shader(desiredCombination,
                                                         fNumShaderCombos,
                                                         &desiredShaderCombination,
                                                         &desiredColorSpaceCombination);
        auto [child, childCombination] =
                select_option_rust<PrecompileShader>(fShaders, desiredShaderCombination);
        return child->priv().isOpaque(childCombination);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < this->numCombinations());

        int32_t desiredShaderCombination = 0;
        int32_t desiredColorSpaceCombination = 0;
        skia_rs_graphite_precompile_decompose_wcs_shader(desiredCombination,
                                                         fNumShaderCombos,
                                                         &desiredShaderCombination,
                                                         &desiredColorSpaceCombination);
        SkASSERT(desiredColorSpaceCombination < static_cast<int>(fColorSpaces.size()));

        if (!fColorSpaces[desiredColorSpaceCombination].first &&
            !fColorSpaces[desiredColorSpaceCombination].second) {
            AddToKey<PrecompileShader>(keyContext, fShaders, desiredShaderCombination);
            return;
        }

        const SkColorInfo& dstInfo = keyContext.dstColorInfo();
        const SkAlphaType dstAT = dstInfo.alphaType();
        sk_sp<SkColorSpace> dstCS = dstInfo.refColorSpace();
        if (!dstCS) {
            dstCS = SkColorSpace::MakeSRGB();
        }

        sk_sp<SkColorSpace> inputCS = fColorSpaces[desiredColorSpaceCombination].first;
        if (!inputCS) {
            inputCS = dstCS;
        }
        sk_sp<SkColorSpace> outputCS = fColorSpaces[desiredColorSpaceCombination].second;
        if (!outputCS) {
            outputCS = inputCS;
        }

        KeyContext csContext{keyContext, KeyGenFlags::kSpecializeColorSpaceXform};
        const SkAlphaType workingAT = dstAT;
        KeyContext workingContext =
                csContext.withColorInfo({dstInfo.colorType(), workingAT, inputCS});

        Compose(csContext,
                /* addInnerToKey= */ [&]() -> void {
                    AddToKey<PrecompileShader>(workingContext, fShaders, desiredShaderCombination);
                },
                /* addOuterToKey= */ [&]() -> void {
                    ColorSpaceTransformBlock::ColorSpaceTransformData data(
                            outputCS.get(), workingAT, dstCS.get(), dstAT);
                    ColorSpaceTransformBlock::AddBlock(csContext, data);
                });
    }

    std::vector<sk_sp<PrecompileShader>> fShaders;
    std::vector<std::pair<sk_sp<SkColorSpace>, sk_sp<SkColorSpace>>> fColorSpaces;
    int fNumShaderCombos;
};

sk_sp<PrecompileShader> PrecompileShaders::WorkingColorSpace(
        SkSpan<const sk_sp<PrecompileShader>> shaders,
        SkSpan<const sk_sp<SkColorSpace>> inputSpaces,
        SkSpan<const sk_sp<SkColorSpace>> outputSpaces) {
    return sk_make_sp<PrecompileWorkingColorSpaceShader>(
            std::move(shaders), std::move(inputSpaces), std::move(outputSpaces));
}

sk_sp<PrecompileShader> PrecompileShaders::WorkingColorSpaceExplicit(
        SkSpan<const sk_sp<PrecompileShader>> shaders,
        SkSpan<const std::pair<sk_sp<SkColorSpace>, sk_sp<SkColorSpace>>> inputAndOutputSpaces) {
    return sk_make_sp<PrecompileWorkingColorSpaceShader>(
            std::move(shaders), std::move(inputAndOutputSpaces));
}

// ============================================================================
// PrecompileCTMShader
// ============================================================================

class PrecompileCTMShader final : public PrecompileShader {
public:
    PrecompileCTMShader(SkSpan<const sk_sp<PrecompileShader>> wrapped)
            : fWrapped(wrapped.begin(), wrapped.end()) {
        fNumWrappedCombos = sum_combos_rust<PrecompileShader>(fWrapped);
    }

    bool isConstant(int desiredCombination) const override {
        SkASSERT(desiredCombination < fNumWrappedCombos);
        auto [child, childCombination] =
                select_option_rust<PrecompileShader>(fWrapped, desiredCombination);
        return child->priv().isConstant(childCombination);
    }

    bool isOpaque(int desiredCombination) const override {
        SkASSERT(desiredCombination < fNumWrappedCombos);
        auto [child, childCombination] =
                select_option_rust<PrecompileShader>(fWrapped, desiredCombination);
        return child->priv().isOpaque(childCombination);
    }

private:
    int numChildCombinations() const override { return fNumWrappedCombos; }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < fNumWrappedCombos);

        LocalMatrixShaderBlock::LMShaderData kIgnoredLMShaderData(SkMatrix::I());
        LocalMatrixShaderBlock::BeginBlock(keyContext, kIgnoredLMShaderData);
        AddToKey<PrecompileShader>(keyContext, fWrapped, desiredCombination);
        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    std::vector<sk_sp<PrecompileShader>> fWrapped;
    int fNumWrappedCombos;
};

sk_sp<PrecompileShader> PrecompileShadersPriv::CTM(SkSpan<const sk_sp<PrecompileShader>> wrapped) {
    return sk_make_sp<PrecompileCTMShader>(std::move(wrapped));
}

// ============================================================================
// Private ImageFilter-backing PrecompileShaders (Blur, MatrixConv, Morphology,
// Displacement, Lighting)
// ============================================================================

class PrecompileBlurShader final : public PrecompileShader {
public:
    PrecompileBlurShader(sk_sp<PrecompileShader> wrapped) : fWrapped(std::move(wrapped)) {
        fNumWrappedCombos = fWrapped->priv().numCombinations();
    }

private:
    inline static constexpr int kNumIntrinsicCombinations = 12;

    int numIntrinsicCombinations() const override { return kNumIntrinsicCombinations; }
    int numChildCombinations() const override { return fNumWrappedCombos; }

    bool isOpaque(int /*desiredCombination*/) const override {
        const SkRuntimeEffect* effect = GetKnownRuntimeEffect(StableKey::k1DBlur4);
        return SkRuntimeEffectPriv::AlwaysOpaque(effect);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < this->numCombinations());
        uint32_t rawStableKey = 0;
        int32_t desiredWrappedCombination = 0;
        skia_rs_graphite_precompile_decompose_blur_shader(
                desiredCombination, &rawStableKey, &desiredWrappedCombination);
        SkASSERT(desiredWrappedCombination < fNumWrappedCombos);

        const SkRuntimeEffect* effect =
                GetKnownRuntimeEffect(static_cast<StableKey>(rawStableKey));
        SkASSERT(effect->children().size() == 1);

        RuntimeEffectBlock::BeginBlock(keyContext, {sk_ref_sp(effect)});
        fWrapped->priv().addToKey(keyContext.forRuntimeEffect(effect, /*child=*/0),
                                  desiredWrappedCombination);
        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    sk_sp<PrecompileShader> fWrapped;
    int fNumWrappedCombos;
};

sk_sp<PrecompileShader> PrecompileShadersPriv::Blur(sk_sp<PrecompileShader> wrapped) {
    return sk_make_sp<PrecompileBlurShader>(std::move(wrapped));
}

class PrecompileMatrixConvolutionShader final : public PrecompileShader {
public:
    PrecompileMatrixConvolutionShader(sk_sp<PrecompileShader> wrapped)
            : fWrapped(std::move(wrapped)) {
        fNumWrappedCombos = fWrapped->priv().numCombinations();
        fRawImageShader = PrecompileShaders::RawImage();
        fNumRawImageShaderCombos = fRawImageShader->priv().numCombinations();
    }

private:
    int numIntrinsicCombinations() const override {
        return skia_rs_graphite_precompile_mc_num_intrinsic(fNumRawImageShaderCombos);
    }

    int numChildCombinations() const override { return fNumWrappedCombos; }

    bool isOpaque(int /*desiredCombination*/) const override {
        const SkRuntimeEffect* effect = GetKnownRuntimeEffect(StableKey::kMatrixConvUniforms);
        return SkRuntimeEffectPriv::AlwaysOpaque(effect);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        MatrixConvComboParamsFfi params = {};
        skia_rs_graphite_precompile_decompose_mc_shader(
                desiredCombination, fNumWrappedCombos, &params);
        SkASSERT(!params.uses_texture || params.texture_combo < fNumRawImageShaderCombos);

        const SkRuntimeEffect* effect =
                GetKnownRuntimeEffect(static_cast<StableKey>(params.stable_key));

        RuntimeEffectBlock::BeginBlock(keyContext, {sk_ref_sp(effect)});
        fWrapped->priv().addToKey(keyContext.forRuntimeEffect(effect, /*child=*/0),
                                  params.wrapped_combo);
        if (params.uses_texture) {
            SkASSERT(effect->children().size() == 2);
            fRawImageShader->priv().addToKey(keyContext.forRuntimeEffect(effect, /*child=*/1),
                                             params.texture_combo);
        } else {
            SkASSERT(effect->children().size() == 1);
        }
        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    sk_sp<PrecompileShader> fWrapped;
    int fNumWrappedCombos;
    sk_sp<PrecompileShader> fRawImageShader;
    int fNumRawImageShaderCombos;
};

sk_sp<PrecompileShader> PrecompileShadersPriv::MatrixConvolution(
        sk_sp<skgpu::graphite::PrecompileShader> wrapped) {
    return sk_make_sp<PrecompileMatrixConvolutionShader>(std::move(wrapped));
}

class PrecompileMorphologyShader final : public PrecompileShader {
public:
    PrecompileMorphologyShader(sk_sp<PrecompileShader> wrapped, StableKey stableKey)
            : fWrapped(std::move(wrapped)), fStableKey(stableKey) {
        fNumWrappedCombos = fWrapped->priv().numCombinations();
        SkASSERT(stableKey == StableKey::kLinearMorphology ||
                 stableKey == StableKey::kSparseMorphology);
    }

private:
    int numChildCombinations() const override { return fNumWrappedCombos; }

    bool isOpaque(int /*desiredCombination*/) const override {
        const SkRuntimeEffect* effect = GetKnownRuntimeEffect(fStableKey);
        return SkRuntimeEffectPriv::AlwaysOpaque(effect);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < fNumWrappedCombos);
        const SkRuntimeEffect* effect = GetKnownRuntimeEffect(fStableKey);
        SkASSERT(effect->children().size() == 1);

        RuntimeEffectBlock::BeginBlock(keyContext, {sk_ref_sp(effect)});
        fWrapped->priv().addToKey(keyContext.forRuntimeEffect(effect, /*child=*/0),
                                  desiredCombination);
        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    sk_sp<PrecompileShader> fWrapped;
    int fNumWrappedCombos;
    StableKey fStableKey;
};

sk_sp<PrecompileShader> PrecompileShadersPriv::LinearMorphology(sk_sp<PrecompileShader> wrapped) {
    return sk_make_sp<PrecompileMorphologyShader>(std::move(wrapped), StableKey::kLinearMorphology);
}

sk_sp<PrecompileShader> PrecompileShadersPriv::SparseMorphology(sk_sp<PrecompileShader> wrapped) {
    return sk_make_sp<PrecompileMorphologyShader>(std::move(wrapped), StableKey::kSparseMorphology);
}

class PrecompileDisplacementShader final : public PrecompileShader {
public:
    PrecompileDisplacementShader(sk_sp<PrecompileShader> displacement, sk_sp<PrecompileShader> color)
            : fDisplacement(std::move(displacement)), fColor(std::move(color)) {
        fNumDisplacementCombos = fDisplacement->priv().numCombinations();
        fNumColorCombos = fColor->priv().numCombinations();
    }

private:
    int numChildCombinations() const override { return fNumDisplacementCombos * fNumColorCombos; }

    bool isOpaque(int /*desiredCombination*/) const override {
        const SkRuntimeEffect* effect = GetKnownRuntimeEffect(StableKey::kDisplacement);
        return SkRuntimeEffectPriv::AlwaysOpaque(effect);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < this->numChildCombinations());
        int32_t desiredDisplacementCombination = 0;
        int32_t desiredColorCombination = 0;
        skia_rs_graphite_precompile_decompose_disp_shader(desiredCombination,
                                                          fNumDisplacementCombos,
                                                          &desiredDisplacementCombination,
                                                          &desiredColorCombination);
        SkASSERT(desiredColorCombination < fNumColorCombos);

        const SkRuntimeEffect* effect = GetKnownRuntimeEffect(StableKey::kDisplacement);
        SkASSERT(effect->children().size() == 2);

        RuntimeEffectBlock::BeginBlock(keyContext, {sk_ref_sp(effect)});
        fDisplacement->priv().addToKey(keyContext.forRuntimeEffect(effect, /*child=*/0),
                                       desiredDisplacementCombination);
        fColor->priv().addToKey(keyContext.forRuntimeEffect(effect, /*child=*/1),
                                desiredColorCombination);
        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    sk_sp<PrecompileShader> fDisplacement;
    int fNumDisplacementCombos;
    sk_sp<PrecompileShader> fColor;
    int fNumColorCombos;
};

sk_sp<PrecompileShader> PrecompileShadersPriv::Displacement(sk_sp<PrecompileShader> displacement,
                                                            sk_sp<PrecompileShader> color) {
    return sk_make_sp<PrecompileDisplacementShader>(std::move(displacement), std::move(color));
}

class PrecompileLightingShader final : public PrecompileShader {
public:
    PrecompileLightingShader(sk_sp<PrecompileShader> wrapped) : fWrapped(std::move(wrapped)) {
        fNumWrappedCombos = fWrapped->priv().numCombinations();
    }

private:
    int numChildCombinations() const override { return fNumWrappedCombos; }

    bool isOpaque(int /*desiredCombination*/) const override {
        const SkRuntimeEffect* lightingEffect = GetKnownRuntimeEffect(StableKey::kLighting);
        return SkRuntimeEffectPriv::AlwaysOpaque(lightingEffect);
    }

    void addToKey(const KeyContext& keyContext, int desiredCombination) const override {
        SkASSERT(desiredCombination < fNumWrappedCombos);

        const SkRuntimeEffect* normalEffect = GetKnownRuntimeEffect(StableKey::kNormal);
        const SkRuntimeEffect* lightingEffect = GetKnownRuntimeEffect(StableKey::kLighting);
        SkASSERT(normalEffect->children().size() == 1 && lightingEffect->children().size() == 1);

        KeyContext lightingContext = keyContext.forRuntimeEffect(lightingEffect, /*child=*/0);
        KeyContext normalContext = lightingContext.forRuntimeEffect(normalEffect, /*child=*/0);

        RuntimeEffectBlock::BeginBlock(keyContext, {sk_ref_sp(lightingEffect)});
        RuntimeEffectBlock::BeginBlock(lightingContext, {sk_ref_sp(normalEffect)});
        fWrapped->priv().addToKey(normalContext, desiredCombination);
        keyContext.paintParamsKeyBuilder()->endBlock();
        keyContext.paintParamsKeyBuilder()->endBlock();
    }

    sk_sp<PrecompileShader> fWrapped;
    int fNumWrappedCombos;
};

sk_sp<PrecompileShader> PrecompileShadersPriv::Lighting(sk_sp<PrecompileShader> wrapped) {
    return sk_make_sp<PrecompileLightingShader>(std::move(wrapped));
}

} // namespace skgpu::graphite
