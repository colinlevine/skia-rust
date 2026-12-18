/*
 * Safe Rust thin bridge for Phase 6B.3 (`skia-rs-win-ports`):
 *   - src/ports/SkImageGeneratorWIC.cpp
 */

#include "include/core/SkTypes.h"
#if defined(SK_BUILD_FOR_WIN)

#include "include/codec/SkEncodedOrigin.h"
#include "include/core/SkStream.h"
#include "include/ports/SkImageGeneratorWIC.h"
#include "include/private/SkTemplates.h"
#include "src/codec/SkPixmapUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_win_ports.h"
#include "src/utils/win/SkIStream.h"
#include "src/utils/win/SkTScopedComPtr.h"

#include <cstring>
#include <wincodec.h>

#if defined(CLSID_WICImagingFactory)
    #undef CLSID_WICImagingFactory
#endif

namespace {

class ImageGeneratorWIC : public SkImageGenerator {
public:
    ImageGeneratorWIC(const SkImageInfo& info,
                      IWICImagingFactory* imagingFactory,
                      IWICBitmapSource* imageSource,
                      sk_sp<const SkData> data,
                      SkEncodedOrigin origin)
        : INHERITED(info)
        , fImagingFactory(imagingFactory)
        , fImageSource(imageSource)
        , fData(std::move(data))
        , fOrigin(origin) {}

protected:
    sk_sp<const SkData> onRefEncodedData() override { return fData; }

    bool onGetPixels(const SkImageInfo& info,
                     void* pixels,
                     size_t rowBytes,
                     const Options&) override {
        if (kN32_SkColorType != info.colorType()) {
            return false;
        }

        SkTScopedComPtr<IWICFormatConverter> formatConverter;
        HRESULT hr = fImagingFactory->CreateFormatConverter(&formatConverter);
        if (FAILED(hr)) {
            return false;
        }

        uint32_t outFmt = skia_rs_win_ports_wic_select_output_format(
                static_cast<uint32_t>(info.alphaType()));
        GUID format = (outFmt == 1) ? GUID_WICPixelFormat32bppBGRA
                                    : GUID_WICPixelFormat32bppPBGRA;

        hr = formatConverter->Initialize(fImageSource.get(),
                                         format,
                                         WICBitmapDitherTypeNone,
                                         nullptr,
                                         0.0,
                                         WICBitmapPaletteTypeCustom);
        if (FAILED(hr)) {
            return false;
        }

        SkTScopedComPtr<IWICBitmapSource> formatConverterSrc;
        hr = formatConverter->QueryInterface(IID_PPV_ARGS(&formatConverterSrc));
        if (FAILED(hr)) {
            return false;
        }

        SkPixmap dst(info, pixels, rowBytes);
        auto decode = [&formatConverterSrc](const SkPixmap& pm) {
            void* pixelsAddr = pm.writable_addr();
            size_t rb = pm.rowBytes();
            const SkImageInfo& pmInfo = pm.info();
            HRESULT copyHr = formatConverterSrc->CopyPixels(
                    nullptr,
                    static_cast<UINT>(rb),
                    static_cast<UINT>(rb * pmInfo.height()),
                    static_cast<BYTE*>(pixelsAddr));
            return SUCCEEDED(copyHr);
        };
        return SkPixmapUtils::Orient(dst, fOrigin, decode);
    }

private:
    SkTScopedComPtr<IWICImagingFactory> fImagingFactory;
    SkTScopedComPtr<IWICBitmapSource> fImageSource;
    sk_sp<const SkData> fData;
    SkEncodedOrigin fOrigin;

    using INHERITED = SkImageGenerator;
};

}  // namespace

std::unique_ptr<SkImageGenerator> SkImageGeneratorWIC::MakeFromEncodedWIC(
        sk_sp<const SkData> data) {
    SkTScopedComPtr<IWICImagingFactory> imagingFactory;
    HRESULT hr = CoCreateInstance(CLSID_WICImagingFactory,
                                  nullptr,
                                  CLSCTX_INPROC_SERVER,
                                  IID_PPV_ARGS(&imagingFactory));
    if (FAILED(hr)) {
        return nullptr;
    }

    SkTScopedComPtr<IStream> iStream;
    hr = SkIStream::CreateFromSkStream(std::make_unique<SkMemoryStream>(data), &iStream);
    if (FAILED(hr)) {
        return nullptr;
    }

    SkTScopedComPtr<IWICBitmapDecoder> decoder;
    hr = imagingFactory->CreateDecoderFromStream(
            iStream.get(), nullptr, WICDecodeMetadataCacheOnDemand, &decoder);
    if (FAILED(hr)) {
        return nullptr;
    }

    SkTScopedComPtr<IWICBitmapFrameDecode> imageFrame;
    hr = decoder->GetFrame(0, &imageFrame);
    if (FAILED(hr)) {
        return nullptr;
    }

    SkEncodedOrigin origin = kDefault_SkEncodedOrigin;
    SkTScopedComPtr<IWICMetadataQueryReader> queryReader;
    hr = imageFrame->GetMetadataQueryReader(&queryReader);
    if (SUCCEEDED(hr)) {
        PROPVARIANT propValue;
        PropVariantInit(&propValue);
        hr = queryReader->GetMetadataByName(L"/app1/ifd/{ushort=274}", &propValue);
        origin = static_cast<SkEncodedOrigin>(skia_rs_win_ports_wic_validate_origin(
                SUCCEEDED(hr), propValue.vt, propValue.uiVal));
    }

    SkTScopedComPtr<IWICBitmapSource> imageSource;
    hr = imageFrame->QueryInterface(IID_PPV_ARGS(&imageSource));
    if (FAILED(hr)) {
        return nullptr;
    }

    UINT width = 0;
    UINT height = 0;
    hr = imageSource->GetSize(&width, &height);
    if (FAILED(hr)) {
        return nullptr;
    }

    WICPixelFormatGUID format;
    hr = imageSource->GetPixelFormat(&format);
    if (FAILED(hr)) {
        return nullptr;
    }

    WinPortsWicGuid rustGuid;
    rustGuid.data1 = format.Data1;
    rustGuid.data2 = format.Data2;
    rustGuid.data3 = format.Data3;
    std::memcpy(rustGuid.data4, format.Data4, 8);
    SkAlphaType alphaType = static_cast<SkAlphaType>(
            skia_rs_win_ports_wic_recommended_alpha_type(&rustGuid));

    SkImageInfo info = SkImageInfo::MakeS32(width, height, alphaType);
    if (SkEncodedOriginSwapsWidthHeight(origin)) {
        info = SkPixmapUtils::SwapWidthHeight(info);
    }
    return std::unique_ptr<SkImageGenerator>(
            new ImageGeneratorWIC(info,
                                  imagingFactory.release(),
                                  imageSource.release(),
                                  std::move(data),
                                  origin));
}

#endif  // defined(SK_BUILD_FOR_WIN)
