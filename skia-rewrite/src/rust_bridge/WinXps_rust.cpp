/*
 * Safe Rust thin bridge for Phase 6B.4 (`skia-rs-win-xps`):
 *   - src/xps/SkXPSDevice.cpp
 *   - src/xps/SkXPSDocument.cpp
 */

#include "include/core/SkTypes.h"
#if defined(SK_BUILD_FOR_WIN)

#include "src/core/SkLeanWindows.h"

#ifndef UNICODE
#define UNICODE
#endif
#ifndef _UNICODE
#define _UNICODE
#endif
#include <ObjBase.h>
#include <XpsObjectModel.h>
#include <T2EmbApi.h>
#include <FontSub.h>
#include <cstring>
#include <limits>
#include <vector>

#include "include/core/SkColor.h"
#include "include/core/SkData.h"
#include "include/core/SkImage.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkPoint.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkStream.h"
#include "include/core/SkVertices.h"
#include "include/docs/SkXPSDocument.h"
#include "include/pathops/SkPathOps.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTo.h"
#include "src/core/SkDraw.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkStrikeCache.h"
#include "src/core/SkTLazy.h"
#include "src/core/SkUtils.h"
#include "src/image/SkImage_Base.h"
#include "src/image/SkImage_Raster.h"
#include "src/rust_bridge/gen/skia_rs_win_xps.h"
#include "src/shaders/SkColorShader.h"
#include "src/shaders/SkImageShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/text/GlyphRun.h"
#include "src/utils/SkClipStackUtils.h"
#include "src/utils/win/SkHRESULT.h"
#include "src/utils/win/SkIStream.h"
#include "src/utils/win/SkTScopedComPtr.h"
#include "src/xps/SkXPSDevice.h"

using namespace skia_private;

static_assert(sizeof(wchar_t) == sizeof(uint16_t), "Windows wchar_t must be UTF-16");
static_assert(sizeof(SkPoint) == 2 * sizeof(float), "SkPoint must be tightly packed floats");

