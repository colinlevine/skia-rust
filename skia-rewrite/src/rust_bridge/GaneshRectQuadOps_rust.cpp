/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/ops/QuadPerEdgeAA.cpp
 *   - src/gpu/ganesh/ops/FillRectOp.cpp
 *   - src/gpu/ganesh/ops/FillRRectOp.cpp
 *   - src/gpu/ganesh/ops/StrokeRectOp.cpp
 *   - src/gpu/ganesh/ops/RegionOp.cpp
 *   - src/gpu/ganesh/ops/LatticeOp.cpp
 *
 * Delegates vertex spec math, tessellator vertex emission, GP shader codegen,
 * FillRRect skew/HW-derivative/local-rect/instance packing, StrokeRect AA/non-AA
 * geometry & index tables, RegionOp & LatticeOp vertex packing to safe Rust
 * (`skia-rs-ganesh-ops-draw`).
 */

#include "include/core/SkAlphaType.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkClipOp.h"
#include "include/core/SkColor.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkRegion.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAlignedStorage.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"
#include "include/private/SkMacros.h"
#include "include/private/SkMath.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkLatticeIter.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkUtils.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrDefaultGeoProcFactory.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrOpsRenderPass.h"
#include "src/gpu/ganesh/GrOpsTypes.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/geometry/GrQuad.h"
#include "src/gpu/ganesh/geometry/GrQuadBuffer.h"
#include "src/gpu/ganesh/geometry/GrQuadUtils.h"
#include "src/gpu/ganesh/geometry/GrShape.h"
#include "src/gpu/ganesh/glsl/GrGLSLColorSpaceXformHelper.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/ganesh/ops/FillRRectOp.h"
#include "src/gpu/ganesh/ops/FillRectOp.h"
#include "src/gpu/ganesh/ops/GrDrawOp.h"
#include "src/gpu/ganesh/ops/GrMeshDrawOp.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelperWithStencil.h"
#include "src/gpu/ganesh/ops/LatticeOp.h"
#include "src/gpu/ganesh/ops/QuadPerEdgeAA.h"
#include "src/gpu/ganesh/ops/RegionOp.h"
#include "src/gpu/ganesh/ops/StrokeRectOp.h"

#if defined(GPU_TEST_UTILS)
#include "src/core/SkRandom.h"
#include "src/gpu/ganesh/GrDrawOpTest.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#endif

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <utility>

using namespace skia_private;

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);

struct FfiQuad {
    float x[4];
    float y[4];
    float w[4];
    int32_t quad_type;
};

struct FfiVertexSpec {
    uint32_t device_quad_type;
    uint32_t local_quad_type;
    uint32_t index_buffer_option;
    bool has_local_coords;
    uint32_t color_type;
    bool has_subset;
    bool uses_coverage_aa;
    bool compatible_with_coverage_as_alpha;
    bool requires_geometry_subset;
};

struct FfiDrawCommand {
    int32_t kind;
    int32_t arg0;
    int32_t arg1;
    int32_t arg2;
    int32_t arg3;
    int32_t arg4;
};

struct FfiAAStrokeRects {
    float dev_outside[4];
    float dev_outside_assist[4];
    float dev_inside[4];
    float dev_half_stroke_x;
    float dev_half_stroke_y;
    bool is_degenerate;
};

static FfiQuad to_ffi_quad(const GrQuad& q) {
    FfiQuad out;
    for (int i = 0; i < 4; ++i) {
        out.x[i] = q.x(i);
        out.y[i] = q.y(i);
        out.w[i] = q.w(i);
    }
    out.quad_type = static_cast<int32_t>(q.quadType());
    return out;
}

static void from_ffi_quad(const FfiQuad& fq, GrQuad* q) {
    for (int i = 0; i < 4; ++i) {
        q->xs()[i] = fq.x[i];
        q->ys()[i] = fq.y[i];
        q->ws()[i] = fq.w[i];
    }
    q->setQuadType(static_cast<GrQuad::Type>(fq.quad_type));
}

static FfiVertexSpec to_ffi_spec(const skgpu::ganesh::QuadPerEdgeAA::VertexSpec& s) {
    return FfiVertexSpec{
            static_cast<uint32_t>(s.deviceQuadType()),
            static_cast<uint32_t>(s.localQuadType()),
            static_cast<uint32_t>(s.indexBufferOption()),
            s.hasLocalCoords(),
            static_cast<uint32_t>(s.colorType()),
            s.hasSubset(),
            s.usesCoverageAA(),
            s.compatibleWithCoverageAsAlpha(),
            s.requiresGeometrySubset(),
    };
}

static void matrix_to_9(const SkMatrix& m, float out[9]) {
    for (int i = 0; i < 9; ++i) {
        out[i] = m[i];
    }
}

static void rect_to_4(const SkRect& r, float out[4]) {
    out[0] = r.fLeft;
    out[1] = r.fTop;
    out[2] = r.fRight;
    out[3] = r.fBottom;
}

static SkRect rect_from_4(const float in[4]) {
    return SkRect::MakeLTRB(in[0], in[1], in[2], in[3]);
}

static void append_to_vert(void* ctx, const char* data, size_t len) {
    static_cast<GrGLSLVertexBuilder*>(ctx)->codeAppend(std::string(data, len).c_str());
}

static void append_to_frag(void* ctx, const char* data, size_t len) {
    static_cast<GrGLSLFPFragmentBuilder*>(ctx)->codeAppend(std::string(data, len).c_str());
}

extern "C" {
uint32_t skia_rs_ganesh_ops_draw_calc_index_buffer_option(uint32_t aa_type, int32_t num_quads);
uint32_t skia_rs_ganesh_ops_draw_min_color_type(float r, float g, float b, float a);
int32_t skia_rs_ganesh_ops_draw_quad_limit(uint32_t option);
int32_t skia_rs_ganesh_ops_draw_vertex_spec_device_dim(const FfiVertexSpec* spec);
int32_t skia_rs_ganesh_ops_draw_vertex_spec_local_dim(const FfiVertexSpec* spec);
uint32_t skia_rs_ganesh_ops_draw_vertex_spec_coverage_mode(const FfiVertexSpec* spec);
size_t skia_rs_ganesh_ops_draw_vertex_spec_vertex_size(const FfiVertexSpec* spec);
void skia_rs_ganesh_ops_draw_plan_issue_draw(bool avoid_large_index_buffer_draws,
                                             uint32_t option,
                                             int32_t running_quad_count,
                                             int32_t quads_in_draw,
                                             int32_t abs_vert_buffer_offset,
                                             FfiDrawCommand* out);
size_t skia_rs_ganesh_ops_draw_quad_tessellator_append(const FfiVertexSpec* spec,
                                                       FfiQuad* device_quad,
                                                       FfiQuad* local_quad,
                                                       const float* color_rgba,
                                                       const float* uv_subset,
                                                       uint32_t aa_flags,
                                                       uint8_t* dst_bytes);
uint32_t skia_rs_ganesh_ops_draw_quad_gp_coverage_key(uint32_t coverage_mode,
                                                      bool has_geom_subset);
void skia_rs_ganesh_ops_draw_quad_gp_emit_pos_vs(bool needs_perspective,
                                                 const char* pos_attr_name,
                                                 FfiStrCallback out_cb,
                                                 void* out_ctx);
void skia_rs_ganesh_ops_draw_quad_gp_emit_coverage_vs(bool needs_perspective,
                                                      const char* vs_out,
                                                      const char* pos_attr_name,
                                                      const char* cov_attr_name,
                                                      FfiStrCallback out_cb,
                                                      void* out_ctx);
void skia_rs_ganesh_ops_draw_quad_gp_emit_coverage_fs(bool needs_perspective,
                                                      const char* cov_fs_in,
                                                      bool has_geom_subset,
                                                      const char* output_coverage,
                                                      FfiStrCallback pre_cb,
                                                      void* pre_ctx,
                                                      FfiStrCallback post_cb,
                                                      void* post_ctx);

bool skia_rs_ganesh_ops_draw_fill_rect_can_add_quads(int32_t current_quad_count,
                                                     uint32_t current_aa,
                                                     int32_t num_quads,
                                                     uint32_t quad_aa,
                                                     uint32_t* out_new_aa);

bool skia_rs_ganesh_ops_draw_fill_rrect_skews_are_relevant(const float* m9);
bool skia_rs_ganesh_ops_draw_fill_rrect_can_use_hw_derivatives(bool shader_derivative_support,
                                                               const float* view_m9,
                                                               const float* rect4,
                                                               const float* radii8,
                                                               int32_t rrect_type);
void skia_rs_ganesh_ops_draw_fill_rrect_update_local_rect(const float* orig4,
                                                          const float* local4,
                                                          const float* isect4,
                                                          float* out4);
const void* skia_rs_ganesh_ops_draw_fill_rrect_vertex_data(size_t* out_len);
const uint16_t* skia_rs_ganesh_ops_draw_fill_rrect_index_data(size_t* out_len);
size_t skia_rs_ganesh_ops_draw_fill_rrect_write_instance(const float* view_m9,
                                                         const float* rrect_rect4,
                                                         const float* rrect_radii8,
                                                         bool local_is_matrix,
                                                         const float* local_rect4,
                                                         const float* local_m9,
                                                         const float* color4,
                                                         uint32_t processor_flags,
                                                         uint8_t* dst);
void skia_rs_ganesh_ops_draw_fill_rrect_emit_vs(uint32_t flags,
                                                const char* arc_coord_vs_out,
                                                FfiStrCallback out_cb,
                                                void* out_ctx);
void skia_rs_ganesh_ops_draw_fill_rrect_emit_fs(uint32_t flags,
                                                const char* arc_coord_fs_in,
                                                const char* output_coverage,
                                                FfiStrCallback out_cb,
                                                void* out_ctx);

bool skia_rs_ganesh_ops_draw_stroke_rect_allowed(bool avoid_line_draws,
                                                 bool is_hairline,
                                                 float stroke_width,
                                                 int32_t join,
                                                 float miter,
                                                 bool aa,
                                                 bool* out_is_miter);
void skia_rs_ganesh_ops_draw_init_nonaa_stroke_rect_strip(const float* rect4,
                                                          float width,
                                                          float* out_pts_20);
bool skia_rs_ganesh_ops_draw_stroke_dev_half_size_supported(float hx, float hy);
bool skia_rs_ganesh_ops_draw_compute_aa_stroke_rects(int32_t max_render_target_size,
                                                     const float* view_m9,
                                                     const float* rect4,
                                                     float stroke_width,
                                                     bool miter_stroke,
                                                     FfiAAStrokeRects* out);
const uint16_t* skia_rs_ganesh_ops_draw_stroke_rect_indices(bool miter_stroke, size_t* out_len);
size_t skia_rs_ganesh_ops_draw_generate_aa_stroke_rect_geometry(const float* color4,
                                                                bool wide_color,
                                                                const float* dev_outside4,
                                                                const float* dev_outside_assist4,
                                                                const float* dev_inside4,
                                                                bool miter_stroke,
                                                                bool degenerate,
                                                                float dev_half_x,
                                                                float dev_half_y,
                                                                bool uses_msaa_surface,
                                                                bool tweak_alpha_for_coverage,
                                                                uint8_t* dst);
int32_t skia_rs_ganesh_ops_draw_stroke_rect_classify_nested(int32_t max_render_target_size,
                                                            const float* view_m9,
                                                            const float* outer4,
                                                            const float* inner4,
                                                            float* out_dev_outside4,
                                                            float* out_dev_inside4,
                                                            float* out_half_stroke2);

size_t skia_rs_ganesh_ops_draw_region_write_rect(const int32_t* irect4,
                                                 const float* color4,
                                                 bool wide_color,
                                                 uint8_t* dst);
size_t skia_rs_ganesh_ops_draw_lattice_write_cell(const int32_t* src_irect4,
                                                  const float* dst_rect4,
                                                  int32_t proxy_width,
                                                  int32_t proxy_height,
                                                  bool bottom_left_origin,
                                                  bool is_scale_translate,
                                                  const float* view_m9,
                                                  const float* color4,
                                                  bool wide_color,
                                                  uint8_t* dst);
}

}  // anonymous namespace

// ============================================================================
// 1. QuadPerEdgeAA
// ============================================================================

