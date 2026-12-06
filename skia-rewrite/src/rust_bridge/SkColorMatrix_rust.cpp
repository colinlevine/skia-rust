/*
 * Safe Rust bridge for:
 *   src/effects/SkColorMatrix.cpp
 *   src/effects/SkColorMatrixFilter.cpp
 *   src/effects/SkHighContrastFilter.cpp
 * (Phase 1 Layer 4.2 skia-rs-colorfilters, GN target :skia).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkColorMatrix.h"
#include "include/effects/SkHighContrastFilter.h"
#include "include/effects/SkRuntimeEffect.h"
#include "src/core/SkColorFilterPriv.h"
#include "src/core/SkKnownRuntimeEffects.h"
#include "src/rust_bridge/gen/skia_rs_colorfilters.h"

#include <cstddef>
#include <cstdint>

enum SkYUVColorSpace : int;

struct HighContrastUniforms {
    float grayscale;
    float invert_style;
    float contrast;
};

static_assert(sizeof(SkColorMatrix) == sizeof(ColorMatrix));
static_assert(sizeof(SkHighContrastConfig) == 12);
static_assert(offsetof(SkHighContrastConfig, fGrayscale) == 0);
static_assert(offsetof(SkHighContrastConfig, fInvertStyle) == 4);
static_assert(offsetof(SkHighContrastConfig, fContrast) == 8);
static_assert(sizeof(HighContrastUniforms) == 12);

#if defined(SK_YUV_COLOR_SPACE_HIGH_PRECISION)
static constexpr bool kYUVHighPrecision = true;
#else
static constexpr bool kYUVHighPrecision = false;
#endif

SkColorMatrix SkColorMatrix::RGBtoYUV(SkYUVColorSpace cs) {
    SkColorMatrix m; skia_rs_color_matrix_rgb_to_yuv(static_cast<int>(cs), kYUVHighPrecision, m.fMat.data()); return m;
}
SkColorMatrix SkColorMatrix::YUVtoRGB(SkYUVColorSpace cs) {
    SkColorMatrix m; skia_rs_color_matrix_yuv_to_rgb(static_cast<int>(cs), kYUVHighPrecision, m.fMat.data()); return m;
}
void SkColorMatrix::setIdentity() { skia_rs_color_matrix_set_identity(fMat.data()); }
void SkColorMatrix::setScale(float r, float g, float b, float a) { skia_rs_color_matrix_set_scale(fMat.data(), r, g, b, a); }
void SkColorMatrix::postTranslate(float dr, float dg, float db, float da) { skia_rs_color_matrix_post_translate(fMat.data(), dr, dg, db, da); }
void SkColorMatrix::setConcat(const SkColorMatrix& a, const SkColorMatrix& b) { skia_rs_color_matrix_set_concat(fMat.data(), a.fMat.data(), b.fMat.data()); }
void SkColorMatrix::setSaturation(float sat) { skia_rs_color_matrix_set_saturation(fMat.data(), sat); }

sk_sp<SkColorFilter> SkColorFilters::Lighting(SkColor mul, SkColor add) {
    LightingResult res = skia_rs_color_filter_classify_lighting(mul, add);
    return res.is_blend ? SkColorFilters::Blend(res.blend_color, SkBlendMode::kModulate)
                        : SkColorFilters::Matrix(res.matrix);
}

sk_sp<SkColorFilter> SkHighContrastFilter::Make(const SkHighContrastConfig& config) {
    HighContrastUniforms uniforms;
    if (!skia_rs_high_contrast_compute_uniforms(
                reinterpret_cast<const HighContrastConfig*>(&config), &uniforms)) {
        return nullptr;
    }
    const SkRuntimeEffect* effect =
            GetKnownRuntimeEffect(SkKnownRuntimeEffects::StableKey::kHighContrast);
    const SkAlphaType kUnpremul = kUnpremul_SkAlphaType;
    return SkColorFilterPriv::WithWorkingFormat(
            effect->makeColorFilter(SkData::MakeWithCopy(&uniforms, sizeof(uniforms))),
            &SkNamedTransferFn::kLinear, nullptr, &kUnpremul);
}
