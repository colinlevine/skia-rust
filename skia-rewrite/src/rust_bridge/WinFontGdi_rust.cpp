/*
 * Safe Rust thin bridge for Phase 6B.3 (`skia-rs-win-ports`):
 *   - src/ports/SkFontHost_win.cpp
 */

#include "include/core/SkTypes.h"
#if defined(SK_BUILD_FOR_WIN)

#include "include/core/SkData.h"
#include "include/core/SkDataTable.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/ports/SkTypeface_win.h"
#include "include/private/SkMacros.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDescriptor.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkLeanWindows.h"
#include "src/core/SkMaskGamma.h"
#include "src/core/SkStrikeCache.h"
#include "src/core/SkTypefaceCache.h"
#include "src/core/SkUTF.h"
#include "src/rust_bridge/gen/skia_rs_win_ports.h"
#include "src/sfnt/SkOTTable_OS_2.h"
#include "src/sfnt/SkOTTable_maxp.h"
#include "src/sfnt/SkOTTable_name.h"
#include "src/sfnt/SkOTUtils.h"
#include "src/sfnt/SkSFNTHeader.h"
#include "src/utils/SkMatrix22.h"
#include "src/utils/win/SkHRESULT.h"

#include <algorithm>
#include <cstring>
#include <objbase.h>
#include <tchar.h>
#include <usp10.h>

using namespace skia_private;

static void (*gEnsureLOGFONTAccessibleProc)(const LOGFONT&);

void SkTypeface_SetEnsureLOGFONTAccessibleProc(void (*proc)(const LOGFONT&)) {
    gEnsureLOGFONTAccessibleProc = proc;
}

sk_sp<SkTypeface> SkCreateFontMemResourceTypefaceFromLOGFONT(const LOGFONT& origLF,
                                                             HANDLE fontMemResource);

namespace {

static void call_ensure_accessible(const LOGFONT& lf) {
    if (gEnsureLOGFONTAccessibleProc) {
        gEnsureLOGFONTAccessibleProc(lf);
    }
}

static bool isLCD(const SkScalerContextRec& rec) {
    return SkMask::kLCD16_Format == rec.fMaskFormat;
}

static bool isAxisAligned(const SkScalerContextRec& rec) {
    return skia_rs_win_ports_gdi_is_axis_aligned(
            rec.fPreSkewX,
            rec.fPost2x2[0][0],
            rec.fPost2x2[0][1],
            rec.fPost2x2[1][0],
            rec.fPost2x2[1][1]);
}

static bool needToRenderWithSkia(const SkScalerContextRec& rec) {
#ifdef SK_ENFORCE_ROTATED_TEXT_AA_ON_WINDOWS
    constexpr bool kEnforceRotatedAA = true;
#else
    constexpr bool kEnforceRotatedAA = false;
#endif
    return skia_rs_win_ports_gdi_need_skia_render(
            static_cast<uint8_t>(rec.getHinting()),
            static_cast<uint8_t>(rec.fMaskFormat),
            isAxisAligned(rec),
            kEnforceRotatedAA);
}

static void tchar_to_skstring(const TCHAR t[], SkString* s) {
#ifdef UNICODE
    WinPortsBytes utf8{nullptr, 0, 0};
    skia_rs_win_ports_utf16_to_utf8(reinterpret_cast<const uint16_t*>(t), -1, &utf8);
    if (utf8.ptr && utf8.len > 0) {
        s->set(reinterpret_cast<const char*>(utf8.ptr), utf8.len);
    } else {
        s->reset();
    }
    skia_rs_win_ports_free_bytes(utf8);
#else
    s->set(t);
#endif
}

static void dcfontname_to_skstring(HDC deviceContext, const LOGFONT& lf, SkString* familyName) {
    int fontNameLen;
    if (0 == (fontNameLen = GetTextFace(deviceContext, 0, nullptr))) {
        call_ensure_accessible(lf);
        if (0 == (fontNameLen = GetTextFace(deviceContext, 0, nullptr))) {
            fontNameLen = 0;
        }
    }

    AutoSTArray<LF_FULLFACESIZE, TCHAR> fontName(fontNameLen + 1);
    if (0 == GetTextFace(deviceContext, fontNameLen, fontName.get())) {
        call_ensure_accessible(lf);
        if (0 == GetTextFace(deviceContext, fontNameLen, fontName.get())) {
            fontName[0] = 0;
        }
    }
    fontName[fontNameLen] = 0;

    tchar_to_skstring(fontName.get(), familyName);
}

static void make_canonical(LOGFONT* lf) {
    lf->lfHeight = -64;
    lf->lfWidth = 0;
    lf->lfQuality = CLEARTYPE_QUALITY;
    lf->lfCharSet = DEFAULT_CHARSET;
}

static SkFontStyle get_style(const LOGFONT& lf) {
    WinPortsFontStyleOut s =
            skia_rs_win_ports_gdi_style_from_logfont(lf.lfWeight, lf.lfItalic != 0);
    return SkFontStyle(s.weight, s.width, static_cast<SkFontStyle::Slant>(s.slant));
}

static inline FIXED SkFixedToFIXED(SkFixed x) { return *reinterpret_cast<FIXED*>(&x); }
static inline SkFixed SkFIXEDToFixed(FIXED x) { return *reinterpret_cast<SkFixed*>(&x); }
static inline FIXED SkScalarToFIXED(SkScalar x) { return SkFixedToFIXED(SkScalarToFixed(x)); }
static inline SkScalar SkFIXEDToScalar(FIXED x) { return SkFixedToScalar(SkFIXEDToFixed(x)); }
static inline FIXED SkFloatToFIXED(float x) { return SkFixedToFIXED(SkFloatToFixed(x)); }
static inline float SkFIXEDToFloat(FIXED x) { return SkFixedToFloat(SkFIXEDToFixed(x)); }

static void apply_path_cmds(SkPathBuilder* builder, const WinPortsPathCmdBuf& cmds) {
    if (!cmds.ptr || cmds.len == 0) {
        return;
    }
    for (size_t i = 0; i < cmds.len; ++i) {
        const WinPortsPathCmd& c = cmds.ptr[i];
        switch (c.verb) {
            case 0: builder->moveTo(c.x0, c.y0); break;
            case 1: builder->lineTo(c.x0, c.y0); break;
            case 2: builder->quadTo(c.x0, c.y0, c.x1, c.y1); break;
            case 3: builder->cubicTo(c.x0, c.y0, c.x1, c.y1, c.x2, c.y2); break;
            case 4: builder->close(); break;
            default: break;
        }
    }
}

static unsigned calculateGlyphCount(HDC hdc, const LOGFONT& lf) {
    TEXTMETRIC textMetric;
    if (0 == GetTextMetrics(hdc, &textMetric)) {
        textMetric.tmPitchAndFamily = TMPF_VECTOR;
        call_ensure_accessible(lf);
        GetTextMetrics(hdc, &textMetric);
    }

    if (!(textMetric.tmPitchAndFamily & TMPF_VECTOR)) {
        return textMetric.tmLastChar;
    }

    uint16_t glyphs = 0;
    if (GDI_ERROR != GetFontData(hdc, SkOTTableMaximumProfile::TAG, 4, &glyphs, sizeof(glyphs))) {
        return SkEndian_SwapBE16(glyphs);
    }

    static const MAT2 mat2 = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
    int32_t max = UINT16_MAX + 1;
    int32_t min = 0;
    GLYPHMETRICS gm;
    while (min < max) {
        int32_t mid = min + ((max - min) / 2);
        if (GetGlyphOutlineW(hdc, mid, GGO_METRICS | GGO_GLYPH_INDEX, &gm, 0, nullptr, &mat2) ==
            GDI_ERROR) {
            max = mid;
        } else {
            min = mid + 1;
        }
    }
    SkASSERT(min == max);
    return min;
}

static unsigned calculateUPEM(HDC hdc, const LOGFONT& lf) {
    TEXTMETRIC textMetric;
    if (0 == GetTextMetrics(hdc, &textMetric)) {
        textMetric.tmPitchAndFamily = TMPF_VECTOR;
        call_ensure_accessible(lf);
        GetTextMetrics(hdc, &textMetric);
    }

    if (!(textMetric.tmPitchAndFamily & TMPF_VECTOR)) {
        return textMetric.tmMaxCharWidth;
    }

    OUTLINETEXTMETRIC otm;
    unsigned int otmRet = GetOutlineTextMetrics(hdc, sizeof(otm), &otm);
    if (0 == otmRet) {
        call_ensure_accessible(lf);
        otmRet = GetOutlineTextMetrics(hdc, sizeof(otm), &otm);
    }

    return (0 == otmRet) ? 0 : otm.otmEMSquare;
}

class [[nodiscard]] SkAutoHDC {
public:
    explicit SkAutoHDC(const LOGFONT& lf)
        : fHdc(::CreateCompatibleDC(nullptr))
        , fFont(::CreateFontIndirect(&lf))
        , fSavefont(static_cast<HFONT>(::SelectObject(fHdc, fFont))) {}
    ~SkAutoHDC() {
        if (fHdc) {
            ::SelectObject(fHdc, fSavefont);
            ::DeleteDC(fHdc);
        }
        if (fFont) {
            ::DeleteObject(fFont);
        }
    }
    operator HDC() { return fHdc; }

private:
    HDC fHdc;
    HFONT fFont;
    HFONT fSavefont;
};

static const uint8_t* getInverseGammaTableGDI() {
    static SkOnce once;
    static uint8_t gTableGdi[256];
    once([] { skia_rs_win_ports_gdi_build_gamma_table(2.3f, gTableGdi); });
    return gTableGdi;
}

static const uint8_t* getInverseGammaTableClearType() {
    static SkOnce once;
    static uint8_t gTableClearType[256];
    once([] {
        UINT level = 0;
        if (!SystemParametersInfo(SPI_GETFONTSMOOTHINGCONTRAST, 0, &level, 0)) {
            level = 0;
        }
        skia_rs_win_ports_gdi_build_cleartype_table(level, gTableClearType);
    });
    return gTableClearType;
}

static void logfont_for_name(const char* familyName, LOGFONT* lf) {
    sk_bzero(lf, sizeof(LOGFONT));
#ifdef UNICODE
    WinPortsU16Buf u16{nullptr, 0, 0};
    if (skia_rs_win_ports_utf8_to_utf16_nul(familyName ? familyName : "", &u16) && u16.ptr) {
        size_t copyLen = std::min<size_t>(u16.len > 0 ? u16.len - 1 : 0, LF_FACESIZE - 1);
        std::memcpy(lf->lfFaceName, u16.ptr, copyLen * sizeof(WCHAR));
        lf->lfFaceName[copyLen] = L'\0';
    }
    skia_rs_win_ports_free_u16_buf(u16);
#else
    ::strncpy(lf->lfFaceName, familyName ? familyName : "", LF_FACESIZE - 1);
    lf->lfFaceName[LF_FACESIZE - 1] = '\0';
#endif
}

struct MyBitmapInfo : public BITMAPINFO {
    RGBQUAD fMoreSpaceForColors[1];
};

class HDCOffscreen {
public:
    HDCOffscreen() = default;
    ~HDCOffscreen() {
        if (fDC) {
            ::SelectObject(fDC, fSavefont);
            ::DeleteDC(fDC);
        }
        if (fBM) {
            DeleteObject(fBM);
        }
    }

