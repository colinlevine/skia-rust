/*
 * Thin C++ bridge replacing:
 *   - src/gpu/ganesh/effects/GrTextureEffect.cpp
 *   - src/gpu/ganesh/effects/GrBicubicEffect.cpp
 *   - src/gpu/ganesh/effects/GrYUVtoRGBEffect.cpp
 *   - src/gpu/ganesh/effects/GrMatrixEffect.cpp
 *   - src/gpu/ganesh/effects/GrColorTableEffect.cpp
 *   - src/gpu/ganesh/effects/GrBlendFragmentProcessor.cpp
 *   - src/gpu/ganesh/effects/GrModulateAtlasCoverageEffect.cpp
 *   - src/gpu/ganesh/effects/GrSkSLFP.cpp
 *
 * Delegates all sampling/tiling resolution, shader codegen, key packing,
 * uniform computation, and optimization flag logic to safe Rust
 * (`skia-rs-ganesh-effects`).
 */

#include "src/gpu/ganesh/effects/GrBicubicEffect.h"
#include "src/gpu/ganesh/effects/GrBlendFragmentProcessor.h"
#include "src/gpu/ganesh/effects/GrColorTableEffect.h"
#include "src/gpu/ganesh/effects/GrMatrixEffect.h"
#include "src/gpu/ganesh/effects/GrModulateAtlasCoverageEffect.h"
#include "src/gpu/ganesh/effects/GrSkSLFP.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/effects/GrYUVtoRGBEffect.h"

#include "include/core/SkAlphaType.h"
#include "include/core/SkBitmap.h"
#include "include/core/SkBlendMode.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkYUVAInfo.h"
#include "include/effects/SkOverdrawColorFilter.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkFloatingPoint.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkMath.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkSLSampleUsage.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkBlendModePriv.h"
#include "src/core/SkColorData.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkRandom.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkYUVAInfoLocation.h"
#include "src/gpu/Blend.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ganesh/GrColorInfo.h"
#include "src/gpu/ganesh/GrColorSpaceXform.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrFragmentProcessors.h"
#include "src/gpu/ganesh/GrProcessorUnitTest.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrSurfaceProxyView.h"
#include "src/gpu/ganesh/GrTestUtils.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrYUVATextureProxies.h"
#include "src/gpu/ganesh/SkGr.h"
#include "src/gpu/ganesh/glsl/GrGLSLBlend.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramDataManager.h"
#include "src/gpu/ganesh/glsl/GrGLSLUniformHandler.h"
#include "src/gpu/ganesh/image/GrMippedBitmap.h"
#include "src/sksl/SkSLString.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLPipelineStageCodeGenerator.h"
#include "src/sksl/codegen/SkSLRasterPipelineBuilder.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/sksl/ir/SkSLType.h"
#include "src/sksl/ir/SkSLVarDeclarations.h"
#include "src/sksl/ir/SkSLVariable.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>
#include <tuple>
#include <type_traits>
#include <utility>
#include <vector>

namespace {

using FfiStrCallback = void (*)(void* ctx, const char* data, size_t len);
using FfiInvokeCallback = void (*)(void* ctx,
                                   size_t index,
                                   const char* arg,
                                   FfiStrCallback out_cb,
                                   void* out_ctx);

struct FfiTextureSamplingInput {
    uint8_t texture_type;
    bool is_fully_lazy;
    int32_t backing_store_width;
    int32_t backing_store_height;
    bool mipmapped;
    uint8_t wrap_x;
    uint8_t wrap_y;
    uint8_t filter;
    uint8_t mipmap_mode;
    bool is_aniso;
    int32_t max_aniso;
    float subset[4];
    bool has_domain;
    float domain[4];
    float border[4];
    bool always_use_shader_tile_mode;
    bool clamp_to_border_support;
    bool npot_texture_tile_support;
    float linear_filter_inset[2];
    float inset_epsilon;
};

struct FfiTextureSamplingOutput {
    uint8_t hw_wrap_x;
    uint8_t hw_wrap_y;
    uint8_t hw_filter;
    uint8_t hw_mipmap_mode;
    bool hw_is_aniso;
    int32_t hw_max_aniso;
    uint16_t shader_modes[2];
    float shader_subset[4];
    float shader_clamp[4];
    float border[4];
    bool has_border_alpha;
};

struct FfiTextureUniformPlan {
    bool need_border;
    bool need_subset;
    bool need_clamp;
    bool need_idims;
};

struct FfiYuvaLocation {
    int32_t plane;
    uint8_t channel;
};

struct FfiYuvPlaneSetup {
    bool use_subset;
    bool make_linear_with_snap;
    float scale_x;
    float scale_y;
    float plane_subset[4];
    float plane_domain[4];
    bool has_domain;
    bool snap_x;
    bool snap_y;
};

static void append_to_frag_builder(void* ctx, const char* data, size_t len) {
    auto* fb = static_cast<GrGLSLFPFragmentBuilder*>(ctx);
    fb->codeAppend(std::string(data, len).c_str());
}

static void append_to_std_string(void* ctx, const char* data, size_t len) {
    auto* s = static_cast<std::string*>(ctx);
    s->append(data, len);
}

static void append_to_sk_string(void* ctx, const char* data, size_t len) {
    auto* s = static_cast<SkString*>(ctx);
    s->append(data, len);
}

extern "C" {
// TextureEffect
uint16_t skia_rs_ganesh_effects_texture_get_shader_mode(uint8_t wrap, uint8_t filter, uint8_t mm);
bool skia_rs_ganesh_effects_texture_mode_is_clamp_to_border(uint16_t mode);
bool skia_rs_ganesh_effects_texture_mode_requires_unorm(uint16_t mode);
void skia_rs_ganesh_effects_texture_resolve_sampling(const FfiTextureSamplingInput* inp,
                                                     FfiTextureSamplingOutput* out);
bool skia_rs_ganesh_effects_texture_matrix_should_normalize(uint8_t texture_type,
                                                            uint16_t mode0,
                                                            uint16_t mode1);
void skia_rs_ganesh_effects_texture_coord_adj_matrix(int32_t width,
                                                     int32_t height,
                                                     bool bottom_left_origin,
                                                     bool should_normalize,
                                                     float* out_m9);
void skia_rs_ganesh_effects_texture_transform_rect(const float* rect_in,
                                                   float width,
                                                   float height,
                                                   bool bottom_left_origin,
                                                   bool normalize,
                                                   float* rect_out);
void skia_rs_ganesh_effects_texture_uniform_plan(uint16_t mode0,
                                                 uint16_t mode1,
                                                 uint8_t texture_type,
                                                 FfiTextureUniformPlan* out);
void skia_rs_ganesh_effects_texture_emit_code(uint16_t mode0,
                                              uint16_t mode1,
                                              const char* sample_coord,
                                              const char* border_name,
                                              const char* subset_name,
                                              const char* clamp_name,
                                              const char* idims_name,
                                              FfiInvokeCallback read_cb,
                                              void* read_ctx,
                                              FfiStrCallback out_cb,
                                              void* out_ctx);

// BicubicEffect
uint32_t skia_rs_ganesh_effects_bicubic_pack_key(uint8_t direction, uint8_t clamp);
uint8_t skia_rs_ganesh_effects_bicubic_clamp_for_alpha(int32_t alpha_type);
void skia_rs_ganesh_effects_bicubic_expand_domain(const float* domain_in, float* domain_out);
void skia_rs_ganesh_effects_bicubic_resampler_matrix(float b, float c, float* out_m16);
void skia_rs_ganesh_effects_bicubic_emit_code(uint8_t direction,
                                              uint8_t clamp,
                                              const char* sample_coord,
                                              const char* coeffs_uni,
                                              FfiInvokeCallback invoke_cb,
                                              void* invoke_ctx,
                                              FfiStrCallback out_cb,
                                              void* out_ctx);

// YUVtoRGBEffect
void skia_rs_ganesh_effects_yuv_border_colors(int32_t yuv_cs,
                                              const FfiYuvaLocation* locations,
                                              float* out_borders_16);
void skia_rs_ganesh_effects_yuv_plane_setup(int32_t image_w,
                                            int32_t image_h,
                                            int32_t view_w,
                                            int32_t view_h,
                                            int32_t ssx,
                                            int32_t ssy,
                                            uint8_t wrap_x,
                                            uint8_t wrap_y,
                                            uint8_t filter,
                                            bool packed_yuyv,
                                            const float* subset_ptr,
                                            const float* domain_ptr,
                                            FfiYuvPlaneSetup* out);
uint32_t skia_rs_ganesh_effects_yuv_pack_key(const FfiYuvaLocation* locations,
                                             int32_t yuv_cs,
                                             bool snap0,
                                             bool snap1,
                                             bool packed_yuyv,
                                             uint8_t wrap0,
                                             uint8_t wrap1);
void skia_rs_ganesh_effects_yuv_color_space_uniforms(int32_t yuv_cs,
                                                     float* out_mtx9,
                                                     float* out_trans3);
void skia_rs_ganesh_effects_yuv_extract_packed_matrix(const float* sk_m9, float* out_m9);
void skia_rs_ganesh_effects_yuv_dump_info(const FfiYuvaLocation* locations,
                                          int32_t yuv_cs,
                                          bool snap0,
                                          bool snap1,
                                          FfiStrCallback out_cb,
                                          void* out_ctx);
void skia_rs_ganesh_effects_yuv_emit_code(size_t num_planes,
                                          const FfiYuvaLocation* locations,
                                          int32_t yuv_cs,
                                          bool snap0,
                                          bool snap1,
                                          bool packed_yuyv,
                                          uint8_t wrap0,
                                          uint8_t wrap1,
                                          const char* sample_coord,
                                          const char* packed_subset_name,
                                          const char* packed_plane_matrix_name,
                                          const char* cs_matrix_name,
                                          const char* cs_translate_name,
                                          FfiInvokeCallback invoke_cb,
                                          void* invoke_ctx,
                                          FfiStrCallback out_cb,
                                          void* out_ctx);

// Simple effects
bool skia_rs_ganesh_effects_matrix_can_collapse(bool child_has_perspective,
                                                bool outer_has_perspective);
void skia_rs_ganesh_effects_matrix_compute_uniform(const float* coord_adj9,
                                                   const float* mtx9,
                                                   float* out9);
uint32_t skia_rs_ganesh_effects_atlas_cov_key(uint32_t flags);
void skia_rs_ganesh_effects_atlas_cov_invert_uniform(uint32_t flags, float* out2);
void skia_rs_ganesh_effects_atlas_cov_emit_code(uint32_t flags,
                                                const char* input_color,
                                                const char* atlas_coverage,
                                                const char* bounds_name,
                                                const char* coverage_invert_name,
                                                FfiStrCallback out_cb,
                                                void* out_ctx);
void skia_rs_ganesh_effects_color_table_emit_code(const char* input_color,
                                                  const char* a_sample,
                                                  const char* r_sample,
                                                  const char* g_sample,
                                                  const char* b_sample,
                                                  FfiStrCallback out_cb,
                                                  void* out_ctx);
bool skia_rs_ganesh_effects_blend_effective_share_logic(int32_t mode, bool share_blend_logic);
uint32_t skia_rs_ganesh_effects_blend_opt_flags(bool has_src,
                                                uint32_t src_opt_flags,
                                                bool src_const_out,
                                                bool has_dst,
                                                uint32_t dst_opt_flags,
                                                bool dst_const_out,
                                                int32_t mode);
void skia_rs_ganesh_effects_blend_emit_builtin_code(int32_t mode,
                                                    const char* src_color,
                                                    const char* dst_color,
                                                    FfiStrCallback out_cb,
                                                    void* out_ctx);
uint32_t skia_rs_ganesh_effects_sksl_fp_opt_flags(uint32_t opt_flags, bool supports_const_output);
void skia_rs_ganesh_effects_sksl_fp_format_specialized(const char* gpu_type_str,
                                                       bool is_float,
                                                       size_t slots,
                                                       const uint8_t* raw_bytes,
                                                       size_t raw_len,
                                                       FfiStrCallback out_cb,
                                                       void* out_ctx);
}  // extern "C"

}  // namespace

