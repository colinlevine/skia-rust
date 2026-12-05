/*
 * Safe Rust bridge for src/codec/SkRawCodec.cpp (`skia-rs-codec-raw`).
 *
 * Keeps C++ `third_party/dng_sdk` (`try/catch (dng_exception)`) and `third_party/piex`
 * boundaries while delegating TIFF validation, EXIF orientation, PIEX preview selection,
 * RAW metadata/scaling/dimension validation, `dng_pixel_buffer` layout, buffered/asset
 * stream state machines, and `SkDngHost` tile/area partitioning to safe Rust.
 */

#include "src/codec/SkRawCodec.h"

#include "include/codec/SkCodec.h"
#include "include/codec/SkEncodedImageFormat.h"
#include "include/codec/SkEncodedOrigin.h"
#include "include/codec/SkRawDecoder.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSize.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecPriv.h"
#include "src/codec/SkJpegCodec.h"
#include "src/core/SkTaskGroup.h"
#include "src/rust_bridge/gen/skia_rs_codec_raw.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <mutex>
#include <type_traits>
#include <utility>
#include <vector>

#include "dng_area_task.h"     // NO_G3_REWRITE
#include "dng_color_space.h"   // NO_G3_REWRITE
#include "dng_errors.h"        // NO_G3_REWRITE
#include "dng_exceptions.h"    // NO_G3_REWRITE
#include "dng_host.h"          // NO_G3_REWRITE
#include "dng_image.h"         // NO_G3_REWRITE
#include "dng_info.h"          // NO_G3_REWRITE
#include "dng_memory.h"        // NO_G3_REWRITE
#include "dng_mosaic_info.h"   // NO_G3_REWRITE
#include "dng_negative.h"      // NO_G3_REWRITE
#include "dng_pixel_buffer.h"  // NO_G3_REWRITE
#include "dng_point.h"         // NO_G3_REWRITE
#include "dng_rational.h"      // NO_G3_REWRITE
#include "dng_rect.h"          // NO_G3_REWRITE
#include "dng_render.h"        // NO_G3_REWRITE
#include "dng_sdk_limits.h"    // NO_G3_REWRITE
#include "dng_stream.h"        // NO_G3_REWRITE
#include "dng_tag_types.h"     // NO_G3_REWRITE
#include "dng_types.h"         // NO_G3_REWRITE
#include "dng_utils.h"         // NO_G3_REWRITE
#if qDNGUseXMP
#include "dng_xmp_sdk.h"       // NO_G3_REWRITE
#endif

#include "src/piex.h"          // NO_G3_REWRITE
#include "src/piex_types.h"    // NO_G3_REWRITE

#ifndef SK_DNG_VERSION
#define SK_DNG_VERSION 0x01040000
#endif

#if SK_DNG_VERSION <= 0x01040000
#define OPT_PROGRESS_ARG
#else
#define OPT_PROGRESS_ARG , dng_area_task_progress*
#endif

using namespace skia_private;

template <typename T> struct sk_is_trivially_relocatable;
template <> struct sk_is_trivially_relocatable<dng_exception> : std::true_type {};

namespace {

enum : int32_t {
    kPiexDecisionFail = 0,
    kPiexDecisionUseJpegPreview = 1,
    kPiexDecisionFallbackToDng = 2,
};

enum : int32_t {
    kBufferMoreAlreadySatisfied = 0,
    kBufferMoreFailed = 1,
    kBufferMoreReadToEnd = 2,
    kBufferMoreReadChunk = 3,
};

enum : int32_t {
    kBufferedTransferSkipAndRead = 0,
    kBufferedTransferCopyAndRead = 1,
};

struct BufferedStreamDeleter {
    void operator()(RawBufferedStream* p) const { skia_rs_raw_buffered_stream_free(p); }
};
struct TaskAreasDeleter {
    void operator()(RawTaskAreas* p) const { skia_rs_raw_task_areas_free(p); }
};

constexpr bool kPmColorIsRgba =
#ifdef SK_PMCOLOR_IS_RGBA
        true;
#else
        false;
#endif

constexpr bool kIsAndroidBuild =
#ifdef SK_BUILD_FOR_ANDROID
        true;
#else
        false;
#endif

bool is_asset_stream(const SkStream& stream) {
    return skia_rs_raw_is_asset_stream(stream.hasLength(), stream.hasPosition());
}

class SkDngHost : public dng_host {
public:
    explicit SkDngHost(dng_memory_allocator* allocator) : dng_host(allocator) {}

