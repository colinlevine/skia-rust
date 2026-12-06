/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.20 C++/Rust FFI bridge replacing: src/gpu/graphite/KeyHelpers.cpp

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
#include "src/rust_bridge/gen/skia_rs_graphite_shaders.h"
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

static_assert(static_cast<int>(SkShaderBase::GradientType::kNone) == 0);
static_assert(static_cast<int>(SkShaderBase::GradientType::kSweep) == 4);
static_assert(static_cast<int>(skcms_TFType_sRGBish) == 1 &&
              static_cast<int>(skcms_TFType_HLG) == 6);
static_assert(sizeof(skcms_TransferFunction) == 7 * sizeof(float));
static_assert((int)SkPerlinNoiseShaderType::kFractalNoise ==
              (int)skgpu::graphite::PerlinNoiseShaderBlock::Type::kFractalNoise);
static_assert((int)SkPerlinNoiseShaderType::kTurbulence ==
              (int)skgpu::graphite::PerlinNoiseShaderBlock::Type::kTurbulence);

namespace skgpu::graphite {

namespace {

#if defined(SK_LEGACY_LINEAR_INSET)
constexpr bool kLegacyInset = true;
constexpr float kLinearInsetVal = 0.5f;
#else
constexpr bool kLegacyInset = false;
constexpr float kLinearInsetVal = skgpu::kLinearInset;
#endif

static inline FfiShaderVec4 to_vec4(const SkRect& r) {
    return {{r.fLeft, r.fTop, r.fRight, r.fBottom}};
}
static inline SkSize inv_size(SkISize s) { return {1.f / s.width(), 1.f / s.height()}; }

class ScopedUniformWriter {
public:
    SK_ONLY_STACK_ALLOCATABLE;
    ScopedUniformWriter(const KeyContext& kc, BuiltInCodeSnippetID id)
            : ScopedUniformWriter(kc.pipelineDataGatherer(), kc.dict()->getEntry(id)) {}
    ~ScopedUniformWriter() {
        if (fGatherer) fGatherer->endStruct();
    }

private:
    ScopedUniformWriter(PipelineDataGatherer* g, const ShaderSnippet* s)
#if defined(SK_DEBUG)
            : fValidator(g, s->fUniforms, SkToBool(s->fUniformStructName))
#endif
    {
        if (s->fUniformStructName) {
            g->beginStruct(s->fRequiredAlignment);
            fGatherer = g;
        } else {
            fGatherer = nullptr;
        }
    }
    PipelineDataGatherer* fGatherer;
    SkDEBUGCODE(UniformExpectationsValidator fValidator;)
};

#define BEGIN_WRITE_UNIFORMS(kc, id) ScopedUniformWriter scope{kc, id};

void add_sampler_data_to_key(const KeyContext& kc, const SamplerDesc& desc) {
    kc.paintParamsKeyBuilder()->addData(desc.isImmutable() ? desc.asSpan()
                                                           : SkSpan<const uint32_t>{});
}

void write_yuv_uniforms(const KeyContext& kc,
                        BuiltInCodeSnippetID id,
                        const YUVImageShaderBlock::ImageData& d) {
    BEGIN_WRITE_UNIFORMS(kc, id)
    auto* g = kc.pipelineDataGatherer();
    g->write(inv_size(d.fImgSize));
    if (id != BuiltInCodeSnippetID::kPackedYUVImageShader) {
        g->write(inv_size(d.fImgSizeUV));
    }
    g->write(d.fSubset);

    if (id == BuiltInCodeSnippetID::kYUVImageShader) {
        g->write(d.fLinearFilterUVInset);
    }
    if (id == BuiltInCodeSnippetID::kYUVImageShader ||
        id == BuiltInCodeSnippetID::kPackedYUVImageShader ||
        id == BuiltInCodeSnippetID::kCubicYUVImageShader) {
        g->write(SkTo<int>(d.fTileModes.first));
        g->write(SkTo<int>(d.fTileModes.second));
    }
    if (id == BuiltInCodeSnippetID::kYUVImageShader) {
        g->write(SkTo<int>(d.fSampling.filter));
        g->write(SkTo<int>(d.fSamplingUV.filter));
    } else if (id == BuiltInCodeSnippetID::kCubicYUVImageShader) {
        const SkCubicResampler& c = d.fSampling.cubic;
        g->writeHalf(SkImageShader::CubicResamplerMatrix(c.B, c.C));
    } else if (id == BuiltInCodeSnippetID::kHWYUVImageShader ||
               id == BuiltInCodeSnippetID::kHWYUVNoSwizzleImageShader) {
        FfiShaderVec2 inset = skia_rs_graphite_shaders_encode_hw_yuv_inset(
                d.fLinearFilterUVInset.fX, d.fLinearFilterUVInset.fY,
                static_cast<int32_t>(d.fSampling.filter), to_vec4(d.fSubset),
                d.fImgSize.width(), d.fImgSize.height(),
                d.fImgSizeUV.width(), d.fImgSizeUV.height());
        g->write(SkPoint::Make(inset.x, inset.y));
    }

    if (id != BuiltInCodeSnippetID::kHWYUVNoSwizzleImageShader) {
        const int nCh = (id == BuiltInCodeSnippetID::kPackedYUVImageShader) ? 3 : 4;
        for (int i = 0; i < nCh; ++i) {
            g->writeHalf(SK_UNSAFE_TODO(d.fChannelSelect[i]));
        }
        g->writeHalf(d.fYUVtoRGBMatrix);
        g->writeHalf(d.fYUVtoRGBTranslate);
    } else {
        g->writeHalf(d.fYUVtoRGBMatrix);
        g->writeHalf(SkV4{d.fYUVtoRGBTranslate.fX, d.fYUVtoRGBTranslate.fY,
                          d.fYUVtoRGBTranslate.fZ, d.fAlphaParam});
    }
}

void add_analytic_clip_data(const KeyContext& kc, const AnalyticClip& clip) {
    auto* g = kc.pipelineDataGatherer();
    g->write(clip.fXform);
    g->write(clip.fBounds);
    FfiShaderVec4 r = skia_rs_graphite_shaders_encode_analytic_clip_radii(
            {{clip.fRadii.x, clip.fRadii.y, clip.fRadii.z, clip.fRadii.w}}, clip.fInverted);
    g->write(SkV4{r.vals[0], r.vals[1], r.vals[2], r.vals[3]});
}

void add_atlas_clip_data(const KeyContext& kc, const AtlasClip& clip) {
    SkASSERT(clip.fAtlasTexture);
    auto d = skia_rs_graphite_shaders_compute_atlas_clip(
            clip.fMaskBounds.left(), clip.fMaskBounds.top(),
            clip.fMaskBounds.right(), clip.fMaskBounds.bottom(),
            clip.fOutPos.x(), clip.fOutPos.y(),
            clip.fAtlasTexture->dimensions().width(), clip.fAtlasTexture->dimensions().height());
    auto* g = kc.pipelineDataGatherer();
    g->write(SkRect::MakeLTRB(d.bounds[0], d.bounds[1], d.bounds[2], d.bounds[3]));
    g->write(SkPoint::Make(d.offset[0], d.offset[1]));
    g->write(SkSize::Make(d.inv_size[0], d.inv_size[1]));
}

void add_child_to_key(const KeyContext& parentCtx,
                      const KeyContext& childCtx,
                      const SkRuntimeEffect::ChildPtr& child,
                      SkRuntimeEffect::ChildType fallbackType) {
    using ChildType = SkRuntimeEffect::ChildType;
    std::optional<ChildType> type = child.type();
    if (type == ChildType::kShader) {
        AddToKey(childCtx, child.shader());
    } else if (type == ChildType::kColorFilter) {
        AddToKey(childCtx, child.colorFilter());
    } else if (type == ChildType::kBlender) {
        AddToKey(childCtx, child.blender());
    } else {
        switch (fallbackType) {
            case ChildType::kShader:
                SolidColorShaderBlock::AddBlock(childCtx, SK_PMColor4fTRANSPARENT);
                break;
            case ChildType::kColorFilter:
                parentCtx.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
                break;
            case ChildType::kBlender:
                AddFixedBlendMode(childCtx, SkBlendMode::kSrcOver);
                break;
        }
    }
}

void add_runtime_effect_to_key(const KeyContext& kc,
                               sk_sp<SkRuntimeEffect> effect,
                               sk_sp<const SkData> rawUniforms,
                               SkSpan<const SkRuntimeEffect::ChildPtr> children) {
    SkASSERT(effect);
    sk_sp<const SkData> uniforms = SkRuntimeEffectPriv::TransformUniforms(
            effect->uniforms(), std::move(rawUniforms), kc.dstColorInfo().colorSpace());
    SkASSERT(uniforms);
    if (!RuntimeEffectBlock::BeginBlock(kc, {effect, std::move(uniforms)})) {
        RuntimeEffectBlock::AddNoOpEffect(kc, effect.get());
        return;
    }
    SkSpan<const SkRuntimeEffect::Child> childInfo = effect->children();
    SkASSERT(children.size() == childInfo.size());
    for (size_t i = 0; i < children.size(); ++i) {
        add_child_to_key(kc, kc.forRuntimeEffect(effect.get(), i), children[i], childInfo[i].type);
    }
    RuntimeEffectBlock::HandleIntrinsics(kc, effect.get());
    kc.paintParamsKeyBuilder()->endBlock();
}

SkPMColor4f map_srgb_color(const SkColor4f& c, const SkColorInfo& dst) {
    SkPMColor4f color = {c.fR, c.fG, c.fB, c.fA};
    SkColorSpaceXformSteps(sk_srgb_singleton(), kUnpremul_SkAlphaType,
                           dst.colorSpace(), dst.alphaType()).apply(color.vec());
    return color;
}

template <typename Fn>
void add_local_matrix_to_key(const KeyContext& kc,
                             const SkMatrix& lm,
                             const SkMatrix& postInv,
                             Fn&& addInner) {
    auto inv = lm.invert();
    if (!inv) {
        kc.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }
    inv->postConcat(postInv);
    LocalMatrixShaderBlock::BeginBlock(kc, LocalMatrixShaderBlock::LMShaderData(*inv));
    KeyContextWithLocalMatrix lmCtx(kc, lm);
    addInner(lmCtx);
    kc.paintParamsKeyBuilder()->endBlock();
}

void add_to_key(const KeyContext& kc, const SkBlendModeBlender* b) {
    SkASSERT(b);
    AddBlendMode(kc, b->mode());
}

void add_to_key(const KeyContext& kc, const SkRuntimeBlender* b) {
    SkASSERT(b);
    add_runtime_effect_to_key(kc, b->effect(), b->uniforms(), b->children());
}

void add_to_key(const KeyContext& kc, const SkBlendModeColorFilter* f) {
    SkASSERT(f);
    AddBlendModeColorFilter(kc, f->mode(), map_srgb_color(f->color(), kc.dstColorInfo()));
}

void add_to_key(const KeyContext& kc, const SkColorSpaceXformColorFilter* f) {
    SkASSERT(f);
    ColorSpaceTransformBlock::ColorSpaceTransformData d(
            f->src().get(), kPremul_SkAlphaType, f->dst().get(), kPremul_SkAlphaType);
    ColorSpaceTransformBlock::AddBlock(kc, d);
}

void add_to_key(const KeyContext& kc, const SkComposeColorFilter* f) {
    SkASSERT(f);
    Compose(kc, [&]() { AddToKey(kc, f->inner().get()); },
                [&]() { AddToKey(kc, f->outer().get()); });
}

void add_to_key(const KeyContext& kc, const SkGaussianColorFilter*) {
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kGaussianColorFilter);
}

void add_to_key(const KeyContext& kc, const SkMatrixColorFilter* f) {
    SkASSERT(f);
    MatrixColorFilterBlock::MatrixColorFilterData d(
            f->matrix(), f->domain() == SkMatrixColorFilter::Domain::kHSLA,
            f->clamp() == SkMatrixColorFilter::Clamp::kYes);
    MatrixColorFilterBlock::AddBlock(kc, d);
}

void add_to_key(const KeyContext& kc, const SkRuntimeColorFilter* f) {
    SkASSERT(f);
    add_runtime_effect_to_key(kc, f->effect(), f->uniforms(), f->children());
}

void add_to_key(const KeyContext& kc, const SkTableColorFilter* f) {
    SkASSERT(f);
    sk_sp<TextureProxy> proxy = RecorderPriv::CreateCachedProxy(
            kc.recorder(), f->bitmap(), "TableColorFilterTexture");
    if (!proxy) {
        SKIA_LOG_W("Couldn't create TableColorFilter's table");
        kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
        return;
    }
    TableColorFilterBlock::AddBlock(kc, TableColorFilterBlock::TableColorFilterData(std::move(proxy)));
}

void add_to_key(const KeyContext& kc, const SkWorkingFormatColorFilter* f) {
    SkASSERT(f);
    const SkColorInfo& dst = kc.dstColorInfo();
    sk_sp<SkColorSpace> dstCS = dst.refColorSpace() ? dst.refColorSpace() : SkColorSpace::MakeSRGB();
    KeyContext csOpt{kc, KeyGenFlags::kSpecializeColorSpaceXform};
    SkAlphaType workAT;
    sk_sp<SkColorSpace> workCS = f->workingFormat(dstCS, &workAT);
    KeyContext workCtx = csOpt.withColorInfo({dst.colorType(), workAT, workCS});
    Compose(csOpt,
            [&]() {
                Compose(csOpt,
                        [&]() {
                            ColorSpaceTransformBlock::AddBlock(
                                    csOpt, {dstCS.get(), dst.alphaType(), workCS.get(), workAT});
                        },
                        [&]() { AddToKey(workCtx, f->child().get()); });
            },
            [&]() {
                ColorSpaceTransformBlock::AddBlock(
                        csOpt, {workCS.get(), workAT, dstCS.get(), dst.alphaType()});
            });
}

void add_to_key(const KeyContext& kc, const SkBlendShader* s) {
    SkASSERT(s);
    Blend(kc, [&]() { AddBlendMode(kc, s->mode()); },
              [&]() { AddToKey(kc, s->src().get()); },
              [&]() { AddToKey(kc, s->dst().get()); });
}

void add_to_key(const KeyContext& kc, const SkCTMShader* s) {
    add_local_matrix_to_key(kc, s->ctm(), SkMatrix::I(),
                            [&](const KeyContext& c) { AddToKey(c, s->proxyShader().get()); });
}

void add_to_key(const KeyContext& kc, const SkColorShader* s) {
    SkASSERT(s);
    SolidColorShaderBlock::AddBlock(kc, map_srgb_color(s->color(), kc.dstColorInfo()));
}

void add_to_key(const KeyContext& kc, const SkColorFilterShader* s) {
    SkASSERT(s);
    Compose(kc, [&]() { AddToKey(kc, s->shader().get()); },
                [&]() { AddToKey(kc, s->filter().get()); });
}

void add_to_key(const KeyContext& kc, const SkCoordClampShader* s) {
    SkASSERT(s);
    CoordClampShaderBlock::BeginBlock(kc, CoordClampShaderBlock::CoordClampData(s->subset()));
    AddToKey(kc.withExtraFlags(KeyGenFlags::kDisableSamplingOptimization), s->shader().get());
    kc.paintParamsKeyBuilder()->endBlock();
}

void add_to_key(const KeyContext& kc, const SkEmptyShader*) {
    kc.paintParamsKeyBuilder()->addErrorBlock();
}

void add_yuv_image_to_key(const KeyContext& kc,
                          const SkImage* img,
                          SkRect subset,
                          SkSamplingOptions sampling,
                          SkTileMode tmX,
                          SkTileMode tmY,
                          bool isRaw) {
    SkASSERT(!img->isAlphaOnly());
    const auto* yuvaImg = static_cast<const Image_YUVA*>(img);
    const SkYUVAInfo& yuvaInfo = yuvaImg->yuvaInfo();
    SkASSERT(yuvaInfo.sitingX() == SkYUVAInfo::Siting::kCentered &&
             yuvaInfo.sitingY() == SkYUVAInfo::Siting::kCentered);

    YUVImageShaderBlock::ImageData d(sampling, tmX, tmY, img->dimensions(), subset);
#if defined(SK_ENABLE_YUVA_PACKED_422)
    d.fPacked = yuvaInfo.planeConfig() == SkYUVAInfo::PlaneConfig::kYUYV;
#endif
    if (d.fPacked) {
        d.fSampling = d.fSamplingUV = SkSamplingOptions(SkFilterMode::kNearest, SkMipmapMode::kNone);
        d.fImgSize = yuvaImg->proxyView(SkYUVAInfo::kY).dimensions();
        d.fSubset = yuvaInfo.inverseOriginMatrix().mapRect(d.fSubset);
        if (SkEncodedOriginSwapsWidthHeight(yuvaInfo.origin())) {
            std::swap(d.fTileModes.first, d.fTileModes.second);
        }
    }
    for (int i = 0; i < SkYUVAInfo::kYUVAChannelCount; ++i) {
        const TextureProxyView& view = yuvaImg->proxyView(i);
        if (view) {
            SK_UNSAFE_TODO(d.fTextureProxies[i]) = view.refProxy();
            switch (view.swizzle()[0]) {
                case 'r': SK_UNSAFE_TODO(d.fChannelSelect[i]) = {1.f, 0.f, 0.f, 0.f}; break;
                case 'g': SK_UNSAFE_TODO(d.fChannelSelect[i]) = {0.f, 1.f, 0.f, 0.f}; break;
                case 'b': SK_UNSAFE_TODO(d.fChannelSelect[i]) = {0.f, 0.f, 1.f, 0.f}; break;
                case 'a': SK_UNSAFE_TODO(d.fChannelSelect[i]) = {0.f, 0.f, 0.f, 1.f}; break;
                default:
                    SK_UNSAFE_TODO(d.fChannelSelect[i]) = {0.f, 0.f, 0.f, 0.f};
                    SkDEBUGFAILF("Unexpected swizzle for YUVA data: %c", view.swizzle()[0]);
                    break;
            }
        } else {
            SkASSERT(i == 3);
            SK_UNSAFE_TODO(d.fTextureProxies[i]) = yuvaImg->proxyView(SkYUVAInfo::kY).refProxy();
            SK_UNSAFE_TODO(d.fChannelSelect[i]) = {1.f, 1.f, 1.f, 1.f};
            d.fAlphaParam = 1;
        }
    }

    auto [ssx, ssy] = yuvaImg->uvSubsampleFactors();
    if (ssx > 1 || ssy > 1) {
        const TextureProxyView& view = yuvaImg->proxyView(SkYUVAInfo::kU);
        d.fImgSizeUV = {view.dimensions().width() * ssx, view.dimensions().height() * ssy};
        if (d.fSampling.filter == SkFilterMode::kNearest &&
            kc.caps()->isTexturable(view.proxy()->textureInfo())) {
            d.fSamplingUV = SkSamplingOptions(SkFilterMode::kLinear, d.fSampling.mipmap);
            d.fLinearFilterUVInset = {kLinearInsetVal, kLinearInsetVal};
        } else if (d.fSampling.filter == SkFilterMode::kLinear) {
            FfiShaderVec2 inset = skia_rs_graphite_shaders_yuv_subsample_linear_inset(
                    to_vec4(d.fSubset), ssx, ssy, kLegacyInset);
            d.fLinearFilterUVInset = {inset.x, inset.y};
        }
    }

    float m[20];
    SkColorMatrix_YUV2RGB(yuvaInfo.yuvColorSpace(), m);
    d.fYUVtoRGBMatrix.setAll(m[0], m[1], m[2], m[5], m[6], m[7], m[10], m[11], m[12]);
    d.fYUVtoRGBTranslate = {m[4], m[9], m[14]};

    SkAlphaType srcAT = img->alphaType() == kPremul_SkAlphaType ? kUnpremul_SkAlphaType
                                                                : img->alphaType();
    SkAlphaType dstAT = isRaw ? img->alphaType() : kc.dstColorInfo().alphaType();
    if (!isRaw && dstAT == kOpaque_SkAlphaType && srcAT == kUnpremul_SkAlphaType) {
        dstAT = kPremul_SkAlphaType;
    }
    ColorSpaceTransformBlock::ColorSpaceTransformData csData(
            SkColorSpaceXformSteps(img->colorSpace(), srcAT,
                                   isRaw ? img->colorSpace() : kc.dstColorInfo().colorSpace(),
                                   dstAT));
    Compose(kc, [&]() { YUVImageShaderBlock::AddBlock(kc, d); },
                [&]() { ColorSpaceTransformBlock::AddBlock(kc, csData); });
}

void add_image_to_key(const KeyContext& kc,
                      const SkImage* image,
                      SkRect subset,
                      SkSamplingOptions sampling,
                      SkTileMode tmX,
                      SkTileMode tmY,
                      bool isRaw) {
    auto [img, newSampling] = GetGraphiteBacked(kc.recorder(), image, sampling);
    if (!img) {
        SKIA_LOG_W("Couldn't convert SkImage to a Graphite-backed representation");
        kc.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }
    SkASSERT(as_IB(img)->isGraphiteBacked() && kc.drawContext());
    static_cast<Image_Base*>(img.get())->notifyInUse(kc.recorder(), kc.drawContext());

    if (!(kc.flags() & KeyGenFlags::kDisableSamplingOptimization || newSampling.useCubic)) {
        SkMatrix totalM = kc.local2Dev().asM33();
        if (kc.localMatrix()) totalM.preConcat(*kc.localMatrix());
        totalM.normalizePerspective();
        if (SkMatrixPriv::IsPrecisePixelAlignedTranslation(totalM)) {
            newSampling = SkFilterMode::kNearest;
            if (!kc.clipDrawBounds().isEmpty()) {
                SkRect localBounds = kc.clipDrawBounds();
                localBounds.offset(-totalM.getTranslateX(), -totalM.getTranslateY());
                if (subset.contains(localBounds)) {
                    subset = SkRect::Make(img->dimensions());
                }
            }
        }
    }

    if (as_IB(img)->isYUVA()) {
        return add_yuv_image_to_key(kc, img.get(), subset, newSampling, tmX, tmY, isRaw);
    }

    auto view = AsView(img.get());
    SkASSERT(newSampling.mipmap == SkMipmapMode::kNone || view.mipmapped() == Mipmapped::kYes);
    if (view.origin() == Origin::kBottomLeft) {
        const float top = subset.fTop;
        subset.fTop = view.height() - subset.fBottom;
        subset.fBottom = view.height() - top;
    }

    ImageShaderBlock::ImageData imgData(newSampling, tmX, tmY, view.proxy()->dimensions(), subset);
    imgData.fTextureProxy = view.refProxy();
    ColorSpaceTransformBlock::ColorSpaceTransformData csData(view.swizzle());
    csData.fIsAlphaOnly = img->isAlphaOnly();

    auto emitImgAndCs = [&]() {
        Compose(kc, [&]() { ImageShaderBlock::AddBlock(kc, imgData); },
                    [&]() { ColorSpaceTransformBlock::AddBlock(kc, csData); });
    };
    if (!isRaw) {
        csData.fSteps = SkColorSpaceXformSteps(img->colorSpace(), img->alphaType(),
                                               kc.dstColorInfo().colorSpace(),
                                               kc.dstColorInfo().alphaType());
        if (img->isAlphaOnly() && !(kc.flags() & KeyGenFlags::kDisableAlphaOnlyImageColorization)) {
            Blend(kc, [&]() { AddFixedBlendMode(kc, SkBlendMode::kDstIn); },
                      emitImgAndCs,
                      [&]() { RGBPaintColorBlock::AddBlock(kc); });
            return;
        }
    }
    emitImgAndCs();
}

void add_to_key(const KeyContext& kc, const SkImageShader* s) {
    SkASSERT(s);
    add_image_to_key(kc, s->image().get(), s->subset(), s->sampling(),
                     s->tileModeX(), s->tileModeY(), s->isRaw());
}

SkMatrix get_image_origin_matrix(const SkImage* image) {
    const auto* imgBase = as_IB(image);
    if (imgBase->isGraphiteBacked()) {
        if (imgBase->isYUVA()) {
            return static_cast<const Image_YUVA*>(imgBase)->yuvaInfo().inverseOriginMatrix();
        }
        const auto& view = static_cast<const Image*>(imgBase)->textureProxyView();
        if (view.origin() == Origin::kBottomLeft) {
            return SkMatrix::ScaleTranslate(1.f, -1.f, 0.f, view.height());
        }
    }
    return SkMatrix::I();
}

SkMatrix get_gradient_matrix(const SkGradientBaseShader* g) {
    if (g->asGradient() == SkShaderBase::GradientType::kConical) {
        auto* c = static_cast<const SkConicalGradient*>(g);
        if (c->getType() == SkConicalGradient::Type::kRadial) {
            SkMatrix m = SkMatrix::Translate(-c->getStartCenter());
            float s = sk_ieee_float_divide(1, c->getDiffRadius());
            m.postScale(s, s);
            return m;
        }
        return *SkConicalGradient::MapToUnitX(c->getStartCenter(), c->getEndCenter());
    }
    return g->getGradientMatrix();
}

void add_to_key(const KeyContext& kc, const SkLocalMatrixShader* s) {
    SkASSERT(s);
    SkShaderBase* wrapped = as_SB(s->wrappedShader().get());
    SkMatrix xtra = SkMatrix::I();
    if (wrapped->type() == SkShaderBase::ShaderType::kImage) {
        xtra = get_image_origin_matrix(static_cast<const SkImageShader*>(wrapped)->image().get());
    } else if (wrapped->type() == SkShaderBase::ShaderType::kGradientBase) {
        xtra = get_gradient_matrix(static_cast<const SkGradientBaseShader*>(wrapped));
    }
    add_local_matrix_to_key(kc, s->localMatrix(), xtra,
                            [&](const KeyContext& c) { AddToKey(c, wrapped); });
}

void add_to_key(const KeyContext& kc, const SkPerlinNoiseShader* s) {
    SkASSERT(s && s->numOctaves());
    auto pd = s->getPaintingData();
    pd->generateBitmaps();
    auto perm = RecorderPriv::CreateCachedProxy(kc.recorder(), pd->getPermutationsBitmap(),
                                                "PerlinNoisePermTable");
    auto noise = RecorderPriv::CreateCachedProxy(kc.recorder(), pd->getNoiseBitmap(),
                                                 "PerlinNoiseNoiseTable");
    if (!perm || !noise) {
        SKIA_LOG_W("Couldn't create tables for PerlinNoiseShader");
        kc.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }
    PerlinNoiseShaderBlock::PerlinNoiseData d(
            static_cast<PerlinNoiseShaderBlock::Type>(s->noiseType()),
            pd->fBaseFrequency, s->numOctaves(),
            {pd->fStitchDataInit.fWidth, pd->fStitchDataInit.fHeight});
    d.fPermutationsProxy = std::move(perm);
    d.fNoiseProxy = std::move(noise);
    PerlinNoiseShaderBlock::AddBlock(kc, d);
}

void add_to_key(const KeyContext& kc, const SkPictureShader* s) {
    SkASSERT(s);
    Recorder* recorder = kc.recorder();
    SkMatrix totalM = kc.local2Dev().asM33();
    if (kc.localMatrix()) totalM.preConcat(*kc.localMatrix());
    auto info = SkPictureShader::CachedImageInfo::Make(
            s->tile(), totalM, kc.dstColorInfo().colorType(), kc.dstColorInfo().colorSpace(),
            recorder->priv().caps()->maxTextureSize(), SkSurfaceProps{});
    auto fail = [&](const char* msg) {
        SKIA_LOG_W("%s", msg);
        kc.paintParamsKeyBuilder()->addErrorBlock();
    };
    if (!info.success) return fail("Couldn't access PictureShaders' Image info");
    auto surface = Surface::Make(recorder, info.imageInfo, "PictureShaderTexture",
                                 Budgeted::kYes, Mipmapped::kNo, SkBackingFit::kExact, &info.props);
    if (!surface) return fail("Could not create surface to render PictureShader");
    sk_sp<SkImage> img = info.makeImage(std::move(surface), s->picture().get());
    if (!img) return fail("Couldn't create SkImage for PictureShader");
    const auto lm = SkMatrix::Scale(1.f / info.tileScale.width(), 1.f / info.tileScale.height());
    sk_sp<SkShader> imgShader = img->makeShader(
            s->tileModeX(), s->tileModeY(), SkSamplingOptions(s->filter()), &lm);
    if (!imgShader) return fail("Couldn't create SkImageShader for PictureShader");
    AddToKey(kc, imgShader.get());
}

void add_to_key(const KeyContext& kc, const SkRuntimeShader* s) {
    SkASSERT(s);
    add_runtime_effect_to_key(kc, s->effect(), s->uniformData(kc.dstColorInfo().colorSpace()),
                              s->children());
}

void add_to_key(const KeyContext& kc, const SkTransformShader*) {
    SKIA_LOG_W("Raster-only SkShader (SkTransformShader) encountered");
    kc.paintParamsKeyBuilder()->addErrorBlock();
}

void add_to_key(const KeyContext& kc, const SkTriColorShader*) {
    SKIA_LOG_W("Raster-only SkShader (SkTriColorShader) encountered");
    kc.paintParamsKeyBuilder()->addErrorBlock();
}

void add_to_key(const KeyContext& kc, const SkWorkingColorSpaceShader* s) {
    SkASSERT(s);
    const SkColorInfo& dst = kc.dstColorInfo();
    sk_sp<SkColorSpace> dstCS = dst.refColorSpace() ? dst.refColorSpace() : SkColorSpace::MakeSRGB();
    auto [inCS, outCS, workAT] = s->workingSpace(dstCS, dst.alphaType());
    KeyContext csCtx{kc, KeyGenFlags::kSpecializeColorSpaceXform};
    KeyContext workCtx = csCtx.withColorInfo({dst.colorType(), workAT, inCS});
    Compose(csCtx,
            [&]() { AddToKey(workCtx, s->shader().get()); },
            [&]() {
                ColorSpaceTransformBlock::AddBlock(
                        csCtx, {outCS.get(), workAT, dstCS.get(), dst.alphaType()});
            });
}

void add_gradient_to_key(const KeyContext& kc,
                         const SkGradientBaseShader* s,
                         SkPoint p0, SkPoint p1, float r0, float r1, float bias, float scale) {
    SkColor4fXformer xf(s, kc.dstColorInfo().colorSpace());
    const int count = xf.fColors.size();
    sk_sp<TextureProxy> proxy;
    const bool useSSBO = kc.caps()->storageBufferSupport();
    if (count > GradientShaderBlocks::GradientData::kNumInternalStorageStops && !useSSBO) {
        if (s->cachedBitmap().empty()) {
            SkBitmap bmp = skgpu::CreateGradientColorAndOffsetBitmap(
                    count, xf.fColors.begin(), xf.fPositions);
            if (bmp.empty()) {
                SKIA_LOG_W("Couldn't create GradientShader's color and offset bitmap");
                kc.paintParamsKeyBuilder()->addErrorBlock();
                return;
            }
            s->setCachedBitmap(bmp);
        }
        proxy = RecorderPriv::CreateCachedProxy(kc.recorder(), s->cachedBitmap(), "GradientTexture");
        if (!proxy) {
            SKIA_LOG_W("Couldn't create GradientShader's color and offset bitmap proxy");
            kc.paintParamsKeyBuilder()->addErrorBlock();
            return;
        }
    }
    const auto& interp = s->getInterpolation();
    GradientShaderBlocks::GradientData data(
            s->asGradient(), p0, p1, r0, r1, bias, scale, s->getTileMode(),
            count, xf.fColors.begin(), xf.fPositions, s, std::move(proxy), useSSBO, interp);
    bool inPremul = skia_rs_graphite_shaders_gradient_intermediate_premul(
            static_cast<int32_t>(interp.fColorSpace), static_cast<bool>(interp.fInPremul));
    const SkColorInfo& dst = kc.dstColorInfo();
    ColorSpaceTransformBlock::ColorSpaceTransformData csData(
            xf.fIntermediateColorSpace.get(),
            inPremul ? kPremul_SkAlphaType : kUnpremul_SkAlphaType,
            dst.colorSpace() ? dst.colorSpace() : sk_srgb_singleton(),
            dst.alphaType());
    Compose(kc, [&]() { GradientShaderBlocks::AddBlock(kc, data); },
                [&]() { ColorSpaceTransformBlock::AddBlock(kc, csData); });
}

void add_to_key(const KeyContext& kc, const SkGradientBaseShader* s) {
    SkASSERT(s);
    switch (s->asGradient()) {
        case SkShaderBase::GradientType::kLinear: {
            auto* g = static_cast<const SkLinearGradient*>(s);
            add_gradient_to_key(kc, s, g->start(), g->end(), 0, 0, 0, 0);
            return;
        }
        case SkShaderBase::GradientType::kRadial: {
            auto* g = static_cast<const SkRadialGradient*>(s);
            add_gradient_to_key(kc, s, g->center(), {0, 0}, g->radius(), 0, 0, 0);
            return;
        }
        case SkShaderBase::GradientType::kSweep: {
            auto* g = static_cast<const SkSweepGradient*>(s);
            add_gradient_to_key(kc, s, g->center(), {0, 0}, 0, 0, g->tBias(), g->tScale());
            return;
        }
        case SkShaderBase::GradientType::kConical: {
            auto* g = static_cast<const SkConicalGradient*>(s);
            float denom = (g->getType() != SkConicalGradient::Type::kRadial)
                                  ? g->getCenterX1() : g->getDiffRadius();
            add_gradient_to_key(kc, s, g->getStartCenter(), g->getEndCenter(),
                                g->getStartRadius() / denom, g->getEndRadius() / denom, 0, 0);
            return;
        }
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

void SolidColorShaderBlock::AddBlock(const KeyContext& kc, const SkPMColor4f& premulColor) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kSolidColorShader)
    kc.pipelineDataGatherer()->write(premulColor);
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kSolidColorShader);
}

