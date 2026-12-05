/*
 * Safe Rust bridge for:
 *   src/svg/SkSVGCanvas.cpp
 *   src/svg/SkSVGDevice.cpp
 * (Phase 5.5 skia-rs-svg-writer, optional("xml")).
 *
 * All SVG formatting, color/opacity/matrix/font/paint/filter/gradient/pattern
 * attribute generation, resource bucket IDs, clip stack diffing, Base64 data
 * URI encoding, and text glyph-run whitespace/escaping/positioning live in
 * safe Rust (`skia-rs-svg-writer`).
 */

#include "include/svg/SkSVGCanvas.h"
#include "src/svg/SkSVGDevice.h"

#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkData.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypeface.h"
#include "include/private/SkDebug.h"
#include "include/private/SkNoncopyable.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAnnotationKeys.h"
#include "src/core/SkClipStack.h"
#include "src/core/SkDevice.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkTLazy.h"
#include "src/image/SkImage_Base.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/shaders/SkColorShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/text/GlyphRun.h"
#include "src/xml/SkXMLWriter.h"

#if !defined(SK_DISABLE_LEGACY_SVG_FACTORIES)
#if defined(SK_CODEC_ENCODES_PNG_WITH_RUST)
#include "include/encode/SkPngRustEncoder.h"
#else
#include "include/encode/SkPngEncoder.h"
#endif  // SK_CODEC_ENCODES_PNG_WITH_RUST
#endif  // !defined(SK_DISABLE_LEGACY_SVG_FACTORIES)

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <utility>
#include <vector>

using namespace skia_private;

class SkBlender;
class SkMesh;
class SkVertices;
struct SkSamplingOptions;

struct SkiaRsSvgWriterState;

