/*
 * Safe Rust thin bridge for Phase 6B.3 (`skia-rs-win-ports`):
 *   - src/ports/SkFontMgr_win_dw.cpp
 *   - src/ports/SkScalerContext_win_dw.cpp
 *   - src/ports/SkTypeface_win_dw.cpp
 */

#include "src/utils/win/SkDWriteNTDDI_VERSION.h"

#include "include/core/SkTypes.h"
#if defined(SK_BUILD_FOR_WIN)

#include "src/core/SkLeanWindows.h"
#undef GetGlyphIndices

#include "include/core/SkBBHFactory.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkGraphics.h"
#include "include/core/SkImage.h"
#include "include/core/SkOpenTypeSVGDecoder.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkTypeface.h"
#include "include/effects/SkGradient.h"
#include "include/ports/SkTypeface_win.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTPin.h"
#include "include/private/SkTo.h"
#include "src/codec/SkCodecPriv.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDraw.h"
#include "src/core/SkEndian.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkFontStream.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMaskGamma.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkScopeExit.h"
#include "src/core/SkSharedMutex.h"
#include "src/core/SkTypefaceCache.h"
#include "src/core/SkUTF.h"
#include "src/core/SkZip.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/ports/SkScalerContext_win_dw.h"
#include "src/ports/SkTypeface_win_dw.h"
#include "src/rust_bridge/gen/skia_rs_win_ports.h"
#include "src/sfnt/SkOTTable_EBLC.h"
#include "src/sfnt/SkOTTable_EBSC.h"
#include "src/sfnt/SkOTTable_OS_2.h"
#include "src/sfnt/SkOTTable_fvar.h"
#include "src/sfnt/SkOTTable_gasp.h"
#include "src/sfnt/SkOTTable_head.h"
#include "src/sfnt/SkOTTable_hhea.h"
#include "src/sfnt/SkOTTable_maxp.h"
#include "src/sfnt/SkOTTable_post.h"
#include "src/sfnt/SkOTUtils.h"
#include "src/utils/SkMatrix22.h"
#include "src/utils/win/SkDWrite.h"
#include "src/utils/win/SkDWriteFontFileStream.h"
#include "src/utils/win/SkDWriteGeometrySink.h"
#include "src/utils/win/SkHRESULT.h"
#include "src/utils/win/SkObjBase.h"
#include "src/utils/win/SkTScopedComPtr.h"

#include <algorithm>
#include <cstring>
#include <dwrite.h>
#include <dwrite_1.h>
#include <dwrite_2.h>
#include <dwrite_3.h>
#include <vector>

using namespace skia_private;

namespace {

static inline const constexpr bool kSkShowTextBlitCoverage = false;

static int8_t opt_bool_to_i8(std::optional<bool> v) {
    if (!v.has_value()) {
        return -1;
    }
    return v.value() ? 1 : 0;
}

static SkSharedMutex* maybe_dw_mutex(DWriteFontTypeface& typeface) {
    static SkSharedMutex mutex;
    return typeface.fDWriteFontFace4 ? nullptr : &mutex;
}

class SK_SCOPED_CAPABILITY Exclusive {
    SK_ONLY_STACK_ALLOCATABLE;

public:
    explicit Exclusive(SkSharedMutex* maybe_lock) SK_ACQUIRE(*maybe_lock)
        : fLock(maybe_lock) {
        if (fLock) {
            fLock->acquire();
        }
    }
    ~Exclusive() SK_RELEASE_CAPABILITY() {
        if (fLock) {
            fLock->release();
        }
    }

private:
    SkSharedMutex* fLock;
};

class SK_SCOPED_CAPABILITY Shared {
    SK_ONLY_STACK_ALLOCATABLE;

public:
    explicit Shared(SkSharedMutex* maybe_lock) SK_ACQUIRE_SHARED(*maybe_lock)
        : fLock(maybe_lock) {
        if (fLock) {
            fLock->acquireShared();
        }
    }
    ~Shared() SK_RELEASE_CAPABILITY() {
        if (fLock) {
            fLock->releaseShared();
        }
    }

private:
    SkSharedMutex* fLock;
};

static bool isLCD(const SkScalerContextRec& rec) {
    return SkMask::kLCD16_Format == rec.fMaskFormat;
}

}  // namespace

// ============================================================================
// Part 1: DWriteFontTypeface (`SkTypeface_win_dw.cpp`)
// ============================================================================

SkFontStyle DWriteFontTypeface::GetStyle(IDWriteFont* font, IDWriteFontFace* fontFace) {
    SkTScopedComPtr<IDWriteFontFace3> ff3;
    fontFace->QueryInterface(&ff3);

    int weight;
    int width;
    DWRITE_FONT_STYLE dwFontStyle;
    if (ff3) {
        weight = ff3->GetWeight();
        width = ff3->GetStretch();
        dwFontStyle = ff3->GetStyle();
    } else {
        weight = font->GetWeight();
        width = font->GetStretch();
        dwFontStyle = font->GetStyle();
    }

    AutoSTMalloc<8, WinPortsAxisValue> rustAxes(0);
    UINT32 axisCount = 0;
    SkTScopedComPtr<IDWriteFontFace5> fontFace5;
    if (SUCCEEDED(fontFace->QueryInterface(&fontFace5)) && fontFace5 && fontFace5->HasVariations()) {
        UINT32 fontAxisCount = fontFace5->GetFontAxisValueCount();
        AutoSTMalloc<8, DWRITE_FONT_AXIS_VALUE> dwAxes(fontAxisCount);
        if (SUCCEEDED(fontFace5->GetFontAxisValues(dwAxes.get(), fontAxisCount))) {
            rustAxes.reset(fontAxisCount);
            axisCount = fontAxisCount;
            for (UINT32 i = 0; i < fontAxisCount; ++i) {
                rustAxes[i].tag = static_cast<uint32_t>(dwAxes[i].axisTag);
                rustAxes[i].value = dwAxes[i].value;
            }
        }
    }

    WinPortsFontStyleOut st = skia_rs_win_ports_dw_to_sk_font_style(
            weight, width, static_cast<int32_t>(dwFontStyle), rustAxes.get(), axisCount);
    return SkFontStyle(st.weight, st.width, static_cast<SkFontStyle::Slant>(st.slant));
}

sk_sp<DWriteFontTypeface> DWriteFontTypeface::Make(IDWriteFactory* factory,
                                                   IDWriteFontFace* fontFace,
                                                   IDWriteFont* font,
                                                   IDWriteFontFamily* fontFamily,
                                                   sk_sp<Loaders> loaders,
                                                   const SkFontArguments::Palette& palette) {
    return sk_sp<DWriteFontTypeface>(new DWriteFontTypeface(
            GetStyle(font, fontFace), factory, fontFace, font, fontFamily, std::move(loaders), palette));
}

HRESULT DWriteFontTypeface::initializePalette() {
    if (!fIsColorFont) {
        return S_OK;
    }

    UINT32 dwPaletteCount = fDWriteFontFace2->GetColorPaletteCount();
    if (dwPaletteCount == 0) {
        return S_OK;
    }

    UINT32 basePaletteIndex = skia_rs_win_ports_dw_resolve_base_palette_index(
            fRequestedPalette.index, dwPaletteCount);

    UINT32 dwPaletteEntryCount = fDWriteFontFace2->GetPaletteEntryCount();
    AutoSTMalloc<8, DWRITE_COLOR_F> dwPaletteEntry(dwPaletteEntryCount);
    HRM(fDWriteFontFace2->GetPaletteEntries(
                basePaletteIndex, 0, dwPaletteEntryCount, dwPaletteEntry.get()),
        "Could not retrieve palette entries.");

    AutoSTMalloc<8, WinPortsColorF> baseColors(dwPaletteEntryCount);
    for (UINT32 i = 0; i < dwPaletteEntryCount; ++i) {
        baseColors[i] = {dwPaletteEntry[i].r, dwPaletteEntry[i].g, dwPaletteEntry[i].b, dwPaletteEntry[i].a};
    }

    AutoSTMalloc<8, WinPortsPaletteOverride> ovs(fRequestedPalette.overrideCount);
    for (int i = 0; i < fRequestedPalette.overrideCount; ++i) {
        ovs[i].index = static_cast<uint16_t>(fRequestedPalette.overrides[i].index);
        ovs[i].color = fRequestedPalette.overrides[i].color;
    }

    fPalette.reset(new SkColor[dwPaletteEntryCount]);
    fDWPalette.reset(new DWRITE_COLOR_F[dwPaletteEntryCount]);
    AutoSTMalloc<8, WinPortsColorF> outDwColors(dwPaletteEntryCount);

    skia_rs_win_ports_dw_resolve_palette(
            baseColors.get(),
            dwPaletteEntryCount,
            ovs.get(),
            static_cast<size_t>(fRequestedPalette.overrideCount),
            fPalette.get(),
            outDwColors.get());

    for (UINT32 i = 0; i < dwPaletteEntryCount; ++i) {
        fDWPalette[i].r = outDwColors[i].r;
        fDWPalette[i].g = outDwColors[i].g;
        fDWPalette[i].b = outDwColors[i].b;
        fDWPalette[i].a = outDwColors[i].a;
    }
    fPaletteEntryCount = dwPaletteEntryCount;
    return S_OK;
}

DWriteFontTypeface::DWriteFontTypeface(const SkFontStyle& style,
                                       IDWriteFactory* factory,
                                       IDWriteFontFace* fontFace,
                                       IDWriteFont* font,
                                       IDWriteFontFamily* fontFamily,
                                       sk_sp<Loaders> loaders,
                                       const SkFontArguments::Palette& palette)
    : SkTypeface(style, false)
    , fFactory(SkRefComPtr(factory))
    , fDWriteFontFamily(SkSafeRefComPtr(fontFamily))
    , fDWriteFont(SkSafeRefComPtr(font))
    , fDWriteFontFace(SkRefComPtr(fontFace))
    , fRequestedPaletteEntryOverrides(
              palette.overrideCount
                      ? static_cast<SkFontArguments::Palette::Override*>(std::memcpy(
                                new SkFontArguments::Palette::Override[palette.overrideCount],
                                palette.overrides,
                                palette.overrideCount * sizeof(palette.overrides[0])))
                      : nullptr)
    , fRequestedPalette{palette.index, fRequestedPaletteEntryOverrides.get(), palette.overrideCount}
    , fPaletteEntryCount(0)
    , fLoaders(std::move(loaders)) {
    if (!SUCCEEDED(fDWriteFontFace->QueryInterface(&fDWriteFontFace1))) {
        SkASSERT_RELEASE(nullptr == fDWriteFontFace1.get());
    }
    if (!SUCCEEDED(fDWriteFontFace->QueryInterface(&fDWriteFontFace2))) {
        SkASSERT_RELEASE(nullptr == fDWriteFontFace2.get());
    }
    if (!SUCCEEDED(fDWriteFontFace->QueryInterface(&fDWriteFontFace3))) {
        SkASSERT_RELEASE(nullptr == fDWriteFontFace3.get());
    }
    if (!SUCCEEDED(fDWriteFontFace->QueryInterface(&fDWriteFontFace4))) {
        SkASSERT_RELEASE(nullptr == fDWriteFontFace4.get());
    }
    if (!SUCCEEDED(fDWriteFontFace->QueryInterface(&fDWriteFontFace5))) {
        SkASSERT_RELEASE(nullptr == fDWriteFontFace5.get());
    }
#if DWRITE_CORE || (defined(NTDDI_WIN11_ZN) && NTDDI_VERSION >= NTDDI_WIN11_ZN)
    if (!SUCCEEDED(fDWriteFontFace->QueryInterface(&fDWriteFontFace7))) {
        SkASSERT_RELEASE(nullptr == fDWriteFontFace7);
    }
#endif
    if (!SUCCEEDED(fFactory->QueryInterface(&fFactory2))) {
        SkASSERT_RELEASE(nullptr == fFactory2.get());
    }

    SkASSERT(fDWriteFontFace3 || (fDWriteFont && fDWriteFontFamily));

    if (fDWriteFontFace1 && fDWriteFontFace1->IsMonospacedFont()) {
        this->setIsFixedPitch(true);
    }

    fIsColorFont = fFactory2 && fDWriteFontFace2 && fDWriteFontFace2->IsColorFont();
    this->initializePalette();
}

DWriteFontTypeface::~DWriteFontTypeface() {
#if DWRITE_CORE || (defined(NTDDI_WIN11_ZN) && NTDDI_VERSION >= NTDDI_WIN11_ZN)
    if (fDWriteFontFace7) {
        fDWriteFontFace7->Release();
    }
#endif
}

DWriteFontTypeface::Loaders::~Loaders() {
    HRESULT hr = S_OK;
    if (fDWriteFontCollectionLoader) {
        hr = fFactory->UnregisterFontCollectionLoader(fDWriteFontCollectionLoader.get());
    }
    if (FAILED(hr)) {
        SK_TRACEHR(hr, "FontCollectionLoader");
    }
    hr = fFactory->UnregisterFontFileLoader(fDWriteFontFileLoader.get());
    if (FAILED(hr)) {
        SK_TRACEHR(hr, "FontFileLoader");
    }
}

void DWriteFontTypeface::onGetFamilyName(SkString* familyName) const {
    SkTScopedComPtr<IDWriteLocalizedStrings> familyNames;
    if (fDWriteFontFace3) {
        HRV(fDWriteFontFace3->GetFamilyNames(&familyNames));
    } else {
        HRV(fDWriteFontFamily->GetFamilyNames(&familyNames));
    }
    sk_get_locale_string(familyNames.get(), nullptr, familyName);
}

bool DWriteFontTypeface::onGetPostScriptName(SkString* skPostScriptName) const {
    SkString localSkPostScriptName;
    SkTScopedComPtr<IDWriteLocalizedStrings> postScriptNames;
    BOOL exists = FALSE;
    HRESULT hr = fDWriteFontFace3
            ? fDWriteFontFace3->GetInformationalStrings(
                      DWRITE_INFORMATIONAL_STRING_POSTSCRIPT_NAME, &postScriptNames, &exists)
            : fDWriteFont->GetInformationalStrings(
                      DWRITE_INFORMATIONAL_STRING_POSTSCRIPT_NAME, &postScriptNames, &exists);
    if (FAILED(hr) || !exists ||
        FAILED(sk_get_locale_string(postScriptNames.get(), nullptr, &localSkPostScriptName))) {
        return false;
    }
    if (skPostScriptName) {
        *skPostScriptName = localSkPostScriptName;
    }
    return true;
}

int DWriteFontTypeface::onGetResourceName(SkString* resourceName) const {
    UINT32 numFiles = 0;
    HRZM(fDWriteFontFace->GetFiles(&numFiles, nullptr), "Could not get number of font files.");
    if (numFiles < 1 || !resourceName) {
        return numFiles;
    }

    auto fontFiles = std::make_unique<SkTScopedComPtr<IDWriteFontFile>[]>(numFiles);
    HR_GENERAL(fDWriteFontFace->GetFiles(&numFiles, &fontFiles[0]),
               "Could not get font files.", numFiles);

    IDWriteFontFile* fontFile = fontFiles[0].get();
    const void* fontFileKey = nullptr;
    UINT32 fontFileKeySize = 0;
    HR_GENERAL(fontFile->GetReferenceKey(&fontFileKey, &fontFileKeySize),
               "Could not get font file reference key.", numFiles);

    SkTScopedComPtr<IDWriteFontFileLoader> fontFileLoader;
    HR_GENERAL(fontFile->GetLoader(&fontFileLoader), "Could not get font file loader.", numFiles);

    SkTScopedComPtr<IDWriteLocalFontFileLoader> localFontFileLoader;
    HR_GENERAL(fontFileLoader->QueryInterface(&localFontFileLoader), nullptr, numFiles);

    UINT32 fontFilePathLen = 0;
    HR_GENERAL(localFontFileLoader->GetFilePathLengthFromKey(
                       fontFileKey, fontFileKeySize, &fontFilePathLen),
               "Could not get file path length.", numFiles);

    SkSMallocWCHAR fontFilePath(static_cast<size_t>(fontFilePathLen) + 1);
    HR_GENERAL(localFontFileLoader->GetFilePathFromKey(
                       fontFileKey, fontFileKeySize, fontFilePath, fontFilePathLen + 1),
               "Could not get file path.", numFiles);

    SkString localResourceName;
    HR_GENERAL(sk_wchar_to_skstring(
                       fontFilePath.get(), static_cast<int>(fontFilePathLen), &localResourceName),
               nullptr, numFiles);
    *resourceName = std::move(localResourceName);
    return numFiles;
}

void DWriteFontTypeface::onGetFontDescriptor(SkFontDescriptor* desc, bool* serialize) const {
    SkTScopedComPtr<IDWriteLocalizedStrings> familyNames;
    if (fDWriteFontFace3) {
        HRV(fDWriteFontFace3->GetFamilyNames(&familyNames));
    } else {
        HRV(fDWriteFontFamily->GetFamilyNames(&familyNames));
    }

    SkString utf8FamilyName;
    sk_get_locale_string(familyNames.get(), nullptr, &utf8FamilyName);

    desc->setFamilyName(utf8FamilyName.c_str());
    desc->setStyle(this->fontStyle());
    desc->setPaletteIndex(fRequestedPalette.index);
    sk_careful_memcpy(desc->setPaletteEntryOverrides(fRequestedPalette.overrideCount),
                      fRequestedPalette.overrides,
                      fRequestedPalette.overrideCount * sizeof(fRequestedPalette.overrides[0]));
    desc->setSyntheticBold(this->isSyntheticBold());
    desc->setSyntheticOblique(this->isSyntheticOblique());
    desc->setFactoryId(FactoryId);
    *serialize = SkToBool(fLoaders);
}

void DWriteFontTypeface::onCharsToGlyphs(SkSpan<const SkUnichar> uni,
                                         SkSpan<SkGlyphID> glyphs) const {
    SkASSERT(uni.size() == glyphs.size());
    fDWriteFontFace->GetGlyphIndices(
            reinterpret_cast<const UINT32*>(uni.data()), uni.size(), glyphs.data());
}

int DWriteFontTypeface::onCountGlyphs() const { return fDWriteFontFace->GetGlyphCount(); }
void DWriteFontTypeface::getPostScriptGlyphNames(SkString*) const {}

int DWriteFontTypeface::onGetUPEM() const {
    DWRITE_FONT_METRICS metrics;
    fDWriteFontFace->GetMetrics(&metrics);
    return metrics.designUnitsPerEm;
}

namespace {
class LocalizedStrings_IDWriteLocalizedStrings : public SkTypeface::LocalizedStrings {
public:
    explicit LocalizedStrings_IDWriteLocalizedStrings(IDWriteLocalizedStrings* strings)
        : fIndex(0), fStrings(strings) {}

    bool next(SkTypeface::LocalizedString* localizedString) override {
        if (fIndex >= fStrings->GetCount()) {
            return false;
        }
        UINT32 stringLen = 0;
        HRBM(fStrings->GetStringLength(fIndex, &stringLen), "Could not get string length.");
        SkSMallocWCHAR wString(static_cast<size_t>(stringLen) + 1);
        HRBM(fStrings->GetString(fIndex, wString.get(), stringLen + 1), "Could not get string.");
        HRB(sk_wchar_to_skstring(wString.get(), static_cast<int>(stringLen), &localizedString->fString));

        UINT32 localeLen = 0;
        HRBM(fStrings->GetLocaleNameLength(fIndex, &localeLen), "Could not get locale length.");
        SkSMallocWCHAR wLocale(static_cast<size_t>(localeLen) + 1);
        HRBM(fStrings->GetLocaleName(fIndex, wLocale.get(), localeLen + 1), "Could not get locale.");
        HRB(sk_wchar_to_skstring(wLocale.get(), static_cast<int>(localeLen), &localizedString->fLanguage));

        ++fIndex;
        return true;
    }

private:
    UINT32 fIndex;
    SkTScopedComPtr<IDWriteLocalizedStrings> fStrings;
};
}  // namespace

