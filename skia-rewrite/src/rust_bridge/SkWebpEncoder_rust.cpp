/*
 * Thin C++ bridge for `src/encode/SkWebpEncoderImpl.cpp` (P5.5.6 direct-C libwebp in `skia-rs-ffi`).
 */

#include "include/encode/SkWebpEncoder.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/encode/SkEncoder.h"
#include "include/encode/SkICC.h"
#include "include/private/SkTemplates.h"
#include "src/image/SkImage_Base.h"
#include "src/rust_bridge/gen/skia_rs_codec_webp.h"

#include <cstddef>
#include <cstdint>

class GrDirectContext;
class SkImage;

namespace {

#ifdef SK_WEBP_ENCODER_USE_DEFAULT_METHOD
constexpr bool kUseDefaultMethodMacro = true;
#else
constexpr bool kUseDefaultMethodMacro = false;
#endif

bool wstream_write_cb(void* ctx, const uint8_t* data, size_t len) {
    return static_cast<SkWStream*>(ctx)->write(data, len);
}

bool prepare_pixmap(const SkPixmap& pixmap,
                    const SkWebpEncoder::Options& opts,
                    SkBitmap* tmpBm,
                    const SkPixmap** outSrc) {
    if (skia_rs_webp_encoder_needs_read_pixels(pixmap.width(),
                                               pixmap.height(),
                                               static_cast<int32_t>(pixmap.colorType()),
                                               static_cast<int32_t>(pixmap.alphaType()),
                                               pixmap.addr() != nullptr,
                                               pixmap.rowBytes(),
                                               static_cast<int32_t>(opts.fCompression),
                                               opts.fQuality,
                                               opts.fMethod,
                                               kUseDefaultMethodMacro)) {
        auto info = pixmap.info()
                            .makeColorType(kRGBA_8888_SkColorType)
                            .makeAlphaType(kUnpremul_SkAlphaType);
        if (!tmpBm->tryAllocPixels(info) ||
            !pixmap.readPixels(tmpBm->info(), tmpBm->getPixels(), tmpBm->rowBytes())) {
            return false;
        }
        *outSrc = &tmpBm->pixmap();
    } else {
        *outSrc = &pixmap;
    }
    return true;
}

}  // namespace

namespace SkWebpEncoder {

bool Encode(SkWStream* stream, const SkPixmap& pixmap, const Options& opts) {
    if (!stream) {
        return false;
    }
    SkBitmap tmpBm;
    const SkPixmap* src = nullptr;
    if (!prepare_pixmap(pixmap, opts, &tmpBm, &src)) {
        return false;
    }
    sk_sp<SkData> icc = SkWriteICCProfile(pixmap.colorSpace(), opts.fHdrMetadata);
    return skia_rs_webp_encode_image(src->width(),
                                     src->height(),
                                     static_cast<int32_t>(src->colorType()),
                                     static_cast<int32_t>(src->alphaType()),
                                     static_cast<const uint8_t*>(src->addr()),
                                     src->computeByteSize(),
                                     src->rowBytes(),
                                     static_cast<int32_t>(opts.fCompression),
                                     opts.fQuality,
                                     opts.fMethod,
                                     kUseDefaultMethodMacro,
                                     icc ? icc->bytes() : nullptr,
                                     icc ? icc->size() : 0,
                                     wstream_write_cb,
                                     stream);
}

sk_sp<SkData> Encode(const SkPixmap& pixmap, const Options& opts) {
    SkDynamicMemoryWStream stream;
    return Encode(&stream, pixmap, opts) ? stream.detachAsData() : nullptr;
}

bool EncodeAnimated(SkWStream* stream, SkSpan<const SkEncoder::Frame> frames, const Options& opts) {
    if (!stream || frames.empty()) {
        return false;
    }
    SkAutoTCallVProc<SkiaRsWebpAnimEncoder, skia_rs_webp_anim_encoder_free> enc(
            skia_rs_webp_anim_encoder_new(
                    frames.front().pixmap.width(), frames.front().pixmap.height()));
    if (!enc) {
        return false;
    }
    for (const auto& frame : frames) {
        SkBitmap tmpBm;
        const SkPixmap* src = nullptr;
        if (!prepare_pixmap(frame.pixmap, opts, &tmpBm, &src)) {
            return false;
        }
        if (!skia_rs_webp_anim_encoder_add_frame(enc.get(),
                                                 src->width(),
                                                 src->height(),
                                                 static_cast<int32_t>(src->colorType()),
                                                 static_cast<int32_t>(src->alphaType()),
                                                 static_cast<const uint8_t*>(src->addr()),
                                                 src->computeByteSize(),
                                                 src->rowBytes(),
                                                 frame.duration,
                                                 static_cast<int32_t>(opts.fCompression),
                                                 opts.fQuality,
                                                 opts.fMethod,
                                                 kUseDefaultMethodMacro)) {
            return false;
        }
    }
    return skia_rs_webp_anim_encoder_finish(enc.get(), wstream_write_cb, stream);
}

sk_sp<SkData> Encode(GrDirectContext* ctx, const SkImage* img, const Options& options) {
    if (!img) {
        return nullptr;
    }
    SkBitmap bm;
    if (!as_IB(img)->getROPixels(ctx, &bm)) {
        return nullptr;
    }
    return Encode(bm.pixmap(), options);
}

}  // namespace SkWebpEncoder
