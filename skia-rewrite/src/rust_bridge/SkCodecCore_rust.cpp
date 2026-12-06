/*
 * Thin C++ bridge for `SkCodec`, `SkEncodedInfo`, `SkPixmapUtils`,
 * `SkCodecImageGenerator`, `SkImageGenerator_FromEncoded`, and `SkEncoder`.
 */

#include "include/codec/SkCodec.h"
#include "include/codec/SkCodecAnimation.h"
#include "include/codec/SkEncodedOrigin.h"
#include "include/codec/SkPixmapUtils.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkGraphics.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageGenerator.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkStream.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTypes.h"
#include "include/encode/SkEncoder.h"
#include "include/private/SkAssert.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkTemplates.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecImageGenerator.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkFrameHolder.h"
#include "src/codec/SkPixmapUtilsPriv.h"
#include "src/codec/SkSampler.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkNoDestructor.h"
#include "src/core/SkStreamPriv.h"
#include "src/image/SkImageGeneratorPriv.h"
#include "src/rust_bridge/gen/skia_rs_codec_core.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

#if !defined(SK_DISABLE_LEGACY_INIT_DECODERS)
#include "include/private/SkOnce.h"
#if defined(SK_CODEC_DECODES_AVIF)
#include "include/codec/SkAvifDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_BMP_WITH_RUST)
#include "include/codec/SkBmpRustDecoder.h"
#elif defined(SK_CODEC_DECODES_BMP)
#include "include/codec/SkBmpDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_GIF) || defined(SK_HAS_WUFFS_LIBRARY)
#include "include/codec/SkGifDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_ICO_WITH_RUST)
#include "experimental/rust_ico/decoder/SkIcoRustDecoder.h"
#elif defined(SK_CODEC_DECODES_ICO)
#include "include/codec/SkIcoDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_JPEG_WITH_RUST)
#include "experimental/rust_jpeg/decoder/SkJpegRustDecoder.h"
#elif defined(SK_CODEC_DECODES_JPEG)
#include "include/codec/SkJpegDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_JPEGXL)
#include "include/codec/SkJpegxlDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_PNG_WITH_LIBPNG)
#include "include/codec/SkPngDecoder.h"
#elif defined(SK_CODEC_DECODES_PNG_WITH_RUST)
#include "include/codec/SkPngRustDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_RAW)
#include "include/codec/SkRawDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_WBMP)
#include "include/codec/SkWbmpDecoder.h"
#endif
#if defined(SK_CODEC_DECODES_WEBP)
#include "include/codec/SkWebpDecoder.h"
#endif
#endif  // !defined(SK_DISABLE_LEGACY_INIT_DECODERS)

