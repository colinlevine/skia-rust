/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge implementing all 17 SVG filter translation units in
// `modules/svg/src/SkSVGFe*.cpp`, `SkSVGFilter.cpp`, and `SkSVGFilterContext.cpp`
// by delegating logic to `skia-rs-svg-filters` via FFI.

#include "include/core/SkBlendMode.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkM44.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPoint3.h"
#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkShader.h"
#include "include/effects/SkColorMatrix.h"
#include "include/effects/SkImageFilters.h"
#include "include/effects/SkPerlinNoiseShader.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "modules/svg/include/SkSVGAttribute.h"
#include "modules/svg/include/SkSVGAttributeParser.h"
#include "modules/svg/include/SkSVGFe.h"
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
#include "modules/svg/include/SkSVGTypes.h"

#include <cstddef>
#include <cstdint>
#include <tuple>
#include <utility>
#include <vector>

namespace {

struct SkiaRsSvgFilterRect {
    float left;
    float top;
    float right;
    float bottom;
};

struct SkiaRsSvgFilterPoint3 {
    float x;
    float y;
    float z;
};

struct SkiaRsSvgFilterLength {
    float value;
    uint8_t unit;
};

enum : uint8_t {
    kFilterBlendModeSrcOver  = 0,
    kFilterBlendModeSrcIn    = 1,
    kFilterBlendModeSrcOut   = 2,
    kFilterBlendModeSrcATop  = 3,
    kFilterBlendModeXor      = 4,
    kFilterBlendModeMultiply = 5,
    kFilterBlendModeScreen   = 6,
    kFilterBlendModeDarken   = 7,
    kFilterBlendModeLighten  = 8,
};

enum : uint8_t {
    kCsConvNone         = 0,
    kCsConvSRgbToLinear = 1,
    kCsConvLinearToSRgb = 2,
};

enum : uint8_t {
    kSubregionLookupById                = 0,
    kSubregionLookupPreviousResult      = 1,
    kSubregionLookupFilterEffectsRegion = 2,
};

enum : uint8_t {
    kInputActionSourceGraphic  = 0,
    kInputActionSourceAlpha    = 1,
    kInputActionFillPaint      = 2,
    kInputActionStrokePaint    = 3,
    kInputActionReferenceById  = 4,
    kInputActionPreviousResult = 5,
    kInputActionUnhandled      = 6,
};

enum : uint8_t {
    kPaintShaderUseExisting               = 0,
    kPaintShaderUseExistingWithAlphaBlend = 1,
    kPaintShaderUseSolidColor             = 2,
};

static_assert(static_cast<uint8_t>(SkSVGColorspace::kAuto) == 0);
static_assert(static_cast<uint8_t>(SkSVGColorspace::kSRGB) == 1);
static_assert(static_cast<uint8_t>(SkSVGColorspace::kLinearRGB) == 2);

static_assert(static_cast<uint8_t>(SkSVGObjectBoundingBoxUnits::Type::kUserSpaceOnUse) == 0);
static_assert(static_cast<uint8_t>(SkSVGObjectBoundingBoxUnits::Type::kObjectBoundingBox) == 1);

static_assert(static_cast<uint8_t>(SkSVGFeInputType::Type::kSourceGraphic) == 0);
static_assert(static_cast<uint8_t>(SkSVGFeInputType::Type::kSourceAlpha) == 1);
static_assert(static_cast<uint8_t>(SkSVGFeInputType::Type::kBackgroundImage) == 2);
static_assert(static_cast<uint8_t>(SkSVGFeInputType::Type::kBackgroundAlpha) == 3);
static_assert(static_cast<uint8_t>(SkSVGFeInputType::Type::kFillPaint) == 4);
static_assert(static_cast<uint8_t>(SkSVGFeInputType::Type::kStrokePaint) == 5);
static_assert(static_cast<uint8_t>(SkSVGFeInputType::Type::kFilterPrimitiveReference) == 6);
static_assert(static_cast<uint8_t>(SkSVGFeInputType::Type::kUnspecified) == 7);

static_assert(static_cast<uint8_t>(SkSVGFeBlend::Mode::kNormal) == 0);
static_assert(static_cast<uint8_t>(SkSVGFeBlend::Mode::kMultiply) == 1);
static_assert(static_cast<uint8_t>(SkSVGFeBlend::Mode::kScreen) == 2);
static_assert(static_cast<uint8_t>(SkSVGFeBlend::Mode::kDarken) == 3);
static_assert(static_cast<uint8_t>(SkSVGFeBlend::Mode::kLighten) == 4);

static_assert(static_cast<uint8_t>(SkSVGFeColorMatrixType::kMatrix) == 0);
static_assert(static_cast<uint8_t>(SkSVGFeColorMatrixType::kSaturate) == 1);
static_assert(static_cast<uint8_t>(SkSVGFeColorMatrixType::kHueRotate) == 2);
static_assert(static_cast<uint8_t>(SkSVGFeColorMatrixType::kLuminanceToAlpha) == 3);

static_assert(static_cast<uint8_t>(SkSVGFeFuncType::kIdentity) == 0);
static_assert(static_cast<uint8_t>(SkSVGFeFuncType::kTable) == 1);
static_assert(static_cast<uint8_t>(SkSVGFeFuncType::kDiscrete) == 2);
static_assert(static_cast<uint8_t>(SkSVGFeFuncType::kLinear) == 3);
static_assert(static_cast<uint8_t>(SkSVGFeFuncType::kGamma) == 4);

static_assert(static_cast<uint8_t>(SkSVGFeCompositeOperator::kOver) == 0);
static_assert(static_cast<uint8_t>(SkSVGFeCompositeOperator::kIn) == 1);
static_assert(static_cast<uint8_t>(SkSVGFeCompositeOperator::kOut) == 2);
static_assert(static_cast<uint8_t>(SkSVGFeCompositeOperator::kAtop) == 3);
static_assert(static_cast<uint8_t>(SkSVGFeCompositeOperator::kXor) == 4);
static_assert(static_cast<uint8_t>(SkSVGFeCompositeOperator::kArithmetic) == 5);

static_assert(static_cast<uint8_t>(SkColorChannel::kR) == 0);
static_assert(static_cast<uint8_t>(SkColorChannel::kG) == 1);
static_assert(static_cast<uint8_t>(SkColorChannel::kB) == 2);
static_assert(static_cast<uint8_t>(SkColorChannel::kA) == 3);

static_assert(static_cast<uint8_t>(SkSVGFeMorphology::Operator::kErode) == 0);
static_assert(static_cast<uint8_t>(SkSVGFeMorphology::Operator::kDilate) == 1);

static_assert(static_cast<uint8_t>(SkSVGFeTurbulenceType::Type::kFractalNoise) == 0);
static_assert(static_cast<uint8_t>(SkSVGFeTurbulenceType::Type::kTurbulence) == 1);

extern "C" {

void skia_rs_svg_filters_resolve_boundary_lengths(
        bool has_x, SkiaRsSvgFilterLength x,
        bool has_y, SkiaRsSvgFilterLength y,
        bool has_w, SkiaRsSvgFilterLength w,
        bool has_h, SkiaRsSvgFilterLength h,
        SkiaRsSvgFilterLength* out_x,
        SkiaRsSvgFilterLength* out_y,
        SkiaRsSvgFilterLength* out_w,
        SkiaRsSvgFilterLength* out_h);

SkiaRsSvgFilterRect skia_rs_svg_filters_resolve_subregion(
        SkiaRsSvgFilterRect filter_effects_region,
        const uint8_t* kinds_ptr,
        const SkiaRsSvgFilterRect* subregions_ptr,
        size_t count,
        bool previous_result_is_source_graphic,
        SkiaRsSvgFilterRect boundaries,
        bool has_x,
        bool has_y,
        bool has_width,
        bool has_height);

uint8_t skia_rs_svg_filters_resolve_fe_colorspace(uint8_t inherited);
bool skia_rs_svg_filters_needs_final_linear_to_srgb(uint8_t final_cs);
uint8_t skia_rs_svg_filters_colorspace_conversion(uint8_t src, uint8_t dst);
uint8_t skia_rs_svg_filters_subregion_lookup_kind(uint8_t input_kind);
uint8_t skia_rs_svg_filters_resolve_input_action(uint8_t input_kind);
void skia_rs_svg_filters_source_alpha_matrix(float* out_mat);
uint8_t skia_rs_svg_filters_paint_shader_base(bool has_shader, float alpha);

uint8_t skia_rs_svg_filters_blend_mode_for_fe_blend(uint8_t mode);
void skia_rs_svg_filters_make_color_matrix(
        uint8_t matrix_type, const float* values_ptr, size_t count, float* out_mat);
void skia_rs_svg_filters_make_saturate(float s, float* out_mat);
void skia_rs_svg_filters_make_hue_rotate(float degrees, float* out_mat);
void skia_rs_svg_filters_make_luminance_to_alpha(float* out_mat);
bool skia_rs_svg_filters_compute_fe_func_table(
        uint8_t func_type,
        float slope,
        float intercept,
        float amplitude,
        float exponent,
        float offset,
        const float* table_values_ptr,
        size_t table_count,
        uint8_t* out_lut);
uint8_t skia_rs_svg_filters_blend_mode_for_fe_composite(uint8_t op);
bool skia_rs_svg_filters_is_arithmetic_composite(uint8_t op);
float skia_rs_svg_filters_resolve_displacement_scale(
        float scale, uint8_t primitive_units, float obb_scale_x, float obb_scale_y);
uint32_t skia_rs_svg_filters_resolve_flood_color(
        bool has_color, bool has_opacity, uint32_t resolved_color, float flood_opacity);
void skia_rs_svg_filters_resolve_blur_sigma(
        float std_dev_x, float std_dev_y,
        float obb_scale_x, float obb_scale_y,
        float* out_x, float* out_y);
SkiaRsSvgFilterPoint3 skia_rs_svg_filters_compute_distant_light_direction(
        float azimuth_deg, float elevation_deg);
uint32_t skia_rs_svg_filters_resolve_lighting_color(bool has_color, uint32_t resolved_color);
SkiaRsSvgFilterPoint3 skia_rs_svg_filters_resolve_lighting_xyz(
        float x, float y, float z,
        float obb_scale_x, float obb_scale_y,
        float obb_offset_x, float obb_offset_y);
float skia_rs_svg_filters_spot_light_cutoff_angle(bool has_angle, float angle);
void skia_rs_svg_filters_resolve_morphology_radius(
        float rx, float ry,
        float obb_scale_x, float obb_scale_y,
        float* out_x, float* out_y);
bool skia_rs_svg_filters_morphology_is_dilate(uint8_t op);
void skia_rs_svg_filters_resolve_offset_delta(
        float dx, float dy,
        float obb_scale_x, float obb_scale_y,
        float* out_x, float* out_y);
bool skia_rs_svg_filters_turbulence_is_fractal_noise(uint8_t ty);

bool skia_rs_svg_filters_parse_fe_input_type(
        const uint8_t* ptr, size_t len, uint8_t* out_kind, size_t* out_ref_len,
        size_t* out_consumed);
bool skia_rs_svg_filters_parse_fe_blend_mode(
        const uint8_t* ptr, size_t len, uint8_t* out_mode, size_t* out_consumed);
bool skia_rs_svg_filters_parse_fe_color_matrix_type(
        const uint8_t* ptr, size_t len, uint8_t* out_type, size_t* out_consumed);
bool skia_rs_svg_filters_parse_fe_func_type(
        const uint8_t* ptr, size_t len, uint8_t* out_type, size_t* out_consumed);
bool skia_rs_svg_filters_parse_fe_composite_operator(
        const uint8_t* ptr, size_t len, uint8_t* out_op, size_t* out_consumed);
bool skia_rs_svg_filters_parse_fe_channel_selector(
        const uint8_t* ptr, size_t len, uint8_t* out_ch, size_t* out_consumed);
bool skia_rs_svg_filters_parse_fe_morphology_operator(
        const uint8_t* ptr, size_t len, uint8_t* out_op, size_t* out_consumed);
bool skia_rs_svg_filters_parse_fe_turbulence_type(
        const uint8_t* ptr, size_t len, uint8_t* out_type, size_t* out_consumed);
bool skia_rs_svg_filters_parse_fe_turbulence_base_frequency(
        const uint8_t* ptr, size_t len, float* out_fx, float* out_fy, size_t* out_consumed);
bool skia_rs_svg_filters_parse_number_pair(
        const uint8_t* ptr, size_t len, float* out_x, float* out_y, size_t* out_consumed);

}  // extern "C"

inline SkiaRsSvgFilterRect to_ffi_rect(const SkRect& r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline SkRect from_ffi_rect(SkiaRsSvgFilterRect r) {
    return SkRect::MakeLTRB(r.left, r.top, r.right, r.bottom);
}

inline SkPoint3 from_ffi_point3(SkiaRsSvgFilterPoint3 p) {
    return SkPoint3::Make(p.x, p.y, p.z);
}

inline SkiaRsSvgFilterLength to_ffi_length(const SkSVGLength& l) {
    return {l.value(), static_cast<uint8_t>(l.unit())};
}

inline SkSVGLength from_ffi_length(SkiaRsSvgFilterLength l) {
    return SkSVGLength(l.value, static_cast<SkSVGLength::Unit>(l.unit));
}

inline SkBlendMode to_sk_blend_mode(uint8_t m) {
    switch (m) {
        case kFilterBlendModeSrcOver:  return SkBlendMode::kSrcOver;
        case kFilterBlendModeSrcIn:    return SkBlendMode::kSrcIn;
        case kFilterBlendModeSrcOut:   return SkBlendMode::kSrcOut;
        case kFilterBlendModeSrcATop:  return SkBlendMode::kSrcATop;
        case kFilterBlendModeXor:      return SkBlendMode::kXor;
        case kFilterBlendModeMultiply: return SkBlendMode::kMultiply;
        case kFilterBlendModeScreen:   return SkBlendMode::kScreen;
        case kFilterBlendModeDarken:   return SkBlendMode::kDarken;
        case kFilterBlendModeLighten:  return SkBlendMode::kLighten;
    }
    SkUNREACHABLE;
}

sk_sp<SkImageFilter> convert_filter_colorspace(sk_sp<SkImageFilter>&& input,
                                               SkSVGColorspace src,
                                               SkSVGColorspace dst) {
    const uint8_t conv = skia_rs_svg_filters_colorspace_conversion(
            static_cast<uint8_t>(src), static_cast<uint8_t>(dst));
    switch (conv) {
        case kCsConvNone:
            return std::move(input);
        case kCsConvSRgbToLinear:
            return SkImageFilters::ColorFilter(SkColorFilters::SRGBToLinearGamma(), input);
        case kCsConvLinearToSRgb:
            SkASSERT(src == SkSVGColorspace::kLinearRGB && dst == SkSVGColorspace::kSRGB);
            return SkImageFilters::ColorFilter(SkColorFilters::LinearToSRGBGamma(), input);
    }
    SkUNREACHABLE;
}

sk_sp<SkShader> paint_as_shader(const SkPaint& paint) {
    sk_sp<SkShader> shader = paint.refShader();
    auto color = paint.getColor4f();
    const uint8_t action = skia_rs_svg_filters_paint_shader_base(shader != nullptr, color.fA);
    if (action == kPaintShaderUseExistingWithAlphaBlend) {
        shader = shader->makeWithColorFilter(
                SkColorFilters::Blend(color, /*colorSpace=*/nullptr, SkBlendMode::kDstIn));
    } else if (action == kPaintShaderUseSolidColor) {
        shader = SkShaders::Color(color, /*colorSpace=*/nullptr);
    }
    if (paint.getColorFilter()) {
        shader = shader->makeWithColorFilter(paint.refColorFilter());
    }
    return shader;
}

}  // namespace

// ============================================================================
// SkSVGFe.cpp
// ============================================================================

sk_sp<SkImageFilter> SkSVGFe::makeImageFilter(const SkSVGRenderContext& ctx,
                                              const SkSVGFilterContext& fctx) const {
    return this->onMakeImageFilter(ctx, fctx);
}

SkRect SkSVGFe::resolveBoundaries(const SkSVGRenderContext& ctx,
                                  const SkSVGFilterContext& fctx) const {
    SkiaRsSvgFilterLength rx{}, ry{}, rw{}, rh{};
    skia_rs_svg_filters_resolve_boundary_lengths(
            fX.has_value(), fX.has_value() ? to_ffi_length(*fX) : SkiaRsSvgFilterLength{},
            fY.has_value(), fY.has_value() ? to_ffi_length(*fY) : SkiaRsSvgFilterLength{},
            fWidth.has_value(), fWidth.has_value() ? to_ffi_length(*fWidth) : SkiaRsSvgFilterLength{},
            fHeight.has_value(), fHeight.has_value() ? to_ffi_length(*fHeight) : SkiaRsSvgFilterLength{},
            &rx, &ry, &rw, &rh);

    return ctx.resolveOBBRect(from_ffi_length(rx),
                              from_ffi_length(ry),
                              from_ffi_length(rw),
                              from_ffi_length(rh),
                              fctx.primitiveUnits());
}

SkRect SkSVGFe::resolveFilterSubregion(const SkSVGRenderContext& ctx,
                                       const SkSVGFilterContext& fctx) const {
    const std::vector<SkSVGFeInputType> inputs = this->getInputs();
    skia_private::STArray<8, uint8_t> kinds;
    skia_private::STArray<8, SkiaRsSvgFilterRect> subregions;
    kinds.reserve(inputs.size());
    subregions.reserve(inputs.size());
    for (const auto& in : inputs) {
        kinds.push_back(static_cast<uint8_t>(in.type()));
        subregions.push_back(to_ffi_rect(fctx.filterPrimitiveSubregion(in)));
    }

    const SkRect boundaries = this->resolveBoundaries(ctx, fctx);
    const SkiaRsSvgFilterRect res = skia_rs_svg_filters_resolve_subregion(
            to_ffi_rect(fctx.filterEffectsRegion()),
            kinds.data(),
            subregions.data(),
            inputs.size(),
            fctx.previousResultIsSourceGraphic(),
            to_ffi_rect(boundaries),
            fX.has_value(),
            fY.has_value(),
            fWidth.has_value(),
            fHeight.has_value());
    return from_ffi_rect(res);
}

SkSVGColorspace SkSVGFe::resolveColorspace(const SkSVGRenderContext& ctx,
                                           const SkSVGFilterContext&) const {
    const SkSVGColorspace cs = *ctx.presentationContext().fInherited.fColorInterpolationFilters;
    return static_cast<SkSVGColorspace>(
            skia_rs_svg_filters_resolve_fe_colorspace(static_cast<uint8_t>(cs)));
}

void SkSVGFe::applyProperties(SkSVGRenderContext* ctx) const {
    this->onPrepareToRender(ctx);
}

bool SkSVGFe::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setIn(SkSVGAttributeParser::parse<SkSVGFeInputType>("in", name, value)) ||
           this->setResult(SkSVGAttributeParser::parse<SkSVGStringType>("result", name, value)) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGLength>("x", name, value)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGLength>("y", name, value)) ||
           this->setWidth(SkSVGAttributeParser::parse<SkSVGLength>("width", name, value)) ||
           this->setHeight(SkSVGAttributeParser::parse<SkSVGLength>("height", name, value));
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFeInputType* type) {
    const char* start = fCurPos;
    uint8_t kind = 0;
    size_t refLen = 0;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_input_type(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &kind,
            &refLen,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        const auto t = static_cast<SkSVGFeInputType::Type>(kind);
        if (t == SkSVGFeInputType::Type::kFilterPrimitiveReference) {
            *type = SkSVGFeInputType(SkSVGStringType(start, refLen));
        } else {
            *type = SkSVGFeInputType(t);
        }
    }
    return ok;
}

