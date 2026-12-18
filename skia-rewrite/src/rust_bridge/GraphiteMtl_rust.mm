/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin Objective-C++ bridge for `skia-rs-graphite-mtl` (`P6B.12`).
// Replaces all 14 Graphite Metal `.mm` files under `src/gpu/graphite/mtl/`:
// - `MtlBackendSemaphore.mm`
// - `MtlBackendTexture.mm`
// - `MtlBuffer.mm`
// - `MtlCaps.mm`
// - `MtlCommandBuffer.mm`
// - `MtlComputePipeline.mm`
// - `MtlGraphicsPipeline.mm`
// - `MtlGraphiteUtils.mm`
// - `MtlQueueManager.mm`
// - `MtlResourceProvider.mm`
// - `MtlSampler.mm`
// - `MtlSharedContext.mm`
// - `MtlTexture.mm`
// - `MtlTextureInfo.mm`
//
// NOTE: `optional("graphite")` in `BUILD.gn` compiles Graphite Metal Objective-C++
// sources under MRC (without `-fobjc-arc`), matching upstream `src/gpu/graphite/mtl/*.mm`.

#import <Metal/Metal.h>

#include "include/core/SkContext.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/core/SkTileMode.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/ShaderErrorHandler.h"
#include "include/gpu/graphite/BackendSemaphore.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/mtl/MtlBackendContext.h"
#include "include/gpu/graphite/mtl/MtlGraphiteTypes.h"
#include "include/gpu/graphite/mtl/MtlGraphiteTypes_cpp.h"
#include "include/private/SkAlign.h"
#include "include/private/SkLog.h"
#include "src/core/SkContextPriv.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/Blend.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/SwizzlePriv.h"
#include "src/gpu/graphite/BackendSemaphorePriv.h"
#include "src/gpu/graphite/BackendTexturePriv.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/CommandBuffer.h"
#include "src/gpu/graphite/ComputePipelineDesc.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/GlobalCache.h"
#include "src/gpu/graphite/GpuWorkSubmission.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/GraphiteResourceKey.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Renderer.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/ShaderInfo.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"
#include "src/gpu/graphite/layout/Attribute.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/gpu/graphite/mtl/MtlBlitCommandEncoder.h"
#include "src/gpu/graphite/mtl/MtlBuffer.h"
#include "src/gpu/graphite/mtl/MtlCaps.h"
#include "src/gpu/graphite/mtl/MtlCommandBuffer.h"
#include "src/gpu/graphite/mtl/MtlComputeCommandEncoder.h"
#include "src/gpu/graphite/mtl/MtlComputePipeline.h"
#include "src/gpu/graphite/mtl/MtlGraphicsPipeline.h"
#include "src/gpu/graphite/mtl/MtlGraphiteUtils.h"
#include "src/gpu/graphite/mtl/MtlQueueManager.h"
#include "src/gpu/graphite/mtl/MtlRenderCommandEncoder.h"
#include "src/gpu/graphite/mtl/MtlResourceProvider.h"
#include "src/gpu/graphite/mtl/MtlSampler.h"
#include "src/gpu/graphite/mtl/MtlSharedContext.h"
#include "src/gpu/graphite/mtl/MtlTexture.h"
#include "src/gpu/graphite/render/CommonDepthStencilSettings.h"
#include "src/gpu/mtl/MtlMemoryAllocatorImpl.h"
#include "src/gpu/mtl/MtlUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_graphite_mtl.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLProgram.h"

#include <array>
#include <cstdint>
#include <memory>
#include <string>
#include <utility>
#include <vector>

namespace {

#ifdef SK_BUILD_FOR_MAC
constexpr bool kGraphiteMtlIsMacBuild = true;
#else
constexpr bool kGraphiteMtlIsMacBuild = false;
#endif

// ============================================================================
// Compile-time ABI verification between Skia/Metal SDK and `skia-rs-graphite-mtl`
// ============================================================================

using skgpu::graphite::AccessPattern;
using skgpu::graphite::Attribute;
using skgpu::graphite::CompareOp;
using skgpu::graphite::LoadOp;
using skgpu::graphite::MTLFeatureFlag;
using skgpu::graphite::MtlGraphicsPipeline;
using skgpu::graphite::MtlTextureInfo;
using skgpu::graphite::PrimitiveType;
using skgpu::graphite::SampleCount;
using skgpu::graphite::StencilOp;
using skgpu::graphite::StoreOp;
using skgpu::graphite::TextureFormat;
using skgpu::graphite::TextureUsage;
using skgpu::graphite::Tiling;
using skgpu::graphite::UniformSlot;
using skgpu::graphite::VertexAttribType;
using skgpu::graphite::kTextureFormatCount;
using skgpu::graphite::kVertexAttribTypeCount;

static_assert(kTextureFormatCount == 52);
static_assert(static_cast<uint8_t>(TextureFormat::kUnsupported) == 0);
static_assert(static_cast<uint8_t>(TextureFormat::kR8) == 1);
static_assert(static_cast<uint8_t>(TextureFormat::kRGBA8) == 19);
static_assert(static_cast<uint8_t>(TextureFormat::kBGRA8) == 26);
static_assert(static_cast<uint8_t>(TextureFormat::kRGB8_ETC2) == 32);
static_assert(static_cast<uint8_t>(TextureFormat::kRGBA8_BC1) == 35);
static_assert(static_cast<uint8_t>(TextureFormat::kExternal) == 46);
static_assert(static_cast<uint8_t>(TextureFormat::kS8) == 47);
static_assert(static_cast<uint8_t>(TextureFormat::kD32F_S8) == 51);

static_assert(static_cast<uint8_t>(SampleCount::k1) == 1);
static_assert(static_cast<uint8_t>(SampleCount::k2) == 2);
static_assert(static_cast<uint8_t>(SampleCount::k4) == 4);
static_assert(static_cast<uint8_t>(SampleCount::k8) == 8);
static_assert(static_cast<uint8_t>(SampleCount::k16) == 16);

static_assert(static_cast<uint8_t>(TextureUsage::kRender) == 0x01);
static_assert(static_cast<uint8_t>(TextureUsage::kMSRTSS) == 0x02);
static_assert(static_cast<uint8_t>(TextureUsage::kSample) == 0x04);
static_assert(static_cast<uint8_t>(TextureUsage::kCopySrc) == 0x08);
static_assert(static_cast<uint8_t>(TextureUsage::kCopyDst) == 0x10);
static_assert(static_cast<uint8_t>(TextureUsage::kStorage) == 0x20);
static_assert(static_cast<uint8_t>(TextureUsage::kHostCopy) == 0x40);
static_assert(static_cast<uint8_t>(TextureUsage::kRead) == 0x80);

static_assert(static_cast<uint8_t>(Tiling::kOptimal) == 0);
static_assert(static_cast<uint8_t>(Tiling::kLinear) == 1);

static_assert(static_cast<uint8_t>(MTLFeatureFlag::NotAvailable) == 0x00);
static_assert(static_cast<uint8_t>(MTLFeatureFlag::Atomic) == 0x01);
static_assert(static_cast<uint8_t>(MTLFeatureFlag::Filter) == 0x02);
static_assert(static_cast<uint8_t>(MTLFeatureFlag::Write) == 0x04);
static_assert(static_cast<uint8_t>(MTLFeatureFlag::Color) == 0x08);
static_assert(static_cast<uint8_t>(MTLFeatureFlag::Blend) == 0x10);
static_assert(static_cast<uint8_t>(MTLFeatureFlag::MSAA) == 0x20);
static_assert(static_cast<uint8_t>(MTLFeatureFlag::Sparse) == 0x40);
static_assert(static_cast<uint8_t>(MTLFeatureFlag::Resolve) == 0x80);

static_assert(static_cast<uint8_t>(LoadOp::kLoad) == 0);
static_assert(static_cast<uint8_t>(LoadOp::kClear) == 1);
static_assert(static_cast<uint8_t>(LoadOp::kDiscard) == 2);
static_assert(static_cast<uint8_t>(StoreOp::kStore) == 0);
static_assert(static_cast<uint8_t>(StoreOp::kDiscard) == 1);

static_assert(static_cast<uint8_t>(PrimitiveType::kTriangles) == 0);
static_assert(static_cast<uint8_t>(PrimitiveType::kTriangleStrip) == 1);
static_assert(static_cast<uint8_t>(PrimitiveType::kPoints) == 2);

static_assert(static_cast<uint8_t>(UniformSlot::kCombinedUniforms) == 0);
static_assert(static_cast<uint8_t>(UniformSlot::kStorage) == 1);

static_assert(static_cast<uint8_t>(AccessPattern::kGpuOnly) == 0);
static_assert(static_cast<uint8_t>(AccessPattern::kHostVisible) == 1);
static_assert(static_cast<uint8_t>(AccessPattern::kGpuOnlyCopySrc) == 2);

static_assert(static_cast<uint8_t>(CompareOp::kAlways) == 0);
static_assert(static_cast<uint8_t>(CompareOp::kNotEqual) == 7);
static_assert(static_cast<uint8_t>(StencilOp::kKeep) == 0);
static_assert(static_cast<uint8_t>(StencilOp::kDecClamp) == 7);

static_assert(kVertexAttribTypeCount == 27);
static_assert(static_cast<uint8_t>(VertexAttribType::kFloat) == 0);
static_assert(static_cast<uint8_t>(VertexAttribType::kUShort4_norm) == 26);

static_assert(static_cast<uint8_t>(skgpu::BlendEquation::kAdd) == 0);
static_assert(static_cast<uint8_t>(skgpu::BlendEquation::kSubtract) == 1);
static_assert(static_cast<uint8_t>(skgpu::BlendEquation::kReverseSubtract) == 2);
static_assert(static_cast<uint8_t>(skgpu::BlendCoeff::kZero) == 0);
static_assert(static_cast<uint8_t>(skgpu::BlendCoeff::kIllegal) == 16);

static_assert(static_cast<uint32_t>(SkTileMode::kClamp) == 0);
static_assert(static_cast<uint32_t>(SkTileMode::kDecal) == 3);
static_assert(static_cast<uint32_t>(SkFilterMode::kNearest) == 0);
static_assert(static_cast<uint32_t>(SkFilterMode::kLinear) == 1);
static_assert(static_cast<uint32_t>(SkMipmapMode::kNone) == 0);
static_assert(static_cast<uint32_t>(SkMipmapMode::kLinear) == 2);

static_assert(MTLPixelFormatInvalid == 0);
static_assert(MTLPixelFormatA8Unorm == 1);
static_assert(MTLPixelFormatRGBA8Unorm == 70);
static_assert(MTLPixelFormatBGRA8Unorm == 80);
static_assert(MTLPixelFormatGBGR422 == 240);
static_assert(MTLPixelFormatBGRG422 == 241);
static_assert(MTLPixelFormatStencil8 == 253);
static_assert(MTLPixelFormatDepth32Float_Stencil8 == 260);
static_assert(MTLPixelFormatBGRA10_XR == 552);
static_assert(MTLPixelFormatBGRA10_XR_sRGB == 553);
static_assert(MTLPixelFormatBGR10_XR == 554);
static_assert(MTLPixelFormatBGR10_XR_sRGB == 555);
#if defined(SK_BUILD_FOR_MAC)
static_assert(MTLPixelFormatBC1_RGBA == 130);
static_assert(MTLPixelFormatBC1_RGBA_sRGB == 131);
static_assert(MTLPixelFormatDepth24Unorm_Stencil8 == 255);
static_assert(MTLPixelFormatX24_Stencil8 == 262);
#endif

static_assert(MTLGPUFamilyApple2 == 1002);
static_assert(MTLGPUFamilyApple9 == 1009);
static_assert(MTLGPUFamilyMac2 == 2002);
static_assert(MTLLanguageVersion2_3 == ((2u << 16) + 3u));
static_assert(MTLStorageModeShared == 0);
static_assert(MTLStorageModePrivate == 2);
static_assert(MTLStorageModeMemoryless == 3);
static_assert(MTLTextureType2D == 2);
static_assert(MTLTextureType2DMultisample == 4);
static_assert(MTLLoadActionDontCare == 0);
static_assert(MTLLoadActionLoad == 1);
static_assert(MTLLoadActionClear == 2);
static_assert(MTLStoreActionDontCare == 0);
static_assert(MTLStoreActionStore == 1);
static_assert(MTLStoreActionMultisampleResolve == 2);
static_assert(MTLPrimitiveTypePoint == 0);
static_assert(MTLPrimitiveTypeTriangle == 3);
static_assert(MTLPrimitiveTypeTriangleStrip == 4);
static_assert(MTLBlendFactorZero == 0);
static_assert(MTLBlendFactorBlendColor == 11);
static_assert(MTLBlendFactorSource1Color == 15);
static_assert(MTLBlendFactorOneMinusSource1Alpha == 18);
static_assert(MTLBlendOperationAdd == 0);
static_assert(MTLBlendOperationReverseSubtract == 2);
static_assert(MTLColorWriteMaskNone == 0);
static_assert(MTLColorWriteMaskAll == 0xF);
static_assert(MTLVertexStepFunctionConstant == 0);
static_assert(MTLVertexStepFunctionPerVertex == 1);
static_assert(MTLVertexStepFunctionPerInstance == 2);
static_assert(MTLCommandBufferStatusNotEnqueued == 0);
static_assert(MTLCommandBufferStatusCommitted == 2);
static_assert(MTLCommandBufferStatusScheduled == 3);
static_assert(MTLCommandBufferStatusCompleted == 4);
static_assert(MTLCommandBufferStatusError == 5);

static_assert(MtlGraphicsPipeline::kIntrinsicUniformBufferIndex == 0);
static_assert(MtlGraphicsPipeline::kCombinedUniformIndex == 1);
static_assert(MtlGraphicsPipeline::kStaticDataBufferIndex == 2);
static_assert(MtlGraphicsPipeline::kAppendDataBufferIndex == 3);
static_assert(MtlGraphicsPipeline::kStorageBufferIndex == 4);

GraphiteMtlDeviceProbe probe_mtl_device(id<MTLDevice> device) {
    GraphiteMtlDeviceProbe probe = {};
    probe.is_mac_build = kGraphiteMtlIsMacBuild;
    probe.max_buffer_length = static_cast<uint64_t>([device maxBufferLength]);
    probe.is_intel_name = [device.name containsString:@"Intel"];

    uint32_t familyMask = 0;
    if ([device supportsFamily:MTLGPUFamilyApple9]) { familyMask |= (1u << 7); }
    if ([device supportsFamily:MTLGPUFamilyApple8]) { familyMask |= (1u << 6); }
    if ([device supportsFamily:MTLGPUFamilyApple7]) { familyMask |= (1u << 5); }
#ifdef SK_BUILD_FOR_IOS
    if ([device supportsFamily:MTLGPUFamilyApple6]) { familyMask |= (1u << 4); }
    if ([device supportsFamily:MTLGPUFamilyApple5]) { familyMask |= (1u << 3); }
    if ([device supportsFamily:MTLGPUFamilyApple4]) { familyMask |= (1u << 2); }
    if ([device supportsFamily:MTLGPUFamilyApple3]) { familyMask |= (1u << 1); }
    if ([device supportsFamily:MTLGPUFamilyApple2]) { familyMask |= (1u << 0); }
#endif
    if ([device supportsFamily:MTLGPUFamilyMac2]) { familyMask |= (1u << 8); }
    probe.family_mask = familyMask;

    uint8_t sampleMask = 1;
    if ([device supportsTextureSampleCount:2]) { sampleMask |= 2; }
    if ([device supportsTextureSampleCount:4]) { sampleMask |= 4; }
    if ([device supportsTextureSampleCount:8]) { sampleMask |= 8; }
    probe.sample_count_mask = sampleMask;

#ifdef SK_BUILD_FOR_MAC
    probe.is_depth24_stencil8_supported = [device isDepth24Stencil8PixelFormatSupported];
#else
    probe.is_depth24_stencil8_supported = false;
#endif

    return probe;
}

GraphiteMtlTextureInfoSpec to_ffi_tex_info(const MtlTextureInfo& info) {
    GraphiteMtlTextureInfoSpec spec = {};
    spec.sample_count = static_cast<uint8_t>(info.fSampleCount);
    spec.mipmapped = (info.fMipmapped == skgpu::Mipmapped::kYes);
    spec.format = static_cast<uint32_t>(info.fFormat);
    spec.usage = static_cast<uint32_t>(info.fUsage);
    spec.storage_mode = static_cast<uint32_t>(info.fStorageMode);
    spec.framebuffer_only = info.fFramebufferOnly;
    return spec;
}

MTLVertexFormat vertex_format_id_to_mtl(uint32_t formatId) {
    switch (formatId) {
        case 1:  return MTLVertexFormatFloat;
        case 2:  return MTLVertexFormatFloat2;
        case 3:  return MTLVertexFormatFloat3;
        case 4:  return MTLVertexFormatFloat4;
        case 5:  return MTLVertexFormatHalf;
        case 6:  return MTLVertexFormatHalf2;
        case 7:  return MTLVertexFormatHalf4;
        case 8:  return MTLVertexFormatInt2;
        case 9:  return MTLVertexFormatInt3;
        case 10: return MTLVertexFormatInt4;
        case 11: return MTLVertexFormatUInt2;
        case 12: return MTLVertexFormatChar;
        case 13: return MTLVertexFormatChar2;
        case 14: return MTLVertexFormatChar4;
        case 15: return MTLVertexFormatUChar;
        case 16: return MTLVertexFormatUChar2;
        case 17: return MTLVertexFormatUChar4;
        case 18: return MTLVertexFormatUCharNormalized;
        case 19: return MTLVertexFormatUChar4Normalized;
        case 20: return MTLVertexFormatShort2;
        case 21: return MTLVertexFormatShort4;
        case 22: return MTLVertexFormatUShort2;
        case 23: return MTLVertexFormatUShort2Normalized;
        case 24: return MTLVertexFormatInt;
        case 25: return MTLVertexFormatUInt;
        case 26: return MTLVertexFormatUShortNormalized;
        case 27: return MTLVertexFormatUShort4Normalized;
        default: return MTLVertexFormatInvalid;
    }
}

MTLVertexDescriptor* create_vertex_descriptor(MTLVertexStepFunction appendStepFunc,
                                              SkSpan<const Attribute> staticAttrs,
                                              SkSpan<const Attribute> appendAttrs) {
    std::vector<uint8_t> staticTypes;
    staticTypes.reserve(staticAttrs.size());
    for (const auto& attr : staticAttrs) {
        staticTypes.push_back(static_cast<uint8_t>(attr.cpuType()));
    }

    std::vector<uint8_t> appendTypes;
    appendTypes.reserve(appendAttrs.size());
    for (const auto& attr : appendAttrs) {
        appendTypes.push_back(static_cast<uint8_t>(attr.cpuType()));
    }

    const size_t totalAttrs = staticTypes.size() + appendTypes.size();
    std::vector<GraphiteMtlVertexAttrPlan> plannedAttrs(totalAttrs);
    GraphiteMtlVertexLayoutPlan staticLayout = {};
    GraphiteMtlVertexLayoutPlan appendLayout = {};

    const size_t written = skia_rs_graphite_mtl_plan_vertex_descriptor(
            static_cast<uint32_t>(appendStepFunc),
            staticTypes.empty() ? nullptr : staticTypes.data(),
            staticTypes.size(),
            appendTypes.empty() ? nullptr : appendTypes.data(),
            appendTypes.size(),
            plannedAttrs.empty() ? nullptr : plannedAttrs.data(),
            plannedAttrs.size(),
            &staticLayout,
            &appendLayout);

    MTLVertexDescriptor* vertexDescriptor = [[MTLVertexDescriptor alloc] init];
    for (size_t i = 0; i < written; ++i) {
        const auto& a = plannedAttrs[i];
        MTLVertexAttributeDescriptor* mtlAttribute = vertexDescriptor.attributes[a.attribute_index];
        MTLVertexFormat format = vertex_format_id_to_mtl(a.format_id);
        SkASSERT(MTLVertexFormatInvalid != format);
        mtlAttribute.format = format;
        mtlAttribute.offset = a.offset;
        mtlAttribute.bufferIndex = a.buffer_index;
    }

    if (staticLayout.enabled) {
        MTLVertexBufferLayoutDescriptor* layout =
                vertexDescriptor.layouts[staticLayout.buffer_index];
        layout.stepFunction = static_cast<MTLVertexStepFunction>(staticLayout.step_function);
        layout.stepRate = staticLayout.step_rate;
        layout.stride = staticLayout.stride;
    }

    if (appendLayout.enabled) {
        MTLVertexBufferLayoutDescriptor* layout =
                vertexDescriptor.layouts[appendLayout.buffer_index];
        layout.stepFunction = static_cast<MTLVertexStepFunction>(appendLayout.step_function);
        layout.stepRate = appendLayout.step_rate;
        layout.stride = appendLayout.stride;
    }

    return vertexDescriptor;
}

MTLStencilDescriptor* stencil_plan_to_mtl(const GraphiteMtlStencilFacePlan& plan) {
    MTLStencilDescriptor* result = [[MTLStencilDescriptor alloc] init];
    result.stencilCompareFunction = static_cast<MTLCompareFunction>(plan.compare_function);
    result.readMask = plan.read_mask;
    result.writeMask = plan.write_mask;
    result.depthStencilPassOperation = static_cast<MTLStencilOperation>(plan.depth_stencil_pass_op);
    result.depthFailureOperation = static_cast<MTLStencilOperation>(plan.depth_failure_op);
    result.stencilFailureOperation = static_cast<MTLStencilOperation>(plan.stencil_failure_op);
    return result;
}

skgpu::UniqueKey::Domain get_graphics_pipeline_domain() {
    static const skgpu::UniqueKey::Domain kMtlGraphicsPipelineDomain =
            skgpu::UniqueKey::GenerateDomain();
    return kMtlGraphicsPipelineDomain;
}

}  // namespace

