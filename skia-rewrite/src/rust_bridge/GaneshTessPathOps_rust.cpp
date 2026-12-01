/*
 * Safe Rust bridge for Phase 4A.10 (`skia-rs-ganesh-ops-path`):
 *   - src/gpu/ganesh/ops/PathInnerTriangulateOp.cpp
 *   - src/gpu/ganesh/ops/PathStencilCoverOp.cpp
 *   - src/gpu/ganesh/ops/PathTessellateOp.cpp
 *   - src/gpu/ganesh/ops/StrokeTessellateOp.cpp
 *   - src/gpu/ganesh/ops/TessellationPathRenderer.cpp
 */

#include "src/gpu/ganesh/ops/PathInnerTriangulateOp.h"
#include "src/gpu/ganesh/ops/PathStencilCoverOp.h"
#include "src/gpu/ganesh/ops/PathTessellateOp.h"
#include "src/gpu/ganesh/ops/StrokeTessellateOp.h"
#include "src/gpu/ganesh/ops/TessellationPathRenderer.h"

#include "include/core/SkColor.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathTypes.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkStrokeRec.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/private/SkAlignedStorage.h"
#include "include/private/SkAssert.h"
#include "include/private/SkLog.h"
#include "include/private/SkOnce.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkSLTypeShared.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClip.h"
#include "src/gpu/ganesh/GrEagerVertexAllocator.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrDisableColorXP.h"
#include "src/gpu/ganesh/geometry/GrStyledShape.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/ganesh/ops/FillPathFlags.h"
#include "src/gpu/ganesh/ops/GrOp.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.h"
#include "src/gpu/ganesh/tessellate/GrPathTessellationShader.h"
#include "src/gpu/ganesh/tessellate/GrStrokeTessellationShader.h"
#include "src/gpu/ganesh/tessellate/PathTessellator.h"
#include "src/gpu/tessellate/AffineMatrix.h"
#include "src/gpu/tessellate/MiddleOutPolygonTriangulator.h"
#include "src/gpu/tessellate/Tessellation.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <tuple>
#include <utility>

using namespace skia_private;

namespace {

struct FfiOwnedString;

struct FfiChopPathCheckResult {
    uint32_t action;  // 0 = AllowedNoChop, 1 = AllowedPreChop, 2 = Disallowed
    SkRect viewport;
};

struct FfiInnerTriangulatePlan {
    bool needs_stencil_pipeline;
    bool wireframe_pipeline;
    bool needs_fill_pipeline;
    bool stencil_curves;
    uint32_t fan_pass;
    bool cover_hulls;
};

struct FfiTessCombineResult {
    bool can_merge;
    int32_t merged_verb_cnt;
    uint32_t merged_patch_attribs;
};

}  // namespace

extern "C" {

const char* skia_rs_ganesh_ops_path_string_data(const FfiOwnedString* s);
void skia_rs_ganesh_ops_path_string_free(FfiOwnedString* s);

bool skia_rs_ganesh_ops_path_tess_is_supported(
        bool avoid_stencil_buffers, bool draw_instanced_support, bool disable_tess_pr);

uint32_t skia_rs_ganesh_ops_path_tess_stencil_support(
        bool is_simple_fill, bool inverse_filled, bool known_to_be_convex);

void skia_rs_ganesh_ops_path_tess_check_chop(
        const float* view_m9, const SkRect* shape_bounds, bool is_simple_fill,
        uint32_t segment_mask, const SkIRect* clip_bounds,
        bool stroke_is_hairline, uint32_t stroke_join, float stroke_miter,
        uint32_t stroke_cap, float stroke_inflation_radius, FfiChopPathCheckResult* out_res);

uint32_t skia_rs_ganesh_ops_path_tess_can_draw(
        uint32_t aa_type, bool has_path_effect, const float* view_m9,
        uint32_t stroke_style, float stroke_width, bool stroke_is_hairline,
        uint32_t stroke_join, float stroke_miter, uint32_t stroke_cap,
        float stroke_inflation_radius, bool can_use_stencil, bool is_simple_fill,
        bool inverse_filled, bool known_to_be_convex, bool has_user_stencil_settings,
        const SkRect* shape_bounds, uint32_t segment_mask, const SkIRect* clip_bounds);

bool skia_rs_ganesh_ops_path_tess_use_inner_triangulate(
        int32_t num_verbs, bool is_inverse_fill, const SkRect* draw_bounds,
        const SkIRect* clip_bounds);

bool skia_rs_ganesh_ops_path_tess_stencil_needs_prechop(const SkRect* path_dev_bounds);

void skia_rs_ganesh_ops_path_inner_triangulate_plan(
        uint32_t path_flags, bool is_linear, bool has_fan_polys,
        bool has_stencil_clip, uint32_t fill_type, FfiInnerTriangulatePlan* out_plan);

void skia_rs_ganesh_ops_path_hull_shader_sksl(
        bool infinity_support, bool vertex_id_support,
        FfiOwnedString** out_helper_fns, FfiOwnedString** out_vertex_body);

FfiOwnedString* skia_rs_ganesh_ops_path_bbox_shader_vertex_sksl(bool vertex_id_support);

bool skia_rs_ganesh_ops_path_stencil_cover_use_fan(
        int32_t total_combined_verb_cnt, const SkRect* bounds);

bool skia_rs_ganesh_ops_path_stencil_cover_max_fan_tris(
        int32_t total_combined_verb_cnt, int32_t* out_max_tris);

void skia_rs_ganesh_ops_path_stencil_cover_pack_bbox(
        const float* path_m9, const SkRect* path_bounds, bool is_inverse_fill,
        const SkRect* rt_bounds, float* out_floats10);

void skia_rs_ganesh_ops_path_tess_op_combine(
        uint32_t aa_a, uint32_t aa_b, bool stencil_eq, bool processors_eq,
        const float* shader_mat_a9, const float* shader_mat_b9,
        int32_t verb_cnt_a, int32_t verb_cnt_b,
        uint32_t patch_attribs_a, uint32_t patch_attribs_b,
        const float* color_a, const float* color_b, FfiTessCombineResult* out_res);

void skia_rs_ganesh_ops_path_stroke_op_bounds(
        const SkRect* path_bounds, const float* view_m9, bool is_hairline,
        uint32_t join, float miter, uint32_t cap, float inflation_radius, SkRect* out_bounds);

void skia_rs_ganesh_ops_path_stroke_op_combine(
        bool needs_stencil_a, bool needs_stencil_b,
        const float* view_mat_a9, const float* view_mat_b9,
        uint32_t aa_a, uint32_t aa_b, bool processors_eq,
        bool is_hairline_a, bool is_hairline_b, bool strokes_equal,
        int32_t verb_cnt_a, int32_t verb_cnt_b,
        uint32_t patch_attribs_a, uint32_t patch_attribs_b,
        const float* color_a, const float* color_b, FfiTessCombineResult* out_res);

}  // extern "C"

// ============================================================================
// 1. PathInnerTriangulateOp.cpp
// ============================================================================

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)

