/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `modules/skparagraph/` core files delegating all style,
// FontArguments, FontCollection, TypefaceFontProvider, ParagraphCache, and
// OneLineShaper logic to safe Rust (`skia-rs-paragraph-core`).

#include "include/core/SkColor.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "modules/skparagraph/include/DartTypes.h"
#include "modules/skparagraph/include/FontArguments.h"
#include "modules/skparagraph/include/FontCollection.h"
#include "modules/skparagraph/include/Paragraph.h"
#include "modules/skparagraph/include/ParagraphCache.h"
#include "modules/skparagraph/include/ParagraphStyle.h"
#include "modules/skparagraph/include/TextShadow.h"
#include "modules/skparagraph/include/TextStyle.h"
#include "modules/skparagraph/include/TypefaceFontProvider.h"
#include "modules/skparagraph/src/Iterators.h"
#include "modules/skparagraph/src/OneLineShaper.h"
#include "modules/skparagraph/src/ParagraphImpl.h"
#include "modules/skparagraph/src/Run.h"
#include "modules/skshaper/include/SkShaper_harfbuzz.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "src/rust_bridge/gen/skia_rs_paragraph_core.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <optional>
#include <string>
#include <unordered_set>
#include <utility>
#include <vector>

using namespace skia_private;

static_assert(sizeof(SkFontArguments::VariationPosition::Coordinate) == sizeof(SkiaRsParaVariationCoord));
static_assert(offsetof(SkFontArguments::VariationPosition::Coordinate, axis) == offsetof(SkiaRsParaVariationCoord, axis));
static_assert(offsetof(SkFontArguments::VariationPosition::Coordinate, value) == offsetof(SkiaRsParaVariationCoord, value));
static_assert(sizeof(SkFontArguments::Palette::Override) == sizeof(SkiaRsParaPaletteOverride));
static_assert(offsetof(SkFontArguments::Palette::Override, index) == offsetof(SkiaRsParaPaletteOverride, index));
static_assert(offsetof(SkFontArguments::Palette::Override, color) == offsetof(SkiaRsParaPaletteOverride, color));
static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t));
static_assert(sizeof(SkShaper::Feature) == sizeof(SkiaRsParaShaperFeature));
static_assert(offsetof(SkShaper::Feature, tag) == offsetof(SkiaRsParaShaperFeature, tag));
static_assert(offsetof(SkShaper::Feature, value) == offsetof(SkiaRsParaShaperFeature, value));
static_assert(offsetof(SkShaper::Feature, start) == offsetof(SkiaRsParaShaperFeature, start));
static_assert(offsetof(SkShaper::Feature, end) == offsetof(SkiaRsParaShaperFeature, end));
static_assert(sizeof(SkUnicode::BidiRegion) == sizeof(SkiaRsParaBidiRegion));
static_assert(offsetof(SkUnicode::BidiRegion, start) == offsetof(SkiaRsParaBidiRegion, start));
static_assert(offsetof(SkUnicode::BidiRegion, end) == offsetof(SkiaRsParaBidiRegion, end));
static_assert(offsetof(SkUnicode::BidiRegion, level) == offsetof(SkiaRsParaBidiRegion, level));

namespace {

#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)
const char* kColorEmojiFontMac = "Apple Color Emoji";
#else
const char* kColorEmojiLocale = "und-Zsye";
#endif

thread_local SkiaRsParaFontArgsView* gFontArgsCapture = nullptr;

inline SkiaRsParaFontStyle toRsFontStyle(const SkFontStyle& fs) {
    return {fs.weight(), fs.width(), static_cast<uint8_t>(fs.slant())};
}
inline SkiaRsParaTextShadow toRsShadow(const skia::textlayout::TextShadow& s) {
    return {s.fColor, s.fOffset.fX, s.fOffset.fY, s.fBlurSigma};
}
inline SkiaRsParaDecoration toRsDecoration(const skia::textlayout::Decoration& d) {
    return {static_cast<uint32_t>(d.fType), static_cast<uint32_t>(d.fMode), d.fColor,
            static_cast<uint32_t>(d.fStyle), d.fThicknessMultiplier};
}
inline SkiaRsParaPlaceholderStyle toRsPlaceholderStyle(const skia::textlayout::PlaceholderStyle& p) {
    return {p.fWidth, p.fHeight, static_cast<uint8_t>(p.fAlignment),
            static_cast<uint8_t>(p.fBaseline), p.fBaselineOffset};
}

inline SkiaRsParaFontArgsView extractFontArgsView(const skia::textlayout::FontArguments& args) {
    SkiaRsParaFontArgsView view{};
    SkiaRsParaFontArgsView* prev = gFontArgsCapture;
    gFontArgsCapture = &view;
    (void)args.CloneTypeface(nullptr);
    gFontArgsCapture = prev;
    return view;
}

inline SkiaRsParaFontArgsView extractOptFontArgsView(
        const std::optional<skia::textlayout::FontArguments>& optArgs) {
    if (!optArgs.has_value()) {
        return SkiaRsParaFontArgsView{};
    }
    return extractFontArgsView(optArgs.value());
}

inline void fillFamilySlices(const std::vector<SkString>& families,
                             STArray<4, SkiaRsParaSlice, true>& out) {
    out.clear();
    out.reserve_exact(SkToInt(families.size()));
    for (const SkString& f : families) {
        out.push_back({reinterpret_cast<const uint8_t*>(f.c_str()), f.size()});
    }
}

inline uint64_t typefaceToHandle(const sk_sp<SkTypeface>& tf) {
    return static_cast<uint64_t>(reinterpret_cast<uintptr_t>(tf.get()));
}
inline SkTypeface* handleToTypeface(uint64_t h) {
    return reinterpret_cast<SkTypeface*>(static_cast<uintptr_t>(h));
}

struct TextStyleViewStorage {
    STArray<4, SkiaRsParaSlice, true> families;
    STArray<4, SkiaRsParaTextShadow, true> shadows;
    std::vector<skia::textlayout::FontFeature> featuresOwned;
    STArray<4, SkiaRsParaFontFeatureView, true> featureViews;
    SkString localeOwned;
    SkiaRsParaTextStyleView view{};

    void populate(const skia::textlayout::TextStyle& ts,
                  float rawHeight,
                  bool heightOverride,
                  const std::vector<skia::textlayout::TextShadow>* directShadows,
                  const std::vector<skia::textlayout::FontFeature>* directFeatures,
                  const SkString* directLocale) {
        fillFamilySlices(ts.getFontFamilies(), families);
        shadows.clear();
        if (directShadows) {
            for (const auto& s : *directShadows) shadows.push_back(toRsShadow(s));
        } else if (ts.getShadowNumber() > 0) {
            for (const auto& s : ts.getShadows()) shadows.push_back(toRsShadow(s));
        }
        featureViews.clear();
        const std::vector<skia::textlayout::FontFeature>* featsPtr = directFeatures;
        if (!featsPtr && ts.getFontFeatureNumber() > 0) {
            featuresOwned = ts.getFontFeatures();
            featsPtr = &featuresOwned;
        }
        if (featsPtr) {
            for (const auto& ff : *featsPtr) {
                featureViews.push_back({reinterpret_cast<const uint8_t*>(ff.fName.c_str()),
                                        ff.fName.size(), ff.fValue});
            }
        }
        const SkString* loc = directLocale;
        if (!loc) {
            localeOwned = ts.getLocale();
            loc = &localeOwned;
        }
        view.is_placeholder = ts.isPlaceholder();
        view.color = ts.getColor();
        view.decoration = toRsDecoration(ts.getDecoration());
        view.font_style = toRsFontStyle(ts.getFontStyle());
        view.families_ptr = families.data();
        view.families_len = static_cast<size_t>(families.size());
        view.letter_spacing = ts.getLetterSpacing();
        view.word_spacing = ts.getWordSpacing();
        view.height = rawHeight;
        view.height_override = heightOverride;
        view.half_leading = ts.getHalfLeading();
        view.baseline_shift = ts.getBaselineShift();
        view.font_size = ts.getFontSize();
        view.edging = static_cast<uint8_t>(ts.getFontEdging());
        view.hinting = static_cast<uint8_t>(ts.getFontHinting());
        view.subpixel = ts.getSubpixel();
        view.locale_ptr = reinterpret_cast<const uint8_t*>(loc->c_str());
        view.locale_len = loc->size();
        view.has_foreground = ts.hasForeground();
        view.has_background = ts.hasBackground();
        view.shadows_ptr = shadows.data();
        view.shadows_len = static_cast<size_t>(shadows.size());
        view.features_ptr = featureViews.data();
        view.features_len = static_cast<size_t>(featureViews.size());
        view.font_args = extractOptFontArgsView(ts.getFontArguments());
    }
};

inline SkiaRsParaEmojiCallbacks makeEmojiCallbacks(SkUnicode* unicode) {
    return {
            unicode,
            [](void* ctx, int32_t cp) { return static_cast<SkUnicode*>(ctx)->isEmoji(cp); },
            [](void* ctx, int32_t cp) { return static_cast<SkUnicode*>(ctx)->isEmojiComponent(cp); },
            [](void* ctx, int32_t cp) { return static_cast<SkUnicode*>(ctx)->isRegionalIndicator(cp); },
    };
}

}  // namespace

// ============================================================================
// 1. FontArguments
// ============================================================================

namespace std {
size_t hash<skia::textlayout::FontArguments>::operator()(
        const skia::textlayout::FontArguments& args) const {
    SkiaRsParaFontArgsView view{
            true, args.fCollectionIndex,
            reinterpret_cast<const SkiaRsParaVariationCoord*>(args.fCoordinates.data()),
            args.fCoordinates.size(), args.fPaletteIndex,
            reinterpret_cast<const SkiaRsParaPaletteOverride*>(args.fPaletteOverrides.data()),
            args.fPaletteOverrides.size()};
    return skia_rs_para_core_font_args_hash(&view);
}
}  // namespace std