namespace skgpu::ganesh::QuadPerEdgeAA {

IndexBufferOption CalcIndexBufferOption(GrAAType aa, int numQuads) {
    return static_cast<IndexBufferOption>(skia_rs_ganesh_ops_draw_calc_index_buffer_option(
            static_cast<uint32_t>(aa), numQuads));
}

ColorType MinColorType(SkPMColor4f color) {
    return static_cast<ColorType>(
            skia_rs_ganesh_ops_draw_min_color_type(color.fR, color.fG, color.fB, color.fA));
}

int QuadLimit(IndexBufferOption option) {
    return skia_rs_ganesh_ops_draw_quad_limit(static_cast<uint32_t>(option));
}

sk_sp<const GrBuffer> GetIndexBuffer(GrMeshDrawTarget* target, IndexBufferOption option) {
    auto resourceProvider = target->resourceProvider();
    switch (option) {
        case IndexBufferOption::kPictureFramed: return resourceProvider->refAAQuadIndexBuffer();
        case IndexBufferOption::kIndexedRects:  return resourceProvider->refNonAAQuadIndexBuffer();
        case IndexBufferOption::kTriStrips:
        default:                                return nullptr;
    }
}

bool IssueDraw(const GrCaps& caps,
               GrOpsRenderPass* renderPass,
               const VertexSpec& spec,
               int runningQuadCount,
               int quadsInDraw,
               int maxVerts,
               int absVertBufferOffset) {
    FfiDrawCommand cmd;
    skia_rs_ganesh_ops_draw_plan_issue_draw(caps.avoidLargeIndexBufferDraws(),
                                            static_cast<uint32_t>(spec.indexBufferOption()),
                                            runningQuadCount,
                                            quadsInDraw,
                                            absVertBufferOffset,
                                            &cmd);
    switch (cmd.kind) {
        case 0:
            return renderPass->draw(cmd.arg0, cmd.arg1);
        case 1:
            return renderPass->drawIndexPattern(cmd.arg0, cmd.arg1, cmd.arg2, cmd.arg3, cmd.arg4);
        default:
            return renderPass->drawIndexed(cmd.arg0, cmd.arg1, cmd.arg2, cmd.arg3, cmd.arg4);
    }
}

int VertexSpec::deviceDimensionality() const {
    FfiVertexSpec fs = to_ffi_spec(*this);
    return skia_rs_ganesh_ops_draw_vertex_spec_device_dim(&fs);
}

int VertexSpec::localDimensionality() const {
    FfiVertexSpec fs = to_ffi_spec(*this);
    return skia_rs_ganesh_ops_draw_vertex_spec_local_dim(&fs);
}

CoverageMode VertexSpec::coverageMode() const {
    FfiVertexSpec fs = to_ffi_spec(*this);
    return static_cast<CoverageMode>(skia_rs_ganesh_ops_draw_vertex_spec_coverage_mode(&fs));
}

size_t VertexSpec::vertexSize() const {
    FfiVertexSpec fs = to_ffi_spec(*this);
    return skia_rs_ganesh_ops_draw_vertex_spec_vertex_size(&fs);
}

namespace {
void rust_write_quad_noop(VertexWriter*,
                          const VertexSpec&,
                          const GrQuad*,
                          const GrQuad*,
                          const float[4],
                          const SkPMColor4f&,
                          const SkRect&,
                          const SkRect&) {}
}  // namespace

Tessellator::WriteQuadProc Tessellator::GetWriteQuadProc(const VertexSpec&) {
    return rust_write_quad_noop;
}

Tessellator::Tessellator(const VertexSpec& spec, char* vertices)
        : fVertexSpec(spec), fVertexWriter{vertices}, fWriteProc(GetWriteQuadProc(spec)) {}

void Tessellator::append(GrQuad* deviceQuad,
                         GrQuad* localQuad,
                         const SkPMColor4f& color,
                         const SkRect& uvSubset,
                         GrQuadAAFlags aaFlags) {
    SkASSERT(fVertexWriter);
    FfiVertexSpec fs = to_ffi_spec(fVertexSpec);
    FfiQuad dq = to_ffi_quad(*deviceQuad);
    FfiQuad lq;
    FfiQuad* lqPtr = nullptr;
    if (localQuad) {
        lq = to_ffi_quad(*localQuad);
        lqPtr = &lq;
    }
    float col[4] = {color.fR, color.fG, color.fB, color.fA};
    float sub[4] = {uvSubset.fLeft, uvSubset.fTop, uvSubset.fRight, uvSubset.fBottom};
    SkDEBUGCODE(const size_t expectedBytes =
                        static_cast<size_t>(fVertexSpec.verticesPerQuad()) *
                        fVertexSpec.vertexSize();)
    uint8_t stackBuf[8 * 96];
    size_t written = skia_rs_ganesh_ops_draw_quad_tessellator_append(
            &fs, &dq, lqPtr, col, sub, static_cast<uint32_t>(aaFlags), stackBuf);
    SkASSERT(written == expectedBytes);
    fVertexWriter << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(stackBuf), written);
    from_ffi_quad(dq, deviceQuad);
    if (localQuad) {
        from_ffi_quad(lq, localQuad);
    }
}

namespace {

class QuadPerEdgeAAGeometryProcessor : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(SkArenaAlloc* arena, const VertexSpec& spec) {
        return arena->make([&](void* ptr) { return new (ptr) QuadPerEdgeAAGeometryProcessor(spec); });
    }

    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     const VertexSpec& vertexSpec,
                                     const GrShaderCaps& caps,
                                     const GrBackendFormat& backendFormat,
                                     GrSamplerState samplerState,
                                     const skgpu::Swizzle& swizzle,
                                     sk_sp<GrColorSpaceXform> textureColorSpaceXform,
                                     Saturate saturate) {
        return arena->make([&](void* ptr) {
            return new (ptr) QuadPerEdgeAAGeometryProcessor(vertexSpec,
                                                            caps,
                                                            backendFormat,
                                                            samplerState,
                                                            swizzle,
                                                            std::move(textureColorSpaceXform),
                                                            saturate);
        });
    }

    const char* name() const override { return "QuadPerEdgeAAGeometryProcessor"; }

    void addToKey(const GrShaderCaps&, KeyBuilder* b) const override {
        b->addBool(fTexSubset.isInitialized(), "subset");
        b->addBool(fSampler.isInitialized(), "textured");
        b->addBool(fNeedsPerspective, "perspective");
        b->addBool((fSaturate == Saturate::kYes), "saturate");

        b->addBool(fLocalCoord.isInitialized(), "hasLocalCoords");
        if (fLocalCoord.isInitialized()) {
            b->addBits(1, (kFloat3_GrVertexAttribType == fLocalCoord.cpuType()), "localCoordsType");
        }
        b->addBool(fColor.isInitialized(), "hasColor");
        if (fColor.isInitialized()) {
            b->addBits(1, (kFloat4_GrVertexAttribType == fColor.cpuType()), "colorType");
        }
        uint32_t coverageKey = skia_rs_ganesh_ops_draw_quad_gp_coverage_key(
                static_cast<uint32_t>(fCoverageMode), fGeomSubset.isInitialized());
        b->addBits(2, coverageKey, "coverageMode");
        b->add32(GrColorSpaceXform::XformKey(fTextureColorSpaceXform.get()), "colorSpaceXform");
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        class Impl : public ProgramImpl {
        public:
            void setData(const GrGLSLProgramDataManager& pdman,
                         const GrShaderCaps&,
                         const GrGeometryProcessor& geomProc) override {
                const auto& gp = geomProc.cast<QuadPerEdgeAAGeometryProcessor>();
                fTextureColorSpaceXformHelper.setData(pdman, gp.fTextureColorSpaceXform.get());
            }

        private:
            void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
                using Interpolation = GrGLSLVaryingHandler::Interpolation;
                const auto& gp = args.fGeomProc.cast<QuadPerEdgeAAGeometryProcessor>();
                fTextureColorSpaceXformHelper.emitCode(
                        args.fUniformHandler, gp.fTextureColorSpaceXform.get());

                args.fVaryingHandler->emitAttributes(gp);

                if (gp.fCoverageMode == CoverageMode::kWithPosition) {
                    skia_rs_ganesh_ops_draw_quad_gp_emit_pos_vs(
                            gp.fNeedsPerspective,
                            gp.fPosition.name(),
                            append_to_vert,
                            args.fVertBuilder);
                    gpArgs->fPositionVar = {"position",
                                            gp.fNeedsPerspective ? SkSLType::kFloat3
                                                                 : SkSLType::kFloat2,
                                            GrShaderVar::TypeModifier::None};
                } else {
                    gpArgs->fPositionVar = gp.fPosition.asShaderVar();
                }

                gpArgs->fLocalCoordVar = gp.fLocalCoord.asShaderVar();

                const char* blendDst;
                if (gp.fColor.isInitialized()) {
                    args.fFragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
                    args.fVaryingHandler->addPassThroughAttribute(
                            gp.fColor.asShaderVar(),
                            args.fOutputColor,
                            gp.fCoverageMode == CoverageMode::kWithColor
                                    ? Interpolation::kInterpolated
                                    : Interpolation::kCanBeFlat);
                    blendDst = args.fOutputColor;
                } else {
                    args.fFragBuilder->codeAppendf("half4 %s = half4(1);", args.fOutputColor);
                    blendDst = nullptr;
                }

                if (gp.fSampler.isInitialized()) {
                    args.fFragBuilder->codeAppend("float2 texCoord;");
                    if (gp.fLocalCoord.cpuType() == kFloat3_GrVertexAttribType) {
                        GrGLSLVarying v(gp.fLocalCoord.gpuType());
                        args.fVaryingHandler->addVarying(gp.fLocalCoord.name(), &v);
                        args.fVertBuilder->codeAppendf("%s = %s;", v.vsOut(), gp.fLocalCoord.name());
                        args.fFragBuilder->codeAppendf("texCoord = %s.xy / %s.z;", v.fsIn(), v.fsIn());
                    } else {
                        args.fVaryingHandler->addPassThroughAttribute(
                                gp.fLocalCoord.asShaderVar(), "texCoord");
                    }

                    if (gp.fTexSubset.isInitialized()) {
                        args.fFragBuilder->codeAppend("float4 subset;");
                        args.fVaryingHandler->addPassThroughAttribute(gp.fTexSubset.asShaderVar(),
                                                                      "subset",
                                                                      Interpolation::kCanBeFlat);
                        args.fFragBuilder->codeAppend(
                                "texCoord = clamp(texCoord, subset.LT, subset.RB);");
                    }

                    args.fFragBuilder->codeAppendf(
                            "%s = %s(",
                            args.fOutputColor,
                            (gp.fSaturate == Saturate::kYes) ? "saturate" : "");
                    args.fFragBuilder->appendTextureLookupAndBlend(
                            blendDst,
                            SkBlendMode::kModulate,
                            args.fTexSamplers[0],
                            "texCoord",
                            &fTextureColorSpaceXformHelper);
                    args.fFragBuilder->codeAppend(");");
                }

                if (gp.fCoverageMode == CoverageMode::kWithPosition) {
                    GrGLSLVarying coverage(SkSLType::kFloat);
                    args.fVaryingHandler->addVarying("coverage", &coverage);
                    skia_rs_ganesh_ops_draw_quad_gp_emit_coverage_vs(
                            gp.fNeedsPerspective,
                            coverage.vsOut(),
                            gp.fPosition.name(),
                            gp.fCoverage.isInitialized() ? gp.fCoverage.name() : "",
                            append_to_vert,
                            args.fVertBuilder);

                    std::string preStr, postStr;
                    auto capture = [](void* ctx, const char* data, size_t len) {
                        static_cast<std::string*>(ctx)->assign(data, len);
                    };
                    skia_rs_ganesh_ops_draw_quad_gp_emit_coverage_fs(
                            gp.fNeedsPerspective,
                            coverage.fsIn(),
                            gp.fGeomSubset.isInitialized(),
                            args.fOutputCoverage,
                            capture,
                            &preStr,
                            capture,
                            &postStr);

                    args.fFragBuilder->codeAppend(preStr.c_str());
                    if (gp.fGeomSubset.isInitialized()) {
                        args.fFragBuilder->codeAppend("float4 geoSubset;");
                        args.fVaryingHandler->addPassThroughAttribute(gp.fGeomSubset.asShaderVar(),
                                                                      "geoSubset",
                                                                      Interpolation::kCanBeFlat);
                    }
                    args.fFragBuilder->codeAppend(postStr.c_str());
                } else {
                    args.fFragBuilder->codeAppendf("const half4 %s = half4(1);",
                                                   args.fOutputCoverage);
                }
            }

            GrGLSLColorSpaceXformHelper fTextureColorSpaceXformHelper;
        };

        return std::make_unique<Impl>();
    }

