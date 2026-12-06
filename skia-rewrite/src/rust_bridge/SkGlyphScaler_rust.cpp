/*
 * Safe Rust bridge for:
 *   src/core/SkGlyph.cpp
 *   src/core/SkScalerContext.cpp
 * (Phase 1 Layer 5.1 skia-rs-text, GN target :core).
 */

#include "include/core/SkCanvas.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSerialProcs.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStrokeRec.h"
#include "include/private/SkAlign.h"
#include "include/private/SkCPUTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFixed.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTo.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkAutoPixmapStorage.h"
#include "src/core/SkBlitter_A8.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDescriptor.h"
#include "src/core/SkDraw.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkPaintPriv.h"
#include "src/core/SkPictureData.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkWriteBuffer.h"
#include "src/rust_bridge/gen/skia_rs_text.h"
#include "src/text/StrikeForGPU.h"

#include <algorithm>
#include <cstring>
#include <new>
#include <optional>
#include <utility>
#include <vector>

using namespace skglyph;
using namespace sktext;

namespace {
static_assert(sizeof(SkScalerContextRec) == 56, "SkScalerContextRec layout");
static_assert(sizeof(SkGlyphPositionRoundingSpec) == sizeof(GlyphPositionRoundingSpec),
              "SkGlyphPositionRoundingSpec layout");
static_assert(sizeof(SkIRect) == 16, "SkIRect layout");
static_assert(sizeof(SkRect) == 16, "SkRect layout");
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint), "SkPoint layout");
static_assert(sizeof(SkIPoint) == sizeof(IPoint), "SkIPoint layout");
static_assert(sizeof(SkMatrix) == sizeof(Matrix), "SkMatrix layout");

inline const ScalerContextRec* rs_rec(const SkScalerContextRec* r) {
    return reinterpret_cast<const ScalerContextRec*>(r);
}
inline ScalerContextRec* rs_rec(SkScalerContextRec* r) {
    return reinterpret_cast<ScalerContextRec*>(r);
}
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
#define SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
inline const Matrix* rs_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline Matrix* rs_mat(SkMatrix* m) { return reinterpret_cast<Matrix*>(m); }
#ifndef SKIA_RS_U_const_Rect_anonymous_rs_rect_const_SkRect_82132a
#define SKIA_RS_U_const_Rect_anonymous_rs_rect_const_SkRect_82132a
inline const Rect* rs_rect(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
inline const IRect* rs_irect(const SkIRect* r) { return reinterpret_cast<const IRect*>(r); }
inline SkMatrix from_rs_mat(const Matrix& m) {
    SkMatrix out;
    memcpy(static_cast<void*>(&out), &m, sizeof(out));
    return out;
}
}  // namespace

// ============================================================================
// SkGlyph.cpp
// ============================================================================

sk_sp<SkPictureBackedGlyphDrawable>
SkPictureBackedGlyphDrawable::MakeFromBuffer(SkReadBuffer& buffer) {
    SkASSERT(buffer.isValid());
    sk_sp<SkData> pictureData = buffer.readByteArrayAsData();
    if (!buffer.isValid() || pictureData->empty()) { return nullptr; }

    SkDeserialProcs procs;
    procs.fAllowSkSL = false;
    procs.fAllowTagsProc = [](SkFourByteTag tag, void*) -> bool {
        return skia_rs_text_glyph_drawable_tag_allowed(tag);
    };
    sk_sp<SkPicture> picture = SkPicture::MakeFromData(pictureData.get(), &procs);
    if (!buffer.validate(picture != nullptr)) { return nullptr; }
    return sk_make_sp<SkPictureBackedGlyphDrawable>(std::move(picture));
}

void SkPictureBackedGlyphDrawable::FlattenDrawable(SkWriteBuffer& buffer, SkDrawable* drawable) {
    if (!drawable) {
        buffer.writeByteArray(nullptr, 0);
        return;
    }
    sk_sp<SkData> data = drawable->makePictureSnapshot()->serialize();
    if (!SkTFitsIn<uint32_t>(data->size()) || data->empty()) {
        buffer.writeByteArray(nullptr, 0);
        return;
    }
    buffer.writeByteArray(data->data(), data->size());
}

SkPictureBackedGlyphDrawable::SkPictureBackedGlyphDrawable(sk_sp<SkPicture> picture)
        : fPicture(std::move(picture)) {}
SkRect SkPictureBackedGlyphDrawable::onGetBounds() { return fPicture->cullRect(); }
size_t SkPictureBackedGlyphDrawable::onApproximateBytesUsed() {
    return sizeof(SkPictureBackedGlyphDrawable) + fPicture->approximateBytesUsed();
}
void SkPictureBackedGlyphDrawable::onDraw(SkCanvas* canvas) { canvas->drawPicture(fPicture); }

std::optional<SkGlyph> SkGlyph::MakeFromBuffer(SkReadBuffer& buffer) {
    SkASSERT(buffer.isValid());
    PackedGlyphMetrics packed;
    packed.packed_id = buffer.readUInt();
    const SkVector advance = buffer.readPoint();
    packed.advance_x = advance.x();
    packed.advance_y = advance.y();
    packed.dimensions = buffer.readUInt();
    packed.left_top = buffer.readUInt();
    packed.mask_format = buffer.readUInt();

    const GlyphUnpackResult res = skia_rs_text_glyph_unpack_metrics(packed);
    if (!buffer.validate(res.ok)) { return std::nullopt; }

    SkGlyph glyph{SkPackedGlyphID{res.metrics.packed_id}};
    glyph.fAdvanceX = res.metrics.advance_x;
    glyph.fAdvanceY = res.metrics.advance_y;
    glyph.fWidth = res.metrics.width;
    glyph.fHeight = res.metrics.height;
    glyph.fLeft = res.metrics.left;
    glyph.fTop = res.metrics.top;
    glyph.fMaskFormat = static_cast<SkMask::Format>(res.metrics.mask_format);
    SkDEBUGCODE(glyph.fAdvancesBoundsFormatAndInitialPathDone = true;)
    return glyph;
}

SkMask SkGlyph::mask() const {
    return SkMask(static_cast<const uint8_t*>(fImage),
                  SkIRect::MakeXYWH(fLeft, fTop, fWidth, fHeight), this->rowBytes(), fMaskFormat);
}