void RGBPaintColorBlock::AddBlock(const KeyContext& kc) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kRGBPaintColor)
    kc.pipelineDataGatherer()->writePaintColor(kc.paintColor());
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kRGBPaintColor);
}

void AlphaOnlyPaintColorBlock::AddBlock(const KeyContext& kc) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kAlphaOnlyPaintColor)
    kc.pipelineDataGatherer()->writePaintColor(kc.paintColor());
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kAlphaOnlyPaintColor);
}

GradientShaderBlocks::GradientData::GradientData(SkShaderBase::GradientType type,
                                                 int numStops,
                                                 bool useStorageBuffer)
        : fType(type), fPoints{{0, 0}, {0, 0}}, fRadii{0, 0}, fBias(0), fScale(0)
        , fTM(SkTileMode::kClamp), fNumStops(numStops), fUseStorageBuffer(useStorageBuffer)
        , fSrcColors(nullptr), fSrcOffsets(nullptr) {
    sk_bzero(fColors, sizeof(fColors));
    sk_bzero(fOffsets, sizeof(fOffsets));
}

GradientShaderBlocks::GradientData::GradientData(SkShaderBase::GradientType type,
                                                 SkPoint p0, SkPoint p1, float r0, float r1,
                                                 float bias, float scale, SkTileMode tm,
                                                 int numStops, const SkPMColor4f* colors,
                                                 const float* offsets,
                                                 const SkGradientBaseShader* shader,
                                                 sk_sp<TextureProxy> proxy,
                                                 bool useStorageBuffer,
                                                 const SkGradient::Interpolation& interp)
        : fType(type), fBias(bias), fScale(scale), fTM(tm), fNumStops(numStops)
        , fUseStorageBuffer(useStorageBuffer), fSrcColors(colors), fSrcOffsets(offsets)
        , fSrcShader(shader), fInterpolation(interp) {
    SkASSERT(fNumStops >= 1);
    fPoints[0] = p0; fPoints[1] = p1;
    fRadii[0] = r0;  fRadii[1] = r1;
    if (fNumStops <= kNumInternalStorageStops) {
        skia_rs_graphite_shaders_pad_gradient_stops(
                reinterpret_cast<const float*>(colors), offsets, static_cast<size_t>(fNumStops),
                reinterpret_cast<float*>(fColors), fOffsets[0].ptr());
    } else if (!fUseStorageBuffer) {
        fColorsAndOffsetsProxy = std::move(proxy);
        SkASSERT(fColorsAndOffsetsProxy);
    }
}

