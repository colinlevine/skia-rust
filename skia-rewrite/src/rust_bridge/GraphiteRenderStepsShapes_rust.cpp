/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.22 (`skia-rs-graphite-render`),
// covering:
//   - src/gpu/graphite/render/AnalyticBlurRenderStep.cpp
//   - src/gpu/graphite/render/AnalyticRRectBlurRenderStep.cpp
//   - src/gpu/graphite/render/AnalyticRRectRenderStep.cpp
//   - src/gpu/graphite/render/CircularArcRenderStep.cpp
//   - src/gpu/graphite/render/CoverBoundsRenderStep.cpp
//   - src/gpu/graphite/render/CoverageMaskRenderStep.cpp
//   - src/gpu/graphite/render/PerEdgeAAQuadRenderStep.cpp

#include "src/gpu/graphite/render/AnalyticBlurRenderStep.h"
#include "src/gpu/graphite/render/AnalyticRRectBlurRenderStep.h"
#include "src/gpu/graphite/render/AnalyticRRectRenderStep.h"
#include "src/gpu/graphite/render/CircularArcRenderStep.h"
#include "src/gpu/graphite/render/CoverBoundsRenderStep.h"
#include "src/gpu/graphite/render/CoverageMaskRenderStep.h"
#include "src/gpu/graphite/render/PerEdgeAAQuadRenderStep.h"

#include "include/core/SkArc.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkTileMode.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEnumBitMask.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkVx.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/DrawTypes.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/buffer/BufferManager.h"
#include "src/gpu/graphite/draw/DrawOrder.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/draw/DrawWriter.h"
#include "src/gpu/graphite/geom/AnalyticBlurMask.h"
#include "src/gpu/graphite/geom/AnalyticRRectBlurMask.h"
#include "src/gpu/graphite/geom/CoverageMaskShape.h"
#include "src/gpu/graphite/geom/EdgeAAQuad.h"
#include "src/gpu/graphite/geom/Geometry.h"
#include "src/gpu/graphite/geom/Rect.h"
#include "src/gpu/graphite/geom/Shape.h"
#include "src/gpu/graphite/geom/Transform.h"
#include "src/gpu/graphite/layout/Attribute.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/gpu/graphite/render/CommonDepthStencilSettings.h"

#include <array>
#include <cstdint>
#include <cstring>
#include <string>

