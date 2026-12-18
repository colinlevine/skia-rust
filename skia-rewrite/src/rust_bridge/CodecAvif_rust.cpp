/*
 * Thin C++ bridge delegating AVIF (CrabbyAvif) codec metadata, origin/gainmap math,
 * format planning, and animation metadata to safe Rust (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - src/codec/SkCrabbyAvifCodec.cpp
 */

#include "src/codec/SkCrabbyAvifCodec.h"

#include "include/codec/SkAndroidCodec.h"
#include "include/codec/SkAvifDecoder.h"
#include "include/codec/SkCodec.h"
#include "include/codec/SkCodecAnimation.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkSize.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypes.h"
#include "include/private/SkGainmapInfo.h"
#include "include/private/SkMutex.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecPriv.h"
#include "src/core/SkStreamPriv.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"

#include <cstdint>
#include <cstring>
#include <utility>

#include "avif/avif.h"
#include "avif/libavif_compat.h"

namespace {

bool PopulateGainmapInfo(const crabbyavif::avifGainMap& gain_map,
                         const crabbyavif::avifImage& image,
                         SkGainmapInfo* info) {
    OptBackendsAvifGainmapRaw raw{};
    raw.base_hdr_headroom_n = gain_map.baseHdrHeadroom.n;
    raw.base_hdr_headroom_d = gain_map.baseHdrHeadroom.d;
    raw.alt_hdr_headroom_n = gain_map.alternateHdrHeadroom.n;
    raw.alt_hdr_headroom_d = gain_map.alternateHdrHeadroom.d;
    for (int i = 0; i < 3; ++i) {
        raw.gainmap_min_n[i] = gain_map.gainMapMin[i].n;
        raw.gainmap_min_d[i] = gain_map.gainMapMin[i].d;
        raw.gainmap_max_n[i] = gain_map.gainMapMax[i].n;
        raw.gainmap_max_d[i] = gain_map.gainMapMax[i].d;
        raw.gainmap_gamma_n[i] = gain_map.gainMapGamma[i].n;
        raw.gainmap_gamma_d[i] = gain_map.gainMapGamma[i].d;
        raw.base_offset_n[i] = gain_map.baseOffset[i].n;
        raw.base_offset_d[i] = gain_map.baseOffset[i].d;
        raw.alt_offset_n[i] = gain_map.alternateOffset[i].n;
        raw.alt_offset_d[i] = gain_map.alternateOffset[i].d;
    }
    raw.use_base_color_space = gain_map.useBaseColorSpace != 0;

    OptBackendsAvifGainmapOut parsed{};
    if (!skia_rs_opt_avif_populate_gainmap(&raw,
                                           gain_map.altICC.data, gain_map.altICC.size,
                                           image.icc.data, image.icc.size,
                                           &parsed)) {
        return false;
    }

    info->fDisplayRatioSdr = parsed.display_ratio_sdr;
    info->fDisplayRatioHdr = parsed.display_ratio_hdr;
    info->fBaseImageType = parsed.base_is_hdr ? SkGainmapInfo::BaseImageType::kHDR
                                              : SkGainmapInfo::BaseImageType::kSDR;
    for (int i = 0; i < 3; ++i) {
        info->fGainmapRatioMin[i] = parsed.gainmap_ratio_min[i];
        info->fGainmapRatioMax[i] = parsed.gainmap_ratio_max[i];
        info->fGainmapGamma[i] = parsed.gainmap_gamma[i];
        info->fEpsilonSdr[i] = parsed.epsilon_sdr[i];
        info->fEpsilonHdr[i] = parsed.epsilon_hdr[i];
    }
    if (parsed.should_parse_alt_icc) {
        skcms_ICCProfile icc_profile;
        if (skcms_Parse(gain_map.altICC.data, gain_map.altICC.size, &icc_profile)) {
            info->fGainmapMathColorSpace = SkColorSpace::Make(icc_profile);
        }
    }
    return true;
}

SkEncodedOrigin ComputeSkEncodedOrigin(const crabbyavif::avifImage& image) {
    bool hasIrot = (image.transformFlags & crabbyavif::AVIF_TRANSFORM_IROT) != 0;
    bool hasImir = (image.transformFlags & crabbyavif::AVIF_TRANSFORM_IMIR) != 0;
    return static_cast<SkEncodedOrigin>(
            skia_rs_opt_avif_compute_origin(hasIrot, image.irot.angle, hasImir, image.imir.axis));
}

}  // namespace

