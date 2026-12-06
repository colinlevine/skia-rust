/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (`skia-rs-graphite-core`):
//   Caps, TextureFormat, TextureFormatXferFn.

#include "include/core/SkCapabilities.h"
#include "include/core/SkColor.h"
#include "include/core/SkColorType.h"
#include "include/core/SkSpan.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/ShaderErrorHandler.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkColorSpaceXformSteps.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/core/SkRasterPipeline.h"
#include "src/core/SkRasterPipelineOpContexts.h"
#include "src/core/SkRasterPipelineOpList.h"
#include "src/core/SkRectMemcpy.h"
#include "src/core/SkSwizzlePriv.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ContextOptionsPriv.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureFormatXferFn.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/rust_bridge/gen/skia_rs_graphite_core.h"
#include "src/sksl/SkSLUtil.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <optional>
#include <utility>

static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kUnsupported) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kRGBA8) == 19);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kExternal) == 46);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kD32F_S8) == 51);
static_assert(skgpu::graphite::kTextureFormatCount == 52);

namespace {

#ifndef SKIA_RS_U_skgpu_Swizzle_anonymous_swizzle_from_key_uint16__e45f20
#define SKIA_RS_U_skgpu_Swizzle_anonymous_swizzle_from_key_uint16__e45f20
inline skgpu::Swizzle swizzle_from_key(uint16_t key) {
    char s[4];
    for (int i = 0; i < 4; ++i) {
        switch ((key >> (i * 4)) & 0xF) {
            case 0: s[i] = 'r'; break;
            case 1: s[i] = 'g'; break;
            case 2: s[i] = 'b'; break;
            case 3: s[i] = 'a'; break;
            case 4: s[i] = '0'; break;
            default: s[i] = '1'; break;
        }
    }
    return skgpu::Swizzle(s);
}
#endif

inline FfiColorSpaceXformFlags to_ffi_cs(const SkColorSpaceXformSteps::Flags& f) {
    return FfiColorSpaceXformFlags{f.unpremul, f.linearize, f.src_ootf, f.gamut_transform,
                                   f.dst_ootf, f.encode, f.premul};
}

inline SkColorSpaceXformSteps::Flags from_ffi_cs(const FfiColorSpaceXformFlags& f) {
    SkColorSpaceXformSteps::Flags out;
    out.unpremul = f.unpremul;
    out.linearize = f.linearize;
    out.src_ootf = f.src_ootf;
    out.gamut_transform = f.gamut_transform;
    out.dst_ootf = f.dst_ootf;
    out.encode = f.encode;
    out.premul = f.premul;
    return out;
}

}  // anonymous namespace

