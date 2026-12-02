/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.22 (`skia-rs-graphite-render`),
// covering:
//   - src/gpu/graphite/render/MeshRenderStep.cpp
//   - src/gpu/graphite/render/MiddleOutFanRenderStep.cpp
//   - src/gpu/graphite/render/TessellateCurvesRenderStep.cpp
//   - src/gpu/graphite/render/TessellateStrokesRenderStep.cpp
//   - src/gpu/graphite/render/TessellateWedgesRenderStep.cpp
//   - src/gpu/graphite/render/VerticesRenderStep.cpp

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

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>
#include <vector>

namespace {

using RsStringSink = void (*)(const uint8_t* data, size_t len, void* ctx);
using RsEmitVertsSink = void (*)(const uint8_t* bytes, size_t byte_len, size_t vertex_count, void* ctx);
using RsEmitPatchesSink = void (*)(
        const uint8_t* bytes, size_t byte_len, uint32_t patch_count, uint32_t vertex_count, void* ctx);

void assign_string_sink(const uint8_t* data, size_t len, void* ctx) {
    static_cast<std::string*>(ctx)->assign(reinterpret_cast<const char*>(data), len);
}

struct EmitVertsCtx {
    skgpu::graphite::DrawWriter* writer;
};

void emit_verts_sink(const uint8_t* bytes, size_t byte_len, size_t vertex_count, void* ctx) {
    auto* c = static_cast<EmitVertsCtx*>(ctx);
    skgpu::graphite::DrawWriter::Vertices verts{*c->writer};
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

void emit_patches_sink(const uint8_t* bytes,
                       size_t byte_len,
                       uint32_t patch_count,
                       uint32_t vertex_count,
                       void* ctx) {
    auto* c = static_cast<EmitPatchesCtx*>(ctx);
    skgpu::graphite::DrawWriter::DynamicInstances<DirectVertexCountProxy> instances(
            *c->writer, c->vertexBuffer, c->indexBuffer);
    if (patch_count > 0) {
        instances.append(vertex_count, patch_count)
                << skgpu::VertexWriter::Array<uint8_t>(bytes, byte_len);
    }
}

struct RsMeshAttrSlice {
    size_t offset;
    size_t byte_size;
};

struct RsTessellateStrokesUniforms {
    float affine_matrix[4];
    float translate[2];
    float max_scale;
};

extern "C" {

// Mesh
void skia_rs_graphite_render_mesh_vertex_sksl(const char* const* attr_names,
                                              size_t attr_count,
                                              const char* const* varying_names,
                                              size_t varying_count,
                                              RsStringSink sink,
                                              void* ctx);
void skia_rs_graphite_render_mesh_fragment_color_sksl(const char* const* varying_names,
                                                      size_t varying_count,
                                                      bool has_colors,
                                                      bool needs_color_conversion,
                                                      RsStringSink sink,
                                                      void* ctx);
const char* skia_rs_graphite_render_mesh_fs_local_coords_var();
size_t skia_rs_graphite_render_mesh_append_stride(size_t base_stride,
                                                  const uint32_t* attr_types,
                                                  size_t attr_count);
void skia_rs_graphite_render_mesh_emit(uint32_t mode,
                                       const uint8_t* vertex_data,
                                       size_t vertex_data_len,
                                       size_t vertex_stride,
                                       size_t vertex_count,
                                       const uint16_t* indices,
                                       size_t index_count,
                                       const RsMeshAttrSlice* attrs,
                                       size_t attr_count,
                                       uint32_t ssbo_index,
                                       RsEmitVertsSink sink,
                                       void* ctx);

// MiddleOutFan
void skia_rs_graphite_render_middle_out_fan_vertex_sksl(RsStringSink sink, void* ctx);
void skia_rs_graphite_render_middle_out_fan_emit(const uint8_t* verbs,
                                                 size_t verb_count,
                                                 const float* pts_xy,
                                                 size_t pt_count,
                                                 float depth,
                                                 uint32_t ssbo_index,
                                                 RsEmitVertsSink sink,
                                                 void* ctx);

// TessellateCurves
void skia_rs_graphite_render_tess_curves_vertex_sksl(bool infinity_support,
                                                     RsStringSink sink,
                                                     void* ctx);
void skia_rs_graphite_render_tess_curves_emit(const uint8_t* verbs,
                                              size_t verb_count,
                                              const float* pts_xy,
                                              size_t pt_count,
                                              const float* weights,
                                              size_t weight_count,
                                              const float m16[16],
                                              float max_scale,
                                              float depth,
                                              uint32_t ssbo_index,
                                              bool infinity_support,
                                              RsEmitPatchesSink sink,
                                              void* ctx);

// TessellateWedges
void skia_rs_graphite_render_tess_wedges_vertex_sksl(bool infinity_support,
                                                     RsStringSink sink,
                                                     void* ctx);
void skia_rs_graphite_render_tess_wedges_emit(const uint8_t* verbs,
                                              size_t verb_count,
                                              const float* pts_xy,
                                              size_t pt_count,
                                              const float* weights,
                                              size_t weight_count,
                                              const float m16[16],
                                              float max_scale,
                                              float depth,
                                              uint32_t ssbo_index,
                                              bool infinity_support,
                                              RsEmitPatchesSink sink,
                                              void* ctx);

// TessellateStrokes
void skia_rs_graphite_render_tess_strokes_vertex_sksl(bool infinity_support,
                                                      RsStringSink sink,
                                                      void* ctx);
void skia_rs_graphite_render_tess_strokes_emit(const uint8_t* verbs,
                                               size_t verb_count,
                                               const float* pts_xy,
                                               size_t pt_count,
                                               const float* weights,
                                               size_t weight_count,
                                               const float m16[16],
                                               float max_scale,
                                               float stroke_half_width,
                                               float stroke_join_limit,
                                               uint8_t stroke_cap,
                                               float depth,
                                               uint32_t ssbo_index,
                                               bool infinity_support,
                                               RsEmitPatchesSink sink,
                                               void* ctx);
void skia_rs_graphite_render_tess_strokes_uniforms(const float m16[16],
                                                   float max_scale,
                                                   RsTessellateStrokesUniforms* out);

// Vertices
uint32_t skia_rs_graphite_render_vertices_variant_id(bool has_color, bool has_tex_coords);
size_t skia_rs_graphite_render_vertices_attr_table_index(bool has_color, bool has_tex_coords);
void skia_rs_graphite_render_vertices_vertex_sksl(bool has_color,
                                                  bool has_tex_coords,
                                                  RsStringSink sink,
                                                  void* ctx);
void skia_rs_graphite_render_vertices_fragment_color_sksl(bool has_color,
                                                          RsStringSink sink,
                                                          void* ctx);
void skia_rs_graphite_render_vertices_emit(uint32_t mode,
                                           bool has_color,
                                           bool has_tex_coords,
                                           const float* positions_xy,
                                           size_t vertex_count,
                                           const uint16_t* indices,
                                           size_t index_count,
                                           const uint32_t* colors,
                                           const float* tex_coords_xy,
                                           uint32_t ssbo_index,
                                           RsEmitVertsSink sink,
                                           void* ctx);

}  // extern "C"

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// MeshRenderStep
// ============================================================================

namespace {

static constexpr std::initializer_list<Uniform> kMeshStepUniforms =
        {{"depth", SkSLType::kFloat}, {"localToDevice", SkSLType::kFloat4x4}};

}  // namespace

MeshRenderStep::MeshRenderStep(Layout layout)
        : RenderStep(layout,
                     RenderStep::RenderStepID::kMesh,
                     Flags::kPerformsShading | Flags::kAppendVertices
                                             | Flags::kEmitsPrimitiveColor
                                             | Flags::kAllowsSelfIntersection,
                     kMeshStepUniforms,
                     PrimitiveType::kTriangles,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/{},
                     /*appendAttrs=*/{{"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}},
                     /*storageUniforms=*/{}) {}

MeshRenderStep::~MeshRenderStep() {}

std::string MeshRenderStep::vertexSkSL(const RootNodesInfo& roots) const {
    const SkMeshSpecification* spec = roots.fMeshSpec;
    SkASSERT(spec);

    std::vector<const char*> attrNames;
    attrNames.reserve(spec->attributes().size());
    for (const auto& attr : spec->attributes()) {
        attrNames.push_back(attr.name.c_str());
    }

    auto varyings = SkMeshSpecificationPriv::Varyings(*spec);
    std::vector<const char*> varyingNames;
    varyingNames.reserve(varyings.size());
    for (const auto& v : varyings) {
        varyingNames.push_back(v.name.c_str());
    }

    std::string out;
    skia_rs_graphite_render_mesh_vertex_sksl(
            attrNames.data(), attrNames.size(),
            varyingNames.data(), varyingNames.size(),
            assign_string_sink, &out);
    return out;
}

std::string MeshRenderStep::fragmentColorSkSL(const RootNodesInfo& roots) const {
    const SkMeshSpecification* spec = roots.fMeshSpec;
    SkASSERT(spec);

    auto varyings = SkMeshSpecificationPriv::Varyings(*spec);
    std::vector<const char*> varyingNames;
    varyingNames.reserve(varyings.size());
    for (const auto& v : varyings) {
        varyingNames.push_back(v.name.c_str());
    }

    bool needsColorConversion = SkMeshSpecificationPriv::GetColorType(*spec) ==
                                SkMeshSpecificationPriv::ColorType::kFloat4;
    bool hasColorOutput = SkMeshSpecificationPriv::HasColors(*spec);

    std::string out;
    skia_rs_graphite_render_mesh_fragment_color_sksl(
            varyingNames.data(), varyingNames.size(),
            hasColorOutput, needsColorConversion,
            assign_string_sink, &out);
    return out;
}

const char* MeshRenderStep::fragmentColorSkSLLocalCoordsVariable() const {
    return skia_rs_graphite_render_mesh_fs_local_coords_var();
}

void MeshRenderStep::writeVertices(DrawWriter* writer,
                                   StorageContext* /*storageContext*/,
                                   const DrawParams& params,
                                   uint32_t ssboIndex) const {
    const SkMesh& mesh = params.geometry().mesh();
    const SkMeshSpecification* spec = mesh.spec();

    SkASSERT(mesh.vertexBuffer());
    auto* cpuVertexBuffer = static_cast<const SkMeshPriv::CpuVertexBuffer*>(mesh.vertexBuffer());
    size_t vertexStride = spec->stride();
    size_t vertexCount = mesh.vertexCount();
    const uint8_t* vertexData =
            static_cast<const uint8_t*>(cpuVertexBuffer->peek()) + mesh.vertexOffset();
    size_t vertexDataLen = vertexCount * vertexStride;

    const uint16_t* indices = nullptr;
    size_t indexCount = mesh.indexCount();
    if (mesh.indexBuffer()) {
        auto* cpuIndexBuffer = static_cast<const SkMeshPriv::CpuIndexBuffer*>(mesh.indexBuffer());
        indices = reinterpret_cast<const uint16_t*>(
                static_cast<const uint8_t*>(cpuIndexBuffer->peek()) + mesh.indexOffset());
    }

    std::vector<RsMeshAttrSlice> attrs;
    attrs.reserve(spec->attributes().size());
    for (const SkMeshSpecification::Attribute& attr : spec->attributes()) {
        attrs.push_back({attr.offset, SkMeshSpecificationPriv::AttrTypeByteSize(attr.type)});
    }

    EmitVertsCtx ctx{writer};
    skia_rs_graphite_render_mesh_emit(
            static_cast<uint32_t>(mesh.mode()),
            vertexData,
            vertexDataLen,
            vertexStride,
            vertexCount,
            indices,
            indexCount,
            attrs.data(),
            attrs.size(),
            ssboIndex,
            emit_verts_sink,
            &ctx);
}

void MeshRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                              PipelineDataGatherer* gatherer) const {
    const SkMesh& mesh = params.geometry().mesh();
    const SkMeshSpecification* spec = mesh.spec();

#if defined(SK_DEBUG)
    skia_private::TArray<Uniform> uniforms(kMeshStepUniforms);
    uniforms.reserve_exact(this->numUniforms() + spec->uniforms().size());

    skia_private::TArray<std::string> uniformNames;
    uniformNames.reserve_exact(spec->uniforms().size());
    for (const auto& u : spec->uniforms()) {
        uniformNames.push_back(std::string(u.name));
        uniforms.push_back(Uniform(uniformNames.back().c_str(),
                                   ShaderCodeDictionary::UniformTypeToSkSLType(u),
                                   u.isArray() ? u.count : Uniform::kNonArray));
    }
    gatherer->checkRewind();
    UniformExpectationsValidator uev(gatherer, uniforms);
#endif

    gatherer->write(params.order().depthAsFloat());
    gatherer->write(params.transform().matrix());

    sk_sp<const SkData> transformedUniforms = SkRuntimeEffectPriv::TransformUniforms(
            spec->uniforms(), mesh.refUniforms(), SkMeshSpecificationPriv::ColorSpace(*spec));
    for (const SkMeshSpecification::Uniform& u : spec->uniforms()) {
        static_assert(std::is_same_v<decltype(transformedUniforms->bytes()), const uint8_t*>);
        gatherer->write(Uniform(nullptr,
                                ShaderCodeDictionary::UniformTypeToSkSLType(u),
                                u.isArray() ? u.count : Uniform::kNonArray),
                        transformedUniforms->bytes() + u.offset);
    }
}

size_t MeshRenderStep::appendDataStride(const DrawParams& params) const {
    const SkMeshSpecification* spec = params.geometry().mesh().spec();
    std::vector<uint32_t> attrTypes;
    attrTypes.reserve(spec->attributes().size());
    for (const auto& attr : spec->attributes()) {
        attrTypes.push_back(static_cast<uint32_t>(attr.type));
    }
    return skia_rs_graphite_render_mesh_append_stride(
            this->RenderStep::appendDataStride(params), attrTypes.data(), attrTypes.size());
}

// ============================================================================
// MiddleOutFanRenderStep
// ============================================================================

MiddleOutFanRenderStep::MiddleOutFanRenderStep(Layout layout, bool evenOdd)
        : RenderStep(layout,
                     evenOdd ? RenderStepID::kMiddleOutFan_EvenOdd
                             : RenderStepID::kMiddleOutFan_Winding,
                     Flags::kRequiresMSAA | Flags::kAppendVertices
                                          | Flags::kAllowsSelfIntersection,
                     /*uniforms=*/{{"localToDevice", SkSLType::kFloat4x4}},
                     PrimitiveType::kTriangles,
                     evenOdd ? kEvenOddStencilPass : kWindingStencilPass,
                     /*staticAttrs=*/ {},
                     /*appendAttrs=*/
                     {{{"position", VertexAttribType::kFloat2, SkSLType::kFloat2},
                       {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
                       {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}}},
                     /*storageUniforms=*/{}) {}

MiddleOutFanRenderStep::~MiddleOutFanRenderStep() {}

std::string MiddleOutFanRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_middle_out_fan_vertex_sksl(assign_string_sink, &out);
    return out;
}

void MiddleOutFanRenderStep::writeVertices(DrawWriter* writer,
                                           StorageContext* /*storageContext*/,
                                           const DrawParams& params,
                                           uint32_t ssboIndex) const {
    SkPath path = params.geometry().shape().asPath();
    auto verbs = path.verbs();
    auto points = path.points();
    static_assert(sizeof(SkPathVerb) == sizeof(uint8_t));
    static_assert(sizeof(SkPoint) == 2 * sizeof(float));

    EmitVertsCtx ctx{writer};
    skia_rs_graphite_render_middle_out_fan_emit(
            reinterpret_cast<const uint8_t*>(verbs.data()),
            verbs.size(),
            reinterpret_cast<const float*>(points.data()),
            points.size(),
            params.order().depthAsFloat(),
            ssboIndex,
            emit_verts_sink,
            &ctx);
}

void MiddleOutFanRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                      PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)
    gatherer->write(params.transform().matrix());
}

// ============================================================================
// TessellateCurvesRenderStep
// ============================================================================

namespace {

static constexpr Attribute kCurveBaseAttributes[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};

static constexpr Attribute kCurveAttributesWithCurveType[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"curveType", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};

static constexpr SkSpan<const Attribute> kCurveAttributes[2] = {
        kCurveAttributesWithCurveType, kCurveBaseAttributes};

}  // namespace

TessellateCurvesRenderStep::TessellateCurvesRenderStep(Layout layout,
                                                       bool evenOdd,
                                                       bool infinitySupport,
                                                       StaticBufferManager* bufferManager)
        : RenderStep(layout,
                     evenOdd ? RenderStepID::kTessellateCurves_EvenOdd
                             : RenderStepID::kTessellateCurves_Winding,
                     Flags::kRequiresMSAA | Flags::kAppendDynamicInstances
                                          | Flags::kIgnoreInverseFill
                                          | Flags::kAllowsSelfIntersection,
                     /*uniforms=*/{{"localToDevice", SkSLType::kFloat4x4}},
                     PrimitiveType::kTriangles,
                     evenOdd ? kEvenOddStencilPass : kWindingStencilPass,
                     /*staticAttrs=*/{{{"resolveLevel_and_idx",
                                        VertexAttribType::kFloat2, SkSLType::kFloat2}}},
                     /*appendAttrs=*/SK_UNSAFE_TODO(kCurveAttributes[infinitySupport]),
                     /*storageUniforms=*/{})
        , fInfinitySupport(infinitySupport) {
    using skgpu::tess::FixedCountCurves;
    auto vertexData = bufferManager->getVertexWriter(FixedCountCurves::VertexBufferVertexCount(),
                                                     FixedCountCurves::VertexBufferStride(),
                                                     &fVertexBuffer);
    if (vertexData) {
        FixedCountCurves::WriteVertexBuffer(std::move(vertexData),
                                            FixedCountCurves::VertexBufferSize());
    }

    const size_t indexSize = FixedCountCurves::IndexBufferSize();
    auto indexData = bufferManager->getIndexWriter(indexSize, &fIndexBuffer);
    if (indexData) {
        FixedCountCurves::WriteIndexBuffer(std::move(indexData), indexSize);
    }
}

TessellateCurvesRenderStep::~TessellateCurvesRenderStep() {}

std::string TessellateCurvesRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_tess_curves_vertex_sksl(fInfinitySupport, assign_string_sink, &out);
    return out;
}

