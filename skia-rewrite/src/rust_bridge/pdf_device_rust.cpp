/*
 * Thin C++ adapter bridging Skia's PDF rendering/document/shader/bitmap API
 * (8 files in src/pdf/) to the safe Rust `skia-rs-pdf-device` crate via
 * `skia-rs-ffi` (`P5.9`).
 *
 * Replaces:
 *   1. src/pdf/SkPDFGraphicState.cpp
 *   2. src/pdf/SkPDFGraphicStackState.cpp
 *   3. src/pdf/SkPDFFormXObject.cpp
 *   4. src/pdf/SkPDFBitmap.cpp
 *   5. src/pdf/SkPDFGradientShader.cpp
 *   6. src/pdf/SkPDFShader.cpp
 *   7. src/pdf/SkPDFDevice.cpp
 *   8. src/pdf/SkPDFDocument.cpp
 */

#include "include/codec/SkCodec.h"
#include "include/codec/SkEncodedOrigin.h"
#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkColorType.h"
#include "include/core/SkData.h"
#include "include/core/SkExecutor.h"
#include "include/core/SkFont.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMaskFilter.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPathUtils.h"
#include "include/core/SkPixmap.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkSurface.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/docs/SkPDFDocument.h"
#include "include/effects/SkGradient.h"
#include "include/encode/SkICC.h"
#include "include/pathops/SkPathOps.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEncodedInfo.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkSemaphore.h"
#include "include/private/SkTPin.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkThreadAnnotations.h"
#include "include/private/SkTo.h"
#include "modules/skcms/skcms.h"
#include "src/codec/SkCodecPriv.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkAnnotationKeys.h"
#include "src/core/SkBitmapDevice.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkChecksum.h"
#include "src/core/SkColorPriv.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkDevice.h"
#include "src/core/SkDraw.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkPaintPriv.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkRasterClip.h"
#include "src/core/SkScopeExit.h"
#include "src/core/SkSpecialImage.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTLazy.h"
#include "src/core/SkUTF.h"
#include "src/pdf/SkBitmapKey.h"
#include "src/pdf/SkClusterator.h"
#include "src/pdf/SkDeflate.h"
#include "src/pdf/SkKeyedImage.h"
#include "src/pdf/SkPDFBitmap.h"
#include "src/pdf/SkPDFDevice.h"
#include "src/pdf/SkPDFDocumentPriv.h"
#include "src/pdf/SkPDFFont.h"
#include "src/pdf/SkPDFFormXObject.h"
#include "src/pdf/SkPDFGradientShader.h"
#include "src/pdf/SkPDFGraphicStackState.h"
#include "src/pdf/SkPDFGraphicState.h"
#include "src/pdf/SkPDFMetadata.h"
#include "src/pdf/SkPDFResourceDict.h"
#include "src/pdf/SkPDFShader.h"
#include "src/pdf/SkPDFTag.h"
#include "src/pdf/SkPDFTypes.h"
#include "src/pdf/SkPDFUnion.h"
#include "src/pdf/SkPDFUtils.h"
#include "src/pdf/SkUUID.h"
#include "src/shaders/SkColorShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/text/GlyphRun.h"
#include "src/utils/SkClipStackUtils.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <memory>
#include <new>
#include <optional>
#include <utility>
#include <vector>

#if defined(SK_CODEC_ENCODES_JPEG) && defined(SK_CODEC_DECODES_JPEG) && !defined(SK_DISABLE_LEGACY_PDF_JPEG)
#include "include/docs/SkPDFJpegHelpers.h"
#endif

class SkBlender;
class SkMesh;
class SkVertices;

using namespace skia_private;

// ============================================================================
// Rust FFI declarations (`skia-rs-ffi/src/pdf_device.rs`)
// ============================================================================

