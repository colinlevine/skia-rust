/*
 * Safe Rust thin bridge for Apple macOS/iOS CoreText font ports:
 *   - src/ports/SkFontMgr_mac_ct.cpp
 *   - src/ports/SkScalerContext_mac_ct.cpp
 *   - src/ports/SkTypeface_mac_ct.cpp
 * (Phase 6B.9 `skia-rs-apple-ports`).
 */

#include "include/core/SkTypes.h"
#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)

#ifdef SK_BUILD_FOR_MAC
#import <ApplicationServices/ApplicationServices.h>
#endif

#ifdef SK_BUILD_FOR_IOS
#include <CoreFoundation/CoreFoundation.h>
#include <CoreGraphics/CoreGraphics.h>
#include <CoreText/CTFontManager.h>
#include <CoreText/CoreText.h>
#endif

#include "include/core/SkColor.h"
#include "include/core/SkData.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontParameters.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/ports/SkFontMgr_mac_ct.h"
#include "include/ports/SkTypeface_mac.h"
#include "include/private/SkFixed.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkEndian.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskGamma.h"
#include "src/core/SkMemset.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkTypefaceCache.h"
#include "src/core/SkUTF.h"
#include "src/ports/SkScalerContext_mac_ct.h"
#include "src/ports/SkTypeface_mac_ct.h"
#include "src/rust_bridge/gen/skia_rs_apple_ports.h"
#include "src/sfnt/SkOTTableTypes.h"
#include "src/sfnt/SkOTTable_OS_2.h"
#include "src/sfnt/SkOTTable_OS_2_V4.h"
#include "src/sfnt/SkOTUtils.h"
#include "src/sfnt/SkSFNTHeader.h"
#include "src/utils/mac/SkCGBase.h"
#include "src/utils/mac/SkCGGeometry.h"
#include "src/utils/mac/SkCTFont.h"
#include "src/utils/mac/SkCTFontCreateExactCopy.h"
#include "src/utils/mac/SkUniqueCFRef.h"

#include <algorithm>
#include <climits>
#include <cstdint>
#include <cstring>
#include <dlfcn.h>
#include <iterator>
#include <memory>
#include <type_traits>
#include <vector>

using namespace skia_private;

// ============================================================================
// Shared CF / Style helpers
// ============================================================================

void SkStringFromCFString(CFStringRef src, SkString* dst) {
    CFIndex length = CFStringGetMaximumSizeForEncoding(CFStringGetLength(src),
                                                       kCFStringEncodingUTF8) + 1;
    dst->resize(length);
    CFStringGetCString(src, dst->data(), length, kCFStringEncodingUTF8);
    dst->resize(strlen(dst->c_str()));
}

SkString SkCFTypeIDDescription(CFTypeID id) {
    SkUniqueCFRef<CFStringRef> typeDescription(CFCopyTypeIDDescription(id));
    SkString skTypeDescription;
    SkStringFromCFString(typeDescription.get(), &skTypeDescription);
    return skTypeDescription;
}

namespace {

template <typename CF> CFTypeID SkCFGetTypeID();
#define SK_GETCFTYPEID(cf) \
    template <> CFTypeID SkCFGetTypeID<cf##Ref>() { return cf##GetTypeID(); }
SK_GETCFTYPEID(CFArray)
SK_GETCFTYPEID(CFBoolean)
SK_GETCFTYPEID(CFDictionary)
SK_GETCFTYPEID(CFNumber)
#undef SK_GETCFTYPEID

template <typename CF>
bool SkCFDynamicCast(CFTypeRef cf, CF* cfAsCF, char const* name) {
    if (!cf) {
        if (name) {
            SkDEBUGF("%s not present\n", name);
        }
        return false;
    }
    if (CFGetTypeID(cf) != SkCFGetTypeID<CF>()) {
        if (name) {
            SkDEBUGF("%s is a %s but expected a %s\n", name,
                     SkCFTypeIDDescription(CFGetTypeID(cf)).c_str(),
                     SkCFTypeIDDescription(SkCFGetTypeID<CF>()).c_str());
        }
        return false;
    }
    *cfAsCF = static_cast<CF>(cf);
    return true;
}

template <typename T> struct SkCFNumberTypeFor {};
#define SK_CFNUMBERTYPE_FOR(c, cf) \
    template <> struct SkCFNumberTypeFor<c> : std::integral_constant<CFNumberType, cf> {};
SK_CFNUMBERTYPE_FOR(char,      kCFNumberCharType)
SK_CFNUMBERTYPE_FOR(short,     kCFNumberShortType)
SK_CFNUMBERTYPE_FOR(int,       kCFNumberIntType)
SK_CFNUMBERTYPE_FOR(long,      kCFNumberLongType)
SK_CFNUMBERTYPE_FOR(long long, kCFNumberLongLongType)
SK_CFNUMBERTYPE_FOR(float,     kCFNumberFloatType)
SK_CFNUMBERTYPE_FOR(double,    kCFNumberDoubleType)
#undef SK_CFNUMBERTYPE_FOR

template <typename T>
bool SkCFNumberDynamicCast(CFTypeRef cf, T* number, CFNumberRef* cfNumber, char const* name) {
    CFNumberRef cfAsCFNumber;
    if (!SkCFDynamicCast(cf, &cfAsCFNumber, name)) {
        return false;
    }
    if (!CFNumberGetValue(cfAsCFNumber, SkCFNumberTypeFor<T>::value, number)) {
        if (name) {
            SkDEBUGF("%s CFNumber not extractable\n", name);
        }
        return false;
    }
    if (cfNumber) {
        *cfNumber = cfAsCFNumber;
    }
    return true;
}

ApplePortsFontStyle to_rust_style(const SkFontStyle& s) {
    return ApplePortsFontStyle{
            s.weight(),
            s.width(),
            static_cast<uint8_t>(s.slant()),
    };
}

SkFontStyle from_rust_style(ApplePortsFontStyle s) {
    return SkFontStyle(s.weight, s.width, static_cast<SkFontStyle::Slant>(s.slant));
}

void copy_weight_mapping_to_double(const CGFloat (&src)[11], double (&dst)[11]) {
    for (size_t i = 0; i < 11; ++i) {
        dst[i] = static_cast<double>(src[i]);
    }
}

uint32_t smooth_behavior_to_u32(SkCTFontSmoothBehavior b) {
    switch (b) {
        case SkCTFontSmoothBehavior::subpixel: return 2;
        case SkCTFontSmoothBehavior::some:     return 1;
        case SkCTFontSmoothBehavior::none:     return 0;
    }
    return 0;
}

bool find_dict_CGFloat(CFDictionaryRef dict, CFStringRef name, CGFloat* value) {
    CFNumberRef num;
    return CFDictionaryGetValueIfPresent(dict, name, (const void**)&num) &&
           CFNumberIsFloatType(num) &&
           CFNumberGetValue(num, kCFNumberCGFloatType, value);
}

bool find_by_CTFontRef(SkTypeface* cached, void* context) {
    CTFontRef self = (CTFontRef)context;
    CTFontRef other = (CTFontRef)cached->internal_private_getCTFontRef();
    return CFEqual(self, other);
}

const char* get_str(CFStringRef ref, SkString* str) {
    if (nullptr == ref) {
        return nullptr;
    }
    SkStringFromCFString(ref, str);
    CFRelease(ref);
    return str->c_str();
}

SkUniqueCFRef<CFDataRef> copy_table_from_font(CTFontRef ctFont, SkFontTableTag tag) {
    SkUniqueCFRef<CFDataRef> data(CTFontCopyTable(ctFont, (CTFontTableTag)tag,
                                                  kCTFontTableOptionNoOptions));
    if (!data) {
        SkUniqueCFRef<CGFontRef> cgFont(CTFontCopyGraphicsFont(ctFont, nullptr));
        data.reset(CGFontCopyTableForTag(cgFont.get(), tag));
    }
    return data;
}

void populate_glyph_to_unicode_slow(CTFontRef ctFont, const CFIndex glyphCount, SkUnichar* out) {
    sk_bzero(out, glyphCount * sizeof(SkUnichar));
    CFIndex glyphsRemaining = glyphCount;
    UniChar unichar = 0;
    while (glyphsRemaining > 0) {
        CGGlyph glyph;
        if (CTFontGetGlyphsForCharacters(ctFont, &unichar, &glyph, 1)) {
            if (glyph < glyphCount && out[glyph] == 0) {
                out[glyph] = unichar;
                --glyphsRemaining;
            }
        }
        if (++unichar == 0) {
            break;
        }
    }
}

constexpr uint16_t kPlaneSize = 1 << 13;

struct PlaneGlyphMapCtx {
    CTFontRef ctFont;
    CFIndex glyphCount;
    SkUnichar* glyphToUnicode;
};

void plane_codepoint_callback(void* rawCtx,
                              int32_t codepoint,
                              uint16_t u16_0,
                              uint16_t u16_1,
                              size_t u16Count) {
    auto* ctx = static_cast<PlaneGlyphMapCtx*>(rawCtx);
    UniChar utf16[2] = {u16_0, u16_1};
    CGGlyph glyphs[2] = {0, 0};
    if (CTFontGetGlyphsForCharacters(ctx->ctFont, utf16, glyphs, static_cast<CFIndex>(u16Count))) {
        SkASSERT(glyphs[1] == 0);
        if (glyphs[0] < ctx->glyphCount &&
            skia_rs_apple_ports_should_overwrite_glyph_unicode(ctx->glyphToUnicode[glyphs[0]])) {
            ctx->glyphToUnicode[glyphs[0]] = codepoint;
        }
    }
}

void populate_glyph_to_unicode(CTFontRef ctFont, CFIndex glyphCount, SkUnichar* glyphToUnicode) {
    sk_bzero(glyphToUnicode, sizeof(SkUnichar) * glyphCount);
    SkUniqueCFRef<CFCharacterSetRef> charSet(CTFontCopyCharacterSet(ctFont));
    if (!charSet) {
        populate_glyph_to_unicode_slow(ctFont, glyphCount, glyphToUnicode);
        return;
    }

    SkUniqueCFRef<CFDataRef> bitmap(
            CFCharacterSetCreateBitmapRepresentation(nullptr, charSet.get()));
    if (!bitmap) {
        return;
    }
    CFIndex dataLength = CFDataGetLength(bitmap.get());
    if (!dataLength) {
        return;
    }
    SkASSERT(dataLength >= kPlaneSize);
    const UInt8* bits = CFDataGetBytePtr(bitmap.get());

    PlaneGlyphMapCtx ctx{ctFont, glyphCount, glyphToUnicode};
    skia_rs_apple_ports_for_each_plane_codepoint(
            bits, kPlaneSize, 0, &ctx, plane_codepoint_callback);

    size_t extraPlaneCount =
            skia_rs_apple_ports_charset_extra_plane_count(static_cast<size_t>(dataLength));
    SkASSERT(static_cast<size_t>(dataLength) == kPlaneSize + extraPlaneCount * (1 + kPlaneSize));
    while (extraPlaneCount-- > 0) {
        bits += kPlaneSize;
        uint8_t planeIndex = *bits++;
        SkASSERT(planeIndex >= 1);
        SkASSERT(planeIndex <= 16);
        skia_rs_apple_ports_for_each_plane_codepoint(
                bits, kPlaneSize, planeIndex, &ctx, plane_codepoint_callback);
    }
}

int32_t get_ct_font_format(CTFontRef ctFont) {
    SkUniqueCFRef<CFNumberRef> fontFormatRef(
            static_cast<CFNumberRef>(CTFontCopyAttribute(ctFont, kCTFontFormatAttribute)));
    if (!fontFormatRef) {
        return 0;
    }
    SInt32 fontFormatValue = 0;
    if (!CFNumberGetValue(fontFormatRef.get(), kCFNumberSInt32Type, &fontFormatValue)) {
        return 0;
    }
    return static_cast<int32_t>(fontFormatValue);
}

CTFontVariation ctvariation_from_SkFontArguments(CTFontRef ct,
                                                 CFArrayRef ctAxes,
                                                 const SkFontArguments& args) {
    OpszVariation opsz;
    if (!ctAxes) {
        return CTFontVariation();
    }
    CFIndex axisCount = CFArrayGetCount(ctAxes);

    SkUniqueCFRef<CFDictionaryRef> oldCtVariation(CTFontCopyVariation(ct));
    const SkFontArguments::VariationPosition position = args.getVariationDesignPosition();

    std::vector<ApplePortsVariationCoord> reqCoords;
    reqCoords.reserve(position.coordinateCount);
    for (int j = 0; j < position.coordinateCount; ++j) {
        reqCoords.push_back(ApplePortsVariationCoord{
                position.coordinates[j].axis,
                position.coordinates[j].value,
        });
    }

    SkUniqueCFRef<CFMutableDictionaryRef> newCtVariation(
            CFDictionaryCreateMutable(kCFAllocatorDefault, axisCount,
                                      &kCFTypeDictionaryKeyCallBacks,
                                      &kCFTypeDictionaryValueCallBacks));
    SkUniqueCFRef<CFMutableDictionaryRef> wrongOpszVariation;

    for (int i = 0; i < axisCount; ++i) {
        CFDictionaryRef axisInfoDict;
        if (!SkCFDynamicCast(CFArrayGetValueAtIndex(ctAxes, i), &axisInfoDict, "Axis")) {
            return CTFontVariation();
        }

        int64_t tagLong;
        CFNumberRef tagNumber;
        CFTypeRef tag = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisIdentifierKey);
        if (!SkCFNumberDynamicCast(tag, &tagLong, &tagNumber, "Axis tag")) {
            return CTFontVariation();
        }

        double minDouble, maxDouble, defDouble;
        CFTypeRef min = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisMinimumValueKey);
        CFTypeRef max = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisMaximumValueKey);
        CFTypeRef def = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisDefaultValueKey);
        if (!SkCFNumberDynamicCast(min, &minDouble, nullptr, "Axis min") ||
            !SkCFNumberDynamicCast(max, &maxDouble, nullptr, "Axis max") ||
            !SkCFNumberDynamicCast(def, &defDouble, nullptr, "Axis def")) {
            return CTFontVariation();
        }

        bool haveCurrentDouble = false;
        double currentDouble = 0.0;
        if (oldCtVariation) {
            CFTypeRef currentNumber = CFDictionaryGetValue(oldCtVariation.get(), tagNumber);
            if (currentNumber) {
                if (!SkCFNumberDynamicCast(
                            currentNumber, &currentDouble, nullptr, "Variation value")) {
                    return CTFontVariation();
                }
                haveCurrentDouble = true;
            }
        }

        ApplePortsResolvedVariationAxis resolved = skia_rs_apple_ports_resolve_variation_axis(
                static_cast<uint32_t>(tagLong),
                minDouble,
                maxDouble,
                defDouble,
                haveCurrentDouble,
                currentDouble,
                reqCoords.data(),
                reqCoords.size());

        if (resolved.is_opsz) {
            if (resolved.opsz_is_set) {
                opsz.isSet = true;
            }
            opsz.value = resolved.value;
            if (resolved.needs_wrong_opsz) {
                double wrongOpszDouble = resolved.wrong_opsz_value;
                wrongOpszVariation.reset(
                        CFDictionaryCreateMutable(kCFAllocatorDefault, 0,
                                                  &kCFTypeDictionaryKeyCallBacks,
                                                  &kCFTypeDictionaryValueCallBacks));
                SkUniqueCFRef<CFNumberRef> wrongOpszNumber(
                        CFNumberCreate(kCFAllocatorDefault, kCFNumberDoubleType, &wrongOpszDouble));
                CFDictionarySetValue(wrongOpszVariation.get(), tagNumber, wrongOpszNumber.get());
            }
        }

        double value = resolved.value;
        SkUniqueCFRef<CFNumberRef> valueNumber(
                CFNumberCreate(kCFAllocatorDefault, kCFNumberDoubleType, &value));
        CFDictionaryAddValue(newCtVariation.get(), tagNumber, valueNumber.get());
    }
    return {SkUniqueCFRef<CFDictionaryRef>(std::move(newCtVariation)),
            SkUniqueCFRef<CFDictionaryRef>(std::move(wrongOpszVariation)),
            opsz};
}

