/*
 * Safe Rust bridge for:
 *   src/ports/SkFontMgr_android_parser.cpp
 *   src/ports/SkFontMgr_android.cpp
 * (Phase 6A P6A.9 skia-rs-fontmgr-linux).
 *
 * Expat XML parsing is invoked directly inside `skia-rs-ffi/src/fontmgr_linux.rs`
 * (zero `#include <expat.h>` in C++).
 */

#include "include/core/SkData.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontScanner.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/ports/SkFontMgr_android.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkTHash.h"
#include "src/ports/SkFontMgr_android_parser.h"
#include "src/ports/SkTypeface_proxy.h"
#include "src/rust_bridge/gen/skia_rs_fontmgr_linux.h"

#include <memory>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

inline SkString fm_android_bridge_slice_to_skstring(FontMgrLinuxStrSlice s) {
    if (!s.ptr || s.len == 0) {
        return SkString();
    }
    return SkString(reinterpret_cast<const char*>(s.ptr), s.len);
}

inline FontMgrLinuxStyle fm_android_bridge_to_ffi_style(const SkFontStyle& s) {
    return FontMgrLinuxStyle{
        s.weight(),
        s.width(),
        static_cast<uint8_t>(s.slant()),
    };
}

inline SkFontStyle fm_android_bridge_from_ffi_style(FontMgrLinuxStyle s) {
    return SkFontStyle(s.weight, s.width, static_cast<SkFontStyle::Slant>(s.slant));
}

inline FontFileInfo::Style fm_android_bridge_file_style_from_u8(uint8_t v) {
    switch (v) {
        case 1: return FontFileInfo::Style::kNormal;
        case 2: return FontFileInfo::Style::kItalic;
        default: return FontFileInfo::Style::kAuto;
    }
}

inline uint8_t fm_android_bridge_file_style_to_u8(FontFileInfo::Style s) {
    switch (s) {
        case FontFileInfo::Style::kNormal: return 1;
        case FontFileInfo::Style::kItalic: return 2;
        default: return 0;
    }
}

struct FmAndroidBridgeParsedDeleter {
    void operator()(FontMgrLinuxParsedFamilies* p) const {
        skia_rs_fontmgr_linux_parsed_families_destroy(p);
    }
};

struct FmAndroidBridgeIndexDeleter {
    void operator()(FontMgrLinuxAndroidIndex* p) const {
        skia_rs_fontmgr_linux_android_index_destroy(p);
    }
};