namespace {

struct SkiaRsSvgWriterBytes {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsSvgXmlSink {
    void* ctx;
    void (*start_element)(void* ctx, const char* name);
    void (*attr_str)(void* ctx, const char* name, const uint8_t* val, size_t val_len);
    void (*attr_s32)(void* ctx, const char* name, int32_t val);
    void (*attr_scalar)(void* ctx, const char* name, float val);
    void (*text)(void* ctx, const uint8_t* bytes, size_t len);
    void (*end_element)(void* ctx);
};

struct SkiaRsSvgPaintDesc {
    uint32_t style;
    uint32_t color;
    float stroke_width;
    uint32_t stroke_cap;
    uint32_t stroke_join;
    float stroke_miter;
};

struct SkiaRsSvgMatrixDesc {
    uint32_t type_mask;
    float sx;
    float ky;
    float kx;
    float sy;
    float tx;
    float ty;
};

struct SkiaRsSvgClipDiff {
    size_t pop_count;
    size_t push_start_index;
};

extern "C" {

void skia_rs_svg_writer_free_bytes(SkiaRsSvgWriterBytes buf);

SkiaRsSvgWriterState* skia_rs_svg_writer_state_new();
void skia_rs_svg_writer_state_destroy(SkiaRsSvgWriterState* state);

uint32_t skia_rs_svg_writer_xml_flags(uint32_t canvas_flags);
bool skia_rs_svg_writer_is_relative_path_encoding(uint32_t canvas_flags);
bool skia_rs_svg_writer_should_convert_text_to_paths(uint32_t canvas_flags, bool has_path_effect);
bool skia_rs_svg_writer_requires_viewport_reset(uint32_t tile_x, uint32_t tile_y);
uint32_t skia_rs_svg_writer_detect_image_signature(const uint8_t* data, size_t len);
void skia_rs_svg_writer_encode_data_uri(const uint8_t* data,
                                        size_t len,
                                        bool is_jpeg,
                                        SkiaRsSvgWriterBytes* out);
void skia_rs_svg_writer_color(uint32_t argb, SkiaRsSvgWriterBytes* out);

void skia_rs_svg_writer_emit_root_attrs(const SkiaRsSvgXmlSink* sink,
                                        int32_t width,
                                        int32_t height);
void skia_rs_svg_writer_emit_paint_and_transform(const SkiaRsSvgXmlSink* sink,
                                                 const SkiaRsSvgPaintDesc* paint_desc,
                                                 const uint8_t* paint_server,
                                                 size_t paint_server_len,
                                                 const uint8_t* color_filter,
                                                 size_t color_filter_len,
                                                 const SkiaRsSvgMatrixDesc* matrix_desc);
void skia_rs_svg_writer_emit_rect_attrs(const SkiaRsSvgXmlSink* sink,
                                        float x,
                                        float y,
                                        float width,
                                        float height);
void skia_rs_svg_writer_emit_viewport_reset_rect_attrs(const SkiaRsSvgXmlSink* sink);
void skia_rs_svg_writer_emit_oval_attrs(const SkiaRsSvgXmlSink* sink,
                                        float cx,
                                        float cy,
                                        float rx,
                                        float ry);
void skia_rs_svg_writer_emit_annotation(const SkiaRsSvgXmlSink* sink,
                                        const uint8_t* url,
                                        size_t url_len,
                                        float x,
                                        float y,
                                        float width,
                                        float height);

bool skia_rs_svg_writer_emit_color_filter(SkiaRsSvgWriterState* state,
                                          const SkiaRsSvgXmlSink* sink,
                                          uint32_t filter_color,
                                          uint32_t blend_mode,
                                          SkiaRsSvgWriterBytes* out_url);
bool skia_rs_svg_writer_emit_gradient_def(SkiaRsSvgWriterState* state,
                                          const SkiaRsSvgXmlSink* sink,
                                          uint32_t kind,
                                          float p0_x,
                                          float p0_y,
                                          float p1_x,
                                          float p1_y,
                                          float r0,
                                          float r1,
                                          const SkiaRsSvgMatrixDesc* local_matrix,
                                          const uint32_t* stop_colors,
                                          const float* stop_offsets,
                                          size_t stop_count,
                                          SkiaRsSvgWriterBytes* out_url);
void skia_rs_svg_writer_emit_image_pattern(SkiaRsSvgWriterState* state,
                                           const SkiaRsSvgXmlSink* sink,
                                           int32_t image_width,
                                           int32_t image_height,
                                           uint32_t tile_x,
                                           uint32_t tile_y,
                                           const uint8_t* data_uri,
                                           size_t data_uri_len,
                                           SkiaRsSvgWriterBytes* out_url);
void skia_rs_svg_writer_emit_bitmap_def(SkiaRsSvgWriterState* state,
                                        const SkiaRsSvgXmlSink* sink,
                                        int32_t width,
                                        int32_t height,
                                        const uint8_t* png_data,
                                        size_t png_len,
                                        SkiaRsSvgWriterBytes* out_href);

void skia_rs_svg_writer_sync_clip_stack(SkiaRsSvgWriterState* state,
                                        const uint32_t* gen_ids,
                                        size_t count,
                                        SkiaRsSvgClipDiff* out_diff);
void skia_rs_svg_writer_emit_clip_path_def(const SkiaRsSvgXmlSink* sink,
                                           uint32_t gen_id,
                                           uint32_t kind,
                                           float x,
                                           float y,
                                           float width,
                                           float height,
                                           float rx,
                                           float ry,
                                           const uint8_t* path_d,
                                           size_t path_d_len,
                                           bool is_even_odd,
                                           SkiaRsSvgWriterBytes* out_url);

void skia_rs_svg_writer_emit_text_font_attrs(const SkiaRsSvgXmlSink* sink,
                                             float font_size,
                                             int32_t weight,
                                             int32_t width,
                                             uint32_t slant,
                                             const uint8_t* const* family_ptrs,
                                             const size_t* family_lens,
                                             size_t family_count);
void skia_rs_svg_writer_emit_text_run(const SkiaRsSvgXmlSink* sink,
                                      float origin_x,
                                      float origin_y,
                                      const int32_t* unichars,
                                      const float* positions_xy,
                                      size_t count);

}  // extern "C"

static SkString take_rust_string(SkiaRsSvgWriterBytes buf) {
    SkString s;
    if (buf.ptr && buf.len > 0) {
        s.set(reinterpret_cast<const char*>(buf.ptr), buf.len);
    }
    skia_rs_svg_writer_free_bytes(buf);
    return s;
}

static SkString rust_svg_color(SkColor color) {
    SkiaRsSvgWriterBytes buf{nullptr, 0, 0};
    skia_rs_svg_writer_color(color, &buf);
    return take_rust_string(buf);
}

static SkiaRsSvgXmlSink make_xml_sink(SkXMLWriter* writer) {
    SkiaRsSvgXmlSink sink;
    sink.ctx = writer;
    sink.start_element = [](void* ctx, const char* name) {
        static_cast<SkXMLWriter*>(ctx)->startElement(name);
    };
    sink.attr_str = [](void* ctx, const char* name, const uint8_t* val, size_t val_len) {
        static_cast<SkXMLWriter*>(ctx)->addAttributeLen(
                name, reinterpret_cast<const char*>(val), val_len);
    };
    sink.attr_s32 = [](void* ctx, const char* name, int32_t val) {
        static_cast<SkXMLWriter*>(ctx)->addS32Attribute(name, val);
    };
    sink.attr_scalar = [](void* ctx, const char* name, float val) {
        static_cast<SkXMLWriter*>(ctx)->addScalarAttribute(name, val);
    };
    sink.text = [](void* ctx, const uint8_t* bytes, size_t len) {
        static_cast<SkXMLWriter*>(ctx)->addText(reinterpret_cast<const char*>(bytes), len);
    };
    sink.end_element = [](void* ctx) {
        static_cast<SkXMLWriter*>(ctx)->endElement();
    };
    return sink;
}

static SkiaRsSvgPaintDesc to_paint_desc(const SkPaint& paint) {
    return SkiaRsSvgPaintDesc{
            static_cast<uint32_t>(paint.getStyle()),
            paint.getColor(),
            paint.getStrokeWidth(),
            static_cast<uint32_t>(paint.getStrokeCap()),
            static_cast<uint32_t>(paint.getStrokeJoin()),
            paint.getStrokeMiter(),
    };
}

static SkiaRsSvgMatrixDesc to_matrix_desc(const SkMatrix& m) {
    return SkiaRsSvgMatrixDesc{
            static_cast<uint32_t>(m.getType()),
            m.getScaleX(),
            m.getSkewY(),
            m.getSkewX(),
            m.getScaleY(),
            m.getTranslateX(),
            m.getTranslateY(),
    };
}

struct Resources {
    explicit Resources(const SkPaint& paint) : fPaintServer(rust_svg_color(paint.getColor())) {}

