/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin Objective-C++ bridge for `skia-rs-mtl-shared` Ganesh Metal Core (`:gpu`):
// - `src/gpu/ganesh/mtl/GrMtlCaps.mm`
// - `src/gpu/ganesh/mtl/GrMtlBackendSurface.mm`
// - `src/gpu/ganesh/mtl/GrMtlBackendSemaphore.mm`
// - `src/gpu/ganesh/mtl/GrMtlAttachment.mm`
// - `src/gpu/ganesh/mtl/GrMtlBuffer.mm`
// - `src/gpu/ganesh/mtl/GrMtlDepthStencil.mm`
// - `src/gpu/ganesh/mtl/GrMtlFramebuffer.mm`
// - `src/gpu/ganesh/mtl/GrMtlSampler.mm`
// - `src/gpu/ganesh/mtl/GrMtlSemaphore.mm`
// - `src/gpu/ganesh/mtl/GrMtlTexture.mm`
// - `src/gpu/ganesh/mtl/GrMtlTextureRenderTarget.mm`
// - `src/gpu/ganesh/mtl/GrMtlTypesPriv.mm`
// - `src/gpu/ganesh/mtl/GrMtlUtil.mm`

#import <Metal/Metal.h>

#include "include/core/SkRect.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/mtl/GrMtlBackendSemaphore.h"
#include "include/gpu/ganesh/mtl/GrMtlBackendSurface.h"
#include "include/gpu/ganesh/mtl/GrMtlTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkMutex.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ganesh/GrBackendSemaphorePriv.h"
#include "src/gpu/ganesh/GrBackendSurfacePriv.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrGpuResourcePriv.h"
#include "src/gpu/ganesh/GrProcessor.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrRenderTargetProxy.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrStagingBufferManager.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/mtl/GrMtlAttachment.h"
#include "src/gpu/ganesh/mtl/GrMtlBuffer.h"
#include "src/gpu/ganesh/mtl/GrMtlCaps.h"
#include "src/gpu/ganesh/mtl/GrMtlCommandBuffer.h"
#include "src/gpu/ganesh/mtl/GrMtlCppUtil.h"
#include "src/gpu/ganesh/mtl/GrMtlDepthStencil.h"
#include "src/gpu/ganesh/mtl/GrMtlFramebuffer.h"
#include "src/gpu/ganesh/mtl/GrMtlGpu.h"
#include "src/gpu/ganesh/mtl/GrMtlRenderTarget.h"
#include "src/gpu/ganesh/mtl/GrMtlSampler.h"
#include "src/gpu/ganesh/mtl/GrMtlSemaphore.h"
#include "src/gpu/ganesh/mtl/GrMtlTexture.h"
#include "src/gpu/ganesh/mtl/GrMtlTextureRenderTarget.h"
#include "src/gpu/ganesh/mtl/GrMtlTypesPriv.h"
#include "src/gpu/ganesh/mtl/GrMtlUtil.h"
#include "src/gpu/mtl/MtlUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_mtl_shared.h"

#if defined(GPU_TEST_UTILS)
    #include "src/gpu/ganesh/TestFormatColorTypeCombination.h"
#endif

#ifdef SK_ENABLE_DUMP_GPU
    #include "src/utils/SkJSONWriter.h"
#endif

#include <algorithm>
#include <cfloat>
#include <cstring>
#include <memory>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

#if !__has_feature(objc_arc)
#error This file must be compiled with Arc. Use -fobjc-arc flag
#endif

namespace {

#ifdef SK_BUILD_FOR_MAC
constexpr bool kGaneshMtlIsMacBuild = true;
#else
constexpr bool kGaneshMtlIsMacBuild = false;
#endif

// Compile-time ABI verification between Skia/Metal SDK headers and `skia-rs-mtl-shared`.
static_assert(kGrColorTypeCnt == 37);
static_assert(static_cast<uint32_t>(GrColorType::kUnknown) == 0);
static_assert(static_cast<uint32_t>(GrColorType::kRGBA_8888) == 5);
static_assert(static_cast<uint32_t>(GrColorType::kBGRA_8888) == 9);
static_assert(static_cast<uint32_t>(GrColorType::kARGB_4444) == 36);
static_assert(static_cast<uint32_t>(GrColorTypeEncoding::kUnorm) == 0);
static_assert(static_cast<uint32_t>(GrColorTypeEncoding::kSRGBUnorm) == 1);
static_assert(static_cast<uint32_t>(GrColorTypeEncoding::kFloat) == 2);
static_assert(static_cast<uint32_t>(GrStencilTest::kAlways) == 0);
static_assert(static_cast<uint32_t>(GrStencilTest::kNotEqual) == 7);
static_assert(static_cast<uint32_t>(GrStencilOp::kKeep) == 0);
static_assert(static_cast<uint32_t>(GrStencilOp::kDecClamp) == 7);
static_assert(static_cast<uint32_t>(GrSamplerState::WrapMode::kClamp) == 0);
static_assert(static_cast<uint32_t>(GrSamplerState::WrapMode::kClampToBorder) == 3);
static_assert(static_cast<uint32_t>(GrSamplerState::Filter::kNearest) == 0);
static_assert(static_cast<uint32_t>(GrSamplerState::Filter::kLinear) == 1);
static_assert(static_cast<uint32_t>(GrSamplerState::MipmapMode::kNone) == 0);
static_assert(static_cast<uint32_t>(GrSamplerState::MipmapMode::kLinear) == 2);
static_assert(static_cast<uint32_t>(GrGpuBufferType::kVertex) == 0);
static_assert(static_cast<uint32_t>(GrGpuBufferType::kUniform) == 5);
static_assert(static_cast<uint32_t>(kDynamic_GrAccessPattern) == 0);
static_assert(static_cast<uint32_t>(kStatic_GrAccessPattern) == 1);
static_assert(static_cast<uint32_t>(kStream_GrAccessPattern) == 2);
static_assert(static_cast<uint32_t>(GrMipmapStatus::kNotAllocated) == 0);
static_assert(static_cast<uint32_t>(GrMipmapStatus::kDirty) == 1);
static_assert(static_cast<uint32_t>(GrMipmapStatus::kValid) == 2);
static_assert(static_cast<uint32_t>(GrAttachment::UsageFlags::kStencilAttachment) == 0x1);
static_assert(static_cast<uint32_t>(GrAttachment::UsageFlags::kColorAttachment) == 0x2);
static_assert(static_cast<uint32_t>(GrAttachment::UsageFlags::kTexture) == 0x4);
static_assert(static_cast<uint32_t>(GrCaps::SurfaceReadPixelsSupport::kSupported) == 0);
static_assert(static_cast<uint32_t>(GrCaps::SurfaceReadPixelsSupport::kCopyToTexture2D) == 1);
static_assert(static_cast<uint32_t>(GrCaps::SurfaceReadPixelsSupport::kUnsupported) == 2);
static_assert(MTLCompareFunctionNever == 0 && MTLCompareFunctionAlways == 7);
static_assert(MTLStencilOperationKeep == 0 && MTLStencilOperationDecrementWrap == 7);
static_assert(MTLSamplerMinMagFilterNearest == 0 && MTLSamplerMinMagFilterLinear == 1);
static_assert(MTLSamplerMipFilterNotMipmapped == 0 && MTLSamplerMipFilterLinear == 2);
static_assert(MTLSamplerAddressModeClampToEdge == 0 && MTLSamplerAddressModeMirrorRepeat == 3);
static_assert(MTLTextureType2D == 2 && MTLTextureType2DMultisample == 4);
static_assert(MTLLanguageVersion2_0 == (2u << 16));

inline MtlSharedIRect to_ffi_irect(const SkIRect& r) {
    return {r.left(), r.top(), r.right(), r.bottom()};
}

inline skgpu::Swizzle swizzle_from_key(uint16_t k) {
    static constexpr char kChars[6] = {'r', 'g', 'b', 'a', '0', '1'};
    auto ch = [](uint16_t nibble) -> char { return nibble < 6 ? kChars[nibble] : 'r'; };
    return skgpu::Swizzle(ch(k & 0xfu), ch((k >> 4) & 0xfu),
                          ch((k >> 8) & 0xfu), ch((k >> 12) & 0xfu));
}

inline GrColorFormatDesc color_format_desc_from_ffi(const MtlSharedColorFormatDesc& d) {
    if (!d.valid) {
        return GrColorFormatDesc::MakeInvalid();
    }
    auto enc = static_cast<GrColorTypeEncoding>(d.encoding);
    if (d.gray_bits > 0) {
        return GrColorFormatDesc::MakeGray(d.gray_bits, enc);
    }
    if (d.r_bits == 0 && d.g_bits == 0 && d.b_bits == 0 && d.a_bits > 0) {
        return GrColorFormatDesc::MakeAlpha(d.a_bits, enc);
    }
    if (d.g_bits == 0 && d.b_bits == 0 && d.a_bits == 0 && d.r_bits > 0) {
        return GrColorFormatDesc::MakeR(d.r_bits, enc);
    }
    if (d.b_bits == 0 && d.a_bits == 0 && d.r_bits > 0 && d.g_bits > 0) {
        return GrColorFormatDesc::MakeRG(d.r_bits, enc);
    }
    if (d.a_bits == 0 && d.r_bits > 0 && d.g_bits > 0 && d.b_bits > 0) {
        return GrColorFormatDesc::MakeRGB(d.r_bits, d.g_bits, d.b_bits, enc);
    }
    if (d.r_bits == d.a_bits) {
        return GrColorFormatDesc::MakeRGBA(d.r_bits, enc);
    }
    return GrColorFormatDesc::MakeRGBA(d.r_bits, d.a_bits, enc);
}

inline MtlSharedStencilFaceInput to_ffi_stencil_face(const GrStencilSettings::Face& face) {
    return {
        static_cast<uint16_t>(face.fTest),
        static_cast<uint8_t>(face.fPassOp),
        static_cast<uint8_t>(face.fFailOp),
        face.fTestMask,
        face.fWriteMask,
    };
}

inline MtlSharedSamplerInput to_ffi_sampler_input(GrSamplerState samplerState) {
    return {
        static_cast<uint8_t>(samplerState.wrapModeX()),
        static_cast<uint8_t>(samplerState.wrapModeY()),
        static_cast<uint8_t>(samplerState.filter()),
        static_cast<uint8_t>(samplerState.mipmapMode()),
        samplerState.maxAniso(),
    };
}

// Family probe bit constants matching `skia_rs_mtl_shared::caps::family_probe_bits`.
constexpr uint32_t kProbeApple1       = 1u << 0;
constexpr uint32_t kProbeApple2       = 1u << 1;
constexpr uint32_t kProbeApple3       = 1u << 2;
constexpr uint32_t kProbeApple4       = 1u << 3;
constexpr uint32_t kProbeApple5       = 1u << 4;
constexpr uint32_t kProbeApple6       = 1u << 5;
constexpr uint32_t kProbeApple7       = 1u << 6;
constexpr uint32_t kProbeApple8       = 1u << 7;
constexpr uint32_t kProbeApple9       = 1u << 8;
constexpr uint32_t kProbeMac1         = 1u << 9;
constexpr uint32_t kProbeMac2         = 1u << 10;
constexpr uint32_t kProbeCommon1      = 1u << 11;
constexpr uint32_t kProbeCommon2      = 1u << 12;
constexpr uint32_t kProbeCommon3      = 1u << 13;
constexpr uint32_t kProbeMacCatalyst1 = 1u << 14;
constexpr uint32_t kProbeMacCatalyst2 = 1u << 15;

constexpr uint32_t kProbeSample2 = 1u << 0;
constexpr uint32_t kProbeSample4 = 1u << 1;
constexpr uint32_t kProbeSample8 = 1u << 2;

MtlSharedDeviceProbe probe_mtl_device(id<MTLDevice> GR_NORETAIN device) {
    MtlSharedDeviceProbe probe = {};
    probe.is_mac_build = kGaneshMtlIsMacBuild;

    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        probe.avail_macos_10_11_ios_9 = true;
    }
#ifdef SK_BUILD_FOR_MAC
    if (@available(macOS 10.12, *)) {
        probe.avail_macos_10_12 = true;
    }
#endif
    if (@available(macOS 10.12, iOS 11.0, tvOS 11.0, *)) {
        probe.avail_macos_10_12_ios_11 = true;
    }
    if (@available(macOS 10.13, iOS 11.0, tvOS 11.0, *)) {
        probe.avail_macos_10_13_ios_11 = true;
    }
    if (@available(macOS 10.14, iOS 12.0, tvOS 12.0, *)) {
        probe.avail_macos_10_14_ios_12 = true;
    }
    if (@available(macOS 10.15, iOS 13.0, tvOS 13.0, *)) {
        probe.avail_macos_10_15_ios_13 = true;
    }
    if (@available(macOS 11.0, *)) {
        probe.avail_macos_11 = true;
    }
    if (@available(macOS 11.0, iOS 8.0, tvOS 9.0, *)) {
        probe.avail_macos_11_ios_8_tvos_9 = true;
    }
    if (@available(iOS 9.0, tvOS 9.0, *)) {
        probe.avail_ios_9_tvos_9 = true;
        if ([device supportsTextureSampleCount:2]) { probe.sample_count_mask |= kProbeSample2; }
        if ([device supportsTextureSampleCount:4]) { probe.sample_count_mask |= kProbeSample4; }
        if ([device supportsTextureSampleCount:8]) { probe.sample_count_mask |= kProbeSample8; }
    }