// ============================================================================
// 1. SkContexts::MakeGraphite (`MtlGraphiteUtils.mm`)
// ============================================================================

namespace SkContexts {

std::unique_ptr<SkContext> MakeGraphite(const skgpu::graphite::MtlBackendContext& mtlContext,
                                        const SkContextOptions& contextOptions,
                                        const skgpu::graphite::ContextOptions& graphiteOptions) {
    auto context = skgpu::graphite::ContextFactory::MakeMetal(mtlContext, graphiteOptions);
    if (!context) {
        return nullptr;
    }
    return SkContextCtorAccessor::MakeContext(
            contextOptions, skgpu::graphite::ContextPriv::AsGPUContext(std::move(context)));
}

}  // namespace SkContexts

namespace skgpu::graphite {

// ============================================================================
// 2. MtlGraphiteUtils (`MtlGraphiteUtils.mm`)
// ============================================================================

namespace ContextFactory {

std::unique_ptr<Context> MakeMetal(const MtlBackendContext& backendContext,
                                   const ContextOptions& options) {
    sk_sp<SharedContext> sharedContext = MtlSharedContext::Make(backendContext, options);
    if (!sharedContext) {
        return nullptr;
    }

    sk_cfp<id<MTLCommandQueue>> queue =
            sk_ret_cfp((id<MTLCommandQueue>)(backendContext.fQueue.get()));
    auto queueManager = std::make_unique<MtlQueueManager>(std::move(queue), sharedContext.get());
    if (!queueManager) {
        return nullptr;
    }

    return ContextCtorAccessor::MakeContext(std::move(sharedContext),
                                            std::move(queueManager),
                                            options);
}

}  // namespace ContextFactory

sk_cfp<id<MTLLibrary>> MtlCompileShaderLibrary(const MtlSharedContext* sharedContext,
                                               std::string_view label,
                                               std::string_view msl,
                                               ShaderErrorHandler* errorHandler) {
    TRACE_EVENT0("skia.shaders", "driver_compile_shader");
    NSString* nsSource = [[NSString alloc] initWithBytesNoCopy:const_cast<char*>(msl.data())
                                                        length:msl.size()
                                                      encoding:NSUTF8StringEncoding
                                                  freeWhenDone:NO];
    if (!nsSource) {
        return nil;
    }
    MTLCompileOptions* options = [[MTLCompileOptions alloc] init];
    options.languageVersion =
            static_cast<MTLLanguageVersion>(skia_rs_graphite_mtl_language_version());

    NSError* error = nil;
    sk_cfp<id<MTLLibrary>> compiledLibrary(
            [sharedContext->device() newLibraryWithSource:(NSString* _Nonnull)nsSource
                                                  options:options
                                                    error:&error]);
    if (!compiledLibrary) {
        std::string mslStr(msl);
        errorHandler->compileError(
                mslStr.c_str(), error.debugDescription.UTF8String, /*shaderWasCached=*/false);
        return nil;
    }

    NSString* nsLabel = [[NSString alloc] initWithBytesNoCopy:const_cast<char*>(label.data())
                                                       length:label.size()
                                                     encoding:NSUTF8StringEncoding
                                                 freeWhenDone:NO];
    compiledLibrary.get().label = nsLabel;
    return compiledLibrary;
}

SkEnumBitMask<MTLFeatureFlag> MTLPixelFormatSupport(MTLGPUFamily family, MTLPixelFormat format) {
    uint8_t flags = skia_rs_graphite_mtl_pixel_format_support(
            static_cast<int32_t>(family), static_cast<uint32_t>(format));
    return static_cast<MTLFeatureFlag>(flags);
}

TextureFormat MTLPixelFormatToTextureFormat(MTLPixelFormat format) {
    return static_cast<TextureFormat>(
            skia_rs_graphite_mtl_pixel_format_to_texture_format(static_cast<uint32_t>(format)));
}

MTLPixelFormat TextureFormatToMTLPixelFormat(TextureFormat format) {
    return static_cast<MTLPixelFormat>(
            skia_rs_graphite_mtl_texture_format_to_pixel_format(static_cast<uint8_t>(format)));
}

// ============================================================================
// 3. MtlBackendSemaphore (`MtlBackendSemaphore.mm`)
// ============================================================================

class MtlBackendSemaphoreData final : public BackendSemaphoreData {
public:
    MtlBackendSemaphoreData(CFTypeRef mtlEvent, uint64_t value)
            : fMtlEvent(mtlEvent), fMtlValue(value) {}

#if defined(SK_DEBUG)
    skgpu::BackendApi type() const override { return skgpu::BackendApi::kMetal; }
#endif

    CFTypeRef event() const { return fMtlEvent; }
    uint64_t value() const { return fMtlValue; }

private:
    CFTypeRef fMtlEvent;  // Expected to be an id<MTLEvent>
    uint64_t fMtlValue;

    void copyTo(AnyBackendSemaphoreData& dstData) const override {
        dstData.emplace<MtlBackendSemaphoreData>(fMtlEvent, fMtlValue);
    }
};

static const MtlBackendSemaphoreData* get_and_cast_semaphore_data(const BackendSemaphore& sem) {
    auto data = BackendSemaphorePriv::GetData(sem);
    SkASSERT(!data || data->type() == skgpu::BackendApi::kMetal);
    return static_cast<const MtlBackendSemaphoreData*>(data);
}

namespace BackendSemaphores {

BackendSemaphore MakeMetal(CFTypeRef mtlEvent, uint64_t value) {
    return BackendSemaphorePriv::Make(skgpu::BackendApi::kMetal,
                                      MtlBackendSemaphoreData(mtlEvent, value));
}

CFTypeRef GetMtlEvent(const BackendSemaphore& sem) {
    if (!sem.isValid() || sem.backend() != skgpu::BackendApi::kMetal) {
        return nullptr;
    }
    const MtlBackendSemaphoreData* mtlData = get_and_cast_semaphore_data(sem);
    SkASSERT(mtlData);
    return mtlData->event();
}

uint64_t GetMtlValue(const BackendSemaphore& sem) {
    if (!sem.isValid() || sem.backend() != skgpu::BackendApi::kMetal) {
        return 0;
    }
    const MtlBackendSemaphoreData* mtlData = get_and_cast_semaphore_data(sem);
    SkASSERT(mtlData);
    return mtlData->value();
}

}  // namespace BackendSemaphores

// ============================================================================
// 4. MtlBackendTexture (`MtlBackendTexture.mm`)
// ============================================================================

class MtlBackendTextureData final : public BackendTextureData {
public:
    explicit MtlBackendTextureData(CFTypeRef tex) : fMtlTexture(tex) {}

#if defined(SK_DEBUG)
    skgpu::BackendApi type() const override { return skgpu::BackendApi::kMetal; }
#endif

    CFTypeRef texture() const { return fMtlTexture; }

private:
    CFTypeRef fMtlTexture;

    void copyTo(AnyBackendTextureData& dstData) const override {
        dstData.emplace<MtlBackendTextureData>(fMtlTexture);
    }