// ============================================================================
// SkSVGFilter.cpp
// ============================================================================

bool SkSVGFilter::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGLength>("x", name, value)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGLength>("y", name, value)) ||
           this->setWidth(SkSVGAttributeParser::parse<SkSVGLength>("width", name, value)) ||
           this->setHeight(SkSVGAttributeParser::parse<SkSVGLength>("height", name, value)) ||
           this->setFilterUnits(SkSVGAttributeParser::parse<SkSVGObjectBoundingBoxUnits>(
                   "filterUnits", name, value)) ||
           this->setPrimitiveUnits(SkSVGAttributeParser::parse<SkSVGObjectBoundingBoxUnits>(
                   "primitiveUnits", name, value));
}

void SkSVGFilter::applyProperties(SkSVGRenderContext* ctx) const {
    this->onPrepareToRender(ctx);
}

sk_sp<SkImageFilter> SkSVGFilter::buildFilterDAG(const SkSVGRenderContext& ctx) const {
    sk_sp<SkImageFilter> filter;
    SkSVGFilterContext fctx(ctx.resolveOBBRect(fX, fY, fWidth, fHeight, fFilterUnits),
                            fPrimitiveUnits);
    SkSVGRenderContext localCtx(ctx);
    this->applyProperties(&localCtx);
    SkSVGColorspace cs = SkSVGColorspace::kSRGB;
    for (const auto& child : fChildren) {
        if (!SkSVGFe::IsFilterEffect(child)) {
            continue;
        }

        const auto& feNode = static_cast<const SkSVGFe&>(*child);
        const auto& feResultType = feNode.getResult();

        SkSVGRenderContext localChildCtx(localCtx);
        feNode.applyProperties(&localChildCtx);

        const SkRect filterSubregion = feNode.resolveFilterSubregion(localChildCtx, fctx);
        cs = feNode.resolveColorspace(localChildCtx, fctx);
        filter = feNode.makeImageFilter(localChildCtx, fctx);

        if (!feResultType.isEmpty()) {
            fctx.registerResult(feResultType, filter, filterSubregion, cs);
        }

        fctx.setPreviousResult(filter, filterSubregion, cs);
    }

    if (skia_rs_svg_filters_needs_final_linear_to_srgb(static_cast<uint8_t>(cs))) {
        filter = SkImageFilters::ColorFilter(SkColorFilters::LinearToSRGBGamma(), filter);
    }

    return filter;
}

