/*
 * Safe Rust bridge for all 31 effect and layer-style source files in
 * modules/skottie/src/effects/ (Phase 5.18 `skia-rs-skottie-effects`,
 * //modules/skottie:skottie):
 *
 *   BlackAndWhiteEffect.cpp
 *   BrightnessContrastEffect.cpp
 *   BulgeEffect.cpp
 *   CCTonerEffect.cpp
 *   ColorOverlayStyles.cpp
 *   CornerPinEffect.cpp
 *   DirectionalBlur.cpp
 *   DisplacementMapEffect.cpp
 *   DropShadowEffect.cpp
 *   Effects.cpp
 *   FillEffect.cpp
 *   FractalNoiseEffect.cpp
 *   GaussianBlurEffect.cpp
 *   GlowStyles.cpp
 *   GradientEffect.cpp
 *   HueSaturationEffect.cpp
 *   InvertEffect.cpp
 *   LevelsEffect.cpp
 *   LinearWipeEffect.cpp
 *   MotionTileEffect.cpp
 *   RadialWipeEffect.cpp
 *   ShadowStyles.cpp
 *   SharpenEffect.cpp
 *   ShiftChannelsEffect.cpp
 *   SkSLEffect.cpp
 *   SphereEffect.cpp
 *   ThresholdEffect.cpp
 *   TintEffect.cpp
 *   TransformEffect.cpp
 *   TritoneEffect.cpp
 *   VenetianBlindsEffect.cpp
 *
 * All effect/style dispatch tables, color matrix/LUT/transfer computations,
 * geometric/blur/shadow/glow/wipe/tile/transform/sphere/fractal-noise/bulge/
 * displacement parameter math, and SkSL shader source constants execute in
 * safe `#![forbid(unsafe_code)]` Rust (`skia-rs-skottie-effects`).
 */

#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkData.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTileMode.h"
#include "include/effects/SkColorMatrix.h"
#include "include/effects/SkGradient.h"
#include "include/effects/SkImageFilters.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkLog.h"
#include "include/private/SkTo.h"
#include "modules/jsonreader/SkJSONReader.h"
#include "modules/skottie/include/Skottie.h"
#include "modules/skottie/include/SkottieProperty.h"
#include "modules/skottie/src/Adapter.h"
#include "modules/skottie/src/Composition.h"
#include "modules/skottie/src/Layer.h"
#include "modules/skottie/src/SkottieJson.h"
#include "modules/skottie/src/SkottiePriv.h"
#include "modules/skottie/src/SkottieValue.h"
#include "modules/skottie/src/Transform.h"
#include "modules/skottie/src/animator/Animator.h"
#include "modules/skottie/src/effects/Effects.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/sksg/include/SkSGColorFilter.h"
#include "modules/sksg/include/SkSGGradient.h"
#include "modules/sksg/include/SkSGNode.h"
#include "modules/sksg/include/SkSGOpacityEffect.h"
#include "modules/sksg/include/SkSGPaint.h"
#include "modules/sksg/include/SkSGRenderEffect.h"
#include "modules/sksg/include/SkSGRenderNode.h"
#include "modules/sksg/include/SkSGTransform.h"

#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

namespace sksg {
class InvalidationController;
}

extern "C" {

struct FfiBrightnessContrastParams {
    float legacy_matrix[20];
    float contrast_coeffs[3];
    float brightness_coeff;
    bool  is_legacy;
    bool  has_brightness;
    bool  has_contrast;
};

struct FfiHueSaturationParams {
    float hue_matrix[20];
    float light_matrix[20];
    float chroma_scale;
    bool  active;
    bool  has_hue;
    bool  has_sat;
    bool  has_light;
};

struct FfiDropShadowParams {
    uint32_t color_argb;
    float    offset_x;
    float    offset_y;
    float    sigma;
    bool     shadow_only;
};

struct FfiGlowStyleParams {
    float mask_cm[20];
    float choke_cm[20];
    float color_cm[20];
    float sigma;
    bool  requires_alpha_choke;
    bool  is_inner;
};

struct FfiLinearWipeParams {
    uint32_t kind;
    float    pts[4];
    float    pos[2];
};

struct FfiMotionTileParams {
    float tile_rect[4];
    float output_rect[4];
    float phase_shift[2];
    float mask_pts[4];
    bool  has_phase;
};

struct FfiRadialWipeParams {
    uint32_t kind;
    float    start_angle;
    float    end_angle;
    float    mask_sigma;
    bool     swap_colors;
};

struct FfiShadowStyleParams {
    float cm[20];
    float sigma;
    float offset_x;
    float offset_y;
    bool  has_offset;
    bool  is_inner;
};

struct FfiVenetianBlindsParams {
    uint32_t kind;
    float    g01;
    float    g23;
    float    pos[4];
    float    pts[4];
};

struct FfiBulgeUniforms {
    float center[2];
    float radius[2];
    float radius_inv[2];
    float h;
    float rcp_r;
    float rcp_asin_inv_r;
    float selector;
    bool  active;
};

struct FfiDisplacementUniforms {
    float selector_matrix[16];
    float selector_offset[4];
    float displ_matrix[9];
    bool  active;
    bool  displ_tile_repeat;
};

struct FfiFractalNoiseInput {
    float offset[2];
    float sub_offset[2];
    float fractal_type;
    float noise_type;
    float rotation;
    float uniform_scaling;
    float scale;
    float scale_width;
    float scale_height;
    float complexity;
    float sub_influence;
    float sub_scale;
    float sub_rotation;
    float evolution;
    float cycle_evolution;
    float cycle_revolutions;
    float random_seed;
};

struct FfiFractalNoiseOutput {
    float    noise_planes[2];
    float    noise_weight;
    float    octaves;
    float    persistence;
    uint32_t filter;
    uint32_t fractal;
    float    shader_matrix[9];
    float    sub_matrix_uniform[9];
};

struct FfiSphereInput {
    float offset[2];
    float radius;
    float rot_x;
    float rot_y;
    float rot_z;
    float rot_order;
    float render;
    float light_color[3];
    float light_intensity;
    float light_height;
    float light_direction;
    float ambient;
    float diffuse;
    float specular;
    float roughness;
};

struct FfiSphereOutput {
    float    center[2];
    float    radius;
    uint32_t side;
    float    rot_matrix[9];
    float    light_vec[3];
    float    light_color[3];
    float    ambient_light;
    float    diffuse_light;
    float    specular_light;
    float    specular_exp;
    float    bounds_ltrb[4];
    bool     has_fancy_light;
};

int32_t skia_rs_skottie_effects_find_effect(const uint8_t* mn_ptr, size_t mn_len, int32_t legacy_ty);
int32_t skia_rs_skottie_effects_find_style(int32_t style_ty);

const uint8_t* skia_rs_skottie_effects_sksl_source(uint32_t id, size_t* out_len);
size_t skia_rs_skottie_effects_build_fractal_noise_sksl(size_t bin_idx, uint32_t filter,
                                                        uint32_t fractal, uint8_t* out_buf,
                                                        size_t cap);
size_t skia_rs_skottie_effects_build_sphere_sksl(bool fancy_light, uint8_t* out_buf, size_t cap);

void skia_rs_skottie_effects_black_and_white(const float* in_coeffs, float* out_coeffs);
void skia_rs_skottie_effects_brightness_contrast(float brightness, float contrast, float use_legacy,
                                                 FfiBrightnessContrastParams* out);
void skia_rs_skottie_effects_cc_toner(float tone, uint32_t shadows, uint32_t darktones,
                                      uint32_t midtones, uint32_t brights, uint32_t highlights,
                                      float blend, uint32_t* out_colors, float* out_weight);
void skia_rs_skottie_effects_color_overlay(float r, float g, float b, float a, float opacity_pct,
                                           float* out_matrix);
uint32_t skia_rs_skottie_effects_fill_color(float r, float g, float b, float a, float opacity);
void skia_rs_skottie_effects_hue_saturation(float chan_ctrl, float master_hue, float master_sat,
                                            float master_light, FfiHueSaturationParams* out);
void skia_rs_skottie_effects_invert(float channel, float* out_matrix, bool* out_is_hsl);
bool skia_rs_skottie_effects_levels_build_lut(float in_black, float in_white, float out_black,
                                              float out_white, float gamma, float clip_black,
                                              float clip_white, uint8_t* out_lut);
uint8_t skia_rs_skottie_effects_easy_levels_mask(float channel);
void skia_rs_skottie_effects_shift_channels(float r, float g, float b, float a, float* out_matrix,
                                            bool* out_expand);
float skia_rs_skottie_effects_tint_weight(float amount);
float skia_rs_skottie_effects_tritone_weight(float blend_amount);

void skia_rs_skottie_effects_corner_pin(float layer_w, float layer_h, float ul_x, float ul_y,
                                        float ur_x, float ur_y, float ll_x, float ll_y,
                                        float lr_x, float lr_y, float* out_src, float* out_dst);
void skia_rs_skottie_effects_directional_blur(float direction, float blur_length, float* out_rot,
                                              float* out_neg_rot, float* out_sigma_x);
void skia_rs_skottie_effects_drop_shadow(uint32_t color_argb, float opacity, float direction,
                                         float distance, float softness, float shadow_only,
                                         FfiDropShadowParams* out);
void skia_rs_skottie_effects_gaussian_blur(float blurriness, float dimensions, float repeat_edge,
                                           float* out_sigma_x, float* out_sigma_y,
                                           bool* out_repeat);
void skia_rs_skottie_effects_glow_style(bool is_inner, float r, float g, float b, float a,
                                        float opacity_pct, float size, float inner_source,
                                        float choke_pct, FfiGlowStyleParams* out);
void skia_rs_skottie_effects_gradient_ramp(float shape, float start_x, float start_y, float end_x,
                                           float end_y, bool* out_is_linear, float* out_end_radius);
void skia_rs_skottie_effects_linear_wipe(float completion, float angle_deg, float feather,
                                         float layer_w, float layer_h, FfiLinearWipeParams* out);
void skia_rs_skottie_effects_motion_tile(float layer_w, float layer_h, float cx, float cy,
                                         float tile_w, float tile_h, float output_w, float output_h,
                                         float phase, bool horizontal_phase,
                                         FfiMotionTileParams* out);
void skia_rs_skottie_effects_radial_wipe(float completion, float start_angle, float wipe,
                                         float feather, FfiRadialWipeParams* out);
void skia_rs_skottie_effects_shadow_style(bool is_inner, float r, float g, float b, float a,
                                          float opacity_pct, float angle_deg, float size,
                                          float distance, FfiShadowStyleParams* out);
void skia_rs_skottie_effects_sharpen_kernel(float amount, float* out_kernel);
void skia_rs_skottie_effects_transform(float opacity_pct, float uniform_scale, float scale_w,
                                       float scale_h, float* out_opacity, float* out_scale_x,
                                       float* out_scale_y);
void skia_rs_skottie_effects_venetian_blinds(float completion, float direction, float width,
                                             float feather, float layer_w, float layer_h,
                                             FfiVenetianBlindsParams* out);

void skia_rs_skottie_effects_bulge(float cx, float cy, float rx, float ry, float height,
                                   FfiBulgeUniforms* out);
uint32_t skia_rs_skottie_effects_displacement_to_pos(float v);
uint32_t skia_rs_skottie_effects_displacement_to_selector(float v);
void skia_rs_skottie_effects_displacement(uint32_t x_sel, uint32_t y_sel, float scale_x,
                                          float scale_y, uint32_t pos, float child_w, float child_h,
                                          float displ_w, float displ_h,
                                          FfiDisplacementUniforms* out);
size_t skia_rs_skottie_effects_fractal_noise_bin(float octaves, uint32_t* out_loops);
void skia_rs_skottie_effects_fractal_noise(const FfiFractalNoiseInput* inp,
                                           FfiFractalNoiseOutput* out);
void skia_rs_skottie_effects_sphere(const FfiSphereInput* inp, FfiSphereOutput* out);
int32_t skia_rs_skottie_effects_sksl_prop_kind(int32_t ty);
bool skia_rs_skottie_effects_sksl_uniform_copy_valid(int32_t meta_count, size_t data_len,
                                                     size_t meta_offset, size_t total_bytes);

}  // extern "C"

namespace skottie {
namespace internal {

namespace {

static SkString rust_sksl_source(uint32_t id) {
    size_t len = 0;
    const uint8_t* ptr = skia_rs_skottie_effects_sksl_source(id, &len);
    SkASSERT(ptr && len > 0);
    return SkString(reinterpret_cast<const char*>(ptr), len);
}

static SkColorMatrix to_color_matrix(const float m[20]) {
    SkColorMatrix cm;
    cm.setRowMajor(m);
    return cm;
}

using Mat3Array = std::array<float, 9>;

// ============================================================================
// 1. BlackAndWhiteEffect.cpp
// ============================================================================

static sk_sp<SkRuntimeEffect> make_black_and_white_effect() {
    static const SkRuntimeEffect* effect =
            SkRuntimeEffect::MakeForColorFilter(rust_sksl_source(0)).effect.release();
    SkASSERT(effect);
    return sk_ref_sp(effect);
}

class BlackAndWhiteAdapter final : public DiscardableAdapterBase<BlackAndWhiteAdapter,
                                                                 sksg::ExternalColorFilter> {
public:
    BlackAndWhiteAdapter(const skjson::ArrayValue& jprops,
                         const AnimationBuilder& abuilder,
                         sk_sp<sksg::RenderNode> layer)
        : INHERITED(sksg::ExternalColorFilter::Make(std::move(layer)))
        , fEffect(make_black_and_white_effect()) {
        SkASSERT(fEffect);

        enum : size_t {
            kReds_Index     = 0,
            kYellows_Index  = 1,
            kGreens_Index   = 2,
            kCyans_Index    = 3,
            kBlues_Index    = 4,
            kMagentas_Index = 5,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kReds_Index,     fCoeffs[0])
            .bind(kYellows_Index,  fCoeffs[1])
            .bind(kGreens_Index,   fCoeffs[2])
            .bind(kCyans_Index,    fCoeffs[3])
            .bind(kBlues_Index,    fCoeffs[4])
            .bind(kMagentas_Index, fCoeffs[5]);
    }

private:
    void onSync() override {
        float normalized_coeffs[6];
        skia_rs_skottie_effects_black_and_white(fCoeffs, normalized_coeffs);

        this->node()->setColorFilter(
                fEffect->makeColorFilter(SkData::MakeWithCopy(normalized_coeffs,
                                                              sizeof(normalized_coeffs))));
    }

    const sk_sp<SkRuntimeEffect> fEffect;
    ScalarValue                  fCoeffs[6];

    using INHERITED = DiscardableAdapterBase<BlackAndWhiteAdapter, sksg::ExternalColorFilter>;
};

// ============================================================================
// 2. BrightnessContrastEffect.cpp
// ============================================================================

class BrightnessContrastAdapter final : public DiscardableAdapterBase<BrightnessContrastAdapter,
                                                                      sksg::ExternalColorFilter> {
public:
    BrightnessContrastAdapter(const skjson::ArrayValue& jprops,
                              const AnimationBuilder& abuilder,
                              sk_sp<sksg::RenderNode> layer)
        : INHERITED(sksg::ExternalColorFilter::Make(std::move(layer)))
        , fBrightnessEffect(SkRuntimeEffect::MakeForColorFilter(rust_sksl_source(2)).effect)
        , fContrastEffect(SkRuntimeEffect::MakeForColorFilter(rust_sksl_source(1)).effect) {
        SkASSERT(fBrightnessEffect);
        SkASSERT(fContrastEffect);

        enum : size_t {
            kBrightness_Index = 0,
            kContrast_Index   = 1,
            kUseLegacy_Index  = 2,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kBrightness_Index, fBrightness)
            .bind(kContrast_Index,   fContrast)
            .bind(kUseLegacy_Index,  fUseLegacy);
    }

private:
    void onSync() override {
        FfiBrightnessContrastParams p;
        skia_rs_skottie_effects_brightness_contrast(fBrightness, fContrast, fUseLegacy, &p);

        if (p.is_legacy) {
            this->node()->setColorFilter(SkColorFilters::Matrix(p.legacy_matrix));
            return;
        }

        sk_sp<SkColorFilter> b_eff = p.has_brightness
                ? fBrightnessEffect->makeColorFilter(
                        SkData::MakeWithCopy(&p.brightness_coeff, sizeof(p.brightness_coeff)))
                : nullptr;
        sk_sp<SkColorFilter> c_eff = p.has_contrast
                ? fContrastEffect->makeColorFilter(
                        SkData::MakeWithCopy(p.contrast_coeffs, sizeof(p.contrast_coeffs)))
                : nullptr;

        this->node()->setColorFilter(SkColorFilters::Compose(std::move(c_eff), std::move(b_eff)));
    }

    const sk_sp<SkRuntimeEffect> fBrightnessEffect,
                                 fContrastEffect;

    ScalarValue fBrightness = 0,
                fContrast   = 0,
                fUseLegacy  = 0;

    using INHERITED = DiscardableAdapterBase<BrightnessContrastAdapter, sksg::ExternalColorFilter>;
};

// ============================================================================
// 3. BulgeEffect.cpp
// ============================================================================

static sk_sp<SkRuntimeEffect> bulge_effect() {
    static const SkRuntimeEffect* effect =
            SkRuntimeEffect::MakeForShader(rust_sksl_source(5), {}).effect.release();
    SkASSERT(effect);
    return sk_ref_sp(effect);
}

class BulgeNode final : public sksg::CustomRenderNode {
public:
    explicit BulgeNode(sk_sp<RenderNode> child, const SkSize& child_size)
        : INHERITED({std::move(child)})
        , fChildSize(child_size) {}

