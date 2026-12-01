/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/ops/GrOvalOpFactory.cpp
 *   - src/gpu/ganesh/ops/ShadowRRectOp.cpp
 *
 * Delegates all GP GLSL shader codegen, circle/arc/dashed-circle/ellipse/DI-ellipse/
 * circular-rrect/elliptical-rrect/shadow-rrect geometry math, curvature checks,
 * Gaussian falloff LUT generation, and vertex/index packing to safe Rust
 * (`skia-rs-ganesh-ops-draw`).
 */

#include "include/core/SkBitmap.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRRect.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkString.h"
#include "include/core/SkStrokeRec.h"
#include "include/gpu/ganesh/GrRecordingContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAlignedStorage.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkLog.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkRRectPriv.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/ganesh/GrAppliedClip.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPaint.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorSet.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRecordingContextPriv.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrSimpleMesh.h"
#include "src/gpu/ganesh/GrStyle.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrThreadSafeCache.h"
#include "src/gpu/ganesh/GrUserStencilSettings.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/effects/GrShadowGeoProc.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/ganesh/image/GrMippedBitmap.h"
#include "src/gpu/ganesh/ops/GrMeshDrawOp.h"
#include "src/gpu/ganesh/ops/GrOvalOpFactory.h"
#include "src/gpu/ganesh/ops/GrSimpleMeshDrawOpHelper.h"
#include "src/gpu/ganesh/ops/ShadowRRectOp.h"

#if defined(GPU_TEST_UTILS)
#include "src/core/SkRandom.h"
#include "src/gpu/ganesh/GrDrawOpTest.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#endif

#include <algorithm>
#include <array>
#include <climits>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <string>
#include <tuple>
#include <utility>

using namespace skia_private;
using skgpu::VertexColor;
using skgpu::VertexWriter;

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);

struct FfiShadowGeometry {
    uint32_t color;
    float outer_radius;
    float umbra_inset;
    float inner_radius;
    float blur_radius;
    float dev_bounds[4];
    int32_t rrect_type;
    bool is_circle;
};

struct FfiCircleSetup {
    float inner_radius;
    float outer_radius;
    float clip_plane[3];
    float isect_plane[3];
    float union_plane[3];
    float round_cap_centers[4];
    float dev_bounds[4];
    float op_bounds[4];
    bool stroked;
    bool has_clip_plane;
    bool has_isect_plane;
    bool has_union_plane;
    bool has_round_caps;
    int32_t vert_count;
    int32_t index_count;
};

struct FfiDashedCircleSetup {
    float outer_radius;
    float inner_radius;
    float on_angle;
    float total_angle;
    float start_angle;
    float phase_angle;
    float dev_bounds[4];
    float op_bounds[4];
};

struct FfiEllipseSetup {
    float x_radius;
    float y_radius;
    float inner_x_radius;
    float inner_y_radius;
    float dev_bounds[4];
    bool stroked;
};

struct FfiDIEllipseSetup {
    float x_radius;
    float y_radius;
    float inner_x_radius;
    float inner_y_radius;
    float geo_dx;
    float geo_dy;
    uint32_t style;
    float bounds[4];
};

struct FfiCircularRRectSetup {
    float inner_radius;
    float outer_radius;
    float op_bounds[4];
    float dev_bounds[4];
    int32_t rrect_type;
    int32_t vert_count;
    int32_t index_count;
};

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

static void capture_std_string(void* ctx, const char* data, size_t len) {
    static_cast<std::string*>(ctx)->assign(data, len);
}

extern "C" {
void skia_rs_ganesh_ops_draw_shadow_falloff_lut(uint8_t* out128);
bool skia_rs_ganesh_ops_draw_shadow_scale_params(const float* view_m9,
                                                 const float* rrect_bounds4,
                                                 float simple_radius_x,
                                                 float inset_width,
                                                 float* out_bounds4,
                                                 float* out_scaled_radius,
                                                 float* out_scaled_inset);
void skia_rs_ganesh_ops_draw_shadow_classify(uint32_t color,
                                             const float* dev_rect4,
                                             float dev_radius,
                                             bool is_circle,
                                             float blur_radius,
                                             float inset_width,
                                             FfiShadowGeometry* out_geo,
                                             int32_t* out_vert_count,
                                             int32_t* out_index_count);
int32_t skia_rs_ganesh_ops_draw_shadow_emit(const FfiShadowGeometry* geo_ptr,
                                            uint16_t start_vertex,
                                            uint8_t* dst_verts,
                                            uint16_t* dst_indices,
                                            size_t* out_vert_bytes,
                                            size_t* out_index_count);
bool skia_rs_ganesh_ops_draw_shadow_can_combine(int32_t va, int32_t ia, int32_t vb, int32_t ib);

void skia_rs_ganesh_ops_draw_circle_gp_emit_fs(bool stroke,
                                               bool has_clip_plane,
                                               bool has_isect_plane,
                                               bool has_union_plane,
                                               bool has_round_caps,
                                               const char* cap_radius_fs_in,
                                               const char* output_coverage,
                                               FfiStrCallback out_cb,
                                               void* out_ctx);
void skia_rs_ganesh_ops_draw_dashed_circle_gp_emit_vs(const char* in_dash_params_name,
                                                      const char* wrap_dashes_vs_out,
                                                      const char* last_interval_vs_out,
                                                      FfiStrCallback out_cb,
                                                      void* out_ctx);
void skia_rs_ganesh_ops_draw_dashed_circle_gp_emit_fs(const char* wrap_dashes_fs_in,
                                                      const char* last_interval_fs_in,
                                                      const char* fn_name,
                                                      const char* output_coverage,
                                                      FfiStrCallback out_cb,
                                                      void* out_ctx);
void skia_rs_ganesh_ops_draw_dashed_circle_helper_fn_body(FfiStrCallback out_cb, void* out_ctx);
void skia_rs_ganesh_ops_draw_ellipse_gp_emit_fs(bool stroke,
                                                bool use_scale,
                                                bool float_is_32_bits,
                                                const char* offsets_fs_in,
                                                const char* radii_fs_in,
                                                const char* output_coverage,
                                                FfiStrCallback out_cb,
                                                void* out_ctx);
void skia_rs_ganesh_ops_draw_di_ellipse_gp_emit_fs(uint32_t style,
                                                   bool use_scale,
                                                   bool float_is_32_bits,
                                                   const char* offsets0_fs_in,
                                                   const char* offsets1_fs_in,
                                                   const char* output_coverage,
                                                   FfiStrCallback out_cb,
                                                   void* out_ctx);

bool skia_rs_ganesh_ops_draw_circle_op_can_make(bool has_path_effect,
                                                int32_t rec_style,
                                                int32_t cap,
                                                bool has_arc,
                                                float start_angle_rad,
                                                float sweep_angle_rad,
                                                bool use_center);
void skia_rs_ganesh_ops_draw_circle_op_setup(const float* view_m9,
                                             float cx,
                                             float cy,
                                             float radius,
                                             int32_t rec_style,
                                             float stroke_width,
                                             int32_t stroke_cap,
                                             bool has_arc,
                                             float start_angle_rad,
                                             float sweep_angle_rad,
                                             bool use_center,
                                             FfiCircleSetup* out);
int32_t skia_rs_ganesh_ops_draw_circle_op_emit(const float* color4,
                                               bool wide_color,
                                               float inner_radius,
                                               float outer_radius,
                                               const float* clip_plane3,
                                               const float* isect_plane3,
                                               const float* union_plane3,
                                               const float* round_caps4,
                                               const float* dev_bounds4,
                                               bool stroked,
                                               bool op_clip,
                                               bool op_isect,
                                               bool op_union,
                                               bool op_round_caps,
                                               uint16_t start_vertex,
                                               uint8_t* dst_verts,
                                               uint16_t* dst_indices,
                                               size_t* out_vert_bytes,
                                               size_t* out_index_count);

void skia_rs_ganesh_ops_draw_dashed_circle_setup(const float* view_m9,
                                                 float cx,
                                                 float cy,
                                                 float radius,
                                                 float stroke_width,
                                                 float start_angle,
                                                 float on_angle,
                                                 float off_angle,
                                                 float phase_angle,
                                                 FfiDashedCircleSetup* out);
int32_t skia_rs_ganesh_ops_draw_dashed_circle_emit(const float* color4,
                                                   bool wide_color,
                                                   float outer_radius,
                                                   float inner_radius,
                                                   float on_angle,
                                                   float total_angle,
                                                   float start_angle,
                                                   float phase_angle,
                                                   const float* dev_bounds4,
                                                   uint16_t start_vertex,
                                                   uint8_t* dst_verts,
                                                   uint16_t* dst_indices,
                                                   size_t* out_vert_bytes,
                                                   size_t* out_index_count);

bool skia_rs_ganesh_ops_draw_ellipse_op_setup(const float* view_m9,
                                              const float* ellipse4,
                                              int32_t rec_style,
                                              float stroke_width,
                                              bool float_is_32_bits,
                                              FfiEllipseSetup* out);
size_t skia_rs_ganesh_ops_draw_ellipse_op_emit(const float* color4,
                                               bool wide_color,
                                               float x_radius,
                                               float y_radius,
                                               float inner_x_radius,
                                               float inner_y_radius,
                                               const float* dev_bounds4,
                                               bool stroked,
                                               bool use_scale,
                                               bool uses_msaa_surface,
                                               uint8_t* dst_verts);

bool skia_rs_ganesh_ops_draw_di_ellipse_op_setup(const float* view_m9,
                                                 const float* ellipse4,
                                                 int32_t rec_style,
                                                 float stroke_width,
                                                 bool float_is_32_bits,
                                                 FfiDIEllipseSetup* out);
size_t skia_rs_ganesh_ops_draw_di_ellipse_op_emit(const float* color4,
                                                  bool wide_color,
                                                  float x_radius,
                                                  float y_radius,
                                                  float inner_x_radius,
                                                  float inner_y_radius,
                                                  float geo_dx,
                                                  float geo_dy,
                                                  const float* bounds4,
                                                  uint32_t style,
                                                  bool use_scale,
                                                  bool uses_msaa_surface,
                                                  uint8_t* dst_verts);

void skia_rs_ganesh_ops_draw_circular_rrect_setup(const float* dev_rect4,
                                                  float dev_radius,
                                                  float dev_stroke_width,
                                                  bool stroke_only,
                                                  FfiCircularRRectSetup* out);
int32_t skia_rs_ganesh_ops_draw_circular_rrect_emit(const float* color4,
                                                    bool wide_color,
                                                    float inner_radius,
                                                    float outer_radius,
                                                    const float* dev_bounds4,
                                                    int32_t rrect_type,
                                                    uint16_t start_vertex,
                                                    uint8_t* dst_verts,
                                                    uint16_t* dst_indices,
                                                    size_t* out_vert_bytes,
                                                    size_t* out_index_count);
const uint16_t* skia_rs_ganesh_ops_draw_oval_standard_rrect_indices(bool is_stroke,
                                                                    size_t* out_len);

bool skia_rs_ganesh_ops_draw_elliptical_rrect_setup(const float* dev_rect4,
                                                    float dev_x_radius,
                                                    float dev_y_radius,
                                                    float dev_stroke_x,
                                                    float dev_stroke_y,
                                                    bool stroke_only,
                                                    FfiEllipseSetup* out);
size_t skia_rs_ganesh_ops_draw_elliptical_rrect_emit(const float* color4,
                                                     bool wide_color,
                                                     float x_radius,
                                                     float y_radius,
                                                     float inner_x_radius,
                                                     float inner_y_radius,
                                                     const float* dev_bounds4,
                                                     bool stroked,
                                                     bool use_scale,
                                                     bool uses_msaa_surface,
                                                     uint8_t* dst_verts);

bool skia_rs_ganesh_ops_draw_factory_circular_rrect_params(const float* view_m9,
                                                           const float* rrect_bounds4,
                                                           float simple_radius,
                                                           int32_t rec_style,
                                                           float stroke_width,
                                                           float* out_bounds4,
                                                           float* out_scaled_radius,
                                                           float* out_scaled_stroke,
                                                           bool* out_is_stroke_only);
bool skia_rs_ganesh_ops_draw_factory_elliptical_rrect_params(const float* view_m9,
                                                             const float* rrect_bounds4,
                                                             float rx,
                                                             float ry,
                                                             int32_t rec_style,
                                                             float stroke_width,
                                                             float* out_bounds4,
                                                             float* out_x_radius,
                                                             float* out_y_radius,
                                                             float* out_scaled_stroke2,
                                                             bool* out_is_stroke_only);
}

