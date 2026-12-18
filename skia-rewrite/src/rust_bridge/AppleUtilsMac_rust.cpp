/*
 * Safe Rust thin bridge for Apple macOS/iOS CoreText & CoreGraphics utilities:
 *   - src/utils/mac/SkCTFont.cpp
 *   - src/utils/mac/SkCTFontCreateExactCopy.cpp
 *   - src/utils/mac/SkCreateCGImageRef.cpp
 * (Phase 6B.9 `skia-rs-apple-ports`).
 *
 * NOTE: Keeps `#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)` guards
 * matching upstream because `gn/utils.gni` compiles this file on non-Apple hosts too.
 */

#include "include/core/SkTypes.h"

#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)

#include "include/core/SkBitmap.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/encode/SkICC.h"
#include "include/private/SkMacros.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTo.h"
#include "include/utils/mac/SkCGUtils.h"
#include "src/core/SkColorData.h"
#include "src/ports/SkTypeface_mac_ct.h"
#include "src/rust_bridge/gen/skia_rs_apple_ports.h"
#include "src/utils/mac/SkCTFont.h"
#include "src/utils/mac/SkCTFontCreateExactCopy.h"
#include "src/utils/mac/SkUniqueCFRef.h"

#ifdef SK_BUILD_FOR_MAC
#import <ApplicationServices/ApplicationServices.h>
#endif

#ifdef SK_BUILD_FOR_IOS
#include <CoreFoundation/CoreFoundation.h>
#include <CoreGraphics/CoreGraphics.h>
#include <CoreText/CTFontManager.h>
#include <CoreText/CoreText.h>
#endif

#include <climits>
#include <cstdint>
#include <dlfcn.h>
#include <iterator>
#include <memory>

namespace {

constexpr CGBitmapInfo kBitmapInfoRGB =
        ((CGBitmapInfo)kCGImageAlphaNoneSkipFirst | kCGBitmapByteOrder32Host);

CGBitmapInfo cg_bitmap_info_from_plan(const ApplePortsCgFormatPlan& plan) {
    CGBitmapInfo info = 0;
    switch (plan.byte_order) {
        case 1: info |= kCGBitmapByteOrder32Big;    break;
        case 2: info |= kCGBitmapByteOrder32Little; break;
        case 3: info |= kCGBitmapByteOrder16Little; break;
        default: break;
    }
    switch (plan.alpha_info) {
        case 1: info |= kCGImageAlphaNoneSkipLast;       break;
        case 2: info |= kCGImageAlphaPremultipliedLast;  break;
        case 3: info |= kCGImageAlphaLast;               break;
        case 4: info |= kCGImageAlphaNoneSkipFirst;      break;
        case 5: info |= kCGImageAlphaPremultipliedFirst; break;
        case 6: info |= kCGImageAlphaFirst;              break;
        default: break;
    }
    return info;
}

std::unique_ptr<SkBitmap> prepare_for_image_ref(const SkBitmap& bm,
                                                size_t* bitsPerComponent,
                                                CGBitmapInfo* info) {
    ApplePortsCgFormatPlan plan = skia_rs_apple_ports_plan_cg_image_format(
            static_cast<int32_t>(bm.colorType()),
            static_cast<int32_t>(bm.alphaType()));
    if (!plan.valid) {
        return nullptr;
    }
    *bitsPerComponent = static_cast<size_t>(plan.bits_per_component);
    *info = cg_bitmap_info_from_plan(plan);
    if (plan.upscale_to_32) {
        std::unique_ptr<SkBitmap> copy(new SkBitmap);
        copy->allocPixels(bm.info().makeColorType(kRGBA_8888_SkColorType));
        bm.readPixels(copy->info(), copy->getPixels(), copy->rowBytes(), 0, 0);
        return copy;
    }
    return std::make_unique<SkBitmap>(bm);
}

void add_opsz_attr(CFMutableDictionaryRef attr, double opsz) {
    SkUniqueCFRef<CFNumberRef> opszValueNumber(
            CFNumberCreate(kCFAllocatorDefault, kCFNumberDoubleType, &opsz));
    CFStringRef SkCTFontOpticalSizeAttribute = CFSTR("NSCTFontOpticalSizeAttribute");
    CFDictionarySetValue(attr, SkCTFontOpticalSizeAttribute, opszValueNumber.get());
}

void add_notrak_attr(CFMutableDictionaryRef attr) {
    int zero = 0;
    SkUniqueCFRef<CFNumberRef> unscaledTrackingNumber(
            CFNumberCreate(kCFAllocatorDefault, kCFNumberIntType, &zero));
    CFStringRef SkCTFontUnscaledTrackingAttribute = CFSTR("NSCTFontUnscaledTrackingAttribute");
    CFDictionarySetValue(attr, SkCTFontUnscaledTrackingAttribute, unscaledTrackingNumber.get());
}

}  // namespace