namespace {

#ifdef SK_PMCOLOR_IS_RGBA
constexpr bool kPmColorIsRgba = true;
#else
constexpr bool kPmColorIsRgba = false;
#endif
#ifndef SKIA_RS_U_kPmColorIsBgra
#define SKIA_RS_U_kPmColorIsBgra
#ifdef SK_PMCOLOR_IS_BGRA
constexpr bool kPmColorIsBgra = true;
#else
constexpr bool kPmColorIsBgra = false;
#endif
#endif

#ifndef SKIA_RS_U_ISize_anonymous_to_rs_size_SkISize_affc43
#define SKIA_RS_U_ISize_anonymous_to_rs_size_SkISize_affc43
inline ISize to_rs_size(SkISize s) { return {s.fWidth, s.fHeight}; }
#endif
#ifndef SKIA_RS_U_IRect_anonymous_to_rs_rect_SkIRect_4dfad9
#define SKIA_RS_U_IRect_anonymous_to_rs_rect_SkIRect_4dfad9
inline IRect to_rs_rect(SkIRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_rs_rect_IRect_72b453
#define SKIA_RS_U_SkIRect_anonymous_from_rs_rect_IRect_72b453
inline SkIRect from_rs_rect(IRect r) { return SkIRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
#endif

#ifndef SKIA_RS_U_const_IRect_anonymous_opt_rs_rect_const_SkIRect__0f7d3d
#define SKIA_RS_U_const_IRect_anonymous_opt_rs_rect_const_SkIRect__0f7d3d
inline const IRect* opt_rs_rect(const SkIRect* r, IRect* storage) {
    if (!r) {
        return nullptr;
    }
    *storage = to_rs_rect(*r);
    return storage;
}
#endif

const SkFrame* get_frame(const SkFrameHolder* fh, int idx) { return fh ? fh->getFrame(idx) : nullptr; }

bool dst_has_prior_frame(const SkCodec::Options& opts, const SkFrameHolder* fh) {
    if (opts.fPriorFrame != SkCodec::kNoFrame) {
        return true;
    }
    const SkFrame* frame = get_frame(fh, opts.fFrameIndex);
    return frame && frame->getRequiredFrame() != SkCodec::kNoFrame;
}

FrameSummary make_frame_summary(const SkFrame* f, bool readReq) {
    return {f->frameId(),
            static_cast<int32_t>(f->reportedAlpha()),
            f->hasAlpha(),
            readReq ? f->getRequiredFrame() : SkCodec::kNoFrame,
            static_cast<int32_t>(f->getDisposalMethod()),
            static_cast<int32_t>(f->getBlend()),
            to_rs_rect(f->frameRect())};
}

FrameSummary frame_holder_get_frame_cb(const void* ctx, int32_t id) {
    return make_frame_summary(static_cast<const SkFrameHolder*>(ctx)->getFrame(id), true);
}

bool draw_orientation(const SkPixmap& dst, const SkPixmap& src, SkEncodedOrigin origin) {
    auto surf = SkSurfaces::WrapPixels(dst.info(), dst.writable_addr(), dst.rowBytes());
    if (!surf) {
        return false;
    }
    SkBitmap bm;
    bm.installPixels(src);
    SkPaint p;
    p.setBlendMode(SkBlendMode::kSrc);
    surf->getCanvas()->concat(SkEncodedOriginToMatrix(origin, dst.width(), dst.height()));
    surf->getCanvas()->drawImage(SkImages::RasterFromBitmap(bm), 0, 0, SkSamplingOptions(), &p);
    return true;
}

SkImageInfo adjust_info(SkCodec* codec, std::optional<SkAlphaType> at) {
    SkASSERT(at != kOpaque_SkAlphaType);
    SkImageInfo info = codec->getInfo();
    GeneratorInfoAdjust adj = skia_rs_codec_adjust_generator_info(
            info.width(),
            info.height(),
            static_cast<int32_t>(info.alphaType()),
            static_cast<int32_t>(codec->getOrigin()),
            at.has_value(),
            at.has_value() ? static_cast<int32_t>(*at) : 0);
    return info.makeWH(adj.width, adj.height)
            .makeAlphaType(static_cast<SkAlphaType>(adj.alpha_type));
}

}  // namespace

// ============================================================================
// SkEncodedInfo
// ============================================================================

SkImageInfo SkEncodedInfo::makeImageInfo() const {
    int32_t ct = static_cast<int32_t>(kN32_SkColorType);
    int32_t at = static_cast<int32_t>(kUnpremul_SkAlphaType);
    skia_rs_encoded_info_make_image_info_types(
            static_cast<int32_t>(fColor), static_cast<int32_t>(fAlpha), kPmColorIsBgra, &ct, &at);
    auto cs = fColorProfile ? fColorProfile->getExactColorSpace() : SkColorSpace::MakeSRGB();
    return SkImageInfo::Make(fWidth,
                             fHeight,
                             static_cast<SkColorType>(ct),
                             static_cast<SkAlphaType>(at),
                             cs ? std::move(cs) : SkColorSpace::MakeSRGB());
}

SkEncodedInfo SkEncodedInfo::Make(int w, int h, Color c, Alpha a, int bpc) {
    return Make(w, h, c, a, bpc, nullptr);
}

SkEncodedInfo SkEncodedInfo::Make(
        int w, int h, Color c, Alpha a, int bpc, std::unique_ptr<SkCodecs::ColorProfile> p) {
    return Make(w, h, c, a, bpc, std::move(p), bpc);
}

SkEncodedInfo SkEncodedInfo::Make(int w,
                                  int h,
                                  Color c,
                                  Alpha a,
                                  int bpc,
                                  std::unique_ptr<SkCodecs::ColorProfile> p,
                                  int depth) {
    return Make(w, h, c, a, bpc, depth, std::move(p), skhdr::Metadata::MakeEmpty());
}

SkEncodedInfo SkEncodedInfo::Make(int w,
                                  int h,
                                  Color c,
                                  Alpha a,
                                  int bpc,
                                  int depth,
                                  std::unique_ptr<SkCodecs::ColorProfile> p,
                                  const skhdr::Metadata& hdr) {
    SkASSERT(skia_rs_encoded_info_verify_color(
            static_cast<int32_t>(c), static_cast<int32_t>(a), bpc));
    VerifyColor(c, a, bpc);
    return SkEncodedInfo(w, h, c, a, SkToU8(bpc), SkToU8(depth), std::move(p), hdr);
}

const skcms_ICCProfile* SkEncodedInfo::profile() const {
    return fColorProfile ? fColorProfile->profile() : nullptr;
}

sk_sp<const SkData> SkEncodedInfo::profileData() const {
    return fColorProfile ? fColorProfile->data() : nullptr;
}

SkEncodedInfo SkEncodedInfo::copy() const {
    return SkEncodedInfo(fWidth,
                         fHeight,
                         fColor,
                         fAlpha,
                         fBitsPerComponent,
                         fColorDepth,
                         fColorProfile ? fColorProfile->clone() : nullptr,
                         fHdrMetadata);
}

SkEncodedInfo::SkEncodedInfo(SkEncodedInfo&&) = default;
SkEncodedInfo& SkEncodedInfo::operator=(SkEncodedInfo&&) = default;
SkEncodedInfo::~SkEncodedInfo() = default;

SkEncodedInfo::SkEncodedInfo(int w,
                             int h,
                             Color c,
                             Alpha a,
                             uint8_t bpc,
                             uint8_t depth,
                             std::unique_ptr<SkCodecs::ColorProfile> p,
                             const skhdr::Metadata& hdr)
        : fWidth(w)
        , fHeight(h)
        , fColor(c)
        , fAlpha(a)
        , fBitsPerComponent(bpc)
        , fColorDepth(depth)
        , fColorProfile(std::move(p))
        , fHdrMetadata(hdr) {}

// ============================================================================
// SkCodecs Registry & SkCodec Factory
// ============================================================================

namespace SkCodecs {

static std::vector<Decoder>* get_decoders_for_editing() {
    static SkNoDestructor<std::vector<Decoder>> decoders;
#if !defined(SK_DISABLE_LEGACY_INIT_DECODERS)
    static SkOnce once;
    once([] {
        if (decoders->empty()) {
#if defined(SK_CODEC_DECODES_PNG_WITH_LIBPNG)
            decoders->push_back(SkPngDecoder::Decoder());
#elif defined(SK_CODEC_DECODES_PNG_WITH_RUST)
            decoders->push_back(SkPngRustDecoder::Decoder());
#endif
#if defined(SK_CODEC_DECODES_JPEG_WITH_RUST)
            decoders->push_back(SkJpegRustDecoder::Decoder());
#elif defined(SK_CODEC_DECODES_JPEG)
            decoders->push_back(SkJpegDecoder::Decoder());
#endif
#if defined(SK_CODEC_DECODES_WEBP)
            decoders->push_back(SkWebpDecoder::Decoder());
#endif
#if defined(SK_CODEC_DECODES_GIF) || defined(SK_HAS_WUFFS_LIBRARY)
            decoders->push_back(SkGifDecoder::Decoder());
#endif
#if defined(SK_CODEC_DECODES_ICO_WITH_RUST)
            decoders->push_back(SkIcoRustDecoder::Decoder());
#elif defined(SK_CODEC_DECODES_ICO)
            decoders->push_back(SkIcoDecoder::Decoder());
#endif
#if defined(SK_CODEC_DECODES_BMP_WITH_RUST)
            decoders->push_back(SkBmpRustDecoder::Decoder());
#elif defined(SK_CODEC_DECODES_BMP)
            decoders->push_back(SkBmpDecoder::Decoder());
#endif
#if defined(SK_CODEC_DECODES_WBMP)
            decoders->push_back(SkWbmpDecoder::Decoder());
#endif
#if defined(SK_CODEC_DECODES_AVIF)
            decoders->push_back(SkAvifDecoder::CrabbyAvif::Decoder());
#endif
#if defined(SK_CODEC_DECODES_JPEGXL)
            decoders->push_back(SkJpegxlDecoder::Decoder());
#endif
#if defined(SK_CODEC_DECODES_RAW)
            decoders->push_back(SkRawDecoder::Decoder());
#endif
        }
    });
#endif
    return decoders.get();
}

const std::vector<Decoder>& get_decoders() { return *get_decoders_for_editing(); }

void Register(Decoder d) {
    auto* decoders = get_decoders_for_editing();
    for (auto& existing : *decoders) {
        if (existing.id == d.id) {
            existing = d;
            return;
        }
    }
    decoders->push_back(d);
}

bool HasDecoder(std::string_view id) {
    for (const Decoder& decoder : get_decoders()) {
        if (decoder.id == id) {
            return true;
        }
    }
    return false;
}

}  // namespace SkCodecs

std::unique_ptr<SkCodec> SkCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                 Result* outResult,
                                                 SkPngChunkReader* chunkReader,
                                                 SelectionPolicy selectionPolicy) {
    return MakeFromStream(
            std::move(stream), SkCodecs::get_decoders(), outResult, chunkReader, selectionPolicy);
}

std::unique_ptr<SkCodec> SkCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                 SkSpan<const SkCodecs::Decoder> decoders,
                                                 Result* outResult,
                                                 SkPngChunkReader* chunkReader,
                                                 SelectionPolicy selectionPolicy) {
    Result resultStorage;
    if (!outResult) {
        outResult = &resultStorage;
    }
    if (!stream) {
        *outResult = kInvalidInput;
        return nullptr;
    }
    if (!skia_rs_codec_is_valid_selection_policy(static_cast<int32_t>(selectionPolicy))) {
        *outResult = kInvalidParameters;
        return nullptr;
    }

    constexpr size_t bytesToRead = MinBufferedBytesNeeded();
    char buffer[bytesToRead];
    size_t bytesRead = stream->peek(buffer, bytesToRead);
    if (0 == bytesRead) {
        bytesRead = stream->read(buffer, bytesToRead);
        if (!stream->rewind()) {
            *outResult = kCouldNotRewind;
            return nullptr;
        }
    }

    SkCodecs::MakeFromStreamCallback rawFallback = nullptr;
    for (const SkCodecs::Decoder& proc : decoders) {
        if (proc.isFormat(buffer, bytesRead)) {
            int32_t kind = skia_rs_codec_classify_decoder_id(
                    reinterpret_cast<const uint8_t*>(proc.id.data()), proc.id.size());
            if (kind == 1) {
                return proc.makeFromStream(std::move(stream), outResult, chunkReader);
            }
            if (kind == 2) {
                return proc.makeFromStream(std::move(stream), outResult, &selectionPolicy);
            }
            if (kind == 3) {
                rawFallback = proc.makeFromStream;
                continue;
            }
            return proc.makeFromStream(std::move(stream), outResult, nullptr);
        }
    }
    if (rawFallback) {
        return rawFallback(std::move(stream), outResult, nullptr);
    }
    *outResult = static_cast<Result>(skia_rs_codec_no_decoder_match_result(bytesRead));
    return nullptr;
}

