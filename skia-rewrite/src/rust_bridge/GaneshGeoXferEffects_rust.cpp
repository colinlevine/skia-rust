/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/effects/GrBezierEffect.cpp
 *   - src/gpu/ganesh/effects/GrBitmapTextGeoProc.cpp
 *   - src/gpu/ganesh/effects/GrDistanceFieldGeoProc.cpp
 *   - src/gpu/ganesh/effects/GrShadowGeoProc.cpp
 *   - src/gpu/ganesh/effects/GrDisableColorXP.cpp
 *   - src/gpu/ganesh/effects/GrCoverageSetOpXP.cpp
 *   - src/gpu/ganesh/effects/GrCustomXfermode.cpp
 *   - src/gpu/ganesh/effects/GrPorterDuffXferProcessor.cpp
 *
 * Delegates all key packing, shader codegen, blend-equation / formula selection,
 * and XP analysis logic to safe Rust (`skia-rs-ganesh-effects`).
 */

#include "src/gpu/ganesh/effects/GrBezierEffect.h"
#include "src/gpu/ganesh/effects/GrBitmapTextGeoProc.h"
#include "src/gpu/ganesh/effects/GrCoverageSetOpXP.h"
#include "src/gpu/ganesh/effects/GrCustomXfermode.h"
#include "src/gpu/ganesh/effects/GrDisableColorXP.h"
#include "src/gpu/ganesh/effects/GrDistanceFieldGeoProc.h"
#include "src/gpu/ganesh/effects/GrPorterDuffXferProcessor.h"
#include "src/gpu/ganesh/effects/GrShadowGeoProc.h"

#include "include/core/SkBlendMode.h"
#include "include/core/SkColor.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMath.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkColorData.h"
#include "src/core/SkDistanceFieldGen.h"
#include "src/core/SkRandom.h"
#include "src/core/SkSLTypeShared.h"
#include "src/gpu/Blend.h"
#include "src/gpu/BlendFormula.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/MaskFormat.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrColor.h"
#include "src/gpu/ganesh/GrProcessorAnalysis.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/effects/GrAtlasedShaderHelpers.h"
#include "src/gpu/ganesh/glsl/GrGLSLBlend.h"
#include "src/gpu/ganesh/glsl/GrGLSLColorSpaceXformHelper.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/gpu/ganesh/glsl/GrGLSLVarying.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iterator>
#include <memory>
#include <optional>
#include <string>

using MaskFormat = skgpu::MaskFormat;
using skgpu::BlendFormula;

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);

struct FfiPorterDuffDecision {
    int32_t choice;
    uint8_t primary_output;
    uint8_t secondary_output;
    uint8_t equation;
    uint8_t src_coeff;
    uint8_t dst_coeff;
};

static void append_to_fp_frag(void* ctx, const char* data, size_t len) {
    auto* fb = static_cast<GrGLSLFPFragmentBuilder*>(ctx);
    fb->codeAppend(std::string(data, len).c_str());
}

static void append_to_xp_frag(void* ctx, const char* data, size_t len) {
    auto* fb = static_cast<GrGLSLXPFragmentBuilder*>(ctx);
    fb->codeAppend(std::string(data, len).c_str());
}

static void append_to_vert(void* ctx, const char* data, size_t len) {
    auto* vb = static_cast<GrGLSLVertexBuilder*>(ctx);
    vb->codeAppend(std::string(data, len).c_str());
}

static BlendFormula formula_from_decision(const FfiPorterDuffDecision& d) {
    return BlendFormula(static_cast<BlendFormula::OutputType>(d.primary_output),
                        static_cast<BlendFormula::OutputType>(d.secondary_output),
                        static_cast<skgpu::BlendEquation>(d.equation),
                        static_cast<skgpu::BlendCoeff>(d.src_coeff),
                        static_cast<skgpu::BlendCoeff>(d.dst_coeff));
}

extern "C" {
// Bezier
uint32_t skia_rs_ganesh_effects_conic_base_key(uint8_t coverage_scale, bool uses_local_coords);
uint32_t skia_rs_ganesh_effects_quad_base_key(uint8_t coverage_scale, bool uses_local_coords);
void skia_rs_ganesh_effects_conic_emit_frag(const char* v_fs_in,
                                            const char* output_coverage,
                                            const char* coverage_scale_uni,
                                            FfiStrCallback out_cb,
                                            void* out_ctx);
void skia_rs_ganesh_effects_quad_emit_frag(const char* v_fs_in,
                                           const char* output_coverage,
                                           const char* coverage_scale_uni,
                                           FfiStrCallback out_cb,
                                           void* out_ctx);

// BitmapText
bool skia_rs_ganesh_effects_bitmap_text_has_vertex_color(int32_t format);
void skia_rs_ganesh_effects_bitmap_text_emit_output(int32_t format,
                                                    const char* output_color,
                                                    const char* output_coverage,
                                                    FfiStrCallback out_cb,
                                                    void* out_ctx);

// DistanceField
uint32_t skia_rs_ganesh_effects_df_a8_key_word0(uint32_t flags, uint32_t matrix_key);
uint32_t skia_rs_ganesh_effects_df_path_key_word0(uint32_t flags,
                                                  uint32_t matrix_key,
                                                  uint32_t matrix_key_bits,
                                                  bool has_perspective);
uint32_t skia_rs_ganesh_effects_df_lcd_key_word0(uint32_t flags, uint32_t matrix_key);
void skia_rs_ganesh_effects_df_a8_emit_frag(uint32_t flags,
                                            bool avoid_dfdx,
                                            const char* st_fs_in,
                                            const char* distance_adjust_uni,
                                            const char* output_coverage,
                                            FfiStrCallback out_cb,
                                            void* out_ctx);
void skia_rs_ganesh_effects_df_path_emit_frag(uint32_t flags,
                                              bool avoid_dfdx,
                                              const char* st_fs_in,
                                              const char* output_coverage,
                                              FfiStrCallback out_cb,
                                              void* out_ctx);
void skia_rs_ganesh_effects_df_lcd_emit_vert_delta(uint32_t flags,
                                                   const char* delta_vs_out,
                                                   const char* atlas_dims_inv_name,
                                                   FfiStrCallback out_cb,
                                                   void* out_ctx);
void skia_rs_ganesh_effects_df_lcd_emit_pre_lookup(uint32_t flags,
                                                   bool avoid_dfdx,
                                                   const char* uv_fs_in,
                                                   const char* st_fs_in,
                                                   const char* delta_fs_in,
                                                   FfiStrCallback out_cb,
                                                   void* out_ctx);
void skia_rs_ganesh_effects_df_lcd_emit_post_lookup(uint32_t flags,
                                                    const char* distance_adjust_uni,
                                                    const char* output_coverage,
                                                    FfiStrCallback out_cb,
                                                    void* out_ctx);

// Shadow
void skia_rs_ganesh_effects_shadow_emit_frag(const char* tex_lookup_expr,
                                             const char* output_coverage,
                                             FfiStrCallback out_cb,
                                             void* out_ctx);

// DisableColorXP
void skia_rs_ganesh_effects_disable_color_emit(bool must_write_to_frag_color,
                                               const char* output_primary,
                                               FfiStrCallback out_cb,
                                               void* out_ctx);

// CoverageSetOpXP
void skia_rs_ganesh_effects_cov_set_op_blend_coeffs(int32_t region_op,
                                                    uint8_t* out_src,
                                                    uint8_t* out_dst);
void skia_rs_ganesh_effects_cov_set_op_emit(bool invert_coverage,
                                            const char* output_primary,
                                            const char* input_coverage,
                                            FfiStrCallback out_cb,
                                            void* out_ctx);

// CustomXfermode
bool skia_rs_ganesh_effects_custom_xfer_is_supported(int32_t mode);
uint8_t skia_rs_ganesh_effects_custom_xfer_hw_eq(int32_t mode);
bool skia_rs_ganesh_effects_custom_xfer_can_use_hw(bool advanced_blend_support,
                                                   int32_t coverage,
                                                   bool equation_disabled);
int32_t skia_rs_ganesh_effects_custom_xfer_barrier_type(bool has_hw_blend_eq,
                                                        bool advanced_coherent_support);
uint32_t skia_rs_ganesh_effects_custom_xfer_analysis(int32_t blend_eq_support,
                                                     int32_t coverage,
                                                     bool equation_disabled);
void skia_rs_ganesh_effects_custom_xfer_emit_hw(const char* output_primary,
                                                const char* input_coverage,
                                                const char* input_color,
                                                FfiStrCallback out_cb,
                                                void* out_ctx);

// PorterDuffXferProcessor
uint32_t skia_rs_ganesh_effects_porter_duff_key(uint8_t primary_output, uint8_t secondary_output);
void skia_rs_ganesh_effects_porter_duff_emit_output(uint8_t output_type,
                                                    const char* output,
                                                    const char* in_color,
                                                    const char* in_coverage,
                                                    FfiStrCallback out_cb,
                                                    void* out_ctx);
void skia_rs_ganesh_effects_pdlcd_emit(const char* output_primary,
                                       const char* alpha_uni,
                                       const char* input_coverage,
                                       FfiStrCallback out_cb,
                                       void* out_ctx);
void skia_rs_ganesh_effects_pdlcd_params(const float* pm4,
                                         float* out_blend_const4,
                                         float* out_alpha);
void skia_rs_ganesh_effects_porter_duff_select_xp(int32_t mode,
                                                  bool color_is_opaque,
                                                  bool color_is_constant,
                                                  int32_t coverage,
                                                  bool dual_source_blending,
                                                  bool dst_read_in_shader,
                                                  bool should_collapse_src_over,
                                                  int32_t clamp_type,
                                                  FfiPorterDuffDecision* out);
void skia_rs_ganesh_effects_porter_duff_select_src_over(bool color_is_opaque,
                                                        bool color_is_constant,
                                                        int32_t coverage,
                                                        bool dual_source_blending,
                                                        bool dst_read_in_shader,
                                                        bool should_collapse_src_over,
                                                        FfiPorterDuffDecision* out);
uint32_t skia_rs_ganesh_effects_porter_duff_analysis(int32_t mode,
                                                     bool color_is_opaque,
                                                     bool color_is_constant,
                                                     int32_t coverage,
                                                     bool dual_source_blending,
                                                     bool dst_read_in_shader,
                                                     int32_t clamp_type);
}  // extern "C"

}  // namespace

// ============================================================================
// 1. GrBezierEffect (GrConicEffect & GrQuadEffect)
// ============================================================================

class GrConicEffect::Impl : public ProgramImpl {
public:
    void setData(const GrGLSLProgramDataManager& pdman,
                 const GrShaderCaps& shaderCaps,
                 const GrGeometryProcessor& geomProc) override {
        const GrConicEffect& ce = geomProc.cast<GrConicEffect>();
        SetTransform(pdman, shaderCaps, fViewMatrixUniform, ce.fViewMatrix, &fViewMatrix);
        SetTransform(pdman, shaderCaps, fLocalMatrixUniform, ce.fLocalMatrix, &fLocalMatrix);
        if (fColor != ce.fColor) {
            pdman.set4fv(fColorUniform, 1, ce.fColor.vec());
            fColor = ce.fColor;
        }
        if (ce.fCoverageScale != 0xff && ce.fCoverageScale != fCoverageScale) {
            pdman.set1f(fCoverageScaleUniform, GrNormalizeByteToFloat(ce.fCoverageScale));
            fCoverageScale = ce.fCoverageScale;
        }
    }

private:
    void onEmitCode(EmitArgs&, GrGPArgs*) override;

