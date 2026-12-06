/*
 * Safe Rust bridge for src/core/SkPixmap.cpp, SkPixmapDraw.cpp (Layer 3.4a skia-rs-bitmap).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkShader.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "src/core/SkConvertPixels.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkMask.h"
#include "src/core/SkReadPixelsRec.h"
#include "src/rust_bridge/gen/skia_rs_bitmap.h"
#include "src/shaders/SkImageShader.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <utility>

struct SkSamplingOptions;

struct PixmapSubsetResult { SkIRect clipped; size_t byte_offset; };
struct ScalePixelsPlan {
    int32_t action, src_alpha_type, dst_alpha_type;
    bool clamp_as_if_unpremul;
    SkMatrix scale_matrix;
};

static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkColor4f) == sizeof(Color4f));
static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(ScalePixelsPlan) == 56);

namespace {
static constexpr bool kPMColorIsBGRA = (SK_R32_SHIFT == 16);
#ifndef SKIA_RS_U_const_IRect_anonymous_as_irect_const_SkIRect_bb8efa
#define SKIA_RS_U_const_IRect_anonymous_as_irect_const_SkIRect_bb8efa
inline const IRect* as_irect(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif
inline IRect* as_irect(SkIRect* r) { return reinterpret_cast<IRect*>(r); }
inline SkColor4f from_c4f(Color4f c) { return std::bit_cast<SkColor4f>(c); }
inline const uint8_t* fast_getaddr(const SkPixmap& pm, int x, int y) {
    return static_cast<const uint8_t*>(pm.addr()) + static_cast<size_t>(y) * pm.rowBytes()
           + (x << SkColorTypeShiftPerPixel(pm.colorType()));
}
}  // namespace

void SkPixmap::reset() { fPixels = nullptr; fRowBytes = 0; fInfo = SkImageInfo::MakeUnknown(); }

void SkPixmap::reset(const SkImageInfo& info, const void* addr, size_t rowBytes) {
    if (addr) { SkDEBUGCODE(info.validate()); SkASSERT(info.validRowBytes(rowBytes)); }
    fPixels = addr;
    fRowBytes = rowBytes;
    fInfo = info;
}

bool SkPixmap::reset(const SkMask& src) {
    if (SkMask::kA8_Format == src.fFormat) {
        this->reset(SkImageInfo::MakeA8(src.fBounds.width(), src.fBounds.height()), src.fImage, src.fRowBytes);
        return true;
    }
    this->reset();
    return false;
}

void SkPixmap::setColorSpace(sk_sp<SkColorSpace> cs) { fInfo = fInfo.makeColorSpace(std::move(cs)); }
SkColorSpace* SkPixmap::colorSpace() const { return fInfo.colorSpace(); }
sk_sp<SkColorSpace> SkPixmap::refColorSpace() const { return fInfo.refColorSpace(); }

bool SkPixmap::extractSubset(SkPixmap* result, const SkIRect& subset) const {
    PixmapSubsetResult res{};
    if (!skia_rs_pixmap_extract_subset(this->width(), this->height(),
                                       static_cast<int32_t>(fInfo.colorType()), fRowBytes,
                                       as_irect(&subset), &res)) {
        return false;
    }
    SkASSERT(static_cast<unsigned>(res.clipped.fLeft) < static_cast<unsigned>(this->width()));
    SkASSERT(static_cast<unsigned>(res.clipped.fTop) < static_cast<unsigned>(this->height()));
    const void* pixels = fPixels ? static_cast<const uint8_t*>(fPixels) + res.byte_offset : nullptr;
    result->reset(fInfo.makeDimensions(res.clipped.size()), pixels, fRowBytes);
    return true;
}

float SkPixmap::getAlphaf(int x, int y) const {
    SkASSERT(this->addr() && (unsigned)x < (unsigned)this->width() && (unsigned)y < (unsigned)this->height());
    return skia_rs_pixmap_get_alphaf(static_cast<int32_t>(this->colorType()), fast_getaddr(*this, x, y));
}

bool SkPixmap::readPixels(const SkImageInfo& dstInfo, void* dstPixels, size_t dstRB, int x, int y) const {
    if (!SkImageInfoValidConversion(dstInfo, fInfo)) return false;
    SkReadPixelsRec rec(dstInfo, dstPixels, dstRB, x, y);
    if (!rec.trim(fInfo.width(), fInfo.height())) return false;
    return SkConvertPixels(rec.fInfo, rec.fPixels, rec.fRowBytes,
                           fInfo.makeDimensions(rec.fInfo.dimensions()),
                           this->addr(rec.fX, rec.fY), this->rowBytes());
}

SkColor SkPixmap::getColor(int x, int y) const {
    SkASSERT(this->addr() && (unsigned)x < (unsigned)this->width() && (unsigned)y < (unsigned)this->height());
    SkASSERT(this->colorType() != kUnknown_SkColorType &&
             this->colorType() != kBGR_101010x_XR_SkColorType &&
             this->colorType() != kBGRA_10101010_XR_SkColorType);
    return skia_rs_pixmap_get_color(static_cast<int32_t>(this->colorType()),
                                    static_cast<int32_t>(fInfo.alphaType()),
                                    fast_getaddr(*this, x, y), kPMColorIsBGRA);
}

SkColor4f SkPixmap::getColor4f(int x, int y) const {
    SkASSERT(this->addr() && (unsigned)x < (unsigned)this->width() && (unsigned)y < (unsigned)this->height());
    SkASSERT(this->colorType() != kUnknown_SkColorType &&
             this->colorType() != kBGR_101010x_XR_SkColorType &&
             this->colorType() != kBGRA_10101010_XR_SkColorType);
    return from_c4f(skia_rs_pixmap_get_color4f(static_cast<int32_t>(this->colorType()),
                                               static_cast<int32_t>(fInfo.alphaType()),
                                               fast_getaddr(*this, x, y), kPMColorIsBGRA));
}

bool SkPixmap::computeIsOpaque() const {
    SkASSERT(this->colorType() != kUnknown_SkColorType);
    return skia_rs_pixmap_compute_is_opaque(static_cast<int32_t>(this->colorType()),
                                            this->width(), this->height(), this->rowBytes(),
                                            static_cast<const uint8_t*>(this->addr()));
}

bool SkPixmap::erase(SkColor color, const SkIRect& subset) const {
    return this->erase(SkColor4f::FromColor(color), &subset);
}

bool SkPixmap::erase(const SkColor4f& color, const SkIRect* subset) const {
    SkIRect clip;
    if (!skia_rs_pixmap_erase_clip(static_cast<int32_t>(this->colorType()),
                                   this->width(), this->height(), as_irect(subset), as_irect(&clip))) {
        return false;
    }
    SkASSERT_RELEASE(!clip.isEmpty() && this->bounds().contains(clip));
    const auto c = color.premul();
    const auto dst = SkImageInfo::Make(1, 1, this->colorType(), this->alphaType(), sk_ref_sp(this->colorSpace()));
    const auto src = SkImageInfo::Make(1, 1, kRGBA_F32_SkColorType, kPremul_SkAlphaType, nullptr);
    uint64_t dstPixel[2] = {};
    SkASSERT((size_t)dst.bytesPerPixel() <= sizeof(dstPixel));
    if (!SkConvertPixels(dst, dstPixel, sizeof(dstPixel), src, &c, sizeof(c))) return false;
    skia_rs_pixmap_fill_rect(static_cast<int32_t>(this->colorType()), this->width(), this->height(),
                             static_cast<uint8_t*>(this->writable_addr()), this->rowBytes(),
                             as_irect(&clip), reinterpret_cast<const uint8_t*>(dstPixel));
    return true;
}

bool SkPixmap::scalePixels(const SkPixmap& actualDst, const SkSamplingOptions& sampling) const {
    SkPixmap src = *this, dst = actualDst;
    ScalePixelsPlan plan{};
    skia_rs_pixmap_plan_scale(src.width(), src.height(), static_cast<int32_t>(src.alphaType()),
                              dst.width(), dst.height(), static_cast<int32_t>(dst.alphaType()), &plan);
    if (plan.action == 0) return false;
    if (plan.action == 1) return src.readPixels(dst);
    if (plan.clamp_as_if_unpremul) {
        src.reset(src.info().makeAlphaType(static_cast<SkAlphaType>(plan.src_alpha_type)), src.addr(), src.rowBytes());
        dst.reset(dst.info().makeAlphaType(static_cast<SkAlphaType>(plan.dst_alpha_type)), dst.addr(), dst.rowBytes());
    }
    SkBitmap bitmap;
    if (!bitmap.installPixels(src)) return false;
    bitmap.setImmutable();
    auto shader = SkImageShader::Make(bitmap.asImage(), SkTileMode::kClamp, SkTileMode::kClamp,
                                      sampling, &plan.scale_matrix, plan.clamp_as_if_unpremul);
    auto surface = SkSurfaces::WrapPixels(dst.info(), dst.writable_addr(), dst.rowBytes());
    if (!shader || !surface) return false;
    SkPaint paint;
    paint.setBlendMode(SkBlendMode::kSrc);
    paint.setShader(std::move(shader));
    surface->getCanvas()->drawPaint(paint);
    return true;
}
