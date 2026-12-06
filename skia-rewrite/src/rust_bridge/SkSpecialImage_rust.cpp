/*
 * Safe Rust bridge for src/core/SkSpecialImage.cpp (Layer 3.4a skia-rs-bitmap).
 */

#include "include/core/SkBitmap.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkImage.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkShader.h"
#include "include/private/SkAssert.h"
#include "src/core/SkNextID.h"
#include "src/core/SkSpecialImage.h"
#include "src/image/SkImage_Base.h"
#include "src/rust_bridge/gen/skia_rs_bitmap.h"
#include "src/shaders/SkImageShader.h"

#include <bit>
#include <cstddef>
#include <cstdint>

static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkMatrix) == 40);

namespace {
#ifndef SKIA_RS_U_const_IRect_anonymous_as_irect_const_SkIRect_bb8efa
#define SKIA_RS_U_const_IRect_anonymous_as_irect_const_SkIRect_bb8efa
inline const IRect* as_irect(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
#endif
inline SkIRect from_irect(IRect r) { return std::bit_cast<SkIRect>(r); }
inline SkRect from_rect(Rect r) { return std::bit_cast<SkRect>(r); }
#ifndef SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
#define SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
inline const Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
#ifndef SKIA_RS_U_Matrix_anonymous_as_mat_SkMatrix_93f1d2
#define SKIA_RS_U_Matrix_anonymous_as_mat_SkMatrix_93f1d2
inline Matrix* as_mat(SkMatrix* m) { return reinterpret_cast<Matrix*>(m); }
#endif
}  // namespace

SkSpecialImage::SkSpecialImage(const SkIRect& subset, uint32_t uniqueID,
                               const SkColorInfo& colorInfo, const SkSurfaceProps& props)
    : fSubset(subset)
    , fUniqueID(kNeedNewImageUniqueID_SpecialImage == uniqueID ? SkNextID::ImageID() : uniqueID)
    , fColorInfo(colorInfo), fProps(props) {}

void SkSpecialImage::draw(SkCanvas* canvas, SkScalar x, SkScalar y,
                          const SkSamplingOptions& sampling, const SkPaint* paint, bool strict) const {
    const SkIRect& sub = this->subset();
    SkRect dst = from_rect(skia_rs_special_image_draw_dst_rect(x, y, as_irect(&sub)));
    canvas->drawImageRect(this->asImage(), SkRect::Make(sub), dst, sampling, paint,
                          strict ? SkCanvas::kStrict_SrcRectConstraint : SkCanvas::kFast_SrcRectConstraint);
}

SkSamplingOptions SkSpecialImage::ganeshSafeSampling(const SkSamplingOptions& sampling) const {
    return skia_rs_special_image_ganesh_should_downgrade_sampling(
                   this->isExactFit(), sampling.maxAniso, sampling.useCubic,
                   static_cast<int32_t>(sampling.mipmap))
                   ? SkSamplingOptions(SkFilterMode::kLinear)
                   : sampling;
}

sk_sp<SkShader> SkSpecialImage::asShader(SkTileMode tileMode, const SkSamplingOptions& sampling,
                                         const SkMatrix& lm, bool strict) const {
    const SkSamplingOptions safe = this->isGaneshBacked() ? this->ganeshSafeSampling(sampling) : sampling;
    SkMatrix subsetOrigin;
    skia_rs_special_image_shader_subset_matrix(as_irect(&this->subset()), as_mat(&lm), as_mat(&subsetOrigin));
    return strict ? SkImageShader::MakeSubset(this->asImage(), SkRect::Make(this->subset()),
                                              tileMode, tileMode, safe, &subsetOrigin)
                  : this->asImage()->makeShader(tileMode, tileMode, safe, subsetOrigin);
}

class SkSpecialImage_Raster final : public SkSpecialImage {
public:
    SkSpecialImage_Raster(const SkIRect& subset, const SkBitmap& bm, const SkSurfaceProps& props)
            : SkSpecialImage(subset, bm.getGenerationID(), bm.info().colorInfo(), props), fBitmap(bm) {
        SkASSERT(bm.pixelRef() && fBitmap.getPixels());
    }
    bool getROPixels(SkBitmap* bm) const { return fBitmap.extractSubset(bm, this->subset()); }
    SkISize backingStoreDimensions() const override { return fBitmap.dimensions(); }
    size_t getSize() const override { return fBitmap.computeByteSize(); }
    sk_sp<SkImage> asImage() const override { return fBitmap.asImage(); }
    sk_sp<SkSpecialImage> onMakeBackingStoreSubset(const SkIRect& subset) const override {
        return SkSpecialImages::MakeFromRaster(subset, fBitmap, this->props());
    }
    sk_sp<SkShader> asShader(SkTileMode tileMode, const SkSamplingOptions& sampling,
                             const SkMatrix& lm, bool strict) const override {
        if (strict) {
            SkBitmap subsetBM;
            return this->getROPixels(&subsetBM) ? subsetBM.makeShader(tileMode, tileMode, sampling, lm) : nullptr;
        }
        SkMatrix subsetOrigin;
        skia_rs_special_image_shader_subset_matrix(as_irect(&this->subset()), as_mat(&lm), as_mat(&subsetOrigin));
        return fBitmap.makeShader(tileMode, tileMode, sampling, subsetOrigin);
    }
private:
    SkBitmap fBitmap;
};

namespace SkSpecialImages {

sk_sp<SkSpecialImage> MakeFromRaster(const SkIRect& subset, const SkBitmap& bm,
                                     const SkSurfaceProps& props) {
    SkASSERT(bm.bounds().contains(subset));
    return bm.pixelRef() ? sk_make_sp<SkSpecialImage_Raster>(subset, bm, props) : nullptr;
}

sk_sp<SkSpecialImage> CopyFromRaster(const SkIRect& subset, const SkBitmap& bm,
                                     const SkSurfaceProps& props) {
    SkASSERT(bm.bounds().contains(subset));
    if (!bm.pixelRef()) return nullptr;
    SkBitmap tmp;
    if (!tmp.tryAllocPixels(bm.info().makeDimensions(subset.size())) ||
        !bm.readPixels(tmp.info(), tmp.getPixels(), tmp.rowBytes(), subset.x(), subset.y())) {
        return nullptr;
    }
    return sk_make_sp<SkSpecialImage_Raster>(
            from_irect(skia_rs_special_image_copy_from_raster_subset(as_irect(&subset))), tmp, props);
}

sk_sp<SkSpecialImage> MakeFromRaster(const SkIRect& subset, sk_sp<SkImage> image,
                                     const SkSurfaceProps& props) {
    if (!image || subset.isEmpty()) return nullptr;
    SkASSERT(image->bounds().contains(subset) && !image->isTextureBacked());
    SkBitmap bm;
    return as_IB(image)->getROPixels(nullptr, &bm) ? MakeFromRaster(subset, bm, props) : nullptr;
}

bool AsBitmap(const SkSpecialImage* img, SkBitmap* result) {
    if (!img || img->isGaneshBacked() || img->isGraphiteBacked()) return false;
    return static_cast<const SkSpecialImage_Raster*>(img)->getROPixels(result);
}

}  // namespace SkSpecialImages