void fm_android_bridge_materialize_families(
        const FontMgrLinuxParsedFamilies* parsed,
        std::vector<std::unique_ptr<FontFamily>>& outFamilies) {
    const size_t familyCount = skia_rs_fontmgr_linux_parsed_families_count(parsed);
    for (size_t fi = 0; fi < familyCount; ++fi) {
        SkString basePath = fm_android_bridge_slice_to_skstring(
            skia_rs_fontmgr_linux_parsed_family_base_path(parsed, fi));
        const bool isFallback =
            skia_rs_fontmgr_linux_parsed_family_is_fallback(parsed, fi);

        auto fam = std::make_unique<FontFamily>(basePath, isFallback);
        fam->fVariant = skia_rs_fontmgr_linux_parsed_family_variant(parsed, fi);
        fam->fOrder = skia_rs_fontmgr_linux_parsed_family_order(parsed, fi);
        fam->fFallbackFor = fm_android_bridge_slice_to_skstring(
            skia_rs_fontmgr_linux_parsed_family_fallback_for(parsed, fi));

        const size_t nameCount = skia_rs_fontmgr_linux_parsed_family_name_count(parsed, fi);
        for (size_t ni = 0; ni < nameCount; ++ni) {
            fam->fNames.push_back(fm_android_bridge_slice_to_skstring(
                skia_rs_fontmgr_linux_parsed_family_name(parsed, fi, ni)));
        }

        const size_t langCount = skia_rs_fontmgr_linux_parsed_family_lang_count(parsed, fi);
        for (size_t li = 0; li < langCount; ++li) {
            FontMgrLinuxStrSlice langSlice =
                skia_rs_fontmgr_linux_parsed_family_lang(parsed, fi, li);
            if (langSlice.ptr && langSlice.len > 0) {
                fam->fLanguages.emplace_back(
                    reinterpret_cast<const char*>(langSlice.ptr), langSlice.len);
            } else {
                fam->fLanguages.emplace_back();
            }
        }

        const size_t fontCount = skia_rs_fontmgr_linux_parsed_family_font_count(parsed, fi);
        for (size_t fni = 0; fni < fontCount; ++fni) {
            FontMgrLinuxStrSlice fileSlice{nullptr, 0};
            int32_t idx = 0;
            int32_t weight = 0;
            uint8_t styleU8 = 0;
            size_t varCount = 0;
            if (!skia_rs_fontmgr_linux_parsed_family_font_info(
                    parsed, fi, fni, &fileSlice, &idx, &weight, &styleU8, &varCount)) {
                continue;
            }
            FontFileInfo& info = fam->fFonts.push_back();
            info.fFileName = fm_android_bridge_slice_to_skstring(fileSlice);
            info.fIndex = idx;
            info.fWeight = weight;
            info.fStyle = fm_android_bridge_file_style_from_u8(styleU8);
            for (size_t vi = 0; vi < varCount; ++vi) {
                FontMgrLinuxVariationCoord c{0, 0.0f};
                if (skia_rs_fontmgr_linux_parsed_family_font_var(parsed, fi, fni, vi, &c)) {
                    auto& dst = info.fVariationDesignPosition.push_back();
                    dst.axis = c.axis;
                    dst.value = c.value;
                }
            }
        }

        const size_t subCount =
            skia_rs_fontmgr_linux_parsed_family_sub_fallback_count(parsed, fi);
        for (size_t si = 0; si < subCount; ++si) {
            SkString key = fm_android_bridge_slice_to_skstring(
                skia_rs_fontmgr_linux_parsed_family_sub_fallback_key(parsed, fi, si));
            auto subFam = std::make_unique<FontFamily>(basePath, true);
            subFam->fLanguages = fam->fLanguages;
            subFam->fVariant = fam->fVariant;
            subFam->fOrder = fam->fOrder;
            subFam->fFallbackFor = key;

            const size_t subFontCount =
                skia_rs_fontmgr_linux_parsed_family_sub_fallback_font_count(parsed, fi, si);
            for (size_t fni = 0; fni < subFontCount; ++fni) {
                FontMgrLinuxStrSlice fileSlice{nullptr, 0};
                int32_t idx = 0;
                int32_t weight = 0;
                uint8_t styleU8 = 0;
                size_t varCount = 0;
                if (!skia_rs_fontmgr_linux_parsed_family_sub_fallback_font_info(
                        parsed, fi, si, fni, &fileSlice, &idx, &weight, &styleU8, &varCount)) {
                    continue;
                }
                FontFileInfo& info = subFam->fFonts.push_back();
                info.fFileName = fm_android_bridge_slice_to_skstring(fileSlice);
                info.fIndex = idx;
                info.fWeight = weight;
                info.fStyle = fm_android_bridge_file_style_from_u8(styleU8);
                for (size_t vi = 0; vi < varCount; ++vi) {
                    FontMgrLinuxVariationCoord c{0, 0.0f};
                    if (skia_rs_fontmgr_linux_parsed_family_sub_fallback_font_var(
                            parsed, fi, si, fni, vi, &c)) {
                        auto& dst = info.fVariationDesignPosition.push_back();
                        dst.axis = c.axis;
                        dst.value = c.value;
                    }
                }
            }
            fam->fallbackFamilies.set(key, std::move(subFam));
        }

        outFamilies.push_back(std::move(fam));
    }
}

using FmAndroidBridgeStreamCache =
    skia_private::THashMap<SkString, std::unique_ptr<SkStreamAsset>>;

class FmAndroidBridgeTypeface final : public SkTypeface_proxy {
public:
    static sk_sp<FmAndroidBridgeTypeface> Make(sk_sp<SkTypeface> realTypeface,
                                               const SkFontStyle& style,
                                               bool isFixedPitch,
                                               const SkString& familyName,
                                               const TArray<SkLanguage, true>& lang,
                                               FontVariant variantStyle) {
        SkASSERT(realTypeface);
        return sk_sp<FmAndroidBridgeTypeface>(new FmAndroidBridgeTypeface(
            std::move(realTypeface), style, isFixedPitch, familyName, lang, variantStyle));
    }