    SkString fPaintServer;
    SkString fColorFilter;
};

static bool RequiresViewportReset(const SkPaint& paint) {
    SkShader* shader = paint.getShader();
    if (!shader) {
        return false;
    }

    SkTileMode xy[2];
    SkImage* image = shader->isAImage(nullptr, xy);
    if (!image) {
        return false;
    }

    return skia_rs_svg_writer_requires_viewport_reset(
            static_cast<uint32_t>(xy[0]), static_cast<uint32_t>(xy[1]));
}

static void AddPath(const sktext::GlyphRun& glyphRun,
                    const SkPoint& offset,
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
                Rec* rec = reinterpret_cast<Rec*>(ctx);
                if (path) {
                    SkMatrix total = mx;
                    total.postTranslate(rec->fPos->fX + rec->fOffset.fX,
                                        rec->fPos->fY + rec->fOffset.fY);
                    rec->fBuilder->addPath(*path, total);
                }
                rec->fPos += 1;
            },
            &rec);
}

static sk_sp<SkData> EncodePng(const SkPixmap& pixmap,
                               SkSVGCanvas::EncodePngCallback pngEncoder) {
    SkDynamicMemoryWStream stream;
    if (!pngEncoder(&stream, pixmap)) {
        return nullptr;
    }
    return stream.detachAsData();
}

static sk_sp<SkData> EncodePng(SkImage* image, SkSVGCanvas::EncodePngCallback pngEncoder) {
    sk_sp<SkImage> rasterImage = image->makeRasterImage(nullptr);
    if (!rasterImage) {
        return nullptr;
    }

    SkPixmap pixmap;
    if (!rasterImage->peekPixels(&pixmap)) {
        return nullptr;
    }

    return EncodePng(pixmap, pngEncoder);
}

static SkString AsDataUriString(SkImage* image, SkSVGCanvas::EncodePngCallback pngEncoder) {
    SkASSERT(!image->isTextureBacked());

    bool isJpeg = false;
    sk_sp<const SkData> imageData = image->refEncodedData();
    if (imageData) {
        uint32_t sig = skia_rs_svg_writer_detect_image_signature(
                static_cast<const uint8_t*>(imageData->data()), imageData->size());
        if (sig == 2) {
            isJpeg = true;
        } else if (sig != 1) {
            imageData = EncodePng(image, pngEncoder);
            if (!imageData) {
                return SkString();
            }
        }
    } else {
        imageData = EncodePng(image, pngEncoder);
        if (!imageData) {
            return SkString();
        }
    }

    SkiaRsSvgWriterBytes uriBytes{nullptr, 0, 0};
    skia_rs_svg_writer_encode_data_uri(
            static_cast<const uint8_t*>(imageData->data()), imageData->size(), isJpeg, &uriBytes);
    return take_rust_string(uriBytes);
}

}  // namespace

