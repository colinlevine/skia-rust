/*
 * Thin C++ bridge for `src/codec/SkPngCodec.cpp` (keeps C/C++ setjmp/longjmp boundary for libpng).
 */

#include "src/codec/SkPngCodec.h"

#include "include/codec/SkEncodedOrigin.h"
#include "include/codec/SkPngChunkReader.h"
#include "include/codec/SkPngDecoder.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypes.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkNoncopyable.h"
#include "include/private/SkTemplates.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkPngCompositeChunkReader.h"
#include "src/codec/SkPngPriv.h"
#include "src/codec/SkSwizzler.h"
#include "src/rust_bridge/gen/skia_rs_codec_png.h"

#include <setjmp.h>
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <utility>

#include <png.h>
#include <pngconf.h>

using namespace skia_private;

#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
#include "include/android/SkAndroidFrameworkUtils.h"
#endif

#if defined(__GNUC__) && !defined(__clang__)
#pragma GCC diagnostic ignored "-Wclobbered"
#endif

#define PNG_JMPBUF(x) png_jmpbuf((png_structp)x)

void sk_warning_fn(png_structp, png_const_charp msg) {
    (void)msg;
    SkCodecPrintf("----- png warning %s\n", msg);
}

namespace {

constexpr int kSetJmpOkay = 0;
constexpr int kPngError = 1;
constexpr int kStopDecoding = 2;

void sk_error_fn(png_structp png_ptr, png_const_charp msg) {
    (void)msg;
    SkCodecPrintf("------ png error %s\n", msg);
    longjmp(PNG_JMPBUF(png_ptr), kPngError);
}

#ifdef PNG_READ_UNKNOWN_CHUNKS_SUPPORTED
int sk_read_user_chunk(png_structp png_ptr, png_unknown_chunkp chunk) {
    auto* r = static_cast<SkPngChunkReader*>(png_get_user_chunk_ptr(png_ptr));
    return r->readChunk(reinterpret_cast<const char*>(chunk->name), chunk->data, chunk->size) ? 1
                                                                                              : -1;
}
#endif

inline bool process_stream_bytes(png_structp png_ptr,
                                 png_infop info_ptr,
                                 SkStream* stream,
                                 void* buffer,
                                 size_t bufferSize,
                                 size_t length) {
    while (length > 0) {
        const size_t n = std::min(bufferSize, length);
        const size_t got = stream->read(buffer, n);
        png_process_data(png_ptr, info_ptr, static_cast<png_bytep>(buffer), got);
        if (got < n) {
            return false;
        }
        length -= n;
    }
    return true;
}

SkCodec::Result maybe_log_android_error(SkCodec::Result res) {
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    if (res == SkCodec::kErrorInInput) {
        SkAndroidFrameworkUtils::SafetyNetLog("117838472");
    }
#endif
    return res;
}

std::unique_ptr<SkCodecs::ColorProfile> read_color_profile(png_structp png_ptr, png_infop info_ptr) {
#if (PNG_LIBPNG_VER_MAJOR > 1) || (PNG_LIBPNG_VER_MAJOR == 1 && PNG_LIBPNG_VER_MINOR >= 6)
    png_bytep profile = nullptr;
    png_uint_32 length = 0;
    png_charp name = nullptr;
    int compression = 0;
    const bool hasIccp =
            (PNG_INFO_iCCP == png_get_iCCP(png_ptr, info_ptr, &name, &compression, &profile, &length));
    const bool hasSrgb = !hasIccp && (png_get_valid(png_ptr, info_ptr, PNG_INFO_sRGB) != 0);

    png_fixed_point chrm[8] = {};
    bool hasChrm = false;
    png_fixed_point gamma = 0;
    bool hasGama = false;
    if (!hasIccp && !hasSrgb) {
        hasChrm = png_get_cHRM_fixed(png_ptr, info_ptr, &chrm[0], &chrm[1], &chrm[2], &chrm[3],
                                     &chrm[4], &chrm[5], &chrm[6], &chrm[7]) != 0;
        hasGama = (PNG_INFO_gAMA == png_get_gAMA_fixed(png_ptr, info_ptr, &gamma));
    }
    int32_t chrmI32[8];
    for (int i = 0; i < 8; ++i) {
        chrmI32[i] = static_cast<int32_t>(chrm[i]);
    }

    PngColorProfilePlan plan = skia_rs_png_plan_color_profile(
            hasIccp, hasSrgb, hasChrm, chrmI32, hasGama, static_cast<int32_t>(gamma));
    if (plan.kind == 0) {  // UseIcc
        return SkCodecs::ColorProfile::MakeICCProfile(SkData::MakeWithCopy(profile, length));
    }
    if (plan.kind == 2) {  // UseCustomTfAndMatrix
        skcms_TransferFunction tf;
        skcms_Matrix3x3 mat;
        std::memcpy(&tf, &plan.transfer_fn, sizeof(tf));
        std::memcpy(&mat, &plan.to_xyzd50, sizeof(mat));
        return SkCodecs::ColorProfile::Make(tf, mat);
    }
#endif
    return nullptr;
}

class SkPngNormalDecoder final : public SkPngCodec {
public:
    SkPngNormalDecoder(SkEncodedInfo&& info,
                       std::unique_ptr<SkStream> stream,
                       sk_sp<SkPngCompositeChunkReader> reader,
                       png_structp png_ptr,
                       png_infop info_ptr,
                       std::unique_ptr<SkStream> gainmapStream,
                       std::optional<SkGainmapInfo> gainmapInfo)
            : SkPngCodec(std::move(info), std::move(stream), std::move(reader), png_ptr, info_ptr,
                         std::move(gainmapStream), gainmapInfo)
            , fState(skia_rs_png_normal_new()) {}

