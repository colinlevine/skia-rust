/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-render` (Shape/Blur/Cover/Mask RenderSteps).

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
#include "src/rust_bridge/gen/skia_rs_graphite_render.h"

#include <array>
#include <cstdint>
#include <cstring>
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

template <typename V, size_t VC, size_t IC, typename FillV, typename FillI>
void init_static_buffers(skgpu::graphite::StaticBufferManager* bm,
                         skgpu::graphite::BindBufferInfo* vb,
                         skgpu::graphite::BindBufferInfo* ib,
                         FillV&& fillV, FillI&& fillI) {
    if (auto vw = bm->getVertexWriter(VC, sizeof(V), vb)) {
        V verts[VC];
        fillV(verts);
        vw << skgpu::VertexWriter::Array<V>(verts, VC);
    }
    if (auto iw = bm->getIndexWriter(sizeof(uint16_t) * IC, ib)) {
        uint16_t indices[IC];
        fillI(indices);
        iw << skgpu::VertexWriter::Array<uint16_t>(indices, IC);
    }
}

static_assert(sizeof(FfiAnalyticBlurVertex) == 12 && sizeof(FfiAnalyticRRectBlurVertex) == 20 &&
              sizeof(FfiAnalyticRRectVertex) == 28 && sizeof(FfiPerEdgeAAQuadVertex) == 12);

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// AnalyticBlurRenderStep
// ============================================================================

AnalyticBlurRenderStep::AnalyticBlurRenderStep(Layout layout)
        : RenderStep(layout, RenderStepID::kAnalyticBlur,
                     Flags::kPerformsShading | Flags::kHasTextures | Flags::kEmitsCoverage |
                     Flags::kNoSelfIntersections | Flags::kAppendVertices,
                     {{"localToDevice", SkSLType::kFloat4x4}, {"deviceToScaledShape", SkSLType::kFloat3x3},
                      {"shapeData", SkSLType::kFloat4}, {"blurData", SkSLType::kHalf2},
                      {"shapeType", SkSLType::kInt}, {"depth", SkSLType::kFloat}},
                     PrimitiveType::kTriangles, {}, {},
                     {{{"position", VertexAttribType::kFloat2, SkSLType::kFloat2},
                       {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}}},
                     {}, {{{"scaledShapeCoords", SkSLType::kFloat2}}}) {}

std::string AnalyticBlurRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_analytic_blur_vertex_sksl);
}

std::string AnalyticBlurRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& r, int* nextIdx) const {
    return ffi_str([&](FfiStringSink s, void* c) {
        skia_rs_graphite_render_analytic_blur_textures_sksl(
                r.fSeparateTextureAndSamplerBinding, r.fTextureSamplerSetIdx, nextIdx, s, c);
    });
}

const char* AnalyticBlurRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_analytic_blur_fragment_coverage_sksl();
}

void AnalyticBlurRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                           const DrawParams& params, uint32_t ssboIndex) const {
    const Rect& r = params.geometry().analyticBlurMask().drawBounds();
    FfiAnalyticBlurVertex vertsData[6];
    skia_rs_graphite_render_analytic_blur_vertices(r.left(), r.top(), r.right(), r.bot(), ssboIndex, vertsData);
    DrawWriter::Vertices{*writer}.append(6) << VertexWriter::Array<FfiAnalyticBlurVertex>(vertsData, 6);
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
    gatherer->add(blur.refProxy(),
                  {skia_rs_graphite_render_analytic_blur_use_linear_filter(shapeType)
                           ? SkFilterMode::kLinear : SkFilterMode::kNearest,
                   SkTileMode::kClamp});
}

// ============================================================================
// AnalyticRRectBlurRenderStep
// ============================================================================

AnalyticRRectBlurRenderStep::AnalyticRRectBlurRenderStep(Layout layout, StaticBufferManager* bm)
        : RenderStep(layout, RenderStepID::kAnalyticRRectBlur,
                     Flags::kPerformsShading | Flags::kHasTextures | Flags::kEmitsCoverage |
                     Flags::kNoSelfIntersections | Flags::kAppendInstances,
                     {{"rect", SkSLType::kFloat4}, {"drawPad", SkSLType::kFloat2},
                      {"doFastPath", SkSLType::kFloat}, {"sqrtHalfOverSigma", SkSLType::kHalf2},
                      {"rrectRadii", SkSLType::kFloat4, 2}, {"blurRadius", SkSLType::kFloat2},
                      {"circleParams", SkSLType::kFloat2}},
                     PrimitiveType::kTriangles, {},
                     {{"gridAndBevel", VertexAttribType::kInt4, SkSLType::kInt4},
                      {"cellID", VertexAttribType::kUInt, SkSLType::kUInt}},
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
                     {}, {{"scaledShapeCoords", SkSLType::kFloat2}, {"vFlags", SkSLType::kHalf4}}) {
    init_static_buffers<FfiAnalyticRRectBlurVertex, 104, 162>(
            bm, &fVertexBuffer, &fIndexBuffer,
            skia_rs_graphite_render_analytic_rrect_blur_static_vertices,
            skia_rs_graphite_render_analytic_rrect_blur_static_indices);
}

std::string AnalyticRRectBlurRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_analytic_rrect_blur_vertex_sksl);
}

std::string AnalyticRRectBlurRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& r, int* nextIdx) const {
    return ffi_str([&](FfiStringSink s, void* c) {
        skia_rs_graphite_render_analytic_rrect_blur_textures_sksl(
                r.fSeparateTextureAndSamplerBinding, r.fTextureSamplerSetIdx, nextIdx, s, c);
    });
}

const char* AnalyticRRectBlurRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_analytic_rrect_blur_fragment_coverage_sksl();
}

void AnalyticRRectBlurRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                                const DrawParams& params, uint32_t ssboIndex) const {
    const AnalyticRRectBlurMask& blur = params.geometry().analyticRRectBlurMask();
    SkRect rect = blur.rrect().getBounds();
    SkSpan<const SkVector> radii = blur.rrect().radii();
    static_assert(sizeof(SkRect) == 4 * sizeof(float) && sizeof(SkVector) == 2 * sizeof(float));

    FfiAnalyticRRectBlurInstance inst = skia_rs_graphite_render_analytic_rrect_blur_instance(
            &rect.fLeft, &radii[0].fX, blur.drawPadX(), blur.drawPadY(), blur.isCircleBlur(),
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.order().depthAsFloat(), ssboIndex);

    DrawWriter::Instances{*writer, fVertexBuffer, fIndexBuffer, 162}.append(1)
            << VertexWriter::Array<float>(inst.x_bounds, 6)
            << VertexWriter::Array<float>(inst.y_bounds, 6)
            << VertexWriter::Array<float>(inst.corner_safe_bounds, 4)
            << inst.can_saturate_edge
            << VertexWriter::Array<float>(inst.mat, 9) << inst.depth << inst.ssbo_index;
}

void AnalyticRRectBlurRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                          PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)
    const AnalyticRRectBlurMask& blur = params.geometry().analyticRRectBlurMask();
    SkRect bounds = blur.rrect().getBounds();
    SkSpan<const SkVector> radii = blur.rrect().radii();
    SkV2 sigma = blur.localSigma(), cp = blur.isCircleBlur() ? blur.circleParams() : SkV2{0.f, 0.f};

    FfiAnalyticRRectBlurUniforms u = skia_rs_graphite_render_analytic_rrect_blur_uniforms(
            &bounds.fLeft, &radii[0].fX, sigma.x, sigma.y, blur.isCircleBlur(), cp.x, cp.y);

    gatherer->write(bounds);
    gatherer->write(blur.drawPad());
    gatherer->write(u.do_fast_path);
    gatherer->writeHalf(SkV2{u.sqrt_half_over_sigma[0], u.sqrt_half_over_sigma[1]});
    const SkV4 radiiArr[2] = {
            {u.radii_arr[0][0], u.radii_arr[0][1], u.radii_arr[0][2], u.radii_arr[0][3]},
            {u.radii_arr[1][0], u.radii_arr[1][1], u.radii_arr[1][2], u.radii_arr[1][3]}};
    gatherer->writeArray(SkSpan(radiiArr, 2));
    gatherer->write(SkSize{u.blur_radius[0], u.blur_radius[1]});
    gatherer->write(SkV2{u.circle_params[0], u.circle_params[1]});
    gatherer->add(blur.refCdfProxy(), {SkFilterMode::kLinear, SkTileMode::kClamp});
}

// ============================================================================
// AnalyticRRectRenderStep
// ============================================================================

AnalyticRRectRenderStep::AnalyticRRectRenderStep(Layout layout, StaticBufferManager* bm)
        : RenderStep(layout, RenderStepID::kAnalyticRRect,
                     Flags::kPerformsShading | Flags::kEmitsCoverage | Flags::kOutsetBoundsForAA |
                     Flags::kUseNonAAInnerFill | Flags::kNoSelfIntersections | Flags::kAppendInstances,
                     {}, PrimitiveType::kTriangleStrip, {},
                     {{{"cornerID", VertexAttribType::kUInt, SkSLType::kUInt},
                       {"position", VertexAttribType::kFloat2, SkSLType::kFloat2},
                       {"normal", VertexAttribType::kFloat2, SkSLType::kFloat2},
                       {"normalScale", VertexAttribType::kFloat, SkSLType::kFloat},
                       {"centerWeight", VertexAttribType::kFloat, SkSLType::kFloat}}},
                     {{{"xRadiiOrFlags", VertexAttribType::kFloat4, SkSLType::kFloat4},
                       {"radiiOrQuadXs", VertexAttribType::kFloat4, SkSLType::kFloat4},
                       {"ltrbOrQuadYs", VertexAttribType::kFloat4, SkSLType::kFloat4},
                       {"center", VertexAttribType::kFloat4, SkSLType::kFloat4},
                       {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                       {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                       {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                       {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                       {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     {},
                     {{{"jacobian", SkSLType::kFloat4}, {"edgeDistances", SkSLType::kFloat4},
#ifdef SK_DISABLE_GRAPHITE_NONINTEGRAL_VARYINGS_FLAT_INTERPOLATION
                       {"xRadii", SkSLType::kFloat4}, {"yRadii", SkSLType::kFloat4}, {"strokeParams", SkSLType::kFloat2},
#else
                       {"xRadii", SkSLType::kFloat4, Interpolation::kFlat},
                       {"yRadii", SkSLType::kFloat4, Interpolation::kFlat},
                       {"strokeParams", SkSLType::kFloat2, Interpolation::kFlat},
#endif
                       {"perPixelControl", SkSLType::kFloat2}}}) {
    init_static_buffers<FfiAnalyticRRectVertex, 36, 73>(
            bm, &fVertexBuffer, &fIndexBuffer,
            skia_rs_graphite_render_analytic_rrect_static_vertices,
            skia_rs_graphite_render_analytic_rrect_static_indices);
}

AnalyticRRectRenderStep::~AnalyticRRectRenderStep() = default;
std::string AnalyticRRectRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_analytic_rrect_vertex_sksl);
}
const char* AnalyticRRectRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_analytic_rrect_fragment_coverage_sksl();
}

void AnalyticRRectRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                            const DrawParams& params, uint32_t ssboIndex) const {
    SkASSERT(params.geometry().isShape() || params.geometry().isEdgeAAQuad());
    Rect bounds = params.geometry().bounds();
    FfiAnalyticRRectInput inp{};
    inp.is_stroke = params.isStroke();
    if (inp.is_stroke) {
        inp.stroke_half_width = params.strokeStyle().halfWidth();
        inp.stroke_join_limit = params.strokeStyle().joinLimit();
        inp.stroke_cap = static_cast<uint8_t>(params.strokeStyle().cap());
    }
    bounds.ltrb().store(inp.bounds_ltrb);
    inp.local_aa_radius = params.transform().localAARadius(bounds);

    if (params.geometry().isEdgeAAQuad()) {
        inp.kind = 0;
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
            for (int c = 0; c < 4; ++c) {
                SkVector rv = rr.radii(static_cast<SkRRect::Corner>(c));
                inp.x_radii[c] = rv.fX;
                inp.y_radii[c] = rv.fY;
            }
        }
    }

    std::memcpy(inp.m, SkMatrixPriv::M44ColMajor(params.transform().matrix()), sizeof(inp.m));
    inp.depth = params.order().depthAsFloat();
    inp.ssbo_index = ssboIndex;

    FfiAnalyticRRectInstance inst = skia_rs_graphite_render_analytic_rrect_instance(&inp);
    DrawWriter::Instances{*writer, fVertexBuffer, fIndexBuffer, 73}.append(1)
            << VertexWriter::Array<float>(inst.x_radii_or_flags, 4)
            << VertexWriter::Array<float>(inst.radii_or_quad_xs, 4)
            << VertexWriter::Array<float>(inst.ltrb_or_quad_ys, 4)
            << VertexWriter::Array<float>(inst.center, 4)
            << inst.depth << inst.ssbo_index << VertexWriter::Array<float>(inst.mat, 9);
}

void AnalyticRRectRenderStep::writeUniformsAndTextures(const DrawParams&, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
}

// ============================================================================
// PerEdgeAAQuadRenderStep
// ============================================================================

PerEdgeAAQuadRenderStep::PerEdgeAAQuadRenderStep(Layout layout, StaticBufferManager* bm)
        : RenderStep(layout, RenderStepID::kPerEdgeAAQuad,
                     Flags::kPerformsShading | Flags::kEmitsCoverage | Flags::kOutsetBoundsForAA |
                     Flags::kUseNonAAInnerFill | Flags::kNoSelfIntersections | Flags::kAppendInstances,
                     {}, PrimitiveType::kTriangleStrip, {},
                     {{{"cornerID", VertexAttribType::kUInt, SkSLType::kUInt},
                       {"normal", VertexAttribType::kFloat2, SkSLType::kFloat2}}},
                     {{{"edgeFlags", VertexAttribType::kUByte4_norm, SkSLType::kFloat4},
                       {"quadXs", VertexAttribType::kFloat4, SkSLType::kFloat4},
                       {"quadYs", VertexAttribType::kFloat4, SkSLType::kFloat4},
                       {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                       {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                       {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                       {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                       {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     {}, {{{"edgeDistances", SkSLType::kFloat4}}}) {
    init_static_buffers<FfiPerEdgeAAQuadVertex, 16, 29>(
            bm, &fVertexBuffer, &fIndexBuffer,
            skia_rs_graphite_render_per_edge_aa_quad_static_vertices,
            skia_rs_graphite_render_per_edge_aa_quad_static_indices);
}

PerEdgeAAQuadRenderStep::~PerEdgeAAQuadRenderStep() = default;
std::string PerEdgeAAQuadRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_per_edge_aa_quad_vertex_sksl);
}
const char* PerEdgeAAQuadRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_per_edge_aa_quad_fragment_coverage_sksl();
}

void PerEdgeAAQuadRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                            const DrawParams& params, uint32_t ssboIndex) const {
    SkASSERT(params.geometry().isEdgeAAQuad());
    const EdgeAAQuad& quad = params.geometry().edgeAAQuad();
    float xs[4], ys[4];
    quad.xs().store(xs);
    quad.ys().store(ys);
    FfiPerEdgeAAQuadInstance inst = skia_rs_graphite_render_per_edge_aa_quad_instance(
            quad.isRect(), static_cast<uint8_t>(quad.edgeFlags().value()), xs, ys,
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.order().depthAsFloat(), ssboIndex);
    DrawWriter::Instances{*writer, fVertexBuffer, fIndexBuffer, 29}.append(1)
            << VertexWriter::Array<uint8_t>(inst.edge_flags, 4)
            << VertexWriter::Array<float>(inst.quad_xs, 4)
            << VertexWriter::Array<float>(inst.quad_ys, 4)
            << inst.depth << inst.ssbo_index << VertexWriter::Array<float>(inst.mat, 9);
}

void PerEdgeAAQuadRenderStep::writeUniformsAndTextures(const DrawParams&, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
}

// ============================================================================
// CircularArcRenderStep
// ============================================================================

CircularArcRenderStep::CircularArcRenderStep(Layout layout, StaticBufferManager* bm)
        : RenderStep(layout, RenderStepID::kCircularArc,
                     Flags::kPerformsShading | Flags::kEmitsCoverage | Flags::kOutsetBoundsForAA |
                     Flags::kAppendInstances | Flags::kNoSelfIntersections,
                     {}, PrimitiveType::kTriangleStrip, {},
                     {{{"position", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     {{{"centerScales", VertexAttribType::kFloat4, SkSLType::kFloat4},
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
                       {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     {},
                     {{{"circleEdge", SkSLType::kFloat4}, {"clipPlane", SkSLType::kFloat3},
                       {"isectPlane", SkSLType::kFloat3}, {"unionPlane", SkSLType::kFloat3},
                       {"roundCapRadius", SkSLType::kFloat}, {"roundCapPos", SkSLType::kFloat4}}}) {
    if (VertexWriter vw = bm->getVertexWriter(18, sizeof(SkV3), &fVertexBuffer)) {
        float verts[18 * 3];
        skia_rs_graphite_render_circular_arc_static_vertices(verts);
        vw << VertexWriter::Array<float>(verts, 18 * 3);
    }
}

CircularArcRenderStep::~CircularArcRenderStep() = default;
std::string CircularArcRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_circular_arc_vertex_sksl);
}
const char* CircularArcRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_circular_arc_fragment_coverage_sksl();
}

void CircularArcRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                          const DrawParams& params, uint32_t ssboIndex) const {
    SkASSERT(params.geometry().isShape() && params.geometry().shape().isArc());
    const SkArc& arc = params.geometry().shape().arc();
    const SkRect& oval = arc.oval();
    FfiCircularArcInput inp{};
    std::memcpy(inp.oval_ltrb, &oval.fLeft, sizeof(inp.oval_ltrb));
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

    FfiCircularArcInstance inst = skia_rs_graphite_render_circular_arc_instance(&inp);
    DrawWriter::Instances{*writer, fVertexBuffer, {}, 18}.append(1)
            << VertexWriter::Array<float>(inst.center_scales, 4)
            << VertexWriter::Array<float>(inst.radii_and_flags, 3)
            << VertexWriter::Array<float>(inst.geo_clip_plane, 3)
            << VertexWriter::Array<float>(inst.frag_clip_plane0, 3)
            << VertexWriter::Array<float>(inst.frag_clip_plane1, 3)
            << VertexWriter::Array<float>(inst.in_round_cap_pos, 4)
            << inst.in_round_cap_radius << inst.depth << inst.ssbo_index
            << VertexWriter::Array<float>(inst.mat, 9);
}

void CircularArcRenderStep::writeUniformsAndTextures(const DrawParams&, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
}

// ============================================================================
// CoverBoundsRenderStep
// ============================================================================

CoverBoundsRenderStep::CoverBoundsRenderStep(Layout layout, RenderStepID id, StencilSettings stencil)
        : RenderStep(layout, id,
                     Flags::kPerformsShading | Flags::kNoSelfIntersections |
                     Flags::kAppendInstances | Flags::kInverseFillsScissor,
                     {}, PrimitiveType::kTriangleStrip, stencil, {},
                     {{{"bounds", VertexAttribType::kFloat4, SkSLType::kFloat4},
                       {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                       {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                       {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                       {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                       {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     {}) {}

CoverBoundsRenderStep::~CoverBoundsRenderStep() = default;

std::unique_ptr<CoverBoundsRenderStep> CoverBoundsRenderStep::NonAAInnerFill(Layout layout) {
    return std::unique_ptr<CoverBoundsRenderStep>(
            new CoverBoundsRenderStep(layout, RenderStepID::kCoverBounds_NonAAFill, {}));
}

std::unique_ptr<CoverBoundsRenderStep> CoverBoundsRenderStep::StencilCover(Layout layout, bool inv) {
    return std::unique_ptr<CoverBoundsRenderStep>(new CoverBoundsRenderStep(
            layout, inv ? RenderStepID::kCoverBounds_InverseCover : RenderStepID::kCoverBounds_RegularCover,
            inv ? kInverseCoverPass : kRegularCoverPass));
}

std::string CoverBoundsRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_cover_bounds_vertex_sksl);
}

void CoverBoundsRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                          const DrawParams& params, uint32_t ssboIndex) const {
    const bool inv = params.geometry().isShape() && params.geometry().shape().inverted();
    const SkIRect sc = params.scissor();
    float sb[4] = {};
    if (!inv) {
        SkASSERT(!params.isStroke() || params.strokeStyle().halfWidth() > 0.f);
        params.styledBounds().ltrb().store(sb);
    }
    FfiCoverBoundsInstance inst = skia_rs_graphite_render_cover_bounds_instance(
            inv, &sc.fLeft, sb, SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.order().depthAsFloat(), ssboIndex);
    DrawWriter::Instances{*writer, {}, {}, 4}.append(1)
            << VertexWriter::Array<float>(inst.bounds, 4) << inst.depth << inst.ssbo_index
            << VertexWriter::Array<float>(inst.mat, 9);
}

void CoverBoundsRenderStep::writeUniformsAndTextures(const DrawParams&, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
}

// ============================================================================
// CoverageMaskRenderStep
// ============================================================================

CoverageMaskRenderStep::CoverageMaskRenderStep(Layout layout)
        : RenderStep(layout, RenderStepID::kCoverageMask,
                     Flags::kPerformsShading | Flags::kHasTextures | Flags::kEmitsCoverage |
                     Flags::kOutsetBoundsForAA | Flags::kInverseFillsScissor |
                     Flags::kNoSelfIntersections | Flags::kAppendInstances | Flags::kFloat3LocalCoords,
                     {{"maskToDeviceRemainder", SkSLType::kFloat3x3}}, PrimitiveType::kTriangleStrip, {}, {},
                     {{{"drawBounds", VertexAttribType::kFloat4, SkSLType::kFloat4},
                       {"maskBoundsIn", VertexAttribType::kUShort4_norm, SkSLType::kFloat4},
                       {"deviceOrigin", VertexAttribType::kFloat2, SkSLType::kFloat2},
                       {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                       {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt},
                       {"mat0", VertexAttribType::kFloat3, SkSLType::kFloat3},
                       {"mat1", VertexAttribType::kFloat3, SkSLType::kFloat3},
                       {"mat2", VertexAttribType::kFloat3, SkSLType::kFloat3}}},
                     {},
                     {{{"maskBounds", SkSLType::kFloat4}, {"textureCoords", SkSLType::kFloat2},
                       {"invert", SkSLType::kHalf}}}) {}

std::string CoverageMaskRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_coverage_mask_vertex_sksl);
}

std::string CoverageMaskRenderStep::texturesAndSamplersSkSL(
        const ResourceBindingRequirements& r, int* nextIdx) const {
    return ffi_str([&](FfiStringSink s, void* c) {
        skia_rs_graphite_render_coverage_mask_textures_sksl(
                r.fSeparateTextureAndSamplerBinding, r.fTextureSamplerSetIdx, nextIdx, s, c);
    });
}

const char* CoverageMaskRenderStep::fragmentCoverageSkSL() const {
    return skia_rs_graphite_render_coverage_mask_fragment_coverage_sksl();
}
bool CoverageMaskRenderStep::usesUniformsInFragmentSkSL() const { return false; }

void CoverageMaskRenderStep::writeVertices(DrawWriter* dw, StorageContext*,
                                           const DrawParams& params, uint32_t ssboIndex) const {
    const CoverageMaskShape& cm = params.geometry().coverageMaskShape();
    const TextureProxy* proxy = cm.textureProxy();
    SkASSERT(proxy);
    float mb[4], db[4];
    cm.bounds().ltrb().store(mb);
    params.drawBounds().ltrb().store(db);

    FfiCoverageMaskInstance inst = skia_rs_graphite_render_coverage_mask_instance(
            SkMatrixPriv::M44ColMajor(cm.maskToDevice()), mb, db, cm.inverted(),
            cm.textureOrigin().x(), cm.textureOrigin().y(),
            proxy->dimensions().width(), proxy->dimensions().height(),
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.order().depthAsFloat(), ssboIndex);
    DrawWriter::Instances{*dw, {}, {}, 4}.append(1)
            << VertexWriter::Array<float>(inst.draw_bounds, 4)
            << VertexWriter::Array<uint16_t>(inst.mask_bounds_unorm16, 4)
            << VertexWriter::Array<float>(inst.device_origin, 2)
            << inst.depth << inst.ssbo_index << VertexWriter::Array<float>(inst.mat, 9);
}

void CoverageMaskRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                      PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)
    const CoverageMaskShape& cm = params.geometry().coverageMaskShape();
    const TextureProxy* proxy = cm.textureProxy();
    SkASSERT(proxy);

    FfiCoverageMaskUniforms u = skia_rs_graphite_render_coverage_mask_uniforms(
            SkMatrixPriv::M44ColMajor(cm.maskToDevice()),
            proxy->dimensions().width(), proxy->dimensions().height());
    SkMatrix m;
    m.set9(u.mask_to_device_remainder_m33);
    gatherer->write(m);
    gatherer->add(sk_ref_sp(proxy),
                  {u.pixel_aligned ? SkFilterMode::kNearest : SkFilterMode::kLinear, SkTileMode::kClamp});
}

}  // namespace skgpu::graphite
