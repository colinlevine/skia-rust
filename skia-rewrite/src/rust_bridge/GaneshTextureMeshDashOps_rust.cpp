/*
 * Copyright 2024 Skia-RS Port
 *
 * Thin C++ bridge delegating TextureOp, DrawAtlasOp, DrawMeshOp, and DashOp
 * algorithmic logic to safe Rust (`skia-rs-ganesh-ops-draw`).
 */

#include "src/gpu/ganesh/ops/TextureOp.h"
#include "src/gpu/ganesh/ops/DrawAtlasOp.h"
#include "src/gpu/ganesh/ops/DrawMeshOp.h"
#include "src/gpu/ganesh/ops/DashOp.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkColor.h"
#include "include/core/SkData.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkMesh.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRSXform.h"
#include "include/core/SkRect.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/core/SkVertices.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkLog.h"
#include "include/private/SkMath.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/SkTypeTraits.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkPathEffectBase.h"
#include "src/core/SkPointPriv.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkVerticesPriv.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColor.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrDefaultGeoProcFactory.h"
#include "src/gpu/ganesh/GrDrawOpTest.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrMeshBuffers.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrOpsTypes.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTextureProxy.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/SurfaceDrawContext.h"
#include "src/gpu/ganesh/effects/GrBlendFragmentProcessor.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/geometry/GrQuad.h"
#include "src/gpu/ganesh/geometry/GrQuadBuffer.h"
#include "src/gpu/ganesh/geometry/GrQuadUtils.h"
#include "src/gpu/ganesh/geometry/GrRect.h"
#include "src/gpu/ganesh/glsl/GrGLSLColorSpaceXformHelper.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/ganesh/ops/FillRectOp.h"
#include "src/gpu/ganesh/ops/GrDrawOp.h"
#include "src/gpu/ganesh/ops/GrMeshDrawOp.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.h"
#include "src/gpu/ganesh/ops/QuadPerEdgeAA.h"
#include "src/sksl/SkSLString.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLPipelineStageCodeGenerator.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"

#if defined(GPU_TEST_UTILS)
#include "src/core/SkRandom.h"
#include "src/gpu/ganesh/GrProxyProvider.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#endif

#include <algorithm>
#include <climits>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <iterator>
#include <limits>
#include <memory>
#include <new>
#include <optional>
#include <string>
#include <string_view>
#include <tuple>
#include <utility>
#include <vector>

class GrDstProxyView;
class GrGpuBuffer;
namespace SkSL {
class Context;
}
struct GrShaderCaps;

namespace {

using FfiStrCallback = void (*)(void*, const char*, size_t);
using FfiBytesCallback = void (*)(void*, const uint8_t*, size_t);

struct FfiQuad {
    float x[4];
    float y[4];
    float w[4];
    uint32_t quad_type;
};

struct FfiNormalizationParams {
    float iw;
    float inv_h;
    float y_offset;
};

struct FfiTextureOpCombineParams {
    bool has_desc_a;
    bool has_desc_b;
    bool subset_a;
    bool subset_b;
    bool xform_equal;
    uint32_t aa_a;
    uint32_t aa_b;
    int32_t chained_quads_a;
    int32_t chained_quads_b;
    bool saturate_a;
    bool saturate_b;
    uint32_t filter_a;
    uint32_t filter_b;
    uint32_t mipmap_a;
    uint32_t mipmap_b;
    uint16_t swizzle_a;
    uint16_t swizzle_b;
    uint16_t proxy_count_a;
    uint16_t proxy_count_b;
    bool same_first_proxy;
    bool proxies_compatible_dynamic;
    bool dynamic_state_array_support;
};

struct FfiDashLineData {
    float view_matrix[9];
    float src_rot_inv[9];
    float pts_rot[4];
    float src_stroke_width;
    float phase;
    float intervals[2];
    float parallel_scale;
    float perpendicular_scale;
};

static void append_sk_string_cb(void* ctx, const char* ptr, size_t len) {
    static_cast<SkString*>(ctx)->append(ptr, len);
}

static void append_frag_cb(void* ctx, const char* ptr, size_t len) {
    static_cast<GrGLSLFPFragmentBuilder*>(ctx)->codeAppend(ptr, len);
}

static void copy_tarray_u8_cb(void* ctx, const uint8_t* ptr, size_t len) {
    auto* arr = static_cast<skia_private::TArray<uint8_t, true>*>(ctx);
    arr->reset(SkToInt(len));
    if (len > 0) {
        memcpy(arr->begin(), ptr, len);
    }
}

static void copy_vec_u8_cb(void* ctx, const uint8_t* ptr, size_t len) {
    auto* vec = static_cast<std::vector<uint8_t>*>(ctx);
    vec->assign(ptr, ptr + len);
}

static FfiQuad to_ffi_quad(const GrQuad& q) {
    FfiQuad out;
    for (int i = 0; i < 4; ++i) {
        out.x[i] = q.x(i);
        out.y[i] = q.y(i);
        out.w[i] = q.w(i);
    }
    out.quad_type = static_cast<uint32_t>(q.quadType());
    return out;
}

static void from_ffi_quad(const FfiQuad& fq, GrQuad* q) {
    memcpy(q->xs(), fq.x, 4 * sizeof(float));
    memcpy(q->ys(), fq.y, 4 * sizeof(float));
    memcpy(q->ws(), fq.w, 4 * sizeof(float));
}

static void matrix_to_9(const SkMatrix& m, float out[9]) {
    m.get9(out);
}

static SkMatrix matrix_from_9(const float in[9]) {
    SkMatrix m;
    m.set9(in);
    return m;
}

}  // namespace

extern "C" {

void skia_rs_ganesh_ops_draw_proxy_normalization_params(
    int32_t width, int32_t height, bool is_rectangle_texture, bool bottom_left_origin,
    FfiNormalizationParams* out);
void skia_rs_ganesh_ops_draw_normalize_and_inset_subset(
    uint32_t filter, const FfiNormalizationParams* params, const float* subset4, float* out4);
void skia_rs_ganesh_ops_draw_normalize_src_quad(
    const FfiNormalizationParams* params, FfiQuad* src_quad);
bool skia_rs_ganesh_ops_draw_safe_to_ignore_subset_rect(
    uint32_t aa_type, uint32_t filter, const FfiQuad* device_quad, const FfiQuad* local_quad,
    uint32_t edge_flags, const float* subset4);
void skia_rs_ganesh_ops_draw_filter_and_mipmap_have_no_effect(
    const FfiQuad* src_quad, const FfiQuad* dst_quad,
    bool* out_must_filter, bool* out_must_mipmap);
int32_t skia_rs_ganesh_ops_draw_texture_op_decide_combine(
    const FfiTextureOpCombineParams* p, bool* out_upgrade_aa);
size_t skia_rs_ganesh_ops_draw_texture_set_next_clump(
    uint32_t aa_type, bool view_has_persp, size_t count,
    const bool* pre_view_has_persp, const uint32_t* entry_aa_flags,
    uint32_t* out_clump_aa);

bool skia_rs_ganesh_ops_draw_atlas_build_vertices(
    const float* color4, size_t sprite_count, const float* xforms_f32x4,
    const float* rects_f32x4, const uint32_t* colors_u32, float* out_bounds4,
    FfiBytesCallback out_cb, void* out_ctx);

int32_t skia_rs_ganesh_ops_draw_mesh_mode_to_prim_type(int32_t mode);
int32_t skia_rs_ganesh_ops_draw_mesh_attrib_type(int32_t attr_type);
void skia_rs_ganesh_ops_draw_mesh_make_vertices_sksl(
    bool has_colors, bool has_tex,
    FfiStrCallback vs_cb, void* vs_ctx,
    FfiStrCallback fs_cb, void* fs_ctx,
    size_t* out_stride);
size_t skia_rs_ganesh_ops_draw_mesh_write_sk_vertices(
    size_t vertex_count, const float* positions_f32x2, const uint32_t* colors_u32,
    const float* tex_coords_f32x2, bool spec_has_colors, bool transform,
    const float* view_m9, uint8_t* dst);
bool skia_rs_ganesh_ops_draw_mesh_can_combine(
    bool is_from_vertices_a, bool is_from_vertices_b,
    int32_t prim_type_a, int32_t prim_type_b,
    int32_t vcount_a, int32_t vcount_b,
    int32_t icount_a, int32_t icount_b,
    uint32_t spec_hash_a, uint32_t spec_hash_b,
    bool spec_has_colors, const float* color_a4, const float* color_b4,
    bool helper_compatible, bool matrices_equal, bool uses_local_coords,
    bool has_tex_coords, bool view_a_finite_persp, bool view_b_finite_persp,
    bool* out_must_cpu_transform);

bool skia_rs_ganesh_ops_draw_dash_can_draw(
    const float* pts4, bool is_dashed, int32_t dash_interval_cnt,
    const float* intervals2, int32_t cap, float stroke_width, const float* view_m9);
bool skia_rs_ganesh_ops_draw_dash_make_line_data(
    const float* view_m9, const float* pts4, int32_t aa_mode,
    const float* intervals2, float phase, int32_t cap, float src_stroke_width,
    FfiDashLineData* out_line, bool* out_full_dash);
bool skia_rs_ganesh_ops_draw_dash_prepare_vertices(
    const FfiDashLineData* lines_ptr, size_t line_count, int32_t cap,
    int32_t aa_mode, bool full_dash, int32_t* out_rect_count,
    FfiBytesCallback out_cb, void* out_ctx);
uint32_t skia_rs_ganesh_ops_draw_dash_effect_key(
    bool uses_local_coords, int32_t aa_mode, uint32_t matrix_key);
void skia_rs_ganesh_ops_draw_dashing_circle_emit_fs(
    int32_t aa_mode, const char* dash_params_fs_in, const char* circle_params_fs_in,
    const char* output_coverage, FfiStrCallback out_cb, void* out_ctx);
void skia_rs_ganesh_ops_draw_dashing_line_emit_fs(
    int32_t aa_mode, const char* dash_params_fs_in, const char* rect_params_fs_in,
    const char* output_coverage, FfiStrCallback out_cb, void* out_ctx);

}  // extern "C"

using namespace skia_private;

// ============================================================================
// 1. TextureOp
// ============================================================================

namespace {

using TexSubset = skgpu::ganesh::QuadPerEdgeAA::Subset;
using TexVertexSpec = skgpu::ganesh::QuadPerEdgeAA::VertexSpec;
using TexColorType = skgpu::ganesh::QuadPerEdgeAA::ColorType;

FfiNormalizationParams proxy_normalization_params(const GrSurfaceProxy* proxy,
                                                  GrSurfaceOrigin origin) {
    SkISize dims = proxy->backingStoreDimensions();
    FfiNormalizationParams out;
    skia_rs_ganesh_ops_draw_proxy_normalization_params(
            dims.width(),
            dims.height(),
            proxy->backendFormat().textureType() == GrTextureType::kRectangle,
            origin == kBottomLeft_GrSurfaceOrigin,
            &out);
    return out;
}

SkRect normalize_and_inset_subset(GrSamplerState::Filter filter,
                                  const FfiNormalizationParams& params,
                                  const SkRect* subsetRect) {
    float sub4[4];
    const float* subPtr = nullptr;
    if (subsetRect) {
        sub4[0] = subsetRect->fLeft;
        sub4[1] = subsetRect->fTop;
        sub4[2] = subsetRect->fRight;
        sub4[3] = subsetRect->fBottom;
        subPtr = sub4;
    }
    float out4[4];
    skia_rs_ganesh_ops_draw_normalize_and_inset_subset(
            static_cast<uint32_t>(filter), &params, subPtr, out4);
    return SkRect::MakeLTRB(out4[0], out4[1], out4[2], out4[3]);
}

void normalize_src_quad(const FfiNormalizationParams& params, GrQuad* srcQuad) {
    SkASSERT(!srcQuad->hasPerspective());
    FfiQuad fq = to_ffi_quad(*srcQuad);
    skia_rs_ganesh_ops_draw_normalize_src_quad(&params, &fq);
    from_ffi_quad(fq, srcQuad);
}

int proxy_run_count(const GrTextureSetEntry set[], int count) {
    int actualProxyRunCount = 0;
    const GrSurfaceProxy* lastProxy = nullptr;
    for (int i = 0; i < count; ++i) {
        if (set[i].fProxyView.proxy() != lastProxy) {
            actualProxyRunCount++;
            lastProxy = set[i].fProxyView.proxy();
        }
    }
    return actualProxyRunCount;
}

bool safe_to_ignore_subset_rect(GrAAType aaType, GrSamplerState::Filter filter,
                                const DrawQuad& quad, const SkRect& subsetRect) {
    FfiQuad dev = to_ffi_quad(quad.fDevice);
    FfiQuad loc = to_ffi_quad(quad.fLocal);
    float sub4[4] = {subsetRect.fLeft, subsetRect.fTop, subsetRect.fRight, subsetRect.fBottom};
    return skia_rs_ganesh_ops_draw_safe_to_ignore_subset_rect(
            static_cast<uint32_t>(aaType),
            static_cast<uint32_t>(filter),
            &dev,
            &loc,
            static_cast<uint32_t>(quad.fEdgeFlags),
            sub4);
}

class TextureOpImpl final : public GrMeshDrawOp {
public:
    using Saturate = skgpu::ganesh::TextureOp::Saturate;

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrSurfaceProxyView proxyView,
                            sk_sp<GrColorSpaceXform> textureXform,
                            GrSamplerState::Filter filter,
                            GrSamplerState::MipmapMode mm,
                            const SkPMColor4f& color,
                            Saturate saturate,
                            GrAAType aaType,
                            DrawQuad* quad,
                            const SkRect* subset) {
        return GrOp::Make<TextureOpImpl>(context, std::move(proxyView), std::move(textureXform),
                                         filter, mm, color, saturate, aaType, quad, subset);
    }

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrTextureSetEntry set[],
                            int cnt,
                            int proxyRunCnt,
                            GrSamplerState::Filter filter,
                            GrSamplerState::MipmapMode mm,
                            Saturate saturate,
                            GrAAType aaType,
                            SkCanvas::SrcRectConstraint constraint,
                            const SkMatrix& viewMatrix,
                            sk_sp<GrColorSpaceXform> textureColorSpaceXform) {
        SkASSERT(proxyRunCnt <= cnt);
        return GrOp::MakeWithExtraMemory<TextureOpImpl>(
                context, sizeof(ViewCountPair) * (proxyRunCnt - 1),
                set, cnt, proxyRunCnt, filter, mm, saturate, aaType, constraint,
                viewMatrix, std::move(textureColorSpaceXform));
    }

    ~TextureOpImpl() override {
        for (unsigned p = 1; p < fMetadata.fProxyCount; ++p) {
            fViewCountPairs[p].~ViewCountPair();
        }
    }

    const char* name() const override { return "TextureOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        bool mipped = (fMetadata.mipmapMode() != GrSamplerState::MipmapMode::kNone);
        for (unsigned p = 0; p < fMetadata.fProxyCount; ++p) {
            func(fViewCountPairs[p].fProxy.get(), skgpu::Mipmapped(mipped));
        }
        if (fDesc && fDesc->fProgramInfo) {
            fDesc->fProgramInfo->visitFPProxies(func);
        }
    }

#ifdef SK_DEBUG
    static void ValidateResourceLimits() {
        using CountStorage = decltype(Metadata::fTotalQuadCount);
        CountStorage maxQuadCount = std::numeric_limits<CountStorage>::max();
        int resourceLimit = SkTo<int>(maxQuadCount);
        SkASSERT(GrResourceProvider::MaxNumAAQuads() <= resourceLimit &&
                 GrResourceProvider::MaxNumNonAAQuads() <= resourceLimit);
    }
#endif

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip*,
                                      GrClampType clampType) override {
        SkASSERT(fMetadata.colorType() == TexColorType::kNone);
        auto iter = fQuads.metadata();
        while (iter.next()) {
            auto colorType = skgpu::ganesh::QuadPerEdgeAA::MinColorType(iter->fColor);
            colorType = std::max(static_cast<TexColorType>(fMetadata.fColorType), colorType);
            if (caps.reducedShaderMode()) {
                colorType = std::max(colorType, TexColorType::kByte);
            }
            fMetadata.fColorType = static_cast<uint16_t>(colorType);
        }
        return GrProcessorSet::EmptySetAnalysis();
    }

    FixedFunctionFlags fixedFunctionFlags() const override {
        return fMetadata.aaType() == GrAAType::kMSAA ? FixedFunctionFlags::kUsesHWAA
                                                     : FixedFunctionFlags::kNone;
    }

    DEFINE_OP_CLASS_ID

