/*
 * Thin C++ bridge for `SkAndroidCodec`, `SkAndroidCodecAdapter`, `SkSampledCodec`.
 */

#include "include/codec/SkAndroidCodec.h"
#include "include/codec/SkCodec.h"
#include "include/codec/SkEncodedImageFormat.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypes.h"
#include "include/private/SkTemplates.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkAndroidCodecAdapter.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkSampledCodec.h"
#include "src/codec/SkSampler.h"
#include "src/core/SkColorPriv.h"
#include "src/rust_bridge/gen/skia_rs_codec_core.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>

class SkPngChunkReader;

namespace {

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

bool is_animated_webp_cb(const void* ctx) {
    return static_cast<const SkAndroidCodec*>(ctx)->codec()->getFrameCount() > 1;
}

ISize get_sampled_dims_cb(const void* ctx, int32_t sampleSize) {
    return to_rs_size(static_cast<const SkAndroidCodec*>(ctx)->getSampledDimensions(sampleSize));
}

}  // namespace

SkAndroidCodec::SkAndroidCodec(SkCodec* codec) : fInfo(codec->getInfo()), fCodec(codec) {}
SkAndroidCodec::~SkAndroidCodec() {}

std::unique_ptr<SkAndroidCodec> SkAndroidCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                               SkPngChunkReader* chunkReader) {
    return MakeFromCodec(SkCodec::MakeFromStream(std::move(stream), nullptr, chunkReader));
}

std::unique_ptr<SkAndroidCodec> SkAndroidCodec::MakeFromCodec(std::unique_ptr<SkCodec> codec) {
    if (!codec) {
        return nullptr;
    }
    int32_t kind = skia_rs_android_codec_select_kind(static_cast<int32_t>(codec->getEncodedFormat()));
    if (kind == 1) {
        return std::make_unique<SkSampledCodec>(codec.release());
    }
    if (kind == 2) {
        return std::make_unique<SkAndroidCodecAdapter>(codec.release());
    }
    return nullptr;
}

std::unique_ptr<SkAndroidCodec> SkAndroidCodec::MakeFromData(sk_sp<const SkData> data,
                                                             SkPngChunkReader* chunkReader) {
    return data ? MakeFromStream(SkMemoryStream::Make(std::move(data)), chunkReader) : nullptr;
}

SkColorType SkAndroidCodec::computeOutputColorType(SkColorType requestedColorType) {
    return static_cast<SkColorType>(skia_rs_android_codec_compute_output_color_type(
            static_cast<int32_t>(requestedColorType),
            static_cast<int32_t>(this->getInfo().colorType()),
            static_cast<int32_t>(this->getInfo().alphaType()),
            fCodec->getEncodedInfo().bitsPerComponent(),
            fCodec->getEncodedInfo().getColorDepth(),
            kPmColorIsBgra));
}

SkAlphaType SkAndroidCodec::computeOutputAlphaType(bool requestedUnpremul) {
    return static_cast<SkAlphaType>(skia_rs_android_codec_compute_output_alpha_type(
            static_cast<int32_t>(this->getInfo().alphaType()), requestedUnpremul));
}

sk_sp<SkColorSpace> SkAndroidCodec::computeOutputColorSpace(SkColorType outputColorType,
                                                            sk_sp<SkColorSpace> prefColorSpace) {
    if (!skia_rs_android_codec_supports_output_color_space(static_cast<int32_t>(outputColorType))) {
        return nullptr;
    }
    if (prefColorSpace) {
        return prefColorSpace;
    }
    if (const auto* colorProfile = fCodec->getEncodedInfo().colorProfile()) {
        return colorProfile->getAndroidOutputColorSpace();
    }
    return SkColorSpace::MakeSRGB();
}

int SkAndroidCodec::computeSampleSize(SkISize* desiredSize) const {
    SkASSERT(desiredSize);
    if (!desiredSize) {
        return 1;
    }
    ISize desired = to_rs_size(*desiredSize);
    int sampleSize = skia_rs_android_codec_compute_sample_size(
            to_rs_size(fCodec->dimensions()),
            &desired,
            fCodec->getEncodedFormat() == SkEncodedImageFormat::kWEBP,
            this,
            &is_animated_webp_cb,
            &get_sampled_dims_cb);
    *desiredSize = SkISize::Make(desired.width, desired.height);
    return sampleSize;
}

SkISize SkAndroidCodec::getSampledDimensions(int sampleSize) const {
    if (!skia_rs_android_codec_is_valid_sample_size(sampleSize)) {
        return {0, 0};
    }
    return (1 == sampleSize) ? fCodec->dimensions() : this->onGetSampledDimensions(sampleSize);
}