std::unique_ptr<SkCodec> SkCodec::MakeFromData(sk_sp<const SkData> data, SkPngChunkReader* reader) {
    return MakeFromData(std::move(data), SkCodecs::get_decoders(), reader);
}

std::unique_ptr<SkCodec> SkCodec::MakeFromData(sk_sp<const SkData> data,
                                               SkSpan<const SkCodecs::Decoder> decoders,
                                               SkPngChunkReader* reader) {
    return data ? MakeFromStream(SkMemoryStream::Make(std::move(data)), decoders, nullptr, reader)
                : nullptr;
}

// ============================================================================
// SkCodec Core Methods
// ============================================================================

SkCodec::SkCodec(SkEncodedInfo&& info,
                 XformFormat srcFormat,
                 std::unique_ptr<SkStream> stream,
                 SkEncodedOrigin origin)
        : fEncodedInfo(std::move(info))
        , fSrcXformFormat(srcFormat)
        , fStream(std::move(stream))
        , fOrigin(origin) {}

SkCodec::~SkCodec() {}

bool SkCodec::queryYUVAInfo(const SkYUVAPixmapInfo::SupportedDataTypes& supportedDataTypes,
                            SkYUVAPixmapInfo* yuvaPixmapInfo) const {
    return yuvaPixmapInfo && this->onQueryYUVAInfo(supportedDataTypes, yuvaPixmapInfo) &&
           yuvaPixmapInfo->isSupported(supportedDataTypes);
}