namespace {

using RsStringSink = void (*)(const uint8_t* data, size_t len, void* ctx);

void assign_string_sink(const uint8_t* data, size_t len, void* ctx) {
    static_cast<std::string*>(ctx)->assign(reinterpret_cast<const char*>(data), len);
}

struct RsAnalyticBlurVertex {
    float x;
    float y;
    uint32_t ssbo_index;
};
static_assert(sizeof(RsAnalyticBlurVertex) == 12);

struct RsAnalyticRRectBlurVertex {
    int32_t grid_and_bevel[4];
    uint32_t cell_id;
};
static_assert(sizeof(RsAnalyticRRectBlurVertex) == 20);

struct RsAnalyticRRectBlurInstance {
    float x_bounds[6];
    float y_bounds[6];
    float corner_safe_bounds[4];
    uint32_t can_saturate_edge;
    float mat[9];
    float depth;
    uint32_t ssbo_index;
};

struct RsAnalyticRRectBlurUniforms {
    float do_fast_path;
    float sqrt_half_over_sigma[2];
    float radii_arr[2][4];
    float blur_radius[2];
    float circle_params[2];
};

struct RsAnalyticRRectVertex {
    uint32_t corner_id;
    float position[2];
    float normal[2];
    float normal_scale;
    float center_weight;
};
static_assert(sizeof(RsAnalyticRRectVertex) == 28);

struct RsAnalyticRRectInput {
    uint32_t kind;
    bool is_stroke;
    float stroke_half_width;
    float stroke_join_limit;
    uint8_t stroke_cap;
    float bounds_ltrb[4];
    float local_aa_radius;
    float x_radii[4];
    float y_radii[4];
    bool rrect_is_rect;
    float line[4];
    bool quad_is_rect;
    uint8_t quad_edge_flags;
    float quad_xs[4];
    float quad_ys[4];
    float m[16];
    float depth;
    uint32_t ssbo_index;
};

struct RsAnalyticRRectInstance {
    float x_radii_or_flags[4];
    float radii_or_quad_xs[4];
    float ltrb_or_quad_ys[4];
    float center[4];
    float depth;
    uint32_t ssbo_index;
    float mat[9];
};

struct RsPerEdgeAAQuadVertex {
    uint32_t corner_id;
    float normal[2];
};
static_assert(sizeof(RsPerEdgeAAQuadVertex) == 12);

struct RsPerEdgeAAQuadInstance {
    uint8_t edge_flags[4];
    float quad_xs[4];
    float quad_ys[4];
    float depth;
    uint32_t ssbo_index;
    float mat[9];
};

struct RsCircularArcInput {
    float oval_ltrb[4];
    float start_angle_deg;
    float sweep_angle_deg;
    bool is_wedge;
    bool is_stroke;
    float stroke_half_width;
    uint8_t stroke_cap;
    float m[16];
    float max_scale_factor;
    float depth;
    uint32_t ssbo_index;
};

struct RsCircularArcInstance {
    float center_scales[4];
    float radii_and_flags[3];
    float geo_clip_plane[3];
    float frag_clip_plane0[3];
    float frag_clip_plane1[3];
    float in_round_cap_pos[4];
    float in_round_cap_radius;
    float depth;
    uint32_t ssbo_index;
    float mat[9];
};

struct RsCoverBoundsInstance {
    float bounds[4];
    float depth;
    uint32_t ssbo_index;
    float mat[9];
};

struct RsCoverageMaskInstance {
    float draw_bounds[4];
    uint16_t mask_bounds_unorm16[4];
    float device_origin[2];
    float depth;
    uint32_t ssbo_index;
    float mat[9];
};

struct RsCoverageMaskUniforms {
    float mask_to_device_remainder_m33[9];
    bool pixel_aligned;
};

extern "C" {

// AnalyticBlur
void skia_rs_graphite_render_analytic_blur_vertex_sksl(RsStringSink sink, void* ctx);
void skia_rs_graphite_render_analytic_blur_textures_sksl(
        bool separate, int32_t set_idx, int32_t* next_binding_index, RsStringSink sink, void* ctx);
const char* skia_rs_graphite_render_analytic_blur_fragment_coverage_sksl();
void skia_rs_graphite_render_analytic_blur_vertices(
        float left, float top, float right, float bottom, uint32_t ssbo_index,
        RsAnalyticBlurVertex out6[6]);
bool skia_rs_graphite_render_analytic_blur_use_linear_filter(int32_t shape_type);

// AnalyticRRectBlur
void skia_rs_graphite_render_analytic_rrect_blur_vertex_sksl(RsStringSink sink, void* ctx);
void skia_rs_graphite_render_analytic_rrect_blur_textures_sksl(
        bool separate, int32_t set_idx, int32_t* next_binding_index, RsStringSink sink, void* ctx);
const char* skia_rs_graphite_render_analytic_rrect_blur_fragment_coverage_sksl();
void skia_rs_graphite_render_analytic_rrect_blur_static_vertices(
        RsAnalyticRRectBlurVertex out104[104]);
void skia_rs_graphite_render_analytic_rrect_blur_static_indices(uint16_t out162[162]);
void skia_rs_graphite_render_analytic_rrect_blur_instance(
        const float rect_ltrb[4],
        const float radii8[8],
        float draw_pad_x,
        float draw_pad_y,
        bool is_circle_blur,
        const float m16[16],
        float depth,
        uint32_t ssbo_index,
        RsAnalyticRRectBlurInstance* out);
void skia_rs_graphite_render_analytic_rrect_blur_uniforms(
        const float rect_ltrb[4],
        const float radii8[8],
        float local_sigma_x,
        float local_sigma_y,
        bool is_circle_blur,
        float circle_param_x,
        float circle_param_y,
        RsAnalyticRRectBlurUniforms* out);

// AnalyticRRect
void skia_rs_graphite_render_analytic_rrect_vertex_sksl(RsStringSink sink, void* ctx);
const char* skia_rs_graphite_render_analytic_rrect_fragment_coverage_sksl();
void skia_rs_graphite_render_analytic_rrect_static_vertices(RsAnalyticRRectVertex out36[36]);
void skia_rs_graphite_render_analytic_rrect_static_indices(uint16_t out73[73]);
void skia_rs_graphite_render_analytic_rrect_instance(const RsAnalyticRRectInput* inp,
                                                     RsAnalyticRRectInstance* out);

// PerEdgeAAQuad
void skia_rs_graphite_render_per_edge_aa_quad_vertex_sksl(RsStringSink sink, void* ctx);
const char* skia_rs_graphite_render_per_edge_aa_quad_fragment_coverage_sksl();
void skia_rs_graphite_render_per_edge_aa_quad_static_vertices(RsPerEdgeAAQuadVertex out16[16]);
void skia_rs_graphite_render_per_edge_aa_quad_static_indices(uint16_t out29[29]);
void skia_rs_graphite_render_per_edge_aa_quad_instance(bool quad_is_rect,
                                                       uint8_t edge_flags_mask,
                                                       const float quad_xs[4],
                                                       const float quad_ys[4],
                                                       const float m16[16],
                                                       float depth,
                                                       uint32_t ssbo_index,
                                                       RsPerEdgeAAQuadInstance* out);

// CircularArc
void skia_rs_graphite_render_circular_arc_vertex_sksl(RsStringSink sink, void* ctx);
const char* skia_rs_graphite_render_circular_arc_fragment_coverage_sksl();
void skia_rs_graphite_render_circular_arc_static_vertices(float out18x3[54]);
void skia_rs_graphite_render_circular_arc_instance(const RsCircularArcInput* inp,
                                                   RsCircularArcInstance* out);

// CoverBounds
void skia_rs_graphite_render_cover_bounds_vertex_sksl(RsStringSink sink, void* ctx);
void skia_rs_graphite_render_cover_bounds_instance(bool is_inverted_shape,
                                                   const int32_t scissor_ltrb[4],
                                                   const float styled_bounds_ltrb[4],
                                                   const float m16[16],
                                                   float depth,
                                                   uint32_t ssbo_index,
                                                   RsCoverBoundsInstance* out);

// CoverageMask
void skia_rs_graphite_render_coverage_mask_vertex_sksl(RsStringSink sink, void* ctx);
void skia_rs_graphite_render_coverage_mask_textures_sksl(
        bool separate, int32_t set_idx, int32_t* next_binding_index, RsStringSink sink, void* ctx);
const char* skia_rs_graphite_render_coverage_mask_fragment_coverage_sksl();
void skia_rs_graphite_render_coverage_mask_instance(const float mask_to_device_m16[16],
                                                    const float mask_bounds_ltrb[4],
                                                    const float draw_bounds_ltrb[4],
                                                    bool inverted,
                                                    int32_t tex_origin_x,
                                                    int32_t tex_origin_y,
                                                    int32_t proxy_w,
                                                    int32_t proxy_h,
                                                    const float local_to_device_m16[16],
                                                    float depth,
                                                    uint32_t ssbo_index,
                                                    RsCoverageMaskInstance* out);
void skia_rs_graphite_render_coverage_mask_uniforms(const float mask_to_device_m16[16],
                                                    int32_t proxy_w,
                                                    int32_t proxy_h,
                                                    RsCoverageMaskUniforms* out);

}  // extern "C"

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// AnalyticBlurRenderStep
// ============================================================================

AnalyticBlurRenderStep::AnalyticBlurRenderStep(Layout layout)
        : RenderStep(layout,
                     RenderStepID::kAnalyticBlur,
                     Flags::kPerformsShading | Flags::kHasTextures
                                             | Flags::kEmitsCoverage
                                             | Flags::kNoSelfIntersections
                                             | Flags::kAppendVertices,
                     /*uniforms=*/
                     {{"localToDevice", SkSLType::kFloat4x4},
                      {"deviceToScaledShape", SkSLType::kFloat3x3},
                      {"shapeData", SkSLType::kFloat4},
                      {"blurData", SkSLType::kHalf2},
                      {"shapeType", SkSLType::kInt},
                      {"depth", SkSLType::kFloat}},
                     PrimitiveType::kTriangles,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/ {},
                     /*appendAttrs=*/
                     {{{"position", VertexAttribType::kFloat2, SkSLType::kFloat2},
                      {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}}},
                     /*storageUniforms=*/{},
                     /*varyings=*/
                     {{{"scaledShapeCoords", SkSLType::kFloat2}}}) {}

std::string AnalyticBlurRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_analytic_blur_vertex_sksl(assign_string_sink, &out);
    return out;
}