SkTypeface::LocalizedStrings* DWriteFontTypeface::onCreateFamilyNameIterator() const {
    sk_sp<SkTypeface::LocalizedStrings> nameIter =
            SkOTUtils::LocalizedStrings_NameTable::MakeForFamilyNames(*this);
    if (!nameIter) {
        SkTScopedComPtr<IDWriteLocalizedStrings> familyNames;
        if (fDWriteFontFace3) {
            HRNM(fDWriteFontFace3->GetFamilyNames(&familyNames),
                 "Could not obtain family names from font face.");
        } else {
            HRNM(fDWriteFontFamily->GetFamilyNames(&familyNames),
                 "Could not obtain family names from font family.");
        }
        nameIter = sk_make_sp<LocalizedStrings_IDWriteLocalizedStrings>(familyNames.release());
    }
    return nameIter.release();
}

bool DWriteFontTypeface::onGlyphMaskNeedsCurrentColor() const {
    return fDWriteFontFace2 && fDWriteFontFace2->GetColorPaletteCount() > 0;
}

int DWriteFontTypeface::onGetVariationDesignPosition(
        SkSpan<SkFontArguments::VariationPosition::Coordinate> coordinates) const {
    if (!fDWriteFontFace5) {
        return -1;
    }
    if (!fDWriteFontFace5->HasVariations()) {
        return 0;
    }

    UINT32 fontAxisCount = fDWriteFontFace5->GetFontAxisValueCount();
    SkTScopedComPtr<IDWriteFontResource> fontResource;
    HR_GENERAL(fDWriteFontFace5->GetFontResource(&fontResource), nullptr, -1);
    UINT32 variableAxisCount = 0;
    for (UINT32 i = 0; i < fontAxisCount; ++i) {
        if (fontResource->GetFontAxisAttributes(i) & DWRITE_FONT_AXIS_ATTRIBUTES_VARIABLE) {
            ++variableAxisCount;
        }
    }
    if (coordinates.size() < variableAxisCount) {
        return SkTo<int>(variableAxisCount);
    }

    AutoSTMalloc<8, DWRITE_FONT_AXIS_VALUE> fontAxisValue(fontAxisCount);
    HR_GENERAL(fDWriteFontFace5->GetFontAxisValues(fontAxisValue.get(), fontAxisCount), nullptr, -1);
    UINT32 coordIndex = 0;
    for (UINT32 axisIndex = 0; axisIndex < fontAxisCount; ++axisIndex) {
        if (fontResource->GetFontAxisAttributes(axisIndex) & DWRITE_FONT_AXIS_ATTRIBUTES_VARIABLE) {
            coordinates[coordIndex].axis = skia_rs_win_ports_dw_swap_tag(fontAxisValue[axisIndex].axisTag);
            coordinates[coordIndex].value = fontAxisValue[axisIndex].value;
            ++coordIndex;
        }
    }
    SkASSERT(coordIndex == variableAxisCount);
    return SkTo<int>(variableAxisCount);
}

int DWriteFontTypeface::onGetVariationDesignParameters(
        SkSpan<SkFontParameters::Variation::Axis> parameters) const {
    if (!fDWriteFontFace5) {
        return -1;
    }
    if (!fDWriteFontFace5->HasVariations()) {
        return 0;
    }

    UINT32 fontAxisCount = fDWriteFontFace5->GetFontAxisValueCount();
    SkTScopedComPtr<IDWriteFontResource> fontResource;
    HR_GENERAL(fDWriteFontFace5->GetFontResource(&fontResource), nullptr, -1);
    int variableAxisCount = 0;
    for (UINT32 i = 0; i < fontAxisCount; ++i) {
        if (fontResource->GetFontAxisAttributes(i) & DWRITE_FONT_AXIS_ATTRIBUTES_VARIABLE) {
            ++variableAxisCount;
        }
    }
    if (parameters.size() < static_cast<size_t>(variableAxisCount)) {
        return variableAxisCount;
    }

    AutoSTMalloc<8, DWRITE_FONT_AXIS_RANGE> fontAxisRange(fontAxisCount);
    HR_GENERAL(fontResource->GetFontAxisRanges(fontAxisRange.get(), fontAxisCount), nullptr, -1);
    AutoSTMalloc<8, DWRITE_FONT_AXIS_VALUE> fontAxisDefaultValue(fontAxisCount);
    HR_GENERAL(fontResource->GetDefaultFontAxisValues(fontAxisDefaultValue.get(), fontAxisCount),
               nullptr, -1);
    UINT32 coordIndex = 0;
    for (UINT32 axisIndex = 0; axisIndex < fontAxisCount; ++axisIndex) {
        if (fontResource->GetFontAxisAttributes(axisIndex) & DWRITE_FONT_AXIS_ATTRIBUTES_VARIABLE) {
            parameters[coordIndex].tag =
                    skia_rs_win_ports_dw_swap_tag(fontAxisDefaultValue[axisIndex].axisTag);
            parameters[coordIndex].min = fontAxisRange[axisIndex].minValue;
            parameters[coordIndex].def = fontAxisDefaultValue[axisIndex].value;
            parameters[coordIndex].max = fontAxisRange[axisIndex].maxValue;
            parameters[coordIndex].setHidden(fontResource->GetFontAxisAttributes(axisIndex) &
                                             DWRITE_FONT_AXIS_ATTRIBUTES_HIDDEN);
            ++coordIndex;
        }
    }
    return variableAxisCount;
}

bool DWriteFontTypeface::onIsSyntheticBold() const {
    return (fDWriteFontFace->GetSimulations() & DWRITE_FONT_SIMULATIONS_BOLD) != 0;
}

bool DWriteFontTypeface::onIsSyntheticOblique() const {
    return (fDWriteFontFace->GetSimulations() & DWRITE_FONT_SIMULATIONS_OBLIQUE) != 0;
}

int DWriteFontTypeface::onGetTableTags(SkSpan<SkFontTableTag> tags) const {
    if (!skia_rs_win_ports_dw_is_sfnt_face_type(static_cast<uint32_t>(fDWriteFontFace->GetType()))) {
        return 0;
    }
    int ttcIndex = 0;
    std::unique_ptr<SkStreamAsset> stream = this->openStream(&ttcIndex);
    return stream ? SkFontStream::GetTableTags(stream.get(), ttcIndex, tags) : 0;
}

size_t DWriteFontTypeface::onGetTableData(SkFontTableTag tag,
                                          size_t offset,
                                          size_t length,
                                          void* data) const {
    AutoDWriteTable table(fDWriteFontFace.get(), skia_rs_win_ports_dw_swap_tag(tag));
    if (!table.fExists) {
        return 0;
    }
    size_t size = skia_rs_win_ports_dw_clamp_table_slice(table.fSize, offset, length);
    if (size > 0 && data) {
        std::memcpy(data, table.fData + offset, size);
    }
    return size;
}

sk_sp<SkData> DWriteFontTypeface::onCopyTableData(SkFontTableTag tag) const {
    const uint8_t* data = nullptr;
    UINT32 size = 0;
    void* lock = nullptr;
    BOOL exists = FALSE;
    fDWriteFontFace->TryGetFontTable(skia_rs_win_ports_dw_swap_tag(tag),
                                     reinterpret_cast<const void**>(&data),
                                     &size,
                                     &lock,
                                     &exists);
    if (!exists) {
        return nullptr;
    }
    struct Context {
        Context(void* l, IDWriteFontFace* face) : fLock(l), fFontFace(SkRefComPtr(face)) {}
        ~Context() { fFontFace->ReleaseFontTable(fLock.ExtractAsDangling()); }
        raw_ptr<void> fLock;
        SkTScopedComPtr<IDWriteFontFace> fFontFace;
    };
    return SkData::MakeWithProc(
            data,
            size,
            [](const void*, void* ctx) { delete static_cast<Context*>(ctx); },
            new Context(lock, fDWriteFontFace.get()));
}

sk_sp<SkTypeface> DWriteFontTypeface::onMakeClone(const SkFontArguments& args) const {
    if (fDWriteFontFace->GetIndex() != SkTo<UINT32>(args.getCollectionIndex())) {
        return sk_ref_sp(this);
    }

    DWRITE_FONT_SIMULATIONS originalSimulations = fDWriteFontFace->GetSimulations();
    DWRITE_FONT_SIMULATIONS requestedSimulations = static_cast<DWRITE_FONT_SIMULATIONS>(
            skia_rs_win_ports_dw_apply_sim_overrides(
                    static_cast<uint32_t>(originalSimulations),
                    opt_bool_to_i8(args.getSyntheticBold()),
                    opt_bool_to_i8(args.getSyntheticOblique())));

    if (fDWriteFontFace5 && fDWriteFontFace5->HasVariations()) {
        UINT32 fontAxisCount = fDWriteFontFace5->GetFontAxisValueCount();
        UINT32 argsCoordCount = args.getVariationDesignPosition().coordinateCount;
        AutoSTMalloc<8, DWRITE_FONT_AXIS_VALUE> fontAxisValue(fontAxisCount);
        HRN(fDWriteFontFace5->GetFontAxisValues(fontAxisValue.get(), fontAxisCount));

        AutoSTMalloc<8, WinPortsAxisValue> baseAxes(fontAxisCount);
        for (UINT32 i = 0; i < fontAxisCount; ++i) {
            baseAxes[i] = {static_cast<uint32_t>(fontAxisValue[i].axisTag), fontAxisValue[i].value};
        }
        AutoSTMalloc<8, WinPortsAxisValue> reqAxes(argsCoordCount);
        for (UINT32 i = 0; i < argsCoordCount; ++i) {
            reqAxes[i] = {args.getVariationDesignPosition().coordinates[i].axis,
                          args.getVariationDesignPosition().coordinates[i].value};
        }
        skia_rs_win_ports_dw_merge_variation_axes(
                baseAxes.get(), fontAxisCount, reqAxes.get(), argsCoordCount);
        for (UINT32 i = 0; i < fontAxisCount; ++i) {
            fontAxisValue[i].value = baseAxes[i].value;
        }

        SkTScopedComPtr<IDWriteFontResource> fontResource;
        HRN(fDWriteFontFace5->GetFontResource(&fontResource));
        SkTScopedComPtr<IDWriteFontFace5> newFontFace5;
        HRN(fontResource->CreateFontFace(
                requestedSimulations, fontAxisValue.get(), fontAxisCount, &newFontFace5));
        SkTScopedComPtr<IDWriteFontFace> newFontFace;
        HRN(newFontFace5->QueryInterface(&newFontFace));
        return DWriteFontTypeface::Make(fFactory.get(),
                                        newFontFace.get(),
                                        fDWriteFont.get(),
                                        fDWriteFontFamily.get(),
                                        fLoaders,
                                        args.getPalette());
    }

    if (fDWriteFontFace3 && requestedSimulations != originalSimulations) {
        SkTScopedComPtr<IDWriteFontFaceReference> fontReference;
        HRN(fDWriteFontFace3->GetFontFaceReference(&fontReference));
        SkTScopedComPtr<IDWriteFontFace3> newFontFace3;
        HRN(fontReference->CreateFontFaceWithSimulations(requestedSimulations, &newFontFace3));
        if (newFontFace3) {
            SkTScopedComPtr<IDWriteFontFace> newFontFace;
            HRN(newFontFace3->QueryInterface(&newFontFace));
            return DWriteFontTypeface::Make(fFactory.get(),
                                            newFontFace.get(),
                                            fDWriteFont.get(),
                                            fDWriteFontFamily.get(),
                                            fLoaders,
                                            args.getPalette());
        }
    }

    if (args.getPalette().index != fRequestedPalette.index ||
        args.getPalette().overrideCount != fRequestedPalette.overrideCount ||
        (fRequestedPalette.overrideCount > 0 &&
         std::memcmp(args.getPalette().overrides,
                     fRequestedPalette.overrides,
                     fRequestedPalette.overrideCount * sizeof(fRequestedPalette.overrides[0])) != 0)) {
        return DWriteFontTypeface::Make(fFactory.get(),
                                        fDWriteFontFace.get(),
                                        fDWriteFont.get(),
                                        fDWriteFontFamily.get(),
                                        fLoaders,
                                        args.getPalette());
    }

    return sk_ref_sp(this);
}

std::unique_ptr<SkStreamAsset> DWriteFontTypeface::onOpenStream(int* ttcIndex) const {
    *ttcIndex = fDWriteFontFace->GetIndex();

    UINT32 numFiles = 0;
    HRNM(fDWriteFontFace->GetFiles(&numFiles, nullptr), "Could not get number of font files.");
    if (numFiles != 1) {
        return nullptr;
    }

    SkTScopedComPtr<IDWriteFontFile> fontFile;
    HRNM(fDWriteFontFace->GetFiles(&numFiles, &fontFile), "Could not get font files.");

    const void* fontFileKey = nullptr;
    UINT32 fontFileKeySize = 0;
    HRNM(fontFile->GetReferenceKey(&fontFileKey, &fontFileKeySize),
         "Could not get font file reference key.");

    SkTScopedComPtr<IDWriteFontFileLoader> fontFileLoader;
    HRNM(fontFile->GetLoader(&fontFileLoader), "Could not get font file loader.");

    SkTScopedComPtr<IDWriteFontFileStream> fontFileStream;
    HRNM(fontFileLoader->CreateStreamFromKey(fontFileKey, fontFileKeySize, &fontFileStream),
         "Could not create font file stream.");

    return std::unique_ptr<SkStreamAsset>(new SkDWriteFontFileStream(fontFileStream.get()));
}

std::unique_ptr<SkScalerContext> DWriteFontTypeface::onCreateScalerContext(
        const SkScalerContextEffects& effects, const SkDescriptor* desc) const {
    return std::make_unique<SkScalerContext_DW>(
            *const_cast<DWriteFontTypeface*>(this), effects, desc);
}

void DWriteFontTypeface::onFilterRec(SkScalerContextRec* rec) const {
    rec->useStrokeForFakeBold();
    WinPortsFilteredRecOut filtered = skia_rs_win_ports_dw_filter_rec(
            static_cast<uint8_t>(rec->fMaskFormat),
            rec->fFlags,
            static_cast<uint8_t>(rec->getHinting()),
            fFactory2.get() != nullptr && fDWriteFontFace2.get() != nullptr);
    rec->fMaskFormat = static_cast<SkMask::Format>(filtered.mask_format);
    rec->fFlags = filtered.flags;
    rec->setHinting(static_cast<SkFontHinting>(filtered.hinting));

#if defined(SK_FONT_HOST_USE_SYSTEM_SETTINGS)
    IDWriteFactory* factory = sk_get_dwrite_factory();
    if (factory != nullptr) {
        SkTScopedComPtr<IDWriteRenderingParams> defaultRenderingParams;
        if (SUCCEEDED(factory->CreateRenderingParams(&defaultRenderingParams))) {
            rec->setDeviceGamma(defaultRenderingParams->GetGamma());
            rec->setContrast(defaultRenderingParams->GetEnhancedContrast());
        }
    }
#endif
}

namespace {
static void glyph_to_unicode_map(IDWriteFontFace* fontFace,
                                 DWRITE_UNICODE_RANGE range,
                                 UINT32* remainingGlyphCount,
                                 UINT32 numGlyphs,
                                 SkUnichar* glyphToUnicode) {
    constexpr int batchSize = 128;
    UINT32 codepoints[batchSize];
    UINT16 glyphs[batchSize];
    for (UINT32 c = range.first; c <= range.last && *remainingGlyphCount != 0; c += batchSize) {
        UINT32 numBatchedCodePoints = std::min<UINT32>(range.last - c + 1, batchSize);
        for (UINT32 i = 0; i < numBatchedCodePoints; ++i) {
            codepoints[i] = c + i;
        }
        HRVM(fontFace->GetGlyphIndices(codepoints, numBatchedCodePoints, glyphs),
             "Failed to get glyph indexes.");
        for (UINT32 i = 0; i < numBatchedCodePoints; ++i) {
            UINT16 glyph = glyphs[i];
            if (glyph >= numGlyphs) {
                return;
            }
            if (0 < glyph && glyphToUnicode[glyph] == 0) {
                glyphToUnicode[glyph] = c + i;
                --*remainingGlyphCount;
            }
        }
    }
}
}  // namespace

void DWriteFontTypeface::getGlyphToUnicodeMap(SkSpan<SkUnichar> glyphToUnicode) const {
    IDWriteFontFace* face = fDWriteFontFace.get();
    UINT32 numGlyphs = std::min<UINT32>(face->GetGlyphCount(), glyphToUnicode.size());
    sk_bzero(glyphToUnicode.data(), glyphToUnicode.size_bytes());
    UINT32 remainingGlyphCount = numGlyphs;

    if (fDWriteFontFace1) {
        IDWriteFontFace1* face1 = fDWriteFontFace1.get();
        UINT32 numRanges = 0;
        HRESULT hr = face1->GetUnicodeRanges(0, nullptr, &numRanges);
        if (hr != E_NOT_SUFFICIENT_BUFFER && FAILED(hr)) {
            HRVM(hr, "Failed to get number of ranges.");
        }
        std::unique_ptr<DWRITE_UNICODE_RANGE[]> ranges(new DWRITE_UNICODE_RANGE[numRanges]);
        HRVM(face1->GetUnicodeRanges(numRanges, ranges.get(), &numRanges), "Failed to get ranges.");
        for (UINT32 i = 0; i < numRanges; ++i) {
            glyph_to_unicode_map(
                    face1, ranges[i], &remainingGlyphCount, numGlyphs, glyphToUnicode.data());
        }
    } else {
        glyph_to_unicode_map(
                face, {0, 0x10FFFF}, &remainingGlyphCount, numGlyphs, glyphToUnicode.data());
    }
}

std::unique_ptr<SkAdvancedTypefaceMetrics> DWriteFontTypeface::onGetAdvancedMetrics() const {
    DWRITE_FONT_METRICS dwfm;
    fDWriteFontFace->GetMetrics(&dwfm);

    auto info = std::make_unique<SkAdvancedTypefaceMetrics>();
    info->fAscent = SkToS16(dwfm.ascent);
    info->fDescent = SkToS16(dwfm.descent);
    info->fCapHeight = SkToS16(dwfm.capHeight);

    AutoTDWriteTable<SkOTTableHead> headTable(fDWriteFontFace.get());
    AutoTDWriteTable<SkOTTablePostScript> postTable(fDWriteFontFace.get());
    AutoTDWriteTable<SkOTTableHorizontalHeader> hheaTable(fDWriteFontFace.get());
    AutoTDWriteTable<SkOTTableOS2> os2Table(fDWriteFontFace.get());
    AutoTDWriteTable<SkOTTableFontVariations> fvarTable(fDWriteFontFace.get());

    WinPortsDWriteAdvancedOut m = skia_rs_win_ports_dw_advanced_metrics(
            static_cast<uint32_t>(fDWriteFontFace->GetType()),
            static_cast<uint32_t>(fDWriteFontFace->GetSimulations()),
            headTable.fExists ? headTable.fData : nullptr,
            headTable.fExists ? headTable.fSize : 0,
            postTable.fExists ? postTable.fData : nullptr,
            postTable.fExists ? postTable.fSize : 0,
            hheaTable.fExists ? hheaTable.fData : nullptr,
            hheaTable.fExists ? hheaTable.fSize : 0,
            os2Table.fExists ? os2Table.fData : nullptr,
            os2Table.fExists ? os2Table.fSize : 0,
            fvarTable.fExists != FALSE);

    if (!m.is_supported_sfnt) {
        return info;
    }
    info->fType = static_cast<SkAdvancedTypefaceMetrics::FontType>(m.font_type);
    if (!m.has_ot_tables) {
        return info;
    }

    SkOTTableOS2_V4::Type fsType;
    std::memcpy(&fsType, &m.os2_fs_type_be, sizeof(fsType));
    SkOTUtils::SetAdvancedTypefaceFlags(fsType, info.get());
    info->fFlags |= static_cast<SkAdvancedTypefaceMetrics::FontFlags>(m.flags);
    info->fStyle |= static_cast<SkAdvancedTypefaceMetrics::StyleFlags>(m.style);
    info->fItalicAngle = m.italic_angle;
    info->fBBox = SkIRect::MakeLTRB(m.bbox_left, m.bbox_top, m.bbox_right, m.bbox_bottom);
    return info;
}

