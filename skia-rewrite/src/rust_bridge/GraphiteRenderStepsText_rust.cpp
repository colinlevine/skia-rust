/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.22 (`skia-rs-graphite-render`),
// covering:
//   - src/gpu/graphite/render/BitmapTextRenderStep.cpp
//   - src/gpu/graphite/render/SDFTextRenderStep.cpp
//   - src/gpu/graphite/render/SDFTextLCDRenderStep.cpp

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

#include <cstdint>
#include <string>

namespace {

using RsStringSink = void (*)(const uint8_t* data, size_t len, void* ctx);

void assign_string_sink(const uint8_t* data, size_t len, void* ctx) {
    static_cast<std::string*>(ctx)->assign(reinterpret_cast<const char*>(data), len);
}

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

extern "C" {

uint32_t skia_rs_graphite_render_bitmap_text_variant_id(int32_t mask_format);
uint32_t skia_rs_graphite_render_bitmap_text_flags(int32_t mask_format);

void skia_rs_graphite_render_bitmap_text_vertex_sksl(RsStringSink sink, void* ctx);
void skia_rs_graphite_render_bitmap_text_textures_sksl(
        bool separate, int32_t set_idx, int32_t* next_binding_index, RsStringSink sink, void* ctx);
void skia_rs_graphite_render_bitmap_text_fragment_color_sksl(
        bool disable_flat_interp, RsStringSink sink, void* ctx);
const char* skia_rs_graphite_render_bitmap_text_fragment_coverage_sksl(bool disable_flat_interp);

void skia_rs_graphite_render_sdf_text_vertex_sksl(RsStringSink sink, void* ctx);
void skia_rs_graphite_render_sdf_text_textures_sksl(
        bool separate, int32_t set_idx, int32_t* next_binding_index, RsStringSink sink, void* ctx);
const char* skia_rs_graphite_render_sdf_text_fragment_coverage_sksl();
const char* skia_rs_graphite_render_sdf_text_lcd_fragment_coverage_sksl();

void skia_rs_graphite_render_text_atlas_dims_inv(int32_t width, int32_t height, float out2[2]);
void skia_rs_graphite_render_text_atlas_proxy_slots(uint32_t num_proxies, uint32_t out4[4]);
void skia_rs_graphite_render_sdf_text_gamma_params(
        float gamma_adjustment, bool use_gamma_correct, float out2[2]);
void skia_rs_graphite_render_sdf_text_lcd_pixel_delta(uint32_t pixel_geom,
                                                      int32_t atlas_width,
                                                      int32_t atlas_height,
                                                      float max_lcd_offset,
                                                      bool sdf_text_enabled,
                                                      float out2[2]);
void skia_rs_graphite_render_sdf_text_lcd_gamma_params(
        float red_adj, float green_adj, float blue_adj, bool use_gamma_correct, float out4[4]);

}  // extern "C"

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// BitmapTextRenderStep
// ============================================================================

BitmapTextRenderStep::BitmapTextRenderStep(Layout layout, skgpu::MaskFormat variant)
        : RenderStep(layout,
                     static_cast<RenderStepID>(
                             skia_rs_graphite_render_bitmap_text_variant_id(int(variant))),
                     Flags(variant) | Flags::kAppendInstances
                                    | Flags::kAllowsSelfIntersection,
                     /*uniforms=*/{{"maskToDevice", SkSLType::kFloat4x4},
                                   {"localToDevice", SkSLType::kFloat3x3},
                                   {"atlasSizeInv", SkSLType::kFloat2}},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/ {},
                     /*appendAttrs=*/
                     {{{"size", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"uvPos", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"xyPos", VertexAttribType::kFloat2, SkSLType::kFloat2},
                      {"indexAndFlags", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"strikeToSourceScale", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}}},
                     /*storageUniforms=*/{},
                     /*varyings=*/
                     {{{"textureCoords", SkSLType::kFloat2},
#ifdef SK_DISABLE_GRAPHITE_NONINTEGRAL_VARYINGS_FLAT_INTERPOLATION
                      {"texIndex", SkSLType::kHalf},
                      {"maskFormat", SkSLType::kHalf}
#else
                      {"texIndex", SkSLType::kHalf, Interpolation::kFlat},
                      {"maskFormat", SkSLType::kHalf, Interpolation::kFlat}
#endif
                      }}) {}

BitmapTextRenderStep::~BitmapTextRenderStep() {}

SkEnumBitMask<RenderStep::Flags> BitmapTextRenderStep::Flags(skgpu::MaskFormat variant) {
    return static_cast<RenderStep::Flags>(
            skia_rs_graphite_render_bitmap_text_flags(static_cast<int32_t>(variant)));
}

std::string BitmapTextRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_bitmap_text_vertex_sksl(assign_string_sink, &out);
    return out;
}

