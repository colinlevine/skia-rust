/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge implementing all 17 SVG filter translation units via
// `skia-rs-svg-filters` and auto-generated FFI header.

#include "include/core/SkBlendMode.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkPaint.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkShader.h"
#include "include/effects/SkColorMatrix.h"
#include "include/effects/SkImageFilters.h"
#include "include/effects/SkPerlinNoiseShader.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "modules/svg/include/SkSVGAttributeParser.h"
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
#include "modules/svg/include/SkSVGFilterContext.h"
#include "modules/svg/include/SkSVGImage.h"
#include "modules/svg/include/SkSVGRenderContext.h"
#include "src/rust_bridge/gen/skia_rs_svg_filters.h"

#include <cstddef>
#include <cstdint>
#include <optional>
#include <tuple>
#include <utility>
#include <vector>

namespace {

constexpr SkBlendMode kBlendModeMap[] = {
    SkBlendMode::kSrcOver, SkBlendMode::kSrcIn, SkBlendMode::kSrcOut, SkBlendMode::kSrcATop,
    SkBlendMode::kXor, SkBlendMode::kMultiply, SkBlendMode::kScreen, SkBlendMode::kDarken,
    SkBlendMode::kLighten,
};

inline SkiaRsSvgFilterRect to_ffi_rect(const SkRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
inline SkRect from_ffi_rect(SkiaRsSvgFilterRect r) { return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom); }
inline SkPoint3 from_ffi_pt3(SkiaRsSvgFilterPoint3 p) { return SkPoint3::Make(p.x, p.y, p.z); }
inline SkSVGLength from_ffi_len(SkiaRsSvgFilterLength l) { return SkSVGLength(l.value, static_cast<SkSVGLength::Unit>(l.unit)); }
inline SkiaRsSvgFilterOptLength to_opt_len(const std::optional<SkSVGLength>& l) {
    return l ? SkiaRsSvgFilterOptLength{true, l->value(), static_cast<uint8_t>(l->unit())}
             : SkiaRsSvgFilterOptLength{false, 0.0f, 0};
}
inline SkBlendMode to_sk_blend_mode(uint8_t m) { SkASSERT(m < std::size(kBlendModeMap)); return kBlendModeMap[m]; }
inline SkColorMatrix make_cm(uint8_t kind, const float* vals = nullptr, size_t n = 0) {
    float mat[20];
    skia_rs_svg_filters_make_color_matrix(kind, vals, n, mat);
    SkColorMatrix m;
    m.setRowMajor(mat);
    return m;
}
sk_sp<SkImageFilter> convert_filter_colorspace(sk_sp<SkImageFilter>&& in, SkSVGColorspace src, SkSVGColorspace dst) {
    switch (skia_rs_svg_filters_colorspace_conversion(static_cast<uint8_t>(src), static_cast<uint8_t>(dst))) {
        case 0: return std::move(in);
        case 1: return SkImageFilters::ColorFilter(SkColorFilters::SRGBToLinearGamma(), in);
        case 2: return SkImageFilters::ColorFilter(SkColorFilters::LinearToSRGBGamma(), in);
    }
    SkUNREACHABLE;
}
sk_sp<SkShader> paint_as_shader(const SkPaint& paint) {
    sk_sp<SkShader> s = paint.refShader();
    auto c = paint.getColor4f();
    switch (skia_rs_svg_filters_paint_shader_base(s != nullptr, c.fA)) {
        case 1: s = s->makeWithColorFilter(SkColorFilters::Blend(c, nullptr, SkBlendMode::kDstIn)); break;
        case 2: s = SkShaders::Color(c, nullptr); break;
        default: break;
    }
    return paint.getColorFilter() ? s->makeWithColorFilter(paint.refColorFilter()) : s;
}

}  // namespace

#define FE_PARSE(Setter, Type, Name) this->Setter(SkSVGAttributeParser::parse<Type>(Name, n, v))
#define DEF_FE_ENUM(Type, Kind, Wrap)                                                      \
    template <> bool SkSVGAttributeParser::parse<Type>(Type* out) {                        \
        uint8_t val = 0; size_t consumed = 0;                                              \
        bool ok = skia_rs_svg_filters_parse_enum(                                          \
                Kind, reinterpret_cast<const uint8_t*>(fCurPos),                           \
                static_cast<size_t>(fEndPos - fCurPos), &val, &consumed);                  \
        fCurPos += consumed; if (ok) { *out = Wrap(val); } return ok;                      \
    }