bool SkAndroidCodec::getSupportedSubset(SkIRect* desiredSubset) const {
    if (!desiredSubset ||
        !skia_rs_android_codec_is_valid_subset(
                to_rs_rect(*desiredSubset), to_rs_size(fCodec->dimensions()))) {
        return false;
    }
    return this->onGetSupportedSubset(desiredSubset);
}

SkISize SkAndroidCodec::getSampledSubsetDimensions(int sampleSize, const SkIRect& subset) const {
    if (!skia_rs_android_codec_is_valid_sample_size(sampleSize)) {
        return {0, 0};
    }
    SkIRect copySubset = subset;
    if (!this->getSupportedSubset(&copySubset) || copySubset != subset) {
        return {0, 0};
    }
    if (fCodec->dimensions() == subset.size()) {
        return this->getSampledDimensions(sampleSize);
    }
    return {skia_rs_android_codec_get_sampled_dimension(subset.width(), sampleSize),
            skia_rs_android_codec_get_sampled_dimension(subset.height(), sampleSize)};
}

SkCodec::Result SkAndroidCodec::getAndroidPixels(const SkImageInfo& requestInfo,
                                                 void* requestPixels,
                                                 size_t requestRowBytes,
                                                 const AndroidOptions* options) {
    AndroidOptions defaultOptions;
    if (!options) {
        options = &defaultOptions;
    }
    IRect subBuf{};
    AndroidPixelsValidation check = skia_rs_android_codec_validate_pixels(
            requestPixels != nullptr,
            requestRowBytes,
            requestInfo.minRowBytes(),
            to_rs_size(fCodec->dimensions()),
            opt_rs_rect(options->fSubset, &subBuf));
    if (check.result != static_cast<int32_t>(SkCodec::kSuccess)) {
        return static_cast<SkCodec::Result>(check.result);
    }
    if (check.strip_full_subset) {
        defaultOptions = *options;
        defaultOptions.fSubset = nullptr;
        options = &defaultOptions;
    }

    auto getPixelsFn = [&](const SkImageInfo& info,
                           void* pixels,
                           size_t rowBytes,
                           const SkCodec::Options& opts,
                           int requiredFrame) -> SkCodec::Result {
        SkAndroidCodec::AndroidOptions prevOpts(
                reinterpret_cast<const SkAndroidCodec::AndroidOptions&>(opts));
        prevOpts.fFrameIndex = requiredFrame;
        return this->getAndroidPixels(info, pixels, rowBytes, &prevOpts);
    };
    if (auto result = fCodec->handleFrameIndex(
                requestInfo, requestPixels, requestRowBytes, *options, getPixelsFn);
        result != SkCodec::kSuccess) {
        return result;
    }
    return this->onGetAndroidPixels(requestInfo, requestPixels, requestRowBytes, *options);
}

SkCodec::Result SkAndroidCodec::getAndroidPixels(const SkImageInfo& info,
                                                 void* pixels,
                                                 size_t rowBytes) {
    return this->getAndroidPixels(info, pixels, rowBytes, nullptr);
}

bool SkAndroidCodec::getGainmapAndroidCodec(SkGainmapInfo* info,
                                            std::unique_ptr<SkAndroidCodec>* outCodec) {
    if (!outCodec) {
        return fCodec->onGetGainmapCodec(info, nullptr);
    }
    std::unique_ptr<SkCodec> gainmapCodec;
    if (!fCodec->onGetGainmapCodec(info, &gainmapCodec)) {
        return false;
    }
    *outCodec = MakeFromCodec(std::move(gainmapCodec));
    return true;
}

bool SkAndroidCodec::getAndroidGainmap(SkGainmapInfo* info,
                                       std::unique_ptr<SkStream>* outGainmapImageStream) {
    return fCodec->onGetGainmapInfo(info, outGainmapImageStream);
}

SkAndroidCodecAdapter::SkAndroidCodecAdapter(SkCodec* codec) : INHERITED(codec) {}

SkISize SkAndroidCodecAdapter::onGetSampledDimensions(int sampleSize) const {
    return this->codec()->getScaledDimensions(
            skia_rs_android_codec_get_scale_from_sample_size(sampleSize));
}

bool SkAndroidCodecAdapter::onGetSupportedSubset(SkIRect* desiredSubset) const {
    return this->codec()->getValidSubset(desiredSubset);
}

SkCodec::Result SkAndroidCodecAdapter::onGetAndroidPixels(const SkImageInfo& info,
                                                          void* pixels,
                                                          size_t rowBytes,
                                                          const AndroidOptions& options) {
    return this->codec()->getPixels(info, pixels, rowBytes, &options);
}

SkSampledCodec::SkSampledCodec(SkCodec* codec) : INHERITED(codec) {}