SkCodec::Result SkCodec::getYUVAPlanes(const SkYUVAPixmaps& yuvaPixmaps) {
    if (!yuvaPixmaps.isValid()) {
        return kInvalidInput;
    }
    return this->rewindIfNeeded() ? this->onGetYUVAPlanes(yuvaPixmaps) : kCouldNotRewind;
}

bool SkCodec::conversionSupported(const SkImageInfo& dst, bool srcIsOpaque, bool) {
    return skia_rs_codec_conversion_supported(static_cast<int32_t>(fEncodedInfo.color()),
                                              static_cast<int32_t>(dst.colorType()),
                                              static_cast<int32_t>(dst.alphaType()),
                                              srcIsOpaque);
}

bool SkCodec::rewindStream() { return !fStream || fStream->rewind(); }

bool SkCodec::rewindIfNeeded() {
    const bool needsRewind = fNeedsRewind;
    fNeedsRewind = true;
    if (!needsRewind) {
        return true;
    }
    fCurrScanline = -1;
    fStartedIncrementalDecode = false;
    return this->onRewind();
}

bool zero_rect(const SkImageInfo& dstInfo,
               void* pixels,
               size_t rowBytes,
               SkISize srcDimensions,
               SkIRect prevRect) {
    ZeroRectPlan plan = skia_rs_codec_compute_zero_rect(to_rs_size(dstInfo.dimensions()),
                                                        to_rs_size(srcDimensions),
                                                        to_rs_rect(prevRect),
                                                        dstInfo.bytesPerPixel(),
                                                        rowBytes);
    if (!plan.ok) {
        return false;
    }
    if (plan.should_fill) {
        const SkImageInfo info = dstInfo.makeDimensions(from_rs_rect(plan.rect).size());
        SkSampler::Fill(info, SkTAddOffset<void>(pixels, plan.byte_offset), rowBytes,
                        SkCodec::kNo_ZeroInitialized);
    }
    return true;
}

SkCodec::Result SkCodec::handleFrameIndex(const SkImageInfo& info,
                                          void* pixels,
                                          size_t rowBytes,
                                          const Options& options,
                                          GetPixelsCallback getPixelsFn) {
    if (getPixelsFn) {
        fUsingCallbackForHandleFrameIndex = true;
    } else if (fUsingCallbackForHandleFrameIndex) {
        return kSuccess;
    }
    if (!this->rewindIfNeeded()) {
        return kCouldNotRewind;
    }

    const int index = options.fFrameIndex;
    if (0 == index) {
        return this->initializeColorXform(info, fEncodedInfo.alpha(), fEncodedInfo.opaque())
                       ? kSuccess
                       : kInvalidConversion;
    }
    if (index < 0 || options.fSubset) {
        return kInvalidParameters;
    }
    if (auto r = static_cast<Result>(skia_rs_codec_validate_nonzero_frame_index(
                index, options.fSubset != nullptr, this->onGetFrameCount()));
        r != kSuccess) {
        return r;
    }

    const auto* frameHolder = this->getFrameHolder();
    const auto* frame = frameHolder->getFrame(index);
    const int requiredFrame = frame->getRequiredFrame();
    if (requiredFrame != kNoFrame) {
        const SkFrame* preppedFrame = nullptr;
        if (options.fPriorFrame == kNoFrame) {
            Result r = kInternalError;
            if (getPixelsFn) {
                r = getPixelsFn(info, pixels, rowBytes, options, requiredFrame);
            } else {
                Options prevOpts(options);
                prevOpts.fFrameIndex = requiredFrame;
                r = this->getPixels(info, pixels, rowBytes, &prevOpts);
            }
            if (r != kSuccess) {
                return r;
            }
            preppedFrame = frameHolder->getFrame(requiredFrame);
        } else {
            if (!skia_rs_codec_validate_prior_frame_range(
                        options.fPriorFrame, requiredFrame, index)) {
                return kInvalidParameters;
            }
            preppedFrame = frameHolder->getFrame(options.fPriorFrame);
        }

        int32_t action = skia_rs_codec_classify_prior_frame_disposal(
                static_cast<int32_t>(preppedFrame->getDisposalMethod()),
                preppedFrame->frameId(),
                requiredFrame);
        if (action == 1) {
            return kInvalidParameters;
        }
        if (action == 2 &&
            !zero_rect(info, pixels, rowBytes, this->dimensions(), preppedFrame->frameRect())) {
            return kInternalError;
        }
    }

    return this->initializeColorXform(info, frame->reportedAlpha(), !frame->hasAlpha())
                   ? kSuccess
                   : kInvalidConversion;
}