namespace {

class StreamFontFileLoader : public IDWriteFontFileLoader {
public:
    SK_STDMETHODIMP QueryInterface(REFIID iid, void** ppvObject) override {
        if (iid == IID_IUnknown || iid == __uuidof(IDWriteFontFileLoader)) {
            *ppvObject = this;
            AddRef();
            return S_OK;
        }
        *ppvObject = nullptr;
        return E_NOINTERFACE;
    }
    SK_STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&fRefCount); }
    SK_STDMETHODIMP_(ULONG) Release() override {
        ULONG newCount = InterlockedDecrement(&fRefCount);
        if (0 == newCount) {
            delete this;
        }
        return newCount;
    }
    SK_STDMETHODIMP CreateStreamFromKey(void const*,
                                        UINT32,
                                        IDWriteFontFileStream** fontFileStream) override {
        SkTScopedComPtr<SkDWriteFontFileStreamWrapper> stream;
        HR(SkDWriteFontFileStreamWrapper::Create(fStream->duplicate().release(), &stream));
        *fontFileStream = stream.release();
        return S_OK;
    }
    static HRESULT Create(std::unique_ptr<SkStreamAsset> stream,
                          StreamFontFileLoader** streamFontFileLoader) {
        *streamFontFileLoader = new StreamFontFileLoader(std::move(stream));
        return *streamFontFileLoader ? S_OK : E_OUTOFMEMORY;
    }

private:
    explicit StreamFontFileLoader(std::unique_ptr<SkStreamAsset> stream)
        : fStream(std::move(stream)), fRefCount(1) {}
    virtual ~StreamFontFileLoader() {}

    std::unique_ptr<SkStreamAsset> fStream;
    ULONG fRefCount;
};

class StreamFontFileEnumerator : public IDWriteFontFileEnumerator {
public:
    SK_STDMETHODIMP QueryInterface(REFIID iid, void** ppvObject) override {
        if (iid == IID_IUnknown || iid == __uuidof(IDWriteFontFileEnumerator)) {
            *ppvObject = this;
            AddRef();
            return S_OK;
        }
        *ppvObject = nullptr;
        return E_NOINTERFACE;
    }
    SK_STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&fRefCount); }
    SK_STDMETHODIMP_(ULONG) Release() override {
        ULONG newCount = InterlockedDecrement(&fRefCount);
        if (0 == newCount) {
            delete this;
        }
        return newCount;
    }
    SK_STDMETHODIMP MoveNext(BOOL* hasCurrentFile) override {
        *hasCurrentFile = FALSE;
        if (!fHasNext) {
            return S_OK;
        }
        fHasNext = false;
        UINT32 fontFileReferenceKey = 0;
        HR(fFactory->CreateCustomFontFileReference(
                &fontFileReferenceKey, sizeof(fontFileReferenceKey), fFontFileLoader.get(), &fCurrentFile));
        *hasCurrentFile = TRUE;
        return S_OK;
    }
    SK_STDMETHODIMP GetCurrentFontFile(IDWriteFontFile** fontFile) override {
        if (!fCurrentFile) {
            *fontFile = nullptr;
            return E_FAIL;
        }
        *fontFile = SkRefComPtr(fCurrentFile.get());
        return S_OK;
    }
    static HRESULT Create(IDWriteFactory* factory,
                          IDWriteFontFileLoader* fontFileLoader,
                          StreamFontFileEnumerator** out) {
        *out = new StreamFontFileEnumerator(factory, fontFileLoader);
        return *out ? S_OK : E_OUTOFMEMORY;
    }

private:
    StreamFontFileEnumerator(IDWriteFactory* factory, IDWriteFontFileLoader* fontFileLoader)
        : fRefCount(1)
        , fFactory(SkRefComPtr(factory))
        , fCurrentFile()
        , fFontFileLoader(SkRefComPtr(fontFileLoader))
        , fHasNext(true) {}
    virtual ~StreamFontFileEnumerator() {}

    ULONG fRefCount;
    SkTScopedComPtr<IDWriteFactory> fFactory;
    SkTScopedComPtr<IDWriteFontFile> fCurrentFile;
    SkTScopedComPtr<IDWriteFontFileLoader> fFontFileLoader;
    bool fHasNext;
};

class StreamFontCollectionLoader : public IDWriteFontCollectionLoader {
public:
    SK_STDMETHODIMP QueryInterface(REFIID iid, void** ppvObject) override {
        if (iid == IID_IUnknown || iid == __uuidof(IDWriteFontCollectionLoader)) {
            *ppvObject = this;
            AddRef();
            return S_OK;
        }
        *ppvObject = nullptr;
        return E_NOINTERFACE;
    }
    SK_STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&fRefCount); }
    SK_STDMETHODIMP_(ULONG) Release() override {
        ULONG newCount = InterlockedDecrement(&fRefCount);
        if (0 == newCount) {
            delete this;
        }
        return newCount;
    }
    SK_STDMETHODIMP CreateEnumeratorFromKey(
            IDWriteFactory* factory,
            void const*,
            UINT32,
            IDWriteFontFileEnumerator** fontFileEnumerator) override {
        SkTScopedComPtr<StreamFontFileEnumerator> enumerator;
        HR(StreamFontFileEnumerator::Create(factory, fFontFileLoader.get(), &enumerator));
        *fontFileEnumerator = enumerator.release();
        return S_OK;
    }
    static HRESULT Create(IDWriteFontFileLoader* fontFileLoader,
                          StreamFontCollectionLoader** out) {
        *out = new StreamFontCollectionLoader(fontFileLoader);
        return *out ? S_OK : E_OUTOFMEMORY;
    }

private:
    explicit StreamFontCollectionLoader(IDWriteFontFileLoader* fontFileLoader)
        : fRefCount(1), fFontFileLoader(SkRefComPtr(fontFileLoader)) {}
    virtual ~StreamFontCollectionLoader() {}

    ULONG fRefCount;
    SkTScopedComPtr<IDWriteFontFileLoader> fFontFileLoader;
};

template <typename T>
class [[nodiscard]] SkAutoIDWriteUnregister {
    SK_ONLY_STACK_ALLOCATABLE;

public:
    SkAutoIDWriteUnregister(IDWriteFactory* factory, T* unregister)
        : fFactory(factory), fUnregister(unregister) {}
    SkAutoIDWriteUnregister(const SkAutoIDWriteUnregister&) = delete;
    SkAutoIDWriteUnregister& operator=(const SkAutoIDWriteUnregister&) = delete;
    ~SkAutoIDWriteUnregister() {
        if (fUnregister) {
            unregister(fFactory, fUnregister);
        }
    }
    T* release() {
        T* old = fUnregister;
        fUnregister = nullptr;
        return old;
    }

private:
    HRESULT unregister(IDWriteFactory* factory, IDWriteFontFileLoader* u) {
        return factory->UnregisterFontFileLoader(u);
    }
    HRESULT unregister(IDWriteFactory* factory, IDWriteFontCollectionLoader* u) {
        return factory->UnregisterFontCollectionLoader(u);
    }
    IDWriteFactory* fFactory;
    T* fUnregister;
};

static HRESULT apply_fontargument_variation(SkTScopedComPtr<IDWriteFontFace>& fontFace,
                                            const SkFontArguments& args) {
    SkTScopedComPtr<IDWriteFontFace5> fontFace5;
    if (FAILED(fontFace->QueryInterface(&fontFace5)) || !fontFace5->HasVariations()) {
        return S_OK;
    }

    UINT32 fontAxisCount = fontFace5->GetFontAxisValueCount();
    UINT32 argsCoordCount = args.getVariationDesignPosition().coordinateCount;
    AutoSTMalloc<8, DWRITE_FONT_AXIS_VALUE> variation(fontAxisCount);
    SkTScopedComPtr<IDWriteFontResource> fontResource;
    HR(fontFace5->GetFontResource(&fontResource));
    HR(fontResource->GetDefaultFontAxisValues(variation.get(), fontAxisCount));

    AutoSTMalloc<8, WinPortsAxisValue> baseAxes(fontAxisCount);
    for (UINT32 i = 0; i < fontAxisCount; ++i) {
        baseAxes[i] = {static_cast<uint32_t>(variation[i].axisTag), variation[i].value};
    }
    AutoSTMalloc<8, WinPortsAxisValue> reqAxes(argsCoordCount);
    for (UINT32 i = 0; i < argsCoordCount; ++i) {
        reqAxes[i] = {args.getVariationDesignPosition().coordinates[i].axis,
                      args.getVariationDesignPosition().coordinates[i].value};
    }
    skia_rs_win_ports_dw_merge_variation_axes(
            baseAxes.get(), fontAxisCount, reqAxes.get(), argsCoordCount);
    for (UINT32 i = 0; i < fontAxisCount; ++i) {
        variation[i].value = baseAxes[i].value;
    }

    SkTScopedComPtr<IDWriteFontFace5> fontFace5Out;
    HR(fontResource->CreateFontFace(
            fontFace->GetSimulations(), variation.get(), fontAxisCount, &fontFace5Out));
    fontFace.reset();
    HR(fontFace5Out->QueryInterface(&fontFace));
    return S_OK;
}

static SkTScopedComPtr<IDWriteFontFace> create_font_face_from_stream(
        IDWriteFactory3* factory3,
        IDWriteFontFileLoader* fontFileLoader,
        UINT32 ttcIndex,
        const SkFontArguments& args) {
    UINT32 fontFileReferenceKey = 0;
    SkTScopedComPtr<IDWriteFontFile> fontFile;
    HRN(factory3->CreateCustomFontFileReference(
            &fontFileReferenceKey, sizeof(fontFileReferenceKey), fontFileLoader, &fontFile));

    DWRITE_FONT_SIMULATIONS simulations = static_cast<DWRITE_FONT_SIMULATIONS>(
            skia_rs_win_ports_dw_allowed_sims(
                    opt_bool_to_i8(args.getSyntheticBold()),
                    opt_bool_to_i8(args.getSyntheticOblique()),
                    false));

    SkTScopedComPtr<IDWriteFontFaceReference> fontFaceReference;
    HRN(factory3->CreateFontFaceReference(
            fontFile.get(), ttcIndex, simulations, &fontFaceReference));

    SkTScopedComPtr<IDWriteFontFace3> fontFace3;
    HRN(fontFaceReference->CreateFontFace(&fontFace3));
    if (fontFace3->GetIndex() != ttcIndex) {
        return nullptr;
    }

    SkTScopedComPtr<IDWriteFontFace> fontFace;
    HRN(fontFace3->QueryInterface(&fontFace));
    return fontFace;
}

}  // namespace

sk_sp<SkTypeface> DWriteFontTypeface::MakeFromStream(std::unique_ptr<SkStreamAsset> stream,
                                                     const SkFontArguments& args) {
    IDWriteFactory* factory = sk_get_dwrite_factory();
    if (!factory) {
        return nullptr;
    }

    int ttcIndex = args.getCollectionIndex();
    if (ttcIndex < 0) {
        return nullptr;
    }

    SkTScopedComPtr<StreamFontFileLoader> fontFileLoader;
    HRN(StreamFontFileLoader::Create(std::move(stream), &fontFileLoader));
    HRN(factory->RegisterFontFileLoader(fontFileLoader.get()));
    SkAutoIDWriteUnregister<StreamFontFileLoader> autoUnregisterFile(factory, fontFileLoader.get());

    SkTScopedComPtr<IDWriteFactory3> factory3;
    if (SUCCEEDED(factory->QueryInterface(&factory3)) && factory3) {
        SkTScopedComPtr<IDWriteFontFace> fontFace = create_font_face_from_stream(
                factory3.get(), fontFileLoader.get(), SkTo<UINT32>(ttcIndex), args);
        if (!fontFace) {
            return nullptr;
        }
        apply_fontargument_variation(fontFace, args);
        return DWriteFontTypeface::Make(
                factory,
                fontFace.get(),
                nullptr,
                nullptr,
                sk_make_sp<DWriteFontTypeface::Loaders>(factory, autoUnregisterFile.release()),
                args.getPalette());
    }

    SkTScopedComPtr<StreamFontCollectionLoader> fontCollectionLoader;
    HRN(StreamFontCollectionLoader::Create(fontFileLoader.get(), &fontCollectionLoader));
    HRN(factory->RegisterFontCollectionLoader(fontCollectionLoader.get()));
    SkAutoIDWriteUnregister<StreamFontCollectionLoader> autoUnregisterCollection(
            factory, fontCollectionLoader.get());

    SkTScopedComPtr<IDWriteFontCollection> fontCollection;
    HRN(factory->CreateCustomFontCollection(fontCollectionLoader.get(), nullptr, 0, &fontCollection));

    struct BestMatch {
        UINT32 familyIndex = 0;
        UINT32 fontIndex = 0;
        int distance = 0;
    };
    std::optional<BestMatch> bestMatch;
    int8_t boldReq = opt_bool_to_i8(args.getSyntheticBold());
    int8_t obliqueReq = opt_bool_to_i8(args.getSyntheticOblique());

    UINT32 familyCount = fontCollection->GetFontFamilyCount();
    for (UINT32 familyIndex = 0; familyIndex < familyCount; ++familyIndex) {
        SkTScopedComPtr<IDWriteFontFamily> fontFamily;
        HRN(fontCollection->GetFontFamily(familyIndex, &fontFamily));

        UINT32 fontCount = fontFamily->GetFontCount();
        for (UINT32 fontIndex = 0; fontIndex < fontCount; ++fontIndex) {
            SkTScopedComPtr<IDWriteFont> font;
            HRN(fontFamily->GetFont(fontIndex, &font));

            SkTScopedComPtr<IDWriteFontFace> fontFace;
            HRN(font->CreateFontFace(&fontFace));
            if (static_cast<int>(fontFace->GetIndex()) != ttcIndex) {
                continue;
            }

            uint8_t distance = skia_rs_win_ports_dw_simulation_distance(
                    boldReq, obliqueReq, static_cast<uint32_t>(font->GetSimulations()));
            if (!bestMatch.has_value() || distance < bestMatch->distance) {
                bestMatch = {familyIndex, fontIndex, distance};
            }
        }
    }

    if (bestMatch.has_value()) {
        SkTScopedComPtr<IDWriteFontFamily> fontFamily;
        HRN(fontCollection->GetFontFamily(bestMatch->familyIndex, &fontFamily));
        SkTScopedComPtr<IDWriteFont> font;
        HRN(fontFamily->GetFont(bestMatch->fontIndex, &font));
        SkTScopedComPtr<IDWriteFontFace> fontFace;
        HRN(font->CreateFontFace(&fontFace));

        apply_fontargument_variation(fontFace, args);
        return DWriteFontTypeface::Make(
                factory,
                fontFace.get(),
                font.get(),
                fontFamily.get(),
                sk_make_sp<DWriteFontTypeface::Loaders>(
                        factory, autoUnregisterFile.release(), autoUnregisterCollection.release()),
                args.getPalette());
    }
    return nullptr;
}

// ============================================================================
// Part 2: SkScalerContext_DW (`SkScalerContext_win_dw.cpp`)
// ============================================================================

SkScalerContext_DW::SkScalerContext_DW(DWriteFontTypeface& typefaceRef,
                                       const SkScalerContextEffects& effects,
                                       const SkDescriptor* desc)
    : SkScalerContext(typefaceRef, effects, desc) {
    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    fGlyphCount = typeface->fDWriteFontFace->GetGlyphCount();

    SkVector scale;
    fRec.computeMatrices(SkScalerContextRec::PreMatrixScale::kVertical, &scale, &fSkXform);

    fXform.m11 = SkScalarToFloat(fSkXform.getScaleX());
    fXform.m12 = SkScalarToFloat(fSkXform.getSkewY());
    fXform.m21 = SkScalarToFloat(fSkXform.getSkewX());
    fXform.m22 = SkScalarToFloat(fSkXform.getScaleY());
    fXform.dx = 0;
    fXform.dy = 0;

    Exclusive l(maybe_dw_mutex(*typeface));
    AutoTDWriteTable<SkOTTableGridAndScanProcedure> gasp(typeface->fDWriteFontFace.get());
    AutoTDWriteTable<SkOTTableEmbeddedBitmapLocation> eblc(typeface->fDWriteFontFace.get());
    AutoTDWriteTable<SkOTTableEmbeddedBitmapScaling> ebsc(typeface->fDWriteFontFace.get());
    AutoTDWriteTable<SkOTTableMaximumProfile> maxp(typeface->fDWriteFontFace.get());
    constexpr UINT32 kCBDTTag = DWRITE_MAKE_OPENTYPE_TAG('C', 'B', 'D', 'T');
    AutoDWriteTable cbdt(typeface->fDWriteFontFace.get(), kCBDTTag);

    WinPortsDwRenderConfigIn cfgIn{
            scale.fY,
            static_cast<uint8_t>(fRec.fMaskFormat),
            fRec.fFlags,
            static_cast<uint8_t>(fRec.getHinting()),
            fRec.fPreSkewX,
            fRec.fPost2x2[0][0],
            fRec.fPost2x2[0][1],
            fRec.fPost2x2[1][0],
            fRec.fPost2x2[1][1],
            this->isLinearMetrics(),
            typeface->fFactory2.get() != nullptr && typeface->fDWriteFontFace2.get() != nullptr,
            cbdt.fExists != FALSE,
    };

    WinPortsDwRenderConfigOut cfg = skia_rs_win_ports_dw_select_render_config(
            &cfgIn,
            gasp.fExists ? gasp.fData : nullptr,
            gasp.fExists ? gasp.fSize : 0,
            eblc.fExists ? eblc.fData : nullptr,
            eblc.fExists ? eblc.fSize : 0,
            ebsc.fExists ? ebsc.fData : nullptr,
            ebsc.fExists ? ebsc.fSize : 0,
            maxp.fExists ? maxp.fData : nullptr,
            maxp.fExists ? maxp.fSize : 0);

    fTextSizeRender = cfg.text_size_render;
    fTextSizeMeasure = cfg.text_size_measure;
    fRenderingMode = static_cast<DWRITE_RENDERING_MODE>(cfg.rendering_mode);
    fTextureType = static_cast<DWRITE_TEXTURE_TYPE>(cfg.texture_type);
    fMeasuringMode = static_cast<DWRITE_MEASURING_MODE>(cfg.measuring_mode);
    fAntiAliasMode = static_cast<DWRITE_TEXT_ANTIALIAS_MODE>(cfg.antialias_mode);
    fGridFitMode = static_cast<DWRITE_GRID_FIT_MODE>(cfg.grid_fit_mode);
}