// ============================================================================
// 1. SkCTFont.cpp
// ============================================================================

SkCTFontSmoothBehavior SkCTFontGetSmoothBehavior() {
    static SkCTFontSmoothBehavior gSmoothBehavior = [] {
        uint32_t noSmoothBitmap[16 * 16] = {};
        uint32_t smoothBitmap[16 * 16] = {};

        SkUniqueCFRef<CGColorSpaceRef> colorspace(CGColorSpaceCreateDeviceRGB());
        SkUniqueCFRef<CGContextRef> noSmoothContext(
                CGBitmapContextCreate(noSmoothBitmap, 16, 16, 8, 16 * 4,
                                      colorspace.get(), kBitmapInfoRGB));
        SkUniqueCFRef<CGContextRef> smoothContext(
                CGBitmapContextCreate(smoothBitmap, 16, 16, 8, 16 * 4,
                                      colorspace.get(), kBitmapInfoRGB));

        const uint8_t* spiderPtr = nullptr;
        size_t spiderLen = 0;
        skia_rs_apple_ports_spider_font_data(&spiderPtr, &spiderLen);

        SkUniqueCFRef<CFDataRef> data(CFDataCreateWithBytesNoCopy(
                kCFAllocatorDefault, spiderPtr, static_cast<CFIndex>(spiderLen),
                kCFAllocatorNull));
        SkUniqueCFRef<CTFontDescriptorRef> desc(
                CTFontManagerCreateFontDescriptorFromData(data.get()));
        SkUniqueCFRef<CTFontRef> ctFont(CTFontCreateWithFontDescriptor(desc.get(), 16, nullptr));
        SkASSERT(ctFont);

        CGContextSetShouldSmoothFonts(noSmoothContext.get(), false);
        CGContextSetShouldAntialias(noSmoothContext.get(), true);
        CGContextSetTextDrawingMode(noSmoothContext.get(), kCGTextFill);
        CGContextSetGrayFillColor(noSmoothContext.get(), 1, 1);

        CGContextSetShouldSmoothFonts(smoothContext.get(), true);
        CGContextSetShouldAntialias(smoothContext.get(), true);
        CGContextSetTextDrawingMode(smoothContext.get(), kCGTextFill);
        CGContextSetGrayFillColor(smoothContext.get(), 1, 1);

        CGPoint point = CGPointMake(0, 3);
        CGGlyph spiderGlyph = 3;
        CTFontDrawGlyphs(ctFont.get(), &spiderGlyph, &point, 1, noSmoothContext.get());
        CTFontDrawGlyphs(ctFont.get(), &spiderGlyph, &point, 1, smoothContext.get());

        uint32_t behavior = skia_rs_apple_ports_classify_smooth_behavior(
                noSmoothBitmap, smoothBitmap, 16 * 16);
        switch (behavior) {
            case 2:  return SkCTFontSmoothBehavior::subpixel;
            case 1:  return SkCTFontSmoothBehavior::some;
            default: return SkCTFontSmoothBehavior::none;
        }
    }();
    return gSmoothBehavior;
}