private:
    QuadPerEdgeAAGeometryProcessor(const VertexSpec& spec)
            : INHERITED(kQuadPerEdgeAAGeometryProcessor_ClassID)
            , fTextureColorSpaceXform(nullptr) {
        SkASSERT(!spec.hasSubset());
        this->initializeAttrs(spec);
        this->setTextureSamplerCnt(0);
    }

    QuadPerEdgeAAGeometryProcessor(const VertexSpec& spec,
                                   const GrShaderCaps&,
                                   const GrBackendFormat& backendFormat,
                                   GrSamplerState samplerState,
                                   const skgpu::Swizzle& swizzle,
                                   sk_sp<GrColorSpaceXform> textureColorSpaceXform,
                                   Saturate saturate)
            : INHERITED(kQuadPerEdgeAAGeometryProcessor_ClassID)
            , fSaturate(saturate)
            , fTextureColorSpaceXform(std::move(textureColorSpaceXform))
            , fSampler(samplerState, backendFormat, swizzle) {
        SkASSERT(spec.hasLocalCoords());
        this->initializeAttrs(spec);
        this->setTextureSamplerCnt(1);
    }

    void initializeAttrs(const VertexSpec& spec) {
        fNeedsPerspective = spec.deviceDimensionality() == 3;
        fCoverageMode = spec.coverageMode();

        if (fCoverageMode == CoverageMode::kWithPosition) {
            if (fNeedsPerspective) {
                fPosition = {"positionWithCoverage", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
            } else {
                fPosition = {"position", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
                fCoverage = {"coverage", kFloat_GrVertexAttribType, SkSLType::kFloat};
            }
        } else {
            if (fNeedsPerspective) {
                fPosition = {"position", kFloat3_GrVertexAttribType, SkSLType::kFloat3};
            } else {
                fPosition = {"position", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
            }
        }

        if (spec.requiresGeometrySubset()) {
            fGeomSubset = {"geomSubset", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        }

        int localDim = spec.localDimensionality();
        if (localDim == 3) {
            fLocalCoord = {"localCoord", kFloat3_GrVertexAttribType, SkSLType::kFloat3};
        } else if (localDim == 2) {
            fLocalCoord = {"localCoord", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        }

        if (spec.hasVertexColors()) {
            fColor = MakeColorAttribute("color", ColorType::kFloat == spec.colorType());
        }

        if (spec.hasSubset()) {
            fTexSubset = {"texSubset", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        }

        this->setVertexAttributesWithImplicitOffsets(&fPosition, 6);
    }

    const TextureSampler& onTextureSampler(int) const override { return fSampler; }

    Attribute fPosition;
    Attribute fCoverage;
    Attribute fColor;
    Attribute fLocalCoord;
    Attribute fGeomSubset;
    Attribute fTexSubset;
    bool fNeedsPerspective;
    Saturate fSaturate = Saturate::kNo;
    CoverageMode fCoverageMode;
    sk_sp<GrColorSpaceXform> fTextureColorSpaceXform;
    TextureSampler fSampler;

    using INHERITED = GrGeometryProcessor;
};

}  // namespace

GrGeometryProcessor* MakeProcessor(SkArenaAlloc* arena, const VertexSpec& spec) {
    return QuadPerEdgeAAGeometryProcessor::Make(arena, spec);
}

GrGeometryProcessor* MakeTexturedProcessor(SkArenaAlloc* arena,
                                           const VertexSpec& spec,
                                           const GrShaderCaps& caps,
                                           const GrBackendFormat& backendFormat,
                                           GrSamplerState samplerState,
                                           const skgpu::Swizzle& swizzle,
                                           sk_sp<GrColorSpaceXform> textureColorSpaceXform,
                                           Saturate saturate) {
    return QuadPerEdgeAAGeometryProcessor::Make(arena,
                                                spec,
                                                caps,
                                                backendFormat,
                                                samplerState,
                                                swizzle,
                                                std::move(textureColorSpaceXform),
                                                saturate);
}

}  // namespace skgpu::ganesh::QuadPerEdgeAA

// ============================================================================
// 2. FillRectOp
// ============================================================================

namespace {

using VertexSpec = skgpu::ganesh::QuadPerEdgeAA::VertexSpec;
using ColorType = skgpu::ganesh::QuadPerEdgeAA::ColorType;
using Subset = skgpu::ganesh::QuadPerEdgeAA::Subset;

#if defined(GPU_TEST_UTILS)
SkString dump_quad_info(int index,
                        const GrQuad* deviceQuad,
                        const GrQuad* localQuad,
                        const SkPMColor4f& color,
                        GrQuadAAFlags aaFlags) {
    GrQuad safeLocal = localQuad ? *localQuad : GrQuad();
    SkString str;
    str.appendf("%d: Color: [%.2f, %.2f, %.2f, %.2f], Edge AA: l%u_t%u_r%u_b%u, \n"
                "  device quad: [(%.2f, %2.f, %.2f), (%.2f, %.2f, %.2f), (%.2f, %.2f, %.2f), "
                "(%.2f, %.2f, %.2f)],\n"
                "  local quad: [(%.2f, %2.f, %.2f), (%.2f, %.2f, %.2f), (%.2f, %.2f, %.2f), "
                "(%.2f, %.2f, %.2f)]\n",
                index,
                color.fR, color.fG, color.fB, color.fA,
                (uint32_t)(aaFlags & GrQuadAAFlags::kLeft),
                (uint32_t)(aaFlags & GrQuadAAFlags::kTop),
                (uint32_t)(aaFlags & GrQuadAAFlags::kRight),
                (uint32_t)(aaFlags & GrQuadAAFlags::kBottom),
                deviceQuad->x(0), deviceQuad->y(0), deviceQuad->w(0),
                deviceQuad->x(1), deviceQuad->y(1), deviceQuad->w(1),
                deviceQuad->x(2), deviceQuad->y(2), deviceQuad->w(2),
                deviceQuad->x(3), deviceQuad->y(3), deviceQuad->w(3),
                safeLocal.x(0), safeLocal.y(0), safeLocal.w(0),
                safeLocal.x(1), safeLocal.y(1), safeLocal.w(1),
                safeLocal.x(2), safeLocal.y(2), safeLocal.w(2),
                safeLocal.x(3), safeLocal.y(3), safeLocal.w(3));
    return str;
}
#endif

class FillRectOpImpl final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelperWithStencil;

public:
    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            GrAAType aaType,
                            DrawQuad* quad,
                            const GrUserStencilSettings* stencilSettings,
                            Helper::InputFlags inputFlags) {
        GrQuadUtils::ResolveAAType(
                aaType, quad->fEdgeFlags, quad->fDevice, &aaType, &quad->fEdgeFlags);
        return Helper::FactoryHelper<FillRectOpImpl>(
                context, std::move(paint), aaType, quad, stencilSettings, inputFlags);
    }

    FillRectOpImpl(GrProcessorSet* processorSet,
                   SkPMColor4f paintColor,
                   GrAAType aaType,
                   DrawQuad* quad,
                   const GrUserStencilSettings* stencil,
                   Helper::InputFlags inputFlags)
            : INHERITED(ClassID())
            , fHelper(processorSet, aaType, stencil, inputFlags)
            , fQuads(1, !fHelper.isTrivial()) {
        bool hairline = GrQuadUtils::WillUseHairline(quad->fDevice, aaType, quad->fEdgeFlags);
        this->setBounds(quad->fDevice.bounds(),
                        HasAABloat(aaType == GrAAType::kCoverage),
                        hairline ? IsHairline::kYes : IsHairline::kNo);
        DrawQuad extra;
        int count = GrQuadUtils::ClipToW0(quad, &extra);
        if (count == 0) {
            quad->fEdgeFlags = GrQuadAAFlags::kNone;
            count = 1;
        }
        fQuads.append(quad->fDevice,
                      {paintColor, quad->fEdgeFlags},
                      fHelper.isTrivial() ? nullptr : &quad->fLocal);
        if (count > 1) {
            fQuads.append(extra.fDevice,
                          {paintColor, extra.fEdgeFlags},
                          fHelper.isTrivial() ? nullptr : &extra.fLocal);
        }
    }

    const char* name() const override { return "FillRectOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            return fHelper.visitProxies(func);
        }
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        auto iter = fQuads.metadata();
        SkAssertResult(iter.next());
        GrProcessorAnalysisColor quadColors(iter->fColor);
        while (iter.next()) {
            quadColors = GrProcessorAnalysisColor::Combine(quadColors, iter->fColor);
            if (quadColors.isUnknown()) {
                break;
            }
        }
        auto coverage = fHelper.aaType() == GrAAType::kCoverage
                                ? GrProcessorAnalysisCoverage::kSingleChannel
                                : GrProcessorAnalysisCoverage::kNone;
        auto result = fHelper.finalizeProcessors(caps, clip, clampType, coverage, &quadColors);
        iter = fQuads.metadata();
        SkPMColor4f colorOverride;
        if (quadColors.isConstant(&colorOverride)) {
            fColorType = skgpu::ganesh::QuadPerEdgeAA::MinColorType(colorOverride);
            while (iter.next()) {
                iter->fColor = colorOverride;
            }
        } else {
            fColorType = ColorType::kNone;
            while (iter.next()) {
                fColorType = std::max(
                        fColorType, skgpu::ganesh::QuadPerEdgeAA::MinColorType(iter->fColor));
            }
        }
        if (fColorType == ColorType::kNone && !result.hasColorFragmentProcessor()) {
            fColorType = ColorType::kByte;
        }
        return result;
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    DEFINE_OP_CLASS_ID

private:
    friend class skgpu::ganesh::FillRectOp;

#if defined(GPU_TEST_UTILS)
    int numQuads() const final { return fQuads.count(); }
#endif

    VertexSpec vertexSpec() const {
        auto indexBufferOption = skgpu::ganesh::QuadPerEdgeAA::CalcIndexBufferOption(
                fHelper.aaType(), fQuads.count());
        return VertexSpec(fQuads.deviceQuadType(),
                          fColorType,
                          fQuads.localQuadType(),
                          fHelper.usesLocalCoords(),
                          Subset::kNo,
                          fHelper.aaType(),
                          fHelper.compatibleWithCoverageAsAlpha(),
                          indexBufferOption);
    }

    GrProgramInfo* programInfo() override { return fProgramInfo; }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        const VertexSpec vertexSpec = this->vertexSpec();
        GrGeometryProcessor* gp = skgpu::ganesh::QuadPerEdgeAA::MakeProcessor(arena, vertexSpec);
        fProgramInfo = fHelper.createProgramInfoWithStencil(caps,
                                                            arena,
                                                            writeView,
                                                            usesMSAASurface,
                                                            std::move(appliedClip),
                                                            dstProxyView,
                                                            gp,
                                                            vertexSpec.primitiveType(),
                                                            renderPassXferBarriers,
                                                            colorLoadOp);
    }

    void onPrePrepareDraws(GrRecordingContext* rContext,
                           const GrSurfaceProxyView& writeView,
                           GrAppliedClip* clip,
                           const GrDstProxyView& dstProxyView,
                           GrXferBarrierFlags renderPassXferBarriers,
                           GrLoadOp colorLoadOp) override {
        TRACE_EVENT0("skia.gpu", TRACE_FUNC);
        INHERITED::onPrePrepareDraws(
                rContext, writeView, clip, dstProxyView, renderPassXferBarriers, colorLoadOp);
        SkArenaAlloc* arena = rContext->priv().recordTimeAllocator();
        const VertexSpec vertexSpec = this->vertexSpec();
        const int totalNumVertices = fQuads.count() * vertexSpec.verticesPerQuad();
        fPrePreparedVertices =
                arena->makeArrayDefault<char>(vertexSpec.vertexSize() * totalNumVertices);
        this->tessellate(vertexSpec, fPrePreparedVertices);
    }

    void tessellate(const VertexSpec& vertexSpec, char* dst) const {
        static constexpr SkRect kEmptyDomain = SkRect::MakeEmpty();
        skgpu::ganesh::QuadPerEdgeAA::Tessellator tessellator(vertexSpec, dst);
        auto iter = fQuads.iterator();
        while (iter.next()) {
            auto info = iter.metadata();
            tessellator.append(
                    iter.deviceQuad(), iter.localQuad(), info.fColor, kEmptyDomain, info.fAAFlags);
        }
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        TRACE_EVENT0("skia.gpu", TRACE_FUNC);
        const VertexSpec vertexSpec = this->vertexSpec();
        const int totalNumVertices = fQuads.count() * vertexSpec.verticesPerQuad();
        void* vdata = target->makeVertexSpace(
                vertexSpec.vertexSize(), totalNumVertices, &fVertexBuffer, &fBaseVertex);
        if (!vdata) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }
        if (fPrePreparedVertices) {
            memcpy(vdata, fPrePreparedVertices, vertexSpec.vertexSize() * totalNumVertices);
        } else {
            this->tessellate(vertexSpec, static_cast<char*>(vdata));
        }
        if (vertexSpec.needsIndexBuffer()) {
            fIndexBuffer = skgpu::ganesh::QuadPerEdgeAA::GetIndexBuffer(
                    target, vertexSpec.indexBufferOption());
            if (!fIndexBuffer) {
                SKIA_LOG_E("Could not allocate indices");
                return false;
            }
        }
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (!fVertexBuffer) {
            return false;
        }
        const VertexSpec vertexSpec = this->vertexSpec();
        if (vertexSpec.needsIndexBuffer() && !fIndexBuffer) {
            return false;
        }
        if (!fProgramInfo) {
            this->createProgramInfo(flushState);
            if (!fProgramInfo) {
                return false;
            }
        }
        const int totalNumVertices = fQuads.count() * vertexSpec.verticesPerQuad();
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindBuffers(std::move(fIndexBuffer), nullptr, std::move(fVertexBuffer));
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        return skgpu::ganesh::QuadPerEdgeAA::IssueDraw(flushState->caps(),
                                                       flushState->opsRenderPass(),
                                                       vertexSpec,
                                                       0,
                                                       fQuads.count(),
                                                       totalNumVertices,
                                                       fBaseVertex);
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        TRACE_EVENT0("skia.gpu", TRACE_FUNC);
        auto that = t->cast<FillRectOpImpl>();
        bool upgradeToCoverageAAOnMerge = false;
        if (fHelper.aaType() != that->fHelper.aaType()) {
            if (!CanUpgradeAAOnMerge(fHelper.aaType(), that->fHelper.aaType())) {
                return CombineResult::kCannotCombine;
            }
            upgradeToCoverageAAOnMerge = true;
        }
        if (CombinedQuadCountWillOverflow(
                    fHelper.aaType(), upgradeToCoverageAAOnMerge, fQuads.count() + that->fQuads.count())) {
            return CombineResult::kCannotCombine;
        }
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds(), true)) {
            return CombineResult::kCannotCombine;
        }
        fColorType = std::max(fColorType, that->fColorType);
        if (upgradeToCoverageAAOnMerge) {
            fHelper.setAAType(GrAAType::kCoverage);
        }
        fQuads.concat(that->fQuads);
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString str = SkStringPrintf("# draws: %d\n", fQuads.count());
        str.appendf("Device quad type: %u, local quad type: %u\n",
                    (uint32_t)fQuads.deviceQuadType(),
                    (uint32_t)fQuads.localQuadType());
        str += fHelper.dumpInfo();
        int i = 0;
        auto iter = fQuads.iterator();
        while (iter.next()) {
            const ColorAndAA& info = iter.metadata();
            str += dump_quad_info(i, iter.deviceQuad(), iter.localQuad(), info.fColor, info.fAAFlags);
            i++;
        }
        return str;
    }