std::string AnalyticBlurRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& bindingReqs, int* nextBindingIndex) const {
    std::string out;
    skia_rs_graphite_render_analytic_blur_textures_sksl(
            bindingReqs.fSeparateTextureAndSamplerBinding,
            bindingReqs.fTextureSamplerSetIdx,
            nextBindingIndex,
            assign_string_sink,
            &out);
    return out;
}

const char* AnalyticBlurRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_analytic_blur_fragment_coverage_sksl();
}

void AnalyticBlurRenderStep::writeVertices(DrawWriter* writer,
                                           StorageContext* /*storageContext*/,
                                           const DrawParams& params,
                                           uint32_t ssboIndex) const {
    const Rect& r = params.geometry().analyticBlurMask().drawBounds();
    RsAnalyticBlurVertex vertsData[6];
    skia_rs_graphite_render_analytic_blur_vertices(
            r.left(), r.top(), r.right(), r.bot(), ssboIndex, vertsData);
    DrawWriter::Vertices verts{*writer};
    verts.append(6) << VertexWriter::Array<RsAnalyticBlurVertex>(vertsData, 6);
}

void AnalyticBlurRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                      PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)

    gatherer->write(params.transform().matrix());

    const AnalyticBlurMask& blur = params.geometry().analyticBlurMask();
    gatherer->write(blur.deviceToScaledShape().asM33());
    gatherer->write(blur.shapeData().asSkRect());
    gatherer->writeHalf(blur.blurData());
    const int shapeType = static_cast<int>(blur.shapeType());
    gatherer->write(shapeType);
    gatherer->write(params.order().depthAsFloat());

    SkSamplingOptions samplingOptions =
            skia_rs_graphite_render_analytic_blur_use_linear_filter(shapeType)
                    ? SkFilterMode::kLinear
                    : SkFilterMode::kNearest;
    gatherer->add(blur.refProxy(), {samplingOptions, SkTileMode::kClamp});
}

// ============================================================================
// AnalyticRRectBlurRenderStep
// ============================================================================

AnalyticRRectBlurRenderStep::AnalyticRRectBlurRenderStep(Layout layout,
                                                         StaticBufferManager* bufferManager)
        : RenderStep(layout,
                     RenderStepID::kAnalyticRRectBlur,
                     Flags::kPerformsShading | Flags::kHasTextures
                                             | Flags::kEmitsCoverage
                                             | Flags::kNoSelfIntersections
                                             | Flags::kAppendInstances,
                     /*uniforms=*/
                     {{"rect", SkSLType::kFloat4},
                      {"drawPad", SkSLType::kFloat2},
                      {"doFastPath", SkSLType::kFloat},
                      {"sqrtHalfOverSigma", SkSLType::kHalf2},
                      {"rrectRadii", SkSLType::kFloat4, 2},
                      {"blurRadius", SkSLType::kFloat2},
                      {"circleParams", SkSLType::kFloat2}},
                     PrimitiveType::kTriangles,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/
                     {{"gridAndBevel", VertexAttribType::kInt4, SkSLType::kInt4},
                      {"cellID", VertexAttribType::kUInt, SkSLType::kUInt}},
                     /*appendAttrs=*/
                     {{"bounds0", VertexAttribType::kFloat4, SkSLType::kFloat4},
                      {"bounds1", VertexAttribType::kFloat4, SkSLType::kFloat4},
                      {"bounds2", VertexAttribType::kFloat4, SkSLType::kFloat4},
                      {"cornerSafeBounds", VertexAttribType::kFloat4, SkSLType::kFloat4},
                      {"canSaturateEdge", VertexAttribType::kUInt, SkSLType::kUInt},
                      {"localToDevice0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"localToDevice1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"localToDevice2", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                      {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}},
                     /*storageUniforms=*/{},
                     /*varyings=*/
                     {{"scaledShapeCoords", SkSLType::kFloat2},
                      {"vFlags", SkSLType::kHalf4}}) {
    constexpr int kVertexCount = 104;
    constexpr int kIndexCount = 162;
    if (VertexWriter vw = bufferManager->getVertexWriter(
                kVertexCount, sizeof(RsAnalyticRRectBlurVertex), &fVertexBuffer)) {
        RsAnalyticRRectBlurVertex verts[kVertexCount];
        skia_rs_graphite_render_analytic_rrect_blur_static_vertices(verts);
        vw << VertexWriter::Array<RsAnalyticRRectBlurVertex>(verts, kVertexCount);
    }
    if (VertexWriter iw = bufferManager->getIndexWriter(
                sizeof(uint16_t) * kIndexCount, &fIndexBuffer)) {
        uint16_t indices[kIndexCount];
        skia_rs_graphite_render_analytic_rrect_blur_static_indices(indices);
        iw << VertexWriter::Array<uint16_t>(indices, kIndexCount);
    }
}

std::string AnalyticRRectBlurRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_analytic_rrect_blur_vertex_sksl(assign_string_sink, &out);
    return out;
}