    std::optional<SkMatrix> fViewMatrix;
    std::optional<SkMatrix> fLocalMatrix;
    SkPMColor4f fColor = SK_PMColor4fILLEGAL;
    uint8_t fCoverageScale = 0xFF;

    UniformHandle fColorUniform;
    UniformHandle fCoverageScaleUniform;
    UniformHandle fViewMatrixUniform;
    UniformHandle fLocalMatrixUniform;
};

void GrConicEffect::Impl::onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) {
    GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
    const GrConicEffect& gp = args.fGeomProc.cast<GrConicEffect>();
    GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
    GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

    varyingHandler->emitAttributes(gp);

    GrGLSLVarying v(SkSLType::kFloat4);
    varyingHandler->addVarying("ConicCoeffs", &v);
    vertBuilder->codeAppendf("%s = %s;", v.vsOut(), gp.inConicCoeffs().name());

    GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
    fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
    this->setupUniformColor(fragBuilder, uniformHandler, args.fOutputColor, &fColorUniform);

    WriteOutputPosition(vertBuilder,
                        uniformHandler,
                        *args.fShaderCaps,
                        gpArgs,
                        gp.inPosition().name(),
                        gp.fViewMatrix,
                        &fViewMatrixUniform);
    if (gp.fUsesLocalCoords) {
        WriteLocalCoord(vertBuilder,
                        uniformHandler,
                        *args.fShaderCaps,
                        gpArgs,
                        gp.inPosition().asShaderVar(),
                        gp.fLocalMatrix,
                        &fLocalMatrixUniform);
    }

    fragBuilder->declAppend(GrShaderVar("edgeAlpha", SkSLType::kHalf, 0));
    fragBuilder->declAppend(GrShaderVar("dklmdx", SkSLType::kFloat3, 0));
    fragBuilder->declAppend(GrShaderVar("dklmdy", SkSLType::kFloat3, 0));
    fragBuilder->declAppend(GrShaderVar("dfdx", SkSLType::kFloat, 0));
    fragBuilder->declAppend(GrShaderVar("dfdy", SkSLType::kFloat, 0));
    fragBuilder->declAppend(GrShaderVar("gF", SkSLType::kFloat2, 0));
    fragBuilder->declAppend(GrShaderVar("gFM", SkSLType::kFloat, 0));
    fragBuilder->declAppend(GrShaderVar("func", SkSLType::kFloat, 0));

    const char* coverageScale = nullptr;
    if (gp.fCoverageScale != 0xff) {
        fCoverageScaleUniform = uniformHandler->addUniform(
                nullptr, kFragment_GrShaderFlag, SkSLType::kFloat, "Coverage", &coverageScale);
    }

    skia_rs_ganesh_effects_conic_emit_frag(
            v.fsIn(), args.fOutputCoverage, coverageScale, append_to_fp_frag, fragBuilder);
}

GrConicEffect::~GrConicEffect() = default;

void GrConicEffect::addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    uint32_t key = skia_rs_ganesh_effects_conic_base_key(fCoverageScale, fUsesLocalCoords);
    key = ProgramImpl::AddMatrixKeys(
            caps, key, fViewMatrix, fUsesLocalCoords ? fLocalMatrix : SkMatrix::I());
    b->add32(key);
}

std::unique_ptr<GrGeometryProcessor::ProgramImpl> GrConicEffect::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

GrConicEffect::GrConicEffect(const SkPMColor4f& color,
                             const SkMatrix& viewMatrix,
                             uint8_t coverage,
                             const SkMatrix& localMatrix,
                             bool usesLocalCoords)
        : INHERITED(kGrConicEffect_ClassID)
        , fColor(color)
        , fViewMatrix(viewMatrix)
        , fLocalMatrix(viewMatrix)
        , fUsesLocalCoords(usesLocalCoords)
        , fCoverageScale(coverage) {
    this->setVertexAttributesWithImplicitOffsets(kAttributes, std::size(kAttributes));
}

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(GrConicEffect)
#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* GrConicEffect::TestCreate(GrProcessorTestData* d) {
    GrColor color = GrTest::RandomColor(d->fRandom);
    SkMatrix viewMatrix = GrTest::TestMatrix(d->fRandom);
    SkMatrix localMatrix = GrTest::TestMatrix(d->fRandom);
    bool usesLocalCoords = d->fRandom->nextBool();
    return GrConicEffect::Make(d->allocator(),
                               SkPMColor4f::FromBytes_RGBA(color),
                               viewMatrix,
                               *d->caps(),
                               localMatrix,
                               usesLocalCoords);
}
#endif

class GrQuadEffect::Impl : public ProgramImpl {
public:
    void setData(const GrGLSLProgramDataManager& pdman,
                 const GrShaderCaps& shaderCaps,
                 const GrGeometryProcessor& geomProc) override {
        const GrQuadEffect& qe = geomProc.cast<GrQuadEffect>();
        SetTransform(pdman, shaderCaps, fViewMatrixUniform, qe.fViewMatrix, &fViewMatrix);
        SetTransform(pdman, shaderCaps, fLocalMatrixUniform, qe.fLocalMatrix, &fLocalMatrix);
        if (qe.fColor != fColor) {
            pdman.set4fv(fColorUniform, 1, qe.fColor.vec());
            fColor = qe.fColor;
        }
        if (qe.fCoverageScale != 0xff && qe.fCoverageScale != fCoverageScale) {
            pdman.set1f(fCoverageScaleUniform, GrNormalizeByteToFloat(qe.fCoverageScale));
            fCoverageScale = qe.fCoverageScale;
        }
    }

private:
    void onEmitCode(EmitArgs&, GrGPArgs*) override;

    std::optional<SkMatrix> fViewMatrix;
    std::optional<SkMatrix> fLocalMatrix;
    SkPMColor4f fColor = SK_PMColor4fILLEGAL;
    uint8_t fCoverageScale = 0xFF;

    UniformHandle fColorUniform;
    UniformHandle fCoverageScaleUniform;
    UniformHandle fViewMatrixUniform;
    UniformHandle fLocalMatrixUniform;
};

void GrQuadEffect::Impl::onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) {
    GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
    const GrQuadEffect& gp = args.fGeomProc.cast<GrQuadEffect>();
    GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
    GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

    varyingHandler->emitAttributes(gp);

    GrGLSLVarying v(SkSLType::kHalf4);
    varyingHandler->addVarying("HairQuadEdge", &v);
    vertBuilder->codeAppendf("%s = %s;", v.vsOut(), gp.inHairQuadEdge().name());

    GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
    fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
    this->setupUniformColor(fragBuilder, uniformHandler, args.fOutputColor, &fColorUniform);

    WriteOutputPosition(vertBuilder,
                        uniformHandler,
                        *args.fShaderCaps,
                        gpArgs,
                        gp.inPosition().name(),
                        gp.fViewMatrix,
                        &fViewMatrixUniform);
    if (gp.fUsesLocalCoords) {
        WriteLocalCoord(vertBuilder,
                        uniformHandler,
                        *args.fShaderCaps,
                        gpArgs,
                        gp.inPosition().asShaderVar(),
                        gp.fLocalMatrix,
                        &fLocalMatrixUniform);
    }

    const char* coverageScale = nullptr;
    if (gp.fCoverageScale != 0xFF) {
        fCoverageScaleUniform = uniformHandler->addUniform(
                nullptr, kFragment_GrShaderFlag, SkSLType::kHalf, "Coverage", &coverageScale);
    }

    skia_rs_ganesh_effects_quad_emit_frag(
            v.fsIn(), args.fOutputCoverage, coverageScale, append_to_fp_frag, fragBuilder);
}

GrQuadEffect::~GrQuadEffect() = default;

void GrQuadEffect::addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    uint32_t key = skia_rs_ganesh_effects_quad_base_key(fCoverageScale, fUsesLocalCoords);
    key = ProgramImpl::AddMatrixKeys(
            caps, key, fViewMatrix, fUsesLocalCoords ? fLocalMatrix : SkMatrix::I());
    b->add32(key);
}

std::unique_ptr<GrGeometryProcessor::ProgramImpl> GrQuadEffect::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

GrQuadEffect::GrQuadEffect(const SkPMColor4f& color,
                           const SkMatrix& viewMatrix,
                           uint8_t coverage,
                           const SkMatrix& localMatrix,
                           bool usesLocalCoords)
        : INHERITED(kGrQuadEffect_ClassID)
        , fColor(color)
        , fViewMatrix(viewMatrix)
        , fLocalMatrix(localMatrix)
        , fUsesLocalCoords(usesLocalCoords)
        , fCoverageScale(coverage) {
    this->setVertexAttributesWithImplicitOffsets(kAttributes, std::size(kAttributes));
}

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(GrQuadEffect)
#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* GrQuadEffect::TestCreate(GrProcessorTestData* d) {
    GrColor color = GrTest::RandomColor(d->fRandom);
    SkMatrix viewMatrix = GrTest::TestMatrix(d->fRandom);
    SkMatrix localMatrix = GrTest::TestMatrix(d->fRandom);
    bool usesLocalCoords = d->fRandom->nextBool();
    return GrQuadEffect::Make(d->allocator(),
                              SkPMColor4f::FromBytes_RGBA(color),
                              viewMatrix,
                              *d->caps(),
                              localMatrix,
                              usesLocalCoords);
}
#endif

// ============================================================================
// 2. GrBitmapTextGeoProc
// ============================================================================

class GrBitmapTextGeoProc::Impl : public ProgramImpl {
public:
    void setData(const GrGLSLProgramDataManager& pdman,
                 const GrShaderCaps& shaderCaps,
                 const GrGeometryProcessor& geomProc) override {
        const GrBitmapTextGeoProc& btgp = geomProc.cast<GrBitmapTextGeoProc>();
        if (btgp.fColor != fColor && !btgp.hasVertexColor()) {
            pdman.set4fv(fColorUniform, 1, btgp.fColor.vec());
            fColor = btgp.fColor;
        }
        const SkISize& atlasDimensions = btgp.fAtlasDimensions;
        SkASSERT(SkIsPow2(atlasDimensions.fWidth) && SkIsPow2(atlasDimensions.fHeight));
        if (fAtlasDimensions != atlasDimensions) {
            pdman.set2f(fAtlasDimensionsInvUniform,
                        1.0f / atlasDimensions.fWidth,
                        1.0f / atlasDimensions.fHeight);
            fAtlasDimensions = atlasDimensions;
        }
        SetTransform(pdman, shaderCaps, fLocalMatrixUniform, btgp.fLocalMatrix, &fLocalMatrix);
        fColorSpaceXformHelper.setData(pdman, btgp.fColorSpaceXform.get());
    }

private:
    void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
        const GrBitmapTextGeoProc& btgp = args.fGeomProc.cast<GrBitmapTextGeoProc>();
        GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
        GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
        GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

        fColorSpaceXformHelper.emitCode(uniformHandler, btgp.fColorSpaceXform.get());
        varyingHandler->emitAttributes(btgp);

        const char* atlasDimensionsInvName;
        fAtlasDimensionsInvUniform = uniformHandler->addUniform(
                nullptr, kVertex_GrShaderFlag, SkSLType::kFloat2, "AtlasSizeInv",
                &atlasDimensionsInvName);

        GrGLSLVarying uv, texIdx;
        append_index_uv_varyings(args,
                                 btgp.numTextureSamplers(),
                                 btgp.fInTextureCoords.name(),
                                 atlasDimensionsInvName,
                                 &uv,
                                 &texIdx,
                                 nullptr);

        GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
        fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
        if (btgp.hasVertexColor()) {
            varyingHandler->addPassThroughAttribute(btgp.fInColor.asShaderVar(), args.fOutputColor);
        } else {
            this->setupUniformColor(fragBuilder, uniformHandler, args.fOutputColor, &fColorUniform);
        }

        gpArgs->fPositionVar = btgp.fInPosition.asShaderVar();
        WriteLocalCoord(vertBuilder,
                        uniformHandler,
                        *args.fShaderCaps,
                        gpArgs,
                        btgp.fInPosition.asShaderVar(),
                        btgp.fLocalMatrix,
                        &fLocalMatrixUniform);

        fragBuilder->codeAppend("half4 texColor;");
        append_multitexture_lookup(args, btgp.numTextureSamplers(), texIdx, uv.fsIn(), "texColor");
        if (!fColorSpaceXformHelper.isNoop()) {
            fragBuilder->codeAppend("texColor = ");
            fragBuilder->appendColorGamutXform("texColor", &fColorSpaceXformHelper);
            fragBuilder->codeAppend(";");
        }

        skia_rs_ganesh_effects_bitmap_text_emit_output(
                static_cast<int32_t>(btgp.fMaskFormat),
                args.fOutputColor,
                args.fOutputCoverage,
                append_to_fp_frag,
                fragBuilder);
    }

    SkPMColor4f fColor = SK_PMColor4fILLEGAL;
    SkISize fAtlasDimensions = {-1, -1};
    std::optional<SkMatrix> fLocalMatrix;

    UniformHandle fColorUniform;
    UniformHandle fAtlasDimensionsInvUniform;
    UniformHandle fLocalMatrixUniform;
    GrGLSLColorSpaceXformHelper fColorSpaceXformHelper;
};

GrBitmapTextGeoProc::GrBitmapTextGeoProc(const GrShaderCaps& caps,
                                         const SkPMColor4f& color,
                                         bool wideColor,
                                         sk_sp<GrColorSpaceXform> colorSpaceXform,
                                         const GrSurfaceProxyView* views,
                                         int numActiveViews,
                                         GrSamplerState params,
                                         MaskFormat format,
                                         const SkMatrix& localMatrix,
                                         bool usesW)
        : INHERITED(kGrBitmapTextGeoProc_ClassID)
        , fColor(color)
        , fColorSpaceXform(std::move(colorSpaceXform))
        , fLocalMatrix(localMatrix)
        , fUsesW(usesW)
        , fMaskFormat(format) {
    SkASSERT(numActiveViews <= kMaxTextures);
    if (usesW) {
        fInPosition = {"inPosition", kFloat3_GrVertexAttribType, SkSLType::kFloat3};
    } else {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
    }
    if (skia_rs_ganesh_effects_bitmap_text_has_vertex_color(static_cast<int32_t>(fMaskFormat))) {
        fInColor = MakeColorAttribute("inColor", wideColor);
    }
    fInTextureCoords = {"inTextureCoords", kUShort2_GrVertexAttribType,
                        caps.fIntegerSupport ? SkSLType::kUShort2 : SkSLType::kFloat2};
    this->setVertexAttributesWithImplicitOffsets(&fInPosition, 3);

    if (numActiveViews) {
        fAtlasDimensions = views[0].proxy()->dimensions();
    }
    for (int i = 0; i < numActiveViews; ++i) {
        const GrSurfaceProxy* proxy = views[i].proxy();
        SkASSERT(proxy);
        SkASSERT(proxy->dimensions() == fAtlasDimensions);
        fTextureSamplers[i].reset(params, proxy->backendFormat(), views[i].swizzle());
    }
    this->setTextureSamplerCnt(numActiveViews);
}

void GrBitmapTextGeoProc::addNewViews(const GrSurfaceProxyView* views,
                                      int numActiveViews,
                                      GrSamplerState params) {
    SkASSERT(numActiveViews <= kMaxTextures);
    numActiveViews = std::min(numActiveViews, kMaxTextures);
    if (!fTextureSamplers[0].isInitialized()) {
        fAtlasDimensions = views[0].proxy()->dimensions();
    }
    for (int i = 0; i < numActiveViews; ++i) {
        const GrSurfaceProxy* proxy = views[i].proxy();
        SkASSERT(proxy);
        SkASSERT(proxy->dimensions() == fAtlasDimensions);
        if (!fTextureSamplers[i].isInitialized()) {
            fTextureSamplers[i].reset(params, proxy->backendFormat(), views[i].swizzle());
        }
    }
    this->setTextureSamplerCnt(numActiveViews);
}

void GrBitmapTextGeoProc::addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    b->addBool(fUsesW, "usesW");
    static_assert(static_cast<int>(MaskFormat::kLast) < (1u << 2));
    b->addBits(2, static_cast<int>(fMaskFormat), "maskFormat");
    b->addBits(ProgramImpl::kMatrixKeyBits,
               ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix),
               "localMatrixType");
    b->add32(this->numTextureSamplers(), "numTextures");
    b->add32(GrColorSpaceXform::XformKey(fColorSpaceXform.get()), "colorSpaceXform");
}

std::unique_ptr<GrGeometryProcessor::ProgramImpl> GrBitmapTextGeoProc::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(GrBitmapTextGeoProc)
#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* GrBitmapTextGeoProc::TestCreate(GrProcessorTestData* d) {
    auto [view, ct, at] = d->randomView();
    GrSamplerState::WrapMode wrapModes[2];
    GrTest::TestWrapModes(d->fRandom, wrapModes);
    GrSamplerState samplerState(wrapModes, d->fRandom->nextBool()
                                                   ? GrSamplerState::Filter::kLinear
                                                   : GrSamplerState::Filter::kNearest);
    MaskFormat format;
    switch (ct) {
        case GrColorType::kAlpha_8: format = MaskFormat::kA8; break;
        case GrColorType::kBGR_565: format = MaskFormat::kA565; break;
        case GrColorType::kRGBA_8888:
        default: format = MaskFormat::kARGB; break;
    }
    GrColor color = GrTest::RandomColor(d->fRandom);
    bool wideColor = d->fRandom->nextBool();
    SkMatrix localMatrix = GrTest::TestMatrix(d->fRandom);
    bool usesW = d->fRandom->nextBool();
    return GrBitmapTextGeoProc::Make(d->allocator(), *d->caps()->shaderCaps(),
                                     SkPMColor4f::FromBytes_RGBA(color),
                                     wideColor, /*colorSpaceXform=*/nullptr,
                                     &view, 1, samplerState, format, localMatrix, usesW);
}
#endif

// ============================================================================
// 3. GrDistanceFieldGeoProc
// ============================================================================

#if !defined(SK_DISABLE_SDF_TEXT)

class GrDistanceFieldA8TextGeoProc::Impl : public ProgramImpl {
public:
    void setData(const GrGLSLProgramDataManager& pdman,
                 const GrShaderCaps& shaderCaps,
                 const GrGeometryProcessor& geomProc) override {
        const GrDistanceFieldA8TextGeoProc& dfa8gp = geomProc.cast<GrDistanceFieldA8TextGeoProc>();
#ifdef SK_GAMMA_APPLY_TO_A8
        float distanceAdjust = dfa8gp.fDistanceAdjust;
        if (distanceAdjust != fDistanceAdjust) {
            fDistanceAdjust = distanceAdjust;
            pdman.set1f(fDistanceAdjustUni, distanceAdjust);
        }
#endif
        const SkISize& atlasDimensions = dfa8gp.fAtlasDimensions;
        SkASSERT(SkIsPow2(atlasDimensions.fWidth) && SkIsPow2(atlasDimensions.fHeight));
        if (fAtlasDimensions != atlasDimensions) {
            pdman.set2f(fAtlasDimensionsInvUniform,
                        1.0f / atlasDimensions.fWidth,
                        1.0f / atlasDimensions.fHeight);
            fAtlasDimensions = atlasDimensions;
        }
        SetTransform(pdman, shaderCaps, fLocalMatrixUniform, dfa8gp.fLocalMatrix, &fLocalMatrix);
    }

private:
    void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
        const GrDistanceFieldA8TextGeoProc& dfTexEffect =
                args.fGeomProc.cast<GrDistanceFieldA8TextGeoProc>();
        GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
        GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
        GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
        GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

        varyingHandler->emitAttributes(dfTexEffect);

        const char* atlasDimensionsInvName;
        fAtlasDimensionsInvUniform = uniformHandler->addUniform(
                nullptr, kVertex_GrShaderFlag, SkSLType::kFloat2, "AtlasDimensionsInv",
                &atlasDimensionsInvName);
        const char* distanceAdjustUniName = nullptr;
#ifdef SK_GAMMA_APPLY_TO_A8
        fDistanceAdjustUni = uniformHandler->addUniform(
                nullptr, kFragment_GrShaderFlag, SkSLType::kHalf, "DistanceAdjust",
                &distanceAdjustUniName);
#endif
        fragBuilder->codeAppendf("half4 %s;\n", args.fOutputColor);
        varyingHandler->addPassThroughAttribute(dfTexEffect.fInColor.asShaderVar(),
                                                args.fOutputColor);

        gpArgs->fPositionVar = dfTexEffect.fInPosition.asShaderVar();
        WriteLocalCoord(vertBuilder,
                        uniformHandler,
                        *args.fShaderCaps,
                        gpArgs,
                        gpArgs->fPositionVar,
                        dfTexEffect.fLocalMatrix,
                        &fLocalMatrixUniform);

        GrGLSLVarying uv, texIdx, st;
        append_index_uv_varyings(args,
                                 dfTexEffect.numTextureSamplers(),
                                 dfTexEffect.fInTextureCoords.name(),
                                 atlasDimensionsInvName,
                                 &uv,
                                 &texIdx,
                                 &st);

        fragBuilder->codeAppendf("float2 uv = %s;\n", uv.fsIn());
        fragBuilder->codeAppend("half4 texColor;");
        append_multitexture_lookup(
                args, dfTexEffect.numTextureSamplers(), texIdx, "uv", "texColor");

        skia_rs_ganesh_effects_df_a8_emit_frag(
                dfTexEffect.fFlags,
                args.fShaderCaps->fAvoidDfDxForGradientsWhenPossible,
                st.fsIn(),
                distanceAdjustUniName,
                args.fOutputCoverage,
                append_to_fp_frag,
                fragBuilder);
    }

#ifdef SK_GAMMA_APPLY_TO_A8
    float fDistanceAdjust = -1.f;
#endif
    SkISize fAtlasDimensions = {-1, -1};
    std::optional<SkMatrix> fLocalMatrix;
    UniformHandle fDistanceAdjustUni;
    UniformHandle fAtlasDimensionsInvUniform;
    UniformHandle fLocalMatrixUniform;
};

GrDistanceFieldA8TextGeoProc::GrDistanceFieldA8TextGeoProc(const GrShaderCaps& caps,
                                                           const GrSurfaceProxyView* views,
                                                           int numViews,
                                                           GrSamplerState params,
#ifdef SK_GAMMA_APPLY_TO_A8
                                                           float distanceAdjust,
#endif
                                                           uint32_t flags,
                                                           const SkMatrix& localMatrix)
        : INHERITED(kGrDistanceFieldA8TextGeoProc_ClassID)
        , fLocalMatrix(localMatrix)
        , fFlags(flags & kNonLCD_DistanceFieldEffectMask)
#ifdef SK_GAMMA_APPLY_TO_A8
        , fDistanceAdjust(distanceAdjust)