private:
    friend class ::GrOp;

    struct ColorSubsetAndAA {
        ColorSubsetAndAA(const SkPMColor4f& color, const SkRect& subsetRect, GrQuadAAFlags aaFlags)
                : fColor(color)
                , fSubsetRect(subsetRect)
                , fAAFlags(static_cast<uint16_t>(aaFlags)) {
            SkASSERT(fAAFlags == static_cast<uint16_t>(aaFlags));
        }

        SkPMColor4f fColor;
        SkRect fSubsetRect;
        unsigned fAAFlags : 4;

        GrQuadAAFlags aaFlags() const { return static_cast<GrQuadAAFlags>(fAAFlags); }
    };

    struct ViewCountPair {
        sk_sp<GrSurfaceProxy> fProxy;
        int fQuadCnt;
    };

    struct Metadata {
        Metadata(const skgpu::Swizzle& swizzle,
                 GrSamplerState::Filter filter,
                 GrSamplerState::MipmapMode mm,
                 TexSubset subset,
                 Saturate saturate)
            : fSwizzle(swizzle)
            , fProxyCount(1)
            , fTotalQuadCount(1)
            , fFilter(static_cast<uint16_t>(filter))
            , fMipmapMode(static_cast<uint16_t>(mm))
            , fAAType(static_cast<uint16_t>(GrAAType::kNone))
            , fColorType(static_cast<uint16_t>(TexColorType::kNone))
            , fSubset(static_cast<uint16_t>(subset))
            , fSaturate(static_cast<uint16_t>(saturate)) {}

        skgpu::Swizzle fSwizzle;
        uint16_t fProxyCount;
        uint16_t fTotalQuadCount;

        uint16_t fFilter     : 2;
        uint16_t fMipmapMode : 2;
        uint16_t fAAType     : 2;
        uint16_t fColorType  : 2;
        uint16_t fSubset     : 1;
        uint16_t fSaturate   : 1;
        uint16_t fUnused     : 6;

        GrSamplerState::Filter filter() const {
            return static_cast<GrSamplerState::Filter>(fFilter);
        }
        GrSamplerState::MipmapMode mipmapMode() const {
            return static_cast<GrSamplerState::MipmapMode>(fMipmapMode);
        }
        GrAAType aaType() const { return static_cast<GrAAType>(fAAType); }
        TexColorType colorType() const { return static_cast<TexColorType>(fColorType); }
        TexSubset subset() const { return static_cast<TexSubset>(fSubset); }
        Saturate saturate() const { return static_cast<Saturate>(fSaturate); }

        static_assert(GrSamplerState::kFilterCount <= 4);
        static_assert(kGrAATypeCount <= 4);
        static_assert(skgpu::ganesh::QuadPerEdgeAA::kColorTypeCount <= 4);
    };
    static_assert(sizeof(Metadata) == 8);

    struct Desc {
        TexVertexSpec fVertexSpec;
        int fNumProxies = 0;
        int fNumTotalQuads = 0;
        char* fPrePreparedVertices = nullptr;
        GrProgramInfo* fProgramInfo = nullptr;
        sk_sp<const GrBuffer> fIndexBuffer;
        sk_sp<const GrBuffer> fVertexBuffer;
        int fBaseVertex;

        size_t totalSizeInBytes() const {
            return this->totalNumVertices() * fVertexSpec.vertexSize();
        }
        int totalNumVertices() const {
            return fNumTotalQuads * fVertexSpec.verticesPerQuad();
        }
        void allocatePrePreparedVertices(SkArenaAlloc* arena) {
            fPrePreparedVertices = arena->makeArrayDefault<char>(this->totalSizeInBytes());
        }
    };

    TextureOpImpl(GrSurfaceProxyView proxyView,
                  sk_sp<GrColorSpaceXform> textureColorSpaceXform,
                  GrSamplerState::Filter filter,
                  GrSamplerState::MipmapMode mm,
                  const SkPMColor4f& color,
                  Saturate saturate,
                  GrAAType aaType,
                  DrawQuad* quad,
                  const SkRect* subsetRect)
            : INHERITED(ClassID())
            , fQuads(1, true)
            , fTextureColorSpaceXform(std::move(textureColorSpaceXform))
            , fDesc(nullptr)
            , fMetadata(proxyView.swizzle(), filter, mm, TexSubset(!!subsetRect), saturate) {
        GrQuadUtils::ResolveAAType(aaType, quad->fEdgeFlags, quad->fDevice,
                                   &aaType, &quad->fEdgeFlags);
        fMetadata.fAAType = static_cast<uint16_t>(aaType);

        SkASSERT(!subsetRect ||
                 !subsetRect->contains(proxyView.proxy()->backingStoreBoundsRect()));
        SkASSERT(!subsetRect ||
                 !safe_to_ignore_subset_rect(aaType, filter, *quad, *subsetRect));

        FfiNormalizationParams params = proxy_normalization_params(proxyView.proxy(),
                                                                   proxyView.origin());
        normalize_src_quad(params, &quad->fLocal);
        SkRect subset = normalize_and_inset_subset(filter, params, subsetRect);

        bool hairline = GrQuadUtils::WillUseHairline(quad->fDevice, aaType, quad->fEdgeFlags);
        this->setBounds(quad->fDevice.bounds(), HasAABloat(aaType == GrAAType::kCoverage),
                        hairline ? IsHairline::kYes : IsHairline::kNo);
        int quadCount = this->appendQuad(quad, color, subset);
        fViewCountPairs[0] = {proxyView.detachProxy(), quadCount};
    }

    TextureOpImpl(GrTextureSetEntry set[],
                  int cnt,
                  int proxyRunCnt,
                  const GrSamplerState::Filter filter,
                  const GrSamplerState::MipmapMode mm,
                  const Saturate saturate,
                  const GrAAType aaType,
                  const SkCanvas::SrcRectConstraint constraint,
                  const SkMatrix& viewMatrix,
                  sk_sp<GrColorSpaceXform> textureColorSpaceXform)
            : INHERITED(ClassID())
            , fQuads(cnt, true)
            , fTextureColorSpaceXform(std::move(textureColorSpaceXform))
            , fDesc(nullptr)
            , fMetadata(set[0].fProxyView.swizzle(),
                        GrSamplerState::Filter::kNearest,
                        GrSamplerState::MipmapMode::kNone,
                        TexSubset::kNo,
                        saturate) {
        fMetadata.fProxyCount = SkToUInt(proxyRunCnt);
        fMetadata.fTotalQuadCount = SkToUInt(cnt);

        SkRect bounds = SkRectPriv::MakeLargestInverted();
        GrAAType netAAType = GrAAType::kNone;
        TexSubset netSubset = TexSubset::kNo;
        GrSamplerState::Filter netFilter = GrSamplerState::Filter::kNearest;
        GrSamplerState::MipmapMode netMM = GrSamplerState::MipmapMode::kNone;
        bool hasSubpixel = false;

        const GrSurfaceProxy* curProxy = nullptr;
        int p = 0;
        for (int q = 0; q < cnt; ++q) {
            SkASSERT(mm == GrSamplerState::MipmapMode::kNone ||
                     (set[0].fProxyView.proxy()->asTextureProxy()->mipmapped() ==
                      skgpu::Mipmapped::kYes));
            if (q == 0) {
                fViewCountPairs[0].fProxy = set[0].fProxyView.detachProxy();
                fViewCountPairs[0].fQuadCnt = 0;
                curProxy = fViewCountPairs[0].fProxy.get();
            } else if (set[q].fProxyView.proxy() != curProxy) {
                new (&fViewCountPairs[++p]) ViewCountPair({set[q].fProxyView.detachProxy(), 0});
                curProxy = fViewCountPairs[p].fProxy.get();
                SkASSERT(GrTextureProxy::ProxiesAreCompatibleAsDynamicState(
                        curProxy, fViewCountPairs[0].fProxy.get()));
                SkASSERT(fMetadata.fSwizzle == set[q].fProxyView.swizzle());
            }

            SkMatrix ctm = viewMatrix;
            if (set[q].fPreViewMatrix) {
                ctm.preConcat(*set[q].fPreViewMatrix);
            }

            DrawQuad quad;
            if (set[q].fDstClipQuad) {
                quad.fDevice = GrQuad::MakeFromSkQuad(set[q].fDstClipQuad, ctm);
                SkPoint srcPts[4];
                GrMapRectPoints(set[q].fDstRect, set[q].fSrcRect, set[q].fDstClipQuad, srcPts, 4);
                quad.fLocal = GrQuad::MakeFromSkQuad(srcPts, SkMatrix::I());
            } else {
                quad.fDevice = GrQuad::MakeFromRect(set[q].fDstRect, ctm);
                quad.fLocal = GrQuad(set[q].fSrcRect);
            }

            GrSamplerState::Filter filterForQuad = filter;
            if (netFilter != filter || netMM != mm) {
                auto [mustFilter, mustMM] =
                        skgpu::ganesh::FilterAndMipmapHaveNoEffect(quad.fLocal, quad.fDevice);
                if (filter != GrSamplerState::Filter::kNearest) {
                    if (mustFilter) {
                        netFilter = filter;
                    } else {
                        filterForQuad = GrSamplerState::Filter::kNearest;
                    }
                }
                if (mustMM && mm != GrSamplerState::MipmapMode::kNone) {
                    netMM = mm;
                }
            }

            GrAAType aaForQuad;
            GrQuadUtils::ResolveAAType(aaType, set[q].fAAFlags, quad.fDevice,
                                       &aaForQuad, &quad.fEdgeFlags);
            bounds.joinPossiblyEmptyRect(quad.fDevice.bounds());
            hasSubpixel |= GrQuadUtils::WillUseHairline(quad.fDevice, aaForQuad, quad.fEdgeFlags);

            SkASSERT(aaForQuad == GrAAType::kNone || aaForQuad == aaType);
            if (netAAType == GrAAType::kNone && aaForQuad != GrAAType::kNone) {
                netAAType = aaType;
            }

            const SkRect* subsetForQuad = nullptr;
            SkRect proxyBoundsRect;
            if (constraint == SkCanvas::kStrict_SrcRectConstraint) {
                subsetForQuad = &set[q].fSrcRect;
            } else if (!curProxy->isFunctionallyExact()) {
                proxyBoundsRect = curProxy->getBoundsRect();
                subsetForQuad = &proxyBoundsRect;
            }
            if (subsetForQuad) {
                if (subsetForQuad->contains(curProxy->backingStoreBoundsRect()) ||
                    safe_to_ignore_subset_rect(aaForQuad, filterForQuad, quad, *subsetForQuad)) {
                    subsetForQuad = nullptr;
                } else {
                    netSubset = TexSubset::kYes;
                }
            }

            FfiNormalizationParams proxyParams =
                    proxy_normalization_params(curProxy, set[q].fProxyView.origin());
            normalize_src_quad(proxyParams, &quad.fLocal);
            SkRect subset = normalize_and_inset_subset(filter, proxyParams, subsetForQuad);

            fViewCountPairs[p].fQuadCnt += this->appendQuad(&quad, set[q].fColor, subset);
        }

        SkASSERT((p + 1) == fMetadata.fProxyCount);
        SkASSERT(fQuads.count() == fMetadata.fTotalQuadCount);

        fMetadata.fAAType = static_cast<uint16_t>(netAAType);
        fMetadata.fFilter = static_cast<uint16_t>(netFilter);
        fMetadata.fSubset = static_cast<uint16_t>(netSubset);

        this->setBounds(bounds, HasAABloat(netAAType == GrAAType::kCoverage),
                        hasSubpixel ? IsHairline::kYes : IsHairline::kNo);
    }

    int appendQuad(DrawQuad* quad, const SkPMColor4f& color, const SkRect& subset) {
        DrawQuad extra;
        int quadCount = GrQuadUtils::ClipToW0(quad, &extra);
        if (quadCount == 0) {
            quad->fEdgeFlags = GrQuadAAFlags::kNone;
            quadCount = 1;
        }
        fQuads.append(quad->fDevice, {color, subset, quad->fEdgeFlags}, &quad->fLocal);
        if (quadCount > 1) {
            fQuads.append(extra.fDevice, {color, subset, extra.fEdgeFlags}, &extra.fLocal);
            fMetadata.fTotalQuadCount++;
        }
        return quadCount;
    }

    GrProgramInfo* programInfo() override {
        return fDesc ? fDesc->fProgramInfo : nullptr;
    }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        SkASSERT(fDesc);
        const GrBackendFormat& backendFormat = fViewCountPairs[0].fProxy->backendFormat();
        GrSamplerState samplerState(GrSamplerState::WrapMode::kClamp, fMetadata.filter());

        GrGeometryProcessor* gp = skgpu::ganesh::QuadPerEdgeAA::MakeTexturedProcessor(
                arena,
                fDesc->fVertexSpec,
                *caps->shaderCaps(),
                backendFormat,
                samplerState,
                fMetadata.fSwizzle,
                std::move(fTextureColorSpaceXform),
                fMetadata.saturate());

        SkASSERT(fDesc->fVertexSpec.vertexSize() == gp->vertexStride());

        fDesc->fProgramInfo = GrSimpleMeshDrawOpHelper::CreateProgramInfo(
                caps, arena, writeView, usesMSAASurface, std::move(appliedClip), dstProxyView, gp,
                GrProcessorSet::MakeEmptySet(), fDesc->fVertexSpec.primitiveType(),
                renderPassXferBarriers, colorLoadOp, GrPipeline::InputFlags::kNone);
    }

    void onPrePrepareDraws(GrRecordingContext* context,
                           const GrSurfaceProxyView& writeView,
                           GrAppliedClip* clip,
                           const GrDstProxyView& dstProxyView,
                           GrXferBarrierFlags renderPassXferBarriers,
                           GrLoadOp colorLoadOp) override {
        TRACE_EVENT0("skia.gpu", TRACE_FUNC);
        SkDEBUGCODE(this->validate();)
        SkASSERT(!fDesc);

        SkArenaAlloc* arena = context->priv().recordTimeAllocator();
        fDesc = arena->make<Desc>();
        this->characterize(fDesc);
        fDesc->allocatePrePreparedVertices(arena);
        FillInVertices(*context->priv().caps(), this, fDesc, fDesc->fPrePreparedVertices);

        this->INHERITED::onPrePrepareDraws(context, writeView, clip, dstProxyView,
                                           renderPassXferBarriers, colorLoadOp);
    }

    static void FillInVertices(const GrCaps& caps,
                               TextureOpImpl* texOp,
                               Desc* desc,
                               char* vertexData) {
        SkASSERT(vertexData);
        SkDEBUGCODE(int totQuadsSeen = 0;)
        SkDEBUGCODE(int totVerticesSeen = 0;)
        SkDEBUGCODE(const size_t vertexSize = desc->fVertexSpec.vertexSize();)
        SkDEBUGCODE(auto startMark{vertexData};)

        skgpu::ganesh::QuadPerEdgeAA::Tessellator tessellator(desc->fVertexSpec, vertexData);
        for (const auto& op : ChainRange<TextureOpImpl>(texOp)) {
            auto iter = op.fQuads.iterator();
            for (unsigned p = 0; p < op.fMetadata.fProxyCount; ++p) {
                const int quadCnt = op.fViewCountPairs[p].fQuadCnt;
                SkDEBUGCODE(int meshVertexCnt = quadCnt * desc->fVertexSpec.verticesPerQuad();)
                for (int i = 0; i < quadCnt && iter.next(); ++i) {
                    SkASSERT(iter.isLocalValid());
                    const ColorSubsetAndAA& info = iter.metadata();
                    tessellator.append(iter.deviceQuad(), iter.localQuad(), info.fColor,
                                       info.fSubsetRect, info.aaFlags());
                }
                SkASSERT((totVerticesSeen + meshVertexCnt) * vertexSize ==
                         (size_t)(tessellator.vertexMark() - startMark));
                SkDEBUGCODE(totQuadsSeen += quadCnt;)
                SkDEBUGCODE(totVerticesSeen += meshVertexCnt;)
                SkASSERT(totQuadsSeen * desc->fVertexSpec.verticesPerQuad() == totVerticesSeen);
            }
            SkASSERT(!iter.next());
        }
        SkASSERT(desc->totalSizeInBytes() == (size_t)(tessellator.vertexMark() - startMark));
        SkASSERT(totQuadsSeen == desc->fNumTotalQuads);
        SkASSERT(totVerticesSeen == desc->totalNumVertices());
    }

#ifdef SK_DEBUG
    static int validate_op(GrTextureType textureType,
                           GrAAType aaType,
                           skgpu::Swizzle swizzle,
                           const TextureOpImpl* op) {
        SkASSERT(op->fMetadata.fSwizzle == swizzle);
        int quadCount = 0;
        for (unsigned p = 0; p < op->fMetadata.fProxyCount; ++p) {
            auto* proxy = op->fViewCountPairs[p].fProxy->asTextureProxy();
            quadCount += op->fViewCountPairs[p].fQuadCnt;
            SkASSERT(proxy);
            SkASSERT(proxy->textureType() == textureType);
        }
        SkASSERT(aaType == op->fMetadata.aaType());
        return quadCount;
    }

    void validate() const override {
        auto textureType = fViewCountPairs[0].fProxy->asTextureProxy()->textureType();
        GrAAType aaType = fMetadata.aaType();
        skgpu::Swizzle swizzle = fMetadata.fSwizzle;
        int quadCount = validate_op(textureType, aaType, swizzle, this);
        for (const GrOp* tmp = this->prevInChain(); tmp; tmp = tmp->prevInChain()) {
            quadCount += validate_op(textureType, aaType, swizzle,
                                     static_cast<const TextureOpImpl*>(tmp));
        }
        for (const GrOp* tmp = this->nextInChain(); tmp; tmp = tmp->nextInChain()) {
            quadCount += validate_op(textureType, aaType, swizzle,
                                     static_cast<const TextureOpImpl*>(tmp));
        }
        SkASSERT(quadCount == this->numChainedQuads());
    }