    void PerformAreaTask(dng_area_task& task, const dng_rect& area OPT_PROGRESS_ARG) override {
        SkTaskGroup taskGroup;
        const dng_point tileSize(task.FindTileSize(area));
        std::unique_ptr<RawTaskAreas, TaskAreasDeleter> rawAreas(
                skia_rs_raw_task_areas_compute(static_cast<int32_t>(this->PerformAreaTaskThreads()),
                                               DngRect{area.t, area.l, area.b, area.r},
                                               DngPoint{tileSize.v, tileSize.h}));
        if (!rawAreas) {
            ThrowProgramError("num_tiles_per_task calculation is wrong.");
        }
        const size_t areaCount = skia_rs_raw_task_areas_len(rawAreas.get());
        const DngRect* areaData = skia_rs_raw_task_areas_data(rawAreas.get());
        std::vector<dng_rect> taskAreas;
        taskAreas.reserve(areaCount);
        for (size_t i = 0; i < areaCount; ++i) {
            taskAreas.emplace_back(areaData[i].t, areaData[i].l, areaData[i].b, areaData[i].r);
        }
        const int numTasks = static_cast<int>(taskAreas.size());

        SkMutex mutex;
        TArray<dng_exception> exceptions;
#if SK_DNG_VERSION <= 0x01040000
        task.Start(numTasks, tileSize, &Allocator(), Sniffer());
#else
        task.Start(numTasks, area, tileSize, &Allocator(), Sniffer());
#endif
        for (int taskIndex = 0; taskIndex < numTasks; ++taskIndex) {
            taskGroup.add([&mutex, &exceptions, &task, this, taskIndex, taskAreas, tileSize] {
                try {
#if SK_DNG_VERSION <= 0x01040000
                    task.ProcessOnThread(taskIndex, taskAreas[taskIndex], tileSize,
                                         this->Sniffer());
#else
                    task.ProcessOnThread(taskIndex, taskAreas[taskIndex], tileSize,
                                         this->Sniffer(), nullptr);
#endif
                } catch (dng_exception& exception) {
                    SkAutoMutexExclusive lock(mutex);
                    exceptions.push_back(exception);
                } catch (...) {
                    SkAutoMutexExclusive lock(mutex);
                    exceptions.push_back(dng_exception(dng_error_unknown));
                }
            });
        }
        taskGroup.wait();
        task.Finish(numTasks);
        if (!exceptions.empty()) {
            Throw_dng_error(exceptions.front().ErrorCode(), nullptr, nullptr);
        }
    }

    uint32 PerformAreaTaskThreads() override {
        return skia_rs_raw_perform_area_task_threads(kIsAndroidBuild, kMaxMPThreads);
    }

private:
    using INHERITED = dng_host;
};

}  // namespace

class SkRawStream {
public:
    virtual ~SkRawStream() = default;
    virtual uint64 getLength() = 0;
    virtual bool read(void* data, size_t offset, size_t length) = 0;
    virtual std::unique_ptr<SkMemoryStream> transferBuffer(size_t offset, size_t size) = 0;
};

class SkRawBufferedStream : public SkRawStream {
public:
    explicit SkRawBufferedStream(std::unique_ptr<SkStream> stream)
            : fStream(std::move(stream)), fState(skia_rs_raw_buffered_stream_new()) {
        SkASSERT(!is_asset_stream(*fStream));
    }
    ~SkRawBufferedStream() override = default;