sk_sp<SkData> skdata_from_skstreamasset(std::unique_ptr<SkStreamAsset> stream) {
    size_t size = stream->getLength();
    if (const void* base = stream->getMemoryBase()) {
        return SkData::MakeWithProc(base, size,
                                    [](const void*, void* ctx) -> void {
                                        delete static_cast<SkStreamAsset*>(ctx);
                                    },
                                    stream.release());
    }
    return SkData::MakeFromStream(stream.get(), size);
}

SkUniqueCFRef<CFDataRef> cfdata_from_skdata(sk_sp<SkData> data) {
    void const* const addr = data->data();
    size_t const size = data->size();

    CFAllocatorContext ctx = {
            0,
            data.release(),
            nullptr,
            nullptr,
            nullptr,
            nullptr,
            nullptr,
            [](void*, void* info) -> void {
                SkASSERT(info);
                static_cast<SkData*>(info)->unref();
            },
            nullptr,
    };
    SkUniqueCFRef<CFAllocatorRef> alloc(CFAllocatorCreate(kCFAllocatorDefault, &ctx));
    return SkUniqueCFRef<CFDataRef>(CFDataCreateWithBytesNoCopy(
            kCFAllocatorDefault, static_cast<const UInt8*>(addr), size, alloc.get()));
}

SkUniqueCFRef<CTFontRef> ctfont_from_skdata(sk_sp<SkData> data, int ttcIndex) {
    if (ttcIndex != 0) {
        return nullptr;
    }
    SkUniqueCFRef<CFDataRef> cfData(cfdata_from_skdata(std::move(data)));
    SkUniqueCFRef<CTFontDescriptorRef> desc(
            CTFontManagerCreateFontDescriptorFromData(cfData.get()));
    if (!desc) {
        return nullptr;
    }
    return SkUniqueCFRef<CTFontRef>(CTFontCreateWithFontDescriptor(desc.get(), 0, nullptr));
}

// ============================================================================
// FontMgr helpers
// ============================================================================

SkUniqueCFRef<CFStringRef> make_CFString(const char s[]) {
    return SkUniqueCFRef<CFStringRef>(
            CFStringCreateWithCString(nullptr, s, kCFStringEncodingUTF8));
}

sk_sp<SkTypeface> create_from_desc(CTFontDescriptorRef desc) {
    SkUniqueCFRef<CTFontRef> ctFont(CTFontCreateWithFontDescriptor(desc, 0, nullptr));
    if (!ctFont) {
        return nullptr;
    }
    return SkTypeface_Mac::Make(std::move(ctFont), OpszVariation(), nullptr);
}

SkUniqueCFRef<CTFontDescriptorRef> create_descriptor(CFStringRef familyName,
                                                     const SkFontStyle& style) {
    SkUniqueCFRef<CFMutableDictionaryRef> cfAttributes(
            CFDictionaryCreateMutable(kCFAllocatorDefault, 0,
                                      &kCFTypeDictionaryKeyCallBacks,
                                      &kCFTypeDictionaryValueCallBacks));
    SkUniqueCFRef<CFMutableDictionaryRef> cfTraits(
            CFDictionaryCreateMutable(kCFAllocatorDefault, 0,
                                      &kCFTypeDictionaryKeyCallBacks,
                                      &kCFTypeDictionaryValueCallBacks));
    if (!cfAttributes || !cfTraits) {
        return nullptr;
    }

    CGFloat ctWeight = SkCTFontCTWeightForCSSWeight(style.weight());
    SkUniqueCFRef<CFNumberRef> cfFontWeight(
            CFNumberCreate(kCFAllocatorDefault, kCFNumberCGFloatType, &ctWeight));
    if (cfFontWeight) {
        CFDictionaryAddValue(cfTraits.get(), kCTFontWeightTrait, cfFontWeight.get());
    }

    CGFloat ctWidth = SkCTFontCTWidthForCSSWidth(style.width());
    SkUniqueCFRef<CFNumberRef> cfFontWidth(
            CFNumberCreate(kCFAllocatorDefault, kCFNumberCGFloatType, &ctWidth));
    if (cfFontWidth) {
        CFDictionaryAddValue(cfTraits.get(), kCTFontWidthTrait, cfFontWidth.get());
    }

    CGFloat ctSlant = static_cast<CGFloat>(
            skia_rs_apple_ports_ct_slant_for_sk_slant(static_cast<uint8_t>(style.slant())));
    SkUniqueCFRef<CFNumberRef> cfFontSlant(
            CFNumberCreate(kCFAllocatorDefault, kCFNumberCGFloatType, &ctSlant));
    if (cfFontSlant) {
        CFDictionaryAddValue(cfTraits.get(), kCTFontSlantTrait, cfFontSlant.get());
    }

    CFDictionaryAddValue(cfAttributes.get(), kCTFontTraitsAttribute, cfTraits.get());
    if (familyName) {
        CFDictionaryAddValue(cfAttributes.get(), kCTFontFamilyNameAttribute, familyName);
    }

    return SkUniqueCFRef<CTFontDescriptorRef>(
            CTFontDescriptorCreateWithAttributes(cfAttributes.get()));
}

SkUniqueCFRef<CTFontDescriptorRef> create_descriptor(const char familyName[],
                                                     const SkFontStyle& style) {
    SkUniqueCFRef<CFStringRef> cfFamilyName;
    if (familyName) {
        cfFamilyName = make_CFString(familyName);
    }
    return create_descriptor(cfFamilyName.get(), style);
}