void TessellateCurvesRenderStep::writeVertices(DrawWriter* dw,
                                               StorageContext* /*storageContext*/,
                                               const DrawParams& params,
                                               uint32_t ssboIndex) const {
    SkASSERT(params.transform().type() < Transform::Type::kPerspective);
    SkPath path = params.geometry().shape().asPath();
    auto verbs = path.verbs();
    auto points = path.points();
    auto weights = path.conicWeights();

    EmitPatchesCtx ctx{dw, fVertexBuffer, fIndexBuffer};
    skia_rs_graphite_render_tess_curves_emit(
            reinterpret_cast<const uint8_t*>(verbs.data()),
            verbs.size(),
            reinterpret_cast<const float*>(points.data()),
            points.size(),
            weights.data(),
            weights.size(),
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.transform().maxScaleFactor(),
            params.order().depthAsFloat(),
            ssboIndex,
            fInfinitySupport,
            emit_patches_sink,
            &ctx);
}

void TessellateCurvesRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                          PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)
    gatherer->write(params.transform().matrix());
}

// ============================================================================
// TessellateWedgesRenderStep
// ============================================================================

namespace {

static constexpr Attribute kWedgeBaseAttributes[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"fanPointAttrib", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};

static constexpr Attribute kWedgeAttributesWithCurveType[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"fanPointAttrib", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"curveType", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};

static constexpr SkSpan<const Attribute> kWedgeAttributes[2] = {
        kWedgeAttributesWithCurveType, kWedgeBaseAttributes};

}  // namespace

