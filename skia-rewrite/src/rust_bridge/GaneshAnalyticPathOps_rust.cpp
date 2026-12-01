/*
 * Safe Rust bridge for Phase 4A.10 (`skia-rs-ganesh-ops-path`):
 *   - src/gpu/ganesh/ops/AAConvexPathRenderer.cpp
 *   - src/gpu/ganesh/ops/AALinearizingConvexPathRenderer.cpp
 *   - src/gpu/ganesh/ops/AAHairLinePathRenderer.cpp
 *   - src/gpu/ganesh/ops/DefaultPathRenderer.cpp
 */

#include "src/gpu/ganesh/ops/AAConvexPathRenderer.h"
#include "src/gpu/ganesh/ops/AALinearizingConvexPathRenderer.h"
#include "src/gpu/ganesh/ops/AAHairLinePathRenderer.h"
#include "src/gpu/ganesh/ops/DefaultPathRenderer.h"

#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkTypes.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/private/SkAlignedStorage.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"
#include "include/private/SkMacros.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMath.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTDArray.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkPathEnums.h"
#include "src/core/SkPathPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkSafeMath.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrAuditTrail.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClip.h"
#include "src/gpu/ganesh/GrDefaultGeoProcFactory.h"
#include "src/gpu/ganesh/GrDrawOpTest.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrBezierEffect.h"
#include "src/gpu/ganesh/effects/GrDisableColorXP.h"
#include "src/gpu/ganesh/geometry/GrAAConvexTessellator.h"
#include "src/gpu/ganesh/geometry/GrPathUtils.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/ganesh/ops/GrMeshDrawOp.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/gpu/ganesh/ops/GrPathStencilSettings.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelperWithStencil.h"
#include "src/partition_alloc/raw_ptr_exclusion.h"

#if defined(GPU_TEST_UTILS)
#include "src/core/SkRandom.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#endif

#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

struct FfiOwnedString;
struct FfiConvexGeom;
struct FfiHairlineGather;
struct FfiDefaultBuilder;
struct FfiDefaultChunks;

struct FfiIterPathRecord {
    uint8_t verb;
    uint8_t pad[3];
    float conic_weight;
    SkPoint pts[4];
};

struct FfiConvexVertex {
    SkPoint pos;
    SkPoint uv;
    float d0;
    float d1;
};

struct FfiConvexDraw {
    int32_t vertex_count;
    int32_t index_count;
};

struct FfiLineVertex {
    SkPoint pos;
    float coverage;
};

struct FfiBezierVertex {
    SkPoint pos;
    float k_or_u;
    float l_or_v;
    float m;
    float pad;
};
static_assert(sizeof(FfiBezierVertex) == 3 * sizeof(SkPoint));

struct FfiDefaultPassPlan {
    int32_t pass_count;
    uint32_t passes[2];
    bool reverse;
    bool last_pass_is_bounds;
    uint8_t new_coverage;
};

static std::vector<FfiIterPathRecord> collect_path_records(const SkPath& path, bool forceClose) {
    std::vector<FfiIterPathRecord> out;
    out.reserve(static_cast<size_t>(path.countVerbs()) + 2);
    SkPath::Iter iter(path, forceClose);
    while (auto rec = iter.next()) {
        FfiIterPathRecord r{};
        r.verb = static_cast<uint8_t>(rec->fVerb);
        r.conic_weight = (rec->fVerb == SkPathVerb::kConic) ? rec->conicWeight() : 0.0f;
        for (size_t i = 0; i < rec->fPoints.size() && i < 4; ++i) {
            r.pts[i] = rec->fPoints[i];
        }
        out.push_back(r);
    }
    return out;
}

static std::vector<FfiIterPathRecord> collect_raw_path_records(const SkPath& path) {
    std::vector<FfiIterPathRecord> out;
    out.reserve(static_cast<size_t>(path.countVerbs()) + 2);
    for (auto iter = path.iter(); auto rec = iter.next();) {
        FfiIterPathRecord r{};
        r.verb = static_cast<uint8_t>(rec->fVerb);
        r.conic_weight = (rec->fVerb == SkPathVerb::kConic) ? rec->conicWeight() : 0.0f;
        for (size_t i = 0; i < rec->fPoints.size() && i < 4; ++i) {
            r.pts[i] = rec->fPoints[i];
        }
        out.push_back(r);
    }
    return out;
}

}  // namespace

extern "C" {

const char* skia_rs_ganesh_ops_path_string_data(const FfiOwnedString* s);
void skia_rs_ganesh_ops_path_string_free(FfiOwnedString* s);

// AAConvexPathRenderer
uint32_t skia_rs_ganesh_ops_path_aa_convex_can_draw(
        bool shader_derivative_support, uint32_t aa_type, bool is_simple_fill,
        bool inverse_filled, bool known_to_be_convex, bool known_direction);
bool skia_rs_ganesh_ops_path_aa_convex_can_combine(
        bool helper_compatible, bool uses_local_coords,
        const float* mat_a9, const float* mat_b9);
FfiConvexGeom* skia_rs_ganesh_ops_path_aa_convex_build(
        const FfiIterPathRecord* records, size_t record_count,
        const float* m9, uint32_t raw_first_dir);
void skia_rs_ganesh_ops_path_aa_convex_geom_counts(
        const FfiConvexGeom* geom, int32_t* out_alloc_verts, int32_t* out_alloc_indices,
        size_t* out_vert_len, size_t* out_idx_len, size_t* out_draw_len);
const FfiConvexVertex* skia_rs_ganesh_ops_path_aa_convex_geom_verts(const FfiConvexGeom* geom);
const uint16_t* skia_rs_ganesh_ops_path_aa_convex_geom_indices(const FfiConvexGeom* geom);
const FfiConvexDraw* skia_rs_ganesh_ops_path_aa_convex_geom_draws(const FfiConvexGeom* geom);
void skia_rs_ganesh_ops_path_aa_convex_geom_free(FfiConvexGeom* geom);
FfiOwnedString* skia_rs_ganesh_ops_path_quad_edge_frag_sksl(
        const char* fs_in, const char* output_coverage);

// AALinearizingConvexPathRenderer
uint32_t skia_rs_ganesh_ops_path_aa_linearizing_can_draw(
        uint32_t aa_type, bool known_to_be_convex, bool has_path_effect, bool inverse_filled,
        const SkRect* shape_bounds, uint32_t stroke_style, float stroke_width_raw, uint32_t join,
        bool is_rect, bool known_to_be_closed, const float* m9);
void skia_rs_ganesh_ops_path_aa_linearizing_dev_bounds(
        const SkRect* path_bounds, const float* m9, float stroke_width, uint32_t join,
        float miter_limit, SkRect* out_bounds);
void skia_rs_ganesh_ops_path_aa_linearizing_extract(
        const SkPoint* points, size_t num_pts, const int32_t* src_indices, size_t num_indices,
        const float* local_matrix9, uint16_t first_index,
        SkPoint* out_local_coords, uint16_t* out_indices);
bool skia_rs_ganesh_ops_path_aa_linearizing_grow_cap(
        int64_t current_count, int64_t additional, int64_t current_max,
        size_t elem_size, int64_t* out_new_max);

// AAHairLinePathRenderer
uint32_t skia_rs_ganesh_ops_path_aa_hairline_can_draw(
        uint32_t aa_type, bool is_hairline_or_equiv, bool has_path_effect,
        uint32_t segment_mask, bool shader_derivative_support);
void skia_rs_ganesh_ops_path_aa_hairline_cov_and_cap(
        bool is_hairline_or_equiv, float hairline_coverage, uint32_t cap,
        uint8_t* out_coverage, float* out_cap_length);
uint8_t skia_rs_ganesh_ops_path_aa_hairline_predict_programs(
        const uint32_t* segment_masks, size_t count, bool float_is_32_bits);
bool skia_rs_ganesh_ops_path_aa_hairline_can_combine(
        bool helper_compatible, const float* mat_a9, const float* mat_b9,
        uint8_t cov_a, uint8_t cov_b, const float* color_a, const float* color_b,
        bool uses_local_coords);
FfiHairlineGather* skia_rs_ganesh_ops_path_aa_hairline_gather_new();
int32_t skia_rs_ganesh_ops_path_aa_hairline_gather_add(
        FfiHairlineGather* geom, const FfiIterPathRecord* records, size_t record_count,
        const SkRect* path_bounds, const float* m9, const SkIRect* dev_clip_bounds,
        float cap_length, bool convert_conics_to_quads);
void skia_rs_ganesh_ops_path_aa_hairline_gather_counts(
        const FfiHairlineGather* geom, int32_t* out_line_count,
        int32_t* out_unsubdiv_quad_count, int32_t* out_total_quad_count,
        int32_t* out_conic_count);
size_t skia_rs_ganesh_ops_path_aa_hairline_emit_lines(
        const FfiHairlineGather* geom, const float* to_src_m9, uint8_t coverage,
        FfiLineVertex* out_verts, size_t out_vert_capacity);
bool skia_rs_ganesh_ops_path_aa_hairline_emit_beziers(
        const FfiHairlineGather* geom, const float* to_device_m9, const float* to_src_m9,
        FfiBezierVertex* out_verts, size_t out_vert_capacity);
void skia_rs_ganesh_ops_path_aa_hairline_gather_free(FfiHairlineGather* geom);

// DefaultPathRenderer
bool skia_rs_ganesh_ops_path_default_single_pass(
        bool inverse_filled, bool is_simple_fill, bool known_to_be_convex);
uint32_t skia_rs_ganesh_ops_path_default_stencil_support(bool single_pass);
uint32_t skia_rs_ganesh_ops_path_default_can_draw(
        bool single_pass, bool is_hairline, bool can_use_stencil, uint32_t aa_type,
        bool is_simple_fill, bool avoid_line_draws, int32_t verb_count);
void skia_rs_ganesh_ops_path_default_plan_draw(
        bool is_hairline, float hairline_coverage, bool single_pass,
        uint32_t fill_type, bool stencil_only, FfiDefaultPassPlan* out_plan);
bool skia_rs_ganesh_ops_path_default_cover_geom(
        const SkRect* path_bounds, const SkRect* dev_bounds, const float* view_m9, bool reverse,
        SkRect* out_bounds, float* out_view_m9, float* out_local_m9);
bool skia_rs_ganesh_ops_path_default_has_multiple_subpaths(
        const FfiIterPathRecord* records, size_t count);
uint32_t skia_rs_ganesh_ops_path_default_choose_prim_type(
        bool is_hairline, size_t instance_count, bool first_has_multiple_subpaths);
bool skia_rs_ganesh_ops_path_default_can_combine(
        bool helper_compatible, const float* color_a, const float* color_b,
        uint8_t cov_a, uint8_t cov_b, const float* mat_a9, const float* mat_b9,
        bool is_hairline_a, bool is_hairline_b);
FfiDefaultBuilder* skia_rs_ganesh_ops_path_default_builder_new(uint32_t prim_type);
void skia_rs_ganesh_ops_path_default_builder_add_path(
        FfiDefaultBuilder* builder, const FfiIterPathRecord* records, size_t count,
        float src_space_tol);
FfiDefaultChunks* skia_rs_ganesh_ops_path_default_builder_finish(FfiDefaultBuilder* builder);
size_t skia_rs_ganesh_ops_path_default_chunks_count(const FfiDefaultChunks* chunks);
bool skia_rs_ganesh_ops_path_default_chunks_get(
        const FfiDefaultChunks* chunks, size_t idx,
        const SkPoint** out_verts, size_t* out_vert_count,
        const uint16_t** out_indices, size_t* out_index_count);
void skia_rs_ganesh_ops_path_default_chunks_free(FfiDefaultChunks* chunks);

}  // extern "C"

