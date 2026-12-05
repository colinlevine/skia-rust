/*
 * Safe Rust bridge for all 25 layer, shape-layer, and text engine source files
 * in modules/skottie/src/ (Phase 5.17 `skia-rs-skottie-layers`, //modules/skottie:skottie):
 *
 *   src/layers/AudioLayer.cpp
 *   src/layers/FootageLayer.cpp
 *   src/layers/NullLayer.cpp
 *   src/layers/PrecompLayer.cpp
 *   src/layers/SolidLayer.cpp
 *   src/layers/TextLayer.cpp
 *   src/layers/shapelayer/Ellipse.cpp
 *   src/layers/shapelayer/FillStroke.cpp
 *   src/layers/shapelayer/Gradient.cpp
 *   src/layers/shapelayer/MergePaths.cpp
 *   src/layers/shapelayer/OffsetPaths.cpp
 *   src/layers/shapelayer/Polystar.cpp
 *   src/layers/shapelayer/PuckerBloat.cpp
 *   src/layers/shapelayer/Rectangle.cpp
 *   src/layers/shapelayer/Repeater.cpp
 *   src/layers/shapelayer/RoundCorners.cpp
 *   src/layers/shapelayer/ShapeLayer.cpp
 *   src/layers/shapelayer/TrimPaths.cpp
 *   src/text/Font.cpp
 *   src/text/RangeSelector.cpp
 *   src/text/TextAdapter.cpp
 *   src/text/TextAnimator.cpp
 *   src/text/TextShaper.cpp
 *   src/text/TextValue.cpp
 *   src/text/Unicode.cpp
 *
 * All Lottie layer timing/matrix/color/font-style logic, shape geometry/modifier/
 * gradient/repeater/trim/polystar/pucker-bloat/dispatch algorithms, and text engine
 * range-selector/MT19937-shuffle/animator/adapter/shaper/value/unicode logic execute
 * in safe `#![forbid(unsafe_code)]` Rust (`skia-rs-skottie-layers`).
 */

#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkContourMeasure.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkFourByteTag.h"
#include "include/core/SkImage.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkTrimPathEffect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/utils/SkTextUtils.h"
#include "modules/jsonreader/SkJSONReader.h"
#include "modules/skottie/include/ExternalLayer.h"
#include "modules/skottie/include/Skottie.h"
#include "modules/skottie/include/SkottieProperty.h"
#include "modules/skottie/include/SlotManager.h"
#include "modules/skottie/include/TextShaper.h"
#include "modules/skottie/src/Adapter.h"
#include "modules/skottie/src/Composition.h"
#include "modules/skottie/src/SkottieJson.h"
#include "modules/skottie/src/SkottiePriv.h"
#include "modules/skottie/src/SkottieValue.h"
#include "modules/skottie/src/animator/Animator.h"
#include "modules/skottie/src/layers/shapelayer/ShapeLayer.h"
#include "modules/skottie/src/text/Font.h"
#include "modules/skottie/src/text/RangeSelector.h"
#include "modules/skottie/src/text/TextAdapter.h"
#include "modules/skottie/src/text/TextAnimator.h"
#include "modules/skottie/src/text/TextValue.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/sksg/include/SkSGDraw.h"
#include "modules/sksg/include/SkSGGeometryEffect.h"
#include "modules/sksg/include/SkSGGeometryNode.h"
#include "modules/sksg/include/SkSGGradient.h"
#include "modules/sksg/include/SkSGGroup.h"
#include "modules/sksg/include/SkSGImage.h"
#include "modules/sksg/include/SkSGMerge.h"
#include "modules/sksg/include/SkSGNode.h"
#include "modules/sksg/include/SkSGPaint.h"
#include "modules/sksg/include/SkSGPath.h"
#include "modules/sksg/include/SkSGRect.h"
#include "modules/sksg/include/SkSGRenderEffect.h"
#include "modules/sksg/include/SkSGRenderNode.h"
#include "modules/sksg/include/SkSGTransform.h"
#include "modules/sksg/src/SkSGTransformPriv.h"
#include "modules/skshaper/include/SkShaper.h"
#include "modules/skshaper/include/SkShaper_factory.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTSearch.h"

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iterator>
#include <limits>
#include <memory>
#include <optional>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

#define SHOW_LAYOUT_BOXES 0

namespace {

struct SkiaRsPrecompTimeMapping {
    bool requires_time_mapping;
    float time_bias;
    float time_scale;
};

struct SkiaRsParsedFontStyle {
    int32_t weight;
    int32_t width;
    uint8_t slant;
    size_t unknown_offset;
};

struct SkiaRsRadialGradientGeom {
    float focal_x;
    float focal_y;
    float end_center_x;
    float end_center_y;
    float end_radius;
};

struct SkiaRsGradientColorStop {
    float position;
    float r;
    float g;
    float b;
    float a;
};

struct SkiaRsPuckerPathVerb {
    uint8_t verb;
    float pts[4][2];
};

struct SkiaRsPuckerOutCmd {
    uint8_t cmd;
    float p0[2];
    float p1[2];
    float p2[2];
};

struct SkiaRsRepeaterSyncedParams {
    size_t count;
    float offset;
    float anchor_point[2];
    float position[2];
    float scale[2];
    float rotation;
    float start_opacity;
    float end_opacity;
};

struct SkiaRsRepeaterRenderStep {
    size_t render_index;
    float opacity;
};

struct SkiaRsTrimParams {
    float start_t;
    float stop_t;
    bool inverted;
};

struct SkiaRsShapeDispatchInfo {
    bool found;
    uint8_t kind;
    uint16_t attacher_index;
    uint16_t flags;
};

struct SkiaRsDomainSpan {
    size_t offset;
    size_t count;
    float advance;
    float ascent;
};

struct SkiaRsRangeSelectorParams {
    uint8_t units;
    uint8_t shape;
    float start;
    float end;
    float offset;
    float amount;
    float ease_lo;
    float ease_hi;
    float smoothness;
};

struct SkiaRsResolvedTextProps {
    float position[3];
    float scale[3];
    float rotation[3];
    float opacity;
    float tracking;
    float stroke_width;
    uint32_t fill_color;
    uint32_t stroke_color;
    float blur[2];
    float line_spacing[2];
};

struct SkiaRsAnimatedTextProps {
    float position[3];
    float scale[3];
    float rotation[3];
    uint32_t fill_color;
    uint32_t stroke_color;
    float blur[2];
    float line_spacing[2];
    float opacity;
    float fill_opacity;
    float stroke_opacity;
    float tracking;
    float stroke_width;
    bool has_fill_color;
    bool has_stroke_color;
    bool has_fill_opacity;
    bool has_stroke_opacity;
    bool has_opacity;
};

struct SkiaRsFragmentMeta {
    float advance;
    float ascent;
    uint32_t line_index;
    bool is_whitespace;
};

struct SkiaRsFinalizeVerticalResult {
    float v_offset;
    float shaped_w;
    float shaped_h;
};

struct SkiaRsShapeToFitState {
    float min_scale;
    float max_scale;
    float in_scale;
    float out_scale;
    float try_scale;
};

struct SkiaRsTextVAlignResolution {
    uint8_t valign;
    uint8_t resize;
    uint8_t warn_kind;
};

struct SkiaRsIntersectingBreakState {
    int32_t current;
    bool done;
};

static_assert(sizeof(SkiaRsGradientColorStop) == sizeof(sksg::Gradient::ColorStop),
              "GradientColorStop layout mismatch");
static_assert(sizeof(SkiaRsDomainSpan) == sizeof(skottie::internal::TextAnimator::DomainSpan),
              "DomainSpan layout mismatch");
static_assert(sizeof(SkiaRsResolvedTextProps) == sizeof(skottie::internal::TextAnimator::ResolvedProps),
              "ResolvedTextProps layout mismatch");

using GradientStopsCb = void (*)(void*, const SkiaRsGradientColorStop*, size_t);
using PolystarPtsCb = void (*)(void*, const float (*)[2], size_t);
using PuckerOutCb = void (*)(void*, const SkiaRsPuckerOutCmd*, size_t);
using DomainMapsCb = void (*)(void*,
                              const SkiaRsDomainSpan*, size_t,
                              const SkiaRsDomainSpan*, size_t,
                              const SkiaRsDomainSpan*, size_t);
using LineRangeCb = void (*)(void*, size_t, size_t);

static inline SkMatrix mat3_from_f32(const float m[9]) {
    SkMatrix out;
    out.set9(m);
    return out;
}

static inline SkM44 m44_from_col_major(const float m[16]) {
    return SkM44::ColMajor(m);
}

} // namespace

extern "C" {

// Layers
float skia_rs_skottie_layers_audio_seek_time(float t, float in_point, float out_point, float fps);
float skia_rs_skottie_layers_footage_time(float t, float time_bias, float time_scale);
void skia_rs_skottie_layers_footage_image_matrix(bool has_image, const float* img_bounds,
                                                 int32_t dest_w, int32_t dest_h, int32_t scaling,
                                                 const float* frame_matrix, float* out_matrix);
SkiaRsPrecompTimeMapping skia_rs_skottie_layers_precomp_time_mapping(float start_time,
                                                                     float stretch_time,
                                                                     bool has_remapper);
float skia_rs_skottie_layers_map_precomp_time(float t, bool has_remapper, float remapper_t,
                                              float remapper_scale, float time_bias,
                                              float time_scale);
float skia_rs_skottie_layers_external_precomp_time(float t, float fps);
bool skia_rs_skottie_layers_parse_solid_color(float w, float h, const uint8_t* hex_ptr,
                                              size_t hex_len, uint32_t* out_color);
SkiaRsParsedFontStyle skia_rs_skottie_layers_parse_font_style(const uint8_t* style_ptr,
                                                              size_t style_len);
bool skia_rs_skottie_layers_parse_variation_tag(const uint8_t* tag_ptr, size_t tag_len,
                                                uint32_t* out_tag);
bool skia_rs_skottie_layers_font_info_matches(const uint8_t* fam_a, size_t fam_a_len,
                                              const uint8_t* sty_a, size_t sty_a_len,
                                              const uint8_t* fam_b, size_t fam_b_len,
                                              const uint8_t* sty_b, size_t sty_b_len);
bool skia_rs_skottie_layers_prioritize_embedded_fonts(uint32_t flags, bool has_comp_glyphs);

// ShapeLayer
uint8_t skia_rs_skottie_layers_shape_direction(int32_t d);
void skia_rs_skottie_layers_centered_rect_bounds(float pos_x, float pos_y, float size_x,
                                                 float size_y, float* out_ltrb);
uint8_t skia_rs_skottie_layers_stroke_join(size_t lj);
uint8_t skia_rs_skottie_layers_stroke_cap(size_t lc);
float skia_rs_skottie_layers_opacity_to_unit(float opacity);
uint8_t skia_rs_skottie_layers_fill_type(size_t r);
SkiaRsRadialGradientGeom skia_rs_skottie_layers_radial_gradient_geom(float sx, float sy,
                                                                     float ex, float ey,
                                                                     float highlight_len,
                                                                     float highlight_angle);
bool skia_rs_skottie_layers_resolve_gradient_stops(const float* stops, size_t stops_len,
                                                   size_t color_stop_count, GradientStopsCb cb,
                                                   void* ctx);
uint8_t skia_rs_skottie_layers_merge_mode(size_t mm);
uint8_t skia_rs_skottie_layers_offset_join(int32_t lj);
bool skia_rs_skottie_layers_polystar_type(size_t sy, uint8_t* out_type);
void skia_rs_skottie_layers_generate_polystar(uint8_t star_type, float point_count,
                                              float pos_x, float pos_y, float rotation,
                                              float inner_radius, float outer_radius,
                                              PolystarPtsCb cb, void* ctx);
float skia_rs_skottie_layers_pucker_bloat_amount(float ae_amount);
bool skia_rs_skottie_layers_pucker_bloat_is_noop(float amount);
void skia_rs_skottie_layers_pucker_bloat_transform(float amount, float center_x, float center_y,
                                                   const SkiaRsPuckerPathVerb* verbs,
                                                   size_t verb_count, PuckerOutCb cb, void* ctx);
uint8_t skia_rs_skottie_layers_repeater_mode(int32_t m);
SkiaRsRepeaterSyncedParams skia_rs_skottie_layers_sync_repeater(float count, float offset,
                                                                float ax, float ay,
                                                                float px, float py,
                                                                float sx, float sy,
                                                                float rotation,
                                                                float start_opacity,
                                                                float end_opacity);
void skia_rs_skottie_layers_repeater_instance_matrix(float offset, float ax, float ay,
                                                     float px, float py, float sx, float sy,
                                                     float rotation, size_t index, float* out_mat);
SkiaRsRepeaterRenderStep skia_rs_skottie_layers_repeater_render_step(size_t count, uint8_t mode,
                                                                     float start_opacity,
                                                                     float end_opacity, size_t i);
uint8_t skia_rs_skottie_layers_trim_mode(size_t m);
SkiaRsTrimParams skia_rs_skottie_layers_trim_params(float start, float end, float offset);
SkiaRsShapeDispatchInfo skia_rs_skottie_layers_find_shape_info(const uint8_t* ty_ptr,
                                                               size_t ty_len);

// Text Engine
bool skia_rs_skottie_layers_parse_glyph_codepoint(const uint8_t* utf8, size_t len,
                                                  uint16_t* out_gid);
float skia_rs_skottie_layers_normalize_glyph_advance(float w);
bool skia_rs_skottie_layers_is_comp_glyph(float in_point, float out_point);
void skia_rs_skottie_layers_glyph_comp_bounds(float comp_w, float comp_h,
                                              float* out_size, float* out_ltrb);
size_t skia_rs_skottie_layers_parse_range_enum(int32_t idx, size_t arr_len, bool* out_warn);
void skia_rs_skottie_layers_range_unit_defaults(uint8_t units, float* out_start,
                                                float* out_end, float* out_offset);
void skia_rs_skottie_layers_resolve_range(uint8_t units, float start, float end, float offset,
                                          size_t domain_size, float* out_r0, float* out_r1);
void skia_rs_skottie_layers_shuffle_domain_spans(SkiaRsDomainSpan* spans, size_t count);
void skia_rs_skottie_layers_modulate_range_coverage(const SkiaRsRangeSelectorParams* params,
                                                    const SkiaRsDomainSpan* domain_map,
                                                    size_t domain_map_len, bool has_domain_map,
                                                    float* coverages, size_t coverage_len);
void skia_rs_skottie_layers_modulate_text_props(const SkiaRsResolvedTextProps* props,
                                                const SkiaRsAnimatedTextProps* anim,
                                                float amount, SkiaRsResolvedTextProps* out_props);
uint8_t skia_rs_skottie_layers_anchor_point_grouping(int32_t g);
float skia_rs_skottie_layers_text_adapter_align_factor(uint8_t h_align);
uint32_t skia_rs_skottie_layers_shaper_flags(bool has_animators, bool has_path_info,
                                             size_t max_lines, bool has_decorator,
                                             bool requires_anchor_point);
float skia_rs_skottie_layers_clamp_ae_text_size(float size);
void skia_rs_skottie_layers_build_domain_maps(const SkiaRsFragmentMeta* frags, size_t frag_count,
                                              DomainMapsCb cb, void* ctx);
void skia_rs_skottie_layers_fragment_anchor_point(uint8_t grouping, float rec_ox, float rec_oy,
                                                  float rec_advance, float rec_ascent,
                                                  float span_ox, float span_oy,
                                                  float span_advance, float span_ascent,
                                                  const float* box_ltrb, float ga_x, float ga_y,
                                                  float* out_xy);
float skia_rs_skottie_layers_path_query_distance(float raw_distance, uint8_t h_align,
                                                 float f_margin, float l_margin,
                                                 bool is_closed, float path_len);
void skia_rs_skottie_layers_path_pos_tan_matrix(float distance, float path_len,
                                                float pos_x, float pos_y,
                                                float tan_x, float tan_y,
                                                bool perpendicular, float* out_m44);
void skia_rs_skottie_layers_compose_fragment_m44(const float* base_m44,
                                                 float rx, float ry, float rz,
                                                 float sx, float sy, float sz,
                                                 float ax, float ay, float* out_m44);
uint32_t skia_rs_skottie_layers_scale_color_alpha(uint32_t color, float opacity);
void skia_rs_skottie_layers_text_blur_to_sigma(float bx, float by, float* out_xy);
void skia_rs_skottie_layers_path_text_params(float px, float py, float pz,
                                             const float* box_ltrb, uint8_t h_align,
                                             float path_len, float* out_distance,
                                             float* out_post_trans);
void skia_rs_skottie_layers_linewide_props(bool requires_line_adjustments,
                                           const float (*line_spacings)[2],
                                           const float* trackings, size_t total_len,
                                           size_t offset, size_t count,
                                           float* out_spacing, float* out_tracking);
bool skia_rs_skottie_layers_is_shaper_whitespace(uint8_t b);
float skia_rs_skottie_layers_shaper_h_align_factor(uint8_t h_align);
float skia_rs_skottie_layers_shaper_tracking_em(float text_tracking);
float skia_rs_skottie_layers_shaper_tracking_advance(float text_tracking, float font_size,
                                                     float scale_x);
float skia_rs_skottie_layers_run_alignment_offset(float pending_advance_x, float tracking_advance,
                                                  float h_align_factor, float box_width);
size_t skia_rs_skottie_layers_count_trailing_ws(const uint8_t* utf8, size_t utf8_len,
                                                const uint32_t* clusters, size_t total_glyphs,
                                                size_t last_run_size);
float skia_rs_skottie_layers_trailing_ws_offset(const float* advances, size_t ws_count,
                                                float tracking_advance, float h_align_factor);
bool skia_rs_skottie_layers_should_clip_top_line(uint8_t valign, float offset_y,
                                                 float box_height, float ascent);
SkiaRsFinalizeVerticalResult skia_rs_skottie_layers_finalize_vertical(uint8_t valign,
                                                                      float line_shift,
                                                                      float line_height,
                                                                      float ascent,
                                                                      float last_line_descent,
                                                                      uint32_t line_count,
                                                                      const float* box_ltrb,
                                                                      const float* visual_ltrb,
                                                                      bool need_shaped_size);
bool skia_rs_skottie_layers_shaper_result_fits(size_t max_lines, bool has_fragments,
                                               uint32_t last_line_index, float res_w, float res_h,
                                               float box_w, float box_h);
SkiaRsShapeToFitState skia_rs_skottie_layers_shape_to_fit_init(float text_size,
                                                               float min_text_size,
                                                               float max_text_size);
bool skia_rs_skottie_layers_shape_to_fit_step(SkiaRsShapeToFitState* state, bool fits);
void skia_rs_skottie_layers_split_explicit_lines(const uint8_t* utf8, size_t utf8_len,
                                                 LineRangeCb cb, void* ctx);
uint8_t skia_rs_skottie_layers_text_h_align(size_t j);
uint8_t skia_rs_skottie_layers_text_direction(size_t d);
uint8_t skia_rs_skottie_layers_text_resize(size_t rs, size_t sk_rs);
uint8_t skia_rs_skottie_layers_text_capitalization(size_t ca);
uint8_t skia_rs_skottie_layers_text_linebreak(bool box_empty, int32_t explicit_mode);
SkiaRsTextVAlignResolution skia_rs_skottie_layers_text_valign(bool box_empty, bool has_vj,
                                                              size_t vj, bool has_sk_vj,
                                                              size_t sk_vj, uint8_t cur_resize);
float skia_rs_skottie_layers_text_ascent(float ascent_pct, float text_size);
SkiaRsIntersectingBreakState skia_rs_skottie_layers_intersect_break_init();
void skia_rs_skottie_layers_intersect_break_reset(SkiaRsIntersectingBreakState* state);
int32_t skia_rs_skottie_layers_intersect_break_set_first(SkiaRsIntersectingBreakState* state,
                                                         int32_t pos_a);
uint8_t skia_rs_skottie_layers_intersect_break_next_action(
        const SkiaRsIntersectingBreakState* state, int32_t pos_a, int32_t pos_b);
int32_t skia_rs_skottie_layers_intersect_break_finish_next(SkiaRsIntersectingBreakState* state,
                                                           int32_t pos_a, int32_t pos_b, bool done);

} // extern "C"

// ============================================================================
// 1. AudioLayer.cpp
// ============================================================================