namespace skgpu::graphite {

// ============================================================================
// 1. TextureFormat
// ============================================================================

const char* TextureFormatName(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_name(static_cast<uint8_t>(format));
}
SkTextureCompressionType TextureFormatCompressionType(TextureFormat format) {
    return static_cast<SkTextureCompressionType>(
            skia_rs_graphite_core_texture_format_compression_type(static_cast<uint8_t>(format)));
}
TextureFormat CompressionTypeToTextureFormat(SkTextureCompressionType type) {
    return static_cast<TextureFormat>(
            skia_rs_graphite_core_compression_type_to_texture_format(static_cast<int32_t>(type)));
}
int TextureFormatBytesPerBlock(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_bytes_per_block(static_cast<uint8_t>(format));
}
uint32_t TextureFormatChannelMask(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_channel_mask(static_cast<uint8_t>(format));
}
bool TextureFormatAutoClamps(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_auto_clamps(static_cast<uint8_t>(format));
}
bool TextureFormatIsFloatingPoint(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_is_floating_point(static_cast<uint8_t>(format));
}
bool TextureFormatIsDepthOrStencil(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_is_depth_or_stencil(static_cast<uint8_t>(format));
}
bool TextureFormatHasDepth(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_has_depth(static_cast<uint8_t>(format));
}
bool TextureFormatHasStencil(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_has_stencil(static_cast<uint8_t>(format));
}
bool TextureFormatIsMultiplanar(TextureFormat format) {
    return skia_rs_graphite_core_texture_format_is_multiplanar(static_cast<uint8_t>(format));
}
Swizzle ReadSwizzleForColorType(SkColorType ct, TextureFormat format) {
    return swizzle_from_key(skia_rs_graphite_core_read_swizzle_for_color_type(
            static_cast<int32_t>(ct), static_cast<uint8_t>(format)));
}
std::optional<skgpu::Swizzle> WriteSwizzleForColorType(SkColorType ct, TextureFormat format) {
    uint16_t key = 0;
    if (!skia_rs_graphite_core_write_swizzle_for_color_type(
                static_cast<int32_t>(ct), static_cast<uint8_t>(format), &key)) {
        return std::nullopt;
    }
    return swizzle_from_key(key);
}
SkSpan<const TextureFormat> PreferredTextureFormats(SkColorType ct) {
    size_t len = 0;
    const uint8_t* ptr =
            skia_rs_graphite_core_preferred_texture_formats(static_cast<int32_t>(ct), &len);
    return (ptr && len) ? SkSpan<const TextureFormat>(reinterpret_cast<const TextureFormat*>(ptr), len)
                        : SkSpan<const TextureFormat>{};
}
std::pair<SkColorType, SkEnumBitMask<FormatXferOp>> TextureFormatColorTypeInfo(TextureFormat format) {
    FfiColorTypeInfo info =
            skia_rs_graphite_core_texture_format_color_type_info(static_cast<uint8_t>(format));
    return {static_cast<SkColorType>(info.color_type), static_cast<FormatXferOp>(info.ops)};
}
bool AreColorTypeAndFormatCompatible(SkColorType targetColorType, TextureFormat format) {
    return skia_rs_graphite_core_are_color_type_and_format_compatible(
            static_cast<int32_t>(targetColorType), static_cast<uint8_t>(format));
}

// ============================================================================
// 2. TextureFormatXferFn
// ============================================================================

template <typename... RPModifiers>
sk_sp<TextureFormatXferFn::RPOps> TextureFormatXferFn::RPOps::Make(
        SkColorType srcColorType, SkColorType dstColorType, uint8_t*, RPModifiers... args) {
    auto build = [&](const FfiXferPlan& plan, const SkColorSpaceXformSteps& origCsSteps)
            -> sk_sp<RPOps> {
        if (plan.rp_mode == 0) { return nullptr; }
        sk_sp<RPOps> ops{new RPOps(plan.rp_src_bpp, plan.rp_dst_bpp)};
        if (plan.rp_mode == 1) { ops->fSwizzler = SkOpts::RGBA_to_rgbA; return ops; }
        if (plan.rp_mode == 2) { ops->fSwizzler = SkOpts::RGBA_to_bgrA; return ops; }

        ops->fRP.appendLoad(srcColorType, &ops->fSrcCtx);
        SkColorSpaceXformSteps csSteps = origCsSteps;
        csSteps.fFlags = from_ffi_cs(plan.cs_flags);
        const Swizzle swz = swizzle_from_key(plan.rp_swizzle_key);
        auto applyCs = [&]() {
            if (SkToBool(csSteps)) {
                ops->fArena.make<SkColorSpaceXformSteps>(csSteps)->apply(&ops->fRP);
            }
        };
        auto applyLum = [&]() {
            if (plan.rp_luminance) {
                ops->fRP.append(SkRasterPipelineOp::bt709_luminance_or_luma_to_alpha);
            }
        };
        if (plan.is_cpu_to_gpu) {
            applyCs(); applyLum(); swz.apply(&ops->fRP);
        } else {
            swz.apply(&ops->fRP); applyCs(); applyLum();
        }
        ops->fRP.appendStore(dstColorType, &ops->fDstCtx);
        return ops;
    };
    return build(args...);
}

std::optional<TextureFormatXferFn> TextureFormatXferFn::MakeCpuToGpu(
        SkColorType srcCT, const SkColorSpaceXformSteps& csSteps,
        TextureFormat dstFormat, Swizzle dstReadSwizzle) {
    FfiXferPlan plan = skia_rs_graphite_core_xfer_plan_cpu_to_gpu(
            static_cast<int32_t>(srcCT), to_ffi_cs(csSteps.fFlags),
            static_cast<uint8_t>(dstFormat), dstReadSwizzle.asKey());
    if (!plan.valid) { return std::nullopt; }
    auto rp = RPOps::Make(static_cast<SkColorType>(plan.rp_src_ct),
                          static_cast<SkColorType>(plan.rp_dst_ct), nullptr, plan, csSteps);
    return TextureFormatXferFn(static_cast<TextureFormat>(plan.format),
                               plan.pre_ops, std::move(rp), plan.post_ops);
}

std::optional<TextureFormatXferFn> TextureFormatXferFn::MakeGpuToCpu(
        TextureFormat srcFormat, Swizzle srcReadSwizzle,
        const SkColorSpaceXformSteps& csSteps, SkColorType dstCT) {
    FfiXferPlan plan = skia_rs_graphite_core_xfer_plan_gpu_to_cpu(
            static_cast<uint8_t>(srcFormat), srcReadSwizzle.asKey(),
            to_ffi_cs(csSteps.fFlags), static_cast<int32_t>(dstCT));
    if (!plan.valid) { return std::nullopt; }
    auto rp = RPOps::Make(static_cast<SkColorType>(plan.rp_src_ct),
                          static_cast<SkColorType>(plan.rp_dst_ct), nullptr, plan, csSteps);
    return TextureFormatXferFn(static_cast<TextureFormat>(plan.format),
                               plan.pre_ops, std::move(rp), plan.post_ops);
}

std::optional<TextureFormatXferFn> TextureFormatXferFn::MakeIdentity(TextureFormat format) {
    FfiXferPlan plan = skia_rs_graphite_core_xfer_plan_identity(static_cast<uint8_t>(format));
    if (!plan.valid) { return std::nullopt; }
    return TextureFormatXferFn(static_cast<TextureFormat>(plan.format), 0, nullptr, 0);
}

int TextureFormatXferFn::getRowInvokeCount(int* width, int* height,
                                           size_t srcRowBytes, size_t dstRowBytes) const {
    FfiRowInvokePlan plan = skia_rs_graphite_core_xfer_compute_row_invoke_plan(
            static_cast<uint8_t>(fFormat), fPreOps, fPostOps, SkToBool(fRP),
            fRP && SkToBool(fRP->fSwizzler), !fRP || fRP->fRP.empty(),
            fRP ? fRP->fSrcBpp : 0, fRP ? fRP->fDstBpp : 0,
            *width, *height, srcRowBytes, dstRowBytes);
    if (fRP) {
        fRP->fSrcCtx.stride = plan.src_stride_px;
        fRP->fDstCtx.stride = plan.dst_stride_px;
    }
    *width = plan.adjusted_width;
    *height = plan.adjusted_height;
    return plan.row_invoke_count;
}

void TextureFormatXferFn::run(int width, int height, const void* src, size_t srcRowBytes,
                              void* dst, size_t dstRowBytes) const {
    SkASSERT(width >= 1 && height >= 1);
    if (this->isIdentity()) {
        SkRectMemcpy(dst, dstRowBytes, src, srcRowBytes,
                     static_cast<size_t>(TextureFormatBytesPerBlock(fFormat)) * width, height);
        return;
    }
    const int rowInvokeCount = this->getRowInvokeCount(&width, &height, srcRowBytes, dstRowBytes);
    SkAutoMalloc tempRowStorage;
    using XferRowFn = std::function<void(const char*, char*, int)>;
    skia_private::STArray<2, XferRowFn> rowFns;
    const uint8_t fmt = static_cast<uint8_t>(fFormat);

    if (fPreOps) {
        if (fRP) { tempRowStorage.reset(static_cast<size_t>(fRP->fSrcBpp) * width); }
        uint8_t ops = fPreOps;
        rowFns.push_back([fmt, ops](const char* s, char* d, int w) {
            skia_rs_graphite_core_xfer_run_row(
                    fmt, ops, reinterpret_cast<const uint8_t*>(s), reinterpret_cast<uint8_t*>(d), w);
        });
    }
    if (fRP) {
        if (fRP->fSwizzler) {
            rowFns.push_back([&](const char* s, char* d, int w) {
                fRP->fSwizzler(reinterpret_cast<uint32_t*>(d), reinterpret_cast<const uint32_t*>(s), w);
            });
        } else {
            rowFns.push_back([&](const char* s, char* d, int w) {
                fRP->fSrcCtx.pixels = const_cast<char*>(s);
                fRP->fDstCtx.pixels = d;
                fRP->fRP.run(0, 0, w, height);
            });
        }
    }
    if (fPostOps) {
        if (fRP) { tempRowStorage.reset(static_cast<size_t>(fRP->fDstBpp) * width); }
        uint8_t ops = fPostOps;
        rowFns.push_back([fmt, ops](const char* s, char* d, int w) {
            skia_rs_graphite_core_xfer_run_row(
                    fmt, ops, reinterpret_cast<const uint8_t*>(s), reinterpret_cast<uint8_t*>(d), w);
        });
    }
    SkASSERT(!rowFns.empty());
    for (int y = 0; y < rowInvokeCount; ++y) {
        const char* input = SK_UNSAFE_TODO(static_cast<const char*>(src) + y * srcRowBytes);
        for (int i = 0; i < rowFns.size(); ++i) {
            char* target = i == rowFns.size() - 1
                                   ? SK_UNSAFE_TODO(static_cast<char*>(dst) + y * dstRowBytes)
                                   : static_cast<char*>(tempRowStorage.get());
            rowFns[i](input, target, width);
            input = target;
        }
    }
}

#if defined(GPU_TEST_UTILS)
bool TextureFormatXferFn::isIgnoreSrcForceOpaque() const {
    return skia_rs_graphite_core_xfer_is_ignore_src_force_opaque(fPreOps, fPostOps);
}
bool TextureFormatXferFn::isDropOrPadAlpha() const {
    return skia_rs_graphite_core_xfer_is_drop_or_pad_alpha(fPreOps, fPostOps);
}
#endif

// ============================================================================
// 3. Caps
// ============================================================================

Caps::Caps()
        : fShaderCaps(std::make_unique<SkSL::ShaderCaps>())
        , fCapabilities(new SkCapabilities()) {
    this->setDefaultShaderCaps();
}
Caps::~Caps() = default;

void Caps::setDefaultShaderCaps() {
    fShaderCaps->fFlatInterpolationSupport = true;
    fShaderCaps->fShaderDerivativeSupport = true;
    fShaderCaps->fExplicitTextureLodSupport = true;
    fShaderCaps->fSampleMaskSupport = true;
    fShaderCaps->fInfinitySupport = true;
    fShaderCaps->fIntegerSupport = true;
    fShaderCaps->fNonsquareMatrixSupport = true;
    fShaderCaps->fInverseHyperbolicSupport = true;
    fShaderCaps->fFloatIs32Bits = true;
}

void Caps::finishInitialization(const ContextOptions& options) {
    fCapabilities->initSkCaps(fShaderCaps.get());
    fMaxInternalSampleCount = options.fInternalMultisampleCount;
    fShaderErrorHandler = options.fShaderErrorHandler ? options.fShaderErrorHandler
                                                      : DefaultShaderErrorHandler();
#if defined(GPU_TEST_UTILS)
    if (options.fOptionsPriv) {
        fMaxTextureSize = std::min(fMaxTextureSize, options.fOptionsPriv->fMaxTextureSizeOverride);
        fRequestedPathRendererStrategy = options.fOptionsPriv->fPathRendererStrategy;
        fDrawListLayer = options.fOptionsPriv->fDrawListLayer;
    }
#endif
    fGlyphCacheTextureMaximumBytes = options.fGlyphCacheTextureMaximumBytes;
    fMinMSAAPathSize = options.fMinimumPathSizeForMSAA;
    fMinDistanceFieldFontSize = options.fMinDistanceFieldFontSize;
    fGlyphsAsPathsFontSize = options.fGlyphsAsPathsFontSize;
    fMaxPathAtlasTextureSize = options.fMaxPathAtlasTextureSize;
    fAllowMultipleAtlasTextures = options.fAllowMultipleAtlasTextures;
    fSupportBilerpFromGlyphAtlas = options.fSupportBilerpFromGlyphAtlas;
    fRequireOrderedRecordings = options.fRequireOrderedRecordings;
    fSetBackendLabels = options.fSetBackendLabels;
    fAvoidDepthMode = options.fAvoidDepthMode;
    fDrawListLayer |= options.fUseDrawListLayer;

    FfiI32Pair lim = skia_rs_graphite_core_caps_fallback_texture_limits(fMaxTextureSize);
    fResourceBindingReqs.fMaxFallbackTextureSize = lim.first;
    fResourceBindingReqs.fMaxFallbackTextureBytes = lim.second;
}

sk_sp<SkCapabilities> Caps::capabilities() const { return fCapabilities; }

#define OPT_TABLE_PTR() \
    reinterpret_cast<const uint8_t*>(fFormatSupport[static_cast<int>(Tiling::kOptimal)].data())

bool Caps::isSampleCountSupported(TextureFormat format, SampleCount sampleCount) const {
    return skia_rs_graphite_core_caps_is_sample_count_supported(
            OPT_TABLE_PTR(), static_cast<uint8_t>(format), static_cast<uint8_t>(sampleCount));
}

TextureFormat Caps::getDepthStencilFormat(SkEnumBitMask<DepthStencilFlags> dssFlags) const {
    return static_cast<TextureFormat>(skia_rs_graphite_core_caps_get_depth_stencil_format(
            OPT_TABLE_PTR(), this->avoidMSAA(), static_cast<int32_t>(dssFlags.value())));
}

bool Caps::isSupported(const TextureInfo& info, SkEnumBitMask<TextureUsage> test,
                       bool allowMSAA, bool allowExternal, bool allowCompressed,
                       bool allowProtected) const {
    const TextureFormat format = TextureInfoPriv::ViewFormat(info);
    if (format == TextureFormat::kUnsupported) { return false; }
    SkASSERT(info.isValid());
    static_assert(sizeof(fFormatSupport) == 2 * kTextureFormatCount * 2);
    auto [textureUsage, tiling] = this->getTextureUsage(info);
    return skia_rs_graphite_core_caps_is_supported(
            reinterpret_cast<const uint8_t*>(fFormatSupport.data()),
            static_cast<uint8_t>(format), static_cast<uint8_t>(textureUsage.value()),
            static_cast<uint8_t>(tiling), static_cast<uint8_t>(info.sampleCount()),
            info.isProtected() == Protected::kYes, static_cast<uint8_t>(test.value()),
            allowMSAA, allowExternal, allowCompressed, allowProtected);
}

bool Caps::isTexturable(const TextureInfo& info, bool allowMSAA) const {
    return this->isSupported(info, TextureUsage::kSample, allowMSAA, true, true, true);
}
bool Caps::isReadable(const TextureInfo& info, bool allowMSAA) const {
    return this->isSupported(info, TextureUsage::kRead, allowMSAA, true, true, true);
}
bool Caps::isRenderable(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kRender, true, true, false, true);
}
bool Caps::isCopyableSrc(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kCopySrc, false, false, false, false);
}
bool Caps::isCopyableDst(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kCopyDst, false, false, true, true);
}
bool Caps::isStorage(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kStorage, false, false, false, false);
}
bool Caps::isRenderableWithMSRTSS(const TextureInfo& info) const {
    return this->isSupported(info, TextureUsage::kMSRTSS | TextureUsage::kRender, true, true, false, true);
}

