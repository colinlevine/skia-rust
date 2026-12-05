/*
 * Thin C++ bridge for `src/codec/SkWuffsCodec.cpp` (P5.5.6 direct-C Wuffs in `skia-rs-ffi`).
 */

#include "include/codec/SkCodec.h"
#include "include/codec/SkCodecAnimation.h"
#include "include/codec/SkEncodedImageFormat.h"
#include "include/codec/SkGifDecoder.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkStream.h"
#include "include/private/SkAssert.h"
#include "include/private/SkEncodedInfo.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkFrameHolder.h"
#include "src/codec/SkSampler.h"
#include "src/codec/SkScalingCodec.h"
#include "src/core/SkDraw.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkStreamPriv.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/rust_bridge/gen/skia_rs_codec_gif.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>
#include <vector>

namespace {

#if defined(SK_WUFFS_FAVORS_PERFORMANCE_OVER_ADDITIONAL_MEMORY_SAFETY)
constexpr uint32_t kWuffsInitFlags = 0x00000001u;
#else
constexpr uint32_t kWuffsInitFlags = 0x00000000u;
#endif

size_t gif_stream_read(void* ctx, uint8_t* buf, size_t len) {
    return static_cast<SkStream*>(ctx)->read(buf, len);
}

bool gif_stream_seek(void* ctx, size_t pos) {
    return static_cast<SkStream*>(ctx)->seek(pos);
}

bool gif_stream_rewind(void* ctx) {
    return static_cast<SkStream*>(ctx)->rewind();
}

SkiaRsGifStreamOps make_stream_ops(SkStream* stream) {
    return {stream, gif_stream_read, gif_stream_seek, gif_stream_rewind};
}

}  // namespace

class SkWuffsCodec;

class SkWuffsFrame final : public SkFrame {
public:
    explicit SkWuffsFrame(const SkiaRsGifFrameDesc& rf)
            : INHERITED(rf.frame_id)
            , fReportedAlpha(static_cast<SkEncodedInfo::Alpha>(rf.reported_alpha)) {
        this->setXYWH(rf.left, rf.top, rf.right - rf.left, rf.bottom - rf.top);
        this->setDisposalMethod(static_cast<SkCodecAnimation::DisposalMethod>(rf.disposal_method));
        this->setDuration(rf.duration_ms);
        this->setBlend(static_cast<SkCodecAnimation::Blend>(rf.blend));
        this->setHasAlpha(rf.has_alpha);
        this->setRequiredFrame(rf.required_frame);
    }

    SkEncodedInfo::Alpha onReportedAlpha() const override { return fReportedAlpha; }

private:
    SkEncodedInfo::Alpha fReportedAlpha;
    using INHERITED = SkFrame;
};

class SkWuffsFrameHolder final : public SkFrameHolder {
public:
    void init(const SkWuffsCodec* codec, int width, int height) {
        fCodec = codec;
        fScreenWidth = width;
        fScreenHeight = height;
    }

    const SkFrame* onGetFrame(int i) const override;

private:
    raw_ptr<const SkWuffsCodec> fCodec = nullptr;
};

class SkWuffsCodec final : public SkScalingCodec {
public:
    SkWuffsCodec(SkEncodedInfo&& encodedInfo,
                 std::unique_ptr<SkStream> stream,
                 std::unique_ptr<SkiaRsGifDecoder, decltype(&skia_rs_gif_decoder_free)> dec)
            : INHERITED(std::move(encodedInfo), skcms_PixelFormat_RGBA_8888, nullptr)
            , fPrivStream(std::move(stream))
            , fRustDec(std::move(dec)) {
        fFrameHolder.init(this, this->getEncodedInfo().width(), this->getEncodedInfo().height());
    }

    const SkWuffsFrame* frame(int i) const {
        return (0 <= i && static_cast<size_t>(i) < fFrames.size()) ? &fFrames[i] : nullptr;
    }

private:
    SkEncodedImageFormat onGetEncodedFormat() const override { return SkEncodedImageFormat::kGIF; }

    SkISize onGetScaledDimensions(float desiredScale) const override {
        SkISize dim = this->dimensions();
        int32_t outW = 1, outH = 1;
        skia_rs_gif_scaled_dimensions(dim.width(), dim.height(), desiredScale, &outW, &outH);
        return SkISize::Make(outW, outH);
    }

    bool onDimensionsSupported(const SkISize& requested) override {
        SkISize dim = this->dimensions();
        return skia_rs_gif_dimensions_supported(
                dim.width(), dim.height(), requested.width(), requested.height());
    }