    uint64 getLength() override {
        if (!this->bufferMoreData(kReadToEnd)) {
            ThrowReadFile();
        }
        return skia_rs_raw_buffered_stream_bytes_written(fState.get());
    }

    bool read(void* data, size_t offset, size_t length) override {
        if (length == 0) {
            return true;
        }
        size_t sum = 0;
        return skia_rs_raw_safe_add_usize(offset, length, &sum) &&
               this->bufferMoreData(sum) &&
               skia_rs_raw_buffered_stream_read_buffered(
                       fState.get(), offset, static_cast<uint8_t*>(data), length);
    }

    std::unique_ptr<SkMemoryStream> transferBuffer(size_t offset, size_t size) override {
        sk_sp<SkData> data(SkData::MakeUninitialized(size));
        BufferedTransferPlan plan =
                skia_rs_raw_buffered_stream_plan_transfer(fState.get(), offset, size);
        if (plan.kind == kBufferedTransferSkipAndRead) {
            if (fStream->skip(plan.skip_length) != plan.skip_length) {
                return nullptr;
            }
            const size_t bytesRead = fStream->read(data->writable_data(), plan.remaining);
            if (bytesRead < plan.remaining) {
                data = SkData::MakeSubset(data.get(), 0, bytesRead);
            }
        } else {
            if (plan.already_buffered > 0 &&
                !skia_rs_raw_buffered_stream_read_buffered(
                        fState.get(), plan.copy_offset,
                        static_cast<uint8_t*>(data->writable_data()), plan.already_buffered)) {
                return nullptr;
            }
            if (plan.remaining > 0) {
                auto* dst = static_cast<uint8_t*>(data->writable_data()) + plan.already_buffered;
                const size_t bytesRead = fStream->read(dst, plan.remaining);
                if (bytesRead < plan.remaining) {
                    size_t newSize = 0;
                    if (!skia_rs_raw_buffered_stream_finalize_transfer_size(
                                plan.already_buffered, plan.remaining, bytesRead, &newSize)) {
                        return nullptr;
                    }
                    data = SkData::MakeSubset(data.get(), 0, newSize);
                }
            }
        }
        return SkMemoryStream::Make(data);
    }

private:
    bool bufferMoreData(size_t newSize) {
        BufferMorePlan plan = skia_rs_raw_buffered_stream_plan_buffer_more(fState.get(), newSize);
        switch (plan.kind) {
            case kBufferMoreAlreadySatisfied:
                return true;
            case kBufferMoreFailed:
                return false;
            case kBufferMoreReadToEnd: {
                AutoSTMalloc<8192, uint8_t> scratch(plan.size_to_read);
                while (true) {
                    const size_t bytesRead = fStream->read(scratch.get(), plan.size_to_read);
                    if (bytesRead == 0) {
                        skia_rs_raw_buffered_stream_mark_eof(fState.get());
                        return true;
                    }
                    if (!skia_rs_raw_buffered_stream_write(fState.get(), scratch.get(),
                                                           bytesRead)) {
                        SkCodecPrintf("Error: Stream size exceeds the limit.\n");
                        return false;
                    }
                }
            }
            case kBufferMoreReadChunk: {
                AutoSTMalloc<8192, uint8_t> tempBuffer(plan.size_to_read);
                const size_t bytesRead = fStream->read(tempBuffer.get(), plan.size_to_read);
                if (!skia_rs_raw_buffered_stream_commit_chunk(
                            fState.get(), tempBuffer.get(), bytesRead, plan.size_requested)) {
                    if (bytesRead >= plan.size_requested) {
                        SkCodecPrintf("Error: Stream size exceeds the limit.\n");
                    }
                    return false;
                }
                return true;
            }
            default:
                return false;
        }
    }

