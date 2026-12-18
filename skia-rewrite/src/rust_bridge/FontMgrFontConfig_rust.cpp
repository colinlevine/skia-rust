/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for `skia-rs-fontconfig-linux-opt` (`P6B.1`):
//   - src/ports/SkFontMgr_fontconfig.cpp

#include "include/core/SkData.h"
#include "include/core/SkDataTable.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontScanner.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/ports/SkFontMgr_fontconfig.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkThreadAnnotations.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkOSFile.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTypefaceCache.h"
#include "src/ports/SkFontMgr_fontconfig_priv.h"
#include "src/ports/SkTypeface_proxy.h"
#include "src/rust_bridge/gen/skia_rs_fontconfig_opt.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <fontconfig/fontconfig.h>
#include <memory>
#include <utility>
#include <vector>

using namespace skia_private;

#ifndef FC_POSTSCRIPT_NAME
#define FC_POSTSCRIPT_NAME "postscriptname"
#endif

namespace {

SkMutex& f_c_mutex() {
    static SkMutex& mutex = *(new SkMutex);
    return mutex;
}

class FCLocker {
    static void lock() SK_NO_THREAD_SAFETY_ANALYSIS {
        if (skia_rs_fontconfig_opt_needs_global_lock(FcGetVersion())) {
            f_c_mutex().acquire();
        }
    }
    static void unlock() SK_NO_THREAD_SAFETY_ANALYSIS {
        AssertHeld();
        if (skia_rs_fontconfig_opt_needs_global_lock(FcGetVersion())) {
            f_c_mutex().release();
        }
    }

public:
    FCLocker() { lock(); }
    ~FCLocker() { unlock(); }