// ============================================================================
// 1. GrTextureEffect
// ============================================================================

using Wrap = GrSamplerState::WrapMode;
using Filter = GrSamplerState::Filter;
using MipmapMode = GrSamplerState::MipmapMode;

struct GrTextureEffect::Sampling {
    GrSamplerState fHWSampler;
    ShaderMode fShaderModes[2] = {ShaderMode::kNone, ShaderMode::kNone};
    SkRect fShaderSubset = {0, 0, 0, 0};
    SkRect fShaderClamp = {0, 0, 0, 0};
    std::array<float, 4> fBorder = {};
    bool fHasBorderAlpha = false;
    Sampling(Filter filter, MipmapMode mm) : fHWSampler(filter, mm) {}
    Sampling(const GrSurfaceProxy& proxy,
             GrSamplerState wrap,
             const SkRect&,
             const SkRect*,
             SkSpan<const float, 4> border,
             bool alwaysUseShaderTileMode,
             const GrCaps&,
             SkVector linearFilterInset = {0.5f, 0.5f});
    inline bool hasBorderAlpha() const { return fHasBorderAlpha; }
};

GrTextureEffect::Sampling::Sampling(const GrSurfaceProxy& proxy,
                                    GrSamplerState sampler,
                                    const SkRect& subset,
                                    const SkRect* domain,
                                    SkSpan<const float, 4> border,
                                    bool alwaysUseShaderTileMode,
                                    const GrCaps& caps,
                                    SkVector linearFilterInset) {
    SkASSERT(!sampler.isAniso() || caps.anisoSupport());
    const auto* texProxy = proxy.asTextureProxy();
    SkISize bsDims = proxy.isFullyLazy() ? SkISize{-1, -1} : proxy.backingStoreDimensions();

    FfiTextureSamplingInput inp{};
    inp.texture_type = static_cast<uint8_t>(texProxy->textureType());
    inp.is_fully_lazy = proxy.isFullyLazy();
    inp.backing_store_width = bsDims.width();
    inp.backing_store_height = bsDims.height();
    inp.mipmapped = texProxy->mipmapped() == skgpu::Mipmapped::kYes;
    inp.wrap_x = static_cast<uint8_t>(sampler.wrapModeX());
    inp.wrap_y = static_cast<uint8_t>(sampler.wrapModeY());
    inp.filter = static_cast<uint8_t>(sampler.filter());
    inp.mipmap_mode = static_cast<uint8_t>(sampler.mipmapMode());
    inp.is_aniso = sampler.isAniso();
    inp.max_aniso = sampler.maxAniso();
    inp.subset[0] = subset.fLeft;
    inp.subset[1] = subset.fTop;
    inp.subset[2] = subset.fRight;
    inp.subset[3] = subset.fBottom;
    inp.has_domain = domain != nullptr;
    if (domain) {
        inp.domain[0] = domain->fLeft;
        inp.domain[1] = domain->fTop;
        inp.domain[2] = domain->fRight;
        inp.domain[3] = domain->fBottom;
    }
    std::copy(border.begin(), border.end(), inp.border);
    inp.always_use_shader_tile_mode = alwaysUseShaderTileMode;
    inp.clamp_to_border_support = caps.clampToBorderSupport();
    inp.npot_texture_tile_support = caps.npotTextureTileSupport();
    inp.linear_filter_inset[0] = linearFilterInset.fX;
    inp.linear_filter_inset[1] = linearFilterInset.fY;
    inp.inset_epsilon = kInsetEpsilon;

    FfiTextureSamplingOutput out{};
    skia_rs_ganesh_effects_texture_resolve_sampling(&inp, &out);

    Wrap wx = static_cast<Wrap>(out.hw_wrap_x);
    Wrap wy = static_cast<Wrap>(out.hw_wrap_y);
    Filter flt = static_cast<Filter>(out.hw_filter);
    MipmapMode mm = static_cast<MipmapMode>(out.hw_mipmap_mode);
    fHWSampler = out.hw_is_aniso
                         ? GrSamplerState::Aniso(wx, wy, out.hw_max_aniso, texProxy->mipmapped())
                         : GrSamplerState{wx, wy, flt, mm};
    fShaderModes[0] = static_cast<ShaderMode>(out.shader_modes[0]);
    fShaderModes[1] = static_cast<ShaderMode>(out.shader_modes[1]);
    fShaderSubset = {out.shader_subset[0], out.shader_subset[1],
                     out.shader_subset[2], out.shader_subset[3]};
    fShaderClamp = {out.shader_clamp[0], out.shader_clamp[1],
                    out.shader_clamp[2], out.shader_clamp[3]};
    std::copy_n(out.border, 4, fBorder.begin());
    fHasBorderAlpha = out.has_border_alpha;
}

std::unique_ptr<GrFragmentProcessor> GrTextureEffect::Make(GrSurfaceProxyView view,
                                                           SkAlphaType alphaType,
                                                           const SkMatrix& matrix,
                                                           Filter filter,
                                                           MipmapMode mm) {
    Sampling sampling(filter, mm);
    std::unique_ptr<GrFragmentProcessor> te(
            new GrTextureEffect(std::move(view), alphaType, sampling));
    return GrMatrixEffect::Make(matrix, std::move(te));
}

std::unique_ptr<GrFragmentProcessor> GrTextureEffect::Make(GrSurfaceProxyView view,
                                                           SkAlphaType alphaType,
                                                           const SkMatrix& matrix,
                                                           GrSamplerState sampler,
                                                           const GrCaps& caps,
                                                           SkSpan<const float, 4> border) {
    Sampling sampling(*view.proxy(),
                      sampler,
                      SkRect::Make(view.proxy()->dimensions()),
                      nullptr,
                      border,
                      false,
                      caps);
    std::unique_ptr<GrFragmentProcessor> te(
            new GrTextureEffect(std::move(view), alphaType, sampling));
    return GrMatrixEffect::Make(matrix, std::move(te));
}

std::unique_ptr<GrFragmentProcessor> GrTextureEffect::MakeSubset(GrSurfaceProxyView view,
                                                                 SkAlphaType alphaType,
                                                                 const SkMatrix& matrix,
                                                                 GrSamplerState sampler,
                                                                 const SkRect& subset,
                                                                 const GrCaps& caps,
                                                                 SkSpan<const float, 4> border,
                                                                 bool alwaysUseShaderTileMode) {
    Sampling sampling(*view.proxy(),
                      sampler,
                      subset,
                      nullptr,
                      border,
                      alwaysUseShaderTileMode,
                      caps);
    std::unique_ptr<GrFragmentProcessor> te(
            new GrTextureEffect(std::move(view), alphaType, sampling));
    return GrMatrixEffect::Make(matrix, std::move(te));
}

std::unique_ptr<GrFragmentProcessor> GrTextureEffect::MakeSubset(GrSurfaceProxyView view,
                                                                 SkAlphaType alphaType,
                                                                 const SkMatrix& matrix,
                                                                 GrSamplerState sampler,
                                                                 const SkRect& subset,
                                                                 const SkRect& domain,
                                                                 const GrCaps& caps,
                                                                 SkSpan<const float, 4> border) {
    Sampling sampling(*view.proxy(), sampler, subset, &domain, border, false, caps);
    std::unique_ptr<GrFragmentProcessor> te(
            new GrTextureEffect(std::move(view), alphaType, sampling));
    return GrMatrixEffect::Make(matrix, std::move(te));
}

std::unique_ptr<GrFragmentProcessor> GrTextureEffect::MakeCustomLinearFilterInset(
        GrSurfaceProxyView view,
        SkAlphaType alphaType,
        const SkMatrix& matrix,
        Wrap wx,
        Wrap wy,
        const SkRect& subset,
        const SkRect* domain,
        SkVector inset,
        const GrCaps& caps,
        SkSpan<const float, 4> border) {
    GrSamplerState sampler(wx, wy, Filter::kLinear);
    Sampling sampling(*view.proxy(), sampler, subset, domain, border, false, caps, inset);
    std::unique_ptr<GrFragmentProcessor> te(
            new GrTextureEffect(std::move(view), alphaType, sampling));
    return GrMatrixEffect::Make(matrix, std::move(te));
}

SkMatrix GrTextureEffect::coordAdjustmentMatrix() const {
    GrTexture* texture = this->texture();
    SkISize d = texture->dimensions();
    float m9[9];
    skia_rs_ganesh_effects_texture_coord_adj_matrix(
            d.width(),
            d.height(),
            fView.origin() == kBottomLeft_GrSurfaceOrigin,
            this->matrixEffectShouldNormalize(),
            m9);
    SkMatrix m;
    m.set9(m9);
    return m;
}

GrTextureEffect::ShaderMode GrTextureEffect::GetShaderMode(Wrap wrap,
                                                           Filter filter,
                                                           MipmapMode mm) {
    return static_cast<ShaderMode>(skia_rs_ganesh_effects_texture_get_shader_mode(
            static_cast<uint8_t>(wrap), static_cast<uint8_t>(filter), static_cast<uint8_t>(mm)));
}

inline bool GrTextureEffect::ShaderModeIsClampToBorder(ShaderMode m) {
    return skia_rs_ganesh_effects_texture_mode_is_clamp_to_border(static_cast<uint16_t>(m));
}

bool GrTextureEffect::ShaderModeRequiresUnormCoord(ShaderMode m) {
    return skia_rs_ganesh_effects_texture_mode_requires_unorm(static_cast<uint16_t>(m));
}

void GrTextureEffect::Impl::emitCode(EmitArgs& args) {
    auto& te = args.fFp.cast<GrTextureEffect>();
    auto* fb = args.fFragBuilder;

    if (te.fShaderModes[0] == ShaderMode::kNone && te.fShaderModes[1] == ShaderMode::kNone) {
        fb->codeAppendf("return ");
        fb->appendTextureLookup(fSamplerHandle, args.fSampleCoord);
        fb->codeAppendf(";");
        return;
    }

    FfiTextureUniformPlan plan{};
    skia_rs_ganesh_effects_texture_uniform_plan(
            static_cast<uint16_t>(te.fShaderModes[0]),
            static_cast<uint16_t>(te.fShaderModes[1]),
            static_cast<uint8_t>(te.fView.asTextureProxy()->textureType()),
            &plan);

    const char* borderName = nullptr;
    if (plan.need_border) {
        fBorderUni = args.fUniformHandler->addUniform(
                &te, kFragment_GrShaderFlag, SkSLType::kHalf4, "border", &borderName);
    }
    const char* subsetName = nullptr;
    if (plan.need_subset) {
        fSubsetUni = args.fUniformHandler->addUniform(
                &te, kFragment_GrShaderFlag, SkSLType::kFloat4, "subset", &subsetName);
    }
    const char* clampName = nullptr;
    if (plan.need_clamp) {
        fClampUni = args.fUniformHandler->addUniform(
                &te, kFragment_GrShaderFlag, SkSLType::kFloat4, "clamp", &clampName);
    }
    const char* idimsName = nullptr;
    if (plan.need_idims) {
        fIDimsUni = args.fUniformHandler->addUniform(
                &te, kFragment_GrShaderFlag, SkSLType::kFloat2, "idims", &idimsName);
    }

    struct ReadCtx {
        GrGLSLFPFragmentBuilder* fb;
        GrGLSLShaderBuilder::SamplerHandle handle;
    };
    ReadCtx rctx{fb, fSamplerHandle};
    auto readCb = [](void* ctx, size_t, const char* coord, FfiStrCallback out_cb, void* out_ctx) {
        auto* rc = static_cast<ReadCtx*>(ctx);
        SkString res;
        rc->fb->appendTextureLookup(&res, rc->handle, coord);
        out_cb(out_ctx, res.c_str(), res.size());
    };

    skia_rs_ganesh_effects_texture_emit_code(
            static_cast<uint16_t>(te.fShaderModes[0]),
            static_cast<uint16_t>(te.fShaderModes[1]),
            args.fSampleCoord,
            borderName,
            subsetName,
            clampName,
            idimsName,
            readCb,
            &rctx,
            append_to_frag_builder,
            fb);
}

