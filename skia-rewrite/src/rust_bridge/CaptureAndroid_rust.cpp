/*
 * Safe Rust bridge for Phase 6A.7 (`skia-rs-capture-android`), covering:
 * - src/capture/SkCapture.cpp
 * - src/capture/SkCaptureCanvas.cpp
 * - src/capture/SkCaptureManager.cpp
 * - src/android/SkAndroidFrameworkTraceUtils.cpp
 * - src/android/SkAndroidFrameworkUtils.cpp
 * - src/android/SkAnimatedImage.cpp
 * - src/image/SkImage_AndroidFactories.cpp
 */

#include "include/android/SkAndroidFrameworkTraceUtils.h"
#include "include/android/SkAndroidFrameworkUtils.h"
#include "include/android/SkAnimatedImage.h"
#include "include/android/SkImageAndroid.h"
#include "include/codec/SkAndroidCodec.h"
#include "include/codec/SkCodec.h"
#include "include/codec/SkEncodedImageFormat.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlender.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkData.h"
#include "include/core/SkImage.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkPixelRef.h"
#include "include/core/SkRasterHandleAllocator.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSerialProcs.h"
#include "include/core/SkStream.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkGradient.h"
#include "include/private/SkAssert.h"
#include "include/private/SkLog.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/chromium/Slug.h"
#include "include/utils/SkNWayCanvas.h"
#include "include/utils/SkPaintFilterCanvas.h"
#include "src/capture/SkCapture.h"
#include "src/capture/SkCaptureAsset.h"
#include "src/capture/SkCaptureCanvas.h"
#include "src/capture/SkCaptureManager.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkPixmapUtilsPriv.h"
#include "src/core/SkCanvasPriv.h"
#include "src/core/SkDevice.h"
#include "src/core/SkTLazy.h"
#include "src/image/SkImage_Base.h"
#include "src/image/SkImage_Raster.h"
#include "src/image/SkSurface_Base.h"
#include "src/rust_bridge/gen/skia_rs_capture_android.h"
#include "src/shaders/SkShaderBase.h"

#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
#include <log/log.h>
#endif

#ifdef SK_ANDROID_FRAMEWORK_USE_PERFETTO
#ifdef __ANDROID__
#include "src/core/SkTraceEventCommon.h"
#endif
#endif

#include <atomic>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

static_assert(sizeof(bool) == sizeof(uint8_t));