#endif

    bool canAddQuads(int numQuads, GrAAType aaType) {
        uint32_t newAA = 0;
        if (!skia_rs_ganesh_ops_draw_fill_rect_can_add_quads(
                    fQuads.count(),
                    static_cast<uint32_t>(fHelper.aaType()),
                    numQuads,
                    static_cast<uint32_t>(aaType),
                    &newAA)) {
            return false;
        }
        fHelper.setAAType(static_cast<GrAAType>(newAA));
        return true;
    }

    bool addQuad(DrawQuad* quad, const SkPMColor4f& color, GrAAType aaType) {
        SkRect newBounds = this->bounds();
        newBounds.joinPossiblyEmptyRect(quad->fDevice.bounds());
        DrawQuad extra;
        int count = quad->fEdgeFlags != GrQuadAAFlags::kNone ? GrQuadUtils::ClipToW0(quad, &extra) : 1;
        if (count == 0) {
            return true;
        } else if (!this->canAddQuads(count, aaType)) {
            return false;
        } else {
            fQuads.append(quad->fDevice,
                          {color, quad->fEdgeFlags},
                          fHelper.isTrivial() ? nullptr : &quad->fLocal);
            if (count > 1) {
                fQuads.append(extra.fDevice,
                              {color, extra.fEdgeFlags},
                              fHelper.isTrivial() ? nullptr : &extra.fLocal);
            }
            this->setBounds(newBounds, HasAABloat(fHelper.aaType() == GrAAType::kCoverage), IsHairline::kNo);
            return true;
        }
    }

    struct ColorAndAA {
        SkPMColor4f fColor;
        GrQuadAAFlags fAAFlags;
    };

    Helper fHelper;
    GrQuadBuffer<ColorAndAA> fQuads;
    char* fPrePreparedVertices = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;
    ColorType fColorType;
    sk_sp<const GrBuffer> fVertexBuffer;
    sk_sp<const GrBuffer> fIndexBuffer;
    int fBaseVertex;

    using INHERITED = GrMeshDrawOp;
};

}  // anonymous namespace

namespace skgpu::ganesh {

GrOp::Owner FillRectOp::Make(GrRecordingContext* context,
                             GrPaint&& paint,
                             GrAAType aaType,
                             DrawQuad* quad,
                             const GrUserStencilSettings* stencil,
                             InputFlags inputFlags) {
    return FillRectOpImpl::Make(
            context, std::move(paint), aaType, std::move(quad), stencil, inputFlags);
}

GrOp::Owner FillRectOp::MakeNonAARect(GrRecordingContext* context,
                                      GrPaint&& paint,
                                      const SkMatrix& view,
                                      const SkRect& rect,
                                      const GrUserStencilSettings* stencil) {
    DrawQuad quad{GrQuad::MakeFromRect(rect, view), GrQuad(rect), GrQuadAAFlags::kNone};
    return FillRectOpImpl::Make(
            context, std::move(paint), GrAAType::kNone, &quad, stencil, InputFlags::kNone);
}

GrOp::Owner FillRectOp::MakeOp(GrRecordingContext* context,
                               GrPaint&& paint,
                               GrAAType aaType,
                               const SkMatrix& viewMatrix,
                               const GrQuadSetEntry quads[],
                               int cnt,
                               const GrUserStencilSettings* stencilSettings,
                               int* numConsumed) {
    SkASSERT(cnt > 0);
    DrawQuad quad{GrQuad::MakeFromRect(quads[0].fRect, viewMatrix),
                  GrQuad::MakeFromRect(quads[0].fRect, quads[0].fLocalMatrix),
                  quads[0].fAAFlags};
    paint.setColor4f(quads[0].fColor);
    GrOp::Owner op = FillRectOp::Make(
            context, std::move(paint), aaType, &quad, stencilSettings, InputFlags::kNone);
    auto fillRects = op->cast<FillRectOpImpl>();

    *numConsumed = 1;
    for (int i = 1; i < cnt; ++i) {
        quad = {GrQuad::MakeFromRect(quads[i].fRect, viewMatrix),
                GrQuad::MakeFromRect(quads[i].fRect, quads[i].fLocalMatrix),
                quads[i].fAAFlags};
        GrAAType resolvedAA;
        GrQuadUtils::ResolveAAType(
                aaType, quads[i].fAAFlags, quad.fDevice, &resolvedAA, &quad.fEdgeFlags);
        if (!fillRects->addQuad(&quad, quads[i].fColor, resolvedAA)) {
            break;
        }
        (*numConsumed)++;
    }
    return op;
}

void FillRectOp::AddFillRectOps(skgpu::ganesh::SurfaceDrawContext* sdc,
                                const GrClip* clip,
                                GrRecordingContext* context,
                                GrPaint&& paint,
                                GrAAType aaType,
                                const SkMatrix& viewMatrix,
                                const GrQuadSetEntry quads[],
                                int cnt,
                                const GrUserStencilSettings* stencilSettings) {
    int offset = 0;
    int numLeft = cnt;
    while (numLeft) {
        int numConsumed = 0;
        GrOp::Owner op = MakeOp(context,
                                GrPaint::Clone(paint),
                                aaType,
                                viewMatrix,
                                &quads[offset],
                                numLeft,
                                stencilSettings,
                                &numConsumed);
        offset += numConsumed;
        numLeft -= numConsumed;
        sdc->addDrawOp(clip, std::move(op));
    }
    SkASSERT(offset == cnt);
}

#if defined(GPU_TEST_UTILS)
uint32_t FillRectOp::ClassID() { return FillRectOpImpl::ClassID(); }
#endif

}  // namespace skgpu::ganesh

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(FillRectOp) {
    SkMatrix viewMatrix = GrTest::TestMatrixInvertible(random);
    SkRect rect = GrTest::TestRect(random);
    GrAAType aaType = GrAAType::kNone;
    if (random->nextBool()) {
        aaType = (numSamples > 1) ? GrAAType::kMSAA : GrAAType::kCoverage;
    }
    const GrUserStencilSettings* stencil =
            random->nextBool() ? nullptr : GrGetRandomStencil(random, context);
    GrQuadAAFlags aaFlags = GrQuadAAFlags::kNone;
    aaFlags |= random->nextBool() ? GrQuadAAFlags::kLeft : GrQuadAAFlags::kNone;
    aaFlags |= random->nextBool() ? GrQuadAAFlags::kTop : GrQuadAAFlags::kNone;
    aaFlags |= random->nextBool() ? GrQuadAAFlags::kRight : GrQuadAAFlags::kNone;
    aaFlags |= random->nextBool() ? GrQuadAAFlags::kBottom : GrQuadAAFlags::kNone;

    if (random->nextBool()) {
        if (random->nextBool()) {
            SkMatrix localMatrix = GrTest::TestMatrixInvertible(random);
            DrawQuad quad = {GrQuad::MakeFromRect(rect, viewMatrix),
                             GrQuad::MakeFromRect(rect, localMatrix),
                             aaFlags};
            return skgpu::ganesh::FillRectOp::Make(
                    context, std::move(paint), aaType, &quad, stencil);
        } else {
            SkRect localRect = GrTest::TestRect(random);
            DrawQuad quad = {GrQuad::MakeFromRect(rect, viewMatrix), GrQuad(localRect), aaFlags};
            return skgpu::ganesh::FillRectOp::Make(
                    context, std::move(paint), aaType, &quad, stencil);
        }
    } else {
        DrawQuad quad = {GrQuad::MakeFromRect(rect, viewMatrix), GrQuad(rect), aaFlags};
        return skgpu::ganesh::FillRectOp::Make(context, std::move(paint), aaType, &quad, stencil);
    }
}
#endif

// ============================================================================
// 3. FillRRectOp
// ============================================================================

namespace skgpu::ganesh::FillRRectOp {

namespace {

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gFillRRectVertexBufferKey);
SKGPU_DECLARE_STATIC_UNIQUE_KEY(gFillRRectIndexBufferKey);

class FillRRectOpImpl final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    struct LocalCoords {
        enum class Type : bool { kRect, kMatrix };
        LocalCoords(const SkRect& localRect) : fType(Type::kRect), fRect(localRect) {}
        LocalCoords(const SkMatrix& localMatrix) : fType(Type::kMatrix), fMatrix(localMatrix) {}
        Type fType;
        union {
            SkRect fRect;
            SkMatrix fMatrix;
        };
    };

    enum class ProcessorFlags {
        kNone = 0,
        kUseHWDerivatives = 1 << 0,
        kHasLocalCoords = 1 << 1,
        kWideColor = 1 << 2,
        kMSAAEnabled = 1 << 3,
        kFakeNonAA = 1 << 4,
    };
    constexpr static int kNumProcessorFlags = 5;

    static GrOp::Owner Make(GrRecordingContext* ctx,
                            SkArenaAlloc* arena,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRRect& rrect,
                            const LocalCoords& localCoords,
                            GrAA aa) {
        const GrCaps* caps = ctx->priv().caps();
        if (!caps->drawInstancedSupport()) {
            return nullptr;
        }
        if (std::max(rrect.height(), rrect.width()) >= 1e6f) {
            return nullptr;
        }
        if (viewMatrix.hasPerspective()) {
            return nullptr;
        }
        uint32_t flags = 0;
        float vm[9], rrRect[4], radii[8];
        matrix_to_9(viewMatrix, vm);
        rect_to_4(rrect.rect(), rrRect);
        const SkVector* rad = SkRRectPriv::GetRadiiArray(rrect);
        for (int i = 0; i < 4; ++i) {
            radii[2 * i] = rad[i].fX;
            radii[2 * i + 1] = rad[i].fY;
        }
        if (skia_rs_ganesh_ops_draw_fill_rrect_can_use_hw_derivatives(
                    caps->shaderCaps()->fShaderDerivativeSupport,
                    vm,
                    rrRect,
                    radii,
                    static_cast<int32_t>(rrect.getType()))) {
            flags |= static_cast<uint32_t>(ProcessorFlags::kUseHWDerivatives);
        }
        if (aa == GrAA::kNo) {
            flags |= static_cast<uint32_t>(ProcessorFlags::kFakeNonAA);
        }
        return Helper::FactoryHelper<FillRRectOpImpl>(ctx,
                                                      std::move(paint),
                                                      arena,
                                                      viewMatrix,
                                                      rrect,
                                                      localCoords,
                                                      static_cast<ProcessorFlags>(flags));
    }

    const char* name() const override { return "FillRRectOp"; }
    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    ClipResult clipToShape(skgpu::ganesh::SurfaceDrawContext*,
                           SkClipOp clipOp,
                           const SkMatrix& clipMatrix,
                           const GrShape& shape,
                           GrAA aa) override {
        bool fakeNonAA = (static_cast<uint32_t>(fProcessorFlags) &
                          static_cast<uint32_t>(ProcessorFlags::kFakeNonAA)) != 0;
        if ((shape.isRect() || shape.isRRect()) &&
            clipOp == SkClipOp::kIntersect &&
            (aa == GrAA::kNo) == fakeNonAA) {
            SkRRect clipRRect;
            if (clipMatrix == fHeadInstance->fViewMatrix) {
                if (shape.isRect()) {
                    clipRRect.setRect(shape.rect());
                } else {
                    clipRRect = shape.rrect();
                }
            } else {
                if (clipMatrix.hasPerspective()) {
                    return ClipResult::kFail;
                }
                SkMatrix clipToView;
                if (!fHeadInstance->fViewMatrix.invert(&clipToView)) {
                    return ClipResult::kClippedOut;
                }
                clipToView.preConcat(clipMatrix);
                float ctv[9];
                matrix_to_9(clipToView, ctv);
                if (skia_rs_ganesh_ops_draw_fill_rrect_skews_are_relevant(ctv)) {
                    return ClipResult::kFail;
                }
                clipToView.setSkewX(0);
                clipToView.setSkewY(0);
                if (shape.isRect()) {
                    clipRRect.setRect(clipToView.mapRect(shape.rect()));
                } else if (auto rr = shape.rrect().transform(clipToView)) {
                    clipRRect = *rr;
                } else {
                    return ClipResult::kFail;
                }
            }

            SkRRect isectRRect;
            if (fHeadInstance->fRRect.isRect() && clipRRect.isRect()) {
                SkRect isectRect;
                if (!isectRect.intersect(fHeadInstance->fRRect.rect(), clipRRect.rect())) {
                    return ClipResult::kClippedOut;
                }
                isectRRect.setRect(isectRect);
            } else {
                isectRRect = SkRRectPriv::ConservativeIntersect(fHeadInstance->fRRect, clipRRect);
                if (isectRRect.isEmpty()) {
                    return ClipResult::kFail;
                }
            }

            SkRect devISectBounds = fHeadInstance->fViewMatrix.mapRect(isectRRect.rect());
            if (devISectBounds.width() < 1.f || devISectBounds.height() < 1.f) {
                return ClipResult::kFail;
            }

            if (fHeadInstance->fLocalCoords.fType == LocalCoords::Type::kRect) {
                float o4[4], l4[4], i4[4], res4[4];
                rect_to_4(fHeadInstance->fRRect.rect(), o4);
                rect_to_4(fHeadInstance->fLocalCoords.fRect, l4);
                rect_to_4(isectRRect.rect(), i4);
                skia_rs_ganesh_ops_draw_fill_rrect_update_local_rect(o4, l4, i4, res4);
                fHeadInstance->fLocalCoords.fRect = rect_from_4(res4);
            }
            fHeadInstance->fRRect = isectRRect;
            return ClipResult::kClippedGeometrically;
        }
        return ClipResult::kFail;
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        bool isWideColor;
        auto analysis = fHelper.finalizeProcessors(
                caps, clip, clampType, GrProcessorAnalysisCoverage::kSingleChannel,
                &fHeadInstance->fColor, &isWideColor);
        uint32_t f = static_cast<uint32_t>(fProcessorFlags);
        if (isWideColor) {
            f |= static_cast<uint32_t>(ProcessorFlags::kWideColor);
        }
        if (analysis.usesLocalCoords()) {
            f |= static_cast<uint32_t>(ProcessorFlags::kHasLocalCoords);
        }
        fProcessorFlags = static_cast<ProcessorFlags>(f);
        return analysis;
    }