    static void AssertHeld() {
        SkDEBUGCODE(if (skia_rs_fontconfig_opt_needs_global_lock(FcGetVersion())) {
            f_c_mutex().assertHeld();
        })
    }
};

template <typename T, void (*D)(T*)> void FcTDestroy(T* t) {
    FCLocker::AssertHeld();
    D(t);
}

template <typename T, T* (*C)(), void (*D)(T*)>
class [[nodiscard]] SkAutoFc : public SkAutoTCallVProc<T, FcTDestroy<T, D>> {
    using inherited = SkAutoTCallVProc<T, FcTDestroy<T, D>>;

public:
    SkAutoFc() : inherited(C()) {
        T* obj = this->operator T*();
        SkASSERT_RELEASE(nullptr != obj);
    }
    explicit SkAutoFc(T* obj) : inherited(obj) {}
    SkAutoFc(const SkAutoFc&) = delete;
    SkAutoFc(SkAutoFc&& that) : inherited(std::move(that)) {}
};

using SkAutoFcCharSet = SkAutoFc<FcCharSet, FcCharSetCreate, FcCharSetDestroy>;
using SkAutoFcConfig = SkAutoFc<FcConfig, FcConfigCreate, FcConfigDestroy>;
using SkAutoFcFontSet = SkAutoFc<FcFontSet, FcFontSetCreate, FcFontSetDestroy>;
using SkAutoFcLangSet = SkAutoFc<FcLangSet, FcLangSetCreate, FcLangSetDestroy>;
using SkAutoFcObjectSet = SkAutoFc<FcObjectSet, FcObjectSetCreate, FcObjectSetDestroy>;
using SkAutoFcPattern = SkAutoFc<FcPattern, FcPatternCreate, FcPatternDestroy>;

bool get_bool(FcPattern* pattern, const char object[], bool missing = false) {
    FcBool value = FcFalse;
    if (FcPatternGetBool(pattern, object, 0, &value) != FcResultMatch) {
        return missing;
    }
    return value != FcFalse;
}

int get_int(FcPattern* pattern, const char object[], int missing) {
    int value = 0;
    if (FcPatternGetInteger(pattern, object, 0, &value) != FcResultMatch) {
        return missing;
    }
    return value;
}

const char* get_string(FcPattern* pattern, const char object[], const char* missing = "") {
    FcChar8* value = nullptr;
    if (FcPatternGetString(pattern, object, 0, &value) != FcResultMatch) {
        return missing;
    }
    return reinterpret_cast<const char*>(value);
}

const FcMatrix* get_matrix(FcPattern* pattern, const char object[]) {
    FcMatrix* matrix = nullptr;
    if (FcPatternGetMatrix(pattern, object, 0, &matrix) != FcResultMatch) {
        return nullptr;
    }
    return matrix;
}

FontconfigOptFontStyle to_ffi_style(const SkFontStyle& s) {
    return FontconfigOptFontStyle{
            static_cast<int32_t>(s.weight()),
            static_cast<int32_t>(s.width()),
            static_cast<uint8_t>(s.slant()),
    };
}

SkFontStyle from_ffi_style(FontconfigOptFontStyle s) {
    return SkFontStyle(s.weight, s.width, static_cast<SkFontStyle::Slant>(s.slant));
}

SkFontStyle skfontstyle_from_fcpattern(FcPattern* pattern) {
    int fcWeight = get_int(pattern, FC_WEIGHT, FC_WEIGHT_REGULAR);
    int fcWidth = get_int(pattern, FC_WIDTH, FC_WIDTH_NORMAL);
    int fcSlant = get_int(pattern, FC_SLANT, FC_SLANT_ROMAN);
    return from_ffi_style(skia_rs_fontconfig_opt_style_from_fc(fcWeight, fcWidth, fcSlant));
}

void fcpattern_from_skfontstyle(SkFontStyle style, FcPattern* pattern) {
    FCLocker::AssertHeld();
    FontconfigOptFcStyle fc = skia_rs_fontconfig_opt_fc_from_style(to_ffi_style(style));
    FcPatternAddInteger(pattern, FC_WEIGHT, fc.weight);
    FcPatternAddInteger(pattern, FC_WIDTH, fc.width);
    FcPatternAddInteger(pattern, FC_SLANT, fc.slant);
}

SkString resolve_sysroot_string(const SkString& sysroot, const char* filename) {
    FontconfigOptBytes bytes = skia_rs_fontconfig_opt_resolve_sysroot_path(
            sysroot.isEmpty() ? nullptr : sysroot.c_str(), filename);
    SkString out(reinterpret_cast<const char*>(bytes.ptr), bytes.len);
    skia_rs_fontconfig_opt_free_bytes(bytes);
    return out;
}

class SkTypeface_fontconfig : public SkTypeface_proxy {
public:
    static sk_sp<SkTypeface> Make(SkAutoFcPattern pattern,
                                  SkString sysroot,
                                  SkFontScanner* scanner) {
        SkString resolvedFilename;
        FCLocker lock;
        const char* filename = get_string(pattern, FC_FILE);
        if (!sysroot.isEmpty()) {
            resolvedFilename = resolve_sysroot_string(sysroot, filename);
            if (sk_exists(resolvedFilename.c_str(), kRead_SkFILE_Flag)) {
                filename = resolvedFilename.c_str();
            }
        }
        int ttcIndex = get_int(pattern, FC_INDEX, 0);
        auto realTypeface = scanner->MakeFromStream(
                SkStream::MakeFromFile(filename), SkFontArguments().setCollectionIndex(ttcIndex));
        if (!realTypeface) {
            pattern.reset();
            return nullptr;
        }

        SkFontStyle proxyStyle = skfontstyle_from_fcpattern(pattern);
        return sk_sp(new SkTypeface_fontconfig(
                std::move(realTypeface), std::move(pattern), proxyStyle, nullptr));
    }

    mutable SkAutoFcPattern fPattern;
    SkFontStyle fOriginalRealStyle;

protected:
    void onGetFamilyName(SkString* familyName) const override {
        *familyName = get_string(fPattern, FC_FAMILY);
    }

    SkFontStyle onGetFontStyle() const override { return SkTypeface::onGetFontStyle(); }

    void onGetFontDescriptor(SkFontDescriptor* desc, bool* serialize) const override {
        FCLocker lock;
        SkTypeface_proxy::onGetFontDescriptor(desc, serialize);
        desc->setFamilyName(get_string(fPattern, FC_FAMILY));
        desc->setFullName(get_string(fPattern, FC_FULLNAME));
        desc->setPostscriptName(get_string(fPattern, FC_POSTSCRIPT_NAME));
        desc->setStyle(this->fontStyle());
        *serialize = false;
    }

    void onFilterRec(SkScalerContextRec* rec) const override {
        const FcMatrix* fcMatrix = get_matrix(fPattern, FC_MATRIX);
        bool fcOutline = get_bool(fPattern, FC_OUTLINE, true);
        if (fcMatrix) {
            float post2x2[4] = {
                    rec->fPost2x2[0][0],
                    rec->fPost2x2[0][1],
                    rec->fPost2x2[1][0],
                    rec->fPost2x2[1][1],
            };
            const double mat[4] = {fcMatrix->xx, fcMatrix->xy, fcMatrix->yx, fcMatrix->yy};
            skia_rs_fontconfig_opt_filter_rec_matrix(post2x2, mat, fcOutline);
            rec->fPost2x2[0][0] = post2x2[0];
            rec->fPost2x2[0][1] = post2x2[1];
            rec->fPost2x2[1][0] = post2x2[2];
            rec->fPost2x2[1][1] = post2x2[3];
        }
        if (get_bool(fPattern, FC_EMBOLDEN)) {
            rec->fFlags |= SkScalerContext::kEmbolden_Flag;
        }
        SkTypeface_proxy::onFilterRec(rec);
    }