bool SkCodec::allocateFromBudget(size_t numBytes) {
    return skia_rs_codec_allocate_from_budget(&fDecodeBudget, numBytes);
}

SkCodec::Result SkCodec::getPixels(const SkImageInfo& info,
                                   void* pixels,
                                   size_t rowBytes,
                                   const Options* options) {
    Options optsStorage;
    if (!options) {
        options = &optsStorage;
    }
    fDecodeBudget = options->fMaxDecodeMemory ? options->fMaxDecodeMemory : SIZE_MAX;
    return this->getPixelsBudgeted(info, pixels, rowBytes, options);
}

SkCodec::Result SkCodec::getPixelsBudgeted(const SkImageInfo& info,
                                           void* pixels,
                                           size_t rowBytes,
                                           const Options* options) {
    if (auto r = static_cast<Result>(skia_rs_codec_validate_get_pixels(
                static_cast<int32_t>(info.colorType()),
                pixels != nullptr,
                rowBytes,
                info.minRowBytes()));
        r != kSuccess) {
        return r;
    }
    if (options->fSubset) {
        SkIRect subset(*options->fSubset);
        if (!this->onGetValidSubset(&subset) || subset != *options->fSubset) {
            return kUnimplemented;
        }
    }
    if (auto r = this->handleFrameIndex(info, pixels, rowBytes, *options); r != kSuccess) {
        return r;
    }
    if (!this->dimensionsSupported(info.dimensions())) {
        return kInvalidScale;
    }

    fDstInfo = info;
    fOptions = *options;
    if (dst_has_prior_frame(fOptions, this->getFrameHolder())) {
        fOptions.fZeroInitialized = kNo_ZeroInitialized;
    }

    int rowsDecoded = 0;
    const Result result = this->onGetPixels(info, pixels, rowBytes, fOptions, &rowsDecoded);
    if ((kIncompleteInput == result || kErrorInInput == result) && rowsDecoded != info.height()) {
        fOptions.fSubset = nullptr;
        this->fillIncompleteImage(
                info, pixels, rowBytes, fOptions.fZeroInitialized, info.height(), rowsDecoded);
    }
    return result;
}

std::tuple<sk_sp<SkImage>, SkCodec::Result> SkCodec::getImage(const SkImageInfo& info,
                                                              const Options* options) {
    Options optsStorage;
    if (!options) {
        options = &optsStorage;
    }
    fDecodeBudget = options->fMaxDecodeMemory ? options->fMaxDecodeMemory : SIZE_MAX;
    if (!this->allocateFromBudget(info.computeByteSize(info.minRowBytes()))) {
        return {nullptr, kOutOfMemory};
    }
    SkBitmap bm;
    if (!bm.tryAllocPixels(info)) {
        return {nullptr, kInternalError};
    }
    Result result = kInternalError;
    auto decode = [this, options, &result](const SkPixmap& pm) {
        result = this->getPixelsBudgeted(pm.info(), pm.writable_addr(), pm.rowBytes(), options);
        return skia_rs_codec_is_partial_or_full_success(static_cast<int32_t>(result));
    };
    if (!SkPixmapUtils::Orient(bm.pixmap(), this->getOrigin(), decode)) {
        return {nullptr, result};
    }
    bm.setImmutable();
    return {SkImages::RasterFromBitmap(bm), kSuccess};
}

std::tuple<sk_sp<SkImage>, SkCodec::Result> SkCodec::getImage() {
    SkImageInfo info = this->getInfo();
    if (SkEncodedOriginSwapsWidthHeight(this->getOrigin())) {
        info = SkPixmapUtils::SwapWidthHeight(info);
    }
    return this->getImage(info, nullptr);
}

SkCodec::Result SkCodec::startIncrementalDecode(const SkImageInfo& info,
                                                void* pixels,
                                                size_t rowBytes,
                                                const SkCodec::Options* options) {
    fStartedIncrementalDecode = false;
    Options optsStorage;
    if (!options) {
        options = &optsStorage;
    }
    IRect subBuf{};
    if (auto r = static_cast<Result>(skia_rs_codec_validate_start_incremental(
                this->onSupportsIncrementalDecode(info),
                static_cast<int32_t>(info.colorType()),
                pixels != nullptr,
                to_rs_size(info.dimensions()),
                opt_rs_rect(options->fSubset, &subBuf)));
        r != kSuccess) {
        return r;
    }
    fDecodeBudget = options->fMaxDecodeMemory ? options->fMaxDecodeMemory : SIZE_MAX;
    if (auto r = this->handleFrameIndex(info, pixels, rowBytes, *options); r != kSuccess) {
        return r;
    }
    if (!this->dimensionsSupported(info.dimensions())) {
        return kInvalidScale;
    }
    fDstInfo = info;
    fOptions = *options;
    if (dst_has_prior_frame(fOptions, this->getFrameHolder())) {
        fOptions.fZeroInitialized = kNo_ZeroInitialized;
    }
    const Result result = this->onStartIncrementalDecode(info, pixels, rowBytes, fOptions);
    if (kSuccess == result) {
        fStartedIncrementalDecode = true;
    }
    return result;
}

