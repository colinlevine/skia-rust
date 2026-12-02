/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.20 C++/Rust FFI bridge replacing:
//   src/gpu/graphite/KeyHelpers.cpp

#include "src/gpu/graphite/KeyHelpers.h"

#include "include/codec/SkEncodedOrigin.h"
#include "include/core/SkColorFilter.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkScalar.h"
#include "include/effects/SkRuntimeEffect.h"
#include "include/gpu/graphite/Surface.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "src/core/SkBlendModeBlender.h"
#include "src/core/SkBlenderBase.h"
#include "src/core/SkColorSpacePriv.h"
#include "src/core/SkDebugUtils.h"
#include "src/core/SkHalf.h"
#include "src/core/SkMatrixPriv.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkRuntimeBlender.h"
#include "src/core/SkRuntimeEffectPriv.h"
#include "src/core/SkYUVMath.h"
#include "src/effects/colorfilters/SkBlendModeColorFilter.h"
#include "src/effects/colorfilters/SkColorFilterBase.h"
#include "src/effects/colorfilters/SkColorSpaceXformColorFilter.h"
#include "src/effects/colorfilters/SkComposeColorFilter.h"
#include "src/effects/colorfilters/SkGaussianColorFilter.h"
#include "src/effects/colorfilters/SkMatrixColorFilter.h"
#include "src/effects/colorfilters/SkRuntimeColorFilter.h"
#include "src/effects/colorfilters/SkTableColorFilter.h"
#include "src/effects/colorfilters/SkWorkingFormatColorFilter.h"
#include "src/gpu/Blend.h"
#include "src/gpu/DitherUtils.h"
#include "src/gpu/GradientBitmap.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/Image_Base_Graphite.h"
#include "src/gpu/graphite/Image_Graphite.h"
#include "src/gpu/graphite/Image_YUVA_Graphite.h"
#include "src/gpu/graphite/KeyContext.h"
#include "src/gpu/graphite/PaintParams.h"
#include "src/gpu/graphite/PaintParamsKey.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/ShaderCodeDictionary.h"
#include "src/gpu/graphite/Surface_Graphite.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureProxyView.h"
#include "src/gpu/graphite/TextureUtils.h"
#include "src/gpu/graphite/draw/DrawContext.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/layout/Uniform.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/image/SkImage_Base.h"
#include "src/shaders/SkBlendShader.h"
#include "src/shaders/SkColorFilterShader.h"
#include "src/shaders/SkColorShader.h"
#include "src/shaders/SkCoordClampShader.h"
#include "src/shaders/SkEmptyShader.h"
#include "src/shaders/SkImageShader.h"
#include "src/shaders/SkLocalMatrixShader.h"
#include "src/shaders/SkPerlinNoiseShaderImpl.h"
#include "src/shaders/SkPerlinNoiseShaderType.h"
#include "src/shaders/SkPictureShader.h"
#include "src/shaders/SkRuntimeShader.h"
#include "src/shaders/SkShaderBase.h"
#include "src/shaders/SkTransformShader.h"
#include "src/shaders/SkTriColorShader.h"
#include "src/shaders/SkWorkingColorSpaceShader.h"
#include "src/shaders/gradients/SkConicalGradient.h"
#include "src/shaders/gradients/SkLinearGradient.h"
#include "src/shaders/gradients/SkRadialGradient.h"
#include "src/shaders/gradients/SkSweepGradient.h"

#include <cstddef>
#include <cstdint>
#include <cstring>

using namespace skia_private;

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<int>(SkShaderBase::GradientType::kNone) == 0);
static_assert(static_cast<int>(SkShaderBase::GradientType::kConical) == 1);
static_assert(static_cast<int>(SkShaderBase::GradientType::kLinear) == 2);
static_assert(static_cast<int>(SkShaderBase::GradientType::kRadial) == 3);
static_assert(static_cast<int>(SkShaderBase::GradientType::kSweep) == 4);
static_assert(static_cast<int>(skcms_TFType_sRGBish) == 1);
static_assert(static_cast<int>(skcms_TFType_PQish) == 2);
static_assert(static_cast<int>(skcms_TFType_HLGish) == 3);
static_assert(static_cast<int>(skcms_TFType_HLGinvish) == 4);
static_assert(static_cast<int>(skcms_TFType_PQ) == 5);
static_assert(static_cast<int>(skcms_TFType_HLG) == 6);
static_assert((int)SkPerlinNoiseShaderType::kFractalNoise ==
              (int)skgpu::graphite::PerlinNoiseShaderBlock::Type::kFractalNoise);
static_assert((int)SkPerlinNoiseShaderType::kTurbulence ==
              (int)skgpu::graphite::PerlinNoiseShaderBlock::Type::kTurbulence);

namespace {

struct RsCsXformInput {
    bool is_alpha_only;
    uint8_t read_swizzle[4];
    uint8_t key_gen_flags;
    bool unpremul;
    bool linearize;
    bool src_ootf_flag;
    bool gamut_transform;
    bool dst_ootf_flag;
    bool encode;
    bool premul;
    int32_t src_tf_type;
    float src_tf[7];
    int32_t dst_tf_inv_type;
    float dst_tf_inv[7];
    float src_ootf[4];
    float dst_ootf[4];
    float src_to_dst_matrix[9];
};

struct RsCsXformStage {
    uint32_t snippet_id;
    float mode;
    float v4[4];
    float v3_a[3];
    float v3_b[3];
    float gamut_row_major[9];
};

}  // anonymous namespace

extern "C" {

uint32_t skia_rs_graphite_shaders_select_gradient_snippet(int32_t grad_type,
                                                          int32_t num_stops,
                                                          bool use_storage_buffer);
void skia_rs_graphite_shaders_compute_conical_params(float p0x,
                                                     float p0y,
                                                     float p1x,
                                                     float p1y,
                                                     float r0,
                                                     float r1,
                                                     float* out_d_radius,
                                                     float* out_a,
                                                     float* out_inv_a);
void skia_rs_graphite_shaders_pad_gradient_stops(const float* colors,
                                                 const float* offsets,
                                                 size_t num_stops,
                                                 float* out_colors,
                                                 float* out_offsets);
void skia_rs_graphite_shaders_pack_gradient_buffer(const float* colors,
                                                   const float* offsets,
                                                   size_t num_stops,
                                                   float* dst);
bool skia_rs_graphite_shaders_gradient_intermediate_premul(int32_t interp_cs, bool in_premul);

uint32_t skia_rs_graphite_shaders_select_image_snippet(bool use_cubic,
                                                       int32_t tile_x,
                                                       int32_t tile_y,
                                                       int32_t img_w,
                                                       int32_t img_h,
                                                       const float* subset,
                                                       bool clamp_to_border,
                                                       bool* out_do_hw);
void skia_rs_graphite_shaders_clamp_subset_inset(const float* subset,
                                                 int32_t filter_mode,
                                                 bool legacy_inset,
                                                 float* out_rect);
bool skia_rs_graphite_shaders_can_do_yuv_hw_tiling(int32_t tile_x,
                                                   int32_t tile_y,
                                                   int32_t img_w,
                                                   int32_t img_h,
                                                   int32_t uv_w,
                                                   int32_t uv_h,
                                                   const float* subset,
                                                   bool clamp_to_border);
uint32_t skia_rs_graphite_shaders_select_yuv_snippet(bool packed,
                                                     bool use_cubic,
                                                     bool do_hw,
                                                     bool no_swizzle);
void skia_rs_graphite_shaders_encode_hw_yuv_inset(float in_x,
                                                  float in_y,
                                                  int32_t filter_mode,
                                                  const float* subset,
                                                  int32_t img_w,
                                                  int32_t img_h,
                                                  int32_t uv_w,
                                                  int32_t uv_h,
                                                  float* out_x,
                                                  float* out_y);
void skia_rs_graphite_shaders_yuv_subsample_linear_inset(const float* subset,
                                                         int32_t ssx,
                                                         int32_t ssy,
                                                         bool legacy_inset,
                                                         float* out_x,
                                                         float* out_y);

size_t skia_rs_graphite_shaders_plan_csxform(const RsCsXformInput* input,
                                             RsCsXformStage* out_stages,
                                             size_t max_stages);
void skia_rs_graphite_shaders_encode_analytic_clip_radii(const float* radii,
                                                         bool inverted,
                                                         float* out);
void skia_rs_graphite_shaders_compute_atlas_clip(const int32_t* mask_bounds,
                                                 const int32_t* out_pos,
                                                 const int32_t* atlas_dims,
                                                 float* out_bounds,
                                                 float* out_offset,
                                                 float* out_inv_size);
void skia_rs_graphite_shaders_classify_blend_mode(int32_t mode,
                                                  uint8_t* out_kind,
                                                  uint32_t* out_snippet,
                                                  float* out_coeffs);

}  // extern "C"

namespace skgpu::graphite {

namespace {

class ScopedUniformWriter {
public:
    SK_ONLY_STACK_ALLOCATABLE;

    ScopedUniformWriter(const KeyContext& keyContext, BuiltInCodeSnippetID codeSnippetID)
            : ScopedUniformWriter(keyContext.pipelineDataGatherer(),
                                  keyContext.dict()->getEntry(codeSnippetID)) {}

    ~ScopedUniformWriter() {
        if (fGatherer) {
            fGatherer->endStruct();
        }
    }

private:
    ScopedUniformWriter(PipelineDataGatherer* gatherer, const ShaderSnippet* snippet)
#if defined(SK_DEBUG)
            : fValidator(gatherer, snippet->fUniforms, SkToBool(snippet->fUniformStructName))
#endif
    {
        if (snippet->fUniformStructName) {
            gatherer->beginStruct(snippet->fRequiredAlignment);
            fGatherer = gatherer;
        } else {
            fGatherer = nullptr;
        }
    }

    PipelineDataGatherer* fGatherer;
    SkDEBUGCODE(UniformExpectationsValidator fValidator;)
};

#define BEGIN_WRITE_UNIFORMS(keyContext, codeSnippetID) \
    ScopedUniformWriter scope{keyContext, codeSnippetID};

void add_solid_uniform_data(const KeyContext& keyContext, const SkPMColor4f& premulColor) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kSolidColorShader)
    keyContext.pipelineDataGatherer()->write(premulColor);
}

void add_rgb_paint_color_uniform_data(const KeyContext& keyContext) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kRGBPaintColor)
    keyContext.pipelineDataGatherer()->writePaintColor(keyContext.paintColor());
}

void add_alpha_only_paint_color_uniform_data(const KeyContext& keyContext) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kAlphaOnlyPaintColor)
    keyContext.pipelineDataGatherer()->writePaintColor(keyContext.paintColor());
}

void add_gradient_preamble(const GradientShaderBlocks::GradientData& gradData,
                           PipelineDataGatherer* gatherer) {
    constexpr int kInternalStopLimit = GradientShaderBlocks::GradientData::kNumInternalStorageStops;
    if (gradData.fNumStops <= kInternalStopLimit) {
        if (gradData.fNumStops <= 4) {
            gatherer->writeArray(SkSpan{gradData.fColors, 4});
            gatherer->write(gradData.fOffsets[0]);
        } else if (gradData.fNumStops <= 8) {
            gatherer->writeArray(SkSpan{gradData.fColors, 8});
            gatherer->writeArray(SkSpan{gradData.fOffsets, 2});
        } else {
            SkUNREACHABLE;
        }
    }
}

void add_gradient_postamble(const GradientShaderBlocks::GradientData& gradData,
                            int bufferOffset,
                            PipelineDataGatherer* gatherer) {
    constexpr int kInternalStopLimit = GradientShaderBlocks::GradientData::kNumInternalStorageStops;
    bool inputPremul = static_cast<bool>(gradData.fInterpolation.fInPremul);
    if (gradData.fNumStops > kInternalStopLimit) {
        gatherer->write(gradData.fNumStops);
        if (gradData.fUseStorageBuffer) {
            gatherer->write(bufferOffset);
        }
    }
    gatherer->write(static_cast<int>(gradData.fTM));
    gatherer->write(static_cast<int>(gradData.fInterpolation.fColorSpace));
    gatherer->write(static_cast<int>(inputPremul));
}