    Result onGetPixels(const SkImageInfo& dstInfo,
                       void* dst,
                       size_t rowBytes,
                       const Options& options,
                       int* rowsDecoded) override {
        Result r = this->onStartIncrementalDecode(dstInfo, dst, rowBytes, options);
        return r != kSuccess ? r : this->onIncrementalDecode(rowsDecoded);
    }

    const SkFrameHolder* getFrameHolder() const override { return &fFrameHolder; }
    bool onSupportsIncrementalDecode(const SkImageInfo&) override { return true; }

    Result onStartIncrementalDecode(const SkImageInfo& dstInfo,
                                    void* dst,
                                    size_t rowBytes,
                                    const SkCodec::Options& options) override {
        bool shouldFillDst = false;
        const auto res = static_cast<Result>(skia_rs_gif_decoder_start_incremental(
                fRustDec.get(),
                make_stream_ops(fPrivStream.get()),
                static_cast<uint8_t*>(dst),
                rowBytes,
                static_cast<int32_t>(dstInfo.colorType()),
                dstInfo.width(),
                dstInfo.height(),
                getEncodedInfo().colorProfile() != nullptr,
                options.fFrameIndex,
                options.fSubset != nullptr,
                &shouldFillDst));
        if (res != kSuccess) {
            return res;
        }
        if (shouldFillDst) {
            SkSampler::Fill(dstInfo, dst, rowBytes, options.fZeroInitialized);
        }
        fIncrDecDst = static_cast<uint8_t*>(dst);
        fIncrDecRowBytes = rowBytes;
        return kSuccess;
    }

    Result onIncrementalDecode(int* rowsDecoded) override {
        if (!fIncrDecDst) {
            return kInternalError;
        }
        if (rowsDecoded) {
            *rowsDecoded = dstInfo().height();
        }
        SkiaRsGifTwoPassOut out{};
        const auto result = static_cast<Result>(skia_rs_gif_decoder_incremental_decode(
                fRustDec.get(),
                make_stream_ops(fPrivStream.get()),
                options().fFrameIndex,
                getEncodedInfo().opaque(),
                &out));
        if (out.should_fill_dst) {
            SkSampler::Fill(dstInfo(), fIncrDecDst, fIncrDecRowBytes, options().fZeroInitialized);
        }
        if (out.should_draw) {
            auto srcInfo = getInfo()
                                   .makeWH(out.dirty_width, out.dirty_height)
                                   .makeAlphaType(static_cast<SkAlphaType>(out.src_alpha_type));
            SkBitmap src;
            src.installPixels(srcInfo, const_cast<uint8_t*>(out.src_ptr), out.src_stride);
            SkPaint paint;
            if (out.use_blend_src) {
                paint.setBlendMode(SkBlendMode::kSrc);
            }
            skcpu::Draw draw;
            draw.fDst.reset(dstInfo(), fIncrDecDst, fIncrDecRowBytes);
            SkMatrix matrix = SkMatrix::RectToRectOrIdentity(
                    SkRect::Make(this->dimensions()), SkRect::Make(this->dstInfo().dimensions()));
            draw.fCTM = &matrix;
            SkRasterClip rc(SkIRect::MakeSize(this->dstInfo().dimensions()));
            draw.fRC = &rc;
            draw.drawBitmap(src,
                            SkMatrix::Translate(out.translate_x, out.translate_y),
                            nullptr,
                            SkSamplingOptions(),
                            paint,
                            nullptr);
        }
        if (out.should_release_two_pass) {
            skia_rs_gif_decoder_release_two_pass(fRustDec.get());
        }
        if (result == kSuccess) {
            fIncrDecDst = nullptr;
            fIncrDecRowBytes = 0;
        }
        return result;
    }

    int onGetFrameCount() override {
        const SkiaRsGifFrameDesc* added = nullptr;
        size_t addedCount = 0;
        const int count = skia_rs_gif_decoder_get_frame_count(
                fRustDec.get(), make_stream_ops(fPrivStream.get()), &added, &addedCount);
        for (size_t i = 0; i < addedCount; ++i) {
            fFrames.emplace_back(added[i]);
        }
        return count;
    }