void GrTextureEffect::Impl::onSetData(const GrGLSLProgramDataManager& pdm,
                                      const GrFragmentProcessor& fp) {
    const auto& te = fp.cast<GrTextureEffect>();
    const float w = te.texture()->width();
    const float h = te.texture()->height();
    const auto& s = te.fSubset;
    const auto& c = te.fClamp;
    auto type = te.texture()->textureType();

    if (fIDimsUni.isValid()) {
        float idims[2] = {1.f / w, 1.f / h};
        pdm.set2fv(fIDimsUni, 1, idims);
        SkASSERT(type != GrTextureType::kRectangle);
    }

    bool bottomLeft = te.view().origin() == kBottomLeft_GrSurfaceOrigin;
    bool normalize = !fIDimsUni.isValid() && type != GrTextureType::kRectangle;

    if (fSubsetUni.isValid()) {
        float inRect[4] = {s.fLeft, s.fTop, s.fRight, s.fBottom};
        float outRect[4];
        skia_rs_ganesh_effects_texture_transform_rect(inRect, w, h, bottomLeft, normalize, outRect);
        pdm.set4fv(fSubsetUni, 1, outRect);
    }
    if (fClampUni.isValid()) {
        float inRect[4] = {c.fLeft, c.fTop, c.fRight, c.fBottom};
        float outRect[4];
        skia_rs_ganesh_effects_texture_transform_rect(inRect, w, h, bottomLeft, normalize, outRect);
        pdm.set4fv(fClampUni, 1, outRect);
    }
    if (fBorderUni.isValid()) {
        pdm.set4fv(fBorderUni, 1, te.fBorder);
    }
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> GrTextureEffect::onMakeProgramImpl() const {
    return std::make_unique<Impl>();
}

void GrTextureEffect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->addBits(8, static_cast<uint32_t>(fShaderModes[0]), "shaderMode0");
    b->addBits(8, static_cast<uint32_t>(fShaderModes[1]), "shaderMode1");
}

bool GrTextureEffect::onIsEqual(const GrFragmentProcessor& other) const {
    auto& that = other.cast<GrTextureEffect>();
    if (fView != that.fView) return false;
    if (fSamplerState != that.fSamplerState) return false;
    if (fShaderModes[0] != that.fShaderModes[0] || fShaderModes[1] != that.fShaderModes[1]) {
        return false;
    }
    if (fSubset != that.fSubset) return false;
    if (this->hasClampToBorderShaderMode() && !std::equal(fBorder, fBorder + 4, that.fBorder)) {
        return false;
    }
    return true;
}

bool GrTextureEffect::matrixEffectShouldNormalize() const {
    return skia_rs_ganesh_effects_texture_matrix_should_normalize(
            static_cast<uint8_t>(fView.asTextureProxy()->textureType()),
            static_cast<uint16_t>(fShaderModes[0]),
            static_cast<uint16_t>(fShaderModes[1]));
}

GrTextureEffect::GrTextureEffect(GrSurfaceProxyView view,
                                 SkAlphaType alphaType,
                                 const Sampling& sampling)
        : GrFragmentProcessor(kGrTextureEffect_ClassID,
                              ModulateForSamplerOptFlags(alphaType, sampling.hasBorderAlpha()))
        , fView(std::move(view))
        , fSamplerState(sampling.fHWSampler)
        , fSubset(sampling.fShaderSubset)
        , fClamp(sampling.fShaderClamp)
        , fShaderModes{sampling.fShaderModes[0], sampling.fShaderModes[1]} {
    SkASSERT(fShaderModes[0] != ShaderMode::kNone || (fSubset.fLeft == 0 && fSubset.fRight == 0));
    SkASSERT(fShaderModes[1] != ShaderMode::kNone || (fSubset.fTop == 0 && fSubset.fBottom == 0));
    this->setUsesSampleCoordsDirectly();
    std::copy(sampling.fBorder.begin(), sampling.fBorder.end(), std::begin(fBorder));
}

GrTextureEffect::GrTextureEffect(const GrTextureEffect& src)
        : INHERITED(kGrTextureEffect_ClassID, src.optimizationFlags())
        , fView(src.fView)
        , fSamplerState(src.fSamplerState)
        , fSubset(src.fSubset)
        , fClamp(src.fClamp)
        , fShaderModes{src.fShaderModes[0], src.fShaderModes[1]} {
    std::copy_n(src.fBorder, 4, fBorder);
    this->setUsesSampleCoordsDirectly();
}

std::unique_ptr<GrFragmentProcessor> GrTextureEffect::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(new GrTextureEffect(*this));
}

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(GrTextureEffect)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> GrTextureEffect::TestCreate(GrProcessorTestData* testData) {
    auto [view, ct, at] = testData->randomView();
    Wrap wrapModes[2];
    GrTest::TestWrapModes(testData->fRandom, wrapModes);
    Filter filter = testData->fRandom->nextBool() ? Filter::kLinear : Filter::kNearest;
    MipmapMode mm = MipmapMode::kNone;
    if (view.asTextureProxy()->mipmapped() == skgpu::Mipmapped::kYes) {
        mm = testData->fRandom->nextBool() ? MipmapMode::kLinear : MipmapMode::kNone;
    }
    GrSamplerState params(wrapModes, filter, mm);
    const SkMatrix& matrix = GrTest::TestMatrix(testData->fRandom);
    return GrTextureEffect::Make(std::move(view), at, matrix, params, *testData->caps());
}
#endif

// ============================================================================
// 2. GrBicubicEffect
// ============================================================================

class GrBicubicEffect::Impl : public ProgramImpl {
public:
    void emitCode(EmitArgs&) override;

private:
    void onSetData(const GrGLSLProgramDataManager&, const GrFragmentProcessor&) override;

    SkCubicResampler fKernel = {-1, -1};
    UniformHandle fCoefficientUni;
};

void GrBicubicEffect::Impl::emitCode(EmitArgs& args) {
    const GrBicubicEffect& bicubicEffect = args.fFp.cast<GrBicubicEffect>();
    const char* coeffs;
    fCoefficientUni = args.fUniformHandler->addUniform(
            &args.fFp, kFragment_GrShaderFlag, SkSLType::kHalf4x4, "coefficients", &coeffs);

    struct InvokeCtx {
        Impl* self;
        EmitArgs* args;
    };
    InvokeCtx ictx{this, &args};
    auto invokeCb = [](void* ctx, size_t, const char* coord, FfiStrCallback out_cb, void* out_ctx) {
        auto* ic = static_cast<InvokeCtx*>(ctx);
        SkString childStr = ic->self->invokeChild(0, *ic->args, coord);
        out_cb(out_ctx, childStr.c_str(), childStr.size());
    };

    skia_rs_ganesh_effects_bicubic_emit_code(
            static_cast<uint8_t>(bicubicEffect.fDirection),
            static_cast<uint8_t>(bicubicEffect.fClamp),
            args.fSampleCoord,
            coeffs,
            invokeCb,
            &ictx,
            append_to_frag_builder,
            args.fFragBuilder);
}

void GrBicubicEffect::Impl::onSetData(const GrGLSLProgramDataManager& pdm,
                                      const GrFragmentProcessor& fp) {
    auto& bicubicEffect = fp.cast<GrBicubicEffect>();
    if (fKernel.B != bicubicEffect.fKernel.B || fKernel.C != bicubicEffect.fKernel.C) {
        fKernel = bicubicEffect.fKernel;
        float m16[16];
        skia_rs_ganesh_effects_bicubic_resampler_matrix(fKernel.B, fKernel.C, m16);
        pdm.setSkM44(fCoefficientUni, SkM44::ColMajor(m16));
    }
}

std::unique_ptr<GrFragmentProcessor> GrBicubicEffect::Make(GrSurfaceProxyView view,
                                                           SkAlphaType alphaType,
                                                           const SkMatrix& matrix,
                                                           SkCubicResampler kernel,
                                                           Direction direction) {
    auto fp = GrTextureEffect::Make(std::move(view), alphaType, SkMatrix::I());
    auto clamp = static_cast<Clamp>(
            skia_rs_ganesh_effects_bicubic_clamp_for_alpha(static_cast<int32_t>(alphaType)));
    return GrMatrixEffect::Make(
            matrix,
            std::unique_ptr<GrFragmentProcessor>(
                    new GrBicubicEffect(std::move(fp), kernel, direction, clamp)));
}

std::unique_ptr<GrFragmentProcessor> GrBicubicEffect::Make(GrSurfaceProxyView view,
                                                           SkAlphaType alphaType,
                                                           const SkMatrix& matrix,
                                                           const GrSamplerState::WrapMode wrapX,
                                                           const GrSamplerState::WrapMode wrapY,
                                                           SkCubicResampler kernel,
                                                           Direction direction,
                                                           const GrCaps& caps) {
    GrSamplerState sampler(wrapX, wrapY, GrSamplerState::Filter::kNearest);
    auto fp = GrTextureEffect::Make(std::move(view), alphaType, SkMatrix::I(), sampler, caps);
    auto clamp = static_cast<Clamp>(
            skia_rs_ganesh_effects_bicubic_clamp_for_alpha(static_cast<int32_t>(alphaType)));
    return GrMatrixEffect::Make(
            matrix,
            std::unique_ptr<GrFragmentProcessor>(
                    new GrBicubicEffect(std::move(fp), kernel, direction, clamp)));
}

std::unique_ptr<GrFragmentProcessor> GrBicubicEffect::MakeSubset(
        GrSurfaceProxyView view,
        SkAlphaType alphaType,
        const SkMatrix& matrix,
        const GrSamplerState::WrapMode wrapX,
        const GrSamplerState::WrapMode wrapY,
        const SkRect& subset,
        SkCubicResampler kernel,
        Direction direction,
        const GrCaps& caps) {
    GrSamplerState sampler(wrapX, wrapY, GrSamplerState::Filter::kNearest);
    auto fp = GrTextureEffect::MakeSubset(
            std::move(view), alphaType, SkMatrix::I(), sampler, subset, caps);
    auto clamp = static_cast<Clamp>(
            skia_rs_ganesh_effects_bicubic_clamp_for_alpha(static_cast<int32_t>(alphaType)));
    return GrMatrixEffect::Make(
            matrix,
            std::unique_ptr<GrFragmentProcessor>(
                    new GrBicubicEffect(std::move(fp), kernel, direction, clamp)));
}

