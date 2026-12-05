/*
 * Safe Rust bridge for src/encode/SkJPEGWriteUtility.cpp, SkJpegEncoderImpl.cpp,
 * and SkJpegGainmapEncoder.cpp (`skia-rs-codec-jpeg`).
 *
 * Keeps C++ `libjpeg-turbo` `setjmp`/`longjmp` error boundaries strictly in C++
 * while delegating RGB/YUV encode planning, YUV row packing, ICC/XMP/EXIF/ISO
 * segment packetization, HDRGM XMP generation, and MPF splicing to safe Rust.
 */

#include "include/encode/SkJpegEncoder.h"
#include "include/private/SkJpegGainmapEncoder.h"
#include "src/encode/SkJPEGWriteUtility.h"
#include "src/encode/SkJpegEncoderImpl.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkYUVAInfo.h"
#include "include/core/SkYUVAPixmaps.h"
#include "include/encode/SkEncoder.h"
#include "include/encode/SkICC.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkGainmapInfo.h"
#include "include/private/SkNoncopyable.h"
#include "include/private/SkTemplates.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkJpegConstants.h"
#include "src/codec/SkJpegPriv.h"
#include "src/core/SkConvertPixels.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkMSAN.h"
#include "src/encode/SkImageEncoderPriv.h"
#include "src/image/SkImage_Base.h"
#include "src/rust_bridge/gen/skia_rs_codec_jpeg.h"

#include <setjmp.h>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

class GrDirectContext;
class SkColorSpace;
class SkImage;

extern "C" {
#include "jerror.h"   // NO_G3_REWRITE
#include "jpeglib.h"  // NO_G3_REWRITE
}

namespace {

sk_sp<SkData> bytes_to_skdata(SkiaRsJpegBytes bytes) {
    sk_sp<SkData> data =
            bytes.len > 0 ? SkData::MakeWithCopy(bytes.ptr, bytes.len) : SkData::MakeEmpty();
    skia_rs_jpeg_free_bytes(bytes);
    return data;
}

SkiaRsJpegGainmapInfo to_rs_gainmap_info(const SkGainmapInfo& g) {
    return SkiaRsJpegGainmapInfo{
            {g.fGainmapRatioMin.fR, g.fGainmapRatioMin.fG, g.fGainmapRatioMin.fB, g.fGainmapRatioMin.fA},
            {g.fGainmapRatioMax.fR, g.fGainmapRatioMax.fG, g.fGainmapRatioMax.fB, g.fGainmapRatioMax.fA},
            {g.fGainmapGamma.fR, g.fGainmapGamma.fG, g.fGainmapGamma.fB, g.fGainmapGamma.fA},
            {g.fEpsilonSdr.fR, g.fEpsilonSdr.fG, g.fEpsilonSdr.fB, g.fEpsilonSdr.fA},
            {g.fEpsilonHdr.fR, g.fEpsilonHdr.fG, g.fEpsilonHdr.fB, g.fEpsilonHdr.fA},
            g.fDisplayRatioSdr,
            g.fDisplayRatioHdr,
            static_cast<int32_t>(g.fBaseImageType),
            static_cast<int32_t>(g.fType),
            g.fGainmapMathColorSpace != nullptr,
    };
}

}  // namespace

////////////////////////////////////////////////////////////////////////////////////////////////////
// SkJPEGWriteUtility

static void sk_init_destination(j_compress_ptr cinfo) {
    auto* dest = (skjpeg_destination_mgr*)cinfo->dest;
    dest->next_output_byte = dest->fBuffer;
    dest->free_in_buffer = skjpeg_destination_mgr::kBufferSize;
}

static boolean sk_empty_output_buffer(j_compress_ptr cinfo) {
    auto* dest = (skjpeg_destination_mgr*)cinfo->dest;
    if (!dest->fStream->write(dest->fBuffer, skjpeg_destination_mgr::kBufferSize)) {
        ERREXIT(cinfo, JERR_FILE_WRITE);
        return FALSE;
    }
    dest->next_output_byte = dest->fBuffer;
    dest->free_in_buffer = skjpeg_destination_mgr::kBufferSize;
    return TRUE;
}