    SG_ATTRIBUTE(Center, SkPoint,  fCenter)
    SG_ATTRIBUTE(Radius, SkVector, fRadius)
    SG_ATTRIBUTE(Height, float,    fHeight)

private:
    sk_sp<SkShader> contentShader() {
        if (!fContentShader || this->hasChildrenInval()) {
            const auto& child = this->children()[0];
            child->revalidate(nullptr, SkMatrix::I());

            SkPictureRecorder recorder;
            child->render(recorder.beginRecording(SkRect::MakeSize(fChildSize)));

            fContentShader = recorder.finishRecordingAsPicture()
                    ->makeShader(SkTileMode::kRepeat, SkTileMode::kRepeat, SkFilterMode::kLinear,
                                 nullptr, nullptr);
        }
        return fContentShader;
    }

    sk_sp<SkShader> buildEffectShader() {
        FfiBulgeUniforms u;
        skia_rs_skottie_effects_bulge(fCenter.fX, fCenter.fY, fRadius.fX, fRadius.fY, fHeight, &u);
        if (!u.active) {
            return nullptr;
        }

        SkRuntimeShaderBuilder builder(bulge_effect());
        builder.uniform("u_center")      = SkPoint{u.center[0], u.center[1]};
        builder.uniform("u_radius")      = SkVector{u.radius[0], u.radius[1]};
        builder.uniform("u_radius_inv")  = SkVector{u.radius_inv[0], u.radius_inv[1]};
        builder.uniform("u_h")           = u.h;
        builder.uniform("u_rcpR")        = u.rcp_r;
        builder.uniform("u_rcpAsinInvR") = u.rcp_asin_inv_r;
        builder.uniform("u_selector")    = u.selector;

        builder.child("u_layer") = this->contentShader();
        return builder.makeShader();
    }

    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        const auto& child = this->children()[0];
        fEffectShader = this->buildEffectShader();
        return child->revalidate(ic, ctm);
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        if (fHeight == 0) {
            this->children()[0]->render(canvas, ctx);
            return;
        }
        const auto& bounds = this->bounds();
        const auto local_ctx = ScopedRenderContext(canvas, ctx)
                .setIsolation(bounds, canvas->getTotalMatrix(), true);

        canvas->saveLayer(&bounds, nullptr);

        SkPaint effect_paint;
        effect_paint.setShader(fEffectShader);
        effect_paint.setBlendMode(SkBlendMode::kSrcOver);

        canvas->drawPaint(effect_paint);
    }

    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }

    sk_sp<SkShader> fEffectShader;
    sk_sp<SkShader> fContentShader;
    const SkSize    fChildSize;

    SkPoint  fCenter = {0, 0};
    SkVector fRadius = {0, 0};
    float    fHeight = 0;

    using INHERITED = sksg::CustomRenderNode;
};

class BulgeEffectAdapter final : public DiscardableAdapterBase<BulgeEffectAdapter, BulgeNode> {
public:
    BulgeEffectAdapter(const skjson::ArrayValue& jprops,
                       const AnimationBuilder& abuilder,
                       sk_sp<BulgeNode> node)
        : INHERITED(std::move(node)) {
        enum : size_t {
            kHorizontalRadius_Index = 0,
            kVerticalRadius_Index   = 1,
            kBulgeCenter_Index      = 2,
            kBulgeHeight_Index      = 3,
        };
        EffectBinder(jprops, abuilder, this)
            .bind(kHorizontalRadius_Index, fHorizontalRadius)
            .bind(kVerticalRadius_Index,   fVerticalRadius)
            .bind(kBulgeCenter_Index,      fCenter)
            .bind(kBulgeHeight_Index,      fBulgeHeight);
    }

private:
    void onSync() override {
        auto n = this->node();
        n->setCenter({fCenter.x, fCenter.y});
        n->setRadius({fHorizontalRadius, fVerticalRadius});
        n->setHeight(fBulgeHeight);
    }

    Vec2Value   fCenter;
    ScalarValue fHorizontalRadius,
                fVerticalRadius,
                fBulgeHeight;

    using INHERITED = DiscardableAdapterBase<BulgeEffectAdapter, BulgeNode>;
};

// ============================================================================
// 4. CCTonerEffect.cpp
// ============================================================================

class CCTonerAdapter final : public DiscardableAdapterBase<CCTonerAdapter,
                                                           sksg::GradientColorFilter> {
public:
    CCTonerAdapter(const skjson::ArrayValue& jprops,
                   sk_sp<sksg::RenderNode> layer,
                   const AnimationBuilder& abuilder,
                   std::vector<sk_sp<sksg::Color>> colorNodes)
        : INHERITED(sksg::GradientColorFilter::Make(std::move(layer), colorNodes))
        , fColorNodes(std::move(colorNodes)) {
        enum : size_t {
            kTone_Index        = 0,
            kHiColor_Index     = 1,
            kBrightColor_Index = 2,
            kMidColor_Index    = 3,
            kDarkColor_Index   = 4,
            kShadowColor_Index = 5,
            kBlendAmount_Index = 6,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kTone_Index,        fTone)
            .bind(kHiColor_Index,     fHighlights)
            .bind(kBrightColor_Index, fBrights)
            .bind(kMidColor_Index,    fMidtones)
            .bind(kDarkColor_Index,   fDarktones)
            .bind(kShadowColor_Index, fShadows);
    }

private:
    void onSync() override {
        uint32_t colors[5];
        float weight = 1.0f;
        skia_rs_skottie_effects_cc_toner(
                fTone,
                static_cast<SkColor>(fShadows),
                static_cast<SkColor>(fDarktones),
                static_cast<SkColor>(fMidtones),
                static_cast<SkColor>(fBrights),
                static_cast<SkColor>(fHighlights),
                fBlend,
                colors,
                &weight);

        for (size_t i = 0; i < 5; ++i) {
            fColorNodes.at(i)->setColor(colors[i]);
        }
        this->node()->setWeight(weight);
    }

    const std::vector<sk_sp<sksg::Color>> fColorNodes;

    ScalarValue fTone = 0;
    ColorValue  fHighlights,
                fBrights,
                fMidtones,
                fDarktones,
                fShadows;
    ScalarValue fBlend = 0;

    using INHERITED = DiscardableAdapterBase<CCTonerAdapter, sksg::GradientColorFilter>;
};

// ============================================================================
// 5. ColorOverlayStyles.cpp
// ============================================================================

class ColorOverlayAdapter final
        : public DiscardableAdapterBase<ColorOverlayAdapter, sksg::ExternalImageFilter> {
public:
    ColorOverlayAdapter(const skjson::ObjectValue& jstyle, const AnimationBuilder& abuilder) {
        this->bind(abuilder, jstyle["c"],  fColor);
        this->bind(abuilder, jstyle["so"], fOpacity);
    }

private:
    void onSync() override {
        const auto color = static_cast<SkColor4f>(fColor);
        float cm_vals[20];
        skia_rs_skottie_effects_color_overlay(
                color.fR, color.fG, color.fB, color.fA, fOpacity, cm_vals);
        this->node()->setImageFilter(
                SkImageFilters::ColorFilter(SkColorFilters::Matrix(to_color_matrix(cm_vals)),
                                            nullptr));
    }

    ColorValue  fColor;
    ScalarValue fOpacity = 100;

    using INHERITED = DiscardableAdapterBase<ColorOverlayAdapter, sksg::ExternalImageFilter>;
};

// ============================================================================
// 6. CornerPinEffect.cpp
// ============================================================================

class CornerPinAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<CornerPinAdapter> Make(const skjson::ArrayValue& jprops,
                                        const AnimationBuilder& abuilder,
                                        const SkSize& layer_size) {
        return sk_sp<CornerPinAdapter>(new CornerPinAdapter(jprops, abuilder, layer_size));
    }

    auto& node() const { return fMatrixNode; }

private:
    CornerPinAdapter(const skjson::ArrayValue& jprops,
                     const AnimationBuilder& abuilder,
                     const SkSize& layer_size)
        : fMatrixNode(sksg::Matrix<SkMatrix>::Make(SkMatrix::I()))
        , fLayerSize(layer_size) {
        enum : size_t {
            kUpperLeft_Index  = 0,
            kUpperRight_Index = 1,
            kLowerLeft_Index  = 2,
            kLowerRight_Index = 3,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kUpperLeft_Index,  fUL)
            .bind(kUpperRight_Index, fUR)
            .bind(kLowerLeft_Index,  fLL)
            .bind(kLowerRight_Index, fLR);
    }

    void onSync() override {
        float src_f[8], dst_f[8];
        skia_rs_skottie_effects_corner_pin(
                fLayerSize.width(), fLayerSize.height(),
                fUL.x, fUL.y, fUR.x, fUR.y, fLL.x, fLL.y, fLR.x, fLR.y,
                src_f, dst_f);

        const SkPoint src[4] = {
            {src_f[0], src_f[1]}, {src_f[2], src_f[3]},
            {src_f[4], src_f[5]}, {src_f[6], src_f[7]},
        };
        const SkPoint dst[4] = {
            {dst_f[0], dst_f[1]}, {dst_f[2], dst_f[3]},
            {dst_f[4], dst_f[5]}, {dst_f[6], dst_f[7]},
        };

        if (auto m = SkMatrix::PolyToPoly(src, dst)) {
            fMatrixNode->setMatrix(*m);
        }
    }

    const sk_sp<sksg::Matrix<SkMatrix>> fMatrixNode;
    const SkSize                        fLayerSize;

    Vec2Value fUL = {0, 0},
              fLL = {0, 0},
              fUR = {0, 0},
              fLR = {0, 0};
};

// ============================================================================
// 7. DirectionalBlur.cpp
// ============================================================================

class DirectionalBlurAdapter final : public DiscardableAdapterBase<DirectionalBlurAdapter,
                                                                   sksg::ExternalImageFilter> {
public:
    DirectionalBlurAdapter(const skjson::ArrayValue& jprops, const AnimationBuilder& abuilder)
        : INHERITED(sksg::ExternalImageFilter::Make()) {
        enum : size_t {
            kDirection_Index  = 0,
            kBlurLength_Index = 1,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kDirection_Index,  fDirection)
            .bind(kBlurLength_Index, fBlurLength);
    }

private:
    void onSync() override {
        float rot = 0, neg_rot = 0, sigma_x = 0;
        skia_rs_skottie_effects_directional_blur(fDirection, fBlurLength, &rot, &neg_rot, &sigma_x);

        auto filter = SkImageFilters::MatrixTransform(
                SkMatrix::RotateDeg(rot),
                SkSamplingOptions(SkFilterMode::kLinear),
                SkImageFilters::Blur(
                        sigma_x, 0,
                        SkImageFilters::MatrixTransform(
                                SkMatrix::RotateDeg(neg_rot),
                                SkSamplingOptions(SkFilterMode::kLinear),
                                nullptr)));
        this->node()->setImageFilter(std::move(filter));
    }

    ScalarValue fDirection  = 0;
    ScalarValue fBlurLength = 0;

    using INHERITED = DiscardableAdapterBase<DirectionalBlurAdapter, sksg::ExternalImageFilter>;
};

// ============================================================================
// 8. DisplacementMapEffect.cpp
// ============================================================================

static sk_sp<SkRuntimeEffect> displacement_effect_singleton() {
    static const SkRuntimeEffect* effect =
            SkRuntimeEffect::MakeForShader(rust_sksl_source(6)).effect.release();
    SkASSERT(effect);
    return sk_ref_sp(effect);
}

class DisplacementNode final : public sksg::CustomRenderNode {
public:
    ~DisplacementNode() override {
        this->unobserveInval(fDisplSource);
    }

    static sk_sp<DisplacementNode> Make(sk_sp<RenderNode> child,
                                        const SkSize& child_size,
                                        sk_sp<RenderNode> displ,
                                        const SkSize& displ_size) {
        if (!child || !displ) {
            return nullptr;
        }
        return sk_sp<DisplacementNode>(new DisplacementNode(
                std::move(child), child_size, std::move(displ), displ_size));
    }

    SG_ATTRIBUTE(Scale,         SkV2,       fScale)
    SG_ATTRIBUTE(ChildTileMode, SkTileMode, fChildTileMode)
    SG_ATTRIBUTE(Pos,           uint32_t,   fPos)
    SG_ATTRIBUTE(XSelector,     uint32_t,   fXSelector)
    SG_ATTRIBUTE(YSelector,     uint32_t,   fYSelector)
    SG_ATTRIBUTE(ExpandBounds,  bool,       fExpandBounds)

private:
    DisplacementNode(sk_sp<RenderNode> child, const SkSize& child_size,
                     sk_sp<RenderNode> displ, const SkSize& displ_size)
        : INHERITED({std::move(child)})
        , fDisplSource(std::move(displ))
        , fDisplSize(displ_size)
        , fChildSize(child_size) {
        this->observeInval(fDisplSource);
    }

    sk_sp<SkShader> buildEffectShader(sksg::InvalidationController* ic, const SkMatrix& ctm) {
        FfiDisplacementUniforms u;
        skia_rs_skottie_effects_displacement(
                fXSelector, fYSelector, fScale.x, fScale.y, fPos,
                fChildSize.fWidth, fChildSize.fHeight,
                fDisplSize.fWidth, fDisplSize.fHeight,
                &u);
        if (!u.active) {
            return nullptr;
        }

        auto get_content_picture = [](const sk_sp<sksg::RenderNode>& node,
                                      sksg::InvalidationController* ic_, const SkMatrix& ctm_) {
            if (!node) {
                return sk_sp<SkPicture>(nullptr);
            }
            const auto bounds = node->revalidate(ic_, ctm_);
            SkPictureRecorder recorder;
            node->render(recorder.beginRecording(bounds));
            return recorder.finishRecordingAsPicture();
        };

        const auto child_content = get_content_picture(this->children()[0], ic, ctm),
                   displ_content = get_content_picture(fDisplSource, ic, ctm);
        if (!child_content || !displ_content) {
            return nullptr;
        }

        const auto child_tile = SkRect::MakeSize(fChildSize);
        auto child_shader = child_content->makeShader(fChildTileMode,
                                                      fChildTileMode,
                                                      SkFilterMode::kLinear,
                                                      nullptr,
                                                      &child_tile);

        const auto displ_tile = SkRect::MakeSize(fDisplSize);
        const auto displ_mode = u.displ_tile_repeat ? SkTileMode::kRepeat : SkTileMode::kClamp;
        SkMatrix displ_matrix;
        displ_matrix.set9(u.displ_matrix);
        auto displ_shader = displ_content->makeShader(displ_mode,
                                                      displ_mode,
                                                      SkFilterMode::kLinear,
                                                      &displ_matrix,
                                                      &displ_tile);

        SkRuntimeShaderBuilder builder(displacement_effect_singleton());
        builder.child("child") = std::move(child_shader);
        builder.child("displ") = std::move(displ_shader);

        builder.uniform("selector_matrix") = u.selector_matrix;
        builder.uniform("selector_offset") = u.selector_offset;

        return builder.makeShader();
    }

    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        fEffectShader = this->buildEffectShader(ic, ctm);