void AvifDecoderDeleter::operator()(crabbyavif::avifDecoder* decoder) const {
    if (decoder != nullptr) {
        crabbyavif::avifDecoderDestroy(decoder);
    }
}

bool SkCrabbyAvifCodec::IsAvif(const void* buffer, size_t bytesRead) {
    crabbyavif::avifROData avifData = {static_cast<const uint8_t*>(buffer), bytesRead};
    return crabbyavif::avifPeekCompatibleFileType(&avifData) == crabbyavif::CRABBY_AVIF_TRUE;
}

std::unique_ptr<SkCodec> SkCrabbyAvifCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                           Result* result,
                                                           bool gainmapOnly /*=false*/) {
    SkASSERT(result);
    if (!stream) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }

    sk_sp<SkData> data = nullptr;
    if (stream->getMemoryBase()) {
        data = SkData::MakeWithoutCopy(stream->getMemoryBase(), stream->getLength());
    } else {
        data = SkStreamPriv::CopyStreamToData(stream.get());
        stream.reset(nullptr);
    }
    return SkCrabbyAvifCodec::MakeFromData(std::move(stream), std::move(data), result, gainmapOnly);
}

std::unique_ptr<SkCodec> SkCrabbyAvifCodec::MakeFromData(std::unique_ptr<SkStream> stream,
                                                         sk_sp<const SkData> data,
                                                         Result* result,
                                                         bool gainmapOnly /*=false*/) {
    SkASSERT(result);

    AvifDecoder avifDecoder(crabbyavif::avifDecoderCreate());
    if (avifDecoder == nullptr) {
        *result = SkCodec::kInternalError;
        return nullptr;
    }

    avifDecoder->ignoreXMP = crabbyavif::CRABBY_AVIF_TRUE;
    avifDecoder->ignoreExif = crabbyavif::CRABBY_AVIF_TRUE;
    avifDecoder->strictFlags = crabbyavif::AVIF_STRICT_DISABLED;
    avifDecoder->allowSampleTransform = crabbyavif::CRABBY_AVIF_FALSE;
    avifDecoder->imageContentToDecode = gainmapOnly
                                                ? crabbyavif::AVIF_IMAGE_CONTENT_GAIN_MAP
                                                : crabbyavif::AVIF_IMAGE_CONTENT_COLOR_AND_ALPHA;

    crabbyavif::avifResult res =
            crabbyavif::avifDecoderSetIOMemory(avifDecoder.get(), data->bytes(), data->size());
    if (res != crabbyavif::AVIF_RESULT_OK) {
        *result = SkCodec::kInternalError;
        return nullptr;
    }

    res = crabbyavif::avifDecoderParse(avifDecoder.get());
    if (res != crabbyavif::AVIF_RESULT_OK) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }

    if (gainmapOnly && !avifDecoder->image->gainMap) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }
    crabbyavif::avifImage* image =
            gainmapOnly ? avifDecoder->image->gainMap->image : avifDecoder->image;

    const int bitsPerComponent = 8;
    int32_t rawColor = 0;
    int32_t rawAlpha = 0;
    skia_rs_opt_avif_encoded_color_alpha(
            avifDecoder->alphaPresent != 0,
            gainmapOnly,
            image->yuvFormat == crabbyavif::AVIF_PIXEL_FORMAT_YUV400,
            &rawColor,
            &rawAlpha);
    SkEncodedInfo::Color color = static_cast<SkEncodedInfo::Color>(rawColor);
    SkEncodedInfo::Alpha alpha = static_cast<SkEncodedInfo::Alpha>(rawAlpha);

    auto width = image->width;
    auto height = image->height;
    if (image->transformFlags & crabbyavif::AVIF_TRANSFORM_CLAP) {
        crabbyavif::avifCropRect rect;
        if (crabbyavif::crabby_avifCropRectConvertCleanApertureBox(
                    &rect, &image->clap, width, height, image->yuvFormat, nullptr)) {
            width = rect.width;
            height = rect.height;
        }
    }

    std::unique_ptr<SkCodecs::ColorProfile> profile;
    if (image->icc.size > 0) {
        auto icc = SkData::MakeWithCopy(image->icc.data, image->icc.size);
        profile = SkCodecs::ColorProfile::MakeICCProfile(std::move(icc));
    } else if (skia_rs_opt_avif_should_use_cicp(false, image->transferCharacteristics)) {
        profile = SkCodecs::ColorProfile::MakeCICP(
                image->colorPrimaries, image->transferCharacteristics, 0,
                /*full_range_flag=*/1);
    }
    if (profile && profile->dataSpace() != SkCodecs::ColorProfile::DataSpace::kRGB) {
        profile = nullptr;
    }

    SkEncodedInfo info = SkEncodedInfo::Make(
            width, height, color, alpha, bitsPerComponent, std::move(profile), image->depth);
    bool animation = avifDecoder->imageCount > 1;
    *result = kSuccess;
    SkEncodedImageFormat format =
            avifDecoder->compressionFormat == crabbyavif::COMPRESSION_FORMAT_AVIF
                    ? SkEncodedImageFormat::kAVIF
                    : SkEncodedImageFormat::kHEIF;
    const SkEncodedOrigin origin = ComputeSkEncodedOrigin(*image);
    return std::unique_ptr<SkCodec>(new SkCrabbyAvifCodec(std::move(info),
                                                          std::move(stream),
                                                          std::move(data),
                                                          std::move(avifDecoder),
                                                          origin,
                                                          animation,
                                                          gainmapOnly,
                                                          format));
}