static inline bool circle_stays_circle(const SkMatrix& m) { return m.isSimilarity(); }

}  // anonymous namespace

// ============================================================================
// 1. GrOvalOpFactory GeometryProcessors (global scope to match original ABI!)
// ============================================================================

#if !defined(SK_ENABLE_OPTIMIZE_SIZE)

class CircleGeometryProcessor : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     bool stroke,
                                     bool clipPlane,
                                     bool isectPlane,
                                     bool unionPlane,
                                     bool roundCaps,
                                     bool wideColor,
                                     const SkMatrix& localMatrix) {
        return arena->make([&](void* ptr) {
            return new (ptr) CircleGeometryProcessor(
                    stroke, clipPlane, isectPlane, unionPlane, roundCaps, wideColor, localMatrix);
        });
    }

    const char* name() const override { return "CircleGeometryProcessor"; }

    void addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const override {
        b->addBool(fStroke, "stroked");
        b->addBool(fInClipPlane.isInitialized(), "clipPlane");
        b->addBool(fInIsectPlane.isInitialized(), "isectPlane");
        b->addBool(fInUnionPlane.isInitialized(), "unionPlane");
        b->addBool(fInRoundCapCenters.isInitialized(), "roundCapCenters");
        b->addBits(ProgramImpl::kMatrixKeyBits,
                   ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix),
                   "localMatrixType");
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        return std::make_unique<Impl>();
    }

private:
    CircleGeometryProcessor(bool stroke,
                            bool clipPlane,
                            bool isectPlane,
                            bool unionPlane,
                            bool roundCaps,
                            bool wideColor,
                            const SkMatrix& localMatrix)
            : INHERITED(kCircleGeometryProcessor_ClassID)
            , fLocalMatrix(localMatrix)
            , fStroke(stroke) {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInColor = MakeColorAttribute("inColor", wideColor);
        fInCircleEdge = {"inCircleEdge", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        if (clipPlane) {
            fInClipPlane = {"inClipPlane", kFloat3_GrVertexAttribType, SkSLType::kHalf3};
        }
        if (isectPlane) {
            fInIsectPlane = {"inIsectPlane", kFloat3_GrVertexAttribType, SkSLType::kHalf3};
        }
        if (unionPlane) {
            fInUnionPlane = {"inUnionPlane", kFloat3_GrVertexAttribType, SkSLType::kHalf3};
        }
        if (roundCaps) {
            fInRoundCapCenters = {
                    "inRoundCapCenters", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        }
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 7);
    }

    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            SetTransform(pdman,
                         shaderCaps,
                         fLocalMatrixUniform,
                         geomProc.cast<CircleGeometryProcessor>().fLocalMatrix,
                         &fLocalMatrix);
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const CircleGeometryProcessor& cgp = args.fGeomProc.cast<CircleGeometryProcessor>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;

            varyingHandler->emitAttributes(cgp);
            fragBuilder->codeAppend("float4 circleEdge;");
            varyingHandler->addPassThroughAttribute(cgp.fInCircleEdge.asShaderVar(), "circleEdge");
            if (cgp.fInClipPlane.isInitialized()) {
                fragBuilder->codeAppend("half3 clipPlane;");
                varyingHandler->addPassThroughAttribute(
                        cgp.fInClipPlane.asShaderVar(), "clipPlane");
            }
            if (cgp.fInIsectPlane.isInitialized()) {
                fragBuilder->codeAppend("half3 isectPlane;");
                varyingHandler->addPassThroughAttribute(
                        cgp.fInIsectPlane.asShaderVar(), "isectPlane");
            }
            if (cgp.fInUnionPlane.isInitialized()) {
                fragBuilder->codeAppend("half3 unionPlane;");
                varyingHandler->addPassThroughAttribute(
                        cgp.fInUnionPlane.asShaderVar(), "unionPlane");
            }
            GrGLSLVarying capRadius(SkSLType::kFloat);
            if (cgp.fInRoundCapCenters.isInitialized()) {
                fragBuilder->codeAppend("float4 roundCapCenters;");
                varyingHandler->addPassThroughAttribute(
                        cgp.fInRoundCapCenters.asShaderVar(), "roundCapCenters");
                varyingHandler->addVarying("capRadius",
                                           &capRadius,
                                           GrGLSLVaryingHandler::Interpolation::kCanBeFlat);
                vertBuilder->codeAppendf("%s = (1.0 - %s.w) / 2.0;",
                                         capRadius.vsOut(),
                                         cgp.fInCircleEdge.name());
            }

            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            varyingHandler->addPassThroughAttribute(cgp.fInColor.asShaderVar(), args.fOutputColor);

            WriteOutputPosition(vertBuilder, gpArgs, cgp.fInPosition.name());
            WriteLocalCoord(vertBuilder,
                            uniformHandler,
                            *args.fShaderCaps,
                            gpArgs,
                            cgp.fInPosition.asShaderVar(),
                            cgp.fLocalMatrix,
                            &fLocalMatrixUniform);

            skia_rs_ganesh_ops_draw_circle_gp_emit_fs(
                    cgp.fStroke,
                    cgp.fInClipPlane.isInitialized(),
                    cgp.fInIsectPlane.isInitialized(),
                    cgp.fInUnionPlane.isInitialized(),
                    cgp.fInRoundCapCenters.isInitialized(),
                    cgp.fInRoundCapCenters.isInitialized() ? capRadius.fsIn() : "",
                    args.fOutputCoverage,
                    append_to_frag,
                    fragBuilder);
        }

        std::optional<SkMatrix> fLocalMatrix;
        UniformHandle fLocalMatrixUniform;
    };

    SkMatrix fLocalMatrix;
    Attribute fInPosition;
    Attribute fInColor;
    Attribute fInCircleEdge;
    Attribute fInClipPlane;
    Attribute fInIsectPlane;
    Attribute fInUnionPlane;
    Attribute fInRoundCapCenters;
    bool fStroke;

    GR_DECLARE_GEOMETRY_PROCESSOR_TEST

    using INHERITED = GrGeometryProcessor;
};

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(CircleGeometryProcessor)

#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* CircleGeometryProcessor::TestCreate(GrProcessorTestData* d) {
    bool stroke = d->fRandom->nextBool();
    bool roundCaps = stroke ? d->fRandom->nextBool() : false;
    bool wideColor = d->fRandom->nextBool();
    bool clipPlane = d->fRandom->nextBool();
    bool isectPlane = d->fRandom->nextBool();
    bool unionPlane = d->fRandom->nextBool();
    const SkMatrix& matrix = GrTest::TestMatrix(d->fRandom);
    return CircleGeometryProcessor::Make(
            d->allocator(), stroke, clipPlane, isectPlane, unionPlane, roundCaps, wideColor, matrix);
}
#endif

class ButtCapDashedCircleGeometryProcessor : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     bool wideColor,
                                     const SkMatrix& localMatrix) {
        return arena->make([&](void* ptr) {
            return new (ptr) ButtCapDashedCircleGeometryProcessor(wideColor, localMatrix);
        });
    }

    ~ButtCapDashedCircleGeometryProcessor() override {}

    const char* name() const override { return "ButtCapDashedCircleGeometryProcessor"; }

    void addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const override {
        b->addBits(ProgramImpl::kMatrixKeyBits,
                   ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix),
                   "localMatrixType");
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        return std::make_unique<Impl>();
    }

private:
    ButtCapDashedCircleGeometryProcessor(bool wideColor, const SkMatrix& localMatrix)
            : INHERITED(kButtCapStrokedCircleGeometryProcessor_ClassID)
            , fLocalMatrix(localMatrix) {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInColor = MakeColorAttribute("inColor", wideColor);
        fInCircleEdge = {"inCircleEdge", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        fInDashParams = {"inDashParams", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 4);
    }

    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            SetTransform(pdman,
                         shaderCaps,
                         fLocalMatrixUniform,
                         geomProc.cast<ButtCapDashedCircleGeometryProcessor>().fLocalMatrix,
                         &fLocalMatrix);
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const auto& bcscgp = args.fGeomProc.cast<ButtCapDashedCircleGeometryProcessor>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;

            varyingHandler->emitAttributes(bcscgp);
            fragBuilder->codeAppend("float4 circleEdge;");
            varyingHandler->addPassThroughAttribute(
                    bcscgp.fInCircleEdge.asShaderVar(), "circleEdge");
            fragBuilder->codeAppend("float4 dashParams;");
            varyingHandler->addPassThroughAttribute(
                    bcscgp.fInDashParams.asShaderVar(),
                    "dashParams",
                    GrGLSLVaryingHandler::Interpolation::kCanBeFlat);

            GrGLSLVarying wrapDashes(SkSLType::kHalf4);
            varyingHandler->addVarying(
                    "wrapDashes", &wrapDashes, GrGLSLVaryingHandler::Interpolation::kCanBeFlat);
            GrGLSLVarying lastIntervalLength(SkSLType::kHalf);
            varyingHandler->addVarying("lastIntervalLength",
                                       &lastIntervalLength,
                                       GrGLSLVaryingHandler::Interpolation::kCanBeFlat);

            skia_rs_ganesh_ops_draw_dashed_circle_gp_emit_vs(bcscgp.fInDashParams.name(),
                                                             wrapDashes.vsOut(),
                                                             lastIntervalLength.vsOut(),
                                                             append_to_vert,
                                                             vertBuilder);

            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            varyingHandler->addPassThroughAttribute(
                    bcscgp.fInColor.asShaderVar(),
                    args.fOutputColor,
                    GrGLSLVaryingHandler::Interpolation::kCanBeFlat);

            WriteOutputPosition(vertBuilder, gpArgs, bcscgp.fInPosition.name());
            WriteLocalCoord(vertBuilder,
                            uniformHandler,
                            *args.fShaderCaps,
                            gpArgs,
                            bcscgp.fInPosition.asShaderVar(),
                            bcscgp.fLocalMatrix,
                            &fLocalMatrixUniform);

            GrShaderVar fnArgs[] = {
                    GrShaderVar("angleToEdge", SkSLType::kFloat),
                    GrShaderVar("diameter", SkSLType::kFloat),
            };
            SkString fnName = fragBuilder->getMangledFunctionName("coverage_from_dash_edge");
            std::string helperBody;
            skia_rs_ganesh_ops_draw_dashed_circle_helper_fn_body(capture_std_string, &helperBody);
            fragBuilder->emitFunction(
                    SkSLType::kFloat, fnName.c_str(), {fnArgs, std::size(fnArgs)}, helperBody.c_str());

            skia_rs_ganesh_ops_draw_dashed_circle_gp_emit_fs(wrapDashes.fsIn(),
                                                             lastIntervalLength.fsIn(),
                                                             fnName.c_str(),
                                                             args.fOutputCoverage,
                                                             append_to_frag,
                                                             fragBuilder);
        }

        std::optional<SkMatrix> fLocalMatrix;
        UniformHandle fLocalMatrixUniform;
    };

    SkMatrix fLocalMatrix;
    Attribute fInPosition;
    Attribute fInColor;
    Attribute fInCircleEdge;
    Attribute fInDashParams;

    GR_DECLARE_GEOMETRY_PROCESSOR_TEST

    using INHERITED = GrGeometryProcessor;
};