#endif
{
    SkASSERT(numViews <= kMaxTextures);
    SkASSERT(!(flags & ~kNonLCD_DistanceFieldEffectMask));
    if (flags & kPerspective_DistanceFieldEffectFlag) {
        fInPosition = {"inPosition", kFloat3_GrVertexAttribType, SkSLType::kFloat3};
    } else {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
    }
    fInColor = {"inColor", kUByte4_norm_GrVertexAttribType, SkSLType::kHalf4};
    fInTextureCoords = {"inTextureCoords", kUShort2_GrVertexAttribType,
                        caps.fIntegerSupport ? SkSLType::kUShort2 : SkSLType::kFloat2};
    this->setVertexAttributesWithImplicitOffsets(&fInPosition, 3);

    if (numViews) {
        fAtlasDimensions = views[0].proxy()->dimensions();
    }
    for (int i = 0; i < numViews; ++i) {
        const GrSurfaceProxy* proxy = views[i].proxy();
        SkASSERT(proxy);
        SkASSERT(proxy->dimensions() == fAtlasDimensions);
        fTextureSamplers[i].reset(params, proxy->backendFormat(), views[i].swizzle());
    }
    this->setTextureSamplerCnt(numViews);
}

void GrDistanceFieldA8TextGeoProc::addNewViews(const GrSurfaceProxyView* views,
                                               int numViews,
                                               GrSamplerState params) {
    SkASSERT(numViews <= kMaxTextures);
    numViews = std::min(numViews, kMaxTextures);
    if (!fTextureSamplers[0].isInitialized()) {
        fAtlasDimensions = views[0].proxy()->dimensions();
    }
    for (int i = 0; i < numViews; ++i) {
        const GrSurfaceProxy* proxy = views[i].proxy();
        SkASSERT(proxy);
        SkASSERT(proxy->dimensions() == fAtlasDimensions);
        if (!fTextureSamplers[i].isInitialized()) {
            fTextureSamplers[i].reset(params, proxy->backendFormat(), views[i].swizzle());
        }
    }
    this->setTextureSamplerCnt(numViews);
}

void GrDistanceFieldA8TextGeoProc::addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    b->add32(skia_rs_ganesh_effects_df_a8_key_word0(
            fFlags, ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix)));
    b->add32(this->numTextureSamplers());
}

std::unique_ptr<GrGeometryProcessor::ProgramImpl> GrDistanceFieldA8TextGeoProc::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(GrDistanceFieldA8TextGeoProc)
#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* GrDistanceFieldA8TextGeoProc::TestCreate(GrProcessorTestData* d) {
    auto [view, ct, at] = d->randomAlphaOnlyView();
    GrSamplerState::WrapMode wrapModes[2];
    GrTest::TestWrapModes(d->fRandom, wrapModes);
    GrSamplerState samplerState(wrapModes, d->fRandom->nextBool()
                                                   ? GrSamplerState::Filter::kLinear
                                                   : GrSamplerState::Filter::kNearest);
    uint32_t flags = 0;
    flags |= d->fRandom->nextBool() ? kSimilarity_DistanceFieldEffectFlag : 0;
    if (flags & kSimilarity_DistanceFieldEffectFlag) {
        flags |= d->fRandom->nextBool() ? kScaleOnly_DistanceFieldEffectFlag : 0;
    }
    SkMatrix localMatrix = GrTest::TestMatrix(d->fRandom);
#ifdef SK_GAMMA_APPLY_TO_A8
    float lum = d->fRandom->nextF();
#endif
    return GrDistanceFieldA8TextGeoProc::Make(d->allocator(), *d->caps()->shaderCaps(),
                                              &view, 1, samplerState,
#ifdef SK_GAMMA_APPLY_TO_A8
                                              lum,
#endif
                                              flags, localMatrix);
}
#endif

class GrDistanceFieldPathGeoProc::Impl : public ProgramImpl {
public:
    void setData(const GrGLSLProgramDataManager& pdman,
                 const GrShaderCaps& shaderCaps,
                 const GrGeometryProcessor& geomProc) override {
        const GrDistanceFieldPathGeoProc& dfpgp = geomProc.cast<GrDistanceFieldPathGeoProc>();
        SetTransform(pdman, shaderCaps, fLocalMatrixUniform, dfpgp.fLocalMatrix, &fLocalMatrix);
        const SkISize& atlasDimensions = dfpgp.fAtlasDimensions;
        SkASSERT(SkIsPow2(atlasDimensions.fWidth) && SkIsPow2(atlasDimensions.fHeight));
        if (fAtlasDimensions != atlasDimensions) {
            pdman.set2f(fAtlasDimensionsInvUniform,
                        1.0f / atlasDimensions.fWidth,
                        1.0f / atlasDimensions.fHeight);
            fAtlasDimensions = atlasDimensions;
        }
    }

private:
    void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
        const GrDistanceFieldPathGeoProc& dfPathEffect =
                args.fGeomProc.cast<GrDistanceFieldPathGeoProc>();
        GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
        GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
        GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
        GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;

        varyingHandler->emitAttributes(dfPathEffect);

        const char* atlasDimensionsInvName;
        fAtlasDimensionsInvUniform = uniformHandler->addUniform(
                nullptr, kVertex_GrShaderFlag, SkSLType::kFloat2, "AtlasDimensionsInv",
                &atlasDimensionsInvName);

        GrGLSLVarying uv, texIdx, st;
        append_index_uv_varyings(args,
                                 dfPathEffect.numTextureSamplers(),
                                 dfPathEffect.fInTextureCoords.name(),
                                 atlasDimensionsInvName,
                                 &uv,
                                 &texIdx,
                                 &st);

        fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
        varyingHandler->addPassThroughAttribute(dfPathEffect.fInColor.asShaderVar(),
                                                args.fOutputColor);

        gpArgs->fPositionVar = dfPathEffect.fInPosition.asShaderVar();
        WriteLocalCoord(vertBuilder,
                        uniformHandler,
                        *args.fShaderCaps,
                        gpArgs,
                        gpArgs->fPositionVar,
                        dfPathEffect.fLocalMatrix,
                        &fLocalMatrixUniform);

        fragBuilder->codeAppendf("float2 uv = %s;", uv.fsIn());
        fragBuilder->codeAppend("half4 texColor;");
        append_multitexture_lookup(
                args, dfPathEffect.numTextureSamplers(), texIdx, "uv", "texColor");

        skia_rs_ganesh_effects_df_path_emit_frag(
                dfPathEffect.fFlags,
                args.fShaderCaps->fAvoidDfDxForGradientsWhenPossible,
                st.fsIn(),
                args.fOutputCoverage,
                append_to_fp_frag,
                fragBuilder);
    }

    std::optional<SkMatrix> fLocalMatrix;
    UniformHandle fLocalMatrixUniform;
    SkISize fAtlasDimensions;
    UniformHandle fAtlasDimensionsInvUniform;
};

GrDistanceFieldPathGeoProc::GrDistanceFieldPathGeoProc(const GrShaderCaps& caps,
                                                       const GrSurfaceProxyView* views,
                                                       int numViews,
                                                       GrSamplerState params,
                                                       const SkMatrix& localMatrix,
                                                       uint32_t flags)
        : INHERITED(kGrDistanceFieldPathGeoProc_ClassID)
        , fLocalMatrix(localMatrix)
        , fFlags(flags & kPath_DistanceFieldEffectMask) {
    SkASSERT(numViews <= kMaxTextures);
    SkASSERT(!(flags & ~kPath_DistanceFieldEffectMask));
    fInPosition = {"inPosition", kFloat3_GrVertexAttribType, SkSLType::kFloat3};
    fInColor = MakeColorAttribute("inColor", SkToBool(flags & kWideColor_DistanceFieldEffectFlag));
    fInTextureCoords = {"inTextureCoords", kUShort2_GrVertexAttribType,
                        caps.fIntegerSupport ? SkSLType::kUShort2 : SkSLType::kFloat2};
    this->setVertexAttributesWithImplicitOffsets(&fInPosition, 3);

    if (numViews) {
        fAtlasDimensions = views[0].proxy()->dimensions();
    }
    for (int i = 0; i < numViews; ++i) {
        const GrSurfaceProxy* proxy = views[i].proxy();
        SkASSERT(proxy);
        SkASSERT(proxy->dimensions() == fAtlasDimensions);
        fTextureSamplers[i].reset(params, proxy->backendFormat(), views[i].swizzle());
    }
    this->setTextureSamplerCnt(numViews);
}

void GrDistanceFieldPathGeoProc::addNewViews(const GrSurfaceProxyView* views,
                                             int numViews,
                                             GrSamplerState params) {
    SkASSERT(numViews <= kMaxTextures);
    numViews = std::min(numViews, kMaxTextures);
    if (!fTextureSamplers[0].isInitialized()) {
        fAtlasDimensions = views[0].proxy()->dimensions();
    }
    for (int i = 0; i < numViews; ++i) {
        const GrSurfaceProxy* proxy = views[i].proxy();
        SkASSERT(proxy);
        SkASSERT(proxy->dimensions() == fAtlasDimensions);
        if (!fTextureSamplers[i].isInitialized()) {
            fTextureSamplers[i].reset(params, proxy->backendFormat(), views[i].swizzle());
        }
    }
    this->setTextureSamplerCnt(numViews);
}

void GrDistanceFieldPathGeoProc::addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    b->add32(skia_rs_ganesh_effects_df_path_key_word0(
            fFlags,
            ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix),
            ProgramImpl::kMatrixKeyBits,
            fLocalMatrix.hasPerspective()));
    b->add32(this->numTextureSamplers());
}

std::unique_ptr<GrGeometryProcessor::ProgramImpl> GrDistanceFieldPathGeoProc::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(GrDistanceFieldPathGeoProc)
#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* GrDistanceFieldPathGeoProc::TestCreate(GrProcessorTestData* d) {
    auto [view, ct, at] = d->randomAlphaOnlyView();
    GrSamplerState::WrapMode wrapModes[2];
    GrTest::TestWrapModes(d->fRandom, wrapModes);
    GrSamplerState samplerState(wrapModes, d->fRandom->nextBool()
                                                   ? GrSamplerState::Filter::kLinear
                                                   : GrSamplerState::Filter::kNearest);
    uint32_t flags = 0;
    flags |= d->fRandom->nextBool() ? kSimilarity_DistanceFieldEffectFlag : 0;
    if (flags & kSimilarity_DistanceFieldEffectFlag) {
        flags |= d->fRandom->nextBool() ? kScaleOnly_DistanceFieldEffectFlag : 0;
    }
    flags |= d->fRandom->nextBool() ? kWideColor_DistanceFieldEffectFlag : 0;
    SkMatrix localMatrix = GrTest::TestMatrix(d->fRandom);
    return GrDistanceFieldPathGeoProc::Make(
            d->allocator(), *d->caps()->shaderCaps(), &view, 1, samplerState, localMatrix, flags);
}
#endif