    static void AllRowsCallback(png_structp p, png_bytep row, png_uint_32 rowNum, int) {
        static_cast<SkPngNormalDecoder*>(png_get_progressive_ptr(p))
                ->allRowsCallback(row, static_cast<int>(rowNum));
    }
    static void RowCallback(png_structp p, png_bytep row, png_uint_32 rowNum, int) {
        static_cast<SkPngNormalDecoder*>(png_get_progressive_ptr(p))
                ->rowCallback(row, static_cast<int>(rowNum));
    }

private:
    NormalDecodeState fState;
    void* fDst = nullptr;
    size_t fRowBytes = 0;

    Result decodeAllRows(void* dst, size_t rowBytes, int* rowsDecoded) override {
        const int height = this->dimensions().height();
        png_set_progressive_read_fn(this->png_ptr(), this, nullptr, AllRowsCallback, nullptr);
        fDst = dst;
        fRowBytes = rowBytes;
        skia_rs_png_normal_start_all_rows(&fState, height);
        const bool ok = this->processData();
        int32_t written = 0;
        const auto res = static_cast<Result>(
                skia_rs_png_normal_finish_all_rows(&fState, ok, height, &written));
        if (res != kSuccess && rowsDecoded) {
            *rowsDecoded = written;
        }
        return maybe_log_android_error(res);
    }

    void allRowsCallback(png_bytep row, int rowNum) {
        skia_rs_png_normal_on_all_rows(&fState, rowNum);
        this->applyXformRow(fDst, row);
        fDst = SkTAddOffset<void>(fDst, fRowBytes);
    }

    Result setRange(int firstRow, int lastRow, void* dst, size_t rowBytes) override {
        png_set_progressive_read_fn(this->png_ptr(), this, nullptr, RowCallback, nullptr);
        fDst = dst;
        fRowBytes = rowBytes;
        skia_rs_png_normal_set_range(&fState, firstRow, lastRow);
        return kSuccess;
    }

    Result decode(int* rowsDecoded) override {
        const bool hasSw = (this->swizzler() != nullptr);
        skia_rs_png_normal_prepare_decode(&fState, hasSw, hasSw ? this->swizzler()->sampleY() : 1);
        const bool ok = this->processData();
        int32_t written = 0;
        const auto res = static_cast<Result>(
                skia_rs_png_normal_finish_decode(&fState, ok, &written));
        if (res != kSuccess && rowsDecoded) {
            *rowsDecoded = written;
        }
        return maybe_log_android_error(res);
    }