// ============================================================================
// SkSVGFilterContext.cpp
// ============================================================================

const SkSVGFilterContext::Result* SkSVGFilterContext::findResultById(
        const SkSVGStringType& id) const {
    return fResults.find(id);
}

const SkRect& SkSVGFilterContext::filterPrimitiveSubregion(const SkSVGFeInputType& input) const {
    const Result* res = nullptr;
    const uint8_t lookup =
            skia_rs_svg_filters_subregion_lookup_kind(static_cast<uint8_t>(input.type()));
    if (lookup == kSubregionLookupById) {
        res = fResults.find(input.id());
    } else if (lookup == kSubregionLookupPreviousResult) {
        res = &fPreviousResult;
    }
    return res ? res->fFilterSubregion : fFilterEffectsRegion;
}

void SkSVGFilterContext::registerResult(const SkSVGStringType& id,
                                        const sk_sp<SkImageFilter>& result,
                                        const SkRect& subregion,
                                        SkSVGColorspace resultColorspace) {
    SkASSERT(!id.isEmpty());
    fResults[id] = {result, subregion, resultColorspace};
}

void SkSVGFilterContext::setPreviousResult(const sk_sp<SkImageFilter>& result,
                                           const SkRect& subregion,
                                           SkSVGColorspace resultColorspace) {
    fPreviousResult = {result, subregion, resultColorspace};
}