SkMask SkGlyph::mask(SkPoint position) const {
    SkASSERT(SkScalarIsInt(position.x()) && SkScalarIsInt(position.y()));
    SkIRect bounds = SkIRect::MakeXYWH(fLeft, fTop, fWidth, fHeight);
    bounds.offset(SkScalarFloorToInt(position.x()), SkScalarFloorToInt(position.y()));
    return SkMask(static_cast<const uint8_t*>(fImage), bounds, this->rowBytes(), fMaskFormat);
}

void SkGlyph::zeroMetrics() { fAdvanceX = fAdvanceY = 0; fWidth = fHeight = fTop = fLeft = 0; }
size_t SkGlyph::formatAlignment() const {
    return skia_rs_text_glyph_format_alignment(static_cast<uint8_t>(this->maskFormat()));
}
size_t SkGlyph::allocImage(SkArenaAlloc* alloc) {
    SkASSERT(!this->isEmpty());
    auto size = this->imageSize();
    fImage = alloc->makeBytesAlignedTo(size, this->formatAlignment());
    return size;
}

bool SkGlyph::setImage(SkArenaAlloc* alloc, SkScalerContext* scalerContext) {
    if (!this->setImageHasBeenCalled()) {
        SkDEBUGCODE(SkMask::Format oldFormat = this->maskFormat());
        this->allocImage(alloc);
        scalerContext->getImage(*this);
        SkASSERT(oldFormat == this->maskFormat());
        return true;
    }
    return false;
}

bool SkGlyph::setImage(SkArenaAlloc* alloc, const void* image) {
    if (!this->setImageHasBeenCalled()) {
        this->allocImage(alloc);
        memcpy(fImage, image, this->imageSize());
        return true;
    }
    return false;
}

size_t SkGlyph::setMetricsAndImage(SkArenaAlloc* alloc, const SkGlyph& from) {
    SkASSERT(fImage == nullptr || from.fImage == nullptr);
    if (fImage == nullptr) {
        fAdvanceX = from.fAdvanceX;
        fAdvanceY = from.fAdvanceY;
        fWidth = from.fWidth;
        fHeight = from.fHeight;
        fTop = from.fTop;
        fLeft = from.fLeft;
        fScalerContextBits = from.fScalerContextBits;
        fMaskFormat = from.fMaskFormat;
        if (from.fImage != nullptr && this->setImage(alloc, from.image())) {
            return this->imageSize();
        }
        SkDEBUGCODE(fAdvancesBoundsFormatAndInitialPathDone = from.fAdvancesBoundsFormatAndInitialPathDone;)
    }
    return 0;
}

size_t SkGlyph::rowBytes() const {
    return skia_rs_text_glyph_row_bytes(fWidth, static_cast<uint8_t>(fMaskFormat));
}
size_t SkGlyph::rowBytesUsingFormat(SkMask::Format format) const {
    return skia_rs_text_glyph_row_bytes(fWidth, static_cast<uint8_t>(format));
}
size_t SkGlyph::imageSize() const {
    return skia_rs_text_glyph_image_size(fWidth, fHeight, static_cast<uint8_t>(fMaskFormat));
}

void SkGlyph::installPath(SkArenaAlloc* alloc, const SkPath* path, bool hairline, bool modified) {
    SkASSERT(fPathData == nullptr && !this->setPathHasBeenCalled());
    fPathData = alloc->make<SkGlyph::PathData>();
    if (path != nullptr) {
        fPathData->fPath = *path;
        fPathData->fHasPath = true;
        fPathData->fHairline = hairline;
        fPathData->fModified = modified;
    }
}

bool SkGlyph::setPath(SkArenaAlloc* alloc, SkScalerContext* scalerContext) {
    if (!this->setPathHasBeenCalled()) {
        scalerContext->getPath(*this, alloc);
        SkASSERT(this->setPathHasBeenCalled());
        return this->path() != nullptr;
    }
    return false;
}
bool SkGlyph::setPath(SkArenaAlloc* alloc, const SkPath* path, bool hairline, bool modified) {
    if (!this->setPathHasBeenCalled()) {
        this->installPath(alloc, path, hairline, modified);
        return this->path() != nullptr;
    }
    return false;
}
const SkPath* SkGlyph::path() const {
    SkASSERT(this->setPathHasBeenCalled());
    return fPathData->fHasPath ? &fPathData->fPath : nullptr;
}
bool SkGlyph::pathIsHairline() const { SkASSERT(this->setPathHasBeenCalled()); return fPathData->fHairline; }
bool SkGlyph::pathIsModified() const { SkASSERT(this->setPathHasBeenCalled()); return fPathData->fModified; }

void SkGlyph::installDrawable(SkArenaAlloc* alloc, sk_sp<SkDrawable> drawable) {
    SkASSERT(fDrawableData == nullptr && !this->setDrawableHasBeenCalled());
    fDrawableData = alloc->make<SkGlyph::DrawableData>();
    if (drawable != nullptr) {
        fDrawableData->fDrawable = std::move(drawable);
        fDrawableData->fDrawable->getGenerationID();
        fDrawableData->fHasDrawable = true;
    }
}

bool SkGlyph::setDrawable(SkArenaAlloc* alloc, SkScalerContext* scalerContext) {
    if (!this->setDrawableHasBeenCalled()) {
        this->installDrawable(alloc, scalerContext->getDrawable(*this));
        return this->drawable() != nullptr;
    }
    return false;
}
bool SkGlyph::setDrawable(SkArenaAlloc* alloc, sk_sp<SkDrawable> drawable) {
    if (!this->setDrawableHasBeenCalled()) {
        this->installDrawable(alloc, std::move(drawable));
        return this->drawable() != nullptr;
    }
    return false;
}
SkDrawable* SkGlyph::drawable() const {
    SkASSERT(this->setDrawableHasBeenCalled());
    return fDrawableData->fHasDrawable ? fDrawableData->fDrawable.get() : nullptr;
}

void SkGlyph::flattenMetrics(SkWriteBuffer& buffer) const {
    const PackedGlyphMetrics packed = skia_rs_text_glyph_pack_metrics(
            fID.value(), fAdvanceX, fAdvanceY, fWidth, fHeight, fLeft, fTop,
            static_cast<uint8_t>(fMaskFormat));
    buffer.writeUInt(packed.packed_id);
    buffer.writePoint({packed.advance_x, packed.advance_y});
    buffer.writeUInt(packed.dimensions);
    buffer.writeUInt(packed.left_top);
    buffer.writeUInt(packed.mask_format);
}