void GradientShaderBlocks::AddBlock(const KeyContext& kc, const GradientData& d) {
    constexpr int kInternalLimit = GradientData::kNumInternalStorageStops;
    int bufferOffset = 0;
    if (d.fNumStops > kInternalLimit && kc.recorder()) {
        bool ok;
        if (d.fUseStorageBuffer) {
            SkASSERT(kc.drawContext() && kc.drawContext()->storageContext());
            auto [dst, off] = kc.drawContext()->storageContext()->allocateGradientData(
                    d.fNumStops, d.fSrcShader);
            if (dst) {
                SkASSERT(off >= 0);
                skia_rs_graphite_shaders_pack_gradient_buffer(
                        reinterpret_cast<const float*>(d.fSrcColors), d.fSrcOffsets,
                        static_cast<size_t>(d.fNumStops), dst);
            }
            bufferOffset = off;
            ok = bufferOffset >= 0;
        } else {
            kc.pipelineDataGatherer()->add(d.fColorsAndOffsetsProxy,
                                           {SkFilterMode::kNearest, SkTileMode::kClamp});
            ok = SkToBool(d.fColorsAndOffsetsProxy);
        }
        if (!ok) {
            kc.paintParamsKeyBuilder()->addErrorBlock();
            SKIA_LOG_W("Couldn't upload large gradient color stop data");
            return;
        }
    }

    auto id = static_cast<BuiltInCodeSnippetID>(skia_rs_graphite_shaders_select_gradient_snippet(
            static_cast<int32_t>(d.fType), d.fNumStops, d.fUseStorageBuffer));
    if (d.fType != SkShaderBase::GradientType::kNone) {
        BEGIN_WRITE_UNIFORMS(kc, id)
        auto* g = kc.pipelineDataGatherer();
        if (d.fNumStops <= 4) {
            g->writeArray(SkSpan{d.fColors, 4});
            g->write(d.fOffsets[0]);
        } else if (d.fNumStops <= kInternalLimit) {
            g->writeArray(SkSpan{d.fColors, 8});
            g->writeArray(SkSpan{d.fOffsets, 2});
        }
        if (d.fType == SkShaderBase::GradientType::kSweep) {
            g->write(d.fBias);
            g->write(d.fScale);
        } else if (d.fType == SkShaderBase::GradientType::kConical) {
            FfiConicalParams cp = skia_rs_graphite_shaders_compute_conical_params(
                    d.fPoints[0].fX, d.fPoints[0].fY, d.fPoints[1].fX, d.fPoints[1].fY,
                    d.fRadii[0], d.fRadii[1]);
            g->write(d.fRadii[0]);
            g->write(cp.d_radius);
            g->write(cp.a);
            g->write(cp.inv_a);
        }
        if (d.fNumStops > kInternalLimit) {
            g->write(d.fNumStops);
            if (d.fUseStorageBuffer) g->write(bufferOffset);
        }
        g->write(static_cast<int>(d.fTM));
        g->write(static_cast<int>(d.fInterpolation.fColorSpace));
        g->write(static_cast<int>(static_cast<bool>(d.fInterpolation.fInPremul)));
    } else {
        SkDEBUGFAIL("Expected a gradient shader, but it wasn't one.");
    }
    kc.paintParamsKeyBuilder()->addBlock(id);
}