    void init(HFONT font, const XFORM& xform) {
        fFont = font;
        fXform = xform;
    }

    void* draw(const SkGlyph& glyph, bool isBW, size_t* srcRBPtr) {
        if (nullptr == fDC) {
            fDC = CreateCompatibleDC(0);
            if (nullptr == fDC) {
                return nullptr;
            }
            SetGraphicsMode(fDC, GM_ADVANCED);
            SetBkMode(fDC, TRANSPARENT);
            SetTextAlign(fDC, TA_LEFT | TA_BASELINE);
            fSavefont = static_cast<HFONT>(SelectObject(fDC, fFont));
            SetTextColor(fDC, 0x00FFFFFF);
        }

        if (fBM && (fIsBW != isBW || fWidth < glyph.width() || fHeight < glyph.height())) {
            DeleteObject(fBM);
            fBM = nullptr;
        }
        fIsBW = isBW;
        fWidth = std::max(fWidth, glyph.width());
        fHeight = std::max(fHeight, glyph.height());

        int biWidth = isBW ? skia_rs_win_ports_gdi_align_to_32(fWidth) : fWidth;

        if (nullptr == fBM) {
            MyBitmapInfo info;
            sk_bzero(&info, sizeof(info));
            if (isBW) {
                info.bmiColors[0] = RGBQUAD{0, 0, 0, 0};
                info.bmiColors[1] = RGBQUAD{0xFF, 0xFF, 0xFF, 0};
            }
            info.bmiHeader.biSize = sizeof(info.bmiHeader);
            info.bmiHeader.biWidth = biWidth;
            info.bmiHeader.biHeight = fHeight;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = isBW ? 1 : 32;
            info.bmiHeader.biCompression = BI_RGB;
            if (isBW) {
                info.bmiHeader.biClrUsed = 2;
            }
            fBM = CreateDIBSection(fDC, &info, DIB_RGB_COLORS, &fBits, 0, 0);
            if (nullptr == fBM) {
                return nullptr;
            }
            SelectObject(fDC, fBM);
        }

        size_t srcRB = isBW ? (biWidth >> 3) : (fWidth << 2);
        std::memset(fBits, 0, fHeight * srcRB);

        XFORM xform = fXform;
        xform.eDx = static_cast<float>(-glyph.left());
        xform.eDy = static_cast<float>(-glyph.top());
        SetWorldTransform(fDC, &xform);

        uint16_t glyphID = glyph.getGlyphID();
        BOOL ret = ExtTextOutW(fDC,
                               0,
                               0,
                               ETO_GLYPH_INDEX,
                               nullptr,
                               reinterpret_cast<LPCWSTR>(&glyphID),
                               1,
                               nullptr);
        GdiFlush();
        if (0 == ret) {
            return nullptr;
        }
        *srcRBPtr = srcRB;
        return static_cast<char*>(fBits) + (fHeight - glyph.height()) * srcRB;
    }

private:
    HDC fDC{nullptr};
    HFONT fSavefont{nullptr};
    HBITMAP fBM{nullptr};
    HFONT fFont{nullptr};
    XFORM fXform{1, 0, 0, 1, 0, 0};
    void* fBits{nullptr};
    int fWidth{0};
    int fHeight{0};
    bool fIsBW{false};
};

class LogFontTypeface : public SkTypeface {
public:
    LogFontTypeface(const SkFontStyle& style, const LOGFONT& lf, bool serializeAsStream)
        : SkTypeface(style, false)
        , fLogFont(lf)
        , fSerializeAsStream(serializeAsStream) {
        SkAutoHDC hdc(fLogFont);
        TEXTMETRIC textMetric;
        if (0 == GetTextMetrics(hdc, &textMetric)) {
            call_ensure_accessible(lf);
            if (0 == GetTextMetrics(hdc, &textMetric)) {
                textMetric.tmPitchAndFamily = TMPF_TRUETYPE;
            }
        }

        this->setIsFixedPitch(
                skia_rs_win_ports_gdi_is_fixed_pitch(textMetric.tmPitchAndFamily));
        this->setFontStyle(SkFontStyle(textMetric.tmWeight, style.width(), style.slant()));
        fCanBeLCD = skia_rs_win_ports_gdi_can_be_lcd(textMetric.tmPitchAndFamily);
    }

    LOGFONT fLogFont;
    bool fSerializeAsStream;
    bool fCanBeLCD;

    static sk_sp<LogFontTypeface> Make(const LOGFONT& lf) {
        return sk_sp<LogFontTypeface>(new LogFontTypeface(get_style(lf), lf, false));
    }