namespace skia::textlayout {

FontArguments::FontArguments(const SkFontArguments& args)
        : fCollectionIndex(args.getCollectionIndex())
        , fCoordinates(args.getVariationDesignPosition().coordinates,
                       args.getVariationDesignPosition().coordinates +
                               args.getVariationDesignPosition().coordinateCount)
        , fPaletteIndex(args.getPalette().index)
        , fPaletteOverrides(args.getPalette().overrides,
                            args.getPalette().overrides + args.getPalette().overrideCount) {}

bool operator==(const FontArguments& a, const FontArguments& b) {
    SkiaRsParaFontArgsView va{true, a.fCollectionIndex,
                              reinterpret_cast<const SkiaRsParaVariationCoord*>(a.fCoordinates.data()),
                              a.fCoordinates.size(), a.fPaletteIndex,
                              reinterpret_cast<const SkiaRsParaPaletteOverride*>(a.fPaletteOverrides.data()),
                              a.fPaletteOverrides.size()};
    SkiaRsParaFontArgsView vb{true, b.fCollectionIndex,
                              reinterpret_cast<const SkiaRsParaVariationCoord*>(b.fCoordinates.data()),
                              b.fCoordinates.size(), b.fPaletteIndex,
                              reinterpret_cast<const SkiaRsParaPaletteOverride*>(b.fPaletteOverrides.data()),
                              b.fPaletteOverrides.size()};
    return skia_rs_para_core_font_args_eq(&va, &vb);
}

bool operator!=(const FontArguments& a, const FontArguments& b) { return !(a == b); }

sk_sp<SkTypeface> FontArguments::CloneTypeface(const sk_sp<SkTypeface>& typeface) const {
    if (!typeface && gFontArgsCapture) {
        gFontArgsCapture->has_args = true;
        gFontArgsCapture->collection_index = fCollectionIndex;
        gFontArgsCapture->coords_ptr = reinterpret_cast<const SkiaRsParaVariationCoord*>(fCoordinates.data());
        gFontArgsCapture->coords_len = fCoordinates.size();
        gFontArgsCapture->palette_index = fPaletteIndex;
        gFontArgsCapture->overrides_ptr = reinterpret_cast<const SkiaRsParaPaletteOverride*>(fPaletteOverrides.data());
        gFontArgsCapture->overrides_len = fPaletteOverrides.size();
        return nullptr;
    }
    SkFontArguments args;
    args.setCollectionIndex(fCollectionIndex);
    args.setVariationDesignPosition({fCoordinates.data(), static_cast<int>(fCoordinates.size())});
    args.setPalette({fPaletteIndex, fPaletteOverrides.data(), static_cast<int>(fPaletteOverrides.size())});
    return typeface->makeClone(args);
}

// ============================================================================
// 2. TextShadow
// ============================================================================

TextShadow::TextShadow() = default;
TextShadow::TextShadow(SkColor color, SkPoint offset, double blurSigma)
        : fColor(color), fOffset(offset), fBlurSigma(blurSigma) {}
bool TextShadow::operator==(const TextShadow& other) const {
    return skia_rs_para_core_text_shadow_eq(toRsShadow(*this), toRsShadow(other));
}
bool TextShadow::operator!=(const TextShadow& other) const { return !(*this == other); }
bool TextShadow::hasShadow() const {
    return skia_rs_para_core_text_shadow_has_shadow(toRsShadow(*this));
}

// ============================================================================
// 3. ParagraphStyle & StrutStyle
// ============================================================================

StrutStyle::StrutStyle() {
    auto d = skia_rs_para_core_strut_defaults();
    fFontStyle = SkFontStyle(d.font_style.weight, d.font_style.width,
                             static_cast<SkFontStyle::Slant>(d.font_style.slant));
    fFontSize = d.font_size;
    fHeight = d.height;
    fLeading = d.leading;
    fForceHeight = d.force_height;
    fHeightOverride = d.height_override;
    fHalfLeading = d.half_leading;
    fEnabled = d.enabled;
}

ParagraphStyle::ParagraphStyle() {
    auto d = skia_rs_para_core_paragraph_style_defaults();
    fTextAlign = static_cast<TextAlign>(d.text_align);
    fTextDirection = static_cast<TextDirection>(d.text_direction);
    fLinesLimit = d.lines_limit;
    fHeight = d.height;
    fTextHeightBehavior = static_cast<TextHeightBehavior>(d.text_height_behavior);
    fHintingIsOn = d.hinting_is_on;
    fReplaceTabCharacters = d.replace_tab_characters;
    fFakeMissingFontStyles = d.fake_missing_font_styles;
}

void ParagraphStyle::setSoftHyphenString(const std::u16string& value) {
    SkiaRsParaBytes out{};
    if (skia_rs_para_core_utf16_to_utf8(
                reinterpret_cast<const uint16_t*>(value.data()), value.size(), &out)) {
        fSoftHyphenString = SkString(reinterpret_cast<const char*>(out.ptr), out.len);
        skia_rs_para_core_free_bytes(out);
    } else {
        fSoftHyphenString = SkString();
    }
}

TextAlign ParagraphStyle::effective_align() const {
    return static_cast<TextAlign>(skia_rs_para_core_effective_align(
            static_cast<uint8_t>(fTextAlign), static_cast<uint8_t>(fTextDirection)));
}

// ============================================================================
// 4. TextStyle & PlaceholderStyle
// ============================================================================

const std::vector<SkString>* TextStyle::kDefaultFontFamilies =
        new std::vector<SkString>{SkString(DEFAULT_FONT_FAMILY)};

TextStyle TextStyle::cloneForPlaceholder() {
    TextStyle result;
    result.fColor = fColor;
    result.fFontSize = fFontSize;
    result.fFontFamilies = fFontFamilies;
    result.fDecoration = fDecoration;
    result.fHasBackground = fHasBackground;
    result.fHasForeground = fHasForeground;
    result.fBackground = fBackground;
    result.fForeground = fForeground;
    result.fHeightOverride = fHeightOverride;
    result.fIsPlaceholder = true;
    result.fFontFeatures = fFontFeatures;
    result.fHalfLeading = fHalfLeading;
    result.fBaselineShift = fBaselineShift;
    result.fFontArguments = fFontArguments;
    return result;
}

bool TextStyle::equals(const TextStyle& other) const {
    TextStyleViewStorage sa, sb;
    sa.populate(*this, fHeight, fHeightOverride, &fTextShadows, &fFontFeatures, &fLocale);
    sb.populate(other, other.fHeight, other.fHeightOverride, &other.fTextShadows,
                &other.fFontFeatures, &other.fLocale);
    return skia_rs_para_core_text_style_equals(
            &sa.view, &sb.view, fForeground == other.fForeground, fBackground == other.fBackground);
}

bool TextStyle::equalsByFonts(const TextStyle& that) const {
    TextStyleViewStorage sa, sb;
    sa.populate(*this, fHeight, fHeightOverride, &fTextShadows, &fFontFeatures, &fLocale);
    sb.populate(that, that.fHeight, that.fHeightOverride, &that.fTextShadows,
                &that.fFontFeatures, &that.fLocale);
    return skia_rs_para_core_text_style_equals_by_fonts(&sa.view, &sb.view);
}

bool TextStyle::matchOneAttribute(StyleType styleType, const TextStyle& other) const {
    if (styleType == kNone) {
        SkASSERT(false);
        return false;
    }
    // Zero-allocation fast path for simple style attributes.
    if (styleType != kAllAttributes && styleType != kFont) {
        SkiaRsParaTextStyleView va{}, vb{};
        STArray<4, SkiaRsParaTextShadow, true> sha, shb;
        va.color = fColor;
        vb.color = other.fColor;
        va.has_foreground = fHasForeground;
        vb.has_foreground = other.fHasForeground;
        va.has_background = fHasBackground;
        vb.has_background = other.fHasBackground;
        va.decoration = toRsDecoration(fDecoration);
        vb.decoration = toRsDecoration(other.fDecoration);
        va.letter_spacing = fLetterSpacing;
        vb.letter_spacing = other.fLetterSpacing;
        va.word_spacing = fWordSpacing;
        vb.word_spacing = other.fWordSpacing;
        if (styleType == kShadow) {
            for (const auto& s : fTextShadows) sha.push_back(toRsShadow(s));
            for (const auto& s : other.fTextShadows) shb.push_back(toRsShadow(s));
            va.shadows_ptr = sha.data();
            va.shadows_len = static_cast<size_t>(sha.size());
            vb.shadows_ptr = shb.data();
            vb.shadows_len = static_cast<size_t>(shb.size());
        }
        const bool fgEq = (styleType == kForeground && fHasForeground && other.fHasForeground)
                                  ? (fForeground == other.fForeground)
                                  : false;
        const bool bgEq = (styleType == kBackground && fHasBackground && other.fHasBackground)
                                  ? (fBackground == other.fBackground)
                                  : false;
        return skia_rs_para_core_text_style_match_one_attribute(
                static_cast<uint8_t>(styleType), &va, &vb, fgEq, bgEq);
    }
    TextStyleViewStorage sa, sb;
    sa.populate(*this, fHeight, fHeightOverride, &fTextShadows, &fFontFeatures, &fLocale);
    sb.populate(other, other.fHeight, other.fHeightOverride, &other.fTextShadows,
                &other.fFontFeatures, &other.fLocale);
    return skia_rs_para_core_text_style_match_one_attribute(
            static_cast<uint8_t>(styleType), &sa.view, &sb.view,
            fForeground == other.fForeground, fBackground == other.fBackground);
}

void TextStyle::getFontMetrics(SkFontMetrics* metrics) const {
    SkFont font(fTypeface, fFontSize);
    font.setEdging(fEdging);
    font.setSubpixel(fSubpixel);
    font.setHinting(fHinting);
    font.getMetrics(metrics);
    skia_rs_para_core_text_style_adjust_metrics(
            metrics->fAscent, metrics->fDescent, metrics->fLeading, fFontSize, fHeight,
            fHeightOverride, fHalfLeading, fBaselineShift, &metrics->fAscent, &metrics->fDescent);
}

void TextStyle::setFontArguments(const std::optional<SkFontArguments>& args) {
    if (!args) {
        fFontArguments.reset();
    } else {
        fFontArguments.emplace(*args);
    }
}

bool PlaceholderStyle::equals(const PlaceholderStyle& other) const {
    return skia_rs_para_core_placeholder_style_equals(
            toRsPlaceholderStyle(*this), toRsPlaceholderStyle(other));
}

// ============================================================================
// 5. TypefaceFontProvider & TypefaceFontStyleSet
// ============================================================================

int TypefaceFontProvider::onCountFamilies() const { return fRegisteredFamilies.size(); }

void TypefaceFontProvider::onGetFamilyName(int index, SkString* familyName) const {
    SkASSERT((unsigned)index < fRegisteredFamilies.size());
    familyName->set(fFamilyNames[index]);
}

sk_sp<SkFontStyleSet> TypefaceFontProvider::onMatchFamily(const char familyName[]) const {
    if (!familyName) return nullptr;
    auto found = fRegisteredFamilies.find(familyName);
    return found != fRegisteredFamilies.end() ? found->second : nullptr;
}

sk_sp<SkFontStyleSet> TypefaceFontProvider::onCreateStyleSet(int index) const {
    SkASSERT((unsigned)index < fRegisteredFamilies.size());
    auto found = fRegisteredFamilies.find(fFamilyNames[index]);
    return found != fRegisteredFamilies.end() ? found->second : nullptr;
}

sk_sp<SkTypeface> TypefaceFontProvider::onMatchFamilyStyle(const char familyName[],
                                                           const SkFontStyle& pattern) const {
    sk_sp<SkFontStyleSet> sset(this->matchFamily(familyName));
    return sset ? sset->matchStyle(pattern) : nullptr;
}

size_t TypefaceFontProvider::registerTypeface(sk_sp<SkTypeface> typeface) {
    if (!typeface) return 0;
    SkString familyName;
    typeface->getFamilyName(&familyName);
    return registerTypeface(std::move(typeface), std::move(familyName));
}

size_t TypefaceFontProvider::registerTypeface(sk_sp<SkTypeface> typeface,
                                              const SkString& familyName) {
    if (familyName.size() == 0) return 0;
    auto fname = familyName.c_str();
    auto found = fRegisteredFamilies.find(fname);
    if (found == fRegisteredFamilies.end()) {
        auto val = fRegisteredFamilies[fname] = sk_make_sp<TypefaceFontStyleSet>(familyName);
        fFamilyNames.emplace_back(fname);
        val->appendTypeface(std::move(typeface));
    } else {
        found->second->appendTypeface(std::move(typeface));
    }
    return 1;
}

sk_sp<SkTypeface> TypefaceFontProvider::onLegacyMakeTypeface(const char familyName[],
                                                             SkFontStyle style) const {
    if (familyName) {
        if (auto m = this->matchFamilyStyle(familyName, style)) return m;
    }
    if (this->countFamilies() == 0) return nullptr;
    auto defaultFamily = this->createStyleSet(0);
    return defaultFamily ? defaultFamily->matchStyle(style) : nullptr;
}

TypefaceFontStyleSet::TypefaceFontStyleSet(const SkString& familyName) : fFamilyName(familyName) {}
int TypefaceFontStyleSet::count() { return fStyles.size(); }

void TypefaceFontStyleSet::getStyle(int index, SkFontStyle* style, SkString* name) {
    SkASSERT(index < fStyles.size());
    if (style) *style = fStyles[index]->fontStyle();
    if (name) *name = fFamilyName;
}

sk_sp<SkTypeface> TypefaceFontStyleSet::createTypeface(int index) {
    SkASSERT(index < fStyles.size());
    return fStyles[index];
}

sk_sp<SkTypeface> TypefaceFontStyleSet::matchStyle(const SkFontStyle& pattern) {
    if (fStyles.empty()) return nullptr;
    STArray<8, SkiaRsParaFontStyle, true> candidates;
    candidates.reserve_exact(SkToInt(fStyles.size()));
    for (const auto& tf : fStyles) candidates.push_back(toRsFontStyle(tf->fontStyle()));
    size_t bestIdx = 0;
    return skia_rs_para_core_css3_match_best_index(
                   toRsFontStyle(pattern), candidates.data(), static_cast<size_t>(candidates.size()),
                   &bestIdx)
                   ? this->createTypeface(static_cast<int>(bestIdx))
                   : nullptr;
}

void TypefaceFontStyleSet::appendTypeface(sk_sp<SkTypeface> typeface) {
    if (typeface) fStyles.emplace_back(std::move(typeface));
}

// ============================================================================
// 6. FontCollection
// ============================================================================

struct FontCollection::FaceCache {
    mutable SkMutex fMutex;
    FaceCacheCore* fRust SK_GUARDED_BY(fMutex);