    probe.is_intel_name = [device.name containsString:@"Intel"];

#if GR_METAL_SDK_VERSION >= 220
    if (@available(macOS 10.15, iOS 13.0, tvOS 13.0, *)) {
#if GR_METAL_SDK_VERSION >= 230
        if ([device supportsFamily:(MTLGPUFamily)1009]) { probe.family_mask |= kProbeApple9; }
        if ([device supportsFamily:(MTLGPUFamily)1008]) { probe.family_mask |= kProbeApple8; }
        if ([device supportsFamily:(MTLGPUFamily)1007]) { probe.family_mask |= kProbeApple7; }
#endif
        if ([device supportsFamily:(MTLGPUFamily)1006]) { probe.family_mask |= kProbeApple6; }
        if ([device supportsFamily:(MTLGPUFamily)1005]) { probe.family_mask |= kProbeApple5; }
        if ([device supportsFamily:(MTLGPUFamily)1004]) { probe.family_mask |= kProbeApple4; }
        if ([device supportsFamily:(MTLGPUFamily)1003]) { probe.family_mask |= kProbeApple3; }
        if ([device supportsFamily:(MTLGPUFamily)1002]) { probe.family_mask |= kProbeApple2; }
        if ([device supportsFamily:(MTLGPUFamily)1001]) { probe.family_mask |= kProbeApple1; }
        if ([device supportsFamily:(MTLGPUFamily)2002]) { probe.family_mask |= kProbeMac2; }
        if ([device supportsFamily:(MTLGPUFamily)2001]) { probe.family_mask |= kProbeMac1; }
        if ([device supportsFamily:(MTLGPUFamily)3003]) { probe.family_mask |= kProbeCommon3; }
        if ([device supportsFamily:(MTLGPUFamily)3002]) { probe.family_mask |= kProbeCommon2; }
        if ([device supportsFamily:(MTLGPUFamily)3001]) { probe.family_mask |= kProbeCommon1; }
        if ([device supportsFamily:(MTLGPUFamily)4002]) { probe.family_mask |= kProbeMacCatalyst2; }
        if ([device supportsFamily:(MTLGPUFamily)4001]) { probe.family_mask |= kProbeMacCatalyst1; }
    }
#endif

#if GR_METAL_SDK_VERSION < 300
    if (!probe.avail_macos_10_15_ios_13) {
#if defined(SK_BUILD_FOR_MAC)
        probe.legacy_is_apple = false;
        if (@available(macOS 10.14, *)) {
            if ([device supportsFeatureSet:MTLFeatureSet_macOS_GPUFamily2_v1]) {
                probe.legacy_feature_set_matched = true;
                probe.legacy_group = 2;
            } else if ([device supportsFeatureSet:MTLFeatureSet_macOS_GPUFamily1_v4]) {
                probe.legacy_feature_set_matched = true;
                probe.legacy_group = 1;
            }
        }
        if (!probe.legacy_feature_set_matched) {
            if (@available(macOS 10.13, *)) {
                if ([device supportsFeatureSet:MTLFeatureSet_macOS_GPUFamily1_v3]) {
                    probe.legacy_feature_set_matched = true;
                    probe.legacy_group = 1;
                }
            }
        }
        if (!probe.legacy_feature_set_matched) {
            if (@available(macOS 10.12, *)) {
                if ([device supportsFeatureSet:MTLFeatureSet_macOS_GPUFamily1_v2]) {
                    probe.legacy_feature_set_matched = true;
                    probe.legacy_group = 1;
                }
            }
        }
        if (!probe.legacy_feature_set_matched) {
            if (@available(macOS 10.11, *)) {
                if ([device supportsFeatureSet:MTLFeatureSet_macOS_GPUFamily1_v1]) {
                    probe.legacy_feature_set_matched = true;
                    probe.legacy_group = 1;
                }
            }
        }
#elif defined(SK_BUILD_FOR_IOS)
        probe.legacy_is_apple = true;
        if (@available(iOS 12.0, tvOS 12.0, *)) {
            if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily5_v1]) {
                probe.legacy_feature_set_matched = true; probe.legacy_group = 5;
            } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily4_v2]) {
                probe.legacy_feature_set_matched = true; probe.legacy_group = 4;
            } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily3_v4]) {
                probe.legacy_feature_set_matched = true; probe.legacy_group = 3;
            } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily2_v5]) {
                probe.legacy_feature_set_matched = true; probe.legacy_group = 2;
            } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily1_v5]) {
                probe.legacy_feature_set_matched = true; probe.legacy_group = 1;
            }
        }
        if (!probe.legacy_feature_set_matched) {
            if (@available(iOS 11.0, tvOS 11.0, *)) {
                if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily4_v1]) {
                    probe.legacy_feature_set_matched = true; probe.legacy_group = 4;
                } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily3_v3]) {
                    probe.legacy_feature_set_matched = true; probe.legacy_group = 3;
                } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily2_v4]) {
                    probe.legacy_feature_set_matched = true; probe.legacy_group = 2;
                } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily1_v4]) {
                    probe.legacy_feature_set_matched = true; probe.legacy_group = 1;
                }
            }
        }
        if (!probe.legacy_feature_set_matched) {
            if (@available(iOS 10.0, tvOS 10.0, *)) {
                if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily3_v2]) {
                    probe.legacy_feature_set_matched = true; probe.legacy_group = 3;
                } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily2_v3]) {
                    probe.legacy_feature_set_matched = true; probe.legacy_group = 2;
                } else if ([device supportsFeatureSet:MTLFeatureSet_iOS_GPUFamily1_v3]) {
                    probe.legacy_feature_set_matched = true; probe.legacy_group = 1;
                }
            }
        }
#endif
    }
#endif

    return probe;
}

}  // namespace

// ============================================================================
// 1. GrMtlBackendSurface (`src/gpu/ganesh/mtl/GrMtlBackendSurface.mm`)
// ============================================================================

class GrMtlBackendFormatData final : public GrBackendFormatData {
public:
    GrMtlBackendFormatData(GrMTLPixelFormat format) : fFormat((MTLPixelFormat)format) {}

    GrMTLPixelFormat asMtlFormat() const { return (GrMTLPixelFormat)fFormat; }

private:
    SkTextureCompressionType compressionType() const override {
        return GrMtlFormatToCompressionType(fFormat);
    }

    size_t bytesPerBlock() const override { return skgpu::MtlFormatBytesPerBlock(fFormat); }

    int stencilBits() const override { return GrMtlFormatStencilBits(fFormat); }

    uint32_t channelMask() const override { return skgpu::MtlFormatChannels(fFormat); }

    GrColorFormatDesc desc() const override { return GrMtlFormatDesc(fFormat); }

    bool equal(const GrBackendFormatData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kMetal);
        if (auto otherMtl = static_cast<const GrMtlBackendFormatData*>(that)) {
            return fFormat == otherMtl->fFormat;
        }
        return false;
    }

    std::string toString() const override {
#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
        return skgpu::MtlFormatToString(fFormat);
#else
        return "";
#endif
    }

    void copyTo(AnyFormatData& formatData) const override {
        formatData.emplace<GrMtlBackendFormatData>(fFormat);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kMetal; }
#endif

    MTLPixelFormat fFormat;
};

static const GrMtlBackendFormatData* get_and_cast_data(const GrBackendFormat& format) {
    auto data = GrBackendSurfacePriv::GetBackendData(format);
    SkASSERT(!data || data->type() == GrBackendApi::kMetal);
    return static_cast<const GrMtlBackendFormatData*>(data);
}

namespace GrBackendFormats {

GrBackendFormat MakeMtl(GrMTLPixelFormat format) {
    return GrBackendSurfacePriv::MakeGrBackendFormat(
            GrTextureType::k2D, GrBackendApi::kMetal, GrMtlBackendFormatData(format));
}

GrMTLPixelFormat AsMtlFormat(const GrBackendFormat& format) {
    if (format.isValid() && format.backend() == GrBackendApi::kMetal) {
        const GrMtlBackendFormatData* data = get_and_cast_data(format);
        SkASSERT(data);
        return data->asMtlFormat();
    }
    return GrMTLPixelFormat(0);
}

}  // namespace GrBackendFormats

class GrMtlBackendTextureData final : public GrBackendTextureData {
public:
    GrMtlBackendTextureData(const GrMtlTextureInfo& info) : fTexInfo(info) {}

    const GrMtlTextureInfo& info() const { return fTexInfo; }

private:
    void copyTo(AnyTextureData& textureData) const override {
        textureData.emplace<GrMtlBackendTextureData>(fTexInfo);
    }

    bool isProtected() const override { return false; }

#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendTextureData* that) const override {
        return this->isSameTexture(that);
    }
#endif

    bool isSameTexture(const GrBackendTextureData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kMetal);
        if (auto otherMtl = static_cast<const GrMtlBackendTextureData*>(that)) {
            return fTexInfo == otherMtl->fTexInfo;
        }
        return false;
    }

    GrBackendFormat getBackendFormat() const override {
        return GrBackendFormats::MakeMtl(GrGetMTLPixelFormatFromMtlTextureInfo(fTexInfo));
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kMetal; }
#endif

    GrMtlTextureInfo fTexInfo;
};

static const GrMtlBackendTextureData* get_and_cast_data(const GrBackendTexture& texture) {
    auto data = GrBackendSurfacePriv::GetBackendData(texture);
    SkASSERT(!data || data->type() == GrBackendApi::kMetal);
    return static_cast<const GrMtlBackendTextureData*>(data);
}

namespace GrBackendTextures {

GrBackendTexture MakeMtl(int width,
                         int height,
                         skgpu::Mipmapped mipmapped,
                         const GrMtlTextureInfo& mtlInfo,
                         std::string_view label) {
    return GrBackendSurfacePriv::MakeGrBackendTexture(width,
                                                      height,
                                                      label,
                                                      mipmapped,
                                                      GrBackendApi::kMetal,
                                                      GrTextureType::k2D,
                                                      GrMtlBackendTextureData(mtlInfo));
}

bool GetMtlTextureInfo(const GrBackendTexture& tex, GrMtlTextureInfo* outInfo) {
    if (!tex.isValid() || tex.backend() != GrBackendApi::kMetal) {
        return false;
    }
    const GrMtlBackendTextureData* data = get_and_cast_data(tex);
    SkASSERT(data);
    *outInfo = data->info();
    return true;
}

}  // namespace GrBackendTextures

class GrMtlBackendRenderTargetData final : public GrBackendRenderTargetData {
public:
    GrMtlBackendRenderTargetData(const GrMtlTextureInfo& info) : fTexInfo(info) {}

    const GrMtlTextureInfo& info() const { return fTexInfo; }

private:
    GrBackendFormat getBackendFormat() const override {
        return GrBackendFormats::MakeMtl(GrGetMTLPixelFormatFromMtlTextureInfo(fTexInfo));
    }

    bool isProtected() const override { return false; }

#if defined(GPU_TEST_UTILS)
    bool equal(const GrBackendRenderTargetData* that) const override {
        SkASSERT(!that || that->type() == GrBackendApi::kMetal);
        if (auto otherMtl = static_cast<const GrMtlBackendRenderTargetData*>(that)) {
            return fTexInfo == otherMtl->fTexInfo;
        }
        return false;
    }
#endif

    void copyTo(AnyRenderTargetData& rtData) const override {
        rtData.emplace<GrMtlBackendRenderTargetData>(fTexInfo);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kMetal; }
#endif

    GrMtlTextureInfo fTexInfo;
};

static const GrMtlBackendRenderTargetData* get_and_cast_data(const GrBackendRenderTarget& rt) {
    auto data = GrBackendSurfacePriv::GetBackendData(rt);
    SkASSERT(!data || data->type() == GrBackendApi::kMetal);
    return static_cast<const GrMtlBackendRenderTargetData*>(data);
}