    const SkString fFamilyName;
    const STArray<4, SkLanguage, true> fLang;
    const FontVariant fVariantStyle;

protected:
    FmAndroidBridgeTypeface(sk_sp<SkTypeface> realTypeface,
                            const SkFontStyle& style,
                            bool isFixedPitch,
                            const SkString& familyName,
                            const TArray<SkLanguage, true>& lang,
                            FontVariant variantStyle)
        : SkTypeface_proxy(std::move(realTypeface), style, isFixedPitch)
        , fFamilyName(familyName)
        , fLang(lang)
        , fVariantStyle(variantStyle) {}

    void onGetFamilyName(SkString* familyName) const override {
        *familyName = fFamilyName;
    }

    sk_sp<SkTypeface> onMakeClone(const SkFontArguments& args) const override {
        auto proxy = SkTypeface_proxy::onMakeClone(args);
        if (!proxy) {
            return nullptr;
        }
        return FmAndroidBridgeTypeface::Make(std::move(proxy),
                                             this->fontStyle(),
                                             this->isFixedPitch(),
                                             fFamilyName,
                                             fLang,
                                             fVariantStyle);
    }

    void onGetFontDescriptor(SkFontDescriptor* desc, bool* serialize) const override {
        SkTypeface_proxy::onGetFontDescriptor(desc, serialize);
        SkASSERT(desc);
        SkASSERT(serialize);
        desc->setFamilyName(fFamilyName.c_str());
        desc->setStyle(this->fontStyle());
        *serialize = false;
    }

    SkFontStyle onGetFontStyle() const override {
        return SkTypeface::onGetFontStyle();
    }

    bool onGetFixedPitch() const override {
        return SkTypeface::onGetFixedPitch();
    }
};

class FmAndroidBridgeStyleSet final : public SkFontStyleSet {
public:
    FmAndroidBridgeStyleSet(const FontFamily& family,
                            const SkFontScanner* scanner,
                            FmAndroidBridgeStreamCache& streamForPath) {
        const SkString* canonicalFamilyName =
            family.fNames.empty() ? nullptr : &family.fNames[0];

        for (int i = 0; i < family.fFonts.size(); ++i) {
            const FontFileInfo& fontFile = family.fFonts[i];

            SkString pathName(family.fBasePath);
            pathName.append(fontFile.fFileName);

            std::unique_ptr<SkStreamAsset>* streamPtr = streamForPath.find(pathName);
            if (!streamPtr) {
                streamPtr =
                    streamForPath.set(pathName, SkStream::MakeFromFile(pathName.c_str()));
            }
            if (!*streamPtr) {
                SkDEBUGF("Requested font file %s cannot be opened.\n", pathName.c_str());
                continue;
            }
            std::unique_ptr<SkStreamAsset> stream = (*streamPtr)->duplicate();
            if (!stream) {
                SkDEBUGF("Requested font file %s could not be duplicated.\n", pathName.c_str());
                continue;
            }

            SkFontArguments::VariationPosition position = {
                fontFile.fVariationDesignPosition.begin(),
                fontFile.fVariationDesignPosition.size(),
            };
            auto proxy = scanner->MakeFromStream(
                std::move(stream),
                SkFontArguments()
                    .setCollectionIndex(fontFile.fIndex)
                    .setVariationDesignPosition(position));
            if (!proxy) {
                SkDEBUGF("Requested font file %s does not have valid font data.\n",
                         pathName.c_str());
                continue;
            }

            const uint32_t variant =
                skia_rs_fontmgr_linux_android_resolve_variant(family.fVariant);

            SkString familyName;
            proxy->getFamilyName(&familyName);
            if (canonicalFamilyName != nullptr) {
                familyName = *canonicalFamilyName;
            }

            const FontMgrLinuxStyle resolved = skia_rs_fontmgr_linux_android_resolve_style(
                fm_android_bridge_to_ffi_style(proxy->fontStyle()),
                fontFile.fWeight,
                fm_android_bridge_file_style_to_u8(fontFile.fStyle));
            const SkFontStyle fontStyle = fm_android_bridge_from_ffi_style(resolved);

            const bool isFixedPitch = proxy->isFixedPitch();
            fStyles.push_back(FmAndroidBridgeTypeface::Make(
                std::move(proxy),
                fontStyle,
                isFixedPitch,
                familyName,
                family.fLanguages,
                variant));
        }
    }