    void rowCallback(png_bytep row, int rowNum) {
        int32_t relRow = 0;
        if (!skia_rs_png_normal_relative_row(&fState, rowNum, &relRow)) {
            return;
        }
        const bool needed = !this->swizzler() || this->swizzler()->rowNeeded(relRow);
        switch (skia_rs_png_normal_on_row(&fState, rowNum, needed)) {
            case 1:  // TransformAndContinue
                this->applyXformRow(fDst, row);
                fDst = SkTAddOffset<void>(fDst, fRowBytes);
                break;
            case 2:  // TransformAndStop
                this->applyXformRow(fDst, row);
                fDst = SkTAddOffset<void>(fDst, fRowBytes);
                longjmp(PNG_JMPBUF(this->png_ptr()), kStopDecoding);
            case 3:  // Stop
                longjmp(PNG_JMPBUF(this->png_ptr()), kStopDecoding);
            default:
                break;
        }
    }
};

class SkPngInterlacedDecoder final : public SkPngCodec {
public:
    SkPngInterlacedDecoder(SkEncodedInfo&& info,
                           std::unique_ptr<SkStream> stream,
                           sk_sp<SkPngCompositeChunkReader> reader,
                           png_structp png_ptr,
                           png_infop info_ptr,
                           int numberPasses,
                           std::unique_ptr<SkStream> gainmapStream,
                           std::optional<SkGainmapInfo> gainmapInfo)
            : SkPngCodec(std::move(info), std::move(stream), std::move(reader), png_ptr, info_ptr,
                         std::move(gainmapStream), gainmapInfo)
            , fState(skia_rs_png_interlaced_new(numberPasses, this->dimensions().height())) {}

    static void InterlacedRowCallback(png_structp p, png_bytep row, png_uint_32 rowNum, int pass) {
        static_cast<SkPngInterlacedDecoder*>(png_get_progressive_ptr(p))
                ->interlacedRowCallback(row, static_cast<int>(rowNum), pass);
    }

private:
    InterlacedDecodeState fState;
    void* fDst = nullptr;
    size_t fRowBytes = 0;
    std::unique_ptr<png_byte, SkOverloadedFunctionObject<void(void*), sk_free>> fInterlaceBuffer;

    void interlacedRowCallback(png_bytep row, int rowNum, int pass) {
        const int sampleY = this->swizzler() ? this->swizzler()->sampleY() : 1;
        InterlacedRowAction action = skia_rs_png_interlaced_on_row(&fState, rowNum, pass, sampleY);
        if (action.ignore) {
            return;
        }
        png_progressive_combine_row(this->png_ptr(), fInterlaceBuffer.get() + action.buffer_offset,
                                    row);
        if (action.stop_decoding) {
            longjmp(PNG_JMPBUF(this->png_ptr()), kStopDecoding);
        }
    }

    Result setUpInterlaceBuffer(int firstRow, int lastRow) {
        const size_t pngRowBytes = png_get_rowbytes(this->png_ptr(), this->info_ptr());
        size_t bufSize = 0;
        if (!skia_rs_png_interlaced_buffer_size(pngRowBytes, lastRow - firstRow + 1, &bufSize)) {
            return kInternalError;
        }
        void* raw = bufSize ? sk_malloc_canfail(bufSize, sizeof(png_byte)) : nullptr;
        if (bufSize && !raw) {
            return kInternalError;
        }
        fInterlaceBuffer.reset(reinterpret_cast<png_byte*>(raw));
        skia_rs_png_interlaced_reset_range(&fState, firstRow, lastRow, pngRowBytes);
        return kSuccess;
    }

