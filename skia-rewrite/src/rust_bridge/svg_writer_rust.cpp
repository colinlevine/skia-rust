/*
 * Safe Rust bridge for:
 *   src/svg/SkSVGCanvas.cpp
 *   src/svg/SkSVGDevice.cpp
 * (Phase 5.5 thinned bridge + P7C.8a zero-alloc direct streaming via `skia-rs-svg-writer`).
 */

#include "include/svg/SkSVGCanvas.h"
#include "src/svg/SkSVGDevice.h"

#include "include/core/SkBitmap.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkData.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkImage.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkRRect.h"
#include "include/core/SkShader.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/private/SkDebug.h"
#include "include/private/SkNoncopyable.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAnnotationKeys.h"
#include "src/core/SkClipStack.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkTLazy.h"
#include "src/image/SkImage_Base.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/rust_bridge/gen/skia_rs_svg_writer.h"
#include "src/shaders/SkColorShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/text/GlyphRun.h"
#include "src/xml/SkXMLWriter.h"

#if !defined(SK_DISABLE_LEGACY_SVG_FACTORIES)
#if defined(SK_CODEC_ENCODES_PNG_WITH_RUST)
#include "include/encode/SkPngRustEncoder.h"
#else
#include "include/encode/SkPngEncoder.h"
#endif
#endif

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <utility>

using namespace skia_private;

class SkBlender;
class SkMesh;
class SkVertices;
struct SkSamplingOptions;

namespace {

inline const uint8_t* u8_ptr(const char* s) { return reinterpret_cast<const uint8_t*>(s); }

/// Fixed stack buffer for SVG colors and resource URLs (`#RRGGBB`, `url(#gradient_N)`, etc.).
struct SmallBuf {
    char data[40];
    size_t len = 0;

    SmallBuf() { data[0] = '\0'; }
    const uint8_t* u8() const { return reinterpret_cast<const uint8_t*>(data); }
    uint8_t* u8_mut() { return reinterpret_cast<uint8_t*>(data); }
    const char* c_str() const { return data; }
    void setLen(size_t n) {
        len = n;
        data[n] = '\0';
    }
};

inline SmallBuf rust_svg_color(SkColor color) {
    SmallBuf buf;
    buf.setLen(skia_rs_svg_writer_color_buf(color, buf.u8_mut(), sizeof(buf.data) - 1));
    return buf;
}

void stream_write_cb(void* ctx, const uint8_t* data, size_t len) {
    static_cast<SkWStream*>(ctx)->write(data, len);
}

/// Internal `SkXMLWriter` subclass constructed by `SkSVGCanvas::Make` so `SkSVGDevice` can
/// stream XML bytes directly from Rust's buffered `DirectXmlWriter` to `SkWStream` without
/// double-FFI ping-pong or per-element heap allocations, while still honoring custom
/// `SkXMLWriter` subclasses passed directly to `SkSVGDevice::Make`.
class FastRustSvgXmlWriter final : public SkXMLWriter {
public:
    FastRustSvgXmlWriter(SkWStream* stream, uint32_t flags)
            : SkXMLWriter(/*doEscapeMarkup=*/true), fStream(stream), fFlags(flags) {}

    ~FastRustSvgXmlWriter() override {
        if (fState) {
            skia_rs_svg_writer_direct_flush(fState);
        }
    }

    SkWStream* stream() const { return fStream; }
    uint32_t flags() const { return fFlags; }
    void attachState(SkiaRsSvgWriterState* state) { fState = state; }
    void detachState() { fState = nullptr; }