#define DEF_FE_PAIR(Type, IsFreq, Assign)                                                  \
    template <> bool SkSVGAttributeParser::parse<Type>(Type* out) {                        \
        float a = 0, b = 0; size_t consumed = 0;                                           \
        bool ok = skia_rs_svg_filters_parse_pair(                                          \
                IsFreq, reinterpret_cast<const uint8_t*>(fCurPos),                         \
                static_cast<size_t>(fEndPos - fCurPos), &a, &b, &consumed);                \
        fCurPos += consumed; if (ok) { Assign; } return ok;                                \
    }

template <>
bool SkSVGAttributeParser::parse(SkSVGFeInputType* type) {
    const char* start = fCurPos;
    uint8_t kind = 0; size_t refLen = 0, consumed = 0;
    bool ok = skia_rs_svg_filters_parse_fe_input_type(
            reinterpret_cast<const uint8_t*>(fCurPos), static_cast<size_t>(fEndPos - fCurPos),
            &kind, &refLen, &consumed);
    fCurPos += consumed;
    if (ok) {
        auto t = static_cast<SkSVGFeInputType::Type>(kind);
        *type = (t == SkSVGFeInputType::Type::kFilterPrimitiveReference)
                        ? SkSVGFeInputType(SkSVGStringType(start, refLen))
                        : SkSVGFeInputType(t);
    }
    return ok;
}
DEF_FE_ENUM(SkSVGFeBlend::Mode, 0, static_cast<SkSVGFeBlend::Mode>)
DEF_FE_ENUM(SkSVGFeColorMatrixType, 1, static_cast<SkSVGFeColorMatrixType>)
DEF_FE_ENUM(SkSVGFeFuncType, 2, static_cast<SkSVGFeFuncType>)
DEF_FE_ENUM(SkSVGFeCompositeOperator, 3, static_cast<SkSVGFeCompositeOperator>)
DEF_FE_ENUM(SkSVGFeDisplacementMap::ChannelSelector, 4, static_cast<SkSVGFeDisplacementMap::ChannelSelector>)
DEF_FE_ENUM(SkSVGFeMorphology::Operator, 5, static_cast<SkSVGFeMorphology::Operator>)
DEF_FE_ENUM(SkSVGFeTurbulenceType, 6, [](uint8_t x) { return SkSVGFeTurbulenceType(static_cast<SkSVGFeTurbulenceType::Type>(x)); })
DEF_FE_PAIR(SkSVGFeGaussianBlur::StdDeviation, false, out->fX = a; out->fY = b)
DEF_FE_PAIR(SkSVGFeLighting::KernelUnitLength, false, out->fDx = a; out->fDy = b)
DEF_FE_PAIR(SkSVGFeMorphology::Radius, false, out->fX = a; out->fY = b)
DEF_FE_PAIR(SkSVGFeTurbulenceBaseFrequency, true, *out = SkSVGFeTurbulenceBaseFrequency(a, b))

// ============================================================================
// SkSVGFe, SkSVGFilter, SkSVGFilterContext
// ============================================================================