// ============================================================================
// 1. AAConvexPathRenderer.cpp
// ============================================================================

namespace skgpu::ganesh {

namespace {

class QuadEdgeEffect : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     const SkMatrix& localMatrix,
                                     bool usesLocalCoords,
                                     bool wideColor) {
        return arena->make([&](void* ptr) {
            return new (ptr) QuadEdgeEffect(localMatrix, usesLocalCoords, wideColor);
        });
    }

    ~QuadEdgeEffect() override = default;
    const char* name() const override { return "QuadEdge"; }

    void addToKey(const GrShaderCaps& caps, KeyBuilder* b) const override {
        b->addBool(fUsesLocalCoords, "usesLocalCoords");
        b->addBits(ProgramImpl::kMatrixKeyBits,
                   ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix),
                   "localMatrixType");
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override;

private:
    QuadEdgeEffect(const SkMatrix& localMatrix, bool usesLocalCoords, bool wideColor)
            : INHERITED(kQuadEdgeEffect_ClassID)
            , fLocalMatrix(localMatrix)
            , fUsesLocalCoords(usesLocalCoords) {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInColor = MakeColorAttribute("inColor", wideColor);
        fInQuadEdge = {"inQuadEdge", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 3);
    }

    Attribute fInPosition;
    Attribute fInColor;
    Attribute fInQuadEdge;
    SkMatrix fLocalMatrix;
    bool fUsesLocalCoords;

    GR_DECLARE_GEOMETRY_PROCESSOR_TEST
    using INHERITED = GrGeometryProcessor;
};

std::unique_ptr<GrGeometryProcessor::ProgramImpl> QuadEdgeEffect::makeProgramImpl(
        const GrShaderCaps&) const {
    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            const QuadEdgeEffect& qe = geomProc.cast<QuadEdgeEffect>();
            SetTransform(pdman, shaderCaps, fLocalMatrixUniform, qe.fLocalMatrix, &fLocalMatrix);
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const QuadEdgeEffect& qe = args.fGeomProc.cast<QuadEdgeEffect>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

            varyingHandler->emitAttributes(qe);
            GrGLSLVarying v(SkSLType::kFloat4);
            varyingHandler->addVarying("QuadEdge", &v);
            vertBuilder->codeAppendf("%s = %s;", v.vsOut(), qe.fInQuadEdge.name());

            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            varyingHandler->addPassThroughAttribute(qe.fInColor.asShaderVar(), args.fOutputColor);

            WriteOutputPosition(vertBuilder, gpArgs, qe.fInPosition.name());
            if (qe.fUsesLocalCoords) {
                WriteLocalCoord(vertBuilder,
                                uniformHandler,
                                *args.fShaderCaps,
                                gpArgs,
                                qe.fInPosition.asShaderVar(),
                                qe.fLocalMatrix,
                                &fLocalMatrixUniform);
            }

            FfiOwnedString* fragSksl = skia_rs_ganesh_ops_path_quad_edge_frag_sksl(
                    v.fsIn(), args.fOutputCoverage);
            fragBuilder->codeAppend(skia_rs_ganesh_ops_path_string_data(fragSksl));
            skia_rs_ganesh_ops_path_string_free(fragSksl);
        }

        std::optional<SkMatrix> fLocalMatrix;
        UniformHandle fLocalMatrixUniform;
    };
    return std::make_unique<Impl>();
}

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(QuadEdgeEffect)

#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* QuadEdgeEffect::TestCreate(GrProcessorTestData* d) {
    SkMatrix localMatrix = GrTest::TestMatrix(d->fRandom);
    bool usesLocalCoords = d->fRandom->nextBool();
    bool wideColor = d->fRandom->nextBool();
    return d->caps()->shaderCaps()->fShaderDerivativeSupport
                   ? QuadEdgeEffect::Make(d->allocator(), localMatrix, usesLocalCoords, wideColor)
                   : nullptr;
}
#endif

class AAConvexPathOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelperWithStencil;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkPath& path,
                            const GrUserStencilSettings* stencilSettings) {
        return Helper::FactoryHelper<AAConvexPathOp>(context, std::move(paint), viewMatrix, path,
                                                     stencilSettings);
    }

    AAConvexPathOp(GrProcessorSet* processorSet, const SkPMColor4f& color,
                   const SkMatrix& viewMatrix, const SkPath& path,
                   const GrUserStencilSettings* stencilSettings)
            : INHERITED(ClassID()), fHelper(processorSet, GrAAType::kCoverage, stencilSettings) {
        fPaths.emplace_back(PathData{viewMatrix, path, color});
        this->setTransformedBounds(path.getBounds(), viewMatrix, HasAABloat::kYes,
                                   IsHairline::kNo);
    }

    const char* name() const override { return "AAConvexPathOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(
                caps, clip, clampType, GrProcessorAnalysisCoverage::kSingleChannel,
                &fPaths.back().fColor, &fWideColor);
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
        SkMatrix invert;
        if (fHelper.usesLocalCoords()) {
            if (auto inv = fPaths.back().fViewMatrix.invert()) {
                invert = *inv;
            } else {
                return;
            }
        }
        GrGeometryProcessor* quadProcessor = QuadEdgeEffect::Make(arena, invert,
                                                                  fHelper.usesLocalCoords(),
                                                                  fWideColor);
        fProgramInfo = fHelper.createProgramInfoWithStencil(caps, arena, writeView, usesMSAASurface,
                                                            std::move(appliedClip),
                                                            dstProxyView, quadProcessor,
                                                            GrPrimitiveType::kTriangles,
                                                            renderPassXferBarriers, colorLoadOp);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        int instanceCount = fPaths.size();
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }

        const size_t kVertexStride = fProgramInfo->geomProc().vertexStride();
        fDraws.reserve(instanceCount);

        for (int i = 0; i < instanceCount; i++) {
            const PathData& args = fPaths[i];
            const SkMatrix* viewMatrix = &args.fViewMatrix;
            const SkPath* pathPtr = &args.fPath;
            std::optional<SkPath> tmpPath;
            if (viewMatrix->hasPerspective()) {
                tmpPath.emplace(pathPtr->makeTransform(*viewMatrix));
                tmpPath->setIsVolatile(true);
                pathPtr = &tmpPath.value();
                viewMatrix = &SkMatrix::I();
            }

            SkPathFirstDirection rawDir = SkPathPriv::ComputeFirstDirection(*pathPtr);
            auto recs = collect_path_records(*pathPtr, /*forceClose=*/true);
            float m9[9];
            viewMatrix->get9(m9);
            FfiConvexGeom* geom = skia_rs_ganesh_ops_path_aa_convex_build(
                    recs.data(), recs.size(), m9, static_cast<uint32_t>(rawDir));
            if (!geom) {
                continue;
            }

            int32_t allocVerts = 0, allocIndices = 0;
            size_t vertLen = 0, idxLen = 0, drawLen = 0;
            skia_rs_ganesh_ops_path_aa_convex_geom_counts(
                    geom, &allocVerts, &allocIndices, &vertLen, &idxLen, &drawLen);

            sk_sp<const GrBuffer> vertexBuffer;
            int firstVertex;
            VertexWriter verts = target->makeVertexWriter(kVertexStride,
                                                          allocVerts,
                                                          &vertexBuffer,
                                                          &firstVertex);
            if (!verts) SK_UNLIKELY {
                skia_rs_ganesh_ops_path_aa_convex_geom_free(geom);
                SKIA_LOG_E("Could not allocate vertices");
                return false;
            }

            sk_sp<const GrBuffer> indexBuffer;
            int firstIndex;
            uint16_t* idxs = target->makeIndexSpace(allocIndices, &indexBuffer, &firstIndex);
            if (!idxs) SK_UNLIKELY {
                skia_rs_ganesh_ops_path_aa_convex_geom_free(geom);
                SKIA_LOG_E("Could not allocate indices");
                return false;
            }

            const FfiConvexVertex* srcVerts = skia_rs_ganesh_ops_path_aa_convex_geom_verts(geom);
            const uint16_t* srcIdxs = skia_rs_ganesh_ops_path_aa_convex_geom_indices(geom);
            const FfiConvexDraw* srcDraws = skia_rs_ganesh_ops_path_aa_convex_geom_draws(geom);

            VertexColor color(args.fColor, fWideColor);
            for (size_t k = 0; k < vertLen; ++k) {
                const FfiConvexVertex& cv = srcVerts[k];
                verts << cv.pos << color << cv.uv << cv.d0 << cv.d1;
            }
            if (idxLen > 0) {
                memcpy(idxs, srcIdxs, idxLen * sizeof(uint16_t));
            }

            GrSimpleMesh* meshes = target->allocMeshes(static_cast<int>(drawLen));
            for (size_t j = 0; j < drawLen; ++j) {
                const FfiConvexDraw& draw = srcDraws[j];
                meshes[j].setIndexed(indexBuffer, draw.index_count, firstIndex, 0,
                                     draw.vertex_count - 1, GrPrimitiveRestart::kNo, vertexBuffer,
                                     firstVertex);
                firstIndex += draw.index_count;
                firstVertex += draw.vertex_count;
            }

            fDraws.push_back({meshes, static_cast<int>(drawLen)});
            skia_rs_ganesh_ops_path_aa_convex_geom_free(geom);
        }
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (fDraws.empty()) {
            return true;
        }
        if (!fProgramInfo) {
            return false;
        }
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        for (int i = 0; i < fDraws.size(); ++i) {
            for (int j = 0; j < fDraws[i].fMeshCount; ++j) {
                if (!flushState->drawMesh(fDraws[i].fMeshes[j])) {
                    return false;
                }
            }
        }
        return true;
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        AAConvexPathOp* that = t->cast<AAConvexPathOp>();
        bool helperCompat = fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds());
        float ma[9], mb[9];
        fPaths[0].fViewMatrix.get9(ma);
        that->fPaths[0].fViewMatrix.get9(mb);
        if (!skia_rs_ganesh_ops_path_aa_convex_can_combine(
                    helperCompat, fHelper.usesLocalCoords(), ma, mb)) {
            return CombineResult::kCannotCombine;
        }
        fPaths.push_back_n(that->fPaths.size(), that->fPaths.begin());
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        return SkStringPrintf("Count: %d\n%s", fPaths.size(), fHelper.dumpInfo().c_str());
    }
#endif

    struct PathData {
        SkMatrix fViewMatrix;
        SkPath fPath;
        SkPMColor4f fColor;
    };

    Helper fHelper;
    STArray<1, PathData, true> fPaths;
    bool fWideColor;

    struct MeshDraw {
        RAW_PTR_EXCLUSION GrSimpleMesh* fMeshes;
        int fMeshCount;
    };

    SkTDArray<MeshDraw> fDraws;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

}  // namespace

PathRenderer::CanDrawPath AAConvexPathRenderer::onCanDrawPath(const CanDrawPathArgs& args) const {
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_aa_convex_can_draw(
            args.fCaps->shaderCaps()->fShaderDerivativeSupport,
            static_cast<uint32_t>(args.fAAType),
            args.fShape->style().isSimpleFill(),
            args.fShape->inverseFilled(),
            args.fShape->knownToBeConvex(),
            args.fShape->knownDirection()));
}

bool AAConvexPathRenderer::onDrawPath(const DrawPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "AAConvexPathRenderer::onDrawPath");
    SkASSERT(args.fSurfaceDrawContext->numSamples() <= 1);
    SkASSERT(!args.fShape->isEmpty());
    SkPath path = args.fShape->asPath();
    GrOp::Owner op = AAConvexPathOp::Make(args.fContext, std::move(args.fPaint),
                                          *args.fViewMatrix, path, args.fUserStencilSettings);
    args.fSurfaceDrawContext->addDrawOp(args.fClip, std::move(op));
    return true;
}

}  // namespace skgpu::ganesh

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(AAConvexPathOp) {
    SkMatrix viewMatrix = GrTest::TestMatrixInvertible(random);
    const SkPath& path = GrTest::TestPathConvex(random);
    const GrUserStencilSettings* stencilSettings = GrGetRandomStencil(random, context);
    return skgpu::ganesh::AAConvexPathOp::Make(
            context, std::move(paint), viewMatrix, path, stencilSettings);
}
#endif

// ============================================================================
// 2. AALinearizingConvexPathRenderer.cpp
// ============================================================================

namespace skgpu::ganesh {

namespace {

static constexpr int DEFAULT_BUFFER_SIZE = 100;

GrGeometryProcessor* create_lines_only_gp(SkArenaAlloc* arena,
                                          bool tweakAlphaForCoverage,
                                          bool usesLocalCoords,
                                          bool wideColor) {
    using namespace GrDefaultGeoProcFactory;
    Coverage::Type coverageType =
            tweakAlphaForCoverage ? Coverage::kAttributeTweakAlpha_Type : Coverage::kAttribute_Type;
    LocalCoords::Type localCoordsType =
            usesLocalCoords ? LocalCoords::kHasExplicit_Type : LocalCoords::kUnused_Type;
    Color::Type colorType =
            wideColor ? Color::kPremulWideColorAttribute_Type : Color::kPremulGrColorAttribute_Type;
    return Make(arena, colorType, coverageType, localCoordsType, SkMatrix::I());
}

class AAFlatteningConvexPathOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelperWithStencil;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkPath& path,
                            SkScalar strokeWidth,
                            SkStrokeRec::Style style,
                            SkPaint::Join join,
                            SkScalar miterLimit,
                            const GrUserStencilSettings* stencilSettings) {
        return Helper::FactoryHelper<AAFlatteningConvexPathOp>(context, std::move(paint),
                                                               viewMatrix, path,
                                                               strokeWidth, style, join, miterLimit,
                                                               stencilSettings);
    }

    AAFlatteningConvexPathOp(GrProcessorSet* processorSet,
                             const SkPMColor4f& color,
                             const SkMatrix& viewMatrix,
                             const SkPath& path,
                             SkScalar strokeWidth,
                             SkStrokeRec::Style style,
                             SkPaint::Join join,
                             SkScalar miterLimit,
                             const GrUserStencilSettings* stencilSettings)
            : INHERITED(ClassID()), fHelper(processorSet, GrAAType::kCoverage, stencilSettings) {
        fPaths.emplace_back(
                PathData{viewMatrix, path, color, strokeWidth, miterLimit, style, join});
        SkASSERT(viewMatrix.getMaxScale() > 0);
        SkRect pb = path.getBounds();
        float vm9[9];
        viewMatrix.get9(vm9);
        SkRect devBounds;
        skia_rs_ganesh_ops_path_aa_linearizing_dev_bounds(
                &pb, vm9, strokeWidth, static_cast<uint32_t>(join), miterLimit, &devBounds);
        this->setBounds(devBounds, HasAABloat::kYes, IsHairline::kNo);
    }