void SkGlyph::flattenImage(SkWriteBuffer& buffer) const {
    if (!this->isEmpty() && SkGlyphDigest::FitsInAtlas(*this)) {
        SkASSERT(this->setImageHasBeenCalled());
        buffer.writeByteArray(this->image(), this->imageSize());
    }
}

size_t SkGlyph::addImageFromBuffer(SkReadBuffer& buffer, SkArenaAlloc* alloc) {
    SkASSERT(buffer.isValid());
    if (this->isEmpty() || !SkGlyphDigest::FitsInAtlas(*this)) { return 0; }
    void* imageData = alloc->makeBytesAlignedTo(this->imageSize(), this->formatAlignment());
    buffer.readByteArray(imageData, this->imageSize());
    if (buffer.isValid()) {
        this->installImage(imageData);
        return this->imageSize();
    }
    return 0;
}

void SkGlyph::flattenPath(SkWriteBuffer& buffer) const {
    SkASSERT(this->setPathHasBeenCalled());
    const bool hasPath = this->path() != nullptr;
    buffer.writeBool(hasPath);
    if (hasPath) {
        buffer.writeBool(this->pathIsHairline());
        buffer.writeBool(this->pathIsModified());
        buffer.writePath(*this->path());
    }
}

size_t SkGlyph::addPathFromBuffer(SkReadBuffer& buffer, SkArenaAlloc* alloc) {
    SkASSERT(buffer.isValid());
    const bool hasPath = buffer.readBool();
    if (!buffer.isValid()) { return 0; }
    if (!hasPath) {
        this->setPath(alloc, nullptr, false, false);
        return 0;
    }
    const bool pathIsHairline = buffer.readBool();
    const bool pathIsModified = buffer.readBool();
    if (auto path = buffer.readPath()) {
        if (fMaskFormat != SkMask::kBW_Format &&
            fMaskFormat != SkMask::kA8_Format &&
            fMaskFormat != SkMask::kLCD16_Format) {
            buffer.validate(false);
            return 0;
        }
        if (this->setPath(alloc, &path.value(), pathIsHairline, pathIsModified)) {
            return path->approximateBytesUsed();
        }
    }
    return 0;
}

void SkGlyph::flattenDrawable(SkWriteBuffer& buffer) const {
    SkASSERT(this->setDrawableHasBeenCalled());
    SkPictureBackedGlyphDrawable::FlattenDrawable(
            buffer, this->isEmpty() ? nullptr : this->drawable());
}

size_t SkGlyph::addDrawableFromBuffer(SkReadBuffer& buffer, SkArenaAlloc* alloc) {
    SkASSERT(buffer.isValid());
    sk_sp<SkDrawable> drawable = SkPictureBackedGlyphDrawable::MakeFromBuffer(buffer);
    if (buffer.isValid() && this->setDrawable(alloc, std::move(drawable))) {
        return this->drawable()->approximateBytesUsed();
    }
    return 0;
}

void SkGlyph::ensureIntercepts(const SkScalar* bounds, SkScalar scale, SkScalar xPos,
                               SkScalar* array, int* count, SkArenaAlloc* alloc) {
    auto offsetResults = [scale, xPos](const SkGlyph::Intercept* ic, SkScalar* arr, int* cnt) {
        if (arr) {
            arr += *cnt;
            arr[0] = ic->fInterval[0] * scale + xPos;
            arr[1] = ic->fInterval[1] * scale + xPos;
        }
        *cnt += 2;
    };

    if (fPathData != nullptr) {
        for (const SkGlyph::Intercept* it = fPathData->fIntercept; it; it = it->fNext) {
            if (bounds[0] == it->fBounds[0] && bounds[1] == it->fBounds[1]) {
                if (it->fInterval[0] < it->fInterval[1]) { offsetResults(it, array, count); }
                return;
            }
        }
    }

    SkGlyph::Intercept* intercept = alloc->make<SkGlyph::Intercept>();
    intercept->fNext = fPathData->fIntercept;
    intercept->fBounds[0] = bounds[0];
    intercept->fBounds[1] = bounds[1];
    intercept->fInterval[0] = SK_ScalarMax;
    intercept->fInterval[1] = SK_ScalarMin;
    fPathData->fIntercept = intercept;

    const SkPath* path = &fPathData->fPath;
    const SkRect& pathBounds = path->getBounds();
    if (pathBounds.fBottom < bounds[0] || bounds[1] < pathBounds.fTop) { return; }

    std::vector<TextPathSegment> segs;
    SkPath::Iter iter(*path, false);
    while (auto rec = iter.next()) {
        if (rec->fVerb == SkPathVerb::kConic) {
            SkDEBUGFAIL("There should be no conic primitives in glyph outlines.");
            continue;
        }
        TextPathSegment seg{};
        seg.verb = static_cast<uint8_t>(rec->fVerb);
        const size_t n = std::min<size_t>(rec->fPoints.size(), 4);
        for (size_t i = 0; i < n; ++i) {
            seg.pts[i] = SkiaRsPoint{rec->fPoints[i].fX, rec->fPoints[i].fY};
        }
        segs.push_back(seg);
    }

    skia_rs_text_glyph_calculate_path_gap(
            bounds[0], bounds[1], segs.data(), segs.size(), intercept->fInterval);
    if (intercept->fInterval[0] >= intercept->fInterval[1]) {
        intercept->fInterval[0] = SK_ScalarMax;
        intercept->fInterval[1] = SK_ScalarMin;
        return;
    }
    offsetResults(intercept, array, count);
}

SkGlyphDigest::SkGlyphDigest(size_t index, const SkGlyph& glyph)
        : fPackedID{SkTo<uint64_t>(glyph.getPackedID().value())}
        , fIndex{SkTo<uint64_t>(index)}
        , fIsEmpty(glyph.isEmpty())
        , fFormat(glyph.maskFormat())
        , fActions{skia_rs_text_glyph_digest_init_actions(glyph.isEmpty())}
        , fLeft{SkTo<int16_t>(glyph.left())}
        , fTop{SkTo<int16_t>(glyph.top())}
        , fWidth{SkTo<uint16_t>(glyph.width())}
        , fHeight{SkTo<uint16_t>(glyph.height())} {}