std::string AnalyticRRectBlurRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& bindingReqs, int* nextBindingIndex) const {
    std::string out;
    skia_rs_graphite_render_analytic_rrect_blur_textures_sksl(
            bindingReqs.fSeparateTextureAndSamplerBinding,
            bindingReqs.fTextureSamplerSetIdx,
            nextBindingIndex,
            assign_string_sink,
            &out);
    return out;
}

const char* AnalyticRRectBlurRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_analytic_rrect_blur_fragment_coverage_sksl();
}

void AnalyticRRectBlurRenderStep::writeVertices(DrawWriter* writer,
                                                StorageContext* /*storageContext*/,
                                                const DrawParams& params,
                                                uint32_t ssboIndex) const {
    constexpr int kIndexCount = 162;
    const AnalyticRRectBlurMask& blur = params.geometry().analyticRRectBlurMask();
    SkRect rect = blur.rrect().getBounds();
    SkSpan<const SkVector> radii = blur.rrect().radii();
    const float rectLtrb[4] = {rect.fLeft, rect.fTop, rect.fRight, rect.fBottom};
    const float radii8[8] = {
            radii[0].fX, radii[0].fY, radii[1].fX, radii[1].fY,
            radii[2].fX, radii[2].fY, radii[3].fX, radii[3].fY};

    RsAnalyticRRectBlurInstance inst{};
    skia_rs_graphite_render_analytic_rrect_blur_instance(
            rectLtrb,
            radii8,
            blur.drawPadX(),
            blur.drawPadY(),
            blur.isCircleBlur(),
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.order().depthAsFloat(),
            ssboIndex,
            &inst);

    DrawWriter::Instances instances{*writer, fVertexBuffer, fIndexBuffer, kIndexCount};
    instances.append(1) << VertexWriter::Array<float>(inst.x_bounds, 6)
                        << VertexWriter::Array<float>(inst.y_bounds, 6)
                        << VertexWriter::Array<float>(inst.corner_safe_bounds, 4)
                        << inst.can_saturate_edge
                        << VertexWriter::Array<float>(inst.mat, 9)
                        << inst.depth
                        << inst.ssbo_index;
}

void AnalyticRRectBlurRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                          PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)

    const AnalyticRRectBlurMask& blur = params.geometry().analyticRRectBlurMask();
    const SkRRect& rrect = blur.rrect();
    SkSpan<const SkVector> radii = rrect.radii();
    SkRect bounds = rrect.getBounds();
    const float rectLtrb[4] = {bounds.fLeft, bounds.fTop, bounds.fRight, bounds.fBottom};
    const float radii8[8] = {
            radii[0].fX, radii[0].fY, radii[1].fX, radii[1].fY,
            radii[2].fX, radii[2].fY, radii[3].fX, radii[3].fY};
    SkV2 localSigma = blur.localSigma();
    SkV2 cp = blur.isCircleBlur() ? blur.circleParams() : SkV2{0.f, 0.f};

    RsAnalyticRRectBlurUniforms u{};
    skia_rs_graphite_render_analytic_rrect_blur_uniforms(
            rectLtrb, radii8, localSigma.x, localSigma.y, blur.isCircleBlur(), cp.x, cp.y, &u);

    gatherer->write(bounds);
    gatherer->write(blur.drawPad());
    gatherer->write(u.do_fast_path);
    gatherer->writeHalf(SkV2{u.sqrt_half_over_sigma[0], u.sqrt_half_over_sigma[1]});
    const SkV4 radiiArr[2] = {
            SkV4{u.radii_arr[0][0], u.radii_arr[0][1], u.radii_arr[0][2], u.radii_arr[0][3]},
            SkV4{u.radii_arr[1][0], u.radii_arr[1][1], u.radii_arr[1][2], u.radii_arr[1][3]}};
    gatherer->writeArray(SkSpan(radiiArr, 2));
    gatherer->write(SkSize{u.blur_radius[0], u.blur_radius[1]});
    gatherer->write(SkV2{u.circle_params[0], u.circle_params[1]});

    gatherer->add(blur.refCdfProxy(), {SkFilterMode::kLinear, SkTileMode::kClamp});
}

// ============================================================================
// AnalyticRRectRenderStep
// ============================================================================