bool SkSVGFilterContext::previousResultIsSourceGraphic() const {
    return fPreviousResult.fImageFilter == nullptr;
}

std::tuple<sk_sp<SkImageFilter>, SkSVGColorspace> SkSVGFilterContext::getInput(
        const SkSVGRenderContext& ctx, const SkSVGFeInputType& inputType) const {
    SkSVGColorspace inputCS = SkSVGColorspace::kSRGB;
    sk_sp<SkImageFilter> result;
    const uint8_t action =
            skia_rs_svg_filters_resolve_input_action(static_cast<uint8_t>(inputType.type()));
    switch (action) {
        case kInputActionSourceAlpha: {
            float mat[20];
            skia_rs_svg_filters_source_alpha_matrix(mat);
            SkColorMatrix m;
            m.setRowMajor(mat);
            result = SkImageFilters::ColorFilter(SkColorFilters::Matrix(m), nullptr);
            break;
        }
        case kInputActionSourceGraphic:
            break;
        case kInputActionFillPaint: {
            const auto& fillPaint = ctx.fillPaint();
            if (fillPaint.has_value()) {
                auto dither = fillPaint->isDither() ? SkImageFilters::Dither::kYes
                                                    : SkImageFilters::Dither::kNo;
                result = SkImageFilters::Shader(paint_as_shader(*fillPaint), dither);
            }
            break;
        }
        case kInputActionStrokePaint: {
            const auto& strokePaint = ctx.strokePaint();
            if (strokePaint.has_value()) {
                auto dither = strokePaint->isDither() ? SkImageFilters::Dither::kYes
                                                      : SkImageFilters::Dither::kNo;
                result = SkImageFilters::Shader(paint_as_shader(*strokePaint), dither);
            }
            break;
        }
        case kInputActionReferenceById: {
            const Result* res = findResultById(inputType.id());
            if (res) {
                result = res->fImageFilter;
                inputCS = res->fColorspace;
            }
            break;
        }
        case kInputActionPreviousResult: {
            result = fPreviousResult.fImageFilter;
            inputCS = fPreviousResult.fColorspace;
            break;
        }
        default:
            SkDEBUGF("unhandled filter input type %d\n", (int)inputType.type());
            break;
    }

    return {result, inputCS};
}

SkSVGColorspace SkSVGFilterContext::resolveInputColorspace(
        const SkSVGRenderContext& ctx, const SkSVGFeInputType& inputType) const {
    return std::get<1>(this->getInput(ctx, inputType));
}

sk_sp<SkImageFilter> SkSVGFilterContext::resolveInput(const SkSVGRenderContext& ctx,
                                                      const SkSVGFeInputType& inputType) const {
    return std::get<0>(this->getInput(ctx, inputType));
}

sk_sp<SkImageFilter> SkSVGFilterContext::resolveInput(const SkSVGRenderContext& ctx,
                                                      const SkSVGFeInputType& inputType,
                                                      SkSVGColorspace colorspace) const {
    auto [result, inputCS] = this->getInput(ctx, inputType);
    return convert_filter_colorspace(std::move(result), inputCS, colorspace);
}

// ============================================================================
// SkSVGFeBlend.cpp
// ============================================================================

bool SkSVGFeBlend::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setIn2(SkSVGAttributeParser::parse<SkSVGFeInputType>("in2", name, value)) ||
           this->setMode(SkSVGAttributeParser::parse<SkSVGFeBlend::Mode>("mode", name, value));
}

sk_sp<SkImageFilter> SkSVGFeBlend::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                     const SkSVGFilterContext& fctx) const {
    const SkRect cropRect = this->resolveFilterSubregion(ctx, fctx);
    const SkBlendMode blendMode = to_sk_blend_mode(
            skia_rs_svg_filters_blend_mode_for_fe_blend(static_cast<uint8_t>(this->getMode())));
    const SkSVGColorspace colorspace = this->resolveColorspace(ctx, fctx);
    const sk_sp<SkImageFilter> background = fctx.resolveInput(ctx, fIn2, colorspace);
    const sk_sp<SkImageFilter> foreground = fctx.resolveInput(ctx, this->getIn(), colorspace);
    return SkImageFilters::Blend(blendMode, background, foreground, cropRect);
}

template <>
bool SkSVGAttributeParser::parse<SkSVGFeBlend::Mode>(SkSVGFeBlend::Mode* mode) {
    uint8_t v = 0;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_blend_mode(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *mode = static_cast<SkSVGFeBlend::Mode>(v);
    }
    return ok;
}

// ============================================================================
// SkSVGFeColorMatrix.cpp
// ============================================================================

bool SkSVGFeColorMatrix::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setType(
                   SkSVGAttributeParser::parse<SkSVGFeColorMatrixType>("type", name, value)) ||
           this->setValues(
                   SkSVGAttributeParser::parse<SkSVGFeColorMatrixValues>("values", name, value));
}

SkColorMatrix SkSVGFeColorMatrix::makeMatrixForType() const {
    float mat[20];
    skia_rs_svg_filters_make_color_matrix(
            static_cast<uint8_t>(fType), fValues.data(), fValues.size(), mat);
    SkColorMatrix m;
    m.setRowMajor(mat);
    return m;
}