void SkGlyphDigest::setActionFor(skglyph::ActionType actionType, SkGlyph* glyph,
                                 StrikeForGPU* strike) {
    if (this->actionFor(actionType) != GlyphAction::kUnset) { return; }
    bool accept = false;
    switch (actionType) {
        case kDirectMask:    accept = this->fitsInAtlasDirect(); break;
        case kDirectMaskCPU:
            accept = strike->prepareForImage(glyph);
            SkASSERT(!accept || !glyph->isEmpty());
            break;
        case kMask:          accept = this->fitsInAtlasInterpolated(); break;
        case kSDFT:          accept = this->fitsInAtlasDirect() && this->maskFormat() == SkMask::Format::kSDF_Format; break;
        case kPath:          accept = strike->prepareForPath(glyph); break;
        case kDrawable:      accept = strike->prepareForDrawable(glyph); break;
    }
    this->setAction(actionType, accept ? GlyphAction::kAccept : GlyphAction::kReject);
}

bool SkGlyphDigest::FitsInAtlas(const SkGlyph& glyph) {
    return skia_rs_text_glyph_fits_in_atlas(
            static_cast<uint16_t>(glyph.width()), static_cast<uint16_t>(glyph.height()));
}

SkVector SkGlyphPositionRoundingSpec::HalfAxisSampleFreq(
        bool isSubpixel, SkAxisAlignment axisAlignment) {
    const auto s = skia_rs_text_glyph_rounding_spec(isSubpixel, static_cast<uint32_t>(axisAlignment));
    return {s.half_axis_sample_freq.x, s.half_axis_sample_freq.y};
}
SkIPoint SkGlyphPositionRoundingSpec::IgnorePositionMask(
        bool isSubpixel, SkAxisAlignment axisAlignment) {
    const auto s = skia_rs_text_glyph_rounding_spec(isSubpixel, static_cast<uint32_t>(axisAlignment));
    return {s.ignore_position_mask.x, s.ignore_position_mask.y};
}
SkIPoint SkGlyphPositionRoundingSpec::IgnorePositionFieldMask(
        bool isSubpixel, SkAxisAlignment axisAlignment) {
    const auto s = skia_rs_text_glyph_rounding_spec(isSubpixel, static_cast<uint32_t>(axisAlignment));
    return {s.ignore_position_field_mask.x, s.ignore_position_field_mask.y};
}
SkGlyphPositionRoundingSpec::SkGlyphPositionRoundingSpec(
        bool isSubpixel, SkAxisAlignment axisAlignment)
        : halfAxisSampleFreq{HalfAxisSampleFreq(isSubpixel, axisAlignment)}
        , ignorePositionMask{IgnorePositionMask(isSubpixel, axisAlignment)}
        , ignorePositionFieldMask{IgnorePositionFieldMask(isSubpixel, axisAlignment)} {}

// ============================================================================
// SkScalerContext.cpp
// ============================================================================

SkScalerContextRec SkScalerContext::PreprocessRec(const SkTypeface& typeface,
                                                  const SkScalerContextEffects& effects,
                                                  const SkDescriptor& desc) {
    SkScalerContextRec rec =
            *static_cast<const SkScalerContextRec*>(desc.findEntry(kRec_SkDescriptorTag, nullptr));
    typeface.onFilterRec(&rec);
    skia_rs_text_scaler_rec_preprocess_post_filter(rs_rec(&rec), effects.fMaskFilter != nullptr);
    return rec;
}

SkScalerContext::SkScalerContext(SkTypeface& typeface, const SkScalerContextEffects& effects,
                                 const SkDescriptor* desc)
    : fRec(PreprocessRec(typeface, effects, *desc))
    , fTypeface(typeface)
    , fPathEffect(sk_ref_sp(effects.fPathEffect))
    , fMaskFilter(sk_ref_sp(effects.fMaskFilter))
    , fGenerateImageFromPath(fRec.fFrameWidth >= 0 || fPathEffect != nullptr)
    , fPreBlend(fMaskFilter ? SkMaskGamma::PreBlend() : SkScalerContext::GetMaskPreBlend(fRec)) {}

SkScalerContext::~SkScalerContext() {}

namespace {
SkMutex& mask_gamma_cache_mutex() { static SkMutex& m = *(new SkMutex); return m; }
const SkMaskGamma& linear_gamma() { static const SkMaskGamma kLinear; return kLinear; }
SkMaskGamma* gDefaultMaskGamma = nullptr;
SkMaskGamma* gMaskGamma = nullptr;
uint8_t gContrast = 0, gGamma = 0;
}  // namespace

const SkMaskGamma& SkScalerContextRec::CachedMaskGamma(uint8_t contrast, uint8_t gamma) {
    mask_gamma_cache_mutex().assertHeld();
    if (InternalContrastFromExternal(0) == contrast && InternalGammaFromExternal(1) == gamma) {
        return linear_gamma();
    }
    if (InternalContrastFromExternal(SK_GAMMA_CONTRAST) == contrast &&
        InternalGammaFromExternal(SK_GAMMA_EXPONENT) == gamma) {
        if (!gDefaultMaskGamma) {
            gDefaultMaskGamma = new SkMaskGamma(ExternalContrastFromInternal(contrast),
                                                ExternalGammaFromInternal(gamma));
        }
        return *gDefaultMaskGamma;
    }
    if (!gMaskGamma || gContrast != contrast || gGamma != gamma) {
        SkSafeUnref(gMaskGamma);
        gMaskGamma = new SkMaskGamma(ExternalContrastFromInternal(contrast),
                                     ExternalGammaFromInternal(gamma));
        gContrast = contrast;
        gGamma = gamma;
    }
    return *gMaskGamma;
}

SkMaskGamma::PreBlend SkScalerContext::GetMaskPreBlend(const SkScalerContextRec& rec) {
    SkAutoMutexExclusive ama(mask_gamma_cache_mutex());
    return rec.cachedMaskGamma().preBlend(rec.getLuminanceColor());
}

size_t SkScalerContext::GetGammaLUTSize(SkScalar contrast, SkScalar deviceGamma,
                                        int* width, int* height) {
    SkAutoMutexExclusive ama(mask_gamma_cache_mutex());
    const SkMaskGamma& mg = SkScalerContextRec::CachedMaskGamma(
            SkScalerContextRec::InternalContrastFromExternal(contrast),
            SkScalerContextRec::InternalGammaFromExternal(deviceGamma));
    mg.getGammaTableDimensions(width, height);
    return mg.getGammaTableSizeInBytes();
}