namespace skgpu::ganesh {

namespace {

class HullShader : public GrPathTessellationShader {
public:
    HullShader(const SkMatrix& viewMatrix, SkPMColor4f color, const GrShaderCaps& shaderCaps)
            : GrPathTessellationShader(kTessellate_HullShader_ClassID,
                                       GrPrimitiveType::kTriangleStrip,
                                       viewMatrix,
                                       color,
                                       PatchAttribs::kNone) {
        fInstanceAttribs.emplace_back("p01", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
        fInstanceAttribs.emplace_back("p23", kFloat4_GrVertexAttribType, SkSLType::kFloat4);
        if (!shaderCaps.fInfinitySupport) {
            fInstanceAttribs.emplace_back("curveType", kFloat_GrVertexAttribType, SkSLType::kFloat);
        }
        this->setInstanceAttributesWithImplicitOffsets(fInstanceAttribs.data(),
                                                       fInstanceAttribs.size());
        SkASSERT(fInstanceAttribs.size() <= kMaxInstanceAttribCount);

        if (!shaderCaps.fVertexIDSupport) {
            constexpr static Attribute kVertexIdxAttrib("vertexidx", kFloat_GrVertexAttribType,
                                                        SkSLType::kFloat);
            this->setVertexAttributesWithImplicitOffsets(&kVertexIdxAttrib, 1);
        }
    }

private:
    const char* name() const final { return "tessellate_HullShader"; }
    void addToKey(const GrShaderCaps&, KeyBuilder*) const final {}
    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const final;

    constexpr static int kMaxInstanceAttribCount = 3;
    STArray<kMaxInstanceAttribCount, Attribute> fInstanceAttribs;
};

std::unique_ptr<GrGeometryProcessor::ProgramImpl> HullShader::makeProgramImpl(
        const GrShaderCaps&) const {
    class Impl : public GrPathTessellationShader::Impl {
        void emitVertexCode(const GrShaderCaps& shaderCaps,
                            const GrPathTessellationShader&,
                            GrGLSLVertexBuilder* v,
                            GrGLSLVaryingHandler*,
                            GrGPArgs* gpArgs) override {
            FfiOwnedString* helperFns = nullptr;
            FfiOwnedString* vertexBody = nullptr;
            skia_rs_ganesh_ops_path_hull_shader_sksl(
                    shaderCaps.fInfinitySupport, shaderCaps.fVertexIDSupport,
                    &helperFns, &vertexBody);
            v->insertFunction(skia_rs_ganesh_ops_path_string_data(helperFns));
            v->codeAppend(skia_rs_ganesh_ops_path_string_data(vertexBody));
            skia_rs_ganesh_ops_path_string_free(helperFns);
            skia_rs_ganesh_ops_path_string_free(vertexBody);

            gpArgs->fLocalCoordVar.set(SkSLType::kFloat2, "localcoord");
            gpArgs->fPositionVar.set(SkSLType::kFloat2, "vertexpos");
        }
    };
    return std::make_unique<Impl>();
}

}  // namespace

void PathInnerTriangulateOp::visitProxies(const GrVisitProxyFunc& func) const {
    if (fPipelineForFills) {
        fPipelineForFills->visitProxies(func);
    } else {
        fProcessors.visitProxies(func);
    }
}

GrDrawOp::FixedFunctionFlags PathInnerTriangulateOp::fixedFunctionFlags() const {
    auto flags = FixedFunctionFlags::kUsesStencil;
    if (GrAAType::kNone != fAAType) {
        flags |= FixedFunctionFlags::kUsesHWAA;
    }
    return flags;
}

GrProcessorSet::Analysis PathInnerTriangulateOp::finalize(const GrCaps& caps,
                                                          const GrAppliedClip* clip,
                                                          GrClampType clampType) {
    return fProcessors.finalize(fColor, GrProcessorAnalysisCoverage::kNone, clip, nullptr, caps,
                                clampType, &fColor);
}

void PathInnerTriangulateOp::pushFanStencilProgram(const GrTessellationShader::ProgramArgs& args,
                                                   const GrPipeline* pipelineForStencils,
                                                   const GrUserStencilSettings* stencil) {
    SkASSERT(pipelineForStencils);
    auto shader = GrPathTessellationShader::MakeSimpleTriangleShader(args.fArena, fViewMatrix,
                                                                     SK_PMColor4fTRANSPARENT);
    fFanPrograms.push_back(GrTessellationShader::MakeProgram(args, shader, pipelineForStencils,
                                                             stencil));
}

void PathInnerTriangulateOp::pushFanFillProgram(const GrTessellationShader::ProgramArgs& args,
                                                const GrUserStencilSettings* stencil) {
    SkASSERT(fPipelineForFills);
    auto shader = GrPathTessellationShader::MakeSimpleTriangleShader(args.fArena, fViewMatrix,
                                                                     fColor);
    fFanPrograms.push_back(GrTessellationShader::MakeProgram(args, shader, fPipelineForFills,
                                                             stencil));
}

void PathInnerTriangulateOp::prePreparePrograms(const GrTessellationShader::ProgramArgs& args,
                                                GrAppliedClip&& appliedClip) {
    SkASSERT(!fFanTriangulator);
    SkASSERT(!fFanPolys);
    SkASSERT(!fPipelineForFills);
    SkASSERT(!fTessellator);
    SkASSERT(!fStencilCurvesProgram);
    SkASSERT(fFanPrograms.empty());
    SkASSERT(!fCoverHullsProgram);

    if (fPath.countVerbs() <= 0) {
        return;
    }

    bool isLinear;
    fFanTriangulator = args.fArena->make<GrInnerFanTriangulator>(fPath, args.fArena);
    bool success = false;
    std::tie(fFanPolys, success) = fFanTriangulator->pathToPolys(&fFanBreadcrumbs, &isLinear);
    if (!success) {
        return;
    }

    const GrPipeline* pipelineForStencils = nullptr;
    bool hasStencilClip = false;

    // Pre-query with has_stencil_clip=false to decide pipeline creation, then finalize plan.
    FfiInnerTriangulatePlan initPlan{};
    skia_rs_ganesh_ops_path_inner_triangulate_plan(
            static_cast<uint32_t>(fPathFlags), isLinear, fFanPolys != nullptr,
            false, static_cast<uint32_t>(fPath.getFillType()), &initPlan);

    if (initPlan.needs_stencil_pipeline) {
        auto pipelineFlags = initPlan.wireframe_pipeline ? GrPipeline::InputFlags::kWireframe
                                                         : GrPipeline::InputFlags::kNone;
        pipelineForStencils = GrPathTessellationShader::MakeStencilOnlyPipeline(
                args, fAAType, appliedClip.hardClip(), pipelineFlags);
    }

    if (initPlan.needs_fill_pipeline) {
        fPipelineForFills = GrTessellationShader::MakePipeline(args, fAAType,
                                                               std::move(appliedClip),
                                                               std::move(fProcessors));
        hasStencilClip = fPipelineForFills->hasStencilClip();
    }

    FfiInnerTriangulatePlan plan{};
    skia_rs_ganesh_ops_path_inner_triangulate_plan(
            static_cast<uint32_t>(fPathFlags), isLinear, fFanPolys != nullptr,
            hasStencilClip, static_cast<uint32_t>(fPath.getFillType()), &plan);

    if (plan.stencil_curves) {
        fTessellator = PathCurveTessellator::Make(args.fArena,
                                                  args.fCaps->shaderCaps()->fInfinitySupport);
        auto* tessShader = GrPathTessellationShader::Make(*args.fCaps->shaderCaps(),
                                                          args.fArena,
                                                          fViewMatrix,
                                                          SK_PMColor4fTRANSPARENT,
                                                          fTessellator->patchAttribs());
        const GrUserStencilSettings* stencilPathSettings =
                GrPathTessellationShader::StencilPathSettings(GrFillRuleForSkPath(fPath));
        fStencilCurvesProgram = GrTessellationShader::MakeProgram(args,
                                                                  tessShader,
                                                                  pipelineForStencils,
                                                                  stencilPathSettings);
    }

    constexpr static GrUserStencilSettings kFillOrIncrDecrStencil(
        GrUserStencilSettings::StaticInitSeparate<
            0x0000, 0x0000, GrUserStencilTest::kEqual, GrUserStencilTest::kEqual,
            0xffff, 0xffff, GrUserStencilOp::kKeep, GrUserStencilOp::kKeep,
            GrUserStencilOp::kIncWrap, GrUserStencilOp::kDecWrap, 0xffff, 0xffff>());
    constexpr static GrUserStencilSettings kFillOrInvertStencil(
        GrUserStencilSettings::StaticInit<
            0x0000, GrUserStencilTest::kEqual, 0xffff,
            GrUserStencilOp::kKeep, GrUserStencilOp::kZero, 0xffff>());
    constexpr static GrUserStencilSettings kFillIfZeroAndInClip(
        GrUserStencilSettings::StaticInit<
            0x0000, GrUserStencilTest::kEqualIfInClip, 0xffff,
            GrUserStencilOp::kKeep, GrUserStencilOp::kKeep, 0xffff>());
    constexpr static GrUserStencilSettings kIncrDecrStencilIfNonzero(
        GrUserStencilSettings::StaticInitSeparate<
            0x0000, 0x0000, GrUserStencilTest::kNotEqual, GrUserStencilTest::kNotEqual,
            0xffff, 0xffff, GrUserStencilOp::kIncWrap, GrUserStencilOp::kDecWrap,
            GrUserStencilOp::kKeep, GrUserStencilOp::kKeep, 0xffff, 0xffff>());
    constexpr static GrUserStencilSettings kInvertStencilIfNonZero(
        GrUserStencilSettings::StaticInit<
            0x0000, GrUserStencilTest::kNotEqual, 0xffff,
            GrUserStencilOp::kZero, GrUserStencilOp::kKeep, 0xffff>());

    switch (plan.fan_pass) {
        case 0:
            break;
        case 1: {
            const GrUserStencilSettings* s =
                    GrPathTessellationShader::StencilPathSettings(GrFillRuleForSkPath(fPath));
            this->pushFanStencilProgram(args, pipelineForStencils, s);
            break;
        }
        case 2: {
            const GrUserStencilSettings* s =
                    GrPathTessellationShader::StencilPathSettings(GrFillRuleForSkPath(fPath));
            this->pushFanStencilProgram(args, pipelineForStencils, s);
            this->pushFanFillProgram(args,
                                     GrPathTessellationShader::TestAndResetStencilSettings());
            break;
        }
        case 3:
            this->pushFanFillProgram(args, &GrUserStencilSettings::kUnused);
            break;
        case 4:
            this->pushFanFillProgram(args, &kFillOrIncrDecrStencil);
            break;
        case 5:
            this->pushFanFillProgram(args, &kFillOrInvertStencil);
            break;
        case 6:
            this->pushFanFillProgram(args, &kFillIfZeroAndInClip);
            this->pushFanStencilProgram(args, pipelineForStencils, &kIncrDecrStencilIfNonzero);
            break;
        case 7:
            this->pushFanFillProgram(args, &kFillIfZeroAndInClip);
            this->pushFanStencilProgram(args, pipelineForStencils, &kInvertStencilIfNonZero);
            break;
        default:
            break;
    }

    if (plan.cover_hulls) {
        SkASSERT(fTessellator);
        auto* hullShader = args.fArena->make<HullShader>(fViewMatrix, fColor,
                                                         *args.fCaps->shaderCaps());
        fCoverHullsProgram = GrTessellationShader::MakeProgram(
                args, hullShader, fPipelineForFills,
                GrPathTessellationShader::TestAndResetStencilSettings());
    }
}

void PathInnerTriangulateOp::onPrePrepare(GrRecordingContext* context,
                                          const GrSurfaceProxyView& writeView,
                                          GrAppliedClip* clip,
                                          const GrDstProxyView& dstProxyView,
                                          GrXferBarrierFlags renderPassXferBarriers,
                                          GrLoadOp colorLoadOp) {
    bool usesMSAASurface = writeView.asRenderTargetProxy()->numSamples() > 1;
    this->prePreparePrograms({context->priv().recordTimeAllocator(), writeView, usesMSAASurface,
                             &dstProxyView, renderPassXferBarriers, colorLoadOp,
                             context->priv().caps()},
                             (clip) ? std::move(*clip) : GrAppliedClip::Disabled());
    if (fStencilCurvesProgram) {
        context->priv().recordProgramInfo(fStencilCurvesProgram);
    }
    for (const GrProgramInfo* fanProgram : fFanPrograms) {
        context->priv().recordProgramInfo(fanProgram);
    }
    if (fCoverHullsProgram) {
        context->priv().recordProgramInfo(fCoverHullsProgram);
    }
}

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gHullVertexBufferKey);

bool PathInnerTriangulateOp::onPrepare(GrOpFlushState* flushState) {
    const GrCaps& caps = flushState->caps();
    if (!fFanTriangulator) {
        this->prePreparePrograms({flushState->allocator(), flushState->writeView(),
                                 flushState->usesMSAASurface(), &flushState->dstProxyView(),
                                 flushState->renderPassBarriers(), flushState->colorLoadOp(),
                                 &caps}, flushState->detachAppliedClip());
        if (!fFanTriangulator) {
            return true;
        }
    }

    if (fFanPolys) {
        GrEagerDynamicVertexAllocator alloc(flushState, &fFanBuffer, &fBaseFanVertex);
        if (!fFanTriangulator->polysToTriangles(fFanPolys, &alloc, &fFanBreadcrumbs,
                                                &fFanVertexCount)) {
            return false;
        }
    }

    if (fTessellator) {
        auto tessShader = &fStencilCurvesProgram->geomProc().cast<GrPathTessellationShader>();
        if (!fTessellator->prepareWithTriangles(flushState,
                                                tessShader->viewMatrix(),
                                                &fFanBreadcrumbs,
                                                {SkMatrix::I(), fPath, SK_PMColor4fTRANSPARENT},
                                                fPath.countVerbs())) {
            return false;
        }
    }

    if (!caps.shaderCaps()->fVertexIDSupport) {
        constexpr static float kStripOrderIDs[4] = {0, 1, 3, 2};
        SKGPU_DEFINE_STATIC_UNIQUE_KEY(gHullVertexBufferKey);
        fHullVertexBufferIfNoIDSupport = flushState->resourceProvider()->findOrMakeStaticBuffer(
                GrGpuBufferType::kVertex, sizeof(kStripOrderIDs), kStripOrderIDs,
                gHullVertexBufferKey);
    }
    return true;
}

bool PathInnerTriangulateOp::onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) {
    if (fCoverHullsProgram &&
        fCoverHullsProgram->geomProc().hasVertexAttributes() &&
        !fHullVertexBufferIfNoIDSupport) {
        return false;
    }
    if (fStencilCurvesProgram) {
        SkASSERT(fTessellator);
        flushState->bindPipelineAndScissorClip(*fStencilCurvesProgram, this->bounds());
        if (!fTessellator->draw(flushState)) {
            return false;
        }
    }
    if (fFanBuffer) {
        for (const GrProgramInfo* fanProgram : fFanPrograms) {
            flushState->bindPipelineAndScissorClip(*fanProgram, this->bounds());
            flushState->bindTextures(fanProgram->geomProc(), nullptr, fanProgram->pipeline());
            flushState->bindBuffers(nullptr, nullptr, fFanBuffer);
            if (!flushState->draw(fFanVertexCount, fBaseFanVertex)) {
                return false;
            }
        }
    }
    if (fCoverHullsProgram) {
        SkASSERT(fTessellator);
        flushState->bindPipelineAndScissorClip(*fCoverHullsProgram, this->bounds());
        flushState->bindTextures(fCoverHullsProgram->geomProc(), nullptr, *fPipelineForFills);
        if (!fTessellator->drawHullInstances(flushState, fHullVertexBufferIfNoIDSupport)) {
            return false;
        }
    }
    return true;
}

}  // namespace skgpu::ganesh

