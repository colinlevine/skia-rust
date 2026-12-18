/*
 * Thin C++ bridge delegating JPEG XL codec header/metadata validation, frame seeking,
 * animation timing, and pixel row conversion to safe Rust (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - src/codec/SkJpegxlCodec.cpp
 */

#include "src/codec/SkJpegxlCodec.h"

#include "include/codec/SkCodec.h"
#include "include/codec/SkJpegxlDecoder.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkTemplates.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkFrameHolder.h"
#include "src/core/SkStreamPriv.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"

#include "jxl/codestream_header.h"  // NO_G3_REWRITE
#include "jxl/decode.h"             // NO_G3_REWRITE
#include "jxl/decode_cxx.h"         // NO_G3_REWRITE
#include "jxl/types.h"              // NO_G3_REWRITE

#include <cstdint>
#include <utility>
#include <vector>

namespace {

class Frame : public SkFrame {
public:
    explicit Frame(int i, SkEncodedInfo::Alpha alpha) : INHERITED(i), fReportedAlpha(alpha) {}
    SkEncodedInfo::Alpha onReportedAlpha() const override { return fReportedAlpha; }

private:
    const SkEncodedInfo::Alpha fReportedAlpha;
    using INHERITED = SkFrame;
};

}  // namespace

bool SkJpegxlCodec::IsJpegxl(const void* buffer, size_t bytesRead) {
    if (skia_rs_opt_jxl_is_signature(reinterpret_cast<const uint8_t*>(buffer), bytesRead)) {
        return true;
    }
    JxlSignature result = JxlSignatureCheck(reinterpret_cast<const uint8_t*>(buffer), bytesRead);
    return (result == JXL_SIG_CODESTREAM) || (result == JXL_SIG_CONTAINER);
}

class SkJpegxlCodecPriv : public SkFrameHolder {
public:
    SkJpegxlCodecPriv() : fDecoder(JxlDecoderMake(/* memory_manager= */ nullptr)) {}
    JxlDecoderPtr fDecoder;
    JxlBasicInfo fInfo;
    bool fSeenAllFrames = false;
    std::vector<Frame> fFrames;
    int fLastProcessedFrame = SkCodec::kNoFrame;
    void* fDst = nullptr;
    size_t fPixelShift = 0;
    size_t fRowBytes = 0;
    SkColorType fDstColorType;

protected:
    const SkFrame* onGetFrame(int i) const override {
        return (i >= 0 && static_cast<size_t>(i) < fFrames.size())
                       ? static_cast<const SkFrame*>(&fFrames[i])
                       : nullptr;
    }
};

SkJpegxlCodec::SkJpegxlCodec(std::unique_ptr<SkJpegxlCodecPriv> codec,
                             SkEncodedInfo&& info,
                             std::unique_ptr<SkStream> stream,
                             sk_sp<const SkData> data)
        : INHERITED(std::move(info), skcms_PixelFormat_RGBA_hhhh, std::move(stream))
        , fCodec(std::move(codec))
        , fData(std::move(data)) {}