std::unique_ptr<GrFragmentProcessor> GrBicubicEffect::MakeSubset(
        GrSurfaceProxyView view,
        SkAlphaType alphaType,
        const SkMatrix& matrix,
        const GrSamplerState::WrapMode wrapX,
        const GrSamplerState::WrapMode wrapY,
        const SkRect& subset,
        const SkRect& domain,
        SkCubicResampler kernel,
        Direction direction,
        const GrCaps& caps) {
    float domIn[4] = {domain.fLeft, domain.fTop, domain.fRight, domain.fBottom};
    float domOut[4];
    skia_rs_ganesh_effects_bicubic_expand_domain(domIn, domOut);
    SkRect expandedDomain{domOut[0], domOut[1], domOut[2], domOut[3]};
    GrSamplerState sampler(wrapX, wrapY, GrSamplerState::Filter::kNearest);
    auto fp = GrTextureEffect::MakeSubset(
            std::move(view), alphaType, SkMatrix::I(), sampler, subset, expandedDomain, caps);
    auto clamp = static_cast<Clamp>(
            skia_rs_ganesh_effects_bicubic_clamp_for_alpha(static_cast<int32_t>(alphaType)));
    return GrMatrixEffect::Make(
            matrix,
            std::unique_ptr<GrFragmentProcessor>(
                    new GrBicubicEffect(std::move(fp), kernel, direction, clamp)));
}

std::unique_ptr<GrFragmentProcessor> GrBicubicEffect::Make(std::unique_ptr<GrFragmentProcessor> fp,
                                                           SkAlphaType alphaType,
                                                           const SkMatrix& matrix,
                                                           SkCubicResampler kernel,
                                                           Direction direction) {
    auto clamp = static_cast<Clamp>(
            skia_rs_ganesh_effects_bicubic_clamp_for_alpha(static_cast<int32_t>(alphaType)));
    return GrMatrixEffect::Make(
            matrix,
            std::unique_ptr<GrFragmentProcessor>(
                    new GrBicubicEffect(std::move(fp), kernel, direction, clamp)));
}

GrBicubicEffect::GrBicubicEffect(std::unique_ptr<GrFragmentProcessor> fp,
                                 SkCubicResampler kernel,
                                 Direction direction,
                                 Clamp clamp)
        : INHERITED(kGrBicubicEffect_ClassID, ProcessorOptimizationFlags(fp.get()))
        , fKernel(kernel)
        , fDirection(direction)
        , fClamp(clamp) {
    this->setUsesSampleCoordsDirectly();
    this->registerChild(std::move(fp), SkSL::SampleUsage::Explicit());
}

GrBicubicEffect::GrBicubicEffect(const GrBicubicEffect& that)
        : INHERITED(that)
        , fKernel(that.fKernel)
        , fDirection(that.fDirection)
        , fClamp(that.fClamp) {}

void GrBicubicEffect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->add32(skia_rs_ganesh_effects_bicubic_pack_key(
            static_cast<uint8_t>(fDirection), static_cast<uint8_t>(fClamp)));
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> GrBicubicEffect::onMakeProgramImpl() const {
    return std::make_unique<Impl>();
}

bool GrBicubicEffect::onIsEqual(const GrFragmentProcessor& other) const {
    const auto& that = other.cast<GrBicubicEffect>();
    return fDirection == that.fDirection && fClamp == that.fClamp &&
           fKernel.B == that.fKernel.B && fKernel.C == that.fKernel.C;
}

SkPMColor4f GrBicubicEffect::constantOutputForConstantInput(const SkPMColor4f& input) const {
    return GrFragmentProcessor::ConstantOutputForConstantInput(this->childProcessor(0), input);
}

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(GrBicubicEffect)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> GrBicubicEffect::TestCreate(GrProcessorTestData* d) {
    Direction direction = Direction::kX;
    switch (d->fRandom->nextULessThan(3)) {
        case 0: direction = Direction::kX; break;
        case 1: direction = Direction::kY; break;
        case 2: direction = Direction::kXY; break;
    }
    auto kernel = d->fRandom->nextBool() ? GrBicubicEffect::gMitchell
                                         : GrBicubicEffect::gCatmullRom;
    auto m = GrTest::TestMatrix(d->fRandom);
    switch (d->fRandom->nextULessThan(3)) {
        case 0: {
            auto [view, ct, at] = d->randomView();
            GrSamplerState::WrapMode wm[2];
            GrTest::TestWrapModes(d->fRandom, wm);
            if (d->fRandom->nextBool()) {
                SkRect subset;
                subset.fLeft = d->fRandom->nextSScalar1() * view.width();
                subset.fTop = d->fRandom->nextSScalar1() * view.height();
                subset.fRight = d->fRandom->nextSScalar1() * view.width();
                subset.fBottom = d->fRandom->nextSScalar1() * view.height();
                subset.sort();
                return MakeSubset(std::move(view), at, m, wm[0], wm[1], subset,
                                  kernel, direction, *d->caps());
            }
            return Make(std::move(view), at, m, wm[0], wm[1], kernel, direction, *d->caps());
        }
        case 1: {
            auto [view, ct, at] = d->randomView();
            return Make(std::move(view), at, m, kernel, direction);
        }
        default: {
            SkAlphaType at;
            do {
                at = static_cast<SkAlphaType>(d->fRandom->nextULessThan(kLastEnum_SkAlphaType + 1));
            } while (at == kUnknown_SkAlphaType);
            return Make(GrProcessorUnitTest::MakeChildFP(d), at, m, kernel, direction);
        }
    }
}
#endif

// ============================================================================
// 3. GrYUVtoRGBEffect
// ============================================================================

static void to_ffi_locs(const SkYUVAInfo::YUVALocations& locs, FfiYuvaLocation out[4]) {
    for (int i = 0; i < 4; ++i) {
        out[i].plane = locs[i].fPlane;
        out[i].channel = static_cast<uint8_t>(locs[i].fChannel);
    }
}

std::unique_ptr<GrFragmentProcessor> GrYUVtoRGBEffect::Make(const GrYUVATextureProxies& yuvaProxies,
                                                            GrSamplerState samplerState,
                                                            const GrCaps& caps,
                                                            const SkMatrix& localMatrix,
                                                            const SkRect* subset,
                                                            const SkRect* domain) {
    SkASSERT(!subset || SkRect::Make(yuvaProxies.yuvaInfo().dimensions()).contains(*subset));
    int numPlanes = yuvaProxies.yuvaInfo().numPlanes();
    if (!yuvaProxies.isValid()) {
        return nullptr;
    }

#if defined(SK_ENABLE_YUVA_PACKED_422)
    const bool packedYUYV =
            yuvaProxies.yuvaInfo().planeConfig() == SkYUVAInfo::PlaneConfig::kYUYV;
#else
    const bool packedYUYV = false;
#endif
    SkMatrix packedPlaneMatrix = SkMatrix::I();
    SkRect packedSubset = SkRect::MakeEmpty();
    GrSamplerState::WrapMode packedWrapModes[2] = {GrSamplerState::WrapMode::kClamp,
                                                   GrSamplerState::WrapMode::kClamp};
    if (packedYUYV) {
        SkASSERT(numPlanes == 1);
        SkASSERT(yuvaProxies.yuvaInfo().subsampling() == SkYUVAInfo::Subsampling::k422);
        SkISize planeDims[SkYUVAInfo::kMaxPlanes];
        [[maybe_unused]] int numPlaneDims = yuvaProxies.yuvaInfo().planeDimensions(planeDims);
        SkASSERT(numPlaneDims == 1);
        SkASSERT(yuvaProxies.makeView(0).dimensions() == planeDims[0]);
        packedPlaneMatrix = yuvaProxies.yuvaInfo().inverseOriginMatrix();
        packedSubset = subset ? *subset : SkRect::Make(yuvaProxies.yuvaInfo().dimensions());
        packedWrapModes[0] = samplerState.wrapModeX();
        packedWrapModes[1] = samplerState.wrapModeY();
    }

    GrSamplerState planeSamplerState =
            packedYUYV ? GrSamplerState(GrSamplerState::WrapMode::kClamp,
                                        GrSamplerState::Filter::kNearest,
                                        GrSamplerState::MipmapMode::kNone)
                       : samplerState;

    bool usesBorder = samplerState.wrapModeX() == GrSamplerState::WrapMode::kClampToBorder ||
                      samplerState.wrapModeY() == GrSamplerState::WrapMode::kClampToBorder;
    if (packedYUYV && usesBorder) {
        return nullptr;
    }
    float planeBorders[4][4] = {};
    if (usesBorder) {
        FfiYuvaLocation ffiLocs[4];
        to_ffi_locs(yuvaProxies.yuvaLocations(), ffiLocs);
        skia_rs_ganesh_effects_yuv_border_colors(
                static_cast<int32_t>(yuvaProxies.yuvaInfo().yuvColorSpace()),
                ffiLocs,
                &planeBorders[0][0]);
    }

    bool snap[2] = {false, false};
    std::array<std::unique_ptr<GrFragmentProcessor>, SkYUVAInfo::kMaxPlanes> planeFPs;
    float subsetArr[4];
    const float* subsetPtr = nullptr;
    if (subset) {
        subsetArr[0] = subset->fLeft;
        subsetArr[1] = subset->fTop;
        subsetArr[2] = subset->fRight;
        subsetArr[3] = subset->fBottom;
        subsetPtr = subsetArr;
    }
    float domainArr[4];
    const float* domainPtr = nullptr;
    if (domain) {
        domainArr[0] = domain->fLeft;
        domainArr[1] = domain->fTop;
        domainArr[2] = domain->fRight;
        domainArr[3] = domain->fBottom;
        domainPtr = domainArr;
    }

    for (int i = 0; i < numPlanes; ++i) {
        GrSurfaceProxyView view = yuvaProxies.makeView(i);
        SkMatrix planeMatrix =
                packedYUYV ? SkMatrix::I() : yuvaProxies.yuvaInfo().inverseOriginMatrix();
        auto [ssx, ssy] = yuvaProxies.yuvaInfo().planeSubsamplingFactors(i);
        SkASSERT(ssx > 0 && ssx <= 4);
        SkASSERT(ssy > 0 && ssy <= 2);

        FfiYuvPlaneSetup ps{};
        skia_rs_ganesh_effects_yuv_plane_setup(
                yuvaProxies.yuvaInfo().width(),
                yuvaProxies.yuvaInfo().height(),
                view.width(),
                view.height(),
                ssx,
                ssy,
                static_cast<uint8_t>(samplerState.wrapModeX()),
                static_cast<uint8_t>(samplerState.wrapModeY()),
                static_cast<uint8_t>(samplerState.filter()),
                packedYUYV,
                subsetPtr,
                domainPtr,
                &ps);

        if ((ssx > 1 || ssy > 1) && !packedYUYV) {
            SkASSERT(yuvaProxies.yuvaInfo().sitingX() == SkYUVAInfo::Siting::kCentered);
            SkASSERT(yuvaProxies.yuvaInfo().sitingY() == SkYUVAInfo::Siting::kCentered);
            planeMatrix.postConcat(SkMatrix::Scale(ps.scale_x, ps.scale_y));
        }
        snap[0] |= ps.snap_x;
        snap[1] |= ps.snap_y;
        SkRect planeSubset = {ps.plane_subset[0], ps.plane_subset[1],
                              ps.plane_subset[2], ps.plane_subset[3]};
        SkRect planeDomain = {ps.plane_domain[0], ps.plane_domain[1],
                              ps.plane_domain[2], ps.plane_domain[3]};

        if (ps.use_subset) {
            if (ps.make_linear_with_snap) {
                SkRect* domainRect = domain ? &planeDomain : nullptr;
                planeFPs[i] = GrTextureEffect::MakeCustomLinearFilterInset(
                        std::move(view),
                        kUnknown_SkAlphaType,
                        planeMatrix,
                        samplerState.wrapModeX(),
                        samplerState.wrapModeY(),
                        planeSubset,
                        domainRect,
                        {ps.scale_x / 2.f, ps.scale_y / 2.f},
                        caps,
                        planeBorders[i]);
            } else if (domain) {
                planeFPs[i] = GrTextureEffect::MakeSubset(std::move(view),
                                                          kUnknown_SkAlphaType,
                                                          planeMatrix,
                                                          planeSamplerState,
                                                          planeSubset,
                                                          planeDomain,
                                                          caps,
                                                          planeBorders[i]);
            } else {
                planeFPs[i] = GrTextureEffect::MakeSubset(std::move(view),
                                                          kUnknown_SkAlphaType,
                                                          planeMatrix,
                                                          planeSamplerState,
                                                          planeSubset,
                                                          caps,
                                                          planeBorders[i]);
            }
        } else {
            GrSamplerState planeSampler = planeSamplerState;
            if (ps.make_linear_with_snap) {
                planeSampler = GrSamplerState(samplerState.wrapModeX(),
                                              samplerState.wrapModeY(),
                                              GrSamplerState::Filter::kLinear,
                                              samplerState.mipmapMode());
            }
            planeFPs[i] = GrTextureEffect::Make(std::move(view),
                                                kUnknown_SkAlphaType,
                                                planeMatrix,
                                                planeSampler,
                                                caps,
                                                planeBorders[i]);
        }
    }

    std::unique_ptr<GrFragmentProcessor> fp(
            new GrYUVtoRGBEffect(planeFPs,
                                 numPlanes,
                                 yuvaProxies.yuvaLocations(),
                                 snap,
                                 packedYUYV,
                                 packedPlaneMatrix,
                                 packedSubset,
                                 packedWrapModes,
                                 yuvaProxies.yuvaInfo().yuvColorSpace()));
    return GrMatrixEffect::Make(localMatrix, std::move(fp));
}