    void writeHeader() override {
        if (fState) {
            skia_rs_svg_writer_direct_write_header(fState);
        }
    }

protected:
    void onStartElementLen(const char elem[], size_t length) override {
        if (fState) {
            skia_rs_svg_writer_direct_start_element(fState, u8_ptr(elem), length);
        }
    }
    void onAddAttributeLen(const char name[], const char value[], size_t length) override {
        if (fState) {
            skia_rs_svg_writer_direct_attr(fState, u8_ptr(name), strlen(name), u8_ptr(value), length);
        }
    }
    void onAddText(const char text[], size_t length) override {
        if (fState) {
            skia_rs_svg_writer_direct_text(fState, u8_ptr(text), length);
        }
    }
    void onEndElement() override {
        if (fState) {
            skia_rs_svg_writer_direct_end_element(fState);
        }
    }

private:
    SkWStream* fStream;
    uint32_t fFlags;
    SkiaRsSvgWriterState* fState = nullptr;
};

thread_local FastRustSvgXmlWriter* gPendingFastWriter = nullptr;

struct PendingFastWriterGuard {
    FastRustSvgXmlWriter* prev;
    explicit PendingFastWriterGuard(FastRustSvgXmlWriter* w) : prev(gPendingFastWriter) {
        gPendingFastWriter = w;
    }
    ~PendingFastWriterGuard() { gPendingFastWriter = prev; }
};

SkiaRsSvgXmlSink make_xml_sink(SkXMLWriter* writer) {
    return SkiaRsSvgXmlSink{
            writer,
            [](void* ctx, const char* name) { static_cast<SkXMLWriter*>(ctx)->startElement(name); },
            [](void* ctx, const char* name, const uint8_t* val, size_t len) {
                static_cast<SkXMLWriter*>(ctx)->addAttributeLen(
                        name, reinterpret_cast<const char*>(val), len);
            },
            [](void* ctx, const char* name, int32_t v) {
                static_cast<SkXMLWriter*>(ctx)->addS32Attribute(name, v);
            },
            [](void* ctx, const char* name, float v) {
                static_cast<SkXMLWriter*>(ctx)->addScalarAttribute(name, v);
            },
            [](void* ctx, const uint8_t* bytes, size_t len) {
                static_cast<SkXMLWriter*>(ctx)->addText(reinterpret_cast<const char*>(bytes), len);
            },
            [](void* ctx) { static_cast<SkXMLWriter*>(ctx)->endElement(); },
    };
}

inline SkiaRsSvgPaintDesc to_paint_desc(const SkPaint& p) {
    return {static_cast<uint32_t>(p.getStyle()), p.getColor(), p.getStrokeWidth(),
            static_cast<uint32_t>(p.getStrokeCap()), static_cast<uint32_t>(p.getStrokeJoin()),
            p.getStrokeMiter()};
}

inline SkiaRsSvgMatrixDesc to_matrix_desc(const SkMatrix& m) {
    return {static_cast<uint32_t>(m.getType()), m.getScaleX(), m.getSkewY(), m.getSkewX(),
            m.getScaleY(), m.getTranslateX(), m.getTranslateY()};
}

struct Resources {
    explicit Resources(const SkPaint& paint) : fPaintServer(rust_svg_color(paint.getColor())) {}
    SmallBuf fPaintServer;
    SmallBuf fColorFilter;
};

bool requires_viewport_reset(const SkPaint& paint) {
    SkShader* shader = paint.getShader();
    SkTileMode xy[2];
    if (!shader || !shader->isAImage(nullptr, xy)) {
        return false;
    }
    return skia_rs_svg_writer_requires_viewport_reset(static_cast<uint32_t>(xy[0]),
                                                      static_cast<uint32_t>(xy[1]));
}

void add_glyph_paths(const sktext::GlyphRun& glyphRun, const SkPoint& offset,
                     SkPathBuilder* builder) {
    struct Rec {
        SK_ONLY_STACK_ALLOCATABLE;
        SkPathBuilder* fBuilder;
        const SkPoint fOffset;
        const SkPoint* fPos;
    } rec = {builder, offset, glyphRun.positions().data()};

    glyphRun.font().getPaths(
            glyphRun.glyphsIDs(),
            [](const SkPath* path, const SkMatrix& mx, void* ctx) {
                auto* r = reinterpret_cast<Rec*>(ctx);
                if (path) {
                    SkMatrix total = mx;
                    total.postTranslate(r->fPos->fX + r->fOffset.fX, r->fPos->fY + r->fOffset.fY);
                    r->fBuilder->addPath(*path, total);
                }
                r->fPos += 1;
            },
            &rec);
}

sk_sp<SkData> encode_png(const SkPixmap& pixmap, SkSVGCanvas::EncodePngCallback pngEncoder) {
    SkDynamicMemoryWStream stream;
    return pngEncoder(&stream, pixmap) ? stream.detachAsData() : nullptr;
}

sk_sp<SkData> encode_png(SkImage* image, SkSVGCanvas::EncodePngCallback pngEncoder) {
    sk_sp<SkImage> raster = image->makeRasterImage(nullptr);
    SkPixmap pixmap;
    return (raster && raster->peekPixels(&pixmap)) ? encode_png(pixmap, pngEncoder) : nullptr;
}

sk_sp<const SkData> image_as_encoded_data(SkImage* image,
                                          SkSVGCanvas::EncodePngCallback pngEncoder,
                                          bool* outIsJpeg) {
    SkASSERT(!image->isTextureBacked());
    *outIsJpeg = false;
    sk_sp<const SkData> data = image->refEncodedData();
    if (data) {
        uint32_t sig = skia_rs_svg_writer_detect_image_signature(
                static_cast<const uint8_t*>(data->data()), data->size());
        if (sig == 2) {
            *outIsJpeg = true;
        } else if (sig != 1) {
            data = encode_png(image, pngEncoder);
        }
    } else {
        data = encode_png(image, pngEncoder);
    }
    return data;
}

}  // namespace