sk_sp<SkImageFilter> SkSVGFe::makeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    return this->onMakeImageFilter(ctx, fctx);
}
SkRect SkSVGFe::resolveBoundaries(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto b = skia_rs_svg_filters_resolve_boundary_lengths(
            to_opt_len(fX), to_opt_len(fY), to_opt_len(fWidth), to_opt_len(fHeight));
    return ctx.resolveOBBRect(from_ffi_len(b.x), from_ffi_len(b.y), from_ffi_len(b.w), from_ffi_len(b.h), fctx.primitiveUnits());
}
SkRect SkSVGFe::resolveFilterSubregion(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto inputs = this->getInputs();
    skia_private::STArray<8, uint8_t> kinds;
    skia_private::STArray<8, SkiaRsSvgFilterRect> subs;
    for (const auto& in : inputs) {
        kinds.push_back(static_cast<uint8_t>(in.type()));
        subs.push_back(to_ffi_rect(fctx.filterPrimitiveSubregion(in)));
    }
    return from_ffi_rect(skia_rs_svg_filters_resolve_subregion(
            to_ffi_rect(fctx.filterEffectsRegion()), kinds.data(), subs.data(), inputs.size(),
            fctx.previousResultIsSourceGraphic(), to_ffi_rect(this->resolveBoundaries(ctx, fctx)),
            fX.has_value(), fY.has_value(), fWidth.has_value(), fHeight.has_value()));
}
SkSVGColorspace SkSVGFe::resolveColorspace(const SkSVGRenderContext& ctx, const SkSVGFilterContext&) const {
    return static_cast<SkSVGColorspace>(skia_rs_svg_filters_resolve_fe_colorspace(
            static_cast<uint8_t>(*ctx.presentationContext().fInherited.fColorInterpolationFilters)));
}
void SkSVGFe::applyProperties(SkSVGRenderContext* ctx) const { this->onPrepareToRender(ctx); }
bool SkSVGFe::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setIn, SkSVGFeInputType, "in") ||
           FE_PARSE(setResult, SkSVGStringType, "result") || FE_PARSE(setX, SkSVGLength, "x") ||
           FE_PARSE(setY, SkSVGLength, "y") || FE_PARSE(setWidth, SkSVGLength, "width") ||
           FE_PARSE(setHeight, SkSVGLength, "height");
}

bool SkSVGFilter::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setX, SkSVGLength, "x") ||
           FE_PARSE(setY, SkSVGLength, "y") || FE_PARSE(setWidth, SkSVGLength, "width") ||
           FE_PARSE(setHeight, SkSVGLength, "height") ||
           FE_PARSE(setFilterUnits, SkSVGObjectBoundingBoxUnits, "filterUnits") ||
           FE_PARSE(setPrimitiveUnits, SkSVGObjectBoundingBoxUnits, "primitiveUnits");
}
void SkSVGFilter::applyProperties(SkSVGRenderContext* ctx) const { this->onPrepareToRender(ctx); }
sk_sp<SkImageFilter> SkSVGFilter::buildFilterDAG(const SkSVGRenderContext& ctx) const {
    sk_sp<SkImageFilter> filter;
    SkSVGFilterContext fctx(ctx.resolveOBBRect(fX, fY, fWidth, fHeight, fFilterUnits), fPrimitiveUnits);
    SkSVGRenderContext localCtx(ctx);
    this->applyProperties(&localCtx);
    SkSVGColorspace cs = SkSVGColorspace::kSRGB;
    for (const auto& child : fChildren) {
        if (!SkSVGFe::IsFilterEffect(child)) { continue; }
        const auto& fe = static_cast<const SkSVGFe&>(*child);
        SkSVGRenderContext childCtx(localCtx);
        fe.applyProperties(&childCtx);
        const SkRect sub = fe.resolveFilterSubregion(childCtx, fctx);
        cs = fe.resolveColorspace(childCtx, fctx);
        filter = fe.makeImageFilter(childCtx, fctx);
        if (!fe.getResult().isEmpty()) { fctx.registerResult(fe.getResult(), filter, sub, cs); }
        fctx.setPreviousResult(filter, sub, cs);
    }
    if (skia_rs_svg_filters_needs_final_linear_to_srgb(static_cast<uint8_t>(cs))) {
        filter = SkImageFilters::ColorFilter(SkColorFilters::LinearToSRGBGamma(), filter);
    }
    return filter;
}

const SkSVGFilterContext::Result* SkSVGFilterContext::findResultById(const SkSVGStringType& id) const { return fResults.find(id); }
const SkRect& SkSVGFilterContext::filterPrimitiveSubregion(const SkSVGFeInputType& in) const {
    const uint8_t l = skia_rs_svg_filters_subregion_lookup_kind(static_cast<uint8_t>(in.type()));
    const Result* r = (l == 0) ? fResults.find(in.id()) : (l == 1) ? &fPreviousResult : nullptr;
    return r ? r->fFilterSubregion : fFilterEffectsRegion;
}
void SkSVGFilterContext::registerResult(const SkSVGStringType& id, const sk_sp<SkImageFilter>& r, const SkRect& s, SkSVGColorspace cs) {
    SkASSERT(!id.isEmpty()); fResults[id] = {r, s, cs};
}
void SkSVGFilterContext::setPreviousResult(const sk_sp<SkImageFilter>& r, const SkRect& s, SkSVGColorspace cs) { fPreviousResult = {r, s, cs}; }
bool SkSVGFilterContext::previousResultIsSourceGraphic() const { return fPreviousResult.fImageFilter == nullptr; }