    const char* name() const override { return "AAFlatteningConvexPathOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(caps, clip, clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel,
                                          &fPaths.back().fColor, &fWideColor);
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
        GrGeometryProcessor* gp = create_lines_only_gp(arena,
                                                       fHelper.compatibleWithCoverageAsAlpha(),
                                                       fHelper.usesLocalCoords(),
                                                       fWideColor);
        if (!gp) {
            SkDebugf("Couldn't create a GrGeometryProcessor\n");
            return;
        }
        fProgramInfo = fHelper.createProgramInfoWithStencil(caps, arena, writeView, usesMSAASurface,
                                                            std::move(appliedClip), dstProxyView,
                                                            gp, GrPrimitiveType::kTriangles,
                                                            renderPassXferBarriers, colorLoadOp);
    }

    [[nodiscard]] bool recordDraw(GrMeshDrawTarget* target,
                                  int vertexCount, size_t vertexStride, void* vertices,
                                  int indexCount, uint16_t* indices) {
        if (vertexCount == 0 || indexCount == 0) {
            return true;
        }
        sk_sp<const GrBuffer> vertexBuffer;
        int firstVertex;
        void* verts = target->makeVertexSpace(vertexStride, vertexCount, &vertexBuffer,
                                              &firstVertex);
        if (!verts) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }
        memcpy(verts, vertices, vertexCount * vertexStride);

        sk_sp<const GrBuffer> indexBuffer;
        int firstIndex;
        uint16_t* idxs = target->makeIndexSpace(indexCount, &indexBuffer, &firstIndex);
        if (!idxs) {
            SKIA_LOG_E("Could not allocate indices");
            return false;
        }
        memcpy(idxs, indices, indexCount * sizeof(uint16_t));
        GrSimpleMesh* mesh = target->allocMesh();
        mesh->setIndexed(std::move(indexBuffer), indexCount, firstIndex, 0, vertexCount - 1,
                         GrPrimitiveRestart::kNo, std::move(vertexBuffer), firstVertex);
        fMeshes.push_back(mesh);
        return true;
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }

        size_t vertexStride = fProgramInfo->geomProc().vertexStride();
        int instanceCount = fPaths.size();

        int64_t vertexCount = 0;
        int64_t indexCount = 0;
        int64_t maxVertices = DEFAULT_BUFFER_SIZE;
        int64_t maxIndices = DEFAULT_BUFFER_SIZE;
        uint8_t* vertices = static_cast<uint8_t*>(sk_malloc_throw(maxVertices * vertexStride));
        uint16_t* indices = static_cast<uint16_t*>(sk_malloc_throw(maxIndices * sizeof(uint16_t)));

        std::vector<SkPoint> tmpPts;
        std::vector<SkPoint> tmpLocalCoords;
        std::vector<int32_t> tmpSrcIndices;

        for (int i = 0; i < instanceCount; i++) {
            const PathData& args = fPaths[i];
            GrAAConvexTessellator tess(args.fStyle, args.fStrokeWidth,
                                       args.fJoin, args.fMiterLimit);
            if (!tess.tessellate(args.fViewMatrix, args.fPath)) {
                continue;
            }

            int currentVertices = tess.numPts();
            if (vertexCount + currentVertices > static_cast<int>(UINT16_MAX)) {
                if (!this->recordDraw(target, vertexCount, vertexStride, vertices,
                                      indexCount, indices)) {
                    sk_free(vertices);
                    sk_free(indices);
                    return false;
                }
                vertexCount = 0;
                indexCount = 0;
            }
            int64_t newMaxV = maxVertices;
            if (!skia_rs_ganesh_ops_path_aa_linearizing_grow_cap(
                        vertexCount, currentVertices, maxVertices, vertexStride, &newMaxV)) {
                sk_free(vertices);
                sk_free(indices);
                SKIA_LOG_E("Vertex count overflow");
                return false;
            }
            if (newMaxV != maxVertices) {
                maxVertices = newMaxV;
                vertices = static_cast<uint8_t*>(
                        sk_realloc_throw(vertices, maxVertices * vertexStride));
            }
            int currentIndices = tess.numIndices();
            int64_t newMaxI = maxIndices;
            if (!skia_rs_ganesh_ops_path_aa_linearizing_grow_cap(
                        indexCount, currentIndices, maxIndices, sizeof(uint16_t), &newMaxI)) {
                sk_free(vertices);
                sk_free(indices);
                SKIA_LOG_E("Index count overflow");
                return false;
            }
            if (newMaxI != maxIndices) {
                maxIndices = newMaxI;
                indices = static_cast<uint16_t*>(
                        sk_realloc_throw(indices, maxIndices * sizeof(uint16_t)));
            }

            float ivm9[9];
            const float* lcmPtr = nullptr;
            if (fHelper.usesLocalCoords()) {
                SkMatrix ivm;
                if (auto inv = args.fViewMatrix.invert()) {
                    ivm = *inv;
                }
                ivm.get9(ivm9);
                lcmPtr = ivm9;
            }

            tmpPts.resize(currentVertices);
            for (int k = 0; k < currentVertices; ++k) {
                tmpPts[k] = tess.point(k);
            }
            tmpSrcIndices.resize(currentIndices);
            for (int k = 0; k < currentIndices; ++k) {
                tmpSrcIndices[k] = tess.index(k);
            }
            if (lcmPtr) {
                tmpLocalCoords.resize(currentVertices);
            }
            skia_rs_ganesh_ops_path_aa_linearizing_extract(
                    tmpPts.data(), currentVertices,
                    tmpSrcIndices.data(), currentIndices,
                    lcmPtr, static_cast<uint16_t>(vertexCount),
                    lcmPtr ? tmpLocalCoords.data() : nullptr,
                    indices + indexCount);

            VertexWriter verts{vertices + vertexStride * vertexCount};
            VertexColor color(args.fColor, fWideColor);
            for (int k = 0; k < currentVertices; ++k) {
                SkPoint lc = lcmPtr ? tmpLocalCoords[k] : SkPoint{0, 0};
                verts << tmpPts[k] << color << VertexWriter::If(lcmPtr != nullptr, lc)
                      << tess.coverage(k);
            }

            vertexCount += currentVertices;
            indexCount += currentIndices;
        }

        if (vertexCount <= SK_MaxS32 && indexCount <= SK_MaxS32) {
            if (!this->recordDraw(target, vertexCount, vertexStride, vertices,
                                  indexCount, indices)) {
                sk_free(vertices);
                sk_free(indices);
                return false;
            }
        }
        sk_free(vertices);
        sk_free(indices);
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (fMeshes.empty()) {
            return true;
        }
        if (!fProgramInfo) {
            return false;
        }
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        for (int i = 0; i < fMeshes.size(); ++i) {
            if (!flushState->drawMesh(*fMeshes[i])) {
                return false;
            }
        }
        return true;
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        AAFlatteningConvexPathOp* that = t->cast<AAFlatteningConvexPathOp>();
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds())) {
            return CombineResult::kCannotCombine;
        }
        fPaths.push_back_n(that->fPaths.size(), that->fPaths.begin());
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (const auto& path : fPaths) {
            string.appendf("Color: 0x%08x, StrokeWidth: %.2f, Style: %d, Join: %d, "
                           "MiterLimit: %.2f\n",
                           path.fColor.toBytes_RGBA(), path.fStrokeWidth, path.fStyle, path.fJoin,
                           path.fMiterLimit);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    struct PathData {
        SkMatrix fViewMatrix;
        SkPath fPath;
        SkPMColor4f fColor;
        SkScalar fStrokeWidth;
        SkScalar fMiterLimit;
        SkStrokeRec::Style fStyle;
        SkPaint::Join fJoin;
    };

    STArray<1, PathData, true> fPaths;
    Helper fHelper;
    bool fWideColor;
    SkTDArray<GrSimpleMesh*> fMeshes;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

}  // namespace

PathRenderer::CanDrawPath
AALinearizingConvexPathRenderer::onCanDrawPath(const CanDrawPathArgs& args) const {
    const SkStrokeRec& stroke = args.fShape->style().strokeRec();
    SkRect shapeBounds = args.fShape->bounds();
    float m9[9];
    args.fViewMatrix->get9(m9);
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_aa_linearizing_can_draw(
            static_cast<uint32_t>(args.fAAType),
            args.fShape->knownToBeConvex(),
            args.fShape->style().pathEffect() != nullptr,
            args.fShape->inverseFilled(),
            &shapeBounds,
            static_cast<uint32_t>(stroke.getStyle()),
            stroke.getWidth(),
            static_cast<uint32_t>(stroke.getJoin()),
            args.fShape->isRect(),
            args.fShape->knownToBeClosed(),
            m9));
}