// ============================================================================
// SkSVGCanvas
// ============================================================================

std::unique_ptr<SkCanvas> SkSVGCanvas::Make(const SkRect& bounds,
                                            SkWStream* writer,
                                            Options opts) {
#if !defined(SK_DISABLE_LEGACY_SVG_FACTORIES)
    if (!opts.pngEncoder) {
        opts.pngEncoder = [](SkWStream* dst, const SkPixmap& src) {
#if defined(SK_CODEC_ENCODES_PNG_WITH_RUST)
            return SkPngRustEncoder::Encode(dst, src, {});
#else
            return SkPngEncoder::Encode(dst, src, {});
#endif
        };
    }
#else
    if (!opts.pngEncoder) {
        SK_ABORT("Must set a PNG encoder to make SVG canvas");
    }
#endif

    const uint32_t xml_flags = skia_rs_svg_writer_xml_flags(static_cast<uint32_t>(opts.flags));
    auto fastWriter = std::make_unique<FastRustSvgXmlWriter>(writer, xml_flags);
    PendingFastWriterGuard guard(fastWriter.get());
    auto svgDevice = SkSVGDevice::Make(bounds.roundOut().size(), std::move(fastWriter), opts);
    return svgDevice ? std::make_unique<SkCanvas>(std::move(svgDevice)) : nullptr;
}

#if !defined(SK_DISABLE_LEGACY_SVG_FACTORIES)
std::unique_ptr<SkCanvas> SkSVGCanvas::Make(const SkRect& bounds,
                                            SkWStream* stream,
                                            uint32_t flags) {
    Options opts;
    opts.flags = static_cast<Flags>(flags);
    return Make(bounds, stream, opts);
}
#endif

// ============================================================================
// SkSVGDevice nested types
// ============================================================================

class SkSVGDevice::ResourceBucket : ::SkNoncopyable {
public:
    ResourceBucket(SkXMLWriter* writer, FastRustSvgXmlWriter* fast)
            : fState(skia_rs_svg_writer_state_new())
            , fSink(make_xml_sink(writer))
            , fWriter(writer)
            , fFast(fast) {
        if (fFast) {
            skia_rs_svg_writer_state_attach_stream(
                    fState, stream_write_cb, fFast->stream(), fFast->flags());
            fFast->attachState(fState);
        }
    }

    ~ResourceBucket() {
        if (fFast) {
            fFast->detachState();
        }
        skia_rs_svg_writer_state_destroy(fState);
    }

    SkiaRsSvgWriterState* state() const { return fState; }
    const SkiaRsSvgXmlSink* sink() const { return &fSink; }
    bool isDirect() const { return fFast != nullptr; }

    void writeHeader() {
        if (fFast) {
            skia_rs_svg_writer_direct_write_header(fState);
        } else {
            fWriter->writeHeader();
        }
    }

    void startElement(const char name[]) {
        if (fFast) {
            skia_rs_svg_writer_direct_start_element(fState, u8_ptr(name), strlen(name));
        } else {
            fWriter->startElement(name);
        }
    }

    void addAttributeLen(const char name[], const char val[], size_t len) {
        if (fFast) {
            skia_rs_svg_writer_direct_attr(fState, u8_ptr(name), strlen(name), u8_ptr(val), len);
        } else {
            fWriter->addAttributeLen(name, val, len);
        }
    }

    void endElement() {
        if (fFast) {
            skia_rs_svg_writer_direct_end_element(fState);
        } else {
            fWriter->endElement();
        }
    }

private:
    SkiaRsSvgWriterState* fState;
    SkiaRsSvgXmlSink fSink;
    raw_ptr<SkXMLWriter> fWriter;
    raw_ptr<FastRustSvgXmlWriter> fFast;
};

struct SkSVGDevice::MxCp {
    SK_ONLY_STACK_ALLOCATABLE;
    const SkMatrix* fMatrix;
    const SkClipStack* fClipStack;
    MxCp(const SkMatrix* mx, const SkClipStack* cs) : fMatrix(mx), fClipStack(cs) {}
    explicit MxCp(SkSVGDevice* dev) : fMatrix(&dev->localToDevice()), fClipStack(&dev->cs()) {}
};

class SkSVGDevice::AutoElement : ::SkNoncopyable {
public:
    AutoElement(const char name[], const AutoElement& parent)
            : fPngEncoder(parent.fPngEncoder), fBucket(parent.fBucket) {
        fBucket->startElement(name);
    }

