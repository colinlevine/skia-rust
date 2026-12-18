/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-android-ndk` (Sub-Phase 6B P6B.7):
//   - src/ports/SkLog_android.cpp
//   - src/ports/SkNDKConversions.cpp
//   - src/ports/SkImageEncoder_NDK.cpp
//   - src/ports/SkImageGeneratorNDK.cpp
//   - src/ports/SkFontMgr_android_ndk.cpp

#include "include/private/SkFeatures.h"
#include "src/rust_bridge/gen/skia_rs_android_ndk.h"

// ============================================================================
// 1. Android Logging (`src/ports/SkLog_android.cpp`)
// ============================================================================
#if defined(SK_BUILD_FOR_ANDROID)

#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"

#include <cstdarg>
#include <cstdio>

#ifdef LOG_TAG
  #undef LOG_TAG
#endif
#define LOG_TAG "skia"
#include <android/log.h>

// Print debug output to stdout as well. This is useful for command line
// applications.
bool gSkDebugToStdOut = false;

void SkLogVAList(SkLogPriority priority, const char format[], va_list args) {
#if defined(SK_IN_RENDERENGINE)
    constexpr bool kInRenderEngine = true;
#else
    constexpr bool kInRenderEngine = false;
#endif
    const AndroidNdkLogDispatchPlan plan = skia_rs_android_ndk_plan_log_dispatch(
            static_cast<int32_t>(priority), gSkDebugToStdOut, kInRenderEngine);

    if (plan.echo_to_stdout) {
        va_list args_copy;
        va_copy(args_copy, args);
        vprintf(format, args_copy);
        va_end(args_copy);
        fflush(stdout);
    }

    __android_log_vprint(plan.android_priority, LOG_TAG, format, args);
}

#endif  // defined(SK_BUILD_FOR_ANDROID)

// ============================================================================
// 2. NDK Conversions, Image Encoder & Image Generator (`optional("ndk_images")`)
// ============================================================================
#if defined(SK_ENABLE_NDK_IMAGES)

#include "include/core/SkBitmap.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkImageGenerator.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkStream.h"
#include "include/encode/SkJpegEncoder.h"
#include "include/encode/SkPngEncoder.h"
#include "include/encode/SkWebpEncoder.h"
#include "include/ports/SkImageGeneratorNDK.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTo.h"
#include "src/encode/SkImageEncoderPriv.h"
#include "src/image/SkImage_Base.h"
#include "src/ports/SkNDKConversions.h"

#include <android/bitmap.h>
#include <android/data_space.h>
#include <android/imagedecoder.h>

#include <cstdint>
#include <memory>
#include <utility>

namespace {

AndroidNdkDataSpace ndk_dataspace_to_ffi(ADataSpace ds) {
    switch (ds) {
        case ADATASPACE_SRGB:         return AndroidNdkDataSpace_Srgb;
        case ADATASPACE_SCRGB:        return AndroidNdkDataSpace_Scrgb;
        case ADATASPACE_SCRGB_LINEAR: return AndroidNdkDataSpace_ScrgbLinear;
        case ADATASPACE_SRGB_LINEAR:  return AndroidNdkDataSpace_SrgbLinear;
        case ADATASPACE_ADOBE_RGB:    return AndroidNdkDataSpace_AdobeRgb;
        case ADATASPACE_DISPLAY_P3:   return AndroidNdkDataSpace_DisplayP3;
        case ADATASPACE_BT2020:       return AndroidNdkDataSpace_Bt2020;
        case ADATASPACE_BT709:        return AndroidNdkDataSpace_Bt709;
        case ADATASPACE_DCI_P3:       return AndroidNdkDataSpace_DciP3;
        default:                      return AndroidNdkDataSpace_Unknown;
    }
}

ADataSpace ndk_dataspace_from_ffi(AndroidNdkDataSpace ds) {
    switch (ds) {
        case AndroidNdkDataSpace_Srgb:        return ADATASPACE_SRGB;
        case AndroidNdkDataSpace_Scrgb:       return ADATASPACE_SCRGB;
        case AndroidNdkDataSpace_ScrgbLinear: return ADATASPACE_SCRGB_LINEAR;
        case AndroidNdkDataSpace_SrgbLinear:  return ADATASPACE_SRGB_LINEAR;
        case AndroidNdkDataSpace_AdobeRgb:    return ADATASPACE_ADOBE_RGB;
        case AndroidNdkDataSpace_DisplayP3:   return ADATASPACE_DISPLAY_P3;
        case AndroidNdkDataSpace_Bt2020:      return ADATASPACE_BT2020;
        case AndroidNdkDataSpace_Bt709:       return ADATASPACE_BT709;
        case AndroidNdkDataSpace_DciP3:       return ADATASPACE_DCI_P3;
        default:                              return ADATASPACE_UNKNOWN;
    }
}

AndroidBitmapCompressFormat ndk_compress_format_from_ffi(AndroidNdkCompressFormat fmt) {
    switch (fmt) {
        case AndroidNdkCompressFormat_Png:          return ANDROID_BITMAP_COMPRESS_FORMAT_PNG;
        case AndroidNdkCompressFormat_WebpLossless: return ANDROID_BITMAP_COMPRESS_FORMAT_WEBP_LOSSLESS;
        case AndroidNdkCompressFormat_WebpLossy:    return ANDROID_BITMAP_COMPRESS_FORMAT_WEBP_LOSSY;
        default:                                    return ANDROID_BITMAP_COMPRESS_FORMAT_JPEG;
    }
}

AndroidNdkDecodeStatus ndk_decode_status_to_ffi(int result) {
    switch (result) {
        case ANDROID_IMAGE_DECODER_SUCCESS:    return AndroidNdkDecodeStatus_Success;
        case ANDROID_IMAGE_DECODER_INCOMPLETE: return AndroidNdkDecodeStatus_Incomplete;
        case ANDROID_IMAGE_DECODER_ERROR:      return AndroidNdkDecodeStatus_Error;
        default:                               return AndroidNdkDecodeStatus_Other;
    }
}

}  // anonymous namespace

namespace SkNDKConversions {

AndroidBitmapFormat toAndroidBitmapFormat(SkColorType colorType) {
    return static_cast<AndroidBitmapFormat>(
            skia_rs_android_ndk_to_bitmap_format(static_cast<int32_t>(colorType)));
}

uint32_t toAndroidBitmapAlphaFlags(SkAlphaType alphaType) {
    const AndroidNdkAlphaFlagsOut out =
            skia_rs_android_ndk_to_bitmap_alpha_flags(static_cast<int32_t>(alphaType));
    if (!out.valid) {
        SkDEBUGFAIL("unspecified alphaType");
    }
    return out.flags;
}

SkColorType toColorType(AndroidBitmapFormat format) {
    return static_cast<SkColorType>(
            skia_rs_android_ndk_to_color_type(static_cast<int32_t>(format)));
}

ADataSpace toDataSpace(SkColorSpace* cs) {
    AndroidNdkTransferFn tf{};
    AndroidNdkMatrix3x3 gamut{};
    bool hasNumericalAndXyz = false;
    if (cs) {
        skcms_TransferFunction skTf;
        skcms_Matrix3x3 skGamut;
        if (cs->isNumericalTransferFn(&skTf) && cs->toXYZD50(&skGamut)) {
            hasNumericalAndXyz = true;
            tf = {skTf.g, skTf.a, skTf.b, skTf.c, skTf.d, skTf.e, skTf.f};
            gamut = {
                skGamut.vals[0][0], skGamut.vals[0][1], skGamut.vals[0][2],
                skGamut.vals[1][0], skGamut.vals[1][1], skGamut.vals[1][2],
                skGamut.vals[2][0], skGamut.vals[2][1], skGamut.vals[2][2],
            };
        }
    }
    const AndroidNdkDataSpace ds =
            skia_rs_android_ndk_to_data_space(cs == nullptr, hasNumericalAndXyz, tf, gamut);
    return ndk_dataspace_from_ffi(ds);
}

sk_sp<SkColorSpace> toColorSpace(ADataSpace dataSpace) {
    AndroidNdkTransferFn tf{};
    AndroidNdkMatrix3x3 gamut{};
    if (!skia_rs_android_ndk_to_color_space(ndk_dataspace_to_ffi(dataSpace), &tf, &gamut)) {
        return nullptr;
    }
    const skcms_TransferFunction skTf = {tf.g, tf.a, tf.b, tf.c, tf.d, tf.e, tf.f};
    const skcms_Matrix3x3 skGamut = {{
        {gamut.m00, gamut.m01, gamut.m02},
        {gamut.m10, gamut.m11, gamut.m12},
        {gamut.m20, gamut.m21, gamut.m22},
    }};
    return SkColorSpace::MakeRGB(skTf, skGamut);
}

}  // namespace SkNDKConversions

// --- SkImageEncoder_NDK ---

namespace {

AndroidBitmapInfo info_for_pixmap(const SkPixmap& pmap) {
    const AndroidNdkBitmapInfoSpec spec = skia_rs_android_ndk_build_encoder_bitmap_info(
            pmap.width(),
            pmap.height(),
            pmap.rowBytes(),
            static_cast<int32_t>(pmap.colorType()),
            static_cast<int32_t>(pmap.alphaType()));
    if (!spec.alpha_valid) {
        SkDEBUGFAIL("unspecified alphaType");
    }
    AndroidBitmapInfo info {
        .width  = spec.width,
        .height = spec.height,
        .stride = spec.stride,
        .format = spec.format,
        .flags  = spec.alpha_flags,
    };
    return info;
}

bool write_image_to_stream(SkWStream* stream,
                           const SkPixmap& pmap,
                           AndroidBitmapCompressFormat androidFormat,
                           int quality) {
    AndroidBitmapInfo info = info_for_pixmap(pmap);
    auto write_to_stream = [](void* userContext, const void* data, size_t size) {
        return reinterpret_cast<SkWStream*>(userContext)->write(data, size);
    };
    return ANDROID_BITMAP_RESULT_SUCCESS ==
           AndroidBitmap_compress(&info,
                                  SkNDKConversions::toDataSpace(pmap.colorSpace()),
                                  pmap.addr(),
                                  androidFormat,
                                  quality,
                                  reinterpret_cast<void*>(stream),
                                  write_to_stream);
}

}  // anonymous namespace

namespace SkPngEncoder {
std::unique_ptr<SkEncoder> Make(SkWStream*, const SkPixmap&, const Options&) {
    SkDEBUGFAIL("Making an encoder is not supported via the NDK");
    return nullptr;
}

bool Encode(SkWStream* dst, const SkPixmap& src, const Options& options) {
    return write_image_to_stream(dst,
                                 src,
                                 ANDROID_BITMAP_COMPRESS_FORMAT_PNG,
                                 skia_rs_android_ndk_png_encode_quality());
}

sk_sp<SkData> Encode(const SkPixmap& src, const Options& options) {
    SkDynamicMemoryWStream stream;
    return Encode(&stream, src, options) ? stream.detachAsData() : nullptr;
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
}  // namespace SkPngEncoder

namespace SkJpegEncoder {
bool Encode(SkWStream* dst, const SkPixmap& src, const Options& options) {
    return write_image_to_stream(dst, src, ANDROID_BITMAP_COMPRESS_FORMAT_JPEG, options.fQuality);
}

sk_sp<SkData> Encode(const SkPixmap& src, const Options& options) {
    SkDynamicMemoryWStream stream;
    return Encode(&stream, src, options) ? stream.detachAsData() : nullptr;
}

bool Encode(SkWStream*, const SkYUVAPixmaps&, const SkColorSpace*, const Options&) {
    SkDEBUGFAIL("encoding a YUVA pixmap is not supported via the NDK");
    return false;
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

std::unique_ptr<SkEncoder> Make(SkWStream*, const SkPixmap&, const Options&) {
    SkDEBUGFAIL("Making an encoder is not supported via the NDK");
    return nullptr;
}

std::unique_ptr<SkEncoder> Make(SkWStream*,
                                const SkYUVAPixmaps&,
                                const SkColorSpace*,
                                const Options&) {
    SkDEBUGFAIL("Making an encoder is not supported via the NDK");
    return nullptr;
}
}  // namespace SkJpegEncoder

namespace SkWebpEncoder {
bool Encode(SkWStream* dst, const SkPixmap& src, const Options& options) {
    const AndroidNdkCompressFormat fmt = skia_rs_android_ndk_select_webp_compress_format(
            options.fCompression == Compression::kLossless);
    return write_image_to_stream(dst, src, ndk_compress_format_from_ffi(fmt), options.fQuality);
}

sk_sp<SkData> Encode(const SkPixmap& src, const Options& options) {
    SkDynamicMemoryWStream stream;
    return Encode(&stream, src, options) ? stream.detachAsData() : nullptr;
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

bool EncodeAnimated(SkWStream*, SkSpan<const SkEncoder::Frame>, const Options&) {
    SkDEBUGFAIL("Encoding Animated WebP images is not supported with the NDK.");
    return false;
}
}  // namespace SkWebpEncoder

// --- SkImageGeneratorNDK ---

namespace {

static bool ndk_decoder_ok(int result) {
    return result == ANDROID_IMAGE_DECODER_SUCCESS;
}

static bool set_android_bitmap_format(AImageDecoder* decoder, SkColorType colorType) {
    auto format = SkNDKConversions::toAndroidBitmapFormat(colorType);
    return ndk_decoder_ok(AImageDecoder_setAndroidBitmapFormat(decoder, format));
}

static SkColorType decoder_color_type(AImageDecoder* decoder,
                                      const AImageDecoderHeaderInfo* headerInfo) {
    if (set_android_bitmap_format(decoder, kGray_8_SkColorType)) {
        return kGray_8_SkColorType;
    }
    auto format = static_cast<AndroidBitmapFormat>(
            AImageDecoderHeaderInfo_getAndroidBitmapFormat(headerInfo));
    return SkNDKConversions::toColorType(format);
}

static sk_sp<SkColorSpace> get_default_color_space(const AImageDecoderHeaderInfo* headerInfo) {
    auto dataSpace = static_cast<ADataSpace>(AImageDecoderHeaderInfo_getDataSpace(headerInfo));
    if (auto cs = SkNDKConversions::toColorSpace(dataSpace)) {
        return cs;
    }
    return SkColorSpace::MakeSRGB();
}

static bool set_target_size(AImageDecoder* decoder,
                            const SkISize& size,
                            const SkISize targetSize) {
    const AImageDecoderHeaderInfo* headerInfo = AImageDecoder_getHeaderInfo(decoder);
    const char* mimeType = AImageDecoderHeaderInfo_getMimeType(headerInfo);
    const AndroidNdkTargetSizePlan plan = skia_rs_android_ndk_image_gen_plan_target_size(
            size.width(), size.height(), targetSize.width(), targetSize.height(), mimeType);
    switch (plan) {
        case AndroidNdkTargetSizePlan_ExactMatch:
        case AndroidNdkTargetSizePlan_AllowWebpDownscale:
            break;
        case AndroidNdkTargetSizePlan_CheckJpegSampleSizes: {
            bool supported = false;
            for (int sampleSize : {2, 4, 8}) {
                int32_t width = 0;
                int32_t height = 0;
                if (ndk_decoder_ok(
                            AImageDecoder_computeSampledSize(decoder, sampleSize, &width, &height))
                    && targetSize == SkISize::Make(width, height)) {
                    supported = true;
                    break;
                }
            }
            if (!supported) {
                return false;
            }
            break;
        }
        default:
            return false;
    }
    return ndk_decoder_ok(
            AImageDecoder_setTargetSize(decoder, targetSize.width(), targetSize.height()));
}

class ImageGeneratorNDK : public SkImageGenerator {
public:
    ImageGeneratorNDK(const SkImageInfo& info, sk_sp<const SkData> data, AImageDecoder* decoder)
            : INHERITED(info)
            , fData(std::move(data))
            , fDecoder(decoder)
            , fState(skia_rs_android_ndk_image_gen_create()) {
        SkASSERT(fDecoder);
    }

    ~ImageGeneratorNDK() override {
        AImageDecoder_delete(fDecoder);
        skia_rs_android_ndk_image_gen_destroy(fState);
    }

protected:
    sk_sp<const SkData> onRefEncodedData() override { return fData; }

    bool onGetPixels(const SkImageInfo& info,
                     void* pixels,
                     size_t rowBytes,
                     const Options& opts) override {
        const AImageDecoderHeaderInfo* headerInfo = AImageDecoder_getHeaderInfo(fDecoder);
        const auto defaultDataSpace =
                static_cast<ADataSpace>(AImageDecoderHeaderInfo_getDataSpace(headerInfo));

        const AndroidNdkDataSpaceAction dsAction =
                skia_rs_android_ndk_image_gen_plan_data_space(
                        fState,
                        info.colorSpace() != nullptr,
                        ndk_dataspace_to_ffi(defaultDataSpace));
        switch (dsAction) {
            case AndroidNdkDataSpaceAction_SetRequested:
                if (!ndk_decoder_ok(AImageDecoder_setDataSpace(
                            fDecoder, SkNDKConversions::toDataSpace(info.colorSpace())))) {
                    return false;
                }
                skia_rs_android_ndk_image_gen_commit_data_space(fState, true);
                break;
            case AndroidNdkDataSpaceAction_RecreateDecoder: {
                AImageDecoder* decoder = nullptr;
                if (!ndk_decoder_ok(
                            AImageDecoder_createFromBuffer(fData->data(), fData->size(), &decoder))) {
                    return false;
                }
                AImageDecoder_delete(fDecoder);
                fDecoder = decoder;
                skia_rs_android_ndk_image_gen_commit_data_space(fState, false);
                break;
            }
            case AndroidNdkDataSpaceAction_ResetToDefault:
                if (!ndk_decoder_ok(AImageDecoder_setDataSpace(fDecoder, defaultDataSpace))) {
                    return false;
                }
                skia_rs_android_ndk_image_gen_commit_data_space(fState, false);
                break;
            case AndroidNdkDataSpaceAction_KeepCurrent:
                break;
        }

        if (!set_android_bitmap_format(fDecoder, info.colorType())) {
            return false;
        }

        const AndroidNdkAlphaAction alphaAction = skia_rs_android_ndk_image_gen_plan_alpha(
                static_cast<int32_t>(info.alphaType()),
                static_cast<int32_t>(this->getInfo().alphaType()));
        switch (alphaAction) {
            case AndroidNdkAlphaAction_Reject:
                return false;
            case AndroidNdkAlphaAction_RequireUnpremultiplied:
                if (!ndk_decoder_ok(AImageDecoder_setUnpremultipliedRequired(fDecoder, true))) {
                    return false;
                }
                break;
            case AndroidNdkAlphaAction_KeepDefault:
                break;
        }

        if (!set_target_size(fDecoder, this->getInfo().dimensions(), info.dimensions())) {
            return false;
        }

        const auto byteSize = info.computeByteSize(rowBytes);
        const int decodeRes = AImageDecoder_decodeImage(fDecoder, pixels, rowBytes, byteSize);
        return skia_rs_android_ndk_image_gen_is_decode_acceptable(
                ndk_decode_status_to_ffi(decodeRes));
    }

private:
    sk_sp<const SkData>            fData;
    AImageDecoder*                 fDecoder;
    AndroidNdkImageGeneratorState* fState;

    using INHERITED = SkImageGenerator;
};

}  // anonymous namespace

std::unique_ptr<SkImageGenerator> SkImageGeneratorNDK::MakeFromEncodedNDK(
        sk_sp<const SkData> data) {
    if (!data) {
        return nullptr;
    }

    AImageDecoder* rawDecoder = nullptr;
    if (!ndk_decoder_ok(AImageDecoder_createFromBuffer(data->data(), data->size(), &rawDecoder))) {
        return nullptr;
    }

    const AImageDecoderHeaderInfo* headerInfo = AImageDecoder_getHeaderInfo(rawDecoder);
    int32_t width  = AImageDecoderHeaderInfo_getWidth(headerInfo);
    int32_t height = AImageDecoderHeaderInfo_getHeight(headerInfo);
    SkColorType ct = decoder_color_type(rawDecoder, headerInfo);
    SkAlphaType at = static_cast<SkAlphaType>(
            skia_rs_android_ndk_image_gen_initial_alpha_type(
                    static_cast<uint32_t>(AImageDecoderHeaderInfo_getAlphaFlags(headerInfo))));
    auto imageInfo = SkImageInfo::Make(width, height, ct, at, get_default_color_space(headerInfo));
    return std::unique_ptr<SkImageGenerator>(
            new ImageGeneratorNDK(imageInfo, std::move(data), rawDecoder));
}

#endif  // defined(SK_ENABLE_NDK_IMAGES)

// ============================================================================
// 3. Android NDK Font Manager (`src/ports/SkFontMgr_android_ndk.cpp`)
// ============================================================================
#if defined(SK_FONTMGR_ANDROID_NDK_AVAILABLE)

#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontScanner.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/ports/SkFontMgr_android_ndk.h"
#include "include/private/SkAssert.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkSharedMutex.h"
#include "src/core/SkTHash.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/ports/SkFontMgr_android_parser.h"
#include "src/ports/SkTypeface_proxy.h"

#include <unicode/uchar.h>
#include <unicode/ustring.h>

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <string_view>
#include <vector>

#if defined(SK_BUILD_FOR_ANDROID)
#include <android/api-level.h>
#else
#define __ANDROID_API__ 0
#define __ANDROID_API_Q__ 29
#define __ANDROID_API_R__ 30
#define __ANDROID_API_S__ 31
static int android_get_device_api_level() { return __ANDROID_API__; }
#endif

#define SK_ANDROID_NDK_FONT_API_EXISTS __ANDROID_API_Q__

#if __ANDROID_API__ >= SK_ANDROID_NDK_FONT_API_EXISTS
#include <android/font.h>
#include <android/font_matcher.h>
#include <android/system_fonts.h>
#endif

#include <dlfcn.h>

struct AFont;
struct ASystemFontIterator;

namespace {

using namespace skia_private;

inline AndroidNdkFontStyle to_ffi_style(const SkFontStyle& s) {
    return AndroidNdkFontStyle{s.weight(), s.width(), static_cast<uint8_t>(s.slant())};
}

inline SkFontStyle from_ffi_style(const AndroidNdkFontStyle& s) {
    return SkFontStyle(s.weight, s.width, static_cast<SkFontStyle::Slant>(s.slant));
}

namespace ndk_variation {
using Coordinate = SkFontArguments::VariationPosition::Coordinate;
using Storage = AutoSTArray<4, Coordinate>;

static SkSpan<Coordinate> Get(const SkTypeface& typeface, Storage& storage) {
    if (storage.size() < Storage::kCount) {
        storage.reset(Storage::kCount);
    }
    int numAxes = typeface.getVariationDesignPosition(SkSpan(storage));
    if (SkToInt(storage.size()) < numAxes) {
        storage.reset(numAxes);
        numAxes = typeface.getVariationDesignPosition(SkSpan(storage));
    }
    if (numAxes < 0) {
        numAxes = 0;
    }
    return SkSpan(storage.data(), numAxes);
}

static void NormalizeAndSort(SkSpan<Coordinate> variation,
                             AutoSTArray<4, AndroidNdkVariationCoord>& outFfi) {
    outFfi.reset(variation.size());
    for (size_t i = 0; i < variation.size(); ++i) {
        outFfi[i] = {variation[i].axis, variation[i].value};
    }
    skia_rs_android_ndk_normalize_sort_variations(outFfi.data(), outFfi.size());
}

}  // namespace ndk_variation

struct AndroidFontAPI {
    ASystemFontIterator* (*ASystemFontIterator_open)();
    void (*ASystemFontIterator_close)(ASystemFontIterator*);
    AFont* (*ASystemFontIterator_next)(ASystemFontIterator*);

    void (*AFont_close)(AFont*);
    const char* (*AFont_getFontFilePath)(const AFont*);
    uint16_t (*AFont_getWeight)(const AFont*);
    bool (*AFont_isItalic)(const AFont*);
    const char* (*AFont_getLocale)(const AFont*);
    size_t (*AFont_getCollectionIndex)(const AFont*);
    size_t (*AFont_getAxisCount)(const AFont*);
    uint32_t (*AFont_getAxisTag)(const AFont*, uint32_t axisIndex);
    float (*AFont_getAxisValue)(const AFont*, uint32_t axisIndex);

#if __ANDROID_API__ >= SK_ANDROID_NDK_FONT_API_EXISTS
    static std::optional<AndroidFontAPI> Make() {
        static AndroidFontAPI api {
            ::ASystemFontIterator_open,
            ::ASystemFontIterator_close,
            ::ASystemFontIterator_next,
            ::AFont_close,
            ::AFont_getFontFilePath,
            ::AFont_getWeight,
            ::AFont_isItalic,
            ::AFont_getLocale,
            ::AFont_getCollectionIndex,
            ::AFont_getAxisCount,
            ::AFont_getAxisTag,
            ::AFont_getAxisValue,
        };
        if (!skia_rs_android_ndk_font_api_supported(android_get_device_api_level())) {
            return std::nullopt;
        }
        return api;
    }
#else
private:
    AndroidFontAPI() {}
    std::unique_ptr<void, SkFunctionObject<dlclose>> self;
public:
    AndroidFontAPI(const AndroidFontAPI&) = delete;
    AndroidFontAPI& operator=(const AndroidFontAPI&) = delete;
    AndroidFontAPI(AndroidFontAPI&&) = default;
    AndroidFontAPI& operator=(AndroidFontAPI&&) = default;

    static std::optional<AndroidFontAPI> Make() {
        if (!skia_rs_android_ndk_font_api_supported(android_get_device_api_level())) {
            return std::nullopt;
        }
        AndroidFontAPI api;
        api.self.reset(dlopen("libandroid.so", RTLD_LAZY | RTLD_LOCAL));
        if (!api.self) {
            return std::nullopt;
        }
#define SK_DLSYM_ANDROID_FONT_API(NAME)                          \
        do {                                                     \
            *(void**)(&api.NAME) = dlsym(api.self.get(), #NAME); \
            if (!api.NAME) {                                     \
                return std::nullopt;                             \
            }                                                    \
        } while (0)
        SK_DLSYM_ANDROID_FONT_API(ASystemFontIterator_open);
        SK_DLSYM_ANDROID_FONT_API(ASystemFontIterator_close);
        SK_DLSYM_ANDROID_FONT_API(ASystemFontIterator_next);
        SK_DLSYM_ANDROID_FONT_API(AFont_close);
        SK_DLSYM_ANDROID_FONT_API(AFont_getFontFilePath);
        SK_DLSYM_ANDROID_FONT_API(AFont_getWeight);
        SK_DLSYM_ANDROID_FONT_API(AFont_isItalic);
        SK_DLSYM_ANDROID_FONT_API(AFont_getLocale);
        SK_DLSYM_ANDROID_FONT_API(AFont_getCollectionIndex);
        SK_DLSYM_ANDROID_FONT_API(AFont_getAxisCount);
        SK_DLSYM_ANDROID_FONT_API(AFont_getAxisTag);
        SK_DLSYM_ANDROID_FONT_API(AFont_getAxisValue);
#undef SK_DLSYM_ANDROID_FONT_API
        return api;
    }
#endif
};

struct AndroidIcuAPI {
    SkString casefold(SkSpan<const char> s) const {
        return fHasICU ? this->icuCaseFold(s) : this->rustCaseFold(s);
    }

private:
    int32_t (*u_strFoldCase)(UChar* dest, int32_t destCapacity, const UChar* src, int32_t srcLength,
                             uint32_t options, UErrorCode* pErrorCode) = nullptr;
    UChar* (*u_strFromUTF8)(UChar* dest, int32_t destCapacity, int32_t* pDestLength,
                            const char* src, int32_t srcLength, UErrorCode* pErrorCode) = nullptr;
    char* (*u_strToUTF8)(char* dest, int32_t destCapacity, int32_t* pDestLength,
                         const UChar* src, int32_t srcLength, UErrorCode* pErrorCode) = nullptr;
    bool fHasICU = false;

    SkString rustCaseFold(SkSpan<const char> s) const {
        AndroidNdkBytes bytes = skia_rs_android_ndk_simple_case_fold(
                reinterpret_cast<const uint8_t*>(s.data()), s.size());
        SkString ret(reinterpret_cast<const char*>(bytes.ptr), bytes.len);
        skia_rs_android_ndk_free_bytes(bytes);
        return ret;
    }

    SkString icuCaseFold(SkSpan<const char> s) const {
        if (!SkTFitsIn<int32_t>(s.size())) {
            return SkString(s.data(), s.size());
        }
        using Storage = AutoSTMalloc<32, UChar>;
        UErrorCode error = U_ZERO_ERROR;

        int32_t uStrSize = 0;
        Storage uStr(Storage::kCount);
        this->u_strFromUTF8(uStr, Storage::kCount, &uStrSize, s.data(), s.size(), &error);
        if (error == U_BUFFER_OVERFLOW_ERROR) {
            error = U_ZERO_ERROR;
        }
        if (U_FAILURE(error)) {
            return SkString(s.data(), s.size());
        }
        if (SkTo<int32_t>(Storage::kCount) < uStrSize) {
            uStr.reset(uStrSize);
            int32_t prev = uStrSize;
            this->u_strFromUTF8(uStr, uStrSize, &uStrSize, s.data(), s.size(), &error);
            if (U_FAILURE(error) || prev < uStrSize) {
                return SkString(s.data(), s.size());
            }
        }

        Storage uStrFolded(Storage::kCount);
        int32_t uStrFoldedSize = this->u_strFoldCase(
                uStrFolded, Storage::kCount, uStr, uStrSize, U_FOLD_CASE_EXCLUDE_SPECIAL_I, &error);
        if (error == U_BUFFER_OVERFLOW_ERROR) {
            error = U_ZERO_ERROR;
        }
        if (U_FAILURE(error)) {
            return SkString(s.data(), s.size());
        }
        if (SkTo<int32_t>(Storage::kCount) < uStrFoldedSize) {
            uStrFolded.reset(uStrFoldedSize);
            int32_t prev = uStrFoldedSize;
            uStrFoldedSize = this->u_strFoldCase(
                    uStrFolded, uStrFoldedSize, uStr, uStrSize, U_FOLD_CASE_EXCLUDE_SPECIAL_I, &error);
            if (U_FAILURE(error) || prev < uStrFoldedSize) {
                return SkString(s.data(), s.size());
            }
        }

        SkString ret;
        int32_t retSize = 0;
        this->u_strToUTF8(nullptr, 0, &retSize, uStrFolded, uStrFoldedSize, &error);
        if (error == U_BUFFER_OVERFLOW_ERROR) {
            error = U_ZERO_ERROR;
        }
        if (U_FAILURE(error)) {
            return SkString(s.data(), s.size());
        }
        ret.resize(retSize);
        int32_t prev = retSize;
        this->u_strToUTF8(ret.data(), retSize, &retSize, uStrFolded, uStrFoldedSize, &error);
        if (U_FAILURE(error) || prev != retSize) {
            return SkString(s.data(), s.size());
        }
        return ret;
    }

#if __ANDROID_API__ >= __ANDROID_API_S__
public:
    AndroidIcuAPI()
        : u_strFoldCase(::u_strFoldCase)
        , u_strFromUTF8(::u_strFromUTF8)
        , u_strToUTF8(::u_strToUTF8)
        , fHasICU(true) {}
#else
private:
    std::unique_ptr<void, SkFunctionObject<dlclose>> fSelf;
public:
    AndroidIcuAPI(const AndroidIcuAPI&) = delete;
    AndroidIcuAPI& operator=(const AndroidIcuAPI&) = delete;
    AndroidIcuAPI(AndroidIcuAPI&&) = default;
    AndroidIcuAPI& operator=(AndroidIcuAPI&&) = default;

    AndroidIcuAPI() {
        fSelf.reset(dlopen("libicu.so", RTLD_LAZY | RTLD_LOCAL));
        if (!fSelf) {
            return;
        }
#define SK_DLSYM_ANDROID_ICU_API(NAME)                      \
        do {                                                \
            *(void**)(&NAME) = dlsym(fSelf.get(), #NAME);   \
            if (!NAME) {                                    \
                return;                                     \
            }                                               \
        } while (0)
        SK_DLSYM_ANDROID_ICU_API(u_strFoldCase);
        SK_DLSYM_ANDROID_ICU_API(u_strFromUTF8);
        SK_DLSYM_ANDROID_ICU_API(u_strToUTF8);
#undef SK_DLSYM_ANDROID_ICU_API
        fHasICU = true;
    }
#endif
};

struct SkAFont {
    SK_ONLY_STACK_ALLOCATABLE;

    SkAFont(const AndroidFontAPI& api, AFont* font) : fAPI(api), fFont(font) {}
    SkAFont(SkAFont&& that) : fAPI(that.fAPI), fFont(that.fFont) { that.fFont = nullptr; }
    ~SkAFont() {
        if (fFont) {
            fAPI.AFont_close(fFont);
        }
    }
    explicit operator bool() { return fFont; }

    const char* getFontFilePath() const { return fAPI.AFont_getFontFilePath(fFont); }
    uint16_t getWeight() const { return fAPI.AFont_getWeight(fFont); }
    bool isItalic() const { return fAPI.AFont_isItalic(fFont); }
    const char* getLocale() const { return fAPI.AFont_getLocale(fFont); }
    size_t getCollectionIndex() const { return fAPI.AFont_getCollectionIndex(fFont); }
    size_t getAxisCount() const { return fAPI.AFont_getAxisCount(fFont); }
    uint32_t getAxisTag(uint32_t index) const { return fAPI.AFont_getAxisTag(fFont, index); }
    float getAxisValue(uint32_t index) const { return fAPI.AFont_getAxisValue(fFont, index); }

private:
    const AndroidFontAPI& fAPI;
    AFont* fFont;
};

struct SkASystemFontIterator {
    SK_ONLY_STACK_ALLOCATABLE;

    explicit SkASystemFontIterator(const AndroidFontAPI& api)
        : fAPI(api), fIterator(fAPI.ASystemFontIterator_open()) {}
    SkASystemFontIterator(SkASystemFontIterator&&) = default;
    ~SkASystemFontIterator() { fAPI.ASystemFontIterator_close(fIterator); }
    explicit operator bool() { return fIterator; }
    SkAFont next() { return SkAFont(fAPI, fAPI.ASystemFontIterator_next(fIterator)); }

private:
    const AndroidFontAPI& fAPI;
    ASystemFontIterator* const fIterator;
};

class SkTypeface_AndroidNDK : public SkTypeface_proxy {
public:
    static sk_sp<SkTypeface_AndroidNDK> Make(sk_sp<SkTypeface> realTypeface,
                                             const SkFontStyle& style,
                                             bool isFixedPitch,
                                             const SkString& familyName,
                                             TArray<SkString>&& extraFamilyNames,
                                             uint8_t autoAxisFlags,
                                             uint32_t registryFaceId) {
        SkASSERT(realTypeface);
        return sk_sp<SkTypeface_AndroidNDK>(new SkTypeface_AndroidNDK(
                std::move(realTypeface),
                style,
                isFixedPitch,
                familyName,
                std::move(extraFamilyNames),
                autoAxisFlags,
                registryFaceId));
    }

private:
    SkTypeface_AndroidNDK(sk_sp<SkTypeface> realTypeface,
                          const SkFontStyle& style,
                          bool isFixedPitch,
                          const SkString& familyName,
                          TArray<SkString>&& extraFamilyNames,
                          uint8_t autoAxisFlags,
                          uint32_t registryFaceId)
        : SkTypeface_proxy(std::move(realTypeface), style, isFixedPitch)
        , fFamilyName(familyName)
        , fExtraFamilyNames(std::move(extraFamilyNames))
        , fAutoAxisFlags(autoAxisFlags)
        , fRegistryFaceId(registryFaceId) {}

    void onGetFamilyName(SkString* familyName) const override { *familyName = fFamilyName; }

    void onGetFontDescriptor(SkFontDescriptor* desc, bool* serialize) const override {
        SkASSERT(desc);
        SkASSERT(serialize);
        SkTypeface_proxy::onGetFontDescriptor(desc, serialize);
        desc->setFamilyName(fFamilyName.c_str());
        desc->setStyle(this->fontStyle());
        *serialize = false;
    }

    sk_sp<SkTypeface> onMakeClone(const SkFontArguments& args) const override {
        auto proxy = SkTypeface_proxy::onMakeClone(args);
        if (proxy == nullptr) {
            return nullptr;
        }
        SkFontStyle style = proxy->fontStyle();
        bool fixedPitch = proxy->isFixedPitch();
        return SkTypeface_AndroidNDK::Make(
                std::move(proxy),
                style,
                fixedPitch,
                fFamilyName,
                TArray<SkString>(fExtraFamilyNames),
                0,
                UINT32_MAX);
    }

    SkFontStyle onGetFontStyle() const override { return SkTypeface::onGetFontStyle(); }
    bool onGetFixedPitch() const override { return SkTypeface::onGetFixedPitch(); }

    SkTypeface::LocalizedStrings* onCreateFamilyNameIterator() const override {
        class ALocalizedStrings : public SkTypeface::LocalizedStrings {
        public:
            ALocalizedStrings(sk_sp<SkTypeface_AndroidNDK> typeface,
                              sk_sp<SkTypeface::LocalizedStrings> base)
                : fTypeface(std::move(typeface))
                , fBase(std::move(base))
                , fExtraFamilyName(nullptr) {}

        private:
            sk_sp<SkTypeface_AndroidNDK> fTypeface;
            sk_sp<SkTypeface::LocalizedStrings> fBase;
            raw_ptr<const SkString, AllowPtrArithmetic> fExtraFamilyName;

            bool next(LocalizedString* localizedString) override {
                if (!fExtraFamilyName) {
                    if (fBase->next(localizedString)) {
                        return true;
                    }
                    fExtraFamilyName = fTypeface->fExtraFamilyNames.begin();
                }
                if (fExtraFamilyName == fTypeface->fExtraFamilyNames.end()) {
                    return false;
                }
                *localizedString = {*fExtraFamilyName, SkString()};
                ++fExtraFamilyName;
                return true;
            }
        };
        sk_sp<SkTypeface::LocalizedStrings> base(SkTypeface_proxy::onCreateFamilyNameIterator());
        return new ALocalizedStrings(sk_ref_sp(this), std::move(base));
    }

public:
    const SkString fFamilyName;
    const TArray<SkString> fExtraFamilyNames;
    const uint8_t fAutoAxisFlags;
    const uint32_t fRegistryFaceId;
};

class TypefaceCache : public SkRefCnt {
public:
    TypefaceCache() : fCache(skia_rs_android_ndk_typeface_cache_create(64)) {}
    ~TypefaceCache() override {
        SkAutoSharedMutexExclusive lock(fMutex);
        skia_rs_android_ndk_typeface_cache_drain(fCache, &ReleaseTypefaceHandle, nullptr);
        skia_rs_android_ndk_typeface_cache_destroy(fCache);
    }

    sk_sp<SkTypeface> findRequest(SkTypefaceID id, SkFontStyle style) {
        SkAutoSharedMutexExclusive lock(fMutex);
        uint64_t handle = 0;
        if (skia_rs_android_ndk_typeface_cache_find_request(fCache, id, to_ffi_style(style), &handle)) {
            return sk_ref_sp(reinterpret_cast<SkTypeface*>(static_cast<uintptr_t>(handle)));
        }
        return nullptr;
    }

    void addRequest(SkTypefaceID id, SkFontStyle style, sk_sp<SkTypeface> typeface) {
        SkAutoSharedMutexExclusive lock(fMutex);
        const uint64_t handle = static_cast<uint64_t>(reinterpret_cast<uintptr_t>(typeface.release()));
        uint64_t evicted = 0;
        if (skia_rs_android_ndk_typeface_cache_add_request(
                    fCache, id, to_ffi_style(style), handle, &evicted)) {
            ReleaseTypefaceHandle(nullptr, evicted);
        }
    }

    sk_sp<SkTypeface> findMatch(SkTypefaceID id,
                                const AndroidNdkVariationCoord* coords,
                                size_t count) {
        SkAutoSharedMutexExclusive lock(fMutex);
        uint64_t handle = 0;
        if (skia_rs_android_ndk_typeface_cache_find_match(fCache, id, coords, count, &handle)) {
            return sk_ref_sp(reinterpret_cast<SkTypeface*>(static_cast<uintptr_t>(handle)));
        }
        return nullptr;
    }

    void addMatch(SkTypefaceID id,
                  const AndroidNdkVariationCoord* coords,
                  size_t count,
                  sk_sp<SkTypeface> typeface) {
        SkAutoSharedMutexExclusive lock(fMutex);
        const uint64_t handle = static_cast<uint64_t>(reinterpret_cast<uintptr_t>(typeface.release()));
        uint64_t evicted = 0;
        if (skia_rs_android_ndk_typeface_cache_add_match(
                    fCache, id, coords, count, handle, &evicted)) {
            ReleaseTypefaceHandle(nullptr, evicted);
        }
    }

private:
    static void ReleaseTypefaceHandle(void*, uint64_t handle) {
        if (handle != 0) {
            reinterpret_cast<SkTypeface*>(static_cast<uintptr_t>(handle))->unref();
        }
    }

    AndroidNdkTypefaceCache* fCache;
    SkSharedMutex fMutex;
};

sk_sp<SkTypeface> adjustForStyle(sk_sp<SkTypeface_AndroidNDK>&& typeface,
                                 SkFontStyle style,
                                 TypefaceCache& cache) {
    if (!typeface) {
        return std::move(typeface);
    }

    AndroidNdkVariationCoord ffiCoords[4];
    const size_t numCoords = skia_rs_android_ndk_compute_style_adjustment(
            to_ffi_style(typeface->fontStyle()),
            to_ffi_style(style),
            typeface->fAutoAxisFlags,
            ffiCoords,
            4);
    if (numCoords == 0) {
        return std::move(typeface);
    }

    if (sk_sp<SkTypeface> cached = cache.findRequest(typeface->uniqueID(), style)) {
        return cached;
    }

    SkFontArguments::VariationPosition::Coordinate coord[4];
    for (size_t i = 0; i < numCoords; ++i) {
        coord[i] = {ffiCoords[i].axis, ffiCoords[i].value};
    }
    sk_sp<SkTypeface> newTypeface = typeface->makeClone(
            SkFontArguments().setVariationDesignPosition({coord, SkToInt(numCoords)}));
    if (!newTypeface) {
        return std::move(typeface);
    }

    ndk_variation::Storage variationStorage;
    SkSpan<ndk_variation::Coordinate> newVariation =
            ndk_variation::Get(*newTypeface, variationStorage);
    AutoSTArray<4, AndroidNdkVariationCoord> normVariation;
    ndk_variation::NormalizeAndSort(newVariation, normVariation);

    if (sk_sp<SkTypeface> cached = cache.findMatch(
                typeface->uniqueID(), normVariation.data(), normVariation.size())) {
        cache.addRequest(typeface->uniqueID(), style, cached);
        return cached;
    }

    cache.addMatch(typeface->uniqueID(), normVariation.data(), normVariation.size(), newTypeface);
    cache.addRequest(typeface->uniqueID(), style, newTypeface);
    return newTypeface;
}

class SkFontStyleSet_AndroidNDK : public SkFontStyleSet {
public:
    explicit SkFontStyleSet_AndroidNDK(sk_sp<TypefaceCache> cache) : fCache(std::move(cache)) {}

    int count() override { return fStyles.size(); }

    void getStyle(int index, SkFontStyle* style, SkString* name) override {
        if (index < 0 || fStyles.size() <= index) {
            return;
        }
        if (style) {
            *style = fStyles[index]->fontStyle();
        }
        if (name) {
            name->reset();
        }
    }

    sk_sp<SkTypeface_AndroidNDK> createATypeface(int index) {
        if (index < 0 || fStyles.size() <= index) {
            return nullptr;
        }
        return fStyles[index];
    }

    sk_sp<SkTypeface> createTypeface(int index) override { return this->createATypeface(index); }

    sk_sp<SkTypeface_AndroidNDK> matchAStyle(const SkFontStyle& pattern) {
        sk_sp<SkTypeface> match = this->matchStyleCSS3(pattern);
        return sk_sp<SkTypeface_AndroidNDK>(static_cast<SkTypeface_AndroidNDK*>(match.release()));
    }

    sk_sp<SkTypeface> matchStyle(const SkFontStyle& pattern) override {
        return adjustForStyle(this->matchAStyle(pattern), pattern, *fCache);
    }

private:
    TArray<sk_sp<SkTypeface_AndroidNDK>> fStyles;
    sk_sp<TypefaceCache> fCache;
    friend class SkFontMgr_AndroidNDK;
};

class SkFontMgr_AndroidNDK : public SkFontMgr {
public:
    SkFontMgr_AndroidNDK(AndroidFontAPI&& fontAPI,
                         bool /*cacheFontFiles*/,
                         std::unique_ptr<SkFontScanner> scanner)
        : fAPI(std::move(fontAPI))
        , fScanner(std::move(scanner))
        , fCache(new TypefaceCache())
        , fRegistry(skia_rs_android_ndk_font_registry_create()) {
        SkASystemFontIterator fontIter(fAPI);
        if (!fontIter) {
            return;
        }

        std::vector<std::unique_ptr<FontFamily>> xmlFamilies;
        SkFontMgr_Android_Parser::GetSystemFontFamilies(xmlFamilies);

        THashMap<SkString, std::unique_ptr<SkStreamAsset>> streamForPath;

        while (SkAFont font = fontIter.next()) {
            sk_sp<SkTypeface_AndroidNDK> typeface = this->make(font, xmlFamilies, streamForPath);
            if (!typeface) {
                continue;
            }

            SkString name;
            typeface->getFamilyName(&name);
            this->addSystemTypeface(typeface, name, true);

            sk_sp<SkTypeface::LocalizedStrings> names(typeface->createFamilyNameIterator());
            SkTypeface::LocalizedString localeName;
            while (names->next(&localeName)) {
                if (localeName.fString != name) {
                    this->addSystemTypeface(typeface, localeName.fString, false);
                }
            }
        }

        // Xiaomi HyperOS sans-serif -> Roboto alias fallback.
        const SkString normSansSerif = fICU.casefold({"sans-serif", 10});
        const SkString normRoboto = fICU.casefold({"Roboto", 6});
        for (const std::unique_ptr<FontFamily>& xmlFamily : xmlFamilies) {
            bool hasSansSerif = false;
            for (const auto& xmlName : xmlFamily->fNames) {
                if (xmlName.equals("sans-serif", 10)) {
                    hasSansSerif = true;
                    break;
                }
            }
            if (hasSansSerif) {
                TArray<SkString> foldedNames;
                TArray<AndroidNdkStrSlice> nameSlices;
                TArray<AndroidNdkStrSlice> normSlices;
                foldedNames.reserve(xmlFamily->fNames.size());
                for (const auto& xmlName : xmlFamily->fNames) {
                    foldedNames.push_back(fICU.casefold({xmlName.data(), xmlName.size()}));
                    nameSlices.push_back(AndroidNdkStrSlice{
                            reinterpret_cast<const uint8_t*>(xmlName.data()), xmlName.size()});
                    const SkString& fn = foldedNames.back();
                    normSlices.push_back(AndroidNdkStrSlice{
                            reinterpret_cast<const uint8_t*>(fn.data()), fn.size()});
                }
                skia_rs_android_ndk_font_registry_apply_sans_serif_alias(
                        fRegistry,
                        reinterpret_cast<const uint8_t*>(normSansSerif.data()),
                        normSansSerif.size(),
                        reinterpret_cast<const uint8_t*>(normRoboto.data()),
                        normRoboto.size(),
                        nameSlices.data(),
                        normSlices.data(),
                        nameSlices.size());
                break;
            }
        }

        skia_rs_android_ndk_font_registry_finalize(
                fRegistry,
                reinterpret_cast<const uint8_t*>(normSansSerif.data()),
                normSansSerif.size(),
                reinterpret_cast<const uint8_t*>(normRoboto.data()),
                normRoboto.size());

        const size_t ssetCount = skia_rs_android_ndk_font_registry_style_set_count(fRegistry);
        fStyleSets.reserve(ssetCount);
        for (size_t si = 0; si < ssetCount; ++si) {
            sk_sp<SkFontStyleSet_AndroidNDK> sset(new SkFontStyleSet_AndroidNDK(fCache));
            const size_t fcount =
                    skia_rs_android_ndk_font_registry_style_set_face_count(fRegistry, si);
            for (size_t fi = 0; fi < fcount; ++fi) {
                const int32_t fid =
                        skia_rs_android_ndk_font_registry_style_set_face(fRegistry, si, fi);
                if (fid >= 0 && static_cast<size_t>(fid) < fFaces.size()) {
                    sset->fStyles.push_back(fFaces[fid]);
                }
            }
            fStyleSets.push_back(std::move(sset));
        }

        const int32_t defaultIdx = skia_rs_android_ndk_font_registry_default_style_set(fRegistry);
        if (defaultIdx >= 0 && static_cast<size_t>(defaultIdx) < fStyleSets.size()) {
            fDefaultStyleSet = fStyleSets[defaultIdx];
        }
    }

    ~SkFontMgr_AndroidNDK() override {
        skia_rs_android_ndk_font_registry_destroy(fRegistry);
    }

protected:
    int onCountFamilies() const override {
        return SkToInt(skia_rs_android_ndk_font_registry_count_families(fRegistry));
    }

    void onGetFamilyName(int index, SkString* familyName) const override {
        if (index < 0) {
            familyName->reset();
            return;
        }
        AndroidNdkStrSlice slice =
                skia_rs_android_ndk_font_registry_family_name(fRegistry, static_cast<size_t>(index));
        if (!slice.ptr) {
            familyName->reset();
            return;
        }
        familyName->set(reinterpret_cast<const char*>(slice.ptr), slice.len);
    }

    sk_sp<SkFontStyleSet> onCreateStyleSet(int index) const override {
        if (index < 0) {
            return nullptr;
        }
        const int32_t ssetIdx = skia_rs_android_ndk_font_registry_style_set_for_family(
                fRegistry, static_cast<size_t>(index));
        if (ssetIdx < 0 || static_cast<size_t>(ssetIdx) >= fStyleSets.size()) {
            return nullptr;
        }
        return fStyleSets[ssetIdx];
    }

    sk_sp<SkFontStyleSet_AndroidNDK> onMatchAFamily(const char familyName[]) const {
        if (!familyName) {
            return nullptr;
        }
        const SkString normalized = fICU.casefold({familyName, strlen(familyName)});
        const int32_t ssetIdx = skia_rs_android_ndk_font_registry_match_family(
                fRegistry,
                reinterpret_cast<const uint8_t*>(normalized.data()),
                normalized.size());
        if (ssetIdx < 0 || static_cast<size_t>(ssetIdx) >= fStyleSets.size()) {
            return nullptr;
        }
        return fStyleSets[ssetIdx];
    }

    sk_sp<SkFontStyleSet> onMatchFamily(const char familyName[]) const override {
        return this->onMatchAFamily(familyName);
    }

    sk_sp<SkTypeface> onMatchFamilyStyle(const char familyName[],
                                         const SkFontStyle& style) const override {
        sk_sp<SkFontStyleSet_AndroidNDK> sset(this->onMatchAFamily(familyName));
        if (!sset) {
            return nullptr;
        }
        return sset->matchStyle(style);
    }

    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char familyName[],
                                                  const SkFontStyle& style,
                                                  const char* bcp47[],
                                                  int bcp47Count,
                                                  SkUnichar character) const override {
        sk_sp<SkTypeface> familyFace;
        SkTypeface_AndroidNDK* afamilyFace = nullptr;
        if (familyName) {
            familyFace = this->onMatchFamilyStyle(familyName, style);
            afamilyFace = static_cast<SkTypeface_AndroidNDK*>(familyFace.get());
        }

        struct GlyphCheckCtx {
            const TArray<sk_sp<SkTypeface_AndroidNDK>>* faces;
            SkTypeface_AndroidNDK* familyFace;
            SkUnichar character;
        } ctx{&fFaces, afamilyFace, character};

        auto hasGlyph = [](void* rawCtx, uint32_t faceId) -> bool {
            auto* c = static_cast<GlyphCheckCtx*>(rawCtx);
            if (c->familyFace && faceId == UINT32_MAX) {
                return c->familyFace->unicharToGlyph(c->character) != 0;
            }
            if (faceId < static_cast<uint32_t>(c->faces->size())) {
                return (*c->faces)[faceId]->unicharToGlyph(c->character) != 0;
            }
            return false;
        };

        const uint32_t familyFaceId = afamilyFace ? afamilyFace->fRegistryFaceId : 0;
        const AndroidNdkCharMatchResult res = skia_rs_android_ndk_font_registry_match_character(
                fRegistry,
                afamilyFace != nullptr,
                familyFaceId,
                to_ffi_style(style),
                bcp47,
                bcp47Count > 0 ? static_cast<size_t>(bcp47Count) : 0,
                hasGlyph,
                &ctx);
        if (!res.found) {
            return nullptr;
        }
        if (res.matched_family_face && afamilyFace) {
            return sk_ref_sp(afamilyFace);
        }
        if (res.face_id < static_cast<uint32_t>(fFaces.size())) {
            return adjustForStyle(sk_sp<SkTypeface_AndroidNDK>(fFaces[res.face_id]), style, *fCache);
        }
        return nullptr;
    }

    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return this->makeFromStream(
                std::unique_ptr<SkStreamAsset>(new SkMemoryStream(std::move(data))), ttcIndex);
    }

    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        std::unique_ptr<SkStreamAsset> stream = SkStream::MakeFromFile(path);
        return stream ? this->makeFromStream(std::move(stream), ttcIndex) : nullptr;
    }

    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                            int ttcIndex) const override {
        return this->makeFromStream(std::move(stream),
                                    SkFontArguments().setCollectionIndex(ttcIndex));
    }

    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                           const SkFontArguments& args) const override {
        return fScanner->MakeFromStream(std::move(stream), args);
    }

    sk_sp<SkTypeface> onLegacyMakeTypeface(const char name[], SkFontStyle style) const override {
        if (name) {
            return sk_sp<SkTypeface>(this->onMatchFamilyStyle(name, style));
        }
        if (fDefaultStyleSet) {
            return sk_sp<SkTypeface>(fDefaultStyleSet->matchStyle(style));
        }
        return nullptr;
    }

private:
    void addSystemTypeface(const sk_sp<SkTypeface_AndroidNDK>& typeface,
                           const SkString& name,
                           bool isFallback) {
        const SkString normalized = fICU.casefold({name.data(), name.size()});
        skia_rs_android_ndk_font_registry_add_system_typeface(
                fRegistry,
                typeface->fRegistryFaceId,
                reinterpret_cast<const uint8_t*>(name.data()),
                name.size(),
                reinterpret_cast<const uint8_t*>(normalized.data()),
                normalized.size(),
                isFallback);
    }

    static TArray<SkString> GetExtraFamilyNames(
            const SkAFont& font,
            const SkTypeface& typeface,
            const SkSpan<const std::unique_ptr<FontFamily>> xmlFamilies) {
        ndk_variation::Storage variationStorage;
        SkSpan<ndk_variation::Coordinate> variation = ndk_variation::Get(typeface, variationStorage);
        AutoSTArray<4, AndroidNdkVariationCoord> normVar;
        ndk_variation::NormalizeAndSort(variation, normVar);

        ndk_variation::Storage xmlVariationStorage;
        AutoSTArray<4, AndroidNdkVariationCoord> normXmlVar;

        TArray<SkString> extraFamilyNames;
        for (const std::unique_ptr<FontFamily>& xmlFamily : xmlFamilies) {
            if (xmlFamily->fNames.empty()) {
                continue;
            }
            for (const FontFileInfo& xmlFont : xmlFamily->fFonts) {
                SkString pathName(xmlFamily->fBasePath);
                pathName.append(xmlFont.fFileName);
                if (!pathName.equals(font.getFontFilePath())) {
                    continue;
                }
                if (font.getCollectionIndex() != static_cast<size_t>(xmlFont.fIndex)) {
                    continue;
                }
                if (!xmlFont.fTypeface) {
                    xmlFont.fTypeface = typeface.makeClone(
                            SkFontArguments()
                                    .setCollectionIndex(xmlFont.fIndex)
                                    .setVariationDesignPosition(SkFontArguments::VariationPosition{
                                            xmlFont.fVariationDesignPosition.data(),
                                            xmlFont.fVariationDesignPosition.size()}));
                }
                if (!xmlFont.fTypeface) {
                    SkDEBUGFAIL("Cannot create clone.");
                    continue;
                }
                SkSpan<ndk_variation::Coordinate> xmlVariation =
                        ndk_variation::Get(*xmlFont.fTypeface, xmlVariationStorage);
                if (variation.size() != xmlVariation.size()) {
                    SkDEBUGFAIL("Clone does not have same number of axes.");
                    continue;
                }
                ndk_variation::NormalizeAndSort(xmlVariation, normXmlVar);
                if (!skia_rs_android_ndk_variations_equal(
                            normVar.data(), normVar.size(), normXmlVar.data(), normXmlVar.size())) {
                    continue;
                }
                if (xmlFont.fWeight != 0 && xmlFont.fWeight != font.getWeight()) {
                    continue;
                }
                for (const auto& xmlName : xmlFamily->fNames) {
                    extraFamilyNames.push_back(xmlName);
                }
            }
        }
        return extraFamilyNames;
    }

    sk_sp<SkTypeface_AndroidNDK> make(
            const SkAFont& font,
            const SkSpan<const std::unique_ptr<FontFamily>> xmlFamilies,
            THashMap<SkString, std::unique_ptr<SkStreamAsset>>& streamForPath) {
        SkString filePath(font.getFontFilePath());
        std::unique_ptr<SkStreamAsset>* streamPtr = streamForPath.find(filePath);
        if (!streamPtr) {
            streamPtr = streamForPath.set(filePath, SkStream::MakeFromFile(filePath.c_str()));
        }
        if (!*streamPtr) {
            return nullptr;
        }
        std::unique_ptr<SkStreamAsset> stream = (*streamPtr)->duplicate();
        if (!stream) {
            return nullptr;
        }

        const size_t collectionIndex = font.getCollectionIndex();
        if (!SkTFitsIn<int>(collectionIndex)) {
            return nullptr;
        }
        const size_t requestAxisCount = font.getAxisCount();
        if (!SkTFitsIn<int>(requestAxisCount)) {
            return nullptr;
        }

        ndk_variation::Storage requestAxisValues(requestAxisCount);
        AutoSTArray<4, AndroidNdkVariationCoord> requestFfiAxes(requestAxisCount);
        for (size_t i = 0; i < requestAxisCount; ++i) {
            const uint32_t tag = font.getAxisTag(i);
            const float value = font.getAxisValue(i);
            requestAxisValues[i] = {tag, value};
            requestFfiAxes[i] = {tag, value};
        }

        SkFontArguments::VariationPosition requestedPosition = {
                requestAxisValues.get(), SkTo<int>(requestAxisCount)};
        auto proxy = fScanner->MakeFromStream(
                std::move(stream),
                SkFontArguments()
                        .setCollectionIndex(collectionIndex)
                        .setVariationDesignPosition(requestedPosition));
        if (!proxy) {
            return nullptr;
        }

        ndk_variation::Storage variationStorage;
        SkSpan<ndk_variation::Coordinate> variation = ndk_variation::Get(*proxy, variationStorage);
        AutoSTArray<4, AndroidNdkVariationCoord> proxyFfiAxes(variation.size());
        for (size_t i = 0; i < variation.size(); ++i) {
            proxyFfiAxes[i] = {variation[i].axis, variation[i].value};
        }
        const uint8_t autoAxisFlags = skia_rs_android_ndk_compute_auto_axis(
                proxyFfiAxes.data(),
                proxyFfiAxes.size(),
                requestFfiAxes.data(),
                requestFfiAxes.size());

        const SkFontStyle style = from_ffi_style(skia_rs_android_ndk_compute_font_style(
                to_ffi_style(proxy->fontStyle()),
                font.getWeight(),
                font.isItalic(),
                requestFfiAxes.data(),
                requestFfiAxes.size()));

        TArray<SkString> extraFamilyNames = GetExtraFamilyNames(font, *proxy, xmlFamilies);

        SkString familyName;
        proxy->getFamilyName(&familyName);

        const char* aLangs = font.getLocale();
        {
            SkString postscriptName;
            proxy->getPostScriptName(&postscriptName);

            const bool aLangsEmpty = (!aLangs || aLangs[0] == '\0');
            const bool hasSnowman = aLangsEmpty && proxy->unicharToGlyph(0x2603) != 0;
            const bool hasRobotoExtra = std::any_of(
                    extraFamilyNames.begin(),
                    extraFamilyNames.end(),
                    [](const SkString& n) { return n.equals("Roboto", 6); });
            const AndroidNdkFontCompatHack hack = skia_rs_android_ndk_eval_compat_hacks(
                    reinterpret_cast<const uint8_t*>(postscriptName.data()),
                    postscriptName.size(),
                    aLangsEmpty,
                    hasSnowman,
                    hasRobotoExtra);
            if (hack.inject_und_zsym_locale) {
                aLangs = "und-Zsym";
            }
            if (hack.inject_roboto_family_alias) {
                extraFamilyNames.push_back(SkString("Roboto", 6));
            }
        }

        const size_t aLangsLen = aLangs ? strlen(aLangs) : 0;
        const uint32_t faceId = skia_rs_android_ndk_font_registry_register_face(
                fRegistry,
                to_ffi_style(style),
                autoAxisFlags,
                reinterpret_cast<const uint8_t*>(aLangs),
                aLangsLen);

        const bool isFixedPitch = proxy->isFixedPitch();
        sk_sp<SkTypeface_AndroidNDK> face = SkTypeface_AndroidNDK::Make(
                std::move(proxy),
                style,
                isFixedPitch,
                familyName,
                std::move(extraFamilyNames),
                autoAxisFlags,
                faceId);
        fFaces.push_back(face);
        return face;
    }

    AndroidFontAPI fAPI;
    AndroidIcuAPI fICU;
    std::unique_ptr<SkFontScanner> fScanner;
    TArray<sk_sp<SkTypeface_AndroidNDK>> fFaces;
    TArray<sk_sp<SkFontStyleSet_AndroidNDK>> fStyleSets;
    sk_sp<SkFontStyleSet> fDefaultStyleSet;
    sk_sp<TypefaceCache> fCache;
    AndroidNdkFontRegistry* fRegistry;
};

}  // anonymous namespace

sk_sp<SkFontMgr> SkFontMgr_New_AndroidNDK(bool cacheFontFiles,
                                          std::unique_ptr<SkFontScanner> scanner) {
    std::optional<AndroidFontAPI> fontAPI = AndroidFontAPI::Make();
    if (!fontAPI) {
        return nullptr;
    }
    return sk_sp(new SkFontMgr_AndroidNDK(*std::move(fontAPI), cacheFontFiles, std::move(scanner)));
}

#endif  // defined(SK_FONTMGR_ANDROID_NDK_AVAILABLE)