SkCodec::Result SkCodec::startScanlineDecode(const SkImageInfo& info,
                                             const SkCodec::Options* options) {
    fCurrScanline = -1;
    Options optsStorage;
    if (!options) {
        options = &optsStorage;
    }
    fDecodeBudget = options->fMaxDecodeMemory ? options->fMaxDecodeMemory : SIZE_MAX;
    IRect subBuf{};
    if (auto r = static_cast<Result>(skia_rs_codec_validate_start_scanline(
                to_rs_size(info.dimensions()),
                opt_rs_rect(options->fSubset, &subBuf),
                options->fFrameIndex));
        r != kSuccess) {
        return r;
    }
    if (auto r = this->handleFrameIndex(info, nullptr, 0, *options); r != kSuccess) {
        return r;
    }
    if (!this->dimensionsSupported(info.dimensions())) {
        return kInvalidScale;
    }
    const Result result = this->onStartScanlineDecode(info, *options);
    if (result != kSuccess) {
        return result;
    }
    fCurrScanline = 0;
    fDstInfo = info;
    fOptions = *options;
    return kSuccess;
}

int SkCodec::getScanlines(void* dst, int countLines, size_t rowBytes) {
    if (!skia_rs_codec_validate_get_scanlines(fCurrScanline, fDstInfo.height(), countLines)) {
        return 0;
    }
    const int linesDecoded = this->onGetScanlines(dst, countLines, rowBytes);
    if (linesDecoded < countLines) {
        this->fillIncompleteImage(this->dstInfo(), dst, rowBytes, this->options().fZeroInitialized,
                                  countLines, linesDecoded);
    }
    fCurrScanline += countLines;
    return linesDecoded;
}

bool SkCodec::skipScanlines(int countLines) {
    if (!skia_rs_codec_validate_skip_scanlines(fCurrScanline, fDstInfo.height(), countLines)) {
        return false;
    }
    bool result = this->onSkipScanlines(countLines);
    fCurrScanline += countLines;
    return result;
}

int SkCodec::outputScanline(int inputScanline) const {
    SkASSERT(0 <= inputScanline && inputScanline < fEncodedInfo.height());
    return this->onOutputScanline(inputScanline);
}

int SkCodec::onOutputScanline(int inputScanline) const {
    return skia_rs_codec_output_scanline(
            static_cast<int32_t>(this->getScanlineOrder()), fEncodedInfo.height(), inputScanline);
}

void SkCodec::fillIncompleteImage(const SkImageInfo& info,
                                  void* dst,
                                  size_t rowBytes,
                                  ZeroInitialized zeroInit,
                                  int linesRequested,
                                  int linesDecoded) {
    if (kYes_ZeroInitialized == zeroInit && SkSampler::FillIsZeroBytes(info.colorType())) {
        return;
    }
    const SkFrame* frame = get_frame(this->getFrameHolder(), fOptions.fFrameIndex);
    SkSampler* sampler = this->getSampler(false);
    FillIncompletePlan plan = skia_rs_codec_plan_fill_incomplete_image(
            static_cast<int32_t>(info.colorType()),
            info.width(),
            rowBytes,
            static_cast<int32_t>(zeroInit),
            linesRequested,
            linesDecoded,
            frame != nullptr,
            frame ? frame->getRequiredFrame() : kNoFrame,
            frame ? (frame->frameRect() == this->bounds()) : true,
            sampler ? sampler->fillWidth() : -1,
            fOptions.fSubset ? fOptions.fSubset->width() : -1,
            static_cast<int32_t>(this->getScanlineOrder()));
    if (plan.should_fill) {
        SkSampler::Fill(info.makeWH(plan.fill_width, plan.lines_remaining),
                        SkTAddOffset<void>(dst, plan.byte_offset),
                        rowBytes,
                        kNo_ZeroInitialized);
    }
}

bool SkCodecPriv::SelectXformFormat(SkColorType colorType,
                                    bool forColorTable,
                                    skcms_PixelFormat* outFormat) {
    SkASSERT(outFormat);
    int32_t fmt = 0;
    if (!skia_rs_codec_select_xform_format(
                static_cast<int32_t>(colorType), forColorTable, kPmColorIsRgba, &fmt)) {
        return false;
    }
    *outFormat = static_cast<skcms_PixelFormat>(fmt);
    return true;
}