#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* ButtCapDashedCircleGeometryProcessor::TestCreate(GrProcessorTestData* d) {
    bool wideColor = d->fRandom->nextBool();
    const SkMatrix& matrix = GrTest::TestMatrix(d->fRandom);
    return ButtCapDashedCircleGeometryProcessor::Make(d->allocator(), wideColor, matrix);
}
#endif

class EllipseGeometryProcessor : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     bool stroke,
                                     bool wideColor,
                                     bool useScale,
                                     const SkMatrix& localMatrix) {
        return arena->make([&](void* ptr) {
            return new (ptr) EllipseGeometryProcessor(stroke, wideColor, useScale, localMatrix);
        });
    }

    ~EllipseGeometryProcessor() override {}

    const char* name() const override { return "EllipseGeometryProcessor"; }

    void addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const override {
        b->addBool(fStroke, "stroked");
        b->addBits(ProgramImpl::kMatrixKeyBits,
                   ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix),
                   "localMatrixType");
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        return std::make_unique<Impl>();
    }

private:
    EllipseGeometryProcessor(bool stroke,
                             bool wideColor,
                             bool useScale,
                             const SkMatrix& localMatrix)
            : INHERITED(kEllipseGeometryProcessor_ClassID)
            , fLocalMatrix(localMatrix)
            , fStroke(stroke)
            , fUseScale(useScale) {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInColor = MakeColorAttribute("inColor", wideColor);
        if (useScale) {
            fInEllipseOffset = {"inEllipseOffset", kFloat3_GrVertexAttribType, SkSLType::kFloat3};
        } else {
            fInEllipseOffset = {"inEllipseOffset", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        }
        fInEllipseRadii = {"inEllipseRadii", kFloat4_GrVertexAttribType, SkSLType::kFloat4};
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 4);
    }

    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            const auto& egp = geomProc.cast<EllipseGeometryProcessor>();
            SetTransform(pdman, shaderCaps, fLocalMatrixUniform, egp.fLocalMatrix, &fLocalMatrix);
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const auto& egp = args.fGeomProc.cast<EllipseGeometryProcessor>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;

            varyingHandler->emitAttributes(egp);
            GrGLSLVarying ellipseOffsets(egp.fUseScale ? SkSLType::kFloat3 : SkSLType::kFloat2);
            varyingHandler->addVarying("EllipseOffsets", &ellipseOffsets);
            vertBuilder->codeAppendf(
                    "%s = %s;", ellipseOffsets.vsOut(), egp.fInEllipseOffset.name());

            GrGLSLVarying ellipseRadii(SkSLType::kFloat4);
            varyingHandler->addVarying("EllipseRadii", &ellipseRadii);
            vertBuilder->codeAppendf("%s = %s;", ellipseRadii.vsOut(), egp.fInEllipseRadii.name());

            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            varyingHandler->addPassThroughAttribute(egp.fInColor.asShaderVar(), args.fOutputColor);

            WriteOutputPosition(vertBuilder, gpArgs, egp.fInPosition.name());
            WriteLocalCoord(vertBuilder,
                            uniformHandler,
                            *args.fShaderCaps,
                            gpArgs,
                            egp.fInPosition.asShaderVar(),
                            egp.fLocalMatrix,
                            &fLocalMatrixUniform);

            skia_rs_ganesh_ops_draw_ellipse_gp_emit_fs(egp.fStroke,
                                                       egp.fUseScale,
                                                       args.fShaderCaps->fFloatIs32Bits,
                                                       ellipseOffsets.fsIn(),
                                                       ellipseRadii.fsIn(),
                                                       args.fOutputCoverage,
                                                       append_to_frag,
                                                       fragBuilder);
        }

        std::optional<SkMatrix> fLocalMatrix;
        UniformHandle fLocalMatrixUniform;
    };

    Attribute fInPosition;
    Attribute fInColor;
    Attribute fInEllipseOffset;
    Attribute fInEllipseRadii;
    SkMatrix fLocalMatrix;
    bool fStroke;
    bool fUseScale;

    GR_DECLARE_GEOMETRY_PROCESSOR_TEST

    using INHERITED = GrGeometryProcessor;
};

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(EllipseGeometryProcessor)

#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* EllipseGeometryProcessor::TestCreate(GrProcessorTestData* d) {
    bool stroke = d->fRandom->nextBool();
    bool wideColor = d->fRandom->nextBool();
    bool useScale = d->fRandom->nextBool();
    SkMatrix matrix = GrTest::TestMatrix(d->fRandom);
    return EllipseGeometryProcessor::Make(d->allocator(), stroke, wideColor, useScale, matrix);
}
#endif

enum class DIEllipseStyle { kStroke = 0, kHairline, kFill };

class DIEllipseGeometryProcessor : public GrGeometryProcessor {
public:
    static GrGeometryProcessor* Make(SkArenaAlloc* arena,
                                     bool wideColor,
                                     bool useScale,
                                     const SkMatrix& viewMatrix,
                                     DIEllipseStyle style) {
        return arena->make([&](void* ptr) {
            return new (ptr) DIEllipseGeometryProcessor(wideColor, useScale, viewMatrix, style);
        });
    }

    ~DIEllipseGeometryProcessor() override {}

    const char* name() const override { return "DIEllipseGeometryProcessor"; }

    void addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const override {
        b->addBits(2, static_cast<uint32_t>(fStyle), "style");
        b->addBits(ProgramImpl::kMatrixKeyBits,
                   ProgramImpl::ComputeMatrixKey(caps, fViewMatrix),
                   "viewMatrixType");
    }

    std::unique_ptr<ProgramImpl> makeProgramImpl(const GrShaderCaps&) const override {
        return std::make_unique<Impl>();
    }

private:
    DIEllipseGeometryProcessor(bool wideColor,
                               bool useScale,
                               const SkMatrix& viewMatrix,
                               DIEllipseStyle style)
            : INHERITED(kDIEllipseGeometryProcessor_ClassID)
            , fViewMatrix(viewMatrix)
            , fUseScale(useScale)
            , fStyle(style) {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        fInColor = MakeColorAttribute("inColor", wideColor);
        if (useScale) {
            fInEllipseOffsets0 = {
                    "inEllipseOffsets0", kFloat3_GrVertexAttribType, SkSLType::kFloat3};
        } else {
            fInEllipseOffsets0 = {
                    "inEllipseOffsets0", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        }
        fInEllipseOffsets1 = {"inEllipseOffsets1", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
        this->setVertexAttributesWithImplicitOffsets(&fInPosition, 4);
    }

    class Impl : public ProgramImpl {
    public:
        void setData(const GrGLSLProgramDataManager& pdman,
                     const GrShaderCaps& shaderCaps,
                     const GrGeometryProcessor& geomProc) override {
            const auto& diegp = geomProc.cast<DIEllipseGeometryProcessor>();
            SetTransform(pdman, shaderCaps, fViewMatrixUniform, diegp.fViewMatrix, &fViewMatrix);
        }

    private:
        void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
            const auto& diegp = args.fGeomProc.cast<DIEllipseGeometryProcessor>();
            GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
            GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
            GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;

            varyingHandler->emitAttributes(diegp);
            GrGLSLVarying offsets0(diegp.fUseScale ? SkSLType::kFloat3 : SkSLType::kFloat2);
            varyingHandler->addVarying("EllipseOffsets0", &offsets0);
            vertBuilder->codeAppendf("%s = %s;", offsets0.vsOut(), diegp.fInEllipseOffsets0.name());

            GrGLSLVarying offsets1(SkSLType::kFloat2);
            varyingHandler->addVarying("EllipseOffsets1", &offsets1);
            vertBuilder->codeAppendf("%s = %s;", offsets1.vsOut(), diegp.fInEllipseOffsets1.name());

            fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
            varyingHandler->addPassThroughAttribute(
                    diegp.fInColor.asShaderVar(), args.fOutputColor);

            WriteOutputPosition(vertBuilder,
                                uniformHandler,
                                *args.fShaderCaps,
                                gpArgs,
                                diegp.fInPosition.name(),
                                diegp.fViewMatrix,
                                &fViewMatrixUniform);
            gpArgs->fLocalCoordVar = diegp.fInPosition.asShaderVar();

            skia_rs_ganesh_ops_draw_di_ellipse_gp_emit_fs(static_cast<uint32_t>(diegp.fStyle),
                                                          diegp.fUseScale,
                                                          args.fShaderCaps->fFloatIs32Bits,
                                                          offsets0.fsIn(),
                                                          offsets1.fsIn(),
                                                          args.fOutputCoverage,
                                                          append_to_frag,
                                                          fragBuilder);
        }

        std::optional<SkMatrix> fViewMatrix;
        UniformHandle fViewMatrixUniform;
    };

    Attribute fInPosition;
    Attribute fInColor;
    Attribute fInEllipseOffsets0;
    Attribute fInEllipseOffsets1;
    SkMatrix fViewMatrix;
    bool fUseScale;
    DIEllipseStyle fStyle;

    GR_DECLARE_GEOMETRY_PROCESSOR_TEST

    using INHERITED = GrGeometryProcessor;
};

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(DIEllipseGeometryProcessor)

#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* DIEllipseGeometryProcessor::TestCreate(GrProcessorTestData* d) {
    bool wideColor = d->fRandom->nextBool();
    bool useScale = d->fRandom->nextBool();
    SkMatrix matrix = GrTest::TestMatrix(d->fRandom);
    auto style = (DIEllipseStyle)(d->fRandom->nextRangeU(0, 2));
    return DIEllipseGeometryProcessor::Make(d->allocator(), wideColor, useScale, matrix, style);
}
#endif

// ============================================================================
// 2. Oval & RRect Ops
// ============================================================================