TessellateWedgesRenderStep::TessellateWedgesRenderStep(Layout layout,
                                                       RenderStepID renderStepID,
                                                       bool infinitySupport,
                                                       SkEnumBitMask<Flags> xtraFlags,
                                                       StencilSettings stencilSettings,
                                                       StaticBufferManager* bufferManager)
        : RenderStep(layout,
                     renderStepID,
                     Flags::kRequiresMSAA | Flags::kAppendDynamicInstances
                                          | Flags::kIgnoreInverseFill
                                          | xtraFlags,
                     /*uniforms=*/{{"localToDevice", SkSLType::kFloat4x4}},
                     PrimitiveType::kTriangles,
                     stencilSettings,
                     /*staticAttrs=*/{{{"resolveLevel_and_idx",
                                        VertexAttribType::kFloat2, SkSLType::kFloat2}}},
                     /*appendAttrs=*/SK_UNSAFE_TODO(kWedgeAttributes[infinitySupport]),
                     /*storageUniforms=*/{})
        , fInfinitySupport(infinitySupport) {
    using skgpu::tess::FixedCountWedges;
    auto vertexData = bufferManager->getVertexWriter(FixedCountWedges::VertexBufferVertexCount(),
                                                     FixedCountWedges::VertexBufferStride(),
                                                     &fVertexBuffer);
    if (vertexData) {
        FixedCountWedges::WriteVertexBuffer(std::move(vertexData),
                                            FixedCountWedges::VertexBufferSize());
    }

    const size_t indexSize = FixedCountWedges::IndexBufferSize();
    auto indexData = bufferManager->getIndexWriter(indexSize, &fIndexBuffer);
    if (indexData) {
        FixedCountWedges::WriteIndexBuffer(std::move(indexData), indexSize);
    }
}