static SkAlphaType yuv_alpha_type(const SkYUVAInfo::YUVALocations& locations) {
    return locations[SkYUVAInfo::YUVAChannels::kA].fPlane >= 0 ? kPremul_SkAlphaType
                                                               : kOpaque_SkAlphaType;
}

GrYUVtoRGBEffect::GrYUVtoRGBEffect(
        SkSpan<std::unique_ptr<GrFragmentProcessor>, SkYUVAInfo::kMaxPlanes> planeFPs,
        int numPlanes,
        const SkYUVAInfo::YUVALocations& locations,
        SkSpan<const bool, 2> snap,
        bool packedYUYV,
        const SkMatrix& packedPlaneMatrix,
        const SkRect& packedSubset,
        SkSpan<const GrSamplerState::WrapMode, 2> packedWrapModes,
        SkYUVColorSpace yuvColorSpace)
        : GrFragmentProcessor(kGrYUVtoRGBEffect_ClassID,
                              ModulateForClampedSamplerOptFlags(yuv_alpha_type(locations)))
        , fLocations(locations)
        , fYUVColorSpace(yuvColorSpace)
        , fPackedYUYV(packedYUYV)
        , fPackedPlaneMatrix(packedPlaneMatrix)
        , fPackedSubset(packedSubset) {
    std::copy(snap.begin(), snap.end(), std::begin(fSnap));
    std::copy(packedWrapModes.begin(), packedWrapModes.end(), std::begin(fPackedWrapModes));

    if (fSnap[0] || fSnap[1] || fPackedYUYV) {
        this->setUsesSampleCoordsDirectly();
        for (int i = 0; i < numPlanes; ++i) {
            this->registerChild(std::move(planeFPs[i]), SkSL::SampleUsage::Explicit());
        }
    } else {
        for (int i = 0; i < numPlanes; ++i) {
            this->registerChild(std::move(planeFPs[i]));
        }
    }
}

#if defined(GPU_TEST_UTILS)
SkString GrYUVtoRGBEffect::onDumpInfo() const {
    FfiYuvaLocation ffiLocs[4];
    to_ffi_locs(fLocations, ffiLocs);
    SkString str;
    skia_rs_ganesh_effects_yuv_dump_info(
            ffiLocs,
            static_cast<int32_t>(fYUVColorSpace),
            fSnap[0],
            fSnap[1],
            append_to_sk_string,
            &str);
    return str;
}
#endif

std::unique_ptr<GrFragmentProcessor::ProgramImpl> GrYUVtoRGBEffect::onMakeProgramImpl() const {
    class Impl : public ProgramImpl {
    public:
        void emitCode(EmitArgs& args) override {
            const GrYUVtoRGBEffect& yuvEffect = args.fFp.cast<GrYUVtoRGBEffect>();
            const char* packedSubsetName = nullptr;
            const char* packedPlaneMatrixName = nullptr;
            if (yuvEffect.fPackedYUYV) {
                fPackedSubsetVar = args.fUniformHandler->addUniform(
                        &yuvEffect, kFragment_GrShaderFlag, SkSLType::kFloat4,
                        "packedSubset", &packedSubsetName);
                fPackedPlaneMatrixVar = args.fUniformHandler->addUniform(
                        &yuvEffect, kFragment_GrShaderFlag, SkSLType::kFloat3x3,
                        "packedPlaneMatrix", &packedPlaneMatrixName);
            }
            const char* csMatrixName = nullptr;
            const char* csTranslateName = nullptr;
            if (kIdentity_SkYUVColorSpace != yuvEffect.fYUVColorSpace) {
                fColorSpaceMatrixVar = args.fUniformHandler->addUniform(
                        &yuvEffect, kFragment_GrShaderFlag, SkSLType::kHalf3x3,
                        "colorSpaceMatrix", &csMatrixName);
                fColorSpaceTranslateVar = args.fUniformHandler->addUniform(
                        &yuvEffect, kFragment_GrShaderFlag, SkSLType::kHalf3,
                        "colorSpaceTranslate", &csTranslateName);
            }

            FfiYuvaLocation ffiLocs[4];
            to_ffi_locs(yuvEffect.fLocations, ffiLocs);

            struct InvokeCtx {
                Impl* self;
                EmitArgs* args;
            };
            InvokeCtx ictx{this, &args};
            auto invokeCb = [](void* ctx, size_t planeIdx, const char* coords,
                               FfiStrCallback out_cb, void* out_ctx) {
                auto* ic = static_cast<InvokeCtx*>(ctx);
                SkString s = ic->self->invokeChild(static_cast<int>(planeIdx), *ic->args, coords);
                out_cb(out_ctx, s.c_str(), s.size());
            };

            skia_rs_ganesh_effects_yuv_emit_code(
                    static_cast<size_t>(yuvEffect.numChildProcessors()),
                    ffiLocs,
                    static_cast<int32_t>(yuvEffect.fYUVColorSpace),
                    yuvEffect.fSnap[0],
                    yuvEffect.fSnap[1],
                    yuvEffect.fPackedYUYV,
                    static_cast<uint8_t>(yuvEffect.fPackedWrapModes[0]),
                    static_cast<uint8_t>(yuvEffect.fPackedWrapModes[1]),
                    args.fSampleCoord,
                    packedSubsetName,
                    packedPlaneMatrixName,
                    csMatrixName,
                    csTranslateName,
                    invokeCb,
                    &ictx,
                    append_to_frag_builder,
                    args.fFragBuilder);
        }

    private:
        void onSetData(const GrGLSLProgramDataManager& pdman,
                       const GrFragmentProcessor& proc) override {
            const GrYUVtoRGBEffect& yuvEffect = proc.cast<GrYUVtoRGBEffect>();
            if (yuvEffect.fYUVColorSpace != kIdentity_SkYUVColorSpace) {
                SkASSERT(fColorSpaceMatrixVar.isValid());
                float mtx[9];
                float v[3];
                skia_rs_ganesh_effects_yuv_color_space_uniforms(
                        static_cast<int32_t>(yuvEffect.fYUVColorSpace), mtx, v);
                pdman.setMatrix3f(fColorSpaceMatrixVar, mtx);
                pdman.set3fv(fColorSpaceTranslateVar, 1, v);
            }
            if (fPackedPlaneMatrixVar.isValid()) {
                float skM9[9];
                yuvEffect.fPackedPlaneMatrix.get9(skM9);
                float mtx[9];
                skia_rs_ganesh_effects_yuv_extract_packed_matrix(skM9, mtx);
                pdman.setMatrix3f(fPackedPlaneMatrixVar, mtx);
            }
            if (fPackedSubsetVar.isValid()) {
                const SkRect& subset = yuvEffect.fPackedSubset;
                pdman.set4f(fPackedSubsetVar,
                            subset.fLeft, subset.fTop, subset.fRight, subset.fBottom);
            }
        }

        UniformHandle fColorSpaceMatrixVar;
        UniformHandle fColorSpaceTranslateVar;
        UniformHandle fPackedPlaneMatrixVar;
        UniformHandle fPackedSubsetVar;
    };

    return std::make_unique<Impl>();
}

void GrYUVtoRGBEffect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    FfiYuvaLocation ffiLocs[4];
    to_ffi_locs(fLocations, ffiLocs);
    b->add32(skia_rs_ganesh_effects_yuv_pack_key(
            ffiLocs,
            static_cast<int32_t>(fYUVColorSpace),
            fSnap[0],
            fSnap[1],
            fPackedYUYV,
            static_cast<uint8_t>(fPackedWrapModes[0]),
            static_cast<uint8_t>(fPackedWrapModes[1])));
}

bool GrYUVtoRGBEffect::onIsEqual(const GrFragmentProcessor& other) const {
    const GrYUVtoRGBEffect& that = other.cast<GrYUVtoRGBEffect>();
    return fLocations == that.fLocations && std::equal(fSnap, fSnap + 2, that.fSnap) &&
           fYUVColorSpace == that.fYUVColorSpace && fPackedYUYV == that.fPackedYUYV &&
           fPackedPlaneMatrix == that.fPackedPlaneMatrix && fPackedSubset == that.fPackedSubset &&
           std::equal(fPackedWrapModes, fPackedWrapModes + 2, that.fPackedWrapModes);
}

GrYUVtoRGBEffect::GrYUVtoRGBEffect(const GrYUVtoRGBEffect& src)
        : GrFragmentProcessor(src)
        , fLocations(src.fLocations)
        , fYUVColorSpace(src.fYUVColorSpace)
        , fPackedYUYV(src.fPackedYUYV)
        , fPackedPlaneMatrix(src.fPackedPlaneMatrix)
        , fPackedSubset(src.fPackedSubset) {
    std::copy_n(src.fSnap, 2, fSnap);
    std::copy_n(src.fPackedWrapModes, 2, fPackedWrapModes);
}

std::unique_ptr<GrFragmentProcessor> GrYUVtoRGBEffect::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(new GrYUVtoRGBEffect(*this));
}

// ============================================================================
// 4. GrMatrixEffect
// ============================================================================