bool SkScalerContext::GetGammaLUTData(SkScalar contrast, SkScalar deviceGamma, uint8_t* data) {
    SkAutoMutexExclusive ama(mask_gamma_cache_mutex());
    const SkMaskGamma& mg = SkScalerContextRec::CachedMaskGamma(
            SkScalerContextRec::InternalContrastFromExternal(contrast),
            SkScalerContextRec::InternalGammaFromExternal(deviceGamma));
    const uint8_t* gammaTables = mg.getGammaTables();
    if (!gammaTables) { return false; }
    memcpy(data, gammaTables, mg.getGammaTableSizeInBytes());
    return true;
}

SkGlyph SkScalerContext::makeGlyph(SkPackedGlyphID packedID, SkArenaAlloc* alloc) {
    return internalMakeGlyph(packedID, fRec.fMaskFormat, alloc);
}

void SkScalerContext::SaturateGlyphBounds(SkGlyph* glyph, SkRect&& r) {
    const SaturatedGlyphBounds b = skia_rs_text_scaler_saturate_bounds_rect(rs_rect(&r));
    glyph->fLeft = b.left; glyph->fTop = b.top; glyph->fWidth = b.width; glyph->fHeight = b.height;
}

void SkScalerContext::SaturateGlyphBounds(SkGlyph* glyph, SkIRect const& r) {
    const SaturatedGlyphBounds b = skia_rs_text_scaler_saturate_bounds_irect(rs_irect(&r));
    glyph->fLeft = b.left; glyph->fTop = b.top; glyph->fWidth = b.width; glyph->fHeight = b.height;
}

void SkScalerContext::GenerateMetricsFromPath(
        SkGlyph* glyph, const SkPath& devPath, SkMask::Format,
        const bool verticalLCD, const bool a8FromLCD, const bool hairline) {
    const SkRect bounds = devPath.getBounds();
    const SaturatedGlyphBounds out = skia_rs_text_scaler_generate_metrics_from_path_bounds(
            static_cast<uint8_t>(glyph->fMaskFormat), rs_rect(&bounds),
            verticalLCD, a8FromLCD, hairline);
    glyph->fMaskFormat = static_cast<SkMask::Format>(out.mask_format);
    glyph->fLeft = out.left; glyph->fTop = out.top;
    glyph->fWidth = out.width; glyph->fHeight = out.height;
}

SkGlyph SkScalerContext::internalMakeGlyph(SkPackedGlyphID packedID, SkMask::Format format,
                                           SkArenaAlloc* alloc) {
    auto zeroBounds = [](SkGlyph& g) { g.fLeft = g.fTop = g.fWidth = g.fHeight = 0; };

    SkGlyph glyph{packedID};
    glyph.fMaskFormat = format;
    GlyphMetrics mx = this->generateMetrics(glyph, alloc);
    SkASSERT(!mx.neverRequestPath || !mx.computeFromPath);

    glyph.fAdvanceX = mx.advance.fX;
    glyph.fAdvanceY = mx.advance.fY;
    glyph.fMaskFormat = mx.maskFormat;
    glyph.fScalerContextBits = mx.extraBits;

    if (mx.computeFromPath || (fGenerateImageFromPath && !mx.neverRequestPath)) {
        SkDEBUGCODE(glyph.fAdvancesBoundsFormatAndInitialPathDone = true;)
        this->internalGetPath(glyph, alloc, std::move(mx.generatedPath));
        if (const SkPath* devPath = glyph.path()) {
            GenerateMetricsFromPath(
                    &glyph, *devPath, format,
                    SkToBool(fRec.fFlags & SkScalerContext::kLCD_Vertical_Flag),
                    SkToBool(fRec.fFlags & SkScalerContext::kGenA8FromLCD_Flag),
                    glyph.pathIsHairline());
        }
    } else {
        SaturateGlyphBounds(&glyph, std::move(mx.bounds));
        if (mx.neverRequestPath) { glyph.setPath(alloc, nullptr, false, false); }
    }
    SkDEBUGCODE(glyph.fAdvancesBoundsFormatAndInitialPathDone = true;)

    if (0 == glyph.fWidth || 0 == glyph.fHeight) {
        zeroBounds(glyph);
        return glyph;
    }

    if (fMaskFilter) {
        SkMask src(nullptr, glyph.iRect(), glyph.rowBytes(), glyph.maskFormat());
        SkMaskBuilder dst;
        if (as_MFB(fMaskFilter)->filterMask(&dst, src, fRec.getMatrixFrom2x2(), nullptr)) {
            if (dst.fBounds.isEmpty()) { zeroBounds(glyph); return glyph; }
            SkASSERT(dst.fImage == nullptr);
            SaturateGlyphBounds(&glyph, dst.fBounds);
            glyph.fMaskFormat = dst.fFormat;
        }
    }
    return glyph;
}

void SkScalerContext::generateImageFromPath(const SkGlyph& glyph, void* imageBuffer) {
    SkASSERT(glyph.setPathHasBeenCalled());
    const SkPath* devPath = glyph.path();
    SkASSERT_RELEASE(devPath);
    SkMaskBuilder mask(static_cast<uint8_t*>(imageBuffer),
                       glyph.iRect(), glyph.rowBytes(), glyph.maskFormat());
    SkASSERT(SkMask::kARGB32_Format != mask.fFormat);
    GenerateImageFromPath(mask, *devPath, fPreBlend,
                          SkToBool(fRec.fFlags & SkScalerContext::kLCD_BGROrder_Flag),
                          SkToBool(fRec.fFlags & SkScalerContext::kLCD_Vertical_Flag),
                          SkToBool(fRec.fFlags & SkScalerContext::kGenA8FromLCD_Flag),
                          glyph.pathIsHairline());
}