SkColorMatrix SkSVGFeColorMatrix::MakeSaturate(SkSVGNumberType s) {
    float mat[20];
    skia_rs_svg_filters_make_saturate(s, mat);
    SkColorMatrix m;
    m.setRowMajor(mat);
    return m;
}

SkColorMatrix SkSVGFeColorMatrix::MakeHueRotate(SkSVGNumberType degrees) {
    float mat[20];
    skia_rs_svg_filters_make_hue_rotate(degrees, mat);
    SkColorMatrix m;
    m.setRowMajor(mat);
    return m;
}

SkColorMatrix SkSVGFeColorMatrix::MakeLuminanceToAlpha() {
    float mat[20];
    skia_rs_svg_filters_make_luminance_to_alpha(mat);
    SkColorMatrix m;
    m.setRowMajor(mat);
    return m;
}

sk_sp<SkImageFilter> SkSVGFeColorMatrix::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                           const SkSVGFilterContext& fctx) const {
    return SkImageFilters::ColorFilter(
            SkColorFilters::Matrix(makeMatrixForType()),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
            this->resolveFilterSubregion(ctx, fctx));
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFeColorMatrixType* type) {
    uint8_t v = 0;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_color_matrix_type(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *type = static_cast<SkSVGFeColorMatrixType>(v);
    }
    return ok;
}

// ============================================================================
// SkSVGFeComponentTransfer.cpp
// ============================================================================

sk_sp<SkImageFilter> SkSVGFeComponentTransfer::onMakeImageFilter(
        const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    std::vector<uint8_t> a_tbl, b_tbl, g_tbl, r_tbl;

    for (const auto& child : fChildren) {
        switch (child->tag()) {
            case SkSVGTag::kFeFuncA:
                a_tbl = static_cast<const SkSVGFeFunc*>(child.get())->getTable();
                break;
            case SkSVGTag::kFeFuncB:
                b_tbl = static_cast<const SkSVGFeFunc*>(child.get())->getTable();
                break;
            case SkSVGTag::kFeFuncG:
                g_tbl = static_cast<const SkSVGFeFunc*>(child.get())->getTable();
                break;
            case SkSVGTag::kFeFuncR:
                r_tbl = static_cast<const SkSVGFeFunc*>(child.get())->getTable();
                break;
            default:
                break;
        }
    }
    SkASSERT(a_tbl.empty() || a_tbl.size() == 256);
    SkASSERT(b_tbl.empty() || b_tbl.size() == 256);
    SkASSERT(g_tbl.empty() || g_tbl.size() == 256);
    SkASSERT(r_tbl.empty() || r_tbl.size() == 256);

    const SkRect cropRect = this->resolveFilterSubregion(ctx, fctx);
    const sk_sp<SkImageFilter> input =
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx));

    const auto cf = SkColorFilters::TableARGB(a_tbl.empty() ? nullptr : a_tbl.data(),
                                              r_tbl.empty() ? nullptr : r_tbl.data(),
                                              g_tbl.empty() ? nullptr : g_tbl.data(),
                                              b_tbl.empty() ? nullptr : b_tbl.data());

    return SkImageFilters::ColorFilter(std::move(cf), std::move(input), cropRect);
}

std::vector<uint8_t> SkSVGFeFunc::getTable() const {
    std::vector<uint8_t> tbl(256);
    const auto& vals = this->getTableValues();
    const bool hasTable = skia_rs_svg_filters_compute_fe_func_table(
            static_cast<uint8_t>(this->getType()),
            this->getSlope(),
            this->getIntercept(),
            this->getAmplitude(),
            this->getExponent(),
            this->getOffset(),
            vals.data(),
            vals.size(),
            tbl.data());
    if (!hasTable) {
        return {};
    }
    return tbl;
}

bool SkSVGFeFunc::parseAndSetAttribute(const char* name, const char* val) {
    return INHERITED::parseAndSetAttribute(name, val) ||
           this->setAmplitude(SkSVGAttributeParser::parse<SkSVGNumberType>("amplitude", name, val)) ||
           this->setExponent(SkSVGAttributeParser::parse<SkSVGNumberType>("exponent", name, val)) ||
           this->setIntercept(SkSVGAttributeParser::parse<SkSVGNumberType>("intercept", name, val)) ||
           this->setOffset(SkSVGAttributeParser::parse<SkSVGNumberType>("offset", name, val)) ||
           this->setSlope(SkSVGAttributeParser::parse<SkSVGNumberType>("slope", name, val)) ||
           this->setTableValues(
                   SkSVGAttributeParser::parse<std::vector<SkSVGNumberType>>("tableValues", name, val)) ||
           this->setType(SkSVGAttributeParser::parse<SkSVGFeFuncType>("type", name, val));
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFeFuncType* type) {
    uint8_t v = 0;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_func_type(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *type = static_cast<SkSVGFeFuncType>(v);
    }
    return ok;
}

// ============================================================================
// SkSVGFeComposite.cpp
// ============================================================================

bool SkSVGFeComposite::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setIn2(SkSVGAttributeParser::parse<SkSVGFeInputType>("in2", name, value)) ||
           this->setK1(SkSVGAttributeParser::parse<SkSVGNumberType>("k1", name, value)) ||
           this->setK2(SkSVGAttributeParser::parse<SkSVGNumberType>("k2", name, value)) ||
           this->setK3(SkSVGAttributeParser::parse<SkSVGNumberType>("k3", name, value)) ||
           this->setK4(SkSVGAttributeParser::parse<SkSVGNumberType>("k4", name, value)) ||
           this->setOperator(
                   SkSVGAttributeParser::parse<SkSVGFeCompositeOperator>("operator", name, value));
}

SkBlendMode SkSVGFeComposite::BlendModeForOperator(SkSVGFeCompositeOperator op) {
    if (op == SkSVGFeCompositeOperator::kArithmetic) {
        SkASSERT(false);
    }
    return to_sk_blend_mode(
            skia_rs_svg_filters_blend_mode_for_fe_composite(static_cast<uint8_t>(op)));
}

sk_sp<SkImageFilter> SkSVGFeComposite::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                         const SkSVGFilterContext& fctx) const {
    const SkRect cropRect = this->resolveFilterSubregion(ctx, fctx);
    const SkSVGColorspace colorspace = this->resolveColorspace(ctx, fctx);
    const sk_sp<SkImageFilter> background = fctx.resolveInput(ctx, fIn2, colorspace);
    const sk_sp<SkImageFilter> foreground = fctx.resolveInput(ctx, this->getIn(), colorspace);
    if (skia_rs_svg_filters_is_arithmetic_composite(static_cast<uint8_t>(fOperator))) {
        constexpr bool enforcePMColor = true;
        return SkImageFilters::Arithmetic(
                fK1, fK2, fK3, fK4, enforcePMColor, background, foreground, cropRect);
    } else {
        return SkImageFilters::Blend(
                BlendModeForOperator(fOperator), background, foreground, cropRect);
    }
}

template <>
bool SkSVGAttributeParser::parse(SkSVGFeCompositeOperator* op) {
    uint8_t v = 0;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_composite_operator(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *op = static_cast<SkSVGFeCompositeOperator>(v);
    }
    return ok;
}