namespace {

inline CaptureAndroidIRect capture_android_bridge_to_irect(const SkIRect& r) {
    return CaptureAndroidIRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline SkIRect capture_android_bridge_from_irect(const CaptureAndroidIRect& r) {
    return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline SkRect capture_android_bridge_from_rect(const CaptureAndroidRect& r) {
    return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline CaptureAndroidMatrix capture_android_bridge_to_matrix(const SkMatrix& m) {
    CaptureAndroidMatrix out;
    m.get9(out.mat);
    return out;
}

inline SkMatrix capture_android_bridge_from_matrix(const CaptureAndroidMatrix& m) {
    SkMatrix out;
    out.set9(m.mat);
    return out;
}

inline int32_t capture_android_bridge_gradient_type_to_raw(SkShaderBase::GradientType gt) {
    switch (gt) {
        case SkShaderBase::GradientType::kLinear:
            return 1;
        case SkShaderBase::GradientType::kRadial:
            return 2;
        case SkShaderBase::GradientType::kSweep:
            return 3;
        case SkShaderBase::GradientType::kConical:
            return 4;
        case SkShaderBase::GradientType::kNone:
        default:
            return 0;
    }
}

inline SkCopyPixelsMode capture_android_bridge_copy_pixels_mode(int32_t raw) {
    switch (raw) {
        case 0:
            return SkCopyPixelsMode::kIfMutable;
        case 1:
            return SkCopyPixelsMode::kAlways;
        case 2:
        default:
            return SkCopyPixelsMode::kNever;
    }
}

inline void capture_android_bridge_log_parse_error(const CaptureAndroidParseErrorInfo& err) {
    switch (err.code) {
        case CaptureAndroidParseErrorCode_InvalidMagic:
            SKIA_LOG_E("Invalid magic number for SkCapture.");
            break;
        case CaptureAndroidParseErrorCode_UnsupportedVersion:
            SKIA_LOG_E("Unsupported SkCapture version: %u.", err.value0);
            break;
        case CaptureAndroidParseErrorCode_TruncatedCounts:
            SKIA_LOG_E("Failed to read asset or recording capture counts.");
            break;
        case CaptureAndroidParseErrorCode_TruncatedAssetSize:
            SKIA_LOG_E("Failed to read picture data size for asset %u.", err.value0);
            break;
        case CaptureAndroidParseErrorCode_TruncatedAssetData:
            SKIA_LOG_E("Failed to read picture data for asset %u or allocation failed.",
                       err.value0);
            break;
        case CaptureAndroidParseErrorCode_TruncatedTaskCount:
            SKIA_LOG_E("Failed to read task count for recording capture %u.", err.value0);
            break;
        case CaptureAndroidParseErrorCode_TruncatedTaskAssetIndex:
            SKIA_LOG_E("Failed to read task %u for recording capture %u.", err.value1, err.value0);
            break;
        case CaptureAndroidParseErrorCode_OutOfBoundsAssetIndex:
            SKIA_LOG_E("Out-of-bounds asset index %u parsed for task %u inside recording %u.",
                       err.value2,
                       err.value1,
                       err.value0);
            break;
        case CaptureAndroidParseErrorCode_Ok:
        default:
            break;
    }
}

}  // namespace

// ============================================================================
// 1. src/capture/SkCapture.cpp
// ============================================================================

sk_sp<SkCapture> SkCapture::MakeFromData(sk_sp<const SkData> data) {
    if (!data) {
        return nullptr;
    }

    CaptureAndroidParseErrorInfo errInfo{};
    CaptureAndroidParsedArchive* parsed = skia_rs_capture_android_parse_capt(
            static_cast<const uint8_t*>(data->data()), data->size(), &errInfo);
    if (!parsed) {
        capture_android_bridge_log_parse_error(errInfo);
        return nullptr;
    }

    struct ParsedArchiveDeleter {
        void operator()(CaptureAndroidParsedArchive* p) const {
            skia_rs_capture_android_parsed_free(p);
        }
    };
    std::unique_ptr<CaptureAndroidParsedArchive, ParsedArchiveDeleter> guard(parsed);

    const CaptureAndroidMetadata meta = skia_rs_capture_android_parsed_metadata(parsed);
    auto capture = sk_make_sp<SkCapture>();
    capture->fMetadata = {meta.version, meta.num_assets, meta.num_recording_captures};

    const uint8_t* rawBytes = static_cast<const uint8_t*>(data->data());
    for (uint32_t i = 0; i < meta.num_assets; ++i) {
        CaptureAndroidAssetSpan span{};
        if (!skia_rs_capture_android_parsed_asset_span(parsed, i, &span)) {
            SKIA_LOG_E("Failed to read picture data for asset %u or allocation failed.", i);
            return nullptr;
        }

        SkDeserialProcs procs;
        procs.fImageDataProc = SkCapture::deserializeImageProc;
        sk_sp<SkPicture> picture =
                SkPicture::MakeFromData(rawBytes + span.offset, span.len, &procs);
        if (!picture) {
            SKIA_LOG_E("Failed to deserialize SkPicture for asset %u.", i);
            return nullptr;
        }
        capture->fAssets.emplace_back(std::move(picture));
    }

    for (uint32_t i = 0; i < meta.num_recording_captures; ++i) {
        RecordingCapture rec;
        const uint32_t taskCount = skia_rs_capture_android_parsed_recording_task_count(parsed, i);
        const uint32_t* tasks = skia_rs_capture_android_parsed_recording_tasks(parsed, i);
        for (uint32_t j = 0; j < taskCount; ++j) {
            rec.fDrawTasks.push_back({tasks[j]});
        }
        capture->fTimeline.push_back(std::move(rec));
    }

    SKIA_LOG_I("Successfully read %d assets and %d recording captures into SkCapture.",
               static_cast<int>(capture->fAssets.size()),
               static_cast<int>(capture->fTimeline.size()));
    return capture;
}

sk_sp<SkCapture> SkCapture::MakeEmpty() {
    auto capture = sk_make_sp<SkCapture>();
    const CaptureAndroidMetadata meta = skia_rs_capture_android_empty_metadata();
    capture->fMetadata = {meta.version, meta.num_assets, meta.num_recording_captures};
    return capture;
}

void SkCapture::addAsset(sk_sp<SkPicture> picture) {
    if (picture) {
        fAssets.push_back(std::move(picture));
        fMetadata.numAssets = fAssets.size();
    }
}

void SkCapture::addRecordingCapture(RecordingCapture rec) {
    fTimeline.push_back(std::move(rec));
    fMetadata.numRecordingCaptures = fTimeline.size();
}

sk_sp<SkPicture> SkCapture::getAsset(int i) const {
    if (skia_rs_capture_android_is_valid_index(i, static_cast<size_t>(fAssets.size()))) {
        return fAssets[i];
    }
    return nullptr;
}

const SkCapture::RecordingCapture* SkCapture::getRecordingCapture(int i) const {
    if (skia_rs_capture_android_is_valid_index(i, static_cast<size_t>(fTimeline.size()))) {
        return &fTimeline[i];
    }
    return nullptr;
}

SkCapture::Metadata SkCapture::getMetadata() const {
    return fMetadata;
}

sk_sp<SkData> SkCapture::serializeCapture() {
    CaptureAndroidEncoder* enc = skia_rs_capture_android_encoder_new();
    struct EncoderDeleter {
        void operator()(CaptureAndroidEncoder* p) const {
            skia_rs_capture_android_encoder_free(p);
        }
    };
    std::unique_ptr<CaptureAndroidEncoder, EncoderDeleter> encGuard(enc);

    for (const auto& picture : fAssets) {
        SkDynamicMemoryWStream pictureStream;
        SkSerialProcs procs;
        procs.fImageProc = SkCapture::serializeImageProc;
        picture->serialize(&pictureStream, &procs);
        sk_sp<SkData> pictureData = pictureStream.detachAsData();
        skia_rs_capture_android_encoder_push_asset(
                enc, static_cast<const uint8_t*>(pictureData->data()), pictureData->size());
    }

    std::vector<uint32_t> taskScratch;
    for (const auto& rec : fTimeline) {
        taskScratch.clear();
        taskScratch.reserve(static_cast<size_t>(rec.fDrawTasks.size()));
        for (const auto& task : rec.fDrawTasks) {
            taskScratch.push_back(task.fAssetIndex);
        }
        skia_rs_capture_android_encoder_push_recording(
                enc, taskScratch.data(), taskScratch.size());
    }

    CaptureAndroidBytes* encoded = skia_rs_capture_android_encoder_finish(enc);
    sk_sp<SkData> data;
    if (encoded) {
        data = SkData::MakeWithCopy(skia_rs_capture_android_bytes_data(encoded),
                                    skia_rs_capture_android_bytes_len(encoded));
        skia_rs_capture_android_bytes_free(encoded);
    } else {
        data = SkData::MakeEmpty();
    }

    SKIA_LOG_I("Wrote %d assets and %d recording captures to SkData block.",
               static_cast<int>(fAssets.size()),
               static_cast<int>(fTimeline.size()));
    return data;
}

SkSerialReturnType SkCapture::serializeImageProc(SkImage* /*img*/, void* /*ctx*/) {
    uint8_t buf[sizeof(int)] = {};
    skia_rs_capture_android_placeholder_image_bytes(buf);
    return SkData::MakeWithCopy(buf, sizeof(buf));
}

sk_sp<SkImage> SkCapture::deserializeImageProc(sk_sp<SkData>,
                                               std::optional<SkAlphaType>,
                                               void*) {
    const int dim = skia_rs_capture_android_placeholder_image_dim();
    SkBitmap b;
    b.allocN32Pixels(dim, dim);
    SkCanvas canvas(b);
    canvas.drawColor(SK_ColorMAGENTA);
    return b.asImage();
}

// ============================================================================
// 2. src/capture/SkCaptureCanvas.cpp
// ============================================================================

SkCaptureCanvas::SkCaptureCanvas(SkCanvas* canvas, SkCaptureManager* manager)
        : SkNWayCanvas(canvas->imageInfo().width(), canvas->imageInfo().height()) {
    fBaseCanvas = canvas;
    fManager = manager;
    this->addCanvas(canvas);
}

SkCaptureCanvas::~SkCaptureCanvas() = default;

void SkCaptureCanvas::pollCapturingStatus() {
    const bool shouldPoll = fManager->isCurrentlyCapturing();
    const CaptureAndroidCanvasPollAction action =
            skia_rs_capture_android_canvas_poll_status(&fCapturing, shouldPoll);
    if (action == CaptureAndroidCanvasPollAction_AttachRecording) {
        this->attachRecordingCanvas();
    } else if (action == CaptureAndroidCanvasPollAction_DetachRecording) {
        this->detachRecordingCanvas();
    }
}

sk_sp<SkPicture> SkCaptureCanvas::snapPicture() {
    if (!skia_rs_capture_android_canvas_snap_picture(&fCapturing)) {
        return nullptr;
    }
    this->detachRecordingCanvas();
    return fRecorder.finishRecordingAsPicture();
}

void SkCaptureCanvas::attachRecordingCanvas() {
    SkASSERT(this->fList.size() == 1);
    this->addCanvas(fRecorder.beginRecording(fBaseCanvas->imageInfo().width(),
                                             fBaseCanvas->imageInfo().height()));
}

void SkCaptureCanvas::detachRecordingCanvas() {
    SkASSERT(this->fList.size() == 2);
    this->removeCanvas(fRecorder.getRecordingCanvas());
}

sk_sp<SkSurface> SkCaptureCanvas::onNewSurface(const SkImageInfo& info,
                                               const SkSurfaceProps& props) {
    return fBaseCanvas->onNewSurface(info, props);
}

bool SkCaptureCanvas::onPeekPixels(SkPixmap* pixmap) {
    return fBaseCanvas->peekPixels(pixmap);
}

bool SkCaptureCanvas::onAccessTopLayerPixels(SkPixmap* pixmap) {
    return fBaseCanvas->onAccessTopLayerPixels(pixmap);
}

SkImageInfo SkCaptureCanvas::onImageInfo() const {
    return fBaseCanvas->imageInfo();
}

bool SkCaptureCanvas::onGetProps(SkSurfaceProps* props, bool top) const {
    return fBaseCanvas->onGetProps(props, top);
}

sk_sp<sktext::gpu::Slug> SkCaptureCanvas::onConvertGlyphRunListToSlug(
        const sktext::GlyphRunList& glyphRunList, const SkPaint& paint) {
    return fBaseCanvas->onConvertGlyphRunListToSlug(glyphRunList, paint);
}

void SkCaptureCanvas::willSave() {
    this->pollCapturingStatus();
    this->SkNWayCanvas::willSave();
}

SkCanvas::SaveLayerStrategy SkCaptureCanvas::getSaveLayerStrategy(const SaveLayerRec& rec) {
    this->pollCapturingStatus();
    return this->SkNWayCanvas::getSaveLayerStrategy(rec);
}

bool SkCaptureCanvas::onDoSaveBehind(const SkRect* bounds) {
    this->pollCapturingStatus();
    return this->SkNWayCanvas::onDoSaveBehind(bounds);
}

void SkCaptureCanvas::willRestore() {
    this->pollCapturingStatus();
    this->SkNWayCanvas::willRestore();
}

void SkCaptureCanvas::didConcat44(const SkM44& m) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::didConcat44(m);
}

void SkCaptureCanvas::didSetM44(const SkM44& matrix) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::didSetM44(matrix);
}

void SkCaptureCanvas::didTranslate(SkScalar x, SkScalar y) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::didTranslate(x, y);
}