    static void EnsureAccessible(const SkTypeface* face) {
        call_ensure_accessible(static_cast<const LogFontTypeface*>(face)->fLogFont);
    }

protected:
    std::unique_ptr<SkStreamAsset> onOpenStream(int* ttcIndex) const override;
    sk_sp<SkTypeface> onMakeClone(const SkFontArguments& args) const override;
    std::unique_ptr<SkScalerContext> onCreateScalerContext(const SkScalerContextEffects&,
                                                           const SkDescriptor*) const override;
    void onFilterRec(SkScalerContextRec*) const override;
    void getGlyphToUnicodeMap(SkSpan<SkUnichar>) const override;
    std::unique_ptr<SkAdvancedTypefaceMetrics> onGetAdvancedMetrics() const override;
    void onGetFontDescriptor(SkFontDescriptor*, bool*) const override;
    void onCharsToGlyphs(SkSpan<const SkUnichar>, SkSpan<SkGlyphID>) const override;
    int onCountGlyphs() const override;
    void getPostScriptGlyphNames(SkString*) const override;
    int onGetUPEM() const override;
    void onGetFamilyName(SkString* familyName) const override;
    bool onGetPostScriptName(SkString*) const override { return false; }
    SkTypeface::LocalizedStrings* onCreateFamilyNameIterator() const override;
    bool onGlyphMaskNeedsCurrentColor() const override { return false; }
    int onGetVariationDesignPosition(
            SkSpan<SkFontArguments::VariationPosition::Coordinate>) const override {
        return -1;
    }
    int onGetVariationDesignParameters(SkSpan<SkFontParameters::Variation::Axis>) const override {
        return -1;
    }
    int onGetTableTags(SkSpan<SkFontTableTag>) const override;
    size_t onGetTableData(SkFontTableTag, size_t offset, size_t length, void* data) const override;
    sk_sp<SkData> onCopyTableData(SkFontTableTag) const override;
};

class FontMemResourceTypeface : public LogFontTypeface {
public:
    static sk_sp<FontMemResourceTypeface> Make(const LOGFONT& lf, HANDLE fontMemResource) {
        return sk_sp<FontMemResourceTypeface>(
                new FontMemResourceTypeface(get_style(lf), lf, fontMemResource));
    }

protected:
    void weak_dispose() const override {
        RemoveFontMemResourceEx(fFontMemResource);
        INHERITED::weak_dispose();
    }

private:
    FontMemResourceTypeface(const SkFontStyle& style, const LOGFONT& lf, HANDLE fontMemResource)
        : LogFontTypeface(style, lf, true), fFontMemResource(fontMemResource) {}

    HANDLE fFontMemResource;
    using INHERITED = LogFontTypeface;
};

static constexpr DWORD kGdiGlyphBufferSize = (1 << 13);

class SkScalerContext_GDI : public SkScalerContext {
public:
    SkScalerContext_GDI(LogFontTypeface& rawTypeface,
                        const SkScalerContextEffects& effects,
                        const SkDescriptor* desc)
        : SkScalerContext(rawTypeface, effects, desc)
        , fDDC(nullptr)
        , fSavefont(nullptr)
        , fFont(nullptr)
        , fSC(nullptr)
        , fGenerateFromPath(false) {
        LogFontTypeface* typeface = static_cast<LogFontTypeface*>(this->getTypeface());

        fDDC = ::CreateCompatibleDC(nullptr);
        if (!fDDC) {
            return;
        }
        SetGraphicsMode(fDDC, GM_ADVANCED);
        SetBkMode(fDDC, TRANSPARENT);

        SkScalerContextRec::PreMatrixScale scaleConstraints =
                (fRec.getHinting() == SkFontHinting::kNone ||
                 fRec.getHinting() == SkFontHinting::kSlight)
                        ? SkScalerContextRec::PreMatrixScale::kVerticalInteger
                        : SkScalerContextRec::PreMatrixScale::kVertical;
        SkVector scale;
        SkMatrix sA;
        SkMatrix GsA;
        SkMatrix A;
        fRec.computeMatrices(scaleConstraints, &scale, &sA, &GsA, &fG_inv, &A);

        fGsA.eM11 = SkScalarToFIXED(GsA.get(SkMatrix::kMScaleX));
        fGsA.eM12 = SkScalarToFIXED(-GsA.get(SkMatrix::kMSkewY));
        fGsA.eM21 = SkScalarToFIXED(-GsA.get(SkMatrix::kMSkewX));
        fGsA.eM22 = SkScalarToFIXED(GsA.get(SkMatrix::kMScaleY));

        SkScalar gdiTextSize = skia_rs_win_ports_gdi_compute_text_size(scale.fY);

        LOGFONT lf = typeface->fLogFont;
        lf.lfHeight = -SkScalarTruncToInt(gdiTextSize);
        lf.lfQuality = skia_rs_win_ports_gdi_compute_quality(
                static_cast<uint8_t>(fRec.fMaskFormat), fRec.fFlags);
        fFont = CreateFontIndirect(&lf);
        if (!fFont) {
            return;
        }

        fSavefont = static_cast<HFONT>(SelectObject(fDDC, fFont));

        if (0 == GetTextMetrics(fDDC, &fTM)) {
            call_ensure_accessible(lf);
            if (0 == GetTextMetrics(fDDC, &fTM)) {
                fTM.tmPitchAndFamily = TMPF_TRUETYPE;
            }
        }

        fType = static_cast<Type>(
                skia_rs_win_ports_gdi_classify_font_type(fTM.tmPitchAndFamily));

        XFORM xform;
        if (fType != kBitmap_Type) {
            xform.eM11 = SkScalarToFloat(sA.get(SkMatrix::kMScaleX));
            xform.eM12 = SkScalarToFloat(sA.get(SkMatrix::kMSkewY));
            xform.eM21 = SkScalarToFloat(sA.get(SkMatrix::kMSkewX));
            xform.eM22 = SkScalarToFloat(sA.get(SkMatrix::kMScaleY));
            xform.eDx = 0;
            xform.eDy = 0;

            fMat22.eM11 = SkFloatToFIXED(xform.eM11);
            fMat22.eM12 = SkFloatToFIXED(-xform.eM12);
            fMat22.eM21 = SkFloatToFIXED(-xform.eM21);
            fMat22.eM22 = SkFloatToFIXED(xform.eM22);

            if (needToRenderWithSkia(fRec)) {
                fGenerateFromPath = true;
            }

            if (this->isLinearMetrics()) {
                OUTLINETEXTMETRIC otm;
                UINT success = GetOutlineTextMetrics(fDDC, sizeof(otm), &otm);
                if (0 == success) {
                    call_ensure_accessible(lf);
                    success = GetOutlineTextMetrics(fDDC, sizeof(otm), &otm);
                }
                if (0 != success) {
                    SkScalar upem = SkIntToScalar(otm.otmEMSquare);
                    SkScalar gdiTextSizeToEMScale = upem / gdiTextSize;
                    fHighResMat22.eM11 = SkScalarToFIXED(gdiTextSizeToEMScale);
                    fHighResMat22.eM12 = SkScalarToFIXED(0);
                    fHighResMat22.eM21 = SkScalarToFIXED(0);
                    fHighResMat22.eM22 = SkScalarToFIXED(gdiTextSizeToEMScale);

                    SkScalar removeEMScale = SkScalarInvert(upem);
                    fHiResMatrix = A;
                    fHiResMatrix.preScale(removeEMScale, removeEMScale);
                }
            }
        } else {
            xform = {1.0f, 0.0f, 0.0f, 1.0f, 0.0f, 0.0f};
            fMat22.eM11 = SkScalarToFIXED(fRec.fPost2x2[0][0]);
            fMat22.eM12 = SkScalarToFIXED(-fRec.fPost2x2[1][0]);
            fMat22.eM21 = SkScalarToFIXED(-fRec.fPost2x2[0][1]);
            fMat22.eM22 = SkScalarToFIXED(fRec.fPost2x2[1][1]);
        }

        fOffscreen.init(fFont, xform);
    }