namespace GrBackendRenderTargets {

GrBackendRenderTarget MakeMtl(int width, int height, const GrMtlTextureInfo& mtlInfo) {
    return GrBackendSurfacePriv::MakeGrBackendRenderTarget(
            width,
            height,
            std::max(1, GrMtlTextureInfoSampleCount(mtlInfo)),
            /*stencilBits=*/0,
            GrBackendApi::kMetal,
            /*framebufferOnly=*/false,
            GrMtlBackendRenderTargetData(mtlInfo));
}

bool GetMtlTextureInfo(const GrBackendRenderTarget& rt, GrMtlTextureInfo* outInfo) {
    if (!rt.isValid() || rt.backend() != GrBackendApi::kMetal) {
        return false;
    }
    const GrMtlBackendRenderTargetData* data = get_and_cast_data(rt);
    SkASSERT(data);
    *outInfo = data->info();
    return true;
}

}  // namespace GrBackendRenderTargets

// ============================================================================
// 2. GrMtlBackendSemaphore (`src/gpu/ganesh/mtl/GrMtlBackendSemaphore.mm`)
// ============================================================================

class GrMtlBackendSemaphoreData final : public GrBackendSemaphoreData {
public:
    GrMtlBackendSemaphoreData(GrMTLHandle event, uint64_t value) : fEvent(event), fValue(value) {}

    GrMTLHandle event() const { return fEvent; }
    uint64_t value() const { return fValue; }

private:
    void copyTo(AnySemaphoreData& data) const override {
        data.emplace<GrMtlBackendSemaphoreData>(fEvent, fValue);
    }

#if defined(SK_DEBUG)
    GrBackendApi type() const override { return GrBackendApi::kMetal; }
#endif

    GrMTLHandle fEvent;
    uint64_t fValue;
};

static const GrMtlBackendSemaphoreData* get_and_cast_data(const GrBackendSemaphore& sem) {
    auto data = GrBackendSemaphorePriv::GetBackendData(sem);
    SkASSERT(!data || data->type() == GrBackendApi::kMetal);
    return static_cast<const GrMtlBackendSemaphoreData*>(data);
}

namespace GrBackendSemaphores {

GrBackendSemaphore MakeMtl(GrMTLHandle event, uint64_t value) {
    GrMtlBackendSemaphoreData data(event, value);
    return GrBackendSemaphorePriv::MakeGrBackendSemaphore(GrBackendApi::kMetal, data);
}

GrMTLHandle GetMtlHandle(const GrBackendSemaphore& sem) {
    SkASSERT(sem.backend() == GrBackendApi::kMetal);
    const GrMtlBackendSemaphoreData* data = get_and_cast_data(sem);
    SkASSERT(data);
    return data->event();
}

uint64_t GetMtlValue(const GrBackendSemaphore& sem) {
    SkASSERT(sem.backend() == GrBackendApi::kMetal);
    const GrMtlBackendSemaphoreData* data = get_and_cast_data(sem);
    SkASSERT(data);
    return data->value();
}

}  // namespace GrBackendSemaphores

// ============================================================================
// 3. GrMtlFramebuffer (`src/gpu/ganesh/mtl/GrMtlFramebuffer.mm`)
// ============================================================================

sk_sp<const GrMtlFramebuffer> GrMtlFramebuffer::Make(
        GrMtlAttachment* colorAttachment,
        GrMtlAttachment* resolveAttachment,
        GrMtlAttachment* stencilAttachment) {
    SkASSERT(colorAttachment);
    auto fb = new GrMtlFramebuffer(sk_ref_sp(colorAttachment), sk_ref_sp(resolveAttachment),
                                   sk_ref_sp(stencilAttachment));
    return sk_sp<const GrMtlFramebuffer>(fb);
}

GrMtlFramebuffer::GrMtlFramebuffer(sk_sp<GrMtlAttachment> colorAttachment,
                                   sk_sp<GrMtlAttachment> resolveAttachment,
                                   sk_sp<GrMtlAttachment> stencilAttachment)
        : fColorAttachment(std::move(colorAttachment))
        , fResolveAttachment(std::move(resolveAttachment))
        , fStencilAttachment(std::move(stencilAttachment)) {}

GrMtlFramebuffer::~GrMtlFramebuffer() = default;

// ============================================================================
// 4. GrMtlTypesPriv (`src/gpu/ganesh/mtl/GrMtlTypesPriv.mm`)
// ============================================================================

GrMtlSurfaceInfo GrMtlTextureSpecToSurfaceInfo(const GrMtlTextureSpec& mtlSpec,
                                               uint32_t sampleCount,
                                               uint32_t levelCount,
                                               GrProtected isProtected) {
    MtlSharedTextureSpec ffiSpec = {mtlSpec.fFormat, mtlSpec.fUsage, mtlSpec.fStorageMode};
    MtlSharedSurfaceInfo ffiInfo = skia_rs_mtl_shared_texture_spec_to_surface_info(
            ffiSpec, sampleCount, levelCount, isProtected == GrProtected::kYes);
    GrMtlSurfaceInfo info;
    info.fSampleCount = ffiInfo.sample_count;
    info.fLevelCount = ffiInfo.level_count;
    info.fProtected = ffiInfo.is_protected ? GrProtected::kYes : GrProtected::kNo;
    info.fFormat = ffiInfo.format;
    info.fUsage = ffiInfo.usage;
    info.fStorageMode = ffiInfo.storage_mode;
    return info;
}

// ============================================================================
// GR_NORETAIN_BEGIN for Objective-C++ Metal classes & utilities
// ============================================================================

GR_NORETAIN_BEGIN

// ============================================================================
// 5. GrMtlCaps (`src/gpu/ganesh/mtl/GrMtlCaps.mm`)
// ============================================================================

GrMtlCaps::GrMtlCaps(const GrContextOptions& contextOptions, const id<MTLDevice> device)
        : INHERITED(contextOptions) {
    fShaderCaps = std::make_unique<GrShaderCaps>();

    MtlSharedDeviceProbe probe = probe_mtl_device(device);
    MtlSharedCapsResolved resolved = {};
    SkAssertResult(skia_rs_mtl_shared_caps_resolve(&probe, &resolved));

    fGPUFamily = static_cast<GPUFamily>(resolved.gpu_family);
    fFamilyGroup = resolved.family_group;

#if defined(GPU_TEST_UTILS)
    this->setDeviceName([[device name] UTF8String]);
#endif

    // Apply GrCaps fields computed by `skia-rs-mtl-shared`.
    fMaxVertexAttributes = resolved.max_vertex_attributes;
    fPerformPartialClearsAsDraws = resolved.perform_partial_clears_as_draws;
    fReadPixelsRowBytesSupport = resolved.read_pixels_row_bytes_support;
    fWritePixelsRowBytesSupport = resolved.write_pixels_row_bytes_support;
    fTransferPixelsToRowBytesSupport = resolved.transfer_pixels_to_row_bytes_support;
    fMaxRenderTargetSize = resolved.max_render_target_size;
    fMaxPreferredRenderTargetSize = resolved.max_preferred_render_target_size;
    fMaxTextureSize = resolved.max_texture_size;
    fMaxPushConstantsSize = resolved.max_push_constants_size;
    fTransferBufferRowBytesAlignment = resolved.transfer_buffer_row_bytes_alignment;
    fTransferFromBufferToBufferAlignment = resolved.transfer_from_buffer_to_buffer_alignment;
    fBufferUpdateDataPreserveAlignment = resolved.buffer_update_data_preserve_alignment;
    fBuffersAreInitiallyZero = resolved.buffers_are_initially_zero;

    for (uint32_t i = 0; i < resolved.sample_count_len && i < 4; ++i) {
        fSampleCounts.push_back(resolved.sample_counts[i]);
    }

    fClampToBorderSupport = resolved.clamp_to_border_support;
    fBufferMapThreshold = resolved.buffer_map_threshold;
    fMapBufferFlags = kCanMap_MapFlag | kAsyncRead_MapFlag;
    fOversizedStencilSupport = resolved.oversized_stencil_support;
    fNPOTTextureTileSupport = resolved.npot_texture_tile_support;
    fMipmapSupport = resolved.mipmap_support;
    fAnisoSupport = resolved.aniso_support;
    fReuseScratchTextures = resolved.reuse_scratch_textures;
    fTransferFromBufferToTextureSupport = resolved.transfer_from_buffer_to_texture_support;
    fTransferFromSurfaceToBufferSupport = resolved.transfer_from_surface_to_buffer_support;
    fTransferFromBufferToBufferSupport = resolved.transfer_from_buffer_to_buffer_support;
    fTextureBarrierSupport = resolved.texture_barrier_support;
    fSampleLocationsSupport = resolved.sample_locations_support;
    fDrawInstancedSupport = resolved.draw_instanced_support;
    fNativeDrawIndirectSupport = resolved.native_draw_indirect_support;
    fGpuTracingSupport = resolved.gpu_tracing_support;
    fSemaphoreSupport = resolved.semaphore_support;
    fBackendSemaphoreSupport = resolved.backend_semaphore_support;
    fFinishedProcAsyncCallbackSupport = resolved.finished_proc_async_callback_support;
    fCrossContextTextureSupport = resolved.cross_context_texture_support;
    fHalfFloatVertexAttributeSupport = resolved.half_float_vertex_attribute_support;
    fDynamicStateArrayGeometryProcessorTextureSupport =
            resolved.dynamic_state_array_geometry_processor_texture_support;

    // Apply GrShaderCaps fields computed by `skia-rs-mtl-shared`.
    GrShaderCaps* shaderCaps = fShaderCaps.get();
    shaderCaps->fFlatInterpolationSupport = resolved.shader_flat_interpolation_support;
    shaderCaps->fPreferFlatInterpolation = resolved.shader_prefer_flat_interpolation;
    shaderCaps->fShaderDerivativeSupport = resolved.shader_derivative_support;
    shaderCaps->fExplicitTextureLodSupport = resolved.shader_explicit_texture_lod_support;
    shaderCaps->fDualSourceBlendingSupport = resolved.shader_dual_source_blending_support;
    shaderCaps->fVectorClampMinMaxSupport = resolved.shader_vector_clamp_min_max_support;
    shaderCaps->fDstReadInShaderSupport = resolved.shader_dst_read_in_shader_support;
    shaderCaps->fIntegerSupport = resolved.shader_integer_support;
    shaderCaps->fNonsquareMatrixSupport = resolved.shader_nonsquare_matrix_support;
    shaderCaps->fInverseHyperbolicSupport = resolved.shader_inverse_hyperbolic_support;
    shaderCaps->fVertexIDSupport = resolved.shader_vertex_id_support;
    shaderCaps->fInfinitySupport = resolved.shader_infinity_support;
    shaderCaps->fNonconstantArrayIndexSupport = resolved.shader_nonconstant_array_index_support;
    shaderCaps->fFloatIs32Bits = resolved.shader_float_is_32_bits;
    shaderCaps->fHalfIs32Bits = resolved.shader_half_is_32_bits;
    shaderCaps->fMaxFragmentSamplers = resolved.shader_max_fragment_samplers;

    if (!contextOptions.fDisableDriverCorrectnessWorkarounds) {
        this->applyDriverCorrectnessWorkarounds(contextOptions, device);
    }

    // Apply format table and color-type mapping computed by `skia-rs-mtl-shared`.
    SkASSERT(resolved.format_table_len == kNumMtlFormats);
    for (size_t i = 0; i < kNumMtlFormats; ++i) {
        const MtlSharedFormatInfo& src = resolved.format_table[i];
        FormatInfo& dst = fFormatTable[i];
        dst.fFlags = src.flags;
        dst.fColorTypeInfoCount = static_cast<int>(src.color_type_count);
        if (dst.fColorTypeInfoCount > 0) {
            dst.fColorTypeInfos = std::make_unique<ColorTypeInfo[]>(dst.fColorTypeInfoCount);
            for (int j = 0; j < dst.fColorTypeInfoCount; ++j) {
                const MtlSharedColorTypeInfo& cSrc = src.color_type_infos[j];
                ColorTypeInfo& cDst = dst.fColorTypeInfos[j];
                cDst.fColorType = static_cast<GrColorType>(cSrc.color_type);
                cDst.fFlags = cSrc.flags;
                cDst.fReadSwizzle = swizzle_from_key(cSrc.read_swizzle_key);
                cDst.fWriteSwizzle = swizzle_from_key(cSrc.write_swizzle_key);
            }
        }
    }
    for (int i = 0; i < kGrColorTypeCnt; ++i) {
        fColorTypeToFormatTable[i] = static_cast<MTLPixelFormat>(resolved.color_type_to_format[i]);
    }

    fPreferredStencilFormat = static_cast<MTLPixelFormat>(resolved.preferred_stencil_format);
    fStoreAndMultisampleResolveSupport = resolved.store_and_multisample_resolve_support;
    fPreferDiscardableMSAAAttachment = resolved.prefer_discardable_msaa_attachment;

    this->finishInitialization(contextOptions);
}