        auto bounds = this->children()[0]->revalidate(ic, ctm);
        if (fExpandBounds) {
            bounds.outset(std::abs(fScale.x), std::abs(fScale.y));
        }
        return bounds;
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        if (!fEffectShader) {
            this->children()[0]->render(canvas, ctx);
            return;
        }

        auto local_ctx = ScopedRenderContext(canvas, ctx).setIsolation(
                this->bounds(), canvas->getTotalMatrix(), true);
        SkPaint shader_paint;
        shader_paint.setShader(fEffectShader);

        canvas->drawRect(this->bounds(), shader_paint);
    }

    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }

    const sk_sp<sksg::RenderNode> fDisplSource;
    const SkSize                  fDisplSize,
                                  fChildSize;

    sk_sp<SkShader> fEffectShader;

    SkV2       fScale         = {0, 0};
    SkTileMode fChildTileMode = SkTileMode::kDecal;
    uint32_t   fPos           = 0;
    uint32_t   fXSelector     = 0,
               fYSelector     = 0;
    bool       fExpandBounds  = false;

    using INHERITED = sksg::CustomRenderNode;
};

class DisplacementMapAdapter final : public DiscardableAdapterBase<DisplacementMapAdapter,
                                                                   DisplacementNode> {
public:
    DisplacementMapAdapter(const skjson::ArrayValue& jprops,
                           const AnimationBuilder* abuilder,
                           sk_sp<DisplacementNode> node)
        : INHERITED(std::move(node)) {
        EffectBinder(jprops, *abuilder, this)
            .bind(kUseForHorizontal_Index, fHorizontalSelector)
            .bind(kMaxHorizontal_Index,    fMaxHorizontal)
            .bind(kUseForVertical_Index,   fVerticalSelector)
            .bind(kMaxVertical_Index,      fMaxVertical)
            .bind(kMapBehavior_Index,      fMapBehavior)
            .bind(kEdgeBehavior_Index,     fEdgeBehavior)
            .bind(kExpandOutput_Index,     fExpandOutput);
    }

    static EffectBuilder::LayerContent GetDisplacementSource(const skjson::ArrayValue& jprops,
                                                             const EffectBuilder* ebuilder) {
        if (const skjson::ObjectValue* jv = EffectBuilder::GetPropValue(jprops, kMapLayer_Index)) {
            return ebuilder->getLayerContent(ParseDefault((*jv)["k"], -1));
        }
        return {nullptr, {0, 0}};
    }

private:
    enum : size_t {
        kMapLayer_Index         = 0,
        kUseForHorizontal_Index = 1,
        kMaxHorizontal_Index    = 2,
        kUseForVertical_Index   = 3,
        kMaxVertical_Index      = 4,
        kMapBehavior_Index      = 5,
        kEdgeBehavior_Index     = 6,
        kExpandOutput_Index     = 7,
    };

    void onSync() override {
        if (!this->node()) {
            return;
        }
        this->node()->setScale({fMaxHorizontal, fMaxVertical});
        this->node()->setChildTileMode(fEdgeBehavior != 0 ? SkTileMode::kRepeat
                                                          : SkTileMode::kDecal);
        this->node()->setPos(skia_rs_skottie_effects_displacement_to_pos(fMapBehavior));
        this->node()->setXSelector(
                skia_rs_skottie_effects_displacement_to_selector(fHorizontalSelector));
        this->node()->setYSelector(
                skia_rs_skottie_effects_displacement_to_selector(fVerticalSelector));
        this->node()->setExpandBounds(fExpandOutput != 0);
    }

    ScalarValue fHorizontalSelector = 0,
                fVerticalSelector   = 0,
                fMaxHorizontal      = 0,
                fMaxVertical        = 0,
                fMapBehavior        = 0,
                fEdgeBehavior       = 0,
                fExpandOutput       = 0;

    using INHERITED = DiscardableAdapterBase<DisplacementMapAdapter, DisplacementNode>;
};

// ============================================================================
// 9. DropShadowEffect.cpp
// ============================================================================

class DropShadowAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<DropShadowAdapter> Make(const skjson::ArrayValue& jprops,
                                         sk_sp<sksg::RenderNode> layer,
                                         const AnimationBuilder& abuilder) {
        enum : size_t {
            kShadowColor_Index = 0,
            kOpacity_Index     = 1,
            kDirection_Index   = 2,
            kDistance_Index    = 3,
            kSoftness_Index    = 4,
            kShadowOnly_Index  = 5,
        };

        sk_sp<DropShadowAdapter> adapter(new DropShadowAdapter(std::move(layer)));

        EffectBinder(jprops, abuilder, adapter.get())
            .bind(kShadowColor_Index, adapter->fColor)
            .bind(kOpacity_Index,     adapter->fOpacity)
            .bind(kDirection_Index,   adapter->fDirection)
            .bind(kDistance_Index,    adapter->fDistance)
            .bind(kSoftness_Index,    adapter->fSoftness)
            .bind(kShadowOnly_Index,  adapter->fShdwOnly);

        return adapter;
    }

    const sk_sp<sksg::RenderNode>& node() const { return fImageFilterEffect; }

private:
    explicit DropShadowAdapter(sk_sp<sksg::RenderNode> layer)
        : fDropShadow(sksg::DropShadowImageFilter::Make())
        , fImageFilterEffect(sksg::ImageFilterEffect::Make(std::move(layer), fDropShadow)) {}

    void onSync() override {
        FfiDropShadowParams p;
        skia_rs_skottie_effects_drop_shadow(
                static_cast<SkColor>(fColor), fOpacity, fDirection, fDistance, fSoftness,
                fShdwOnly, &p);

        fDropShadow->setColor(p.color_argb);
        fDropShadow->setOffset(SkVector::Make(p.offset_x, p.offset_y));
        fDropShadow->setSigma(SkVector::Make(p.sigma, p.sigma));
        fDropShadow->setMode(p.shadow_only
                                     ? sksg::DropShadowImageFilter::Mode::kShadowOnly
                                     : sksg::DropShadowImageFilter::Mode::kShadowAndForeground);
    }

    const sk_sp<sksg::DropShadowImageFilter> fDropShadow;
    const sk_sp<sksg::RenderNode>            fImageFilterEffect;

    ColorValue  fColor     = {0, 0, 0, 1};
    ScalarValue fOpacity   = 255,
                fDirection = 0,
                fDistance  = 0,
                fSoftness  = 0,
                fShdwOnly  = 0;
};

// ============================================================================
// 10. FillEffect.cpp
// ============================================================================

class FillAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<FillAdapter> Make(const skjson::ArrayValue& jprops,
                                   sk_sp<sksg::RenderNode> layer,
                                   const AnimationBuilder& abuilder) {
        return sk_sp<FillAdapter>(new FillAdapter(jprops, std::move(layer), abuilder));
    }

    const auto& node() const { return fFilterNode; }

private:
    FillAdapter(const skjson::ArrayValue& jprops,
                sk_sp<sksg::RenderNode> layer,
                const AnimationBuilder& abuilder)
        : fColorNode(sksg::Color::Make(SK_ColorBLACK))
        , fFilterNode(sksg::ModeColorFilter::Make(std::move(layer),
                                                  fColorNode,
                                                  SkBlendMode::kSrcIn)) {
        enum : size_t {
            kColor_Index   = 2,
            kOpacity_Index = 6,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kColor_Index,   fColor)
            .bind(kOpacity_Index, fOpacity);
        abuilder.dispatchColorProperty(fColorNode);
    }

    void onSync() override {
        const auto c = static_cast<SkColor4f>(fColor);
        fColorNode->setColor(
                skia_rs_skottie_effects_fill_color(c.fR, c.fG, c.fB, c.fA, fOpacity));
    }

    const sk_sp<sksg::Color>           fColorNode;
    const sk_sp<sksg::ModeColorFilter> fFilterNode;

    ColorValue  fColor;
    ScalarValue fOpacity = 1;
};

// ============================================================================
// 11. FractalNoiseEffect.cpp
// ============================================================================

static sk_sp<SkRuntimeEffect> noise_effect(float octaves, uint32_t filter, uint32_t fractal) {
    SkASSERT(filter < 3);
    SkASSERT(fractal < 4);

    using FractalCache = std::array<SkRuntimeEffect*, 4>;
    using FilterCache  = std::array<FractalCache, 3>;
    using LoopBinCache = std::array<FilterCache, 6>;

    static LoopBinCache kEffectCache;

    const size_t bin = skia_rs_skottie_effects_fractal_noise_bin(octaves, nullptr);
    SkASSERT(bin < kEffectCache.size());

    auto& effect = kEffectCache[bin][filter][fractal];
    if (!effect) {
        const size_t len = skia_rs_skottie_effects_build_fractal_noise_sksl(
                bin, filter, fractal, nullptr, 0);
        std::string src(len, '\0');
        skia_rs_skottie_effects_build_fractal_noise_sksl(
                bin, filter, fractal, reinterpret_cast<uint8_t*>(src.data()), len);
        effect = SkRuntimeEffect::MakeForShader(SkString(src.data(), src.size()), {})
                         .effect.release();
    }

    SkASSERT(effect);
    return sk_ref_sp(effect);
}

class FractalNoiseNode final : public sksg::CustomRenderNode {
public:
    explicit FractalNoiseNode(sk_sp<RenderNode> child) : INHERITED({std::move(child)}) {}

    SG_ATTRIBUTE(Matrix,           SkMatrix,  fMatrix)
    SG_ATTRIBUTE(SubMatrixUniform, Mat3Array, fSubMatrixUniform)
    SG_ATTRIBUTE(NoiseFilter,      uint32_t,               fFilter)
    SG_ATTRIBUTE(NoiseFractal,     uint32_t,               fFractal)
    SG_ATTRIBUTE(NoisePlanes,      SkV2,                   fNoisePlanes)
    SG_ATTRIBUTE(NoiseWeight,      float,                  fNoiseWeight)
    SG_ATTRIBUTE(Octaves,          float,                  fOctaves)
    SG_ATTRIBUTE(Persistence,      float,                  fPersistence)

private:
    sk_sp<SkShader> buildEffectShader() const {
        SkRuntimeShaderBuilder builder(noise_effect(fOctaves, fFilter, fFractal));

        builder.uniform("u_noise_planes") = fNoisePlanes;
        builder.uniform("u_noise_weight") = fNoiseWeight;
        builder.uniform("u_octaves")      = fOctaves;
        builder.uniform("u_persistence")  = fPersistence;
        builder.uniform("u_submatrix")    = fSubMatrixUniform;

        return builder.makeShader(&fMatrix);
    }

    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        const auto& child = this->children()[0];
        const auto bounds = child->revalidate(ic, ctm);

        fEffectShader = this->buildEffectShader();
        return bounds;
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        const auto& bounds = this->bounds();
        const auto local_ctx = ScopedRenderContext(canvas, ctx)
                .setIsolation(bounds, canvas->getTotalMatrix(), true);

        canvas->saveLayer(&bounds, nullptr);
        this->children()[0]->render(canvas, local_ctx);

        SkPaint effect_paint;
        effect_paint.setShader(fEffectShader);
        effect_paint.setBlendMode(SkBlendMode::kSrcIn);

        canvas->drawPaint(effect_paint);
    }

    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }

    sk_sp<SkShader> fEffectShader;

    SkMatrix             fMatrix;
    std::array<float, 9> fSubMatrixUniform = {1, 0, 0, 0, 1, 0, 0, 0, 1};
    uint32_t             fFilter           = 0;
    uint32_t             fFractal          = 0;
    SkV2                 fNoisePlanes      = {0, 0};
    float                fNoiseWeight      = 0,
                         fOctaves          = 1,
                         fPersistence      = 1;

    using INHERITED = sksg::CustomRenderNode;
};

class FractalNoiseAdapter final : public DiscardableAdapterBase<FractalNoiseAdapter,
                                                                FractalNoiseNode> {
public:
    FractalNoiseAdapter(const skjson::ArrayValue& jprops,
                        const AnimationBuilder* abuilder,
                        sk_sp<FractalNoiseNode> node)
        : INHERITED(std::move(node)) {
        EffectBinder(jprops, *abuilder, this)
            .bind( 0, fFractalType)
            .bind( 1, fNoiseType)
            .bind( 2, fInvert)
            .bind( 3, fContrast)
            .bind( 4, fBrightness)
            .bind( 7, fRotation)
            .bind( 8, fUniformScaling)
            .bind( 9, fScale)
            .bind(10, fScaleWidth)
            .bind(11, fScaleHeight)
            .bind(12, fOffset)
            .bind(15, fComplexity)
            .bind(17, fSubInfluence)
            .bind(18, fSubScale)
            .bind(19, fSubRotation)
            .bind(20, fSubOffset)
            .bind(23, fEvolution)
            .bind(25, fCycleEvolution)
            .bind(26, fCycleRevolutions)
            .bind(27, fRandomSeed)
            .bind(29, fOpacity);
    }

private:
    void onSync() override {
        FfiFractalNoiseInput inp = {
            {fOffset.x, fOffset.y},
            {fSubOffset.x, fSubOffset.y},
            fFractalType,
            fNoiseType,
            fRotation,
            fUniformScaling,
            fScale,
            fScaleWidth,
            fScaleHeight,
            fComplexity,
            fSubInfluence,
            fSubScale,
            fSubRotation,
            fEvolution,
            fCycleEvolution,
            fCycleRevolutions,
            fRandomSeed,
        };
        FfiFractalNoiseOutput out;
        skia_rs_skottie_effects_fractal_noise(&inp, &out);

        const auto& n = this->node();
        n->setOctaves(out.octaves);
        n->setPersistence(out.persistence);
        n->setNoisePlanes({out.noise_planes[0], out.noise_planes[1]});
        n->setNoiseWeight(out.noise_weight);
        n->setNoiseFilter(out.filter);
        n->setNoiseFractal(out.fractal);

        SkMatrix m;
        m.set9(out.shader_matrix);
        n->setMatrix(m);

        std::array<float, 9> sm;
        std::memcpy(sm.data(), out.sub_matrix_uniform, sizeof(sm));
        n->setSubMatrixUniform(sm);
    }

    Vec2Value   fOffset           = {0, 0},
                fSubOffset        = {0, 0};

    ScalarValue fFractalType      =   0,
                fNoiseType        =   0,
                fRotation         =   0,
                fUniformScaling   =   0,
                fScale            = 100,
                fScaleWidth       = 100,
                fScaleHeight      = 100,
                fComplexity       =   1,
                fSubInfluence     = 100,
                fSubScale         =  50,
                fSubRotation      =   0,
                fEvolution        =   0,
                fCycleEvolution   =   0,
                fCycleRevolutions =   0,
                fRandomSeed       =   0,
                fOpacity          = 100,
                fInvert           =   0,
                fContrast         = 100,
                fBrightness       =   0;

    using INHERITED = DiscardableAdapterBase<FractalNoiseAdapter, FractalNoiseNode>;
};

// ============================================================================
// 12. GaussianBlurEffect.cpp
// ============================================================================

class GaussianBlurEffectAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<GaussianBlurEffectAdapter> Make(const skjson::ArrayValue& jprops,
                                                 sk_sp<sksg::RenderNode> layer,
                                                 const AnimationBuilder* abuilder) {
        return sk_sp<GaussianBlurEffectAdapter>(
                new GaussianBlurEffectAdapter(jprops, std::move(layer), abuilder));
    }

    const sk_sp<sksg::RenderNode>& node() const { return fImageFilterEffect; }

private:
    GaussianBlurEffectAdapter(const skjson::ArrayValue& jprops,
                              sk_sp<sksg::RenderNode> layer,
                              const AnimationBuilder* abuilder)
        : fBlur(sksg::BlurImageFilter::Make())
        , fImageFilterEffect(sksg::ImageFilterEffect::Make(std::move(layer), fBlur)) {
        enum : size_t {
            kBlurriness_Index = 0,
            kDimensions_Index = 1,
            kRepeatEdge_Index = 2,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kBlurriness_Index, fBlurriness)
            .bind(kDimensions_Index, fDimensions)
            .bind(kRepeatEdge_Index, fRepeatEdge);
    }

    void onSync() override {
        float sx = 0, sy = 0;
        bool repeat_edge = false;
        skia_rs_skottie_effects_gaussian_blur(
                fBlurriness, fDimensions, fRepeatEdge, &sx, &sy, &repeat_edge);

        fBlur->setSigma({sx, sy});
        fBlur->setTileMode(repeat_edge ? SkTileMode::kClamp : SkTileMode::kDecal);
        static_cast<sksg::ImageFilterEffect*>(fImageFilterEffect.get())
                ->setCropping(repeat_edge ? sksg::ImageFilterEffect::Cropping::kContent
                                          : sksg::ImageFilterEffect::Cropping::kNone);
    }

    const sk_sp<sksg::BlurImageFilter> fBlur;
    const sk_sp<sksg::RenderNode>      fImageFilterEffect;

    ScalarValue fBlurriness = 0,
                fDimensions = 1,
                fRepeatEdge = 0;
};

// ============================================================================
// 13. GlowStyles.cpp
// ============================================================================

class GlowAdapter final : public DiscardableAdapterBase<GlowAdapter, sksg::ExternalImageFilter> {
public:
    enum Type {
        kOuterGlow,
        kInnerGlow,
    };

    GlowAdapter(const skjson::ObjectValue& jstyle, const AnimationBuilder& abuilder, Type type)
        : fType(type) {
        this->bind(abuilder, jstyle["c"],  fColor);
        this->bind(abuilder, jstyle["o"],  fOpacity);
        this->bind(abuilder, jstyle["s"],  fSize);
        this->bind(abuilder, jstyle["sr"], fInnerSource);
        this->bind(abuilder, jstyle["ch"], fChoke);
    }

private:
    void onSync() override {
        const auto color = static_cast<SkColor4f>(fColor);
        FfiGlowStyleParams p;
        skia_rs_skottie_effects_glow_style(
                fType == Type::kInnerGlow,
                color.fR, color.fG, color.fB, color.fA,
                fOpacity, fSize, fInnerSource, fChoke, &p);

        auto f = SkImageFilters::ColorFilter(
                SkColorFilters::Matrix(to_color_matrix(p.mask_cm)), nullptr);

        if (p.sigma > 0) {
            f = SkImageFilters::Blur(p.sigma, p.sigma, std::move(f));
        }

        if (p.requires_alpha_choke) {
            f = SkImageFilters::ColorFilter(
                    SkColorFilters::Matrix(to_color_matrix(p.choke_cm)), std::move(f));
            f = SkImageFilters::ColorFilter(
                    SkColorFilters::Matrix(to_color_matrix(p.color_cm)), std::move(f));
        }

        sk_sp<SkImageFilter> source;
        if (p.is_inner) {
            f = SkImageFilters::Blend(SkBlendMode::kDstIn, std::move(f));
            std::swap(source, f);
        }

        this->node()->setImageFilter(SkImageFilters::Merge(std::move(f), std::move(source)));
    }

    enum InnerSource {
        kEdge   = 1,
        kCenter = 2,
    };

    const Type fType;

    ColorValue  fColor;
    ScalarValue fOpacity     = 100,
                fSize        =   0,
                fChoke       =   0,
                fInnerSource = kEdge;

    using INHERITED = DiscardableAdapterBase<GlowAdapter, sksg::ExternalImageFilter>;
};

static sk_sp<sksg::RenderNode> make_glow_effect(const skjson::ObjectValue& jstyle,
                                                const AnimationBuilder& abuilder,
                                                sk_sp<sksg::RenderNode> layer,
                                                GlowAdapter::Type type) {
    auto filter_node = abuilder.attachDiscardableAdapter<GlowAdapter>(jstyle, abuilder, type);
    return sksg::ImageFilterEffect::Make(std::move(layer), std::move(filter_node));
}

// ============================================================================
// 14. GradientEffect.cpp
// ============================================================================

class GradientRampEffectAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<GradientRampEffectAdapter> Make(const skjson::ArrayValue& jprops,
                                                 sk_sp<sksg::RenderNode> layer,
                                                 const AnimationBuilder* abuilder) {
        return sk_sp<GradientRampEffectAdapter>(
                new GradientRampEffectAdapter(jprops, std::move(layer), abuilder));
    }

    sk_sp<sksg::RenderNode> node() const { return fShaderEffect; }

private:
    GradientRampEffectAdapter(const skjson::ArrayValue& jprops,
                              sk_sp<sksg::RenderNode> layer,
                              const AnimationBuilder* abuilder)
        : fShaderEffect(sksg::ShaderEffect::Make(std::move(layer))) {
        enum : size_t {
            kStartPoint_Index  = 0,
            kStartColor_Index  = 1,
            kEndPoint_Index    = 2,
            kEndColor_Index    = 3,
            kRampShape_Index   = 4,
            kRampScatter_Index = 5,
            kBlendRatio_Index  = 6,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kStartPoint_Index,  fStartPoint)
            .bind(kStartColor_Index,  fStartColor)
            .bind(kEndPoint_Index,    fEndPoint)
            .bind(kEndColor_Index,    fEndColor)
            .bind(kRampShape_Index,   fShape)
            .bind(kRampScatter_Index, fScatter)
            .bind(kBlendRatio_Index,  fBlend);
    }

    enum class InstanceType {
        kNone,
        kLinear,
        kRadial,
    };

    void onSync() override {
        bool is_linear = false;
        float end_radius = 0;
        skia_rs_skottie_effects_gradient_ramp(
                fShape, fStartPoint.x, fStartPoint.y, fEndPoint.x, fEndPoint.y,
                &is_linear, &end_radius);

        const auto instance_type = is_linear ? InstanceType::kLinear : InstanceType::kRadial;
        if (instance_type != fInstanceType) {
            fGradient = is_linear
                    ? sk_sp<sksg::Gradient>(sksg::LinearGradient::Make())
                    : sk_sp<sksg::Gradient>(sksg::RadialGradient::Make());
            fShaderEffect->setShader(fGradient);
            fInstanceType = instance_type;
        }
        fGradient->setColorStops({{0, fStartColor}, {1, fEndColor}});

        const auto start_point = SkPoint{fStartPoint.x, fStartPoint.y},
                   end_point   = SkPoint{fEndPoint.x, fEndPoint.y};
        if (is_linear) {
            auto* lg = static_cast<sksg::LinearGradient*>(fGradient.get());
            lg->setStartPoint(start_point);
            lg->setEndPoint(end_point);
        } else {
            auto* rg = static_cast<sksg::RadialGradient*>(fGradient.get());
            rg->setStartCenter(start_point);
            rg->setEndCenter(start_point);
            rg->setEndRadius(end_radius);
        }
    }

    const sk_sp<sksg::ShaderEffect> fShaderEffect;
    sk_sp<sksg::Gradient>           fGradient;

    InstanceType fInstanceType = InstanceType::kNone;

    ColorValue  fStartColor,
                fEndColor;
    Vec2Value   fStartPoint = {0, 0},
                fEndPoint   = {0, 0};
    ScalarValue fBlend   = 0,
                fScatter = 0,
                fShape   = 0;
};

// ============================================================================
// 15. HueSaturationEffect.cpp
// ============================================================================

static sk_sp<SkColorFilter> make_saturate(float chroma_scale) {
    static const auto* effect =
            SkRuntimeEffect::MakeForColorFilter(rust_sksl_source(3), {}).effect.release();
    SkASSERT(effect);
    return effect->makeColorFilter(SkData::MakeWithCopy(&chroma_scale, sizeof(chroma_scale)));
}

class HueSaturationEffectAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<HueSaturationEffectAdapter> Make(const skjson::ArrayValue& jprops,
                                                  sk_sp<sksg::RenderNode> layer,
                                                  const AnimationBuilder* abuilder) {
        return sk_sp<HueSaturationEffectAdapter>(
                new HueSaturationEffectAdapter(jprops, std::move(layer), abuilder));
    }

    const sk_sp<sksg::ExternalColorFilter>& node() const { return fColorFilter; }

private:
    HueSaturationEffectAdapter(const skjson::ArrayValue& jprops,
                               sk_sp<sksg::RenderNode> layer,
                               const AnimationBuilder* abuilder)
        : fColorFilter(sksg::ExternalColorFilter::Make(std::move(layer))) {
        enum : size_t {
            kChannelControl_Index  = 0,
            kMasterHue_Index       = 2,
            kMasterSat_Index       = 3,
            kMasterLightness_Index = 4,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kChannelControl_Index,  fChanCtrl)
            .bind(kMasterHue_Index,       fMasterHue)
            .bind(kMasterSat_Index,       fMasterSat)
            .bind(kMasterLightness_Index, fMasterLight);
    }

    void onSync() override {
        FfiHueSaturationParams p;
        skia_rs_skottie_effects_hue_saturation(
                fChanCtrl, fMasterHue, fMasterSat, fMasterLight, &p);

        if (!p.active) {
            fColorFilter->setColorFilter(nullptr);
            return;
        }

        sk_sp<SkColorFilter> cf;
        if (p.has_hue) {
            cf = SkColorFilters::HSLAMatrix(p.hue_matrix);
        }
        if (p.has_sat) {
            cf = SkColorFilters::Compose(std::move(cf), make_saturate(p.chroma_scale));
        }
        if (p.has_light) {
            cf = SkColorFilters::Compose(std::move(cf), SkColorFilters::Matrix(p.light_matrix));
        }
        fColorFilter->setColorFilter(std::move(cf));
    }

    const sk_sp<sksg::ExternalColorFilter> fColorFilter;

    float fChanCtrl    = 0.0f,
          fMasterHue   = 0.0f,
          fMasterSat   = 0.0f,
          fMasterLight = 0.0f;
};

// ============================================================================
// 16. InvertEffect.cpp
// ============================================================================

class InvertEffectAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<InvertEffectAdapter> Make(const skjson::ArrayValue& jprops,
                                           sk_sp<sksg::RenderNode> layer,
                                           const AnimationBuilder* abuilder) {
        return sk_sp<InvertEffectAdapter>(
                new InvertEffectAdapter(jprops, std::move(layer), abuilder));
    }

    const sk_sp<sksg::ExternalColorFilter>& node() const { return fColorFilter; }

private:
    InvertEffectAdapter(const skjson::ArrayValue& jprops,
                        sk_sp<sksg::RenderNode> layer,
                        const AnimationBuilder* abuilder)
        : fColorFilter(sksg::ExternalColorFilter::Make(std::move(layer))) {
        enum : size_t {
            kChannel_Index = 0,
        };
        EffectBinder(jprops, *abuilder, this).bind(kChannel_Index, fChannel);
    }

    void onSync() override {
        float cm[20];
        bool is_hsl = false;
        skia_rs_skottie_effects_invert(fChannel, cm, &is_hsl);
        const SkColorMatrix m = to_color_matrix(cm);
        fColorFilter->setColorFilter(is_hsl ? SkColorFilters::HSLAMatrix(m)
                                            : SkColorFilters::Matrix(m));
    }

    const sk_sp<sksg::ExternalColorFilter> fColorFilter;
    float                                  fChannel = 0;
};

// ============================================================================
// 17. LevelsEffect.cpp
// ============================================================================

struct ClipInfo {
    ScalarValue fClipBlack = 1,
                fClipWhite = 1;
};

struct ChannelMapper {
    ScalarValue fInBlack  = 0,
                fInWhite  = 1,
                fOutBlack = 0,
                fOutWhite = 1,
                fGamma    = 1;

    const uint8_t* build_lut(std::array<uint8_t, 256>& lut_storage,
                             const ClipInfo& clip_info) const {
        if (!skia_rs_skottie_effects_levels_build_lut(
                    fInBlack, fInWhite, fOutBlack, fOutWhite, fGamma,
                    clip_info.fClipBlack, clip_info.fClipWhite, lut_storage.data())) {
            return nullptr;
        }
        return lut_storage.data();
    }
};

class EasyLevelsEffectAdapter final : public DiscardableAdapterBase<EasyLevelsEffectAdapter,
                                                                    sksg::ExternalColorFilter> {
public:
    EasyLevelsEffectAdapter(const skjson::ArrayValue& jprops,
                            sk_sp<sksg::RenderNode> layer,
                            const AnimationBuilder* abuilder)
        : INHERITED(sksg::ExternalColorFilter::Make(std::move(layer))) {
        enum : size_t {
            kChannel_Index        = 0,
            kInBlack_Index        = 2,
            kInWhite_Index        = 3,
            kGamma_Index          = 4,
            kOutBlack_Index       = 5,
            kOutWhite_Index       = 6,
            kClipToOutBlack_Index = 7,
            kClipToOutWhite_Index = 8,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kChannel_Index,        fChannel)
            .bind(kInBlack_Index,        fMapper.fInBlack)
            .bind(kInWhite_Index,        fMapper.fInWhite)
            .bind(kGamma_Index,          fMapper.fGamma)
            .bind(kOutBlack_Index,       fMapper.fOutBlack)
            .bind(kOutWhite_Index,       fMapper.fOutWhite)
            .bind(kClipToOutBlack_Index, fClip.fClipBlack)
            .bind(kClipToOutWhite_Index, fClip.fClipWhite);
    }

private:
    void onSync() override {
        const uint8_t mask = skia_rs_skottie_effects_easy_levels_mask(fChannel);
        std::array<uint8_t, 256> lut;
        if (!mask || !fMapper.build_lut(lut, fClip)) {
            this->node()->setColorFilter(nullptr);
            return;
        }

        this->node()->setColorFilter(SkColorFilters::TableARGB(
                (mask & 0x1) ? lut.data() : nullptr,
                (mask & 0x2) ? lut.data() : nullptr,
                (mask & 0x4) ? lut.data() : nullptr,
                (mask & 0x8) ? lut.data() : nullptr));
    }

    ChannelMapper fMapper;
    ClipInfo      fClip;
    ScalarValue   fChannel = 1;

    using INHERITED = DiscardableAdapterBase<EasyLevelsEffectAdapter, sksg::ExternalColorFilter>;
};