SkScalerContext_DW::~SkScalerContext_DW() {}

#if DWRITE_CORE || (defined(NTDDI_WIN11_ZN) && NTDDI_VERSION >= NTDDI_WIN11_ZN)

namespace {
static SkColor4f sk_color_from(DWRITE_COLOR_F const& color) {
    return SkColor4f{color.r, color.g, color.b, color.a};
}
static DWRITE_COLOR_F dw_color_from(SkColor4f const& color) {
    DWRITE_COLOR_F dwColor;
    dwColor.r = color.fR;
    dwColor.g = color.fG;
    dwColor.b = color.fB;
    dwColor.a = color.fA;
    return dwColor;
}
static SkRect sk_rect_from(D2D_RECT_F const& rect) {
    return SkRect{rect.left, rect.top, rect.right, rect.bottom};
}
static constexpr bool D2D_RECT_F_is_empty(const D2D_RECT_F& r) {
    return r.right <= r.left || r.bottom <= r.top;
}
static SkMatrix sk_matrix_from(DWRITE_MATRIX const& m) {
    return SkMatrix::MakeAll(m.m11, m.m21, m.dx, m.m12, m.m22, m.dy, 0, 0, 1);
}
static SkGradient make_srgb_gradient(const WinPortsGradientStopBuf& buf, SkTileMode tileMode) {
    std::vector<SkColor4f> colors(buf.len);
    std::vector<SkScalar> positions(buf.len);
    for (size_t i = 0; i < buf.len; ++i) {
        colors[i] = SkColor4f{buf.ptr[i].r, buf.ptr[i].g, buf.ptr[i].b, buf.ptr[i].a};
        positions[i] = buf.ptr[i].position;
    }
    return SkGradient(
            SkGradient::Colors(colors, positions, tileMode),
            SkGradient::Interpolation{SkGradient::Interpolation::InPremul::kNo,
                                      SkGradient::Interpolation::ColorSpace::kSRGB,
                                      SkGradient::Interpolation::HueMethod::kShorter});
}
}  // namespace

bool SkScalerContext_DW::drawColorV1Paint(SkCanvas& canvas,
                                          IDWritePaintReader& reader,
                                          DWRITE_PAINT_ELEMENT const& element) {
    auto drawChildren = [&](uint32_t childCount) -> bool {
        if (childCount != 0) {
            DWRITE_PAINT_ELEMENT childElement;
            HRB(reader.MoveToFirstChild(&childElement));
            this->drawColorV1Paint(canvas, reader, childElement);
            for (uint32_t i = 1; i < childCount; i++) {
                HRB(reader.MoveToNextSibling(&childElement));
                this->drawColorV1Paint(canvas, reader, childElement);
            }
            HRB(reader.MoveToParent());
        }
        return true;
    };

    SkAutoCanvasRestore restoreCanvas(&canvas, true);
    switch (element.paintType) {
        case DWRITE_PAINT_TYPE_NONE:
            return true;

        case DWRITE_PAINT_TYPE_LAYERS:
            return drawChildren(element.paint.layers.childCount);

        case DWRITE_PAINT_TYPE_SOLID_GLYPH: {
            auto const& solidGlyph = element.paint.solidGlyph;
            SkPathBuilder builder;
            SkTScopedComPtr<IDWriteGeometrySink> geometryToPath;
            HRBM(SkDWriteGeometrySink::Create(&builder, &geometryToPath),
                 "Could not create geometry to path converter.");
            UINT16 glyphId = SkTo<UINT16>(solidGlyph.glyphIndex);
            {
                Exclusive l(maybe_dw_mutex(*this->getDWriteTypeface()));
                HRBM(this->getDWriteTypeface()->fDWriteFontFace->GetGlyphRunOutline(
                             SkScalarToFloat(fTextSizeRender),
                             &glyphId, nullptr, nullptr, 1, FALSE, FALSE, geometryToPath.get()),
                     "Could not create glyph outline.");
            }
            builder.transform(SkMatrix::Scale(1.0f / fTextSizeRender, 1.0f / fTextSizeRender));
            SkPaint skPaint;
            skPaint.setColor4f(sk_color_from(solidGlyph.color.value));
            skPaint.setAntiAlias(fRenderingMode != DWRITE_RENDERING_MODE_ALIASED);
            canvas.drawPath(builder.detach(), skPaint);
            return true;
        }

        case DWRITE_PAINT_TYPE_SOLID: {
            SkPaint skPaint;
            skPaint.setColor4f(sk_color_from(element.paint.solid.value));
            canvas.drawPaint(skPaint);
            return true;
        }

        case DWRITE_PAINT_TYPE_LINEAR_GRADIENT: {
            auto const& lg = element.paint.linearGradient;
            if (lg.gradientStopCount == 0) {
                return true;
            }
            std::vector<D2D1_GRADIENT_STOP> stops(lg.gradientStopCount);
            HRBM(reader.GetGradientStops(0, stops.size(), stops.data()),
                 "Could not get linear gradient stops.");
            std::vector<WinPortsGradientStop> inStops(stops.size());
            for (size_t i = 0; i < stops.size(); ++i) {
                inStops[i] = {stops[i].position,
                              stops[i].color.r, stops[i].color.g, stops[i].color.b, stops[i].color.a};
            }
            WinPortsColrLinearOut plan = skia_rs_win_ports_dw_prepare_colr_linear(
                    lg.x0, lg.y0, lg.x1, lg.y1, lg.x2, lg.y2,
                    static_cast<uint32_t>(lg.extendMode), inStops.data(), inStops.size());
            SK_AT_SCOPE_EXIT(skia_rs_win_ports_free_gradient_stops(plan.stops));
            SkPaint skPaint;
            if (plan.kind == 1) {
                skPaint.setColor4f({plan.solid.r, plan.solid.g, plan.solid.b, plan.solid.a});
                canvas.drawPaint(skPaint);
            } else if (plan.kind == 2) {
                SkPoint pts[2] = {{plan.p0x, plan.p0y}, {plan.p1x, plan.p1y}};
                skPaint.setColor(SK_ColorBLACK);
                skPaint.setShader(SkShaders::LinearGradient(
                        pts, make_srgb_gradient(plan.stops, static_cast<SkTileMode>(plan.tile_mode))));
                canvas.drawPaint(skPaint);
            }
            return true;
        }

        case DWRITE_PAINT_TYPE_RADIAL_GRADIENT: {
            auto const& rg = element.paint.radialGradient;
            if (rg.gradientStopCount == 0) {
                return true;
            }
            std::vector<D2D1_GRADIENT_STOP> stops(rg.gradientStopCount);
            HRBM(reader.GetGradientStops(0, stops.size(), stops.data()),
                 "Could not get radial gradient stops.");
            std::vector<WinPortsGradientStop> inStops(stops.size());
            for (size_t i = 0; i < stops.size(); ++i) {
                inStops[i] = {stops[i].position,
                              stops[i].color.r, stops[i].color.g, stops[i].color.b, stops[i].color.a};
            }
            WinPortsColrRadialOut plan = skia_rs_win_ports_dw_prepare_colr_radial(
                    rg.x0, rg.y0, rg.radius0, rg.x1, rg.y1, rg.radius1,
                    static_cast<uint32_t>(rg.extendMode), inStops.data(), inStops.size());
            SK_AT_SCOPE_EXIT(skia_rs_win_ports_free_gradient_stops(plan.stops));
            SkPaint skPaint;
            if (plan.kind == 1) {
                skPaint.setColor4f({plan.solid.r, plan.solid.g, plan.solid.b, plan.solid.a});
                canvas.drawPaint(skPaint);
            } else if (plan.kind == 2) {
                skPaint.setColor(SK_ColorBLACK);
                skPaint.setShader(SkShaders::TwoPointConicalGradient(
                        {plan.start_x, plan.start_y},
                        plan.start_radius,
                        {plan.end_x, plan.end_y},
                        plan.end_radius,
                        make_srgb_gradient(plan.stops, static_cast<SkTileMode>(plan.tile_mode))));
                canvas.drawPaint(skPaint);
            }
            return true;
        }

        case DWRITE_PAINT_TYPE_SWEEP_GRADIENT: {
            auto const& sg = element.paint.sweepGradient;
            if (sg.gradientStopCount == 0) {
                return true;
            }
            std::vector<D2D1_GRADIENT_STOP> stops(sg.gradientStopCount);
            HRBM(reader.GetGradientStops(0, stops.size(), stops.data()),
                 "Could not get sweep gradient stops");
            std::vector<WinPortsGradientStop> inStops(stops.size());
            for (size_t i = 0; i < stops.size(); ++i) {
                inStops[i] = {stops[i].position,
                              stops[i].color.r, stops[i].color.g, stops[i].color.b, stops[i].color.a};
            }
            WinPortsColrSweepOut plan = skia_rs_win_ports_dw_prepare_colr_sweep(
                    sg.centerX, sg.centerY, sg.startAngle, sg.endAngle,
                    static_cast<uint32_t>(sg.extendMode), inStops.data(), inStops.size());
            SK_AT_SCOPE_EXIT(skia_rs_win_ports_free_gradient_stops(plan.stops));
            SkPaint skPaint;
            if (plan.kind == 1) {
                skPaint.setColor4f({plan.solid.r, plan.solid.g, plan.solid.b, plan.solid.a});
                canvas.drawPaint(skPaint);
            } else if (plan.kind == 2) {
                skPaint.setColor(SK_ColorBLACK);
                skPaint.setShader(SkShaders::SweepGradient(
                        {plan.center_x, plan.center_y},
                        plan.start_angle,
                        plan.end_angle,
                        make_srgb_gradient(plan.stops, static_cast<SkTileMode>(plan.tile_mode))));
                canvas.drawPaint(skPaint);
            }
            return true;
        }

        case DWRITE_PAINT_TYPE_GLYPH: {
            SkPathBuilder builder;
            SkTScopedComPtr<IDWriteGeometrySink> geometryToPath;
            HRBM(SkDWriteGeometrySink::Create(&builder, &geometryToPath),
                 "Could not create geometry to path converter.");
            UINT16 glyphId = SkTo<UINT16>(element.paint.glyph.glyphIndex);
            {
                Exclusive l(maybe_dw_mutex(*this->getDWriteTypeface()));
                HRBM(this->getDWriteTypeface()->fDWriteFontFace->GetGlyphRunOutline(
                             SkScalarToFloat(fTextSizeRender),
                             &glyphId, nullptr, nullptr, 1, FALSE, FALSE, geometryToPath.get()),
                     "Could not create glyph outline.");
            }
            builder.transform(SkMatrix::Scale(1.0f / fTextSizeRender, 1.0f / fTextSizeRender));
            canvas.clipPath(builder.detach(), fRenderingMode != DWRITE_RENDERING_MODE_ALIASED);
            drawChildren(1);
            return true;
        }

        case DWRITE_PAINT_TYPE_COLOR_GLYPH: {
            auto const& colorGlyph = element.paint.colorGlyph;
            if (!D2D_RECT_F_is_empty(colorGlyph.clipBox)) {
                canvas.clipRect(sk_rect_from(colorGlyph.clipBox),
                                fRenderingMode != DWRITE_RENDERING_MODE_ALIASED);
            }
            drawChildren(1);
            return true;
        }

        case DWRITE_PAINT_TYPE_TRANSFORM: {
            canvas.concat(sk_matrix_from(element.paint.transform));
            drawChildren(1);
            return true;
        }

        case DWRITE_PAINT_TYPE_COMPOSITE: {
            SkPaint blendModePaint;
            blendModePaint.setBlendMode(static_cast<SkBlendMode>(
                    skia_rs_win_ports_dw_composite_to_blend_mode(
                            static_cast<uint32_t>(element.paint.composite.mode))));
            SkAutoCanvasRestore acr(&canvas, false);
            DWRITE_PAINT_ELEMENT sourceElement;
            DWRITE_PAINT_ELEMENT backdropElement;
            HRBM(reader.MoveToFirstChild(&sourceElement), "Could not move to child.");
            HRBM(reader.MoveToNextSibling(&backdropElement), "Could not move to sibling.");
            canvas.saveLayer(nullptr, nullptr);
            this->drawColorV1Paint(canvas, reader, backdropElement);
            HRBM(reader.MoveToParent(), "Could not move to parent.");
            HRBM(reader.MoveToFirstChild(&sourceElement), "Could not move to child.");
            canvas.saveLayer(nullptr, &blendModePaint);
            this->drawColorV1Paint(canvas, reader, sourceElement);
            HRBM(reader.MoveToParent(), "Could not move to parent.");
            return true;
        }

        default:
            return false;
    }
}

bool SkScalerContext_DW::drawColorV1Image(const SkGlyph& glyph, SkCanvas& canvas) {
    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    IDWriteFontFace7* fontFace = typeface->fDWriteFontFace7;
    if (!fontFace) {
        return false;
    }
    SkTScopedComPtr<IDWritePaintReader> paintReader;
    HRBM(fontFace->CreatePaintReader(DWRITE_GLYPH_IMAGE_FORMATS_COLR_PAINT_TREE,
                                     DWRITE_PAINT_FEATURE_LEVEL_COLR_V1,
                                     &paintReader),
         "Could not create paint reader.");

    DWRITE_PAINT_ELEMENT paintElement;
    D2D_RECT_F clipBox;
    DWRITE_PAINT_ATTRIBUTES attributes;
    HRBM(paintReader->SetCurrentGlyph(glyph.getGlyphID(), &paintElement, &clipBox, &attributes),
         "Could not set current glyph.");
    if (paintElement.paintType == DWRITE_PAINT_TYPE_NONE) {
        return false;
    }

    SkMatrix matrix = fSkXform;
    matrix.preScale(fTextSizeRender, fTextSizeRender);
    if (this->isSubpixel()) {
        matrix.postTranslate(SkFixedToScalar(glyph.getSubXFixed()),
                             SkFixedToScalar(glyph.getSubYFixed()));
    }
    canvas.concat(matrix);
    if (!D2D_RECT_F_is_empty(clipBox)) {
        canvas.clipRect(sk_rect_from(clipBox));
    }
    paintReader->SetTextColor(dw_color_from(SkColor4f::FromColor(fRec.fForegroundColor)));
    paintReader->SetCustomColorPalette(typeface->fDWPalette.get(), typeface->fPaletteEntryCount);
    return this->drawColorV1Paint(canvas, *paintReader, paintElement);
}

bool SkScalerContext_DW::generateColorV1Image(const SkGlyph& glyph, void* imageBuffer) {
    SkASSERT(glyph.maskFormat() == SkMask::Format::kARGB32_Format);
    SkBitmap dstBitmap;
    dstBitmap.installPixels(
            SkImageInfo::Make(glyph.width(), glyph.height(), kN32_SkColorType, kPremul_SkAlphaType),
            imageBuffer,
            glyph.rowBytes());
    SkCanvas canvas(dstBitmap);
    canvas.clear(SK_ColorTRANSPARENT);
    canvas.translate(-SkIntToScalar(glyph.left()), -SkIntToScalar(glyph.top()));
    return this->drawColorV1Image(glyph, canvas);
}

bool SkScalerContext_DW::generateColorV1PaintBounds(SkMatrix* ctm,
                                                     SkRect* bounds,
                                                     IDWritePaintReader& reader,
                                                     DWRITE_PAINT_ELEMENT const& element) {
    auto boundChildren = [&](UINT32 childCount) -> bool {
        if (childCount == 0) {
            return true;
        }
        DWRITE_PAINT_ELEMENT childElement;
        HRB(reader.MoveToFirstChild(&childElement));
        this->generateColorV1PaintBounds(ctm, bounds, reader, childElement);
        for (uint32_t i = 1; i < childCount; ++i) {
            HRB(reader.MoveToNextSibling(&childElement));
            this->generateColorV1PaintBounds(ctm, bounds, reader, childElement);
        }
        HRB(reader.MoveToParent());
        return true;
    };

    SkMatrix restoreMatrix = *ctm;
    SK_AT_SCOPE_EXIT(*ctm = restoreMatrix);

    switch (element.paintType) {
        case DWRITE_PAINT_TYPE_NONE:
            return false;
        case DWRITE_PAINT_TYPE_LAYERS:
            return boundChildren(element.paint.layers.childCount);
        case DWRITE_PAINT_TYPE_SOLID_GLYPH:
        case DWRITE_PAINT_TYPE_GLYPH: {
            UINT16 glyphId = SkTo<UINT16>(
                    element.paintType == DWRITE_PAINT_TYPE_SOLID_GLYPH
                            ? element.paint.solidGlyph.glyphIndex
                            : element.paint.glyph.glyphIndex);
            SkPathBuilder builder;
            SkTScopedComPtr<IDWriteGeometrySink> geometryToPath;
            HRBM(SkDWriteGeometrySink::Create(&builder, &geometryToPath),
                 "Could not create geometry to path converter.");
            {
                Exclusive l(maybe_dw_mutex(*this->getDWriteTypeface()));
                HRBM(this->getDWriteTypeface()->fDWriteFontFace->GetGlyphRunOutline(
                             SkScalarToFloat(fTextSizeRender),
                             &glyphId, nullptr, nullptr, 1, FALSE, FALSE, geometryToPath.get()),
                     "Could not create glyph outline.");
            }
            SkMatrix t = *ctm;
            t.preConcat(SkMatrix::Scale(1.0f / fTextSizeRender, 1.0f / fTextSizeRender));
            builder.transform(t);
            bounds->join(builder.detach().getBounds());
            return true;
        }
        case DWRITE_PAINT_TYPE_SOLID:
        case DWRITE_PAINT_TYPE_LINEAR_GRADIENT:
        case DWRITE_PAINT_TYPE_RADIAL_GRADIENT:
        case DWRITE_PAINT_TYPE_SWEEP_GRADIENT:
            return true;
        case DWRITE_PAINT_TYPE_COLOR_GLYPH: {
            auto const& colorGlyph = element.paint.colorGlyph;
            if (D2D_RECT_F_is_empty(colorGlyph.clipBox)) {
                return boundChildren(1);
            }
            SkRect r = sk_rect_from(colorGlyph.clipBox);
            ctm->mapRect(&r);
            bounds->join(r);
            return true;
        }
        case DWRITE_PAINT_TYPE_TRANSFORM:
            ctm->preConcat(sk_matrix_from(element.paint.transform));
            return boundChildren(1);
        case DWRITE_PAINT_TYPE_COMPOSITE:
            return boundChildren(2);
        default:
            return false;
    }
}