void add_linear_gradient_uniform_data(const KeyContext& keyContext,
                                      BuiltInCodeSnippetID codeSnippetID,
                                      const GradientShaderBlocks::GradientData& gradData,
                                      int bufferOffset) {
    BEGIN_WRITE_UNIFORMS(keyContext, codeSnippetID)
    add_gradient_preamble(gradData, keyContext.pipelineDataGatherer());
    add_gradient_postamble(gradData, bufferOffset, keyContext.pipelineDataGatherer());
}

void add_radial_gradient_uniform_data(const KeyContext& keyContext,
                                      BuiltInCodeSnippetID codeSnippetID,
                                      const GradientShaderBlocks::GradientData& gradData,
                                      int bufferOffset) {
    BEGIN_WRITE_UNIFORMS(keyContext, codeSnippetID)
    add_gradient_preamble(gradData, keyContext.pipelineDataGatherer());
    add_gradient_postamble(gradData, bufferOffset, keyContext.pipelineDataGatherer());
}

void add_sweep_gradient_uniform_data(const KeyContext& keyContext,
                                     BuiltInCodeSnippetID codeSnippetID,
                                     const GradientShaderBlocks::GradientData& gradData,
                                     int bufferOffset) {
    BEGIN_WRITE_UNIFORMS(keyContext, codeSnippetID)
    add_gradient_preamble(gradData, keyContext.pipelineDataGatherer());
    keyContext.pipelineDataGatherer()->write(gradData.fBias);
    keyContext.pipelineDataGatherer()->write(gradData.fScale);
    add_gradient_postamble(gradData, bufferOffset, keyContext.pipelineDataGatherer());
}

void add_conical_gradient_uniform_data(const KeyContext& keyContext,
                                       BuiltInCodeSnippetID codeSnippetID,
                                       const GradientShaderBlocks::GradientData& gradData,
                                       int bufferOffset) {
    BEGIN_WRITE_UNIFORMS(keyContext, codeSnippetID)
    float dRadius = 0.f, a = 0.f, invA = 1.f;
    skia_rs_graphite_shaders_compute_conical_params(
            gradData.fPoints[0].fX, gradData.fPoints[0].fY,
            gradData.fPoints[1].fX, gradData.fPoints[1].fY,
            gradData.fRadii[0], gradData.fRadii[1],
            &dRadius, &a, &invA);

    add_gradient_preamble(gradData, keyContext.pipelineDataGatherer());
    keyContext.pipelineDataGatherer()->write(gradData.fRadii[0]);
    keyContext.pipelineDataGatherer()->write(dRadius);
    keyContext.pipelineDataGatherer()->write(a);
    keyContext.pipelineDataGatherer()->write(invA);
    add_gradient_postamble(gradData, bufferOffset, keyContext.pipelineDataGatherer());
}

int write_color_and_offset_bufdata(StorageContext* storageContext,
                                   int numStops,
                                   const SkPMColor4f* colors,
                                   const float* offsets,
                                   const SkGradientBaseShader* shader) {
    auto [dstData, bufferOffset] = storageContext->allocateGradientData(numStops, shader);
    if (dstData) {
        SkASSERT(bufferOffset >= 0);
        skia_rs_graphite_shaders_pack_gradient_buffer(
                reinterpret_cast<const float*>(colors),
                offsets,
                static_cast<size_t>(numStops),
                dstData);
    }
    return bufferOffset;
}

void add_image_uniform_data(const KeyContext& keyContext,
                            const ImageShaderBlock::ImageData& imgData) {
    SkASSERT(!imgData.fSampling.useCubic);
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kImageShader)
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSize.width(), 1.f / imgData.fImgSize.height()));
    keyContext.pipelineDataGatherer()->write(imgData.fSubset);
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.first));
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.second));
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fSampling.filter));
}

void add_clamp_image_uniform_data(const KeyContext& keyContext,
                                  const ImageShaderBlock::ImageData& imgData) {
    SkASSERT(!imgData.fSampling.useCubic);
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kImageShaderClamp)
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSize.width(), 1.f / imgData.fImgSize.height()));

#if defined(SK_LEGACY_LINEAR_INSET)
    constexpr bool kLegacyInset = true;
#else
    constexpr bool kLegacyInset = false;
#endif
    float subIn[4] = {imgData.fSubset.fLeft, imgData.fSubset.fTop,
                      imgData.fSubset.fRight, imgData.fSubset.fBottom};
    float subOut[4] = {};
    skia_rs_graphite_shaders_clamp_subset_inset(
            subIn, static_cast<int32_t>(imgData.fSampling.filter), kLegacyInset, subOut);
    keyContext.pipelineDataGatherer()->write(
            SkRect::MakeLTRB(subOut[0], subOut[1], subOut[2], subOut[3]));
}

void add_cubic_image_uniform_data(const KeyContext& keyContext,
                                  const ImageShaderBlock::ImageData& imgData) {
    SkASSERT(imgData.fSampling.useCubic);
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kCubicImageShader)
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSize.width(), 1.f / imgData.fImgSize.height()));
    keyContext.pipelineDataGatherer()->write(imgData.fSubset);
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.first));
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.second));
    const SkCubicResampler& cubic = imgData.fSampling.cubic;
    keyContext.pipelineDataGatherer()->writeHalf(
            SkImageShader::CubicResamplerMatrix(cubic.B, cubic.C));
}

void add_sampler_data_to_key(const KeyContext& keyContext, const SamplerDesc& samplerDesc) {
    if (samplerDesc.isImmutable()) {
        keyContext.paintParamsKeyBuilder()->addData(samplerDesc.asSpan());
    } else {
        keyContext.paintParamsKeyBuilder()->addData({});
    }
}

void add_yuv_image_uniform_data(const KeyContext& keyContext,
                                const YUVImageShaderBlock::ImageData& imgData) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kYUVImageShader)
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSize.width(), 1.f / imgData.fImgSize.height()));
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSizeUV.width(), 1.f / imgData.fImgSizeUV.height()));
    keyContext.pipelineDataGatherer()->write(imgData.fSubset);
    keyContext.pipelineDataGatherer()->write(imgData.fLinearFilterUVInset);
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.first));
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.second));
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fSampling.filter));
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fSamplingUV.filter));
    for (int i = 0; i < 4; ++i) {
        keyContext.pipelineDataGatherer()->writeHalf(SK_UNSAFE_TODO(imgData.fChannelSelect[i]));
    }
    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBMatrix);
    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBTranslate);
}

void add_packed_yuv_image_uniform_data(const KeyContext& keyContext,
                                       const YUVImageShaderBlock::ImageData& imgData) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kPackedYUVImageShader)
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSize.width(), 1.f / imgData.fImgSize.height()));
    keyContext.pipelineDataGatherer()->write(imgData.fSubset);
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.first));
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.second));
    for (int i = 0; i < 3; ++i) {
        keyContext.pipelineDataGatherer()->writeHalf(SK_UNSAFE_TODO(imgData.fChannelSelect[i]));
    }
    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBMatrix);
    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBTranslate);
}

void add_cubic_yuv_image_uniform_data(const KeyContext& keyContext,
                                      const YUVImageShaderBlock::ImageData& imgData) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kCubicYUVImageShader)
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSize.width(), 1.f / imgData.fImgSize.height()));
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSizeUV.width(), 1.f / imgData.fImgSizeUV.height()));
    keyContext.pipelineDataGatherer()->write(imgData.fSubset);
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.first));
    keyContext.pipelineDataGatherer()->write(SkTo<int>(imgData.fTileModes.second));
    const SkCubicResampler& cubic = imgData.fSampling.cubic;
    keyContext.pipelineDataGatherer()->writeHalf(
            SkImageShader::CubicResamplerMatrix(cubic.B, cubic.C));
    for (int i = 0; i < 4; ++i) {
        keyContext.pipelineDataGatherer()->writeHalf(SK_UNSAFE_TODO(imgData.fChannelSelect[i]));
    }
    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBMatrix);
    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBTranslate);
}

void add_hw_yuv_image_uniform_data(const KeyContext& keyContext,
                                   const YUVImageShaderBlock::ImageData& imgData) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kHWYUVImageShader)
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSize.width(), 1.f / imgData.fImgSize.height()));
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSizeUV.width(), 1.f / imgData.fImgSizeUV.height()));
    keyContext.pipelineDataGatherer()->write(imgData.fSubset);

    float sub[4] = {imgData.fSubset.fLeft, imgData.fSubset.fTop,
                    imgData.fSubset.fRight, imgData.fSubset.fBottom};
    SkPoint linearFilterUVInset;
    skia_rs_graphite_shaders_encode_hw_yuv_inset(
            imgData.fLinearFilterUVInset.fX,
            imgData.fLinearFilterUVInset.fY,
            static_cast<int32_t>(imgData.fSampling.filter),
            sub,
            imgData.fImgSize.width(),
            imgData.fImgSize.height(),
            imgData.fImgSizeUV.width(),
            imgData.fImgSizeUV.height(),
            &linearFilterUVInset.fX,
            &linearFilterUVInset.fY);
    keyContext.pipelineDataGatherer()->write(linearFilterUVInset);

    for (int i = 0; i < 4; ++i) {
        keyContext.pipelineDataGatherer()->writeHalf(SK_UNSAFE_TODO(imgData.fChannelSelect[i]));
    }
    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBMatrix);
    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBTranslate);
}

void add_hw_yuv_no_swizzle_image_uniform_data(const KeyContext& keyContext,
                                              const YUVImageShaderBlock::ImageData& imgData) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kHWYUVNoSwizzleImageShader)
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSize.width(), 1.f / imgData.fImgSize.height()));
    keyContext.pipelineDataGatherer()->write(
            SkSize::Make(1.f / imgData.fImgSizeUV.width(), 1.f / imgData.fImgSizeUV.height()));
    keyContext.pipelineDataGatherer()->write(imgData.fSubset);

    float sub[4] = {imgData.fSubset.fLeft, imgData.fSubset.fTop,
                    imgData.fSubset.fRight, imgData.fSubset.fBottom};
    SkPoint linearFilterUVInset;
    skia_rs_graphite_shaders_encode_hw_yuv_inset(
            imgData.fLinearFilterUVInset.fX,
            imgData.fLinearFilterUVInset.fY,
            static_cast<int32_t>(imgData.fSampling.filter),
            sub,
            imgData.fImgSize.width(),
            imgData.fImgSize.height(),
            imgData.fImgSizeUV.width(),
            imgData.fImgSizeUV.height(),
            &linearFilterUVInset.fX,
            &linearFilterUVInset.fY);
    keyContext.pipelineDataGatherer()->write(linearFilterUVInset);

    keyContext.pipelineDataGatherer()->writeHalf(imgData.fYUVtoRGBMatrix);
    SkV4 yuvToRGBXlateAlphaParam = {imgData.fYUVtoRGBTranslate.fX,
                                    imgData.fYUVtoRGBTranslate.fY,
                                    imgData.fYUVtoRGBTranslate.fZ,
                                    imgData.fAlphaParam};
    keyContext.pipelineDataGatherer()->writeHalf(yuvToRGBXlateAlphaParam);
}

bool no_yuv_swizzle(const YUVImageShaderBlock::ImageData& imgData) {
    return imgData.fChannelSelect[0].x == 1 && imgData.fChannelSelect[1].x == 1 &&
           imgData.fChannelSelect[2].x == 1 && imgData.fChannelSelect[3].x == 1;
}

void add_coord_normalize_uniform_data(const KeyContext& keyContext,
                                      const CoordNormalizeShaderBlock::CoordNormalizeData& data) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kCoordNormalizeShader)
    keyContext.pipelineDataGatherer()->write(data.fInvDimensions);
}

void add_coordclamp_uniform_data(const KeyContext& keyContext,
                                 const CoordClampShaderBlock::CoordClampData& clampData) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kCoordClampShader)
    keyContext.pipelineDataGatherer()->write(clampData.fSubset);
}

void add_dither_uniform_data(const KeyContext& keyContext,
                             const DitherShaderBlock::DitherData& ditherData) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kDitherShader)
    keyContext.pipelineDataGatherer()->writeHalf(ditherData.fRange);
}