class ProLevelsEffectAdapter final : public DiscardableAdapterBase<ProLevelsEffectAdapter,
                                                                   sksg::ExternalColorFilter> {
public:
    ProLevelsEffectAdapter(const skjson::ArrayValue& jprops,
                           sk_sp<sksg::RenderNode> layer,
                           const AnimationBuilder* abuilder)
        : INHERITED(sksg::ExternalColorFilter::Make(std::move(layer))) {
        enum : size_t {
            kRGBInBlack_Index  =  3,
            kRGBInWhite_Index  =  4,
            kRGBGamma_Index    =  5,
            kRGBOutBlack_Index =  6,
            kRGBOutWhite_Index =  7,
            kRInBlack_Index    = 10,
            kRInWhite_Index    = 11,
            kRGamma_Index      = 12,
            kROutBlack_Index   = 13,
            kROutWhite_Index   = 14,
            kGInBlack_Index    = 17,
            kGInWhite_Index    = 18,
            kGGamma_Index      = 19,
            kGOutBlack_Index   = 20,
            kGOutWhite_Index   = 21,
            kBInBlack_Index    = 24,
            kBInWhite_Index    = 25,
            kBGamma_Index      = 26,
            kBOutBlack_Index   = 27,
            kBOutWhite_Index   = 28,
            kAInBlack_Index    = 31,
            kAInWhite_Index    = 32,
            kAGamma_Index      = 33,
            kAOutBlack_Index   = 34,
            kAOutWhite_Index   = 35,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kRGBInBlack_Index,  fRGBMapper.fInBlack)
            .bind(kRGBInWhite_Index,  fRGBMapper.fInWhite)
            .bind(kRGBGamma_Index,    fRGBMapper.fGamma)
            .bind(kRGBOutBlack_Index, fRGBMapper.fOutBlack)
            .bind(kRGBOutWhite_Index, fRGBMapper.fOutWhite)

            .bind(kRInBlack_Index,  fRMapper.fInBlack)
            .bind(kRInWhite_Index,  fRMapper.fInWhite)
            .bind(kRGamma_Index,    fRMapper.fGamma)
            .bind(kROutBlack_Index, fRMapper.fOutBlack)
            .bind(kROutWhite_Index, fRMapper.fOutWhite)

            .bind(kGInBlack_Index,  fGMapper.fInBlack)
            .bind(kGInWhite_Index,  fGMapper.fInWhite)
            .bind(kGGamma_Index,    fGMapper.fGamma)
            .bind(kGOutBlack_Index, fGMapper.fOutBlack)
            .bind(kGOutWhite_Index, fGMapper.fOutWhite)

            .bind(kBInBlack_Index,  fBMapper.fInBlack)
            .bind(kBInWhite_Index,  fBMapper.fInWhite)
            .bind(kBGamma_Index,    fBMapper.fGamma)
            .bind(kBOutBlack_Index, fBMapper.fOutBlack)
            .bind(kBOutWhite_Index, fBMapper.fOutWhite)

            .bind(kAInBlack_Index,  fAMapper.fInBlack)
            .bind(kAInWhite_Index,  fAMapper.fInWhite)
            .bind(kAGamma_Index,    fAMapper.fGamma)
            .bind(kAOutBlack_Index, fAMapper.fOutBlack)
            .bind(kAOutWhite_Index, fAMapper.fOutWhite);
    }

private:
    void onSync() override {
        std::array<uint8_t, 256> a_lut_storage,
                                 r_lut_storage,
                                 g_lut_storage,
                                 b_lut_storage;

        auto cf = SkColorFilters::TableARGB(fAMapper.build_lut(a_lut_storage, fClip),
                                            fRMapper.build_lut(r_lut_storage, fClip),
                                            fGMapper.build_lut(g_lut_storage, fClip),
                                            fBMapper.build_lut(b_lut_storage, fClip));

        if (const auto* rgb_lut = fRGBMapper.build_lut(a_lut_storage, fClip)) {
            cf = SkColorFilters::Compose(
                    SkColorFilters::TableARGB(nullptr, rgb_lut, rgb_lut, rgb_lut),
                    std::move(cf));
        }

        this->node()->setColorFilter(std::move(cf));
    }

    ChannelMapper fRGBMapper,
                  fRMapper,
                  fGMapper,
                  fBMapper,
                  fAMapper;
    ClipInfo      fClip;

    using INHERITED = DiscardableAdapterBase<ProLevelsEffectAdapter, sksg::ExternalColorFilter>;
};

// ============================================================================
// 18. LinearWipeEffect.cpp
// ============================================================================

class LinearWipeAdapter final : public MaskShaderEffectBase {
public:
    static sk_sp<LinearWipeAdapter> Make(const skjson::ArrayValue& jprops,
                                         sk_sp<sksg::RenderNode> layer,
                                         const SkSize& layer_size,
                                         const AnimationBuilder* abuilder) {
        return sk_sp<LinearWipeAdapter>(
                new LinearWipeAdapter(jprops, std::move(layer), layer_size, abuilder));
    }

private:
    LinearWipeAdapter(const skjson::ArrayValue& jprops,
                      sk_sp<sksg::RenderNode> layer,
                      const SkSize& layer_size,
                      const AnimationBuilder* abuilder)
        : INHERITED(std::move(layer), layer_size) {
        enum : size_t {
            kCompletion_Index = 0,
            kAngle_Index      = 1,
            kFeather_Index    = 2,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kCompletion_Index, fCompletion)
            .bind(kAngle_Index,      fAngle)
            .bind(kFeather_Index,    fFeather);
    }

    MaskInfo onMakeMask() const override {
        FfiLinearWipeParams p;
        skia_rs_skottie_effects_linear_wipe(
                fCompletion, fAngle, fFeather,
                this->layerSize().width(), this->layerSize().height(), &p);

        if (p.kind == 0) {
            return {SkShaders::Color(SK_ColorTRANSPARENT), false};
        }
        if (p.kind == 1) {
            return {nullptr, true};
        }

        const SkPoint pts[] = {
            {p.pts[0], p.pts[1]},
            {p.pts[2], p.pts[3]},
        };
        static constexpr SkColor4f colors[] = {SkColors::kTransparent, SkColors::kWhite};
        return {
            SkShaders::LinearGradient(pts, {{colors, p.pos, SkTileMode::kClamp}, {}}),
            true,
        };
    }

    ScalarValue fCompletion = 0,
                fAngle      = 0,
                fFeather    = 0;

    using INHERITED = MaskShaderEffectBase;
};

// ============================================================================
// 19. MotionTileEffect.cpp
// ============================================================================

class TileRenderNode final : public sksg::CustomRenderNode {
public:
    TileRenderNode(const SkSize& size, sk_sp<sksg::RenderNode> layer)
        : INHERITED({std::move(layer)})
        , fLayerSize(size) {}

    SG_ATTRIBUTE(TileCenter,      SkPoint,  fTileCenter)
    SG_ATTRIBUTE(TileWidth,       SkScalar, fTileW)
    SG_ATTRIBUTE(TileHeight,      SkScalar, fTileH)
    SG_ATTRIBUTE(OutputWidth,     SkScalar, fOutputW)
    SG_ATTRIBUTE(OutputHeight,    SkScalar, fOutputH)
    SG_ATTRIBUTE(Phase,           SkScalar, fPhase)
    SG_ATTRIBUTE(MirrorEdges,     bool,     fMirrorEdges)
    SG_ATTRIBUTE(HorizontalPhase, bool,     fHorizontalPhase)

protected:
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }

    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        if (!fLayerPicture || this->hasChildrenInval()) {
            SkASSERT(this->children().size() == 1ul);
            const auto& layer = this->children()[0];

            layer->revalidate(ic, ctm);

            SkPictureRecorder recorder;
            layer->render(recorder.beginRecording(fLayerSize.width(), fLayerSize.height()));
            fLayerPicture = recorder.finishRecordingAsPicture();
        }

        FfiMotionTileParams p;
        skia_rs_skottie_effects_motion_tile(
                fLayerSize.width(), fLayerSize.height(),
                fTileCenter.fX, fTileCenter.fY,
                fTileW, fTileH, fOutputW, fOutputH,
                fPhase, fHorizontalPhase, &p);

        const auto tile = SkRect::MakeXYWH(
                p.tile_rect[0], p.tile_rect[1], p.tile_rect[2], p.tile_rect[3]);
        const auto layerShaderMatrix = SkMatrix::RectToRectOrIdentity(
                SkRect::MakeWH(fLayerSize.width(), fLayerSize.height()), tile);

        const auto tm = fMirrorEdges ? SkTileMode::kMirror : SkTileMode::kRepeat;
        auto layer_shader = fLayerPicture->makeShader(tm, tm, SkFilterMode::kLinear,
                                                      &layerShaderMatrix, nullptr);

        if (p.has_phase && layer_shader) {
            const auto phase_shader_matrix =
                    SkMatrix::Translate(p.phase_shift[0], p.phase_shift[1]);

            static constexpr SkColor4f colors[] = {{1, 1, 1, 1}, {0, 0, 0, 0}};
            static constexpr float     pos[]    = {0.5f, 0.5f};

            const SkPoint pts[] = {
                {p.mask_pts[0], p.mask_pts[1]},
                {p.mask_pts[2], p.mask_pts[3]},
            };

            auto mask_shader = SkShaders::LinearGradient(
                    pts, {{colors, pos, SkTileMode::kRepeat}, {}});

            fMainPassShader  = SkShaders::Blend(SkBlendMode::kSrcIn,  mask_shader, layer_shader);
            fPhasePassShader = SkShaders::Blend(SkBlendMode::kSrcOut, mask_shader, layer_shader)
                                       ->makeWithLocalMatrix(phase_shader_matrix);
        } else {
            fMainPassShader  = std::move(layer_shader);
            fPhasePassShader = nullptr;
        }

        return SkRect::MakeXYWH(
                p.output_rect[0], p.output_rect[1], p.output_rect[2], p.output_rect[3]);
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        if (this->bounds().isEmpty() || (fTileW <= 0 && fTileH <= 0)) {
            return;
        }

        SkPaint paint;
        paint.setAntiAlias(true);
        if (ctx) {
            ctx->modulatePaint(canvas->getLocalToDeviceAs3x3(), &paint);
        }

        paint.setShader(fMainPassShader);
        canvas->drawRect(this->bounds(), paint);

        if (fPhasePassShader) {
            paint.setShader(fPhasePassShader);
            canvas->drawRect(this->bounds(), paint);
        }
    }

private:
    const SkSize fLayerSize;

    SkPoint  fTileCenter      = {0, 0};
    SkScalar fTileW           = 1,
             fTileH           = 1,
             fOutputW         = 1,
             fOutputH         = 1,
             fPhase           = 0;
    bool     fMirrorEdges     = false;
    bool     fHorizontalPhase = false;

    sk_sp<SkPicture> fLayerPicture;
    sk_sp<SkShader>  fMainPassShader,
                     fPhasePassShader;

    using INHERITED = sksg::CustomRenderNode;
};

class MotionTileAdapter final : public DiscardableAdapterBase<MotionTileAdapter, TileRenderNode> {
public:
    MotionTileAdapter(const skjson::ArrayValue& jprops,
                      sk_sp<sksg::RenderNode> layer,
                      const AnimationBuilder& abuilder,
                      const SkSize& layer_size)
        : INHERITED(sk_make_sp<TileRenderNode>(layer_size, std::move(layer))) {
        enum : size_t {
            kTileCenter_Index           = 0,
            kTileWidth_Index            = 1,
            kTileHeight_Index           = 2,
            kOutputWidth_Index          = 3,
            kOutputHeight_Index         = 4,
            kMirrorEdges_Index          = 5,
            kPhase_Index                = 6,
            kHorizontalPhaseShift_Index = 7,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kTileCenter_Index,           fTileCenter)
            .bind(kTileWidth_Index,            fTileW)
            .bind(kTileHeight_Index,           fTileH)
            .bind(kOutputWidth_Index,          fOutputW)
            .bind(kOutputHeight_Index,         fOutputH)
            .bind(kMirrorEdges_Index,          fMirrorEdges)
            .bind(kPhase_Index,                fPhase)
            .bind(kHorizontalPhaseShift_Index, fHorizontalPhase);
    }

private:
    void onSync() override {
        const auto& tiler = this->node();
        tiler->setTileCenter({fTileCenter.x, fTileCenter.y});
        tiler->setTileWidth(fTileW);
        tiler->setTileHeight(fTileH);
        tiler->setOutputWidth(fOutputW);
        tiler->setOutputHeight(fOutputH);
        tiler->setPhase(fPhase);
        tiler->setMirrorEdges(SkToBool(fMirrorEdges));
        tiler->setHorizontalPhase(SkToBool(fHorizontalPhase));
    }

    Vec2Value   fTileCenter      = {0, 0};
    ScalarValue fTileW           = 1,
                fTileH           = 1,
                fOutputW         = 1,
                fOutputH         = 1,
                fMirrorEdges     = 0,
                fPhase           = 0,
                fHorizontalPhase = 0;

    using INHERITED = DiscardableAdapterBase<MotionTileAdapter, TileRenderNode>;
};

// ============================================================================
// 20. RadialWipeEffect.cpp
// ============================================================================

class RWipeRenderNode final : public sksg::CustomRenderNode {
public:
    explicit RWipeRenderNode(sk_sp<sksg::RenderNode> layer)
        : INHERITED({std::move(layer)}) {}

    SG_ATTRIBUTE(Completion, float,   fCompletion)
    SG_ATTRIBUTE(StartAngle, float,   fStartAngle)
    SG_ATTRIBUTE(WipeCenter, SkPoint, fWipeCenter)
    SG_ATTRIBUTE(Wipe,       float,   fWipe)
    SG_ATTRIBUTE(Feather,    float,   fFeather)

protected:
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }

    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        SkASSERT(this->children().size() == 1ul);
        const auto content_bounds = this->children()[0]->revalidate(ic, ctm);

        FfiRadialWipeParams p;
        skia_rs_skottie_effects_radial_wipe(fCompletion, fStartAngle, fWipe, fFeather, &p);

        if (p.kind == 0) {
            return SkRect::MakeEmpty();
        }
        if (p.kind == 1) {
            fMaskSigma  = 0;
            fMaskShader = nullptr;
        } else {
            fMaskSigma = p.mask_sigma;

            SkColor4f c0 = {0, 0, 0, 0},
                      c1 = {1, 1, 1, 1};
            if (p.swap_colors) {
                std::swap(c0, c1);
            }

            const SkColor4f grad_colors[] = {c1, c0, c0, c1};
            const SkScalar  grad_pos[]    = {0, 0, 1, 1};
            SkGradient grad = {{grad_colors, grad_pos, SkTileMode::kClamp}, {}};

            fMaskShader = SkShaders::SweepGradient(fWipeCenter, p.start_angle, p.end_angle, grad);
        }

        return content_bounds;
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        if (fCompletion >= 100) {
            return;
        }

        const auto local_ctx = ScopedRenderContext(canvas, ctx)
                .modulateMaskShader(fMaskShader, canvas->getTotalMatrix());
        this->children()[0]->render(canvas, local_ctx);
    }

private:
    SkPoint fWipeCenter = {0, 0};
    float   fCompletion = 0,
            fStartAngle = 0,
            fWipe       = 0,
            fFeather    = 0;

    sk_sp<SkShader> fMaskShader;
    float           fMaskSigma = 0;

    using INHERITED = sksg::CustomRenderNode;
};

class RadialWipeAdapter final : public DiscardableAdapterBase<RadialWipeAdapter, RWipeRenderNode> {
public:
    RadialWipeAdapter(const skjson::ArrayValue& jprops,
                      sk_sp<sksg::RenderNode> layer,
                      const AnimationBuilder& abuilder)
        : INHERITED(sk_make_sp<RWipeRenderNode>(std::move(layer))) {
        enum : size_t {
            kCompletion_Index = 0,
            kStartAngle_Index = 1,
            kWipeCenter_Index = 2,
            kWipe_Index       = 3,
            kFeather_Index    = 4,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kCompletion_Index, fCompletion)
            .bind(kStartAngle_Index, fStartAngle)
            .bind(kWipeCenter_Index, fWipeCenter)
            .bind(kWipe_Index,       fWipe)
            .bind(kFeather_Index,    fFeather);
    }

private:
    void onSync() override {
        const auto& wiper = this->node();
        wiper->setCompletion(fCompletion);
        wiper->setStartAngle(fStartAngle);
        wiper->setWipeCenter({fWipeCenter.x, fWipeCenter.y});
        wiper->setWipe(fWipe);
        wiper->setFeather(fFeather);
    }

    Vec2Value   fWipeCenter = {0, 0};
    ScalarValue fCompletion = 0,
                fStartAngle = 0,
                fWipe       = 0,
                fFeather    = 0;

    using INHERITED = DiscardableAdapterBase<RadialWipeAdapter, RWipeRenderNode>;
};

// ============================================================================
// 21. ShadowStyles.cpp
// ============================================================================