static void sk_term_destination(j_compress_ptr cinfo) {
    auto* dest = (skjpeg_destination_mgr*)cinfo->dest;
    size_t size = skjpeg_destination_mgr::kBufferSize - dest->free_in_buffer;
    if (size > 0 && !dest->fStream->write(dest->fBuffer, size)) {
        ERREXIT(cinfo, JERR_FILE_WRITE);
        return;
    }
    dest->fStream->flush();
}

skjpeg_destination_mgr::skjpeg_destination_mgr(SkWStream* stream) : fStream(stream) {
    this->init_destination = sk_init_destination;
    this->empty_output_buffer = sk_empty_output_buffer;
    this->term_destination = sk_term_destination;
}

void skjpeg_error_exit(j_common_ptr cinfo) {
    auto* error = static_cast<skjpeg_error_mgr*>(cinfo->err);
    (*error->output_message)(cinfo);
    jpeg_destroy(cinfo);
    if (error->fStack[0] == nullptr) {
        SK_ABORT("JPEG error with no jmp_buf set.");
    }
    longjmp(*error->fStack[0], -1);
}

////////////////////////////////////////////////////////////////////////////////////////////////////
// SkJpegEncoderMgr & SkJpegEncoderImpl

class SkJpegEncoderMgr final : SkNoncopyable {
public:
    static std::unique_ptr<SkJpegEncoderMgr> Make(SkWStream* stream) {
        return std::unique_ptr<SkJpegEncoderMgr>(new SkJpegEncoderMgr(stream));
    }

    bool initializeRGB(const SkImageInfo&,
                       const SkJpegEncoder::Options&,
                       const SkJpegMetadataEncoder::SegmentList&);
    bool initializeYUV(const SkYUVAPixmapInfo&,
                       const SkJpegEncoder::Options&,
                       const SkJpegMetadataEncoder::SegmentList&);

    jpeg_compress_struct* cinfo() { return &fCInfo; }
    skjpeg_error_mgr* errorMgr() { return &fErrMgr; }
    bool shouldUseColorXform() const { return fUseColorXform; }
    size_t storageBytes() const { return fStorageBytes; }
    bool colorTransformProc(void* dst, const void* src, int width);

    ~SkJpegEncoderMgr() { jpeg_destroy_compress(&fCInfo); }

private:
    SkJpegEncoderMgr(SkWStream* stream) : fDstMgr(stream) {
        fCInfo.err = jpeg_std_error(&fErrMgr);
        fErrMgr.error_exit = skjpeg_error_exit;
        jpeg_create_compress(&fCInfo);
        fCInfo.dest = &fDstMgr;
    }
    void initializeCommon(const SkJpegEncoder::Options&,
                          const SkJpegMetadataEncoder::SegmentList&);

    jpeg_compress_struct fCInfo;
    skjpeg_error_mgr fErrMgr;
    skjpeg_destination_mgr fDstMgr;
    std::optional<SkImageInfo> fSrcInfo;
    std::optional<SkImageInfo> fDstInfo;
    bool fUseColorXform = false;
    size_t fStorageBytes = 0;
};

bool SkJpegEncoderMgr::colorTransformProc(void* dst, const void* src, const int width) {
    SkASSERT(fUseColorXform && fSrcInfo && fDstInfo && width == fSrcInfo->width());
    return SkConvertPixels(fDstInfo.value(), dst, fDstInfo->minRowBytes(),
                           fSrcInfo.value(), src, fSrcInfo->minRowBytes());
}

bool SkJpegEncoderMgr::initializeRGB(const SkImageInfo& srcInfo,
                                     const SkJpegEncoder::Options& options,
                                     const SkJpegMetadataEncoder::SegmentList& metadataSegments) {
    RgbEncodePlan plan = skia_rs_jpeg_plan_rgb_encode(
            srcInfo.width(), static_cast<int32_t>(srcInfo.colorType()),
            static_cast<int32_t>(srcInfo.alphaType()),
            static_cast<int32_t>(options.fAlphaOption),
            static_cast<int32_t>(options.fDownsample));
    if (!plan.valid) {
        return false;
    }
    fUseColorXform = plan.use_color_xform;
    fStorageBytes = plan.storage_bytes;
    if (fUseColorXform) {
        fSrcInfo = srcInfo.makeWH(srcInfo.width(), 1);
        fDstInfo = SkImageInfo::Make(srcInfo.width(), 1,
                                     static_cast<SkColorType>(plan.xform_dst_ct),
                                     static_cast<SkAlphaType>(plan.xform_dst_at));
    }
    fCInfo.image_width = srcInfo.width();
    fCInfo.image_height = srcInfo.height();
    fCInfo.in_color_space = static_cast<J_COLOR_SPACE>(plan.jpeg_color_space);
    fCInfo.input_components = plan.num_components;
    jpeg_set_defaults(&fCInfo);
    if (plan.num_components != 1) {
        fCInfo.comp_info[0].h_samp_factor = plan.y_h_samp;
        fCInfo.comp_info[0].v_samp_factor = plan.y_v_samp;
    }
    initializeCommon(options, metadataSegments);
    return true;
}