#endif

#if defined(GPU_TEST_UTILS)
    int numQuads() const final { return this->totNumQuads(); }
#endif

    void characterize(Desc* desc) const {
        SkDEBUGCODE(this->validate();)

        GrQuad::Type quadType = GrQuad::Type::kAxisAligned;
        TexColorType colorType = TexColorType::kNone;
        GrQuad::Type srcQuadType = GrQuad::Type::kAxisAligned;
        TexSubset subset = TexSubset::kNo;
        GrAAType overallAAType = fMetadata.aaType();

        desc->fNumProxies = 0;
        desc->fNumTotalQuads = 0;
        int maxQuadsPerMesh = 0;

        for (const auto& op : ChainRange<TextureOpImpl>(this)) {
            if (op.fQuads.deviceQuadType() > quadType) {
                quadType = op.fQuads.deviceQuadType();
            }
            if (op.fQuads.localQuadType() > srcQuadType) {
                srcQuadType = op.fQuads.localQuadType();
            }
            if (op.fMetadata.subset() == TexSubset::kYes) {
                subset = TexSubset::kYes;
            }
            colorType = std::max(colorType, op.fMetadata.colorType());
            desc->fNumProxies += op.fMetadata.fProxyCount;
            for (unsigned p = 0; p < op.fMetadata.fProxyCount; ++p) {
                maxQuadsPerMesh = std::max(op.fViewCountPairs[p].fQuadCnt, maxQuadsPerMesh);
            }
            desc->fNumTotalQuads += op.totNumQuads();
            if (op.fMetadata.aaType() == GrAAType::kCoverage) {
                overallAAType = GrAAType::kCoverage;
            }
        }

        SkASSERT(desc->fNumTotalQuads == this->numChainedQuads());
        SkASSERT(!CombinedQuadCountWillOverflow(overallAAType, false, desc->fNumTotalQuads));

        auto indexBufferOption =
                skgpu::ganesh::QuadPerEdgeAA::CalcIndexBufferOption(overallAAType, maxQuadsPerMesh);

        desc->fVertexSpec = TexVertexSpec(quadType, colorType, srcQuadType, true,
                                          subset, overallAAType, true, indexBufferOption);

        SkASSERT(desc->fNumTotalQuads <=
                 skgpu::ganesh::QuadPerEdgeAA::QuadLimit(indexBufferOption));
    }

    int totNumQuads() const {
#ifdef SK_DEBUG
        int tmp = 0;
        for (unsigned p = 0; p < fMetadata.fProxyCount; ++p) {
            tmp += fViewCountPairs[p].fQuadCnt;
        }
        SkASSERT(tmp == fMetadata.fTotalQuadCount);
#endif
        return fMetadata.fTotalQuadCount;
    }

    int numChainedQuads() const {
        int numChainedQuads = this->totNumQuads();
        for (const GrOp* tmp = this->prevInChain(); tmp; tmp = tmp->prevInChain()) {
            numChainedQuads += ((const TextureOpImpl*)tmp)->totNumQuads();
        }
        for (const GrOp* tmp = this->nextInChain(); tmp; tmp = tmp->nextInChain()) {
            numChainedQuads += ((const TextureOpImpl*)tmp)->totNumQuads();
        }
        return numChainedQuads;
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        TRACE_EVENT0("skia.gpu", TRACE_FUNC);
        SkDEBUGCODE(this->validate();)
        SkASSERT(!fDesc || fDesc->fPrePreparedVertices);

        if (!fDesc) {
            SkArenaAlloc* arena = target->allocator();
            fDesc = arena->make<Desc>();
            this->characterize(fDesc);
            SkASSERT(!fDesc->fPrePreparedVertices);
        }

        size_t vertexSize = fDesc->fVertexSpec.vertexSize();
        void* vdata = target->makeVertexSpace(vertexSize, fDesc->totalNumVertices(),
                                              &fDesc->fVertexBuffer, &fDesc->fBaseVertex);
        if (!vdata) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }

        if (fDesc->fVertexSpec.needsIndexBuffer()) {
            fDesc->fIndexBuffer = skgpu::ganesh::QuadPerEdgeAA::GetIndexBuffer(
                    target, fDesc->fVertexSpec.indexBufferOption());
            if (!fDesc->fIndexBuffer) {
                SKIA_LOG_E("Could not allocate indices");
                return false;
            }
        }

        if (fDesc->fPrePreparedVertices) {
            memcpy(vdata, fDesc->fPrePreparedVertices, fDesc->totalSizeInBytes());
        } else {
            FillInVertices(target->caps(), this, fDesc, (char*)vdata);
        }
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (!fDesc->fVertexBuffer) {
            return false;
        }
        if (fDesc->fVertexSpec.needsIndexBuffer() && !fDesc->fIndexBuffer) {
            return false;
        }
        if (!fDesc->fProgramInfo) {
            this->createProgramInfo(flushState);
            if (!fDesc->fProgramInfo) {
                return false;
            }
        }

        flushState->bindPipelineAndScissorClip(*fDesc->fProgramInfo, chainBounds);
        flushState->bindBuffers(std::move(fDesc->fIndexBuffer), nullptr,
                                std::move(fDesc->fVertexBuffer));

        int totQuadsSeen = 0;
        SkDEBUGCODE(int numDraws = 0;)
        for (const auto& op : ChainRange<TextureOpImpl>(this)) {
            for (unsigned p = 0; p < op.fMetadata.fProxyCount; ++p) {
                const int quadCnt = op.fViewCountPairs[p].fQuadCnt;
                SkASSERT(numDraws < fDesc->fNumProxies);
                flushState->bindTextures(fDesc->fProgramInfo->geomProc(),
                                         *op.fViewCountPairs[p].fProxy,
                                         fDesc->fProgramInfo->pipeline());
                if (!skgpu::ganesh::QuadPerEdgeAA::IssueDraw(flushState->caps(),
                                                             flushState->opsRenderPass(),
                                                             fDesc->fVertexSpec,
                                                             totQuadsSeen,
                                                             quadCnt,
                                                             fDesc->totalNumVertices(),
                                                             fDesc->fBaseVertex)) {
                    return false;
                }
                totQuadsSeen += quadCnt;
                SkDEBUGCODE(++numDraws;)
            }
        }

        SkASSERT(totQuadsSeen == fDesc->fNumTotalQuads);
        SkASSERT(numDraws == fDesc->fNumProxies);
        return true;
    }

    void propagateCoverageAAThroughoutChain() {
        fMetadata.fAAType = static_cast<uint16_t>(GrAAType::kCoverage);
        for (GrOp* tmp = this->prevInChain(); tmp; tmp = tmp->prevInChain()) {
            auto tex = static_cast<TextureOpImpl*>(tmp);
            SkASSERT(tex->fMetadata.aaType() == GrAAType::kCoverage ||
                     tex->fMetadata.aaType() == GrAAType::kNone);
            tex->fMetadata.fAAType = static_cast<uint16_t>(GrAAType::kCoverage);
        }
        for (GrOp* tmp = this->nextInChain(); tmp; tmp = tmp->nextInChain()) {
            auto tex = static_cast<TextureOpImpl*>(tmp);
            SkASSERT(tex->fMetadata.aaType() == GrAAType::kCoverage ||
                     tex->fMetadata.aaType() == GrAAType::kNone);
            tex->fMetadata.fAAType = static_cast<uint16_t>(GrAAType::kCoverage);
        }
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        TRACE_EVENT0("skia.gpu", TRACE_FUNC);
        auto that = t->cast<TextureOpImpl>();

        SkDEBUGCODE(this->validate();)
        SkDEBUGCODE(that->validate();)

        const auto* thisProxy = fViewCountPairs[0].fProxy.get();
        const auto* thatProxy = that->fViewCountPairs[0].fProxy.get();

        FfiTextureOpCombineParams params{};
        params.has_desc_a = (fDesc != nullptr);
        params.has_desc_b = (that->fDesc != nullptr);
        params.subset_a = (fMetadata.subset() == TexSubset::kYes);
        params.subset_b = (that->fMetadata.subset() == TexSubset::kYes);
        params.xform_equal = GrColorSpaceXform::Equals(fTextureColorSpaceXform.get(),
                                                       that->fTextureColorSpaceXform.get());
        params.aa_a = static_cast<uint32_t>(fMetadata.aaType());
        params.aa_b = static_cast<uint32_t>(that->fMetadata.aaType());
        params.chained_quads_a = this->numChainedQuads();
        params.chained_quads_b = that->numChainedQuads();
        params.saturate_a = (fMetadata.saturate() == Saturate::kYes);
        params.saturate_b = (that->fMetadata.saturate() == Saturate::kYes);
        params.filter_a = static_cast<uint32_t>(fMetadata.filter());
        params.filter_b = static_cast<uint32_t>(that->fMetadata.filter());
        params.mipmap_a = static_cast<uint32_t>(fMetadata.mipmapMode());
        params.mipmap_b = static_cast<uint32_t>(that->fMetadata.mipmapMode());
        params.swizzle_a = fMetadata.fSwizzle.asKey();
        params.swizzle_b = that->fMetadata.fSwizzle.asKey();
        params.proxy_count_a = fMetadata.fProxyCount;
        params.proxy_count_b = that->fMetadata.fProxyCount;
        params.same_first_proxy = (thisProxy == thatProxy);
        params.proxies_compatible_dynamic =
                GrTextureProxy::ProxiesAreCompatibleAsDynamicState(thisProxy, thatProxy);
        params.dynamic_state_array_support =
                caps.dynamicStateArrayGeometryProcessorTextureSupport();

        bool upgradeToCoverageAAOnMerge = false;
        int32_t res = skia_rs_ganesh_ops_draw_texture_op_decide_combine(
                &params, &upgradeToCoverageAAOnMerge);
        if (res == 2) {
            return CombineResult::kCannotCombine;
        }
        if (res == 1) {
            return CombineResult::kMayChain;
        }

        fMetadata.fSubset |= that->fMetadata.fSubset;
        fMetadata.fColorType = std::max(fMetadata.fColorType, that->fMetadata.fColorType);

        fQuads.concat(that->fQuads);
        fViewCountPairs[0].fQuadCnt += that->fQuads.count();
        fMetadata.fTotalQuadCount += that->fQuads.count();

        if (upgradeToCoverageAAOnMerge) {
            this->propagateCoverageAAThroughoutChain();
            that->propagateCoverageAAThroughoutChain();
        }

        SkDEBUGCODE(this->validate();)
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString str = SkStringPrintf("# draws: %d\n", fQuads.count());
        auto iter = fQuads.iterator();
        for (unsigned p = 0; p < fMetadata.fProxyCount; ++p) {
            SkString proxyStr = fViewCountPairs[p].fProxy->dump();
            str.append(proxyStr);
            str.appendf(", Filter: %d, MM: %d\n",
                        static_cast<int>(fMetadata.fFilter),
                        static_cast<int>(fMetadata.fMipmapMode));
            for (int i = 0; i < fViewCountPairs[p].fQuadCnt && iter.next(); ++i) {
                const GrQuad* quad = iter.deviceQuad();
                GrQuad uv = iter.isLocalValid() ? *(iter.localQuad()) : GrQuad();
                const ColorSubsetAndAA& info = iter.metadata();
                str.appendf(
                        "%d: Color: 0x%08x, Subset(%d): [L: %.2f, T: %.2f, R: %.2f, B: %.2f]\n"
                        "  UVs  [(%.2f, %.2f), (%.2f, %.2f), (%.2f, %.2f), (%.2f, %.2f)]\n"
                        "  Quad [(%.2f, %.2f), (%.2f, %.2f), (%.2f, %.2f), (%.2f, %.2f)]\n",
                        i, info.fColor.toBytes_RGBA(), fMetadata.fSubset, info.fSubsetRect.fLeft,
                        info.fSubsetRect.fTop, info.fSubsetRect.fRight, info.fSubsetRect.fBottom,
                        quad->point(0).fX, quad->point(0).fY, quad->point(1).fX, quad->point(1).fY,
                        quad->point(2).fX, quad->point(2).fY, quad->point(3).fX, quad->point(3).fY,
                        uv.point(0).fX, uv.point(0).fY, uv.point(1).fX, uv.point(1).fY,
                        uv.point(2).fX, uv.point(2).fY, uv.point(3).fX, uv.point(3).fY);
            }
        }
        return str;
    }
#endif

    GrQuadBuffer<ColorSubsetAndAA> fQuads;
    sk_sp<GrColorSpaceXform> fTextureColorSpaceXform;
    Desc* fDesc;
    Metadata fMetadata;
    ViewCountPair fViewCountPairs[1];

    using INHERITED = GrMeshDrawOp;
};

}  // anonymous namespace

namespace skgpu::ganesh {

#if defined(GPU_TEST_UTILS)
uint32_t TextureOp::ClassID() {
    return TextureOpImpl::ClassID();
}
#endif

std::tuple<bool /* filter */, bool /* mipmap */> FilterAndMipmapHaveNoEffect(
        const GrQuad& srcQuad, const GrQuad& dstQuad) {
    FfiQuad sq = to_ffi_quad(srcQuad);
    FfiQuad dq = to_ffi_quad(dstQuad);
    bool mustFilter = true;
    bool mustMM = true;
    skia_rs_ganesh_ops_draw_filter_and_mipmap_have_no_effect(&sq, &dq, &mustFilter, &mustMM);
    return {mustFilter, mustMM};
}

GrOp::Owner TextureOp::Make(GrRecordingContext* context,
                            GrSurfaceProxyView proxyView,
                            SkAlphaType alphaType,
                            sk_sp<GrColorSpaceXform> textureXform,
                            GrSamplerState::Filter filter,
                            GrSamplerState::MipmapMode mm,
                            const SkPMColor4f& color,
                            Saturate saturate,
                            SkBlendMode blendMode,
                            GrAAType aaType,
                            DrawQuad* quad,
                            const SkRect* subset) {
    SkRect proxyBoundsRect;
    if (!subset && !proxyView.proxy()->isFunctionallyExact()) {
        proxyBoundsRect = proxyView.proxy()->getBoundsRect();
        subset = &proxyBoundsRect;
    }

    if (subset && subset->contains(proxyView.proxy()->backingStoreBoundsRect())) {
        subset = nullptr;
    }

    if (filter != GrSamplerState::Filter::kNearest || mm != GrSamplerState::MipmapMode::kNone) {
        auto [mustFilter, mustMM] = FilterAndMipmapHaveNoEffect(quad->fLocal, quad->fDevice);
        if (!mustFilter) {
            filter = GrSamplerState::Filter::kNearest;
        }
        if (!mustMM) {
            mm = GrSamplerState::MipmapMode::kNone;
        }
    }

    GrQuadUtils::ResolveAAType(aaType, quad->fEdgeFlags, quad->fDevice,
                               &aaType, &quad->fEdgeFlags);

    if (subset && safe_to_ignore_subset_rect(aaType, filter, *quad, *subset)) {
        subset = nullptr;
    }

    if (blendMode == SkBlendMode::kSrcOver) {
        return TextureOpImpl::Make(context, std::move(proxyView), std::move(textureXform), filter,
                                   mm, color, saturate, aaType, std::move(quad), subset);
    } else {
        GrSamplerState samplerState(GrSamplerState::WrapMode::kClamp, filter, mm);
        GrPaint paint;
        paint.setColor4f(color);
        paint.setXPFactory(GrXPFactory::FromBlendMode(blendMode));

        std::unique_ptr<GrFragmentProcessor> fp;
        const auto& caps = *context->priv().caps();
        if (subset) {
            SkRect localRect;
            if (aaType == GrAAType::kNone && quad->fLocal.asRect(&localRect)) {
                fp = GrTextureEffect::MakeSubset(std::move(proxyView), alphaType, SkMatrix::I(),
                                                 samplerState, *subset, localRect, caps);
            } else {
                fp = GrTextureEffect::MakeSubset(std::move(proxyView), alphaType, SkMatrix::I(),
                                                 samplerState, *subset, caps);
            }
        } else {
            fp = GrTextureEffect::Make(std::move(proxyView), alphaType, SkMatrix::I(), samplerState,
                                       caps);
        }
        fp = GrColorSpaceXformEffect::Make(std::move(fp), std::move(textureXform));
        fp = GrBlendFragmentProcessor::Make<SkBlendMode::kModulate>(std::move(fp), nullptr);
        if (saturate == Saturate::kYes) {
            fp = GrFragmentProcessor::ClampOutput(std::move(fp));
        }
        paint.setColorFragmentProcessor(std::move(fp));
        return ganesh::FillRectOp::Make(context, std::move(paint), aaType, quad);
    }
}

class TextureOp::BatchSizeLimiter {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    BatchSizeLimiter(ganesh::SurfaceDrawContext* sdc,
                     const GrClip* clip,
                     GrRecordingContext* rContext,
                     int numEntries,
                     GrSamplerState::Filter filter,
                     GrSamplerState::MipmapMode mm,
                     Saturate saturate,
                     SkCanvas::SrcRectConstraint constraint,
                     const SkMatrix& viewMatrix,
                     sk_sp<GrColorSpaceXform> textureColorSpaceXform)
            : fSDC(sdc)
            , fClip(clip)
            , fContext(rContext)
            , fFilter(filter)
            , fMipmapMode(mm)
            , fSaturate(saturate)
            , fConstraint(constraint)
            , fViewMatrix(viewMatrix)
            , fTextureColorSpaceXform(textureColorSpaceXform)
            , fNumLeft(numEntries) {}