    CombineResult onCombineIfPossible(GrOp* op, SkArenaAlloc*, const GrCaps& caps) override {
        auto that = op->cast<FillRRectOpImpl>();
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds()) ||
            fProcessorFlags != that->fProcessorFlags) {
            return CombineResult::kCannotCombine;
        }
        *fTailInstance = that->fHeadInstance;
        fTailInstance = that->fTailInstance;
        fInstanceCount += that->fInstanceCount;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString str = SkStringPrintf("# instances: %d\n", fInstanceCount);
        str += fHelper.dumpInfo();
        int i = 0;
        for (Instance* tmp = fHeadInstance; tmp; tmp = tmp->fNext, ++i) {
            str.appendf("%d: Color: [%.2f, %.2f, %.2f, %.2f] ",
                        i, tmp->fColor.fR, tmp->fColor.fG, tmp->fColor.fB, tmp->fColor.fA);
            SkMatrix m = tmp->fViewMatrix;
            str.appendf("ViewMatrix: [%.2f, %.2f, %.2f, %.2f, %.2f, %.2f, %.2f, %.2f, %.2f] ",
                        m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]);
            SkRect r = tmp->fRRect.rect();
            str.appendf("Rect: [%f %f %f %f]\n", r.fLeft, r.fTop, r.fRight, r.fBottom);
        }
        return str;
    }
#endif

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }
        size_t instanceStride = fProgramInfo->geomProc().instanceStride();
        VertexWriter instanceWriter = target->makeVertexWriter(
                instanceStride, fInstanceCount, &fInstanceBuffer, &fBaseInstance);
        if (!instanceWriter) {
            return false;
        }
        uint32_t flags = static_cast<uint32_t>(fProcessorFlags);
        uint8_t instBuf[128];
        for (Instance* i = fHeadInstance; i; i = i->fNext) {
            float vm[9], rrRect[4], radii[8], lr[4], lm[9];
            matrix_to_9(i->fViewMatrix, vm);
            rect_to_4(i->fRRect.rect(), rrRect);
            const SkVector* rad = SkRRectPriv::GetRadiiArray(i->fRRect);
            for (int c = 0; c < 4; ++c) {
                radii[2 * c] = rad[c].fX;
                radii[2 * c + 1] = rad[c].fY;
            }
            bool localIsMat = (i->fLocalCoords.fType == LocalCoords::Type::kMatrix);
            if (localIsMat) {
                matrix_to_9(i->fLocalCoords.fMatrix, lm);
            } else {
                rect_to_4(i->fLocalCoords.fRect, lr);
            }
            float col[4] = {i->fColor.fR, i->fColor.fG, i->fColor.fB, i->fColor.fA};
            size_t n = skia_rs_ganesh_ops_draw_fill_rrect_write_instance(
                    vm,
                    rrRect,
                    radii,
                    localIsMat,
                    localIsMat ? nullptr : lr,
                    localIsMat ? lm : nullptr,
                    col,
                    flags,
                    instBuf);
            SkASSERT(n == instanceStride);
            instanceWriter << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(instBuf), n);
        }

        size_t idxLen = 0;
        const uint16_t* idxData = skia_rs_ganesh_ops_draw_fill_rrect_index_data(&idxLen);
        SKGPU_DEFINE_STATIC_UNIQUE_KEY(gFillRRectIndexBufferKey);
        fIndexBuffer = target->resourceProvider()->findOrMakeStaticBuffer(
                GrGpuBufferType::kIndex,
                idxLen * sizeof(uint16_t),
                idxData,
                gFillRRectIndexBufferKey);

        size_t vtxLen = 0;
        const void* vtxData = skia_rs_ganesh_ops_draw_fill_rrect_vertex_data(&vtxLen);
        SKGPU_DEFINE_STATIC_UNIQUE_KEY(gFillRRectVertexBufferKey);
        fVertexBuffer = target->resourceProvider()->findOrMakeStaticBuffer(
                GrGpuBufferType::kVertex,
                vtxLen * 12 * sizeof(float),
                vtxData,
                gFillRRectVertexBufferKey);
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect&) override {
        if (!fInstanceBuffer || !fIndexBuffer || !fVertexBuffer) {
            return false;
        }
        size_t idxLen = 0;
        (void)skia_rs_ganesh_ops_draw_fill_rrect_index_data(&idxLen);
        flushState->bindPipelineAndScissorClip(*fProgramInfo, this->bounds());
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        flushState->bindBuffers(std::move(fIndexBuffer),
                                std::move(fInstanceBuffer),
                                std::move(fVertexBuffer));
        return flushState->drawIndexedInstanced(
                static_cast<int>(idxLen), 0, fInstanceCount, fBaseInstance, 0);
    }

private:
    friend class ::GrSimpleMeshDrawOpHelper;
    friend class ::GrOp;

    class Processor final : public GrGeometryProcessor {
    public:
        static GrGeometryProcessor* Make(SkArenaAlloc* arena, GrAAType aaType, ProcessorFlags flags) {
            return arena->make([&](void* ptr) { return new (ptr) Processor(aaType, flags); });
        }

        const char* name() const override { return "FillRRectOp::Processor"; }

        void addToKey(const GrShaderCaps&, KeyBuilder* b) const override {
            b->addBits(kNumProcessorFlags, static_cast<uint32_t>(fFlags), "flags");
        }

        std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
            class Impl : public ProgramImpl {
            public:
                void setData(const GrGLSLProgramDataManager&,
                             const GrShaderCaps&,
                             const GrGeometryProcessor&) override {}

            private:
                void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
                    const auto& proc = args.fGeomProc.cast<Processor>();
                    uint32_t flags = static_cast<uint32_t>(proc.fFlags);
                    bool useHWDerivatives =
                            (flags & static_cast<uint32_t>(ProcessorFlags::kUseHWDerivatives)) != 0;
                    bool hasLocalCoords =
                            (flags & static_cast<uint32_t>(ProcessorFlags::kHasLocalCoords)) != 0;

                    GrGLSLVaryingHandler* varyings = args.fVaryingHandler;
                    varyings->emitAttributes(proc);
                    args.fFragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
                    varyings->addPassThroughAttribute(
                            proc.fColorAttrib->asShaderVar(),
                            args.fOutputColor,
                            GrGLSLVaryingHandler::Interpolation::kCanBeFlat);

                    GrGLSLVarying arcCoord(useHWDerivatives ? SkSLType::kFloat2 : SkSLType::kFloat4);
                    varyings->addVarying("arccoord", &arcCoord);

                    skia_rs_ganesh_ops_draw_fill_rrect_emit_vs(
                            flags, arcCoord.vsOut(), append_to_vert, args.fVertBuilder);
                    gpArgs->fPositionVar.set(SkSLType::kFloat2, "devcoord");
                    if (hasLocalCoords) {
                        gpArgs->fLocalCoordVar.set(SkSLType::kFloat2, "localcoord");
                    }

                    skia_rs_ganesh_ops_draw_fill_rrect_emit_fs(
                            flags,
                            arcCoord.fsIn(),
                            args.fOutputCoverage,
                            append_to_frag,
                            args.fFragBuilder);
                }
            };
            return std::make_unique<Impl>();
        }

    private:
        Processor(GrAAType, ProcessorFlags flags)
                : GrGeometryProcessor(kGrFillRRectOp_Processor_ClassID), fFlags(flags) {
            this->setVertexAttributesWithImplicitOffsets(kVertexAttribs, std::size(kVertexAttribs));
            uint32_t f = static_cast<uint32_t>(fFlags);
            fInstanceAttribs.emplace_back("radii_x", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
            fInstanceAttribs.emplace_back("radii_y", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
            fInstanceAttribs.emplace_back("skew", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
            if (f & static_cast<uint32_t>(ProcessorFlags::kHasLocalCoords)) {
                fInstanceAttribs.emplace_back(
                        "translate_and_localrotate", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
                fInstanceAttribs.emplace_back(
                        "localrect", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
            } else {
                fInstanceAttribs.emplace_back(
                        "translate_and_localrotate", kFloat2_GrVertexAttribType, SkSLType::kFloat2);
            }
            fColorAttrib = &fInstanceAttribs.push_back(MakeColorAttribute(
                    "color", (f & static_cast<uint32_t>(ProcessorFlags::kWideColor)) != 0));
            this->setInstanceAttributesWithImplicitOffsets(
                    fInstanceAttribs.begin(), fInstanceAttribs.size());
        }

        inline static constexpr Attribute kVertexAttribs[] = {
                {"radii_selector", kFloat4_GrVertexAttribType, SkSLType::kFloat4},
                {"corner_and_radius_outsets", kFloat4_GrVertexAttribType, SkSLType::kFloat4},
                {"aa_bloat_and_coverage", kFloat4_GrVertexAttribType, SkSLType::kFloat4}};

        const ProcessorFlags fFlags;
        constexpr static int kMaxInstanceAttribs = 6;
        STArray<kMaxInstanceAttribs, Attribute> fInstanceAttribs;
        const Attribute* fColorAttrib;
    };

    FillRRectOpImpl(GrProcessorSet* processorSet,
                    const SkPMColor4f& paintColor,
                    SkArenaAlloc* arena,
                    const SkMatrix& viewMatrix,
                    const SkRRect& rrect,
                    const LocalCoords& localCoords,
                    ProcessorFlags processorFlags)
            : GrMeshDrawOp(ClassID())
            , fHelper(processorSet,
                      (static_cast<uint32_t>(processorFlags) &
                       static_cast<uint32_t>(ProcessorFlags::kFakeNonAA))
                              ? GrAAType::kNone
                              : GrAAType::kCoverage)
            , fProcessorFlags(static_cast<ProcessorFlags>(
                      static_cast<uint32_t>(processorFlags) &
                      ~(static_cast<uint32_t>(ProcessorFlags::kHasLocalCoords) |
                        static_cast<uint32_t>(ProcessorFlags::kWideColor) |
                        static_cast<uint32_t>(ProcessorFlags::kMSAAEnabled))))
            , fHeadInstance(arena->make<Instance>(viewMatrix, rrect, localCoords, paintColor))
            , fTailInstance(&fHeadInstance->fNext) {
        bool fakeNonAA = (static_cast<uint32_t>(processorFlags) &
                          static_cast<uint32_t>(ProcessorFlags::kFakeNonAA)) != 0;
        this->setBounds(viewMatrix.mapRect(rrect.getBounds()),
                        GrOp::HasAABloat(!fakeNonAA),
                        GrOp::IsHairline::kNo);
    }

    GrProgramInfo* programInfo() override { return fProgramInfo; }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        if (usesMSAASurface) {
            fProcessorFlags = static_cast<ProcessorFlags>(
                    static_cast<uint32_t>(fProcessorFlags) |
                    static_cast<uint32_t>(ProcessorFlags::kMSAAEnabled));
        }
        GrGeometryProcessor* gp = Processor::Make(arena, fHelper.aaType(), fProcessorFlags);
        fProgramInfo = fHelper.createProgramInfo(caps,
                                                 arena,
                                                 writeView,
                                                 usesMSAASurface,
                                                 std::move(appliedClip),
                                                 dstProxyView,
                                                 gp,
                                                 GrPrimitiveType::kTriangles,
                                                 renderPassXferBarriers,
                                                 colorLoadOp);
    }

    struct Instance {
        Instance(const SkMatrix& viewMatrix,
                 const SkRRect& rrect,
                 const LocalCoords& localCoords,
                 const SkPMColor4f& color)
                : fViewMatrix(viewMatrix)
                , fRRect(rrect)
                , fLocalCoords(localCoords)
                , fColor(color) {}
        SkMatrix fViewMatrix;
        SkRRect fRRect;
        LocalCoords fLocalCoords;
        SkPMColor4f fColor;
        Instance* fNext = nullptr;
    };

    Helper fHelper;
    ProcessorFlags fProcessorFlags;
    Instance* fHeadInstance;
    Instance** fTailInstance;
    int fInstanceCount = 1;
    sk_sp<const GrBuffer> fInstanceBuffer;
    sk_sp<const GrBuffer> fVertexBuffer;
    sk_sp<const GrBuffer> fIndexBuffer;
    int fBaseInstance = 0;
    GrProgramInfo* fProgramInfo = nullptr;
};

}  // anonymous namespace

GrOp::Owner Make(GrRecordingContext* ctx,
                 SkArenaAlloc* arena,
                 GrPaint&& paint,
                 const SkMatrix& viewMatrix,
                 const SkRRect& rrect,
                 const SkRect& localRect,
                 GrAA aa) {
    return FillRRectOpImpl::Make(ctx, arena, std::move(paint), viewMatrix, rrect, localRect, aa);
}

GrOp::Owner Make(GrRecordingContext* ctx,
                 SkArenaAlloc* arena,
                 GrPaint&& paint,
                 const SkMatrix& viewMatrix,
                 const SkRRect& rrect,
                 const SkMatrix& localMatrix,
                 GrAA aa) {
    return FillRRectOpImpl::Make(ctx, arena, std::move(paint), viewMatrix, rrect, localMatrix, aa);
}

}  // namespace skgpu::ganesh::FillRRectOp

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(FillRRectOp) {
    SkArenaAlloc arena(64 * sizeof(float));
    SkMatrix viewMatrix = GrTest::TestMatrix(random);
    GrAA aa = GrAA(random->nextBool());
    SkRect rect = GrTest::TestRect(random);
    float w = rect.width();
    float h = rect.height();
    SkRRect rrect;
    rrect.setNinePatch(rect, w / 3.0f, h / 4.0f, w / 5.0f, h / 6.0);
    return skgpu::ganesh::FillRRectOp::Make(
            context, &arena, std::move(paint), viewMatrix, rrect, rrect.rect(), aa);
}
#endif

// ============================================================================
// 4. StrokeRectOp
// ============================================================================