    ~SkScalerContext_GDI() override {
        if (fDDC) {
            ::SelectObject(fDDC, fSavefont);
            ::DeleteDC(fDDC);
        }
        if (fFont) {
            ::DeleteObject(fFont);
        }
        if (fSC) {
            ::ScriptFreeCache(&fSC);
        }
    }

    bool isValid() const { return fDDC && fFont; }

protected:
    GlyphMetrics generateMetrics(const SkGlyph& glyph, SkArenaAlloc*) override {
        SkASSERT(fDDC);
        GlyphMetrics mx(glyph.maskFormat());

        if (fType == kBitmap_Type || fType == kLine_Type) {
            SIZE size;
            WORD glyphs = glyph.getGlyphID();
            int width, height;
            if (0 == GetTextExtentPointI(fDDC, &glyphs, 1, &size)) {
                width = fTM.tmMaxCharWidth;
                height = fTM.tmHeight;
            } else {
                width = size.cx;
                height = size.cy;
            }

            int left = 0;
            int top = -fTM.tmAscent;
            mx.bounds = SkRect::MakeXYWH(left, top, width, height);
            mx.advance = SkVector{static_cast<float>(width), 0};

            if (fType == kLine_Type) {
                SkRect bounds = SkRect::MakeXYWH(left, top, width, height);
                SkMatrix m;
                m.setAll(SkFIXEDToScalar(fMat22.eM11), -SkFIXEDToScalar(fMat22.eM21), 0,
                         -SkFIXEDToScalar(fMat22.eM12), SkFIXEDToScalar(fMat22.eM22), 0,
                         0, 0, 1);
                m.mapRect(&bounds);
                bounds.roundOut(&mx.bounds);
            }

            mx.advance.fY = -SkFIXEDToFloat(fMat22.eM12) * mx.advance.fX;
            mx.advance.fX *= SkFIXEDToFloat(fMat22.eM11);
            mx.neverRequestPath = true;
            return mx;
        }

        UINT glyphId = glyph.getGlyphID();
        GLYPHMETRICS gm;
        sk_bzero(&gm, sizeof(gm));

        DWORD status = GetGlyphOutlineW(
                fDDC, glyphId, GGO_METRICS | GGO_GLYPH_INDEX, &gm, 0, nullptr, &fMat22);
        if (GDI_ERROR == status) {
            LogFontTypeface::EnsureAccessible(this->getTypeface());
            status = GetGlyphOutlineW(
                    fDDC, glyphId, GGO_METRICS | GGO_GLYPH_INDEX, &gm, 0, nullptr, &fMat22);
            if (GDI_ERROR == status) {
                return mx;
            }
        }

        bool empty = false;
        if (1 == gm.gmBlackBoxX && 1 == gm.gmBlackBoxY) {
            DWORD bufferSize = GetGlyphOutlineW(
                    fDDC, glyphId, GGO_NATIVE | GGO_GLYPH_INDEX, &gm, 0, nullptr, &fMat22);
            empty = (0 == bufferSize);
        }

        if (!empty) {
            mx.bounds = SkRect::MakeXYWH(
                    gm.gmptGlyphOrigin.x, -gm.gmptGlyphOrigin.y, gm.gmBlackBoxX, gm.gmBlackBoxY)
                                .makeOutset(2, 2);
        }
        mx.advance.fX = static_cast<float>(static_cast<int>(gm.gmCellIncX));
        mx.advance.fY = static_cast<float>(static_cast<int>(gm.gmCellIncY));

        if ((fTM.tmPitchAndFamily & TMPF_VECTOR) && this->isLinearMetrics()) {
            sk_bzero(&gm, sizeof(gm));
            status = GetGlyphOutlineW(
                    fDDC, glyphId, GGO_METRICS | GGO_GLYPH_INDEX, &gm, 0, nullptr, &fHighResMat22);
            if (GDI_ERROR != status) {
                mx.advance = fHiResMatrix.mapPoint(
                        {SkIntToScalar(gm.gmCellIncX), SkIntToScalar(gm.gmCellIncY)});
            }
        } else if (!isAxisAligned(this->fRec)) {
            status = GetGlyphOutlineW(
                    fDDC, glyphId, GGO_METRICS | GGO_GLYPH_INDEX, &gm, 0, nullptr, &fGsA);
            if (GDI_ERROR != status) {
                mx.advance = fG_inv.mapPoint(
                        {SkIntToScalar(gm.gmCellIncX), SkIntToScalar(gm.gmCellIncY)});
            }
        }

        mx.computeFromPath = fGenerateFromPath;
        return mx;
    }

    void generateImage(const SkGlyph& glyph, void* imageBuffer) override {
        SkASSERT(fDDC);

        if (fGenerateFromPath && glyph.path()) {
            this->generateImageFromPath(glyph, imageBuffer);
            return;
        }

        const bool isBW = SkMask::kBW_Format == fRec.fMaskFormat;
        const bool isAA = !isLCD(fRec);

        size_t srcRB = 0;
        void* bits = fOffscreen.draw(glyph, isBW, &srcRB);
        if (nullptr == bits) {
            LogFontTypeface::EnsureAccessible(this->getTypeface());
            bits = fOffscreen.draw(glyph, isBW, &srcRB);
            if (nullptr == bits) {
                sk_bzero(imageBuffer, glyph.imageSize());
                return;
            }
        }

        if (!isBW) {
            const uint8_t* table = (isAA && !(fRec.fFlags & SkScalerContext::kGenA8FromLCD_Flag))
                                           ? getInverseGammaTableGDI()
                                           : getInverseGammaTableClearType();
            skia_rs_win_ports_gdi_apply_inverse_gamma(
                    static_cast<uint8_t*>(bits),
                    srcRB,
                    static_cast<size_t>(glyph.width()),
                    static_cast<size_t>(glyph.height()),
                    table);
        }

        size_t dstRB = glyph.rowBytes();
        if (isBW) {
            skia_rs_win_ports_gdi_bw_flip_rows(
                    static_cast<const uint8_t*>(bits),
                    srcRB,
                    static_cast<uint8_t*>(imageBuffer),
                    dstRB,
                    static_cast<size_t>(glyph.height()));
        } else if (isAA) {
            skia_rs_win_ports_gdi_rgb_to_a8(
                    static_cast<const uint8_t*>(bits),
                    srcRB,
                    static_cast<size_t>(glyph.width()),
                    static_cast<size_t>(glyph.height()),
                    static_cast<uint8_t*>(imageBuffer),
                    dstRB,
                    fPreBlend.isApplicable() ? fPreBlend.fG : nullptr);
        } else {
            SkASSERT(SkMask::kLCD16_Format == glyph.maskFormat());
            skia_rs_win_ports_gdi_rgb_to_lcd16(
                    static_cast<const uint8_t*>(bits),
                    srcRB,
                    static_cast<size_t>(glyph.width()),
                    static_cast<size_t>(glyph.height()),
                    static_cast<uint8_t*>(imageBuffer),
                    dstRB,
                    fPreBlend.isApplicable() ? fPreBlend.fR : nullptr,
                    fPreBlend.isApplicable() ? fPreBlend.fG : nullptr,
                    fPreBlend.isApplicable() ? fPreBlend.fB : nullptr);
        }
    }

