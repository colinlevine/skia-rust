/*
 * Thin C++ bridge for `src/encode/SkPngEncoderBase.cpp`.
 */

#include "src/encode/SkPngEncoderBase.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkColorType.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkSpan.h"
#include "include/private/SkAssert.h"
#include "include/private/SkEncodedInfo.h"
#include "src/core/SkConvertPixels.h"
#include "src/core/SkMSAN.h"
#include "src/rust_bridge/gen/skia_rs_codec_png.h"

#include <cstddef>
#include <cstdint>
#include <optional>
#include <utility>

std::optional<SkPngEncoderBase::TargetInfo> SkPngEncoderBase::getTargetInfo(
        const SkImageInfo& srcInfo) {
    PngTargetInfoPlan plan = skia_rs_png_encoder_get_target_info(
            srcInfo.width(),
            static_cast<int32_t>(srcInfo.colorType()),
            static_cast<int32_t>(srcInfo.alphaType()));
    if (!plan.valid) {
        return std::nullopt;
    }
    SkEncodedInfo dstInfo = SkEncodedInfo::Make(
            srcInfo.width(),
            srcInfo.height(),
            static_cast<SkEncodedInfo::Color>(plan.dst_encoded_color),
            static_cast<SkEncodedInfo::Alpha>(plan.dst_encoded_alpha),
            plan.dst_bits_per_component);
    if (plan.is_alpha8) {
        return TargetInfo{std::nullopt, std::nullopt, std::move(dstInfo), plan.dst_row_size};
    }
    SkImageInfo dstRowInfo = SkImageInfo::Make(srcInfo.width(),
                                               1,
                                               static_cast<SkColorType>(plan.dst_row_ct),
                                               static_cast<SkAlphaType>(plan.dst_row_at));
    return TargetInfo{
            srcInfo.makeWH(srcInfo.width(), 1), dstRowInfo, std::move(dstInfo),
            dstRowInfo.minRowBytes()};
}

SkPngEncoderBase::SkPngEncoderBase(TargetInfo targetInfo, const SkPixmap& src)
        : SkEncoder(src, targetInfo.fDstRowSize), fTargetInfo(std::move(targetInfo)) {}

bool SkPngEncoderBase::onEncodeRows(int numRows) {
    if (!skia_rs_png_encoder_validate_rows_args(fSrc.width(), fSrc.height(), numRows)) {
        return false;
    }
    while (numRows-- > 0) {
        if (fCurrRow == fSrc.height()) {
            return false;
        }
        const void* srcRow = fSrc.addr(0, fCurrRow);
        sk_msan_assert_initialized(
                srcRow, static_cast<const uint8_t*>(srcRow) + (fSrc.width() << fSrc.shiftPerPixel()));

        if (fSrc.colorType() == kAlpha_8_SkColorType) {
            skia_rs_png_transform_a8_to_gray_alpha(
                    fStorage.get(), static_cast<const uint8_t*>(srcRow), fSrc.width());
        } else if (!SkConvertPixels(*fTargetInfo.fDstRowInfo,
                                    fStorage.get(),
                                    fTargetInfo.fDstRowSize,
                                    *fTargetInfo.fSrcRowInfo,
                                    srcRow,
                                    fTargetInfo.fSrcRowInfo->minRowBytes())) {
            return false;
        }
        if (!this->onEncodeRow(SkSpan<const uint8_t>(fStorage.get(), fTargetInfo.fDstRowSize))) {
            return false;
        }
        fCurrRow++;
    }
    if (fCurrRow == fSrc.height() && !fFinishedEncoding) {
        fFinishedEncoding = true;
        return this->onFinishEncoding();
    }
    return true;
}