// ============================================================================
// SkSVGCanvas (`src/svg/SkSVGCanvas.cpp`)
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
#endif  // defined(SK_CODEC_ENCODES_PNG_WITH_RUST)
        };
    }
#else
    if (!opts.pngEncoder) {
        SK_ABORT("Must set a PNG encoder to make SVG canvas");
    }
#endif  // !defined(SK_DISABLE_LEGACY_SVG_FACTORIES)

    const auto size = bounds.roundOut().size();
    const uint32_t xml_flags = skia_rs_svg_writer_xml_flags(static_cast<uint32_t>(opts.flags));

    auto svgDevice =
            SkSVGDevice::Make(size, std::make_unique<SkXMLStreamWriter>(writer, xml_flags), opts);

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
// SkSVGDevice nested types (`src/svg/SkSVGDevice.cpp`)
// ============================================================================

class SkSVGDevice::ResourceBucket : ::SkNoncopyable {
public:
    ResourceBucket() : fState(skia_rs_svg_writer_state_new()) {}
    ~ResourceBucket() { skia_rs_svg_writer_state_destroy(fState); }

    SkiaRsSvgWriterState* state() const { return fState; }

private:
    SkiaRsSvgWriterState* fState;
};

struct SkSVGDevice::MxCp {
    SK_ONLY_STACK_ALLOCATABLE;

    const SkMatrix* fMatrix;
    const SkClipStack* fClipStack;

    MxCp(const SkMatrix* mx, const SkClipStack* cs) : fMatrix(mx), fClipStack(cs) {}
    explicit MxCp(SkSVGDevice* device) : fMatrix(&device->localToDevice()), fClipStack(&device->cs()) {}
};

class SkSVGDevice::AutoElement : ::SkNoncopyable {
public:
    AutoElement(const char name[], const AutoElement& parent)
            : fWriter(parent.fWriter)
            , fPngEncoder(parent.fPngEncoder)
            , fResourceBucket(nullptr) {
        fWriter->startElement(name);
    }

    AutoElement(const char name[], SkSVGDevice* svgdev)
            : fWriter(svgdev->fWriter.get())
            , fPngEncoder(svgdev->fOpts.pngEncoder)
            , fResourceBucket(nullptr) {
        fWriter->startElement(name);
    }

    AutoElement(const char name[],
                SkSVGDevice* svgdev,
                ResourceBucket* bucket,
                const MxCp& mc,
                const SkPaint& paint)
            : fWriter(svgdev->fWriter.get())
            , fPngEncoder(svgdev->fOpts.pngEncoder)
            , fResourceBucket(bucket) {
        svgdev->syncClipStack(*mc.fClipStack);
        Resources res = this->addResources(mc, paint);

        fWriter->startElement(name);

        if (paint.getPathEffect() != nullptr) {
            SkDebugf("Unsupported path effect in addPaint.");
        }

        const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
        const SkiaRsSvgPaintDesc paintDesc = to_paint_desc(paint);
        const SkiaRsSvgMatrixDesc matrixDesc = to_matrix_desc(*mc.fMatrix);
        skia_rs_svg_writer_emit_paint_and_transform(
                &sink,
                &paintDesc,
                reinterpret_cast<const uint8_t*>(res.fPaintServer.c_str()),
                res.fPaintServer.size(),
                reinterpret_cast<const uint8_t*>(res.fColorFilter.c_str()),
                res.fColorFilter.size(),
                &matrixDesc);
    }

    ~AutoElement() { fWriter->endElement(); }

    void addAttribute(const char name[], const char val[]) { fWriter->addAttribute(name, val); }

    void addAttribute(const char name[], const SkString& val) {
        fWriter->addAttributeLen(name, val.c_str(), val.size());
    }

    void addRectAttributes(const SkRect& rect) {
        const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
        skia_rs_svg_writer_emit_rect_attrs(&sink, rect.x(), rect.y(), rect.width(), rect.height());
    }

