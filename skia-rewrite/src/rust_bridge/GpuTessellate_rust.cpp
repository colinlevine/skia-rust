/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.1 C++/Rust FFI bridge for shared GPU tessellation
// (`skia_shared_gpu_sources` tessellate subset):
// Replaces 2 C++ files under `src/gpu/tessellate/`:
//   FixedCountBufferUtils.cpp, Tessellation.cpp

#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathBuilder.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "src/core/SkPathPriv.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/tessellate/FixedCountBufferUtils.h"
#include "src/gpu/tessellate/Tessellation.h"
#include "src/gpu/tessellate/WangsFormula.h"

#include <cstddef>
#include <cstdint>
#include <vector>

static_assert(sizeof(SkPoint) == 8);
static_assert(sizeof(SkRect) == 16);
static_assert(sizeof(SkMatrix) == 40);
static_assert(static_cast<uint8_t>(SkPathVerb::kMove) == 0);
static_assert(static_cast<uint8_t>(SkPathVerb::kLine) == 1);
static_assert(static_cast<uint8_t>(SkPathVerb::kQuad) == 2);
static_assert(static_cast<uint8_t>(SkPathVerb::kConic) == 3);
static_assert(static_cast<uint8_t>(SkPathVerb::kCubic) == 4);
static_assert(static_cast<uint8_t>(SkPathVerb::kClose) == 5);

namespace {

extern "C" {
size_t skia_rs_gpu_tess_write_curves_vertex_buffer(float* out_floats, size_t buffer_size_bytes);
size_t skia_rs_gpu_tess_write_curves_index_buffer(uint16_t* out_indices, size_t buffer_size_bytes);
size_t skia_rs_gpu_tess_write_wedges_vertex_buffer(float* out_floats, size_t buffer_size_bytes);
size_t skia_rs_gpu_tess_write_wedges_index_buffer(uint16_t* out_indices, size_t buffer_size_bytes);
size_t skia_rs_gpu_tess_write_strokes_vertex_buffer(float* out_floats, size_t buffer_size_bytes);

int32_t skia_rs_gpu_tess_find_cubic_convex_180_chops(const SkPoint* pts4,
                                                     float* out_t2,
                                                     bool* out_are_cusps);

void* skia_rs_gpu_tess_pre_chop_path_curves(float tessellation_precision,
                                            const uint8_t* in_verbs,
                                            size_t in_verb_count,
                                            const SkPoint* in_pts,
                                            size_t in_pt_count,
                                            const float* in_weights,
                                            size_t in_weight_count,
                                            const SkMatrix* matrix,
                                            SkRect viewport);

void skia_rs_gpu_tess_chopped_path_get(const void* ptr,
                                       const uint8_t** out_verbs,
                                       size_t* out_verb_count,
                                       const SkPoint** out_pts,
                                       size_t* out_pt_count,
                                       const float** out_weights,
                                       size_t* out_weight_count);

void skia_rs_gpu_tess_chopped_path_free(void* ptr);
}  // extern "C"

}  // anonymous namespace