class GrDistanceFieldLCDTextGeoProc::Impl : public ProgramImpl {
public:
    void setData(const GrGLSLProgramDataManager& pdman,
                 const GrShaderCaps& shaderCaps,
                 const GrGeometryProcessor& geomProc) override {
        SkASSERT(fDistanceAdjustUni.isValid());
        const GrDistanceFieldLCDTextGeoProc& dflcd = geomProc.cast<GrDistanceFieldLCDTextGeoProc>();
        GrDistanceFieldLCDTextGeoProc::DistanceAdjust wa = dflcd.fDistanceAdjust;
        if (wa != fDistanceAdjust) {
            pdman.set3f(fDistanceAdjustUni, wa.fR, wa.fG, wa.fB);
            fDistanceAdjust = wa;
        }
        const SkISize& atlasDimensions = dflcd.fAtlasDimensions;
        SkASSERT(SkIsPow2(atlasDimensions.fWidth) && SkIsPow2(atlasDimensions.fHeight));
        if (fAtlasDimensions != atlasDimensions) {
            pdman.set2f(fAtlasDimensionsInvUniform,
                        1.0f / atlasDimensions.fWidth,
                        1.0f / atlasDimensions.fHeight);
            fAtlasDimensions = atlasDimensions;
        }
        SetTransform(pdman, shaderCaps, fLocalMatrixUniform, dflcd.fLocalMatrix, &fLocalMatrix);
    }

private:
    void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
        const GrDistanceFieldLCDTextGeoProc& dfTexEffect =
                args.fGeomProc.cast<GrDistanceFieldLCDTextGeoProc>();
        GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
        GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
        GrGLSLUniformHandler* uniformHandler = args.fUniformHandler;
        GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;

        varyingHandler->emitAttributes(dfTexEffect);

        const char* atlasDimensionsInvName;
        fAtlasDimensionsInvUniform = uniformHandler->addUniform(
                nullptr, kVertex_GrShaderFlag, SkSLType::kFloat2, "AtlasDimensionsInv",
                &atlasDimensionsInvName);

        fragBuilder->codeAppendf("half4 %s;\n", args.fOutputColor);
        varyingHandler->addPassThroughAttribute(dfTexEffect.fInColor.asShaderVar(),
                                                args.fOutputColor);

        gpArgs->fPositionVar = dfTexEffect.fInPosition.asShaderVar();
        WriteLocalCoord(vertBuilder,
                        uniformHandler,
                        *args.fShaderCaps,
                        gpArgs,
                        dfTexEffect.fInPosition.asShaderVar(),
                        dfTexEffect.fLocalMatrix,
                        &fLocalMatrixUniform);

        GrGLSLVarying uv, texIdx, st;
        append_index_uv_varyings(args,
                                 dfTexEffect.numTextureSamplers(),
                                 dfTexEffect.fInTextureCoords.name(),
                                 atlasDimensionsInvName,
                                 &uv,
                                 &texIdx,
                                 &st);

        GrGLSLVarying delta(SkSLType::kFloat);
        varyingHandler->addVarying("Delta", &delta);
        skia_rs_ganesh_effects_df_lcd_emit_vert_delta(
                dfTexEffect.fFlags, delta.vsOut(), atlasDimensionsInvName,
                append_to_vert, vertBuilder);

        skia_rs_ganesh_effects_df_lcd_emit_pre_lookup(
                dfTexEffect.fFlags,
                args.fShaderCaps->fAvoidDfDxForGradientsWhenPossible,
                uv.fsIn(),
                st.fsIn(),
                delta.fsIn(),
                append_to_fp_frag,
                fragBuilder);

        append_multitexture_lookup_lcd(
                args, dfTexEffect.numTextureSamplers(), texIdx, "uv", "offset", "distance");

        const char* distanceAdjustUniName = nullptr;
        fDistanceAdjustUni = uniformHandler->addUniform(
                nullptr, kFragment_GrShaderFlag, SkSLType::kHalf3, "DistanceAdjust",
                &distanceAdjustUniName);

        skia_rs_ganesh_effects_df_lcd_emit_post_lookup(
                dfTexEffect.fFlags,
                distanceAdjustUniName,
                args.fOutputCoverage,
                append_to_fp_frag,
                fragBuilder);
    }

    DistanceAdjust fDistanceAdjust = DistanceAdjust::Make(1.0f, 1.0f, 1.0f);
    SkISize fAtlasDimensions = {-1, -1};
    std::optional<SkMatrix> fLocalMatrix;
    UniformHandle fDistanceAdjustUni;
    UniformHandle fAtlasDimensionsInvUniform;
    UniformHandle fLocalMatrixUniform;
};

GrDistanceFieldLCDTextGeoProc::GrDistanceFieldLCDTextGeoProc(const GrShaderCaps& caps,
                                                             const GrSurfaceProxyView* views,
                                                             int numViews,
                                                             GrSamplerState params,
                                                             DistanceAdjust distanceAdjust,
                                                             uint32_t flags,
                                                             const SkMatrix& localMatrix)
        : INHERITED(kGrDistanceFieldLCDTextGeoProc_ClassID)
        , fLocalMatrix(localMatrix)
        , fDistanceAdjust(distanceAdjust)
        , fFlags(flags & kLCD_DistanceFieldEffectMask) {
    SkASSERT(numViews <= kMaxTextures);
    SkASSERT(!(flags & ~kLCD_DistanceFieldEffectMask) && (flags & kUseLCD_DistanceFieldEffectFlag));
    if (fFlags & kPerspective_DistanceFieldEffectFlag) {
        fInPosition = {"inPosition", kFloat3_GrVertexAttribType, SkSLType::kFloat3};
    } else {
        fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
    }
    fInColor = {"inColor", kUByte4_norm_GrVertexAttribType, SkSLType::kHalf4};
    fInTextureCoords = {"inTextureCoords", kUShort2_GrVertexAttribType,
                        caps.fIntegerSupport ? SkSLType::kUShort2 : SkSLType::kFloat2};
    this->setVertexAttributesWithImplicitOffsets(&fInPosition, 3);

    if (numViews) {
        fAtlasDimensions = views[0].proxy()->dimensions();
    }
    for (int i = 0; i < numViews; ++i) {
        const GrSurfaceProxy* proxy = views[i].proxy();
        SkASSERT(proxy);
        SkASSERT(proxy->dimensions() == fAtlasDimensions);
        fTextureSamplers[i].reset(params, proxy->backendFormat(), views[i].swizzle());
    }
    this->setTextureSamplerCnt(numViews);
}

void GrDistanceFieldLCDTextGeoProc::addNewViews(const GrSurfaceProxyView* views,
                                                int numViews,
                                                GrSamplerState params) {
    SkASSERT(numViews <= kMaxTextures);
    numViews = std::min(numViews, kMaxTextures);
    if (!fTextureSamplers[0].isInitialized()) {
        fAtlasDimensions = views[0].proxy()->dimensions();
    }
    for (int i = 0; i < numViews; ++i) {
        const GrSurfaceProxy* proxy = views[i].proxy();
        SkASSERT(proxy);
        SkASSERT(proxy->dimensions() == fAtlasDimensions);
        if (!fTextureSamplers[i].isInitialized()) {
            fTextureSamplers[i].reset(params, proxy->backendFormat(), views[i].swizzle());
        }
    }
    this->setTextureSamplerCnt(numViews);
}

void GrDistanceFieldLCDTextGeoProc::addToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    b->add32(skia_rs_ganesh_effects_df_lcd_key_word0(
            fFlags, ProgramImpl::ComputeMatrixKey(caps, fLocalMatrix)));
    b->add32(this->numTextureSamplers());
}

std::unique_ptr<GrGeometryProcessor::ProgramImpl> GrDistanceFieldLCDTextGeoProc::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(GrDistanceFieldLCDTextGeoProc)
#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* GrDistanceFieldLCDTextGeoProc::TestCreate(GrProcessorTestData* d) {
    auto [view, ct, at] = d->randomView();
    GrSamplerState::WrapMode wrapModes[2];
    GrTest::TestWrapModes(d->fRandom, wrapModes);
    GrSamplerState samplerState(wrapModes, d->fRandom->nextBool()
                                                   ? GrSamplerState::Filter::kLinear
                                                   : GrSamplerState::Filter::kNearest);
    DistanceAdjust wa = {0.0f, 0.1f, -0.1f};
    uint32_t flags = kUseLCD_DistanceFieldEffectFlag;
    flags |= d->fRandom->nextBool() ? kSimilarity_DistanceFieldEffectFlag : 0;
    if (flags & kSimilarity_DistanceFieldEffectFlag) {
        flags |= d->fRandom->nextBool() ? kScaleOnly_DistanceFieldEffectFlag : 0;
    }
    flags |= d->fRandom->nextBool() ? kBGR_DistanceFieldEffectFlag : 0;
    SkMatrix localMatrix = GrTest::TestMatrix(d->fRandom);
    return GrDistanceFieldLCDTextGeoProc::Make(
            d->allocator(), *d->caps()->shaderCaps(), &view, 1, samplerState, wa, flags,
            localMatrix);
}
#endif

#endif  // !defined(SK_DISABLE_SDF_TEXT)

// ============================================================================
// 4. GrShadowGeoProc
// ============================================================================

class GrRRectShadowGeoProc::Impl : public ProgramImpl {
public:
    void setData(const GrGLSLProgramDataManager&,
                 const GrShaderCaps&,
                 const GrGeometryProcessor&) override {}

private:
    void onEmitCode(EmitArgs& args, GrGPArgs* gpArgs) override {
        const GrRRectShadowGeoProc& rsgp = args.fGeomProc.cast<GrRRectShadowGeoProc>();
        GrGLSLVertexBuilder* vertBuilder = args.fVertBuilder;
        GrGLSLVaryingHandler* varyingHandler = args.fVaryingHandler;
        GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;

        varyingHandler->emitAttributes(rsgp);
        fragBuilder->codeAppend("half3 shadowParams;");
        varyingHandler->addPassThroughAttribute(rsgp.inShadowParams().asShaderVar(),
                                                "shadowParams");

        fragBuilder->codeAppendf("half4 %s;", args.fOutputColor);
        varyingHandler->addPassThroughAttribute(rsgp.inColor().asShaderVar(), args.fOutputColor);

        WriteOutputPosition(vertBuilder, gpArgs, rsgp.inPosition().name());

        SkString lookup;
        fragBuilder->appendTextureLookup(&lookup, args.fTexSamplers[0], "uv");
        skia_rs_ganesh_effects_shadow_emit_frag(
                lookup.c_str(), args.fOutputCoverage, append_to_fp_frag, fragBuilder);
    }
};

GrRRectShadowGeoProc::GrRRectShadowGeoProc(const GrSurfaceProxyView& lutView)
        : INHERITED(kGrRRectShadowGeoProc_ClassID) {
    fInPosition = {"inPosition", kFloat2_GrVertexAttribType, SkSLType::kFloat2};
    fInColor = {"inColor", kUByte4_norm_GrVertexAttribType, SkSLType::kHalf4};
    fInShadowParams = {"inShadowParams", kFloat3_GrVertexAttribType, SkSLType::kHalf3};
    this->setVertexAttributesWithImplicitOffsets(&fInPosition, 3);

    SkASSERT(lutView.proxy());
    fLUTTextureSampler.reset(GrSamplerState::Filter::kLinear, lutView.proxy()->backendFormat(),
                             lutView.swizzle());
    this->setTextureSamplerCnt(1);
}

std::unique_ptr<GrGeometryProcessor::ProgramImpl> GrRRectShadowGeoProc::makeProgramImpl(
        const GrShaderCaps&) const {
    return std::make_unique<Impl>();
}

GR_DEFINE_GEOMETRY_PROCESSOR_TEST(GrRRectShadowGeoProc)
#if defined(GPU_TEST_UTILS)
GrGeometryProcessor* GrRRectShadowGeoProc::TestCreate(GrProcessorTestData* d) {
    auto [view, ct, at] = d->randomAlphaOnlyView();
    return GrRRectShadowGeoProc::Make(d->allocator(), view);
}
#endif