std::tuple<sk_sp<SkImageFilter>, SkSVGColorspace> SkSVGFilterContext::getInput(
        const SkSVGRenderContext& ctx, const SkSVGFeInputType& inputType) const {
    SkSVGColorspace cs = SkSVGColorspace::kSRGB;
    sk_sp<SkImageFilter> result;
    auto paintFilter = [](const std::optional<SkPaint>& p) -> sk_sp<SkImageFilter> {
        return p ? SkImageFilters::Shader(paint_as_shader(*p),
                p->isDither() ? SkImageFilters::Dither::kYes : SkImageFilters::Dither::kNo) : nullptr;
    };
    switch (skia_rs_svg_filters_resolve_input_action(static_cast<uint8_t>(inputType.type()))) {
        case 0: break;
        case 1: result = SkImageFilters::ColorFilter(SkColorFilters::Matrix(make_cm(4)), nullptr); break;
        case 2: result = paintFilter(ctx.fillPaint()); break;
        case 3: result = paintFilter(ctx.strokePaint()); break;
        case 4: if (const Result* r = findResultById(inputType.id())) { result = r->fImageFilter; cs = r->fColorspace; } break;
        case 5: result = fPreviousResult.fImageFilter; cs = fPreviousResult.fColorspace; break;
        default: SkDEBUGF("unhandled filter input type %d\n", (int)inputType.type()); break;
    }
    return {result, cs};
}
SkSVGColorspace SkSVGFilterContext::resolveInputColorspace(const SkSVGRenderContext& ctx, const SkSVGFeInputType& t) const { return std::get<1>(this->getInput(ctx, t)); }
sk_sp<SkImageFilter> SkSVGFilterContext::resolveInput(const SkSVGRenderContext& ctx, const SkSVGFeInputType& t) const { return std::get<0>(this->getInput(ctx, t)); }
sk_sp<SkImageFilter> SkSVGFilterContext::resolveInput(const SkSVGRenderContext& ctx, const SkSVGFeInputType& t, SkSVGColorspace cs) const {
    auto [res, inCS] = this->getInput(ctx, t);
    return convert_filter_colorspace(std::move(res), inCS, cs);
}

// ============================================================================
// Filter primitives
// ============================================================================

bool SkSVGFeBlend::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setIn2, SkSVGFeInputType, "in2") || FE_PARSE(setMode, Mode, "mode");
}
sk_sp<SkImageFilter> SkSVGFeBlend::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto cs = this->resolveColorspace(ctx, fctx);
    return SkImageFilters::Blend(
            to_sk_blend_mode(skia_rs_svg_filters_blend_mode_for_fe_blend(static_cast<uint8_t>(this->getMode()))),
            fctx.resolveInput(ctx, fIn2, cs), fctx.resolveInput(ctx, this->getIn(), cs), this->resolveFilterSubregion(ctx, fctx));
}

bool SkSVGFeColorMatrix::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setType, SkSVGFeColorMatrixType, "type") ||
           FE_PARSE(setValues, SkSVGFeColorMatrixValues, "values");
}
SkColorMatrix SkSVGFeColorMatrix::makeMatrixForType() const { return make_cm(static_cast<uint8_t>(fType), fValues.data(), fValues.size()); }
SkColorMatrix SkSVGFeColorMatrix::MakeSaturate(SkSVGNumberType s) { return make_cm(5, &s, 1); }
SkColorMatrix SkSVGFeColorMatrix::MakeHueRotate(SkSVGNumberType d) { return make_cm(6, &d, 1); }
SkColorMatrix SkSVGFeColorMatrix::MakeLuminanceToAlpha() { return make_cm(7); }
sk_sp<SkImageFilter> SkSVGFeColorMatrix::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    return SkImageFilters::ColorFilter(SkColorFilters::Matrix(makeMatrixForType()),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)), this->resolveFilterSubregion(ctx, fctx));
}