AnalyticRRectRenderStep::AnalyticRRectRenderStep(Layout layout, StaticBufferManager* bufferManager)
        : RenderStep(layout,
                     RenderStepID::kAnalyticRRect,
                     Flags::kPerformsShading | Flags::kEmitsCoverage
                                             | Flags::kOutsetBoundsForAA
                                             | Flags::kUseNonAAInnerFill
                                             | Flags::kNoSelfIntersections
                                             | Flags::kAppendInstances,
                     /*uniforms=*/{},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/{{
                             {"cornerID", VertexAttribType::kUInt, SkSLType::kUInt},
                             {"position", VertexAttribType::kFloat2, SkSLType::kFloat2},
                             {"normal", VertexAttribType::kFloat2, SkSLType::kFloat2},
                             {"normalScale", VertexAttribType::kFloat, SkSLType::kFloat},
                             {"centerWeight", VertexAttribType::kFloat, SkSLType::kFloat}
                     }},
                     /*appendAttrs=*/{{
                             {"xRadiiOrFlags", VertexAttribType::kFloat4, SkSLType::kFloat4},
                             {"radiiOrQuadXs", VertexAttribType::kFloat4, SkSLType::kFloat4},
                             {"ltrbOrQuadYs", VertexAttribType::kFloat4, SkSLType::kFloat4},
                             {"center", VertexAttribType::kFloat4, SkSLType::kFloat4},
                             {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                             {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                             {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}
                     }},
                     /*storageUniforms=*/{},
                     /*varyings=*/{{
                             {"jacobian", SkSLType::kFloat4},
                             {"edgeDistances", SkSLType::kFloat4},
#ifdef SK_DISABLE_GRAPHITE_NONINTEGRAL_VARYINGS_FLAT_INTERPOLATION
                             {"xRadii", SkSLType::kFloat4},
                             {"yRadii", SkSLType::kFloat4},
                             {"strokeParams", SkSLType::kFloat2},
#else
                             {"xRadii", SkSLType::kFloat4, Interpolation::kFlat},
                             {"yRadii", SkSLType::kFloat4, Interpolation::kFlat},
                             {"strokeParams", SkSLType::kFloat2, Interpolation::kFlat},
#endif
                             {"perPixelControl", SkSLType::kFloat2},
                     }}) {
    constexpr int kVertexCount = 36;
    constexpr int kIndexCount = 73;
    if (VertexWriter vw = bufferManager->getVertexWriter(
                kVertexCount, sizeof(RsAnalyticRRectVertex), &fVertexBuffer)) {
        RsAnalyticRRectVertex verts[kVertexCount];
        skia_rs_graphite_render_analytic_rrect_static_vertices(verts);
        vw << VertexWriter::Array<RsAnalyticRRectVertex>(verts, kVertexCount);
    }
    if (VertexWriter iw = bufferManager->getIndexWriter(
                sizeof(uint16_t) * kIndexCount, &fIndexBuffer)) {
        uint16_t indices[kIndexCount];
        skia_rs_graphite_render_analytic_rrect_static_indices(indices);
        iw << VertexWriter::Array<uint16_t>(indices, kIndexCount);
    }
}

AnalyticRRectRenderStep::~AnalyticRRectRenderStep() {}

std::string AnalyticRRectRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_analytic_rrect_vertex_sksl(assign_string_sink, &out);
    return out;
}

const char* AnalyticRRectRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_analytic_rrect_fragment_coverage_sksl();
}

void AnalyticRRectRenderStep::writeVertices(DrawWriter* writer,
                                            StorageContext* /*storageContext*/,
                                            const DrawParams& params,
                                            uint32_t ssboIndex) const {
    constexpr int kIndexCount = 73;
    SkASSERT(params.geometry().isShape() || params.geometry().isEdgeAAQuad());

    Rect bounds = params.geometry().bounds();
    RsAnalyticRRectInput inp{};
    inp.is_stroke = params.isStroke();
    if (inp.is_stroke) {
        inp.stroke_half_width = params.strokeStyle().halfWidth();
        inp.stroke_join_limit = params.strokeStyle().joinLimit();
        inp.stroke_cap = static_cast<uint8_t>(params.strokeStyle().cap());
    }
    inp.bounds_ltrb[0] = bounds.left();
    inp.bounds_ltrb[1] = bounds.top();
    inp.bounds_ltrb[2] = bounds.right();
    inp.bounds_ltrb[3] = bounds.bot();
    inp.local_aa_radius = params.transform().localAARadius(bounds);

    if (params.geometry().isEdgeAAQuad()) {
        inp.kind = 0;  // EdgeAAQuad
        const EdgeAAQuad& quad = params.geometry().edgeAAQuad();
        inp.quad_is_rect = quad.isRect();
        inp.quad_edge_flags = static_cast<uint8_t>(quad.edgeFlags().value());
        quad.xs().store(inp.quad_xs);
        quad.ys().store(inp.quad_ys);
    } else {
        const Shape& shape = params.geometry().shape();
        if (shape.isLine()) {
            inp.kind = 1;
            shape.line().store(inp.line);
        } else if (shape.isRect()) {
            inp.kind = 2;
        } else {
            SkASSERT(shape.isRRect());
            inp.kind = 3;
            const SkRRect& rr = shape.rrect();
            inp.rrect_is_rect = rr.isRect();
            inp.x_radii[0] = rr.radii(SkRRect::kUpperLeft_Corner).fX;
            inp.x_radii[1] = rr.radii(SkRRect::kUpperRight_Corner).fX;
            inp.x_radii[2] = rr.radii(SkRRect::kLowerRight_Corner).fX;
            inp.x_radii[3] = rr.radii(SkRRect::kLowerLeft_Corner).fX;
            inp.y_radii[0] = rr.radii(SkRRect::kUpperLeft_Corner).fY;
            inp.y_radii[1] = rr.radii(SkRRect::kUpperRight_Corner).fY;
            inp.y_radii[2] = rr.radii(SkRRect::kLowerRight_Corner).fY;
            inp.y_radii[3] = rr.radii(SkRRect::kLowerLeft_Corner).fY;
        }
    }

    std::memcpy(inp.m, SkMatrixPriv::M44ColMajor(params.transform().matrix()), sizeof(inp.m));
    inp.depth = params.order().depthAsFloat();
    inp.ssbo_index = ssboIndex;

    RsAnalyticRRectInstance inst{};
    skia_rs_graphite_render_analytic_rrect_instance(&inp, &inst);

    DrawWriter::Instances instance{*writer, fVertexBuffer, fIndexBuffer, kIndexCount};
    instance.append(1) << VertexWriter::Array<float>(inst.x_radii_or_flags, 4)
                       << VertexWriter::Array<float>(inst.radii_or_quad_xs, 4)
                       << VertexWriter::Array<float>(inst.ltrb_or_quad_ys, 4)
                       << VertexWriter::Array<float>(inst.center, 4)
                       << inst.depth
                       << inst.ssbo_index
                       << VertexWriter::Array<float>(inst.mat, 9);
}