class ShadowAdapter final : public DiscardableAdapterBase<ShadowAdapter,
                                                          sksg::ExternalImageFilter> {
public:
    enum Type {
        kDropShadow,
        kInnerShadow,
    };

    ShadowAdapter(const skjson::ObjectValue& jstyle,
                  const AnimationBuilder& abuilder,
                  Type type)
        : fType(type) {
        this->bind(abuilder, jstyle["c"], fColor);
        this->bind(abuilder, jstyle["o"], fOpacity);
        this->bind(abuilder, jstyle["a"], fAngle);
        this->bind(abuilder, jstyle["s"], fSize);
        this->bind(abuilder, jstyle["d"], fDistance);
    }

private:
    void onSync() override {
        const auto color = static_cast<SkColor4f>(fColor);
        FfiShadowStyleParams p;
        skia_rs_skottie_effects_shadow_style(
                fType == Type::kInnerShadow,
                color.fR, color.fG, color.fB, color.fA,
                fOpacity, fAngle, fSize, fDistance, &p);

        auto f = SkImageFilters::ColorFilter(
                SkColorFilters::Matrix(to_color_matrix(p.cm)), nullptr);

        if (p.sigma > 0) {
            f = SkImageFilters::Blur(p.sigma, p.sigma, std::move(f));
        }

        if (p.has_offset) {
            f = SkImageFilters::Offset(p.offset_x, p.offset_y, std::move(f));
        }

        sk_sp<SkImageFilter> source;
        if (p.is_inner) {
            f = SkImageFilters::Blend(SkBlendMode::kDstIn, std::move(f));
            std::swap(source, f);
        }

        this->node()->setImageFilter(SkImageFilters::Merge(std::move(f), std::move(source)));
    }

    const Type fType;

    ColorValue  fColor;
    ScalarValue fOpacity  = 100,
                fAngle    =   0,
                fSize     =   0,
                fDistance =   0;

    using INHERITED = DiscardableAdapterBase<ShadowAdapter, sksg::ExternalImageFilter>;
};

static sk_sp<sksg::RenderNode> make_shadow_effect(const skjson::ObjectValue& jstyle,
                                                  const AnimationBuilder& abuilder,
                                                  sk_sp<sksg::RenderNode> layer,
                                                  ShadowAdapter::Type type) {
    auto filter_node = abuilder.attachDiscardableAdapter<ShadowAdapter>(jstyle, abuilder, type);
    return sksg::ImageFilterEffect::Make(std::move(layer), std::move(filter_node));
}

// ============================================================================
// 22. SharpenEffect.cpp
// ============================================================================

class SharpenAdapter final : public DiscardableAdapterBase<SharpenAdapter,
                                                           sksg::ExternalImageFilter> {
public:
    SharpenAdapter(const skjson::ArrayValue& jprops, const AnimationBuilder& abuilder)
        : INHERITED(sksg::ExternalImageFilter::Make()) {
        enum : size_t {
            kSharpenAmount_Index = 0,
        };
        EffectBinder(jprops, abuilder, this).bind(kSharpenAmount_Index, fAmount);
    }

private:
    void onSync() override {
        SkScalar kernel[9];
        skia_rs_skottie_effects_sharpen_kernel(fAmount, kernel);
        auto filter = SkImageFilters::MatrixConvolution(
                SkISize::Make(3, 3), kernel, 1, 0,
                SkIPoint::Make(1, 1), SkTileMode::kRepeat, true, nullptr);
        this->node()->setImageFilter(std::move(filter));
    }

    ScalarValue fAmount = 0;

    using INHERITED = DiscardableAdapterBase<SharpenAdapter, sksg::ExternalImageFilter>;
};

// ============================================================================
// 23. ShiftChannelsEffect.cpp
// ============================================================================

class ShiftChannelsEffectAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<ShiftChannelsEffectAdapter> Make(const skjson::ArrayValue& jprops,
                                                  sk_sp<sksg::RenderNode> layer,
                                                  const AnimationBuilder* abuilder) {
        return sk_sp<ShiftChannelsEffectAdapter>(
                new ShiftChannelsEffectAdapter(jprops, std::move(layer), abuilder));
    }

    const sk_sp<sksg::ExternalColorFilter>& node() const { return fColorFilter; }

private:
    ShiftChannelsEffectAdapter(const skjson::ArrayValue& jprops,
                               sk_sp<sksg::RenderNode> layer,
                               const AnimationBuilder* abuilder)
        : fColorFilter(sksg::ExternalColorFilter::Make(std::move(layer))) {
        enum : size_t {
            kTakeAlphaFrom_Index = 0,
            kTakeRedFrom_Index   = 1,
            kTakeGreenFrom_Index = 2,
            kTakeBlueFrom_Index  = 3,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kTakeRedFrom_Index,   fR)
            .bind(kTakeGreenFrom_Index, fG)
            .bind(kTakeBlueFrom_Index,  fB)
            .bind(kTakeAlphaFrom_Index, fA);
    }

    void onSync() override {
        float cm[20];
        bool expand = false;
        skia_rs_skottie_effects_shift_channels(fR, fG, fB, fA, cm, &expand);

        fColorFilter->setColorFilter(SkColorFilters::Matrix(cm));
        fColorFilter->setCoverage(expand ? sksg::ExternalColorFilter::Coverage::kBoundingBox
                                         : sksg::ExternalColorFilter::Coverage::kNormal);
    }

    const sk_sp<sksg::ExternalColorFilter> fColorFilter;

    ScalarValue fR = 2.0f,
                fG = 3.0f,
                fB = 4.0f,
                fA = 1.0f;
};

// ============================================================================
// 24. SphereEffect.cpp
// ============================================================================

static sk_sp<SkRuntimeEffect> build_sphere_runtime_effect(bool fancy) {
    const size_t len = skia_rs_skottie_effects_build_sphere_sksl(fancy, nullptr, 0);
    std::string src(len, '\0');
    skia_rs_skottie_effects_build_sphere_sksl(
            fancy, reinterpret_cast<uint8_t*>(src.data()), len);
    return SkRuntimeEffect::MakeForShader(SkString(src.data(), src.size()), {}).effect;
}

static sk_sp<SkRuntimeEffect> sphere_fancylight_effect() {
    static const SkRuntimeEffect* effect = build_sphere_runtime_effect(true).release();
    SkASSERT(effect);
    return sk_ref_sp(effect);
}

static sk_sp<SkRuntimeEffect> sphere_basiclight_effect() {
    static const SkRuntimeEffect* effect = build_sphere_runtime_effect(false).release();
    SkASSERT(effect);
    return sk_ref_sp(effect);
}

class SphereNode final : public sksg::CustomRenderNode {
public:
    SphereNode(sk_sp<RenderNode> child, const SkSize& child_size)
        : INHERITED({std::move(child)})
        , fChildSize(child_size) {}

    SG_ATTRIBUTE(Center,        SkPoint,   fCenter)
    SG_ATTRIBUTE(Radius,        float,     fRadius)
    SG_ATTRIBUTE(RotMatrix,     Mat3Array, fRotMatrix)
    SG_ATTRIBUTE(Side,          uint32_t,               fSide)
    SG_ATTRIBUTE(LightVec,      SkV3,                   fLightVec)
    SG_ATTRIBUTE(LightColor,    SkV3,                   fLightColor)
    SG_ATTRIBUTE(AmbientLight,  float,                  fAmbientLight)
    SG_ATTRIBUTE(DiffuseLight,  float,                  fDiffuseLight)
    SG_ATTRIBUTE(SpecularLight, float,                  fSpecularLight)
    SG_ATTRIBUTE(SpecularExp,   float,                  fSpecularExp)
    SG_ATTRIBUTE(HasFancyLight, bool,                   fHasFancyLight)
    SG_ATTRIBUTE(SphereBounds,  SkRect,                 fSphereBounds)

private:
    sk_sp<SkShader> contentShader() {
        if (!fContentShader || this->hasChildrenInval()) {
            const auto& child = this->children()[0];
            child->revalidate(nullptr, SkMatrix::I());

            SkPictureRecorder recorder;
            child->render(recorder.beginRecording(SkRect::MakeSize(fChildSize)));

            fContentShader = recorder.finishRecordingAsPicture()
                    ->makeShader(SkTileMode::kRepeat, SkTileMode::kRepeat, SkFilterMode::kLinear,
                                 nullptr, nullptr);
        }
        return fContentShader;
    }

    sk_sp<SkShader> buildEffectShader(float selector) {
        SkRuntimeShaderBuilder builder(fHasFancyLight ? sphere_fancylight_effect()
                                                      : sphere_basiclight_effect());

        builder.child("child")         = this->contentShader();
        builder.uniform("child_scale") = fChildSize;
        builder.uniform("side_select") = selector;
        builder.uniform("rot_matrix")  = fRotMatrix;

        builder.uniform("l_coeff_ambient") = fAmbientLight;

        if (fHasFancyLight) {
            builder.uniform("l_vec")            = fLightVec * -selector;
            builder.uniform("l_color")          = fLightColor;
            builder.uniform("l_coeff_diffuse")  = fDiffuseLight;
            builder.uniform("l_coeff_specular") = fSpecularLight;
            builder.uniform("l_specular_exp")   = fSpecularExp;
        }

        const auto lm = SkMatrix::Translate(fCenter.fX, fCenter.fY) *
                        SkMatrix::Scale(fRadius, fRadius);
        return builder.makeShader(&lm);
    }

    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        fSphereShader.reset();
        // side: 0 = Full, 1 = Outside, 2 = Inside
        if (fSide != 1) {
            fSphereShader = this->buildEffectShader(1);
        }
        if (fSide != 2) {
            auto outside = this->buildEffectShader(-1);
            fSphereShader = fSphereShader
                    ? SkShaders::Blend(SkBlendMode::kSrcOver,
                                       std::move(fSphereShader),
                                       std::move(outside))
                    : std::move(outside);
        }
        SkASSERT(fSphereShader);
        return fSphereBounds;
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        if (fRadius <= 0) {
            return;
        }

        SkPaint sphere_paint;
        sphere_paint.setAntiAlias(true);
        sphere_paint.setShader(fSphereShader);

        canvas->drawCircle(fCenter, fRadius, sphere_paint);
    }

    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }

    const SkSize fChildSize;

    sk_sp<SkShader> fSphereShader;
    sk_sp<SkShader> fContentShader;

    std::array<float, 9> fRotMatrix     = {1, 0, 0, 0, 1, 0, 0, 0, 1};
    SkPoint              fCenter        = {0, 0};
    float                fRadius        = 0;
    uint32_t             fSide          = 0;
    SkV3                 fLightVec      = {0, 0, 1},
                         fLightColor    = {1, 1, 1};
    float                fAmbientLight  = 1,
                         fDiffuseLight  = 0,
                         fSpecularLight = 0,
                         fSpecularExp   = 0;
    bool                 fHasFancyLight = false;
    SkRect               fSphereBounds  = SkRect::MakeEmpty();

    using INHERITED = sksg::CustomRenderNode;
};

class SphereAdapter final : public DiscardableAdapterBase<SphereAdapter, SphereNode> {
public:
    SphereAdapter(const skjson::ArrayValue& jprops,
                  const AnimationBuilder* abuilder,
                  sk_sp<SphereNode> node)
        : INHERITED(std::move(node)) {
        enum : size_t {
            kRotX_Index           =  1,
            kRotY_Index           =  2,
            kRotZ_Index           =  3,
            kRotOrder_Index       =  4,
            kRadius_Index         =  6,
            kOffset_Index         =  7,
            kRender_Index         =  8,
            kLightIntensity_Index = 10,
            kLightColor_Index     = 11,
            kLightHeight_Index    = 12,
            kLightDirection_Index = 13,
            kAmbient_Index        = 16,
            kDiffuse_Index        = 17,
            kSpecular_Index       = 18,
            kRoughness_Index      = 19,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kOffset_Index,         fOffset)
            .bind(kRadius_Index,         fRadius)
            .bind(kRotX_Index,           fRotX)
            .bind(kRotY_Index,           fRotY)
            .bind(kRotZ_Index,           fRotZ)
            .bind(kRotOrder_Index,       fRotOrder)
            .bind(kRender_Index,         fRender)
            .bind(kLightIntensity_Index, fLightIntensity)
            .bind(kLightColor_Index,     fLightColor)
            .bind(kLightHeight_Index,    fLightHeight)
            .bind(kLightDirection_Index, fLightDirection)
            .bind(kAmbient_Index,        fAmbient)
            .bind(kDiffuse_Index,        fDiffuse)
            .bind(kSpecular_Index,       fSpecular)
            .bind(kRoughness_Index,      fRoughness);
    }

private:
    void onSync() override {
        const auto lc = static_cast<SkColor4f>(fLightColor);
        FfiSphereInput inp = {
            {fOffset.x, fOffset.y},
            fRadius,
            fRotX,
            fRotY,
            fRotZ,
            fRotOrder,
            fRender,
            {lc.fR, lc.fG, lc.fB},
            fLightIntensity,
            fLightHeight,
            fLightDirection,
            fAmbient,
            fDiffuse,
            fSpecular,
            fRoughness,
        };
        FfiSphereOutput out;
        skia_rs_skottie_effects_sphere(&inp, &out);

        const auto& sph = this->node();
        sph->setCenter({out.center[0], out.center[1]});
        sph->setRadius(out.radius);
        sph->setSide(out.side);

        std::array<float, 9> rot;
        std::memcpy(rot.data(), out.rot_matrix, sizeof(rot));
        sph->setRotMatrix(rot);

        sph->setAmbientLight(out.ambient_light);
        sph->setDiffuseLight(out.diffuse_light);
        sph->setSpecularLight(out.specular_light);
        sph->setLightVec({out.light_vec[0], out.light_vec[1], out.light_vec[2]});
        sph->setLightColor({out.light_color[0], out.light_color[1], out.light_color[2]});
        sph->setSpecularExp(out.specular_exp);
        sph->setHasFancyLight(out.has_fancy_light);
        sph->setSphereBounds(SkRect::MakeLTRB(
                out.bounds_ltrb[0], out.bounds_ltrb[1],
                out.bounds_ltrb[2], out.bounds_ltrb[3]));
    }

    Vec2Value   fOffset   = {0, 0};
    ScalarValue fRadius   = 0,
                fRotX     = 0,
                fRotY     = 0,
                fRotZ     = 0,
                fRotOrder = 1,
                fRender   = 1;

    ColorValue  fLightColor;
    ScalarValue fLightIntensity =   0,
                fLightHeight    =   0,
                fLightDirection =   0,
                fAmbient        = 100,
                fDiffuse        =   0,
                fSpecular       =   0,
                fRoughness      =   0.5f;

    using INHERITED = DiscardableAdapterBase<SphereAdapter, SphereNode>;
};

// ============================================================================
// 25. ThresholdEffect.cpp
// ============================================================================

static sk_sp<SkRuntimeEffect> threshold_effect() {
    static const SkRuntimeEffect* effect =
            SkRuntimeEffect::MakeForColorFilter(rust_sksl_source(4), {}).effect.release();
    SkASSERT(effect);
    return sk_ref_sp(effect);
}

class ThresholdAdapter final : public DiscardableAdapterBase<ThresholdAdapter,
                                                             sksg::ExternalColorFilter> {
public:
    ThresholdAdapter(const skjson::ArrayValue& jprops,
                     sk_sp<sksg::RenderNode> layer,
                     const AnimationBuilder& abuilder)
        : INHERITED(sksg::ExternalColorFilter::Make(std::move(layer))) {
        enum : size_t {
            kLevel_Index = 0,
        };
        EffectBinder(jprops, abuilder, this).bind(kLevel_Index, fLevel);
    }

private:
    void onSync() override {
        auto cf = threshold_effect()->makeColorFilter(SkData::MakeWithCopy(&fLevel, sizeof(fLevel)));
        this->node()->setColorFilter(std::move(cf));
    }

    ScalarValue fLevel = 0;

    using INHERITED = DiscardableAdapterBase<ThresholdAdapter, sksg::ExternalColorFilter>;
};

