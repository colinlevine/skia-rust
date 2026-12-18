/*
 * Safe Rust bridge for:
 *   src/ports/SkFontHost_FreeType.cpp
 *   src/ports/SkFontHost_FreeType_common.cpp
 * (Phase 6A P6A.8 skia-rs-freetype).
 */

#include "include/core/SkBBHFactory.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkGraphics.h"
#include "include/core/SkImage.h"
#include "include/core/SkOpenTypeSVGDecoder.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkScalar.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTileMode.h"
#include "include/effects/SkGradient.h"
#include "include/ports/SkFontScanner_FreeType.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDescriptor.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskGamma.h"
#include "src/core/SkScalerContext.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/ports/SkFontHost_FreeType_common.h"
#include "src/ports/SkFontScanner_FreeType_priv.h"
#include "src/ports/SkTypeface_FreeType.h"
#include "src/rust_bridge/gen/skia_rs_freetype.h"
#include "src/sfnt/SkOTUtils.h"

#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

using namespace skia_private;

#ifndef SK_OUTLINE_EMBOLDEN_DIVISOR
#    ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
#        define SK_OUTLINE_EMBOLDEN_DIVISOR 34
#    else
#        define SK_OUTLINE_EMBOLDEN_DIVISOR 24
#    endif
#endif

#ifdef SK_DEBUG
const char* SkTraceFtrGetError(int e) {
    return skia_rs_freetype_error_string(e);
}
#endif

