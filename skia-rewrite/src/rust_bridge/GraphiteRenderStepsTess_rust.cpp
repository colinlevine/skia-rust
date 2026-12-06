/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-render` (Mesh, MiddleOutFan, Tessellate*, Vertices RenderSteps).

#include "src/gpu/graphite/render/MeshRenderStep.h"
#include "src/gpu/graphite/render/MiddleOutFanRenderStep.h"
#include "src/gpu/graphite/render/TessellateCurvesRenderStep.h"
#include "src/gpu/graphite/render/TessellateStrokesRenderStep.h"
#include "src/gpu/graphite/render/TessellateWedgesRenderStep.h"
#include "src/gpu/graphite/render/VerticesRenderStep.h"

#include "include/core/SkColor.h"
#include "include/core/SkM44.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkSpan.h"
#include "include/core/SkVertices.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkDebug.h"
#include "include/private/SkEnumBitMask.h"
#include "include/private/SkTo.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkVerticesPriv.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/graphite/DrawTypes.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/ShaderCodeDictionary.h"
#include "src/gpu/graphite/buffer/BufferManager.h"
#include "src/gpu/graphite/draw/DrawOrder.h"
#include "src/gpu/graphite/draw/DrawParams.h"
#include "src/gpu/graphite/draw/DrawWriter.h"
#include "src/gpu/graphite/geom/Geometry.h"
#include "src/gpu/graphite/geom/Shape.h"
#include "src/gpu/graphite/geom/Transform.h"
#include "src/gpu/graphite/layout/Attribute.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/render/CommonDepthStencilSettings.h"
#include "src/gpu/tessellate/FixedCountBufferUtils.h"
#include "src/gpu/tessellate/Tessellation.h"
#include "src/rust_bridge/gen/skia_rs_graphite_render.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>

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

void emit_verts_sink(const uint8_t* bytes, size_t byte_len, size_t vertex_count, void* ctx) {
    auto* writer = static_cast<skgpu::graphite::DrawWriter*>(ctx);
    skgpu::graphite::DrawWriter::Vertices verts{*writer};
    if (vertex_count > 0) {
        verts.append(static_cast<unsigned int>(vertex_count))
                << skgpu::VertexWriter::Array<uint8_t>(bytes, byte_len);
    }
}

struct DirectVertexCountProxy {
    operator uint32_t() const { return fVertexCount; }
    void operator<<(uint32_t vc) { fVertexCount = std::max(fVertexCount, vc); }
    uint32_t fVertexCount = 0;
};

struct EmitPatchesCtx {
    skgpu::graphite::DrawWriter* writer;
    skgpu::graphite::BindBufferInfo vertexBuffer;
    skgpu::graphite::BindBufferInfo indexBuffer;
};

void emit_patches_sink(const uint8_t* bytes, size_t byte_len, uint32_t patch_count,
                       uint32_t vertex_count, void* ctx) {
    auto* c = static_cast<EmitPatchesCtx*>(ctx);
    skgpu::graphite::DrawWriter::DynamicInstances<DirectVertexCountProxy> instances(
            *c->writer, c->vertexBuffer, c->indexBuffer);
    if (patch_count > 0) {
        instances.append(vertex_count, patch_count)
                << skgpu::VertexWriter::Array<uint8_t>(bytes, byte_len);
    }
}

template <typename FixedCountT>
void init_fixed_count_buffers(skgpu::graphite::StaticBufferManager* bm,
                              skgpu::graphite::BindBufferInfo* vb,
                              skgpu::graphite::BindBufferInfo* ib) {
    if (auto vd = bm->getVertexWriter(FixedCountT::VertexBufferVertexCount(),
                                      FixedCountT::VertexBufferStride(), vb)) {
        FixedCountT::WriteVertexBuffer(std::move(vd), FixedCountT::VertexBufferSize());
    }
    if (auto id = bm->getIndexWriter(FixedCountT::IndexBufferSize(), ib)) {
        FixedCountT::WriteIndexBuffer(std::move(id), FixedCountT::IndexBufferSize());
    }
}

template <typename EmitFn>
void emit_path_patches(skgpu::graphite::DrawWriter* dw,
                       skgpu::graphite::BindBufferInfo vb,
                       skgpu::graphite::BindBufferInfo ib,
                       const skgpu::graphite::DrawParams& params,
                       uint32_t ssboIndex,
                       bool infinitySupport,
                       EmitFn&& emitFn) {
    SkASSERT(params.transform().type() < skgpu::graphite::Transform::Type::kPerspective);
    SkPath path = params.geometry().shape().asPath();
    auto verbs = path.verbs();
    auto points = path.points();
    auto weights = path.conicWeights();
    EmitPatchesCtx ctx{dw, vb, ib};
    emitFn(reinterpret_cast<const uint8_t*>(verbs.data()), verbs.size(),
           reinterpret_cast<const float*>(points.data()), points.size(),
           weights.data(), weights.size(),
           SkMatrixPriv::M44ColMajor(params.transform().matrix()),
           params.transform().maxScaleFactor(), params.order().depthAsFloat(),
           ssboIndex, infinitySupport, emit_patches_sink, &ctx);
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// MeshRenderStep
// ============================================================================

static constexpr std::initializer_list<Uniform> kMeshStepUniforms =
        {{"depth", SkSLType::kFloat}, {"localToDevice", SkSLType::kFloat4x4}};

MeshRenderStep::MeshRenderStep(Layout layout)
        : RenderStep(layout, RenderStepID::kMesh,
                     Flags::kPerformsShading | Flags::kAppendVertices |
                     Flags::kEmitsPrimitiveColor | Flags::kAllowsSelfIntersection,
                     kMeshStepUniforms, PrimitiveType::kTriangles, {}, {},
                     {{"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}}, {}) {}

MeshRenderStep::~MeshRenderStep() = default;

std::string MeshRenderStep::vertexSkSL(const RootNodesInfo& roots) const {
    const SkMeshSpecification* spec = roots.fMeshSpec;
    SkASSERT(spec);
    skia_private::STArray<8, const char*> attrNames, varyingNames;
    for (const auto& a : spec->attributes()) { attrNames.push_back(a.name.c_str()); }
    for (const auto& v : SkMeshSpecificationPriv::Varyings(*spec)) { varyingNames.push_back(v.name.c_str()); }
    return ffi_str([&](FfiStringSink s, void* c) {
        skia_rs_graphite_render_mesh_vertex_sksl(
                attrNames.data(), attrNames.size(), varyingNames.data(), varyingNames.size(), s, c);
    });
}

std::string MeshRenderStep::fragmentColorSkSL(const RootNodesInfo& roots) const {
    const SkMeshSpecification* spec = roots.fMeshSpec;
    SkASSERT(spec);
    skia_private::STArray<8, const char*> varyingNames;
    for (const auto& v : SkMeshSpecificationPriv::Varyings(*spec)) { varyingNames.push_back(v.name.c_str()); }
    bool needsConv = SkMeshSpecificationPriv::GetColorType(*spec) == SkMeshSpecificationPriv::ColorType::kFloat4;
    return ffi_str([&](FfiStringSink s, void* c) {
        skia_rs_graphite_render_mesh_fragment_color_sksl(
                varyingNames.data(), varyingNames.size(), SkMeshSpecificationPriv::HasColors(*spec), needsConv, s, c);
    });
}

const char* MeshRenderStep::fragmentColorSkSLLocalCoordsVariable() const {
    return skia_rs_graphite_render_mesh_fs_local_coords_var();
}

void MeshRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                   const DrawParams& params, uint32_t ssboIndex) const {
    const SkMesh& mesh = params.geometry().mesh();
    const SkMeshSpecification* spec = mesh.spec();
    SkASSERT(mesh.vertexBuffer());
    const uint8_t* vb = static_cast<const uint8_t*>(
            static_cast<const SkMeshPriv::CpuVertexBuffer*>(mesh.vertexBuffer())->peek()) + mesh.vertexOffset();
    const uint16_t* indices = mesh.indexBuffer()
            ? reinterpret_cast<const uint16_t*>(static_cast<const uint8_t*>(
                      static_cast<const SkMeshPriv::CpuIndexBuffer*>(mesh.indexBuffer())->peek()) + mesh.indexOffset())
            : nullptr;

    skia_private::STArray<8, FfiMeshAttrSlice> attrs;
    attrs.reserve_exact(spec->attributes().size());
    for (const auto& a : spec->attributes()) {
        attrs.push_back({a.offset, SkMeshSpecificationPriv::AttrTypeByteSize(a.type)});
    }
    skia_rs_graphite_render_mesh_emit(
            static_cast<uint32_t>(mesh.mode()), vb, mesh.vertexCount() * spec->stride(),
            spec->stride(), mesh.vertexCount(), indices, mesh.indexCount(),
            attrs.data(), attrs.size(), ssboIndex, emit_verts_sink, writer);
}

void MeshRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* gatherer) const {
    const SkMesh& mesh = params.geometry().mesh();
    const SkMeshSpecification* spec = mesh.spec();
#if defined(SK_DEBUG)
    skia_private::TArray<Uniform> uniforms(kMeshStepUniforms);
    uniforms.reserve_exact(this->numUniforms() + spec->uniforms().size());
    skia_private::TArray<std::string> uniformNames;
    uniformNames.reserve_exact(spec->uniforms().size());
    for (const auto& u : spec->uniforms()) {
        uniformNames.push_back(std::string(u.name));
        uniforms.push_back(Uniform(uniformNames.back().c_str(), ShaderCodeDictionary::UniformTypeToSkSLType(u),
                                   u.isArray() ? u.count : Uniform::kNonArray));
    }
    gatherer->checkRewind();
    UniformExpectationsValidator uev(gatherer, uniforms);
#endif
    gatherer->write(params.order().depthAsFloat());
    gatherer->write(params.transform().matrix());
    sk_sp<const SkData> xformed = SkRuntimeEffectPriv::TransformUniforms(
            spec->uniforms(), mesh.refUniforms(), SkMeshSpecificationPriv::ColorSpace(*spec));
    for (const SkMeshSpecification::Uniform& u : spec->uniforms()) {
        gatherer->write(Uniform(nullptr, ShaderCodeDictionary::UniformTypeToSkSLType(u),
                                u.isArray() ? u.count : Uniform::kNonArray),
                        xformed->bytes() + u.offset);
    }
}

size_t MeshRenderStep::appendDataStride(const DrawParams& params) const {
    const SkMeshSpecification* spec = params.geometry().mesh().spec();
    skia_private::STArray<8, uint32_t> attrTypes;
    for (const auto& a : spec->attributes()) { attrTypes.push_back(static_cast<uint32_t>(a.type)); }
    return skia_rs_graphite_render_mesh_append_stride(
            this->RenderStep::appendDataStride(params), attrTypes.data(), attrTypes.size());
}

// ============================================================================
// MiddleOutFanRenderStep
// ============================================================================

MiddleOutFanRenderStep::MiddleOutFanRenderStep(Layout layout, bool evenOdd)
        : RenderStep(layout, evenOdd ? RenderStepID::kMiddleOutFan_EvenOdd : RenderStepID::kMiddleOutFan_Winding,
                     Flags::kRequiresMSAA | Flags::kAppendVertices | Flags::kAllowsSelfIntersection,
                     {{"localToDevice", SkSLType::kFloat4x4}}, PrimitiveType::kTriangles,
                     evenOdd ? kEvenOddStencilPass : kWindingStencilPass, {},
                     {{{"position", VertexAttribType::kFloat2, SkSLType::kFloat2},
                       {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                       {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}}}, {}) {}

MiddleOutFanRenderStep::~MiddleOutFanRenderStep() = default;
std::string MiddleOutFanRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str(skia_rs_graphite_render_middle_out_fan_vertex_sksl);
}

void MiddleOutFanRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                           const DrawParams& params, uint32_t ssboIndex) const {
    SkPath path = params.geometry().shape().asPath();
    auto verbs = path.verbs();
    auto points = path.points();
    static_assert(sizeof(SkPathVerb) == sizeof(uint8_t) && sizeof(SkPoint) == 2 * sizeof(float));
    skia_rs_graphite_render_middle_out_fan_emit(
            reinterpret_cast<const uint8_t*>(verbs.data()), verbs.size(),
            reinterpret_cast<const float*>(points.data()), points.size(),
            params.order().depthAsFloat(), ssboIndex, emit_verts_sink, writer);
}

void MiddleOutFanRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(g, this->uniforms());)
    g->write(params.transform().matrix());
}

// ============================================================================
// TessellateCurvesRenderStep & TessellateWedgesRenderStep
// ============================================================================

namespace {
static constexpr Attribute kCurveBaseAttrs[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};
static constexpr Attribute kCurveTypeAttrs[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"curveType", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};
static constexpr SkSpan<const Attribute> kCurveAttributes[2] = {kCurveTypeAttrs, kCurveBaseAttrs};

static constexpr Attribute kWedgeBaseAttrs[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"fanPointAttrib", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};
static constexpr Attribute kWedgeTypeAttrs[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"fanPointAttrib", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"curveType", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};
static constexpr SkSpan<const Attribute> kWedgeAttributes[2] = {kWedgeTypeAttrs, kWedgeBaseAttrs};

static constexpr Attribute kStrokeBaseAttrs[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"prevPoint", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"stroke", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};
static constexpr Attribute kStrokeTypeAttrs[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"prevPoint", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"stroke", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"curveType", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};
static constexpr SkSpan<const Attribute> kStrokeAttributes[2] = {kStrokeTypeAttrs, kStrokeBaseAttrs};
}  // namespace

TessellateCurvesRenderStep::TessellateCurvesRenderStep(Layout layout, bool evenOdd, bool infinitySupport,
                                                       StaticBufferManager* bm)
        : RenderStep(layout, evenOdd ? RenderStepID::kTessellateCurves_EvenOdd : RenderStepID::kTessellateCurves_Winding,
                     Flags::kRequiresMSAA | Flags::kAppendDynamicInstances | Flags::kIgnoreInverseFill |
                     Flags::kAllowsSelfIntersection,
                     {{"localToDevice", SkSLType::kFloat4x4}}, PrimitiveType::kTriangles,
                     evenOdd ? kEvenOddStencilPass : kWindingStencilPass,
                     {{{"resolveLevel_and_idx", VertexAttribType::kFloat2, SkSLType::kFloat2}}},
                     SK_UNSAFE_TODO(kCurveAttributes[infinitySupport]), {})
        , fInfinitySupport(infinitySupport) {
    init_fixed_count_buffers<skgpu::tess::FixedCountCurves>(bm, &fVertexBuffer, &fIndexBuffer);
}

TessellateCurvesRenderStep::~TessellateCurvesRenderStep() = default;
std::string TessellateCurvesRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str([&](FfiStringSink s, void* c) { skia_rs_graphite_render_tess_curves_vertex_sksl(fInfinitySupport, s, c); });
}
void TessellateCurvesRenderStep::writeVertices(DrawWriter* dw, StorageContext*,
                                               const DrawParams& params, uint32_t ssboIndex) const {
    emit_path_patches(dw, fVertexBuffer, fIndexBuffer, params, ssboIndex, fInfinitySupport,
                      skia_rs_graphite_render_tess_curves_emit);
}
void TessellateCurvesRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(g, this->uniforms());)
    g->write(params.transform().matrix());
}

TessellateWedgesRenderStep::TessellateWedgesRenderStep(Layout layout, RenderStepID id, bool infinitySupport,
                                                       SkEnumBitMask<Flags> xtraFlags,
                                                       StencilSettings stencil, StaticBufferManager* bm)
        : RenderStep(layout, id,
                     Flags::kRequiresMSAA | Flags::kAppendDynamicInstances | Flags::kIgnoreInverseFill | xtraFlags,
                     {{"localToDevice", SkSLType::kFloat4x4}}, PrimitiveType::kTriangles, stencil,
                     {{{"resolveLevel_and_idx", VertexAttribType::kFloat2, SkSLType::kFloat2}}},
                     SK_UNSAFE_TODO(kWedgeAttributes[infinitySupport]), {})
        , fInfinitySupport(infinitySupport) {
    init_fixed_count_buffers<skgpu::tess::FixedCountWedges>(bm, &fVertexBuffer, &fIndexBuffer);
}

TessellateWedgesRenderStep::~TessellateWedgesRenderStep() = default;

std::unique_ptr<TessellateWedgesRenderStep> TessellateWedgesRenderStep::StencilFill(
        Layout layout, bool evenOdd, bool infinitySupport, StaticBufferManager* bm) {
    return std::unique_ptr<TessellateWedgesRenderStep>(new TessellateWedgesRenderStep(
            layout, evenOdd ? RenderStepID::kTessellateWedges_EvenOdd : RenderStepID::kTessellateWedges_Winding,
            infinitySupport, Flags::kAllowsSelfIntersection,
            evenOdd ? kEvenOddStencilPass : kWindingStencilPass, bm));
}

std::unique_ptr<TessellateWedgesRenderStep> TessellateWedgesRenderStep::ConvexFill(
        Layout layout, bool infinitySupport, StaticBufferManager* bm) {
    return std::unique_ptr<TessellateWedgesRenderStep>(new TessellateWedgesRenderStep(
            layout, RenderStepID::kTessellateWedges_Convex, infinitySupport,
            Flags::kPerformsShading | Flags::kNoSelfIntersections, {}, bm));
}

std::string TessellateWedgesRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str([&](FfiStringSink s, void* c) { skia_rs_graphite_render_tess_wedges_vertex_sksl(fInfinitySupport, s, c); });
}
void TessellateWedgesRenderStep::writeVertices(DrawWriter* dw, StorageContext*,
                                               const DrawParams& params, uint32_t ssboIndex) const {
    emit_path_patches(dw, fVertexBuffer, fIndexBuffer, params, ssboIndex, fInfinitySupport,
                      skia_rs_graphite_render_tess_wedges_emit);
}
void TessellateWedgesRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(g, this->uniforms());)
    g->write(params.transform().matrix());
}

// ============================================================================
// TessellateStrokesRenderStep
// ============================================================================

TessellateStrokesRenderStep::TessellateStrokesRenderStep(Layout layout, RenderStepID id,
                                                         SkEnumBitMask<Flags> xtraFlags,
                                                         bool infinitySupport, StencilSettings stencil)
        : RenderStep(layout, id, Flags::kRequiresMSAA | Flags::kAppendDynamicInstances | xtraFlags,
                     {{"affineMatrix", SkSLType::kFloat4}, {"translate", SkSLType::kFloat2},
                      {"maxScale", SkSLType::kFloat}},
                     PrimitiveType::kTriangleStrip, stencil, {},
                     SK_UNSAFE_TODO(kStrokeAttributes[infinitySupport]), {})
        , fInfinitySupport(infinitySupport) {}

TessellateStrokesRenderStep::~TessellateStrokesRenderStep() = default;

std::unique_ptr<TessellateStrokesRenderStep> TessellateStrokesRenderStep::Regular(Layout layout, bool inf) {
    return std::unique_ptr<TessellateStrokesRenderStep>(new TessellateStrokesRenderStep(
            layout, RenderStepID::kTessellateStrokes_Fill, Flags::kPerformsShading, inf, {}));
}

std::unique_ptr<TessellateStrokesRenderStep> TessellateStrokesRenderStep::StencilOnly(Layout layout, bool inf) {
    return std::unique_ptr<TessellateStrokesRenderStep>(new TessellateStrokesRenderStep(
            layout, RenderStepID::kTessellateStrokes_Stencil, Flags::kAllowsSelfIntersection, inf, kIncrementStencilPass));
}

std::string TessellateStrokesRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str([&](FfiStringSink s, void* c) { skia_rs_graphite_render_tess_strokes_vertex_sksl(fInfinitySupport, s, c); });
}

void TessellateStrokesRenderStep::writeVertices(DrawWriter* dw, StorageContext*,
                                                const DrawParams& params, uint32_t ssboIndex) const {
    SkASSERT(params.isStroke());
    SkPath path = params.geometry().shape().asPath();
    auto verbs = path.verbs();
    auto points = path.points();
    auto weights = path.conicWeights();
    EmitPatchesCtx ctx{dw, {}, {}};
    skia_rs_graphite_render_tess_strokes_emit(
            reinterpret_cast<const uint8_t*>(verbs.data()), verbs.size(),
            reinterpret_cast<const float*>(points.data()), points.size(),
            weights.data(), weights.size(),
            SkMatrixPriv::M44ColMajor(params.transform().matrix()), params.transform().maxScaleFactor(),
            params.strokeStyle().halfWidth(), params.strokeStyle().joinLimit(),
            static_cast<uint8_t>(params.strokeStyle().cap()), params.order().depthAsFloat(),
            ssboIndex, fInfinitySupport, emit_patches_sink, &ctx);
}

void TessellateStrokesRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
    SkASSERT(params.transform().type() < Transform::Type::kPerspective);
    SkDEBUGCODE(UniformExpectationsValidator uev(g, this->uniforms());)
    FfiTessellateStrokesUniforms u = skia_rs_graphite_render_tess_strokes_uniforms(
            SkMatrixPriv::M44ColMajor(params.transform().matrix()), params.transform().maxScaleFactor());
    g->write(SkV4{u.affine_matrix[0], u.affine_matrix[1], u.affine_matrix[2], u.affine_matrix[3]});
    g->write(SkPoint{u.translate[0], u.translate[1]});
    g->write(u.max_scale);
}

// ============================================================================
// VerticesRenderStep
// ============================================================================

namespace {
static constexpr Attribute kPosA = {"position", VertexAttribType::kFloat2, SkSLType::kFloat2};
static constexpr Attribute kTexA = {"texCoords", VertexAttribType::kFloat2, SkSLType::kFloat2};
static constexpr Attribute kColA = {"vertColor", VertexAttribType::kUByte4_norm, SkSLType::kHalf4};
static constexpr Attribute kSsbA = {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt};
static constexpr Attribute kVertA0[] = {kPosA, kSsbA};
static constexpr Attribute kVertA1[] = {kPosA, kColA, kSsbA};
static constexpr Attribute kVertA2[] = {kPosA, kTexA, kSsbA};
static constexpr Attribute kVertA3[] = {kPosA, kColA, kTexA, kSsbA};
static constexpr SkSpan<const Attribute> kVerticesAttributes[4] = {kVertA0, kVertA1, kVertA2, kVertA3};
static constexpr Varying kVaryingColor[] = {{"color", SkSLType::kHalf4}};
static constexpr SkSpan<const Varying> kVerticesVaryings[2] = {{}, kVaryingColor};
}  // namespace

VerticesRenderStep::VerticesRenderStep(Layout layout, bool hasColor, bool hasTexCoords)
        : RenderStep(layout, static_cast<RenderStepID>(skia_rs_graphite_render_vertices_variant_id(hasColor, hasTexCoords)),
                     (hasColor ? Flags::kEmitsPrimitiveColor : Flags::kNone) |
                     Flags::kPerformsShading | Flags::kAppendVertices | Flags::kAllowsSelfIntersection,
                     {{"localToDevice", SkSLType::kFloat4x4}, {"depth", SkSLType::kFloat}},
                     PrimitiveType::kTriangles, {}, {},
                     SK_UNSAFE_TODO(kVerticesAttributes[skia_rs_graphite_render_vertices_attr_table_index(hasColor, hasTexCoords)]),
                     {}, SK_UNSAFE_TODO(kVerticesVaryings[hasColor]))
        , fHasColor(hasColor), fHasTexCoords(hasTexCoords) {}

VerticesRenderStep::~VerticesRenderStep() = default;
std::string VerticesRenderStep::vertexSkSL(const RootNodesInfo&) const {
    return ffi_str([&](FfiStringSink s, void* c) { skia_rs_graphite_render_vertices_vertex_sksl(fHasColor, fHasTexCoords, s, c); });
}
std::string VerticesRenderStep::fragmentColorSkSL(const RootNodesInfo&) const {
    return ffi_str([&](FfiStringSink s, void* c) { skia_rs_graphite_render_vertices_fragment_color_sksl(fHasColor, s, c); });
}

void VerticesRenderStep::writeVertices(DrawWriter* writer, StorageContext*,
                                       const DrawParams& params, uint32_t ssboIndex) const {
    SkVerticesPriv info(params.geometry().vertices()->priv());
    SkASSERT(fHasColor == SkToBool(info.colors()) && fHasTexCoords == SkToBool(info.texCoords()));
    static_assert(sizeof(SkPoint) == 2 * sizeof(float) && sizeof(SkColor) == sizeof(uint32_t));
    skia_rs_graphite_render_vertices_emit(
            static_cast<uint32_t>(info.mode()), fHasColor, fHasTexCoords,
            reinterpret_cast<const float*>(info.positions()), static_cast<size_t>(info.vertexCount()),
            info.indices(), static_cast<size_t>(info.indexCount()),
            info.colors(), reinterpret_cast<const float*>(info.texCoords()),
            ssboIndex, emit_verts_sink, writer);
}

void VerticesRenderStep::writeUniformsAndTextures(const DrawParams& params, PipelineDataGatherer* g) const {
    SkDEBUGCODE(g->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(g, this->uniforms());)
    g->write(params.transform().matrix());
    g->write(params.order().depthAsFloat());
}

}  // namespace skgpu::graphite