    bool equal(const BackendTextureData* that) const override {
        SkASSERT(!that || that->type() == skgpu::BackendApi::kMetal);
        if (auto otherMtl = static_cast<const MtlBackendTextureData*>(that)) {
            return fMtlTexture == otherMtl->fMtlTexture;
        }
        return false;
    }
};

static const MtlBackendTextureData* get_and_cast_texture_data(const BackendTexture& tex) {
    auto data = BackendTexturePriv::GetData(tex);
    SkASSERT(!data || data->type() == skgpu::BackendApi::kMetal);
    return static_cast<const MtlBackendTextureData*>(data);
}

namespace BackendTextures {

BackendTexture MakeMetal(SkISize dimensions, CFTypeRef mtlTexture) {
    return BackendTexturePriv::Make(
            dimensions, TextureInfos::MakeMetal(mtlTexture), MtlBackendTextureData(mtlTexture));
}

CFTypeRef GetMtlTexture(const BackendTexture& tex) {
    if (!tex.isValid() || tex.backend() != skgpu::BackendApi::kMetal) {
        return nullptr;
    }
    const MtlBackendTextureData* mtlData = get_and_cast_texture_data(tex);
    SkASSERT(mtlData);
    return mtlData->texture();
}

}  // namespace BackendTextures

// ============================================================================
// 5. MtlTextureInfo (`MtlTextureInfo.mm`)
// ============================================================================

MtlTextureInfo::MtlTextureInfo(CFTypeRef texture) {
    SkASSERT(texture);
    id<MTLTexture> mtlTex = (id<MTLTexture>)texture;

    GraphiteMtlTextureInfoSpec spec = skia_rs_graphite_mtl_texture_info_from_props(
            static_cast<uint32_t>(mtlTex.sampleCount),
            static_cast<uint32_t>(mtlTex.mipmapLevelCount),
            static_cast<uint32_t>(mtlTex.pixelFormat),
            static_cast<uint32_t>(mtlTex.usage),
            static_cast<uint32_t>(mtlTex.storageMode),
            mtlTex.framebufferOnly);

    fSampleCount = static_cast<SampleCount>(spec.sample_count);
    fMipmapped = spec.mipmapped ? Mipmapped::kYes : Mipmapped::kNo;
    fFormat = static_cast<MTLPixelFormat>(spec.format);
    fUsage = static_cast<MTLTextureUsage>(spec.usage);
    fStorageMode = static_cast<MTLStorageMode>(spec.storage_mode);
    fFramebufferOnly = spec.framebuffer_only;
}

TextureFormat MtlTextureInfo::viewFormat() const {
    return static_cast<TextureFormat>(
            skia_rs_graphite_mtl_texture_info_view_format(static_cast<uint32_t>(fFormat)));
}

SkString MtlTextureInfo::toBackendString() const {
    GraphiteMtlTextureInfoSpec spec = to_ffi_tex_info(*this);
    char buf[128] = {};
    skia_rs_graphite_mtl_texture_info_backend_string(&spec, buf, sizeof(buf));
    return SkString(buf);
}

bool MtlTextureInfo::isCompatible(const TextureInfo& that, bool requireExact) const {
    const auto& mt = TextureInfoPriv::Get<MtlTextureInfo>(that);
    GraphiteMtlTextureInfoSpec a = to_ffi_tex_info(*this);
    GraphiteMtlTextureInfoSpec b = to_ffi_tex_info(mt);
    return skia_rs_graphite_mtl_texture_info_is_compatible(&a, &b, requireExact);
}

namespace TextureInfos {

skgpu::graphite::TextureInfo MakeMetal(CFTypeRef mtlTexture) {
    return MakeMetal(MtlTextureInfo(mtlTexture));
}

skgpu::graphite::TextureInfo MakeMetal(const MtlTextureInfo& mtlInfo) {
    return TextureInfoPriv::Make(mtlInfo);
}

bool GetMtlTextureInfo(const TextureInfo& info, MtlTextureInfo* out) {
    return TextureInfoPriv::Copy(info, out);
}

}  // namespace TextureInfos

// ============================================================================
// 6. MtlCaps (`MtlCaps.mm`)
// ============================================================================

MtlCaps::MtlCaps(const id<MTLDevice> device, const ContextOptions& options) : Caps() {
    this->initGPUFamily(device);
    this->initCaps(device);
    this->initFormatTable(device);

    this->finishInitialization(options);
}

void MtlCaps::initGPUFamily(id<MTLDevice> device) {
    static_assert(SKGPU_GRAPHITE_METAL_SDK_VERSION >= 230);

    GraphiteMtlDeviceProbe probe = probe_mtl_device(device);
    GraphiteMtlCapsSummary summary = {};
    if (!skia_rs_graphite_mtl_caps_resolve(&probe, &summary, nullptr, 0) || !summary.valid) {
        SK_ABORT("Unable to detect supported MTLGPUFamily");
    }
    fGPUFamily = static_cast<MTLGPUFamily>(summary.gpu_family);
}

void MtlCaps::initCaps(const id<MTLDevice> device) {
#if defined(GPU_TEST_UTILS)
    const char* name = [[device name] UTF8String];
    if (name) {
        this->setDeviceName(name);
    }
#endif

    GraphiteMtlDeviceProbe probe = probe_mtl_device(device);
    GraphiteMtlCapsSummary summary = {};
    bool ok = skia_rs_graphite_mtl_caps_resolve(&probe, &summary, nullptr, 0);
    SkASSERT(ok && summary.valid);
    (void)ok;

    fMaxTextureSize = summary.max_texture_size;
    fRequiredUniformBufferAlignment = summary.required_uniform_buffer_alignment;
    fRequiredStorageBufferAlignment = summary.required_storage_buffer_alignment;
    fRequiredTransferBufferAlignment = summary.required_transfer_buffer_alignment;

    fResourceBindingReqs.fBackendApi = BackendApi::kMetal;
    fResourceBindingReqs.fUniformBufferLayout = Layout::kMetal;
    fResourceBindingReqs.fStorageBufferLayout = Layout::kMetal;
    fResourceBindingReqs.fUniformsSetIdx = 0;
    fResourceBindingReqs.fTextureSamplerSetIdx = 0;
    fResourceBindingReqs.fComputeUsesDistinctIdxRangesForTextures = true;
    fResourceBindingReqs.fIntrinsicBufferBinding =
            MtlGraphicsPipeline::kIntrinsicUniformBufferIndex;
    fResourceBindingReqs.fCombinedUniformBufferBinding = MtlGraphicsPipeline::kCombinedUniformIndex;
    fResourceBindingReqs.fStorageBufferBinding = MtlGraphicsPipeline::kStorageBufferIndex;
    fResourceBindingReqs.fMaxStorageBufferBytes = summary.max_storage_buffer_bytes;

    fStorageBufferSupport = summary.storage_buffer_support;
    SkASSERT(fStorageBufferSupport);
    fComputeSupport = summary.compute_support;
    fMaxVaryings = summary.max_varyings;
    fClampToBorderSupport = summary.clamp_to_border_support;
    if (summary.avoid_msaa) {
        fAvoidMSAA = true;
    }

    SkSL::ShaderCaps* shaderCaps = fShaderCaps.get();
    shaderCaps->fDualSourceBlendingSupport = summary.dual_source_blending_support;
    shaderCaps->fVectorClampMinMaxSupport = summary.vector_clamp_min_max_support;
    if (summary.fb_fetch_support) {
        shaderCaps->fFBFetchSupport = true;
        shaderCaps->fFBFetchColorName = "sk_LastFragColor";
    }
    shaderCaps->fSubgroupSupport = summary.subgroup_support;
    shaderCaps->fSubgroupMaximalReconvergence = summary.subgroup_maximal_reconvergence;
}

void MtlCaps::initFormatTable(const id<MTLDevice> device) {
    GraphiteMtlDeviceProbe probe = probe_mtl_device(device);
    GraphiteMtlCapsSummary summary = {};
    GraphiteMtlFormatSupport formats[kTextureFormatCount] = {};
    bool ok = skia_rs_graphite_mtl_caps_resolve(&probe, &summary, formats, kTextureFormatCount);
    SkASSERT(ok && summary.valid);
    (void)ok;

    for (int i = 0; i < kTextureFormatCount; ++i) {
        auto& [supportedUsage, supportedSampleCounts] = fFormatSupport[(int)Tiling::kOptimal][i];
        supportedUsage = static_cast<TextureUsage>(formats[i].usage_mask);
        supportedSampleCounts = static_cast<SampleCount>(formats[i].sample_count_mask);
    }
}

std::pair<SkEnumBitMask<TextureUsage>, Tiling> MtlCaps::getTextureUsage(
        const TextureInfo& info) const {
    const auto& mtlInfo = TextureInfoPriv::Get<MtlTextureInfo>(info);
    GraphiteMtlTextureUsageResult res = skia_rs_graphite_mtl_caps_get_texture_usage(
            static_cast<uint32_t>(mtlInfo.fUsage), mtlInfo.fFramebufferOnly);
    return {static_cast<TextureUsage>(res.usage_mask), static_cast<Tiling>(res.tiling)};
}

TextureInfo MtlCaps::onGetDefaultTextureInfo(SkEnumBitMask<TextureUsage> usage,
                                             TextureFormat format,
                                             SampleCount sampleCount,
                                             Mipmapped mipmapped,
                                             Protected,
                                             Discardable discardable) const {
    SkASSERT(!SkToBool(usage & TextureUsage::kHostCopy) &&
             !SkToBool(usage & TextureUsage::kMSRTSS));

    GraphiteMtlTextureInfoSpec spec = skia_rs_graphite_mtl_caps_default_texture_info(
            static_cast<uint8_t>(usage.value()),
            static_cast<uint8_t>(format),
            static_cast<uint8_t>(sampleCount),
            mipmapped == Mipmapped::kYes,
            discardable == Discardable::kYes,
            this->isApple());

    SkASSERT(static_cast<MTLPixelFormat>(spec.format) != MTLPixelFormatInvalid);

    MtlTextureInfo info;
    info.fSampleCount = static_cast<SampleCount>(spec.sample_count);
    info.fMipmapped = spec.mipmapped ? Mipmapped::kYes : Mipmapped::kNo;
    info.fFormat = static_cast<MTLPixelFormat>(spec.format);
    info.fUsage = static_cast<MTLTextureUsage>(spec.usage);
    info.fStorageMode = static_cast<MTLStorageMode>(spec.storage_mode);
    info.fFramebufferOnly = spec.framebuffer_only;

    return TextureInfos::MakeMetal(info);
}

static constexpr uint16_t kMtlGraphicsPipelineKeyData32Count = 4;

UniqueKey MtlCaps::makeGraphicsPipelineKey(const GraphicsPipelineDesc& pipelineDesc,
                                           const RenderPassDesc& renderPassDesc) const {
    uint32_t words[kMtlGraphicsPipelineKeyData32Count] = {};
    skia_rs_graphite_mtl_caps_graphics_pipeline_key(
            static_cast<uint32_t>(pipelineDesc.renderStepID()),
            pipelineDesc.paintParamsID().asUInt(),
            static_cast<uint8_t>(renderPassDesc.fColorAttachment.fFormat),
            static_cast<uint8_t>(renderPassDesc.fColorAttachment.fSampleCount),
            static_cast<uint8_t>(renderPassDesc.fDepthStencilAttachment.fFormat),
            static_cast<uint8_t>(renderPassDesc.fDepthStencilAttachment.fSampleCount),
            renderPassDesc.fWriteSwizzle.asKey(),
            words);

    UniqueKey pipelineKey;
    {
        UniqueKey::Builder builder(&pipelineKey, get_graphics_pipeline_domain(),
                                   kMtlGraphicsPipelineKeyData32Count, "MtlGraphicsPipeline");
        for (int i = 0; i < kMtlGraphicsPipelineKeyData32Count; ++i) {
            builder[i] = words[i];
        }
        builder.finish();
    }
    return pipelineKey;
}

bool MtlCaps::extractGraphicsDescs(const UniqueKey& key,
                                   GraphicsPipelineDesc* pipelineDesc,
                                   RenderPassDesc* renderPassDesc,
                                   const RendererProvider* rendererProvider) const {
    SkASSERT(key.domain() == get_graphics_pipeline_domain());
    SkASSERT(key.dataSize() == 4 * kMtlGraphicsPipelineKeyData32Count);

    const uint32_t* rawKeyData = key.data();
    SkASSERT(RenderStep::IsValidRenderStepID(rawKeyData[0]));

    GraphiteMtlExtractedGraphicsDescs extracted =
            skia_rs_graphite_mtl_caps_extract_graphics_descs(
                    rawKeyData, this->avoidMSAA(), this->avoidDepthMode());
    if (!extracted.valid) {
        return false;
    }

    const RenderStep::RenderStepID renderStepID =
            static_cast<RenderStep::RenderStepID>(extracted.render_step_id);
    const UniquePaintParamsID paintParamsID =
            extracted.paint_params_id ? UniquePaintParamsID(extracted.paint_params_id)
                                      : UniquePaintParamsID::Invalid();
    const TextureFormat colorFormat = static_cast<TextureFormat>(extracted.color_format);
    const SampleCount colorSampleCount = static_cast<SampleCount>(extracted.color_sample_count);
    const TextureFormat dsFormat = static_cast<TextureFormat>(extracted.ds_format);
    const SampleCount dsSampleCount = static_cast<SampleCount>(extracted.ds_sample_count);

    SkASSERT(colorSampleCount == dsSampleCount || dsFormat == TextureFormat::kUnsupported);
    *renderPassDesc = {};
    renderPassDesc->fColorAttachment = {colorFormat,
                                        LoadOp::kClear,
                                        StoreOp::kStore,
                                        colorSampleCount};
    if (extracted.include_depth_stencil) {
        renderPassDesc->fDepthStencilAttachment = {dsFormat,
                                                   LoadOp::kClear,
                                                   StoreOp::kDiscard,
                                                   dsSampleCount};
    }
    if (extracted.has_resolve_attachment) {
        renderPassDesc->fColorResolveAttachment = {colorFormat,
                                                   LoadOp::kClear,
                                                   StoreOp::kStore,
                                                   SampleCount::k1};
        renderPassDesc->fColorAttachment.fStoreOp = StoreOp::kDiscard;
    }

    renderPassDesc->fSampleCount = colorSampleCount;
    renderPassDesc->fWriteSwizzle = SwizzleCtorAccessor::Make(extracted.write_swizzle_key);
    renderPassDesc->fDstReadStrategy = this->getDstReadStrategy();

    const RenderStep* renderStep = rendererProvider->lookup(renderStepID);
    UniquePaintParamsID paintID = renderStep->performsShading() ? paintParamsID
                                                                : UniquePaintParamsID::Invalid();
    *pipelineDesc = GraphicsPipelineDesc(renderStep->renderStepID(), paintID);
    return true;
}

uint32_t MtlCaps::getRenderPassDescKey(const RenderPassDesc& renderPassDesc) const {
    static_assert(kTextureFormatCount <= 256);
    SkASSERT(renderPassDesc.fColorAttachment.fFormat != TextureFormat::kUnsupported ||
             renderPassDesc.fColorAttachment.fSampleCount == SampleCount::k1);
    SkASSERT(renderPassDesc.fDepthStencilAttachment.fFormat != TextureFormat::kUnsupported ||
             renderPassDesc.fDepthStencilAttachment.fSampleCount == SampleCount::k1);

    return skia_rs_graphite_mtl_caps_render_pass_desc_key(
            static_cast<uint8_t>(renderPassDesc.fColorAttachment.fFormat),
            static_cast<uint8_t>(renderPassDesc.fColorAttachment.fSampleCount),
            static_cast<uint8_t>(renderPassDesc.fDepthStencilAttachment.fFormat),
            static_cast<uint8_t>(renderPassDesc.fDepthStencilAttachment.fSampleCount));
}

UniqueKey MtlCaps::makeComputePipelineKey(const ComputePipelineDesc& pipelineDesc) const {
    UniqueKey pipelineKey;
    {
        static const skgpu::UniqueKey::Domain kComputePipelineDomain = UniqueKey::GenerateDomain();
        UniqueKey::Builder builder(&pipelineKey, kComputePipelineDomain, 1, "ComputePipeline");
        builder[0] = pipelineDesc.computeStep()->uniqueID();
        builder.finish();
    }
    return pipelineKey;
}

void MtlCaps::buildKeyForTexture(SkISize dimensions,
                                 const TextureInfo& info,
                                 ResourceType type,
                                 GraphiteResourceKey* key) const {
    const auto& mtlInfo = TextureInfoPriv::Get<MtlTextureInfo>(info);
    SkASSERT(!dimensions.isEmpty());
    static_assert(sizeof(MTLPixelFormat) <= sizeof(uint64_t));
    SkASSERT(mtlInfo.fFormat != MTLPixelFormatInvalid);
    SkASSERT(SamplesToKey(info.sampleCount()) < (1u << kNumSampleKeyBits));
    SkASSERT(mtlInfo.fUsage < (1u << 5));
    SkASSERT(mtlInfo.fStorageMode < (1u << 2));

    uint32_t words[5] = {};
    skia_rs_graphite_mtl_caps_build_texture_key(
            dimensions.width(),
            dimensions.height(),
            static_cast<uint64_t>(mtlInfo.fFormat),
            static_cast<uint8_t>(info.sampleCount()),
            mtlInfo.fMipmapped == Mipmapped::kYes,
            info.isProtected() == Protected::kYes,
            static_cast<uint32_t>(mtlInfo.fUsage),
            static_cast<uint32_t>(mtlInfo.fStorageMode),
            mtlInfo.fFramebufferOnly,
            words);

    static constexpr uint16_t kNum32DataCnt = 5;
    GraphiteResourceKey::Builder builder(key, type, kNum32DataCnt);
    for (int i = 0; i < kNum32DataCnt; ++i) {
        builder[i] = words[i];
    }
}

// ============================================================================
// 7. MtlBuffer (`MtlBuffer.mm`)
// ============================================================================

sk_sp<Buffer> MtlBuffer::Make(const MtlSharedContext* sharedContext,
                              size_t size,
                              BufferType type,
                              AccessPattern accessPattern,
                              std::string_view label) {
    (void)type;
    GraphiteMtlBufferPlan plan = skia_rs_graphite_mtl_plan_buffer(
            size,
            static_cast<uint8_t>(accessPattern),
            kGraphiteMtlIsMacBuild,
            sharedContext->mtlCaps().isMac());
    if (!plan.should_allocate) {
        return nullptr;
    }

    sk_cfp<id<MTLBuffer>> buffer(
            [sharedContext->device() newBufferWithLength:size
                                                 options:static_cast<MTLResourceOptions>(
                                                                 plan.resource_options)]);
    if (!buffer) {
        return nullptr;
    }

    return sk_sp<Buffer>(new MtlBuffer(sharedContext, size, std::move(buffer), label));
}

MtlBuffer::MtlBuffer(const MtlSharedContext* sharedContext,
                     size_t size,
                     sk_cfp<id<MTLBuffer>> buffer,
                     std::string_view label)
        : Buffer(sharedContext,
                 size,
                 Protected::kNo,
                 label,
                 /*reusableRequiresPurgeable=*/skia_rs_graphite_mtl_buffer_can_map(
                         static_cast<uint32_t>((*buffer).storageMode)))
        , fBuffer(std::move(buffer)) {
    this->synchronizeBackendLabel();
}

void MtlBuffer::onMap() {
    SkASSERT(fBuffer);
    SkASSERT(!this->isMapped());

    if (!skia_rs_graphite_mtl_buffer_can_map(static_cast<uint32_t>((*fBuffer).storageMode))) {
        return;
    }

    fMapPtr = static_cast<char*>((*fBuffer).contents);
}

void MtlBuffer::onUnmap() {
    SkASSERT(fBuffer);
    SkASSERT(this->isMapped());
#ifdef SK_BUILD_FOR_MAC
    if (skia_rs_graphite_mtl_buffer_needs_did_modify_range(
                kGraphiteMtlIsMacBuild, static_cast<uint32_t>((*fBuffer).storageMode))) {
        [*fBuffer didModifyRange:NSMakeRange(0, this->size())];
    }
#endif
    fMapPtr = nullptr;
}

void MtlBuffer::freeGpuData() {
    fMapPtr = nullptr;
    fBuffer.reset();
}

void MtlBuffer::setBackendLabel(char const* label) {
    SkASSERT(label);
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    NSString* labelStr = @(label);
    this->mtlBuffer().label = labelStr;
#else
    (void)label;
#endif
}

// ============================================================================
// 8. MtlTexture (`MtlTexture.mm`)
// ============================================================================

sk_cfp<id<MTLTexture>> MtlTexture::MakeMtlTexture(const MtlSharedContext* sharedContext,
                                                  SkISize dimensions,
                                                  const TextureInfo& info) {
    const Caps* caps = sharedContext->caps();
    const auto& mtlInfo = TextureInfoPriv::Get<MtlTextureInfo>(info);
    SkASSERT(!mtlInfo.fFramebufferOnly);

    const bool isTexturable =
            (mtlInfo.fUsage & MTLTextureUsageShaderRead) ? caps->isTexturable(info) : true;
    const bool isRenderable =
            (mtlInfo.fUsage & MTLTextureUsageRenderTarget) ? caps->isRenderable(info) : true;
    const bool isStorage =
            (mtlInfo.fUsage & MTLTextureUsageShaderWrite) ? caps->isStorage(info) : true;

    GraphiteMtlTexturePlan plan = skia_rs_graphite_mtl_plan_texture(
            dimensions.width(),
            dimensions.height(),
            caps->maxTextureSize(),
            static_cast<uint8_t>(info.sampleCount()),
            info.mipmapped() == Mipmapped::kYes,
            static_cast<uint32_t>(mtlInfo.fFormat),
            static_cast<uint32_t>(mtlInfo.fUsage),
            static_cast<uint32_t>(mtlInfo.fStorageMode),
            mtlInfo.fFramebufferOnly,
            isTexturable,
            isRenderable,
            isStorage);
    if (!plan.valid) {
        return nullptr;
    }

    sk_cfp<MTLTextureDescriptor*> desc([[MTLTextureDescriptor alloc] init]);
    (*desc).textureType = static_cast<MTLTextureType>(plan.texture_type);
    (*desc).pixelFormat = static_cast<MTLPixelFormat>(plan.pixel_format);
    (*desc).width = plan.width;
    (*desc).height = plan.height;
    (*desc).depth = plan.depth;
    (*desc).mipmapLevelCount = plan.mipmap_level_count;
    (*desc).sampleCount = plan.sample_count;
    (*desc).arrayLength = plan.array_length;
    (*desc).usage = static_cast<MTLTextureUsage>(plan.usage);
    (*desc).storageMode = static_cast<MTLStorageMode>(plan.storage_mode);

    sk_cfp<id<MTLTexture>> texture([sharedContext->device() newTextureWithDescriptor:desc.get()]);
    return texture;
}

MtlTexture::MtlTexture(const MtlSharedContext* sharedContext,
                       SkISize dimensions,
                       const TextureInfo& info,
                       sk_cfp<id<MTLTexture>> texture,
                       Ownership ownership,
                       std::string_view label)
        : Texture(sharedContext,
                  dimensions,
                  info,
                  /*isTransient=*/skia_rs_graphite_mtl_texture_is_transient(
                          static_cast<uint32_t>(
                                  TextureInfoPriv::Get<MtlTextureInfo>(info).fStorageMode)),
                  /*mutableState=*/nullptr,
                  ownership,
                  label)
        , fTexture(std::move(texture)) {
    this->synchronizeBackendLabel();
}

sk_sp<Texture> MtlTexture::Make(const MtlSharedContext* sharedContext,
                                SkISize dimensions,
                                const TextureInfo& info,
                                std::string_view label) {
    sk_cfp<id<MTLTexture>> texture = MakeMtlTexture(sharedContext, dimensions, info);
    if (!texture) {
        return nullptr;
    }
    return sk_sp<Texture>(new MtlTexture(sharedContext,
                                         dimensions,
                                         info,
                                         std::move(texture),
                                         Ownership::kOwned,
                                         label));
}

sk_sp<Texture> MtlTexture::MakeWrapped(const MtlSharedContext* sharedContext,
                                       SkISize dimensions,
                                       const TextureInfo& info,
                                       sk_cfp<id<MTLTexture>> texture,
                                       std::string_view label) {
    return sk_sp<Texture>(new MtlTexture(sharedContext,
                                         dimensions,
                                         info,
                                         std::move(texture),
                                         Ownership::kWrapped,
                                         label));
}

void MtlTexture::freeGpuData() { fTexture.reset(); }

void MtlTexture::setBackendLabel(char const* label) {
    SkASSERT(label);
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    NSString* labelStr = @(label);
    this->mtlTexture().label = labelStr;
#else
    (void)label;
#endif
}

// ============================================================================
// 9. MtlSampler (`MtlSampler.mm`)
// ============================================================================

MtlSampler::MtlSampler(const MtlSharedContext* sharedContext,
                       sk_cfp<id<MTLSamplerState>> samplerState)
        : Sampler(sharedContext), fSamplerState(std::move(samplerState)) {}

sk_sp<MtlSampler> MtlSampler::Make(const MtlSharedContext* sharedContext,
                                   const SkSamplingOptions& samplingOptions,
                                   SkTileMode xTileMode,
                                   SkTileMode yTileMode) {
    const bool clampToBorder = sharedContext->mtlCaps().clampToBorderSupport();
    SkASSERT(xTileMode != SkTileMode::kDecal || clampToBorder);
    SkASSERT(yTileMode != SkTileMode::kDecal || clampToBorder);

    GraphiteMtlSamplerPlan plan = skia_rs_graphite_mtl_plan_sampler(
            static_cast<uint32_t>(samplingOptions.filter),
            static_cast<uint32_t>(samplingOptions.mipmap),
            static_cast<uint32_t>(xTileMode),
            static_cast<uint32_t>(yTileMode),
            clampToBorder);

    sk_cfp<MTLSamplerDescriptor*> desc([[MTLSamplerDescriptor alloc] init]);
    (*desc).rAddressMode = static_cast<MTLSamplerAddressMode>(plan.r_address_mode);
    (*desc).sAddressMode = static_cast<MTLSamplerAddressMode>(plan.s_address_mode);
    (*desc).tAddressMode = static_cast<MTLSamplerAddressMode>(plan.t_address_mode);
    (*desc).magFilter = static_cast<MTLSamplerMinMagFilter>(plan.mag_filter);
    (*desc).minFilter = static_cast<MTLSamplerMinMagFilter>(plan.min_filter);
    (*desc).mipFilter = static_cast<MTLSamplerMipFilter>(plan.mip_filter);
    (*desc).lodMinClamp = plan.lod_min_clamp;
    (*desc).lodMaxClamp = plan.lod_max_clamp;
    (*desc).maxAnisotropy = plan.max_anisotropy;
    (*desc).normalizedCoordinates = plan.normalized_coordinates;
    (*desc).compareFunction = static_cast<MTLCompareFunction>(plan.compare_function);
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    char labelBuf[64] = {};
    skia_rs_graphite_mtl_sampler_debug_label(
            static_cast<uint32_t>(xTileMode),
            static_cast<uint32_t>(yTileMode),
            static_cast<uint32_t>(samplingOptions.filter),
            static_cast<uint32_t>(samplingOptions.mipmap),
            labelBuf,
            sizeof(labelBuf));
    (*desc).label = @(labelBuf);
#endif

    sk_cfp<id<MTLSamplerState>> sampler(
            [sharedContext->device() newSamplerStateWithDescriptor:desc.get()]);
    if (!sampler) {
        return nullptr;
    }
    return sk_sp<MtlSampler>(new MtlSampler(sharedContext, std::move(sampler)));
}

void MtlSampler::freeGpuData() { fSamplerState.reset(); }

// ============================================================================
// 10. MtlSharedContext (`MtlSharedContext.mm`)
// ============================================================================

sk_sp<SharedContext> MtlSharedContext::Make(const MtlBackendContext& context,
                                            const ContextOptions& options) {
    if (@available(macOS 12, iOS 15.0, tvOS 15.0, *)) {
        // Supported OS version
    } else {
        SKIA_LOG_E("Skia's Graphite backend no longer supports this OS version.");
#ifdef SK_BUILD_FOR_IOS
        SKIA_LOG_E("Minimum supported version is iOS/tvOS 15.0.");
#else
        SKIA_LOG_E("Minimum supported version is MacOS 12.");
#endif
        return nullptr;
    }

    sk_cfp<id<MTLDevice>> device = sk_ret_cfp((id<MTLDevice>)(context.fDevice.get()));

    std::unique_ptr<const MtlCaps> caps(new MtlCaps(device.get(), options));

    sk_sp<MtlMemoryAllocator> memoryAllocator = skgpu::MtlMemoryAllocatorImpl::Make(device.get());
    if (!memoryAllocator) {
        SkDEBUGFAIL("No supplied Metal memory allocator and unable to create one internally.");
        return nullptr;
    }

    return sk_sp<SharedContext>(new MtlSharedContext(std::move(device),
                                                     std::move(memoryAllocator),
                                                     std::move(caps),
                                                     options.fExecutor,
                                                     options.fUserDefinedKnownRuntimeEffects));
}

MtlSharedContext::MtlSharedContext(sk_cfp<id<MTLDevice>> device,
                                   sk_sp<skgpu::MtlMemoryAllocator> memoryAllocator,
                                   std::unique_ptr<const MtlCaps> caps,
                                   ExecutorType* executor,
                                   SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects)
        : SharedContext(std::move(caps),
                        BackendApi::kMetal,
                        executor,
                        userDefinedKnownRuntimeEffects)
        , fMemoryAllocator(std::move(memoryAllocator))
        , fDevice(std::move(device)) {
    fThreadSafeResourceProvider = std::make_unique<MtlThreadSafeResourceProvider>(
            this->makeResourceProvider(&fSingleOwner,
                                       SK_InvalidGenID,
                                       kThreadedSafeResourceBudget));

    static constexpr DepthStencilSettings kIgnoreDSS;

    for (CompareOp depthTest : {CompareOp::kLess, CompareOp::kLEqual}) {
        for (bool depthWrite : {true, false}) {
            for (auto [stencil, name] :
                 std::initializer_list<std::pair<StencilSettings, const char*>>{
                         {StencilSettings{}, "direct"},
                         {kWindingStencilPass, "winding-stencil"},
                         {kEvenOddStencilPass, "evenodd-stencil"},
                         {kIncrementStencilPass, "increment-stencil"},
                         {kRegularCoverPass, "regular-cover"},
                         {kInverseCoverPass, "inverse-cover"},
                 }) {
                DepthStencilSettings dss = {{depthTest, depthWrite}, stencil};
                fDepthStencilStates.push_back(
                        {dss, this->createCompatibleDepthStencilState(dss, name)});
            }
        }
    }
    fDepthStencilStates.push_back(
            {kIgnoreDSS, this->createCompatibleDepthStencilState(kIgnoreDSS, "ignore")});
}

MtlSharedContext::~MtlSharedContext() {
    fThreadSafeResourceProvider.reset();
    this->globalCache()->deleteResources();
}

MtlThreadSafeResourceProvider* MtlSharedContext::threadSafeResourceProvider() const {
    return static_cast<MtlThreadSafeResourceProvider*>(fThreadSafeResourceProvider.get());
}

std::unique_ptr<ResourceProvider> MtlSharedContext::makeResourceProvider(
        SingleOwner* singleOwner,
        uint32_t recorderID,
        size_t resourceBudget) {
    return std::unique_ptr<ResourceProvider>(
            new MtlResourceProvider(this, singleOwner, recorderID, resourceBudget));
}

sk_cfp<id<MTLDepthStencilState>> MtlSharedContext::getCompatibleDepthStencilState(
        const DepthStencilSettings& depthStencilSettings) const {
    for (auto&& dssToMtl : fDepthStencilStates) {
        if (dssToMtl.first == depthStencilSettings) {
            return dssToMtl.second;
        }
    }

    SkASSERTF(false, "Unexpected depth stencil settings");
    return this->createCompatibleDepthStencilState(depthStencilSettings,
                                                   "Runtime DepthStencilSettings");
}

sk_cfp<id<MTLDepthStencilState>> MtlSharedContext::createCompatibleDepthStencilState(
        const DepthStencilSettings& depthStencilSettings,
        const char* label) const {
    const auto& [depthSettings, stencilSettings] = depthStencilSettings;

    GraphiteMtlDepthStencilSpec spec = {};
    spec.depth_compare_op = static_cast<uint8_t>(depthSettings.fCompareOp);
    spec.depth_write_enabled = depthSettings.fWriteEnabled;
    spec.front_face = {
            static_cast<uint8_t>(stencilSettings.fFrontFace.fStencilFailOp),
            static_cast<uint8_t>(stencilSettings.fFrontFace.fDepthFailOp),
            static_cast<uint8_t>(stencilSettings.fFrontFace.fDepthStencilPassOp),
            static_cast<uint8_t>(stencilSettings.fFrontFace.fCompareOp),
    };
    spec.back_face = {
            static_cast<uint8_t>(stencilSettings.fBackFace.fStencilFailOp),
            static_cast<uint8_t>(stencilSettings.fBackFace.fDepthFailOp),
            static_cast<uint8_t>(stencilSettings.fBackFace.fDepthStencilPassOp),
            static_cast<uint8_t>(stencilSettings.fBackFace.fCompareOp),
    };
    spec.stencil_ref = stencilSettings.fReferenceValue;
    spec.stencil_read_mask = stencilSettings.fReadMask;
    spec.stencil_write_mask = stencilSettings.fWriteMask;

    GraphiteMtlDepthStencilPlan plan = skia_rs_graphite_mtl_plan_depth_stencil(&spec);

    MTLDepthStencilDescriptor* desc = [[MTLDepthStencilDescriptor alloc] init];
    if (plan.depth_enabled) {
        desc.depthCompareFunction = static_cast<MTLCompareFunction>(plan.depth_compare_function);
        desc.depthWriteEnabled = plan.depth_write_enabled;
    }
    if (plan.stencil_enabled) {
        desc.frontFaceStencil = stencil_plan_to_mtl(plan.front);
        desc.backFaceStencil = stencil_plan_to_mtl(plan.back);
    }

    char labelBuf[128] = {};
    skia_rs_graphite_mtl_depth_stencil_label(
            label, spec.depth_compare_op, spec.depth_write_enabled, labelBuf, sizeof(labelBuf));
    desc.label = [NSString stringWithUTF8String:labelBuf];

    sk_cfp<id<MTLDepthStencilState>> dss([this->device() newDepthStencilStateWithDescriptor:desc]);
    return dss;
}

sk_sp<GraphicsPipeline> MtlSharedContext::createGraphicsPipeline(
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    return MtlGraphicsPipeline::Make(this,
                                     runtimeDict,
                                     pipelineKey,
                                     pipelineDesc,
                                     renderPassDesc,
                                     pipelineCreationFlags,
                                     compilationID);
}

// ============================================================================
// 11. MtlResourceProvider & MtlThreadSafeResourceProvider (`MtlResourceProvider.mm`)
// ============================================================================

MtlResourceProvider::MtlResourceProvider(SharedContext* sharedContext,
                                         SingleOwner* singleOwner,
                                         uint32_t recorderID,
                                         size_t resourceBudget)
        : ResourceProvider(sharedContext, singleOwner, recorderID, resourceBudget) {}

const MtlSharedContext* MtlResourceProvider::mtlSharedContext() {
    return static_cast<const MtlSharedContext*>(fSharedContext);
}

sk_sp<MtlGraphicsPipeline> MtlResourceProvider::findOrCreateLoadMSAAPipeline(
        const RenderPassDesc& renderPassDesc) {
    uint32_t renderPassKey =
            this->mtlSharedContext()->mtlCaps().getRenderPassDescKey(renderPassDesc);
    sk_sp<MtlGraphicsPipeline> pipeline = fLoadMSAAPipelines[renderPassKey];
    if (!pipeline) {
        pipeline = MtlGraphicsPipeline::MakeLoadMSAAPipeline(this->mtlSharedContext(),
                                                             renderPassDesc);
        if (pipeline) {
            fLoadMSAAPipelines.set(renderPassKey, pipeline);
        }
    }
    return pipeline;
}

sk_sp<ComputePipeline> MtlResourceProvider::createComputePipeline(
        const ComputePipelineDesc& pipelineDesc) {
    return MtlComputePipeline::Make(this->mtlSharedContext(), pipelineDesc);
}

sk_sp<Texture> MtlResourceProvider::createTexture(SkISize dimensions,
                                                  const TextureInfo& info,
                                                  std::string_view label) {
    return MtlTexture::Make(this->mtlSharedContext(), dimensions, info, label);
}

sk_sp<Texture> MtlResourceProvider::onCreateWrappedTexture(const BackendTexture& texture,
                                                           std::string_view label) {
    CFTypeRef mtlHandleTexture = BackendTextures::GetMtlTexture(texture);
    if (!mtlHandleTexture) {
        return nullptr;
    }
    sk_cfp<id<MTLTexture>> mtlTexture = sk_ret_cfp((id<MTLTexture>)mtlHandleTexture);
    return MtlTexture::MakeWrapped(this->mtlSharedContext(),
                                   texture.dimensions(),
                                   texture.info(),
                                   std::move(mtlTexture),
                                   label);
}

sk_sp<Buffer> MtlResourceProvider::createBuffer(size_t size,
                                                BufferType type,
                                                AccessPattern accessPattern,
                                                std::string_view label) {
    return MtlBuffer::Make(this->mtlSharedContext(), size, type, accessPattern, label);
}

sk_sp<Sampler> MtlResourceProvider::createSampler(const SamplerDesc& samplerDesc) {
    return MtlSampler::Make(this->mtlSharedContext(),
                            samplerDesc.samplingOptions(),
                            samplerDesc.tileModeX(),
                            samplerDesc.tileModeY());
}

BackendTexture MtlResourceProvider::onCreateBackendTexture(SkISize dimensions,
                                                           const TextureInfo& info) {
    sk_cfp<id<MTLTexture>> texture =
            MtlTexture::MakeMtlTexture(this->mtlSharedContext(), dimensions, info);
    if (!texture) {
        return {};
    }
    return BackendTextures::MakeMetal(dimensions, (CFTypeRef)texture.release());
}

void MtlResourceProvider::onDeleteBackendTexture(const BackendTexture& texture) {
    SkASSERT(texture.backend() == BackendApi::kMetal);
    CFTypeRef texHandle = BackendTextures::GetMtlTexture(texture);
    SkCFSafeRelease(texHandle);
}

MtlThreadSafeResourceProvider::MtlThreadSafeResourceProvider(
        std::unique_ptr<ResourceProvider> resourceProvider)
        : ThreadSafeResourceProvider(std::move(resourceProvider)) {}

// ============================================================================
// 12. MtlGraphicsPipeline (`MtlGraphicsPipeline.mm`)
// ============================================================================

sk_sp<MtlGraphicsPipeline> MtlGraphicsPipeline::Make(
        const MtlSharedContext* sharedContext,
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    SkSL::NativeShader vsMSL, fsMSL;
    SkSL::Program::Interface vsInterface, fsInterface;

    SkSL::ProgramSettings settings;
    settings.fSharpenTextures = true;
    settings.fForceNoRTFlip = true;

    SkSL::Compiler skslCompiler;
    ShaderErrorHandler* errorHandler = sharedContext->caps()->shaderErrorHandler();

    const RenderStep* step = sharedContext->rendererProvider()->lookup(pipelineDesc.renderStepID());
    UniquePaintParamsID paintID = pipelineDesc.paintParamsID();

    std::unique_ptr<ShaderInfo> shaderInfo =
            ShaderInfo::Make(sharedContext->caps(),
                             sharedContext->shaderCodeDictionary(),
                             runtimeDict,
                             renderPassDesc,
                             step,
                             paintID);

    const std::string& fsSkSL = shaderInfo->fragmentSkSL();
    const BlendInfo& blendInfo = shaderInfo->blendInfo();
    if (!SkSLToMSL(sharedContext->caps()->shaderCaps(),
                   fsSkSL,
                   SkSL::ProgramKind::kGraphiteFragment,
                   settings,
                   &fsMSL,
                   &fsInterface,
                   errorHandler)) {
        return nullptr;
    }

    const std::string& vsSkSL = shaderInfo->vertexSkSL();
    if (!SkSLToMSL(sharedContext->caps()->shaderCaps(),
                   vsSkSL,
                   SkSL::ProgramKind::kGraphiteVertex,
                   settings,
                   &vsMSL,
                   &vsInterface,
                   errorHandler)) {
        return nullptr;
    }

    auto vsLibrary = MtlCompileShaderLibrary(
            sharedContext, shaderInfo->vsLabel(), vsMSL.fText, errorHandler);
    auto fsLibrary = MtlCompileShaderLibrary(
            sharedContext, shaderInfo->fsLabel(), fsMSL.fText, errorHandler);

    sk_cfp<id<MTLDepthStencilState>> dss =
            sharedContext->getCompatibleDepthStencilState(shaderInfo->depthStencilSettings());

    PipelineInfo pipelineInfo{*shaderInfo,
                              pipelineCreationFlags,
                              pipelineKey.hash(),
                              compilationID};
#if defined(GPU_TEST_UTILS)
    pipelineInfo.fNativeVertexShader = std::move(vsMSL.fText);
    pipelineInfo.fNativeFragmentShader = std::move(fsMSL.fText);
#endif

    return Make(sharedContext,
                shaderInfo->pipelineLabel(),
                pipelineInfo,
                {vsLibrary.get(), skia_rs_graphite_mtl_vertex_entry_point()},
                step->appendsVertices() ? MTLVertexStepFunctionPerVertex
                                        : MTLVertexStepFunctionPerInstance,
                step->staticAttributes(),
                shaderInfo->appendAttributes(),
                {fsLibrary.get(), skia_rs_graphite_mtl_fragment_entry_point()},
                std::move(dss),
                shaderInfo->depthStencilSettings().second.fReferenceValue,
                blendInfo,
                renderPassDesc);
}

sk_sp<MtlGraphicsPipeline> MtlGraphicsPipeline::MakeLoadMSAAPipeline(
        const MtlSharedContext* sharedContext,
        const RenderPassDesc& renderPassDesc) {
    const char* loadMsaaShaderText = skia_rs_graphite_mtl_load_msaa_shader_source();
    auto mtlLibrary = MtlCompileShaderLibrary(sharedContext,
                                              "LoadMSAAFromResolve",
                                              loadMsaaShaderText,
                                              sharedContext->caps()->shaderErrorHandler());
    BlendInfo noBlend{};

    static constexpr DepthStencilSettings kIgnoreDSS;
    sk_cfp<id<MTLDepthStencilState>> ignoreDS =
            sharedContext->getCompatibleDepthStencilState(kIgnoreDSS);

    std::string pipelineLabel = "LoadMSAAFromResolve + ";
    pipelineLabel += renderPassDesc.toString().c_str();

    PipelineInfo pipelineInfo;
    pipelineInfo.fNumFragTexturesAndSamplers = 1;
    return Make(sharedContext,
                pipelineLabel,
                pipelineInfo,
                {mtlLibrary.get(), skia_rs_graphite_mtl_vertex_entry_point()},
                /*appendStepFunc=*/{},
                /*staticAttrs=*/{},
                /*appendAttrs=*/{},
                {mtlLibrary.get(), skia_rs_graphite_mtl_fragment_entry_point()},
                std::move(ignoreDS),
                /*stencilRefValue=*/0,
                noBlend,
                renderPassDesc);
}

sk_sp<MtlGraphicsPipeline> MtlGraphicsPipeline::Make(const MtlSharedContext* sharedContext,
                                                     const std::string& label,
                                                     const PipelineInfo& pipelineInfo,
                                                     MSLFunction vertexMain,
                                                     MTLVertexStepFunction appendStepFunc,
                                                     SkSpan<const Attribute> staticAttrs,
                                                     SkSpan<const Attribute> appendAttrs,
                                                     MSLFunction fragmentMain,
                                                     sk_cfp<id<MTLDepthStencilState>> dss,
                                                     uint32_t stencilRefValue,
                                                     const BlendInfo& blendInfo,
                                                     const RenderPassDesc& renderPassDesc) {
    id<MTLLibrary> vsLibrary = std::get<0>(vertexMain);
    id<MTLLibrary> fsLibrary = std::get<0>(fragmentMain);
    if (!vsLibrary || !fsLibrary) {
        return nullptr;
    }

    sk_cfp<MTLRenderPipelineDescriptor*> psoDescriptor([[MTLRenderPipelineDescriptor alloc] init]);

    NSString* labelName = [NSString stringWithUTF8String:label.c_str()];
    NSString* vsFuncName = [NSString stringWithUTF8String:std::get<1>(vertexMain).c_str()];
    NSString* fsFuncName = [NSString stringWithUTF8String:std::get<1>(fragmentMain).c_str()];

    (*psoDescriptor).label = labelName;
    (*psoDescriptor).vertexFunction = [vsLibrary newFunctionWithName:vsFuncName];
    (*psoDescriptor).fragmentFunction = [fsLibrary newFunctionWithName:fsFuncName];
    (*psoDescriptor).vertexDescriptor =
            create_vertex_descriptor(appendStepFunc, staticAttrs, appendAttrs);

    GraphiteMtlGraphicsAttachmentPlan attPlan = skia_rs_graphite_mtl_plan_graphics_attachments(
            static_cast<uint8_t>(renderPassDesc.fColorAttachment.fFormat),
            static_cast<uint8_t>(renderPassDesc.fDepthStencilAttachment.fFormat),
            static_cast<uint8_t>(renderPassDesc.fColorAttachment.fSampleCount),
            static_cast<uint8_t>(blendInfo.fEquation),
            static_cast<uint8_t>(blendInfo.fSrcBlend),
            static_cast<uint8_t>(blendInfo.fDstBlend),
            blendInfo.fWritesColor);

    auto mtlColorAttachment = [[MTLRenderPipelineColorAttachmentDescriptor alloc] init];
    mtlColorAttachment.pixelFormat = static_cast<MTLPixelFormat>(attPlan.color_pixel_format);
    mtlColorAttachment.blendingEnabled = attPlan.blending_enabled;
    if (attPlan.blending_enabled) {
        mtlColorAttachment.sourceRGBBlendFactor =
                static_cast<MTLBlendFactor>(attPlan.source_rgb_blend_factor);
        mtlColorAttachment.destinationRGBBlendFactor =
                static_cast<MTLBlendFactor>(attPlan.destination_rgb_blend_factor);
        mtlColorAttachment.rgbBlendOperation =
                static_cast<MTLBlendOperation>(attPlan.rgb_blend_operation);
        mtlColorAttachment.sourceAlphaBlendFactor =
                static_cast<MTLBlendFactor>(attPlan.source_alpha_blend_factor);
        mtlColorAttachment.destinationAlphaBlendFactor =
                static_cast<MTLBlendFactor>(attPlan.destination_alpha_blend_factor);
        mtlColorAttachment.alphaBlendOperation =
                static_cast<MTLBlendOperation>(attPlan.alpha_blend_operation);
    }
    mtlColorAttachment.writeMask = static_cast<MTLColorWriteMask>(attPlan.write_mask);
    (*psoDescriptor).colorAttachments[0] = mtlColorAttachment;

    (*psoDescriptor).rasterSampleCount = attPlan.raster_sample_count;
    (*psoDescriptor).stencilAttachmentPixelFormat =
            static_cast<MTLPixelFormat>(attPlan.stencil_attachment_pixel_format);
    (*psoDescriptor).depthAttachmentPixelFormat =
            static_cast<MTLPixelFormat>(attPlan.depth_attachment_pixel_format);

    NSError* error = nil;
    sk_cfp<id<MTLRenderPipelineState>> pso(
            [sharedContext->device() newRenderPipelineStateWithDescriptor:psoDescriptor.get()
                                                                    error:&error]);
    if (!pso) {
        SKIA_LOG_E("Render pipeline creation failure:\n%s", error.debugDescription.UTF8String);
        return nullptr;
    }

    return sk_sp<MtlGraphicsPipeline>(new MtlGraphicsPipeline(sharedContext,
                                                              pipelineInfo,
                                                              label,
                                                              std::move(pso),
                                                              std::move(dss),
                                                              stencilRefValue));
}

MtlGraphicsPipeline::MtlGraphicsPipeline(const skgpu::graphite::SharedContext* sharedContext,
                                         const PipelineInfo& pipelineInfo,
                                         std::string_view pipelineLabel,
                                         sk_cfp<id<MTLRenderPipelineState>> pso,
                                         sk_cfp<id<MTLDepthStencilState>> dss,
                                         uint32_t refValue)
        : GraphicsPipeline(sharedContext, pipelineInfo, pipelineLabel)
        , fPipelineState(std::move(pso))
        , fDepthStencilState(std::move(dss))
        , fStencilReferenceValue(refValue) {
    this->synchronizeBackendLabel();
}

void MtlGraphicsPipeline::freeGpuData() { fPipelineState.reset(); }

// ============================================================================
// 13. MtlComputePipeline (`MtlComputePipeline.mm`)
// ============================================================================

sk_sp<MtlComputePipeline> MtlComputePipeline::Make(const MtlSharedContext* sharedContext,
                                                   const ComputePipelineDesc& pipelineDesc) {
    sk_cfp<id<MTLLibrary>> library;
    std::string entryPointName;
    ShaderErrorHandler* errorHandler = sharedContext->caps()->shaderErrorHandler();
    if (pipelineDesc.computeStep()->supportsNativeShader()) {
        auto nativeShader = pipelineDesc.computeStep()->nativeShaderSource(
                ComputeStep::NativeShaderFormat::kMSL);
        library = MtlCompileShaderLibrary(sharedContext,
                                          pipelineDesc.computeStep()->name(),
                                          nativeShader.fSource,
                                          errorHandler);
        if (library == nil) {
            return nullptr;
        }
        entryPointName = std::move(nativeShader.fEntryPoint);
    } else {
        SkSL::NativeShader msl;
        SkSL::Program::Interface interface;
        SkSL::ProgramSettings settings;

        SkSL::Compiler skslCompiler;
        std::string sksl = BuildComputeSkSL(sharedContext->caps(),
                                            pipelineDesc.computeStep(),
                                            BackendApi::kMetal);
        if (!SkSLToMSL(sharedContext->caps()->shaderCaps(),
                       sksl,
                       SkSL::ProgramKind::kCompute,
                       settings,
                       &msl,
                       &interface,
                       errorHandler)) {
            return nullptr;
        }
        library = MtlCompileShaderLibrary(
                sharedContext, pipelineDesc.computeStep()->name(), msl.fText, errorHandler);
        if (library == nil) {
            return nullptr;
        }
        entryPointName = skia_rs_graphite_mtl_compute_entry_point();
    }

    sk_cfp<MTLComputePipelineDescriptor*> psoDescriptor([MTLComputePipelineDescriptor new]);
    (*psoDescriptor).label = @(pipelineDesc.computeStep()->name());

    NSString* entryPoint = [NSString stringWithUTF8String:entryPointName.c_str()];
    (*psoDescriptor).computeFunction = [library.get() newFunctionWithName:entryPoint];

    NSError* error = nil;
    sk_cfp<id<MTLComputePipelineState>> pso([sharedContext->device()
            newComputePipelineStateWithDescriptor:psoDescriptor.get()
                                          options:MTLPipelineOptionNone
                                       reflection:nil
                                            error:&error]);
    if (!pso) {
        SKIA_LOG_E("Compute pipeline creation failure:\n%s", error.debugDescription.UTF8String);
        return nullptr;
    }

    return sk_sp<MtlComputePipeline>(new MtlComputePipeline(sharedContext, std::move(pso)));
}

void MtlComputePipeline::freeGpuData() { fPipelineState.reset(); }

// ============================================================================
// 14. MtlQueueManager (`MtlQueueManager.mm`)
// ============================================================================

MtlQueueManager::MtlQueueManager(sk_cfp<id<MTLCommandQueue>> queue,
                                 const SharedContext* sharedContext)
        : QueueManager(sharedContext), fQueue(std::move(queue)) {}

const MtlSharedContext* MtlQueueManager::mtlSharedContext() const {
    return static_cast<const MtlSharedContext*>(fSharedContext);
}

std::unique_ptr<CommandBuffer> MtlQueueManager::getNewCommandBuffer(
        ResourceProvider* resourceProvider, Protected) {
    MtlResourceProvider* mtlResourceProvider = static_cast<MtlResourceProvider*>(resourceProvider);
    return MtlCommandBuffer::Make(fQueue.get(), this->mtlSharedContext(), mtlResourceProvider);
}

class MtlWorkSubmission final : public GpuWorkSubmission {
public:
    MtlWorkSubmission(std::unique_ptr<CommandBuffer> cmdBuffer, QueueManager* queueManager)
            : GpuWorkSubmission(std::move(cmdBuffer), queueManager) {}
    ~MtlWorkSubmission() override {}

private:
    bool onIsFinished(const SharedContext*) override {
        return static_cast<MtlCommandBuffer*>(this->commandBuffer())->isFinished();
    }
    void onWaitUntilFinished(const SharedContext*) override {
        static_cast<MtlCommandBuffer*>(this->commandBuffer())->waitUntilFinished();
    }
};

QueueManager::OutstandingSubmission MtlQueueManager::onSubmitToGpu(const SubmitInfo&) {
    SkASSERT(fCurrentCommandBuffer);
    MtlCommandBuffer* mtlCmdBuffer = static_cast<MtlCommandBuffer*>(fCurrentCommandBuffer.get());
    if (!mtlCmdBuffer->commit()) {
        return nullptr;
    }

    std::unique_ptr<GpuWorkSubmission> submission(
            new MtlWorkSubmission(std::move(fCurrentCommandBuffer), this));
    return submission;
}

#if defined(GPU_TEST_UTILS)
void MtlQueueManager::startCapture() {
    MTLCaptureManager* captureManager = [MTLCaptureManager sharedCaptureManager];
    if (captureManager.isCapturing) {
        return;
    }
    MTLCaptureDescriptor* captureDescriptor = [[MTLCaptureDescriptor alloc] init];
    captureDescriptor.captureObject = fQueue.get();

    NSError* error = nil;
    if (![captureManager startCaptureWithDescriptor:captureDescriptor error:&error]) {
        NSLog(@"Failed to start capture, error %@", error);
    }
}

void MtlQueueManager::stopCapture() {
    MTLCaptureManager* captureManager = [MTLCaptureManager sharedCaptureManager];
    if (captureManager.isCapturing) {
        [captureManager stopCapture];
    }
}
#endif

// ============================================================================
// 15. MtlCommandBuffer (`MtlCommandBuffer.mm`)
// ============================================================================

std::unique_ptr<MtlCommandBuffer> MtlCommandBuffer::Make(id<MTLCommandQueue> queue,
                                                         const MtlSharedContext* sharedContext,
                                                         MtlResourceProvider* resourceProvider) {
    auto commandBuffer = std::unique_ptr<MtlCommandBuffer>(
            new MtlCommandBuffer(queue, sharedContext, resourceProvider));
    if (!commandBuffer) {
        return nullptr;
    }
    if (!commandBuffer->createNewMTLCommandBuffer()) {
        return nullptr;
    }
    return commandBuffer;
}

MtlCommandBuffer::MtlCommandBuffer(id<MTLCommandQueue> queue,
                                   const MtlSharedContext* sharedContext,
                                   MtlResourceProvider* resourceProvider)
        : CommandBuffer(Protected::kNo)
        , fQueue(queue)
        , fSharedContext(sharedContext)
        , fResourceProvider(resourceProvider) {}

MtlCommandBuffer::~MtlCommandBuffer() {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);
    SkASSERT(!fActiveBlitCommandEncoder);
}

