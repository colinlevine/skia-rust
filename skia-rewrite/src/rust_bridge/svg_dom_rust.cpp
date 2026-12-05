/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge implementing the 27 non-filter translation units in
// `modules/svg/src/*.cpp` via `skia-rs-svg-dom` and auto-generated FFI header.

#include "include/codec/SkCodec.h"
#include "include/codec/SkJpegDecoder.h"
#include "include/codec/SkPngDecoder.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPictureRecorder.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkShader.h"
#include "include/core/SkStream.h"
#include "include/core/SkTextBlob.h"
#include "include/effects/SkDashPathEffect.h"
#include "include/effects/SkGradient.h"
#include "include/effects/SkLumaColorFilter.h"
#include "include/pathops/SkPathOps.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTemplates.h"
#include "include/utils/SkParsePath.h"
#include "modules/skresources/include/SkResources.h"
#include "modules/skshaper/include/SkShaper_factory.h"
#include "modules/svg/include/SkSVGAttributeParser.h"
#include "modules/svg/include/SkSVGCircle.h"
#include "modules/svg/include/SkSVGClipPath.h"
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
#include "modules/svg/include/SkSVGImage.h"
#include "modules/svg/include/SkSVGLine.h"
#include "modules/svg/include/SkSVGLinearGradient.h"
#include "modules/svg/include/SkSVGMask.h"
#include "modules/svg/include/SkSVGOpenTypeSVGDecoder.h"
#include "modules/svg/include/SkSVGPath.h"
#include "modules/svg/include/SkSVGPattern.h"
#include "modules/svg/include/SkSVGPoly.h"
#include "modules/svg/include/SkSVGRadialGradient.h"
#include "modules/svg/include/SkSVGRect.h"
#include "modules/svg/include/SkSVGRenderContext.h"
#include "modules/svg/include/SkSVGSVG.h"
#include "modules/svg/include/SkSVGStop.h"
#include "modules/svg/include/SkSVGText.h"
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
#include "src/rust_bridge/gen/skia_rs_svg_dom.h"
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