#endif  // SK_ENABLE_OPTIMIZE_SIZE

// ============================================================================
// 2. PathStencilCoverOp.cpp
// ============================================================================

namespace {

class BoundingBoxShader : public GrGeometryProcessor {
public:
    BoundingBoxShader(SkPMColor4f color, const GrShaderCaps& shaderCaps)
            : GrGeometryProcessor(kTessellate_BoundingBoxShader_ClassID)
            , fColor(color) {
        if (!shaderCaps.fVertexIDSupport) {
            constexpr static Attribute kUnitCoordAttrib("unitCoord", kFloat2_GrVertexAttribType,
                                                        SkSLType::kFloat2);
            this->setVertexAttributesWithImplicitOffsets(&kUnitCoordAttrib, 1);
        }
        constexpr static Attribute kInstanceAttribs[] = {
            {"matrix2d", kFloat4_GrVertexAttribType, SkSLType::kFloat4},
            {"translate", kFloat2_GrVertexAttribType, SkSLType::kFloat2},
            {"pathBounds", kFloat4_GrVertexAttribType, SkSLType::kFloat4}
        };
        this->setInstanceAttributesWithImplicitOffsets(kInstanceAttribs,
                                                       std::size(kInstanceAttribs));
    }

private:
    const char* name() const final { return "tessellate_BoundingBoxShader"; }
    void addToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const final {}
    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const final;