bool GrMtlCaps::getGPUFamilyFromFeatureSet(id<MTLDevice> device,
                                           GPUFamily* gpuFamily,
                                           int* group) {
    MtlSharedDeviceProbe probe = probe_mtl_device(device);
    if (!probe.legacy_feature_set_matched) {
        return false;
    }
    *gpuFamily = probe.legacy_is_apple ? GPUFamily::kApple : GPUFamily::kMac;
    *group = probe.legacy_group;
    return true;
}

bool GrMtlCaps::getGPUFamily(id<MTLDevice> device, GPUFamily* gpuFamily, int* group) {
    MtlSharedDeviceProbe probe = probe_mtl_device(device);
    if (!probe.avail_macos_10_15_ios_13 || probe.family_mask == 0) {
        return false;
    }
    MtlSharedCapsResolved resolved = {};
    if (!skia_rs_mtl_shared_caps_resolve(&probe, &resolved)) {
        return false;
    }
    *gpuFamily = static_cast<GPUFamily>(resolved.gpu_family);
    *group = resolved.family_group;
    return true;
}

void GrMtlCaps::initGPUFamily(id<MTLDevice> device) {
    MtlSharedDeviceProbe probe = probe_mtl_device(device);
    MtlSharedCapsResolved resolved = {};
    if (skia_rs_mtl_shared_caps_resolve(&probe, &resolved)) {
        fGPUFamily = static_cast<GPUFamily>(resolved.gpu_family);
        fFamilyGroup = resolved.family_group;
    }
}

void GrMtlCaps::initGrCaps(id<MTLDevice>) {}
void GrMtlCaps::initShaderCaps() {}
void GrMtlCaps::applyDriverCorrectnessWorkarounds(const GrContextOptions&, const id<MTLDevice>) {}
void GrMtlCaps::initFormatTable() {}
void GrMtlCaps::initStencilFormat(id<MTLDevice>) {
    fPreferredStencilFormat = MTLPixelFormatStencil8;
}

void GrMtlCaps::setColorType(GrColorType colorType, std::initializer_list<MTLPixelFormat> formats) {
    int idx = static_cast<int>(colorType);
    for (auto it = formats.begin(); it != formats.end(); ++it) {
        const auto& info = this->getFormatInfo(*it);
        for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
            if (info.fColorTypeInfos[i].fColorType == colorType) {
                fColorTypeToFormatTable[idx] = *it;
                return;
            }
        }
    }
}

size_t GrMtlCaps::GetFormatIndex(MTLPixelFormat pixelFormat) {
    int32_t idx = skia_rs_mtl_shared_format_index(
            static_cast<uint32_t>(pixelFormat), kGaneshMtlIsMacBuild);
    if (idx >= 0) {
        return static_cast<size_t>(idx);
    }
    SK_ABORT("Invalid MTLPixelFormat: %d", static_cast<int>(pixelFormat));
}

bool GrMtlCaps::canCopyAsBlit(MTLPixelFormat dstFormat, int dstSampleCount,
                              MTLPixelFormat srcFormat, int srcSampleCount,
                              const SkIRect& srcRect, const SkIPoint& dstPoint,
                              bool areDstSrcSameObj) const {
    return skia_rs_mtl_shared_caps_can_copy_as_blit(
            static_cast<uint32_t>(dstFormat), dstSampleCount,
            static_cast<uint32_t>(srcFormat), srcSampleCount,
            to_ffi_irect(srcRect), dstPoint.x(), dstPoint.y(), areDstSrcSameObj);
}

bool GrMtlCaps::canCopyAsResolve(MTLPixelFormat dstFormat, int dstSampleCount,
                                 MTLPixelFormat srcFormat, int srcSampleCount,
                                 bool srcIsRenderTarget, const SkISize srcDimensions,
                                 const SkIRect& srcRect,
                                 const SkIPoint& dstPoint,
                                 bool areDstSrcSameObj) const {
    return skia_rs_mtl_shared_caps_can_copy_as_resolve(
            static_cast<uint32_t>(dstFormat), dstSampleCount,
            static_cast<uint32_t>(srcFormat), srcSampleCount,
            srcIsRenderTarget, srcDimensions.width(), srcDimensions.height(),
            to_ffi_irect(srcRect), dstPoint.x(), dstPoint.y(), areDstSrcSameObj);
}

bool GrMtlCaps::onCanCopySurface(const GrSurfaceProxy* dst, const SkIRect& dstRect,
                                 const GrSurfaceProxy* src, const SkIRect& srcRect) const {
    int dstSampleCnt = 1;
    int srcSampleCnt = 1;
    if (const GrRenderTargetProxy* rtProxy = dst->asRenderTargetProxy()) {
        dstSampleCnt = rtProxy->numSamples();
    }
    if (const GrRenderTargetProxy* rtProxy = src->asRenderTargetProxy()) {
        srcSampleCnt = rtProxy->numSamples();
    }
    SkISize srcDims = src->backingStoreDimensions();
    return skia_rs_mtl_shared_caps_can_copy_surface(
            static_cast<uint32_t>(GrBackendFormatAsMTLPixelFormat(dst->backendFormat())),
            dstSampleCnt,
            to_ffi_irect(dstRect),
            static_cast<uint32_t>(GrBackendFormatAsMTLPixelFormat(src->backendFormat())),
            srcSampleCnt,
            src->asRenderTargetProxy() != nullptr,
            srcDims.width(),
            srcDims.height(),
            to_ffi_irect(srcRect),
            dst == src);
}

bool GrMtlCaps::isFormatSRGB(const GrBackendFormat& format) const {
    return skia_rs_mtl_shared_format_is_srgb(
            static_cast<uint32_t>(GrBackendFormatAsMTLPixelFormat(format)));
}

bool GrMtlCaps::isFormatTexturable(const GrBackendFormat& format, GrTextureType) const {
    return this->isFormatTexturable(GrBackendFormatAsMTLPixelFormat(format));
}

bool GrMtlCaps::isFormatTexturable(MTLPixelFormat format) const {
    const FormatInfo& formatInfo = this->getFormatInfo(format);
    return SkToBool(FormatInfo::kTexturable_Flag & formatInfo.fFlags);
}

bool GrMtlCaps::isFormatAsColorTypeRenderable(GrColorType ct, const GrBackendFormat& format,
                                              int sampleCount) const {
    if (!this->isFormatRenderable(format, sampleCount)) {
        return false;
    }
    MTLPixelFormat mtlFormat = GrBackendFormatAsMTLPixelFormat(format);
    SkASSERT(mtlFormat != MTLPixelFormatInvalid);
    const auto& info = this->getFormatInfo(mtlFormat);
    return SkToBool(info.colorTypeFlags(ct) & ColorTypeInfo::kRenderable_Flag);
}

bool GrMtlCaps::isFormatRenderable(const GrBackendFormat& format, int sampleCount) const {
    return this->isFormatRenderable(GrBackendFormatAsMTLPixelFormat(format), sampleCount);
}

bool GrMtlCaps::isFormatRenderable(MTLPixelFormat format, int sampleCount) const {
    return sampleCount <= this->maxRenderTargetSampleCount(format);
}

int GrMtlCaps::maxRenderTargetSampleCount(const GrBackendFormat& format) const {
    return this->maxRenderTargetSampleCount(GrBackendFormatAsMTLPixelFormat(format));
}

int GrMtlCaps::maxRenderTargetSampleCount(MTLPixelFormat format) const {
    const FormatInfo& formatInfo = this->getFormatInfo(format);
    if (formatInfo.fFlags & FormatInfo::kMSAA_Flag) {
        return fSampleCounts[fSampleCounts.size() - 1];
    } else if (formatInfo.fFlags & FormatInfo::kRenderable_Flag) {
        return 1;
    }
    return 0;
}

int GrMtlCaps::getRenderTargetSampleCount(int requestedCount,
                                          const GrBackendFormat& format) const {
    return this->getRenderTargetSampleCount(requestedCount, GrBackendFormatAsMTLPixelFormat(format));
}

int GrMtlCaps::getRenderTargetSampleCount(int requestedCount, MTLPixelFormat format) const {
    requestedCount = std::max(requestedCount, 1);
    const FormatInfo& formatInfo = this->getFormatInfo(format);
    if (!(formatInfo.fFlags & FormatInfo::kRenderable_Flag)) {
        return 0;
    }
    if (formatInfo.fFlags & FormatInfo::kMSAA_Flag) {
        int count = fSampleCounts.size();
        for (int i = 0; i < count; ++i) {
            if (fSampleCounts[i] >= requestedCount) {
                return fSampleCounts[i];
            }
        }
    }
    return 1 == requestedCount ? 1 : 0;
}

bool GrMtlCaps::onSurfaceSupportsWritePixels(const GrSurface* surface) const {
    const GrRenderTarget* rt = surface->asRenderTarget();
    return skia_rs_mtl_shared_caps_surface_supports_write_pixels(
            rt != nullptr,
            rt ? rt->numSamples() : 1,
            surface->asTexture() != nullptr);
}

GrCaps::SurfaceReadPixelsSupport GrMtlCaps::surfaceSupportsReadPixels(
        const GrSurface* surface) const {
    auto tex = static_cast<const GrMtlTexture*>(surface->asTexture());
    auto mtlRT = static_cast<const GrMtlRenderTarget*>(surface->asRenderTarget());
    uint32_t res = skia_rs_mtl_shared_caps_surface_supports_read_pixels(
            tex != nullptr,
            tex ? static_cast<uint32_t>(tex->attachment()->mtlFormat()) : 0u,
            kGaneshMtlIsMacBuild,
            mtlRT != nullptr,
            mtlRT ? mtlRT->numSamples() : 1,
            mtlRT && mtlRT->resolveAttachment() != nullptr);
    return static_cast<SurfaceReadPixelsSupport>(res);
}

GrCaps::DstCopyRestrictions GrMtlCaps::getDstCopyRestrictions(const GrRenderTargetProxy* src,
                                                              GrColorType) const {
    const GrRenderTargetProxy* rtProxy = src->asRenderTargetProxy();
    MtlSharedDstCopyRestrictions r = skia_rs_mtl_shared_caps_dst_copy_restrictions(
            rtProxy != nullptr, rtProxy ? rtProxy->numSamples() : 1);
    DstCopyRestrictions restrictions = {};
    restrictions.fMustCopyWholeSrc = r.must_copy_whole_src;
    if (r.rects_must_match) {
        restrictions.fRectsMustMatch = GrSurfaceProxy::RectsMustMatch::kYes;
    }
    return restrictions;
}

bool GrMtlCaps::onAreColorTypeAndFormatCompatible(GrColorType ct,
                                                  const GrBackendFormat& format) const {
    MTLPixelFormat mtlFormat = GrBackendFormatAsMTLPixelFormat(format);
    const auto& info = this->getFormatInfo(mtlFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == ct) {
            return true;
        }
    }
    return false;
}

GrBackendFormat GrMtlCaps::onGetDefaultBackendFormat(GrColorType ct) const {
    MTLPixelFormat format = this->getFormatFromColorType(ct);
    if (!format) {
        return {};
    }
    return GrBackendFormats::MakeMtl(format);
}

GrBackendFormat GrMtlCaps::getBackendFormatFromCompressionType(
        SkTextureCompressionType compressionType) const {
    bool availMacOS11 = false;
    if (@available(macOS 11.0, *)) {
        availMacOS11 = true;
    }
    uint32_t fmt = skia_rs_mtl_shared_caps_format_from_compression_type(
            static_cast<uint32_t>(compressionType),
            kGaneshMtlIsMacBuild,
            this->isMac(),
            this->isApple(),
            availMacOS11);
    if (fmt == 0) {
        return {};
    }
    return GrBackendFormats::MakeMtl(static_cast<GrMTLPixelFormat>(fmt));
}

skgpu::Swizzle GrMtlCaps::onGetReadSwizzle(const GrBackendFormat& format,
                                           GrColorType colorType) const {
    MTLPixelFormat mtlFormat = GrBackendFormatAsMTLPixelFormat(format);
    SkASSERT(mtlFormat != MTLPixelFormatInvalid);
    const auto& info = this->getFormatInfo(mtlFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        const auto& ctInfo = info.fColorTypeInfos[i];
        if (ctInfo.fColorType == colorType) {
            return ctInfo.fReadSwizzle;
        }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.", (int)colorType,
                 static_cast<int>(mtlFormat));
    return {};
}

skgpu::Swizzle GrMtlCaps::getWriteSwizzle(const GrBackendFormat& format,
                                          GrColorType colorType) const {
    MTLPixelFormat mtlFormat = GrBackendFormatAsMTLPixelFormat(format);
    SkASSERT(mtlFormat != MTLPixelFormatInvalid);
    const auto& info = this->getFormatInfo(mtlFormat);
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        const auto& ctInfo = info.fColorTypeInfos[i];
        if (ctInfo.fColorType == colorType) {
            return ctInfo.fWriteSwizzle;
        }
    }
    SkDEBUGFAILF("Illegal color type (%d) and format (%d) combination.", (int)colorType,
                 static_cast<int>(mtlFormat));
    return {};
}