namespace skottie::internal {

namespace {

class ForwardingPlaybackController final : public Animator {
public:
    ForwardingPlaybackController(sk_sp<skresources::ExternalTrackAsset> track,
                                 float in_point,
                                 float out_point,
                                 float fps)
        : fTrack(std::move(track))
        , fInPoint(in_point)
        , fOutPoint(out_point)
        , fFps(fps) {}

private:
    StateChanged onSeek(float t) override {
        const float track_t = skia_rs_skottie_layers_audio_seek_time(t, fInPoint, fOutPoint, fFps);
        fTrack->seek(track_t);
        return false;
    }

    const sk_sp<skresources::ExternalTrackAsset> fTrack;
    const float                                  fInPoint,
                                                 fOutPoint,
                                                 fFps;
};

} // namespace

sk_sp<sksg::RenderNode> AnimationBuilder::attachAudioLayer(const skjson::ObjectValue& jlayer,
                                                           LayerInfo* layer_info) const {
    const ScopedAssetRef audio_asset(this, jlayer);

    if (audio_asset) {
        const auto& jaudio = *audio_asset;
        const skjson::StringValue* name = jaudio["p"];
        const skjson::StringValue* path = jaudio["u"];
        const skjson::StringValue* id   = jaudio["id"];

        if (name && path && id) {
            auto track = fResourceProvider->loadAudioAsset(path->begin(),
                                                           name->begin(),
                                                           id  ->begin());
            if (track) {
                fCurrentAnimatorScope->push_back(
                    sk_make_sp<ForwardingPlaybackController>(std::move(track),
                                                             layer_info->fInPoint,
                                                             layer_info->fOutPoint,
                                                             fFrameRate));
            } else {
                this->log(Logger::Level::kWarning, nullptr,
                          "Could not load audio asset '%s'.", name->begin());
            }
        }
    }

    return nullptr;
}

// ============================================================================
// 2. FootageLayer.cpp
// ============================================================================

namespace {

SkMatrix image_matrix(const ImageAsset::FrameData& frame_data, const SkISize& dest_size) {
    float bounds[4] = {0, 0, 0, 0};
    if (frame_data.image) {
        const auto r = SkRect::Make(frame_data.image->bounds());
        bounds[0] = r.fLeft;
        bounds[1] = r.fTop;
        bounds[2] = r.fRight;
        bounds[3] = r.fBottom;
    }
    float fm[9];
    frame_data.matrix.get9(fm);
    float out[9];
    skia_rs_skottie_layers_footage_image_matrix(
            frame_data.image != nullptr,
            bounds,
            dest_size.width(),
            dest_size.height(),
            static_cast<int32_t>(frame_data.scaling),
            fm,
            out);
    return mat3_from_f32(out);
}

class FootageAnimator final : public Animator {
public:
    FootageAnimator(sk_sp<ImageAsset> asset,
                    sk_sp<sksg::Image> image_node,
                    sk_sp<sksg::Matrix<SkMatrix>> image_transform_node,
                    const SkISize& asset_size,
                    float time_bias, float time_scale)
        : fAsset(std::move(asset))
        , fImageNode(std::move(image_node))
        , fImageTransformNode(std::move(image_transform_node))
        , fAssetSize(asset_size)
        , fTimeBias(time_bias)
        , fTimeScale(time_scale)
        , fIsMultiframe(fAsset->isMultiFrame()) {}