TextureInfo Caps::getDefaultTextureInfo(SkEnumBitMask<TextureUsage> usage,
                                        SkSpan<const TextureFormat> formats,
                                        SampleCount sampleCount, Mipmapped mipmapped,
                                        Protected isProtected, Discardable discardable) const {
    FfiSelectedTexture sel = skia_rs_graphite_core_caps_select_default_texture(
            OPT_TABLE_PTR(), this->protectedSupport(), static_cast<uint8_t>(usage.value()),
            reinterpret_cast<const uint8_t*>(formats.data()), formats.size(),
            static_cast<uint8_t>(sampleCount), isProtected == Protected::kYes,
            discardable == Discardable::kYes);
    return sel.ok ? this->onGetDefaultTextureInfo(static_cast<TextureUsage>(sel.usage),
                                                  static_cast<TextureFormat>(sel.format),
                                                  sampleCount, mipmapped, isProtected, discardable)
                  : TextureInfo{};
}

TextureInfo Caps::getDefaultAttachmentTextureInfo(AttachmentDesc desc, Protected isProtected,
                                                  Discardable discardable) const {
    return this->getDefaultTextureInfo(TextureUsage::kRender, SkSpan(&desc.fFormat, 1),
                                       desc.fSampleCount, Mipmapped::kNo, isProtected, discardable);
}