bool MtlCommandBuffer::setNewCommandBufferResources() {
    return this->createNewMTLCommandBuffer();
}

bool MtlCommandBuffer::createNewMTLCommandBuffer() {
    SkASSERT(fCommandBuffer == nil);

    @autoreleasepool {
        sk_cfp<MTLCommandBufferDescriptor*> desc([[MTLCommandBufferDescriptor alloc] init]);
        (*desc).retainedReferences = NO;
#ifdef SK_ENABLE_MTL_DEBUG_INFO
        (*desc).errorOptions = MTLCommandBufferErrorOptionEncoderExecutionStatus;
#endif
        fCommandBuffer.reset([[fQueue commandBufferWithDescriptor:desc.get()] retain]);
    }
    return fCommandBuffer != nil;
}

bool MtlCommandBuffer::commit() {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);
    this->endBlitCommandEncoder();
    [(*fCommandBuffer) commit];

    const bool ok =
            skia_rs_graphite_mtl_cmdbuf_commit_ok(static_cast<uint32_t>((*fCommandBuffer).status));
    if (!ok) {
        NSString* description = (*fCommandBuffer).error.localizedDescription;
        const char* errorString = [description UTF8String];
        SKIA_LOG_E("Failure submitting command buffer: %s", errorString);
    }

    return ok;
}