TessellateWedgesRenderStep::~TessellateWedgesRenderStep() {}

std::unique_ptr<TessellateWedgesRenderStep> TessellateWedgesRenderStep::StencilFill(
        Layout layout, bool evenOdd, bool infinitySupport, StaticBufferManager* bufferManager) {
    static constexpr SkEnumBitMask<Flags> kStencilFlags = Flags::kAllowsSelfIntersection;
    RenderStepID id = evenOdd ? RenderStepID::kTessellateWedges_EvenOdd
                              : RenderStepID::kTessellateWedges_Winding;
    auto stencil = evenOdd ? kEvenOddStencilPass : kWindingStencilPass;
    return std::unique_ptr<TessellateWedgesRenderStep>(new TessellateWedgesRenderStep(
            layout, id, infinitySupport, kStencilFlags, stencil, bufferManager));
}

std::unique_ptr<TessellateWedgesRenderStep> TessellateWedgesRenderStep::ConvexFill(
        Layout layout, bool infinitySupport, StaticBufferManager* bufferManager) {
    static constexpr SkEnumBitMask<Flags> kConvexFlags =
            Flags::kPerformsShading | Flags::kNoSelfIntersections;
    return std::unique_ptr<TessellateWedgesRenderStep>(new TessellateWedgesRenderStep(
            layout, RenderStepID::kTessellateWedges_Convex, infinitySupport,
            kConvexFlags, /*stencilSettings=*/{}, bufferManager));
}

