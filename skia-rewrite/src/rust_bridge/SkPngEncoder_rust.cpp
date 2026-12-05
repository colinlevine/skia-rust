/*
 * Thin C++ bridge for `src/encode/SkPngEncoderImpl.cpp` (keeps C/C++ setjmp/longjmp boundary).
 */

#include "src/encode/SkPngEncoderImpl.h"

#include "include/core/SkBitmap.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkDataTable.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/encode/SkEncoder.h"
#include "include/encode/SkICC.h"
#include "include/encode/SkPngEncoder.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkGainmapInfo.h"
#include "include/private/SkHdrMetadata.h"
#include "include/private/SkNoncopyable.h"
#include "src/encode/SkPngEncoderBase.h"
#include "src/image/SkImage_Base.h"
#include "src/rust_bridge/gen/skia_rs_codec_png.h"

#include <png.h>
#include <pngconf.h>
#include <setjmp.h>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

class GrDirectContext;
class SkImage;

namespace {

void sk_error_fn(png_structp png_ptr, png_const_charp msg) {
    SkDebugf("libpng encode error: %s\n", msg);
    longjmp(png_jmpbuf(png_ptr), 1);
}

void sk_write_fn(png_structp png_ptr, png_bytep data, png_size_t len) {
    if (!static_cast<SkWStream*>(png_get_io_ptr(png_ptr))->write(data, len)) {
        png_error(png_ptr, "sk_write_fn cannot write to stream");
    }
}

#ifdef PNG_STORE_UNKNOWN_CHUNKS_SUPPORTED
void add_unknown_chunk(png_structp pngPtr, png_infop infoPtr, const char name[5], SkData* data) {
    png_unknown_chunk chunk = {};
    std::memcpy(chunk.name, name, 5);
    chunk.data = reinterpret_cast<png_byte*>(data->writable_data());
    chunk.size = data->size();
    chunk.location = PNG_HAVE_IHDR;
    png_set_unknown_chunks(pngPtr, infoPtr, &chunk, 1);
}
#endif

}  // namespace

class SkPngEncoderMgr final : SkNoncopyable {
public:
    static std::unique_ptr<SkPngEncoderMgr> Make(SkWStream* stream) {
        png_structp pngPtr =
                png_create_write_struct(PNG_LIBPNG_VER_STRING, nullptr, sk_error_fn, nullptr);
        if (!pngPtr) {
            return nullptr;
        }
        png_infop infoPtr = png_create_info_struct(pngPtr);
        if (!infoPtr) {
            png_destroy_write_struct(&pngPtr, nullptr);
            return nullptr;
        }
        png_set_write_fn(pngPtr, stream, sk_write_fn, nullptr);
        return std::unique_ptr<SkPngEncoderMgr>(new SkPngEncoderMgr(pngPtr, infoPtr));
    }

    bool setHeader(const SkPngEncoderBase::TargetInfo& targetInfo,
                   const SkImageInfo& srcInfo,
                   const SkPngEncoder::Options& options) {
        if (setjmp(png_jmpbuf(fPngPtr))) {
            return false;
        }
        const SkEncodedInfo& dstInfo = targetInfo.fDstInfo;
        PngEncodeHeaderPlan plan = skia_rs_png_encoder_plan_header(
                static_cast<int32_t>(dstInfo.color()),
                dstInfo.bitsPerComponent(),
                targetInfo.fDstRowInfo && targetInfo.fDstRowInfo->isOpaque(),
                static_cast<int32_t>(srcInfo.colorType()),
                static_cast<int32_t>(options.fFilterFlags),
                options.fZLibLevel);
        if (!plan.valid) {
            return false;
        }
        fNeedsFillerAfter = plan.needs_filler_after;
        fNeedsByteSwap = plan.needs_byte_swap;

        png_set_IHDR(fPngPtr, fInfoPtr, srcInfo.width(), srcInfo.height(),
                     dstInfo.bitsPerComponent(), plan.png_color_type, PNG_INTERLACE_NONE,
                     PNG_COMPRESSION_TYPE_BASE, PNG_FILTER_TYPE_BASE);
        if (plan.sig_bit.set) {
            png_color_8 sig{plan.sig_bit.red, plan.sig_bit.green, plan.sig_bit.blue,
                            plan.sig_bit.gray, plan.sig_bit.alpha};
            png_set_sBIT(fPngPtr, fInfoPtr, &sig);
        }
        png_set_filter(fPngPtr, PNG_FILTER_TYPE_BASE, plan.filters);
        png_set_compression_level(fPngPtr, plan.zlib_level);

        if (const auto& comments = options.fComments) {
            if (!skia_rs_png_encoder_validate_comments_count(comments->count())) {
                return false;
            }
            const int numPairs = comments->count() / 2;
            std::vector<png_text> texts(numPairs);
            std::vector<SkString> clippedKeys;
            clippedKeys.reserve(numPairs);
            for (int i = 0; i < numPairs; ++i) {
                const char* key = comments->atStr(2 * i);
                const size_t origLen = strlen(key);
                const size_t clipLen = skia_rs_png_encoder_clip_keyword_len(origLen);
                if (clipLen < origLen) {
                    clippedKeys.emplace_back(key, clipLen);
                    key = clippedKeys.back().c_str();
                }
                texts[i] = {};
                texts[i].compression = PNG_TEXT_COMPRESSION_NONE;
                texts[i].key = const_cast<png_charp>(key);
                texts[i].text = const_cast<png_charp>(comments->atStr(2 * i + 1));
            }
            png_set_text(fPngPtr, fInfoPtr, texts.data(), static_cast<int>(texts.size()));
        }
        return true;
    }

