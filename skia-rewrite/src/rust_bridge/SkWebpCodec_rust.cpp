/*
 * Thin C++ bridge for `src/codec/SkWebpCodec.cpp` (P5.5.6 direct-C libwebp in `skia-rs-ffi`).
 */

#include "src/codec/SkWebpCodec.h"

#include "include/codec/SkCodec.h"
#include "include/codec/SkCodecAnimation.h"
#include "include/codec/SkWebpDecoder.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkStream.h"
#include "include/private/SkNoncopyable.h"
#include "include/private/SkTemplates.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkSampler.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkStreamPriv.h"
#include "src/rust_bridge/gen/skia_rs_codec_webp.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <optional>
#include <utility>

namespace {

size_t stream_read_cb(void* ctx, uint8_t* buf, size_t len) {
    return static_cast<SkStream*>(ctx)->read(buf, len);
}

bool stream_at_end_cb(void* ctx) { return static_cast<SkStream*>(ctx)->isAtEnd(); }

bool mem_write_cb(void* ctx, const uint8_t* data, size_t len) {
    return static_cast<SkDynamicMemoryWStream*>(ctx)->write(data, len);
}

struct FillBgCtx {
    SkImageInfo info;
    void* dst;
    size_t rowBytes;
    SkCodec::ZeroInitialized zeroInit;
};

void fill_bg_cb(void* ctx) {
    auto* c = static_cast<FillBgCtx*>(ctx);
    SkSampler::Fill(c->info, c->dst, c->rowBytes, c->zeroInit);
}

class RPBlender final : SkNoncopyable {
public:
    RPBlender(SkColorType dstCT, const SkiaRsWebpDecodeOutcome& out) {
        fRP.appendLoadDst(dstCT, &fDstCtx);
        if (out.blend_premul_dst) {
            fRP.append(SkRasterPipelineOp::premul_dst);
        }
        fRP.appendLoad(static_cast<SkColorType>(out.blend_src_ct), &fSrcCtx);
        if (out.blend_premul_src) {
            fRP.append(SkRasterPipelineOp::premul);
        }
        fRP.append(SkRasterPipelineOp::srcover);
        if (out.blend_unpremul_dst) {
            fRP.append(SkRasterPipelineOp::unpremul);
        }
        fRP.appendStore(dstCT, &fDstCtx);
    }

    void blendLine(void* dst, const void* src, int width) {
        fDstCtx = {dst, 0};
        fSrcCtx = {const_cast<void*>(src), 0};
        fRP.run(0, 0, width, 1);
    }

private:
    SkRasterPipelineContexts::MemoryCtx fDstCtx, fSrcCtx;
    SkRasterPipeline_<256> fRP;
};

}  // namespace

bool SkWebpCodec::IsWebp(const void* buf, size_t bytesRead) {
    return skia_rs_webp_is_webp(static_cast<const uint8_t*>(buf), bytesRead);
}

bool SkWebpCodec::ensureAllData() {
    if (fOnlyHeaderParsed) {
        SkDynamicMemoryWStream newData;
        newData.write(fData->data(), fData->size());
        SkStreamPriv::Copy(&newData, this->stream());
        fData = newData.detachAsData();
        fOnlyHeaderParsed = false;
        return skia_rs_webp_decoder_update_data(fRustDecoder.get(), fData->bytes(), fData->size());
    }
    return true;
}