namespace {

SKGPU_DECLARE_STATIC_UNIQUE_KEY(gOvalStrokeRRectOnlyIndexBufferKey);
SKGPU_DECLARE_STATIC_UNIQUE_KEY(gOvalRRectOnlyIndexBufferKey);

class CircleOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    struct ArcParams {
        SkScalar fStartAngleRadians;
        SkScalar fSweepAngleRadians;
        bool fUseCenter;
    };

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            SkPoint center,
                            SkScalar radius,
                            const GrStyle& style,
                            const ArcParams* arcParams = nullptr) {
        if (!skia_rs_ganesh_ops_draw_circle_op_can_make(
                    style.hasPathEffect(),
                    static_cast<int32_t>(style.strokeRec().getStyle()),
                    static_cast<int32_t>(style.strokeRec().getCap()),
                    arcParams != nullptr,
                    arcParams ? arcParams->fStartAngleRadians : 0.f,
                    arcParams ? arcParams->fSweepAngleRadians : 0.f,
                    arcParams ? arcParams->fUseCenter : false)) {
            return nullptr;
        }
        return Helper::FactoryHelper<CircleOp>(
                context, std::move(paint), viewMatrix, center, radius, style, arcParams);
    }

    CircleOp(GrProcessorSet* processorSet,
             const SkPMColor4f& color,
             const SkMatrix& viewMatrix,
             SkPoint center,
             SkScalar radius,
             const GrStyle& style,
             const ArcParams* arcParams)
            : GrMeshDrawOp(ClassID())
            , fViewMatrixIfUsingLocalCoords(viewMatrix)
            , fHelper(processorSet, GrAAType::kCoverage) {
        float vm[9];
        matrix_to_9(viewMatrix, vm);
        FfiCircleSetup setup;
        skia_rs_ganesh_ops_draw_circle_op_setup(vm,
                                                center.fX,
                                                center.fY,
                                                radius,
                                                static_cast<int32_t>(style.strokeRec().getStyle()),
                                                style.strokeRec().getWidth(),
                                                static_cast<int32_t>(style.strokeRec().getCap()),
                                                arcParams != nullptr,
                                                arcParams ? arcParams->fStartAngleRadians : 0.f,
                                                arcParams ? arcParams->fSweepAngleRadians : 0.f,
                                                arcParams ? arcParams->fUseCenter : false,
                                                &setup);
        fCircles.emplace_back(Circle{
                color,
                setup.inner_radius,
                setup.outer_radius,
                {setup.clip_plane[0], setup.clip_plane[1], setup.clip_plane[2]},
                {setup.isect_plane[0], setup.isect_plane[1], setup.isect_plane[2]},
                {setup.union_plane[0], setup.union_plane[1], setup.union_plane[2]},
                {{setup.round_cap_centers[0], setup.round_cap_centers[1]},
                 {setup.round_cap_centers[2], setup.round_cap_centers[3]}},
                rect_from_4(setup.dev_bounds),
                setup.stroked,
        });
        fClipPlane = setup.has_clip_plane;
        fClipPlaneIsect = setup.has_isect_plane;
        fClipPlaneUnion = setup.has_union_plane;
        fRoundCaps = setup.has_round_caps;
        fVertCount = setup.vert_count;
        fIndexCount = setup.index_count;
        fAllFill = !setup.stroked;
        this->setBounds(rect_from_4(setup.op_bounds), HasAABloat::kYes, IsHairline::kNo);
    }

    const char* name() const override { return "CircleOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(caps,
                                          clip,
                                          clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel,
                                          &fCircles.front().fColor,
                                          &fWideColor);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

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
        SkMatrix localMatrix;
        if (!fViewMatrixIfUsingLocalCoords.invert(&localMatrix)) {
            return;
        }
        GrGeometryProcessor* gp = CircleGeometryProcessor::Make(arena,
                                                                !fAllFill,
                                                                fClipPlane,
                                                                fClipPlaneIsect,
                                                                fClipPlaneUnion,
                                                                fRoundCaps,
                                                                fWideColor,
                                                                localMatrix);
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
        sk_sp<const GrBuffer> vertexBuffer;
        int firstVertex;
        VertexWriter vertices = target->makeVertexWriter(
                fProgramInfo->geomProc().vertexStride(), fVertCount, &vertexBuffer, &firstVertex);
        if (!vertices) {
            return false;
        }
        sk_sp<const GrBuffer> indexBuffer;
        int firstIndex = 0;
        uint16_t* indices = target->makeIndexSpace(fIndexCount, &indexBuffer, &firstIndex);
        if (!indices) {
            return false;
        }
        int currStartVertex = 0;
        uint8_t vbuf[16 * 128];
        for (const auto& circle : fCircles) {
            float col[4] = {circle.fColor.fR, circle.fColor.fG, circle.fColor.fB, circle.fColor.fA};
            float rc[4] = {circle.fRoundCapCenters[0].fX,
                           circle.fRoundCapCenters[0].fY,
                           circle.fRoundCapCenters[1].fX,
                           circle.fRoundCapCenters[1].fY};
            float db[4];
            rect_to_4(circle.fDevBounds, db);
            size_t vbytes = 0, icnt = 0;
            int vcnt = skia_rs_ganesh_ops_draw_circle_op_emit(col,
                                                              fWideColor,
                                                              circle.fInnerRadius,
                                                              circle.fOuterRadius,
                                                              circle.fClipPlane,
                                                              circle.fIsectPlane,
                                                              circle.fUnionPlane,
                                                              rc,
                                                              db,
                                                              circle.fStroked,
                                                              fClipPlane,
                                                              fClipPlaneIsect,
                                                              fClipPlaneUnion,
                                                              fRoundCaps,
                                                              SkToU16(currStartVertex),
                                                              vbuf,
                                                              indices,
                                                              &vbytes,
                                                              &icnt);
            vertices << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(vbuf), vbytes);
            indices += icnt;
            currStartVertex += vcnt;
        }
        fMesh = target->allocMesh();
        fMesh->setIndexed(std::move(indexBuffer),
                          fIndexCount,
                          firstIndex,
                          0,
                          fVertCount - 1,
                          GrPrimitiveRestart::kNo,
                          std::move(vertexBuffer),
                          firstVertex);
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
        CircleOp* that = t->cast<CircleOp>();
        if (fVertCount + that->fVertCount > 65536) {
            return CombineResult::kCannotCombine;
        }
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds())) {
            return CombineResult::kCannotCombine;
        }
        if (fHelper.usesLocalCoords() &&
            !SkMatrixPriv::CheapEqual(
                    fViewMatrixIfUsingLocalCoords, that->fViewMatrixIfUsingLocalCoords)) {
            return CombineResult::kCannotCombine;
        }
        fClipPlane |= that->fClipPlane;
        fClipPlaneIsect |= that->fClipPlaneIsect;
        fClipPlaneUnion |= that->fClipPlaneUnion;
        fRoundCaps |= that->fRoundCaps;
        fWideColor |= that->fWideColor;
        fCircles.push_back_n(that->fCircles.size(), that->fCircles.begin());
        fVertCount += that->fVertCount;
        fIndexCount += that->fIndexCount;
        fAllFill = fAllFill && that->fAllFill;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (int i = 0; i < fCircles.size(); ++i) {
            string.appendf("Color: 0x%08x Rect [L: %.2f, T: %.2f, R: %.2f, B: %.2f],"
                           "InnerRad: %.2f, OuterRad: %.2f\n",
                           fCircles[i].fColor.toBytes_RGBA(),
                           fCircles[i].fDevBounds.fLeft, fCircles[i].fDevBounds.fTop,
                           fCircles[i].fDevBounds.fRight, fCircles[i].fDevBounds.fBottom,
                           fCircles[i].fInnerRadius, fCircles[i].fOuterRadius);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    struct Circle {
        SkPMColor4f fColor;
        SkScalar fInnerRadius;
        SkScalar fOuterRadius;
        SkScalar fClipPlane[3];
        SkScalar fIsectPlane[3];
        SkScalar fUnionPlane[3];
        SkPoint fRoundCapCenters[2];
        SkRect fDevBounds;
        bool fStroked;
    };

    SkMatrix fViewMatrixIfUsingLocalCoords;
    Helper fHelper;
    STArray<1, Circle, true> fCircles;
    int fVertCount;
    int fIndexCount;
    bool fAllFill;
    bool fClipPlane;
    bool fClipPlaneIsect;
    bool fClipPlaneUnion;
    bool fRoundCaps;
    bool fWideColor;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

class ButtCapDashedCircleOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            SkPoint center,
                            SkScalar radius,
                            SkScalar strokeWidth,
                            SkScalar startAngle,
                            SkScalar onAngle,
                            SkScalar offAngle,
                            SkScalar phaseAngle) {
        return Helper::FactoryHelper<ButtCapDashedCircleOp>(context,
                                                            std::move(paint),
                                                            viewMatrix,
                                                            center,
                                                            radius,
                                                            strokeWidth,
                                                            startAngle,
                                                            onAngle,
                                                            offAngle,
                                                            phaseAngle);
    }

    ButtCapDashedCircleOp(GrProcessorSet* processorSet,
                          const SkPMColor4f& color,
                          const SkMatrix& viewMatrix,
                          SkPoint center,
                          SkScalar radius,
                          SkScalar strokeWidth,
                          SkScalar startAngle,
                          SkScalar onAngle,
                          SkScalar offAngle,
                          SkScalar phaseAngle)
            : GrMeshDrawOp(ClassID())
            , fViewMatrixIfUsingLocalCoords(viewMatrix)
            , fHelper(processorSet, GrAAType::kCoverage) {
        float vm[9];
        matrix_to_9(viewMatrix, vm);
        FfiDashedCircleSetup s;
        skia_rs_ganesh_ops_draw_dashed_circle_setup(
                vm, center.fX, center.fY, radius, strokeWidth, startAngle, onAngle, offAngle,
                phaseAngle, &s);
        fCircles.push_back(Circle{color,
                                  s.outer_radius,
                                  s.inner_radius,
                                  s.on_angle,
                                  s.total_angle,
                                  s.start_angle,
                                  s.phase_angle,
                                  rect_from_4(s.dev_bounds)});
        this->setBounds(rect_from_4(s.op_bounds), HasAABloat::kYes, IsHairline::kNo);
        fVertCount = 16;
        fIndexCount = 48;
    }

    const char* name() const override { return "ButtCappedDashedCircleOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(caps,
                                          clip,
                                          clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel,
                                          &fCircles.front().fColor,
                                          &fWideColor);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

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
        SkMatrix localMatrix;
        if (!fViewMatrixIfUsingLocalCoords.invert(&localMatrix)) {
            return;
        }
        GrGeometryProcessor* gp =
                ButtCapDashedCircleGeometryProcessor::Make(arena, fWideColor, localMatrix);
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
        sk_sp<const GrBuffer> vertexBuffer;
        int firstVertex;
        VertexWriter vertices = target->makeVertexWriter(
                fProgramInfo->geomProc().vertexStride(), fVertCount, &vertexBuffer, &firstVertex);
        if (!vertices) {
            return false;
        }
        sk_sp<const GrBuffer> indexBuffer;
        int firstIndex = 0;
        uint16_t* indices = target->makeIndexSpace(fIndexCount, &indexBuffer, &firstIndex);
        if (!indices) {
            return false;
        }
        int currStartVertex = 0;
        uint8_t vbuf[16 * 80];
        for (const auto& circle : fCircles) {
            float col[4] = {circle.fColor.fR, circle.fColor.fG, circle.fColor.fB, circle.fColor.fA};
            float db[4];
            rect_to_4(circle.fDevBounds, db);
            size_t vbytes = 0, icnt = 0;
            int vcnt = skia_rs_ganesh_ops_draw_dashed_circle_emit(col,
                                                                  fWideColor,
                                                                  circle.fOuterRadius,
                                                                  circle.fInnerRadius,
                                                                  circle.fOnAngle,
                                                                  circle.fTotalAngle,
                                                                  circle.fStartAngle,
                                                                  circle.fPhaseAngle,
                                                                  db,
                                                                  SkToU16(currStartVertex),
                                                                  vbuf,
                                                                  indices,
                                                                  &vbytes,
                                                                  &icnt);
            vertices << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(vbuf), vbytes);
            indices += icnt;
            currStartVertex += vcnt;
        }
        fMesh = target->allocMesh();
        fMesh->setIndexed(std::move(indexBuffer),
                          fIndexCount,
                          firstIndex,
                          0,
                          fVertCount - 1,
                          GrPrimitiveRestart::kNo,
                          std::move(vertexBuffer),
                          firstVertex);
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
        auto that = t->cast<ButtCapDashedCircleOp>();
        if (fVertCount + that->fVertCount > 65536) {
            return CombineResult::kCannotCombine;
        }
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds())) {
            return CombineResult::kCannotCombine;
        }
        if (fHelper.usesLocalCoords() &&
            !SkMatrixPriv::CheapEqual(
                    fViewMatrixIfUsingLocalCoords, that->fViewMatrixIfUsingLocalCoords)) {
            return CombineResult::kCannotCombine;
        }
        fCircles.push_back_n(that->fCircles.size(), that->fCircles.begin());
        fVertCount += that->fVertCount;
        fIndexCount += that->fIndexCount;
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (int i = 0; i < fCircles.size(); ++i) {
            string.appendf("Color: 0x%08x Rect [L: %.2f, T: %.2f, R: %.2f, B: %.2f],"
                           "InnerRad: %.2f, OuterRad: %.2f, OnAngle: %.2f, TotalAngle: %.2f, "
                           "Phase: %.2f\n",
                           fCircles[i].fColor.toBytes_RGBA(),
                           fCircles[i].fDevBounds.fLeft, fCircles[i].fDevBounds.fTop,
                           fCircles[i].fDevBounds.fRight, fCircles[i].fDevBounds.fBottom,
                           fCircles[i].fInnerRadius, fCircles[i].fOuterRadius,
                           fCircles[i].fOnAngle, fCircles[i].fTotalAngle, fCircles[i].fPhaseAngle);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    struct Circle {
        SkPMColor4f fColor;
        SkScalar fOuterRadius;
        SkScalar fInnerRadius;
        SkScalar fOnAngle;
        SkScalar fTotalAngle;
        SkScalar fStartAngle;
        SkScalar fPhaseAngle;
        SkRect fDevBounds;
    };

    SkMatrix fViewMatrixIfUsingLocalCoords;
    Helper fHelper;
    STArray<1, Circle, true> fCircles;
    int fVertCount;
    int fIndexCount;
    bool fWideColor;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

class EllipseOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRect& ellipse,
                            const SkStrokeRec& stroke) {
        float vm[9], e4[4];
        matrix_to_9(viewMatrix, vm);
        rect_to_4(ellipse, e4);
        FfiEllipseSetup setup;
        if (!skia_rs_ganesh_ops_draw_ellipse_op_setup(
                    vm,
                    e4,
                    static_cast<int32_t>(stroke.getStyle()),
                    stroke.getWidth(),
                    context->priv().caps()->shaderCaps()->fFloatIs32Bits,
                    &setup)) {
            return nullptr;
        }
        return Helper::FactoryHelper<EllipseOp>(context, std::move(paint), viewMatrix, setup);
    }

    EllipseOp(GrProcessorSet* processorSet,
              const SkPMColor4f& color,
              const SkMatrix& viewMatrix,
              const FfiEllipseSetup& setup)
            : INHERITED(ClassID())
            , fViewMatrixIfUsingLocalCoords(viewMatrix)
            , fHelper(processorSet, GrAAType::kCoverage)
            , fStroked(setup.stroked)
            , fUseScale(false) {
        fEllipses.emplace_back(Ellipse{color,
                                       setup.x_radius,
                                       setup.y_radius,
                                       setup.inner_x_radius,
                                       setup.inner_y_radius,
                                       rect_from_4(setup.dev_bounds)});
        this->setBounds(fEllipses.back().fDevBounds, HasAABloat::kYes, IsHairline::kNo);
    }

    const char* name() const override { return "EllipseOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        fUseScale = !caps.shaderCaps()->fFloatIs32Bits &&
                    !caps.shaderCaps()->fHasLowFragmentPrecision;
        return fHelper.finalizeProcessors(caps,
                                          clip,
                                          clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel,
                                          &fEllipses.front().fColor,
                                          &fWideColor);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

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
        SkMatrix localMatrix;
        if (!fViewMatrixIfUsingLocalCoords.invert(&localMatrix)) {
            return;
        }
        GrGeometryProcessor* gp =
                EllipseGeometryProcessor::Make(arena, fStroked, fWideColor, fUseScale, localMatrix);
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
        QuadHelper helper(target, fProgramInfo->geomProc().vertexStride(), fEllipses.size());
        VertexWriter verts{helper.vertices()};
        if (!verts) {
            return false;
        }
        bool usesMSAA = target->usesMSAASurface();
        uint8_t buf[4 * 64];
        for (const auto& ellipse : fEllipses) {
            float col[4] = {ellipse.fColor.fR, ellipse.fColor.fG, ellipse.fColor.fB, ellipse.fColor.fA};
            float db[4];
            rect_to_4(ellipse.fDevBounds, db);
            size_t n = skia_rs_ganesh_ops_draw_ellipse_op_emit(col,
                                                               fWideColor,
                                                               ellipse.fXRadius,
                                                               ellipse.fYRadius,
                                                               ellipse.fInnerXRadius,
                                                               ellipse.fInnerYRadius,
                                                               db,
                                                               fStroked,
                                                               fUseScale,
                                                               usesMSAA,
                                                               buf);
            verts << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(buf), n);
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
        EllipseOp* that = t->cast<EllipseOp>();
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds()) ||
            fStroked != that->fStroked ||
            (fHelper.usesLocalCoords() &&
             !SkMatrixPriv::CheapEqual(
                     fViewMatrixIfUsingLocalCoords, that->fViewMatrixIfUsingLocalCoords))) {
            return CombineResult::kCannotCombine;
        }
        fEllipses.push_back_n(that->fEllipses.size(), that->fEllipses.begin());
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string = SkStringPrintf("Stroked: %d\n", fStroked);
        for (const auto& geo : fEllipses) {
            string.appendf("Color: 0x%08x Rect [L: %.2f, T: %.2f, R: %.2f, B: %.2f], "
                           "XRad: %.2f, YRad: %.2f, InnerXRad: %.2f, InnerYRad: %.2f\n",
                           geo.fColor.toBytes_RGBA(),
                           geo.fDevBounds.fLeft, geo.fDevBounds.fTop,
                           geo.fDevBounds.fRight, geo.fDevBounds.fBottom,
                           geo.fXRadius, geo.fYRadius, geo.fInnerXRadius, geo.fInnerYRadius);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    struct Ellipse {
        SkPMColor4f fColor;
        SkScalar fXRadius;
        SkScalar fYRadius;
        SkScalar fInnerXRadius;
        SkScalar fInnerYRadius;
        SkRect fDevBounds;
    };

    SkMatrix fViewMatrixIfUsingLocalCoords;
    Helper fHelper;
    bool fStroked;
    bool fWideColor;
    bool fUseScale;
    STArray<1, Ellipse, true> fEllipses;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

class DIEllipseOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRect& ellipse,
                            const SkStrokeRec& stroke) {
        float vm[9], e4[4];
        matrix_to_9(viewMatrix, vm);
        rect_to_4(ellipse, e4);
        FfiDIEllipseSetup setup;
        if (!skia_rs_ganesh_ops_draw_di_ellipse_op_setup(
                    vm,
                    e4,
                    static_cast<int32_t>(stroke.getStyle()),
                    stroke.getWidth(),
                    context->priv().caps()->shaderCaps()->fFloatIs32Bits,
                    &setup)) {
            return nullptr;
        }
        return Helper::FactoryHelper<DIEllipseOp>(context, std::move(paint), setup, viewMatrix);
    }

    DIEllipseOp(GrProcessorSet* processorSet,
                const SkPMColor4f& color,
                const FfiDIEllipseSetup& setup,
                const SkMatrix& viewMatrix)
            : INHERITED(ClassID())
            , fHelper(processorSet, GrAAType::kCoverage)
            , fUseScale(false) {
        fEllipses.emplace_back(Ellipse{viewMatrix,
                                       color,
                                       setup.x_radius,
                                       setup.y_radius,
                                       setup.inner_x_radius,
                                       setup.inner_y_radius,
                                       setup.geo_dx,
                                       setup.geo_dy,
                                       static_cast<DIEllipseStyle>(setup.style),
                                       rect_from_4(setup.bounds)});
        this->setTransformedBounds(
                fEllipses[0].fBounds, viewMatrix, HasAABloat::kYes, IsHairline::kNo);
    }

    const char* name() const override { return "DIEllipseOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        fUseScale = !caps.shaderCaps()->fFloatIs32Bits &&
                    !caps.shaderCaps()->fHasLowFragmentPrecision;
        return fHelper.finalizeProcessors(caps,
                                          clip,
                                          clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel,
                                          &fEllipses.front().fColor,
                                          &fWideColor);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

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
        GrGeometryProcessor* gp = DIEllipseGeometryProcessor::Make(
                arena, fWideColor, fUseScale, fEllipses[0].fViewMatrix, fEllipses[0].fStyle);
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
        QuadHelper helper(target, fProgramInfo->geomProc().vertexStride(), fEllipses.size());
        VertexWriter verts{helper.vertices()};
        if (!verts) {
            return false;
        }
        bool usesMSAA = target->usesMSAASurface();
        uint8_t buf[4 * 64];
        for (const auto& ellipse : fEllipses) {
            float col[4] = {ellipse.fColor.fR, ellipse.fColor.fG, ellipse.fColor.fB, ellipse.fColor.fA};
            float b4[4];
            rect_to_4(ellipse.fBounds, b4);
            size_t n = skia_rs_ganesh_ops_draw_di_ellipse_op_emit(
                    col,
                    fWideColor,
                    ellipse.fXRadius,
                    ellipse.fYRadius,
                    ellipse.fInnerXRadius,
                    ellipse.fInnerYRadius,
                    ellipse.fGeoDx,
                    ellipse.fGeoDy,
                    b4,
                    static_cast<uint32_t>(fEllipses[0].fStyle),
                    fUseScale,
                    usesMSAA,
                    buf);
            verts << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(buf), n);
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
        DIEllipseOp* that = t->cast<DIEllipseOp>();
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds()) ||
            fEllipses[0].fStyle != that->fEllipses[0].fStyle ||
            !SkMatrixPriv::CheapEqual(fEllipses[0].fViewMatrix, that->fEllipses[0].fViewMatrix)) {
            return CombineResult::kCannotCombine;
        }
        fEllipses.push_back_n(that->fEllipses.size(), that->fEllipses.begin());
        fWideColor |= that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (const auto& geo : fEllipses) {
            string.appendf("Color: 0x%08x Rect [L: %.2f, T: %.2f, R: %.2f, B: %.2f], XRad: %.2f, "
                           "YRad: %.2f, InnerXRad: %.2f, InnerYRad: %.2f, GeoDX: %.2f, "
                           "GeoDY: %.2f\n",
                           geo.fColor.toBytes_RGBA(),
                           geo.fBounds.fLeft, geo.fBounds.fTop,
                           geo.fBounds.fRight, geo.fBounds.fBottom,
                           geo.fXRadius, geo.fYRadius, geo.fInnerXRadius, geo.fInnerYRadius,
                           geo.fGeoDx, geo.fGeoDy);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    struct Ellipse {
        SkMatrix fViewMatrix;
        SkPMColor4f fColor;
        SkScalar fXRadius;
        SkScalar fYRadius;
        SkScalar fInnerXRadius;
        SkScalar fInnerYRadius;
        SkScalar fGeoDx;
        SkScalar fGeoDy;
        DIEllipseStyle fStyle;
        SkRect fBounds;
    };

    Helper fHelper;
    bool fWideColor;
    bool fUseScale;
    STArray<1, Ellipse, true> fEllipses;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

class CircularRRectOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRect& devRect,
                            float devRadius,
                            float devStrokeWidth,
                            bool strokeOnly) {
        return Helper::FactoryHelper<CircularRRectOp>(
                context, std::move(paint), viewMatrix, devRect, devRadius, devStrokeWidth, strokeOnly);
    }

    CircularRRectOp(GrProcessorSet* processorSet,
                    const SkPMColor4f& color,
                    const SkMatrix& viewMatrix,
                    const SkRect& devRect,
                    float devRadius,
                    float devStrokeWidth,
                    bool strokeOnly)
            : INHERITED(ClassID())
            , fViewMatrixIfUsingLocalCoords(viewMatrix)
            , fHelper(processorSet, GrAAType::kCoverage) {
        float dr4[4];
        rect_to_4(devRect, dr4);
        FfiCircularRRectSetup s;
        skia_rs_ganesh_ops_draw_circular_rrect_setup(
                dr4, devRadius, devStrokeWidth, strokeOnly, &s);
        this->setBounds(rect_from_4(s.op_bounds), HasAABloat::kYes, IsHairline::kNo);
        fRRects.emplace_back(RRect{
                color, s.inner_radius, s.outer_radius, rect_from_4(s.dev_bounds), s.rrect_type});
        fVertCount = s.vert_count;
        fIndexCount = s.index_count;
        fAllFill = (s.rrect_type == 0);
    }

    const char* name() const override { return "CircularRRectOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        return fHelper.finalizeProcessors(caps,
                                          clip,
                                          clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel,
                                          &fRRects.front().fColor,
                                          &fWideColor);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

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
        SkMatrix localMatrix;
        if (!fViewMatrixIfUsingLocalCoords.invert(&localMatrix)) {
            return;
        }
        GrGeometryProcessor* gp = CircleGeometryProcessor::Make(
                arena, !fAllFill, false, false, false, false, fWideColor, localMatrix);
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
        sk_sp<const GrBuffer> vertexBuffer;
        int firstVertex;
        VertexWriter verts = target->makeVertexWriter(
                fProgramInfo->geomProc().vertexStride(), fVertCount, &vertexBuffer, &firstVertex);
        if (!verts) {
            return false;
        }
        sk_sp<const GrBuffer> indexBuffer;
        int firstIndex = 0;
        uint16_t* indices = target->makeIndexSpace(fIndexCount, &indexBuffer, &firstIndex);
        if (!indices) {
            return false;
        }
        int currStartVertex = 0;
        uint8_t vbuf[24 * 48];
        for (const auto& rrect : fRRects) {
            float col[4] = {rrect.fColor.fR, rrect.fColor.fG, rrect.fColor.fB, rrect.fColor.fA};
            float db[4];
            rect_to_4(rrect.fDevBounds, db);
            size_t vbytes = 0, icnt = 0;
            int vcnt = skia_rs_ganesh_ops_draw_circular_rrect_emit(col,
                                                                   fWideColor,
                                                                   rrect.fInnerRadius,
                                                                   rrect.fOuterRadius,
                                                                   db,
                                                                   rrect.fType,
                                                                   SkToU16(currStartVertex),
                                                                   vbuf,
                                                                   indices,
                                                                   &vbytes,
                                                                   &icnt);
            verts << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(vbuf), vbytes);
            indices += icnt;
            currStartVertex += vcnt;
        }
        fMesh = target->allocMesh();
        fMesh->setIndexed(std::move(indexBuffer),
                          fIndexCount,
                          firstIndex,
                          0,
                          fVertCount - 1,
                          GrPrimitiveRestart::kNo,
                          std::move(vertexBuffer),
                          firstVertex);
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
        CircularRRectOp* that = t->cast<CircularRRectOp>();
        if (!skia_rs_ganesh_ops_draw_shadow_can_combine(
                    fVertCount, fIndexCount, that->fVertCount, that->fIndexCount)) {
            return CombineResult::kCannotCombine;
        }
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds())) {
            return CombineResult::kCannotCombine;
        }
        if (fHelper.usesLocalCoords() &&
            !SkMatrixPriv::CheapEqual(
                    fViewMatrixIfUsingLocalCoords, that->fViewMatrixIfUsingLocalCoords)) {
            return CombineResult::kCannotCombine;
        }
        fRRects.push_back_n(that->fRRects.size(), that->fRRects.begin());
        fVertCount += that->fVertCount;
        fIndexCount += that->fIndexCount;
        fAllFill = fAllFill && that->fAllFill;
        fWideColor = fWideColor || that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (int i = 0; i < fRRects.size(); ++i) {
            string.appendf("Color: 0x%08x Rect [L: %.2f, T: %.2f, R: %.2f, B: %.2f],"
                           "InnerRad: %.2f, OuterRad: %.2f\n",
                           fRRects[i].fColor.toBytes_RGBA(),
                           fRRects[i].fDevBounds.fLeft, fRRects[i].fDevBounds.fTop,
                           fRRects[i].fDevBounds.fRight, fRRects[i].fDevBounds.fBottom,
                           fRRects[i].fInnerRadius, fRRects[i].fOuterRadius);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    struct RRect {
        SkPMColor4f fColor;
        SkScalar fInnerRadius;
        SkScalar fOuterRadius;
        SkRect fDevBounds;
        int32_t fType;
    };

    SkMatrix fViewMatrixIfUsingLocalCoords;
    Helper fHelper;
    int fVertCount;
    int fIndexCount;
    bool fAllFill;
    bool fWideColor;
    STArray<1, RRect, true> fRRects;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

class EllipticalRRectOp final : public GrMeshDrawOp {
private:
    using Helper = GrSimpleMeshDrawOpHelper;

public:
    DEFINE_OP_CLASS_ID

    static GrOp::Owner Make(GrRecordingContext* context,
                            GrPaint&& paint,
                            const SkMatrix& viewMatrix,
                            const SkRect& devRect,
                            float devXRadius,
                            float devYRadius,
                            SkVector devStrokeWidths,
                            bool strokeOnly) {
        float dr4[4];
        rect_to_4(devRect, dr4);
        FfiEllipseSetup setup;
        if (!skia_rs_ganesh_ops_draw_elliptical_rrect_setup(dr4,
                                                            devXRadius,
                                                            devYRadius,
                                                            devStrokeWidths.fX,
                                                            devStrokeWidths.fY,
                                                            strokeOnly,
                                                            &setup)) {
            return nullptr;
        }
        return Helper::FactoryHelper<EllipticalRRectOp>(context, std::move(paint), viewMatrix, setup);
    }

    EllipticalRRectOp(GrProcessorSet* processorSet,
                      const SkPMColor4f& color,
                      const SkMatrix& viewMatrix,
                      const FfiEllipseSetup& setup)
            : INHERITED(ClassID())
            , fViewMatrixIfUsingLocalCoords(viewMatrix)
            , fHelper(processorSet, GrAAType::kCoverage)
            , fStroked(setup.stroked)
            , fUseScale(false) {
        SkRect bounds = rect_from_4(setup.dev_bounds);
        this->setBounds(bounds, HasAABloat::kYes, IsHairline::kNo);
        fRRects.emplace_back(RRect{color,
                                   setup.x_radius,
                                   setup.y_radius,
                                   setup.inner_x_radius,
                                   setup.inner_y_radius,
                                   bounds});
    }

    const char* name() const override { return "EllipticalRRectOp"; }

    void visitProxies(const GrVisitProxyFunc& func) const override {
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        } else {
            fHelper.visitProxies(func);
        }
    }

    GrProcessorSet::Analysis finalize(const GrCaps& caps,
                                      const GrAppliedClip* clip,
                                      GrClampType clampType) override {
        fUseScale = !caps.shaderCaps()->fFloatIs32Bits;
        return fHelper.finalizeProcessors(caps,
                                          clip,
                                          clampType,
                                          GrProcessorAnalysisCoverage::kSingleChannel,
                                          &fRRects.front().fColor,
                                          &fWideColor);
    }

    FixedFunctionFlags fixedFunctionFlags() const override { return fHelper.fixedFunctionFlags(); }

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
        SkMatrix localMatrix;
        if (!fViewMatrixIfUsingLocalCoords.invert(&localMatrix)) {
            return;
        }
        GrGeometryProcessor* gp =
                EllipseGeometryProcessor::Make(arena, fStroked, fWideColor, fUseScale, localMatrix);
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
                skia_rs_ganesh_ops_draw_oval_standard_rrect_indices(fStroked, &idxLen);
        SKGPU_DEFINE_STATIC_UNIQUE_KEY(gOvalStrokeRRectOnlyIndexBufferKey);
        SKGPU_DEFINE_STATIC_UNIQUE_KEY(gOvalRRectOnlyIndexBufferKey);
        sk_sp<const GrBuffer> indexBuffer =
                target->resourceProvider()->findOrCreatePatternedIndexBuffer(
                        idxData,
                        static_cast<int>(idxLen),
                        256,
                        16,
                        fStroked ? gOvalStrokeRRectOnlyIndexBufferKey : gOvalRRectOnlyIndexBufferKey);
        if (!indexBuffer) {
            return false;
        }
        PatternHelper helper(target,
                             GrPrimitiveType::kTriangles,
                             fProgramInfo->geomProc().vertexStride(),
                             std::move(indexBuffer),
                             16,
                             static_cast<int>(idxLen),
                             fRRects.size(),
                             256);
        VertexWriter verts{helper.vertices()};
        if (!verts) {
            return false;
        }
        bool usesMSAA = target->usesMSAASurface();
        uint8_t buf[16 * 64];
        for (const auto& rrect : fRRects) {
            float col[4] = {rrect.fColor.fR, rrect.fColor.fG, rrect.fColor.fB, rrect.fColor.fA};
            float db[4];
            rect_to_4(rrect.fDevBounds, db);
            size_t n = skia_rs_ganesh_ops_draw_elliptical_rrect_emit(col,
                                                                     fWideColor,
                                                                     rrect.fXRadius,
                                                                     rrect.fYRadius,
                                                                     rrect.fInnerXRadius,
                                                                     rrect.fInnerYRadius,
                                                                     db,
                                                                     fStroked,
                                                                     fUseScale,
                                                                     usesMSAA,
                                                                     buf);
            verts << skgpu::VertexWriter::Array(reinterpret_cast<const char*>(buf), n);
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
        EllipticalRRectOp* that = t->cast<EllipticalRRectOp>();
        if (!fHelper.isCompatible(that->fHelper, caps, this->bounds(), that->bounds()) ||
            fStroked != that->fStroked ||
            (fHelper.usesLocalCoords() &&
             !SkMatrixPriv::CheapEqual(
                     fViewMatrixIfUsingLocalCoords, that->fViewMatrixIfUsingLocalCoords))) {
            return CombineResult::kCannotCombine;
        }
        fRRects.push_back_n(that->fRRects.size(), that->fRRects.begin());
        fWideColor = fWideColor || that->fWideColor;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string = SkStringPrintf("Stroked: %d\n", fStroked);
        for (const auto& geo : fRRects) {
            string.appendf("Color: 0x%08x Rect [L: %.2f, T: %.2f, R: %.2f, B: %.2f], "
                           "XRad: %.2f, YRad: %.2f, InnerXRad: %.2f, InnerYRad: %.2f\n",
                           geo.fColor.toBytes_RGBA(),
                           geo.fDevBounds.fLeft, geo.fDevBounds.fTop,
                           geo.fDevBounds.fRight, geo.fDevBounds.fBottom,
                           geo.fXRadius, geo.fYRadius, geo.fInnerXRadius, geo.fInnerYRadius);
        }
        string += fHelper.dumpInfo();
        return string;
    }
#endif

    struct RRect {
        SkPMColor4f fColor;
        SkScalar fXRadius;
        SkScalar fYRadius;
        SkScalar fInnerXRadius;
        SkScalar fInnerYRadius;
        SkRect fDevBounds;
    };

    SkMatrix fViewMatrixIfUsingLocalCoords;
    Helper fHelper;
    bool fStroked;
    bool fWideColor;
    bool fUseScale;
    STArray<1, RRect, true> fRRects;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

}  // anonymous namespace