    void addPathAttributes(const SkPath& path, SkParsePath::PathEncoding encoding) {
        this->addAttribute("d", SkParsePath::ToSVGString(path, encoding));
    }

    void addTextAttributes(const SkFont& font) {
        sk_sp<SkTypeface> tface = font.refTypeface();
        SkASSERT(tface);
        const SkFontStyle style = tface->fontStyle();

        std::vector<SkString> families;
        if (sk_sp<SkTypeface::LocalizedStrings> iter{tface->createFamilyNameIterator()}) {
            SkTypeface::LocalizedString familyString;
            while (iter->next(&familyString)) {
                families.push_back(std::move(familyString.fString));
            }
        }

        std::vector<const uint8_t*> ptrs;
        std::vector<size_t> lens;
        ptrs.reserve(families.size());
        lens.reserve(families.size());
        for (const auto& f : families) {
            ptrs.push_back(reinterpret_cast<const uint8_t*>(f.c_str()));
            lens.push_back(f.size());
        }

        const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
        skia_rs_svg_writer_emit_text_font_attrs(
                &sink,
                font.getSize(),
                style.weight(),
                style.width(),
                static_cast<uint32_t>(style.slant()),
                ptrs.empty() ? nullptr : ptrs.data(),
                lens.empty() ? nullptr : lens.data(),
                families.size());
    }

private:
    Resources addResources(const MxCp&, const SkPaint& paint) {
        Resources resources(paint);

        if (paint.getShader()) {
            AutoElement defs("defs", *this);
            this->addShaderResources(paint, &resources);
        }

        if (const SkColorFilter* cf = paint.getColorFilter()) {
            this->addColorFilterResources(*cf, &resources);
        }

        return resources;
    }

    void addShaderResources(const SkPaint& paint, Resources* resources) {
        const SkShader* shader = paint.getShader();
        SkASSERT(shader);

        if (as_SB(shader)->type() == SkShaderBase::ShaderType::kColor) {
            auto colorShader = static_cast<const SkColorShader*>(shader);
            resources->fPaintServer = rust_svg_color(colorShader->color().toSkColor());
        } else if (as_SB(shader)->asGradient() != SkShaderBase::GradientType::kNone) {
            this->addGradientShaderResources(shader, resources);
        } else if (shader->isAImage()) {
            this->addImageShaderResources(shader, resources);
        }
    }

    void addGradientShaderResources(const SkShader* shader, Resources* resources) {
        SkASSERT(shader);

        SkShaderBase::GradientInfo grInfo;
        const auto gradient_type = as_SB(shader)->asGradient(&grInfo);

        uint32_t rustKind = 0;
        switch (gradient_type) {
            case SkShaderBase::GradientType::kLinear:
                rustKind = 0;
                break;
            case SkShaderBase::GradientType::kRadial:
                rustKind = 1;
                break;
            case SkShaderBase::GradientType::kConical:
                rustKind = 2;
                break;
            default:
                return;
        }

        AutoSTArray<16, SkColor4f> grColors(grInfo.fColorCount);
        AutoSTArray<16, SkScalar> grOffsets(grInfo.fColorCount);
        grInfo.fColors = grColors.get();
        grInfo.fColorOffsets = grOffsets.get();

        SkMatrix localMatrix;
        as_SB(shader)->asGradient(&grInfo, &localMatrix);
        SkASSERT(grInfo.fColorCount <= grColors.count());
        SkASSERT(grInfo.fColorCount <= grOffsets.count());
        SkASSERT(grColors.size() > 0);

        AutoSTArray<16, uint32_t> stopColors(grInfo.fColorCount);
        for (int i = 0; i < grInfo.fColorCount; ++i) {
            stopColors[i] = grInfo.fColors[i].toSkColor();
        }

        const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
        const SkiaRsSvgMatrixDesc matDesc = to_matrix_desc(localMatrix);
        SkiaRsSvgWriterBytes urlBytes{nullptr, 0, 0};
        if (skia_rs_svg_writer_emit_gradient_def(
                    fResourceBucket->state(),
                    &sink,
                    rustKind,
                    grInfo.fPoint[0].x(),
                    grInfo.fPoint[0].y(),
                    grInfo.fPoint[1].x(),
                    grInfo.fPoint[1].y(),
                    grInfo.fRadius[0],
                    grInfo.fRadius[1],
                    &matDesc,
                    stopColors.get(),
                    grInfo.fColorOffsets,
                    static_cast<size_t>(grInfo.fColorCount),
                    &urlBytes)) {
            resources->fPaintServer = take_rust_string(urlBytes);
        }
    }