// ============================================================================
// 5. GrDisableColorXP
// ============================================================================

class DisableColorXP : public GrXferProcessor {
public:
    DisableColorXP() : INHERITED(kDisableColorXP_ClassID) {}

private:
    const char* name() const override { return "Disable Color"; }
    bool onIsEqual(const GrXferProcessor&) const override { return true; }
    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override {}
    void onGetBlendInfo(skgpu::BlendInfo* blendInfo) const override {
        blendInfo->fWritesColor = false;
    }
    std::unique_ptr<ProgramImpl> makeProgramImpl() const override;

    using INHERITED = GrXferProcessor;
};

std::unique_ptr<GrXferProcessor::ProgramImpl> DisableColorXP::makeProgramImpl() const {
    class Impl : public ProgramImpl {
    private:
        void emitOutputsForBlendState(const EmitArgs& args) override {
            skia_rs_ganesh_effects_disable_color_emit(
                    args.fShaderCaps->fMustWriteToFragColor,
                    args.fOutputPrimary,
                    append_to_xp_frag,
                    args.fXPFragBuilder);
        }
        void emitWriteSwizzle(GrGLSLXPFragmentBuilder*,
                              const skgpu::Swizzle&,
                              const char*,
                              const char*) const override {}
    };
    return std::make_unique<Impl>();
}

sk_sp<const GrXferProcessor> GrDisableColorXPFactory::MakeXferProcessor() {
    return sk_make_sp<DisableColorXP>();
}

GR_DEFINE_XP_FACTORY_TEST(GrDisableColorXPFactory)
#if defined(GPU_TEST_UTILS)
const GrXPFactory* GrDisableColorXPFactory::TestGet(GrProcessorTestData*) {
    return GrDisableColorXPFactory::Get();
}
#endif

// ============================================================================
// 6. GrCoverageSetOpXP
// ============================================================================

class CoverageSetOpXP : public GrXferProcessor {
public:
    CoverageSetOpXP(SkRegion::Op regionOp, bool invertCoverage)
            : INHERITED(kCoverageSetOpXP_ClassID)
            , fRegionOp(regionOp)
            , fInvertCoverage(invertCoverage) {}

    const char* name() const override { return "Coverage Set Op"; }
    std::unique_ptr<ProgramImpl> makeProgramImpl() const override;

private:
    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override;
    void onGetBlendInfo(skgpu::BlendInfo* blendInfo) const override;
    bool onIsEqual(const GrXferProcessor& xpBase) const override {
        const CoverageSetOpXP& xp = xpBase.cast<CoverageSetOpXP>();
        return fRegionOp == xp.fRegionOp && fInvertCoverage == xp.fInvertCoverage;
    }

    SkRegion::Op fRegionOp;
    bool fInvertCoverage;
    using INHERITED = GrXferProcessor;
};

void CoverageSetOpXP::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->addBool(fInvertCoverage, "invert coverage");
}

std::unique_ptr<GrXferProcessor::ProgramImpl> CoverageSetOpXP::makeProgramImpl() const {
    class Impl : public ProgramImpl {
    private:
        void emitOutputsForBlendState(const EmitArgs& args) override {
            const CoverageSetOpXP& xp = args.fXP.cast<CoverageSetOpXP>();
            skia_rs_ganesh_effects_cov_set_op_emit(
                    xp.fInvertCoverage,
                    args.fOutputPrimary,
                    args.fInputCoverage,
                    append_to_xp_frag,
                    args.fXPFragBuilder);
        }
    };
    return std::make_unique<Impl>();
}

void CoverageSetOpXP::onGetBlendInfo(skgpu::BlendInfo* blendInfo) const {
    uint8_t src = 0, dst = 0;
    skia_rs_ganesh_effects_cov_set_op_blend_coeffs(static_cast<int32_t>(fRegionOp), &src, &dst);
    blendInfo->fSrcBlend = static_cast<skgpu::BlendCoeff>(src);
    blendInfo->fDstBlend = static_cast<skgpu::BlendCoeff>(dst);
    blendInfo->fBlendConstant = SK_PMColor4fTRANSPARENT;
}

constexpr GrCoverageSetOpXPFactory::GrCoverageSetOpXPFactory(SkRegion::Op regionOp,
                                                             bool invertCoverage)
        : fRegionOp(regionOp), fInvertCoverage(invertCoverage) {}

const GrXPFactory* GrCoverageSetOpXPFactory::Get(SkRegion::Op regionOp, bool invertCoverage) {
    switch (regionOp) {
        case SkRegion::kReplace_Op: {
            static constexpr GrCoverageSetOpXPFactory gI(SkRegion::kReplace_Op, true);
            static constexpr GrCoverageSetOpXPFactory gN(SkRegion::kReplace_Op, false);
            return invertCoverage ? &gI : &gN;
        }
        case SkRegion::kIntersect_Op: {
            static constexpr GrCoverageSetOpXPFactory gI(SkRegion::kIntersect_Op, true);
            static constexpr GrCoverageSetOpXPFactory gN(SkRegion::kIntersect_Op, false);
            return invertCoverage ? &gI : &gN;
        }
        case SkRegion::kUnion_Op: {
            static constexpr GrCoverageSetOpXPFactory gI(SkRegion::kUnion_Op, true);
            static constexpr GrCoverageSetOpXPFactory gN(SkRegion::kUnion_Op, false);
            return invertCoverage ? &gI : &gN;
        }
        case SkRegion::kXOR_Op: {
            static constexpr GrCoverageSetOpXPFactory gI(SkRegion::kXOR_Op, true);
            static constexpr GrCoverageSetOpXPFactory gN(SkRegion::kXOR_Op, false);
            return invertCoverage ? &gI : &gN;
        }
        case SkRegion::kDifference_Op: {
            static constexpr GrCoverageSetOpXPFactory gI(SkRegion::kDifference_Op, true);
            static constexpr GrCoverageSetOpXPFactory gN(SkRegion::kDifference_Op, false);
            return invertCoverage ? &gI : &gN;
        }
        case SkRegion::kReverseDifference_Op: {
            static constexpr GrCoverageSetOpXPFactory gI(SkRegion::kReverseDifference_Op, true);
            static constexpr GrCoverageSetOpXPFactory gN(SkRegion::kReverseDifference_Op, false);
            return invertCoverage ? &gI : &gN;
        }
    }
    SK_ABORT("Unknown region op.");
}

sk_sp<const GrXferProcessor> GrCoverageSetOpXPFactory::makeXferProcessor(
        const GrProcessorAnalysisColor&,
        GrProcessorAnalysisCoverage,
        const GrCaps&,
        GrClampType) const {
    return sk_sp<GrXferProcessor>(new CoverageSetOpXP(fRegionOp, fInvertCoverage));
}

GR_DEFINE_XP_FACTORY_TEST(GrCoverageSetOpXPFactory)
#if defined(GPU_TEST_UTILS)
const GrXPFactory* GrCoverageSetOpXPFactory::TestGet(GrProcessorTestData* d) {
    SkRegion::Op regionOp = SkRegion::Op(d->fRandom->nextULessThan(SkRegion::kLastOp + 1));
    bool invertCoverage = d->fRandom->nextBool();
    return GrCoverageSetOpXPFactory::Get(regionOp, invertCoverage);
}
#endif

// ============================================================================
// 7. GrCustomXfermode
// ============================================================================

bool GrCustomXfermode::IsSupportedMode(SkBlendMode mode) {
    return skia_rs_ganesh_effects_custom_xfer_is_supported(static_cast<int32_t>(mode));
}

static constexpr skgpu::BlendEquation hw_blend_equation(SkBlendMode mode) {
    constexpr int kEqOffset = ((int)skgpu::BlendEquation::kOverlay - (int)SkBlendMode::kOverlay);
    return static_cast<skgpu::BlendEquation>((int)mode + kEqOffset);
}

class CustomXP : public GrXferProcessor {
public:
    CustomXP(SkBlendMode mode, skgpu::BlendEquation hwBlendEquation)
            : INHERITED(kCustomXP_ClassID), fMode(mode), fHWBlendEquation(hwBlendEquation) {}

    CustomXP(SkBlendMode mode, GrProcessorAnalysisCoverage coverage)
            : INHERITED(kCustomXP_ClassID, /*willReadDstColor=*/true, coverage)
            , fMode(mode)
            , fHWBlendEquation(skgpu::BlendEquation::kIllegal) {}

    const char* name() const override { return "Custom Xfermode"; }
    std::unique_ptr<ProgramImpl> makeProgramImpl() const override;
    GrXferBarrierType xferBarrierType(const GrCaps&) const override;

private:
    bool hasHWBlendEquation() const { return skgpu::BlendEquation::kIllegal != fHWBlendEquation; }
    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override;
    void onGetBlendInfo(skgpu::BlendInfo*) const override;
    bool onIsEqual(const GrXferProcessor& xpBase) const override;

    const SkBlendMode fMode;
    const skgpu::BlendEquation fHWBlendEquation;
    using INHERITED = GrXferProcessor;
};

void CustomXP::onAddToKey(const GrShaderCaps& caps, skgpu::KeyBuilder* b) const {
    if (this->hasHWBlendEquation()) {
        SkASSERT(caps.fAdvBlendEqInteraction > 0);
        b->addBool(true, "has hardware blend equation");
        b->add32(caps.fAdvBlendEqInteraction);
    } else {
        b->addBool(false, "has hardware blend equation");
        b->add32(GrGLSLBlend::BlendKey(fMode));
    }
}

std::unique_ptr<GrXferProcessor::ProgramImpl> CustomXP::makeProgramImpl() const {
    SkASSERT(this->willReadDstColor() != this->hasHWBlendEquation());

    class Impl : public ProgramImpl {
    private:
        void emitOutputsForBlendState(const EmitArgs& args) override {
            const CustomXP& xp = args.fXP.cast<CustomXP>();
            SkASSERT(xp.hasHWBlendEquation());
            args.fXPFragBuilder->enableAdvancedBlendEquationIfNeeded(xp.fHWBlendEquation);
            skia_rs_ganesh_effects_custom_xfer_emit_hw(
                    args.fOutputPrimary,
                    args.fInputCoverage,
                    args.fInputColor,
                    append_to_xp_frag,
                    args.fXPFragBuilder);
        }

        void emitBlendCodeForDstRead(GrGLSLXPFragmentBuilder* fragBuilder,
                                     GrGLSLUniformHandler* uniformHandler,
                                     const char* srcColor,
                                     const char* srcCoverage,
                                     const char* dstColor,
                                     const char* outColor,
                                     const char* outColorSecondary,
                                     const GrXferProcessor& proc) override {
            const CustomXP& xp = proc.cast<CustomXP>();
            SkASSERT(!xp.hasHWBlendEquation());
            std::string blendExpr = GrGLSLBlend::BlendExpression(
                    &xp, uniformHandler, &fBlendUniform, srcColor, dstColor, xp.fMode);
            fragBuilder->codeAppendf("%s = %s;", outColor, blendExpr.c_str());
            DefaultCoverageModulation(
                    fragBuilder, srcCoverage, dstColor, outColor, outColorSecondary, xp);
        }

        void onSetData(const GrGLSLProgramDataManager& pdman,
                       const GrXferProcessor& proc) override {
            if (fBlendUniform.isValid()) {
                const CustomXP& xp = proc.cast<CustomXP>();
                GrGLSLBlend::SetBlendModeUniformData(pdman, fBlendUniform, xp.fMode);
            }
        }

        GrGLSLUniformHandler::UniformHandle fBlendUniform;
    };

    return std::make_unique<Impl>();
}