std::unique_ptr<GrFragmentProcessor> GrMatrixEffect::Make(
        const SkMatrix& matrix, std::unique_ptr<GrFragmentProcessor> child) {
    if (child->classID() == kGrMatrixEffect_ClassID) {
        auto me = static_cast<GrMatrixEffect*>(child.get());
        if (skia_rs_ganesh_effects_matrix_can_collapse(me->fMatrix.hasPerspective(),
                                                       matrix.hasPerspective())) {
            me->fMatrix.preConcat(matrix);
            return child;
        }
    }
    return std::unique_ptr<GrFragmentProcessor>(new GrMatrixEffect(matrix, std::move(child)));
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> GrMatrixEffect::onMakeProgramImpl() const {
    class Impl : public ProgramImpl {
    public:
        void emitCode(EmitArgs& args) override {
            fMatrixVar = args.fUniformHandler->addUniform(&args.fFp,
                                                          kFragment_GrShaderFlag,
                                                          SkSLType::kFloat3x3,
                                                          SkSL::SampleUsage::MatrixUniformName());
            args.fFragBuilder->codeAppendf("return %s;\n",
                                           this->invokeChildWithMatrix(0, args).c_str());
        }

    private:
        void onSetData(const GrGLSLProgramDataManager& pdman,
                       const GrFragmentProcessor& proc) override {
            const GrMatrixEffect& mtx = proc.cast<GrMatrixEffect>();
            if (auto te = mtx.childProcessor(0)->asTextureEffect()) {
                float adj9[9], mtx9[9], out9[9];
                te->coordAdjustmentMatrix().get9(adj9);
                mtx.fMatrix.get9(mtx9);
                skia_rs_ganesh_effects_matrix_compute_uniform(adj9, mtx9, out9);
                SkMatrix m;
                m.set9(out9);
                pdman.setSkMatrix(fMatrixVar, m);
            } else {
                pdman.setSkMatrix(fMatrixVar, mtx.fMatrix);
            }
        }

        UniformHandle fMatrixVar;
    };

    return std::make_unique<Impl>();
}

void GrMatrixEffect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder*) const {}

bool GrMatrixEffect::onIsEqual(const GrFragmentProcessor& other) const {
    const GrMatrixEffect& that = other.cast<GrMatrixEffect>();
    return fMatrix == that.fMatrix;
}

GrMatrixEffect::GrMatrixEffect(const GrMatrixEffect& src)
        : INHERITED(src), fMatrix(src.fMatrix) {}

std::unique_ptr<GrFragmentProcessor> GrMatrixEffect::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(new GrMatrixEffect(*this));
}

// ============================================================================
// 5. ColorTableEffect
// ============================================================================

ColorTableEffect::ColorTableEffect(std::unique_ptr<GrFragmentProcessor> inputFP,
                                   GrSurfaceProxyView view)
        : GrFragmentProcessor(kColorTableEffect_ClassID, kNone_OptimizationFlags) {
    this->registerChild(GrTextureEffect::Make(std::move(view), kUnknown_SkAlphaType),
                        SkSL::SampleUsage::Explicit());
    this->registerChild(std::move(inputFP));
}

ColorTableEffect::ColorTableEffect(const ColorTableEffect& that) : GrFragmentProcessor(that) {}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> ColorTableEffect::onMakeProgramImpl() const {
    class Impl : public ProgramImpl {
    public:
        void emitCode(EmitArgs& args) override {
            SkString inputColor = this->invokeChild(kInputFPIndex, args);
            SkString a = this->invokeChild(kTexEffectFPIndex, args, "half2(coord.a, 0.5)");
            SkString r = this->invokeChild(kTexEffectFPIndex, args, "half2(coord.r, 1.5)");
            SkString g = this->invokeChild(kTexEffectFPIndex, args, "half2(coord.g, 2.5)");
            SkString b = this->invokeChild(kTexEffectFPIndex, args, "half2(coord.b, 3.5)");
            skia_rs_ganesh_effects_color_table_emit_code(
                    inputColor.c_str(),
                    a.c_str(),
                    r.c_str(),
                    g.c_str(),
                    b.c_str(),
                    append_to_frag_builder,
                    args.fFragBuilder);
        }
    };

    return std::make_unique<Impl>();
}

std::unique_ptr<GrFragmentProcessor> ColorTableEffect::Make(
        std::unique_ptr<GrFragmentProcessor> inputFP,
        GrRecordingContext* context,
        const GrMippedBitmap& bitmap) {
    SkASSERT(kPremul_SkAlphaType == bitmap.alphaType());
    auto view = std::get<0>(GrMakeCachedBitmapProxyView(context,
                                                        bitmap,
                                                        /*label=*/"MakeColorTableEffect",
                                                        skgpu::Mipmapped::kNo));
    if (!view) {
        return nullptr;
    }
    return std::unique_ptr<GrFragmentProcessor>(
            new ColorTableEffect(std::move(inputFP), std::move(view)));
}

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(ColorTableEffect)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> ColorTableEffect::TestCreate(GrProcessorTestData* d) {
    int flags = 0;
    uint8_t luts[256][4];
    do {
        for (int i = 0; i < 4; ++i) {
            flags |= d->fRandom->nextBool() ? (1 << i) : 0;
        }
    } while (!flags);
    for (int i = 0; i < 4; ++i) {
        if (flags & (1 << i)) {
            for (int j = 0; j < 256; ++j) {
                luts[j][i] = SkToU8(d->fRandom->nextBits(8));
            }
        }
    }
    auto filter(SkColorFilters::TableARGB((flags & (1 << 0)) ? luts[0] : nullptr,
                                          (flags & (1 << 1)) ? luts[1] : nullptr,
                                          (flags & (1 << 2)) ? luts[2] : nullptr,
                                          (flags & (1 << 3)) ? luts[3] : nullptr));
    sk_sp<SkColorSpace> colorSpace = GrTest::TestColorSpace(d->fRandom);
    SkSurfaceProps props;
    auto [success, fp] = GrFragmentProcessors::Make(
            d->surfaceDrawContext(),
            filter.get(),
            d->inputFP(),
            GrColorInfo(GrColorType::kRGBA_8888, kUnknown_SkAlphaType, std::move(colorSpace)),
            props);
    SkASSERT(success);
    return std::move(fp);
}
#endif

// ============================================================================
// 6. GrModulateAtlasCoverageEffect
// ============================================================================

GrModulateAtlasCoverageEffect::GrModulateAtlasCoverageEffect(
        Flags flags,
        std::unique_ptr<GrFragmentProcessor> inputFP,
        GrSurfaceProxyView atlasView,
        const SkMatrix& devToAtlasMatrix,
        const SkIRect& devIBounds)
        : GrFragmentProcessor(kTessellate_GrModulateAtlasCoverageEffect_ClassID,
                              kCompatibleWithCoverageAsAlpha_OptimizationFlag)
        , fFlags(flags)
        , fBounds((fFlags & Flags::kCheckBounds) ? devIBounds : SkIRect{0, 0, 0, 0}) {
    this->registerChild(std::move(inputFP));
    this->registerChild(GrTextureEffect::Make(std::move(atlasView), kUnknown_SkAlphaType,
                                              devToAtlasMatrix, GrSamplerState::Filter::kNearest),
                        SkSL::SampleUsage::Explicit());
}

GrModulateAtlasCoverageEffect::GrModulateAtlasCoverageEffect(
        const GrModulateAtlasCoverageEffect& that)
        : GrFragmentProcessor(that), fFlags(that.fFlags), fBounds(that.fBounds) {}

void GrModulateAtlasCoverageEffect::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->add32(skia_rs_ganesh_effects_atlas_cov_key(static_cast<uint32_t>(fFlags)));
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl>
GrModulateAtlasCoverageEffect::onMakeProgramImpl() const {
    class Impl : public ProgramImpl {
        void emitCode(EmitArgs& args) override {
            auto fp = args.fFp.cast<GrModulateAtlasCoverageEffect>();
            auto uniHandler = args.fUniformHandler;
            SkString inputColor = this->invokeChild(0, args);
            const char* boundsName = nullptr;
            if (fp.fFlags & Flags::kCheckBounds) {
                fBoundsUniform = uniHandler->addUniform(
                        &fp, kFragment_GrShaderFlag, SkSLType::kFloat4, "bounds", &boundsName);
            }
            SkString atlasCoverage = this->invokeChild(1, args, "sk_FragCoord.xy");
            const char* coverageMaybeInvertName = nullptr;
            fCoverageMaybeInvertUniform = uniHandler->addUniform(
                    &fp, kFragment_GrShaderFlag, SkSLType::kHalf2, "coverageInvert",
                    &coverageMaybeInvertName);
            skia_rs_ganesh_effects_atlas_cov_emit_code(
                    static_cast<uint32_t>(fp.fFlags),
                    inputColor.c_str(),
                    atlasCoverage.c_str(),
                    boundsName,
                    coverageMaybeInvertName,
                    append_to_frag_builder,
                    args.fFragBuilder);
        }

    private:
        void onSetData(const GrGLSLProgramDataManager& pdman,
                       const GrFragmentProcessor& processor) override {
            const auto& fp = processor.cast<GrModulateAtlasCoverageEffect>();
            if (fp.fFlags & Flags::kCheckBounds) {
                pdman.set4fv(fBoundsUniform, 1, SkRect::Make(fp.fBounds).asScalars());
            }
            float inv[2];
            skia_rs_ganesh_effects_atlas_cov_invert_uniform(static_cast<uint32_t>(fp.fFlags), inv);
            pdman.set2f(fCoverageMaybeInvertUniform, inv[0], inv[1]);
        }
        UniformHandle fBoundsUniform;
        UniformHandle fCoverageMaybeInvertUniform;
    };

    return std::make_unique<Impl>();
}

// ============================================================================
// 7. GrBlendFragmentProcessor
// ============================================================================

class BlendFragmentProcessor : public GrFragmentProcessor {
public:
    static std::unique_ptr<GrFragmentProcessor> Make(std::unique_ptr<GrFragmentProcessor> src,
                                                     std::unique_ptr<GrFragmentProcessor> dst,
                                                     SkBlendMode mode,
                                                     bool shareBlendLogic) {
        return std::unique_ptr<GrFragmentProcessor>(
                new BlendFragmentProcessor(std::move(src), std::move(dst), mode, shareBlendLogic));
    }

    const char* name() const override { return "Blend"; }

    std::unique_ptr<GrFragmentProcessor> clone() const override;

private:
    BlendFragmentProcessor(std::unique_ptr<GrFragmentProcessor> src,
                           std::unique_ptr<GrFragmentProcessor> dst,
                           SkBlendMode mode,
                           bool shareBlendLogic)
            : INHERITED(kBlendFragmentProcessor_ClassID, OptFlags(src.get(), dst.get(), mode))
            , fMode(mode)
            , fShareBlendLogic(shareBlendLogic) {
        this->setIsBlendFunction();
        this->registerChild(std::move(src));
        this->registerChild(std::move(dst));
    }

    BlendFragmentProcessor(const BlendFragmentProcessor& that)
            : INHERITED(that), fMode(that.fMode), fShareBlendLogic(that.fShareBlendLogic) {}

#if defined(GPU_TEST_UTILS)
    SkString onDumpInfo() const override {
        return SkStringPrintf("(fMode=%s)", SkBlendMode_Name(fMode));
    }
#endif