    std::optional<GeneratedPath> generatePath(const SkGlyph& glyph) override {
        SkASSERT(fDDC);
        SkGlyphID glyphID = glyph.getGlyphID();

        UINT format = GGO_NATIVE | GGO_GLYPH_INDEX;
        if (fRec.getHinting() == SkFontHinting::kNone ||
            fRec.getHinting() == SkFontHinting::kSlight) {
            format |= GGO_UNHINTED;
        }
        AutoSTMalloc<kGdiGlyphBufferSize, uint8_t> glyphbuf(kGdiGlyphBufferSize);
        DWORD total_size = getGDIGlyphPath(glyphID, format, &glyphbuf);
        if (0 == total_size) {
            return {};
        }

        SkPathBuilder builder;
        WinPortsPathCmdBuf cmds{nullptr, 0, 0};
        if (fRec.getHinting() != SkFontHinting::kSlight) {
            skia_rs_win_ports_gdi_decode_outline(glyphbuf.get(), total_size, &cmds);
        } else {
            AutoSTMalloc<kGdiGlyphBufferSize, uint8_t> hintedBuf(kGdiGlyphBufferSize);
            DWORD hinted_size =
                    getGDIGlyphPath(glyphID, GGO_NATIVE | GGO_GLYPH_INDEX, &hintedBuf);
            if (0 == hinted_size) {
                return {};
            }
            if (!skia_rs_win_ports_gdi_decode_outline_slight(
                        glyphbuf.get(), total_size, hintedBuf.get(), hinted_size, &cmds)) {
                skia_rs_win_ports_free_path_cmds(cmds);
                skia_rs_win_ports_gdi_decode_outline(glyphbuf.get(), total_size, &cmds);
            }
        }
        apply_path_cmds(&builder, cmds);
        skia_rs_win_ports_free_path_cmds(cmds);
        return {{builder.detach(), false}};
    }

    void generateFontMetrics(SkFontMetrics* metrics) override {
        if (nullptr == metrics) {
            return;
        }
        sk_bzero(metrics, sizeof(*metrics));
        SkASSERT(fDDC);

#ifndef SK_GDI_ALWAYS_USE_TEXTMETRICS_FOR_FONT_METRICS
        if (fType == kBitmap_Type || fType == kLine_Type) {
#endif
            metrics->fTop = SkIntToScalar(-fTM.tmAscent);
            metrics->fAscent = SkIntToScalar(-fTM.tmAscent);
            metrics->fDescent = SkIntToScalar(fTM.tmDescent);
            metrics->fBottom = SkIntToScalar(fTM.tmDescent);
            metrics->fLeading = SkIntToScalar(fTM.tmExternalLeading);
            metrics->fAvgCharWidth = SkIntToScalar(fTM.tmAveCharWidth);
            metrics->fMaxCharWidth = SkIntToScalar(fTM.tmMaxCharWidth);
            metrics->fXMin = 0;
            metrics->fXMax = metrics->fMaxCharWidth;
#ifndef SK_GDI_ALWAYS_USE_TEXTMETRICS_FOR_FONT_METRICS
            return;
        }
#endif

        OUTLINETEXTMETRIC otm;
        uint32_t ret = GetOutlineTextMetrics(fDDC, sizeof(otm), &otm);
        if (0 == ret) {
            LogFontTypeface::EnsureAccessible(this->getTypeface());
            ret = GetOutlineTextMetrics(fDDC, sizeof(otm), &otm);
        }
        if (0 == ret) {
            return;
        }

#ifndef SK_GDI_ALWAYS_USE_TEXTMETRICS_FOR_FONT_METRICS
        metrics->fTop = SkIntToScalar(-otm.otmrcFontBox.top);
        metrics->fAscent = SkIntToScalar(-otm.otmAscent);
        metrics->fDescent = SkIntToScalar(-otm.otmDescent);
        metrics->fBottom = SkIntToScalar(-otm.otmrcFontBox.bottom);
        metrics->fLeading = SkIntToScalar(otm.otmLineGap);
        metrics->fAvgCharWidth = SkIntToScalar(otm.otmTextMetrics.tmAveCharWidth);
        metrics->fMaxCharWidth = SkIntToScalar(otm.otmTextMetrics.tmMaxCharWidth);
        metrics->fXMin = SkIntToScalar(otm.otmrcFontBox.left);
        metrics->fXMax = SkIntToScalar(otm.otmrcFontBox.right);
#endif
        metrics->fUnderlineThickness = SkIntToScalar(otm.otmsUnderscoreSize);
        metrics->fUnderlinePosition = -SkIntToScalar(otm.otmsUnderscorePosition);
        metrics->fFlags |= SkFontMetrics::kUnderlineThicknessIsValid_Flag;
        metrics->fFlags |= SkFontMetrics::kUnderlinePositionIsValid_Flag;

        metrics->fXHeight = SkIntToScalar(otm.otmsXHeight);
        GLYPHMETRICS gm;
        sk_bzero(&gm, sizeof(gm));
        static const MAT2 kIdentity = {{0, 1}, {0, 0}, {0, 0}, {0, 1}};
        DWORD len = GetGlyphOutlineW(fDDC, 'x', GGO_METRICS, &gm, 0, nullptr, &kIdentity);
        if (len != GDI_ERROR && gm.gmBlackBoxY > 0) {
            metrics->fXHeight = SkIntToScalar(gm.gmBlackBoxY);
        }
    }

private:
    DWORD getGDIGlyphPath(SkGlyphID glyph,
                          UINT flags,
                          AutoSTMalloc<kGdiGlyphBufferSize, uint8_t>* glyphbuf) {
        GLYPHMETRICS gm;
        DWORD total_size = GetGlyphOutlineW(
                fDDC, glyph, flags, &gm, kGdiGlyphBufferSize, glyphbuf->get(), &fMat22);
        if (GDI_ERROR == total_size || total_size > kGdiGlyphBufferSize) {
            total_size = GetGlyphOutlineW(fDDC, glyph, flags, &gm, 0, nullptr, &fMat22);
            if (GDI_ERROR == total_size) {
                LogFontTypeface::EnsureAccessible(this->getTypeface());
                total_size = GetGlyphOutlineW(fDDC, glyph, flags, &gm, 0, nullptr, &fMat22);
                if (GDI_ERROR == total_size) {
                    return 0;
                }
            }
            glyphbuf->reset(total_size);
            DWORD ret = GetGlyphOutlineW(
                    fDDC, glyph, flags, &gm, total_size, glyphbuf->get(), &fMat22);
            if (GDI_ERROR == ret) {
                LogFontTypeface::EnsureAccessible(this->getTypeface());
                ret = GetGlyphOutlineW(
                        fDDC, glyph, flags, &gm, total_size, glyphbuf->get(), &fMat22);
                if (GDI_ERROR == ret) {
                    SkASSERT(false);
                    return 0;
                }
            }
        }
        return total_size;
    }

