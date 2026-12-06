/*
 * Safe Rust bridge for src/core/SkBlurEngine.cpp (GN target :core).
 */

#include "src/core/SkBlurEngine.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/private/SkAssert.h"
#include "src/core/SkBitmapDevice.h"
#include "src/core/SkDevice.h"
#include "src/core/SkKnownRuntimeEffects.h"
#include "src/core/SkSpecialImage.h"
#include "src/rust_bridge/gen/skia_rs_effects.h"

#include <array>
#include <bit>
#include <cstddef>
#include <cstdint>
#include <utility>

static_assert(sizeof(SkSize) == sizeof(Size));
static_assert(sizeof(SkISize) == sizeof(ISize));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkV4) == 16);
static_assert(sizeof(RenderBlurPlan) == 88);

namespace {
#ifndef SKIA_RS_U_Size_anonymous_to_size_SkSize_c40dcd
#define SKIA_RS_U_Size_anonymous_to_size_SkSize_c40dcd
inline Size to_size(SkSize s) { return std::bit_cast<Size>(s); }
#endif
#ifndef SKIA_RS_U_ISize_anonymous_to_isize_SkISize_b1ecce
#define SKIA_RS_U_ISize_anonymous_to_isize_SkISize_b1ecce
inline ISize to_isize(SkISize s) { return std::bit_cast<ISize>(s); }
#endif
#ifndef SKIA_RS_U_IRect_anonymous_to_irect_SkIRect_c6f8b8
#define SKIA_RS_U_IRect_anonymous_to_irect_SkIRect_c6f8b8
inline IRect to_irect(SkIRect r) { return std::bit_cast<IRect>(r); }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_irect_IRect_36dbea
#define SKIA_RS_U_SkIRect_anonymous_from_irect_IRect_36dbea
inline SkIRect from_irect(IRect r) { return std::bit_cast<SkIRect>(r); }
#endif
inline IRect* as_irect(SkIRect* r) { return reinterpret_cast<IRect*>(r); }
inline V4* as_v4(SkV4* v) { return reinterpret_cast<V4*>(v); }

static sk_sp<SkSpecialImage> eval_raster_blur(SkSize sigma, sk_sp<SkSpecialImage> input,
                                              const SkIRect& originalSrcBounds,
                                              const SkIRect& originalDstBounds, bool isA8) {
    SkBitmap src;
    if (!SkSpecialImages::AsBitmap(input.get(), &src)) return nullptr;
    const int32_t winX = isA8 ? skia_rs_blur_engine_raster_a8_window(sigma.width())
                              : skia_rs_blur_engine_raster_8888_window(sigma.width());
    SkIRect dstBounds = originalDstBounds;
    if (winX > 1) dstBounds.outset(0, SkBlurEngine::SigmaToRadius(sigma.height()));

    SkBitmap dst;
    SkImageInfo dstII = src.info().makeWH(dstBounds.width(), dstBounds.height());
    if (dstII.alphaType() == kOpaque_SkAlphaType) dstII = dstII.makeAlphaType(kPremul_SkAlphaType);
    if (!dst.tryAllocPixels(dstII)) return nullptr;
    dst.eraseColor(SK_ColorTRANSPARENT);

    auto evalFn = isA8 ? skia_rs_blur_engine_eval_a8 : skia_rs_blur_engine_eval_8888;
    evalFn(to_size(sigma),
           static_cast<const uint8_t*>(src.getPixels()), src.height() > 0 ? src.computeByteSize() : 0,
           src.rowBytesAsPixels(), to_irect(originalSrcBounds),
           static_cast<uint8_t*>(dst.getPixels()), dst.height() > 0 ? dst.computeByteSize() : 0,
           dst.rowBytesAsPixels(), to_irect(dstBounds), to_irect(originalDstBounds));
    dst.setImmutable();
    return SkSpecialImages::MakeFromRaster(originalDstBounds.makeOffset(-dstBounds.topLeft()),
                                           dst, SkSurfaceProps{});
}

template <bool IsA8>
class RasterBoxBlurAlgorithm : public SkBlurEngine::Algorithm {
public:
    float maxSigma() const override {
        static constexpr float kMaxSigma = 135.f;
        SkASSERT(SkBlurEngine::BoxBlurWindow(kMaxSigma) <= 255);
        return kMaxSigma;
    }
    bool supportsOnlyDecalTiling() const override { return true; }
    sk_sp<SkSpecialImage> blur(SkSize sigma, sk_sp<SkSpecialImage> input,
                               const SkIRect& originalSrcBounds, SkTileMode tileMode,
                               const SkIRect& originalDstBounds) const override {
        SkASSERT(tileMode == SkTileMode::kDecal &&
                 SkIRect::MakeSize(input->dimensions()).contains(originalSrcBounds));
        return eval_raster_blur(sigma, std::move(input), originalSrcBounds, originalDstBounds, IsA8);
    }
};

class RasterShaderBlurAlgorithm : public SkShaderBlurAlgorithm {
public:
    sk_sp<SkDevice> makeDevice(const SkImageInfo& imageInfo) const override {
        return SkBitmapDevice::Create(imageInfo, SkSurfaceProps{});
    }
};

class RasterBlurEngine : public SkBlurEngine {
public:
    const Algorithm* findAlgorithm(SkSize, SkColorType colorType) const override {
        if (colorType == kAlpha_8_SkColorType) return &fA8;
        if (colorType == kRGBA_8888_SkColorType || colorType == kBGRA_8888_SkColorType) return &f8888;
        return &fShader;
    }
private:
    RasterShaderBlurAlgorithm fShader;
    RasterBoxBlurAlgorithm<false> f8888;
    RasterBoxBlurAlgorithm<true> fA8;
};
}  // namespace