    void createOp(GrTextureSetEntry set[], int clumpSize, GrAAType aaType) {
        int clumpProxyCount = proxy_run_count(&set[fNumClumped], clumpSize);
        GrOp::Owner op = TextureOpImpl::Make(fContext,
                                             &set[fNumClumped],
                                             clumpSize,
                                             clumpProxyCount,
                                             fFilter,
                                             fMipmapMode,
                                             fSaturate,
                                             aaType,
                                             fConstraint,
                                             fViewMatrix,
                                             fTextureColorSpaceXform);
        fSDC->addDrawOp(fClip, std::move(op));
        fNumLeft -= clumpSize;
        fNumClumped += clumpSize;
    }

    int numLeft() const { return fNumLeft; }
    int baseIndex() const { return fNumClumped; }

private:
    ganesh::SurfaceDrawContext* fSDC;
    const GrClip* fClip;
    GrRecordingContext* fContext;
    GrSamplerState::Filter fFilter;
    GrSamplerState::MipmapMode fMipmapMode;
    Saturate fSaturate;
    SkCanvas::SrcRectConstraint fConstraint;
    const SkMatrix& fViewMatrix;
    sk_sp<GrColorSpaceXform> fTextureColorSpaceXform;
    int fNumLeft;
    int fNumClumped = 0;
};

void TextureOp::AddTextureSetOps(ganesh::SurfaceDrawContext* sdc,
                                 const GrClip* clip,
                                 GrRecordingContext* context,
                                 GrTextureSetEntry set[],
                                 int cnt,
                                 int proxyRunCnt,
                                 GrSamplerState::Filter filter,
                                 GrSamplerState::MipmapMode mm,
                                 Saturate saturate,
                                 SkBlendMode blendMode,
                                 GrAAType aaType,
                                 SkCanvas::SrcRectConstraint constraint,
                                 const SkMatrix& viewMatrix,
                                 sk_sp<GrColorSpaceXform> textureColorSpaceXform,
                                 bool setMayHavePersp) {
    SkDEBUGCODE(TextureOpImpl::ValidateResourceLimits();)
    SkASSERT(proxy_run_count(set, cnt) == proxyRunCnt);

    if (blendMode != SkBlendMode::kSrcOver ||
        !context->priv().caps()->dynamicStateArrayGeometryProcessorTextureSupport()) {
        SkMatrix ctm;
        for (int i = 0; i < cnt; ++i) {
            ctm = viewMatrix;
            if (set[i].fPreViewMatrix) {
                ctm.preConcat(*set[i].fPreViewMatrix);
            }

            DrawQuad quad;
            quad.fEdgeFlags = set[i].fAAFlags;
            if (set[i].fDstClipQuad) {
                quad.fDevice = GrQuad::MakeFromSkQuad(set[i].fDstClipQuad, ctm);
                SkPoint srcPts[4];
                GrMapRectPoints(set[i].fDstRect, set[i].fSrcRect, set[i].fDstClipQuad, srcPts, 4);
                quad.fLocal = GrQuad::MakeFromSkQuad(srcPts, SkMatrix::I());
            } else {
                quad.fDevice = GrQuad::MakeFromRect(set[i].fDstRect, ctm);
                quad.fLocal = GrQuad(set[i].fSrcRect);
            }

            const SkRect* subset =
                    constraint == SkCanvas::kStrict_SrcRectConstraint ? &set[i].fSrcRect : nullptr;

            auto op = Make(context, set[i].fProxyView, set[i].fSrcAlphaType, textureColorSpaceXform,
                           filter, mm, set[i].fColor, saturate, blendMode, aaType, &quad, subset);
            sdc->addDrawOp(clip, std::move(op));
        }
        return;
    }

    if (!setMayHavePersp && cnt <= std::min(GrResourceProvider::MaxNumNonAAQuads(),
                                            GrResourceProvider::MaxNumAAQuads())) {
        auto op = TextureOpImpl::Make(context, set, cnt, proxyRunCnt, filter, mm, saturate, aaType,
                                      constraint, viewMatrix, std::move(textureColorSpaceXform));
        sdc->addDrawOp(clip, std::move(op));
        return;
    }

    BatchSizeLimiter state(sdc, clip, context, cnt, filter, mm, saturate, constraint, viewMatrix,
                           std::move(textureColorSpaceXform));

    bool hasPersp = viewMatrix.hasPerspective();
    std::vector<bool> prePerspVec;
    std::vector<uint32_t> aaFlagsVec;
    prePerspVec.reserve(cnt);
    aaFlagsVec.reserve(cnt);
    for (int i = 0; i < cnt; ++i) {
        prePerspVec.push_back(set[i].fPreViewMatrix && set[i].fPreViewMatrix->hasPerspective());
        aaFlagsVec.push_back(static_cast<uint32_t>(set[i].fAAFlags));
    }
    // std::vector<bool> is bit-packed; copy to contiguous bool array for FFI
    std::unique_ptr<bool[]> prePerspArr(new bool[cnt]);
    for (int i = 0; i < cnt; ++i) {
        prePerspArr[i] = prePerspVec[i];
    }

    while (state.numLeft() > 0) {
        int base = state.baseIndex();
        uint32_t clumpAA = static_cast<uint32_t>(aaType);
        size_t clumpSize = skia_rs_ganesh_ops_draw_texture_set_next_clump(
                static_cast<uint32_t>(aaType),
                hasPersp,
                static_cast<size_t>(state.numLeft()),
                prePerspArr.get() + base,
                aaFlagsVec.data() + base,
                &clumpAA);
        state.createOp(set, SkToInt(clumpSize), static_cast<GrAAType>(clumpAA));
    }
}

}  // namespace skgpu::ganesh

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(TextureOpImpl) {
    SkISize dims;
    dims.fHeight = random->nextULessThan(90) + 10;
    dims.fWidth = random->nextULessThan(90) + 10;
    auto origin = random->nextBool() ? kTopLeft_GrSurfaceOrigin : kBottomLeft_GrSurfaceOrigin;
    skgpu::Mipmapped mipmapped =
            random->nextBool() ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;
    SkBackingFit fit = SkBackingFit::kExact;
    if (mipmapped == skgpu::Mipmapped::kNo) {
        fit = random->nextBool() ? SkBackingFit::kApprox : SkBackingFit::kExact;
    }
    const GrBackendFormat format =
            context->priv().caps()->getDefaultBackendFormat(GrColorType::kRGBA_8888,
                                                            GrRenderable::kNo);
    GrProxyProvider* proxyProvider = context->priv().proxyProvider();
    sk_sp<GrTextureProxy> proxy = proxyProvider->createProxy(format,
                                                             dims,
                                                             GrRenderable::kNo,
                                                             1,
                                                             mipmapped,
                                                             fit,
                                                             skgpu::Budgeted::kNo,
                                                             GrProtected::kNo,
                                                             /*label=*/"TextureOp",
                                                             GrInternalSurfaceFlags::kNone);

    SkRect rect = GrTest::TestRect(random);
    SkRect srcRect;
    srcRect.fLeft = random->nextRangeScalar(0.f, proxy->width() / 2.f);
    srcRect.fRight = random->nextRangeScalar(0.f, proxy->width()) + proxy->width() / 2.f;
    srcRect.fTop = random->nextRangeScalar(0.f, proxy->height() / 2.f);
    srcRect.fBottom = random->nextRangeScalar(0.f, proxy->height()) + proxy->height() / 2.f;
    SkMatrix viewMatrix = GrTest::TestMatrixPreservesRightAngles(random);
    SkPMColor4f color = SkPMColor4f::FromBytes_RGBA(SkColorToPremulGrColor(random->nextU()));
    GrSamplerState::Filter filter = (GrSamplerState::Filter)random->nextULessThan(
            static_cast<uint32_t>(GrSamplerState::Filter::kLast) + 1);
    GrSamplerState::MipmapMode mm = GrSamplerState::MipmapMode::kNone;
    if (mipmapped == skgpu::Mipmapped::kYes) {
        mm = (GrSamplerState::MipmapMode)random->nextULessThan(
                static_cast<uint32_t>(GrSamplerState::MipmapMode::kLast) + 1);
    }

    auto texXform = GrTest::TestColorXform(random);
    GrAAType aaType = GrAAType::kNone;
    if (random->nextBool()) {
        aaType = (numSamples > 1) ? GrAAType::kMSAA : GrAAType::kCoverage;
    }
    GrQuadAAFlags aaFlags = GrQuadAAFlags::kNone;
    aaFlags |= random->nextBool() ? GrQuadAAFlags::kLeft : GrQuadAAFlags::kNone;
    aaFlags |= random->nextBool() ? GrQuadAAFlags::kTop : GrQuadAAFlags::kNone;
    aaFlags |= random->nextBool() ? GrQuadAAFlags::kRight : GrQuadAAFlags::kNone;
    aaFlags |= random->nextBool() ? GrQuadAAFlags::kBottom : GrQuadAAFlags::kNone;
    bool useSubset = random->nextBool();
    auto saturate = random->nextBool() ? skgpu::ganesh::TextureOp::Saturate::kYes
                                       : skgpu::ganesh::TextureOp::Saturate::kNo;
    GrSurfaceProxyView proxyView(
            std::move(proxy), origin,
            context->priv().caps()->getReadSwizzle(format, GrColorType::kRGBA_8888));
    auto alphaType = static_cast<SkAlphaType>(
            random->nextRangeU(kUnknown_SkAlphaType + 1, kLastEnum_SkAlphaType));

    DrawQuad quad = {GrQuad::MakeFromRect(rect, viewMatrix), GrQuad(srcRect), aaFlags};
    return skgpu::ganesh::TextureOp::Make(context, std::move(proxyView), alphaType,
                                          std::move(texXform), filter, mm, color, saturate,
                                          SkBlendMode::kSrcOver, aaType, &quad,
                                          useSubset ? &srcRect : nullptr);
}
#endif

// ============================================================================
// 2. DrawAtlasOp
// ============================================================================

namespace {

class DrawAtlasOpImpl final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    DrawAtlasOpImpl(GrProcessorSet* processorSet, const SkPMColor4f& color,
                    const SkMatrix& viewMatrix, GrAAType aaType, int spriteCount,
                    const SkRSXform* xforms, const SkRect* rects, const SkColor* colors)
            : GrMeshDrawOp(ClassID()), fHelper(processorSet, aaType), fColor(color) {
        SkASSERT(xforms);
        SkASSERT(rects);
        SkASSERT(spriteCount >= 0);

        fViewMatrix = viewMatrix;
        Geometry& installedGeo = fGeoData.push_back();
        installedGeo.fColor = color;
        fHasColors = SkToBool(colors);

        float bounds4[4] = {0, 0, 0, 0};
        if (!skia_rs_ganesh_ops_draw_atlas_build_vertices(
                    color.vec(),
                    static_cast<size_t>(spriteCount),
                    reinterpret_cast<const float*>(xforms),
                    reinterpret_cast<const float*>(rects),
                    colors,
                    bounds4,
                    copy_tarray_u8_cb,
                    &installedGeo.fVerts)) {
            return;
        }

        fQuadCount = spriteCount;
        SkRect bounds = SkRect::MakeLTRB(bounds4[0], bounds4[1], bounds4[2], bounds4[3]);
        this->setTransformedBounds(bounds, viewMatrix, HasAABloat::kNo, IsHairline::kNo);
    }

    const char* name() const override { return "DrawAtlasOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override {
        return fHelper.fixedFunctionFlags();
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        GrProcessorAnalysisColor gpColor;
        if (this->hasColors()) {
            gpColor.setToUnknown();
        } else {
            gpColor.setToConstant(fColor);
        }
        auto result = fHelper.finalizeProcessors(caps, clip, clampType,
                                                 GrProcessorAnalysisCoverage::kNone, &gpColor);
        if (gpColor.isConstant(&fColor)) {
            fHasColors = false;
        }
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
        using namespace GrDefaultGeoProcFactory;
        Color gpColor(this->color());
        if (this->hasColors()) {
            gpColor.fType = Color::kPremulGrColorAttribute_Type;
        }
        GrGeometryProcessor* gp = GrDefaultGeoProcFactory::Make(
                arena, gpColor, Coverage::kSolid_Type,
                LocalCoords::kHasExplicit_Type, this->viewMatrix());

        fProgramInfo = fHelper.createProgramInfo(caps, arena, writeView, usesMSAASurface,
                                                 std::move(appliedClip), dstProxyView, gp,
                                                 GrPrimitiveType::kTriangles,
                                                 renderPassXferBarriers, colorLoadOp);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }

        int instanceCount = fGeoData.size();
        size_t vertexStride = fProgramInfo->geomProc().vertexStride();
        int numQuads = this->quadCount();
        QuadHelper helper(target, vertexStride, numQuads);
        void* verts = helper.vertices();
        if (!verts) {
            SKIA_LOG_E("Could not allocate vertices");
            return false;
        }

        uint8_t* vertPtr = reinterpret_cast<uint8_t*>(verts);
        for (int i = 0; i < instanceCount; i++) {
            const Geometry& args = fGeoData[i];
            size_t allocSize = args.fVerts.size();
            memcpy(vertPtr, args.fVerts.begin(), allocSize);
            vertPtr += allocSize;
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

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (const auto& geo : fGeoData) {
            string.appendf("Color: 0x%08x, Quads: %d\n", geo.fColor.toBytes_RGBA(),
                           geo.fVerts.size() / 4);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    const SkPMColor4f& color() const { return fColor; }
    const SkMatrix& viewMatrix() const { return fViewMatrix; }
    bool hasColors() const { return fHasColors; }
    int quadCount() const { return fQuadCount; }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        auto that = t->cast<DrawAtlasOpImpl>();
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds())) {
            return CombineResult::kCannotCombine;
        }
        if (!SkMatrixPriv::CheapEqual(this->viewMatrix(), that->viewMatrix())) {
            return CombineResult::kCannotCombine;
        }
        if (this->hasColors() != that->hasColors()) {
            return CombineResult::kCannotCombine;
        }
        if (!this->hasColors() && this->color() != that->color()) {
            return CombineResult::kCannotCombine;
        }

        SkSafeMath safeMath;
        int newQuadCount = safeMath.addInt(fQuadCount, that->quadCount());
        if (!safeMath) {
            return CombineResult::kCannotCombine;
        }

        fGeoData.push_back_n(that->fGeoData.size(), that->fGeoData.begin());
        fQuadCount = newQuadCount;
        return CombineResult::kMerged;
    }

    struct Geometry {
        SkPMColor4f fColor;
        TArray<uint8_t, true> fVerts;
    };

    STArray<1, Geometry, true> fGeoData;
    Helper fHelper;
    SkMatrix fViewMatrix;
    SkPMColor4f fColor;
    int fQuadCount;
    bool fHasColors;

    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;
};

}  // anonymous namespace

namespace skgpu::ganesh::DrawAtlasOp {

GrOp::Owner Make(GrRecordingContext* context,
                 GrPaint&& paint,
                 const SkMatrix& viewMatrix,
                 GrAAType aaType,
                 int spriteCount,
                 const SkRSXform* xforms,
                 const SkRect* rects,
                 const SkColor* colors) {
    return GrSimpleMeshDrawOpHelper::FactoryHelper<DrawAtlasOpImpl>(context, std::move(paint),
                                                                    viewMatrix, aaType,
                                                                    spriteCount, xforms,
                                                                    rects, colors);
}

}  // namespace skgpu::ganesh::DrawAtlasOp

#if defined(GPU_TEST_UTILS)

