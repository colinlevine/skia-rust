/*
 * Thin C++ bridge for `src/codec/SkIcoCodec.cpp`.
 */

#include "src/codec/SkIcoCodec.h"

#include "include/codec/SkIcoDecoder.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSize.h"
#include "include/core/SkStream.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkTArray.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkBmpCodec.h"
#include "src/codec/SkCodecPriv.h"
#include "src/core/SkStreamPriv.h"
#include "src/rust_bridge/gen/skia_rs_codec_bmp.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <utility>
#include <vector>

#if defined(SK_CODEC_DECODES_PNG_WITH_LIBPNG)
#include "include/codec/SkPngDecoder.h"
#elif defined(SK_CODEC_DECODES_PNG_WITH_RUST)
#include "include/codec/SkPngRustDecoder.h"
#else
#error "Must define either SK_CODEC_DECODES_PNG_WITH_LIBPNG or SK_CODEC_DECODES_PNG_WITH_RUST"
#endif

namespace {
inline ISize to_rs_size(SkISize s) { return {s.fWidth, s.fHeight}; }

std::vector<ISize> collect_dims(const skia_private::TArray<std::unique_ptr<SkCodec>>& codecs) {
    std::vector<ISize> dims;
    dims.reserve(codecs.size());
    for (int i = 0; i < codecs.size(); ++i) {
        dims.push_back(to_rs_size(codecs[i]->dimensions()));
    }
    return dims;
}
}  // namespace

bool SkIcoCodec::IsIco(const void* buffer, size_t bytesRead) {
    return skia_rs_ico_is_ico(static_cast<const uint8_t*>(buffer), bytesRead);
}

std::unique_ptr<SkCodec> SkIcoCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                    Result* result) {
    SkASSERT(result);
    if (!stream) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }

    sk_sp<const SkData> data;
    if (stream->getMemoryBase()) {
        data = SkData::MakeWithoutCopy(stream->getMemoryBase(), stream->getLength());
    } else {
        data = SkStreamPriv::CopyStreamToData(stream.get());
        stream.reset(nullptr);
    }

    SkiaRsIcoEntry* rawEntries = nullptr;
    size_t entryCount = 0;
    int32_t defaultResult = static_cast<int32_t>(kInvalidInput);
    if (auto parseRes = static_cast<Result>(skia_rs_ico_parse_directory(
                data->bytes(), data->size(), &rawEntries, &entryCount, &defaultResult));
        parseRes != kSuccess) {
        *result = parseRes;
        return nullptr;
    }
    struct EntriesGuard {
        SkiaRsIcoEntry* ptr;
        size_t count;
        ~EntriesGuard() { skia_rs_ico_free_entries(ptr, count); }
    } guard{rawEntries, entryCount};

    *result = static_cast<Result>(defaultResult);
    auto codecs = std::make_unique<skia_private::TArray<std::unique_ptr<SkCodec>>>(
            static_cast<int>(entryCount));
    for (size_t i = 0; i < entryCount; ++i) {
        sk_sp<const SkData> embeddedData =
                SkData::MakeSubset(data.get(), rawEntries[i].offset, rawEntries[i].size);
        auto embeddedStream = SkMemoryStream::Make(embeddedData);
        std::unique_ptr<SkCodec> codec;
        Result ignoredResult;
#if defined(SK_CODEC_DECODES_PNG_WITH_LIBPNG)
        const bool isPng = SkPngDecoder::IsPng(embeddedData->bytes(), embeddedData->size());
#elif defined(SK_CODEC_DECODES_PNG_WITH_RUST)
        const bool isPng = SkPngRustDecoder::IsPng(embeddedData->bytes(), embeddedData->size());
#endif
        if (isPng) {
            codec = SkCodec::MakeFromStream(std::move(embeddedStream), &ignoredResult);
            if (!codec && !SkCodecs::HasDecoder("png")) {
                auto fallbackStream = SkMemoryStream::Make(embeddedData);
#if defined(SK_CODEC_DECODES_PNG_WITH_LIBPNG)
                codec = SkPngDecoder::Decode(std::move(fallbackStream), &ignoredResult);
#elif defined(SK_CODEC_DECODES_PNG_WITH_RUST)
                codec = SkPngRustDecoder::Decode(std::move(fallbackStream), &ignoredResult);
#endif
            }
        } else {
            codec = SkBmpCodec::MakeFromIco(std::move(embeddedStream), &ignoredResult);
        }
        if (codec) {
            codecs->push_back(std::move(codec));
        }
    }
    if (codecs->empty()) {
        return nullptr;
    }

    std::vector<size_t> minByteSizes;
    minByteSizes.reserve(codecs->size());
    for (int i = 0; i < codecs->size(); ++i) {
        minByteSizes.push_back(codecs->at(i)->getInfo().computeMinByteSize());
    }
    const int maxIndex = static_cast<int>(
            skia_rs_ico_select_largest_codec(minByteSizes.data(), minByteSizes.size()));
    auto maxInfo = codecs->at(maxIndex)->getEncodedInfo().copy();
    *result = kSuccess;
    return std::unique_ptr<SkCodec>(
            new SkIcoCodec(std::move(maxInfo), std::move(stream), std::move(codecs)));
}