const SkBlurEngine* SkBlurEngine::GetRasterBlurEngine() {
    static const RasterBlurEngine kInstance;
    return &kInstance;
}

void SkShaderBlurAlgorithm::Compute2DBlurKernel(SkSize sigma, SkISize radius, SkSpan<float> kernel) {
    SkASSERT(SkBlurEngine::SigmaToRadius(sigma.width()) == radius.width() &&
             SkBlurEngine::SigmaToRadius(sigma.height()) == radius.height());
    skia_rs_blur_engine_compute_2d_kernel(to_size(sigma), to_isize(radius), kernel.data(), kernel.size());
}

void SkShaderBlurAlgorithm::Compute2DBlurKernel(SkSize sigma, SkISize radii,
                                                std::array<SkV4, kMaxSamples / 4>& kernel) {
    static_assert(sizeof(kernel) == sizeof(std::array<float, kMaxSamples>) && alignof(float) == alignof(SkV4));
    Compute2DBlurKernel(sigma, radii, SkSpan<float>(kernel[0].ptr(), kMaxSamples));
}

void SkShaderBlurAlgorithm::Compute2DBlurOffsets(SkISize radius,
                                                 std::array<SkV4, kMaxSamples / 2>& offsets) {
    skia_rs_blur_engine_compute_2d_offsets(to_isize(radius), as_v4(offsets.data()));
}

void SkShaderBlurAlgorithm::Compute1DBlurLinearKernel(
        float sigma, int radius, std::array<SkV4, kMaxSamples / 2>& offsetsAndKernel) {
    SkASSERT(sigma <= kMaxLinearSigma && radius == SkBlurEngine::SigmaToRadius(sigma) &&
             LinearKernelWidth(radius) <= kMaxSamples);
    skia_rs_blur_engine_compute_1d_linear_kernel(sigma, radius, as_v4(offsetsAndKernel.data()));
}

static SkKnownRuntimeEffects::StableKey to_stablekey(int kernelWidth, uint32_t baseKey) {
    SkASSERT(kernelWidth >= 2 && kernelWidth <= SkShaderBlurAlgorithm::kMaxSamples);
    return static_cast<SkKnownRuntimeEffects::StableKey>(
            baseKey + skia_rs_blur_engine_stable_key_offset(kernelWidth));
}

const SkRuntimeEffect* SkShaderBlurAlgorithm::GetLinearBlur1DEffect(int radius) {
    return GetKnownRuntimeEffect(to_stablekey(
            LinearKernelWidth(radius), static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k1DBlurBase)));
}

const SkRuntimeEffect* SkShaderBlurAlgorithm::GetBlur2DEffect(const SkISize& radii) {
    return GetKnownRuntimeEffect(to_stablekey(
            KernelWidth(radii.width()) * KernelWidth(radii.height()),
            static_cast<uint32_t>(SkKnownRuntimeEffects::StableKey::k2DBlurBase)));
}