    const SkPMColor4f fColor;
};

std::unique_ptr<GrGeometryProcessor::ProgramImpl> BoundingBoxShader::makeProgramImpl(
        const GrShaderCaps&) const {
    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps&,
                     const GrGeometryProcessor& gp) override {
            const SkPMColor4f& color = gp.cast<BoundingBoxShader>().fColor;
            pdman.set4f(fColorUniform, color.fR, color.fG, color.fB, color.fA);
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) final {
            args.fVaryingHandler->emitAttributes(args.fGeomProc);
            FfiOwnedString* vertSksl = skia_rs_ganesh_ops_path_bbox_shader_vertex_sksl(
                    args.fShaderCaps->fVertexIDSupport);
            args.fVertBuilder->codeAppend(skia_rs_ganesh_ops_path_string_data(vertSksl));
            skia_rs_ganesh_ops_path_string_free(vertSksl);

            gpArgs->fLocalCoordVar.set(SkSLType::kFloat2, "localcoord");
            gpArgs->fPositionVar.set(SkSLType::kFloat2, "vertexpos");

            const char* color;
            fColorUniform = args.fUniformHandler->addUniform(nullptr, kFragment_GrShaderFlag,
                                                             SkSLType::kHalf4, "color", &color);
            args.fFragBuilder->codeAppendf("half4 %s = %s;", args.fOutputColor, color);
            args.fFragBuilder->codeAppendf("const half4 %s = half4(1);", args.fOutputCoverage);
        }

        GrGLSLUniformHandler::UniformHandle fColorUniform;
    };
    return std::make_unique<Impl>();
}

}  // namespace

namespace skgpu::ganesh {

void PathStencilCoverOp::visitProxies(const GrVisitProxyFunc& func) const {
    if (fCoverBBoxProgram) {
        fCoverBBoxProgram->pipeline().visitProxies(func);
    } else {
        fProcessors.visitProxies(func);
    }
}

GrDrawOp::FixedFunctionFlags PathStencilCoverOp::fixedFunctionFlags() const {
    auto flags = FixedFunctionFlags::kUsesStencil;
    if (fAAType != GrAAType::kNone) {
        flags |= FixedFunctionFlags::kUsesHWAA;
    }
    return flags;
}

GrProcessorSet::Analysis PathStencilCoverOp::finalize(const GrCaps& caps,
                                                      const GrAppliedClip* clip,
                                                      GrClampType clampType) {
    return fProcessors.finalize(fColor, GrProcessorAnalysisCoverage::kNone, clip, nullptr, caps,
                                clampType, &fColor);
}

void PathStencilCoverOp::prePreparePrograms(const GrTessellationShader::ProgramArgs& args,
                                            GrAppliedClip&& appliedClip) {
    SkASSERT(!fTessellator);
    SkASSERT(!fStencilFanProgram);
    SkASSERT(!fStencilPathProgram);
    SkASSERT(!fCoverBBoxProgram);

    const SkMatrix& shaderMatrix = SkMatrix::I();
    auto pipelineFlags = (fPathFlags & FillPathFlags::kWireframe)
            ? GrPipeline::InputFlags::kWireframe
            : GrPipeline::InputFlags::kNone;
    const GrPipeline* stencilPipeline = GrPathTessellationShader::MakeStencilOnlyPipeline(
            args, fAAType, appliedClip.hardClip(), pipelineFlags);
    const GrUserStencilSettings* stencilSettings = GrPathTessellationShader::StencilPathSettings(
            GrFillRuleForPathFillType(this->pathFillType()));

    SkRect opBounds = this->bounds();
    if (skia_rs_ganesh_ops_path_stencil_cover_use_fan(fTotalCombinedPathVerbCnt, &opBounds)) {
        auto shader = GrPathTessellationShader::MakeSimpleTriangleShader(args.fArena,
                                                                         shaderMatrix,
                                                                         SK_PMColor4fTRANSPARENT);
        fStencilFanProgram = GrTessellationShader::MakeProgram(args, shader, stencilPipeline,
                                                               stencilSettings);
        fTessellator = PathCurveTessellator::Make(args.fArena,
                                                  args.fCaps->shaderCaps()->fInfinitySupport);
    } else {
        fTessellator = PathWedgeTessellator::Make(args.fArena,
                                                  args.fCaps->shaderCaps()->fInfinitySupport);
    }
    auto* tessShader = GrPathTessellationShader::Make(*args.fCaps->shaderCaps(),
                                                      args.fArena,
                                                      shaderMatrix,
                                                      SK_PMColor4fTRANSPARENT,
                                                      fTessellator->patchAttribs());
    fStencilPathProgram = GrTessellationShader::MakeProgram(args, tessShader, stencilPipeline,
                                                            stencilSettings);

    if (!(fPathFlags & FillPathFlags::kStencilOnly)) {
        auto* bboxShader = args.fArena->make<BoundingBoxShader>(fColor, *args.fCaps->shaderCaps());
        auto* bboxPipeline = GrTessellationShader::MakePipeline(args, fAAType,
                                                                std::move(appliedClip),
                                                                std::move(fProcessors));
        auto* bboxStencil = GrPathTessellationShader::TestAndResetStencilSettings(
                SkPathFillType_IsInverse(this->pathFillType()));
        fCoverBBoxProgram = GrSimpleMeshDrawOpHelper::CreateProgramInfo(
                args.fCaps, args.fArena, bboxPipeline, args.fWriteView, args.fUsesMSAASurface,
                bboxShader, GrPrimitiveType::kTriangleStrip, args.fXferBarrierFlags,
                args.fColorLoadOp, bboxStencil);
    }
}

void PathStencilCoverOp::onPrePrepare(GrRecordingContext* context,
                                      const GrSurfaceProxyView& writeView, GrAppliedClip* clip,
                                      const GrDstProxyView& dstProxyView,
                                      GrXferBarrierFlags renderPassXferBarriers,
                                      GrLoadOp colorLoadOp) {
    bool usesMSAASurface = writeView.asRenderTargetProxy()->numSamples() > 1;
    this->prePreparePrograms({context->priv().recordTimeAllocator(), writeView, usesMSAASurface,
                             &dstProxyView, renderPassXferBarriers, colorLoadOp,
                             context->priv().caps()},
                             (clip) ? std::move(*clip) : GrAppliedClip::Disabled());
    if (fStencilFanProgram) context->priv().recordProgramInfo(fStencilFanProgram);
    if (fStencilPathProgram) context->priv().recordProgramInfo(fStencilPathProgram);
    if (fCoverBBoxProgram) context->priv().recordProgramInfo(fCoverBBoxProgram);
}

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gUnitQuadBufferKey);