    bool setColorSpace(const SkImageInfo& info, const SkPngEncoder::Options& options) {
        if (setjmp(png_jmpbuf(fPngPtr))) {
            return false;
        }
        const bool hasCs = info.colorSpace() != nullptr;
        if (skia_rs_png_encoder_plan_color_space(
                    hasCs, hasCs && info.colorSpace()->isSRGB(), options.fHdrMetadata != nullptr) ==
            0) {
            png_set_sRGB(fPngPtr, fInfoPtr, PNG_sRGB_INTENT_PERCEPTUAL);
        } else if (auto icc = SkWriteICCProfile(info.colorSpace(), options.fHdrMetadata)) {
            png_set_iCCP(fPngPtr, fInfoPtr, "Skia", 0, icc->bytes(), icc->size());
        }
        return true;
    }

    bool setHdrMetadata(const SkPngEncoder::Options& options) {
#ifdef PNG_STORE_UNKNOWN_CHUNKS_SUPPORTED
        if (setjmp(png_jmpbuf(fPngPtr))) {
            return false;
        }
        png_set_keep_unknown_chunks(
                fPngPtr, PNG_HANDLE_CHUNK_ALWAYS,
                reinterpret_cast<png_const_bytep>("gmAP\0gdAT\0mDCV\0cLLI\0"), 4);

        if (options.fHdrMetadata) {
            skhdr::ContentLightLevelInformation clli;
            if (options.fHdrMetadata->getContentLightLevelInformation(&clli)) {
                auto data = clli.serializePngChunk();
                add_unknown_chunk(fPngPtr, fInfoPtr, "cLLI", data.get());
            }
            skhdr::MasteringDisplayColorVolume mdcv;
            if (options.fHdrMetadata->getMasteringDisplayColorVolume(&mdcv)) {
                auto data = mdcv.serialize();
                add_unknown_chunk(fPngPtr, fInfoPtr, "mDCV", data.get());
            }
        }

        const int32_t gmMode = skia_rs_png_encoder_plan_gainmap(
                options.fGainmapInfo != nullptr, options.fGainmap != nullptr);
        if (gmMode == 1) {  // BaseWithGainmap
            auto gmVersion = SkGainmapInfo::SerializeVersion();
            auto modOpts = options;
            modOpts.fGainmap = nullptr;
            modOpts.fHdrMetadata = nullptr;
            auto gmInfo = *options.fGainmapInfo;
            auto gmPixels = *options.fGainmap;
            auto targetInfo = SkPngEncoderBase::getTargetInfo(gmPixels.info());
            if (targetInfo && skia_rs_png_encoder_gainmap_supports_rgb_icc(
                                      static_cast<int32_t>(targetInfo->fDstInfo.color()))) {
                gmPixels.setColorSpace(options.fGainmapInfo->fGainmapMathColorSpace);
            } else {
                gmInfo.fGainmapMathColorSpace = nullptr;
                modOpts.fGainmapInfo = &gmInfo;
            }
            auto gmData = SkPngEncoder::Encode(gmPixels, modOpts);
            if (!gmData) {
                return false;
            }
            add_unknown_chunk(fPngPtr, fInfoPtr, "gmAP", gmVersion.get());
            add_unknown_chunk(fPngPtr, fInfoPtr, "gdAT", gmData.get());
        } else if (gmMode == 2) {  // InfoOnly
            auto data = options.fGainmapInfo->serialize();
            add_unknown_chunk(fPngPtr, fInfoPtr, "gmAP", data.get());
        }
#endif
        return true;
    }