    HDCOffscreen fOffscreen;
    MAT2 fGsA;
    MAT2 fMat22;
    MAT2 fHighResMat22;
    HDC fDDC;
    HFONT fSavefont;
    HFONT fFont;
    SCRIPT_CACHE fSC;
    SkMatrix fHiResMatrix;
    SkMatrix fG_inv;
    enum Type { kTrueType_Type = 0, kBitmap_Type = 1, kLine_Type = 2 } fType;
    bool fGenerateFromPath;
    TEXTMETRIC fTM;
};

static const LOGFONT& get_default_font() {
    static LOGFONT gDefaultFont;
    return gDefaultFont;
}

static bool FindByLogFont(SkTypeface* face, void* ctx) {
    LogFontTypeface* lface = static_cast<LogFontTypeface*>(face);
    const LOGFONT* lf = reinterpret_cast<const LOGFONT*>(ctx);
    return 0 == std::memcmp(&lface->fLogFont, lf, sizeof(LOGFONT));
}

static void populate_glyph_to_unicode(HDC fontHdc,
                                      const unsigned glyphCount,
                                      SkSpan<SkUnichar> glyphToUnicode) {
    sk_bzero(glyphToUnicode.data(), glyphToUnicode.size_bytes());
    DWORD glyphSetBufferSize = GetFontUnicodeRanges(fontHdc, nullptr);
    if (!glyphSetBufferSize) {
        return;
    }

    std::unique_ptr<BYTE[]> glyphSetBuffer(new BYTE[glyphSetBufferSize]);
    GLYPHSET* glyphSet = reinterpret_cast<LPGLYPHSET>(glyphSetBuffer.get());
    if (GetFontUnicodeRanges(fontHdc, glyphSet) != glyphSetBufferSize) {
        return;
    }

    for (DWORD i = 0; i < glyphSet->cRanges; ++i) {
        int count = glyphSet->ranges[i].cGlyphs;
        AutoTArray<WCHAR> chars(count + 1);
        chars[count] = 0;
        AutoTArray<WORD> glyph(count);
        for (USHORT j = 0; j < count; ++j) {
            chars[j] = glyphSet->ranges[i].wcLow + j;
        }
        GetGlyphIndicesW(
                fontHdc, chars.get(), count, glyph.get(), GGI_MARK_NONEXISTING_GLYPHS);
        for (USHORT j = 0; j < count; ++j) {
            if (glyph[j] != 0xFFFF && glyph[j] < glyphCount && glyphToUnicode[glyph[j]] == 0) {
                glyphToUnicode[glyph[j]] = chars[j];
            }
        }
    }
}

static void bmpCharsToGlyphs(HDC hdc,
                             const WCHAR* bmpChars,
                             int count,
                             uint16_t* glyphs,
                             bool Ox1FHack) {
    DWORD result = GetGlyphIndicesW(hdc, bmpChars, count, glyphs, GGI_MARK_NONEXISTING_GLYPHS);
    if (GDI_ERROR == result) {
        std::memset(glyphs, 0, static_cast<size_t>(count) * sizeof(uint16_t));
        return;
    }
    skia_rs_win_ports_gdi_sanitize_bmp_glyphs(glyphs, static_cast<size_t>(count), Ox1FHack);
}

static uint16_t nonBmpCharToGlyph(HDC hdc, SCRIPT_CACHE* scriptCache, const WCHAR utf16[2]) {
    uint16_t index = 0;
    static constexpr int numWCHAR = 2;
    static constexpr int maxItems = 2;
    SCRIPT_CONTROL scriptControl;
    std::memset(&scriptControl, 0, sizeof(scriptControl));
    SCRIPT_ITEM si[maxItems + 1];
    int numItems = 0;
    HRZM(ScriptItemize(utf16, numWCHAR, maxItems, &scriptControl, nullptr, si, &numItems),
         "Could not itemize character.");

    static constexpr int maxGlyphs = 2;
    SCRIPT_VISATTR vsa[maxGlyphs];
    WORD outGlyphs[maxGlyphs];
    WORD logClust[numWCHAR];
    int numGlyphs = 0;
    SCRIPT_ANALYSIS& script = si[0].a;
    script.eScript = SCRIPT_UNDEFINED;
    script.fRTL = FALSE;
    script.fLayoutRTL = FALSE;
    script.fLinkBefore = FALSE;
    script.fLinkAfter = FALSE;
    script.fLogicalOrder = FALSE;
    script.fNoGlyphIndex = FALSE;
    script.s.uBidiLevel = 0;
    script.s.fOverrideDirection = 0;
    script.s.fInhibitSymSwap = TRUE;
    script.s.fCharShape = FALSE;
    script.s.fDigitSubstitute = FALSE;
    script.s.fInhibitLigate = FALSE;
    script.s.fDisplayZWG = TRUE;
    script.s.fArabicNumContext = FALSE;
    script.s.fGcpClusters = FALSE;
    script.s.fReserved = 0;
    script.s.fEngineReserved = 0;

    HRZM(ScriptShape(hdc,
                     scriptCache,
                     utf16,
                     numWCHAR,
                     maxGlyphs,
                     &script,
                     outGlyphs,
                     logClust,
                     vsa,
                     &numGlyphs),
         "Could not shape character.");
    if (1 == numGlyphs) {
        index = outGlyphs[0];
    }
    return index;
}

static HRESULT create_unique_font_name(char* buffer, size_t bufferSize) {
    if (bufferSize < 25) {
        return E_INVALIDARG;
    }
    GUID guid = {};
    if (FAILED(CoCreateGuid(&guid))) {
        return E_UNEXPECTED;
    }
    static_assert(sizeof(GUID) == 16, "GUID must be 16 bytes");
    skia_rs_win_ports_format_guid_b64(reinterpret_cast<const uint8_t*>(&guid), buffer);
    return S_OK;
}

static HANDLE activate_font(const SkData* fontData) {
    DWORD numFonts = 0;
    HANDLE fontHandle = AddFontMemResourceEx(const_cast<void*>(fontData->data()),
                                             static_cast<DWORD>(fontData->size()),
                                             nullptr,
                                             &numFonts);
    if (fontHandle != nullptr && numFonts < 1) {
        RemoveFontMemResourceEx(fontHandle);
        return nullptr;
    }
    return fontHandle;
}

static sk_sp<SkTypeface> create_from_stream(std::unique_ptr<SkStreamAsset> stream) {
    char familyName[25];
    if (FAILED(create_unique_font_name(familyName, sizeof(familyName)))) {
        return nullptr;
    }

    sk_sp<SkData> rewrittenFontData(
            SkOTUtils::RenameFont(stream.get(), familyName, sizeof(familyName) - 1));
    if (!rewrittenFontData) {
        return nullptr;
    }

    HANDLE fontReference = activate_font(rewrittenFontData.get());
    if (!fontReference) {
        return nullptr;
    }

    LOGFONT lf;
    logfont_for_name(familyName, &lf);
    return SkCreateFontMemResourceTypefaceFromLOGFONT(lf, fontReference);
}

void LogFontTypeface::onGetFamilyName(SkString* familyName) const {
    SkAutoHDC hdc(fLogFont);
    dcfontname_to_skstring(hdc, fLogFont, familyName);
}

void LogFontTypeface::onGetFontDescriptor(SkFontDescriptor* desc, bool* isLocalStream) const {
    SkString familyName;
    this->onGetFamilyName(&familyName);
    desc->setFamilyName(familyName.c_str());
    desc->setStyle(this->fontStyle());
    *isLocalStream = this->fSerializeAsStream;
}

void LogFontTypeface::getGlyphToUnicodeMap(SkSpan<SkUnichar> dstArray) const {
    SkAutoHDC hdc(fLogFont);
    unsigned int glyphCount = calculateGlyphCount(hdc, fLogFont);
    populate_glyph_to_unicode(hdc, std::min<unsigned>(glyphCount, dstArray.size()), dstArray);
}

std::unique_ptr<SkAdvancedTypefaceMetrics> LogFontTypeface::onGetAdvancedMetrics() const {
    LOGFONT lf = fLogFont;
    std::unique_ptr<SkAdvancedTypefaceMetrics> info(nullptr);

    using HFONT_T = typename std::remove_pointer<HFONT>::type;
    std::unique_ptr<HFONT_T, SkFunctionObject<DeleteObject>> designFont;
    SkAutoHDC hdc(lf);

    OUTLINETEXTMETRIC otm;
    unsigned int otmRet = GetOutlineTextMetrics(hdc, sizeof(otm), &otm);
    if (0 == otmRet) {
        call_ensure_accessible(lf);
        otmRet = GetOutlineTextMetrics(hdc, sizeof(otm), &otm);
    }
    if (!otmRet || !GetTextFace(hdc, LF_FACESIZE, lf.lfFaceName)) {
        return info;
    }
    lf.lfHeight = -SkToS32(otm.otmEMSquare);
    designFont.reset(CreateFontIndirect(&lf));
    SelectObject(hdc, designFont.get());
    if (!GetOutlineTextMetrics(hdc, sizeof(otm), &otm)) {
        return info;
    }
    unsigned glyphCount = calculateGlyphCount(hdc, fLogFont);

    info.reset(new SkAdvancedTypefaceMetrics);

    SkOTTableOS2_V4::Type fsType;
    if (sizeof(fsType) == this->getTableData(SkTEndian_SwapBE32(SkOTTableOS2::TAG),
                                             offsetof(SkOTTableOS2_V4, fsType),
                                             sizeof(fsType),
                                             &fsType)) {
        SkOTUtils::SetAdvancedTypefaceFlags(fsType, info.get());
    } else if (otm.otmfsType & 0x1) {
        info->fFlags |= SkAdvancedTypefaceMetrics::kNotEmbeddable_FontFlag;
    }

    if (glyphCount == 0 || (otm.otmTextMetrics.tmPitchAndFamily & TMPF_TRUETYPE) == 0) {
        return info;
    }
    info->fType = SkAdvancedTypefaceMetrics::kTrueType_Font;
    info->fStyle = static_cast<SkAdvancedTypefaceMetrics::StyleFlags>(
            skia_rs_win_ports_gdi_advanced_style(
                    otm.otmTextMetrics.tmPitchAndFamily, otm.otmTextMetrics.tmItalic));

    info->fItalicAngle = otm.otmItalicAngle / 10;
    info->fAscent = SkToS16(otm.otmTextMetrics.tmAscent);
    info->fDescent = SkToS16(-otm.otmTextMetrics.tmDescent);
    info->fCapHeight = otm.otmsCapEmHeight;
    info->fBBox = SkIRect::MakeLTRB(otm.otmrcFontBox.left,
                                    otm.otmrcFontBox.top,
                                    otm.otmrcFontBox.right,
                                    otm.otmrcFontBox.bottom);

    const char stemChars[] = {'i', 'I', '!', '1'};
    int32_t widths[4] = {0, 0, 0, 0};
    for (size_t i = 0; i < std::size(stemChars); ++i) {
        ABC abcWidths;
        if (GetCharABCWidths(hdc, stemChars[i], stemChars[i], &abcWidths)) {
            widths[i] = static_cast<int32_t>(abcWidths.abcB);
        }
    }
    info->fStemV = skia_rs_win_ports_gdi_compute_stem_v(widths, std::size(widths));
    return info;
}

std::unique_ptr<SkStreamAsset> LogFontTypeface::onOpenStream(int* ttcIndex) const {
    *ttcIndex = 0;
    const DWORD kTTCTag = SkEndian_SwapBE32(SkSetFourByteTag('t', 't', 'c', 'f'));
    LOGFONT lf = fLogFont;
    SkAutoHDC hdc(lf);

    std::unique_ptr<SkStreamAsset> stream;
    DWORD tables[2] = {kTTCTag, 0};
    for (size_t i = 0; i < std::size(tables); ++i) {
        DWORD bufferSize = GetFontData(hdc, tables[i], 0, nullptr, 0);
        if (bufferSize == GDI_ERROR) {
            call_ensure_accessible(lf);
            bufferSize = GetFontData(hdc, tables[i], 0, nullptr, 0);
        }
        if (bufferSize != GDI_ERROR) {
            sk_sp<SkData> streamData = SkData::MakeUninitialized(bufferSize);
            if (GetFontData(hdc, tables[i], 0, streamData->writable_data(), bufferSize)) {
                stream.reset(new SkMemoryStream(std::move(streamData)));
                break;
            }
            stream.reset();
        }
    }
    return stream;
}

sk_sp<SkTypeface> LogFontTypeface::onMakeClone(const SkFontArguments&) const {
    return sk_ref_sp(this);
}

void LogFontTypeface::onCharsToGlyphs(SkSpan<const SkUnichar> uni, SkSpan<SkGlyphID> glyphs) const {
    SkASSERT(uni.size() == glyphs.size());
    SkAutoHDC hdc(fLogFont);

    TEXTMETRIC tm;
    if (0 == GetTextMetrics(hdc, &tm)) {
        call_ensure_accessible(fLogFont);
        if (0 == GetTextMetrics(hdc, &tm)) {
            tm.tmPitchAndFamily = TMPF_TRUETYPE;
        }
    }
    bool Ox1FHack = !(tm.tmPitchAndFamily & TMPF_VECTOR);

    SCRIPT_CACHE sc = nullptr;
    static constexpr int scratchCount = 256;
    WCHAR scratch[scratchCount];
    int glyphIndex = 0;
    const int glyphCount = SkToInt(glyphs.size());
    const uint32_t* utf32 = reinterpret_cast<const uint32_t*>(uni.data());
    while (glyphIndex < glyphCount) {
        int glyphsLeft = std::min(glyphCount - glyphIndex, scratchCount);
        int runLength = 0;
        while (runLength < glyphsLeft && utf32[glyphIndex + runLength] <= 0xFFFF) {
            scratch[runLength] = static_cast<WCHAR>(utf32[glyphIndex + runLength]);
            ++runLength;
        }
        if (runLength) {
            bmpCharsToGlyphs(hdc, scratch, runLength, &glyphs[glyphIndex], Ox1FHack);
            glyphIndex += runLength;
        }
        while (glyphIndex < glyphCount && utf32[glyphIndex] > 0xFFFF) {
            SkUTF::ToUTF16(utf32[glyphIndex], reinterpret_cast<uint16_t*>(scratch));
            glyphs[glyphIndex] = nonBmpCharToGlyph(hdc, &sc, scratch);
            ++glyphIndex;
        }
    }

    if (sc) {
        ::ScriptFreeCache(&sc);
    }
}

int LogFontTypeface::onCountGlyphs() const {
    SkAutoHDC hdc(fLogFont);
    return calculateGlyphCount(hdc, fLogFont);
}

void LogFontTypeface::getPostScriptGlyphNames(SkString*) const {}

int LogFontTypeface::onGetUPEM() const {
    SkAutoHDC hdc(fLogFont);
    return calculateUPEM(hdc, fLogFont);
}

SkTypeface::LocalizedStrings* LogFontTypeface::onCreateFamilyNameIterator() const {
    sk_sp<SkTypeface::LocalizedStrings> nameIter =
            SkOTUtils::LocalizedStrings_NameTable::MakeForFamilyNames(*this);
    if (!nameIter) {
        SkString familyName;
        this->getFamilyName(&familyName);
        SkString language("und");
        nameIter = sk_make_sp<SkOTUtils::LocalizedStrings_SingleName>(familyName, language);
    }
    return nameIter.release();
}

int LogFontTypeface::onGetTableTags(SkSpan<SkFontTableTag> tags) const {
    SkSFNTHeader header;
    if (sizeof(header) != this->onGetTableData(0, 0, sizeof(header), &header)) {
        return 0;
    }

    size_t numTables = SkEndian_SwapBE16(header.numTables);
    if (!tags.empty()) {
        size_t size = numTables * sizeof(SkSFNTHeader::TableDirectoryEntry);
        AutoSTMalloc<0x20, SkSFNTHeader::TableDirectoryEntry> dir(numTables);
        if (size != this->onGetTableData(0, sizeof(header), size, dir.get())) {
            return 0;
        }
        const size_t n = std::min(numTables, tags.size());
        for (size_t i = 0; i < n; ++i) {
            tags[i] = SkEndian_SwapBE32(dir[i].tag);
        }
    }
    return numTables;
}

size_t LogFontTypeface::onGetTableData(SkFontTableTag tag,
                                       size_t offset,
                                       size_t length,
                                       void* data) const {
    LOGFONT lf = fLogFont;
    SkAutoHDC hdc(lf);
    tag = SkEndian_SwapBE32(tag);
    if (nullptr == data) {
        length = 0;
    }
    DWORD bufferSize = GetFontData(hdc, tag, static_cast<DWORD>(offset), data, static_cast<DWORD>(length));
    if (bufferSize == GDI_ERROR) {
        call_ensure_accessible(lf);
        bufferSize = GetFontData(hdc, tag, static_cast<DWORD>(offset), data, static_cast<DWORD>(length));
    }
    return bufferSize == GDI_ERROR ? 0 : bufferSize;
}

sk_sp<SkData> LogFontTypeface::onCopyTableData(SkFontTableTag tag) const {
    LOGFONT lf = fLogFont;
    SkAutoHDC hdc(lf);
    tag = SkEndian_SwapBE32(tag);
    DWORD size = GetFontData(hdc, tag, 0, nullptr, 0);
    if (size == GDI_ERROR) {
        call_ensure_accessible(lf);
        size = GetFontData(hdc, tag, 0, nullptr, 0);
    }

    sk_sp<SkData> data;
    if (size != GDI_ERROR) {
        data = SkData::MakeUninitialized(size);
        if (GetFontData(hdc, tag, 0, data->writable_data(), size) == GDI_ERROR) {
            data.reset();
        }
    }
    return data;
}

std::unique_ptr<SkScalerContext> LogFontTypeface::onCreateScalerContext(
        const SkScalerContextEffects& effects, const SkDescriptor* desc) const {
    auto ctx = std::make_unique<SkScalerContext_GDI>(
            *const_cast<LogFontTypeface*>(this), effects, desc);
    if (ctx->isValid()) {
        return ctx;
    }

    ctx.reset();
    SkStrikeCache::PurgeAll();
    ctx = std::make_unique<SkScalerContext_GDI>(
            *const_cast<LogFontTypeface*>(this), effects, desc);
    if (ctx->isValid()) {
        return ctx;
    }

    return SkScalerContext::MakeEmpty(*const_cast<LogFontTypeface*>(this), effects, desc);
}

void LogFontTypeface::onFilterRec(SkScalerContextRec* rec) const {
    rec->useStrokeForFakeBold();
    WinPortsFilteredRecOut filtered = skia_rs_win_ports_gdi_filter_rec(
            static_cast<uint8_t>(rec->fMaskFormat),
            rec->fFlags,
            static_cast<uint8_t>(rec->getHinting()),
            fCanBeLCD);
    rec->fMaskFormat = static_cast<SkMask::Format>(filtered.mask_format);
    rec->fFlags = filtered.flags;
    rec->setHinting(static_cast<SkFontHinting>(filtered.hinting));
}

static int CALLBACK enum_family_proc(const LOGFONT* lf,
                                     const TEXTMETRIC*,
                                     DWORD,
                                     LPARAM builderParam) {
    if (skia_rs_win_ports_gdi_valid_logfont_for_enum(
                static_cast<uint16_t>(lf->lfFaceName[0]), lf->lfCharSet)) {
        auto* array = reinterpret_cast<SkTDArray<ENUMLOGFONTEX>*>(builderParam);
        *array->append() = *reinterpret_cast<const ENUMLOGFONTEX*>(lf);
    }
    return 1;
}

class SkFontStyleSetGDI : public SkFontStyleSet {
public:
    explicit SkFontStyleSetGDI(const TCHAR familyName[]) {
        LOGFONT lf;
        sk_bzero(&lf, sizeof(lf));
        lf.lfCharSet = DEFAULT_CHARSET;
        _tcscpy_s(lf.lfFaceName, familyName);

        HDC hdc = ::CreateCompatibleDC(nullptr);
        ::EnumFontFamiliesEx(hdc, &lf, enum_family_proc, reinterpret_cast<LPARAM>(&fArray), 0);
        ::DeleteDC(hdc);
    }