namespace {

inline const uint8_t* u8_ptr(const char* s) { return reinterpret_cast<const uint8_t*>(s); }
inline SkiaRsSvgLength to_rs_len(const SkSVGLength& l) { return {l.value(), static_cast<uint8_t>(l.unit())}; }
inline SkSVGLength from_rs_len(SkiaRsSvgLength l) { return SkSVGLength(l.value, static_cast<SkSVGLength::Unit>(l.unit)); }
inline SkiaRsSvgOptLength to_opt_len(const std::optional<SkSVGLength>& l) {
    return l ? SkiaRsSvgOptLength{true, l->value(), static_cast<uint8_t>(l->unit())}
             : SkiaRsSvgOptLength{false, 0.0f, 0};
}
inline SkiaRsSvgSize to_rs_size(const SkSize& s) { return {s.width(), s.height()}; }
inline SkSize from_rs_size(SkiaRsSvgSize s) { return SkSize::Make(s.width, s.height); }
inline SkiaRsSvgRect to_rs_rect(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkRect from_rs_rect(SkiaRsSvgRect r) { return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
inline SkiaRsSvgMatrix3 to_rs_mat(const SkMatrix& m) { SkiaRsSvgMatrix3 o; m.get9(o.m); return o; }
inline SkMatrix from_rs_mat(SkiaRsSvgMatrix3 m) { SkMatrix o; o.set9(m.m); return o; }
inline SkiaRsSvgPreserveAspectRatio to_rs_par(SkSVGPreserveAspectRatio p) {
    return {static_cast<uint8_t>(p.fAlign), static_cast<uint8_t>(p.fScale)};
}
inline SkSVGPreserveAspectRatio from_rs_par(SkiaRsSvgPreserveAspectRatio p) {
    return {static_cast<SkSVGPreserveAspectRatio::Align>(p.align),
            static_cast<SkSVGPreserveAspectRatio::Scale>(p.scale)};
}
inline SkiaRsSvgObbTransform to_rs_obbt(SkSVGRenderContext::OBBTransform o) {
    return {o.offset.x, o.offset.y, o.scale.x, o.scale.y};
}
inline float lctx_dpi(const SkSVGLengthContext& lctx) {
    return lctx.resolve(SkSVGLength(1.0f, SkSVGLength::Unit::kIN),
                        SkSVGLengthContext::LengthType::kHorizontal);
}

void cb_set_str(void* ctx, const uint8_t* d, size_t n) {
    static_cast<SkString*>(ctx)->set(reinterpret_cast<const char*>(d), n);
}
void cb_append_str(void* ctx, const uint8_t* d, size_t n) {
    static_cast<SkString*>(ctx)->append(reinterpret_cast<const char*>(d), n);
}
void cb_push_var(void* ctx, const uint8_t* d, size_t n) {
    static_cast<SkSVGColor::Vars*>(ctx)->emplace_back(reinterpret_cast<const char*>(d), n);
}
void cb_push_pt(void* ctx, float x, float y) {
    static_cast<SkSVGPointsType*>(ctx)->push_back(SkPoint::Make(x, y));
}
void cb_push_len(void* ctx, float v, uint8_t u) {
    static_cast<std::vector<SkSVGLength>*>(ctx)->emplace_back(v, static_cast<SkSVGLength::Unit>(u));
}
void cb_push_f32(void* ctx, float v) {
    static_cast<std::vector<SkSVGNumberType>*>(ctx)->push_back(v);
}
void cb_push_scalar_arr(void* ctx, float v) {
    static_cast<STArray<128, SkScalar, true>*>(ctx)->push_back(v);
}
SkSVGColor make_svg_color(uint8_t kind, uint32_t color, SkSVGColor::Vars&& vars) {
    auto t = static_cast<SkSVGColor::Type>(kind);
    return (t == SkSVGColor::Type::kColor) ? SkSVGColor(color, std::move(vars))
                                           : SkSVGColor(t, std::move(vars));
}

}  // namespace

#define SVG_PARSE(Setter, Type, Name) this->Setter(SkSVGAttributeParser::parse<Type>(Name, n, v))

// ============================================================================
// 1. SkSVGAttribute.cpp
// ============================================================================

SkSVGPresentationAttributes SkSVGPresentationAttributes::MakeInitial() {
    SkSVGPresentationAttributes r;
    r.fFill.set(SkSVGPaint(SkSVGColor(SK_ColorBLACK)));
    r.fFillOpacity.set(SkSVGNumberType(1));
    r.fFillRule.set(SkSVGFillRule(SkSVGFillRule::Type::kNonZero));
    r.fClipRule.set(SkSVGFillRule(SkSVGFillRule::Type::kNonZero));
    r.fStroke.set(SkSVGPaint(SkSVGPaint::Type::kNone));
    r.fStrokeDashArray.set(SkSVGDashArray(SkSVGDashArray::Type::kNone));
    r.fStrokeDashOffset.set(SkSVGLength(0));
    r.fStrokeLineCap.set(SkSVGLineCap::kButt);
    r.fStrokeLineJoin.set(SkSVGLineJoin(SkSVGLineJoin::Type::kMiter));
    r.fStrokeMiterLimit.set(SkSVGNumberType(4));
    r.fStrokeOpacity.set(SkSVGNumberType(1));
    r.fStrokeWidth.set(SkSVGLength(1));
    r.fVisibility.set(SkSVGVisibility(SkSVGVisibility::Type::kVisible));
    r.fColor.set(SkSVGColorType(SK_ColorBLACK));
    r.fColorInterpolation.set(SkSVGColorspace::kSRGB);
    r.fColorInterpolationFilters.set(SkSVGColorspace::kLinearRGB);
    r.fFontFamily.init("Sans");
    r.fFontStyle.init(SkSVGFontStyle::Type::kNormal);
    r.fFontSize.init(SkSVGLength(24));
    r.fFontWeight.init(SkSVGFontWeight::Type::kNormal);
    r.fTextAnchor.init(SkSVGTextAnchor::Type::kStart);
    r.fDisplay.init(SkSVGDisplay::kInline);
    r.fStopColor.set(SkSVGColor(SK_ColorBLACK));
    r.fStopOpacity.set(SkSVGNumberType(1));
    r.fFloodColor.set(SkSVGColor(SK_ColorBLACK));
    r.fFloodOpacity.set(SkSVGNumberType(1));
    r.fLightingColor.set(SkSVGColor(SK_ColorWHITE));
    return r;
}

// ============================================================================
// 2. SkSVGAttributeParser.cpp
// ============================================================================

#define CUR_BYTES u8_ptr(fCurPos), static_cast<size_t>(fEndPos - fCurPos)

#define DEF_TOK_BOOL(Method, Kind)                                              \
    bool SkSVGAttributeParser::Method() {                                       \
        size_t consumed = 0;                                                    \
        bool ok = skia_rs_svg_dom_parse_token_bool(Kind, CUR_BYTES, &consumed); \
        fCurPos += consumed;                                                    \
        return ok;                                                              \
    }

#define DEF_PARSE_I32(Method, Kind)                                          \
    bool SkSVGAttributeParser::Method(int32_t* out) {                        \
        size_t consumed = 0;                                                 \
        bool ok = skia_rs_svg_dom_parse_i32(Kind, CUR_BYTES, out, &consumed);\
        fCurPos += consumed;                                                 \
        return ok;                                                           \
    }

#define DEF_PARSE_U32(Method, Kind)                                                \
    bool SkSVGAttributeParser::Method(SkColor* c) {                                \
        size_t consumed = 0;                                                       \
        bool ok = skia_rs_svg_dom_parse_color_u32(Kind, CUR_BYTES, c, &consumed);  \
        fCurPos += consumed;                                                       \
        return ok;                                                                 \
    }

#define DEF_PARSE_MAT(Method, Kind)                                              \
    bool SkSVGAttributeParser::Method(SkMatrix* mat) {                           \
        size_t consumed = 0;                                                     \
        SkiaRsSvgMatrix3 m{};                                                    \
        bool ok = skia_rs_svg_dom_parse_matrix(Kind, CUR_BYTES, &m, &consumed);  \
        fCurPos += consumed;                                                     \
        if (ok) { *mat = from_rs_mat(m); }                                       \
        return ok;                                                               \
    }

#define DEF_TPL_ENUM(Type, Kind, Construct)                                   \
    template <>                                                               \
    bool SkSVGAttributeParser::parse(Type* out) {                             \
        size_t consumed = 0;                                                  \
        uint8_t v = 0;                                                        \
        bool ok = skia_rs_svg_dom_parse_enum(Kind, CUR_BYTES, &v, &consumed); \
        fCurPos += consumed;                                                  \
        if (ok) { *out = Construct(v); }                                      \
        return ok;                                                            \
    }

SkSVGAttributeParser::SkSVGAttributeParser(const char attributeString[])
        : fCurPos(attributeString), fEndPos(fCurPos + strlen(attributeString)) {}

bool SkSVGAttributeParser::matchStringToken(const char* token, const char** newPos) const {
    size_t consumed = 0;
    bool ok = skia_rs_svg_dom_match_string_token(CUR_BYTES, u8_ptr(token), strlen(token), &consumed);
    if (ok && newPos) { *newPos = fCurPos + consumed; }
    return ok;
}
bool SkSVGAttributeParser::matchHexToken(const char** newPos) const {
    size_t consumed = 0;
    bool ok = skia_rs_svg_dom_match_hex_token(CUR_BYTES, &consumed);
    *newPos = fCurPos + consumed;
    return ok;
}
bool SkSVGAttributeParser::parseEOSToken() { return fCurPos == fEndPos; }
bool SkSVGAttributeParser::parseExpectedStringToken(const char* expected) {
    size_t consumed = 0;
    bool ok = skia_rs_svg_dom_parse_expected_string_token(
            CUR_BYTES, u8_ptr(expected), strlen(expected), &consumed);
    fCurPos += consumed;
    return ok;
}

DEF_TOK_BOOL(parseWSToken, 0)
DEF_TOK_BOOL(parseSepToken, 1)
DEF_TOK_BOOL(parseCommaWspToken, 2)

bool SkSVGAttributeParser::parseScalarToken(SkScalar* res) {
    size_t consumed = 0;
    bool ok = skia_rs_svg_dom_parse_f32(0, CUR_BYTES, res, &consumed);
    fCurPos += consumed;
    return ok;
}
template <>
bool SkSVGAttributeParser::parse(SkSVGNumberType* number) {
    size_t consumed = 0;
    bool ok = skia_rs_svg_dom_parse_f32(1, CUR_BYTES, number, &consumed);
    fCurPos += consumed;
    return ok;
}

DEF_PARSE_I32(parseInt32Token, 0)
DEF_PARSE_I32(parseColorComponentIntegralToken, 2)
DEF_PARSE_I32(parseColorComponentFractionalToken, 3)
DEF_PARSE_I32(parseColorComponentScalarToken, 4)
DEF_PARSE_I32(parseColorComponentToken, 5)
bool SkSVGAttributeParser::parseInteger(SkSVGIntegerType* number) {
    size_t consumed = 0;
    int32_t v = 0;
    bool ok = skia_rs_svg_dom_parse_i32(6, CUR_BYTES, &v, &consumed);
    fCurPos += consumed;
    if (ok) { *number = v; }
    return ok;
}
bool SkSVGAttributeParser::parseEscape(SkUnichar* c) {
    size_t consumed = 0;
    int32_t cp = 0xFFFD;
    bool ok = skia_rs_svg_dom_parse_i32(1, CUR_BYTES, &cp, &consumed);
    if (ok) { *c = cp; fCurPos += consumed; } else { *c = 0xFFFD; }
    return ok;
}

bool SkSVGAttributeParser::parseIdentToken(SkString* ident) {
    size_t consumed = 0;
    bool ok = skia_rs_svg_dom_parse_ident_token(CUR_BYTES, cb_append_str, ident, &consumed);
    fCurPos += consumed;
    return ok;
}
bool SkSVGAttributeParser::parseLengthUnitToken(SkSVGLength::Unit* unit) {
    size_t consumed = 0;
    uint8_t u = 0;
    bool ok = skia_rs_svg_dom_parse_enum(0, CUR_BYTES, &u, &consumed);
    if (ok) { *unit = static_cast<SkSVGLength::Unit>(u); }
    fCurPos += consumed;
    return ok;
}

DEF_PARSE_U32(parseNamedColorToken, 0)
DEF_PARSE_U32(parseHexColorToken, 1)
DEF_PARSE_U32(parseRGBColorToken, 2)
DEF_PARSE_U32(parseRGBAColorToken, 3)
DEF_PARSE_U32(parseColorToken, 4)
bool SkSVGAttributeParser::parseSVGColorType(SkSVGColorType* color) { return this->parseColorToken(color); }
template <>
bool SkSVGAttributeParser::parse(SkSVGColorType* color) {
    size_t consumed = 0;
    bool ok = skia_rs_svg_dom_parse_color_u32(5, CUR_BYTES, color, &consumed);
    fCurPos += consumed;
    return ok;
}

bool SkSVGAttributeParser::parseSVGColor(SkSVGColor* color, SkSVGColor::Vars&& vars) {
    size_t consumed = 0;
    uint8_t kind = 0;
    uint32_t c = SK_ColorBLACK;
    bool ok = skia_rs_svg_dom_parse_svg_color(
            true, CUR_BYTES, &kind, &c, cb_push_var, &vars, &consumed);
    fCurPos += consumed;
    if (ok) { *color = make_svg_color(kind, c, std::move(vars)); }
    return ok;
}
template <>
bool SkSVGAttributeParser::parse(SkSVGColor* color) {
    size_t consumed = 0;
    uint8_t kind = 0;
    uint32_t c = SK_ColorBLACK;
    SkSVGColor::Vars vars;
    bool ok = skia_rs_svg_dom_parse_svg_color(
            false, CUR_BYTES, &kind, &c, cb_push_var, &vars, &consumed);
    fCurPos += consumed;
    if (ok) { *color = make_svg_color(kind, c, std::move(vars)); }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGIRI* iri) {
    size_t consumed = 0;
    uint8_t kind = 0;
    SkString str;
    bool ok = skia_rs_svg_dom_parse_iri(CUR_BYTES, &kind, cb_set_str, &str, &consumed);
    fCurPos += consumed;
    if (ok) { *iri = SkSVGIRI(static_cast<SkSVGIRI::Type>(kind), str); }
    return ok;
}
bool SkSVGAttributeParser::parseFuncIRI(SkSVGFuncIRI* iri) {
    size_t consumed = 0;
    uint8_t iri_kind = 0;
    SkString str;
    bool ok = skia_rs_svg_dom_parse_func_iri(
            true, CUR_BYTES, nullptr, &iri_kind, cb_set_str, &str, &consumed);
    fCurPos += consumed;
    if (ok) { *iri = SkSVGFuncIRI(SkSVGIRI(static_cast<SkSVGIRI::Type>(iri_kind), str)); }
    return ok;
}
template <>
bool SkSVGAttributeParser::parse(SkSVGFuncIRI* firi) {
    size_t consumed = 0;
    uint8_t func_kind = 0, iri_kind = 0;
    SkString str;
    bool ok = skia_rs_svg_dom_parse_func_iri(
            false, CUR_BYTES, &func_kind, &iri_kind, cb_set_str, &str, &consumed);
    fCurPos += consumed;
    if (ok) {
        *firi = (static_cast<SkSVGFuncIRI::Type>(func_kind) == SkSVGFuncIRI::Type::kNone)
                        ? SkSVGFuncIRI()
                        : SkSVGFuncIRI(SkSVGIRI(static_cast<SkSVGIRI::Type>(iri_kind), str));
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGStringType* result) {
    if (this->parseEOSToken()) { return false; }
    *result = SkSVGStringType(fCurPos);
    fCurPos += result->size();
    return this->parseEOSToken();
}
template <>
bool SkSVGAttributeParser::parse(SkSVGLength* length) {
    size_t consumed = 0;
    SkiaRsSvgLength l{};
    bool ok = skia_rs_svg_dom_parse_length(CUR_BYTES, &l, &consumed);
    fCurPos += consumed;
    if (ok) { *length = from_rs_len(l); }
    return ok;
}
bool SkSVGAttributeParser::parseViewBox(SkSVGViewBoxType* vb) {
    size_t consumed = 0;
    SkiaRsSvgRect r{};
    bool ok = skia_rs_svg_dom_parse_view_box(CUR_BYTES, &r, &consumed);
    fCurPos += consumed;
    if (ok) { *vb = from_rs_rect(r); }
    return ok;
}

DEF_PARSE_MAT(parseMatrixToken, 0)
DEF_PARSE_MAT(parseTranslateToken, 1)
DEF_PARSE_MAT(parseScaleToken, 2)
DEF_PARSE_MAT(parseRotateToken, 3)
DEF_PARSE_MAT(parseSkewXToken, 4)
DEF_PARSE_MAT(parseSkewYToken, 5)
template <>
bool SkSVGAttributeParser::parse(SkSVGTransformType* t) {
    size_t consumed = 0;
    SkiaRsSvgMatrix3 m{};
    bool ok = skia_rs_svg_dom_parse_matrix(6, CUR_BYTES, &m, &consumed);
    fCurPos += consumed;
    if (ok) { *t = from_rs_mat(m); }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse(SkSVGPaint* paint) {
    size_t consumed = 0;
    uint8_t pk = 0, ck = 0, ik = 0;
    uint32_t c = SK_ColorBLACK;
    SkString iri_str;
    SkSVGColor::Vars vars;
    bool ok = skia_rs_svg_dom_parse_paint(
            CUR_BYTES, &pk, &ck, &c, &ik, cb_set_str, &iri_str, cb_push_var, &vars, &consumed);
    fCurPos += consumed;
    if (ok) {
        auto type = static_cast<SkSVGPaint::Type>(pk);
        if (type == SkSVGPaint::Type::kNone) {
            *paint = SkSVGPaint(SkSVGPaint::Type::kNone);
        } else if (type == SkSVGPaint::Type::kColor) {
            *paint = SkSVGPaint(make_svg_color(ck, c, std::move(vars)));
        } else {
            *paint = SkSVGPaint(SkSVGIRI(static_cast<SkSVGIRI::Type>(ik), iri_str),
                                make_svg_color(ck, c, std::move(vars)));
        }
    }
    return ok;
}

DEF_TPL_ENUM(SkSVGLineCap, 1, static_cast<SkSVGLineCap>)
DEF_TPL_ENUM(SkSVGLineJoin, 2, [](uint8_t v) { return SkSVGLineJoin(static_cast<SkSVGLineJoin::Type>(v)); })
DEF_TPL_ENUM(SkSVGObjectBoundingBoxUnits, 3,
             [](uint8_t v) { return SkSVGObjectBoundingBoxUnits(static_cast<SkSVGObjectBoundingBoxUnits::Type>(v)); })
DEF_TPL_ENUM(SkSVGFillRule, 4, [](uint8_t v) { return SkSVGFillRule(static_cast<SkSVGFillRule::Type>(v)); })
DEF_TPL_ENUM(SkSVGVisibility, 5, [](uint8_t v) { return SkSVGVisibility(static_cast<SkSVGVisibility::Type>(v)); })
DEF_TPL_ENUM(SkSVGFontStyle, 6, [](uint8_t v) { return SkSVGFontStyle(static_cast<SkSVGFontStyle::Type>(v)); })
DEF_TPL_ENUM(SkSVGFontWeight, 7, [](uint8_t v) { return SkSVGFontWeight(static_cast<SkSVGFontWeight::Type>(v)); })
DEF_TPL_ENUM(SkSVGTextAnchor, 8, [](uint8_t v) { return SkSVGTextAnchor(static_cast<SkSVGTextAnchor::Type>(v)); })
DEF_TPL_ENUM(SkSVGColorspace, 9, static_cast<SkSVGColorspace>)
DEF_TPL_ENUM(SkSVGDisplay, 10, static_cast<SkSVGDisplay>)
DEF_TPL_ENUM(SkSVGSpreadMethod, 11, [](uint8_t v) { return SkSVGSpreadMethod(static_cast<SkSVGSpreadMethod::Type>(v)); })
DEF_TPL_ENUM(SkSVGXmlSpace, 12, static_cast<SkSVGXmlSpace>)

template <>
bool SkSVGAttributeParser::parse(SkSVGPointsType* points) {
    size_t consumed = 0;
    SkSVGPointsType pts;
    bool ok = skia_rs_svg_dom_parse_points(CUR_BYTES, cb_push_pt, &pts, &consumed);
    fCurPos += consumed;
    if (ok) { *points = std::move(pts); }
    return ok;
}
template <>
bool SkSVGAttributeParser::parse(SkSVGDashArray* dashArray) {
    size_t consumed = 0;
    uint8_t kind = 0;
    std::vector<SkSVGLength> dashes;
    bool ok = skia_rs_svg_dom_parse_dash_array(CUR_BYTES, &kind, cb_push_len, &dashes, &consumed);
    fCurPos += consumed;
    if (ok) {
        auto t = static_cast<SkSVGDashArray::Type>(kind);
        *dashArray = (t == SkSVGDashArray::Type::kDashArray) ? SkSVGDashArray(std::move(dashes))
                                                             : SkSVGDashArray(t);
    }
    return ok;
}
template <>
bool SkSVGAttributeParser::parse(SkSVGFontFamily* family) {
    size_t consumed = 0;
    uint8_t kind = 0;
    SkString name;
    bool ok = skia_rs_svg_dom_parse_font_family(CUR_BYTES, &kind, cb_set_str, &name, &consumed);
    fCurPos += consumed;
    if (ok) {
        *family = (static_cast<SkSVGFontFamily::Type>(kind) == SkSVGFontFamily::Type::kInherit)
                          ? SkSVGFontFamily()
                          : SkSVGFontFamily(name.c_str());
    }
    return ok;
}
template <>
bool SkSVGAttributeParser::parse(SkSVGFontSize* size) {
    size_t consumed = 0;
    uint8_t kind = 0;
    SkiaRsSvgLength len{};
    bool ok = skia_rs_svg_dom_parse_font_size(CUR_BYTES, &kind, &len, &consumed);
    fCurPos += consumed;
    if (ok) {
        *size = (static_cast<SkSVGFontSize::Type>(kind) == SkSVGFontSize::Type::kInherit)
                        ? SkSVGFontSize()
                        : SkSVGFontSize(from_rs_len(len));
    }
    return ok;
}
bool SkSVGAttributeParser::parsePreserveAspectRatio(SkSVGPreserveAspectRatio* par) {
    size_t consumed = 0;
    SkiaRsSvgPreserveAspectRatio rs = to_rs_par(*par);
    bool ok = skia_rs_svg_dom_parse_preserve_aspect_ratio(CUR_BYTES, &rs, &consumed);
    fCurPos += consumed;
    if (ok) { *par = from_rs_par(rs); }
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
    bool ok = skia_rs_svg_dom_parse_length_list(CUR_BYTES, cb_push_len, lengths, &consumed);
    fCurPos += consumed;
    return ok;
}
template <>
bool SkSVGAttributeParser::parse(std::vector<SkSVGNumberType>* numbers) {
    SkASSERT(numbers->empty());
    size_t consumed = 0;
    bool ok = skia_rs_svg_dom_parse_number_list(CUR_BYTES, cb_push_f32, numbers, &consumed);
    fCurPos += consumed;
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

#undef CUR_BYTES
#undef DEF_TOK_BOOL
#undef DEF_PARSE_I32
#undef DEF_PARSE_U32
#undef DEF_PARSE_MAT
#undef DEF_TPL_ENUM

// ============================================================================
// 3-6. SkSVGNode, SkSVGTransformableNode, SkSVGContainer, SkSVGShape
// ============================================================================

SkSVGNode::SkSVGNode(SkSVGTag t) : fTag(t) {
    fPresentationAttributes.fStopColor.set(SkSVGColor(SK_ColorBLACK));
    fPresentationAttributes.fStopOpacity.set(SkSVGNumberType(1.0f));
    fPresentationAttributes.fFloodColor.set(SkSVGColor(SK_ColorBLACK));
    fPresentationAttributes.fFloodOpacity.set(SkSVGNumberType(1.0f));
    fPresentationAttributes.fLightingColor.set(SkSVGColor(SK_ColorWHITE));
}
SkSVGNode::~SkSVGNode() = default;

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
    if (!this->onPrepareToRender(&localContext)) { return SkPath(); }
    SkPath path = this->onAsPath(localContext);
    if (const auto* clipPath = localContext.clipPath()) {
        if (auto res = Op(path, *clipPath, kIntersect_SkPathOp)) { path = *res; }
    }
    return path;
}
SkRect SkSVGNode::objectBoundingBox(const SkSVGRenderContext& ctx) const {
    return this->onObjectBoundingBox(ctx);
}
bool SkSVGNode::onPrepareToRender(SkSVGRenderContext* ctx) const {
    ctx->applyPresentationAttributes(fPresentationAttributes,
                                     this->hasChildren() ? 0 : SkSVGRenderContext::kLeaf);
    const auto vis = ctx->presentationContext().fInherited.fVisibility->type();
    const auto disp = fPresentationAttributes.fDisplay;
    return skia_rs_svg_dom_should_render_node(static_cast<uint8_t>(vis), disp.isValue(),
                                              disp.isValue() ? static_cast<uint8_t>(*disp) : 0);
}
void SkSVGNode::setAttribute(SkSVGAttribute attr, const SkSVGValue& v) {
    this->onSetAttribute(attr, v);
}
bool SkSVGNode::parseAndSetAttribute(const char* n, const char* v) {
#define PA(svgName, attrName)                                                                   \
    this->set##attrName(                                                                        \
            SkSVGAttributeParser::parseProperty<decltype(fPresentationAttributes.f##attrName)>( \
                    svgName, n, v))
    return PA("clip-path", ClipPath) || PA("clip-rule", ClipRule) || PA("color", Color) ||
           PA("color-interpolation", ColorInterpolation) ||
           PA("color-interpolation-filters", ColorInterpolationFilters) ||
           PA("display", Display) || PA("fill", Fill) || PA("fill-opacity", FillOpacity) ||
           PA("fill-rule", FillRule) || PA("filter", Filter) || PA("flood-color", FloodColor) ||
           PA("flood-opacity", FloodOpacity) || PA("font-family", FontFamily) ||
           PA("font-size", FontSize) || PA("font-style", FontStyle) ||
           PA("font-weight", FontWeight) || PA("lighting-color", LightingColor) ||
           PA("mask", Mask) || PA("opacity", Opacity) || PA("stop-color", StopColor) ||
           PA("stop-opacity", StopOpacity) || PA("stroke", Stroke) ||
           PA("stroke-dasharray", StrokeDashArray) || PA("stroke-dashoffset", StrokeDashOffset) ||
           PA("stroke-linecap", StrokeLineCap) || PA("stroke-linejoin", StrokeLineJoin) ||
           PA("stroke-miterlimit", StrokeMiterLimit) || PA("stroke-opacity", StrokeOpacity) ||
           PA("stroke-width", StrokeWidth) || PA("text-anchor", TextAnchor) ||
           PA("visibility", Visibility);
#undef PA
}
SkMatrix SkSVGNode::ComputeViewboxMatrix(const SkRect& vb, const SkRect& vp,
                                         SkSVGPreserveAspectRatio par) {
    return from_rs_mat(skia_rs_svg_dom_compute_viewbox_matrix(
            to_rs_rect(vb), to_rs_rect(vp), to_rs_par(par)));
}

SkSVGTransformableNode::SkSVGTransformableNode(SkSVGTag tag) : INHERITED(tag), fTransform(SkMatrix::I()) {}
bool SkSVGTransformableNode::onPrepareToRender(SkSVGRenderContext* ctx) const {
    if (!fTransform.isIdentity()) {
        ctx->saveOnce();
        ctx->canvas()->concat(fTransform);
    }
    return this->INHERITED::onPrepareToRender(ctx);
}
void SkSVGTransformableNode::onSetAttribute(SkSVGAttribute attr, const SkSVGValue& v) {
    if (attr == SkSVGAttribute::kTransform) {
        if (const auto* t = v.as<SkSVGTransformValue>()) { this->setTransform(*t); }
    } else {
        this->INHERITED::onSetAttribute(attr, v);
    }
}
SkPath SkSVGTransformableNode::mapToParent(const SkPath& path) const { return path.makeTransform(fTransform); }
SkRect SkSVGTransformableNode::mapToParent(const SkRect& rect) const { return fTransform.mapRect(rect); }
SkRect SkSVGTransformableNode::onTransformableObjectBoundingBox(const SkSVGRenderContext&) const {
    return SkRect::MakeEmpty();
}
SkRect SkSVGTransformableNode::onObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    SkRect obb = this->onTransformableObjectBoundingBox(ctx);
    return (ctx.currentOBBScope().fNode != this && !fTransform.isIdentity()) ? this->mapToParent(obb) : obb;
}

SkSVGContainer::SkSVGContainer(SkSVGTag t) : INHERITED(t) {}
void SkSVGContainer::appendChild(sk_sp<SkSVGNode> node) { SkASSERT(node); fChildren.push_back(std::move(node)); }
bool SkSVGContainer::hasChildren() const { return !fChildren.empty(); }
void SkSVGContainer::onRender(const SkSVGRenderContext& ctx) const {
    for (int i = 0; i < fChildren.size(); ++i) { fChildren[i]->render(ctx); }
}
SkPath SkSVGContainer::onAsPath(const SkSVGRenderContext& ctx) const {
    SkPath path;
    for (int i = 0; i < fChildren.size(); ++i) {
        if (auto res = Op(path, fChildren[i]->asPath(ctx), kUnion_SkPathOp)) { path = *res; }
    }
    return this->mapToParent(path);
}
SkRect SkSVGContainer::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    SkRect bounds = SkRect::MakeEmpty();
    for (int i = 0; i < fChildren.size(); ++i) { bounds.join(fChildren[i]->objectBoundingBox(ctx)); }
    return bounds;
}

SkSVGShape::SkSVGShape(SkSVGTag t) : INHERITED(t) {}
void SkSVGShape::onRender(const SkSVGRenderContext& ctx) const {
    const auto ft = ctx.presentationContext().fInherited.fFillRule->asFillType();
    if (const auto fp = ctx.fillPaint())   { this->onDraw(ctx.canvas(), ctx.lengthContext(), *fp, ft); }
    if (const auto sp = ctx.strokePaint()) { this->onDraw(ctx.canvas(), ctx.lengthContext(), *sp, ft); }
}
void SkSVGShape::appendChild(sk_sp<SkSVGNode>) { SkDEBUGF("cannot append child nodes to an SVG shape.\n"); }

// ============================================================================
// 7-13. Shapes & ClipPath
// ============================================================================

std::tuple<float, float> ResolveOptionalRadii(const std::optional<SkSVGLength>& rx,
                                              const std::optional<SkSVGLength>& ry,
                                              const SkSVGLengthContext& lctx) {
    auto r = skia_rs_svg_dom_resolve_optional_radii(
            to_opt_len(rx), to_opt_len(ry), to_rs_size(lctx.viewPort()), lctx_dpi(lctx));
    return {r.x, r.y};
}

SkSVGRect::SkSVGRect() : INHERITED(SkSVGTag::kRect) {}
bool SkSVGRect::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setX, SkSVGLength, "x") || SVG_PARSE(setY, SkSVGLength, "y") ||
           SVG_PARSE(setWidth, SkSVGLength, "width") || SVG_PARSE(setHeight, SkSVGLength, "height") ||
           SVG_PARSE(setRx, SkSVGLength, "rx") || SVG_PARSE(setRy, SkSVGLength, "ry");
}
SkRRect SkSVGRect::resolve(const SkSVGLengthContext& lctx) const {
    auto r = skia_rs_svg_dom_resolve_svg_rect(
            to_rs_len(fX), to_rs_len(fY), to_rs_len(fWidth), to_rs_len(fHeight),
            to_opt_len(fRx), to_opt_len(fRy), to_rs_size(lctx.viewPort()), lctx_dpi(lctx));
    return SkRRect::MakeRectXY(from_rs_rect(r.rect), r.rx, r.ry);
}
void SkSVGRect::onDraw(SkCanvas* c, const SkSVGLengthContext& lctx, const SkPaint& p, SkPathFillType) const {
    c->drawRRect(this->resolve(lctx), p);
}
SkPath SkSVGRect::onAsPath(const SkSVGRenderContext& ctx) const {
    return this->mapToParent(SkPath::RRect(this->resolve(ctx.lengthContext())));
}
SkRect SkSVGRect::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    return ctx.lengthContext().resolveRect(fX, fY, fWidth, fHeight);
}