namespace {

// RAII guards for Rust-owned FFI buffers/handles so COM error macros (HR/HRM/HRB/HRV) never leak.
struct ScopedU16Buf {
    WinXpsU16Buf buf;
    explicit ScopedU16Buf(WinXpsU16Buf b) : buf(b) {}
    ~ScopedU16Buf() { skia_rs_win_xps_free_u16_buf(buf); }
    ScopedU16Buf(const ScopedU16Buf&) = delete;
    ScopedU16Buf& operator=(const ScopedU16Buf&) = delete;
    const wchar_t* wstr() const { return reinterpret_cast<const wchar_t*>(buf.ptr); }
};

struct ScopedBytes {
    WinXpsBytes buf{nullptr, 0, 0};
    ~ScopedBytes() { skia_rs_win_xps_free_bytes(buf); }
    ScopedBytes() = default;
    ScopedBytes(const ScopedBytes&) = delete;
    ScopedBytes& operator=(const ScopedBytes&) = delete;
};

struct ScopedF32Buf {
    WinXpsF32Buf buf;
    explicit ScopedF32Buf(WinXpsF32Buf b) : buf(b) {}
    ~ScopedF32Buf() { skia_rs_win_xps_free_f32_buf(buf); }
    ScopedF32Buf(const ScopedF32Buf&) = delete;
    ScopedF32Buf& operator=(const ScopedF32Buf&) = delete;
};

struct ScopedGlyphBuf {
    WinXpsGlyphBuf buf;
    explicit ScopedGlyphBuf(WinXpsGlyphBuf b) : buf(b) {}
    ~ScopedGlyphBuf() { skia_rs_win_xps_free_glyph_buf(buf); }
    ScopedGlyphBuf(const ScopedGlyphBuf&) = delete;
    ScopedGlyphBuf& operator=(const ScopedGlyphBuf&) = delete;
};

struct ScopedPathBuilder {
    WinXpsPathBuilder* ptr;
    explicit ScopedPathBuilder(WinXpsPathBuilder* p) : ptr(p) {}
    ~ScopedPathBuilder() { skia_rs_win_xps_path_builder_destroy(ptr); }
    ScopedPathBuilder(const ScopedPathBuilder&) = delete;
    ScopedPathBuilder& operator=(const ScopedPathBuilder&) = delete;
};

static inline WinXpsGuid to_win_xps_guid(const GUID& g) {
    WinXpsGuid out;
    out.data1 = g.Data1;
    out.data2 = g.Data2;
    out.data3 = g.Data3;
    std::memcpy(out.data4, g.Data4, 8);
    return out;
}

static inline XPS_COLOR to_xps_color(const SkColor4f& skColor) {
    WinXpsColor c = skia_rs_win_xps_color_from_rgba(
            skColor.fR, skColor.fG, skColor.fB, skColor.fA);
    XPS_COLOR xpsColor;
    xpsColor.colorType = XPS_COLOR_TYPE_SCRGB;
    xpsColor.value.scRGB.alpha = c.alpha;
    xpsColor.value.scRGB.red = c.red;
    xpsColor.value.scRGB.green = c.green;
    xpsColor.value.scRGB.blue = c.blue;
    return xpsColor;
}

static inline XPS_POINT to_xps_point(WinXpsPoint p) {
    return XPS_POINT{p.x, p.y};
}

static inline XPS_SIZE to_xps_size(WinXpsSize s) {
    return XPS_SIZE{s.width, s.height};
}

static inline XPS_RECT to_xps_rect(WinXpsRect r) {
    return XPS_RECT{r.x, r.y, r.width, r.height};
}

static inline XPS_MATRIX to_xps_matrix(WinXpsMatrix m) {
    return XPS_MATRIX{m.m11, m.m12, m.m21, m.m22, m.m31, m.m32};
}

static inline WinXpsLtrbRect to_ltrb_rect(const SkRect& r) {
    return WinXpsLtrbRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

static inline SkRect from_ltrb_rect(WinXpsLtrbRect r) {
    return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

static inline XPS_SPREAD_METHOD to_xps_spread_method(uint32_t tag) {
    switch (tag) {
        case 1: return XPS_SPREAD_METHOD_REFLECT;
        case 2: return XPS_SPREAD_METHOD_REPEAT;
        default: return XPS_SPREAD_METHOD_PAD;
    }
}

static inline XPS_TILE_MODE to_xps_tile_mode(uint32_t tag) {
    switch (tag) {
        case 1: return XPS_TILE_MODE_TILE;
        case 2: return XPS_TILE_MODE_FLIPX;
        case 3: return XPS_TILE_MODE_FLIPY;
        case 4: return XPS_TILE_MODE_FLIPXY;
        default: return XPS_TILE_MODE_NONE;
    }
}

static inline XPS_FILL_RULE to_xps_fill_rule(uint32_t tag) {
    return tag == 1 ? XPS_FILL_RULE_NONZERO : XPS_FILL_RULE_EVENODD;
}

static inline XPS_SEGMENT_TYPE to_xps_segment_type(uint32_t tag) {
    switch (tag) {
        case 1: return XPS_SEGMENT_TYPE_QUADRATIC_BEZIER;
        case 2: return XPS_SEGMENT_TYPE_BEZIER;
        default: return XPS_SEGMENT_TYPE_LINE;
    }
}

static HRESULT create_guid(
#ifdef SK_XPS_USE_DETERMINISTIC_IDS
        decltype(GUID::Data1)* nextId,
#endif
        WinXpsGuid* outGuid) {
#ifdef SK_XPS_USE_DETERMINISTIC_IDS
    *outGuid = skia_rs_win_xps_make_deterministic_guid((*nextId)++);
    return S_OK;
#else
    GUID guid = {};
    HRM(CoCreateGuid(&guid), "Could not create GUID for id.");
    *outGuid = to_win_xps_guid(guid);
    return S_OK;
#endif
}

}  // namespace

// ============================================================================
// SkXPSDevice
// ============================================================================

HRESULT SkXPSDevice::createId(wchar_t* buffer, size_t bufferSize, wchar_t sep) {
    WinXpsGuid guid;
#ifdef SK_XPS_USE_DETERMINISTIC_IDS
    HR(create_guid(&fNextId, &guid));
#else
    HR(create_guid(&guid));
#endif
    if (skia_rs_win_xps_format_guid_utf16(
                guid, static_cast<uint16_t>(sep), reinterpret_cast<uint16_t*>(buffer), bufferSize)
        < 0) {
        HRM(E_UNEXPECTED, "Could not format GUID into id.");
    }
    return S_OK;
}

SkXPSDevice::SkXPSDevice(SkISize s, SkXPS::Options opts)
        : SkClipStackDevice(SkImageInfo::MakeUnknown(s.width(), s.height()), SkSurfaceProps())
        , fCurrentPage(0)
        , fTopTypefaces(&fTypefaces)
        , fOpts(opts) {
    if (!opts.pngEncoder) {
        if (!opts.allowNoPngs) {
            SK_ABORT("Must set a PNG encoder to make XPS documents");
        }
    }
}

SkXPSDevice::~SkXPSDevice() {}

bool SkXPSDevice::beginPortfolio(SkWStream* outputStream, IXpsOMObjectFactory* factory) {
    SkASSERT(factory);
    fXpsFactory.reset(SkRefComPtr(factory));
    HRB(SkWIStream::CreateFromSkWStream(outputStream, &this->fOutputStream));
    return true;
}

bool SkXPSDevice::beginSheet(
        const SkVector& unitsPerMeter,
        const SkVector& pixelsPerMeter,
        const SkSize& trimSize,
        const SkRect* mediaBox,
        const SkRect* bleedBox,
        const SkRect* artBox,
        const SkRect* cropBox) {
    ++this->fCurrentPage;
    this->fCurrentCanvasSize = trimSize;
    this->fCurrentUnitsPerMeter = unitsPerMeter;
    this->fCurrentPixelsPerMeter = pixelsPerMeter;
    return this->createCanvasForLayer();
}

bool SkXPSDevice::createCanvasForLayer() {
    SkASSERT(fXpsFactory);
    fCurrentXpsCanvas.reset();
    HRB(fXpsFactory->CreateCanvas(&fCurrentXpsCanvas));
    return true;
}

HRESULT SkXPSDevice::createXpsThumbnail(IXpsOMPage* page,
                                        const unsigned int pageNum,
                                        IXpsOMImageResource** image) {
    SkTScopedComPtr<IXpsOMThumbnailGenerator> thumbnailGenerator;
    HRM(CoCreateInstance(
            CLSID_XpsOMThumbnailGenerator,
            nullptr,
            CLSCTX_INPROC_SERVER,
            IID_PPV_ARGS(&thumbnailGenerator)),
        "Could not create thumbnail generator.");

    WinXpsGuid guid = {};
    if (pageNum == 0) {
#ifdef SK_XPS_USE_DETERMINISTIC_IDS
        HR(create_guid(&fNextId, &guid));
#else
        HR(create_guid(&guid));
#endif
    }
    ScopedU16Buf uri(skia_rs_win_xps_thumbnail_part_uri(pageNum, guid));

    SkTScopedComPtr<IOpcPartUri> partUri;
    HRM(this->fXpsFactory->CreatePartUri(uri.wstr(), &partUri),
        "Could not create thumbnail part uri.");

    HRM(thumbnailGenerator->GenerateThumbnail(page,
                                              XPS_IMAGE_TYPE_PNG,
                                              XPS_THUMBNAIL_SIZE_LARGE,
                                              partUri.get(),
                                              image),
        "Could not generate thumbnail.");

    return S_OK;
}

HRESULT SkXPSDevice::createXpsPage(const XPS_SIZE& pageSize,
                                   IXpsOMPage** page) {
    ScopedU16Buf uri(skia_rs_win_xps_page_part_uri(this->fCurrentPage));
    SkTScopedComPtr<IOpcPartUri> partUri;
    HRM(this->fXpsFactory->CreatePartUri(uri.wstr(), &partUri),
        "Could not create page part uri.");

    // If the language is unknown, use "und" (XPS Spec 2.3.5.1).
    HRM(this->fXpsFactory->CreatePage(&pageSize,
                                      L"und",
                                      partUri.get(),
                                      page),
        "Could not create page.");

    return S_OK;
}

HRESULT SkXPSDevice::initXpsDocumentWriter(IXpsOMImageResource* image) {
    {
        ScopedU16Buf uri(skia_rs_win_xps_fixed_doc_seq_uri());
        SkTScopedComPtr<IOpcPartUri> partUri;
        HRM(this->fXpsFactory->CreatePartUri(uri.wstr(), &partUri),
            "Could not create document sequence part uri.");
        HRM(this->fXpsFactory->CreatePackageWriterOnStream(
                this->fOutputStream.get(),
                TRUE,
                XPS_INTERLEAVING_OFF,
                partUri.get(),
                nullptr,
                image,
                nullptr,
                nullptr,
                &this->fPackageWriter),
            "Could not create package writer.");
    }

    {
        ScopedU16Buf uri(skia_rs_win_xps_fixed_doc_uri());
        SkTScopedComPtr<IOpcPartUri> partUri;
        HRM(this->fXpsFactory->CreatePartUri(uri.wstr(), &partUri),
            "Could not create fixed document part uri.");
        HRM(this->fPackageWriter->StartNewDocument(partUri.get(),
                                                   nullptr,
                                                   nullptr,
                                                   nullptr,
                                                   nullptr),
            "Could not start document.");
    }

    return S_OK;
}

bool SkXPSDevice::endSheet() {
    const WinXpsSheetEndPlan plan = skia_rs_win_xps_plan_sheet_end(
            SkScalarToFloat(this->fCurrentUnitsPerMeter.fX),
            SkScalarToFloat(this->fCurrentUnitsPerMeter.fY),
            SkScalarToFloat(this->fCurrentCanvasSize.width()),
            SkScalarToFloat(this->fCurrentCanvasSize.height()));

    SkTScopedComPtr<IXpsOMCanvas> scaleCanvas;
    HRBM(this->fXpsFactory->CreateCanvas(&scaleCanvas),
         "Could not create scale canvas.");
    SkTScopedComPtr<IXpsOMVisualCollection> scaleCanvasVisuals;
    HRBM(scaleCanvas->GetVisuals(&scaleCanvasVisuals),
         "Could not get scale canvas visuals.");

    SkTScopedComPtr<IXpsOMMatrixTransform> geomToPhys;
    XPS_MATRIX rawGeomToPhys = to_xps_matrix(plan.geom_to_phys);
    HRBM(this->fXpsFactory->CreateMatrixTransform(&rawGeomToPhys, &geomToPhys),
         "Could not create geometry to physical transform.");
    HRBM(scaleCanvas->SetTransformLocal(geomToPhys.get()),
         "Could not set transform on scale canvas.");

    HRBM(scaleCanvasVisuals->Append(this->fCurrentXpsCanvas.get()),
         "Could not add base canvas to scale canvas.");

    XPS_SIZE pageSize = to_xps_size(plan.page_size);
    SkTScopedComPtr<IXpsOMPage> page;
    HRB(this->createXpsPage(pageSize, &page));

    SkTScopedComPtr<IXpsOMVisualCollection> pageVisuals;
    HRBM(page->GetVisuals(&pageVisuals), "Could not get page visuals.");
    HRBM(pageVisuals->Append(scaleCanvas.get()),
         "Could not add scale canvas to page.");

    if (nullptr == this->fPackageWriter.get()) {
        SkTScopedComPtr<IXpsOMImageResource> image;
        // Ignore return, thumbnail is completely optional.
        this->createXpsThumbnail(page.get(), 0, &image);
        HRB(this->initXpsDocumentWriter(image.get()));
    }

    HRBM(this->fPackageWriter->AddPage(page.get(),
                                       &pageSize,
                                       nullptr,
                                       nullptr,
                                       nullptr,
                                       nullptr),
         "Could not write the page.");
    this->fCurrentXpsCanvas.reset();

    return true;
}

static HRESULT subset_typeface(const SkXPSDevice::TypefaceUse& current) {
    // The CreateFontPackage API is only supported on desktop, not in UWP.
#if defined(SK_WINUWP)
    return E_NOTIMPL;
#else
    std::vector<unsigned short> keepList;
    current.glyphsUsed.forEachSetIndex([&keepList](size_t v) {
        keepList.push_back(static_cast<unsigned short>(v));
    });

    const bool isTtc = skia_rs_win_xps_subset_needs_ttc_flag(current.ttcIndex);

    unsigned char* fontPackageBufferRaw = nullptr;
    unsigned long fontPackageBufferSize = 0;
    unsigned long bytesWritten = 0;
    unsigned long result = CreateFontPackage(
            static_cast<const unsigned char*>(current.fontData->getMemoryBase()),
            static_cast<unsigned long>(current.fontData->getLength()),
            &fontPackageBufferRaw,
            &fontPackageBufferSize,
            &bytesWritten,
            TTFCFP_FLAGS_SUBSET | TTFCFP_FLAGS_GLYPHLIST | (isTtc ? TTFCFP_FLAGS_TTC : 0),
            current.ttcIndex,
            TTFCFP_SUBSET,
            0,
            0,
            0,
            keepList.data(),
            SkTo<unsigned short>(keepList.size()),
            sk_malloc_throw,
            sk_realloc_throw,
            sk_free,
            nullptr);
    AutoTMalloc<unsigned char> fontPackageBuffer(fontPackageBufferRaw);
    if (result != NO_ERROR) {
        SkDEBUGF("CreateFontPackage Error %lu", result);
        return E_UNEXPECTED;
    }

    ScopedBytes finalized;
    if (!skia_rs_win_xps_finalize_subset_font(
                fontPackageBuffer.get(), bytesWritten, current.ttcIndex, &finalized.buf)) {
        return E_UNEXPECTED;
    }

    std::unique_ptr<SkMemoryStream> newStream =
            SkMemoryStream::MakeCopy(finalized.buf.ptr, finalized.buf.len);
    SkTScopedComPtr<IStream> newIStream;
    SkIStream::CreateFromSkStream(std::move(newStream), &newIStream);

    XPS_FONT_EMBEDDING embedding;
    HRM(current.xpsFont->GetEmbeddingOption(&embedding),
        "Could not get embedding option from font.");

    SkTScopedComPtr<IOpcPartUri> partUri;
    HRM(current.xpsFont->GetPartName(&partUri),
        "Could not get part uri from font.");

    HRM(current.xpsFont->SetContent(
            newIStream.get(),
            embedding,
            partUri.get()),
        "Could not set new stream for subsetted font.");

    return S_OK;
#endif  // SK_WINUWP
}

bool SkXPSDevice::endPortfolio() {
    for (const TypefaceUse& current : *this->fTopTypefaces) {
        // Ignore return for now, if it didn't subset, let it be.
        subset_typeface(current);
    }

    if (this->fPackageWriter) {
        HRBM(this->fPackageWriter->Close(), "Could not close writer.");
    }

    return true;
}

HRESULT SkXPSDevice::createXpsTransform(const SkMatrix& matrix,
                                        IXpsOMMatrixTransform** xpsTransform) {
    float m9[9];
    matrix.get9(m9);
    WinXpsMatrix affine;
    if (!skia_rs_win_xps_matrix_as_affine(m9, &affine)) {
        *xpsTransform = nullptr;
        return S_FALSE;
    }
    XPS_MATRIX rawXpsMatrix = to_xps_matrix(affine);
    HRM(this->fXpsFactory->CreateMatrixTransform(&rawXpsMatrix, xpsTransform),
        "Could not create transform.");
    return S_OK;
}

HRESULT SkXPSDevice::createPath(IXpsOMGeometryFigure* figure,
                                IXpsOMVisualCollection* visuals,
                                IXpsOMPath** path) {
    SkTScopedComPtr<IXpsOMGeometry> geometry;
    HRM(this->fXpsFactory->CreateGeometry(&geometry),
        "Could not create geometry.");

    SkTScopedComPtr<IXpsOMGeometryFigureCollection> figureCollection;
    HRM(geometry->GetFigures(&figureCollection), "Could not get figures.");
    HRM(figureCollection->Append(figure), "Could not add figure.");

    HRM(this->fXpsFactory->CreatePath(path), "Could not create path.");
    HRM((*path)->SetGeometryLocal(geometry.get()), "Could not set geometry");
    HRM(visuals->Append(*path), "Could not add path to visuals.");
    return S_OK;
}

HRESULT SkXPSDevice::createXpsSolidColorBrush(const SkColor4f skColor,
                                              const SkAlpha alpha,
                                              IXpsOMBrush** xpsBrush) {
    XPS_COLOR xpsColor = to_xps_color(skColor);
    SkTScopedComPtr<IXpsOMSolidColorBrush> solidBrush;
    HRM(this->fXpsFactory->CreateSolidColorBrush(&xpsColor, nullptr, &solidBrush),
        "Could not create solid color brush.");
    HRM(solidBrush->SetOpacity(skia_rs_win_xps_alpha_to_opacity(alpha)),
        "Could not set opacity.");
    HRM(solidBrush->QueryInterface<IXpsOMBrush>(xpsBrush), "QI Fail.");
    return S_OK;
}

HRESULT SkXPSDevice::sideOfClamp(const SkRect& areaToFill,
                                 const XPS_RECT& imageViewBox,
                                 IXpsOMImageResource* image,
                                 IXpsOMVisualCollection* visuals) {
    SkTScopedComPtr<IXpsOMGeometryFigure> areaToFillFigure;
    HR(this->createXpsRect(areaToFill, FALSE, TRUE, &areaToFillFigure));

    SkTScopedComPtr<IXpsOMPath> areaToFillPath;
    HR(this->createPath(areaToFillFigure.get(), visuals, &areaToFillPath));

    SkTScopedComPtr<IXpsOMImageBrush> areaToFillBrush;
    HRM(this->fXpsFactory->CreateImageBrush(image,
                                            &imageViewBox,
                                            &imageViewBox,
                                            &areaToFillBrush),
        "Could not create brush for side of clamp.");
    HRM(areaToFillBrush->SetTileMode(XPS_TILE_MODE_FLIPXY),
        "Could not set tile mode for side of clamp.");
    HRM(areaToFillPath->SetFillBrushLocal(areaToFillBrush.get()),
        "Could not set brush for side of clamp");

    return S_OK;
}

HRESULT SkXPSDevice::cornerOfClamp(const SkRect& areaToFill,
                                   const SkColor4f color,
                                   IXpsOMVisualCollection* visuals) {
    SkTScopedComPtr<IXpsOMGeometryFigure> areaToFillFigure;
    HR(this->createXpsRect(areaToFill, FALSE, TRUE, &areaToFillFigure));

    SkTScopedComPtr<IXpsOMPath> areaToFillPath;
    HR(this->createPath(areaToFillFigure.get(), visuals, &areaToFillPath));

    SkTScopedComPtr<IXpsOMBrush> areaToFillBrush;
    HR(this->createXpsSolidColorBrush(color, 0xFF, &areaToFillBrush));
    HRM(areaToFillPath->SetFillBrushLocal(areaToFillBrush.get()),
        "Could not set brush for corner of clamp.");

    return S_OK;
}

HRESULT SkXPSDevice::createXpsImageBrush(
        const SkPixmap& bitmap,
        const SkMatrix& localMatrix,
        const SkTileMode (&xy)[2],
        const SkAlpha alpha,
        IXpsOMTileBrush** xpsBrush) {
    SkDynamicMemoryWStream write;
    if (!fOpts.pngEncoder) {
        HRM(E_FAIL, "No PNG encoder registered when document created.");
    }
    if (!fOpts.pngEncoder(&write, bitmap)) {
        HRM(E_FAIL, "Unable to encode bitmap as png.");
    }
    SkTScopedComPtr<IStream> read;
    HRM(SkIStream::CreateFromSkStream(write.detachAsStream(), &read),
        "Could not create stream from png data.");

    WinXpsGuid guid;
#ifdef SK_XPS_USE_DETERMINISTIC_IDS
    HR(create_guid(&fNextId, &guid));
#else
    HR(create_guid(&guid));
#endif
    ScopedU16Buf uri(skia_rs_win_xps_image_part_uri(guid));

    SkTScopedComPtr<IOpcPartUri> imagePartUri;
    HRM(this->fXpsFactory->CreatePartUri(uri.wstr(), &imagePartUri),
        "Could not create image part uri.");

    SkTScopedComPtr<IXpsOMImageResource> imageResource;
    HRM(this->fXpsFactory->CreateImageResource(
            read.get(),
            XPS_IMAGE_TYPE_PNG,
            imagePartUri.get(),
            &imageResource),
        "Could not create image resource.");

    const WinXpsImageBrushPlan plan = skia_rs_win_xps_plan_image_brush(
            bitmap.width(),
            bitmap.height(),
            static_cast<uint32_t>(xy[0]),
            static_cast<uint32_t>(xy[1]));

    XPS_RECT bitmapRect = to_xps_rect(plan.bitmap_rect);
    SkTScopedComPtr<IXpsOMImageBrush> xpsImageBrush;
    HRM(this->fXpsFactory->CreateImageBrush(imageResource.get(),
                                            &bitmapRect, &bitmapRect,
                                            &xpsImageBrush),
        "Could not create image brush.");

    const float opacity = skia_rs_win_xps_alpha_to_opacity(alpha);
    const XPS_TILE_MODE xpsTileMode = to_xps_tile_mode(plan.tile_mode);

    if (!plan.needs_clamp_canvas) {
        HRM(xpsImageBrush->SetTileMode(xpsTileMode), "Could not set image tile mode");
        HRM(xpsImageBrush->SetOpacity(opacity), "Could not set image opacity.");
        HRM(xpsImageBrush->QueryInterface(xpsBrush), "QI failed.");
    } else {
        SkTScopedComPtr<IXpsOMCanvas> brushCanvas;
        HRM(this->fXpsFactory->CreateCanvas(&brushCanvas),
            "Could not create image brush canvas.");
        SkTScopedComPtr<IXpsOMVisualCollection> brushVisuals;
        HRM(brushCanvas->GetVisuals(&brushVisuals),
            "Could not get image brush canvas visuals collection.");

        SkTScopedComPtr<IXpsOMGeometryFigure> centralFigure;
        HR(this->createXpsRect(from_ltrb_rect(plan.central_rect), FALSE, TRUE, &centralFigure));

        SkTScopedComPtr<IXpsOMPath> centralPath;
        HR(this->createPath(centralFigure.get(), brushVisuals.get(), &centralPath));
        HRM(xpsImageBrush->SetTileMode(XPS_TILE_MODE_FLIPXY),
            "Could not set tile mode for image brush central path.");
        HRM(centralPath->SetFillBrushLocal(xpsImageBrush.get()),
            "Could not set fill brush for image brush central path.");

        if (plan.has_x_clamp) {
            HR(this->sideOfClamp(from_ltrb_rect(plan.left_side.area_to_fill),
                                 to_xps_rect(plan.left_side.image_viewbox),
                                 imageResource.get(),
                                 brushVisuals.get()));
            HR(this->sideOfClamp(from_ltrb_rect(plan.right_side.area_to_fill),
                                 to_xps_rect(plan.right_side.image_viewbox),
                                 imageResource.get(),
                                 brushVisuals.get()));
        }

        if (plan.has_y_clamp) {
            HR(this->sideOfClamp(from_ltrb_rect(plan.top_side.area_to_fill),
                                 to_xps_rect(plan.top_side.image_viewbox),
                                 imageResource.get(),
                                 brushVisuals.get()));
            HR(this->sideOfClamp(from_ltrb_rect(plan.bottom_side.area_to_fill),
                                 to_xps_rect(plan.bottom_side.image_viewbox),
                                 imageResource.get(),
                                 brushVisuals.get()));
        }

        if (plan.has_corners) {
            for (int i = 0; i < 4; ++i) {
                const WinXpsClampCorner& corner = plan.corners[i];
                const SkColor4f color = bitmap.getColor4f(corner.sample_x, corner.sample_y);
                HR(this->cornerOfClamp(
                        from_ltrb_rect(corner.area_to_fill), color, brushVisuals.get()));
            }
        }

        XPS_RECT bound = to_xps_rect(plan.visual_bound);
        SkTScopedComPtr<IXpsOMVisualBrush> clampBrush;
        HRM(this->fXpsFactory->CreateVisualBrush(&bound, &bound, &clampBrush),
            "Could not create visual brush for image brush.");
        HRM(clampBrush->SetVisualLocal(brushCanvas.get()),
            "Could not set canvas on visual brush for image brush.");
        HRM(clampBrush->SetTileMode(xpsTileMode),
            "Could not set tile mode on visual brush for image brush.");
        HRM(clampBrush->SetOpacity(opacity),
            "Could not set opacity on visual brush for image brush.");

        HRM(clampBrush->QueryInterface(xpsBrush), "QI failed.");
    }

    SkTScopedComPtr<IXpsOMMatrixTransform> xpsMatrixToUse;
    HR(this->createXpsTransform(localMatrix, &xpsMatrixToUse));
    if (xpsMatrixToUse.get()) {
        HRM((*xpsBrush)->SetTransformLocal(xpsMatrixToUse.get()),
            "Could not set transform for image brush.");
    }

    return S_OK;
}

HRESULT SkXPSDevice::createXpsGradientStop(const SkColor4f skColor,
                                           const SkScalar offset,
                                           IXpsOMGradientStop** xpsGradStop) {
    XPS_COLOR gradStopXpsColor = to_xps_color(skColor);
    HRM(this->fXpsFactory->CreateGradientStop(&gradStopXpsColor,
                                              nullptr,
                                              SkScalarToFloat(offset),
                                              xpsGradStop),
        "Could not create gradient stop.");
    return S_OK;
}

HRESULT SkXPSDevice::createXpsLinearGradient(SkShaderBase::GradientInfo info,
                                             const SkAlpha alpha,
                                             const SkMatrix& localMatrix,
                                             IXpsOMMatrixTransform* xpsMatrix,
                                             IXpsOMBrush** xpsBrush) {
    float m9[9];
    localMatrix.get9(m9);
    WinXpsLinearGradientPlan plan = skia_rs_win_xps_plan_linear_gradient(
            WinXpsPoint{info.fPoint[0].fX, info.fPoint[0].fY},
            WinXpsPoint{info.fPoint[1].fX, info.fPoint[1].fY},
            info.fColorOffsets,
            static_cast<size_t>(info.fColorCount),
            m9,
            xpsMatrix != nullptr);
    ScopedF32Buf offsetsGuard(plan.offsets);

    XPS_POINT startPoint = to_xps_point(plan.start_point);
    XPS_POINT endPoint = to_xps_point(plan.end_point);

    SkTScopedComPtr<IXpsOMGradientStop> gradStop0;
    HR(createXpsGradientStop(info.fColors[0], offsetsGuard.buf.ptr[0], &gradStop0));

    SkTScopedComPtr<IXpsOMGradientStop> gradStop1;
    HR(createXpsGradientStop(info.fColors[1], offsetsGuard.buf.ptr[1], &gradStop1));

    SkTScopedComPtr<IXpsOMLinearGradientBrush> gradientBrush;
    HRM(this->fXpsFactory->CreateLinearGradientBrush(gradStop0.get(),
                                                     gradStop1.get(),
                                                     &startPoint,
                                                     &endPoint,
                                                     &gradientBrush),
        "Could not create linear gradient brush.");
    if (xpsMatrix) {
        HRM(gradientBrush->SetTransformLocal(xpsMatrix),
            "Could not set transform on linear gradient brush.");
    }

    SkTScopedComPtr<IXpsOMGradientStopCollection> gradStopCollection;
    HRM(gradientBrush->GetGradientStops(&gradStopCollection),
        "Could not get linear gradient stop collection.");
    for (int i = 2; i < info.fColorCount; ++i) {
        SkTScopedComPtr<IXpsOMGradientStop> gradStop;
        HR(createXpsGradientStop(info.fColors[i], offsetsGuard.buf.ptr[i], &gradStop));
        HRM(gradStopCollection->Append(gradStop.get()),
            "Could not add linear gradient stop.");
    }

    const uint32_t spreadTag =
            skia_rs_win_xps_spread_method(static_cast<uint32_t>(info.fTileMode));
    HRM(gradientBrush->SetSpreadMethod(to_xps_spread_method(spreadTag)),
        "Could not set spread method of linear gradient.");
    HRM(gradientBrush->SetOpacity(skia_rs_win_xps_alpha_to_opacity(alpha)),
        "Could not set opacity of linear gradient brush.");
    HRM(gradientBrush->QueryInterface<IXpsOMBrush>(xpsBrush), "QI failed");

    return S_OK;
}

HRESULT SkXPSDevice::createXpsRadialGradient(SkShaderBase::GradientInfo info,
                                             const SkAlpha alpha,
                                             const SkMatrix& localMatrix,
                                             IXpsOMMatrixTransform* xpsMatrix,
                                             IXpsOMBrush** xpsBrush) {
    SkTScopedComPtr<IXpsOMGradientStop> gradStop0;
    HR(createXpsGradientStop(info.fColors[0], info.fColorOffsets[0], &gradStop0));

    SkTScopedComPtr<IXpsOMGradientStop> gradStop1;
    HR(createXpsGradientStop(info.fColors[1], info.fColorOffsets[1], &gradStop1));

    float m9[9];
    localMatrix.get9(m9);
    const WinXpsRadialGradientPlan plan = skia_rs_win_xps_plan_radial_gradient(
            WinXpsPoint{info.fPoint[0].fX, info.fPoint[0].fY},
            SkScalarToFloat(info.fRadius[0]),
            m9,
            xpsMatrix != nullptr);

    XPS_POINT centerPoint = to_xps_point(plan.center_point);
    XPS_POINT gradientOrigin = to_xps_point(plan.gradient_origin);
    XPS_SIZE radiiSizes = to_xps_size(plan.radii);

    SkTScopedComPtr<IXpsOMRadialGradientBrush> gradientBrush;
    HRM(this->fXpsFactory->CreateRadialGradientBrush(gradStop0.get(),
                                                     gradStop1.get(),
                                                     &centerPoint,
                                                     &gradientOrigin,
                                                     &radiiSizes,
                                                     &gradientBrush),
        "Could not create radial gradient brush.");
    if (xpsMatrix) {
        HRM(gradientBrush->SetTransformLocal(xpsMatrix),
            "Could not set transform on radial gradient brush.");
    }

    SkTScopedComPtr<IXpsOMGradientStopCollection> gradStopCollection;
    HRM(gradientBrush->GetGradientStops(&gradStopCollection),
        "Could not get radial gradient stop collection.");
    for (int i = 2; i < info.fColorCount; ++i) {
        SkTScopedComPtr<IXpsOMGradientStop> gradStop;
        HR(createXpsGradientStop(info.fColors[i], info.fColorOffsets[i], &gradStop));
        HRM(gradStopCollection->Append(gradStop.get()),
            "Could not add radial gradient stop.");
    }

    const uint32_t spreadTag =
            skia_rs_win_xps_spread_method(static_cast<uint32_t>(info.fTileMode));
    HRM(gradientBrush->SetSpreadMethod(to_xps_spread_method(spreadTag)),
        "Could not set spread method of radial gradient.");
    HRM(gradientBrush->SetOpacity(skia_rs_win_xps_alpha_to_opacity(alpha)),
        "Could not set opacity of radial gradient brush.");
    HRM(gradientBrush->QueryInterface<IXpsOMBrush>(xpsBrush), "QI failed.");

    return S_OK;
}

HRESULT SkXPSDevice::createXpsBrush(const SkPaint& skPaint,
                                    IXpsOMBrush** brush,
                                    const SkMatrix* parentTransform) {
    const SkShader* shader = skPaint.getShader();
    if (nullptr == shader) {
        HR(this->createXpsSolidColorBrush(skPaint.getColor4f(), 0xFF, brush));
        return S_OK;
    }

    auto shaderBase = as_SB(shader);
    if (shaderBase->type() == SkShaderBase::ShaderType::kColor) {
        auto colorShader = static_cast<const SkColorShader*>(shader);
        HR(this->createXpsSolidColorBrush(colorShader->color(), skPaint.getAlpha(), brush));
        return S_OK;
    } else if (shaderBase->asGradient() != SkShaderBase::GradientType::kNone) {
        SkShaderBase::GradientInfo info;
        SkShaderBase::GradientType gradientType = shaderBase->asGradient(&info);
        if (info.fColorCount == 0) {
            HR(this->createXpsSolidColorBrush(skPaint.getColor4f(), 0xFF, brush));
            return S_OK;
        }

        SkMatrix localMatrix;
        AutoTArray<SkColor4f> colors(info.fColorCount);
        AutoTArray<SkScalar> colorOffsets(info.fColorCount);
        info.fColors = colors.get();
        info.fColorOffsets = colorOffsets.get();
        shaderBase->asGradient(&info, &localMatrix);

        if (1 == info.fColorCount) {
            HR(this->createXpsSolidColorBrush(info.fColors[0], skPaint.getAlpha(), brush));
            return S_OK;
        }

        if (parentTransform) {
            localMatrix.preConcat(*parentTransform);
        }
        SkTScopedComPtr<IXpsOMMatrixTransform> xpsMatrixToUse;
        HR(this->createXpsTransform(localMatrix, &xpsMatrixToUse));

        if (gradientType == SkShaderBase::GradientType::kLinear) {
            HR(this->createXpsLinearGradient(
                    info, skPaint.getAlpha(), localMatrix, xpsMatrixToUse.get(), brush));
            return S_OK;
        }
        if (gradientType == SkShaderBase::GradientType::kRadial) {
            HR(this->createXpsRadialGradient(
                    info, skPaint.getAlpha(), localMatrix, xpsMatrixToUse.get(), brush));
            return S_OK;
        }
    }

    SkBitmap outTexture;
    SkMatrix outMatrix;
    SkTileMode xy[2];
    SkImage* image = shader->isAImage(&outMatrix, xy);
    if (image && image->asLegacyBitmap(&outTexture)) {
        if (parentTransform) {
            outMatrix.postConcat(*parentTransform);
        }

        SkTScopedComPtr<IXpsOMTileBrush> tileBrush;
        HR(this->createXpsImageBrush(
                outTexture.pixmap(), outMatrix, xy, skPaint.getAlpha(), &tileBrush));
        HRM(tileBrush->QueryInterface<IXpsOMBrush>(brush), "QI failed.");
    } else {
        HR(this->createXpsSolidColorBrush(skPaint.getColor4f(), 0xFF, brush));
    }
    return S_OK;
}

HRESULT SkXPSDevice::createXpsRect(const SkRect& rect, BOOL stroke, BOOL fill,
                                   IXpsOMGeometryFigure** xpsRect) {
    const WinXpsQuadData data =
            skia_rs_win_xps_build_rect_data(to_ltrb_rect(rect), stroke != FALSE, fill != FALSE);
    XPS_POINT startPoint = to_xps_point(data.start_point);
    HRM(this->fXpsFactory->CreateGeometryFigure(&startPoint, xpsRect),
        "Could not create quad geometry figure.");

    XPS_SEGMENT_TYPE segmentTypes[3] = {
        XPS_SEGMENT_TYPE_LINE,
        XPS_SEGMENT_TYPE_LINE,
        XPS_SEGMENT_TYPE_LINE,
    };
    BOOL segmentStrokes[3] = { stroke, stroke, stroke };
    HRM((*xpsRect)->SetSegments(3, 6, segmentTypes, data.segment_data, segmentStrokes),
        "Could not add segment data to quad.");
    HRM((*xpsRect)->SetIsClosed(data.is_closed ? TRUE : FALSE), "Could not set quad close.");
    HRM((*xpsRect)->SetIsFilled(data.is_filled ? TRUE : FALSE), "Could not set quad fill.");
    return S_OK;
}

HRESULT SkXPSDevice::createXpsQuad(const SkPoint (&points)[4],
                                   BOOL stroke, BOOL fill,
                                   IXpsOMGeometryFigure** xpsQuad) {
    WinXpsPoint pts[4] = {
        { points[0].fX, points[0].fY },
        { points[1].fX, points[1].fY },
        { points[2].fX, points[2].fY },
        { points[3].fX, points[3].fY },
    };
    const WinXpsQuadData data =
            skia_rs_win_xps_build_quad_data(pts, stroke != FALSE, fill != FALSE);

    XPS_POINT startPoint = to_xps_point(data.start_point);
    HRM(this->fXpsFactory->CreateGeometryFigure(&startPoint, xpsQuad),
        "Could not create quad geometry figure.");

    XPS_SEGMENT_TYPE segmentTypes[3] = {
        XPS_SEGMENT_TYPE_LINE,
        XPS_SEGMENT_TYPE_LINE,
        XPS_SEGMENT_TYPE_LINE,
    };
    BOOL segmentStrokes[3] = { stroke, stroke, stroke };
    HRM((*xpsQuad)->SetSegments(3, 6, segmentTypes, data.segment_data, segmentStrokes),
        "Could not add segment data to quad.");
    HRM((*xpsQuad)->SetIsClosed(data.is_closed ? TRUE : FALSE), "Could not set quad close.");
    HRM((*xpsQuad)->SetIsFilled(data.is_filled ? TRUE : FALSE), "Could not set quad fill.");
    return S_OK;
}

void SkXPSDevice::drawPoints(SkCanvas::PointMode, SkSpan<const SkPoint>, const SkPaint&) {
    // TODO
}

void SkXPSDevice::drawVertices(const SkVertices*, sk_sp<SkBlender>, const SkPaint&, bool) {
    // TODO
}

void SkXPSDevice::drawMesh(const SkMesh&, sk_sp<SkBlender>, const SkPaint&) {
    // TODO
}

void SkXPSDevice::drawPaint(const SkPaint& origPaint) {
    const SkRect r = SkRect::MakeSize(this->fCurrentCanvasSize);

    // If trying to paint with a stroke, ignore that and fill.
    SkTCopyOnFirstWrite<SkPaint> paint(origPaint);
    if (paint->getStyle() != SkPaint::kFill_Style) {
        paint.writable()->setStyle(SkPaint::kFill_Style);
    }

    this->internalDrawRect(r, false, *paint);
}

void SkXPSDevice::drawRect(const SkRect& r, const SkPaint& paint) {
    this->internalDrawRect(r, true, paint);
}

void SkXPSDevice::drawRRect(const SkRRect& rr, const SkPaint& paint) {
    this->drawPath(SkPath::RRect(rr), paint);
}

void SkXPSDevice::internalDrawRect(const SkRect& r,
                                   bool transformRect,
                                   const SkPaint& paint) {
    if (skia_rs_win_xps_should_skip_draw(
                this->isClipEmpty(), paint.getAlpha(), paint.isSrcOver())) {
        return;
    }

    if (skia_rs_win_xps_rect_must_be_pathed(
                paint.getPathEffect() != nullptr,
                paint.getMaskFilter() != nullptr,
                static_cast<uint32_t>(paint.getStyle()),
                SkScalarToFloat(paint.getStrokeWidth()),
                static_cast<uint32_t>(paint.getStrokeJoin()),
                SkScalarToFloat(paint.getStrokeMiter()),
                this->localToDevice().hasPerspective())) {
        this->drawPath(SkPath::Rect(r), paint);
        return;
    }

    SkTScopedComPtr<IXpsOMPath> shadedPath;
    HRVM(this->fXpsFactory->CreatePath(&shadedPath),
         "Could not create shaded path for rect.");

    SkTScopedComPtr<IXpsOMGeometry> shadedGeometry;
    HRVM(this->fXpsFactory->CreateGeometry(&shadedGeometry),
         "Could not create shaded geometry for rect.");

    HRVM(shadedPath->SetGeometryLocal(shadedGeometry.get()),
         "Could not set shaded geometry for rect.");

    BOOL fill = FALSE;
    BOOL stroke = FALSE;
    HRV(this->shadePath(shadedPath.get(), paint, this->localToDevice(), &fill, &stroke));

    bool xpsTransformsPath = true;
    if (transformRect && xpsTransformsPath) {
        SkTScopedComPtr<IXpsOMMatrixTransform> xpsTransform;
        HRV(this->createXpsTransform(this->localToDevice(), &xpsTransform));
        if (xpsTransform.get()) {
            HRVM(shadedGeometry->SetTransformLocal(xpsTransform.get()),
                 "Could not set transform for rect.");
        } else {
            xpsTransformsPath = false;
        }
    }

    SkTScopedComPtr<IXpsOMGeometryFigure> rectFigure;
    {
        float m9[9];
        this->localToDevice().get9(m9);
        WinXpsPoint rustPts[4];
        skia_rs_win_xps_internal_draw_rect_points(
                to_ltrb_rect(r), transformRect, xpsTransformsPath, m9, rustPts);
        SkPoint points[4] = {
            { rustPts[0].x, rustPts[0].y },
            { rustPts[1].x, rustPts[1].y },
            { rustPts[2].x, rustPts[2].y },
            { rustPts[3].x, rustPts[3].y },
        };
        HRV(this->createXpsQuad(points, stroke, fill, &rectFigure));
    }

    SkTScopedComPtr<IXpsOMGeometryFigureCollection> shadedFigures;
    HRVM(shadedGeometry->GetFigures(&shadedFigures),
         "Could not get shaded figures for rect.");
    HRVM(shadedFigures->Append(rectFigure.get()),
         "Could not add shaded figure for rect.");

    HRV(this->clip(shadedPath.get()));

    SkTScopedComPtr<IXpsOMVisualCollection> currentVisuals;
    HRVM(this->fCurrentXpsCanvas->GetVisuals(&currentVisuals),
         "Could not get current visuals for rect.");
    HRVM(currentVisuals->Append(shadedPath.get()),
         "Could not add rect to current visuals.");
}

HRESULT SkXPSDevice::addXpsPathGeometry(
        IXpsOMGeometryFigureCollection* xpsFigures,
        BOOL stroke, BOOL fill, const SkPath& path) {
    ScopedPathBuilder builder(
            skia_rs_win_xps_path_builder_create(stroke != FALSE, fill != FALSE));

    SkPath::Iter iter(path, true);
    SkPoint points[4];
    SkPath::Verb verb;
    while ((verb = iter.next(points)) != SkPath::kDone_Verb) {
        switch (verb) {
            case SkPath::kMove_Verb:
                skia_rs_win_xps_path_builder_move_to(builder.ptr, points[0].fX, points[0].fY);
                break;
            case SkPath::kLine_Verb:
                skia_rs_win_xps_path_builder_line_to(
                        builder.ptr, points[1].fX, points[1].fY, iter.isCloseLine());
                break;
            case SkPath::kQuad_Verb:
                skia_rs_win_xps_path_builder_quad_to(
                        builder.ptr, points[1].fX, points[1].fY, points[2].fX, points[2].fY);
                break;
            case SkPath::kCubic_Verb:
                skia_rs_win_xps_path_builder_cubic_to(builder.ptr,
                                                      points[1].fX, points[1].fY,
                                                      points[2].fX, points[2].fY,
                                                      points[3].fX, points[3].fY);
                break;
            case SkPath::kConic_Verb:
                skia_rs_win_xps_path_builder_conic_to(builder.ptr,
                                                      points[0].fX, points[0].fY,
                                                      points[1].fX, points[1].fY,
                                                      points[2].fX, points[2].fY,
                                                      iter.conicWeight());
                break;
            case SkPath::kClose_Verb:
                skia_rs_win_xps_path_builder_close(builder.ptr);
                break;
            default:
                SkDEBUGFAIL("unexpected verb");
                break;
        }
    }

    const size_t figCount = skia_rs_win_xps_path_builder_finish(builder.ptr);
    SkTDArray<XPS_SEGMENT_TYPE> segmentTypes;
    SkTDArray<BOOL> segmentStrokes;

    for (size_t i = 0; i < figCount; ++i) {
        WinXpsFigureView view;
        if (!skia_rs_win_xps_path_builder_figure_view(builder.ptr, i, &view)) {
            continue;
        }
        XPS_POINT startPoint = to_xps_point(view.start_point);
        SkTScopedComPtr<IXpsOMGeometryFigure> xpsFigure;
        HRM(this->fXpsFactory->CreateGeometryFigure(&startPoint, &xpsFigure),
            "Could not create path geometry figure.");

        if (view.has_segments) {
            segmentTypes.clear();
            segmentStrokes.clear();
            segmentTypes.reserve(view.segment_count);
            segmentStrokes.reserve(view.segment_count);
            for (size_t s = 0; s < view.segment_count; ++s) {
                segmentTypes.push_back(to_xps_segment_type(
                        skia_rs_win_xps_path_builder_segment_type(builder.ptr, i, s)));
                segmentStrokes.push_back(
                        skia_rs_win_xps_path_builder_segment_stroke(builder.ptr, i, s)
                                ? TRUE
                                : FALSE);
            }
            HRM(xpsFigure->SetSegments(static_cast<UINT32>(view.segment_count),
                                       static_cast<UINT32>(view.segment_data_len),
                                       segmentTypes.begin(),
                                       view.segment_data_ptr,
                                       segmentStrokes.begin()),
                "Could not set path segments.");
        }

        HRM(xpsFigure->SetIsClosed(view.is_closed ? TRUE : FALSE),
            "Could not set path closed.");
        HRM(xpsFigure->SetIsFilled(view.is_filled ? TRUE : FALSE),
            "Could not set path fill.");
        HRM(xpsFigures->Append(xpsFigure.get()), "Could not add path to geometry.");
    }

    return S_OK;
}

void SkXPSDevice::convertToPpm(const SkMaskFilter* filter,
                               SkMatrix* matrix,
                               SkVector* ppuScale,
                               const SkIRect& clip, SkIRect* clipIRect) {
    float m9[9];
    matrix->get9(m9);
    const WinXpsPpmPlan plan = skia_rs_win_xps_convert_to_ppm(
            SkScalarToFloat(fCurrentPixelsPerMeter.fX),
            SkScalarToFloat(fCurrentPixelsPerMeter.fY),
            SkScalarToFloat(fCurrentUnitsPerMeter.fX),
            SkScalarToFloat(fCurrentUnitsPerMeter.fY),
            m9,
            WinXpsIRect{clip.fLeft, clip.fTop, clip.fRight, clip.fBottom});

    ppuScale->set(plan.ppu_scale_x, plan.ppu_scale_y);
    matrix->set9(plan.scaled_matrix);
    clipIRect->setLTRB(plan.clip_irect.left,
                       plan.clip_irect.top,
                       plan.clip_irect.right,
                       plan.clip_irect.bottom);
}

HRESULT SkXPSDevice::applyMask(const SkMask& mask,
                               const SkVector& ppuScale,
                               IXpsOMPath* shadedPath) {
    SkTScopedComPtr<IXpsOMGeometry> shadedGeometry;
    HRM(shadedPath->GetGeometry(&shadedGeometry),
        "Could not get mask shaded geometry.");

    SkTScopedComPtr<IXpsOMGeometryFigureCollection> shadedFigures;
    HRM(shadedGeometry->GetFigures(&shadedFigures),
        "Could not get mask shaded figures.");

    float m9[9];
    skia_rs_win_xps_mask_brush_matrix(
            mask.fBounds.fLeft,
            mask.fBounds.fTop,
            SkScalarToFloat(ppuScale.fX),
            SkScalarToFloat(ppuScale.fY),
            m9);
    SkMatrix m;
    m.set9(m9);

    SkTileMode xy[2] = { static_cast<SkTileMode>(3), static_cast<SkTileMode>(3) };

    SkASSERT(mask.fFormat == SkMask::kA8_Format);
    SkPixmap pm(SkImageInfo::MakeA8(mask.fBounds.width(), mask.fBounds.height()),
                mask.fImage, mask.fRowBytes);

    SkTScopedComPtr<IXpsOMTileBrush> maskBrush;
    HR(this->createXpsImageBrush(pm, m, xy, 0xFF, &maskBrush));
    HRM(shadedPath->SetOpacityMaskBrushLocal(maskBrush.get()),
        "Could not set mask.");

    const SkRect universeRect = SkRect::MakeLTRB(
            0, 0, this->fCurrentCanvasSize.fWidth, this->fCurrentCanvasSize.fHeight);
    SkTScopedComPtr<IXpsOMGeometryFigure> shadedFigure;
    HRM(this->createXpsRect(universeRect, FALSE, TRUE, &shadedFigure),
        "Could not create mask shaded figure.");
    HRM(shadedFigures->Append(shadedFigure.get()),
        "Could not add mask shaded figure.");

    HR(this->clip(shadedPath));

    SkTScopedComPtr<IXpsOMVisualCollection> currentVisuals;
    HRM(this->fCurrentXpsCanvas->GetVisuals(&currentVisuals),
        "Could not get mask current visuals.");
    HRM(currentVisuals->Append(shadedPath),
        "Could not add masked shaded path to current visuals.");

    return S_OK;
}

HRESULT SkXPSDevice::shadePath(IXpsOMPath* shadedPath,
                               const SkPaint& shaderPaint,
                               const SkMatrix& matrix,
                               BOOL* fill, BOOL* stroke) {
    const WinXpsShadePathPlan plan = skia_rs_win_xps_plan_shade_path(
            static_cast<uint32_t>(shaderPaint.getStyle()),
            SkScalarToFloat(shaderPaint.getStrokeWidth()),
            static_cast<uint32_t>(shaderPaint.getStrokeCap()),
            static_cast<uint32_t>(shaderPaint.getStrokeJoin()),
            SkScalarToFloat(shaderPaint.getStrokeMiter()));

    *fill = FALSE;
    *stroke = FALSE;

    if (plan.has_fill) {
        *fill = TRUE;
        SkTScopedComPtr<IXpsOMBrush> fillBrush;
        HR(this->createXpsBrush(shaderPaint, &fillBrush, &matrix));
        HRM(shadedPath->SetFillBrushLocal(fillBrush.get()),
            "Could not set fill for shaded path.");
    }

    if (plan.has_stroke) {
        *stroke = TRUE;
        SkTScopedComPtr<IXpsOMBrush> strokeBrush;
        HR(this->createXpsBrush(shaderPaint, &strokeBrush, &matrix));
        HRM(shadedPath->SetStrokeBrushLocal(strokeBrush.get()),
            "Could not set stroke brush for shaded path.");
        HRM(shadedPath->SetStrokeThickness(plan.stroke_thickness),
            "Could not set shaded path stroke thickness.");

        if (plan.is_hairline) {
            // XPS hair width is a hack (XPS Spec 11.6.12).
            SkTScopedComPtr<IXpsOMDashCollection> dashes;
            HRM(shadedPath->GetStrokeDashes(&dashes),
                "Could not set dashes for shaded path.");
            XPS_DASH dash = { plan.hairline_dash.length, plan.hairline_dash.gap };
            HRM(dashes->Append(&dash), "Could not add dashes to shaded path.");
            HRM(shadedPath->SetStrokeDashOffset(plan.hairline_dash_offset),
                "Could not set dash offset for shaded path.");
        }
    }
    return S_OK;
}

void SkXPSDevice::drawPath(const SkPath& platonicPath,
                           const SkPaint& origPaint) {
    bool pathIsMutable = false;
    SkTCopyOnFirstWrite<SkPaint> paint(origPaint);

    if (skia_rs_win_xps_should_skip_draw(
                this->isClipEmpty(), paint->getAlpha(), paint->isSrcOver())) {
        return;
    }

    SkPath modifiedPath;
    const bool paintHasPathEffect =
            paint->getPathEffect() || paint->getStyle() != SkPaint::kFill_Style;

    SkMatrix matrix = this->localToDevice();
    SkPath* skeletalPath = const_cast<SkPath*>(&platonicPath);

    SkPath* fillablePath = skeletalPath;
    if (paintHasPathEffect) {
        if (!pathIsMutable) {
            fillablePath = &modifiedPath;
            pathIsMutable = true;
        }
        SkPathBuilder builder;
        bool fill = skpathutils::FillPathWithPaint(*skeletalPath, *paint, &builder);
        *fillablePath = builder.detach();

        SkPaint* writablePaint = paint.writable();
        writablePaint->setPathEffect(nullptr);
        if (fill) {
            writablePaint->setStyle(SkPaint::kFill_Style);
        } else {
            writablePaint->setStyle(SkPaint::kStroke_Style);
            writablePaint->setStrokeWidth(0);
        }
    }

    SkTScopedComPtr<IXpsOMPath> shadedPath;
    HRVM(this->fXpsFactory->CreatePath(&shadedPath),
         "Could not create shaded path for path.");

    SkTScopedComPtr<IXpsOMGeometry> shadedGeometry;
    HRVM(this->fXpsFactory->CreateGeometry(&shadedGeometry),
         "Could not create shaded geometry for path.");

    HRVM(shadedPath->SetGeometryLocal(shadedGeometry.get()),
         "Could not add the shaded geometry to shaded path.");

    SkMaskFilter* filter = paint->getMaskFilter();
    if (filter) {
        if (paint->getStyle() != SkPaint::kFill_Style) {
            paint.writable()->setStyle(SkPaint::kFill_Style);
        }
    }

    BOOL fill;
    BOOL stroke;
    HRV(this->shadePath(shadedPath.get(), *paint, this->localToDevice(), &fill, &stroke));

    if (filter) {
        SkIRect clipIRect;
        SkVector ppuScale;
        this->convertToPpm(filter, &matrix, &ppuScale, this->devClipBounds(), &clipIRect);

        SkPath* pixelPath = pathIsMutable ? fillablePath : &modifiedPath;
        *pixelPath = fillablePath->makeTransform(matrix);
        auto pixelRaw = SkPathPriv::Raw(*pixelPath, SkResolveConvexity::kYes);
        if (!pixelRaw) {
            return;
        }

        SkMask* mask = nullptr;
        SkASSERT(SkPaint::kFill_Style == paint->getStyle() ||
                 (SkPaint::kStroke_Style == paint->getStyle() && 0 == paint->getStrokeWidth()));
        SkStrokeRec::InitStyle style = (SkPaint::kFill_Style == paint->getStyle())
                                            ? SkStrokeRec::kFill_InitStyle
                                            : SkStrokeRec::kHairline_InitStyle;
        SkMaskBuilder rasteredMask;
        if (skcpu::DrawToMask(*pixelRaw,
                              clipIRect,
                              filter,
                              &matrix,
                              &rasteredMask,
                              SkMaskBuilder::kComputeBoundsAndRenderImage_CreateMode,
                              style)) {
            SkAutoMaskFreeImage rasteredAmi(rasteredMask.image());
            mask = &rasteredMask;

            SkMaskBuilder filteredMask;
            if (as_MFB(filter)->filterMask(&filteredMask, rasteredMask, matrix, nullptr)) {
                mask = &filteredMask;
            }
            SkAutoMaskFreeImage filteredAmi(filteredMask.image());

            HRV(this->applyMask(*mask, ppuScale, shadedPath.get()));
        }
        return;
    }

    SkTScopedComPtr<IXpsOMGeometryFigureCollection> shadedFigures;
    HRVM(shadedGeometry->GetFigures(&shadedFigures),
         "Could not get shaded figures for shaded path.");

    const WinXpsFillRulePlan fillPlan =
            skia_rs_win_xps_plan_fill_rule(static_cast<uint32_t>(fillablePath->getFillType()));
    if (!fillPlan.valid) {
        SkDEBUGFAIL("Unknown SkPath::FillType.");
    }

    SkPath* xpsCompatiblePath = fillablePath;
    if (fillPlan.needs_simplify) {
        if (!pathIsMutable) {
            xpsCompatiblePath = &modifiedPath;
            pathIsMutable = true;
        }
        if (!Simplify(*fillablePath, xpsCompatiblePath)) {
            SkDEBUGF("Could not simplify inverse winding path.");
            return;
        }
    }

    if (fillPlan.needs_universe_flip) {
        const SkRect universe = SkRect::MakeLTRB(
                0, 0, this->fCurrentCanvasSize.fWidth, this->fCurrentCanvasSize.fHeight);
        SkTScopedComPtr<IXpsOMGeometryFigure> addOneFigure;
        HRV(this->createXpsRect(universe, FALSE, TRUE, &addOneFigure));
        HRVM(shadedFigures->Append(addOneFigure.get()),
             "Could not add even-odd flip figure to shaded path.");
    }

    HRVM(shadedGeometry->SetFillRule(to_xps_fill_rule(fillPlan.fill_rule)),
         "Could not set fill rule for shaded path.");

    bool xpsTransformsPath = fillPlan.xps_transforms_path;
    if (xpsTransformsPath) {
        SkTScopedComPtr<IXpsOMMatrixTransform> xpsTransform;
        HRV(this->createXpsTransform(matrix, &xpsTransform));
        if (xpsTransform.get()) {
            HRVM(shadedGeometry->SetTransformLocal(xpsTransform.get()),
                 "Could not set transform on shaded path.");
        } else {
            xpsTransformsPath = false;
        }
    }

    SkPath* devicePath = xpsCompatiblePath;
    if (!xpsTransformsPath) {
        devicePath = pathIsMutable ? xpsCompatiblePath : &modifiedPath;
        *devicePath = xpsCompatiblePath->makeTransform(matrix);
    }
    HRV(this->addXpsPathGeometry(shadedFigures.get(), stroke, fill, *devicePath));

    HRV(this->clip(shadedPath.get()));

    SkTScopedComPtr<IXpsOMVisualCollection> currentVisuals;
    HRVM(this->fCurrentXpsCanvas->GetVisuals(&currentVisuals),
         "Could not get current visuals for shaded path.");
    HRVM(currentVisuals->Append(shadedPath.get()),
         "Could not add shaded path to current visuals.");
}

HRESULT SkXPSDevice::clip(IXpsOMVisual* xpsVisual) {
    if (this->cs().isWideOpen()) {
        return S_OK;
    }
    SkPath clipPath = SkClipStack_AsPath(this->cs());
    return this->clipToPath(xpsVisual, clipPath, XPS_FILL_RULE_EVENODD);
}

HRESULT SkXPSDevice::clipToPath(IXpsOMVisual* xpsVisual,
                                const SkPath& clipPath,
                                XPS_FILL_RULE fillRule) {
    SkTScopedComPtr<IXpsOMGeometry> clipGeometry;
    HRM(this->fXpsFactory->CreateGeometry(&clipGeometry),
        "Could not create clip geometry.");

    SkTScopedComPtr<IXpsOMGeometryFigureCollection> clipFigures;
    HRM(clipGeometry->GetFigures(&clipFigures),
        "Could not get the clip figures.");

    HR(this->addXpsPathGeometry(clipFigures.get(), FALSE, TRUE, clipPath));

    HRM(clipGeometry->SetFillRule(fillRule), "Could not set fill rule.");
    HRM(xpsVisual->SetClipGeometryLocal(clipGeometry.get()),
        "Could not set clip geometry.");
    return S_OK;
}

HRESULT SkXPSDevice::CreateTypefaceUse(const SkFont& font,
                                       TypefaceUse** typefaceUse) {
    SkTypeface* typeface = font.getTypeface();
    const SkTypefaceID typefaceID = typeface->uniqueID();
    for (TypefaceUse& current : *this->fTopTypefaces) {
        if (current.typefaceId == typefaceID) {
            *typefaceUse = &current;
            return S_OK;
        }
    }

    XPS_FONT_EMBEDDING embedding = XPS_FONT_EMBEDDING_RESTRICTED;

    SkTScopedComPtr<IStream> fontStream;
    int ttcIndex = 0;
    std::unique_ptr<SkStreamAsset> fontData = typeface->openStream(&ttcIndex);
    if (!fontData) {
        return E_NOTIMPL;
    }
    HRM(SkIStream::CreateFromSkStream(fontData->duplicate(), &fontStream),
        "Could not create font stream.");

    WinXpsGuid guid;
#ifdef SK_XPS_USE_DETERMINISTIC_IDS
    HR(create_guid(&fNextId, &guid));
#else
    HR(create_guid(&guid));
#endif
    ScopedU16Buf uri(skia_rs_win_xps_font_part_uri(guid));

    SkTScopedComPtr<IOpcPartUri> partUri;
    HRM(this->fXpsFactory->CreatePartUri(uri.wstr(), &partUri),
        "Could not create font resource part uri.");

    SkTScopedComPtr<IXpsOMFontResource> xpsFontResource;
    HRM(this->fXpsFactory->CreateFontResource(fontStream.get(),
                                              embedding,
                                              partUri.get(),
                                              FALSE,
                                              &xpsFontResource),
        "Could not create font resource.");

    const int normalizedTtcIndex = skia_rs_win_xps_normalize_ttc_index(
            static_cast<const uint8_t*>(fontData->getMemoryBase()),
            fontData->getLength(),
            ttcIndex);

    int glyphCount = typeface->countGlyphs();

    TypefaceUse& newTypefaceUse = this->fTopTypefaces->emplace_back(
            typefaceID,
            normalizedTtcIndex,
            std::move(fontData),
            std::move(xpsFontResource),
            glyphCount);

    *typefaceUse = &newTypefaceUse;
    return S_OK;
}

HRESULT SkXPSDevice::AddGlyphs(IXpsOMObjectFactory* xpsFactory,
                               IXpsOMCanvas* canvas,
                               const TypefaceUse* font,
                               LPCWSTR text,
                               XPS_GLYPH_INDEX* xpsGlyphs,
                               UINT32 xpsGlyphsLen,
                               XPS_POINT* origin,
                               FLOAT fontSize,
                               XPS_STYLE_SIMULATION sims,
                               const SkMatrix& transform,
                               const SkPaint& paint) {
    SkTScopedComPtr<IXpsOMGlyphs> glyphs;
    HRM(xpsFactory->CreateGlyphs(font->xpsFont.get(), &glyphs), "Could not create glyphs.");
    HRM(glyphs->SetFontFaceIndex(font->ttcIndex), "Could not set glyph font face index.");

    float m9[9];
    transform.get9(m9);
    const WinXpsAddGlyphsPlan plan =
            skia_rs_win_xps_plan_add_glyphs(WinXpsPoint{origin->x, origin->y}, m9);

    origin->x = plan.origin.x;
    origin->y = plan.origin.y;
    const bool useCanvasForClip = plan.use_canvas_for_clip;

    if (plan.has_affine_transform) {
        XPS_MATRIX rawMat = to_xps_matrix(plan.affine_transform);
        SkTScopedComPtr<IXpsOMMatrixTransform> xpsMatrixToUse;
        HRM(this->fXpsFactory->CreateMatrixTransform(&rawMat, &xpsMatrixToUse),
            "Could not create transform.");
        HRM(glyphs->SetTransformLocal(xpsMatrixToUse.get()),
            "Could not set transform matrix.");
    } else if (!transform.isTranslate()) {
        SkDEBUGFAIL("Attempt to add glyphs in perspective.");
    }

    SkTScopedComPtr<IXpsOMGlyphsEditor> glyphsEditor;
    HRM(glyphs->GetGlyphsEditor(&glyphsEditor), "Could not get glyph editor.");

    if (text) {
        HRM(glyphsEditor->SetUnicodeString(text), "Could not set unicode string.");
    }
    if (xpsGlyphs) {
        HRM(glyphsEditor->SetGlyphIndices(xpsGlyphsLen, xpsGlyphs), "Could not set glyphs.");
    }
    HRM(glyphsEditor->ApplyEdits(), "Could not apply glyph edits.");

    SkTScopedComPtr<IXpsOMBrush> xpsFillBrush;
    HR(this->createXpsBrush(
            paint, &xpsFillBrush, plan.pass_transform_to_brush ? &transform : nullptr));
    HRM(glyphs->SetFillBrushLocal(xpsFillBrush.get()), "Could not set fill brush.");
    HRM(glyphs->SetOrigin(origin), "Could not set glyph origin.");
    HRM(glyphs->SetFontRenderingEmSize(fontSize), "Could not set font size.");
    HRM(glyphs->SetStyleSimulations(sims), "Could not set style simulations.");

    SkTScopedComPtr<IXpsOMVisualCollection> visuals;
    HRM(canvas->GetVisuals(&visuals), "Could not get glyph canvas visuals.");

    if (!useCanvasForClip) {
        HR(this->clip(glyphs.get()));
        HRM(visuals->Append(glyphs.get()), "Could not add glyphs to canvas.");
    } else {
        SkTScopedComPtr<IXpsOMCanvas> glyphCanvas;
        HRM(this->fXpsFactory->CreateCanvas(&glyphCanvas),
            "Could not create glyph canvas.");

        SkTScopedComPtr<IXpsOMVisualCollection> glyphCanvasVisuals;
        HRM(glyphCanvas->GetVisuals(&glyphCanvasVisuals),
            "Could not get glyph visuals collection.");

        HRM(glyphCanvasVisuals->Append(glyphs.get()), "Could not add glyphs to page.");
        HR(this->clip(glyphCanvas.get()));
        HRM(visuals->Append(glyphCanvas.get()), "Could not add glyph canvas to page.");
    }

    return S_OK;
}

void SkXPSDevice::onDrawGlyphRunList(SkCanvas*,
                                     const sktext::GlyphRunList& glyphRunList,
                                     const SkPaint& paint) {
    SkASSERT(!glyphRunList.hasRSXForm());

    for (const auto& run : glyphRunList) {
        const SkGlyphID* glyphIDs = run.glyphsIDs().data();
        size_t glyphCount = run.glyphsIDs().size();
        const SkFont& font = run.font();

        if (!glyphCount || !glyphIDs || font.getSize() <= 0) {
            continue;
        }

        TypefaceUse* typeface;
        if (FAILED(CreateTypefaceUse(font, &typeface)) ||
            skia_rs_win_xps_text_must_be_pathed(
                    static_cast<uint32_t>(paint.getStyle()),
                    paint.getMaskFilter() != nullptr,
                    this->localToDevice().hasPerspective())) {
            continue;
        }

        ScopedGlyphBuf laidOut(skia_rs_win_xps_layout_glyph_run(
                glyphIDs,
                reinterpret_cast<const float*>(run.positions().data()),
                glyphCount,
                typeface->glyphsUsed.size(),
                SkScalarToFloat(font.getSize())));

        if (laidOut.buf.len == 0) {
            return;
        }

        AutoSTMalloc<32, XPS_GLYPH_INDEX> xpsGlyphs(laidOut.buf.len);
        for (size_t i = 0; i < laidOut.buf.len; ++i) {
            const WinXpsGlyphIndex& g = laidOut.buf.ptr[i];
            xpsGlyphs[i].index = g.index;
            xpsGlyphs[i].advanceWidth = g.advance_width;
            xpsGlyphs[i].horizontalOffset = g.horizontal_offset;
            xpsGlyphs[i].verticalOffset = g.vertical_offset;
            typeface->glyphsUsed.set(g.index);
        }

        XPS_POINT origin = {
            glyphRunList.origin().x(),
            glyphRunList.origin().y(),
        };

        HRV(AddGlyphs(this->fXpsFactory.get(),
                      this->fCurrentXpsCanvas.get(),
                      typeface,
                      nullptr,
                      xpsGlyphs.get(),
                      static_cast<UINT32>(laidOut.buf.len),
                      &origin,
                      SkScalarToFloat(font.getSize()),
                      XPS_STYLE_SIMULATION_NONE,
                      this->localToDevice(),
                      paint));
    }
}

void SkXPSDevice::drawDevice(SkDevice* dev, const SkSamplingOptions&, const SkPaint&) {
    SkXPSDevice* that = static_cast<SkXPSDevice*>(dev);
    SkASSERT(that->fTopTypefaces == this->fTopTypefaces);

    SkTScopedComPtr<IXpsOMMatrixTransform> xpsTransform;
    HRVM(this->createXpsTransform(dev->getRelativeTransform(*this).asM33(), &xpsTransform),
         "Could not create layer transform.");
    HRVM(that->fCurrentXpsCanvas->SetTransformLocal(xpsTransform.get()),
         "Could not set layer transform.");

    SkTScopedComPtr<IXpsOMVisualCollection> currentVisuals;
    HRVM(this->fCurrentXpsCanvas->GetVisuals(&currentVisuals),
         "Could not get current visuals for layer.");
    HRVM(currentVisuals->Append(that->fCurrentXpsCanvas.get()),
         "Could not add layer to current visuals.");
}

sk_sp<SkDevice> SkXPSDevice::createDevice(const CreateInfo& info, const SkPaint*) {
    sk_sp<SkXPSDevice> dev = sk_make_sp<SkXPSDevice>(info.fInfo.dimensions(), fOpts);
    dev->fXpsFactory.reset(SkRefComPtr(fXpsFactory.get()));
    dev->fCurrentCanvasSize = this->fCurrentCanvasSize;
    dev->fCurrentUnitsPerMeter = this->fCurrentUnitsPerMeter;
    dev->fCurrentPixelsPerMeter = this->fCurrentPixelsPerMeter;
    dev->fTopTypefaces = this->fTopTypefaces;
    SkAssertResult(dev->createCanvasForLayer());
    return dev;
}

void SkXPSDevice::drawOval(const SkRect& o, const SkPaint& p) {
    this->drawPath(SkPath::Oval(o), p);
}

void SkXPSDevice::drawImageRect(const SkImage* image,
                                const SkRect* src,
                                const SkRect& dst,
                                const SkSamplingOptions& sampling,
                                const SkPaint& paint,
                                SkCanvas::SrcRectConstraint constraint) {
    SkASSERT(image);

    SkBitmap bitmap;
    auto imageBase = as_IB(image);
    if (!imageBase->getROPixels(nullptr, &bitmap)) {
        return;
    }

    WinXpsLtrbRect srcLtrb;
    const WinXpsLtrbRect* srcPtr = nullptr;
    if (src) {
        srcLtrb = to_ltrb_rect(*src);
        srcPtr = &srcLtrb;
    }
    const WinXpsImageRectPlan plan = skia_rs_win_xps_plan_draw_image_rect(
            bitmap.width(), bitmap.height(), srcPtr, to_ltrb_rect(dst));
    if (!plan.valid) {
        return;
    }

    SkMatrix matrix;
    matrix.set9(plan.matrix);
    const SkRect actualDst = from_ltrb_rect(plan.actual_dst);

    auto img =
            SkImage_Raster::MakeFromBitmap(bitmap, SkCopyPixelsMode::kNever, imageBase->refMips());
    auto imgShader = img->makeShaderForPaint(
            paint, SkTileMode::kClamp, SkTileMode::kClamp, sampling, &matrix);
    SkASSERT(imgShader);
    if (!imgShader) {
        return;
    }
    SkPaint paintWithShader(paint);
    paintWithShader.setStyle(SkPaint::kFill_Style);
    paintWithShader.setShader(std::move(imgShader));
    this->drawRect(actualDst, paintWithShader);
}

// ============================================================================
// SkXPSDocument
// ============================================================================

namespace {

struct SkXPSDocument final : public SkDocument {
    SkTScopedComPtr<IXpsOMObjectFactory> fXpsFactory;
    SkXPSDevice fDevice;
    std::unique_ptr<SkCanvas> fCanvas;
    SkVector fUnitsPerMeter;
    SkVector fPixelsPerMeter;

    SkXPSDocument(SkWStream*, SkXPS::Options opts, SkTScopedComPtr<IXpsOMObjectFactory>);
    ~SkXPSDocument() override;
    SkCanvas* onBeginPage(SkScalar w, SkScalar h) override;
    void onEndPage() override;
    void onClose(SkWStream*) override;
    void onAbort() override;
};

}  // namespace

SkXPSDocument::SkXPSDocument(SkWStream* stream,
                             SkXPS::Options opts,
                             SkTScopedComPtr<IXpsOMObjectFactory> xpsFactory)
        : SkDocument(stream)
        , fXpsFactory(std::move(xpsFactory))
        , fDevice(SkISize{10000, 10000}, opts) {
    const WinXpsDocumentMetrics metrics = skia_rs_win_xps_document_metrics(opts.dpi);
    fUnitsPerMeter.set(metrics.units_per_meter_x, metrics.units_per_meter_y);
    fPixelsPerMeter.set(metrics.pixels_per_meter_x, metrics.pixels_per_meter_y);
    SkASSERT(fXpsFactory);
    fDevice.beginPortfolio(stream, fXpsFactory.get());
}

SkXPSDocument::~SkXPSDocument() {
    // Subclasses must call close() in their destructors.
    this->close();
}

SkCanvas* SkXPSDocument::onBeginPage(SkScalar width, SkScalar height) {
    fDevice.beginSheet(fUnitsPerMeter, fPixelsPerMeter, {width, height});
    fCanvas.reset(new SkCanvas(sk_ref_sp(&fDevice)));
    return fCanvas.get();
}

void SkXPSDocument::onEndPage() {
    SkASSERT(fCanvas.get());
    fCanvas.reset(nullptr);
    fDevice.endSheet();
}

void SkXPSDocument::onClose(SkWStream*) {
    SkASSERT(!fCanvas.get());
    (void)fDevice.endPortfolio();
}

void SkXPSDocument::onAbort() {}

sk_sp<SkDocument> SkXPS::MakeDocument(SkWStream* stream,
                                      IXpsOMObjectFactory* factoryPtr,
                                      Options opts) {
    SkTScopedComPtr<IXpsOMObjectFactory> factory(SkSafeRefComPtr(factoryPtr));
    return stream && factory ? sk_make_sp<SkXPSDocument>(stream, opts, std::move(factory))
                             : nullptr;
}

#endif  // defined(SK_BUILD_FOR_WIN)