bool AALinearizingConvexPathRenderer::onDrawPath(const DrawPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "AALinearizingConvexPathRenderer::onDrawPath");
    SkASSERT(args.fSurfaceDrawContext->numSamples() <= 1);
    SkASSERT(!args.fShape->isEmpty());
    SkASSERT(!args.fShape->style().pathEffect());

    SkPath path = args.fShape->asPath();
    bool fill = args.fShape->style().isSimpleFill();
    const SkStrokeRec& stroke = args.fShape->style().strokeRec();
    SkScalar strokeWidth = fill ? -1.0f : stroke.getWidth();
    SkPaint::Join join = fill ? SkPaint::Join::kMiter_Join : stroke.getJoin();
    SkScalar miterLimit = stroke.getMiter();

    GrOp::Owner op = AAFlatteningConvexPathOp::Make(
            args.fContext, std::move(args.fPaint), *args.fViewMatrix, path, strokeWidth,
            stroke.getStyle(), join, miterLimit, args.fUserStencilSettings);
    args.fSurfaceDrawContext->addDrawOp(args.fClip, std::move(op));
    return true;
}

}  // namespace skgpu::ganesh

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(AAFlatteningConvexPathOp) {
    SkMatrix viewMatrix = GrTest::TestMatrixPreservesRightAngles(random);
    const SkPath& path = GrTest::TestPathConvex(random);
    static constexpr auto styles = std::to_array<SkStrokeRec::Style>({
            SkStrokeRec::kFill_Style,
            SkStrokeRec::kStroke_Style,
            SkStrokeRec::kStrokeAndFill_Style,
    });
    SkStrokeRec::Style style = styles[random->nextU() % 3];
    SkScalar strokeWidth = -1.f;
    SkPaint::Join join = SkPaint::kMiter_Join;
    SkScalar miterLimit = 0.5f;
    if (SkStrokeRec::kFill_Style != style) {
        strokeWidth = random->nextRangeF(1.0f, 10.0f);
        join = random->nextBool() ? SkPaint::kMiter_Join : SkPaint::kBevel_Join;
        miterLimit = random->nextRangeF(0.5f, 2.0f);
    }
    const GrUserStencilSettings* stencilSettings = GrGetRandomStencil(random, context);
    return skgpu::ganesh::AAFlatteningConvexPathOp::Make(context,
                                                         std::move(paint),
                                                         viewMatrix,
                                                         path,
                                                         strokeWidth,
                                                         style,
                                                         join,
                                                         miterLimit,
                                                         stencilSettings);
}
#endif

// ============================================================================
// 3. AAHairLinePathRenderer.cpp
// ============================================================================