void SkCaptureCanvas::didScale(SkScalar x, SkScalar y) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::didScale(x, y);
}

void SkCaptureCanvas::onClipRect(const SkRect& rect, SkClipOp op, ClipEdgeStyle edgeStyle) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onClipRect(rect, op, edgeStyle);
}

void SkCaptureCanvas::onClipRRect(const SkRRect& rrect, SkClipOp op, ClipEdgeStyle edgeStyle) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onClipRRect(rrect, op, edgeStyle);
}

void SkCaptureCanvas::onClipPath(const SkPath& path, SkClipOp op, ClipEdgeStyle edgeStyle) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onClipPath(path, op, edgeStyle);
}

void SkCaptureCanvas::onClipShader(sk_sp<SkShader> sh, SkClipOp op) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onClipShader(sh, op);
}

void SkCaptureCanvas::onClipRegion(const SkRegion& deviceRgn, SkClipOp op) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onClipRegion(deviceRgn, op);
}

void SkCaptureCanvas::onResetClip() {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onResetClip();
}

void SkCaptureCanvas::onDrawPaint(const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawPaint(paint);
}

void SkCaptureCanvas::onDrawBehind(const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawBehind(paint);
}

void SkCaptureCanvas::onDrawPoints(PointMode mode,
                                   size_t count,
                                   const SkPoint pts[],
                                   const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawPoints(mode, count, pts, paint);
}

void SkCaptureCanvas::onDrawRect(const SkRect& rect, const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawRect(rect, paint);
}

void SkCaptureCanvas::onDrawRegion(const SkRegion& region, const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawRegion(region, paint);
}

void SkCaptureCanvas::onDrawOval(const SkRect& rect, const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawOval(rect, paint);
}

void SkCaptureCanvas::onDrawArc(const SkRect& rect,
                                SkScalar startAngle,
                                SkScalar sweepAngle,
                                bool useCenter,
                                const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawArc(rect, startAngle, sweepAngle, useCenter, paint);
}

void SkCaptureCanvas::onDrawRRect(const SkRRect& rrect, const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawRRect(rrect, paint);
}

void SkCaptureCanvas::onDrawDRRect(const SkRRect& outer,
                                   const SkRRect& inner,
                                   const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawDRRect(outer, inner, paint);
}

void SkCaptureCanvas::onDrawPath(const SkPath& path, const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawPath(path, paint);
}

void SkCaptureCanvas::onDrawImage2(const SkImage* image,
                                   SkScalar left,
                                   SkScalar top,
                                   const SkSamplingOptions& sampling,
                                   const SkPaint* paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawImage2(image, left, top, sampling, paint);
    for (const auto& storage : as_IB(image)->getPixelStorages()) {
        if (storage) {
            SKIA_LOG_D("SkCaptureCanvas::onDrawImage2: StorageID=%u, ContentID=%u\n",
                       storage->getPixelStorageId(),
                       storage->getContentId());
        }
    }
}

void SkCaptureCanvas::onDrawImageRect2(const SkImage* image,
                                       const SkRect& src,
                                       const SkRect& dst,
                                       const SkSamplingOptions& sampling,
                                       const SkPaint* paint,
                                       SrcRectConstraint constraint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawImageRect2(image, src, dst, sampling, paint, constraint);
    for (const auto& storage : as_IB(image)->getPixelStorages()) {
        if (storage) {
            SKIA_LOG_D("SkCaptureCanvas::onDrawImageRect2: StorageID=%u, ContentID=%u\n",
                       storage->getPixelStorageId(),
                       storage->getContentId());
        }
    }
}