    AutoElement(const char name[], SkSVGDevice* svgdev)
            : fPngEncoder(svgdev->fOpts.pngEncoder), fBucket(svgdev->fResourceBucket.get()) {
        fBucket->startElement(name);
    }

    AutoElement(const char name[], SkSVGDevice* svgdev, ResourceBucket* bucket,
                const MxCp& mc, const SkPaint& paint)
            : fPngEncoder(svgdev->fOpts.pngEncoder), fBucket(bucket) {
        svgdev->syncClipStack(*mc.fClipStack);
        Resources res = this->addResources(paint);
        fBucket->startElement(name);
        if (paint.getPathEffect() != nullptr) {
            SkDebugf("Unsupported path effect in addPaint.");
        }
        const auto pd = to_paint_desc(paint);
        const auto md = to_matrix_desc(*mc.fMatrix);
        skia_rs_svg_writer_emit_paint_and_transform(
                fBucket->state(), fBucket->sink(), &pd, res.fPaintServer.u8(),
                res.fPaintServer.len, res.fColorFilter.u8(), res.fColorFilter.len, &md);
    }

    ~AutoElement() { fBucket->endElement(); }

    void addAttribute(const char name[], const char val[]) {
        fBucket->addAttributeLen(name, val, strlen(val));
    }
    void addAttribute(const char name[], const char val[], size_t len) {
        fBucket->addAttributeLen(name, val, len);
    }
    void addAttribute(const char name[], const SkString& val) {
        fBucket->addAttributeLen(name, val.c_str(), val.size());
    }
    void addRectAttributes(const SkRect& r) {
        skia_rs_svg_writer_emit_rect_attrs(
                fBucket->state(), fBucket->sink(), r.x(), r.y(), r.width(), r.height());
    }
    void addPathAttributes(const SkPath& path, SkParsePath::PathEncoding encoding) {
        this->addAttribute("d", SkParsePath::ToSVGString(path, encoding));
    }

    void addTextAttributes(const SkFont& font) {
        sk_sp<SkTypeface> tf = font.refTypeface();
        SkASSERT(tf);
        const SkFontStyle style = tf->fontStyle();
        STArray<8, SkString> families;
        if (sk_sp<SkTypeface::LocalizedStrings> it{tf->createFamilyNameIterator()}) {
            SkTypeface::LocalizedString fs;
            while (it->next(&fs)) {
                families.push_back(std::move(fs.fString));
            }
        }
        STArray<8, const uint8_t*> ptrs;
        STArray<8, size_t> lens;
        for (const auto& f : families) {
            ptrs.push_back(u8_ptr(f.c_str()));
            lens.push_back(f.size());
        }
        skia_rs_svg_writer_emit_text_font_attrs(
                fBucket->state(), fBucket->sink(), font.getSize(), style.weight(), style.width(),
                static_cast<uint32_t>(style.slant()), ptrs.empty() ? nullptr : ptrs.data(),
                lens.empty() ? nullptr : lens.data(), static_cast<size_t>(families.size()));
    }

private:
    Resources addResources(const SkPaint& paint) {
        Resources res(paint);
        if (const SkShader* shader = paint.getShader()) {
            AutoElement defs("defs", *this);
            if (as_SB(shader)->type() == SkShaderBase::ShaderType::kColor) {
                res.fPaintServer =
                        rust_svg_color(static_cast<const SkColorShader*>(shader)->color().toSkColor());
            } else if (as_SB(shader)->asGradient() != SkShaderBase::GradientType::kNone) {
                this->addGradientShaderResources(shader, &res);
            } else if (shader->isAImage()) {
                this->addImageShaderResources(shader, &res);
            }
        }
        if (const SkColorFilter* cf = paint.getColorFilter()) {
            SkColor filterColor;
            SkBlendMode bm;
            if (cf->asAColorMode(&filterColor, &bm)) {
                size_t n = skia_rs_svg_writer_emit_color_filter_buf(
                        fBucket->state(), fBucket->sink(), filterColor,
                        static_cast<uint32_t>(bm), res.fColorFilter.u8_mut(),
                        sizeof(res.fColorFilter.data) - 1);
                if (n > 0) {
                    res.fColorFilter.setLen(n);
                }
            }
        }
        return res;
    }