    std::unique_ptr<SkStream> fStream;
    std::unique_ptr<RawBufferedStream, BufferedStreamDeleter> fState;
    static constexpr size_t kReadToEnd = 0;
};

class SkRawAssetStream : public SkRawStream {
public:
    explicit SkRawAssetStream(std::unique_ptr<SkStream> stream) : fStream(std::move(stream)) {
        SkASSERT(is_asset_stream(*fStream));
    }
    ~SkRawAssetStream() override = default;

    uint64 getLength() override { return fStream->getLength(); }

    bool read(void* data, size_t offset, size_t length) override {
        if (length == 0) {
            return true;
        }
        return skia_rs_raw_validate_asset_read(offset, length) && fStream->seek(offset) &&
               (fStream->read(data, length) == length);
    }

    std::unique_ptr<SkMemoryStream> transferBuffer(size_t offset, size_t size) override {
        size_t bytesToRead = 0;
        if (!skia_rs_raw_plan_asset_transfer(fStream->getLength(), offset, size, &bytesToRead)) {
            return nullptr;
        }
        if (fStream->getMemoryBase()) {
            sk_sp<SkData> data(SkData::MakeWithCopy(
                    static_cast<const uint8_t*>(fStream->getMemoryBase()) + offset, bytesToRead));
            fStream.reset();
            return SkMemoryStream::Make(data);
        }
        sk_sp<SkData> data(SkData::MakeUninitialized(bytesToRead));
        if (!fStream->seek(offset)) {
            return nullptr;
        }
        const size_t bytesRead = fStream->read(data->writable_data(), bytesToRead);
        if (bytesRead < bytesToRead) {
            data = SkData::MakeSubset(data.get(), 0, bytesRead);
        }
        return SkMemoryStream::Make(data);
    }

private:
    std::unique_ptr<SkStream> fStream;
};

class SkPiexStream : public ::piex::StreamInterface {
public:
    explicit SkPiexStream(SkRawStream* stream) : fStream(stream) {}
    ~SkPiexStream() override = default;

    ::piex::Error GetData(const size_t offset, const size_t length, uint8* data) override {
        return fStream->read(static_cast<void*>(data), offset, length) ? ::piex::Error::kOk
                                                                       : ::piex::Error::kFail;
    }

private:
    SkRawStream* fStream;
};

class SkDngStream : public dng_stream {
public:
    SkDngStream(SkRawStream* stream)
            : dng_stream((dng_abort_sniffer*)nullptr, dng_stream::kDefaultBufferSize, 0)
            , fStream(stream) {}
    ~SkDngStream() override = default;

    uint64 DoGetLength() override { return fStream->getLength(); }

    void DoRead(void* data, uint32 count, uint64 offset) override {
        size_t safeOffset = 0, safeCount = 0;
        if (!skia_rs_raw_validate_dng_read(count, offset, &safeOffset, &safeCount) ||
            !fStream->read(data, safeOffset, safeCount)) {
            ThrowReadFile();
        }
    }

private:
    SkRawStream* fStream;
};

class SkDngImage {
public:
    static SkDngImage* NewFromStream(SkRawStream* stream) {
        std::unique_ptr<SkDngImage> dngImage(new SkDngImage(stream));
#if defined(SK_BUILD_FOR_LIBFUZZER)
        return nullptr;
#else
        return (dngImage->initFromPiex() || dngImage->readDng()) ? dngImage.release() : nullptr;
#endif
    }