namespace {

static const uint16_t kQuadIdxBufPattern[] = {0, 1, 2, 2, 4, 3, 1, 4, 2};
static constexpr int kIdxsPerQuad = std::size(kQuadIdxBufPattern);
static constexpr int kQuadNumVertices = 5;
static constexpr int kQuadsNumInIdxBuffer = 256;
SKGPU_DECLARE_STATIC_UNIQUE_KEY(gQuadsIndexBufferKey);

sk_sp<const GrBuffer> get_quads_index_buffer(GrResourceProvider* resourceProvider) {
    SKGPU_DEFINE_STATIC_UNIQUE_KEY(gQuadsIndexBufferKey);
    return resourceProvider->findOrCreatePatternedIndexBuffer(
            kQuadIdxBufPattern, kIdxsPerQuad, kQuadsNumInIdxBuffer, kQuadNumVertices,
            gQuadsIndexBufferKey);
}

static const uint16_t kLineSegIdxBufPattern[] = {
    0, 1, 3, 0, 3, 2, 0, 4, 5, 0, 5, 1, 0, 2, 4, 1, 5, 3
};
static constexpr int kIdxsPerLineSeg = std::size(kLineSegIdxBufPattern);
static constexpr int kLineSegNumVertices = 6;
static constexpr int kLineSegsNumInIdxBuffer = 256;
SKGPU_DECLARE_STATIC_UNIQUE_KEY(gLinesIndexBufferKey);

sk_sp<const GrBuffer> get_lines_index_buffer(GrResourceProvider* resourceProvider) {
    SKGPU_DEFINE_STATIC_UNIQUE_KEY(gLinesIndexBufferKey);
    return resourceProvider->findOrCreatePatternedIndexBuffer(
            kLineSegIdxBufPattern, kIdxsPerLineSeg, kLineSegsNumInIdxBuffer, kLineSegNumVertices,
            gLinesIndexBufferKey);
}

class AAHairlineOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelperWithStencil;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkPath& path,
                            const GrStyle& style,
                            const SkIRect& devClipBounds,
                            const GrUserStencilSettings* stencilSettings) {
        SkScalar hairlineCoverage = 1.0f;
        bool isHairlineOrEquiv =
                GrIsStrokeHairlineOrEquivalent(style, viewMatrix, &hairlineCoverage);
        uint8_t newCoverage = 0xff;
        SkScalar capLength = 0.0f;
        skia_rs_ganesh_ops_path_aa_hairline_cov_and_cap(
                isHairlineOrEquiv,
                hairlineCoverage,
                static_cast<uint32_t>(style.strokeRec().getCap()),
                &newCoverage,
                &capLength);
        return Helper::FactoryHelper<AAHairlineOp>(context, std::move(paint), newCoverage,
                                                   viewMatrix, path,
                                                   devClipBounds, capLength, stencilSettings);
    }

    AAHairlineOp(GrProcessorSet* processorSet,
                 const SkPMColor4f& color,
                 uint8_t coverage,
                 const SkMatrix& viewMatrix,
                 const SkPath& path,
                 SkIRect devClipBounds,
                 SkScalar capLength,
                 const GrUserStencilSettings* stencilSettings)
            : INHERITED(ClassID())
            , fHelper(processorSet, GrAAType::kCoverage, stencilSettings)
            , fColor(color)
            , fCoverage(coverage) {
        fPaths.emplace_back(PathData{viewMatrix, path, devClipBounds, capLength});
        this->setTransformedBounds(path.getBounds(), viewMatrix, HasAABloat::kYes,
                                   IsHairline::kYes);
    }

    const char* name() const override { return "AAHairlineOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        bool visited = false;
        for (int i = 0; i < 3; ++i) {
            if (fProgramInfos[i]) {
                fProgramInfos[i]->visitFPProxies(func);
                visited = true;
            }
        }
        if (!visited) {
            fHelper.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(caps, clip, clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel, &fColor,
                                          nullptr);
    }

    enum class Program : uint8_t {
        kNone = 0x0,
        kLine = 0x1,
        kQuad = 0x2,
        kConic = 0x4,
    };

private:
    void makeLineProgramInfo(const GrCaps& caps, SkArenaAlloc* arena, const GrPipeline* pipeline,
                             const GrSurfaceProxyView& writeView, bool usesMSAASurface,
                             const SkMatrix* viewM, const SkMatrix* localM,
                             GrXferBarrierFlags barriers, GrLoadOp colorLoadOp) {
        if (fProgramInfos[0]) return;
        using namespace GrDefaultGeoProcFactory;
        Color color(this->color());
        LocalCoords localCoords(fHelper.usesLocalCoords() ? LocalCoords::kUsePosition_Type
                                                          : LocalCoords::kUnused_Type);
        localCoords.fMatrix = localM;
        GrGeometryProcessor* lineGP = GrDefaultGeoProcFactory::Make(
                arena, color, Coverage::kAttribute_Type, localCoords, *viewM);
        SkASSERT(sizeof(FfiLineVertex) == lineGP->vertexStride());
        fProgramInfos[0] = GrSimpleMeshDrawOpHelper::CreateProgramInfo(
                &caps, arena, pipeline, writeView, usesMSAASurface, lineGP,
                GrPrimitiveType::kTriangles, barriers, colorLoadOp, fHelper.stencilSettings());
    }

    void makeQuadProgramInfo(const GrCaps& caps, SkArenaAlloc* arena, const GrPipeline* pipeline,
                             const GrSurfaceProxyView& writeView, bool usesMSAASurface,
                             const SkMatrix* viewM, const SkMatrix* localM,
                             GrXferBarrierFlags barriers, GrLoadOp colorLoadOp) {
        if (fProgramInfos[1]) return;
        GrGeometryProcessor* quadGP = GrQuadEffect::Make(
                arena, this->color(), *viewM, caps, *localM,
                fHelper.usesLocalCoords(), this->coverage());
        SkASSERT(sizeof(FfiBezierVertex) == quadGP->vertexStride());
        fProgramInfos[1] = GrSimpleMeshDrawOpHelper::CreateProgramInfo(
                &caps, arena, pipeline, writeView, usesMSAASurface, quadGP,
                GrPrimitiveType::kTriangles, barriers, colorLoadOp, fHelper.stencilSettings());
    }

    void makeConicProgramInfo(const GrCaps& caps, SkArenaAlloc* arena, const GrPipeline* pipeline,
                              const GrSurfaceProxyView& writeView, bool usesMSAASurface,
                              const SkMatrix* viewM, const SkMatrix* localM,
                              GrXferBarrierFlags barriers, GrLoadOp colorLoadOp) {
        if (fProgramInfos[2]) return;
        GrGeometryProcessor* conicGP = GrConicEffect::Make(
                arena, this->color(), *viewM, caps, *localM,
                fHelper.usesLocalCoords(), this->coverage());
        SkASSERT(sizeof(FfiBezierVertex) == conicGP->vertexStride());
        fProgramInfos[2] = GrSimpleMeshDrawOpHelper::CreateProgramInfo(
                &caps, arena, pipeline, writeView, usesMSAASurface, conicGP,
                GrPrimitiveType::kTriangles, barriers, colorLoadOp, fHelper.stencilSettings());
    }

    GrProgramInfo* programInfo() override {
        SkASSERT(0);
        return nullptr;
    }

    Program predictPrograms(const GrCaps* caps) const {
        STArray<8, uint32_t, true> masks;
        masks.reserve_exact(fPaths.size());
        for (int i = 0; i < fPaths.size(); ++i) {
            masks.push_back(fPaths[i].fPath.getSegmentMasks());
        }
        return static_cast<Program>(skia_rs_ganesh_ops_path_aa_hairline_predict_programs(
                masks.data(), masks.size(), caps->shaderCaps()->fFloatIs32Bits));
    }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        auto inverse = this->viewMatrix().invert();
        if (!inverse) return;
        bool hasPerspective = this->viewMatrix().hasPerspective();
        const SkMatrix* viewM = hasPerspective ? &this->viewMatrix() : &SkMatrix::I();
        const SkMatrix* localM = hasPerspective ? &SkMatrix::I() : &inverse.value();
        auto pipeline = fHelper.createPipeline(caps, arena, writeView.swizzle(),
                                               std::move(appliedClip), dstProxyView);
        const uint8_t ch = static_cast<uint8_t>(fCharacterization);
        if (ch & static_cast<uint8_t>(Program::kLine)) {
            this->makeLineProgramInfo(*caps, arena, pipeline, writeView, usesMSAASurface,
                                      viewM, localM, renderPassXferBarriers, colorLoadOp);
        }
        if (ch & static_cast<uint8_t>(Program::kQuad)) {
            this->makeQuadProgramInfo(*caps, arena, pipeline, writeView, usesMSAASurface,
                                      viewM, localM, renderPassXferBarriers, colorLoadOp);
        }
        if (ch & static_cast<uint8_t>(Program::kConic)) {
            this->makeConicProgramInfo(*caps, arena, pipeline, writeView, usesMSAASurface,
                                       viewM, localM, renderPassXferBarriers, colorLoadOp);
        }
    }

    void onPrePrepareDraws(GrRecordingContext* context,
                           const GrSurfaceProxyView& writeView,
                           GrAppliedClip* clip,
                           const GrDstProxyView& dstProxyView,
                           GrXferBarrierFlags renderPassXferBarriers,
                           GrLoadOp colorLoadOp) override {
        SkArenaAlloc* arena = context->priv().recordTimeAllocator();
        const GrCaps* caps = context->priv().caps();
        bool usesMSAASurface = writeView.asRenderTargetProxy()->numSamples() > 1;
        GrAppliedClip appliedClip = clip ? std::move(*clip) : GrAppliedClip::Disabled();
        fCharacterization = this->predictPrograms(caps);
        this->createProgramInfo(caps, arena, writeView, usesMSAASurface, std::move(appliedClip),
                                dstProxyView, renderPassXferBarriers, colorLoadOp);
        context->priv().recordProgramInfo(fProgramInfos[0]);
        context->priv().recordProgramInfo(fProgramInfos[1]);
        context->priv().recordProgramInfo(fProgramInfos[2]);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        auto inverse = this->viewMatrix().invert();
        if (!inverse) {
            return true;
        }
        float toDev9[9], toSrc9[9];
        const float* toDevPtr = nullptr;
        const float* toSrcPtr = nullptr;
        if (this->viewMatrix().hasPerspective()) {
            this->viewMatrix().get9(toDev9);
            inverse->get9(toSrc9);
            toDevPtr = toDev9;
            toSrcPtr = toSrc9;
        }

        FfiHairlineGather* gather = skia_rs_ganesh_ops_path_aa_hairline_gather_new();
        bool convertConicsToQuads = !target->caps().shaderCaps()->fFloatIs32Bits;
        SkSafeMath safeMath;
        int quadCount = 0;
        for (int i = 0; i < fPaths.size() && safeMath.ok(); ++i) {
            const PathData& args = fPaths[i];
            auto recs = collect_raw_path_records(args.fPath);
            SkRect pb = args.fPath.getBounds();
            float m9[9];
            args.fViewMatrix.get9(m9);
            int added = skia_rs_ganesh_ops_path_aa_hairline_gather_add(
                    gather, recs.data(), recs.size(), &pb, m9, &args.fDevClipBounds,
                    args.fCapLength, convertConicsToQuads);
            quadCount = safeMath.addInt(quadCount, added);
        }

        int32_t lineCount = 0, unsubdivQuadCount = 0, totalQuadCount = 0, conicCount = 0;
        skia_rs_ganesh_ops_path_aa_hairline_gather_counts(
                gather, &lineCount, &unsubdivQuadCount, &totalQuadCount, &conicCount);
        int quadAndConicCount = safeMath.addInt(conicCount, quadCount);
        static constexpr int kMaxLines = SK_MaxS32 / kLineSegNumVertices;
        static constexpr int kMaxQuadsAndConics = SK_MaxS32 / kQuadNumVertices;
        if (!safeMath.ok() || lineCount > kMaxLines || quadAndConicCount > kMaxQuadsAndConics) {
            skia_rs_ganesh_ops_path_aa_hairline_gather_free(gather);
            return false;
        }

        uint8_t actualPrograms = static_cast<uint8_t>(Program::kNone);
        if (lineCount > 0) {
            actualPrograms |= static_cast<uint8_t>(Program::kLine);
            sk_sp<const GrBuffer> linesIndexBuffer =
                    get_lines_index_buffer(target->resourceProvider());
            GrMeshDrawOp::PatternHelper helper(target, GrPrimitiveType::kTriangles,
                                               sizeof(FfiLineVertex), std::move(linesIndexBuffer),
                                               kLineSegNumVertices, kIdxsPerLineSeg, lineCount,
                                               kLineSegsNumInIdxBuffer);
            FfiLineVertex* verts = reinterpret_cast<FfiLineVertex*>(helper.vertices());
            if (!verts) {
                skia_rs_ganesh_ops_path_aa_hairline_gather_free(gather);
                SKIA_LOG_E("Could not allocate vertices");
                return false;
            }
            skia_rs_ganesh_ops_path_aa_hairline_emit_lines(
                    gather, toSrcPtr, this->coverage(), verts,
                    static_cast<size_t>(lineCount) * kLineSegNumVertices);
            fMeshes[0] = helper.mesh();
        }

        if (quadCount > 0 || conicCount > 0) {
            sk_sp<const GrBuffer> vertexBuffer;
            int firstVertex;
            sk_sp<const GrBuffer> quadsIndexBuffer =
                    get_quads_index_buffer(target->resourceProvider());
            int vertexCount = kQuadNumVertices * quadAndConicCount;
            void* vertices = target->makeVertexSpace(sizeof(FfiBezierVertex), vertexCount,
                                                     &vertexBuffer, &firstVertex);
            if (!vertices || !quadsIndexBuffer) {
                skia_rs_ganesh_ops_path_aa_hairline_gather_free(gather);
                SKIA_LOG_E("Could not allocate vertices");
                return false;
            }
            bool ok = skia_rs_ganesh_ops_path_aa_hairline_emit_beziers(
                    gather, toDevPtr, toSrcPtr, reinterpret_cast<FfiBezierVertex*>(vertices),
                    static_cast<size_t>(vertexCount));
            if (!ok) {
                skia_rs_ganesh_ops_path_aa_hairline_gather_free(gather);
                return true;
            }
            if (quadCount > 0) {
                actualPrograms |= static_cast<uint8_t>(Program::kQuad);
                fMeshes[1] = target->allocMesh();
                fMeshes[1]->setIndexedPatterned(quadsIndexBuffer, kIdxsPerQuad, quadCount,
                                                kQuadsNumInIdxBuffer, vertexBuffer,
                                                kQuadNumVertices, firstVertex);
                firstVertex += quadCount * kQuadNumVertices;
            }
            if (conicCount > 0) {
                actualPrograms |= static_cast<uint8_t>(Program::kConic);
                fMeshes[2] = target->allocMesh();
                fMeshes[2]->setIndexedPatterned(std::move(quadsIndexBuffer), kIdxsPerQuad,
                                                conicCount, kQuadsNumInIdxBuffer,
                                                std::move(vertexBuffer), kQuadNumVertices,
                                                firstVertex);
            }
        }

        skia_rs_ganesh_ops_path_aa_hairline_gather_free(gather);
        fCharacterization = static_cast<Program>(actualPrograms);
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        this->createProgramInfo(flushState);
        for (int i = 0; i < 3; ++i) {
            if (!fMeshes[i]) continue;
            if (!fProgramInfos[i]) return false;
            flushState->bindPipelineAndScissorClip(*fProgramInfos[i], chainBounds);
            flushState->bindTextures(
                    fProgramInfos[i]->geomProc(), nullptr, fProgramInfos[i]->pipeline());
            if (!flushState->drawMesh(*fMeshes[i])) {
                return false;
            }
        }
        return true;
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        AAHairlineOp* that = t->cast<AAHairlineOp>();
        bool helperCompat = fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds());
        float ma[9], mb[9];
        this->viewMatrix().get9(ma);
        that->viewMatrix().get9(mb);
        if (!skia_rs_ganesh_ops_path_aa_hairline_can_combine(
                    helperCompat, ma, mb, this->coverage(), that->coverage(),
                    this->color().vec(), that->color().vec(), fHelper.usesLocalCoords())) {
            return CombineResult::kCannotCombine;
        }
        fPaths.push_back_n(that->fPaths.size(), that->fPaths.begin());
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        return SkStringPrintf("Color: 0x%08x Coverage: 0x%02x, Count: %d\n%s",
                              fColor.toBytes_RGBA(), fCoverage, fPaths.size(),
                              fHelper.dumpInfo().c_str());
    }