void LocalMatrixShaderBlock::BeginBlock(const KeyContext& kc, const LMShaderData& d) {
    const SkMatrix& m = d.fLocalMatrix;
    auto* g = kc.pipelineDataGatherer();
    if (m.hasPerspective()) {
        kc.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kLocalMatrixShaderPersp);
        BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kLocalMatrixShaderPersp)
        g->write(m);
    } else {
        kc.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kLocalMatrixShader);
        BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kLocalMatrixShader)
        g->write(SkV4{m.getScaleX(), m.getSkewY(), m.getSkewX(), m.getScaleY()});
        g->write(SkV2{m.getTranslateX(), m.getTranslateY()});
    }
}

ImageShaderBlock::ImageData::ImageData(const SkSamplingOptions& sampling,
                                       SkTileMode tmX, SkTileMode tmY,
                                       SkISize imgSize, SkRect subset,
                                       ImmutableSamplerInfo info)
        : fSampling(sampling), fTileModes{tmX, tmY}, fImgSize(imgSize)
        , fSubset(subset), fImmutableSamplerInfo(info) {}

void ImageShaderBlock::AddBlock(const KeyContext& kc, const ImageData& d) {
    if (kc.recorder() && !d.fTextureProxy) {
        kc.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }
    const Caps* caps = kc.caps();
    FfiImageSnippetSel sel = skia_rs_graphite_shaders_select_image_snippet(
            d.fSampling.useCubic, static_cast<int32_t>(d.fTileModes.first),
            static_cast<int32_t>(d.fTileModes.second), d.fImgSize.width(), d.fImgSize.height(),
            to_vec4(d.fSubset), caps->clampToBorderSupport());
    auto id = static_cast<BuiltInCodeSnippetID>(sel.snippet_id);
    auto* g = kc.pipelineDataGatherer();

    if (sel.do_hw) {
        CoordNormalizeShaderBlock::BeginBlock(
                kc, CoordNormalizeShaderBlock::CoordNormalizeData(SkSize::Make(d.fImgSize)));
        kc.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kHWImageShader);
    } else {
        BEGIN_WRITE_UNIFORMS(kc, id)
        g->write(inv_size(d.fImgSize));
        if (id == BuiltInCodeSnippetID::kImageShaderClamp) {
            FfiShaderVec4 r = skia_rs_graphite_shaders_clamp_subset_inset(
                    to_vec4(d.fSubset), static_cast<int32_t>(d.fSampling.filter), kLegacyInset);
            g->write(SkRect::MakeLTRB(r.vals[0], r.vals[1], r.vals[2], r.vals[3]));
        } else {
            g->write(d.fSubset);
            g->write(SkTo<int>(d.fTileModes.first));
            g->write(SkTo<int>(d.fTileModes.second));
            if (id == BuiltInCodeSnippetID::kCubicImageShader) {
                g->writeHalf(SkImageShader::CubicResamplerMatrix(
                        d.fSampling.cubic.B, d.fSampling.cubic.C));
            } else {
                g->write(SkTo<int>(d.fSampling.filter));
            }
        }
        kc.paintParamsKeyBuilder()->beginBlock(id);
    }

    ImmutableSamplerInfo info = d.fTextureProxy
            ? caps->getImmutableSamplerInfo(d.fTextureProxy->textureInfo())
            : d.fImmutableSamplerInfo;
    auto tileModes = sel.do_hw ? d.fTileModes
                               : std::make_pair(SkTileMode::kClamp, SkTileMode::kClamp);
    SamplerDesc desc{d.fSampling, tileModes, info};
    g->add(d.fTextureProxy, desc);
    add_sampler_data_to_key(kc, desc);
    kc.paintParamsKeyBuilder()->endBlock();
    if (sel.do_hw) kc.paintParamsKeyBuilder()->endBlock();
}