sk_sp<SkSpecialImage> SkShaderBlurAlgorithm::renderBlur(
        SkRuntimeShaderBuilder* blurEffectBuilder, SkFilterMode filter, SkISize radii,
        sk_sp<SkSpecialImage> input, const SkIRect& srcRect, SkTileMode tileMode,
        const SkIRect& dstRect) const {
    sk_sp<SkDevice> device = this->makeDevice(SkImageInfo::Make(
            {dstRect.width(), dstRect.height()}, input->colorType(), kPremul_SkAlphaType,
            input->colorInfo().refColorSpace()));
    if (!device) return nullptr;
    SkIRect subset = SkIRect::MakeSize(dstRect.size());
    device->clipRect(SkRect::Make(subset), SkClipOp::kIntersect, false);
    device->setLocalToDevice(SkM44::Translate(-dstRect.left(), -dstRect.top()));
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);

    RenderBlurPlan plan = skia_rs_blur_engine_plan_render_blur_rects(
            to_irect(srcRect), to_isize(input->backingStoreDimensions()), to_isize(radii),
            to_irect(dstRect), static_cast<int32_t>(tileMode));
    SkIRect fastDst = from_irect(plan.fast_dst_rect);
    if (!fastDst.isEmpty()) {
        blurEffectBuilder->child("child") =
                input->asShader(static_cast<SkTileMode>(plan.fast_tile_mode), filter, SkMatrix::I(), false);
        paint.setShader(blurEffectBuilder->makeShader());
        device->drawRect(SkRect::Make(fastDst), paint);
    }
    if (plan.strict_border_count > 0) {
        blurEffectBuilder->child("child") = input->makeSubset(srcRect)->asShader(
                tileMode, filter, SkMatrix::Translate(srcRect.left(), srcRect.top()));
        paint.setShader(blurEffectBuilder->makeShader());
        for (int i = 0; i < plan.strict_border_count; ++i) {
            device->drawRect(SkRect::Make(from_irect(plan.strict_borders[i])), paint);
        }
    }
    device->setImmutable();
    return device->snapSpecial(subset);
}

sk_sp<SkSpecialImage> SkShaderBlurAlgorithm::evalBlur2D(
        SkSize sigma, SkISize radii, sk_sp<SkSpecialImage> input, const SkIRect& srcRect,
        SkTileMode tileMode, const SkIRect& dstRect) const {
    std::array<SkV4, kMaxSamples / 4> kernel;
    std::array<SkV4, kMaxSamples / 2> offsets;
    Compute2DBlurKernel(sigma, radii, kernel);
    Compute2DBlurOffsets(radii, offsets);
    SkRuntimeShaderBuilder builder{sk_ref_sp(GetBlur2DEffect(radii))};
    builder.uniform("kernel") = kernel;
    builder.uniform("offsets") = offsets;
    return this->renderBlur(&builder, SkFilterMode::kNearest, radii, std::move(input), srcRect, tileMode, dstRect);
}

sk_sp<SkSpecialImage> SkShaderBlurAlgorithm::evalBlur1D(
        float sigma, int radius, SkV2 dir, sk_sp<SkSpecialImage> input,
        SkIRect srcRect, SkTileMode tileMode, SkIRect dstRect) const {
    std::array<SkV4, kMaxSamples / 2> offsetsAndKernel;
    Compute1DBlurLinearKernel(sigma, radius, offsetsAndKernel);
    SkRuntimeShaderBuilder builder{sk_ref_sp(GetLinearBlur1DEffect(radius))};
    builder.uniform("offsetsAndKernel") = offsetsAndKernel;
    builder.uniform("dir") = dir;
    return this->renderBlur(&builder, SkFilterMode::kLinear, {dir.x ? radius : 0, dir.y ? radius : 0},
                            std::move(input), srcRect, tileMode, dstRect);
}

sk_sp<SkSpecialImage> SkShaderBlurAlgorithm::blur(
        SkSize sigma, sk_sp<SkSpecialImage> src, const SkIRect& srcRect,
        SkTileMode tileMode, const SkIRect& dstRect) const {
    SkASSERT(sigma.width() <= kMaxLinearSigma && sigma.height() <= kMaxLinearSigma);
    int radiusX = SkBlurEngine::SigmaToRadius(sigma.width());
    int radiusY = SkBlurEngine::SigmaToRadius(sigma.height());
    if (KernelWidth(radiusX) * KernelWidth(radiusY) <= kMaxSamples && radiusX > 0 && radiusY > 0) {
        return this->evalBlur2D(sigma, {radiusX, radiusY}, std::move(src), srcRect, tileMode, dstRect);
    }
    SkIRect interSrc = srcRect, interDst = dstRect;
    if (radiusX > 0) {
        if (radiusY > 0 && !skia_rs_blur_engine_plan_intermediate_dst(
                                   to_irect(srcRect), to_irect(dstRect), radiusY,
                                   static_cast<int32_t>(tileMode), as_irect(&interDst))) {
            return nullptr;
        }
        src = this->evalBlur1D(sigma.width(), radiusX, {1.f, 0.f}, std::move(src), srcRect, tileMode, interDst);
        if (!src) return nullptr;
        interSrc = SkIRect::MakeWH(src->width(), src->height());
        interDst = dstRect.makeOffset(-interDst.left(), -interDst.top());
    }
    if (radiusY > 0) {
        src = this->evalBlur1D(sigma.height(), radiusY, {0.f, 1.f}, std::move(src), interSrc, tileMode, interDst);
    }
    return src;
}
