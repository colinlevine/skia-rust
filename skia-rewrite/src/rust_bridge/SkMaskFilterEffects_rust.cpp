/*
 * Safe Rust bridge for:
 *   src/effects/SkEmbossMask.cpp, SkEmbossMaskFilter.cpp,
 *   SkShaderMaskFilterImpl.cpp, SkTableMaskFilter.cpp
 * (Phase 1 Layer 4.3 skia-rs-effects, GN target :skia).
 */

#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkBlurTypes.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkFlattenable.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPoint.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkImageFilters.h"
#include "include/effects/SkShaderMaskFilter.h"
#include "include/effects/SkTableMaskFilter.h"
#include "include/private/SkAlign.h"
#include "include/private/SkFloatingPoint.h"
#include "src/core/SkBlurMask.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkWriteBuffer.h"
#include "src/effects/SkEmbossMask.h"
#include "src/effects/SkEmbossMaskFilter.h"
#include "src/effects/SkShaderMaskFilterImpl.h"
#include "src/rust_bridge/gen/skia_rs_effects.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <utility>

static_assert(sizeof(SkEmbossMaskFilter::Light) == sizeof(EmbossLight));
static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkIPoint) == sizeof(IPoint));

namespace {
inline EmbossLight to_light(const SkEmbossMaskFilter::Light& l) { return std::bit_cast<EmbossLight>(l); }
inline SkEmbossMaskFilter::Light from_light(EmbossLight l) { return std::bit_cast<SkEmbossMaskFilter::Light>(l); }
inline EmbossLight* as_light(SkEmbossMaskFilter::Light* l) { return reinterpret_cast<EmbossLight*>(l); }
#ifndef SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
#define SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
inline const Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline SkIPoint from_ipt(IPoint p) { return std::bit_cast<SkIPoint>(p); }
}  // namespace

// ============================================================================
// SkEmbossMask & SkEmbossMaskFilter
// ============================================================================

void SkEmbossMask::Emboss(SkMaskBuilder* mask, const SkEmbossMaskFilter::Light& light) {
    SkASSERT(mask->fFormat == SkMask::k3D_Format);
    skia_rs_emboss_mask(mask->image(), mask->computeImageSize(), mask->fBounds.width(),
                        mask->fBounds.height(), mask->fRowBytes, to_light(light));
}

sk_sp<SkMaskFilter> SkEmbossMaskFilter::Make(SkScalar blurSigma, const Light& light) {
    Light newLight;
    return skia_rs_emboss_make_light(blurSigma, to_light(light), as_light(&newLight))
                   ? sk_sp<SkMaskFilter>(new SkEmbossMaskFilter(blurSigma, newLight))
                   : nullptr;
}

SkEmbossMaskFilter::SkEmbossMaskFilter(SkScalar blurSigma, const Light& light)
    : fLight(light), fBlurSigma(blurSigma) {
    SkASSERT(fBlurSigma > 0 && SkIsFinite(fLight.fDirection, 3));
}
SkMask::Format SkEmbossMaskFilter::getFormat() const { return SkMask::k3D_Format; }

bool SkEmbossMaskFilter::filterMask(SkMaskBuilder* dst, const SkMask& src,
                                    const SkMatrix& matrix, SkIPoint* margin) const {
    if (src.fFormat != SkMask::kA8_Format) return false;
    SkScalar sigma = matrix.mapRadius(fBlurSigma);
    if (!SkBlurMask::BoxBlur(dst, src, sigma, kInner_SkBlurStyle)) return false;
    dst->format() = SkMask::k3D_Format;
    if (margin) *margin = from_ipt(skia_rs_emboss_margin(sigma));
    if (!src.fImage) return true;

    uint8_t* alphaPlane = dst->image();
    size_t totalSize = dst->computeTotalImageSize();
    if (totalSize == 0) return false;
    size_t planeSize = dst->computeImageSize();
    SkASSERT(planeSize != 0);
    dst->image() = SkMaskBuilder::AllocImage(totalSize);
    memcpy(dst->image(), alphaPlane, planeSize);
    SkMaskBuilder::FreeImage(alphaPlane);

    SkEmbossMask::Emboss(dst, from_light(skia_rs_emboss_transform_light(to_light(fLight), as_mat(&matrix))));
    memcpy(dst->image(), src.fImage, src.computeImageSize());
    return true;
}