YUVImageShaderBlock::ImageData::ImageData(const SkSamplingOptions& sampling,
                                          SkTileMode tmX, SkTileMode tmY,
                                          SkISize imgSize, SkRect subset)
        : fSampling(sampling), fSamplingUV(sampling), fTileModes{tmX, tmY}
        , fImgSize(imgSize), fImgSizeUV(imgSize), fSubset(subset) {}

void YUVImageShaderBlock::AddBlock(const KeyContext& kc, const ImageData& d) {
    const bool ok = d.fPacked ? SkToBool(d.fTextureProxies[0])
                              : (d.fTextureProxies[0] && d.fTextureProxies[1] &&
                                 d.fTextureProxies[2] && d.fTextureProxies[3]);
    if (kc.recorder() && !ok) {
        kc.paintParamsKeyBuilder()->addErrorBlock();
        return;
    }
    const bool doHw = !d.fSampling.useCubic &&
                      skia_rs_graphite_shaders_can_do_yuv_hw_tiling(
                              static_cast<int32_t>(d.fTileModes.first),
                              static_cast<int32_t>(d.fTileModes.second),
                              d.fImgSize.width(), d.fImgSize.height(),
                              d.fImgSizeUV.width(), d.fImgSizeUV.height(),
                              to_vec4(d.fSubset), kc.caps()->clampToBorderSupport());
    const bool noSwiz = d.fChannelSelect[0].x == 1 && d.fChannelSelect[1].x == 1 &&
                        d.fChannelSelect[2].x == 1 && d.fChannelSelect[3].x == 1;
    auto uvTM = std::make_pair(
            d.fTileModes.first == SkTileMode::kDecal ? SkTileMode::kClamp : d.fTileModes.first,
            d.fTileModes.second == SkTileMode::kDecal ? SkTileMode::kClamp : d.fTileModes.second);
    auto yaTM = doHw ? d.fTileModes : std::make_pair(SkTileMode::kClamp, SkTileMode::kClamp);
    auto* g = kc.pipelineDataGatherer();
    g->add(d.fTextureProxies[0], {d.fSampling, yaTM});
    if (!d.fPacked) {
        g->add(d.fTextureProxies[1], {d.fSamplingUV, uvTM});
        g->add(d.fTextureProxies[2], {d.fSamplingUV, uvTM});
        g->add(d.fTextureProxies[3], {d.fSampling, yaTM});
    }
    auto id = static_cast<BuiltInCodeSnippetID>(skia_rs_graphite_shaders_select_yuv_snippet(
            d.fPacked, d.fSampling.useCubic, doHw, noSwiz));
    write_yuv_uniforms(kc, id, d);
    kc.paintParamsKeyBuilder()->addBlock(id);
}