GrOp::Owner GrOvalOpFactory::MakeCircularRRectOp(GrRecordingContext* context,
                                                 GrPaint&& paint,
                                                 const SkMatrix& viewMatrix,
                                                 const SkRRect& rrect,
                                                 const SkStrokeRec& stroke,
                                                 const GrShaderCaps*) {
    float vm[9], rb[4], outBounds[4], scaledRadius = 0, scaledStroke = -1;
    bool isStrokeOnly = false;
    matrix_to_9(viewMatrix, vm);
    rect_to_4(rrect.getBounds(), rb);
    if (!skia_rs_ganesh_ops_draw_factory_circular_rrect_params(
                vm,
                rb,
                SkRRectPriv::GetSimpleRadii(rrect).fX,
                static_cast<int32_t>(stroke.getStyle()),
                stroke.getWidth(),
                outBounds,
                &scaledRadius,
                &scaledStroke,
                &isStrokeOnly)) {
        return nullptr;
    }
    return CircularRRectOp::Make(context,
                                 std::move(paint),
                                 viewMatrix,
                                 rect_from_4(outBounds),
                                 scaledRadius,
                                 scaledStroke,
                                 isStrokeOnly);
}

GrOp::Owner make_rrect_op(GrRecordingContext* context,
                          GrPaint&& paint,
                          const SkMatrix& viewMatrix,
                          const SkRRect& rrect,
                          const SkStrokeRec& stroke) {
    float vm[9], rb[4], outBounds[4], xr = 0, yr = 0, ss[2] = {-1, -1};
    bool isStrokeOnly = false;
    matrix_to_9(viewMatrix, vm);
    rect_to_4(rrect.getBounds(), rb);
    SkVector radii = SkRRectPriv::GetSimpleRadii(rrect);
    if (!skia_rs_ganesh_ops_draw_factory_elliptical_rrect_params(
                vm,
                rb,
                radii.fX,
                radii.fY,
                static_cast<int32_t>(stroke.getStyle()),
                stroke.getWidth(),
                outBounds,
                &xr,
                &yr,
                ss,
                &isStrokeOnly)) {
        return nullptr;
    }
    return EllipticalRRectOp::Make(context,
                                   std::move(paint),
                                   viewMatrix,
                                   rect_from_4(outBounds),
                                   xr,
                                   yr,
                                   SkVector{ss[0], ss[1]},
                                   isStrokeOnly);
}

