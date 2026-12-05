/*
 * Safe Rust bridge for src/codec/SkJpegSegmentScan.cpp & SkJpegMultiPicture.cpp.
 * Delegates JPEG segment finite-state scanning and MPF parsing/serialization to `skia-rs-codec-jpeg`.
 */

#include "src/codec/SkJpegMultiPicture.h"
#include "src/codec/SkJpegSegmentScan.h"

#include "include/core/SkData.h"
#include "src/codec/SkJpegConstants.h"
#include "src/rust_bridge/gen/skia_rs_codec_jpeg.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <vector>

namespace {

static_assert(sizeof(SkJpegSegment) == sizeof(JpegSegment) &&
              offsetof(SkJpegSegment, offset) == offsetof(JpegSegment, offset) &&
              offsetof(SkJpegSegment, marker) == offsetof(JpegSegment, marker) &&
              offsetof(SkJpegSegment, parameterLength) == offsetof(JpegSegment, parameter_length));
static_assert(sizeof(SkJpegMultiPictureParameters::Image) == sizeof(MpImage) &&
              offsetof(SkJpegMultiPictureParameters::Image, size) == offsetof(MpImage, size) &&
              offsetof(SkJpegMultiPictureParameters::Image, dataOffset) ==
                      offsetof(MpImage, data_offset));

void emit_segment_cb(void* ctx, JpegSegment seg) {
    static_cast<std::vector<SkJpegSegment>*>(ctx)->push_back(
            SkJpegSegment{seg.offset, seg.marker, seg.parameter_length});
}

void emit_mp_image_cb(void* ctx, MpImage img) {
    static_cast<std::vector<SkJpegMultiPictureParameters::Image>*>(ctx)->push_back(
            SkJpegMultiPictureParameters::Image{img.size, img.data_offset});
}

}  // namespace

////////////////////////////////////////////////////////////////////////////////////////////////////
// SkJpegSegmentScanner

SkJpegSegmentScanner::SkJpegSegmentScanner(uint8_t stopMarker) : fStopMarker(stopMarker) {
    static_assert(static_cast<int32_t>(State::kStartOfImageByte0) == 0 &&
                  static_cast<int32_t>(State::kDone) == 10 &&
                  static_cast<int32_t>(State::kError) == 11);
}

const std::vector<SkJpegSegment>& SkJpegSegmentScanner::getSegments() const { return fSegments; }

sk_sp<SkData> SkJpegSegmentScanner::GetParameters(const SkData* scannedData,
                                                  const SkJpegSegment& segment) {
    if (!scannedData) {
        return SkData::MakeEmpty();
    }
    JpegSegment rsSeg{segment.offset, segment.marker, segment.parameterLength};
    size_t offset = 0, len = 0;
    if (!skia_rs_jpeg_segment_param_range(scannedData->size(), rsSeg, &offset, &len)) {
        return SkData::MakeEmpty();
    }
    return SkData::MakeSubset(scannedData, offset, len);
}

#define SK_JPEG_SCANNER_SYNC_CALL(call_expr)                                          \
    do {                                                                              \
        SegmentScannerState st{static_cast<int32_t>(fState), fStopMarker,             \
                               fSegmentParamLengthByte0, fCurrentSegmentMarker, 0,    \
                               fOffset, fSegmentParamBytesRemaining,                  \
                               fCurrentSegmentOffset};                                \
        call_expr;                                                                    \
        fState = static_cast<State>(st.state);                                        \
        fSegmentParamLengthByte0 = st.segment_param_length_byte0;                     \
        fCurrentSegmentMarker = st.current_segment_marker;                            \
        fOffset = st.offset;                                                          \
        fSegmentParamBytesRemaining = st.segment_param_bytes_remaining;               \
        fCurrentSegmentOffset = st.current_segment_offset;                            \
    } while (false)

void SkJpegSegmentScanner::onBytes(const void* data, size_t size) {
    SK_JPEG_SCANNER_SYNC_CALL(skia_rs_jpeg_scanner_on_bytes(
            &st, static_cast<const uint8_t*>(data), size, &emit_segment_cb, &fSegments));
}

void SkJpegSegmentScanner::saveCurrentSegment(uint16_t length) {
    fSegments.push_back(SkJpegSegment{fCurrentSegmentOffset, fCurrentSegmentMarker, length});
    fCurrentSegmentMarker = 0;
    fCurrentSegmentOffset = 0;
}

void SkJpegSegmentScanner::onMarkerSecondByte(uint8_t byte) {
    SK_JPEG_SCANNER_SYNC_CALL(
            skia_rs_jpeg_scanner_on_marker_second_byte(&st, byte, &emit_segment_cb, &fSegments));
}

void SkJpegSegmentScanner::onByte(uint8_t byte) {
    SK_JPEG_SCANNER_SYNC_CALL(
            skia_rs_jpeg_scanner_on_byte(&st, byte, &emit_segment_cb, &fSegments));
}

#undef SK_JPEG_SCANNER_SYNC_CALL

////////////////////////////////////////////////////////////////////////////////////////////////////
// SkJpegMultiPictureParameters

std::unique_ptr<SkJpegMultiPictureParameters> SkJpegMultiPictureParameters::Make(
        const sk_sp<const SkData>& segmentParameters) {
    if (!segmentParameters) {
        return nullptr;
    }
    auto result = std::make_unique<SkJpegMultiPictureParameters>(0);
    if (!skia_rs_jpeg_mpf_parse(segmentParameters->bytes(), segmentParameters->size(),
                                &emit_mp_image_cb, &result->images)) {
        return nullptr;
    }
    return result;
}

sk_sp<SkData> SkJpegMultiPictureParameters::serialize(uint32_t individualImageNumber) const {
    const auto* imgs = reinterpret_cast<const MpImage*>(images.data());
    SkiaRsJpegBytes bytes = skia_rs_jpeg_mpf_serialize(imgs, images.size(), individualImageNumber);
    sk_sp<SkData> data =
            bytes.len > 0 ? SkData::MakeWithCopy(bytes.ptr, bytes.len) : SkData::MakeEmpty();
    skia_rs_jpeg_free_bytes(bytes);
    return data;
}

size_t SkJpegMultiPictureParameters::GetImageAbsoluteOffset(uint32_t dataOffset,
                                                            size_t mpSegmentOffset) {
    return skia_rs_jpeg_mpf_get_image_absolute_offset(dataOffset, mpSegmentOffset);
}

uint32_t SkJpegMultiPictureParameters::GetImageDataOffset(size_t imageAbsoluteOffset,
                                                          size_t mpSegmentOffset) {
    return skia_rs_jpeg_mpf_get_image_data_offset(imageAbsoluteOffset, mpSegmentOffset);
}