void add_perlin_noise_uniform_data(const KeyContext& keyContext,
                                   const PerlinNoiseShaderBlock::PerlinNoiseData& noiseData) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kPerlinNoiseShader)
    auto gatherer = keyContext.pipelineDataGatherer();
    gatherer->write(noiseData.fBaseFrequency);
    gatherer->write(noiseData.fStitchData);
    gatherer->write(static_cast<int>(noiseData.fType));
    gatherer->write(noiseData.fNumOctaves);
    gatherer->write(static_cast<int>(noiseData.stitching()));

    static const std::pair<SkTileMode, SkTileMode> kRepeatXTileModes = {SkTileMode::kRepeat,
                                                                        SkTileMode::kClamp};
    gatherer->add(noiseData.fPermutationsProxy, {SkFilterMode::kNearest, kRepeatXTileModes});
    gatherer->add(noiseData.fNoiseProxy, {SkFilterMode::kNearest, kRepeatXTileModes});
}

void add_matrix_colorfilter_uniform_data(
        const KeyContext& keyContext,
        const MatrixColorFilterBlock::MatrixColorFilterData& data) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kMatrixColorFilter)
    auto gatherer = keyContext.pipelineDataGatherer();
    gatherer->writeHalf(data.fMatrix);
    gatherer->writeHalf(data.fTranslate);
    if (data.fClamp) {
        gatherer->writeHalf(SkV2{0.f, 1.f});
    } else {
        static constexpr float kUnclamped = 65504.f;
        gatherer->writeHalf(SkV2{-kUnclamped, kUnclamped});
    }
}

void add_hsl_matrix_colorfilter_uniform_data(
        const KeyContext& keyContext,
        const MatrixColorFilterBlock::MatrixColorFilterData& data) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kHSLMatrixColorFilter)
    auto gatherer = keyContext.pipelineDataGatherer();
    gatherer->writeHalf(data.fMatrix);
    gatherer->writeHalf(data.fTranslate);
}

void add_table_colorfilter_uniform_data(const KeyContext& keyContext,
                                        const TableColorFilterBlock::TableColorFilterData& data) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kTableColorFilter)
    keyContext.pipelineDataGatherer()->add(
            data.fTextureProxy, {SkFilterMode::kNearest, SkTileMode::kClamp});
}

void add_analytic_clip_data(const KeyContext& keyContext, const AnalyticClip& clip) {
    keyContext.pipelineDataGatherer()->write(clip.fXform);
    keyContext.pipelineDataGatherer()->write(clip.fBounds);

    float radiiIn[4] = {clip.fRadii.x, clip.fRadii.y, clip.fRadii.z, clip.fRadii.w};
    float radiiOut[4] = {};
    skia_rs_graphite_shaders_encode_analytic_clip_radii(radiiIn, clip.fInverted, radiiOut);
    keyContext.pipelineDataGatherer()->write(
            SkV4{radiiOut[0], radiiOut[1], radiiOut[2], radiiOut[3]});
}

void add_atlas_clip_data(const KeyContext& keyContext, const AtlasClip& atlasClip) {
    SkASSERT(atlasClip.fAtlasTexture);
    int32_t mb[4] = {atlasClip.fMaskBounds.left(), atlasClip.fMaskBounds.top(),
                     atlasClip.fMaskBounds.right(), atlasClip.fMaskBounds.bottom()};
    int32_t op[2] = {atlasClip.fOutPos.x(), atlasClip.fOutPos.y()};
    int32_t ad[2] = {atlasClip.fAtlasTexture->dimensions().width(),
                     atlasClip.fAtlasTexture->dimensions().height()};
    float b[4] = {}, off[2] = {}, inv[2] = {};
    skia_rs_graphite_shaders_compute_atlas_clip(mb, op, ad, b, off, inv);

    keyContext.pipelineDataGatherer()->write(SkRect::MakeLTRB(b[0], b[1], b[2], b[3]));
    keyContext.pipelineDataGatherer()->write(SkPoint::Make(off[0], off[1]));
    keyContext.pipelineDataGatherer()->write(SkSize::Make(inv[0], inv[1]));
}

static bool skdata_matches(const SkData* a, const SkData* b) {
    return a ? a->equals(b) : (a == b);
}

static void gather_runtime_effect_uniforms(const KeyContext& /*keyContext*/,
                                           const SkRuntimeEffect* effect,
                                           SkSpan<const Uniform> graphiteUniforms,
                                           const SkData* uniformData,
                                           PipelineDataGatherer* gatherer) {
    if (!uniformData) {
        return;
    }
    SkDEBUGCODE(UniformExpectationsValidator uev(gatherer, graphiteUniforms);)
    SkSpan<const SkRuntimeEffect::Uniform> rtsUniforms = effect->uniforms();
    if (!rtsUniforms.empty() && uniformData) {
        const uint8_t* uniformBase = uniformData->bytes();
        for (size_t index = 0; index < rtsUniforms.size(); ++index) {
            const Uniform& uniform = graphiteUniforms[index];
            const uint8_t* uniformPtr = SK_UNSAFE_TODO(uniformBase + rtsUniforms[index].offset);
            gatherer->write(uniform, uniformPtr);
        }
    }
}

void add_to_key(const KeyContext& keyContext, const SkBlendModeBlender* blender) {
    SkASSERT(blender);
    AddBlendMode(keyContext, blender->mode());
}

void add_children_to_key(const KeyContext& keyContext,
                         SkSpan<const SkRuntimeEffect::ChildPtr> children,
                         const SkRuntimeEffect* effect) {
    SkSpan<const SkRuntimeEffect::Child> childInfo = effect->children();
    SkASSERT(children.size() == childInfo.size());
    using ChildType = SkRuntimeEffect::ChildType;

    for (size_t index = 0; index < children.size(); ++index) {
        const SkRuntimeEffect::ChildPtr& child = children[index];
        KeyContext childContext = keyContext.forRuntimeEffect(effect, index);

        std::optional<ChildType> type = child.type();
        if (type == ChildType::kShader) {
            AddToKey(childContext, child.shader());
        } else if (type == ChildType::kColorFilter) {
            AddToKey(childContext, child.colorFilter());
        } else if (type == ChildType::kBlender) {
            AddToKey(childContext, child.blender());
        } else {
            switch (childInfo[index].type) {
                case ChildType::kShader:
                    SolidColorShaderBlock::AddBlock(childContext, SK_PMColor4fTRANSPARENT);
                    break;
                case ChildType::kColorFilter:
                    keyContext.paintParamsKeyBuilder()->addBlock(
                            BuiltInCodeSnippetID::kPriorOutput);
                    break;
                case ChildType::kBlender:
                    AddFixedBlendMode(childContext, SkBlendMode::kSrcOver);
                    break;
            }
        }
    }

    RuntimeEffectBlock::HandleIntrinsics(keyContext, effect);
}

void add_to_key(const KeyContext& keyContext, const SkRuntimeBlender* blender) {
    SkASSERT(blender);
    sk_sp<SkRuntimeEffect> effect = blender->effect();
    SkASSERT(effect);
    sk_sp<const SkData> uniforms = SkRuntimeEffectPriv::TransformUniforms(
            effect->uniforms(), blender->uniforms(), keyContext.dstColorInfo().colorSpace());
    SkASSERT(uniforms);

    if (!RuntimeEffectBlock::BeginBlock(keyContext, {effect, std::move(uniforms)})) {
        RuntimeEffectBlock::AddNoOpEffect(keyContext, effect.get());
        return;
    }
    add_children_to_key(keyContext, blender->children(), effect.get());
    keyContext.paintParamsKeyBuilder()->endBlock();
}

SkPMColor4f map_color(const SkColor4f& c,
                      SkColorSpace* src,
                      SkColorSpace* dst,
                      SkAlphaType dstAlphaType) {
    SkPMColor4f color = {c.fR, c.fG, c.fB, c.fA};
    SkColorSpaceXformSteps(src, kUnpremul_SkAlphaType, dst, dstAlphaType).apply(color.vec());
    return color;
}

void add_to_key(const KeyContext& keyContext, const SkBlendModeColorFilter* filter) {
    SkASSERT(filter);
    SkPMColor4f color = map_color(filter->color(), sk_srgb_singleton(),
                                  keyContext.dstColorInfo().colorSpace(),
                                  keyContext.dstColorInfo().alphaType());
    AddBlendModeColorFilter(keyContext, filter->mode(), color);
}

void add_to_key(const KeyContext& keyContext, const SkColorSpaceXformColorFilter* filter) {
    SkASSERT(filter);
    constexpr SkAlphaType kAlphaType = kPremul_SkAlphaType;
    ColorSpaceTransformBlock::ColorSpaceTransformData csData(
            filter->src().get(), kAlphaType, filter->dst().get(), kAlphaType);
    ColorSpaceTransformBlock::AddBlock(keyContext, csData);
}

void add_to_key(const KeyContext& keyContext, const SkComposeColorFilter* filter) {
    SkASSERT(filter);
    Compose(keyContext,
            [&]() { AddToKey(keyContext, filter->inner().get()); },
            [&]() { AddToKey(keyContext, filter->outer().get()); });
}

void add_to_key(const KeyContext& keyContext, const SkGaussianColorFilter*) {
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kGaussianColorFilter);
}

void add_to_key(const KeyContext& keyContext, const SkMatrixColorFilter* filter) {
    SkASSERT(filter);
    bool inHSLA = filter->domain() == SkMatrixColorFilter::Domain::kHSLA;
    bool clamp = filter->clamp() == SkMatrixColorFilter::Clamp::kYes;
    MatrixColorFilterBlock::MatrixColorFilterData matrixCFData(filter->matrix(), inHSLA, clamp);
    MatrixColorFilterBlock::AddBlock(keyContext, matrixCFData);
}

void add_to_key(const KeyContext& keyContext, const SkRuntimeColorFilter* filter) {
    SkASSERT(filter);
    sk_sp<SkRuntimeEffect> effect = filter->effect();
    sk_sp<const SkData> uniforms = SkRuntimeEffectPriv::TransformUniforms(
            effect->uniforms(), filter->uniforms(), keyContext.dstColorInfo().colorSpace());
    SkASSERT(uniforms);

    if (!RuntimeEffectBlock::BeginBlock(keyContext, {effect, std::move(uniforms)})) {
        RuntimeEffectBlock::AddNoOpEffect(keyContext, effect.get());
        return;
    }
    add_children_to_key(keyContext, filter->children(), effect.get());
    keyContext.paintParamsKeyBuilder()->endBlock();
}

void add_to_key(const KeyContext& keyContext, const SkTableColorFilter* filter) {
    SkASSERT(filter);
    sk_sp<TextureProxy> proxy = RecorderPriv::CreateCachedProxy(
            keyContext.recorder(), filter->bitmap(), "TableColorFilterTexture");
    if (!proxy) {
        SKIA_LOG_W("Couldn't create TableColorFilter's table");
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
        return;
    }
    TableColorFilterBlock::TableColorFilterData data(std::move(proxy));
    TableColorFilterBlock::AddBlock(keyContext, data);
}

void add_to_key(const KeyContext& keyContext, const SkWorkingFormatColorFilter* filter) {
    SkASSERT(filter);
    const SkColorInfo& dstInfo = keyContext.dstColorInfo();
    const SkAlphaType dstAT = dstInfo.alphaType();
    sk_sp<SkColorSpace> dstCS = dstInfo.refColorSpace();
    if (!dstCS) {
        dstCS = SkColorSpace::MakeSRGB();
    }

    KeyContext csOptimize{keyContext, KeyGenFlags::kSpecializeColorSpaceXform};
    SkAlphaType workingAT;
    sk_sp<SkColorSpace> workingCS = filter->workingFormat(dstCS, &workingAT);
    KeyContext workingContext =
            csOptimize.withColorInfo({dstInfo.colorType(), workingAT, workingCS});

    Compose(csOptimize,
            [&]() {
                Compose(csOptimize,
                        [&]() {
                            ColorSpaceTransformBlock::ColorSpaceTransformData data1(
                                    dstCS.get(), dstAT, workingCS.get(), workingAT);
                            ColorSpaceTransformBlock::AddBlock(csOptimize, data1);
                        },
                        [&]() { AddToKey(workingContext, filter->child().get()); });
            },
            [&]() {
                ColorSpaceTransformBlock::ColorSpaceTransformData data2(
                        workingCS.get(), workingAT, dstCS.get(), dstAT);
                ColorSpaceTransformBlock::AddBlock(csOptimize, data2);
            });
}