void CoordNormalizeShaderBlock::BeginBlock(const KeyContext& kc, const CoordNormalizeData& d) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kCoordNormalizeShader)
    kc.pipelineDataGatherer()->write(d.fInvDimensions);
    kc.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kCoordNormalizeShader);
}

void CoordClampShaderBlock::BeginBlock(const KeyContext& kc, const CoordClampData& d) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kCoordClampShader)
    kc.pipelineDataGatherer()->write(d.fSubset);
    kc.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kCoordClampShader);
}

void DitherShaderBlock::AddBlock(const KeyContext& kc, const DitherData& d) {
    auto* g = kc.pipelineDataGatherer();
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kDitherShader)
    g->writeHalf(d.fRange);
    SkASSERT(d.fLUTProxy || !kc.recorder());
    g->add(d.fLUTProxy, {SkFilterMode::kNearest, SkTileMode::kRepeat});
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kDitherShader);
}

void PerlinNoiseShaderBlock::AddBlock(const KeyContext& kc, const PerlinNoiseData& d) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kPerlinNoiseShader)
    auto* g = kc.pipelineDataGatherer();
    g->write(d.fBaseFrequency);
    g->write(d.fStitchData);
    g->write(static_cast<int>(d.fType));
    g->write(d.fNumOctaves);
    g->write(static_cast<int>(d.stitching()));
    static const std::pair<SkTileMode, SkTileMode> kRepeatX = {SkTileMode::kRepeat, SkTileMode::kClamp};
    g->add(d.fPermutationsProxy, {SkFilterMode::kNearest, kRepeatX});
    g->add(d.fNoiseProxy, {SkFilterMode::kNearest, kRepeatX});
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPerlinNoiseShader);
}

void BlendComposeBlock::BeginBlock(const KeyContext& kc) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kBlendCompose)
    kc.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kBlendCompose);
}

void PorterDuffBlenderBlock::AddBlock(const KeyContext& kc, SkSpan<const float> c) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kPorterDuffBlender)
    SkASSERT(c.size() == 4);
    kc.pipelineDataGatherer()->writeHalf(SkV4{c[0], c[1], c[2], c[3]});
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPorterDuffBlender);
}