    dng_image* render(int width, int height) {
        if ((!fHost || !fInfo || !fNegative || !fDngStream) && !this->readDng()) {
            return nullptr;
        }
        const int preferredSize = skia_rs_raw_preferred_render_size(width, height);
        try {
            std::unique_ptr<dng_host> host(fHost.release());
            std::unique_ptr<dng_info> info(fInfo.release());
            std::unique_ptr<dng_negative> negative(fNegative.release());
            std::unique_ptr<dng_stream> dngStream(fDngStream.release());

            host->SetPreferredSize(preferredSize);
            host->ValidateSizes();
            negative->ReadStage1Image(*host, *dngStream, *info);
            if (info->fMaskIndex != -1) {
                negative->ReadTransparencyMask(*host, *dngStream, *info);
            }
            negative->ValidateRawImageDigest(*host);
            if (negative->IsDamaged()) {
                return nullptr;
            }
            negative->BuildStage2Image(*host);
            negative->BuildStage3Image(*host, /*kMosaicPlane=*/-1);

            dng_render render(*host, *negative);
            render.SetFinalSpace(dng_space_sRGB::Get());
            render.SetFinalPixelType(ttByte);
            dng_point stage3Size = negative->Stage3Image()->Size();
            render.SetMaximumSize(skia_rs_raw_max_render_size(stage3Size.h, stage3Size.v));
            return render.Render();
        } catch (...) {
            return nullptr;
        }
    }

    int width() const { return fMeta.width; }
    int height() const { return fMeta.height; }
    bool isScalable() const { return fMeta.is_scalable; }
    bool isXtransImage() const { return fMeta.is_xtrans_image; }

    static bool IsTiffHeaderValid(SkRawStream* stream) {
        uint8_t header[4];
        return stream->read(header, 0, sizeof(header)) &&
               skia_rs_raw_is_tiff_header_valid(header, sizeof(header));
    }

private:
    bool init(int width, int height, const dng_point& cfaPatternSize) {
        fMeta = skia_rs_raw_init_image_meta(width, height, cfaPatternSize.v, cfaPatternSize.h);
        return fMeta.valid;
    }

    bool initFromPiex() {
        SkPiexStream piexStream(fStream.get());
        ::piex::PreviewImageData imageData;
        if (::piex::IsRaw(&piexStream) &&
            ::piex::GetPreviewImageData(&piexStream, &imageData) == ::piex::Error::kOk) {
            dng_point cfaPatternSize(imageData.cfa_pattern_dim[1], imageData.cfa_pattern_dim[0]);
            return this->init(static_cast<int>(imageData.full_width),
                              static_cast<int>(imageData.full_height), cfaPatternSize);
        }
        return false;
    }

    bool readDng() {
        try {
#if qDNGUseXMP
            static std::once_flag fInitializeDngSDK;
            std::call_once(fInitializeDngSDK, []() { dng_xmp_sdk::InitializeSDK(); });
#endif
            fHost = std::make_unique<SkDngHost>(&fAllocator);
            fInfo = std::make_unique<dng_info>();
            fDngStream = std::make_unique<SkDngStream>(fStream.get());

            fHost->ValidateSizes();
            fInfo->Parse(*fHost, *fDngStream);
            fInfo->PostParse(*fHost);
            if (!fInfo->IsValidDNG()) {
                return false;
            }
            fNegative.reset(fHost->Make_dng_negative());
            fNegative->Parse(*fHost, *fDngStream, *fInfo);
            fNegative->PostParse(*fHost, *fDngStream, *fInfo);
            fNegative->SynchronizeMetadata();

            dng_point cfaPatternSize(0, 0);
            if (fNegative->GetMosaicInfo() != nullptr) {
                cfaPatternSize = fNegative->GetMosaicInfo()->fCFAPatternSize;
            }
            return this->init(static_cast<int>(fNegative->DefaultCropSizeH().As_real64()),
                              static_cast<int>(fNegative->DefaultCropSizeV().As_real64()),
                              cfaPatternSize);
        } catch (...) {
            return false;
        }
    }

    explicit SkDngImage(SkRawStream* stream) : fStream(stream) {}

    dng_memory_allocator fAllocator;
    std::unique_ptr<SkRawStream> fStream;
    std::unique_ptr<dng_host> fHost;
    std::unique_ptr<dng_info> fInfo;
    std::unique_ptr<dng_negative> fNegative;
    std::unique_ptr<dng_stream> fDngStream;
    RawImageMeta fMeta{};
};