    int count() override { return fArray.size(); }

    void getStyle(int index, SkFontStyle* fs, SkString* styleName) override {
        if (fs) {
            *fs = get_style(fArray[index].elfLogFont);
        }
        if (styleName) {
            const ENUMLOGFONTEX& ref = fArray[index];
            SkASSERT(sizeof(TCHAR) == sizeof(ref.elfStyle[0]));
            tchar_to_skstring(reinterpret_cast<const TCHAR*>(ref.elfStyle), styleName);
        }
    }

    sk_sp<SkTypeface> createTypeface(int index) override {
        return SkCreateTypefaceFromLOGFONT(fArray[index].elfLogFont);
    }

    sk_sp<SkTypeface> matchStyle(const SkFontStyle& pattern) override {
        return this->matchStyleCSS3(pattern);
    }

private:
    SkTDArray<ENUMLOGFONTEX> fArray;
};

class SkFontMgrGDI : public SkFontMgr {
public:
    SkFontMgrGDI() {
        LOGFONT lf;
        sk_bzero(&lf, sizeof(lf));
        lf.lfCharSet = DEFAULT_CHARSET;

        HDC hdc = ::CreateCompatibleDC(nullptr);
        ::EnumFontFamiliesEx(
                hdc, &lf, enum_family_proc, reinterpret_cast<LPARAM>(&fLogFontArray), 0);
        ::DeleteDC(hdc);
    }

protected:
    int onCountFamilies() const override { return fLogFontArray.size(); }