    FaceCache() : fRust(skia_rs_para_core_face_cache_new()) {}
    ~FaceCache() {
        reset();
        skia_rs_para_core_face_cache_free(fRust);
    }

    std::optional<std::vector<sk_sp<SkTypeface>>> find(
            const std::vector<SkString>& familyNames,
            SkFontStyle fontStyle,
            const std::optional<FontArguments>& fontArgs) {
        STArray<4, SkiaRsParaSlice, true> slices;
        fillFamilySlices(familyNames, slices);
        auto argsView = extractOptFontArgsView(fontArgs);
        std::vector<sk_sp<SkTypeface>> result;
        {
            SkAutoMutexExclusive lock(fMutex);
            if (!skia_rs_para_core_face_cache_find_cb(
                        fRust, slices.data(), static_cast<size_t>(slices.size()),
                        toRsFontStyle(fontStyle), &argsView,
                        [](void* ctx, const uint64_t* ptr, size_t len) {
                            auto* dst = static_cast<std::vector<sk_sp<SkTypeface>>*>(ctx);
                            dst->reserve(len);
                            for (size_t i = 0; i < len; ++i) {
                                dst->emplace_back(sk_ref_sp(handleToTypeface(ptr[i])));
                            }
                        },
                        &result)) {
                return std::nullopt;
            }
        }
        return result;
    }

    std::vector<sk_sp<SkTypeface>> insertIfAbsent(
            const std::vector<SkString>& familyNames,
            SkFontStyle fontStyle,
            const std::optional<FontArguments>& fontArgs,
            const std::vector<sk_sp<SkTypeface>>& typefaces) {
        STArray<4, SkiaRsParaSlice, true> slices;
        fillFamilySlices(familyNames, slices);
        auto argsView = extractOptFontArgsView(fontArgs);
        STArray<4, uint64_t, true> handles;
        handles.reserve_exact(SkToInt(typefaces.size()));
        for (const auto& tf : typefaces) handles.push_back(typefaceToHandle(tf));
        std::vector<sk_sp<SkTypeface>> result;
        {
            SkAutoMutexExclusive lock(fMutex);
            bool inserted = skia_rs_para_core_face_cache_insert_if_absent_cb(
                    fRust, slices.data(), static_cast<size_t>(slices.size()),
                    toRsFontStyle(fontStyle), &argsView, handles.data(),
                    static_cast<size_t>(handles.size()),
                    [](void* ctx, const uint64_t* ptr, size_t len) {
                        auto* dst = static_cast<std::vector<sk_sp<SkTypeface>>*>(ctx);
                        dst->reserve(len);
                        for (size_t i = 0; i < len; ++i) {
                            dst->emplace_back(sk_ref_sp(handleToTypeface(ptr[i])));
                        }
                    },
                    &result);
            if (inserted) {
                for (const auto& tf : typefaces) SkSafeRef(tf.get());
                result = typefaces;
            }
        }
        return result;
    }

    void reset() {
        SkiaRsParaU64s drained{};
        {
            SkAutoMutexExclusive lock(fMutex);
            skia_rs_para_core_face_cache_reset(fRust, &drained);
        }
        for (size_t i = 0; i < drained.len; ++i) SkSafeUnref(handleToTypeface(drained.ptr[i]));
        skia_rs_para_core_free_u64s(drained);
    }
};

struct FontCollection::VariationCache {
    mutable SkMutex fMutex;
    VariationCacheCore* fRust SK_GUARDED_BY(fMutex);

    VariationCache() : fRust(skia_rs_para_core_variation_cache_new()) {}
    ~VariationCache() {
        reset();
        skia_rs_para_core_variation_cache_free(fRust);
    }

    std::optional<sk_sp<SkTypeface>> find(SkTypefaceID id, const FontArguments& args) {
        auto argsView = extractFontArgsView(args);
        uint64_t h = 0;
        SkAutoMutexExclusive lock(fMutex);
        if (!skia_rs_para_core_variation_cache_find(fRust, id, &argsView, &h)) return std::nullopt;
        return sk_ref_sp(handleToTypeface(h));
    }

    sk_sp<SkTypeface> insertIfAbsent(SkTypefaceID id, const FontArguments& args, sk_sp<SkTypeface> clone) {
        auto argsView = extractFontArgsView(args);
        uint64_t canonical = 0;
        SkAutoMutexExclusive lock(fMutex);
        if (skia_rs_para_core_variation_cache_insert_if_absent(
                    fRust, id, &argsView, typefaceToHandle(clone), &canonical)) {
            SkSafeRef(clone.get());
            return clone;
        }
        return sk_ref_sp(handleToTypeface(canonical));
    }