    std::unique_ptr<SkAdvancedTypefaceMetrics> onGetAdvancedMetrics() const override {
        std::unique_ptr<SkAdvancedTypefaceMetrics> info = SkTypeface_proxy::onGetAdvancedMetrics();
        if (skia_rs_fontconfig_opt_should_mark_other_font(get_matrix(fPattern, FC_MATRIX) != nullptr,
                                                          get_bool(fPattern, FC_EMBOLDEN))) {
            info->fType = SkAdvancedTypefaceMetrics::kOther_Font;
        }
        return info;
    }

    ~SkTypeface_fontconfig() override {
        FCLocker lock;
        fPattern.reset();
    }

    sk_sp<SkTypeface> onMakeClone(const SkFontArguments& args) const override {
        sk_sp<SkTypeface> realTypeface = SkTypeface_proxy::onMakeClone(args);
        if (!realTypeface) {
            return nullptr;
        }
        SkAutoFcPattern pattern;
        {
            FCLocker lock;
            FcPatternReference(fPattern);
            pattern.reset(fPattern.get());
        }

        SkFontStyle originalProxyStyle = skfontstyle_from_fcpattern(pattern);
        SkFontStyle newProxyStyle = from_ffi_style(skia_rs_fontconfig_opt_compute_clone_style(
                to_ffi_style(originalProxyStyle),
                to_ffi_style(fOriginalRealStyle),
                to_ffi_style(realTypeface->fontStyle())));

        return sk_sp(new SkTypeface_fontconfig(
                std::move(realTypeface), std::move(pattern), newProxyStyle, &fOriginalRealStyle));
    }

private:
    SkTypeface_fontconfig(sk_sp<SkTypeface> realTypeface,
                          SkAutoFcPattern pattern,
                          const SkFontStyle& proxyStyle,
                          const SkFontStyle* originalRealStyle)
            : SkTypeface_proxy(realTypeface,
                               proxyStyle,
                               skia_rs_fontconfig_opt_is_fixed_pitch(
                                       get_int(pattern, FC_SPACING, FC_PROPORTIONAL)))
            , fPattern(std::move(pattern))
            , fOriginalRealStyle(originalRealStyle ? *originalRealStyle
                                                   : SkTypeface_proxy::onGetFontStyle()) {}
};

class SkFontMgr_fontconfig : public SkFontMgr {
    mutable SkAutoFcConfig fFC;
    const SkString fSysroot;
    const sk_sp<SkDataTable> fFamilyNames;
    std::unique_ptr<SkFontScanner> fScanner;

    class StyleSet : public SkFontStyleSet {
    public:
        StyleSet(sk_sp<SkFontMgr_fontconfig> parent, SkAutoFcFontSet fontSet, SkString familyName)
                : fFontMgr(std::move(parent))
                , fFontSet(std::move(fontSet))
                , fFamilyName(std::move(familyName)) {}

        ~StyleSet() override {
            FCLocker lock;
            fFontSet.reset();
        }

        int count() override { return fFontSet->nfont; }

        void getStyle(int index, SkFontStyle* style, SkString* styleName) override {
            if (index < 0 || fFontSet->nfont <= index) {
                return;
            }
            FCLocker lock;
            if (style) {
                *style = skfontstyle_from_fcpattern(fFontSet->fonts[index]);
            }
            if (styleName) {
                *styleName = get_string(fFontSet->fonts[index], FC_STYLE);
            }
        }

        sk_sp<SkTypeface> createTypeface(int index) override {
            if (index < 0 || fFontSet->nfont <= index) {
                return nullptr;
            }
            SkAutoFcPattern match([this, &index]() {
                FCLocker lock;
                FcPatternReference(fFontSet->fonts[index]);
                return fFontSet->fonts[index];
            }());
            return fFontMgr->createTypefaceFromFcPattern(std::move(match));
        }