namespace {

constexpr bool kFtBridgeApplyGammaToA8 =
#ifdef SK_GAMMA_APPLY_TO_A8
    true;
#else
    false;
#endif

constexpr bool kFtBridgeUseFreeTypeEmbolden =
#ifdef SK_USE_FREETYPE_EMBOLDEN
    true;
#else
    false;
#endif

constexpr bool kFtBridgeIsAndroidFramework =
#ifdef SK_BUILD_FOR_ANDROID_FRAMEWORK
    true;
#else
    false;
#endif

constexpr bool kFtBridgePMIsBGRA =
#ifdef SK_PMCOLOR_IS_BGRA
    true;
#else
    false;
#endif

constexpr uint16_t kFtBridgeBitsCOLRv0 = 1;
constexpr uint16_t kFtBridgeBitsCOLRv1 = 2;
constexpr uint16_t kFtBridgeBitsSVG    = 3;

constexpr uint8_t kFtBridgePixelModeBGRA = 7;

constexpr int kFtBridgeMaxC2GCacheCount = 512;

SkMutex& ft_bridge_mutex() {
    static SkMutex& mutex = *(new SkMutex);
    return mutex;
}

size_t ft_bridge_stream_read(void* ctx, size_t offset, uint8_t* buf, size_t count) {
    auto* stream = static_cast<SkStreamAsset*>(ctx);
    if (!stream || count == 0) {
        return 0;
    }
    if (!stream->seek(offset)) {
        return 0;
    }
    return stream->read(buf, count);
}

FreeTypeStreamDesc ft_bridge_make_stream_desc(SkStreamAsset* stream) {
    FreeTypeStreamDesc desc{};
    if (!stream) {
        return desc;
    }
    desc.length = stream->getLength();
    const void* mem = stream->getMemoryBase();
    if (mem) {
        desc.memory_base = static_cast<const uint8_t*>(mem);
        desc.stream_ctx = nullptr;
        desc.read_fn = nullptr;
    } else {
        desc.memory_base = nullptr;
        desc.stream_ctx = stream;
        desc.read_fn = ft_bridge_stream_read;
    }
    return desc;
}

// Path callbacks forwarding into SkPathBuilder.
void ft_bridge_path_move_to(void* ctx, float x, float y) {
    static_cast<SkPathBuilder*>(ctx)->moveTo(x, y);
}
void ft_bridge_path_line_to(void* ctx, float x, float y) {
    static_cast<SkPathBuilder*>(ctx)->lineTo(x, y);
}
void ft_bridge_path_quad_to(void* ctx, float cx, float cy, float x, float y) {
    static_cast<SkPathBuilder*>(ctx)->quadTo(cx, cy, x, y);
}
void ft_bridge_path_cubic_to(
        void* ctx, float c1x, float c1y, float c2x, float c2y, float x, float y) {
    static_cast<SkPathBuilder*>(ctx)->cubicTo(c1x, c1y, c2x, c2y, x, y);
}
void ft_bridge_path_close(void* ctx) {
    static_cast<SkPathBuilder*>(ctx)->close();
}

FreeTypePathCallbacks ft_bridge_make_path_callbacks(SkPathBuilder* builder) {
    FreeTypePathCallbacks cb{};
    cb.ctx = builder;
    cb.move_to = ft_bridge_path_move_to;
    cb.line_to = ft_bridge_path_line_to;
    cb.quad_to = ft_bridge_path_quad_to;
    cb.cubic_to = ft_bridge_path_cubic_to;
    cb.close = ft_bridge_path_close;
    return cb;
}

SkPath ft_bridge_verbs_to_path(const FreeTypePathVerb* verbs, size_t count) {
    SkPathBuilder builder;
    for (size_t i = 0; i < count; ++i) {
        const FreeTypePathVerb& v = verbs[i];
        switch (v.kind) {
            case 0:
                builder.moveTo(v.coords[0], v.coords[1]);
                break;
            case 1:
                builder.lineTo(v.coords[0], v.coords[1]);
                break;
            case 2:
                builder.quadTo(v.coords[0], v.coords[1], v.coords[2], v.coords[3]);
                break;
            case 3:
                builder.cubicTo(
                        v.coords[0], v.coords[1], v.coords[2], v.coords[3], v.coords[4],
                        v.coords[5]);
                break;
            case 4:
                builder.close();
                break;
            default:
                break;
        }
    }
    return builder.detach();
}

void ft_bridge_configure_colr_paint(const FreeTypeColrPaintSpec& spec, SkPaint* paint) {
    if (spec.kind == 0) {
        paint->setShader(nullptr);
        paint->setColor(SkColor4f{spec.color[0], spec.color[1], spec.color[2], spec.color[3]});
        return;
    }

    std::vector<SkColor4f> colors(spec.stop_count);
    for (size_t i = 0; i < spec.stop_count; ++i) {
        colors[i] = SkColor4f{
                spec.colors[i * 4 + 0],
                spec.colors[i * 4 + 1],
                spec.colors[i * 4 + 2],
                spec.colors[i * 4 + 3],
        };
    }
    SkSpan<const SkScalar> stops(spec.stops, spec.stop_count);
    SkTileMode tileMode = static_cast<SkTileMode>(spec.tile_mode);
    SkGradient grad{
            {colors, stops, tileMode, SkColorSpace::MakeSRGB()},
            SkGradient::Interpolation{
                    SkGradient::Interpolation::InPremul::kNo,
                    SkGradient::Interpolation::ColorSpace::kSRGB,
                    SkGradient::Interpolation::HueMethod::kShorter,
            },
    };

    paint->setColor(SK_ColorBLACK);
    if (spec.kind == 1) {
        SkPoint pts[2] = {{spec.p0[0], spec.p0[1]}, {spec.p1[0], spec.p1[1]}};
        paint->setShader(SkShaders::LinearGradient(pts, grad));
    } else if (spec.kind == 2) {
        SkPoint start{spec.p0[0], spec.p0[1]};
        SkPoint end{spec.p1[0], spec.p1[1]};
        paint->setShader(
                SkShaders::TwoPointConicalGradient(start, spec.r0, end, spec.r1, grad, nullptr));
    } else if (spec.kind == 3) {
        SkPoint center{spec.p0[0], spec.p0[1]};
        paint->setShader(SkShaders::SweepGradient(
                center, spec.start_angle, spec.end_angle, grad, nullptr));
    }
}

void ft_bridge_colrv0_translate(void* ctx, float dx, float dy) {
    static_cast<SkCanvas*>(ctx)->translate(dx, dy);
}

void ft_bridge_colrv0_draw_layer(
        void* ctx, uint32_t color, bool antiAlias, const FreeTypePathVerb* verbs, size_t count) {
    auto* canvas = static_cast<SkCanvas*>(ctx);
    SkPaint paint;
    paint.setAntiAlias(antiAlias);
    paint.setColor(color);
    canvas->drawPath(ft_bridge_verbs_to_path(verbs, count), paint);
}

void ft_bridge_colrv1_save(void* ctx) {
    static_cast<SkCanvas*>(ctx)->save();
}
void ft_bridge_colrv1_restore(void* ctx) {
    static_cast<SkCanvas*>(ctx)->restore();
}
void ft_bridge_colrv1_save_layer(void* ctx, bool hasBlend, uint8_t blendMode) {
    auto* canvas = static_cast<SkCanvas*>(ctx);
    if (hasBlend) {
        SkPaint blendPaint;
        blendPaint.setBlendMode(static_cast<SkBlendMode>(blendMode));
        canvas->saveLayer(nullptr, &blendPaint);
    } else {
        canvas->saveLayer(nullptr, nullptr);
    }
}
void ft_bridge_colrv1_translate(void* ctx, float dx, float dy) {
    static_cast<SkCanvas*>(ctx)->translate(dx, dy);
}
void ft_bridge_colrv1_concat(void* ctx, const float* mat9) {
    SkMatrix m;
    m.set9(mat9);
    static_cast<SkCanvas*>(ctx)->concat(m);
}
void ft_bridge_colrv1_clip_polygon(void* ctx, const float* pts8) {
    SkPath poly = SkPath::Polygon(
            {{{pts8[0], pts8[1]}, {pts8[2], pts8[3]}, {pts8[4], pts8[5]}, {pts8[6], pts8[7]}}},
            true);
    if (!poly.isEmpty()) {
        static_cast<SkCanvas*>(ctx)->clipPath(poly, true);
    }
}
void ft_bridge_colrv1_clip_path(void* ctx, const FreeTypePathVerb* verbs, size_t count) {
    SkPath path = ft_bridge_verbs_to_path(verbs, count);
    static_cast<SkCanvas*>(ctx)->clipPath(path, true);
}
void ft_bridge_colrv1_draw_paint(void* ctx, const FreeTypeColrPaintSpec* spec) {
    SkPaint paint;
    ft_bridge_configure_colr_paint(*spec, &paint);
    static_cast<SkCanvas*>(ctx)->drawPaint(paint);
}
void ft_bridge_colrv1_draw_path(void* ctx,
                                const FreeTypePathVerb* verbs,
                                size_t count,
                                const FreeTypeColrPaintSpec* spec) {
    SkPaint paint;
    paint.setAntiAlias(true);
    ft_bridge_configure_colr_paint(*spec, &paint);
    static_cast<SkCanvas*>(ctx)->drawPath(ft_bridge_verbs_to_path(verbs, count), paint);
}

void ft_bridge_ps_glyph_name_cb(void* ctx, size_t idx, const char* s) {
    auto* dstArray = static_cast<SkString*>(ctx);
    if (dstArray) {
        dstArray[idx] = s;
    }
}

void ft_bridge_scale_bitmap_glyph(FT_Face face,
                                  const SkGlyph& glyph,
                                  void* imageBuffer,
                                  const SkMatrix& bitmapTransform,
                                  const SkMaskGamma::PreBlend& preBlend,
                                  const FreeTypeGenerateImageResult& res) {
    const SkMask::Format maskFormat = glyph.maskFormat();
    const SkColorType srcColorType =
            (res.bitmap_pixel_mode == kFtBridgePixelModeBGRA) ? kN32_SkColorType
                                                              : kAlpha_8_SkColorType;
    const SkMask::Format srcMaskFormat =
            (srcColorType == kN32_SkColorType) ? SkMask::kARGB32_Format : SkMask::kA8_Format;

    SkBitmap unscaledBitmap;
    unscaledBitmap.setInfo(SkImageInfo::Make(
            res.bitmap_width, res.bitmap_rows, srcColorType, kPremul_SkAlphaType));
    if (!unscaledBitmap.tryAllocPixels()) {
        std::memset(imageBuffer, 0, glyph.rowBytes() * glyph.height());
        return;
    }
    skia_rs_freetype_utils_copy_ft_bitmap(
            face,
            static_cast<uint8_t>(srcMaskFormat),
            static_cast<size_t>(unscaledBitmap.width()),
            static_cast<size_t>(unscaledBitmap.height()),
            static_cast<uint8_t*>(unscaledBitmap.getPixels()),
            unscaledBitmap.rowBytes(),
            kFtBridgePMIsBGRA);

    const SkColorType dstColorType =
            (maskFormat == SkMask::kARGB32_Format) ? kN32_SkColorType : kAlpha_8_SkColorType;
    int bitmapRowBytes = 0;
    if (maskFormat != SkMask::kBW_Format && maskFormat != SkMask::kLCD16_Format) {
        bitmapRowBytes = glyph.rowBytes();
    }
    SkBitmap dstBitmap;
    dstBitmap.setInfo(
            SkImageInfo::Make(glyph.width(), glyph.height(), dstColorType, kPremul_SkAlphaType),
            bitmapRowBytes);
    if (maskFormat == SkMask::kBW_Format || maskFormat == SkMask::kLCD16_Format) {
        if (!dstBitmap.tryAllocPixels()) {
            std::memset(imageBuffer, 0, glyph.rowBytes() * glyph.height());
            return;
        }
    } else {
        dstBitmap.setPixels(imageBuffer);
    }

    SkCanvas canvas(dstBitmap);
    canvas.clear(SK_ColorTRANSPARENT);
    canvas.translate(-glyph.left(), -glyph.top());
    canvas.concat(bitmapTransform);
    canvas.translate(res.bitmap_left, -res.bitmap_top);

    SkSamplingOptions sampling(SkFilterMode::kLinear, SkMipmapMode::kNearest);
    canvas.drawImage(unscaledBitmap.asImage().get(), 0, 0, sampling, nullptr);

    if (maskFormat == SkMask::kBW_Format) {
        skia_rs_freetype_utils_pack_a8_to_a1(
                dstBitmap.getAddr8(0, 0),
                dstBitmap.rowBytes(),
                static_cast<size_t>(glyph.width()),
                static_cast<size_t>(glyph.height()),
                static_cast<uint8_t*>(imageBuffer),
                glyph.rowBytes());
    } else if (maskFormat == SkMask::kLCD16_Format) {
        skia_rs_freetype_utils_copy_a8_to_lcd16(
                dstBitmap.getAddr8(0, 0),
                dstBitmap.rowBytes(),
                static_cast<size_t>(dstBitmap.width()),
                static_cast<size_t>(dstBitmap.height()),
                static_cast<uint8_t*>(imageBuffer),
                glyph.rowBytes());
    }

    if (kFtBridgeApplyGammaToA8 && maskFormat == SkMask::kA8_Format && preBlend.isApplicable()) {
        skia_rs_freetype_utils_apply_preblend_a8(
                static_cast<uint8_t*>(imageBuffer),
                glyph.rowBytes(),
                static_cast<size_t>(glyph.width()),
                static_cast<size_t>(glyph.height()),
                preBlend.fG);
    }
}

}  // namespace