sk_sp<SkImageFilter> SkSVGFeComponentTransfer::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    std::vector<uint8_t> a, b, g, r;
    for (const auto& c : fChildren) {
        const auto* fn = static_cast<const SkSVGFeFunc*>(c.get());
        switch (c->tag()) {
            case SkSVGTag::kFeFuncA: a = fn->getTable(); break;
            case SkSVGTag::kFeFuncB: b = fn->getTable(); break;
            case SkSVGTag::kFeFuncG: g = fn->getTable(); break;
            case SkSVGTag::kFeFuncR: r = fn->getTable(); break;
            default: break;
        }
    }
    auto p = [](const std::vector<uint8_t>& t) { return t.empty() ? nullptr : t.data(); };
    return SkImageFilters::ColorFilter(SkColorFilters::TableARGB(p(a), p(r), p(g), p(b)),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)), this->resolveFilterSubregion(ctx, fctx));
}
std::vector<uint8_t> SkSVGFeFunc::getTable() const {
    std::vector<uint8_t> tbl(256);
    const auto& vals = this->getTableValues();
    return skia_rs_svg_filters_compute_fe_func_table(
                   static_cast<uint8_t>(this->getType()), this->getSlope(), this->getIntercept(),
                   this->getAmplitude(), this->getExponent(), this->getOffset(),
                   vals.data(), vals.size(), tbl.data()) ? tbl : std::vector<uint8_t>{};
}
bool SkSVGFeFunc::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setAmplitude, SkSVGNumberType, "amplitude") ||
           FE_PARSE(setExponent, SkSVGNumberType, "exponent") || FE_PARSE(setIntercept, SkSVGNumberType, "intercept") ||
           FE_PARSE(setOffset, SkSVGNumberType, "offset") || FE_PARSE(setSlope, SkSVGNumberType, "slope") ||
           FE_PARSE(setTableValues, std::vector<SkSVGNumberType>, "tableValues") || FE_PARSE(setType, SkSVGFeFuncType, "type");
}

bool SkSVGFeComposite::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setIn2, SkSVGFeInputType, "in2") ||
           FE_PARSE(setK1, SkSVGNumberType, "k1") || FE_PARSE(setK2, SkSVGNumberType, "k2") ||
           FE_PARSE(setK3, SkSVGNumberType, "k3") || FE_PARSE(setK4, SkSVGNumberType, "k4") ||
           FE_PARSE(setOperator, SkSVGFeCompositeOperator, "operator");
}
SkBlendMode SkSVGFeComposite::BlendModeForOperator(SkSVGFeCompositeOperator op) {
    SkASSERT(op != SkSVGFeCompositeOperator::kArithmetic);
    return to_sk_blend_mode(skia_rs_svg_filters_blend_mode_for_fe_composite(static_cast<uint8_t>(op)));
}
sk_sp<SkImageFilter> SkSVGFeComposite::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const SkRect crop = this->resolveFilterSubregion(ctx, fctx);
    const auto cs = this->resolveColorspace(ctx, fctx);
    const auto bg = fctx.resolveInput(ctx, fIn2, cs), fg = fctx.resolveInput(ctx, this->getIn(), cs);
    return skia_rs_svg_filters_is_arithmetic_composite(static_cast<uint8_t>(fOperator))
                   ? SkImageFilters::Arithmetic(fK1, fK2, fK3, fK4, true, bg, fg, crop)
                   : SkImageFilters::Blend(BlendModeForOperator(fOperator), bg, fg, crop);
}

bool SkSVGFeDisplacementMap::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setIn2, SkSVGFeInputType, "in2") ||
           FE_PARSE(setXChannelSelector, ChannelSelector, "xChannelSelector") ||
           FE_PARSE(setYChannelSelector, ChannelSelector, "yChannelSelector") || FE_PARSE(setScale, SkSVGNumberType, "scale");
}
sk_sp<SkImageFilter> SkSVGFeDisplacementMap::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto o = ctx.transformForCurrentOBB(fctx.primitiveUnits());
    const SkScalar sc = skia_rs_svg_filters_resolve_displacement_scale(fScale, static_cast<uint8_t>(fctx.primitiveUnits().type()), o.scale.x, o.scale.y);
    return SkImageFilters::DisplacementMap(fXChannelSelector, fYChannelSelector, sc,
            fctx.resolveInput(ctx, this->getIn2(), this->resolveColorspace(ctx, fctx)),
            fctx.resolveInput(ctx, this->getIn()), this->resolveFilterSubregion(ctx, fctx));
}
SkSVGColorspace SkSVGFeDisplacementMap::resolveColorspace(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    return fctx.resolveInputColorspace(ctx, this->getIn());
}