void SkCaptureCanvas::onDrawImageLattice2(const SkImage* image,
                                          const Lattice& lattice,
                                          const SkRect& dst,
                                          SkFilterMode filter,
                                          const SkPaint* paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawImageLattice2(image, lattice, dst, filter, paint);
    for (const auto& storage : as_IB(image)->getPixelStorages()) {
        if (storage) {
            SKIA_LOG_D("SkCaptureCanvas::onDrawImageLattice2: StorageID=%u, ContentID=%u\n",
                       storage->getPixelStorageId(),
                       storage->getContentId());
        }
    }
}

void SkCaptureCanvas::onDrawAtlas2(const SkImage* image,
                                   const SkRSXform xform[],
                                   const SkRect tex[],
                                   const SkColor colors[],
                                   int count,
                                   SkBlendMode bmode,
                                   const SkSamplingOptions& sampling,
                                   const SkRect* cull,
                                   const SkPaint* paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawAtlas2(
            image, xform, tex, colors, count, bmode, sampling, cull, paint);
    for (const auto& storage : as_IB(image)->getPixelStorages()) {
        if (storage) {
            SKIA_LOG_D("SkCaptureCanvas::onDrawAtlas2: StorageID=%u, ContentID=%u\n",
                       storage->getPixelStorageId(),
                       storage->getContentId());
        }
    }
}

void SkCaptureCanvas::onDrawMesh(const SkMesh& mesh,
                                 sk_sp<SkBlender> blender,
                                 const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawMesh(mesh, blender, paint);
}

void SkCaptureCanvas::onDrawGlyphRunList(const sktext::GlyphRunList& list, const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawGlyphRunList(list, paint);
}

void SkCaptureCanvas::onDrawTextBlob(const SkTextBlob* blob,
                                     SkScalar x,
                                     SkScalar y,
                                     const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawTextBlob(blob, x, y, paint);
}

void SkCaptureCanvas::onDrawSlug(const sktext::gpu::Slug* slug, const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawSlug(slug, paint);
}

void SkCaptureCanvas::onDrawPicture(const SkPicture* picture,
                                    const SkMatrix* matrix,
                                    const SkPaint* paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawPicture(picture, matrix, paint);
}

void SkCaptureCanvas::onDrawDrawable(SkDrawable* drawable, const SkMatrix* matrix) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawDrawable(drawable, matrix);
}

void SkCaptureCanvas::onDrawVerticesObject(const SkVertices* vertices,
                                           SkBlendMode bmode,
                                           const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawVerticesObject(vertices, bmode, paint);
}

void SkCaptureCanvas::onDrawPatch(const SkPoint cubics[12],
                                  const SkColor colors[4],
                                  const SkPoint texCoords[4],
                                  SkBlendMode bmode,
                                  const SkPaint& paint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawPatch(cubics, colors, texCoords, bmode, paint);
}

void SkCaptureCanvas::onDrawShadowRec(const SkPath& path, const SkDrawShadowRec& rec) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawShadowRec(path, rec);
}

void SkCaptureCanvas::onDrawAnnotation(const SkRect& rect, const char key[], SkData* data) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawAnnotation(rect, key, data);
}

void SkCaptureCanvas::onDrawEdgeAAQuad(const SkRect& rect,
                                       const SkPoint clip[4],
                                       QuadAAFlags aa,
                                       const SkColor4f& color,
                                       SkBlendMode mode) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawEdgeAAQuad(rect, clip, aa, color, mode);
}

void SkCaptureCanvas::onDrawEdgeAAImageSet2(const ImageSetEntry set[],
                                            int count,
                                            const SkPoint dstClips[],
                                            const SkMatrix preViewMatrices[],
                                            const SkSamplingOptions& sampling,
                                            const SkPaint* paint,
                                            SrcRectConstraint constraint) {
    this->pollCapturingStatus();
    this->SkNWayCanvas::onDrawEdgeAAImageSet2(
            set, count, dstClips, preViewMatrices, sampling, paint, constraint);
}

// ============================================================================
// 3. src/capture/SkCaptureManager.cpp
// ============================================================================

SkCaptureManager::SkCaptureManager() {}

SkCanvas* SkCaptureManager::makeCaptureCanvas(SkCanvas* canvas) {
    auto newCanvas = std::make_unique<SkCaptureCanvas>(canvas, this);
    auto rawCanvasPtr = newCanvas.get();
    fTrackedCanvases.emplace_back(std::move(newCanvas));
    return rawCanvasPtr;
}

void SkCaptureManager::deregisterCaptureCanvas(SkCanvas* canvas) {
    if (!canvas) {
        return;
    }
    for (int i = 0; i < fTrackedCanvases.size(); ++i) {
        if (fTrackedCanvases[i].get() != canvas) {
            continue;
        }
        if (fIsCurrentlyCapturing) {
            auto asset = this->snapAndIncrement(fTrackedCanvases[i].get());
            if (asset && asset->fPicture && fActiveCapture) {
                fActiveCapture->addAsset(asset->fPicture);
            }
        }
        fTrackedCanvases.removeShuffle(i);
        return;
    }
}

sk_sp<SkCaptureAsset> SkCaptureManager::snapAndIncrement(SkCaptureCanvas* canvas) {
    auto asset = sk_make_sp<SkCaptureAsset>();
    asset->fPicture = canvas->snapPicture();
    if (asset->fPicture) {
        if (SkSurface* surface = canvas->getBaseCanvasSurface()) {
            if (sk_sp<SkPixelStorage> storage = asSB(surface)->getPixelStorage()) {
                asset->fPixelStorageID = storage->getPixelStorageId();
                asset->fContentID = storage->incrementContentId();
            }
        }
    }
    return asset;
}

void SkCaptureManager::captureUninsertedDrawTasks() {
    for (auto& canvas : fTrackedCanvases) {
        if (canvas) {
            sk_sp<SkCaptureAsset> asset = this->snapAndIncrement(canvas.get());
            if (asset && asset->fPicture && fActiveCapture) {
                fActiveCapture->addAsset(asset->fPicture);
            }
        }
    }
}

void SkCaptureManager::toggleCapture(bool capturing) {
    const CaptureAndroidManagerToggleAction action =
            skia_rs_capture_android_manager_toggle(fIsCurrentlyCapturing, capturing);
    if (action == CaptureAndroidManagerToggleAction_StartCapture) {
        fActiveCapture = SkCapture::MakeEmpty();
    } else if (action == CaptureAndroidManagerToggleAction_StopCapture) {
        this->captureUninsertedDrawTasks();
        fLastCapture = std::move(fActiveCapture);
    }
    fIsCurrentlyCapturing = capturing;
}