GrOp::Owner GrOvalOpFactory::MakeRRectOp(GrRecordingContext* context,
                                         GrPaint&& paint,
                                         const SkMatrix& viewMatrix,
                                         const SkRRect& rrect,
                                         const SkStrokeRec& stroke,
                                         const GrShaderCaps* shaderCaps) {
    if (rrect.isOval()) {
        return MakeOvalOp(context,
                          std::move(paint),
                          viewMatrix,
                          rrect.getBounds(),
                          GrStyle(stroke, nullptr),
                          shaderCaps);
    }
    if (!viewMatrix.rectStaysRect() || !rrect.isSimple()) {
        return nullptr;
    }
    return make_rrect_op(context, std::move(paint), viewMatrix, rrect, stroke);
}

GrOp::Owner GrOvalOpFactory::MakeCircleOp(GrRecordingContext* context,
                                          GrPaint&& paint,
                                          const SkMatrix& viewMatrix,
                                          const SkRect& oval,
                                          const GrStyle& style,
                                          const GrShaderCaps* shaderCaps) {
    SkScalar width = oval.width();
    auto r = width / 2.f;
    SkPoint center = {oval.centerX(), oval.centerY()};
    if (style.hasNonDashPathEffect()) {
        return nullptr;
    } else if (style.isDashed()) {
        if (style.strokeRec().getCap() != SkPaint::kButt_Cap || style.dashIntervalCnt() != 2 ||
            style.strokeRec().getWidth() >= width) {
            return nullptr;
        }
        auto onInterval = style.dashIntervals()[0];
        auto offInterval = style.dashIntervals()[1];
        if (offInterval == 0) {
            GrStyle strokeStyle(style.strokeRec(), nullptr);
            return MakeOvalOp(context, std::move(paint), viewMatrix, oval, strokeStyle, shaderCaps);
        } else if (onInterval == 0) {
            return nullptr;
        }
        return ButtCapDashedCircleOp::Make(context,
                                           std::move(paint),
                                           viewMatrix,
                                           center,
                                           r,
                                           style.strokeRec().getWidth(),
                                           0.f,
                                           onInterval / r,
                                           offInterval / r,
                                           style.dashPhase() / r);
    }
    return CircleOp::Make(context, std::move(paint), viewMatrix, center, r, style);
}