std::unique_ptr<SkCodec> SkWebpCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                     Result* result) {
    SkASSERT(result);
    if (!stream) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }

    sk_sp<SkData> data;
    bool onlyHeaderParsed = false;
    if (stream->getMemoryBase()) {
        data = SkData::MakeWithoutCopy(stream->getMemoryBase(), stream->getLength());
    } else {
        SkDynamicMemoryWStream tempStream;
        if (!skia_rs_webp_read_header_from_stream(stream_read_cb,
                                                  stream_at_end_cb,
                                                  stream.get(),
                                                  mem_write_cb,
                                                  &tempStream,
                                                  &onlyHeaderParsed)) {
            *result = kIncompleteInput;
            return nullptr;
        }
        data = tempStream.detachAsData();
        if (!onlyHeaderParsed) {
            stream.reset(nullptr);
        }
    }

    SkiaRsWebpHeaderInfo hdr{};
    SkAutoTCallVProc<SkiaRsWebpDecoder, skia_rs_webp_decoder_free> dec(
            skia_rs_webp_decoder_create(data->bytes(), data->size(), &hdr));
    if (!dec) {
        *result = static_cast<SkCodec::Result>(hdr.result);
        return nullptr;
    }

    std::unique_ptr<SkCodecs::ColorProfile> profile;
    if (hdr.icc_ptr && hdr.icc_len > 0) {
        profile = SkCodecs::ColorProfile::MakeICCProfile(
                SkData::MakeWithCopy(hdr.icc_ptr, hdr.icc_len));
        if (profile &&
            !skia_rs_webp_should_keep_color_profile(static_cast<int32_t>(profile->dataSpace()))) {
            profile = nullptr;
        }
    }

    *result = kSuccess;
    SkEncodedInfo info = SkEncodedInfo::Make(hdr.width,
                                             hdr.height,
                                             static_cast<SkEncodedInfo::Color>(hdr.encoded_color),
                                             static_cast<SkEncodedInfo::Alpha>(hdr.encoded_alpha),
                                             8,
                                             std::move(profile));
    return std::unique_ptr<SkCodec>(new SkWebpCodec(std::move(info),
                                                    std::move(stream),
                                                    dec.release(),
                                                    std::move(data),
                                                    static_cast<SkEncodedOrigin>(hdr.origin),
                                                    onlyHeaderParsed));
}

SkWebpCodec::Frame* SkWebpCodec::FrameHolder::appendNewFrame(bool hasAlpha) {
    const int i = this->size();
    fFrames.emplace_back(
            i, hasAlpha ? SkEncodedInfo::kUnpremul_Alpha : SkEncodedInfo::kOpaque_Alpha);
    return &fFrames[i];
}

bool SkWebpCodec::onGetValidSubset(SkIRect* desiredSubset) const {
    if (!desiredSubset) {
        return false;
    }
    const SkISize dims = this->dimensions();
    return skia_rs_webp_get_valid_subset(dims.width(),
                                         dims.height(),
                                         &desiredSubset->fLeft,
                                         &desiredSubset->fTop,
                                         &desiredSubset->fRight,
                                         &desiredSubset->fBottom);
}

int SkWebpCodec::onGetRepetitionCount() {
    return skia_rs_webp_decoder_repetition_count(fRustDecoder.get());
}

SkCodec::IsAnimated SkWebpCodec::onIsAnimated() {
    return skia_rs_webp_decoder_is_animated(fRustDecoder.get()) ? IsAnimated::kYes
                                                                : IsAnimated::kNo;
}

bool SkWebpCodec::onRewind() { return true; }

int SkWebpCodec::onGetFrameCount() {
    if (!skia_rs_webp_decoder_is_animated(fRustDecoder.get())) {
        return 1;
    }
    const int oldCount = fFrameHolder.size();
    if (skia_rs_webp_decoder_has_failed(fRustDecoder.get())) {
        return oldCount;
    }
    if (!ensureAllData()) {
        return 0;
    }
    const SkiaRsWebpFrameDesc* added = nullptr;
    size_t addedCount = 0;
    skia_rs_webp_decoder_populate_frames(
            fRustDecoder.get(), static_cast<size_t>(oldCount), &added, &addedCount);
    if (addedCount > 0) {
        fFrameHolder.reserve(oldCount + static_cast<int>(addedCount));
        for (size_t i = 0; i < addedCount; ++i) {
            const auto& d = added[i];
            Frame* frame = fFrameHolder.appendNewFrame(
                    static_cast<SkEncodedInfo::Alpha>(d.reported_alpha) !=
                    SkEncodedInfo::kOpaque_Alpha);
            frame->setXYWH(d.x_offset, d.y_offset, d.width, d.height);
            frame->setDisposalMethod(
                    static_cast<SkCodecAnimation::DisposalMethod>(d.disposal_method));
            frame->setDuration(d.duration);
            frame->setBlend(static_cast<SkCodecAnimation::Blend>(d.blend));
            fFrameHolder.setAlphaAndRequiredFrame(frame);
        }
    }
    return fFrameHolder.size();
}

const SkFrame* SkWebpCodec::FrameHolder::onGetFrame(int i) const { return this->frame(i); }

const SkWebpCodec::Frame* SkWebpCodec::FrameHolder::frame(int i) const {
    return (i >= 0 && i < this->size()) ? &fFrames[i] : nullptr;
}

bool SkWebpCodec::onGetFrameInfo(int i, FrameInfo* frameInfo) const {
    const Frame* frame = fFrameHolder.frame(i);
    if (!frame) {
        return false;
    }
    if (frameInfo) {
        frame->fillIn(frameInfo, true);
    }
    return true;
}