#endif

    const SkPMColor4f& color() const { return fColor; }
    uint8_t coverage() const { return fCoverage; }
    const SkMatrix& viewMatrix() const { return fPaths[0].fViewMatrix; }

    struct PathData {
        SkMatrix fViewMatrix;
        SkPath fPath;
        SkIRect fDevClipBounds;
        SkScalar fCapLength;
    };

    STArray<1, PathData, true> fPaths;
    Helper fHelper;
    SkPMColor4f fColor;
    uint8_t fCoverage;
    Program fCharacterization = Program::kNone;
    std::array<GrSimpleMesh*, 3> fMeshes = {};
    std::array<GrProgramInfo*, 3> fProgramInfos = {};

    using INHERITED = GrMeshDrawOp;
};

}  // namespace

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(AAHairlineOp) {
    SkMatrix viewMatrix = GrTest::TestMatrix(random);
    const SkPath& path = GrTest::TestPath(random);
    SkIRect devClipBounds;
    devClipBounds.setEmpty();
    return AAHairlineOp::Make(context, std::move(paint), viewMatrix, path,
                              GrStyle::SimpleHairline(), devClipBounds,
                              GrGetRandomStencil(random, context));
}
#endif

namespace skgpu::ganesh {

PathRenderer::CanDrawPath AAHairLinePathRenderer::onCanDrawPath(const CanDrawPathArgs& args) const {
    bool isHairline = GrIsStrokeHairlineOrEquivalent(
            args.fShape->style(), *args.fViewMatrix, nullptr);
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_aa_hairline_can_draw(
            static_cast<uint32_t>(args.fAAType),
            isHairline,
            args.fShape->style().pathEffect() != nullptr,
            args.fShape->segmentMask(),
            args.fCaps->shaderCaps()->fShaderDerivativeSupport));
}

bool AAHairLinePathRenderer::onDrawPath(const DrawPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "AAHairlinePathRenderer::onDrawPath");
    SkASSERT(args.fSurfaceDrawContext->numSamples() <= 1);
    SkPath path = args.fShape->asPath();
    GrOp::Owner op = AAHairlineOp::Make(args.fContext, std::move(args.fPaint), *args.fViewMatrix,
                                        path, args.fShape->style(), *args.fClipConservativeBounds,
                                        args.fUserStencilSettings);
    args.fSurfaceDrawContext->addDrawOp(args.fClip, std::move(op));
    return true;
}

}  // namespace skgpu::ganesh

// ============================================================================
// 4. DefaultPathRenderer.cpp
// ============================================================================

namespace {

inline bool single_pass_shape_rs(const GrStyledShape& shape) {
    return skia_rs_ganesh_ops_path_default_single_pass(
            shape.inverseFilled(), shape.style().isSimpleFill(), shape.knownToBeConvex());
}

class DefaultPathOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelperWithStencil;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkPath& path,
                            SkScalar tolerance,
                            uint8_t coverage,
                            const SkMatrix& viewMatrix,
                            bool isHairline,
                            GrAAType aaType,
                            const SkRect& devBounds,
                            const GrUserStencilSettings* stencilSettings) {
        return Helper::FactoryHelper<DefaultPathOp>(context, std::move(paint), path, tolerance,
                                                    coverage, viewMatrix, isHairline, aaType,
                                                    devBounds, stencilSettings);
    }

    const char* name() const override { return "DefaultPathOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    DefaultPathOp(GrProcessorSet* processorSet, const SkPMColor4f& color, const SkPath& path,
                  SkScalar tolerance, uint8_t coverage, const SkMatrix& viewMatrix, bool isHairline,
                  GrAAType aaType, const SkRect& devBounds,
                  const GrUserStencilSettings* stencilSettings)
            : INHERITED(ClassID())
            , fHelper(processorSet, aaType, stencilSettings)
            , fColor(color)
            , fCoverage(coverage)
            , fViewMatrix(viewMatrix)
            , fIsHairline(isHairline) {
        fPaths.emplace_back(PathData{path, tolerance});
        HasAABloat aaBloat = (aaType == GrAAType::kNone) ? HasAABloat::kNo : HasAABloat::kYes;
        this->setBounds(devBounds, aaBloat, isHairline ? IsHairline::kYes : IsHairline::kNo);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        GrProcessorAnalysisCoverage gpCoverage =
                this->coverage() == 0xFF ? GrProcessorAnalysisCoverage::kNone
                                         : GrProcessorAnalysisCoverage::kSingleChannel;
        return fHelper.finalizeProcessors(caps, clip, clampType, gpCoverage, &fColor, nullptr);
    }

private:
    uint32_t primTypeCode() const {
        bool multi = false;
        if (fIsHairline && fPaths.size() == 1) {
            auto recs = collect_path_records(fPaths[0].fPath, /*forceClose=*/false);
            multi = skia_rs_ganesh_ops_path_default_has_multiple_subpaths(recs.data(), recs.size());
        }
        return skia_rs_ganesh_ops_path_default_choose_prim_type(
                fIsHairline, static_cast<size_t>(fPaths.size()), multi);
    }

    GrPrimitiveType primType() const {
        switch (this->primTypeCode()) {
            case 1: return GrPrimitiveType::kLines;
            case 2: return GrPrimitiveType::kLineStrip;
            default: return GrPrimitiveType::kTriangles;
        }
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
        using namespace GrDefaultGeoProcFactory;
        Color color(this->color());
        Coverage coverage(this->coverage());
        LocalCoords localCoords(fHelper.usesLocalCoords() ? LocalCoords::kUsePosition_Type
                                                          : LocalCoords::kUnused_Type);
        GrGeometryProcessor* gp = GrDefaultGeoProcFactory::Make(
                arena, color, coverage, localCoords, this->viewMatrix());
        SkASSERT(gp->vertexStride() == sizeof(SkPoint));
        fProgramInfo = fHelper.createProgramInfoWithStencil(caps, arena, writeView,
                                                            usesMSAASurface,
                                                            std::move(appliedClip), dstProxyView,
                                                            gp, this->primType(),
                                                            renderPassXferBarriers, colorLoadOp);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        uint32_t ptCode = this->primTypeCode();
        bool isIndexed = (ptCode == 0 || ptCode == 1);
        FfiDefaultBuilder* builder = skia_rs_ganesh_ops_path_default_builder_new(ptCode);
        for (int i = 0; i < fPaths.size(); ++i) {
            auto recs = collect_path_records(fPaths[i].fPath, /*forceClose=*/false);
            skia_rs_ganesh_ops_path_default_builder_add_path(
                    builder, recs.data(), recs.size(), fPaths[i].fTolerance);
        }
        FfiDefaultChunks* chunks = skia_rs_ganesh_ops_path_default_builder_finish(builder);
        size_t chunkCnt = skia_rs_ganesh_ops_path_default_chunks_count(chunks);
        for (size_t c = 0; c < chunkCnt; ++c) {
            const SkPoint* srcVerts = nullptr;
            size_t vertCnt = 0;
            const uint16_t* srcIdxs = nullptr;
            size_t idxCnt = 0;
            skia_rs_ganesh_ops_path_default_chunks_get(
                    chunks, c, &srcVerts, &vertCnt, &srcIdxs, &idxCnt);
            if (vertCnt == 0 || (isIndexed && idxCnt == 0)) {
                continue;
            }
            sk_sp<const GrBuffer> vb;
            int firstVertex = 0;
            void* dstVerts = target->makeVertexSpace(sizeof(SkPoint), static_cast<int>(vertCnt),
                                                     &vb, &firstVertex);
            if (!dstVerts) {
                skia_rs_ganesh_ops_path_default_chunks_free(chunks);
                SKIA_LOG_E("Failed to allocate vertex buffer for DefaultPathRenderer");
                return false;
            }
            memcpy(dstVerts, srcVerts, vertCnt * sizeof(SkPoint));

            GrSimpleMesh* mesh = target->allocMesh();
            if (isIndexed) {
                sk_sp<const GrBuffer> ib;
                int firstIndex = 0;
                uint16_t* dstIdxs =
                        target->makeIndexSpace(static_cast<int>(idxCnt), &ib, &firstIndex);
                if (!dstIdxs) {
                    skia_rs_ganesh_ops_path_default_chunks_free(chunks);
                    SKIA_LOG_E("Failed to allocate index buffer for DefaultPathRenderer");
                    return false;
                }
                memcpy(dstIdxs, srcIdxs, idxCnt * sizeof(uint16_t));
                mesh->setIndexed(std::move(ib), static_cast<int>(idxCnt), firstIndex, 0,
                                 static_cast<int>(vertCnt) - 1, GrPrimitiveRestart::kNo,
                                 std::move(vb), firstVertex);
            } else {
                mesh->set(std::move(vb), static_cast<int>(vertCnt), firstVertex);
            }
            fMeshes.push_back(mesh);
        }
        skia_rs_ganesh_ops_path_default_chunks_free(chunks);
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (fMeshes.empty()) {
            return true;
        }
        if (!fProgramInfo) {
            this->createProgramInfo(flushState);
            if (!fProgramInfo) {
                return false;
            }
        }
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(fProgramInfo->geomProc(), nullptr, fProgramInfo->pipeline());
        for (int i = 0; i < fMeshes.size(); ++i) {
            if (!flushState->drawMesh(*fMeshes[i])) {
                return false;
            }
        }
        return true;
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        DefaultPathOp* that = t->cast<DefaultPathOp>();
        bool helperCompat = fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds());
        float ma[9], mb[9];
        this->viewMatrix().get9(ma);
        that->viewMatrix().get9(mb);
        if (!skia_rs_ganesh_ops_path_default_can_combine(
                    helperCompat, this->color().vec(), that->color().vec(),
                    this->coverage(), that->coverage(), ma, mb,
                    this->isHairline(), that->isHairline())) {
            return CombineResult::kCannotCombine;
        }
        fPaths.push_back_n(that->fPaths.size(), that->fPaths.begin());
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string = SkStringPrintf("Color: 0x%08x Count: %d\n",
                                         fColor.toBytes_RGBA(), fPaths.size());
        for (const auto& path : fPaths) {
            string.appendf("Tolerance: %.2f\n", path.fTolerance);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    const SkPMColor4f& color() const { return fColor; }
    uint8_t coverage() const { return fCoverage; }
    const SkMatrix& viewMatrix() const { return fViewMatrix; }
    bool isHairline() const { return fIsHairline; }

    struct PathData {
        SkPath fPath;
        SkScalar fTolerance;
    };

    STArray<1, PathData, true> fPaths;
    Helper fHelper;
    SkPMColor4f fColor;
    uint8_t fCoverage;
    SkMatrix fViewMatrix;
    bool fIsHairline;
    SkTDArray<GrSimpleMesh*> fMeshes;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

}  // namespace

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(DefaultPathOp) {
    SkMatrix viewMatrix = GrTest::TestMatrix(random);
    GrStyle style(SkStrokeRec::kHairline_InitStyle);
    const SkPath& path = GrTest::TestPath(random);
    SkRect bounds = path.getBounds();
    SkScalar tol = GrPathUtils::kDefaultTolerance;
    SkScalar srcSpaceTol = GrPathUtils::scaleToleranceToSrc(tol, viewMatrix, bounds);
    viewMatrix.mapRect(&bounds);
    uint8_t coverage = GrTest::RandomCoverage(random);
    GrAAType aaType = GrAAType::kNone;
    if (numSamples > 1 && random->nextBool()) {
        aaType = GrAAType::kMSAA;
    }
    return DefaultPathOp::Make(context, std::move(paint), path, srcSpaceTol, coverage, viewMatrix,
                               true, aaType, bounds, GrGetRandomStencil(random, context));
}
#endif