namespace skgpu::tess {

// ============================================================================
// 17. FixedCountBufferUtils
// ============================================================================

void FixedCountCurves::WriteVertexBuffer(VertexWriter vertexWriter, size_t bufferSize) {
    SkASSERT(bufferSize >= sizeof(SkPoint) * 2);
    const size_t floatCount = (bufferSize / sizeof(SkPoint)) * 2;
    std::vector<float> buf(floatCount);
    size_t written = skia_rs_gpu_tess_write_curves_vertex_buffer(buf.data(), bufferSize);
    SkASSERT(written == floatCount);
    vertexWriter << VertexWriter::Array(buf.data(), static_cast<int>(written));
}

void FixedCountCurves::WriteIndexBuffer(VertexWriter vertexWriter, size_t bufferSize) {
    const size_t indexCount = (bufferSize / (sizeof(uint16_t) * 3)) * 3;
    std::vector<uint16_t> buf(indexCount);
    size_t written = skia_rs_gpu_tess_write_curves_index_buffer(buf.data(), bufferSize);
    SkASSERT(written == indexCount);
    vertexWriter << VertexWriter::Array(buf.data(), static_cast<int>(written));
}

void FixedCountWedges::WriteVertexBuffer(VertexWriter vertexWriter, size_t bufferSize) {
    SkASSERT(bufferSize >= sizeof(SkPoint));
    const size_t floatCount = (bufferSize / sizeof(SkPoint)) * 2;
    std::vector<float> buf(floatCount);
    size_t written = skia_rs_gpu_tess_write_wedges_vertex_buffer(buf.data(), bufferSize);
    SkASSERT(written == floatCount);
    vertexWriter << VertexWriter::Array(buf.data(), static_cast<int>(written));
}

void FixedCountWedges::WriteIndexBuffer(VertexWriter vertexWriter, size_t bufferSize) {
    SkASSERT(bufferSize >= sizeof(uint16_t) * 3);
    const size_t indexCount = (bufferSize / (sizeof(uint16_t) * 3)) * 3;
    std::vector<uint16_t> buf(indexCount);
    size_t written = skia_rs_gpu_tess_write_wedges_index_buffer(buf.data(), bufferSize);
    SkASSERT(written == indexCount);
    vertexWriter << VertexWriter::Array(buf.data(), static_cast<int>(written));
}

void FixedCountStrokes::WriteVertexBuffer(VertexWriter vertexWriter, size_t bufferSize) {
    const size_t floatCount = (bufferSize / (sizeof(float) * 2)) * 2;
    std::vector<float> buf(floatCount);
    size_t written = skia_rs_gpu_tess_write_strokes_vertex_buffer(buf.data(), bufferSize);
    SkASSERT(written == floatCount);
    vertexWriter << VertexWriter::Array(buf.data(), static_cast<int>(written));
}

// ============================================================================
// 18. Tessellation
// ============================================================================

SkPath PreChopPathCurves(float tessellationPrecision,
                         const SkPath& path,
                         const SkMatrix& matrix,
                         const SkRect& viewport) {
    SkASSERT(wangs_formula::worst_case_cubic(
                     tessellationPrecision, viewport.width(), viewport.height()) <=
             kMaxSegmentsPerCurve);

    std::vector<uint8_t> inVerbs;
    std::vector<SkPoint> inPts;
    std::vector<float> inWeights;
    for (auto [verb, p, w] : SkPathPriv::Iterate(path)) {
        inVerbs.push_back(static_cast<uint8_t>(verb));
        switch (verb) {
            case SkPathVerb::kMove:
                inPts.push_back(p[0]);
                break;
            case SkPathVerb::kLine:
                inPts.push_back(p[0]);
                inPts.push_back(p[1]);
                break;
            case SkPathVerb::kQuad:
                inPts.push_back(p[0]);
                inPts.push_back(p[1]);
                inPts.push_back(p[2]);
                break;
            case SkPathVerb::kConic:
                inPts.push_back(p[0]);
                inPts.push_back(p[1]);
                inPts.push_back(p[2]);
                inWeights.push_back(*w);
                break;
            case SkPathVerb::kCubic:
                inPts.push_back(p[0]);
                inPts.push_back(p[1]);
                inPts.push_back(p[2]);
                inPts.push_back(p[3]);
                break;
            case SkPathVerb::kClose:
                break;
        }
    }

    void* handle = skia_rs_gpu_tess_pre_chop_path_curves(tessellationPrecision,
                                                         inVerbs.data(),
                                                         inVerbs.size(),
                                                         inPts.data(),
                                                         inPts.size(),
                                                         inWeights.data(),
                                                         inWeights.size(),
                                                         &matrix,
                                                         viewport);

    const uint8_t* outVerbs = nullptr;
    size_t outVerbCount = 0;
    const SkPoint* outPts = nullptr;
    size_t outPtCount = 0;
    const float* outWeights = nullptr;
    size_t outWeightCount = 0;
    skia_rs_gpu_tess_chopped_path_get(handle,
                                      &outVerbs,
                                      &outVerbCount,
                                      &outPts,
                                      &outPtCount,
                                      &outWeights,
                                      &outWeightCount);

    SkPathBuilder builder;
    builder.setIsVolatile(true);
    size_t pi = 0;
    size_t wi = 0;
    for (size_t i = 0; i < outVerbCount; ++i) {
        switch (static_cast<SkPathVerb>(outVerbs[i])) {
            case SkPathVerb::kMove:
                builder.moveTo(outPts[pi]);
                pi += 1;
                break;
            case SkPathVerb::kLine:
                builder.lineTo(outPts[pi]);
                pi += 1;
                break;
            case SkPathVerb::kQuad:
                builder.quadTo(outPts[pi], outPts[pi + 1]);
                pi += 2;
                break;
            case SkPathVerb::kConic:
                builder.conicTo(outPts[pi], outPts[pi + 1], outWeights[wi]);
                pi += 2;
                wi += 1;
                break;
            case SkPathVerb::kCubic:
                builder.cubicTo(outPts[pi], outPts[pi + 1], outPts[pi + 2]);
                pi += 3;
                break;
            case SkPathVerb::kClose:
                builder.close();
                break;
        }
    }
    SkASSERT(pi == outPtCount);
    SkASSERT(wi == outWeightCount);
    skia_rs_gpu_tess_chopped_path_free(handle);

    builder.setFillType(path.getFillType());
    return builder.detach();
}

int FindCubicConvex180Chops(const SkPoint pts[], float T[2], bool* areCusps) {
    SkASSERT(pts);
    SkASSERT(T);
    SkASSERT(areCusps);
    return skia_rs_gpu_tess_find_cubic_convex_180_chops(pts, T, areCusps);
}

}  // namespace skgpu::tess