// ============================================================================
// SkSVGFeDisplacementMap.cpp
// ============================================================================

bool SkSVGFeDisplacementMap::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setIn2(SkSVGAttributeParser::parse<SkSVGFeInputType>("in2", name, value)) ||
           this->setXChannelSelector(
                   SkSVGAttributeParser::parse<SkSVGFeDisplacementMap::ChannelSelector>(
                           "xChannelSelector", name, value)) ||
           this->setYChannelSelector(
                   SkSVGAttributeParser::parse<SkSVGFeDisplacementMap::ChannelSelector>(
                           "yChannelSelector", name, value)) ||
           this->setScale(SkSVGAttributeParser::parse<SkSVGNumberType>("scale", name, value));
}

sk_sp<SkImageFilter> SkSVGFeDisplacementMap::onMakeImageFilter(
        const SkSVGRenderContext& ctx, const SkSVGFilterContext& fctx) const {
    const SkRect cropRect = this->resolveFilterSubregion(ctx, fctx);
    const SkSVGColorspace colorspace = this->resolveColorspace(ctx, fctx);

    sk_sp<SkImageFilter> in = fctx.resolveInput(ctx, this->getIn());
    sk_sp<SkImageFilter> in2 = fctx.resolveInput(ctx, this->getIn2(), colorspace);

    const auto obbt = ctx.transformForCurrentOBB(fctx.primitiveUnits());
    const SkScalar scale = skia_rs_svg_filters_resolve_displacement_scale(
            fScale,
            static_cast<uint8_t>(fctx.primitiveUnits().type()),
            obbt.scale.x,
            obbt.scale.y);

    return SkImageFilters::DisplacementMap(
            fXChannelSelector, fYChannelSelector, scale, in2, in, cropRect);
}

SkSVGColorspace SkSVGFeDisplacementMap::resolveColorspace(const SkSVGRenderContext& ctx,
                                                          const SkSVGFilterContext& fctx) const {
    return fctx.resolveInputColorspace(ctx, this->getIn());
}

template <>
bool SkSVGAttributeParser::parse<SkSVGFeDisplacementMap::ChannelSelector>(
        SkSVGFeDisplacementMap::ChannelSelector* channel) {
    uint8_t v = 0;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_channel_selector(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *channel = static_cast<SkSVGFeDisplacementMap::ChannelSelector>(v);
    }
    return ok;
}

// ============================================================================
// SkSVGFeFlood.cpp
// ============================================================================

SkColor SkSVGFeFlood::resolveFloodColor(const SkSVGRenderContext& ctx) const {
    const auto floodColor = this->getFloodColor();
    const auto floodOpacity = this->getFloodOpacity();
    if (!floodColor.isValue() || !floodOpacity.isValue()) {
        SkDEBUGF("unhandled: flood-color or flood-opacity has no value\n");
        return skia_rs_svg_filters_resolve_flood_color(false, false, 0, 0.0f);
    }

    const SkColor color = ctx.resolveSvgColor(*floodColor);
    return skia_rs_svg_filters_resolve_flood_color(true, true, color, *floodOpacity);
}

sk_sp<SkImageFilter> SkSVGFeFlood::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                     const SkSVGFilterContext& fctx) const {
    return SkImageFilters::Shader(SkShaders::Color(resolveFloodColor(ctx)),
                                  this->resolveFilterSubregion(ctx, fctx));
}

// ============================================================================
// SkSVGFeGaussianBlur.cpp
// ============================================================================

bool SkSVGFeGaussianBlur::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setStdDeviation(SkSVGAttributeParser::parse<SkSVGFeGaussianBlur::StdDeviation>(
                   "stdDeviation", name, value));
}

sk_sp<SkImageFilter> SkSVGFeGaussianBlur::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                            const SkSVGFilterContext& fctx) const {
    const auto obbScale = ctx.transformForCurrentOBB(fctx.primitiveUnits()).scale;
    float sx = 0.0f, sy = 0.0f;
    skia_rs_svg_filters_resolve_blur_sigma(
            fStdDeviation.fX, fStdDeviation.fY, obbScale.x, obbScale.y, &sx, &sy);

    return SkImageFilters::Blur(
            sx, sy,
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
            this->resolveFilterSubregion(ctx, fctx));
}

template <>
bool SkSVGAttributeParser::parse<SkSVGFeGaussianBlur::StdDeviation>(
        SkSVGFeGaussianBlur::StdDeviation* stdDeviation) {
    float x = 0.0f, y = 0.0f;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_number_pair(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &x,
            &y,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        stdDeviation->fX = x;
        stdDeviation->fY = y;
    }
    return ok;
}

// ============================================================================
// SkSVGFeImage.cpp
// ============================================================================

bool SkSVGFeImage::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setHref(SkSVGAttributeParser::parse<SkSVGIRI>("xlink:href", n, v)) ||
           this->setPreserveAspectRatio(SkSVGAttributeParser::parse<SkSVGPreserveAspectRatio>(
                   "preserveAspectRatio", n, v));
}

sk_sp<SkImageFilter> SkSVGFeImage::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                     const SkSVGFilterContext& fctx) const {
    const SkRect viewport = this->resolveFilterSubregion(ctx, fctx);
    const auto imgInfo =
            SkSVGImage::LoadImage(ctx.resourceProvider(), fHref, viewport, fPreserveAspectRatio);
    if (!imgInfo.fImage) {
        return nullptr;
    }

    const SkRect srcRect = SkRect::Make(imgInfo.fImage->bounds());
    const SkRect& dstRect = imgInfo.fDst;
    auto imgfilt = SkImageFilters::Image(imgInfo.fImage, srcRect, dstRect,
                                         SkSamplingOptions(SkFilterMode::kLinear,
                                                           SkMipmapMode::kNearest));

    return SkImageFilters::Merge(&imgfilt, 1, fctx.filterEffectsRegion());
}

// ============================================================================
// SkSVGFeLightSource.cpp
// ============================================================================

SkPoint3 SkSVGFeDistantLight::computeDirection() const {
    return from_ffi_point3(
            skia_rs_svg_filters_compute_distant_light_direction(fAzimuth, fElevation));
}

bool SkSVGFeDistantLight::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setAzimuth(SkSVGAttributeParser::parse<SkSVGNumberType>("azimuth", n, v)) ||
           this->setElevation(SkSVGAttributeParser::parse<SkSVGNumberType>("elevation", n, v));
}

bool SkSVGFePointLight::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGNumberType>("x", n, v)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGNumberType>("y", n, v)) ||
           this->setZ(SkSVGAttributeParser::parse<SkSVGNumberType>("z", n, v));
}

bool SkSVGFeSpotLight::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setX(SkSVGAttributeParser::parse<SkSVGNumberType>("x", n, v)) ||
           this->setY(SkSVGAttributeParser::parse<SkSVGNumberType>("y", n, v)) ||
           this->setZ(SkSVGAttributeParser::parse<SkSVGNumberType>("z", n, v)) ||
           this->setPointsAtX(SkSVGAttributeParser::parse<SkSVGNumberType>("pointsAtX", n, v)) ||
           this->setPointsAtY(SkSVGAttributeParser::parse<SkSVGNumberType>("pointsAtY", n, v)) ||
           this->setPointsAtZ(SkSVGAttributeParser::parse<SkSVGNumberType>("pointsAtZ", n, v)) ||
           this->setSpecularExponent(
                   SkSVGAttributeParser::parse<SkSVGNumberType>("specularExponent", n, v)) ||
           this->setLimitingConeAngle(
                   SkSVGAttributeParser::parse<SkSVGNumberType>("limitingConeAngle", n, v));
}