// ============================================================================
// SkScalerContextFTUtils (`SkFontHost_FreeType_common.h`)
// ============================================================================

void SkScalerContextFTUtils::init(SkColor fgColor, SkScalerContext::Flags flags) {
    fForegroundColor = fgColor;
    fFlags = flags;
}

bool SkScalerContextFTUtils::drawCOLRv0Glyph(FT_Face face,
                                             const SkGlyph& glyph,
                                             LoadGlyphFlags flags,
                                             SkSpan<SkColor> palette,
                                             SkCanvas* canvas) const {
    FreeTypeColrV0Callbacks cb{};
    cb.ctx = canvas;
    cb.translate = ft_bridge_colrv0_translate;
    cb.draw_layer = ft_bridge_colrv0_draw_layer;
    return skia_rs_freetype_utils_draw_colr_v0(
            face,
            glyph.getGlyphID(),
            flags,
            this->isSubpixel(),
            glyph.getSubXFixed(),
            glyph.getSubYFixed(),
            fForegroundColor,
            palette.data(),
            palette.size(),
            &cb);
}

bool SkScalerContextFTUtils::drawCOLRv1Glyph(FT_Face face,
                                             const SkGlyph& glyph,
                                             uint32_t /*loadGlyphFlags*/,
                                             SkSpan<SkColor> palette,
                                             SkCanvas* canvas) const {
    FreeTypeColrCanvasCallbacks cb{};
    cb.ctx = canvas;
    cb.save = ft_bridge_colrv1_save;
    cb.restore = ft_bridge_colrv1_restore;
    cb.save_layer = ft_bridge_colrv1_save_layer;
    cb.translate = ft_bridge_colrv1_translate;
    cb.concat_matrix = ft_bridge_colrv1_concat;
    cb.clip_polygon = ft_bridge_colrv1_clip_polygon;
    cb.clip_path = ft_bridge_colrv1_clip_path;
    cb.draw_paint = ft_bridge_colrv1_draw_paint;
    cb.draw_path = ft_bridge_colrv1_draw_path;
    return skia_rs_freetype_utils_draw_colr_v1(
            face,
            glyph.getGlyphID(),
            this->isSubpixel(),
            glyph.getSubXFixed(),
            glyph.getSubYFixed(),
            fForegroundColor,
            palette.data(),
            palette.size(),
            &cb);
}

bool SkScalerContextFTUtils::drawSVGGlyph(FT_Face face,
                                          const SkGlyph& glyph,
                                          LoadGlyphFlags /*flags*/,
                                          SkSpan<SkColor> palette,
                                          SkCanvas* canvas) const {
    FreeTypeSvgGlyphInfo info{};
    if (!skia_rs_freetype_utils_get_svg_glyph_info(
                face, this->isSubpixel(), glyph.getSubXFixed(), glyph.getSubYFixed(), &info)) {
        return false;
    }
    SkMatrix m;
    m.set9(info.matrix);
    canvas->concat(m);

    SkGraphics::OpenTypeSVGDecoderFactory svgFactory = SkGraphics::GetOpenTypeSVGDecoderFactory();
    if (!svgFactory) {
        return false;
    }
    auto svgDecoder = svgFactory(info.svg_document, info.svg_document_length);
    if (!svgDecoder) {
        return false;
    }
    return svgDecoder->render(*canvas, info.units_per_em, glyph.getGlyphID(),
                              fForegroundColor, palette);
}

void SkScalerContextFTUtils::generateGlyphImage(FT_Face face,
                                                const SkGlyph& glyph,
                                                void* imageBuffer,
                                                const SkMatrix& bitmapTransform,
                                                const SkMaskGamma::PreBlend& preBlend) const {
    FreeTypeGenerateImageResult res{};
    skia_rs_freetype_utils_generate_glyph_image(
            face,
            static_cast<uint16_t>(fFlags),
            static_cast<uint8_t>(glyph.maskFormat()),
            glyph.left(),
            glyph.top(),
            glyph.width(),
            glyph.height(),
            glyph.rowBytes(),
            glyph.getSubXFixed(),
            glyph.getSubYFixed(),
            bitmapTransform.isIdentity(),
            static_cast<uint8_t*>(imageBuffer),
            preBlend.isApplicable(),
            preBlend.fR,
            preBlend.fG,
            preBlend.fB,
            kFtBridgeApplyGammaToA8,
            kFtBridgePMIsBGRA,
            &res);
    if (res.status == 4) {
        ft_bridge_scale_bitmap_glyph(face, glyph, imageBuffer, bitmapTransform, preBlend, res);
    }
}

bool SkScalerContextFTUtils::generateGlyphPath(FT_Face face, SkPathBuilder* builder) const {
    FreeTypePathCallbacks cb = ft_bridge_make_path_callbacks(builder);
    return skia_rs_freetype_utils_generate_glyph_path(face, &cb);
}

bool SkScalerContextFTUtils::generateFacePath(FT_Face face,
                                              SkGlyphID glyphID,
                                              LoadGlyphFlags flags,
                                              SkPathBuilder* builder) const {
    FreeTypePathCallbacks cb = ft_bridge_make_path_callbacks(builder);
    return skia_rs_freetype_utils_generate_face_path(face, glyphID, flags, &cb);
}

bool SkScalerContextFTUtils::computeColrV1GlyphBoundingBox(FT_Face face,
                                                           SkGlyphID glyphID,
                                                           SkRect* bounds) {
    float b[4] = {0, 0, 0, 0};
    if (!skia_rs_freetype_utils_compute_colr_v1_bounds(face, glyphID, b)) {
        *bounds = SkRect::MakeEmpty();
        return false;
    }
    *bounds = SkRect::MakeLTRB(b[0], b[1], b[2], b[3]);
    return true;
}

// ============================================================================
// SkTypeface_FreeType::FaceRec
// ============================================================================

class SkTypeface_FreeType::FaceRec {
public:
    std::unique_ptr<SkStreamAsset> fSkStream;
    FreeTypeFaceHandle* fHandle = nullptr;
    FT_Face fFace = nullptr;