SkSVGCircle::SkSVGCircle() : INHERITED(SkSVGTag::kCircle) {}
bool SkSVGCircle::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setCx, SkSVGLength, "cx") || SVG_PARSE(setCy, SkSVGLength, "cy") ||
           SVG_PARSE(setR, SkSVGLength, "r");
}
std::tuple<SkPoint, SkScalar> SkSVGCircle::resolve(const SkSVGLengthContext& lctx) const {
    auto c = skia_rs_svg_dom_resolve_circle(
            to_rs_len(fCx), to_rs_len(fCy), to_rs_len(fR), to_rs_size(lctx.viewPort()), lctx_dpi(lctx));
    return {SkPoint::Make(c.cx, c.cy), c.r};
}
void SkSVGCircle::onDraw(SkCanvas* c, const SkSVGLengthContext& lctx, const SkPaint& p, SkPathFillType) const {
    auto [pos, r] = this->resolve(lctx);
    if (r > 0) { c->drawCircle(pos.x(), pos.y(), r, p); }
}
SkPath SkSVGCircle::onAsPath(const SkSVGRenderContext& ctx) const {
    auto [pos, r] = this->resolve(ctx.lengthContext());
    return this->mapToParent(SkPath::Circle(pos.x(), pos.y(), r));
}
SkRect SkSVGCircle::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    auto [pos, r] = this->resolve(ctx.lengthContext());
    return SkRect::MakeXYWH(pos.fX - r, pos.fY - r, 2 * r, 2 * r);
}

SkSVGEllipse::SkSVGEllipse() : INHERITED(SkSVGTag::kEllipse) {}
bool SkSVGEllipse::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setCx, SkSVGLength, "cx") || SVG_PARSE(setCy, SkSVGLength, "cy") ||
           SVG_PARSE(setRx, SkSVGLength, "rx") || SVG_PARSE(setRy, SkSVGLength, "ry");
}
SkRect SkSVGEllipse::resolve(const SkSVGLengthContext& lctx) const {
    return from_rs_rect(skia_rs_svg_dom_resolve_ellipse(
            to_rs_len(fCx), to_rs_len(fCy), to_opt_len(fRx), to_opt_len(fRy),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx)));
}
void SkSVGEllipse::onDraw(SkCanvas* c, const SkSVGLengthContext& lctx, const SkPaint& p, SkPathFillType) const {
    c->drawOval(this->resolve(lctx), p);
}
SkPath SkSVGEllipse::onAsPath(const SkSVGRenderContext& ctx) const {
    return this->mapToParent(SkPath::Oval(this->resolve(ctx.lengthContext())));
}

SkSVGLine::SkSVGLine() : INHERITED(SkSVGTag::kLine) {}
bool SkSVGLine::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setX1, SkSVGLength, "x1") || SVG_PARSE(setY1, SkSVGLength, "y1") ||
           SVG_PARSE(setX2, SkSVGLength, "x2") || SVG_PARSE(setY2, SkSVGLength, "y2");
}
std::tuple<SkPoint, SkPoint> SkSVGLine::resolve(const SkSVGLengthContext& lctx) const {
    auto l = skia_rs_svg_dom_resolve_line(
            to_rs_len(fX1), to_rs_len(fY1), to_rs_len(fX2), to_rs_len(fY2),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx));
    return {SkPoint::Make(l.p0.x, l.p0.y), SkPoint::Make(l.p1.x, l.p1.y)};
}
void SkSVGLine::onDraw(SkCanvas* c, const SkSVGLengthContext& lctx, const SkPaint& p, SkPathFillType) const {
    auto [p0, p1] = this->resolve(lctx);
    c->drawLine(p0, p1, p);
}
SkPath SkSVGLine::onAsPath(const SkSVGRenderContext& ctx) const {
    auto [p0, p1] = this->resolve(ctx.lengthContext());
    return this->mapToParent(SkPath::Line(p0, p1));
}

SkSVGPath::SkSVGPath() : INHERITED(SkSVGTag::kPath) {}
bool SkSVGPath::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || SVG_PARSE(setPath, SkPath, "d");
}
void SkSVGPath::onDraw(SkCanvas* c, const SkSVGLengthContext&, const SkPaint& p, SkPathFillType ft) const {
    SkPath path = fPath;
    path.setFillType(ft);
    c->drawPath(path, p);
}
SkPath SkSVGPath::onAsPath(const SkSVGRenderContext& ctx) const {
    SkPath path = fPath;
    path.setFillType(ctx.presentationContext().fInherited.fClipRule->asFillType());
    return this->mapToParent(path);
}
SkRect SkSVGPath::onTransformableObjectBoundingBox(const SkSVGRenderContext&) const {
    return fPath.computeTightBounds();
}