void add_to_key(const KeyContext& keyContext, const SkBlendShader* shader) {
    SkASSERT(shader);
    Blend(keyContext,
          [&]() { AddBlendMode(keyContext, shader->mode()); },
          [&]() { AddToKey(keyContext, shader->src().get()); },
          [&]() { AddToKey(keyContext, shader->dst().get()); });
}

template <typename AddInnerToKeyT>
void add_local_matrix_to_key(const KeyContext& keyContext,
                             const SkMatrix& localMatrix,
                             const SkMatrix& postInverseMatrix,
                             AddInnerToKeyT addInnerToKey) {
    auto lmInverse = localMatrix.invert();
    if (!lmInverse) {
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }
    lmInverse->postConcat(postInverseMatrix);
    LocalMatrixShaderBlock::BeginBlock(
            keyContext, LocalMatrixShaderBlock::LMShaderData(*lmInverse));
    KeyContextWithLocalMatrix lmContext(keyContext, localMatrix);
    addInnerToKey(lmContext);
    keyContext.paintParamsKeyBuilder()->endBlock();
}

void add_to_key(const KeyContext& keyContext, const SkCTMShader* shader) {
    add_local_matrix_to_key(keyContext, shader->ctm(), SkMatrix::I(),
                            [&](const KeyContext& childCtx) {
                                AddToKey(childCtx, shader->proxyShader().get());
                            });
}

void add_to_key(const KeyContext& keyContext, const SkColorShader* shader) {
    SkASSERT(shader);
    SkPMColor4f color = map_color(shader->color(), sk_srgb_singleton(),
                                  keyContext.dstColorInfo().colorSpace(),
                                  keyContext.dstColorInfo().alphaType());
    SolidColorShaderBlock::AddBlock(keyContext, color);
}

void add_to_key(const KeyContext& keyContext, const SkColorFilterShader* shader) {
    SkASSERT(shader);
    Compose(keyContext,
            [&]() { AddToKey(keyContext, shader->shader().get()); },
            [&]() { AddToKey(keyContext, shader->filter().get()); });
}

void add_to_key(const KeyContext& keyContext, const SkCoordClampShader* shader) {
    SkASSERT(shader);
    CoordClampShaderBlock::CoordClampData data(shader->subset());
    CoordClampShaderBlock::BeginBlock(keyContext, data);
    AddToKey(keyContext.withExtraFlags(KeyGenFlags::kDisableSamplingOptimization),
             shader->shader().get());
    keyContext.paintParamsKeyBuilder()->endBlock();
}

void add_to_key(const KeyContext& keyContext, const SkEmptyShader*) {
    keyContext.paintParamsKeyBuilder()->addErrorBlock();
}

void add_yuv_image_to_key(const KeyContext& keyContext,
                          const SkImage* imageToDraw,
                          SkRect subset,
                          SkSamplingOptions sampling,
                          SkTileMode tileModeX,
                          SkTileMode tileModeY,
                          bool isRaw) {
    SkASSERT(!imageToDraw->isAlphaOnly());
    const Image_YUVA* yuvaImage = static_cast<const Image_YUVA*>(imageToDraw);
    const SkYUVAInfo& yuvaInfo = yuvaImage->yuvaInfo();
    SkASSERT(yuvaInfo.sitingX() == SkYUVAInfo::Siting::kCentered);
    SkASSERT(yuvaInfo.sitingY() == SkYUVAInfo::Siting::kCentered);

    YUVImageShaderBlock::ImageData imgData(
            sampling, tileModeX, tileModeY, imageToDraw->dimensions(), subset);
#if defined(SK_ENABLE_YUVA_PACKED_422)
    imgData.fPacked = yuvaInfo.planeConfig() == SkYUVAInfo::PlaneConfig::kYUYV;
#endif
    if (imgData.fPacked) {
        imgData.fSampling = SkSamplingOptions(SkFilterMode::kNearest, SkMipmapMode::kNone);
        imgData.fSamplingUV = imgData.fSampling;
        imgData.fImgSize = yuvaImage->proxyView(SkYUVAInfo::kY).dimensions();
        imgData.fSubset = yuvaInfo.inverseOriginMatrix().mapRect(imgData.fSubset);
        if (SkEncodedOriginSwapsWidthHeight(yuvaInfo.origin())) {
            std::swap(imgData.fTileModes.first, imgData.fTileModes.second);
        }
    }
    for (int locIndex = 0; locIndex < SkYUVAInfo::kYUVAChannelCount; ++locIndex) {
        const TextureProxyView& view = yuvaImage->proxyView(locIndex);
        if (view) {
            SK_UNSAFE_TODO(imgData.fTextureProxies[locIndex]) = view.refProxy();
            switch (view.swizzle()[0]) {
                case 'r': SK_UNSAFE_TODO(imgData.fChannelSelect[locIndex]) = {1.f, 0.f, 0.f, 0.f}; break;
                case 'g': SK_UNSAFE_TODO(imgData.fChannelSelect[locIndex]) = {0.f, 1.f, 0.f, 0.f}; break;
                case 'b': SK_UNSAFE_TODO(imgData.fChannelSelect[locIndex]) = {0.f, 0.f, 1.f, 0.f}; break;
                case 'a': SK_UNSAFE_TODO(imgData.fChannelSelect[locIndex]) = {0.f, 0.f, 0.f, 1.f}; break;
                default:
                    SK_UNSAFE_TODO(imgData.fChannelSelect[locIndex]) = {0.f, 0.f, 0.f, 0.f};
                    SkDEBUGFAILF("Unexpected swizzle for YUVA data: %c in %s",
                                 view.swizzle()[0], view.swizzle().asString().c_str());
                    break;
            }
        } else {
            SkASSERT(locIndex == 3);
            SK_UNSAFE_TODO(imgData.fTextureProxies[locIndex]) =
                    yuvaImage->proxyView(SkYUVAInfo::kY).refProxy();
            SK_UNSAFE_TODO(imgData.fChannelSelect[locIndex]) = {1.f, 1.f, 1.f, 1.f};
            imgData.fAlphaParam = 1;
        }
    }

#if defined(SK_LEGACY_LINEAR_INSET)
    constexpr bool kLegacyInset = true;
    static constexpr float kLinearInset = 0.5f;
#else
    constexpr bool kLegacyInset = false;
    static constexpr float kLinearInset = skgpu::kLinearInset;
#endif

    auto [ssx, ssy] = yuvaImage->uvSubsampleFactors();
    if (ssx > 1 || ssy > 1) {
        const TextureProxyView& view = yuvaImage->proxyView(SkYUVAInfo::kU);
        imgData.fImgSizeUV = {view.dimensions().width() * ssx, view.dimensions().height() * ssy};
        if (imgData.fSampling.filter == SkFilterMode::kNearest &&
            keyContext.caps()->isTexturable(view.proxy()->textureInfo())) {
            imgData.fSamplingUV =
                    SkSamplingOptions(SkFilterMode::kLinear, imgData.fSampling.mipmap);
            imgData.fLinearFilterUVInset.fX = kLinearInset;
            imgData.fLinearFilterUVInset.fY = kLinearInset;
        } else if (imgData.fSampling.filter == SkFilterMode::kLinear) {
            float sub[4] = {imgData.fSubset.fLeft, imgData.fSubset.fTop,
                            imgData.fSubset.fRight, imgData.fSubset.fBottom};
            skia_rs_graphite_shaders_yuv_subsample_linear_inset(
                    sub, ssx, ssy, kLegacyInset,
                    &imgData.fLinearFilterUVInset.fX,
                    &imgData.fLinearFilterUVInset.fY);
        }
    }

    float yuvM[20];
    SkColorMatrix_YUV2RGB(yuvaInfo.yuvColorSpace(), yuvM);
    SkASSERT(yuvM[3] == 0 && yuvM[8] == 0 && yuvM[13] == 0 && yuvM[18] == 1);
    SkASSERT(yuvM[15] == 0 && yuvM[16] == 0 && yuvM[17] == 0 && yuvM[19] == 0);
    imgData.fYUVtoRGBMatrix.setAll(yuvM[0], yuvM[1], yuvM[2],
                                   yuvM[5], yuvM[6], yuvM[7],
                                   yuvM[10], yuvM[11], yuvM[12]);
    imgData.fYUVtoRGBTranslate = {yuvM[4], yuvM[9], yuvM[14]};

    SkColorSpaceXformSteps steps;
    SkAlphaType srcAT = imageToDraw->alphaType() == kPremul_SkAlphaType
                                ? kUnpremul_SkAlphaType
                                : imageToDraw->alphaType();
    if (isRaw) {
        steps = SkColorSpaceXformSteps(imageToDraw->colorSpace(), srcAT,
                                       imageToDraw->colorSpace(), imageToDraw->alphaType());
    } else {
        SkAlphaType dstAT = keyContext.dstColorInfo().alphaType();
        if (dstAT == kOpaque_SkAlphaType && srcAT == kUnpremul_SkAlphaType) {
            dstAT = kPremul_SkAlphaType;
        }
        steps = SkColorSpaceXformSteps(imageToDraw->colorSpace(), srcAT,
                                       keyContext.dstColorInfo().colorSpace(), dstAT);
    }
    ColorSpaceTransformBlock::ColorSpaceTransformData data(steps);

    Compose(keyContext,
            [&]() { YUVImageShaderBlock::AddBlock(keyContext, imgData); },
            [&]() { ColorSpaceTransformBlock::AddBlock(keyContext, data); });
}

void add_image_to_key(const KeyContext& keyContext,
                      const SkImage* image,
                      SkRect subset,
                      SkSamplingOptions sampling,
                      SkTileMode tileModeX,
                      SkTileMode tileModeY,
                      bool isRaw) {
    auto [imageToDraw, newSampling] = GetGraphiteBacked(keyContext.recorder(), image, sampling);
    if (!imageToDraw) {
        SKIA_LOG_W("Couldn't convert SkImage to a Graphite-backed representation");
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }

    SkASSERT(as_IB(imageToDraw)->isGraphiteBacked());
    SkASSERT(keyContext.drawContext());
    static_cast<Image_Base*>(imageToDraw.get())
            ->notifyInUse(keyContext.recorder(), keyContext.drawContext());

    bool samplingHasNoEffect = false;
    if (!(keyContext.flags() & KeyGenFlags::kDisableSamplingOptimization || newSampling.useCubic)) {
        SkMatrix totalM = keyContext.local2Dev().asM33();
        if (keyContext.localMatrix()) {
            totalM.preConcat(*keyContext.localMatrix());
        }
        totalM.normalizePerspective();

        if (SkMatrixPriv::IsPrecisePixelAlignedTranslation(totalM)) {
            samplingHasNoEffect = true;
            newSampling = SkFilterMode::kNearest;
        }

        if (samplingHasNoEffect && !keyContext.clipDrawBounds().isEmpty()) {
            SkRect localDrawBounds = keyContext.clipDrawBounds();
            localDrawBounds.offset(-totalM.getTranslateX(), -totalM.getTranslateY());
            if (subset.contains(localDrawBounds)) {
                subset = SkRect::Make(imageToDraw->dimensions());
            }
        }
    }

    if (as_IB(imageToDraw)->isYUVA()) {
        return add_yuv_image_to_key(keyContext, imageToDraw.get(), subset, newSampling,
                                    tileModeX, tileModeY, isRaw);
    }

    auto view = AsView(imageToDraw.get());
    SkASSERT(newSampling.mipmap == SkMipmapMode::kNone || view.mipmapped() == Mipmapped::kYes);

    if (view.origin() == Origin::kBottomLeft) {
        const float top = subset.fTop;
        subset.fTop = view.height() - subset.fBottom;
        subset.fBottom = view.height() - top;
    }

    ImageShaderBlock::ImageData imgData(
            newSampling, tileModeX, tileModeY, view.proxy()->dimensions(), subset);
    imgData.fTextureProxy = view.refProxy();
    skgpu::Swizzle readSwizzle = view.swizzle();
    ColorSpaceTransformBlock::ColorSpaceTransformData colorXformData(readSwizzle);
    colorXformData.fIsAlphaOnly = imageToDraw->isAlphaOnly();

    if (!isRaw) {
        colorXformData.fSteps = SkColorSpaceXformSteps(imageToDraw->colorSpace(),
                                                       imageToDraw->alphaType(),
                                                       keyContext.dstColorInfo().colorSpace(),
                                                       keyContext.dstColorInfo().alphaType());

        if (imageToDraw->isAlphaOnly() &&
            !(keyContext.flags() & KeyGenFlags::kDisableAlphaOnlyImageColorization)) {
            Blend(keyContext,
                  [&]() { AddFixedBlendMode(keyContext, SkBlendMode::kDstIn); },
                  [&]() {
                      Compose(keyContext,
                              [&]() { ImageShaderBlock::AddBlock(keyContext, imgData); },
                              [&]() {
                                  ColorSpaceTransformBlock::AddBlock(keyContext, colorXformData);
                              });
                  },
                  [&]() { RGBPaintColorBlock::AddBlock(keyContext); });
            return;
        }
    }

    Compose(keyContext,
            [&]() { ImageShaderBlock::AddBlock(keyContext, imgData); },
            [&]() { ColorSpaceTransformBlock::AddBlock(keyContext, colorXformData); });
}