std::unique_ptr<SkCodec> SkJpegxlCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                       Result* result) {
    SkASSERT(result);
    if (!stream) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }
    *result = kInternalError;

    sk_sp<const SkData> data = nullptr;
    if (stream->getMemoryBase()) {
        data = SkData::MakeWithoutCopy(stream->getMemoryBase(), stream->getLength());
    } else {
        data = SkStreamPriv::CopyStreamToData(stream.get());
        stream.reset(nullptr);
    }

    auto priv = std::make_unique<SkJpegxlCodecPriv>();
    JxlDecoder* dec = priv->fDecoder.get();

    auto status = JxlDecoderSetUnpremultiplyAlpha(dec, JXL_TRUE);
    if (status != JXL_DEC_SUCCESS) {
        SkDEBUGFAIL("libjxl returned unexpected status");
        return nullptr;
    }
    status = JxlDecoderSubscribeEvents(dec, JXL_DEC_BASIC_INFO | JXL_DEC_COLOR_ENCODING);
    if (status != JXL_DEC_SUCCESS) {
        SkDEBUGFAIL("libjxl returned unexpected status");
        return nullptr;
    }
    status = JxlDecoderSetInput(dec, data->bytes(), data->size());
    if (status != JXL_DEC_SUCCESS) {
        SkDEBUGFAIL("libjxl returned unexpected status");
        return nullptr;
    }

    status = JxlDecoderProcessInput(dec);
    if (status == JXL_DEC_NEED_MORE_INPUT) {
        *result = kIncompleteInput;
        return nullptr;
    }
    if (status != JXL_DEC_BASIC_INFO) {
        *result = kInvalidInput;
        return nullptr;
    }

    JxlBasicInfo& info = priv->fInfo;
    status = JxlDecoderGetBasicInfo(dec, &info);
    if (status != JXL_DEC_SUCCESS) {
        SkDEBUGFAIL("libjxl returned unexpected status");
        return nullptr;
    }

    OptBackendsJxlBasicInfoOut parsed{};
    if (!skia_rs_opt_jxl_parse_basic_info(
                info.xsize, info.ysize, info.alpha_bits,
                info.num_color_channels, info.bits_per_sample, &parsed)) {
        *result = kInvalidInput;
        return nullptr;
    }

    status = JxlDecoderProcessInput(dec);
    if (status != JXL_DEC_COLOR_ENCODING) {
        *result = kInvalidInput;
        return nullptr;
    }

    size_t iccSize = 0;
    status = JxlDecoderGetICCProfileSize(dec, JXL_COLOR_PROFILE_TARGET_DATA, &iccSize);
    if (status != JXL_DEC_SUCCESS) {
        iccSize = 0;
    }
    std::unique_ptr<SkCodecs::ColorProfile> profile;
    if (iccSize) {
        auto icc = SkData::MakeUninitialized(iccSize);
        status = JxlDecoderGetColorAsICCProfile(dec,
                                                JXL_COLOR_PROFILE_TARGET_DATA,
                                                reinterpret_cast<uint8_t*>(icc->writable_data()),
                                                iccSize);
        if (status != JXL_DEC_SUCCESS) {
            SkDEBUGFAIL("libjxl returned unexpected status");
            return nullptr;
        }
        profile = SkCodecs::ColorProfile::MakeICCProfile(std::move(icc));
    }

    *result = kSuccess;
    SkEncodedInfo encodedInfo = SkEncodedInfo::Make(
            parsed.width,
            parsed.height,
            static_cast<SkEncodedInfo::Color>(parsed.encoded_color),
            static_cast<SkEncodedInfo::Alpha>(parsed.encoded_alpha),
            parsed.bits_per_component,
            std::move(profile),
            info.bits_per_sample);

    return std::unique_ptr<SkCodec>(new SkJpegxlCodec(
            std::move(priv), std::move(encodedInfo), std::move(stream), std::move(data)));
}