SkSVGPoly::SkSVGPoly(SkSVGTag t) : INHERITED(t) {}
bool SkSVGPoly::parseAndSetAttribute(const char* n, const char* v) {
    if (INHERITED::parseAndSetAttribute(n, v)) { return true; }
    if (SVG_PARSE(setPoints, SkSVGPointsType, "points")) {
        fPath = SkPath::Polygon(fPoints, this->tag() == SkSVGTag::kPolygon);
    }
    return false;
}
void SkSVGPoly::onDraw(SkCanvas* c, const SkSVGLengthContext&, const SkPaint& p, SkPathFillType ft) const {
    fPath.setFillType(ft);
    c->drawPath(fPath, p);
}
SkPath SkSVGPoly::onAsPath(const SkSVGRenderContext& ctx) const {
    SkPath path = fPath;
    path.setFillType(ctx.presentationContext().fInherited.fClipRule->asFillType());
    return this->mapToParent(path);
}
SkRect SkSVGPoly::onTransformableObjectBoundingBox(const SkSVGRenderContext&) const {
    return fPath.getBounds();
}

SkSVGClipPath::SkSVGClipPath() : INHERITED(SkSVGTag::kClipPath) {}
bool SkSVGClipPath::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setClipPathUnits, SkSVGObjectBoundingBoxUnits, "clipPathUnits");
}
SkPath SkSVGClipPath::resolveClip(const SkSVGRenderContext& ctx) const {
    return this->asPath(ctx).makeTransform(from_rs_mat(skia_rs_svg_dom_resolve_clip_matrix(
            to_rs_obbt(ctx.transformForCurrentOBB(fClipPathUnits)))));
}

// ============================================================================
// 14-22. Paint Servers, Mask, Pattern, Image, Use, SVG
// ============================================================================

SkSVGStop::SkSVGStop() : INHERITED(SkSVGTag::kStop) {}
bool SkSVGStop::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || SVG_PARSE(setOffset, SkSVGLength, "offset");
}

bool SkSVGGradient::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setGradientTransform, SkSVGTransformType, "gradientTransform") ||
           SVG_PARSE(setHref, SkSVGIRI, "xlink:href") ||
           SVG_PARSE(setSpreadMethod, SkSVGSpreadMethod, "spreadMethod") ||
           SVG_PARSE(setGradientUnits, SkSVGObjectBoundingBoxUnits, "gradientUnits");
}
void SkSVGGradient::collectColorStops(const SkSVGRenderContext& ctx, StopPositionArray* pos,
                                      StopColorArray* colors) const {
    this->forEachChild<SkSVGStop>([&](const SkSVGStop* stop) {
        colors->push_back(this->resolveStopColor(ctx, *stop));
        pos->push_back(skia_rs_svg_dom_resolve_stop_offset(to_rs_len(stop->getOffset())));
    });
    SkASSERT(colors->size() == pos->size());
    if (pos->empty() && !fHref.iri().isEmpty()) {
        const auto ref = ctx.findNodeById(fHref);
        if (ref && (ref->tag() == SkSVGTag::kLinearGradient || ref->tag() == SkSVGTag::kRadialGradient)) {
            static_cast<const SkSVGGradient*>(ref.get())->collectColorStops(ctx, pos, colors);
        }
    }
}
SkColor4f SkSVGGradient::resolveStopColor(const SkSVGRenderContext& ctx, const SkSVGStop& stop) const {
    const auto& sc = stop.getStopColor();
    const auto& so = stop.getStopOpacity();
    if (!sc.isValue() || !so.isValue()) {
        SkDEBUGF("unhandled: stop-color or stop-opacity has no value\n");
        return SkColors::kBlack;
    }
    float rgba[4] = {};
    skia_rs_svg_dom_resolve_stop_color4f(ctx.resolveSvgColor(*sc), *so, rgba);
    return {rgba[0], rgba[1], rgba[2], rgba[3]};
}
bool SkSVGGradient::onAsPaint(const SkSVGRenderContext& ctx, SkPaint* paint) const {
    StopColorArray colors;
    StopPositionArray pos;
    this->collectColorStops(ctx, &pos, &colors);
    static_assert(static_cast<SkTileMode>(SkSVGSpreadMethod::Type::kPad) == SkTileMode::kClamp);
    static_assert(static_cast<SkTileMode>(SkSVGSpreadMethod::Type::kRepeat) == SkTileMode::kRepeat);
    static_assert(static_cast<SkTileMode>(SkSVGSpreadMethod::Type::kReflect) == SkTileMode::kMirror);
    const SkMatrix localMatrix = from_rs_mat(skia_rs_svg_dom_resolve_gradient_local_matrix(
            to_rs_obbt(ctx.transformForCurrentOBB(fGradientUnits)), to_rs_mat(fGradientTransform)));
    paint->setShader(this->onMakeShader(ctx, colors.begin(), pos.begin(), colors.size(),
                                        static_cast<SkTileMode>(fSpreadMethod.type()), localMatrix));
    return true;
}

SkSVGLinearGradient::SkSVGLinearGradient() : INHERITED(SkSVGTag::kLinearGradient) {}
bool SkSVGLinearGradient::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setX1, SkSVGLength, "x1") || SVG_PARSE(setY1, SkSVGLength, "y1") ||
           SVG_PARSE(setX2, SkSVGLength, "x2") || SVG_PARSE(setY2, SkSVGLength, "y2");
}
sk_sp<SkShader> SkSVGLinearGradient::onMakeShader(const SkSVGRenderContext& ctx,
                                                  const SkColor4f* colors, const SkScalar* pos,
                                                  int count, SkTileMode tm,
                                                  const SkMatrix& localMatrix) const {
    const auto& lctx = ctx.lengthContext();
    auto r = skia_rs_svg_dom_resolve_linear_gradient(
            to_rs_len(fX1), to_rs_len(fY1), to_rs_len(fX2), to_rs_len(fY2),
            static_cast<uint8_t>(this->getGradientUnits().type()),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx));
    const SkPoint pts[2] = {{r.p0.x, r.p0.y}, {r.p1.x, r.p1.y}};
    SkSpan<const float> positions = pos ? SkSpan<const float>{pos, static_cast<size_t>(count)}
                                        : SkSpan<const float>{};
    return SkShaders::LinearGradient(
            pts, {{{colors, static_cast<size_t>(count)}, positions, tm, nullptr}, {}}, &localMatrix);
}

SkSVGRadialGradient::SkSVGRadialGradient() : INHERITED(SkSVGTag::kRadialGradient) {}
bool SkSVGRadialGradient::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setCx, SkSVGLength, "cx") || SVG_PARSE(setCy, SkSVGLength, "cy") ||
           SVG_PARSE(setR, SkSVGLength, "r") || SVG_PARSE(setFx, SkSVGLength, "fx") ||
           SVG_PARSE(setFy, SkSVGLength, "fy");
}
sk_sp<SkShader> SkSVGRadialGradient::onMakeShader(const SkSVGRenderContext& ctx,
                                                  const SkColor4f* colors, const SkScalar* pos,
                                                  int count, SkTileMode tm,
                                                  const SkMatrix& m) const {
    const auto& lctx = ctx.lengthContext();
    auto r = skia_rs_svg_dom_resolve_radial_gradient(
            to_rs_len(fCx), to_rs_len(fCy), to_rs_len(fR), to_opt_len(fFx), to_opt_len(fFy),
            static_cast<uint8_t>(this->getGradientUnits().type()),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx));
    if (r.use_solid) {
        return SkShaders::Color(count > 0 ? colors[count - 1] : SkColors::kBlack, nullptr);
    }
    SkSpan<const float> positions = pos ? SkSpan<const float>{pos, static_cast<size_t>(count)}
                                        : SkSpan<const float>{};
    SkGradient grad = {{{colors, static_cast<size_t>(count)}, positions, tm, nullptr}, {}};
    const SkPoint c = {r.center.x, r.center.y}, f = {r.focal.x, r.focal.y};
    return !r.use_conical ? SkShaders::RadialGradient(c, r.radius, grad, &m)
                          : SkShaders::TwoPointConicalGradient(f, 0, c, r.radius, grad, &m);
}

bool SkSVGMask::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setX, SkSVGLength, "x") || SVG_PARSE(setY, SkSVGLength, "y") ||
           SVG_PARSE(setWidth, SkSVGLength, "width") || SVG_PARSE(setHeight, SkSVGLength, "height") ||
           SVG_PARSE(setMaskUnits, SkSVGObjectBoundingBoxUnits, "maskUnits") ||
           SVG_PARSE(setMaskContentUnits, SkSVGObjectBoundingBoxUnits, "maskContentUnits");
}
SkRect SkSVGMask::bounds(const SkSVGRenderContext& ctx) const {
    return ctx.resolveOBBRect(fX, fY, fWidth, fHeight, fMaskUnits);
}
void SkSVGMask::renderMask(const SkSVGRenderContext& ctx) const {
    SkSVGRenderContext lctx(ctx);
    this->onPrepareToRender(&lctx);
    auto ci_filter = skia_rs_svg_dom_mask_needs_srgb_to_linear(
                             static_cast<uint8_t>(*lctx.presentationContext().fInherited.fColorInterpolation))
                             ? SkColorFilters::SRGBToLinearGamma()
                             : nullptr;
    SkPaint mask_filter;
    mask_filter.setColorFilter(SkColorFilters::Compose(SkLumaColorFilter::Make(), std::move(ci_filter)));
    lctx.canvas()->saveLayer(nullptr, &mask_filter);
    const auto obbt = ctx.transformForCurrentOBB(fMaskContentUnits);
    lctx.canvas()->translate(obbt.offset.x, obbt.offset.y);
    lctx.canvas()->scale(obbt.scale.x, obbt.scale.y);
    for (const auto& child : fChildren) { child->render(lctx); }
}

SkSVGPattern::SkSVGPattern() : INHERITED(SkSVGTag::kPattern) {}
bool SkSVGPattern::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setX, SkSVGLength, "x") || SVG_PARSE(setY, SkSVGLength, "y") ||
           SVG_PARSE(setWidth, SkSVGLength, "width") || SVG_PARSE(setHeight, SkSVGLength, "height") ||
           SVG_PARSE(setPatternTransform, SkSVGTransformType, "patternTransform") ||
           SVG_PARSE(setHref, SkSVGIRI, "xlink:href");
}
const SkSVGPattern* SkSVGPattern::hrefTarget(const SkSVGRenderContext& ctx) const {
    if (fHref.iri().isEmpty()) { return nullptr; }
    const auto href = ctx.findNodeById(fHref);
    return (href && href->tag() == SkSVGTag::kPattern)
                   ? static_cast<const SkSVGPattern*>(href.get())
                   : nullptr;
}
const SkSVGPattern* SkSVGPattern::resolveHref(const SkSVGRenderContext& ctx,
                                              PatternAttributes* attrs) const {
    auto inh = [](const auto& src, auto& dst) -> int {
        if (!dst.has_value()) { dst = src; return 1; }
        return 0;
    };
    const SkSVGPattern *cur = this, *content = this;
    do {
        const bool did = inh(cur->fX, attrs->fX) | inh(cur->fY, attrs->fY) |
                         inh(cur->fWidth, attrs->fWidth) | inh(cur->fHeight, attrs->fHeight) |
                         inh(cur->fPatternTransform, attrs->fPatternTransform);
        if (!content->hasChildren()) { content = cur; }
        if (content->hasChildren() && !did) { break; }
        cur = cur->hrefTarget(ctx);
    } while (cur);
    return content;
}
bool SkSVGPattern::onAsPaint(const SkSVGRenderContext& ctx, SkPaint* paint) const {
    PatternAttributes attrs;
    const auto* contentNode = this->resolveHref(ctx, &attrs);
    const auto& lctx = ctx.lengthContext();
    const SkRect tile = from_rs_rect(skia_rs_svg_dom_resolve_pattern_tile(
            to_opt_len(attrs.fX), to_opt_len(attrs.fY), to_opt_len(attrs.fWidth),
            to_opt_len(attrs.fHeight), to_rs_size(lctx.viewPort()), lctx_dpi(lctx)));
    if (tile.isEmpty()) { return false; }
    SkPictureRecorder recorder;
    SkSVGRenderContext recordingContext(ctx, recorder.beginRecording(tile));
    contentNode->SkSVGContainer::onRender(recordingContext);
    paint->setShader(recorder.finishRecordingAsPicture()->makeShader(
            SkTileMode::kRepeat, SkTileMode::kRepeat, SkFilterMode::kLinear,
            SkOptAddressOrNull(attrs.fPatternTransform), &tile));
    return true;
}