    void reset() {
        SkiaRsParaU64s drained{};
        {
            SkAutoMutexExclusive lock(fMutex);
            skia_rs_para_core_variation_cache_reset(fRust, &drained);
        }
        for (size_t i = 0; i < drained.len; ++i) SkSafeUnref(handleToTypeface(drained.ptr[i]));
        skia_rs_para_core_free_u64s(drained);
    }
};

struct FontCollection::FallbackCache {
    SkMutex fMutex;
    FallbackCacheCore* fRust SK_GUARDED_BY(fMutex);

    FallbackCache() : fRust(skia_rs_para_core_fallback_cache_new()) {}
    ~FallbackCache() {
        reset();
        skia_rs_para_core_fallback_cache_free(fRust);
    }

    std::optional<sk_sp<SkTypeface>> find(SkUnichar unicode, bool emoji,
                                          const std::vector<SkString>& families,
                                          SkFontStyle style, const SkString& locale) {
        bool hasFamily = !families.empty();
        uint64_t h = 0;
        SkAutoMutexExclusive lock(fMutex);
        if (!skia_rs_para_core_fallback_cache_find(
                    fRust, unicode, emoji, hasFamily,
                    hasFamily ? reinterpret_cast<const uint8_t*>(families[0].c_str()) : nullptr,
                    hasFamily ? families[0].size() : 0, toRsFontStyle(style),
                    reinterpret_cast<const uint8_t*>(locale.c_str()), locale.size(), &h)) {
            return std::nullopt;
        }
        return sk_ref_sp(handleToTypeface(h));
    }

    sk_sp<SkTypeface> insert(SkUnichar unicode, bool emoji,
                             const std::vector<SkString>& families,
                             SkFontStyle style, const SkString& locale,
                             sk_sp<SkTypeface> typeface) {
        bool hasFamily = !families.empty();
        uint64_t canonical = 0, evictedHandle = 0;
        bool hasEvicted = false;
        sk_sp<SkTypeface> result;
        {
            SkAutoMutexExclusive lock(fMutex);
            if (skia_rs_para_core_fallback_cache_insert_if_absent(
                        fRust, unicode, emoji, hasFamily,
                        hasFamily ? reinterpret_cast<const uint8_t*>(families[0].c_str()) : nullptr,
                        hasFamily ? families[0].size() : 0, toRsFontStyle(style),
                        reinterpret_cast<const uint8_t*>(locale.c_str()), locale.size(),
                        typefaceToHandle(typeface), &canonical, &hasEvicted, &evictedHandle)) {
                SkSafeRef(typeface.get());
                result = std::move(typeface);
            } else {
                result = sk_ref_sp(handleToTypeface(canonical));
            }
        }
        if (hasEvicted && evictedHandle != 0) SkSafeUnref(handleToTypeface(evictedHandle));
        return result;
    }

    void reset() {
        SkiaRsParaU64s drained{};
        {
            SkAutoMutexExclusive lock(fMutex);
            skia_rs_para_core_fallback_cache_reset(fRust, &drained);
        }
        for (size_t i = 0; i < drained.len; ++i) SkSafeUnref(handleToTypeface(drained.ptr[i]));
        skia_rs_para_core_free_u64s(drained);
    }
};

FontCollection::FontCollection()
        : fFaceCache(std::make_unique<FaceCache>())
        , fVariationCache(std::make_unique<VariationCache>())
        , fFallbackCache(std::make_unique<FallbackCache>())
        , fEnableFontFallback(true)
        , fDefaultFamilyNames({SkString(DEFAULT_FONT_FAMILY)}) {}

FontCollection::~FontCollection() {}
size_t FontCollection::getFontManagersCount() const { return this->getFontManagerOrder().size(); }

void FontCollection::resetResolutionCaches() {
    fParagraphCache.reset();
    fFaceCache->reset();
    fFallbackCache->reset();
}

void FontCollection::setAssetFontManager(sk_sp<SkFontMgr> fm) {
    if (fAssetFontManager != fm) { fAssetFontManager = std::move(fm); this->resetResolutionCaches(); }
}
void FontCollection::setDynamicFontManager(sk_sp<SkFontMgr> fm) {
    if (fDynamicFontManager != fm) { fDynamicFontManager = std::move(fm); this->resetResolutionCaches(); }
}
void FontCollection::setTestFontManager(sk_sp<SkFontMgr> fm) {
    if (fTestFontManager != fm) { fTestFontManager = std::move(fm); this->resetResolutionCaches(); }
}
void FontCollection::setDefaultFontManager(sk_sp<SkFontMgr> fm, const char defaultFamilyName[]) {
    fDefaultFontManager = std::move(fm);
    fDefaultFamilyNames.emplace_back(defaultFamilyName);
    this->resetResolutionCaches();
}
void FontCollection::setDefaultFontManager(sk_sp<SkFontMgr> fm,
                                           const std::vector<SkString>& defaultFamilyNames) {
    if (fDefaultFontManager != fm || fDefaultFamilyNames != defaultFamilyNames) {
        fDefaultFontManager = std::move(fm);
        fDefaultFamilyNames = defaultFamilyNames;
        this->resetResolutionCaches();
    }
}
void FontCollection::setDefaultFontManager(sk_sp<SkFontMgr> fm) {
    if (fDefaultFontManager != fm) { fDefaultFontManager = std::move(fm); this->resetResolutionCaches(); }
}

std::vector<sk_sp<SkFontMgr>> FontCollection::getFontManagerOrder() const {
    uint8_t slots[4] = {};
    size_t count = skia_rs_para_core_font_manager_order(
            fDynamicFontManager != nullptr, fAssetFontManager != nullptr,
            fTestFontManager != nullptr, fDefaultFontManager != nullptr,
            fEnableFontFallback, slots);
    std::vector<sk_sp<SkFontMgr>> order;
    order.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        if (slots[i] == 0) order.push_back(fDynamicFontManager);
        else if (slots[i] == 1) order.push_back(fAssetFontManager);
        else if (slots[i] == 2) order.push_back(fTestFontManager);
        else if (slots[i] == 3) order.push_back(fDefaultFontManager);
    }
    return order;
}

std::vector<sk_sp<SkTypeface>> FontCollection::findTypefaces(
        const std::vector<SkString>& familyNames, SkFontStyle fontStyle) {
    return findTypefaces(familyNames, fontStyle, std::nullopt);
}

std::vector<sk_sp<SkTypeface>> FontCollection::findTypefaces(
        const std::vector<SkString>& familyNames,
        SkFontStyle fontStyle,
        const std::optional<FontArguments>& fontArgs) {
    if (auto cached = fFaceCache->find(familyNames, fontStyle, fontArgs)) {
        return std::move(*cached);
    }
    std::vector<sk_sp<SkTypeface>> typefaces;
    for (const SkString& familyName : familyNames) {
        sk_sp<SkTypeface> match = matchTypeface(familyName, fontStyle);
        if (match && fontArgs) match = cloneTypeface(match, fontArgs.value());
        if (match) typefaces.emplace_back(std::move(match));
    }
    if (typefaces.empty()) {
        sk_sp<SkTypeface> match;
        for (const SkString& familyName : fDefaultFamilyNames) {
            if ((match = matchTypeface(familyName, fontStyle))) break;
        }
        if (!match) {
            for (const auto& manager : this->getFontManagerOrder()) {
                if ((match = manager->legacyMakeTypeface(nullptr, fontStyle))) break;
            }
        }
        if (match) {
            if (fontArgs) match = cloneTypeface(match, fontArgs.value());
            typefaces.emplace_back(std::move(match));
        }
    }
    return fFaceCache->insertIfAbsent(familyNames, fontStyle, fontArgs, typefaces);
}

sk_sp<SkTypeface> FontCollection::matchTypeface(const SkString& familyName, SkFontStyle fontStyle) {
    for (const auto& manager : this->getFontManagerOrder()) {
        if (auto match = manager->matchFamilyStyle(familyName.c_str(), fontStyle)) return match;
        auto set = manager->matchFamily(familyName.c_str());
        if (!set || set->count() == 0) continue;
        if (auto match = set->matchStyle(fontStyle)) return match;
    }
    return nullptr;
}

sk_sp<SkTypeface> FontCollection::defaultFallback(SkUnichar unicode,
                                                  const std::vector<SkString>& families,
                                                  SkFontStyle fontStyle,
                                                  const SkString& locale,
                                                  const std::optional<FontArguments>& fontArgs) {
    sk_sp<SkTypeface> typeface;
    if (auto cached = fFallbackCache->find(unicode, false, families, fontStyle, locale)) {
        typeface = std::move(*cached);
    } else {
        const char* bcp47Ptr = locale.isEmpty() ? nullptr : locale.c_str();
        const int bcp47Len = locale.isEmpty() ? 0 : 1;
        const char* familyName = families.empty() ? nullptr : families[0].c_str();
        for (const auto& manager : this->getFontManagerOrder()) {
            typeface = manager->matchFamilyStyleCharacter(
                    familyName, fontStyle, &bcp47Ptr, bcp47Len, unicode);
            if (typeface) break;
        }
        typeface = fFallbackCache->insert(
                unicode, false, families, fontStyle, locale, std::move(typeface));
    }
    if (typeface && fontArgs) typeface = cloneTypeface(typeface, fontArgs.value());
    return typeface;
}