uint64_t GrMtlCaps::computeFormatKey(const GrBackendFormat& format) const {
    MTLPixelFormat mtlFormat = GrBackendFormatAsMTLPixelFormat(format);
    SkASSERT(mtlFormat != MTLPixelFormatInvalid);
    static_assert(sizeof(MTLPixelFormat) <= sizeof(uint64_t));
    return static_cast<uint64_t>(mtlFormat);
}

GrCaps::SupportedWrite GrMtlCaps::supportedWritePixelsColorType(
        GrColorType surfaceColorType, const GrBackendFormat& surfaceFormat,
        GrColorType) const {
    const auto& info = this->getFormatInfo(GrBackendFormatAsMTLPixelFormat(surfaceFormat));
    bool found = false;
    for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
        if (info.fColorTypeInfos[i].fColorType == surfaceColorType) {
            found = true;
            break;
        }
    }
    MtlSharedTransferColorType r = skia_rs_mtl_shared_caps_supported_write_pixels(
            static_cast<uint32_t>(surfaceColorType), found);
    return {static_cast<GrColorType>(r.color_type), r.offset_alignment};
}

GrCaps::SupportedRead GrMtlCaps::onSupportedReadPixelsColorType(
        GrColorType srcColorType, const GrBackendFormat& srcBackendFormat,
        GrColorType) const {
    MTLPixelFormat mtlFormat = GrBackendFormatAsMTLPixelFormat(srcBackendFormat);
    bool found = false;
    if (!skgpu::MtlFormatIsCompressed(mtlFormat)) {
        const auto& info = this->getFormatInfo(mtlFormat);
        for (int i = 0; i < info.fColorTypeInfoCount; ++i) {
            if (info.fColorTypeInfos[i].fColorType == srcColorType) {
                found = true;
                break;
            }
        }
    }
    MtlSharedTransferColorType r = skia_rs_mtl_shared_caps_supported_read_pixels(
            static_cast<uint32_t>(srcColorType),
            static_cast<uint32_t>(mtlFormat),
            kGaneshMtlIsMacBuild,
            found);
    return {static_cast<GrColorType>(r.color_type), r.offset_alignment};
}

GrProgramDesc GrMtlCaps::makeDesc(GrRenderTarget*, const GrProgramInfo& programInfo,
                                  ProgramDescOverrideFlags overrideFlags) const {
    SkASSERT(overrideFlags == ProgramDescOverrideFlags::kNone);
    GrProgramDesc desc;
    GrProgramDesc::Build(&desc, programInfo, *this);

    skgpu::KeyBuilder b(desc.key());

    MtlSharedProgramDescHeader hdr = skia_rs_mtl_shared_caps_program_desc_header(
            GrBackendFormats::AsMtlFormat(programInfo.backendFormat()),
            static_cast<uint32_t>(programInfo.numSamples()),
            programInfo.needsStencil(),
            static_cast<uint32_t>(this->preferredStencilFormat()),
            programInfo.isStencilEnabled());
    for (int i = 0; i < 4; ++i) {
        b.add32(hdr.words[i]);
    }

    programInfo.pipeline().genKey(&b, *this);
    b.add32(programInfo.primitiveTypeKey());
    b.flush();
    return desc;
}

MTLPixelFormat GrMtlCaps::getStencilPixelFormat(const GrProgramDesc& desc) const {
    const uint32_t* tail = desc.asKey() + desc.initialKeyLength() / sizeof(uint32_t);
    size_t tailWords = (desc.keyLength() - desc.initialKeyLength()) / sizeof(uint32_t);
    return static_cast<MTLPixelFormat>(
            skia_rs_mtl_shared_caps_extract_stencil_format(tail, tailWords));
}

bool GrMtlCaps::renderTargetSupportsDiscardableMSAA(const GrMtlRenderTarget* rt) const {
    return skia_rs_mtl_shared_caps_render_target_supports_discardable_msaa(
            rt->resolveAttachment() != nullptr,
            rt->resolveAttachment() ? rt->resolveAttachment()->framebufferOnly() : false,
            rt->numSamples(),
            this->preferDiscardableMSAAAttachment());
}

#if defined(GPU_TEST_UTILS)
std::vector<GrTest::TestFormatColorTypeCombination> GrMtlCaps::getTestingCombinations() const {
    size_t count = skia_rs_mtl_shared_caps_testing_combinations_count(kGaneshMtlIsMacBuild);
    std::vector<GrTest::TestFormatColorTypeCombination> combos;
    combos.reserve(count);
    for (size_t i = 0; i < count; ++i) {
        MtlSharedTestingCombo c =
                skia_rs_mtl_shared_caps_testing_combination_at(kGaneshMtlIsMacBuild, i);
        combos.push_back({static_cast<GrColorType>(c.color_type),
                          GrBackendFormats::MakeMtl(static_cast<GrMTLPixelFormat>(c.mtl_format))});
    }
    return combos;
}
#endif

#ifdef SK_ENABLE_DUMP_GPU
void GrMtlCaps::onDumpJSON(SkJSONWriter* writer) const {
    writer->beginObject("Metal caps");

    writer->beginObject("Preferred Stencil Format");
    writer->appendS32("stencil bits", GrMtlFormatStencilBits(fPreferredStencilFormat));
    writer->appendS32("total bytes", SkToS32(skgpu::MtlFormatBytesPerBlock(fPreferredStencilFormat)));
    writer->endObject();

    writer->appendCString("GPU Family",
                          skia_rs_mtl_shared_caps_gpu_family_json_name(
                                  static_cast<uint32_t>(fGPUFamily)));
    writer->appendS32("Family Group", fFamilyGroup);

    writer->beginArray("Sample Counts");
    for (int v : fSampleCounts) {
        writer->appendS32(nullptr, v);
    }
    writer->endArray();

    writer->endObject();
}
#else
void GrMtlCaps::onDumpJSON(SkJSONWriter*) const {}
#endif

// ============================================================================
// 6. GrMtlAttachment (`src/gpu/ganesh/mtl/GrMtlAttachment.mm`)
// ============================================================================

GrMtlAttachment::GrMtlAttachment(GrMtlGpu* gpu,
                                 SkISize dimensions,
                                 UsageFlags supportedUsages,
                                 id<MTLTexture> texture,
                                 skgpu::Budgeted budgeted,
                                 std::string_view label)
        : GrAttachment(
                  gpu,
                  dimensions,
                  supportedUsages,
                  texture.sampleCount,
                  texture.mipmapLevelCount > 1 ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo,
                  GrProtected::kNo,
                  label)
        , fTexture(texture) {
    this->registerWithCache(budgeted);
}

GrMtlAttachment::GrMtlAttachment(GrMtlGpu* gpu,
                                 SkISize dimensions,
                                 UsageFlags supportedUsages,
                                 id<MTLTexture> texture,
                                 GrWrapCacheable cacheable,
                                 std::string_view label)
        : GrAttachment(
                  gpu,
                  dimensions,
                  supportedUsages,
                  texture.sampleCount,
                  texture.mipmapLevelCount > 1 ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo,
                  GrProtected::kNo,
                  label)
        , fTexture(texture) {
    this->registerWithCacheWrapped(cacheable);
}

sk_sp<GrMtlAttachment> GrMtlAttachment::MakeStencil(GrMtlGpu* gpu,
                                                    SkISize dimensions,
                                                    int sampleCnt,
                                                    MTLPixelFormat format) {
    bool avail = false;
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        avail = true;
    }
    MtlSharedAttachmentUsagePlan plan = skia_rs_mtl_shared_plan_stencil_attachment(avail);
    return GrMtlAttachment::Make(gpu, dimensions,
                                 static_cast<UsageFlags>(plan.attachment_usages),
                                 sampleCnt, format, /*mipLevels=*/1,
                                 static_cast<int>(plan.mtl_texture_usage),
                                 static_cast<int>(plan.mtl_storage_mode),
                                 skgpu::Budgeted::kYes);
}

sk_sp<GrMtlAttachment> GrMtlAttachment::MakeMSAA(GrMtlGpu* gpu,
                                                 SkISize dimensions,
                                                 int sampleCnt,
                                                 MTLPixelFormat format) {
    bool avail = false;
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        avail = true;
    }
    MtlSharedAttachmentUsagePlan plan = skia_rs_mtl_shared_plan_msaa_attachment(avail);
    return GrMtlAttachment::Make(gpu, dimensions,
                                 static_cast<UsageFlags>(plan.attachment_usages),
                                 sampleCnt, format, /*mipLevels=*/1,
                                 static_cast<int>(plan.mtl_texture_usage),
                                 static_cast<int>(plan.mtl_storage_mode),
                                 skgpu::Budgeted::kYes);
}

sk_sp<GrMtlAttachment> GrMtlAttachment::MakeTexture(GrMtlGpu* gpu,
                                                    SkISize dimensions,
                                                    MTLPixelFormat format,
                                                    uint32_t mipLevels,
                                                    GrRenderable renderable,
                                                    int numSamples,
                                                    skgpu::Budgeted budgeted) {
    bool avail = false;
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        avail = true;
    }
    MtlSharedAttachmentUsagePlan plan =
            skia_rs_mtl_shared_plan_texture_attachment(renderable == GrRenderable::kYes, avail);
    return GrMtlAttachment::Make(gpu, dimensions,
                                 static_cast<UsageFlags>(plan.attachment_usages),
                                 numSamples, format, mipLevels,
                                 static_cast<int>(plan.mtl_texture_usage),
                                 static_cast<int>(plan.mtl_storage_mode),
                                 budgeted);
}

sk_sp<GrMtlAttachment> GrMtlAttachment::Make(GrMtlGpu* gpu,
                                             SkISize dimensions,
                                             UsageFlags attachmentUsages,
                                             int sampleCnt,
                                             MTLPixelFormat format,
                                             uint32_t mipLevels,
                                             int mtlTextureUsage,
                                             int mtlStorageMode,
                                             skgpu::Budgeted budgeted) {
    MtlSharedAttachmentDescPlan dp = skia_rs_mtl_shared_plan_attachment_desc(
            dimensions.width(), dimensions.height(), sampleCnt,
            static_cast<uint32_t>(format), mipLevels,
            static_cast<uint32_t>(mtlTextureUsage), static_cast<uint32_t>(mtlStorageMode));

    auto desc = [[MTLTextureDescriptor alloc] init];
    desc.textureType = static_cast<MTLTextureType>(dp.texture_type);
    desc.pixelFormat = static_cast<MTLPixelFormat>(dp.pixel_format);
    desc.width = dp.width;
    desc.height = dp.height;
    desc.depth = dp.depth;
    desc.mipmapLevelCount = dp.mip_level_count;
    desc.sampleCount = dp.sample_count;
    desc.arrayLength = dp.array_length;
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        desc.usage = static_cast<MTLTextureUsage>(dp.usage);
        desc.storageMode = static_cast<MTLStorageMode>(dp.storage_mode);
    }
    id<MTLTexture> texture = [gpu->device() newTextureWithDescriptor:desc];
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    const char* dbgLabel = skia_rs_mtl_shared_attachment_debug_label(
            static_cast<uint32_t>(attachmentUsages), sampleCnt);
    texture.label = @(dbgLabel);
#endif

    return sk_sp<GrMtlAttachment>(new GrMtlAttachment(gpu, dimensions, attachmentUsages,
                                                      texture, budgeted,
                                                      /*label=*/"MakeMtlAttachment"));
}

sk_sp<GrMtlAttachment> GrMtlAttachment::MakeWrapped(
        GrMtlGpu* gpu,
        SkISize dimensions,
        id<MTLTexture> texture,
        UsageFlags attachmentUsages,
        GrWrapCacheable cacheable,
        std::string_view label) {
    return sk_sp<GrMtlAttachment>(new GrMtlAttachment(gpu, dimensions, attachmentUsages, texture,
                                                      cacheable, label));
}

GrMtlAttachment::~GrMtlAttachment() {
    SkASSERT(!fTexture);
}

GrBackendFormat GrMtlAttachment::backendFormat() const {
    return GrBackendFormats::MakeMtl(SkToU32(fTexture.pixelFormat));
}

void GrMtlAttachment::onRelease() {
    fTexture = nil;
    GrAttachment::onRelease();
}

void GrMtlAttachment::onAbandon() {
    fTexture = nil;
    GrAttachment::onAbandon();
}

GrMtlGpu* GrMtlAttachment::getMtlGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrMtlGpu*>(this->getGpu());
}