std::string BitmapTextRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& bindingReqs, int* nextBindingIndex) const {
    std::string out;
    skia_rs_graphite_render_bitmap_text_textures_sksl(
            bindingReqs.fSeparateTextureAndSamplerBinding,
            bindingReqs.fTextureSamplerSetIdx,
            nextBindingIndex,
            assign_string_sink,
            &out);
    return out;
}

std::string BitmapTextRenderStep::fragmentColorSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_bitmap_text_fragment_color_sksl(
            kDisableFlatInterp, assign_string_sink, &out);
    return out;
}

const char* BitmapTextRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_bitmap_text_fragment_coverage_sksl(kDisableFlatInterp);
}

bool BitmapTextRenderStep::usesUniformsInFragmentSkSL() const { return false; }

void BitmapTextRenderStep::writeVertices(DrawWriter* dw,
                                         StorageContext* /*storageContext*/,
                                         const DrawParams& params,
                                         uint32_t ssboIndex) const {
    const SubRunData& subRunData = params.geometry().subRunData();
    auto& glyphData = subRunData.subRun()->glyphVector().accessBackendData<GlyphData>();
    glyphData.fillInstanceData(subRunData.subRun()->vertexFiller(),
                               subRunData.subRun()->glyphVector().accessBackendGlyphs<Glyph>(),
                               dw,
                               subRunData.startGlyphIndex(),
                               subRunData.glyphCount(),
                               subRunData.subRun()->instanceFlags(),
                               ssboIndex,
                               params.order().depthAsFloat());
}

void BitmapTextRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                    PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)

    const SubRunData& subRunData = params.geometry().subRunData();
    unsigned int numProxies;
    Recorder* recorder = subRunData.recorder();
    const sk_sp<TextureProxy>* proxies =
            recorder->priv().getOrCreateAtlasProvider()->textAtlasManager()->getProxies(
                    subRunData.resolvedMaskFormat(), &numProxies);
    SkASSERT(proxies && numProxies > 0);

    gatherer->write(subRunData.maskToDevice());
    gatherer->write(params.transform().matrix().asM33());
    float invDims[2];
    skia_rs_graphite_render_text_atlas_dims_inv(
            proxies[0]->dimensions().width(), proxies[0]->dimensions().height(), invDims);
    gatherer->write(SkV2{invDims[0], invDims[1]});

    uint32_t slots[4];
    skia_rs_graphite_render_text_atlas_proxy_slots(numProxies, slots);
    for (unsigned int i = 0; i < 4; ++i) {
        gatherer->add(SK_UNSAFE_TODO(proxies[slots[i]]), {SkFilterMode::kNearest, SkTileMode::kClamp});
    }
}

// ============================================================================
// SDFTextRenderStep
// ============================================================================

SDFTextRenderStep::SDFTextRenderStep(Layout layout)
        : RenderStep(layout,
                     RenderStepID::kSDFText,
                     Flags::kPerformsShading | Flags::kHasTextures
                                             | Flags::kEmitsCoverage
                                             | Flags::kAppendInstances
                                             | Flags::kAllowsSelfIntersection,
                     /*uniforms=*/{{"maskToDevice", SkSLType::kFloat4x4},
                                   {"localToDevice", SkSLType::kFloat3x3},
                                   {"atlasSizeInv", SkSLType::kFloat2},
                                   {"gammaParams", SkSLType::kHalf2}},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/ {},
                     /*appendAttrs=*/
                     {{{"size", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"uvPos", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"xyPos", VertexAttribType::kFloat2, SkSLType::kFloat2},
                      {"indexAndFlags", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"strikeToSourceScale", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}}},
                     /*storageUniforms=*/{},
                     /*varyings=*/
                     {{{"unormTexCoords", SkSLType::kFloat2},
                      {"textureCoords", SkSLType::kFloat2},
                      {"texIndex", SkSLType::kFloat}}}) {}

SDFTextRenderStep::~SDFTextRenderStep() {}

std::string SDFTextRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_sdf_text_vertex_sksl(assign_string_sink, &out);
    return out;
}