    bool writeInfo() {
        if (setjmp(png_jmpbuf(fPngPtr))) {
            return false;
        }
        png_write_info(fPngPtr, fInfoPtr);
        if (fNeedsFillerAfter) {
            png_set_filler(fPngPtr, 0, PNG_FILLER_AFTER);
        }
        return true;
    }

    png_structp pngPtr() { return fPngPtr; }
    png_infop infoPtr() { return fInfoPtr; }
    bool needsByteSwap() const { return fNeedsByteSwap; }
    ~SkPngEncoderMgr() { png_destroy_write_struct(&fPngPtr, &fInfoPtr); }

private:
    SkPngEncoderMgr(png_structp pngPtr, png_infop infoPtr) : fPngPtr(pngPtr), fInfoPtr(infoPtr) {}
    png_structp fPngPtr;
    png_infop fInfoPtr;
    bool fNeedsFillerAfter = false;
    bool fNeedsByteSwap = false;
};

SkPngEncoderImpl::SkPngEncoderImpl(TargetInfo targetInfo,
                                   std::unique_ptr<SkPngEncoderMgr> encoderMgr,
                                   const SkPixmap& src)
        : SkPngEncoderBase(std::move(targetInfo), src), fEncoderMgr(std::move(encoderMgr)) {}

SkPngEncoderImpl::~SkPngEncoderImpl() {}

bool SkPngEncoderImpl::onEncodeRow(SkSpan<const uint8_t> row) {
    if (setjmp(png_jmpbuf(fEncoderMgr->pngPtr()))) {
        return false;
    }
    png_bytep rowPtr = const_cast<png_bytep>(row.data());
    if (fEncoderMgr->needsByteSwap()) {
        png_set_swap(fEncoderMgr->pngPtr());
    }
    png_write_rows(fEncoderMgr->pngPtr(), &rowPtr, 1);
    return true;
}

bool SkPngEncoderImpl::onFinishEncoding() {
    if (setjmp(png_jmpbuf(fEncoderMgr->pngPtr()))) {
        return false;
    }
    png_write_end(fEncoderMgr->pngPtr(), fEncoderMgr->infoPtr());
    return true;
}

namespace SkPngEncoder {
std::unique_ptr<SkEncoder> Make(SkWStream* dst, const SkPixmap& src, const Options& options) {
    if (!skia_rs_png_encoder_validate_pixmap(src.width(), src.height(),
                                             static_cast<int32_t>(src.colorType()),
                                             static_cast<int32_t>(src.alphaType()),
                                             src.addr() != nullptr, src.rowBytes())) {
        return nullptr;
    }
    auto mgr = SkPngEncoderMgr::Make(dst);
    auto targetInfo = mgr ? SkPngEncoderBase::getTargetInfo(src.info()) : std::nullopt;
    if (!targetInfo || !mgr->setHeader(*targetInfo, src.info(), options) ||
        !mgr->setColorSpace(src.info(), options) || !mgr->setHdrMetadata(options) ||
        !mgr->writeInfo()) {
        return nullptr;
    }
    return std::make_unique<SkPngEncoderImpl>(std::move(*targetInfo), std::move(mgr), src);
}

bool Encode(SkWStream* dst, const SkPixmap& src, const Options& options) {
    auto enc = Make(dst, src, options);
    return enc && enc->encodeRows(src.height());
}

sk_sp<SkData> Encode(const SkPixmap& src, const Options& options) {
    SkDynamicMemoryWStream stream;
    return Encode(&stream, src, options) ? stream.detachAsData() : nullptr;
}

sk_sp<SkData> Encode(GrDirectContext* ctx, const SkImage* img, const Options& options) {
    SkBitmap bm;
    return (img && as_IB(img)->getROPixels(ctx, &bm)) ? Encode(bm.pixmap(), options) : nullptr;
}
}  // namespace SkPngEncoder