    void addColorFilterResources(const SkColorFilter& cf, Resources* resources) {
        SkColor filterColor;
        SkBlendMode bm;
        if (!cf.asAColorMode(&filterColor, &bm)) {
            return;
        }

        const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
        SkiaRsSvgWriterBytes urlBytes{nullptr, 0, 0};
        if (skia_rs_svg_writer_emit_color_filter(
                    fResourceBucket->state(),
                    &sink,
                    filterColor,
                    static_cast<uint32_t>(bm),
                    &urlBytes)) {
            resources->fColorFilter = take_rust_string(urlBytes);
        }
    }

    void addImageShaderResources(const SkShader* shader, Resources* resources) {
        SkMatrix outMatrix;
        SkTileMode xy[2];
        SkImage* image = shader->isAImage(&outMatrix, xy);
        SkASSERT(image);

        SkString dataUri = AsDataUriString(image, fPngEncoder);
        if (dataUri.isEmpty()) {
            return;
        }

        const SkIRect imageSize = image->bounds();
        const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
        SkiaRsSvgWriterBytes urlBytes{nullptr, 0, 0};
        skia_rs_svg_writer_emit_image_pattern(
                fResourceBucket->state(),
                &sink,
                imageSize.width(),
                imageSize.height(),
                static_cast<uint32_t>(xy[0]),
                static_cast<uint32_t>(xy[1]),
                reinterpret_cast<const uint8_t*>(dataUri.c_str()),
                dataUri.size(),
                &urlBytes);
        resources->fPaintServer = take_rust_string(urlBytes);
    }

    raw_ptr<SkXMLWriter> fWriter;
    SkSVGCanvas::EncodePngCallback fPngEncoder = nullptr;
    raw_ptr<ResourceBucket> fResourceBucket;
};

// ============================================================================
// SkSVGDevice methods (`src/svg/SkSVGDevice.cpp`)
// ============================================================================

sk_sp<SkDevice> SkSVGDevice::Make(const SkISize& size,
                                  std::unique_ptr<SkXMLWriter> writer,
                                  SkSVGCanvas::Options opts) {
    return writer ? sk_sp<SkDevice>(new SkSVGDevice(size, std::move(writer), opts)) : nullptr;
}

SkSVGDevice::SkSVGDevice(const SkISize& size,
                         std::unique_ptr<SkXMLWriter> writer,
                         SkSVGCanvas::Options opts)
        : SkClipStackDevice(SkImageInfo::MakeUnknown(size.fWidth, size.fHeight), SkSurfaceProps())
        , fWriter(std::move(writer))
        , fResourceBucket(new ResourceBucket)
        , fOpts(opts) {
    SkASSERT(fWriter);

    fWriter->writeHeader();

    // The root <svg> tag gets closed by the destructor.
    fRootElement = std::make_unique<AutoElement>("svg", this);

    const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
    skia_rs_svg_writer_emit_root_attrs(&sink, size.width(), size.height());
}