std::string SDFTextRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& bindingReqs, int* nextBindingIndex) const {
    std::string out;
    skia_rs_graphite_render_sdf_text_textures_sksl(
            bindingReqs.fSeparateTextureAndSamplerBinding,
            bindingReqs.fTextureSamplerSetIdx,
            nextBindingIndex,
            assign_string_sink,
            &out);
    return out;
}

const char* SDFTextRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_sdf_text_fragment_coverage_sksl();
}

void SDFTextRenderStep::writeVertices(DrawWriter* dw,
                                      StorageContext* /*storageContext*/,
                                      const DrawParams& params,
                                      uint32_t ssboIndex) const {
    const SubRunData& subRunData = params.geometry().subRunData();
    auto& glyphData = subRunData.subRun()->glyphVector().accessBackendData<GlyphData>();
    auto glyphSpan = subRunData.subRun()->glyphVector().accessBackendGlyphs<Glyph>();
    glyphData.fillInstanceData(subRunData.subRun()->vertexFiller(),
                               glyphSpan,
                               dw,
                               subRunData.startGlyphIndex(),
                               subRunData.glyphCount(),
                               subRunData.subRun()->instanceFlags(),
                               ssboIndex,
                               params.order().depthAsFloat());
}

void SDFTextRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                 PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)

    const SubRunData& subRunData = params.geometry().subRunData();
    unsigned int numProxies;
    Recorder* recorder = subRunData.recorder();
    const sk_sp<TextureProxy>* proxies =
            recorder->priv().getOrCreateAtlasProvider()->textAtlasManager()->getProxies(
                    subRunData.resolvedMaskFormat(), &numProxies);
    SkASSERT(proxies && numProxies > 0);

    gatherer->write(subRunData.maskToDevice());
    gatherer->write(params.transform().matrix().asM33());
    float invDims[2];
    skia_rs_graphite_render_text_atlas_dims_inv(
            proxies[0]->dimensions().width(), proxies[0]->dimensions().height(), invDims);
    gatherer->write(SkV2{invDims[0], invDims[1]});

    float gammaAdjustment = 0.f;
#if defined(SK_GAMMA_APPLY_TO_A8)
    auto dfAdjustTable = sktext::gpu::DistanceFieldAdjustTable::Get();
    U8CPU lum = SkColorSpaceLuminance::computeLuminance(SK_GAMMA_EXPONENT,
                                                        subRunData.luminanceColor());
    gammaAdjustment = dfAdjustTable->getAdjustment(lum, subRunData.useGammaCorrectDistanceTable());
#endif
    float gammaParams[2];
    skia_rs_graphite_render_sdf_text_gamma_params(
            gammaAdjustment, subRunData.useGammaCorrectDistanceTable(), gammaParams);
    gatherer->writeHalf(SkV2{gammaParams[0], gammaParams[1]});

    uint32_t slots[4];
    skia_rs_graphite_render_text_atlas_proxy_slots(numProxies, slots);
    for (unsigned int i = 0; i < 4; ++i) {
        gatherer->add(SK_UNSAFE_TODO(proxies[slots[i]]), {SkFilterMode::kLinear, SkTileMode::kClamp});
    }
}

// ============================================================================
// SDFTextLCDRenderStep
// ============================================================================

SDFTextLCDRenderStep::SDFTextLCDRenderStep(Layout layout)
        : RenderStep(layout,
                     RenderStepID::kSDFTextLCD,
                     Flags::kPerformsShading | Flags::kHasTextures
                                             | Flags::kEmitsCoverage
                                             | Flags::kLCDCoverage
                                             | Flags::kAppendInstances
                                             | Flags::kAllowsSelfIntersection,
                     /*uniforms=*/{{"maskToDevice", SkSLType::kFloat4x4},
                                   {"localToDevice", SkSLType::kFloat3x3},
                                   {"atlasSizeInv", SkSLType::kFloat2},
                                   {"pixelGeometryDelta", SkSLType::kHalf2},
                                   {"gammaParams", SkSLType::kHalf4}},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/ {},
                     /*appendAttrs=*/
                     {{{"size", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"uvPos", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"xyPos", VertexAttribType::kFloat2, SkSLType::kFloat2},
                      {"indexAndFlags", VertexAttribType::kUShort2, SkSLType::kUShort2},
                      {"strikeToSourceScale", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}}},
                     /*storageUniforms=*/{},
                     /*varyings=*/
                     {{{"unormTexCoords", SkSLType::kFloat2},
                      {"textureCoords", SkSLType::kFloat2},
                      {"texIndex", SkSLType::kFloat}}}) {}