sk_sp<SkFlattenable> SkEmbossMaskFilter::CreateProc(SkReadBuffer& buffer) {
    Light light;
    if (!buffer.readByteArray(&light, sizeof(Light))) return nullptr;
    light.fPad = 0;
    return Make(buffer.readScalar(), light);
}

void SkEmbossMaskFilter::flatten(SkWriteBuffer& buffer) const {
    Light tmpLight = fLight;
    tmpLight.fPad = 0;
    buffer.writeByteArray(&tmpLight, sizeof(tmpLight));
    buffer.writeScalar(fBlurSigma);
}

std::pair<sk_sp<SkImageFilter>, bool> SkEmbossMaskFilter::asImageFilter(
        const SkMatrix&, const SkPaint& paint) const {
    auto coverageBlurred = SkImageFilters::Blur(fBlurSigma, fBlurSigma, nullptr);
    sk_sp<SkShader> srcShader = SkShaders::Color(paint.getColor4f(), nullptr);
    if (paint.getShader()) {
        srcShader = SkShaders::Blend(SkBlendMode::kDstIn, paint.refShader(), std::move(srcShader));
    }
    srcShader = srcShader->makeWithColorFilter(paint.refColorFilter());
    auto srcColor = SkImageFilters::Shader(
            std::move(srcShader),
            paint.isDither() ? SkImageFilters::Dither::kYes : SkImageFilters::Dither::kNo);
    float ambientf = fLight.fAmbient / 255.f;
    auto ambient = SkImageFilters::Shader(SkShaders::Color({ambientf, ambientf, ambientf, 1}, nullptr));
    SkPoint3 dir = SkPoint3::Make(fLight.fDirection[0], fLight.fDirection[1], fLight.fDirection[2]);
    const float surfaceScale = -255.f / 32.f;
    auto diffuseCF = SkImageFilters::DistantLitDiffuse(dir, SK_ColorWHITE, surfaceScale, 1, coverageBlurred);
    auto ambDiff = SkImageFilters::Blend(SkBlendMode::kModulate, srcColor,
                                         SkImageFilters::Blend(SkBlendMode::kPlus, diffuseCF, ambient));
    auto specular = LegacySpecular(dir, SK_ColorWHITE, surfaceScale, 1,
                                   static_cast<float>((fLight.fSpecular >> 4) + 1), coverageBlurred);
    auto finalFilter = SkImageFilters::Blend(SkBlendMode::kPlus, ambDiff, specular);
    return {SkImageFilters::Blend(SkBlendMode::kDstIn, finalFilter, nullptr), true};
}

// ============================================================================
// SkShaderMaskFilterImpl
// ============================================================================

sk_sp<SkFlattenable> SkShaderMaskFilterImpl::CreateProc(SkReadBuffer& buffer) {
    return SkShaderMaskFilter::Make(buffer.readShader());
}
void SkShaderMaskFilterImpl::flatten(SkWriteBuffer& buffer) const { buffer.writeFlattenable(fShader.get()); }

bool SkShaderMaskFilterImpl::filterMask(SkMaskBuilder* dst, const SkMask& src, const SkMatrix& ctm,
                                        SkIPoint* margin) const {
    if (src.fFormat != SkMask::kA8_Format) return false;
    if (margin) margin->set(0, 0);
    dst->bounds() = src.fBounds;
    dst->rowBytes() = src.fBounds.width();
    dst->format() = SkMask::kA8_Format;
    if (!src.fImage) { dst->image() = nullptr; return true; }
    size_t size = dst->computeImageSize();
    if (0 == size) return false;
    dst->image() = SkMaskBuilder::AllocImage(size);
    skia_rs_mask_rect_copy_bytes(dst->image(), dst->fRowBytes, src.fImage, src.fRowBytes,
                                 static_cast<size_t>(src.fBounds.width()),
                                 static_cast<size_t>(src.fBounds.height()));
    SkBitmap bitmap;
    if (!bitmap.installPixels(SkImageInfo::MakeA8(dst->fBounds.width(), dst->fBounds.height()),
                              dst->image(), dst->fRowBytes)) {
        return false;
    }
    SkPaint paint;
    paint.setShader(fShader);
    paint.setBlendMode(SkBlendMode::kSrcIn);
    SkCanvas canvas(bitmap);
    canvas.translate(-SkIntToScalar(dst->fBounds.fLeft), -SkIntToScalar(dst->fBounds.fTop));
    canvas.concat(ctm);
    canvas.drawPaint(paint);
    return true;
}