    Result decodeAllRows(void* dst, size_t rowBytes, int* rowsDecoded) override {
        if (Result r = this->setUpInterlaceBuffer(0, this->dimensions().height() - 1); r != kSuccess) {
            return r;
        }
        png_set_progressive_read_fn(this->png_ptr(), this, nullptr, InterlacedRowCallback, nullptr);
        const bool ok = this->processData();
        png_bytep srcRow = fInterlaceBuffer.get();
        for (int rowNum = 0; rowNum < fState.lines_decoded; ++rowNum) {
            this->applyXformRow(dst, srcRow);
            dst = SkTAddOffset<void>(dst, rowBytes);
            srcRow = SkTAddOffset<png_byte>(srcRow, fState.png_rowbytes);
        }
        int32_t written = 0;
        const auto res = static_cast<Result>(
                skia_rs_png_interlaced_finish(&fState, ok, fState.lines_decoded, &written));
        if (res != kSuccess && rowsDecoded) {
            *rowsDecoded = written;
        }
        return maybe_log_android_error(res);
    }

    Result setRange(int firstRow, int lastRow, void* dst, size_t rowBytes) override {
        if (Result r = this->setUpInterlaceBuffer(firstRow, lastRow); r != kSuccess) {
            return r;
        }
        png_set_progressive_read_fn(this->png_ptr(), this, nullptr, InterlacedRowCallback, nullptr);
        fDst = dst;
        fRowBytes = rowBytes;
        return kSuccess;
    }

    Result decode(int* rowsDecoded) override {
        const bool ok = this->processData();
        const int sampleY = this->swizzler() ? this->swizzler()->sampleY() : 1;
        InterlacedOutputSchedule sched = skia_rs_png_interlaced_output_schedule(&fState, sampleY);
        if (!sched.has_lines) {
            if (rowsDecoded) {
                *rowsDecoded = 0;
            }
            return maybe_log_android_error(ok ? kIncompleteInput : kErrorInInput);
        }
        int srcRow = sched.start_src_row;
        void* dst = fDst;
        for (int i = 0; i < sched.rows_to_write; ++i) {
            png_bytep src = SkTAddOffset<png_byte>(
                    fInterlaceBuffer.get(), fState.png_rowbytes * static_cast<size_t>(srcRow));
            this->applyXformRow(dst, src);
            dst = SkTAddOffset<void>(dst, fRowBytes);
            srcRow += sched.step;
        }
        int32_t written = 0;
        const auto res = static_cast<Result>(
                skia_rs_png_interlaced_finish(&fState, ok, sched.rows_to_write, &written));
        if (res != kSuccess && rowsDecoded) {
            *rowsDecoded = written;
        }
        return maybe_log_android_error(res);
    }
};

class AutoCleanPng : public SkNoncopyable {
public:
    AutoCleanPng(png_structp png_ptr,
                 SkStream* stream,
                 sk_sp<SkPngCompositeChunkReader> reader,
                 SkCodec** codecPtr)
            : fPng_ptr(png_ptr), fStream(stream), fChunkReader(std::move(reader)), fOutCodec(codecPtr) {}

    ~AutoCleanPng() {
        if (fPng_ptr) {
            png_destroy_read_struct(&fPng_ptr, fInfo_ptr ? &fInfo_ptr : nullptr, nullptr);
        }
    }

    void setInfoPtr(png_infop info_ptr) { fInfo_ptr = info_ptr; }

    bool decodeBounds() {
        if (setjmp(PNG_JMPBUF(fPng_ptr))) {
            return false;
        }
        png_set_progressive_read_fn(fPng_ptr, nullptr, nullptr, nullptr, nullptr);
        constexpr size_t kBufSize = 4096;
        char buffer[kBufSize];
        if (fStream->read(buffer, 8) < 8) {
            return false;
        }
        png_process_data(fPng_ptr, fInfo_ptr, reinterpret_cast<png_bytep>(buffer), 8);

        while (fStream->read(buffer, 8) == 8) {
            png_byte* chunk = reinterpret_cast<png_byte*>(buffer);
            uint32_t length = 0;
            bool isIdat = false, isIend = false;
            size_t payloadPlusCrc = 0;
            if (!skia_rs_png_parse_chunk_header(chunk, 8, &length, &isIdat, &isIend, &payloadPlusCrc)) {
                return false;
            }
            if (isIdat) {
                this->infoCallback(length);
                return true;
            }
            png_process_data(fPng_ptr, fInfo_ptr, chunk, 8);
            if (!process_stream_bytes(fPng_ptr, fInfo_ptr, fStream, buffer, kBufSize, payloadPlusCrc)) {
                return false;
            }
        }
        return false;
    }

private:
    png_structp fPng_ptr;
    png_infop fInfo_ptr = nullptr;
    SkStream* fStream;
    sk_sp<SkPngCompositeChunkReader> fChunkReader;
    SkCodec** fOutCodec;