SkColor SkSVGFeFlood::resolveFloodColor(const SkSVGRenderContext& ctx) const {
    const auto c = this->getFloodColor();
    const auto op = this->getFloodOpacity();
    if (!c.isValue() || !op.isValue()) {
        SkDEBUGF("unhandled: flood-color or flood-opacity has no value\n");
        return skia_rs_svg_filters_resolve_flood_color(false, false, 0, 0.0f);
    }
    return skia_rs_svg_filters_resolve_flood_color(true, true, ctx.resolveSvgColor(*c), *op);
}
sk_sp<SkImageFilter> SkSVGFeFlood::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    return SkImageFilters::Shader(SkShaders::Color(resolveFloodColor(ctx)), this->resolveFilterSubregion(ctx, fctx));
}

bool SkSVGFeGaussianBlur::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setStdDeviation, StdDeviation, "stdDeviation");
}
sk_sp<SkImageFilter> SkSVGFeGaussianBlur::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto obb = ctx.transformForCurrentOBB(fctx.primitiveUnits()).scale;
    const auto s = skia_rs_svg_filters_resolve_blur_sigma(fStdDeviation.fX, fStdDeviation.fY, obb.x, obb.y);
    return SkImageFilters::Blur(s.x, s.y, fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
                                this->resolveFilterSubregion(ctx, fctx));
}

bool SkSVGFeImage::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setHref, SkSVGIRI, "xlink:href") ||
           FE_PARSE(setPreserveAspectRatio, SkSVGPreserveAspectRatio, "preserveAspectRatio");
}
sk_sp<SkImageFilter> SkSVGFeImage::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto img = SkSVGImage::LoadImage(ctx.resourceProvider(), fHref, this->resolveFilterSubregion(ctx, fctx), fPreserveAspectRatio);
    if (!img.fImage) { return nullptr; }
    auto f = SkImageFilters::Image(img.fImage, SkRect::Make(img.fImage->bounds()), img.fDst,
                                   SkSamplingOptions(SkFilterMode::kLinear, SkMipmapMode::kNearest));
    return SkImageFilters::Merge(&f, 1, fctx.filterEffectsRegion());
}

SkPoint3 SkSVGFeDistantLight::computeDirection() const { return from_ffi_pt3(skia_rs_svg_filters_compute_distant_light_direction(fAzimuth, fElevation)); }
bool SkSVGFeDistantLight::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setAzimuth, SkSVGNumberType, "azimuth") || FE_PARSE(setElevation, SkSVGNumberType, "elevation");
}
bool SkSVGFePointLight::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setX, SkSVGNumberType, "x") || FE_PARSE(setY, SkSVGNumberType, "y") || FE_PARSE(setZ, SkSVGNumberType, "z");
}
bool SkSVGFeSpotLight::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setX, SkSVGNumberType, "x") || FE_PARSE(setY, SkSVGNumberType, "y") ||
           FE_PARSE(setZ, SkSVGNumberType, "z") || FE_PARSE(setPointsAtX, SkSVGNumberType, "pointsAtX") ||
           FE_PARSE(setPointsAtY, SkSVGNumberType, "pointsAtY") || FE_PARSE(setPointsAtZ, SkSVGNumberType, "pointsAtZ") ||
           FE_PARSE(setSpecularExponent, SkSVGNumberType, "specularExponent") || FE_PARSE(setLimitingConeAngle, SkSVGNumberType, "limitingConeAngle");
}