std::string TessellateWedgesRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_tess_wedges_vertex_sksl(fInfinitySupport, assign_string_sink, &out);
    return out;
}

void TessellateWedgesRenderStep::writeVertices(DrawWriter* dw,
                                               StorageContext* /*storageContext*/,
                                               const DrawParams& params,
                                               uint32_t ssboIndex) const {
    SkASSERT(params.transform().type() < Transform::Type::kPerspective);
    SkPath path = params.geometry().shape().asPath();
    auto verbs = path.verbs();
    auto points = path.points();
    auto weights = path.conicWeights();

    EmitPatchesCtx ctx{dw, fVertexBuffer, fIndexBuffer};
    skia_rs_graphite_render_tess_wedges_emit(
            reinterpret_cast<const uint8_t*>(verbs.data()),
            verbs.size(),
            reinterpret_cast<const float*>(points.data()),
            points.size(),
            weights.data(),
            weights.size(),
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.transform().maxScaleFactor(),
            params.order().depthAsFloat(),
            ssboIndex,
            fInfinitySupport,
            emit_patches_sink,
            &ctx);
}

void TessellateWedgesRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                          PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)
    gatherer->write(params.transform().matrix());
}

// ============================================================================
// TessellateStrokesRenderStep
// ============================================================================

namespace {

static constexpr Attribute kStrokeBaseAttributes[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"prevPoint", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"stroke", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};

static constexpr Attribute kStrokeAttributesWithCurveType[] = {
        {"p01", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"p23", VertexAttribType::kFloat4, SkSLType::kFloat4},
        {"prevPoint", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"stroke", VertexAttribType::kFloat2, SkSLType::kFloat2},
        {"depth", VertexAttribType::kFloat, SkSLType::kFloat},
        {"curveType", VertexAttribType::kFloat, SkSLType::kFloat},
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt}};