namespace skgpu::ganesh {

static const GrUserStencilSettings* resolve_default_stencil(
        uint32_t code, const GrUserStencilSettings& userStencilSettings) {
    switch (code) {
        case 1: return &gDirectToStencil;
        case 2: return &gEOStencilPass;
        case 3: return &gEOColorPass;
        case 4: return &gInvEOColorPass;
        case 5: return &gWindStencilPass;
        case 6: return &gWindColorPass;
        case 7: return &gInvWindColorPass;
        default: return &userStencilSettings;
    }
}

bool DefaultPathRenderer::internalDrawPath(SurfaceDrawContext* sdc,
                                           GrPaint&& paint,
                                           GrAAType aaType,
                                           const GrUserStencilSettings& userStencilSettings,
                                           const GrClip* clip,
                                           const SkMatrix& viewMatrix,
                                           const GrStyledShape& shape,
                                           bool stencilOnly) {
    auto context = sdc->recordingContext();
    SkASSERT(GrAAType::kCoverage != aaType);
    SkPath path = shape.asPath();

    SkScalar hairlineCoverage = 1.0f;
    bool isHairline = GrIsStrokeHairlineOrEquivalent(shape.style(), viewMatrix, &hairlineCoverage);
    SkASSERT(isHairline || shape.style().isSimpleFill());

    FfiDefaultPassPlan plan;
    skia_rs_ganesh_ops_path_default_plan_draw(
            isHairline, hairlineCoverage, single_pass_shape_rs(shape),
            static_cast<uint32_t>(path.getFillType()), stencilOnly, &plan);

    SkScalar tol = GrPathUtils::kDefaultTolerance;
    SkScalar srcSpaceTol = GrPathUtils::scaleToleranceToSrc(tol, viewMatrix, path.getBounds());
    SkRect devBounds;
    GetPathDevBounds(path, sdc->asRenderTargetProxy()->backingStoreDimensions(),
                     viewMatrix, &devBounds);

    for (int p = 0; p < plan.pass_count; ++p) {
        const GrUserStencilSettings* passStencil =
                resolve_default_stencil(plan.passes[p], userStencilSettings);
        if (plan.last_pass_is_bounds && (p == plan.pass_count - 1)) {
            SkRect pathBounds = path.getBounds();
            float vm9[9], outView9[9], outLocal9[9];
            viewMatrix.get9(vm9);
            SkRect bounds;
            if (!skia_rs_ganesh_ops_path_default_cover_geom(
                        &pathBounds, &devBounds, vm9, plan.reverse,
                        &bounds, outView9, outLocal9)) {
                return false;
            }
            SkMatrix viewM, localMatrix;
            viewM.set9(outView9);
            localMatrix.set9(outLocal9);
            assert_alive(paint);
            sdc->stencilRect(clip, passStencil, std::move(paint),
                             GrAA(aaType == GrAAType::kMSAA), viewM, bounds, &localMatrix);
        } else {
            bool stencilPass = stencilOnly || plan.pass_count > 1;
            GrOp::Owner op;
            if (stencilPass) {
                GrPaint stencilPaint;
                stencilPaint.setXPFactory(GrDisableColorXPFactory::Get());
                op = DefaultPathOp::Make(context, std::move(stencilPaint), path, srcSpaceTol,
                                         plan.new_coverage, viewMatrix, isHairline, aaType,
                                         devBounds, passStencil);
            } else {
                assert_alive(paint);
                op = DefaultPathOp::Make(context, std::move(paint), path, srcSpaceTol,
                                         plan.new_coverage, viewMatrix, isHairline, aaType,
                                         devBounds, passStencil);
            }
            sdc->addDrawOp(clip, std::move(op));
        }
    }
    return true;
}

PathRenderer::StencilSupport DefaultPathRenderer::onGetStencilSupport(
        const GrStyledShape& shape) const {
    return static_cast<StencilSupport>(
            skia_rs_ganesh_ops_path_default_stencil_support(single_pass_shape_rs(shape)));
}

PathRenderer::CanDrawPath DefaultPathRenderer::onCanDrawPath(const CanDrawPathArgs& args) const {
    bool isHairline = GrIsStrokeHairlineOrEquivalent(
            args.fShape->style(), *args.fViewMatrix, nullptr);
    bool singlePass = single_pass_shape_rs(*args.fShape);
    bool canStencil = args.fProxy->canUseStencil(*args.fCaps);
    int verbCount = args.fShape->asPath().countVerbs();
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_default_can_draw(
            singlePass,
            isHairline,
            canStencil,
            static_cast<uint32_t>(args.fAAType),
            args.fShape->style().isSimpleFill(),
            args.fCaps->avoidLineDraws(),
            verbCount));
}

bool DefaultPathRenderer::onDrawPath(const DrawPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "DefaultPathRenderer::onDrawPath");
    GrAAType aaType = (GrAAType::kNone != args.fAAType) ? GrAAType::kMSAA : GrAAType::kNone;
    return this->internalDrawPath(
            args.fSurfaceDrawContext, std::move(args.fPaint), aaType, *args.fUserStencilSettings,
            args.fClip, *args.fViewMatrix, *args.fShape, false);
}

void DefaultPathRenderer::onStencilPath(const StencilPathArgs& args) {
    GR_AUDIT_TRAIL_AUTO_FRAME(args.fContext->priv().auditTrail(),
                              "DefaultPathRenderer::onStencilPath");
    SkASSERT(!args.fShape->inverseFilled());
    GrPaint paint;
    paint.setXPFactory(GrDisableColorXPFactory::Get());
    auto aaType = (GrAA::kYes == args.fDoStencilMSAA) ? GrAAType::kMSAA : GrAAType::kNone;
    this->internalDrawPath(
            args.fSurfaceDrawContext, std::move(paint), aaType, GrUserStencilSettings::kUnused,
            args.fClip, *args.fViewMatrix, *args.fShape, true);
}

}  // namespace skgpu::ganesh