static SkRSXform atlas_random_xform(SkRandom* random) {
    static const SkScalar kMinExtent = -100.f;
    static const SkScalar kMaxExtent = 100.f;
    static const SkScalar kMinScale = 0.1f;
    static const SkScalar kMaxScale = 100.f;
    static const SkScalar kMinRotate = -SK_ScalarPI;
    static const SkScalar kMaxRotate = SK_ScalarPI;
    return SkRSXform::MakeFromRadians(random->nextRangeScalar(kMinScale, kMaxScale),
                                      random->nextRangeScalar(kMinRotate, kMaxRotate),
                                      random->nextRangeScalar(kMinExtent, kMaxExtent),
                                      random->nextRangeScalar(kMinExtent, kMaxExtent),
                                      random->nextRangeScalar(kMinExtent, kMaxExtent),
                                      random->nextRangeScalar(kMinExtent, kMaxExtent));
}

static SkRect atlas_random_texRect(SkRandom* random) {
    static const SkScalar kMinCoord = 0.0f;
    static const SkScalar kMaxCoord = 1024.f;
    SkRect texRect = SkRect::MakeLTRB(random->nextRangeScalar(kMinCoord, kMaxCoord),
                                      random->nextRangeScalar(kMinCoord, kMaxCoord),
                                      random->nextRangeScalar(kMinCoord, kMaxCoord),
                                      random->nextRangeScalar(kMinCoord, kMaxCoord));
    texRect.sort();
    return texRect;
}

static void atlas_randomize_params(uint32_t count, SkRandom* random, TArray<SkRSXform>* xforms,
                                   TArray<SkRect>* texRects, TArray<GrColor>* colors,
                                   bool hasColors) {
    for (uint32_t v = 0; v < count; v++) {
        xforms->push_back(atlas_random_xform(random));
        texRects->push_back(atlas_random_texRect(random));
        if (hasColors) {
            colors->push_back(GrTest::RandomColor(random));
        }
    }
}

GR_DRAW_OP_TEST_DEFINE(DrawAtlasOp) {
    uint32_t spriteCount = random->nextRangeU(1, 100);
    TArray<SkRSXform> xforms(spriteCount);
    TArray<SkRect> texRects(spriteCount);
    TArray<GrColor> colors;
    bool hasColors = random->nextBool();

    atlas_randomize_params(spriteCount, random, &xforms, &texRects, &colors, hasColors);

    SkMatrix viewMatrix = GrTest::TestMatrix(random);
    GrAAType aaType = GrAAType::kNone;
    if (numSamples > 1 && random->nextBool()) {
        aaType = GrAAType::kMSAA;
    }

    return skgpu::ganesh::DrawAtlasOp::Make(context,
                                            std::move(paint),
                                            viewMatrix,
                                            aaType,
                                            spriteCount,
                                            xforms.begin(),
                                            texRects.begin(),
                                            hasColors ? colors.begin() : nullptr);
}

#endif

// ============================================================================
// 3. DrawMeshOp
// ============================================================================

namespace {

GrPrimitiveType mesh_primitive_type(SkMesh::Mode mode) {
    int32_t p = skia_rs_ganesh_ops_draw_mesh_mode_to_prim_type(static_cast<int32_t>(mode));
    SkASSERT(p >= 0);
    return static_cast<GrPrimitiveType>(p);
}

using MeshAttributeType = SkMeshSpecification::Attribute::Type;

GrVertexAttribType mesh_attrib_type(MeshAttributeType type) {
    int32_t t = skia_rs_ganesh_ops_draw_mesh_attrib_type(static_cast<int32_t>(type));
    SkASSERT(t >= 0);
    return static_cast<GrVertexAttribType>(t);
}

class MeshGP : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(
            SkArenaAlloc* arena,
            sk_sp<SkMeshSpecification> spec,
            sk_sp<GrColorSpaceXform> colorSpaceXform,
            const SkMatrix& viewMatrix,
            const std::optional<SkPMColor4f>& color,
            bool needsLocalCoords,
            sk_sp<const SkData> uniforms,
            SkSpan<std::unique_ptr<GrFragmentProcessor>> children) {
        return arena->make([&](void* ptr) {
            return new (ptr) MeshGP(std::move(spec),
                                    std::move(colorSpaceXform),
                                    viewMatrix,
                                    std::move(color),
                                    needsLocalCoords,
                                    std::move(uniforms),
                                    children);
        });
    }

    const char* name() const override { return "MeshGP"; }

    void addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const override {
        b->add32(SkMeshSpecificationPriv::Hash(*fSpec), "custom mesh spec hash");
        b->add32(ProgramImpl::ComputeMatrixKey(caps, fViewMatrix), "view matrix key");
        if (SkMeshSpecificationPriv::GetColorType(*fSpec) !=
            SkMeshSpecificationPriv::ColorType::kNone) {
            b->add32(GrColorSpaceXform::XformKey(fColorSpaceXform.get()), "colorspace xform key");
        }
        for (const std::unique_ptr<GrFragmentProcessor>& fp : fChildren) {
            if (fp) {
                fp->addToKey(caps, b);
            } else {
                b->addBool(false, "null effect");
            }
        }
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        return std::make_unique<Impl>();
    }

private:
    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            const auto& mgp = geomProc.cast<MeshGP>();
            SetTransform(pdman, shaderCaps, fViewMatrixUniform, mgp.fViewMatrix, &fViewMatrix);
            fColorSpaceHelper.setData(pdman, mgp.fColorSpaceXform.get());
            if (fColorUniform.isValid()) {
                pdman.set4fv(fColorUniform, 1, mgp.fColor.vec());
            }
            if (mgp.fUniforms) {
                pdman.setRuntimeEffectUniforms(mgp.fSpec->uniforms(),
                                               SkSpan(fSpecUniformHandles),
                                               mgp.fUniforms->data());
            }
            for (size_t index = 0; index < mgp.fChildren.size(); ++index) {
                if (const GrFragmentProcessor* fp = mgp.fChildren[index].get()) {
                    GrFragmentProcessor::ProgramImpl* impl = fChildImpls[index].get();
                    SkASSERT(impl);
                    fp->visitWithImpls([&](const GrFragmentProcessor& fp,
                                           GrFragmentProcessor::ProgramImpl& impl) {
                                           impl.setData(pdman, fp);
                                       },
                                       *impl);
                }
            }
        }

    private:
        class MeshCallbacks : public SkSL::PipelineStage::Callbacks {
        public:
            SK_ONLY_STACK_ALLOCATABLE;

            MeshCallbacks(Impl* self,
                          const MeshGP& gp,
                          GrGLSLShaderBuilder* builder,
                          GrGLSLUniformHandler* uniformHandler,
                          const char* mainName,
                          const SkSL::Context& context)
                    : fSelf(self)
                    , fGP(gp)
                    , fBuilder(builder)
                    , fUniformHandler(uniformHandler)
                    , fMainName(mainName)
                    , fContext(context) {}

            std::string declareUniform(const SkSL::VarDeclaration* decl) override {
                const SkSL::Variable* var = decl->var();
                if (var->type().isOpaque()) {
                    SkASSERT(var->type().isEffectChild());
                    return std::string(var->name());
                }

                const SkSL::Type* type = &var->type();
                bool isArray = false;
                if (type->isArray()) {
                    type = &type->componentType();
                    isArray = true;
                }

                SkSLType gpuType;
                SkAssertResult(SkSL::type_to_sksltype(fContext, *type, &gpuType));

                SkString name(var->name());
                const SkSpan<const SkMeshSpecification::Uniform> uniforms = fGP.fSpec->uniforms();
                auto it = std::find_if(uniforms.begin(),
                                       uniforms.end(),
                                       [&name](SkMeshSpecification::Uniform uniform) {
                    return uniform.name == std::string_view(name.c_str(), name.size());
                });
                SkASSERT(it != uniforms.end());

                size_t handleIdx = std::distance(uniforms.begin(), it);
                UniformHandle* handle = &fSelf->fSpecUniformHandles[handleIdx];
                if (handle->isValid()) {
                    const GrShaderVar& uniformVar = fUniformHandler->getUniformVariable(*handle);
                    return std::string(uniformVar.getName().c_str());
                }

                const SkMeshSpecification::Uniform& uniform = *it;
                GrShaderFlags shaderFlags = kNone_GrShaderFlags;
                if (uniform.flags & SkMeshSpecification::Uniform::Flags::kVertex_Flag) {
                    shaderFlags |= kVertex_GrShaderFlag;
                }
                if (uniform.flags & SkMeshSpecification::Uniform::Flags::kFragment_Flag) {
                    shaderFlags |= kFragment_GrShaderFlag;
                }
                SkASSERT(shaderFlags != kNone_GrShaderFlags);

                const char* mangledName = nullptr;
                *handle = fUniformHandler->addUniformArray(&fGP,
                                                           shaderFlags,
                                                           gpuType,
                                                           name.c_str(),
                                                           isArray ? var->type().columns() : 0,
                                                           &mangledName);
                return std::string(mangledName);
            }

            std::string getMangledName(const char* name) override {
                return std::string(fBuilder->getMangledFunctionName(name).c_str());
            }

            std::string getMainName() override { return fMainName; }

            void defineFunction(const char* decl, const char* body, bool isMain) override {
                fBuilder->emitFunction(decl, body);
            }

            void declareFunction(const char* decl) override {
                fBuilder->emitFunctionPrototype(decl);
            }

            void defineStruct(const char* definition) override {
                fBuilder->definitionAppend(definition);
            }

            void declareGlobal(const char* declaration) override {
                fBuilder->definitionAppend(declaration);
            }

            std::string sampleShader(int index, std::string coords) override {
                const GrFragmentProcessor* fp = fGP.fChildren[index].get();
                if (!fp) {
                    return "half4(0)";
                }
                GrFragmentProcessor::ProgramImpl* impl = fSelf->fChildImpls[index].get();
                SkASSERT(impl);
                return fBuilder->getProgramBuilder()->invokeFP(*fp,
                                                               *impl,
                                                               /*inputColor=*/"half4(0)",
                                                               /*destColor=*/"half4(1)",
                                                               coords.c_str());
            }

            std::string sampleColorFilter(int index, std::string color) override {
                const GrFragmentProcessor* fp = fGP.fChildren[index].get();
                if (!fp) {
                    return color;
                }
                GrFragmentProcessor::ProgramImpl* impl = fSelf->fChildImpls[index].get();
                SkASSERT(impl);
                return fBuilder->getProgramBuilder()->invokeFP(*fp,
                                                               *impl,
                                                               color.c_str(),
                                                               /*destColor=*/"half4(1)",
                                                               /*coords=*/"float2(0)");
            }

            std::string sampleBlender(int index, std::string src, std::string dst) override {
                const GrFragmentProcessor* fp = fGP.fChildren[index].get();
                if (!fp) {
                    return SkSL::String::printf("blend_src_over(%s, %s)", src.c_str(), dst.c_str());
                }
                GrFragmentProcessor::ProgramImpl* impl = fSelf->fChildImpls[index].get();
                SkASSERT(impl);
                return fBuilder->getProgramBuilder()->invokeFP(*fp,
                                                               *impl,
                                                               src.c_str(),
                                                               dst.c_str(),
                                                               /*coords=*/"float2(0)");
            }

            std::string toLinearSrgb(std::string color) override {
                SK_ABORT("Color transform intrinsics not allowed.");
            }

            std::string fromLinearSrgb(std::string color) override {
                SK_ABORT("Color transform intrinsics not allowed.");
            }

            Impl* fSelf;
            const MeshGP& fGP;
            GrGLSLShaderBuilder* fBuilder;
            GrGLSLUniformHandler* fUniformHandler;
            const char* fMainName;
            const SkSL::Context& fContext;
        };

        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const MeshGP& mgp = args.fGeomProc.cast<MeshGP>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
            SkSpan<std::unique_ptr<GrFragmentProcessor>> children = mgp.fChildren;

            fChildImpls.reserve_exact(children.size());
            for (const std::unique_ptr<GrFragmentProcessor>& fp : children) {
                fChildImpls.push_back(fp ? fp->makeProgramImpl() : nullptr);
            }

            SkASSERT(fSpecUniformHandles.empty());
            fSpecUniformHandles.reserve_exact(mgp.fSpec->uniforms().size());
            fSpecUniformHandles.push_back_n(mgp.fSpec->uniforms().size());

            SkMeshSpecificationPriv::ColorType meshColorType =
                    SkMeshSpecificationPriv::GetColorType(*mgp.fSpec);
            int passthroughLCVaryingIndex =
                    SkMeshSpecificationPriv::PassthroughLocalCoordsVaryingIndex(*mgp.fSpec);

            bool needUserFS = (passthroughLCVaryingIndex < 0 && mgp.fNeedsLocalCoords) ||
                              meshColorType != SkMeshSpecificationPriv::ColorType::kNone;

            if (!needUserFS && !mgp.fNeedsLocalCoords) {
                passthroughLCVaryingIndex = -1;
            }

            SkSpan<const SkMeshSpecification::Varying> specVaryings =
                    SkMeshSpecificationPriv::Varyings(*mgp.fSpec);

            varyingHandler->emitAttributes(mgp);

            SkString userVertName = vertBuilder->getMangledFunctionName("custom_mesh_vs");
            const SkSL::Program* customVS = SkMeshSpecificationPriv::VS(*mgp.fSpec);
            MeshCallbacks vsCallbacks(this, mgp, vertBuilder, uniformHandler,
                                      userVertName.c_str(), *customVS->fContext);
            SkSL::PipelineStage::ConvertProgram(*customVS, "", "", "", &vsCallbacks);

            vertBuilder->codeAppendf("%s attributes;",
                                     vsCallbacks.getMangledName("Attributes").c_str());
            {
                size_t i = 0;
                SkASSERT(mgp.vertexAttributes().count() == (int)mgp.fSpec->attributes().size());
                for (auto attr : mgp.vertexAttributes()) {
                    vertBuilder->codeAppendf("attributes.%s = %s;",
                                             mgp.fSpec->attributes()[i++].name.c_str(),
                                             attr.name());
                }
            }

            vertBuilder->codeAppendf("%s varyings = %s(attributes);",
                                     vsCallbacks.getMangledName("Varyings").c_str(),
                                     userVertName.c_str());

            if (passthroughLCVaryingIndex >= 0 &&
                SkMeshSpecificationPriv::VaryingIsDead(*mgp.fSpec, passthroughLCVaryingIndex)) {
                vertBuilder->codeAppendf("float2 local = varyings.%s\n;",
                                         specVaryings[passthroughLCVaryingIndex].name.c_str());
                gpArgs->fLocalCoordVar = GrShaderVar("local", SkSLType::kFloat2);
                gpArgs->fLocalCoordShader = kVertex_GrShaderType;
            }

            struct RealVarying {
                size_t specIndex;
                GrGLSLVarying varying;
            };
            STArray<SkMeshSpecification::kMaxVaryings, RealVarying> realVaryings;
            if (needUserFS) {
                for (size_t i = 0; i < specVaryings.size(); ++i) {
                    const auto& v = specVaryings[i];
                    if (SkMeshSpecificationPriv::VaryingIsDead(*mgp.fSpec, i)) {
                        continue;
                    }
                    RealVarying rv{i, SkMeshSpecificationPriv::VaryingTypeAsSLType(v.type)};
                    realVaryings.push_back(rv);
                    varyingHandler->addVarying(v.name.c_str(), &realVaryings.back().varying);
                    vertBuilder->codeAppendf("%s = varyings.%s;",
                                             realVaryings.back().varying.vsOut(),
                                             v.name.c_str());
                    if (passthroughLCVaryingIndex == SkToInt(i)) {
                        SkASSERT(gpArgs->fLocalCoordVar.getType() == SkSLType::kVoid);
                        gpArgs->fLocalCoordVar = realVaryings.back().varying.vsOutVar();
                        gpArgs->fLocalCoordShader = kVertex_GrShaderType;
                    }
                }
            }

            vertBuilder->codeAppend("float2 pos = varyings.position;");
            WriteOutputPosition(vertBuilder, uniformHandler, *args.fShaderCaps, gpArgs,
                                "pos", mgp.fViewMatrix, &fViewMatrixUniform);

            int samplerIndex = 0;
            for (size_t fpIdx = 0; fpIdx < mgp.fChildren.size(); ++fpIdx) {
                if (const GrFragmentProcessor* fp = mgp.fChildren[fpIdx].get()) {
                    GrFragmentProcessor::ProgramImpl* impl = fChildImpls[fpIdx].get();
                    SkASSERT(impl);
                    fp->visitWithImpls([&](const GrFragmentProcessor& fp,
                                           GrFragmentProcessor::ProgramImpl& impl) {
                                if (fp.asTextureEffect()) {
                                    static_cast<GrTextureEffect::Impl&>(impl).setSamplerHandle(
                                            args.fTexSamplers[samplerIndex++]);
                                }
                            },
                            *impl);
                    args.fFragBuilder->getProgramBuilder()->advanceStage();
                    args.fFragBuilder->getProgramBuilder()->writeFPFunction(*fp, *impl);
                }
            }

            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            fragBuilder->codeAppendf("const half4 %s = half4(1);", args.fOutputCoverage);

            SkString userFragName = fragBuilder->getMangledFunctionName("custom_mesh_fs");
            const SkSL::Program* customFS = SkMeshSpecificationPriv::FS(*mgp.fSpec);
            MeshCallbacks fsCallbacks(this, mgp, fragBuilder, uniformHandler,
                                      userFragName.c_str(), *customFS->fContext);
            SkSL::PipelineStage::ConvertProgram(*customFS, "", "", "", &fsCallbacks);

            const char* uniformColorName = nullptr;
            if (mgp.fColor != SK_PMColor4fILLEGAL) {
                fColorUniform = uniformHandler->addUniform(nullptr,
                                                           kFragment_GrShaderFlag,
                                                           SkSLType::kHalf4,
                                                           "color",
                                                           &uniformColorName);
            }
            if (meshColorType == SkMeshSpecificationPriv::ColorType::kNone) {
                SkASSERT(uniformColorName);
                fragBuilder->codeAppendf("%s = %s;", args.fOutputColor, uniformColorName);
            }

            if (needUserFS) {
                fragBuilder->codeAppendf("%s varyings;",
                                         fsCallbacks.getMangledName("Varyings").c_str());
                for (const auto& rv : realVaryings) {
                    const auto& v = specVaryings[rv.specIndex];
                    fragBuilder->codeAppendf("varyings.%s = %s;",
                                             v.name.c_str(),
                                             rv.varying.vsOut());
                }

                SkString local;
                if (gpArgs->fLocalCoordVar.getType() == SkSLType::kVoid && mgp.fNeedsLocalCoords) {
                    gpArgs->fLocalCoordVar = GrShaderVar("local", SkSLType::kFloat2);
                    gpArgs->fLocalCoordShader = kFragment_GrShaderType;
                    local = "float2 local = ";
                }
                if (meshColorType == SkMeshSpecificationPriv::ColorType::kNone) {
                    fragBuilder->codeAppendf("%s%s(varyings);",
                                             local.c_str(),
                                             userFragName.c_str());
                } else {
                    fColorSpaceHelper.emitCode(uniformHandler,
                                               mgp.fColorSpaceXform.get(),
                                               kFragment_GrShaderFlag);
                    if (meshColorType == SkMeshSpecificationPriv::ColorType::kFloat4) {
                        fragBuilder->codeAppendf("float4 color;");
                    } else {
                        SkASSERT(meshColorType == SkMeshSpecificationPriv::ColorType::kHalf4);
                        fragBuilder->codeAppendf("half4 color;");
                    }

                    fragBuilder->codeAppendf("%s%s(varyings, color);",
                                             local.c_str(),
                                             userFragName.c_str());
                    const char* color = uniformColorName ? uniformColorName : "half4(color)";
                    SkString xformedColor;
                    fragBuilder->appendColorGamutXform(&xformedColor, color, &fColorSpaceHelper);
                    fragBuilder->codeAppendf("%s = %s;", args.fOutputColor, xformedColor.c_str());
                }
            }
            SkASSERT(!mgp.fNeedsLocalCoords ||
                     gpArgs->fLocalCoordVar.getType() == SkSLType::kFloat2);
        }

    private:
        std::optional<SkMatrix> fViewMatrix;
        STArray<2, std::unique_ptr<GrFragmentProcessor::ProgramImpl>> fChildImpls;
        UniformHandle fViewMatrixUniform;
        UniformHandle fColorUniform;
        STArray<8, UniformHandle> fSpecUniformHandles;
        GrGLSLColorSpaceXformHelper fColorSpaceHelper;
    };

    MeshGP(sk_sp<SkMeshSpecification> spec,
           sk_sp<GrColorSpaceXform> colorSpaceXform,
           const SkMatrix& viewMatrix,
           const std::optional<SkPMColor4f>& color,
           bool needsLocalCoords,
           sk_sp<const SkData> uniforms,
           SkSpan<std::unique_ptr<GrFragmentProcessor>> children)
            : INHERITED(kVerticesGP_ClassID)
            , fSpec(std::move(spec))
            , fUniforms(std::move(uniforms))
            , fChildren(children)
            , fViewMatrix(viewMatrix)
            , fColorSpaceXform(std::move(colorSpaceXform))
            , fNeedsLocalCoords(needsLocalCoords) {
        fColor = color.value_or(SK_PMColor4fILLEGAL);
        for (const auto& srcAttr : fSpec->attributes()) {
            fAttributes.emplace_back(srcAttr.name.c_str(),
                                     mesh_attrib_type(srcAttr.type),
                                     SkMeshSpecificationPriv::AttrTypeAsSLType(srcAttr.type),
                                     srcAttr.offset);
        }
        this->setVertexAttributes(fAttributes.data(), fAttributes.size(), fSpec->stride());

        for (const std::unique_ptr<GrFragmentProcessor>& fp : fChildren) {
            if (fp) {
                fp->visitTextureEffects([&](const GrTextureEffect& te) {
                    fTextureSamplers.push_back({te.samplerState(),
                                                te.view().proxy()->backendFormat(),
                                                te.view().swizzle()});
                });
            }
        }
        this->setTextureSamplerCnt(fTextureSamplers.size());
    }

    const TextureSampler& onTextureSampler(int index) const override {
        return fTextureSamplers[index];
    }

    sk_sp<SkMeshSpecification> fSpec;
    sk_sp<const SkData> fUniforms;
    SkSpan<std::unique_ptr<GrFragmentProcessor>> fChildren;
    TArray<TextureSampler> fTextureSamplers;
    std::vector<Attribute> fAttributes;
    SkMatrix fViewMatrix;
    SkPMColor4f fColor;
    sk_sp<GrColorSpaceXform> fColorSpaceXform;
    bool fNeedsLocalCoords;

    using INHERITED = GrGeometryProcessor;
};