void GrMtlAttachment::onSetLabel() {
    SkASSERT(fTexture);
    if (!this->getLabel().empty()) {
        NSString* labelStr = @(this->getLabel().c_str());
        fTexture.label = [@"_Skia_" stringByAppendingString:labelStr];
    }
}

// ============================================================================
// 7. GrMtlBuffer (`src/gpu/ganesh/mtl/GrMtlBuffer.mm`)
// ============================================================================

#ifdef SK_DEBUG
#define GR_MTL_BUFFER_VALIDATE() this->validate()
#else
#define GR_MTL_BUFFER_VALIDATE() do {} while (false)
#endif

sk_sp<GrMtlBuffer> GrMtlBuffer::Make(GrMtlGpu* gpu,
                                     size_t size,
                                     GrGpuBufferType intendedType,
                                     GrAccessPattern accessPattern) {
    return sk_sp<GrMtlBuffer>(new GrMtlBuffer(gpu,
                                              size,
                                              intendedType,
                                              accessPattern,
                                              /*label=*/"MakeMtlBuffer"));
}

GrMtlBuffer::GrMtlBuffer(GrMtlGpu* gpu, size_t size, GrGpuBufferType intendedType,
                         GrAccessPattern accessPattern, std::string_view label)
        : INHERITED(gpu, size, intendedType, accessPattern, label)
        , fIsDynamic(accessPattern != kStatic_GrAccessPattern) {
    bool avail = false;
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        avail = true;
    }
    MtlSharedBufferAllocPlan plan = skia_rs_mtl_shared_plan_buffer_alloc(
            size,
            static_cast<uint32_t>(accessPattern),
            kGaneshMtlIsMacBuild,
            gpu->mtlCaps().isMac(),
            gpu->mtlCaps().getMinBufferAlignment(),
            avail);

    fMtlBuffer = !plan.should_allocate
            ? nil
            : [gpu->device() newBufferWithLength:plan.aligned_size
                                         options:static_cast<MTLResourceOptions>(
                                                         plan.resource_options)];
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    fMtlBuffer.label = @(skia_rs_mtl_shared_buffer_type_debug_label(
            static_cast<uint32_t>(intendedType)));
#endif
    this->registerWithCache(skgpu::Budgeted::kYes);
    GR_MTL_BUFFER_VALIDATE();
}

GrMtlBuffer::~GrMtlBuffer() {
    SkASSERT(!fMtlBuffer);
    SkASSERT(!fMapPtr);
}

bool GrMtlBuffer::onUpdateData(const void* src, size_t offset, size_t size, bool preserve) {
    if (fIsDynamic) {
        this->internalMap();
        if (!fMapPtr) {
            return false;
        }
        memcpy(SkTAddOffset<void>(fMapPtr, offset), src, size);
        this->internalUnmap(offset, size);
        return true;
    }

    size_t transferAlignment = this->getGpu()->caps()->transferFromBufferToBufferAlignment();
    MtlSharedBufferTransferPlan xfer =
            skia_rs_mtl_shared_plan_static_buffer_update(offset, size, transferAlignment);
    SkASSERT(!preserve || xfer.prefix_remainder == 0);

    GrStagingBufferManager::Slice slice =
            this->mtlGpu()->stagingBufferManager()->allocateStagingBufferSlice(
                    xfer.transfer_size, this->mtlGpu()->mtlCaps().getMinBufferAlignment());
    if (!slice.fBuffer) {
        return false;
    }
    memcpy(SkTAddOffset<void>(slice.fOffsetMapPtr, xfer.prefix_remainder), src, size);

    GrMtlCommandBuffer* cmdBuffer = this->mtlGpu()->commandBuffer();
    id<MTLBlitCommandEncoder> GR_NORETAIN blitCmdEncoder = cmdBuffer->getBlitCommandEncoder();
    if (!blitCmdEncoder) {
        return false;
    }
    GrMtlBuffer* mtlBuffer = static_cast<GrMtlBuffer*>(slice.fBuffer);
    id<MTLBuffer> transferBuffer = mtlBuffer->mtlBuffer();
    [blitCmdEncoder copyFromBuffer:transferBuffer
                      sourceOffset:slice.fOffset
                          toBuffer:fMtlBuffer
                 destinationOffset:xfer.aligned_dst_offset
                              size:xfer.transfer_size];
    return true;
}

GrMtlGpu* GrMtlBuffer::mtlGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrMtlGpu*>(this->getGpu());
}

void GrMtlBuffer::onAbandon() {
    fMtlBuffer = nil;
    fMapPtr = nullptr;
    GR_MTL_BUFFER_VALIDATE();
    INHERITED::onAbandon();
}

void GrMtlBuffer::onRelease() {
    if (!this->wasDestroyed()) {
        GR_MTL_BUFFER_VALIDATE();
        fMtlBuffer = nil;
        fMapPtr = nullptr;
        GR_MTL_BUFFER_VALIDATE();
    }
    INHERITED::onRelease();
}

void GrMtlBuffer::internalMap() {
    if (fIsDynamic) {
        GR_MTL_BUFFER_VALIDATE();
        SkASSERT(!this->isMapped());
        fMapPtr = static_cast<char*>(fMtlBuffer.contents);
        GR_MTL_BUFFER_VALIDATE();
    }
}

void GrMtlBuffer::internalUnmap(size_t writtenOffset, size_t writtenSize) {
    SkASSERT(fMtlBuffer);
    if (fIsDynamic) {
        GR_MTL_BUFFER_VALIDATE();
        SkASSERT(writtenOffset + writtenSize <= this->size());
        SkASSERT(this->isMapped());
#ifdef SK_BUILD_FOR_MAC
        if (skia_rs_mtl_shared_should_notify_buffer_modified(
                    fIsDynamic, kGaneshMtlIsMacBuild, this->mtlGpu()->mtlCaps().isMac(),
                    writtenSize)) {
            SkASSERT(this->intendedType() != GrGpuBufferType::kXferGpuToCpu);
            [fMtlBuffer didModifyRange:NSMakeRange(writtenOffset, writtenSize)];
        }
#endif
        fMapPtr = nullptr;
    }
}

void GrMtlBuffer::onMap(MapType) {
    this->internalMap();
}

void GrMtlBuffer::onUnmap(MapType type) {
    this->internalUnmap(0, type == MapType::kWriteDiscard ? this->size() : 0);
}

bool GrMtlBuffer::onClearToZero() {
    SkASSERT(fMtlBuffer);
    GrMtlCommandBuffer* cmdBuffer = this->mtlGpu()->commandBuffer();
    id<MTLBlitCommandEncoder> GR_NORETAIN blitCmdEncoder = cmdBuffer->getBlitCommandEncoder();
    if (!blitCmdEncoder) {
        return false;
    }

    NSRange range{0, this->size()};
    [blitCmdEncoder fillBuffer:fMtlBuffer range:range value:0];
    cmdBuffer->addGrBuffer(sk_ref_sp(this));
    return true;
}

#ifdef SK_DEBUG
void GrMtlBuffer::validate() const {
    SkASSERT(fMtlBuffer == nil ||
             this->intendedType() == GrGpuBufferType::kVertex ||
             this->intendedType() == GrGpuBufferType::kIndex ||
             this->intendedType() == GrGpuBufferType::kXferCpuToGpu ||
             this->intendedType() == GrGpuBufferType::kXferGpuToCpu ||
             this->intendedType() == GrGpuBufferType::kDrawIndirect ||
             this->intendedType() == GrGpuBufferType::kUniform);
    SkASSERT((fMapPtr && fMtlBuffer) || !fMapPtr);
}
#endif

void GrMtlBuffer::onSetLabel() {
    SkASSERT(fMtlBuffer);
    if (!this->getLabel().empty()) {
        NSString* labelStr = @(this->getLabel().c_str());
        fMtlBuffer.label = [@"_Skia_" stringByAppendingString:labelStr];
    }
}

#undef GR_MTL_BUFFER_VALIDATE

// ============================================================================
// 8. GrMtlDepthStencil (`src/gpu/ganesh/mtl/GrMtlDepthStencil.mm`)
// ============================================================================

static MTLStencilDescriptor* make_mtl_stencil_desc(const MtlSharedStencilDescPlan& plan) {
    MTLStencilDescriptor* result = [[MTLStencilDescriptor alloc] init];
    result.stencilCompareFunction = static_cast<MTLCompareFunction>(plan.compare_function);
    result.readMask = plan.read_mask;
    result.writeMask = plan.write_mask;
    result.depthStencilPassOperation = static_cast<MTLStencilOperation>(plan.depth_stencil_pass_op);
    result.stencilFailureOperation = static_cast<MTLStencilOperation>(plan.stencil_failure_op);
    return result;
}

static GrMtlDepthStencil::Key from_ffi_ds_key(const MtlSharedDepthStencilKey& k) {
    GrMtlDepthStencil::Key out;
    out.fFront.fReadMask = k.front.read_mask;
    out.fFront.fWriteMask = k.front.write_mask;
    out.fFront.fOps = k.front.ops;
    out.fBack.fReadMask = k.back.read_mask;
    out.fBack.fWriteMask = k.back.write_mask;
    out.fBack.fOps = k.back.ops;
    return out;
}

static void extract_stencil_faces(const GrStencilSettings& stencil,
                                  GrSurfaceOrigin origin,
                                  MtlSharedStencilFaceInput* outFront,
                                  MtlSharedStencilFaceInput* outBack) {
    *outFront = {};
    *outBack = {};
    if (!stencil.isDisabled()) {
        if (stencil.isTwoSided()) {
            *outFront = to_ffi_stencil_face(stencil.postOriginCCWFace(origin));
            *outBack = to_ffi_stencil_face(stencil.postOriginCWFace(origin));
        } else {
            *outFront = to_ffi_stencil_face(stencil.singleSidedFace());
            *outBack = *outFront;
        }
    }
}

GrMtlDepthStencil* GrMtlDepthStencil::Create(const GrMtlGpu* gpu,
                                             const GrStencilSettings& stencil,
                                             GrSurfaceOrigin origin) {
    MtlSharedStencilFaceInput front, back;
    extract_stencil_faces(stencil, origin, &front, &back);
    MtlSharedDepthStencilPlan plan = skia_rs_mtl_shared_depth_stencil_plan(
            stencil.isDisabled(), !stencil.isDisabled() && stencil.isTwoSided(), front, back);

    MTLDepthStencilDescriptor* desc = [[MTLDepthStencilDescriptor alloc] init];
    if (plan.enabled) {
        if (plan.two_sided) {
            desc.frontFaceStencil = make_mtl_stencil_desc(plan.front);
            desc.backFaceStencil = make_mtl_stencil_desc(plan.back);
        } else {
            desc.frontFaceStencil = make_mtl_stencil_desc(plan.front);
            desc.backFaceStencil = desc.frontFaceStencil;
        }
    }

    return new GrMtlDepthStencil([gpu->device() newDepthStencilStateWithDescriptor:desc],
                                 from_ffi_ds_key(plan.key));
}

GrMtlDepthStencil::Key GrMtlDepthStencil::GenerateKey(const GrStencilSettings& stencil,
                                                      GrSurfaceOrigin origin) {
    MtlSharedStencilFaceInput front, back;
    extract_stencil_faces(stencil, origin, &front, &back);
    MtlSharedDepthStencilKey key = skia_rs_mtl_shared_depth_stencil_key(
            stencil.isDisabled(), !stencil.isDisabled() && stencil.isTwoSided(), front, back);
    return from_ffi_ds_key(key);
}

// ============================================================================
// 9. GrMtlSampler (`src/gpu/ganesh/mtl/GrMtlSampler.mm`)
// ============================================================================

GrMtlSampler* GrMtlSampler::Create(const GrMtlGpu* gpu, GrSamplerState samplerState) {
    bool clampToBorderSupported = false;
#ifdef SK_BUILD_FOR_MAC
    if (@available(macOS 10.12, *)) {
        clampToBorderSupported = gpu->mtlCaps().clampToBorderSupport();
    }
#endif
    MtlSharedSamplerPlan plan = skia_rs_mtl_shared_sampler_plan(
            to_ffi_sampler_input(samplerState), clampToBorderSupported);

    auto samplerDesc = [[MTLSamplerDescriptor alloc] init];
    samplerDesc.rAddressMode = static_cast<MTLSamplerAddressMode>(plan.r_address_mode);
    samplerDesc.sAddressMode = static_cast<MTLSamplerAddressMode>(plan.s_address_mode);
    samplerDesc.tAddressMode = static_cast<MTLSamplerAddressMode>(plan.t_address_mode);
    samplerDesc.magFilter = static_cast<MTLSamplerMinMagFilter>(plan.mag_filter);
    samplerDesc.minFilter = static_cast<MTLSamplerMinMagFilter>(plan.min_filter);
    samplerDesc.mipFilter = static_cast<MTLSamplerMipFilter>(plan.mip_filter);
    samplerDesc.lodMinClamp = plan.lod_min_clamp;
    samplerDesc.lodMaxClamp = plan.lod_max_clamp;
    samplerDesc.maxAnisotropy = plan.max_anisotropy;
    samplerDesc.normalizedCoordinates = plan.normalized_coordinates;
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        samplerDesc.compareFunction = static_cast<MTLCompareFunction>(plan.compare_function);
    }

    return new GrMtlSampler([gpu->device() newSamplerStateWithDescriptor:samplerDesc], plan.key);
}