    static std::unique_ptr<FaceRec> Make(const SkTypeface_FreeType* typeface) {
        ft_bridge_mutex().assertHeld();
        std::unique_ptr<SkFontData> data = typeface->makeFontData();
        if (!data || !data->hasStream()) {
            return nullptr;
        }
        auto rec = std::unique_ptr<FaceRec>(new FaceRec(data->detachStream()));
        FreeTypeStreamDesc streamDesc = ft_bridge_make_stream_desc(rec->fSkStream.get());

        AutoSTMalloc<4, FreeTypePaletteOverride> ovs(data->getPaletteOverrideCount());
        for (int i = 0; i < data->getPaletteOverrideCount(); ++i) {
            ovs[i].index = data->getPaletteOverrides()[i].index;
            ovs[i].color = data->getPaletteOverrides()[i].color;
        }

        rec->fHandle = skia_rs_freetype_face_create(
                &streamDesc,
                data->getIndex(),
                data->getAxis(),
                data->getAxisCount(),
                data->getPaletteIndex(),
                ovs.get(),
                data->getPaletteOverrideCount());
        if (!rec->fHandle) {
            return nullptr;
        }
        rec->fFace = static_cast<FT_Face>(skia_rs_freetype_face_raw(rec->fHandle));
        return rec;
    }

    ~FaceRec() {
        ft_bridge_mutex().assertHeld();
        if (fHandle) {
            skia_rs_freetype_face_destroy(fHandle);
            fHandle = nullptr;
            fFace = nullptr;
        }
    }

    FT_Face face() const { return fFace; }

    SkSpan<SkColor> palette() const {
        size_t count = 0;
        const uint32_t* ptr = skia_rs_freetype_face_palette(fHandle, &count);
        return SkSpan<SkColor>(const_cast<SkColor*>(ptr), count);
    }

private:
    explicit FaceRec(std::unique_ptr<SkStreamAsset> stream) : fSkStream(std::move(stream)) {}
};

namespace {

class FtBridgeAutoAccess {
    SK_ONLY_STACK_ALLOCATABLE;

public:
    explicit FtBridgeAutoAccess(const SkTypeface_FreeType* tf) : fFaceRec(nullptr) {
        ft_bridge_mutex().acquire();
        fFaceRec = tf->getFaceRec();
    }

    ~FtBridgeAutoAccess() { ft_bridge_mutex().release(); }

    FT_Face face() const { return fFaceRec ? fFaceRec->face() : nullptr; }

private:
    SkTypeface_FreeType::FaceRec* fFaceRec;
};

class SkScalerContext_FreeType final : public SkScalerContext {
public:
    SkScalerContext_FreeType(const SkTypeface_FreeType& realTypeface,
                             const SkScalerContextEffects& effects,
                             const SkDescriptor* desc,
                             SkTypeface& proxyTypeface)
            : SkScalerContext(proxyTypeface, effects, desc) {
        SkAutoMutexExclusive ac(ft_bridge_mutex());
        fFaceRec = realTypeface.getFaceRec();
        if (!fFaceRec) {
            return;
        }
        fFace = fFaceRec->face();
        if (!fFace) {
            return;
        }

        SkVector scale;
        SkMatrix mat22Scalar;
        const bool computeSucceeded = fRec.computeMatrices(
                SkScalerContextRec::PreMatrixScale::kFull, &scale, &mat22Scalar);
        float mat9[9];
        mat22Scalar.get9(mat9);

        fScaler = skia_rs_freetype_scaler_create(
                fFace,
                static_cast<uint8_t>(fRec.fMaskFormat),
                static_cast<uint8_t>(fRec.getHinting()),
                fRec.fFlags,
                this->isVertical(),
                kFtBridgeIsAndroidFramework,
                SkGraphics::GetOpenTypeSVGDecoderFactory() != nullptr,
                computeSucceeded,
                scale.fX,
                scale.fY,
                mat9,
                SK_OUTLINE_EMBOLDEN_DIVISOR);
        if (fScaler) {
            fUtils.init(fRec.fForegroundColor, static_cast<SkScalerContext::Flags>(fRec.fFlags));
        }
    }

    ~SkScalerContext_FreeType() override {
        SkAutoMutexExclusive ac(ft_bridge_mutex());
        if (fScaler) {
            skia_rs_freetype_scaler_destroy(fScaler);
            fScaler = nullptr;
        }
        fFaceRec = nullptr;
    }

    bool success() const { return fScaler != nullptr && fFace != nullptr; }

protected:
    GlyphMetrics generateMetrics(const SkGlyph& glyph, SkArenaAlloc*) override {
        SkAutoMutexExclusive ac(ft_bridge_mutex());
        GlyphMetrics mx(glyph.maskFormat());

        FreeTypeGlyphMetricsResult res{};
        skia_rs_freetype_scaler_generate_metrics(
                fScaler,
                glyph.getGlyphID(),
                static_cast<uint8_t>(glyph.maskFormat()),
                glyph.getSubXFixed(),
                glyph.getSubYFixed(),
                this->isSubpixel(),
                &res);

        mx.maskFormat = static_cast<SkMask::Format>(res.mask_format);
        mx.extraBits = res.extra_bits;
        mx.neverRequestPath = res.never_request_path;

        if (!res.ok) {
            return mx;
        }

        if (res.needs_svg_bounds) {
            SkPictureRecorder recorder;
            SkRect infiniteRect = SkRect::MakeLTRB(
                    -SK_ScalarInfinity, -SK_ScalarInfinity, SK_ScalarInfinity, SK_ScalarInfinity);
            sk_sp<SkBBoxHierarchy> bboxh = SkRTreeFactory()();
            SkCanvas* recordingCanvas = recorder.beginRecording(infiniteRect, bboxh);
            uint32_t loadFlags = skia_rs_freetype_scaler_load_flags(fScaler);
            if (!fUtils.drawSVGGlyph(
                        fFace, glyph, loadFlags, fFaceRec->palette(), recordingCanvas)) {
                return mx;
            }
            sk_sp<SkPicture> pic = recorder.finishRecordingAsPicture();
            mx.bounds = pic->cullRect();
            mx.advance = {res.advance_x, res.advance_y};
            return mx;
        }

        mx.bounds = SkRect::MakeLTRB(
                res.bounds_left, res.bounds_top, res.bounds_right, res.bounds_bottom);
        mx.advance = {res.advance_x, res.advance_y};
        return mx;
    }