namespace skgpu::ganesh::StrokeRectOp {

namespace {

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gStrokeMiterIndexBufferKey);
SKGPU_DECLARE_STATIC_UNIQUE_KEY(gStrokeBevelIndexBufferKey);

class NonAAStrokeRectOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    const char* name() const override { return "NonAAStrokeRectOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRect& rect,
                            const SkStrokeRec& stroke,
                            GrAAType aaType) {
        bool isMiter = false;
        if (!skia_rs_ganesh_ops_draw_stroke_rect_allowed(
                    context->priv().caps()->avoidLineDraws(),
                    stroke.isHairlineStyle(),
                    stroke.getWidth(),
                    static_cast<int32_t>(stroke.getJoin()),
                    stroke.getMiter(),
                    false,
                    &isMiter)) {
            return nullptr;
        }
        Helper::InputFlags inputFlags = Helper::InputFlags::kNone;
        if (stroke.getStyle() == SkStrokeRec::kHairline_Style && aaType != GrAAType::kMSAA) {
            inputFlags |= Helper::InputFlags::kSnapVerticesToPixelCenters;
        }
        return Helper::FactoryHelper<NonAAStrokeRectOp>(
                context, std::move(paint), inputFlags, viewMatrix, rect, stroke, aaType);
    }

    NonAAStrokeRectOp(GrProcessorSet* processorSet,
                      const SkPMColor4f& color,
                      Helper::InputFlags inputFlags,
                      const SkMatrix& viewMatrix,
                      const SkRect& rect,
                      const SkStrokeRec& stroke,
                      GrAAType aaType)
            : INHERITED(ClassID()), fHelper(processorSet, aaType, inputFlags) {
        fColor = color;
        fViewMatrix = viewMatrix;
        fRect = rect;
        fRect.sort();
        fStrokeWidth = stroke.getWidth();

        float rad = fStrokeWidth / 2.f;
        SkRect bounds = rect;
        bounds.outset(rad, rad);

        if (inputFlags & Helper::InputFlags::kSnapVerticesToPixelCenters) {
            viewMatrix.mapRect(&bounds);
            bounds.setLTRB(SkScalarFloorToScalar(bounds.fLeft),
                           SkScalarFloorToScalar(bounds.fTop),
                           SkScalarFloorToScalar(bounds.fRight),
                           SkScalarFloorToScalar(bounds.fBottom));
            bounds.offset(0.5f, 0.5f);
            this->setBounds(bounds, HasAABloat::kNo, IsHairline::kNo);
        } else {
            HasAABloat aaBloat = (aaType == GrAAType::kNone) ? HasAABloat::kNo : HasAABloat::kYes;
            this->setTransformedBounds(
                    bounds, fViewMatrix, aaBloat, fStrokeWidth ? IsHairline::kNo : IsHairline::kYes);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(
                caps, clip, clampType, GrProcessorAnalysisCoverage::kNone, &fColor, nullptr);
    }

private:
    GrProgramInfo* programInfo() override { return fProgramInfo; }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& clip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        using namespace GrDefaultGeoProcFactory;
        Color color(fColor);
        LocalCoords::Type localCoordsType =
                fHelper.usesLocalCoords() ? LocalCoords::kUsePosition_Type : LocalCoords::kUnused_Type;
        GrGeometryProcessor* gp = GrDefaultGeoProcFactory::Make(
                arena, color, Coverage::kSolid_Type, localCoordsType, fViewMatrix);
        GrPrimitiveType primType =
                (fStrokeWidth > 0) ? GrPrimitiveType::kTriangleStrip : GrPrimitiveType::kLineStrip;
        fProgramInfo = fHelper.createProgramInfo(caps,
                                                 arena,
                                                 writeView,
                                                 usesMSAASurface,
                                                 std::move(clip),
                                                 dstProxyView,
                                                 gp,
                                                 primType,
                                                 renderPassXferBarriers,
                                                 colorLoadOp);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }
        size_t kVertexStride = fProgramInfo->geomProc().vertexStride();
        int vertexCount = (fStrokeWidth > 0) ? 10 : 5;
        sk_sp<const GrBuffer> vertexBuffer;
        int firstVertex;
        void* verts =
                target->makeVertexSpace(kVertexStride, vertexCount, &vertexBuffer, &firstVertex);
        if (!verts) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }
        SkPoint* vertex = reinterpret_cast<SkPoint*>(verts);
        if (fStrokeWidth > 0) {
            float r4[4], pts20[20];
            rect_to_4(fRect, r4);
            skia_rs_ganesh_ops_draw_init_nonaa_stroke_rect_strip(r4, fStrokeWidth, pts20);
            for (int i = 0; i < 10; ++i) {
                vertex[i].set(pts20[2 * i], pts20[2 * i + 1]);
            }
        } else {
            vertex[0].set(fRect.fLeft, fRect.fTop);
            vertex[1].set(fRect.fRight, fRect.fTop);
            vertex[2].set(fRect.fRight, fRect.fBottom);
            vertex[3].set(fRect.fLeft, fRect.fBottom);
            vertex[4].set(fRect.fLeft, fRect.fTop);
        }
        fMesh = target->allocMesh();
        fMesh->set(std::move(vertexBuffer), vertexCount, firstVertex);
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (!fMesh) {
            return true;
        }
        if (!fProgramInfo) {
            return false;
        }
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        return flushState->drawMesh(*fMesh);
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        return SkStringPrintf("Color: 0x%08x, Rect [L: %.2f, T: %.2f, R: %.2f, B: %.2f], "
                              "StrokeWidth: %.2f\n%s",
                              fColor.toBytes_RGBA(),
                              fRect.fLeft, fRect.fTop, fRect.fRight, fRect.fBottom,
                              fStrokeWidth,
                              fHelper.dumpInfo().c_str());
    }
#endif

    Helper fHelper;
    SkPMColor4f fColor;
    SkMatrix fViewMatrix;
    SkRect fRect;
    SkScalar fStrokeWidth;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

class AAStrokeRectOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    struct RectInfo {
        SkPMColor4f fColor;
        SkRect fDevOutside;
        SkRect fDevOutsideAssist;
        SkRect fDevInside;
        SkVector fDevHalfStrokeSize;
        bool fDegenerate;
    };

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRect& devOutside,
                            const SkRect& devInside,
                            const SkVector& devHalfStrokeSize) {
        if (!viewMatrix.rectStaysRect()) {
            return nullptr;
        }
        if (!skia_rs_ganesh_ops_draw_stroke_dev_half_size_supported(
                    devHalfStrokeSize.fX, devHalfStrokeSize.fY)) {
            return nullptr;
        }
        return Helper::FactoryHelper<AAStrokeRectOp>(
                context, std::move(paint), viewMatrix, devOutside, devInside, devHalfStrokeSize);
    }

    AAStrokeRectOp(GrProcessorSet* processorSet,
                   const SkPMColor4f& color,
                   const SkMatrix& viewMatrix,
                   const SkRect& devOutside,
                   const SkRect& devInside,
                   const SkVector& devHalfStrokeSize)
            : INHERITED(ClassID())
            , fHelper(processorSet, GrAAType::kCoverage)
            , fViewMatrix(viewMatrix) {
        fRects.emplace_back(
                RectInfo{color, devOutside, devOutside, devInside, devHalfStrokeSize, false});
        this->setBounds(devOutside, HasAABloat::kYes, IsHairline::kNo);
        fMiterStroke = true;
    }

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRect& rect,
                            const SkStrokeRec& stroke) {
        if (!viewMatrix.rectStaysRect()) {
            return nullptr;
        }
        bool isMiter = false;
        if (!skia_rs_ganesh_ops_draw_stroke_rect_allowed(
                    context->priv().caps()->avoidLineDraws(),
                    stroke.isHairlineStyle(),
                    stroke.getWidth(),
                    static_cast<int32_t>(stroke.getJoin()),
                    stroke.getMiter(),
                    true,
                    &isMiter)) {
            return nullptr;
        }
        float vm[9], r4[4];
        matrix_to_9(viewMatrix, vm);
        rect_to_4(rect, r4);
        FfiAAStrokeRects out;
        if (!skia_rs_ganesh_ops_draw_compute_aa_stroke_rects(
                    context->priv().caps()->maxRenderTargetSize(),
                    vm,
                    r4,
                    stroke.getWidth(),
                    isMiter,
                    &out)) {
            return nullptr;
        }
        if (!skia_rs_ganesh_ops_draw_stroke_dev_half_size_supported(
                    out.dev_half_stroke_x, out.dev_half_stroke_y)) {
            return nullptr;
        }
        RectInfo info{
                {},
                rect_from_4(out.dev_outside),
                rect_from_4(out.dev_outside_assist),
                rect_from_4(out.dev_inside),
                {out.dev_half_stroke_x, out.dev_half_stroke_y},
                out.is_degenerate,
        };
        return Helper::FactoryHelper<AAStrokeRectOp>(
                context, std::move(paint), viewMatrix, info, isMiter);
    }

    AAStrokeRectOp(GrProcessorSet* processorSet,
                   const SkPMColor4f& color,
                   const SkMatrix& viewMatrix,
                   const RectInfo& infoExceptColor,
                   bool isMiter)
            : INHERITED(ClassID())
            , fHelper(processorSet, GrAAType::kCoverage)
            , fViewMatrix(viewMatrix) {
        fMiterStroke = isMiter;
        RectInfo& info = fRects.push_back(infoExceptColor);
        info.fColor = color;
        if (isMiter) {
            this->setBounds(info.fDevOutside, HasAABloat::kYes, IsHairline::kNo);
        } else {
            SkRect bounds = info.fDevOutside;
            bounds.joinPossiblyEmptyRect(info.fDevOutsideAssist);
            this->setBounds(bounds, HasAABloat::kYes, IsHairline::kNo);
        }
    }

    const char* name() const override { return "AAStrokeRect"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(
                caps, clip, clampType, GrProcessorAnalysisCoverage::kSingleChannel,
                &fRects.back().fColor, &fWideColor);
    }

private:
    GrProgramInfo* programInfo() override { return fProgramInfo; }

    bool compatibleWithCoverageAsAlpha(bool usesMSAASurface) const {
        return !usesMSAASurface && fHelper.compatibleWithCoverageAsAlpha();
    }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        using namespace GrDefaultGeoProcFactory;
        bool tweak = this->compatibleWithCoverageAsAlpha(usesMSAASurface);
        Coverage::Type coverageType = usesMSAASurface
                                              ? Coverage::kAttributeUnclamped_Type
                                              : (!tweak ? Coverage::kAttribute_Type
                                                        : Coverage::kSolid_Type);
        LocalCoords::Type localCoordsType =
                fHelper.usesLocalCoords() ? LocalCoords::kUsePosition_Type
                                          : LocalCoords::kUnused_Type;
        Color::Type colorType = fWideColor ? Color::kPremulWideColorAttribute_Type
                                           : Color::kPremulGrColorAttribute_Type;
        GrGeometryProcessor* gp = MakeForDeviceSpace(
                arena, colorType, coverageType, localCoordsType, fViewMatrix);
        if (!gp) {
            return;
        }
        fProgramInfo = fHelper.createProgramInfo(caps,
                                                 arena,
                                                 writeView,
                                                 usesMSAASurface,
                                                 std::move(appliedClip),
                                                 dstProxyView,
                                                 gp,
                                                 GrPrimitiveType::kTriangles,
                                                 renderPassXferBarriers,
                                                 colorLoadOp);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }
        size_t idxLen = 0;
        const uint16_t* idxData =
                skia_rs_ganesh_ops_draw_stroke_rect_indices(fMiterStroke, &idxLen);
        int verticesPerInstance = fMiterStroke ? 16 : 24;
        int maxQuads = 256;
        sk_sp<const GrGpuBuffer> indexBuffer;
        if (fMiterStroke) {
            SKGPU_DEFINE_STATIC_UNIQUE_KEY(gStrokeMiterIndexBufferKey);
            indexBuffer = target->resourceProvider()->findOrCreatePatternedIndexBuffer(
                    idxData, static_cast<int>(idxLen), maxQuads, verticesPerInstance,
                    gStrokeMiterIndexBufferKey);
        } else {
            SKGPU_DEFINE_STATIC_UNIQUE_KEY(gStrokeBevelIndexBufferKey);
            indexBuffer = target->resourceProvider()->findOrCreatePatternedIndexBuffer(
                    idxData, static_cast<int>(idxLen), maxQuads, verticesPerInstance,
                    gStrokeBevelIndexBufferKey);
        }
        if (!indexBuffer) {
            SKIA_LOG_E("Could not allocate indices");
            return false;
        }
        PatternHelper helper(target,
                             GrPrimitiveType::kTriangles,
                             fProgramInfo->geomProc().vertexStride(),
                             std::move(indexBuffer),
                             verticesPerInstance,
                             static_cast<int>(idxLen),
                             fRects.size(),
                             maxQuads);
        VertexWriter vertices{helper.vertices()};
        if (!vertices) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }
        bool usesMSAA = target->usesMSAASurface();
        bool tweak = this->compatibleWithCoverageAsAlpha(usesMSAA);
        uint8_t buf[24 * 32];
        for (const RectInfo& info : fRects) {
            float col[4] = {info.fColor.fR, info.fColor.fG, info.fColor.fB, info.fColor.fA};
            float o4[4], oa4[4], i4[4];
            rect_to_4(info.fDevOutside, o4);
            rect_to_4(info.fDevOutsideAssist, oa4);
            rect_to_4(info.fDevInside, i4);
            size_t n = skia_rs_ganesh_ops_draw_generate_aa_stroke_rect_geometry(
                    col,
                    fWideColor,
                    o4,
                    oa4,
                    i4,
                    fMiterStroke,
                    info.fDegenerate,
                    info.fDevHalfStrokeSize.fX,
                    info.fDevHalfStrokeSize.fY,
                    usesMSAA,
                    tweak,
                    buf);
            vertices << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(buf), n);
        }
        fMesh = helper.mesh();
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (!fMesh) {
            return true;
        }
        if (!fProgramInfo) {
            return false;
        }
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        return flushState->drawMesh(*fMesh);
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        AAStrokeRectOp* that = t->cast<AAStrokeRectOp>();
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds())) {
            return CombineResult::kCannotCombine;
        }
        if (fMiterStroke != that->fMiterStroke) {
            return CombineResult::kCannotCombine;
        }
        if (fHelper.usesLocalCoords() &&
            !SkMatrixPriv::CheapEqual(fViewMatrix, that->fViewMatrix)) {
            return CombineResult::kCannotCombine;
        }
        fRects.push_back_n(that->fRects.size(), that->fRects.begin());
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (const auto& info : fRects) {
            string.appendf(
                    "Color: 0x%08x, ORect [L: %.2f, T: %.2f, R: %.2f, B: %.2f], "
                    "AssistORect [L: %.2f, T: %.2f, R: %.2f, B: %.2f], "
                    "IRect [L: %.2f, T: %.2f, R: %.2f, B: %.2f], Degen: %d",
                    info.fColor.toBytes_RGBA(),
                    info.fDevOutside.fLeft, info.fDevOutside.fTop,
                    info.fDevOutside.fRight, info.fDevOutside.fBottom,
                    info.fDevOutsideAssist.fLeft, info.fDevOutsideAssist.fTop,
                    info.fDevOutsideAssist.fRight, info.fDevOutsideAssist.fBottom,
                    info.fDevInside.fLeft, info.fDevInside.fTop,
                    info.fDevInside.fRight, info.fDevInside.fBottom,
                    info.fDegenerate);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    Helper fHelper;
    STArray<1, RectInfo, true> fRects;
    SkMatrix fViewMatrix;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;
    bool fMiterStroke;
    bool fWideColor;

    using INHERITED = GrMeshDrawOp;
};

}  // anonymous namespace