bool SkSVGImage::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setX, SkSVGLength, "x") || SVG_PARSE(setY, SkSVGLength, "y") ||
           SVG_PARSE(setWidth, SkSVGLength, "width") || SVG_PARSE(setHeight, SkSVGLength, "height") ||
           SVG_PARSE(setHref, SkSVGIRI, "xlink:href") ||
           SVG_PARSE(setPreserveAspectRatio, SkSVGPreserveAspectRatio, "preserveAspectRatio");
}
bool SkSVGImage::onPrepareToRender(SkSVGRenderContext* ctx) const {
    return skia_rs_svg_dom_image_should_prepare(!fHref.iri().isEmpty(), fWidth.value(), fHeight.value()) &&
           INHERITED::onPrepareToRender(ctx);
}
SkSVGImage::ImageInfo SkSVGImage::LoadImage(const sk_sp<skresources::ResourceProvider>& rp,
                                            const SkSVGIRI& iri, const SkRect& viewPort,
                                            SkSVGPreserveAspectRatio par) {
    SkASSERT(rp);
    sk_sp<skresources::ImageAsset> asset;
    if (iri.type() == SkSVGIRI::Type::kDataURI) {
        asset = rp->loadImageAsset("", iri.iri().c_str(), "");
    } else if (iri.type() == SkSVGIRI::Type::kNonlocal) {
        const auto path = SkOSPath::Dirname(iri.iri().c_str());
        const auto name = SkOSPath::Basename(iri.iri().c_str());
        asset = rp->loadImageAsset(path.c_str(), name.c_str(), name.c_str());
    } else {
        SkDEBUGF("error loading image: unhandled iri type %d\n", (int)iri.type());
        return {};
    }
    sk_sp<SkImage> image = asset ? asset->getFrameData(0).image : nullptr;
    if (!image) { return {}; }
    const SkRect dst = from_rs_rect(skia_rs_svg_dom_resolve_image_dst_rect(
            to_rs_rect(SkRect::Make(image->bounds())), to_rs_rect(viewPort), to_rs_par(par)));
    return {std::move(image), dst};
}
void SkSVGImage::onRender(const SkSVGRenderContext& ctx) const {
    const auto img = LoadImage(ctx.resourceProvider(), fHref,
                               ctx.lengthContext().resolveRect(fX, fY, fWidth, fHeight),
                               fPreserveAspectRatio);
    if (!img.fImage) { SkDEBUGF("can't render image: load image failed\n"); return; }
    ctx.canvas()->drawImageRect(img.fImage, img.fDst, SkSamplingOptions(SkFilterMode::kLinear));
}
SkPath SkSVGImage::onAsPath(const SkSVGRenderContext&) const { return {}; }
SkRect SkSVGImage::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    return ctx.lengthContext().resolveRect(fX, fY, fWidth, fHeight);
}

SkSVGUse::SkSVGUse() : INHERITED(SkSVGTag::kUse) {}
void SkSVGUse::appendChild(sk_sp<SkSVGNode>) { SkDEBUGF("cannot append child nodes to this element.\n"); }
bool SkSVGUse::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setX, SkSVGLength, "x") || SVG_PARSE(setY, SkSVGLength, "y") ||
           SVG_PARSE(setHref, SkSVGIRI, "xlink:href");
}
bool SkSVGUse::onPrepareToRender(SkSVGRenderContext* ctx) const {
    if (fHref.iri().isEmpty() || !INHERITED::onPrepareToRender(ctx)) { return false; }
    if (skia_rs_svg_dom_use_needs_translate(fX.value(), fY.value())) {
        ctx->saveOnce();
        ctx->canvas()->translate(fX.value(), fY.value());
    }
    return true;
}
void SkSVGUse::onRender(const SkSVGRenderContext& ctx) const {
    if (const auto ref = ctx.findNodeById(fHref)) { ref->render(ctx); }
}
SkPath SkSVGUse::onAsPath(const SkSVGRenderContext& ctx) const {
    const auto ref = ctx.findNodeById(fHref);
    return ref ? ref->asPath(ctx) : SkPath();
}
SkRect SkSVGUse::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    const auto ref = ctx.findNodeById(fHref);
    if (!ref) { return SkRect::MakeEmpty(); }
    const auto& lctx = ctx.lengthContext();
    return from_rs_rect(skia_rs_svg_dom_resolve_use_obb(
            to_rs_rect(ref->objectBoundingBox(ctx)), to_rs_len(fX), to_rs_len(fY),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx)));
}

void SkSVGSVG::renderNode(const SkSVGRenderContext& ctx, const SkSVGIRI& iri) const {
    SkSVGRenderContext localContext(ctx, this);
    auto node = localContext.findNodeById(iri);
    if (node && this->onPrepareToRender(&localContext)) {
        if (this == node.get()) { this->onRender(ctx); } else { node->render(localContext); }
    }
}
bool SkSVGSVG::onPrepareToRender(SkSVGRenderContext* ctx) const {
    const auto& lctx = ctx->lengthContext();
    auto r = skia_rs_svg_dom_resolve_svg_viewport(
            fType == Type::kInner, to_rs_len(fX), to_rs_len(fY), to_rs_len(fWidth),
            to_rs_len(fHeight), fViewBox.has_value(),
            fViewBox ? to_rs_rect(*fViewBox) : SkiaRsSvgRect{}, to_rs_par(fPreserveAspectRatio),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx));
    if (!r.should_render) { return false; }
    const SkMatrix m = from_rs_mat(r.content_matrix);
    const SkSize vp = from_rs_size(r.new_viewport);
    if (!m.isIdentity()) { ctx->saveOnce(); ctx->canvas()->concat(m); }
    if (vp != lctx.viewPort()) { ctx->writableLengthContext()->setViewPort(vp); }
    return this->INHERITED::onPrepareToRender(ctx);
}
void SkSVGSVG::onSetAttribute(SkSVGAttribute attr, const SkSVGValue& v) {
    switch (attr) {
        case SkSVGAttribute::kX:
            if (const auto* x = v.as<SkSVGLengthValue>()) { this->setX(SkSVGLength(*x)); } break;
        case SkSVGAttribute::kY:
            if (const auto* y = v.as<SkSVGLengthValue>()) { this->setY(SkSVGLength(*y)); } break;
        case SkSVGAttribute::kWidth:
            if (const auto* w = v.as<SkSVGLengthValue>()) { this->setWidth(SkSVGLength(*w)); } break;
        case SkSVGAttribute::kHeight:
            if (const auto* h = v.as<SkSVGLengthValue>()) { this->setHeight(SkSVGLength(*h)); } break;
        case SkSVGAttribute::kViewBox:
            if (const auto* vb = v.as<SkSVGViewBoxValue>()) { this->setViewBox(SkSVGViewBoxType(*vb)); } break;
        case SkSVGAttribute::kPreserveAspectRatio:
            if (const auto* p = v.as<SkSVGPreserveAspectRatioValue>()) {
                this->setPreserveAspectRatio(SkSVGPreserveAspectRatio(*p));
            }
            break;
        default: this->INHERITED::onSetAttribute(attr, v);
    }
}
SkSize SkSVGSVG::intrinsicSize(const SkSVGLengthContext& lctx) const {
    return from_rs_size(skia_rs_svg_dom_resolve_svg_intrinsic_size(
            to_rs_len(fWidth), to_rs_len(fHeight), to_rs_size(lctx.viewPort()), lctx_dpi(lctx)));
}

// ============================================================================
// 23. SkSVGRenderContext.cpp
// ============================================================================

SkScalar SkSVGLengthContext::resolve(const SkSVGLength& l, LengthType t) const {
    return skia_rs_svg_dom_resolve_length(to_rs_size(fViewport), fDPI, to_rs_len(l), static_cast<uint8_t>(t));
}
SkRect SkSVGLengthContext::resolveRect(const SkSVGLength& x, const SkSVGLength& y,
                                       const SkSVGLength& w, const SkSVGLength& h) const {
    return from_rs_rect(skia_rs_svg_dom_resolve_rect(
            to_rs_size(fViewport), fDPI, to_rs_len(x), to_rs_len(y), to_rs_len(w), to_rs_len(h)));
}

namespace {
SkPaint::Cap to_sk_cap(SkSVGLineCap cap) {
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
        default: SkASSERT(false); return SkPaint::kMiter_Join;
    }
}
sk_sp<SkPathEffect> dash_effect(const SkSVGPresentationAttributes& props,
                                const SkSVGLengthContext& lctx) {
    if (props.fStrokeDashArray->type() != SkSVGDashArray::Type::kDashArray) { return nullptr; }
    const auto& da = props.fStrokeDashArray->dashArray();
    STArray<64, SkiaRsSvgLength, true> rs;
    for (const auto& d : da) { rs.push_back(to_rs_len(d)); }
    STArray<128, SkScalar, true> intervals;
    float phase = 0;
    skia_rs_svg_dom_resolve_dash_effect(
            rs.data(), rs.size(), to_rs_len(*props.fStrokeDashOffset),
            to_rs_size(lctx.viewPort()), lctx_dpi(lctx), cb_push_scalar_arr, &intervals, &phase);
    SkASSERT((intervals.size() & 1) == 0);
    return SkDashPathEffect::Make(intervals, phase);
}
}  // namespace

SkSVGPresentationContext::SkSVGPresentationContext()
        : fInherited(SkSVGPresentationAttributes::MakeInitial()) {}

SkSVGRenderContext::SkSVGRenderContext(SkCanvas* canvas, const sk_sp<SkFontMgr>& fmgr,
                                       const sk_sp<skresources::ResourceProvider>& rp,
                                       const SkSVGIDMapper& mapper, const SkSVGLengthContext& lctx,
                                       const SkSVGPresentationContext& pctx, const OBBScope& obbs,
                                       const sk_sp<SkShapers::Factory>& fact)
        : fFontMgr(fmgr), fTextShapingFactory(fact), fResourceProvider(rp), fIDMapper(mapper)
        , fLengthContext(lctx), fPresentationContext(pctx), fCanvas(canvas)
        , fCanvasSaveCount(canvas->getSaveCount()), fOBBScope(obbs) {}

SkSVGRenderContext::SkSVGRenderContext(const SkSVGRenderContext& o)
        : SkSVGRenderContext(o.fCanvas, o.fFontMgr, o.fResourceProvider, o.fIDMapper,
                             *o.fLengthContext, *o.fPresentationContext, o.fOBBScope,
                             o.fTextShapingFactory) {}
SkSVGRenderContext::SkSVGRenderContext(const SkSVGRenderContext& o, SkCanvas* canvas)
        : SkSVGRenderContext(canvas, o.fFontMgr, o.fResourceProvider, o.fIDMapper,
                             *o.fLengthContext, *o.fPresentationContext, o.fOBBScope,
                             o.fTextShapingFactory) {}
SkSVGRenderContext::SkSVGRenderContext(const SkSVGRenderContext& o, const SkSVGNode* node)
        : SkSVGRenderContext(o.fCanvas, o.fFontMgr, o.fResourceProvider, o.fIDMapper,
                             *o.fLengthContext, *o.fPresentationContext, OBBScope{node, this},
                             o.fTextShapingFactory) {}
SkSVGRenderContext::~SkSVGRenderContext() { fCanvas->restoreToCount(fCanvasSaveCount); }

SkSVGRenderContext::BorrowedNode SkSVGRenderContext::findNodeById(const SkSVGIRI& iri) const {
    if (iri.type() != SkSVGIRI::Type::kLocal) {
        SkDEBUGF("non-local iri references not currently supported");
        return BorrowedNode(nullptr);
    }
    return BorrowedNode(fIDMapper.find(iri.iri()));
}