TextureInfo Caps::getDefaultSampledTextureInfo(SkColorType colorType, Mipmapped mipmapped,
                                               Protected isProtected, Renderable renderable) const {
    FfiSelectedTexture sel = skia_rs_graphite_core_caps_select_default_sampled_texture(
            OPT_TABLE_PTR(), this->protectedSupport(), static_cast<int32_t>(colorType),
            isProtected == Protected::kYes, renderable == Renderable::kYes);
    return sel.ok ? this->onGetDefaultTextureInfo(static_cast<TextureUsage>(sel.usage),
                                                  static_cast<TextureFormat>(sel.format),
                                                  SampleCount::k1, mipmapped, isProtected, Discardable::kNo)
                  : TextureInfo{};
}

TextureInfo Caps::getDefaultReadableTextureInfo(TextureFormat format, Protected isProtected) const {
    return this->getDefaultTextureInfo(
            TextureUsage::kRead | TextureUsage::kCopySrc | TextureUsage::kCopyDst,
            SkSpan(&format, 1), SampleCount::k1, Mipmapped::kNo, isProtected, Discardable::kNo);
}

TextureInfo Caps::getTextureInfoForSampledCopy(const TextureInfo& info, Mipmapped mipmapped) const {
    const TextureFormat format = TextureInfoPriv::ViewFormat(info);
    return this->getDefaultTextureInfo(
            TextureUsage::kSample | TextureUsage::kCopySrc | TextureUsage::kCopyDst,
            SkSpan(&format, 1), SampleCount::k1, mipmapped, info.isProtected(), Discardable::kNo);
}