bool PathStencilCoverOp::onPrepare(GrOpFlushState* flushState) {
    if (!fTessellator) {
        this->prePreparePrograms({flushState->allocator(), flushState->writeView(),
                                 flushState->usesMSAASurface(), &flushState->dstProxyView(),
                                 flushState->renderPassBarriers(), flushState->colorLoadOp(),
                                 &flushState->caps()}, flushState->detachAppliedClip());
        if (!fTessellator) {
            return false;
        }
    }

    if (fStencilFanProgram) {
        GrEagerDynamicVertexAllocator vertexAlloc(flushState, &fFanBuffer, &fFanBaseVertex);
        int32_t maxTrianglesInFans = 0;
        if (!skia_rs_ganesh_ops_path_stencil_cover_max_fan_tris(
                    fTotalCombinedPathVerbCnt, &maxTrianglesInFans)) SK_UNLIKELY {
            SKIA_LOG_E("Excessive triangle count");
            return false;
        }
        int fanTriangleCount = 0;
        if (VertexWriter triangleVertexWriter =
                    vertexAlloc.lockWriter(sizeof(SkPoint), 3 * maxTrianglesInFans)) {
            for (auto [pathMatrix, path, color] : *fPathDrawList) {
                tess::AffineMatrix m(pathMatrix);
                for (tess::PathMiddleOutFanIter it(path); !it.done();) {
                    for (auto [p0, p1, p2] : it.nextStack()) {
                        triangleVertexWriter << m.map2Points(p0, p1) << m.mapPoint(p2);
                        ++fanTriangleCount;
                    }
                }
            }
            SkASSERT(fanTriangleCount <= maxTrianglesInFans);
            fFanVertexCount = fanTriangleCount * 3;
            vertexAlloc.unlock(fFanVertexCount);
        } else if (maxTrianglesInFans > 0) SK_UNLIKELY {
            SKIA_LOG_E("Could not allocate fan vertices");
            return false;
        }
    }

    auto tessShader = &fStencilPathProgram->geomProc().cast<GrPathTessellationShader>();
    if (!fTessellator->prepare(
                flushState, tessShader->viewMatrix(), *fPathDrawList, fTotalCombinedPathVerbCnt)) {
        SKIA_LOG_E("Could not prepare tessellator");
        return false;
    }

    if (fCoverBBoxProgram) {
        size_t instanceStride = fCoverBBoxProgram->geomProc().instanceStride();
        VertexWriter vertexWriter = flushState->makeVertexWriter(instanceStride,
                                                                 fPathCount,
                                                                 &fBBoxBuffer,
                                                                 &fBBoxBaseInstance);
        if (!vertexWriter) SK_UNLIKELY {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }
        SkRect rtBounds =
                flushState->writeView().asRenderTargetProxy()->backingStoreBoundsRect();
        for (auto [pathMatrix, path, color] : *fPathDrawList) {
            float pm9[9];
            pathMatrix.get9(pm9);
            SkRect pb = path.getBounds();
            float packed[10];
            skia_rs_ganesh_ops_path_stencil_cover_pack_bbox(
                    pm9, &pb, path.isInverseFillType(), &rtBounds, packed);
            vertexWriter << packed;
        }
    }

    if (!flushState->caps().shaderCaps()->fVertexIDSupport) {
        constexpr static SkPoint kUnitQuad[4] = {{0, 0}, {0, 1}, {1, 0}, {1, 1}};
        SKGPU_DEFINE_STATIC_UNIQUE_KEY(gUnitQuadBufferKey);
        fBBoxVertexBufferIfNoIDSupport = flushState->resourceProvider()->findOrMakeStaticBuffer(
                GrGpuBufferType::kVertex, sizeof(kUnitQuad), kUnitQuad, gUnitQuadBufferKey);
    }
    return true;
}

bool PathStencilCoverOp::onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) {
    if (!fTessellator) return false;
    if (fCoverBBoxProgram &&
        fCoverBBoxProgram->geomProc().hasVertexAttributes() &&
        !fBBoxVertexBufferIfNoIDSupport) {
        return false;
    }
    if (fFanVertexCount > 0) {
        SkASSERT(fStencilFanProgram);
        SkASSERT(fFanBuffer);
        flushState->bindPipelineAndScissorClip(*fStencilFanProgram, this->bounds());
        flushState->bindBuffers(nullptr, nullptr, fFanBuffer);
        if (!flushState->draw(fFanVertexCount, fFanBaseVertex)) return false;
    }
    SkASSERT(fStencilPathProgram);
    flushState->bindPipelineAndScissorClip(*fStencilPathProgram, this->bounds());
    if (!fTessellator->draw(flushState)) return false;
    if (fCoverBBoxProgram) {
        flushState->bindPipelineAndScissorClip(*fCoverBBoxProgram, this->bounds());
        flushState->bindTextures(fCoverBBoxProgram->geomProc(), nullptr,
                                 fCoverBBoxProgram->pipeline());
        flushState->bindBuffers(nullptr, fBBoxBuffer, fBBoxVertexBufferIfNoIDSupport);
        if (!flushState->drawInstanced(fPathCount, fBBoxBaseInstance, 4, 0)) return false;
    }
    return true;
}

// ============================================================================
// 3. PathTessellateOp.cpp
// ============================================================================