void SkScalerContext::GenerateImageFromPath(
        SkMaskBuilder& dstMask, const SkPath& path, const SkMaskGamma::PreBlend& maskPreBlend,
        const bool doBGR, const bool verticalLCD, const bool a8FromLCD, const bool hairline) {
    SkASSERT(dstMask.fFormat == SkMask::kBW_Format ||
             dstMask.fFormat == SkMask::kA8_Format ||
             dstMask.fFormat == SkMask::kLCD16_Format);

    SkPaint paint;
    SkPath strokePath;
    const SkPath* pathToUse = &path;
    paint.setStroke(hairline);
    paint.setAntiAlias(SkMask::kBW_Format != dstMask.fFormat);

#if defined(SK_USE_LCD_TEXT_3X_FILTER)
    const int samplesPerPixel = dstMask.fFormat == SkMask::kLCD16_Format ? 3 : 4;
#else
    constexpr int samplesPerPixel = 4;
#endif

    const PathMaskRasterPlan plan = skia_rs_text_scaler_plan_image_from_path(
            rs_irect(&dstMask.fBounds), static_cast<uint8_t>(dstMask.fFormat),
            verticalLCD, a8FromLCD, samplesPerPixel);

    if (plan.from_lcd) {
        SkStrokeRec rec(SkStrokeRec::kFill_InitStyle);
        if (hairline) {
            rec.setStrokeStyle(1.0f, false);
            rec.setStrokeParams(SkPaint::kButt_Cap, SkPaint::kRound_Join, 0.0f);
        }
        SkPathBuilder builder;
        if (rec.needToApply() && rec.applyToPath(&builder, path)) {
            strokePath = builder.detach();
            pathToUse = &strokePath;
            paint.setStyle(SkPaint::kFill_Style);
        }
    }

    SkRasterClip clip;
    clip.setRect(SkIRect::MakeWH(plan.dst_w, plan.dst_h));
    const SkImageInfo info = SkImageInfo::MakeA8(plan.dst_w, plan.dst_h);
    SkAutoPixmapStorage dst;
    if (plan.intermediate_dst) {
        if (!dst.tryAlloc(info)) {
            sk_bzero(dstMask.image(), dstMask.computeImageSize());
            return;
        }
        sk_bzero(dst.writable_addr(), dst.computeByteSize());
    } else {
        dst.reset(info, dstMask.image(), dstMask.fRowBytes);
    }
    sk_bzero(dstMask.image(), dstMask.computeImageSize());

    const SkMatrix drawMat = from_rs_mat(plan.matrix);
    skcpu::Draw draw;
    draw.fBlitterChooser = SkA8Blitter_Choose;
    draw.fDst            = dst;
    draw.fRC             = &clip;
    draw.fCTM            = &drawMat;
    draw.drawPath(*pathToUse, paint, nullptr);

    const bool hasPreBlend = maskPreBlend.isApplicable();
    const uint8_t* pbR = hasPreBlend ? maskPreBlend.fR : nullptr;
    const uint8_t* pbG = hasPreBlend ? maskPreBlend.fG : nullptr;
    const uint8_t* pbB = hasPreBlend ? maskPreBlend.fB : nullptr;

    switch (dstMask.fFormat) {
        case SkMask::kBW_Format:
            skia_rs_text_scaler_pack_a8_to_a1(
                    dstMask.image(), dstMask.fRowBytes, dst.addr8(0, 0), dst.rowBytes(),
                    static_cast<size_t>(dstMask.fBounds.width()),
                    static_cast<size_t>(dstMask.fBounds.height()));
            break;
        case SkMask::kA8_Format:
            if (plan.from_lcd) {
                skia_rs_text_scaler_pack_4xh_to_mask(
                        dst.addr8(0, 0), static_cast<size_t>(dst.width()),
                        static_cast<size_t>(dst.height()), dst.rowBytes(),
                        dstMask.image(), dstMask.fRowBytes, dstMask.computeImageSize(),
                        true, pbR, pbG, pbB, doBGR, verticalLCD);
            } else if (hasPreBlend) {
                skia_rs_text_scaler_apply_lut_a8(
                        dstMask.image(), dstMask.fRowBytes,
                        static_cast<size_t>(dstMask.fBounds.width()),
                        static_cast<size_t>(dstMask.fBounds.height()), maskPreBlend.fG);
            }
            break;
        case SkMask::kLCD16_Format:
#if defined(SK_USE_LCD_TEXT_3X_FILTER)
            skia_rs_text_scaler_pack_3xh_to_mask(
                    dst.addr8(0, 0), static_cast<size_t>(dst.width()),
                    static_cast<size_t>(dst.height()), dst.rowBytes(),
                    dstMask.image(), dstMask.fRowBytes, dstMask.computeImageSize(),
                    pbR, pbG, pbB, doBGR, verticalLCD);
#else
            skia_rs_text_scaler_pack_4xh_to_mask(
                    dst.addr8(0, 0), static_cast<size_t>(dst.width()),
                    static_cast<size_t>(dst.height()), dst.rowBytes(),
                    dstMask.image(), dstMask.fRowBytes, dstMask.computeImageSize(),
                    false, pbR, pbG, pbB, doBGR, verticalLCD);
#endif
            break;
        default:
            SkUNREACHABLE;
    }
}