// ============================================================================
// 26. TintEffect.cpp
// ============================================================================

class TintAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<TintAdapter> Make(const skjson::ArrayValue& jprops,
                                   sk_sp<sksg::RenderNode> layer,
                                   const AnimationBuilder& abuilder) {
        return sk_sp<TintAdapter>(new TintAdapter(jprops, std::move(layer), abuilder));
    }

    const auto& node() const { return fFilterNode; }

private:
    TintAdapter(const skjson::ArrayValue& jprops,
                sk_sp<sksg::RenderNode> layer,
                const AnimationBuilder& abuilder)
        : fColorNode0(sksg::Color::Make(SK_ColorBLACK))
        , fColorNode1(sksg::Color::Make(SK_ColorBLACK))
        , fFilterNode(sksg::GradientColorFilter::Make(
                std::move(layer), fColorNode0, fColorNode1)) {
        enum : size_t {
            kMapBlackTo_Index = 0,
            kMapWhiteTo_Index = 1,
            kAmount_Index     = 2,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kMapBlackTo_Index, fMapBlackTo)
            .bind(kMapWhiteTo_Index, fMapWhiteTo)
            .bind(kAmount_Index,     fAmount);
    }

    void onSync() override {
        fColorNode0->setColor(fMapBlackTo);
        fColorNode1->setColor(fMapWhiteTo);
        fFilterNode->setWeight(skia_rs_skottie_effects_tint_weight(fAmount));
    }

    const sk_sp<sksg::Color>               fColorNode0,
                                           fColorNode1;
    const sk_sp<sksg::GradientColorFilter> fFilterNode;

    ColorValue  fMapBlackTo,
                fMapWhiteTo;
    ScalarValue fAmount = 0;
};

// ============================================================================
// 27. TransformEffect.cpp
// ============================================================================

class TransformEffectAdapter final : public DiscardableAdapterBase<TransformEffectAdapter,
                                                                   sksg::OpacityEffect> {
public:
    TransformEffectAdapter(const AnimationBuilder& abuilder,
                           const skjson::ObjectValue* jopacity,
                           const skjson::ObjectValue* jscale_uniform,
                           const skjson::ObjectValue* jscale_width,
                           const skjson::ObjectValue* jscale_height,
                           sk_sp<TransformAdapter2D> tadapter,
                           sk_sp<sksg::RenderNode> child)
        : INHERITED(sksg::OpacityEffect::Make(std::move(child)))
        , fTransformAdapter(std::move(tadapter)) {
        this->bind(abuilder, jopacity,       fOpacity);
        this->bind(abuilder, jscale_uniform, fUniformScale);
        this->bind(abuilder, jscale_width,   fScaleWidth);
        this->bind(abuilder, jscale_height,  fScaleHeight);

        this->attachDiscardableAdapter(fTransformAdapter);
    }

private:
    void onSync() override {
        float opacity = 1.0f, sx = 100.0f, sy = 100.0f;
        skia_rs_skottie_effects_transform(
                fOpacity, fUniformScale, fScaleWidth, fScaleHeight, &opacity, &sx, &sy);
        this->node()->setOpacity(opacity);
        fTransformAdapter->setScale(SkVector::Make(sx, sy));
    }

    const sk_sp<TransformAdapter2D> fTransformAdapter;

    ScalarValue fOpacity      = 100,
                fUniformScale =   0,
                fScaleWidth   = 100,
                fScaleHeight  = 100;

    using INHERITED = DiscardableAdapterBase<TransformEffectAdapter, sksg::OpacityEffect>;
};

// ============================================================================
// 28. TritoneEffect.cpp
// ============================================================================

class TritoneAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<TritoneAdapter> Make(const skjson::ArrayValue& jprops,
                                      sk_sp<sksg::RenderNode> layer,
                                      const AnimationBuilder& abuilder) {
        return sk_sp<TritoneAdapter>(new TritoneAdapter(jprops, std::move(layer), abuilder));
    }

    const auto& node() const { return fCF; }

private:
    TritoneAdapter(const skjson::ArrayValue& jprops,
                   sk_sp<sksg::RenderNode> layer,
                   const AnimationBuilder& abuilder)
        : fLoColorNode(sksg::Color::Make(SK_ColorBLACK))
        , fMiColorNode(sksg::Color::Make(SK_ColorBLACK))
        , fHiColorNode(sksg::Color::Make(SK_ColorBLACK))
        , fCF(sksg::GradientColorFilter::Make(std::move(layer),
                                              {fLoColorNode, fMiColorNode, fHiColorNode})) {
        enum : size_t {
            kHiColor_Index     = 0,
            kMiColor_Index     = 1,
            kLoColor_Index     = 2,
            kBlendAmount_Index = 3,
        };

        EffectBinder(jprops, abuilder, this)
            .bind(kHiColor_Index,     fHiColor)
            .bind(kMiColor_Index,     fMiColor)
            .bind(kLoColor_Index,     fLoColor)
            .bind(kBlendAmount_Index, fWeight);
    }

    void onSync() override {
        fLoColorNode->setColor(fLoColor);
        fMiColorNode->setColor(fMiColor);
        fHiColorNode->setColor(fHiColor);
        fCF->setWeight(skia_rs_skottie_effects_tritone_weight(fWeight));
    }

    const sk_sp<sksg::Color>               fLoColorNode,
                                           fMiColorNode,
                                           fHiColorNode;
    const sk_sp<sksg::GradientColorFilter> fCF;

    ColorValue  fLoColor,
                fMiColor,
                fHiColor;
    ScalarValue fWeight = 0;
};

// ============================================================================
// 29. VenetianBlindsEffect.cpp
// ============================================================================

class VenetianBlindsAdapter final : public MaskShaderEffectBase {
public:
    static sk_sp<VenetianBlindsAdapter> Make(const skjson::ArrayValue& jprops,
                                             sk_sp<sksg::RenderNode> layer,
                                             const SkSize& layer_size,
                                             const AnimationBuilder* abuilder) {
        return sk_sp<VenetianBlindsAdapter>(
                new VenetianBlindsAdapter(jprops, std::move(layer), layer_size, abuilder));
    }

private:
    VenetianBlindsAdapter(const skjson::ArrayValue& jprops,
                          sk_sp<sksg::RenderNode> layer,
                          const SkSize& ls,
                          const AnimationBuilder* abuilder)
        : INHERITED(std::move(layer), ls) {
        enum : size_t {
            kCompletion_Index = 0,
            kDirection_Index  = 1,
            kWidth_Index      = 2,
            kFeather_Index    = 3,
        };

        EffectBinder(jprops, *abuilder, this)
            .bind(kCompletion_Index, fCompletion)
            .bind(kDirection_Index,  fDirection)
            .bind(kWidth_Index,      fWidth)
            .bind(kFeather_Index,    fFeather);
    }

    MaskInfo onMakeMask() const override {
        FfiVenetianBlindsParams p;
        skia_rs_skottie_effects_venetian_blinds(
                fCompletion, fDirection, fWidth, fFeather,
                this->layerSize().width(), this->layerSize().height(), &p);

        if (p.kind == 0) {
            return {SkShaders::Color(SK_ColorTRANSPARENT), false};
        }
        if (p.kind == 1) {
            return {nullptr, true};
        }

        const SkColor4f c01 = {1, 1, 1, p.g01},
                        c23 = {1, 1, 1, p.g23},
                        colors[] = {c01, c23, c23, c01};
        const SkPoint pts[] = {
            {p.pts[0], p.pts[1]},
            {p.pts[2], p.pts[3]},
        };

        return {
            SkShaders::LinearGradient(pts, {{colors, p.pos, SkTileMode::kRepeat}, {}}),
            true,
        };
    }

    ScalarValue fCompletion = 0,
                fDirection  = 0,
                fWidth      = 0,
                fFeather    = 0;

    using INHERITED = MaskShaderEffectBase;
};

}  // namespace

// ============================================================================
// 30. SkSLEffect.cpp (classes live in skottie::internal, matching original)
// ============================================================================

#if defined(SK_ENABLE_SKOTTIE_SKSLEFFECT)

class SkSLShaderNode final : public sksg::CustomRenderNode {
public:
    explicit SkSLShaderNode(sk_sp<RenderNode> child, const SkSize& content_size)
        : INHERITED({std::move(child)})
        , fContentSize(content_size) {}

    sk_sp<SkShader> contentShader() {
        if (!fContentShader || this->hasChildrenInval()) {
            const auto& child = this->children()[0];
            child->revalidate(nullptr, SkMatrix::I());

            SkPictureRecorder recorder;
            child->render(recorder.beginRecording(SkRect::MakeSize(fContentSize)));

            fContentShader = recorder.finishRecordingAsPicture()
                    ->makeShader(SkTileMode::kRepeat, SkTileMode::kRepeat, SkFilterMode::kLinear,
                                 nullptr, nullptr);
        }
        return fContentShader;
    }

    SG_ATTRIBUTE(Shader, sk_sp<SkShader>, fEffectShader)

private:
    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        const auto& child = this->children()[0];
        return child->revalidate(ic, ctm);
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        const auto& bounds = this->bounds();
        const auto local_ctx = ScopedRenderContext(canvas, ctx)
                .setIsolation(bounds, canvas->getTotalMatrix(), true);

        canvas->saveLayer(&bounds, nullptr);
        this->children()[0]->render(canvas, local_ctx);

        SkPaint effect_paint;
        effect_paint.setShader(fEffectShader);
        effect_paint.setBlendMode(SkBlendMode::kSrcIn);

        canvas->drawPaint(effect_paint);
    }

    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }

    sk_sp<SkShader> fEffectShader;
    sk_sp<SkShader> fContentShader;
    const SkSize    fContentSize;

    using INHERITED = sksg::CustomRenderNode;
};

class SkSLEffectBase {
public:
    SkSLEffectBase(const skjson::ArrayValue& jprops, const AnimationBuilder& abuilder) {
        if (jprops.size() < 1) {
            return;
        }
        const skjson::ObjectValue* jSkSL = jprops[kSkSL_index];
        if (!jSkSL) {
            return;
        }
        const skjson::StringValue* jShader = (*jSkSL)["sh"];
        if (!jShader) {
            return;
        }
        SkString shader = SkString(jShader->begin(), jShader->size());
        auto result = SkRuntimeEffect::MakeForShader(shader, {});
        if (!result.effect) {
            abuilder.log(Logger::Level::kError, nullptr, "Failed to parse SkSL shader: %s",
                         result.errorText.c_str());
            return;
        }
        fEffect = std::move(result.effect);
    }

protected:
    enum : size_t {
        kSkSL_index         = 0,
        kFirstUniform_index = 1,
    };

    enum : int32_t {
        kSkSLProp_uniform = 0,
        kSkSLProp_image   = 98,
        kSkSLProp_layer   = 99,
    };

    struct ChildData {
        int                      type;
        SkString                 name;
        SkRuntimeEffect::ChildPtr child;
    };

    void bindUniforms(const skjson::ArrayValue& jprops,
                      const AnimationBuilder& abuilder,
                      AnimatablePropertyContainer* const& container) {
        for (size_t i = kFirstUniform_index; i < jprops.size(); i++) {
            const skjson::ObjectValue* jprop = jprops[i];
            if (!jprop) { continue; }
            const skjson::StringValue* uniformName = (*jprop)["nm"];
            if (!uniformName) { continue; }
            const int32_t raw_type = ParseDefault<int>((*jprop)["ty"], kSkSLProp_uniform);
            const int32_t kind = skia_rs_skottie_effects_sksl_prop_kind(raw_type);
            if ((kind == kSkSLProp_image || kind == kSkSLProp_layer) &&
                (!fEffect || !fEffect->findChild(std::string_view(uniformName->begin(),
                                                                  uniformName->size())))) {
                SKIA_LOG_W("ignoring undeclared SkSL child: %.*s",
                           SkToInt(uniformName->size()), uniformName->begin());
                continue;
            }
            if (kind == kSkSLProp_uniform) {
                auto uniformTuple = std::make_tuple(
                        SkString(uniformName->begin(), uniformName->size()),
                        std::make_unique<VectorValue>());
                fUniforms.push_back(std::move(uniformTuple));
                container->bind(abuilder, (*jprop)["v"], std::get<1>(fUniforms.back()).get());
            } else if (kind == kSkSLProp_image) {
                const skjson::ObjectValue* jimageRef = (*jprop)["v"];
                if (!jimageRef) {
                    continue;
                }
                const AnimationBuilder::ScopedAssetRef footageAsset(&abuilder, *jimageRef);
                const auto* asset_info = abuilder.loadFootageAsset(*footageAsset);
                if (asset_info && asset_info->fAsset) {
                    auto frameData = asset_info->fAsset->getFrameData(0);
                    SkSamplingOptions sampling(SkFilterMode::kLinear);
                    fChildren.push_back({kind,
                                         SkString(uniformName->begin(), uniformName->size()),
                                         frameData.image->makeShader(sampling)});
                } else {
                    SKIA_LOG_W("cannot find asset for custom shader effect");
                }
            } else if (kind == kSkSLProp_layer) {
                fChildren.push_back({kind,
                                     SkString(uniformName->begin(), uniformName->size()),
                                     SkRuntimeEffect::ChildPtr()});
            }
        }
    }

    sk_sp<SkData> buildUniformData() const {
        auto uniformData = SkData::MakeZeroInitialized(fEffect->uniformSize());
        SkASSERT(uniformData);
        for (const auto& uniform : fUniforms) {
            const auto& name = std::get<0>(uniform);
            const auto& data = std::get<1>(uniform);
            auto metadata = fEffect->findUniform(name.c_str());
            if (metadata && skia_rs_skottie_effects_sksl_uniform_copy_valid(
                                    metadata->count, data->size(),
                                    metadata->offset, uniformData->size())) {
                auto dst = reinterpret_cast<uint8_t*>(uniformData->writable_data())
                           + metadata->offset;
                std::memcpy(reinterpret_cast<void*>(dst), data->data(),
                            data->size() * sizeof(float));
            } else {
                SKIA_LOG_W("cannot set malformed uniform: %s", name.c_str());
            }
        }
        return uniformData;
    }

    std::vector<SkRuntimeEffect::ChildPtr> buildChildrenData(sk_sp<SkSLShaderNode> node) const {
        std::vector<SkRuntimeEffect::ChildPtr> childrenData(fEffect->children().size());
        for (const auto& childData : fChildren) {
            auto metadata = fEffect->findChild(childData.name.c_str());
            if (!metadata) {
                SKIA_LOG_W("cannot bind undeclared SkSL child: %s", childData.name.c_str());
                continue;
            }
            if (childData.type == kSkSLProp_layer) {
                childrenData[metadata->index] = (node->contentShader());
            } else if (childData.type == kSkSLProp_image) {
                childrenData[metadata->index] = childData.child;
            }
        }
        return childrenData;
    }

    sk_sp<SkRuntimeEffect>                                          fEffect;
    std::vector<std::tuple<SkString, std::unique_ptr<VectorValue>>> fUniforms;
    std::vector<ChildData>                                          fChildren;
};

class SkSLShaderAdapter final : public DiscardableAdapterBase<SkSLShaderAdapter, SkSLShaderNode>,
                                public SkSLEffectBase {
public:
    SkSLShaderAdapter(const skjson::ArrayValue& jprops,
                      const AnimationBuilder& abuilder,
                      sk_sp<SkSLShaderNode> node)
        : DiscardableAdapterBase<SkSLShaderAdapter, SkSLShaderNode>(std::move(node))
        , SkSLEffectBase(jprops, abuilder) {
        this->bindUniforms(jprops, abuilder, this);
    }

private:
    void onSync() override {
        if (!fEffect) {
            return;
        }
        sk_sp<SkShader> shader =
                fEffect->makeShader(buildUniformData(), buildChildrenData(this->node()));
        this->node()->setShader(std::move(shader));
    }
};

