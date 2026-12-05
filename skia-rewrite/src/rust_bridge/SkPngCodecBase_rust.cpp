/*
 * Thin C++ bridge for `SkPngCodecBase` and `SkPngCompositeChunkReader`.
 */

#include "src/codec/SkPngCodecBase.h"
#include "src/codec/SkPngCompositeChunkReader.h"

#include "include/codec/SkCodec.h"
#include "include/codec/SkEncodedImageFormat.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRect.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/private/SkAssert.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkGainmapInfo.h"
#include "include/private/SkHdrMetadata.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkColorPalette.h"
#include "src/codec/SkSwizzler.h"
#include "src/rust_bridge/gen/skia_rs_codec_png.h"

#include <cstddef>
#include <cstdint>
#include <tuple>
#include <utility>

namespace {

#ifdef SK_PMCOLOR_IS_RGBA
constexpr bool kPmColorIsRgba = true;
#else
constexpr bool kPmColorIsRgba = false;
#endif

skcms_PixelFormat ToPixelFormat(const SkEncodedInfo& info) {
    return static_cast<skcms_PixelFormat>(skia_rs_png_to_skcms_pixel_format(
            static_cast<int32_t>(info.color()), info.bitsPerComponent()));
}

}  // namespace

SkPngCodecBase::~SkPngCodecBase() = default;

bool SkPngCodecBase::IsPng(const void* buf, size_t len) {
    return skia_rs_png_is_png(static_cast<const uint8_t*>(buf), len);
}

bool SkPngCodecBase::isCompatibleColorProfileAndType(const SkCodecs::ColorProfile* profile,
                                                     SkEncodedInfo::Color color) {
    return skia_rs_png_is_compatible_color_profile(
            profile != nullptr,
            profile ? static_cast<int32_t>(profile->dataSpace()) : 0,
            static_cast<int32_t>(color));
}

SkPngCodecBase::SkPngCodecBase(SkEncodedInfo&& encodedInfo,
                               std::unique_ptr<SkStream> stream,
                               SkEncodedOrigin origin,
                               sk_sp<SkPngCompositeChunkReader> chunkReader,
                               std::unique_ptr<SkStream> gainmapStream,
                               std::optional<SkGainmapInfo> gainmapInfo)
        : SkCodec(std::move(encodedInfo), ToPixelFormat(encodedInfo), std::move(stream), origin)
        , fPngChunkReader(std::move(chunkReader))
        , fGainmapStream(std::move(gainmapStream))
        , fGainmapInfo(gainmapInfo) {}

SkEncodedImageFormat SkPngCodecBase::onGetEncodedFormat() const { return SkEncodedImageFormat::kPNG; }

SkCodec::Result SkPngCodecBase::initializeXforms(const SkImageInfo& dstInfo,
                                                 const Options& options,
                                                 int frameWidth) {
    XformInitPlan plan = skia_rs_png_plan_xform_init(
            static_cast<int32_t>(this->getEncodedInfo().color()),
            this->getEncodedInfo().bitsPerComponent(),
            this->getEncodedInfo().bitsPerPixel(),
            dstInfo.width(),
            frameWidth,
            options.fSubset != nullptr,
            this->colorXform());
    if (plan.result != static_cast<int32_t>(kSuccess)) {
        return static_cast<Result>(plan.result);
    }

    fXformWidth = frameWidth;
    fEncodedRowBytes = plan.encoded_row_bytes;
    fSwizzler.reset(nullptr);

    if (plan.color_only_mode) {
        fXformMode = kColorOnly_XformMode;
    } else {
        if (plan.need_color_table && !this->createColorTable(dstInfo)) {
            return kInvalidInput;
        }
        if (Result r = this->initializeSwizzler(
                    dstInfo, options, plan.skip_format_conversion, frameWidth);
            r != kSuccess) {
            return r;
        }
    }
    return this->allocateStorage(dstInfo);
}