        sk_sp<SkTypeface> matchStyle(const SkFontStyle& style) override {
            SkAutoFcPattern match([this, &style]() {
                FCLocker lock;
                SkAutoFcPattern pattern;
                FcPatternAddString(
                        pattern, FC_FAMILY, reinterpret_cast<const FcChar8*>(fFamilyName.c_str()));
                fcpattern_from_skfontstyle(style, pattern);
                FcConfigSubstitute(fFontMgr->fFC, pattern, FcMatchPattern);
                FcDefaultSubstitute(pattern);

                FcResult result;
                FcFontSet* fontSets[1] = {fFontSet};
                return FcFontSetMatch(
                        fFontMgr->fFC, fontSets, std::size(fontSets), pattern, &result);
            }());
            return fFontMgr->createTypefaceFromFcPattern(std::move(match));
        }

    private:
        sk_sp<SkFontMgr_fontconfig> fFontMgr;
        SkAutoFcFontSet fFontSet;
        const SkString fFamilyName;
    };

    static sk_sp<SkDataTable> GetFamilyNames(FcConfig* fcconfig) {
        FCLocker lock;

        std::vector<const char*> allNames;
        std::vector<FontconfigOptStrSlice> allSlices;

        static constexpr auto fcNameSet =
                std::to_array<FcSetName>({FcSetSystem, FcSetApplication});
        for (int setIndex = 0; setIndex < static_cast<int>(std::size(fcNameSet)); ++setIndex) {
            FcFontSet* allFonts = FcConfigGetFonts(fcconfig, fcNameSet[setIndex]);
            if (nullptr == allFonts) {
                continue;
            }
            for (int fontIndex = 0; fontIndex < allFonts->nfont; ++fontIndex) {
                FcPattern* current = allFonts->fonts[fontIndex];
                for (int id = 0;; ++id) {
                    FcChar8* fcFamilyName = nullptr;
                    FcResult result = FcPatternGetString(current, FC_FAMILY, id, &fcFamilyName);
                    if (FcResultNoId == result) {
                        break;
                    }
                    if (FcResultMatch != result || !fcFamilyName) {
                        continue;
                    }
                    const char* familyName = reinterpret_cast<const char*>(fcFamilyName);
                    allNames.push_back(familyName);
                    allSlices.push_back(FontconfigOptStrSlice{
                            reinterpret_cast<const uint8_t*>(familyName), strlen(familyName)});
                }
            }
        }

        std::vector<size_t> uniqueIndices(allSlices.size());
        size_t uniqueCount = skia_rs_fontconfig_opt_dedup_family_names(
                allSlices.data(), allSlices.size(), uniqueIndices.data(), uniqueIndices.size());

        SkTDArray<const char*> names;
        SkTDArray<size_t> sizes;
        names.reserve(static_cast<int>(uniqueCount));
        sizes.reserve(static_cast<int>(uniqueCount));
        for (size_t i = 0; i < uniqueCount; ++i) {
            const char* n = allNames[uniqueIndices[i]];
            *names.append() = n;
            *sizes.append() = strlen(n) + 1;
        }

        return SkDataTable::MakeCopyArrays(
                reinterpret_cast<void const* const*>(names.begin()), sizes.begin(), names.size());
    }

    static bool FindByFcPattern(SkTypeface* cached, void* ctx) {
        auto* cshFace = static_cast<SkTypeface_fontconfig*>(cached);
        auto* ctxPattern = static_cast<FcPattern*>(ctx);
        return FcTrue == FcPatternEqual(cshFace->fPattern, ctxPattern);
    }

    mutable SkMutex fTFCacheMutex;
    mutable SkTypefaceCache fTFCache;

    sk_sp<SkTypeface> createTypefaceFromFcPattern(SkAutoFcPattern pattern,
                                                  bool checkAccessible = false) const {
        if (!pattern) {
            return nullptr;
        }
        SkAutoMutexExclusive ama(fTFCacheMutex);
        sk_sp<SkTypeface> face = [&]() {
            FCLocker lock;
            sk_sp<SkTypeface> found = fTFCache.findByProcAndRef(FindByFcPattern, pattern);
            if (found || (checkAccessible && !FontAccessible(pattern))) {
                pattern.reset();
            }
            return found;
        }();
        if (!face && pattern) {
            face = SkTypeface_fontconfig::Make(std::move(pattern), fSysroot, fScanner.get());
            if (face) {
                fTFCache.add(face);
            }
        }
        return face;
    }

    struct FallbackSet {
        SkAutoFcPattern fPattern;
        FcPattern* fBestRanked = nullptr;
        THashMap<uint32_t, sk_sp<SkTypeface>> fTypefaces;

        ~FallbackSet() {
            fTypefaces.reset();
            FCLocker lock;
            fPattern.reset();
        }
    };