SDFTextLCDRenderStep::~SDFTextLCDRenderStep() {}

std::string SDFTextLCDRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_sdf_text_vertex_sksl(assign_string_sink, &out);
    return out;
}

std::string SDFTextLCDRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& bindingReqs, int* nextBindingIndex) const {
    std::string out;
    skia_rs_graphite_render_sdf_text_textures_sksl(
            bindingReqs.fSeparateTextureAndSamplerBinding,
            bindingReqs.fTextureSamplerSetIdx,
            nextBindingIndex,
            assign_string_sink,
            &out);
    return out;
}

const char* SDFTextLCDRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_sdf_text_lcd_fragment_coverage_sksl();
}

void SDFTextLCDRenderStep::writeVertices(DrawWriter* dw,
                                         StorageContext* /*storageContext*/,
                                         const DrawParams& params,
                                         uint32_t ssboIndex) const {
    const SubRunData& subRunData = params.geometry().subRunData();
    auto& glyphData = subRunData.subRun()->glyphVector().accessBackendData<GlyphData>();
    glyphData.fillInstanceData(subRunData.subRun()->vertexFiller(),
                               subRunData.subRun()->glyphVector().accessBackendGlyphs<Glyph>(),
                               dw,
                               subRunData.startGlyphIndex(),
                               subRunData.glyphCount(),
                               subRunData.subRun()->instanceFlags(),
                               ssboIndex,
                               params.order().depthAsFloat());
}

void SDFTextLCDRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                    PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)

    const SubRunData& subRunData = params.geometry().subRunData();
    unsigned int numProxies;
    Recorder* recorder = subRunData.recorder();
    const sk_sp<TextureProxy>* proxies =
            recorder->priv().getOrCreateAtlasProvider()->textAtlasManager()->getProxies(
                    subRunData.resolvedMaskFormat(), &numProxies);
    SkASSERT(proxies && numProxies > 0);

    gatherer->write(subRunData.maskToDevice());
    gatherer->write(params.transform().matrix().asM33());
    float invDims[2];
    skia_rs_graphite_render_text_atlas_dims_inv(
            proxies[0]->dimensions().width(), proxies[0]->dimensions().height(), invDims);
    gatherer->write(SkV2{invDims[0], invDims[1]});

    float maxLCDOffset = 0.f;
#if !defined(SK_DISABLE_SDF_TEXT)
    maxLCDOffset = Transform(subRunData.maskToDevice()).localAARadius(subRunData.bounds());
#endif
    float delta[2];
    skia_rs_graphite_render_sdf_text_lcd_pixel_delta(
            static_cast<uint32_t>(subRunData.pixelGeometry()),
            proxies[0]->dimensions().width(),
            proxies[0]->dimensions().height(),
            maxLCDOffset,
            kSdfTextEnabled,
            delta);
    gatherer->writeHalf(SkV2{delta[0], delta[1]});

    auto dfAdjustTable = sktext::gpu::DistanceFieldAdjustTable::Get();
    float redCorrection = dfAdjustTable->getAdjustment(SkColorGetR(subRunData.luminanceColor()),
                                                       subRunData.useGammaCorrectDistanceTable());
    float greenCorrection = dfAdjustTable->getAdjustment(SkColorGetG(subRunData.luminanceColor()),
                                                         subRunData.useGammaCorrectDistanceTable());
    float blueCorrection = dfAdjustTable->getAdjustment(SkColorGetB(subRunData.luminanceColor()),
                                                        subRunData.useGammaCorrectDistanceTable());
    float gammaParams[4];
    skia_rs_graphite_render_sdf_text_lcd_gamma_params(
            redCorrection,
            greenCorrection,
            blueCorrection,
            subRunData.useGammaCorrectDistanceTable(),
            gammaParams);
    gatherer->writeHalf(SkV4{gammaParams[0], gammaParams[1], gammaParams[2], gammaParams[3]});

    uint32_t slots[4];
    skia_rs_graphite_render_text_atlas_proxy_slots(numProxies, slots);
    for (unsigned int i = 0; i < 4; ++i) {
        gatherer->add(SK_UNSAFE_TODO(proxies[slots[i]]), {SkFilterMode::kLinear, SkTileMode::kClamp});
    }
}

}  // namespace skgpu::graphite