SkCodec::Result SkJpegxlCodec::onGetPixels(const SkImageInfo& dstInfo,
                                           void* dst,
                                           size_t rowBytes,
                                           const Options& options,
                                           int* rowsDecodedPtr) {
    if (options.fSubset) {
        return kUnimplemented;
    }
    if (dstInfo.dimensions() != this->dimensions()) {
        return kInvalidScale;
    }
    auto& codec = *fCodec.get();
    const int index = options.fFrameIndex;
    SkASSERT(0 == index || static_cast<size_t>(index) < codec.fFrames.size());
    auto* dec = codec.fDecoder.get();
    JxlDecoderStatus status;

    bool needRewind = false;
    uint32_t skipFrames = 0;
    skia_rs_opt_jxl_plan_frame_seek(codec.fLastProcessedFrame, index, &needRewind, &skipFrames);

    if (needRewind) {
        codec.fLastProcessedFrame = SkCodec::kNoFrame;
        JxlDecoderRewind(dec);
        status = JxlDecoderSubscribeEvents(dec, JXL_DEC_FRAME | JXL_DEC_FULL_IMAGE);
        if (status != JXL_DEC_SUCCESS) {
            SkDEBUGFAIL("libjxl returned unexpected status");
            return kInternalError;
        }
        status = JxlDecoderSetInput(dec, fData->bytes(), fData->size());
        if (status != JXL_DEC_SUCCESS) {
            SkDEBUGFAIL("libjxl returned unexpected status");
            return kInternalError;
        }
    }
    if (skipFrames > 0) {
        JxlDecoderSkipFrames(dec, skipFrames);
    }

    status = JxlDecoderProcessInput(dec);
    codec.fLastProcessedFrame = index;
    if (status != JXL_DEC_FRAME) {
        return kInternalError;
    }

    codec.fDst = dst;
    codec.fRowBytes = rowBytes;
    codec.fPixelShift = dstInfo.shiftPerPixel();
    codec.fDstColorType = dstInfo.colorType();

    uint32_t numColorChannels = 3;
    uint32_t numAlphaChannels = 1;
    bool halfFloatOutput = skia_rs_opt_jxl_use_half_float(
            static_cast<int32_t>(fCodec->fDstColorType), colorXform());
    auto dataType = halfFloatOutput ? JXL_TYPE_FLOAT16 : JXL_TYPE_UINT8;

    JxlPixelFormat format = {
            numColorChannels + numAlphaChannels, dataType, JXL_LITTLE_ENDIAN, /*align=*/0};
    status = JxlDecoderSetImageOutCallback(dec, &format, SkJpegxlCodec::imageOutCallback, this);
    if (status != JXL_DEC_SUCCESS) {
        SkDEBUGFAIL("libjxl returned unexpected status");
        return kInternalError;
    }

    status = JxlDecoderProcessInput(dec);
    if (status != JXL_DEC_FULL_IMAGE) {
        return kInternalError;
    }
    *rowsDecodedPtr = dstInfo.height();
    return kSuccess;
}

bool SkJpegxlCodec::onRewind() {
    if (!this->rewindStream()) {
        return false;
    }
    JxlDecoderRewind(fCodec->fDecoder.get());
    return true;
}

bool SkJpegxlCodec::conversionSupported(const SkImageInfo& dstInfo,
                                        bool srcIsOpaque,
                                        bool needsColorXform) {
    if (!SkCodecPriv::ValidAlpha(dstInfo.alphaType(), srcIsOpaque)) {
        return false;
    }
    fCodec->fDstColorType = dstInfo.colorType();
    return skia_rs_opt_jxl_conversion_supported(
            static_cast<int32_t>(dstInfo.colorType()),
            srcIsOpaque,
            this->getEncodedInfo().color() == SkEncodedInfo::kGray_Color,
            needsColorXform);
}

void SkJpegxlCodec::imageOutCallback(void* opaque,
                                     size_t x,
                                     size_t y,
                                     size_t num_pixels,
                                     const void* pixels) {
    SkJpegxlCodec* instance = reinterpret_cast<SkJpegxlCodec*>(opaque);
    auto& codec = *instance->fCodec.get();
    size_t clampedPixels = 0;
    if (!skia_rs_opt_jxl_clamp_callback_span(
                x, y, num_pixels,
                static_cast<size_t>(instance->dimensions().width()),
                static_cast<size_t>(instance->dimensions().height()),
                &clampedPixels)) {
        return;
    }

    size_t offset = y * codec.fRowBytes + (x << codec.fPixelShift);
    void* dst = SkTAddOffset<void>(codec.fDst, offset);
    if (instance->colorXform()) {
        instance->applyColorXform(dst, pixels, clampedPixels);
        return;
    }

    const bool premul = !instance->getEncodedInfo().opaque() &&
                        instance->dstInfo().alphaType() == kPremul_SkAlphaType;
    const size_t srcBytes =
            (codec.fDstColorType == kRGBA_F16_SkColorType ? 8 : 4) * clampedPixels;
    const size_t dstBytes = clampedPixels << codec.fPixelShift;
    if (!skia_rs_opt_jxl_convert_row_chunk(static_cast<int32_t>(codec.fDstColorType),
                                           premul,
                                           reinterpret_cast<const uint8_t*>(pixels),
                                           srcBytes,
                                           reinterpret_cast<uint8_t*>(dst),
                                           dstBytes,
                                           clampedPixels)) {
        SK_ABORT("Selected output format is not supported yet");
    }
}