static void yuva_copy_row(const SkYUVAPixmaps& src, int row, uint8_t* dst) {
    const int width = src.plane(0).width();
    const size_t dstLen = static_cast<size_t>(width) * 3;
    switch (src.yuvaInfo().planeConfig()) {
        case SkYUVAInfo::PlaneConfig::kY_U_V: {
            auto [ssWidthU, ssHeightU] = src.yuvaInfo().planeSubsamplingFactors(1);
            auto [ssWidthV, ssHeightV] = src.yuvaInfo().planeSubsamplingFactors(2);
            skia_rs_jpeg_yuva_copy_row_planar(
                    static_cast<const uint8_t*>(src.plane(0).addr(0, row)),
                    static_cast<size_t>(width),
                    static_cast<const uint8_t*>(src.plane(1).addr(0, row / ssHeightU)),
                    static_cast<size_t>(src.plane(1).width()),
                    static_cast<const uint8_t*>(src.plane(2).addr(0, row / ssHeightV)),
                    static_cast<size_t>(src.plane(2).width()),
                    static_cast<size_t>(ssWidthU), static_cast<size_t>(ssWidthV), dst, dstLen);
            break;
        }
        case SkYUVAInfo::PlaneConfig::kY_UV: {
            auto [ssWidthUV, ssHeightUV] = src.yuvaInfo().planeSubsamplingFactors(1);
            skia_rs_jpeg_yuva_copy_row_semi_planar(
                    static_cast<const uint8_t*>(src.plane(0).addr(0, row)),
                    static_cast<size_t>(width),
                    static_cast<const uint8_t*>(src.plane(1).addr(0, row / ssHeightUV)),
                    static_cast<size_t>(src.plane(1).width()) * 2,
                    static_cast<size_t>(ssWidthUV), dst, dstLen);
            break;
        }
        default:
            break;
    }
}

bool SkJpegEncoderMgr::initializeYUV(const SkYUVAPixmapInfo& srcInfo,
                                     const SkJpegEncoder::Options& options,
                                     const SkJpegMetadataEncoder::SegmentList& metadataSegments) {
    fCInfo.image_width = srcInfo.yuvaInfo().width();
    fCInfo.image_height = srcInfo.yuvaInfo().height();
    fCInfo.in_color_space = JCS_YCbCr;
    fCInfo.input_components = 3;
    jpeg_set_defaults(&fCInfo);

    YuvEncodePlan plan = skia_rs_jpeg_plan_yuv_encode(
            srcInfo.yuvaInfo().width(), static_cast<int32_t>(srcInfo.yuvColorSpace()),
            static_cast<int32_t>(srcInfo.dataType()),
            static_cast<int32_t>(srcInfo.yuvaInfo().planeConfig()),
            static_cast<int32_t>(srcInfo.yuvaInfo().subsampling()));
    if (!plan.valid) {
        return false;
    }
    fStorageBytes = plan.storage_bytes;
    fCInfo.comp_info[0].h_samp_factor = plan.y_h_samp;
    fCInfo.comp_info[0].v_samp_factor = plan.y_v_samp;
    initializeCommon(options, metadataSegments);
    return true;
}

void SkJpegEncoderMgr::initializeCommon(
        const SkJpegEncoder::Options& options,
        const SkJpegMetadataEncoder::SegmentList& metadataSegments) {
    fCInfo.optimize_coding = TRUE;
    jpeg_set_quality(&fCInfo, options.fQuality, TRUE);
    jpeg_start_compress(&fCInfo, TRUE);
    for (const auto& segment : metadataSegments) {
        jpeg_write_marker(&fCInfo, segment.fMarker, segment.fParameters->bytes(),
                          segment.fParameters->size());
    }
}