class SkSLColorFilterAdapter final
        : public DiscardableAdapterBase<SkSLColorFilterAdapter, sksg::ExternalColorFilter>
        , public SkSLEffectBase {
public:
    SkSLColorFilterAdapter(const skjson::ArrayValue& jprops,
                           const AnimationBuilder& abuilder,
                           sk_sp<sksg::ExternalColorFilter> node)
        : DiscardableAdapterBase<SkSLColorFilterAdapter, sksg::ExternalColorFilter>(std::move(node))
        , SkSLEffectBase(jprops, abuilder) {
        this->bindUniforms(jprops, abuilder, this);
    }

private:
    void onSync() override {
        if (!fEffect) {
            return;
        }
        auto cf = fEffect->makeColorFilter(buildUniformData());
        this->node()->setColorFilter(std::move(cf));
    }
};

#endif  // SK_ENABLE_SKOTTIE_SKSLEFFECT

// ============================================================================
// 31. Effects.cpp — EffectBuilder + MaskShaderEffectBase + all attach* methods
// ============================================================================

EffectBuilder::EffectBuilder(const AnimationBuilder* abuilder,
                             const SkSize& layer_size,
                             CompositionBuilder* cbuilder)
    : fBuilder(abuilder)
    , fCompBuilder(cbuilder)
    , fLayerSize(layer_size) {}

EffectBuilder::EffectBuilderT EffectBuilder::findBuilder(const skjson::ObjectValue& jeffect) const {
    const skjson::StringValue* mn = jeffect["mn"];
    const int32_t legacy_ty = ParseDefault<int>(jeffect["ty"], -1);

    const int32_t kind = skia_rs_skottie_effects_find_effect(
            mn ? reinterpret_cast<const uint8_t*>(mn->begin()) : nullptr,
            mn ? mn->size() : 0,
            legacy_ty);

    static constexpr EffectBuilderT kDispatchTable[] = {
        &EffectBuilder::attachBlackAndWhiteEffect,       // 0
        &EffectBuilder::attachBrightnessContrastEffect,  // 1
        &EffectBuilder::attachBulgeEffect,               // 2
        &EffectBuilder::attachCornerPinEffect,           // 3
        &EffectBuilder::attachDisplacementMapEffect,     // 4
        &EffectBuilder::attachDropShadowEffect,          // 5
        &EffectBuilder::attachEasyLevelsEffect,          // 6
        &EffectBuilder::attachFillEffect,                // 7
        &EffectBuilder::attachFractalNoiseEffect,        // 8
        &EffectBuilder::attachGaussianBlurEffect,        // 9
        &EffectBuilder::attachTransformEffect,           // 10
        &EffectBuilder::attachHueSaturationEffect,       // 11
        &EffectBuilder::attachInvertEffect,              // 12
        &EffectBuilder::attachLinearWipeEffect,          // 13
        &EffectBuilder::attachDirectionalBlurEffect,     // 14
        &EffectBuilder::attachProLevelsEffect,           // 15
        &EffectBuilder::attachRadialWipeEffect,          // 16
        &EffectBuilder::attachGradientEffect,            // 17
        &EffectBuilder::attachSharpenEffect,             // 18
        &EffectBuilder::attachShiftChannelsEffect,       // 19
        &EffectBuilder::attachThresholdEffect,           // 20
        &EffectBuilder::attachMotionTileEffect,          // 21
        &EffectBuilder::attachTintEffect,                // 22
        &EffectBuilder::attachTritoneEffect,             // 23
        &EffectBuilder::attachVenetianBlindsEffect,      // 24
        &EffectBuilder::attachSphereEffect,              // 25
        &EffectBuilder::attachCCTonerEffect,             // 26
        &EffectBuilder::attachSkSLColorFilter,           // 27
        &EffectBuilder::attachSkSLShader,                // 28
    };

    if (kind >= 0 && static_cast<size_t>(kind) < std::size(kDispatchTable)) {
        return kDispatchTable[kind];
    }

    fBuilder->log(Logger::Level::kWarning, &jeffect,
                  "Unsupported layer effect: %s", mn ? mn->begin() : "(unknown)");
    return nullptr;
}

sk_sp<sksg::RenderNode> EffectBuilder::attachEffects(const skjson::ArrayValue& jeffects,
                                                     sk_sp<sksg::RenderNode> layer) const {
    if (!layer) {
        return nullptr;
    }

    for (const skjson::ObjectValue* jeffect : jeffects) {
        if (!jeffect) {
            continue;
        }

        const auto builder = this->findBuilder(*jeffect);
        const skjson::ArrayValue* jprops = (*jeffect)["ef"];
        if (!builder || !jprops) {
            continue;
        }

        const AnimationBuilder::AutoPropertyTracker apt(
                fBuilder, *jeffect, PropertyObserver::NodeType::EFFECT);
        layer = (this->*builder)(*jprops, std::move(layer));

        if (!layer) {
            fBuilder->log(Logger::Level::kError, jeffect, "Invalid layer effect.");
            return nullptr;
        }
    }

    return layer;
}

sk_sp<sksg::RenderNode> EffectBuilder::attachStyles(const skjson::ArrayValue& jstyles,
                                                    sk_sp<sksg::RenderNode> layer) const {
#if !defined(SKOTTIE_DISABLE_STYLES)
    if (!layer) {
        return nullptr;
    }

    using StyleBuilder =
            sk_sp<sksg::RenderNode> (EffectBuilder::*)(const skjson::ObjectValue&,
                                                       sk_sp<sksg::RenderNode>) const;

    for (const skjson::ObjectValue* jstyle : jstyles) {
        if (!jstyle) {
            continue;
        }

        const auto raw_ty =
                ParseDefault<size_t>((*jstyle)["ty"], std::numeric_limits<size_t>::max());
        const int32_t style_kind = skia_rs_skottie_effects_find_style(
                raw_ty <= 7 ? static_cast<int32_t>(raw_ty) : -1);

        StyleBuilder builder = nullptr;
        switch (style_kind) {
            case 1: builder = &EffectBuilder::attachDropShadowStyle;   break;
            case 2: builder = &EffectBuilder::attachInnerShadowStyle;  break;
            case 3: builder = &EffectBuilder::attachOuterGlowStyle;    break;
            case 4: builder = &EffectBuilder::attachInnerGlowStyle;    break;
            case 7: builder = &EffectBuilder::attachColorOverlayStyle; break;
            default: break;
        }

        if (!builder) {
            fBuilder->log(Logger::Level::kWarning, jstyle, "Unsupported layer style.");
            continue;
        }

        layer = (this->*builder)(*jstyle, std::move(layer));
    }
#endif  // !defined(SKOTTIE_DISABLE_STYLES)

    return layer;
}

const skjson::Value& EffectBuilder::GetPropValue(const skjson::ArrayValue& jprops,
                                                 size_t prop_index) {
    static skjson::NullValue kNull;

    if (prop_index >= jprops.size()) {
        return kNull;
    }

    const skjson::ObjectValue* jprop = jprops[prop_index];
    return jprop ? (*jprop)["v"] : kNull;
}

EffectBuilder::LayerContent EffectBuilder::getLayerContent(int layer_index) const {
    if (LayerBuilder* lbuilder = fCompBuilder->layerBuilder(layer_index)) {
        return {lbuilder->getContentTree(*fBuilder, fCompBuilder), lbuilder->size()};
    }
    return {nullptr, {0, 0}};
}

MaskShaderEffectBase::MaskShaderEffectBase(sk_sp<sksg::RenderNode> child, const SkSize& ls)
    : fMaskEffectNode(sksg::MaskShaderEffect::Make(std::move(child)))
    , fLayerSize(ls) {}

void MaskShaderEffectBase::onSync() {
    const auto minfo = this->onMakeMask();
    fMaskEffectNode->setVisible(minfo.fVisible);
    fMaskEffectNode->setShader(std::move(minfo.fMaskShader));
}

// ============================================================================
// EffectBuilder::attach* methods (29 effects + 5 styles)
// ============================================================================

sk_sp<sksg::RenderNode> EffectBuilder::attachBlackAndWhiteEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<BlackAndWhiteAdapter>(
            jprops, *fBuilder, std::move(layer));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachBrightnessContrastEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<BrightnessContrastAdapter>(
            jprops, *fBuilder, std::move(layer));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachBulgeEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    auto shaderNode = sk_make_sp<BulgeNode>(std::move(layer), fLayerSize);
    return fBuilder->attachDiscardableAdapter<BulgeEffectAdapter>(
            jprops, *fBuilder, std::move(shaderNode));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachCCTonerEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    std::vector<sk_sp<sksg::Color>> colorNodes = {
        sksg::Color::Make(SK_ColorRED),
        sksg::Color::Make(SK_ColorRED),
        sksg::Color::Make(SK_ColorRED),
        sksg::Color::Make(SK_ColorRED),
        sksg::Color::Make(SK_ColorRED),
    };
    return fBuilder->attachDiscardableAdapter<CCTonerAdapter>(
            jprops, std::move(layer), *fBuilder, std::move(colorNodes));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachColorOverlayStyle(
        const skjson::ObjectValue& jstyle, sk_sp<sksg::RenderNode> layer) const {
    auto filter_node = fBuilder->attachDiscardableAdapter<ColorOverlayAdapter>(jstyle, *fBuilder);
    return sksg::ImageFilterEffect::Make(std::move(layer), std::move(filter_node));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachCornerPinEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    sk_sp<sksg::Matrix<SkMatrix>> matrix_node =
            fBuilder->attachDiscardableAdapter<CornerPinAdapter>(jprops, *fBuilder, fLayerSize);
    return sksg::TransformEffect::Make(std::move(layer), std::move(matrix_node));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachDirectionalBlurEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    auto imageFilterNode =
            fBuilder->attachDiscardableAdapter<DirectionalBlurAdapter>(jprops, *fBuilder);
    return sksg::ImageFilterEffect::Make(std::move(layer), std::move(imageFilterNode));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachDisplacementMapEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    const LayerContent displ = DisplacementMapAdapter::GetDisplacementSource(jprops, this);
    auto displ_node = DisplacementNode::Make(
            layer, fLayerSize, std::move(displ.fContent), displ.fSize);
    if (!displ_node) {
        return layer;
    }
    return fBuilder->attachDiscardableAdapter<DisplacementMapAdapter>(
            jprops, fBuilder, std::move(displ_node));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachDropShadowEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<DropShadowAdapter>(
            jprops, std::move(layer), *fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachFillEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<FillAdapter>(jprops, std::move(layer), *fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachFractalNoiseEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    auto fractal_noise = sk_make_sp<FractalNoiseNode>(std::move(layer));
    return fBuilder->attachDiscardableAdapter<FractalNoiseAdapter>(
            jprops, fBuilder, std::move(fractal_noise));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachGaussianBlurEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<GaussianBlurEffectAdapter>(
            jprops, std::move(layer), fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachOuterGlowStyle(
        const skjson::ObjectValue& jstyle, sk_sp<sksg::RenderNode> layer) const {
    return make_glow_effect(jstyle, *fBuilder, std::move(layer), GlowAdapter::Type::kOuterGlow);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachInnerGlowStyle(
        const skjson::ObjectValue& jstyle, sk_sp<sksg::RenderNode> layer) const {
    return make_glow_effect(jstyle, *fBuilder, std::move(layer), GlowAdapter::Type::kInnerGlow);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachGradientEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<GradientRampEffectAdapter>(
            jprops, std::move(layer), fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachHueSaturationEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<HueSaturationEffectAdapter>(
            jprops, std::move(layer), fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachInvertEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<InvertEffectAdapter>(
            jprops, std::move(layer), fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachEasyLevelsEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<EasyLevelsEffectAdapter>(
            jprops, std::move(layer), fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachProLevelsEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<ProLevelsEffectAdapter>(
            jprops, std::move(layer), fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachLinearWipeEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<LinearWipeAdapter>(
            jprops, std::move(layer), fLayerSize, fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachMotionTileEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<MotionTileAdapter>(
            jprops, std::move(layer), *fBuilder, fLayerSize);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachRadialWipeEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<RadialWipeAdapter>(
            jprops, std::move(layer), *fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachDropShadowStyle(
        const skjson::ObjectValue& jstyle, sk_sp<sksg::RenderNode> layer) const {
    return make_shadow_effect(jstyle, *fBuilder, std::move(layer),
                              ShadowAdapter::Type::kDropShadow);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachInnerShadowStyle(
        const skjson::ObjectValue& jstyle, sk_sp<sksg::RenderNode> layer) const {
    return make_shadow_effect(jstyle, *fBuilder, std::move(layer),
                              ShadowAdapter::Type::kInnerShadow);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachSharpenEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    auto imageFilterNode = fBuilder->attachDiscardableAdapter<SharpenAdapter>(jprops, *fBuilder);
    return sksg::ImageFilterEffect::Make(std::move(layer), std::move(imageFilterNode));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachShiftChannelsEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<ShiftChannelsEffectAdapter>(
            jprops, std::move(layer), fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachSkSLShader(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
#if defined(SK_ENABLE_SKOTTIE_SKSLEFFECT)
    auto shaderNode = sk_make_sp<SkSLShaderNode>(std::move(layer), fLayerSize);
    return fBuilder->attachDiscardableAdapter<SkSLShaderAdapter>(
            jprops, *fBuilder, std::move(shaderNode));
#else
    return layer;
#endif
}

sk_sp<sksg::RenderNode> EffectBuilder::attachSkSLColorFilter(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
#if defined(SK_ENABLE_SKOTTIE_SKSLEFFECT)
    auto cfNode = sksg::ExternalColorFilter::Make(std::move(layer));
    return fBuilder->attachDiscardableAdapter<SkSLColorFilterAdapter>(
            jprops, *fBuilder, std::move(cfNode));
#else
    return layer;
#endif
}

sk_sp<sksg::RenderNode> EffectBuilder::attachSphereEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    auto sphere = sk_make_sp<SphereNode>(std::move(layer), fLayerSize);
    return fBuilder->attachDiscardableAdapter<SphereAdapter>(jprops, fBuilder, std::move(sphere));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachThresholdEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<ThresholdAdapter>(
            jprops, std::move(layer), *fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachTintEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<TintAdapter>(jprops, std::move(layer), *fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachTransformEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    enum : size_t {
        kAnchorPoint_Index  = 0,
        kPosition_Index     = 1,
        kUniformScale_Index = 2,
        kScaleHeight_Index  = 3,
        kScaleWidth_Index   = 4,
        kSkew_Index         = 5,
        kSkewAxis_Index     = 6,
        kRotation_Index     = 7,
        kOpacity_Index      = 8,
    };

    auto transform_adapter = TransformAdapter2D::Make(*fBuilder,
                                                      GetPropValue(jprops, kAnchorPoint_Index),
                                                      GetPropValue(jprops, kPosition_Index),
                                                      nullptr,
                                                      GetPropValue(jprops, kRotation_Index),
                                                      GetPropValue(jprops, kSkew_Index),
                                                      GetPropValue(jprops, kSkewAxis_Index));
    if (!transform_adapter) {
        return nullptr;
    }

    auto transform_effect_node =
            sksg::TransformEffect::Make(std::move(layer), transform_adapter->node());
    return fBuilder->attachDiscardableAdapter<TransformEffectAdapter>(
            *fBuilder,
            GetPropValue(jprops, kOpacity_Index),
            GetPropValue(jprops, kUniformScale_Index),
            GetPropValue(jprops, kScaleWidth_Index),
            GetPropValue(jprops, kScaleHeight_Index),
            std::move(transform_adapter),
            std::move(transform_effect_node));
}

sk_sp<sksg::RenderNode> EffectBuilder::attachTritoneEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<TritoneAdapter>(jprops, std::move(layer), *fBuilder);
}

sk_sp<sksg::RenderNode> EffectBuilder::attachVenetianBlindsEffect(
        const skjson::ArrayValue& jprops, sk_sp<sksg::RenderNode> layer) const {
    return fBuilder->attachDiscardableAdapter<VenetianBlindsAdapter>(
            jprops, std::move(layer), fLayerSize, fBuilder);
}

}  // namespace internal
}  // namespace skottie