sk_sp<SkTypeface> FontCollection::defaultEmojiFallback(SkUnichar emojiStart,
                                                       SkFontStyle fontStyle,
                                                       const SkString& locale) {
#if defined(SK_BUILD_FOR_MAC) || defined(SK_BUILD_FOR_IOS)
    const std::vector<SkString> emptyFamilies;
    const SkString emptyLocale;
    sk_sp<SkTypeface> emojiTypeface;
    if (auto cached = fFallbackCache->find(-1, true, emptyFamilies, SkFontStyle(), emptyLocale)) {
        emojiTypeface = std::move(*cached);
    } else {
        for (const auto& manager : this->getFontManagerOrder()) {
            if ((emojiTypeface = manager->matchFamilyStyle(kColorEmojiFontMac, SkFontStyle()))) break;
        }
        emojiTypeface = fFallbackCache->insert(
                -1, true, emptyFamilies, SkFontStyle(), emptyLocale, std::move(emojiTypeface));
    }
    if (emojiTypeface) return emojiTypeface;
#endif
    const std::vector<SkString> noFamilies;
    if (auto cached = fFallbackCache->find(emojiStart, true, noFamilies, fontStyle, locale)) {
        return std::move(*cached);
    }
    sk_sp<SkTypeface> typeface;
    const char* bcp47[2];
    int bcp47Len = 0;
#if !defined(SK_BUILD_FOR_MAC) && !defined(SK_BUILD_FOR_IOS)
    bcp47[bcp47Len++] = kColorEmojiLocale;
#endif
    if (!locale.isEmpty()) bcp47[bcp47Len++] = locale.c_str();
    for (const auto& manager : this->getFontManagerOrder()) {
        typeface = manager->matchFamilyStyleCharacter(
                nullptr, fontStyle, bcp47, bcp47Len, emojiStart);
        if (typeface) break;
    }
    return fFallbackCache->insert(emojiStart, true, noFamilies, fontStyle, locale, std::move(typeface));
}

sk_sp<SkTypeface> FontCollection::defaultFallback() {
    if (!fDefaultFontManager) return nullptr;
    for (const SkString& familyName : fDefaultFamilyNames) {
        if (auto match = fDefaultFontManager->matchFamilyStyle(familyName.c_str(), SkFontStyle())) {
            return match;
        }
    }
    return nullptr;
}

sk_sp<SkTypeface> FontCollection::cloneTypeface(const sk_sp<SkTypeface>& typeface,
                                                const FontArguments& args) {
    if (auto cached = fVariationCache->find(typeface->uniqueID(), args)) return std::move(*cached);
    return fVariationCache->insertIfAbsent(typeface->uniqueID(), args, args.CloneTypeface(typeface));
}

void FontCollection::disableFontFallback() {
    if (fEnableFontFallback) { fEnableFontFallback = false; this->resetResolutionCaches(); }
}
void FontCollection::enableFontFallback() {
    if (!fEnableFontFallback) { fEnableFontFallback = true; this->resetResolutionCaches(); }
}
void FontCollection::clearCaches() {
    fParagraphCache.reset();
    fFaceCache->reset();
    fVariationCache->reset();
    fFallbackCache->reset();
    SkShapers::HB::PurgeCaches();
}

// ============================================================================
// 7. ParagraphCache
// ============================================================================

class ParagraphCacheValue {
public:
    explicit ParagraphCacheValue(const ParagraphImpl* paragraph)
            : fRuns(paragraph->fRuns)
            , fUnresolvedGlyphs(paragraph->fUnresolvedGlyphs)
            , fUnresolvedCodepoints(paragraph->fUnresolvedCodepoints)
            , fClusters(paragraph->fClusters)
            , fClustersIndexFromCodeUnit(paragraph->fClustersIndexFromCodeUnit)
            , fCodeUnitProperties(paragraph->fCodeUnitProperties)
            , fWords(paragraph->fWords)
            , fBidiRegions(paragraph->fBidiRegions)
            , fHasLineBreaks(paragraph->fHasLineBreaks)
            , fHasWhitespacesInside(paragraph->fHasWhitespacesInside)
            , fHasDefaultIgnorables(paragraph->fHasDefaultIgnorables)
            , fTrailingSpaces(paragraph->fTrailingSpaces)
            , fFontSwitches(paragraph->fFontSwitches) {}

    TArray<Run> fRuns;
    size_t fUnresolvedGlyphs;
    std::shared_ptr<std::unordered_set<SkUnichar>> fUnresolvedCodepoints;
    TArray<Cluster, true> fClusters;
    TArray<size_t, true> fClustersIndexFromCodeUnit;
    TArray<SkUnicode::CodeUnitFlags, true> fCodeUnitProperties;
    std::vector<size_t> fWords;
    std::vector<SkUnicode::BidiRegion> fBidiRegions;
    bool fHasLineBreaks;
    bool fHasWhitespacesInside;
    bool fHasDefaultIgnorables;
    TextIndex fTrailingSpaces;
    TArray<ResolvedFontDescriptor> fFontSwitches;
};

struct ParagraphCache::Entry {
    explicit Entry(ParagraphCacheValue* value) : fValue(value) {}
    std::unique_ptr<ParagraphCacheValue> fValue;
};

struct ParagraphCache::Cache {
    ParagraphCacheCore* fRust;
    Cache() : fRust(skia_rs_para_core_cache_new()) {}
    ~Cache() {
        SkiaRsParaU64s drained{};
        skia_rs_para_core_cache_reset(fRust, &drained);
        for (size_t i = 0; i < drained.len; ++i) {
            delete reinterpret_cast<Entry*>(static_cast<uintptr_t>(drained.ptr[i]));
        }
        skia_rs_para_core_free_u64s(drained);
        skia_rs_para_core_cache_free(fRust);
    }
    void printStatistics() const {
        auto stats = skia_rs_para_core_cache_stats(fRust);
        SkDebugf("--- Paragraph Cache ---\nTotal requests: %d\nCache misses: %d\nCache miss %%: %f\n",
                 stats.total_requests, stats.cache_misses,
                 stats.total_requests > 0 ? 100.f * stats.cache_misses / stats.total_requests : 0.f);
        int hits = stats.total_requests - stats.cache_misses;
        SkDebugf("Hash miss %%: %f\n---------------------\n",
                 hits > 0 ? 100.f * stats.hash_misses / hits : 0.f);
    }
};

namespace {

struct CacheKeyBuilder {
    STArray<4, TextStyleViewStorage> placeholderStyleStorage;
    STArray<4, SkiaRsParaCachePlaceholderView, true> placeholders;
    STArray<4, TextStyleViewStorage> blockStyleStorage;
    STArray<4, SkiaRsParaCacheBlockView, true> blocks;
    STArray<4, SkiaRsParaSlice, true> strutFamilies;
    SkiaRsParaCacheKeyView view{};

    void build(const SkString& text,
               const TArray<Placeholder>& phs,
               const TArray<Block>& textStyles,
               const ParagraphStyle& paraStyle) {
        placeholderStyleStorage.reset(phs.size());
        placeholders.reserve_exact(phs.size());
        for (int i = 0; i < phs.size(); ++i) {
            const auto& ph = phs[i];
            placeholderStyleStorage[i].populate(
                    ph.fTextStyle, ph.fTextStyle.getHeight(), true, nullptr, nullptr, nullptr);
            placeholders.push_back({ph.fRange.start, ph.fRange.end,
                                    toRsPlaceholderStyle(ph.fStyle), placeholderStyleStorage[i].view});
        }
        blockStyleStorage.reset(textStyles.size());
        blocks.reserve_exact(textStyles.size());
        for (int i = 0; i < textStyles.size(); ++i) {
            const auto& blk = textStyles[i];
            blockStyleStorage[i].populate(
                    blk.fStyle, blk.fStyle.getHeight(), true, nullptr, nullptr, nullptr);
            blocks.push_back({blk.fRange.start, blk.fRange.end, blockStyleStorage[i].view});
        }
        const StrutStyle& strut = paraStyle.getStrutStyle();
        fillFamilySlices(strut.getFontFamilies(), strutFamilies);
        view = {
                reinterpret_cast<const uint8_t*>(text.c_str()),
                text.size(),
                placeholders.data(),
                static_cast<size_t>(placeholders.size()),
                blocks.data(),
                static_cast<size_t>(blocks.size()),
                static_cast<uint8_t>(paraStyle.getTextDirection()),
                paraStyle.getReplaceTabCharacters(),
                paraStyle.fakeMissingFontStyles(),
                paraStyle.getLetterSpacingByCSSSpec(),
                {strutFamilies.data(), static_cast<size_t>(strutFamilies.size()),
                 toRsFontStyle(strut.getFontStyle()), strut.getFontSize(), strut.getHeight(),
                 strut.getLeading(), strut.getForceStrutHeight(), strut.getStrutEnabled(),
                 strut.getHeightOverride(), strut.getHalfLeading()},
        };
    }
};

}  // namespace

ParagraphCache::ParagraphCache()
        : fChecker([](ParagraphImpl*, const char*, bool) {})
        , fCache(std::make_unique<Cache>()) {}
ParagraphCache::~ParagraphCache() {}
void ParagraphCache::turnOn(bool value) { skia_rs_para_core_cache_turn_on(fCache->fRust, value); }
int ParagraphCache::count() { return skia_rs_para_core_cache_count(fCache->fRust); }
void ParagraphCache::printStatistics() { fCache->printStatistics(); }
void ParagraphCache::abandon() { this->reset(); }