    void addGradientShaderResources(const SkShader* shader, Resources* res) {
        SkShaderBase::GradientInfo gi;
        uint32_t kind = 0;
        switch (as_SB(shader)->asGradient(&gi)) {
            case SkShaderBase::GradientType::kLinear:  kind = 0; break;
            case SkShaderBase::GradientType::kRadial:  kind = 1; break;
            case SkShaderBase::GradientType::kConical: kind = 2; break;
            default: return;
        }
        AutoSTArray<16, SkColor4f> grColors(gi.fColorCount);
        AutoSTArray<16, SkScalar> grOffsets(gi.fColorCount);
        gi.fColors = grColors.get();
        gi.fColorOffsets = grOffsets.get();
        SkMatrix localMatrix;
        as_SB(shader)->asGradient(&gi, &localMatrix);
        SkASSERT(gi.fColorCount <= grColors.count() && gi.fColorCount <= grOffsets.count() &&
                 grColors.size() > 0);
        AutoSTArray<16, uint32_t> stopColors(gi.fColorCount);
        for (int i = 0; i < gi.fColorCount; ++i) {
            stopColors[i] = gi.fColors[i].toSkColor();
        }
        SkiaRsSvgGradientDesc desc{
                kind, gi.fPoint[0].x(), gi.fPoint[0].y(), gi.fPoint[1].x(), gi.fPoint[1].y(),
                gi.fRadius[0], gi.fRadius[1], to_matrix_desc(localMatrix), stopColors.get(),
                gi.fColorOffsets, static_cast<size_t>(gi.fColorCount)};
        size_t n = skia_rs_svg_writer_emit_gradient_def_buf(
                fBucket->state(), fBucket->sink(), &desc, res->fPaintServer.u8_mut(),
                sizeof(res->fPaintServer.data) - 1);
        if (n > 0) {
            res->fPaintServer.setLen(n);
        }
    }

    void addImageShaderResources(const SkShader* shader, Resources* res) {
        SkMatrix outMatrix;
        SkTileMode xy[2];
        SkImage* image = shader->isAImage(&outMatrix, xy);
        SkASSERT(image);
        bool isJpeg = false;
        sk_sp<const SkData> data = image_as_encoded_data(image, fPngEncoder, &isJpeg);
        if (!data) {
            return;
        }
        const SkIRect sz = image->bounds();
        size_t n = skia_rs_svg_writer_emit_image_pattern_raw_buf(
                fBucket->state(), fBucket->sink(), sz.width(), sz.height(),
                static_cast<uint32_t>(xy[0]), static_cast<uint32_t>(xy[1]),
                static_cast<const uint8_t*>(data->data()), data->size(), isJpeg,
                res->fPaintServer.u8_mut(), sizeof(res->fPaintServer.data) - 1);
        res->fPaintServer.setLen(n);
    }

    SkSVGCanvas::EncodePngCallback fPngEncoder = nullptr;
    raw_ptr<ResourceBucket> fBucket;
};

// ============================================================================
// SkSVGDevice methods
// ============================================================================

sk_sp<SkDevice> SkSVGDevice::Make(const SkISize& size, std::unique_ptr<SkXMLWriter> writer,
                                  SkSVGCanvas::Options opts) {
    return writer ? sk_sp<SkDevice>(new SkSVGDevice(size, std::move(writer), opts)) : nullptr;
}

SkSVGDevice::SkSVGDevice(const SkISize& size, std::unique_ptr<SkXMLWriter> writer,
                         SkSVGCanvas::Options opts)
        : SkClipStackDevice(SkImageInfo::MakeUnknown(size.fWidth, size.fHeight), SkSurfaceProps())
        , fWriter(std::move(writer))
        , fResourceBucket(new ResourceBucket(
                  fWriter.get(),
                  (fWriter.get() == gPendingFastWriter) ? gPendingFastWriter : nullptr))
        , fOpts(opts) {
    SkASSERT(fWriter);
    fResourceBucket->writeHeader();
    fRootElement = std::make_unique<AutoElement>("svg", this);
    skia_rs_svg_writer_emit_root_attrs(
            fResourceBucket->state(), fResourceBucket->sink(), size.width(), size.height());
}

SkSVGDevice::~SkSVGDevice() {
    while (!fClipStack.empty()) {
        fClipStack.pop_back();
    }
}

SkParsePath::PathEncoding SkSVGDevice::pathEncoding() const {
    return skia_rs_svg_writer_is_relative_path_encoding(static_cast<uint32_t>(fOpts.flags))
                   ? SkParsePath::PathEncoding::Relative
                   : SkParsePath::PathEncoding::Absolute;
}