    void onGetFamilyName(int index, SkString* familyName) const override {
        SkASSERT(index < fLogFontArray.size());
        tchar_to_skstring(fLogFontArray[index].elfLogFont.lfFaceName, familyName);
    }

    sk_sp<SkFontStyleSet> onCreateStyleSet(int index) const override {
        SkASSERT(index < fLogFontArray.size());
        return sk_sp<SkFontStyleSet>(
                new SkFontStyleSetGDI(fLogFontArray[index].elfLogFont.lfFaceName));
    }

    sk_sp<SkFontStyleSet> onMatchFamily(const char familyName[]) const override {
        if (nullptr == familyName) {
            familyName = "";
        }
        LOGFONT lf;
        logfont_for_name(familyName, &lf);
        return sk_sp<SkFontStyleSet>(new SkFontStyleSetGDI(lf.lfFaceName));
    }

    sk_sp<SkTypeface> onMatchFamilyStyle(const char familyName[],
                                         const SkFontStyle& fontstyle) const override {
        sk_sp<SkFontStyleSet> sset(this->matchFamily(familyName));
        return sset->matchStyle(fontstyle);
    }

    sk_sp<SkTypeface> onMatchFamilyStyleCharacter(const char[],
                                                  const SkFontStyle&,
                                                  const char*[],
                                                  int,
                                                  SkUnichar) const override {
        return nullptr;
    }

    sk_sp<SkTypeface> onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset> stream,
                                            int ttcIndex) const override {
        if (ttcIndex != 0) {
            return nullptr;
        }
        return create_from_stream(std::move(stream));
    }

    sk_sp<SkTypeface> onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset> stream,
                                           const SkFontArguments& args) const override {
        return this->makeFromStream(std::move(stream), args.getCollectionIndex());
    }

    sk_sp<SkTypeface> onMakeFromData(sk_sp<SkData> data, int ttcIndex) const override {
        return this->makeFromStream(
                std::unique_ptr<SkStreamAsset>(new SkMemoryStream(std::move(data))), ttcIndex);
    }

    sk_sp<SkTypeface> onMakeFromFile(const char path[], int ttcIndex) const override {
        auto stream = SkStream::MakeFromFile(path);
        return stream ? this->makeFromStream(std::move(stream), ttcIndex) : nullptr;
    }

    sk_sp<SkTypeface> onLegacyMakeTypeface(const char familyName[],
                                           SkFontStyle style) const override {
        LOGFONT lf;
        if (nullptr == familyName) {
            lf = get_default_font();
        } else {
            logfont_for_name(familyName, &lf);
        }
        lf.lfWeight = style.weight();
        lf.lfItalic = style.slant() == SkFontStyle::kUpright_Slant ? FALSE : TRUE;
        return SkCreateTypefaceFromLOGFONT(lf);
    }

private:
    SkTDArray<ENUMLOGFONTEX> fLogFontArray;
};

}  // namespace

sk_sp<SkTypeface> SkCreateTypefaceFromLOGFONT(const LOGFONT& origLF) {
    LOGFONT lf = origLF;
    make_canonical(&lf);
    sk_sp<SkTypeface> face = SkTypefaceCache::FindByProcAndRef(FindByLogFont, &lf);
    if (!face) {
        face = LogFontTypeface::Make(lf);
        SkTypefaceCache::Add(face);
    }
    return face;
}

sk_sp<SkTypeface> SkCreateFontMemResourceTypefaceFromLOGFONT(const LOGFONT& origLF,
                                                             HANDLE fontMemResource) {
    LOGFONT lf = origLF;
    make_canonical(&lf);
    return FontMemResourceTypeface::Make(lf, fontMemResource);
}

void SkLOGFONTFromTypeface(const SkTypeface* face, LOGFONT* lf) {
    if (nullptr == face) {
        *lf = get_default_font();
    } else {
        *lf = static_cast<const LogFontTypeface*>(face)->fLogFont;
    }
}

sk_sp<SkFontMgr> SkFontMgr_New_GDI() { return sk_make_sp<SkFontMgrGDI>(); }

#endif  // defined(SK_BUILD_FOR_WIN)