static SkMeshSpecification* make_vertices_spec(bool hasColors, bool hasTex) {
    using Attribute = SkMeshSpecification::Attribute;
    using Varying = SkMeshSpecification::Varying;

    SkString vs, fs;
    size_t stride = 0;
    skia_rs_ganesh_ops_draw_mesh_make_vertices_sksl(
            hasColors, hasTex,
            append_sk_string_cb, &vs,
            append_sk_string_cb, &fs,
            &stride);

    std::vector<Attribute> attributes;
    attributes.reserve(3);
    attributes.push_back({Attribute::Type::kFloat2, 0, SkString{"pos"}});
    size_t size = 8;

    std::vector<Varying> varyings;
    if (hasColors) {
        attributes.push_back({Attribute::Type::kUByte4_unorm, size, SkString{"color"}});
        varyings.push_back({Varying::Type::kHalf4, SkString{"color"}});
        size += 4;
    }
    if (hasTex) {
        attributes.push_back({Attribute::Type::kFloat2, size, SkString{"tex"}});
        varyings.push_back({Varying::Type::kFloat2, SkString{"tex"}});
        size += 8;
    }
    SkASSERT(size == stride);

    auto [spec, error] = SkMeshSpecification::Make(SkSpan(attributes),
                                                   stride,
                                                   SkSpan(varyings),
                                                   vs,
                                                   fs);
    SkASSERT(spec);
    return spec.release();
}

class MeshOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    MeshOp(GrProcessorSet* processorSet,
           const SkPMColor4f& color,
           const SkMesh& mesh,
           TArray<std::unique_ptr<GrFragmentProcessor>> children,
           GrAAType aaType,
           sk_sp<GrColorSpaceXform> colorSpaceXform,
           const SkMatrix& viewMatrix)
            : INHERITED(ClassID())
            , fHelper(processorSet, aaType)
            , fPrimitiveType(mesh_primitive_type(mesh.mode()))
            , fColorSpaceXform(std::move(colorSpaceXform))
            , fColor(color)
            , fViewMatrix(viewMatrix) {
        fMeshes.emplace_back(mesh);
        fSpecification = mesh.refSpec();
        fUniforms = SkRuntimeEffectPriv::TransformUniforms(
                mesh.spec()->uniforms(), mesh.refUniforms(), mesh.spec()->colorSpace());
        fChildren = std::move(children);
        fVertexCount = fMeshes.back().vertexCount();
        fIndexCount = fMeshes.back().indexCount();
        this->setTransformedBounds(mesh.bounds(), fViewMatrix, HasAABloat::kNo, IsHairline::kNo);
    }

    MeshOp(GrProcessorSet* processorSet,
           const SkPMColor4f& color,
           sk_sp<SkVertices> vertices,
           const GrPrimitiveType* overridePrimitiveType,
           GrAAType aaType,
           sk_sp<GrColorSpaceXform> colorSpaceXform,
           const SkMatrix& viewMatrix)
            : INHERITED(ClassID())
            , fHelper(processorSet, aaType)
            , fColorSpaceXform(std::move(colorSpaceXform))
            , fColor(color)
            , fViewMatrix(viewMatrix) {
        int attrs = (vertices->priv().hasColors() ? 0b01 : 0b00) |
                    (vertices->priv().hasTexCoords() ? 0b10 : 0b00);
        switch (attrs) {
            case 0b00: {
                static const SkMeshSpecification* kSpec = make_vertices_spec(false, false);
                fSpecification = sk_ref_sp(kSpec);
                break;
            }
            case 0b01: {
                static const SkMeshSpecification* kSpec = make_vertices_spec(true, false);
                fSpecification = sk_ref_sp(kSpec);
                break;
            }
            case 0b10: {
                static const SkMeshSpecification* kSpec = make_vertices_spec(false, true);
                fSpecification = sk_ref_sp(kSpec);
                break;
            }
            case 0b11: {
                static const SkMeshSpecification* kSpec = make_vertices_spec(true, true);
                fSpecification = sk_ref_sp(kSpec);
                break;
            }
        }
        SkASSERT(fSpecification);

        if (overridePrimitiveType) {
            fPrimitiveType = *overridePrimitiveType;
        } else {
            switch (vertices->priv().mode()) {
                case SkVertices::kTriangles_VertexMode:
                    fPrimitiveType = GrPrimitiveType::kTriangles;
                    break;
                case SkVertices::kTriangleStrip_VertexMode:
                    fPrimitiveType = GrPrimitiveType::kTriangleStrip;
                    break;
                case SkVertices::kTriangleFan_VertexMode:
                    SkUNREACHABLE;
            }
        }

        IsHairline isHairline = IsHairline::kNo;
        if (GrIsPrimTypeLines(fPrimitiveType) || fPrimitiveType == GrPrimitiveType::kPoints) {
            isHairline = IsHairline::kYes;
        }
        this->setTransformedBounds(vertices->bounds(), fViewMatrix, HasAABloat::kNo, isHairline);

        fMeshes.emplace_back(std::move(vertices), fViewMatrix);
        fVertexCount = fMeshes.back().vertexCount();
        fIndexCount = fMeshes.back().indexCount();
    }

    const char* name() const override { return "MeshOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        for (const std::unique_ptr<GrFragmentProcessor>& fp : fChildren) {
            if (fp) {
                fp->visitTextureEffects([&](const GrTextureEffect& te) {
                    func(te.view().proxy(), te.view().mipmapped());
                });
            }
        }
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override {
        return fHelper.fixedFunctionFlags();
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        GrProcessorAnalysisColor gpColor;
        gpColor.setToUnknown();
        auto result = fHelper.finalizeProcessors(caps, clip, clampType,
                                                 GrProcessorAnalysisCoverage::kNone, &gpColor);
        if (gpColor.isConstant(&fColor)) {
            fIgnoreSpecColor = true;
        }
        return result;
    }