std::pair<sk_sp<SkImageFilter>, bool> SkShaderMaskFilterImpl::asImageFilter(const SkMatrix&,
                                                                            const SkPaint&) const {
    return {SkImageFilters::Blend(SkBlendMode::kDstIn, SkImageFilters::Shader(fShader), nullptr), false};
}
sk_sp<SkMaskFilter> SkShaderMaskFilter::Make(sk_sp<SkShader> shader) {
    return shader ? sk_sp<SkMaskFilter>(new SkShaderMaskFilterImpl(std::move(shader))) : nullptr;
}
void SkShaderMaskFilter::RegisterFlattenables() {
    SK_REGISTER_FLATTENABLE(SkShaderMaskFilterImpl);
    SkFlattenable::Register("SkShaderMF", SkShaderMaskFilterImpl::CreateProc);
}

// ============================================================================
// SkTableMaskFilter
// ============================================================================

class SkTableMaskFilterImpl : public SkMaskFilterBase {
public:
    explicit SkTableMaskFilterImpl(const uint8_t table[256]) { memcpy(fTable, table, sizeof(fTable)); }
    SkMask::Format getFormat() const override { return SkMask::kA8_Format; }
    bool filterMask(SkMaskBuilder* dst, const SkMask& src, const SkMatrix&, SkIPoint* margin) const override {
        if (src.fFormat != SkMask::kA8_Format || src.fBounds.width() > (1 << 30)) return false;
        dst->bounds() = src.fBounds;
        dst->rowBytes() = SkAlign4(dst->fBounds.width());
        dst->format() = SkMask::kA8_Format;
        dst->image() = nullptr;
        if (src.fImage) {
            auto imgSize = dst->computeImageSize();
            if (imgSize == 0) return false;
            dst->image() = SkMaskBuilder::AllocImage(imgSize);
            skia_rs_table_apply_mask(src.fImage, src.fRowBytes, dst->image(), dst->fRowBytes,
                                     static_cast<size_t>(dst->fBounds.width()),
                                     static_cast<size_t>(dst->fBounds.height()), fTable);
        }
        if (margin) margin->set(0, 0);
        return true;
    }
    SkMaskFilterBase::Type type() const override { return SkMaskFilterBase::Type::kTable; }
    std::pair<sk_sp<SkImageFilter>, bool> asImageFilter(const SkMatrix&, const SkPaint&) const override {
        return {SkImageFilters::ColorFilter(SkColorFilters::TableARGB(fTable, nullptr, nullptr, nullptr), nullptr), false};
    }

protected:
    ~SkTableMaskFilterImpl() override = default;
    void flatten(SkWriteBuffer& wb) const override { wb.writeByteArray(fTable, 256); }

private:
    SK_FLATTENABLE_HOOKS(SkTableMaskFilterImpl)
    SkTableMaskFilterImpl() { for (int i = 0; i < 256; i++) fTable[i] = static_cast<uint8_t>(i); }
    uint8_t fTable[256];
    friend class SkTableMaskFilter;
};

sk_sp<SkFlattenable> SkTableMaskFilterImpl::CreateProc(SkReadBuffer& buffer) {
    uint8_t table[256];
    return buffer.readByteArray(table, 256) ? sk_sp<SkFlattenable>(SkTableMaskFilter::Create(table)) : nullptr;
}

SkMaskFilter* SkTableMaskFilter::Create(const uint8_t table[256]) { return new SkTableMaskFilterImpl(table); }
SkMaskFilter* SkTableMaskFilter::CreateGamma(SkScalar gamma) {
    uint8_t table[256]; MakeGammaTable(table, gamma); return new SkTableMaskFilterImpl(table);
}
SkMaskFilter* SkTableMaskFilter::CreateClip(uint8_t min, uint8_t max) {
    uint8_t table[256]; MakeClipTable(table, min, max); return new SkTableMaskFilterImpl(table);
}
void SkTableMaskFilter::MakeGammaTable(uint8_t table[256], SkScalar gamma) { skia_rs_table_make_gamma(table, gamma); }
void SkTableMaskFilter::MakeClipTable(uint8_t table[256], uint8_t min, uint8_t max) { skia_rs_table_make_clip(table, min, max); }
void SkTableMaskFilter::RegisterFlattenables() {
    SK_REGISTER_FLATTENABLE(SkTableMaskFilterImpl);
    SkFlattenable::Register("SkTableMF", SkTableMaskFilterImpl::CreateProc);
}
