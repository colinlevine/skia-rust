/*
 * Safe Rust thin bridge for `src/ports/SkImageGeneratorCG.cpp`
 * (Phase 6B.9 `skia-rs-apple-ports`).
 */

#include "include/ports/SkImageGeneratorCG.h"

#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)

#include "include/codec/SkEncodedOrigin.h"
#include "include/private/SkTemplates.h"
#include "include/utils/mac/SkCGUtils.h"
#include "src/codec/SkPixmapUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_apple_ports.h"
#include "src/utils/mac/SkUniqueCFRef.h"

#ifdef SK_BUILD_FOR_MAC
#include <ApplicationServices/ApplicationServices.h>
#endif

#ifdef SK_BUILD_FOR_IOS
#include <CoreGraphics/CoreGraphics.h>
#include <ImageIO/ImageIO.h>
#include <MobileCoreServices/MobileCoreServices.h>
#endif

namespace {

class ImageGeneratorCG : public SkImageGenerator {
public:
    ImageGeneratorCG(const SkImageInfo&,
                     SkUniqueCFRef<CGImageSourceRef> imageSrc,
                     sk_sp<const SkData> data,
                     SkEncodedOrigin);

protected:
    sk_sp<const SkData> onRefEncodedData() override;
    bool onGetPixels(const SkImageInfo&, void* pixels, size_t rowBytes, const Options&) override;

private:
    const SkUniqueCFRef<CGImageSourceRef> fImageSrc;
    const sk_sp<const SkData> fData;
    const SkEncodedOrigin fOrigin;

    using INHERITED = SkImageGenerator;
};

SkUniqueCFRef<CGImageSourceRef> data_to_CGImageSrc(const SkData* data) {
    SkUniqueCFRef<CGDataProviderRef> cgData(
            CGDataProviderCreateWithData(nullptr, data->data(), data->size(), nullptr));
    if (!cgData) {
        return nullptr;
    }
    return SkUniqueCFRef<CGImageSourceRef>(
            CGImageSourceCreateWithDataProvider(cgData.get(), nullptr));
}

}  // namespace

std::unique_ptr<SkImageGenerator> SkImageGeneratorCG::MakeFromEncodedCG(sk_sp<const SkData> data) {
    SkUniqueCFRef<CGImageSourceRef> imageSrc = data_to_CGImageSrc(data.get());
    if (!imageSrc) {
        return nullptr;
    }

    SkUniqueCFRef<CFDictionaryRef> properties(
            CGImageSourceCopyPropertiesAtIndex(imageSrc.get(), 0, nullptr));
    if (!properties) {
        return nullptr;
    }

    CFNumberRef widthRef = static_cast<CFNumberRef>(
            CFDictionaryGetValue(properties.get(), kCGImagePropertyPixelWidth));
    CFNumberRef heightRef = static_cast<CFNumberRef>(
            CFDictionaryGetValue(properties.get(), kCGImagePropertyPixelHeight));
    if (nullptr == widthRef || nullptr == heightRef) {
        return nullptr;
    }

    int width, height;
    if (!CFNumberGetValue(widthRef, kCFNumberIntType, &width) ||
        !CFNumberGetValue(heightRef, kCFNumberIntType, &height)) {
        return nullptr;
    }

    bool hasAlpha = bool(CFDictionaryGetValue(properties.get(), kCGImagePropertyHasAlpha));
    CFNumberRef orientationRef = static_cast<CFNumberRef>(
            CFDictionaryGetValue(properties.get(), kCGImagePropertyOrientation));
    int originInt = 0;
    bool hasOrientation =
            orientationRef && CFNumberGetValue(orientationRef, kCFNumberIntType, &originInt);

    ApplePortsImageCgHeaderPlan plan = skia_rs_apple_ports_plan_image_cg_header(
            width, height, hasAlpha, hasOrientation, originInt);

    SkImageInfo info = SkImageInfo::MakeS32(
            plan.width, plan.height, static_cast<SkAlphaType>(plan.alpha_type));
    SkEncodedOrigin origin = static_cast<SkEncodedOrigin>(plan.origin);

    return std::unique_ptr<SkImageGenerator>(
            new ImageGeneratorCG(info, std::move(imageSrc), std::move(data), origin));
}

ImageGeneratorCG::ImageGeneratorCG(const SkImageInfo& info,
                                   SkUniqueCFRef<CGImageSourceRef> src,
                                   sk_sp<const SkData> data,
                                   SkEncodedOrigin origin)
        : INHERITED(info), fImageSrc(std::move(src)), fData(std::move(data)), fOrigin(origin) {}

sk_sp<const SkData> ImageGeneratorCG::onRefEncodedData() { return fData; }

bool ImageGeneratorCG::onGetPixels(const SkImageInfo& info,
                                   void* pixels,
                                   size_t rowBytes,
                                   const Options&) {
    if (!skia_rs_apple_ports_validate_image_cg_get_pixels(
                kN32_SkColorType == info.colorType(),
                static_cast<int32_t>(info.alphaType()),
                static_cast<int32_t>(this->getInfo().alphaType()))) {
        return false;
    }

    SkUniqueCFRef<CGImageRef> image(CGImageSourceCreateImageAtIndex(fImageSrc.get(), 0, nullptr));
    if (!image) {
        return false;
    }

    SkPixmap dst(info, pixels, rowBytes);
    auto decode = [&image](const SkPixmap& pm) {
        return SkCopyPixelsFromCGImage(pm, image.get());
    };
    return SkPixmapUtils::Orient(dst, fOrigin, decode);
}

#endif  // defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)