// ============================================================================
// SkSVGFeLighting.cpp
// ============================================================================

bool SkSVGFeLighting::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setSurfaceScale(
                   SkSVGAttributeParser::parse<SkSVGNumberType>("surfaceScale", n, v)) ||
           this->setKernelUnitLength(SkSVGAttributeParser::parse<SkSVGFeLighting::KernelUnitLength>(
                   "kernelUnitLength", n, v));
}

template <>
bool SkSVGAttributeParser::parse<SkSVGFeLighting::KernelUnitLength>(
        SkSVGFeLighting::KernelUnitLength* kernelUnitLength) {
    float dx = 0.0f, dy = 0.0f;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_number_pair(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &dx,
            &dy,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        kernelUnitLength->fDx = dx;
        kernelUnitLength->fDy = dy;
    }
    return ok;
}

sk_sp<SkImageFilter> SkSVGFeLighting::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                        const SkSVGFilterContext& fctx) const {
    for (const auto& child : fChildren) {
        switch (child->tag()) {
            case SkSVGTag::kFeDistantLight:
                return this->makeDistantLight(
                        ctx, fctx, static_cast<const SkSVGFeDistantLight*>(child.get()));
            case SkSVGTag::kFePointLight:
                return this->makePointLight(
                        ctx, fctx, static_cast<const SkSVGFePointLight*>(child.get()));
            case SkSVGTag::kFeSpotLight:
                return this->makeSpotLight(
                        ctx, fctx, static_cast<const SkSVGFeSpotLight*>(child.get()));
            default:
                break;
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

SkPoint3 SkSVGFeLighting::resolveXYZ(const SkSVGRenderContext& ctx,
                                     const SkSVGFilterContext& fctx,
                                     SkSVGNumberType x,
                                     SkSVGNumberType y,
                                     SkSVGNumberType z) const {
    const auto obbt = ctx.transformForCurrentOBB(fctx.primitiveUnits());
    return from_ffi_point3(skia_rs_svg_filters_resolve_lighting_xyz(
            x, y, z, obbt.scale.x, obbt.scale.y, obbt.offset.x, obbt.offset.y));
}

bool SkSVGFeSpecularLighting::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setSpecularConstant(
                   SkSVGAttributeParser::parse<SkSVGNumberType>("specularConstant", n, v)) ||
           this->setSpecularExponent(
                   SkSVGAttributeParser::parse<SkSVGNumberType>("specularExponent", n, v));
}

sk_sp<SkImageFilter> SkSVGFeSpecularLighting::makeDistantLight(
        const SkSVGRenderContext& ctx,
        const SkSVGFilterContext& fctx,
        const SkSVGFeDistantLight* light) const {
    const SkPoint3 dir = light->computeDirection();
    return SkImageFilters::DistantLitSpecular(
            this->resolveXYZ(ctx, fctx, dir.fX, dir.fY, dir.fZ),
            this->resolveLightingColor(ctx),
            this->getSurfaceScale(),
            fSpecularConstant,
            fSpecularExponent,
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
            this->resolveFilterSubregion(ctx, fctx));
}

sk_sp<SkImageFilter> SkSVGFeSpecularLighting::makePointLight(const SkSVGRenderContext& ctx,
                                                             const SkSVGFilterContext& fctx,
                                                             const SkSVGFePointLight* light) const {
    return SkImageFilters::PointLitSpecular(
            this->resolveXYZ(ctx, fctx, light->getX(), light->getY(), light->getZ()),
            this->resolveLightingColor(ctx),
            this->getSurfaceScale(),
            fSpecularConstant,
            fSpecularExponent,
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
            this->resolveFilterSubregion(ctx, fctx));
}

sk_sp<SkImageFilter> SkSVGFeSpecularLighting::makeSpotLight(const SkSVGRenderContext& ctx,
                                                            const SkSVGFilterContext& fctx,
                                                            const SkSVGFeSpotLight* light) const {
    const auto& limitingConeAngle = light->getLimitingConeAngle();
    const float cutoffAngle = skia_rs_svg_filters_spot_light_cutoff_angle(
            limitingConeAngle.has_value(), limitingConeAngle.value_or(0.0f));

    return SkImageFilters::SpotLitSpecular(
            this->resolveXYZ(ctx, fctx, light->getX(), light->getY(), light->getZ()),
            this->resolveXYZ(
                    ctx, fctx, light->getPointsAtX(), light->getPointsAtY(), light->getPointsAtZ()),
            light->getSpecularExponent(),
            cutoffAngle,
            this->resolveLightingColor(ctx),
            this->getSurfaceScale(),
            fSpecularConstant,
            fSpecularExponent,
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
            this->resolveFilterSubregion(ctx, fctx));
}

bool SkSVGFeDiffuseLighting::parseAndSetAttribute(const char* n, const char* v) {
    return INHERITED::parseAndSetAttribute(n, v) ||
           this->setDiffuseConstant(
                   SkSVGAttributeParser::parse<SkSVGNumberType>("diffuseConstant", n, v));
}

sk_sp<SkImageFilter> SkSVGFeDiffuseLighting::makeDistantLight(
        const SkSVGRenderContext& ctx,
        const SkSVGFilterContext& fctx,
        const SkSVGFeDistantLight* light) const {
    const SkPoint3 dir = light->computeDirection();
    return SkImageFilters::DistantLitDiffuse(
            this->resolveXYZ(ctx, fctx, dir.fX, dir.fY, dir.fZ),
            this->resolveLightingColor(ctx),
            this->getSurfaceScale(),
            this->getDiffuseConstant(),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
            this->resolveFilterSubregion(ctx, fctx));
}

sk_sp<SkImageFilter> SkSVGFeDiffuseLighting::makePointLight(const SkSVGRenderContext& ctx,
                                                            const SkSVGFilterContext& fctx,
                                                            const SkSVGFePointLight* light) const {
    return SkImageFilters::PointLitDiffuse(
            this->resolveXYZ(ctx, fctx, light->getX(), light->getY(), light->getZ()),
            this->resolveLightingColor(ctx),
            this->getSurfaceScale(),
            this->getDiffuseConstant(),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
            this->resolveFilterSubregion(ctx, fctx));
}

sk_sp<SkImageFilter> SkSVGFeDiffuseLighting::makeSpotLight(const SkSVGRenderContext& ctx,
                                                           const SkSVGFilterContext& fctx,
                                                           const SkSVGFeSpotLight* light) const {
    const auto& limitingConeAngle = light->getLimitingConeAngle();
    const float cutoffAngle = skia_rs_svg_filters_spot_light_cutoff_angle(
            limitingConeAngle.has_value(), limitingConeAngle.value_or(0.0f));

    return SkImageFilters::SpotLitDiffuse(
            this->resolveXYZ(ctx, fctx, light->getX(), light->getY(), light->getZ()),
            this->resolveXYZ(
                    ctx, fctx, light->getPointsAtX(), light->getPointsAtY(), light->getPointsAtZ()),
            light->getSpecularExponent(),
            cutoffAngle,
            this->resolveLightingColor(ctx),
            this->getSurfaceScale(),
            this->getDiffuseConstant(),
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx)),
            this->resolveFilterSubregion(ctx, fctx));
}