GrMtlSampler::Key GrMtlSampler::GenerateKey(GrSamplerState samplerState) {
    return skia_rs_mtl_shared_sampler_key(to_ffi_sampler_input(samplerState));
}

// ============================================================================
// 10. GrMtlSemaphore (`src/gpu/ganesh/mtl/GrMtlSemaphore.mm`)
// ============================================================================

sk_sp<GrMtlEvent> GrMtlEvent::Make(GrMtlGpu* gpu) {
    if (@available(macOS 10.14, iOS 12.0, tvOS 12.0, *)) {
        id<MTLEvent> event = [gpu->device() newEvent];
        return sk_sp<GrMtlEvent>(new GrMtlEvent(event));
    } else {
        return nullptr;
    }
}

sk_sp<GrMtlEvent> GrMtlEvent::MakeWrapped(GrMTLHandle event) {
    if (@available(macOS 10.14, iOS 12.0, tvOS 12.0, *)) {
        id<MTLEvent> mtlEvent = (__bridge_transfer id<MTLEvent>)event;
        return sk_sp<GrMtlEvent>(new GrMtlEvent(mtlEvent));
    } else {
        return nullptr;
    }
}

GrBackendSemaphore GrMtlSemaphore::backendSemaphore() const {
    GrBackendSemaphore backendSemaphore;
    if (@available(macOS 10.14, iOS 12.0, tvOS 12.0, *)) {
        GrMTLHandle handle = (__bridge_retained GrMTLHandle)(fEvent->mtlEvent());
        backendSemaphore = GrBackendSemaphores::MakeMtl(handle, fValue);
    }
    return backendSemaphore;
}

// ============================================================================
// 11. GrMtlTexture (`src/gpu/ganesh/mtl/GrMtlTexture.mm`)
// ============================================================================

GrMtlTexture::GrMtlTexture(GrMtlGpu* gpu,
                           skgpu::Budgeted budgeted,
                           SkISize dimensions,
                           sk_sp<GrMtlAttachment> texture,
                           GrMipmapStatus mipmapStatus,
                           std::string_view label)
        : GrSurface(gpu, dimensions, GrProtected::kNo, label)
        , INHERITED(gpu, dimensions, GrProtected::kNo, GrTextureType::k2D, mipmapStatus, label)
        , fTexture(std::move(texture)) {
    SkDEBUGCODE(id<MTLTexture> mtlTexture = fTexture->mtlTexture();)
    SkASSERT((GrMipmapStatus::kNotAllocated == mipmapStatus) == (1 == mtlTexture.mipmapLevelCount));
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        SkASSERT(SkToBool(mtlTexture.usage & MTLTextureUsageShaderRead));
    }
    SkASSERT(!mtlTexture.framebufferOnly);
    this->registerWithCache(budgeted);
    if (skgpu::MtlFormatIsCompressed(fTexture->mtlFormat())) {
        this->setReadOnly();
    }
}

GrMtlTexture::GrMtlTexture(GrMtlGpu* gpu,
                           Wrapped,
                           SkISize dimensions,
                           sk_sp<GrMtlAttachment> texture,
                           GrMipmapStatus mipmapStatus,
                           GrWrapCacheable cacheable,
                           GrIOType ioType,
                           std::string_view label)
        : GrSurface(gpu, dimensions, GrProtected::kNo, label)
        , INHERITED(gpu, dimensions, GrProtected::kNo, GrTextureType::k2D, mipmapStatus, label)
        , fTexture(std::move(texture)) {
    SkDEBUGCODE(id<MTLTexture> mtlTexture = fTexture->mtlTexture();)
    SkASSERT((GrMipmapStatus::kNotAllocated == mipmapStatus) == (1 == mtlTexture.mipmapLevelCount));
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        SkASSERT(SkToBool(mtlTexture.usage & MTLTextureUsageShaderRead));
    }
    SkASSERT(!mtlTexture.framebufferOnly);
    if (ioType == kRead_GrIOType) {
        this->setReadOnly();
    }
    this->registerWithCacheWrapped(cacheable);
}

GrMtlTexture::GrMtlTexture(GrMtlGpu* gpu,
                           SkISize dimensions,
                           sk_sp<GrMtlAttachment> texture,
                           GrMipmapStatus mipmapStatus,
                           std::string_view label)
        : GrSurface(gpu, dimensions, GrProtected::kNo, label)
        , INHERITED(gpu, dimensions, GrProtected::kNo, GrTextureType::k2D, mipmapStatus, label)
        , fTexture(std::move(texture)) {
    SkDEBUGCODE(id<MTLTexture> mtlTexture = fTexture->mtlTexture();)
    SkASSERT((GrMipmapStatus::kNotAllocated == mipmapStatus) == (1 == mtlTexture.mipmapLevelCount));
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        SkASSERT(SkToBool(mtlTexture.usage & MTLTextureUsageShaderRead));
    }
    SkASSERT(!mtlTexture.framebufferOnly);
}

sk_sp<GrMtlTexture> GrMtlTexture::MakeNewTexture(GrMtlGpu* gpu,
                                                 skgpu::Budgeted budgeted,
                                                 SkISize dimensions,
                                                 MTLPixelFormat format,
                                                 uint32_t mipLevels,
                                                 GrMipmapStatus mipmapStatus,
                                                 std::string_view label) {
    sk_sp<GrMtlAttachment> texture = GrMtlAttachment::MakeTexture(
            gpu, dimensions, format, mipLevels, GrRenderable::kNo, /*numSamples=*/1, budgeted);
    if (!texture) {
        return nullptr;
    }
    return sk_sp<GrMtlTexture>(new GrMtlTexture(gpu, budgeted, dimensions, std::move(texture),
                                                mipmapStatus, label));
}

sk_sp<GrMtlTexture> GrMtlTexture::MakeWrappedTexture(GrMtlGpu* gpu,
                                                     SkISize dimensions,
                                                     id<MTLTexture> texture,
                                                     GrWrapCacheable cacheable,
                                                     GrIOType ioType) {
    SkASSERT(nil != texture);
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        SkASSERT(SkToBool(texture.usage & MTLTextureUsageShaderRead));
    }
    sk_sp<GrMtlAttachment> attachment =
            GrMtlAttachment::MakeWrapped(gpu, dimensions, texture,
                                         GrAttachment::UsageFlags::kTexture, cacheable,
                                         /*label=*/"MtlAttachment_MakeWrapped");
    if (!attachment) {
        return nullptr;
    }

    GrMipmapStatus mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_mtl_shared_wrapped_texture_mipmap_status(
                    static_cast<uint32_t>(texture.mipmapLevelCount)));
    return sk_sp<GrMtlTexture>(
            new GrMtlTexture(gpu, kWrapped, dimensions, std::move(attachment), mipmapStatus,
                             cacheable, ioType, /*label=*/"MtlTextureWrappedTexture"));
}

GrMtlTexture::~GrMtlTexture() {
    SkASSERT(nil == fTexture);
}

GrMtlGpu* GrMtlTexture::getMtlGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrMtlGpu*>(this->getGpu());
}

GrBackendTexture GrMtlTexture::getBackendTexture() const {
    skgpu::Mipmapped mipmapped = fTexture->mtlTexture().mipmapLevelCount > 1
                                         ? skgpu::Mipmapped::kYes
                                         : skgpu::Mipmapped::kNo;
    GrMtlTextureInfo info;
    info.fTexture.reset(GrRetainPtrFromId(fTexture->mtlTexture()));
    return GrBackendTextures::MakeMtl(this->width(), this->height(), mipmapped, info);
}

GrBackendFormat GrMtlTexture::backendFormat() const {
    return GrBackendFormats::MakeMtl(fTexture->mtlFormat());
}

void GrMtlTexture::onSetLabel() {
    SkASSERT(fTexture);
    if (!this->getLabel().empty()) {
        NSString* labelStr = @(this->getLabel().c_str());
        fTexture->mtlTexture().label = [@"_Skia_" stringByAppendingString:labelStr];
    }
}

// ============================================================================
// 12. GrMtlTextureRenderTarget (`src/gpu/ganesh/mtl/GrMtlTextureRenderTarget.mm`)
// ============================================================================

GrMtlTextureRenderTarget::GrMtlTextureRenderTarget(GrMtlGpu* gpu,
                                                   skgpu::Budgeted budgeted,
                                                   SkISize dimensions,
                                                   sk_sp<GrMtlAttachment> texture,
                                                   sk_sp<GrMtlAttachment> colorAttachment,
                                                   sk_sp<GrMtlAttachment> resolveAttachment,
                                                   GrMipmapStatus mipmapStatus,
                                                   std::string_view label)
        : GrSurface(gpu, dimensions, GrProtected::kNo, label)
        , GrMtlTexture(gpu, dimensions, std::move(texture), mipmapStatus, label)
        , GrMtlRenderTarget(gpu, dimensions, std::move(colorAttachment),
                            std::move(resolveAttachment), label) {
    this->registerWithCache(budgeted);
}

GrMtlTextureRenderTarget::GrMtlTextureRenderTarget(GrMtlGpu* gpu,
                                                   SkISize dimensions,
                                                   sk_sp<GrMtlAttachment> texture,
                                                   sk_sp<GrMtlAttachment> colorAttachment,
                                                   sk_sp<GrMtlAttachment> resolveAttachment,
                                                   GrMipmapStatus mipmapStatus,
                                                   GrWrapCacheable cacheable,
                                                   std::string_view label)
        : GrSurface(gpu, dimensions, GrProtected::kNo, label)
        , GrMtlTexture(gpu, dimensions, std::move(texture), mipmapStatus, label)
        , GrMtlRenderTarget(gpu, dimensions, std::move(colorAttachment),
                            std::move(resolveAttachment), label) {
    this->registerWithCacheWrapped(cacheable);
}

static bool create_mtl_rt_attachments(GrMtlGpu* gpu,
                                      SkISize dimensions,
                                      MTLPixelFormat format,
                                      int sampleCnt,
                                      sk_sp<GrMtlAttachment> texture,
                                      sk_sp<GrMtlAttachment>* colorAttachment,
                                      sk_sp<GrMtlAttachment>* resolveAttachment) {
    if (sampleCnt > 1) {
        auto rp = gpu->getContext()->priv().resourceProvider();
        sk_sp<GrAttachment> msaaAttachment =
                rp->makeMSAAAttachment(dimensions,
                                       GrBackendFormats::MakeMtl(format),
                                       sampleCnt,
                                       GrProtected::kNo,
                                       GrMemoryless::kNo);
        if (!msaaAttachment) {
            return false;
        }
        *colorAttachment =
                sk_sp<GrMtlAttachment>(static_cast<GrMtlAttachment*>(msaaAttachment.release()));
        *resolveAttachment = std::move(texture);
    } else {
        *colorAttachment = std::move(texture);
    }
    return true;
}

sk_sp<GrMtlTextureRenderTarget> GrMtlTextureRenderTarget::MakeNewTextureRenderTarget(
        GrMtlGpu* gpu,
        skgpu::Budgeted budgeted,
        SkISize dimensions,
        int sampleCnt,
        MTLPixelFormat format,
        uint32_t mipLevels,
        GrMipmapStatus mipmapStatus,
        std::string_view label) {
    sk_sp<GrMtlAttachment> textureAttachment =
            GrMtlAttachment::MakeTexture(gpu, dimensions, format, mipLevels, GrRenderable::kYes,
                                         /*numSamples=*/1, budgeted);
    if (!textureAttachment) {
        return nullptr;
    }
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        SkASSERT((MTLTextureUsageShaderRead | MTLTextureUsageRenderTarget) &
                 textureAttachment->mtlTexture().usage);
    }

    sk_sp<GrMtlAttachment> colorAttachment;
    sk_sp<GrMtlAttachment> resolveAttachment;
    if (!create_mtl_rt_attachments(gpu, dimensions, format, sampleCnt, textureAttachment,
                                   &colorAttachment, &resolveAttachment)) {
        return nullptr;
    }
    SkASSERT(colorAttachment);
    SkASSERT(sampleCnt == 1 || resolveAttachment);

    return sk_sp<GrMtlTextureRenderTarget>(new GrMtlTextureRenderTarget(
            gpu, budgeted, dimensions, std::move(textureAttachment), std::move(colorAttachment),
            std::move(resolveAttachment), mipmapStatus, label));
}