void PathTessellateOp::visitProxies(const GrVisitProxyFunc& func) const {
    if (fTessellationProgram) {
        fTessellationProgram->pipeline().visitProxies(func);
    } else {
        fProcessors.visitProxies(func);
    }
}

GrProcessorSet::Analysis PathTessellateOp::finalize(const GrCaps& caps,
                                                    const GrAppliedClip* clip,
                                                    GrClampType clampType) {
    auto analysis = fProcessors.finalize(this->headDraw().fColor,
                                         GrProcessorAnalysisCoverage::kNone,
                                         clip, nullptr, caps, clampType,
                                         &this->headDraw().fColor);
    if (!analysis.usesLocalCoords()) {
        this->headDraw().fPathMatrix = fShaderMatrix;
        fShaderMatrix = SkMatrix::I();
    }
    return analysis;
}

GrDrawOp::CombineResult PathTessellateOp::onCombineIfPossible(GrOp* grOp,
                                                              SkArenaAlloc*,
                                                              const GrCaps&) {
    auto* op = grOp->cast<PathTessellateOp>();
    float ma[9], mb[9];
    fShaderMatrix.get9(ma);
    op->fShaderMatrix.get9(mb);
    FfiTessCombineResult res{};
    skia_rs_ganesh_ops_path_tess_op_combine(
            static_cast<uint32_t>(fAAType), static_cast<uint32_t>(op->fAAType),
            fStencil == op->fStencil, fProcessors == op->fProcessors,
            ma, mb, fTotalCombinedPathVerbCnt, op->fTotalCombinedPathVerbCnt,
            static_cast<uint32_t>(fPatchAttribs), static_cast<uint32_t>(op->fPatchAttribs),
            this->headDraw().fColor.vec(), op->headDraw().fColor.vec(), &res);
    if (!res.can_merge) {
        return CombineResult::kCannotCombine;
    }
    fTotalCombinedPathVerbCnt = res.merged_verb_cnt;
    fPatchAttribs = static_cast<PatchAttribs>(res.merged_patch_attribs);
    *fPathDrawTail = op->fPathDrawList;
    fPathDrawTail = op->fPathDrawTail;
    return CombineResult::kMerged;
}

void PathTessellateOp::prepareTessellator(const GrTessellationShader::ProgramArgs& args,
                                          GrAppliedClip&& appliedClip) {
    SkASSERT(!fTessellator);
    SkASSERT(!fTessellationProgram);
    auto* pipeline = GrTessellationShader::MakePipeline(args, fAAType, std::move(appliedClip),
                                                        std::move(fProcessors));
    fTessellator = PathWedgeTessellator::Make(args.fArena,
                                              args.fCaps->shaderCaps()->fInfinitySupport,
                                              fPatchAttribs);
    auto* tessShader = GrPathTessellationShader::Make(*args.fCaps->shaderCaps(),
                                                      args.fArena,
                                                      fShaderMatrix,
                                                      this->headDraw().fColor,
                                                      fTessellator->patchAttribs());
    fTessellationProgram = GrTessellationShader::MakeProgram(args, tessShader, pipeline, fStencil);
}

void PathTessellateOp::onPrePrepare(GrRecordingContext* context,
                                    const GrSurfaceProxyView& writeView, GrAppliedClip* clip,
                                    const GrDstProxyView& dstProxyView,
                                    GrXferBarrierFlags renderPassXferBarriers,
                                    GrLoadOp colorLoadOp) {
    bool usesMSAASurface = writeView.asRenderTargetProxy()->numSamples() > 1;
    this->prepareTessellator({context->priv().recordTimeAllocator(), writeView, usesMSAASurface,
                             &dstProxyView, renderPassXferBarriers, colorLoadOp,
                             context->priv().caps()},
                             (clip) ? std::move(*clip) : GrAppliedClip::Disabled());
    SkASSERT(fTessellationProgram);
    context->priv().recordProgramInfo(fTessellationProgram);
}

bool PathTessellateOp::onPrepare(GrOpFlushState* flushState) {
    if (!fTessellator) {
        this->prepareTessellator({flushState->allocator(), flushState->writeView(),
                                 flushState->usesMSAASurface(), &flushState->dstProxyView(),
                                 flushState->renderPassBarriers(), flushState->colorLoadOp(),
                                 &flushState->caps()}, flushState->detachAppliedClip());
        SkASSERT(fTessellator);
    }
    return fTessellator->prepare(
            flushState, fShaderMatrix, *fPathDrawList, fTotalCombinedPathVerbCnt);
}

bool PathTessellateOp::onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) {
    SkASSERT(fTessellator);
    SkASSERT(fTessellationProgram);
    flushState->bindPipelineAndScissorClip(*fTessellationProgram, this->bounds());
    flushState->bindTextures(fTessellationProgram->geomProc(), nullptr,
                             fTessellationProgram->pipeline());
    return fTessellator->draw(flushState);
}

// ============================================================================
// 4. StrokeTessellateOp.cpp
// ============================================================================

StrokeTessellateOp::StrokeTessellateOp(GrAAType aaType, const SkMatrix& viewMatrix,
                                       const SkPath& path, const SkStrokeRec& stroke,
                                       GrPaint&& paint)
        : GrDrawOp(ClassID())
        , fAAType(aaType)
        , fViewMatrix(viewMatrix)
        , fPathStrokeList(path, stroke, paint.getColor4f())
        , fTotalCombinedVerbCnt(path.countVerbs())
        , fProcessors(std::move(paint)) {
    if (!this->headColor().fitsInBytes()) {
        fPatchAttribs |= PatchAttribs::kWideColorIfEnabled;
    }
    SkRect pb = path.getBounds();
    float vm9[9];
    viewMatrix.get9(vm9);
    SkRect devBounds;
    skia_rs_ganesh_ops_path_stroke_op_bounds(
            &pb, vm9, this->headStroke().isHairlineStyle(),
            static_cast<uint32_t>(stroke.getJoin()), stroke.getMiter(),
            static_cast<uint32_t>(stroke.getCap()), stroke.getInflationRadius(), &devBounds);
    this->setBounds(devBounds, HasAABloat::kNo, IsHairline::kNo);
}

void StrokeTessellateOp::visitProxies(const GrVisitProxyFunc& func) const {
    if (fFillProgram) {
        fFillProgram->visitFPProxies(func);
    } else if (fStencilProgram) {
        fStencilProgram->visitFPProxies(func);
    } else {
        fProcessors.visitProxies(func);
    }
}

GrProcessorSet::Analysis StrokeTessellateOp::finalize(const GrCaps& caps,
                                                      const GrAppliedClip* clip,
                                                      GrClampType clampType) {
    SkASSERT(fPathStrokeList.fNext == nullptr);
    if (!caps.shaderCaps()->fInfinitySupport) {
        fPatchAttribs |= PatchAttribs::kExplicitCurveType;
    }
    const GrProcessorSet::Analysis& analysis = fProcessors.finalize(
            this->headColor(), GrProcessorAnalysisCoverage::kNone, clip,
            &GrUserStencilSettings::kUnused, caps, clampType, &this->headColor());
    fNeedsStencil = !analysis.unaffectedByDstValue();
    return analysis;
}

