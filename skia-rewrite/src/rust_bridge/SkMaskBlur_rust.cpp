/*
 * Safe Rust bridge for Layer 2.4 skia-rs-core-types:
 *   SkMask.cpp, SkBlurMask.cpp, SkGaussFilter.cpp, SkMaskGamma.cpp, SkMaskCache.cpp.
 */

#include "include/core/SkBlurTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMath.h"
#include "include/private/SkSafe32.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTPin.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkBlurMask.h"
#include "src/core/SkCachedData.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkGaussFilter.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskBlurFilter.h"
#include "src/core/SkMaskCache.h"
#include "src/core/SkMaskGamma.h"
#include "src/core/SkMathPriv.h"
#include "src/core/SkResourceCache.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTLazy.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/rust_bridge/gen/skia_rs_core_types.h"

#include <bit>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <utility>

class SkDiscardableMemory;

static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkRect) == 16);
static_assert(sizeof(SkSize) == 8);
static_assert(SkGaussFilter::kGaussArrayMax == 6);
static_assert(offsetof(PreparedMaskDest, bounds) == 0);
static_assert(offsetof(PreparedMaskDest, row_bytes) == 16);

namespace {
inline const IRect* as_irect(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#ifndef SKIA_RS_U_SkIRect_anonymous_from_irect_IRect_36dbea
#define SKIA_RS_U_SkIRect_anonymous_from_irect_IRect_36dbea
inline SkIRect from_irect(IRect r) { return std::bit_cast<SkIRect>(r); }
#endif
inline const Rect* as_rect(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
inline Size* as_size(SkSize* s) { return reinterpret_cast<Size*>(s); }
}  // namespace

// ============================================================================
// SkMask & SkMaskBuilder
// ============================================================================

size_t SkMask::computeImageSize() const { return skia_rs_mask_compute_image_size(as_irect(&fBounds), fRowBytes); }
size_t SkMask::computeTotalImageSize() const {
    return skia_rs_mask_compute_total_image_size(as_irect(&fBounds), fRowBytes, static_cast<uint8_t>(fFormat));
}

uint8_t* SkMaskBuilder::AllocImage(size_t size, AllocType at) {
    size_t aligned = skia_rs_mask_alloc_image_aligned_size(size);
    unsigned flags = SK_MALLOC_THROW | (at == kZeroInit_Alloc ? SK_MALLOC_ZERO_INITIALIZE : 0);
    return static_cast<uint8_t*>(sk_malloc_flags(aligned, flags));
}
void SkMaskBuilder::FreeImage(void* image) { sk_free(image); }

SkMaskBuilder SkMaskBuilder::PrepareDestination(int radiusX, int radiusY, const SkMask& src) {
    SkMaskBuilder dst;
    dst.image() = nullptr;
    dst.format() = SkMask::kA8_Format;
    PreparedMaskDest prepared = skia_rs_mask_prepare_destination(radiusX, radiusY, as_irect(&src.fBounds));
    if (!prepared.valid) {
        dst.bounds().setEmpty();
        dst.rowBytes() = 0;
        return dst;
    }
    dst.bounds() = from_irect(prepared.bounds);
    dst.rowBytes() = prepared.row_bytes;
    if (src.fImage) dst.image() = SkMaskBuilder::AllocImage(prepared.to_alloc);
    return dst;
}

const void* SkMask::getAddr(int x, int y) const {
    SkASSERT(kBW_Format != fFormat && fBounds.contains(x, y) && fImage);
    ptrdiff_t offset = 0;
    SkAssertResult(skia_rs_mask_get_addr_offset(
            as_irect(&fBounds), fRowBytes, static_cast<uint8_t>(fFormat), x, y, &offset));
    return reinterpret_cast<const char*>(fImage) + offset;
}

// ============================================================================
// SkBlurMask
// ============================================================================

SkScalar SkBlurMask::ConvertRadiusToSigma(SkScalar radius) { return skia_rs_blur_mask_convert_radius_to_sigma(radius); }
SkScalar SkBlurMask::ConvertSigmaToRadius(SkScalar sigma) { return skia_rs_blur_mask_convert_sigma_to_radius(sigma); }

bool SkBlurMask::BoxBlur(SkMaskBuilder* dst, const SkMask& src, SkScalar sigma,
                         SkBlurStyle style, SkIVector* margin) {
    SkASSERT(dst);
    if (src.fFormat != SkMask::kBW_Format && src.fFormat != SkMask::kA8_Format &&
        src.fFormat != SkMask::kARGB32_Format && src.fFormat != SkMask::kLCD16_Format) {
        return false;
    }
    SkMaskBlurFilter blurFilter{sigma, sigma};
    if (blurFilter.hasNoBlur()) {
        if (style != kOuter_SkBlurStyle) return false;
        dst->image() = nullptr;
        dst->bounds() = SkIRect::MakeEmpty();
        dst->rowBytes() = dst->fBounds.width();
        dst->format() = SkMask::kA8_Format;
        if (margin) *margin = SkIVector{0, 0};
        return true;
    }
    const SkIVector border = blurFilter.blur(src, dst);
    if (src.fImage && !dst->fImage) return false;
    if (margin) *margin = border;
    if (!src.fImage) {
        if (style == kInner_SkBlurStyle) {
            dst->bounds() = src.fBounds;
            dst->rowBytes() = dst->fBounds.width();
        }
        return true;
    }
    const size_t sw = static_cast<size_t>(src.fBounds.width());
    const size_t sh = static_cast<size_t>(src.fBounds.height());
    const uint8_t srcFmt = static_cast<uint8_t>(src.fFormat);
    switch (style) {
        case kNormal_SkBlurStyle: break;
        case kSolid_SkBlurStyle:
            skia_rs_blur_mask_clamp_solid(&dst->image()[border.x() + border.y() * dst->fRowBytes],
                                          dst->fRowBytes, src.fImage, src.fRowBytes, srcFmt, sw, sh, SK_A32_SHIFT);
            break;
        case kOuter_SkBlurStyle:
            skia_rs_blur_mask_clamp_outer(&dst->image()[border.x() + border.y() * dst->fRowBytes],
                                          dst->fRowBytes, src.fImage, src.fRowBytes, srcFmt, sw, sh, SK_A32_SHIFT);
            break;
        case kInner_SkBlurStyle: {
            SkMaskBuilder blur = std::move(*dst);
            SkAutoMaskFreeImage autoFree(blur.image());
            *dst = SkMaskBuilder(nullptr, src.fBounds, src.fBounds.width(), blur.format());
            size_t dstSize = dst->computeImageSize();
            if (0 == dstSize) return false;
            dst->image() = SkMaskBuilder::AllocImage(dstSize);
            skia_rs_blur_mask_merge_src_with_blur(
                    dst->image(), dst->fRowBytes, src.fImage, src.fRowBytes, srcFmt,
                    &blur.image()[border.x() + border.y() * blur.fRowBytes], blur.fRowBytes,
                    sw, sh, SK_A32_SHIFT);
        } break;
    }
    return true;
}

void SkBlurMask::ComputeBlurProfile(uint8_t* profile, int size, SkScalar sigma) {
    SkASSERT(SkScalarCeilToInt(6 * sigma) == size);
    skia_rs_blur_mask_compute_blur_profile(profile, static_cast<size_t>(size), sigma);
}
uint8_t SkBlurMask::ProfileLookup(const uint8_t* profile, int loc, int blurredWidth, int sharpWidth) {
    return skia_rs_blur_mask_profile_lookup(profile, loc, blurredWidth, sharpWidth);
}
void SkBlurMask::ComputeBlurredScanline(uint8_t* pixels, const uint8_t* profile,
                                        unsigned int width, SkScalar sigma) {
    skia_rs_blur_mask_compute_blurred_scanline(pixels, profile, static_cast<size_t>(width), sigma);
}

bool SkBlurMask::BlurRect(SkScalar sigma, SkMaskBuilder* dst, const SkRect& src,
                          SkBlurStyle style, SkIVector* margin, SkMaskBuilder::CreateMode createMode) {
    int profileSize = SkScalarCeilToInt(6 * sigma);
    if (profileSize <= 0) return false;
    int pad = profileSize / 2;
    if (margin) margin->set(pad, pad);
    dst->bounds().setLTRB(SkScalarRoundToInt(src.fLeft - pad), SkScalarRoundToInt(src.fTop - pad),
                          SkScalarRoundToInt(src.fRight + pad), SkScalarRoundToInt(src.fBottom + pad));
    dst->rowBytes() = dst->fBounds.width();
    dst->format() = SkMask::kA8_Format;
    dst->image() = nullptr;
    int sw = SkScalarFloorToInt(src.width()), sh = SkScalarFloorToInt(src.height());
    if (createMode == SkMaskBuilder::kJustComputeBounds_CreateMode) {
        if (style == kInner_SkBlurStyle) { dst->bounds() = src.round(); dst->rowBytes() = sw; }
        return true;
    }
    size_t dstSize = dst->computeImageSize();
    if (0 == dstSize) return false;
    uint8_t* dp = SkMaskBuilder::AllocImage(dstSize);
    dst->image() = dp;
    int dstW = dst->fBounds.width(), dstH = dst->fBounds.height();
    skia_rs_blur_mask_blur_rect_render_full(dp, static_cast<size_t>(dstW), static_cast<size_t>(dstH),
                                            sigma, static_cast<int32_t>(style),
                                            static_cast<size_t>(pad), sw > 0 ? static_cast<size_t>(sw) : 0);
    if (style == kInner_SkBlurStyle) {
        size_t srcSize = (size_t)(src.width() * src.height());
        if (0 == srcSize) { SkMaskBuilder::FreeImage(dp); dst->image() = nullptr; return false; }
        dst->image() = SkMaskBuilder::AllocImage(srcSize);
        if (sw > 0 && sh > 0) {
            skia_rs_blur_mask_crop_inner_blur_rect(dp, static_cast<size_t>(dstW), static_cast<size_t>(dstH),
                                                   static_cast<size_t>(pad), dst->image(),
                                                   static_cast<size_t>(sw), static_cast<size_t>(sh));
        }
        SkMaskBuilder::FreeImage(dp);
        dst->bounds() = src.round();
        dst->rowBytes() = sw;
    }
    return true;
}

bool SkBlurMask::BlurGroundTruth(SkScalar sigma, SkMaskBuilder* dst, const SkMask& src,
                                 SkBlurStyle style, SkIVector* margin) {
    if (src.fFormat != SkMask::kA8_Format) return false;
    int pad = skia_rs_blur_mask_ground_truth_pad(sigma);
    if (margin) margin->set(pad, pad);
    dst->bounds() = src.fBounds;
    dst->bounds().outset(pad, pad);
    dst->rowBytes() = dst->fBounds.width();
    dst->format() = SkMask::kA8_Format;
    dst->image() = nullptr;
    if (src.fImage) {
        size_t dstSize = dst->computeImageSize();
        if (0 == dstSize) return false;
        int srcW = src.fBounds.width(), srcH = src.fBounds.height();
        int dstW = dst->fBounds.width(), dstH = dst->fBounds.height();
        uint8_t* dstPixels = SkMaskBuilder::AllocImage(dstSize);
        SkAutoMaskFreeImage autoFree(dstPixels);
        skia_rs_blur_mask_ground_truth_convolve(
                sigma, src.fImage, static_cast<size_t>(srcW), static_cast<size_t>(srcH), src.fRowBytes,
                dstPixels, static_cast<size_t>(dstW), static_cast<size_t>(dstH), static_cast<int32_t>(style));
        dst->image() = dstPixels;
        if (style == kInner_SkBlurStyle) {
            size_t srcSize = src.computeImageSize();
            if (0 == srcSize) { dst->image() = nullptr; return false; }
            dst->image() = SkMaskBuilder::AllocImage(srcSize);
            skia_rs_blur_mask_merge_src_with_blur(
                    dst->image(), src.fRowBytes, src.fImage, src.fRowBytes,
                    static_cast<uint8_t>(SkMask::kA8_Format),
                    dstPixels + pad * dst->fRowBytes + pad, dst->fRowBytes,
                    static_cast<size_t>(srcW), static_cast<size_t>(srcH), SK_A32_SHIFT);
            SkMaskBuilder::FreeImage(dstPixels);
        }
        autoFree.release();
    }
    if (style == kInner_SkBlurStyle) {
        dst->bounds() = src.fBounds;
        dst->rowBytes() = src.fRowBytes;
    }
    return true;
}

// ============================================================================
// SkGaussFilter & SkMaskGamma
// ============================================================================

SkGaussFilter::SkGaussFilter(double sigma) {
    SkASSERT(0 <= sigma && sigma < 2);
    fN = skia_rs_gauss_filter_calculate_bessel_factors(sigma, fBasis.data());
}

namespace {
constexpr uint8_t kLuminanceMode_SRgb = 0, kLuminanceMode_Linear = 1, kLuminanceMode_Gamma = 2;

template <uint8_t Mode>
class RsColorSpaceLuminance : public SkColorSpaceLuminance {
    SkScalar toLuma(SkScalar gamma, SkScalar luminance) const override {
        float g = (Mode == kLuminanceMode_Linear) ? 1.0f : (Mode == kLuminanceMode_SRgb ? 0.0f : gamma);
        SkASSERT(Mode == kLuminanceMode_Gamma || gamma == g);
        return skia_rs_mask_gamma_to_luma(Mode, g, luminance);
    }
    SkScalar fromLuma(SkScalar gamma, SkScalar luma) const override {
        float g = (Mode == kLuminanceMode_Linear) ? 1.0f : (Mode == kLuminanceMode_SRgb ? 0.0f : gamma);
        SkASSERT(Mode == kLuminanceMode_Gamma || gamma == g);
        return skia_rs_mask_gamma_from_luma(Mode, g, luma);
    }
};

static RsColorSpaceLuminance<kLuminanceMode_Linear> gLinearLuma;
static RsColorSpaceLuminance<kLuminanceMode_Gamma>  gGammaLuma;
static RsColorSpaceLuminance<kLuminanceMode_SRgb>   gSRGBLuma;
}  // namespace

const SkColorSpaceLuminance& SkColorSpaceLuminance::Fetch(SkScalar gamma) {
    uint8_t mode = skia_rs_mask_gamma_mode_from_gamma(gamma);
    if (mode == kLuminanceMode_SRgb) return gSRGBLuma;
    return (mode == kLuminanceMode_Linear) ? static_cast<const SkColorSpaceLuminance&>(gLinearLuma)
                                           : static_cast<const SkColorSpaceLuminance&>(gGammaLuma);
}

void SkTMaskGamma_build_correcting_lut(uint8_t* table, U8CPU srcI, SkScalar contrast,
                                       const SkColorSpaceLuminance& dstConvert, SkScalar dstGamma) {
    if (&dstConvert == &gSRGBLuma)   { skia_rs_mask_gamma_build_correcting_lut(table, SkToU8(srcI), contrast, kLuminanceMode_SRgb, dstGamma); return; }
    if (&dstConvert == &gLinearLuma) { skia_rs_mask_gamma_build_correcting_lut(table, SkToU8(srcI), contrast, kLuminanceMode_Linear, dstGamma); return; }
    if (&dstConvert == &gGammaLuma)  { skia_rs_mask_gamma_build_correcting_lut(table, SkToU8(srcI), contrast, kLuminanceMode_Gamma, dstGamma); return; }

    const float src = (float)srcI / 255.0f, dst = 1.0f - src;
    const float linSrc = dstConvert.toLuma(dstGamma, src), linDst = dstConvert.toLuma(dstGamma, dst);
    const float adjContrast = contrast * linDst;
    const bool nearHalf = fabs(src - dst) < (1.0f / 256.0f);
    for (int i = 0; i < 256; ++i) {
        float srca = skia_rs_mask_gamma_apply_contrast(i / 255.0f, adjContrast);
        float res = nearHalf ? srca
                             : (dstConvert.fromLuma(dstGamma, linSrc * srca + (1.0f - srca) * linDst) - dst) / (src - dst);
        table[i] = SkToU8(sk_float_round2int(255.0f * res));
    }
}

// ============================================================================
// SkMaskCache
// ============================================================================

#define CHECK_LOCAL(localCache, localName, globalName, ...) \
    ((localCache) ? localCache->localName(__VA_ARGS__) : SkResourceCache::globalName(__VA_ARGS__))

namespace {
struct MaskValue {
    SkMask fMask;
    raw_ptr<SkCachedData, DanglingUntriaged> fData;
};

static unsigned gRRectBlurKeyNamespaceLabel, gRectsBlurKeyNamespaceLabel;

struct RRectBlurKey : public SkResourceCache::Key {
    RRectBlurKey(SkScalar sigma, const SkRRect& rrect, SkBlurStyle style)
        : fSigma(sigma), fStyle(style), fRRect(rrect) {
        this->init(&gRRectBlurKeyNamespaceLabel, 0, sizeof(fSigma) + sizeof(fStyle) + sizeof(fRRect));
    }
    SkScalar fSigma;
    int32_t fStyle;
    SkRRect fRRect;
};

struct RectsBlurKey : public SkResourceCache::Key {
    RectsBlurKey(SkScalar sigma, SkBlurStyle style, SkSpan<const SkRect> rects)
        : fSigma(sigma), fStyle(style) {
        SkASSERT(rects.size() == 1 || rects.size() == 2);
        skia_rs_mask_rects_blur_key_sizes(as_rect(rects.data()), rects.size(), as_size(fSizes));
        this->init(&gRectsBlurKeyNamespaceLabel, 0, sizeof(fSigma) + sizeof(fStyle) + sizeof(fSizes));
    }
    SkScalar fSigma;
    int32_t fStyle;
    SkSize fSizes[4];
};

template <typename KeyT>
struct MaskBlurRec : public SkResourceCache::Rec {
    MaskBlurRec(KeyT key, const SkMask& mask, SkCachedData* data, const char* cat)
        : fKey(key), fValue({{nullptr, mask.fBounds, mask.fRowBytes, mask.fFormat}, data}), fCategory(cat) {
        fValue.fData->attachToCacheAndRef();
    }
    ~MaskBlurRec() override { fValue.fData->detachFromCacheAndUnref(); }
    KeyT fKey;
    MaskValue fValue;
    const char* fCategory;
    const Key& getKey() const override { return fKey; }
    size_t bytesUsed() const override { return sizeof(*this) + fValue.fData->size(); }
    const char* getCategory() const override { return fCategory; }
    SkDiscardableMemory* diagnostic_only_getDiscardable() const override {
        return fValue.fData->diagnostic_only_getDiscardable();
    }
    static bool Visitor(const SkResourceCache::Rec& baseRec, void* ctx) {
        const auto& rec = static_cast<const MaskBlurRec&>(baseRec);
        SkCachedData* tmpData = rec.fValue.fData;
        tmpData->ref();
        if (!tmpData->data()) { tmpData->unref(); return false; }
        static_cast<SkTLazy<MaskValue>*>(ctx)->init(rec.fValue);
        return true;
    }
};

template <typename KeyT>
sk_sp<SkCachedData> find_mask_cache(const KeyT& key, SkTLazy<SkMask>* mask, SkResourceCache* localCache) {
    SkTLazy<MaskValue> result;
    if (!CHECK_LOCAL(localCache, find, Find, key, MaskBlurRec<KeyT>::Visitor, &result)) return nullptr;
    mask->init(static_cast<const uint8_t*>(result->fData->data()),
               result->fMask.fBounds, result->fMask.fRowBytes, result->fMask.fFormat);
    return sk_sp<SkCachedData>(result->fData);
}
}  // namespace

sk_sp<SkCachedData> SkMaskCache::Find(SkScalar sigma, SkBlurStyle style, const SkRRect& rrect,
                                      SkTLazy<SkMask>* mask, SkResourceCache* localCache) {
    return find_mask_cache(RRectBlurKey(sigma, rrect, style), mask, localCache);
}
void SkMaskCache::Add(SkScalar sigma, SkBlurStyle style, const SkRRect& rrect, const SkMask& mask,
                      sk_sp<SkCachedData> data, SkResourceCache* localCache) {
    CHECK_LOCAL(localCache, add, Add, new MaskBlurRec<RRectBlurKey>(RRectBlurKey(sigma, rrect, style), mask, data.get(), "rrect-blur"));
}
sk_sp<SkCachedData> SkMaskCache::Find(SkScalar sigma, SkBlurStyle style, SkSpan<const SkRect> rects,
                                      SkTLazy<SkMask>* mask, SkResourceCache* localCache) {
    return find_mask_cache(RectsBlurKey(sigma, style, rects), mask, localCache);
}
void SkMaskCache::Add(SkScalar sigma, SkBlurStyle style, SkSpan<const SkRect> rects, const SkMask& mask,
                      sk_sp<SkCachedData> data, SkResourceCache* localCache) {
    CHECK_LOCAL(localCache, add, Add, new MaskBlurRec<RectsBlurKey>(RectsBlurKey(sigma, style, rects), mask, data.get(), "rects-blur"));
}