void add_to_key(const KeyContext& keyContext, const SkImageShader* shader) {
    SkASSERT(shader);
    add_image_to_key(keyContext, shader->image().get(), shader->subset(), shader->sampling(),
                     shader->tileModeX(), shader->tileModeY(), shader->isRaw());
}

SkMatrix get_image_origin_matrix(const SkImage* image) {
    SkASSERT(image);
    const auto* imgBase = as_IB(image);
    if (imgBase->isGraphiteBacked()) {
        if (imgBase->isYUVA()) {
            auto imgYUVA = static_cast<const Image_YUVA*>(imgBase);
            return imgYUVA->yuvaInfo().inverseOriginMatrix();
        } else {
            const auto& view = static_cast<const Image*>(imgBase)->textureProxyView();
            if (view.origin() == Origin::kBottomLeft) {
                return SkMatrix::ScaleTranslate(1.f, -1.f, 0.f, view.height());
            }
        }
    }
    return SkMatrix::I();
}

SkMatrix get_gradient_matrix(const SkGradientBaseShader* gradShader) {
    if (gradShader->asGradient() == SkShaderBase::GradientType::kConical) {
        auto conicalShader = static_cast<const SkConicalGradient*>(gradShader);
        if (conicalShader->getType() == SkConicalGradient::Type::kRadial) {
            SkMatrix conicalMatrix = SkMatrix::Translate(-conicalShader->getStartCenter());
            float scale = sk_ieee_float_divide(1, conicalShader->getDiffRadius());
            conicalMatrix.postScale(scale, scale);
            return conicalMatrix;
        } else {
            auto mx = SkConicalGradient::MapToUnitX(conicalShader->getStartCenter(),
                                                    conicalShader->getEndCenter());
            return *mx;
        }
    }
    return gradShader->getGradientMatrix();
}

void add_to_key(const KeyContext& keyContext, const SkLocalMatrixShader* shader) {
    SkASSERT(shader);
    SkShaderBase* wrappedShaderBase = as_SB(shader->wrappedShader().get());
    SkMatrix xtraMatrix = SkMatrix::I();
    if (wrappedShaderBase->type() == SkShaderBase::ShaderType::kImage) {
        auto imgShader = static_cast<const SkImageShader*>(wrappedShaderBase);
        xtraMatrix = get_image_origin_matrix(imgShader->image().get());
    } else if (wrappedShaderBase->type() == SkShaderBase::ShaderType::kGradientBase) {
        auto gradShader = static_cast<const SkGradientBaseShader*>(wrappedShaderBase);
        xtraMatrix = get_gradient_matrix(gradShader);
    }

    add_local_matrix_to_key(keyContext, shader->localMatrix(), xtraMatrix,
                            [&](const KeyContext& childCtx) {
                                AddToKey(childCtx, wrappedShaderBase);
                            });
}

void add_to_key(const KeyContext& keyContext, const SkPerlinNoiseShader* shader) {
    SkASSERT(shader);
    SkASSERT(shader->numOctaves());

    std::unique_ptr<SkPerlinNoiseShader::PaintingData> paintingData = shader->getPaintingData();
    paintingData->generateBitmaps();

    sk_sp<TextureProxy> perm = RecorderPriv::CreateCachedProxy(
            keyContext.recorder(), paintingData->getPermutationsBitmap(), "PerlinNoisePermTable");
    sk_sp<TextureProxy> noise = RecorderPriv::CreateCachedProxy(
            keyContext.recorder(), paintingData->getNoiseBitmap(), "PerlinNoiseNoiseTable");

    if (!perm || !noise) {
        SKIA_LOG_W("Couldn't create tables for PerlinNoiseShader");
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }

    PerlinNoiseShaderBlock::PerlinNoiseData perlinData(
            static_cast<PerlinNoiseShaderBlock::Type>(shader->noiseType()),
            paintingData->fBaseFrequency,
            shader->numOctaves(),
            {paintingData->fStitchDataInit.fWidth, paintingData->fStitchDataInit.fHeight});
    perlinData.fPermutationsProxy = std::move(perm);
    perlinData.fNoiseProxy = std::move(noise);
    PerlinNoiseShaderBlock::AddBlock(keyContext, perlinData);
}

void add_to_key(const KeyContext& keyContext, const SkPictureShader* shader) {
    SkASSERT(shader);
    Recorder* recorder = keyContext.recorder();
    const Caps* caps = recorder->priv().caps();
    SkSurfaceProps props{};

    SkMatrix totalM = keyContext.local2Dev().asM33();
    if (keyContext.localMatrix()) {
        totalM.preConcat(*keyContext.localMatrix());
    }
    auto info = SkPictureShader::CachedImageInfo::Make(shader->tile(),
                                                       totalM,
                                                       keyContext.dstColorInfo().colorType(),
                                                       keyContext.dstColorInfo().colorSpace(),
                                                       caps->maxTextureSize(),
                                                       props);
    if (!info.success) {
        SKIA_LOG_W("Couldn't access PictureShaders' Image info");
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }

    sk_sp<Surface> surface = Surface::Make(recorder, info.imageInfo, "PictureShaderTexture",
                                           Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kExact,
                                           &info.props);
    if (!surface) {
        SKIA_LOG_W("Could not create surface to render PictureShader");
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }

    sk_sp<SkImage> img = info.makeImage(std::move(surface), shader->picture().get());
    if (!img) {
        SKIA_LOG_W("Couldn't create SkImage for PictureShader");
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }

    const auto shaderLM =
            SkMatrix::Scale(1.f / info.tileScale.width(), 1.f / info.tileScale.height());
    sk_sp<SkShader> imgShader = img->makeShader(
            shader->tileModeX(), shader->tileModeY(), SkSamplingOptions(shader->filter()),
            &shaderLM);
    if (!imgShader) {
        SKIA_LOG_W("Couldn't create SkImageShader for PictureShader");
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }
    AddToKey(keyContext, imgShader.get());
}

void add_to_key(const KeyContext& keyContext, const SkRuntimeShader* shader) {
    SkASSERT(shader);
    sk_sp<SkRuntimeEffect> effect = shader->effect();
    sk_sp<const SkData> uniforms = SkRuntimeEffectPriv::TransformUniforms(
            effect->uniforms(),
            shader->uniformData(keyContext.dstColorInfo().colorSpace()),
            keyContext.dstColorInfo().colorSpace());
    SkASSERT(uniforms);

    if (!RuntimeEffectBlock::BeginBlock(keyContext, {effect, std::move(uniforms)})) {
        RuntimeEffectBlock::AddNoOpEffect(keyContext, effect.get());
        return;
    }
    add_children_to_key(keyContext, shader->children(), effect.get());
    keyContext.paintParamsKeyBuilder()->endBlock();
}

void add_to_key(const KeyContext& keyContext, const SkTransformShader*) {
    SKIA_LOG_W("Raster-only SkShader (SkTransformShader) encountered");
    keyContext.paintParamsKeyBuilder()->addErrorBlock();
}

void add_to_key(const KeyContext& keyContext, const SkTriColorShader*) {
    SKIA_LOG_W("Raster-only SkShader (SkTriColorShader) encountered");
    keyContext.paintParamsKeyBuilder()->addErrorBlock();
}

void add_to_key(const KeyContext& keyContext, const SkWorkingColorSpaceShader* shader) {
    SkASSERT(shader);
    const SkColorInfo& dstInfo = keyContext.dstColorInfo();
    const SkAlphaType dstAT = dstInfo.alphaType();
    sk_sp<SkColorSpace> dstCS = dstInfo.refColorSpace();
    if (!dstCS) {
        dstCS = SkColorSpace::MakeSRGB();
    }

    sk_sp<SkColorSpace> inputCS, outputCS;
    SkAlphaType workingAT;
    std::tie(inputCS, outputCS, workingAT) = shader->workingSpace(dstCS, dstAT);

    KeyContext csContext{keyContext, KeyGenFlags::kSpecializeColorSpaceXform};
    KeyContext workingContext = csContext.withColorInfo({dstInfo.colorType(), workingAT, inputCS});

    Compose(csContext,
            [&]() { AddToKey(workingContext, shader->shader().get()); },
            [&]() {
                ColorSpaceTransformBlock::ColorSpaceTransformData data(
                        outputCS.get(), workingAT, dstCS.get(), dstAT);
                ColorSpaceTransformBlock::AddBlock(csContext, data);
            });
}

void make_interpolated_to_dst(const KeyContext& keyContext,
                              const GradientShaderBlocks::GradientData& gradData,
                              const SkGradient::Interpolation& interp,
                              SkColorSpace* intermediateCS) {
    bool inputPremul = skia_rs_graphite_shaders_gradient_intermediate_premul(
            static_cast<int32_t>(interp.fColorSpace), static_cast<bool>(interp.fInPremul));

    const SkColorInfo& dstColorInfo = keyContext.dstColorInfo();
    SkColorSpace* dstColorSpace =
            dstColorInfo.colorSpace() ? dstColorInfo.colorSpace() : sk_srgb_singleton();
    SkAlphaType intermediateAlphaType = inputPremul ? kPremul_SkAlphaType : kUnpremul_SkAlphaType;

    ColorSpaceTransformBlock::ColorSpaceTransformData data(
            intermediateCS, intermediateAlphaType, dstColorSpace, dstColorInfo.alphaType());

    Compose(keyContext,
            [&]() { GradientShaderBlocks::AddBlock(keyContext, gradData); },
            [&]() { ColorSpaceTransformBlock::AddBlock(keyContext, data); });
}

void add_gradient_to_key(const KeyContext& keyContext,
                         const SkGradientBaseShader* shader,
                         SkPoint point0,
                         SkPoint point1,
                         float radius0,
                         float radius1,
                         float bias,
                         float scale) {
    SkColor4fXformer xformedColors(shader, keyContext.dstColorInfo().colorSpace());
    const SkPMColor4f* colors = xformedColors.fColors.begin();
    const float* positions = xformedColors.fPositions;
    const int colorCount = xformedColors.fColors.size();

    sk_sp<TextureProxy> proxy;
    bool gradUsesStorage = keyContext.caps()->storageBufferSupport();
    if (colorCount > GradientShaderBlocks::GradientData::kNumInternalStorageStops &&
        !gradUsesStorage) {
        if (shader->cachedBitmap().empty()) {
            SkBitmap colorsAndOffsetsBitmap =
                    skgpu::CreateGradientColorAndOffsetBitmap(colorCount, colors, positions);
            if (colorsAndOffsetsBitmap.empty()) {
                SKIA_LOG_W("Couldn't create GradientShader's color and offset bitmap");
                keyContext.paintParamsKeyBuilder()->addErrorBlock();
                return;
            }
            shader->setCachedBitmap(colorsAndOffsetsBitmap);
        }
        proxy = RecorderPriv::CreateCachedProxy(
                keyContext.recorder(), shader->cachedBitmap(), "GradientTexture");
        if (!proxy) {
            SKIA_LOG_W("Couldn't create GradientShader's color and offset bitmap proxy");
            keyContext.paintParamsKeyBuilder()->addErrorBlock();
            return;
        }
    }

    GradientShaderBlocks::GradientData data(shader->asGradient(),
                                            point0, point1, radius0, radius1, bias, scale,
                                            shader->getTileMode(),
                                            colorCount, colors, positions, shader,
                                            std::move(proxy), gradUsesStorage,
                                            shader->getInterpolation());
    make_interpolated_to_dst(
            keyContext, data, shader->getInterpolation(), xformedColors.fIntermediateColorSpace.get());
}

