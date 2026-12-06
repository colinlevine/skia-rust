/*
 * Safe Rust bridge for:
 *   src/core/SkDrawable.cpp
 *   src/core/SkRecordedDrawable.cpp
 *   src/core/SkAnnotation.cpp
 *   src/core/SkLatticeIter.cpp
 *   src/image/SkPictureImageGenerator.cpp
 * (Phase 1 Layer 5.2 skia-rs-picture, GN target :core).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkAnnotation.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageGenerator.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTo.h"
#include "src/core/SkAnnotationKeys.h"
#include "src/core/SkLatticeIter.h"
#include "src/core/SkPictureData.h"
#include "src/core/SkPicturePlayback.h"
#include "src/core/SkPicturePriv.h"
#include "src/core/SkPictureRecord.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkRecordDraw.h"
#include "src/core/SkRecordedDrawable.h"
#include "src/core/SkTLazy.h"
#include "src/core/SkWriteBuffer.h"
#include "src/image/SkImageGeneratorPriv.h"
#include "src/image/SkPictureImageGenerator.h"
#include "src/rust_bridge/gen/skia_rs_picture.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>

static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint));
static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkColor) == 4);
static_assert(sizeof(SkCanvas::Lattice::RectType) == 1);

struct LatticeNextOut {
    SkIRect src;
    SkRect dst;
    bool is_fixed_color;
    uint32_t fixed_color;
};

namespace {
inline const IRect* rs(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
inline const Rect* rs(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
#define SKIA_RS_U_const_Matrix_anonymous_rs_const_SkMatrix_154b55
inline const Matrix* rs(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
}  // namespace

///////////////////////////////////////////////////////////////////////////////////////////////////
// SkAnnotation
///////////////////////////////////////////////////////////////////////////////////////////////////

const char* SkAnnotationKeys::URL_Key() { return skia_rs_annotation_key_url(); }

const char* SkAnnotationKeys::Define_Named_Dest_Key() {
    return skia_rs_annotation_key_define_named_dest();
}

const char* SkAnnotationKeys::Link_Named_Dest_Key() {
    return skia_rs_annotation_key_link_named_dest();
}

void SkAnnotateRectWithURL(SkCanvas* canvas, const SkRect& rect, SkData* value) {
    if (nullptr == value) {
        return;
    }
    canvas->drawAnnotation(rect, SkAnnotationKeys::URL_Key(), value);
}

void SkAnnotateNamedDestination(SkCanvas* canvas, const SkPoint& point, SkData* name) {
    if (nullptr == name) {
        return;
    }
    const SkRect rect = std::bit_cast<SkRect>(
            skia_rs_annotate_named_dest_rect(std::bit_cast<SkiaRsPoint>(point)));
    canvas->drawAnnotation(rect, SkAnnotationKeys::Define_Named_Dest_Key(), name);
}

void SkAnnotateLinkToDestination(SkCanvas* canvas, const SkRect& rect, SkData* name) {
    if (nullptr == name) {
        return;
    }
    canvas->drawAnnotation(rect, SkAnnotationKeys::Link_Named_Dest_Key(), name);
}

///////////////////////////////////////////////////////////////////////////////////////////////////
// SkDrawable
///////////////////////////////////////////////////////////////////////////////////////////////////

SkDrawable::SkDrawable() : fGenerationID(0) {}

void SkDrawable::draw(SkCanvas* canvas, const SkMatrix* matrix) {
    SkAutoCanvasRestore acr(canvas, true);
    if (matrix) {
        canvas->concat(*matrix);
    }
    this->onDraw(canvas);
}

void SkDrawable::draw(SkCanvas* canvas, SkScalar x, SkScalar y) {
    SkMatrix matrix = SkMatrix::Translate(x, y);
    this->draw(canvas, &matrix);
}

sk_sp<SkPicture> SkDrawable::makePictureSnapshot() { return this->onMakePictureSnapshot(); }

uint32_t SkDrawable::getGenerationID() {
    if (0 == fGenerationID) {
        fGenerationID = skia_rs_drawable_next_generation_id();
    }
    return fGenerationID;
}

SkRect SkDrawable::getBounds() { return this->onGetBounds(); }

size_t SkDrawable::approximateBytesUsed() { return this->onApproximateBytesUsed(); }

size_t SkDrawable::onApproximateBytesUsed() { return 0; }

void SkDrawable::notifyDrawingChanged() { fGenerationID = 0; }

sk_sp<SkPicture> SkDrawable::onMakePictureSnapshot() {
    SkPictureRecorder recorder;
    const SkRect bounds = this->getBounds();
    SkCanvas* canvas = recorder.beginRecording(bounds);
    this->draw(canvas);
    return recorder.finishRecordingAsPicture();
}

///////////////////////////////////////////////////////////////////////////////////////////////////
// SkRecordedDrawable
///////////////////////////////////////////////////////////////////////////////////////////////////

size_t SkRecordedDrawable::onApproximateBytesUsed() {
    size_t drawablesSize = 0;
    if (fDrawableList) {
        for (auto&& drawable : *fDrawableList) {
            drawablesSize += drawable->approximateBytesUsed();
        }
    }
    return skia_rs_recorded_drawable_approx_bytes(sizeof(*this),
                                                  fRecord ? fRecord->bytesUsed() : 0,
                                                  fBBH ? fBBH->bytesUsed() : 0,
                                                  drawablesSize);
}

void SkRecordedDrawable::onDraw(SkCanvas* canvas) {
    SkDrawable* const* drawables = nullptr;
    int drawableCount = 0;
    if (fDrawableList) {
        drawables = fDrawableList->begin();
        drawableCount = fDrawableList->count();
    }
    SkRecordDraw(*fRecord, canvas, nullptr, drawables, drawableCount, fBBH.get(), nullptr);
}

sk_sp<SkPicture> SkRecordedDrawable::onMakePictureSnapshot() {
    std::unique_ptr<SkSnapshotArray> pictList{
            fDrawableList ? fDrawableList->newDrawableSnapshot() : nullptr};

    size_t subPictureBytes = 0;
    for (int i = 0; pictList && i < pictList->count(); i++) {
        subPictureBytes += pictList->begin()[i]->approximateBytesUsed();
    }

    return SkPicturePriv::MakePicture(
            fBounds, fRecord, std::move(pictList), fBBH, subPictureBytes);
}

void SkRecordedDrawable::flatten(SkWriteBuffer& buffer) const {
    buffer.writeRect(fBounds);

    SkPictInfo info;
    SkPictureRecord pictureRecord(SkISize::Make(fBounds.width(), fBounds.height()), 0);

    SkBBoxHierarchy* bbh;
    if (pictureRecord.getLocalClipBounds().contains(fBounds)) {
        bbh = nullptr;
    } else {
        bbh = fBBH.get();
    }

    SkDrawable* const* drawables = fDrawableList ? fDrawableList->begin() : nullptr;
    int drawableCount = fDrawableList ? fDrawableList->count() : 0;
    pictureRecord.beginRecording();
    SkRecordDraw(*fRecord, &pictureRecord, nullptr, drawables, drawableCount, bbh, nullptr);
    pictureRecord.endRecording();

    SkPictureData pictureData(pictureRecord, info);
    pictureData.flatten(buffer);
}

sk_sp<SkFlattenable> SkRecordedDrawable::CreateProc(SkReadBuffer& buffer) {
    if (!buffer.isValid()) {
        return nullptr;
    }
    SkRect bounds;
    buffer.readRect(&bounds);

    SkPictInfo info;
    info.setVersion(buffer.getVersion());
    info.fCullRect = bounds;
    std::unique_ptr<SkPictureData> pictureData(SkPictureData::CreateFromBuffer(buffer, info));
    if (!pictureData) {
        return nullptr;
    }

    SkPicturePlayback playback(pictureData.get());
    SkPictureRecorder recorder;
    playback.draw(recorder.beginRecording(bounds), nullptr, &buffer);
    return recorder.finishRecordingAsDrawable();
}

///////////////////////////////////////////////////////////////////////////////////////////////////
// SkLatticeIter
///////////////////////////////////////////////////////////////////////////////////////////////////

bool SkLatticeIter::Valid(int width, int height, const SkCanvas::Lattice& lattice) {
    SkASSERT(lattice.fBounds);
    return skia_rs_lattice_valid(width, height, rs(lattice.fBounds),
                                 lattice.fXDivs, lattice.fXCount, lattice.fYDivs, lattice.fYCount);
}

bool SkLatticeIter::Valid(int width, int height, const SkIRect& center) {
    return skia_rs_lattice_valid_nine(width, height, rs(&center));
}

static void init_lattice_from_plan(LatticePlan* plan,
                                   skia_private::TArray<int>& srcX,
                                   skia_private::TArray<SkScalar>& dstX,
                                   skia_private::TArray<int>& srcY,
                                   skia_private::TArray<SkScalar>& dstY,
                                   skia_private::TArray<SkCanvas::Lattice::RectType>& rectTypes,
                                   skia_private::TArray<SkColor>& colors,
                                   int& numRectsInLattice,
                                   int& numRectsToDraw,
                                   int& currX,
                                   int& currY) {
    size_t xLen = 0, yLen = 0, rtLen = 0;
    skia_rs_lattice_plan_info(plan, &xLen, &yLen, &rtLen, &numRectsInLattice, &numRectsToDraw);
    srcX.reset(SkToInt(xLen));
    dstX.reset(SkToInt(xLen));
    srcY.reset(SkToInt(yLen));
    dstY.reset(SkToInt(yLen));
    if (rtLen > 0) {
        rectTypes.push_back_n(SkToInt(rtLen));
        colors.push_back_n(SkToInt(rtLen));
    }
    skia_rs_lattice_plan_copy(plan, srcX.begin(), dstX.begin(), srcY.begin(), dstY.begin(),
            rtLen > 0 ? reinterpret_cast<uint8_t*>(rectTypes.begin()) : nullptr,
            rtLen > 0 ? colors.begin() : nullptr);
    skia_rs_lattice_plan_destroy(plan);
    currX = 0;
    currY = 0;
}

SkLatticeIter::SkLatticeIter(const SkCanvas::Lattice& lattice, const SkRect& dst) {
    SkASSERT(lattice.fBounds);
    LatticePlan* plan = skia_rs_lattice_plan_create(
            rs(lattice.fBounds), lattice.fXDivs, lattice.fXCount, lattice.fYDivs, lattice.fYCount,
            reinterpret_cast<const uint8_t*>(lattice.fRectTypes), lattice.fColors, rs(&dst));
    init_lattice_from_plan(plan, fSrcX, fDstX, fSrcY, fDstY, fRectTypes, fColors,
                           fNumRectsInLattice, fNumRectsToDraw, fCurrX, fCurrY);
}

SkLatticeIter::SkLatticeIter(int w, int h, const SkIRect& c, const SkRect& dst) {
    SkASSERT(SkIRect::MakeWH(w, h).contains(c));
    LatticePlan* plan = skia_rs_lattice_plan_create_nine(w, h, rs(&c), rs(&dst));
    init_lattice_from_plan(plan, fSrcX, fDstX, fSrcY, fDstY, fRectTypes, fColors,
                           fNumRectsInLattice, fNumRectsToDraw, fCurrX, fCurrY);
}

bool SkLatticeIter::next(SkIRect* src, SkRect* dst, bool* isFixedColor, SkColor* fixedColor) {
    LatticeNextOut out{};
    if (!skia_rs_lattice_next(
                fSrcX.begin(), SkToSizeT(fSrcX.size()), fSrcY.begin(), SkToSizeT(fSrcY.size()),
                fDstX.begin(), fDstY.begin(),
                fRectTypes.empty() ? nullptr : reinterpret_cast<const uint8_t*>(fRectTypes.begin()),
                SkToSizeT(fRectTypes.size()), fColors.empty() ? nullptr : fColors.begin(),
                fNumRectsInLattice, &fCurrX, &fCurrY, &out)) {
        return false;
    }
    *src = out.src;
    *dst = out.dst;
    if (isFixedColor && fixedColor) {
        *isFixedColor = out.is_fixed_color;
        if (out.is_fixed_color) { *fixedColor = out.fixed_color; }
    }
    return true;
}

void SkLatticeIter::mapDstScaleTranslate(const SkMatrix& matrix) {
    SkASSERT(matrix.isScaleTranslate());
    skia_rs_lattice_map_dst_scale_translate(
            fDstX.begin(), SkToSizeT(fDstX.size()), fDstY.begin(), SkToSizeT(fDstY.size()), rs(&matrix));
}

///////////////////////////////////////////////////////////////////////////////////////////////////
// SkPictureImageGenerator
///////////////////////////////////////////////////////////////////////////////////////////////////

namespace SkImageGenerators {
std::unique_ptr<SkImageGenerator> MakeFromPicture(const SkISize& size,
                                                  sk_sp<SkPicture> picture,
                                                  const SkMatrix* matrix,
                                                  const SkPaint* paint,
                                                  SkImages::BitDepth bitDepth,
                                                  sk_sp<SkColorSpace> colorSpace) {
    return MakeFromPicture(size, std::move(picture), matrix, paint, bitDepth, std::move(colorSpace), {});
}

std::unique_ptr<SkImageGenerator> MakeFromPicture(const SkISize& size,
                                                  sk_sp<SkPicture> picture,
                                                  const SkMatrix* matrix,
                                                  const SkPaint* paint,
                                                  SkImages::BitDepth bitDepth,
                                                  sk_sp<SkColorSpace> colorSpace,
                                                  SkSurfaceProps props) {
    int32_t ct = skia_rs_picture_image_gen_validate(picture != nullptr,
                                                    colorSpace != nullptr,
                                                    size.width(),
                                                    size.height(),
                                                    SkImages::BitDepth::kF16 == bitDepth);
    if (ct < 0) {
        return nullptr;
    }

    SkColorType colorType = (ct == 1) ? kRGBA_F16_SkColorType : kN32_SkColorType;
    SkImageInfo info =
            SkImageInfo::Make(size, colorType, kPremul_SkAlphaType, std::move(colorSpace));
    return std::unique_ptr<SkImageGenerator>(
            new SkPictureImageGenerator(info, std::move(picture), matrix, paint, props));
}
}  // namespace SkImageGenerators

SkPictureImageGenerator::SkPictureImageGenerator(const SkImageInfo& info,
                                                 sk_sp<SkPicture> picture,
                                                 const SkMatrix* matrix,
                                                 const SkPaint* paint,
                                                 const SkSurfaceProps& props)
        : SkImageGenerator(info), fPicture(std::move(picture)), fProps(props) {
    if (matrix) {
        fMatrix = *matrix;
    } else {
        fMatrix.reset();
    }
    if (paint) {
        fPaint = *paint;
    }
}

bool SkPictureImageGenerator::onGetPixels(const SkImageInfo& info,
                                          void* pixels,
                                          size_t rowBytes,
                                          const Options& opts) {
    std::unique_ptr<SkCanvas> canvas = SkCanvas::MakeRasterDirect(info, pixels, rowBytes, &fProps);
    if (!canvas) {
        return false;
    }
    canvas->clear(0);
    canvas->drawPicture(fPicture, &fMatrix, SkOptAddressOrNull(fPaint));
    return true;
}