    void generateImage(const SkGlyph& glyph, void* imageBuffer) override {
        SkAutoMutexExclusive ac(ft_bridge_mutex());

        FreeTypeGenerateImageResult res{};
        skia_rs_freetype_scaler_prepare_image(
                fScaler,
                glyph.getGlyphID(),
                glyph.extraBits(),
                static_cast<uint8_t>(glyph.maskFormat()),
                glyph.left(),
                glyph.top(),
                glyph.width(),
                glyph.height(),
                glyph.rowBytes(),
                glyph.getSubXFixed(),
                glyph.getSubYFixed(),
                this->isSubpixel(),
                static_cast<uint8_t*>(imageBuffer),
                fPreBlend.isApplicable(),
                fPreBlend.fR,
                fPreBlend.fG,
                fPreBlend.fB,
                kFtBridgeApplyGammaToA8,
                kFtBridgePMIsBGRA,
                &res);

        if (res.status == 0) {
            return;
        }
        if (res.status == 4) {
            SkMatrix bitmapTransform;
            bitmapTransform.set9(res.bitmap_transform);
            ft_bridge_scale_bitmap_glyph(
                    fFace, glyph, imageBuffer, bitmapTransform, fPreBlend, res);
            return;
        }

        SkASSERT(glyph.maskFormat() == SkMask::kARGB32_Format);
        SkBitmap dstBitmap;
        dstBitmap.installPixels(
                SkImageInfo::Make(
                        glyph.width(), glyph.height(), kN32_SkColorType, kPremul_SkAlphaType),
                imageBuffer,
                glyph.rowBytes());
        SkCanvas canvas(dstBitmap);
        canvas.clear(SK_ColorTRANSPARENT);
        canvas.translate(-glyph.left(), -glyph.top());

        uint32_t loadFlags = skia_rs_freetype_scaler_load_flags(fScaler);
        SkSpan<SkColor> palette = fFaceRec->palette();
        if (res.status == 1) {
            fUtils.drawCOLRv0Glyph(fFace, glyph, loadFlags, palette, &canvas);
        } else if (res.status == 2) {
            fUtils.drawCOLRv1Glyph(fFace, glyph, loadFlags, palette, &canvas);
        } else if (res.status == 3) {
            fUtils.drawSVGGlyph(fFace, glyph, loadFlags, palette, &canvas);
        }
    }

    sk_sp<SkDrawable> generateDrawable(const SkGlyph& glyph) override {
        SkAutoMutexExclusive ac(ft_bridge_mutex());
        if (skia_rs_freetype_scaler_setup_size(fScaler) != 0) {
            return nullptr;
        }
        const uint16_t bits = glyph.extraBits();
        if (bits == kFtBridgeBitsCOLRv0 || bits == kFtBridgeBitsCOLRv1 ||
            bits == kFtBridgeBitsSVG) {
            SkSpan<SkColor> palette = fFaceRec->palette();
            uint32_t loadFlags = skia_rs_freetype_scaler_load_flags(fScaler);
            SkPictureRecorder recorder;
            SkCanvas* recordingCanvas = recorder.beginRecording(SkRect::Make(glyph.mask().fBounds));
            if (bits == kFtBridgeBitsCOLRv0) {
                if (!fUtils.drawCOLRv0Glyph(fFace, glyph, loadFlags, palette, recordingCanvas)) {
                    return nullptr;
                }
            } else if (bits == kFtBridgeBitsCOLRv1) {
                if (!fUtils.drawCOLRv1Glyph(fFace, glyph, loadFlags, palette, recordingCanvas)) {
                    return nullptr;
                }
            } else if (bits == kFtBridgeBitsSVG) {
                if (skia_rs_freetype_scaler_load_glyph(fScaler, glyph.getGlyphID(), loadFlags) !=
                    0) {
                    return nullptr;
                }
                if (!fUtils.drawSVGGlyph(fFace, glyph, loadFlags, palette, recordingCanvas)) {
                    return nullptr;
                }
            }
            return recorder.finishRecordingAsDrawable();
        }
        return nullptr;
    }

    std::optional<GeneratedPath> generatePath(const SkGlyph& glyph) override {
        SkAutoMutexExclusive ac(ft_bridge_mutex());
        SkPathBuilder builder;
        FreeTypePathCallbacks cb = ft_bridge_make_path_callbacks(&builder);
        bool modified = false;
        bool emptyDegenerate = false;
        float offsetX = 0.0f;
        float offsetY = 0.0f;
        if (!skia_rs_freetype_scaler_generate_path(
                    fScaler,
                    glyph.getGlyphID(),
                    &cb,
                    &modified,
                    &emptyDegenerate,
                    &offsetX,
                    &offsetY)) {
            return {};
        }
        if (emptyDegenerate) {
            return {{SkPath(), false}};
        }
        if (offsetX != 0.0f || offsetY != 0.0f) {
            builder.offset(offsetX, offsetY);
        }
        return {{builder.detach(), modified}};
    }

    void generateFontMetrics(SkFontMetrics* metrics) override {
        if (!metrics) {
            return;
        }
        SkAutoMutexExclusive ac(ft_bridge_mutex());
        FreeTypeFontMetrics out{};
        skia_rs_freetype_scaler_generate_font_metrics(fScaler, &out);
        metrics->fFlags = out.flags;
        metrics->fTop = out.top;
        metrics->fAscent = out.ascent;
        metrics->fDescent = out.descent;
        metrics->fBottom = out.bottom;
        metrics->fLeading = out.leading;
        metrics->fAvgCharWidth = out.avg_char_width;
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

private:
    raw_ptr<SkTypeface_FreeType::FaceRec> fFaceRec = nullptr;
    FT_Face fFace = nullptr;
    FreeTypeScalerHandle* fScaler = nullptr;
    SkScalerContextFTUtils fUtils{};
};

}  // namespace

// ============================================================================
// SkTypeface_FreeType
// ============================================================================

SkTypeface_FreeType::SkTypeface_FreeType(const SkFontStyle& style, bool isFixedPitch)
        : INHERITED(style, isFixedPitch) {}

SkTypeface_FreeType::~SkTypeface_FreeType() {
    if (fFaceRec) {
        SkAutoMutexExclusive ac(ft_bridge_mutex());
        fFaceRec.reset();
    }
}

int SkTypeface_FreeType::GetUnitsPerEm(FT_Face face) {
    SkASSERT(face);
    return skia_rs_freetype_get_units_per_em(face);
}

SkTypeface_FreeType::FaceRec* SkTypeface_FreeType::getFaceRec() const {
    ft_bridge_mutex().assertHeld();
    fFTFaceOnce([this] { fFaceRec = SkTypeface_FreeType::FaceRec::Make(this); });
    return fFaceRec.get();
}

std::unique_ptr<SkFontData> SkTypeface_FreeType::makeFontData() const {
    return this->onMakeFontData();
}

void SkTypeface_FreeType::FontDataPaletteToDescriptorPalette(const SkFontData& fontData,
                                                             SkFontDescriptor* desc) {
    desc->setPaletteIndex(fontData.getPaletteIndex());
    int paletteOverrideCount = fontData.getPaletteOverrideCount();
    auto overrides = desc->setPaletteEntryOverrides(paletteOverrideCount);
    for (int i = 0; i < paletteOverrideCount; ++i) {
        overrides[i] = fontData.getPaletteOverrides()[i];
    }
}

std::unique_ptr<SkScalerContext> SkTypeface_FreeType::onCreateScalerContext(
        const SkScalerContextEffects& effects, const SkDescriptor* desc) const {
    return this->onCreateScalerContextAsProxyTypeface(effects, desc, nullptr);
}

std::unique_ptr<SkScalerContext> SkTypeface_FreeType::onCreateScalerContextAsProxyTypeface(
        const SkScalerContextEffects& effects,
        const SkDescriptor* desc,
        SkTypeface* proxyTypeface) const {
    auto scalerContext = std::make_unique<SkScalerContext_FreeType>(
            *this,
            effects,
            desc,
            proxyTypeface ? *proxyTypeface : *const_cast<SkTypeface_FreeType*>(this));
    if (scalerContext->success()) {
        return scalerContext;
    }
    return SkScalerContext::MakeEmpty(*const_cast<SkTypeface_FreeType*>(this), effects, desc);
}

void SkTypeface_FreeType::onFilterRec(SkScalerContextRec* rec) const {
    FreeTypeFilterRecResult r = skia_rs_freetype_filter_rec(
            rec->fTextSize,
            rec->fPreSkewX,
            rec->fPost2x2[0][0],
            rec->fPost2x2[0][1],
            rec->fPost2x2[1][0],
            rec->fPost2x2[1][1],
            static_cast<uint8_t>(rec->fMaskFormat),
            static_cast<uint8_t>(rec->getHinting()),
            kFtBridgeApplyGammaToA8,
            kFtBridgeUseFreeTypeEmbolden);
    if (r.use_stroke_for_fake_bold) {
        rec->useStrokeForFakeBold();
    }
    rec->fTextSize = r.text_size;
    rec->setHinting(static_cast<SkFontHinting>(r.hinting));
    if (r.ignore_pre_blend) {
        rec->ignorePreBlend();
    }
}

std::unique_ptr<SkAdvancedTypefaceMetrics> SkTypeface_FreeType::onGetAdvancedMetrics() const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return nullptr;
    }

    uint8_t headerBytes[4] = {0, 0, 0, 0};
    size_t headerLen = 0;
    if (std::unique_ptr<SkStreamAsset> stream = this->openStream(nullptr)) {
        headerLen = stream->read(headerBytes, 4);
    }

    FreeTypeAdvancedMetrics raw{};
    if (!skia_rs_freetype_get_advanced_metrics(face, headerBytes, headerLen, &raw)) {
        return nullptr;
    }

    auto info = std::make_unique<SkAdvancedTypefaceMetrics>();
    if (raw.postscript_name.ptr && raw.postscript_name.len > 0) {
        info->fPostScriptName.set(
                reinterpret_cast<const char*>(raw.postscript_name.ptr), raw.postscript_name.len);
    }
    skia_rs_freetype_free_bytes(raw.postscript_name);

    info->fStyle = static_cast<SkAdvancedTypefaceMetrics::StyleFlags>(raw.style);
    info->fType = static_cast<SkAdvancedTypefaceMetrics::FontType>(raw.font_type);
    info->fFlags = static_cast<SkAdvancedTypefaceMetrics::FontFlags>(raw.flags);
    info->fItalicAngle = raw.italic_angle;
    info->fAscent = raw.ascent;
    info->fDescent = raw.descent;
    info->fCapHeight = raw.cap_height;
    info->fBBox = SkIRect::MakeLTRB(
            raw.bbox_left, raw.bbox_top, raw.bbox_right, raw.bbox_bottom);
    return info;
}