    static OptimizationFlags OptFlags(const GrFragmentProcessor* src,
                                      const GrFragmentProcessor* dst,
                                      SkBlendMode mode) {
        return static_cast<OptimizationFlags>(skia_rs_ganesh_effects_blend_opt_flags(
                src != nullptr,
                static_cast<uint32_t>(ProcessorOptimizationFlags(src)),
                src ? src->hasConstantOutputForConstantInput() : true,
                dst != nullptr,
                static_cast<uint32_t>(ProcessorOptimizationFlags(dst)),
                dst ? dst->hasConstantOutputForConstantInput() : true,
                static_cast<int32_t>(mode)));
    }

    void onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const override {
        if (fShareBlendLogic) {
            b->add32(GrGLSLBlend::BlendKey(fMode));
        } else {
            b->add32(static_cast<int>(fMode));
        }
    }

    bool onIsEqual(const GrFragmentProcessor& other) const override {
        const BlendFragmentProcessor& cs = other.cast<BlendFragmentProcessor>();
        return fMode == cs.fMode;
    }

    SkPMColor4f constantOutputForConstantInput(const SkPMColor4f& input) const override {
        const auto* src = this->childProcessor(0);
        const auto* dst = this->childProcessor(1);
        SkPMColor4f srcColor = ConstantOutputForConstantInput(src, input);
        SkPMColor4f dstColor = ConstantOutputForConstantInput(dst, input);
        return SkBlendMode_Apply(fMode, srcColor, dstColor);
    }

    std::unique_ptr<ProgramImpl> onMakeProgramImpl() const override;

    SkBlendMode fMode;
    bool fShareBlendLogic;

    GR_DECLARE_FRAGMENT_PROCESSOR_TEST

    using INHERITED = GrFragmentProcessor;
};

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(BlendFragmentProcessor)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> BlendFragmentProcessor::TestCreate(GrProcessorTestData* d) {
    std::unique_ptr<GrFragmentProcessor> src(GrProcessorUnitTest::MakeOptionalChildFP(d));
    std::unique_ptr<GrFragmentProcessor> dst(GrProcessorUnitTest::MakeChildFP(d));
    if (d->fRandom->nextBool()) {
        std::swap(src, dst);
    }
    bool shareLogic = d->fRandom->nextBool();
    SkBlendMode mode =
            static_cast<SkBlendMode>(d->fRandom->nextRangeU(0, (int)SkBlendMode::kLastMode));
    return std::unique_ptr<GrFragmentProcessor>(
            new BlendFragmentProcessor(std::move(src), std::move(dst), mode, shareLogic));
}
#endif

std::unique_ptr<GrFragmentProcessor> BlendFragmentProcessor::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(new BlendFragmentProcessor(*this));
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> BlendFragmentProcessor::onMakeProgramImpl()
        const {
    class Impl : public ProgramImpl {
    public:
        void emitCode(EmitArgs& args) override {
            GrGLSLFPFragmentBuilder* fragBuilder = args.fFragBuilder;
            const BlendFragmentProcessor& bfp = args.fFp.cast<BlendFragmentProcessor>();
            const SkBlendMode mode = bfp.fMode;

            SkString srcColor = this->invokeChild(0, args);
            SkString dstColor = this->invokeChild(1, args);

            if (bfp.fShareBlendLogic) {
                std::string blendExpr = GrGLSLBlend::BlendExpression(&args.fFp,
                                                                     args.fUniformHandler,
                                                                     &fBlendUniform,
                                                                     srcColor.c_str(),
                                                                     dstColor.c_str(),
                                                                     mode);
                fragBuilder->codeAppendf("return %s;", blendExpr.c_str());
            } else {
                skia_rs_ganesh_effects_blend_emit_builtin_code(
                        static_cast<int32_t>(mode),
                        srcColor.c_str(),
                        dstColor.c_str(),
                        append_to_frag_builder,
                        fragBuilder);
            }
        }

        void onSetData(const GrGLSLProgramDataManager& pdman,
                       const GrFragmentProcessor& fp) override {
            const BlendFragmentProcessor& bfp = fp.cast<BlendFragmentProcessor>();
            if (bfp.fShareBlendLogic) {
                GrGLSLBlend::SetBlendModeUniformData(pdman, fBlendUniform, bfp.fMode);
            }
        }

        UniformHandle fBlendUniform;
    };

    return std::make_unique<Impl>();
}

std::unique_ptr<GrFragmentProcessor> GrBlendFragmentProcessor::Make(
        std::unique_ptr<GrFragmentProcessor> src,
        std::unique_ptr<GrFragmentProcessor> dst,
        SkBlendMode mode,
        bool shareBlendLogic) {
    shareBlendLogic = skia_rs_ganesh_effects_blend_effective_share_logic(
            static_cast<int32_t>(mode), shareBlendLogic);
    return BlendFragmentProcessor::Make(std::move(src), std::move(dst), mode, shareBlendLogic);
}

// ============================================================================
// 8. GrSkSLFP
// ============================================================================

class GrSkSLFP::Impl : public ProgramImpl {
public:
    void emitCode(EmitArgs& args) override {
        const GrSkSLFP& fp = args.fFp.cast<GrSkSLFP>();
        const SkSL::Program& program = *fp.fEffect->fBaseProgram;

        class FPCallbacks : public SkSL::PipelineStage::Callbacks {
        public:
            SK_ONLY_STACK_ALLOCATABLE;

            FPCallbacks(Impl* self,
                        EmitArgs& args,
                        const char* inputColor,
                        const SkSL::Context& context,
                        const uint8_t* uniformData,
                        const Specialized* specialized)
                    : fSelf(self)
                    , fArgs(args)
                    , fInputColor(inputColor)
                    , fContext(context)
                    , fUniformData(uniformData)
                    , fSpecialized(specialized) {}

            std::string declareUniform(const SkSL::VarDeclaration* decl) override {
                const SkSL::Variable* var = decl->var();
                if (var->type().isOpaque()) {
                    SkASSERT(var->type().isEffectChild());
                    return std::string(var->name());
                }

                const SkSL::Type* type = &var->type();
                size_t sizeInBytes = type->slotCount() * sizeof(float);
                const uint8_t* rawBytes = fUniformData;
                fUniformData += sizeInBytes;

                bool isArray = false;
                if (type->isArray()) {
                    type = &type->componentType();
                    isArray = true;
                }

                SkSLType gpuType;
                SkAssertResult(SkSL::type_to_sksltype(fContext, *type, &gpuType));

                if (*fSpecialized++ == Specialized::kYes) {
                    SkASSERTF(!isArray, "specializing array uniforms is not allowed");
                    std::string value;
                    skia_rs_ganesh_effects_sksl_fp_format_specialized(
                            SkSLTypeString(gpuType),
                            SkSLTypeIsFloatType(gpuType),
                            type->slotCount(),
                            rawBytes,
                            sizeInBytes,
                            append_to_std_string,
                            &value);
                    return value;
                }

                const char* uniformName = nullptr;
                auto handle = fArgs.fUniformHandler->addUniformArray(
                        &fArgs.fFp.cast<GrSkSLFP>(),
                        kFragment_GrShaderFlag,
                        gpuType,
                        SkString(var->name()).c_str(),
                        isArray ? var->type().columns() : 0,
                        &uniformName);
                fSelf->fUniformHandles.push_back(handle);
                return std::string(uniformName);
            }

            std::string getMangledName(const char* name) override {
                return std::string(fArgs.fFragBuilder->getMangledFunctionName(name).c_str());
            }

            void defineFunction(const char* decl, const char* body, bool isMain) override {
                if (isMain) {
                    fArgs.fFragBuilder->codeAppend(body);
                } else {
                    fArgs.fFragBuilder->emitFunction(decl, body);
                }
            }

            void declareFunction(const char* decl) override {
                fArgs.fFragBuilder->emitFunctionPrototype(decl);
            }

            void defineStruct(const char* definition) override {
                fArgs.fFragBuilder->definitionAppend(definition);
            }

            void declareGlobal(const char* declaration) override {
                fArgs.fFragBuilder->definitionAppend(declaration);
            }

            std::string sampleShader(int index, std::string coords) override {
                const GrFragmentProcessor* child = fArgs.fFp.childProcessor(index);
                if (child && child->sampleUsage().isPassThrough()) {
                    coords.clear();
                }
                return child ? std::string(
                                       fSelf->invokeChild(index, fInputColor, fArgs, coords).c_str())
                             : std::string("half4(0)");
            }

            std::string sampleColorFilter(int index, std::string color) override {
                return std::string(
                        fSelf->invokeChild(index,
                                           color.empty() ? fInputColor : color.c_str(),
                                           fArgs)
                                .c_str());
            }

            std::string sampleBlender(int index, std::string src, std::string dst) override {
                if (!fSelf->childProcessor(index)) {
                    return SkSL::String::printf("blend_src_over(%s, %s)", src.c_str(), dst.c_str());
                }
                return std::string(
                        fSelf->invokeChild(index, src.c_str(), dst.c_str(), fArgs).c_str());
            }

            std::string toLinearSrgb(std::string color) override {
                const GrSkSLFP& fp = fArgs.fFp.cast<GrSkSLFP>();
                if (fp.fToLinearSrgbChildIndex < 0) {
                    return color;
                }
                color = SkSL::String::printf("(%s).rgb1", color.c_str());
                SkString xformedColor =
                        fSelf->invokeChild(fp.fToLinearSrgbChildIndex, color.c_str(), fArgs);
                return SkSL::String::printf("(%s).rgb", xformedColor.c_str());
            }

            std::string fromLinearSrgb(std::string color) override {
                const GrSkSLFP& fp = fArgs.fFp.cast<GrSkSLFP>();
                if (fp.fFromLinearSrgbChildIndex < 0) {
                    return color;
                }
                color = SkSL::String::printf("(%s).rgb1", color.c_str());
                SkString xformedColor =
                        fSelf->invokeChild(fp.fFromLinearSrgbChildIndex, color.c_str(), fArgs);
                return SkSL::String::printf("(%s).rgb", xformedColor.c_str());
            }

            Impl* fSelf;
            EmitArgs& fArgs;
            const char* fInputColor;
            const SkSL::Context& fContext;
            const uint8_t* fUniformData;
            const Specialized* fSpecialized;
        };

        if (fp.fInputChildIndex >= 0) {
            args.fFragBuilder->codeAppendf("%s = %s;\n",
                                           args.fInputColor,
                                           this->invokeChild(fp.fInputChildIndex, args).c_str());
        }

        if (fp.fEffect->allowBlender()) {
            if (fp.fDestColorChildIndex >= 0) {
                args.fFragBuilder->codeAppendf(
                        "%s = %s;\n",
                        args.fDestColor,
                        this->invokeChild(fp.fDestColorChildIndex, args.fDestColor, args).c_str());
            }
        } else {
            SkASSERT(fp.fDestColorChildIndex < 0);
        }

        SkString inputColorName;
        if (fp.fEffect->samplesOutsideMain()) {
            GrShaderVar inputColorCopy(args.fFragBuilder->getMangledFunctionName("inColor"),
                                       SkSLType::kHalf4);
            args.fFragBuilder->declareGlobal(inputColorCopy);
            inputColorName = inputColorCopy.getName();
            args.fFragBuilder->codeAppendf("%s = %s;\n", inputColorName.c_str(), args.fInputColor);
        } else {
            inputColorName = args.fFragBuilder->newTmpVarName("inColor");
            args.fFragBuilder->codeAppendf(
                    "half4 %s = %s;\n", inputColorName.c_str(), args.fInputColor);
        }

        const char* coords = "float2(0)";
        SkString coordsVarName;
        if (fp.usesSampleCoordsDirectly()) {
            coordsVarName = args.fFragBuilder->newTmpVarName("coords");
            coords = coordsVarName.c_str();
            args.fFragBuilder->codeAppendf("float2 %s = %s;\n", coords, args.fSampleCoord);
        }

        FPCallbacks callbacks(this,
                              args,
                              inputColorName.c_str(),
                              *program.fContext,
                              fp.uniformData(),
                              fp.specialized());
        SkSL::PipelineStage::ConvertProgram(
                program, coords, args.fInputColor, args.fDestColor, &callbacks);
    }

private:
    void onSetData(const GrGLSLProgramDataManager& pdman,
                   const GrFragmentProcessor& _proc) override {
        const GrSkSLFP& outer = _proc.cast<GrSkSLFP>();
        pdman.setRuntimeEffectUniforms(outer.fEffect->uniforms(),
                                       SkSpan(fUniformHandles),
                                       SkSpan(outer.specialized(), outer.uniformCount()),
                                       outer.uniformData());
    }