std::unique_ptr<SkEncoder> SkJpegEncoderImpl::MakeYUV(
        SkWStream* dst,
        const SkYUVAPixmaps& srcYUVA,
        const SkColorSpace* /*srcYUVAColorSpace*/,
        const SkJpegEncoder::Options& options,
        const SkJpegMetadataEncoder::SegmentList& metadataSegments) {
    if (!srcYUVA.isValid()) {
        return nullptr;
    }
    auto encoderMgr = SkJpegEncoderMgr::Make(dst);
    skjpeg_error_mgr::AutoPushJmpBuf jmp(encoderMgr->errorMgr());
    if (setjmp(jmp) || !encoderMgr->initializeYUV(srcYUVA.pixmapsInfo(), options, metadataSegments)) {
        return nullptr;
    }
    return std::unique_ptr<SkJpegEncoderImpl>(
            new SkJpegEncoderImpl(std::move(encoderMgr), srcYUVA));
}

std::unique_ptr<SkEncoder> SkJpegEncoderImpl::MakeRGB(
        SkWStream* dst,
        const SkPixmap& src,
        const SkJpegEncoder::Options& options,
        const SkJpegMetadataEncoder::SegmentList& metadataSegments) {
    if (!SkPixmapIsValid(src)) {
        return nullptr;
    }
    auto encoderMgr = SkJpegEncoderMgr::Make(dst);
    skjpeg_error_mgr::AutoPushJmpBuf jmp(encoderMgr->errorMgr());
    if (setjmp(jmp) || !encoderMgr->initializeRGB(src.info(), options, metadataSegments)) {
        return nullptr;
    }
    return std::unique_ptr<SkJpegEncoderImpl>(new SkJpegEncoderImpl(std::move(encoderMgr), src));
}

SkJpegEncoderImpl::SkJpegEncoderImpl(std::unique_ptr<SkJpegEncoderMgr> encoderMgr,
                                     const SkPixmap& src)
        : SkEncoder(src, encoderMgr->storageBytes()), fEncoderMgr(std::move(encoderMgr)) {}

SkJpegEncoderImpl::SkJpegEncoderImpl(std::unique_ptr<SkJpegEncoderMgr> encoderMgr,
                                     const SkYUVAPixmaps& src)
        : SkEncoder(src.plane(0), encoderMgr->storageBytes())
        , fEncoderMgr(std::move(encoderMgr))
        , fSrcYUVA(src) {}

SkJpegEncoderImpl::~SkJpegEncoderImpl() {}

bool SkJpegEncoderImpl::onEncodeRows(int numRows) {
    skjpeg_error_mgr::AutoPushJmpBuf jmp(fEncoderMgr->errorMgr());
    if (setjmp(jmp)) {
        return false;
    }
    if (fSrcYUVA) {
        for (int i = 0; i < numRows; i++) {
            yuva_copy_row(*fSrcYUVA, fCurrRow + i, fStorage.get());
            JSAMPLE* jpegSrcRow = fStorage.get();
            jpeg_write_scanlines(fEncoderMgr->cinfo(), &jpegSrcRow, 1);
        }
    } else {
        const size_t srcBytes = SkColorTypeBytesPerPixel(fSrc.colorType()) * fSrc.width();
        const size_t jpegSrcBytes = fEncoderMgr->cinfo()->input_components * fSrc.width();
        const void* srcRow = fSrc.addr(0, fCurrRow);
        for (int i = 0; i < numRows; i++) {
            JSAMPLE* jpegSrcRow = (JSAMPLE*)(const_cast<void*>(srcRow));
            if (fEncoderMgr->shouldUseColorXform()) {
                sk_msan_assert_initialized(srcRow, SkTAddOffset<const void>(srcRow, srcBytes));
                if (!fEncoderMgr->colorTransformProc((void*)fStorage.get(), srcRow, fSrc.width())) {
                    return false;
                }
                jpegSrcRow = fStorage.get();
            }
            sk_msan_assert_initialized(jpegSrcRow,
                                       SkTAddOffset<const void>(jpegSrcRow, jpegSrcBytes));
            jpeg_write_scanlines(fEncoderMgr->cinfo(), &jpegSrcRow, 1);
            srcRow = SkTAddOffset<const void>(srcRow, fSrc.rowBytes());
        }
    }
    fCurrRow += numRows;
    if (fCurrRow == fSrc.height()) {
        jpeg_finish_compress(fEncoderMgr->cinfo());
    }
    return true;
}