sk_sp<GrMtlTextureRenderTarget> GrMtlTextureRenderTarget::MakeWrappedTextureRenderTarget(
        GrMtlGpu* gpu,
        SkISize dimensions,
        int sampleCnt,
        id<MTLTexture> texture,
        GrWrapCacheable cacheable) {
    SkASSERT(nil != texture);
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        SkASSERT((MTLTextureUsageShaderRead | MTLTextureUsageRenderTarget) & texture.usage);
    }
    GrMipmapStatus mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_mtl_shared_wrapped_texture_rt_mipmap_status(
                    static_cast<uint32_t>(texture.mipmapLevelCount)));
    GrAttachment::UsageFlags textureUsageFlags = GrAttachment::UsageFlags::kTexture |
                                                 GrAttachment::UsageFlags::kColorAttachment;
    sk_sp<GrMtlAttachment> textureAttachment =
            GrMtlAttachment::MakeWrapped(gpu, dimensions, texture, textureUsageFlags, cacheable,
                                         /*label=*/"MtlAttachment_TextureAttachment");
    if (!textureAttachment) {
        return nullptr;
    }

    sk_sp<GrMtlAttachment> colorAttachment;
    sk_sp<GrMtlAttachment> resolveAttachment;
    if (!create_mtl_rt_attachments(gpu, dimensions, texture.pixelFormat, sampleCnt,
                                   textureAttachment, &colorAttachment, &resolveAttachment)) {
        return nullptr;
    }
    SkASSERT(colorAttachment);
    SkASSERT(sampleCnt == 1 || resolveAttachment);

    return sk_sp<GrMtlTextureRenderTarget>(new GrMtlTextureRenderTarget(
            gpu, dimensions, std::move(textureAttachment), std::move(colorAttachment),
            std::move(resolveAttachment), mipmapStatus, cacheable,
            /*label=*/"MtlWrappedTextureRenderTarget"));
}

size_t GrMtlTextureRenderTarget::onGpuMemorySize() const {
#ifdef SK_DEBUG
    SkASSERT(this->nonMSAAAttachment()->gpuMemorySize() == 0);
    if (this->numSamples() > 1) {
        SkASSERT(this->colorAttachment()->gpuMemorySize() ==
                 GrSurface::ComputeSize(this->backendFormat(),
                                        this->dimensions(),
                                        this->numSamples(),
                                        skgpu::Mipmapped::kNo));
    }
#endif
    return GrSurface::ComputeSize(this->backendFormat(), this->dimensions(),
                                  1 /*colorSamplesPerPixel*/, this->mipmapped());
}

void GrMtlTextureRenderTarget::onSetLabel() {
    GrMtlRenderTarget::onSetLabel();
    GrMtlTexture::onSetLabel();
}

// ============================================================================
// 13. GrMtlUtil (`src/gpu/ganesh/mtl/GrMtlUtil.mm`)
// ============================================================================

NSError* GrCreateMtlError(NSString* description, GrMtlErrorCode errorCode) {
    NSDictionary* userInfo = [NSDictionary dictionaryWithObject:description
                                                         forKey:NSLocalizedDescriptionKey];
    NSString* domain = @(skia_rs_mtl_shared_error_domain());
    return [NSError errorWithDomain:domain
                               code:(NSInteger)errorCode
                           userInfo:userInfo];
}

MTLTextureDescriptor* GrGetMTLTextureDescriptor(id<MTLTexture> mtlTexture) {
    MTLTextureDescriptor* texDesc = [[MTLTextureDescriptor alloc] init];
    texDesc.textureType = mtlTexture.textureType;
    texDesc.pixelFormat = mtlTexture.pixelFormat;
    texDesc.width = mtlTexture.width;
    texDesc.height = mtlTexture.height;
    texDesc.depth = mtlTexture.depth;
    texDesc.mipmapLevelCount = mtlTexture.mipmapLevelCount;
    texDesc.arrayLength = mtlTexture.arrayLength;
    texDesc.sampleCount = mtlTexture.sampleCount;
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        texDesc.usage = mtlTexture.usage;
    }
    return texDesc;
}

id<MTLLibrary> GrCompileMtlShaderLibrary(const GrMtlGpu* gpu,
                                         const SkSL::NativeShader& msl,
                                         GrContextOptions::ShaderErrorHandler* errorHandler) {
    TRACE_EVENT0("skia.shaders", "driver_compile_shader");
    NSString* nsSource = [[NSString alloc] initWithBytesNoCopy:const_cast<char*>(msl.fText.c_str())
                                                        length:msl.fText.size()
                                                      encoding:NSUTF8StringEncoding
                                                  freeWhenDone:NO];
    if (!nsSource) {
        return nil;
    }
    MtlSharedShaderCompilePlan plan = skia_rs_mtl_shared_plan_shader_compile();
    MTLCompileOptions* options = [[MTLCompileOptions alloc] init];
    options.languageVersion = static_cast<MTLLanguageVersion>(plan.language_version);

#if (TARGET_OS_OSX && __MAC_OS_X_VERSION_MIN_REQUIRED >= 150000) || (TARGET_OS_IOS && __IPHONE_OS_VERSION_MIN_REQUIRED >= 180000)
    options.mathMode = plan.fast_math_enabled ? MTLMathModeFast : MTLMathModeSafe;
#else
    options.fastMathEnabled = plan.fast_math_enabled ? YES : NO;
#endif

    NSError* error = nil;
    id<MTLLibrary> compiledLibrary;
    if (@available(macOS 10.15, *)) {
        compiledLibrary = [gpu->device() newLibraryWithSource:(NSString* _Nonnull)nsSource
                                                      options:options
                                                        error:&error];
    } else {
        compiledLibrary = GrMtlNewLibraryWithSource(gpu->device(), (NSString* _Nonnull)nsSource,
                                                    options, &error);
    }
    if (!compiledLibrary) {
        errorHandler->compileError(
                msl.fText.c_str(), error.debugDescription.UTF8String, /*shaderWasCached=*/false);
        return nil;
    }

    return compiledLibrary;
}

void GrPrecompileMtlShaderLibrary(const GrMtlGpu* gpu, const SkSL::NativeShader& msl) {
    NSString* nsSource = [[NSString alloc] initWithBytesNoCopy:const_cast<char*>(msl.fText.c_str())
                                                        length:msl.fText.size()
                                                      encoding:NSUTF8StringEncoding
                                                  freeWhenDone:NO];
    if (!nsSource) {
        return;
    }
    MTLNewLibraryCompletionHandler completionHandler =
            ^(id<MTLLibrary> library, NSError* error) {
                (void)library;
                (void)error;
            };
    [gpu->device() newLibraryWithSource:(NSString* _Nonnull)nsSource
                                options:nil
                      completionHandler:completionHandler];
}

class MtlCompileResult : public SkRefCnt {
public:
    MtlCompileResult() : fCompiledObject(nil), fError(nil) {}
    void set(id compiledObject, NSError* error) {
        SkAutoMutexExclusive automutex(fMutex);
        fCompiledObject = compiledObject;
        fError = error;
    }
    std::pair<id, NSError*> get() {
        SkAutoMutexExclusive automutex(fMutex);
        return std::make_pair(fCompiledObject, fError);
    }

private:
    SkMutex fMutex;
    id fCompiledObject SK_GUARDED_BY(fMutex);
    NSError* fError SK_GUARDED_BY(fMutex);
};

id<MTLLibrary> GrMtlNewLibraryWithSource(id<MTLDevice> device, NSString* mslCode,
                                         MTLCompileOptions* options, NSError** error) {
    MtlSharedShaderCompilePlan plan = skia_rs_mtl_shared_plan_shader_compile();
    dispatch_semaphore_t semaphore = dispatch_semaphore_create(0);
    sk_sp<MtlCompileResult> compileResult(new MtlCompileResult);
    compileResult->ref();
    MTLNewLibraryCompletionHandler completionHandler =
            ^(id<MTLLibrary> library, NSError* compileError) {
                compileResult->set(library, compileError);
                dispatch_semaphore_signal(semaphore);
                compileResult->unref();
            };

    [device newLibraryWithSource:mslCode
                         options:options
               completionHandler:completionHandler];

    if (dispatch_semaphore_wait(semaphore, dispatch_time(DISPATCH_TIME_NOW, plan.timeout_ns))) {
        if (error) {
            NSString* description =
                    [NSString stringWithFormat:@"Compilation took longer than %llu ms",
                                               static_cast<unsigned long long>(plan.timeout_ms)];
            *error = GrCreateMtlError(description,
                                      static_cast<GrMtlErrorCode>(plan.timeout_error_code));
        }
        return nil;
    }

    id<MTLLibrary> compiledLibrary;
    std::tie(compiledLibrary, *error) = compileResult->get();
    return compiledLibrary;
}

id<MTLRenderPipelineState> GrMtlNewRenderPipelineStateWithDescriptor(
        id<MTLDevice> device, MTLRenderPipelineDescriptor* pipelineDescriptor, NSError** error) {
    MtlSharedShaderCompilePlan plan = skia_rs_mtl_shared_plan_shader_compile();
    dispatch_semaphore_t semaphore = dispatch_semaphore_create(0);
    sk_sp<MtlCompileResult> compileResult(new MtlCompileResult);
    compileResult->ref();
    MTLNewRenderPipelineStateCompletionHandler completionHandler =
            ^(id<MTLRenderPipelineState> state, NSError* compileError) {
                compileResult->set(state, compileError);
                dispatch_semaphore_signal(semaphore);
                compileResult->unref();
            };

    [device newRenderPipelineStateWithDescriptor:pipelineDescriptor
                               completionHandler:completionHandler];

    if (dispatch_semaphore_wait(semaphore, dispatch_time(DISPATCH_TIME_NOW, plan.timeout_ns))) {
        if (error) {
            NSString* description =
                    [NSString stringWithFormat:@"Pipeline creation took longer than %llu ms",
                                               static_cast<unsigned long long>(plan.timeout_ms)];
            *error = GrCreateMtlError(description,
                                      static_cast<GrMtlErrorCode>(plan.timeout_error_code));
        }
        return nil;
    }

    id<MTLRenderPipelineState> pipelineState;
    std::tie(pipelineState, *error) = compileResult->get();
    return pipelineState;
}

id<MTLTexture> GrGetMTLTextureFromSurface(GrSurface* surface) {
    id<MTLTexture> mtlTexture = nil;
    GrMtlRenderTarget* renderTarget = static_cast<GrMtlRenderTarget*>(surface->asRenderTarget());
    if (renderTarget) {
        if (renderTarget->resolveAttachment()) {
            SkASSERT(renderTarget->numSamples() > 1);
            SkASSERT(false);
            return nil;
        }
        mtlTexture = renderTarget->colorMTLTexture();
    } else {
        GrMtlTexture* texture = static_cast<GrMtlTexture*>(surface->asTexture());
        if (texture) {
            mtlTexture = texture->mtlTexture();
        }
    }
    return mtlTexture;
}

GrMTLPixelFormat GrGetMTLPixelFormatFromMtlTextureInfo(const GrMtlTextureInfo& info) {
    id<MTLTexture> GR_NORETAIN mtlTexture = GrGetMTLTexture(info.fTexture.get());
    return static_cast<GrMTLPixelFormat>(mtlTexture.pixelFormat);
}

GrColorFormatDesc GrMtlFormatDesc(MTLPixelFormat mtlFormat) {
    MtlSharedColorFormatDesc d = skia_rs_mtl_shared_format_desc(
            static_cast<uint32_t>(mtlFormat), kGaneshMtlIsMacBuild);
    return color_format_desc_from_ffi(d);
}

SkTextureCompressionType GrMtlFormatToCompressionType(MTLPixelFormat format) {
    return static_cast<SkTextureCompressionType>(skia_rs_mtl_shared_format_to_compression_type(
            static_cast<uint32_t>(format), kGaneshMtlIsMacBuild));
}

int GrMtlTextureInfoSampleCount(const GrMtlTextureInfo& info) {
    id<MTLTexture> texture = GrGetMTLTexture(info.fTexture.get());
    if (!texture) {
        return 0;
    }
    return static_cast<int>(texture.sampleCount);
}

int GrMtlFormatStencilBits(MTLPixelFormat format) {
    return skia_rs_mtl_shared_format_stencil_bits(static_cast<uint32_t>(format));
}

#if defined(SK_DEBUG) || defined(GPU_TEST_UTILS)
bool GrMtlFormatIsBGRA8(GrMTLPixelFormat mtlFormat) {
    return skia_rs_mtl_shared_format_is_bgra8(static_cast<uint32_t>(mtlFormat));
}
#endif

GR_NORETAIN_END