sk_sp<SkTypeface> create_from_desc_and_style(CTFontDescriptorRef desc, const SkFontStyle& style) {
    SkUniqueCFRef<CTFontRef> ctFont(CTFontCreateWithFontDescriptor(desc, 0, nullptr));
    if (!ctFont) {
        return nullptr;
    }

    const CTFontSymbolicTraits traits = CTFontGetSymbolicTraits(ctFont.get());
    const CTFontSymbolicTraits expected_traits =
            skia_rs_apple_ports_expected_symbolic_traits(traits,
                                                         to_rust_style(style),
                                                         kCTFontBoldTrait,
                                                         kCTFontItalicTrait);

    if (expected_traits != traits) {
        SkUniqueCFRef<CTFontRef> ctNewFont(CTFontCreateCopyWithSymbolicTraits(
                ctFont.get(), 0, nullptr, expected_traits, expected_traits));
        if (ctNewFont) {
            ctFont = std::move(ctNewFont);
        }
    }

    return SkTypeface_Mac::Make(std::move(ctFont), OpszVariation(), nullptr);
}

sk_sp<SkTypeface> create_from_name(const char familyName[], const SkFontStyle& style) {
    SkUniqueCFRef<CTFontDescriptorRef> desc = create_descriptor(familyName, style);
    if (!desc) {
        return nullptr;
    }
    return create_from_desc_and_style(desc.get(), style);
}

bool find_desc_str(CTFontDescriptorRef desc, CFStringRef name, SkString* value) {
    SkUniqueCFRef<CFStringRef> ref((CFStringRef)CTFontDescriptorCopyAttribute(desc, name));
    if (!ref) {
        return false;
    }
    SkStringFromCFString(ref.get(), value);
    return true;
}

SkUniqueCFRef<CFSetRef> name_required() {
    CFStringRef set_values[] = {kCTFontFamilyNameAttribute};
    return SkUniqueCFRef<CFSetRef>(CFSetCreate(
            kCFAllocatorDefault,
            reinterpret_cast<const void**>(set_values),
            std::size(set_values),
            &kCFTypeSetCallBacks));
}

class SkFontStyleSet_Mac : public SkFontStyleSet {
public:
    SkFontStyleSet_Mac(CTFontDescriptorRef desc)
            : fArray(CTFontDescriptorCreateMatchingFontDescriptors(desc, name_required().get()))
            , fCount(0) {
        if (!fArray) {
            fArray.reset(CFArrayCreate(nullptr, nullptr, 0, nullptr));
        }
        fCount = SkToInt(CFArrayGetCount(fArray.get()));
    }

    int count() override { return fCount; }

    void getStyle(int index, SkFontStyle* style, SkString* name) override {
        SkASSERT((unsigned)index < (unsigned)fCount);
        CTFontDescriptorRef desc =
                (CTFontDescriptorRef)CFArrayGetValueAtIndex(fArray.get(), index);
        if (style) {
            *style = SkCTFontDescriptorGetSkFontStyle(desc, false);
        }
        if (name) {
            if (!find_desc_str(desc, kCTFontStyleNameAttribute, name)) {
                name->reset();
            }
        }
    }

    sk_sp<SkTypeface> createTypeface(int index) override {
        SkASSERT((unsigned)index < (unsigned)CFArrayGetCount(fArray.get()));
        CTFontDescriptorRef desc =
                (CTFontDescriptorRef)CFArrayGetValueAtIndex(fArray.get(), index);
        return create_from_desc(desc);
    }

    sk_sp<SkTypeface> matchStyle(const SkFontStyle& pattern) override {
        if (0 == fCount) {
            return nullptr;
        }
        return create_from_desc(findMatchingDesc(pattern));
    }

private:
    SkUniqueCFRef<CFArrayRef> fArray;
    int fCount;

    CTFontDescriptorRef findMatchingDesc(const SkFontStyle& pattern) const {
        std::vector<ApplePortsFontStyle> candidates;
        candidates.reserve(fCount);
        for (int i = 0; i < fCount; ++i) {
            CTFontDescriptorRef desc =
                    (CTFontDescriptorRef)CFArrayGetValueAtIndex(fArray.get(), i);
            candidates.push_back(to_rust_style(SkCTFontDescriptorGetSkFontStyle(desc, false)));
        }
        int32_t bestIdx = skia_rs_apple_ports_find_best_matching_style(
                to_rust_style(pattern), candidates.data(), candidates.size());
        SkASSERT(bestIdx >= 0 && bestIdx < fCount);
        return (CTFontDescriptorRef)CFArrayGetValueAtIndex(fArray.get(), bestIdx);
    }
};

SkUniqueCFRef<CFArrayRef> SkCopyAvailableFontFamilyNames(CTFontCollectionRef collection) {
    SkUniqueCFRef<CFArrayRef> descriptors(
            CTFontCollectionCreateMatchingFontDescriptors(collection));

    auto addDescriptorFamilyNameToSet = [](const void* value, void* context) -> void {
        CTFontDescriptorRef descriptor = static_cast<CTFontDescriptorRef>(value);
        CFMutableSetRef familyNameSet = static_cast<CFMutableSetRef>(context);
        SkUniqueCFRef<CFTypeRef> familyName(
                CTFontDescriptorCopyAttribute(descriptor, kCTFontFamilyNameAttribute));
        if (familyName) {
            CFSetAddValue(familyNameSet, familyName.get());
        }
    };
    SkUniqueCFRef<CFMutableSetRef> familyNameSet(
            CFSetCreateMutable(kCFAllocatorDefault, 0, &kCFTypeSetCallBacks));
    CFArrayApplyFunction(descriptors.get(),
                         CFRangeMake(0, CFArrayGetCount(descriptors.get())),
                         addDescriptorFamilyNameToSet,
                         familyNameSet.get());

    CFIndex count = CFSetGetCount(familyNameSet.get());
    std::unique_ptr<const void*[]> familyNames(new const void*[count]);
    CFSetGetValues(familyNameSet.get(), familyNames.get());

    std::sort(familyNames.get(), familyNames.get() + count, [](const void* a, const void* b) {
        return CFStringCompare((CFStringRef)a, (CFStringRef)b, 0) == kCFCompareLessThan;
    });

    return SkUniqueCFRef<CFArrayRef>(
            CFArrayCreate(kCFAllocatorDefault, familyNames.get(), count, &kCFTypeArrayCallBacks));
}

SkUniqueCFRef<CFArrayRef> SkCTFontManagerCopyAvailableFontFamilyNames() {
#ifdef SK_BUILD_FOR_IOS
    using CTFontManagerCopyAvailableFontFamilyNamesProc = CFArrayRef (*)(void);
    CTFontManagerCopyAvailableFontFamilyNamesProc ctFontManagerCopyAvailableFontFamilyNames;
    *(void**)(&ctFontManagerCopyAvailableFontFamilyNames) =
            dlsym(RTLD_DEFAULT, "CTFontManagerCopyAvailableFontFamilyNames");
    if (ctFontManagerCopyAvailableFontFamilyNames) {
        return SkUniqueCFRef<CFArrayRef>(ctFontManagerCopyAvailableFontFamilyNames());
    }
    SkUniqueCFRef<CTFontCollectionRef> collection(
            CTFontCollectionCreateFromAvailableFonts(nullptr));
    return SkUniqueCFRef<CFArrayRef>(SkCopyAvailableFontFamilyNames(collection.get()));
#else
    return SkUniqueCFRef<CFArrayRef>(CTFontManagerCopyAvailableFontFamilyNames());
#endif
}

class SkFontMgr_Mac : public SkFontMgr {
    SkUniqueCFRef<CFArrayRef> fNames;
    int fCount;

    CFStringRef getFamilyNameAt(int index) const {
        SkASSERT((unsigned)index < (unsigned)fCount);
        return (CFStringRef)CFArrayGetValueAtIndex(fNames.get(), index);
    }

    static sk_sp<SkFontStyleSet> CreateSet(CFStringRef cfFamilyName) {
        SkUniqueCFRef<CFMutableDictionaryRef> cfAttr(
                CFDictionaryCreateMutable(kCFAllocatorDefault, 0,
                                          &kCFTypeDictionaryKeyCallBacks,
                                          &kCFTypeDictionaryValueCallBacks));
        CFDictionaryAddValue(cfAttr.get(), kCTFontFamilyNameAttribute, cfFamilyName);
        SkUniqueCFRef<CTFontDescriptorRef> desc(
                CTFontDescriptorCreateWithAttributes(cfAttr.get()));
        return sk_sp<SkFontStyleSet>(new SkFontStyleSet_Mac(desc.get()));
    }

public:
    SkUniqueCFRef<CTFontCollectionRef> fFontCollection;
    SkFontMgr_Mac(CTFontCollectionRef fontCollection)
            : fNames(fontCollection ? SkCopyAvailableFontFamilyNames(fontCollection)
                                    : SkCTFontManagerCopyAvailableFontFamilyNames())
            , fCount(fNames ? SkToInt(CFArrayGetCount(fNames.get())) : 0)
            , fFontCollection(fontCollection
                                      ? (CTFontCollectionRef)CFRetain(fontCollection)
                                      : CTFontCollectionCreateFromAvailableFonts(nullptr)) {}

protected:
    int onCountFamilies() const override { return fCount; }

    void onGetFamilyName(int index, SkString* familyName) const override {
        if ((unsigned)index < (unsigned)fCount) {
            SkStringFromCFString(this->getFamilyNameAt(index), familyName);
        } else {
            familyName->reset();
        }
    }

    sk_sp<SkFontStyleSet> onCreateStyleSet(int index) const override {
        if ((unsigned)index >= (unsigned)fCount) {
            return nullptr;
        }
        return CreateSet(this->getFamilyNameAt(index));
    }

    sk_sp<SkFontStyleSet> onMatchFamily(const char familyName[]) const override {
        if (!familyName) {
            return nullptr;
        }
        SkUniqueCFRef<CFStringRef> cfName = make_CFString(familyName);
        return CreateSet(cfName.get());
    }

    sk_sp<SkTypeface> onMatchFamilyStyle(const char familyName[],
                                         const SkFontStyle& style) const override {
        SkUniqueCFRef<CTFontDescriptorRef> reqDesc = create_descriptor(familyName, style);
        if (!reqDesc) {
            return nullptr;
        }
        if (!familyName) {
            return create_from_desc(reqDesc.get());
        }
        SkUniqueCFRef<CTFontDescriptorRef> resolvedDesc(
                CTFontDescriptorCreateMatchingFontDescriptor(reqDesc.get(), name_required().get()));
        if (!resolvedDesc) {
            return nullptr;
        }
        return create_from_desc(resolvedDesc.get());
    }