bool SkCodec::initializeColorXform(const SkImageInfo& dstInfo,
                                   SkEncodedInfo::Alpha encodedAlpha,
                                   bool srcIsOpaque) {
    fXformTime = kNo_XformTime;
    bool needsColorXform = false;
    if (this->usesColorXform()) {
        if (skia_rs_codec_color_type_forces_xform(static_cast<int32_t>(dstInfo.colorType()))) {
            needsColorXform = true;
            if (dstInfo.colorSpace()) {
                dstInfo.colorSpace()->toProfile(&fDstProfileStorage);
                fDstProfile = &fDstProfileStorage;
            } else {
                const auto* srcProfile = fEncodedInfo.profile();
                fDstProfile = srcProfile ? srcProfile : skcms_sRGB_profile();
            }
        } else if (dstInfo.colorSpace()) {
            dstInfo.colorSpace()->toProfile(&fDstProfileStorage);
            fDstProfile = &fDstProfileStorage;
            const auto* srcProfile = fEncodedInfo.profile();
            if (!skcms_ApproximatelyEqualProfiles(
                        srcProfile ? srcProfile : skcms_sRGB_profile(), fDstProfile)) {
                needsColorXform = true;
            }
        }
    }
    if (!this->conversionSupported(dstInfo, srcIsOpaque, needsColorXform)) {
        return false;
    }
    if (needsColorXform) {
        ColorXformPlan plan = skia_rs_codec_finalize_color_xform(
                static_cast<int32_t>(fEncodedInfo.color()),
                static_cast<int32_t>(encodedAlpha),
                static_cast<int32_t>(dstInfo.colorType()),
                static_cast<int32_t>(dstInfo.alphaType()),
                kPmColorIsRgba);
        fXformTime = static_cast<XformTime>(plan.xform_time);
        if (!plan.success) {
            return false;
        }
        fDstXformFormat = static_cast<XformFormat>(plan.dst_xform_format);
        fDstXformAlphaFormat = static_cast<skcms_AlphaFormat>(plan.dst_xform_alpha_format);
    }
    return true;
}

void SkCodec::applyColorXform(void* dst, const void* src, int count) const {
    SkAssertResult(skcms_Transform(src,
                                   fSrcXformFormat,
                                   skcms_AlphaFormat_Unpremul,
                                   fEncodedInfo.profile(),
                                   dst,
                                   fDstXformFormat,
                                   fDstXformAlphaFormat,
                                   fDstProfile,
                                   count));
}

std::vector<SkCodec::FrameInfo> SkCodec::getFrameInfo() {
    const int frameCount = this->getFrameCount();
    if (frameCount <= 0 || (frameCount == 1 && !this->onGetFrameInfo(0, nullptr))) {
        return {};
    }
    std::vector<FrameInfo> result(frameCount);
    for (int i = 0; i < frameCount; ++i) {
        SkAssertResult(this->onGetFrameInfo(i, &result[i]));
    }
    return result;
}

const char* SkCodec::ResultToString(Result result) {
    return skia_rs_codec_result_to_string(static_cast<int32_t>(result));
}

void SkFrame::fillIn(SkCodec::FrameInfo* frameInfo, bool fullyReceived) const {
    SkASSERT(frameInfo);
    FrameInfoFields f = skia_rs_frame_fill_in(fRequiredFrame,
                                              fDuration,
                                              fullyReceived,
                                              fHasAlpha,
                                              static_cast<int32_t>(this->reportedAlpha()),
                                              static_cast<int32_t>(fDisposalMethod),
                                              static_cast<int32_t>(fBlend),
                                              to_rs_rect(fRect));
    frameInfo->fRequiredFrame = f.required_frame;
    frameInfo->fDuration = f.duration;
    frameInfo->fFullyReceived = f.fully_received;
    frameInfo->fAlphaType = static_cast<SkAlphaType>(f.alpha_type);
    frameInfo->fHasAlphaWithinBounds = f.has_alpha_within_bounds;
    frameInfo->fDisposalMethod = static_cast<SkCodecAnimation::DisposalMethod>(f.disposal_method);
    frameInfo->fBlend = static_cast<SkCodecAnimation::Blend>(f.blend);
    frameInfo->fFrameRect = from_rs_rect(f.frame_rect);
}

void SkFrameHolder::setAlphaAndRequiredFrame(SkFrame* frame) {
    FrameDependencyResult res = skia_rs_frame_holder_compute_dependency(
            fScreenWidth, fScreenHeight, make_frame_summary(frame, false), this,
            &frame_holder_get_frame_cb);
    frame->setHasAlpha(res.has_alpha);
    frame->setRequiredFrame(res.required_frame);
}

sk_sp<const SkData> SkCodec::getEncodedData() const {
    SkASSERT(fStream);
    if (!fStream) {
        return nullptr;
    }
    if (auto data = fStream->getData()) {
        return data;
    }
    auto dStream = fStream->duplicate();
    return dStream->hasLength() ? SkData::MakeFromStream(dStream.get(), dStream->getLength())
                                : nullptr;
}

// ============================================================================
// SkPixmapUtils / SkCodecImageGenerator / SkImageGenerator_FromEncoded / SkEncoder
// ============================================================================

namespace SkPixmapUtils {

bool Orient(const SkPixmap& dst, const SkPixmap& src, SkEncodedOrigin origin) {
    int32_t action = skia_rs_pixmap_utils_validate_orient(static_cast<int32_t>(src.colorType()),
                                                          static_cast<int32_t>(dst.colorType()),
                                                          src.width(),
                                                          src.height(),
                                                          dst.width(),
                                                          dst.height(),
                                                          static_cast<int32_t>(origin),
                                                          src.addr() == dst.addr());
    return action == 0 ? false : (action == 1 ? true : draw_orientation(dst, src, origin));
}

SkImageInfo SwapWidthHeight(const SkImageInfo& info) {
    ISize swapped = skia_rs_pixmap_utils_swap_wh(to_rs_size(info.dimensions()));
    return info.makeWH(swapped.width, swapped.height);
}

}  // namespace SkPixmapUtils