GrOp::Owner GrOvalOpFactory::MakeOvalOp(GrRecordingContext* context,
                                        GrPaint&& paint,
                                        const SkMatrix& viewMatrix,
                                        const SkRect& oval,
                                        const GrStyle& style,
                                        const GrShaderCaps* shaderCaps) {
    if (style.pathEffect()) {
        return nullptr;
    }
    if (viewMatrix.rectStaysRect()) {
        return EllipseOp::Make(context, std::move(paint), viewMatrix, oval, style.strokeRec());
    }
    if (shaderCaps->fShaderDerivativeSupport) {
        SkScalar a = viewMatrix[SkMatrix::kMScaleX];
        SkScalar b = viewMatrix[SkMatrix::kMSkewX];
        SkScalar c = viewMatrix[SkMatrix::kMSkewY];
        SkScalar d = viewMatrix[SkMatrix::kMScaleY];
        if (a * a + c * c > SK_ScalarNearlyZero && b * b + d * d > SK_ScalarNearlyZero) {
            return DIEllipseOp::Make(
                    context, std::move(paint), viewMatrix, oval, style.strokeRec());
        }
    }
    return nullptr;
}

GrOp::Owner GrOvalOpFactory::MakeArcOp(GrRecordingContext* context,
                                       GrPaint&& paint,
                                       const SkMatrix& viewMatrix,
                                       const SkRect& oval,
                                       SkScalar startAngle,
                                       SkScalar sweepAngle,
                                       bool useCenter,
                                       const GrStyle& style,
                                       const GrShaderCaps*) {
    SkScalar width = oval.width();
    if (SkScalarAbs(sweepAngle) >= 360.f) {
        return nullptr;
    }
    if (!SkScalarNearlyEqual(width, oval.height()) || !circle_stays_circle(viewMatrix)) {
        return nullptr;
    }
    SkPoint center = {oval.centerX(), oval.centerY()};
    CircleOp::ArcParams arcParams = {
            SkDegreesToRadians(startAngle), SkDegreesToRadians(sweepAngle), useCenter};
    return CircleOp::Make(context, std::move(paint), viewMatrix, center, width / 2.f, style, &arcParams);
}

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(CircleOp) {
    if (numSamples > 1) {
        return nullptr;
    }
    do {
        SkScalar rotate = random->nextSScalar1() * 360.f;
        SkScalar translateX = random->nextSScalar1() * 1000.f;
        SkScalar translateY = random->nextSScalar1() * 1000.f;
        SkScalar scale;
        do {
            scale = random->nextSScalar1() * 100.f;
        } while (scale == 0);
        SkMatrix viewMatrix;
        viewMatrix.setRotate(rotate);
        viewMatrix.postTranslate(translateX, translateY);
        viewMatrix.postScale(scale, scale);
        SkRect circle = GrTest::TestSquare(random);
        SkPoint center = {circle.centerX(), circle.centerY()};
        SkScalar radius = circle.width() / 2.f;
        SkStrokeRec stroke = GrTest::TestStrokeRec(random);
        CircleOp::ArcParams arcParamsTmp;
        const CircleOp::ArcParams* arcParams = nullptr;
        if (random->nextBool()) {
            arcParamsTmp.fStartAngleRadians = random->nextSScalar1() * SK_ScalarPI * 2;
            arcParamsTmp.fSweepAngleRadians = random->nextSScalar1() * SK_ScalarPI * 2 - .01f;
            arcParamsTmp.fUseCenter = random->nextBool();
            arcParams = &arcParamsTmp;
        }
        GrOp::Owner op = CircleOp::Make(
                context, std::move(paint), viewMatrix, center, radius, GrStyle(stroke, nullptr), arcParams);
        if (op) {
            return op;
        }
        assert_alive(paint);
    } while (true);
}

GR_DRAW_OP_TEST_DEFINE(ButtCapDashedCircleOp) {
    if (numSamples > 1) {
        return nullptr;
    }
    SkScalar rotate = random->nextSScalar1() * 360.f;
    SkScalar translateX = random->nextSScalar1() * 1000.f;
    SkScalar translateY = random->nextSScalar1() * 1000.f;
    SkScalar scale;
    do {
        scale = random->nextSScalar1() * 100.f;
    } while (scale == 0);
    SkMatrix viewMatrix;
    viewMatrix.setRotate(rotate);
    viewMatrix.postTranslate(translateX, translateY);
    viewMatrix.postScale(scale, scale);
    SkRect circle = GrTest::TestSquare(random);
    SkPoint center = {circle.centerX(), circle.centerY()};
    SkScalar radius = circle.width() / 2.f;
    SkScalar strokeWidth = random->nextRangeScalar(0.001f * radius, 1.8f * radius);
    SkScalar onAngle = random->nextRangeScalar(0.01f, 1000.f);
    SkScalar offAngle = random->nextRangeScalar(0.01f, 1000.f);
    SkScalar startAngle = random->nextRangeScalar(-1000.f, 1000.f);
    SkScalar phase = random->nextRangeScalar(-1000.f, 1000.f);
    return ButtCapDashedCircleOp::Make(context,
                                       std::move(paint),
                                       viewMatrix,
                                       center,
                                       radius,
                                       strokeWidth,
                                       startAngle,
                                       onAngle,
                                       offAngle,
                                       phase);
}

GR_DRAW_OP_TEST_DEFINE(EllipseOp) {
    SkMatrix viewMatrix = GrTest::TestMatrixRectStaysRect(random);
    SkRect ellipse = GrTest::TestSquare(random);
    return EllipseOp::Make(
            context, std::move(paint), viewMatrix, ellipse, GrTest::TestStrokeRec(random));
}

GR_DRAW_OP_TEST_DEFINE(DIEllipseOp) {
    SkMatrix viewMatrix = GrTest::TestMatrix(random);
    SkRect ellipse = GrTest::TestSquare(random);
    return DIEllipseOp::Make(
            context, std::move(paint), viewMatrix, ellipse, GrTest::TestStrokeRec(random));
}

