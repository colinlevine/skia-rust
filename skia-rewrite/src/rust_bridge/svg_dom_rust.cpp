/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge implementing the 27 non-filter translation units in
// `modules/svg/src/*.cpp` by delegating logic to `skia-rs-svg-dom` via FFI.

#include "include/codec/SkCodec.h"
#include "include/codec/SkJpegDecoder.h"
#include "include/codec/SkPngDecoder.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkContourMeasure.h"
#include "include/core/SkData.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkOpenTypeSVGDecoder.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTextBlob.h"
#include "include/core/SkTileMode.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/effects/SkGradient.h"
#include "include/effects/SkLumaColorFilter.h"
#include "include/pathops/SkPathOps.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTPin.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/utils/SkParsePath.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/skshaper/include/SkShaper.h"
#include "modules/skshaper/include/SkShaper_factory.h"
#include "modules/svg/include/SkSVGAttribute.h"
#include "modules/svg/include/SkSVGAttributeParser.h"
#include "modules/svg/include/SkSVGCircle.h"
#include "modules/svg/include/SkSVGClipPath.h"
#include "modules/svg/include/SkSVGContainer.h"
#include "modules/svg/include/SkSVGDOM.h"
#include "modules/svg/include/SkSVGDefs.h"
#include "modules/svg/include/SkSVGEllipse.h"
#include "modules/svg/include/SkSVGFeBlend.h"
#include "modules/svg/include/SkSVGFeColorMatrix.h"
#include "modules/svg/include/SkSVGFeComponentTransfer.h"
#include "modules/svg/include/SkSVGFeComposite.h"
#include "modules/svg/include/SkSVGFeDisplacementMap.h"
#include "modules/svg/include/SkSVGFeFlood.h"
#include "modules/svg/include/SkSVGFeGaussianBlur.h"
#include "modules/svg/include/SkSVGFeImage.h"
#include "modules/svg/include/SkSVGFeLightSource.h"
#include "modules/svg/include/SkSVGFeLighting.h"
#include "modules/svg/include/SkSVGFeMerge.h"
#include "modules/svg/include/SkSVGFeMorphology.h"
#include "modules/svg/include/SkSVGFeOffset.h"
#include "modules/svg/include/SkSVGFeTurbulence.h"
#include "modules/svg/include/SkSVGFilter.h"
#include "modules/svg/include/SkSVGG.h"
#include "modules/svg/include/SkSVGGradient.h"
#include "modules/svg/include/SkSVGImage.h"
#include "modules/svg/include/SkSVGLine.h"
#include "modules/svg/include/SkSVGLinearGradient.h"
#include "modules/svg/include/SkSVGMask.h"
#include "modules/svg/include/SkSVGNode.h"
#include "modules/svg/include/SkSVGOpenTypeSVGDecoder.h"
#include "modules/svg/include/SkSVGPath.h"
#include "modules/svg/include/SkSVGPattern.h"
#include "modules/svg/include/SkSVGPoly.h"
#include "modules/svg/include/SkSVGRadialGradient.h"
#include "modules/svg/include/SkSVGRect.h"
#include "modules/svg/include/SkSVGRenderContext.h"
#include "modules/svg/include/SkSVGSVG.h"
#include "modules/svg/include/SkSVGShape.h"
#include "modules/svg/include/SkSVGStop.h"
#include "modules/svg/include/SkSVGText.h"
#include "modules/svg/include/SkSVGTransformableNode.h"
#include "modules/svg/include/SkSVGTypes.h"
#include "modules/svg/include/SkSVGUse.h"
#include "modules/svg/include/SkSVGValue.h"
#include "modules/svg/src/SkSVGRectPriv.h"
#include "modules/svg/src/SkSVGTextPriv.h"
#include "src/core/SkBase64.h"
#include "src/core/SkEnumerate.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTextBlobPriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkUTF.h"
#include "src/utils/SkOSPath.h"
#include "src/xml/SkDOM.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <optional>
#include <tuple>
#include <utility>
#include <vector>

using namespace skia_private;

// ============================================================================
// Rust FFI declarations (`skia-rs-ffi/src/svg_dom.rs`)
// ============================================================================