SkCTFontWeightMapping& SkCTFontGetNSFontWeightMapping() {
    static CGFloat defaultNSFontWeights[11];
    static CGFloat nsFontWeights[11];
    static const CGFloat (*selectedNSFontWeights)[11] = &defaultNSFontWeights;

#ifdef SK_BUILD_FOR_MAC
#  define SK_KIT_FONT_WEIGHT_PREFIX "NS"
#endif
#ifdef SK_BUILD_FOR_IOS
#  define SK_KIT_FONT_WEIGHT_PREFIX "UI"
#endif
    static constexpr const char* nsFontWeightNames[] = {
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightUltraLight",
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightThin",
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightLight",
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightRegular",
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightMedium",
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightSemibold",
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightBold",
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightHeavy",
        SK_KIT_FONT_WEIGHT_PREFIX "FontWeightBlack",
    };
    static_assert(std::size(nsFontWeightNames) == 9, "");

    static SkOnce once;
    once([&] {
        double defaults[11];
        skia_rs_apple_ports_default_ns_font_weights(defaults);
        for (size_t k = 0; k < 11; ++k) {
            defaultNSFontWeights[k] = static_cast<CGFloat>(defaults[k]);
        }

        size_t i = 0;
        nsFontWeights[i++] = -1.00;
        for (const char* nsFontWeightName : nsFontWeightNames) {
            void* nsFontWeightValuePtr = dlsym(RTLD_DEFAULT, nsFontWeightName);
            if (nsFontWeightValuePtr) {
                nsFontWeights[i++] = *(static_cast<CGFloat*>(nsFontWeightValuePtr));
            } else {
                return;
            }
        }
        nsFontWeights[i++] = 1.00;
        selectedNSFontWeights = &nsFontWeights;
    });
    return *selectedNSFontWeights;
}

SkCTFontWeightMapping& SkCTFontGetDataFontWeightMapping() {
    static CGFloat defaultDataFontWeights[11];
    static CGFloat dataFontWeights[11];
    static const CGFloat (*selectedDataFontWeights)[11] = &defaultDataFontWeights;

    static SkOnce once;
    once([&] {
        double defaults[11];
        skia_rs_apple_ports_default_data_font_weights(defaults);
        for (size_t k = 0; k < 11; ++k) {
            defaultDataFontWeights[k] = static_cast<CGFloat>(defaults[k]);
        }

        const uint8_t* spiderPtr = nullptr;
        size_t spiderLen = 0;
        skia_rs_apple_ports_spider_font_data(&spiderPtr, &spiderLen);

        sk_sp<SkData> data = SkData::MakeWithCopy(spiderPtr, spiderLen);
        size_t os2Offset = 0;
        if (!skia_rs_apple_ports_find_os2_table_offset(
                    static_cast<const uint8_t*>(data->data()), data->size(), &os2Offset)) {
            return;
        }

        double probed[11];
        for (size_t i = 0; i < 11; ++i) {
            if (!skia_rs_apple_ports_patch_os2_weight_class(
                        static_cast<uint8_t*>(data->writable_data()), data->size(), os2Offset, i)) {
                return;
            }

            SkUniqueCFRef<CFDataRef> cfData(CFDataCreate(
                    kCFAllocatorDefault,
                    static_cast<const UInt8*>(data->data()),
                    static_cast<CFIndex>(data->size())));
            if (!cfData) {
                return;
            }
            SkUniqueCFRef<CTFontDescriptorRef> desc(
                    CTFontManagerCreateFontDescriptorFromData(cfData.get()));
            if (!desc) {
                return;
            }
            SkUniqueCFRef<CTFontRef> ctFont(CTFontCreateWithFontDescriptor(desc.get(), 9, nullptr));
            if (!ctFont) {
                return;
            }
            SkUniqueCFRef<CTFontDescriptorRef> desc2(CTFontCopyFontDescriptor(ctFont.get()));
            if (!desc2) {
                return;
            }
            SkUniqueCFRef<CFTypeRef> traitsRef(
                    CTFontDescriptorCopyAttribute(desc2.get(), kCTFontTraitsAttribute));
            if (!traitsRef || CFGetTypeID(traitsRef.get()) != CFDictionaryGetTypeID()) {
                return;
            }
            CFDictionaryRef fontTraitsDict = static_cast<CFDictionaryRef>(traitsRef.get());

            CFTypeRef weightRef = nullptr;
            if (!CFDictionaryGetValueIfPresent(fontTraitsDict, kCTFontWeightTrait, &weightRef) ||
                !weightRef) {
                return;
            }

            CGFloat weight = 0;
            if (CFGetTypeID(weightRef) == CFNumberGetTypeID()) {
                CFNumberRef weightNumber = static_cast<CFNumberRef>(weightRef);
                if (!CFNumberIsFloatType(weightNumber) ||
                    !CFNumberGetValue(weightNumber, kCFNumberCGFloatType, &weight)) {
                    weight = 0;
                }
            }
            probed[i] = static_cast<double>(weight);
        }

        if (!skia_rs_apple_ports_finalize_data_font_weights(probed)) {
            return;
        }
        for (size_t k = 0; k < 11; ++k) {
            dataFontWeights[k] = static_cast<CGFloat>(probed[k]);
        }
        selectedDataFontWeights = &dataFontWeights;
    });
    return *selectedDataFontWeights;
}