SkCrabbyAvifCodec::SkCrabbyAvifCodec(SkEncodedInfo&& info,
                                     std::unique_ptr<SkStream> stream,
                                     sk_sp<const SkData> data,
                                     AvifDecoder avifDecoder,
                                     SkEncodedOrigin origin,
                                     bool useAnimation,
                                     bool gainmapOnly,
                                     SkEncodedImageFormat format)
        : SkScalingCodec(std::move(info), skcms_PixelFormat_RGBA_8888, std::move(stream), origin)
        , fData(std::move(data))
        , fAvifDecoder(std::move(avifDecoder))
        , fUseAnimation(useAnimation)
        , fGainmapOnly(gainmapOnly)
        , fFormat(format) {}

int SkCrabbyAvifCodec::onGetFrameCount() {
    if (!fUseAnimation) {
        return 1;
    }

    if (fFrameHolder.size() == 0) {
        if (fAvifDecoder->imageCount <= 1) {
            fUseAnimation = false;
            return 1;
        }
        fFrameHolder.reserve(fAvifDecoder->imageCount);
        for (int i = 0; i < fAvifDecoder->imageCount; i++) {
            Frame* frame = fFrameHolder.appendNewFrame(fAvifDecoder->alphaPresent ==
                                                       crabbyavif::CRABBY_AVIF_TRUE);
            frame->setXYWH(0, 0, fAvifDecoder->image->width, fAvifDecoder->image->height);
            frame->setDisposalMethod(SkCodecAnimation::DisposalMethod::kKeep);
            crabbyavif::avifImageTiming timing;
            avifDecoderNthImageTiming(fAvifDecoder.get(), i, &timing);
            frame->setDuration(skia_rs_opt_avif_duration_ms(timing.duration));
            frame->setRequiredFrame(SkCodec::kNoFrame);
            frame->setHasAlpha(fAvifDecoder->alphaPresent == crabbyavif::CRABBY_AVIF_TRUE);
        }
    }

    return fFrameHolder.size();
}

const SkFrame* SkCrabbyAvifCodec::FrameHolder::onGetFrame(int i) const {
    return static_cast<const SkFrame*>(this->frame(i));
}

SkCrabbyAvifCodec::Frame* SkCrabbyAvifCodec::FrameHolder::appendNewFrame(bool hasAlpha) {
    const int i = this->size();
    fFrames.emplace_back(i,
                         hasAlpha ? SkEncodedInfo::kUnpremul_Alpha : SkEncodedInfo::kOpaque_Alpha);
    return &fFrames[i];
}

const SkCrabbyAvifCodec::Frame* SkCrabbyAvifCodec::FrameHolder::frame(int i) const {
    return (i >= 0 && i < this->size()) ? &fFrames[i] : nullptr;
}