SkSVGDevice::~SkSVGDevice() {
    // Pop order is important.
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
    TArray<const SkClipStack::Element*> elems;
    TArray<uint32_t> genIds;

    SkClipStack::B2TIter iter(cs);
    while (const SkClipStack::Element* elem = iter.next()) {
        elems.push_back(elem);
        genIds.push_back(elem->getGenID());
    }

    SkiaRsSvgClipDiff diff{0, 0};
    skia_rs_svg_writer_sync_clip_stack(
            fResourceBucket->state(), genIds.data(), static_cast<size_t>(genIds.size()), &diff);

    // Discard out-of-date stack top.
    for (size_t i = 0; i < diff.pop_count; ++i) {
        fClipStack.pop_back();
    }

    const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());

    // Rebuild the top.
    for (size_t i = diff.push_start_index; i < static_cast<size_t>(elems.size()); ++i) {
        const SkClipStack::Element* e = elems[SkToInt(i)];
        uint32_t kind = 4;  // Shader default
        float x = 0, y = 0, w = 0, h = 0, rx = 0, ry = 0;
        SkString pathD;
        bool isEvenOdd = false;

        switch (e->getDeviceSpaceType()) {
            case SkClipStack::Element::DeviceSpaceType::kEmpty:
                kind = 0;
                break;
            case SkClipStack::Element::DeviceSpaceType::kRect: {
                kind = 1;
                const SkRect& r = e->getDeviceSpaceRect();
                x = r.x();
                y = r.y();
                w = r.width();
                h = r.height();
                break;
            }
            case SkClipStack::Element::DeviceSpaceType::kRRect: {
                kind = 2;
                const auto& rr = e->getDeviceSpaceRRect();
                const auto radii = rr.getSimpleRadii();
                x = rr.rect().x();
                y = rr.rect().y();
                w = rr.rect().width();
                h = rr.rect().height();
                rx = radii.x();
                ry = radii.y();
                break;
            }
            case SkClipStack::Element::DeviceSpaceType::kPath: {
                kind = 3;
                const auto& p = e->getDeviceSpacePath();
                pathD = SkParsePath::ToSVGString(p, this->pathEncoding());
                isEvenOdd = (p.getFillType() == SkPathFillType::kEvenOdd);
                break;
            }
            case SkClipStack::Element::DeviceSpaceType::kShader:
                kind = 4;
                break;
        }

        SkiaRsSvgWriterBytes urlBytes{nullptr, 0, 0};
        skia_rs_svg_writer_emit_clip_path_def(
                &sink,
                e->getGenID(),
                kind,
                x,
                y,
                w,
                h,
                rx,
                ry,
                reinterpret_cast<const uint8_t*>(pathD.c_str()),
                pathD.size(),
                isEvenOdd,
                &urlBytes);
        SkString clipUrl = take_rust_string(urlBytes);

        auto clip_grp = std::make_unique<AutoElement>("g", this);
        clip_grp->addAttribute("clip-path", clipUrl);

        fClipStack.push_back({std::move(clip_grp), e->getGenID()});
    }
}

void SkSVGDevice::drawPaint(const SkPaint& paint) {
    AutoElement rect("rect", this, fResourceBucket.get(), MxCp(this), paint);
    rect.addRectAttributes(
            SkRect::MakeWH(SkIntToScalar(this->width()), SkIntToScalar(this->height())));
}

void SkSVGDevice::drawAnnotation(const SkRect& rect, const char key[], SkData* value) {
    if (!value) {
        return;
    }

    if (!strcmp(SkAnnotationKeys::URL_Key(), key) ||
        !strcmp(SkAnnotationKeys::Link_Named_Dest_Key(), key)) {
        this->cs().save();
        this->cs().clipRect(rect, this->localToDevice(), SkClipOp::kIntersect, true);
        SkRect transformedRect = this->cs().bounds(this->getGlobalBounds());
        this->cs().restore();
        if (transformedRect.isEmpty()) {
            return;
        }

        const size_t urlLen = value->size() > 0 ? value->size() - 1 : 0;
        const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
        skia_rs_svg_writer_emit_annotation(
                &sink,
                static_cast<const uint8_t*>(value->data()),
                urlLen,
                transformedRect.x(),
                transformedRect.y(),
                transformedRect.width(),
                transformedRect.height());
    }
}

void SkSVGDevice::drawPoints(SkCanvas::PointMode mode,
                             SkSpan<const SkPoint> pts,
                             const SkPaint& paint) {
    SkPathBuilder path;

    const size_t count = pts.size();
    switch (mode) {
        case SkCanvas::kPoints_PointMode:
            for (const auto& pt : pts) {
                path.moveTo(pt);
                path.lineTo(pt);
            }
            break;
        case SkCanvas::kLines_PointMode:
            for (size_t i = 1; i < count; i += 2) {
                path.moveTo(pts[i - 1]);
                path.lineTo(pts[i]);
            }
            break;
        case SkCanvas::kPolygon_PointMode:
            if (count > 1) {
                path.addPolygon(pts, false);
            }
            break;
    }

    this->drawPath(path.detach(), paint);
}

void SkSVGDevice::drawRect(const SkRect& r, const SkPaint& paint) {
    if (paint.getPathEffect()) {
        this->drawPath(SkPath::Rect(r), paint);
        return;
    }

    std::unique_ptr<AutoElement> svg;
    if (RequiresViewportReset(paint)) {
        svg = std::make_unique<AutoElement>("svg", this, fResourceBucket.get(), MxCp(this), paint);
        svg->addRectAttributes(r);
    }

    AutoElement rect("rect", this, fResourceBucket.get(), MxCp(this), paint);

    if (svg) {
        const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
        skia_rs_svg_writer_emit_viewport_reset_rect_attrs(&sink);
    } else {
        rect.addRectAttributes(r);
    }
}