static constexpr SkSpan<const Attribute> kStrokeAttributes[2] = {
        kStrokeAttributesWithCurveType, kStrokeBaseAttributes};

}  // namespace

TessellateStrokesRenderStep::TessellateStrokesRenderStep(Layout layout,
                                                         RenderStepID renderStepId,
                                                         SkEnumBitMask<Flags> xtraFlags,
                                                         bool infinitySupport,
                                                         StencilSettings stencilSettings)
        : RenderStep(layout,
                     renderStepId,
                     Flags::kRequiresMSAA | Flags::kAppendDynamicInstances | xtraFlags,
                     /*uniforms=*/{{"affineMatrix", SkSLType::kFloat4},
                                   {"translate", SkSLType::kFloat2},
                                   {"maxScale", SkSLType::kFloat}},
                     PrimitiveType::kTriangleStrip,
                     stencilSettings,
                     /*staticAttrs=*/ {},
                     /*appendAttrs=*/SK_UNSAFE_TODO(kStrokeAttributes[infinitySupport]),
                     /*storageUniforms=*/{})
        , fInfinitySupport(infinitySupport) {}

TessellateStrokesRenderStep::~TessellateStrokesRenderStep() {}

std::unique_ptr<TessellateStrokesRenderStep> TessellateStrokesRenderStep::Regular(
        Layout layout, bool infinitySupport) {
    return std::unique_ptr<TessellateStrokesRenderStep>(new TessellateStrokesRenderStep(
            layout, RenderStepID::kTessellateStrokes_Fill, Flags::kPerformsShading,
            infinitySupport, /*stencilSettings=*/{}));
}