    static void DestroyFallbackSetHandle(size_t handle) {
        delete reinterpret_cast<FallbackSet*>(handle);
    }

    struct CoverageHandles {
        TArray<FcPattern*> fFonts;
        struct CharSet {
            int fFont;
            FcCharSet* fCharSet;
        };
        TArray<CharSet> fCharSets;
    };

    mutable SkMutex fFallbackMutex;
    mutable FontconfigOptFallbackLru* fFallbackLru SK_GUARDED_BY(fFallbackMutex);
    mutable FontconfigOptCoverageEngine* fCoverageEngine SK_GUARDED_BY(fFallbackMutex);
    mutable CoverageHandles fCoverageHandles SK_GUARDED_BY(fFallbackMutex);

public:
    SkFontMgr_fontconfig(FcConfig* config, std::unique_ptr<SkFontScanner> scanner)
            : fFC(config ? config : FcInitLoadConfigAndFonts())
            , fSysroot(reinterpret_cast<const char*>(FcConfigGetSysRoot(fFC)))
            , fFamilyNames(GetFamilyNames(fFC))
            , fScanner(std::move(scanner))
            , fFallbackLru(skia_rs_fontconfig_opt_fallback_lru_create(64))
            , fCoverageEngine(skia_rs_fontconfig_opt_coverage_create()) {
        SkASSERT(fScanner);
    }

    ~SkFontMgr_fontconfig() override {
        {
            SkAutoMutexExclusive ama(fFallbackMutex);
            skia_rs_fontconfig_opt_fallback_lru_destroy(fFallbackLru, DestroyFallbackSetHandle);
            fFallbackLru = nullptr;
            skia_rs_fontconfig_opt_coverage_destroy(fCoverageEngine);
            fCoverageEngine = nullptr;
        }
        FCLocker lock;
        fFC.reset();
    }

protected:
    int onCountFamilies() const override { return fFamilyNames->count(); }

    void onGetFamilyName(int index, SkString* familyName) const override {
        familyName->set(fFamilyNames->atStr(index));
    }

    sk_sp<SkFontStyleSet> onCreateStyleSet(int index) const override {
        return this->onMatchFamily(fFamilyNames->atStr(index));
    }

    static bool AnyStringMatching(FcPattern* font, FcPattern* pattern, const char* object) {
        auto collect = [](FcPattern* p,
                          const char* obj,
                          STArray<32, FontconfigOptStrSlice>& out) {
            static constexpr int kMaxId = 65536;
            for (int id = 0; id < kMaxId; ++id) {
                FcChar8* s = nullptr;
                FcResult result = FcPatternGetString(p, obj, id, &s);
                if (result == FcResultNoId) {
                    break;
                }
                if (result == FcResultMatch && s) {
                    const char* cs = reinterpret_cast<const char*>(s);
                    out.push_back(FontconfigOptStrSlice{
                            reinterpret_cast<const uint8_t*>(cs), strlen(cs)});
                }
            }
        };

        STArray<32, FontconfigOptStrSlice> fontStrings;
        STArray<32, FontconfigOptStrSlice> patternStrings;
        collect(font, object, fontStrings);
        collect(pattern, object, patternStrings);

        return skia_rs_fontconfig_opt_any_string_matching(
                fontStrings.data(), fontStrings.size(),
                patternStrings.data(), patternStrings.size());
    }

    bool FontAccessible(FcPattern* font) const {
        const char* filename = get_string(font, FC_FILE, nullptr);
        if (nullptr == filename) {
            return false;
        }
        if (!fSysroot.isEmpty()) {
            SkString resolvedFilename = resolve_sysroot_string(fSysroot, filename);
            if (sk_exists(resolvedFilename.c_str(), kRead_SkFILE_Flag)) {
                auto file = SkData::MakeFromFileName(resolvedFilename.c_str());
                return file && fScanner->scanFile(SkMemoryStream::Make(file).get(), nullptr);
            }
        }
        if (sk_exists(filename, kRead_SkFILE_Flag)) {
            auto file = SkData::MakeFromFileName(filename);
            return file && fScanner->scanFile(SkMemoryStream::Make(file).get(), nullptr);
        }
        return false;
    }

    static bool FontFamilyNameMatches(FcPattern* font, FcPattern* pattern) {
        return AnyStringMatching(font, pattern, FC_FAMILY);
    }