    int count() override { return fStyles.size(); }

    void getStyle(int index, SkFontStyle* style, SkString* name) override {
        if (index < 0 || fStyles.size() <= index) {
            return;
        }
        if (style) {
            *style = fStyles[index]->fontStyle();
        }
        if (name) {
            name->reset();
        }
    }

    sk_sp<SkTypeface> createTypeface(int index) override {
        if (index < 0 || fStyles.size() <= index) {
            return nullptr;
        }
        return fStyles[index];
    }

    sk_sp<SkTypeface> matchStyle(const SkFontStyle& pattern) override {
        if (fStyles.empty()) {
            return nullptr;
        }
        AutoSTArray<16, FontMgrLinuxStyle> candidates(fStyles.size());
        for (int i = 0; i < fStyles.size(); ++i) {
            candidates[i] = fm_android_bridge_to_ffi_style(fStyles[i]->fontStyle());
        }
        const int best = skia_rs_fontmgr_linux_match_style_css3(
            fm_android_bridge_to_ffi_style(pattern),
            candidates.data(),
            static_cast<size_t>(fStyles.size()));
        return best >= 0 ? fStyles[best] : nullptr;
    }

    const TArray<sk_sp<FmAndroidBridgeTypeface>>& faces() const { return fStyles; }

private:
    TArray<sk_sp<FmAndroidBridgeTypeface>> fStyles;
};

class FmAndroidBridgeFontMgr final : public SkFontMgr {
public:
    FmAndroidBridgeFontMgr(const SkFontMgr_Android_CustomFonts* custom,
                           std::unique_ptr<SkFontScanner> scanner)
        : fScanner(std::move(scanner))
        , fIndex(skia_rs_fontmgr_linux_android_index_create()) {
        std::vector<std::unique_ptr<FontFamily>> families;
        const FontMgrLinuxSystemFontOrder order =
            skia_rs_fontmgr_linux_android_system_font_use_order(
                custom != nullptr,
                custom ? static_cast<int32_t>(custom->fSystemFontUse) : 0);

        if (order.load_custom_before && custom) {
            SkString base(custom->fBasePath);
            SkFontMgr_Android_Parser::GetCustomFontFamilies(
                families, base, custom->fFontsXml, custom->fFallbackFontsXml);
        }
        if (order.load_system) {
            SkFontMgr_Android_Parser::GetSystemFontFamilies(families);
        }
        if (order.load_custom_after && custom) {
            SkString base(custom->fBasePath);
            SkFontMgr_Android_Parser::GetCustomFontFamilies(
                families, base, custom->fFontsXml, custom->fFallbackFontsXml);
        }

        FmAndroidBridgeStreamCache streamForPath;
        int familyIndex = 0;
        for (std::unique_ptr<FontFamily>& family : families) {
            this->addFamily(*family, familyIndex++, streamForPath);
            for (const auto& [unused, fallbackFamily] : family->fallbackFamilies) {
                this->addFamily(*fallbackFamily, familyIndex++, streamForPath);
            }
        }
        skia_rs_fontmgr_linux_android_index_finalize_default(fIndex.get());
    }

protected:
    int onCountFamilies() const override {
        return static_cast<int>(
            skia_rs_fontmgr_linux_android_index_count_families(fIndex.get()));
    }

    void onGetFamilyName(int index, SkString* familyName) const override {
        if (index < 0) {
            familyName->reset();
            return;
        }
        const int count = this->onCountFamilies();
        if (index >= count) {
            familyName->reset();
            return;
        }
        FontMgrLinuxStrSlice name = skia_rs_fontmgr_linux_android_index_family_name(
            fIndex.get(), static_cast<size_t>(index));
        if (!name.ptr || name.len == 0) {
            familyName->reset();
        } else {
            familyName->set(reinterpret_cast<const char*>(name.ptr), name.len);
        }
    }