std::unique_ptr<TessellateStrokesRenderStep> TessellateStrokesRenderStep::StencilOnly(
        Layout layout, bool infinitySupport) {
    return std::unique_ptr<TessellateStrokesRenderStep>(new TessellateStrokesRenderStep(
            layout, RenderStepID::kTessellateStrokes_Stencil, Flags::kAllowsSelfIntersection,
            infinitySupport, kIncrementStencilPass));
}

std::string TessellateStrokesRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_tess_strokes_vertex_sksl(fInfinitySupport, assign_string_sink, &out);
    return out;
}

void TessellateStrokesRenderStep::writeVertices(DrawWriter* dw,
                                                StorageContext* /*storageContext*/,
                                                const DrawParams& params,
                                                uint32_t ssboIndex) const {
    SkASSERT(params.isStroke());
    SkPath path = params.geometry().shape().asPath();
    auto verbs = path.verbs();
    auto points = path.points();
    auto weights = path.conicWeights();

    static const BindBufferInfo kNullBinding = {};
    EmitPatchesCtx ctx{dw, kNullBinding, kNullBinding};
    skia_rs_graphite_render_tess_strokes_emit(
            reinterpret_cast<const uint8_t*>(verbs.data()),
            verbs.size(),
            reinterpret_cast<const float*>(points.data()),
            points.size(),
            weights.data(),
            weights.size(),
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.transform().maxScaleFactor(),
            params.strokeStyle().halfWidth(),
            params.strokeStyle().joinLimit(),
            static_cast<uint8_t>(params.strokeStyle().cap()),
            params.order().depthAsFloat(),
            ssboIndex,
            fInfinitySupport,
            emit_patches_sink,
            &ctx);
}

void TessellateStrokesRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                           PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkASSERT(params.transform().type() < Transform::Type::kPerspective);
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)

    RsTessellateStrokesUniforms u{};
    skia_rs_graphite_render_tess_strokes_uniforms(
            SkMatrixPriv::M44ColMajor(params.transform().matrix()),
            params.transform().maxScaleFactor(),
            &u);

    gatherer->write(SkV4{u.affine_matrix[0], u.affine_matrix[1],
                         u.affine_matrix[2], u.affine_matrix[3]});
    gatherer->write(SkPoint{u.translate[0], u.translate[1]});
    gatherer->write(u.max_scale);
}

// ============================================================================
// VerticesRenderStep
// ============================================================================