    static bool FontContainsCharacter(FcPattern* font, uint32_t character) {
        FcCharSet* matchCharSet = nullptr;
        for (int charSetId = 0;; ++charSetId) {
            FcResult result = FcPatternGetCharSet(font, FC_CHARSET, charSetId, &matchCharSet);
            if (FcResultNoId == result) {
                break;
            }
            if (FcResultMatch != result) {
                continue;
            }
            if (FcCharSetHasChar(matchCharSet, character)) {
                return true;
            }
        }
        return false;
    }

    sk_sp<SkFontStyleSet> onMatchFamily(const char familyName[]) const override {
        if (!familyName) {
            return nullptr;
        }
        FCLocker lock;

        SkAutoFcPattern pattern;
        FcPatternAddString(pattern, FC_FAMILY, reinterpret_cast<const FcChar8*>(familyName));
        FcConfigSubstitute(fFC, pattern, FcMatchPattern);
        FcDefaultSubstitute(pattern);

        SkAutoFcPattern strongPattern(FcPatternDuplicate(pattern));
        SkFontMgr_fontconfig_priv::remove_weak(strongPattern, FC_FAMILY);
        FcPattern* matchPattern = strongPattern;

        SkAutoFcFontSet matches;
        static constexpr auto fcNameSet =
                std::to_array<FcSetName>({FcSetSystem, FcSetApplication});
        for (int setIndex = 0; setIndex < static_cast<int>(std::size(fcNameSet)); ++setIndex) {
            FcFontSet* allFonts = FcConfigGetFonts(fFC, fcNameSet[setIndex]);
            if (nullptr == allFonts) {
                continue;
            }
            for (int fontIndex = 0; fontIndex < allFonts->nfont; ++fontIndex) {
                FcPattern* font = allFonts->fonts[fontIndex];
                if (FontFamilyNameMatches(font, matchPattern) && FontAccessible(font)) {
                    FcFontSetAdd(matches, FcFontRenderPrepare(fFC, pattern, font));
                }
            }
        }

        return sk_sp<SkFontStyleSet>(
                new StyleSet(sk_ref_sp(this), std::move(matches), SkString(familyName)));
    }

    sk_sp<SkTypeface> onMatchFamilyStyle(const char familyName[],
                                         const SkFontStyle& style) const override {
        SkAutoFcPattern font([this, &familyName, &style]() {
            FCLocker lock;

            SkAutoFcPattern pattern;
            FcPatternAddString(pattern, FC_FAMILY, reinterpret_cast<const FcChar8*>(familyName));
            fcpattern_from_skfontstyle(style, pattern);
            FcConfigSubstitute(fFC, pattern, FcMatchPattern);
            FcDefaultSubstitute(pattern);

            FcPattern* matchPattern = nullptr;
            SkAutoFcPattern strongPattern(nullptr);
            if (familyName) {
                strongPattern.reset(FcPatternDuplicate(pattern));
                SkFontMgr_fontconfig_priv::remove_weak(strongPattern, FC_FAMILY);
                matchPattern = strongPattern;
            } else {
                matchPattern = pattern;
            }

            FcResult result;
            SkAutoFcPattern matched(FcFontMatch(fFC, pattern, &result));
            if (!matched || !FontFamilyNameMatches(matched, matchPattern) ||
                !FontAccessible(matched)) {
                matched.reset();
            }
            return matched;
        }());
        return createTypefaceFromFcPattern(std::move(font));
    }

    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char familyName[],
                                                  const SkFontStyle& style,
                                                  const char* bcp47[],
                                                  int bcp47Count,
                                                  SkUnichar character) const override {
        FontconfigOptBytes key = skia_rs_fontconfig_opt_build_fallback_key(
                familyName,
                to_ffi_style(style),
                bcp47,
                bcp47Count > 0 ? static_cast<size_t>(bcp47Count) : 0);

        SkAutoMutexExclusive ama(fFallbackMutex);
        size_t setHandle =
                skia_rs_fontconfig_opt_fallback_lru_find(fFallbackLru, key.ptr, key.len);
        FallbackSet* set = reinterpret_cast<FallbackSet*>(setHandle);
        if (!set) {
            set = this->makeFallbackSet(familyName, style, bcp47, bcp47Count).release();
            size_t evicted = skia_rs_fontconfig_opt_fallback_lru_insert(
                    fFallbackLru, key.ptr, key.len, reinterpret_cast<size_t>(set));
            if (evicted != 0) {
                DestroyFallbackSetHandle(evicted);
            }
        }
        skia_rs_fontconfig_opt_free_bytes(key);

        SkAutoFcPattern font(nullptr);
        uint32_t classId = 0;
        {
            FCLocker lock;
            classId = this->coverageClass(character);
            if (classId == 0) {
                return nullptr;
            }
            if (sk_sp<SkTypeface>* typeface = set->fTypefaces.find(classId)) {
                return *typeface;
            }

            size_t classLen = 0;
            const uint32_t* fontIndices = skia_rs_fontconfig_opt_coverage_class_fonts(
                    fCoverageEngine, classId, &classLen);
            STArray<32, FcPattern*> classFonts;
            classFonts.reserve_exact(static_cast<int>(classLen));
            for (size_t i = 0; i < classLen; ++i) {
                classFonts.push_back(fCoverageHandles.fFonts[fontIndices[i]]);
            }

            FcFontSet classSet = {classFonts.size(), classFonts.size(), classFonts.data()};
            FcFontSet bestSet = {1, 1, &set->fBestRanked};
            FcFontSet* sets[] = {&classSet, &bestSet};

            SkAutoFcPattern pattern(FcPatternDuplicate(set->fPattern));
            SkAutoFcCharSet charSet;
            FcCharSetAddChar(charSet, character);
            FcPatternAddCharSet(pattern, FC_CHARSET, charSet);
            FcResult result;
            font.reset(FcFontSetMatch(fFC, sets, set->fBestRanked ? 2 : 1, pattern, &result));
            if (!font || !FontContainsCharacter(font, character)) {
                font.reset();
            }
        }
        sk_sp<SkTypeface> typeface = this->createTypefaceFromFcPattern(std::move(font), true);
        set->fTypefaces.set(classId, typeface);
        return typeface;
    }