GrOp::Owner Make(GrRecordingContext* context,
                 GrPaint&& paint,
                 GrAAType aaType,
                 const SkMatrix& viewMatrix,
                 const SkRect& rect,
                 const SkStrokeRec& stroke) {
    SkASSERT(!context->priv().caps()->reducedShaderMode());
    if (aaType == GrAAType::kCoverage) {
        return AAStrokeRectOp::Make(context, std::move(paint), viewMatrix, rect, stroke);
    } else {
        return NonAAStrokeRectOp::Make(context, std::move(paint), viewMatrix, rect, stroke, aaType);
    }
}

GrOp::Owner MakeNested(GrRecordingContext* context,
                       GrPaint&& paint,
                       const SkMatrix& viewMatrix,
                       const SkRect rects[2]) {
    float vm[9], o4[4], i4[4], devOut4[4], devIn4[4], halfStroke2[2];
    matrix_to_9(viewMatrix, vm);
    rect_to_4(rects[0], o4);
    rect_to_4(rects[1], i4);
    int32_t kind = skia_rs_ganesh_ops_draw_stroke_rect_classify_nested(
            context->priv().caps()->maxRenderTargetSize(),
            vm,
            o4,
            i4,
            devOut4,
            devIn4,
            halfStroke2);
    if (kind == 0) {
        return nullptr;
    }
    if (kind == 1) {
        DrawQuad quad{
                GrQuad::MakeFromRect(rects[0], viewMatrix), GrQuad(rects[0]), GrQuadAAFlags::kAll};
        return ganesh::FillRectOp::Make(context, std::move(paint), GrAAType::kCoverage, &quad);
    }
    return AAStrokeRectOp::Make(context,
                                std::move(paint),
                                viewMatrix,
                                rect_from_4(devOut4),
                                rect_from_4(devIn4),
                                SkVector{halfStroke2[0], halfStroke2[1]});
}

}  // namespace skgpu::ganesh::StrokeRectOp

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(NonAAStrokeRectOp) {
    SkMatrix viewMatrix = GrTest::TestMatrix(random);
    SkRect rect = GrTest::TestRect(random);
    SkScalar strokeWidth = random->nextBool() ? 0.0f : 2.0f;
    SkPaint strokePaint;
    strokePaint.setStrokeWidth(strokeWidth);
    strokePaint.setStyle(SkPaint::kStroke_Style);
    strokePaint.setStrokeJoin(SkPaint::kMiter_Join);
    SkStrokeRec strokeRec(strokePaint);
    GrAAType aaType = GrAAType::kNone;
    if (numSamples > 1) {
        aaType = random->nextBool() ? GrAAType::kMSAA : GrAAType::kNone;
    }
    return skgpu::ganesh::StrokeRectOp::NonAAStrokeRectOp::Make(
            context, std::move(paint), viewMatrix, rect, strokeRec, aaType);
}

GR_DRAW_OP_TEST_DEFINE(AAStrokeRectOp) {
    bool miterStroke = random->nextBool();
    SkRect rect = random->nextBool() ? SkRect::MakeXYWH(10, 10, 50, 40)
                                     : SkRect::MakeXYWH(6, 7, 0, 0);
    SkScalar minDim = std::min(rect.width(), rect.height());
    SkScalar strokeWidth = random->nextUScalar1() * minDim;
    SkStrokeRec rec(SkStrokeRec::kFill_InitStyle);
    rec.setStrokeStyle(strokeWidth);
    rec.setStrokeParams(
            SkPaint::kButt_Cap, miterStroke ? SkPaint::kMiter_Join : SkPaint::kBevel_Join, 1.f);
    SkMatrix matrix = GrTest::TestMatrixRectStaysRect(random);
    return skgpu::ganesh::StrokeRectOp::AAStrokeRectOp::Make(
            context, std::move(paint), matrix, rect, rec);
}
#endif

// ============================================================================
// 5. RegionOp
// ============================================================================

namespace skgpu::ganesh::RegionOp {

namespace {

class RegionOpImpl final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelperWithStencil;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRegion& region,
                            GrAAType aaType,
                            const GrUserStencilSettings* stencilSettings = nullptr) {
        return Helper::FactoryHelper<RegionOpImpl>(
                context, std::move(paint), viewMatrix, region, aaType, stencilSettings);
    }

    RegionOpImpl(GrProcessorSet* processorSet,
                 const SkPMColor4f& color,
                 const SkMatrix& viewMatrix,
                 const SkRegion& region,
                 GrAAType aaType,
                 const GrUserStencilSettings* stencilSettings)
            : INHERITED(ClassID())
            , fHelper(processorSet, aaType, stencilSettings)
            , fViewMatrix(viewMatrix) {
        RegionInfo& info = fRegions.push_back();
        info.fColor = color;
        info.fRegion = region;
        this->setTransformedBounds(
                SkRect::Make(region.getBounds()), viewMatrix, HasAABloat::kNo, IsHairline::kNo);
    }

    const char* name() const override { return "GrRegionOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(caps,
                                          clip,
                                          clampType,
                                          GrProcessorAnalysisCoverage::kNone,
                                          &fRegions[0].fColor,
                                          &fWideColor);
    }

private:
    GrProgramInfo* programInfo() override { return fProgramInfo; }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        using namespace GrDefaultGeoProcFactory;
        Color::Type colorType = fWideColor ? Color::kPremulWideColorAttribute_Type
                                           : Color::kPremulGrColorAttribute_Type;
        GrGeometryProcessor* gp = GrDefaultGeoProcFactory::Make(
                arena, colorType, Coverage::kSolid_Type, LocalCoords::kUsePosition_Type, fViewMatrix);
        if (!gp) {
            return;
        }
        fProgramInfo = fHelper.createProgramInfoWithStencil(caps,
                                                            arena,
                                                            writeView,
                                                            usesMSAASurface,
                                                            std::move(appliedClip),
                                                            dstProxyView,
                                                            gp,
                                                            GrPrimitiveType::kTriangles,
                                                            renderPassXferBarriers,
                                                            colorLoadOp);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }
        int numRects = 0;
        SkSafeMath safeMath;
        for (const auto& r : fRegions) {
            numRects = safeMath.addInt(numRects, r.fRegion.computeRegionComplexity());
        }
        if (!safeMath) {
            return false;
        }
        if (!numRects) {
            return true;
        }
        QuadHelper helper(target, fProgramInfo->geomProc().vertexStride(), numRects);
        VertexWriter vertices{helper.vertices()};
        if (!vertices) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }
        uint8_t buf[4 * 24];
        for (const auto& r : fRegions) {
            float col[4] = {r.fColor.fR, r.fColor.fG, r.fColor.fB, r.fColor.fA};
            SkRegion::Iterator iter(r.fRegion);
            while (!iter.done()) {
                const SkIRect& ir = iter.rect();
                int32_t ir4[4] = {ir.fLeft, ir.fTop, ir.fRight, ir.fBottom};
                size_t n = skia_rs_ganesh_ops_draw_region_write_rect(ir4, col, fWideColor, buf);
                vertices << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(buf), n);
                iter.next();
            }
        }
        fMesh = helper.mesh();
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (!fMesh) {
            return true;
        }
        if (!fProgramInfo) {
            return false;
        }
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        return flushState->drawMesh(*fMesh);
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        auto that = t->cast<RegionOpImpl>();
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds())) {
            return CombineResult::kCannotCombine;
        }
        if (fViewMatrix != that->fViewMatrix) {
            return CombineResult::kCannotCombine;
        }
        fRegions.push_back_n(that->fRegions.size(), that->fRegions.begin());
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString str = SkStringPrintf("# combined: %d\n", fRegions.size());
        for (int i = 0; i < fRegions.size(); ++i) {
            const RegionInfo& info = fRegions[i];
            str.appendf("%d: Color: 0x%08x, Region with %d rects\n",
                        i, info.fColor.toBytes_RGBA(), info.fRegion.computeRegionComplexity());
        }
        str += fHelper.dumpInfo();
        return str;
    }
#endif

    struct RegionInfo {
        SkPMColor4f fColor;
        SkRegion fRegion;
    };

    Helper fHelper;
    SkMatrix fViewMatrix;
    STArray<1, RegionInfo, true> fRegions;
    bool fWideColor;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

}  // anonymous namespace

GrOp::Owner Make(GrRecordingContext* context,
                 GrPaint&& paint,
                 const SkMatrix& viewMatrix,
                 const SkRegion& region,
                 GrAAType aaType,
                 const GrUserStencilSettings* stencilSettings) {
    if (aaType != GrAAType::kNone && aaType != GrAAType::kMSAA) {
        return nullptr;
    }
    return RegionOpImpl::Make(context, std::move(paint), viewMatrix, region, aaType, stencilSettings);
}

}  // namespace skgpu::ganesh::RegionOp

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(RegionOp) {
    SkRegion region;
    int n = random->nextULessThan(200);
    for (int i = 0; i < n; ++i) {
        SkIPoint center;
        center.fX = random->nextULessThan(1000);
        center.fY = random->nextULessThan(1000);
        int w = random->nextRangeU(10, 1000);
        int h = random->nextRangeU(10, 1000);
        SkIRect rect = {center.fX - w / 2, center.fY - h / 2, center.fX + w / 2, center.fY + h / 2};
        SkRegion::Op op = (i == 0) ? SkRegion::kReplace_Op
                                   : (SkRegion::Op)random->nextULessThan(SkRegion::kLastOp);
        region.op(rect, op);
    }
    SkMatrix viewMatrix = GrTest::TestMatrix(random);
    GrAAType aaType = (numSamples > 1 && random->nextBool()) ? GrAAType::kMSAA : GrAAType::kNone;
    return skgpu::ganesh::RegionOp::RegionOpImpl::Make(
            context, std::move(paint), viewMatrix, region, aaType,
            GrGetRandomStencil(random, context));
}
#endif

// ============================================================================
// 6. LatticeOp
// ============================================================================

namespace skgpu::ganesh::LatticeOp {

namespace {

class LatticeGP : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     const GrSurfaceProxyView& view,
                                     sk_sp<GrColorSpaceXform> csxf,
                                     GrSamplerState::Filter filter,
                                     bool wideColor) {
        return arena->make([&](void* ptr) {
            return new (ptr) LatticeGP(view, std::move(csxf), filter, wideColor);
        });
    }

    const char* name() const override { return "LatticeGP"; }

    void addToKey(const GrShaderCaps&, KeyBuilder* b) const override {
        b->add32(GrColorSpaceXform::XformKey(fColorSpaceXform.get()));
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        class Impl : public ProgramImpl {
        public:
            void setData(const GrGLSLProgramDataManager& pdman,
                         const GrShaderCaps&,
                         const GrGeometryProcessor& geomProc) override {
                fColorSpaceXformHelper.setData(
                        pdman, geomProc.cast<LatticeGP>().fColorSpaceXform.get());
            }

        private:
            void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
                using Interpolation = GrGLSLVaryingHandler::Interpolation;
                const auto& latticeGP = args.fGeomProc.cast<LatticeGP>();
                fColorSpaceXformHelper.emitCode(
                        args.fUniformHandler, latticeGP.fColorSpaceXform.get());
                args.fVaryingHandler->emitAttributes(latticeGP);
                WriteOutputPosition(args.fVertBuilder, gpArgs, latticeGP.fInPosition.name());
                gpArgs->fLocalCoordVar = latticeGP.fInTextureCoords.asShaderVar();

                args.fFragBuilder->codeAppend("float2 textureCoords;");
                args.fVaryingHandler->addPassThroughAttribute(
                        latticeGP.fInTextureCoords.asShaderVar(), "textureCoords");
                args.fFragBuilder->codeAppend("float4 textureDomain;");
                args.fVaryingHandler->addPassThroughAttribute(
                        latticeGP.fInTextureDomain.asShaderVar(),
                        "textureDomain",
                        Interpolation::kCanBeFlat);
                args.fFragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
                args.fVaryingHandler->addPassThroughAttribute(
                        latticeGP.fInColor.asShaderVar(),
                        args.fOutputColor,
                        Interpolation::kCanBeFlat);
                args.fFragBuilder->codeAppendf("%s = ", args.fOutputColor);
                args.fFragBuilder->appendTextureLookupAndBlend(
                        args.fOutputColor,
                        SkBlendMode::kModulate,
                        args.fTexSamplers[0],
                        "clamp(textureCoords, textureDomain.xy, textureDomain.zw)",
                        &fColorSpaceXformHelper);
                args.fFragBuilder->codeAppend(";");
                args.fFragBuilder->codeAppendf("const half4 %s = half4(1);", args.fOutputCoverage);
            }

            GrGLSLColorSpaceXformHelper fColorSpaceXformHelper;
        };
        return std::make_unique<Impl>();
    }