void AnalyticRRectRenderStep::writeUniformsAndTextures(const DrawParams&,
                                                       PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
}

// ============================================================================
// PerEdgeAAQuadRenderStep
// ============================================================================

PerEdgeAAQuadRenderStep::PerEdgeAAQuadRenderStep(Layout layout, StaticBufferManager* bufferManager)
        : RenderStep(layout,
                     RenderStepID::kPerEdgeAAQuad,
                     Flags::kPerformsShading | Flags::kEmitsCoverage
                                             | Flags::kOutsetBoundsForAA
                                             | Flags::kUseNonAAInnerFill
                                             | Flags::kNoSelfIntersections
                                             | Flags::kAppendInstances,
                     /*uniforms=*/{},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/{{
                             {"cornerID", VertexAttribType::kUInt, SkSLType::kUInt},
                             {"normal", VertexAttribType::kFloat2, SkSLType::kFloat2},
                     }},
                     /*appendAttrs=*/{{
                             {"edgeFlags", VertexAttribType::kUByte4_norm, SkSLType::kFloat4},
                             {"quadXs", VertexAttribType::kFloat4, SkSLType::kFloat4},
                             {"quadYs", VertexAttribType::kFloat4, SkSLType::kFloat4},
                             {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                             {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                             {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     /*storageUniforms=*/{},
                     /*varyings=*/{{
                             {"edgeDistances", SkSLType::kFloat4},
                     }}) {
    constexpr int kVertexCount = 16;
    constexpr int kIndexCount = 29;
    if (VertexWriter vw = bufferManager->getVertexWriter(
                kVertexCount, sizeof(RsPerEdgeAAQuadVertex), &fVertexBuffer)) {
        RsPerEdgeAAQuadVertex verts[kVertexCount];
        skia_rs_graphite_render_per_edge_aa_quad_static_vertices(verts);
        vw << VertexWriter::Array<RsPerEdgeAAQuadVertex>(verts, kVertexCount);
    }
    if (VertexWriter iw = bufferManager->getIndexWriter(
                sizeof(uint16_t) * kIndexCount, &fIndexBuffer)) {
        uint16_t indices[kIndexCount];
        skia_rs_graphite_render_per_edge_aa_quad_static_indices(indices);
        iw << VertexWriter::Array<uint16_t>(indices, kIndexCount);
    }
}

PerEdgeAAQuadRenderStep::~PerEdgeAAQuadRenderStep() {}

std::string PerEdgeAAQuadRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_per_edge_aa_quad_vertex_sksl(assign_string_sink, &out);
    return out;
}

const char* PerEdgeAAQuadRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_per_edge_aa_quad_fragment_coverage_sksl();
}

void PerEdgeAAQuadRenderStep::writeVertices(DrawWriter* writer,
                                            StorageContext* /*storageContext*/,
                                            const DrawParams& params,
                                            uint32_t ssboIndex) const {
    constexpr int kIndexCount = 29;
    SkASSERT(params.geometry().isEdgeAAQuad());
    const EdgeAAQuad& quad = params.geometry().edgeAAQuad();

    float xs[4], ys[4];
    quad.xs().store(xs);
    quad.ys().store(ys);

    RsPerEdgeAAQuadInstance inst{};
    skia_rs_graphite_render_per_edge_aa_quad_instance(
            quad.isRect(),
            static_cast<uint8_t>(quad.edgeFlags().value()),
            xs,
            ys,
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.order().depthAsFloat(),
            ssboIndex,
            &inst);

    DrawWriter::Instances instance{*writer, fVertexBuffer, fIndexBuffer, kIndexCount};
    instance.append(1) << VertexWriter::Array<uint8_t>(inst.edge_flags, 4)
                       << VertexWriter::Array<float>(inst.quad_xs, 4)
                       << VertexWriter::Array<float>(inst.quad_ys, 4)
                       << inst.depth
                       << inst.ssbo_index
                       << VertexWriter::Array<float>(inst.mat, 9);
}

void PerEdgeAAQuadRenderStep::writeUniformsAndTextures(const DrawParams&,
                                                       PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
}

// ============================================================================
// CircularArcRenderStep
// ============================================================================

CircularArcRenderStep::CircularArcRenderStep(Layout layout, StaticBufferManager* bufferManager)
        : RenderStep(layout,
                     RenderStepID::kCircularArc,
                     Flags::kPerformsShading | Flags::kEmitsCoverage
                                             | Flags::kOutsetBoundsForAA
                                             | Flags::kAppendInstances
                                             | Flags::kNoSelfIntersections,
                     /*uniforms=*/{},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/{{
                             {"position", VertexAttribType::kFloat3, SkSLType::kFloat3},
                     }},
                     /*appendAttrs=*/{{
                             {"centerScales", VertexAttribType::kFloat4, SkSLType::kFloat4},
                             {"radiiAndFlags", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"geoClipPlane", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"fragClipPlane0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"fragClipPlane1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"inRoundCapPos", VertexAttribType::kFloat4, SkSLType::kFloat4},
                             {"inRoundCapRadius", VertexAttribType::kFloat, SkSLType::kFloat},
                             {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                             {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                             {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                             {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3},
                     }},
                     /*storageUniforms=*/{},
                     /*varyings=*/{{
                             {"circleEdge", SkSLType::kFloat4},
                             {"clipPlane", SkSLType::kFloat3},
                             {"isectPlane", SkSLType::kFloat3},
                             {"unionPlane", SkSLType::kFloat3},
                             {"roundCapRadius", SkSLType::kFloat},
                             {"roundCapPos", SkSLType::kFloat4},
                     }}) {
    constexpr int kVertexCount = 18;
    if (VertexWriter vw = bufferManager->getVertexWriter(
                kVertexCount, sizeof(SkV3), &fVertexBuffer)) {
        float verts[kVertexCount * 3];
        skia_rs_graphite_render_circular_arc_static_vertices(verts);
        vw << VertexWriter::Array<float>(verts, kVertexCount * 3);
    }
}

CircularArcRenderStep::~CircularArcRenderStep() {}

std::string CircularArcRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_circular_arc_vertex_sksl(assign_string_sink, &out);
    return out;
}

const char* CircularArcRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_circular_arc_fragment_coverage_sksl();
}

void CircularArcRenderStep::writeVertices(DrawWriter* writer,
                                          StorageContext* /*storageContext*/,
                                          const DrawParams& params,
                                          uint32_t ssboIndex) const {
    constexpr int kVertexCount = 18;
    SkASSERT(params.geometry().isShape() && params.geometry().shape().isArc());

    const SkArc& arc = params.geometry().shape().arc();
    const SkRect& oval = arc.oval();

    RsCircularArcInput inp{};
    inp.oval_ltrb[0] = oval.fLeft;
    inp.oval_ltrb[1] = oval.fTop;
    inp.oval_ltrb[2] = oval.fRight;
    inp.oval_ltrb[3] = oval.fBottom;
    inp.start_angle_deg = arc.startAngle();
    inp.sweep_angle_deg = arc.sweepAngle();
    inp.is_wedge = arc.isWedge();
    inp.is_stroke = params.isStroke();
    if (inp.is_stroke) {
        inp.stroke_half_width = params.strokeStyle().halfWidth();
        inp.stroke_cap = static_cast<uint8_t>(params.strokeStyle().cap());
    }
    std::memcpy(inp.m, SkMatrixPriv::M44ColMajor(params.transform().matrix()), sizeof(inp.m));
    inp.max_scale_factor = params.transform().maxScaleFactor();
    inp.depth = params.order().depthAsFloat();
    inp.ssbo_index = ssboIndex;

    RsCircularArcInstance inst{};
    skia_rs_graphite_render_circular_arc_instance(&inp, &inst);

    DrawWriter::Instances instance{*writer, fVertexBuffer, {}, kVertexCount};
    instance.append(1) << VertexWriter::Array<float>(inst.center_scales, 4)
                       << VertexWriter::Array<float>(inst.radii_and_flags, 3)
                       << VertexWriter::Array<float>(inst.geo_clip_plane, 3)
                       << VertexWriter::Array<float>(inst.frag_clip_plane0, 3)
                       << VertexWriter::Array<float>(inst.frag_clip_plane1, 3)
                       << VertexWriter::Array<float>(inst.in_round_cap_pos, 4)
                       << inst.in_round_cap_radius
                       << inst.depth
                       << inst.ssbo_index
                       << VertexWriter::Array<float>(inst.mat, 9);
}

void CircularArcRenderStep::writeUniformsAndTextures(const DrawParams&,
                                                     PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
}

// ============================================================================
// CoverBoundsRenderStep
// ============================================================================

CoverBoundsRenderStep::CoverBoundsRenderStep(Layout layout,
                                             RenderStep::RenderStepID renderStepID,
                                             StencilSettings stencilSettings)
        : RenderStep(layout,
                     renderStepID,
                     Flags::kPerformsShading | Flags::kNoSelfIntersections
                                             | Flags::kAppendInstances
                                             | Flags::kInverseFillsScissor,
                     /*uniforms=*/{},
                     PrimitiveType::kTriangleStrip,
                     stencilSettings,
                     /*staticAttrs=*/ {},
                     /*appendAttrs=*/{{{"bounds", VertexAttribType::kFloat4, SkSLType::kFloat4},
                                       {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                                       {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                                       {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                                       {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                                       {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     /*storageUniforms=*/{}) {}

CoverBoundsRenderStep::~CoverBoundsRenderStep() {}

std::unique_ptr<CoverBoundsRenderStep> CoverBoundsRenderStep::NonAAInnerFill(Layout layout) {
    return std::unique_ptr<CoverBoundsRenderStep>(new CoverBoundsRenderStep(
            layout, RenderStepID::kCoverBounds_NonAAFill, /*stencilSettings=*/{}));
}

std::unique_ptr<CoverBoundsRenderStep> CoverBoundsRenderStep::StencilCover(
        Layout layout, bool inverseFill) {
    RenderStepID id = inverseFill ? RenderStepID::kCoverBounds_InverseCover
                                  : RenderStepID::kCoverBounds_RegularCover;
    StencilSettings stencil = inverseFill ? kInverseCoverPass : kRegularCoverPass;
    return std::unique_ptr<CoverBoundsRenderStep>(new CoverBoundsRenderStep(layout, id, stencil));
}

std::string CoverBoundsRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_cover_bounds_vertex_sksl(assign_string_sink, &out);
    return out;
}

void CoverBoundsRenderStep::writeVertices(DrawWriter* writer,
                                          StorageContext* /*storageContext*/,
                                          const DrawParams& params,
                                          uint32_t ssboIndex) const {
    const bool isInverted = params.geometry().isShape() && params.geometry().shape().inverted();
    const SkIRect sc = params.scissor();
    const int32_t scLtrb[4] = {sc.left(), sc.top(), sc.right(), sc.bottom()};
    float sbLtrb[4] = {0.f, 0.f, 0.f, 0.f};
    if (!isInverted) {
        SkASSERT(!params.isStroke() || params.strokeStyle().halfWidth() > 0.f);
        params.styledBounds().ltrb().store(sbLtrb);
    }

    RsCoverBoundsInstance inst{};
    skia_rs_graphite_render_cover_bounds_instance(
            isInverted,
            scLtrb,
            sbLtrb,
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.order().depthAsFloat(),
            ssboIndex,
            &inst);

    DrawWriter::Instances instances{*writer, {}, {}, 4};
    instances.append(1) << VertexWriter::Array<float>(inst.bounds, 4)
                        << inst.depth
                        << inst.ssbo_index
                        << VertexWriter::Array<float>(inst.mat, 9);
}

void CoverBoundsRenderStep::writeUniformsAndTextures(const DrawParams&,
                                                     PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
}

// ============================================================================
// CoverageMaskRenderStep
// ============================================================================

CoverageMaskRenderStep::CoverageMaskRenderStep(Layout layout)
        : RenderStep(layout,
                     RenderStepID::kCoverageMask,
                     Flags::kPerformsShading | Flags::kHasTextures
                                             | Flags::kEmitsCoverage
                                             | Flags::kOutsetBoundsForAA
                                             | Flags::kInverseFillsScissor
                                             | Flags::kNoSelfIntersections
                                             | Flags::kAppendInstances
                                             | Flags::kFloat3LocalCoords,
                     /*uniforms=*/{{"maskToDeviceRemainder", SkSLType::kFloat3x3}},
                     PrimitiveType::kTriangleStrip,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/ {},
                     /*appendAttrs=*/
                     {{{"drawBounds", VertexAttribType::kFloat4 , SkSLType::kFloat4},
                      {"maskBoundsIn", VertexAttribType::kUShort4_norm, SkSLType::kFloat4},
                      {"deviceOrigin", VertexAttribType::kFloat2, SkSLType::kFloat2},
                      {"depth"     , VertexAttribType::kFloat, SkSLType::kFloat},
                      {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                      {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                      {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     /*storageUniforms=*/{},
                     /*varyings=*/
                     {{{"maskBounds"   , SkSLType::kFloat4},
                      {"textureCoords", SkSLType::kFloat2},
                      {"invert", SkSLType::kHalf}}}) {}

std::string CoverageMaskRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_coverage_mask_vertex_sksl(assign_string_sink, &out);
    return out;
}

std::string CoverageMaskRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& bindingReqs, int* nextBindingIndex) const {
    std::string out;
    skia_rs_graphite_render_coverage_mask_textures_sksl(
            bindingReqs.fSeparateTextureAndSamplerBinding,
            bindingReqs.fTextureSamplerSetIdx,
            nextBindingIndex,
            assign_string_sink,
            &out);
    return out;
}

const char* CoverageMaskRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_coverage_mask_fragment_coverage_sksl();
}

bool CoverageMaskRenderStep::usesUniformsInFragmentSkSL() const { return false; }

void CoverageMaskRenderStep::writeVertices(DrawWriter* dw,
                                           StorageContext* /*storageContext*/,
                                           const DrawParams& params,
                                           uint32_t ssboIndex) const {
    const CoverageMaskShape& coverageMask = params.geometry().coverageMaskShape();
    const TextureProxy* proxy = coverageMask.textureProxy();
    SkASSERT(proxy);

    float maskBoundsLtrb[4];
    float drawBoundsLtrb[4];
    coverageMask.bounds().ltrb().store(maskBoundsLtrb);
    params.drawBounds().ltrb().store(drawBoundsLtrb);

    RsCoverageMaskInstance inst{};
    skia_rs_graphite_render_coverage_mask_instance(
            SkMatrixPriv::M44ColMajor(coverageMask.maskToDevice()),
            maskBoundsLtrb,
            drawBoundsLtrb,
            coverageMask.inverted(),
            coverageMask.textureOrigin().x(),
            coverageMask.textureOrigin().y(),
            proxy->dimensions().width(),
            proxy->dimensions().height(),
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.order().depthAsFloat(),
            ssboIndex,
            &inst);

    DrawWriter::Instances instances(*dw, {}, {}, 4);
    instances.append(1) << VertexWriter::Array<float>(inst.draw_bounds, 4)
                        << VertexWriter::Array<uint16_t>(inst.mask_bounds_unorm16, 4)
                        << VertexWriter::Array<float>(inst.device_origin, 2)
                        << inst.depth
                        << inst.ssbo_index
                        << VertexWriter::Array<float>(inst.mat, 9);
}

void CoverageMaskRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                      PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)

    const CoverageMaskShape& coverageMask = params.geometry().coverageMaskShape();
    const TextureProxy* proxy = coverageMask.textureProxy();
    SkASSERT(proxy);

    RsCoverageMaskUniforms u{};
    skia_rs_graphite_render_coverage_mask_uniforms(
            SkMatrixPriv::M44ColMajor(coverageMask.maskToDevice()),
            proxy->dimensions().width(),
            proxy->dimensions().height(),
            &u);

    SkMatrix maskToDeviceRemainder;
    maskToDeviceRemainder.set9(u.mask_to_device_remainder_m33);

    gatherer->write(maskToDeviceRemainder);
    gatherer->add(sk_ref_sp(proxy), {u.pixel_aligned ? SkFilterMode::kNearest
                                                     : SkFilterMode::kLinear,
                                     SkTileMode::kClamp});
}

}  // namespace skgpu::graphite