void add_gradient_to_key(const KeyContext& keyContext, const SkConicalGradient* shader) {
    SkScalar r0 = shader->getStartRadius();
    SkScalar r1 = shader->getEndRadius();
    if (shader->getType() != SkConicalGradient::Type::kRadial) {
        r0 /= shader->getCenterX1();
        r1 /= shader->getCenterX1();
    } else {
        r0 /= shader->getDiffRadius();
        r1 /= shader->getDiffRadius();
    }
    add_gradient_to_key(keyContext, shader, shader->getStartCenter(), shader->getEndCenter(),
                        r0, r1, 0.0f, 0.0f);
}

void add_gradient_to_key(const KeyContext& keyContext, const SkLinearGradient* shader) {
    add_gradient_to_key(keyContext, shader, shader->start(), shader->end(),
                        0.0f, 0.0f, 0.0f, 0.0f);
}

void add_gradient_to_key(const KeyContext& keyContext, const SkRadialGradient* shader) {
    add_gradient_to_key(keyContext, shader, shader->center(), {0.0f, 0.0f},
                        shader->radius(), 0.0f, 0.0f, 0.0f);
}

void add_gradient_to_key(const KeyContext& keyContext, const SkSweepGradient* shader) {
    add_gradient_to_key(keyContext, shader, shader->center(), {0.0f, 0.0f},
                        0.0f, 0.0f, shader->tBias(), shader->tScale());
}

void add_to_key(const KeyContext& keyContext, const SkGradientBaseShader* shader) {
    SkASSERT(shader);
    switch (shader->asGradient()) {
#define M(type)                                                              \
    case SkShaderBase::GradientType::k##type:                                \
        add_gradient_to_key(keyContext,                                      \
                            static_cast<const Sk##type##Gradient*>(shader)); \
        return;
        SK_ALL_GRADIENTS(M)
#undef M
        case SkShaderBase::GradientType::kNone:
            SkDEBUGFAIL("Gradient shader says its type is none");
            return;
    }
    SkUNREACHABLE;
}

}  // anonymous namespace

// ============================================================================
// Public Block Implementations
// ============================================================================

void SolidColorShaderBlock::AddBlock(const KeyContext& keyContext, const SkPMColor4f& premulColor) {
    add_solid_uniform_data(keyContext, premulColor);
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kSolidColorShader);
}

void RGBPaintColorBlock::AddBlock(const KeyContext& keyContext) {
    add_rgb_paint_color_uniform_data(keyContext);
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kRGBPaintColor);
}

void AlphaOnlyPaintColorBlock::AddBlock(const KeyContext& keyContext) {
    add_alpha_only_paint_color_uniform_data(keyContext);
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kAlphaOnlyPaintColor);
}

GradientShaderBlocks::GradientData::GradientData(SkShaderBase::GradientType type,
                                                 int numStops,
                                                 bool useStorageBuffer)
        : fType(type)
        , fPoints{{0.0f, 0.0f}, {0.0f, 0.0f}}
        , fRadii{0.0f, 0.0f}
        , fBias(0.0f)
        , fScale(0.0f)
        , fTM(SkTileMode::kClamp)
        , fNumStops(numStops)
        , fUseStorageBuffer(useStorageBuffer)
        , fSrcColors(nullptr)
        , fSrcOffsets(nullptr) {
    sk_bzero(fColors, sizeof(fColors));
    sk_bzero(fOffsets, sizeof(fOffsets));
}

GradientShaderBlocks::GradientData::GradientData(SkShaderBase::GradientType type,
                                                 SkPoint point0, SkPoint point1,
                                                 float radius0, float radius1,
                                                 float bias, float scale,
                                                 SkTileMode tm,
                                                 int numStops,
                                                 const SkPMColor4f* colors,
                                                 const float* offsets,
                                                 const SkGradientBaseShader* shader,
                                                 sk_sp<TextureProxy> colorsAndOffsetsProxy,
                                                 bool useStorageBuffer,
                                                 const SkGradient::Interpolation& interp)
        : fType(type)
        , fBias(bias)
        , fScale(scale)
        , fTM(tm)
        , fNumStops(numStops)
        , fUseStorageBuffer(useStorageBuffer)
        , fSrcColors(colors)
        , fSrcOffsets(offsets)
        , fSrcShader(shader)
        , fInterpolation(interp) {
    SkASSERT(fNumStops >= 1);
    fPoints[0] = point0;
    fPoints[1] = point1;
    fRadii[0] = radius0;
    fRadii[1] = radius1;

    if (fNumStops <= kNumInternalStorageStops) {
        skia_rs_graphite_shaders_pad_gradient_stops(
                reinterpret_cast<const float*>(colors),
                offsets,
                static_cast<size_t>(fNumStops),
                reinterpret_cast<float*>(fColors),
                fOffsets[0].ptr());
    } else if (!fUseStorageBuffer) {
        fColorsAndOffsetsProxy = std::move(colorsAndOffsetsProxy);
        SkASSERT(fColorsAndOffsetsProxy);
    }
}

void GradientShaderBlocks::AddBlock(const KeyContext& keyContext, const GradientData& gradData) {
    int bufferOffset = 0;
    if (gradData.fNumStops > GradientData::kNumInternalStorageStops && keyContext.recorder()) {
        bool hasStorage;
        if (gradData.fUseStorageBuffer) {
            SkASSERT(keyContext.drawContext() && keyContext.drawContext()->storageContext());
            StorageContext* storageContext = keyContext.drawContext()->storageContext();
            bufferOffset = write_color_and_offset_bufdata(storageContext,
                                                          gradData.fNumStops,
                                                          gradData.fSrcColors,
                                                          gradData.fSrcOffsets,
                                                          gradData.fSrcShader);
            hasStorage = bufferOffset >= 0;
        } else {
            keyContext.pipelineDataGatherer()->add(
                    gradData.fColorsAndOffsetsProxy, {SkFilterMode::kNearest, SkTileMode::kClamp});
            hasStorage = SkToBool(gradData.fColorsAndOffsetsProxy);
        }

        if (!hasStorage) {
            keyContext.paintParamsKeyBuilder()->addErrorBlock();
            SKIA_LOG_W("Couldn't upload large gradient color stop data");
            return;
        }
    }

    BuiltInCodeSnippetID codeSnippetID = static_cast<BuiltInCodeSnippetID>(
            skia_rs_graphite_shaders_select_gradient_snippet(
                    static_cast<int32_t>(gradData.fType),
                    gradData.fNumStops,
                    gradData.fUseStorageBuffer));
    switch (gradData.fType) {
        case SkShaderBase::GradientType::kLinear:
            add_linear_gradient_uniform_data(keyContext, codeSnippetID, gradData, bufferOffset);
            break;
        case SkShaderBase::GradientType::kRadial:
            add_radial_gradient_uniform_data(keyContext, codeSnippetID, gradData, bufferOffset);
            break;
        case SkShaderBase::GradientType::kSweep:
            add_sweep_gradient_uniform_data(keyContext, codeSnippetID, gradData, bufferOffset);
            break;
        case SkShaderBase::GradientType::kConical:
            add_conical_gradient_uniform_data(keyContext, codeSnippetID, gradData, bufferOffset);
            break;
        case SkShaderBase::GradientType::kNone:
        default:
            SkDEBUGFAIL("Expected a gradient shader, but it wasn't one.");
            break;
    }

    keyContext.paintParamsKeyBuilder()->addBlock(codeSnippetID);
}

void LocalMatrixShaderBlock::BeginBlock(const KeyContext& keyContext,
                                        const LMShaderData& lmShaderData) {
    const SkMatrix& m = lmShaderData.fLocalMatrix;
    if (m.hasPerspective()) {
        keyContext.paintParamsKeyBuilder()->beginBlock(
                BuiltInCodeSnippetID::kLocalMatrixShaderPersp);
        BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kLocalMatrixShaderPersp)
        keyContext.pipelineDataGatherer()->write(m);
    } else {
        keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kLocalMatrixShader);
        BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kLocalMatrixShader)
        keyContext.pipelineDataGatherer()->write(
                SkV4{m.getScaleX(), m.getSkewY(), m.getSkewX(), m.getScaleY()});
        keyContext.pipelineDataGatherer()->write(SkV2{m.getTranslateX(), m.getTranslateY()});
    }
}

ImageShaderBlock::ImageData::ImageData(const SkSamplingOptions& sampling,
                                       SkTileMode tileModeX,
                                       SkTileMode tileModeY,
                                       SkISize imgSize,
                                       SkRect subset,
                                       ImmutableSamplerInfo immutableSamplerInfo)
        : fSampling(sampling)
        , fTileModes{tileModeX, tileModeY}
        , fImgSize(imgSize)
        , fSubset(subset)
        , fImmutableSamplerInfo(immutableSamplerInfo) {}

void ImageShaderBlock::AddBlock(const KeyContext& keyContext, const ImageData& imgData) {
    if (keyContext.recorder() && !imgData.fTextureProxy) {
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }

    const Caps* caps = keyContext.caps();
    float sub[4] = {imgData.fSubset.fLeft, imgData.fSubset.fTop,
                    imgData.fSubset.fRight, imgData.fSubset.fBottom};
    bool doTilingInHw = false;
    BuiltInCodeSnippetID snippetID = static_cast<BuiltInCodeSnippetID>(
            skia_rs_graphite_shaders_select_image_snippet(
                    imgData.fSampling.useCubic,
                    static_cast<int32_t>(imgData.fTileModes.first),
                    static_cast<int32_t>(imgData.fTileModes.second),
                    imgData.fImgSize.width(),
                    imgData.fImgSize.height(),
                    sub,
                    caps->clampToBorderSupport(),
                    &doTilingInHw));

    if (doTilingInHw) {
        CoordNormalizeShaderBlock::CoordNormalizeData data(SkSize::Make(imgData.fImgSize));
        CoordNormalizeShaderBlock::BeginBlock(keyContext, data);
        keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kHWImageShader);
    } else if (snippetID == BuiltInCodeSnippetID::kCubicImageShader) {
        add_cubic_image_uniform_data(keyContext, imgData);
        keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kCubicImageShader);
    } else if (snippetID == BuiltInCodeSnippetID::kImageShaderClamp) {
        add_clamp_image_uniform_data(keyContext, imgData);
        keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kImageShaderClamp);
    } else {
        add_image_uniform_data(keyContext, imgData);
        keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kImageShader);
    }

    ImmutableSamplerInfo info = imgData.fTextureProxy
                                        ? caps->getImmutableSamplerInfo(
                                                  imgData.fTextureProxy->textureInfo())
                                        : imgData.fImmutableSamplerInfo;
    auto tileModeWithSubstitution =
            doTilingInHw ? imgData.fTileModes
                         : std::make_pair(SkTileMode::kClamp, SkTileMode::kClamp);

    SkASSERT(!imgData.fTextureProxy || !caps->isReadable(imgData.fTextureProxy->textureInfo()) ||
             caps->isTexturable(imgData.fTextureProxy->textureInfo()) ||
             imgData.fSampling == SkSamplingOptions(SkFilterMode::kNearest, SkMipmapMode::kNone));

    SamplerDesc samplerDesc{imgData.fSampling, tileModeWithSubstitution, info};
    keyContext.pipelineDataGatherer()->add(imgData.fTextureProxy, samplerDesc);
    add_sampler_data_to_key(keyContext, samplerDesc);

    keyContext.paintParamsKeyBuilder()->endBlock();
    if (doTilingInHw) {
        keyContext.paintParamsKeyBuilder()->endBlock();
    }
}

YUVImageShaderBlock::ImageData::ImageData(const SkSamplingOptions& sampling,
                                          SkTileMode tileModeX,
                                          SkTileMode tileModeY,
                                          SkISize imgSize,
                                          SkRect subset)
        : fSampling(sampling)
        , fSamplingUV(sampling)
        , fTileModes{tileModeX, tileModeY}
        , fImgSize(imgSize)
        , fImgSizeUV(imgSize)
        , fSubset(subset) {}

