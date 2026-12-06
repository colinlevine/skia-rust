/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */
// Thin C++ bridge for shared GPU tessellation (`skia-rs-gpu-shared`).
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
#include "src/rust_bridge/gen/skia_rs_gpu_shared.h"
#include <cstddef>
#include <cstdint>
#include <vector>
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint) && sizeof(SkRect) == sizeof(Rect) && sizeof(SkMatrix) == 40);
namespace {
template <typename T, typename Fn>
void write_fixed_buf(skgpu::VertexWriter& vw, size_t count, size_t bytes, Fn&& fn) {
    std::vector<T> buf(count);
    size_t written = fn(buf.data(), bytes);
    SkASSERT(written == count);
    vw << skgpu::VertexWriter::Array(buf.data(), static_cast<int>(written));
}
}  // namespace

namespace skgpu::tess {
void FixedCountCurves::WriteVertexBuffer(VertexWriter vw, size_t bufferSize) {
    SkASSERT(bufferSize >= sizeof(SkPoint) * 2);
    write_fixed_buf<float>(vw, (bufferSize / sizeof(SkPoint)) * 2, bufferSize,
                           skia_rs_gpu_tess_write_curves_vertex_buffer);
}

void FixedCountCurves::WriteIndexBuffer(VertexWriter vw, size_t bufferSize) {
    write_fixed_buf<uint16_t>(vw, (bufferSize / (sizeof(uint16_t) * 3)) * 3, bufferSize,
                              skia_rs_gpu_tess_write_curves_index_buffer);
}

void FixedCountWedges::WriteVertexBuffer(VertexWriter vw, size_t bufferSize) {
    SkASSERT(bufferSize >= sizeof(SkPoint));
    write_fixed_buf<float>(vw, (bufferSize / sizeof(SkPoint)) * 2, bufferSize,
                           skia_rs_gpu_tess_write_wedges_vertex_buffer);
}

void FixedCountWedges::WriteIndexBuffer(VertexWriter vw, size_t bufferSize) {
    SkASSERT(bufferSize >= sizeof(uint16_t) * 3);
    write_fixed_buf<uint16_t>(vw, (bufferSize / (sizeof(uint16_t) * 3)) * 3, bufferSize,
                              skia_rs_gpu_tess_write_wedges_index_buffer);
}

void FixedCountStrokes::WriteVertexBuffer(VertexWriter vw, size_t bufferSize) {
    write_fixed_buf<float>(vw, (bufferSize / (sizeof(float) * 2)) * 2, bufferSize,
                           skia_rs_gpu_tess_write_strokes_vertex_buffer);
}

SkPath PreChopPathCurves(float tessellationPrecision, const SkPath& path,
                         const SkMatrix& matrix, const SkRect& viewport) {
    SkASSERT(wangs_formula::worst_case_cubic(tessellationPrecision, viewport.width(), viewport.height()) <=
             kMaxSegmentsPerCurve);
    std::vector<uint8_t> inVerbs;
    std::vector<SkPoint> inPts;
    std::vector<float> inWeights;
    for (auto [verb, p, w] : SkPathPriv::Iterate(path)) {
        inVerbs.push_back(static_cast<uint8_t>(verb));
        static constexpr int kPts[] = {1, 2, 3, 3, 4, 0};
        for (int i = 0; i < kPts[static_cast<int>(verb)]; ++i) { inPts.push_back(p[i]); }
        if (verb == SkPathVerb::kConic) { inWeights.push_back(*w); }
    }
    Rect vp{viewport.fLeft, viewport.fTop, viewport.fRight, viewport.fBottom};
    void* handle = skia_rs_gpu_tess_pre_chop_path_curves(tessellationPrecision, inVerbs.data(), inVerbs.size(),
            reinterpret_cast<const SkiaRsPoint*>(inPts.data()), inPts.size(), inWeights.data(), inWeights.size(),
            reinterpret_cast<const Matrix*>(&matrix), vp);
    const uint8_t* outVerbs = nullptr;
    const SkiaRsPoint* outPts = nullptr;
    const float* outWeights = nullptr;
    size_t outVerbCount = 0, outPtCount = 0, outWeightCount = 0;
    skia_rs_gpu_tess_chopped_path_get(handle, &outVerbs, &outVerbCount,
                                      &outPts, &outPtCount, &outWeights, &outWeightCount);
    const SkPoint* pts = reinterpret_cast<const SkPoint*>(outPts);
    SkPathBuilder builder;
    builder.setIsVolatile(true);
    size_t pi = 0, wi = 0;
    for (size_t i = 0; i < outVerbCount; ++i) {
        switch (static_cast<SkPathVerb>(outVerbs[i])) {
            case SkPathVerb::kMove:  builder.moveTo(pts[pi]); pi += 1; break;
            case SkPathVerb::kLine:  builder.lineTo(pts[pi]); pi += 1; break;
            case SkPathVerb::kQuad:  builder.quadTo(pts[pi], pts[pi + 1]); pi += 2; break;
            case SkPathVerb::kConic: builder.conicTo(pts[pi], pts[pi + 1], outWeights[wi++]); pi += 2; break;
            case SkPathVerb::kCubic: builder.cubicTo(pts[pi], pts[pi + 1], pts[pi + 2]); pi += 3; break;
            case SkPathVerb::kClose: builder.close(); break;
        }
    }
    SkASSERT(pi == outPtCount && wi == outWeightCount);
    skia_rs_gpu_tess_chopped_path_free(handle);
    builder.setFillType(path.getFillType());
    return builder.detach();
}

int FindCubicConvex180Chops(const SkPoint pts[], float T[2], bool* areCusps) {
    SkASSERT(pts && T && areCusps);
    return skia_rs_gpu_tess_find_cubic_convex_180_chops(reinterpret_cast<const SkiaRsPoint*>(pts), T, areCusps);
}
}  // namespace skgpu::tess