std::unique_ptr<SkCodec> SkRawCodec::MakeFromStream(std::unique_ptr<SkStream> stream,
                                                    Result* result) {
    SkASSERT(result);
    if (!stream) {
        *result = SkCodec::kInvalidInput;
        return nullptr;
    }
    std::unique_ptr<SkRawStream> rawStream =
            is_asset_stream(*stream)
                    ? std::unique_ptr<SkRawStream>(new SkRawAssetStream(std::move(stream)))
                    : std::unique_ptr<SkRawStream>(new SkRawBufferedStream(std::move(stream)));

    SkPiexStream piexStream(rawStream.get());
    ::piex::PreviewImageData imageData;
    if (::piex::IsRaw(&piexStream)) {
        ::piex::Error error = ::piex::GetPreviewImageData(&piexStream, &imageData);
        PiexPreviewPlan plan = skia_rs_raw_evaluate_piex_preview(
                static_cast<int32_t>(error), static_cast<int32_t>(imageData.color_space),
                imageData.preview.offset, imageData.preview.length,
                static_cast<int32_t>(imageData.preview.format), imageData.exif_orientation);
        if (plan.decision == kPiexDecisionFail) {
            *result = static_cast<Result>(plan.result);
            return nullptr;
        }
        if (plan.decision == kPiexDecisionUseJpegPreview) {
            std::unique_ptr<SkCodecs::ColorProfile> profile;
            if (plan.use_adobe_rgb) {
                profile = SkCodecs::ColorProfile::Make(SkNamedTransferFn::k2Dot2,
                                                       SkNamedGamut::kAdobeRGB);
            }
            auto memoryStream = rawStream->transferBuffer(plan.preview_offset, plan.preview_length);
            if (!memoryStream) {
                *result = kInvalidInput;
                return nullptr;
            }
            return SkJpegCodec::MakeFromStream(std::move(memoryStream), result, std::move(profile),
                                               static_cast<SkEncodedOrigin>(plan.origin));
        }
    }

    if (!SkDngImage::IsTiffHeaderValid(rawStream.get())) {
        *result = kUnimplemented;
        return nullptr;
    }
    std::unique_ptr<SkDngImage> dngImage(SkDngImage::NewFromStream(rawStream.release()));
    if (!dngImage) {
        *result = kInvalidInput;
        return nullptr;
    }
    *result = kSuccess;
    return std::unique_ptr<SkCodec>(new SkRawCodec(dngImage.release()));
}