    bool onGetFrameInfo(int i, FrameInfo* frameInfo) const override {
        SkiaRsGifFrameInfoOut f{};
        if (!skia_rs_gif_decoder_get_frame_info(fRustDec.get(), i, &f)) {
            return false;
        }
        if (frameInfo) {
            frameInfo->fRequiredFrame = f.required_frame;
            frameInfo->fDuration = f.duration;
            frameInfo->fFullyReceived = f.fully_received;
            frameInfo->fAlphaType = static_cast<SkAlphaType>(f.alpha_type);
            frameInfo->fHasAlphaWithinBounds = f.has_alpha_within_bounds;
            frameInfo->fDisposalMethod =
                    static_cast<SkCodecAnimation::DisposalMethod>(f.disposal_method);
            frameInfo->fBlend = static_cast<SkCodecAnimation::Blend>(f.blend);
            frameInfo->fFrameRect = SkIRect::MakeLTRB(f.left, f.top, f.right, f.bottom);
        }
        return true;
    }

    int onGetRepetitionCount() override {
        return skia_rs_gif_decoder_repetition_count(fRustDec.get());
    }

    IsAnimated onIsAnimated() override {
        return static_cast<IsAnimated>(skia_rs_gif_decoder_is_animated(fRustDec.get()));
    }

    sk_sp<const SkData> getEncodedData() const override {
        SkASSERT_RELEASE(fPrivStream);
        if (auto data = fPrivStream->getData()) {
            return data;
        }
        auto dStream = fPrivStream->duplicate();
        return dStream->hasLength() ? SkData::MakeFromStream(dStream.get(), dStream->getLength())
                                    : nullptr;
    }

    SkWuffsFrameHolder fFrameHolder;
    std::unique_ptr<SkStream> fPrivStream;
    std::unique_ptr<SkiaRsGifDecoder, decltype(&skia_rs_gif_decoder_free)> fRustDec;
    raw_ptr<uint8_t, DanglingUntriaged> fIncrDecDst = nullptr;
    size_t fIncrDecRowBytes = 0;
    std::vector<SkWuffsFrame> fFrames;

    using INHERITED = SkScalingCodec;
};

const SkFrame* SkWuffsFrameHolder::onGetFrame(int i) const { return fCodec->frame(i); }

namespace SkGifDecoder {

bool IsGif(const void* buf, size_t bytesRead) {
    return skia_rs_gif_is_gif(static_cast<const uint8_t*>(buf), bytesRead);
}

std::unique_ptr<SkCodec> MakeFromStream(std::unique_ptr<SkStream> stream,
                                        SkCodec::SelectionPolicy selectionPolicy,
                                        SkCodec::Result* result) {
    SkASSERT(result);
    if (!stream) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }
    bool canSeek = stream->hasPosition() && stream->hasLength();
    if (skia_rs_gif_should_copy_stream_to_memory(static_cast<int32_t>(selectionPolicy), canSeek)) {
        stream = std::make_unique<SkMemoryStream>(SkStreamPriv::CopyStreamToData(stream.get()));
        canSeek = true;
    }

    SkiaRsGifHeaderInfo hdr{};
    std::unique_ptr<SkiaRsGifDecoder, decltype(&skia_rs_gif_decoder_free)> dec(
            skia_rs_gif_decoder_create(static_cast<int32_t>(kN32_SkColorType),
                                       canSeek,
                                       kWuffsInitFlags,
                                       make_stream_ops(stream.get()),
                                       &hdr),
            &skia_rs_gif_decoder_free);
    if (!dec) {
        *result = static_cast<SkCodec::Result>(hdr.result);
        return nullptr;
    }

    SkEncodedInfo encodedInfo = SkEncodedInfo::Make(hdr.width,
                                                    hdr.height,
                                                    static_cast<SkEncodedInfo::Color>(hdr.color),
                                                    static_cast<SkEncodedInfo::Alpha>(hdr.alpha),
                                                    hdr.bits_per_component);
    *result = SkCodec::kSuccess;
    return std::unique_ptr<SkCodec>(
            new SkWuffsCodec(std::move(encodedInfo), std::move(stream), std::move(dec)));
}

std::unique_ptr<SkCodec> Decode(std::unique_ptr<SkStream> stream,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext ctx) {
    SkCodec::Result resultStorage;
    auto policy = ctx ? *static_cast<SkCodec::SelectionPolicy*>(ctx)
                      : SkCodec::SelectionPolicy::kPreferStillImage;
    return MakeFromStream(std::move(stream), policy, outResult ? outResult : &resultStorage);
}

std::unique_ptr<SkCodec> Decode(sk_sp<const SkData> data,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext ctx) {
    if (!data) {
        if (outResult) {
            *outResult = SkCodec::kInvalidInput;
        }
        return nullptr;
    }
    return Decode(SkMemoryStream::Make(std::move(data)), outResult, ctx);
}

}  // namespace SkGifDecoder