namespace {

static constexpr Attribute kPositionAttr =
        {"position", VertexAttribType::kFloat2, SkSLType::kFloat2};
static constexpr Attribute kTexCoordAttr =
        {"texCoords", VertexAttribType::kFloat2, SkSLType::kFloat2};
static constexpr Attribute kColorAttr =
        {"vertColor", VertexAttribType::kUByte4_norm, SkSLType::kHalf4};
static constexpr Attribute kSsboIndexAttr =
        {"ssboIndex", VertexAttribType::kUInt, SkSLType::kUInt};

static constexpr Attribute kAttributePositionOnly[] = {kPositionAttr, kSsboIndexAttr};
static constexpr Attribute kAttributeColor[] = {kPositionAttr, kColorAttr, kSsboIndexAttr};
static constexpr Attribute kAttributeTexCoords[] = {kPositionAttr, kTexCoordAttr, kSsboIndexAttr};
static constexpr Attribute kAttributeColorAndTexCoords[] = {
        kPositionAttr, kColorAttr, kTexCoordAttr, kSsboIndexAttr};

static constexpr SkSpan<const Attribute> kVerticesAttributes[4] = {
        kAttributePositionOnly,
        kAttributeColor,
        kAttributeTexCoords,
        kAttributeColorAndTexCoords,
};

static constexpr Varying kVaryingColor[] = {{"color", SkSLType::kHalf4}};

static constexpr SkSpan<const Varying> kVerticesVaryings[2] = {
        {},
        kVaryingColor,
};

}  // namespace

VerticesRenderStep::VerticesRenderStep(Layout layout, bool hasColor, bool hasTexCoords)
        : RenderStep(layout,
                     static_cast<RenderStepID>(
                             skia_rs_graphite_render_vertices_variant_id(hasColor, hasTexCoords)),
                     (hasColor ? Flags::kEmitsPrimitiveColor : Flags::kNone) |
                     Flags::kPerformsShading | Flags::kAppendVertices
                                             | Flags::kAllowsSelfIntersection,
                     /*uniforms=*/{{"localToDevice", SkSLType::kFloat4x4},
                                   {"depth", SkSLType::kFloat}},
                     PrimitiveType::kTriangles,
                     /*stencilSettings=*/{},
                     /*staticAttrs=*/{},
                     /*appendAttrs=*/SK_UNSAFE_TODO(kVerticesAttributes[
                             skia_rs_graphite_render_vertices_attr_table_index(hasColor, hasTexCoords)]),
                     /*storageUniforms=*/{},
                     /*varyings=*/SK_UNSAFE_TODO(kVerticesVaryings[hasColor]))
        , fHasColor(hasColor)
        , fHasTexCoords(hasTexCoords) {}

VerticesRenderStep::~VerticesRenderStep() {}

std::string VerticesRenderStep::vertexSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_vertices_vertex_sksl(
            fHasColor, fHasTexCoords, assign_string_sink, &out);
    return out;
}

std::string VerticesRenderStep::fragmentColorSkSL(const RootNodesInfo&) const {
    std::string out;
    skia_rs_graphite_render_vertices_fragment_color_sksl(fHasColor, assign_string_sink, &out);
    return out;
}

void VerticesRenderStep::writeVertices(DrawWriter* writer,
                                       StorageContext* /*storageContext*/,
                                       const DrawParams& params,
                                       uint32_t ssboIndex) const {
    SkVerticesPriv info(params.geometry().vertices()->priv());
    const int vertexCount = info.vertexCount();
    const int indexCount = info.indexCount();
    const SkPoint* positions = info.positions();
    const uint16_t* indices = info.indices();
    const SkColor* colors = info.colors();
    const SkPoint* texCoords = info.texCoords();

    SkASSERT(fHasColor == SkToBool(colors));
    SkASSERT(fHasTexCoords == SkToBool(texCoords));

    static_assert(sizeof(SkPoint) == 2 * sizeof(float));
    static_assert(sizeof(SkColor) == sizeof(uint32_t));

    EmitVertsCtx ctx{writer};
    skia_rs_graphite_render_vertices_emit(
            static_cast<uint32_t>(info.mode()),
            fHasColor,
            fHasTexCoords,
            reinterpret_cast<const float*>(positions),
            static_cast<size_t>(vertexCount),
            indices,
            static_cast<size_t>(indexCount),
            colors,
            reinterpret_cast<const float*>(texCoords),
            ssboIndex,
            emit_verts_sink,
            &ctx);
}

void VerticesRenderStep::writeUniformsAndTextures(const DrawParams& params,
                                                  PipelineDataGatherer* gatherer) const {
    SkDEBUGCODE(gatherer->checkRewind());
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, this->uniforms());)
    gatherer->write(params.transform().matrix());
    gatherer->write(params.order().depthAsFloat());
}

}  // namespace skgpu::graphite