    static bool has_character(CTFontRef ctFont, SkUnichar character) {
        UniChar utf16[2] = {};
        CGGlyph glyph[2] = {};
        int srcCount = SkUTF::ToUTF16(character, utf16);
        return CTFontGetGlyphsForCharacters(ctFont, utf16, glyph, srcCount);
    }

    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char familyName[],
                                                  const SkFontStyle& style,
                                                  const char* bcp47[],
                                                  int bcp47Count,
                                                  SkUnichar character) const override {
        SkUniqueCFRef<CTFontDescriptorRef> desc = create_descriptor(familyName, style);
        if (!desc) {
            return nullptr;
        }
        SkUniqueCFRef<CTFontRef> familyFont(CTFontCreateWithFontDescriptor(desc.get(), 0, nullptr));

#ifdef SK_CPU_LENDIAN
        constexpr CFStringEncoding encoding = kCFStringEncodingUTF32LE;
#else
        constexpr CFStringEncoding encoding = kCFStringEncodingUTF32BE;
#endif
        SkUniqueCFRef<CFStringRef> string(CFStringCreateWithBytes(
                kCFAllocatorDefault,
                reinterpret_cast<const UInt8*>(&character),
                sizeof(character),
                encoding,
                false));
        if (!string) {
            return nullptr;
        }
        CFRange range = CFRangeMake(0, CFStringGetLength(string.get()));

        const char* locale = bcp47Count ? bcp47[0] : "";
        SkUniqueCFRef<CFStringRef> cfLocale(CFStringCreateWithBytes(
                kCFAllocatorDefault,
                reinterpret_cast<const UInt8*>(locale),
                strlen(locale),
                kCFStringEncodingUTF8,
                false));

        SkUniqueCFRef<CTFontRef> fallbackFont(CTFontCreateForStringWithLanguage(
                familyFont.get(), string.get(), range, cfLocale.get()));
        if (!fallbackFont || !has_character(fallbackFont.get(), character)) {
            return nullptr;
        }

        SkUniqueCFRef<CFStringRef> fallbackFamilyName(CTFontCopyFamilyName(fallbackFont.get()));
        if (fallbackFamilyName) {
            CFIndex nameLen = CFStringGetLength(fallbackFamilyName.get());
            uint16_t firstCh =
                    nameLen > 0
                            ? static_cast<uint16_t>(
                                      CFStringGetCharacterAtIndex(fallbackFamilyName.get(), 0))
                            : 0;
            if (skia_rs_apple_ports_should_retry_fallback_family(
                        static_cast<size_t>(nameLen), firstCh)) {
                SkUniqueCFRef<CTFontDescriptorRef> styledFallbackDesc =
                        create_descriptor(fallbackFamilyName.get(), style);
                if (styledFallbackDesc) {
                    SkUniqueCFRef<CTFontRef> styledFallbackFont(CTFontCreateWithFontDescriptor(
                            styledFallbackDesc.get(), 0, nullptr));
                    if (styledFallbackFont && has_character(styledFallbackFont.get(), character)) {
                        fallbackFont = std::move(styledFallbackFont);
                    }
                }
            }
        }

        return SkTypeface_Mac::Make(std::move(fallbackFont), OpszVariation(), nullptr);
    }

    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return this->makeFromStream(
                std::unique_ptr<SkStreamAsset>(new SkMemoryStream(std::move(data))), ttcIndex);
    }

    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                            int ttcIndex) const override {
        return this->makeFromStream(std::move(stream),
                                    SkFontArguments().setCollectionIndex(ttcIndex));
    }

    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                           const SkFontArguments& args) const override {
        return SkTypeface_Mac::MakeFromStream(std::move(stream), args);
    }

    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        sk_sp<SkData> data = SkData::MakeFromFileName(path);
        if (!data) {
            return nullptr;
        }
        return this->onMakeFromData(std::move(data), ttcIndex);
    }

    sk_sp<SkTypeface> onLegacyMakeTypeface(const char familyName[],
                                           SkFontStyle style) const override {
        if (familyName) {
            familyName = skia_rs_apple_ports_map_css_family_name(familyName);
        }

        sk_sp<SkTypeface> face = create_from_name(familyName, style);
        if (face) {
            return face;
        }

        static SkTypeface* gDefaultFace;
        static SkOnce lookupDefault;
        static const char FONT_DEFAULT_NAME[] = "Lucida Sans";
        lookupDefault([] {
            gDefaultFace = create_from_name(FONT_DEFAULT_NAME, SkFontStyle()).release();
        });
        return sk_ref_sp(gDefaultFace);
    }
};

// ============================================================================
// ScalerContext helpers
// ============================================================================

void sk_memset_rect32(uint32_t* ptr, uint32_t value, int width, int height, size_t rowBytes) {
    SkASSERT(width);
    SkASSERT(width * sizeof(uint32_t) <= rowBytes);

    if (width >= 32) {
        while (height) {
            SkOpts::memset32(ptr, value, width);
            ptr = reinterpret_cast<uint32_t*>(reinterpret_cast<char*>(ptr) + rowBytes);
            height -= 1;
        }
        return;
    }

    rowBytes -= width * sizeof(uint32_t);
    if (width >= 8) {
        while (height) {
            int w = width;
            do {
                *ptr++ = value; *ptr++ = value;
                *ptr++ = value; *ptr++ = value;
                *ptr++ = value; *ptr++ = value;
                *ptr++ = value; *ptr++ = value;
                w -= 8;
            } while (w >= 8);
            while (--w >= 0) {
                *ptr++ = value;
            }
            ptr = reinterpret_cast<uint32_t*>(reinterpret_cast<char*>(ptr) + rowBytes);
            height -= 1;
        }
    } else {
        while (height) {
            int w = width;
            do {
                *ptr++ = value;
            } while (--w > 0);
            ptr = reinterpret_cast<uint32_t*>(reinterpret_cast<char*>(ptr) + rowBytes);
            height -= 1;
        }
    }
}

CGAffineTransform MatrixToCGAffineTransform(const SkMatrix& matrix) {
    float m9[9];
    matrix.get9(m9);
    double aff[6];
    skia_rs_apple_ports_matrix_to_cg_affine(m9, aff);
    return CGAffineTransformMake(static_cast<CGFloat>(aff[0]),
                                 static_cast<CGFloat>(aff[1]),
                                 static_cast<CGFloat>(aff[2]),
                                 static_cast<CGFloat>(aff[3]),
                                 static_cast<CGFloat>(aff[4]),
                                 static_cast<CGFloat>(aff[5]));
}

CGColorRef CGColorForSkColor(CGColorSpaceRef rgbcs, SkColor bgra) {
    double rgba[4];
    skia_rs_apple_ports_cg_color_from_skcolor(bgra, rgba);
    CGFloat components[4] = {
            static_cast<CGFloat>(rgba[0]),
            static_cast<CGFloat>(rgba[1]),
            static_cast<CGFloat>(rgba[2]),
            static_cast<CGFloat>(rgba[3]),
    };
    return CGColorCreate(rgbcs, components);
}

struct PathSinkDeleter {
    void operator()(ApplePortsPathSink* s) const { skia_rs_apple_ports_path_sink_destroy(s); }
};

void ApplyCGPathElement(void* ctx, const CGPathElement* element) {
    auto* sink = static_cast<ApplePortsPathSink*>(ctx);
    const CGPoint* pts = element->points;
    double x0 = 0, y0 = 0, x1 = 0, y1 = 0, x2 = 0, y2 = 0;
    switch (element->type) {
        case kCGPathElementMoveToPoint:
        case kCGPathElementAddLineToPoint:
            x0 = static_cast<double>(pts[0].x);
            y0 = static_cast<double>(pts[0].y);
            break;
        case kCGPathElementAddQuadCurveToPoint:
            x0 = static_cast<double>(pts[0].x);
            y0 = static_cast<double>(pts[0].y);
            x1 = static_cast<double>(pts[1].x);
            y1 = static_cast<double>(pts[1].y);
            break;
        case kCGPathElementAddCurveToPoint:
            x0 = static_cast<double>(pts[0].x);
            y0 = static_cast<double>(pts[0].y);
            x1 = static_cast<double>(pts[1].x);
            y1 = static_cast<double>(pts[1].y);
            x2 = static_cast<double>(pts[2].x);
            y2 = static_cast<double>(pts[2].y);
            break;
        case kCGPathElementCloseSubpath:
            break;
        default:
            SkDEBUGFAIL("Unknown path element!");
            return;
    }
    skia_rs_apple_ports_path_sink_apply(
            sink, static_cast<uint32_t>(element->type), x0, y0, x1, y1, x2, y2);
}

}  // namespace

// ============================================================================
// Public / Internal CoreText FontMgr & Typeface APIs
// ============================================================================

sk_sp<SkFontMgr> SkFontMgr_New_CoreText(CTFontCollectionRef fontCollection) {
    return sk_make_sp<SkFontMgr_Mac>(fontCollection);
}

CTFontRef SkTypeface_GetCTFontRef(const SkTypeface* face) {
    return face ? (CTFontRef)face->internal_private_getCTFontRef() : nullptr;
}

sk_sp<SkTypeface> SkTypeface_Mac::Make(SkUniqueCFRef<CTFontRef> font,
                                       OpszVariation opszVariation,
                                       std::unique_ptr<SkStreamAsset> providedData) {
    static SkMutex gTFCacheMutex;
    static SkTypefaceCache gTFCache;

    SkASSERT(font);
    const bool isFromStream(providedData);

    auto makeTypeface = [&]() {
        SkUniqueCFRef<CTFontDescriptorRef> desc(CTFontCopyFontDescriptor(font.get()));
        SkFontStyle style = SkCTFontDescriptorGetSkFontStyle(desc.get(), isFromStream);
        CTFontSymbolicTraits traits = CTFontGetSymbolicTraits(font.get());
        bool isFixedPitch = SkToBool(traits & kCTFontMonoSpaceTrait);

        return sk_sp<SkTypeface>(new SkTypeface_Mac(std::move(font), style, isFixedPitch,
                                                    opszVariation, std::move(providedData)));
    };

    if (isFromStream) {
        return makeTypeface();
    }

    SkAutoMutexExclusive ama(gTFCacheMutex);
    sk_sp<SkTypeface> face = gTFCache.findByProcAndRef(find_by_CTFontRef, (void*)font.get());
    if (!face) {
        face = makeTypeface();
        if (face) {
            gTFCache.add(face);
        }
    }
    return face;
}

sk_sp<SkTypeface> SkMakeTypefaceFromCTFont(CTFontRef font) {
    CFRetain(font);
    return SkTypeface_Mac::Make(SkUniqueCFRef<CTFontRef>(font), OpszVariation(), nullptr);
}

CGFloat SkCTFontCTWeightForCSSWeight(int fontstyleWeight) {
    double nsWeights[11];
    copy_weight_mapping_to_double(SkCTFontGetNSFontWeightMapping(), nsWeights);
    return static_cast<CGFloat>(
            skia_rs_apple_ports_ct_weight_for_css_weight(fontstyleWeight, nsWeights));
}