    uint32_t coverageClass(SkUnichar character) const SK_REQUIRES(fFallbackMutex) {
        FCLocker::AssertHeld();
        if (!skia_rs_fontconfig_opt_coverage_is_initialized(fCoverageEngine)) {
            skia_rs_fontconfig_opt_coverage_mark_initialized(fCoverageEngine);
            for (FcSetName setName : {FcSetSystem, FcSetApplication}) {
                FcFontSet* fonts = FcConfigGetFonts(fFC, setName);
                for (int i = 0; fonts && i < fonts->nfont; ++i) {
                    FcCharSet* charSet = nullptr;
                    for (int id = 0;
                         FcPatternGetCharSet(fonts->fonts[i], FC_CHARSET, id, &charSet) ==
                         FcResultMatch;
                         ++id) {
                        fCoverageHandles.fCharSets.push_back(
                                {fCoverageHandles.fFonts.size(), charSet});
                    }
                    fCoverageHandles.fFonts.push_back(fonts->fonts[i]);
                }
            }
        }

        FontconfigOptCoverageLookup lookup =
                skia_rs_fontconfig_opt_coverage_lookup_char(fCoverageEngine, character);
        if (lookup.status == 0) {
            return 0;
        }
        if (lookup.status == 1) {
            return lookup.value;
        }

        const uint32_t page = lookup.value;
        const size_t fontCount = static_cast<size_t>(fCoverageHandles.fFonts.size());
        std::vector<uint32_t> flatMaps(fontCount * FC_CHARSET_MAP_SIZE, 0);
        bool found = false;
        for (const CoverageHandles::CharSet& charSet : fCoverageHandles.fCharSets) {
            FcChar32 map[FC_CHARSET_MAP_SIZE];
            FcChar32 next = page << 8;
            if (FcCharSetNextPage(charSet.fCharSet, map, &next) == (page << 8)) {
                found = true;
                uint32_t* dst = &flatMaps[static_cast<size_t>(charSet.fFont) * FC_CHARSET_MAP_SIZE];
                for (int i = 0; i < FC_CHARSET_MAP_SIZE; ++i) {
                    dst[i] |= static_cast<uint32_t>(map[i]);
                }
            }
        }
        if (!found) {
            skia_rs_fontconfig_opt_coverage_mark_page_empty(fCoverageEngine, page);
            return 0;
        }

        return skia_rs_fontconfig_opt_coverage_insert_page(
                fCoverageEngine,
                page,
                flatMaps.data(),
                fontCount,
                static_cast<uint8_t>(static_cast<uint32_t>(character) & 0xFF));
    }