bool SkScalerContext_DW::generateColorV1Metrics(const SkGlyph& glyph, SkRect* bounds) {
    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    IDWriteFontFace7* fontFace = typeface->fDWriteFontFace7;
    if (!fontFace) {
        return false;
    }
    SkTScopedComPtr<IDWritePaintReader> paintReader;
    HRESULT hr = fontFace->CreatePaintReader(DWRITE_GLYPH_IMAGE_FORMATS_COLR_PAINT_TREE,
                                             DWRITE_PAINT_FEATURE_LEVEL_COLR_V1,
                                             &paintReader);
    if (FAILED(hr)) {
        return false;
    }
    DWRITE_PAINT_ELEMENT paintElement;
    D2D_RECT_F clipBox;
    DWRITE_PAINT_ATTRIBUTES attributes;
    HRBM(paintReader->SetCurrentGlyph(glyph.getGlyphID(), &paintElement, &clipBox, &attributes),
         "Could not set the current glyph.");
    if (paintElement.paintType == DWRITE_PAINT_TYPE_NONE) {
        return false;
    }
    SkMatrix matrix = fSkXform;
    matrix.preScale(fTextSizeRender, fTextSizeRender);
    if (this->isSubpixel()) {
        matrix.postTranslate(SkFixedToScalar(glyph.getSubXFixed()),
                             SkFixedToScalar(glyph.getSubYFixed()));
    }
    if (D2D_RECT_F_is_empty(clipBox)) {
        SkRect r = SkRect::MakeEmpty();
        if (!this->generateColorV1PaintBounds(&matrix, &r, *paintReader, paintElement)) {
            return false;
        }
        *bounds = r;
    } else {
        *bounds = sk_rect_from(clipBox);
        matrix.mapRect(bounds);
    }
    return true;
}

#else

bool SkScalerContext_DW::generateColorV1Metrics(const SkGlyph&, SkRect*) { return false; }
bool SkScalerContext_DW::generateColorV1Image(const SkGlyph&, void*) { return false; }
bool SkScalerContext_DW::drawColorV1Image(const SkGlyph&, SkCanvas&) { return false; }

#endif

bool SkScalerContext_DW::setAdvance(const SkGlyph& glyph, SkVector* advance) {
    *advance = {0, 0};
    UINT16 glyphId = glyph.getGlyphID();
    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    if (fGlyphCount <= glyphId) {
        return false;
    }

    DWRITE_GLYPH_METRICS gm;
    if (DWRITE_MEASURING_MODE_GDI_CLASSIC == fMeasuringMode ||
        DWRITE_MEASURING_MODE_GDI_NATURAL == fMeasuringMode) {
        Exclusive l(maybe_dw_mutex(*typeface));
        HRBM(typeface->fDWriteFontFace->GetGdiCompatibleGlyphMetrics(
                     fTextSizeMeasure,
                     1.0f,
                     nullptr,
                     DWRITE_MEASURING_MODE_GDI_NATURAL == fMeasuringMode,
                     &glyphId,
                     1,
                     &gm),
             "Could not get gdi compatible glyph metrics.");
    } else {
        Exclusive l(maybe_dw_mutex(*typeface));
        HRBM(typeface->fDWriteFontFace->GetDesignGlyphMetrics(&glyphId, 1, &gm),
             "Could not get design metrics.");
    }

    DWRITE_FONT_METRICS dwfm;
    {
        Shared l(maybe_dw_mutex(*typeface));
        typeface->fDWriteFontFace->GetMetrics(&dwfm);
    }

    SkScalar advX = skia_rs_win_ports_dw_compute_advance_x(
            fTextSizeMeasure,
            gm.advanceWidth,
            dwfm.designUnitsPerEm,
            static_cast<uint32_t>(fMeasuringMode));
    *advance = fSkXform.mapVector({advX, 0});
    return true;
}

bool SkScalerContext_DW::generateDWMetrics(const SkGlyph& glyph,
                                           DWRITE_RENDERING_MODE renderingMode,
                                           DWRITE_TEXTURE_TYPE textureType,
                                           SkRect* bounds) {
    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    fXform.dx = SkFixedToFloat(glyph.getSubXFixed());
    fXform.dy = SkFixedToFloat(glyph.getSubYFixed());

    FLOAT advance = 0;
    UINT16 glyphId = glyph.getGlyphID();
    DWRITE_GLYPH_OFFSET offset{0.0f, 0.0f};
    DWRITE_GLYPH_RUN run{typeface->fDWriteFontFace.get(),
                         SkScalarToFloat(fTextSizeRender),
                         1,
                         &glyphId,
                         &advance,
                         &offset,
                         FALSE,
                         0};

    SkTScopedComPtr<IDWriteGlyphRunAnalysis> glyphRunAnalysis;
    {
        Exclusive l(maybe_dw_mutex(*typeface));
        if (typeface->fFactory2 &&
            (fGridFitMode == DWRITE_GRID_FIT_MODE_DISABLED ||
             fAntiAliasMode == DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE)) {
            HRBM(typeface->fFactory2->CreateGlyphRunAnalysis(
                         &run, &fXform, renderingMode, fMeasuringMode, fGridFitMode, fAntiAliasMode,
                         0.0f, 0.0f, &glyphRunAnalysis),
                 "Could not create DW2 glyph run analysis.");
        } else {
            HRBM(typeface->fFactory->CreateGlyphRunAnalysis(
                         &run, 1.0f, &fXform, renderingMode, fMeasuringMode, 0.0f, 0.0f,
                         &glyphRunAnalysis),
                 "Could not create glyph run analysis.");
        }
    }
    RECT bbox;
    {
        Shared l(maybe_dw_mutex(*typeface));
        HRBM(glyphRunAnalysis->GetAlphaTextureBounds(textureType, &bbox),
             "Could not get texture bounds.");
    }
    if (bbox.left >= bbox.right || bbox.top >= bbox.bottom) {
        return false;
    }
    *bounds = SkRect::MakeLTRB(bbox.left, bbox.top, bbox.right, bbox.bottom);
    return true;
}

bool SkScalerContext_DW::getColorGlyphRun(const SkGlyph& glyph,
                                          IDWriteColorGlyphRunEnumerator** colorGlyph) {
    FLOAT advance = 0;
    UINT16 glyphId = glyph.getGlyphID();
    DWRITE_GLYPH_OFFSET offset{0.0f, 0.0f};
    DWRITE_GLYPH_RUN run{this->getDWriteTypeface()->fDWriteFontFace.get(),
                         SkScalarToFloat(fTextSizeRender),
                         1,
                         &glyphId,
                         &advance,
                         &offset,
                         FALSE,
                         0};
    HRESULT hr = this->getDWriteTypeface()->fFactory2->TranslateColorGlyphRun(
            0, 0, &run, nullptr, fMeasuringMode, &fXform, 0, colorGlyph);
    if (hr == DWRITE_E_NOCOLOR) {
        return false;
    }
    HRBM(hr, "Failed to translate color glyph run");
    return true;
}

bool SkScalerContext_DW::generateColorMetrics(const SkGlyph& glyph, SkRect* bounds) {
    SkTScopedComPtr<IDWriteColorGlyphRunEnumerator> colorLayers;
    if (!getColorGlyphRun(glyph, &colorLayers)) {
        return false;
    }
    *bounds = SkRect::MakeEmpty();
    BOOL hasNextRun = FALSE;
    while (SUCCEEDED(colorLayers->MoveNext(&hasNextRun)) && hasNextRun) {
        const DWRITE_COLOR_GLYPH_RUN* colorGlyph = nullptr;
        HRBM(colorLayers->GetCurrentRun(&colorGlyph), "Could not get current color glyph run");
        SkPathBuilder builder;
        SkTScopedComPtr<IDWriteGeometrySink> geometryToPath;
        HRBM(SkDWriteGeometrySink::Create(&builder, &geometryToPath),
             "Could not create geometry to path converter.");
        {
            Exclusive l(maybe_dw_mutex(*this->getDWriteTypeface()));
            HRBM(colorGlyph->glyphRun.fontFace->GetGlyphRunOutline(
                         colorGlyph->glyphRun.fontEmSize,
                         colorGlyph->glyphRun.glyphIndices,
                         colorGlyph->glyphRun.glyphAdvances,
                         colorGlyph->glyphRun.glyphOffsets,
                         colorGlyph->glyphRun.glyphCount,
                         colorGlyph->glyphRun.isSideways,
                         colorGlyph->glyphRun.bidiLevel % 2,
                         geometryToPath.get()),
                 "Could not create glyph outline.");
        }
        bounds->join(builder.detach().getBounds());
    }
    SkMatrix matrix = fSkXform;
    if (this->isSubpixel()) {
        matrix.postTranslate(SkFixedToScalar(glyph.getSubXFixed()),
                             SkFixedToScalar(glyph.getSubYFixed()));
    }
    matrix.mapRect(bounds);
    return true;
}

bool SkScalerContext_DW::generateSVGMetrics(const SkGlyph& glyph, SkRect* bounds) {
    SkPictureRecorder recorder;
    SkRect infiniteRect = SkRect::MakeLTRB(
            -SK_ScalarInfinity, -SK_ScalarInfinity, SK_ScalarInfinity, SK_ScalarInfinity);
    sk_sp<SkBBoxHierarchy> bboxh = SkRTreeFactory()();
    SkCanvas* recordingCanvas = recorder.beginRecording(infiniteRect, bboxh);
    if (!this->drawSVGImage(glyph, *recordingCanvas)) {
        return false;
    }
    sk_sp<SkPicture> pic = recorder.finishRecordingAsPicture();
    *bounds = pic->cullRect();
    SkASSERT(bounds->isFinite());
    bounds->roundOut(bounds);
    return true;
}

namespace {
struct DwPngContext {
    SkTScopedComPtr<IDWriteFontFace4> fontFace4;
    raw_ptr<void> glyphDataContext;
    DwPngContext(IDWriteFontFace4* face4, void* context)
        : fontFace4(SkRefComPtr(face4)), glyphDataContext(context) {}
};
static void dw_png_release_proc(const void*, void* context) {
    auto* ctx = static_cast<DwPngContext*>(context);
    ctx->fontFace4->ReleaseGlyphImageData(ctx->glyphDataContext.ExtractAsDangling());
    delete ctx;
}
static void dw_check_png() {
    SkASSERTF(SkCodecs::HasDecoder("png"),
              "No PNG decoder registered. A call to SkCodecs::Register is necessary.");
}
}  // namespace

bool SkScalerContext_DW::generatePngMetrics(const SkGlyph& glyph, SkRect* bounds) {
    IDWriteFontFace4* fontFace4 = this->getDWriteTypeface()->fDWriteFontFace4.get();
    if (!fontFace4) {
        return false;
    }
    DWRITE_GLYPH_IMAGE_FORMATS imageFormats;
    HRBM(fontFace4->GetGlyphImageFormats(glyph.getGlyphID(), 0, UINT32_MAX, &imageFormats),
         "Cannot get glyph image formats.");
    if (!(imageFormats & DWRITE_GLYPH_IMAGE_FORMATS_PNG)) {
        return false;
    }

    DWRITE_GLYPH_IMAGE_DATA glyphData;
    void* glyphDataContext = nullptr;
    HRBM(fontFace4->GetGlyphImageData(glyph.getGlyphID(),
                                      fTextSizeRender,
                                      DWRITE_GLYPH_IMAGE_FORMATS_PNG,
                                      &glyphData,
                                      &glyphDataContext),
         "Glyph image data could not be acquired.");

    auto* context = new DwPngContext(fontFace4, glyphDataContext);
    sk_sp<SkData> data = SkData::MakeWithProc(
            glyphData.imageData, glyphData.imageDataSize, &dw_png_release_proc, context);
    sk_sp<SkImage> image = SkImages::DeferredFromEncodedData(std::move(data));
    if (!image) {
        dw_check_png();
        return false;
    }

    *bounds = SkRect::Make(image->imageInfo().bounds());
    SkMatrix matrix = fSkXform;
    SkScalar scale = fTextSizeRender / glyphData.pixelsPerEm;
    matrix.preScale(scale, scale);
    matrix.preTranslate(-glyphData.horizontalLeftOrigin.x, -glyphData.horizontalLeftOrigin.y);
    if (this->isSubpixel()) {
        matrix.postTranslate(SkFixedToScalar(glyph.getSubXFixed()),
                             SkFixedToScalar(glyph.getSubYFixed()));
    }
    matrix.mapRect(bounds);
    bounds->roundOut(bounds);
    return true;
}

SkScalerContext::GlyphMetrics SkScalerContext_DW::generateMetrics(const SkGlyph& glyph,
                                                                  SkArenaAlloc*) {
    GlyphMetrics mx(glyph.maskFormat());
    mx.extraBits = ScalerContextBits::NONE;

    if (!this->setAdvance(glyph, &mx.advance)) {
        return mx;
    }

    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    if (typeface->fIsColorFont) {
        if (generateColorV1Metrics(glyph, &mx.bounds)) {
            mx.maskFormat = SkMask::kARGB32_Format;
            mx.extraBits |= ScalerContextBits::COLRv1;
            mx.neverRequestPath = true;
            return mx;
        }
        if (generateColorMetrics(glyph, &mx.bounds)) {
            mx.maskFormat = SkMask::kARGB32_Format;
            mx.extraBits |= ScalerContextBits::COLR;
            mx.neverRequestPath = true;
            return mx;
        }
        if (generateSVGMetrics(glyph, &mx.bounds)) {
            mx.maskFormat = SkMask::kARGB32_Format;
            mx.extraBits |= ScalerContextBits::SVG;
            mx.neverRequestPath = true;
            return mx;
        }
        if (generatePngMetrics(glyph, &mx.bounds)) {
            mx.maskFormat = SkMask::kARGB32_Format;
            mx.extraBits |= ScalerContextBits::PNG;
            mx.neverRequestPath = true;
            return mx;
        }
    }

    if (this->generateDWMetrics(glyph, fRenderingMode, fTextureType, &mx.bounds)) {
        mx.extraBits = ScalerContextBits::DW;
        return mx;
    }

    if (DWRITE_TEXTURE_ALIASED_1x1 != fTextureType ||
        DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE == fAntiAliasMode) {
        if (this->generateDWMetrics(
                    glyph, DWRITE_RENDERING_MODE_ALIASED, DWRITE_TEXTURE_ALIASED_1x1, &mx.bounds)) {
            mx.maskFormat = SkMask::kBW_Format;
            mx.extraBits = ScalerContextBits::DW_1;
            return mx;
        }
    }

    mx.computeFromPath = true;
    mx.extraBits = ScalerContextBits::PATH;
    return mx;
}

void SkScalerContext_DW::generateFontMetrics(SkFontMetrics* metrics) {
    if (!metrics) {
        return;
    }
    sk_bzero(metrics, sizeof(*metrics));

    IDWriteFontFace* fontFace = this->getDWriteTypeface()->fDWriteFontFace.get();
    DWRITE_FONT_METRICS dwfm = {};
    if (DWRITE_MEASURING_MODE_GDI_CLASSIC == fMeasuringMode ||
        DWRITE_MEASURING_MODE_GDI_NATURAL == fMeasuringMode) {
        HRVM(fontFace->GetGdiCompatibleMetrics(fTextSizeRender, 1.0f, &fXform, &dwfm),
             "Could not initialize DWFM with GDI Compatible Metrics.");
    } else {
        fontFace->GetMetrics(&dwfm);
    }

    IDWriteFontFace5* fontFace5 = this->getDWriteTypeface()->fDWriteFontFace5.get();
    IDWriteFontFace1* fontFace1 = this->getDWriteTypeface()->fDWriteFontFace1.get();
    DWRITE_FONT_METRICS1 dwfm1 = {};
    bool hasMetrics1 = false;
    if (fontFace1) {
        fontFace1->GetMetrics(&dwfm1);
        hasMetrics1 = true;
    }

    AutoTDWriteTable<SkOTTableHead> head(fontFace);
    WinPortsDwRawFontMetrics raw{
            dwfm.designUnitsPerEm,
            dwfm.ascent,
            dwfm.descent,
            dwfm.lineGap,
            dwfm.capHeight,
            dwfm.xHeight,
            dwfm.underlinePosition,
            dwfm.underlineThickness,
            dwfm.strikethroughPosition,
            dwfm.strikethroughThickness,
            fontFace5 && fontFace5->HasVariations(),
            hasMetrics1,
            dwfm1.glyphBoxLeft,
            dwfm1.glyphBoxTop,
            dwfm1.glyphBoxRight,
            dwfm1.glyphBoxBottom,
    };

    WinPortsDwFontMetricsOut out = skia_rs_win_ports_dw_compute_font_metrics(
            fTextSizeRender,
            &raw,
            (!hasMetrics1 && head.fExists) ? head.fData : nullptr,
            (!hasMetrics1 && head.fExists) ? head.fSize : 0);

    metrics->fFlags = out.flags;
    metrics->fTop = out.top;
    metrics->fAscent = out.ascent;
    metrics->fDescent = out.descent;
    metrics->fBottom = out.bottom;
    metrics->fLeading = out.leading;
    metrics->fMaxCharWidth = out.max_char_width;
    metrics->fXMin = out.x_min;
    metrics->fXMax = out.x_max;
    metrics->fXHeight = out.x_height;
    metrics->fCapHeight = out.cap_height;
    metrics->fUnderlineThickness = out.underline_thickness;
    metrics->fUnderlinePosition = out.underline_position;
    metrics->fStrikeoutThickness = out.strikeout_thickness;
    metrics->fStrikeoutPosition = out.strikeout_position;
}

void SkScalerContext_DW::BilevelToBW(const uint8_t* SK_RESTRICT src,
                                     const SkGlyph& glyph,
                                     void* imageBuffer) {
    skia_rs_win_ports_dw_bilevel_to_bw(
            src, static_cast<size_t>(glyph.width()), static_cast<size_t>(glyph.height()),
            static_cast<uint8_t*>(imageBuffer));
}

template <bool APPLY_PREBLEND>
void SkScalerContext_DW::GrayscaleToA8(const uint8_t* SK_RESTRICT src,
                                       const SkGlyph& glyph,
                                       void* imageBuffer,
                                       const uint8_t* table8) {
    skia_rs_win_ports_dw_grayscale_to_a8(
            src, static_cast<size_t>(glyph.width()), static_cast<size_t>(glyph.height()),
            static_cast<uint8_t*>(imageBuffer), glyph.rowBytes(),
            APPLY_PREBLEND ? table8 : nullptr);
}

template <bool APPLY_PREBLEND>
void SkScalerContext_DW::RGBToA8(const uint8_t* SK_RESTRICT src,
                                 const SkGlyph& glyph,
                                 void* imageBuffer,
                                 const uint8_t* table8) {
    skia_rs_win_ports_dw_rgb_to_a8(
            src, static_cast<size_t>(glyph.width()), static_cast<size_t>(glyph.height()),
            static_cast<uint8_t*>(imageBuffer), glyph.rowBytes(),
            APPLY_PREBLEND ? table8 : nullptr);
}

template <bool APPLY_PREBLEND, bool RGB>
void SkScalerContext_DW::RGBToLcd16(const uint8_t* SK_RESTRICT src,
                                    const SkGlyph& glyph,
                                    void* imageBuffer,
                                    const uint8_t* tableR,
                                    const uint8_t* tableG,
                                    const uint8_t* tableB) {
    skia_rs_win_ports_dw_rgb_to_lcd16(
            src, static_cast<size_t>(glyph.width()), static_cast<size_t>(glyph.height()),
            static_cast<uint8_t*>(imageBuffer), glyph.rowBytes(), RGB,
            APPLY_PREBLEND ? tableR : nullptr,
            APPLY_PREBLEND ? tableG : nullptr,
            APPLY_PREBLEND ? tableB : nullptr);
}