bool SkSVGFeLighting::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setSurfaceScale, SkSVGNumberType, "surfaceScale") ||
           FE_PARSE(setKernelUnitLength, KernelUnitLength, "kernelUnitLength");
}
sk_sp<SkImageFilter> SkSVGFeLighting::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    for (const auto& c : fChildren) {
        switch (c->tag()) {
            case SkSVGTag::kFeDistantLight: return this->makeDistantLight(ctx, fctx, static_cast<const SkSVGFeDistantLight*>(c.get()));
            case SkSVGTag::kFePointLight:   return this->makePointLight(ctx, fctx, static_cast<const SkSVGFePointLight*>(c.get()));
            case SkSVGTag::kFeSpotLight:    return this->makeSpotLight(ctx, fctx, static_cast<const SkSVGFeSpotLight*>(c.get()));
            default: break;
        }
    }
    SkDEBUGF("lighting filter effect needs exactly one light source\n");
    return nullptr;
}
SkColor SkSVGFeLighting::resolveLightingColor(const SkSVGRenderContext& ctx) const {
    const auto color = this->getLightingColor();
    if (!color.isValue()) {
        SkDEBUGF("unhandled: lighting-color has no value\n");
        return skia_rs_svg_filters_resolve_lighting_color(false, 0);
    }
    return skia_rs_svg_filters_resolve_lighting_color(true, ctx.resolveSvgColor(*color));
}
SkPoint3 SkSVGFeLighting::resolveXYZ(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx,
                                     SkSVGNumberType x, SkSVGNumberType y, SkSVGNumberType z) const {
    const auto o = ctx.transformForCurrentOBB(fctx.primitiveUnits());
    return from_ffi_pt3(skia_rs_svg_filters_resolve_lighting_xyz(x, y, z, o.scale.x, o.scale.y, o.offset.x, o.offset.y));
}

bool SkSVGFeSpecularLighting::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setSpecularConstant, SkSVGNumberType, "specularConstant") ||
           FE_PARSE(setSpecularExponent, SkSVGNumberType, "specularExponent");
}
sk_sp<SkImageFilter> SkSVGFeSpecularLighting::makeDistantLight(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx, const SkSVGFeDistantLight* l) const {
    const SkPoint3 d = l->computeDirection();
    return SkImageFilters::DistantLitSpecular(this->resolveXYZ(ctx, fctx, d.fX, d.fY, d.fZ), this->resolveLightingColor(ctx),
            this->getSurfaceScale(), fSpecularConstant, fSpecularExponent,
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)), this->resolveFilterSubregion(ctx, fctx));
}
sk_sp<SkImageFilter> SkSVGFeSpecularLighting::makePointLight(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx, const SkSVGFePointLight* l) const {
    return SkImageFilters::PointLitSpecular(this->resolveXYZ(ctx, fctx, l->getX(), l->getY(), l->getZ()), this->resolveLightingColor(ctx),
            this->getSurfaceScale(), fSpecularConstant, fSpecularExponent,
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)), this->resolveFilterSubregion(ctx, fctx));
}
sk_sp<SkImageFilter> SkSVGFeSpecularLighting::makeSpotLight(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx, const SkSVGFeSpotLight* l) const {
    const auto& a = l->getLimitingConeAngle();
    return SkImageFilters::SpotLitSpecular(this->resolveXYZ(ctx, fctx, l->getX(), l->getY(), l->getZ()),
            this->resolveXYZ(ctx, fctx, l->getPointsAtX(), l->getPointsAtY(), l->getPointsAtZ()), l->getSpecularExponent(),
            skia_rs_svg_filters_spot_light_cutoff_angle(a.has_value(), a.value_or(0.0f)), this->resolveLightingColor(ctx),
            this->getSurfaceScale(), fSpecularConstant, fSpecularExponent,
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)), this->resolveFilterSubregion(ctx, fctx));
}

bool SkSVGFeDiffuseLighting::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setDiffuseConstant, SkSVGNumberType, "diffuseConstant");
}
sk_sp<SkImageFilter> SkSVGFeDiffuseLighting::makeDistantLight(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx, const SkSVGFeDistantLight* l) const {
    const SkPoint3 d = l->computeDirection();
    return SkImageFilters::DistantLitDiffuse(this->resolveXYZ(ctx, fctx, d.fX, d.fY, d.fZ), this->resolveLightingColor(ctx),
            this->getSurfaceScale(), this->getDiffuseConstant(),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)), this->resolveFilterSubregion(ctx, fctx));
}
sk_sp<SkImageFilter> SkSVGFeDiffuseLighting::makePointLight(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx, const SkSVGFePointLight* l) const {
    return SkImageFilters::PointLitDiffuse(this->resolveXYZ(ctx, fctx, l->getX(), l->getY(), l->getZ()), this->resolveLightingColor(ctx),
            this->getSurfaceScale(), this->getDiffuseConstant(),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)), this->resolveFilterSubregion(ctx, fctx));
}
sk_sp<SkImageFilter> SkSVGFeDiffuseLighting::makeSpotLight(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx, const SkSVGFeSpotLight* l) const {
    const auto& a = l->getLimitingConeAngle();
    return SkImageFilters::SpotLitDiffuse(this->resolveXYZ(ctx, fctx, l->getX(), l->getY(), l->getZ()),
            this->resolveXYZ(ctx, fctx, l->getPointsAtX(), l->getPointsAtY(), l->getPointsAtZ()), l->getSpecularExponent(),
            skia_rs_svg_filters_spot_light_cutoff_angle(a.has_value(), a.value_or(0.0f)), this->resolveLightingColor(ctx),
            this->getSurfaceScale(), this->getDiffuseConstant(),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)), this->resolveFilterSubregion(ctx, fctx));
}

