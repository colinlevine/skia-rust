/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-render` (BitmapText, SDFText, SDFTextLCD RenderSteps).

#include "src/gpu/graphite/render/BitmapTextRenderStep.h"
#include "src/gpu/graphite/render/SDFTextLCDRenderStep.h"
#include "src/gpu/graphite/render/SDFTextRenderStep.h"

#include "include/core/SkColor.h"
#include "include/core/SkM44.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTileMode.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEnumBitMask.h"
#include "src/core/SkDistanceFieldGen.h"
#include "src/core/SkSLTypeShared.h"
#include "src/gpu/graphite/AtlasProvider.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/DrawTypes.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/draw/DrawOrder.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/geom/Geometry.h"
#include "src/gpu/graphite/geom/SubRunData.h"
#include "src/gpu/graphite/geom/Transform.h"
#include "src/gpu/graphite/layout/Attribute.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/render/CommonDepthStencilSettings.h"
#include "src/gpu/graphite/text/GlyphData.h"
#include "src/gpu/graphite/text/TextAtlasManager.h"
#include "src/text/gpu/DistanceFieldAdjustTable.h"
#include "src/text/gpu/SubRunContainer.h"
#include "src/text/gpu/VertexFiller.h"
#if defined(SK_GAMMA_APPLY_TO_A8)
#include "include/private/SkCPUTypes.h"
#include "src/core/SkMaskGamma.h"
#endif
#include "src/rust_bridge/gen/skia_rs_graphite_render.h"

#include <cstdint>
#include <string>

namespace {

#ifndef SKIA_RS_U_void_anonymous_assign_string_sink_const_uint8_t__8f68a8
#define SKIA_RS_U_void_anonymous_assign_string_sink_const_uint8_t__8f68a8
void assign_string_sink(const uint8_t* data, size_t len, void* ctx) {
    static_cast<std::string*>(ctx)->assign(reinterpret_cast<const char*>(data), len);
}
#endif

#ifndef SKIA_RS_U_template_class_Fn_std_string_anonymous_ffi_str_F_161f86
#define SKIA_RS_U_template_class_Fn_std_string_anonymous_ffi_str_F_161f86
template <typename Fn>
std::string ffi_str(Fn&& fn) {
    std::string out;
    fn(assign_string_sink, &out);
    return out;
}
#endif

#ifdef SK_DISABLE_GRAPHITE_NONINTEGRAL_VARYINGS_FLAT_INTERPOLATION
constexpr bool kDisableFlatInterp = true;
#else
constexpr bool kDisableFlatInterp = false;
#endif

#if !defined(SK_DISABLE_SDF_TEXT)
constexpr bool kSdfTextEnabled = true;
#else
constexpr bool kSdfTextEnabled = false;
#endif

static constexpr skgpu::graphite::Attribute kTextAppendAttrs[] = {
        {"size", skgpu::graphite::VertexAttribType::kUShort2, SkSLType::kUShort2},
        {"uvPos", skgpu::graphite::VertexAttribType::kUShort2, SkSLType::kUShort2},
        {"xyPos", skgpu::graphite::VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"indexAndFlags", skgpu::graphite::VertexAttribType::kUShort2, SkSLType::kUShort2},
        {"strikeToSourceScale", skgpu::graphite::VertexAttribType::kFloat, SkSLType::kFloat},
        {"depth", skgpu::graphite::VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", skgpu::graphite::VertexAttribType::kUInt, SkSLType::kUInt}};

static constexpr skgpu::graphite::Varying kSdfVaryings[] = {
        {"unormTexCoords", SkSLType::kFloat2},
        {"textureCoords", SkSLType::kFloat2},
        {"texIndex", SkSLType::kFloat}};

void fill_text_vertices(skgpu::graphite::DrawWriter* dw, const skgpu::graphite::DrawParams& params, uint32_t ssboIndex) {
    const auto& sd = params.geometry().subRunData();
    sd.subRun()->glyphVector().accessBackendData<skgpu::graphite::GlyphData>().fillInstanceData(
            sd.subRun()->vertexFiller(),
            sd.subRun()->glyphVector().accessBackendGlyphs<skgpu::graphite::Glyph>(),
            dw, sd.startGlyphIndex(), sd.glyphCount(), sd.subRun()->instanceFlags(),
            ssboIndex, params.order().depthAsFloat());
}

const sk_sp<skgpu::graphite::TextureProxy>* write_text_common_uniforms(
        const skgpu::graphite::DrawParams& params, skgpu::graphite::PipelineDataGatherer* g, unsigned int* numProxies) {
    const auto& sd = params.geometry().subRunData();
    const sk_sp<skgpu::graphite::TextureProxy>* proxies =
            sd.recorder()->priv().getOrCreateAtlasProvider()->textAtlasManager()->getProxies(
                    sd.resolvedMaskFormat(), numProxies);
    SkASSERT(proxies && *numProxies > 0);
    g->write(sd.maskToDevice());
    g->write(params.transform().matrix().asM33());
    FfiFloat2 inv = skia_rs_graphite_render_text_atlas_dims_inv(
            proxies[0]->dimensions().width(), proxies[0]->dimensions().height());
    g->write(SkV2{inv.v[0], inv.v[1]});
    return proxies;
}

void add_text_atlas_proxies(skgpu::graphite::PipelineDataGatherer* g,
                            const sk_sp<skgpu::graphite::TextureProxy>* proxies,
                            unsigned int numProxies, SkFilterMode filter) {
    FfiU32x4 slots = skia_rs_graphite_render_text_atlas_proxy_slots(numProxies);
    for (unsigned int i = 0; i < 4; ++i) {
        g->add(SK_UNSAFE_TODO(proxies[slots.v[i]]), {filter, SkTileMode::kClamp});
    }
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// BitmapTextRenderStep
// ============================================================================

BitmapTextRenderStep::BitmapTextRenderStep(Layout layout, skgpu::MaskFormat variant)
        : RenderStep(layout, static_cast<RenderStepID>(skia_rs_graphite_render_bitmap_text_variant_id(int(variant))),
                     Flags(variant) | Flags::kAppendInstances | Flags::kAllowsSelfIntersection,
                     {{"maskToDevice", SkSLType::kFloat4x4}, {"localToDevice", SkSLType::kFloat3x3},
                      {"atlasSizeInv", SkSLType::kFloat2}},
                     PrimitiveType::kTriangleStrip, {}, {}, kTextAppendAttrs, {},
                     {{{"textureCoords", SkSLType::kFloat2},
#ifdef SK_DISABLE_GRAPHITE_NONINTEGRAL_VARYINGS_FLAT_INTERPOLATION
                       {"texIndex", SkSLType::kHalf}, {"maskFormat", SkSLType::kHalf}
#else
                       {"texIndex", SkSLType::kHalf, Interpolation::kFlat},
                       {"maskFormat", SkSLType::kHalf, Interpolation::kFlat}
#endif
                     }}) {}

BitmapTextRenderStep::~BitmapTextRenderStep() = default;

SkEnumBitMask<RenderStep::Flags> BitmapTextRenderStep::Flags(skgpu::MaskFormat variant) {
    return static_cast<RenderStep::Flags>(skia_rs_graphite_render_bitmap_text_flags(static_cast<int32_t>(variant)));
}

std::string BitmapTextRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_bitmap_text_vertex_sksl);
}

std::string BitmapTextRenderStep::texturesAndSamplersSkSL(const ResourceBindingRequirements& r, int* nextIdx) const {
    return ffi_str([&](FfiStringSink s, void* c) {
        skia_rs_graphite_render_bitmap_text_textures_sksl(
                r.fSeparateTextureAndSamplerBinding, r.fTextureSamplerSetIdx, nextIdx, s, c);
    });
}

std::string BitmapTextRenderStep::fragmentColorSkSL(const RootNodesInfo&) const {
    return ffi_str([](FfiStringSink s, void* c) {
        skia_rs_graphite_render_bitmap_text_fragment_color_sksl(kDisableFlatInterp, s, c);
    });
}

const char* BitmapTextRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_bitmap_text_fragment_coverage_sksl(kDisableFlatInterp);
}
bool BitmapTextRenderStep::usesUniformsInFragmentSkSL() const { return false; }

void BitmapTextRenderStep::writeVertices(DrawWriter* dw, StorageContext*, const DrawParams& p, uint32_t ssbo) const {
    fill_text_vertices(dw, p, ssbo);
}

void BitmapTextRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(g, this->uniforms());)
    unsigned int numProxies;
    const auto* proxies = write_text_common_uniforms(params, g, &numProxies);
    add_text_atlas_proxies(g, proxies, numProxies, SkFilterMode::kNearest);
}

// ============================================================================
// SDFTextRenderStep & SDFTextLCDRenderStep
// ============================================================================

SDFTextRenderStep::SDFTextRenderStep(Layout layout)
        : RenderStep(layout, RenderStepID::kSDFText,
                     Flags::kPerformsShading | Flags::kHasTextures | Flags::kEmitsCoverage |
                     Flags::kAppendInstances | Flags::kAllowsSelfIntersection,
                     {{"maskToDevice", SkSLType::kFloat4x4}, {"localToDevice", SkSLType::kFloat3x3},
                      {"atlasSizeInv", SkSLType::kFloat2}, {"gammaParams", SkSLType::kHalf2}},
                     PrimitiveType::kTriangleStrip, {}, {}, kTextAppendAttrs, {}, kSdfVaryings) {}

SDFTextRenderStep::~SDFTextRenderStep() = default;
std::string SDFTextRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_sdf_text_vertex_sksl);
}
std::string SDFTextRenderStep::texturesAndSamplersSkSL(const ResourceBindingRequirements& r, int* nextIdx) const {
    return ffi_str([&](FfiStringSink s, void* c) {
        skia_rs_graphite_render_sdf_text_textures_sksl(
                r.fSeparateTextureAndSamplerBinding, r.fTextureSamplerSetIdx, nextIdx, s, c);
    });
}
const char* SDFTextRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_sdf_text_fragment_coverage_sksl();
}
void SDFTextRenderStep::writeVertices(DrawWriter* dw, StorageContext*, const DrawParams& p, uint32_t ssbo) const {
    fill_text_vertices(dw, p, ssbo);
}

void SDFTextRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(g, this->uniforms());)
    unsigned int numProxies;
    const auto* proxies = write_text_common_uniforms(params, g, &numProxies);
    const SubRunData& sd = params.geometry().subRunData();

    float gammaAdj = 0.f;
#if defined(SK_GAMMA_APPLY_TO_A8)
    U8CPU lum = SkColorSpaceLuminance::computeLuminance(SK_GAMMA_EXPONENT, sd.luminanceColor());
    gammaAdj = sktext::gpu::DistanceFieldAdjustTable::Get()->getAdjustment(lum, sd.useGammaCorrectDistanceTable());
#endif
    FfiFloat2 gp = skia_rs_graphite_render_sdf_text_gamma_params(gammaAdj, sd.useGammaCorrectDistanceTable());
    g->writeHalf(SkV2{gp.v[0], gp.v[1]});
    add_text_atlas_proxies(g, proxies, numProxies, SkFilterMode::kLinear);
}

SDFTextLCDRenderStep::SDFTextLCDRenderStep(Layout layout)
        : RenderStep(layout, RenderStepID::kSDFTextLCD,
                     Flags::kPerformsShading | Flags::kHasTextures | Flags::kEmitsCoverage |
                     Flags::kLCDCoverage | Flags::kAppendInstances | Flags::kAllowsSelfIntersection,
                     {{"maskToDevice", SkSLType::kFloat4x4}, {"localToDevice", SkSLType::kFloat3x3},
                      {"atlasSizeInv", SkSLType::kFloat2}, {"pixelGeometryDelta", SkSLType::kHalf2},
                      {"gammaParams", SkSLType::kHalf4}},
                     PrimitiveType::kTriangleStrip, {}, {}, kTextAppendAttrs, {}, kSdfVaryings) {}

SDFTextLCDRenderStep::~SDFTextLCDRenderStep() = default;
std::string SDFTextLCDRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_sdf_text_vertex_sksl);
}
std::string SDFTextLCDRenderStep::texturesAndSamplersSkSL(const ResourceBindingRequirements& r, int* nextIdx) const {
    return ffi_str([&](FfiStringSink s, void* c) {
        skia_rs_graphite_render_sdf_text_textures_sksl(
                r.fSeparateTextureAndSamplerBinding, r.fTextureSamplerSetIdx, nextIdx, s, c);
    });
}
const char* SDFTextLCDRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_sdf_text_lcd_fragment_coverage_sksl();
}
void SDFTextLCDRenderStep::writeVertices(DrawWriter* dw, StorageContext*, const DrawParams& p, uint32_t ssbo) const {
    fill_text_vertices(dw, p, ssbo);
}

void SDFTextLCDRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(g, this->uniforms());)
    unsigned int numProxies;
    const auto* proxies = write_text_common_uniforms(params, g, &numProxies);
    const SubRunData& sd = params.geometry().subRunData();

    float maxLCDOffset = 0.f;
#if !defined(SK_DISABLE_SDF_TEXT)
    maxLCDOffset = Transform(sd.maskToDevice()).localAARadius(sd.bounds());
#endif
    FfiFloat2 delta = skia_rs_graphite_render_sdf_text_lcd_pixel_delta(
            static_cast<uint32_t>(sd.pixelGeometry()), proxies[0]->dimensions().width(),
            proxies[0]->dimensions().height(), maxLCDOffset, kSdfTextEnabled);
    g->writeHalf(SkV2{delta.v[0], delta.v[1]});

    auto tbl = sktext::gpu::DistanceFieldAdjustTable::Get();
    bool gc = sd.useGammaCorrectDistanceTable();
    SkColor lum = sd.luminanceColor();
    FfiFloat4 gp = skia_rs_graphite_render_sdf_text_lcd_gamma_params(
            tbl->getAdjustment(SkColorGetR(lum), gc), tbl->getAdjustment(SkColorGetG(lum), gc),
            tbl->getAdjustment(SkColorGetB(lum), gc), gc);
    g->writeHalf(SkV4{gp.v[0], gp.v[1], gp.v[2], gp.v[3]});
    add_text_atlas_proxies(g, proxies, numProxies, SkFilterMode::kLinear);
}

}  // namespace skgpu::graphite