bool SkJpegxlCodec::scanFrames() {
    auto decoder = JxlDecoderMake(/* memory_manager = */ nullptr);
    JxlDecoder* dec = decoder.get();
    auto* frameHolder = fCodec.get();
    auto& frames = frameHolder->fFrames;
    const auto& info = fCodec->fInfo;
    frames.clear();

    auto alpha = (info.alpha_bits != 0) ? SkEncodedInfo::Alpha::kUnpremul_Alpha
                                        : SkEncodedInfo::Alpha::kOpaque_Alpha;

    auto status = JxlDecoderSubscribeEvents(dec, JXL_DEC_FRAME);
    if (status != JXL_DEC_SUCCESS) {
        SkDEBUGFAIL("libjxl returned unexpected status");
        return true;
    }

    status = JxlDecoderSetInput(dec, fData->bytes(), fData->size());
    if (status != JXL_DEC_SUCCESS) {
        SkDEBUGFAIL("libjxl returned unexpected status");
        return true;
    }

    while (true) {
        status = JxlDecoderProcessInput(dec);
        switch (status) {
            case JXL_DEC_FRAME: {
                size_t frameId = frames.size();
                JxlFrameHeader frameHeader;
                if (JxlDecoderGetFrameHeader(dec, &frameHeader) != JXL_DEC_SUCCESS) {
                    return true;
                }
                frames.emplace_back(static_cast<int>(frameId), alpha);
                auto& frame = frames.back();
                frame.setDuration(skia_rs_opt_jxl_frame_duration_ms(
                        frameHeader.duration,
                        info.animation.tps_numerator,
                        info.animation.tps_denominator));
                frameHolder->setAlphaAndRequiredFrame(&frame);
                break;
            }
            case JXL_DEC_SUCCESS:
                return true;
            default:
                return false;
        }
    }
}

int SkJpegxlCodec::onGetFrameCount() {
    if (!fCodec->fInfo.have_animation) {
        return 1;
    }
    if (!fCodec->fSeenAllFrames) {
        fCodec->fSeenAllFrames = scanFrames();
    }
    return fCodec->fFrames.size();
}

bool SkJpegxlCodec::onGetFrameInfo(int index, FrameInfo* frameInfo) const {
    if (index < 0 || static_cast<size_t>(index) >= fCodec->fFrames.size()) {
        return false;
    }
    fCodec->fFrames[index].fillIn(frameInfo, true);
    return true;
}

int SkJpegxlCodec::onGetRepetitionCount() {
    const JxlBasicInfo& info = fCodec->fInfo;
    return skia_rs_opt_jxl_repetition_count(info.have_animation != 0, info.animation.num_loops);
}

SkCodec::IsAnimated SkJpegxlCodec::onIsAnimated() {
    return fCodec->fInfo.have_animation ? IsAnimated::kYes : IsAnimated::kNo;
}

const SkFrameHolder* SkJpegxlCodec::getFrameHolder() const { return fCodec.get(); }

namespace SkJpegxlDecoder {
bool IsJpegxl(const void* data, size_t len) { return SkJpegxlCodec::IsJpegxl(data, len); }

std::unique_ptr<SkCodec> Decode(std::unique_ptr<SkStream> stream,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext) {
    SkCodec::Result resultStorage;
    if (!outResult) {
        outResult = &resultStorage;
    }
    return SkJpegxlCodec::MakeFromStream(std::move(stream), outResult);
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
}  // namespace SkJpegxlDecoder