void SkSVGDevice::syncClipStack(const SkClipStack& cs) {
    SkClipStack::B2TIter iter(cs);
    const SkClipStack::Element* first = iter.next();
    if (!first && fClipStack.empty()) {
        return;
    }

    STArray<8, const SkClipStack::Element*> elems;
    STArray<8, uint32_t> genIds;
    for (const SkClipStack::Element* elem = first; elem; elem = iter.next()) {
        elems.push_back(elem);
        genIds.push_back(elem->getGenID());
    }

    if (elems.size() == fClipStack.size()) {
        bool unchanged = true;
        for (int i = 0; i < elems.size(); ++i) {
            if (genIds[i] != fClipStack[i].fGenID) {
                unchanged = false;
                break;
            }
        }
        if (unchanged) {
            return;
        }
    }

    SkiaRsSvgClipDiff diff{0, 0};
    skia_rs_svg_writer_sync_clip_stack(fResourceBucket->state(), genIds.data(),
                                       static_cast<size_t>(genIds.size()), &diff);
    for (size_t i = 0; i < diff.pop_count; ++i) {
        fClipStack.pop_back();
    }

    for (size_t i = diff.push_start_index; i < static_cast<size_t>(elems.size()); ++i) {
        const SkClipStack::Element* e = elems[SkToInt(i)];
        SkString pathD;
        SkiaRsSvgClipElemDesc desc{e->getGenID(), 4, 0, 0, 0, 0, 0, 0, nullptr, 0, false};
        switch (e->getDeviceSpaceType()) {
            case SkClipStack::Element::DeviceSpaceType::kEmpty: desc.kind = 0; break;
            case SkClipStack::Element::DeviceSpaceType::kRect: {
                const SkRect& r = e->getDeviceSpaceRect();
                desc.kind = 1; desc.x = r.x(); desc.y = r.y();
                desc.width = r.width(); desc.height = r.height();
                break;
            }
            case SkClipStack::Element::DeviceSpaceType::kRRect: {
                const auto& rr = e->getDeviceSpaceRRect();
                const auto rad = rr.getSimpleRadii();
                desc.kind = 2; desc.x = rr.rect().x(); desc.y = rr.rect().y();
                desc.width = rr.rect().width(); desc.height = rr.rect().height();
                desc.rx = rad.x(); desc.ry = rad.y();
                break;
            }
            case SkClipStack::Element::DeviceSpaceType::kPath: {
                const auto& p = e->getDeviceSpacePath();
                pathD = SkParsePath::ToSVGString(p, this->pathEncoding());
                desc.kind = 3; desc.path_d = u8_ptr(pathD.c_str()); desc.path_d_len = pathD.size();
                desc.is_even_odd = (p.getFillType() == SkPathFillType::kEvenOdd);
                break;
            }
            case SkClipStack::Element::DeviceSpaceType::kShader: desc.kind = 4; break;
        }
        SmallBuf url;
        url.setLen(skia_rs_svg_writer_emit_clip_path_def_buf(
                fResourceBucket->state(), fResourceBucket->sink(), &desc, url.u8_mut(),
                sizeof(url.data) - 1));
        auto clip_grp = std::make_unique<AutoElement>("g", this);
        clip_grp->addAttribute("clip-path", url.c_str(), url.len);
        fClipStack.push_back({std::move(clip_grp), e->getGenID()});
    }
}

void SkSVGDevice::drawPaint(const SkPaint& paint) {
    const SkRect r = SkRect::MakeWH(SkIntToScalar(this->width()), SkIntToScalar(this->height()));
    if (fResourceBucket->isDirect() && !paint.getShader() && !paint.getColorFilter() &&
        !paint.getPathEffect()) {
        this->syncClipStack(this->cs());
        const auto pd = to_paint_desc(paint);
        const auto md = to_matrix_desc(this->localToDevice());
        skia_rs_svg_writer_direct_draw_rect(
                fResourceBucket->state(), &pd, &md, r.x(), r.y(), r.width(), r.height());
        return;
    }
    AutoElement rect("rect", this, fResourceBucket.get(), MxCp(this), paint);
    rect.addRectAttributes(r);
}

void SkSVGDevice::drawAnnotation(const SkRect& rect, const char key[], SkData* value) {
    if (!value || (strcmp(SkAnnotationKeys::URL_Key(), key) &&
                   strcmp(SkAnnotationKeys::Link_Named_Dest_Key(), key))) {
        return;
    }
    this->cs().save();
    this->cs().clipRect(rect, this->localToDevice(), SkClipOp::kIntersect, true);
    SkRect r = this->cs().bounds(this->getGlobalBounds());
    this->cs().restore();
    if (r.isEmpty()) {
        return;
    }
    skia_rs_svg_writer_emit_annotation(
            fResourceBucket->state(), fResourceBucket->sink(),
            static_cast<const uint8_t*>(value->data()),
            value->size() > 0 ? value->size() - 1 : 0, r.x(), r.y(), r.width(), r.height());
}