void SkTypeface_FreeType::getGlyphToUnicodeMap(SkSpan<SkUnichar> dstArray) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return;
    }
    skia_rs_freetype_get_glyph_to_unicode_map(face, dstArray.data(), dstArray.size());
}

void SkTypeface_FreeType::getPostScriptGlyphNames(SkString* dstArray) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return;
    }
    skia_rs_freetype_get_postscript_glyph_names(face, dstArray, ft_bridge_ps_glyph_name_cb);
}

bool SkTypeface_FreeType::onGetPostScriptName(SkString* skPostScriptName) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return false;
    }
    FreeTypeBytes bytes{};
    if (!skia_rs_freetype_get_postscript_name(face, skPostScriptName ? &bytes : nullptr)) {
        return false;
    }
    if (skPostScriptName) {
        skPostScriptName->set(reinterpret_cast<const char*>(bytes.ptr), bytes.len);
        skia_rs_freetype_free_bytes(bytes);
    }
    return true;
}

int SkTypeface_FreeType::onGetUPEM() const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    return face ? GetUnitsPerEm(face) : 0;
}

bool SkTypeface_FreeType::onGetKerningPairAdjustments(SkSpan<const SkGlyphID> glyphs,
                                                      SkSpan<int32_t> adjustments) const {
    SkASSERT(glyphs.size() == adjustments.size() + 1);
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return false;
    }
    return skia_rs_freetype_get_kerning_pair_adjustments(
            face, glyphs.data(), glyphs.size(), adjustments.data(), adjustments.size());
}

void SkTypeface_FreeType::onCharsToGlyphs(SkSpan<const SkUnichar> uni,
                                          SkSpan<SkGlyphID> glyphs) const {
    SkASSERT(uni.size() == glyphs.size());
    const size_t count = uni.size();

    size_t i;
    {
        SkAutoSharedMutexShared ama(fC2GCacheMutex);
        for (i = 0; i < count; ++i) {
            int index = fC2GCache.findGlyphIndex(uni[i]);
            if (index < 0) {
                break;
            }
            glyphs[i] = SkTo<SkGlyphID>(index);
        }
        if (i == count) {
            return;
        }
    }

    SkAutoSharedMutexExclusive ama(fC2GCacheMutex);
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        sk_bzero(glyphs.data(), glyphs.size_bytes());
        return;
    }

    for (; i < count; ++i) {
        SkUnichar c = uni[i];
        int index = fC2GCache.findGlyphIndex(c);
        if (index >= 0) {
            glyphs[i] = SkTo<SkGlyphID>(index);
        } else {
            glyphs[i] = skia_rs_freetype_get_char_index(face, static_cast<uint32_t>(c));
            fC2GCache.insertCharAndGlyph(~index, c, glyphs[i]);
        }
    }

    if (fC2GCache.count() > kFtBridgeMaxC2GCacheCount) {
        fC2GCache.reset();
    }
}

int SkTypeface_FreeType::onCountGlyphs() const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    return face ? skia_rs_freetype_count_glyphs(face) : 0;
}

SkTypeface::LocalizedStrings* SkTypeface_FreeType::onCreateFamilyNameIterator() const {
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

bool SkTypeface_FreeType::onGlyphMaskNeedsCurrentColor() const {
    fGlyphMasksMayNeedCurrentColorOnce([this] {
        static constexpr SkFourByteTag COLRTag = SkSetFourByteTag('C', 'O', 'L', 'R');
        fGlyphMasksMayNeedCurrentColor = this->getTableSize(COLRTag) > 0;
        static constexpr SkFourByteTag SVGTag = SkSetFourByteTag('S', 'V', 'G', ' ');
        fGlyphMasksMayNeedCurrentColor |= this->getTableSize(SVGTag) > 0;
    });
    return fGlyphMasksMayNeedCurrentColor;
}

int SkTypeface_FreeType::onGetVariationDesignPosition(
        SkSpan<SkFontArguments::VariationPosition::Coordinate> coordinates) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return -1;
    }
    if (coordinates.empty()) {
        return skia_rs_freetype_get_variation_design_position(face, nullptr, 0);
    }
    AutoSTMalloc<4, FreeTypeAxisCoord> tmp(coordinates.size());
    int n = skia_rs_freetype_get_variation_design_position(face, tmp.get(), coordinates.size());
    if (n > 0 && static_cast<size_t>(n) <= coordinates.size()) {
        for (int i = 0; i < n; ++i) {
            coordinates[i].axis = tmp[i].axis;
            coordinates[i].value = tmp[i].value;
        }
    }
    return n;
}