sk_sp<SkCaptureAsset> SkCaptureManager::snapPicture(SkSurface* surface) {
    for (auto& canvas : fTrackedCanvases) {
        if (canvas && canvas->getBaseCanvasSurface() == surface) {
            return this->snapAndIncrement(canvas.get());
        }
    }
    return nullptr;
}

sk_sp<SkCapture> SkCaptureManager::getLastCapture() const {
    return fLastCapture;
}

skia_private::TArray<sk_sp<SkCaptureAsset>> SkCaptureManager::snapDrawTasksForStorageIDs(
        SkSpan<const uint32_t> storageIds) {
    skia_private::TArray<sk_sp<SkCaptureAsset>> snapped;
    if (!fIsCurrentlyCapturing || storageIds.empty() || fTrackedCanvases.empty()) {
        return snapped;
    }

    const size_t n = static_cast<size_t>(fTrackedCanvases.size());
    std::vector<uint8_t> hasStorage(n, 0);
    std::vector<uint32_t> candidateIds(n, 0);
    for (size_t i = 0; i < n; ++i) {
        auto& canvas = fTrackedCanvases[static_cast<int>(i)];
        if (!canvas) {
            continue;
        }
        SkSurface* surface = canvas->getBaseCanvasSurface();
        if (!surface) {
            continue;
        }
        auto storage = asSB(surface)->getPixelStorage();
        if (!storage) {
            continue;
        }
        hasStorage[i] = 1;
        candidateIds[i] = storage->getPixelStorageId();
    }

    std::vector<size_t> matchedIndices(n);
    const size_t matchCount = skia_rs_capture_android_manager_filter_storage_ids(
            fIsCurrentlyCapturing,
            reinterpret_cast<const bool*>(hasStorage.data()),
            candidateIds.data(),
            n,
            storageIds.data(),
            storageIds.size(),
            matchedIndices.data(),
            matchedIndices.size());

    for (size_t k = 0; k < matchCount; ++k) {
        auto asset = this->snapAndIncrement(fTrackedCanvases[static_cast<int>(matchedIndices[k])].get());
        if (asset && asset->fPicture) {
            snapped.push_back(std::move(asset));
        }
    }
    return snapped;
}

void SkCaptureManager::onInsertRecording(
        const skia_private::TArray<sk_sp<SkCaptureAsset>>& capturedPictures) {
    if (!fIsCurrentlyCapturing || !fActiveCapture) {
        return;
    }

    const size_t n = static_cast<size_t>(capturedPictures.size());
    std::vector<uint8_t> validFlags(n, 0);
    for (size_t i = 0; i < n; ++i) {
        const auto& asset = capturedPictures[static_cast<int>(i)];
        if (asset && asset->fPicture) {
            validFlags[i] = 1;
        }
    }

    const uint32_t baseCount = fActiveCapture->getMetadata().numAssets;
    std::vector<uint32_t> plannedIndices(n);
    const size_t taskCount = skia_rs_capture_android_manager_plan_insert_recording(
            baseCount,
            reinterpret_cast<const bool*>(validFlags.data()),
            n,
            plannedIndices.data(),
            plannedIndices.size());

    for (size_t i = 0; i < n; ++i) {
        if (validFlags[i]) {
            fActiveCapture->addAsset(capturedPictures[static_cast<int>(i)]->fPicture);
        }
    }

    skia_private::TArray<SkCapture::DrawTask> drawTasks;
    for (size_t k = 0; k < taskCount; ++k) {
        drawTasks.push_back({plannedIndices[k]});
    }

    SkCapture::RecordingCapture rec = {std::move(drawTasks)};
    fActiveCapture->addRecordingCapture(std::move(rec));
}

// ============================================================================
// 4. src/android/SkAndroidFrameworkTraceUtils.cpp
// ============================================================================

std::atomic<bool> SkAndroidFrameworkTraceUtils::gEnableDetailedTracing = false;
std::atomic<bool> SkAndroidFrameworkTraceUtils::gUsePerfettoTrackEvents = false;

#ifdef SK_ANDROID_FRAMEWORK_USE_PERFETTO
#ifdef __ANDROID__
PERFETTO_TRACK_EVENT_STATIC_STORAGE();
#endif  // __ANDROID__

void SkAndroidFrameworkTraceUtils::InitPerfetto() {
#ifdef __ANDROID__
    if (skia_rs_capture_android_trace_should_init_perfetto(true, false, true)) {
        static SkMutex initMutex;
        SkAutoMutexExclusive lock(initMutex);

        ::perfetto::TracingInitArgs perfettoArgs;
        perfettoArgs.backends |= perfetto::kSystemBackend;
        ::perfetto::Tracing::Initialize(perfettoArgs);
        ::skia::TrackEvent::Register();
    }
#endif  // __ANDROID__
}
#endif  // SK_ANDROID_FRAMEWORK_USE_PERFETTO

// ============================================================================
// 5. src/android/SkAndroidFrameworkUtils.cpp
// ============================================================================

#if defined(SK_GANESH)
bool SkAndroidFrameworkUtils::clipWithStencil(SkCanvas* canvas) {
    return canvas->rootDevice()->android_utils_clipWithStencil();
}
#endif

void SkAndroidFrameworkUtils::SafetyNetLog(const char* bugNumber) {
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    android_errorWriteLog(skia_rs_capture_android_safetynet_log_tag(), bugNumber);
#else
    (void)bugNumber;
    (void)skia_rs_capture_android_safetynet_log_tag();
#endif
}

int SkAndroidFrameworkUtils::SaveBehind(SkCanvas* canvas, const SkRect* subset) {
    return canvas->only_axis_aligned_saveBehind(subset);
}

void SkAndroidFrameworkUtils::ResetClip(SkCanvas* canvas) {
    canvas->internal_private_resetClip();
}

SkCanvas* SkAndroidFrameworkUtils::getBaseWrappedCanvas(SkCanvas* canvas) {
    auto nextProxy = +[](void* rawCanvas) -> void* {
        SkCanvas* c = static_cast<SkCanvas*>(rawCanvas);
        if (!c) {
            return nullptr;
        }
        SkPaintFilterCanvas* pfc = c->internal_private_asPaintFilterCanvas();
        return pfc ? static_cast<void*>(pfc->proxy()) : nullptr;
    };
    return static_cast<SkCanvas*>(skia_rs_capture_android_unwrap_canvas(
            static_cast<void*>(canvas), nextProxy));
}