void SkSVGDevice::drawPoints(SkCanvas::PointMode mode, SkSpan<const SkPoint> pts,
                             const SkPaint& paint) {
    SkPathBuilder path;
    switch (mode) {
        case SkCanvas::kPoints_PointMode:
            for (const auto& pt : pts) { path.moveTo(pt); path.lineTo(pt); }
            break;
        case SkCanvas::kLines_PointMode:
            for (size_t i = 1; i < pts.size(); i += 2) { path.moveTo(pts[i - 1]); path.lineTo(pts[i]); }
            break;
        case SkCanvas::kPolygon_PointMode:
            if (pts.size() > 1) { path.addPolygon(pts, false); }
            break;
    }
    this->drawPath(path.detach(), paint);
}

void SkSVGDevice::drawRect(const SkRect& r, const SkPaint& paint) {
    if (paint.getPathEffect()) {
        this->drawPath(SkPath::Rect(r), paint);
        return;
    }
    if (fResourceBucket->isDirect() && !paint.getShader() && !paint.getColorFilter()) {
        this->syncClipStack(this->cs());
        const auto pd = to_paint_desc(paint);
        const auto md = to_matrix_desc(this->localToDevice());
        skia_rs_svg_writer_direct_draw_rect(
                fResourceBucket->state(), &pd, &md, r.x(), r.y(), r.width(), r.height());
        return;
    }
    std::unique_ptr<AutoElement> svg;
    if (requires_viewport_reset(paint)) {
        svg = std::make_unique<AutoElement>("svg", this, fResourceBucket.get(), MxCp(this), paint);
        svg->addRectAttributes(r);
    }
    AutoElement rect("rect", this, fResourceBucket.get(), MxCp(this), paint);
    if (svg) {
        skia_rs_svg_writer_emit_viewport_reset_rect_attrs(
                fResourceBucket->state(), fResourceBucket->sink());
    } else {
        rect.addRectAttributes(r);
    }
}

void SkSVGDevice::drawOval(const SkRect& oval, const SkPaint& paint) {
    if (paint.getPathEffect()) {
        this->drawPath(SkPath::Oval(oval), paint);
        return;
    }
    if (fResourceBucket->isDirect() && !paint.getShader() && !paint.getColorFilter()) {
        this->syncClipStack(this->cs());
        const auto pd = to_paint_desc(paint);
        const auto md = to_matrix_desc(this->localToDevice());
        skia_rs_svg_writer_direct_draw_oval(
                fResourceBucket->state(), &pd, &md, oval.centerX(), oval.centerY(),
                oval.width() / 2, oval.height() / 2);
        return;
    }
    AutoElement ellipse("ellipse", this, fResourceBucket.get(), MxCp(this), paint);
    skia_rs_svg_writer_emit_oval_attrs(
            fResourceBucket->state(), fResourceBucket->sink(), oval.centerX(), oval.centerY(),
            oval.width() / 2, oval.height() / 2);
}

void SkSVGDevice::drawRRect(const SkRRect& rr, const SkPaint& paint) {
    if (paint.getPathEffect()) {
        this->drawPath(SkPath::RRect(rr), paint);
        return;
    }
    if (fResourceBucket->isDirect() && !paint.getShader() && !paint.getColorFilter()) {
        this->syncClipStack(this->cs());
        const auto pd = to_paint_desc(paint);
        const auto md = to_matrix_desc(this->localToDevice());
        const SkString d = SkParsePath::ToSVGString(SkPath::RRect(rr), this->pathEncoding());
        skia_rs_svg_writer_direct_draw_path(
                fResourceBucket->state(), &pd, &md, u8_ptr(d.c_str()), d.size(), false);
        return;
    }
    AutoElement elem("path", this, fResourceBucket.get(), MxCp(this), paint);
    elem.addPathAttributes(SkPath::RRect(rr), this->pathEncoding());
}