////////////////////////////////////////////////////////////////////////////////////////////////////
// SkJpegEncoder public API

namespace SkJpegEncoder {

static SkJpegMetadataEncoder::SegmentList make_metadata(const Options& options,
                                                        const SkColorSpace* cs) {
    SkJpegMetadataEncoder::SegmentList segments;
    SkJpegMetadataEncoder::AppendXMPStandard(segments, options.xmpMetadata);
    SkJpegMetadataEncoder::AppendICC(segments, options, cs);
    if (options.fOrigin.has_value()) {
        SkJpegMetadataEncoder::AppendOrigin(segments, options.fOrigin.value());
    }
    return segments;
}

bool Encode(SkWStream* dst, const SkPixmap& src, const Options& options) {
    auto encoder = Make(dst, src, options);
    return encoder.get() && encoder->encodeRows(src.height());
}

bool Encode(SkWStream* dst,
            const SkYUVAPixmaps& src,
            const SkColorSpace* srcColorSpace,
            const Options& options) {
    auto encoder = Make(dst, src, srcColorSpace, options);
    return encoder.get() && encoder->encodeRows(src.yuvaInfo().height());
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
    return as_IB(img)->getROPixels(ctx, &bm) ? Encode(bm.pixmap(), options) : nullptr;
}

std::unique_ptr<SkEncoder> Make(SkWStream* dst, const SkPixmap& src, const Options& options) {
    return SkJpegEncoderImpl::MakeRGB(dst, src, options, make_metadata(options, src.colorSpace()));
}

std::unique_ptr<SkEncoder> Make(SkWStream* dst,
                                const SkYUVAPixmaps& src,
                                const SkColorSpace* srcColorSpace,
                                const Options& options) {
    return SkJpegEncoderImpl::MakeYUV(
            dst, src, srcColorSpace, options, make_metadata(options, srcColorSpace));
}

}  // namespace SkJpegEncoder

////////////////////////////////////////////////////////////////////////////////////////////////////
// SkJpegMetadataEncoder

namespace SkJpegMetadataEncoder {

void AppendICC(SegmentList& segmentList,
               const SkJpegEncoder::Options& options,
               const SkColorSpace* colorSpace) {
    if (sk_sp<SkData> icc = SkWriteICCProfile(colorSpace, options.fHdrMetadata)) {
        segmentList.emplace_back(
                kICCMarker,
                bytes_to_skdata(skia_rs_jpeg_build_icc_segment_params(icc->bytes(), icc->size())));
    }
}

void AppendXMPStandard(SegmentList& segmentList, const SkData* xmpMetadata) {
    if (xmpMetadata) {
        segmentList.emplace_back(
                kXMPMarker,
                bytes_to_skdata(skia_rs_jpeg_build_xmp_standard_segment_params(
                        xmpMetadata->bytes(), xmpMetadata->size())));
    }
}

void AppendOrigin(SegmentList& segmentList, SkEncodedOrigin origin) {
    SkiaRsJpegBytes bytes{};
    if (!skia_rs_jpeg_build_origin_exif_segment_params(static_cast<uint32_t>(origin), &bytes)) {
        SkDebugf("Origin is not a valid value.\n");
        return;
    }
    segmentList.emplace_back(kExifMarker, bytes_to_skdata(bytes));
}

}  // namespace SkJpegMetadataEncoder

////////////////////////////////////////////////////////////////////////////////////////////////////
// SkJpegGainmapEncoder

static sk_sp<SkData> encode_to_data(const SkPixmap& pm,
                                    const SkJpegEncoder::Options& options,
                                    const SkJpegMetadataEncoder::SegmentList& metadataSegments) {
    SkDynamicMemoryWStream encodeStream;
    auto encoder = SkJpegEncoderImpl::MakeRGB(&encodeStream, pm, options, metadataSegments);
    return (encoder && encoder->encodeRows(pm.height())) ? encodeStream.detachAsData() : nullptr;
}