std::unique_ptr<SkImageGenerator> SkCodecImageGenerator::MakeFromEncodedCodec(
        sk_sp<const SkData> data, std::optional<SkAlphaType> at) {
    auto codec = SkCodec::MakeFromData(data);
    return codec ? std::unique_ptr<SkImageGenerator>(new SkCodecImageGenerator(std::move(codec), at))
                 : nullptr;
}

std::unique_ptr<SkImageGenerator> SkCodecImageGenerator::MakeFromCodec(
        std::unique_ptr<SkCodec> codec, std::optional<SkAlphaType> at) {
    return codec ? std::unique_ptr<SkImageGenerator>(new SkCodecImageGenerator(std::move(codec), at))
                 : nullptr;
}

SkCodecImageGenerator::SkCodecImageGenerator(std::unique_ptr<SkCodec> codec,
                                             std::optional<SkAlphaType> at)
        : SkImageGenerator(adjust_info(codec.get(), at)), fCodec(std::move(codec)) {}

sk_sp<const SkData> SkCodecImageGenerator::onRefEncodedData() {
    if (!fCachedData) {
        fCachedData = SkCodecPriv::GetEncodedData(fCodec.get());
    }
    return fCachedData;
}

bool SkCodecImageGenerator::getPixels(const SkImageInfo& info,
                                      void* pixels,
                                      size_t rowBytes,
                                      const SkCodec::Options* options) {
    SkPixmap dst(info, pixels, rowBytes);
    auto decode = [this, options](const SkPixmap& pm) {
        return skia_rs_codec_is_partial_or_full_success(
                static_cast<int32_t>(fCodec->getPixels(pm, options)));
    };
    return SkPixmapUtils::Orient(dst, fCodec->getOrigin(), decode);
}

bool SkCodecImageGenerator::onGetPixels(const SkImageInfo& requestInfo,
                                        void* requestPixels,
                                        size_t requestRowBytes,
                                        const Options&) {
    return this->getPixels(requestInfo, requestPixels, requestRowBytes, nullptr);
}

bool SkCodecImageGenerator::onQueryYUVAInfo(
        const SkYUVAPixmapInfo::SupportedDataTypes& supportedDataTypes,
        SkYUVAPixmapInfo* yuvaPixmapInfo) const {
    return fCodec->queryYUVAInfo(supportedDataTypes, yuvaPixmapInfo);
}

bool SkCodecImageGenerator::onGetYUVAPlanes(const SkYUVAPixmaps& yuvaPixmaps) {
    return skia_rs_codec_is_partial_or_full_success(
            static_cast<int32_t>(fCodec->getYUVAPlanes(yuvaPixmaps)));
}

SkISize SkCodecImageGenerator::getScaledDimensions(float desiredScale) const {
    SkISize size = fCodec->getScaledDimensions(desiredScale);
    if (SkEncodedOriginSwapsWidthHeight(fCodec->getOrigin())) {
        ISize swapped = skia_rs_pixmap_utils_swap_wh(to_rs_size(size));
        return SkISize::Make(swapped.width, swapped.height);
    }
    return size;
}

static SkGraphics::ImageGeneratorFromEncodedDataFactory gFactory;

SkGraphics::ImageGeneratorFromEncodedDataFactory
SkGraphics::SetImageGeneratorFromEncodedDataFactory(ImageGeneratorFromEncodedDataFactory factory) {
    return std::exchange(gFactory, factory);
}

namespace SkImageGenerators {
std::unique_ptr<SkImageGenerator> MakeFromEncoded(sk_sp<const SkData> data,
                                                  std::optional<SkAlphaType> at) {
    if (!data || at == kOpaque_SkAlphaType) {
        return nullptr;
    }
    if (gFactory) {
        if (auto gen = gFactory(data)) {
            return gen;
        }
    }
    return SkCodecImageGenerator::MakeFromEncodedCodec(std::move(data), at);
}
}  // namespace SkImageGenerators

namespace SkImages {
sk_sp<SkImage> DeferredFromEncodedData(sk_sp<const SkData> encoded,
                                       std::optional<SkAlphaType> alphaType) {
    return (encoded && !encoded->empty())
                   ? DeferredFromGenerator(
                             SkImageGenerators::MakeFromEncoded(std::move(encoded), alphaType))
                   : nullptr;
}
}  // namespace SkImages

namespace SkCodecs {
sk_sp<SkImage> DeferredImage(std::unique_ptr<SkCodec> codec,
                             std::optional<SkAlphaType> alphaType) {
    return SkImages::DeferredFromGenerator(
            SkCodecImageGenerator::MakeFromCodec(std::move(codec), alphaType));
}
}  // namespace SkCodecs

bool SkEncoder::encodeRows(int numRows) {
    SkASSERT(numRows > 0 && fCurrRow < fSrc.height());
    int32_t clamped = 0;
    if (!skia_rs_encoder_clamp_rows(fCurrRow, fSrc.height(), numRows, &clamped)) {
        return false;
    }
    if (!this->onEncodeRows(clamped)) {
        fCurrRow = fSrc.height();
        return false;
    }
    return true;
}