void SkSVGRenderContext::applyPresentationAttributes(const SkSVGPresentationAttributes& attrs,
                                                     uint32_t flags) {
#define APPLY_INH(A)                                                               \
    do {                                                                           \
        SkASSERT(fPresentationContext->fInherited.f##A.isValue());                 \
        if (attrs.f##A.isValue() && *attrs.f##A != *fPresentationContext->fInherited.f##A) \
            fPresentationContext.writable()->fInherited.f##A.set(*attrs.f##A);     \
    } while (false)
    APPLY_INH(Fill); APPLY_INH(FillOpacity); APPLY_INH(FillRule); APPLY_INH(FontFamily);
    APPLY_INH(FontSize); APPLY_INH(FontStyle); APPLY_INH(FontWeight); APPLY_INH(ClipRule);
    APPLY_INH(Stroke); APPLY_INH(StrokeDashOffset); APPLY_INH(StrokeDashArray);
    APPLY_INH(StrokeLineCap); APPLY_INH(StrokeLineJoin); APPLY_INH(StrokeMiterLimit);
    APPLY_INH(StrokeOpacity); APPLY_INH(StrokeWidth); APPLY_INH(TextAnchor);
    APPLY_INH(Visibility); APPLY_INH(Color); APPLY_INH(ColorInterpolation);
    APPLY_INH(ColorInterpolationFilters);
#undef APPLY_INH
    const bool hasFilter = attrs.fFilter.isValue();
    if (attrs.fOpacity.isValue())  { this->applyOpacity(*attrs.fOpacity, flags, hasFilter); }
    if (attrs.fClipPath.isValue()) { this->applyClip(*attrs.fClipPath); }
    if (attrs.fMask.isValue())     { this->applyMask(*attrs.fMask); }
    if (hasFilter)                 { this->applyFilter(*attrs.fFilter); }
}

void SkSVGRenderContext::applyOpacity(SkScalar opacity, uint32_t flags, bool hasFilter) {
    const auto& p = fPresentationContext->fInherited;
    float val = 1.0f;
    uint8_t act = skia_rs_svg_dom_decide_opacity_action(
            opacity, (flags & kLeaf) != 0, p.fFill->type() != SkSVGPaint::Type::kNone,
            p.fStroke->type() != SkSVGPaint::Type::kNone, hasFilter, &val);
    if (act == 1) {
        fDeferredPaintOpacity *= val;
    } else if (act == 2) {
        SkPaint op;
        op.setAlphaf(val);
        fCanvas->saveLayer(nullptr, &op);
    }
}
void SkSVGRenderContext::applyFilter(const SkSVGFuncIRI& filter) {
    if (filter.type() != SkSVGFuncIRI::Type::kIRI) { return; }
    const auto node = this->findNodeById(filter.iri());
    if (!node || node->tag() != SkSVGTag::kFilter) { return; }
    if (auto imgf = reinterpret_cast<const SkSVGFilter*>(node.get())->buildFilterDAG(*this)) {
        SkPaint fp;
        fp.setImageFilter(std::move(imgf));
        fCanvas->saveLayer(nullptr, &fp);
    }
}
void SkSVGRenderContext::saveOnce() {
    if (fCanvas->getSaveCount() == fCanvasSaveCount) { fCanvas->save(); }
    SkASSERT(fCanvas->getSaveCount() > fCanvasSaveCount);
}
void SkSVGRenderContext::applyClip(const SkSVGFuncIRI& clip) {
    if (clip.type() != SkSVGFuncIRI::Type::kIRI) { return; }
    const auto node = this->findNodeById(clip.iri());
    if (!node || node->tag() != SkSVGTag::kClipPath) { return; }
    const SkPath p = static_cast<const SkSVGClipPath*>(node.get())->resolveClip(*this);
    this->saveOnce();
    fCanvas->clipPath(p, true);
    fClipPath = p;
}
void SkSVGRenderContext::applyMask(const SkSVGFuncIRI& mask) {
    if (mask.type() != SkSVGFuncIRI::Type::kIRI) { return; }
    const auto node = this->findNodeById(mask.iri());
    if (!node || node->tag() != SkSVGTag::kMask) { return; }
    const auto* mn = static_cast<const SkSVGMask*>(node.get());
    const auto bounds = mn->bounds(*this);
    fCanvas->saveLayer(bounds, nullptr);
    mn->renderMask(*this);
    SkPaint mp;
    mp.setBlendMode(SkBlendMode::kSrcIn);
    fCanvas->saveLayer(bounds, &mp);
    fCanvas->clipRect(bounds, true);
}

std::optional<SkPaint> SkSVGRenderContext::commonPaint(const SkSVGPaint& sel, float opacity) const {
    if (sel.type() == SkSVGPaint::Type::kNone) { return std::nullopt; }
    SkPaint p;
    if (sel.type() == SkSVGPaint::Type::kColor) {
        p.setColor(this->resolveSvgColor(sel.color()));
    } else {
        SkASSERT(sel.type() == SkSVGPaint::Type::kIRI);
        SkSVGPresentationContext pctx;
        pctx.fNamedColors = fPresentationContext->fNamedColors;
        pctx.fInherited.fColor = fPresentationContext->fInherited.fColor;
        SkSVGRenderContext lctx(fCanvas, fFontMgr, fResourceProvider, fIDMapper,
                                *fLengthContext, pctx, fOBBScope, fTextShapingFactory);
        const auto node = this->findNodeById(sel.iri());
        if (!node || !node->asPaint(lctx, &p)) {
            p.setColor(this->resolveSvgColor(sel.color()));
        }
    }
    p.setAntiAlias(true);
    p.setAlphaf(skia_rs_svg_dom_resolve_paint_alpha(p.getAlphaf(), opacity, fDeferredPaintOpacity));
    return p;
}
std::optional<SkPaint> SkSVGRenderContext::fillPaint() const {
    const auto& props = fPresentationContext->fInherited;
    auto p = this->commonPaint(*props.fFill, *props.fFillOpacity);
    if (p) { p->setStyle(SkPaint::kFill_Style); }
    return p;
}
std::optional<SkPaint> SkSVGRenderContext::strokePaint() const {
    const auto& props = fPresentationContext->fInherited;
    auto p = this->commonPaint(*props.fStroke, *props.fStrokeOpacity);
    if (p) {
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
            if (SkSVGColorType* c = fPresentationContext->fNamedColors->find(ident)) { return *c; }
        }
    }
    switch (color.type()) {
        case SkSVGColor::Type::kColor:        return color.color();
        case SkSVGColor::Type::kCurrentColor: return *fPresentationContext->fInherited.fColor;
        case SkSVGColor::Type::kICCColor:     SkDEBUGF("ICC color unimplemented"); return SK_ColorBLACK;
    }
    SkUNREACHABLE;
}
SkSVGRenderContext::OBBTransform SkSVGRenderContext::transformForCurrentOBB(
        SkSVGObjectBoundingBoxUnits u) const {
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
    return from_rs_rect(skia_rs_svg_dom_resolve_obb_rect(
            to_rs_size(fLengthContext->viewPort()), lctx_dpi(*fLengthContext),
            to_rs_len(x), to_rs_len(y), to_rs_len(w), to_rs_len(h),
            static_cast<uint8_t>(obbu.type()), to_rs_obbt(this->transformForCurrentOBB(obbu))));
}

// ============================================================================
// 24. SkSVGDOM.cpp
// ============================================================================

namespace {

constexpr SkSVGAttribute kLegacyAttrs[] = {
    SkSVGAttribute::kCx, SkSVGAttribute::kCy, SkSVGAttribute::kFilterUnits,
    SkSVGAttribute::kFx, SkSVGAttribute::kFy, SkSVGAttribute::kHeight,
    SkSVGAttribute::kPreserveAspectRatio, SkSVGAttribute::kR, SkSVGAttribute::kRx,
    SkSVGAttribute::kRy, SkSVGAttribute::kUnknown, SkSVGAttribute::kText,
    SkSVGAttribute::kTransform, SkSVGAttribute::kViewBox, SkSVGAttribute::kWidth,
    SkSVGAttribute::kX, SkSVGAttribute::kX1, SkSVGAttribute::kX2, SkSVGAttribute::kHref,
    SkSVGAttribute::kY, SkSVGAttribute::kY1, SkSVGAttribute::kY2,
};

bool set_string_attribute(const sk_sp<SkSVGNode>& node, const char* name, const char* value);

void cb_apply_style_pair(void* ctx, const uint8_t* name, size_t nlen,
                         const uint8_t* val, size_t vlen) {
    SkString k(reinterpret_cast<const char*>(name), nlen);
    SkString v(reinterpret_cast<const char*>(val), vlen);
    set_string_attribute(*static_cast<const sk_sp<SkSVGNode>*>(ctx), k.c_str(), v.c_str());
}

bool set_string_attribute(const sk_sp<SkSVGNode>& node, const char* name, const char* value) {
    if (node->parseAndSetAttribute(name, value)) { return true; }
    uint8_t attr_id = 0, kind = 0;
    if (!skia_rs_svg_dom_lookup_legacy_attr(u8_ptr(name), strlen(name), &attr_id, &kind)) {
        return false;
    }
    const SkSVGAttribute attr = (attr_id < std::size(kLegacyAttrs)) ? kLegacyAttrs[attr_id]
                                                                    : SkSVGAttribute::kUnknown;
    switch (kind) {
        case 0: if (auto r = SkSVGAttributeParser::parse<SkSVGLength>(value)) {
                    node->setAttribute(attr, SkSVGLengthValue(*r)); return true; } return false;
        case 1: if (auto r = SkSVGAttributeParser::parse<SkSVGObjectBoundingBoxUnits>(value)) {
                    node->setAttribute(attr, SkSVGObjectBoundingBoxUnitsValue(*r)); return true; } return false;
        case 2: { SkSVGPreserveAspectRatio p; SkSVGAttributeParser parser(value);
                  if (!parser.parsePreserveAspectRatio(&p)) { return false; }
                  node->setAttribute(attr, SkSVGPreserveAspectRatioValue(p)); return true; }
        case 3: skia_rs_svg_dom_parse_style(u8_ptr(value), strlen(value), cb_apply_style_pair,
                                            const_cast<sk_sp<SkSVGNode>*>(&node)); return true;
        case 4: node->setAttribute(attr, SkSVGStringValue(SkSVGStringType(value, strlen(value)))); return true;
        case 5: if (auto r = SkSVGAttributeParser::parse<SkSVGTransformType>(value)) {
                    node->setAttribute(attr, SkSVGTransformValue(*r)); return true; } return false;
        case 6: { SkSVGViewBoxType vb; SkSVGAttributeParser parser(value);
                  if (!parser.parseViewBox(&vb)) { return false; }
                  node->setAttribute(attr, SkSVGViewBoxValue(vb)); return true; }
        case 7: if (auto r = SkSVGAttributeParser::parse<SkSVGIRI>(value)) {
                    node->setAttribute(attr, SkSVGStringValue(r->iri())); return true; } return false;
        default: return false;
    }
}

sk_sp<SkSVGNode> make_node_for_tag(const SkSVGNode* parent, const char* elem) {
    uint8_t tag_u8 = 0;
    if (!skia_rs_svg_dom_lookup_tag(u8_ptr(elem), strlen(elem), &tag_u8)) { return nullptr; }
#define TC(T, Expr) case SkSVGTag::T: return Expr;
    switch (static_cast<SkSVGTag>(tag_u8)) {
        TC(kCircle, SkSVGCircle::Make()) TC(kClipPath, SkSVGClipPath::Make()) TC(kDefs, SkSVGDefs::Make())
        TC(kEllipse, SkSVGEllipse::Make()) TC(kFeBlend, SkSVGFeBlend::Make())
        TC(kFeColorMatrix, SkSVGFeColorMatrix::Make()) TC(kFeComponentTransfer, SkSVGFeComponentTransfer::Make())
        TC(kFeComposite, SkSVGFeComposite::Make()) TC(kFeDiffuseLighting, SkSVGFeDiffuseLighting::Make())
        TC(kFeDisplacementMap, SkSVGFeDisplacementMap::Make()) TC(kFeDistantLight, SkSVGFeDistantLight::Make())
        TC(kFeFlood, SkSVGFeFlood::Make()) TC(kFeFuncA, SkSVGFeFunc::MakeFuncA())
        TC(kFeFuncR, SkSVGFeFunc::MakeFuncR()) TC(kFeFuncG, SkSVGFeFunc::MakeFuncG())
        TC(kFeFuncB, SkSVGFeFunc::MakeFuncB()) TC(kFeGaussianBlur, SkSVGFeGaussianBlur::Make())
        TC(kFeImage, SkSVGFeImage::Make()) TC(kFeMerge, SkSVGFeMerge::Make())
        TC(kFeMergeNode, SkSVGFeMergeNode::Make()) TC(kFeMorphology, SkSVGFeMorphology::Make())
        TC(kFeOffset, SkSVGFeOffset::Make()) TC(kFePointLight, SkSVGFePointLight::Make())
        TC(kFeSpecularLighting, SkSVGFeSpecularLighting::Make()) TC(kFeSpotLight, SkSVGFeSpotLight::Make())
        TC(kFeTurbulence, SkSVGFeTurbulence::Make()) TC(kFilter, SkSVGFilter::Make())
        TC(kG, SkSVGG::Make()) TC(kImage, SkSVGImage::Make()) TC(kLine, SkSVGLine::Make())
        TC(kLinearGradient, SkSVGLinearGradient::Make()) TC(kMask, SkSVGMask::Make())
        TC(kPath, SkSVGPath::Make()) TC(kPattern, SkSVGPattern::Make())
        TC(kPolygon, SkSVGPoly::MakePolygon()) TC(kPolyline, SkSVGPoly::MakePolyline())
        TC(kRadialGradient, SkSVGRadialGradient::Make()) TC(kRect, SkSVGRect::Make())
        TC(kStop, SkSVGStop::Make())
        TC(kSvg, SkSVGSVG::Make(parent ? SkSVGSVG::Type::kInner : SkSVGSVG::Type::kRoot))
        TC(kText, SkSVGText::Make()) TC(kTextPath, SkSVGTextPath::Make())
        TC(kTSpan, SkSVGTSpan::Make()) TC(kUse, SkSVGUse::Make())
        default: return nullptr;
    }
#undef TC
}

sk_sp<SkSVGNode> construct_svg_node(const SkDOM& dom, SkSVGNode* parent, SkSVGIDMapper* mapper,
                                    const SkDOM::Node* xmlNode) {
    const char* elem = dom.getName(xmlNode);
    if (dom.getType(xmlNode) == SkDOM::kText_Type) {
        SkASSERT(dom.countChildren(xmlNode) == 0);
        auto txt = SkSVGTextLiteral::Make();
        txt->setText(SkString(elem));
        parent->appendChild(std::move(txt));
        return nullptr;
    }
    auto node = make_node_for_tag(parent, elem);
    if (!node) { return nullptr; }
    SkDOM::AttrIter it(dom, xmlNode);
    const char *name, *value;
    while ((name = it.next(&value))) {
        if (!strcmp(name, "id")) { mapper->set(SkString(value), node); }
        else                     { set_string_attribute(node, name, value); }
    }
    for (auto* c = dom.getFirstChild(xmlNode, nullptr); c; c = dom.getNextSibling(c)) {
        if (auto cn = construct_svg_node(dom, node.get(), mapper, c)) {
            node->appendChild(std::move(cn));
        }
    }
    return node;
}

}  // namespace

SkSVGDOM::Builder& SkSVGDOM::Builder::setFontManager(sk_sp<SkFontMgr> fmgr) { fFontMgr = std::move(fmgr); return *this; }
SkSVGDOM::Builder& SkSVGDOM::Builder::setResourceProvider(sk_sp<skresources::ResourceProvider> rp) { fResourceProvider = std::move(rp); return *this; }
SkSVGDOM::Builder& SkSVGDOM::Builder::setTextShapingFactory(sk_sp<SkShapers::Factory> f) { fTextShapingFactory = f; return *this; }

sk_sp<SkSVGDOM> SkSVGDOM::Builder::make(SkStream& str) const {
    TRACE_EVENT0("skia", TRACE_FUNC);
    SkDOM xmlDom;
    if (!xmlDom.build(str)) { return nullptr; }
    SkSVGIDMapper mapper;
    auto root = construct_svg_node(xmlDom, nullptr, &mapper, xmlDom.getRootNode());
    if (!root || root->tag() != SkSVGTag::kSvg) { return nullptr; }
    class NullRP final : public skresources::ResourceProvider {
        sk_sp<SkData> load(const char[], const char[]) const override { return nullptr; }
    };
    return sk_sp<SkSVGDOM>(new SkSVGDOM(
            sk_sp<SkSVGSVG>(static_cast<SkSVGSVG*>(root.release())),
            std::move(fFontMgr),
            fResourceProvider ? fResourceProvider : sk_make_sp<NullRP>(),
            std::move(mapper),
            fTextShapingFactory ? fTextShapingFactory : SkShapers::Primitive::Factory()));
}

SkSVGDOM::SkSVGDOM(sk_sp<SkSVGSVG> root, sk_sp<SkFontMgr> fmgr,
                   sk_sp<skresources::ResourceProvider> rp, SkSVGIDMapper&& mapper,
                   sk_sp<SkShapers::Factory> fact)
        : fRoot(std::move(root)), fFontMgr(std::move(fmgr)), fTextShapingFactory(std::move(fact))
        , fResourceProvider(std::move(rp)), fIDMapper(std::move(mapper))
        , fContainerSize(fRoot->intrinsicSize(SkSVGLengthContext(SkSize::Make(0, 0)))) {
    SkASSERT(fResourceProvider && fTextShapingFactory);
}
sk_sp<SkSVGDOM> SkSVGDOM::MakeFromStream(SkStream& str) { return Builder().make(str); }
void SkSVGDOM::render(SkCanvas* canvas) const {
    TRACE_EVENT0("skia", TRACE_FUNC);
    if (fRoot) {
        SkSVGLengthContext lctx(fContainerSize);
        SkSVGPresentationContext pctx;
        fRoot->render(SkSVGRenderContext(canvas, fFontMgr, fResourceProvider, fIDMapper,
                                         lctx, pctx, {nullptr, nullptr}, fTextShapingFactory));
    }
}
void SkSVGDOM::renderNode(SkCanvas* canvas, SkSVGPresentationContext& pctx, const char* id) const {
    TRACE_EVENT0("skia", TRACE_FUNC);
    if (fRoot) {
        SkSVGLengthContext lctx(fContainerSize);
        fRoot->renderNode(SkSVGRenderContext(canvas, fFontMgr, fResourceProvider, fIDMapper,
                                             lctx, pctx, {nullptr, nullptr}, fTextShapingFactory),
                          SkSVGIRI(SkSVGIRI::Type::kLocal, SkSVGStringType(id)));
    }
}
const SkSize& SkSVGDOM::containerSize() const { return fContainerSize; }
void SkSVGDOM::setContainerSize(const SkSize& s) { fContainerSize = s; }
sk_sp<SkSVGNode>* SkSVGDOM::findNodeById(const char* id) { return this->fIDMapper.find(SkString(id)); }
bool SkSVGNode::setAttribute(const char* name, const char* value) {
    return set_string_attribute(sk_ref_sp(this), name, value);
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
    sk_sp<skresources::ImageAsset> loadImageAsset(const char[], const char rname[],
                                                  const char[]) const override {
        size_t offset = 0, b64Len = 0;
        static constexpr char kPrefix[] = "data:image/";
        if (!skia_rs_svg_dom_extract_data_uri_base64(
                    u8_ptr(kPrefix), sizeof(kPrefix) - 1, u8_ptr(rname), strlen(rname),
                    &offset, &b64Len)) {
            return nullptr;
        }
        const char* b64 = rname + offset;
        size_t dataLen = 0;
        if (SkBase64::Decode(b64, b64Len, nullptr, &dataLen) != SkBase64::kNoError) { return nullptr; }
        auto data = SkData::MakeUninitialized(dataLen);
        if (SkBase64::Decode(b64, b64Len, data->writable_data(), &dataLen) != SkBase64::kNoError) {
            return nullptr;
        }
        std::unique_ptr<SkCodec> codec;
        if (SkPngDecoder::IsPng(data->bytes(), data->size())) {
            codec = SkPngDecoder::Decode(data, nullptr);
        } else if (SkJpegDecoder::IsJpeg(data->bytes(), data->size())) {
            codec = SkJpegDecoder::Decode(data, nullptr);
        } else {
            SkDEBUGFAIL("Unsupported codec");
            return nullptr;
        }
        return codec ? skresources::MultiFrameImageAsset::Make(std::move(codec)) : nullptr;
    }
private:
    DataResourceProvider() = default;
};
}  // namespace