void SkScalerContext::getImage(const SkGlyph& origGlyph) {
    SkASSERT(origGlyph.fAdvancesBoundsFormatAndInitialPathDone);
    SkASSERT(!origGlyph.isEmpty() && !origGlyph.imageTooLarge() && origGlyph.fImage != nullptr);

    const SkGlyph* unfilteredGlyph = &origGlyph;
    SkAutoMalloc tmpGlyphImageStorage;
    SkGlyph tmpGlyph;
    SkSTArenaAlloc<sizeof(SkGlyph::PathData)> tmpGlyphPathDataStorage;
    if (fMaskFilter) {
        sk_sp<SkMaskFilter> mf = std::move(fMaskFilter);
        tmpGlyph = this->makeGlyph(origGlyph.getPackedID(), &tmpGlyphPathDataStorage);
        fMaskFilter = std::move(mf);
        if (tmpGlyph.isEmpty() || tmpGlyph.imageTooLarge()) {
            sk_bzero(origGlyph.fImage, origGlyph.imageSize());
            return;
        }
        if (tmpGlyph.fMaskFormat == origGlyph.fMaskFormat &&
            tmpGlyph.imageSize() <= origGlyph.imageSize()) {
            tmpGlyph.fImage = origGlyph.fImage;
        } else {
            tmpGlyphImageStorage.reset(tmpGlyph.imageSize());
            tmpGlyph.fImage = tmpGlyphImageStorage.get();
        }
        unfilteredGlyph = &tmpGlyph;
    }

    if (!fGenerateImageFromPath) {
        generateImage(*unfilteredGlyph, unfilteredGlyph->fImage);
    } else {
        SkASSERT(unfilteredGlyph->setPathHasBeenCalled());
        if (!unfilteredGlyph->path()) { generateImage(*unfilteredGlyph, unfilteredGlyph->fImage); }
        else                          { this->generateImageFromPath(*unfilteredGlyph, unfilteredGlyph->fImage); }
    }

    if (fMaskFilter) {
        SkASSERT(SkMask::k3D_Format != unfilteredGlyph->fMaskFormat);
        SkMaskBuilder srcMask;
        SkAutoMaskFreeImage srcMaskOwnedImage(nullptr);
        if (as_MFB(fMaskFilter)->filterMask(&srcMask, unfilteredGlyph->mask(),
                                            fRec.getMatrixFrom2x2(), nullptr)) {
            srcMaskOwnedImage.reset(srcMask.image());
        } else if (unfilteredGlyph->fImage == tmpGlyphImageStorage.get()) {
            srcMask = SkMaskBuilder(static_cast<uint8_t*>(unfilteredGlyph->fImage),
                                    unfilteredGlyph->iRect(), unfilteredGlyph->rowBytes(),
                                    unfilteredGlyph->maskFormat());
        } else if (origGlyph.iRect() == unfilteredGlyph->iRect()) {
            return;
        } else {
            srcMask = SkMaskBuilder(static_cast<uint8_t*>(unfilteredGlyph->fImage),
                                    unfilteredGlyph->iRect(), unfilteredGlyph->rowBytes(),
                                    unfilteredGlyph->maskFormat());
            size_t imageSize = unfilteredGlyph->imageSize();
            tmpGlyphImageStorage.reset(imageSize);
            srcMask.image() = static_cast<uint8_t*>(tmpGlyphImageStorage.get());
            memcpy(srcMask.image(), unfilteredGlyph->fImage, imageSize);
        }

        SkMaskBuilder dstMask(static_cast<uint8_t*>(origGlyph.fImage),
                              origGlyph.iRect(), origGlyph.rowBytes(), origGlyph.maskFormat());
        skia_rs_text_scaler_clip_copy_filtered_mask(
                srcMask.fImage, srcMask.computeTotalImageSize(), rs_irect(&srcMask.fBounds),
                srcMask.fRowBytes, static_cast<uint8_t>(srcMask.fFormat), srcMask.computeImageSize(),
                dstMask.image(), origGlyph.imageSize(), rs_irect(&dstMask.fBounds),
                dstMask.fRowBytes, static_cast<uint8_t>(origGlyph.fMaskFormat),
                dstMask.computeImageSize());
    }
}

void SkScalerContext::getPath(SkGlyph& glyph, SkArenaAlloc* alloc) {
    this->internalGetPath(glyph, alloc, std::nullopt);
}
sk_sp<SkDrawable> SkScalerContext::getDrawable(SkGlyph& glyph) { return this->generateDrawable(glyph); }
sk_sp<SkDrawable> SkScalerContext::generateDrawable(const SkGlyph&) { return nullptr; }
void SkScalerContext::getFontMetrics(SkFontMetrics* fm) { SkASSERT(fm); this->generateFontMetrics(fm); }

void SkScalerContext::internalGetPath(SkGlyph& glyph, SkArenaAlloc* alloc,
                                      std::optional<GeneratedPath>&& generatedPath) {
    SkASSERT(glyph.fAdvancesBoundsFormatAndInitialPathDone);
    if (glyph.setPathHasBeenCalled()) { return; }
    if (!generatedPath) { generatedPath = this->generatePath(glyph); }
    if (!generatedPath) { glyph.setPath(alloc, (SkPath*)nullptr, false, false); return; }

    SkPath path = std::move(generatedPath->path);
    bool pathModified = generatedPath->modified;
    if (fRec.fFlags & SkScalerContext::kSubpixelPositioning_Flag) {
        SkPackedGlyphID glyphID = glyph.getPackedID();
        SkFixed dx = glyphID.getSubXFixed(), dy = glyphID.getSubYFixed();
        if (dx | dy) {
            pathModified = true;
            path = path.makeOffset(SkFixedToScalar(dx), SkFixedToScalar(dy));
        }
    }
    if (fRec.fFrameWidth < 0 && fPathEffect == nullptr) {
        glyph.setPath(alloc, &path, false, pathModified);
        return;
    }

    pathModified = true;
    SkMatrix matrix = fRec.getMatrixFrom2x2();
    auto inverse = matrix.invert();
    if (!inverse) {
        SkPath empty;
        glyph.setPath(alloc, &empty, false, pathModified);
        return;
    }
    auto localPath = path.makeTransform(*inverse);

    SkStrokeRec rec(SkStrokeRec::kFill_InitStyle);
    if (fRec.fFrameWidth >= 0) {
        rec.setStrokeStyle(fRec.fFrameWidth, SkToBool(fRec.fFlags & kFrameAndFill_Flag));
        rec.setStrokeParams((SkPaint::Cap)fRec.fStrokeCap, (SkPaint::Join)fRec.fStrokeJoin,
                            fRec.fMiterLimit);
    }
    if (fPathEffect) {
        SkPathBuilder builder;
        if (fPathEffect->filterPath(&builder, localPath, &rec, nullptr, matrix)) {
            localPath = builder.detach();
        }
    }
    if (rec.needToApply()) {
        SkPathBuilder builder;
        if (rec.applyToPath(&builder, localPath)) { localPath = builder.detach(); }
    }
    auto devPath = localPath.makeTransform(matrix);
    glyph.setPath(alloc, &devPath, rec.isHairlineStyle(), pathModified);
}

SkMatrix SkScalerContextRec::getMatrixFrom2x2() const {
    SkMatrix m; skia_rs_text_scaler_rec_get_matrix_from_2x2(rs_rec(this), rs_mat(&m)); return m;
}
SkMatrix SkScalerContextRec::getLocalMatrix() const {
    SkMatrix m; skia_rs_text_scaler_rec_get_local_matrix(rs_rec(this), rs_mat(&m)); return m;
}
SkMatrix SkScalerContextRec::getSingleMatrix() const {
    SkMatrix m; skia_rs_text_scaler_rec_get_single_matrix(rs_rec(this), rs_mat(&m)); return m;
}
bool SkScalerContextRec::computeMatrices(PreMatrixScale preMatrixScale, SkVector* s, SkMatrix* sA,
                                         SkMatrix* GsA, SkMatrix* G_inv, SkMatrix* A_out) const {
    return skia_rs_text_scaler_rec_compute_matrices(
            rs_rec(this), static_cast<int32_t>(preMatrixScale),
            reinterpret_cast<SkiaRsPoint*>(s), rs_mat(sA), rs_mat(GsA), rs_mat(G_inv), rs_mat(A_out));
}
SkAxisAlignment SkScalerContext::computeAxisAlignmentForHText() const {
    return fRec.computeAxisAlignmentForHText();
}
SkAxisAlignment SkScalerContextRec::computeAxisAlignmentForHText() const {
    return static_cast<SkAxisAlignment>(skia_rs_text_scaler_rec_axis_alignment(rs_rec(this)));
}
void SkScalerContextRec::setLuminanceColor(SkColor c) {
    skia_rs_text_scaler_rec_set_luminance_color(rs_rec(this), c);
}
void SkScalerContextRec::useStrokeForFakeBold() {
    skia_rs_text_scaler_rec_use_stroke_for_fake_bold(rs_rec(this));
}