CGFloat SkCTFontCTWidthForCSSWidth(int fontstyleWidth) {
    return static_cast<CGFloat>(skia_rs_apple_ports_ct_width_for_css_width(fontstyleWidth));
}

SkFontStyle SkCTFontDescriptorGetSkFontStyle(CTFontDescriptorRef desc, bool fromDataProvider) {
    SkUniqueCFRef<CFTypeRef> traits(CTFontDescriptorCopyAttribute(desc, kCTFontTraitsAttribute));
    CFDictionaryRef fontTraitsDict;
    if (!SkCFDynamicCast(traits.get(), &fontTraitsDict, "Font traits")) {
        return SkFontStyle();
    }

    CGFloat weight = 0, width = 0, slant = 0;
    if (!find_dict_CGFloat(fontTraitsDict, kCTFontWeightTrait, &weight)) {
        weight = 0;
    }
    if (!find_dict_CGFloat(fontTraitsDict, kCTFontWidthTrait, &width)) {
        width = 0;
    }
    if (!find_dict_CGFloat(fontTraitsDict, kCTFontSlantTrait, &slant)) {
        slant = 0;
    }

    double weights[11];
    if (fromDataProvider) {
        copy_weight_mapping_to_double(SkCTFontGetDataFontWeightMapping(), weights);
    } else {
        copy_weight_mapping_to_double(SkCTFontGetNSFontWeightMapping(), weights);
    }

    ApplePortsFontStyle rsStyle = skia_rs_apple_ports_style_from_ct_traits(
            static_cast<double>(weight),
            static_cast<double>(width),
            static_cast<double>(slant),
            weights);
    return from_rust_style(rsStyle);
}

// ============================================================================
// SkTypeface_Mac methods
// ============================================================================

void SkTypeface_Mac::getGlyphToUnicodeMap(SkSpan<SkUnichar> dstArray) const {
    SkUniqueCFRef<CTFontRef> ctFont =
            SkCTFontCreateExactCopy(fFontRef.get(), CTFontGetUnitsPerEm(fFontRef.get()),
                                    fOpszVariation);
    CFIndex glyphCount = std::min((size_t)CTFontGetGlyphCount(ctFont.get()), dstArray.size());
    populate_glyph_to_unicode(ctFont.get(), glyphCount, dstArray.data());
}

std::unique_ptr<SkAdvancedTypefaceMetrics> SkTypeface_Mac::onGetAdvancedMetrics() const {
    SkUniqueCFRef<CTFontRef> ctFont =
            SkCTFontCreateExactCopy(fFontRef.get(), CTFontGetUnitsPerEm(fFontRef.get()),
                                    fOpszVariation);

    std::unique_ptr<SkAdvancedTypefaceMetrics> info(new SkAdvancedTypefaceMetrics);

    CFArrayRef ctAxes = this->getVariationAxes();
    if (ctAxes && CFArrayGetCount(ctAxes) > 0) {
        info->fFlags |= SkAdvancedTypefaceMetrics::kVariable_FontFlag;
    }

    SkOTTableOS2_V4::Type fsType;
    if (sizeof(fsType) == this->getTableData(SkTEndian_SwapBE32(SkOTTableOS2::TAG),
                                             offsetof(SkOTTableOS2_V4, fsType),
                                             sizeof(fsType),
                                             &fsType)) {
        SkOTUtils::SetAdvancedTypefaceFlags(fsType, info.get());
    }

    constexpr SkFontTableTag glyf = SkSetFourByteTag('g', 'l', 'y', 'f');
    constexpr SkFontTableTag loca = SkSetFourByteTag('l', 'o', 'c', 'a');
    constexpr SkFontTableTag CFF  = SkSetFourByteTag('C', 'F', 'F', ' ');
    uint8_t fontType = skia_rs_apple_ports_classify_advanced_font_type(
            this->getTableSize(glyf) != 0,
            this->getTableSize(loca) != 0,
            this->getTableSize(CFF) != 0);
    info->fType = static_cast<SkAdvancedTypefaceMetrics::FontType>(fontType);
    if (info->fType == SkAdvancedTypefaceMetrics::kOther_Font) {
        return info;
    }

    CTFontSymbolicTraits symbolicTraits = CTFontGetSymbolicTraits(ctFont.get());
    if (symbolicTraits & kCTFontMonoSpaceTrait) {
        info->fStyle |= SkAdvancedTypefaceMetrics::kFixedPitch_Style;
    }
    if (symbolicTraits & kCTFontItalicTrait) {
        info->fStyle |= SkAdvancedTypefaceMetrics::kItalic_Style;
    }
    CTFontStylisticClass stylisticClass = symbolicTraits & kCTFontClassMaskTrait;
    if (stylisticClass >= kCTFontOldStyleSerifsClass && stylisticClass <= kCTFontSlabSerifsClass) {
        info->fStyle |= SkAdvancedTypefaceMetrics::kSerif_Style;
    } else if (stylisticClass & kCTFontScriptsClass) {
        info->fStyle |= SkAdvancedTypefaceMetrics::kScript_Style;
    }
    info->fItalicAngle = (int16_t)CTFontGetSlantAngle(ctFont.get());
    info->fAscent = (int16_t)CTFontGetAscent(ctFont.get());
    info->fDescent = (int16_t)CTFontGetDescent(ctFont.get());
    info->fCapHeight = (int16_t)CTFontGetCapHeight(ctFont.get());
    CGRect bbox = CTFontGetBoundingBox(ctFont.get());

    SkRect r;
    r.setLTRB(SkScalarFromCGFloat(SkCGRectGetMinX(bbox)),
              SkScalarFromCGFloat(SkCGRectGetMaxY(bbox)),
              SkScalarFromCGFloat(SkCGRectGetMaxX(bbox)),
              SkScalarFromCGFloat(SkCGRectGetMinY(bbox)));
    r.roundOut(&(info->fBBox));

    info->fStemV = 0;
    static const UniChar stem_chars[] = {'i', 'I', '!', '1'};
    constexpr size_t count = std::size(stem_chars);
    CGGlyph glyphs[count];
    CGRect boundingRects[count];
    if (CTFontGetGlyphsForCharacters(ctFont.get(), stem_chars, glyphs, count)) {
        CTFontGetBoundingRectsForGlyphs(
                ctFont.get(), kCTFontOrientationHorizontal, glyphs, boundingRects, count);
        double widths[count];
        for (size_t i = 0; i < count; ++i) {
            widths[i] = static_cast<double>(boundingRects[i].size.width);
        }
        info->fStemV = skia_rs_apple_ports_compute_stem_v(widths, count);
    }
    return info;
}

std::unique_ptr<SkStreamAsset> SkTypeface_Mac::onOpenStream(int* ttcIndex) const {
    *ttcIndex = 0;

    SkAutoSharedMutexExclusive sm(fStreamMutex);
    if (fStream) {
        return fStream->duplicate();
    }

    int numTables = this->countTables();
    SkTDArray<SkFontTableTag> tableTags;
    tableTags.resize(numTables);
    this->readTableTags(tableTags);

    SK_SFNT_ULONG fontType = skia_rs_apple_ports_resolve_sfnt_font_type(
            get_ct_font_format(fFontRef.get()),
            tableTags.begin(),
            static_cast<size_t>(numTables));

    SkTDArray<size_t> tableSizes;
    tableSizes.reserve(numTables);
    for (int tableIndex = 0; tableIndex < numTables; ++tableIndex) {
        *tableSizes.append() = this->getTableSize(tableTags[tableIndex]);
    }

    ApplePortsSfntHeaderLayout layout = skia_rs_apple_ports_compute_sfnt_header_layout(
            tableSizes.begin(), static_cast<size_t>(numTables));

    sk_sp<SkData> streamData = SkData::MakeZeroInitialized(layout.total_size);
    char* dataStart = static_cast<char*>(streamData->writable_data());
    char* dataPtr = dataStart;

    SkSFNTHeader* header = reinterpret_cast<SkSFNTHeader*>(dataPtr);
    header->fontType = fontType;
    header->numTables = SkEndian_SwapBE16(layout.num_tables);
    header->searchRange = SkEndian_SwapBE16(layout.search_range);
    header->entrySelector = SkEndian_SwapBE16(layout.entry_selector);
    header->rangeShift = SkEndian_SwapBE16(layout.range_shift);
    dataPtr += sizeof(SkSFNTHeader);

    SkSFNTHeader::TableDirectoryEntry* entry =
            reinterpret_cast<SkSFNTHeader::TableDirectoryEntry*>(dataPtr);
    dataPtr += sizeof(SkSFNTHeader::TableDirectoryEntry) * numTables;
    for (int tableIndex = 0; tableIndex < numTables; ++tableIndex) {
        size_t tableSize = tableSizes[tableIndex];
        size_t paddedSize = (tableSize + 3) & ~3;
        this->getTableData(tableTags[tableIndex], 0, tableSize, dataPtr);
        entry->tag = SkEndian_SwapBE32(tableTags[tableIndex]);
        uint32_t csum = skia_rs_apple_ports_calc_sfnt_table_checksum(
                reinterpret_cast<const uint8_t*>(dataPtr), paddedSize, tableSize);
        entry->checksum = SkEndian_SwapBE32(csum);
        entry->offset = SkEndian_SwapBE32(SkToU32(dataPtr - dataStart));
        entry->logicalLength = SkEndian_SwapBE32(SkToU32(tableSize));

        dataPtr += paddedSize;
        ++entry;
    }
    fStream = std::make_unique<SkMemoryStream>(std::move(streamData));
    return fStream->duplicate();
}

std::unique_ptr<SkStreamAsset> SkTypeface_Mac::onOpenExistingStream(int* ttcIndex) const {
    *ttcIndex = 0;
    SkAutoSharedMutexShared sm(fStreamMutex);
    return fStream ? fStream->duplicate() : nullptr;
}

bool SkTypeface_Mac::onGlyphMaskNeedsCurrentColor() const {
    return this->fHasColorGlyphs;
}

CFArrayRef SkTypeface_Mac::getVariationAxes() const {
    fInitVariationAxes([this] {
        SkUniqueCFRef<CTFontDescriptorRef> desc(CTFontCopyFontDescriptor(fFontRef.get()));
        SkUniqueCFRef<CFTypeRef> cf(
                CTFontDescriptorCopyAttribute(desc.get(), kCTFontVariationAxesAttribute));
        CFArrayRef array;
        if (cf && SkCFDynamicCast(cf.get(), &array, "Axes")) {
            fVariationAxes.reset(array);
            cf.release();
            return;
        }
        fVariationAxes.reset(CTFontCopyVariationAxes(fFontRef.get()));
    });
    return fVariationAxes.get();
}