bool SkCrabbyAvifCodec::onGetFrameInfo(int i, FrameInfo* frameInfo) const {
    if (i >= fFrameHolder.size()) {
        return false;
    }
    const Frame* frame = fFrameHolder.frame(i);
    if (!frame) {
        return false;
    }
    if (frameInfo) {
        frame->fillIn(frameInfo, true);
    }
    return true;
}

int SkCrabbyAvifCodec::onGetRepetitionCount() {
    return skia_rs_opt_avif_repetition_count(fAvifDecoder->repetitionCount);
}

SkCodec::IsAnimated SkCrabbyAvifCodec::onIsAnimated() {
    if (!fUseAnimation || fAvifDecoder->imageCount <= 1) {
        return IsAnimated::kNo;
    }
    return IsAnimated::kYes;
}

bool SkCrabbyAvifCodec::conversionSupported(const SkImageInfo& dstInfo,
                                            bool /*srcIsOpaque*/,
                                            bool /*needsColorXform*/) {
    return skia_rs_opt_avif_conversion_supported(
            static_cast<int32_t>(dstInfo.colorType()),
            this->getEncodedInfo().color() == SkEncodedInfo::kGray_Color);
}

SkCodec::Result SkCrabbyAvifCodec::onGetPixels(const SkImageInfo& dstInfo,
                                               void* dst,
                                               size_t dstRowBytes,
                                               const Options& options,
                                               int* rowsDecoded) {
    static SkMutex mutex;
    SkAutoMutexExclusive lock(mutex);

    OptBackendsAvifFormatPlan plan{};
    if (!skia_rs_opt_avif_plan_decode_format(static_cast<int32_t>(dstInfo.colorType()),
                                             static_cast<int32_t>(dstInfo.alphaType()),
                                             &plan)) {
        return kUnimplemented;
    }
    fAvifDecoder->androidMediaCodecOutputColorFormat =
            plan.mediacodec_p010
                    ? crabbyavif::ANDROID_MEDIA_CODEC_OUTPUT_COLOR_FORMAT_P010
                    : crabbyavif::ANDROID_MEDIA_CODEC_OUTPUT_COLOR_FORMAT_YUV420_FLEXIBLE;

    crabbyavif::avifResult result =
            crabbyavif::avifDecoderNthImage(fAvifDecoder.get(), options.fFrameIndex);
    if (result != crabbyavif::AVIF_RESULT_OK) {
        return kInvalidInput;
    }
    if (fGainmapOnly && !fAvifDecoder->image->gainMap) {
        return kInvalidInput;
    }

    crabbyavif::avifImage* image =
            fGainmapOnly ? fAvifDecoder->image->gainMap->image : fAvifDecoder->image;
    using AvifImagePtr =
            std::unique_ptr<crabbyavif::avifImage, decltype(&crabbyavif::crabby_avifImageDestroy)>;

    AvifImagePtr cropped_image{nullptr, crabbyavif::crabby_avifImageDestroy};
    if (image->transformFlags & crabbyavif::AVIF_TRANSFORM_CLAP) {
        crabbyavif::avifCropRect rect;
        if (crabbyavif::crabby_avifCropRectConvertCleanApertureBox(
                    &rect, &image->clap, image->width, image->height, image->yuvFormat, nullptr)) {
            cropped_image.reset(crabbyavif::crabby_avifImageCreateEmpty());
            result = crabbyavif::crabby_avifImageSetViewRect(cropped_image.get(), image, &rect);
            if (result != crabbyavif::AVIF_RESULT_OK) {
                return kInvalidInput;
            }
            image = cropped_image.get();
        }
    }

    AvifImagePtr subset_image{nullptr, crabbyavif::crabby_avifImageDestroy};
    if (options.fSubset) {
        const crabbyavif::avifCropRect rect{
                .x = static_cast<uint32_t>(options.fSubset->x()),
                .y = static_cast<uint32_t>(options.fSubset->y()),
                .width = static_cast<uint32_t>(options.fSubset->width()),
                .height = static_cast<uint32_t>(options.fSubset->height())};
        subset_image.reset(crabbyavif::crabby_avifImageCreateEmpty());
        result = crabbyavif::crabby_avifImageSetViewRect(subset_image.get(), image, &rect);
        if (result != crabbyavif::AVIF_RESULT_OK) {
            return kInvalidInput;
        }
        image = subset_image.get();
    }

    AvifImagePtr scaled_image{nullptr, crabbyavif::crabby_avifImageDestroy};
    if (dstInfo.width() != image->width || dstInfo.height() != image->height) {
        scaled_image.reset(crabbyavif::crabby_avifImageCreateEmpty());
        result = crabbyavif::crabby_avifImageCopy(
                scaled_image.get(), image, crabbyavif::AVIF_PLANES_ALL);
        if (result != crabbyavif::AVIF_RESULT_OK) {
            return kInvalidInput;
        }
        image = scaled_image.get();
        result = crabbyavif::avifImageScale(
                image, dstInfo.width(), dstInfo.height(), &fAvifDecoder->diag);
        if (result != crabbyavif::AVIF_RESULT_OK) {
            return kInvalidInput;
        }
    }

    crabbyavif::avifRGBImage rgbImage;
    crabbyavif::avifRGBImageSetDefaults(&rgbImage, image);
    rgbImage.depth = plan.rgb_depth;
    switch (plan.rgb_format) {
        case 0: rgbImage.format = crabbyavif::AVIF_RGB_FORMAT_RGBA; break;
        case 1: rgbImage.format = crabbyavif::AVIF_RGB_FORMAT_BGRA; break;
        case 2: rgbImage.format = crabbyavif::AVIF_RGB_FORMAT_RGBA1010102; break;
        case 3: rgbImage.format = crabbyavif::AVIF_RGB_FORMAT_RGB565; break;
        case 4: rgbImage.format = crabbyavif::AVIF_RGB_FORMAT_GRAY; break;
        default: return kUnimplemented;
    }
    if (plan.is_float) {
        rgbImage.isFloat = crabbyavif::CRABBY_AVIF_TRUE;
    }

    rgbImage.pixels = static_cast<uint8_t*>(dst);
    rgbImage.rowBytes = dstRowBytes;
    rgbImage.chromaUpsampling = crabbyavif::AVIF_CHROMA_UPSAMPLING_FASTEST;
    rgbImage.alphaPremultiplied = plan.alpha_premultiplied ? crabbyavif::CRABBY_AVIF_TRUE
                                                           : crabbyavif::CRABBY_AVIF_FALSE;

    result = crabbyavif::avifImageYUVToRGB(image, &rgbImage);
    if (result != crabbyavif::AVIF_RESULT_OK) {
        return kInvalidInput;
    }

    *rowsDecoded = image->height;
    return kSuccess;
}