    void infoCallback(size_t idatLength) {
        png_uint_32 w, h;
        int bitDepth, colorType;
        png_get_IHDR(fPng_ptr, fInfo_ptr, &w, &h, &bitDepth, &colorType, nullptr, nullptr, nullptr);
        const bool hasTrns = png_get_valid(fPng_ptr, fInfo_ptr, PNG_INFO_tRNS) != 0;
        png_color_8p sig = nullptr;
        const bool hasSbit = png_get_sBIT(fPng_ptr, fInfo_ptr, &sig) != 0 && sig != nullptr;

        PngDecodeHeaderPlan plan = skia_rs_png_plan_decode_header(
                colorType, bitDepth, hasTrns, hasSbit,
                hasSbit ? sig->red : 0, hasSbit ? sig->green : 0, hasSbit ? sig->blue : 0,
                hasSbit ? sig->gray : 0, hasSbit ? sig->alpha : 0);
        if (plan.strip_16) png_set_strip_16(fPng_ptr);
        if (plan.set_packing) png_set_packing(fPng_ptr);
        if (plan.expand_gray_1_2_4_to_8) png_set_expand_gray_1_2_4_to_8(fPng_ptr);
        if (plan.trns_to_alpha) png_set_tRNS_to_alpha(fPng_ptr);

        const int passes = png_set_interlace_handling(fPng_ptr);
        if (fOutCodec) {
            auto profile = read_color_profile(fPng_ptr, fInfo_ptr);
            if (!SkPngCodecBase::isCompatibleColorProfileAndType(
                        profile.get(), static_cast<SkEncodedInfo::Color>(plan.profile_check_color))) {
                profile = nullptr;
            }
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
            if (plan.android_565_sbit_warning) {
                SkAndroidFrameworkUtils::SafetyNetLog("190188264");
            }
#endif
            SkEncodedInfo encodedInfo = SkEncodedInfo::Make(
                    w, h, static_cast<SkEncodedInfo::Color>(plan.final_encoded_color),
                    static_cast<SkEncodedInfo::Alpha>(plan.encoded_alpha),
                    plan.output_bit_depth, plan.output_bit_depth, std::move(profile),
                    fChunkReader ? fChunkReader->getHdrMetadata() : skhdr::Metadata::MakeEmpty());
            auto gmStream = fChunkReader ? fChunkReader->takeGainmapStream() : nullptr;
            auto gmInfo = fChunkReader ? fChunkReader->getGainmapInfo() : std::nullopt;
            if (passes == 1) {
                *fOutCodec = new SkPngNormalDecoder(std::move(encodedInfo),
                                                    std::unique_ptr<SkStream>(fStream), fChunkReader,
                                                    fPng_ptr, fInfo_ptr, std::move(gmStream), gmInfo);
            } else {
                *fOutCodec = new SkPngInterlacedDecoder(std::move(encodedInfo),
                                                        std::unique_ptr<SkStream>(fStream),
                                                        fChunkReader, fPng_ptr, fInfo_ptr, passes,
                                                        std::move(gmStream), gmInfo);
            }
            static_cast<SkPngCodec*>(*fOutCodec)->setIdatLength(idatLength);
        }
        fPng_ptr = nullptr;
        fInfo_ptr = nullptr;
    }
};

SkCodec::Result read_header(SkStream* stream,
                            const sk_sp<SkPngCompositeChunkReader>& chunkReader,
                            SkCodec** outCodec,
                            png_structp* png_ptrp,
                            png_infop* info_ptrp) {
    png_structp png_ptr =
            png_create_read_struct(PNG_LIBPNG_VER_STRING, nullptr, sk_error_fn, ::sk_warning_fn);
    if (!png_ptr) {
        return SkCodec::kInternalError;
    }
#ifdef PNG_SET_OPTION_SUPPORTED
    png_set_option(png_ptr, PNG_MAXIMUM_INFLATE_WINDOW, PNG_OPTION_ON);
#endif
    AutoCleanPng autoClean(png_ptr, stream, chunkReader, outCodec);
    png_infop info_ptr = png_create_info_struct(png_ptr);
    if (!info_ptr) {
        return SkCodec::kInternalError;
    }
    autoClean.setInfoPtr(info_ptr);
    if (setjmp(PNG_JMPBUF(png_ptr))) {
        return SkCodec::kInvalidInput;
    }
#ifdef PNG_READ_UNKNOWN_CHUNKS_SUPPORTED
    if (chunkReader) {
        png_set_keep_unknown_chunks(png_ptr, PNG_HANDLE_CHUNK_ALWAYS, (png_const_bytep)"", 0);
        png_set_read_user_chunk_fn(png_ptr, (png_voidp)chunkReader.get(), sk_read_user_chunk);
    }
#endif
    if (!autoClean.decodeBounds()) {
        return SkCodec::kIncompleteInput;
    }
    if (png_ptrp) *png_ptrp = png_ptr;
    if (info_ptrp) *info_ptrp = info_ptr;
    return SkCodec::kSuccess;
}

}  // namespace