void ParagraphCache::updateTo(ParagraphImpl* paragraph, const Entry* entry) {
    paragraph->fRuns.clear();
    paragraph->fRuns = entry->fValue->fRuns;
    paragraph->fUnresolvedGlyphs = entry->fValue->fUnresolvedGlyphs;
    paragraph->fUnresolvedCodepoints = entry->fValue->fUnresolvedCodepoints;
    paragraph->fClusters = entry->fValue->fClusters;
    paragraph->fClustersIndexFromCodeUnit = entry->fValue->fClustersIndexFromCodeUnit;
    paragraph->fCodeUnitProperties = entry->fValue->fCodeUnitProperties;
    paragraph->fWords = entry->fValue->fWords;
    paragraph->fBidiRegions = entry->fValue->fBidiRegions;
    paragraph->fHasLineBreaks = entry->fValue->fHasLineBreaks;
    paragraph->fHasWhitespacesInside = entry->fValue->fHasWhitespacesInside;
    paragraph->fHasDefaultIgnorables = entry->fValue->fHasDefaultIgnorables;
    paragraph->fTrailingSpaces = entry->fValue->fTrailingSpaces;
    paragraph->fFontSwitches = entry->fValue->fFontSwitches;
    for (auto& run : paragraph->fRuns) run.setOwner(paragraph);
    paragraph->syncRustShapedState();
}

void ParagraphCache::reset() {
    SkiaRsParaU64s drained{};
    {
        SkAutoMutexExclusive lock(fParagraphMutex);
        skia_rs_para_core_cache_reset(fCache->fRust, &drained);
    }
    for (size_t i = 0; i < drained.len; ++i) {
        delete reinterpret_cast<Entry*>(static_cast<uintptr_t>(drained.ptr[i]));
    }
    skia_rs_para_core_free_u64s(drained);
}

bool ParagraphCache::findParagraph(ParagraphImpl* paragraph) {
    SkAutoMutexExclusive lock(fParagraphMutex);
    if (!skia_rs_para_core_cache_is_on(fCache->fRust)) return false;
    CacheKeyBuilder keyBuilder;
    keyBuilder.build(paragraph->fText, paragraph->fPlaceholders, paragraph->fTextStyles,
                     paragraph->paragraphStyle());
    uint64_t handle = 0;
    if (!skia_rs_para_core_cache_find(fCache->fRust, &keyBuilder.view, &handle)) {
        fChecker(paragraph, "missingParagraph", true);
        return false;
    }
    updateTo(paragraph, reinterpret_cast<const Entry*>(static_cast<uintptr_t>(handle)));
    fChecker(paragraph, "foundParagraph", true);
    return true;
}

bool ParagraphCache::updateParagraph(ParagraphImpl* paragraph) {
    Entry* evictedEntry = nullptr;
    bool inserted = false;
    {
        SkAutoMutexExclusive lock(fParagraphMutex);
        if (!skia_rs_para_core_cache_is_on(fCache->fRust)) return false;
        CacheKeyBuilder keyBuilder;
        keyBuilder.build(paragraph->fText, paragraph->fPlaceholders, paragraph->fTextStyles,
                         paragraph->paragraphStyle());
        if (skia_rs_para_core_cache_prepare_update(fCache->fRust, &keyBuilder.view) == 3) {
            Entry* entry = new Entry(new ParagraphCacheValue(paragraph));
            bool hasEvicted = false;
            uint64_t evictedHandle = 0;
            skia_rs_para_core_cache_insert(
                    fCache->fRust, &keyBuilder.view,
                    static_cast<uint64_t>(reinterpret_cast<uintptr_t>(entry)),
                    &hasEvicted, &evictedHandle);
            if (hasEvicted && evictedHandle != 0) {
                evictedEntry = reinterpret_cast<Entry*>(static_cast<uintptr_t>(evictedHandle));
            }
            fChecker(paragraph, "addedParagraph", true);
            inserted = true;
        }
    }
    delete evictedEntry;
    return inserted;
}

bool ParagraphCache::isPossiblyTextEditing(ParagraphImpl* paragraph) {
    return skia_rs_para_core_cache_is_possibly_text_editing(
            fCache->fRust, reinterpret_cast<const uint8_t*>(paragraph->fText.c_str()),
            paragraph->fText.size());
}

// ============================================================================
// 8. OneLineShaper
// ============================================================================

namespace {
inline SkiaRsParaRunShapingView makeRunShapingView(
        const Run& run, TextIndex currentTextStart, const TArray<SkUnicode::CodeUnitFlags, true>& props) {
    auto glyphs = run.glyphs();
    auto clusters = run.clusterIndexes();
    return {currentTextStart, run.textRange().start, run.textRange().end, run.leftToRight(),
            glyphs.data(), glyphs.size(), clusters.data(), clusters.size(),
            reinterpret_cast<const uint32_t*>(props.data()), static_cast<size_t>(props.size())};
}
}  // namespace

void OneLineShaper::commitRunBuffer(const RunInfo&) {
    fCurrentRun->commit(fShapingBuffer);
    auto oldUnresolvedCount = fUnresolvedBlocks.size();
    sortOutGlyphs([&](GlyphRange block) {
        if (block.width() != 0) addUnresolvedWithRun(block);
    });
    bool hasLast = !fUnresolvedBlocks.empty();
    SkiaRsParaRange lastText = hasLast
                                       ? SkiaRsParaRange{fUnresolvedBlocks.back().fText.start,
                                                         fUnresolvedBlocks.back().fText.end}
                                       : SkiaRsParaRange{0, 0};
    uint8_t decision = skia_rs_para_core_ols_commit_decision(
            oldUnresolvedCount, fUnresolvedBlocks.size(),
            {fCurrentRun->textRange().start, fCurrentRun->textRange().end}, hasLast, lastText);
    if (decision == 0) {
        addFullyResolved();
    } else if (decision == 1) {
        auto& front = fUnresolvedBlocks.front();
        if (front.fRun != nullptr) {
            fUnresolvedBlocks.back().fRun = front.fRun;
            fUnresolvedBlocks.back().fGlyphs = front.fGlyphs;
        }
    } else {
        fillGaps(oldUnresolvedCount);
    }
}

#ifdef SK_DEBUG
void OneLineShaper::printState() {}
#endif

void OneLineShaper::fillGaps(size_t startingCount) {
    STArray<8, SkiaRsParaUnresolvedPair, true> pairs;
    pairs.reserve_exact(SkToInt(fUnresolvedBlocks.size() - startingCount));
    for (size_t i = startingCount; i < fUnresolvedBlocks.size(); ++i) {
        const auto& u = fUnresolvedBlocks[i];
        pairs.push_back({{u.fText.start, u.fText.end}, {u.fGlyphs.start, u.fGlyphs.end}});
    }
    SkiaRsParaFillGapsOut out{};
    skia_rs_para_core_ols_fill_gaps(
            {fCurrentRun->fTextRange.start, fCurrentRun->fTextRange.end}, fCurrentRun->size(),
            fCurrentRun->leftToRight(), pairs.data(), static_cast<size_t>(pairs.size()), &out);
    for (size_t i = 0; i < out.updated_texts_len; ++i) {
        fUnresolvedBlocks[startingCount + i].fText =
                TextRange(out.updated_texts_ptr[i].start, out.updated_texts_ptr[i].end);
    }
    for (size_t i = 0; i < out.resolved_len; ++i) {
        const auto& piece = out.resolved_ptr[i];
        GlyphRange gr(piece.glyphs.start, piece.glyphs.end);
        fResolvedBlocks.emplace_back(fCurrentRun, TextRange(piece.text.start, piece.text.end), gr,
                                     gr.width());
    }
    skia_rs_para_core_ols_free_fill_gaps(out);
}