void HSLCBlenderBlock::AddBlock(const KeyContext& kc, SkSpan<const float> c) {
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kHSLCBlender)
    SkASSERT(c.size() == 2);
    kc.pipelineDataGatherer()->writeHalf(SkV2{c[0], c[1]});
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kHSLCBlender);
}

void ComposeBlock::BeginBlock(const KeyContext& kc) {
    kc.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kCompose);
}

void MatrixColorFilterBlock::AddBlock(const KeyContext& kc, const MatrixColorFilterData& d) {
    auto id = d.fInHSLA ? BuiltInCodeSnippetID::kHSLMatrixColorFilter
                        : BuiltInCodeSnippetID::kMatrixColorFilter;
    BEGIN_WRITE_UNIFORMS(kc, id)
    auto* g = kc.pipelineDataGatherer();
    g->writeHalf(d.fMatrix);
    g->writeHalf(d.fTranslate);
    if (!d.fInHSLA) {
        g->writeHalf(d.fClamp ? SkV2{0.f, 1.f} : SkV2{-65504.f, 65504.f});
    }
    kc.paintParamsKeyBuilder()->addBlock(id);
}

void TableColorFilterBlock::AddBlock(const KeyContext& kc, const TableColorFilterData& d) {
    SkASSERT(d.fTextureProxy || !kc.recorder());
    BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kTableColorFilter)
    kc.pipelineDataGatherer()->add(d.fTextureProxy, {SkFilterMode::kNearest, SkTileMode::kClamp});
    kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kTableColorFilter);
}

ColorSpaceTransformBlock::ColorSpaceTransformData::ColorSpaceTransformData(
        const SkColorSpace* src, SkAlphaType srcAT, const SkColorSpace* dst, SkAlphaType dstAT)
        : fSteps(src, srcAT, dst, dstAT) {}

void ColorSpaceTransformBlock::AddBlock(const KeyContext& kc, const ColorSpaceTransformData& data) {
    const SkColorSpaceXformSteps& steps = data.fSteps;
    RsCsXformInput inp{};
    inp.is_alpha_only = data.fIsAlphaOnly;
    for (int i = 0; i < 4; ++i) inp.read_swizzle[i] = static_cast<uint8_t>(data.fReadSwizzle[i]);
    inp.key_gen_flags = static_cast<uint8_t>(kc.flags().value());
    inp.unpremul = steps.fFlags.unpremul;
    inp.linearize = steps.fFlags.linearize;
    inp.src_ootf_flag = steps.fFlags.src_ootf;
    inp.gamut_transform = steps.fFlags.gamut_transform;
    inp.dst_ootf_flag = steps.fFlags.dst_ootf;
    inp.encode = steps.fFlags.encode;
    inp.premul = steps.fFlags.premul;
    if (steps.fFlags.linearize) {
        inp.src_tf_type = static_cast<int32_t>(skcms_TransferFunction_getType(&steps.fSrcTF));
        std::memcpy(inp.src_tf, &steps.fSrcTF, sizeof(inp.src_tf));
    }
    if (steps.fFlags.encode) {
        inp.dst_tf_inv_type = static_cast<int32_t>(skcms_TransferFunction_getType(&steps.fDstTFInv));
        std::memcpy(inp.dst_tf_inv, &steps.fDstTFInv, sizeof(inp.dst_tf_inv));
    }
    if (steps.fFlags.src_ootf) std::memcpy(inp.src_ootf, steps.fSrcOotf, sizeof(inp.src_ootf));
    if (steps.fFlags.dst_ootf) std::memcpy(inp.dst_ootf, steps.fDstOotf, sizeof(inp.dst_ootf));
    if (steps.fFlags.gamut_transform) {
        std::memcpy(inp.src_to_dst_matrix, steps.fSrcToDstMatrix, sizeof(inp.src_to_dst_matrix));
    }

    RsCsXformStage stages[5];
    size_t n = skia_rs_graphite_shaders_plan_csxform(&inp, stages, 5);
    SkASSERT(n <= 5);
    auto* g = kc.pipelineDataGatherer();
    for (size_t i = 0; i < n; ++i) {
        const RsCsXformStage& st = stages[i];
        auto id = static_cast<BuiltInCodeSnippetID>(st.snippet_id);
        switch (id) {
            case BuiltInCodeSnippetID::kCSXform_AlphaOnly:
            case BuiltInCodeSnippetID::kCSXform_PreAlpha:
            case BuiltInCodeSnippetID::kCSXform_PostAlpha: {
                BEGIN_WRITE_UNIFORMS(kc, id)
                g->writeHalf(st.mode);
                break;
            }
            case BuiltInCodeSnippetID::kCSXform_sRGB: {
                BEGIN_WRITE_UNIFORMS(kc, id)
                g->write(SkV4{st.v4[0], st.v4[1], st.v4[2], st.v4[3]});
                g->write(SkV3{st.v3_b[0], st.v3_b[1], st.v3_b[2]});
                break;
            }
            case BuiltInCodeSnippetID::kCSXform_PQ: {
                BEGIN_WRITE_UNIFORMS(kc, id)
                g->write(SkV3{st.v3_a[0], st.v3_a[1], st.v3_a[2]});
                g->write(SkV3{st.v3_b[0], st.v3_b[1], st.v3_b[2]});
                break;
            }
            case BuiltInCodeSnippetID::kCSXform_HLG:
            case BuiltInCodeSnippetID::kCSXform_HLGInv: {
                BEGIN_WRITE_UNIFORMS(kc, id)
                g->write(SkV4{st.v4[0], st.v4[1], st.v4[2], st.v4[3]});
                g->write(SkV3{st.v3_a[0], st.v3_a[1], st.v3_a[2]});
                g->write(SkV3{st.v3_b[0], st.v3_b[1], st.v3_b[2]});
                break;
            }
            case BuiltInCodeSnippetID::kCSXform_Gamut: {
                BEGIN_WRITE_UNIFORMS(kc, id)
                const float* m = st.gamut_row_major;
                g->writeHalf(SkMatrix::MakeAll(m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]));
                break;
            }
            default: break;
        }
    }

    auto* b = kc.paintParamsKeyBuilder();
    if (n == 0) {
        b->addBlock(BuiltInCodeSnippetID::kPriorOutput);
    } else {
        for (size_t i = 0; i + 1 < n; ++i) {
            b->beginBlock(BuiltInCodeSnippetID::kCompose);
            b->addBlock(static_cast<BuiltInCodeSnippetID>(stages[i].snippet_id));
        }
        b->addBlock(static_cast<BuiltInCodeSnippetID>(stages[n - 1].snippet_id));
        for (size_t i = 0; i + 1 < n; ++i) b->endBlock();
    }
}

void AddAnalyticClip(const KeyContext& kc, const NonMSAAClip& clip) {
    SkASSERT(!clip.isEmpty());
    if (sk_sp<TextureProxy> atlasTex = clip.fAtlasClip.fAtlasTexture) {
        BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kAnalyticAndAtlasClip)
        add_analytic_clip_data(kc, clip.fAnalyticClip);
        add_atlas_clip_data(kc, clip.fAtlasClip);
        kc.paintParamsKeyBuilder()->beginBlock(BuiltInCodeSnippetID::kAnalyticAndAtlasClip);
        SamplerDesc desc{SkSamplingOptions(SkFilterMode::kNearest, SkMipmapMode::kNone),
                         {SkTileMode::kClamp, SkTileMode::kClamp},
                         kc.caps()->getImmutableSamplerInfo(atlasTex->textureInfo())};
        kc.pipelineDataGatherer()->add(std::move(atlasTex), desc);
        kc.paintParamsKeyBuilder()->endBlock();
    } else {
        BEGIN_WRITE_UNIFORMS(kc, BuiltInCodeSnippetID::kAnalyticClip)
        add_analytic_clip_data(kc, clip.fAnalyticClip);
        kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kAnalyticClip);
    }
}