SkSVGOpenTypeSVGDecoder::SkSVGOpenTypeSVGDecoder(sk_sp<SkSVGDOM> skSvg, size_t approximateSize)
        : fSkSvg(std::move(skSvg)), fApproximateSize(approximateSize) {}
SkSVGOpenTypeSVGDecoder::~SkSVGOpenTypeSVGDecoder() = default;

std::unique_ptr<SkOpenTypeSVGDecoder> SkSVGOpenTypeSVGDecoder::Make(const uint8_t* svg, size_t len) {
    auto stream = SkMemoryStream::MakeDirect(svg, len);
    if (!stream) { return nullptr; }
    auto skSvg = SkSVGDOM::Builder().setResourceProvider(DataResourceProvider::Make()).make(*stream);
    return skSvg ? std::unique_ptr<SkOpenTypeSVGDecoder>(new SkSVGOpenTypeSVGDecoder(std::move(skSvg), len))
                 : nullptr;
}
size_t SkSVGOpenTypeSVGDecoder::approximateSize() { return fApproximateSize; }

bool SkSVGOpenTypeSVGDecoder::render(SkCanvas& canvas, int upem, SkGlyphID glyphId,
                                     SkColor foregroundColor, SkSpan<SkColor> palette) {
    fSkSvg->setContainerSize(SkSize::Make(SkScalar(upem), SkScalar(upem)));
    SkSVGPresentationContext pctx;
    pctx.fInherited.fColor.set(foregroundColor);
    THashMap<SkString, SkSVGColorType> namedColors;
    if (!palette.empty()) {
        for (auto&& [i, color] : SkMakeEnumerate(palette)) {
            SkString id;
            skia_rs_svg_dom_format_opentype_id(false, static_cast<uint32_t>(i), cb_set_str, &id);
            namedColors.set(id, color);
        }
        pctx.fNamedColors = &namedColors;
    }
    SkString glyphIdStr;
    skia_rs_svg_dom_format_opentype_id(true, static_cast<uint32_t>(glyphId), cb_set_str, &glyphIdStr);
    fSkSvg->renderNode(&canvas, pctx, glyphIdStr.c_str());
    return true;
}

// ============================================================================
// 26. SkSVGText.cpp
// ============================================================================

namespace {

SkFont resolve_svg_font(const SkSVGRenderContext& ctx) {
    const auto& inh = ctx.presentationContext().fInherited;
    const SkFontStyle style(
            skia_rs_svg_dom_resolve_font_weight(static_cast<uint8_t>(inh.fFontWeight->type())),
            SkFontStyle::kNormal_Width,
            static_cast<SkFontStyle::Slant>(
                    skia_rs_svg_dom_resolve_font_slant(static_cast<uint8_t>(inh.fFontStyle->type()))));
    auto tf = ctx.fontMgr()->legacyMakeTypeface(inh.fFontFamily->family().c_str(), style);
    if (!tf) { tf = ctx.fontMgr()->legacyMakeTypeface(nullptr, style); }
    SkASSERT(tf);
    SkFont font(std::move(tf),
                ctx.lengthContext().resolve(inh.fFontSize->size(),
                                            SkSVGLengthContext::LengthType::kVertical));
    font.setHinting(SkFontHinting::kNone);
    font.setSubpixel(true);
    font.setLinearMetrics(true);
    font.setBaselineSnap(false);
    font.setEdging(SkFont::Edging::kAntiAlias);
    return font;
}

std::vector<float> resolve_lengths(const SkSVGLengthContext& lctx,
                                   const std::vector<SkSVGLength>& lens,
                                   SkSVGLengthContext::LengthType lt) {
    std::vector<float> out;
    out.reserve(lens.size());
    for (const auto& l : lens) { out.push_back(lctx.resolve(l, lt)); }
    return out;
}

float alignment_factor(const SkSVGPresentationContext& pctx) {
    return skia_rs_svg_dom_compute_alignment_factor(
            static_cast<uint8_t>(pctx.fInherited.fTextAnchor->type()));
}

}  // namespace

SkSVGTextContext::ScopedPosResolver::ScopedPosResolver(const SkSVGTextContainer& txt,
                                                       const SkSVGLengthContext& lctx,
                                                       SkSVGTextContext* tctx, size_t offset)
        : fTextContext(tctx), fParent(tctx->fPosResolver), fCharIndexOffset(offset)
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
SkSVGTextContext::ScopedPosResolver::~ScopedPosResolver() { fTextContext->fPosResolver = fParent; }

SkSVGTextContext::PosAttrs SkSVGTextContext::ScopedPosResolver::resolve(size_t charIndex) const {
    PosAttrs attrs;
    if (charIndex < fLastPosIndex) {
        SkASSERT(charIndex >= fCharIndexOffset);
        const size_t local = charIndex - fCharIndexOffset;
        const bool hasAll = local < fX.size() && local < fY.size() && local < fDx.size() &&
                            local < fDy.size() && local < fRotate.size();
        if (!hasAll && fParent) { attrs = fParent->resolve(charIndex); }
        SkiaRsSvgPosAttrs base{attrs[PosAttrs::kX], attrs[PosAttrs::kY], attrs[PosAttrs::kDx],
                               attrs[PosAttrs::kDy], attrs[PosAttrs::kRotate],
                               static_cast<uint8_t>(attrs.isImplicitRotate() ? 1 : 0)};
        SkiaRsSvgPosAttrs out = skia_rs_svg_dom_apply_local_pos_attrs(
                base, local, fX.data(), fX.size(), fY.data(), fY.size(),
                fDx.data(), fDx.size(), fDy.data(), fDy.size(), fRotate.data(), fRotate.size());
        attrs[PosAttrs::kX] = out.x; attrs[PosAttrs::kY] = out.y;
        attrs[PosAttrs::kDx] = out.dx; attrs[PosAttrs::kDy] = out.dy;
        attrs[PosAttrs::kRotate] = out.rotate;
        attrs.setImplicitRotate(out.implicit_rotate != 0);
        if (!attrs.hasAny()) { fLastPosIndex = charIndex; }
    }
    return attrs;
}

void SkSVGTextContext::ShapeBuffer::append(SkUnichar ch, PositionAdjustment pos) {
    if (!fUtf8PosAdjust.empty()) { pos.offset += fUtf8PosAdjust.back().offset; }
    char utf8[SkUTF::kMaxBytesInUTF8Sequence];
    const auto len = SkToInt(SkUTF::ToUTF8(ch, utf8));
    fUtf8.push_back_n(len, utf8);
    fUtf8PosAdjust.push_back_n(len, pos);
}