void MtlCommandBuffer::onResetCommandBuffer() {
    fCommandBuffer.reset();
    fActiveRenderCommandEncoder.reset();
    fActiveComputeCommandEncoder.reset();
    fActiveBlitCommandEncoder.reset();
    fActiveGraphicsPipeline = nullptr;
    fBoundUniformBuffers = {};
    fBoundUniformBuffersDirty = false;
    fBoundStorageFallbackTexture = nullptr;
    fCurrentIndexBuffer = nil;
    fCurrentIndexBufferOffset = 0;
    fCurrentIndirectBuffer = nil;
    fCurrentIndirectBufferOffset = 0;
}

void MtlCommandBuffer::addWaitSemaphores(size_t numWaitSemaphores,
                                         const BackendSemaphore* waitSemaphores) {
    if (!waitSemaphores) {
        SkASSERT(numWaitSemaphores == 0);
        return;
    }

    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);
    this->endBlitCommandEncoder();
    for (size_t i = 0; i < numWaitSemaphores; ++i) {
        auto semaphore = waitSemaphores[i];
        if (semaphore.isValid() && semaphore.backend() == BackendApi::kMetal) {
            id<MTLEvent> mtlEvent =
                    (__bridge id<MTLEvent>)BackendSemaphores::GetMtlEvent(semaphore);
            [(*fCommandBuffer) encodeWaitForEvent:mtlEvent
                                            value:BackendSemaphores::GetMtlValue(semaphore)];
        }
    }
}