void OneLineShaper::finish(const Block& block, SkScalar height, SkScalar& advanceX) {
    auto blockText = block.fRange;
    STArray<8, SkiaRsParaFinishBlockIn, true> resIn;
    resIn.reserve_exact(SkToInt(fResolvedBlocks.size()));
    for (size_t i = 0; i < fResolvedBlocks.size(); ++i) {
        const auto& b = fResolvedBlocks[i];
        resIn.push_back({b.fRun != nullptr, b.fRun ? b.fRun->size() : 0,
                         {b.fText.start, b.fText.end}, {b.fGlyphs.start, b.fGlyphs.end}, i, false});
    }
    std::vector<RunBlock> drainedUnresolved;
    drainedUnresolved.reserve(fUnresolvedBlocks.size());
    STArray<8, SkiaRsParaFinishBlockIn, true> unresIn;
    unresIn.reserve_exact(SkToInt(fUnresolvedBlocks.size()));
    while (!fUnresolvedBlocks.empty()) {
        drainedUnresolved.push_back(std::move(fUnresolvedBlocks.front()));
        fUnresolvedBlocks.pop_front();
        const auto& b = drainedUnresolved.back();
        unresIn.push_back({b.fRun != nullptr, b.fRun ? b.fRun->size() : 0,
                           {b.fText.start, b.fText.end}, {b.fGlyphs.start, b.fGlyphs.end},
                           drainedUnresolved.size() - 1, true});
    }

    SkiaRsParaFinishPlanOut plan{};
    skia_rs_para_core_ols_plan_finish(blockText.start, resIn.data(), static_cast<size_t>(resIn.size()),
                                      unresIn.data(), static_cast<size_t>(unresIn.size()), &plan);
    fUnresolvedGlyphs += plan.added_unresolved_glyphs;
    for (size_t i = 0; i < plan.unresolved_ranges.len; ++i) {
        const auto& r = plan.unresolved_ranges.ptr[i];
        fParagraph->addUnresolvedCodepoints(TextRange(r.start, r.end));
    }
    if (fParagraph->fRuns.empty()) {
        fParagraph->fRuns.reserve_exact(SkToInt(plan.items_len));
    }

    SkDEBUGCODE(size_t lastTextEnd = blockText.start;)
    for (size_t idx = 0; idx < plan.items_len; ++idx) {
        const auto& item = plan.items_ptr[idx];
        RunBlock& resolvedBlock = item.from_unresolved ? drainedUnresolved[item.source_index]
                                                       : fResolvedBlocks[item.source_index];
        if (resolvedBlock.fRun != nullptr) {
            fParagraph->fFontSwitches.emplace_back(item.text.start, resolvedBlock.fRun->fFont);
        }
        auto run = resolvedBlock.fRun;
        GlyphRange glyphs(item.glyphs.start, item.glyphs.end);
        TextRange text(item.text.start, item.text.end);
        SkASSERT(lastTextEnd == text.start);
        SkDEBUGCODE(lastTextEnd = text.end;)

        if (item.is_fully_resolved) {
            resolvedBlock.fRun->fIndex = fParagraph->fRuns.size();
            fParagraph->fRuns.emplace_back(*resolvedBlock.fRun);
            resolvedBlock.fRun.reset();
            continue;
        } else if (!run) {
            continue;
        }

        auto runAdvance = SkVector::Make(run->posX(glyphs.end) - run->posX(glyphs.start), run->fAdvance.fY);
        const SkShaper::RunHandler::RunInfo info = {
                run->fFont, run->fBidiLevel, run->fScript, run->fLanguage.c_str(), runAdvance,
                glyphs.width(),
                SkShaper::RunHandler::Range(text.start - run->fClusterStart, text.width())};
        fParagraph->fRuns.emplace_back(fParagraph, info, run->fClusterStart, height,
                                       block.fStyle.getHalfLeading(), block.fStyle.getBaselineShift(),
                                       fParagraph->fRuns.size(), advanceX);
        auto piece = &fParagraph->fRuns.back();
        SkSpan<const SkPoint> offsets = run->offsets();
        bool hasOffsets = false;
        for (size_t i = glyphs.start; i < glyphs.end && !offsets.empty(); ++i) {
            hasOffsets |= offsets[i] != SkPoint{0, 0};
        }
        piece->allocateGlyphData(glyphs.width(), hasOffsets);
        Run::GlyphData* pieceData = piece->fGlyphData.get();
        SkPoint zero = {run->posX(glyphs.start), 0};
        for (size_t i = glyphs.start; i <= glyphs.end; ++i) {
            auto index = i - glyphs.start;
            if (i < glyphs.end) {
                pieceData->glyphs()[index] = run->glyphs()[i];
                pieceData->clusterIndexes()[index] = run->clusterIndex(i);
                if (hasOffsets) pieceData->offsets()[index] = offsets[i];
            }
            pieceData->positions()[index] = run->positions()[i] - zero;
            pieceData->positions()[index].fX += advanceX;
        }
        fAdvance.fX += runAdvance.fX;
        fAdvance.fY = std::max(fAdvance.fY, runAdvance.fY);
    }
    skia_rs_para_core_ols_free_finish_plan(plan);
    advanceX = fAdvance.fX;
    SkASSERT(lastTextEnd == blockText.end);
    fResolvedBlocks.clear();
}

TextRange OneLineShaper::normalizeTextRange(GlyphRange glyphRange) {
    auto view = makeRunShapingView(*fCurrentRun, fCurrentText.start, fParagraph->fCodeUnitProperties);
    auto r = skia_rs_para_core_ols_normalize_text_range(&view, {glyphRange.start, glyphRange.end});
    return TextRange(r.start, r.end);
}

void OneLineShaper::addFullyResolved() {
    if (!fCurrentRun->fTextRange.empty()) {
        fResolvedBlocks.emplace_back(fCurrentRun, fCurrentRun->fTextRange,
                                     GlyphRange(0, fCurrentRun->size()), fCurrentRun->size());
    }
}

void OneLineShaper::addUnresolvedWithRun(GlyphRange glyphRange) {
    auto view = makeRunShapingView(*fCurrentRun, fCurrentText.start, fParagraph->fCodeUnitProperties);
    bool lastSameRun = !fUnresolvedBlocks.empty() && fUnresolvedBlocks.back().fRun != nullptr &&
                       fUnresolvedBlocks.back().fRun->fIndex == fCurrentRun->fIndex;
    SkiaRsParaRange lastText = lastSameRun
                                       ? SkiaRsParaRange{fUnresolvedBlocks.back().fText.start,
                                                         fUnresolvedBlocks.back().fText.end}
                                       : SkiaRsParaRange{EMPTY_INDEX, EMPTY_INDEX};
    SkiaRsParaRange lastGlyphs = lastSameRun
                                         ? SkiaRsParaRange{fUnresolvedBlocks.back().fGlyphs.start,
                                                           fUnresolvedBlocks.back().fGlyphs.end}
                                         : SkiaRsParaRange{EMPTY_INDEX, EMPTY_INDEX};
    SkiaRsParaRange outText{}, outGlyphs{};
    uint8_t action = skia_rs_para_core_ols_merge_or_append_unresolved(
            &view, {glyphRange.start, glyphRange.end}, fCurrentRun->fIndex, lastSameRun,
            lastText, lastGlyphs, &outText, &outGlyphs);
    if (action == 0) {
        fUnresolvedBlocks.emplace_back(fCurrentRun, TextRange(outText.start, outText.end),
                                       GlyphRange(outGlyphs.start, outGlyphs.end), 0);
    } else if (action == 1) {
        fUnresolvedBlocks.back().fText.end = outText.end;
        fUnresolvedBlocks.back().fGlyphs.end = outGlyphs.end;
    } else if (action == 3) {
        fUnresolvedBlocks.back().fText = TextRange(outText.start, outText.end);
        fUnresolvedBlocks.back().fGlyphs = GlyphRange(outGlyphs.start, outGlyphs.end);
    }
}

void OneLineShaper::sortOutGlyphs(std::function<void(GlyphRange)>&& sortOutUnresolvedBlock) {
    auto view = makeRunShapingView(*fCurrentRun, fCurrentText.start, fParagraph->fCodeUnitProperties);
    skia_rs_para_core_ols_sort_out_glyphs_cb(
            &view,
            [](void* ctx, size_t start, size_t end) {
                (*static_cast<std::function<void(GlyphRange)>*>(ctx))(GlyphRange(start, end));
            },
            &sortOutUnresolvedBlock);
}

void OneLineShaper::iterateThroughFontStyles(TextRange textRange,
                                             SkSpan<Block> styleSpan,
                                             const ShapeSingleFontVisitor& visitor) {
    Block combinedBlock;
    TArray<SkShaper::Feature> features;

    auto addFeatures = [&features](const Block& block) {
        if (block.fStyle.getFontFeatureNumber() == 0 && block.fStyle.getLetterSpacing() == 0) {
            return;
        }
        auto ffList = block.fStyle.getFontFeatures();
        STArray<4, SkiaRsParaFontFeatureView, true> fViews;
        fViews.reserve_exact(SkToInt(ffList.size()));
        for (const auto& ff : ffList) {
            fViews.push_back({reinterpret_cast<const uint8_t*>(ff.fName.c_str()),
                              ff.fName.size(), ff.fValue});
        }
        SkiaRsParaShaperFeatures built{};
        skia_rs_para_core_ols_build_block_features(
                {block.fRange.start, block.fRange.end}, fViews.data(),
                static_cast<size_t>(fViews.size()), block.fStyle.getLetterSpacing(), &built);
        for (size_t i = 0; i < built.len; ++i) {
            features.emplace_back(SkShaper::Feature{
                    built.ptr[i].tag, built.ptr[i].value, built.ptr[i].start, built.ptr[i].end});
        }
        skia_rs_para_core_ols_free_features(built);
    };

    for (auto& block : styleSpan) {
        BlockRange blockRange(std::max(block.fRange.start, textRange.start),
                              std::min(block.fRange.end, textRange.end));
        if (blockRange.empty()) continue;
        if (!combinedBlock.fRange.empty()) {
            if (block.fStyle.matchOneAttribute(StyleType::kFont, combinedBlock.fStyle)) {
                combinedBlock.add(blockRange);
                addFeatures(block);
                continue;
            }
            visitor(combinedBlock, features);
        }
        combinedBlock.fRange = blockRange;
        combinedBlock.fStyle = block.fStyle;
        features.clear();
        addFeatures(block);
    }
    visitor(combinedBlock, features);
}

void OneLineShaper::matchResolvedFonts(const TextStyle& textStyle,
                                       const TypefaceVisitor& visitor) {
    auto typefaces = fParagraph->fFontCollection->findTypefaces(
            textStyle.getFontFamilies(), textStyle.getFontStyle(), textStyle.getFontArguments());
    for (const auto& typeface : typefaces) {
        if (visitor(typeface) == Resolved::Everything) return;
    }
    if (!fParagraph->fFontCollection->fontFallbackEnabled()) return;

    std::vector<RunBlock> hopelessBlocks;
    auto emojiCbs = makeEmojiCallbacks(fParagraph->fUnicode.get());
    while (!fUnresolvedBlocks.empty()) {
        auto unresolvedText = fParagraph->text(fUnresolvedBlocks.front().fText);
        FallbackBlockScanner* scanner = skia_rs_para_core_ols_scanner_new();
        while (true) {
            int32_t cp = -1;
            uint8_t kind = skia_rs_para_core_ols_scanner_next(
                    scanner, reinterpret_cast<const uint8_t*>(unresolvedText.data()),
                    unresolvedText.size(), emojiCbs, &cp);
            if (kind == 0) {
                hopelessBlocks.push_back(fUnresolvedBlocks.front());
                fUnresolvedBlocks.pop_front();
                break;
            }
            sk_sp<SkTypeface> typeface =
                    (kind == 1)
                            ? fParagraph->fFontCollection->defaultFallback(
                                      cp, textStyle.getFontFamilies(), textStyle.getFontStyle(),
                                      textStyle.getLocale(), textStyle.getFontArguments())
                            : fParagraph->fFontCollection->defaultEmojiFallback(
                                      cp, textStyle.getFontStyle(), textStyle.getLocale());
            if (!typeface || !skia_rs_para_core_ols_scanner_mark_typeface(scanner, typeface->uniqueID())) {
                continue;
            }
            auto resolvedBefore = fResolvedBlocks.size();
            auto resolved = visitor(typeface);
            if (resolved == Resolved::Everything) {
                if (hopelessBlocks.empty()) {
                    skia_rs_para_core_ols_scanner_free(scanner);
                    return;
                }
                resolved = (resolvedBefore < fResolvedBlocks.size()) ? Resolved::Something
                                                                     : Resolved::Nothing;
            }
            if (resolved == Resolved::Something) break;
        }
        skia_rs_para_core_ols_scanner_free(scanner);
    }
    for (auto& block : hopelessBlocks) fUnresolvedBlocks.emplace_front(block);
}