void YUVImageShaderBlock::AddBlock(const KeyContext& keyContext, const ImageData& imgData) {
    const bool hasValidPlanes =
            imgData.fPacked
                    ? SkToBool(imgData.fTextureProxies[0])
                    : (imgData.fTextureProxies[0] && imgData.fTextureProxies[1] &&
                       imgData.fTextureProxies[2] && imgData.fTextureProxies[3]);
    if (keyContext.recorder() && !hasValidPlanes) {
        keyContext.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }

    const Caps* caps = keyContext.caps();
    float sub[4] = {imgData.fSubset.fLeft, imgData.fSubset.fTop,
                    imgData.fSubset.fRight, imgData.fSubset.fBottom};
    const bool doTilingInHw = !imgData.fSampling.useCubic &&
                              skia_rs_graphite_shaders_can_do_yuv_hw_tiling(
                                      static_cast<int32_t>(imgData.fTileModes.first),
                                      static_cast<int32_t>(imgData.fTileModes.second),
                                      imgData.fImgSize.width(),
                                      imgData.fImgSize.height(),
                                      imgData.fImgSizeUV.width(),
                                      imgData.fImgSizeUV.height(),
                                      sub,
                                      caps->clampToBorderSupport());
    const bool noYUVSwizzle = no_yuv_swizzle(imgData);

    auto uvTileModes = std::make_pair(
            imgData.fTileModes.first == SkTileMode::kDecal ? SkTileMode::kClamp
                                                           : imgData.fTileModes.first,
            imgData.fTileModes.second == SkTileMode::kDecal ? SkTileMode::kClamp
                                                            : imgData.fTileModes.second);
    auto yAlphaTileModes = doTilingInHw ? imgData.fTileModes
                                        : std::make_pair(SkTileMode::kClamp, SkTileMode::kClamp);
    if (imgData.fPacked) {
        keyContext.pipelineDataGatherer()->add(
                imgData.fTextureProxies[0], {imgData.fSampling, yAlphaTileModes});
    } else {
        keyContext.pipelineDataGatherer()->add(
                imgData.fTextureProxies[0], {imgData.fSampling, yAlphaTileModes});
        keyContext.pipelineDataGatherer()->add(
                imgData.fTextureProxies[1], {imgData.fSamplingUV, uvTileModes});
        keyContext.pipelineDataGatherer()->add(
                imgData.fTextureProxies[2], {imgData.fSamplingUV, uvTileModes});
        keyContext.pipelineDataGatherer()->add(
                imgData.fTextureProxies[3], {imgData.fSampling, yAlphaTileModes});
    }

    BuiltInCodeSnippetID snippetID = static_cast<BuiltInCodeSnippetID>(
            skia_rs_graphite_shaders_select_yuv_snippet(
                    imgData.fPacked, imgData.fSampling.useCubic, doTilingInHw, noYUVSwizzle));
    switch (snippetID) {
        case BuiltInCodeSnippetID::kPackedYUVImageShader:
            add_packed_yuv_image_uniform_data(keyContext, imgData);
            break;
        case BuiltInCodeSnippetID::kHWYUVNoSwizzleImageShader:
            add_hw_yuv_no_swizzle_image_uniform_data(keyContext, imgData);
            break;
        case BuiltInCodeSnippetID::kHWYUVImageShader:
            add_hw_yuv_image_uniform_data(keyContext, imgData);
            break;
        case BuiltInCodeSnippetID::kCubicYUVImageShader:
            add_cubic_yuv_image_uniform_data(keyContext, imgData);
            break;
        default:
            add_yuv_image_uniform_data(keyContext, imgData);
            break;
    }
    keyContext.paintParamsKeyBuilder()->addBlock(snippetID);
}

void CoordNormalizeShaderBlock::BeginBlock(const KeyContext& keyContext,
                                           const CoordNormalizeData& data) {
    add_coord_normalize_uniform_data(keyContext, data);
    keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kCoordNormalizeShader);
}

void CoordClampShaderBlock::BeginBlock(const KeyContext& keyContext,
                                       const CoordClampData& clampData) {
    add_coordclamp_uniform_data(keyContext, clampData);
    keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kCoordClampShader);
}

void DitherShaderBlock::AddBlock(const KeyContext& keyContext, const DitherData& data) {
    auto gatherer = keyContext.pipelineDataGatherer();
    add_dither_uniform_data(keyContext, data);
    SkASSERT(data.fLUTProxy || !keyContext.recorder());
    gatherer->add(data.fLUTProxy, {SkFilterMode::kNearest, SkTileMode::kRepeat});
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kDitherShader);
}

void PerlinNoiseShaderBlock::AddBlock(const KeyContext& keyContext,
                                      const PerlinNoiseData& noiseData) {
    add_perlin_noise_uniform_data(keyContext, noiseData);
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPerlinNoiseShader);
}

void BlendComposeBlock::BeginBlock(const KeyContext& keyContext) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kBlendCompose)
    keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kBlendCompose);
}

void PorterDuffBlenderBlock::AddBlock(const KeyContext& keyContext, SkSpan<const float> coeffs) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kPorterDuffBlender)
    SkASSERT(coeffs.size() == 4);
    keyContext.pipelineDataGatherer()->writeHalf(SkV4{coeffs[0], coeffs[1], coeffs[2], coeffs[3]});
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPorterDuffBlender);
}

void HSLCBlenderBlock::AddBlock(const KeyContext& keyContext, SkSpan<const float> coeffs) {
    BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kHSLCBlender)
    SkASSERT(coeffs.size() == 2);
    keyContext.pipelineDataGatherer()->writeHalf(SkV2{coeffs[0], coeffs[1]});
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kHSLCBlender);
}

void ComposeBlock::BeginBlock(const KeyContext& keyContext) {
    keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kCompose);
}

void MatrixColorFilterBlock::AddBlock(const KeyContext& keyContext,
                                      const MatrixColorFilterData& matrixCFData) {
    if (matrixCFData.fInHSLA) {
        add_hsl_matrix_colorfilter_uniform_data(keyContext, matrixCFData);
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kHSLMatrixColorFilter);
    } else {
        add_matrix_colorfilter_uniform_data(keyContext, matrixCFData);
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kMatrixColorFilter);
    }
}

void TableColorFilterBlock::AddBlock(const KeyContext& keyContext,
                                     const TableColorFilterData& data) {
    SkASSERT(data.fTextureProxy || !keyContext.recorder());
    add_table_colorfilter_uniform_data(keyContext, data);
    keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kTableColorFilter);
}

ColorSpaceTransformBlock::ColorSpaceTransformData::ColorSpaceTransformData(
        const SkColorSpace* src, SkAlphaType srcAT, const SkColorSpace* dst, SkAlphaType dstAT)
        : fSteps(src, srcAT, dst, dstAT) {}

void ColorSpaceTransformBlock::AddBlock(const KeyContext& keyContext,
                                        const ColorSpaceTransformData& data) {
    const SkColorSpaceXformSteps& steps = data.fSteps;
    RsCsXformInput inp{};
    inp.is_alpha_only = data.fIsAlphaOnly;
    for (int i = 0; i < 4; ++i) {
        inp.read_swizzle[i] = static_cast<uint8_t>(data.fReadSwizzle[i]);
    }
    inp.key_gen_flags = static_cast<uint8_t>(keyContext.flags().value());
    inp.unpremul = steps.fFlags.unpremul;
    inp.linearize = steps.fFlags.linearize;
    inp.src_ootf_flag = steps.fFlags.src_ootf;
    inp.gamut_transform = steps.fFlags.gamut_transform;
    inp.dst_ootf_flag = steps.fFlags.dst_ootf;
    inp.encode = steps.fFlags.encode;
    inp.premul = steps.fFlags.premul;
    if (steps.fFlags.linearize) {
        inp.src_tf_type = static_cast<int32_t>(skcms_TransferFunction_getType(&steps.fSrcTF));
        inp.src_tf[0] = steps.fSrcTF.g;
        inp.src_tf[1] = steps.fSrcTF.a;
        inp.src_tf[2] = steps.fSrcTF.b;
        inp.src_tf[3] = steps.fSrcTF.c;
        inp.src_tf[4] = steps.fSrcTF.d;
        inp.src_tf[5] = steps.fSrcTF.e;
        inp.src_tf[6] = steps.fSrcTF.f;
    }
    if (steps.fFlags.encode) {
        inp.dst_tf_inv_type = static_cast<int32_t>(skcms_TransferFunction_getType(&steps.fDstTFInv));
        inp.dst_tf_inv[0] = steps.fDstTFInv.g;
        inp.dst_tf_inv[1] = steps.fDstTFInv.a;
        inp.dst_tf_inv[2] = steps.fDstTFInv.b;
        inp.dst_tf_inv[3] = steps.fDstTFInv.c;
        inp.dst_tf_inv[4] = steps.fDstTFInv.d;
        inp.dst_tf_inv[5] = steps.fDstTFInv.e;
        inp.dst_tf_inv[6] = steps.fDstTFInv.f;
    }
    if (steps.fFlags.src_ootf) {
        std::memcpy(inp.src_ootf, steps.fSrcOotf, sizeof(inp.src_ootf));
    }
    if (steps.fFlags.dst_ootf) {
        std::memcpy(inp.dst_ootf, steps.fDstOotf, sizeof(inp.dst_ootf));
    }
    if (steps.fFlags.gamut_transform) {
        std::memcpy(inp.src_to_dst_matrix, steps.fSrcToDstMatrix, sizeof(inp.src_to_dst_matrix));
    }

    RsCsXformStage stages[5];
    size_t numStages = skia_rs_graphite_shaders_plan_csxform(&inp, stages, 5);
    SkASSERT(numStages <= 5);

    for (size_t i = 0; i < numStages; ++i) {
        const RsCsXformStage& st = stages[i];
        BuiltInCodeSnippetID id = static_cast<BuiltInCodeSnippetID>(st.snippet_id);
        switch (id) {
            case BuiltInCodeSnippetID::kCSXform_AlphaOnly:
            case BuiltInCodeSnippetID::kCSXform_PreAlpha:
            case BuiltInCodeSnippetID::kCSXform_PostAlpha: {
                BEGIN_WRITE_UNIFORMS(keyContext, id)
                keyContext.pipelineDataGatherer()->writeHalf(st.mode);
                break;
            }
            case BuiltInCodeSnippetID::kCSXform_sRGB: {
                BEGIN_WRITE_UNIFORMS(keyContext, id)
                keyContext.pipelineDataGatherer()->write(
                        SkV4{st.v4[0], st.v4[1], st.v4[2], st.v4[3]});
                keyContext.pipelineDataGatherer()->write(SkV3{st.v3_b[0], st.v3_b[1], st.v3_b[2]});
                break;
            }
            case BuiltInCodeSnippetID::kCSXform_PQ: {
                BEGIN_WRITE_UNIFORMS(keyContext, id)
                keyContext.pipelineDataGatherer()->write(SkV3{st.v3_a[0], st.v3_a[1], st.v3_a[2]});
                keyContext.pipelineDataGatherer()->write(SkV3{st.v3_b[0], st.v3_b[1], st.v3_b[2]});
                break;
            }
            case BuiltInCodeSnippetID::kCSXform_HLG:
            case BuiltInCodeSnippetID::kCSXform_HLGInv: {
                BEGIN_WRITE_UNIFORMS(keyContext, id)
                keyContext.pipelineDataGatherer()->write(
                        SkV4{st.v4[0], st.v4[1], st.v4[2], st.v4[3]});
                keyContext.pipelineDataGatherer()->write(SkV3{st.v3_a[0], st.v3_a[1], st.v3_a[2]});
                keyContext.pipelineDataGatherer()->write(SkV3{st.v3_b[0], st.v3_b[1], st.v3_b[2]});
                break;
            }
            case BuiltInCodeSnippetID::kCSXform_Gamut: {
                BEGIN_WRITE_UNIFORMS(keyContext, id)
                const float* m = st.gamut_row_major;
                SkMatrix gamut = SkMatrix::MakeAll(m[0], m[1], m[2],
                                                   m[3], m[4], m[5],
                                                   m[6], m[7], m[8]);
                keyContext.pipelineDataGatherer()->writeHalf(gamut);
                break;
            }
            default:
                break;
        }
    }

    if (numStages == 0) {
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
    } else {
        for (size_t i = 0; i + 1 < numStages; ++i) {
            keyContext.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kCompose);
            keyContext.paintParamsKeyBuilder()->addBlock(
                    static_cast<BuiltInCodeSnippetID>(stages[i].snippet_id));
        }
        keyContext.paintParamsKeyBuilder()->addBlock(
                static_cast<BuiltInCodeSnippetID>(stages[numStages - 1].snippet_id));
        for (size_t i = 0; i + 1 < numStages; ++i) {
            keyContext.paintParamsKeyBuilder()->endBlock();
        }
    }
}