int SkTypeface_Mac::onGetVariationDesignPosition(
        SkSpan<SkFontArguments::VariationPosition::Coordinate> coordinates) const {
    CFArrayRef ctAxes = this->getVariationAxes();
    if (!ctAxes) {
        return -1;
    }
    CFIndex axisCount = CFArrayGetCount(ctAxes);
    if (coordinates.size() < (size_t)axisCount) {
        return axisCount;
    }

    SkUniqueCFRef<CFDictionaryRef> ctVariation(CTFontCopyVariation(fFontRef.get()));
    if (!ctVariation) {
        return -1;
    }

    for (int i = 0; i < axisCount; ++i) {
        CFDictionaryRef axisInfoDict;
        if (!SkCFDynamicCast(CFArrayGetValueAtIndex(ctAxes, i), &axisInfoDict, "Axis")) {
            return -1;
        }

        int64_t tagLong;
        CFNumberRef tagNumber;
        CFTypeRef tag = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisIdentifierKey);
        if (!SkCFNumberDynamicCast(tag, &tagLong, &tagNumber, "Axis tag")) {
            return -1;
        }
        coordinates[i].axis = tagLong;

        CGFloat valueCGFloat;
        CFTypeRef value = CFDictionaryGetValue(ctVariation.get(), tagNumber);
        if (value) {
            if (!SkCFNumberDynamicCast(value, &valueCGFloat, nullptr, "Variation value")) {
                return -1;
            }
        } else {
            CFTypeRef def = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisDefaultValueKey);
            if (!SkCFNumberDynamicCast(def, &valueCGFloat, nullptr, "Axis default value")) {
                return -1;
            }
        }
        coordinates[i].value = SkScalarFromCGFloat(valueCGFloat);
    }
    return axisCount;
}

int SkTypeface_Mac::onGetUPEM() const {
    return CTFontGetUnitsPerEm(fFontRef.get());
}

SkTypeface::LocalizedStrings* SkTypeface_Mac::onCreateFamilyNameIterator() const {
    sk_sp<SkTypeface::LocalizedStrings> nameIter =
            SkOTUtils::LocalizedStrings_NameTable::MakeForFamilyNames(*this);
    if (!nameIter) {
        CFStringRef cfLanguageRaw;
        SkUniqueCFRef<CFStringRef> cfFamilyName(
                CTFontCopyLocalizedName(fFontRef.get(), kCTFontFamilyNameKey, &cfLanguageRaw));
        SkUniqueCFRef<CFStringRef> cfLanguage(cfLanguageRaw);

        SkString skLanguage;
        SkString skFamilyName;
        if (cfLanguage) {
            SkStringFromCFString(cfLanguage.get(), &skLanguage);
        } else {
            skLanguage = "und";
        }
        if (cfFamilyName) {
            SkStringFromCFString(cfFamilyName.get(), &skFamilyName);
        }

        nameIter = sk_make_sp<SkOTUtils::LocalizedStrings_SingleName>(skFamilyName, skLanguage);
    }
    return nameIter.release();
}

int SkTypeface_Mac::onGetTableTags(SkSpan<SkFontTableTag> tags) const {
    SkUniqueCFRef<CFArrayRef> cfArray(
            CTFontCopyAvailableTables(fFontRef.get(), kCTFontTableOptionNoOptions));
    if (!cfArray) {
        return 0;
    }
    const CFIndex count = CFArrayGetCount(cfArray.get());
    const CFIndex n = std::min(count, (CFIndex)tags.size());
    for (CFIndex i = 0; i < n; ++i) {
        uintptr_t fontTag = reinterpret_cast<uintptr_t>(CFArrayGetValueAtIndex(cfArray.get(), i));
        tags[i] = static_cast<SkFontTableTag>(fontTag);
    }
    return count;
}

size_t SkTypeface_Mac::onGetTableData(SkFontTableTag tag,
                                      size_t offset,
                                      size_t length,
                                      void* dstData) const {
    SkUniqueCFRef<CFDataRef> srcData = copy_table_from_font(fFontRef.get(), tag);
    if (!srcData) {
        return 0;
    }

    size_t srcSize = CFDataGetLength(srcData.get());
    if (offset >= srcSize) {
        return 0;
    }
    if (length > srcSize - offset) {
        length = srcSize - offset;
    }
    if (dstData) {
        memcpy(dstData, CFDataGetBytePtr(srcData.get()) + offset, length);
    }
    return length;
}

sk_sp<SkData> SkTypeface_Mac::onCopyTableData(SkFontTableTag tag) const {
    SkUniqueCFRef<CFDataRef> srcData = copy_table_from_font(fFontRef.get(), tag);
    if (!srcData) {
        return nullptr;
    }
    const UInt8* data = CFDataGetBytePtr(srcData.get());
    CFIndex length = CFDataGetLength(srcData.get());
    return SkData::MakeWithProc(
            data,
            length,
            [](const void*, void* ctx) { CFRelease((CFDataRef)ctx); },
            (void*)srcData.release());
}

std::unique_ptr<SkScalerContext> SkTypeface_Mac::onCreateScalerContext(
        const SkScalerContextEffects& effects, const SkDescriptor* desc) const {
    return std::make_unique<SkScalerContext_Mac>(*const_cast<SkTypeface_Mac*>(this), effects, desc);
}

void SkTypeface_Mac::onFilterRec(SkScalerContextRec* rec) const {
    rec->useStrokeForFakeBold();

#ifdef SK_GAMMA_APPLY_TO_A8
    constexpr bool kGammaApplyToA8 = true;
#else
    constexpr bool kGammaApplyToA8 = false;
#endif

    ApplePortsFilterRecIn in{
            static_cast<uint32_t>(rec->fFlags),
            static_cast<uint8_t>(rec->fMaskFormat),
            static_cast<uint8_t>(rec->getHinting()),
            rec->getLuminanceColor(),
            smooth_behavior_to_u32(SkCTFontGetSmoothBehavior()),
            fHasColorGlyphs,
            kGammaApplyToA8,
    };
    ApplePortsFilterRecOut out = skia_rs_apple_ports_filter_scaler_rec(in);
    rec->fFlags = static_cast<uint16_t>(out.flags);
    rec->fMaskFormat = static_cast<SkMask::Format>(out.mask_format);
    rec->setHinting(static_cast<SkFontHinting>(out.hinting));
    if (out.ignore_pre_blend) {
        rec->ignorePreBlend();
    } else if (out.set_luminance_and_zero_contrast) {
        rec->setLuminanceColor(out.luminance_color);
        rec->setContrast(0);
    }
}

void SkTypeface_Mac::onGetFamilyName(SkString* familyName) const {
    get_str(CTFontCopyFamilyName(fFontRef.get()), familyName);
}

bool SkTypeface_Mac::onGetPostScriptName(SkString* skPostScriptName) const {
    SkUniqueCFRef<CFStringRef> ctPostScriptName(CTFontCopyPostScriptName(fFontRef.get()));
    if (!ctPostScriptName) {
        return false;
    }
    if (skPostScriptName) {
        SkStringFromCFString(ctPostScriptName.get(), skPostScriptName);
    }
    return true;
}

void SkTypeface_Mac::onGetFontDescriptor(SkFontDescriptor* desc, bool* isLocalStream) const {
    SkString tmpStr;
    desc->setFamilyName(get_str(CTFontCopyFamilyName(fFontRef.get()), &tmpStr));
    desc->setFullName(get_str(CTFontCopyFullName(fFontRef.get()), &tmpStr));
    desc->setPostscriptName(get_str(CTFontCopyPostScriptName(fFontRef.get()), &tmpStr));
    desc->setStyle(this->fontStyle());
    desc->setFactoryId(FactoryId);
    *isLocalStream = fIsFromStream;
}

void SkTypeface_Mac::onCharsToGlyphs(SkSpan<const SkUnichar> uni, SkSpan<SkGlyphID> glyphs) const {
    SkASSERT(uni.size() == glyphs.size());
    const int count = SkToInt(uni.size());

    AutoSTMalloc<1024, UniChar> charStorage;
    UniChar* utf16 = charStorage.reset(2 * count);
    size_t srcCount = skia_rs_apple_ports_utf32_to_utf16(
            uni.data(), static_cast<size_t>(count), utf16, static_cast<size_t>(2 * count));

    AutoSTMalloc<1024, uint16_t> glyphStorage;
    uint16_t* macGlyphs = glyphs.data();
    if (srcCount > static_cast<size_t>(count)) {
        macGlyphs = glyphStorage.reset(srcCount);
    }

    CTFontGetGlyphsForCharacters(fFontRef.get(), utf16, macGlyphs, static_cast<CFIndex>(srcCount));

    if (srcCount > static_cast<size_t>(count)) {
        SkASSERT(glyphs.data() != macGlyphs);
        skia_rs_apple_ports_compact_surrogate_glyphs(
                utf16, srcCount, macGlyphs, srcCount, glyphs.data(), static_cast<size_t>(count));
    } else {
        SkASSERT(glyphs.data() == macGlyphs);
    }
}

int SkTypeface_Mac::onCountGlyphs() const {
    return SkToInt(CTFontGetGlyphCount(fFontRef.get()));
}

sk_sp<SkTypeface> SkTypeface_Mac::onMakeClone(const SkFontArguments& args) const {
    CTFontVariation ctVariation = ctvariation_from_SkFontArguments(
            fFontRef.get(), this->getVariationAxes(), args);

    SkUniqueCFRef<CTFontRef> ctVariant;
    if (ctVariation.variation) {
        SkUniqueCFRef<CFMutableDictionaryRef> attributes(
                CFDictionaryCreateMutable(kCFAllocatorDefault, 0,
                                          &kCFTypeDictionaryKeyCallBacks,
                                          &kCFTypeDictionaryValueCallBacks));

        CTFontRef ctFont = fFontRef.get();
        SkUniqueCFRef<CTFontRef> wrongOpszFont;
        if (ctVariation.wrongOpszVariation) {
            CFDictionarySetValue(attributes.get(),
                                 kCTFontVariationAttribute,
                                 ctVariation.wrongOpszVariation.get());
            SkUniqueCFRef<CTFontDescriptorRef> varDesc(
                    CTFontDescriptorCreateWithAttributes(attributes.get()));
            wrongOpszFont.reset(CTFontCreateCopyWithAttributes(ctFont, 0, nullptr, varDesc.get()));
            ctFont = wrongOpszFont.get();
        }

        CFDictionarySetValue(
                attributes.get(), kCTFontVariationAttribute, ctVariation.variation.get());
        SkUniqueCFRef<CTFontDescriptorRef> varDesc(
                CTFontDescriptorCreateWithAttributes(attributes.get()));
        ctVariant.reset(CTFontCreateCopyWithAttributes(ctFont, 0, nullptr, varDesc.get()));
    } else {
        ctVariant.reset((CTFontRef)CFRetain(fFontRef.get()));
    }
    if (!ctVariant) {
        return nullptr;
    }
    SkAutoSharedMutexShared sm(fStreamMutex);
    return SkTypeface_Mac::Make(std::move(ctVariant),
                                ctVariation.opsz,
                                fStream ? fStream->duplicate() : nullptr);
}