SkIcoCodec::SkIcoCodec(SkEncodedInfo&& info,
                       std::unique_ptr<SkStream> stream,
                       std::unique_ptr<skia_private::TArray<std::unique_ptr<SkCodec>>> codecs)
        : INHERITED(std::move(info), skcms_PixelFormat(), std::move(stream))
        , fEmbeddedCodecs(std::move(codecs))
        , fCurrCodec(nullptr) {}

SkISize SkIcoCodec::onGetScaledDimensions(float desiredScale) const {
    auto dims = collect_dims(*fEmbeddedCodecs);
    ISize s = skia_rs_ico_get_scaled_dimensions(
            to_rs_size(this->dimensions()), desiredScale, dims.data(), dims.size());
    return SkISize::Make(s.width, s.height);
}

int SkIcoCodec::chooseCodec(const SkISize& requestedSize, int startIndex) {
    auto dims = collect_dims(*fEmbeddedCodecs);
    return skia_rs_ico_choose_codec(dims.data(), dims.size(), to_rs_size(requestedSize), startIndex);
}

bool SkIcoCodec::onDimensionsSupported(const SkISize& dim) { return this->chooseCodec(dim, 0) >= 0; }

SkCodec::Result SkIcoCodec::onGetPixels(const SkImageInfo& dstInfo,
                                        void* dst,
                                        size_t dstRowBytes,
                                        const Options& opts,
                                        int* rowsDecoded) {
    if (opts.fSubset) {
        return kUnimplemented;
    }
    SkCodec::Result result = kInvalidScale;
    for (int index = 0; (index = this->chooseCodec(dstInfo.dimensions(), index)) >= 0; ++index) {
        result = fEmbeddedCodecs->at(index)->getPixels(dstInfo, dst, dstRowBytes, &opts);
        if (result == kSuccess || result == kIncompleteInput) {
            *rowsDecoded = dstInfo.height();
            return result;
        }
    }
    return result;
}

SkCodec::Result SkIcoCodec::onStartScanlineDecode(const SkImageInfo& dstInfo,
                                                  const SkCodec::Options& options) {
    SkCodec::Result result = kInvalidScale;
    for (int index = 0; (index = this->chooseCodec(dstInfo.dimensions(), index)) >= 0; ++index) {
        SkCodec* embedded = fEmbeddedCodecs->at(index).get();
        result = embedded->startScanlineDecode(dstInfo, &options);
        if (kSuccess == result) {
            fCurrCodec = embedded;
            return result;
        }
    }
    return result;
}

int SkIcoCodec::onGetScanlines(void* dst, int count, size_t rowBytes) {
    return fCurrCodec->getScanlines(dst, count, rowBytes);
}

bool SkIcoCodec::onSkipScanlines(int count) { return fCurrCodec->skipScanlines(count); }

bool SkIcoCodec::onSupportsIncrementalDecode(const SkImageInfo& dstInfo) {
    for (int i = 0; (i = this->chooseCodec(dstInfo.dimensions(), i)) >= 0; ++i) {
        if ((*fEmbeddedCodecs)[i]->onSupportsIncrementalDecode(dstInfo)) {
            return true;
        }
    }
    return false;
}

SkCodec::Result SkIcoCodec::onStartIncrementalDecode(const SkImageInfo& dstInfo,
                                                     void* pixels,
                                                     size_t rowBytes,
                                                     const SkCodec::Options& options) {
    for (int index = 0; (index = this->chooseCodec(dstInfo.dimensions(), index)) >= 0; ++index) {
        SkCodec* embedded = fEmbeddedCodecs->at(index).get();
        if (embedded->startIncrementalDecode(dstInfo, pixels, rowBytes, &options) == kSuccess) {
            fCurrCodec = embedded;
            return kSuccess;
        }
    }
    return kInvalidScale;
}

SkCodec::Result SkIcoCodec::onIncrementalDecode(int* rowsDecoded) {
    return fCurrCodec->incrementalDecode(rowsDecoded);
}

SkCodec::SkScanlineOrder SkIcoCodec::onGetScanlineOrder() const {
    return fCurrCodec ? fCurrCodec->getScanlineOrder() : INHERITED::onGetScanlineOrder();
}

SkSampler* SkIcoCodec::getSampler(bool createIfNecessary) {
    return fCurrCodec ? fCurrCodec->getSampler(createIfNecessary) : nullptr;
}

namespace SkIcoDecoder {
bool IsIco(const void* data, size_t len) { return SkIcoCodec::IsIco(data, len); }
std::unique_ptr<SkCodec> Decode(std::unique_ptr<SkStream> stream,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext) {
    SkCodec::Result resultStorage;
    return SkIcoCodec::MakeFromStream(std::move(stream), outResult ? outResult : &resultStorage);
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
}  // namespace SkIcoDecoder