SkISize SkSampledCodec::accountForNativeScaling(int* sampleSizePtr, int* nativeSampleSize) const {
    SkASSERT(*sampleSizePtr > 1);
    NativeScalingPlan plan = skia_rs_sampled_codec_plan_native_scaling(
            static_cast<int32_t>(this->codec()->getEncodedFormat()), *sampleSizePtr);
    *sampleSizePtr = plan.remaining_sample_size;
    if (nativeSampleSize) {
        *nativeSampleSize = plan.native_sample_size;
    }
    return plan.use_native_scale ? this->codec()->getScaledDimensions(plan.scale)
                                 : this->codec()->dimensions();
}

SkISize SkSampledCodec::onGetSampledDimensions(int sampleSize) const {
    const SkISize size = this->accountForNativeScaling(&sampleSize);
    return SkISize::Make(skia_rs_android_codec_get_sampled_dimension(size.width(), sampleSize),
                         skia_rs_android_codec_get_sampled_dimension(size.height(), sampleSize));
}

SkCodec::Result SkSampledCodec::onGetAndroidPixels(const SkImageInfo& info,
                                                   void* pixels,
                                                   size_t rowBytes,
                                                   const AndroidOptions& options) {
    const SkIRect* subset = options.fSubset;
    if (!subset || subset->size() == this->codec()->dimensions()) {
        return this->codec()->dimensionsSupported(info.dimensions())
                       ? this->codec()->getPixels(info, pixels, rowBytes, &options)
                       : this->sampledDecode(info, pixels, rowBytes, options);
    }

    int sampleSize = options.fSampleSize;
    SkISize scaledSize = this->getSampledDimensions(sampleSize);
    if (!this->codec()->dimensionsSupported(scaledSize)) {
        return this->sampledDecode(info, pixels, rowBytes, options);
    }

    ScaledSubsetPlan plan = skia_rs_sampled_codec_compute_scaled_subset(
            to_rs_rect(*subset), sampleSize, to_rs_size(info.dimensions()), to_rs_size(scaledSize));
    const int scaledSubsetHeight = info.height();
    const SkImageInfo scaledInfo = info.makeDimensions(scaledSize);

    AndroidOptions subsetOptions = options;
    SkIRect incSubset = from_rs_rect(plan.incremental_subset);
    subsetOptions.fSubset = &incSubset;
    const SkCodec::Result startResult =
            this->codec()->startIncrementalDecode(scaledInfo, pixels, rowBytes, &subsetOptions);
    if (SkCodec::kSuccess == startResult) {
        int rowsDecoded = 0;
        const SkCodec::Result incResult = this->codec()->incrementalDecode(&rowsDecoded);
        if (incResult == SkCodec::kIncompleteInput || incResult == SkCodec::kErrorInInput) {
            this->codec()->fillIncompleteImage(scaledInfo, pixels, rowBytes,
                                               this->codec()->options().fZeroInitialized,
                                               scaledSubsetHeight, rowsDecoded);
        }
        return incResult;
    } else if (startResult != SkCodec::kUnimplemented) {
        return startResult;
    }

    SkIRect scanSubset = from_rs_rect(plan.scanline_subset);
    subsetOptions.fSubset = &scanSubset;
    SkCodec::Result result = this->codec()->startScanlineDecode(scaledInfo, &subsetOptions);
    if (SkCodec::kSuccess != result) {
        return result;
    }
    if (!this->codec()->skipScanlines(plan.scaled_subset_y)) {
        this->codec()->fillIncompleteImage(
                info, pixels, rowBytes, options.fZeroInitialized, scaledSubsetHeight, 0);
        return SkCodec::kIncompleteInput;
    }
    return (this->codec()->getScanlines(pixels, scaledSubsetHeight, rowBytes) == scaledSubsetHeight)
                   ? SkCodec::kSuccess
                   : SkCodec::kIncompleteInput;
}