bool SkPngCodec::processData() {
    switch (setjmp(PNG_JMPBUF(fPng_ptr))) {
        case kPngError: return false;
        case kStopDecoding: return true;
        case kSetJmpOkay: break;
        default: SkASSERT(false);
    }
    constexpr size_t kBufSize = 4096;
    char buffer[kBufSize];
    bool iend = false;
    while (true) {
        size_t payloadPlusCrc = 0;
        if (fDecodedIdat) {
            if (this->stream()->read(buffer, 8) < 8) {
                break;
            }
            png_byte* chunk = reinterpret_cast<png_byte*>(buffer);
            png_process_data(fPng_ptr, fInfo_ptr, chunk, 8);
            uint32_t length = 0;
            bool isIdat = false;
            if (!skia_rs_png_parse_chunk_header(chunk, 8, &length, &isIdat, &iend, &payloadPlusCrc)) {
                return false;
            }
        } else {
            uint8_t idat[8];
            skia_rs_png_encode_idat_header(static_cast<uint32_t>(fIdatLength), idat);
            png_process_data(fPng_ptr, fInfo_ptr, idat, 8);
            fDecodedIdat = true;
            payloadPlusCrc = fIdatLength + 4;
        }
        if (!process_stream_bytes(fPng_ptr, fInfo_ptr, this->stream(), buffer, kBufSize, payloadPlusCrc) ||
            iend) {
            break;
        }
    }
    return true;
}

std::optional<SkSpan<const SkPngCodecBase::PaletteColorEntry>> SkPngCodec::onTryGetPlteChunk() {
    int numColors;
    png_color* palette;
    if (!png_get_PLTE(fPng_ptr, fInfo_ptr, &palette, &numColors)) {
        return std::nullopt;
    }
    return SkSpan(reinterpret_cast<const PaletteColorEntry*>(palette), numColors);
}

std::optional<SkSpan<const uint8_t>> SkPngCodec::onTryGetTrnsChunk() {
    png_bytep alphas;
    int numAlphas = 0;
    return png_get_tRNS(fPng_ptr, fInfo_ptr, &alphas, &numAlphas, nullptr)
                   ? std::optional(SkSpan(alphas, numAlphas))
                   : std::nullopt;
}

SkPngCodec::SkPngCodec(SkEncodedInfo&& encodedInfo,
                       std::unique_ptr<SkStream> stream,
                       sk_sp<SkPngCompositeChunkReader> chunkReader,
                       void* png_ptr,
                       void* info_ptr,
                       std::unique_ptr<SkStream> gainmapStream,
                       std::optional<SkGainmapInfo> gainmapInfo)
        : SkPngCodecBase(std::move(encodedInfo), std::move(stream), kTopLeft_SkEncodedOrigin,
                         std::move(chunkReader), std::move(gainmapStream), gainmapInfo)
        , fPng_ptr(png_ptr)
        , fInfo_ptr(info_ptr)
        , fIdatLength(0)
        , fDecodedIdat(false) {}