const void* SkScalerContext_DW::getDWMaskBits(const SkGlyph& glyph,
                                              DWRITE_RENDERING_MODE renderingMode,
                                              DWRITE_TEXTURE_TYPE textureType) {
    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    int sizeNeeded = glyph.width() * glyph.height();
    if (DWRITE_TEXTURE_CLEARTYPE_3x1 == textureType) {
        sizeNeeded *= 3;
    }
    if (sizeNeeded > fBits.size()) {
        fBits.resize(sizeNeeded);
    }
    std::memset(fBits.begin(), 0, sizeNeeded);

    fXform.dx = SkFixedToFloat(glyph.getSubXFixed());
    fXform.dy = SkFixedToFloat(glyph.getSubYFixed());

    FLOAT advance = 0.0f;
    UINT16 index = glyph.getGlyphID();
    DWRITE_GLYPH_OFFSET offset{0.0f, 0.0f};
    DWRITE_GLYPH_RUN run{typeface->fDWriteFontFace.get(),
                         SkScalarToFloat(fTextSizeRender),
                         1,
                         &index,
                         &advance,
                         &offset,
                         FALSE,
                         0};
    {
        SkTScopedComPtr<IDWriteGlyphRunAnalysis> glyphRunAnalysis;
        {
            Exclusive l(maybe_dw_mutex(*typeface));
            if (typeface->fFactory2 &&
                (fGridFitMode == DWRITE_GRID_FIT_MODE_DISABLED ||
                 fAntiAliasMode == DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE)) {
                HRNM(typeface->fFactory2->CreateGlyphRunAnalysis(
                             &run, &fXform, renderingMode, fMeasuringMode, fGridFitMode,
                             fAntiAliasMode, 0.0f, 0.0f, &glyphRunAnalysis),
                     "Could not create DW2 glyph run analysis.");
            } else {
                HRNM(typeface->fFactory->CreateGlyphRunAnalysis(
                             &run, 1.0f, &fXform, renderingMode, fMeasuringMode, 0.0f, 0.0f,
                             &glyphRunAnalysis),
                     "Could not create glyph run analysis.");
            }
        }
        RECT bbox{glyph.left(), glyph.top(), glyph.left() + glyph.width(), glyph.top() + glyph.height()};
        {
            Shared l(maybe_dw_mutex(*typeface));
            HRNM(glyphRunAnalysis->CreateAlphaTexture(textureType, &bbox, fBits.begin(), sizeNeeded),
                 "Could not draw mask.");
        }
    }
    return fBits.begin();
}

bool SkScalerContext_DW::generateDWImage(const SkGlyph& glyph, void* imageBuffer) {
    ScalerContextBits::value_type format = glyph.extraBits();
    DWRITE_RENDERING_MODE renderingMode = fRenderingMode;
    DWRITE_TEXTURE_TYPE textureType = fTextureType;
    if (format == ScalerContextBits::DW_1) {
        renderingMode = DWRITE_RENDERING_MODE_ALIASED;
        textureType = DWRITE_TEXTURE_ALIASED_1x1;
    }
    const void* bits = this->getDWMaskBits(glyph, renderingMode, textureType);
    if (!bits) {
        sk_bzero(imageBuffer, glyph.imageSize());
        return false;
    }

    const auto* src = static_cast<const uint8_t*>(bits);
    if (DWRITE_RENDERING_MODE_ALIASED == renderingMode) {
        BilevelToBW(src, glyph, imageBuffer);
    } else if (!isLCD(fRec)) {
        if (textureType == DWRITE_TEXTURE_ALIASED_1x1) {
            if (fPreBlend.isApplicable()) {
                GrayscaleToA8<true>(src, glyph, imageBuffer, fPreBlend.fG);
            } else {
                GrayscaleToA8<false>(src, glyph, imageBuffer, fPreBlend.fG);
            }
        } else {
            if (fPreBlend.isApplicable()) {
                RGBToA8<true>(src, glyph, imageBuffer, fPreBlend.fG);
            } else {
                RGBToA8<false>(src, glyph, imageBuffer, fPreBlend.fG);
            }
        }
    } else {
        bool isRgb = (fRec.fFlags & SkScalerContext::kLCD_BGROrder_Flag) == 0;
        if (fPreBlend.isApplicable()) {
            if (isRgb) {
                RGBToLcd16<true, true>(src, glyph, imageBuffer, fPreBlend.fR, fPreBlend.fG, fPreBlend.fB);
            } else {
                RGBToLcd16<true, false>(src, glyph, imageBuffer, fPreBlend.fR, fPreBlend.fG, fPreBlend.fB);
            }
        } else {
            if (isRgb) {
                RGBToLcd16<false, true>(src, glyph, imageBuffer, fPreBlend.fR, fPreBlend.fG, fPreBlend.fB);
            } else {
                RGBToLcd16<false, false>(src, glyph, imageBuffer, fPreBlend.fR, fPreBlend.fG, fPreBlend.fB);
            }
        }
    }
    return true;
}

bool SkScalerContext_DW::drawColorImage(const SkGlyph& glyph, SkCanvas& canvas) {
    SkTScopedComPtr<IDWriteColorGlyphRunEnumerator> colorLayers;
    if (!getColorGlyphRun(glyph, &colorLayers)) {
        SkASSERTF(false, "Could not get color layers");
        return false;
    }
    SkPaint paint;
    paint.setAntiAlias(fRenderingMode != DWRITE_RENDERING_MODE_ALIASED);
    if (this->isSubpixel()) {
        canvas.translate(SkFixedToScalar(glyph.getSubXFixed()),
                         SkFixedToScalar(glyph.getSubYFixed()));
    }
    canvas.concat(fSkXform);

    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    BOOL hasNextRun = FALSE;
    while (SUCCEEDED(colorLayers->MoveNext(&hasNextRun)) && hasNextRun) {
        const DWRITE_COLOR_GLYPH_RUN* colorGlyph = nullptr;
        HRBM(colorLayers->GetCurrentRun(&colorGlyph), "Could not get current color glyph run");
        bool validColor = true;
        SkColor color = skia_rs_win_ports_dw_resolve_colr_v0_color(
                colorGlyph->paletteIndex,
                fRec.fForegroundColor,
                typeface->fPalette.get(),
                typeface->fPaletteEntryCount,
                &validColor);
        if (!validColor) {
            SK_TRACEHR(DWRITE_E_NOCOLOR, "Invalid palette index.");
        }
        paint.setColor(color);

        SkPathBuilder builder;
        SkTScopedComPtr<IDWriteGeometrySink> geometryToPath;
        HRBM(SkDWriteGeometrySink::Create(&builder, &geometryToPath),
             "Could not create geometry to path converter.");
        {
            Exclusive l(maybe_dw_mutex(*this->getDWriteTypeface()));
            HRBM(colorGlyph->glyphRun.fontFace->GetGlyphRunOutline(
                         colorGlyph->glyphRun.fontEmSize,
                         colorGlyph->glyphRun.glyphIndices,
                         colorGlyph->glyphRun.glyphAdvances,
                         colorGlyph->glyphRun.glyphOffsets,
                         colorGlyph->glyphRun.glyphCount,
                         colorGlyph->glyphRun.isSideways,
                         colorGlyph->glyphRun.bidiLevel % 2,
                         geometryToPath.get()),
                 "Could not create glyph outline.");
        }
        canvas.drawPath(builder.detach(), paint);
    }
    return true;
}

bool SkScalerContext_DW::generateColorImage(const SkGlyph& glyph, void* imageBuffer) {
    SkASSERT(glyph.maskFormat() == SkMask::Format::kARGB32_Format);
    SkBitmap dstBitmap;
    dstBitmap.installPixels(
            SkImageInfo::Make(glyph.width(), glyph.height(), kN32_SkColorType, kPremul_SkAlphaType),
            imageBuffer,
            glyph.rowBytes());
    SkCanvas canvas(dstBitmap);
    canvas.clear(SK_ColorTRANSPARENT);
    canvas.translate(-SkIntToScalar(glyph.left()), -SkIntToScalar(glyph.top()));
    return this->drawColorImage(glyph, canvas);
}

bool SkScalerContext_DW::drawSVGImage(const SkGlyph& glyph, SkCanvas& canvas) {
    DWriteFontTypeface* typeface = this->getDWriteTypeface();
    IDWriteFontFace4* fontFace4 = typeface->fDWriteFontFace4.get();
    if (!fontFace4) {
        return false;
    }
    DWRITE_GLYPH_IMAGE_FORMATS imageFormats;
    HRBM(fontFace4->GetGlyphImageFormats(glyph.getGlyphID(), 0, UINT32_MAX, &imageFormats),
         "Cannot get glyph image formats.");
    if (!(imageFormats & DWRITE_GLYPH_IMAGE_FORMATS_SVG)) {
        return false;
    }
    SkGraphics::OpenTypeSVGDecoderFactory svgFactory = SkGraphics::GetOpenTypeSVGDecoderFactory();
    if (!svgFactory) {
        return false;
    }
    DWRITE_GLYPH_IMAGE_DATA glyphData;
    void* glyphDataContext = nullptr;
    HRBM(fontFace4->GetGlyphImageData(glyph.getGlyphID(),
                                      fTextSizeRender,
                                      DWRITE_GLYPH_IMAGE_FORMATS_SVG,
                                      &glyphData,
                                      &glyphDataContext),
         "Glyph SVG data could not be acquired.");
    auto svgDecoder = svgFactory(static_cast<const uint8_t*>(glyphData.imageData),
                                 glyphData.imageDataSize);
    fontFace4->ReleaseGlyphImageData(glyphDataContext);
    if (!svgDecoder) {
        return false;
    }
    int upem = typeface->getUnitsPerEm();
    SkMatrix matrix = fSkXform;
    SkScalar scale = fTextSizeRender / upem;
    matrix.preScale(scale, scale);
    matrix.preTranslate(-glyphData.horizontalLeftOrigin.x, -glyphData.horizontalLeftOrigin.y);
    if (this->isSubpixel()) {
        matrix.postTranslate(SkFixedToScalar(glyph.getSubXFixed()),
                             SkFixedToScalar(glyph.getSubYFixed()));
    }
    canvas.concat(matrix);
    return svgDecoder->render(canvas, upem, glyph.getGlyphID(), fRec.fForegroundColor,
                              SkSpan(typeface->fPalette.get(), typeface->fPaletteEntryCount));
}

bool SkScalerContext_DW::generateSVGImage(const SkGlyph& glyph, void* imageBuffer) {
    SkASSERT(glyph.maskFormat() == SkMask::Format::kARGB32_Format);
    SkBitmap dstBitmap;
    dstBitmap.installPixels(
            SkImageInfo::Make(glyph.width(), glyph.height(), kN32_SkColorType, kPremul_SkAlphaType),
            imageBuffer,
            glyph.rowBytes());
    SkCanvas canvas(dstBitmap);
    canvas.clear(SK_ColorTRANSPARENT);
    canvas.translate(-SkIntToScalar(glyph.left()), -SkIntToScalar(glyph.top()));
    return this->drawSVGImage(glyph, canvas);
}

bool SkScalerContext_DW::drawPngImage(const SkGlyph& glyph, SkCanvas& canvas) {
    IDWriteFontFace4* fontFace4 = this->getDWriteTypeface()->fDWriteFontFace4.get();
    if (!fontFace4) {
        return false;
    }
    DWRITE_GLYPH_IMAGE_DATA glyphData;
    void* glyphDataContext = nullptr;
    HRBM(fontFace4->GetGlyphImageData(glyph.getGlyphID(),
                                      fTextSizeRender,
                                      DWRITE_GLYPH_IMAGE_FORMATS_PNG,
                                      &glyphData,
                                      &glyphDataContext),
         "Glyph image data could not be acquired.");
    auto* context = new DwPngContext(fontFace4, glyphDataContext);
    sk_sp<SkData> data = SkData::MakeWithProc(
            glyphData.imageData, glyphData.imageDataSize, &dw_png_release_proc, context);
    sk_sp<SkImage> image = SkImages::DeferredFromEncodedData(std::move(data));
    if (!image) {
        dw_check_png();
        return false;
    }
    if (this->isSubpixel()) {
        canvas.translate(SkFixedToScalar(glyph.getSubXFixed()),
                         SkFixedToScalar(glyph.getSubYFixed()));
    }
    canvas.concat(fSkXform);
    SkScalar ratio = fTextSizeRender / glyphData.pixelsPerEm;
    canvas.scale(ratio, ratio);
    canvas.translate(-glyphData.horizontalLeftOrigin.x, -glyphData.horizontalLeftOrigin.y);
    canvas.drawImage(image, 0, 0);
    return true;
}

bool SkScalerContext_DW::generatePngImage(const SkGlyph& glyph, void* imageBuffer) {
    SkASSERT(glyph.maskFormat() == SkMask::Format::kARGB32_Format);
    SkBitmap dstBitmap;
    dstBitmap.installPixels(
            SkImageInfo::Make(glyph.width(), glyph.height(), kN32_SkColorType, kPremul_SkAlphaType),
            imageBuffer,
            glyph.rowBytes());
    SkCanvas canvas(dstBitmap);
    canvas.clear(SK_ColorTRANSPARENT);
    canvas.translate(-glyph.left(), -glyph.top());
    return this->drawPngImage(glyph, canvas);
}

void SkScalerContext_DW::generateImage(const SkGlyph& glyph, void* imageBuffer) {
    ScalerContextBits::value_type format = glyph.extraBits();
    if (format == ScalerContextBits::DW || format == ScalerContextBits::DW_1) {
        this->generateDWImage(glyph, imageBuffer);
    } else if (format == ScalerContextBits::COLRv1) {
        this->generateColorV1Image(glyph, imageBuffer);
    } else if (format == ScalerContextBits::COLR) {
        this->generateColorImage(glyph, imageBuffer);
    } else if (format == ScalerContextBits::SVG) {
        this->generateSVGImage(glyph, imageBuffer);
    } else if (format == ScalerContextBits::PNG) {
        this->generatePngImage(glyph, imageBuffer);
    } else if (format == ScalerContextBits::PATH) {
        this->generateImageFromPath(glyph, imageBuffer);
    } else {
        SK_ABORT("Bad format");
    }
}

std::optional<SkScalerContext::GeneratedPath> SkScalerContext_DW::generatePath(
        const SkGlyph& glyph) {
    SkGlyphID glyphID = glyph.getGlyphID();
    if (fGlyphCount <= glyphID) {
        return {};
    }
    SkPathBuilder builder;
    SkTScopedComPtr<IDWriteGeometrySink> geometryToPath;
    HR_GENERAL(SkDWriteGeometrySink::Create(&builder, &geometryToPath),
               "Could not create geometry to path converter.", {});
    UINT16 glyphId = SkTo<UINT16>(glyphID);
    {
        Exclusive l(maybe_dw_mutex(*this->getDWriteTypeface()));
        HR_GENERAL(this->getDWriteTypeface()->fDWriteFontFace->GetGlyphRunOutline(
                           SkScalarToFloat(fTextSizeRender),
                           &glyphId, nullptr, nullptr, 1, FALSE, FALSE, geometryToPath.get()),
                   "Could not create glyph outline.", {});
    }
    builder.transform(fSkXform);
    return {{builder.detach(), false}};
}

sk_sp<SkDrawable> SkScalerContext_DW::generateDrawable(const SkGlyph& glyph) {
    struct GlyphDrawable : public SkDrawable {
        SkScalerContext_DW* fSelf;
        SkGlyph fGlyph;
        GlyphDrawable(SkScalerContext_DW* self, const SkGlyph& glyph) : fSelf(self), fGlyph(glyph) {}
        SkRect onGetBounds() override { return fGlyph.rect(); }
        size_t onApproximateBytesUsed() override { return sizeof(GlyphDrawable); }
    };
    struct COLRv1GlyphDrawable : public GlyphDrawable {
        using GlyphDrawable::GlyphDrawable;
        void onDraw(SkCanvas* canvas) override { fSelf->drawColorV1Image(fGlyph, *canvas); }
    };
    struct COLRGlyphDrawable : public GlyphDrawable {
        using GlyphDrawable::GlyphDrawable;
        void onDraw(SkCanvas* canvas) override { fSelf->drawColorImage(fGlyph, *canvas); }
    };
    struct SVGGlyphDrawable : public GlyphDrawable {
        using GlyphDrawable::GlyphDrawable;
        void onDraw(SkCanvas* canvas) override { fSelf->drawSVGImage(fGlyph, *canvas); }
    };
    ScalerContextBits::value_type format = glyph.extraBits();
    if (format == ScalerContextBits::COLRv1) {
        return sk_sp<SkDrawable>(new COLRv1GlyphDrawable(this, glyph));
    }
    if (format == ScalerContextBits::COLR) {
        return sk_sp<SkDrawable>(new COLRGlyphDrawable(this, glyph));
    }
    if (format == ScalerContextBits::SVG) {
        return sk_sp<SkDrawable>(new SVGGlyphDrawable(this, glyph));
    }
    return nullptr;
}

// ============================================================================
// Part 3: SkFontMgr_DirectWrite (`SkFontMgr_win_dw.cpp`)
// ============================================================================