SkCodec::Result SkRawCodec::onGetPixels(const SkImageInfo& dstInfo,
                                        void* dst,
                                        size_t dstRowBytes,
                                        const Options&,
                                        int* rowsDecoded) {
    const int width = dstInfo.width(), height = dstInfo.height();
    std::unique_ptr<dng_image> image(fDngImage->render(width, height));
    if (!image) {
        return kInvalidInput;
    }
    const dng_point& imageSize = image->Size();
    RawGetPixelsPlan plan = skia_rs_raw_plan_get_pixels(
            imageSize.h, imageSize.v, width, height,
            static_cast<int32_t>(dstInfo.colorType()), kPmColorIsRgba);
    if (plan.result != static_cast<int32_t>(kSuccess)) {
        return static_cast<Result>(plan.result);
    }

    void* dstRow = dst;
    AutoTMalloc<uint8_t> srcRow(plan.buffer_layout.src_row_bytes);

    dng_pixel_buffer buffer;
    buffer.fData = &srcRow[0];
    buffer.fPlane = plan.buffer_layout.plane;
    buffer.fPlanes = plan.buffer_layout.planes;
    buffer.fColStep = plan.buffer_layout.col_step;
    buffer.fPlaneStep = plan.buffer_layout.plane_step;
    buffer.fPixelType = plan.buffer_layout.pixel_type;
    buffer.fPixelSize = plan.buffer_layout.pixel_size;
    buffer.fRowStep = plan.buffer_layout.row_step;

    const auto srcFormat = static_cast<skcms_PixelFormat>(plan.src_format);
    const auto dstFormat = static_cast<skcms_PixelFormat>(plan.dst_format);
    const auto srcAlpha = static_cast<skcms_AlphaFormat>(plan.src_alpha_format);
    const auto dstAlpha = static_cast<skcms_AlphaFormat>(plan.dst_alpha_format);

    const skcms_ICCProfile* const srcProfile = this->getEncodedInfo().profile();
    skcms_ICCProfile dstProfileStorage;
    const skcms_ICCProfile* dstProfile = nullptr;
    if (auto cs = dstInfo.colorSpace()) {
        cs->toProfile(&dstProfileStorage);
        dstProfile = &dstProfileStorage;
    }

    for (int i = 0; i < plan.row_count; ++i) {
        DngRect area = skia_rs_raw_row_area(i, plan.pixel_count);
        buffer.fArea = dng_rect(area.t, area.l, area.b, area.r);
        try {
            image->Get(buffer, dng_image::edge_zero);
        } catch (...) {
            *rowsDecoded = i;
            return kIncompleteInput;
        }
        if (!skcms_Transform(&srcRow[0], srcFormat, srcAlpha, srcProfile,
                             dstRow,     dstFormat, dstAlpha, dstProfile,
                             static_cast<size_t>(plan.pixel_count))) {
            SkDebugf("failed to transform\n");
            *rowsDecoded = i;
            return kInternalError;
        }
        dstRow = SkTAddOffset<void>(dstRow, dstRowBytes);
    }
    return kSuccess;
}

SkISize SkRawCodec::onGetScaledDimensions(float desiredScale) const {
    SkASSERT(desiredScale <= 1.f);
    const SkISize dim = this->dimensions();
    SkASSERT(dim.fWidth != 0 && dim.fHeight != 0);
    int32_t outWidth = dim.fWidth, outHeight = dim.fHeight;
    skia_rs_raw_get_scaled_dimensions(dim.fWidth, dim.fHeight, desiredScale,
                                      fDngImage->isScalable(), fDngImage->isXtransImage(),
                                      &outWidth, &outHeight);
    return SkISize::Make(outWidth, outHeight);
}

bool SkRawCodec::onDimensionsSupported(const SkISize& dim) {
    const SkISize fullDim = this->dimensions();
    return skia_rs_raw_dimensions_supported(fullDim.fWidth, fullDim.fHeight,
                                            dim.fWidth, dim.fHeight,
                                            fDngImage->isScalable(), fDngImage->isXtransImage());
}

SkRawCodec::~SkRawCodec() = default;

SkRawCodec::SkRawCodec(SkDngImage* dngImage)
        : INHERITED(
                  [dngImage]() {
                      const RawEncodedInfoSpec spec =
                              skia_rs_raw_encoded_info_spec(dngImage->width(), dngImage->height());
                      return SkEncodedInfo::Make(
                              spec.width, spec.height,
                              static_cast<SkEncodedInfo::Color>(spec.encoded_color),
                              static_cast<SkEncodedInfo::Alpha>(spec.encoded_alpha),
                              spec.bits_per_component);
                  }(),
                  static_cast<skcms_PixelFormat>(
                          skia_rs_raw_encoded_info_spec(dngImage->width(), dngImage->height())
                                  .codec_xform_format),
                  nullptr)
        , fDngImage(dngImage) {}

namespace SkRawDecoder {

std::unique_ptr<SkCodec> Decode(std::unique_ptr<SkStream> stream,
                                SkCodec::Result* outResult,
                                SkCodecs::DecodeContext) {
    SkCodec::Result resultStorage;
    return SkRawCodec::MakeFromStream(std::move(stream), outResult ? outResult : &resultStorage);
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

}  // namespace SkRawDecoder