extern "C" {

struct SkiaRsSvgLength {
    float value;
    uint8_t unit;
};

struct SkiaRsSvgPoint {
    float x;
    float y;
};

struct SkiaRsSvgSize {
    float width;
    float height;
};

struct SkiaRsSvgRect {
    float left;
    float top;
    float right;
    float bottom;
};

struct SkiaRsSvgMatrix3 {
    float m[9];
};

struct SkiaRsSvgRSXform {
    float scos;
    float ssin;
    float tx;
    float ty;
};

struct SkiaRsSvgPreserveAspectRatio {
    uint8_t align;
    uint8_t scale;
};

struct SkiaRsSvgObbTransform {
    float offset_x;
    float offset_y;
    float scale_x;
    float scale_y;
};

struct SkiaRsSvgPosAttrs {
    float x;
    float y;
    float dx;
    float dy;
    float rotate;
    uint8_t implicit_rotate;
};

struct SkiaRsSvgPosAdjust {
    float offset_x;
    float offset_y;
    float rotation_rad;
};

using SkiaRsSvgBytesCb = void (*)(void* ctx, const uint8_t* data, size_t len);
using SkiaRsSvgStylePairCb = void (*)(void* ctx,
                                      const uint8_t* name,
                                      size_t name_len,
                                      const uint8_t* val,
                                      size_t val_len);
using SkiaRsSvgPointCb = void (*)(void* ctx, float x, float y);
using SkiaRsSvgLengthCb = void (*)(void* ctx, float value, uint8_t unit);
using SkiaRsSvgFloatCb = void (*)(void* ctx, float value);

// AttributeParser low-level tokenizers
bool skia_rs_svg_dom_match_string_token(const uint8_t* input, size_t len,
                                        const uint8_t* token, size_t token_len,
                                        size_t* out_consumed);
bool skia_rs_svg_dom_match_hex_token(const uint8_t* input, size_t len, size_t* out_consumed);
bool skia_rs_svg_dom_parse_ws_token(const uint8_t* input, size_t len, size_t* out_consumed);
bool skia_rs_svg_dom_parse_sep_token(const uint8_t* input, size_t len, size_t* out_consumed);
bool skia_rs_svg_dom_parse_comma_wsp_token(const uint8_t* input, size_t len, size_t* out_consumed);
bool skia_rs_svg_dom_parse_expected_string_token(const uint8_t* input, size_t len,
                                                 const uint8_t* expected, size_t expected_len,
                                                 size_t* out_consumed);
bool skia_rs_svg_dom_parse_scalar_token(const uint8_t* input, size_t len,
                                        float* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_int32_token(const uint8_t* input, size_t len,
                                       int32_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_escape(const uint8_t* input, size_t len,
                                  int32_t* out_cp, size_t* out_consumed);
bool skia_rs_svg_dom_parse_ident_token(const uint8_t* input, size_t len,
                                       SkiaRsSvgBytesCb cb, void* cb_ctx, size_t* out_consumed);
bool skia_rs_svg_dom_parse_length_unit_token(const uint8_t* input, size_t len,
                                             uint8_t* out_unit, size_t* out_consumed);
bool skia_rs_svg_dom_parse_named_color_token(const uint8_t* input, size_t len,
                                             uint32_t* out_color, size_t* out_consumed);
bool skia_rs_svg_dom_parse_hex_color_token(const uint8_t* input, size_t len,
                                           uint32_t* out_color, size_t* out_consumed);
bool skia_rs_svg_dom_parse_color_component_integral_token(const uint8_t* input, size_t len,
                                                          int32_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_color_component_fractional_token(const uint8_t* input, size_t len,
                                                            int32_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_color_component_scalar_token(const uint8_t* input, size_t len,
                                                        int32_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_color_component_token(const uint8_t* input, size_t len,
                                                 int32_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_rgb_color_token(const uint8_t* input, size_t len,
                                           uint32_t* out_color, size_t* out_consumed);
bool skia_rs_svg_dom_parse_rgba_color_token(const uint8_t* input, size_t len,
                                            uint32_t* out_color, size_t* out_consumed);
bool skia_rs_svg_dom_parse_color_token(const uint8_t* input, size_t len,
                                       uint32_t* out_color, size_t* out_consumed);

// AttributeParser high-level parsers
bool skia_rs_svg_dom_parse_color_type(const uint8_t* input, size_t len,
                                      uint32_t* out_color, size_t* out_consumed);
bool skia_rs_svg_dom_parse_svg_color_inner(const uint8_t* input, size_t len,
                                           uint8_t* out_kind, uint32_t* out_color,
                                           SkiaRsSvgBytesCb var_cb, void* var_ctx,
                                           size_t* out_consumed);
bool skia_rs_svg_dom_parse_svg_color(const uint8_t* input, size_t len,
                                     uint8_t* out_kind, uint32_t* out_color,
                                     SkiaRsSvgBytesCb var_cb, void* var_ctx,
                                     size_t* out_consumed);
bool skia_rs_svg_dom_parse_iri(const uint8_t* input, size_t len,
                               uint8_t* out_kind, SkiaRsSvgBytesCb str_cb, void* str_ctx,
                               size_t* out_consumed);
bool skia_rs_svg_dom_parse_func_iri_token(const uint8_t* input, size_t len,
                                          uint8_t* out_iri_kind,
                                          SkiaRsSvgBytesCb str_cb, void* str_ctx,
                                          size_t* out_consumed);
bool skia_rs_svg_dom_parse_func_iri(const uint8_t* input, size_t len,
                                    uint8_t* out_func_kind, uint8_t* out_iri_kind,
                                    SkiaRsSvgBytesCb str_cb, void* str_ctx,
                                    size_t* out_consumed);
bool skia_rs_svg_dom_parse_number(const uint8_t* input, size_t len,
                                  float* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_integer(const uint8_t* input, size_t len,
                                   int32_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_length(const uint8_t* input, size_t len,
                                  SkiaRsSvgLength* out_len, size_t* out_consumed);
bool skia_rs_svg_dom_parse_view_box(const uint8_t* input, size_t len,
                                    SkiaRsSvgRect* out_rect, size_t* out_consumed);
bool skia_rs_svg_dom_parse_matrix_token(const uint8_t* input, size_t len,
                                        SkiaRsSvgMatrix3* out_mat, size_t* out_consumed);
bool skia_rs_svg_dom_parse_translate_token(const uint8_t* input, size_t len,
                                           SkiaRsSvgMatrix3* out_mat, size_t* out_consumed);
bool skia_rs_svg_dom_parse_scale_token(const uint8_t* input, size_t len,
                                       SkiaRsSvgMatrix3* out_mat, size_t* out_consumed);
bool skia_rs_svg_dom_parse_rotate_token(const uint8_t* input, size_t len,
                                        SkiaRsSvgMatrix3* out_mat, size_t* out_consumed);
bool skia_rs_svg_dom_parse_skew_x_token(const uint8_t* input, size_t len,
                                        SkiaRsSvgMatrix3* out_mat, size_t* out_consumed);
bool skia_rs_svg_dom_parse_skew_y_token(const uint8_t* input, size_t len,
                                        SkiaRsSvgMatrix3* out_mat, size_t* out_consumed);
bool skia_rs_svg_dom_parse_transform(const uint8_t* input, size_t len,
                                     SkiaRsSvgMatrix3* out_mat, size_t* out_consumed);
bool skia_rs_svg_dom_parse_paint(const uint8_t* input, size_t len,
                                 uint8_t* out_paint_kind, uint8_t* out_color_kind,
                                 uint32_t* out_color, uint8_t* out_iri_kind,
                                 SkiaRsSvgBytesCb iri_cb, void* iri_ctx,
                                 SkiaRsSvgBytesCb var_cb, void* var_ctx,
                                 size_t* out_consumed);
bool skia_rs_svg_dom_parse_line_cap(const uint8_t* input, size_t len,
                                    uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_line_join(const uint8_t* input, size_t len,
                                     uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_obb_units(const uint8_t* input, size_t len,
                                     uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_points(const uint8_t* input, size_t len,
                                  SkiaRsSvgPointCb cb, void* cb_ctx, size_t* out_consumed);
bool skia_rs_svg_dom_parse_fill_rule(const uint8_t* input, size_t len,
                                     uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_visibility(const uint8_t* input, size_t len,
                                      uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_dash_array(const uint8_t* input, size_t len,
                                      uint8_t* out_kind,
                                      SkiaRsSvgLengthCb cb, void* cb_ctx, size_t* out_consumed);
bool skia_rs_svg_dom_parse_font_family(const uint8_t* input, size_t len,
                                       uint8_t* out_kind,
                                       SkiaRsSvgBytesCb cb, void* cb_ctx, size_t* out_consumed);
bool skia_rs_svg_dom_parse_font_size(const uint8_t* input, size_t len,
                                     uint8_t* out_kind, SkiaRsSvgLength* out_len,
                                     size_t* out_consumed);
bool skia_rs_svg_dom_parse_font_style(const uint8_t* input, size_t len,
                                      uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_font_weight(const uint8_t* input, size_t len,
                                       uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_text_anchor(const uint8_t* input, size_t len,
                                       uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_preserve_aspect_ratio(const uint8_t* input, size_t len,
                                                 SkiaRsSvgPreserveAspectRatio* in_out_par,
                                                 size_t* out_consumed);
bool skia_rs_svg_dom_parse_length_list(const uint8_t* input, size_t len,
                                       SkiaRsSvgLengthCb cb, void* cb_ctx, size_t* out_consumed);
bool skia_rs_svg_dom_parse_number_list(const uint8_t* input, size_t len,
                                       SkiaRsSvgFloatCb cb, void* cb_ctx, size_t* out_consumed);
bool skia_rs_svg_dom_parse_colorspace(const uint8_t* input, size_t len,
                                      uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_display(const uint8_t* input, size_t len,
                                   uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_spread_method(const uint8_t* input, size_t len,
                                         uint8_t* out_val, size_t* out_consumed);
bool skia_rs_svg_dom_parse_xml_space(const uint8_t* input, size_t len,
                                     uint8_t* out_val, size_t* out_consumed);
void skia_rs_svg_dom_parse_style(const uint8_t* input, size_t len,
                                 SkiaRsSvgStylePairCb cb, void* cb_ctx);

// Length, OBB, ViewBox, <svg>, <image>
float skia_rs_svg_dom_resolve_length(SkiaRsSvgSize viewport, float dpi,
                                     SkiaRsSvgLength length, uint8_t length_type);
SkiaRsSvgRect skia_rs_svg_dom_resolve_rect(SkiaRsSvgSize viewport, float dpi,
                                           SkiaRsSvgLength x, SkiaRsSvgLength y,
                                           SkiaRsSvgLength w, SkiaRsSvgLength h);
SkiaRsSvgRect skia_rs_svg_dom_resolve_obb_rect(SkiaRsSvgSize viewport, float dpi,
                                               SkiaRsSvgLength x, SkiaRsSvgLength y,
                                               SkiaRsSvgLength w, SkiaRsSvgLength h,
                                               uint8_t units, SkiaRsSvgObbTransform obbt);
SkiaRsSvgMatrix3 skia_rs_svg_dom_compute_viewbox_matrix(SkiaRsSvgRect view_box,
                                                        SkiaRsSvgRect view_port,
                                                        SkiaRsSvgPreserveAspectRatio par);
bool skia_rs_svg_dom_resolve_svg_viewport(bool is_inner,
                                          SkiaRsSvgLength x, SkiaRsSvgLength y,
                                          SkiaRsSvgLength w, SkiaRsSvgLength h,
                                          bool has_view_box, SkiaRsSvgRect view_box,
                                          SkiaRsSvgPreserveAspectRatio par,
                                          SkiaRsSvgSize viewport, float dpi,
                                          SkiaRsSvgMatrix3* out_matrix,
                                          SkiaRsSvgSize* out_viewport);
SkiaRsSvgSize skia_rs_svg_dom_resolve_svg_intrinsic_size(SkiaRsSvgLength w, SkiaRsSvgLength h,
                                                         SkiaRsSvgSize viewport, float dpi);
SkiaRsSvgRect skia_rs_svg_dom_resolve_image_dst_rect(SkiaRsSvgRect image_bounds,
                                                     SkiaRsSvgRect view_port,
                                                     SkiaRsSvgPreserveAspectRatio par);

// Shapes
void skia_rs_svg_dom_resolve_optional_radii(bool has_rx, SkiaRsSvgLength rx,
                                            bool has_ry, SkiaRsSvgLength ry,
                                            SkiaRsSvgSize viewport, float dpi,
                                            float* out_rx, float* out_ry);
void skia_rs_svg_dom_resolve_svg_rect(SkiaRsSvgLength x, SkiaRsSvgLength y,
                                      SkiaRsSvgLength w, SkiaRsSvgLength h,
                                      bool has_rx, SkiaRsSvgLength rx,
                                      bool has_ry, SkiaRsSvgLength ry,
                                      SkiaRsSvgSize viewport, float dpi,
                                      SkiaRsSvgRect* out_rect, float* out_rx, float* out_ry);
void skia_rs_svg_dom_resolve_circle(SkiaRsSvgLength cx, SkiaRsSvgLength cy, SkiaRsSvgLength r,
                                    SkiaRsSvgSize viewport, float dpi,
                                    float* out_cx, float* out_cy, float* out_r);
SkiaRsSvgRect skia_rs_svg_dom_resolve_ellipse(SkiaRsSvgLength cx, SkiaRsSvgLength cy,
                                              bool has_rx, SkiaRsSvgLength rx,
                                              bool has_ry, SkiaRsSvgLength ry,
                                              SkiaRsSvgSize viewport, float dpi);
void skia_rs_svg_dom_resolve_line(SkiaRsSvgLength x1, SkiaRsSvgLength y1,
                                  SkiaRsSvgLength x2, SkiaRsSvgLength y2,
                                  SkiaRsSvgSize viewport, float dpi,
                                  SkiaRsSvgPoint* out_p0, SkiaRsSvgPoint* out_p1);
SkiaRsSvgMatrix3 skia_rs_svg_dom_resolve_clip_matrix(SkiaRsSvgObbTransform obbt);
bool skia_rs_svg_dom_image_should_prepare(bool href_non_empty, float width_val, float height_val);
bool skia_rs_svg_dom_use_needs_translate(float x_val, float y_val);
SkiaRsSvgRect skia_rs_svg_dom_resolve_use_obb(SkiaRsSvgRect ref_bounds,
                                              SkiaRsSvgLength x, SkiaRsSvgLength y,
                                              SkiaRsSvgSize viewport, float dpi);

// Paint, Opacity, Dash, Gradients, Mask, Pattern
bool skia_rs_svg_dom_should_render_node(uint8_t visibility, bool has_display, uint8_t display);
uint8_t skia_rs_svg_dom_decide_opacity_action(float opacity, bool is_leaf,
                                              bool has_fill, bool has_stroke, bool has_filter,
                                              float* out_val);
float skia_rs_svg_dom_resolve_paint_alpha(float initial_alpha, float paint_opacity,
                                          float deferred_paint_opacity);
void skia_rs_svg_dom_resolve_dash_effect(const SkiaRsSvgLength* dashes, size_t dash_count,
                                         SkiaRsSvgLength dash_offset,
                                         SkiaRsSvgSize viewport, float dpi,
                                         SkiaRsSvgFloatCb cb, void* cb_ctx, float* out_phase);
float skia_rs_svg_dom_resolve_stop_offset(SkiaRsSvgLength offset);
void skia_rs_svg_dom_resolve_stop_color4f(uint32_t argb, float stop_opacity, float* out_rgba);
SkiaRsSvgMatrix3 skia_rs_svg_dom_resolve_gradient_local_matrix(SkiaRsSvgObbTransform obbt,
                                                               SkiaRsSvgMatrix3 grad_transform);
void skia_rs_svg_dom_resolve_linear_gradient(SkiaRsSvgLength x1, SkiaRsSvgLength y1,
                                             SkiaRsSvgLength x2, SkiaRsSvgLength y2,
                                             uint8_t units, SkiaRsSvgSize viewport, float dpi,
                                             SkiaRsSvgPoint* out_p0, SkiaRsSvgPoint* out_p1);
void skia_rs_svg_dom_resolve_radial_gradient(SkiaRsSvgLength cx, SkiaRsSvgLength cy,
                                             SkiaRsSvgLength r,
                                             bool has_fx, SkiaRsSvgLength fx,
                                             bool has_fy, SkiaRsSvgLength fy,
                                             uint8_t units, SkiaRsSvgSize viewport, float dpi,
                                             SkiaRsSvgPoint* out_center, SkiaRsSvgPoint* out_focal,
                                             float* out_radius, bool* out_use_solid,
                                             bool* out_use_conical);
bool skia_rs_svg_dom_mask_needs_srgb_to_linear(uint8_t color_interpolation);
SkiaRsSvgRect skia_rs_svg_dom_resolve_pattern_tile(bool has_x, SkiaRsSvgLength x,
                                                   bool has_y, SkiaRsSvgLength y,
                                                   bool has_w, SkiaRsSvgLength w,
                                                   bool has_h, SkiaRsSvgLength h,
                                                   SkiaRsSvgSize viewport, float dpi);

// DOM Tag / Legacy Attr Lookup & OpenType-SVG Helpers
bool skia_rs_svg_dom_lookup_tag(const uint8_t* name, size_t len, uint8_t* out_tag);
bool skia_rs_svg_dom_lookup_legacy_attr(const uint8_t* name, size_t len,
                                        uint8_t* out_attr_id, uint8_t* out_kind);
bool skia_rs_svg_dom_extract_data_uri_base64(const uint8_t* prefix, size_t prefix_len,
                                             const uint8_t* uri, size_t uri_len,
                                             size_t* out_offset, size_t* out_len);
void skia_rs_svg_dom_format_opentype_color_id(uint32_t index, SkiaRsSvgBytesCb cb, void* cb_ctx);
void skia_rs_svg_dom_format_opentype_glyph_id(uint32_t glyph_id, SkiaRsSvgBytesCb cb, void* cb_ctx);

// Text Layout
int32_t skia_rs_svg_dom_resolve_font_weight(uint8_t weight);
int32_t skia_rs_svg_dom_resolve_font_slant(uint8_t style);
float skia_rs_svg_dom_compute_alignment_factor(uint8_t anchor);
int32_t skia_rs_svg_dom_filter_xml_space_char(int32_t ch, uint8_t xml_space, bool prev_char_space);
SkiaRsSvgPosAttrs skia_rs_svg_dom_apply_local_pos_attrs(SkiaRsSvgPosAttrs base,
                                                        size_t local_char_index,
                                                        const float* xs, size_t xs_len,
                                                        const float* ys, size_t ys_len,
                                                        const float* dxs, size_t dxs_len,
                                                        const float* dys, size_t dys_len,
                                                        const float* rotates, size_t rotates_len);
float skia_rs_svg_dom_resolve_text_path_start_offset(SkiaRsSvgLength offset, float path_length,
                                                     SkiaRsSvgSize viewport, float dpi);
bool skia_rs_svg_dom_find_contour_at_offset(const float* contour_lengths, size_t contour_count,
                                            float offset, size_t* out_idx, float* out_local_offset);
SkiaRsSvgRSXform skia_rs_svg_dom_compute_glyph_xform_linear(SkiaRsSvgPoint chunk_pos,
                                                            SkiaRsSvgPoint glyph_pos,
                                                            SkiaRsSvgPosAdjust pos_adjust,
                                                            SkiaRsSvgPoint chunk_advance,
                                                            float alignment_factor);
float skia_rs_svg_dom_compute_text_path_glyph_offset(SkiaRsSvgPoint chunk_pos,
                                                     SkiaRsSvgPoint glyph_pos,
                                                     SkiaRsSvgPosAdjust pos_adjust,
                                                     SkiaRsSvgPoint chunk_advance,
                                                     float alignment_factor,
                                                     float glyph_width);
SkiaRsSvgRSXform skia_rs_svg_dom_compute_glyph_xform_on_path(SkiaRsSvgMatrix3 path_matrix,
                                                             float glyph_width,
                                                             SkiaRsSvgPosAdjust pos_adjust);
bool skia_rs_svg_dom_is_allowed_text_child_tag(uint8_t tag);

}  // extern "C"

// ============================================================================
// C++ <-> Rust conversion helpers
// ============================================================================

namespace {

inline SkiaRsSvgLength to_rs_len(const SkSVGLength& l) {
    return {l.value(), static_cast<uint8_t>(l.unit())};
}

inline SkSVGLength from_rs_len(SkiaRsSvgLength l) {
    return SkSVGLength(l.value, static_cast<SkSVGLength::Unit>(l.unit));
}

inline SkiaRsSvgSize to_rs_size(const SkSize& s) {
    return {s.width(), s.height()};
}

inline SkSize from_rs_size(SkiaRsSvgSize s) {
    return SkSize::Make(s.width, s.height);
}

inline SkiaRsSvgRect to_rs_rect(const SkRect& r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline SkRect from_rs_rect(SkiaRsSvgRect r) {
    return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline SkiaRsSvgMatrix3 to_rs_mat(const SkMatrix& m) {
    SkiaRsSvgMatrix3 out;
    m.get9(out.m);
    return out;
}

inline SkMatrix from_rs_mat(SkiaRsSvgMatrix3 m) {
    SkMatrix out;
    out.set9(m.m);
    return out;
}

inline SkiaRsSvgPreserveAspectRatio to_rs_par(SkSVGPreserveAspectRatio par) {
    return {static_cast<uint8_t>(par.fAlign), static_cast<uint8_t>(par.fScale)};
}

inline SkSVGPreserveAspectRatio from_rs_par(SkiaRsSvgPreserveAspectRatio par) {
    return {static_cast<SkSVGPreserveAspectRatio::Align>(par.align),
            static_cast<SkSVGPreserveAspectRatio::Scale>(par.scale)};
}

inline SkiaRsSvgObbTransform to_rs_obbt(SkSVGRenderContext::OBBTransform o) {
    return {o.offset.x, o.offset.y, o.scale.x, o.scale.y};
}

inline float lctx_dpi(const SkSVGLengthContext& lctx) {
    return lctx.resolve(SkSVGLength(1.0f, SkSVGLength::Unit::kIN),
                        SkSVGLengthContext::LengthType::kHorizontal);
}

inline void cb_set_string(void* ctx, const uint8_t* data, size_t len) {
    auto* s = static_cast<SkString*>(ctx);
    s->set(reinterpret_cast<const char*>(data), len);
}

inline void cb_append_string(void* ctx, const uint8_t* data, size_t len) {
    auto* s = static_cast<SkString*>(ctx);
    s->append(reinterpret_cast<const char*>(data), len);
}

inline void cb_push_var(void* ctx, const uint8_t* data, size_t len) {
    auto* vars = static_cast<SkSVGColor::Vars*>(ctx);
    vars->emplace_back(reinterpret_cast<const char*>(data), len);
}

inline void cb_push_point(void* ctx, float x, float y) {
    auto* pts = static_cast<SkSVGPointsType*>(ctx);
    pts->push_back(SkPoint::Make(x, y));
}

inline void cb_push_length(void* ctx, float val, uint8_t unit) {
    auto* vec = static_cast<std::vector<SkSVGLength>*>(ctx);
    vec->emplace_back(val, static_cast<SkSVGLength::Unit>(unit));
}

inline void cb_push_float(void* ctx, float val) {
    auto* vec = static_cast<std::vector<SkSVGNumberType>*>(ctx);
    vec->push_back(val);
}

inline void cb_push_scalar_array(void* ctx, float val) {
    auto* arr = static_cast<STArray<128, SkScalar, true>*>(ctx);
    arr->push_back(val);
}

inline SkSVGColor make_svg_color(uint8_t kind, uint32_t color, SkSVGColor::Vars&& vars) {
    auto t = static_cast<SkSVGColor::Type>(kind);
    if (t == SkSVGColor::Type::kColor) {
        return SkSVGColor(color, std::move(vars));
    }
    return SkSVGColor(t, std::move(vars));
}

}  // namespace

// ============================================================================
// 1. SkSVGAttribute.cpp
// ============================================================================

SkSVGPresentationAttributes SkSVGPresentationAttributes::MakeInitial() {
    SkSVGPresentationAttributes result;

    result.fFill.set(SkSVGPaint(SkSVGColor(SK_ColorBLACK)));
    result.fFillOpacity.set(SkSVGNumberType(1));
    result.fFillRule.set(SkSVGFillRule(SkSVGFillRule::Type::kNonZero));
    result.fClipRule.set(SkSVGFillRule(SkSVGFillRule::Type::kNonZero));

    result.fStroke.set(SkSVGPaint(SkSVGPaint::Type::kNone));
    result.fStrokeDashArray.set(SkSVGDashArray(SkSVGDashArray::Type::kNone));
    result.fStrokeDashOffset.set(SkSVGLength(0));
    result.fStrokeLineCap.set(SkSVGLineCap::kButt);
    result.fStrokeLineJoin.set(SkSVGLineJoin(SkSVGLineJoin::Type::kMiter));
    result.fStrokeMiterLimit.set(SkSVGNumberType(4));
    result.fStrokeOpacity.set(SkSVGNumberType(1));
    result.fStrokeWidth.set(SkSVGLength(1));

    result.fVisibility.set(SkSVGVisibility(SkSVGVisibility::Type::kVisible));

    result.fColor.set(SkSVGColorType(SK_ColorBLACK));
    result.fColorInterpolation.set(SkSVGColorspace::kSRGB);
    result.fColorInterpolationFilters.set(SkSVGColorspace::kLinearRGB);

    result.fFontFamily.init("Sans");
    result.fFontStyle.init(SkSVGFontStyle::Type::kNormal);
    result.fFontSize.init(SkSVGLength(24));
    result.fFontWeight.init(SkSVGFontWeight::Type::kNormal);
    result.fTextAnchor.init(SkSVGTextAnchor::Type::kStart);

    result.fDisplay.init(SkSVGDisplay::kInline);

    result.fStopColor.set(SkSVGColor(SK_ColorBLACK));
    result.fStopOpacity.set(SkSVGNumberType(1));
    result.fFloodColor.set(SkSVGColor(SK_ColorBLACK));
    result.fFloodOpacity.set(SkSVGNumberType(1));
    result.fLightingColor.set(SkSVGColor(SK_ColorWHITE));

    return result;
}

// ============================================================================
// 2. SkSVGAttributeParser.cpp
// ============================================================================

SkSVGAttributeParser::SkSVGAttributeParser(const char attributeString[])
    : fCurPos(attributeString), fEndPos(fCurPos + strlen(attributeString)) {}

bool SkSVGAttributeParser::matchStringToken(const char* token, const char** newPos) const {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_match_string_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            reinterpret_cast<const uint8_t*>(token),
            strlen(token),
            &consumed);
    if (ok && newPos) {
        *newPos = fCurPos + consumed;
    }
    return ok;
}

bool SkSVGAttributeParser::matchHexToken(const char** newPos) const {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_match_hex_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &consumed);
    *newPos = fCurPos + consumed;
    return ok;
}

bool SkSVGAttributeParser::parseEOSToken() {
    return fCurPos == fEndPos;
}

bool SkSVGAttributeParser::parseSepToken() {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_sep_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseWSToken() {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_ws_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseCommaWspToken() {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_comma_wsp_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseExpectedStringToken(const char* expected) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_expected_string_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            reinterpret_cast<const uint8_t*>(expected),
            strlen(expected),
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseScalarToken(SkScalar* res) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_scalar_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            res,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseInt32Token(int32_t* res) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_int32_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            res,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseEscape(SkUnichar* c) {
    size_t consumed = 0;
    int32_t cp = 0xFFFD;
    const bool ok = skia_rs_svg_dom_parse_escape(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &cp,
            &consumed);
    if (ok) {
        *c = cp;
        fCurPos += consumed;
    } else {
        *c = 0xFFFD;
    }
    return ok;
}

bool SkSVGAttributeParser::parseIdentToken(SkString* ident) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_ident_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            cb_append_string,
            ident,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseLengthUnitToken(SkSVGLength::Unit* unit) {
    size_t consumed = 0;
    uint8_t u = 0;
    const bool ok = skia_rs_svg_dom_parse_length_unit_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &u,
            &consumed);
    if (ok) {
        *unit = static_cast<SkSVGLength::Unit>(u);
    }
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseNamedColorToken(SkColor* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_named_color_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseHexColorToken(SkColor* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_hex_color_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseColorComponentIntegralToken(int32_t* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_color_component_integral_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseColorComponentFractionalToken(int32_t* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_color_component_fractional_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseColorComponentScalarToken(int32_t* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_color_component_scalar_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseColorComponentToken(int32_t* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_color_component_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseRGBColorToken(SkColor* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_rgb_color_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseRGBAColorToken(SkColor* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_rgba_color_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseColorToken(SkColor* c) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_color_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            c,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseSVGColorType(SkSVGColorType* color) {
    return this->parseColorToken(color);
}

template <>
bool SkSVGAttributeParser::parse(SkSVGColorType* color) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_color_type(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            color,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseSVGColor(SkSVGColor* color, SkSVGColor::Vars&& vars) {
    size_t consumed = 0;
    uint8_t kind = 0;
    uint32_t c = SK_ColorBLACK;
    const bool ok = skia_rs_svg_dom_parse_svg_color_inner(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &kind,
            &c,
            cb_push_var,
            &vars,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *color = make_svg_color(kind, c, std::move(vars));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGColor* color) {
    size_t consumed = 0;
    uint8_t kind = 0;
    uint32_t c = SK_ColorBLACK;
    SkSVGColor::Vars vars;
    const bool ok = skia_rs_svg_dom_parse_svg_color(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &kind,
            &c,
            cb_push_var,
            &vars,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *color = make_svg_color(kind, c, std::move(vars));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGIRI* iri) {
    size_t consumed = 0;
    uint8_t kind = 0;
    SkString str;
    const bool ok = skia_rs_svg_dom_parse_iri(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &kind,
            cb_set_string,
            &str,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *iri = SkSVGIRI(static_cast<SkSVGIRI::Type>(kind), str);
    }
    return ok;
}

bool SkSVGAttributeParser::parseFuncIRI(SkSVGFuncIRI* iri) {
    size_t consumed = 0;
    uint8_t iri_kind = 0;
    SkString str;
    const bool ok = skia_rs_svg_dom_parse_func_iri_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &iri_kind,
            cb_set_string,
            &str,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *iri = SkSVGFuncIRI(SkSVGIRI(static_cast<SkSVGIRI::Type>(iri_kind), str));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGStringType* result) {
    if (this->parseEOSToken()) {
        return false;
    }
    *result = SkSVGStringType(fCurPos);
    fCurPos += result->size();
    return this->parseEOSToken();
}

template <>
bool SkSVGAttributeParser::parse(SkSVGNumberType* number) {
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_number(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            number,
            &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseInteger(SkSVGIntegerType* number) {
    size_t consumed = 0;
    int32_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_integer(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *number = v;
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGLength* length) {
    size_t consumed = 0;
    SkiaRsSvgLength l{};
    const bool ok = skia_rs_svg_dom_parse_length(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &l,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *length = from_rs_len(l);
    }
    return ok;
}

bool SkSVGAttributeParser::parseViewBox(SkSVGViewBoxType* vb) {
    size_t consumed = 0;
    SkiaRsSvgRect r{};
    const bool ok = skia_rs_svg_dom_parse_view_box(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &r,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *vb = from_rs_rect(r);
    }
    return ok;
}

bool SkSVGAttributeParser::parseMatrixToken(SkMatrix* matrix) {
    size_t consumed = 0;
    SkiaRsSvgMatrix3 m{};
    const bool ok = skia_rs_svg_dom_parse_matrix_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &m,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *matrix = from_rs_mat(m);
    }
    return ok;
}

bool SkSVGAttributeParser::parseTranslateToken(SkMatrix* matrix) {
    size_t consumed = 0;
    SkiaRsSvgMatrix3 m{};
    const bool ok = skia_rs_svg_dom_parse_translate_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &m,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *matrix = from_rs_mat(m);
    }
    return ok;
}

bool SkSVGAttributeParser::parseScaleToken(SkMatrix* matrix) {
    size_t consumed = 0;
    SkiaRsSvgMatrix3 m{};
    const bool ok = skia_rs_svg_dom_parse_scale_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &m,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *matrix = from_rs_mat(m);
    }
    return ok;
}

bool SkSVGAttributeParser::parseRotateToken(SkMatrix* matrix) {
    size_t consumed = 0;
    SkiaRsSvgMatrix3 m{};
    const bool ok = skia_rs_svg_dom_parse_rotate_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &m,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *matrix = from_rs_mat(m);
    }
    return ok;
}

bool SkSVGAttributeParser::parseSkewXToken(SkMatrix* matrix) {
    size_t consumed = 0;
    SkiaRsSvgMatrix3 m{};
    const bool ok = skia_rs_svg_dom_parse_skew_x_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &m,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *matrix = from_rs_mat(m);
    }
    return ok;
}

bool SkSVGAttributeParser::parseSkewYToken(SkMatrix* matrix) {
    size_t consumed = 0;
    SkiaRsSvgMatrix3 m{};
    const bool ok = skia_rs_svg_dom_parse_skew_y_token(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &m,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *matrix = from_rs_mat(m);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGTransformType* t) {
    size_t consumed = 0;
    SkiaRsSvgMatrix3 m{};
    const bool ok = skia_rs_svg_dom_parse_transform(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &m,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *t = from_rs_mat(m);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGPaint* paint) {
    size_t consumed = 0;
    uint8_t paint_kind = 0, color_kind = 0, iri_kind = 0;
    uint32_t color = SK_ColorBLACK;
    SkString iri_str;
    SkSVGColor::Vars vars;
    const bool ok = skia_rs_svg_dom_parse_paint(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &paint_kind,
            &color_kind,
            &color,
            &iri_kind,
            cb_set_string,
            &iri_str,
            cb_push_var,
            &vars,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        auto pk = static_cast<SkSVGPaint::Type>(paint_kind);
        if (pk == SkSVGPaint::Type::kNone) {
            *paint = SkSVGPaint(SkSVGPaint::Type::kNone);
        } else if (pk == SkSVGPaint::Type::kColor) {
            *paint = SkSVGPaint(make_svg_color(color_kind, color, std::move(vars)));
        } else {
            *paint = SkSVGPaint(SkSVGIRI(static_cast<SkSVGIRI::Type>(iri_kind), iri_str),
                                make_svg_color(color_kind, color, std::move(vars)));
        }
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFuncIRI* firi) {
    size_t consumed = 0;
    uint8_t func_kind = 0, iri_kind = 0;
    SkString iri_str;
    const bool ok = skia_rs_svg_dom_parse_func_iri(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &func_kind,
            &iri_kind,
            cb_set_string,
            &iri_str,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        if (static_cast<SkSVGFuncIRI::Type>(func_kind) == SkSVGFuncIRI::Type::kNone) {
            *firi = SkSVGFuncIRI();
        } else {
            *firi = SkSVGFuncIRI(SkSVGIRI(static_cast<SkSVGIRI::Type>(iri_kind), iri_str));
        }
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGLineCap* cap) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_line_cap(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *cap = static_cast<SkSVGLineCap>(v);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGLineJoin* join) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_line_join(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *join = SkSVGLineJoin(static_cast<SkSVGLineJoin::Type>(v));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGObjectBoundingBoxUnits* objectBoundingBoxUnits) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_obb_units(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *objectBoundingBoxUnits =
                SkSVGObjectBoundingBoxUnits(static_cast<SkSVGObjectBoundingBoxUnits::Type>(v));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGPointsType* points) {
    size_t consumed = 0;
    SkSVGPointsType pts;
    const bool ok = skia_rs_svg_dom_parse_points(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            cb_push_point,
            &pts,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *points = std::move(pts);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFillRule* fillRule) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_fill_rule(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *fillRule = SkSVGFillRule(static_cast<SkSVGFillRule::Type>(v));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGVisibility* visibility) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_visibility(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *visibility = SkSVGVisibility(static_cast<SkSVGVisibility::Type>(v));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGDashArray* dashArray) {
    size_t consumed = 0;
    uint8_t kind = 0;
    std::vector<SkSVGLength> dashes;
    const bool ok = skia_rs_svg_dom_parse_dash_array(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &kind,
            cb_push_length,
            &dashes,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        auto t = static_cast<SkSVGDashArray::Type>(kind);
        if (t == SkSVGDashArray::Type::kDashArray) {
            *dashArray = SkSVGDashArray(std::move(dashes));
        } else {
            *dashArray = SkSVGDashArray(t);
        }
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFontFamily* family) {
    size_t consumed = 0;
    uint8_t kind = 0;
    SkString name;
    const bool ok = skia_rs_svg_dom_parse_font_family(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &kind,
            cb_set_string,
            &name,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        if (static_cast<SkSVGFontFamily::Type>(kind) == SkSVGFontFamily::Type::kInherit) {
            *family = SkSVGFontFamily();
        } else {
            *family = SkSVGFontFamily(name.c_str());
        }
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFontSize* size) {
    size_t consumed = 0;
    uint8_t kind = 0;
    SkiaRsSvgLength len{};
    const bool ok = skia_rs_svg_dom_parse_font_size(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &kind,
            &len,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        if (static_cast<SkSVGFontSize::Type>(kind) == SkSVGFontSize::Type::kInherit) {
            *size = SkSVGFontSize();
        } else {
            *size = SkSVGFontSize(from_rs_len(len));
        }
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFontStyle* style) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_font_style(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *style = SkSVGFontStyle(static_cast<SkSVGFontStyle::Type>(v));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFontWeight* weight) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_font_weight(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *weight = SkSVGFontWeight(static_cast<SkSVGFontWeight::Type>(v));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGTextAnchor* anchor) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_text_anchor(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *anchor = SkSVGTextAnchor(static_cast<SkSVGTextAnchor::Type>(v));
    }
    return ok;
}

bool SkSVGAttributeParser::parsePreserveAspectRatio(SkSVGPreserveAspectRatio* par) {
    size_t consumed = 0;
    SkiaRsSvgPreserveAspectRatio rs_par = to_rs_par(*par);
    const bool ok = skia_rs_svg_dom_parse_preserve_aspect_ratio(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &rs_par,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *par = from_rs_par(rs_par);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGPreserveAspectRatio* par) {
    return this->parsePreserveAspectRatio(par);
}

template <>
bool SkSVGAttributeParser::parse(std::vector<SkSVGLength>* lengths) {
    SkASSERT(lengths->empty());
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_length_list(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            cb_push_length,
            lengths,
            &consumed);
    fCurPos += consumed;
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(std::vector<SkSVGNumberType>* numbers) {
    SkASSERT(numbers->empty());
    size_t consumed = 0;
    const bool ok = skia_rs_svg_dom_parse_number_list(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            cb_push_float,
            numbers,
            &consumed);
    fCurPos += consumed;
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGColorspace* colorspace) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_colorspace(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *colorspace = static_cast<SkSVGColorspace>(v);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGDisplay* display) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_display(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *display = static_cast<SkSVGDisplay>(v);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGSpreadMethod* spread) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_spread_method(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *spread = SkSVGSpreadMethod(static_cast<SkSVGSpreadMethod::Type>(v));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGXmlSpace* xs) {
    size_t consumed = 0;
    uint8_t v = 0;
    const bool ok = skia_rs_svg_dom_parse_xml_space(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *xs = static_cast<SkSVGXmlSpace>(v);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse<SkPath>(SkPath* path) {
    if (auto result = SkParsePath::FromSVGString(fCurPos)) {
        *path = *result;
        return true;
    }
    return false;
}

// ============================================================================
// 3. SkSVGNode.cpp
// ============================================================================

SkSVGNode::SkSVGNode(SkSVGTag t) : fTag(t) {
    fPresentationAttributes.fStopColor.set(SkSVGColor(SK_ColorBLACK));
    fPresentationAttributes.fStopOpacity.set(SkSVGNumberType(1.0f));
    fPresentationAttributes.fFloodColor.set(SkSVGColor(SK_ColorBLACK));
    fPresentationAttributes.fFloodOpacity.set(SkSVGNumberType(1.0f));
    fPresentationAttributes.fLightingColor.set(SkSVGColor(SK_ColorWHITE));
}

SkSVGNode::~SkSVGNode() {}

void SkSVGNode::render(const SkSVGRenderContext& ctx) const {
    SkSVGRenderContext localContext(ctx, this);
    if (this->onPrepareToRender(&localContext)) {
        this->onRender(localContext);
    }
}

bool SkSVGNode::asPaint(const SkSVGRenderContext& ctx, SkPaint* paint) const {
    SkSVGRenderContext localContext(ctx);
    return this->onPrepareToRender(&localContext) && this->onAsPaint(localContext, paint);
}

SkPath SkSVGNode::asPath(const SkSVGRenderContext& ctx) const {
    SkSVGRenderContext localContext(ctx);
    if (!this->onPrepareToRender(&localContext)) {
        return SkPath();
    }

    SkPath path = this->onAsPath(localContext);

    if (const auto* clipPath = localContext.clipPath()) {
        if (auto result = Op(path, *clipPath, kIntersect_SkPathOp)) {
            path = *result;
        }
    }

    return path;
}

SkRect SkSVGNode::objectBoundingBox(const SkSVGRenderContext& ctx) const {
    return this->onObjectBoundingBox(ctx);
}

bool SkSVGNode::onPrepareToRender(SkSVGRenderContext* ctx) const {
    ctx->applyPresentationAttributes(fPresentationAttributes,
                                     this->hasChildren() ? 0 : SkSVGRenderContext::kLeaf);

    const auto visibility = ctx->presentationContext().fInherited.fVisibility->type();
    const auto display = fPresentationAttributes.fDisplay;
    return skia_rs_svg_dom_should_render_node(
            static_cast<uint8_t>(visibility),
            display.isValue(),
            display.isValue() ? static_cast<uint8_t>(*display) : 0);
}

void SkSVGNode::setAttribute(SkSVGAttribute attr, const SkSVGValue& v) {
    this->onSetAttribute(attr, v);
}

bool SkSVGNode::parseAndSetAttribute(const char* n, const char* v) {
#define PARSE_AND_SET(svgName, attrName)                                                        \
    this->set##attrName(                                                                        \
            SkSVGAttributeParser::parseProperty<decltype(fPresentationAttributes.f##attrName)>( \
                    svgName, n, v))

    return PARSE_AND_SET(   "clip-path"                  , ClipPath)
           || PARSE_AND_SET("clip-rule"                  , ClipRule)
           || PARSE_AND_SET("color"                      , Color)
           || PARSE_AND_SET("color-interpolation"        , ColorInterpolation)
           || PARSE_AND_SET("color-interpolation-filters", ColorInterpolationFilters)
           || PARSE_AND_SET("display"                    , Display)
           || PARSE_AND_SET("fill"                       , Fill)
           || PARSE_AND_SET("fill-opacity"               , FillOpacity)
           || PARSE_AND_SET("fill-rule"                  , FillRule)
           || PARSE_AND_SET("filter"                     , Filter)
           || PARSE_AND_SET("flood-color"                , FloodColor)
           || PARSE_AND_SET("flood-opacity"              , FloodOpacity)
           || PARSE_AND_SET("font-family"                , FontFamily)
           || PARSE_AND_SET("font-size"                  , FontSize)
           || PARSE_AND_SET("font-style"                 , FontStyle)
           || PARSE_AND_SET("font-weight"                , FontWeight)
           || PARSE_AND_SET("lighting-color"             , LightingColor)
           || PARSE_AND_SET("mask"                       , Mask)
           || PARSE_AND_SET("opacity"                    , Opacity)
           || PARSE_AND_SET("stop-color"                 , StopColor)
           || PARSE_AND_SET("stop-opacity"               , StopOpacity)
           || PARSE_AND_SET("stroke"                     , Stroke)
           || PARSE_AND_SET("stroke-dasharray"           , StrokeDashArray)
           || PARSE_AND_SET("stroke-dashoffset"          , StrokeDashOffset)
           || PARSE_AND_SET("stroke-linecap"             , StrokeLineCap)
           || PARSE_AND_SET("stroke-linejoin"            , StrokeLineJoin)
           || PARSE_AND_SET("stroke-miterlimit"          , StrokeMiterLimit)
           || PARSE_AND_SET("stroke-opacity"             , StrokeOpacity)
           || PARSE_AND_SET("stroke-width"               , StrokeWidth)
           || PARSE_AND_SET("text-anchor"                , TextAnchor)
           || PARSE_AND_SET("visibility"                 , Visibility);

#undef PARSE_AND_SET
}

SkMatrix SkSVGNode::ComputeViewboxMatrix(const SkRect& viewBox,
                                         const SkRect& viewPort,
                                         SkSVGPreserveAspectRatio par) {
    return from_rs_mat(skia_rs_svg_dom_compute_viewbox_matrix(
            to_rs_rect(viewBox), to_rs_rect(viewPort), to_rs_par(par)));
}

// ============================================================================
// 4. SkSVGTransformableNode.cpp
// ============================================================================

SkSVGTransformableNode::SkSVGTransformableNode(SkSVGTag tag)
    : INHERITED(tag), fTransform(SkMatrix::I()) {}

bool SkSVGTransformableNode::onPrepareToRender(SkSVGRenderContext* ctx) const {
    if (!fTransform.isIdentity()) {
        ctx->saveOnce();
        ctx->canvas()->concat(fTransform);
    }
    return this->INHERITED::onPrepareToRender(ctx);
}

void SkSVGTransformableNode::onSetAttribute(SkSVGAttribute attr, const SkSVGValue& v) {
    switch (attr) {
        case SkSVGAttribute::kTransform:
            if (const auto* transform = v.as<SkSVGTransformValue>()) {
                this->setTransform(*transform);
            }
            break;
        default:
            this->INHERITED::onSetAttribute(attr, v);
            break;
    }
}

SkPath SkSVGTransformableNode::mapToParent(const SkPath& path) const {
    return path.makeTransform(fTransform);
}

SkRect SkSVGTransformableNode::mapToParent(const SkRect& rect) const {
    return fTransform.mapRect(rect);
}

SkRect SkSVGTransformableNode::onTransformableObjectBoundingBox(const SkSVGRenderContext&) const {
    return SkRect::MakeEmpty();
}

SkRect SkSVGTransformableNode::onObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    SkRect obb = this->onTransformableObjectBoundingBox(ctx);
    if (ctx.currentOBBScope().fNode != this && !fTransform.isIdentity()) {
        obb = this->mapToParent(obb);
    }
    return obb;
}

// ============================================================================
// 5. SkSVGContainer.cpp
// ============================================================================

SkSVGContainer::SkSVGContainer(SkSVGTag t) : INHERITED(t) {}

void SkSVGContainer::appendChild(sk_sp<SkSVGNode> node) {
    SkASSERT(node);
    fChildren.push_back(std::move(node));
}

bool SkSVGContainer::hasChildren() const {
    return !fChildren.empty();
}

void SkSVGContainer::onRender(const SkSVGRenderContext& ctx) const {
    for (int i = 0; i < fChildren.size(); ++i) {
        fChildren[i]->render(ctx);
    }
}

SkPath SkSVGContainer::onAsPath(const SkSVGRenderContext& ctx) const {
    SkPath path;
    for (int i = 0; i < fChildren.size(); ++i) {
        const SkPath childPath = fChildren[i]->asPath(ctx);
        if (auto result = Op(path, childPath, kUnion_SkPathOp)) {
            path = *result;
        }
    }
    return this->mapToParent(path);
}

SkRect SkSVGContainer::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    SkRect bounds = SkRect::MakeEmpty();
    for (int i = 0; i < fChildren.size(); ++i) {
        bounds.join(fChildren[i]->objectBoundingBox(ctx));
    }
    return bounds;
}

// ============================================================================
// 6. SkSVGShape.cpp
// ============================================================================

SkSVGShape::SkSVGShape(SkSVGTag t) : INHERITED(t) {}

void SkSVGShape::onRender(const SkSVGRenderContext& ctx) const {
    const auto fillType = ctx.presentationContext().fInherited.fFillRule->asFillType();
    const auto fillPaint = ctx.fillPaint();
    const auto strokePaint = ctx.strokePaint();

    if (fillPaint.has_value()) {
        this->onDraw(ctx.canvas(), ctx.lengthContext(), *fillPaint, fillType);
    }
    if (strokePaint.has_value()) {
        this->onDraw(ctx.canvas(), ctx.lengthContext(), *strokePaint, fillType);
    }
}

void SkSVGShape::appendChild(sk_sp<SkSVGNode>) {
    SkDEBUGF("cannot append child nodes to an SVG shape.\n");
}

// ============================================================================
// 7. SkSVGRect.cpp (+ ResolveOptionalRadii)
// ============================================================================

std::tuple<float, float> ResolveOptionalRadii(const std::optional<SkSVGLength>& opt_rx,
                                              const std::optional<SkSVGLength>& opt_ry,
                                              const SkSVGLengthContext& lctx) {
    float rx = 0, ry = 0;
    skia_rs_svg_dom_resolve_optional_radii(
            opt_rx.has_value(), opt_rx ? to_rs_len(*opt_rx) : SkiaRsSvgLength{},
            opt_ry.has_value(), opt_ry ? to_rs_len(*opt_ry) : SkiaRsSvgLength{},
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx),
            &rx, &ry);
    return std::make_tuple(rx, ry);
}

SkSVGRect::SkSVGRect() : INHERITED(SkSVGTag::kRect) {}

bool SkSVGRect::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGLength>("x", n, v)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGLength>("y", n, v)) ||
           this->setWidth(SkSVGAttributeParser::parse<SkSVGLength>("width", n, v)) ||
           this->setHeight(SkSVGAttributeParser::parse<SkSVGLength>("height", n, v)) ||
           this->setRx(SkSVGAttributeParser::parse<SkSVGLength>("rx", n, v)) ||
           this->setRy(SkSVGAttributeParser::parse<SkSVGLength>("ry", n, v));
}

SkRRect SkSVGRect::resolve(const SkSVGLengthContext& lctx) const {
    SkiaRsSvgRect r{};
    float rx = 0, ry = 0;
    skia_rs_svg_dom_resolve_svg_rect(
            to_rs_len(fX), to_rs_len(fY), to_rs_len(fWidth), to_rs_len(fHeight),
            fRx.has_value(), fRx ? to_rs_len(*fRx) : SkiaRsSvgLength{},
            fRy.has_value(), fRy ? to_rs_len(*fRy) : SkiaRsSvgLength{},
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx),
            &r, &rx, &ry);
    return SkRRect::MakeRectXY(from_rs_rect(r), rx, ry);
}

void SkSVGRect::onDraw(SkCanvas* canvas, const SkSVGLengthContext& lctx,
                       const SkPaint& paint, SkPathFillType) const {
    canvas->drawRRect(this->resolve(lctx), paint);
}

SkPath SkSVGRect::onAsPath(const SkSVGRenderContext& ctx) const {
    return this->mapToParent(SkPath::RRect(this->resolve(ctx.lengthContext())));
}

SkRect SkSVGRect::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    return ctx.lengthContext().resolveRect(fX, fY, fWidth, fHeight);
}

// ============================================================================
// 8. SkSVGCircle.cpp
// ============================================================================

SkSVGCircle::SkSVGCircle() : INHERITED(SkSVGTag::kCircle) {}

bool SkSVGCircle::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setCx(SkSVGAttributeParser::parse<SkSVGLength>("cx", n, v)) ||
           this->setCy(SkSVGAttributeParser::parse<SkSVGLength>("cy", n, v)) ||
           this->setR(SkSVGAttributeParser::parse<SkSVGLength>("r", n, v));
}

std::tuple<SkPoint, SkScalar> SkSVGCircle::resolve(const SkSVGLengthContext& lctx) const {
    float cx = 0, cy = 0, r = 0;
    skia_rs_svg_dom_resolve_circle(
            to_rs_len(fCx), to_rs_len(fCy), to_rs_len(fR),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx),
            &cx, &cy, &r);
    return std::make_tuple(SkPoint::Make(cx, cy), r);
}

void SkSVGCircle::onDraw(SkCanvas* canvas, const SkSVGLengthContext& lctx,
                         const SkPaint& paint, SkPathFillType) const {
    auto [pos, r] = this->resolve(lctx);
    if (r > 0) {
        canvas->drawCircle(pos.x(), pos.y(), r, paint);
    }
}

SkPath SkSVGCircle::onAsPath(const SkSVGRenderContext& ctx) const {
    auto [pos, r] = this->resolve(ctx.lengthContext());
    return this->mapToParent(SkPath::Circle(pos.x(), pos.y(), r));
}

SkRect SkSVGCircle::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    const auto [pos, r] = this->resolve(ctx.lengthContext());
    return SkRect::MakeXYWH(pos.fX - r, pos.fY - r, 2 * r, 2 * r);
}

// ============================================================================
// 9. SkSVGEllipse.cpp
// ============================================================================

SkSVGEllipse::SkSVGEllipse() : INHERITED(SkSVGTag::kEllipse) {}

bool SkSVGEllipse::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setCx(SkSVGAttributeParser::parse<SkSVGLength>("cx", n, v)) ||
           this->setCy(SkSVGAttributeParser::parse<SkSVGLength>("cy", n, v)) ||
           this->setRx(SkSVGAttributeParser::parse<SkSVGLength>("rx", n, v)) ||
           this->setRy(SkSVGAttributeParser::parse<SkSVGLength>("ry", n, v));
}

SkRect SkSVGEllipse::resolve(const SkSVGLengthContext& lctx) const {
    return from_rs_rect(skia_rs_svg_dom_resolve_ellipse(
            to_rs_len(fCx), to_rs_len(fCy),
            fRx.has_value(), fRx ? to_rs_len(*fRx) : SkiaRsSvgLength{},
            fRy.has_value(), fRy ? to_rs_len(*fRy) : SkiaRsSvgLength{},
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx)));
}

void SkSVGEllipse::onDraw(SkCanvas* canvas, const SkSVGLengthContext& lctx,
                          const SkPaint& paint, SkPathFillType) const {
    canvas->drawOval(this->resolve(lctx), paint);
}

SkPath SkSVGEllipse::onAsPath(const SkSVGRenderContext& ctx) const {
    return this->mapToParent(SkPath::Oval(this->resolve(ctx.lengthContext())));
}

// ============================================================================
// 10. SkSVGLine.cpp
// ============================================================================

SkSVGLine::SkSVGLine() : INHERITED(SkSVGTag::kLine) {}

bool SkSVGLine::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setX1(SkSVGAttributeParser::parse<SkSVGLength>("x1", n, v)) ||
           this->setY1(SkSVGAttributeParser::parse<SkSVGLength>("y1", n, v)) ||
           this->setX2(SkSVGAttributeParser::parse<SkSVGLength>("x2", n, v)) ||
           this->setY2(SkSVGAttributeParser::parse<SkSVGLength>("y2", n, v));
}

std::tuple<SkPoint, SkPoint> SkSVGLine::resolve(const SkSVGLengthContext& lctx) const {
    SkiaRsSvgPoint p0{}, p1{};
    skia_rs_svg_dom_resolve_line(
            to_rs_len(fX1), to_rs_len(fY1), to_rs_len(fX2), to_rs_len(fY2),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx),
            &p0, &p1);
    return std::make_tuple(SkPoint::Make(p0.x, p0.y), SkPoint::Make(p1.x, p1.y));
}

void SkSVGLine::onDraw(SkCanvas* canvas, const SkSVGLengthContext& lctx,
                       const SkPaint& paint, SkPathFillType) const {
    auto [p0, p1] = this->resolve(lctx);
    canvas->drawLine(p0, p1, paint);
}

SkPath SkSVGLine::onAsPath(const SkSVGRenderContext& ctx) const {
    auto [p0, p1] = this->resolve(ctx.lengthContext());
    return this->mapToParent(SkPath::Line(p0, p1));
}

// ============================================================================
// 11. SkSVGPath.cpp
// ============================================================================

SkSVGPath::SkSVGPath() : INHERITED(SkSVGTag::kPath) {}

bool SkSVGPath::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setPath(SkSVGAttributeParser::parse<SkPath>("d", n, v));
}

void SkSVGPath::onDraw(SkCanvas* canvas, const SkSVGLengthContext&, const SkPaint& paint,
                       SkPathFillType fillType) const {
    SkPath path = fPath;
    path.setFillType(fillType);
    canvas->drawPath(path, paint);
}

SkPath SkSVGPath::onAsPath(const SkSVGRenderContext& ctx) const {
    SkPath path = fPath;
    path.setFillType(ctx.presentationContext().fInherited.fClipRule->asFillType());
    return this->mapToParent(path);
}

SkRect SkSVGPath::onTransformableObjectBoundingBox(const SkSVGRenderContext&) const {
    return fPath.computeTightBounds();
}

// ============================================================================
// 12. SkSVGPoly.cpp
// ============================================================================

SkSVGPoly::SkSVGPoly(SkSVGTag t) : INHERITED(t) {}

bool SkSVGPoly::parseAndSetAttribute(const char* n, const char* v) {
    if (INHERITED::parseAndSetAttribute(n, v)) {
        return true;
    }
    if (this->setPoints(SkSVGAttributeParser::parse<SkSVGPointsType>("points", n, v))) {
        fPath = SkPath::Polygon(fPoints, this->tag() == SkSVGTag::kPolygon);
    }
    return false;
}

void SkSVGPoly::onDraw(SkCanvas* canvas, const SkSVGLengthContext&, const SkPaint& paint,
                       SkPathFillType fillType) const {
    fPath.setFillType(fillType);
    canvas->drawPath(fPath, paint);
}

SkPath SkSVGPoly::onAsPath(const SkSVGRenderContext& ctx) const {
    SkPath path = fPath;
    path.setFillType(ctx.presentationContext().fInherited.fClipRule->asFillType());
    return this->mapToParent(path);
}

SkRect SkSVGPoly::onTransformableObjectBoundingBox(const SkSVGRenderContext&) const {
    return fPath.getBounds();
}

// ============================================================================
// 13. SkSVGClipPath.cpp
// ============================================================================

SkSVGClipPath::SkSVGClipPath() : INHERITED(SkSVGTag::kClipPath) {}

bool SkSVGClipPath::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setClipPathUnits(
                   SkSVGAttributeParser::parse<SkSVGObjectBoundingBoxUnits>("clipPathUnits", n, v));
}

SkPath SkSVGClipPath::resolveClip(const SkSVGRenderContext& ctx) const {
    auto clip = this->asPath(ctx);
    const auto obbt = ctx.transformForCurrentOBB(fClipPathUnits);
    const SkMatrix m = from_rs_mat(skia_rs_svg_dom_resolve_clip_matrix(to_rs_obbt(obbt)));
    return clip.makeTransform(m);
}

// ============================================================================
// 14. SkSVGStop.cpp
// ============================================================================

SkSVGStop::SkSVGStop() : INHERITED(SkSVGTag::kStop) {}

bool SkSVGStop::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setOffset(SkSVGAttributeParser::parse<SkSVGLength>("offset", n, v));
}

// ============================================================================
// 15. SkSVGGradient.cpp
// ============================================================================

bool SkSVGGradient::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setGradientTransform(SkSVGAttributeParser::parse<SkSVGTransformType>(
                   "gradientTransform", name, value)) ||
           this->setHref(SkSVGAttributeParser::parse<SkSVGIRI>("xlink:href", name, value)) ||
           this->setSpreadMethod(
                   SkSVGAttributeParser::parse<SkSVGSpreadMethod>("spreadMethod", name, value)) ||
           this->setGradientUnits(SkSVGAttributeParser::parse<SkSVGObjectBoundingBoxUnits>(
                   "gradientUnits", name, value));
}

void SkSVGGradient::collectColorStops(const SkSVGRenderContext& ctx,
                                      StopPositionArray* pos,
                                      StopColorArray* colors) const {
    this->forEachChild<SkSVGStop>([&](const SkSVGStop* stop) {
        colors->push_back(this->resolveStopColor(ctx, *stop));
        pos->push_back(skia_rs_svg_dom_resolve_stop_offset(to_rs_len(stop->getOffset())));
    });

    SkASSERT(colors->size() == pos->size());

    if (pos->empty() && !fHref.iri().isEmpty()) {
        const auto ref = ctx.findNodeById(fHref);
        if (ref && (ref->tag() == SkSVGTag::kLinearGradient ||
                    ref->tag() == SkSVGTag::kRadialGradient)) {
            static_cast<const SkSVGGradient*>(ref.get())->collectColorStops(ctx, pos, colors);
        }
    }
}

SkColor4f SkSVGGradient::resolveStopColor(const SkSVGRenderContext& ctx,
                                          const SkSVGStop& stop) const {
    const auto& stopColor = stop.getStopColor();
    const auto& stopOpacity = stop.getStopOpacity();
    if (!stopColor.isValue() || !stopOpacity.isValue()) {
        SkDEBUGF("unhandled: stop-color or stop-opacity has no value\n");
        return SkColors::kBlack;
    }

    float rgba[4] = {};
    skia_rs_svg_dom_resolve_stop_color4f(ctx.resolveSvgColor(*stopColor), *stopOpacity, rgba);
    return {rgba[0], rgba[1], rgba[2], rgba[3]};
}

bool SkSVGGradient::onAsPaint(const SkSVGRenderContext& ctx, SkPaint* paint) const {
    StopColorArray colors;
    StopPositionArray pos;
    this->collectColorStops(ctx, &pos, &colors);

    static_assert(static_cast<SkTileMode>(SkSVGSpreadMethod::Type::kPad) == SkTileMode::kClamp);
    static_assert(static_cast<SkTileMode>(SkSVGSpreadMethod::Type::kRepeat) == SkTileMode::kRepeat);
    static_assert(static_cast<SkTileMode>(SkSVGSpreadMethod::Type::kReflect) == SkTileMode::kMirror);
    const auto tileMode = static_cast<SkTileMode>(fSpreadMethod.type());

    const auto obbt = ctx.transformForCurrentOBB(fGradientUnits);
    const SkMatrix localMatrix = from_rs_mat(skia_rs_svg_dom_resolve_gradient_local_matrix(
            to_rs_obbt(obbt), to_rs_mat(fGradientTransform)));

    paint->setShader(this->onMakeShader(ctx, colors.begin(), pos.begin(), colors.size(),
                                        tileMode, localMatrix));
    return true;
}

// ============================================================================
// 16. SkSVGLinearGradient.cpp
// ============================================================================

SkSVGLinearGradient::SkSVGLinearGradient() : INHERITED(SkSVGTag::kLinearGradient) {}

bool SkSVGLinearGradient::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setX1(SkSVGAttributeParser::parse<SkSVGLength>("x1", name, value)) ||
           this->setY1(SkSVGAttributeParser::parse<SkSVGLength>("y1", name, value)) ||
           this->setX2(SkSVGAttributeParser::parse<SkSVGLength>("x2", name, value)) ||
           this->setY2(SkSVGAttributeParser::parse<SkSVGLength>("y2", name, value));
}

sk_sp<SkShader> SkSVGLinearGradient::onMakeShader(const SkSVGRenderContext& ctx,
                                                  const SkColor4f* colors, const SkScalar* pos,
                                                  int count, SkTileMode tm,
                                                  const SkMatrix& localMatrix) const {
    SkiaRsSvgPoint p0{}, p1{};
    const auto& lctx = ctx.lengthContext();
    skia_rs_svg_dom_resolve_linear_gradient(
            to_rs_len(fX1), to_rs_len(fY1), to_rs_len(fX2), to_rs_len(fY2),
            static_cast<uint8_t>(this->getGradientUnits().type()),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx),
            &p0, &p1);
    const SkPoint pts[2] = {{p0.x, p0.y}, {p1.x, p1.y}};
    SkSpan<const float> positions;
    if (pos) {
        positions = {pos, static_cast<size_t>(count)};
    }
    SkGradient grad = {{{colors, static_cast<size_t>(count)}, positions, tm, nullptr}, {}};
    return SkShaders::LinearGradient(pts, grad, &localMatrix);
}

// ============================================================================
// 17. SkSVGRadialGradient.cpp
// ============================================================================

SkSVGRadialGradient::SkSVGRadialGradient() : INHERITED(SkSVGTag::kRadialGradient) {}

bool SkSVGRadialGradient::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setCx(SkSVGAttributeParser::parse<SkSVGLength>("cx", name, value)) ||
           this->setCy(SkSVGAttributeParser::parse<SkSVGLength>("cy", name, value)) ||
           this->setR(SkSVGAttributeParser::parse<SkSVGLength>("r", name, value)) ||
           this->setFx(SkSVGAttributeParser::parse<SkSVGLength>("fx", name, value)) ||
           this->setFy(SkSVGAttributeParser::parse<SkSVGLength>("fy", name, value));
}

sk_sp<SkShader> SkSVGRadialGradient::onMakeShader(const SkSVGRenderContext& ctx,
                                                  const SkColor4f* colors, const SkScalar* pos,
                                                  int count, SkTileMode tm,
                                                  const SkMatrix& m) const {
    SkiaRsSvgPoint center{}, focal{};
    float r = 0;
    bool use_solid = false, use_conical = false;
    const auto& lctx = ctx.lengthContext();
    skia_rs_svg_dom_resolve_radial_gradient(
            to_rs_len(fCx), to_rs_len(fCy), to_rs_len(fR),
            fFx.has_value(), fFx ? to_rs_len(*fFx) : SkiaRsSvgLength{},
            fFy.has_value(), fFy ? to_rs_len(*fFy) : SkiaRsSvgLength{},
            static_cast<uint8_t>(this->getGradientUnits().type()),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx),
            &center, &focal, &r, &use_solid, &use_conical);

    if (use_solid) {
        const auto last_color = count > 0 ? colors[count - 1] : SkColors::kBlack;
        return SkShaders::Color(last_color, nullptr);
    }

    SkSpan<const float> positions;
    if (pos) {
        positions = {pos, static_cast<size_t>(count)};
    }
    SkGradient grad = {{{colors, static_cast<size_t>(count)}, positions, tm, nullptr}, {}};
    const SkPoint c = SkPoint::Make(center.x, center.y);
    const SkPoint f = SkPoint::Make(focal.x, focal.y);
    return !use_conical
            ? SkShaders::RadialGradient(c, r, grad, &m)
            : SkShaders::TwoPointConicalGradient(f, 0, c, r, grad, &m);
}

// ============================================================================
// 18. SkSVGMask.cpp
// ============================================================================

bool SkSVGMask::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGLength>("x", n, v)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGLength>("y", n, v)) ||
           this->setWidth(SkSVGAttributeParser::parse<SkSVGLength>("width", n, v)) ||
           this->setHeight(SkSVGAttributeParser::parse<SkSVGLength>("height", n, v)) ||
           this->setMaskUnits(
                   SkSVGAttributeParser::parse<SkSVGObjectBoundingBoxUnits>("maskUnits", n, v)) ||
           this->setMaskContentUnits(
                   SkSVGAttributeParser::parse<SkSVGObjectBoundingBoxUnits>(
                           "maskContentUnits", n, v));
}

SkRect SkSVGMask::bounds(const SkSVGRenderContext& ctx) const {
    return ctx.resolveOBBRect(fX, fY, fWidth, fHeight, fMaskUnits);
}

void SkSVGMask::renderMask(const SkSVGRenderContext& ctx) const {
    SkSVGRenderContext lctx(ctx);
    this->onPrepareToRender(&lctx);

    const auto ci = *lctx.presentationContext().fInherited.fColorInterpolation;
    auto ci_filter = skia_rs_svg_dom_mask_needs_srgb_to_linear(static_cast<uint8_t>(ci))
            ? SkColorFilters::SRGBToLinearGamma()
            : nullptr;

    SkPaint mask_filter;
    mask_filter.setColorFilter(
            SkColorFilters::Compose(SkLumaColorFilter::Make(), std::move(ci_filter)));

    lctx.canvas()->saveLayer(nullptr, &mask_filter);

    const auto obbt = ctx.transformForCurrentOBB(fMaskContentUnits);
    lctx.canvas()->translate(obbt.offset.x, obbt.offset.y);
    lctx.canvas()->scale(obbt.scale.x, obbt.scale.y);

    for (const auto& child : fChildren) {
        child->render(lctx);
    }
}

// ============================================================================
// 19. SkSVGPattern.cpp
// ============================================================================

SkSVGPattern::SkSVGPattern() : INHERITED(SkSVGTag::kPattern) {}

bool SkSVGPattern::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGLength>("x", name, value)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGLength>("y", name, value)) ||
           this->setWidth(SkSVGAttributeParser::parse<SkSVGLength>("width", name, value)) ||
           this->setHeight(SkSVGAttributeParser::parse<SkSVGLength>("height", name, value)) ||
           this->setPatternTransform(SkSVGAttributeParser::parse<SkSVGTransformType>(
                   "patternTransform", name, value)) ||
           this->setHref(SkSVGAttributeParser::parse<SkSVGIRI>("xlink:href", name, value));
}

const SkSVGPattern* SkSVGPattern::hrefTarget(const SkSVGRenderContext& ctx) const {
    if (fHref.iri().isEmpty()) {
        return nullptr;
    }
    const auto href = ctx.findNodeById(fHref);
    if (!href || href->tag() != SkSVGTag::kPattern) {
        return nullptr;
    }
    return static_cast<const SkSVGPattern*>(href.get());
}

namespace {
template <typename T>
int inherit_if_needed(const std::optional<T>& src, std::optional<T>& dst) {
    if (!dst.has_value()) {
        dst = src;
        return 1;
    }
    return 0;
}
}  // namespace

const SkSVGPattern* SkSVGPattern::resolveHref(const SkSVGRenderContext& ctx,
                                              PatternAttributes* attrs) const {
    const SkSVGPattern *currentNode = this, *contentNode = this;
    do {
        const bool didInherit =
            inherit_if_needed(currentNode->fX               , attrs->fX)      |
            inherit_if_needed(currentNode->fY               , attrs->fY)      |
            inherit_if_needed(currentNode->fWidth           , attrs->fWidth)  |
            inherit_if_needed(currentNode->fHeight          , attrs->fHeight) |
            inherit_if_needed(currentNode->fPatternTransform, attrs->fPatternTransform);

        if (!contentNode->hasChildren()) {
            contentNode = currentNode;
        }
        if (contentNode->hasChildren() && !didInherit) {
            break;
        }
        currentNode = currentNode->hrefTarget(ctx);
    } while (currentNode);
    return contentNode;
}

bool SkSVGPattern::onAsPaint(const SkSVGRenderContext& ctx, SkPaint* paint) const {
    PatternAttributes attrs;
    const auto* contentNode = this->resolveHref(ctx, &attrs);
    const auto& lctx = ctx.lengthContext();
    const SkRect tile = from_rs_rect(skia_rs_svg_dom_resolve_pattern_tile(
            attrs.fX.has_value(), attrs.fX ? to_rs_len(*attrs.fX) : SkiaRsSvgLength{},
            attrs.fY.has_value(), attrs.fY ? to_rs_len(*attrs.fY) : SkiaRsSvgLength{},
            attrs.fWidth.has_value(), attrs.fWidth ? to_rs_len(*attrs.fWidth) : SkiaRsSvgLength{},
            attrs.fHeight.has_value(), attrs.fHeight ? to_rs_len(*attrs.fHeight) : SkiaRsSvgLength{},
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx)));

    if (tile.isEmpty()) {
        return false;
    }

    const SkMatrix* patternTransform = SkOptAddressOrNull(attrs.fPatternTransform);

    SkPictureRecorder recorder;
    SkSVGRenderContext recordingContext(ctx, recorder.beginRecording(tile));
    contentNode->SkSVGContainer::onRender(recordingContext);

    paint->setShader(recorder.finishRecordingAsPicture()->makeShader(
            SkTileMode::kRepeat, SkTileMode::kRepeat, SkFilterMode::kLinear,
            patternTransform, &tile));
    return true;
}

// ============================================================================
// 20. SkSVGImage.cpp
// ============================================================================

namespace {
sk_sp<SkImage> load_svg_image(const sk_sp<skresources::ResourceProvider>& rp,
                              const SkSVGIRI& href) {
    sk_sp<skresources::ImageAsset> imageAsset;
    switch (href.type()) {
        case SkSVGIRI::Type::kDataURI:
            imageAsset = rp->loadImageAsset("", href.iri().c_str(), "");
            break;
        case SkSVGIRI::Type::kNonlocal: {
            const auto path = SkOSPath::Dirname(href.iri().c_str());
            const auto name = SkOSPath::Basename(href.iri().c_str());
            imageAsset = rp->loadImageAsset(path.c_str(), name.c_str(), name.c_str());
            break;
        }
        default:
            SkDEBUGF("error loading image: unhandled iri type %d\n", (int)href.type());
            return nullptr;
    }
    return imageAsset ? imageAsset->getFrameData(0).image : nullptr;
}
}  // namespace

bool SkSVGImage::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGLength>("x", n, v)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGLength>("y", n, v)) ||
           this->setWidth(SkSVGAttributeParser::parse<SkSVGLength>("width", n, v)) ||
           this->setHeight(SkSVGAttributeParser::parse<SkSVGLength>("height", n, v)) ||
           this->setHref(SkSVGAttributeParser::parse<SkSVGIRI>("xlink:href", n, v)) ||
           this->setPreserveAspectRatio(SkSVGAttributeParser::parse<SkSVGPreserveAspectRatio>(
                   "preserveAspectRatio", n, v));
}

bool SkSVGImage::onPrepareToRender(SkSVGRenderContext* ctx) const {
    return skia_rs_svg_dom_image_should_prepare(!fHref.iri().isEmpty(),
                                                fWidth.value(), fHeight.value()) &&
           INHERITED::onPrepareToRender(ctx);
}

SkSVGImage::ImageInfo SkSVGImage::LoadImage(const sk_sp<skresources::ResourceProvider>& rp,
                                            const SkSVGIRI& iri,
                                            const SkRect& viewPort,
                                            SkSVGPreserveAspectRatio par) {
    SkASSERT(rp);
    sk_sp<SkImage> image = load_svg_image(rp, iri);
    if (!image) {
        return {};
    }
    const SkRect viewBox = SkRect::Make(image->bounds());
    const SkRect dst = from_rs_rect(skia_rs_svg_dom_resolve_image_dst_rect(
            to_rs_rect(viewBox), to_rs_rect(viewPort), to_rs_par(par)));
    return {std::move(image), dst};
}

void SkSVGImage::onRender(const SkSVGRenderContext& ctx) const {
    const SkRect viewPort = ctx.lengthContext().resolveRect(fX, fY, fWidth, fHeight);
    const auto imgInfo = LoadImage(ctx.resourceProvider(), fHref, viewPort, fPreserveAspectRatio);
    if (!imgInfo.fImage) {
        SkDEBUGF("can't render image: load image failed\n");
        return;
    }
    ctx.canvas()->drawImageRect(
            imgInfo.fImage, imgInfo.fDst, SkSamplingOptions(SkFilterMode::kLinear));
}

SkPath SkSVGImage::onAsPath(const SkSVGRenderContext&) const { return {}; }

SkRect SkSVGImage::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    return ctx.lengthContext().resolveRect(fX, fY, fWidth, fHeight);
}

// ============================================================================
// 21. SkSVGUse.cpp
// ============================================================================

SkSVGUse::SkSVGUse() : INHERITED(SkSVGTag::kUse) {}

void SkSVGUse::appendChild(sk_sp<SkSVGNode>) {
    SkDEBUGF("cannot append child nodes to this element.\n");
}

bool SkSVGUse::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGLength>("x", n, v)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGLength>("y", n, v)) ||
           this->setHref(SkSVGAttributeParser::parse<SkSVGIRI>("xlink:href", n, v));
}

bool SkSVGUse::onPrepareToRender(SkSVGRenderContext* ctx) const {
    if (fHref.iri().isEmpty() || !INHERITED::onPrepareToRender(ctx)) {
        return false;
    }
    if (skia_rs_svg_dom_use_needs_translate(fX.value(), fY.value())) {
        ctx->saveOnce();
        ctx->canvas()->translate(fX.value(), fY.value());
    }
    return true;
}

void SkSVGUse::onRender(const SkSVGRenderContext& ctx) const {
    const auto ref = ctx.findNodeById(fHref);
    if (ref) {
        ref->render(ctx);
    }
}

SkPath SkSVGUse::onAsPath(const SkSVGRenderContext& ctx) const {
    const auto ref = ctx.findNodeById(fHref);
    return ref ? ref->asPath(ctx) : SkPath();
}

SkRect SkSVGUse::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    const auto ref = ctx.findNodeById(fHref);
    if (!ref) {
        return SkRect::MakeEmpty();
    }
    const auto& lctx = ctx.lengthContext();
    return from_rs_rect(skia_rs_svg_dom_resolve_use_obb(
            to_rs_rect(ref->objectBoundingBox(ctx)),
            to_rs_len(fX), to_rs_len(fY),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx)));
}

// ============================================================================
// 22. SkSVGSVG.cpp
// ============================================================================

void SkSVGSVG::renderNode(const SkSVGRenderContext& ctx, const SkSVGIRI& iri) const {
    SkSVGRenderContext localContext(ctx, this);
    SkSVGRenderContext::BorrowedNode node = localContext.findNodeById(iri);
    if (!node) {
        return;
    }
    if (this->onPrepareToRender(&localContext)) {
        if (this == node.get()) {
            this->onRender(ctx);
        } else {
            node->render(localContext);
        }
    }
}

bool SkSVGSVG::onPrepareToRender(SkSVGRenderContext* ctx) const {
    const auto& lctx = ctx->lengthContext();
    SkiaRsSvgMatrix3 rs_mat{};
    SkiaRsSvgSize rs_vp{};
    if (!skia_rs_svg_dom_resolve_svg_viewport(
                fType == Type::kInner,
                to_rs_len(fX), to_rs_len(fY), to_rs_len(fWidth), to_rs_len(fHeight),
                fViewBox.has_value(), fViewBox ? to_rs_rect(*fViewBox) : SkiaRsSvgRect{},
                to_rs_par(fPreserveAspectRatio),
                to_rs_size(lctx.viewPort()), lctx_dpi(lctx),
                &rs_mat, &rs_vp)) {
        return false;
    }

    const SkMatrix contentMatrix = from_rs_mat(rs_mat);
    const SkSize viewPort = from_rs_size(rs_vp);

    if (!contentMatrix.isIdentity()) {
        ctx->saveOnce();
        ctx->canvas()->concat(contentMatrix);
    }
    if (viewPort != lctx.viewPort()) {
        ctx->writableLengthContext()->setViewPort(viewPort);
    }
    return this->INHERITED::onPrepareToRender(ctx);
}

void SkSVGSVG::onSetAttribute(SkSVGAttribute attr, const SkSVGValue& v) {
    switch (attr) {
        case SkSVGAttribute::kX:
            if (const auto* x = v.as<SkSVGLengthValue>()) { this->setX(SkSVGLength(*x)); }
            break;
        case SkSVGAttribute::kY:
            if (const auto* y = v.as<SkSVGLengthValue>()) { this->setY(SkSVGLength(*y)); }
            break;
        case SkSVGAttribute::kWidth:
            if (const auto* w = v.as<SkSVGLengthValue>()) { this->setWidth(SkSVGLength(*w)); }
            break;
        case SkSVGAttribute::kHeight:
            if (const auto* h = v.as<SkSVGLengthValue>()) { this->setHeight(SkSVGLength(*h)); }
            break;
        case SkSVGAttribute::kViewBox:
            if (const auto* vb = v.as<SkSVGViewBoxValue>()) {
                this->setViewBox(SkSVGViewBoxType(*vb));
            }
            break;
        case SkSVGAttribute::kPreserveAspectRatio:
            if (const auto* par = v.as<SkSVGPreserveAspectRatioValue>()) {
                this->setPreserveAspectRatio(SkSVGPreserveAspectRatio(*par));
            }
            break;
        default:
            this->INHERITED::onSetAttribute(attr, v);
    }
}

SkSize SkSVGSVG::intrinsicSize(const SkSVGLengthContext& lctx) const {
    return from_rs_size(skia_rs_svg_dom_resolve_svg_intrinsic_size(
            to_rs_len(fWidth), to_rs_len(fHeight),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx)));
}

// ============================================================================
// 23. SkSVGRenderContext.cpp
// ============================================================================

SkScalar SkSVGLengthContext::resolve(const SkSVGLength& l, LengthType t) const {
    return skia_rs_svg_dom_resolve_length(
            to_rs_size(fViewport), fDPI, to_rs_len(l), static_cast<uint8_t>(t));
}

SkRect SkSVGLengthContext::resolveRect(const SkSVGLength& x, const SkSVGLength& y,
                                       const SkSVGLength& w, const SkSVGLength& h) const {
    return from_rs_rect(skia_rs_svg_dom_resolve_rect(
            to_rs_size(fViewport), fDPI,
            to_rs_len(x), to_rs_len(y), to_rs_len(w), to_rs_len(h)));
}

namespace {

SkPaint::Cap to_sk_cap(const SkSVGLineCap& cap) {
    switch (cap) {
        case SkSVGLineCap::kButt:   return SkPaint::kButt_Cap;
        case SkSVGLineCap::kRound:  return SkPaint::kRound_Cap;
        case SkSVGLineCap::kSquare: return SkPaint::kSquare_Cap;
    }
    SkUNREACHABLE;
}

SkPaint::Join to_sk_join(const SkSVGLineJoin& join) {
    switch (join.type()) {
        case SkSVGLineJoin::Type::kMiter: return SkPaint::kMiter_Join;
        case SkSVGLineJoin::Type::kRound: return SkPaint::kRound_Join;
        case SkSVGLineJoin::Type::kBevel: return SkPaint::kBevel_Join;
        default:
            SkASSERT(false);
            return SkPaint::kMiter_Join;
    }
}

sk_sp<SkPathEffect> dash_effect(const SkSVGPresentationAttributes& props,
                                const SkSVGLengthContext& lctx) {
    if (props.fStrokeDashArray->type() != SkSVGDashArray::Type::kDashArray) {
        return nullptr;
    }
    const auto& da = props.fStrokeDashArray->dashArray();
    STArray<64, SkiaRsSvgLength, true> rs_dashes;
    rs_dashes.reserve_exact(SkToInt(da.size()));
    for (const auto& d : da) {
        rs_dashes.push_back(to_rs_len(d));
    }

    STArray<128, SkScalar, true> intervals;
    float phase = 0;
    skia_rs_svg_dom_resolve_dash_effect(
            rs_dashes.data(), rs_dashes.size(),
            to_rs_len(*props.fStrokeDashOffset),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx),
            cb_push_scalar_array, &intervals, &phase);

    SkASSERT((intervals.size() & 1) == 0);
    return SkDashPathEffect::Make(intervals, phase);
}

}  // namespace

SkSVGPresentationContext::SkSVGPresentationContext()
    : fInherited(SkSVGPresentationAttributes::MakeInitial()) {}

SkSVGRenderContext::SkSVGRenderContext(SkCanvas* canvas,
                                       const sk_sp<SkFontMgr>& fmgr,
                                       const sk_sp<skresources::ResourceProvider>& rp,
                                       const SkSVGIDMapper& mapper,
                                       const SkSVGLengthContext& lctx,
                                       const SkSVGPresentationContext& pctx,
                                       const OBBScope& obbs,
                                       const sk_sp<SkShapers::Factory>& fact)
    : fFontMgr(fmgr)
    , fTextShapingFactory(fact)
    , fResourceProvider(rp)
    , fIDMapper(mapper)
    , fLengthContext(lctx)
    , fPresentationContext(pctx)
    , fCanvas(canvas)
    , fCanvasSaveCount(canvas->getSaveCount())
    , fOBBScope(obbs) {}

SkSVGRenderContext::SkSVGRenderContext(const SkSVGRenderContext& other)
    : SkSVGRenderContext(other.fCanvas,
                         other.fFontMgr,
                         other.fResourceProvider,
                         other.fIDMapper,
                         *other.fLengthContext,
                         *other.fPresentationContext,
                         other.fOBBScope,
                         other.fTextShapingFactory) {}

SkSVGRenderContext::SkSVGRenderContext(const SkSVGRenderContext& other, SkCanvas* canvas)
    : SkSVGRenderContext(canvas,
                         other.fFontMgr,
                         other.fResourceProvider,
                         other.fIDMapper,
                         *other.fLengthContext,
                         *other.fPresentationContext,
                         other.fOBBScope,
                         other.fTextShapingFactory) {}

SkSVGRenderContext::SkSVGRenderContext(const SkSVGRenderContext& other, const SkSVGNode* node)
    : SkSVGRenderContext(other.fCanvas,
                         other.fFontMgr,
                         other.fResourceProvider,
                         other.fIDMapper,
                         *other.fLengthContext,
                         *other.fPresentationContext,
                         OBBScope{node, this},
                         other.fTextShapingFactory) {}

SkSVGRenderContext::~SkSVGRenderContext() {
    fCanvas->restoreToCount(fCanvasSaveCount);
}

SkSVGRenderContext::BorrowedNode SkSVGRenderContext::findNodeById(const SkSVGIRI& iri) const {
    if (iri.type() != SkSVGIRI::Type::kLocal) {
        SkDEBUGF("non-local iri references not currently supported");
        return BorrowedNode(nullptr);
    }
    return BorrowedNode(fIDMapper.find(iri.iri()));
}

void SkSVGRenderContext::applyPresentationAttributes(const SkSVGPresentationAttributes& attrs,
                                                     uint32_t flags) {
#define ApplyLazyInheritedAttribute(ATTR)                                               \
    do {                                                                                \
        SkASSERT(fPresentationContext->fInherited.f##ATTR.isValue());                   \
        const auto& attr = attrs.f##ATTR;                                               \
        if (attr.isValue() && *attr != *fPresentationContext->fInherited.f##ATTR) {     \
            fPresentationContext.writable()->fInherited.f##ATTR.set(*attr);             \
        }                                                                               \
    } while (false)

    ApplyLazyInheritedAttribute(Fill);
    ApplyLazyInheritedAttribute(FillOpacity);
    ApplyLazyInheritedAttribute(FillRule);
    ApplyLazyInheritedAttribute(FontFamily);
    ApplyLazyInheritedAttribute(FontSize);
    ApplyLazyInheritedAttribute(FontStyle);
    ApplyLazyInheritedAttribute(FontWeight);
    ApplyLazyInheritedAttribute(ClipRule);
    ApplyLazyInheritedAttribute(Stroke);
    ApplyLazyInheritedAttribute(StrokeDashOffset);
    ApplyLazyInheritedAttribute(StrokeDashArray);
    ApplyLazyInheritedAttribute(StrokeLineCap);
    ApplyLazyInheritedAttribute(StrokeLineJoin);
    ApplyLazyInheritedAttribute(StrokeMiterLimit);
    ApplyLazyInheritedAttribute(StrokeOpacity);
    ApplyLazyInheritedAttribute(StrokeWidth);
    ApplyLazyInheritedAttribute(TextAnchor);
    ApplyLazyInheritedAttribute(Visibility);
    ApplyLazyInheritedAttribute(Color);
    ApplyLazyInheritedAttribute(ColorInterpolation);
    ApplyLazyInheritedAttribute(ColorInterpolationFilters);

#undef ApplyLazyInheritedAttribute

    const bool hasFilter = attrs.fFilter.isValue();
    if (attrs.fOpacity.isValue()) {
        this->applyOpacity(*attrs.fOpacity, flags, hasFilter);
    }
    if (attrs.fClipPath.isValue()) {
        this->applyClip(*attrs.fClipPath);
    }
    if (attrs.fMask.isValue()) {
        this->applyMask(*attrs.fMask);
    }
    if (hasFilter) {
        this->applyFilter(*attrs.fFilter);
    }
}

void SkSVGRenderContext::applyOpacity(SkScalar opacity, uint32_t flags, bool hasFilter) {
    const auto& props = fPresentationContext->fInherited;
    const bool hasFill = props.fFill->type() != SkSVGPaint::Type::kNone;
    const bool hasStroke = props.fStroke->type() != SkSVGPaint::Type::kNone;

    float val = 1.0f;
    const uint8_t action = skia_rs_svg_dom_decide_opacity_action(
            opacity, (flags & kLeaf) != 0, hasFill, hasStroke, hasFilter, &val);
    if (action == 1) {
        fDeferredPaintOpacity *= val;
    } else if (action == 2) {
        SkPaint opacityPaint;
        opacityPaint.setAlphaf(val);
        fCanvas->saveLayer(nullptr, &opacityPaint);
    }
}

void SkSVGRenderContext::applyFilter(const SkSVGFuncIRI& filter) {
    if (filter.type() != SkSVGFuncIRI::Type::kIRI) {
        return;
    }
    const auto node = this->findNodeById(filter.iri());
    if (!node || node->tag() != SkSVGTag::kFilter) {
        return;
    }
    const SkSVGFilter* filterNode = reinterpret_cast<const SkSVGFilter*>(node.get());
    sk_sp<SkImageFilter> imageFilter = filterNode->buildFilterDAG(*this);
    if (imageFilter) {
        SkPaint filterPaint;
        filterPaint.setImageFilter(imageFilter);
        fCanvas->saveLayer(nullptr, &filterPaint);
    }
}

void SkSVGRenderContext::saveOnce() {
    if (fCanvas->getSaveCount() == fCanvasSaveCount) {
        fCanvas->save();
    }
    SkASSERT(fCanvas->getSaveCount() > fCanvasSaveCount);
}

void SkSVGRenderContext::applyClip(const SkSVGFuncIRI& clip) {
    if (clip.type() != SkSVGFuncIRI::Type::kIRI) {
        return;
    }
    const auto clipNode = this->findNodeById(clip.iri());
    if (!clipNode || clipNode->tag() != SkSVGTag::kClipPath) {
        return;
    }
    const SkPath clipPath = static_cast<const SkSVGClipPath*>(clipNode.get())->resolveClip(*this);
    this->saveOnce();
    fCanvas->clipPath(clipPath, true);
    fClipPath = clipPath;
}

void SkSVGRenderContext::applyMask(const SkSVGFuncIRI& mask) {
    if (mask.type() != SkSVGFuncIRI::Type::kIRI) {
        return;
    }
    const auto node = this->findNodeById(mask.iri());
    if (!node || node->tag() != SkSVGTag::kMask) {
        return;
    }
    const auto* mask_node = static_cast<const SkSVGMask*>(node.get());
    const auto mask_bounds = mask_node->bounds(*this);

    fCanvas->saveLayer(mask_bounds, nullptr);
    mask_node->renderMask(*this);

    SkPaint masking_paint;
    masking_paint.setBlendMode(SkBlendMode::kSrcIn);
    fCanvas->saveLayer(mask_bounds, &masking_paint);
    fCanvas->clipRect(mask_bounds, true);
}

std::optional<SkPaint> SkSVGRenderContext::commonPaint(const SkSVGPaint& paint_selector,
                                                       float paint_opacity) const {
    if (paint_selector.type() == SkSVGPaint::Type::kNone) {
        return std::optional<SkPaint>();
    }

    SkPaint p;
    switch (paint_selector.type()) {
        case SkSVGPaint::Type::kColor:
            p.setColor(this->resolveSvgColor(paint_selector.color()));
            break;
        case SkSVGPaint::Type::kIRI: {
            SkSVGPresentationContext pctx;
            pctx.fNamedColors = fPresentationContext->fNamedColors;
            pctx.fInherited.fColor = fPresentationContext->fInherited.fColor;
            SkSVGRenderContext local_ctx(fCanvas,
                                         fFontMgr,
                                         fResourceProvider,
                                         fIDMapper,
                                         *fLengthContext,
                                         pctx,
                                         fOBBScope,
                                         fTextShapingFactory);

            const auto node = this->findNodeById(paint_selector.iri());
            if (!node || !node->asPaint(local_ctx, &p)) {
                p.setColor(this->resolveSvgColor(paint_selector.color()));
            }
        } break;
        default:
            SkUNREACHABLE;
    }

    p.setAntiAlias(true);
    p.setAlphaf(skia_rs_svg_dom_resolve_paint_alpha(
            p.getAlphaf(), paint_opacity, fDeferredPaintOpacity));
    return p;
}

std::optional<SkPaint> SkSVGRenderContext::fillPaint() const {
    const auto& props = fPresentationContext->fInherited;
    auto p = this->commonPaint(*props.fFill, *props.fFillOpacity);
    if (p.has_value()) {
        p->setStyle(SkPaint::kFill_Style);
    }
    return p;
}

std::optional<SkPaint> SkSVGRenderContext::strokePaint() const {
    const auto& props = fPresentationContext->fInherited;
    auto p = this->commonPaint(*props.fStroke, *props.fStrokeOpacity);
    if (p.has_value()) {
        p->setStyle(SkPaint::kStroke_Style);
        p->setStrokeWidth(fLengthContext->resolve(*props.fStrokeWidth,
                                                  SkSVGLengthContext::LengthType::kOther));
        p->setStrokeCap(to_sk_cap(*props.fStrokeLineCap));
        p->setStrokeJoin(to_sk_join(*props.fStrokeLineJoin));
        p->setStrokeMiter(*props.fStrokeMiterLimit);
        p->setPathEffect(dash_effect(props, *fLengthContext));
    }
    return p;
}

SkSVGColorType SkSVGRenderContext::resolveSvgColor(const SkSVGColor& color) const {
    if (fPresentationContext->fNamedColors) {
        for (auto&& ident : color.vars()) {
            if (SkSVGColorType* c = fPresentationContext->fNamedColors->find(ident)) {
                return *c;
            }
        }
    }
    switch (color.type()) {
        case SkSVGColor::Type::kColor:
            return color.color();
        case SkSVGColor::Type::kCurrentColor:
            return *fPresentationContext->fInherited.fColor;
        case SkSVGColor::Type::kICCColor:
            SkDEBUGF("ICC color unimplemented");
            return SK_ColorBLACK;
    }
    SkUNREACHABLE;
}

SkSVGRenderContext::OBBTransform
SkSVGRenderContext::transformForCurrentOBB(SkSVGObjectBoundingBoxUnits u) const {
    if (!fOBBScope.fNode || u.type() == SkSVGObjectBoundingBoxUnits::Type::kUserSpaceOnUse) {
        return {{0, 0}, {1, 1}};
    }
    SkASSERT(fOBBScope.fCtx);
    const auto obb = fOBBScope.fNode->objectBoundingBox(*fOBBScope.fCtx);
    return {{obb.x(), obb.y()}, {obb.width(), obb.height()}};
}

SkRect SkSVGRenderContext::resolveOBBRect(const SkSVGLength& x, const SkSVGLength& y,
                                          const SkSVGLength& w, const SkSVGLength& h,
                                          SkSVGObjectBoundingBoxUnits obbu) const {
    const auto obbt = this->transformForCurrentOBB(obbu);
    return from_rs_rect(skia_rs_svg_dom_resolve_obb_rect(
            to_rs_size(fLengthContext->viewPort()), lctx_dpi(*fLengthContext),
            to_rs_len(x), to_rs_len(y), to_rs_len(w), to_rs_len(h),
            static_cast<uint8_t>(obbu.type()), to_rs_obbt(obbt)));
}

// ============================================================================
// 24. SkSVGDOM.cpp
// ============================================================================

namespace {

bool set_string_attribute(const sk_sp<SkSVGNode>& node, const char* name, const char* value);

void cb_apply_style_pair(void* ctx,
                         const uint8_t* name, size_t name_len,
                         const uint8_t* val, size_t val_len) {
    const auto* node = static_cast<const sk_sp<SkSVGNode>*>(ctx);
    SkString k(reinterpret_cast<const char*>(name), name_len);
    SkString v(reinterpret_cast<const char*>(val), val_len);
    set_string_attribute(*node, k.c_str(), v.c_str());
}

SkSVGAttribute map_legacy_attr_id(uint8_t id) {
    switch (id) {
        case 0:  return SkSVGAttribute::kCx;
        case 1:  return SkSVGAttribute::kCy;
        case 2:  return SkSVGAttribute::kFilterUnits;
        case 3:  return SkSVGAttribute::kFx;
        case 4:  return SkSVGAttribute::kFy;
        case 5:  return SkSVGAttribute::kHeight;
        case 6:  return SkSVGAttribute::kPreserveAspectRatio;
        case 7:  return SkSVGAttribute::kR;
        case 8:  return SkSVGAttribute::kRx;
        case 9:  return SkSVGAttribute::kRy;
        case 10: return SkSVGAttribute::kUnknown;
        case 11: return SkSVGAttribute::kText;
        case 12: return SkSVGAttribute::kTransform;
        case 13: return SkSVGAttribute::kViewBox;
        case 14: return SkSVGAttribute::kWidth;
        case 15: return SkSVGAttribute::kX;
        case 16: return SkSVGAttribute::kX1;
        case 17: return SkSVGAttribute::kX2;
        case 18: return SkSVGAttribute::kHref;
        case 19: return SkSVGAttribute::kY;
        case 20: return SkSVGAttribute::kY1;
        case 21: return SkSVGAttribute::kY2;
        default: return SkSVGAttribute::kUnknown;
    }
}

bool set_string_attribute(const sk_sp<SkSVGNode>& node, const char* name, const char* value) {
    if (node->parseAndSetAttribute(name, value)) {
        return true;
    }

    uint8_t attr_id = 0, kind = 0;
    if (!skia_rs_svg_dom_lookup_legacy_attr(
                reinterpret_cast<const uint8_t*>(name), strlen(name), &attr_id, &kind)) {
        return false;
    }

    const SkSVGAttribute attr = map_legacy_attr_id(attr_id);
    switch (kind) {
        case 0: {  // Length
            auto pr = SkSVGAttributeParser::parse<SkSVGLength>(value);
            if (!pr) { return false; }
            node->setAttribute(attr, SkSVGLengthValue(*pr));
            return true;
        }
        case 1: {  // ObbUnits
            auto pr = SkSVGAttributeParser::parse<SkSVGObjectBoundingBoxUnits>(value);
            if (!pr) { return false; }
            node->setAttribute(attr, SkSVGObjectBoundingBoxUnitsValue(*pr));
            return true;
        }
        case 2: {  // PreserveAspectRatio
            SkSVGPreserveAspectRatio par;
            SkSVGAttributeParser parser(value);
            if (!parser.parsePreserveAspectRatio(&par)) { return false; }
            node->setAttribute(attr, SkSVGPreserveAspectRatioValue(par));
            return true;
        }
        case 3: {  // Style
            skia_rs_svg_dom_parse_style(
                    reinterpret_cast<const uint8_t*>(value), strlen(value),
                    cb_apply_style_pair, const_cast<sk_sp<SkSVGNode>*>(&node));
            return true;
        }
        case 4: {  // String
            SkSVGStringType strType(value, strlen(value));
            node->setAttribute(attr, SkSVGStringValue(strType));
            return true;
        }
        case 5: {  // Transform
            auto pr = SkSVGAttributeParser::parse<SkSVGTransformType>(value);
            if (!pr) { return false; }
            node->setAttribute(attr, SkSVGTransformValue(*pr));
            return true;
        }
        case 6: {  // ViewBox
            SkSVGViewBoxType viewBox;
            SkSVGAttributeParser parser(value);
            if (!parser.parseViewBox(&viewBox)) { return false; }
            node->setAttribute(attr, SkSVGViewBoxValue(viewBox));
            return true;
        }
        case 7: {  // IRI
            auto pr = SkSVGAttributeParser::parse<SkSVGIRI>(value);
            if (!pr) { return false; }
            node->setAttribute(attr, SkSVGStringValue(pr->iri()));
            return true;
        }
        default:
            return false;
    }
}

struct ConstructionContext {
    ConstructionContext(SkSVGIDMapper* mapper) : fParent(nullptr), fIDMapper(mapper) {}
    ConstructionContext(const ConstructionContext& other, const sk_sp<SkSVGNode>& newParent)
        : fParent(newParent.get()), fIDMapper(other.fIDMapper) {}

    SkSVGNode*     fParent;
    SkSVGIDMapper* fIDMapper;
};

sk_sp<SkSVGNode> make_node_for_tag(const ConstructionContext& ctx, const char* elem) {
    uint8_t tag_u8 = 0;
    if (!skia_rs_svg_dom_lookup_tag(
                reinterpret_cast<const uint8_t*>(elem), strlen(elem), &tag_u8)) {
        return nullptr;
    }
    switch (static_cast<SkSVGTag>(tag_u8)) {
        case SkSVGTag::kCircle:              return SkSVGCircle::Make();
        case SkSVGTag::kClipPath:            return SkSVGClipPath::Make();
        case SkSVGTag::kDefs:                return SkSVGDefs::Make();
        case SkSVGTag::kEllipse:             return SkSVGEllipse::Make();
        case SkSVGTag::kFeBlend:             return SkSVGFeBlend::Make();
        case SkSVGTag::kFeColorMatrix:       return SkSVGFeColorMatrix::Make();
        case SkSVGTag::kFeComponentTransfer: return SkSVGFeComponentTransfer::Make();
        case SkSVGTag::kFeComposite:         return SkSVGFeComposite::Make();
        case SkSVGTag::kFeDiffuseLighting:   return SkSVGFeDiffuseLighting::Make();
        case SkSVGTag::kFeDisplacementMap:   return SkSVGFeDisplacementMap::Make();
        case SkSVGTag::kFeDistantLight:      return SkSVGFeDistantLight::Make();
        case SkSVGTag::kFeFlood:             return SkSVGFeFlood::Make();
        case SkSVGTag::kFeFuncA:             return SkSVGFeFunc::MakeFuncA();
        case SkSVGTag::kFeFuncR:             return SkSVGFeFunc::MakeFuncR();
        case SkSVGTag::kFeFuncG:             return SkSVGFeFunc::MakeFuncG();
        case SkSVGTag::kFeFuncB:             return SkSVGFeFunc::MakeFuncB();
        case SkSVGTag::kFeGaussianBlur:      return SkSVGFeGaussianBlur::Make();
        case SkSVGTag::kFeImage:             return SkSVGFeImage::Make();
        case SkSVGTag::kFeMerge:             return SkSVGFeMerge::Make();
        case SkSVGTag::kFeMergeNode:         return SkSVGFeMergeNode::Make();
        case SkSVGTag::kFeMorphology:        return SkSVGFeMorphology::Make();
        case SkSVGTag::kFeOffset:            return SkSVGFeOffset::Make();
        case SkSVGTag::kFePointLight:        return SkSVGFePointLight::Make();
        case SkSVGTag::kFeSpecularLighting:  return SkSVGFeSpecularLighting::Make();
        case SkSVGTag::kFeSpotLight:         return SkSVGFeSpotLight::Make();
        case SkSVGTag::kFeTurbulence:        return SkSVGFeTurbulence::Make();
        case SkSVGTag::kFilter:              return SkSVGFilter::Make();
        case SkSVGTag::kG:                   return SkSVGG::Make();
        case SkSVGTag::kImage:               return SkSVGImage::Make();
        case SkSVGTag::kLine:                return SkSVGLine::Make();
        case SkSVGTag::kLinearGradient:      return SkSVGLinearGradient::Make();
        case SkSVGTag::kMask:                return SkSVGMask::Make();
        case SkSVGTag::kPath:                return SkSVGPath::Make();
        case SkSVGTag::kPattern:             return SkSVGPattern::Make();
        case SkSVGTag::kPolygon:             return SkSVGPoly::MakePolygon();
        case SkSVGTag::kPolyline:            return SkSVGPoly::MakePolyline();
        case SkSVGTag::kRadialGradient:      return SkSVGRadialGradient::Make();
        case SkSVGTag::kRect:                return SkSVGRect::Make();
        case SkSVGTag::kStop:                return SkSVGStop::Make();
        case SkSVGTag::kSvg:
            return SkSVGSVG::Make(ctx.fParent ? SkSVGSVG::Type::kInner : SkSVGSVG::Type::kRoot);
        case SkSVGTag::kText:                return SkSVGText::Make();
        case SkSVGTag::kTextPath:            return SkSVGTextPath::Make();
        case SkSVGTag::kTSpan:               return SkSVGTSpan::Make();
        case SkSVGTag::kUse:                 return SkSVGUse::Make();
        default:                             return nullptr;
    }
}

void parse_node_attributes(const SkDOM& xmlDom, const SkDOM::Node* xmlNode,
                           const sk_sp<SkSVGNode>& svgNode, SkSVGIDMapper* mapper) {
    const char *name, *value;
    SkDOM::AttrIter attrIter(xmlDom, xmlNode);
    while ((name = attrIter.next(&value))) {
        if (!strcmp(name, "id")) {
            mapper->set(SkString(value), svgNode);
            continue;
        }
        set_string_attribute(svgNode, name, value);
    }
}

sk_sp<SkSVGNode> construct_svg_node(const SkDOM& dom, const ConstructionContext& ctx,
                                    const SkDOM::Node* xmlNode) {
    const char* elem = dom.getName(xmlNode);
    const SkDOM::Type elemType = dom.getType(xmlNode);

    if (elemType == SkDOM::kText_Type) {
        SkASSERT(dom.countChildren(xmlNode) == 0);
        auto txt = SkSVGTextLiteral::Make();
        txt->setText(SkString(dom.getName(xmlNode)));
        ctx.fParent->appendChild(std::move(txt));
        return nullptr;
    }

    SkASSERT(elemType == SkDOM::kElement_Type);

    auto node = make_node_for_tag(ctx, elem);
    if (!node) {
        return nullptr;
    }

    parse_node_attributes(dom, xmlNode, node, ctx.fIDMapper);

    ConstructionContext localCtx(ctx, node);
    for (auto* child = dom.getFirstChild(xmlNode, nullptr); child;
         child = dom.getNextSibling(child)) {
        sk_sp<SkSVGNode> childNode = construct_svg_node(dom, localCtx, child);
        if (childNode) {
            node->appendChild(std::move(childNode));
        }
    }

    return node;
}

}  // namespace

SkSVGDOM::Builder& SkSVGDOM::Builder::setFontManager(sk_sp<SkFontMgr> fmgr) {
    fFontMgr = std::move(fmgr);
    return *this;
}

SkSVGDOM::Builder& SkSVGDOM::Builder::setResourceProvider(sk_sp<skresources::ResourceProvider> rp) {
    fResourceProvider = std::move(rp);
    return *this;
}

SkSVGDOM::Builder& SkSVGDOM::Builder::setTextShapingFactory(sk_sp<SkShapers::Factory> f) {
    fTextShapingFactory = f;
    return *this;
}

sk_sp<SkSVGDOM> SkSVGDOM::Builder::make(SkStream& str) const {
    TRACE_EVENT0("skia", TRACE_FUNC);
    SkDOM xmlDom;
    if (!xmlDom.build(str)) {
        return nullptr;
    }

    SkSVGIDMapper mapper;
    ConstructionContext ctx(&mapper);

    auto root = construct_svg_node(xmlDom, ctx, xmlDom.getRootNode());
    if (!root || root->tag() != SkSVGTag::kSvg) {
        return nullptr;
    }

    class NullResourceProvider final : public skresources::ResourceProvider {
        sk_sp<SkData> load(const char[], const char[]) const override { return nullptr; }
    };

    auto resource_provider = fResourceProvider ? fResourceProvider
                                               : sk_make_sp<NullResourceProvider>();
    auto factory = fTextShapingFactory ? fTextShapingFactory : SkShapers::Primitive::Factory();

    return sk_sp<SkSVGDOM>(new SkSVGDOM(sk_sp<SkSVGSVG>(static_cast<SkSVGSVG*>(root.release())),
                                        std::move(fFontMgr),
                                        std::move(resource_provider),
                                        std::move(mapper),
                                        std::move(factory)));
}

SkSVGDOM::SkSVGDOM(sk_sp<SkSVGSVG> root,
                   sk_sp<SkFontMgr> fmgr,
                   sk_sp<skresources::ResourceProvider> rp,
                   SkSVGIDMapper&& mapper,
                   sk_sp<SkShapers::Factory> fact)
    : fRoot(std::move(root))
    , fFontMgr(std::move(fmgr))
    , fTextShapingFactory(std::move(fact))
    , fResourceProvider(std::move(rp))
    , fIDMapper(std::move(mapper))
    , fContainerSize(fRoot->intrinsicSize(SkSVGLengthContext(SkSize::Make(0, 0)))) {
    SkASSERT(fResourceProvider);
    SkASSERT(fTextShapingFactory);
}

sk_sp<SkSVGDOM> SkSVGDOM::MakeFromStream(SkStream& str) { return Builder().make(str); }

void SkSVGDOM::render(SkCanvas* canvas) const {
    TRACE_EVENT0("skia", TRACE_FUNC);
    if (fRoot) {
        SkSVGLengthContext lctx(fContainerSize);
        SkSVGPresentationContext pctx;
        fRoot->render(SkSVGRenderContext(canvas,
                                         fFontMgr,
                                         fResourceProvider,
                                         fIDMapper,
                                         lctx,
                                         pctx,
                                         {nullptr, nullptr},
                                         fTextShapingFactory));
    }
}

void SkSVGDOM::renderNode(SkCanvas* canvas, SkSVGPresentationContext& pctx, const char* id) const {
    TRACE_EVENT0("skia", TRACE_FUNC);
    if (fRoot) {
        SkSVGLengthContext lctx(fContainerSize);
        fRoot->renderNode(SkSVGRenderContext(canvas,
                                             fFontMgr,
                                             fResourceProvider,
                                             fIDMapper,
                                             lctx,
                                             pctx,
                                             {nullptr, nullptr},
                                             fTextShapingFactory),
                          SkSVGIRI(SkSVGIRI::Type::kLocal, SkSVGStringType(id)));
    }
}

const SkSize& SkSVGDOM::containerSize() const { return fContainerSize; }

void SkSVGDOM::setContainerSize(const SkSize& containerSize) { fContainerSize = containerSize; }

sk_sp<SkSVGNode>* SkSVGDOM::findNodeById(const char* id) {
    SkString idStr(id);
    return this->fIDMapper.find(idStr);
}

bool SkSVGNode::setAttribute(const char* attributeName, const char* attributeValue) {
    return set_string_attribute(sk_ref_sp(this), attributeName, attributeValue);
}

// ============================================================================
// 25. SkSVGOpenTypeSVGDecoder.cpp
// ============================================================================

namespace {

class DataResourceProvider final : public skresources::ResourceProvider {
public:
    static sk_sp<skresources::ResourceProvider> Make() {
        return sk_sp<skresources::ResourceProvider>(new DataResourceProvider());
    }

    sk_sp<skresources::ImageAsset> loadImageAsset(const char[],
                                                  const char rname[],
                                                  const char[]) const override {
        if (auto data = decode_datauri("data:image/", rname)) {
            std::unique_ptr<SkCodec> codec = nullptr;
            if (SkPngDecoder::IsPng(data->bytes(), data->size())) {
                codec = SkPngDecoder::Decode(data, nullptr);
            } else if (SkJpegDecoder::IsJpeg(data->bytes(), data->size())) {
                codec = SkJpegDecoder::Decode(data, nullptr);
            } else {
                SkDEBUGFAIL("Unsupported codec");
                return nullptr;
            }
            if (!codec) {
                return nullptr;
            }
            return skresources::MultiFrameImageAsset::Make(std::move(codec));
        }
        return nullptr;
    }

private:
    DataResourceProvider() = default;

    static sk_sp<SkData> decode_datauri(const char prefix[], const char uri[]) {
        size_t offset = 0, b64DataLen = 0;
        if (!skia_rs_svg_dom_extract_data_uri_base64(
                    reinterpret_cast<const uint8_t*>(prefix), strlen(prefix),
                    reinterpret_cast<const uint8_t*>(uri), strlen(uri),
                    &offset, &b64DataLen)) {
            return nullptr;
        }
        const char* b64Data = uri + offset;
        size_t dataLen = 0;
        if (SkBase64::Decode(b64Data, b64DataLen, nullptr, &dataLen) != SkBase64::kNoError) {
            return nullptr;
        }
        sk_sp<SkData> data = SkData::MakeUninitialized(dataLen);
        void* rawData = data->writable_data();
        if (SkBase64::Decode(b64Data, b64DataLen, rawData, &dataLen) != SkBase64::kNoError) {
            return nullptr;
        }
        return data;
    }
};

}  // namespace

SkSVGOpenTypeSVGDecoder::SkSVGOpenTypeSVGDecoder(sk_sp<SkSVGDOM> skSvg, size_t approximateSize)
    : fSkSvg(std::move(skSvg)), fApproximateSize(approximateSize) {}

SkSVGOpenTypeSVGDecoder::~SkSVGOpenTypeSVGDecoder() = default;

std::unique_ptr<SkOpenTypeSVGDecoder> SkSVGOpenTypeSVGDecoder::Make(const uint8_t* svg,
                                                                    size_t svgLength) {
    std::unique_ptr<SkStreamAsset> stream = SkMemoryStream::MakeDirect(svg, svgLength);
    if (!stream) {
        return nullptr;
    }
    SkSVGDOM::Builder builder;
    builder.setResourceProvider(DataResourceProvider::Make());
    sk_sp<SkSVGDOM> skSvg = builder.make(*stream);
    if (!skSvg) {
        return nullptr;
    }
    return std::unique_ptr<SkOpenTypeSVGDecoder>(
            new SkSVGOpenTypeSVGDecoder(std::move(skSvg), svgLength));
}

size_t SkSVGOpenTypeSVGDecoder::approximateSize() { return fApproximateSize; }

bool SkSVGOpenTypeSVGDecoder::render(SkCanvas& canvas, int upem, SkGlyphID glyphId,
                                     SkColor foregroundColor, SkSpan<SkColor> palette) {
    SkSize emSize = SkSize::Make(SkScalar(upem), SkScalar(upem));
    fSkSvg->setContainerSize(emSize);

    SkSVGPresentationContext pctx;
    pctx.fInherited.fColor.set(foregroundColor);

    THashMap<SkString, SkSVGColorType> namedColors;
    if (!palette.empty()) {
        for (auto&& [i, color] : SkMakeEnumerate(palette)) {
            SkString colorId;
            skia_rs_svg_dom_format_opentype_color_id(
                    static_cast<uint32_t>(i), cb_set_string, &colorId);
            namedColors.set(colorId, color);
        }
        pctx.fNamedColors = &namedColors;
    }

    SkString glyphIdStr;
    skia_rs_svg_dom_format_opentype_glyph_id(
            static_cast<uint32_t>(glyphId), cb_set_string, &glyphIdStr);
    fSkSvg->renderNode(&canvas, pctx, glyphIdStr.c_str());
    return true;
}

// ============================================================================
// 26. SkSVGText.cpp
// ============================================================================

namespace {

SkFont resolve_svg_font(const SkSVGRenderContext& ctx) {
    const auto& family = ctx.presentationContext().fInherited.fFontFamily->family();
    const int weight = skia_rs_svg_dom_resolve_font_weight(
            static_cast<uint8_t>(ctx.presentationContext().fInherited.fFontWeight->type()));
    const int slant = skia_rs_svg_dom_resolve_font_slant(
            static_cast<uint8_t>(ctx.presentationContext().fInherited.fFontStyle->type()));
    const SkFontStyle style(weight,
                            SkFontStyle::kNormal_Width,
                            static_cast<SkFontStyle::Slant>(slant));

    const auto size = ctx.lengthContext().resolve(
            ctx.presentationContext().fInherited.fFontSize->size(),
            SkSVGLengthContext::LengthType::kVertical);

    auto tf = ctx.fontMgr()->legacyMakeTypeface(family.c_str(), style);
    if (!tf) {
        tf = ctx.fontMgr()->legacyMakeTypeface(nullptr, style);
    }
    SkASSERT(tf);
    SkFont font(std::move(tf), size);
    font.setHinting(SkFontHinting::kNone);
    font.setSubpixel(true);
    font.setLinearMetrics(true);
    font.setBaselineSnap(false);
    font.setEdging(SkFont::Edging::kAntiAlias);
    return font;
}

std::vector<float> resolve_lengths(const SkSVGLengthContext& lctx,
                                   const std::vector<SkSVGLength>& lengths,
                                   SkSVGLengthContext::LengthType lt) {
    std::vector<float> resolved;
    resolved.reserve(lengths.size());
    for (const auto& l : lengths) {
        resolved.push_back(lctx.resolve(l, lt));
    }
    return resolved;
}

float compute_alignment_factor(const SkSVGPresentationContext& pctx) {
    return skia_rs_svg_dom_compute_alignment_factor(
            static_cast<uint8_t>(pctx.fInherited.fTextAnchor->type()));
}

}  // namespace

SkSVGTextContext::ScopedPosResolver::ScopedPosResolver(const SkSVGTextContainer& txt,
                                                       const SkSVGLengthContext& lctx,
                                                       SkSVGTextContext* tctx,
                                                       size_t charIndexOffset)
    : fTextContext(tctx)
    , fParent(tctx->fPosResolver)
    , fCharIndexOffset(charIndexOffset)
    , fX(resolve_lengths(lctx, txt.getX(), SkSVGLengthContext::LengthType::kHorizontal))
    , fY(resolve_lengths(lctx, txt.getY(), SkSVGLengthContext::LengthType::kVertical))
    , fDx(resolve_lengths(lctx, txt.getDx(), SkSVGLengthContext::LengthType::kHorizontal))
    , fDy(resolve_lengths(lctx, txt.getDy(), SkSVGLengthContext::LengthType::kVertical))
    , fRotate(txt.getRotate()) {
    fTextContext->fPosResolver = this;
}

SkSVGTextContext::ScopedPosResolver::ScopedPosResolver(const SkSVGTextContainer& txt,
                                                       const SkSVGLengthContext& lctx,
                                                       SkSVGTextContext* tctx)
    : ScopedPosResolver(txt, lctx, tctx, tctx->fCurrentCharIndex) {}

SkSVGTextContext::ScopedPosResolver::~ScopedPosResolver() {
    fTextContext->fPosResolver = fParent;
}

SkSVGTextContext::PosAttrs SkSVGTextContext::ScopedPosResolver::resolve(size_t charIndex) const {
    PosAttrs attrs;

    if (charIndex < fLastPosIndex) {
        SkASSERT(charIndex >= fCharIndexOffset);
        const auto localCharIndex = charIndex - fCharIndexOffset;

        const auto hasAllLocal = localCharIndex < fX.size() &&
                                 localCharIndex < fY.size() &&
                                 localCharIndex < fDx.size() &&
                                 localCharIndex < fDy.size() &&
                                 localCharIndex < fRotate.size();
        if (!hasAllLocal && fParent) {
            attrs = fParent->resolve(charIndex);
        }

        SkiaRsSvgPosAttrs base = {
            attrs[PosAttrs::kX],
            attrs[PosAttrs::kY],
            attrs[PosAttrs::kDx],
            attrs[PosAttrs::kDy],
            attrs[PosAttrs::kRotate],
            static_cast<uint8_t>(attrs.isImplicitRotate() ? 1 : 0),
        };
        SkiaRsSvgPosAttrs out = skia_rs_svg_dom_apply_local_pos_attrs(
                base, localCharIndex,
                fX.data(), fX.size(),
                fY.data(), fY.size(),
                fDx.data(), fDx.size(),
                fDy.data(), fDy.size(),
                fRotate.data(), fRotate.size());
        attrs[PosAttrs::kX] = out.x;
        attrs[PosAttrs::kY] = out.y;
        attrs[PosAttrs::kDx] = out.dx;
        attrs[PosAttrs::kDy] = out.dy;
        attrs[PosAttrs::kRotate] = out.rotate;
        attrs.setImplicitRotate(out.implicit_rotate != 0);

        if (!attrs.hasAny()) {
            fLastPosIndex = charIndex;
        }
    }

    return attrs;
}

void SkSVGTextContext::ShapeBuffer::append(SkUnichar ch, PositionAdjustment pos) {
    if (!fUtf8PosAdjust.empty()) {
        pos.offset += fUtf8PosAdjust.back().offset;
    }

    char utf8_buf[SkUTF::kMaxBytesInUTF8Sequence];
    const auto utf8_len = SkToInt(SkUTF::ToUTF8(ch, utf8_buf));
    fUtf8.push_back_n(utf8_len, utf8_buf);
    fUtf8PosAdjust.push_back_n(utf8_len, pos);
}

void SkSVGTextContext::shapePendingBuffer(const SkSVGRenderContext& ctx, const SkFont& font) {
    const char* utf8 = fShapeBuffer.fUtf8.data();
    size_t utf8Bytes = fShapeBuffer.fUtf8.size();

    std::unique_ptr<SkShaper::FontRunIterator> font_runs =
            SkShaper::MakeFontMgrRunIterator(utf8, utf8Bytes, font, ctx.fontMgr());
    if (!font_runs) {
        return;
    }
    if (!fForcePrimitiveShaping) {
        const uint8_t defaultLTR = 0;
        std::unique_ptr<SkShaper::BiDiRunIterator> bidi =
                ctx.makeBidiRunIterator(utf8, utf8Bytes, defaultLTR);
        std::unique_ptr<SkShaper::LanguageRunIterator> language =
                SkShaper::MakeStdLanguageRunIterator(utf8, utf8Bytes);
        std::unique_ptr<SkShaper::ScriptRunIterator> script =
                ctx.makeScriptRunIterator(utf8, utf8Bytes);

        if (bidi && script && language) {
            fShaper->shape({utf8, utf8Bytes}, *font_runs, *bidi, *script, *language, {}, {}, this);
            fShapeBuffer.reset();
            return;
        }
    }

    SkShaper::TrivialBiDiRunIterator trivial_bidi{0, 0};
    SkShaper::TrivialScriptRunIterator trivial_script{0, 0};
    SkShaper::TrivialLanguageRunIterator trivial_lang{nullptr, 0};
    fShaper->shape({utf8, utf8Bytes}, *font_runs, trivial_bidi, trivial_script, trivial_lang,
                   {}, {}, this);
    fShapeBuffer.reset();
}

SkSVGTextContext::SkSVGTextContext(const SkSVGRenderContext& ctx,
                                   const ShapedTextCallback& cb,
                                   const SkSVGTextPath* tpath)
    : fRenderContext(ctx)
    , fCallback(cb)
    , fShaper(ctx.makeShaper())
    , fChunkAlignmentFactor(compute_alignment_factor(ctx.presentationContext())) {
    if (!fShaper) {
        fShaper = SkShapers::Primitive::PrimitiveText();
        fForcePrimitiveShaping = true;
    }
    if (tpath) {
        fPathData = std::make_unique<PathData>(ctx, *tpath);
        const auto& lctx = fRenderContext.lengthContext();
        fChunkPos.fX = skia_rs_svg_dom_resolve_text_path_start_offset(
                to_rs_len(tpath->getStartOffset()),
                fPathData->length(),
                to_rs_size(lctx.viewPort()),
                lctx_dpi(lctx));
    }
}

SkSVGTextContext::~SkSVGTextContext() {
    this->flushChunk(fRenderContext);
}

void SkSVGTextContext::shapeFragment(const SkString& txt, const SkSVGRenderContext& ctx,
                                     SkSVGXmlSpace xs) {
    fCurrentFill = ctx.fillPaint();
    fCurrentStroke = ctx.strokePaint();

    const auto font = resolve_svg_font(ctx);
    fShapeBuffer.reserve(txt.size());

    const char* ch_ptr = txt.c_str();
    const char* ch_end = ch_ptr + txt.size();

    while (ch_ptr < ch_end) {
        auto ch = SkUTF::NextUTF8(&ch_ptr, ch_end);
        ch = skia_rs_svg_dom_filter_xml_space_char(
                ch, static_cast<uint8_t>(xs), fPrevCharSpace);
        if (ch < 0) {
            continue;
        }

        SkASSERT(fPosResolver);
        const auto pos = fPosResolver->resolve(fCurrentCharIndex++);

        if (pos.has(PosAttrs::kX) || pos.has(PosAttrs::kY)) {
            this->shapePendingBuffer(ctx, font);
            this->flushChunk(ctx);

            if (pos.has(PosAttrs::kX)) {
                fChunkPos.fX = pos[PosAttrs::kX];
            }
            if (pos.has(PosAttrs::kY)) {
                fChunkPos.fY = pos[PosAttrs::kY];
            }
        }

        fShapeBuffer.append(ch, {
            {
                pos.has(PosAttrs::kDx) ? pos[PosAttrs::kDx] : 0,
                pos.has(PosAttrs::kDy) ? pos[PosAttrs::kDy] : 0,
            },
            pos.has(PosAttrs::kRotate) ? SkDegreesToRadians(pos[PosAttrs::kRotate]) : 0,
        });

        fPrevCharSpace = (ch == ' ');
    }

    this->shapePendingBuffer(ctx, font);
}

SkSVGTextContext::PathData::PathData(const SkSVGRenderContext& ctx, const SkSVGTextPath& tpath) {
    const auto ref = ctx.findNodeById(tpath.getHref());
    if (!ref) {
        return;
    }
    SkContourMeasureIter cmi(ref->asPath(ctx), false);
    while (sk_sp<SkContourMeasure> contour = cmi.next()) {
        fLength += contour->length();
        fContours.push_back(std::move(contour));
    }
}

SkMatrix SkSVGTextContext::PathData::getMatrixAt(float offset) const {
    STArray<16, float, true> lengths;
    lengths.reserve_exact(SkToInt(fContours.size()));
    for (const auto& c : fContours) {
        lengths.push_back(c->length());
    }
    size_t idx = 0;
    float local_offset = 0;
    if (skia_rs_svg_dom_find_contour_at_offset(
                lengths.data(), lengths.size(), offset, &idx, &local_offset)) {
        SkMatrix m;
        return fContours[idx]->getMatrix(local_offset, &m) ? m : SkMatrix::I();
    }
    return SkMatrix::Translate(std::numeric_limits<float>::infinity(),
                               std::numeric_limits<float>::infinity());
}

SkRSXform SkSVGTextContext::computeGlyphXform(SkGlyphID glyph, const SkFont& font,
                                              const SkPoint& glyph_pos,
                                              const PositionAdjustment& pos_adjust) const {
    const SkiaRsSvgPoint chunk_pos = {fChunkPos.fX, fChunkPos.fY};
    const SkiaRsSvgPoint gpos = {glyph_pos.fX, glyph_pos.fY};
    const SkiaRsSvgPosAdjust adj = {pos_adjust.offset.fX, pos_adjust.offset.fY,
                                    pos_adjust.rotation};
    const SkiaRsSvgPoint adv = {fChunkAdvance.fX, fChunkAdvance.fY};

    if (!fPathData) {
        const auto xf = skia_rs_svg_dom_compute_glyph_xform_linear(
                chunk_pos, gpos, adj, adv, fChunkAlignmentFactor);
        return SkRSXform::Make(xf.scos, xf.ssin, xf.tx, xf.ty);
    }

    const float glyph_width = font.getWidth(glyph);
    const float path_offset = skia_rs_svg_dom_compute_text_path_glyph_offset(
            chunk_pos, gpos, adj, adv, fChunkAlignmentFactor, glyph_width);
    const SkMatrix path_mat = fPathData->getMatrixAt(path_offset);
    const auto xf = skia_rs_svg_dom_compute_glyph_xform_on_path(
            to_rs_mat(path_mat), glyph_width, adj);
    return SkRSXform::Make(xf.scos, xf.ssin, xf.tx, xf.ty);
}

void SkSVGTextContext::flushChunk(const SkSVGRenderContext& ctx) {
    SkTextBlobBuilder blobBuilder;

    for (const auto& run : fRuns) {
        const auto& buf = blobBuilder.allocRunRSXform(run.font, SkToInt(run.glyphCount));
        std::copy(run.glyphs.get(), run.glyphs.get() + run.glyphCount, buf.glyphs);
        for (size_t i = 0; i < run.glyphCount; ++i) {
            buf.xforms()[i] = this->computeGlyphXform(
                    run.glyphs[i], run.font, run.glyphPos[i], run.glyhPosAdjust[i]);
        }
        fCallback(ctx, blobBuilder.make(), run.fillPaint.get(), run.strokePaint.get());
    }

    fChunkPos += fChunkAdvance;
    fChunkAdvance = {0, 0};
    fChunkAlignmentFactor = compute_alignment_factor(ctx.presentationContext());
    fRuns.clear();
}

SkShaper::RunHandler::Buffer SkSVGTextContext::runBuffer(const RunInfo& ri) {
    SkASSERT(ri.glyphCount);

    fRuns.push_back({
        ri.fFont,
        fCurrentFill.has_value()   ? std::make_unique<SkPaint>(*fCurrentFill)   : nullptr,
        fCurrentStroke.has_value() ? std::make_unique<SkPaint>(*fCurrentStroke) : nullptr,
        std::make_unique<SkGlyphID[]         >(ri.glyphCount),
        std::make_unique<SkPoint[]           >(ri.glyphCount),
        std::make_unique<PositionAdjustment[]>(ri.glyphCount),
        ri.glyphCount,
        ri.fAdvance,
    });

    fShapeClusterBuffer.resize(std::max(fShapeClusterBuffer.size(), ri.glyphCount));

    return {
        fRuns.back().glyphs.get(),
        fRuns.back().glyphPos.get(),
        nullptr,
        fShapeClusterBuffer.data(),
        fChunkAdvance,
    };
}

void SkSVGTextContext::commitRunBuffer(const RunInfo& ri) {
    const auto& current_run = fRuns.back();
    for (size_t i = 0; i < ri.glyphCount; ++i) {
        const auto utf8_index = fShapeClusterBuffer[i];
        current_run.glyhPosAdjust[i] = fShapeBuffer.fUtf8PosAdjust[SkToInt(utf8_index)];
    }
    fChunkAdvance += ri.fAdvance;
}

void SkSVGTextContext::commitLine() {
    if (!fShapeBuffer.fUtf8PosAdjust.empty()) {
        fChunkAdvance += fShapeBuffer.fUtf8PosAdjust.back().offset;
    }
}

void SkSVGTextFragment::renderText(const SkSVGRenderContext& ctx, SkSVGTextContext* tctx,
                                   SkSVGXmlSpace xs) const {
    SkSVGRenderContext localContext(ctx);
    if (this->onPrepareToRender(&localContext)) {
        this->onShapeText(localContext, tctx, xs);
    }
}

SkPath SkSVGTextFragment::onAsPath(const SkSVGRenderContext&) const { return SkPath(); }

void SkSVGTextContainer::appendChild(sk_sp<SkSVGNode> child) {
    if (skia_rs_svg_dom_is_allowed_text_child_tag(static_cast<uint8_t>(child->tag()))) {
        fChildren.push_back(
                sk_sp<SkSVGTextFragment>(static_cast<SkSVGTextFragment*>(child.release())));
    }
}

void SkSVGTextContainer::onShapeText(const SkSVGRenderContext& ctx, SkSVGTextContext* tctx,
                                     SkSVGXmlSpace) const {
    SkASSERT(tctx);
    const SkSVGTextContext::ScopedPosResolver resolver(*this, ctx.lengthContext(), tctx);
    for (const auto& frag : fChildren) {
        frag->renderText(ctx, tctx, this->getXmlSpace());
    }
}

bool SkSVGTextContainer::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setX(SkSVGAttributeParser::parse<std::vector<SkSVGLength>>("x", name, value)) ||
           this->setY(SkSVGAttributeParser::parse<std::vector<SkSVGLength>>("y", name, value)) ||
           this->setDx(SkSVGAttributeParser::parse<std::vector<SkSVGLength>>("dx", name, value)) ||
           this->setDy(SkSVGAttributeParser::parse<std::vector<SkSVGLength>>("dy", name, value)) ||
           this->setRotate(SkSVGAttributeParser::parse<std::vector<SkSVGNumberType>>(
                   "rotate", name, value)) ||
           this->setXmlSpace(SkSVGAttributeParser::parse<SkSVGXmlSpace>("xml:space", name, value));
}

void SkSVGTextLiteral::onShapeText(const SkSVGRenderContext& ctx, SkSVGTextContext* tctx,
                                   SkSVGXmlSpace xs) const {
    SkASSERT(tctx);
    tctx->shapeFragment(this->getText(), ctx, xs);
}

void SkSVGText::onRender(const SkSVGRenderContext& ctx) const {
    const SkSVGTextContext::ShapedTextCallback render_text = [](const SkSVGRenderContext& ctx,
                                                                const sk_sp<SkTextBlob>& blob,
                                                                const SkPaint* fill,
                                                                const SkPaint* stroke) {
        if (fill) {
            ctx.canvas()->drawTextBlob(blob, 0, 0, *fill);
        }
        if (stroke) {
            ctx.canvas()->drawTextBlob(blob, 0, 0, *stroke);
        }
    };
    SkSVGTextContext tctx(ctx, render_text);
    this->onShapeText(ctx, &tctx, this->getXmlSpace());
}

SkRect SkSVGText::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    SkRect bounds = SkRect::MakeEmpty();
    const SkSVGTextContext::ShapedTextCallback compute_bounds =
        [&bounds](const SkSVGRenderContext&, const sk_sp<SkTextBlob>& blob,
                  const SkPaint*, const SkPaint*) {
            if (!blob) {
                return;
            }
            AutoSTArray<64, SkRect> glyphBounds;
            for (SkTextBlobRunIterator it(blob.get()); !it.done(); it.next()) {
                const auto nglyphs = it.glyphCount();
                glyphBounds.reset(SkToInt(nglyphs));
                it.font().getBounds({it.glyphs(), nglyphs}, {glyphBounds.get(), nglyphs}, nullptr);
                SkASSERT(it.positioning() == SkTextBlobRunIterator::kRSXform_Positioning);
                SkMatrix m;
                for (uint32_t i = 0; i < it.glyphCount(); ++i) {
                    m.setRSXform(it.xforms()[i]);
                    bounds.join(m.mapRect(glyphBounds[i]));
                }
            }
        };
    {
        SkSVGTextContext tctx(ctx, compute_bounds);
        this->onShapeText(ctx, &tctx, this->getXmlSpace());
    }
    return bounds;
}

SkPath SkSVGText::onAsPath(const SkSVGRenderContext& ctx) const {
    SkPathBuilder builder;
    const SkSVGTextContext::ShapedTextCallback as_path =
        [&builder](const SkSVGRenderContext&, const sk_sp<SkTextBlob>& blob,
                   const SkPaint*, const SkPaint*) {
            if (!blob) {
                return;
            }
            for (SkTextBlobRunIterator it(blob.get()); !it.done(); it.next()) {
                struct GetPathsCtx {
                    SkPathBuilder& builder;
                    const SkRSXform* xform;
                } get_paths_ctx{builder, it.xforms()};

                it.font().getPaths({it.glyphs(), it.glyphCount()},
                                   [](const SkPath* path, const SkMatrix& matrix, void* raw_ctx) {
                                       auto* gctx = static_cast<GetPathsCtx*>(raw_ctx);
                                       const auto& glyph_rsx = *gctx->xform++;
                                       if (!path) {
                                           return;
                                       }
                                       SkMatrix glyph_matrix;
                                       glyph_matrix.setRSXform(glyph_rsx);
                                       glyph_matrix.preConcat(matrix);
                                       gctx->builder.addPath(path->makeTransform(glyph_matrix));
                                   },
                                   &get_paths_ctx);
            }
        };
    {
        SkSVGTextContext tctx(ctx, as_path);
        this->onShapeText(ctx, &tctx, this->getXmlSpace());
    }
    return this->mapToParent(builder.detach());
}

void SkSVGTextPath::onShapeText(const SkSVGRenderContext& ctx, SkSVGTextContext* parent_tctx,
                                SkSVGXmlSpace xs) const {
    SkASSERT(parent_tctx);
    SkSVGTextContext tctx(ctx, parent_tctx->getCallback(), this);
    this->INHERITED::onShapeText(ctx, &tctx, xs);
}

bool SkSVGTextPath::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setHref(SkSVGAttributeParser::parse<SkSVGIRI>("xlink:href", name, value)) ||
           this->setStartOffset(SkSVGAttributeParser::parse<SkSVGLength>("startOffset", name, value));
}