// ============================================================================
// 2. SkCTFontCreateExactCopy.cpp
// ============================================================================

SkUniqueCFRef<CTFontRef> SkCTFontCreateExactCopy(CTFontRef baseFont,
                                                 CGFloat textSize,
                                                 OpszVariation opszVariation) {
    SkUniqueCFRef<CFMutableDictionaryRef> attr(
            CFDictionaryCreateMutable(kCFAllocatorDefault, 0,
                                      &kCFTypeDictionaryKeyCallBacks,
                                      &kCFTypeDictionaryValueCallBacks));

    bool hasBaseAttr = false;
    double baseAttrVal = 0.0;
    double baseSize = 0.0;
    if (!opszVariation.isSet) {
        CFStringRef SkCTFontOpticalSizeAttribute = CFSTR("NSCTFontOpticalSizeAttribute");
        SkUniqueCFRef<CFTypeRef> opsz(CTFontCopyAttribute(baseFont, SkCTFontOpticalSizeAttribute));
        if (opsz &&
            CFGetTypeID(opsz.get()) == CFNumberGetTypeID() &&
            CFNumberGetValue(static_cast<CFNumberRef>(opsz.get()),
                             kCFNumberDoubleType,
                             &baseAttrVal)) {
            hasBaseAttr = true;
        }
        baseSize = static_cast<double>(CTFontGetSize(baseFont));
    }

    double resolvedOpsz = skia_rs_apple_ports_resolve_exact_copy_opsz(
            opszVariation.isSet, opszVariation.value, hasBaseAttr, baseAttrVal, baseSize);
    add_opsz_attr(attr.get(), resolvedOpsz);
    add_notrak_attr(attr.get());

    SkUniqueCFRef<CTFontDescriptorRef> desc(CTFontDescriptorCreateWithAttributes(attr.get()));
    return SkUniqueCFRef<CTFontRef>(
            CTFontCreateCopyWithAttributes(baseFont, textSize, nullptr, desc.get()));
}

// ============================================================================
// 3. SkCreateCGImageRef.cpp
// ============================================================================

CGImageRef SkCreateCGImageRefWithColorspace(const SkBitmap& bm, CGColorSpaceRef /*colorSpace*/) {
    return SkCreateCGImageRef(bm);
}