private:
    GrProgramInfo* programInfo() override { return fProgramInfo; }

    GrGeometryProcessor* makeGP(SkArenaAlloc* arena) {
        std::optional<SkPMColor4f> color;
        if (fIgnoreSpecColor || !SkMeshSpecificationPriv::HasColors(*fSpecification)) {
            color.emplace(fColor);
        }
        const SkMatrix& vm = fViewMatrix == SkMatrix::InvalidMatrix() ? SkMatrix::I() : fViewMatrix;
        return MeshGP::Make(arena,
                            fSpecification,
                            fColorSpaceXform,
                            vm,
                            color,
                            fHelper.usesLocalCoords(),
                            fUniforms,
                            SkSpan(fChildren));
    }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        fProgramInfo = fHelper.createProgramInfo(caps,
                                                 arena,
                                                 writeView,
                                                 usesMSAASurface,
                                                 std::move(appliedClip),
                                                 dstProxyView,
                                                 this->makeGP(arena),
                                                 fPrimitiveType,
                                                 renderPassXferBarriers,
                                                 colorLoadOp);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        size_t vertexStride = fSpecification->stride();
        sk_sp<const GrBuffer> vertexBuffer;
        int firstVertex;
        std::tie(vertexBuffer, firstVertex) = fMeshes[0].gpuVB();

        if (!vertexBuffer) {
            skgpu::VertexWriter verts = target->makeVertexWriter(vertexStride,
                                                                 fVertexCount,
                                                                 &vertexBuffer,
                                                                 &firstVertex);
            if (!verts) SK_UNLIKELY {
                SKIA_LOG_E("Could not allocate vertices");
                return false;
            }

            bool transform = fViewMatrix == SkMatrix::InvalidMatrix();
            for (const auto& m : fMeshes) {
                m.writeVertices(verts, *fSpecification, transform);
            }
        } else {
            SkASSERT(fMeshes.size() == 1);
            SkASSERT(firstVertex % fSpecification->stride() == 0);
            firstVertex /= fSpecification->stride();
        }

        sk_sp<const GrBuffer> indexBuffer;
        int firstIndex = 0;

        std::tie(indexBuffer, firstIndex) = fMeshes[0].gpuIB();
        if (fIndexCount && !indexBuffer) {
            uint16_t* indices = target->makeIndexSpace(fIndexCount, &indexBuffer, &firstIndex);
            if (!indices) SK_UNLIKELY {
                SKIA_LOG_E("Could not allocate indices");
                return false;
            }
            std::copy_n(fMeshes[0].indices(), fMeshes[0].indexCount(), indices);
            int voffset = fMeshes[0].vertexCount();
            int ioffset = fMeshes[0].indexCount();
            for (int m = 1; m < fMeshes.size(); ++m) {
                for (int i = 0; i < fMeshes[m].indexCount(); ++i) {
                    indices[ioffset++] = fMeshes[m].indices()[i] + voffset;
                }
                voffset += fMeshes[m].vertexCount();
            }
            SkASSERT(voffset == fVertexCount);
            SkASSERT(ioffset == fIndexCount);
        } else if (indexBuffer) {
            SkASSERT(fMeshes.size() == 1);
            SkASSERT(firstIndex % sizeof(uint16_t) == 0);
            firstIndex /= sizeof(uint16_t);
        }

        SkASSERT(!fMesh);
        fMesh = target->allocMesh();

        if (indexBuffer) {
            fMesh->setIndexed(std::move(indexBuffer),
                              fIndexCount,
                              firstIndex,
                              /*minIndexValue=*/0,
                              fVertexCount - 1,
                              GrPrimitiveRestart::kNo,
                              std::move(vertexBuffer),
                              firstVertex);
        } else {
            fMesh->set(std::move(vertexBuffer), fVertexCount, firstVertex);
        }
        return true;
    }

    bool onExecute(GrOpFlushState* flushState, const SkRect& chainBounds) override {
        if (!fMesh) {
            return true;
        }
        if (!fProgramInfo) {
            this->createProgramInfo(flushState);
            if (!fProgramInfo) {
                return false;
            }
        }

        TArray<GrSurfaceProxy*> geomProcTextures;
        for (const std::unique_ptr<GrFragmentProcessor>& fp : fChildren) {
            if (fp) {
                fp->visitTextureEffects([&](const GrTextureEffect& te) {
                    geomProcTextures.push_back(te.view().proxy());
                });
            }
        }

        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(fProgramInfo->geomProc(),
                                 geomProcTextures.data(),
                                 fProgramInfo->pipeline());
        return flushState->drawMesh(*fMesh);
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override { return {}; }
#endif

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps& caps) override {
        auto that = t->cast<MeshOp>();
        bool mustCpuTransform = false;
        bool ok = skia_rs_ganesh_ops_draw_mesh_can_combine(
                fMeshes[0].isFromVertices(),
                that->fMeshes[0].isFromVertices(),
                static_cast<int32_t>(fPrimitiveType),
                static_cast<int32_t>(that->fPrimitiveType),
                fVertexCount,
                that->fVertexCount,
                fIndexCount,
                that->fIndexCount,
                SkMeshSpecificationPriv::Hash(*this->fSpecification),
                SkMeshSpecificationPriv::Hash(*that->fSpecification),
                SkMeshSpecificationPriv::HasColors(*fSpecification),
                fColor.vec(),
                that->fColor.vec(),
                fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds()),
                fViewMatrix == that->fViewMatrix,
                fHelper.usesLocalCoords(),
                fMeshes[0].isFromVertices() && fMeshes[0].vertices()->priv().hasTexCoords(),
                this->fViewMatrix.isFinite() && this->fViewMatrix.hasPerspective(),
                that->fViewMatrix.isFinite() && that->fViewMatrix.hasPerspective(),
                &mustCpuTransform);
        if (!ok) {
            return CombineResult::kCannotCombine;
        }
        if (mustCpuTransform) {
            fViewMatrix = SkMatrix::InvalidMatrix();
        }

        SkASSERT(fSpecification->uniforms().empty());
        SkASSERT(GrColorSpaceXform::Equals(fColorSpaceXform.get(), that->fColorSpaceXform.get()));

        fMeshes.move_back_n(that->fMeshes.size(), that->fMeshes.begin());
        fVertexCount += that->fVertexCount;
        fIndexCount += that->fIndexCount;
        return CombineResult::kMerged;
    }

    class Mesh {
    public:
        Mesh() = delete;
        explicit Mesh(const SkMesh& mesh) {
            new (&fMeshData) MeshData();
            SkASSERT(mesh.vertexBuffer());
            fMeshData.vb = sk_ref_sp(static_cast<SkMeshPriv::VB*>(mesh.vertexBuffer()));
            if (mesh.indexBuffer()) {
                fMeshData.ib = sk_ref_sp(static_cast<SkMeshPriv::IB*>(mesh.indexBuffer()));
            }
            fMeshData.vcount = mesh.vertexCount();
            fMeshData.voffset = mesh.vertexOffset();
            fMeshData.icount = mesh.indexCount();
            fMeshData.ioffset = mesh.indexOffset();

            if (fMeshData.vb->peek()) {
                auto data = SkTAddOffset<const void>(fMeshData.vb->peek(), fMeshData.voffset);
                size_t size = fMeshData.vcount * mesh.spec()->stride();
                fMeshData.vb = SkMeshPriv::CpuVertexBuffer::Make(data, size);
                fMeshData.voffset = 0;
            }
            if (fMeshData.ib && fMeshData.ib->peek()) {
                auto data = SkTAddOffset<const void>(fMeshData.ib->peek(), fMeshData.ioffset);
                size_t size = fMeshData.icount * sizeof(uint16_t);
                fMeshData.ib = SkMeshPriv::CpuIndexBuffer::Make(data, size);
                fMeshData.ioffset = 0;
            }
        }
        Mesh(sk_sp<SkVertices> vertices, const SkMatrix& viewMatrix)
                : fVertices(std::move(vertices)), fViewMatrix(viewMatrix) {
            SkASSERT(fVertices);
        }
        Mesh(const Mesh&) = delete;
        Mesh(Mesh&& that) {
            fVertices = std::move(that.fVertices);
            if (fVertices) {
                fViewMatrix = that.fViewMatrix;
                new (&that.fMeshData) MeshData();
            } else {
                fMeshData = std::move(that.fMeshData);
            }
        }
        Mesh& operator=(const Mesh&) = delete;
        Mesh& operator=(Mesh&&) = delete;
        ~Mesh() {
            if (!this->isFromVertices()) {
                fMeshData.~MeshData();
            }
        }

        bool isFromVertices() const { return SkToBool(fVertices); }

        const SkVertices* vertices() const {
            SkASSERT(this->isFromVertices());
            return fVertices.get();
        }

        std::tuple<sk_sp<const GrGpuBuffer>, size_t> gpuVB() const {
            if (this->isFromVertices()) {
                return {};
            }
            SkASSERT(fMeshData.vb);
            if (!fMeshData.vb->isGaneshBacked()) {
                return {nullptr, 0};
            }
            if (auto buf = static_cast<const SkMeshPriv::GaneshVertexBuffer*>(fMeshData.vb.get())) {
                return {buf->asGpuBuffer(), fMeshData.voffset};
            }
            return {};
        }

        std::tuple<sk_sp<const GrGpuBuffer>, size_t> gpuIB() const {
            if (this->isFromVertices() || !fMeshData.ib) {
                return {};
            }
            if (!fMeshData.ib->isGaneshBacked()) {
                return {nullptr, 0};
            }
            if (auto buf = static_cast<const SkMeshPriv::GaneshIndexBuffer*>(fMeshData.ib.get())) {
                return {buf->asGpuBuffer(), fMeshData.ioffset};
            }
            return {};
        }

        void writeVertices(skgpu::VertexWriter& writer,
                           const SkMeshSpecification& spec,
                           bool transform) const {
            SkASSERT(!transform || this->isFromVertices());
            if (this->isFromVertices()) {
                int vcount = fVertices->priv().vertexCount();
                if (vcount > 0) {
                    float m9[9];
                    matrix_to_9(fViewMatrix, m9);
                    std::vector<uint8_t> tmp(static_cast<size_t>(vcount) * spec.stride());
                    size_t written = skia_rs_ganesh_ops_draw_mesh_write_sk_vertices(
                            static_cast<size_t>(vcount),
                            reinterpret_cast<const float*>(fVertices->priv().positions()),
                            fVertices->priv().hasColors() ? fVertices->priv().colors() : nullptr,
                            fVertices->priv().hasTexCoords()
                                    ? reinterpret_cast<const float*>(fVertices->priv().texCoords())
                                    : nullptr,
                            SkMeshSpecificationPriv::HasColors(spec),
                            transform,
                            m9,
                            tmp.data());
                    writer << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(tmp.data()),
                                                         written);
                }
            } else {
                const void* data = fMeshData.vb->peek();
                if (data) {
                    auto vdata = SkTAddOffset<const char>(data, fMeshData.voffset);
                    writer << skgpu::VertexWriter::Array(vdata, spec.stride() * fMeshData.vcount);
                }
            }
        }

        int vertexCount() const {
            return this->isFromVertices() ? fVertices->priv().vertexCount() : fMeshData.vcount;
        }

        const uint16_t* indices() const {
            if (this->isFromVertices()) {
                return fVertices->priv().indices();
            }
            if (!fMeshData.ib) {
                return nullptr;
            }
            auto data = fMeshData.ib->peek();
            if (!data) {
                return nullptr;
            }
            return SkTAddOffset<const uint16_t>(data, fMeshData.ioffset);
        }

        int indexCount() const {
            return this->isFromVertices() ? fVertices->priv().indexCount() : fMeshData.icount;
        }

        using sk_is_trivially_relocatable = std::true_type;

    private:
        struct MeshData {
            sk_sp<const SkMeshPriv::VB> vb;
            sk_sp<const SkMeshPriv::IB> ib;
            size_t vcount = 0;
            size_t icount = 0;
            size_t voffset = 0;
            size_t ioffset = 0;
            static_assert(::sk_is_trivially_relocatable<decltype(vb)>::value);
            static_assert(::sk_is_trivially_relocatable<decltype(ib)>::value);
            using sk_is_trivially_relocatable = std::true_type;
        };

        sk_sp<SkVertices> fVertices;
        union {
            SkMatrix fViewMatrix;
            MeshData fMeshData;
        };
        static_assert(::sk_is_trivially_relocatable<decltype(fVertices)>::value);
        static_assert(::sk_is_trivially_relocatable<decltype(fViewMatrix)>::value);
    };

    Helper fHelper;
    sk_sp<SkMeshSpecification> fSpecification;
    bool fIgnoreSpecColor = false;
    GrPrimitiveType fPrimitiveType;
    STArray<1, Mesh> fMeshes;
    sk_sp<GrColorSpaceXform> fColorSpaceXform;
    SkPMColor4f fColor;
    SkMatrix fViewMatrix;
    sk_sp<const SkData> fUniforms;
    int fVertexCount;
    int fIndexCount;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;
    TArray<std::unique_ptr<GrFragmentProcessor>> fChildren;

    using INHERITED = GrMeshDrawOp;
};

}  // anonymous namespace

namespace skgpu::ganesh::DrawMeshOp {

GrOp::Owner Make(GrRecordingContext* context,
                 GrPaint&& paint,
                 const SkMesh& mesh,
                 TArray<std::unique_ptr<GrFragmentProcessor>> children,
                 const SkMatrix& viewMatrix,
                 GrAAType aaType,
                 sk_sp<GrColorSpaceXform> colorSpaceXform) {
    return GrSimpleMeshDrawOpHelper::FactoryHelper<MeshOp>(context,
                                                           std::move(paint),
                                                           mesh,
                                                           std::move(children),
                                                           aaType,
                                                           std::move(colorSpaceXform),
                                                           viewMatrix);
}

GrOp::Owner Make(GrRecordingContext* context,
                 GrPaint&& paint,
                 sk_sp<SkVertices> vertices,
                 const GrPrimitiveType* overridePrimitiveType,
                 const SkMatrix& viewMatrix,
                 GrAAType aaType,
                 sk_sp<GrColorSpaceXform> colorSpaceXform) {
    return GrSimpleMeshDrawOpHelper::FactoryHelper<MeshOp>(context,
                                                           std::move(paint),
                                                           std::move(vertices),
                                                           overridePrimitiveType,
                                                           aaType,
                                                           std::move(colorSpaceXform),
                                                           viewMatrix);
}

}  // namespace skgpu::ganesh::DrawMeshOp

// ============================================================================
// 4. DashOp
// ============================================================================

using DashAAMode = skgpu::ganesh::DashOp::AAMode;

#if defined(GPU_TEST_UTILS)
constexpr int kDashAAModeCnt = static_cast<int>(skgpu::ganesh::DashOp::AAMode::kCoverageWithMSAA) + 1;
#endif

namespace skgpu::ganesh::DashOp {

namespace {

enum DashCap {
    kRound_DashCap,
    kNonRound_DashCap,
};

GrGeometryProcessor* make_dash_gp(SkArenaAlloc* arena,
                                  const SkPMColor4f&,
                                  DashAAMode aaMode,
                                  DashCap cap,
                                  const SkMatrix& localMatrix,
                                  bool usesLocalCoords);

class DashOpImpl final : public GrMeshDrawOp {
public:
    DEFINE_OP_CLASS_ID

    struct LineData {
        SkMatrix fViewMatrix;
        SkMatrix fSrcRotInv;
        SkPoint fPtsRot[2];
        SkScalar fSrcStrokeWidth;
        SkScalar fPhase;
        SkScalar fIntervals[2];
        SkScalar fParallelScale;
        SkScalar fPerpendicularScale;
    };

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const LineData& geometry,
                            SkPaint::Cap cap,
                            DashAAMode aaMode,
                            bool fullDash,
                            const GrUserStencilSettings* stencilSettings) {
        return GrOp::Make<DashOpImpl>(context, std::move(paint), geometry, cap,
                                      aaMode, fullDash, stencilSettings);
    }

    const char* name() const override { return "DashOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fProcessorSet.visitProxies(func);
        }
    }

    FixedFunctionFlags fixedFunctionFlags() const override {
        FixedFunctionFlags flags = FixedFunctionFlags::kNone;
        if (DashAAMode::kCoverageWithMSAA == fAAMode) {
            flags |= FixedFunctionFlags::kUsesHWAA;
        }
        if (fStencilSettings != &GrUserStencilSettings::kUnused) {
            flags |= FixedFunctionFlags::kUsesStencil;
        }
        return flags;
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps, const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        GrProcessorAnalysisCoverage coverage = GrProcessorAnalysisCoverage::kSingleChannel;
        auto analysis = fProcessorSet.finalize(fColor, coverage, clip, fStencilSettings, caps,
                                               clampType, &fColor);
        fUsesLocalCoords = analysis.usesLocalCoords();
        return analysis;
    }

private:
    friend class GrOp;

    DashOpImpl(GrPaint&& paint, const LineData& geometry, SkPaint::Cap cap, DashAAMode aaMode,
               bool fullDash, const GrUserStencilSettings* stencilSettings)
            : GrMeshDrawOp(ClassID())
            , fStencilSettings(stencilSettings)
            , fColor(paint.getColor4f())
            , fCap(cap)
            , fAAMode(aaMode)
            , fProcessorSet(std::move(paint))
            , fFullDash(fullDash) {
        fLines.push_back(geometry);

        SkScalar halfStrokeWidth = 0.5f * geometry.fSrcStrokeWidth;
        SkScalar xBloat = SkPaint::kButt_Cap == cap ? 0 : halfStrokeWidth;
        SkRect bounds;
        bounds.set(geometry.fPtsRot[0], geometry.fPtsRot[1]);
        bounds.outset(xBloat, halfStrokeWidth);

        SkMatrix& combinedMatrix = fLines[0].fSrcRotInv;
        combinedMatrix.postConcat(geometry.fViewMatrix);

        IsHairline zeroArea = geometry.fSrcStrokeWidth ? IsHairline::kNo : IsHairline::kYes;
        HasAABloat aaBloat = (aaMode == DashAAMode::kNone) ? HasAABloat::kNo : HasAABloat::kYes;
        this->setTransformedBounds(bounds, combinedMatrix, aaBloat, zeroArea);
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
        DashCap capType = (this->cap() == SkPaint::kRound_Cap) ? kRound_DashCap : kNonRound_DashCap;

        GrGeometryProcessor* gp;
        if (this->fullDash()) {
            gp = make_dash_gp(arena, this->color(), this->aaMode(), capType,
                              this->viewMatrix(), fUsesLocalCoords);
        } else {
            using namespace GrDefaultGeoProcFactory;
            Color color(this->color());
            LocalCoords::Type localCoordsType =
                    fUsesLocalCoords ? LocalCoords::kUsePosition_Type : LocalCoords::kUnused_Type;
            gp = MakeForDeviceSpace(arena,
                                    color,
                                    Coverage::kSolid_Type,
                                    localCoordsType,
                                    this->viewMatrix());
        }

        if (!gp) {
            SkDebugf("Could not create GrGeometryProcessor\n");
            return;
        }

        fProgramInfo = GrSimpleMeshDrawOpHelper::CreateProgramInfo(caps,
                                                                   arena,
                                                                   writeView,
                                                                   usesMSAASurface,
                                                                   std::move(appliedClip),
                                                                   dstProxyView,
                                                                   gp,
                                                                   std::move(fProcessorSet),
                                                                   GrPrimitiveType::kTriangles,
                                                                   renderPassXferBarriers,
                                                                   colorLoadOp,
                                                                   GrPipeline::InputFlags::kNone,
                                                                   fStencilSettings);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        if (!fProgramInfo) {
            this->createProgramInfo(target);
            if (!fProgramInfo) {
                return false;
            }
        }

        int instanceCount = fLines.size();
        std::vector<FfiDashLineData> ffiLines(instanceCount);
        for (int i = 0; i < instanceCount; ++i) {
            const LineData& l = fLines[i];
            matrix_to_9(l.fViewMatrix, ffiLines[i].view_matrix);
            matrix_to_9(l.fSrcRotInv, ffiLines[i].src_rot_inv);
            ffiLines[i].pts_rot[0] = l.fPtsRot[0].fX;
            ffiLines[i].pts_rot[1] = l.fPtsRot[0].fY;
            ffiLines[i].pts_rot[2] = l.fPtsRot[1].fX;
            ffiLines[i].pts_rot[3] = l.fPtsRot[1].fY;
            ffiLines[i].src_stroke_width = l.fSrcStrokeWidth;
            ffiLines[i].phase = l.fPhase;
            ffiLines[i].intervals[0] = l.fIntervals[0];
            ffiLines[i].intervals[1] = l.fIntervals[1];
            ffiLines[i].parallel_scale = l.fParallelScale;
            ffiLines[i].perpendicular_scale = l.fPerpendicularScale;
        }

        int32_t totalRectCount = 0;
        std::vector<uint8_t> vertBytes;
        if (!skia_rs_ganesh_ops_draw_dash_prepare_vertices(
                    ffiLines.data(),
                    static_cast<size_t>(instanceCount),
                    static_cast<int32_t>(this->cap()),
                    static_cast<int32_t>(this->aaMode()),
                    this->fullDash(),
                    &totalRectCount,
                    copy_vec_u8_cb,
                    &vertBytes)) {
            return false;
        }
        if (!totalRectCount) {
            return true;
        }

        QuadHelper helper(target, fProgramInfo->geomProc().vertexStride(), totalRectCount);
        void* verts = helper.vertices();
        if (!verts) {
            return false;
        }
        SkASSERT(vertBytes.size() ==
                 static_cast<size_t>(totalRectCount) * 4 * fProgramInfo->geomProc().vertexStride());
        memcpy(verts, vertBytes.data(), vertBytes.size());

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
        auto that = t->cast<DashOpImpl>();
        if (fProcessorSet != that->fProcessorSet) {
            return CombineResult::kCannotCombine;
        }
        if (this->aaMode() != that->aaMode()) {
            return CombineResult::kCannotCombine;
        }
        if (this->fullDash() != that->fullDash()) {
            return CombineResult::kCannotCombine;
        }
        if (this->cap() != that->cap()) {
            return CombineResult::kCannotCombine;
        }
        if (this->color() != that->color()) {
            return CombineResult::kCannotCombine;
        }
        if (fUsesLocalCoords && !SkMatrixPriv::CheapEqual(this->viewMatrix(), that->viewMatrix())) {
            return CombineResult::kCannotCombine;
        }
        fLines.push_back_n(that->fLines.size(), that->fLines.begin());
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (const auto& geo : fLines) {
            string.appendf("Pt0: [%.2f, %.2f], Pt1: [%.2f, %.2f], Width: %.2f, Ival0: %.2f, "
                           "Ival1 : %.2f, Phase: %.2f\n",
                           geo.fPtsRot[0].fX, geo.fPtsRot[0].fY,
                           geo.fPtsRot[1].fX, geo.fPtsRot[1].fY,
                           geo.fSrcStrokeWidth,
                           geo.fIntervals[0],
                           geo.fIntervals[1],
                           geo.fPhase);
        }
        string += fProcessorSet.dumpProcessors();
        return string;
    }
#endif