void MtlCommandBuffer::addSignalSemaphores(size_t numSignalSemaphores,
                                           const BackendSemaphore* signalSemaphores) {
    if (!signalSemaphores) {
        SkASSERT(numSignalSemaphores == 0);
        return;
    }

    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);
    this->endBlitCommandEncoder();

    for (size_t i = 0; i < numSignalSemaphores; ++i) {
        auto semaphore = signalSemaphores[i];
        if (semaphore.isValid() && semaphore.backend() == BackendApi::kMetal) {
            id<MTLEvent> mtlEvent =
                    (__bridge id<MTLEvent>)BackendSemaphores::GetMtlEvent(semaphore);
            [(*fCommandBuffer) encodeSignalEvent:mtlEvent
                                           value:BackendSemaphores::GetMtlValue(semaphore)];
        }
    }
}

bool MtlCommandBuffer::onAddRenderPass(const RenderPassDesc& renderPassDesc,
                                       const Texture* colorTexture,
                                       const Texture* resolveTexture,
                                       const Texture* depthStencilTexture,
                                       SkIPoint resolveOffset,
                                       SkIRect viewport,
                                       const DrawPassList& drawPasses) {
    SkASSERT(resolveOffset.isZero());
    (void)resolveOffset;
    if (!this->beginRenderPass(renderPassDesc, colorTexture, resolveTexture, depthStencilTexture)) {
        return false;
    }

    this->setViewport(viewport.x(), viewport.y(), viewport.width(), viewport.height(), 0, 1);
    this->updateIntrinsicUniforms(viewport);

    for (const auto& drawPass : drawPasses) {
        if (!this->addDrawPass(drawPass.get())) SK_UNLIKELY {
            this->endRenderPass();
            return false;
        }
    }

    this->endRenderPass();
    return true;
}

bool MtlCommandBuffer::onAddComputePass(DispatchGroupSpan groups) {
    this->beginComputePass();
    for (const auto& group : groups) {
        group->addResourceRefs(this);
        for (const auto& dispatch : group->dispatches()) {
            this->bindComputePipeline(group->getPipeline(dispatch.fPipelineIndex));
            for (const ResourceBinding& binding : dispatch.fBindings) {
                if (const BindBufferInfo* buffer =
                            std::get_if<BindBufferInfo>(&binding.fResource)) {
                    this->bindBuffer(buffer->fBuffer, buffer->fOffset, binding.fIndex);
                } else if (const TextureIndex* texIdx =
                                   std::get_if<TextureIndex>(&binding.fResource)) {
                    SkASSERT(texIdx);
                    this->bindTexture(group->getTexture(texIdx->fValue), binding.fIndex);
                } else {
                    const SamplerIndex* samplerIdx = std::get_if<SamplerIndex>(&binding.fResource);
                    SkASSERT(samplerIdx);
                    this->bindSampler(group->getSampler(samplerIdx->fValue), binding.fIndex);
                }
            }
            SkASSERT(fActiveComputeCommandEncoder);
            for (const ComputeStep::WorkgroupBufferDesc& wgBuf : dispatch.fWorkgroupBuffers) {
                fActiveComputeCommandEncoder->setThreadgroupMemoryLength(
                        skia_rs_graphite_mtl_align_threadgroup_memory(wgBuf.size), wgBuf.index);
            }
            if (const WorkgroupSize* globalSize =
                        std::get_if<WorkgroupSize>(&dispatch.fGlobalSizeOrIndirect)) {
                this->dispatchThreadgroups(*globalSize, dispatch.fLocalSize);
            } else {
                SkASSERT(std::holds_alternative<BindBufferInfo>(dispatch.fGlobalSizeOrIndirect));
                const BindBufferInfo& indirect =
                        *std::get_if<BindBufferInfo>(&dispatch.fGlobalSizeOrIndirect);
                this->dispatchThreadgroupsIndirect(
                        dispatch.fLocalSize, indirect.fBuffer, indirect.fOffset);
            }
        }
    }
    this->endComputePass();
    return true;
}