GrOp::CombineResult StrokeTessellateOp::onCombineIfPossible(GrOp* grOp, SkArenaAlloc* alloc,
                                                            const GrCaps&) {
    SkASSERT(grOp->classID() == this->classID());
    auto* op = static_cast<StrokeTessellateOp*>(grOp);
    SkASSERT(fProcessors.isFinalized());
    SkASSERT(op->fProcessors.isFinalized());

    float ma[9], mb[9];
    fViewMatrix.get9(ma);
    op->fViewMatrix.get9(mb);
    FfiTessCombineResult res{};
    skia_rs_ganesh_ops_path_stroke_op_combine(
            fNeedsStencil, op->fNeedsStencil, ma, mb,
            static_cast<uint32_t>(fAAType), static_cast<uint32_t>(op->fAAType),
            fProcessors == op->fProcessors,
            this->headStroke().isHairlineStyle(), op->headStroke().isHairlineStyle(),
            tess::StrokesHaveEqualParams(this->headStroke(), op->headStroke()),
            fTotalCombinedVerbCnt, op->fTotalCombinedVerbCnt,
            static_cast<uint32_t>(fPatchAttribs), static_cast<uint32_t>(op->fPatchAttribs),
            this->headColor().vec(), op->headColor().vec(), &res);
    if (!res.can_merge) {
        return CombineResult::kCannotCombine;
    }

    fPatchAttribs = static_cast<PatchAttribs>(res.merged_patch_attribs);
    auto* headCopy = alloc->make<PathStrokeList>(std::move(op->fPathStrokeList));
    *fPathStrokeTail = headCopy;
    fPathStrokeTail = (op->fPathStrokeTail == &op->fPathStrokeList.fNext) ? &headCopy->fNext
                                                                          : op->fPathStrokeTail;
    fTotalCombinedVerbCnt = res.merged_verb_cnt;
    return CombineResult::kMerged;
}

constexpr static GrUserStencilSettings kStrokeMarkStencil(
    GrUserStencilSettings::StaticInit<
        0x0001, GrUserStencilTest::kLessIfInClip, 0x0000,
        GrUserStencilOp::kZero, GrUserStencilOp::kReplace, 0xffff>());

constexpr static GrUserStencilSettings kStrokeTestAndResetStencil(
    GrUserStencilSettings::StaticInit<
        0x0000, GrUserStencilTest::kLessIfInClip, 0x0001,
        GrUserStencilOp::kZero, GrUserStencilOp::kReplace, 0xffff>());

void StrokeTessellateOp::prePrepareTessellator(GrTessellationShader::ProgramArgs&& args,
                                               GrAppliedClip&& clip) {
    SkASSERT(!fTessellator);
    SkASSERT(!fFillProgram);
    SkASSERT(!fStencilProgram);
    SkASSERT(SkRect::MakeIWH(args.fWriteView.width(),
                             args.fWriteView.height()).contains(this->bounds()));
    const GrCaps& caps = *args.fCaps;
    SkArenaAlloc* arena = args.fArena;
    auto* pipeline = GrTessellationShader::MakePipeline(args, fAAType, std::move(clip),
                                                        std::move(fProcessors));
    fTessellator = arena->make<StrokeTessellator>(fPatchAttribs);
    fTessellationShader = args.fArena->make<GrStrokeTessellationShader>(
            *caps.shaderCaps(), fPatchAttribs, fViewMatrix, this->headStroke(), this->headColor());

    auto fillStencil = &GrUserStencilSettings::kUnused;
    if (fNeedsStencil) {
        fStencilProgram = GrTessellationShader::MakeProgram(args, fTessellationShader, pipeline,
                                                            &kStrokeMarkStencil);
        fillStencil = &kStrokeTestAndResetStencil;
    }
    fFillProgram = GrTessellationShader::MakeProgram(args, fTessellationShader, pipeline,
                                                     fillStencil);
}

void StrokeTessellateOp::onPrePrepare(GrRecordingContext* context,
                                      const GrSurfaceProxyView& writeView, GrAppliedClip* clip,
                                      const GrDstProxyView& dstProxyView,
                                      GrXferBarrierFlags renderPassXferBarriers,
                                      GrLoadOp colorLoadOp) {
    bool usesMSAASurface = writeView.asRenderTargetProxy()->numSamples() > 1;
    this->prePrepareTessellator({context->priv().recordTimeAllocator(), writeView, usesMSAASurface,
                                &dstProxyView, renderPassXferBarriers, colorLoadOp,
                                context->priv().caps()},
                                (clip) ? std::move(*clip) : GrAppliedClip::Disabled());
    if (fStencilProgram) context->priv().recordProgramInfo(fStencilProgram);
    if (fFillProgram) context->priv().recordProgramInfo(fFillProgram);
}

bool StrokeTessellateOp::onPrepare(GrOpFlushState* flushState) {
    if (!fTessellator) {
        this->prePrepareTessellator({flushState->allocator(), flushState->writeView(),
                                    flushState->usesMSAASurface(), &flushState->dstProxyView(),
                                    flushState->renderPassBarriers(), flushState->colorLoadOp(),
                                    &flushState->caps()}, flushState->detachAppliedClip());
    }
    SkASSERT(fTessellator);
    return fTessellator->prepare(flushState, fViewMatrix, &fPathStrokeList, fTotalCombinedVerbCnt);
}

bool StrokeTessellateOp::onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) {
    if (fStencilProgram) {
        flushState->bindPipelineAndScissorClip(*fStencilProgram, chainBounds);
        flushState->bindTextures(fStencilProgram->geomProc(), nullptr, fStencilProgram->pipeline());
        if (!fTessellator->draw(flushState)) return false;
    }
    if (fFillProgram) {
        flushState->bindPipelineAndScissorClip(*fFillProgram, chainBounds);
        flushState->bindTextures(fFillProgram->geomProc(), nullptr, fFillProgram->pipeline());
        if (!fTessellator->draw(flushState)) return false;
    }
    return true;
}

// ============================================================================
// 5. TessellationPathRenderer.cpp
// ============================================================================

namespace {

GrOp::Owner make_non_convex_fill_op(GrRecordingContext* rContext,
                                    SkArenaAlloc* arena,
                                    FillPathFlags fillPathFlags,
                                    GrAAType aaType,
                                    const SkRect& drawBounds,
                                    const SkIRect& clipBounds,
                                    const SkMatrix& viewMatrix,
                                    const SkPath& path,
                                    GrPaint&& paint) {
    SkASSERT(!path.isConvex() || path.isInverseFillType());
#if !defined(SK_ENABLE_OPTIMIZE_SIZE)
    if (skia_rs_ganesh_ops_path_tess_use_inner_triangulate(
                path.countVerbs(), path.isInverseFillType(), &drawBounds, &clipBounds)) {
        return GrOp::Make<PathInnerTriangulateOp>(
                rContext, viewMatrix, path, std::move(paint), aaType, fillPathFlags, drawBounds);
    }
#endif
    return GrOp::Make<PathStencilCoverOp>(
            rContext, arena, viewMatrix, path, std::move(paint), aaType, fillPathFlags, drawBounds);
}

bool chop_path_if_necessary(const SkMatrix& viewMatrix,
                            const GrStyledShape& shape,
                            const SkIRect& clipConservativeBounds,
                            const SkStrokeRec& stroke,
                            SkPath* chopped_path) {
    float vm9[9];
    viewMatrix.get9(vm9);
    SkRect shapeBounds = shape.bounds();
    FfiChopPathCheckResult res{};
    skia_rs_ganesh_ops_path_tess_check_chop(
            vm9, &shapeBounds, shape.style().isSimpleFill(), shape.segmentMask(),
            &clipConservativeBounds, stroke.isHairlineStyle(),
            static_cast<uint32_t>(stroke.getJoin()), stroke.getMiter(),
            static_cast<uint32_t>(stroke.getCap()), stroke.getInflationRadius(), &res);
    if (res.action == 2) {
        return false;
    }
    if (res.action == 1 && chopped_path) {
        *chopped_path =
                tess::PreChopPathCurves(tess::kPrecision, *chopped_path, viewMatrix, res.viewport);
    }
    return true;
}

}  // namespace