void SkScalerContext::MakeRecAndEffects(const SkFont& font, const SkPaint& paint,
                                        const SkSurfaceProps& surfaceProps,
                                        SkScalerContextFlags scalerContextFlags,
                                        const SkMatrix& deviceMatrix,
                                        SkScalerContextRec* rec,
                                        SkScalerContextEffects* effects) {
    SkASSERT(!deviceMatrix.hasPerspective());
    SkTypeface* typeface = font.getTypeface();
    const MakeRecParams params{
        typeface->uniqueID(),
        font.getSize(), font.getScaleX(), font.getSkewX(),
        SkFontPriv::Flags(font), static_cast<uint8_t>(font.getEdging()),
        static_cast<uint8_t>(font.getHinting()), typeface->glyphMaskNeedsCurrentColor(),
        static_cast<uint8_t>(paint.getStyle()), static_cast<uint8_t>(paint.getStrokeJoin()),
        static_cast<uint8_t>(paint.getStrokeCap()), 0,
        paint.getStrokeWidth(), paint.getStrokeMiter(), paint.getColor(),
        SkPaintPriv::ComputeLuminanceColor(paint),
        static_cast<int32_t>(surfaceProps.pixelGeometry()),
        surfaceProps.textGamma(), surfaceProps.textContrast(),
        static_cast<uint32_t>(scalerContextFlags),
    };
    (void)deviceMatrix.getType();
    skia_rs_text_scaler_rec_make(params, rs_mat(&deviceMatrix), rs_rec(rec));
    *effects = SkScalerContextEffects{paint};
}

SkDescriptor* SkScalerContext::CreateDescriptorAndEffectsUsingPaint(
        const SkFont& font, const SkPaint& paint, const SkSurfaceProps& surfaceProps,
        SkScalerContextFlags scalerContextFlags, const SkMatrix& deviceMatrix,
        SkAutoDescriptor* ad, SkScalerContextEffects* effects) {
    SkScalerContextRec rec;
    MakeRecAndEffects(font, paint, surfaceProps, scalerContextFlags, deviceMatrix, &rec, effects);
    return AutoDescriptorGivenRecAndEffects(rec, *effects, ad);
}

namespace {
size_t calculate_size_and_flatten(const SkScalerContextRec& rec,
                                  const SkScalerContextEffects& effects,
                                  SkBinaryWriteBuffer* effectBuffer) {
    size_t descSize = sizeof(rec);
    int entryCount = 1;
    if (effects.fPathEffect || effects.fMaskFilter) {
        if (effects.fPathEffect) { effectBuffer->writeFlattenable(effects.fPathEffect); }
        if (effects.fMaskFilter) { effectBuffer->writeFlattenable(effects.fMaskFilter); }
        entryCount += 1;
        descSize += effectBuffer->bytesWritten();
    }
    return descSize + SkDescriptor::ComputeOverhead(entryCount);
}

void generate_descriptor(const SkScalerContextRec& rec, const SkBinaryWriteBuffer& effectBuffer,
                         SkDescriptor* desc) {
    desc->addEntry(kRec_SkDescriptorTag, sizeof(rec), &rec);
    if (effectBuffer.bytesWritten() > 0) {
        effectBuffer.writeToMemory(
                desc->addEntry(kEffects_SkDescriptorTag, effectBuffer.bytesWritten(), nullptr));
    }
    desc->computeChecksum();
}
}  // namespace

SkDescriptor* SkScalerContext::AutoDescriptorGivenRecAndEffects(
        const SkScalerContextRec& rec, const SkScalerContextEffects& effects, SkAutoDescriptor* ad) {
    SkBinaryWriteBuffer buf({});
    ad->reset(calculate_size_and_flatten(rec, effects, &buf));
    generate_descriptor(rec, buf, ad->getDesc());
    return ad->getDesc();
}

std::unique_ptr<SkDescriptor> SkScalerContext::DescriptorGivenRecAndEffects(
        const SkScalerContextRec& rec, const SkScalerContextEffects& effects) {
    SkBinaryWriteBuffer buf({});
    auto desc = SkDescriptor::Alloc(calculate_size_and_flatten(rec, effects, &buf));
    generate_descriptor(rec, buf, desc.get());
    return desc;
}

void SkScalerContext::DescriptorBufferGiveRec(const SkScalerContextRec& rec, void* buffer) {
    generate_descriptor(rec, SkBinaryWriteBuffer({}), static_cast<SkDescriptor*>(buffer));
}

bool SkScalerContext::CheckBufferSizeForRec(const SkScalerContextRec& rec,
                                            const SkScalerContextEffects& effects, size_t size) {
    SkBinaryWriteBuffer buf({});
    return size >= calculate_size_and_flatten(rec, effects, &buf);
}

std::unique_ptr<SkScalerContext> SkScalerContext::MakeEmpty(
        SkTypeface& typeface, const SkScalerContextEffects& effects, const SkDescriptor* desc) {
    class SkScalerContext_Empty : public SkScalerContext {
    public:
        using SkScalerContext::SkScalerContext;
    protected:
        GlyphMetrics generateMetrics(const SkGlyph& glyph, SkArenaAlloc*) override { return {glyph.maskFormat()}; }
        void generateImage(const SkGlyph&, void*) override {}
        std::optional<GeneratedPath> generatePath(const SkGlyph&) override { return {}; }
        void generateFontMetrics(SkFontMetrics* metrics) override {
            if (metrics) { sk_bzero(metrics, sizeof(*metrics)); }
        }
    };
    return std::make_unique<SkScalerContext_Empty>(typeface, effects, desc);
}