TextureInfo Caps::getTextureInfoForReadableCopy(const TextureInfo& info) const {
    return this->getDefaultReadableTextureInfo(TextureInfoPriv::ViewFormat(info), info.isProtected());
}

TextureInfo Caps::getDefaultCompressedTextureInfo(SkTextureCompressionType compressionType,
                                                  Mipmapped mipmapped, Protected isProtected) const {
    FfiSelectedTexture sel = skia_rs_graphite_core_caps_select_default_compressed_texture(
            OPT_TABLE_PTR(), this->protectedSupport(), static_cast<int32_t>(compressionType),
            isProtected == Protected::kYes);
    return sel.ok ? this->onGetDefaultTextureInfo(static_cast<TextureUsage>(sel.usage),
                                                  static_cast<TextureFormat>(sel.format),
                                                  SampleCount::k1, mipmapped, isProtected, Discardable::kNo)
                  : TextureInfo{};
}

TextureInfo Caps::getDefaultStorageTextureInfo(SkColorType colorType) const {
    FfiSelectedTexture sel = skia_rs_graphite_core_caps_select_default_storage_texture(
            OPT_TABLE_PTR(), this->protectedSupport(), static_cast<int32_t>(colorType));
    return sel.ok ? this->onGetDefaultTextureInfo(static_cast<TextureUsage>(sel.usage),
                                                  static_cast<TextureFormat>(sel.format),
                                                  SampleCount::k1, Mipmapped::kNo, Protected::kNo,
                                                  Discardable::kNo)
                  : TextureInfo{};
}