bool OneLineShaper::iterateThroughShapingRegions(const ShapeVisitor& shape) {
    STArray<4, SkiaRsParaPlaceholderRegion, true> phInputs;
    phInputs.reserve_exact(fParagraph->fPlaceholders.size());
    for (const auto& ph : fParagraph->fPlaceholders) {
        phInputs.push_back({{ph.fTextBefore.start, ph.fTextBefore.end},
                            {ph.fRange.start, ph.fRange.end}});
    }
    struct RegionStepCtx {
        OneLineShaper* self;
        const ShapeVisitor* shape;
        SkScalar advanceX;
        bool ok;
    } ctx{this, &shape, 0, true};

    skia_rs_para_core_ols_plan_shaping_regions_cb(
            phInputs.data(), static_cast<size_t>(phInputs.size()),
            reinterpret_cast<const SkiaRsParaBidiRegion*>(fParagraph->fBidiRegions.data()),
            fParagraph->fBidiRegions.size(),
            [](void* raw, bool isPlaceholder, size_t startOrPhIdx, size_t end, uint8_t bidiLevel) {
                auto* c = static_cast<RegionStepCtx*>(raw);
                if (!c->ok) return;
                if (!isPlaceholder) {
                    TextRange textRange(startOrPhIdx, end);
                    auto blockRange = c->self->fParagraph->findAllBlocks(textRange);
                    if (!blockRange.empty() &&
                        !(*c->shape)(textRange, c->self->fParagraph->blocks(blockRange),
                                     c->advanceX, startOrPhIdx, bidiLevel)) {
                        c->ok = false;
                    }
                } else {
                    auto& placeholder = c->self->fParagraph->fPlaceholders[startOrPhIdx];
                    auto typefaces = c->self->fParagraph->fFontCollection->findTypefaces(
                            placeholder.fTextStyle.getFontFamilies(),
                            placeholder.fTextStyle.getFontStyle(),
                            placeholder.fTextStyle.getFontArguments());
                    SkFont font(typefaces.empty() ? nullptr : typefaces.front(),
                                placeholder.fTextStyle.getFontSize());
                    font.setEdging(placeholder.fTextStyle.getFontEdging());
                    font.setHinting(placeholder.fTextStyle.getFontHinting());
                    font.setSubpixel(placeholder.fTextStyle.getSubpixel());
                    const SkShaper::RunHandler::RunInfo runInfo = {
                            font, bidiLevel, 0, "",
                            SkPoint::Make(placeholder.fStyle.fWidth, placeholder.fStyle.fHeight), 1,
                            SkShaper::RunHandler::Range(0, placeholder.fRange.width())};
                    auto& run = c->self->fParagraph->fRuns.emplace_back(
                            c->self->fParagraph, runInfo, placeholder.fRange.start, 0.0f, 0.0f,
                            false, c->self->fParagraph->fRuns.size(), c->advanceX);
                    run.allocateGlyphData(1, false);
                    run.fGlyphData->glyphs()[0] = 0;
                    run.fGlyphData->positions()[0] = {c->advanceX, 0};
                    run.fGlyphData->clusterIndexes()[0] = 0;
                    run.fPlaceholderIndex = startOrPhIdx;
                    c->advanceX += placeholder.fStyle.fWidth;
                }
            },
            &ctx);
    return ctx.ok;
}

bool OneLineShaper::shape() {
    auto limitlessWidth = std::numeric_limits<SkScalar>::max();
    auto shaper = SkShapers::HB::ShapeDontWrapOrReorder(fParagraph->fUnicode, SkFontMgr::RefEmpty());

    return iterateThroughShapingRegions(
            [this, &shaper, limitlessWidth](TextRange textRange, SkSpan<Block> styleSpan,
                                            SkScalar& advanceX, TextIndex, uint8_t defaultBidiLevel) {
                if (!shaper) return false;
                iterateThroughFontStyles(
                        textRange, styleSpan,
                        [this, &shaper, defaultBidiLevel, limitlessWidth, &advanceX](
                                Block block, TArray<SkShaper::Feature> features) {
                            auto blockSpan = SkSpan<Block>(&block, 1);
                            fHeight = block.fStyle.getHeightOverride() ? block.fStyle.getHeight() : 0;
                            fUseHalfLeading = block.fStyle.getHalfLeading();
                            fBaselineShift = block.fStyle.getBaselineShift();
                            fAdvance = SkVector::Make(advanceX, 0);
                            fCurrentText = block.fRange;
                            fUnresolvedBlocks.emplace_back(RunBlock(block.fRange));

                            this->matchResolvedFonts(block.fStyle, [&](sk_sp<SkTypeface> typeface) {
                                SkFont font(std::move(typeface), block.fStyle.getFontSize());
                                font.setEdging(block.fStyle.getFontEdging());
                                font.setHinting(block.fStyle.getFontHinting());
                                font.setSubpixel(block.fStyle.getSubpixel());
                                if (fParagraph->paragraphStyle().fakeMissingFontStyles()) {
                                    bool fakeBold = false;
                                    float skewX = 0.0f;
                                    skia_rs_para_core_ols_compute_fake_font_style(
                                            true, toRsFontStyle(block.fStyle.getFontStyle()),
                                            toRsFontStyle(font.getTypeface()->fontStyle()),
                                            &fakeBold, &skewX);
                                    font.setEmbolden(fakeBold);
                                    font.setSkewX(skewX);
                                }
                                auto resolvedCount = fResolvedBlocks.size();
                                auto unresolvedCount = fUnresolvedBlocks.size();
                                while (unresolvedCount-- > 0) {
                                    auto unresolvedRange = fUnresolvedBlocks.front().fText;
                                    if (unresolvedRange == EMPTY_TEXT) {
                                        fUnresolvedBlocks.pop_front();
                                        continue;
                                    }
                                    auto unresolvedText = fParagraph->text(unresolvedRange);
                                    SkShaper::TrivialFontRunIterator fontIter(font, unresolvedText.size());
                                    LangIterator langIter(unresolvedText, blockSpan,
                                                          fParagraph->paragraphStyle().getTextStyle());
                                    SkShaper::TrivialBiDiRunIterator bidiIter(defaultBidiLevel,
                                                                              unresolvedText.size());
                                    auto scriptIter = SkShapers::HB::ScriptRunIterator(
                                            unresolvedText.data(), unresolvedText.size());
                                    fCurrentText = unresolvedRange;

                                    if (features.empty()) {
                                        shaper->shape(unresolvedText, fontIter, bidiIter, *scriptIter,
                                                      langIter, {}, {.width = limitlessWidth}, this);
                                    } else {
                                        SkiaRsParaShaperFeatures adjustedRs{};
                                        skia_rs_para_core_ols_adjust_features(
                                                reinterpret_cast<const SkiaRsParaShaperFeature*>(
                                                        features.data()),
                                                static_cast<size_t>(features.size()),
                                                {unresolvedRange.start, unresolvedRange.end},
                                                &adjustedRs);
                                        shaper->shape(
                                                unresolvedText, fontIter, bidiIter, *scriptIter,
                                                langIter,
                                                {reinterpret_cast<const SkShaper::Feature*>(
                                                         adjustedRs.ptr),
                                                 adjustedRs.len},
                                                {.width = limitlessWidth}, this);
                                        skia_rs_para_core_ols_free_features(adjustedRs);
                                    }
                                    fUnresolvedBlocks.pop_front();
                                }
                                if (fUnresolvedBlocks.empty()) return Resolved::Everything;
                                return resolvedCount < fResolvedBlocks.size() ? Resolved::Something
                                                                              : Resolved::Nothing;
                            });
                            this->finish(block, fHeight, advanceX);
                        });
                return true;
            });
}

TextRange OneLineShaper::clusteredText(GlyphRange& glyphs) {
    SkASSERT(glyphs.start < glyphs.end && glyphs.end <= fCurrentRun->size());
    auto view = makeRunShapingView(*fCurrentRun, fCurrentText.start, fParagraph->fCodeUnitProperties);
    SkiaRsParaRange g{glyphs.start, glyphs.end};
    auto text = skia_rs_para_core_ols_clustered_text(&view, &g);
    glyphs.start = g.start;
    glyphs.end = g.end;
    return TextRange(text.start, text.end);
}

SkUnichar OneLineShaper::getEmojiSequenceStart(SkUnicode* unicode, const char** begin, const char* end) {
    size_t len = (*begin < end) ? static_cast<size_t>(end - *begin) : 0;
    size_t consumed = 0;
    int32_t cp = skia_rs_para_core_ols_get_emoji_sequence_start(
            reinterpret_cast<const uint8_t*>(*begin), len, makeEmojiCallbacks(unicode), &consumed);
    if (cp != -1) *begin += consumed;
    return cp;
}

}  // namespace skia::textlayout