int SkTypeface_FreeType::onGetVariationDesignParameters(
        SkSpan<SkFontParameters::Variation::Axis> parameters) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return -1;
    }
    if (parameters.empty()) {
        return skia_rs_freetype_get_variation_design_parameters(face, nullptr, 0);
    }
    AutoSTMalloc<4, FreeTypeAxisDef> tmp(parameters.size());
    int n = skia_rs_freetype_get_variation_design_parameters(face, tmp.get(), parameters.size());
    if (n > 0 && static_cast<size_t>(n) <= parameters.size()) {
        for (int i = 0; i < n; ++i) {
            parameters[i].tag = tmp[i].tag;
            parameters[i].min = tmp[i].min;
            parameters[i].def = tmp[i].def;
            parameters[i].max = tmp[i].max;
            parameters[i].setHidden(tmp[i].hidden);
        }
    }
    return n;
}

std::unique_ptr<SkFontData> SkTypeface_FreeType::cloneFontData(const SkFontArguments& args,
                                                               SkFontStyle* style) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return nullptr;
    }

    int axisCount = skia_rs_freetype_get_variation_design_parameters(face, nullptr, 0);
    if (axisCount < 0) {
        return nullptr;
    }

    SkFontScanner::AxisDefinitions axisDefinitions;
    if (axisCount > 0) {
        AutoSTMalloc<4, FreeTypeAxisDef> rawAxes(axisCount);
        if (skia_rs_freetype_get_variation_design_parameters(face, rawAxes.get(), axisCount) !=
            axisCount) {
            return nullptr;
        }
        axisDefinitions.reset(axisCount);
        for (int i = 0; i < axisCount; ++i) {
            axisDefinitions[i].tag = rawAxes[i].tag;
            axisDefinitions[i].min = rawAxes[i].min;
            axisDefinitions[i].def = rawAxes[i].def;
            axisDefinitions[i].max = rawAxes[i].max;
        }
    }

    AutoSTMalloc<4, SkFontArguments::VariationPosition::Coordinate> currentPosition(axisCount);
    int currentAxisCount = 0;
    if (axisCount > 0) {
        AutoSTMalloc<4, FreeTypeAxisCoord> rawCur(axisCount);
        currentAxisCount =
                skia_rs_freetype_get_variation_design_position(face, rawCur.get(), axisCount);
        if (currentAxisCount == axisCount) {
            for (int i = 0; i < axisCount; ++i) {
                currentPosition[i].axis = rawCur[i].axis;
                currentPosition[i].value = rawCur[i].value;
            }
        }
    }

    SkString name;
    AutoSTMalloc<4, SkFixed> axisValues(axisCount);
    SkFontScanner_FreeType::computeAxisValues(
            axisDefinitions,
            currentAxisCount == axisCount
                    ? SkFontArguments::VariationPosition{currentPosition.data(), currentAxisCount}
                    : SkFontArguments::VariationPosition{nullptr, 0},
            args.getVariationDesignPosition(),
            axisValues,
            name,
            style);

    int ttcIndex;
    std::unique_ptr<SkStreamAsset> stream = this->openStream(&ttcIndex);
    return std::make_unique<SkFontData>(
            std::move(stream),
            ttcIndex,
            args.getPalette().index,
            axisValues.get(),
            axisCount,
            args.getPalette().overrides,
            args.getPalette().overrideCount);
}

int SkTypeface_FreeType::onGetTableTags(SkSpan<SkFontTableTag> tags) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return 0;
    }
    return skia_rs_freetype_get_table_tags(face, tags.data(), tags.size());
}

size_t SkTypeface_FreeType::onGetTableData(SkFontTableTag tag,
                                           size_t offset,
                                           size_t length,
                                           void* data) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return 0;
    }
    return skia_rs_freetype_get_table_data(
            face, tag, offset, length, static_cast<uint8_t*>(data));
}

sk_sp<SkData> SkTypeface_FreeType::onCopyTableData(SkFontTableTag tag) const {
    FtBridgeAutoAccess fta(this);
    FT_Face face = fta.face();
    if (!face) {
        return nullptr;
    }
    const size_t len = skia_rs_freetype_get_table_data(face, tag, 0, SIZE_MAX, nullptr);
    if (len == 0) {
        return nullptr;
    }
    sk_sp<SkData> data = SkData::MakeUninitialized(len);
    if (!data) {
        return nullptr;
    }
    const size_t loaded = skia_rs_freetype_get_table_data(
            face, tag, 0, len, static_cast<uint8_t*>(data->writable_data()));
    if (loaded != len) {
        return nullptr;
    }
    return data;
}

sk_sp<SkTypeface> SkTypeface_FreeType::MakeFromStream(std::unique_ptr<SkStreamAsset> stream,
                                                      const SkFontArguments& args) {
    static SkFontScanner_FreeType scanner;
    bool isFixedPitch;
    SkFontStyle style;
    SkString name;
    SkFontScanner::AxisDefinitions axisDefinitions;
    SkFontScanner::VariationPosition current;
    if (!scanner.scanInstance(stream.get(), args.getCollectionIndex(), 0,
                              &name, &style, &isFixedPitch, &axisDefinitions, &current)) {
        return nullptr;
    }

    AutoSTMalloc<4, SkFixed> axisValues(axisDefinitions.size());
    SkFontScanner_FreeType::computeAxisValues(
            axisDefinitions,
            SkFontArguments::VariationPosition{current.data(), current.size()},
            args.getVariationDesignPosition(),
            axisValues,
            name,
            &style);

    auto data = std::make_unique<SkFontData>(
            std::move(stream),
            args.getCollectionIndex(),
            args.getPalette().index,
            axisValues.get(),
            axisDefinitions.size(),
            args.getPalette().overrides,
            args.getPalette().overrideCount);
    return sk_make_sp<SkTypeface_FreeTypeStream>(std::move(data), name, style, isFixedPitch);
}

// ============================================================================
// SkTypeface_FreeTypeStream
// ============================================================================

SkTypeface_FreeTypeStream::SkTypeface_FreeTypeStream(std::unique_ptr<SkFontData> fontData,
                                                     const SkString familyName,
                                                     const SkFontStyle& style,
                                                     bool isFixedPitch)
        : SkTypeface_FreeType(style, isFixedPitch)
        , fFamilyName(std::move(familyName))
        , fData(std::move(fontData)) {}

SkTypeface_FreeTypeStream::~SkTypeface_FreeTypeStream() = default;

void SkTypeface_FreeTypeStream::onGetFamilyName(SkString* familyName) const {
    *familyName = fFamilyName;
}

std::unique_ptr<SkStreamAsset> SkTypeface_FreeTypeStream::onOpenStream(int* ttcIndex) const {
    *ttcIndex = fData->getIndex();
    return fData->getStream()->duplicate();
}

std::unique_ptr<SkFontData> SkTypeface_FreeTypeStream::onMakeFontData() const {
    return std::make_unique<SkFontData>(*fData);
}