GR_DRAW_OP_TEST_DEFINE(CircularRRectOp) {
    do {
        SkScalar rotate = random->nextSScalar1() * 360.f;
        SkScalar translateX = random->nextSScalar1() * 1000.f;
        SkScalar translateY = random->nextSScalar1() * 1000.f;
        SkScalar scale;
        do {
            scale = random->nextSScalar1() * 100.f;
        } while (scale == 0);
        SkMatrix viewMatrix;
        viewMatrix.setRotate(rotate);
        viewMatrix.postTranslate(translateX, translateY);
        viewMatrix.postScale(scale, scale);
        SkRect rect = GrTest::TestRect(random);
        SkScalar radius = random->nextRangeF(0.1f, 10.f);
        SkRRect rrect = SkRRect::MakeRectXY(rect, radius, radius);
        if (rrect.isOval()) {
            continue;
        }
        GrOp::Owner op = GrOvalOpFactory::MakeCircularRRectOp(
                context, std::move(paint), viewMatrix, rrect, GrTest::TestStrokeRec(random), nullptr);
        if (op) {
            return op;
        }
        assert_alive(paint);
    } while (true);
}

GR_DRAW_OP_TEST_DEFINE(RRectOp) {
    SkMatrix viewMatrix = GrTest::TestMatrixRectStaysRect(random);
    const SkRRect& rrect = GrTest::TestRRectSimple(random);
    return make_rrect_op(
            context, std::move(paint), viewMatrix, rrect, GrTest::TestStrokeRec(random));
}
#endif

#endif  // !defined(SK_ENABLE_OPTIMIZE_SIZE)

// ============================================================================
// 3. ShadowRRectOp
// ============================================================================

namespace {

class ShadowCircularRRectOp final : public GrMeshDrawOp {
public:
    DEFINE_OP_CLASS_ID

    ShadowCircularRRectOp(GrColor color,
                          const SkRect& devRect,
                          float devRadius,
                          bool isCircle,
                          float blurRadius,
                          float insetWidth,
                          GrSurfaceProxyView falloffView)
            : INHERITED(ClassID()), fFalloffView(std::move(falloffView)) {
        float dr4[4];
        rect_to_4(devRect, dr4);
        FfiShadowGeometry geo;
        skia_rs_ganesh_ops_draw_shadow_classify(
                color, dr4, devRadius, isCircle, blurRadius, insetWidth, &geo, &fVertCount,
                &fIndexCount);
        this->setBounds(devRect, HasAABloat::kNo, IsHairline::kNo);
        fGeoData.push_back(geo);
    }

    const char* name() const override { return "ShadowCircularRRectOp"; }
    FixedFunctionFlags fixedFunctionFlags() const override { return FixedFunctionFlags::kNone; }
    GrProcessorSet::Analysis finalize(const GrCaps&, const GrAppliedClip*, GrClampType) override {
        return GrProcessorSet::EmptySetAnalysis();
    }

private:
    static constexpr size_t kCircleVertexSize = 24;

    GrProgramInfo* programInfo() override { return fProgramInfo; }

    void onCreateProgramInfo(const GrCaps* caps,
                             SkArenaAlloc* arena,
                             const GrSurfaceProxyView& writeView,
                             bool usesMSAASurface,
                             GrAppliedClip&& appliedClip,
                             const GrDstProxyView& dstProxyView,
                             GrXferBarrierFlags renderPassXferBarriers,
                             GrLoadOp colorLoadOp) override {
        GrGeometryProcessor* gp = GrRRectShadowGeoProc::Make(arena, fFalloffView);
        SkASSERT(kCircleVertexSize == gp->vertexStride());
        fProgramInfo = GrSimpleMeshDrawOpHelper::CreateProgramInfo(caps,
                                                                   arena,
                                                                   writeView,
                                                                   usesMSAASurface,
                                                                   std::move(appliedClip),
                                                                   dstProxyView,
                                                                   gp,
                                                                   GrProcessorSet::MakeEmptySet(),
                                                                   GrPrimitiveType::kTriangles,
                                                                   renderPassXferBarriers,
                                                                   colorLoadOp,
                                                                   GrPipeline::InputFlags::kNone,
                                                                   &GrUserStencilSettings::kUnused);
    }

    bool onPrepareDraws(GrMeshDrawTarget* target) override {
        sk_sp<const GrBuffer> vertexBuffer;
        int firstVertex;
        uint8_t* verts = static_cast<uint8_t*>(target->makeVertexSpace(
                kCircleVertexSize, fVertCount, &vertexBuffer, &firstVertex));
        if (!verts) {
            return false;
        }
        sk_sp<const GrBuffer> indexBuffer;
        int firstIndex = 0;
        uint16_t* indices = target->makeIndexSpace(fIndexCount, &indexBuffer, &firstIndex);
        if (!indices) {
            return false;
        }
        int currStartVertex = 0;
        for (const FfiShadowGeometry& geo : fGeoData) {
            size_t vbytes = 0, icnt = 0;
            int vcnt = skia_rs_ganesh_ops_draw_shadow_emit(
                    &geo, SkToU16(currStartVertex), verts, indices, &vbytes, &icnt);
            verts += vbytes;
            indices += icnt;
            currStartVertex += vcnt;
        }
        fMesh = target->allocMesh();
        fMesh->setIndexed(std::move(indexBuffer),
                          fIndexCount,
                          firstIndex,
                          0,
                          SkTo<uint16_t>(fVertCount - 1),
                          GrPrimitiveRestart::kNo,
                          std::move(vertexBuffer),
                          firstVertex);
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
        flushState->bindPipelineAndScissorClip(*fProgramInfo, chainBounds);
        flushState->bindTextures(
                fProgramInfo->geomProc(), *fFalloffView.proxy(), fProgramInfo->pipeline());
        return flushState->drawMesh(*fMesh);
    }

    CombineResult onCombineIfPossible(GrOp* t, SkArenaAlloc*, const GrCaps&) override {
        auto that = t->cast<ShadowCircularRRectOp>();
        if (!skia_rs_ganesh_ops_draw_shadow_can_combine(
                    fVertCount, fIndexCount, that->fVertCount, that->fIndexCount)) {
            return CombineResult::kCannotCombine;
        }
        fGeoData.push_back_n(that->fGeoData.size(), that->fGeoData.begin());
        fVertCount += that->fVertCount;
        fIndexCount += that->fIndexCount;
        return CombineResult::kMerged;
    }

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        SkString string;
        for (int i = 0; i < fGeoData.size(); ++i) {
            string.appendf("Color: 0x%08x Rect [L: %.2f, T: %.2f, R: %.2f, B: %.2f],"
                           "OuterRad: %.2f, Umbra: %.2f, InnerRad: %.2f, BlurRad: %.2f\n",
                           fGeoData[i].color,
                           fGeoData[i].dev_bounds[0], fGeoData[i].dev_bounds[1],
                           fGeoData[i].dev_bounds[2], fGeoData[i].dev_bounds[3],
                           fGeoData[i].outer_radius, fGeoData[i].umbra_inset,
                           fGeoData[i].inner_radius, fGeoData[i].blur_radius);
        }
        return string;
    }
#endif

    void visitProxies(const GrVisitProxyFunc& func) const override {
        func(fFalloffView.proxy(), skgpu::Mipmapped(false));
        if (fProgramInfo) {
            fProgramInfo->visitFPProxies(func);
        }
    }

    STArray<1, FfiShadowGeometry, true> fGeoData;
    int fVertCount;
    int fIndexCount;
    GrSurfaceProxyView fFalloffView;
    GrSimpleMesh* fMesh = nullptr;
    GrProgramInfo* fProgramInfo = nullptr;

    using INHERITED = GrMeshDrawOp;
};

}  // anonymous namespace

namespace skgpu::ganesh::ShadowRRectOp {

static GrSurfaceProxyView create_falloff_texture(GrRecordingContext* rContext) {
    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    skgpu::UniqueKey key;
    skgpu::UniqueKey::Builder builder(&key, kDomain, 0, "Shadow Gaussian Falloff");
    builder.finish();

    auto threadSafeCache = rContext->priv().threadSafeCache();
    GrSurfaceProxyView view = threadSafeCache->find(key);
    if (view) {
        return view;
    }

    static const int kWidth = 128;
    static const size_t kRowBytes = kWidth * GrColorTypeBytesPerPixel(GrColorType::kAlpha_8);
    SkBitmap bitmap;
    bitmap.allocPixels(SkImageInfo::MakeA8(kWidth, 1), kRowBytes);
    skia_rs_ganesh_ops_draw_shadow_falloff_lut(static_cast<uint8_t*>(bitmap.getPixels()));
    bitmap.setImmutable();

    view = std::get<0>(GrMakeUncachedBitmapProxyView(rContext, GrMippedBitmap(bitmap)));
    if (!view) {
        return {};
    }
    return threadSafeCache->add(key, view);
}

GrOp::Owner Make(GrRecordingContext* context,
                 GrColor color,
                 const SkMatrix& viewMatrix,
                 const SkRRect& rrect,
                 SkScalar blurWidth,
                 SkScalar insetWidth) {
    GrSurfaceProxyView falloffView = create_falloff_texture(context);
    if (!falloffView) {
        return nullptr;
    }
    float vm[9], rb[4], outBounds[4], scaledRadius = 0, scaledInset = 0;
    matrix_to_9(viewMatrix, vm);
    rect_to_4(rrect.getBounds(), rb);
    if (!skia_rs_ganesh_ops_draw_shadow_scale_params(
                vm, rb, SkRRectPriv::GetSimpleRadii(rrect).fX, insetWidth, outBounds,
                &scaledRadius, &scaledInset)) {
        return nullptr;
    }
    return GrOp::Make<ShadowCircularRRectOp>(context,
                                             color,
                                             rect_from_4(outBounds),
                                             scaledRadius,
                                             rrect.isOval(),
                                             blurWidth,
                                             scaledInset,
                                             std::move(falloffView));
}

}  // namespace skgpu::ganesh::ShadowRRectOp

#if defined(GPU_TEST_UTILS)
GR_DRAW_OP_TEST_DEFINE(ShadowRRectOp) {
    do {
        SkScalar rotate = random->nextSScalar1() * 360.f;
        SkScalar translateX = random->nextSScalar1() * 1000.f;
        SkScalar translateY = random->nextSScalar1() * 1000.f;
        SkScalar scale = random->nextSScalar1() * 100.f;
        SkMatrix viewMatrix;
        viewMatrix.setRotate(rotate);
        viewMatrix.postTranslate(translateX, translateY);
        viewMatrix.postScale(scale, scale);
        SkScalar insetWidth = random->nextSScalar1() * 72.f;
        SkScalar blurWidth = random->nextSScalar1() * 72.f;
        bool isCircle = random->nextBool();
        GrColor color = paint.getColor4f().toBytes_RGBA();
        if (isCircle) {
            SkRect circle = GrTest::TestSquare(random);
            SkRRect rrect = SkRRect::MakeOval(circle);
            if (auto op = skgpu::ganesh::ShadowRRectOp::Make(
                        context, color, viewMatrix, rrect, blurWidth, insetWidth)) {
                return op;
            }
        } else {
            SkRRect rrect;
            do {
                rrect = GrTest::TestRRectSimple(random);
            } while (!SkRRectPriv::IsSimpleCircular(rrect));
            if (auto op = skgpu::ganesh::ShadowRRectOp::Make(
                        context, color, viewMatrix, rrect, blurWidth, insetWidth)) {
                return op;
            }
        }
    } while (true);
}
#endif