bool CustomXP::onIsEqual(const GrXferProcessor& other) const {
    const CustomXP& s = other.cast<CustomXP>();
    return fMode == s.fMode && fHWBlendEquation == s.fHWBlendEquation;
}

GrXferBarrierType CustomXP::xferBarrierType(const GrCaps& caps) const {
    return static_cast<GrXferBarrierType>(skia_rs_ganesh_effects_custom_xfer_barrier_type(
            this->hasHWBlendEquation(), caps.advancedCoherentBlendEquationSupport()));
}

void CustomXP::onGetBlendInfo(skgpu::BlendInfo* blendInfo) const {
    if (this->hasHWBlendEquation()) {
        blendInfo->fEquation = fHWBlendEquation;
    }
}

#if defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wnon-virtual-dtor"
#endif
#if defined(__clang__)
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wnon-virtual-dtor"
#endif
class CustomXPFactory : public GrXPFactory {
public:
    constexpr CustomXPFactory(SkBlendMode mode)
            : fMode(mode), fHWBlendEquation(hw_blend_equation(mode)) {}

private:
    sk_sp<const GrXferProcessor> makeXferProcessor(const GrProcessorAnalysisColor&,
                                                   GrProcessorAnalysisCoverage,
                                                   const GrCaps&,
                                                   GrClampType) const override;
    AnalysisProperties analysisProperties(const GrProcessorAnalysisColor&,
                                          const GrProcessorAnalysisCoverage&,
                                          const GrCaps&,
                                          GrClampType) const override;

    GR_DECLARE_XP_FACTORY_TEST

    SkBlendMode fMode;
    skgpu::BlendEquation fHWBlendEquation;
    using INHERITED = GrXPFactory;
};
#if defined(__GNUC__)
#pragma GCC diagnostic pop
#endif
#if defined(__clang__)
#pragma clang diagnostic pop
#endif

sk_sp<const GrXferProcessor> CustomXPFactory::makeXferProcessor(
        const GrProcessorAnalysisColor&,
        GrProcessorAnalysisCoverage coverage,
        const GrCaps& caps,
        GrClampType) const {
    SkASSERT(GrCustomXfermode::IsSupportedMode(fMode));
    if (skia_rs_ganesh_effects_custom_xfer_can_use_hw(
                caps.advancedBlendEquationSupport(),
                static_cast<int32_t>(coverage),
                caps.isAdvancedBlendEquationDisabled(fHWBlendEquation))) {
        return sk_sp<GrXferProcessor>(new CustomXP(fMode, fHWBlendEquation));
    }
    return sk_sp<GrXferProcessor>(new CustomXP(fMode, coverage));
}

GrXPFactory::AnalysisProperties CustomXPFactory::analysisProperties(
        const GrProcessorAnalysisColor&,
        const GrProcessorAnalysisCoverage& coverage,
        const GrCaps& caps,
        GrClampType) const {
    return static_cast<AnalysisProperties>(skia_rs_ganesh_effects_custom_xfer_analysis(
            static_cast<int32_t>(caps.blendEquationSupport()),
            static_cast<int32_t>(coverage),
            caps.isAdvancedBlendEquationDisabled(fHWBlendEquation)));
}

GR_DEFINE_XP_FACTORY_TEST(CustomXPFactory)
#if defined(GPU_TEST_UTILS)
const GrXPFactory* CustomXPFactory::TestGet(GrProcessorTestData* d) {
    int mode = d->fRandom->nextRangeU((int)SkBlendMode::kLastCoeffMode + 1,
                                      (int)SkBlendMode::kLastSeparableMode);
    return GrCustomXfermode::Get((SkBlendMode)mode);
}
#endif

const GrXPFactory* GrCustomXfermode::Get(SkBlendMode mode) {
    static constexpr CustomXPFactory gOverlay(SkBlendMode::kOverlay);
    static constexpr CustomXPFactory gDarken(SkBlendMode::kDarken);
    static constexpr CustomXPFactory gLighten(SkBlendMode::kLighten);
    static constexpr CustomXPFactory gColorDodge(SkBlendMode::kColorDodge);
    static constexpr CustomXPFactory gColorBurn(SkBlendMode::kColorBurn);
    static constexpr CustomXPFactory gHardLight(SkBlendMode::kHardLight);
    static constexpr CustomXPFactory gSoftLight(SkBlendMode::kSoftLight);
    static constexpr CustomXPFactory gDifference(SkBlendMode::kDifference);
    static constexpr CustomXPFactory gExclusion(SkBlendMode::kExclusion);
    static constexpr CustomXPFactory gMultiply(SkBlendMode::kMultiply);
    static constexpr CustomXPFactory gHue(SkBlendMode::kHue);
    static constexpr CustomXPFactory gSaturation(SkBlendMode::kSaturation);
    static constexpr CustomXPFactory gColor(SkBlendMode::kColor);
    static constexpr CustomXPFactory gLuminosity(SkBlendMode::kLuminosity);
    switch (mode) {
        case SkBlendMode::kOverlay: return &gOverlay;
        case SkBlendMode::kDarken: return &gDarken;
        case SkBlendMode::kLighten: return &gLighten;
        case SkBlendMode::kColorDodge: return &gColorDodge;
        case SkBlendMode::kColorBurn: return &gColorBurn;
        case SkBlendMode::kHardLight: return &gHardLight;
        case SkBlendMode::kSoftLight: return &gSoftLight;
        case SkBlendMode::kDifference: return &gDifference;
        case SkBlendMode::kExclusion: return &gExclusion;
        case SkBlendMode::kMultiply: return &gMultiply;
        case SkBlendMode::kHue: return &gHue;
        case SkBlendMode::kSaturation: return &gSaturation;
        case SkBlendMode::kColor: return &gColor;
        case SkBlendMode::kLuminosity: return &gLuminosity;
        default:
            SkASSERT(!GrCustomXfermode::IsSupportedMode(mode));
            return nullptr;
    }
}

// ============================================================================
// 8. GrPorterDuffXferProcessor
// ============================================================================

class PorterDuffXferProcessor : public GrXferProcessor {
public:
    PorterDuffXferProcessor(BlendFormula blendFormula, GrProcessorAnalysisCoverage coverage)
            : INHERITED(kPorterDuffXferProcessor_ClassID, /*willReadDstColor=*/false, coverage)
            , fBlendFormula(blendFormula) {}

    const char* name() const override { return "Porter Duff"; }
    std::unique_ptr<ProgramImpl> makeProgramImpl() const override;
    BlendFormula getBlendFormula() const { return fBlendFormula; }

private:
    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override;
    bool onHasSecondaryOutput() const override { return fBlendFormula.hasSecondaryOutput(); }
    void onGetBlendInfo(skgpu::BlendInfo* blendInfo) const override {
        blendInfo->fEquation = fBlendFormula.equation();
        blendInfo->fSrcBlend = fBlendFormula.srcCoeff();
        blendInfo->fDstBlend = fBlendFormula.dstCoeff();
        blendInfo->fWritesColor = fBlendFormula.modifiesDst();
    }
    bool onIsEqual(const GrXferProcessor& xpBase) const override {
        const PorterDuffXferProcessor& xp = xpBase.cast<PorterDuffXferProcessor>();
        return fBlendFormula == xp.fBlendFormula;
    }

    const BlendFormula fBlendFormula;
    using INHERITED = GrXferProcessor;
};

void PorterDuffXferProcessor::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    static_assert(BlendFormula::kLast_OutputType < 8);
    b->add32(skia_rs_ganesh_effects_porter_duff_key(
            static_cast<uint8_t>(fBlendFormula.primaryOutput()),
            static_cast<uint8_t>(fBlendFormula.secondaryOutput())));
}

std::unique_ptr<GrXferProcessor::ProgramImpl> PorterDuffXferProcessor::makeProgramImpl() const {
    class Impl : public ProgramImpl {
    private:
        void emitOutputsForBlendState(const EmitArgs& args) override {
            const PorterDuffXferProcessor& xp = args.fXP.cast<PorterDuffXferProcessor>();
            const BlendFormula& blendFormula = xp.fBlendFormula;
            if (blendFormula.hasSecondaryOutput()) {
                skia_rs_ganesh_effects_porter_duff_emit_output(
                        static_cast<uint8_t>(blendFormula.secondaryOutput()),
                        args.fOutputSecondary,
                        args.fInputColor,
                        args.fInputCoverage,
                        append_to_xp_frag,
                        args.fXPFragBuilder);
            }
            skia_rs_ganesh_effects_porter_duff_emit_output(
                    static_cast<uint8_t>(blendFormula.primaryOutput()),
                    args.fOutputPrimary,
                    args.fInputColor,
                    args.fInputCoverage,
                    append_to_xp_frag,
                    args.fXPFragBuilder);
        }
    };
    return std::make_unique<Impl>();
}

class ShaderPDXferProcessor : public GrXferProcessor {
public:
    ShaderPDXferProcessor(SkBlendMode xfermode, GrProcessorAnalysisCoverage coverage)
            : INHERITED(kShaderPDXferProcessor_ClassID, /*willReadDstColor=*/true, coverage)
            , fXfermode(xfermode) {}

    const char* name() const override { return "Porter Duff Shader"; }
    std::unique_ptr<ProgramImpl> makeProgramImpl() const override;

private:
    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override;
    bool onIsEqual(const GrXferProcessor& xpBase) const override {
        const ShaderPDXferProcessor& xp = xpBase.cast<ShaderPDXferProcessor>();
        return fXfermode == xp.fXfermode;
    }

    const SkBlendMode fXfermode;
    using INHERITED = GrXferProcessor;
};

void ShaderPDXferProcessor::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->add32(GrGLSLBlend::BlendKey(fXfermode));
}

std::unique_ptr<GrXferProcessor::ProgramImpl> ShaderPDXferProcessor::makeProgramImpl() const {
    class Impl : public ProgramImpl {
    private:
        void emitBlendCodeForDstRead(GrGLSLXPFragmentBuilder* fragBuilder,
                                     GrGLSLUniformHandler* uniformHandler,
                                     const char* srcColor,
                                     const char* srcCoverage,
                                     const char* dstColor,
                                     const char* outColor,
                                     const char* outColorSecondary,
                                     const GrXferProcessor& proc) override {
            const ShaderPDXferProcessor& xp = proc.cast<ShaderPDXferProcessor>();
            std::string blendExpr = GrGLSLBlend::BlendExpression(
                    &xp, uniformHandler, &fBlendUniform, srcColor, dstColor, xp.fXfermode);
            fragBuilder->codeAppendf("%s = %s;", outColor, blendExpr.c_str());
            DefaultCoverageModulation(
                    fragBuilder, srcCoverage, dstColor, outColor, outColorSecondary, xp);
        }

        void onSetData(const GrGLSLProgramDataManager& pdman,
                       const GrXferProcessor& proc) override {
            if (fBlendUniform.isValid()) {
                const ShaderPDXferProcessor& xp = proc.cast<ShaderPDXferProcessor>();
                GrGLSLBlend::SetBlendModeUniformData(pdman, fBlendUniform, xp.fXfermode);
            }
        }

        GrGLSLUniformHandler::UniformHandle fBlendUniform;
    };
    return std::make_unique<Impl>();
}

class PDLCDXferProcessor : public GrXferProcessor {
public:
    static sk_sp<const GrXferProcessor> Make(SkBlendMode mode,
                                             const GrProcessorAnalysisColor& inputColor);