extern "C" {

struct SkiaRsPdfDevBytes {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

void skia_rs_pdf_dev_bytes_free(SkiaRsPdfDevBytes bytes);

// 1. SkPDFGraphicState
struct SkiaRsPdfDevGraphicStateSpec {
    bool is_fill;
    float alpha;
    int32_t line_cap;
    int32_t line_join;
    float line_width;
    float miter_limit;
    bool stroke_adjust;
    uint8_t blend_mode;
    const char* blend_mode_name_ptr;
};

SkiaRsPdfDevGraphicStateSpec skia_rs_pdf_dev_graphic_state_spec(
        int32_t style, float alpha, float stroke_width, float stroke_miter,
        uint8_t stroke_cap, uint8_t stroke_join, int32_t blend_mode);
const char* skia_rs_pdf_dev_smask_mode_name(int32_t mode);
const uint8_t* skia_rs_pdf_dev_ps_invert_function(size_t* out_len);

// 2. SkPDFGraphicStackState
struct SkiaRsPdfDevRect {
    float left;
    float top;
    float right;
    float bottom;
};

struct SkiaRsPdfDevClipRectElement {
    int32_t elem_type;
    float left;
    float top;
    float right;
    float bottom;
    bool is_replace_op;
    bool is_intersect_op;
};

struct SkiaRsPdfDevStackEntry {
    float matrix[9];
    uint32_t clip_stack_gen_id;
    float color[4];
    float text_scale_x;
    int32_t shader_index;
    int32_t graphic_state_index;
};

struct SkiaRsPdfDevStackState {
    SkiaRsPdfDevStackEntry entries[3];
    int32_t stack_depth;
};

SkiaRsPdfDevBytes skia_rs_pdf_dev_stack_push(SkiaRsPdfDevStackState* state);
SkiaRsPdfDevBytes skia_rs_pdf_dev_stack_pop(SkiaRsPdfDevStackState* state);
SkiaRsPdfDevBytes skia_rs_pdf_dev_stack_drain(SkiaRsPdfDevStackState* state);
SkiaRsPdfDevBytes skia_rs_pdf_dev_stack_update_clip_begin(
        SkiaRsPdfDevStackState* state, uint32_t clip_stack_gen_id, bool* out_needs_emit);
SkiaRsPdfDevBytes skia_rs_pdf_dev_stack_update_matrix(
        SkiaRsPdfDevStackState* state, const float* matrix9);
SkiaRsPdfDevBytes skia_rs_pdf_dev_stack_update_drawing_state(
        SkiaRsPdfDevStackState* state, const SkiaRsPdfDevStackEntry* entry);
bool skia_rs_pdf_dev_is_simple_rect_clip(
        const SkiaRsPdfDevClipRectElement* elems, size_t count,
        SkiaRsPdfDevRect bounds, SkiaRsPdfDevRect* out_rect);
SkiaRsPdfDevBytes skia_rs_pdf_dev_append_rect_clip(SkiaRsPdfDevRect rect);
SkiaRsPdfDevBytes skia_rs_pdf_dev_append_clip_op_for_fill_type(uint32_t fill_type);

// 3. SkPDFFormXObject
bool skia_rs_pdf_dev_form_xobject_include_matrix(const float* inv_transform9);

// 4. SkPDFBitmap
using SkiaRsPdfDevChunkCb = void (*)(void* ctx, const uint8_t* data, size_t len);
int32_t skia_rs_pdf_dev_bitmap_stream_format(int32_t compression_level);
const char* skia_rs_pdf_dev_bitmap_filter_name(int32_t format);
bool skia_rs_pdf_dev_bitmap_icc_mismatch(int32_t icc_channels, int32_t expected_channels);
const char* skia_rs_pdf_dev_bitmap_classify_jpeg(
        int32_t jpeg_w, int32_t jpeg_h, int32_t expected_w, int32_t expected_h,
        int32_t encoded_color, bool is_top_left_origin, int32_t* out_channels);
void skia_rs_pdf_dev_bitmap_extract_bgra_rgb(
        const uint32_t* pixels, size_t width, size_t height,
        SkiaRsPdfDevChunkCb chunk_cb, void* ctx);
void skia_rs_pdf_dev_bitmap_extract_bgra_alpha(
        const uint32_t* pixels, size_t pixel_count,
        SkiaRsPdfDevChunkCb chunk_cb, void* ctx);
void skia_rs_pdf_dev_bitmap_emit_zeros(
        size_t count, SkiaRsPdfDevChunkCb chunk_cb, void* ctx);

// 5. SkPDFGradientShader
void skia_rs_pdf_dev_gradient_unit_to_points_matrix(
        float p0x, float p0y, float p1x, float p1y, float* out_mat9);
void skia_rs_pdf_dev_gradient_fix_up_radius(
        float p1x, float p1y, float* r1, float p2x, float p2y, float* r2);
bool skia_rs_pdf_dev_gradient_split_perspective(
        const float* in_mat9, float* out_affine9, float* out_persp_inv9);
bool skia_rs_pdf_dev_gradient_should_stitch(
        int32_t grad_type, int32_t tile_mode, bool has_perspective, bool premul_interp);
SkiaRsPdfDevBytes skia_rs_pdf_dev_gradient_emit_ps(
        int32_t grad_type, const float (*colors_rgba4)[4], const float* offsets,
        size_t color_count, const float* pts4, const float* radii2,
        int32_t tile_mode, bool premul_interp, const float* persp_inv9);
size_t skia_rs_pdf_dev_gradient_normalize_stitch_stops(
        const float (*in_colors_rgba4)[4], const float* in_offsets, size_t color_count,
        float (*out_colors_rgba4)[4], float* out_offsets);
SkiaRsPdfDevBytes skia_rs_pdf_dev_gradient_pattern_fill_content(
        int32_t gs_index, int32_t pattern_index,
        float left, float top, float right, float bottom);
bool skia_rs_pdf_dev_gradient_colors_have_alpha(
        const float (*colors_rgba4)[4], size_t count);
bool skia_rs_pdf_dev_gradient_premul_colors(
        float (*colors_rgba4)[4], size_t count);

// 6. SkPDFShader
struct SkiaRsPdfDevImageShaderLayout {
    SkiaRsPdfDevRect device_bounds;
    SkiaRsPdfDevRect pattern_bbox;
    int32_t pattern_device_w;
    int32_t pattern_device_h;
    float canvas_translate_x;
    float canvas_translate_y;
    float pre_translate_x;
    float pre_translate_y;
    bool tile_x;
    bool tile_y;
};

struct SkiaRsPdfDevFallbackShaderParams {
    int32_t width;
    int32_t height;
    float scale_x;
    float scale_y;
    float inv_scale_x;
    float inv_scale_y;
    float translate_x;
    float translate_y;
};

bool skia_rs_pdf_dev_shader_is_tiled(int32_t tile_mode);
void skia_rs_pdf_dev_shader_adjust_color(
        bool is_alpha_only, const float* in_rgba4, float* out_rgba4);
SkiaRsPdfDevImageShaderLayout skia_rs_pdf_dev_shader_image_layout(
        SkiaRsPdfDevRect device_bounds, int32_t img_w, int32_t img_h,
        int32_t tile_mode_x, int32_t tile_mode_y);
SkiaRsPdfDevFallbackShaderParams skia_rs_pdf_dev_shader_fallback_params(
        int32_t surface_bbox_w, int32_t surface_bbox_h, SkiaRsPdfDevRect shader_rect);

// 7. SkPDFDevice
struct SkiaRsPdfDevGlyphPositioner;

struct SkiaRsPdfDevCompositeStep {
    int32_t kind;
    int32_t blend_mode;
    bool invert_clip;
};

struct SkiaRsPdfDevCompositePlan {
    SkiaRsPdfDevCompositeStep steps[4];
    size_t count;
    bool make_src_xobject;
};

SkiaRsPdfDevBytes skia_rs_pdf_dev_emit_struct_mark_begin(
        const uint8_t* struct_type, size_t struct_type_len, int32_t mcid);
SkiaRsPdfDevBytes skia_rs_pdf_dev_emit_artifact_mark_begin(
        int32_t elem_id, bool* out_emitted);
SkiaRsPdfDevBytes skia_rs_pdf_dev_emit_mark_end();

SkiaRsPdfDevGlyphPositioner* skia_rs_pdf_dev_glyph_positioner_new(
        float text_skew_x, float origin_x, float origin_y);
SkiaRsPdfDevBytes skia_rs_pdf_dev_glyph_positioner_set_font(
        SkiaRsPdfDevGlyphPositioner* gp, bool multi_byte_glyphs,
        bool converted_to_type3, int32_t units_per_em);
SkiaRsPdfDevBytes skia_rs_pdf_dev_glyph_positioner_write_glyph(
        SkiaRsPdfDevGlyphPositioner* gp, uint16_t glyph,
        float advance_width, float xy_x, float xy_y);
SkiaRsPdfDevBytes skia_rs_pdf_dev_glyph_positioner_flush(
        SkiaRsPdfDevGlyphPositioner* gp);
void skia_rs_pdf_dev_glyph_positioner_free(SkiaRsPdfDevGlyphPositioner* gp);

bool skia_rs_pdf_dev_needs_new_font(
        bool has_font, bool font_has_glyph, bool initial_is_other,
        bool glyph_is_empty, bool has_unmodified_path, bool font_is_other);
bool skia_rs_pdf_dev_treat_as_regular_blend_mode(int32_t mode);
bool skia_rs_pdf_dev_scoped_need_shape(int32_t mode);
bool skia_rs_pdf_dev_scoped_need_source(int32_t mode);
SkiaRsPdfDevBytes skia_rs_pdf_dev_emit_points(
        int32_t mode, const float (*points_xy)[2], size_t count);
SkiaRsPdfDevBytes skia_rs_pdf_dev_emit_actual_text_begin(
        const uint8_t* utf8, size_t len);
SkiaRsPdfDevBytes skia_rs_pdf_dev_emit_font_select(
        int32_t resource_index, float text_size);
SkiaRsPdfDevBytes skia_rs_pdf_dev_emit_draw_xobject(int32_t resource_index);
float skia_rs_pdf_dev_path_tolerance(float matrix_scale);
bool skia_rs_pdf_dev_is_integral_rect(float l, float t, float r, float b);
bool skia_rs_pdf_dev_rect_contains_point(
        float l, float t, float r, float b, float x, float y);
SkiaRsPdfDevCompositePlan skia_rs_pdf_dev_plan_finish_entry(
        int32_t mode, bool is_content_empty, bool has_shape);

// 8. SkPDFDocument
struct SkiaRsPdfDevPageGeometry {
    int32_t page_width;
    int32_t page_height;
    float scale_x;
    float scale_y;
    float trans_x;
    float trans_y;
};

using SkiaRsPdfDevReserveRefCb = int32_t (*)(void* ctx);
using SkiaRsPdfDevEmitLeafCb =
        void (*)(void* ctx, size_t leaf_index, int32_t ref_num, int32_t parent_ref);
using SkiaRsPdfDevEmitInternalCb = void (*)(
        void* ctx, int32_t ref_num, int32_t parent_ref,
        int32_t descendant_count, const int32_t* kids_refs, size_t kids_count);

const char* skia_rs_pdf_dev_elem_id_key();
const uint8_t* skia_rs_pdf_dev_header(size_t* out_len);
const uint8_t* skia_rs_pdf_dev_end_indirect_object(size_t* out_len);
const uint8_t* skia_rs_pdf_dev_srgb_icm(size_t* out_len);
bool skia_rs_pdf_dev_validate_utf8_cstr(
        const uint8_t* data, size_t len, size_t* out_valid_len);
SkiaRsPdfDevBytes skia_rs_pdf_dev_format_begin_obj(int32_t ref_num);
SkiaRsPdfDevBytes skia_rs_pdf_dev_format_xref(
        const int32_t* offsets, size_t count, size_t base_offset,
        size_t current_bytes_written, int32_t* out_xref_offset);
SkiaRsPdfDevBytes skia_rs_pdf_dev_format_startxref_eof(int32_t xref_file_offset);
void skia_rs_pdf_dev_next_font_subset_tag(uint32_t* counter, uint8_t* out_tag7);
void skia_rs_pdf_dev_normalize_metadata(float* raster_dpi, int32_t* encoding_quality);
SkiaRsPdfDevPageGeometry skia_rs_pdf_dev_page_geometry(
        float width, float height, float raster_scale, float inv_raster_scale);
SkiaRsPdfDevBytes skia_rs_pdf_dev_format_iso8601(
        int16_t time_zone_minutes, uint16_t year, uint8_t month, uint8_t day_of_week,
        uint8_t day, uint8_t hour, uint8_t minute, uint8_t second);
int32_t skia_rs_pdf_dev_plan_page_tree(
        const int32_t* page_refs, size_t page_count,
        SkiaRsPdfDevReserveRefCb reserve_cb,
        SkiaRsPdfDevEmitLeafCb emit_leaf_cb,
        SkiaRsPdfDevEmitInternalCb emit_internal_cb,
        void* ctx);

}  // extern "C"

namespace {

inline void write_and_free(SkWStream* dst, SkiaRsPdfDevBytes b) {
    if (dst && b.ptr && b.len > 0) {
        dst->write(b.ptr, b.len);
    }
    skia_rs_pdf_dev_bytes_free(b);
}

inline std::unique_ptr<SkStreamAsset> bytes_to_stream(SkiaRsPdfDevBytes b) {
    SkDynamicMemoryWStream mem;
    if (b.ptr && b.len > 0) {
        mem.write(b.ptr, b.len);
    }
    skia_rs_pdf_dev_bytes_free(b);
    return mem.detachAsStream();
}

inline SkiaRsPdfDevRect to_dev_rect(const SkRect& r) {
    return SkiaRsPdfDevRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline SkRect from_dev_rect(const SkiaRsPdfDevRect& r) {
    return SkRect{r.left, r.top, r.right, r.bottom};
}

void write_chunk_to_stream(void* ctx, const uint8_t* data, size_t len) {
    static_cast<SkWStream*>(ctx)->write(data, len);
}

}  // namespace

// ============================================================================
// 1. SkPDFGraphicState (src/pdf/SkPDFGraphicState.cpp)
// ============================================================================

SkPDFIndirectReference SkPDFGraphicState::GetGraphicStateForPaint(SkPDFDocument* doc,
                                                                  const SkPaint& p) {
    SkASSERT(doc);
    const SkBlendMode mode = p.getBlendMode_or(SkBlendMode::kSrcOver);
    const SkiaRsPdfDevGraphicStateSpec spec = skia_rs_pdf_dev_graphic_state_spec(
            static_cast<int32_t>(p.getStyle()),
            p.getColor4f().fA,
            p.getStrokeWidth(),
            p.getStrokeMiter(),
            SkToU8(p.getStrokeCap()),
            SkToU8(p.getStrokeJoin()),
            static_cast<int32_t>(mode));

    if (spec.is_fill) {
        SkPDFFillGraphicState fillKey = {spec.alpha, spec.blend_mode};
        auto& fillMap = doc->fFillGSMap;
        if (SkPDFIndirectReference* statePtr = fillMap.find(fillKey)) {
            return *statePtr;
        }
        SkPDFDict state;
        state.reserve(2);
        state.insertColorComponentF("ca", fillKey.fAlpha);
        state.insertName("BM", spec.blend_mode_name_ptr);
        SkPDFIndirectReference ref = doc->emit(state);
        fillMap.set(fillKey, ref);
        return ref;
    } else {
        SkPDFStrokeGraphicState strokeKey = {
            spec.line_width,
            spec.miter_limit,
            spec.alpha,
            SkToU8(p.getStrokeCap()),
            SkToU8(p.getStrokeJoin()),
            spec.blend_mode
        };
        auto& sMap = doc->fStrokeGSMap;
        if (SkPDFIndirectReference* statePtr = sMap.find(strokeKey)) {
            return *statePtr;
        }
        SkPDFDict state;
        state.reserve(8);
        state.insertColorComponentF("CA", strokeKey.fAlpha);
        state.insertColorComponentF("ca", strokeKey.fAlpha);
        state.insertInt("LC", spec.line_cap);
        state.insertInt("LJ", spec.line_join);
        state.insertScalar("LW", strokeKey.fStrokeWidth);
        state.insertScalar("ML", strokeKey.fStrokeMiter);
        state.insertBool("SA", spec.stroke_adjust);
        state.insertName("BM", spec.blend_mode_name_ptr);
        SkPDFIndirectReference ref = doc->emit(state);
        sMap.set(strokeKey, ref);
        return ref;
    }
}

static SkPDFIndirectReference make_invert_function(SkPDFDocument* doc) {
    size_t psLen = 0;
    const uint8_t* psPtr = skia_rs_pdf_dev_ps_invert_function(&psLen);
    auto invertFunction = SkData::MakeWithoutCopy(psPtr, psLen);

    std::unique_ptr<SkPDFDict> dict = SkPDFMakeDict();
    dict->insertInt("FunctionType", 4);
    dict->insertObject("Domain", SkPDFMakeArray(0, 1));
    dict->insertObject("Range", SkPDFMakeArray(0, 1));
    return SkPDFStreamOut(std::move(dict), SkMemoryStream::Make(std::move(invertFunction)), doc);
}

SkPDFIndirectReference SkPDFGraphicState::GetSMaskGraphicState(SkPDFIndirectReference sMask,
                                                               bool invert,
                                                               SkPDFSMaskMode sMaskMode,
                                                               SkPDFDocument* doc) {
    auto sMaskDict = SkPDFMakeDict("Mask");
    if (const char* modeName = skia_rs_pdf_dev_smask_mode_name(static_cast<int32_t>(sMaskMode))) {
        sMaskDict->insertName("S", modeName);
    }
    sMaskDict->insertRef("G", sMask);
    if (invert) {
        if (doc->fInvertFunction == SkPDFIndirectReference()) {
            doc->fInvertFunction = make_invert_function(doc);
        }
        sMaskDict->insertRef("TR", doc->fInvertFunction);
    }
    SkPDFDict result("ExtGState");
    result.insertObject("SMask", std::move(sMaskDict));
    return doc->emit(result);
}

// ============================================================================
// 2. SkPDFGraphicStackState (src/pdf/SkPDFGraphicStackState.cpp)
// ============================================================================

namespace {

inline SkiaRsPdfDevStackEntry to_dev_entry(const SkPDFGraphicStackState::Entry& e) {
    SkiaRsPdfDevStackEntry out;
    e.fMatrix.get9(out.matrix);
    out.clip_stack_gen_id = e.fClipStackGenID;
    out.color[0] = e.fColor.fR;
    out.color[1] = e.fColor.fG;
    out.color[2] = e.fColor.fB;
    out.color[3] = e.fColor.fA;
    out.text_scale_x = e.fTextScaleX;
    out.shader_index = e.fShaderIndex;
    out.graphic_state_index = e.fGraphicStateIndex;
    return out;
}

inline void from_dev_entry(const SkiaRsPdfDevStackEntry& src,
                           SkPDFGraphicStackState::Entry* dst) {
    dst->fMatrix.set9(src.matrix);
    dst->fClipStackGenID = src.clip_stack_gen_id;
    dst->fColor = SkColor4f{src.color[0], src.color[1], src.color[2], src.color[3]};
    dst->fTextScaleX = src.text_scale_x;
    dst->fShaderIndex = src.shader_index;
    dst->fGraphicStateIndex = src.graphic_state_index;
}

inline SkiaRsPdfDevStackState pack_stack_state(const SkPDFGraphicStackState& s) {
    SkiaRsPdfDevStackState out;
    for (int i = 0; i <= SkPDFGraphicStackState::kMaxStackDepth; ++i) {
        out.entries[i] = to_dev_entry(s.fEntries[i]);
    }
    out.stack_depth = s.fStackDepth;
    return out;
}

inline void unpack_stack_state(const SkiaRsPdfDevStackState& src, SkPDFGraphicStackState* dst) {
    for (int i = 0; i <= SkPDFGraphicStackState::kMaxStackDepth; ++i) {
        from_dev_entry(src.entries[i], &dst->fEntries[i]);
    }
    dst->fStackDepth = src.stack_depth;
}

bool is_complex_clip(const SkClipStack& stack) {
    SkClipStack::Iter iter(stack, SkClipStack::Iter::kBottom_IterStart);
    while (const SkClipStack::Element* element = iter.next()) {
        if (element->isReplaceOp()) {
            return true;
        }
    }
    return false;
}

template <typename F>
void apply_clip(const SkClipStack& stack, const SkRect& outerBounds, F fn) {
    constexpr SkRect kHuge{-30000, -30000, 30000, 30000};
    SkClipStack::Iter iter(stack, SkClipStack::Iter::kBottom_IterStart);
    SkRect bounds = outerBounds;
    while (const SkClipStack::Element* element = iter.next()) {
        SkPath operand = element->asDeviceSpacePath();
        SkPathOp op;
        switch (element->getOp()) {
            case SkClipOp::kDifference: op = kDifference_SkPathOp; break;
            case SkClipOp::kIntersect:  op = kIntersect_SkPathOp;  break;
        }
        if (op == kDifference_SkPathOp ||
            operand.isInverseFillType() ||
            !kHuge.contains(operand.getBounds())) {
            if (auto result = Op(SkPath::Rect(bounds), operand, op)) {
                operand = *result;
            }
        }
        SkASSERT(!operand.isInverseFillType());
        fn(operand);
        if (!bounds.intersect(operand.getBounds())) {
            return;
        }
    }
}

void append_clip_path(const SkPath& clipPath, SkWStream* wStream) {
    using SkPDFUtils::EmptyPath, SkPDFUtils::EmptyVerb, SkPDFUtils::EmptyArea;
    if (!SkPDFUtils::EmitPath(clipPath,
                              EmptyPath::Preserve,
                              EmptyVerb::Discard,
                              EmptyArea::Preserve,
                              wStream)) {
        return;
    }
    SkPathFillType clipFill = clipPath.getFillType();
    NOT_IMPLEMENTED(clipFill == SkPathFillType::kInverseEvenOdd, false);
    NOT_IMPLEMENTED(clipFill == SkPathFillType::kInverseWinding, false);
    write_and_free(wStream,
                   skia_rs_pdf_dev_append_clip_op_for_fill_type(static_cast<uint32_t>(clipFill)));
}

void append_clip(const SkClipStack& clipStack, const SkIRect& bounds, SkWStream* wStream) {
    SkRect outsetBounds = SkRect::Make(bounds.makeOutset(1, 1));

    // Check simple-rect fast path in Rust.
    std::vector<SkiaRsPdfDevClipRectElement> elems;
    SkClipStack::Iter iter(clipStack, SkClipStack::Iter::kBottom_IterStart);
    while (const SkClipStack::Element* element = iter.next()) {
        SkiaRsPdfDevClipRectElement el{};
        switch (element->getDeviceSpaceType()) {
            case SkClipStack::Element::DeviceSpaceType::kEmpty:
                el.elem_type = 0;
                break;
            case SkClipStack::Element::DeviceSpaceType::kRect: {
                el.elem_type = 1;
                SkRect r = element->getDeviceSpaceRect();
                el.left = r.fLeft;
                el.top = r.fTop;
                el.right = r.fRight;
                el.bottom = r.fBottom;
                break;
            }
            default:
                el.elem_type = 2;
                break;
        }
        el.is_replace_op = element->isReplaceOp();
        el.is_intersect_op = (element->getOp() == SkClipOp::kIntersect);
        elems.push_back(el);
    }

    SkiaRsPdfDevRect clipStackRect{};
    if (skia_rs_pdf_dev_is_simple_rect_clip(elems.data(), elems.size(),
                                            to_dev_rect(outsetBounds), &clipStackRect)) {
        write_and_free(wStream, skia_rs_pdf_dev_append_rect_clip(clipStackRect));
        return;
    }

    if (is_complex_clip(clipStack)) {
        if (auto clipPath = Op(SkClipStack_AsPath(clipStack), SkPath::Rect(outsetBounds),
                               kIntersect_SkPathOp)) {
            append_clip_path(*clipPath, wStream);
        }
    } else {
        apply_clip(clipStack, outsetBounds, [wStream](const SkPath& path) {
            append_clip_path(path, wStream);
        });
    }
}

}  // namespace

void SkPDFGraphicStackState::updateClip(const SkClipStack* clipStack, const SkIRect& bounds) {
    uint32_t clipStackGenID = clipStack ? clipStack->getTopmostGenID()
                                        : SkClipStack::kWideOpenGenID;
    SkiaRsPdfDevStackState state = pack_stack_state(*this);
    bool needsEmit = false;
    write_and_free(fContentStream,
                   skia_rs_pdf_dev_stack_update_clip_begin(&state, clipStackGenID, &needsEmit));
    unpack_stack_state(state, this);
    if (needsEmit) {
        SkASSERT(clipStack);
        append_clip(*clipStack, bounds, fContentStream);
    }
}

void SkPDFGraphicStackState::updateMatrix(const SkMatrix& matrix) {
    float m9[9];
    matrix.get9(m9);
    SkiaRsPdfDevStackState state = pack_stack_state(*this);
    write_and_free(fContentStream, skia_rs_pdf_dev_stack_update_matrix(&state, m9));
    unpack_stack_state(state, this);
}

void SkPDFGraphicStackState::updateDrawingState(const SkPDFGraphicStackState::Entry& entry) {
    SkiaRsPdfDevStackState state = pack_stack_state(*this);
    SkiaRsPdfDevStackEntry devEntry = to_dev_entry(entry);
    write_and_free(fContentStream, skia_rs_pdf_dev_stack_update_drawing_state(&state, &devEntry));
    unpack_stack_state(state, this);
}

void SkPDFGraphicStackState::push() {
    SkASSERT(fStackDepth < kMaxStackDepth);
    SkiaRsPdfDevStackState state = pack_stack_state(*this);
    write_and_free(fContentStream, skia_rs_pdf_dev_stack_push(&state));
    unpack_stack_state(state, this);
}

void SkPDFGraphicStackState::pop() {
    SkASSERT(fStackDepth > 0);
    SkiaRsPdfDevStackState state = pack_stack_state(*this);
    write_and_free(fContentStream, skia_rs_pdf_dev_stack_pop(&state));
    unpack_stack_state(state, this);
}

void SkPDFGraphicStackState::drainStack() {
    if (fContentStream) {
        SkiaRsPdfDevStackState state = pack_stack_state(*this);
        write_and_free(fContentStream, skia_rs_pdf_dev_stack_drain(&state));
        unpack_stack_state(state, this);
    }
    SkASSERT(fStackDepth == 0);
}

// ============================================================================
// 3. SkPDFFormXObject (src/pdf/SkPDFFormXObject.cpp)
// ============================================================================

SkPDFIndirectReference SkPDFMakeFormXObject(SkPDFDocument* doc,
                                            std::unique_ptr<SkStreamAsset> content,
                                            SkPDFParentTreeKey structParentsKey,
                                            std::unique_ptr<SkPDFArray> mediaBox,
                                            std::unique_ptr<SkPDFDict> resourceDict,
                                            const SkMatrix& inverseTransform,
                                            const char* colorSpace) {
    std::unique_ptr<SkPDFDict> dict = SkPDFMakeDict();
    dict->insertName("Type", "XObject");
    dict->insertName("Subtype", "Form");
    float m9[9];
    inverseTransform.get9(m9);
    if (skia_rs_pdf_dev_form_xobject_include_matrix(m9)) {
        dict->insertObject("Matrix", SkPDFUtils::MatrixToArray(inverseTransform));
    }
    dict->insertObject("Resources", std::move(resourceDict));
    dict->insertObject("BBox", std::move(mediaBox));

    if (structParentsKey) {
        dict->insertInt("StructParents", structParentsKey.fValue);
    }

    auto group = SkPDFMakeDict("Group");
    group->insertName("S", "Transparency");
    if (colorSpace != nullptr) {
        group->insertName("CS", colorSpace);
    }
    group->insertBool("I", true);  // Isolated.
    dict->insertObject("Group", std::move(group));
    SkPDFIndirectReference xobject = SkPDFStreamOut(std::move(dict), std::move(content), doc);
    if (structParentsKey) {
        doc->setContentStreamRefForStructParentsKey(structParentsKey, xobject);
    }
    return xobject;
}

// ============================================================================
// 4. SkPDFBitmap (src/pdf/SkPDFBitmap.cpp)
// ============================================================================

namespace {

template <typename T>
void emit_image_stream(SkPDFDocument* doc,
                       SkPDFIndirectReference ref,
                       T writeStream,
                       SkISize size,
                       SkPDFUnion&& colorSpace,
                       SkPDFIndirectReference sMask,
                       size_t length,
                       int32_t format) {
    if (!ref) {
        return;
    }
    SkPDFDict pdfDict("XObject");
    pdfDict.insertName("Subtype", "Image");
    pdfDict.insertInt("Width", size.width());
    pdfDict.insertInt("Height", size.height());
    pdfDict.insertUnion("ColorSpace", std::move(colorSpace));
    if (sMask) {
        pdfDict.insertRef("SMask", sMask);
    }
    pdfDict.insertInt("BitsPerComponent", 8);
    if (const char* filter = skia_rs_pdf_dev_bitmap_filter_name(format)) {
        pdfDict.insertName("Filter", filter);
    }
    if (format == 0 /* DCT */) {
        pdfDict.insertInt("ColorTransform", 0);
    }
    pdfDict.insertInt("Length", length);
    doc->emitStream(pdfDict, std::move(writeStream), ref);
}

size_t do_deflated_alpha(const SkPixmap& pm, SkPDFDocument* doc, SkPDFIndirectReference ref) {
    int32_t compressionLevel = SkToInt(doc->metadata().fCompressionLevel);
    int32_t format = skia_rs_pdf_dev_bitmap_stream_format(compressionLevel);
    SkDynamicMemoryWStream buffer;
    SkWStream* stream = &buffer;
    std::optional<SkDeflateWStream> deflateWStream;
    if (format == 1 /* Flate */) {
        deflateWStream.emplace(&buffer, compressionLevel);
        stream = &*deflateWStream;
    }
    if (kAlpha_8_SkColorType == pm.colorType()) {
        SkASSERT(pm.rowBytes() == (size_t)pm.width());
        stream->write(pm.addr8(), pm.width() * pm.height());
    } else {
        SkASSERT(pm.alphaType() == kUnpremul_SkAlphaType);
        SkASSERT(pm.colorType() == kBGRA_8888_SkColorType);
        SkASSERT(pm.rowBytes() == (size_t)pm.width() * 4);
        skia_rs_pdf_dev_bitmap_extract_bgra_alpha(
                pm.addr32(), static_cast<size_t>(pm.width()) * static_cast<size_t>(pm.height()),
                write_chunk_to_stream, stream);
    }
    if (deflateWStream) {
        deflateWStream->finalize();
    }

    size_t length = SkToInt(buffer.bytesWritten());
    emit_image_stream(doc, ref, [&buffer](SkWStream* s) { buffer.writeToAndReset(s); },
                      pm.info().dimensions(), SkPDFUnion::Name("DeviceGray"),
                      SkPDFIndirectReference(), length, format);
    return length;
}

SkPDFUnion write_icc_profile(SkPDFDocument* doc, sk_sp<const SkData>&& icc, int channels) {
    SkPDFIndirectReference iccStreamRef;
    {
        static SkMutex iccProfileMapMutex;
        SkAutoMutexExclusive lock(iccProfileMapMutex);

        SkPDFIndirectReference* ref = doc->fICCProfileMap.find(SkPDFIccProfileKey{icc, channels});
        if (ref) {
            iccStreamRef = *ref;
        } else {
            std::unique_ptr<SkPDFDict> iccStreamDict = SkPDFMakeDict();
            iccStreamDict->insertInt("N", channels);
            iccStreamRef = SkPDFStreamOut(std::move(iccStreamDict), SkMemoryStream::Make(icc), doc);
            doc->fICCProfileMap.set(SkPDFIccProfileKey{icc, channels}, iccStreamRef);
        }
    }

    std::unique_ptr<SkPDFArray> iccPDF = SkPDFMakeArray();
    iccPDF->appendName("ICCBased");
    iccPDF->appendRef(iccStreamRef);
    return SkPDFUnion::Object(std::move(iccPDF));
}

bool icc_channel_mismatch(const skcms_ICCProfile* iccProfile, int expectedChannels) {
    int iccChannels = iccProfile ? skcms_GetInputChannelCount(iccProfile) : -1;
    return skia_rs_pdf_dev_bitmap_icc_mismatch(iccChannels, expectedChannels);
}

size_t do_deflated_image(const SkPixmap& pm,
                         SkPDFDocument* doc,
                         bool isOpaque,
                         SkPDFIndirectReference ref) {
    int32_t compressionLevel = SkToInt(doc->metadata().fCompressionLevel);
    int32_t format = skia_rs_pdf_dev_bitmap_stream_format(compressionLevel);
    SkDynamicMemoryWStream dynamic;
    SkNullWStream writeOnly;
    SkWStream* buffer = ref ? static_cast<SkWStream*>(&dynamic) : &writeOnly;
    SkWStream* stream = buffer;
    std::optional<SkDeflateWStream> deflateWStream;
    if (format == 1 /* Flate */) {
        deflateWStream.emplace(buffer, compressionLevel);
        stream = &*deflateWStream;
    }
    SkPDFUnion colorSpace = SkPDFUnion::Name("DeviceGray");
    int channels;
    switch (pm.colorType()) {
        case kAlpha_8_SkColorType:
            channels = 1;
            skia_rs_pdf_dev_bitmap_emit_zeros(
                    static_cast<size_t>(pm.width()) * static_cast<size_t>(pm.height()),
                    write_chunk_to_stream, stream);
            break;
        case kGray_8_SkColorType:
            channels = 1;
            SkASSERT(isOpaque);
            SkASSERT(pm.rowBytes() == (size_t)pm.width());
            stream->write(pm.addr8(), pm.width() * pm.height());
            break;
        default:
            colorSpace = SkPDFUnion::Name("DeviceRGB");
            channels = 3;
            SkASSERT(pm.alphaType() == kUnpremul_SkAlphaType);
            SkASSERT(pm.colorType() == kBGRA_8888_SkColorType);
            SkASSERT(pm.rowBytes() == (size_t)pm.width() * 4);
            skia_rs_pdf_dev_bitmap_extract_bgra_rgb(
                    pm.addr32(), static_cast<size_t>(pm.width()), static_cast<size_t>(pm.height()),
                    write_chunk_to_stream, stream);
            break;
    }
    if (deflateWStream) {
        deflateWStream->finalize();
    }

    if (pm.colorSpace()) {
        skcms_ICCProfile iccProfile;
        pm.colorSpace()->toProfile(&iccProfile);
        if (!icc_channel_mismatch(&iccProfile, channels)) {
            sk_sp<SkData> iccData = SkWriteICCProfile(&iccProfile, "");
            colorSpace = write_icc_profile(doc, std::move(iccData), channels);
        }
    }

    size_t length = buffer->bytesWritten();
    SkPDFIndirectReference sMask;
    if (!isOpaque && ref) {
        sMask = doc->reserveRef();
    }
    emit_image_stream(doc, ref, [&dynamic](SkWStream* s) { dynamic.writeToAndReset(s); },
                      pm.info().dimensions(), std::move(colorSpace), sMask, length, format);
    if (!isOpaque) {
        length += do_deflated_alpha(pm, doc, sMask);
    }
    return length;
}

size_t do_jpeg(sk_sp<const SkData> data,
               SkColorSpace* imageColorSpace,
               SkPDFDocument* doc,
               SkISize size,
               SkPDFIndirectReference ref) {
    if (!ref) {
        return data->size();
    }

    SkPDF::DecodeJpegCallback decodeJPEG = doc->metadata().jpegDecoder;
    if (!decodeJPEG) {
        return 0;
    }
    std::unique_ptr<SkCodec> codec = decodeJPEG(data);
    if (!codec) {
        return 0;
    }

    SkISize jpegSize = codec->dimensions();
    const SkEncodedInfo& encodedInfo = SkCodecPriv::GetEncodedInfo(codec.get());
    SkEncodedInfo::Color jpegColorType = encodedInfo.color();
    SkEncodedOrigin exifOrientation = codec->getOrigin();

    int32_t encodedColor = (jpegColorType == SkEncodedInfo::kYUV_Color)
                         ? 0
                         : (jpegColorType == SkEncodedInfo::kGray_Color ? 1 : 2);
    int32_t channels = 0;
    const char* csName = skia_rs_pdf_dev_bitmap_classify_jpeg(
            jpegSize.width(), jpegSize.height(), size.width(), size.height(),
            encodedColor, kTopLeft_SkEncodedOrigin == exifOrientation, &channels);
    if (!csName) {
        return 0;
    }

    SkPDFUnion colorSpace = SkPDFUnion::Name(csName);

    if (sk_sp<const SkData> encodedIccProfileData = encodedInfo.profileData();
        encodedIccProfileData && !icc_channel_mismatch(encodedInfo.profile(), channels)) {
        colorSpace = write_icc_profile(doc, std::move(encodedIccProfileData), channels);
    } else if (const skcms_ICCProfile* codecIccProfile = codec->getICCProfile();
               codecIccProfile && !icc_channel_mismatch(codecIccProfile, channels)) {
        sk_sp<SkData> codecIccData = SkWriteICCProfile(codecIccProfile, "");
        colorSpace = write_icc_profile(doc, std::move(codecIccData), channels);
    } else if (imageColorSpace) {
        skcms_ICCProfile imageIccProfile;
        imageColorSpace->toProfile(&imageIccProfile);
        if (!icc_channel_mismatch(&imageIccProfile, channels)) {
            sk_sp<SkData> imageIccData = SkWriteICCProfile(&imageIccProfile, "");
            colorSpace = write_icc_profile(doc, std::move(imageIccData), channels);
        }
    }

    emit_image_stream(doc, ref,
                      [&data](SkWStream* dst) { dst->write(data->data(), data->size()); },
                      jpegSize, std::move(colorSpace),
                      SkPDFIndirectReference(), SkToInt(data->size()), 0 /* DCT */);
    return data->size();
}

SkBitmap to_pixels(const SkImage* image) {
    SkBitmap bm;
    int w = image->width(), h = image->height();
    switch (image->colorType()) {
        case kAlpha_8_SkColorType:
            bm.allocPixels(SkImageInfo::MakeA8(w, h));
            break;
        case kGray_8_SkColorType:
            bm.allocPixels(SkImageInfo::Make(w, h, kGray_8_SkColorType, kOpaque_SkAlphaType));
            break;
        default: {
            SkAlphaType at = bm.isOpaque() ? kOpaque_SkAlphaType : kUnpremul_SkAlphaType;
            bm.allocPixels(
                SkImageInfo::Make(w, h, kBGRA_8888_SkColorType, at, image->refColorSpace()));
        }
    }
    if (!image->readPixels(nullptr, bm.pixmap(), 0, 0)) {
        bm.eraseColor(SkColorSetARGB(0xFF, 0, 0, 0));
    }
    return bm;
}

size_t serialize_image(const SkImage* img,
                       int encodingQuality,
                       SkPDFDocument* doc,
                       SkPDFIndirectReference ref) {
    SkASSERT(img);
    SkASSERT(doc);
    SkASSERT(encodingQuality >= 0);
    SkISize dimensions = img->dimensions();

    if (sk_sp<const SkData> data = img->refEncodedData()) {
        if (size_t size = do_jpeg(std::move(data), img->colorSpace(), doc, dimensions, ref)) {
            return size;
        }
    }
    SkBitmap bm = to_pixels(img);
    const SkPixmap& pm = bm.pixmap();
    SkPDF::EncodeJpegCallback encodeJPEG = doc->metadata().jpegEncoder;

    bool isOpaque = pm.isOpaque() || pm.computeIsOpaque();
    if (encodeJPEG && encodingQuality <= 100 && isOpaque) {
        SkDynamicMemoryWStream stream;
        if (encodeJPEG(&stream, pm, encodingQuality)) {
            if (size_t size = do_jpeg(stream.detachAsData(), pm.colorSpace(), doc, dimensions, ref)) {
                return size;
            }
        }
    }
    return do_deflated_image(pm, doc, isOpaque, ref);
}

}  // namespace

size_t SkPDFSerializeImageSize(const SkImage* img, SkPDFDocument* doc, int encodingQuality) {
    return serialize_image(img, encodingQuality, doc, SkPDFIndirectReference());
}

SkPDFIndirectReference SkPDFSerializeImage(const SkImage* img,
                                           SkPDFDocument* doc,
                                           int encodingQuality) {
    SkASSERT(img);
    SkASSERT(doc);
    SkPDFIndirectReference ref = doc->reserveRef();
    if (SkFunctionalExecutor* executor = doc->executor()) {
        SkRef(img);
        doc->incrementJobCount();
        executor->add([img, encodingQuality, doc, ref]() {
            serialize_image(img, encodingQuality, doc, ref);
            SkSafeUnref(img);
            doc->signalJobComplete();
        });
        return ref;
    }
    serialize_image(img, encodingQuality, doc, ref);
    return ref;
}

// ============================================================================
// 5. SkPDFGradientShader (src/pdf/SkPDFGradientShader.cpp)
// ============================================================================

namespace {

static_assert(sizeof(SkColor4f) == 4 * sizeof(float), "SkColor4f layout");
static_assert(static_cast<int32_t>(SkShaderBase::GradientType::kNone) == 0);
static_assert(static_cast<int32_t>(SkShaderBase::GradientType::kConical) == 1);
static_assert(static_cast<int32_t>(SkShaderBase::GradientType::kLinear) == 2);
static_assert(static_cast<int32_t>(SkShaderBase::GradientType::kRadial) == 3);
static_assert(static_cast<int32_t>(SkShaderBase::GradientType::kSweep) == 4);
static_assert(static_cast<int32_t>(SkTileMode::kClamp) == 0);
static_assert(static_cast<int32_t>(SkTileMode::kRepeat) == 1);
static_assert(static_cast<int32_t>(SkTileMode::kMirror) == 2);
static_assert(static_cast<int32_t>(SkTileMode::kDecal) == 3);
static_assert(static_cast<int32_t>(SkBlendMode::kClear) == 0);
static_assert(static_cast<int32_t>(SkBlendMode::kSrc) == 1);
static_assert(static_cast<int32_t>(SkBlendMode::kDst) == 2);
static_assert(static_cast<int32_t>(SkBlendMode::kSrcOver) == 3);
static_assert(static_cast<int32_t>(SkBlendMode::kDstOver) == 4);
static_assert(static_cast<int32_t>(SkBlendMode::kSrcIn) == 5);
static_assert(static_cast<int32_t>(SkBlendMode::kDstIn) == 6);
static_assert(static_cast<int32_t>(SkBlendMode::kSrcOut) == 7);
static_assert(static_cast<int32_t>(SkBlendMode::kDstOut) == 8);
static_assert(static_cast<int32_t>(SkBlendMode::kSrcATop) == 9);
static_assert(static_cast<int32_t>(SkBlendMode::kDstATop) == 10);
static_assert(static_cast<int32_t>(SkBlendMode::kXor) == 11);
static_assert(static_cast<int32_t>(SkBlendMode::kPlus) == 12);
static_assert(static_cast<int32_t>(SkBlendMode::kModulate) == 13);
static_assert(static_cast<int32_t>(SkBlendMode::kMultiply) == 24);
static_assert(static_cast<int32_t>(SkCanvas::kPoints_PointMode) == 0);
static_assert(static_cast<int32_t>(SkCanvas::kLines_PointMode) == 1);
static_assert(static_cast<int32_t>(SkCanvas::kPolygon_PointMode) == 2);
static_assert(static_cast<int32_t>(SkPaint::kFill_Style) == 0);
static_assert(static_cast<int32_t>(SkPaint::kButt_Cap) == 0);
static_assert(static_cast<int32_t>(SkPaint::kRound_Cap) == 1);
static_assert(static_cast<int32_t>(SkPaint::kSquare_Cap) == 2);
static_assert(static_cast<int32_t>(SkPaint::kMiter_Join) == 0);
static_assert(static_cast<int32_t>(SkPaint::kRound_Join) == 1);
static_assert(static_cast<int32_t>(SkPaint::kBevel_Join) == 2);
static_assert(static_cast<int32_t>(SkPathFillType::kWinding) == 0);
static_assert(static_cast<int32_t>(SkPathFillType::kEvenOdd) == 1);
static_assert(static_cast<int32_t>(SkPDFGraphicState::kAlpha_SMaskMode) == 0);
static_assert(static_cast<int32_t>(SkPDFGraphicState::kLuminosity_SMaskMode) == 1);

uint32_t hash_grad_info(const SkShaderBase::GradientInfo& v) {
    uint32_t buffer[] = {
        (uint32_t)v.fColorCount,
        SkChecksum::Hash32(v.fColors, v.fColorCount * sizeof(SkColor)),
        SkChecksum::Hash32(v.fColorOffsets, v.fColorCount * sizeof(SkScalar)),
        SkChecksum::Hash32(v.fPoint, 2 * sizeof(SkPoint)),
        SkChecksum::Hash32(v.fRadius, 2 * sizeof(SkScalar)),
        (uint32_t)v.fTileMode,
        v.fPremulInterp,
    };
    return SkChecksum::Hash32(buffer, sizeof(buffer));
}

uint32_t hash_grad_key(const SkPDFGradientShader::Key& k) {
    uint32_t buffer[] = {
        (uint32_t)k.fType,
        hash_grad_info(k.fInfo),
        SkChecksum::Hash32(&k.fCanvasTransform, sizeof(SkMatrix)),
        SkChecksum::Hash32(&k.fShaderTransform, sizeof(SkMatrix)),
        SkChecksum::Hash32(&k.fBBox, sizeof(SkIRect))
    };
    return SkChecksum::Hash32(buffer, sizeof(buffer));
}

std::unique_ptr<SkPDFDict> create_interpolation_function(const SkColor4f& color1,
                                                         const SkColor4f& color2) {
    auto retval = SkPDFMakeDict();

    auto c0 = SkPDFMakeArray();
    c0->appendColorComponentF(color1.fR);
    c0->appendColorComponentF(color1.fG);
    c0->appendColorComponentF(color1.fB);
    retval->insertObject("C0", std::move(c0));

    auto c1 = SkPDFMakeArray();
    c1->appendColorComponentF(color2.fR);
    c1->appendColorComponentF(color2.fG);
    c1->appendColorComponentF(color2.fB);
    retval->insertObject("C1", std::move(c1));

    retval->insertObject("Domain", SkPDFMakeArray(0, 1));
    retval->insertInt("FunctionType", 2);
    retval->insertScalar("N", 1.0f);
    return retval;
}

std::unique_ptr<SkPDFDict> gradient_stitch_code(const SkShaderBase::GradientInfo& info) {
    const size_t inCount = static_cast<size_t>(info.fColorCount);
    std::vector<SkColor4f> colors(inCount);
    std::vector<SkScalar> colorOffsets(inCount);

    size_t colorCount = skia_rs_pdf_dev_gradient_normalize_stitch_stops(
            reinterpret_cast<const float (*)[4]>(info.fColors),
            info.fColorOffsets,
            inCount,
            reinterpret_cast<float (*)[4]>(colors.data()),
            colorOffsets.data());

    if (colorCount == 2) {
        return create_interpolation_function(colors[0], colors[1]);
    }

    auto retval = SkPDFMakeDict();
    auto encode = SkPDFMakeArray();
    auto bounds = SkPDFMakeArray();
    auto functions = SkPDFMakeArray();

    retval->insertObject("Domain", SkPDFMakeArray(0, 1));
    retval->insertInt("FunctionType", 3);

    for (size_t idx = 1; idx < colorCount; idx++) {
        if (idx > 1) {
            bounds->appendScalar(colorOffsets[idx - 1]);
        }
        encode->appendScalar(0);
        encode->appendScalar(1.0f);
        functions->appendObject(create_interpolation_function(colors[idx - 1], colors[idx]));
    }

    retval->insertObject("Encode", std::move(encode));
    retval->insertObject("Bounds", std::move(bounds));
    retval->insertObject("Functions", std::move(functions));
    return retval;
}

SkPDFIndirectReference make_ps_function(std::unique_ptr<SkStreamAsset> psCode,
                                        std::unique_ptr<SkPDFArray> domain,
                                        std::unique_ptr<SkPDFObject> range,
                                        SkPDFDocument* doc) {
    std::unique_ptr<SkPDFDict> dict = SkPDFMakeDict();
    dict->insertInt("FunctionType", 4);
    dict->insertObject("Domain", std::move(domain));
    dict->insertObject("Range", std::move(range));
    return SkPDFStreamOut(std::move(dict), std::move(psCode), doc);
}

SkPDFIndirectReference make_function_shader(SkPDFDocument* doc,
                                            const SkPDFGradientShader::Key& state) {
    const SkShaderBase::GradientInfo& info = state.fInfo;
    SkMatrix finalMatrix = state.fCanvasTransform;
    finalMatrix.preConcat(state.fShaderTransform);

    bool doStitchFunctions = skia_rs_pdf_dev_gradient_should_stitch(
            static_cast<int32_t>(state.fType),
            static_cast<int32_t>(info.fTileMode),
            finalMatrix.hasPerspective(),
            info.fPremulInterp);

    enum class ShadingType : int32_t {
        Function = 1,
        Axial = 2,
        Radial = 3,
    } shadingType;

    auto pdfShader = SkPDFMakeDict();
    if (doStitchFunctions) {
        pdfShader->insertObject("Function", gradient_stitch_code(info));

        if (info.fTileMode == SkTileMode::kClamp) {
            auto extend = SkPDFMakeArray();
            extend->reserve(2);
            extend->appendBool(true);
            extend->appendBool(true);
            pdfShader->insertObject("Extend", std::move(extend));
        }

        std::unique_ptr<SkPDFArray> coords;
        switch (state.fType) {
            case SkShaderBase::GradientType::kLinear: {
                shadingType = ShadingType::Axial;
                const SkPoint& pt1 = info.fPoint[0];
                const SkPoint& pt2 = info.fPoint[1];
                coords = SkPDFMakeArray(pt1.x(), pt1.y(), pt2.x(), pt2.y());
            } break;
            case SkShaderBase::GradientType::kRadial: {
                shadingType = ShadingType::Radial;
                const SkPoint& pt1 = info.fPoint[0];
                coords = SkPDFMakeArray(pt1.x(), pt1.y(), 0,
                                        pt1.x(), pt1.y(), info.fRadius[0]);
            } break;
            case SkShaderBase::GradientType::kConical: {
                shadingType = ShadingType::Radial;
                SkScalar r1 = info.fRadius[0];
                SkScalar r2 = info.fRadius[1];
                SkPoint pt1 = info.fPoint[0];
                SkPoint pt2 = info.fPoint[1];
                skia_rs_pdf_dev_gradient_fix_up_radius(pt1.x(), pt1.y(), &r1,
                                                       pt2.x(), pt2.y(), &r2);
                coords = SkPDFMakeArray(pt1.x(), pt1.y(), r1,
                                        pt2.x(), pt2.y(), r2);
                break;
            }
            case SkShaderBase::GradientType::kSweep:
            case SkShaderBase::GradientType::kNone:
            default:
                SkASSERT(false);
                return SkPDFIndirectReference();
        }
        pdfShader->insertObject("Coords", std::move(coords));
    } else {
        shadingType = ShadingType::Function;

        SkPoint transformPoints[2] = {info.fPoint[0], info.fPoint[1]};
        switch (state.fType) {
            case SkShaderBase::GradientType::kLinear:
                break;
            case SkShaderBase::GradientType::kRadial:
                transformPoints[1] = transformPoints[0];
                transformPoints[1].fX += info.fRadius[0];
                break;
            case SkShaderBase::GradientType::kConical:
                transformPoints[1] = transformPoints[0];
                transformPoints[1].fX += SK_Scalar1;
                break;
            case SkShaderBase::GradientType::kSweep:
                transformPoints[1] = transformPoints[0];
                transformPoints[1].fX += SK_Scalar1;
                break;
            case SkShaderBase::GradientType::kNone:
            default:
                return SkPDFIndirectReference();
        }

        float mapper9[9];
        skia_rs_pdf_dev_gradient_unit_to_points_matrix(
                transformPoints[0].fX, transformPoints[0].fY,
                transformPoints[1].fX, transformPoints[1].fY,
                mapper9);
        SkMatrix mapperMatrix;
        mapperMatrix.set9(mapper9);

        finalMatrix.preConcat(mapperMatrix);

        SkMatrix perspectiveInverseOnly = SkMatrix::I();
        if (finalMatrix.hasPerspective()) {
            float in9[9], affine9[9], pinv9[9];
            finalMatrix.get9(in9);
            if (!skia_rs_pdf_dev_gradient_split_perspective(in9, affine9, pinv9)) {
                return SkPDFIndirectReference();
            }
            finalMatrix.set9(affine9);
            perspectiveInverseOnly.set9(pinv9);
        }

        SkRect bbox;
        bbox.set(state.fBBox);
        if (!SkPDFUtils::InverseTransformBBox(finalMatrix, &bbox)) {
            return SkPDFIndirectReference();
        }

        SkShaderBase::GradientInfo infoCopy = info;
        if (state.fType == SkShaderBase::GradientType::kConical) {
            auto inverseMapperMatrix = mapperMatrix.invert();
            if (!inverseMapperMatrix) {
                return SkPDFIndirectReference();
            }
            inverseMapperMatrix->mapPoints(infoCopy.fPoint);
            infoCopy.fRadius[0] = inverseMapperMatrix->mapRadius(info.fRadius[0]);
            infoCopy.fRadius[1] = inverseMapperMatrix->mapRadius(info.fRadius[1]);
        }

        float pts4[4] = {
            infoCopy.fPoint[0].fX, infoCopy.fPoint[0].fY,
            infoCopy.fPoint[1].fX, infoCopy.fPoint[1].fY,
        };
        float radii2[2] = {infoCopy.fRadius[0], infoCopy.fRadius[1]};
        float pinv9[9];
        perspectiveInverseOnly.get9(pinv9);

        SkiaRsPdfDevBytes psBytes = skia_rs_pdf_dev_gradient_emit_ps(
                static_cast<int32_t>(state.fType),
                reinterpret_cast<const float (*)[4]>(infoCopy.fColors),
                infoCopy.fColorOffsets,
                static_cast<size_t>(infoCopy.fColorCount),
                pts4, radii2,
                static_cast<int32_t>(infoCopy.fTileMode),
                infoCopy.fPremulInterp,
                pinv9);

        pdfShader->insertObject(
                "Domain", SkPDFMakeArray(bbox.left(), bbox.right(), bbox.top(), bbox.bottom()));

        auto domain = SkPDFMakeArray(bbox.left(), bbox.right(), bbox.top(), bbox.bottom());
        std::unique_ptr<SkPDFArray> rangeObject = SkPDFMakeArray(0, 1, 0, 1, 0, 1);
        pdfShader->insertRef("Function",
                             make_ps_function(bytes_to_stream(psBytes), std::move(domain),
                                              std::move(rangeObject), doc));
    }

    pdfShader->insertInt("ShadingType", SkToS32(shadingType));
    pdfShader->insertName("ColorSpace", "DeviceRGB");

    SkPDFDict pdfFunctionShader("Pattern");
    pdfFunctionShader.insertInt("PatternType", 2);
    pdfFunctionShader.insertObject("Matrix", SkPDFUtils::MatrixToArray(finalMatrix));
    pdfFunctionShader.insertObject("Shading", std::move(pdfShader));
    return doc->emit(pdfFunctionShader);
}

SkPDFIndirectReference find_pdf_shader(SkPDFDocument* doc,
                                       SkPDFGradientShader::Key key,
                                       bool makeAlphaShader);

std::unique_ptr<SkPDFDict> get_gradient_resource_dict(SkPDFIndirectReference functionShader,
                                                      SkPDFIndirectReference gState) {
    std::vector<SkPDFIndirectReference> patternShaders;
    if (functionShader != SkPDFIndirectReference()) {
        patternShaders.push_back(functionShader);
    }
    std::vector<SkPDFIndirectReference> graphicStates;
    if (gState != SkPDFIndirectReference()) {
        graphicStates.push_back(gState);
    }
    return SkPDFMakeResourceDict(std::move(graphicStates),
                                 std::move(patternShaders),
                                 std::vector<SkPDFIndirectReference>(),
                                 std::vector<SkPDFIndirectReference>());
}

std::unique_ptr<SkStreamAsset> create_pattern_fill_content(int gsIndex,
                                                           int patternIndex,
                                                           SkRect& bounds) {
    return bytes_to_stream(skia_rs_pdf_dev_gradient_pattern_fill_content(
            gsIndex, patternIndex, bounds.fLeft, bounds.fTop, bounds.fRight, bounds.fBottom));
}

bool grad_key_has_alpha(const SkPDFGradientShader::Key& key) {
    SkASSERT(key.fType != SkShaderBase::GradientType::kNone);
    return skia_rs_pdf_dev_gradient_colors_have_alpha(
            reinterpret_cast<const float (*)[4]>(key.fInfo.fColors),
            static_cast<size_t>(key.fInfo.fColorCount));
}

bool grad_shader_has_alpha(const SkShader* shader, const SkPDFGradientShader::Key& key) {
    SkASSERT(shader);
    SkASSERT(key.fType != SkShaderBase::GradientType::kNone);
    if (shader->isOpaque()) {
        return false;
    }
    return grad_key_has_alpha(key);
}

SkPDFGradientShader::Key clone_grad_key(const SkPDFGradientShader::Key& k) {
    SkPDFGradientShader::Key clone = {
        k.fType,
        k.fInfo,
        std::unique_ptr<SkColor4f[]>(new SkColor4f[k.fInfo.fColorCount]),
        std::unique_ptr<SkScalar[]>(new SkScalar[k.fInfo.fColorCount]),
        k.fCanvasTransform,
        k.fShaderTransform,
        k.fBBox, 0};
    clone.fInfo.fColors = clone.fColors.get();
    clone.fInfo.fColorOffsets = clone.fStops.get();
    for (int i = 0; i < clone.fInfo.fColorCount; i++) {
        clone.fInfo.fColorOffsets[i] = k.fInfo.fColorOffsets[i];
        clone.fInfo.fColors[i] = k.fInfo.fColors[i];
    }
    return clone;
}

SkPDFIndirectReference create_smask_graphic_state(SkPDFDocument* doc,
                                                  const SkPDFGradientShader::Key& state) {
    SkASSERT(state.fType != SkShaderBase::GradientType::kNone);
    SkPDFGradientShader::Key luminosityState = clone_grad_key(state);
    for (int i = 0; i < luminosityState.fInfo.fColorCount; i++) {
        float alpha = luminosityState.fInfo.fColors[i].fA;
        luminosityState.fInfo.fColors[i] = SkColor4f{alpha, alpha, alpha, 1.0f};
    }
    luminosityState.fInfo.fPremulInterp = false;
    luminosityState.fHash = hash_grad_key(luminosityState);

    SkASSERT(!grad_key_has_alpha(luminosityState));
    SkPDFIndirectReference luminosityShader = find_pdf_shader(doc, std::move(luminosityState), false);
    std::unique_ptr<SkPDFDict> resources = get_gradient_resource_dict(luminosityShader,
                                                                      SkPDFIndirectReference());
    SkRect bbox = SkRect::Make(state.fBBox);
    SkPDFIndirectReference alphaMask =
            SkPDFMakeFormXObject(doc,
                                 create_pattern_fill_content(-1, luminosityShader.fValue, bbox),
                                 SkPDFParentTreeKey(),
                                 SkPDFUtils::RectToArray(bbox),
                                 std::move(resources),
                                 SkMatrix::I(),
                                 "DeviceRGB");
    return SkPDFGraphicState::GetSMaskGraphicState(
            alphaMask, false, SkPDFGraphicState::kLuminosity_SMaskMode, doc);
}

SkPDFIndirectReference make_alpha_function_shader(SkPDFDocument* doc,
                                                  const SkPDFGradientShader::Key& state) {
    SkASSERT(state.fType != SkShaderBase::GradientType::kNone);
    SkPDFGradientShader::Key opaqueState = clone_grad_key(state);
    const bool keepAlpha = opaqueState.fInfo.fPremulInterp;
    if (!keepAlpha) {
        for (int i = 0; i < opaqueState.fInfo.fColorCount; i++) {
            opaqueState.fInfo.fColors[i].fA = 1.0f;
        }
        opaqueState.fHash = hash_grad_key(opaqueState);
        SkASSERT(!grad_key_has_alpha(opaqueState));
    }
    SkRect bbox = SkRect::Make(state.fBBox);
    SkPDFIndirectReference colorShader = find_pdf_shader(doc, std::move(opaqueState), false);
    if (!colorShader) {
        return SkPDFIndirectReference();
    }
    SkPDFIndirectReference alphaGsRef = create_smask_graphic_state(doc, state);
    std::unique_ptr<SkPDFDict> resourceDict = get_gradient_resource_dict(colorShader, alphaGsRef);
    std::unique_ptr<SkStreamAsset> colorStream =
            create_pattern_fill_content(alphaGsRef.fValue, colorShader.fValue, bbox);
    std::unique_ptr<SkPDFDict> alphaFunctionShader = SkPDFMakeDict();
    SkPDFUtils::PopulateTilingPatternDict(alphaFunctionShader.get(), bbox, false, false,
                                          std::move(resourceDict), SkMatrix::I());
    return SkPDFStreamOut(std::move(alphaFunctionShader), std::move(colorStream), doc);
}

SkPDFGradientShader::Key make_grad_key(const SkShader* shader,
                                       const SkMatrix& canvasTransform,
                                       const SkIRect& bbox) {
    SkPDFGradientShader::Key key = {
         SkShaderBase::GradientType::kNone,
         {0, nullptr, nullptr, {{0, 0}, {0, 0}}, {0, 0}, SkTileMode::kClamp, 0},
         nullptr,
         nullptr,
         canvasTransform,
         SkPDFUtils::GetShaderLocalMatrix(shader),
         bbox, 0};
    key.fType = as_SB(shader)->asGradient(&key.fInfo);
    SkASSERT(SkShaderBase::GradientType::kNone != key.fType);
    SkASSERT(key.fInfo.fColorCount > 0);
    key.fColors = std::make_unique<SkColor4f[]>(key.fInfo.fColorCount);
    key.fStops = std::make_unique<SkScalar[]>(key.fInfo.fColorCount);
    key.fInfo.fColors = key.fColors.get();
    key.fInfo.fColorOffsets = key.fStops.get();
    as_SB(shader)->asGradient(&key.fInfo);
    if (key.fInfo.fPremulInterp) {
        bool changedByPremul = skia_rs_pdf_dev_gradient_premul_colors(
                reinterpret_cast<float (*)[4]>(key.fInfo.fColors),
                static_cast<size_t>(key.fInfo.fColorCount));
        if (!changedByPremul) {
            key.fInfo.fPremulInterp = false;
        }
    }
    key.fHash = hash_grad_key(key);
    return key;
}

SkPDFIndirectReference find_pdf_shader(SkPDFDocument* doc,
                                       SkPDFGradientShader::Key key,
                                       bool makeAlphaShader) {
    auto& gradientPatternMap = doc->fGradientPatternMap;
    if (SkPDFIndirectReference* ptr = gradientPatternMap.find(key)) {
        return *ptr;
    }
    SkPDFIndirectReference pdfShader;
    if (makeAlphaShader) {
        pdfShader = make_alpha_function_shader(doc, key);
    } else {
        pdfShader = make_function_shader(doc, key);
    }
    gradientPatternMap.set(std::move(key), pdfShader);
    return pdfShader;
}

}  // namespace

SkPDFIndirectReference SkPDFGradientShader::Make(SkPDFDocument* doc,
                                                 SkShader* shader,
                                                 const SkMatrix& canvasTransform,
                                                 const SkIRect& bbox) {
    SkASSERT(doc);
    SkASSERT(shader);
    SkPDFGradientShader::Key key = make_grad_key(shader, canvasTransform, bbox);
    const bool makeAlphaShader = grad_shader_has_alpha(shader, key);
    if (doc->metadata().fRasterizeAlphaGradientsForPrinting && makeAlphaShader) {
        return SkPDFIndirectReference();
    }
    return find_pdf_shader(doc, std::move(key), makeAlphaShader);
}

// ============================================================================
// 6. SkPDFShader (src/pdf/SkPDFShader.cpp)
// ============================================================================

namespace {

void draw_image_to_canvas(SkCanvas* canvas, const SkImage* image, SkColor4f paintColor) {
    SkPaint paint(paintColor);
    canvas->drawImage(image, 0, 0, SkSamplingOptions(), &paint);
}

SkBitmap image_to_bitmap(const SkImage* image) {
    SkBitmap bitmap;
    if (!SkPDFUtils::ToBitmap(image, &bitmap)) {
        bitmap.allocN32Pixels(image->width(), image->height());
        bitmap.eraseColor(0x00000000);
    }
    return bitmap;
}

void draw_image_with_matrix(SkCanvas* canvas, const SkImage* image,
                            const SkMatrix& matrix, SkColor4f paintColor) {
    SkAutoCanvasRestore acr(canvas, true);
    canvas->concat(matrix);
    draw_image_to_canvas(canvas, image, paintColor);
}

void draw_bitmap_with_matrix(SkCanvas* canvas, const SkBitmap& bm,
                             const SkMatrix& matrix, SkColor4f paintColor) {
    SkAutoCanvasRestore acr(canvas, true);
    canvas->concat(matrix);
    SkPaint paint(paintColor);
    canvas->drawImage(bm.asImage(), 0, 0, SkSamplingOptions(), &paint);
}

void fill_color_from_bitmap(SkCanvas* canvas,
                            float left, float top, float right, float bottom,
                            const SkBitmap& bitmap, int x, int y, float alpha) {
    SkRect rect{left, top, right, bottom};
    if (!rect.isEmpty()) {
        SkColor4f color = SkColor4f::FromColor(bitmap.getColor(x, y));
        SkPaint paint(SkColor4f{color.fR, color.fG, color.fB, alpha * color.fA});
        canvas->drawRect(rect, paint);
    }
}

SkMatrix scale_translate(SkScalar sx, SkScalar sy, SkScalar tx, SkScalar ty) {
    SkMatrix m;
    m.setScaleTranslate(sx, sy, tx, ty);
    return m;
}

SkPDFIndirectReference make_image_shader(SkPDFDocument* doc,
                                         SkMatrix finalMatrix,
                                         SkTileMode tileModesX,
                                         SkTileMode tileModesY,
                                         SkRect bBox,
                                         const SkImage* image,
                                         SkColor4f paintColor) {
    SkRect deviceBounds = bBox;
    if (!SkPDFUtils::InverseTransformBBox(finalMatrix, &deviceBounds)) {
        return SkPDFIndirectReference();
    }

    const SkiaRsPdfDevImageShaderLayout layout = skia_rs_pdf_dev_shader_image_layout(
            to_dev_rect(deviceBounds),
            image->width(),
            image->height(),
            static_cast<int32_t>(tileModesX),
            static_cast<int32_t>(tileModesY));

    deviceBounds = from_dev_rect(layout.device_bounds);
    SkISize patternDeviceSize = {layout.pattern_device_w, layout.pattern_device_h};
    auto patternDevice = sk_make_sp<SkPDFDevice>(patternDeviceSize, doc);
    SkCanvas canvas(patternDevice);

    SkScalar width = SkIntToScalar(image->width());
    SkScalar height = SkIntToScalar(image->height());

    canvas.translate(layout.canvas_translate_x, layout.canvas_translate_y);
    finalMatrix.preTranslate(layout.pre_translate_x, layout.pre_translate_y);

    draw_image_to_canvas(&canvas, image, paintColor);

    if (tileModesX == SkTileMode::kMirror) {
        draw_image_with_matrix(&canvas, image, scale_translate(-1, 1, 2 * width, 0), paintColor);
    }
    if (tileModesY == SkTileMode::kMirror) {
        draw_image_with_matrix(&canvas, image, scale_translate(1, -1, 0, 2 * height), paintColor);
    }
    if (tileModesX == SkTileMode::kMirror && tileModesY == SkTileMode::kMirror) {
        draw_image_with_matrix(&canvas, image, scale_translate(-1, -1, 2 * width, 2 * height), paintColor);
    }

    SkBitmap bitmap;
    if (tileModesX == SkTileMode::kClamp || tileModesY == SkTileMode::kClamp) {
        bitmap = image_to_bitmap(image);
    }

    if (tileModesX == SkTileMode::kClamp && tileModesY == SkTileMode::kClamp) {
        SkASSERT(!bitmap.drawsNothing());
        fill_color_from_bitmap(&canvas, deviceBounds.left(), deviceBounds.top(), 0, 0,
                               bitmap, 0, 0, paintColor.fA);
        fill_color_from_bitmap(&canvas, width, deviceBounds.top(), deviceBounds.right(), 0,
                               bitmap, bitmap.width() - 1, 0, paintColor.fA);
        fill_color_from_bitmap(&canvas, width, height, deviceBounds.right(), deviceBounds.bottom(),
                               bitmap, bitmap.width() - 1, bitmap.height() - 1, paintColor.fA);
        fill_color_from_bitmap(&canvas, deviceBounds.left(), height, 0, deviceBounds.bottom(),
                               bitmap, 0, bitmap.height() - 1, paintColor.fA);
    }

    if (tileModesX == SkTileMode::kClamp) {
        SkASSERT(!bitmap.drawsNothing());
        SkIRect subset = SkIRect::MakeXYWH(0, 0, 1, bitmap.height());
        if (deviceBounds.left() < 0) {
            SkBitmap left;
            SkAssertResult(bitmap.extractSubset(&left, subset));
            SkMatrix leftMatrix = scale_translate(-deviceBounds.left(), 1, deviceBounds.left(), 0);
            draw_bitmap_with_matrix(&canvas, left, leftMatrix, paintColor);
            if (tileModesY == SkTileMode::kMirror) {
                leftMatrix.postScale(SK_Scalar1, -SK_Scalar1);
                leftMatrix.postTranslate(0, 2 * height);
                draw_bitmap_with_matrix(&canvas, left, leftMatrix, paintColor);
            }
        }
        if (deviceBounds.right() > width) {
            SkBitmap right;
            subset.offset(bitmap.width() - 1, 0);
            SkAssertResult(bitmap.extractSubset(&right, subset));
            SkMatrix rightMatrix = scale_translate(deviceBounds.right() - width, 1, width, 0);
            draw_bitmap_with_matrix(&canvas, right, rightMatrix, paintColor);
            if (tileModesY == SkTileMode::kMirror) {
                rightMatrix.postScale(SK_Scalar1, -SK_Scalar1);
                rightMatrix.postTranslate(0, 2 * height);
                draw_bitmap_with_matrix(&canvas, right, rightMatrix, paintColor);
            }
        }
    }

    if (tileModesY == SkTileMode::kClamp) {
        SkASSERT(!bitmap.drawsNothing());
        SkIRect subset = SkIRect::MakeXYWH(0, 0, bitmap.width(), 1);
        if (deviceBounds.top() < 0) {
            SkBitmap top;
            SkAssertResult(bitmap.extractSubset(&top, subset));
            SkMatrix topMatrix = scale_translate(1, -deviceBounds.top(), 0, deviceBounds.top());
            draw_bitmap_with_matrix(&canvas, top, topMatrix, paintColor);
            if (tileModesX == SkTileMode::kMirror) {
                topMatrix.postScale(-1, 1);
                topMatrix.postTranslate(2 * width, 0);
                draw_bitmap_with_matrix(&canvas, top, topMatrix, paintColor);
            }
        }
        if (deviceBounds.bottom() > height) {
            SkBitmap bottom;
            subset.offset(0, bitmap.height() - 1);
            SkAssertResult(bitmap.extractSubset(&bottom, subset));
            SkMatrix bottomMatrix = scale_translate(1, deviceBounds.bottom() - height, 0, height);
            draw_bitmap_with_matrix(&canvas, bottom, bottomMatrix, paintColor);
            if (tileModesX == SkTileMode::kMirror) {
                bottomMatrix.postScale(-1, 1);
                bottomMatrix.postTranslate(2 * width, 0);
                draw_bitmap_with_matrix(&canvas, bottom, bottomMatrix, paintColor);
            }
        }
    }

    SkRect patternBBox = from_dev_rect(layout.pattern_bbox);
    auto imageShader = patternDevice->content();
    std::unique_ptr<SkPDFDict> resourceDict = patternDevice->makeResourceDict();
    std::unique_ptr<SkPDFDict> dict = SkPDFMakeDict();
    SkPDFUtils::PopulateTilingPatternDict(dict.get(),
                                          patternBBox, layout.tile_x, layout.tile_y,
                                          std::move(resourceDict), finalMatrix);
    return SkPDFStreamOut(std::move(dict), std::move(imageShader), doc);
}

SkPDFIndirectReference make_fallback_shader(SkPDFDocument* doc,
                                            SkShader* shader,
                                            const SkMatrix& canvasTransform,
                                            const SkIRect& surfaceBBox,
                                            SkColor4f paintColor) {
    SkRect shaderRect = SkRect::Make(surfaceBBox);
    if (!SkPDFUtils::InverseTransformBBox(canvasTransform, &shaderRect)) {
        return SkPDFIndirectReference();
    }

    const SkiaRsPdfDevFallbackShaderParams params = skia_rs_pdf_dev_shader_fallback_params(
            surfaceBBox.width(), surfaceBBox.height(), to_dev_rect(shaderRect));

    auto surface = SkSurfaces::Raster(SkImageInfo::MakeN32Premul(params.width, params.height));
    SkASSERT(surface);
    SkCanvas* canvas = surface->getCanvas();
    canvas->clear(SK_ColorTRANSPARENT);

    SkPaint p(paintColor);
    p.setShader(sk_ref_sp(shader));

    canvas->scale(params.scale_x, params.scale_y);
    canvas->translate(-params.translate_x, -params.translate_y);
    canvas->drawPaint(p);

    auto shaderTransform = SkMatrix::Translate(params.translate_x, params.translate_y);
    shaderTransform.preScale(params.inv_scale_x, params.inv_scale_y);

    sk_sp<SkImage> image = surface->makeImageSnapshot();
    SkASSERT(image);
    return make_image_shader(doc,
                             SkMatrix::Concat(canvasTransform, shaderTransform),
                             SkTileMode::kClamp, SkTileMode::kClamp,
                             SkRect::Make(surfaceBBox),
                             image.get(),
                             paintColor);
}

SkColor4f adjust_shader_color(SkShader* shader, SkColor4f paintColor) {
    bool isAlphaOnly = false;
    if (SkImage* img = shader->isAImage(nullptr, (SkTileMode*)nullptr)) {
        isAlphaOnly = img->isAlphaOnly();
    }
    float in[4] = {paintColor.fR, paintColor.fG, paintColor.fB, paintColor.fA};
    float out[4];
    skia_rs_pdf_dev_shader_adjust_color(isAlphaOnly, in, out);
    return SkColor4f{out[0], out[1], out[2], out[3]};
}

}  // namespace

SkPDFIndirectReference SkPDFMakeShader(SkPDFDocument* doc,
                                       SkShader* shader,
                                       const SkMatrix& canvasTransform,
                                       const SkIRect& surfaceBBox,
                                       SkColor4f paintColor) {
    SkASSERT(shader);
    SkASSERT(doc);
    if (as_SB(shader)->asGradient() != SkShaderBase::GradientType::kNone) {
        if (SkPDFIndirectReference gradientShader =
                    SkPDFGradientShader::Make(doc, shader, canvasTransform, surfaceBBox)) {
            return gradientShader;
        }
    }
    if (surfaceBBox.isEmpty()) {
        return SkPDFIndirectReference();
    }

    paintColor = adjust_shader_color(shader, paintColor);
    SkMatrix shaderTransform;
    SkTileMode imageTileModes[2];
    if (SkImage* skimg = shader->isAImage(&shaderTransform, imageTileModes)) {
        SkMatrix finalMatrix = SkMatrix::Concat(canvasTransform, shaderTransform);
        SkPDFImageShaderKey key = {
            finalMatrix,
            surfaceBBox,
            SkBitmapKeyFromImage(skimg),
            {imageTileModes[0], imageTileModes[1]},
            paintColor};
        SkPDFIndirectReference* shaderPtr = doc->fImageShaderMap.find(key);
        if (shaderPtr) {
            return *shaderPtr;
        }
        SkPDFIndirectReference pdfShader =
                make_image_shader(doc,
                                  finalMatrix,
                                  imageTileModes[0],
                                  imageTileModes[1],
                                  SkRect::Make(surfaceBBox),
                                  skimg,
                                  paintColor);
        doc->fImageShaderMap.set(std::move(key), pdfShader);
        return pdfShader;
    }
    return make_fallback_shader(doc, shader, canvasTransform, surfaceBBox, paintColor);
}

// ============================================================================
// 7. SkPDFDevice (src/pdf/SkPDFDevice.cpp)
// ============================================================================

SkPDFDevice::MarkedContentManager::MarkedContentManager(SkPDFDocument* document,
                                                        SkDynamicMemoryWStream* out)
    : fDoc(document)
    , fOut(out)
    , fCurrentlyActiveMark()
    , fCurrentMarksElemId(0)
    , fNextMarksElemId(0)
    , fStructParentsKey()
{}

SkPDFDevice::MarkedContentManager::~MarkedContentManager() {
    SkASSERT(!this->hasActiveMark());
}

void SkPDFDevice::MarkedContentManager::setNextMarksElemId(int nextMarksElemId) {
    fNextMarksElemId = nextMarksElemId;
}

int SkPDFDevice::MarkedContentManager::elemId() const { return fNextMarksElemId; }

void SkPDFDevice::MarkedContentManager::beginMark() {
    if (fNextMarksElemId == fCurrentMarksElemId) {
        return;
    }
    if (fCurrentMarksElemId) {
        write_and_free(fOut, skia_rs_pdf_dev_emit_mark_end());
        fCurrentlyActiveMark = SkPDFStructTree::Mark();
        fCurrentMarksElemId = 0;
    }
    if (fNextMarksElemId) {
        fCurrentlyActiveMark = fDoc->createMarkForElemId(fNextMarksElemId, fStructParentsKey);
        if (fCurrentlyActiveMark) {
            const SkString& st = fCurrentlyActiveMark.structType();
            write_and_free(fOut,
                           skia_rs_pdf_dev_emit_struct_mark_begin(
                                   reinterpret_cast<const uint8_t*>(st.c_str()),
                                   st.size(),
                                   fCurrentlyActiveMark.mcid()));
            fCurrentMarksElemId = fCurrentlyActiveMark.elemId();
        } else if (fDoc->hasCurrentPage()) {
            bool emitted = false;
            SkiaRsPdfDevBytes b =
                    skia_rs_pdf_dev_emit_artifact_mark_begin(fNextMarksElemId, &emitted);
            if (emitted) {
                write_and_free(fOut, b);
                fCurrentMarksElemId = fNextMarksElemId;
            } else {
                skia_rs_pdf_dev_bytes_free(b);
            }
        }
    }
}

bool SkPDFDevice::MarkedContentManager::hasActiveMark() const { return bool(fCurrentlyActiveMark); }

void SkPDFDevice::MarkedContentManager::accumulate(const SkPoint& p) {
    SkASSERT(fCurrentlyActiveMark);
    fCurrentlyActiveMark.accumulate(p);
}

// Exported non-static helpers matching original SkPDFDevice.cpp symbol table.
sk_sp<SkImage> mask_to_greyscale_image(SkMaskBuilder* mask, SkPDFDocument* doc) {
    sk_sp<SkImage> img;
    SkPixmap pm(SkImageInfo::Make(mask->fBounds.width(), mask->fBounds.height(),
                                  kGray_8_SkColorType, kOpaque_SkAlphaType),
                mask->fImage, mask->fRowBytes);
    constexpr int imgQuality = SK_PDF_MASK_QUALITY;
    if constexpr (imgQuality <= 100 && imgQuality >= 0) {
        SkPDF::EncodeJpegCallback encodeJPEG = doc->metadata().jpegEncoder;
        SkPDF::DecodeJpegCallback decodeJPEG = doc->metadata().jpegDecoder;
        if (encodeJPEG && decodeJPEG) {
            SkDynamicMemoryWStream buffer;
            if (encodeJPEG(&buffer, pm, imgQuality)) {
                std::unique_ptr<SkCodec> codec = decodeJPEG(buffer.detachAsData());
                SkASSERT(codec);
                img = SkCodecs::DeferredImage(std::move(codec));
                SkASSERT(img);
                if (img) {
                    SkMaskBuilder::FreeImage(mask->image());
                }
            }
        }
    }
    if (!img) {
        img = SkImages::RasterFromPixmap(
                pm,
                [](const void* p, void*) { SkMaskBuilder::FreeImage(const_cast<void*>(p)); },
                nullptr);
    }
    *mask = SkMaskBuilder();
    return img;
}

sk_sp<SkImage> alpha_image_to_greyscale_image(const SkImage* mask) {
    int w = mask->width(), h = mask->height();
    SkBitmap greyBitmap;
    greyBitmap.allocPixels(SkImageInfo::Make(w, h, kGray_8_SkColorType, kOpaque_SkAlphaType));
    if (!mask->readPixels(nullptr, SkImageInfo::MakeA8(w, h),
                          greyBitmap.getPixels(), greyBitmap.rowBytes(), 0, 0)) {
        return nullptr;
    }
    greyBitmap.setImmutable();
    return greyBitmap.asImage();
}

namespace {

int add_resource(THashSet<SkPDFIndirectReference>& resources, SkPDFIndirectReference ref) {
    resources.add(ref);
    return ref.fValue;
}

void draw_points_fallback(SkCanvas::PointMode mode,
                          SkSpan<const SkPoint> points,
                          const SkPaint& paint,
                          const SkIRect& bounds,
                          SkDevice* device) {
    SkRasterClip rc(bounds);
    skcpu::Draw draw;
    draw.fDst = SkPixmap(SkImageInfo::MakeUnknown(bounds.right(), bounds.bottom()), nullptr, 0);
    draw.fCTM = &device->localToDevice();
    draw.fRC = &rc;
    draw.drawPoints(mode, points, paint, device);
}

void transform_shader(SkPaint* paint, const SkMatrix& ctm) {
    SkASSERT(!ctm.isIdentity());
#if defined(SK_BUILD_FOR_ANDROID_FRAMEWORK)
    SkMatrix lm = SkPDFUtils::GetShaderLocalMatrix(paint->getShader());
    SkMatrix lmInv;
    if (lm.invert(&lmInv)) {
        SkMatrix m = SkMatrix::Concat(SkMatrix::Concat(lmInv, ctm), lm);
        paint->setShader(paint->getShader()->makeWithLocalMatrix(m));
    }
    return;
#endif
    paint->setShader(paint->getShader()->makeWithLocalMatrix(ctm));
}

SkTCopyOnFirstWrite<SkPaint> clean_paint(const SkPaint& srcPaint) {
    SkTCopyOnFirstWrite<SkPaint> paint(srcPaint);
    if (!paint->isSrcOver() &&
        SkBlendFastPath::kSrcOver == CheckFastPath(*paint, false)) {
        paint.writable()->setBlendMode(SkBlendMode::kSrcOver);
    }
    if (paint->getColorFilter()) {
        SkPaintPriv::RemoveColorFilter(paint.writable(), sk_srgb_singleton());
    }
    SkASSERT(!paint->getColorFilter());
    return paint;
}

void set_style(SkTCopyOnFirstWrite<SkPaint>* paint, SkPaint::Style style) {
    if (paint->get()->getStyle() != style) {
        paint->writable()->setStyle(style);
    }
}

bool calculate_inverse_path(const SkRect& bounds, const SkPath& invPath, SkPath* outPath) {
    SkASSERT(invPath.isInverseFillType());
    if (auto result = Op(SkPath::Rect(bounds), invPath, kIntersect_SkPathOp)) {
        *outPath = *result;
        return true;
    }
    return false;
}

}  // namespace

sk_sp<SkDevice> SkPDFDevice::createDevice(const CreateInfo& cinfo, const SkPaint* layerPaint) {
    if ((layerPaint && (layerPaint->getImageFilter() || layerPaint->getColorFilter())) ||
        (cinfo.fInfo.colorSpace() && !cinfo.fInfo.colorSpace()->isSRGB())) {
        return SkBitmapDevice::Create(cinfo.fInfo, SkSurfaceProps());
    }
    return sk_make_sp<SkPDFDevice>(cinfo.fInfo.dimensions(), fDocument);
}

class ScopedContentEntry {
    SK_ONLY_STACK_ALLOCATABLE;

public:
    ScopedContentEntry(SkPDFDevice* device,
                       const SkClipStack* clipStack,
                       const SkMatrix& matrix,
                       const SkPaint& paint,
                       SkScalar textScale = 0)
        : fDevice(device)
        , fBlendMode(SkBlendMode::kSrcOver)
        , fClipStack(clipStack) {
        if (matrix.hasPerspective()) {
            NOT_IMPLEMENTED(!matrix.hasPerspective(), false);
            return;
        }
        fBlendMode = paint.getBlendMode_or(SkBlendMode::kSrcOver);
        fContentStream =
            fDevice->setUpContentEntry(clipStack, matrix, paint, textScale, &fDstFormXObject);
    }
    ScopedContentEntry(SkPDFDevice* dev, const SkPaint& paint, SkScalar textScale = 0)
        : ScopedContentEntry(dev, &dev->cs(), dev->localToDevice(), paint, textScale) {}

    ~ScopedContentEntry() {
        if (fContentStream) {
            SkPath* shape = &fShape;
            if (shape->isEmpty()) {
                shape = nullptr;
            }
            fDevice->finishContentEntry(fClipStack, fBlendMode, fDstFormXObject, shape);
        }
    }

    explicit operator bool() const { return fContentStream != nullptr; }
    SkDynamicMemoryWStream* stream() { return fContentStream; }

    bool needShape() {
        return skia_rs_pdf_dev_scoped_need_shape(static_cast<int32_t>(fBlendMode));
    }

    bool needSource() {
        return skia_rs_pdf_dev_scoped_need_source(static_cast<int32_t>(fBlendMode));
    }

    void setShape(const SkPath& shape) { fShape = shape; }

private:
    SkPDFDevice* fDevice = nullptr;
    SkDynamicMemoryWStream* fContentStream = nullptr;
    SkBlendMode fBlendMode;
    SkPDFIndirectReference fDstFormXObject;
    SkPath fShape;
    const SkClipStack* fClipStack;
};

SkPDFDevice::SkPDFDevice(SkISize pageSize, SkPDFDocument* doc, const SkMatrix& transform)
        : SkClipStackDevice(SkImageInfo::MakeUnknown(pageSize.width(), pageSize.height()),
                            SkSurfaceProps(SkSurfaceProps::kPreservesTransparentDraws_Flag,
                                           kUnknown_SkPixelGeometry))
        , fInitialTransform(transform)
        , fMarkManager(doc, &fContent)
        , fDocument(doc) {
    SkASSERT(!pageSize.isEmpty());
}

sk_sp<SkPDFDevice> SkPDFDevice::makeCongruentDevice() {
    return sk_make_sp<SkPDFDevice>(this->size(), fDocument);
}

SkPDFDevice::~SkPDFDevice() = default;

void SkPDFDevice::reset() {
    fGraphicStateResources.reset();
    fXObjectResources.reset();
    fShaderResources.reset();
    fFontResources.reset();
    fMarkManager.reset();
    fContent.reset();
    fActiveStackState = SkPDFGraphicStackState();
}

void SkPDFDevice::drawAnnotation(const SkRect& rect, const char key[], SkData* value) {
    if (!value || !fDocument->hasCurrentPage()) {
        return;
    }
    SkMatrix pageXform = this->deviceToGlobal().asM33();
    pageXform.postConcat(fDocument->currentPageTransform());
    if (rect.isEmpty()) {
        if (!strcmp(key, SkPDFGetElemIdKey())) {
            int elemId;
            if (value->size() != sizeof(elemId)) {
                return;
            }
            memcpy(&elemId, value->data(), sizeof(elemId));
            fMarkManager.setNextMarksElemId(elemId);
            return;
        }
        if (!strcmp(SkAnnotationKeys::Define_Named_Dest_Key(), key)) {
            SkPoint p = this->localToDevice().mapPoint({rect.x(), rect.y()});
            p = pageXform.mapPoint(p);
            auto pg = fDocument->currentPage();
            fDocument->fNamedDestinations.push_back(SkPDFNamedDestination{sk_ref_sp(value), p, pg});
        }
        return;
    }
    SkPath path = SkPath::Rect(rect).makeTransform(this->localToDevice());
    SkPath clip = SkClipStack_AsPath(this->cs());
    if (auto result = Op(clip, path, kIntersect_SkPathOp)) {
        path = *result;
    }
    SkRect transformedRect = pageXform.mapRect(path.getBounds());
    if (transformedRect.isEmpty()) {
        return;
    }

    SkPDFLink::Type linkType = SkPDFLink::Type::kNone;
    if (!strcmp(SkAnnotationKeys::URL_Key(), key)) {
        linkType = SkPDFLink::Type::kUrl;
    } else if (!strcmp(SkAnnotationKeys::Link_Named_Dest_Key(), key)) {
        linkType = SkPDFLink::Type::kNamedDestination;
    }

    if (linkType != SkPDFLink::Type::kNone) {
        std::unique_ptr<SkPDFLink> link = std::make_unique<SkPDFLink>(
                linkType, value, transformedRect, fMarkManager.elemId());
        fDocument->fCurrentPageLinks.push_back(std::move(link));
    }
}

void SkPDFDevice::drawPaint(const SkPaint& srcPaint) {
    if (this->hasEmptyClip()) {
        return;
    }
    SkRect bbox = this->cs().bounds(this->bounds());
    bbox.roundOut(&bbox);
    SkPaint newPaint = srcPaint;
    newPaint.setStyle(SkPaint::kFill_Style);
    if (newPaint.getShader()) {
        newPaint.setShader(newPaint.getShader()->makeWithLocalMatrix(this->localToDevice()));
    }
    this->internalDrawPath(this->cs(), SkMatrix::I(), SkPath::Rect(bbox), newPaint);
}

void SkPDFDevice::drawPoints(SkCanvas::PointMode mode,
                             SkSpan<const SkPoint> points,
                             const SkPaint& srcPaint) {
    if (this->hasEmptyClip()) {
        return;
    }
    if (points.size() == 0) {
        return;
    }
    SkTCopyOnFirstWrite<SkPaint> paint(clean_paint(srcPaint));

    if (SkCanvas::kPoints_PointMode != mode) {
        set_style(&paint, SkPaint::kStroke_Style);
    }

    if (paint->getPathEffect() || this->localToDevice().hasPerspective()) {
        draw_points_fallback(mode, points, *paint, this->devClipBounds(), this);
        return;
    }

    if (mode == SkCanvas::kPoints_PointMode && paint->getStrokeCap() != SkPaint::kRound_Cap) {
        if (paint->getStrokeWidth()) {
            set_style(&paint, SkPaint::kFill_Style);
            SkScalar strokeWidth = paint->getStrokeWidth();
            float halfStroke = strokeWidth / 2.f;
            for (auto&& pt : points) {
                SkRect r = SkRect::MakeXYWH(pt.fX, pt.fY, 0, 0);
                r.inset(-halfStroke, -halfStroke);
                this->drawRect(r, *paint);
            }
            return;
        } else {
            if (paint->getStrokeCap() != SkPaint::kRound_Cap) {
                paint.writable()->setStrokeCap(SkPaint::kRound_Cap);
            }
        }
    }

    ScopedContentEntry content(this, *paint);
    if (!content) {
        return;
    }
    SkDynamicMemoryWStream* contentStream = content.stream();
    fMarkManager.beginMark();
    if (fMarkManager.hasActiveMark()) {
        SkMatrix pageXform = this->deviceToGlobal().asM33();
        pageXform.postConcat(fDocument->currentPageTransform());
        pageXform.preConcat(this->localToDevice());

        for (auto&& userPoint : points) {
            fMarkManager.accumulate(pageXform.mapPoint(userPoint));
        }
    }
    static_assert(sizeof(SkPoint) == 2 * sizeof(float), "SkPoint layout");
    write_and_free(contentStream,
                   skia_rs_pdf_dev_emit_points(
                           static_cast<int32_t>(mode),
                           reinterpret_cast<const float (*)[2]>(points.data()),
                           points.size()));
}

void SkPDFDevice::drawRect(const SkRect& rect, const SkPaint& paint) {
    SkRect r = rect;
    r.sort();
    this->internalDrawPath(this->cs(), this->localToDevice(), SkPath::Rect(r), paint);
}

void SkPDFDevice::drawRRect(const SkRRect& rrect, const SkPaint& paint) {
    this->internalDrawPath(this->cs(), this->localToDevice(), SkPath::RRect(rrect), paint);
}

void SkPDFDevice::drawOval(const SkRect& oval, const SkPaint& paint) {
    this->internalDrawPath(this->cs(), this->localToDevice(), SkPath::Oval(oval), paint);
}

void SkPDFDevice::drawPath(const SkPath& path, const SkPaint& paint) {
    this->internalDrawPath(this->cs(), this->localToDevice(), path, paint);
}

void SkPDFDevice::internalDrawPathWithFilter(const SkClipStack& clipStack,
                                             const SkMatrix& ctm,
                                             const SkPath& origPath,
                                             const SkPaint& origPaint) {
    SkASSERT(origPaint.getMaskFilter());
    SkPathBuilder builder;
    SkTCopyOnFirstWrite<SkPaint> paint(origPaint);

    SkStrokeRec::InitStyle initStyle = skpathutils::FillPathWithPaint(origPath, *paint, &builder)
                                     ? SkStrokeRec::kFill_InitStyle
                                     : SkStrokeRec::kHairline_InitStyle;
    builder.transform(ctm);
    const auto pathRaw = SkPathPriv::Raw(builder, SkResolveConvexity::kYes);
    if (!pathRaw) {
        return;
    }

    SkIRect bounds = clipStack.bounds(this->bounds()).roundOut();
    SkMaskBuilder sourceMask;
    if (!skcpu::DrawToMask(*pathRaw,
                           bounds,
                           paint->getMaskFilter(),
                           &SkMatrix::I(),
                           &sourceMask,
                           SkMaskBuilder::kComputeBoundsAndRenderImage_CreateMode,
                           initStyle)) {
        return;
    }
    SkAutoMaskFreeImage srcAutoMaskFreeImage(sourceMask.image());
    SkMaskBuilder dstMask;
    SkIPoint margin;
    if (!as_MFB(paint->getMaskFilter())->filterMask(&dstMask, sourceMask, ctm, &margin)) {
        return;
    }
    SkIRect dstMaskBounds = dstMask.fBounds;
    sk_sp<SkImage> mask = mask_to_greyscale_image(&dstMask, fDocument);
    sk_sp<SkPDFDevice> maskDevice = this->makeCongruentDevice();
    {
        SkCanvas canvas(maskDevice);
        canvas.drawImage(mask, dstMaskBounds.x(), dstMaskBounds.y());
    }
    if (!ctm.isIdentity() && paint->getShader()) {
        transform_shader(paint.writable(), ctm);
    }
    ScopedContentEntry content(this, &clipStack, SkMatrix::I(), *paint);
    if (!content) {
        return;
    }
    this->setGraphicState(SkPDFGraphicState::GetSMaskGraphicState(
            maskDevice->makeFormXObjectFromDevice(dstMaskBounds, true), false,
            SkPDFGraphicState::kLuminosity_SMaskMode, fDocument), content.stream());
    SkPDFUtils::AppendRectangle(SkRect::Make(dstMaskBounds), content.stream());
    SkPDFUtils::PaintPath(SkPaint::kFill_Style, pathRaw->fillType(), content.stream());
    this->clearMaskOnGraphicState(content.stream());
}

void SkPDFDevice::setGraphicState(SkPDFIndirectReference gs, SkDynamicMemoryWStream* content) {
    SkPDFUtils::ApplyGraphicState(add_resource(fGraphicStateResources, gs), content);
}

void SkPDFDevice::clearMaskOnGraphicState(SkDynamicMemoryWStream* contentStream) {
    SkPDFIndirectReference& noSMaskGS = fDocument->fNoSmaskGraphicState;
    if (!noSMaskGS) {
        SkPDFDict tmp("ExtGState");
        tmp.insertName("SMask", "None");
        noSMaskGS = fDocument->emit(tmp);
    }
    this->setGraphicState(noSMaskGS, contentStream);
}

void SkPDFDevice::internalDrawPath(const SkClipStack& clipStack,
                                   const SkMatrix& ctm,
                                   const SkPath& origPath,
                                   const SkPaint& srcPaint) {
    if (clipStack.isEmpty(this->bounds())) {
        return;
    }
    SkTCopyOnFirstWrite<SkPaint> paint(clean_paint(srcPaint));
    SkPath modifiedPath = origPath;

    if (paint->getMaskFilter()) {
        this->internalDrawPathWithFilter(clipStack, ctm, origPath, *paint);
        return;
    }

    SkMatrix matrix = ctm;

    if (paint->getPathEffect()) {
        if (clipStack.isEmpty(this->bounds())) {
            return;
        }
        SkPathBuilder builder;
        if (skpathutils::FillPathWithPaint(modifiedPath, *paint, &builder)) {
            set_style(&paint, SkPaint::kFill_Style);
        } else {
            set_style(&paint, SkPaint::kStroke_Style);
            if (paint->getStrokeWidth() != 0) {
                paint.writable()->setStrokeWidth(0);
            }
        }
        modifiedPath = builder.detach();
        paint.writable()->setPathEffect(nullptr);
    }

    if (this->handleInversePath(modifiedPath, *paint)) {
        return;
    }
    if (matrix.getType() & SkMatrix::kPerspective_Mask) {
        modifiedPath = modifiedPath.makeTransform(matrix);
        if (paint->getShader()) {
            transform_shader(paint.writable(), matrix);
        }
        matrix = SkMatrix::I();
    }

    ScopedContentEntry content(this, &clipStack, matrix, *paint);
    if (!content) {
        return;
    }
    fMarkManager.beginMark();
    if (fMarkManager.hasActiveMark()) {
        SkMatrix pageXform = this->deviceToGlobal().asM33();
        pageXform.postConcat(fDocument->currentPageTransform());
        pageXform.preConcat(matrix);

        SkRect pathBounds = modifiedPath.computeTightBounds();
        pageXform.mapRect(&pathBounds);
        fMarkManager.accumulate({pathBounds.fLeft, pathBounds.fBottom});
    }
    SkScalar tolerance = skia_rs_pdf_dev_path_tolerance(matrix.mapRadius(1.0f));
    bool discardEmptyVerbs =
            paint->getStyle() == SkPaint::kFill_Style ||
            (paint->getStrokeCap() != SkPaint::kRound_Cap &&
             paint->getStrokeCap() != SkPaint::kSquare_Cap);
    bool discardEmptyArea = paint->getStyle() == SkPaint::kFill_Style;
    using SkPDFUtils::EmptyPath, SkPDFUtils::EmptyVerb, SkPDFUtils::EmptyArea;
    if (SkPDFUtils::EmitPath(modifiedPath, EmptyPath::Discard,
                             discardEmptyVerbs ? EmptyVerb::Discard : EmptyVerb::Preserve,
                             discardEmptyArea ? EmptyArea::Discard : EmptyArea::Preserve,
                             content.stream(), tolerance)) {
        SkPDFUtils::PaintPath(paint->getStyle(), modifiedPath.getFillType(), content.stream());
    }
}

void SkPDFDevice::drawImageRect(const SkImage* image,
                                const SkRect* src,
                                const SkRect& dst,
                                const SkSamplingOptions& sampling,
                                const SkPaint& paint,
                                SkCanvas::SrcRectConstraint) {
    SkASSERT(image);
    this->internalDrawImageRect(SkKeyedImage(sk_ref_sp(const_cast<SkImage*>(image))),
                                src, dst, sampling, paint, this->localToDevice());
}

void SkPDFDevice::drawSprite(const SkBitmap& bm, int x, int y, const SkPaint& paint) {
    SkASSERT(!bm.drawsNothing());
    auto r = SkRect::MakeXYWH(x, y, bm.width(), bm.height());
    this->internalDrawImageRect(SkKeyedImage(bm), nullptr, r, SkSamplingOptions(), paint,
                                SkMatrix::I());
}

namespace {

class RustGlyphPositioner {
    SK_ONLY_STACK_ALLOCATABLE;

public:
    RustGlyphPositioner(SkDynamicMemoryWStream* content, SkScalar textSkewX, SkPoint origin)
        : fContent(content)
        , fHandle(skia_rs_pdf_dev_glyph_positioner_new(textSkewX, origin.x(), origin.y())) {}

    ~RustGlyphPositioner() {
        this->flush();
        skia_rs_pdf_dev_glyph_positioner_free(fHandle);
    }

    void flush() {
        write_and_free(fContent, skia_rs_pdf_dev_glyph_positioner_flush(fHandle));
    }

    void setFont(SkPDFFont* pdfFont) {
        bool convertedToType3 = pdfFont->getType() == SkAdvancedTypefaceMetrics::kOther_Font;
        write_and_free(fContent,
                       skia_rs_pdf_dev_glyph_positioner_set_font(
                               fHandle,
                               pdfFont->multiByteGlyphs(),
                               convertedToType3,
                               pdfFont->strike().fPath.fUnitsPerEM));
    }

    void writeGlyph(SkGlyphID glyph, SkScalar advanceWidth, SkPoint xy) {
        write_and_free(fContent,
                       skia_rs_pdf_dev_glyph_positioner_write_glyph(
                               fHandle, glyph, advanceWidth, xy.x(), xy.y()));
    }

private:
    SkDynamicMemoryWStream* fContent;
    SkiaRsPdfDevGlyphPositioner* fHandle;
};

SkRect get_glyph_bounds_device_space(const SkGlyph* glyph,
                                     SkScalar xScale, SkScalar yScale,
                                     SkPoint xy, const SkMatrix& ctm) {
    SkRect glyphBounds = SkMatrix::Scale(xScale, yScale).mapRect(glyph->rect());
    glyphBounds.offset(xy);
    ctm.mapRect(&glyphBounds);
    return glyphBounds;
}

}  // namespace

void SkPDFDevice::drawGlyphRunAsPath(
        const sktext::GlyphRun& glyphRun, SkPoint offset, const SkPaint& runPaint) {
    const SkFont& font = glyphRun.font();

    struct Rec {
        SK_ONLY_STACK_ALLOCATABLE;
        SkPathBuilder fBuilder;
        SkPoint fOffset;
        const SkPoint* fPos;
    } rec = {{}, offset, glyphRun.positions().data()};

    font.getPaths(glyphRun.glyphsIDs(),
                  [](const SkPath* path, const SkMatrix& mx, void* ctx) {
                      Rec* rec = reinterpret_cast<Rec*>(ctx);
                      if (path) {
                          SkMatrix total = mx;
                          total.postTranslate(rec->fPos->fX + rec->fOffset.fX,
                                              rec->fPos->fY + rec->fOffset.fY);
                          rec->fBuilder.addPath(*path, total);
                      }
                      rec->fPos += 1;
                  }, &rec);
    this->internalDrawPath(this->cs(), this->localToDevice(),
                           rec.fBuilder.detach(), runPaint);

    SkFont transparentFont = glyphRun.font();
    transparentFont.setEmbolden(false);
    sktext::GlyphRun tmpGlyphRun(glyphRun, transparentFont);

    SkPaint transparent;
    transparent.setColor(SK_ColorTRANSPARENT);

    if (this->localToDevice().hasPerspective()) {
        SkAutoDeviceTransformRestore adr(this, SkM44());
        this->internalDrawGlyphRun(tmpGlyphRun, offset, transparent);
    } else {
        this->internalDrawGlyphRun(tmpGlyphRun, offset, transparent);
    }
}

void SkPDFDevice::internalDrawGlyphRun(
        const sktext::GlyphRun& glyphRun, SkPoint offset, const SkPaint& runPaint) {
    const SkGlyphID* glyphIDs = glyphRun.glyphsIDs().data();
    uint32_t glyphCount = SkToU32(glyphRun.glyphsIDs().size());
    const SkFont& glyphRunFont = glyphRun.font();

    if (!glyphCount || !glyphIDs || glyphRunFont.getSize() <= 0 || this->hasEmptyClip()) {
        return;
    }

    if (this->localToDevice().hasPerspective() || runPaint.getMaskFilter()) {
        this->drawGlyphRunAsPath(glyphRun, offset, runPaint);
        return;
    }

    sk_sp<SkPDFStrike> pdfStrike = SkPDFStrike::Make(fDocument, glyphRunFont, runPaint);
    if (!pdfStrike) {
        return;
    }
    const SkTypeface& typeface = pdfStrike->fPath.fStrikeSpec.typeface();

    const SkAdvancedTypefaceMetrics* metrics = SkPDFFont::GetMetrics(typeface, fDocument);
    if (!metrics) {
        return;
    }

    const std::vector<SkUnichar>& glyphToUnicode = SkPDFFont::GetUnicodeMap(typeface, fDocument);
    THashMap<SkGlyphID, SkString>& glyphToUnicodeEx = SkPDFFont::GetUnicodeMapEx(typeface, fDocument);

    SkAdvancedTypefaceMetrics::FontType initialFontType = SkPDFFont::FontType(*pdfStrike, *metrics);

    SkClusterator clusterator(glyphRun);

    SkScalar textSize = glyphRunFont.getSize();
    SkScalar advanceScale = textSize * glyphRunFont.getScaleX() / pdfStrike->fPath.fUnitsPerEM;

    SkScalar textScaleY = textSize / pdfStrike->fPath.fUnitsPerEM;
    SkScalar textScaleX = advanceScale + glyphRunFont.getSkewX() * textScaleY;

    SkRect clipStackBounds = this->cs().bounds(this->bounds());

    SkPaint fillPaint(runPaint);
    if (fillPaint.getStrokeWidth() > 0) {
        fillPaint.setStroke(false);
    }
    fillPaint.setPathEffect(nullptr);
    fillPaint.setMaskFilter(nullptr);
    SkTCopyOnFirstWrite<SkPaint> paint(clean_paint(fillPaint));
    ScopedContentEntry content(this, *paint, glyphRunFont.getScaleX());
    if (!content) {
        return;
    }
    SkDynamicMemoryWStream* out = content.stream();

    SkMatrix pageXform = this->deviceToGlobal().asM33();
    pageXform.postConcat(fDocument->currentPageTransform());

    fMarkManager.beginMark();
    if (!glyphRun.text().empty()) {
        fDocument->addStructElemTitle(fMarkManager.elemId(), glyphRun.text());
    }

    out->writeText("BT\n");
    SK_AT_SCOPE_EXIT(out->writeText("ET\n"));

    const int numGlyphs = typeface.countGlyphs();

    if (clusterator.reversedChars()) {
        out->writeText("/ReversedChars BMC\n");
    }
    SK_AT_SCOPE_EXIT(if (clusterator.reversedChars()) { out->writeText("EMC\n"); });
    RustGlyphPositioner glyphPositioner(out, glyphRunFont.getSkewX(), offset);
    SkPDFFont* font = nullptr;

    SkBulkGlyphMetricsAndPaths paths{pdfStrike->fPath.fStrikeSpec};
    auto glyphs = paths.glyphs(glyphRun.glyphsIDs());

    while (SkClusterator::Cluster c = clusterator.next()) {
        int glyphIndex = c.fGlyphIndex;
        int glyphLimit = glyphIndex + c.fGlyphCount;

        bool actualText = false;
        SK_AT_SCOPE_EXIT(if (actualText) {
                             glyphPositioner.flush();
                             out->writeText("EMC\n");
                         });
        if (c.fUtf8Text) {
            bool toUnicode = false;
            const char* textPtr = c.fUtf8Text;
            const char* textEnd = c.fUtf8Text + c.fTextByteLength;
            SkUnichar clusterUnichar = SkUTF::NextUTF8(&textPtr, textEnd);
            if (clusterUnichar >= 0 && c.fGlyphCount == 1) {
                SkGlyphID gid = glyphIDs[glyphIndex];
                SkUnichar fontUnichar = gid < glyphToUnicode.size() ? glyphToUnicode[gid] : 0;

                toUnicode = textPtr == textEnd && clusterUnichar == fontUnichar;

                if (!toUnicode && fontUnichar <= 0 && c.fTextByteLength < 256) {
                    SkString* unicodes = glyphToUnicodeEx.find(gid);
                    if (!unicodes) {
                        glyphToUnicodeEx.set(gid, SkString(c.fUtf8Text, c.fTextByteLength));
                        toUnicode = true;
                    } else if (unicodes->equals(c.fUtf8Text, c.fTextByteLength)) {
                        toUnicode = true;
                    }
                }
            }
            if (!toUnicode) {
                glyphPositioner.flush();
                write_and_free(out,
                               skia_rs_pdf_dev_emit_actual_text_begin(
                                       reinterpret_cast<const uint8_t*>(c.fUtf8Text),
                                       c.fTextByteLength));
                actualText = true;
            }
        }
        for (; glyphIndex < glyphLimit; ++glyphIndex) {
            SkGlyphID gid = glyphIDs[glyphIndex];
            if (numGlyphs <= gid) {
                continue;
            }
            SkPoint xy = glyphRun.positions()[glyphIndex];
            SkRect glyphBounds = get_glyph_bounds_device_space(
                    glyphs[glyphIndex], textScaleX, textScaleY,
                    xy + offset, this->localToDevice());
            if (glyphBounds.isEmpty()) {
                if (!skia_rs_pdf_dev_rect_contains_point(
                        clipStackBounds.left(), clipStackBounds.top(),
                        clipStackBounds.right(), clipStackBounds.bottom(),
                        glyphBounds.x(), glyphBounds.y())) {
                    continue;
                }
            } else {
                if (!clipStackBounds.intersects(glyphBounds)) {
                    continue;
                }
            }
            const SkGlyph* glyph = glyphs[glyphIndex];
            bool needNew = skia_rs_pdf_dev_needs_new_font(
                    font != nullptr,
                    font ? font->hasGlyph(glyph->getGlyphID()) : false,
                    initialFontType == SkAdvancedTypefaceMetrics::kOther_Font,
                    glyph->isEmpty(),
                    glyph->path() && !glyph->pathIsModified(),
                    font ? (font->getType() == SkAdvancedTypefaceMetrics::kOther_Font) : false);
            if (needNew) {
                font = pdfStrike->getFontResource(glyph);
                SkASSERT(font);
                glyphPositioner.setFont(font);
                write_and_free(out,
                               skia_rs_pdf_dev_emit_font_select(
                                       add_resource(fFontResources, font->indirectReference()),
                                       textSize));
            }
            font->noteGlyphUsage(gid);
            SkGlyphID encodedGlyph = font->glyphToPDFFontEncoding(gid);
            SkScalar advance = advanceScale * glyph->advanceX();
            if (fMarkManager.hasActiveMark()) {
                SkRect pageGlyphBounds = pageXform.mapRect(glyphBounds);
                fMarkManager.accumulate({pageGlyphBounds.fLeft, pageGlyphBounds.fBottom});
            }
            glyphPositioner.writeGlyph(encodedGlyph, advance, xy);
        }
    }
}

void SkPDFDevice::onDrawGlyphRunList(SkCanvas*,
                                     const sktext::GlyphRunList& glyphRunList,
                                     const SkPaint& paint) {
    SkASSERT(!glyphRunList.hasRSXForm());
    for (const sktext::GlyphRun& glyphRun : glyphRunList) {
        this->internalDrawGlyphRun(glyphRun, glyphRunList.origin(), paint);
    }
}

void SkPDFDevice::drawVertices(const SkVertices*, sk_sp<SkBlender>, const SkPaint&, bool) {
    if (this->hasEmptyClip()) {
        return;
    }
}

void SkPDFDevice::drawMesh(const SkMesh&, sk_sp<SkBlender>, const SkPaint&) {
    if (this->hasEmptyClip()) {
        return;
    }
}

void SkPDFDevice::drawFormXObject(SkPDFIndirectReference xObject,
                                  SkDynamicMemoryWStream* content,
                                  SkPath* shape) {
    fMarkManager.beginMark();
    if (fMarkManager.hasActiveMark() && shape) {
        SkMatrix pageXform = this->deviceToGlobal().asM33();
        pageXform.postConcat(fDocument->currentPageTransform());
        SkRect shapeBounds = shape->computeTightBounds();
        pageXform.mapRect(&shapeBounds);
        fMarkManager.accumulate({shapeBounds.fLeft, shapeBounds.fBottom});
    }

    SkASSERT(xObject);
    write_and_free(content,
                   skia_rs_pdf_dev_emit_draw_xobject(add_resource(fXObjectResources, xObject)));
}

sk_sp<SkSurface> SkPDFDevice::makeSurface(const SkImageInfo& info, const SkSurfaceProps& props) {
    return SkSurfaces::Raster(info, &props);
}

static std::vector<SkPDFIndirectReference> sort_refs(const THashSet<SkPDFIndirectReference>& src) {
    std::vector<SkPDFIndirectReference> dst;
    dst.reserve(src.count());
    for (SkPDFIndirectReference ref : src) {
        dst.push_back(ref);
    }
    std::sort(dst.begin(), dst.end(),
              [](SkPDFIndirectReference a, SkPDFIndirectReference b) { return a.fValue < b.fValue; });
    return dst;
}

std::unique_ptr<SkPDFDict> SkPDFDevice::makeResourceDict() {
    return SkPDFMakeResourceDict(sort_refs(fGraphicStateResources),
                                 sort_refs(fShaderResources),
                                 sort_refs(fXObjectResources),
                                 sort_refs(fFontResources));
}

std::unique_ptr<SkStreamAsset> SkPDFDevice::content() {
    if (fActiveStackState.fContentStream) {
        fActiveStackState.drainStack();
        fActiveStackState = SkPDFGraphicStackState();
    }
    if (fContent.bytesWritten() == 0) {
        return std::make_unique<SkMemoryStream>();
    }

    int elemId = fMarkManager.elemId();
    fMarkManager.setNextMarksElemId(0);
    fMarkManager.beginMark();

    SkDynamicMemoryWStream buffer;
    if (fInitialTransform.getType() != SkMatrix::kIdentity_Mask) {
        SkPDFUtils::AppendTransform(fInitialTransform, &buffer);
    }
    if (fNeedsExtraSave) {
        buffer.writeText("q\n");
    }
    fContent.writeToAndReset(&buffer);
    if (fNeedsExtraSave) {
        buffer.writeText("Q\n");
    }
    fNeedsExtraSave = false;

    fMarkManager.setNextMarksElemId(elemId);

    return std::unique_ptr<SkStreamAsset>(buffer.detachAsStream());
}

bool SkPDFDevice::handleInversePath(const SkPath& origPath, const SkPaint& srcPaint) {
    SkASSERT(!srcPaint.getPathEffect());

    if (!origPath.isInverseFillType()) {
        return false;
    }

    if (this->hasEmptyClip()) {
        return false;
    }

    SkTCopyOnFirstWrite<SkPaint> paint(srcPaint);
    SkPath modifiedPath = origPath;

    if (SkPaint::kStroke_Style == paint->getStyle() ||
        SkPaint::kStrokeAndFill_Style == paint->getStyle()) {
        SkPathBuilder builder;
        bool doFillPath = skpathutils::FillPathWithPaint(origPath, *paint, &builder);
        modifiedPath = builder.detach();

        if (doFillPath) {
            SkPaint* modifiedPaint = paint.writable();
            modifiedPaint->setStyle(SkPaint::kFill_Style);
            modifiedPaint->setStrokeWidth(0);
        } else {
            modifiedPath.toggleInverseFillType();
            this->internalDrawPath(this->cs(), this->localToDevice(), modifiedPath, *paint);
            return true;
        }
    }

    SkRect bounds = this->cs().bounds(this->bounds());
    modifiedPath = modifiedPath.makeTransform(this->localToDevice());
    if (!calculate_inverse_path(bounds, modifiedPath, &modifiedPath)) {
        return false;
    }
    if (paint->getShader()) {
        paint.writable()->setShader(paint->getShader()->makeWithLocalMatrix(this->localToDevice()));
    }
    this->internalDrawPath(this->cs(), SkMatrix::I(), modifiedPath, *paint);
    return true;
}

SkPDFIndirectReference SkPDFDevice::makeFormXObjectFromDevice(SkIRect bounds, bool alpha) {
    SkMatrix inverseTransform = SkMatrix::I();
    if (auto inv = fInitialTransform.invert()) {
        inverseTransform = *inv;
    } else {
        SkDEBUGFAIL("Layer initial transform should be invertible.");
    }
    const char* colorSpace = alpha ? "DeviceGray" : nullptr;

    SkPDFIndirectReference xobject =
            SkPDFMakeFormXObject(fDocument, this->content(),
                                 fMarkManager.structParentsKey(),
                                 SkPDFMakeArray(bounds.left(), bounds.top(),
                                                bounds.right(), bounds.bottom()),
                                 this->makeResourceDict(), inverseTransform, colorSpace);
    this->reset();
    return xobject;
}

SkPDFIndirectReference SkPDFDevice::makeFormXObjectFromDevice(bool alpha) {
    return this->makeFormXObjectFromDevice(SkIRect{0, 0, this->width(), this->height()}, alpha);
}

void SkPDFDevice::drawFormXObjectWithMask(SkPDFIndirectReference xObject,
                                          SkPDFIndirectReference sMask,
                                          SkBlendMode mode,
                                          bool invertClip) {
    SkASSERT(sMask);
    SkPaint paint;
    paint.setBlendMode(mode);
    ScopedContentEntry content(this, nullptr, SkMatrix::I(), paint);
    if (!content) {
        return;
    }
    this->setGraphicState(SkPDFGraphicState::GetSMaskGraphicState(
            sMask, invertClip, SkPDFGraphicState::kAlpha_SMaskMode,
            fDocument), content.stream());
    this->drawFormXObject(xObject, content.stream(), nullptr);
    this->clearMaskOnGraphicState(content.stream());
}

namespace {

void populate_graphic_state_entry_from_paint(
        SkPDFDocument* doc,
        const SkMatrix& matrix,
        const SkClipStack* clipStack,
        SkIRect deviceBounds,
        const SkPaint& paint,
        const SkMatrix& initialTransform,
        SkScalar textScale,
        SkPDFGraphicStackState::Entry* entry,
        THashSet<SkPDFIndirectReference>* shaderResources,
        THashSet<SkPDFIndirectReference>* graphicStateResources) {
    NOT_IMPLEMENTED(paint.getPathEffect() != nullptr, false);
    NOT_IMPLEMENTED(paint.getMaskFilter() != nullptr, false);
    NOT_IMPLEMENTED(paint.getColorFilter() != nullptr, false);

    entry->fMatrix = matrix;
    entry->fClipStackGenID = clipStack ? clipStack->getTopmostGenID()
                                       : SkClipStack::kWideOpenGenID;
    SkColor4f color = paint.getColor4f();
    entry->fColor = {color.fR, color.fG, color.fB, 1};
    entry->fShaderIndex = -1;

    SkShader* shader = paint.getShader();
    if (shader) {
        if (as_SB(shader)->type() == SkShaderBase::ShaderType::kColor) {
            auto colorShader = static_cast<SkColorShader*>(shader);
            color = colorShader->color();
            color.fA *= paint.getAlphaf();
            entry->fColor = colorShader->color().makeOpaque();
        } else {
            SkMatrix transform = matrix;
            transform.postConcat(initialTransform);

            SkRect clipStackBounds = clipStack ? clipStack->bounds(deviceBounds)
                                               : SkRect::Make(deviceBounds);

            initialTransform.mapRect(&clipStackBounds);
            SkIRect bounds;
            clipStackBounds.roundOut(&bounds);

            auto c = paint.getColor4f();
            SkPDFIndirectReference pdfShader = SkPDFMakeShader(doc, shader, transform, bounds,
                                                               {c.fR, c.fG, c.fB, 1.0f});

            if (pdfShader) {
                entry->fShaderIndex = add_resource(*shaderResources, pdfShader);
            }
        }
    }

    SkPDFIndirectReference newGraphicState;
    if (color == paint.getColor4f()) {
        newGraphicState = SkPDFGraphicState::GetGraphicStateForPaint(doc, paint);
    } else {
        SkPaint newPaint = paint;
        newPaint.setColor4f(color, nullptr);
        newGraphicState = SkPDFGraphicState::GetGraphicStateForPaint(doc, newPaint);
    }
    entry->fGraphicStateIndex = add_resource(*graphicStateResources, newGraphicState);
    entry->fTextScaleX = textScale;
}

}  // namespace

SkDynamicMemoryWStream* SkPDFDevice::setUpContentEntry(const SkClipStack* clipStack,
                                                       const SkMatrix& matrix,
                                                       const SkPaint& paint,
                                                       SkScalar textScale,
                                                       SkPDFIndirectReference* dst) {
    SkASSERT(!*dst);
    SkBlendMode blendMode = paint.getBlendMode_or(SkBlendMode::kSrcOver);

    if (blendMode == SkBlendMode::kDst) {
        return nullptr;
    }

    const bool isRegular =
            skia_rs_pdf_dev_treat_as_regular_blend_mode(static_cast<int32_t>(blendMode));

    if (!isRegular && blendMode != SkBlendMode::kDstOver) {
        if (!isContentEmpty()) {
            *dst = this->makeFormXObjectFromDevice();
            SkASSERT(isContentEmpty());
        } else if (blendMode != SkBlendMode::kSrc &&
                   blendMode != SkBlendMode::kSrcOut) {
            return nullptr;
        }
    }

    if (isRegular) {
        if (!fActiveStackState.fContentStream) {
            if (fContent.bytesWritten() != 0) {
                fContent.writeText("Q\nq\n");
                fNeedsExtraSave = true;
            }
            fActiveStackState = SkPDFGraphicStackState(&fContent);
        } else {
            SkASSERT(fActiveStackState.fContentStream == &fContent);
        }
    } else {
        fActiveStackState.drainStack();
        fActiveStackState = SkPDFGraphicStackState(&fContentBuffer);
    }
    SkASSERT(fActiveStackState.fContentStream);
    SkPDFGraphicStackState::Entry entry;
    populate_graphic_state_entry_from_paint(
            fDocument,
            matrix,
            clipStack,
            this->bounds(),
            paint,
            fInitialTransform,
            textScale,
            &entry,
            &fShaderResources,
            &fGraphicStateResources);
    fActiveStackState.updateClip(clipStack, this->bounds());
    fActiveStackState.updateMatrix(entry.fMatrix);
    fActiveStackState.updateDrawingState(entry);

    return fActiveStackState.fContentStream;
}

void SkPDFDevice::finishContentEntry(const SkClipStack* clipStack,
                                     SkBlendMode blendMode,
                                     SkPDFIndirectReference dst,
                                     SkPath* shape) {
    SkASSERT(blendMode != SkBlendMode::kDst);
    if (skia_rs_pdf_dev_treat_as_regular_blend_mode(static_cast<int32_t>(blendMode))) {
        SkASSERT(!dst);
        return;
    }

    SkASSERT(fActiveStackState.fContentStream);

    fActiveStackState.drainStack();
    fActiveStackState = SkPDFGraphicStackState();

    if (blendMode == SkBlendMode::kDstOver) {
        SkASSERT(!dst);
        if (fContentBuffer.bytesWritten() != 0) {
            if (fContent.bytesWritten() != 0) {
                fContentBuffer.writeText("Q\nq\n");
                fNeedsExtraSave = true;
            }
            fContentBuffer.prependToAndReset(&fContent);
            SkASSERT(fContentBuffer.bytesWritten() == 0);
        }
        return;
    }
    if (fContentBuffer.bytesWritten() != 0) {
        if (fContent.bytesWritten() != 0) {
            fContent.writeText("Q\nq\n");
            fNeedsExtraSave = true;
        }
        fContentBuffer.writeToAndReset(&fContent);
        SkASSERT(fContentBuffer.bytesWritten() == 0);
    }

    if (!dst) {
        SkASSERT(blendMode == SkBlendMode::kSrc || blendMode == SkBlendMode::kSrcOut);
        return;
    }

    SkASSERT(dst);

    SkPaint stockPaint;
    SkiaRsPdfDevCompositePlan plan = skia_rs_pdf_dev_plan_finish_entry(
            static_cast<int32_t>(blendMode), this->isContentEmpty(), shape != nullptr);

    SkPDFIndirectReference srcFormXObject;
    if (plan.make_src_xobject) {
        srcFormXObject = this->makeFormXObjectFromDevice();
    }

    for (size_t i = 0; i < plan.count; ++i) {
        const SkiaRsPdfDevCompositeStep& step = plan.steps[i];
        SkBlendMode stepMode = static_cast<SkBlendMode>(step.blend_mode);
        switch (step.kind) {
            case 0: {  // DrawDstPlain
                ScopedContentEntry content(this, nullptr, SkMatrix::I(), stockPaint);
                if (content) {
                    this->drawFormXObject(dst, content.stream(), nullptr);
                }
                break;
            }
            case 1: {  // DrawSrcPlain
                ScopedContentEntry content(this, nullptr, SkMatrix::I(), stockPaint);
                if (content) {
                    this->drawFormXObject(srcFormXObject, content.stream(), nullptr);
                }
                break;
            }
            case 2: {  // DrawDstMaskShape
                SkPaint filledPaint;
                filledPaint.setColor(SK_ColorBLACK);
                filledPaint.setStyle(SkPaint::kFill_Style);
                SkClipStack empty;
                SkPDFDevice shapeDev(this->size(), fDocument, fInitialTransform);
                shapeDev.internalDrawPath(clipStack ? *clipStack : empty,
                                          SkMatrix::I(), *shape, filledPaint);
                this->drawFormXObjectWithMask(dst, shapeDev.makeFormXObjectFromDevice(),
                                              stepMode, step.invert_clip);
                break;
            }
            case 3: {  // DrawDstMaskSrc
                this->drawFormXObjectWithMask(dst, srcFormXObject, stepMode, step.invert_clip);
                break;
            }
            case 4: {  // DrawSrcMaskDst
                this->drawFormXObjectWithMask(srcFormXObject, dst, stepMode, step.invert_clip);
                break;
            }
            default:
                SkASSERT(false);
                break;
        }
    }
}

bool SkPDFDevice::isContentEmpty() {
    return fContent.bytesWritten() == 0 && fContentBuffer.bytesWritten() == 0;
}

namespace {

SkSize rect_to_size(const SkRect& r) { return {r.width(), r.height()}; }

sk_sp<SkImage> apply_color_filter(const SkImage* image, SkColorFilter* colorFilter) {
    auto surface = SkSurfaces::Raster(SkImageInfo::MakeN32Premul(image->dimensions()));
    SkASSERT(surface);
    SkCanvas* canvas = surface->getCanvas();
    canvas->clear(SK_ColorTRANSPARENT);
    SkPaint paint;
    paint.setColorFilter(sk_ref_sp(colorFilter));
    canvas->drawImage(image, 0, 0, SkSamplingOptions(), &paint);
    return surface->makeImageSnapshot();
}

}  // namespace

void SkPDFDevice::internalDrawImageRect(SkKeyedImage imageSubset,
                                        const SkRect* src,
                                        const SkRect& dst,
                                        const SkSamplingOptions& sampling,
                                        const SkPaint& srcPaint,
                                        const SkMatrix& ctm) {
    if (this->hasEmptyClip()) {
        return;
    }
    if (!imageSubset) {
        return;
    }

    SkKeyedImage originalImage = imageSubset;
    bool canUseOriginal = true;
    bool didSubset = false;

    SkIRect bounds = imageSubset.image()->bounds();
    SkRect srcRect = src ? *src : SkRect::Make(bounds);
    SkMatrix transform = SkMatrix::RectToRectOrIdentity(srcRect, dst);
    SkMatrix originalTransform = transform;
    if (src && *src != SkRect::Make(bounds)) {
        if (!srcRect.intersect(SkRect::Make(bounds))) {
            return;
        }
        srcRect.roundOut(&bounds);
        transform.preTranslate(SkIntToScalar(bounds.x()), SkIntToScalar(bounds.y()));
        if (bounds != imageSubset.image()->bounds()) {
            imageSubset = imageSubset.subset(bounds);
            didSubset = true;
        }
        if (!imageSubset) {
            return;
        }
    }

    SkTCopyOnFirstWrite<SkPaint> paint(srcPaint);
    if (!paint->isSrcOver() &&
        imageSubset.image()->isOpaque() &&
        SkBlendFastPath::kSrcOver == CheckFastPath(*paint, false)) {
        paint.writable()->setBlendMode(SkBlendMode::kSrcOver);
    }

    if (imageSubset.image()->isAlphaOnly() && paint->getColorFilter()) {
        auto surface =
                SkSurfaces::Raster(SkImageInfo::MakeN32Premul(imageSubset.image()->dimensions()));
        SkCanvas* canvas = surface->getCanvas();
        SkPaint tmpPaint;
        tmpPaint.setShader(sk_ref_sp(paint->getShader()));
        tmpPaint.setColor4f(paint->getColor4f(), nullptr);
        canvas->clear(0x00000000);
        canvas->drawImage(imageSubset.image().get(), 0, 0, sampling, &tmpPaint);
        if (paint->getShader() != nullptr) {
            paint.writable()->setShader(nullptr);
        }
        imageSubset = SkKeyedImage(surface->makeImageSnapshot());
        canUseOriginal = false;
        SkASSERT(!imageSubset.image()->isAlphaOnly());
    }

    if (imageSubset.image()->isAlphaOnly()) {
        SkASSERT(nullptr == paint->getColorFilter());

        sk_sp<SkImage> mask = alpha_image_to_greyscale_image(imageSubset.image().get());
        if (!mask) {
            return;
        }
        sk_sp<SkPDFDevice> maskDevice = this->makeCongruentDevice();
        {
            SkCanvas canvas(maskDevice);
            canvas.clipRect(this->cs().bounds(this->bounds()));
            canvas.concat(ctm);
            if (paint->getMaskFilter()) {
                SkPaint tmpPaint;
                tmpPaint.setShader(mask->makeShader(SkSamplingOptions(), transform));
                tmpPaint.setMaskFilter(sk_ref_sp(paint->getMaskFilter()));
                canvas.drawRect(dst, tmpPaint);
            } else {
                if (src && !skia_rs_pdf_dev_is_integral_rect(
                               src->left(), src->top(), src->right(), src->bottom())) {
                    canvas.clipRect(dst);
                }
                canvas.concat(transform);
                canvas.drawImage(mask, 0, 0);
            }
        }
        SkIRect maskDeviceBounds = maskDevice->cs().bounds(maskDevice->bounds()).roundOut();
        if (!ctm.isIdentity() && paint->getShader()) {
            transform_shader(paint.writable(), ctm);
        }
        ScopedContentEntry content(this, &this->cs(), SkMatrix::I(), *paint);
        if (!content) {
            return;
        }
        this->setGraphicState(SkPDFGraphicState::GetSMaskGraphicState(
                maskDevice->makeFormXObjectFromDevice(maskDeviceBounds, true), false,
                SkPDFGraphicState::kLuminosity_SMaskMode, fDocument), content.stream());
        SkPDFUtils::AppendRectangle(SkRect::Make(this->size()), content.stream());
        SkPDFUtils::PaintPath(SkPaint::kFill_Style, SkPathFillType::kWinding, content.stream());
        this->clearMaskOnGraphicState(content.stream());
        return;
    }
    if (paint->getMaskFilter()) {
        paint.writable()->setShader(imageSubset.image()->makeShader(SkSamplingOptions(),
                                                                    transform));
        SkPath path = SkPath::Rect(dst);
        this->internalDrawPath(this->cs(), this->localToDevice(), path, *paint);
        return;
    }
    transform.postConcat(ctm);
    originalTransform.postConcat(ctm);

    SkMatrix matrix = transform;

    if (transform.hasPerspective()) {
        SkRect imageBounds = SkRect::Make(imageSubset.image()->bounds());
        SkPath perspectiveOutline = SkPath::Rect(imageBounds).makeTransform(transform);

        SkRect outlineBounds = perspectiveOutline.getBounds();
        if (!outlineBounds.intersect(SkRect::Make(this->devClipBounds()))) {
            return;
        }

        SkRect physicalBounds = fInitialTransform.mapRect(outlineBounds);
        SkScalar scaleX = physicalBounds.width() / outlineBounds.width();
        SkScalar scaleY = physicalBounds.height() / outlineBounds.height();

        SkISize wh = rect_to_size(physicalBounds).toCeil();

        auto surface = SkSurfaces::Raster(SkImageInfo::MakeN32Premul(wh));
        if (!surface) {
            return;
        }
        SkCanvas* canvas = surface->getCanvas();
        canvas->clear(SK_ColorTRANSPARENT);

        SkScalar deltaX = outlineBounds.left();
        SkScalar deltaY = outlineBounds.top();

        SkMatrix offsetMatrix = transform;
        offsetMatrix.postTranslate(-deltaX, -deltaY);
        offsetMatrix.postScale(scaleX, scaleY);

        canvas->setMatrix(offsetMatrix);
        canvas->drawImage(imageSubset.image(), 0, 0);

        matrix.setScale(1 / scaleX, 1 / scaleY);
        matrix.postTranslate(deltaX, deltaY);

        imageSubset = SkKeyedImage(surface->makeImageSnapshot());
        canUseOriginal = false;
        if (!imageSubset) {
            return;
        }
    }

    if (SkColorFilter* colorFilter = paint->getColorFilter()) {
        sk_sp<SkImage> img = apply_color_filter(imageSubset.image().get(), colorFilter);
        imageSubset = SkKeyedImage(std::move(img));
        canUseOriginal = false;
        if (!imageSubset) {
            return;
        }
    }

    bool useCroppedOriginal = false;
    if (didSubset && canUseOriginal) {
        size_t originalSize = SkPDFSerializeImageSize(
                originalImage.image().get(), fDocument, fDocument->metadata().fEncodingQuality);
        size_t subsetSize = SkPDFSerializeImageSize(
                imageSubset.image().get(), fDocument, fDocument->metadata().fEncodingQuality);
        if (originalSize <= subsetSize) {
            matrix = originalTransform;
            imageSubset = originalImage;
            useCroppedOriginal = true;
        }
    }

    SkClipStack::AutoRestore ar(&this->cs(), false);
    if ((src && !skia_rs_pdf_dev_is_integral_rect(
                    src->left(), src->top(), src->right(), src->bottom())) ||
        useCroppedOriginal) {
        this->cs().save();
        this->cs().clipRect(dst, ctm, SkClipOp::kIntersect, true);
    }

    SkMatrix scaled;
    scaled.setScale(SK_Scalar1, -SK_Scalar1);
    scaled.postTranslate(0, SK_Scalar1);
    SkIRect subset = imageSubset.image()->bounds();
    scaled.postScale(SkIntToScalar(subset.width()), SkIntToScalar(subset.height()));
    scaled.postConcat(matrix);
    ScopedContentEntry content(this, &this->cs(), scaled, *paint);
    if (!content) {
        return;
    }
    SkPath shape = SkPath::Rect(SkRect::Make(subset)).makeTransform(matrix);
    if (content.needShape()) {
        content.setShape(shape);
    }
    if (!content.needSource()) {
        return;
    }

    SkBitmapKey key = imageSubset.key();
    SkPDFIndirectReference* pdfimagePtr = fDocument->fPDFBitmapMap.find(key);
    SkPDFIndirectReference pdfimage = pdfimagePtr ? *pdfimagePtr : SkPDFIndirectReference();
    if (!pdfimagePtr) {
        SkASSERT(imageSubset);
        pdfimage = SkPDFSerializeImage(imageSubset.image().get(), fDocument,
                                       fDocument->metadata().fEncodingQuality);
        SkASSERT((key != SkBitmapKey{{0, 0, 0, 0}, 0}));
        fDocument->fPDFBitmapMap.set(key, pdfimage);
    }
    SkASSERT(pdfimage != SkPDFIndirectReference());
    this->drawFormXObject(pdfimage, content.stream(), &shape);
}

void SkPDFDevice::drawDevice(SkDevice* device, const SkSamplingOptions& sampling,
                             const SkPaint& paint) {
    SkASSERT(!paint.getImageFilter());
    SkASSERT(!paint.getMaskFilter());

    SkPixmap pmap;
    if (device->peekPixels(&pmap)) {
        this->SkClipStackDevice::drawDevice(device, sampling, paint);
        return;
    }

    SkPDFDevice* pdfDevice = static_cast<SkPDFDevice*>(device);
    if (pdfDevice->isContentEmpty()) {
        return;
    }

    SkMatrix matrix = device->getRelativeTransform(*this).asM33();
    ScopedContentEntry content(this, &this->cs(), matrix, paint);
    if (!content) {
        return;
    }
    SkPath shape = SkPath::Rect(SkRect::Make(device->imageInfo().dimensions()))
                   .makeTransform(matrix);
    if (content.needShape()) {
        content.setShape(shape);
    }
    if (!content.needSource()) {
        return;
    }
    int currentStructElemId = fMarkManager.elemId();
    if (pdfDevice->fMarkManager.structParentsKey()) {
        fMarkManager.setNextMarksElemId(0);
        fMarkManager.beginMark();
    }
    this->drawFormXObject(pdfDevice->makeFormXObjectFromDevice(), content.stream(), &shape);
    fMarkManager.setNextMarksElemId(currentStructElemId);
}

void SkPDFDevice::drawSpecial(SkSpecialImage* srcImg, const SkMatrix& localToDevice,
                              const SkSamplingOptions& sampling, const SkPaint& paint,
                              SkCanvas::SrcRectConstraint) {
    if (this->hasEmptyClip()) {
        return;
    }
    SkASSERT(!srcImg->isGaneshBacked() && !srcImg->isGraphiteBacked());
    SkASSERT(!paint.getMaskFilter() && !paint.getImageFilter());

    SkBitmap resultBM;
    if (SkSpecialImages::AsBitmap(srcImg, &resultBM)) {
        auto r = SkRect::MakeWH(resultBM.width(), resultBM.height());
        this->internalDrawImageRect(SkKeyedImage(resultBM), nullptr, r, sampling, paint,
                                    localToDevice);
    }
}

// ============================================================================
// 8. SkPDFDocument (src/pdf/SkPDFDocument.cpp)
// ============================================================================

const char* SkPDFGetElemIdKey() {
    return skia_rs_pdf_dev_elem_id_key();
}

static SkString ToValidUtf8String(const SkData& d) {
    size_t validLen = 0;
    if (!skia_rs_pdf_dev_validate_utf8_cstr(
            static_cast<const uint8_t*>(d.data()), d.size(), &validLen)) {
        SkDEBUGFAIL("Not a valid null-terminated UTF-8 string.");
        return SkString();
    }
    return SkString(static_cast<const char*>(d.data()), validLen);
}

void SkPDFOffsetMap::markStartOfDocument(const SkWStream* s) {
    fBaseOffset = s->bytesWritten();
}

void SkPDFOffsetMap::markStartOfObject(int referenceNumber, const SkWStream* s) {
    SkASSERT(referenceNumber > 0);
    size_t index = SkToSizeT(referenceNumber - 1);
    if (index >= fOffsets.size()) {
        fOffsets.resize(index + 1);
    }
    size_t written = s->bytesWritten();
    SkASSERT(written >= fBaseOffset);
    fOffsets[index] = SkToInt(written - fBaseOffset);
}

int SkPDFOffsetMap::objectCount() const {
    return SkToInt(fOffsets.size() + 1);
}

int SkPDFOffsetMap::emitCrossReferenceTable(SkWStream* s) const {
    int32_t xRefFileOffset = 0;
    write_and_free(s,
                   skia_rs_pdf_dev_format_xref(
                           fOffsets.data(), fOffsets.size(), fBaseOffset,
                           s->bytesWritten(), &xRefFileOffset));
    return xRefFileOffset;
}

namespace {

void serializeHeader(SkPDFOffsetMap* offsetMap, SkWStream* wStream) {
    offsetMap->markStartOfDocument(wStream);
    size_t headerLen = 0;
    const uint8_t* headerPtr = skia_rs_pdf_dev_header(&headerLen);
    wStream->write(headerPtr, headerLen);
}

void begin_indirect_object(SkPDFOffsetMap* offsetMap,
                           SkPDFIndirectReference ref,
                           SkWStream* s) {
    offsetMap->markStartOfObject(ref.fValue, s);
    write_and_free(s, skia_rs_pdf_dev_format_begin_obj(ref.fValue));
}

void end_indirect_object(SkWStream* s) {
    size_t len = 0;
    const uint8_t* ptr = skia_rs_pdf_dev_end_indirect_object(&len);
    s->write(ptr, len);
}

void serialize_footer(const SkPDFOffsetMap& offsetMap,
                      SkWStream* wStream,
                      SkPDFIndirectReference infoDict,
                      SkPDFIndirectReference docCatalog,
                      SkUUID uuid) {
    int xRefFileOffset = offsetMap.emitCrossReferenceTable(wStream);
    SkPDFDict trailerDict;
    trailerDict.insertInt("Size", offsetMap.objectCount());
    SkASSERT(docCatalog != SkPDFIndirectReference());
    trailerDict.insertRef("Root", docCatalog);
    SkASSERT(infoDict != SkPDFIndirectReference());
    trailerDict.insertRef("Info", infoDict);
    if (SkUUID() != uuid) {
        trailerDict.insertObject("ID", SkPDFMetadata::MakePdfId(uuid, uuid));
    }
    wStream->writeText("trailer\n");
    trailerDict.emitObject(wStream);
    write_and_free(wStream, skia_rs_pdf_dev_format_startxref_eof(xRefFileOffset));
}

SkPDFIndirectReference generate_page_tree(
        SkPDFDocument* doc,
        std::vector<std::unique_ptr<SkPDFDict>> pages,
        const std::vector<SkPDFIndirectReference>& pageRefs) {
    SkASSERT(!pages.empty());
    SkASSERT(pages.size() == pageRefs.size());

    std::vector<int32_t> rawRefs;
    rawRefs.reserve(pageRefs.size());
    for (SkPDFIndirectReference r : pageRefs) {
        rawRefs.push_back(r.fValue);
    }

    struct Ctx {
        SkPDFDocument* doc;
        std::vector<std::unique_ptr<SkPDFDict>>* pages;
    } ctx{doc, &pages};

    auto reserveCb = [](void* p) -> int32_t {
        return static_cast<Ctx*>(p)->doc->reserveRef().fValue;
    };
    auto emitLeafCb = [](void* p, size_t leafIndex, int32_t refNum, int32_t parentRef) {
        auto* c = static_cast<Ctx*>(p);
        SkPDFDict* pageDict = (*c->pages)[leafIndex].get();
        pageDict->insertRef("Parent", SkPDFIndirectReference{parentRef});
        c->doc->emit(*pageDict, SkPDFIndirectReference{refNum});
    };
    auto emitInternalCb = [](void* p, int32_t refNum, int32_t parentRef,
                             int32_t descendantCount, const int32_t* kidsRefs, size_t kidsCount) {
        auto* c = static_cast<Ctx*>(p);
        auto dict = SkPDFMakeDict("Pages");
        dict->insertInt("Count", descendantCount);
        auto kids = SkPDFMakeArray();
        kids->reserve(kidsCount);
        for (size_t i = 0; i < kidsCount; ++i) {
            kids->appendRef(SkPDFIndirectReference{kidsRefs[i]});
        }
        dict->insertObject("Kids", std::move(kids));
        if (parentRef != 0) {
            dict->insertRef("Parent", SkPDFIndirectReference{parentRef});
        }
        c->doc->emit(*dict, SkPDFIndirectReference{refNum});
    };

    int32_t rootRef = skia_rs_pdf_dev_plan_page_tree(
            rawRefs.data(), rawRefs.size(), reserveCb, emitLeafCb, emitInternalCb, &ctx);
    return SkPDFIndirectReference{rootRef};
}

template <typename T, typename... Args>
void reset_object(T* dst, Args&&... args) {
    dst->~T();
    new (dst) T(std::forward<Args>(args)...);
}

SkSize scale_isize(SkISize u, SkScalar s) { return SkSize{u.width() * s, u.height() * s}; }

void populate_link_annotation(SkPDFDict* annotation, const SkRect& r) {
    annotation->insertName("Subtype", "Link");
    annotation->insertInt("F", 4);
    annotation->insertObject("Border", SkPDFMakeArray(0, 0, 0));
    annotation->insertObject("Rect", SkPDFMakeArray(r.fLeft, r.fTop, r.fRight, r.fBottom));
}

SkPDFIndirectReference append_destinations(
        SkPDFDocument* doc,
        const std::vector<SkPDFNamedDestination>& namedDestinations) {
    SkPDFDict destinations;
    for (const SkPDFNamedDestination& dest : namedDestinations) {
        auto pdfDest = SkPDFMakeArray();
        pdfDest->reserve(5);
        pdfDest->appendRef(dest.fPage);
        pdfDest->appendName("XYZ");
        pdfDest->appendScalar(dest.fPoint.x());
        pdfDest->appendScalar(dest.fPoint.y());
        pdfDest->appendInt(0);
        destinations.insertObject(ToValidUtf8String(*dest.fName), std::move(pdfDest));
    }
    return doc->emit(destinations);
}

sk_sp<SkData> SkSrgbIcm() {
    size_t len = 0;
    const uint8_t* ptr = skia_rs_pdf_dev_srgb_icm(&len);
    return SkData::MakeWithoutCopy(ptr, len);
}

SkPDFIndirectReference make_srgb_color_profile(SkPDFDocument* doc) {
    std::unique_ptr<SkPDFDict> dict = SkPDFMakeDict();
    dict->insertInt("N", 3);
    dict->insertObject("Range", SkPDFMakeArray(0, 1, 0, 1, 0, 1));
    return SkPDFStreamOut(std::move(dict), SkMemoryStream::Make(SkSrgbIcm()),
                          doc, SkPDFSteamCompressionEnabled::Yes);
}

std::unique_ptr<SkPDFArray> make_srgb_output_intents(SkPDFDocument* doc) {
    auto outputIntent = SkPDFMakeDict("OutputIntent");
    outputIntent->insertName("S", "GTS_PDFA1");
    outputIntent->insertTextString("RegistryName", "http://www.color.org");
    outputIntent->insertTextString("OutputConditionIdentifier", "Custom");
    outputIntent->insertTextString("Info", "sRGB IEC61966-2.1");
    outputIntent->insertRef("DestOutputProfile", make_srgb_color_profile(doc));
    auto intentArray = SkPDFMakeArray();
    intentArray->appendObject(std::move(outputIntent));
    return intentArray;
}

std::vector<const SkPDFFont*> get_fonts(const SkPDFDocument& canon) {
    std::vector<const SkPDFFont*> fonts;
    fonts.reserve(canon.fStrikes.count());
    canon.fStrikes.foreach([&fonts](const sk_sp<SkPDFStrike>& strike) {
        for (const auto& [unused, font] : strike->fFontMap) {
            fonts.push_back(&font);
        }
    });
    std::sort(fonts.begin(), fonts.end(), [](const SkPDFFont* u, const SkPDFFont* v) {
        return u->indirectReference().fValue < v->indirectReference().fValue;
    });
    return fonts;
}

}  // namespace

SkPDFDocument::SkPDFDocument(SkWStream* stream, SkPDF::Metadata metadata)
    : SkDocument(stream)
    , fMetadata(std::move(metadata))
    , fRasterScale(fMetadata.fRasterDPI / SK_ScalarDefaultRasterDPI)
    , fInverseRasterScale(SK_ScalarDefaultRasterDPI / fMetadata.fRasterDPI)
    , fExecutor(fMetadata.fExecutor)
    , fStructTree(fMetadata.fStructureElementTreeRoot, fMetadata.fOutline)
{}

SkPDFDocument::~SkPDFDocument() {
    this->close();
}

SkPDFIndirectReference SkPDFDocument::emit(const SkPDFObject& object, SkPDFIndirectReference ref) {
    SkAutoMutexExclusive lock(fMutex);
    object.emitObject(this->beginObject(ref));
    this->endObject();
    return ref;
}

SkWStream* SkPDFDocument::beginObject(SkPDFIndirectReference ref) SK_REQUIRES(fMutex) {
    begin_indirect_object(&fOffsetMap, ref, this->getStream());
    return this->getStream();
}

void SkPDFDocument::endObject() SK_REQUIRES(fMutex) {
    end_indirect_object(this->getStream());
}

SkCanvas* SkPDFDocument::onBeginPage(SkScalar width, SkScalar height) {
    SkASSERT(fCanvas.imageInfo().dimensions().isZero());
    if (fPages.empty()) {
        {
            SkAutoMutexExclusive autoMutexAcquire(fMutex);
            serializeHeader(&fOffsetMap, this->getStream());
        }

        fInfoDict = this->emit(*SkPDFMetadata::MakeDocumentInformationDict(fMetadata));
        if (fMetadata.fPDFA) {
            fUUID = SkPDFMetadata::CreateUUID(fMetadata);
            fXMP = SkPDFMetadata::MakeXMPObject(fMetadata, fUUID, fUUID, this);
        }
    }
    const SkiaRsPdfDevPageGeometry geom =
            skia_rs_pdf_dev_page_geometry(width, height, fRasterScale, fInverseRasterScale);
    SkISize pageSize = {geom.page_width, geom.page_height};
    SkMatrix initialTransform;
    initialTransform.setScaleTranslate(geom.scale_x, geom.scale_y, geom.trans_x, geom.trans_y);
    fPageDevice = sk_make_sp<SkPDFDevice>(pageSize, this, initialTransform);
    reset_object(&fCanvas, fPageDevice);
    fCanvas.scale(fRasterScale, fRasterScale);
    fPageRefs.push_back(this->reserveRef());
    return &fCanvas;
}

std::unique_ptr<SkPDFArray> SkPDFDocument::getAnnotations() {
    std::unique_ptr<SkPDFArray> array;
    size_t count = fCurrentPageLinks.size();
    if (0 == count) {
        return array;
    }
    array = SkPDFMakeArray();
    array->reserve(count);
    for (const auto& link : fCurrentPageLinks) {
        SkPDFDict annotation("Annot");
        populate_link_annotation(&annotation, link->fRect);
        if (link->fType == SkPDFLink::Type::kUrl) {
            std::unique_ptr<SkPDFDict> action = SkPDFMakeDict("Action");
            action->insertName("S", "URI");
            action->insertByteString("URI", ToValidUtf8String(*link->fData));
            annotation.insertObject("A", std::move(action));
        } else if (link->fType == SkPDFLink::Type::kNamedDestination) {
            annotation.insertName("Dest", ToValidUtf8String(*link->fData));
        } else {
            SkDEBUGFAIL("Unknown link type.");
        }

        SkPDFIndirectReference annotationRef = this->reserveRef();
        if (link->fElemId) {
            SkPDFParentTreeKey structParentKey =
                    this->createStructParentKeyForElemId(link->fElemId, annotationRef);
            if (structParentKey) {
                annotation.insertInt("StructParent", structParentKey.fValue);
            }
        }

        this->emit(annotation, annotationRef);
        array->appendRef(annotationRef);
    }
    return array;
}

void SkPDFDocument::onEndPage() {
    SkASSERT(!fCanvas.imageInfo().dimensions().isZero());
    reset_object(&fCanvas);
    SkASSERT(fPageDevice);

    auto page = SkPDFMakeDict("Page");

    SkSize mediaSize = scale_isize(fPageDevice->imageInfo().dimensions(), fInverseRasterScale);
    std::unique_ptr<SkStreamAsset> pageContent = fPageDevice->content();
    auto resourceDict = fPageDevice->makeResourceDict();
    SkASSERT(!fPageRefs.empty());

    page->insertObject("Resources", std::move(resourceDict));
    page->insertObject("MediaBox", SkPDFUtils::RectToArray(SkRect::MakeSize(mediaSize)));

    if (std::unique_ptr<SkPDFArray> annotations = getAnnotations()) {
        page->insertObject("Annots", std::move(annotations));
        fCurrentPageLinks.clear();
    }

    page->insertRef("Contents", SkPDFStreamOut(nullptr, std::move(pageContent), this));
    if (SkPDFParentTreeKey structParentsKey = fPageDevice->structParentsKey()) {
        page->insertInt("StructParents", structParentsKey.fValue);
        this->setContentStreamRefForStructParentsKey(structParentsKey,
                                                     SkPDFStructTree::kPageContentStreamRef);
    }

    page->insertName("Tabs", "S");

    fPages.emplace_back(std::move(page));
    fPageDevice = nullptr;
}

void SkPDFDocument::onAbort() {
    this->waitForJobs();
}

SkPDFIndirectReference SkPDFDocument::getPage(size_t pageIndex) const {
    SkASSERT(pageIndex < fPageRefs.size());
    return fPageRefs[pageIndex];
}

const SkMatrix& SkPDFDocument::currentPageTransform() const {
    static constexpr const SkMatrix gIdentity;
    if (!this->hasCurrentPage()) {
        return gIdentity;
    }
    return fPageDevice->initialTransform();
}

SkPDFStructTree::Mark SkPDFDocument::createMarkForElemId(int elemId,
                                                         SkPDFParentTreeKey& structParentsKey) {
    if (!this->hasCurrentPage()) {
        return SkPDFStructTree::Mark();
    }
    return fStructTree.createMarkForElemId(elemId, SkToUInt(this->currentPageIndex()),
                                           structParentsKey);
}

void SkPDFDocument::setContentStreamRefForStructParentsKey(SkPDFParentTreeKey structParentsKey,
                                                           SkPDFIndirectReference contentStreamRef) {
    fStructTree.setContentStreamRefForStructParentsKey(structParentsKey, contentStreamRef);
}

void SkPDFDocument::addStructElemTitle(int elemId, SkSpan<const char> title) {
    fStructTree.addStructElemTitle(elemId, std::move(title));
}

SkPDFParentTreeKey SkPDFDocument::createStructParentKeyForElemId(
        int elemId, SkPDFIndirectReference contentItemRef) {
    if (!this->hasCurrentPage()) {
        return SkPDFParentTreeKey();
    }
    return fStructTree.createStructParentKeyForElemId(elemId, SkToUInt(this->currentPageIndex()),
                                                      contentItemRef);
}

SkString SkPDFDocument::nextFontSubsetTag() {
    SkString subsetTag(7);
    skia_rs_pdf_dev_next_font_subset_tag(
            &fNextFontSubsetTag, reinterpret_cast<uint8_t*>(subsetTag.data()));
    return subsetTag;
}

void SkPDFDocument::onClose(SkWStream* stream) {
    SkASSERT(fCanvas.imageInfo().dimensions().isZero());
    if (fPages.empty()) {
        this->waitForJobs();
        return;
    }
    auto docCatalog = SkPDFMakeDict("Catalog");
    if (fMetadata.fPDFA) {
        SkASSERT(fXMP != SkPDFIndirectReference());
        docCatalog->insertRef("Metadata", fXMP);
        docCatalog->insertObject("OutputIntents", make_srgb_output_intents(this));
    }

    docCatalog->insertRef("Pages", generate_page_tree(this, std::move(fPages), fPageRefs));

    if (!fNamedDestinations.empty()) {
        docCatalog->insertRef("Dests", append_destinations(this, fNamedDestinations));
        fNamedDestinations.clear();
    }

    if (SkPDFIndirectReference root = fStructTree.emitStructTreeRoot(this)) {
        auto markInfo = SkPDFMakeDict("MarkInfo");
        markInfo->insertBool("Marked", true);
        docCatalog->insertObject("MarkInfo", std::move(markInfo));
        docCatalog->insertRef("StructTreeRoot", root);

        if (SkPDFIndirectReference outline = fStructTree.makeOutline(this)) {
            docCatalog->insertRef("Outlines", outline);
        }
    }

    if (!fMetadata.fTitle.isEmpty()) {
        auto viewerPrefs = SkPDFMakeDict("ViewerPreferences");
        viewerPrefs->insertBool("DisplayDocTitle", true);
        docCatalog->insertObject("ViewerPreferences", std::move(viewerPrefs));
    }

    SkString lang = fMetadata.fLang;
    if (lang.isEmpty()) {
        lang = fStructTree.getRootLanguage();
    }
    if (!lang.isEmpty()) {
        docCatalog->insertTextString("Lang", lang);
    }

    auto docCatalogRef = this->emit(*docCatalog);

    for (const SkPDFFont* f : get_fonts(*this)) {
        f->emitSubset(this);
    }

    this->waitForJobs();
    {
        SkAutoMutexExclusive autoMutexAcquire(fMutex);
        serialize_footer(fOffsetMap, this->getStream(), fInfoDict, docCatalogRef, fUUID);
    }
}

void SkPDFDocument::incrementJobCount() { fJobCount++; }

void SkPDFDocument::signalJobComplete() { fSemaphore.signal(); }

void SkPDFDocument::waitForJobs() {
    while (fJobCount > 0) {
        fSemaphore.wait();
        --fJobCount;
    }
}

void SkPDF::SetNodeId(SkCanvas* canvas, int elemId) {
    sk_sp<SkData> payload = SkData::MakeWithCopy(&elemId, sizeof(elemId));
    const char* key = SkPDFGetElemIdKey();
    canvas->drawAnnotation({0, 0, 0, 0}, key, payload.get());
}

sk_sp<SkDocument> SkPDF::MakeDocument(SkWStream* stream, const SkPDF::Metadata& metadata) {
    SkPDF::Metadata meta = metadata;
    skia_rs_pdf_dev_normalize_metadata(&meta.fRasterDPI, &meta.fEncodingQuality);
#if defined(SK_CODEC_ENCODES_JPEG) && defined(SK_CODEC_DECODES_JPEG) && !defined(SK_DISABLE_LEGACY_PDF_JPEG)
    if (!meta.jpegDecoder) {
        meta.jpegDecoder = SkPDF::JPEG::Decode;
    }
    if (!meta.jpegEncoder) {
        meta.jpegEncoder = SkPDF::JPEG::Encode;
    }
#else
    if (!meta.jpegDecoder || !meta.jpegEncoder) {
        if (!meta.allowNoJpegs) {
            SK_ABORT("Must set both a jpegDecoder and jpegEncoder to create PDFs");
        }
    }
#endif
    return stream ? sk_make_sp<SkPDFDocument>(stream, std::move(meta)) : nullptr;
}

void SkPDF::DateTime::toISO8601(SkString* dst) const {
    if (dst) {
        SkiaRsPdfDevBytes b = skia_rs_pdf_dev_format_iso8601(
                fTimeZoneMinutes, fYear, fMonth, fDayOfWeek, fDay, fHour, fMinute, fSecond);
        if (b.ptr && b.len > 0) {
            dst->set(reinterpret_cast<const char*>(b.ptr), b.len);
        } else {
            dst->reset();
        }
        skia_rs_pdf_dev_bytes_free(b);
    }
}