bool MtlCommandBuffer::beginRenderPass(const RenderPassDesc& renderPassDesc,
                                       const Texture* colorTexture,
                                       const Texture* resolveTexture,
                                       const Texture* depthStencilTexture) {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);
    this->endBlitCommandEncoder();

    const auto& colorInfo = renderPassDesc.fColorAttachment;
    const auto& resolveInfo = renderPassDesc.fColorResolveAttachment;
    const auto& depthStencilInfo = renderPassDesc.fDepthStencilAttachment;
    SkASSERT(colorTexture ? colorInfo.isCompatible(colorTexture->textureInfo())
                          : colorInfo.fFormat == TextureFormat::kUnsupported);
    SkASSERT(resolveTexture ? resolveInfo.isCompatible(resolveTexture->textureInfo())
                            : resolveInfo.fFormat == TextureFormat::kUnsupported);
    SkASSERT(depthStencilTexture ? depthStencilInfo.isCompatible(depthStencilTexture->textureInfo())
                                 : depthStencilInfo.fFormat == TextureFormat::kUnsupported);

    GraphiteMtlRenderPassPlan rpPlan = skia_rs_graphite_mtl_plan_render_pass(
            colorTexture != nullptr,
            static_cast<uint8_t>(colorInfo.fLoadOp),
            static_cast<uint8_t>(colorInfo.fStoreOp),
            resolveTexture != nullptr,
            static_cast<uint8_t>(resolveInfo.fLoadOp),
            depthStencilTexture != nullptr,
            static_cast<uint8_t>(depthStencilInfo.fFormat),
            static_cast<uint8_t>(depthStencilInfo.fLoadOp),
            static_cast<uint8_t>(depthStencilInfo.fStoreOp));

    sk_cfp<MTLRenderPassDescriptor*> descriptor([[MTLRenderPassDescriptor alloc] init]);

    if (rpPlan.has_color) {
        auto colorAttachment = (*descriptor).colorAttachments[0];
        colorAttachment.texture = ((const MtlTexture*)colorTexture)->mtlTexture();
        const std::array<float, 4>& clearColor = renderPassDesc.fClearColor;
        colorAttachment.clearColor =
                MTLClearColorMake(clearColor[0], clearColor[1], clearColor[2], clearColor[3]);
        colorAttachment.loadAction = static_cast<MTLLoadAction>(rpPlan.color_load_action);
        colorAttachment.storeAction = static_cast<MTLStoreAction>(rpPlan.color_store_action);

        if (rpPlan.has_resolve) {
            SkASSERT(resolveInfo.fStoreOp == StoreOp::kStore);
            SkASSERT(colorInfo.fStoreOp == StoreOp::kDiscard);
            colorAttachment.resolveTexture = ((const MtlTexture*)resolveTexture)->mtlTexture();
        }
    }

    if (depthStencilTexture) {
        id<MTLTexture> mtlTexture = ((const MtlTexture*)depthStencilTexture)->mtlTexture();
        if (rpPlan.has_depth) {
            auto depthAttachment = (*descriptor).depthAttachment;
            depthAttachment.texture = mtlTexture;
            depthAttachment.clearDepth = renderPassDesc.fClearDepth;
            depthAttachment.loadAction = static_cast<MTLLoadAction>(rpPlan.depth_load_action);
            depthAttachment.storeAction = static_cast<MTLStoreAction>(rpPlan.depth_store_action);
        }
        if (rpPlan.has_stencil) {
            auto stencilAttachment = (*descriptor).stencilAttachment;
            stencilAttachment.texture = mtlTexture;
            stencilAttachment.clearStencil = renderPassDesc.fClearStencil;
            stencilAttachment.loadAction = static_cast<MTLLoadAction>(rpPlan.stencil_load_action);
            stencilAttachment.storeAction = static_cast<MTLStoreAction>(rpPlan.stencil_store_action);
        }
    }

    fActiveRenderCommandEncoder =
            MtlRenderCommandEncoder::Make(fSharedContext, fCommandBuffer.get(), descriptor.get());
    this->trackResource(fActiveRenderCommandEncoder);

    if (rpPlan.load_msaa_from_resolve) {
        SkASSERT(colorInfo.fLoadOp == LoadOp::kDiscard);
        auto loadPipeline = fResourceProvider->findOrCreateLoadMSAAPipeline(renderPassDesc);
        if (!loadPipeline) {
            SKIA_LOG_E("Unable to create pipeline to load resolve texture into MSAA attachment");
            return false;
        }
        this->bindGraphicsPipeline(loadPipeline.get());
        fActiveRenderCommandEncoder->setFragmentTexture(
                ((const MtlTexture*)resolveTexture)->mtlTexture(), 0);
        this->draw(PrimitiveType::kTriangleStrip, 0, 4);
    }

    return true;
}

void MtlCommandBuffer::endRenderPass() {
    SkASSERT(fActiveRenderCommandEncoder);
    fActiveRenderCommandEncoder->endEncoding();
    fActiveRenderCommandEncoder.reset();
    fActiveGraphicsPipeline = nullptr;
    fBoundUniformBuffers = {};
    fBoundUniformBuffersDirty = false;
    fBoundStorageFallbackTexture = nullptr;
    fDrawIsOffscreen = false;
}

bool MtlCommandBuffer::addDrawPass(DrawPass* drawPass) {
    const SkIRect replayedBounds =
            drawPass->bounds().makeOffset(fReplayTranslation.x(), fReplayTranslation.y());
    if (!SkIRect::Intersects(replayedBounds, fRenderTargetBounds)) {
        return true;
    }

    if (!drawPass->addResourceRefs(fResourceProvider, this)) SK_UNLIKELY {
        return false;
    }

    if (fSharedContext->caps()->storageBufferSupport()) {
        this->bindUniformBuffer(drawPass->storageBufferInfo(), UniformSlot::kStorage);
    } else {
        const TextureProxy* proxy = drawPass->storageFallbackTexture();
        fBoundStorageFallbackTexture = proxy ? proxy->texture() : nullptr;
        fBoundUniformBuffersDirty = true;
    }

    for (auto [type, cmdPtr] : drawPass->commands()) {
        if (fDrawIsOffscreen) {
            switch (type) {
                case DrawPassCommands::Type::kDraw:
                case DrawPassCommands::Type::kDrawIndexed:
                case DrawPassCommands::Type::kDrawInstanced:
                case DrawPassCommands::Type::kDrawIndexedInstanced:
                    continue;
                default:
                    break;
            }
        }

        switch (type) {
            case DrawPassCommands::Type::kBindGraphicsPipeline: {
                auto bgp = static_cast<DrawPassCommands::BindGraphicsPipeline*>(cmdPtr);
                this->bindGraphicsPipeline(drawPass->getPipeline(bgp->fPipelineIndex));
                break;
            }
            case DrawPassCommands::Type::kSetBlendConstants: {
                auto sbc = static_cast<DrawPassCommands::SetBlendConstants*>(cmdPtr);
                this->setBlendConstants(sbc->fBlendConstants);
                break;
            }
            case DrawPassCommands::Type::kBindUniformBuffer: {
                auto bub = static_cast<DrawPassCommands::BindUniformBuffer*>(cmdPtr);
                this->bindUniformBuffer(bub->fInfo, bub->fSlot);
                break;
            }
            case DrawPassCommands::Type::kBindStaticDataBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindStaticDataBuffer*>(cmdPtr);
                this->bindInputBuffer(bdb->fStaticData.fBuffer,
                                      bdb->fStaticData.fOffset,
                                      MtlGraphicsPipeline::kStaticDataBufferIndex);
                break;
            }
            case DrawPassCommands::Type::kBindAppendDataBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindAppendDataBuffer*>(cmdPtr);
                this->bindInputBuffer(bdb->fAppendData.fBuffer,
                                      bdb->fAppendData.fOffset,
                                      MtlGraphicsPipeline::kAppendDataBufferIndex);
                break;
            }
            case DrawPassCommands::Type::kBindIndexBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindIndexBuffer*>(cmdPtr);
                this->bindIndexBuffer(bdb->fIndices.fBuffer, bdb->fIndices.fOffset);
                break;
            }
            case DrawPassCommands::Type::kBindIndirectBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindIndirectBuffer*>(cmdPtr);
                this->bindIndirectBuffer(bdb->fIndirect.fBuffer, bdb->fIndirect.fOffset);
                break;
            }
            case DrawPassCommands::Type::kBindTexturesAndSamplers: {
                auto bts = static_cast<DrawPassCommands::BindTexturesAndSamplers*>(cmdPtr);
                for (int j = 0; j < bts->fNumTexSamplers; ++j) {
                    SkASSERT(!bts->fSamplers[j].isImmutable());
                    this->bindTextureAndSampler(
                            bts->fTextures[j]->texture(),
                            fSharedContext->globalCache()->getDynamicSampler(bts->fSamplers[j]),
                            j);
                }
                break;
            }
            case DrawPassCommands::Type::kSetScissor: {
                auto ss = static_cast<DrawPassCommands::SetScissor*>(cmdPtr);
                this->setScissor(ss->fScissor);
                break;
            }
            case DrawPassCommands::Type::kDraw: {
                auto draw = static_cast<DrawPassCommands::Draw*>(cmdPtr);
                this->draw(draw->fType, draw->fBaseVertex, draw->fVertexCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexed: {
                auto draw = static_cast<DrawPassCommands::DrawIndexed*>(cmdPtr);
                this->drawIndexed(
                        draw->fType, draw->fBaseIndex, draw->fIndexCount, draw->fBaseVertex);
                break;
            }
            case DrawPassCommands::Type::kDrawInstanced: {
                auto draw = static_cast<DrawPassCommands::DrawInstanced*>(cmdPtr);
                this->drawInstanced(draw->fType,
                                    draw->fBaseVertex,
                                    draw->fVertexCount,
                                    draw->fBaseInstance,
                                    draw->fInstanceCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexedInstanced: {
                auto draw = static_cast<DrawPassCommands::DrawIndexedInstanced*>(cmdPtr);
                this->drawIndexedInstanced(draw->fType,
                                           draw->fBaseIndex,
                                           draw->fIndexCount,
                                           draw->fBaseVertex,
                                           draw->fBaseInstance,
                                           draw->fInstanceCount);
                break;
            }
            case DrawPassCommands::Type::kDrawIndirect: {
                auto draw = static_cast<DrawPassCommands::DrawIndirect*>(cmdPtr);
                this->drawIndirect(draw->fType);
                break;
            }
            case DrawPassCommands::Type::kDrawIndexedIndirect: {
                auto draw = static_cast<DrawPassCommands::DrawIndexedIndirect*>(cmdPtr);
                this->drawIndexedIndirect(draw->fType);
                break;
            }
            case DrawPassCommands::Type::kAddBarrier: {
                SKIA_LOG_E("MtlCommandBuffer does not support the addition of barriers.");
                break;
            }
        }
    }

    return true;
}

MtlBlitCommandEncoder* MtlCommandBuffer::getBlitCommandEncoder() {
    if (fActiveBlitCommandEncoder) {
        return fActiveBlitCommandEncoder.get();
    }

    fActiveBlitCommandEncoder = MtlBlitCommandEncoder::Make(fSharedContext, fCommandBuffer.get());
    if (!fActiveBlitCommandEncoder) {
        return nullptr;
    }

    this->trackResource(fActiveBlitCommandEncoder);
    return fActiveBlitCommandEncoder.get();
}

void MtlCommandBuffer::endBlitCommandEncoder() {
    if (fActiveBlitCommandEncoder) {
        fActiveBlitCommandEncoder->endEncoding();
        fActiveBlitCommandEncoder.reset();
    }
}

void MtlCommandBuffer::bindGraphicsPipeline(const GraphicsPipeline* graphicsPipeline) {
    SkASSERT(fActiveRenderCommandEncoder);

    auto mtlPipeline = static_cast<const MtlGraphicsPipeline*>(graphicsPipeline);
    fActiveGraphicsPipeline = mtlPipeline;
    fBoundUniformBuffersDirty = true;
    fActiveRenderCommandEncoder->setRenderPipelineState(mtlPipeline->mtlPipelineState());
    fActiveRenderCommandEncoder->setDepthStencilState(mtlPipeline->mtlDepthStencilState());
    fActiveRenderCommandEncoder->setStencilReferenceValue(mtlPipeline->stencilReferenceValue());

    if (graphicsPipeline->dstReadStrategy() == DstReadStrategy::kTextureCopy) {
        SkASSERT(fDstCopy.first && fDstCopy.second);
        const int textureIndex = graphicsPipeline->numFragTexturesAndSamplers() - 1;
        this->bindTextureAndSampler(fDstCopy.first, fDstCopy.second, textureIndex);
    }
}

void MtlCommandBuffer::bindUniformBuffer(const BindBufferInfo& info, UniformSlot slot) {
    unsigned int bufferIndex =
            skia_rs_graphite_mtl_uniform_slot_index(static_cast<uint8_t>(slot));
    fBoundUniformBuffers[bufferIndex] = info;
    fBoundUniformBuffersDirty = true;
}

void MtlCommandBuffer::bindUniformBuffers() {
    if (!fBoundUniformBuffersDirty) {
        return;
    }
    fBoundUniformBuffersDirty = false;

    SkASSERT(fActiveRenderCommandEncoder);
    SkASSERT(fActiveGraphicsPipeline);

    const BindBufferInfo& combinedInfo =
            fBoundUniformBuffers[MtlGraphicsPipeline::kCombinedUniformIndex];
    const BindBufferInfo& storageInfo =
            fBoundUniformBuffers[MtlGraphicsPipeline::kStorageBufferIndex];

    GraphiteMtlUniformBindPlan plan = skia_rs_graphite_mtl_plan_uniform_binds(
            combinedInfo.fBuffer != nullptr,
            fActiveGraphicsPipeline->usesStorageBuffer(),
            fActiveGraphicsPipeline->vsUsesStorage(),
            fActiveGraphicsPipeline->fsUsesStorage(),
            storageInfo.fBuffer != nullptr,
            fBoundStorageFallbackTexture != nullptr);

    if (plan.bind_combined_buffer) {
        id<MTLBuffer> mtlBuffer =
                static_cast<const MtlBuffer*>(combinedInfo.fBuffer)->mtlBuffer();
        fActiveRenderCommandEncoder->setVertexBuffer(
                mtlBuffer, combinedInfo.fOffset, MtlGraphicsPipeline::kCombinedUniformIndex);
        fActiveRenderCommandEncoder->setFragmentBuffer(
                mtlBuffer, combinedInfo.fOffset, MtlGraphicsPipeline::kCombinedUniformIndex);
    }

    switch (plan.storage_action) {
        case 1: {  // BindBuffer
            id<MTLBuffer> mtlBuffer =
                    static_cast<const MtlBuffer*>(storageInfo.fBuffer)->mtlBuffer();
            if (plan.bind_storage_vertex) {
                fActiveRenderCommandEncoder->setVertexBuffer(
                        mtlBuffer, storageInfo.fOffset, MtlGraphicsPipeline::kStorageBufferIndex);
            }
            if (plan.bind_storage_fragment) {
                fActiveRenderCommandEncoder->setFragmentBuffer(
                        mtlBuffer, storageInfo.fOffset, MtlGraphicsPipeline::kStorageBufferIndex);
            }
            break;
        }
        case 2: {  // BindFallbackTexture
            id<MTLTexture> mtlTexture =
                    static_cast<const MtlTexture*>(fBoundStorageFallbackTexture)->mtlTexture();
            if (plan.bind_storage_vertex) {
                fActiveRenderCommandEncoder->setVertexTexture(
                        mtlTexture, MtlGraphicsPipeline::kStorageBufferIndex);
            }
            if (plan.bind_storage_fragment) {
                fActiveRenderCommandEncoder->setFragmentTexture(
                        mtlTexture, MtlGraphicsPipeline::kStorageBufferIndex);
            }
            break;
        }
        case 3: {  // ClearTexture
            if (plan.bind_storage_vertex) {
                fActiveRenderCommandEncoder->setVertexTexture(
                        nil, MtlGraphicsPipeline::kStorageBufferIndex);
            }
            if (plan.bind_storage_fragment) {
                fActiveRenderCommandEncoder->setFragmentTexture(
                        nil, MtlGraphicsPipeline::kStorageBufferIndex);
            }
            break;
        }
        default:
            break;
    }
}

void MtlCommandBuffer::bindInputBuffer(const Buffer* buffer, size_t offset, uint32_t bindingIndex) {
    SkASSERT(fActiveRenderCommandEncoder);
    if (buffer) {
        id<MTLBuffer> mtlBuffer = static_cast<const MtlBuffer*>(buffer)->mtlBuffer();
        SkASSERT((offset & 0b11) == 0);
        fActiveRenderCommandEncoder->setVertexBuffer(mtlBuffer, offset, bindingIndex);
    }
}

void MtlCommandBuffer::bindIndexBuffer(const Buffer* indexBuffer, size_t offset) {
    if (indexBuffer) {
        fCurrentIndexBuffer = static_cast<const MtlBuffer*>(indexBuffer)->mtlBuffer();
        fCurrentIndexBufferOffset = offset;
    } else {
        fCurrentIndexBuffer = nil;
        fCurrentIndexBufferOffset = 0;
    }
}

void MtlCommandBuffer::bindIndirectBuffer(const Buffer* indirectBuffer, size_t offset) {
    if (indirectBuffer) {
        fCurrentIndirectBuffer = static_cast<const MtlBuffer*>(indirectBuffer)->mtlBuffer();
        fCurrentIndirectBufferOffset = offset;
    } else {
        fCurrentIndirectBuffer = nil;
        fCurrentIndirectBufferOffset = 0;
    }
}

void MtlCommandBuffer::bindTextureAndSampler(const Texture* texture,
                                             const Sampler* sampler,
                                             unsigned int bindIndex) {
    SkASSERT(texture && sampler);
    SkASSERT(fActiveRenderCommandEncoder);

    id<MTLTexture> mtlTexture = ((const MtlTexture*)texture)->mtlTexture();
    id<MTLSamplerState> mtlSamplerState = ((const MtlSampler*)sampler)->mtlSamplerState();
    fActiveRenderCommandEncoder->setFragmentTexture(mtlTexture, bindIndex);
    fActiveRenderCommandEncoder->setFragmentSamplerState(mtlSamplerState, bindIndex);
}

void MtlCommandBuffer::setScissor(const Scissor& scissor) {
    SkASSERT(fActiveRenderCommandEncoder);

    SkIRect rect = scissor.getRect(fReplayTranslation, fRenderTargetBounds);
    fDrawIsOffscreen = rect.isEmpty();

    fActiveRenderCommandEncoder->setScissorRect({
            static_cast<unsigned int>(rect.x()),
            static_cast<unsigned int>(rect.y()),
            static_cast<unsigned int>(rect.width()),
            static_cast<unsigned int>(rect.height()),
    });
}

void MtlCommandBuffer::setViewport(float x, float y, float width, float height,
                                   float minDepth, float maxDepth) {
    SkASSERT(fActiveRenderCommandEncoder);
    MTLViewport viewport = {x, y, width, height, minDepth, maxDepth};
    fActiveRenderCommandEncoder->setViewport(viewport);
}

void MtlCommandBuffer::updateIntrinsicUniforms(SkIRect viewport) {
    UniformManager intrinsicValues{Layout::kMetal};
    CollectIntrinsicUniforms(fSharedContext->caps(), viewport, fDstReadBounds, &intrinsicValues);
    SkSpan<const char> bytes = intrinsicValues.finish();
    fActiveRenderCommandEncoder->setVertexBytes(
            bytes.data(), bytes.size_bytes(), MtlGraphicsPipeline::kIntrinsicUniformBufferIndex);
    fActiveRenderCommandEncoder->setFragmentBytes(
            bytes.data(), bytes.size_bytes(), MtlGraphicsPipeline::kIntrinsicUniformBufferIndex);
}

void MtlCommandBuffer::setBlendConstants(std::array<float, 4> blendConstants) {
    SkASSERT(fActiveRenderCommandEncoder);
    fActiveRenderCommandEncoder->setBlendColor(blendConstants);
}

void MtlCommandBuffer::draw(PrimitiveType type,
                            unsigned int baseVertex,
                            unsigned int vertexCount) {
    SkASSERT(fActiveRenderCommandEncoder);
    this->bindUniformBuffers();

    MTLPrimitiveType mtlPrimitiveType = static_cast<MTLPrimitiveType>(
            skia_rs_graphite_mtl_primitive_type(static_cast<uint8_t>(type)));
    fActiveRenderCommandEncoder->drawPrimitives(mtlPrimitiveType, baseVertex, vertexCount);
}

void MtlCommandBuffer::drawIndexed(PrimitiveType type, unsigned int baseIndex,
                                   unsigned int indexCount, unsigned int baseVertex) {
    SkASSERT(fActiveRenderCommandEncoder);
    this->bindUniformBuffers();

    MTLPrimitiveType mtlPrimitiveType = static_cast<MTLPrimitiveType>(
            skia_rs_graphite_mtl_primitive_type(static_cast<uint8_t>(type)));
    size_t indexOffset =
            skia_rs_graphite_mtl_indexed_draw_offset(fCurrentIndexBufferOffset, baseIndex);
    fActiveRenderCommandEncoder->drawIndexedPrimitives(mtlPrimitiveType,
                                                       indexCount,
                                                       MTLIndexTypeUInt16,
                                                       fCurrentIndexBuffer,
                                                       indexOffset,
                                                       1,
                                                       baseVertex,
                                                       0);
}

void MtlCommandBuffer::drawInstanced(PrimitiveType type, unsigned int baseVertex,
                                     unsigned int vertexCount, unsigned int baseInstance,
                                     unsigned int instanceCount) {
    SkASSERT(fActiveRenderCommandEncoder);
    this->bindUniformBuffers();

    MTLPrimitiveType mtlPrimitiveType = static_cast<MTLPrimitiveType>(
            skia_rs_graphite_mtl_primitive_type(static_cast<uint8_t>(type)));
    fActiveRenderCommandEncoder->drawPrimitives(
            mtlPrimitiveType, baseVertex, vertexCount, instanceCount, baseInstance);
}

void MtlCommandBuffer::drawIndexedInstanced(PrimitiveType type,
                                            unsigned int baseIndex,
                                            unsigned int indexCount,
                                            unsigned int baseVertex,
                                            unsigned int baseInstance,
                                            unsigned int instanceCount) {
    SkASSERT(fActiveRenderCommandEncoder);
    this->bindUniformBuffers();

    MTLPrimitiveType mtlPrimitiveType = static_cast<MTLPrimitiveType>(
            skia_rs_graphite_mtl_primitive_type(static_cast<uint8_t>(type)));
    size_t indexOffset =
            skia_rs_graphite_mtl_indexed_draw_offset(fCurrentIndexBufferOffset, baseIndex);
    fActiveRenderCommandEncoder->drawIndexedPrimitives(mtlPrimitiveType,
                                                       indexCount,
                                                       MTLIndexTypeUInt16,
                                                       fCurrentIndexBuffer,
                                                       indexOffset,
                                                       instanceCount,
                                                       baseVertex,
                                                       baseInstance);
}

void MtlCommandBuffer::drawIndirect(PrimitiveType type) {
    SkASSERT(fActiveRenderCommandEncoder);
    SkASSERT(fCurrentIndirectBuffer);
    this->bindUniformBuffers();

    MTLPrimitiveType mtlPrimitiveType = static_cast<MTLPrimitiveType>(
            skia_rs_graphite_mtl_primitive_type(static_cast<uint8_t>(type)));
    fActiveRenderCommandEncoder->drawPrimitives(
            mtlPrimitiveType, fCurrentIndirectBuffer, fCurrentIndirectBufferOffset);
}

void MtlCommandBuffer::drawIndexedIndirect(PrimitiveType type) {
    SkASSERT(fActiveRenderCommandEncoder);
    SkASSERT(fCurrentIndirectBuffer);
    this->bindUniformBuffers();

    MTLPrimitiveType mtlPrimitiveType = static_cast<MTLPrimitiveType>(
            skia_rs_graphite_mtl_primitive_type(static_cast<uint8_t>(type)));
    fActiveRenderCommandEncoder->drawIndexedPrimitives(mtlPrimitiveType,
                                                       MTLIndexTypeUInt32,
                                                       fCurrentIndexBuffer,
                                                       fCurrentIndexBufferOffset,
                                                       fCurrentIndirectBuffer,
                                                       fCurrentIndirectBufferOffset);
}

void MtlCommandBuffer::beginComputePass() {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);
    this->endBlitCommandEncoder();
    fActiveComputeCommandEncoder =
            MtlComputeCommandEncoder::Make(fSharedContext, fCommandBuffer.get());
}