void SkSVGTextContext::shapePendingBuffer(const SkSVGRenderContext& ctx, const SkFont& font) {
    const char* utf8 = fShapeBuffer.fUtf8.data();
    size_t len = fShapeBuffer.fUtf8.size();
    auto font_runs = SkShaper::MakeFontMgrRunIterator(utf8, len, font, ctx.fontMgr());
    if (!font_runs) { return; }
    if (!fForcePrimitiveShaping) {
        auto bidi = ctx.makeBidiRunIterator(utf8, len, 0);
        auto lang = SkShaper::MakeStdLanguageRunIterator(utf8, len);
        auto script = ctx.makeScriptRunIterator(utf8, len);
        if (bidi && script && lang) {
            fShaper->shape({utf8, len}, *font_runs, *bidi, *script, *lang, {}, {}, this);
            fShapeBuffer.reset();
            return;
        }
    }
    SkShaper::TrivialBiDiRunIterator tb{0, 0};
    SkShaper::TrivialScriptRunIterator ts{0, 0};
    SkShaper::TrivialLanguageRunIterator tl{nullptr, 0};
    fShaper->shape({utf8, len}, *font_runs, tb, ts, tl, {}, {}, this);
    fShapeBuffer.reset();
}

SkSVGTextContext::SkSVGTextContext(const SkSVGRenderContext& ctx, const ShapedTextCallback& cb,
                                   const SkSVGTextPath* tpath)
        : fRenderContext(ctx), fCallback(cb), fShaper(ctx.makeShaper())
        , fChunkAlignmentFactor(alignment_factor(ctx.presentationContext())) {
    if (!fShaper) {
        fShaper = SkShapers::Primitive::PrimitiveText();
        fForcePrimitiveShaping = true;
    }
    if (tpath) {
        fPathData = std::make_unique<PathData>(ctx, *tpath);
        const auto& lctx = fRenderContext.lengthContext();
        fChunkPos.fX = skia_rs_svg_dom_resolve_text_path_start_offset(
                to_rs_len(tpath->getStartOffset()), fPathData->length(),
                to_rs_size(lctx.viewPort()), lctx_dpi(lctx));
    }
}
SkSVGTextContext::~SkSVGTextContext() { this->flushChunk(fRenderContext); }

void SkSVGTextContext::shapeFragment(const SkString& txt, const SkSVGRenderContext& ctx,
                                     SkSVGXmlSpace xs) {
    fCurrentFill = ctx.fillPaint();
    fCurrentStroke = ctx.strokePaint();
    const auto font = resolve_svg_font(ctx);
    fShapeBuffer.reserve(txt.size());
    const char *ptr = txt.c_str(), *end = ptr + txt.size();
    while (ptr < end) {
        auto ch = skia_rs_svg_dom_filter_xml_space_char(
                SkUTF::NextUTF8(&ptr, end), static_cast<uint8_t>(xs), fPrevCharSpace);
        if (ch < 0) { continue; }
        SkASSERT(fPosResolver);
        const auto pos = fPosResolver->resolve(fCurrentCharIndex++);
        if (pos.has(PosAttrs::kX) || pos.has(PosAttrs::kY)) {
            this->shapePendingBuffer(ctx, font);
            this->flushChunk(ctx);
            if (pos.has(PosAttrs::kX)) { fChunkPos.fX = pos[PosAttrs::kX]; }
            if (pos.has(PosAttrs::kY)) { fChunkPos.fY = pos[PosAttrs::kY]; }
        }
        fShapeBuffer.append(ch, {{pos.has(PosAttrs::kDx) ? pos[PosAttrs::kDx] : 0,
                                  pos.has(PosAttrs::kDy) ? pos[PosAttrs::kDy] : 0},
                                 pos.has(PosAttrs::kRotate) ? SkDegreesToRadians(pos[PosAttrs::kRotate]) : 0});
        fPrevCharSpace = (ch == ' ');
    }
    this->shapePendingBuffer(ctx, font);
}

SkSVGTextContext::PathData::PathData(const SkSVGRenderContext& ctx, const SkSVGTextPath& tpath) {
    const auto ref = ctx.findNodeById(tpath.getHref());
    if (!ref) { return; }
    SkContourMeasureIter cmi(ref->asPath(ctx), false);
    while (sk_sp<SkContourMeasure> c = cmi.next()) {
        fLength += c->length();
        fContours.push_back(std::move(c));
    }
}
SkMatrix SkSVGTextContext::PathData::getMatrixAt(float offset) const {
    STArray<16, float, true> lengths;
    for (const auto& c : fContours) { lengths.push_back(c->length()); }
    size_t idx = 0;
    float local = 0;
    if (skia_rs_svg_dom_find_contour_at_offset(lengths.data(), lengths.size(), offset, &idx, &local)) {
        SkMatrix m;
        return fContours[idx]->getMatrix(local, &m) ? m : SkMatrix::I();
    }
    return SkMatrix::Translate(std::numeric_limits<float>::infinity(),
                               std::numeric_limits<float>::infinity());
}

SkRSXform SkSVGTextContext::computeGlyphXform(SkGlyphID glyph, const SkFont& font,
                                              const SkPoint& gpos,
                                              const PositionAdjustment& padj) const {
    const SkiaRsSvgPoint cp{fChunkPos.fX, fChunkPos.fY}, gp{gpos.fX, gpos.fY},
                         adv{fChunkAdvance.fX, fChunkAdvance.fY};
    const SkiaRsSvgPosAdjust adj{padj.offset.fX, padj.offset.fY, padj.rotation};
    SkiaRsSvgRSXform xf{};
    if (!fPathData) {
        xf = skia_rs_svg_dom_compute_glyph_xform_linear(cp, gp, adj, adv, fChunkAlignmentFactor);
    } else {
        const float gw = font.getWidth(glyph);
        const float off = skia_rs_svg_dom_compute_text_path_glyph_offset(
                cp, gp, adj, adv, fChunkAlignmentFactor, gw);
        xf = skia_rs_svg_dom_compute_glyph_xform_on_path(to_rs_mat(fPathData->getMatrixAt(off)), gw, adj);
    }
    return SkRSXform::Make(xf.scos, xf.ssin, xf.tx, xf.ty);
}

void SkSVGTextContext::flushChunk(const SkSVGRenderContext& ctx) {
    SkTextBlobBuilder bb;
    for (const auto& run : fRuns) {
        const auto& buf = bb.allocRunRSXform(run.font, SkToInt(run.glyphCount));
        std::copy(run.glyphs.get(), run.glyphs.get() + run.glyphCount, buf.glyphs);
        for (size_t i = 0; i < run.glyphCount; ++i) {
            buf.xforms()[i] = this->computeGlyphXform(
                    run.glyphs[i], run.font, run.glyphPos[i], run.glyhPosAdjust[i]);
        }
        fCallback(ctx, bb.make(), run.fillPaint.get(), run.strokePaint.get());
    }
    fChunkPos += fChunkAdvance;
    fChunkAdvance = {0, 0};
    fChunkAlignmentFactor = alignment_factor(ctx.presentationContext());
    fRuns.clear();
}

SkShaper::RunHandler::Buffer SkSVGTextContext::runBuffer(const RunInfo& ri) {
    SkASSERT(ri.glyphCount);
    fRuns.push_back({
        ri.fFont,
        fCurrentFill   ? std::make_unique<SkPaint>(*fCurrentFill)   : nullptr,
        fCurrentStroke ? std::make_unique<SkPaint>(*fCurrentStroke) : nullptr,
        std::make_unique<SkGlyphID[]>(ri.glyphCount),
        std::make_unique<SkPoint[]>(ri.glyphCount),
        std::make_unique<PositionAdjustment[]>(ri.glyphCount),
        ri.glyphCount, ri.fAdvance,
    });
    fShapeClusterBuffer.resize(std::max(fShapeClusterBuffer.size(), ri.glyphCount));
    return {fRuns.back().glyphs.get(), fRuns.back().glyphPos.get(), nullptr,
            fShapeClusterBuffer.data(), fChunkAdvance};
}
void SkSVGTextContext::commitRunBuffer(const RunInfo& ri) {
    const auto& run = fRuns.back();
    for (size_t i = 0; i < ri.glyphCount; ++i) {
        run.glyhPosAdjust[i] = fShapeBuffer.fUtf8PosAdjust[SkToInt(fShapeClusterBuffer[i])];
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
    SkSVGRenderContext lctx(ctx);
    if (this->onPrepareToRender(&lctx)) { this->onShapeText(lctx, tctx, xs); }
}
SkPath SkSVGTextFragment::onAsPath(const SkSVGRenderContext&) const { return SkPath(); }

void SkSVGTextContainer::appendChild(sk_sp<SkSVGNode> child) {
    if (skia_rs_svg_dom_is_allowed_text_child_tag(static_cast<uint8_t>(child->tag()))) {
        fChildren.push_back(sk_sp<SkSVGTextFragment>(static_cast<SkSVGTextFragment*>(child.release())));
    }
}
void SkSVGTextContainer::onShapeText(const SkSVGRenderContext& ctx, SkSVGTextContext* tctx,
                                     SkSVGXmlSpace) const {
    SkASSERT(tctx);
    const SkSVGTextContext::ScopedPosResolver resolver(*this, ctx.lengthContext(), tctx);
    for (const auto& frag : fChildren) { frag->renderText(ctx, tctx, this->getXmlSpace()); }
}
bool SkSVGTextContainer::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setX, std::vector<SkSVGLength>, "x") ||
           SVG_PARSE(setY, std::vector<SkSVGLength>, "y") ||
           SVG_PARSE(setDx, std::vector<SkSVGLength>, "dx") ||
           SVG_PARSE(setDy, std::vector<SkSVGLength>, "dy") ||
           SVG_PARSE(setRotate, std::vector<SkSVGNumberType>, "rotate") ||
           SVG_PARSE(setXmlSpace, SkSVGXmlSpace, "xml:space");
}
void SkSVGTextLiteral::onShapeText(const SkSVGRenderContext& ctx, SkSVGTextContext* tctx,
                                   SkSVGXmlSpace xs) const {
    SkASSERT(tctx);
    tctx->shapeFragment(this->getText(), ctx, xs);
}

void SkSVGText::onRender(const SkSVGRenderContext& ctx) const {
    const SkSVGTextContext::ShapedTextCallback render_text =
            [](const SkSVGRenderContext& c, const sk_sp<SkTextBlob>& blob,
               const SkPaint* fill, const SkPaint* stroke) {
                if (fill)   { c.canvas()->drawTextBlob(blob, 0, 0, *fill); }
                if (stroke) { c.canvas()->drawTextBlob(blob, 0, 0, *stroke); }
            };
    SkSVGTextContext tctx(ctx, render_text);
    this->onShapeText(ctx, &tctx, this->getXmlSpace());
}
SkRect SkSVGText::onTransformableObjectBoundingBox(const SkSVGRenderContext& ctx) const {
    SkRect bounds = SkRect::MakeEmpty();
    const SkSVGTextContext::ShapedTextCallback compute_bounds =
            [&bounds](const SkSVGRenderContext&, const sk_sp<SkTextBlob>& blob,
                      const SkPaint*, const SkPaint*) {
                if (!blob) { return; }
                AutoSTArray<64, SkRect> gb;
                for (SkTextBlobRunIterator it(blob.get()); !it.done(); it.next()) {
                    const auto n = it.glyphCount();
                    gb.reset(SkToInt(n));
                    it.font().getBounds({it.glyphs(), n}, {gb.get(), n}, nullptr);
                    SkASSERT(it.positioning() == SkTextBlobRunIterator::kRSXform_Positioning);
                    SkMatrix m;
                    for (uint32_t i = 0; i < n; ++i) {
                        m.setRSXform(it.xforms()[i]);
                        bounds.join(m.mapRect(gb[i]));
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
                if (!blob) { return; }
                for (SkTextBlobRunIterator it(blob.get()); !it.done(); it.next()) {
                    struct Ctx { SkPathBuilder& b; const SkRSXform* xf; } gctx{builder, it.xforms()};
                    it.font().getPaths({it.glyphs(), it.glyphCount()},
                                       [](const SkPath* p, const SkMatrix& m, void* raw) {
                                           auto* c = static_cast<Ctx*>(raw);
                                           const auto& xf = *c->xf++;
                                           if (!p) { return; }
                                           SkMatrix gm;
                                           gm.setRSXform(xf);
                                           gm.preConcat(m);
                                           c->b.addPath(p->makeTransform(gm));
                                       }, &gctx);
                }
            };
    {
        SkSVGTextContext tctx(ctx, as_path);
        this->onShapeText(ctx, &tctx, this->getXmlSpace());
    }
    return this->mapToParent(builder.detach());
}

void SkSVGTextPath::onShapeText(const SkSVGRenderContext& ctx, SkSVGTextContext* parent,
                                SkSVGXmlSpace xs) const {
    SkASSERT(parent);
    SkSVGTextContext tctx(ctx, parent->getCallback(), this);
    this->INHERITED::onShapeText(ctx, &tctx, xs);
}
bool SkSVGTextPath::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           SVG_PARSE(setHref, SkSVGIRI, "xlink:href") ||
           SVG_PARSE(setStartOffset, SkSVGLength, "startOffset");
}

#undef SVG_PARSE