namespace {

#ifdef SK_WIN_FONTMGR_NO_SIMULATIONS
static bool HasBitmapStrikes(const SkTScopedComPtr<IDWriteFont>& font) {
    SkTScopedComPtr<IDWriteFontFace> fontFace;
    HRB(font->CreateFontFace(&fontFace));
    AutoDWriteTable ebdtTable(fontFace.get(), DWRITE_MAKE_OPENTYPE_TAG('E', 'B', 'D', 'T'));
    return ebdtTable.fExists != FALSE;
}
#endif

static HRESULT FirstMatchingFontWithoutSimulations(const SkTScopedComPtr<IDWriteFontFamily>& family,
                                                   DWriteStyle dwStyle,
                                                   SkTScopedComPtr<IDWriteFont>& font) {
    for (;;) {
        SkTScopedComPtr<IDWriteFont> searchFont;
        HR(family->GetFirstMatchingFont(
                dwStyle.fWeight, dwStyle.fWidth, dwStyle.fSlant, &searchFont));
#ifdef SK_WIN_FONTMGR_NO_SIMULATIONS
        DWRITE_FONT_SIMULATIONS sims = searchFont->GetSimulations();
        int32_t nextW = dwStyle.fWeight;
        int32_t nextS = dwStyle.fSlant;
        if (!skia_rs_win_ports_dw_next_retry_style(
                    dwStyle.fWeight,
                    dwStyle.fSlant,
                    static_cast<uint32_t>(sims),
                    0,
                    HasBitmapStrikes(searchFont),
                    &nextW,
                    &nextS)) {
            font = std::move(searchFont);
            break;
        }
        dwStyle.fWeight = static_cast<DWRITE_FONT_WEIGHT>(nextW);
        dwStyle.fSlant = static_cast<DWRITE_FONT_STYLE>(nextS);
#else
        font = std::move(searchFont);
        break;
#endif
    }
    return S_OK;
}

static HRESULT are_same(IUnknown* a, IUnknown* b, bool& same) {
    SkTScopedComPtr<IUnknown> iunkA;
    HRM(a->QueryInterface(&iunkA), "Failed to QI<IUnknown> for a.");
    SkTScopedComPtr<IUnknown> iunkB;
    HRM(b->QueryInterface(&iunkB), "Failed to QI<IUnknown> for b.");
    same = (iunkA.get() == iunkB.get());
    return S_OK;
}

struct ProtoDWriteTypeface {
    IDWriteFontFace* fDWriteFontFace;
    IDWriteFont* fDWriteFont;
    IDWriteFontFamily* fDWriteFontFamily;
};

static bool FindByDWriteFont(SkTypeface* cached, void* ctx) {
    auto* cshFace = reinterpret_cast<DWriteFontTypeface*>(cached);
    auto* ctxFace = reinterpret_cast<ProtoDWriteTypeface*>(ctx);

    SkTScopedComPtr<IDWriteFontFace5> cshFontFace5;
    SkTScopedComPtr<IDWriteFontFace5> ctxFontFace5;
    cshFace->fDWriteFontFace->QueryInterface(&cshFontFace5);
    ctxFace->fDWriteFontFace->QueryInterface(&ctxFontFace5);
    if (cshFontFace5 && ctxFontFace5) {
        return cshFontFace5->Equals(ctxFontFace5.get());
    }

    SkTScopedComPtr<IDWriteFontFace3> cshFontFace3;
    SkTScopedComPtr<IDWriteFontFace3> ctxFontFace3;
    cshFace->fDWriteFontFace->QueryInterface(&cshFontFace3);
    ctxFace->fDWriteFontFace->QueryInterface(&ctxFontFace3);

    bool same = false;
    HRB(are_same(cshFace->fDWriteFontFace.get(), ctxFace->fDWriteFontFace, same));
    if (same) {
        return true;
    }

    UINT32 cshNumFiles = 0;
    UINT32 ctxNumFiles = 0;
    HRB(cshFace->fDWriteFontFace->GetFiles(&cshNumFiles, nullptr));
    HRB(ctxFace->fDWriteFontFace->GetFiles(&ctxNumFiles, nullptr));
    if (cshNumFiles != ctxNumFiles) {
        return false;
    }

    SkTScopedComPtr<IDWriteFontFile> cshFontFile;
    SkTScopedComPtr<IDWriteFontFile> ctxFontFile;
    HRB(cshFace->fDWriteFontFace->GetFiles(&cshNumFiles, &cshFontFile));
    HRB(ctxFace->fDWriteFontFace->GetFiles(&ctxNumFiles, &ctxFontFile));

    SkTScopedComPtr<IDWriteFontFileLoader> cshLoader;
    SkTScopedComPtr<IDWriteFontFileLoader> ctxLoader;
    HRB(cshFontFile->GetLoader(&cshLoader));
    HRB(ctxFontFile->GetLoader(&ctxLoader));
    HRB(are_same(cshLoader.get(), ctxLoader.get(), same));
    if (!same) {
        return false;
    }

    const void* cshKey = nullptr;
    UINT32 cshKeySize = 0;
    const void* ctxKey = nullptr;
    UINT32 ctxKeySize = 0;
    HRB(cshFontFile->GetReferenceKey(&cshKey, &cshKeySize));
    HRB(ctxFontFile->GetReferenceKey(&ctxKey, &ctxKeySize));
    if (cshKeySize != ctxKeySize || 0 != std::memcmp(cshKey, ctxKey, cshKeySize)) {
        return false;
    }

    SkTScopedComPtr<IDWriteLocalizedStrings> cshFamilyNames, cshFaceNames;
    if (cshFontFace3) {
        HRB(cshFontFace3->GetFamilyNames(&cshFamilyNames));
        HRB(cshFontFace3->GetFaceNames(&cshFaceNames));
    } else {
        HRB(cshFace->fDWriteFontFamily->GetFamilyNames(&cshFamilyNames));
        HRB(cshFace->fDWriteFont->GetFaceNames(&cshFaceNames));
    }
    UINT32 cshFamLen = 0, cshFaceLen = 0;
    HRB(cshFamilyNames->GetStringLength(0, &cshFamLen));
    HRB(cshFaceNames->GetStringLength(0, &cshFaceLen));

    SkTScopedComPtr<IDWriteLocalizedStrings> ctxFamilyNames, ctxFaceNames;
    if (ctxFontFace3) {
        HRB(ctxFontFace3->GetFamilyNames(&ctxFamilyNames));
        HRB(ctxFontFace3->GetFaceNames(&ctxFaceNames));
    } else {
        HRB(ctxFace->fDWriteFontFamily->GetFamilyNames(&ctxFamilyNames));
        HRB(ctxFace->fDWriteFont->GetFaceNames(&ctxFaceNames));
    }
    UINT32 ctxFamLen = 0, ctxFaceLen = 0;
    HRB(ctxFamilyNames->GetStringLength(0, &ctxFamLen));
    HRB(ctxFaceNames->GetStringLength(0, &ctxFaceLen));
    if (cshFamLen != ctxFamLen || cshFaceLen != ctxFaceLen) {
        return false;
    }

    SkSMallocWCHAR cshFam(cshFamLen + 1), cshFaceS(cshFaceLen + 1);
    HRB(cshFamilyNames->GetString(0, cshFam.get(), cshFamLen + 1));
    HRB(cshFaceNames->GetString(0, cshFaceS.get(), cshFaceLen + 1));

    SkSMallocWCHAR ctxFam(ctxFamLen + 1), ctxFaceS(ctxFaceLen + 1);
    HRB(ctxFamilyNames->GetString(0, ctxFam.get(), ctxFamLen + 1));
    HRB(ctxFaceNames->GetString(0, ctxFaceS.get(), ctxFaceLen + 1));

    return wcscmp(cshFam.get(), ctxFam.get()) == 0 && wcscmp(cshFaceS.get(), ctxFaceS.get()) == 0;
}

class SkFontMgr_DirectWrite;

class FontFallbackSource : public IDWriteTextAnalysisSource {
public:
    FontFallbackSource(const WCHAR* string,
                       UINT32 length,
                       const WCHAR* locale,
                       IDWriteNumberSubstitution* numberSubstitution)
        : fRefCount(1)
        , fString(string)
        , fLength(length)
        , fLocale(locale)
        , fNumberSubstitution(numberSubstitution) {}

    SK_STDMETHODIMP QueryInterface(IID const& riid, void** ppvObject) override {
        if (__uuidof(IUnknown) == riid || __uuidof(IDWriteTextAnalysisSource) == riid) {
            *ppvObject = this;
            this->AddRef();
            return S_OK;
        }
        *ppvObject = nullptr;
        return E_FAIL;
    }
    SK_STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&fRefCount); }
    SK_STDMETHODIMP_(ULONG) Release() override {
        ULONG newCount = InterlockedDecrement(&fRefCount);
        if (0 == newCount) {
            delete this;
        }
        return newCount;
    }
    SK_STDMETHODIMP GetTextAtPosition(UINT32 textPosition,
                                      WCHAR const** textString,
                                      UINT32* textLength) override {
        if (fLength <= textPosition) {
            *textString = nullptr;
            *textLength = 0;
            return S_OK;
        }
        *textString = fString + textPosition;
        *textLength = fLength - textPosition;
        return S_OK;
    }
    SK_STDMETHODIMP GetTextBeforePosition(UINT32 textPosition,
                                          WCHAR const** textString,
                                          UINT32* textLength) override {
        if (textPosition < 1 || fLength <= textPosition) {
            *textString = nullptr;
            *textLength = 0;
            return S_OK;
        }
        *textString = fString;
        *textLength = textPosition;
        return S_OK;
    }
    SK_STDMETHODIMP_(DWRITE_READING_DIRECTION) GetParagraphReadingDirection() override {
        return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT;
    }
    SK_STDMETHODIMP GetLocaleName(UINT32, UINT32*, WCHAR const** localeName) override {
        *localeName = fLocale;
        return S_OK;
    }
    SK_STDMETHODIMP GetNumberSubstitution(
            UINT32, UINT32*, IDWriteNumberSubstitution** numberSubstitution) override {
        *numberSubstitution = fNumberSubstitution;
        return S_OK;
    }

private:
    virtual ~FontFallbackSource() {}
    ULONG fRefCount;
    const WCHAR* fString;
    UINT32 fLength;
    const WCHAR* fLocale;
    raw_ptr<IDWriteNumberSubstitution> fNumberSubstitution;
};

class SkFontMgr_DirectWrite : public SkFontMgr {
public:
    SkFontMgr_DirectWrite(IDWriteFactory* factory,
                          IDWriteFontCollection* fontCollection,
                          IDWriteFontFallback* fallback,
                          const WCHAR* localeName,
                          int localeNameLength,
                          const WCHAR* defaultFamilyName,
                          int defaultFamilyNameLength)
        : fFactory(SkRefComPtr(factory))
        , fFontFallback(SkSafeRefComPtr(fallback))
        , fFontCollection(SkRefComPtr(fontCollection))
        , fLocaleName(localeNameLength)
        , fDefaultFamilyName(defaultFamilyNameLength) {
        std::memcpy(fLocaleName.get(), localeName, localeNameLength * sizeof(WCHAR));
        std::memcpy(fDefaultFamilyName.get(), defaultFamilyName, defaultFamilyNameLength * sizeof(WCHAR));
    }

protected:
    int onCountFamilies() const override { return fFontCollection->GetFontFamilyCount(); }

    void onGetFamilyName(int index, SkString* familyName) const override {
        SkTScopedComPtr<IDWriteFontFamily> fontFamily;
        HRVM(fFontCollection->GetFontFamily(index, &fontFamily), "Could not get requested family.");
        SkTScopedComPtr<IDWriteLocalizedStrings> familyNames;
        HRVM(fontFamily->GetFamilyNames(&familyNames), "Could not get family names.");
        sk_get_locale_string(familyNames.get(), fLocaleName.get(), familyName);
    }

    sk_sp<SkFontStyleSet> onCreateStyleSet(int index) const override;

    sk_sp<SkFontStyleSet> onMatchFamily(const char familyName[]) const override {
        if (!familyName) {
            return nullptr;
        }
        SkSMallocWCHAR dwFamilyName;
        HRN(sk_cstring_to_wchar(familyName, &dwFamilyName));
        UINT32 index = 0;
        BOOL exists = FALSE;
        HRNM(fFontCollection->FindFamilyName(dwFamilyName.get(), &index, &exists),
             "Failed while finding family by name.");
        if (!exists) {
            return nullptr;
        }
        return this->onCreateStyleSet(index);
    }

    sk_sp<SkTypeface> onMatchFamilyStyle(const char familyName[],
                                         const SkFontStyle& fontstyle) const override {
        sk_sp<SkFontStyleSet> sset(this->matchFamily(familyName));
        return sset->matchStyle(fontstyle);
    }

    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char familyName[],
                                                  const SkFontStyle& style,
                                                  const char* bcp47[],
                                                  int bcp47Count,
                                                  SkUnichar character) const override {
        DWriteStyle dwStyle(style);
        const WCHAR* dwFamilyName = nullptr;
        SkSMallocWCHAR dwFamilyNameLocal;
        if (familyName) {
            HRN(sk_cstring_to_wchar(familyName, &dwFamilyNameLocal));
            dwFamilyName = dwFamilyNameLocal;
        }
        const SkSMallocWCHAR* dwBcp47;
        SkSMallocWCHAR dwBcp47Local;
        if (bcp47Count < 1) {
            dwBcp47 = &fLocaleName;
        } else {
            HRN(sk_cstring_to_wchar(bcp47[bcp47Count - 1], &dwBcp47Local));
            dwBcp47 = &dwBcp47Local;
        }
        if (fFontFallback) {
            return this->fallback(dwFamilyName, dwStyle, *dwBcp47, character, kDefaultSimulations);
        }
        return this->layoutFallback(dwFamilyName, dwStyle, *dwBcp47, character, kDefaultSimulations);
    }

    sk_sp<SkTypeface> onMatch(const Request& request) const override {
        if (!request.familyName) {
            return nullptr;
        }
        SkTScopedComPtr<IDWriteFontCollection1> fontCollection1;
        fFontCollection->QueryInterface(&fontCollection1);
        if (!fontCollection1) {
            return this->SkFontMgr::onMatch(request);
        }
        SkTScopedComPtr<IDWriteFontSet> fontSet;
        fontCollection1->GetFontSet(&fontSet);
        if (!fontSet) {
            return this->SkFontMgr::onMatch(request);
        }
        SkTScopedComPtr<IDWriteFontSet4> fontSet4;
        fontSet->QueryInterface(&fontSet4);
        if (!fontSet4) {
            return this->SkFontMgr::onMatch(request);
        }

        SkSMallocWCHAR dwFamilyName;
        HRN(sk_cstring_to_wchar(request.familyName, &dwFamilyName));

        AutoSTMalloc<8, WinPortsAxisValue> inModel(request.model.size());
        AutoSTMalloc<8, WinPortsAxisValue> outModel(request.model.size());
        for (size_t i = 0; i < request.model.size(); ++i) {
            inModel[i] = {request.model[i].axis, request.model[i].value};
        }
        skia_rs_win_ports_dw_convert_request_model(
                inModel.get(), request.model.size(), outModel.get());

        AutoSTMalloc<8, DWRITE_FONT_AXIS_VALUE> dwModel(request.model.size());
        for (size_t i = 0; i < request.model.size(); ++i) {
            dwModel[i].axisTag = static_cast<DWRITE_FONT_AXIS_TAG>(outModel[i].tag);
            dwModel[i].value = outModel[i].value;
        }

        DWRITE_FONT_SIMULATIONS allowedSimulations = static_cast<DWRITE_FONT_SIMULATIONS>(
                skia_rs_win_ports_dw_allowed_sims(
                        opt_bool_to_i8(request.syntheticBold),
                        opt_bool_to_i8(request.syntheticOblique),
                        true));

        SkTScopedComPtr<IDWriteFontSet4> matches;
        HRNM(fontSet4->GetMatchingFonts(
                     dwFamilyName, dwModel.data(), request.model.size(), allowedSimulations, &matches),
             "Failed to match");
        if (!matches->GetFontCount()) {
            return nullptr;
        }
        SkTScopedComPtr<IDWriteFontFace5> fontFace5;
        HRNM(matches->CreateFontFace(0, &fontFace5), "Failed to create match");
        return this->makeTypefaceFromDWriteFontFace(fontFace5.get());
    }

    sk_sp<SkTypeface> onFallback(const Request& request) const override {
        const WCHAR* dwFamilyName = nullptr;
        SkSMallocWCHAR dwFamilyNameLocal;
        if (request.familyName) {
            HRN(sk_cstring_to_wchar(request.familyName, &dwFamilyNameLocal));
            dwFamilyName = dwFamilyNameLocal;
        }
        const SkSMallocWCHAR* dwBcp47;
        SkSMallocWCHAR dwBcp47Local;
        if (request.bcp47.empty()) {
            dwBcp47 = &fLocaleName;
        } else {
            HRN(sk_cstring_to_wchar(request.bcp47.back(), &dwBcp47Local));
            dwBcp47 = &dwBcp47Local;
        }

        DWRITE_FONT_SIMULATIONS allowedSimulations = static_cast<DWRITE_FONT_SIMULATIONS>(
                skia_rs_win_ports_dw_allowed_sims(
                        opt_bool_to_i8(request.syntheticBold),
                        opt_bool_to_i8(request.syntheticOblique),
                        true));

        if (fFontFallback) {
            SkTScopedComPtr<IDWriteFontFallback1> fontFallback1;
            fFontFallback->QueryInterface(&fontFallback1);
            if (fontFallback1) {
                AutoSTMalloc<8, WinPortsAxisValue> inModel(request.model.size());
                AutoSTMalloc<8, WinPortsAxisValue> outModel(request.model.size());
                for (size_t i = 0; i < request.model.size(); ++i) {
                    inModel[i] = {request.model[i].axis, request.model[i].value};
                }
                bool italicRequested = skia_rs_win_ports_dw_convert_request_model(
                        inModel.get(), request.model.size(), outModel.get());
                AutoSTMalloc<8, DWRITE_FONT_AXIS_VALUE> dwModel(request.model.size());
                for (size_t i = 0; i < request.model.size(); ++i) {
                    dwModel[i].axisTag = static_cast<DWRITE_FONT_AXIS_TAG>(outModel[i].tag);
                    dwModel[i].value = outModel[i].value;
                }
                return this->fallback1(fontFallback1.get(),
                                       dwFamilyName,
                                       SkSpan(dwModel.data(), request.model.size()),
                                       italicRequested,
                                       dwBcp47->get(),
                                       request.cmapEntries,
                                       allowedSimulations);
            }
        }

        DWriteStyle dwStyle(request.fontStyleFromModel());
        SkUnichar character = request.cmapEntries.empty() ? 0x20 : request.cmapEntries[0].character;
        if (fFontFallback) {
            return this->fallback(dwFamilyName, dwStyle, *dwBcp47, character, allowedSimulations);
        }
        return this->layoutFallback(dwFamilyName, dwStyle, *dwBcp47, character, allowedSimulations);
    }

    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                            int ttcIndex) const override {
        SkFontArguments args;
        args.setCollectionIndex(ttcIndex);
        return this->onMakeFromStreamArgs(std::move(stream), args);
    }

    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                           const SkFontArguments& args) const override {
        return DWriteFontTypeface::MakeFromStream(std::move(stream), args);
    }

    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return this->makeFromStream(std::make_unique<SkMemoryStream>(std::move(data)), ttcIndex);
    }

    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        return this->makeFromStream(SkStream::MakeFromFile(path), ttcIndex);
    }

    sk_sp<SkTypeface> onLegacyMakeTypeface(const char familyName[],
                                           SkFontStyle style) const override {
        SkTScopedComPtr<IDWriteFontFamily> fontFamily;
        DWriteStyle dwStyle(style);
        if (familyName) {
            SkSMallocWCHAR dwFamilyName;
            if (SUCCEEDED(sk_cstring_to_wchar(familyName, &dwFamilyName))) {
                this->getByFamilyName(dwFamilyName, &fontFamily);
                if (!fontFamily && fFontFallback) {
                    return this->fallback(
                            dwFamilyName, dwStyle, fLocaleName.get(), 32, kDefaultSimulations);
                }
            }
        }
        if (!fontFamily) {
            if (fFontFallback) {
                return this->fallback(nullptr, dwStyle, fLocaleName.get(), 32, kDefaultSimulations);
            }
            HRNM(this->getByFamilyName(fDefaultFamilyName, &fontFamily),
                 "Could not create DWrite font family from LOGFONT.");
        }
        if (!fontFamily) {
            HRNM(fFontCollection->GetFontFamily(0, &fontFamily),
                 "Could not get default-default font family.");
        }
        SkTScopedComPtr<IDWriteFont> font;
        HRNM(FirstMatchingFontWithoutSimulations(fontFamily, dwStyle, font),
             "No font found from family.");
        SkTScopedComPtr<IDWriteFontFace> fontFace;
        HRNM(font->CreateFontFace(&fontFace), "Could not create font face.");
        return this->makeTypefaceFromDWriteFont(fontFace.get(), font.get(), fontFamily.get());
    }