bool SkAndroidFrameworkUtils::ShaderAsALinearGradient(SkShader* shader,
                                                      LinearGradientInfo* info) {
    SkASSERT(shader);
    std::optional<SkShaderBase::GradientInfo> baseInfo;
    if (info) {
        baseInfo.emplace();
        baseInfo->fColorCount = info->fColorCount;
        baseInfo->fColors = info->fColors;
        baseInfo->fColorOffsets = info->fColorOffsets;
    }
    const SkShaderBase::GradientType gt =
            as_SB(shader)->asGradient(SkOptAddressOrNull(baseInfo));
    const bool premulInterp = baseInfo.has_value() ? baseInfo->fPremulInterp : false;
    uint32_t legacyFlags = 0;
    if (!skia_rs_capture_android_shader_linear_gradient_flags(
                capture_android_bridge_gradient_type_to_raw(gt), premulInterp, &legacyFlags)) {
        return false;
    }
    if (info) {
        info->fColorCount = baseInfo->fColorCount;
        info->fPoints[0] = baseInfo->fPoint[0];
        info->fPoints[1] = baseInfo->fPoint[1];
        info->fTileMode = baseInfo->fTileMode;
        info->fGradientFlags = legacyFlags;
    }
    return true;
}

// ============================================================================
// 6. src/android/SkAnimatedImage.cpp
// ============================================================================

sk_sp<SkAnimatedImage> SkAnimatedImage::Make(std::unique_ptr<SkAndroidCodec> codec,
                                             const SkImageInfo& requestedInfo,
                                             SkIRect cropRect,
                                             sk_sp<SkPicture> postProcess) {
    if (!skia_rs_capture_android_anim_validate_make(codec != nullptr,
                                                    requestedInfo.width(),
                                                    requestedInfo.height(),
                                                    capture_android_bridge_to_irect(cropRect))) {
        return nullptr;
    }

    auto image = sk_sp<SkAnimatedImage>(new SkAnimatedImage(
            std::move(codec), requestedInfo, cropRect, std::move(postProcess)));
    if (!image->fDisplayFrame.fBitmap.getPixels()) {
        return nullptr;
    }
    return image;
}

sk_sp<SkAnimatedImage> SkAnimatedImage::Make(std::unique_ptr<SkAndroidCodec> codec) {
    if (!codec) {
        return nullptr;
    }

    auto decodeInfo = codec->getInfo();
    const auto origin = codec->codec()->getOrigin();
    int32_t outW = 0;
    int32_t outH = 0;
    CaptureAndroidIRect outCrop{};
    skia_rs_capture_android_anim_default_dims(decodeInfo.width(),
                                              decodeInfo.height(),
                                              static_cast<int32_t>(origin),
                                              &outW,
                                              &outH,
                                              &outCrop);
    decodeInfo = decodeInfo.makeWH(outW, outH);
    return Make(std::move(codec),
                decodeInfo,
                capture_android_bridge_from_irect(outCrop),
                nullptr);
}

SkAnimatedImage::SkAnimatedImage(std::unique_ptr<SkAndroidCodec> codec,
                                 const SkImageInfo& requestedInfo,
                                 SkIRect cropRect,
                                 sk_sp<SkPicture> postProcess)
        : fCodec(std::move(codec))
        , fDecodeInfo(requestedInfo)
        , fCropRect(cropRect)
        , fPostProcess(std::move(postProcess))
        , fFrameCount(fCodec->codec()->getFrameCount())
        , fSampleSize(1)
        , fFinished(false)
        , fCurrentFrameDuration(0)
        , fRepetitionCount(fCodec->codec()->getRepetitionCount())
        , fRepetitionsCompleted(0) {
    const auto origin = fCodec->codec()->getOrigin();
    const CaptureAndroidPreSampleSetup setup = skia_rs_capture_android_anim_pre_sample_setup(
            requestedInfo.width(), requestedInfo.height(), static_cast<int32_t>(origin));

    if (setup.swap_decode_info_wh) {
        fDecodeInfo = SkPixmapUtils::SwapWidthHeight(fDecodeInfo);
    }

    SkISize decodeSize = SkISize::Make(setup.pre_rotation_width, setup.pre_rotation_height);
    fSampleSize = fCodec->computeSampleSize(&decodeSize);
    fDecodeInfo = fDecodeInfo.makeDimensions(decodeSize);

    if (!fDecodingFrame.fBitmap.tryAllocPixels(fDecodeInfo)) {
        return;
    }

    const CaptureAndroidMatrix finalMat = skia_rs_capture_android_anim_finalize_matrix(
            setup.origin_matrix,
            setup.pre_rotation_width,
            setup.pre_rotation_height,
            fDecodeInfo.width(),
            fDecodeInfo.height(),
            capture_android_bridge_to_irect(fCropRect));
    fMatrix = capture_android_bridge_from_matrix(finalMat);

    this->decodeNextFrame();
}

SkAnimatedImage::~SkAnimatedImage() {}

SkRect SkAnimatedImage::onGetBounds() {
    return capture_android_bridge_from_rect(
            skia_rs_capture_android_anim_compute_bounds(
                    capture_android_bridge_to_irect(fCropRect)));
}

SkAnimatedImage::Frame::Frame()
        : fIndex(SkCodec::kNoFrame)
        , fDisposalMethod(SkCodecAnimation::DisposalMethod::kKeep) {}

bool SkAnimatedImage::Frame::init(const SkImageInfo& info, OnInit onInit) {
    const bool hasPixels = fBitmap.getPixels() != nullptr;
    const bool unique = hasPixels && fBitmap.pixelRef()->unique();
    const CaptureAndroidFrameOnInit mode = (onInit == OnInit::kRestoreIfNecessary)
                                                   ? CaptureAndroidFrameOnInit_RestoreIfNecessary
                                                   : CaptureAndroidFrameOnInit_NoRestore;
    const CaptureAndroidFrameInitAction action =
            skia_rs_capture_android_anim_plan_frame_init(hasPixels, unique, mode);
    switch (action) {
        case CaptureAndroidFrameInitAction_ReuseSetAlphaType:
            SkAssertResult(fBitmap.setAlphaType(info.alphaType()));
            return true;
        case CaptureAndroidFrameInitAction_AllocCopyAndSwap: {
            SkBitmap tmp;
            if (!tmp.tryAllocPixels(info)) {
                return false;
            }
            memcpy(tmp.getPixels(), fBitmap.getPixels(), fBitmap.computeByteSize());
            using std::swap;
            swap(tmp, fBitmap);
            return true;
        }
        case CaptureAndroidFrameInitAction_AllocFresh:
        default:
            return fBitmap.tryAllocPixels(info);
    }
}