    std::vector<UniformHandle> fUniformHandles;
};

std::unique_ptr<GrSkSLFP> GrSkSLFP::MakeWithData(
        sk_sp<SkRuntimeEffect> effect,
        const char* name,
        sk_sp<SkColorSpace> dstColorSpace,
        std::unique_ptr<GrFragmentProcessor> inputFP,
        std::unique_ptr<GrFragmentProcessor> destColorFP,
        const sk_sp<const SkData>& uniforms,
        SkSpan<std::unique_ptr<GrFragmentProcessor>> childFPs) {
    if (uniforms->size() != effect->uniformSize()) {
        return nullptr;
    }
    size_t uniformSize = uniforms->size();
    size_t specializedSize = effect->uniforms().size() * sizeof(Specialized);
    std::unique_ptr<GrSkSLFP> fp(new (uniformSize + specializedSize)
                                         GrSkSLFP(std::move(effect), name, OptFlags::kNone));
    sk_careful_memcpy(fp->uniformData(), uniforms->data(), uniformSize);
    for (auto& childFP : childFPs) {
        fp->addChild(std::move(childFP), /*mergeOptFlags=*/true);
    }
    if (inputFP) {
        fp->setInput(std::move(inputFP));
    }
    if (destColorFP) {
        fp->setDestColorFP(std::move(destColorFP));
    }
    if (fp->fEffect->usesColorTransform() && dstColorSpace) {
        fp->addColorTransformChildren(dstColorSpace.get());
    }
    return fp;
}

GrFragmentProcessor::OptimizationFlags GrSkSLFP::DetermineOptimizationFlags(
        OptFlags of, SkRuntimeEffect* effect) {
    return static_cast<OptimizationFlags>(skia_rs_ganesh_effects_sksl_fp_opt_flags(
            static_cast<uint32_t>(of),
            SkRuntimeEffectPriv::SupportsConstantOutputForConstantInput(effect)));
}

GrSkSLFP::GrSkSLFP(sk_sp<SkRuntimeEffect> effect, const char* name, OptFlags optFlags)
        : INHERITED(kGrSkSLFP_ClassID, DetermineOptimizationFlags(optFlags, effect.get()))
        , fEffect(std::move(effect))
        , fName(name)
        , fUniformSize(SkToU32(fEffect->uniformSize())) {
    std::fill_n(this->specialized(), this->uniformCount(), Specialized::kNo);
    if (fEffect->usesSampleCoords()) {
        this->setUsesSampleCoordsDirectly();
    }
    if (fEffect->allowBlender()) {
        this->setIsBlendFunction();
    }
}

GrSkSLFP::GrSkSLFP(const GrSkSLFP& other)
        : INHERITED(other)
        , fEffect(other.fEffect)
        , fName(other.fName)
        , fUniformSize(other.fUniformSize)
        , fInputChildIndex(other.fInputChildIndex)
        , fDestColorChildIndex(other.fDestColorChildIndex)
        , fToLinearSrgbChildIndex(other.fToLinearSrgbChildIndex)
        , fFromLinearSrgbChildIndex(other.fFromLinearSrgbChildIndex) {
    std::copy_n(other.specialized(), this->uniformCount(), this->specialized());
    sk_careful_memcpy(this->uniformData(), other.uniformData(), fUniformSize);
}

void GrSkSLFP::addChild(std::unique_ptr<GrFragmentProcessor> child, bool mergeOptFlags) {
    SkASSERTF(fInputChildIndex == -1, "all addChild calls must happen before setInput");
    SkASSERTF(fDestColorChildIndex == -1, "all addChild calls must happen before setDestColorFP");
    int childIndex = this->numChildProcessors();
    SkASSERT((size_t)childIndex < fEffect->fSampleUsages.size());
    if (mergeOptFlags) {
        this->mergeOptimizationFlags(ProcessorOptimizationFlags(child.get()));
    }
    this->clearConstantOutputForConstantInputFlag();
    this->registerChild(std::move(child), fEffect->fSampleUsages[childIndex]);
}

void GrSkSLFP::setInput(std::unique_ptr<GrFragmentProcessor> input) {
    SkASSERTF(fInputChildIndex == -1, "setInput should not be called more than once");
    fInputChildIndex = this->numChildProcessors();
    SkASSERT((size_t)fInputChildIndex >= fEffect->fSampleUsages.size());
    this->mergeOptimizationFlags(ProcessorOptimizationFlags(input.get()));
    this->registerChild(std::move(input), SkSL::SampleUsage::PassThrough());
}

void GrSkSLFP::setDestColorFP(std::unique_ptr<GrFragmentProcessor> destColorFP) {
    SkASSERTF(fEffect->allowBlender(), "dest colors are only used by blend effects");
    SkASSERTF(fDestColorChildIndex == -1, "setDestColorFP should not be called more than once");
    fDestColorChildIndex = this->numChildProcessors();
    SkASSERT((size_t)fDestColorChildIndex >= fEffect->fSampleUsages.size());
    this->mergeOptimizationFlags(ProcessorOptimizationFlags(destColorFP.get()));
    this->registerChild(std::move(destColorFP), SkSL::SampleUsage::PassThrough());
}

void GrSkSLFP::addColorTransformChildren(SkColorSpace* dstColorSpace) {
    SkASSERTF(fToLinearSrgbChildIndex == -1 && fFromLinearSrgbChildIndex == -1,
              "addColorTransformChildren should not be called more than once");
    auto workingToLinear = GrColorSpaceXformEffect::Make(nullptr,
                                                         dstColorSpace,
                                                         kUnpremul_SkAlphaType,
                                                         sk_srgb_linear_singleton(),
                                                         kUnpremul_SkAlphaType);
    auto linearToWorking = GrColorSpaceXformEffect::Make(nullptr,
                                                         sk_srgb_linear_singleton(),
                                                         kUnpremul_SkAlphaType,
                                                         dstColorSpace,
                                                         kUnpremul_SkAlphaType);

    fToLinearSrgbChildIndex = this->numChildProcessors();
    SkASSERT((size_t)fToLinearSrgbChildIndex >= fEffect->fSampleUsages.size());
    this->registerChild(std::move(workingToLinear), SkSL::SampleUsage::PassThrough());

    fFromLinearSrgbChildIndex = this->numChildProcessors();
    SkASSERT((size_t)fFromLinearSrgbChildIndex >= fEffect->fSampleUsages.size());
    this->registerChild(std::move(linearToWorking), SkSL::SampleUsage::PassThrough());
}

std::unique_ptr<GrFragmentProcessor::ProgramImpl> GrSkSLFP::onMakeProgramImpl() const {
    return std::make_unique<Impl>();
}

void GrSkSLFP::onAddToKey(const GrShaderCaps&, skgpu::KeyBuilder* b) const {
    b->add32(fEffect->hash());
    b->add32(fUniformSize);

    const Specialized* specialized = this->specialized();
    const uint8_t* uniformData = this->uniformData();
    size_t uniformCount = this->uniformCount();
    auto iter = fEffect->uniforms().begin();

    for (size_t i = 0; i < uniformCount; ++i, ++iter) {
        bool specialize = specialized[i] == Specialized::kYes;
        b->addBool(specialize, "specialize");
        if (specialize) {
            b->addBytes(iter->sizeInBytes(), uniformData + iter->offset, iter->name);
        }
    }
}

bool GrSkSLFP::onIsEqual(const GrFragmentProcessor& other) const {
    const GrSkSLFP& sk = other.cast<GrSkSLFP>();
    const size_t specializedSize = this->uniformCount() * sizeof(Specialized);
    return fEffect->hash() == sk.fEffect->hash() &&
           this->uniformCount() == sk.uniformCount() && fUniformSize == sk.fUniformSize &&
           !sk_careful_memcmp(this->uniformData(), sk.uniformData(), fUniformSize + specializedSize);
}

std::unique_ptr<GrFragmentProcessor> GrSkSLFP::clone() const {
    return std::unique_ptr<GrFragmentProcessor>(
            new (UniformPayloadSize(fEffect.get())) GrSkSLFP(*this));
}

SkPMColor4f GrSkSLFP::constantOutputForConstantInput(const SkPMColor4f& inputColor) const {
    SkPMColor4f color =
            (fInputChildIndex >= 0)
                    ? ConstantOutputForConstantInput(this->childProcessor(fInputChildIndex),
                                                     inputColor)
                    : inputColor;

    class ConstantOutputForConstantInput_SkRPCallbacks : public SkSL::RP::Callbacks {
    public:
        bool appendShader(int) override {
            SkDEBUGFAIL("constant-output-for-constant-input unsupported when child shaders present");
            return false;
        }
        bool appendColorFilter(int) override {
            SkDEBUGFAIL("constant-output-for-constant-input unsupported when child shaders present");
            return false;
        }
        bool appendBlender(int) override {
            SkDEBUGFAIL("constant-output-for-constant-input unsupported when child shaders present");
            return false;
        }
        void toLinearSrgb(const void*) override {}
        void fromLinearSrgb(const void*) override {}
    };

    if (const SkSL::RP::Program* program = fEffect->getRPProgram(/*debugTrace=*/nullptr)) {
        SkSpan<const float> uniforms{reinterpret_cast<const float*>(this->uniformData()),
                                     fUniformSize / sizeof(float)};
        SkSTArenaAlloc<2048> alloc;
        SkRasterPipeline pipeline(&alloc);
        pipeline.appendConstantColor(&alloc, color.vec());
        ConstantOutputForConstantInput_SkRPCallbacks callbacks;
        if (program->appendStages(&pipeline, &alloc, &callbacks, uniforms)) {
            SkPMColor4f outputColor;
            SkRasterPipelineContexts::MemoryCtx outputCtx = {&outputColor, 0};
            pipeline.append(SkRasterPipelineOp::store_f32, &outputCtx);
            pipeline.run(0, 0, 1, 1);
            return outputColor;
        }
    }
    return color;
}

GR_DEFINE_FRAGMENT_PROCESSOR_TEST(GrSkSLFP)
#if defined(GPU_TEST_UTILS)
std::unique_ptr<GrFragmentProcessor> GrSkSLFP::TestCreate(GrProcessorTestData* d) {
    SkColor colors[SkOverdrawColorFilter::kNumColors];
    for (SkColor& c : colors) {
        c = d->fRandom->nextU();
    }
    auto filter = SkOverdrawColorFilter::MakeWithSkColors(colors);
    SkSurfaceProps props;
    auto [success, fp] = GrFragmentProcessors::Make(
            d->surfaceDrawContext(), filter.get(), /*inputFP=*/nullptr, GrColorInfo{}, props);
    SkASSERT(success);
    return std::move(fp);
}
#endif