sk_sp<SkTypeface> SkTypeface_FreeTypeStream::onMakeClone(const SkFontArguments& args) const {
    SkFontStyle style = this->fontStyle();
    std::unique_ptr<SkFontData> data = this->cloneFontData(args, &style);
    if (!data) {
        return nullptr;
    }
    SkString familyName;
    this->getFamilyName(&familyName);
    return sk_make_sp<SkTypeface_FreeTypeStream>(
            std::move(data), familyName, style, this->isFixedPitch());
}

void SkTypeface_FreeTypeStream::onGetFontDescriptor(SkFontDescriptor* desc,
                                                    bool* serialize) const {
    desc->setFamilyName(fFamilyName.c_str());
    desc->setStyle(this->fontStyle());
    desc->setFactoryId(SkTypeface_FreeType::FactoryId);
    SkTypeface_FreeType::FontDataPaletteToDescriptorPalette(*fData, desc);
    *serialize = true;
}

// ============================================================================
// SkFontScanner_FreeType
// ============================================================================

SkFontScanner_FreeType::SkFontScanner_FreeType()
        : fLibrary(static_cast<FT_Library>(skia_rs_freetype_library_new(false))) {}

SkFontScanner_FreeType::~SkFontScanner_FreeType() {
    if (fLibrary) {
        skia_rs_freetype_library_destroy(fLibrary);
        fLibrary = nullptr;
    }
}

FT_Face SkFontScanner_FreeType::openFace(SkStreamAsset*, int, FT_Stream) const {
    return nullptr;
}

bool SkFontScanner_FreeType::scanFile(SkStreamAsset* stream, int* numFaces) const {
    SkAutoMutexExclusive libraryLock(fLibraryMutex);
    if (!fLibrary || !stream) {
        return false;
    }
    FreeTypeStreamDesc desc = ft_bridge_make_stream_desc(stream);
    return skia_rs_freetype_scanner_scan_file(fLibrary, &desc, numFaces);
}

bool SkFontScanner_FreeType::scanFace(SkStreamAsset* stream,
                                      int faceIndex,
                                      int* numInstances) const {
    SkAutoMutexExclusive libraryLock(fLibraryMutex);
    if (!fLibrary || !stream) {
        return false;
    }
    FreeTypeStreamDesc desc = ft_bridge_make_stream_desc(stream);
    return skia_rs_freetype_scanner_scan_face(fLibrary, &desc, faceIndex, numInstances);
}

bool SkFontScanner_FreeType::scanInstance(SkStreamAsset* stream,
                                          int faceIndex,
                                          int instanceIndex,
                                          SkString* name,
                                          SkFontStyle* style,
                                          bool* isFixedPitch,
                                          AxisDefinitions* axes,
                                          VariationPosition* position) const {
    SkAutoMutexExclusive libraryLock(fLibraryMutex);
    if (!fLibrary || !stream) {
        return false;
    }
    FreeTypeStreamDesc desc = ft_bridge_make_stream_desc(stream);
    FreeTypeScanInstanceResult res{};
    if (!skia_rs_freetype_scanner_scan_instance(
                fLibrary,
                &desc,
                faceIndex,
                instanceIndex,
                name != nullptr,
                axes != nullptr,
                position != nullptr,
                &res)) {
        return false;
    }

    if (name != nullptr) {
        if (res.family_name.ptr && res.family_name.len > 0) {
            name->set(reinterpret_cast<const char*>(res.family_name.ptr), res.family_name.len);
        } else {
            name->reset();
        }
    }
    if (style != nullptr) {
        *style = SkFontStyle(
                res.style.weight,
                res.style.width,
                static_cast<SkFontStyle::Slant>(res.style.slant));
    }
    if (isFixedPitch != nullptr) {
        *isFixedPitch = res.is_fixed_pitch;
    }
    if (axes != nullptr) {
        axes->reset(static_cast<int>(res.axes_len));
        for (size_t i = 0; i < res.axes_len; ++i) {
            (*axes)[static_cast<int>(i)].tag = res.axes_ptr[i].tag;
            (*axes)[static_cast<int>(i)].min = res.axes_ptr[i].min;
            (*axes)[static_cast<int>(i)].def = res.axes_ptr[i].def;
            (*axes)[static_cast<int>(i)].max = res.axes_ptr[i].max;
        }
    }
    if (position != nullptr) {
        position->reset(static_cast<int>(res.pos_len));
        for (size_t i = 0; i < res.pos_len; ++i) {
            (*position)[static_cast<int>(i)].axis = res.pos_ptr[i].axis;
            (*position)[static_cast<int>(i)].value = res.pos_ptr[i].value;
        }
    }

    skia_rs_freetype_free_scan_instance(res);
    return true;
}

sk_sp<SkTypeface> SkFontScanner_FreeType::MakeFromStream(std::unique_ptr<SkStreamAsset> stream,
                                                         const SkFontArguments& args) const {
    return SkTypeface_FreeType::MakeFromStream(std::move(stream), args);
}

SkTypeface::FactoryId SkFontScanner_FreeType::getFactoryId() const {
    return SkTypeface_FreeType::FactoryId;
}

/*static*/ void SkFontScanner_FreeType::computeAxisValues(
        const AxisDefinitions& axisDefinitions,
        const SkFontArguments::VariationPosition current,
        const SkFontArguments::VariationPosition position,
        SkFixed* axisValues,
        const SkString& /*name*/,
        SkFontStyle* style) {
    AutoSTMalloc<4, FreeTypeAxisDef> defs(axisDefinitions.size());
    for (int i = 0; i < axisDefinitions.size(); ++i) {
        defs[i].tag = axisDefinitions[i].tag;
        defs[i].min = axisDefinitions[i].min;
        defs[i].def = axisDefinitions[i].def;
        defs[i].max = axisDefinitions[i].max;
        defs[i].hidden = false;
    }
    AutoSTMalloc<4, FreeTypeAxisCoord> cur(current.coordinateCount);
    for (int i = 0; i < current.coordinateCount; ++i) {
        cur[i].axis = current.coordinates[i].axis;
        cur[i].value = current.coordinates[i].value;
    }
    AutoSTMalloc<4, FreeTypeAxisCoord> req(position.coordinateCount);
    for (int i = 0; i < position.coordinateCount; ++i) {
        req[i].axis = position.coordinates[i].axis;
        req[i].value = position.coordinates[i].value;
    }

    FreeTypeFontStyle st{};
    if (style) {
        st.weight = style->weight();
        st.width = style->width();
        st.slant = static_cast<uint8_t>(style->slant());
    }

    skia_rs_freetype_scanner_compute_axis_values(
            defs.get(),
            static_cast<size_t>(axisDefinitions.size()),
            cur.get(),
            static_cast<size_t>(current.coordinateCount),
            req.get(),
            static_cast<size_t>(position.coordinateCount),
            axisValues,
            style != nullptr,
            style ? &st : nullptr);

    if (style) {
        *style = SkFontStyle(st.weight, st.width, static_cast<SkFontStyle::Slant>(st.slant));
    }
}

std::unique_ptr<SkFontScanner> SkFontScanner_Make_FreeType() {
    return std::make_unique<SkFontScanner_FreeType>();
}