// ============================================================================
// SkSVGFeMerge.cpp
// ============================================================================

bool SkSVGFeMergeNode::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setIn(SkSVGAttributeParser::parse<SkSVGFeInputType>("in", name, value));
}

sk_sp<SkImageFilter> SkSVGFeMerge::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                     const SkSVGFilterContext& fctx) const {
    const SkSVGColorspace colorspace = this->resolveColorspace(ctx, fctx);

    skia_private::STArray<8, sk_sp<SkImageFilter>> merge_node_filters;
    merge_node_filters.reserve(fChildren.size());

    this->forEachChild<SkSVGFeMergeNode>([&](const SkSVGFeMergeNode* child) {
        merge_node_filters.push_back(fctx.resolveInput(ctx, child->getIn(), colorspace));
    });

    return SkImageFilters::Merge(merge_node_filters.data(),
                                 merge_node_filters.size(),
                                 this->resolveFilterSubregion(ctx, fctx));
}

std::vector<SkSVGFeInputType> SkSVGFeMerge::getInputs() const {
    std::vector<SkSVGFeInputType> inputs;
    inputs.reserve(fChildren.size());

    this->forEachChild<SkSVGFeMergeNode>([&](const SkSVGFeMergeNode* child) {
        inputs.push_back(child->getIn());
    });

    return inputs;
}

// ============================================================================
// SkSVGFeMorphology.cpp
// ============================================================================

bool SkSVGFeMorphology::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setOperator(SkSVGAttributeParser::parse<SkSVGFeMorphology::Operator>(
                   "operator", name, value)) ||
           this->setRadius(SkSVGAttributeParser::parse<SkSVGFeMorphology::Radius>(
                   "radius", name, value));
}

sk_sp<SkImageFilter> SkSVGFeMorphology::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                          const SkSVGFilterContext& fctx) const {
    const SkRect cropRect = this->resolveFilterSubregion(ctx, fctx);
    const SkSVGColorspace colorspace = this->resolveColorspace(ctx, fctx);
    sk_sp<SkImageFilter> input = fctx.resolveInput(ctx, this->getIn(), colorspace);

    const auto obbScale = ctx.transformForCurrentOBB(fctx.primitiveUnits()).scale;
    float rx = 0.0f, ry = 0.0f;
    skia_rs_svg_filters_resolve_morphology_radius(
            fRadius.fX, fRadius.fY, obbScale.x, obbScale.y, &rx, &ry);

    if (skia_rs_svg_filters_morphology_is_dilate(static_cast<uint8_t>(fOperator))) {
        return SkImageFilters::Dilate(rx, ry, input, cropRect);
    } else {
        return SkImageFilters::Erode(rx, ry, input, cropRect);
    }
}

template <>
bool SkSVGAttributeParser::parse<SkSVGFeMorphology::Operator>(SkSVGFeMorphology::Operator* op) {
    uint8_t v = 0;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_morphology_operator(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *op = static_cast<SkSVGFeMorphology::Operator>(v);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse<SkSVGFeMorphology::Radius>(SkSVGFeMorphology::Radius* radius) {
    float x = 0.0f, y = 0.0f;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_number_pair(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &x,
            &y,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        radius->fX = x;
        radius->fY = y;
    }
    return ok;
}

// ============================================================================
// SkSVGFeOffset.cpp
// ============================================================================

bool SkSVGFeOffset::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setDx(SkSVGAttributeParser::parse<SkSVGNumberType>("dx", name, value)) ||
           this->setDy(SkSVGAttributeParser::parse<SkSVGNumberType>("dy", name, value));
}

sk_sp<SkImageFilter> SkSVGFeOffset::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                      const SkSVGFilterContext& fctx) const {
    const auto obbScale = ctx.transformForCurrentOBB(fctx.primitiveUnits()).scale;
    float dx = 0.0f, dy = 0.0f;
    skia_rs_svg_filters_resolve_offset_delta(
            this->getDx(), this->getDy(), obbScale.x, obbScale.y, &dx, &dy);

    sk_sp<SkImageFilter> in =
            fctx.resolveInput(ctx, this->getIn(), this->resolveColorspace(ctx, fctx));
    return SkImageFilters::Offset(dx, dy, std::move(in), this->resolveFilterSubregion(ctx, fctx));
}

// ============================================================================
// SkSVGFeTurbulence.cpp
// ============================================================================

bool SkSVGFeTurbulence::parseAndSetAttribute(const char* name, const char* value) {
    return INHERITED::parseAndSetAttribute(name, value) ||
           this->setNumOctaves(
                   SkSVGAttributeParser::parse<SkSVGIntegerType>("numOctaves", name, value)) ||
           this->setSeed(SkSVGAttributeParser::parse<SkSVGNumberType>("seed", name, value)) ||
           this->setBaseFrequency(SkSVGAttributeParser::parse<SkSVGFeTurbulenceBaseFrequency>(
                   "baseFrequency", name, value)) ||
           this->setTurbulenceType(SkSVGAttributeParser::parse<SkSVGFeTurbulenceType>(
                   "type", name, value));
}

template <>
bool SkSVGAttributeParser::parse<SkSVGFeTurbulenceBaseFrequency>(
        SkSVGFeTurbulenceBaseFrequency* freq) {
    float fx = 0.0f, fy = 0.0f;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_turbulence_base_frequency(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &fx,
            &fy,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *freq = SkSVGFeTurbulenceBaseFrequency(fx, fy);
    }
    return ok;
}

template <>
bool SkSVGAttributeParser::parse<SkSVGFeTurbulenceType>(SkSVGFeTurbulenceType* type) {
    uint8_t v = 0;
    size_t consumed = 0;
    const bool ok = skia_rs_svg_filters_parse_fe_turbulence_type(
            reinterpret_cast<const uint8_t*>(fCurPos),
            static_cast<size_t>(fEndPos - fCurPos),
            &v,
            &consumed);
    fCurPos += consumed;
    if (ok) {
        *type = SkSVGFeTurbulenceType(static_cast<SkSVGFeTurbulenceType::Type>(v));
    }
    return ok;
}

sk_sp<SkImageFilter> SkSVGFeTurbulence::onMakeImageFilter(const SkSVGRenderContext& ctx,
                                                          const SkSVGFilterContext& fctx) const {
    const SkISize* tileSize = nullptr;

    sk_sp<SkShader> shader;
    if (skia_rs_svg_filters_turbulence_is_fractal_noise(
                static_cast<uint8_t>(fTurbulenceType.fType))) {
        shader = SkShaders::MakeFractalNoise(
                fBaseFrequency.freqX(), fBaseFrequency.freqY(), fNumOctaves, fSeed, tileSize);
    } else {
        shader = SkShaders::MakeTurbulence(
                fBaseFrequency.freqX(), fBaseFrequency.freqY(), fNumOctaves, fSeed, tileSize);
    }

    return SkImageFilters::Shader(shader, this->resolveFilterSubregion(ctx, fctx));
}