TextureInfo Caps::getDefaultReadableStorageTextureInfo(TextureFormat format,
                                                       Protected isProtected) const {
    return this->getDefaultTextureInfo(
            TextureUsage::kStorage | TextureUsage::kRead | TextureUsage::kCopySrc | TextureUsage::kCopyDst,
            SkSpan(&format, 1), SampleCount::k1, Mipmapped::kNo, isProtected, Discardable::kNo);
}

SampleCount Caps::getCompatibleMSAASampleCount(const TextureInfo& info) const {
    return static_cast<SampleCount>(skia_rs_graphite_core_caps_get_compatible_msaa_sample_count(
            OPT_TABLE_PTR(), this->avoidMSAA(), static_cast<uint8_t>(fMaxInternalSampleCount),
            static_cast<uint8_t>(TextureInfoPriv::ViewFormat(info)),
            static_cast<uint8_t>(info.sampleCount())));
}
#undef OPT_TABLE_PTR

DstReadStrategy Caps::getDstReadStrategy() const {
    return static_cast<DstReadStrategy>(
            skia_rs_graphite_core_caps_get_dst_read_strategy(this->shaderCaps()->fFBFetchSupport));
}

sktext::gpu::SubRunControl Caps::getSubRunControl(bool useSDFTForSmallText) const {
#if !defined(SK_DISABLE_SDF_TEXT)
    return sktext::gpu::SubRunControl{this->shaderCaps()->supportsDistanceFieldText(),
                                      useSDFTForSmallText, true,
                                      this->minDistanceFieldFontSize(),
                                      this->glyphsAsPathsFontSize(), true,
                                      this->supportBilerpFromGlyphAtlas()};
#else
    return sktext::gpu::SubRunControl{true, this->supportBilerpFromGlyphAtlas()};
#endif
}

}  // namespace skgpu::graphite

namespace skgpu {

void TextureUploadWriter::convert(size_t offset, int width, int height,
                                  const void* src, size_t srcRowBytes,
                                  const graphite::TextureFormatXferFn& dst, size_t dstRowBytes) {
    this->validate(offset + dstRowBytes * height);
    dst.run(width, height, src, srcRowBytes, SkTAddOffset<void>(fPtr, offset), dstRowBytes);
}

}  // namespace skgpu