bool SkAnimatedImage::Frame::copyTo(Frame* dst) const {
    if (!dst->init(fBitmap.info(), OnInit::kNoRestore)) {
        return false;
    }

    memcpy(dst->fBitmap.getPixels(), fBitmap.getPixels(), fBitmap.computeByteSize());
    dst->fIndex = fIndex;
    dst->fDisposalMethod = fDisposalMethod;
    return true;
}

void SkAnimatedImage::reset() {
    CaptureAndroidAnimState st{
            fFrameCount,
            fRepetitionCount,
            fRepetitionsCompleted,
            fFinished,
            fCurrentFrameDuration,
            fDisplayFrame.fIndex,
            static_cast<int32_t>(fDisplayFrame.fDisposalMethod),
            fDecodingFrame.fIndex,
            static_cast<int32_t>(fDecodingFrame.fDisposalMethod),
            fRestoreFrame.fIndex,
            static_cast<int32_t>(fRestoreFrame.fDisposalMethod),
    };
    const bool shouldDecode = skia_rs_capture_android_anim_reset(&st);
    fFinished = st.finished;
    fRepetitionsCompleted = st.repetitions_completed;
    fDisplayFrame.fIndex = st.display_index;
    if (shouldDecode) {
        this->decodeNextFrame();
    }
}

int SkAnimatedImage::computeNextFrame(int current, bool* animationEnded) {
    SkASSERT(animationEnded != nullptr);
    CaptureAndroidAnimState st{
            fFrameCount,
            fRepetitionCount,
            fRepetitionsCompleted,
            fFinished,
            fCurrentFrameDuration,
            fDisplayFrame.fIndex,
            static_cast<int32_t>(fDisplayFrame.fDisposalMethod),
            fDecodingFrame.fIndex,
            static_cast<int32_t>(fDecodingFrame.fDisposalMethod),
            fRestoreFrame.fIndex,
            static_cast<int32_t>(fRestoreFrame.fDisposalMethod),
    };
    const int frameToDecode =
            skia_rs_capture_android_anim_compute_next_frame(&st, current, animationEnded);
    fRepetitionsCompleted = st.repetitions_completed;
    return frameToDecode;
}

double SkAnimatedImage::finish() {
    CaptureAndroidAnimState st{
            fFrameCount,
            fRepetitionCount,
            fRepetitionsCompleted,
            fFinished,
            fCurrentFrameDuration,
            fDisplayFrame.fIndex,
            static_cast<int32_t>(fDisplayFrame.fDisposalMethod),
            fDecodingFrame.fIndex,
            static_cast<int32_t>(fDecodingFrame.fDisposalMethod),
            fRestoreFrame.fIndex,
            static_cast<int32_t>(fRestoreFrame.fDisposalMethod),
    };
    const int res = skia_rs_capture_android_anim_finish(&st);
    fFinished = st.finished;
    fCurrentFrameDuration = st.current_frame_duration;
    return res;
}

int SkAnimatedImage::decodeNextFrame() {
    auto snapshotState = [this]() -> CaptureAndroidAnimState {
        return CaptureAndroidAnimState{
                fFrameCount,
                fRepetitionCount,
                fRepetitionsCompleted,
                fFinished,
                fCurrentFrameDuration,
                fDisplayFrame.fIndex,
                static_cast<int32_t>(fDisplayFrame.fDisposalMethod),
                fDecodingFrame.fIndex,
                static_cast<int32_t>(fDecodingFrame.fDisposalMethod),
                fRestoreFrame.fIndex,
                static_cast<int32_t>(fRestoreFrame.fDisposalMethod),
        };
    };

    CaptureAndroidAnimState st = snapshotState();
    int32_t frameToDecode = 0;
    bool animationEnded = false;
    if (!skia_rs_capture_android_anim_begin_decode(&st, &frameToDecode, &animationEnded)) {
        return kFinished;
    }
    fRepetitionsCompleted = st.repetitions_completed;

    SkCodec::FrameInfo frameInfo;
    const bool frameInfoFound = fCodec->codec()->getFrameInfo(frameToDecode, &frameInfo);
    CaptureAndroidCodecFrameInfo ffiInfo{};
    if (frameInfoFound) {
        if (!frameInfo.fFullyReceived) {
            SkCodecPrintf("Frame %i not fully received\n", frameToDecode);
        }
        ffiInfo.required_frame = frameInfo.fRequiredFrame;
        ffiInfo.duration = frameInfo.fDuration;
        ffiInfo.fully_received = frameInfo.fFullyReceived;
        ffiInfo.is_opaque_alpha = (frameInfo.fAlphaType == kOpaque_SkAlphaType);
        ffiInfo.disposal = static_cast<int32_t>(frameInfo.fDisposalMethod);
    } else if (frameToDecode != 0) {
        SkCodecPrintf("Error getting frameInfo for frame %i\n", frameToDecode);
    }

    const bool codecIsOpaque = (fCodec->getInfo().alphaType() == kOpaque_SkAlphaType);
    const CaptureAndroidDecodeStepPlan plan = skia_rs_capture_android_anim_plan_decode(
            &st, frameToDecode, animationEnded, frameInfoFound, ffiInfo, codecIsOpaque);

    fFinished = st.finished;
    fCurrentFrameDuration = st.current_frame_duration;

    using std::swap;
    switch (plan.outcome) {
        case CaptureAndroidDecodePlanOutcome_FinishError:
        case CaptureAndroidDecodePlanOutcome_CacheHitDisplay:
            return plan.return_duration;
        case CaptureAndroidDecodePlanOutcome_CacheHitSwapRestore:
            swap(fDisplayFrame, fRestoreFrame);
            return plan.return_duration;
        case CaptureAndroidDecodePlanOutcome_CacheHitSwapDecoding:
            swap(fDisplayFrame, fDecodingFrame);
            return plan.return_duration;
        case CaptureAndroidDecodePlanOutcome_NeedDecode:
            break;
    }

    switch (plan.prep_op) {
        case CaptureAndroidFramePrepOp_SwapDecodingRestore:
            swap(fDecodingFrame, fRestoreFrame);
            break;
        case CaptureAndroidFramePrepOp_CopyDecodingToRestoreIgnoreFailure:
            fDecodingFrame.copyTo(&fRestoreFrame);
            break;
        case CaptureAndroidFramePrepOp_CopyDisplayToDecoding:
            if (!fDisplayFrame.copyTo(&fDecodingFrame)) {
                SkCodecPrintf("Failed to allocate pixels for frame\n");
                return this->finish();
            }
            break;
        case CaptureAndroidFramePrepOp_CopyRestoreToDecoding:
            if (!fRestoreFrame.copyTo(&fDecodingFrame)) {
                SkCodecPrintf("Failed to restore frame\n");
                return this->finish();
            }
            break;
        case CaptureAndroidFramePrepOp_None:
        default:
            break;
    }

    SkAndroidCodec::AndroidOptions options;
    options.fSampleSize = fSampleSize;
    options.fFrameIndex = frameToDecode;
    options.fPriorFrame = plan.prior_frame;

    const auto alphaType = plan.use_opaque_alpha ? kOpaque_SkAlphaType : kPremul_SkAlphaType;
    const auto info = fDecodeInfo.makeAlphaType(alphaType);
    SkBitmap* dst = &fDecodingFrame.fBitmap;
    if (!fDecodingFrame.init(info, Frame::OnInit::kRestoreIfNecessary)) {
        return this->finish();
    }

    const auto result =
            fCodec->getAndroidPixels(dst->info(), dst->getPixels(), dst->rowBytes(), &options);
    if (result != SkCodec::kSuccess) {
        SkCodecPrintf("%s, frame %i of %i\n",
                      SkCodec::ResultToString(result),
                      frameToDecode,
                      fFrameCount);
        return this->finish();
    }

    fDecodingFrame.fIndex = frameToDecode;
    fDecodingFrame.fDisposalMethod =
            static_cast<SkCodecAnimation::DisposalMethod>(plan.disposal);
    swap(fDecodingFrame, fDisplayFrame);
    fDisplayFrame.fBitmap.notifyPixelsChanged();

    bool hasHeifDuration = false;
    int32_t heifDuration = 0;
    if (!plan.animation_ended && fCodec->getEncodedFormat() == SkEncodedImageFormat::kHEIF) {
        if (fCodec->codec()->getFrameInfo(frameToDecode, &frameInfo)) {
            hasHeifDuration = true;
            heifDuration = frameInfo.fDuration;
        } else {
            SkCodecPrintf("Failed to getFrameInfo on second attempt (HEIF)");
        }
    }

    CaptureAndroidAnimState postState = snapshotState();
    // Restore pre-swap slot metadata so Rust completes the exact same transition cleanly.
    postState.display_index = fDecodingFrame.fIndex;
    postState.display_disposal = static_cast<int32_t>(fDecodingFrame.fDisposalMethod);
    const int duration = skia_rs_capture_android_anim_complete_decode(&postState,
                                                                      true,
                                                                      frameToDecode,
                                                                      plan.disposal,
                                                                      plan.animation_ended,
                                                                      hasHeifDuration,
                                                                      heifDuration);
    fFinished = postState.finished;
    fCurrentFrameDuration = postState.current_frame_duration;
    return duration;
}