private:
    LatticeGP(const GrSurfaceProxyView& view,
              sk_sp<GrColorSpaceXform> csxf,
              GrSamplerState::Filter filter,
              bool wideColor)
            : INHERITED(kLatticeGP_ClassID), fColorSpaceXform(std::move(csxf)) {
        fSampler.reset(GrSamplerState(GrSamplerState::WrapMode::kClamp, filter),
                       view.proxy()->backendFormat(),
                       view.swizzle());
        this->setTextureSamplerCnt(1);
        fInPosition = {"position", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInTextureCoords = {"textureCoords", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInTextureDomain = {"textureDomain", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        fInColor = MakeColorAttribute("color", wideColor);
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 4);
    }

    const TextureSampler& onTextureSampler(int) const override { return fSampler; }

    Attribute fInPosition;
    Attribute fInTextureCoords;
    Attribute fInTextureDomain;
    Attribute fInColor;
    sk_sp<GrColorSpaceXform> fColorSpaceXform;
    TextureSampler fSampler;

    using INHERITED = GrGeometryProcessor;
};

class NonAALatticeOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            GrSurfaceProxyView view,
                            SkAlphaType alphaType,
                            sk_sp<GrColorSpaceXform> colorSpaceXForm,
                            GrSamplerState::Filter filter,
                            std::unique_ptr<SkLatticeIter> iter,
                            const SkRect& dst) {
        return Helper::FactoryHelper<NonAALatticeOp>(context,
                                                     std::move(paint),
                                                     viewMatrix,
                                                     std::move(view),
                                                     alphaType,
                                                     std::move(colorSpaceXForm),
                                                     filter,
                                                     std::move(iter),
                                                     dst);
    }

    NonAALatticeOp(GrProcessorSet* processorSet,
                   const SkPMColor4f& color,
                   const SkMatrix& viewMatrix,
                   GrSurfaceProxyView view,
                   SkAlphaType alphaType,
                   sk_sp<GrColorSpaceXform> colorSpaceXform,
                   GrSamplerState::Filter filter,
                   std::unique_ptr<SkLatticeIter> iter,
                   const SkRect& dst)
            : INHERITED(ClassID())
            , fHelper(processorSet, GrAAType::kNone)
            , fView(std::move(view))
            , fAlphaType(alphaType)
            , fColorSpaceXform(std::move(colorSpaceXform))
            , fFilter(filter) {
        Patch& patch = fPatches.push_back();
        patch.fViewMatrix = viewMatrix;
        patch.fColor = color;
        patch.fIter = std::move(iter);
        patch.fDst = dst;
        this->setTransformedBounds(patch.fDst, viewMatrix, HasAABloat::kNo, IsHairline::kNo);
    }

    const char* name() const override { return "NonAALatticeOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        func(fView.proxy(), skgpu::Mipmapped::kNo);
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        auto opaque = fPatches[0].fColor.isOpaque() && fAlphaType == kOpaque_SkAlphaType
                              ? GrProcessorAnalysisColor::Opaque::kYes
                              : GrProcessorAnalysisColor::Opaque::kNo;
        auto analysisColor = GrProcessorAnalysisColor(opaque);
        auto result = fHelper.finalizeProcessors(
                caps, clip, clampType, GrProcessorAnalysisCoverage::kNone, &analysisColor);
        analysisColor.isConstant(&fPatches[0].fColor);
        fWideColor = !fPatches[0].fColor.fitsInBytes();
        return result;
    }

private:
    GrProgramInfo* programInfo() override { return fProgramInfo; }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        auto gp = LatticeGP::Make(arena, fView, fColorSpaceXform, fFilter, fWideColor);
        if (!gp) {
            return;
        }
        fProgramInfo = GrSimpleMeshDrawOpHelper::CreateProgramInfo(caps,
                                                                   arena,
                                                                   writeView,
                                                                   usesMSAASurface,
                                                                   std::move(appliedClip),
                                                                   dstProxyView,
                                                                   gp,
                                                                   fHelper.detachProcessorSet(),
                                                                   GrPrimitiveType::kTriangles,
                                                                   renderPassXferBarriers,
                                                                   colorLoadOp,
                                                                   fHelper.pipelineFlags(),
                                                                   &GrUserStencilSettings::kUnused);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }
        int numRects = 0;
        SkSafeMath safeMath;
        for (const auto& patch : fPatches) {
            numRects = safeMath.addInt(numRects, patch.fIter->numRectsToDraw());
        }
        if (!safeMath) {
            return false;
        }
        if (!numRects) {
            return true;
        }
        QuadHelper helper(target, fProgramInfo->geomProc().vertexStride(), numRects);
        VertexWriter vertices{helper.vertices()};
        if (!vertices) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }
        int pw = fView.proxy()->width();
        int ph = fView.proxy()->height();
        bool bottomLeft = (fView.origin() == kBottomLeft_GrSurfaceOrigin);
        uint8_t buf[4 * 48];

        for (const Patch& patch : fPatches) {
            bool isScaleTranslate = patch.fViewMatrix.isScaleTranslate();
            if (isScaleTranslate) {
                patch.fIter->mapDstScaleTranslate(patch.fViewMatrix);
            }
            float vm[9];
            matrix_to_9(patch.fViewMatrix, vm);
            float col[4] = {patch.fColor.fR, patch.fColor.fG, patch.fColor.fB, patch.fColor.fA};
            SkIRect srcR;
            SkRect dstR;
            while (patch.fIter->next(&srcR, &dstR)) {
                int32_t s4[4] = {srcR.fLeft, srcR.fTop, srcR.fRight, srcR.fBottom};
                float d4[4];
                rect_to_4(dstR, d4);
                size_t n = skia_rs_ganesh_ops_draw_lattice_write_cell(
                        s4, d4, pw, ph, bottomLeft, isScaleTranslate, vm, col, fWideColor, buf);
                vertices << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(buf), n);
            }
        }
        fMesh = helper.mesh();
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (!fMesh) {
            return true;
        }
        if (!fProgramInfo) {
            return false;
        }
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(
                fProgramInfo->geomProc(), *fView.proxy(), fProgramInfo->pipeline());
        return flushState->drawMesh(*fMesh);
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        NonAALatticeOp* that = t->cast<NonAALatticeOp>();
        if (fView != that->fView || fFilter != that->fFilter ||
            !GrColorSpaceXform::Equals(fColorSpaceXform.get(), that->fColorSpaceXform.get()) ||
            !fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds())) {
            return CombineResult::kCannotCombine;
        }
        fPatches.move_back_n(that->fPatches.size(), that->fPatches.begin());
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString str;
        for (int i = 0; i < fPatches.size(); ++i) {
            str.appendf("%d: Color: 0x%08x Dst [L: %.2f, T: %.2f, R: %.2f, B: %.2f]\n",
                        i,
                        fPatches[i].fColor.toBytes_RGBA(),
                        fPatches[i].fDst.fLeft,
                        fPatches[i].fDst.fTop,
                        fPatches[i].fDst.fRight,
                        fPatches[i].fDst.fBottom);
        }
        str += fHelper.dumpInfo();
        return str;
    }
#endif

    struct Patch {
        SkMatrix fViewMatrix;
        std::unique_ptr<SkLatticeIter> fIter;
        SkRect fDst;
        SkPMColor4f fColor;
    };

    Helper fHelper;
    STArray<1, Patch, true> fPatches;
    GrSurfaceProxyView fView;
    SkAlphaType fAlphaType;
    sk_sp<GrColorSpaceXform> fColorSpaceXform;
    GrSamplerState::Filter fFilter;
    bool fWideColor;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

}  // anonymous namespace

GrOp::Owner MakeNonAA(GrRecordingContext* context,
                      GrPaint&& paint,
                      const SkMatrix& viewMatrix,
                      GrSurfaceProxyView view,
                      SkAlphaType alphaType,
                      sk_sp<GrColorSpaceXform> colorSpaceXform,
                      GrSamplerState::Filter filter,
                      std::unique_ptr<SkLatticeIter> iter,
                      const SkRect& dst) {
    return NonAALatticeOp::Make(context,
                                std::move(paint),
                                viewMatrix,
                                std::move(view),
                                alphaType,
                                std::move(colorSpaceXform),
                                filter,
                                std::move(iter),
                                dst);
}

}  // namespace skgpu::ganesh::LatticeOp

#if defined(GPU_TEST_UTILS)
static void init_random_divs(int divs[], int count, int subsetStart, int subsetStop,
                             SkRandom* random) {
    divs[0] = 0;
    for (int i = 1; i < count; ++i) {
        divs[i] = 1;
    }
    int subsetLength = subsetStop - subsetStart;
    for (int i = 0; i < subsetLength - count; ++i) {
        int entry = random->nextULessThan(count + 1);
        if (entry < count) {
            divs[entry]++;
        }
    }
    int offset = subsetStart;
    for (int i = 0; i < count; ++i) {
        divs[i] += offset;
        offset = divs[i];
    }
}

GR_DRAW_OP_TEST_DEFINE(NonAALatticeOp) {
    SkCanvas::Lattice lattice;
    std::unique_ptr<int[]> xdivs;
    std::unique_ptr<int[]> ydivs;
    std::unique_ptr<SkCanvas::Lattice::RectType[]> flags;
    std::unique_ptr<SkColor[]> colors;
    SkIRect subset;
    SkISize dims;
    dims.fWidth = random->nextRangeU(1, 1000);
    dims.fHeight = random->nextRangeU(1, 1000);
    GrSurfaceOrigin origin =
            random->nextBool() ? kTopLeft_GrSurfaceOrigin : kBottomLeft_GrSurfaceOrigin;
    const GrBackendFormat format = context->priv().caps()->getDefaultBackendFormat(
            GrColorType::kRGBA_8888, GrRenderable::kNo);
    auto proxy = context->priv().proxyProvider()->createProxy(format,
                                                              dims,
                                                              GrRenderable::kNo,
                                                              1,
                                                              skgpu::Mipmapped::kNo,
                                                              SkBackingFit::kExact,
                                                              skgpu::Budgeted::kYes,
                                                              GrProtected::kNo,
                                                              "LatticeOp");
    do {
        if (random->nextBool()) {
            subset.fLeft = random->nextULessThan(dims.fWidth);
            subset.fRight = random->nextRangeU(subset.fLeft + 1, dims.fWidth);
            subset.fTop = random->nextULessThan(dims.fHeight);
            subset.fBottom = random->nextRangeU(subset.fTop + 1, dims.fHeight);
        } else {
            subset.setXYWH(0, 0, dims.fWidth, dims.fHeight);
        }
        lattice.fBounds = &subset;
        lattice.fXCount = random->nextRangeU(1, subset.width());
        lattice.fYCount = random->nextRangeU(1, subset.height());
        xdivs.reset(new int[lattice.fXCount]);
        ydivs.reset(new int[lattice.fYCount]);
        init_random_divs(xdivs.get(), lattice.fXCount, subset.fLeft, subset.fRight, random);
        init_random_divs(ydivs.get(), lattice.fYCount, subset.fTop, subset.fBottom, random);
        lattice.fXDivs = xdivs.get();
        lattice.fYDivs = ydivs.get();
        if (random->nextBool()) {
            int n = (lattice.fXCount + 1) * (lattice.fYCount + 1);
            flags.reset(new SkCanvas::Lattice::RectType[n]);
            colors.reset(new SkColor[n]);
            for (int i = 0; i < n; ++i) {
                flags[i] = random->nextBool() ? SkCanvas::Lattice::kTransparent
                                              : SkCanvas::Lattice::kDefault;
            }
            lattice.fRectTypes = flags.get();
            lattice.fColors = colors.get();
        } else {
            lattice.fRectTypes = nullptr;
            lattice.fColors = nullptr;
        }
    } while (!SkLatticeIter::Valid(dims.fWidth, dims.fHeight, lattice));
    SkRect dst;
    dst.fLeft = random->nextRangeScalar(-2000.5f, 1000.f);
    dst.fTop = random->nextRangeScalar(-2000.5f, 1000.f);
    dst.fRight = dst.fLeft + random->nextRangeScalar(0.5f, 1000.f);
    dst.fBottom = dst.fTop + random->nextRangeScalar(0.5f, 1000.f);
    auto iter = std::make_unique<SkLatticeIter>(lattice, dst);
    SkMatrix viewMatrix = GrTest::TestMatrixPreservesRightAngles(random);
    auto csxf = GrTest::TestColorXform(random);
    GrSamplerState::Filter filter =
            random->nextBool() ? GrSamplerState::Filter::kNearest : GrSamplerState::Filter::kLinear;
    GrSurfaceProxyView view(
            std::move(proxy),
            origin,
            context->priv().caps()->getReadSwizzle(format, GrColorType::kRGBA_8888));
    return skgpu::ganesh::LatticeOp::NonAALatticeOp::Make(context,
                                                          std::move(paint),
                                                          viewMatrix,
                                                          std::move(view),
                                                          kPremul_SkAlphaType,
                                                          std::move(csxf),
                                                          filter,
                                                          std::move(iter),
                                                          dst);
}
#endif