void SkSVGDevice::drawOval(const SkRect& oval, const SkPaint& paint) {
    if (paint.getPathEffect()) {
        this->drawPath(SkPath::Oval(oval), paint);
        return;
    }

    AutoElement ellipse("ellipse", this, fResourceBucket.get(), MxCp(this), paint);
    const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
    skia_rs_svg_writer_emit_oval_attrs(
            &sink, oval.centerX(), oval.centerY(), oval.width() / 2, oval.height() / 2);
}

void SkSVGDevice::drawRRect(const SkRRect& rr, const SkPaint& paint) {
    if (paint.getPathEffect()) {
        this->drawPath(SkPath::RRect(rr), paint);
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

    AutoElement elem("path", this, fResourceBucket.get(), MxCp(this), *path_paint);
    elem.addPathAttributes(*pathPtr, this->pathEncoding());

    if (pathPtr->getFillType() == SkPathFillType::kEvenOdd) {
        elem.addAttribute("fill-rule", "evenodd");
    }
}

void SkSVGDevice::drawBitmapCommon(const MxCp& mc, const SkBitmap& bm, const SkPaint& paint) {
    sk_sp<SkData> pngData = EncodePng(bm.pixmap(), fOpts.pngEncoder);
    if (!pngData) {
        return;
    }

    const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
    SkiaRsSvgWriterBytes hrefBytes{nullptr, 0, 0};
    skia_rs_svg_writer_emit_bitmap_def(
            fResourceBucket->state(),
            &sink,
            bm.width(),
            bm.height(),
            static_cast<const uint8_t*>(pngData->data()),
            pngData->size(),
            &hrefBytes);
    SkString imageHref = take_rust_string(hrefBytes);

    {
        AutoElement imageUse("use", this, fResourceBucket.get(), mc, paint);
        imageUse.addAttribute("xlink:href", imageHref);
    }
}

void SkSVGDevice::drawImageRect(const SkImage* image,
                                const SkRect* src,
                                const SkRect& dst,
                                const SkSamplingOptions& sampling,
                                const SkPaint& paint,
                                SkCanvas::SrcRectConstraint constraint) {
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

void SkSVGDevice::onDrawGlyphRunList(SkCanvas* canvas,
                                     const sktext::GlyphRunList& glyphRunList,
                                     const SkPaint& paint) {
    SkASSERT(!glyphRunList.hasRSXForm());
    const bool draw_as_path = skia_rs_svg_writer_should_convert_text_to_paths(
            static_cast<uint32_t>(fOpts.flags), paint.getPathEffect() != nullptr);

    if (draw_as_path) {
        SkPathBuilder builder;
        for (auto& glyphRun : glyphRunList) {
            AddPath(glyphRun, glyphRunList.origin(), &builder);
        }

        this->drawPath(builder.detach(), paint);
        return;
    }

    static_assert(sizeof(SkPoint) == 2 * sizeof(float) && offsetof(SkPoint, fX) == 0 &&
                          offsetof(SkPoint, fY) == sizeof(float),
                  "SkPoint must be tightly packed [fX, fY]");

    const SkiaRsSvgXmlSink sink = make_xml_sink(fWriter.get());
    const SkPoint origin = glyphRunList.origin();

    for (auto& glyphRun : glyphRunList) {
        AutoElement elem("text", this, fResourceBucket.get(), MxCp(this), paint);
        elem.addTextAttributes(glyphRun.font());

        const size_t runSize = glyphRun.runSize();
        AutoSTArray<64, SkUnichar> unichars(runSize);
        SkFontPriv::GlyphsToUnichars(
                glyphRun.font(), glyphRun.glyphsIDs().data(), runSize, unichars.get());

        const auto positions = glyphRun.positions();
        skia_rs_svg_writer_emit_text_run(
                &sink,
                origin.fX,
                origin.fY,
                unichars.get(),
                positions.empty() ? nullptr : reinterpret_cast<const float*>(positions.data()),
                runSize);
    }
}

void SkSVGDevice::drawVertices(const SkVertices*, sk_sp<SkBlender>, const SkPaint&, bool) {
    // todo
}

void SkSVGDevice::drawMesh(const SkMesh&, sk_sp<SkBlender>, const SkPaint&) {
    // todo
}