    const SkPMColor4f& color() const { return fColor; }
    const SkMatrix& viewMatrix() const { return fLines[0].fViewMatrix; }
    DashAAMode aaMode() const { return fAAMode; }
    bool fullDash() const { return fFullDash; }
    SkPaint::Cap cap() const { return fCap; }

    STArray<1, LineData, true> fLines;
    const GrUserStencilSettings* fStencilSettings;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    SkPMColor4f fColor;
    SkPaint::Cap fCap;
    DashAAMode fAAMode;
    GrProcessorSet fProcessorSet;
    bool fUsesLocalCoords : 1;
    bool fFullDash : 1;
};

class DashingCircleEffect : public GrGeometryProcessor {
public:
    typedef SkPathEffectBase::DashInfo DashInfo;

    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     const SkPMColor4f& color,
                                     DashAAMode aaMode,
                                     const SkMatrix& localMatrix,
                                     bool usesLocalCoords) {
        return arena->make([&](void* ptr) {
            return new (ptr) DashingCircleEffect(color, aaMode, localMatrix, usesLocalCoords);
        });
    }

    const char* name() const override { return "DashingCircleEffect"; }

    void addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const override {
        uint32_t key = skia_rs_ganesh_ops_draw_dash_effect_key(
                fUsesLocalCoords,
                static_cast<int32_t>(fAAMode),
                ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix));
        b->add32(key);
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        return std::make_unique<Impl>();
    }

private:
    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            const DashingCircleEffect& dce = geomProc.cast<DashingCircleEffect>();
            if (dce.fColor != fColor) {
                pdman.set4fv(fColorUniform, 1, dce.fColor.vec());
                fColor = dce.fColor;
            }
            SetTransform(pdman, shaderCaps, fLocalMatrixUniform, dce.fLocalMatrix, &fLocalMatrix);
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const DashingCircleEffect& dce = args.fGeomProc.cast<DashingCircleEffect>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

            varyingHandler->emitAttributes(dce);

            GrGLSLVarying dashParams(SkSLType::kHalf3);
            varyingHandler->addVarying("DashParam", &dashParams);
            vertBuilder->codeAppendf("%s = %s;", dashParams.vsOut(), dce.fInDashParams.name());

            GrGLSLVarying circleParams(SkSLType::kHalf2);
            varyingHandler->addVarying("CircleParams", &circleParams);
            vertBuilder->codeAppendf("%s = %s;", circleParams.vsOut(), dce.fInCircleParams.name());

            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            this->setupUniformColor(fragBuilder, uniformHandler, args.fOutputColor, &fColorUniform);

            WriteOutputPosition(vertBuilder, gpArgs, dce.fInPosition.name());
            if (dce.fUsesLocalCoords) {
                WriteLocalCoord(vertBuilder, uniformHandler, *args.fShaderCaps, gpArgs,
                                dce.fInPosition.asShaderVar(), dce.fLocalMatrix,
                                &fLocalMatrixUniform);
            }

            skia_rs_ganesh_ops_draw_dashing_circle_emit_fs(
                    static_cast<int32_t>(dce.fAAMode),
                    dashParams.fsIn(),
                    circleParams.fsIn(),
                    args.fOutputCoverage,
                    append_frag_cb,
                    fragBuilder);
        }

        std::optional<SkMatrix> fLocalMatrix;
        SkPMColor4f fColor = SK_PMColor4fILLEGAL;
        UniformHandle fParamUniform;
        UniformHandle fColorUniform;
        UniformHandle fLocalMatrixUniform;
    };

    DashingCircleEffect(const SkPMColor4f& color,
                        DashAAMode aaMode,
                        const SkMatrix& localMatrix,
                        bool usesLocalCoords)
            : INHERITED(kDashingCircleEffect_ClassID)
            , fColor(color)
            , fLocalMatrix(localMatrix)
            , fUsesLocalCoords(usesLocalCoords)
            , fAAMode(aaMode) {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInDashParams = {"inDashParams", kFloat3_GrVertexAttribType, SkSLType::kHalf3};
        fInCircleParams = {"inCircleParams", kFloat2_GrVertexAttribType, SkSLType::kHalf2};
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 3);
    }

    SkPMColor4f fColor;
    SkMatrix fLocalMatrix;
    bool fUsesLocalCoords;
    DashAAMode fAAMode;

    Attribute fInPosition;
    Attribute fInDashParams;
    Attribute fInCircleParams;

    GR_DECLARE_GEOMETRY_PROCESSOR_TEST

    using INHERITED = GrGeometryProcessor;
};

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(DashingCircleEffect)

#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* DashingCircleEffect::TestCreate(GrProcessorTestData* d) {
    DashAAMode aaMode = static_cast<DashAAMode>(d->fRandom->nextULessThan(kDashAAModeCnt));
    GrColor color = GrTest::RandomColor(d->fRandom);
    SkMatrix matrix = GrTest::TestMatrix(d->fRandom);
    return DashingCircleEffect::Make(d->allocator(),
                                     SkPMColor4f::FromBytes_RGBA(color),
                                     aaMode,
                                     matrix,
                                     d->fRandom->nextBool());
}
#endif

class DashingLineEffect : public GrGeometryProcessor {
public:
    typedef SkPathEffectBase::DashInfo DashInfo;

    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     const SkPMColor4f& color,
                                     DashAAMode aaMode,
                                     const SkMatrix& localMatrix,
                                     bool usesLocalCoords) {
        return arena->make([&](void* ptr) {
            return new (ptr) DashingLineEffect(color, aaMode, localMatrix, usesLocalCoords);
        });
    }

    const char* name() const override { return "DashingEffect"; }

    bool usesLocalCoords() const { return fUsesLocalCoords; }

    void addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const override {
        uint32_t key = skia_rs_ganesh_ops_draw_dash_effect_key(
                fUsesLocalCoords,
                static_cast<int32_t>(fAAMode),
                ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix));
        b->add32(key);
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        return std::make_unique<Impl>();
    }

private:
    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            const DashingLineEffect& de = geomProc.cast<DashingLineEffect>();
            if (de.fColor != fColor) {
                pdman.set4fv(fColorUniform, 1, de.fColor.vec());
                fColor = de.fColor;
            }
            SetTransform(pdman, shaderCaps, fLocalMatrixUniform, de.fLocalMatrix, &fLocalMatrix);
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const DashingLineEffect& de = args.fGeomProc.cast<DashingLineEffect>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

            varyingHandler->emitAttributes(de);

            GrGLSLVarying inDashParams(SkSLType::kFloat3);
            varyingHandler->addVarying("DashParams", &inDashParams);
            vertBuilder->codeAppendf("%s = %s;", inDashParams.vsOut(), de.fInDashParams.name());

            GrGLSLVarying inRectParams(SkSLType::kFloat4);
            varyingHandler->addVarying("RectParams", &inRectParams);
            vertBuilder->codeAppendf("%s = %s;", inRectParams.vsOut(), de.fInRect.name());

            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            this->setupUniformColor(fragBuilder, uniformHandler, args.fOutputColor, &fColorUniform);

            WriteOutputPosition(vertBuilder, gpArgs, de.fInPosition.name());
            if (de.usesLocalCoords()) {
                WriteLocalCoord(vertBuilder, uniformHandler, *args.fShaderCaps, gpArgs,
                                de.fInPosition.asShaderVar(), de.fLocalMatrix,
                                &fLocalMatrixUniform);
            }

            skia_rs_ganesh_ops_draw_dashing_line_emit_fs(
                    static_cast<int32_t>(de.fAAMode),
                    inDashParams.fsIn(),
                    inRectParams.fsIn(),
                    args.fOutputCoverage,
                    append_frag_cb,
                    fragBuilder);
        }

        SkPMColor4f fColor = SK_PMColor4fILLEGAL;
        std::optional<SkMatrix> fLocalMatrix;
        UniformHandle fLocalMatrixUniform;
        UniformHandle fColorUniform;
    };

    DashingLineEffect(const SkPMColor4f& color,
                      DashAAMode aaMode,
                      const SkMatrix& localMatrix,
                      bool usesLocalCoords)
            : INHERITED(kDashingLineEffect_ClassID)
            , fColor(color)
            , fLocalMatrix(localMatrix)
            , fUsesLocalCoords(usesLocalCoords)
            , fAAMode(aaMode) {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInDashParams = {"inDashParams", kFloat3_GrVertexAttribType, SkSLType::kHalf3};
        fInRect = {"inRect", kFloat4_GrVertexAttribType, SkSLType::kHalf4};
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 3);
    }

    SkPMColor4f fColor;
    SkMatrix fLocalMatrix;
    bool fUsesLocalCoords;
    DashAAMode fAAMode;

    Attribute fInPosition;
    Attribute fInDashParams;
    Attribute fInRect;

    GR_DECLARE_GEOMETRY_PROCESSOR_TEST

    using INHERITED = GrGeometryProcessor;
};

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(DashingLineEffect)

#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* DashingLineEffect::TestCreate(GrProcessorTestData* d) {
    DashAAMode aaMode = static_cast<DashAAMode>(d->fRandom->nextULessThan(kDashAAModeCnt));
    GrColor color = GrTest::RandomColor(d->fRandom);
    SkMatrix matrix = GrTest::TestMatrix(d->fRandom);
    return DashingLineEffect::Make(d->allocator(),
                                   SkPMColor4f::FromBytes_RGBA(color),
                                   aaMode,
                                   matrix,
                                   d->fRandom->nextBool());
}
#endif

GrGeometryProcessor* make_dash_gp(SkArenaAlloc* arena,
                                  const SkPMColor4f& color,
                                  DashAAMode aaMode,
                                  DashCap cap,
                                  const SkMatrix& viewMatrix,
                                  bool usesLocalCoords) {
    SkMatrix invert;
    if (usesLocalCoords && !viewMatrix.invert(&invert)) {
        SkDebugf("Failed to invert\n");
        return nullptr;
    }

    switch (cap) {
        case kRound_DashCap:
            return DashingCircleEffect::Make(arena, color, aaMode, invert, usesLocalCoords);
        case kNonRound_DashCap:
            return DashingLineEffect::Make(arena, color, aaMode, invert, usesLocalCoords);
    }
    return nullptr;
}

}  // anonymous namespace

GrOp::Owner MakeDashLineOp(GrRecordingContext* context,
                           GrPaint&& paint,
                           const SkMatrix& viewMatrix,
                           const SkPoint pts[2],
                           AAMode aaMode,
                           const GrStyle& style,
                           const GrUserStencilSettings* stencilSettings) {
    SkASSERT(CanDrawDashLine(pts, style, viewMatrix));
    const SkScalar* intervals = style.dashIntervals();
    SkScalar phase = style.dashPhase();
    SkPaint::Cap cap = style.strokeRec().getCap();
    SkASSERT(phase >= 0 && phase < intervals[0] + intervals[1]);

    float vm9[9];
    matrix_to_9(viewMatrix, vm9);
    float pts4[4] = {pts[0].fX, pts[0].fY, pts[1].fX, pts[1].fY};
    float iv2[2] = {intervals[0], intervals[1]};

    FfiDashLineData ffiLine{};
    bool fullDash = false;
    if (!skia_rs_ganesh_ops_draw_dash_make_line_data(
                vm9, pts4, static_cast<int32_t>(aaMode), iv2, phase,
                static_cast<int32_t>(cap), style.strokeRec().getWidth(),
                &ffiLine, &fullDash)) {
        return nullptr;
    }

    DashOpImpl::LineData lineData;
    lineData.fViewMatrix = matrix_from_9(ffiLine.view_matrix);
    lineData.fSrcRotInv = matrix_from_9(ffiLine.src_rot_inv);
    lineData.fPtsRot[0] = SkPoint::Make(ffiLine.pts_rot[0], ffiLine.pts_rot[1]);
    lineData.fPtsRot[1] = SkPoint::Make(ffiLine.pts_rot[2], ffiLine.pts_rot[3]);
    lineData.fSrcStrokeWidth = ffiLine.src_stroke_width;
    lineData.fPhase = ffiLine.phase;
    lineData.fIntervals[0] = ffiLine.intervals[0];
    lineData.fIntervals[1] = ffiLine.intervals[1];
    lineData.fParallelScale = ffiLine.parallel_scale;
    lineData.fPerpendicularScale = ffiLine.perpendicular_scale;

    return DashOpImpl::Make(context, std::move(paint), lineData, cap, aaMode, fullDash,
                            stencilSettings);
}

bool CanDrawDashLine(const SkPoint pts[2], const GrStyle& style, const SkMatrix& viewMatrix) {
    float vm9[9];
    matrix_to_9(viewMatrix, vm9);
    float pts4[4] = {pts[0].fX, pts[0].fY, pts[1].fX, pts[1].fY};
    const SkScalar* intervals = style.isDashed() ? style.dashIntervals() : nullptr;
    return skia_rs_ganesh_ops_draw_dash_can_draw(
            pts4,
            style.isDashed(),
            style.isDashed() ? style.dashIntervalCnt() : 0,
            intervals,
            static_cast<int32_t>(style.strokeRec().getCap()),
            style.strokeRec().getWidth(),
            vm9);
}

}  // namespace skgpu::ganesh::DashOp

#if defined(GPU_TEST_UTILS)

GR_DRAW_OP_TEST_DEFINE(DashOpImpl) {
    SkMatrix viewMatrix = GrTest::TestMatrixPreservesRightAngles(random);
    DashAAMode aaMode;
    do {
        aaMode = static_cast<DashAAMode>(random->nextULessThan(kDashAAModeCnt));
    } while (DashAAMode::kCoverageWithMSAA == aaMode && numSamples <= 1);

    SkPoint pts[2];
    if (random->nextBool()) {
        pts[0].fX = 1.f;
        pts[0].fY = random->nextF() * 10.f;
        pts[1].fX = 1.f;
        pts[1].fY = random->nextF() * 10.f;
    } else {
        pts[0].fX = random->nextF() * 10.f;
        pts[0].fY = 1.f;
        pts[1].fX = random->nextF() * 10.f;
        pts[1].fY = 1.f;
    }

    SkPaint::Cap cap = SkPaint::Cap(random->nextULessThan(SkPaint::kCapCount));
    SkScalar intervals[2];

    enum Intervals {
        kOpenOpen_Intervals,
        kOpenClose_Intervals,
        kCloseOpen_Intervals,
    };

    Intervals intervalType = SkPaint::kRound_Cap == cap
                                     ? kOpenClose_Intervals
                                     : Intervals(random->nextULessThan(kCloseOpen_Intervals + 1));
    static const SkScalar kIntervalMin = 0.1f;
    static const SkScalar kIntervalMinCircles = 1.f;
    static const SkScalar kIntervalMax = 10.f;
    switch (intervalType) {
        case kOpenOpen_Intervals:
            intervals[0] = random->nextRangeScalar(kIntervalMin, kIntervalMax);
            intervals[1] = random->nextRangeScalar(kIntervalMin, kIntervalMax);
            break;
        case kOpenClose_Intervals: {
            intervals[0] = 0.f;
            SkScalar min = SkPaint::kRound_Cap == cap ? kIntervalMinCircles : kIntervalMin;
            intervals[1] = random->nextRangeScalar(min, kIntervalMax);
            break;
        }
        case kCloseOpen_Intervals:
            intervals[0] = random->nextRangeScalar(kIntervalMin, kIntervalMax);
            intervals[1] = 0.f;
            break;
    }

    SkScalar phase = random->nextRangeScalar(0, intervals[0] + intervals[1]);

    SkPaint p;
    p.setStyle(SkPaint::kStroke_Style);
    p.setStrokeWidth(SkIntToScalar(1));
    p.setStrokeCap(cap);
    p.setPathEffect(GrTest::TestDashPathEffect::Make(intervals, phase));

    GrStyle style(p);

    return skgpu::ganesh::DashOp::MakeDashLineOp(context, std::move(paint), viewMatrix, pts, aaMode,
                                                 style, GrGetRandomStencil(random, context));
}

#endif  // defined(GPU_TEST_UTILS)