CGImageRef SkCreateCGImageRef(const SkBitmap& bm) {
    if (bm.drawsNothing()) {
        return nullptr;
    }
    size_t bitsPerComponent SK_INIT_TO_AVOID_WARNING;
    CGBitmapInfo info       SK_INIT_TO_AVOID_WARNING;

    std::unique_ptr<SkBitmap> bitmap = prepare_for_image_ref(bm, &bitsPerComponent, &info);
    if (nullptr == bitmap) {
        return nullptr;
    }

    SkPixmap pm = bitmap->pixmap();
    const size_t s = bitmap->computeByteSize();
    void* pixels = bitmap->getPixels();

    SkUniqueCFRef<CGDataProviderRef> dataRef(CGDataProviderCreateWithData(
            bitmap.release(), pixels, s,
            [](void* p, const void*, size_t) { delete reinterpret_cast<SkBitmap*>(p); }));

    SkUniqueCFRef<CGColorSpaceRef> colorSpace(SkCreateCGColorSpace(bm.colorSpace()));
    return CGImageCreate(pm.width(),
                         pm.height(),
                         bitsPerComponent,
                         pm.info().bytesPerPixel() * CHAR_BIT,
                         pm.rowBytes(),
                         colorSpace.get(),
                         info,
                         dataRef.get(),
                         nullptr,
                         false,
                         kCGRenderingIntentDefault);
}

void SkCGDrawBitmap(CGContextRef cg, const SkBitmap& bm, float x, float y) {
    SkUniqueCFRef<CGImageRef> img(SkCreateCGImageRef(bm));

    if (img) {
        CGRect r = CGRectMake(0, 0, bm.width(), bm.height());

        CGContextSaveGState(cg);
        CGContextTranslateCTM(cg, x, r.size.height + y);
        CGContextScaleCTM(cg, 1, -1);

        CGContextDrawImage(cg, r, img.get());

        CGContextRestoreGState(cg);
    }
}

CGContextRef SkCreateCGContext(const SkPixmap& pmap) {
    ApplePortsCgFormatPlan plan = skia_rs_apple_ports_plan_cg_context_format(
            static_cast<int32_t>(pmap.colorType()),
            static_cast<int32_t>(pmap.alphaType()));
    if (!plan.valid) {
        return nullptr;
    }

    size_t rb = pmap.addr() ? pmap.rowBytes() : 0;
    SkUniqueCFRef<CGColorSpaceRef> cs(SkCreateCGColorSpace(pmap.colorSpace()));
    return CGBitmapContextCreate(pmap.writable_addr(),
                                 pmap.width(),
                                 pmap.height(),
                                 static_cast<size_t>(plan.bits_per_component),
                                 rb,
                                 cs.get(),
                                 cg_bitmap_info_from_plan(plan));
}

bool SkCopyPixelsFromCGImage(const SkImageInfo& info,
                             size_t rowBytes,
                             void* pixels,
                             CGImageRef image) {
    ApplePortsCgFormatPlan plan = skia_rs_apple_ports_plan_cg_context_format(
            static_cast<int32_t>(info.colorType()),
            static_cast<int32_t>(info.alphaType()));
    if (!plan.valid) {
        return false;
    }

    SkUniqueCFRef<CGColorSpaceRef> cs(SkCreateCGColorSpace(info.colorSpace()));
    SkUniqueCFRef<CGContextRef> cg(CGBitmapContextCreate(
            pixels,
            info.width(),
            info.height(),
            static_cast<size_t>(plan.bits_per_component),
            rowBytes,
            cs.get(),
            cg_bitmap_info_from_plan(plan)));
    if (!cg) {
        return false;
    }

    CGContextSetBlendMode(cg.get(), kCGBlendModeCopy);
    CGContextDrawImage(cg.get(), CGRectMake(0, 0, info.width(), info.height()), image);
    return true;
}