void AddPrimitiveColor(const KeyContext& kc, bool skipColorXform,
                       SkColorSpace* primCS, SkAlphaType primAT) {
    if (skipColorXform) {
        kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPrimitiveColor);
        return;
    }
    ColorSpaceTransformBlock::ColorSpaceTransformData toDst(
            primCS ? primCS : sk_srgb_singleton(), primAT,
            kc.dstColorInfo().colorSpace(), kc.dstColorInfo().alphaType());
    Compose(kc, [&]() { kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPrimitiveColor); },
                [&]() { ColorSpaceTransformBlock::AddBlock(kc, toDst); });
}

void AddBlendModeColorFilter(const KeyContext& kc, SkBlendMode bm, const SkPMColor4f& srcColor) {
    Blend(kc, [&]() { AddBlendMode(kc, bm); },
              [&]() { SolidColorShaderBlock::AddBlock(kc, srcColor); },
              [&]() { kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput); });
}

RuntimeEffectBlock::ShaderData::ShaderData(sk_sp<const SkRuntimeEffect> effect)
        : fEffect(std::move(effect)) {}
RuntimeEffectBlock::ShaderData::ShaderData(sk_sp<const SkRuntimeEffect> effect,
                                           sk_sp<const SkData> uniforms)
        : fEffect(std::move(effect)), fUniforms(std::move(uniforms)) {}
bool RuntimeEffectBlock::ShaderData::operator==(const ShaderData& rhs) const {
    return fEffect == rhs.fEffect &&
           (fUniforms ? fUniforms->equals(rhs.fUniforms.get()) : (fUniforms == rhs.fUniforms));
}

bool RuntimeEffectBlock::BeginBlock(const KeyContext& kc, const ShaderData& d) {
    ShaderCodeDictionary* dict = kc.dict();
    int id = dict->findOrCreateRuntimeEffectSnippet(d.fEffect.get());
    if (id < 0) return false;
    if (SkKnownRuntimeEffects::IsUserDefinedRuntimeEffect(id)) {
        kc.rtEffectDict()->set(id, d.fEffect);
    }
    const ShaderSnippet* entry = dict->getEntry(id);
    if (!entry) return false;
    if (d.fUniforms) {
        auto* g = kc.pipelineDataGatherer();
        SkDEBUGCODE(UniformExpectationsValidator uev(g, entry->fUniforms);)
        auto rtsUniforms = d.fEffect->uniforms();
        const uint8_t* base = d.fUniforms->bytes();
        for (size_t i = 0; i < rtsUniforms.size(); ++i) {
            g->write(entry->fUniforms[i], SK_UNSAFE_TODO(base + rtsUniforms[i].offset));
        }
    }
    kc.paintParamsKeyBuilder()->beginBlock(id);
    return true;
}

void RuntimeEffectBlock::AddNoOpEffect(const KeyContext& kc, SkRuntimeEffect* e) {
    if (e->allowShader()) {
        SolidColorShaderBlock::AddBlock(kc, SK_PMColor4fTRANSPARENT);
    } else if (e->allowColorFilter()) {
        kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
    } else {
        SkASSERT(e->allowBlender());
        AddFixedBlendMode(kc, SkBlendMode::kSrcOver);
    }
}

void RuntimeEffectBlock::HandleIntrinsics(const KeyContext& kc, const SkRuntimeEffect* e) {
    if (SkRuntimeEffectPriv::UsesColorTransform(e)) {
        SkColorSpace* dstCS = kc.dstColorInfo().colorSpace();
        if (!dstCS) dstCS = sk_srgb_linear_singleton();
        KeyContext csCtx{kc, KeyGenFlags::kSpecializeColorSpaceXform};
        ColorSpaceTransformBlock::AddBlock(
                csCtx, {dstCS, kOpaque_SkAlphaType, sk_srgb_linear_singleton(), kOpaque_SkAlphaType});
        ColorSpaceTransformBlock::AddBlock(
                csCtx, {sk_srgb_linear_singleton(), kOpaque_SkAlphaType, dstCS, kOpaque_SkAlphaType});
    }
}

void AddToKey(const KeyContext& kc, const SkBlender* b) {
    if (!b) { SkASSERT(false); AddFixedBlendMode(kc, SkBlendMode::kSrcOver); return; }
    switch (as_BB(b)->type()) {
#define M(type) case SkBlenderBase::BlenderType::k##type: \
                    add_to_key(kc, static_cast<const Sk##type##Blender*>(b)); return;
        SK_ALL_BLENDERS(M)
#undef M
    }
    SkUNREACHABLE;
}

void AddToKey(const KeyContext& kc, const SkColorFilter* f) {
    if (!f) { SkASSERT(false); kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput); return; }
    switch (as_CFB(f)->type()) {
        case SkColorFilterBase::Type::kNoop:
            kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
            return;
#define M(type) case SkColorFilterBase::Type::k##type: \
                    add_to_key(kc, static_cast<const Sk##type##ColorFilter*>(f)); return;
        SK_ALL_COLOR_FILTERS(M)
#undef M
    }
    SkUNREACHABLE;
}

void AddToKey(const KeyContext& kc, const SkShader* s) {
    if (!s) { SkASSERT(false); SolidColorShaderBlock::AddBlock(kc, SK_PMColor4fTRANSPARENT); return; }
    switch (as_SB(s)->type()) {
#define M(type) case SkShaderBase::ShaderType::k##type: \
                    add_to_key(kc, static_cast<const Sk##type##Shader*>(s)); return;
        SK_ALL_SHADERS(M)
#undef M
    }
    SkUNREACHABLE;
}

void AddToKey(const KeyContext& kc, const PaintParams::SimpleImage& img) {
    add_local_matrix_to_key(
            kc, img.fLocalMatrix ? *img.fLocalMatrix : SkMatrix::I(),
            get_image_origin_matrix(img.fImage),
            [&](const KeyContext& c) {
                add_image_to_key(c, img.fImage, img.fSubset, img.fSamplingOptions,
                                 SkTileMode::kClamp, SkTileMode::kClamp, false);
            });
}

void AddFixedBlendMode(const KeyContext& kc, SkBlendMode bm) {
    SkASSERT(bm <= SkBlendMode::kLastMode);
    kc.paintParamsKeyBuilder()->addBlock(
            static_cast<BuiltInCodeSnippetID>(kFixedBlendIDOffset + static_cast<int>(bm)));
}

void AddBlendMode(const KeyContext& kc, SkBlendMode bm) {
    FfiBlendModeClass cls = skia_rs_graphite_shaders_classify_blend_mode(static_cast<int32_t>(bm));
    if (cls.kind == 0) {
        PorterDuffBlenderBlock::AddBlock(kc, SkSpan<const float>(cls.coeffs, 4));
    } else if (cls.kind == 1) {
        HSLCBlenderBlock::AddBlock(kc, SkSpan<const float>(cls.coeffs, 2));
    } else {
        AddFixedBlendMode(kc, bm);
    }
}

void AddDitherBlock(const KeyContext& kc, SkColorType ct) {
    static const SkBitmap gLUT = skgpu::MakeDitherLUT();
    sk_sp<TextureProxy> proxy = RecorderPriv::CreateCachedProxy(kc.recorder(), gLUT, "DitherLUT");
    if (kc.recorder() && !proxy) {
        SKIA_LOG_W("Couldn't create dither shader's LUT");
        kc.paintParamsKeyBuilder()->addBlock(BuiltInCodeSnippetID::kPriorOutput);
        return;
    }
    DitherShaderBlock::AddBlock(kc, {skgpu::DitherRangeForConfig(ct), std::move(proxy)});
}

void MeshShaderBlock::AddBlock(const KeyContext& kc,
                               const SkMeshSpecification* spec,
                               SkSpan<const SkRuntimeEffect::ChildPtr> children) {
    int id = kc.dict()->findOrCreateMeshSnippet(spec);
    kc.rtEffectDict()->set(id, sk_ref_sp(spec));
    kc.paintParamsKeyBuilder()->beginBlock(id);
    SkSpan<const SkRuntimeEffect::Child> childInfo = spec->children();
    SkASSERT(children.size() == childInfo.size());
    for (size_t i = 0; i < children.size(); ++i) {
        add_child_to_key(kc, kc.forMeshSpecChild(), children[i], childInfo[i].type);
    }
    kc.paintParamsKeyBuilder()->endBlock();
}

}  // namespace skgpu::graphite