sk_sp<SkTypeface> SkTypeface_Mac::MakeFromStream(std::unique_ptr<SkStreamAsset> stream,
                                                 const SkFontArguments& args) {
    int ttcIndex = args.getCollectionIndex();
    if (ttcIndex != 0) {
        return nullptr;
    }

    sk_sp<SkData> data = skdata_from_skstreamasset(stream->duplicate());
    if (!data) {
        return nullptr;
    }
    SkUniqueCFRef<CTFontRef> ct = ctfont_from_skdata(std::move(data), ttcIndex);
    if (!ct) {
        return nullptr;
    }

    SkUniqueCFRef<CTFontRef> ctVariant;
    CTFontVariation ctVariation;
    if (args.getVariationDesignPosition().coordinateCount == 0) {
        ctVariant = std::move(ct);
    } else {
        SkUniqueCFRef<CFArrayRef> axes(CTFontCopyVariationAxes(ct.get()));
        ctVariation = ctvariation_from_SkFontArguments(ct.get(), axes.get(), args);

        if (ctVariation.variation) {
            SkUniqueCFRef<CFMutableDictionaryRef> attributes(
                    CFDictionaryCreateMutable(kCFAllocatorDefault, 0,
                                              &kCFTypeDictionaryKeyCallBacks,
                                              &kCFTypeDictionaryValueCallBacks));
            CFDictionaryAddValue(
                    attributes.get(), kCTFontVariationAttribute, ctVariation.variation.get());
            SkUniqueCFRef<CTFontDescriptorRef> varDesc(
                    CTFontDescriptorCreateWithAttributes(attributes.get()));
            ctVariant.reset(CTFontCreateCopyWithAttributes(ct.get(), 0, nullptr, varDesc.get()));
        } else {
            ctVariant = std::move(ct);
        }
    }
    if (!ctVariant) {
        return nullptr;
    }

    return SkTypeface_Mac::Make(std::move(ctVariant), ctVariation.opsz, std::move(stream));
}

int SkTypeface_Mac::onGetVariationDesignParameters(
        SkSpan<SkFontParameters::Variation::Axis> parameters) const {
    CFArrayRef ctAxes = this->getVariationAxes();
    if (!ctAxes) {
        return -1;
    }
    CFIndex axisCount = CFArrayGetCount(ctAxes);
    if (parameters.size() < (size_t)axisCount) {
        return axisCount;
    }

    static CFStringRef* kCTFontVariationAxisHiddenKeyPtr =
            static_cast<CFStringRef*>(dlsym(RTLD_DEFAULT, "kCTFontVariationAxisHiddenKey"));

    for (int i = 0; i < axisCount; ++i) {
        CFDictionaryRef axisInfoDict;
        if (!SkCFDynamicCast(CFArrayGetValueAtIndex(ctAxes, i), &axisInfoDict, "Axis")) {
            return -1;
        }

        int64_t tagLong;
        CFTypeRef tag = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisIdentifierKey);
        if (!SkCFNumberDynamicCast(tag, &tagLong, nullptr, "Axis tag")) {
            return -1;
        }

        double minDouble, maxDouble, defDouble;
        CFTypeRef min = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisMinimumValueKey);
        CFTypeRef max = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisMaximumValueKey);
        CFTypeRef def = CFDictionaryGetValue(axisInfoDict, kCTFontVariationAxisDefaultValueKey);
        if (!SkCFNumberDynamicCast(min, &minDouble, nullptr, "Axis min") ||
            !SkCFNumberDynamicCast(max, &maxDouble, nullptr, "Axis max") ||
            !SkCFNumberDynamicCast(def, &defDouble, nullptr, "Axis def")) {
            return -1;
        }

        SkFontParameters::Variation::Axis& skAxis = parameters[i];
        skAxis.tag = tagLong;
        skAxis.min = minDouble;
        skAxis.max = maxDouble;
        skAxis.def = defDouble;
        skAxis.setHidden(false);
        if (kCTFontVariationAxisHiddenKeyPtr) {
            CFTypeRef hidden =
                    CFDictionaryGetValue(axisInfoDict, *kCTFontVariationAxisHiddenKeyPtr);
            if (hidden) {
                CFBooleanRef hiddenBoolean;
                int hiddenInt;
                if (SkCFDynamicCast(hidden, &hiddenBoolean, nullptr)) {
                    skAxis.setHidden(CFBooleanGetValue(hiddenBoolean));
                } else if (SkCFNumberDynamicCast(hidden, &hiddenInt, nullptr, "Axis hidden")) {
                    skAxis.setHidden(hiddenInt);
                } else {
                    return -1;
                }
            }
        }
    }
    return axisCount;
}

// ============================================================================
// SkScalerContext_Mac methods
// ============================================================================

SkScalerContext_Mac::SkScalerContext_Mac(SkTypeface_Mac& typeface,
                                         const SkScalerContextEffects& effects,
                                         const SkDescriptor* desc)
        : INHERITED(typeface, effects, desc)
        , fOffscreen(fRec.fForegroundColor)
        , fDoSubPosition(SkToBool(fRec.fFlags & kSubpixelPositioning_Flag)) {
    CTFontRef ctFont = (CTFontRef)this->getTypeface()->internal_private_getCTFontRef();

    SkVector scale;
    SkMatrix skTransform;
    bool invertible = fRec.computeMatrices(
            SkScalerContextRec::PreMatrixScale::kVertical,
            &scale, &skTransform, nullptr, nullptr, nullptr);
    fTransform = MatrixToCGAffineTransform(skTransform);
    if (invertible) {
        fInvTransform = CGAffineTransformInvert(fTransform);
    } else {
        fInvTransform = fTransform;
    }

    CGFloat textSize = SkScalarToCGFloat(scale.y());
    fCTFont = SkCTFontCreateExactCopy(
            ctFont, textSize, static_cast<SkTypeface_Mac*>(this->getTypeface())->fOpszVariation);
    fCGFont.reset(CTFontCopyGraphicsFont(fCTFont.get(), nullptr));
}

SkScalerContext_Mac::Offscreen::Offscreen(SkColor foregroundColor)
        : fCG(nullptr)
        , fSKForegroundColor(foregroundColor)
        , fDoAA(false)
        , fDoLCD(false) {
    fSize.set(0, 0);
}

CGRGBPixel* SkScalerContext_Mac::Offscreen::getCG(const SkScalerContext_Mac& context,
                                                  const SkGlyph& glyph,
                                                  CGGlyph glyphID,
                                                  size_t* rowBytesPtr,
                                                  bool generateA8FromLCD) {
    if (!fRGBSpace) {
        fRGBSpace.reset(CGColorSpaceCreateDeviceRGB());
        fCGForegroundColor.reset(CGColorForSkColor(fRGBSpace.get(), fSKForegroundColor));
    }

    bool doAA = false;
    bool doLCD = false;
    skia_rs_apple_ports_decide_offscreen_aa_lcd(
            static_cast<uint8_t>(glyph.maskFormat()), generateA8FromLCD, &doAA, &doLCD);

    size_t rowBytes = fSize.fWidth * sizeof(CGRGBPixel);
    if (!fCG || fSize.fWidth < glyph.width() || fSize.fHeight < glyph.height()) {
        if (fSize.fWidth < glyph.width()) {
            fSize.fWidth = skia_rs_apple_ports_round_offscreen_size(glyph.width());
        }
        if (fSize.fHeight < glyph.height()) {
            fSize.fHeight = skia_rs_apple_ports_round_offscreen_size(glyph.height());
        }

        rowBytes = fSize.fWidth * sizeof(CGRGBPixel);
        void* image = fImageStorage.reset(rowBytes * fSize.fHeight);
        const CGImageAlphaInfo alpha = (glyph.isColor()) ? kCGImageAlphaPremultipliedFirst
                                                         : kCGImageAlphaNoneSkipFirst;
        const CGBitmapInfo bitmapInfo = kCGBitmapByteOrder32Host | (CGBitmapInfo)alpha;
        fCG.reset(CGBitmapContextCreate(image, fSize.fWidth, fSize.fHeight, 8, rowBytes,
                                        fRGBSpace.get(), bitmapInfo));

        CGContextSetAllowsFontSubpixelQuantization(fCG.get(), false);
        CGContextSetShouldSubpixelQuantizeFonts(fCG.get(), false);
        CGContextSetAllowsFontSubpixelPositioning(fCG.get(), true);
        CGContextSetShouldSubpixelPositionFonts(fCG.get(), true);
        CGContextSetTextDrawingMode(fCG.get(), kCGTextFill);

        if (SkMask::kARGB32_Format != glyph.maskFormat()) {
            CGContextSetGrayFillColor(fCG.get(), 0.0f, 1.0f);
        } else {
            CGContextSetFillColorWithColor(fCG.get(), fCGForegroundColor.get());
        }

        fDoAA = !doAA;
        fDoLCD = !doLCD;
        CGContextSetTextMatrix(fCG.get(), context.fTransform);
    }

    if (fDoAA != doAA) {
        CGContextSetShouldAntialias(fCG.get(), doAA);
        fDoAA = doAA;
    }
    if (fDoLCD != doLCD) {
        CGContextSetShouldSmoothFonts(fCG.get(), doLCD);
        fDoLCD = doLCD;
    }

    CGRGBPixel* image = static_cast<CGRGBPixel*>(fImageStorage.get());
    image += (fSize.fHeight - glyph.height()) * fSize.fWidth;

    uint32_t bgColor = (!glyph.isColor()) ? 0xFFFFFFFF : 0x00000000;
    sk_memset_rect32(image, bgColor, glyph.width(), glyph.height(), rowBytes);

    const double inv[6] = {
            static_cast<double>(context.fInvTransform.a),
            static_cast<double>(context.fInvTransform.b),
            static_cast<double>(context.fInvTransform.c),
            static_cast<double>(context.fInvTransform.d),
            static_cast<double>(context.fInvTransform.tx),
            static_cast<double>(context.fInvTransform.ty),
    };
    double drawX = 0.0, drawY = 0.0;
    skia_rs_apple_ports_compute_glyph_draw_point(glyph.left(),
                                                 glyph.top(),
                                                 glyph.height(),
                                                 context.fDoSubPosition,
                                                 glyph.getSubXFixed(),
                                                 glyph.getSubYFixed(),
                                                 inv,
                                                 &drawX,
                                                 &drawY);
    CGPoint point = CGPointMake(static_cast<CGFloat>(drawX), static_cast<CGFloat>(drawY));
    CTFontDrawGlyphs(context.fCTFont.get(), &glyphID, &point, 1, fCG.get());

    SkASSERT(rowBytesPtr);
    *rowBytesPtr = rowBytes;
    return image;
}