void SkPngCodecBase::initializeXformParams() {
    if (fXformMode != kColorOnly_XformMode) {
        fXformWidth = this->swizzler()->swizzleWidth();
    }
    SkAssertResult(skia_rs_png_compute_dst_row_size(
            fXformWidth, static_cast<uint32_t>(this->dstInfo().bytesPerPixel()), &fDstRowSize));
}

SkCodec::Result SkPngCodecBase::allocateStorage(const SkImageInfo& dstInfo) {
    fStorage.reset();
    if (fXformMode == kSwizzleOnly_XformMode) {
        return kSuccess;
    }
    return fStorage.allocateFromBudget(
            this,
            skia_rs_png_compute_storage_bytes(static_cast<int32_t>(fXformMode),
                                              this->getEncodedInfo().bitsPerPixel(),
                                              dstInfo.width()),
            /*zeroInit=*/false);
}

SkCodec::Result SkPngCodecBase::initializeSwizzler(const SkImageInfo& dstInfo,
                                                   const Options& options,
                                                   bool skipFormatConversion,
                                                   int frameWidth) {
    SwizzlerPlan plan = skia_rs_png_plan_swizzler(
            static_cast<int32_t>(this->getEncodedInfo().color()),
            this->getEncodedInfo().bitsPerComponent(),
            static_cast<int32_t>(dstInfo.colorType()),
            static_cast<int32_t>(dstInfo.alphaType()),
            static_cast<int32_t>(options.fZeroInitialized),
            this->colorXform(),
            this->xformOnDecode(),
            skipFormatConversion,
            options.fSubset != nullptr);

    fXformMode = static_cast<XformMode>(plan.xform_mode);
    SkImageInfo swizzlerInfo = dstInfo.makeColorType(static_cast<SkColorType>(plan.swizzler_ct))
                                       .makeAlphaType(static_cast<SkAlphaType>(plan.swizzler_at));
    Options swizzlerOpts = options;
    swizzlerOpts.fZeroInitialized = static_cast<ZeroInitialized>(plan.swizzler_zero_init);

    SkIRect frameRect = SkIRect::MakeWH(frameWidth, 1);
    const SkIRect* frameRectPtr = plan.use_frame_rect ? &frameRect : nullptr;
    if (plan.use_simple_swizzler) {
        fSwizzler = SkSwizzler::MakeSimple(
                plan.simple_src_bpp, swizzlerInfo, swizzlerOpts, frameRectPtr);
    } else {
        fSwizzler = SkSwizzler::Make(this->getEncodedInfo(),
                                     SkCodecPriv::GetColorPtr(fColorTable.get()),
                                     swizzlerInfo,
                                     swizzlerOpts,
                                     frameRectPtr);
    }
    return fSwizzler ? kSuccess : kUnimplemented;
}

SkSampler* SkPngCodecBase::getSampler(bool createIfNecessary) {
    if (!fSwizzler && createIfNecessary) {
        std::ignore = this->initializeSwizzler(
                this->dstInfo(), this->options(), true, this->dstInfo().width());
    }
    return fSwizzler.get();
}

void SkPngCodecBase::applyXformRow(SkSpan<uint8_t> dstRow, SkSpan<const uint8_t> srcRow) {
    SkASSERT_RELEASE(dstRow.size() >= fDstRowSize && srcRow.size() >= fEncodedRowBytes);
    applyXformRow(dstRow.data(), srcRow.data());
}

void SkPngCodecBase::applyXformRow(void* dstRow, const uint8_t* srcRow) {
    switch (fXformMode) {
        case kSwizzleOnly_XformMode:
            fSwizzler->swizzle(dstRow, srcRow);
            break;
        case kColorOnly_XformMode:
            this->applyColorXform(dstRow, srcRow, fXformWidth);
            break;
        case kSwizzleColor_XformMode:
            fSwizzler->swizzle(fStorage.data(), srcRow);
            this->applyColorXform(dstRow, fStorage.data(), fXformWidth);
            break;
    }
}