void SkAnimatedImage::onDraw(SkCanvas* canvas) {
    auto image = this->getCurrentFrameSimple();
    const CaptureAndroidDrawPlan plan = skia_rs_capture_android_anim_draw_plan(
            capture_android_bridge_to_matrix(fMatrix),
            fPostProcess != nullptr,
            capture_android_bridge_to_irect(fCropRect),
            fDecodeInfo.width(),
            fDecodeInfo.height());

    if (plan.simple) {
        canvas->drawImage(image, 0, 0, SkSamplingOptions(fFilterMode), nullptr);
        return;
    }

    const SkRect bounds = this->getBounds();
    if (plan.use_save_layer) {
        canvas->saveLayer(&bounds, nullptr);
    }
    canvas->clipRect(bounds);
    {
        SkAutoCanvasRestore acr(canvas, plan.use_post_process);
        canvas->concat(fMatrix);
        canvas->drawImage(image, 0, 0, SkSamplingOptions(fFilterMode), nullptr);
    }
    if (plan.use_post_process) {
        canvas->drawPicture(fPostProcess);
        canvas->restore();
    }
}

void SkAnimatedImage::setRepetitionCount(int newCount) {
    fRepetitionCount = newCount;
}

sk_sp<SkImage> SkAnimatedImage::getCurrentFrameSimple() {
    const SkCopyPixelsMode mode = capture_android_bridge_copy_pixels_mode(
            skia_rs_capture_android_raster_no_copy_mode());
    return SkImage_Raster::MakeFromBitmap(fDisplayFrame.fBitmap, mode);
}

sk_sp<SkImage> SkAnimatedImage::getCurrentFrame() {
    const CaptureAndroidDrawPlan plan = skia_rs_capture_android_anim_draw_plan(
            capture_android_bridge_to_matrix(fMatrix),
            fPostProcess != nullptr,
            capture_android_bridge_to_irect(fCropRect),
            fDecodeInfo.width(),
            fDecodeInfo.height());
    if (plan.simple) {
        return this->getCurrentFrameSimple();
    }

    auto imageInfo = fDisplayFrame.fBitmap.info().makeWH(plan.snapshot_width, plan.snapshot_height);
    if (plan.force_premul_for_snapshot) {
        imageInfo = imageInfo.makeAlphaType(kPremul_SkAlphaType);
    }

    SkBitmap dst;
    if (!dst.tryAllocPixels(imageInfo)) {
        return nullptr;
    }

    SkCanvas canvas(dst);
    this->draw(&canvas);
    dst.setImmutable();
    const SkCopyPixelsMode mode = capture_android_bridge_copy_pixels_mode(
            skia_rs_capture_android_raster_no_copy_mode());
    return SkImage_Raster::MakeFromBitmap(dst, mode);
}

void SkAnimatedImage::setFilterMode(SkFilterMode filterMode) {
    fFilterMode = filterMode;
}

// ============================================================================
// 7. src/image/SkImage_AndroidFactories.cpp
// ============================================================================

namespace SkImages {

sk_sp<SkImage> RasterFromBitmapNoCopy(const SkBitmap& bm) {
    const SkCopyPixelsMode mode = capture_android_bridge_copy_pixels_mode(
            skia_rs_capture_android_raster_no_copy_mode());
    return SkImage_Raster::MakeFromBitmap(bm, mode);
}

}  // namespace SkImages