    sk_sp<SkFontStyleSet> onCreateStyleSet(int index) const override {
        if (index < 0) {
            return nullptr;
        }
        const int setIdx = skia_rs_fontmgr_linux_android_index_create_style_set(
            fIndex.get(), static_cast<size_t>(index));
        if (setIdx < 0 || setIdx >= fStyleSets.size()) {
            return nullptr;
        }
        return fStyleSets[setIdx];
    }

    sk_sp<SkFontStyleSet> onMatchFamily(const char familyName[]) const override {
        if (!familyName) {
            return nullptr;
        }
        const int setIdx =
            skia_rs_fontmgr_linux_android_index_match_family(fIndex.get(), familyName);
        if (setIdx < 0 || setIdx >= fStyleSets.size()) {
            return nullptr;
        }
        return fStyleSets[setIdx];
    }

    sk_sp<SkTypeface> onMatchFamilyStyle(const char familyName[],
                                         const SkFontStyle& style) const override {
        sk_sp<SkFontStyleSet> sset(this->matchFamily(familyName));
        return sset->matchStyle(style);
    }

    static bool fm_android_bridge_has_glyph_cb(void* ctx, uint32_t faceId, uint32_t ch) {
        const auto* self = static_cast<const FmAndroidBridgeFontMgr*>(ctx);
        if (faceId >= static_cast<uint32_t>(self->fAllFaces.size())) {
            return false;
        }
        return self->fAllFaces[faceId]->unicharToGlyph(static_cast<SkUnichar>(ch)) != 0;
    }

    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char familyName[],
                                                  const SkFontStyle& style,
                                                  const char* bcp47[],
                                                  int bcp47Count,
                                                  SkUnichar character) const override {
        const int faceId = skia_rs_fontmgr_linux_android_index_match_character(
            fIndex.get(),
            familyName,
            fm_android_bridge_to_ffi_style(style),
            bcp47,
            bcp47Count,
            static_cast<uint32_t>(character),
            &FmAndroidBridgeFontMgr::fm_android_bridge_has_glyph_cb,
            const_cast<FmAndroidBridgeFontMgr*>(this));
        if (faceId < 0 || faceId >= fAllFaces.size()) {
            return nullptr;
        }
        return fAllFaces[faceId];
    }

    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return this->makeFromStream(
            std::make_unique<SkMemoryStream>(std::move(data)), ttcIndex);
    }

    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        std::unique_ptr<SkStreamAsset> stream = SkStream::MakeFromFile(path);
        return stream ? this->makeFromStream(std::move(stream), ttcIndex) : nullptr;
    }

    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                            int ttcIndex) const override {
        return this->makeFromStream(std::move(stream),
                                    SkFontArguments().setCollectionIndex(ttcIndex));
    }

    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                           const SkFontArguments& args) const override {
        return fScanner->MakeFromStream(std::move(stream), args);
    }

    sk_sp<SkTypeface> onLegacyMakeTypeface(const char familyName[],
                                           SkFontStyle style) const override {
        if (familyName) {
            return this->onMatchFamilyStyle(familyName, style);
        }
        const int defIdx =
            skia_rs_fontmgr_linux_android_index_default_style_set(fIndex.get());
        if (defIdx >= 0 && defIdx < fStyleSets.size()) {
            return fStyleSets[defIdx]->matchStyle(style);
        }
        return SkTypeface::MakeEmpty();
    }