void MtlCommandBuffer::bindComputePipeline(const ComputePipeline* computePipeline) {
    SkASSERT(fActiveComputeCommandEncoder);
    auto mtlPipeline = static_cast<const MtlComputePipeline*>(computePipeline);
    fActiveComputeCommandEncoder->setComputePipelineState(mtlPipeline->mtlPipelineState());
}

void MtlCommandBuffer::bindBuffer(const Buffer* buffer, unsigned int offset, unsigned int index) {
    SkASSERT(fActiveComputeCommandEncoder);
    id<MTLBuffer> mtlBuffer = buffer ? static_cast<const MtlBuffer*>(buffer)->mtlBuffer() : nil;
    fActiveComputeCommandEncoder->setBuffer(mtlBuffer, offset, index);
}

void MtlCommandBuffer::bindTexture(const Texture* texture, unsigned int index) {
    SkASSERT(fActiveComputeCommandEncoder);
    id<MTLTexture> mtlTexture =
            texture ? static_cast<const MtlTexture*>(texture)->mtlTexture() : nil;
    fActiveComputeCommandEncoder->setTexture(mtlTexture, index);
}

void MtlCommandBuffer::bindSampler(const Sampler* sampler, unsigned int index) {
    SkASSERT(fActiveComputeCommandEncoder);
    id<MTLSamplerState> mtlSamplerState =
            sampler ? static_cast<const MtlSampler*>(sampler)->mtlSamplerState() : nil;
    fActiveComputeCommandEncoder->setSamplerState(mtlSamplerState, index);
}

void MtlCommandBuffer::dispatchThreadgroups(const WorkgroupSize& globalSize,
                                            const WorkgroupSize& localSize) {
    SkASSERT(fActiveComputeCommandEncoder);
    fActiveComputeCommandEncoder->dispatchThreadgroups(globalSize, localSize);
}

void MtlCommandBuffer::dispatchThreadgroupsIndirect(const WorkgroupSize& localSize,
                                                    const Buffer* indirectBuffer,
                                                    size_t indirectBufferOffset) {
    SkASSERT(fActiveComputeCommandEncoder);
    id<MTLBuffer> mtlIndirectBuffer = static_cast<const MtlBuffer*>(indirectBuffer)->mtlBuffer();
    fActiveComputeCommandEncoder->dispatchThreadgroupsWithIndirectBuffer(
            mtlIndirectBuffer, indirectBufferOffset, localSize);
}

void MtlCommandBuffer::endComputePass() {
    SkASSERT(fActiveComputeCommandEncoder);
    fActiveComputeCommandEncoder->endEncoding();
    fActiveComputeCommandEncoder.reset();
}

bool MtlCommandBuffer::onCopyBufferToBuffer(const Buffer* srcBuffer,
                                            size_t srcOffset,
                                            const Buffer* dstBuffer,
                                            size_t dstOffset,
                                            size_t size) {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);

    id<MTLBuffer> mtlSrcBuffer = static_cast<const MtlBuffer*>(srcBuffer)->mtlBuffer();
    id<MTLBuffer> mtlDstBuffer = static_cast<const MtlBuffer*>(dstBuffer)->mtlBuffer();

    MtlBlitCommandEncoder* blitCmdEncoder = this->getBlitCommandEncoder();
    if (!blitCmdEncoder) {
        return false;
    }

#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->pushDebugGroup(@"copyBufferToBuffer");
#endif
    blitCmdEncoder->copyBufferToBuffer(mtlSrcBuffer, srcOffset, mtlDstBuffer, dstOffset, size);
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->popDebugGroup();
#endif
    return true;
}

bool MtlCommandBuffer::onCopyTextureToBuffer(const Texture* texture,
                                             SkIRect srcRect,
                                             const Buffer* buffer,
                                             size_t bufferOffset,
                                             size_t bufferRowBytes) {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);

    if (!skia_rs_graphite_mtl_check_max_blit_width(srcRect.width())) {
        SkASSERT(false);
        return false;
    }

    id<MTLTexture> mtlTexture = static_cast<const MtlTexture*>(texture)->mtlTexture();
    id<MTLBuffer> mtlBuffer = static_cast<const MtlBuffer*>(buffer)->mtlBuffer();

    MtlBlitCommandEncoder* blitCmdEncoder = this->getBlitCommandEncoder();
    if (!blitCmdEncoder) {
        return false;
    }

#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->pushDebugGroup(@"copyTextureToBuffer");
#endif
    blitCmdEncoder->copyFromTexture(mtlTexture, srcRect, mtlBuffer, bufferOffset, bufferRowBytes);
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->popDebugGroup();
#endif
    return true;
}

bool MtlCommandBuffer::onCopyBufferToTexture(const Buffer* buffer,
                                             const Texture* texture,
                                             const BufferTextureCopyData* copyData,
                                             int count) {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);

    id<MTLBuffer> mtlBuffer = static_cast<const MtlBuffer*>(buffer)->mtlBuffer();
    id<MTLTexture> mtlTexture = static_cast<const MtlTexture*>(texture)->mtlTexture();

    MtlBlitCommandEncoder* blitCmdEncoder = this->getBlitCommandEncoder();
    if (!blitCmdEncoder) {
        return false;
    }

#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->pushDebugGroup(@"copyBufferToTexture");
#endif
    for (int i = 0; i < count; ++i) {
        if (!skia_rs_graphite_mtl_check_max_blit_width(copyData[i].fRect.width())) {
            SkASSERT(false);
            return false;
        }

        blitCmdEncoder->copyFromBuffer(mtlBuffer,
                                       copyData[i].fBufferOffset,
                                       copyData[i].fBufferRowBytes,
                                       mtlTexture,
                                       copyData[i].fRect,
                                       copyData[i].fMipLevel);
    }
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->popDebugGroup();
#endif
    return true;
}

bool MtlCommandBuffer::onCopyTextureToTexture(const Texture* src,
                                              SkIRect srcRect,
                                              const Texture* dst,
                                              SkIPoint dstPoint,
                                              int mipLevel) {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);

    id<MTLTexture> srcMtlTexture = static_cast<const MtlTexture*>(src)->mtlTexture();
    id<MTLTexture> dstMtlTexture = static_cast<const MtlTexture*>(dst)->mtlTexture();

    MtlBlitCommandEncoder* blitCmdEncoder = this->getBlitCommandEncoder();
    if (!blitCmdEncoder) {
        return false;
    }

#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->pushDebugGroup(@"copyTextureToTexture");
#endif
    blitCmdEncoder->copyTextureToTexture(srcMtlTexture, srcRect, dstMtlTexture, dstPoint, mipLevel);
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->popDebugGroup();
#endif
    return true;
}

bool MtlCommandBuffer::onSynchronizeBufferToCpu(const Buffer* buffer, bool* outDidResultInWork) {
#ifdef SK_BUILD_FOR_MAC
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);

    id<MTLBuffer> mtlBuffer = static_cast<const MtlBuffer*>(buffer)->mtlBuffer();
    if (!skia_rs_graphite_mtl_needs_sync_buffer_to_cpu(
                kGraphiteMtlIsMacBuild, static_cast<uint32_t>([mtlBuffer storageMode]))) {
        *outDidResultInWork = false;
        return true;
    }

    MtlBlitCommandEncoder* blitCmdEncoder = this->getBlitCommandEncoder();
    if (!blitCmdEncoder) {
        return false;
    }

#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->pushDebugGroup(@"synchronizeToCpu");
#endif
    blitCmdEncoder->synchronizeResource(mtlBuffer);
#ifdef SK_ENABLE_MTL_DEBUG_INFO
    blitCmdEncoder->popDebugGroup();
#endif

    *outDidResultInWork = true;
    return true;
#else
    (void)buffer;
    *outDidResultInWork = false;
    return true;
#endif
}

bool MtlCommandBuffer::onClearBuffer(const Buffer* buffer, size_t offset, size_t size) {
    SkASSERT(!fActiveRenderCommandEncoder);
    SkASSERT(!fActiveComputeCommandEncoder);

    MtlBlitCommandEncoder* blitCmdEncoder = this->getBlitCommandEncoder();
    if (!blitCmdEncoder) {
        return false;
    }

    id<MTLBuffer> mtlBuffer = static_cast<const MtlBuffer*>(buffer)->mtlBuffer();
    blitCmdEncoder->fillBuffer(mtlBuffer, offset, size, 0);
    return true;
}

}  // namespace skgpu::graphite