bool SkJpegGainmapEncoder::EncodeHDRGM(SkWStream* dst,
                                       const SkPixmap& base,
                                       const SkJpegEncoder::Options& baseOptions,
                                       const SkPixmap& gainmap,
                                       const SkJpegEncoder::Options& gainmapOptions,
                                       const SkGainmapInfo& gainmapInfo) {
    const bool includeUltraHDRv1 = gainmapInfo.isUltraHDRv1Compatible();
    sk_sp<SkData> exifParams = bytes_to_skdata(skia_rs_jpeg_build_minimal_exif_params());

    sk_sp<SkData> gainmapData;
    {
        SkJpegMetadataEncoder::SegmentList metadataSegments;
        metadataSegments.emplace_back(kExifMarker, exifParams);
        if (includeUltraHDRv1) {
            SkiaRsJpegGainmapInfo rsInfo = to_rs_gainmap_info(gainmapInfo);
            sk_sp<SkData> xmp = bytes_to_skdata(skia_rs_jpeg_build_gainmap_xmp(&rsInfo));
            SkJpegMetadataEncoder::AppendXMPStandard(metadataSegments, xmp.get());
        }
        if (gainmapInfo.fGainmapMathColorSpace) {
            SkJpegMetadataEncoder::AppendICC(
                    metadataSegments, gainmapOptions, gainmapInfo.fGainmapMathColorSpace.get());
        }
        sk_sp<SkData> isoBytes = gainmapInfo.serialize();
        metadataSegments.emplace_back(
                kISOGainmapMarker,
                bytes_to_skdata(skia_rs_jpeg_build_iso_gainmap_segment_params(
                        isoBytes->bytes(), isoBytes->size())));
        gainmapData = encode_to_data(gainmap, gainmapOptions, metadataSegments);
        if (!gainmapData) {
            SkCodecPrintf("Failed to encode gainmap image.\n");
            return false;
        }
    }

    sk_sp<SkData> baseData;
    {
        SkJpegMetadataEncoder::SegmentList metadataSegments;
        metadataSegments.emplace_back(kExifMarker, exifParams);
        if (includeUltraHDRv1) {
            size_t gainmapImageSize = gainmapData->size() + skia_rs_jpeg_mpf_segment_size(2, 1);
            sk_sp<SkData> baseXmp = bytes_to_skdata(
                    skia_rs_jpeg_build_base_xmp(static_cast<int32_t>(gainmapImageSize)));
            SkJpegMetadataEncoder::AppendXMPStandard(metadataSegments, baseXmp.get());
        }
        SkJpegMetadataEncoder::AppendICC(metadataSegments, baseOptions, base.colorSpace());
        sk_sp<SkData> isoVer = SkGainmapInfo::SerializeVersion();
        metadataSegments.emplace_back(
                kISOGainmapMarker,
                bytes_to_skdata(skia_rs_jpeg_build_iso_gainmap_segment_params(
                        isoVer->bytes(), isoVer->size())));
        baseData = encode_to_data(base, baseOptions, metadataSegments);
        if (!baseData) {
            SkCodecPrintf("Failed to encode base image.\n");
            return false;
        }
    }

    const SkData* images[] = {baseData.get(), gainmapData.get()};
    return MakeMPF(dst, images);
}

bool SkJpegGainmapEncoder::MakeMPF(SkWStream* dst, const SkData** images, size_t imageCount) {
    return MakeMPF(dst, SK_UNSAFE_TODO(SkSpan<const SkData* const>(images, imageCount)));
}

bool SkJpegGainmapEncoder::MakeMPF(SkWStream* dst, SkSpan<const SkData* const> images) {
    if (images.size() < 1) {
        return true;
    }
    std::vector<SkiaRsJpegSlice> slices;
    slices.reserve(images.size());
    for (const SkData* img : images) {
        slices.push_back(SkiaRsJpegSlice{img->bytes(), img->size()});
    }
    SkiaRsJpegBytes assembled{};
    if (!skia_rs_jpeg_assemble_mpf(slices.data(), slices.size(), &assembled)) {
        return false;
    }
    bool ok = dst->write(assembled.ptr, assembled.len);
    skia_rs_jpeg_free_bytes(assembled);
    return ok;
}