private:
    HRESULT getByFamilyName(const WCHAR wideFamilyName[], IDWriteFontFamily** fontFamily) const {
        UINT32 index = 0;
        BOOL exists = FALSE;
        HR(fFontCollection->FindFamilyName(wideFamilyName, &index, &exists));
        if (exists) {
            HR(fFontCollection->GetFontFamily(index, fontFamily));
        }
        return S_OK;
    }

    sk_sp<SkTypeface> fallback1(IDWriteFontFallback1* fontFallback1,
                                const WCHAR* dwFamilyName,
                                SkSpan<const DWRITE_FONT_AXIS_VALUE> model,
                                bool italicRequested,
                                const WCHAR* dwBcp47,
                                SkSpan<const SkFontMgr::Request::CMapEntry> cmapEntries,
                                DWRITE_FONT_SIMULATIONS allowedSimulations) const {
        AutoSTMalloc<8, uint32_t> chars(cmapEntries.size());
        AutoSTMalloc<8, uint32_t> vars(cmapEntries.size());
        for (size_t i = 0; i < cmapEntries.size(); ++i) {
            chars[i] = static_cast<uint32_t>(cmapEntries[i].character);
            vars[i] = static_cast<uint32_t>(cmapEntries[i].variation);
        }
        WinPortsU16Buf strBuf{nullptr, 0, 0};
        skia_rs_win_ports_cmap_entries_to_utf16(
                chars.get(), vars.get(), cmapEntries.size(), &strBuf);
        SK_AT_SCOPE_EXIT(skia_rs_win_ports_free_u16_buf(strBuf));

        UINT32 strLen = SkTo<UINT32>(strBuf.len);
        SkTScopedComPtr<IDWriteNumberSubstitution> numberSubstitution;
        HRNM(fFactory->CreateNumberSubstitution(
                     DWRITE_NUMBER_SUBSTITUTION_METHOD_NONE, dwBcp47, TRUE, &numberSubstitution),
             "Could not create number substitution.");
        SkTScopedComPtr<FontFallbackSource> fontFallbackSource(new FontFallbackSource(
                reinterpret_cast<const WCHAR*>(strBuf.ptr), strLen, dwBcp47, numberSubstitution.get()));

        UINT32 mappedLength = 0;
        SkTScopedComPtr<IDWriteFontFace5> fontFace5;
        FLOAT scale = 0.0f;
        HRNM(fontFallback1->MapCharacters(fontFallbackSource.get(),
                                          0,
                                          strLen,
                                          fFontCollection.get(),
                                          dwFamilyName,
                                          model.data(),
                                          model.size(),
                                          &mappedLength,
                                          &scale,
                                          &fontFace5),
             "Could not map characters");
        if (!fontFace5) {
            return nullptr;
        }

        uint32_t finalSims = 0;
        bool recreate = skia_rs_win_ports_dw_fallback1_sims(
                static_cast<uint32_t>(fontFace5->GetSimulations()),
                static_cast<uint32_t>(allowedSimulations),
                static_cast<int32_t>(fontFace5->GetStyle()),
                italicRequested,
                &finalSims);
        if (!recreate) {
            return this->makeTypefaceFromDWriteFontFace(fontFace5.get());
        }

        SkTScopedComPtr<IDWriteFontFaceReference> fontFaceReference;
        fontFace5->GetFontFaceReference(&fontFaceReference);
        if (!fontFaceReference) {
            return this->makeTypefaceFromDWriteFontFace(fontFace5.get());
        }
        SkTScopedComPtr<IDWriteFontFace3> fontFace3;
        fontFaceReference->CreateFontFaceWithSimulations(
                static_cast<DWRITE_FONT_SIMULATIONS>(finalSims), &fontFace3);
        if (!fontFace3) {
            return this->makeTypefaceFromDWriteFontFace(fontFace5.get());
        }
        return this->makeTypefaceFromDWriteFontFace(fontFace3.get());
    }

    sk_sp<SkTypeface> fallback(const WCHAR* dwFamilyName,
                               DWriteStyle dwStyle,
                               const WCHAR* dwBcp47,
                               UINT32 character,
                               DWRITE_FONT_SIMULATIONS allowedSimulations) const {
        if (!fFontFallback) {
            return nullptr;
        }
        WCHAR str[16];
        UINT32 strLen = SkTo<UINT32>(SkUTF::ToUTF16(character, reinterpret_cast<uint16_t*>(str)));

        SkTScopedComPtr<IDWriteNumberSubstitution> numberSubstitution;
        HRNM(fFactory->CreateNumberSubstitution(
                     DWRITE_NUMBER_SUBSTITUTION_METHOD_NONE, dwBcp47, TRUE, &numberSubstitution),
             "Could not create number substitution.");
        SkTScopedComPtr<FontFallbackSource> fontFallbackSource(
                new FontFallbackSource(str, strLen, dwBcp47, numberSubstitution.get()));

        UINT32 mappedLength = 0;
        SkTScopedComPtr<IDWriteFont> font;
        FLOAT scale = 0.0f;

        for (;;) {
            font.reset();
            HRNM(fFontFallback->MapCharacters(fontFallbackSource.get(),
                                              0,
                                              strLen,
                                              fFontCollection.get(),
                                              dwFamilyName,
                                              dwStyle.fWeight,
                                              dwStyle.fSlant,
                                              dwStyle.fWidth,
                                              &mappedLength,
                                              &font,
                                              &scale),
                 "Could not map characters");
            if (!font) {
                return nullptr;
            }
            int32_t nextW = dwStyle.fWeight;
            int32_t nextS = dwStyle.fSlant;
            if (!skia_rs_win_ports_dw_next_retry_style(
                        dwStyle.fWeight,
                        dwStyle.fSlant,
                        static_cast<uint32_t>(font->GetSimulations()),
                        static_cast<uint32_t>(allowedSimulations),
                        false,
                        &nextW,
                        &nextS)) {
                break;
            }
            dwStyle.fWeight = static_cast<DWRITE_FONT_WEIGHT>(nextW);
            dwStyle.fSlant = static_cast<DWRITE_FONT_STYLE>(nextS);
        }

        SkTScopedComPtr<IDWriteFontFace> fontFace;
        HRNM(font->CreateFontFace(&fontFace), "Could not get font face from font.");
        SkTScopedComPtr<IDWriteFontFamily> fontFamily;
        HRNM(font->GetFontFamily(&fontFamily), "Could not get family from font.");
        return this->makeTypefaceFromDWriteFont(fontFace.get(), font.get(), fontFamily.get());
    }

    sk_sp<SkTypeface> layoutFallback(const WCHAR* dwFamilyName,
                                     DWriteStyle dwStyle,
                                     const WCHAR* dwBcp47,
                                     UINT32 character,
                                     DWRITE_FONT_SIMULATIONS allowedSimulations) const;

    static constexpr DWRITE_FONT_SIMULATIONS kDefaultSimulations =
            DWRITE_FONT_SIMULATIONS_BOLD | DWRITE_FONT_SIMULATIONS_OBLIQUE;

    sk_sp<SkTypeface> makeTypefaceFromDWriteFont(IDWriteFontFace* fontFace,
                                                 IDWriteFont* font,
                                                 IDWriteFontFamily* fontFamily) const {
        SkAutoMutexExclusive ama(fTFCacheMutex);
        ProtoDWriteTypeface spec{fontFace, font, fontFamily};
        sk_sp<SkTypeface> face = fTFCache.findByProcAndRef(FindByDWriteFont, &spec);
        if (!face) {
            face = DWriteFontTypeface::Make(
                    fFactory.get(), fontFace, font, fontFamily, nullptr,
                    SkFontArguments::Palette{0, nullptr, 0});
            if (face) {
                fTFCache.add(face);
            }
        }
        return face;
    }

    sk_sp<SkTypeface> makeTypefaceFromDWriteFontFace(IDWriteFontFace3* fontFace) const {
        return this->makeTypefaceFromDWriteFont(fontFace, nullptr, nullptr);
    }

    SkTScopedComPtr<IDWriteFactory> fFactory;
    SkTScopedComPtr<IDWriteFontFallback> fFontFallback;
    SkTScopedComPtr<IDWriteFontCollection> fFontCollection;
    SkSMallocWCHAR fLocaleName;
    SkSMallocWCHAR fDefaultFamilyName;
    mutable SkMutex fTFCacheMutex;
    mutable SkTypefaceCache fTFCache;

    friend class SkFontStyleSet_DirectWrite;
    friend class FontFallbackRenderer;
};

class FontFallbackRenderer : public IDWriteTextRenderer {
public:
    FontFallbackRenderer(const SkFontMgr_DirectWrite* outer, UINT32 character)
        : fRefCount(1), fOuter(SkSafeRef(outer)), fCharacter(character) {}

    SK_STDMETHODIMP QueryInterface(IID const& riid, void** ppvObject) override {
        if (__uuidof(IUnknown) == riid ||
            __uuidof(IDWritePixelSnapping) == riid ||
            __uuidof(IDWriteTextRenderer) == riid) {
            *ppvObject = this;
            this->AddRef();
            return S_OK;
        }
        *ppvObject = nullptr;
        return E_FAIL;
    }
    SK_STDMETHODIMP_(ULONG) AddRef() override { return InterlockedIncrement(&fRefCount); }
    SK_STDMETHODIMP_(ULONG) Release() override {
        ULONG newCount = InterlockedDecrement(&fRefCount);
        if (0 == newCount) {
            delete this;
        }
        return newCount;
    }
    SK_STDMETHODIMP DrawGlyphRun(void*,
                                 FLOAT,
                                 FLOAT,
                                 DWRITE_MEASURING_MODE,
                                 DWRITE_GLYPH_RUN const* glyphRun,
                                 DWRITE_GLYPH_RUN_DESCRIPTION const*,
                                 IUnknown*) override {
        if (!glyphRun->fontFace) {
            HRM(E_INVALIDARG, "Glyph run without font face.");
        }
        SkTScopedComPtr<IDWriteFont> font;
        HRM(fOuter->fFontCollection->GetFontFromFontFace(glyphRun->fontFace, &font),
            "Could not get font from font face.");
        BOOL exists = FALSE;
        HRM(font->HasCharacter(fCharacter, &exists), "Could not find character.");
        if (exists) {
            SkTScopedComPtr<IDWriteFontFamily> fontFamily;
            HRM(font->GetFontFamily(&fontFamily), "Could not get family.");
            fResolvedTypeface =
                    fOuter->makeTypefaceFromDWriteFont(glyphRun->fontFace, font.get(), fontFamily.get());
            fSimulations = font->GetSimulations();
        }
        return S_OK;
    }
    SK_STDMETHODIMP DrawUnderline(void*, FLOAT, FLOAT, DWRITE_UNDERLINE const*, IUnknown*) override {
        return E_NOTIMPL;
    }
    SK_STDMETHODIMP DrawStrikethrough(void*, FLOAT, FLOAT, DWRITE_STRIKETHROUGH const*, IUnknown*) override {
        return E_NOTIMPL;
    }
    SK_STDMETHODIMP DrawInlineObject(void*, FLOAT, FLOAT, IDWriteInlineObject*, BOOL, BOOL, IUnknown*) override {
        return E_NOTIMPL;
    }
    SK_STDMETHODIMP IsPixelSnappingDisabled(void*, BOOL* isDisabled) override {
        *isDisabled = FALSE;
        return S_OK;
    }
    SK_STDMETHODIMP GetCurrentTransform(void*, DWRITE_MATRIX* transform) override {
        *transform = {1.0f, 0.0f, 0.0f, 1.0f, 0.0f, 0.0f};
        return S_OK;
    }
    SK_STDMETHODIMP GetPixelsPerDip(void*, FLOAT* pixelsPerDip) override {
        *pixelsPerDip = 1.0f;
        return S_OK;
    }
    sk_sp<SkTypeface> ConsumeFallbackTypeface() { return std::move(fResolvedTypeface); }
    DWRITE_FONT_SIMULATIONS FallbackTypefaceSimulations() const { return fSimulations; }

private:
    virtual ~FontFallbackRenderer() {}
    ULONG fRefCount;
    sk_sp<const SkFontMgr_DirectWrite> fOuter;
    UINT32 fCharacter;
    sk_sp<SkTypeface> fResolvedTypeface;
    DWRITE_FONT_SIMULATIONS fSimulations{DWRITE_FONT_SIMULATIONS_NONE};
};

sk_sp<SkTypeface> SkFontMgr_DirectWrite::layoutFallback(
        const WCHAR* dwFamilyName,
        DWriteStyle dwStyle,
        const WCHAR* dwBcp47,
        UINT32 character,
        DWRITE_FONT_SIMULATIONS allowedSimulations) const {
    WCHAR str[16];
    UINT32 strLen = SkTo<UINT32>(SkUTF::ToUTF16(character, reinterpret_cast<uint16_t*>(str)));
    sk_sp<SkTypeface> returnTypeface(nullptr);
    for (;;) {
        SkTScopedComPtr<IDWriteTextFormat> fallbackFormat;
        HRNM(fFactory->CreateTextFormat(dwFamilyName ? dwFamilyName : L"",
                                        fFontCollection.get(),
                                        dwStyle.fWeight,
                                        dwStyle.fSlant,
                                        dwStyle.fWidth,
                                        72.0f,
                                        dwBcp47,
                                        &fallbackFormat),
             "Could not create text format.");
        SkTScopedComPtr<IDWriteTextLayout> fallbackLayout;
        HRNM(fFactory->CreateTextLayout(
                     str, strLen, fallbackFormat.get(), 200.0f, 200.0f, &fallbackLayout),
             "Could not create text layout.");
        SkTScopedComPtr<FontFallbackRenderer> renderer(new FontFallbackRenderer(this, character));
        HRNM(fallbackLayout->SetFontCollection(fFontCollection.get(), {0, strLen}),
             "Could not set layout font collection.");
        HRNM(fallbackLayout->Draw(nullptr, renderer.get(), 50.0f, 50.0f),
             "Could not draw layout with renderer.");

        DWRITE_FONT_SIMULATIONS sims = renderer->FallbackTypefaceSimulations();
        if (skia_rs_win_ports_dw_has_only_allowed_sims(
                    static_cast<uint32_t>(sims), static_cast<uint32_t>(allowedSimulations)) ||
            (dwStyle.fWeight == DWRITE_FONT_WEIGHT_REGULAR &&
             dwStyle.fSlant == DWRITE_FONT_STYLE_NORMAL)) {
            returnTypeface = renderer->ConsumeFallbackTypeface();
            break;
        }
        if (dwStyle.fWeight != DWRITE_FONT_WEIGHT_REGULAR) {
            dwStyle.fWeight = DWRITE_FONT_WEIGHT_REGULAR;
            continue;
        }
        if (dwStyle.fSlant != DWRITE_FONT_STYLE_NORMAL) {
            dwStyle.fSlant = DWRITE_FONT_STYLE_NORMAL;
            continue;
        }
        returnTypeface = renderer->ConsumeFallbackTypeface();
        break;
    }
    return returnTypeface;
}

class SkFontStyleSet_DirectWrite : public SkFontStyleSet {
public:
    SkFontStyleSet_DirectWrite(const SkFontMgr_DirectWrite* fontMgr,
                               IDWriteFontFamily* fontFamily)
        : fFontMgr(SkRef(fontMgr)), fFontFamily(SkRefComPtr(fontFamily)) {}

    int count() override { return fFontFamily->GetFontCount(); }

    void getStyle(int index, SkFontStyle* fs, SkString* styleName) override {
        SkTScopedComPtr<IDWriteFont> font;
        HRVM(fFontFamily->GetFont(index, &font), "Could not get font.");
        if (fs) {
            SkTScopedComPtr<IDWriteFontFace> face;
            HRVM(font->CreateFontFace(&face), "Could not get face.");
            *fs = DWriteFontTypeface::GetStyle(font.get(), face.get());
        }
        if (styleName) {
            SkTScopedComPtr<IDWriteLocalizedStrings> faceNames;
            if (SUCCEEDED(font->GetFaceNames(&faceNames))) {
                sk_get_locale_string(faceNames.get(), fFontMgr->fLocaleName.get(), styleName);
            }
        }
    }

    sk_sp<SkTypeface> createTypeface(int index) override {
        SkTScopedComPtr<IDWriteFont> font;
        HRNM(fFontFamily->GetFont(index, &font), "Could not get font.");
        SkTScopedComPtr<IDWriteFontFace> fontFace;
        HRNM(font->CreateFontFace(&fontFace), "Could not create font face.");
        return fFontMgr->makeTypefaceFromDWriteFont(fontFace.get(), font.get(), fFontFamily.get());
    }

    sk_sp<SkTypeface> matchStyle(const SkFontStyle& pattern) override {
        SkTScopedComPtr<IDWriteFont> font;
        DWriteStyle dwStyle(pattern);
        HRNM(FirstMatchingFontWithoutSimulations(fFontFamily, dwStyle, font),
             "No font found from family.");
        SkTScopedComPtr<IDWriteFontFace> fontFace;
        HRNM(font->CreateFontFace(&fontFace), "Could not create font face.");
        return fFontMgr->makeTypefaceFromDWriteFont(fontFace.get(), font.get(), fFontFamily.get());
    }

private:
    sk_sp<const SkFontMgr_DirectWrite> fFontMgr;
    SkTScopedComPtr<IDWriteFontFamily> fFontFamily;
};

sk_sp<SkFontStyleSet> SkFontMgr_DirectWrite::onCreateStyleSet(int index) const {
    SkTScopedComPtr<IDWriteFontFamily> fontFamily;
    HRNM(fFontCollection->GetFontFamily(index, &fontFamily), "Could not get requested family.");
    return sk_sp<SkFontStyleSet>(new SkFontStyleSet_DirectWrite(this, fontFamily.get()));
}

}  // namespace

sk_sp<SkFontMgr> SkFontMgr_New_DirectWrite(IDWriteFactory* factory,
                                           IDWriteFontCollection* collection) {
    return SkFontMgr_New_DirectWrite(factory, collection, nullptr);
}

sk_sp<SkFontMgr> SkFontMgr_New_DirectWrite(IDWriteFactory* factory,
                                           IDWriteFontCollection* collection,
                                           IDWriteFontFallback* fallback) {
    if (nullptr == factory) {
        factory = sk_get_dwrite_factory();
        if (nullptr == factory) {
            return nullptr;
        }
    }

    SkTScopedComPtr<IDWriteFontCollection> systemFontCollection;
    if (nullptr == collection) {
        HRNM(factory->GetSystemFontCollection(&systemFontCollection, FALSE),
             "Could not get system font collection.");
        collection = systemFontCollection.get();
    }

    SkTScopedComPtr<IDWriteFontFallback> systemFontFallback;
    if (nullptr == fallback) {
        SkTScopedComPtr<IDWriteFactory2> factory2;
        if (!SUCCEEDED(factory->QueryInterface(&factory2))) {
            SkASSERT_RELEASE(nullptr == factory2.get());
        } else {
            HRNM(factory2->GetSystemFontFallback(&systemFontFallback),
                 "Could not get system fallback.");
            fallback = systemFontFallback.get();
        }
    }

    const WCHAR* defaultFamilyName = L"";
    int defaultFamilyNameLen = 1;
#ifndef SK_WINUWP
    NONCLIENTMETRICSW metrics;
    metrics.cbSize = sizeof(metrics);
    if (nullptr == fallback) {
        if (SystemParametersInfoW(SPI_GETNONCLIENTMETRICS, sizeof(metrics), &metrics, 0)) {
            defaultFamilyName = metrics.lfMessageFont.lfFaceName;
            defaultFamilyNameLen = LF_FACESIZE;
        }
    }
#endif

    WCHAR localeNameStorage[LOCALE_NAME_MAX_LENGTH];
    const WCHAR* localeName = L"";
    int localeNameLen = 1;

    SkGetUserDefaultLocaleNameProc getUserDefaultLocaleNameProc = nullptr;
    HRESULT hr = SkGetGetUserDefaultLocaleNameProc(&getUserDefaultLocaleNameProc);
    if (nullptr == getUserDefaultLocaleNameProc) {
        SK_TRACEHR(hr, "Could not get GetUserDefaultLocaleName.");
    } else {
        int size = getUserDefaultLocaleNameProc(localeNameStorage, LOCALE_NAME_MAX_LENGTH);
        if (size) {
            localeName = localeNameStorage;
            localeNameLen = size;
        }
    }

    return sk_make_sp<SkFontMgr_DirectWrite>(factory,
                                             collection,
                                             fallback,
                                             localeName,
                                             localeNameLen,
                                             defaultFamilyName,
                                             defaultFamilyNameLen);
}

#endif  // defined(SK_BUILD_FOR_WIN)