bool TessellationPathRenderer::IsSupported(const GrCaps& caps) {
    return skia_rs_ganesh_ops_path_tess_is_supported(
            caps.avoidStencilBuffers(),
            caps.drawInstancedSupport(),
            caps.disableTessellationPathRenderer());
}

PathRenderer::StencilSupport TessellationPathRenderer::onGetStencilSupport(
        const GrStyledShape& shape) const {
    return static_cast<StencilSupport>(skia_rs_ganesh_ops_path_tess_stencil_support(
            shape.style().isSimpleFill(), shape.inverseFilled(), shape.knownToBeConvex()));
}

PathRenderer::CanDrawPath TessellationPathRenderer::onCanDrawPath(
        const CanDrawPathArgs& args) const {
    const GrStyledShape& shape = *args.fShape;
    const SkStrokeRec& stroke = shape.style().strokeRec();
    float vm9[9];
    args.fViewMatrix->get9(vm9);
    SkRect shapeBounds = shape.bounds();
    return static_cast<CanDrawPath>(skia_rs_ganesh_ops_path_tess_can_draw(
            static_cast<uint32_t>(args.fAAType),
            shape.style().hasPathEffect(),
            vm9,
            static_cast<uint32_t>(stroke.getStyle()),
            stroke.getWidth(),
            stroke.isHairlineStyle(),
            static_cast<uint32_t>(stroke.getJoin()),
            stroke.getMiter(),
            static_cast<uint32_t>(stroke.getCap()),
            stroke.getInflationRadius(),
            args.fProxy->canUseStencil(*args.fCaps),
            shape.style().isSimpleFill(),
            shape.inverseFilled(),
            shape.knownToBeConvex(),
            args.fHasUserStencilSettings,
            &shapeBounds,
            shape.segmentMask(),
            args.fClipConservativeBounds));
}

bool TessellationPathRenderer::onDrawPath(const DrawPathArgs& args) {
    auto sdc = args.fSurfaceDrawContext;
    SkPath path = args.fShape->asPath();
    SkAssertResult(chop_path_if_necessary(*args.fViewMatrix, *args.fShape,
                                          *args.fClipConservativeBounds,
                                          args.fShape->style().strokeRec(), &path));

    if (!args.fShape->style().isSimpleFill()) {
        SkASSERT(!path.isInverseFillType());
        SkASSERT(args.fUserStencilSettings->isUnused());
        const SkStrokeRec& stroke = args.fShape->style().strokeRec();
        SkASSERT(stroke.getStyle() != SkStrokeRec::kStrokeAndFill_Style);
        auto op = GrOp::Make<StrokeTessellateOp>(args.fContext, args.fAAType, *args.fViewMatrix,
                                                 path, stroke, std::move(args.fPaint));
        sdc->addDrawOp(args.fClip, std::move(op));
        return true;
    }

    const SkRect pathDevBounds = args.fViewMatrix->mapRect(args.fShape->bounds());
    if (pathDevBounds.isEmpty()) {
        if (path.isInverseFillType()) {
            args.fSurfaceDrawContext->drawPaint(args.fClip, std::move(args.fPaint),
                                                *args.fViewMatrix);
        }
        return true;
    }

    if (path.isConvex() && !path.isInverseFillType()) {
        auto op = GrOp::Make<PathTessellateOp>(args.fContext,
                                               args.fSurfaceDrawContext->arenaAlloc(),
                                               args.fAAType,
                                               args.fUserStencilSettings,
                                               *args.fViewMatrix,
                                               path,
                                               std::move(args.fPaint),
                                               pathDevBounds);
        sdc->addDrawOp(args.fClip, std::move(op));
        return true;
    }

    SkASSERT(args.fUserStencilSettings->isUnused());
    const SkRect& drawBounds = path.isInverseFillType()
            ? args.fSurfaceDrawContext->asSurfaceProxy()->backingStoreBoundsRect()
            : pathDevBounds;
    auto op = make_non_convex_fill_op(args.fContext,
                                      args.fSurfaceDrawContext->arenaAlloc(),
                                      FillPathFlags::kNone,
                                      args.fAAType,
                                      drawBounds,
                                      *args.fClipConservativeBounds,
                                      *args.fViewMatrix,
                                      path,
                                      std::move(args.fPaint));
    sdc->addDrawOp(args.fClip, std::move(op));
    return true;
}

void TessellationPathRenderer::onStencilPath(const StencilPathArgs& args) {
    SkASSERT(args.fShape->style().isSimpleFill());
    SkASSERT(!args.fShape->inverseFilled());

    auto sdc = args.fSurfaceDrawContext;
    GrAAType aaType = (GrAA::kYes == args.fDoStencilMSAA) ? GrAAType::kMSAA : GrAAType::kNone;

    SkRect pathDevBounds;
    args.fViewMatrix->mapRect(&pathDevBounds, args.fShape->bounds());
    SkPath path = args.fShape->asPath();

    if (skia_rs_ganesh_ops_path_tess_stencil_needs_prechop(&pathDevBounds)) {
        SkRect viewport = SkRect::Make(*args.fClipConservativeBounds);
        path = tess::PreChopPathCurves(tess::kPrecision, path, *args.fViewMatrix, viewport);
    }

    if (path.isConvex()) {
        constexpr static GrUserStencilSettings kMarkStencil(
            GrUserStencilSettings::StaticInit<
                0x0001, GrUserStencilTest::kAlways, 0xffff,
                GrUserStencilOp::kReplace, GrUserStencilOp::kKeep, 0xffff>());
        GrPaint stencilPaint;
        stencilPaint.setXPFactory(GrDisableColorXPFactory::Get());
        auto op = GrOp::Make<PathTessellateOp>(args.fContext,
                                               args.fSurfaceDrawContext->arenaAlloc(),
                                               aaType,
                                               &kMarkStencil,
                                               *args.fViewMatrix,
                                               path,
                                               std::move(stencilPaint),
                                               pathDevBounds);
        sdc->addDrawOp(args.fClip, std::move(op));
        return;
    }

    auto op = make_non_convex_fill_op(args.fContext,
                                      args.fSurfaceDrawContext->arenaAlloc(),
                                      FillPathFlags::kStencilOnly,
                                      aaType,
                                      pathDevBounds,
                                      *args.fClipConservativeBounds,
                                      *args.fViewMatrix,
                                      path,
                                      GrPaint());
    sdc->addDrawOp(args.fClip, std::move(op));
}

}  // namespace skgpu::ganesh