    std::unique_ptr<FallbackSet> makeFallbackSet(const char familyName[],
                                                 const SkFontStyle& style,
                                                 const char* bcp47[],
                                                 int bcp47Count) const
            SK_REQUIRES(fFallbackMutex) {
        FCLocker lock;
        auto set = std::make_unique<FallbackSet>();

        FcPattern* pattern = set->fPattern;
        if (familyName) {
            FcValue familyNameValue;
            familyNameValue.type = FcTypeString;
            familyNameValue.u.s = reinterpret_cast<const FcChar8*>(familyName);
            FcPatternAddWeak(pattern, FC_FAMILY, familyNameValue, FcFalse);
        }
        fcpattern_from_skfontstyle(style, pattern);

        if (bcp47Count > 0) {
            SkASSERT(bcp47);
            SkAutoFcLangSet langSet;
            for (int i = bcp47Count; i-- > 0;) {
                FcLangSetAdd(langSet, reinterpret_cast<const FcChar8*>(bcp47[i]));
            }
            FcPatternAddLangSet(pattern, FC_LANG, langSet);
        }

        FcConfigSubstitute(fFC, pattern, FcMatchPattern);
        FcDefaultSubstitute(pattern);

        SkAutoFcObjectSet ranked;
        const size_t rankedCount = skia_rs_fontconfig_opt_ranked_object_count();
        for (size_t i = 0; i < rankedCount; ++i) {
            const char* obj = skia_rs_fontconfig_opt_ranked_object_name(i);
            if (obj) {
                FcObjectSetAdd(ranked, obj);
            }
        }
        SkAutoFcPattern rankedPattern(FcPatternFilter(pattern, ranked));
        FcChar8* name = FcNameUnparse(rankedPattern);
        SkString rankedKey(name ? reinterpret_cast<const char*>(name) : "");
        FcStrFree(name);

        size_t bestHandle = 0;
        if (!skia_rs_fontconfig_opt_coverage_get_best_ranked(
                    fCoverageEngine, rankedKey.c_str(), &bestHandle)) {
            FcFontSet* sets[] = {
                    FcConfigGetFonts(fFC, FcSetSystem),
                    FcConfigGetFonts(fFC, FcSetApplication),
            };
            FcResult result;
            SkAutoFcFontSet sorted(FcFontSetSort(
                    fFC, sets, std::size(sets), rankedPattern, FcFalse, nullptr, &result));
            FcPattern* bestPtr = (sorted && sorted->nfont > 0) ? sorted->fonts[0] : nullptr;
            bestHandle = reinterpret_cast<size_t>(bestPtr);
            skia_rs_fontconfig_opt_coverage_set_best_ranked(
                    fCoverageEngine, rankedKey.c_str(), bestHandle);
        }
        set->fBestRanked = reinterpret_cast<FcPattern*>(bestHandle);
        return set;
    }

    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                            int ttcIndex) const override {
        return this->makeFromStream(std::move(stream),
                                    SkFontArguments().setCollectionIndex(ttcIndex));
    }

    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                           const SkFontArguments& args) const override {
        const size_t length = stream->getLength();
        if (!skia_rs_fontconfig_opt_validate_stream_length(length, true)) {
            return nullptr;
        }
        return fScanner->MakeFromStream(std::move(stream), args);
    }

    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return this->makeFromStream(std::make_unique<SkMemoryStream>(std::move(data)), ttcIndex);
    }

    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        return this->makeFromStream(SkStream::MakeFromFile(path), ttcIndex);
    }

    sk_sp<SkTypeface> onLegacyMakeTypeface(const char familyName[],
                                           SkFontStyle style) const override {
        sk_sp<SkTypeface> typeface(this->matchFamilyStyle(familyName, style));
        if (typeface) {
            return typeface;
        }
        return sk_sp<SkTypeface>(this->matchFamilyStyle(nullptr, style));
    }
};

}  // namespace

void SkFontMgr_fontconfig_priv::remove_weak(FcPattern* pattern, const char object[]) {
    FCLocker::AssertHeld();

    STArray<32, bool> bindingsAreWeak;
    for (int id = 0;; ++id) {
        FcValue value;
        FcValueBinding binding;
        if (FcPatternGetWithBinding(pattern, object, id, &value, &binding) != FcResultMatch) {
            break;
        }
        bindingsAreWeak.push_back(binding == FcValueBindingWeak);
    }

    FontconfigOptRemoveWeakPlan plan = skia_rs_fontconfig_opt_remove_weak_plan(
            bindingsAreWeak.data(), static_cast<size_t>(bindingsAreWeak.size()));
    for (size_t i = 0; i < plan.remove_count; ++i) {
        SkAssertResult(FcPatternRemove(pattern, object, static_cast<int>(plan.start_index)));
    }
}

sk_sp<SkFontMgr> SkFontMgr_New_FontConfig(FcConfig* fc, std::unique_ptr<SkFontScanner> scanner) {
    return sk_make_sp<SkFontMgr_fontconfig>(fc, std::move(scanner));
}