    const char* name() const override { return "Porter Duff LCD"; }
    std::unique_ptr<ProgramImpl> makeProgramImpl() const override;

private:
    PDLCDXferProcessor(const SkPMColor4f& blendConstant, float alpha);

    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const override {}
    void onGetBlendInfo(skgpu::BlendInfo* blendInfo) const override {
        blendInfo->fSrcBlend = skgpu::BlendCoeff::kConstC;
        blendInfo->fDstBlend = skgpu::BlendCoeff::kISC;
        blendInfo->fBlendConstant = fBlendConstant;
    }
    bool onIsEqual(const GrXferProcessor& xpBase) const override {
        const PDLCDXferProcessor& xp = xpBase.cast<PDLCDXferProcessor>();
        return fBlendConstant == xp.fBlendConstant && fAlpha == xp.fAlpha;
    }

    SkPMColor4f fBlendConstant;
    float fAlpha;
    using INHERITED = GrXferProcessor;
};

PDLCDXferProcessor::PDLCDXferProcessor(const SkPMColor4f& blendConstant, float alpha)
        : INHERITED(kPDLCDXferProcessor_ClassID,
                    /*willReadDstColor=*/false,
                    GrProcessorAnalysisCoverage::kLCD)
        , fBlendConstant(blendConstant)
        , fAlpha(alpha) {}

sk_sp<const GrXferProcessor> PDLCDXferProcessor::Make(SkBlendMode mode,
                                                      const GrProcessorAnalysisColor& color) {
    if (SkBlendMode::kSrcOver != mode) {
        return nullptr;
    }
    SkPMColor4f blendConstantPM;
    if (!color.isConstant(&blendConstantPM)) {
        return nullptr;
    }
    float outBC[4];
    float alpha = 0.0f;
    skia_rs_ganesh_effects_pdlcd_params(blendConstantPM.vec(), outBC, &alpha);
    SkPMColor4f bc{outBC[0], outBC[1], outBC[2], outBC[3]};
    return sk_sp<GrXferProcessor>(new PDLCDXferProcessor(bc, alpha));
}

std::unique_ptr<GrXferProcessor::ProgramImpl> PDLCDXferProcessor::makeProgramImpl() const {
    class Impl : public ProgramImpl {
    private:
        void emitOutputsForBlendState(const EmitArgs& args) override {
            const char* alpha;
            fAlphaUniform = args.fUniformHandler->addUniform(
                    nullptr, kFragment_GrShaderFlag, SkSLType::kHalf, "alpha", &alpha);
            SkASSERT(args.fInputCoverage);
            skia_rs_ganesh_effects_pdlcd_emit(
                    args.fOutputPrimary, alpha, args.fInputCoverage,
                    append_to_xp_frag, args.fXPFragBuilder);
        }

        void onSetData(const GrGLSLProgramDataManager& pdm, const GrXferProcessor& xp) override {
            float alpha = xp.cast<PDLCDXferProcessor>().fAlpha;
            if (fLastAlpha != alpha) {
                pdm.set1f(fAlphaUniform, alpha);
                fLastAlpha = alpha;
            }
        }

        GrGLSLUniformHandler::UniformHandle fAlphaUniform;
        float fLastAlpha = SK_FloatNaN;
    };
    return std::make_unique<Impl>();
}

constexpr GrPorterDuffXPFactory::GrPorterDuffXPFactory(SkBlendMode xfermode)
        : fBlendMode(xfermode) {}

const GrXPFactory* GrPorterDuffXPFactory::Get(SkBlendMode blendMode) {
    SkASSERT((unsigned)blendMode <= (unsigned)SkBlendMode::kLastCoeffMode);
    static constexpr GrPorterDuffXPFactory gClear(SkBlendMode::kClear);
    static constexpr GrPorterDuffXPFactory gSrc(SkBlendMode::kSrc);
    static constexpr GrPorterDuffXPFactory gDst(SkBlendMode::kDst);
    static constexpr GrPorterDuffXPFactory gSrcOver(SkBlendMode::kSrcOver);
    static constexpr GrPorterDuffXPFactory gDstOver(SkBlendMode::kDstOver);
    static constexpr GrPorterDuffXPFactory gSrcIn(SkBlendMode::kSrcIn);
    static constexpr GrPorterDuffXPFactory gDstIn(SkBlendMode::kDstIn);
    static constexpr GrPorterDuffXPFactory gSrcOut(SkBlendMode::kSrcOut);
    static constexpr GrPorterDuffXPFactory gDstOut(SkBlendMode::kDstOut);
    static constexpr GrPorterDuffXPFactory gSrcATop(SkBlendMode::kSrcATop);
    static constexpr GrPorterDuffXPFactory gDstATop(SkBlendMode::kDstATop);
    static constexpr GrPorterDuffXPFactory gXor(SkBlendMode::kXor);
    static constexpr GrPorterDuffXPFactory gPlus(SkBlendMode::kPlus);
    static constexpr GrPorterDuffXPFactory gModulate(SkBlendMode::kModulate);
    static constexpr GrPorterDuffXPFactory gScreen(SkBlendMode::kScreen);
    switch (blendMode) {
        case SkBlendMode::kClear: return &gClear;
        case SkBlendMode::kSrc: return &gSrc;
        case SkBlendMode::kDst: return &gDst;
        case SkBlendMode::kSrcOver: return &gSrcOver;
        case SkBlendMode::kDstOver: return &gDstOver;
        case SkBlendMode::kSrcIn: return &gSrcIn;
        case SkBlendMode::kDstIn: return &gDstIn;
        case SkBlendMode::kSrcOut: return &gSrcOut;
        case SkBlendMode::kDstOut: return &gDstOut;
        case SkBlendMode::kSrcATop: return &gSrcATop;
        case SkBlendMode::kDstATop: return &gDstATop;
        case SkBlendMode::kXor: return &gXor;
        case SkBlendMode::kPlus: return &gPlus;
        case SkBlendMode::kModulate: return &gModulate;
        case SkBlendMode::kScreen: return &gScreen;
        default: SK_ABORT("Unexpected blend mode.");
    }
}

sk_sp<const GrXferProcessor> GrPorterDuffXPFactory::makeXferProcessor(
        const GrProcessorAnalysisColor& color,
        GrProcessorAnalysisCoverage coverage,
        const GrCaps& caps,
        GrClampType clampType) const {
    FfiPorterDuffDecision d{};
    skia_rs_ganesh_effects_porter_duff_select_xp(
            static_cast<int32_t>(fBlendMode),
            color.isOpaque(),
            color.isConstant(),
            static_cast<int32_t>(coverage),
            caps.shaderCaps()->fDualSourceBlendingSupport,
            caps.shaderCaps()->fDstReadInShaderSupport,
            caps.shouldCollapseSrcOverToSrcWhenAble(),
            static_cast<int32_t>(clampType),
            &d);
    switch (d.choice) {
        case 1: return PDLCDXferProcessor::Make(fBlendMode, color);
        case 2: return sk_sp<const GrXferProcessor>(new ShaderPDXferProcessor(fBlendMode, coverage));
        default:
            return sk_sp<const GrXferProcessor>(
                    new PorterDuffXferProcessor(formula_from_decision(d), coverage));
    }
}

GrXPFactory::AnalysisProperties GrPorterDuffXPFactory::analysisProperties(
        const GrProcessorAnalysisColor& color,
        const GrProcessorAnalysisCoverage& coverage,
        const GrCaps& caps,
        GrClampType clampType) const {
    return static_cast<AnalysisProperties>(skia_rs_ganesh_effects_porter_duff_analysis(
            static_cast<int32_t>(fBlendMode),
            color.isOpaque(),
            color.isConstant(),
            static_cast<int32_t>(coverage),
            caps.shaderCaps()->fDualSourceBlendingSupport,
            caps.shaderCaps()->fDstReadInShaderSupport,
            static_cast<int32_t>(clampType)));
}

GR_DEFINE_XP_FACTORY_TEST(GrPorterDuffXPFactory)
#if defined(GPU_TEST_UTILS)
const GrXPFactory* GrPorterDuffXPFactory::TestGet(GrProcessorTestData* d) {
    SkBlendMode mode = SkBlendMode(d->fRandom->nextULessThan((int)SkBlendMode::kLastCoeffMode));
    return GrPorterDuffXPFactory::Get(mode);
}
#endif

void GrPorterDuffXPFactory::TestGetXPOutputTypes(const GrXferProcessor* xp,
                                                 int* outPrimary,
                                                 int* outSecondary) {
    if (!!strcmp(xp->name(), "Porter Duff")) {
        *outPrimary = *outSecondary = -1;
        return;
    }
    BlendFormula blendFormula = static_cast<const PorterDuffXferProcessor*>(xp)->getBlendFormula();
    *outPrimary = blendFormula.primaryOutput();
    *outSecondary = blendFormula.secondaryOutput();
}

const GrXferProcessor& GrPorterDuffXPFactory::SimpleSrcOverXP() {
    static BlendFormula kSrcOverBlendFormula = skgpu::GetBlendFormula(
            /*isOpaque=*/false, /*hasCoverage=*/false, SkBlendMode::kSrcOver);
    static PorterDuffXferProcessor gSrcOverXP(kSrcOverBlendFormula,
                                              GrProcessorAnalysisCoverage::kSingleChannel);
    return gSrcOverXP;
}

sk_sp<const GrXferProcessor> GrPorterDuffXPFactory::MakeSrcOverXferProcessor(
        const GrProcessorAnalysisColor& color,
        GrProcessorAnalysisCoverage coverage,
        const GrCaps& caps) {
    FfiPorterDuffDecision d{};
    skia_rs_ganesh_effects_porter_duff_select_src_over(
            color.isOpaque(),
            color.isConstant(),
            static_cast<int32_t>(coverage),
            caps.shaderCaps()->fDualSourceBlendingSupport,
            caps.shaderCaps()->fDstReadInShaderSupport,
            caps.shouldCollapseSrcOverToSrcWhenAble(),
            &d);
    switch (d.choice) {
        case 0: return nullptr;
        case 1: return PDLCDXferProcessor::Make(SkBlendMode::kSrcOver, color);
        case 2:
            return sk_sp<GrXferProcessor>(
                    new ShaderPDXferProcessor(SkBlendMode::kSrcOver, coverage));
        default:
            return sk_sp<GrXferProcessor>(
                    new PorterDuffXferProcessor(formula_from_decision(d), coverage));
    }
}

sk_sp<const GrXferProcessor> GrPorterDuffXPFactory::MakeNoCoverageXP(SkBlendMode blendmode) {
    BlendFormula formula = skgpu::GetBlendFormula(false, false, blendmode);
    return sk_make_sp<PorterDuffXferProcessor>(formula, GrProcessorAnalysisCoverage::kNone);
}

GrXPFactory::AnalysisProperties GrPorterDuffXPFactory::SrcOverAnalysisProperties(
        const GrProcessorAnalysisColor& color,
        const GrProcessorAnalysisCoverage& coverage,
        const GrCaps& caps,
        GrClampType clampType) {
    return static_cast<AnalysisProperties>(skia_rs_ganesh_effects_porter_duff_analysis(
            static_cast<int32_t>(SkBlendMode::kSrcOver),
            color.isOpaque(),
            color.isConstant(),
            static_cast<int32_t>(coverage),
            caps.shaderCaps()->fDualSourceBlendingSupport,
            caps.shaderCaps()->fDstReadInShaderSupport,
            static_cast<int32_t>(clampType)));
}