    StateChanged onSeek(float t) override {
        if (!fIsMultiframe && fImageNode->getImage()) {
            return false;
        }

        const float ft = skia_rs_skottie_layers_footage_time(t, fTimeBias, fTimeScale);
        auto frame_data = fAsset->getFrameData(ft);
        const auto m = image_matrix(frame_data, fAssetSize);
        if (frame_data.image    != fImageNode->getImage() ||
            frame_data.sampling != fImageNode->getSamplingOptions() ||
            m                   != fImageTransformNode->getMatrix()) {

            fImageNode->setImage(std::move(frame_data.image));
            fImageNode->setSamplingOptions(frame_data.sampling);
            fImageTransformNode->setMatrix(m);
            return true;
        }

        return false;
    }

private:
    const sk_sp<ImageAsset>             fAsset;
    const sk_sp<sksg::Image>            fImageNode;
    const sk_sp<sksg::Matrix<SkMatrix>> fImageTransformNode;
    const SkISize                       fAssetSize;
    const float                         fTimeBias,
                                        fTimeScale;
    const bool                          fIsMultiframe;
};

} // namespace

const AnimationBuilder::FootageAssetInfo*
AnimationBuilder::loadFootageAsset(const skjson::ObjectValue& defaultJImage) const {
    const skjson::ObjectValue* jimage = &defaultJImage;
    const skjson::StringValue* slotID = defaultJImage["sid"];
    if (slotID) {
        if (!(fSlotsRoot)) {
            this->log(Logger::Level::kWarning, nullptr,
                      "Slotid found but no slots were found in the json. Using default asset.");
        } else {
            const skjson::ObjectValue* slot = (*(fSlotsRoot))[slotID->begin()];
            if (!slot) {
                this->log(Logger::Level::kWarning, nullptr,
                          "Specified slotID not found in 'slots'. Using default asset.");
            } else {
                jimage = (*slot)["p"];
            }
        }
    }

    const skjson::StringValue* name = (*jimage)["p"];
    const skjson::StringValue* path = (*jimage)["u"];
    const skjson::StringValue* id   = (*jimage)["id"];
    if (!name || !path || !id) {
        return nullptr;
    }

    const SkString res_id(id->begin());
    if (auto* cached_info = fImageAssetCache.find(res_id)) {
        return cached_info;
    }

    auto asset = fResourceProvider->loadImageAsset(path->begin(), name->begin(), id->begin());
    if (!asset && !slotID) {
        this->log(Logger::Level::kError, nullptr, "Could not load image asset: %s/%s (id: '%s').",
                  path->begin(), name->begin(), id->begin());
        return nullptr;
    }

    if (slotID) {
        asset = fSlotManager->trackImageValue(SkString(slotID->begin()), std::move(asset));
    }
    const auto size = SkISize::Make(ParseDefault<int>((*jimage)["w"], 0),
                                    ParseDefault<int>((*jimage)["h"], 0));
    return fImageAssetCache.set(res_id, { std::move(asset), size });
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachFootageAsset(const skjson::ObjectValue& jimage,
                                                             LayerInfo* layer_info) const {
    const auto* asset_info = this->loadFootageAsset(jimage);
    if (!asset_info) {
        return nullptr;
    }
    SkASSERT(asset_info->fAsset);

    auto image_node = sksg::Image::Make(nullptr);
    sk_sp<sksg::Matrix<SkMatrix>> image_transform;

    const auto requires_animator = (fFlags & Animation::Builder::kDeferImageLoading)
                                    || asset_info->fAsset->isMultiFrame();
    if (requires_animator) {
        image_transform = sksg::Matrix<SkMatrix>::Make(SkMatrix::I());
        fCurrentAnimatorScope->push_back(sk_make_sp<FootageAnimator>(asset_info->fAsset,
                                                                     image_node,
                                                                     image_transform,
                                                                     asset_info->fSize,
                                                                     -layer_info->fInPoint,
                                                                     1 / fFrameRate));
    } else {
        auto frame_data = asset_info->fAsset->getFrameData(0);
        if (!frame_data.image) {
            this->log(Logger::Level::kError, nullptr, "Could not load single-frame image asset.");
            return nullptr;
        }

        const auto m = image_matrix(frame_data, asset_info->fSize);
        if (!m.isIdentity()) {
            image_transform = sksg::Matrix<SkMatrix>::Make(m);
        }

        image_node->setImage(std::move(frame_data.image));
        image_node->setSamplingOptions(frame_data.sampling);
    }

    layer_info->fSize = SkSize::Make(asset_info->fSize);

    if (!image_transform) {
        return image_node;
    }

    return sksg::TransformEffect::Make(std::move(image_node), std::move(image_transform));
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachFootageLayer(const skjson::ObjectValue& jlayer,
                                                             LayerInfo* layer_info) const {
    const ScopedAssetRef footage_asset(this, jlayer);

    return footage_asset
        ? this->attachFootageAsset(*footage_asset, layer_info)
        : nullptr;
}

// ============================================================================
// 3. NullLayer.cpp
// ============================================================================

sk_sp<sksg::RenderNode> AnimationBuilder::attachNullLayer(const skjson::ObjectValue&,
                                                          LayerInfo*) const {
    return nullptr;
}

// ============================================================================
// 4. PrecompLayer.cpp
// ============================================================================

namespace {

class TimeRemapper final : public AnimatablePropertyContainer {
public:
    TimeRemapper(const skjson::ObjectValue& jtm, const AnimationBuilder* abuilder, float scale)
        : fScale(scale) {
        this->bind(*abuilder, jtm, fT);
    }

    float rawT() const { return fT; }
    float scale() const { return fScale; }

private:
    void onSync() override {}

    const float fScale;
    ScalarValue fT = 0;
};

class CompTimeMapper final : public Animator {
public:
    CompTimeMapper(AnimatorScope&& layer_animators,
                   sk_sp<TimeRemapper> remapper,
                   float time_bias, float time_scale)
        : fAnimators(std::move(layer_animators))
        , fRemapper(std::move(remapper))
        , fTimeBias(time_bias)
        , fTimeScale(time_scale) {}

    StateChanged onSeek(float t) override {
        float remapper_t = 0.0f;
        float remapper_scale = 1.0f;
        if (fRemapper) {
            fRemapper->seek(t);
            remapper_t = fRemapper->rawT();
            remapper_scale = fRemapper->scale();
        }
        t = skia_rs_skottie_layers_map_precomp_time(
                t, fRemapper != nullptr, remapper_t, remapper_scale, fTimeBias, fTimeScale);

        bool changed = false;
        for (const auto& anim : fAnimators) {
            changed |= anim->seek(t);
        }
        return changed;
    }

private:
    const AnimatorScope       fAnimators;
    const sk_sp<TimeRemapper> fRemapper;
    const float               fTimeBias,
                              fTimeScale;
};

} // namespace

sk_sp<sksg::RenderNode> AnimationBuilder::attachExternalPrecompLayer(
        const skjson::ObjectValue& jlayer,
        const LayerInfo& layer_info) const {

    if (!fPrecompInterceptor) {
        return nullptr;
    }

    const skjson::StringValue* id = jlayer["refId"];
    const skjson::StringValue* nm = jlayer["nm"];

    if (!id || !nm) {
        return nullptr;
    }

    auto external_layer = fPrecompInterceptor->onLoadPrecomp(id->begin(),
                                                             nm->begin(),
                                                             layer_info.fSize);
    if (!external_layer) {
        return nullptr;
    }

    class SGAdapter final : public sksg::RenderNode {
    public:
        SG_ATTRIBUTE(T, float, fCurrentT)

        SGAdapter(sk_sp<ExternalLayer> external, const SkSize& layer_size)
            : fExternal(std::move(external))
            , fSize(layer_size) {}

    private:
        SkRect onRevalidate(sksg::InvalidationController*, const SkMatrix&) override {
            return SkRect::MakeSize(fSize);
        }

        void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
            const auto local_scope =
                ScopedRenderContext(canvas, ctx).setIsolation(this->bounds(),
                                                              canvas->getTotalMatrix(),
                                                              true);
            fExternal->render(canvas, static_cast<double>(fCurrentT));
        }

        const RenderNode* onNodeAt(const SkPoint& pt) const override {
            SkASSERT(this->bounds().contains(pt.fX, pt.fY));
            return this;
        }

        const sk_sp<ExternalLayer> fExternal;
        const SkSize               fSize;
        float                      fCurrentT = 0;
    };

    class AnimatorAdapter final : public Animator {
    public:
        AnimatorAdapter(sk_sp<SGAdapter> sg_adapter, float fps)
            : fSGAdapter(std::move(sg_adapter))
            , fFps(fps) {}

    private:
        StateChanged onSeek(float t) override {
            fSGAdapter->setT(skia_rs_skottie_layers_external_precomp_time(t, fFps));
            return true;
        }

        const sk_sp<SGAdapter> fSGAdapter;
        const float            fFps;
    };

    auto sg_adapter = sk_make_sp<SGAdapter>(std::move(external_layer), layer_info.fSize);
    fCurrentAnimatorScope->push_back(sk_make_sp<AnimatorAdapter>(sg_adapter, fFrameRate));
    return sg_adapter;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachPrecompLayer(const skjson::ObjectValue& jlayer,
                                                             LayerInfo* layer_info) const {
    sk_sp<TimeRemapper> time_remapper;
    if (const skjson::ObjectValue* jtm = jlayer["tm"]) {
        time_remapper = sk_make_sp<TimeRemapper>(*jtm, this, fFrameRate);
    }

    const auto start_time   = ParseDefault<float>(jlayer["st"], 0.0f);
    const auto stretch_time = ParseDefault<float>(jlayer["sr"], 1.0f);
    const auto tm = skia_rs_skottie_layers_precomp_time_mapping(
            start_time, stretch_time, time_remapper != nullptr);

    auto parse_size = [](const skjson::ObjectValue& jl) {
        return SkSize::Make(ParseDefault<float>(jl["w"], 0.0f),
                            ParseDefault<float>(jl["h"], 0.0f));
    };
    layer_info->fSize = parse_size(jlayer);

    std::optional<AutoScope> local_scope;
    if (tm.requires_time_mapping) {
        local_scope.emplace(this);
    }

    auto precomp_layer = this->attachExternalPrecompLayer(jlayer, *layer_info);

    if (!precomp_layer) {
        const ScopedAssetRef precomp_asset(this, jlayer);
        if (precomp_asset) {
            if (layer_info->fSize.isEmpty()) {
                layer_info->fSize = parse_size(*precomp_asset);
            }

            AutoPropertyTracker apt(this, *precomp_asset, PropertyObserver::NodeType::COMPOSITION);
            precomp_layer =
                CompositionBuilder(*this, layer_info->fSize, *precomp_asset).build(*this);
        }
    }

    if (tm.requires_time_mapping) {
        auto time_mapper = sk_make_sp<CompTimeMapper>(local_scope->release(),
                                                      std::move(time_remapper),
                                                      tm.time_bias,
                                                      tm.time_scale);
        fCurrentAnimatorScope->push_back(std::move(time_mapper));
    }

    return precomp_layer;
}

// ============================================================================
// 5. SolidLayer.cpp
// ============================================================================

sk_sp<sksg::RenderNode> AnimationBuilder::attachSolidLayer(const skjson::ObjectValue& jlayer,
                                                           LayerInfo* layer_info) const {
    layer_info->fSize = SkSize::Make(ParseDefault<float>(jlayer["sw"], 0.0f),
                                     ParseDefault<float>(jlayer["sh"], 0.0f));
    const skjson::StringValue* hex_str = jlayer["sc"];
    uint32_t color = 0;
    if (!hex_str || !skia_rs_skottie_layers_parse_solid_color(
            layer_info->fSize.width(),
            layer_info->fSize.height(),
            reinterpret_cast<const uint8_t*>(hex_str->begin()),
            hex_str->size(),
            &color)) {
        this->log(Logger::Level::kError, &jlayer, "Could not parse solid layer.");
        return nullptr;
    }

    auto solid_paint = sksg::Color::Make(color);
    solid_paint->setAntiAlias(true);
    this->dispatchColorProperty(solid_paint);

    return sksg::Draw::Make(sksg::Rect::Make(SkRect::MakeSize(layer_info->fSize)),
                            std::move(solid_paint));
}

// ============================================================================
// 6. TextLayer.cpp
// ============================================================================

namespace {

SkFontStyle FontStyle(const AnimationBuilder* abuilder, const char* style) {
    const size_t len = strlen(style);
    const auto parsed = skia_rs_skottie_layers_parse_font_style(
            reinterpret_cast<const uint8_t*>(style), len);

    if (parsed.unknown_offset != std::numeric_limits<size_t>::max()) {
        SkAutoAsciiToLC lc_style(style);
        abuilder->log(Logger::Level::kWarning, nullptr,
                      "Unknown font style: %s.", lc_style.lc() + parsed.unknown_offset);
    }

    return SkFontStyle(parsed.weight,
                       parsed.width,
                       static_cast<SkFontStyle::Slant>(parsed.slant));
}

AnimationBuilder::FontInfo::VariationInstance ParseVariation(const skjson::ObjectValue* jvar) {
    AnimationBuilder::FontInfo::VariationInstance var;
    if (!jvar) {
        return var;
    }

    for (const auto& jaxis : *jvar) {
        const std::string_view key = jaxis.fKey.str();
        uint32_t tag = 0;
        const skjson::NumberValue* jval = jaxis.fValue;
        if (jval && skia_rs_skottie_layers_parse_variation_tag(
                reinterpret_cast<const uint8_t*>(key.data()), key.size(), &tag)) {
            var.push_back({
                .axis  = tag,
                .value = static_cast<float>(**jval),
            });
        }
    }
    return var;
}

} // namespace

bool AnimationBuilder::FontInfo::matches(const char family[], const char style[]) const {
    return skia_rs_skottie_layers_font_info_matches(
            reinterpret_cast<const uint8_t*>(fFamily.c_str()), fFamily.size(),
            reinterpret_cast<const uint8_t*>(fStyle.c_str()),  fStyle.size(),
            reinterpret_cast<const uint8_t*>(family),          strlen(family),
            reinterpret_cast<const uint8_t*>(style),           strlen(style));
}

void AnimationBuilder::parseFonts(const skjson::ObjectValue* jfonts,
                                  const skjson::ArrayValue* jchars) {
    const skjson::ArrayValue* jlist = jfonts
            ? static_cast<const skjson::ArrayValue*>((*jfonts)["list"])
            : nullptr;
    if (!jlist) {
        return;
    }

    for (const skjson::ObjectValue* jfont : *jlist) {
        if (!jfont) {
            continue;
        }

        const skjson::StringValue* jname   = (*jfont)["fName"];
        const skjson::StringValue* jfamily = (*jfont)["fFamily"];
        const skjson::StringValue* jstyle  = (*jfont)["fStyle"];
        const skjson::StringValue* jpath   = (*jfont)["fPath"];

        if (!jname   || !jname->size() ||
            !jfamily || !jfamily->size() ||
            !jstyle) {
            this->log(Logger::Level::kError, jfont, "Invalid font.");
            continue;
        }

        fFonts.set(SkString(jname->begin(), jname->size()),
                   {
                       SkString(jfamily->begin(), jfamily->size()),
                       SkString( jstyle->begin(),  jstyle->size()),
                       jpath ? SkString(jpath->begin(), jpath->size()) : SkString(),
                       ParseDefault((*jfont)["ascent"], 0.0f),
                       nullptr,
                       CustomFont::Builder(),
                       ParseVariation((*jfont)["fVariation"]),
                   });
    }

    bool has_comp_glyphs = false;
    if (jchars) {
        for (const skjson::ObjectValue* jchar : *jchars) {
            if (jchar && ParseDefault<int>((*jchar)["t"], 0) == 1) {
                has_comp_glyphs = true;
                break;
            }
        }
    }

    const auto prioritize_embedded_fonts =
            skia_rs_skottie_layers_prioritize_embedded_fonts(fFlags, has_comp_glyphs);

    if (jchars && prioritize_embedded_fonts && this->resolveEmbeddedTypefaces(*jchars)) {
        return;
    }

    if (this->resolveNativeTypefaces()) {
        return;
    }

    if (jchars && !prioritize_embedded_fonts) {
        this->resolveEmbeddedTypefaces(*jchars);
    }
}

bool AnimationBuilder::resolveNativeTypefaces() {
    bool has_unresolved = false;

    fFonts.foreach([&](const SkString& name, FontInfo* finfo) {
        SkASSERT(finfo);

        if (finfo->fTypeface) {
            return;
        }

        finfo->fTypeface = fResourceProvider->loadTypeface(name.c_str(), finfo->fPath.c_str());

        if (!finfo->fTypeface && fFontMgr) {
            finfo->fTypeface = fFontMgr->makeFromData(
                    fResourceProvider->loadFont(name.c_str(), finfo->fPath.c_str()));
        }

        if (!finfo->fTypeface && fFontMgr) {
            finfo->fTypeface = fFontMgr->matchFamilyStyle(finfo->fFamily.c_str(),
                                                          FontStyle(this, finfo->fStyle.c_str()));

            if (!finfo->fTypeface) {
                this->log(Logger::Level::kError, nullptr, "Could not create typeface for %s|%s.",
                          finfo->fFamily.c_str(), finfo->fStyle.c_str());
                finfo->fTypeface = fFontMgr->legacyMakeTypeface(nullptr,
                                                                FontStyle(this, finfo->fStyle.c_str()));

                has_unresolved |= !finfo->fTypeface;
            }
        }
        if (!finfo->fTypeface && !fFontMgr) {
            this->log(Logger::Level::kError, nullptr,
                      "Could not load typeface for %s|%s because no SkFontMgr provided.",
                      finfo->fFamily.c_str(), finfo->fStyle.c_str());
        }

        if (finfo->fTypeface && !finfo->fVariation.empty()) {
            sk_sp<SkTypeface> tf = finfo->fTypeface->makeClone(
                SkFontArguments().setVariationDesignPosition({
                    .coordinates     = finfo->fVariation.data(),
                    .coordinateCount = SkToInt(finfo->fVariation.size()),
                }));

            if (tf) {
                finfo->fTypeface = std::move(tf);
            }
        }
    });

    return !has_unresolved;
}

bool AnimationBuilder::resolveEmbeddedTypefaces(const skjson::ArrayValue& jchars) {
    FontInfo* current_font = nullptr;

    for (const skjson::ObjectValue* jchar : jchars) {
        if (!jchar) {
            continue;
        }

        const skjson::StringValue* jfamily = (*jchar)["fFamily"];
        const skjson::StringValue* jstyle  = (*jchar)["style"];

        if (!jfamily || !jstyle) {
            this->log(Logger::Level::kError, jchar, "Invalid glyph.");
            continue;
        }
        const auto* family = jfamily->begin();
        const auto* style  = jstyle->begin();

        if (!current_font || !current_font->matches(family, style)) {
            current_font = nullptr;
            fFonts.foreach([&](const SkString&, FontInfo* finfo) {
                if (finfo->matches(family, style)) {
                    current_font = finfo;
                }
            });
            if (!current_font) {
                this->log(Logger::Level::kError, nullptr,
                          "Font not found (%s, %s).", family, style);
                continue;
            }
        }

        if (!current_font->fCustomFontBuilder.parseGlyph(this, *jchar)) {
            this->log(Logger::Level::kError, jchar, "Invalid glyph.");
        }
    }

    bool has_unresolved = false;
    std::vector<std::unique_ptr<CustomFont>> custom_fonts;
    fFonts.foreach([&has_unresolved, &custom_fonts](const SkString&, FontInfo* finfo) {
        if (finfo->fTypeface) {
            return;
        }

        auto font = finfo->fCustomFontBuilder.detach();
        finfo->fTypeface = font->typeface();

        if (font->glyphCompCount() > 0) {
            custom_fonts.push_back(std::move(font));
        }

        has_unresolved |= !finfo->fTypeface;
    });

    if (!custom_fonts.empty()) {
        custom_fonts.shrink_to_fit();
        fCustomGlyphMapper = sk_make_sp<CustomFont::GlyphCompMapper>(std::move(custom_fonts));
    }

    return !has_unresolved;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachTextLayer(const skjson::ObjectValue& jlayer,
                                                          LayerInfo*) const {
    return this->attachDiscardableAdapter<TextAdapter>(jlayer,
                                                       this,
                                                       fFontMgr,
                                                       fCustomGlyphMapper,
                                                       fLogger,
                                                       fShapingFactory);
}

const AnimationBuilder::FontInfo* AnimationBuilder::findFont(const SkString& font_name) const {
    return fFonts.find(font_name);
}

// ============================================================================
// 7. shapelayer/Ellipse.cpp
// ============================================================================

namespace {

class EllipseGeometryAdapter final :
        public DiscardableAdapterBase<EllipseGeometryAdapter, sksg::RRect> {
public:
    EllipseGeometryAdapter(const skjson::ObjectValue& jellipse,
                           const AnimationBuilder* abuilder) {
        const uint8_t dir = skia_rs_skottie_layers_shape_direction(ParseDefault(jellipse["d"], -1));
        this->node()->setDirection(dir == 1 ? SkPathDirection::kCCW : SkPathDirection::kCW);
        this->node()->setInitialPointIndex(1);

        this->bind(*abuilder, jellipse["s"], fSize);
        this->bind(*abuilder, jellipse["p"], fPosition);
    }

private:
    void onSync() override {
        float ltrb[4];
        skia_rs_skottie_layers_centered_rect_bounds(fPosition.x, fPosition.y, fSize.x, fSize.y, ltrb);
        const auto bounds = SkRect::MakeLTRB(ltrb[0], ltrb[1], ltrb[2], ltrb[3]);
        this->node()->setRRect(SkRRect::MakeOval(bounds));
    }

    Vec2Value fSize     = {0, 0},
              fPosition = {0, 0};
};

} // namespace

sk_sp<sksg::GeometryNode> ShapeBuilder::AttachEllipseGeometry(const skjson::ObjectValue& jellipse,
                                                              const AnimationBuilder* abuilder) {
    return abuilder->attachDiscardableAdapter<EllipseGeometryAdapter>(jellipse, abuilder);
}

// ============================================================================
// 8. shapelayer/Rectangle.cpp
// ============================================================================

namespace {

class RectangleGeometryAdapter final :
        public DiscardableAdapterBase<RectangleGeometryAdapter, sksg::RRect> {
public:
    RectangleGeometryAdapter(const skjson::ObjectValue& jrect,
                             const AnimationBuilder* abuilder) {
        const uint8_t dir = skia_rs_skottie_layers_shape_direction(ParseDefault(jrect["d"], -1));
        this->node()->setDirection(dir == 1 ? SkPathDirection::kCCW : SkPathDirection::kCW);
        this->node()->setInitialPointIndex(2);

        this->bind(*abuilder, jrect["s"], fSize);
        this->bind(*abuilder, jrect["p"], fPosition);
        this->bind(*abuilder, jrect["r"], fRoundness);
    }

private:
    void onSync() override {
        float ltrb[4];
        skia_rs_skottie_layers_centered_rect_bounds(fPosition.x, fPosition.y, fSize.x, fSize.y, ltrb);
        const auto bounds = SkRect::MakeLTRB(ltrb[0], ltrb[1], ltrb[2], ltrb[3]);
        this->node()->setRRect(SkRRect::MakeRectXY(bounds, fRoundness, fRoundness));
    }

    Vec2Value   fSize      = {0, 0},
                fPosition  = {0, 0};
    ScalarValue fRoundness = 0;
};

} // namespace

sk_sp<sksg::GeometryNode> ShapeBuilder::AttachRRectGeometry(const skjson::ObjectValue& jrect,
                                                            const AnimationBuilder* abuilder) {
    return abuilder->attachDiscardableAdapter<RectangleGeometryAdapter>(jrect, abuilder);
}

// ============================================================================
// 9. shapelayer/FillStroke.cpp
// ============================================================================

namespace {

class FillStrokeAdapter final : public DiscardableAdapterBase<FillStrokeAdapter, sksg::PaintNode> {
public:
    enum class Type { kFill, kStroke };

    FillStrokeAdapter(const skjson::ObjectValue& jpaint,
                      const AnimationBuilder& abuilder,
                      sk_sp<sksg::PaintNode> paint_node,
                      sk_sp<AnimatablePropertyContainer> gradient_adapter,
                      Type type)
        : INHERITED(std::move(paint_node))
        , fShaderType(gradient_adapter ? ShaderType::kGradient : ShaderType::kColor) {

        this->attachDiscardableAdapter(std::move(gradient_adapter));
        this->bind(abuilder, jpaint["o"], fOpacity);
        this->node()->setAntiAlias(true);

        if (type == Type::kStroke) {
            this->bind(abuilder, jpaint["w"], fStrokeWidth);

            this->node()->setStyle(SkPaint::kStroke_Style);
            this->node()->setStrokeMiter(ParseDefault<SkScalar>(jpaint["ml"], 4.0f));

            static constexpr SkPaint::Join gJoins[] = {
                    SkPaint::kMiter_Join,
                    SkPaint::kRound_Join,
                    SkPaint::kBevel_Join,
            };
            this->node()->setStrokeJoin(
                    gJoins[skia_rs_skottie_layers_stroke_join(ParseDefault<size_t>(jpaint["lj"], 1))]);

            static constexpr SkPaint::Cap gCaps[] = {
                    SkPaint::kButt_Cap,
                    SkPaint::kRound_Cap,
                    SkPaint::kSquare_Cap,
            };
            this->node()->setStrokeCap(
                    gCaps[skia_rs_skottie_layers_stroke_cap(ParseDefault<size_t>(jpaint["lc"], 1))]);
        }

        if (fShaderType == ShaderType::kColor) {
            this->bind(abuilder, jpaint["c"], fColor);
        }
    }

private:
    void onSync() override {
        this->node()->setOpacity(skia_rs_skottie_layers_opacity_to_unit(fOpacity));
        this->node()->setStrokeWidth(fStrokeWidth);

        if (fShaderType == ShaderType::kColor) {
            auto* color_node = static_cast<sksg::Color*>(this->node().get());
            color_node->setColor(fColor);
        }
    }

    enum class ShaderType { kColor, kGradient };

    const ShaderType fShaderType;
    ColorValue       fColor;
    ScalarValue      fOpacity     = 100,
                     fStrokeWidth = 1;

    using INHERITED = DiscardableAdapterBase<FillStrokeAdapter, sksg::PaintNode>;
};

class DashAdapter final : public DiscardableAdapterBase<DashAdapter, sksg::DashEffect> {
public:
    DashAdapter(const skjson::ArrayValue& jdash,
                const AnimationBuilder& abuilder,
                sk_sp<sksg::GeometryNode> geo)
        : INHERITED(sksg::DashEffect::Make(std::move(geo))) {
        SkASSERT(jdash.size() > 1);

        const auto interval_count = jdash.size() - 1;
        fIntervals.resize(interval_count, 0);

        for (size_t i = 0; i < jdash.size(); ++i) {
            if (const skjson::ObjectValue* jint = jdash[i]) {
                auto* target = i < interval_count ? &fIntervals[i] : &fOffset;
                this->bind(abuilder, (*jint)["v"], target);
            }
        }
    }

private:
    void onSync() override {
        this->node()->setPhase(fOffset);
        this->node()->setIntervals(fIntervals);
    }

    std::vector<ScalarValue> fIntervals;
    ScalarValue              fOffset = 0;

    using INHERITED = DiscardableAdapterBase<DashAdapter, sksg::DashEffect>;
};

} // namespace

sk_sp<sksg::PaintNode> ShapeBuilder::AttachFill(const skjson::ObjectValue& jpaint,
                                                const AnimationBuilder* abuilder,
                                                sk_sp<sksg::PaintNode> paint_node,
                                                sk_sp<AnimatablePropertyContainer> gradient) {
    return abuilder->attachDiscardableAdapter<FillStrokeAdapter>(
            jpaint, *abuilder, std::move(paint_node), std::move(gradient),
            FillStrokeAdapter::Type::kFill);
}

sk_sp<sksg::PaintNode> ShapeBuilder::AttachStroke(const skjson::ObjectValue& jpaint,
                                                  const AnimationBuilder* abuilder,
                                                  sk_sp<sksg::PaintNode> paint_node,
                                                  sk_sp<AnimatablePropertyContainer> gradient) {
    return abuilder->attachDiscardableAdapter<FillStrokeAdapter>(
            jpaint, *abuilder, std::move(paint_node), std::move(gradient),
            FillStrokeAdapter::Type::kStroke);
}

sk_sp<sksg::PaintNode> ShapeBuilder::AttachColorFill(const skjson::ObjectValue& jpaint,
                                                     const AnimationBuilder* abuilder) {
    auto color_node  = sksg::Color::Make(SK_ColorBLACK);
    auto color_paint = AttachFill(jpaint, abuilder, color_node);
    abuilder->dispatchColorProperty(color_node);
    return color_paint;
}

sk_sp<sksg::PaintNode> ShapeBuilder::AttachColorStroke(const skjson::ObjectValue& jpaint,
                                                       const AnimationBuilder* abuilder) {
    auto color_node  = sksg::Color::Make(SK_ColorBLACK);
    auto color_paint = AttachStroke(jpaint, abuilder, color_node);
    abuilder->dispatchColorProperty(color_node);
    return color_paint;
}

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AdjustStrokeGeometry(
        const skjson::ObjectValue& jstroke,
        const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    const skjson::ArrayValue* jdash = jstroke["d"];
    if (jdash && jdash->size() > 1) {
        for (size_t i = 0; i < geos.size(); ++i) {
            geos[i] = abuilder->attachDiscardableAdapter<DashAdapter>(
                          *jdash, *abuilder, std::move(geos[i]));
        }
    }
    return std::move(geos);
}

// ============================================================================
// 10. shapelayer/Gradient.cpp
// ============================================================================

namespace {

class GradientAdapter final : public AnimatablePropertyContainer {
public:
    static sk_sp<GradientAdapter> Make(const skjson::ObjectValue& jgrad,
                                       const AnimationBuilder& abuilder) {
        const skjson::ObjectValue* jstops = jgrad["g"];
        if (!jstops) {
            return nullptr;
        }

        const auto stopCount = ParseDefault<int>((*jstops)["p"], -1);
        if (stopCount < 0) {
            return nullptr;
        }

        const auto type = (ParseDefault<int>(jgrad["t"], 1) == 1) ? Type::kLinear : Type::kRadial;
        auto gradient_node = (type == Type::kLinear)
                ? sk_sp<sksg::Gradient>(sksg::LinearGradient::Make())
                : sk_sp<sksg::Gradient>(sksg::RadialGradient::Make());

        return sk_sp<GradientAdapter>(new GradientAdapter(std::move(gradient_node),
                                                          type,
                                                          SkToSizeT(stopCount),
                                                          jgrad, *jstops, abuilder));
    }

    const sk_sp<sksg::Gradient>& node() const { return fGradient; }

private:
    enum class Type { kLinear, kRadial };

    GradientAdapter(sk_sp<sksg::Gradient> gradient,
                    Type type,
                    size_t stop_count,
                    const skjson::ObjectValue& jgrad,
                    const skjson::ObjectValue& jstops,
                    const AnimationBuilder& abuilder)
        : fGradient(std::move(gradient))
        , fType(type)
        , fStopCount(stop_count) {
        this->bind(abuilder,  jgrad["s"], fStartPoint);
        this->bind(abuilder,  jgrad["e"], fEndPoint);
        this->bind(abuilder,  jgrad["h"], fHighlightLength);
        this->bind(abuilder,  jgrad["a"], fHighlightAngle);
        this->bind(abuilder, jstops["k"], fStops);
    }

    static void ReceiveStops(void* ctx, const SkiaRsGradientColorStop* ptr, size_t count) {
        auto* out = static_cast<std::vector<sksg::Gradient::ColorStop>*>(ctx);
        out->reserve(count);
        for (size_t i = 0; i < count; ++i) {
            out->push_back({ptr[i].position, {ptr[i].r, ptr[i].g, ptr[i].b, ptr[i].a}});
        }
    }

    void onSync() override {
        switch (fType) {
        case Type::kLinear: {
            auto* grad = static_cast<sksg::LinearGradient*>(fGradient.get());
            grad->setStartPoint({fStartPoint.x, fStartPoint.y});
            grad->setEndPoint({fEndPoint.x, fEndPoint.y});
            break;
        }
        case Type::kRadial: {
            const auto rg = skia_rs_skottie_layers_radial_gradient_geom(
                    fStartPoint.x, fStartPoint.y, fEndPoint.x, fEndPoint.y,
                    fHighlightLength, fHighlightAngle);
            auto* grad = static_cast<sksg::RadialGradient*>(fGradient.get());
            grad->setStartCenter({rg.focal_x, rg.focal_y});
            grad->setEndCenter({rg.end_center_x, rg.end_center_y});
            grad->setStartRadius(0);
            grad->setEndRadius(rg.end_radius);
            break;
        }
        }

        std::vector<sksg::Gradient::ColorStop> stops;
        if (!skia_rs_skottie_layers_resolve_gradient_stops(
                fStops.data(), fStops.size(), fStopCount, &ReceiveStops, &stops)) {
            if (!fStops.empty()) {
                SkDebugf("!! Invalid gradient stop array size: %zu\n", fStops.size());
            }
            return;
        }

        stops.shrink_to_fit();
        fGradient->setColorStops(std::move(stops));
    }

    const sk_sp<sksg::Gradient> fGradient;
    const Type                  fType;
    const size_t                fStopCount;

    VectorValue  fStops;
    Vec2Value    fStartPoint = {0, 0},
                 fEndPoint   = {0, 0};
    float        fHighlightLength = 0,
                 fHighlightAngle  = 0;
};

} // namespace

sk_sp<sksg::PaintNode> ShapeBuilder::AttachGradientFill(const skjson::ObjectValue& jgrad,
                                                        const AnimationBuilder* abuilder) {
    auto adapter = GradientAdapter::Make(jgrad, *abuilder);
    return adapter
            ? AttachFill(jgrad, abuilder, sksg::ShaderPaint::Make(adapter->node()), adapter)
            : nullptr;
}

sk_sp<sksg::PaintNode> ShapeBuilder::AttachGradientStroke(const skjson::ObjectValue& jgrad,
                                                          const AnimationBuilder* abuilder) {
    auto adapter = GradientAdapter::Make(jgrad, *abuilder);
    return adapter
            ? AttachStroke(jgrad, abuilder, sksg::ShaderPaint::Make(adapter->node()), adapter)
            : nullptr;
}

// ============================================================================
// 11. shapelayer/MergePaths.cpp
// ============================================================================

sk_sp<sksg::Merge> ShapeBuilder::MergeGeometry(std::vector<sk_sp<sksg::GeometryNode>>&& geos,
                                               sksg::Merge::Mode mode) {
    std::vector<sksg::Merge::Rec> merge_recs;
    merge_recs.reserve(geos.size());

    for (auto& geo : geos) {
        merge_recs.push_back(
            {std::move(geo), merge_recs.empty() ? sksg::Merge::Mode::kMerge : mode});
    }

    return sksg::Merge::Make(std::move(merge_recs));
}

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachMergeGeometryEffect(
        const skjson::ObjectValue& jmerge, const AnimationBuilder*,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    static constexpr sksg::Merge::Mode gModes[] = {
            sksg::Merge::Mode::kMerge,
            sksg::Merge::Mode::kUnion,
            sksg::Merge::Mode::kDifference,
            sksg::Merge::Mode::kIntersect,
            sksg::Merge::Mode::kXOR,
    };

    const auto mode = gModes[skia_rs_skottie_layers_merge_mode(
            ParseDefault<size_t>(jmerge["mm"], 1))];

    std::vector<sk_sp<sksg::GeometryNode>> merged;
    merged.push_back(ShapeBuilder::MergeGeometry(std::move(geos), mode));
    return merged;
}

// ============================================================================
// 12. shapelayer/OffsetPaths.cpp
// ============================================================================

namespace {

class OffsetPathsAdapter final : public DiscardableAdapterBase<OffsetPathsAdapter,
                                                               sksg::OffsetEffect> {
public:
    OffsetPathsAdapter(const skjson::ObjectValue& joffset,
                       const AnimationBuilder& abuilder,
                       sk_sp<sksg::GeometryNode> child)
        : INHERITED(sksg::OffsetEffect::Make(std::move(child))) {
        static constexpr SkPaint::Join gJoinMap[] = {
                SkPaint::kMiter_Join,
                SkPaint::kRound_Join,
                SkPaint::kBevel_Join,
        };
        const uint8_t join_idx =
                skia_rs_skottie_layers_offset_join(ParseDefault<int>(joffset["lj"], 1));
        this->node()->setJoin(gJoinMap[join_idx]);

        this->bind(abuilder, joffset["a" ], fAmount);
        this->bind(abuilder, joffset["ml"], fMiterLimit);
    }

private:
    void onSync() override {
        this->node()->setOffset(fAmount);
        this->node()->setMiterLimit(fMiterLimit);
    }

    ScalarValue fAmount     = 0,
                fMiterLimit = 0;

    using INHERITED = DiscardableAdapterBase<OffsetPathsAdapter, sksg::OffsetEffect>;
};

} // namespace

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachOffsetGeometryEffect(
        const skjson::ObjectValue& jround, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    std::vector<sk_sp<sksg::GeometryNode>> offsetted;
    offsetted.reserve(geos.size());

    for (auto& g : geos) {
        offsetted.push_back(abuilder->attachDiscardableAdapter<OffsetPathsAdapter>(
                jround, *abuilder, std::move(g)));
    }
    return offsetted;
}

// ============================================================================
// 13. shapelayer/Polystar.cpp
// ============================================================================

namespace {

class PolystarGeometryAdapter final :
        public DiscardableAdapterBase<PolystarGeometryAdapter, sksg::Path> {
public:
    PolystarGeometryAdapter(const skjson::ObjectValue& jstar,
                            const AnimationBuilder* abuilder, uint8_t star_type)
        : fType(star_type) {
        this->bind(*abuilder, jstar["pt"], fPointCount);
        this->bind(*abuilder, jstar["p" ], fPosition);
        this->bind(*abuilder, jstar["r" ], fRotation);
        this->bind(*abuilder, jstar["ir"], fInnerRadius);
        this->bind(*abuilder, jstar["or"], fOuterRadius);
        this->bind(*abuilder, jstar["is"], fInnerRoundness);
        this->bind(*abuilder, jstar["os"], fOuterRoundness);
    }

private:
    static void BuildPolyPath(void* ctx, const float (*pts)[2], size_t count) {
        auto* poly = static_cast<SkPathBuilder*>(ctx);
        if (count == 0) {
            return;
        }
        poly->incReserve(static_cast<int>(count));
        poly->moveTo(pts[0][0], pts[0][1]);
        for (size_t i = 1; i < count; ++i) {
            poly->lineTo(pts[i][0], pts[i][1]);
        }
        poly->close();
    }

    void onSync() override {
        SkPathBuilder poly;
        skia_rs_skottie_layers_generate_polystar(
                fType, fPointCount, fPosition.x, fPosition.y, fRotation,
                fInnerRadius, fOuterRadius, &BuildPolyPath, &poly);
        this->node()->setPath(poly.detach());
    }

    const uint8_t fType;
    Vec2Value     fPosition       = {0, 0};
    ScalarValue   fPointCount     = 0,
                  fRotation       = 0,
                  fInnerRadius    = 0,
                  fOuterRadius    = 0,
                  fInnerRoundness = 0,
                  fOuterRoundness = 0;
};

} // namespace

sk_sp<sksg::GeometryNode> ShapeBuilder::AttachPolystarGeometry(const skjson::ObjectValue& jstar,
                                                               const AnimationBuilder* abuilder) {
    uint8_t star_type = 0;
    if (!skia_rs_skottie_layers_polystar_type(ParseDefault<size_t>(jstar["sy"], 0), &star_type)) {
        abuilder->log(Logger::Level::kError, &jstar, "Unknown polystar type.");
        return nullptr;
    }
    return abuilder->attachDiscardableAdapter<PolystarGeometryAdapter>(jstar, abuilder, star_type);
}

// ============================================================================
// 14. shapelayer/PuckerBloat.cpp
// ============================================================================

namespace {

class PuckerBloatEffect final : public sksg::GeometryEffect {
public:
    explicit PuckerBloatEffect(sk_sp<sksg::GeometryNode> geo) : INHERITED({std::move(geo)}) {}

    SG_ATTRIBUTE(Amount, float, fAmount)

private:
    static void ApplyCmds(void* ctx, const SkiaRsPuckerOutCmd* cmds, size_t count) {
        auto* builder = static_cast<SkPathBuilder*>(ctx);
        for (size_t i = 0; i < count; ++i) {
            switch (cmds[i].cmd) {
                case 0:
                    builder->moveTo(cmds[i].p0[0], cmds[i].p0[1]);
                    break;
                case 1:
                    builder->cubicTo(cmds[i].p0[0], cmds[i].p0[1],
                                     cmds[i].p1[0], cmds[i].p1[1],
                                     cmds[i].p2[0], cmds[i].p2[1]);
                    break;
                case 2:
                    builder->close();
                    break;
                default:
                    break;
            }
        }
    }

    SkPath onRevalidateEffect(const sk_sp<GeometryNode>& geo, const SkMatrix&) override {
        const auto input = geo->asPath();
        if (skia_rs_skottie_layers_pucker_bloat_is_noop(fAmount)) {
            return input;
        }

        const auto input_bounds = input.computeTightBounds();
        const float cx = input_bounds.centerX();
        const float cy = input_bounds.centerY();

        std::vector<SkiaRsPuckerPathVerb> verbs;
        SkPath::Iter iter(input, true);
        while (auto rec = iter.next()) {
            SkiaRsPuckerPathVerb v{};
            switch (rec->fVerb) {
                case SkPathVerb::kMove:  v.verb = 0; break;
                case SkPathVerb::kLine:  v.verb = 1; break;
                case SkPathVerb::kQuad:  v.verb = 2; break;
                case SkPathVerb::kConic: v.verb = 3; break;
                case SkPathVerb::kCubic: v.verb = 4; break;
                case SkPathVerb::kClose: v.verb = 5; break;
            }
            const size_t npts = std::min<size_t>(rec->fPoints.size(), 4);
            for (size_t i = 0; i < npts; ++i) {
                v.pts[i][0] = rec->fPoints[i].fX;
                v.pts[i][1] = rec->fPoints[i].fY;
            }
            verbs.push_back(v);
        }

        SkPathBuilder builder;
        skia_rs_skottie_layers_pucker_bloat_transform(
                fAmount, cx, cy, verbs.data(), verbs.size(), &ApplyCmds, &builder);
        return builder.detach();
    }

    float fAmount = 0;
    using INHERITED = sksg::GeometryEffect;
};

class PuckerBloatAdapter final : public DiscardableAdapterBase<PuckerBloatAdapter,
                                                               PuckerBloatEffect> {
public:
    PuckerBloatAdapter(const skjson::ObjectValue& joffset,
                       const AnimationBuilder& abuilder,
                       sk_sp<sksg::GeometryNode> child)
        : INHERITED(sk_make_sp<PuckerBloatEffect>(std::move(child))) {
        this->bind(abuilder, joffset["a"], fAmount);
    }

private:
    void onSync() override {
        this->node()->setAmount(skia_rs_skottie_layers_pucker_bloat_amount(fAmount));
    }

    ScalarValue fAmount = 0;
    using INHERITED = DiscardableAdapterBase<PuckerBloatAdapter, PuckerBloatEffect>;
};

} // namespace

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachPuckerBloatGeometryEffect(
        const skjson::ObjectValue& jround, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    std::vector<sk_sp<sksg::GeometryNode>> bloated;
    bloated.reserve(geos.size());

    for (auto& g : geos) {
        bloated.push_back(abuilder->attachDiscardableAdapter<PuckerBloatAdapter>(
                jround, *abuilder, std::move(g)));
    }
    return bloated;
}

// ============================================================================
// 15. shapelayer/Repeater.cpp
// ============================================================================

namespace {

class RepeaterRenderNode final : public sksg::CustomRenderNode {
public:
    RepeaterRenderNode(std::vector<sk_sp<RenderNode>>&& children, uint8_t mode)
        : INHERITED(std::move(children))
        , fMode(mode) {}

    SG_ATTRIBUTE(Count       , size_t, fCount       )
    SG_ATTRIBUTE(Offset      , float , fOffset      )
    SG_ATTRIBUTE(AnchorPoint , SkV2  , fAnchorPoint )
    SG_ATTRIBUTE(Position    , SkV2  , fPosition    )
    SG_ATTRIBUTE(Scale       , SkV2  , fScale       )
    SG_ATTRIBUTE(Rotation    , float , fRotation    )
    SG_ATTRIBUTE(StartOpacity, float , fStartOpacity)
    SG_ATTRIBUTE(EndOpacity  , float , fEndOpacity  )

private:
    const RenderNode* onNodeAt(const SkPoint&) const override { return nullptr; }

    SkMatrix instanceTransform(size_t i) const {
        float m[9];
        skia_rs_skottie_layers_repeater_instance_matrix(
                fOffset, fAnchorPoint.x, fAnchorPoint.y, fPosition.x, fPosition.y,
                fScale.x, fScale.y, fRotation, i, m);
        return mat3_from_f32(m);
    }

    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        fChildrenBounds = SkRect::MakeEmpty();
        for (const auto& child : this->children()) {
            fChildrenBounds.join(child->revalidate(ic, ctm));
        }

        auto bounds = SkRect::MakeEmpty();
        for (size_t i = 0; i < fCount; ++i) {
            bounds.join(this->instanceTransform(i).mapRect(fChildrenBounds));
        }
        return bounds;
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        for (size_t i = 0; i < fCount; ++i) {
            const auto step = skia_rs_skottie_layers_repeater_render_step(
                    fCount, fMode, fStartOpacity, fEndOpacity, i);
            if (step.opacity <= 0) {
                continue;
            }

            SkAutoCanvasRestore acr(canvas, true);
            canvas->concat(this->instanceTransform(step.render_index));

            const auto& children = this->children();
            const auto local_ctx = ScopedRenderContext(canvas, ctx)
                                        .modulateOpacity(step.opacity)
                                        .setIsolation(fChildrenBounds,
                                                      canvas->getTotalMatrix(),
                                                      children.size() > 1);
            for (const auto& child : children) {
                child->render(canvas, local_ctx);
            }
        }
    }

    const uint8_t fMode;
    SkRect        fChildrenBounds = SkRect::MakeEmpty();
    size_t        fCount          = 0;
    float         fOffset         = 0,
                  fRotation       = 0,
                  fStartOpacity   = 1,
                  fEndOpacity     = 1;
    SkV2          fAnchorPoint    = {0, 0},
                  fPosition       = {0, 0},
                  fScale          = {1, 1};

    using INHERITED = sksg::CustomRenderNode;
};

class RepeaterAdapter final : public DiscardableAdapterBase<RepeaterAdapter, RepeaterRenderNode> {
public:
    RepeaterAdapter(const skjson::ObjectValue& jrepeater,
                    const skjson::ObjectValue& jtransform,
                    const AnimationBuilder& abuilder,
                    std::vector<sk_sp<sksg::RenderNode>>&& draws)
        : INHERITED(sk_make_sp<RepeaterRenderNode>(
                std::move(draws),
                skia_rs_skottie_layers_repeater_mode(ParseDefault(jrepeater["m"], 1)))) {
        this->bind(abuilder, jrepeater["c"], fCount);
        this->bind(abuilder, jrepeater["o"], fOffset);

        this->bind(abuilder, jtransform["a" ], fAnchorPoint);
        this->bind(abuilder, jtransform["p" ], fPosition);
        this->bind(abuilder, jtransform["s" ], fScale);
        this->bind(abuilder, jtransform["r" ], fRotation);
        this->bind(abuilder, jtransform["so"], fStartOpacity);
        this->bind(abuilder, jtransform["eo"], fEndOpacity);
    }

private:
    void onSync() override {
        const auto p = skia_rs_skottie_layers_sync_repeater(
                fCount, fOffset, fAnchorPoint.x, fAnchorPoint.y,
                fPosition.x, fPosition.y, fScale.x, fScale.y,
                fRotation, fStartOpacity, fEndOpacity);
        this->node()->setCount(p.count);
        this->node()->setOffset(p.offset);
        this->node()->setAnchorPoint({p.anchor_point[0], p.anchor_point[1]});
        this->node()->setPosition({p.position[0], p.position[1]});
        this->node()->setScale({p.scale[0], p.scale[1]});
        this->node()->setRotation(p.rotation);
        this->node()->setStartOpacity(p.start_opacity);
        this->node()->setEndOpacity(p.end_opacity);
    }

    ScalarValue fCount        = 0,
                fOffset       = 0;
    Vec2Value   fAnchorPoint  = {0, 0},
                fPosition     = {0, 0},
                fScale        = {100, 100};
    ScalarValue fRotation     = 0,
                fStartOpacity = 100,
                fEndOpacity   = 100;

    using INHERITED = DiscardableAdapterBase<RepeaterAdapter, RepeaterRenderNode>;
};

} // namespace

std::vector<sk_sp<sksg::RenderNode>> ShapeBuilder::AttachRepeaterDrawEffect(
        const skjson::ObjectValue& jrepeater,
        const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::RenderNode>>&& draws) {
    std::vector<sk_sp<sksg::RenderNode>> repeater_draws;

    if (const skjson::ObjectValue* jtransform = jrepeater["tr"]) {
        std::reverse(draws.begin(), draws.end());

        repeater_draws.reserve(1);
        repeater_draws.push_back(
                abuilder->attachDiscardableAdapter<RepeaterAdapter>(
                        jrepeater, *jtransform, *abuilder, std::move(draws)));
    } else {
        repeater_draws = std::move(draws);
    }

    return repeater_draws;
}

// ============================================================================
// 16. shapelayer/RoundCorners.cpp
// ============================================================================

namespace {

class RoundCornersAdapter final : public DiscardableAdapterBase<RoundCornersAdapter,
                                                                sksg::RoundEffect> {
public:
    RoundCornersAdapter(const skjson::ObjectValue& jround,
                        const AnimationBuilder& abuilder,
                        sk_sp<sksg::GeometryNode> child)
        : INHERITED(sksg::RoundEffect::Make(std::move(child))) {
        this->bind(abuilder, jround["r"], fRadius);
    }

private:
    void onSync() override {
        this->node()->setRadius(fRadius);
    }

    ScalarValue fRadius = 0;
    using INHERITED = DiscardableAdapterBase<RoundCornersAdapter, sksg::RoundEffect>;
};

} // namespace

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachRoundGeometryEffect(
        const skjson::ObjectValue& jround, const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    std::vector<sk_sp<sksg::GeometryNode>> rounded;
    rounded.reserve(geos.size());

    for (auto& g : geos) {
        rounded.push_back(abuilder->attachDiscardableAdapter<RoundCornersAdapter>(
                jround, *abuilder, std::move(g)));
    }
    return rounded;
}

// ============================================================================
// 17. shapelayer/TrimPaths.cpp
// ============================================================================

namespace {

class TrimEffectAdapter final : public DiscardableAdapterBase<TrimEffectAdapter, sksg::TrimEffect> {
public:
    TrimEffectAdapter(const skjson::ObjectValue& jtrim,
                      const AnimationBuilder& abuilder,
                      sk_sp<sksg::GeometryNode> child)
        : INHERITED(sksg::TrimEffect::Make(std::move(child))) {
        this->bind(abuilder, jtrim["s"], &fStart);
        this->bind(abuilder, jtrim["e"], &fEnd);
        this->bind(abuilder, jtrim["o"], &fOffset);
    }

private:
    void onSync() override {
        const auto tp = skia_rs_skottie_layers_trim_params(fStart, fEnd, fOffset);
        this->node()->setStart(tp.start_t);
        this->node()->setStop(tp.stop_t);
        this->node()->setMode(tp.inverted ? SkTrimPathEffect::Mode::kInverted
                                          : SkTrimPathEffect::Mode::kNormal);
    }

    ScalarValue fStart  =   0,
                fEnd    = 100,
                fOffset =   0;

    using INHERITED = DiscardableAdapterBase<TrimEffectAdapter, sksg::TrimEffect>;
};

} // namespace

std::vector<sk_sp<sksg::GeometryNode>> ShapeBuilder::AttachTrimGeometryEffect(
        const skjson::ObjectValue& jtrim,
        const AnimationBuilder* abuilder,
        std::vector<sk_sp<sksg::GeometryNode>>&& geos) {
    const uint8_t mode = skia_rs_skottie_layers_trim_mode(ParseDefault<size_t>(jtrim["m"], 1));

    std::vector<sk_sp<sksg::GeometryNode>> inputs;
    if (mode == 1) {
        inputs.push_back(ShapeBuilder::MergeGeometry(std::move(geos), sksg::Merge::Mode::kMerge));
    } else {
        inputs = std::move(geos);
    }

    std::vector<sk_sp<sksg::GeometryNode>> trimmed;
    trimmed.reserve(inputs.size());
    for (const auto& i : inputs) {
        trimmed.push_back(abuilder->attachDiscardableAdapter<TrimEffectAdapter>(jtrim, *abuilder, i));
    }
    return trimmed;
}

// ============================================================================
// 18. shapelayer/ShapeLayer.cpp
// ============================================================================

namespace {

using GeometryAttacherT = sk_sp<sksg::GeometryNode> (*)(const skjson::ObjectValue&,
                                                        const AnimationBuilder*);
static constexpr auto gGeometryAttachers = std::to_array<GeometryAttacherT>({
        ShapeBuilder::AttachPathGeometry,
        ShapeBuilder::AttachRRectGeometry,
        ShapeBuilder::AttachEllipseGeometry,
        ShapeBuilder::AttachPolystarGeometry,
});

using GeometryEffectAttacherT =
    std::vector<sk_sp<sksg::GeometryNode>> (*)(const skjson::ObjectValue&,
                                               const AnimationBuilder*,
                                               std::vector<sk_sp<sksg::GeometryNode>>&&);
static constexpr auto gGeometryEffectAttachers = std::to_array<GeometryEffectAttacherT>({
        ShapeBuilder::AttachMergeGeometryEffect,
        ShapeBuilder::AttachTrimGeometryEffect,
        ShapeBuilder::AttachRoundGeometryEffect,
        ShapeBuilder::AttachOffsetGeometryEffect,
        ShapeBuilder::AttachPuckerBloatGeometryEffect,
});

using PaintAttacherT = sk_sp<sksg::PaintNode> (*)(const skjson::ObjectValue&,
                                                  const AnimationBuilder*);
static constexpr auto gPaintAttachers = std::to_array<PaintAttacherT>({
        ShapeBuilder::AttachColorFill,
        ShapeBuilder::AttachColorStroke,
        ShapeBuilder::AttachGradientFill,
        ShapeBuilder::AttachGradientStroke,
});

static constexpr auto gPaintGeometryAdjusters = std::to_array<GeometryEffectAttacherT>({
        nullptr,
        ShapeBuilder::AdjustStrokeGeometry,
        nullptr,
        ShapeBuilder::AdjustStrokeGeometry,
});
static_assert(std::size(gPaintGeometryAdjusters) == std::size(gPaintAttachers), "");

using DrawEffectAttacherT =
    std::vector<sk_sp<sksg::RenderNode>> (*)(const skjson::ObjectValue&,
                                             const AnimationBuilder*,
                                             std::vector<sk_sp<sksg::RenderNode>>&&);
static constexpr auto gDrawEffectAttachers = std::to_array<DrawEffectAttacherT>({
        ShapeBuilder::AttachRepeaterDrawEffect,
});

struct GeometryEffectRec {
    const skjson::ObjectValue& fJson;
    GeometryEffectAttacherT    fAttach;
};

sk_sp<sksg::GeometryNode> AdjustGeometryFillRule(sk_sp<sksg::GeometryNode> geo,
                                                 const skjson::ObjectValue& jpaint) {
    static constexpr SkPathFillType gFillTypes[] = {
            SkPathFillType::kWinding,
            SkPathFillType::kEvenOdd,
    };
    const SkPathFillType ft =
            gFillTypes[skia_rs_skottie_layers_fill_type(ParseDefault<size_t>(jpaint["r"], 1))];
    return ft == SkPathFillType::kDefault
        ? geo
        : sksg::FillTypeOverride::Make(std::move(geo), ft);
}

} // namespace

sk_sp<sksg::GeometryNode> ShapeBuilder::AttachPathGeometry(const skjson::ObjectValue& jpath,
                                                           const AnimationBuilder* abuilder) {
    return abuilder->attachPath(jpath["ks"]);
}

struct AnimationBuilder::AttachShapeContext {
    AttachShapeContext(std::vector<sk_sp<sksg::GeometryNode>>* geos,
                       std::vector<GeometryEffectRec>* effects,
                       size_t committedAnimators)
        : fGeometryStack(geos)
        , fGeometryEffectStack(effects)
        , fCommittedAnimators(committedAnimators) {}

    std::vector<sk_sp<sksg::GeometryNode>>* fGeometryStack;
    std::vector<GeometryEffectRec>*         fGeometryEffectStack;
    size_t                                  fCommittedAnimators;
};

sk_sp<sksg::RenderNode> AnimationBuilder::attachShape(const skjson::ArrayValue* jshape,
                                                      AttachShapeContext* ctx,
                                                      bool suppress_draws) const {
    if (!jshape) {
        return nullptr;
    }

    SkDEBUGCODE(const auto initialGeometryEffects = ctx->fGeometryEffectStack->size();)
    const skjson::ObjectValue* jtransform = nullptr;

    struct ShapeRec {
        const skjson::ObjectValue& fJson;
        SkiaRsShapeDispatchInfo    fInfo;
        bool                       fSuppressed;
    };

    std::vector<ShapeRec> recs;
    for (size_t i = 0; i < jshape->size(); ++i) {
        const skjson::ObjectValue* shape = (*jshape)[jshape->size() - 1 - i];
        if (!shape) continue;

        const skjson::StringValue* type = (*shape)["ty"];
        SkiaRsShapeDispatchInfo info{};
        if (type) {
            info = skia_rs_skottie_layers_find_shape_info(
                    reinterpret_cast<const uint8_t*>(type->begin()), type->size());
        }
        if (!info.found) {
            this->log(Logger::Level::kError, &(*shape)["ty"], "Unknown shape.");
            continue;
        }

        if (ParseDefault<bool>((*shape)["hd"], false)) {
            continue;
        }

        recs.push_back({ *shape, info, suppress_draws });
        suppress_draws |= (info.flags & 0x01) != 0;

        if (info.kind == 4) { // kTransform
            jtransform = shape;
        } else if (info.kind == 1) { // kGeometryEffect
            SkASSERT(info.attacher_index < std::size(gGeometryEffectAttachers));
            ctx->fGeometryEffectStack->push_back(
                { *shape, gGeometryEffectAttachers[info.attacher_index] });
        }
    }

    std::vector<sk_sp<sksg::GeometryNode>> geos;
    std::vector<sk_sp<sksg::RenderNode  >> draws;

    const auto add_draw = [this, &draws](sk_sp<sksg::RenderNode> draw, const ShapeRec& rec) {
        draws.push_back(this->attachBlendMode(rec.fJson, std::move(draw)));
    };

    for (auto rec = recs.rbegin(); rec != recs.rend(); ++rec) {
        const AutoPropertyTracker apt(this, rec->fJson, PropertyObserver::NodeType::OTHER);

        switch (rec->fInfo.kind) {
        case 0: { // kGeometry
            SkASSERT(rec->fInfo.attacher_index < std::size(gGeometryAttachers));
            if (auto geo = gGeometryAttachers[rec->fInfo.attacher_index](rec->fJson, this)) {
                geos.push_back(std::move(geo));
            }
        } break;
        case 1: { // kGeometryEffect
            SkASSERT(rec->fInfo.attacher_index < std::size(gGeometryEffectAttachers));
            if (!geos.empty()) {
                geos = gGeometryEffectAttachers[rec->fInfo.attacher_index](rec->fJson,
                                                                           this,
                                                                           std::move(geos));
            }
            ctx->fGeometryEffectStack->pop_back();
        } break;
        case 3: { // kGroup
            AttachShapeContext groupShapeCtx(&geos,
                                             ctx->fGeometryEffectStack,
                                             ctx->fCommittedAnimators);
            if (auto subgroup =
                this->attachShape(rec->fJson["it"], &groupShapeCtx, rec->fSuppressed)) {
                add_draw(std::move(subgroup), *rec);
                ctx->fCommittedAnimators = groupShapeCtx.fCommittedAnimators;
            }
        } break;
        case 2: { // kPaint
            SkASSERT(rec->fInfo.attacher_index < std::size(gPaintAttachers));
            auto paint = gPaintAttachers[rec->fInfo.attacher_index](rec->fJson, this);
            if (!paint || geos.empty() || rec->fSuppressed)
                break;

            auto drawGeos = geos;
            for (auto it = ctx->fGeometryEffectStack->rbegin();
                 it != ctx->fGeometryEffectStack->rend(); ++it) {
                drawGeos = it->fAttach(it->fJson, this, std::move(drawGeos));
            }

            if (const auto adjuster = gPaintGeometryAdjusters[rec->fInfo.attacher_index]) {
                drawGeos = adjuster(rec->fJson, this, std::move(drawGeos));
            }

            auto geo = drawGeos.size() > 1
                ? ShapeBuilder::MergeGeometry(std::move(drawGeos), sksg::Merge::Mode::kMerge)
                : drawGeos[0];
            SkASSERT(geo);

            geo = AdjustGeometryFillRule(std::move(geo), rec->fJson);
            add_draw(sksg::Draw::Make(std::move(geo), std::move(paint)), *rec);
            ctx->fCommittedAnimators = fCurrentAnimatorScope->size();
        } break;
        case 5: { // kDrawEffect
            SkASSERT(rec->fInfo.attacher_index < std::size(gDrawEffectAttachers));
            if (!draws.empty()) {
                draws = gDrawEffectAttachers[rec->fInfo.attacher_index](rec->fJson,
                                                                        this,
                                                                        std::move(draws));
                ctx->fCommittedAnimators = fCurrentAnimatorScope->size();
            }
        } break;
        default:
            break;
        }
    }

    SkASSERT(ctx->fGeometryEffectStack->size() == initialGeometryEffects);

    sk_sp<sksg::RenderNode> shape_wrapper;
    if (draws.size() == 1) {
        shape_wrapper = std::move(draws.front());
    } else if (!draws.empty()) {
        std::reverse(draws.begin(), draws.end());
        draws.shrink_to_fit();
        shape_wrapper = sksg::Group::Make(std::move(draws));
    }

    sk_sp<sksg::Transform> shape_transform;
    if (jtransform) {
        const AutoPropertyTracker apt(this, *jtransform, PropertyObserver::NodeType::OTHER);
        AutoScope ascope(this);

        if ((shape_transform = this->attachMatrix2D(*jtransform, nullptr))) {
            shape_wrapper = sksg::TransformEffect::Make(std::move(shape_wrapper), shape_transform);
        }
        shape_wrapper = this->attachOpacity(*jtransform, std::move(shape_wrapper));

        auto local_scope = ascope.release();
        fCurrentAnimatorScope->insert(fCurrentAnimatorScope->begin() + ctx->fCommittedAnimators,
                                      std::make_move_iterator(local_scope.begin()),
                                      std::make_move_iterator(local_scope.end()));
        ctx->fCommittedAnimators += local_scope.size();
    }

    for (auto& geo : geos) {
        ctx->fGeometryStack->push_back(shape_transform
            ? sksg::GeometryTransform::Make(std::move(geo), shape_transform)
            : std::move(geo));
    }

    return shape_wrapper;
}

sk_sp<sksg::RenderNode> AnimationBuilder::attachShapeLayer(const skjson::ObjectValue& layer,
                                                           LayerInfo*) const {
    std::vector<sk_sp<sksg::GeometryNode>> geometryStack;
    std::vector<GeometryEffectRec> geometryEffectStack;
    AttachShapeContext shapeCtx(&geometryStack, &geometryEffectStack,
                                fCurrentAnimatorScope->size());
    auto shapeNode = this->attachShape(layer["shapes"], &shapeCtx);

    SkASSERT(shapeCtx.fCommittedAnimators <= fCurrentAnimatorScope->size());
    fCurrentAnimatorScope->resize(shapeCtx.fCommittedAnimators);
    return shapeNode;
}

// ============================================================================
// 19. text/Font.cpp
// ============================================================================

bool CustomFont::Builder::parseGlyph(const AnimationBuilder* abuilder,
                                     const skjson::ObjectValue& jchar) {
    const skjson::StringValue* jch   = jchar["ch"];
    const skjson::ObjectValue* jdata = jchar["data"];
    if (!jch || !jdata) {
        return false;
    }

    SkGlyphID glyph_id = 0;
    if (!skia_rs_skottie_layers_parse_glyph_codepoint(
            reinterpret_cast<const uint8_t*>(jch->begin()), jch->size(), &glyph_id)) {
        return false;
    }

    const float advance = skia_rs_skottie_layers_normalize_glyph_advance(
            ParseDefault(jchar["w"], 0.0f));

    SkSize glyph_size;
    if (auto comp_node = ParseGlyphComp(abuilder, *jdata, &glyph_size)) {
        const auto glyph_bounds = SkRect::MakeLTRB(0, -glyph_size.fHeight, glyph_size.fWidth, 0);
        fCustomBuilder.setGlyph(glyph_id, advance, SkPath::Rect(glyph_bounds));
        fGlyphComps.set(glyph_id, std::move(comp_node));
        return true;
    }

    SkPath path;
    if (!ParseGlyphPath(abuilder, *jdata, &path)) {
        return false;
    }

    static constexpr float kPtScale = 0.01f;
    path = path.makeTransform(SkMatrix::Scale(kPtScale, kPtScale));
    fCustomBuilder.setGlyph(glyph_id, advance, path);
    return true;
}

bool CustomFont::Builder::ParseGlyphPath(const AnimationBuilder* abuilder,
                                         const skjson::ObjectValue& jdata,
                                         SkPath* path) {
    const skjson::ArrayValue* jshapes = jdata["shapes"];
    if (!jshapes) {
        return true;
    }

    SkPathBuilder builder;
    for (const skjson::ObjectValue* jgrp : *jshapes) {
        if (!jgrp) {
            return false;
        }

        const skjson::ArrayValue* jit = (*jgrp)["it"];
        if (!jit) {
            return false;
        }

        for (const skjson::ObjectValue* jshape : *jit) {
            if (!jshape) {
                return false;
            }

            AnimationBuilder::AutoScope ascope(abuilder);
            auto path_node = abuilder->attachPath((*jshape)["ks"]);
            auto animators = ascope.release();

            if (!path_node || !animators.empty()) {
                return false;
            }

            builder.addPath(path_node->getPath());
        }
    }
    *path = builder.detach();
    return true;
}

sk_sp<sksg::RenderNode> CustomFont::Builder::ParseGlyphComp(const AnimationBuilder* abuilder,
                                                            const skjson::ObjectValue& jdata,
                                                            SkSize* glyph_size) {
    LayerInfo linfo{
        ParseDefault<SkString>(jdata["nm"], SkString()),
        {0, 0},
        ParseDefault<float>(jdata["ip"], 0.0f),
        ParseDefault<float>(jdata["op"], 0.0f)
    };

    if (!skia_rs_skottie_layers_is_comp_glyph(linfo.fInPoint, linfo.fOutPoint)) {
        return nullptr;
    }

    auto comp_node = abuilder->attachPrecompLayer(jdata, &linfo);

    float sz[2], ltrb[4];
    skia_rs_skottie_layers_glyph_comp_bounds(linfo.fSize.fWidth, linfo.fSize.fHeight, sz, ltrb);
    *glyph_size = {sz[0], sz[1]};

    static constexpr float kPtScale = 0.01f;
    sk_sp<sksg::Transform> glyph_transform =
            sksg::Matrix<SkMatrix>::Make(SkMatrix::Scale(kPtScale, kPtScale));

    if (const skjson::ObjectValue* jtransform = jdata["ks"]) {
        glyph_transform = abuilder->attachMatrix2D(*jtransform, std::move(glyph_transform));
    }

    return sksg::TransformEffect::Make(abuilder->attachPrecompLayer(jdata, &linfo),
                                       std::move(glyph_transform));
}

std::unique_ptr<CustomFont> CustomFont::Builder::detach() {
    return std::unique_ptr<CustomFont>(new CustomFont(std::move(fGlyphComps),
                                                      fCustomBuilder.detach()));
}

CustomFont::CustomFont(GlyphCompMap&& glyph_comps, sk_sp<SkTypeface> tf)
    : fGlyphComps(std::move(glyph_comps))
    , fTypeface(std::move(tf)) {}

CustomFont::~CustomFont() = default;

sk_sp<sksg::RenderNode> CustomFont::GlyphCompMapper::getGlyphComp(const SkTypeface* tf,
                                                                  SkGlyphID gid) const {
    for (const auto& font : fFonts) {
        if (font->typeface().get() == tf) {
            auto* comp_node = font->fGlyphComps.find(gid);
            return comp_node ? *comp_node : nullptr;
        }
    }
    return nullptr;
}

// ============================================================================
// 20. text/RangeSelector.cpp
// ============================================================================

namespace {

template <typename T, typename TArray>
T ParseRangeEnum(const TArray& arr, const skjson::Value& jenum,
                 const AnimationBuilder* abuilder, const char* warn_name) {
    const auto idx = ParseDefault<int>(jenum, 1);
    bool should_warn = false;
    const size_t pos = skia_rs_skottie_layers_parse_range_enum(idx, std::size(arr), &should_warn);
    if (should_warn) {
        abuilder->log(Logger::Level::kWarning, nullptr,
                      "Ignoring unknown range selector %s '%d'", warn_name, idx);
    }
    return arr[pos];
}

} // namespace

sk_sp<RangeSelector> RangeSelector::Make(const skjson::ObjectValue* jrange,
                                         const AnimationBuilder* abuilder,
                                         AnimatablePropertyContainer* acontainer) {
    if (!jrange) {
        return nullptr;
    }

    enum : int32_t {
        kRange_SelectorType = 0,
    };

    const auto type = ParseDefault<int>((*jrange)["t"], kRange_SelectorType);
    if (type != kRange_SelectorType) {
        abuilder->log(Logger::Level::kWarning, nullptr,
                      "Ignoring unsupported selector type '%d'", type);
        return nullptr;
    }

    static constexpr Units gUnitMap[] = {
        Units::kPercentage,
        Units::kIndex,
    };
    static constexpr Domain gDomainMap[] = {
        Domain::kChars,
        Domain::kCharsExcludingSpaces,
        Domain::kWords,
        Domain::kLines,
    };
    static constexpr Mode gModeMap[] = {
        Mode::kAdd,
    };
    static constexpr Shape gShapeMap[] = {
        Shape::kSquare,
        Shape::kRampUp,
        Shape::kRampDown,
        Shape::kTriangle,
        Shape::kRound,
        Shape::kSmooth,
    };

    const bool randomize_order = SkToBool(ParseDefault((*jrange)["rn"], 0));

    auto selector = sk_sp<RangeSelector>(
            new RangeSelector(ParseRangeEnum<Units> (gUnitMap  , (*jrange)["r" ], abuilder, "units" ),
                              ParseRangeEnum<Domain>(gDomainMap, (*jrange)["b" ], abuilder, "domain"),
                              ParseRangeEnum<Mode>  (gModeMap  , (*jrange)["m" ], abuilder, "mode"  ),
                              ParseRangeEnum<Shape> (gShapeMap , (*jrange)["sh"], abuilder, "shape" ),
                              randomize_order));

    acontainer->bind(*abuilder, (*jrange)["s" ], &selector->fStart);
    acontainer->bind(*abuilder, (*jrange)["e" ], &selector->fEnd);
    acontainer->bind(*abuilder, (*jrange)["o" ], &selector->fOffset);
    acontainer->bind(*abuilder, (*jrange)["a" ], &selector->fAmount);
    acontainer->bind(*abuilder, (*jrange)["ne"], &selector->fEaseLo);
    acontainer->bind(*abuilder, (*jrange)["xe"], &selector->fEaseHi);

    if (selector->fShape == Shape::kSquare) {
        acontainer->bind(*abuilder, (*jrange)["sm"], &selector->fSmoothness);
    }

    return selector;
}

RangeSelector::RangeSelector(Units u, Domain d, Mode m, Shape sh, bool ro)
    : fUnits(u)
    , fDomain(d)
    , fMode(m)
    , fShape(sh)
    , fRandomizeOrder(ro) {
    skia_rs_skottie_layers_range_unit_defaults(
            static_cast<uint8_t>(fUnits), &fStart, &fEnd, &fOffset);
}

std::tuple<float, float> RangeSelector::resolve(size_t len) const {
    float r0 = 0.0f, r1 = 0.0f;
    skia_rs_skottie_layers_resolve_range(
            static_cast<uint8_t>(fUnits), fStart, fEnd, fOffset, len, &r0, &r1);
    return std::make_tuple(r0, r1);
}

void RangeSelector::updateDomainMap(const TextAnimator::DomainMaps& maps, size_t fragment_count) {
    switch (fDomain) {
        case Domain::kChars:
            fMap = nullptr;
            break;
        case Domain::kCharsExcludingSpaces:
            fMap = &maps.fNonWhitespaceMap;
            break;
        case Domain::kWords:
            fMap = &maps.fWordsMap;
            break;
        case Domain::kLines:
            fMap = &maps.fLinesMap;
            break;
    }

    if (fRandomizeOrder) {
        if (fMap) {
            fLocalMap = *fMap;
        } else {
            if (!fLocalMap) {
                fLocalMap.emplace();
            } else {
                fLocalMap->clear();
            }
            fLocalMap->reserve(fragment_count);
            for (size_t i = 0; i < fragment_count; ++i) {
                fLocalMap->push_back({
                    .fOffset  = i,
                    .fCount   = 1,
                    .fAdvance = 0,
                    .fAscent  = 0,
                });
            }
        }

        skia_rs_skottie_layers_shuffle_domain_spans(
                reinterpret_cast<SkiaRsDomainSpan*>(fLocalMap->data()),
                fLocalMap->size());
    }
}

void RangeSelector::modulateCoverage(TextAnimator::ModulatorBuffer& mbuf) const {
    const TextAnimator::DomainMap* map = fLocalMap ? &fLocalMap.value() : fMap;
    if (mbuf.empty()) {
        return;
    }

    std::vector<float> covs(mbuf.size());
    for (size_t i = 0; i < mbuf.size(); ++i) {
        covs[i] = mbuf[i].coverage;
    }

    const SkiaRsRangeSelectorParams params{
        static_cast<uint8_t>(fUnits),
        static_cast<uint8_t>(fShape),
        fStart,
        fEnd,
        fOffset,
        fAmount,
        fEaseLo,
        fEaseHi,
        fSmoothness,
    };

    skia_rs_skottie_layers_modulate_range_coverage(
            &params,
            map ? reinterpret_cast<const SkiaRsDomainSpan*>(map->data()) : nullptr,
            map ? map->size() : 0,
            map != nullptr,
            covs.data(),
            covs.size());

    for (size_t i = 0; i < mbuf.size(); ++i) {
        mbuf[i].coverage = covs[i];
    }
}

// ============================================================================
// 21. text/TextAnimator.cpp
// ============================================================================

sk_sp<TextAnimator> TextAnimator::Make(const skjson::ObjectValue* janimator,
                                       const AnimationBuilder* abuilder,
                                       AnimatablePropertyContainer* acontainer) {
    if (!janimator) {
        return nullptr;
    }

    const skjson::ObjectValue* jprops = (*janimator)["a"];
    if (!jprops) {
        return nullptr;
    }

    std::vector<sk_sp<RangeSelector>> selectors;
    if (const skjson::ArrayValue* jselectors = (*janimator)["s"]) {
        selectors.reserve(jselectors->size());
        for (const skjson::ObjectValue* jselector : *jselectors) {
            if (!jselector) {
                continue;
            }
            if (auto sel = RangeSelector::Make(*jselector, abuilder, acontainer)) {
                selectors.push_back(std::move(sel));
            }
        }
    } else {
        if (auto sel = RangeSelector::Make((*janimator)["s"], abuilder, acontainer)) {
            selectors.reserve(1);
            selectors.push_back(std::move(sel));
        }
    }

    return sk_sp<TextAnimator>(
            new TextAnimator(std::move(selectors), *jprops, abuilder, acontainer));
}

void TextAnimator::updateDomainMaps(const DomainMaps& maps, size_t fragment_count) {
    for (auto& selector : fSelectors) {
        selector->updateDomainMap(maps, fragment_count);
    }
}

void TextAnimator::modulateProps(ModulatorBuffer& buf) const {
    const auto initial_coverage = fSelectors.empty() ? 1.f : 0.f;
    for (auto& mod : buf) {
        mod.coverage = initial_coverage;
    }

    for (const auto& selector : fSelectors) {
        selector->modulateCoverage(buf);
    }

    for (auto& mod : buf) {
        mod.props = this->modulateProps(mod.props, mod.coverage);
    }
}

TextAnimator::ResolvedProps TextAnimator::modulateProps(const ResolvedProps& props,
                                                        float amount) const {
    const SkV3 pos   = static_cast<SkV3>(fTextProps.position);
    const SkV3 scale = static_cast<SkV3>(fTextProps.scale);

    const SkiaRsAnimatedTextProps anim{
        {pos.x, pos.y, pos.z},
        {scale.x, scale.y, scale.z},
        {fTextProps.rotation.x, fTextProps.rotation.y, fTextProps.rotation.z},
        static_cast<SkColor>(fTextProps.fill_color),
        static_cast<SkColor>(fTextProps.stroke_color),
        {fTextProps.blur.x, fTextProps.blur.y},
        {fTextProps.line_spacing.x, fTextProps.line_spacing.y},
        fTextProps.opacity,
        fTextProps.fill_opacity,
        fTextProps.stroke_opacity,
        fTextProps.tracking,
        fTextProps.stroke_width,
        static_cast<bool>(fHasFillColor),
        static_cast<bool>(fHasStrokeColor),
        static_cast<bool>(fHasFillOpacity),
        static_cast<bool>(fHasStrokeOpacity),
        static_cast<bool>(fHasOpacity),
    };

    ResolvedProps out;
    skia_rs_skottie_layers_modulate_text_props(
            reinterpret_cast<const SkiaRsResolvedTextProps*>(&props),
            &anim,
            amount,
            reinterpret_cast<SkiaRsResolvedTextProps*>(&out));
    return out;
}

TextAnimator::TextAnimator(std::vector<sk_sp<RangeSelector>>&& selectors,
                           const skjson::ObjectValue& jprops,
                           const AnimationBuilder* abuilder,
                           AnimatablePropertyContainer* acontainer)
    : fSelectors(std::move(selectors))
    , fRequiresAnchorPoint(false)
    , fRequiresLineAdjustments(false) {

    acontainer->bind(*abuilder, jprops["p" ], fTextProps.position);

    fRequiresLineAdjustments |= acontainer->bind(*abuilder, jprops["t" ], fTextProps.tracking);
    fRequiresLineAdjustments |= acontainer->bind(*abuilder, jprops["ls"], fTextProps.line_spacing);

    fRequiresAnchorPoint |= acontainer->bind(*abuilder, jprops["s" ], fTextProps.scale);
    fRequiresAnchorPoint |= acontainer->bind(*abuilder, jprops["rx"], fTextProps.rotation.x);
    fRequiresAnchorPoint |= acontainer->bind(*abuilder, jprops["ry"], fTextProps.rotation.y);
    fRequiresAnchorPoint |= acontainer->bind(*abuilder, jprops["r" ], fTextProps.rotation.z);

    fHasFillColor     = acontainer->bind(*abuilder, jprops["fc"], fTextProps.fill_color    );
    fHasStrokeColor   = acontainer->bind(*abuilder, jprops["sc"], fTextProps.stroke_color  );
    fHasFillOpacity   = acontainer->bind(*abuilder, jprops["fo"], fTextProps.fill_opacity  );
    fHasStrokeOpacity = acontainer->bind(*abuilder, jprops["so"], fTextProps.stroke_opacity);
    fHasOpacity       = acontainer->bind(*abuilder, jprops["o" ], fTextProps.opacity       );
    fHasBlur          = acontainer->bind(*abuilder, jprops["bl"], fTextProps.blur          );

    acontainer->bind(*abuilder, jprops["sw"], fTextProps.stroke_width);
}

// ============================================================================
// 22. text/TextAdapter.cpp
// ============================================================================

namespace {

class GlyphTextNode final : public sksg::GeometryNode {
public:
    explicit GlyphTextNode(Shaper::ShapedGlyphs&& glyphs) : fGlyphs(std::move(glyphs)) {}
    ~GlyphTextNode() override = default;

    const Shaper::ShapedGlyphs* glyphs() const { return &fGlyphs; }

protected:
    SkRect onRevalidate(sksg::InvalidationController*, const SkMatrix&) override {
        return fGlyphs.computeBounds(Shaper::ShapedGlyphs::BoundsType::kTight);
    }

    void onDraw(SkCanvas* canvas, const SkPaint& paint) const override {
        fGlyphs.draw(canvas, {0, 0}, paint);
    }

    void onClip(SkCanvas* canvas, bool antiAlias) const override {
        canvas->clipPath(this->asPath(), antiAlias);
    }

    bool onContains(const SkPoint& p) const override {
        return this->asPath().contains(p.x(), p.y());
    }

    SkPath onAsPath() const override {
        return SkPath();
    }

private:
    const Shaper::ShapedGlyphs fGlyphs;
};

} // namespace

class TextAdapter::GlyphDecoratorNode final : public sksg::Group {
public:
    GlyphDecoratorNode(sk_sp<GlyphDecorator> decorator, float scale)
        : fDecorator(std::move(decorator))
        , fScale(scale) {}

    ~GlyphDecoratorNode() override = default;

    void updateFragmentData(const std::vector<TextAdapter::FragmentRec>& recs) {
        fFragCount = recs.size();
        SkASSERT(!fFragInfo);
        fFragInfo = std::make_unique<FragmentInfo[]>(recs.size());

        for (size_t i = 0; i < recs.size(); ++i) {
            const auto& rec = recs[i];
            fFragInfo[i] = {rec.fGlyphs, rec.fMatrixNode, rec.fAdvance};
        }

        SkASSERT(!fDecoratorInfo);
        fDecoratorInfo = std::make_unique<GlyphDecorator::GlyphInfo[]>(recs.size());
    }

    SkRect onRevalidate(sksg::InvalidationController* ic, const SkMatrix& ctm) override {
        const auto child_bounds = INHERITED::onRevalidate(ic, ctm);

        for (size_t i = 0; i < fFragCount; ++i) {
            const auto* glyphs = fFragInfo[i].fGlyphs;
            fDecoratorInfo[i].fBounds =
                    glyphs->computeBounds(Shaper::ShapedGlyphs::BoundsType::kTight);
            fDecoratorInfo[i].fMatrix = sksg::TransformPriv::As<SkMatrix>(fFragInfo[i].fMatrixNode);
            fDecoratorInfo[i].fCluster = glyphs->fClusters.empty() ? 0 : glyphs->fClusters.front();
            fDecoratorInfo[i].fAdvance = fFragInfo[i].fAdvance;
        }

        return child_bounds;
    }

    void onRender(SkCanvas* canvas, const RenderContext* ctx) const override {
        auto local_ctx = ScopedRenderContext(canvas, ctx).setIsolation(this->bounds(),
                                                                       canvas->getTotalMatrix(),
                                                                       true);
        this->INHERITED::onRender(canvas, local_ctx);

        fDecorator->onDecorate(canvas, {
            SkSpan(fDecoratorInfo.get(), fFragCount),
            fScale
        });
    }

private:
    struct FragmentInfo {
        const Shaper::ShapedGlyphs* fGlyphs;
        sk_sp<sksg::Matrix<SkM44>>  fMatrixNode;
        float                       fAdvance;
    };

    const sk_sp<GlyphDecorator>                  fDecorator;
    const float                                  fScale;
    std::unique_ptr<FragmentInfo[]>              fFragInfo;
    std::unique_ptr<GlyphDecorator::GlyphInfo[]> fDecoratorInfo;
    size_t                                       fFragCount = 0;

    using INHERITED = Group;
};

struct TextAdapter::PathInfo {
    ShapeValue  fPath;
    ScalarValue fPathFMargin       = 0,
                fPathLMargin       = 0,
                fPathPerpendicular = 0,
                fPathReverse       = 0;

    void updateContourData() {
        const auto reverse = fPathReverse != 0;

        if (fPath != fCurrentPath || reverse != fCurrentReversed) {
            auto path = static_cast<SkPath>(fPath);
            if (reverse) {
                path = SkPathPriv::ReversePath(path);
            }

            SkContourMeasureIter iter(path, false);
            fCurrentMeasure  = iter.next();
            fCurrentClosed   = path.isLastContourClosed();
            fCurrentReversed = reverse;
            fCurrentPath     = fPath;
            SkASSERT(!iter.next());
        }
    }

    float pathLength() const {
        return fCurrentMeasure ? fCurrentMeasure->length() : 0;
    }

    SkM44 getMatrix(float distance, SkTextUtils::Align alignment) const {
        if (!fCurrentMeasure) {
            return SkM44();
        }

        const auto path_len = fCurrentMeasure->length();
        const float qdist = skia_rs_skottie_layers_path_query_distance(
                distance,
                static_cast<uint8_t>(alignment),
                fPathFMargin,
                fPathLMargin,
                fCurrentClosed,
                path_len);

        SkPoint pos;
        SkVector tan;
        if (!fCurrentMeasure->getPosTan(qdist, &pos, &tan)) {
            return SkM44();
        }

        float m44[16];
        skia_rs_skottie_layers_path_pos_tan_matrix(
                qdist, path_len, pos.x(), pos.y(), tan.x(), tan.y(),
                fPathPerpendicular != 0, m44);
        return m44_from_col_major(m44);
    }

private:
    ShapeValue              fCurrentPath;
    sk_sp<SkContourMeasure> fCurrentMeasure;
    bool                    fCurrentReversed = false,
                            fCurrentClosed   = false;
};

sk_sp<TextAdapter> TextAdapter::Make(const skjson::ObjectValue& jlayer,
                                     const AnimationBuilder* abuilder,
                                     sk_sp<SkFontMgr> fontmgr,
                                     sk_sp<CustomFont::GlyphCompMapper> custom_glyph_mapper,
                                     sk_sp<Logger> logger,
                                     sk_sp<::SkShapers::Factory> factory) {
    const skjson::ObjectValue* jt = jlayer["t"];
    const skjson::ObjectValue* jd = jt ? static_cast<const skjson::ObjectValue*>((*jt)["d"])
                                       : nullptr;
    if (!jd) {
        abuilder->log(Logger::Level::kError, &jlayer, "Invalid text layer.");
        return nullptr;
    }

    const skjson::ObjectValue* jm = (*jt)["m"];
    const int raw_g = jm ? ParseDefault<int>((*jm)["g"], 1) : 1;
    const auto apg = static_cast<AnchorPointGrouping>(
            skia_rs_skottie_layers_anchor_point_grouping(raw_g));

    auto adapter = sk_sp<TextAdapter>(new TextAdapter(std::move(fontmgr),
                                                      std::move(custom_glyph_mapper),
                                                      std::move(logger),
                                                      std::move(factory),
                                                      apg));

    adapter->bind(*abuilder, jd, adapter->fText.fCurrentValue);
    if (jm) {
        adapter->bind(*abuilder, (*jm)["a"], adapter->fGroupingAlignment);
    }

    if (const skjson::ArrayValue* janimators = (*jt)["a"]) {
        adapter->fAnimators.reserve(janimators->size());

        for (const skjson::ObjectValue* janimator : *janimators) {
            if (auto animator = TextAnimator::Make(janimator, abuilder, adapter.get())) {
                adapter->fHasBlurAnimator         |= animator->hasBlur();
                adapter->fRequiresAnchorPoint     |= animator->requiresAnchorPoint();
                adapter->fRequiresLineAdjustments |= animator->requiresLineAdjustments();
                adapter->fAnimators.push_back(std::move(animator));
            }
        }
    }

    const auto attach_path = [&](const skjson::ObjectValue* jpath) -> std::unique_ptr<PathInfo> {
        if (!jpath) {
            return nullptr;
        }

        const auto mask_index =
                ParseDefault<size_t>((*jpath)["m"], std::numeric_limits<size_t>::max());
        const skjson::ArrayValue* jmasks = jlayer["masksProperties"];
        if (!jmasks || mask_index >= jmasks->size()) {
            return nullptr;
        }

        const skjson::ObjectValue* mask = (*jmasks)[mask_index];
        if (!mask) {
            return nullptr;
        }

        auto pinfo = std::make_unique<PathInfo>();
        adapter->bind(*abuilder, (*mask)["pt"], &pinfo->fPath);
        adapter->bind(*abuilder, (*jpath)["f"], &pinfo->fPathFMargin);
        adapter->bind(*abuilder, (*jpath)["l"], &pinfo->fPathLMargin);
        adapter->bind(*abuilder, (*jpath)["p"], &pinfo->fPathPerpendicular);
        adapter->bind(*abuilder, (*jpath)["r"], &pinfo->fPathReverse);

        skottie::Parse((*jpath)["p"], &pinfo->fPathPerpendicular);
        skottie::Parse((*jpath)["r"], &pinfo->fPathReverse);

        adapter->fRequiresAnchorPoint = true;
        return pinfo;
    };

    adapter->fPathInfo = attach_path((*jt)["p"]);
    abuilder->dispatchTextProperty(adapter, jd);
    return adapter;
}

TextAdapter::TextAdapter(sk_sp<SkFontMgr> fontmgr,
                         sk_sp<CustomFont::GlyphCompMapper> custom_glyph_mapper,
                         sk_sp<Logger> logger,
                         sk_sp<SkShapers::Factory> factory,
                         AnchorPointGrouping apg)
    : fRoot(sksg::Group::Make())
    , fFontMgr(std::move(fontmgr))
    , fCustomGlyphMapper(std::move(custom_glyph_mapper))
    , fLogger(std::move(logger))
    , fShapingFactory(std::move(factory))
    , fAnchorPointGrouping(apg)
    , fHasBlurAnimator(false)
    , fRequiresAnchorPoint(false)
    , fRequiresLineAdjustments(false) {}

TextAdapter::~TextAdapter() = default;

std::vector<sk_sp<sksg::RenderNode>>
TextAdapter::buildGlyphCompNodes(Shaper::ShapedGlyphs& glyphs) const {
    std::vector<sk_sp<sksg::RenderNode>> draws;

    if (fCustomGlyphMapper) {
        size_t run_offset = 0;
        for (auto& run : glyphs.fRuns) {
            for (size_t i = 0; i < run.fSize; ++i) {
                const size_t goffset = run_offset + i;
                const SkGlyphID gid = glyphs.fGlyphIDs[goffset];

                if (auto gcomp = fCustomGlyphMapper->getGlyphComp(run.fFont.getTypeface(), gid)) {
                    const auto m = SkMatrix::Translate(glyphs.fGlyphPos[goffset])
                                 * SkMatrix::Scale(fText->fTextSize * fTextShapingScale,
                                                   fText->fTextSize * fTextShapingScale);
                    draws.push_back(sksg::TransformEffect::Make(std::move(gcomp), m));

                    glyphs.fGlyphIDs.erase(glyphs.fGlyphIDs.begin() + goffset);
                    glyphs.fGlyphPos.erase(glyphs.fGlyphPos.begin() + goffset);
                    if (!glyphs.fClusters.empty()) {
                        glyphs.fClusters.erase(glyphs.fClusters.begin() + goffset);
                    }
                    i         -= 1;
                    run.fSize -= 1;
                }
            }
            run_offset += run.fSize;
        }
    }

    return draws;
}

void TextAdapter::addFragment(Shaper::Fragment& frag, sksg::Group* container) {
    FragmentRec rec;
    rec.fOrigin     = frag.fOrigin;
    rec.fAdvance    = frag.fAdvance;
    rec.fAscent     = frag.fAscent;
    rec.fMatrixNode = sksg::Matrix<SkM44>::Make(SkM44::Translate(frag.fOrigin.x(),
                                                                 frag.fOrigin.y()));

    std::vector<sk_sp<sksg::RenderNode>> draws = this->buildGlyphCompNodes(frag.fGlyphs);

    auto text_node = sk_make_sp<GlyphTextNode>(std::move(frag.fGlyphs));
    rec.fGlyphs = text_node->glyphs();

    draws.reserve(draws.size() +
                  static_cast<size_t>(fText->fHasFill) +
                  static_cast<size_t>(fText->fHasStroke));

    SkASSERT(fText->fHasFill || fText->fHasStroke);

    auto add_fill = [&]() {
        if (fText->fHasFill) {
            rec.fFillColorNode = sksg::Color::Make(fText->fFillColor);
            rec.fFillColorNode->setAntiAlias(true);
            draws.push_back(sksg::Draw::Make(text_node, rec.fFillColorNode));
        }
    };
    auto add_stroke = [&]() {
        if (fText->fHasStroke) {
            rec.fStrokeColorNode = sksg::Color::Make(fText->fStrokeColor);
            rec.fStrokeColorNode->setAntiAlias(true);
            rec.fStrokeColorNode->setStyle(SkPaint::kStroke_Style);
            rec.fStrokeColorNode->setStrokeWidth(fText->fStrokeWidth * fTextShapingScale);
            rec.fStrokeColorNode->setStrokeJoin(fText->fStrokeJoin);
            draws.push_back(sksg::Draw::Make(text_node, rec.fStrokeColorNode));
        }
    };

    if (fText->fPaintOrder == TextPaintOrder::kFillStroke) {
        add_fill();
        add_stroke();
    } else {
        add_stroke();
        add_fill();
    }

    draws.shrink_to_fit();

    auto draws_node = (draws.size() > 1)
            ? sksg::Group::Make(std::move(draws))
            : std::move(draws[0]);

    if (fHasBlurAnimator) {
        rec.fBlur = sksg::BlurImageFilter::Make();
        draws_node = sksg::ImageFilterEffect::Make(std::move(draws_node), rec.fBlur);
    }

    container->addChild(sksg::TransformEffect::Make(std::move(draws_node), rec.fMatrixNode));
    fFragments.push_back(std::move(rec));
}

void TextAdapter::buildDomainMaps(const Shaper::Result& shape_result) {
    fMaps.fNonWhitespaceMap.clear();
    fMaps.fWordsMap.clear();
    fMaps.fLinesMap.clear();

    std::vector<SkiaRsFragmentMeta> metas;
    metas.reserve(shape_result.fFragments.size());
    for (const auto& frag : shape_result.fFragments) {
        metas.push_back({frag.fAdvance, frag.fAscent, frag.fLineIndex, frag.fIsWhitespace});
    }

    auto receive_maps = [](void* ctx,
                           const SkiaRsDomainSpan* nws, size_t nws_len,
                           const SkiaRsDomainSpan* wrd, size_t wrd_len,
                           const SkiaRsDomainSpan* lin, size_t lin_len) {
        auto* maps = static_cast<TextAnimator::DomainMaps*>(ctx);
        auto copy_into = [](TextAnimator::DomainMap& dst,
                            const SkiaRsDomainSpan* src, size_t len) {
            dst.reserve(len);
            for (size_t i = 0; i < len; ++i) {
                dst.push_back({src[i].offset, src[i].count, src[i].advance, src[i].ascent});
            }
        };
        copy_into(maps->fNonWhitespaceMap, nws, nws_len);
        copy_into(maps->fWordsMap, wrd, wrd_len);
        copy_into(maps->fLinesMap, lin, lin_len);
    };

    skia_rs_skottie_layers_build_domain_maps(metas.data(), metas.size(), receive_maps, &fMaps);

    for (auto& animator : fAnimators) {
        animator->updateDomainMaps(fMaps, shape_result.fFragments.size());
    }
}

void TextAdapter::setText(const TextValue& txt) {
    fText.fCurrentValue = txt;
    this->onSync();
}

uint32_t TextAdapter::shaperFlags() const {
    return skia_rs_skottie_layers_shaper_flags(
            !fAnimators.empty(),
            fPathInfo != nullptr,
            fText->fMaxLines,
            fText->fDecorator != nullptr,
            fRequiresAnchorPoint);
}

void TextAdapter::reshape() {
    const Shaper::TextDesc text_desc = {
        fText->fTypeface,
        skia_rs_skottie_layers_clamp_ae_text_size(fText->fTextSize),
        skia_rs_skottie_layers_clamp_ae_text_size(fText->fMinTextSize),
        skia_rs_skottie_layers_clamp_ae_text_size(fText->fMaxTextSize),
        fText->fLineHeight,
        fText->fLineShift,
        fText->fAscent,
        fText->fHAlign,
        fText->fVAlign,
        fText->fResize,
        fText->fLineBreak,
        fText->fDirection,
        fText->fCapitalization,
        fText->fMaxLines,
        this->shaperFlags(),
        fText->fLocale.isEmpty()     ? nullptr : fText->fLocale.c_str(),
        fText->fFontFamily.isEmpty() ? nullptr : fText->fFontFamily.c_str(),
        fText->fTextTracking,
    };
    auto shape_result = Shaper::Shape(fText->fText, text_desc, fText->fBox, fFontMgr,
                                      fShapingFactory);

    if (fLogger) {
        if (shape_result.fFragments.empty() && fText->fText.size() > 0) {
            const auto msg = SkStringPrintf("Text layout failed for '%s'.",
                                            fText->fText.c_str());
            fLogger->log(Logger::Level::kError, msg.c_str());
            fLogger = nullptr;
        }

        if (shape_result.fMissingGlyphCount > 0) {
            const auto msg = SkStringPrintf("Missing %zu glyphs for '%s'.",
                                            shape_result.fMissingGlyphCount,
                                            fText->fText.c_str());
            fLogger->log(Logger::Level::kWarning, msg.c_str());
            fLogger = nullptr;
        }
    }

    fTextShapingScale = shape_result.fScale;

    fRoot->clear();
    fFragments.clear();

    sksg::Group* container = fRoot.get();
    sk_sp<GlyphDecoratorNode> decorator_node;
    if (fText->fDecorator) {
        decorator_node = sk_make_sp<GlyphDecoratorNode>(fText->fDecorator, fTextShapingScale);
        container = decorator_node.get();
    }

    for (size_t i = 0; i < shape_result.fFragments.size(); ++i) {
        this->addFragment(shape_result.fFragments[i], container);
    }

    if (decorator_node) {
        decorator_node->updateFragmentData(fFragments);
        fRoot->addChild(std::move(decorator_node));
    }

    if (!fAnimators.empty() || fPathInfo) {
        this->buildDomainMaps(shape_result);
    }
}

void TextAdapter::onSync() {
    if (!fText->fHasFill && !fText->fHasStroke) {
        return;
    }

    if (fText.hasChanged()) {
        this->reshape();
    }

    if (fFragments.empty()) {
        return;
    }

    if (fPathInfo) {
        fPathInfo->updateContourData();
    }

    TextAnimator::ResolvedProps seed_props;
    seed_props.fill_color   = fText->fFillColor;
    seed_props.stroke_color = fText->fStrokeColor;
    seed_props.stroke_width = fText->fStrokeWidth;

    TextAnimator::ModulatorBuffer buf;
    buf.resize(fFragments.size(), { seed_props, 0 });

    for (const auto& animator : fAnimators) {
        animator->modulateProps(buf);
    }

    const TextAnimator::DomainMap* grouping_domain = nullptr;
    switch (fAnchorPointGrouping) {
        case AnchorPointGrouping::kWord: grouping_domain = &fMaps.fWordsMap; break;
        case AnchorPointGrouping::kLine: grouping_domain = &fMaps.fLinesMap; break;
        default: break;
    }

    std::vector<std::array<float, 2>> spacings;
    std::vector<float> trackings;
    if (fRequiresLineAdjustments) {
        spacings.resize(buf.size());
        trackings.resize(buf.size());
        for (size_t i = 0; i < buf.size(); ++i) {
            spacings[i] = {buf[i].props.line_spacing.x, buf[i].props.line_spacing.y};
            trackings[i] = buf[i].props.tracking;
        }
    }

    size_t grouping_span_index = 0;
    SkV2   current_line_offset = {0, 0};

    const float af = skia_rs_skottie_layers_text_adapter_align_factor(
            static_cast<uint8_t>(fText->fHAlign));

    for (const auto& line_span : fMaps.fLinesMap) {
        float line_spacing_arr[2] = {0, 0};
        float line_tracking = 0.0f;
        skia_rs_skottie_layers_linewide_props(
                fRequiresLineAdjustments,
                spacings.empty() ? nullptr : reinterpret_cast<const float (*)[2]>(spacings.data()),
                trackings.empty() ? nullptr : trackings.data(),
                buf.size(),
                line_span.fOffset,
                line_span.fCount,
                line_spacing_arr,
                &line_tracking);

        const SkV2 line_spacing{line_spacing_arr[0], line_spacing_arr[1]};
        const float align_offset = -line_tracking * af;

        if (&line_span != &fMaps.fLinesMap.front() && line_span.fCount) {
            current_line_offset += line_spacing / line_span.fCount;
        }

        float tracking_acc = 0;
        for (size_t i = line_span.fOffset; i < line_span.fOffset + line_span.fCount; ++i) {
            if (grouping_domain && i >= (*grouping_domain)[grouping_span_index].fOffset +
                                        (*grouping_domain)[grouping_span_index].fCount) {
                grouping_span_index += 1;
            }

            const auto& props = buf[i].props;
            const auto& frag  = fFragments[i];

            const auto track_before = i > line_span.fOffset
                                        ? props.tracking * 0.5f : 0.0f;
            const auto track_after  = i < line_span.fOffset + line_span.fCount - 1
                                        ? props.tracking * 0.5f : 0.0f;

            const auto frag_offset = current_line_offset +
                                     SkV2{align_offset + tracking_acc + track_before, 0};

            tracking_acc += track_before + track_after;

            this->pushPropsToFragment(props, frag, frag_offset, fGroupingAlignment * .01f,
                                      grouping_domain ? &(*grouping_domain)[grouping_span_index]
                                                      : nullptr);
        }
    }
}

SkV2 TextAdapter::fragmentAnchorPoint(const FragmentRec& rec,
                                      const SkV2& grouping_alignment,
                                      const TextAnimator::DomainSpan* grouping_span) const {
    float span_ox = 0, span_oy = 0, span_adv = 0, span_asc = 0;
    if (fAnchorPointGrouping == AnchorPointGrouping::kWord ||
        fAnchorPointGrouping == AnchorPointGrouping::kLine) {
        SkASSERT(grouping_span);
        const auto& first_span_fragment = fFragments[grouping_span->fOffset];
        span_ox  = first_span_fragment.fOrigin.fX;
        span_oy  = first_span_fragment.fOrigin.fY;
        span_adv = grouping_span->fAdvance;
        span_asc = grouping_span->fAscent;
    }

    const float box_ltrb[4] = {
        fText->fBox.fLeft, fText->fBox.fTop, fText->fBox.fRight, fText->fBox.fBottom
    };
    float out_xy[2];
    skia_rs_skottie_layers_fragment_anchor_point(
            static_cast<uint8_t>(fAnchorPointGrouping),
            rec.fOrigin.fX, rec.fOrigin.fY, rec.fAdvance, rec.fAscent,
            span_ox, span_oy, span_adv, span_asc,
            box_ltrb, grouping_alignment.x, grouping_alignment.y,
            out_xy);
    return {out_xy[0], out_xy[1]};
}

SkM44 TextAdapter::fragmentMatrix(const TextAnimator::ResolvedProps& props,
                                  const FragmentRec& rec, const SkV2& frag_offset) const {
    const SkV3 pos = {
        props.position.x + rec.fOrigin.fX + frag_offset.x,
        props.position.y + rec.fOrigin.fY + frag_offset.y,
        props.position.z
    };

    if (!fPathInfo) {
        return SkM44::Translate(pos.x, pos.y, pos.z);
    }

    const float box_ltrb[4] = {
        fText->fBox.fLeft, fText->fBox.fTop, fText->fBox.fRight, fText->fBox.fBottom
    };
    float path_distance = 0.0f;
    float post_trans[3] = {0, 0, 0};
    skia_rs_skottie_layers_path_text_params(
            pos.x, pos.y, pos.z, box_ltrb,
            static_cast<uint8_t>(fText->fHAlign), fPathInfo->pathLength(),
            &path_distance, post_trans);

    return fPathInfo->getMatrix(path_distance, fText->fHAlign)
         * SkM44::Translate(post_trans[0], post_trans[1], post_trans[2]);
}

void TextAdapter::pushPropsToFragment(const TextAnimator::ResolvedProps& props,
                                      const FragmentRec& rec,
                                      const SkV2& frag_offset,
                                      const SkV2& grouping_alignment,
                                      const TextAnimator::DomainSpan* grouping_span) const {
    const auto anchor_point = this->fragmentAnchorPoint(rec, grouping_alignment, grouping_span);

    const auto base = this->fragmentMatrix(props, rec, anchor_point + frag_offset);
    float base_cm[16];
    base.getColMajor(base_cm);
    float out_cm[16];
    skia_rs_skottie_layers_compose_fragment_m44(
            base_cm,
            props.rotation.x, props.rotation.y, props.rotation.z,
            props.scale.x, props.scale.y, props.scale.z,
            anchor_point.x, anchor_point.y,
            out_cm);
    rec.fMatrixNode->setMatrix(m44_from_col_major(out_cm));

    if (rec.fFillColorNode) {
        rec.fFillColorNode->setColor(
                skia_rs_skottie_layers_scale_color_alpha(props.fill_color, props.opacity));
    }
    if (rec.fStrokeColorNode) {
        rec.fStrokeColorNode->setColor(
                skia_rs_skottie_layers_scale_color_alpha(props.stroke_color, props.opacity));
        rec.fStrokeColorNode->setStrokeWidth(props.stroke_width * fTextShapingScale);
    }
    if (rec.fBlur) {
        float sigma[2];
        skia_rs_skottie_layers_text_blur_to_sigma(props.blur.x, props.blur.y, sigma);
        rec.fBlur->setSigma({sigma[0], sigma[1]});
    }
}

// ============================================================================
// 23. text/TextValue.cpp
// ============================================================================

bool Parse(const skjson::Value& jv, const AnimationBuilder& abuilder, TextValue* v) {
    const skjson::ObjectValue* jtxt = jv;
    if (!jtxt) {
        return false;
    }

    const skjson::StringValue* font_name   = (*jtxt)["f"];
    const skjson::StringValue* text        = (*jtxt)["t"];
    const skjson::NumberValue* text_size   = (*jtxt)["s"];
    const skjson::NumberValue* line_height = (*jtxt)["lh"];
    if (!font_name || !text || !text_size || !line_height) {
        return false;
    }

    const auto* font = abuilder.findFont(SkString(font_name->begin(), font_name->size()));
    if (!font) {
        abuilder.log(Logger::Level::kError, nullptr, "Unknown font: \"%s\".", font_name->begin());
        return false;
    }

    v->fText.set(text->begin(), text->size());
    v->fTextSize   = **text_size;
    v->fLineHeight = **line_height;
    v->fTypeface   = font->fTypeface;
    v->fFontFamily = font->fFamily;
    v->fAscent     = skia_rs_skottie_layers_text_ascent(font->fAscentPct, v->fTextSize);
    v->fLineShift  = ParseDefault((*jtxt)["ls"], 0.0f);
#if !defined(SK_DISABLE_SKOTTIE_TRACKING)
    v->fTextTracking = ParseDefault((*jtxt)["tr"], 0.0f);
#endif

    v->fHAlign = static_cast<SkTextUtils::Align>(
            skia_rs_skottie_layers_text_h_align(ParseDefault<size_t>((*jtxt)["j"], 0)));

    if (const skjson::ArrayValue* jsz = (*jtxt)["sz"]) {
        if (jsz->size() == 2) {
            v->fBox.setWH(ParseDefault<SkScalar>((*jsz)[0], 0),
                          ParseDefault<SkScalar>((*jsz)[1], 0));
        }
    }

    if (const skjson::ArrayValue* jps = (*jtxt)["ps"]) {
        if (jps->size() == 2) {
            v->fBox.offset(ParseDefault<SkScalar>((*jps)[0], 0),
                           ParseDefault<SkScalar>((*jps)[1], 0));
        }
    }

    v->fDirection = static_cast<Shaper::Direction>(
            skia_rs_skottie_layers_text_direction(ParseDefault<size_t>((*jtxt)["d"], 0)));

    v->fResize = static_cast<Shaper::ResizePolicy>(
            skia_rs_skottie_layers_text_resize(ParseDefault<size_t>((*jtxt)["rs"], 0),
                                               ParseDefault<size_t>((*jtxt)["sk_rs"], 0)));

    v->fMinTextSize = ParseDefault<SkScalar>((*jtxt)["mf"], 0.0f);
    v->fMaxTextSize = ParseDefault<SkScalar>((*jtxt)["xf"], std::numeric_limits<float>::max());
    v->fMaxLines    = ParseDefault<size_t>  ((*jtxt)["xl"], 0);

    v->fLineBreak = static_cast<Shaper::LinebreakPolicy>(
            skia_rs_skottie_layers_text_linebreak(v->fBox.isEmpty(),
                                                  ParseDefault((*jtxt)["m"], -1)));

    v->fCapitalization = static_cast<Shaper::Capitalization>(
            skia_rs_skottie_layers_text_capitalization(ParseDefault<size_t>((*jtxt)["ca"], 0)));

    size_t vj = 0, sk_vj = 0;
    const bool has_vj    = skottie::Parse((*jtxt)["vj"], &vj);
    const bool has_sk_vj = !has_vj && skottie::Parse((*jtxt)["sk_vj"], &sk_vj);
    const auto va = skia_rs_skottie_layers_text_valign(
            v->fBox.isEmpty(), has_vj, vj, has_sk_vj, sk_vj, static_cast<uint8_t>(v->fResize));
    v->fVAlign = static_cast<Shaper::VAlign>(va.valign);
    v->fResize = static_cast<Shaper::ResizePolicy>(va.resize);
    if (va.warn_kind == 1) {
        abuilder.log(Logger::Level::kWarning, nullptr, "Ignoring unknown 'vj' value: %zu", vj);
    } else if (va.warn_kind == 2) {
        abuilder.log(Logger::Level::kWarning, nullptr, "Ignoring unknown 'sk_vj' value: %zu", sk_vj);
    }

    const auto parse_color = [](const skjson::ArrayValue* jcolor, SkColor* c) {
        if (!jcolor) {
            return false;
        }
        ColorValue color_vec;
        if (!skottie::Parse(*jcolor, static_cast<VectorValue*>(&color_vec))) {
            return false;
        }
        *c = color_vec;
        return true;
    };

    v->fHasFill   = parse_color((*jtxt)["fc"], &v->fFillColor);
    v->fHasStroke = parse_color((*jtxt)["sc"], &v->fStrokeColor);

    if (v->fHasStroke) {
        v->fStrokeWidth = ParseDefault((*jtxt)["sw"], 1.0f);
        v->fPaintOrder  = ParseDefault((*jtxt)["of"], true)
                ? TextPaintOrder::kFillStroke
                : TextPaintOrder::kStrokeFill;

        static constexpr SkPaint::Join gJoins[] = {
                SkPaint::kMiter_Join,
                SkPaint::kRound_Join,
                SkPaint::kBevel_Join,
        };
        v->fStrokeJoin = gJoins[skia_rs_skottie_layers_stroke_join(
                ParseDefault<size_t>((*jtxt)["lj"], 1))];
    }

    return true;
}

} // namespace skottie::internal

// ============================================================================
// 24. text/TextShaper.cpp
// ============================================================================

namespace skottie {

namespace {

using namespace skia_private;

class ResultBuilder final : public SkShaper::RunHandler {
public:
    ResultBuilder(const Shaper::TextDesc& desc, const SkRect& box, const sk_sp<SkFontMgr>& fontmgr,
                  const sk_sp<SkShapers::Factory>& shapingFactory)
            : fDesc(desc)
            , fBox(box)
            , fHAlignFactor(skia_rs_skottie_layers_shaper_h_align_factor(
                    static_cast<uint8_t>(fDesc.fHAlign)))
            , fFont(fDesc.fTypeface, fDesc.fTextSize)
            , fFontMgr(fontmgr)
            , fShapingFactory(shapingFactory) {
        SkASSERT(fShapingFactory);
        fShaper = fShapingFactory->makeShaper(fFontMgr);
        if (!fShaper) {
            fShaper = SkShapers::Primitive::PrimitiveText();
            fShapingFactory = SkShapers::Primitive::Factory();
        }
        fFont.setHinting(SkFontHinting::kNone);
        fFont.setSubpixel(true);
        fFont.setLinearMetrics(true);
        fFont.setBaselineSnap(false);
        fFont.setEdging(SkFont::Edging::kAntiAlias);
    }

    void beginLine() override {
        fLineGlyphs.reset(0);
        fLinePos.reset(0);
        fLineClusters.reset(0);
        fLineRuns.clear();
        fLineGlyphCount = 0;

        fCurrentPosition    = fOffset;
        fPendingLineAdvance = {0, 0};
        fLastLineDescent    = 0;
    }

    void runInfo(const RunInfo& info) override {
        fPendingLineAdvance += info.fAdvance;

        SkFontMetrics metrics;
        info.fFont.getMetrics(&metrics);
        if (!fLineCount) {
            fFirstLineAscent = std::min(fFirstLineAscent, metrics.fAscent);
        }
        fLastLineDescent = std::max(fLastLineDescent, metrics.fDescent);
    }

    void commitRunInfo() override {}

    Buffer runBuffer(const RunInfo& info) override {
        if (!info.glyphCount) {
            return {};
        }

        const auto run_start_index = fLineGlyphCount;
        fLineGlyphCount += info.glyphCount;

        fLineGlyphs.realloc(fLineGlyphCount);
        fLinePos.realloc(fLineGlyphCount);
        fLineClusters.realloc(fLineGlyphCount);
        fLineRuns.push_back({info.fFont, info.glyphCount});

        const float align_x = skia_rs_skottie_layers_run_alignment_offset(
                fPendingLineAdvance.x(), this->trackingAdvance(), fHAlignFactor, fBox.width());

        return {
            fLineGlyphs.get()   + run_start_index,
            fLinePos.get()      + run_start_index,
            nullptr,
            fLineClusters.get() + run_start_index,
            fCurrentPosition + SkVector{align_x, 0}
        };
    }

    void commitRunBuffer(const RunInfo& info) override {
        fCurrentPosition += info.fAdvance;
    }

    void commitLine() override {
        fOffset.fY += fDesc.fLineHeight;

        if (!fLineRuns.empty() && fDesc.fHAlign != SkTextUtils::Align::kLeft_Align) {
            const size_t ws_count = skia_rs_skottie_layers_count_trailing_ws(
                    reinterpret_cast<const uint8_t*>(fUTF8), fUTF8Len,
                    fLineClusters.get(), fLineGlyphCount, fLineRuns.back().fSize);
            if (ws_count > 0) {
                fAdvanceBuffer.resize(ws_count);
                fLineRuns.back().fFont.getWidths(
                        {fLineGlyphs.data() + fLineGlyphCount - ws_count, ws_count},
                        {fAdvanceBuffer.data(), ws_count});
                const float offset = skia_rs_skottie_layers_trailing_ws_offset(
                        fAdvanceBuffer.data(), ws_count, this->trackingAdvance(), fHAlignFactor);
                for (size_t i = 0; i < fLineGlyphCount; ++i) {
                    fLinePos[i].fX += offset;
                }
            }
        }

        const auto commit_proc = (fDesc.fFlags & Shaper::Flags::kFragmentGlyphs)
            ? &ResultBuilder::commitFragementedRun
            : &ResultBuilder::commitConsolidatedRun;

        size_t run_offset = 0;
        for (const auto& rec : fLineRuns) {
            SkASSERT(run_offset < fLineGlyphCount);
            (this->*commit_proc)(rec,
                                 fLineGlyphs.get()   + run_offset,
                                 fLinePos.get()      + run_offset,
                                 fLineClusters.get() + run_offset,
                                 fLineCount);
            run_offset += rec.fSize;
        }

        fLineCount++;
    }

    Shaper::Result finalize(SkSize* shaped_size) {
        const auto ascent = this->ascent();
        const bool need_visual =
                (fDesc.fVAlign != Shaper::VAlign::kTop &&
                 fDesc.fVAlign != Shaper::VAlign::kTopBaseline) ||
                shaped_size != nullptr;
        SkRect vb = need_visual ? fResult.computeVisualBounds() : SkRect::MakeEmpty();

        const float box_ltrb[4] = {fBox.fLeft, fBox.fTop, fBox.fRight, fBox.fBottom};
        const float vis_ltrb[4] = {vb.fLeft, vb.fTop, vb.fRight, vb.fBottom};

        const auto fin = skia_rs_skottie_layers_finalize_vertical(
                static_cast<uint8_t>(fDesc.fVAlign),
                fDesc.fLineShift,
                fDesc.fLineHeight,
                ascent,
                fLastLineDescent,
                fLineCount,
                box_ltrb,
                vis_ltrb,
                shaped_size != nullptr);

        if (shaped_size) {
            *shaped_size = SkSize::Make(fin.shaped_w, fin.shaped_h);
        }

        if (fin.v_offset) {
            for (auto& fragment : fResult.fFragments) {
                fragment.fOrigin.fY += fin.v_offset;
            }
        }

        return std::move(fResult);
    }

    void shapeLine(const char* start, const char* end, size_t utf8_offset) {
        if (!fShaper) {
            return;
        }

        SkASSERT(start <= end);
        if (start == end) {
            this->beginLine();
            this->commitLine();

            if (fDesc.fFlags & Shaper::Flags::kFragmentGlyphs) {
                fResult.fFragments.push_back({
                    Shaper::ShapedGlyphs(),
                    {fBox.x(), fBox.y()},
                    0, 0,
                    fLineCount - 1,
                    false
                });
            }
            return;
        }

        if (skia_rs_skottie_layers_should_clip_top_line(
                static_cast<uint8_t>(fDesc.fVAlign), fOffset.y(), fBox.height(), this->ascent())) {
            return;
        }

        const auto shape_width  = fDesc.fLinebreak == Shaper::LinebreakPolicy::kExplicit
                                    ? SK_ScalarMax
                                    : fBox.width();
        const auto shape_ltr    = fDesc.fDirection == Shaper::Direction::kLTR;
        const auto shape_track  = skia_rs_skottie_layers_shaper_tracking_em(fDesc.fTextTracking);
        const size_t utf8_bytes = SkToSizeT(end - start);

        static constexpr uint8_t kBidiLevelLTR = 0,
                                 kBidiLevelRTL = 1;
        const auto lang_iter = fDesc.fLocale
                ? std::make_unique<SkShaper::TrivialLanguageRunIterator>(fDesc.fLocale, utf8_bytes)
                : SkShaper::MakeStdLanguageRunIterator(start, utf8_bytes);
#if defined(SKOTTIE_TRIVIAL_FONTRUN_ITER)
        const auto font_iter = std::make_unique<SkShaper::TrivialFontRunIterator>(fFont, utf8_bytes);
#else
        const auto font_iter = SkShaper::MakeFontMgrRunIterator(
                start, utf8_bytes, fFont,
                fFontMgr ? fFontMgr : SkFontMgr::RefEmpty(),
                fDesc.fFontFamily,
                fFont.getTypeface()->fontStyle(),
                lang_iter.get());
#endif

        std::unique_ptr<SkShaper::BiDiRunIterator> bidi_iter =
                fShapingFactory->makeBidiRunIterator(start, utf8_bytes,
                                                     shape_ltr ? kBidiLevelLTR : kBidiLevelRTL);
        if (!bidi_iter) {
            bidi_iter = std::make_unique<SkShaper::TrivialBiDiRunIterator>(
                    shape_ltr ? kBidiLevelLTR : kBidiLevelRTL, utf8_bytes);
        }

        constexpr SkFourByteTag unknownScript = SkSetFourByteTag('Z', 'z', 'z', 'z');
        std::unique_ptr<SkShaper::ScriptRunIterator> scpt_iter =
                fShapingFactory->makeScriptRunIterator(start, utf8_bytes, unknownScript);
        if (!scpt_iter) {
            scpt_iter = std::make_unique<SkShaper::TrivialScriptRunIterator>(unknownScript, utf8_bytes);
        }

        if (!font_iter || !bidi_iter || !scpt_iter || !lang_iter) {
            return;
        }

        fUTF8       = start;
        fUTF8Len    = utf8_bytes;
        fUTF8Offset = utf8_offset;
        fShaper->shape({ start, utf8_bytes },
                       *font_iter,
                       *bidi_iter,
                       *scpt_iter,
                       *lang_iter,
                       {},
                       { .width = shape_width, .tracking = shape_track },
                       this);
        fUTF8    = nullptr;
        fUTF8Len = 0;
    }

private:
    void commitFragementedRun(const skottie::Shaper::RunRec& run,
                              const SkGlyphID* glyphs,
                              const SkPoint* pos,
                              const uint32_t* clusters,
                              uint32_t line_index) {
        float ascent = 0;

        if (fDesc.fFlags & Shaper::Flags::kTrackFragmentAdvanceAscent) {
            SkFontMetrics metrics;
            run.fFont.getMetrics(&metrics);
            ascent = metrics.fAscent;

            fAdvanceBuffer.resize(run.fSize);
            run.fFont.getWidths({glyphs, run.fSize}, {fAdvanceBuffer.data(), run.fSize});
        }

        for (size_t i = 0; i < run.fSize; ++i) {
            const auto advance = (fDesc.fFlags & Shaper::Flags::kTrackFragmentAdvanceAscent)
                    ? fAdvanceBuffer[SkToInt(i)]
                    : 0.0f;

            fResult.fFragments.push_back({
                {
                    { {run.fFont, 1} },
                    { glyphs[i] },
                    { {0, 0} },
                    fDesc.fFlags & Shaper::kClusters
                        ? std::vector<size_t>{ fUTF8Offset + clusters[i] }
                        : std::vector<size_t>({}),
                },
                { fBox.x() + pos[i].fX, fBox.y() + pos[i].fY },
                advance, ascent,
                line_index,
                skia_rs_skottie_layers_is_shaper_whitespace(
                        static_cast<uint8_t>(fUTF8[clusters[i]]))
            });

            fResult.fMissingGlyphCount += (glyphs[i] == kMissingGlyphID);
        }
    }

    void commitConsolidatedRun(const skottie::Shaper::RunRec& run,
                               const SkGlyphID* glyphs,
                               const SkPoint* pos,
                               const uint32_t* clusters,
                               uint32_t) {
        if (fResult.fFragments.empty()) {
            fResult.fFragments.push_back({{{}, {}, {}, {}}, {fBox.x(), fBox.y()}, 0, 0, 0, false});
        }

        auto& current_glyphs = fResult.fFragments.back().fGlyphs;
        current_glyphs.fRuns.push_back(run);
        current_glyphs.fGlyphIDs.insert(current_glyphs.fGlyphIDs.end(), glyphs, glyphs + run.fSize);
        current_glyphs.fGlyphPos.insert(current_glyphs.fGlyphPos.end(), pos, pos + run.fSize);

        for (size_t i = 0; i < run.fSize; ++i) {
            fResult.fMissingGlyphCount += (glyphs[i] == kMissingGlyphID);
        }

        if (fDesc.fFlags & Shaper::kClusters) {
            current_glyphs.fClusters.reserve(current_glyphs.fClusters.size() + run.fSize);
            for (size_t i = 0; i < run.fSize; ++i) {
                current_glyphs.fClusters.push_back(fUTF8Offset + clusters[i]);
            }
        }
    }

    SkScalar ascent() const {
        return fDesc.fAscent ? fDesc.fAscent : fFirstLineAscent;
    }

    SkScalar trackingAdvance() const {
        return skia_rs_skottie_layers_shaper_tracking_advance(
                fDesc.fTextTracking, fFont.getSize(), fFont.getScaleX());
    }

    inline static constexpr SkGlyphID kMissingGlyphID = 0;

    const Shaper::TextDesc&              fDesc;
    const SkRect&                        fBox;
    const float                          fHAlignFactor;
    SkFont                               fFont;
    const sk_sp<SkFontMgr>               fFontMgr;
    std::unique_ptr<SkShaper>            fShaper;
    sk_sp<SkShapers::Factory>            fShapingFactory;

    AutoSTMalloc<64, SkGlyphID>          fLineGlyphs;
    AutoSTMalloc<64, SkPoint>            fLinePos;
    AutoSTMalloc<64, uint32_t>           fLineClusters;
    STArray<16, skottie::Shaper::RunRec> fLineRuns;
    size_t                               fLineGlyphCount = 0;

    STArray<64, float, true>             fAdvanceBuffer;

    SkPoint                              fCurrentPosition{0, 0};
    SkPoint                              fOffset{0, 0};
    SkVector                             fPendingLineAdvance{0, 0};
    uint32_t                             fLineCount = 0;
    float                                fFirstLineAscent = 0,
                                         fLastLineDescent = 0;

    const char*                          fUTF8       = nullptr;
    size_t                               fUTF8Len    = 0;
    size_t                               fUTF8Offset = 0;

    Shaper::Result                       fResult;
};

Shaper::Result ShapeImpl(const SkString& txt, const Shaper::TextDesc& desc,
                         const SkRect& box, const sk_sp<SkFontMgr>& fontmgr,
                         const sk_sp<SkShapers::Factory>& shapingFactory,
                         SkSize* shaped_size) {
    struct LineCtx {
        ResultBuilder* builder;
        const char*    begin;
    } lctx{nullptr, txt.c_str()};

    ResultBuilder rbuilder(desc, box, fontmgr, shapingFactory);
    lctx.builder = &rbuilder;

    auto on_line = [](void* ctx, size_t start, size_t end) {
        auto* c = static_cast<LineCtx*>(ctx);
        c->builder->shapeLine(c->begin + start, c->begin + end, start);
    };

    skia_rs_skottie_layers_split_explicit_lines(
            reinterpret_cast<const uint8_t*>(txt.c_str()), txt.size(), on_line, &lctx);

    return rbuilder.finalize(shaped_size);
}

bool result_fits(const Shaper::Result& res, const SkSize& res_size,
                 const SkRect& box, const Shaper::TextDesc& desc) {
    return skia_rs_skottie_layers_shaper_result_fits(
            desc.fMaxLines,
            !res.fFragments.empty(),
            res.fFragments.empty() ? 0 : res.fFragments.back().fLineIndex,
            res_size.width(),
            res_size.height(),
            box.width(),
            box.height());
}

Shaper::Result ShapeToFit(const SkString& txt, const Shaper::TextDesc& orig_desc,
                          const SkRect& box, const sk_sp<SkFontMgr>& fontmgr,
                          const sk_sp<SkShapers::Factory>& shapingFactory) {
    Shaper::Result best_result;
    if (box.isEmpty() || orig_desc.fTextSize <= 0) {
        return best_result;
    }

    auto desc = orig_desc;
    auto state = skia_rs_skottie_layers_shape_to_fit_init(
            desc.fTextSize, desc.fMinTextSize, desc.fMaxTextSize);

    static constexpr size_t kMaxIter = 16;
    for (size_t i = 0; i < kMaxIter; ++i) {
        desc.fTextSize   = state.try_scale * orig_desc.fTextSize;
        desc.fLineHeight = state.try_scale * orig_desc.fLineHeight;
        desc.fLineShift  = state.try_scale * orig_desc.fLineShift;
        desc.fAscent     = state.try_scale * orig_desc.fAscent;

        SkSize res_size = {0, 0};
        auto res = ShapeImpl(txt, desc, box, fontmgr, shapingFactory, &res_size);

        const bool fits = result_fits(res, res_size, box, desc);
        if (fits) {
            best_result = std::move(res);
            best_result.fScale = state.try_scale;
        }

        if (!skia_rs_skottie_layers_shape_to_fit_step(&state, fits)) {
            break;
        }
    }

    return best_result;
}

class AdjustedText {
public:
    AdjustedText(const SkString& txt, const Shaper::TextDesc& desc, SkUnicode* unicode)
        : fText(txt) {
        switch (desc.fCapitalization) {
        case Shaper::Capitalization::kNone:
            break;
        case Shaper::Capitalization::kUpperCase:
            if (unicode) {
                fText = unicode->toUpper(fText);
            }
            break;
        }
    }

    operator const SkString&() const { return fText; }

private:
    SkString fText;
};

} // namespace

Shaper::Result Shaper::Shape(const SkString& text, const TextDesc& desc, const SkPoint& point,
                             const sk_sp<SkFontMgr>& fontmgr,
                             const sk_sp<SkShapers::Factory>& shapingFactory) {
    const AdjustedText adjText(text, desc, shapingFactory->getUnicode());

    return (desc.fResize == ResizePolicy::kScaleToFit ||
            desc.fResize == ResizePolicy::kDownscaleToFit)
            ? Result()
            : ShapeImpl(adjText, desc, SkRect::MakeEmpty().makeOffset(point.x(), point.y()),
                        fontmgr, shapingFactory, nullptr);
}

Shaper::Result Shaper::Shape(const SkString& text, const TextDesc& desc, const SkRect& box,
                             const sk_sp<SkFontMgr>& fontmgr,
                             const sk_sp<SkShapers::Factory>& shapingFactory) {
    const AdjustedText adjText(text, desc, shapingFactory->getUnicode());

    switch (desc.fResize) {
    case ResizePolicy::kNone:
        return ShapeImpl(adjText, desc, box, fontmgr, shapingFactory, nullptr);
    case ResizePolicy::kScaleToFit:
        return ShapeToFit(adjText, desc, box, fontmgr, shapingFactory);
    case ResizePolicy::kDownscaleToFit: {
        SkSize size;
        auto result = ShapeImpl(adjText, desc, box, fontmgr, shapingFactory, &size);
        return result_fits(result, size, box, desc)
                ? result
                : ShapeToFit(adjText, desc, box, fontmgr, shapingFactory);
    }
    }

    SkUNREACHABLE;
}

SkRect Shaper::ShapedGlyphs::computeBounds(BoundsType btype) const {
    auto bounds = SkRect::MakeEmpty();
    AutoSTArray<16, SkRect> glyphBounds;

    size_t offset = 0;
    for (const auto& run : fRuns) {
        SkRect font_bounds;
        if (btype == BoundsType::kConservative) {
            font_bounds = SkFontPriv::GetFontBounds(run.fFont);
            if (font_bounds.isEmpty()) {
                btype = BoundsType::kTight;
            }
        }

        switch (btype) {
        case BoundsType::kConservative: {
            SkRect run_bounds = SkRect::BoundsOrEmpty({fGlyphPos.data() + offset, run.fSize});
            run_bounds.fLeft   += font_bounds.left();
            run_bounds.fTop    += font_bounds.top();
            run_bounds.fRight  += font_bounds.right();
            run_bounds.fBottom += font_bounds.bottom();
            bounds.join(run_bounds);
        } break;
        case BoundsType::kTight: {
            glyphBounds.reset(SkToInt(run.fSize));
            run.fFont.getBounds({fGlyphIDs.data() + offset, run.fSize}, glyphBounds, nullptr);
            for (size_t i = 0; i < run.fSize; ++i) {
                bounds.join(glyphBounds[SkToInt(i)].makeOffset(fGlyphPos[offset + i]));
            }
        } break;
        }

        offset += run.fSize;
    }

    return bounds;
}

void Shaper::ShapedGlyphs::draw(SkCanvas* canvas,
                                const SkPoint& origin,
                                const SkPaint& paint) const {
    size_t offset = 0;
    for (const auto& run : fRuns) {
        canvas->drawGlyphs({fGlyphIDs.data() + offset, run.fSize},
                           {fGlyphPos.data() + offset, run.fSize},
                           origin,
                           run.fFont,
                           paint);
        offset += run.fSize;
    }
}

SkRect Shaper::Result::computeVisualBounds() const {
    auto bounds = SkRect::MakeEmpty();
    for (const auto& frag : fFragments) {
        bounds.join(frag.fGlyphs.computeBounds(ShapedGlyphs::BoundsType::kTight)
                                .makeOffset(frag.fOrigin));
    }
    return bounds;
}

// ============================================================================
// 25. text/Unicode.cpp
// ============================================================================

namespace {

class IntersectingBreakIterator final : public SkBreakIterator {
public:
    IntersectingBreakIterator(std::unique_ptr<SkBreakIterator> a,
                              std::unique_ptr<SkBreakIterator> b)
        : fA(std::move(a))
        , fB(std::move(b))
        , fState(skia_rs_skottie_layers_intersect_break_init()) {
        SkASSERT(fA);
        SkASSERT(fB);
    }

    Position first() override {
        const Position pa = fA->first();
        SkAssertResult(fB->first() == pa);
        return skia_rs_skottie_layers_intersect_break_set_first(&fState, pa);
    }

    Position current() override {
        return fState.current;
    }

    bool isDone() override {
        SkASSERT((fA->isDone() || fB->isDone()) == fState.done);
        return fState.done;
    }

    Position next() override {
        SkASSERT(fState.done || (fA->current() == fB->current()));
        Position pos_a = fState.current;
        Position pos_b = fState.current;
        bool done = fState.done;

        while (!done) {
            const uint8_t action = skia_rs_skottie_layers_intersect_break_next_action(
                    &fState, pos_a, pos_b);
            if (action == 1) {
                pos_a = fA->next();
                done = fA->isDone();
            } else if (action == 2) {
                pos_b = fB->next();
                done = fB->isDone();
            } else {
                break;
            }
            if (pos_a == pos_b) {
                break;
            }
        }

        return skia_rs_skottie_layers_intersect_break_finish_next(&fState, pos_a, pos_b, done);
    }

    bool setText(const char utftext8[], int utf8Units) override {
        skia_rs_skottie_layers_intersect_break_reset(&fState);
        return fA->setText(utftext8, utf8Units) && fB->setText(utftext8, utf8Units);
    }

    bool setText(const char16_t utftext16[], int utf16Units) override {
        skia_rs_skottie_layers_intersect_break_reset(&fState);
        return fA->setText(utftext16, utf16Units) && fB->setText(utftext16, utf16Units);
    }

    Status status() override {
        SkUNREACHABLE;
    }

private:
    const std::unique_ptr<SkBreakIterator> fA, fB;
    SkiaRsIntersectingBreakState           fState;
};

class StrictLinebreakUnicode final : public SkUnicode {
public:
    explicit StrictLinebreakUnicode(sk_sp<SkUnicode> uc) : fUnicode(std::move(uc)) {
        SkASSERT(fUnicode);
    }

    std::unique_ptr<SkBreakIterator> makeBreakIterator(const char locale[],
                                                       BreakType breakType) override {
        std::unique_ptr<SkBreakIterator> brk = fUnicode->makeBreakIterator(locale, breakType);
        if (!brk || breakType != BreakType::kLines) {
            return brk;
        }

        std::unique_ptr<SkBreakIterator> wbrk =
            fUnicode->makeBreakIterator(locale, BreakType::kWords);

        return wbrk
            ? std::make_unique<IntersectingBreakIterator>(std::move(brk), std::move(wbrk))
            : std::move(brk);
    }

    SkString toUpper(const SkString& str) override { return fUnicode->toUpper(str); }
    SkString toUpper(const SkString& str, const char* locale) override {
        return fUnicode->toUpper(str, locale);
    }
    bool isControl(SkUnichar utf8) override { return fUnicode->isControl(utf8); }
    bool isWhitespace(SkUnichar utf8) override { return fUnicode->isWhitespace(utf8); }
    bool isSpace(SkUnichar utf8) override { return fUnicode->isSpace(utf8); }
    bool isTabulation(SkUnichar utf8) override { return fUnicode->isTabulation(utf8); }
    bool isHardBreak(SkUnichar utf8) override { return fUnicode->isHardBreak(utf8); }
    bool isDefaultIgnorable(SkUnichar utf8) override { return fUnicode->isDefaultIgnorable(utf8); }
    bool isEmoji(SkUnichar utf8) override { return fUnicode->isEmoji(utf8); }
    bool isEmojiComponent(SkUnichar utf8) override { return fUnicode->isEmojiComponent(utf8); }
    bool isEmojiModifierBase(SkUnichar utf8) override {
        return fUnicode->isEmojiModifierBase(utf8);
    }
    bool isEmojiModifier(SkUnichar utf8) override { return fUnicode->isEmojiModifier(utf8); }
    bool isRegionalIndicator(SkUnichar utf8) override {
        return fUnicode->isRegionalIndicator(utf8);
    }
    bool isIdeographic(SkUnichar utf8) override { return fUnicode->isIdeographic(utf8); }
    std::unique_ptr<SkBidiIterator> makeBidiIterator(const uint16_t text[],
                                                     int count,
                                                     SkBidiIterator::Direction dir) override {
        return fUnicode->makeBidiIterator(text, count, dir);
    }
    std::unique_ptr<SkBidiIterator> makeBidiIterator(const char text[],
                                                     int count,
                                                     SkBidiIterator::Direction dir) override {
        return fUnicode->makeBidiIterator(text, count, dir);
    }
    std::unique_ptr<SkBreakIterator> makeBreakIterator(BreakType breakType) override {
        return fUnicode->makeBreakIterator(breakType);
    }
    bool getBidiRegions(const char utf8[],
                        int utf8Units,
                        TextDirection dir,
                        std::vector<BidiRegion>* results) override {
        return fUnicode->getBidiRegions(utf8, utf8Units, dir, results);
    }
    bool getWords(const char utf8[], int utf8Units, const char* locale,
                  std::vector<Position>* results) override {
        return fUnicode->getWords(utf8, utf8Units, locale, results);
    }
    bool getUtf8Words(const char utf8[],
                      int utf8Units,
                      const char* locale,
                      std::vector<Position>* results) override {
        return fUnicode->getUtf8Words(utf8, utf8Units, locale, results);
    }
    bool getSentences(const char utf8[],
                      int utf8Units,
                      const char* locale,
                      std::vector<Position>* results) override {
        return fUnicode->getSentences(utf8, utf8Units, locale, results);
    }
    bool computeCodeUnitFlags(char utf8[], int utf8Units, bool replaceTabs,
            skia_private::TArray<SkUnicode::CodeUnitFlags, true>* results) override {
        return fUnicode->computeCodeUnitFlags(utf8, utf8Units, replaceTabs, results);
    }
    bool computeCodeUnitFlags(char16_t utf16[], int utf16Units, bool replaceTabs,
            skia_private::TArray<SkUnicode::CodeUnitFlags, true>* results) override {
        return fUnicode->computeCodeUnitFlags(utf16, utf16Units, replaceTabs, results);
    }
    void reorderVisual(const BidiLevel runLevels[],
                       int levelsCount,
                       int32_t logicalFromVisual[]) override {
        return fUnicode->reorderVisual(runLevels, levelsCount, logicalFromVisual);
    }

private:
    const sk_sp<SkUnicode> fUnicode;
};

} // namespace

sk_sp<SkUnicode> SK_API MakeStrictLinebreakUnicode(sk_sp<SkUnicode> uc) {
    return uc ? sk_make_sp<StrictLinebreakUnicode>(std::move(uc)) : nullptr;
}

std::unique_ptr<SkBreakIterator> MakeIntersectingBreakIteratorForTesting(
        std::unique_ptr<SkBreakIterator> a, std::unique_ptr<SkBreakIterator> b) {
    return std::make_unique<IntersectingBreakIterator>(std::move(a), std::move(b));
}

} // namespace skottie