SkPngCodec::~SkPngCodec() { this->destroyReadStruct(); }

void SkPngCodec::destroyReadStruct() {
    if (fPng_ptr) {
        png_destroy_read_struct((png_struct**)&fPng_ptr, (png_info**)&fInfo_ptr, nullptr);
        fPng_ptr = fInfo_ptr = nullptr;
    }
}

SkCodec::Result SkPngCodec::initializeXforms(const SkImageInfo& dstInfo, const Options& options) {
    if (setjmp(PNG_JMPBUF((png_struct*)fPng_ptr))) {
        return kInvalidInput;
    }
    png_read_update_info(fPng_ptr, fInfo_ptr);
    return SkPngCodecBase::initializeXforms(dstInfo, options, dstInfo.width());
}

bool SkPngCodec::onRewind() {
    if (!this->rewindStream()) {
        return false;
    }
    this->destroyReadStruct();
    png_structp png_ptr;
    png_infop info_ptr;
    if (kSuccess != read_header(this->stream(), fPngChunkReader, nullptr, &png_ptr, &info_ptr)) {
        return false;
    }
    fPng_ptr = png_ptr;
    fInfo_ptr = info_ptr;
    fDecodedIdat = false;
    return true;
}

SkCodec::Result SkPngCodec::onGetPixels(const SkImageInfo& dstInfo,
                                        void* dst,
                                        size_t rowBytes,
                                        const Options& options,
                                        int* rowsDecoded) {
    if (Result r = this->initializeXforms(dstInfo, options); r != kSuccess) {
        return r;
    }
    if (options.fSubset) {
        return kUnimplemented;
    }
    this->initializeXformParams();
    return this->decodeAllRows(dst, rowBytes, rowsDecoded);
}

SkCodec::Result SkPngCodec::onStartIncrementalDecode(const SkImageInfo& dstInfo,
                                                     void* dst,
                                                     size_t rowBytes,
                                                     const SkCodec::Options& options) {
    if (Result r = this->initializeXforms(dstInfo, options); r != kSuccess) {
        return r;
    }
    int firstRow = options.fSubset ? options.fSubset->top() : 0;
    int lastRow = options.fSubset ? options.fSubset->bottom() - 1 : dstInfo.height() - 1;
    return this->setRange(firstRow, lastRow, dst, rowBytes);
}

SkCodec::Result SkPngCodec::onIncrementalDecode(int* rowsDecoded) {
    this->initializeXformParams();
    return this->decode(rowsDecoded);
}

std::unique_ptr<SkCodec> SkPngCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                    Result* result,
                                                    SkPngChunkReader* chunkReader) {
    SkASSERT(result);
    if (!stream) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }
    SkCodec* outCodec = nullptr;
    *result = read_header(stream.get(), sk_make_sp<SkPngCompositeChunkReader>(chunkReader),
                          &outCodec, nullptr, nullptr);
    if (kSuccess == *result) {
        stream.release();
    }
    return std::unique_ptr<SkCodec>(outCodec);
}

std::unique_ptr<SkCodec> SkPngCodec::onDecodeGainmap(std::unique_ptr<SkStream> stream,
                                                     SkCodec::Result* result) {
    return SkPngCodec::MakeFromStream(std::move(stream), result, fPngChunkReader.get());
}

namespace SkPngDecoder {
bool IsPng(const void* data, size_t len) { return SkPngCodecBase::IsPng(data, len); }
std::unique_ptr<SkCodec> Decode(std::unique_ptr<SkStream> stream,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext ctx) {
    SkCodec::Result resultStorage;
    return SkPngCodec::MakeFromStream(std::move(stream), outResult ? outResult : &resultStorage,
                                      static_cast<SkPngChunkReader*>(ctx));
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
}  // namespace SkPngDecoder