bool SkCreateBitmapFromCGImage(SkBitmap* dst, CGImageRef image) {
    const int width = SkToInt(CGImageGetWidth(image));
    const int height = SkToInt(CGImageGetHeight(image));
    sk_sp<SkColorSpace> colorSpace(SkMakeColorSpaceFromCGColorSpace(CGImageGetColorSpace(image)));
    SkImageInfo info = SkImageInfo::MakeN32Premul(width, height, colorSpace);

    SkBitmap tmp;
    if (!tmp.tryAllocPixels(info)) {
        return false;
    }

    if (!SkCopyPixelsFromCGImage(tmp.info(), tmp.rowBytes(), tmp.getPixels(), image)) {
        return false;
    }

    CGImageAlphaInfo cgInfo = CGImageGetAlphaInfo(image);
    if (skia_rs_apple_ports_cg_alpha_info_is_known_opaque(static_cast<uint32_t>(cgInfo))) {
        SkASSERT(SkBitmap::ComputeIsOpaque(tmp));
        tmp.setAlphaType(kOpaque_SkAlphaType);
    } else if (SkBitmap::ComputeIsOpaque(tmp)) {
        tmp.setAlphaType(kOpaque_SkAlphaType);
    }

    *dst = tmp;
    return true;
}

sk_sp<SkImage> SkMakeImageFromCGImage(CGImageRef src) {
    SkBitmap bm;
    if (!SkCreateBitmapFromCGImage(&bm, src)) {
        return nullptr;
    }

    bm.setImmutable();
    return bm.asImage();
}

CGDataProviderRef SkCreateCGDataProvider(sk_sp<SkData> data) {
    if (!data) {
        return nullptr;
    }

    CGDataProviderRef result = CGDataProviderCreateWithData(
            data.get(), data->data(), data->size(), [](void* info, const void*, size_t) {
                reinterpret_cast<SkData*>(info)->unref();
            });
    if (!result) {
        return nullptr;
    }

    data->ref();
    return result;
}

sk_sp<SkColorSpace> SkMakeColorSpaceFromCGColorSpace(CGColorSpaceRef cgColorSpace) {
    if (!cgColorSpace) {
        return nullptr;
    }

    SkUniqueCFRef<CFStringRef> name(CGColorSpaceCopyName(cgColorSpace));
    if (name && CFStringCompare(name.get(), kCGColorSpaceSRGB, 0) == kCFCompareEqualTo) {
        return SkColorSpace::MakeSRGB();
    }

    SkUniqueCFRef<CFDataRef> iccData(CGColorSpaceCopyICCData(cgColorSpace));
    if (!iccData) {
        return nullptr;
    }
    skcms_ICCProfile iccProfile;
    if (!skcms_Parse(CFDataGetBytePtr(iccData.get()),
                     CFDataGetLength(iccData.get()),
                     &iccProfile)) {
        return nullptr;
    }
    return SkColorSpace::Make(iccProfile);
}

CGColorSpaceRef SkCreateCGColorSpace(const SkColorSpace* space) {
    CGColorSpaceRef cgSRGB = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);

    if (!space || space->isSRGB()) {
        return cgSRGB;
    }

    sk_sp<SkData> iccData = SkWriteICCProfile(space);
    if (!iccData) {
        return cgSRGB;
    }

    const size_t kNumComponents = 3;
    const CGFloat kComponentRanges[6] = {0, 1, 0, 1, 0, 1};
    SkUniqueCFRef<CGDataProviderRef> iccDataProvider(SkCreateCGDataProvider(iccData));
    CGColorSpaceRef result = CGColorSpaceCreateICCBased(
            kNumComponents, kComponentRanges, iccDataProvider.get(), cgSRGB);
    if (!result) {
        return cgSRGB;
    }

    CFRelease(cgSRGB);
    return result;
}

#endif  // defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)