private:
    void addFamily(FontFamily& family,
                   int familyIndex,
                   FmAndroidBridgeStreamCache& streamForPath) {
        if (family.fIsFallbackFont && family.fNames.empty()) {
            uint8_t buf[32];
            const size_t len = skia_rs_fontmgr_linux_android_format_fallback_name(
                familyIndex, buf, sizeof(buf));
            family.fNames.emplace_back(reinterpret_cast<const char*>(buf), len);
        }

        sk_sp<FmAndroidBridgeStyleSet> newSet =
            sk_make_sp<FmAndroidBridgeStyleSet>(family, fScanner.get(), streamForPath);
        if (newSet->count() == 0) {
            return;
        }

        const size_t setIdx = skia_rs_fontmgr_linux_android_index_begin_style_set(
            fIndex.get(),
            reinterpret_cast<const uint8_t*>(family.fFallbackFor.data()),
            family.fFallbackFor.size());
        SkASSERT(setIdx == static_cast<size_t>(fStyleSets.size()));
        fStyleSets.push_back(newSet);

        for (const sk_sp<FmAndroidBridgeTypeface>& face : newSet->faces()) {
            const uint32_t faceId = static_cast<uint32_t>(fAllFaces.size());
            fAllFaces.push_back(face);

            AutoSTArray<4, FontMgrLinuxStrSlice> langSlices(face->fLang.size());
            for (int li = 0; li < face->fLang.size(); ++li) {
                const SkString& tag = face->fLang[li].getTag();
                langSlices[li] = FontMgrLinuxStrSlice{
                    reinterpret_cast<const uint8_t*>(tag.data()),
                    tag.size(),
                };
            }
            skia_rs_fontmgr_linux_android_index_add_face(
                fIndex.get(),
                setIdx,
                faceId,
                fm_android_bridge_to_ffi_style(face->fontStyle()),
                face->fVariantStyle,
                langSlices.data(),
                static_cast<size_t>(face->fLang.size()));
        }

        AutoSTArray<8, FontMgrLinuxStrSlice> nameSlices(family.fNames.size());
        for (int ni = 0; ni < family.fNames.size(); ++ni) {
            nameSlices[ni] = FontMgrLinuxStrSlice{
                reinterpret_cast<const uint8_t*>(family.fNames[ni].data()),
                family.fNames[ni].size(),
            };
        }
        skia_rs_fontmgr_linux_android_index_register_family(
            fIndex.get(),
            setIdx,
            nameSlices.data(),
            static_cast<size_t>(family.fNames.size()),
            family.fIsFallbackFont,
            familyIndex);
    }

    std::unique_ptr<SkFontScanner> fScanner;
    std::unique_ptr<FontMgrLinuxAndroidIndex, FmAndroidBridgeIndexDeleter> fIndex;
    TArray<sk_sp<FmAndroidBridgeStyleSet>> fStyleSets;
    TArray<sk_sp<FmAndroidBridgeTypeface>> fAllFaces;
};

}  // namespace

// ============================================================================
// Public Symbols: SkLanguage, SkFontMgr_Android_Parser, SkFontMgr_New_Android
// ============================================================================

SkLanguage SkLanguage::getParent() const {
    SkASSERT(!fTag.isEmpty());
    const size_t parentLen = skia_rs_fontmgr_linux_language_parent_len(
        reinterpret_cast<const uint8_t*>(fTag.data()), fTag.size());
    if (parentLen == 0) {
        return SkLanguage();
    }
    return SkLanguage(fTag.c_str(), parentLen);
}

void SkFontMgr_Android_Parser::GetSystemFontFamilies(
        std::vector<std::unique_ptr<FontFamily>>& fontFamilies) {
    std::unique_ptr<FontMgrLinuxParsedFamilies, FmAndroidBridgeParsedDeleter> parsed(
        skia_rs_fontmgr_linux_android_parse_system());
    fm_android_bridge_materialize_families(parsed.get(), fontFamilies);
}

void SkFontMgr_Android_Parser::GetCustomFontFamilies(
        std::vector<std::unique_ptr<FontFamily>>& fontFamilies,
        const SkString& basePath,
        const char* fontsXml,
        const char* fallbackFontsXml,
        const char* langFallbackFontsDir) {
    std::unique_ptr<FontMgrLinuxParsedFamilies, FmAndroidBridgeParsedDeleter> parsed(
        skia_rs_fontmgr_linux_android_parse_custom(
            reinterpret_cast<const uint8_t*>(basePath.data()),
            basePath.size(),
            fontsXml,
            fallbackFontsXml,
            langFallbackFontsDir));
    fm_android_bridge_materialize_families(parsed.get(), fontFamilies);
}

sk_sp<SkFontMgr> SkFontMgr_New_Android(const SkFontMgr_Android_CustomFonts* custom,
                                       std::unique_ptr<SkFontScanner> scanner) {
    if (custom) {
        SkASSERT(0 <= custom->fSystemFontUse);
        SkASSERT(custom->fSystemFontUse <= SkFontMgr_Android_CustomFonts::kPreferSystem);
    }
    return sk_make_sp<FmAndroidBridgeFontMgr>(custom, std::move(scanner));
}