SkScalerContext::GlyphMetrics SkScalerContext_Mac::generateMetrics(const SkGlyph& glyph,
                                                                   SkArenaAlloc*) {
    GlyphMetrics mx(glyph.maskFormat());
    mx.neverRequestPath = static_cast<SkTypeface_Mac*>(this->getTypeface())->fHasColorGlyphs;

    const CGGlyph cgGlyph = (CGGlyph)glyph.getGlyphID();

    CGSize cgAdvance;
    CTFontGetAdvancesForGlyphs(
            fCTFont.get(), kCTFontOrientationHorizontal, &cgGlyph, &cgAdvance, 1);
    cgAdvance = CGSizeApplyAffineTransform(cgAdvance, fTransform);
    mx.advance.fX = SkFloatFromCGFloat(cgAdvance.width);
    mx.advance.fY = -SkFloatFromCGFloat(cgAdvance.height);

    CGRect cgBounds;
    CTFontGetBoundingRectsForGlyphs(
            fCTFont.get(), kCTFontOrientationHorizontal, &cgGlyph, &cgBounds, 1);
    cgBounds = CGRectApplyAffineTransform(cgBounds, fTransform);

    if (0 == cgAdvance.width && 0 == cgAdvance.height) {
        SkUniqueCFRef<CGPathRef> path(CTFontCreatePathForGlyph(fCTFont.get(), cgGlyph, nullptr));
        if (!path || CGPathIsEmpty(path.get())) {
            return mx;
        }
    }

    int32_t ltrb[4] = {0, 0, 0, 0};
    if (!skia_rs_apple_ports_compute_glyph_metrics_bounds(
                static_cast<double>(cgBounds.origin.x),
                static_cast<double>(cgBounds.origin.y),
                static_cast<double>(cgBounds.size.width),
                static_cast<double>(cgBounds.size.height),
                fDoSubPosition,
                glyph.getSubXFixed(),
                glyph.getSubYFixed(),
                ltrb)) {
        return mx;
    }

    mx.bounds.setLTRB(ltrb[0], ltrb[1], ltrb[2], ltrb[3]);
    return mx;
}

void SkScalerContext_Mac::generateImage(const SkGlyph& glyph, void* imageBuffer) {
    CGGlyph cgGlyph = SkTo<CGGlyph>(glyph.getGlyphID());
    bool requestSmooth = fRec.getHinting() != SkFontHinting::kNone;

    size_t cgRowBytes = 0;
    CGRGBPixel* cgPixels = fOffscreen.getCG(*this, glyph, cgGlyph, &cgRowBytes, requestSmooth);
    if (cgPixels == nullptr) {
        return;
    }

    const size_t width = static_cast<size_t>(glyph.width());
    const size_t height = static_cast<size_t>(glyph.height());
    const size_t cgStrideU32 = cgRowBytes / sizeof(CGRGBPixel);

    if (skia_rs_apple_ports_should_linearize_cg_pixels(
                static_cast<uint8_t>(glyph.maskFormat()),
                requestSmooth,
                smooth_behavior_to_u32(SkCTFontGetSmoothBehavior()))) {
        skia_rs_apple_ports_linearize_cg_pixels(cgPixels, width, height, cgStrideU32);
    }

    switch (glyph.maskFormat()) {
        case SkMask::kLCD16_Format: {
            const bool pre = fPreBlend.isApplicable();
            skia_rs_apple_ports_convert_cg_rgb_to_lcd16(
                    cgPixels,
                    cgStrideU32,
                    static_cast<uint16_t*>(imageBuffer),
                    glyph.rowBytes() / sizeof(uint16_t),
                    width,
                    height,
                    pre ? fPreBlend.fR : nullptr,
                    pre ? fPreBlend.fG : nullptr,
                    pre ? fPreBlend.fB : nullptr);
        } break;
        case SkMask::kA8_Format: {
            skia_rs_apple_ports_convert_cg_rgb_to_a8(
                    cgPixels,
                    cgStrideU32,
                    static_cast<uint8_t*>(imageBuffer),
                    glyph.rowBytes(),
                    width,
                    height,
                    fPreBlend.isApplicable() ? fPreBlend.fG : nullptr);
        } break;
        case SkMask::kBW_Format: {
            skia_rs_apple_ports_convert_cg_rgb_to_bw(
                    cgPixels,
                    cgStrideU32,
                    static_cast<uint8_t*>(imageBuffer),
                    glyph.rowBytes(),
                    width,
                    height);
        } break;
        case SkMask::kARGB32_Format: {
            skia_rs_apple_ports_convert_cg_rgb_to_argb32(
                    cgPixels,
                    cgStrideU32,
                    static_cast<uint32_t*>(imageBuffer),
                    glyph.rowBytes() / sizeof(SkPMColor),
                    width,
                    height,
                    SK_A32_SHIFT,
                    SK_R32_SHIFT,
                    SK_G32_SHIFT,
                    SK_B32_SHIFT);
        } break;
        default:
            SkDEBUGFAIL("unexpected mask format");
            break;
    }
}

std::optional<SkScalerContext::GeneratedPath>
SkScalerContext_Mac::generatePath(const SkGlyph& glyph) {
    float scaleX = 1.0f;
    float scaleY = 1.0f;
    skia_rs_apple_ports_compute_path_subpixel_scale(
            fDoSubPosition,
            static_cast<uint8_t>(this->computeAxisAlignmentForHText()),
            &scaleX,
            &scaleY);

    CGAffineTransform xform = fTransform;
    if (fDoSubPosition) {
        CGAffineTransform scale = CGAffineTransformMakeScale(
                SkScalarToCGFloat(scaleX), SkScalarToCGFloat(scaleY));
        xform = CGAffineTransformConcat(fTransform, scale);
    }

    CGGlyph cgGlyph = SkTo<CGGlyph>(glyph.getGlyphID());
    SkUniqueCFRef<CGPathRef> cgPath(CTFontCreatePathForGlyph(fCTFont.get(), cgGlyph, &xform));
    if (!cgPath) {
        return {};
    }

    std::unique_ptr<ApplePortsPathSink, PathSinkDeleter> sink(
            skia_rs_apple_ports_path_sink_create());
    CGPathApply(cgPath.get(), sink.get(), ApplyCGPathElement);

    SkPathBuilder builder;
    const size_t verbCount = skia_rs_apple_ports_path_sink_verb_count(sink.get());
    for (size_t i = 0; i < verbCount; ++i) {
        ApplePortsPathVerb v;
        if (!skia_rs_apple_ports_path_sink_get_verb(sink.get(), i, &v)) {
            continue;
        }
        switch (v.kind) {
            case 0: builder.moveTo(v.x0, v.y0); break;
            case 1: builder.lineTo(v.x0, v.y0); break;
            case 2: builder.quadTo(v.x0, v.y0, v.x1, v.y1); break;
            case 3: builder.cubicTo(v.x0, v.y0, v.x1, v.y1, v.x2, v.y2); break;
            case 4: builder.close(); break;
            default: break;
        }
    }

    if (fDoSubPosition) {
        SkMatrix m;
        m.setScale(SkScalarInvert(scaleX), SkScalarInvert(scaleY));
        builder.transform(m);
    }
    return {{builder.detach(), false}};
}

void SkScalerContext_Mac::generateFontMetrics(SkFontMetrics* metrics) {
    if (nullptr == metrics) {
        return;
    }

    CGRect theBounds = CTFontGetBoundingBox(fCTFont.get());

    metrics->fTop          = SkScalarFromCGFloat(-SkCGRectGetMaxY(theBounds));
    metrics->fAscent       = SkScalarFromCGFloat(-CTFontGetAscent(fCTFont.get()));
    metrics->fDescent      = SkScalarFromCGFloat(CTFontGetDescent(fCTFont.get()));
    metrics->fBottom       = SkScalarFromCGFloat(-SkCGRectGetMinY(theBounds));
    metrics->fLeading      = SkScalarFromCGFloat(CTFontGetLeading(fCTFont.get()));
    metrics->fAvgCharWidth = SkScalarFromCGFloat(SkCGRectGetWidth(theBounds));
    metrics->fXMin         = SkScalarFromCGFloat(SkCGRectGetMinX(theBounds));
    metrics->fXMax         = SkScalarFromCGFloat(SkCGRectGetMaxX(theBounds));
    metrics->fMaxCharWidth = metrics->fXMax - metrics->fXMin;
    metrics->fXHeight      = SkScalarFromCGFloat(CTFontGetXHeight(fCTFont.get()));
    metrics->fCapHeight    = SkScalarFromCGFloat(CTFontGetCapHeight(fCTFont.get()));
    metrics->fUnderlineThickness = SkScalarFromCGFloat(CTFontGetUnderlineThickness(fCTFont.get()));
    metrics->fUnderlinePosition  = -SkScalarFromCGFloat(CTFontGetUnderlinePosition(fCTFont.get()));
    metrics->fStrikeoutThickness = 0;
    metrics->fStrikeoutPosition  = 0;

    metrics->fFlags = 0;
    metrics->fFlags |= SkFontMetrics::kUnderlineThicknessIsValid_Flag;
    metrics->fFlags |= SkFontMetrics::kUnderlinePositionIsValid_Flag;

    CFArrayRef ctAxes = static_cast<SkTypeface_Mac*>(this->getTypeface())->getVariationAxes();
    if ((ctAxes && CFArrayGetCount(ctAxes) > 0) ||
        static_cast<SkTypeface_Mac*>(this->getTypeface())->fHasColorGlyphs) {
        metrics->fFlags |= SkFontMetrics::kBoundsInvalid_Flag;
    }

    sk_sp<SkData> os2 = this->getTypeface()->copyTableData(SkTEndian_SwapBE32(SkOTTableOS2::TAG));
    if (os2) {
        const double fontSize = static_cast<double>(CTFontGetSize(fCTFont.get()));
        const uint32_t upem = static_cast<uint32_t>(CTFontGetUnitsPerEm(fCTFont.get()));
        ApplePortsOs2MetricsPatch patch = skia_rs_apple_ports_parse_os2_font_metrics(
                static_cast<const uint8_t*>(os2->data()), os2->size(), fontSize, upem);
        if (patch.has_x_height) {
            metrics->fXHeight = patch.x_height;
        }
        if (patch.has_cap_height) {
            metrics->fCapHeight = patch.cap_height;
        }
        if (patch.has_strikeout_thickness) {
            metrics->fStrikeoutThickness = patch.strikeout_thickness;
            metrics->fFlags |= SkFontMetrics::kStrikeoutThicknessIsValid_Flag;
        }
        if (patch.has_strikeout_position) {
            metrics->fStrikeoutPosition = patch.strikeout_position;
            metrics->fFlags |= SkFontMetrics::kStrikeoutPositionIsValid_Flag;
        }
    }
}

#endif  // defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)