bool SkCrabbyAvifCodec::onGetGainmapCodec(SkGainmapInfo* info,
                                          std::unique_ptr<SkCodec>* gainmapCodec) {
    if (!gainmapCodec || !info || !fAvifDecoder->image || !fAvifDecoder->image->gainMap ||
        !PopulateGainmapInfo(*fAvifDecoder->image->gainMap, *fAvifDecoder->image, info)) {
        return false;
    }
    Result result;
    *gainmapCodec = SkCrabbyAvifCodec::MakeFromData(
            /*stream=*/nullptr, fData, &result, /*gainmapOnly=*/true);
    return static_cast<bool>(*gainmapCodec);
}

namespace SkAvifDecoder {
namespace CrabbyAvif {

bool IsAvif(const void* data, size_t len) { return SkCrabbyAvifCodec::IsAvif(data, len); }

std::unique_ptr<SkCodec> Decode(std::unique_ptr<SkStream> stream,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext) {
    SkCodec::Result resultStorage;
    if (!outResult) {
        outResult = &resultStorage;
    }
    return SkCrabbyAvifCodec::MakeFromStream(std::move(stream), outResult);
}

std::unique_ptr<SkCodec> Decode(sk_sp<const SkData> data,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext) {
    if (!data) {
        if (outResult) {
            *outResult = SkCodec::kInvalidInput;
        }
        return nullptr;
    }
    return Decode(SkMemoryStream::Make(std::move(data)), outResult, nullptr);
}

}  // namespace CrabbyAvif
}  // namespace SkAvifDecoder