void AddAnalyticClip(const KeyContext& keyContext, const NonMSAAClip& clip) {
    SkASSERT(!clip.isEmpty());
    sk_sp<TextureProxy> atlasTexture = clip.fAtlasClip.fAtlasTexture;
    if (atlasTexture) {
        BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kAnalyticAndAtlasClip)
        add_analytic_clip_data(keyContext, clip.fAnalyticClip);
        add_atlas_clip_data(keyContext, clip.fAtlasClip);

        keyContext.paintParamsKeyBuilder()->beginBlock(
                BuiltInCodeSnippetID::kAnalyticAndAtlasClip);
        ImmutableSamplerInfo info =
                keyContext.caps()->getImmutableSamplerInfo(atlasTexture->textureInfo());
        SamplerDesc samplerDesc{SkSamplingOptions(SkFilterMode::kNearest, SkMipmapMode::kNone),
                                {SkTileMode::kClamp, SkTileMode::kClamp},
                                info};
        keyContext.pipelineDataGatherer()->add(std::move(atlasTexture), samplerDesc);
        keyContext.paintParamsKeyBuilder()->endBlock();
    } else {
        BEGIN_WRITE_UNIFORMS(keyContext, BuiltInCodeSnippetID::kAnalyticClip)
        add_analytic_clip_data(keyContext, clip.fAnalyticClip);
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kAnalyticClip);
    }
}

void AddPrimitiveColor(const KeyContext& keyContext,
                       bool skipColorXform,
                       SkColorSpace* primitiveColorSpace,
                       SkAlphaType primitiveAlphaType) {
    if (skipColorXform) {
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPrimitiveColor);
        return;
    }
    SkColorSpace* srcCS = primitiveColorSpace ? primitiveColorSpace : sk_srgb_singleton();
    ColorSpaceTransformBlock::ColorSpaceTransformData toDst(
            srcCS, primitiveAlphaType,
            keyContext.dstColorInfo().colorSpace(),
            keyContext.dstColorInfo().alphaType());

    Compose(keyContext,
            [&]() {
                keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPrimitiveColor);
            },
            [&]() { ColorSpaceTransformBlock::AddBlock(keyContext, toDst); });
}

void AddBlendModeColorFilter(const KeyContext& keyContext,
                             SkBlendMode bm,
                             const SkPMColor4f& srcColor) {
    Blend(keyContext,
          [&]() { AddBlendMode(keyContext, bm); },
          [&]() { SolidColorShaderBlock::AddBlock(keyContext, srcColor); },
          [&]() {
              keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
          });
}

RuntimeEffectBlock::ShaderData::ShaderData(sk_sp<const SkRuntimeEffect> effect)
        : fEffect(std::move(effect)) {}

RuntimeEffectBlock::ShaderData::ShaderData(sk_sp<const SkRuntimeEffect> effect,
                                           sk_sp<const SkData> uniforms)
        : fEffect(std::move(effect)), fUniforms(std::move(uniforms)) {}

bool RuntimeEffectBlock::ShaderData::operator==(const ShaderData& rhs) const {
    return fEffect == rhs.fEffect && skdata_matches(fUniforms.get(), rhs.fUniforms.get());
}

bool RuntimeEffectBlock::BeginBlock(const KeyContext& keyContext, const ShaderData& shaderData) {
    ShaderCodeDictionary* dict = keyContext.dict();
    int codeSnippetID = dict->findOrCreateRuntimeEffectSnippet(shaderData.fEffect.get());
    if (codeSnippetID < 0) {
        return false;
    }
    if (SkKnownRuntimeEffects::IsUserDefinedRuntimeEffect(codeSnippetID)) {
        keyContext.rtEffectDict()->set(codeSnippetID, shaderData.fEffect);
    }
    const ShaderSnippet* entry = dict->getEntry(codeSnippetID);
    if (!entry) {
        return false;
    }
    gather_runtime_effect_uniforms(keyContext,
                                   shaderData.fEffect.get(),
                                   entry->fUniforms,
                                   shaderData.fUniforms.get(),
                                   keyContext.pipelineDataGatherer());
    keyContext.paintParamsKeyBuilder()->beginBlock(codeSnippetID);
    return true;
}

void RuntimeEffectBlock::AddNoOpEffect(const KeyContext& keyContext, SkRuntimeEffect* effect) {
    if (effect->allowShader()) {
        SolidColorShaderBlock::AddBlock(keyContext, SK_PMColor4fTRANSPARENT);
    } else if (effect->allowColorFilter()) {
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
    } else {
        SkASSERT(effect->allowBlender());
        AddFixedBlendMode(keyContext, SkBlendMode::kSrcOver);
    }
}

void RuntimeEffectBlock::HandleIntrinsics(const KeyContext& keyContext,
                                          const SkRuntimeEffect* effect) {
    if (SkRuntimeEffectPriv::UsesColorTransform(effect)) {
        SkColorSpace* dstCS = keyContext.dstColorInfo().colorSpace();
        if (!dstCS) {
            dstCS = sk_srgb_linear_singleton();
        }
        ColorSpaceTransformBlock::ColorSpaceTransformData dstToLinear(
                dstCS, kOpaque_SkAlphaType, sk_srgb_linear_singleton(), kOpaque_SkAlphaType);
        ColorSpaceTransformBlock::ColorSpaceTransformData linearToDst(
                sk_srgb_linear_singleton(), kOpaque_SkAlphaType, dstCS, kOpaque_SkAlphaType);

        KeyContext csContext{keyContext, KeyGenFlags::kSpecializeColorSpaceXform};
        ColorSpaceTransformBlock::AddBlock(csContext, dstToLinear);
        ColorSpaceTransformBlock::AddBlock(csContext, linearToDst);
    }
}

void AddToKey(const KeyContext& keyContext, const SkBlender* blender) {
    if (!blender) {
        SkASSERT(false);
        AddFixedBlendMode(keyContext, SkBlendMode::kSrcOver);
        return;
    }
    switch (as_BB(blender)->type()) {
#define M(type)                                                     \
    case SkBlenderBase::BlenderType::k##type:                       \
        add_to_key(keyContext,                                      \
                   static_cast<const Sk##type##Blender*>(blender)); \
        return;
        SK_ALL_BLENDERS(M)
#undef M
    }
    SkUNREACHABLE;
}

void AddToKey(const KeyContext& keyContext, const SkColorFilter* filter) {
    if (!filter) {
        SkASSERT(false);
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
        return;
    }
    switch (as_CFB(filter)->type()) {
        case SkColorFilterBase::Type::kNoop:
            keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
            return;
#define M(type)                                                        \
    case SkColorFilterBase::Type::k##type:                             \
        add_to_key(keyContext,                                         \
                   static_cast<const Sk##type##ColorFilter*>(filter)); \
        return;
            SK_ALL_COLOR_FILTERS(M)
#undef M
    }
    SkUNREACHABLE;
}

void AddToKey(const KeyContext& keyContext, const SkShader* shader) {
    if (!shader) {
        SkASSERT(false);
        SolidColorShaderBlock::AddBlock(keyContext, SK_PMColor4fTRANSPARENT);
        return;
    }
    switch (as_SB(shader)->type()) {
#define M(type)                                                   \
    case SkShaderBase::ShaderType::k##type:                       \
        add_to_key(keyContext,                                    \
                   static_cast<const Sk##type##Shader*>(shader)); \
        return;
        SK_ALL_SHADERS(M)
#undef M
    }
    SkUNREACHABLE;
}

void AddToKey(const KeyContext& keyContext, const PaintParams::SimpleImage& simpleImage) {
    add_local_matrix_to_key(
            keyContext,
            simpleImage.fLocalMatrix ? *simpleImage.fLocalMatrix : SkMatrix::I(),
            get_image_origin_matrix(simpleImage.fImage),
            [&](const KeyContext& childCtx) {
                add_image_to_key(childCtx,
                                 simpleImage.fImage,
                                 simpleImage.fSubset,
                                 simpleImage.fSamplingOptions,
                                 SkTileMode::kClamp,
                                 SkTileMode::kClamp,
                                 /*isRaw=*/false);
            });
}

void AddFixedBlendMode(const KeyContext& keyContext, SkBlendMode bm) {
    SkASSERT(bm <= SkBlendMode::kLastMode);
    BuiltInCodeSnippetID id =
            static_cast<BuiltInCodeSnippetID>(kFixedBlendIDOffset + static_cast<int>(bm));
    keyContext.paintParamsKeyBuilder()->addBlock(id);
}

void AddBlendMode(const KeyContext& keyContext, SkBlendMode bm) {
    uint8_t kind = 2;
    uint32_t snippet = 0;
    float coeffs[4] = {};
    skia_rs_graphite_shaders_classify_blend_mode(
            static_cast<int32_t>(bm), &kind, &snippet, coeffs);
    if (kind == 0) {
        PorterDuffBlenderBlock::AddBlock(keyContext, SkSpan<const float>(coeffs, 4));
    } else if (kind == 1) {
        HSLCBlenderBlock::AddBlock(keyContext, SkSpan<const float>(coeffs, 2));
    } else {
        AddFixedBlendMode(keyContext, bm);
    }
}

void AddDitherBlock(const KeyContext& keyContext, SkColorType ct) {
    static const SkBitmap gLUT = skgpu::MakeDitherLUT();
    sk_sp<TextureProxy> proxy =
            RecorderPriv::CreateCachedProxy(keyContext.recorder(), gLUT, "DitherLUT");
    if (keyContext.recorder() && !proxy) {
        SKIA_LOG_W("Couldn't create dither shader's LUT");
        keyContext.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
        return;
    }
    DitherShaderBlock::DitherData data(skgpu::DitherRangeForConfig(ct), std::move(proxy));
    DitherShaderBlock::AddBlock(keyContext, data);
}

void MeshShaderBlock::AddBlock(const KeyContext& keyContext,
                               const SkMeshSpecification* spec,
                               SkSpan<const SkRuntimeEffect::ChildPtr> children) {
    int meshSnippetID = keyContext.dict()->findOrCreateMeshSnippet(spec);
    keyContext.rtEffectDict()->set(meshSnippetID, sk_ref_sp(spec));
    keyContext.paintParamsKeyBuilder()->beginBlock(meshSnippetID);

    SkSpan<const SkRuntimeEffect::Child> childInfo = spec->children();
    SkASSERT(children.size() == childInfo.size());

    for (size_t index = 0; index < children.size(); ++index) {
        const SkRuntimeEffect::ChildPtr& child = children[index];
        KeyContext childContext = keyContext.forMeshSpecChild();
        using ChildType = SkRuntimeEffect::ChildType;

        std::optional<ChildType> type = child.type();
        if (type == ChildType::kShader) {
            AddToKey(childContext, child.shader());
        } else if (type == ChildType::kColorFilter) {
            AddToKey(childContext, child.colorFilter());
        } else if (type == ChildType::kBlender) {
            AddToKey(childContext, child.blender());
        } else {
            switch (childInfo[index].type) {
                case ChildType::kShader:
                    SolidColorShaderBlock::AddBlock(childContext, SK_PMColor4fTRANSPARENT);
                    break;
                case ChildType::kColorFilter:
                    keyContext.paintParamsKeyBuilder()->addBlock(
                            BuiltInCodeSnippetID::kPriorOutput);
                    break;
                case ChildType::kBlender:
                    AddFixedBlendMode(childContext, SkBlendMode::kSrcOver);
                    break;
            }
        }
    }

    keyContext.paintParamsKeyBuilder()->endBlock();
}

}  // namespace skgpu::graphite