void SkSVGDevice::drawPath(const SkPath& path, const SkPaint& paint) {
    if (path.isInverseFillType()) {
        SkDebugf("Inverse path fill type not yet implemented.");
        return;
    }
    SkPath pathStorage;
    const SkPath* pathPtr = &path;
    SkTCopyOnFirstWrite<SkPaint> path_paint(paint);
    if (path_paint->getPathEffect()) {
        SkPathBuilder builder;
        bool fill = skpathutils::FillPathWithPaint(path, *path_paint, &builder);
        pathStorage = builder.detach();
        pathPtr = &pathStorage;
        if (fill) {
            path_paint.writable()->setStyle(SkPaint::kFill_Style);
        } else {
            path_paint.writable()->setStyle(SkPaint::kStroke_Style);
            path_paint.writable()->setStrokeWidth(0);
        }
        path_paint.writable()->setPathEffect(nullptr);
    }
    if (fResourceBucket->isDirect() && !path_paint->getShader() &&
        !path_paint->getColorFilter()) {
        this->syncClipStack(this->cs());
        const auto pd = to_paint_desc(*path_paint);
        const auto md = to_matrix_desc(this->localToDevice());
        const SkString d = SkParsePath::ToSVGString(*pathPtr, this->pathEncoding());
        skia_rs_svg_writer_direct_draw_path(
                fResourceBucket->state(), &pd, &md, u8_ptr(d.c_str()), d.size(),
                pathPtr->getFillType() == SkPathFillType::kEvenOdd);
        return;
    }
    AutoElement elem("path", this, fResourceBucket.get(), MxCp(this), *path_paint);
    elem.addPathAttributes(*pathPtr, this->pathEncoding());
    if (pathPtr->getFillType() == SkPathFillType::kEvenOdd) {
        elem.addAttribute("fill-rule", "evenodd");
    }
}

void SkSVGDevice::drawBitmapCommon(const MxCp& mc, const SkBitmap& bm, const SkPaint& paint) {
    sk_sp<SkData> pngData = encode_png(bm.pixmap(), fOpts.pngEncoder);
    if (!pngData) {
        return;
    }
    SmallBuf href;
    href.setLen(skia_rs_svg_writer_emit_bitmap_def_buf(
            fResourceBucket->state(), fResourceBucket->sink(), bm.width(), bm.height(),
            static_cast<const uint8_t*>(pngData->data()), pngData->size(), href.u8_mut(),
            sizeof(href.data) - 1));
    AutoElement imageUse("use", this, fResourceBucket.get(), mc, paint);
    imageUse.addAttribute("xlink:href", href.c_str(), href.len);
}

void SkSVGDevice::drawImageRect(const SkImage* image, const SkRect* src, const SkRect& dst,
                                const SkSamplingOptions&, const SkPaint& paint,
                                SkCanvas::SrcRectConstraint) {
    SkBitmap bm;
    if (!as_IB(image)->getROPixels(nullptr, &bm)) {
        return;
    }
    SkClipStack* cs = &this->cs();
    SkClipStack::AutoRestore ar(cs, false);
    if (src && *src != SkRect::Make(bm.bounds())) {
        cs->save();
        cs->clipRect(dst, this->localToDevice(), SkClipOp::kIntersect, paint.isAntiAlias());
    }
    SkMatrix adjustedMatrix =
            this->localToDevice() *
            SkMatrix::RectToRectOrIdentity(src ? *src : SkRect::Make(bm.bounds()), dst);
    drawBitmapCommon(MxCp(&adjustedMatrix, cs), bm, paint);
}

void SkSVGDevice::onDrawGlyphRunList(SkCanvas*, const sktext::GlyphRunList& glyphRunList,
                                     const SkPaint& paint) {
    SkASSERT(!glyphRunList.hasRSXForm());
    if (skia_rs_svg_writer_should_convert_text_to_paths(
                static_cast<uint32_t>(fOpts.flags), paint.getPathEffect() != nullptr)) {
        SkPathBuilder builder;
        for (auto& run : glyphRunList) {
            add_glyph_paths(run, glyphRunList.origin(), &builder);
        }
        this->drawPath(builder.detach(), paint);
        return;
    }
    static_assert(sizeof(SkPoint) == 2 * sizeof(float) && offsetof(SkPoint, fX) == 0 &&
                  offsetof(SkPoint, fY) == sizeof(float));
    const SkPoint origin = glyphRunList.origin();
    for (auto& run : glyphRunList) {
        AutoElement elem("text", this, fResourceBucket.get(), MxCp(this), paint);
        elem.addTextAttributes(run.font());
        const size_t n = run.runSize();
        AutoSTArray<64, SkUnichar> unichars(n);
        SkFontPriv::GlyphsToUnichars(run.font(), run.glyphsIDs().data(), n, unichars.get());
        const auto pos = run.positions();
        skia_rs_svg_writer_emit_text_run(
                fResourceBucket->state(), fResourceBucket->sink(), origin.fX, origin.fY,
                unichars.get(), pos.empty() ? nullptr : reinterpret_cast<const float*>(pos.data()),
                n);
    }
}

void SkSVGDevice::drawVertices(const SkVertices*, sk_sp<SkBlender>, const SkPaint&, bool) {}
void SkSVGDevice::drawMesh(const SkMesh&, sk_sp<SkBlender>, const SkPaint&) {}