bool SkPngCodecBase::createColorTable(const SkImageInfo& dstInfo) {
    if (fDstInfoOfPreviousColorTableCreation && *fDstInfoOfPreviousColorTableCreation == dstInfo) {
        return !!fColorTable;
    }
    fColorTable.reset();
    fDstInfoOfPreviousColorTableCreation = dstInfo;

    auto maybePlte = this->onTryGetPlteChunk();
    if (!maybePlte) {
        return false;
    }
    auto maybeTrns = this->onTryGetTrnsChunk();
    SkPMColor colorTable[256];
    ColorTablePopulateResult pop = skia_rs_png_populate_color_table(
            reinterpret_cast<const uint8_t*>(maybePlte->data()),
            maybePlte->size(),
            maybeTrns ? maybeTrns->data() : nullptr,
            maybeTrns ? maybeTrns->size() : 0,
            this->getEncodedInfo().bitsPerComponent(),
            static_cast<int32_t>(this->getEncodedInfo().alpha()),
            static_cast<int32_t>(dstInfo.colorType()),
            static_cast<int32_t>(dstInfo.alphaType()),
            this->colorXform(),
            this->xformOnDecode(),
            kPmColorIsRgba,
            colorTable);
    if (pop.max_colors == 0) {
        return false;
    }
    if (pop.should_xform_table) {
        this->applyColorXform(colorTable, colorTable, pop.num_colors);
    }
    skia_rs_png_pad_color_table(colorTable, pop.num_colors, pop.max_colors);
    fColorTable.reset(new SkColorPalette(colorTable, pop.max_colors));
    return true;
}

bool SkPngCodecBase::onGetGainmapCodec(SkGainmapInfo* info,
                                       std::unique_ptr<SkCodec>* gainmapCodec) {
    if (!fGainmapStream) {
        return false;
    }
    sk_sp<const SkData> data = fGainmapStream->getData();
    if (!data || !SkPngCodecBase::IsPng(data->bytes(), data->size())) {
        return false;
    }
    SkCodec::Result result;
    auto codec = this->onDecodeGainmap(fGainmapStream->duplicate(), &result);
    if (!codec || result != SkCodec::Result::kSuccess) {
        return false;
    }
    bool hasInfo = codec->onGetGainmapInfo(info);
    if (hasInfo && gainmapCodec) {
        if (info->fGainmapMathColorSpace) {
            if (const auto* cp = codec->getEncodedInfo().colorProfile()) {
                if (auto cs = cp->getExactColorSpace()) {
                    info->fGainmapMathColorSpace = std::move(cs);
                }
            }
        }
        *gainmapCodec = std::move(codec);
    }
    return hasInfo;
}

bool SkPngCodecBase::onGetGainmapInfo(SkGainmapInfo* info) {
    if (!fGainmapInfo) {
        return false;
    }
    if (info) {
        *info = *fGainmapInfo;
    }
    return true;
}

bool SkPngCompositeChunkReader::readChunk(const char tag[], const void* data, size_t length) {
    if (fChunkReader && !fChunkReader->readChunk(tag, data, length)) {
        return false;
    }
    switch (skia_rs_png_classify_unknown_chunk(tag, data == nullptr, length)) {
        case 1: {  // GainmapInfo
            SkMemoryStream stream(data, length);
            SkGainmapInfo info;
            if (SkGainmapInfo::Parse(stream.getData().get(), info)) {
                fGainmapInfo.emplace(std::move(info));
            }
            break;
        }
        case 2:  // GainmapData
            fGainmapStream = SkMemoryStream::MakeCopy(data, length);
            break;
        case 3: {  // cLLI
            skhdr::ContentLightLevelInformation clli;
            if (clli.parsePngChunk(SkData::MakeWithoutCopy(data, length).get())) {
                fHdrMetadata.setContentLightLevelInformation(clli);
            }
            break;
        }
        case 4: {  // mDCV
            skhdr::MasteringDisplayColorVolume mdcv;
            if (mdcv.parse(SkData::MakeWithoutCopy(data, length).get())) {
                fHdrMetadata.setMasteringDisplayColorVolume(mdcv);
            }
            break;
        }
        default:
            break;
    }
    return true;
}