SkCodec::Result SkWebpCodec::onGetPixels(const SkImageInfo& dstInfo,
                                         void* dst,
                                         size_t rowBytes,
                                         const Options& options,
                                         int* rowsDecodedPtr) {
    if (!ensureAllData()) {
        return kInvalidInput;
    }
    const int index = options.fFrameIndex;
    const bool independent =
            index == 0 ? true : (fFrameHolder.frame(index)->getRequiredFrame() == kNoFrame);

    FillBgCtx fillCtx{dstInfo, dst, rowBytes, options.fZeroInitialized};
    SkiaRsWebpDecodeOutcome out{};
    const auto result = static_cast<SkCodec::Result>(skia_rs_webp_decoder_decode_frame(
            fRustDecoder.get(),
            index,
            independent,
            options.fSubset != nullptr,
            options.fSubset ? options.fSubset->fLeft : 0,
            options.fSubset ? options.fSubset->fTop : 0,
            options.fSubset ? options.fSubset->fRight : 0,
            options.fSubset ? options.fSubset->fBottom : 0,
            dstInfo.width(),
            dstInfo.height(),
            static_cast<int32_t>(dstInfo.colorType()),
            static_cast<int32_t>(dstInfo.alphaType()),
            static_cast<uint8_t*>(dst),
            rowBytes,
            dstInfo.computeByteSize(rowBytes),
            this->colorXform(),
            fill_bg_cb,
            &fillCtx,
            &out));
    if (result != kSuccess && result != kIncompleteInput) {
        return result;
    }
    if (out.write_rows_decoded_ptr && rowsDecodedPtr) {
        *rowsDecodedPtr = out.rows_decoded_out;
    }
    if (out.rows_decoded <= 0) {
        return result;
    }

    dst = SkTAddOffset<void>(dst, out.dst_byte_offset);
    if (this->colorXform()) {
        const uint32_t* xformSrc = reinterpret_cast<const uint32_t*>(out.src_ptr);
        SkBitmap tmp;
        void* xformDst = dst;
        if (out.blend_use_tmp_xform_row) {
            tmp.allocPixels(dstInfo.makeWH(out.scaled_width, 1));
            xformDst = tmp.getPixels();
        }
        std::optional<RPBlender> blender;
        if (out.blend_active) {
            blender.emplace(dstInfo.colorType(), out);
        }
        for (int y = 0; y < out.rows_decoded; ++y) {
            this->applyColorXform(xformDst, xformSrc, out.scaled_width);
            if (out.blend_active) {
                blender->blendLine(dst, xformDst, out.scaled_width);
                dst = SkTAddOffset<void>(dst, rowBytes);
            } else {
                xformDst = SkTAddOffset<void>(xformDst, rowBytes);
            }
            xformSrc = SkTAddOffset<const uint32_t>(xformSrc, out.src_row_bytes);
        }
    } else if (out.blend_active) {
        RPBlender blender(dstInfo.colorType(), out);
        const uint8_t* src = out.src_ptr;
        for (int y = 0; y < out.rows_decoded; ++y) {
            blender.blendLine(dst, src, out.scaled_width);
            src = SkTAddOffset<const uint8_t>(src, out.src_row_bytes);
            dst = SkTAddOffset<void>(dst, rowBytes);
        }
    }
    return result;
}

SkWebpCodec::SkWebpCodec(SkEncodedInfo&& info,
                         std::unique_ptr<SkStream> stream,
                         SkiaRsWebpDecoder* dec,
                         sk_sp<SkData> data,
                         SkEncodedOrigin origin,
                         bool onlyHeaderParsed)
        : INHERITED(std::move(info), skcms_PixelFormat_BGRA_8888, std::move(stream), origin)
        , fData(std::move(data))
        , fRustDecoder(dec)
        , fOnlyHeaderParsed(onlyHeaderParsed) {
    const auto& eInfo = this->getEncodedInfo();
    fFrameHolder.setScreenSize(eInfo.width(), eInfo.height());
}

namespace SkWebpDecoder {
bool IsWebp(const void* data, size_t len) { return SkWebpCodec::IsWebp(data, len); }

std::unique_ptr<SkCodec> Decode(std::unique_ptr<SkStream> stream,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext) {
    SkCodec::Result resultStorage;
    return SkWebpCodec::MakeFromStream(std::move(stream), outResult ? outResult : &resultStorage);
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
}  // namespace SkWebpDecoder