SkCodec::Result SkSampledCodec::sampledDecode(const SkImageInfo& info,
                                              void* pixels,
                                              size_t rowBytes,
                                              const AndroidOptions& options) {
    SkASSERT(options.fSampleSize > 1);
    int sampleSize = options.fSampleSize;
    int nativeSampleSize = 1;
    SkISize nativeSize = this->accountForNativeScaling(&sampleSize, &nativeSampleSize);

    IRect subBuf{};
    SampledDecodeParams params = skia_rs_sampled_codec_compute_decode_params(
            to_rs_size(nativeSize),
            to_rs_size(info.dimensions()),
            nativeSampleSize,
            opt_rs_rect(options.fSubset, &subBuf));

    const int sampleX = params.sample_x;
    const int sampleY = params.sample_y;
    const int dstHeight = info.height();
    const SkImageInfo nativeInfo = info.makeDimensions(nativeSize);

    {
        AndroidOptions incOpts = options;
        SkIRect incSub = from_rs_rect(params.incremental_subset);
        if (options.fSubset) {
            incOpts.fSubset = &incSub;
        }
        const SkCodec::Result startResult =
                this->codec()->startIncrementalDecode(nativeInfo, pixels, rowBytes, &incOpts);
        if (SkCodec::kSuccess == startResult) {
            SkSampler* sampler = this->codec()->getSampler(true);
            if (!sampler) {
                return SkCodec::kUnimplemented;
            }
            if (sampler->setSampleX(sampleX) != info.width() ||
                skia_rs_android_codec_get_sampled_dimension(params.subset_height, sampleY) !=
                        dstHeight) {
                return SkCodec::kInvalidScale;
            }
            sampler->setSampleY(sampleY);
            int rowsDecoded = 0;
            const SkCodec::Result incResult = this->codec()->incrementalDecode(&rowsDecoded);
            if (incResult == SkCodec::kIncompleteInput || incResult == SkCodec::kErrorInInput) {
                this->codec()->fillIncompleteImage(info, pixels, rowBytes,
                                                   this->codec()->options().fZeroInitialized,
                                                   dstHeight, rowsDecoded);
            }
            return incResult;
        } else if (startResult == SkCodec::kIncompleteInput ||
                   startResult == SkCodec::kErrorInInput) {
            return SkCodec::kInvalidInput;
        } else if (startResult != SkCodec::kUnimplemented) {
            return startResult;
        }
    }

    AndroidOptions sampledOpts = options;
    SkIRect scanSub = from_rs_rect(params.scanline_subset);
    if (options.fSubset) {
        sampledOpts.fSubset = &scanSub;
    }
    SkCodec::Result result = this->codec()->startScanlineDecode(nativeInfo, &sampledOpts);
    if (SkCodec::kIncompleteInput == result || SkCodec::kErrorInInput == result) {
        return SkCodec::kInvalidInput;
    } else if (SkCodec::kSuccess != result) {
        return result;
    }

    SkSampler* sampler = this->codec()->getSampler(true);
    if (!sampler) {
        return SkCodec::kInternalError;
    }
    if (sampler->setSampleX(sampleX) != info.width() ||
        skia_rs_android_codec_get_sampled_dimension(params.subset_height, sampleY) != dstHeight) {
        return SkCodec::kInvalidScale;
    }

    switch (this->codec()->getScanlineOrder()) {
        case SkCodec::kTopDown_SkScanlineOrder: {
            if (!this->codec()->skipScanlines(params.start_y)) {
                this->codec()->fillIncompleteImage(
                        info, pixels, rowBytes, options.fZeroInitialized, dstHeight, 0);
                return SkCodec::kIncompleteInput;
            }
            void* pixelPtr = pixels;
            for (int y = 0; y < dstHeight; ++y) {
                if (1 != this->codec()->getScanlines(pixelPtr, 1, rowBytes) ||
                    (y < dstHeight - 1 && !this->codec()->skipScanlines(sampleY - 1))) {
                    this->codec()->fillIncompleteImage(
                            info, pixels, rowBytes, options.fZeroInitialized, dstHeight, y + 1);
                    return SkCodec::kIncompleteInput;
                }
                pixelPtr = SkTAddOffset<void>(pixelPtr, rowBytes);
            }
            return SkCodec::kSuccess;
        }
        case SkCodec::kBottomUp_SkScanlineOrder: {
            int y = 0;
            for (; y < nativeSize.height(); ++y) {
                int srcY = this->codec()->nextScanline();
                if (skia_rs_sampled_codec_is_coord_necessary(srcY, sampleY, dstHeight)) {
                    void* ptr = SkTAddOffset<void>(
                            pixels, rowBytes * skia_rs_sampled_codec_get_dst_coord(srcY, sampleY));
                    if (1 != this->codec()->getScanlines(ptr, 1, rowBytes)) {
                        break;
                    }
                } else if (!this->codec()->skipScanlines(1)) {
                    break;
                }
            }
            if (nativeSize.height() == y) {
                return SkCodec::kSuccess;
            }
            const SkImageInfo fillInfo = info.makeWH(info.width(), 1);
            for (; y < nativeSize.height(); ++y) {
                int srcY = this->codec()->outputScanline(y);
                if (skia_rs_sampled_codec_is_coord_necessary(srcY, sampleY, dstHeight)) {
                    void* rowPtr = SkTAddOffset<void>(
                            pixels, rowBytes * skia_rs_sampled_codec_get_dst_coord(srcY, sampleY));
                    SkSampler::Fill(fillInfo, rowPtr, rowBytes, options.fZeroInitialized);
                }
            }
            return SkCodec::kIncompleteInput;
        }
        default:
            SkASSERT(false);
            return SkCodec::kUnimplemented;
    }
}