bool SkSVGFeMergeNode::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setIn, SkSVGFeInputType, "in");
}
sk_sp<SkImageFilter> SkSVGFeMerge::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto cs = this->resolveColorspace(ctx, fctx);
    skia_private::STArray<8, sk_sp<SkImageFilter>> filters;
    this->forEachChild<SkSVGFeMergeNode>([&](const SkSVGFeMergeNode* c) { filters.push_back(fctx.resolveInput(ctx, c->getIn(), cs)); });
    return SkImageFilters::Merge(filters.data(), filters.size(), this->resolveFilterSubregion(ctx, fctx));
}
std::vector<SkSVGFeInputType> SkSVGFeMerge::getInputs() const {
    std::vector<SkSVGFeInputType> in;
    in.reserve(fChildren.size());
    this->forEachChild<SkSVGFeMergeNode>([&](const SkSVGFeMergeNode* c) { in.push_back(c->getIn()); });
    return in;
}

bool SkSVGFeMorphology::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setOperator, Operator, "operator") || FE_PARSE(setRadius, Radius, "radius");
}
sk_sp<SkImageFilter> SkSVGFeMorphology::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto obb = ctx.transformForCurrentOBB(fctx.primitiveUnits()).scale;
    const auto r = skia_rs_svg_filters_resolve_morphology_radius(fRadius.fX, fRadius.fY, obb.x, obb.y);
    const auto in = fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx));
    const SkRect crop = this->resolveFilterSubregion(ctx, fctx);
    return skia_rs_svg_filters_morphology_is_dilate(static_cast<uint8_t>(fOperator))
                   ? SkImageFilters::Dilate(r.x, r.y, in, crop) : SkImageFilters::Erode(r.x, r.y, in, crop);
}

bool SkSVGFeOffset::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setDx, SkSVGNumberType, "dx") || FE_PARSE(setDy, SkSVGNumberType, "dy");
}
sk_sp<SkImageFilter> SkSVGFeOffset::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const auto obb = ctx.transformForCurrentOBB(fctx.primitiveUnits()).scale;
    const auto d = skia_rs_svg_filters_resolve_offset_delta(this->getDx(), this->getDy(), obb.x, obb.y);
    return SkImageFilters::Offset(d.x, d.y, fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
                                  this->resolveFilterSubregion(ctx, fctx));
}

bool SkSVGFeTurbulence::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) || FE_PARSE(setNumOctaves, SkSVGIntegerType, "numOctaves") ||
           FE_PARSE(setSeed, SkSVGNumberType, "seed") ||
           FE_PARSE(setBaseFrequency, SkSVGFeTurbulenceBaseFrequency, "baseFrequency") ||
           FE_PARSE(setTurbulenceType, SkSVGFeTurbulenceType, "type");
}
sk_sp<SkImageFilter> SkSVGFeTurbulence::onMakeImageFilter(const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    auto s = skia_rs_svg_filters_turbulence_is_fractal_noise(static_cast<uint8_t>(fTurbulenceType.fType))
                     ? SkShaders::MakeFractalNoise(fBaseFrequency.freqX(), fBaseFrequency.freqY(), fNumOctaves, fSeed, nullptr)
                     : SkShaders::MakeTurbulence(fBaseFrequency.freqX(), fBaseFrequency.freqY(), fNumOctaves, fSeed, nullptr);
    return SkImageFilters::Shader(std::move(s), this->resolveFilterSubregion(ctx, fctx));
}

#undef FE_PARSE
#undef DEF_FE_ENUM
#undef DEF_FE_PAIR
