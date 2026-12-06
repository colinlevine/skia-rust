/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 5.5 thin C++/Rust FFI bridge (Graphite Dawn Caps, Utils, TextureInfo, BackendTexture):
// Replaces `DawnCaps.cpp`, `DawnGraphiteUtils.cpp`, `DawnTextureInfo.cpp`, `DawnBackendTexture.cpp`.

#include "include/core/SkContext.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/gpu/ShaderErrorHandler.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/dawn/DawnBackendContext.h"
#include "include/gpu/graphite/dawn/DawnGraphiteTypes.h"
#include "src/core/SkContextPriv.h"
#include "src/gpu/SwizzlePriv.h"
#include "src/gpu/graphite/BackendTexturePriv.h"
#include "src/gpu/graphite/ComputePipelineDesc.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/GraphiteResourceKey.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/dawn/DawnCaps.h"
#include "src/gpu/graphite/dawn/DawnGraphicsPipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphiteUtils.h"
#include "src/gpu/graphite/dawn/DawnQueueManager.h"
#include "src/gpu/graphite/dawn/DawnSharedContext.h"
#include "src/rust_bridge/gen/skia_rs_graphite_dawn.h"
#include "src/sksl/SkSLUtil.h"

#include "webgpu/webgpu_cpp.h"  // NO_G3_REWRITE

#include <cstdint>
#include <string>

namespace {

#if !defined(__EMSCRIPTEN__)
YcbcrVkDescriptor to_rs_ycbcr(const wgpu::YCbCrVkDescriptor& d) {
    return YcbcrVkDescriptor{
            d.vkFormat,
            d.vkYCbCrModel,
            d.vkYCbCrRange,
            d.vkComponentSwizzleRed,
            d.vkComponentSwizzleGreen,
            d.vkComponentSwizzleBlue,
            d.vkComponentSwizzleAlpha,
            d.vkXChromaOffset,
            d.vkYChromaOffset,
            static_cast<uint32_t>(d.vkChromaFilter),
            static_cast<uint32_t>(d.forceExplicitReconstruction),
            d.externalFormat,
    };
}

wgpu::YCbCrVkDescriptor from_rs_ycbcr(const YcbcrVkDescriptor& d) {
    wgpu::YCbCrVkDescriptor out{};
    out.vkFormat = d.vk_format;
    out.vkYCbCrModel = d.vk_ycbcr_model;
    out.vkYCbCrRange = d.vk_ycbcr_range;
    out.vkComponentSwizzleRed = d.vk_component_swizzle_red;
    out.vkComponentSwizzleGreen = d.vk_component_swizzle_green;
    out.vkComponentSwizzleBlue = d.vk_component_swizzle_blue;
    out.vkComponentSwizzleAlpha = d.vk_component_swizzle_alpha;
    out.vkXChromaOffset = d.vk_x_chroma_offset;
    out.vkYChromaOffset = d.vk_y_chroma_offset;
    out.vkChromaFilter = static_cast<wgpu::FilterMode>(d.vk_chroma_filter);
    out.forceExplicitReconstruction = d.force_explicit_reconstruction != 0;
    out.externalFormat = d.external_format;
    return out;
}
#endif

DawnTextureInfoData to_rs_texture_info(const skgpu::graphite::DawnTextureInfo& info) {
    DawnTextureInfoData out{};
    out.sample_count = static_cast<uint8_t>(info.fSampleCount);
    out.mipmapped = info.fMipmapped == skgpu::Mipmapped::kYes ? 1 : 0;
    out.format = static_cast<uint32_t>(info.fFormat);
    out.view_format = static_cast<uint32_t>(info.fViewFormat);
    out.usage = static_cast<uint64_t>(info.fUsage);
    out.aspect = static_cast<uint32_t>(info.fAspect);
    out.slice = info.fSlice;
#if !defined(__EMSCRIPTEN__)
    out.ycbcr = to_rs_ycbcr(info.fYcbcrVkDescriptor);
#endif
    return out;
}

skgpu::UniqueKey::Domain get_pipeline_domain() {
    static const skgpu::UniqueKey::Domain kDawnGraphicsPipelineDomain =
            skgpu::UniqueKey::GenerateDomain();
    return kDawnGraphicsPipelineDomain;
}

struct ShaderErrCtx {
    const char* fShaderText;
    skgpu::ShaderErrorHandler* fErrorHandler;
};

void shader_compile_err_cb(void* ctx, const uint8_t* msg, size_t len) {
    auto* c = static_cast<ShaderErrCtx*>(ctx);
    std::string err(reinterpret_cast<const char*>(msg), len);
    c->fErrorHandler->compileError(c->fShaderText, err.c_str(), /*shaderWasCached=*/false);
}

}  // namespace

// ============================================================================
// 1. DawnGraphiteUtils
// ============================================================================

namespace SkContexts {
std::unique_ptr<SkContext> MakeGraphite(const skgpu::graphite::DawnBackendContext& dawnContext,
                                        const SkContextOptions& contextOptions,
                                        const skgpu::graphite::ContextOptions& graphiteOptions) {
    auto context = skgpu::graphite::ContextFactory::MakeDawn(dawnContext, graphiteOptions);
    if (!context) {
        return nullptr;
    }
    return SkContextCtorAccessor::MakeContext(
            contextOptions, skgpu::graphite::ContextPriv::AsGPUContext(std::move(context)));
}
}  // namespace SkContexts

namespace skgpu::graphite {

namespace ContextFactory {
std::unique_ptr<Context> MakeDawn(const DawnBackendContext& backendContext,
                                  const ContextOptions& options) {
    sk_sp<SharedContext> sharedContext = DawnSharedContext::Make(backendContext, options);
    if (!sharedContext) {
        return nullptr;
    }
    auto queueManager =
            std::make_unique<DawnQueueManager>(backendContext.fQueue, sharedContext.get());
    if (!queueManager) {
        return nullptr;
    }
    auto context = ContextCtorAccessor::MakeContext(
            std::move(sharedContext), std::move(queueManager), options);
    SkASSERT(context);
    return context;
}
}  // namespace ContextFactory

SkEnumBitMask<DawnFormatFlag> DawnTextureFormatSupport(wgpu::Device device,
                                                       wgpu::TextureFormat format) {
    return static_cast<DawnFormatFlag>(skia_rs_graphite_dawn_texture_format_support_from_device(
            device.Get(), static_cast<uint32_t>(format)));
}

TextureFormat DawnFormatToTextureFormat(wgpu::TextureFormat format) {
    return static_cast<TextureFormat>(
            skia_rs_graphite_dawn_format_to_texture_format(static_cast<uint32_t>(format)));
}

wgpu::TextureFormat TextureFormatToDawnFormat(TextureFormat format) {
    return static_cast<wgpu::TextureFormat>(
            skia_rs_graphite_dawn_texture_format_to_dawn_format(static_cast<uint8_t>(format)));
}

bool DawnCompileWGSLShaderModule(const DawnSharedContext* sharedContext,
                                 const char* label,
                                 const SkSL::NativeShader& wgsl,
                                 wgpu::ShaderModule* module,
                                 ShaderErrorHandler* errorHandler) {
    ShaderErrCtx errCtx{wgsl.fText.c_str(), errorHandler};
    size_t labelLen = label ? std::char_traits<char>::length(label) : 0;
    void* raw = skia_rs_graphite_dawn_compile_wgsl_shader_module(
            sharedContext->instance().Get(),
            sharedContext->device().Get(),
            reinterpret_cast<const uint8_t*>(label),
            labelLen,
            sharedContext->caps()->setBackendLabels() ? 1 : 0,
            reinterpret_cast<const uint8_t*>(wgsl.fText.data()),
            wgsl.fText.size(),
            &shader_compile_err_cb,
            &errCtx);
    if (!raw) {
        *module = nullptr;
        return false;
    }
    *module = wgpu::ShaderModule::Acquire(static_cast<WGPUShaderModule>(raw));
    return true;
}

#if !defined(__EMSCRIPTEN__)
bool DawnDescriptorsAreEquivalent(const wgpu::YCbCrVkDescriptor& desc1,
                                  const wgpu::YCbCrVkDescriptor& desc2) {
    YcbcrVkDescriptor a = to_rs_ycbcr(desc1), b = to_rs_ycbcr(desc2);
    return skia_rs_graphite_dawn_ycbcr_are_equivalent(&a, &b) != 0;
}

bool DawnDescriptorIsValid(const wgpu::YCbCrVkDescriptor& desc) {
    YcbcrVkDescriptor d = to_rs_ycbcr(desc);
    return skia_rs_graphite_dawn_ycbcr_is_valid(&d) != 0;
}

bool DawnDescriptorUsesExternalFormat(const wgpu::YCbCrVkDescriptor& desc) {
    SkASSERT(desc.externalFormat != 0 || desc.vkFormat != 0);
    YcbcrVkDescriptor d = to_rs_ycbcr(desc);
    return skia_rs_graphite_dawn_ycbcr_uses_external_format(&d) != 0;
}

ImmutableSamplerInfo DawnDescriptorToImmutableSamplerInfo(const wgpu::YCbCrVkDescriptor& desc) {
    YcbcrVkDescriptor d = to_rs_ycbcr(desc);
    ImmutableSamplerInfoData rsOut{};
    skia_rs_graphite_dawn_ycbcr_to_immutable_sampler_info(&d, &rsOut);
    ImmutableSamplerInfo info;
    info.fNonFormatYcbcrConversionInfo = rsOut.non_format_ycbcr_conversion_info;
    info.fFormat = rsOut.format;
    return info;
}

wgpu::YCbCrVkDescriptor DawnDescriptorFromImmutableSamplerInfo(ImmutableSamplerInfo info) {
    ImmutableSamplerInfoData rsIn{info.fNonFormatYcbcrConversionInfo, info.fFormat};
    YcbcrVkDescriptor rsOut{};
    skia_rs_graphite_dawn_ycbcr_from_immutable_sampler_info(rsIn, &rsOut);
    return from_rs_ycbcr(rsOut);
}
#endif

// ============================================================================
// 2. DawnTextureInfo
// ============================================================================

DawnTextureInfo::DawnTextureInfo(WGPUTexture texture) {
    DawnTextureInfoData rs{};
    skia_rs_graphite_dawn_texture_info_from_texture(texture, &rs);
    fSampleCount = static_cast<SampleCount>(rs.sample_count);
    fMipmapped = rs.mipmapped ? Mipmapped::kYes : Mipmapped::kNo;
    fFormat = static_cast<wgpu::TextureFormat>(rs.format);
    fViewFormat = static_cast<wgpu::TextureFormat>(rs.view_format);
    fUsage = static_cast<wgpu::TextureUsage>(rs.usage);
    fAspect = static_cast<wgpu::TextureAspect>(rs.aspect);
    fSlice = rs.slice;
}

TextureFormat DawnTextureInfo::viewFormat() const {
    DawnTextureInfoData rs = to_rs_texture_info(*this);
    return static_cast<TextureFormat>(skia_rs_graphite_dawn_texture_info_view_format(&rs));
}

SkString DawnTextureInfo::toBackendString() const {
    DawnTextureInfoData rs = to_rs_texture_info(*this);
    size_t len = skia_rs_graphite_dawn_texture_info_to_backend_string(&rs, nullptr, 0);
    SkString out(len);
    if (len > 0) {
        skia_rs_graphite_dawn_texture_info_to_backend_string(
                &rs, reinterpret_cast<uint8_t*>(out.data()), len);
    }
    return out;
}

bool DawnTextureInfo::isCompatible(const TextureInfo& that, bool requireExact) const {
    const auto& dt = TextureInfoPriv::Get<DawnTextureInfo>(that);
    DawnTextureInfoData lhs = to_rs_texture_info(*this), rhs = to_rs_texture_info(dt);
    return skia_rs_graphite_dawn_texture_info_is_compatible(
                   &lhs, &rhs, requireExact ? 1 : 0) != 0;
}

namespace TextureInfos {
TextureInfo MakeDawn(const DawnTextureInfo& dawnInfo) { return TextureInfoPriv::Make(dawnInfo); }
bool GetDawnTextureInfo(const TextureInfo& info, DawnTextureInfo* out) {
    return TextureInfoPriv::Copy(info, out);
}
}  // namespace TextureInfos

// ============================================================================
// 3. DawnBackendTexture
// ============================================================================

class DawnBackendTextureData final : public BackendTextureData {
public:
    DawnBackendTextureData(WGPUTexture tex, WGPUTextureView tv)
            : fTexture(tex), fTextureView(tv) {}
#if defined(SK_DEBUG)
    skgpu::BackendApi type() const override { return skgpu::BackendApi::kDawn; }
#endif
    WGPUTexture texture() const { return fTexture; }
    WGPUTextureView textureView() const { return fTextureView; }

private:
    WGPUTexture fTexture;
    WGPUTextureView fTextureView;

    void copyTo(AnyBackendTextureData& dstData) const override {
        dstData.emplace<DawnBackendTextureData>(fTexture, fTextureView);
    }
    bool equal(const BackendTextureData* that) const override {
        SkASSERT(!that || that->type() == skgpu::BackendApi::kDawn);
        if (auto otherDawn = static_cast<const DawnBackendTextureData*>(that)) {
            return fTexture == otherDawn->fTexture && fTextureView == otherDawn->fTextureView;
        }
        return false;
    }
};

static const DawnBackendTextureData* get_and_cast_data(const BackendTexture& tex) {
    auto data = BackendTexturePriv::GetData(tex);
    SkASSERT(!data || data->type() == skgpu::BackendApi::kDawn);
    return static_cast<const DawnBackendTextureData*>(data);
}

namespace BackendTextures {

BackendTexture MakeDawn(WGPUTexture texture) {
    return BackendTexturePriv::Make(
            {static_cast<int32_t>(wgpuTextureGetWidth(texture)),
             static_cast<int32_t>(wgpuTextureGetHeight(texture))},
            TextureInfos::MakeDawn(DawnTextureInfo(texture)),
            DawnBackendTextureData(texture, nullptr));
}

BackendTexture MakeDawn(SkISize planeDimensions, const DawnTextureInfo& info, WGPUTexture texture) {
    SkASSERT(skia_rs_graphite_dawn_is_valid_plane_aspect(static_cast<uint32_t>(info.fAspect)) != 0);
    return BackendTexturePriv::Make(planeDimensions,
                                    TextureInfos::MakeDawn(info),
                                    DawnBackendTextureData(texture, nullptr));
}

BackendTexture MakeDawn(SkISize dimensions,
                        const DawnTextureInfo& info,
                        WGPUTextureView textureView) {
    DawnTextureInfo stripped = info;
    stripped.fUsage = static_cast<wgpu::TextureUsage>(
            skia_rs_graphite_dawn_strip_copy_usage(static_cast<uint64_t>(info.fUsage)));
    return BackendTexturePriv::Make(dimensions,
                                    TextureInfos::MakeDawn(stripped),
                                    DawnBackendTextureData(nullptr, textureView));
}

WGPUTexture GetDawnTexturePtr(const BackendTexture& tex) {
    if (!tex.isValid() || tex.backend() != skgpu::BackendApi::kDawn) {
        return nullptr;
    }
    return get_and_cast_data(tex)->texture();
}

WGPUTextureView GetDawnTextureViewPtr(const BackendTexture& tex) {
    if (!tex.isValid() || tex.backend() != skgpu::BackendApi::kDawn) {
        return nullptr;
    }
    return get_and_cast_data(tex)->textureView();
}

}  // namespace BackendTextures

// ============================================================================
// 4. DawnCaps
// ============================================================================

DawnCaps::DawnCaps(const DawnBackendContext& backendContext, const ContextOptions& options)
        : Caps() {
    this->initCaps(backendContext, options);
    this->initShaderCaps(backendContext.fDevice);
    this->initFormatTable(backendContext.fDevice);
    this->finishInitialization(options);
}

DawnCaps::~DawnCaps() = default;

void DawnCaps::initFormatTable(const wgpu::Device& device) {
    DawnFormatSupportEntry entries[kTextureFormatCount]{};
    skia_rs_graphite_dawn_caps_init_format_table_from_device(
            device.Get(),
            this->msaaRenderToSingleSampledSupport() ? 1 : 0,
            entries,
            kTextureFormatCount);
    for (int i = 0; i < kTextureFormatCount; ++i) {
        auto& [supportedUsage, supportedSampleCounts] = fFormatSupport[(int)Tiling::kOptimal][i];
        supportedUsage = static_cast<TextureUsage>(entries[i].supported_usage);
        supportedSampleCounts = static_cast<SampleCount>(entries[i].supported_sample_counts);
    }
}

std::pair<SkEnumBitMask<TextureUsage>, Tiling> DawnCaps::getTextureUsage(
        const TextureInfo& info) const {
    DawnTextureInfoData rsInfo = to_rs_texture_info(TextureInfoPriv::Get<DawnTextureInfo>(info));
    DawnTextureUsageResult res{};
    skia_rs_graphite_dawn_caps_get_texture_usage(
            &rsInfo,
            static_cast<uint8_t>(TextureInfoPriv::ViewFormat(info)),
            this->msaaRenderToSingleSampledSupport() ? 1 : 0,
            &res);
    return {static_cast<TextureUsage>(res.usage), static_cast<Tiling>(res.tiling)};
}

TextureInfo DawnCaps::onGetDefaultTextureInfo(SkEnumBitMask<TextureUsage> usage,
                                              TextureFormat format,
                                              SampleCount sampleCount,
                                              Mipmapped mipmapped,
                                              Protected,
                                              Discardable discardable) const {
    SkASSERT(!SkToBool(usage & TextureUsage::kHostCopy));
    DawnTextureInfoData rs{};
    skia_rs_graphite_dawn_caps_get_default_texture_info(
            static_cast<uint8_t>(usage.value()),
            static_cast<uint8_t>(format),
            static_cast<uint8_t>(sampleCount),
            mipmapped == Mipmapped::kYes ? 1 : 0,
            discardable == Discardable::kYes ? 1 : 0,
            static_cast<uint64_t>(fSupportedTransientAttachmentUsage),
            fEmulateLoadStoreResolve ? 1 : 0,
            &rs);
    SkASSERT(static_cast<wgpu::TextureFormat>(rs.format) != wgpu::TextureFormat::Undefined);

    DawnTextureInfo info;
    info.fSampleCount = static_cast<SampleCount>(rs.sample_count);
    info.fMipmapped = rs.mipmapped ? Mipmapped::kYes : Mipmapped::kNo;
    info.fFormat = static_cast<wgpu::TextureFormat>(rs.format);
    info.fUsage = static_cast<wgpu::TextureUsage>(rs.usage);
    return TextureInfos::MakeDawn(info);
}

SkISize DawnCaps::getDepthAttachmentDimensions(const TextureInfo& textureInfo,
                                               const SkISize colorAttachmentDimensions) const {
    const auto& dawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(textureInfo);
    int32_t outW = colorAttachmentDimensions.width(), outH = colorAttachmentDimensions.height();
    skia_rs_graphite_dawn_caps_get_depth_attachment_dims(
            static_cast<uint32_t>(dawnInfo.fFormat),
            static_cast<uint32_t>(dawnInfo.fAspect),
            colorAttachmentDimensions.width(),
            colorAttachmentDimensions.height(),
            &outW,
            &outH);
    return SkISize::Make(outW, outH);
}

void DawnCaps::initCaps(const DawnBackendContext& backendContext, const ContextOptions&) {
    DawnCapsInitOutput out{};
    char devName[256]{};
    size_t devNameLen = 0;
    skia_rs_graphite_dawn_caps_init_from_device(
            backendContext.fDevice.Get(),
            backendContext.fTick ? 1 : 0,
            &out,
            reinterpret_cast<uint8_t*>(devName),
            sizeof(devName),
            &devNameLen);
#if defined(GPU_TEST_UTILS)
    this->setDeviceName(std::string(devName, devNameLen < sizeof(devName) ? devNameLen : sizeof(devName)));
#endif

    fMaxTextureSize = out.max_texture_size;
    fRequiredTransferBufferAlignment = out.required_transfer_buffer_alignment;
    fRequiredUniformBufferAlignment = out.required_uniform_buffer_alignment;
    fRequiredStorageBufferAlignment = out.required_storage_buffer_alignment;
    fMaxVaryings = out.max_varyings;
    fTextureDataRowBytesAlignment = out.texture_data_row_bytes_alignment;

    fSupportsHalfPrecision = out.supports_half_precision != 0;
    fResourceBindingReqs.fBackendApi = static_cast<BackendApi>(out.backend_api);
    fResourceBindingReqs.fUniformBufferLayout = static_cast<Layout>(out.uniform_buffer_layout);
    fResourceBindingReqs.fStorageBufferLayout = static_cast<Layout>(out.storage_buffer_layout);
    fResourceBindingReqs.fSeparateTextureAndSamplerBinding =
            out.separate_texture_and_sampler_binding != 0;
    fResourceBindingReqs.fUsePushConstantsForIntrinsicConstants =
            out.use_push_constants_for_intrinsic_constants != 0;
    fResourceBindingReqs.fUniformsSetIdx = out.uniforms_set_idx;
    fResourceBindingReqs.fTextureSamplerSetIdx = out.texture_sampler_set_idx;
    fResourceBindingReqs.fIntrinsicBufferBinding = out.intrinsic_buffer_binding;
    fResourceBindingReqs.fCombinedUniformBufferBinding = out.combined_uniform_buffer_binding;
    fResourceBindingReqs.fStorageBufferBinding = out.storage_buffer_binding;
    fResourceBindingReqs.fMaxStorageBufferBytes = out.max_storage_buffer_bytes;

    fStorageBufferSupport = out.storage_buffer_support != 0;
    fDrawBufferCanBeMapped = out.draw_buffer_can_be_mapped != 0;
    fComputeSupport = out.compute_support != 0;
    fClampToBorderSupport = out.clamp_to_border_support != 0;
    fBufferMapsAreAsync = out.buffer_maps_are_async != 0;
#if defined(GPU_TEST_UTILS)
    fDrawBufferCanBeMappedForReadback = out.draw_buffer_can_be_mapped_for_readback != 0;
#endif
    fMSAARenderToSingleSampledSupport = out.msaa_render_to_single_sampled_support != 0;
    fSupportedTransientAttachmentUsage =
            static_cast<wgpu::TextureUsage>(out.supported_transient_attachment_usage);
    if (out.has_resolve_texture_load_op) {
        fSupportedResolveTextureLoadOp = static_cast<wgpu::LoadOp>(out.resolve_texture_load_op);
    } else {
        fSupportedResolveTextureLoadOp = std::nullopt;
    }
    fSupportsPartialLoadResolve = out.supports_partial_load_resolve != 0;
    fSupportsRenderPassRenderArea = out.supports_render_pass_render_area != 0;
    fDiscardLoadOp = static_cast<wgpu::LoadOp>(out.discard_load_op);
    fDiscardStoreOp = static_cast<wgpu::StoreOp>(out.discard_store_op);
    fEmulateLoadStoreResolve = out.emulate_load_store_resolve != 0;
    if (out.has_attachment_size_policy_override) {
        fAttachmentSizePolicy = static_cast<AttachmentSizePolicy>(out.attachment_size_policy);
    }
    fSupportsCommandBufferTimestamps = out.supports_command_buffer_timestamps != 0;
    fSupportedGpuStats |= static_cast<GpuStatsFlags>(out.supported_gpu_stats);
    if (!out.allow_cpu_sync) {
        fAllowCpuSync = false;
    }
    fUseAsyncPipelineCreation = out.use_async_pipeline_creation != 0;
    fAllowScopedErrorChecks = out.allow_scoped_error_checks != 0;
    fFullCompressedUploadSizeMustAlignToBlockDims =
            out.full_compressed_upload_size_must_align_to_block_dims != 0;
}

void DawnCaps::initShaderCaps(const wgpu::Device& device) {
    DawnShaderCapsOutput out{};
    skia_rs_graphite_dawn_shader_caps_init_from_device(device.Get(), &out);
    SkSL::ShaderCaps* shaderCaps = fShaderCaps.get();
    shaderCaps->fInfinitySupport = out.infinity_support != 0;
    if (out.dual_source_blending_support) {
        shaderCaps->fDualSourceBlendingSupport = true;
    }
    if (out.fb_fetch_support) {
        shaderCaps->fFBFetchSupport = true;
    }
    if (out.subgroup_support) {
        shaderCaps->fSubgroupSupport = true;
    }
    shaderCaps->fSubgroupMaximalReconvergence = out.subgroup_maximal_reconvergence != 0;
}

uint32_t DawnCaps::getRenderPassDescKeyForPipeline(const RenderPassDesc& renderPassDesc,
                                                   bool additionalFlag) const {
    const auto& c = renderPassDesc.fColorAttachment;
    const auto& ds = renderPassDesc.fDepthStencilAttachment;
    const auto& r = renderPassDesc.fColorResolveAttachment;
    SkASSERT(c.fFormat != TextureFormat::kUnsupported);
    return skia_rs_graphite_dawn_caps_get_rp_desc_key(
            static_cast<uint8_t>(c.fFormat),
            static_cast<uint8_t>(c.fSampleCount),
            static_cast<uint8_t>(ds.fFormat),
            static_cast<uint8_t>(ds.fSampleCount),
            static_cast<uint8_t>(r.fFormat),
            static_cast<uint8_t>(r.fLoadOp),
            this->loadOpAffectsMSAAPipelines() ? 1 : 0,
            additionalFlag ? 1 : 0);
}

static constexpr uint16_t kDawnGraphicsPipelineKeyData32Count = 4;

UniqueKey DawnCaps::makeGraphicsPipelineKey(const GraphicsPipelineDesc& pipelineDesc,
                                            const RenderPassDesc& renderPassDesc) const {
    uint32_t words[kDawnGraphicsPipelineKeyData32Count]{};
    const auto& c = renderPassDesc.fColorAttachment;
    const auto& ds = renderPassDesc.fDepthStencilAttachment;
    const auto& r = renderPassDesc.fColorResolveAttachment;
    skia_rs_graphite_dawn_caps_make_graphics_pipeline_key(
            static_cast<uint32_t>(pipelineDesc.renderStepID()),
            pipelineDesc.paintParamsID().asUInt(),
            static_cast<uint8_t>(c.fFormat),
            static_cast<uint8_t>(c.fSampleCount),
            static_cast<uint8_t>(ds.fFormat),
            static_cast<uint8_t>(ds.fSampleCount),
            static_cast<uint8_t>(r.fFormat),
            static_cast<uint8_t>(r.fLoadOp),
            this->loadOpAffectsMSAAPipelines() ? 1 : 0,
            renderPassDesc.fWriteSwizzle.asKey(),
            words);

    UniqueKey pipelineKey;
    UniqueKey::Builder builder(&pipelineKey,
                               get_pipeline_domain(),
                               kDawnGraphicsPipelineKeyData32Count,
                               "DawnGraphicsPipeline");
    for (uint16_t i = 0; i < kDawnGraphicsPipelineKeyData32Count; ++i) {
        builder[i] = words[i];
    }
    builder.finish();
    return pipelineKey;
}

bool DawnCaps::extractGraphicsDescs(const UniqueKey& key,
                                    GraphicsPipelineDesc* pipelineDesc,
                                    RenderPassDesc* renderPassDesc,
                                    const RendererProvider*) const {
    SkASSERT(key.domain() == get_pipeline_domain());
    SkASSERT(key.dataSize() == 4 * kDawnGraphicsPipelineKeyData32Count);

    ExtractedDawnGraphicsDescs ex{};
    skia_rs_graphite_dawn_caps_extract_graphics_descs(
            key.data(),
            this->avoidMSAA() ? 1 : 0,
            this->avoidDepthMode() ? 1 : 0,
            static_cast<uint8_t>(this->getDstReadStrategy()),
            &ex);
    if (!ex.valid) {
        return false;
    }

    SkASSERT(RenderStep::IsValidRenderStepID(ex.render_step_id));
    *pipelineDesc = GraphicsPipelineDesc(static_cast<RenderStep::RenderStepID>(ex.render_step_id),
                                         UniquePaintParamsID(ex.paint_params_id));
    *renderPassDesc = {};
    renderPassDesc->fColorAttachment = {static_cast<TextureFormat>(ex.color_format),
                                        static_cast<LoadOp>(ex.color_load_op),
                                        static_cast<StoreOp>(ex.color_store_op),
                                        static_cast<SampleCount>(ex.color_sample_count)};
    if (ex.has_depth_stencil) {
        renderPassDesc->fDepthStencilAttachment = {
                static_cast<TextureFormat>(ex.depth_stencil_format),
                static_cast<LoadOp>(ex.depth_stencil_load_op),
                static_cast<StoreOp>(ex.depth_stencil_store_op),
                static_cast<SampleCount>(ex.depth_stencil_sample_count)};
    }
    if (ex.has_resolve) {
        renderPassDesc->fColorResolveAttachment = {
                static_cast<TextureFormat>(ex.resolve_format),
                static_cast<LoadOp>(ex.resolve_load_op),
                static_cast<StoreOp>(ex.resolve_store_op),
                static_cast<SampleCount>(ex.resolve_sample_count)};
    }
    renderPassDesc->fSampleCount = static_cast<SampleCount>(ex.sample_count);
    renderPassDesc->fWriteSwizzle = SwizzleCtorAccessor::Make(ex.write_swizzle_key);
    renderPassDesc->fDstReadStrategy = static_cast<DstReadStrategy>(ex.dst_read_strategy);
    return true;
}

UniqueKey DawnCaps::makeComputePipelineKey(const ComputePipelineDesc& pipelineDesc) const {
    UniqueKey pipelineKey;
    static const skgpu::UniqueKey::Domain kComputePipelineDomain = UniqueKey::GenerateDomain();
    UniqueKey::Builder builder(&pipelineKey, kComputePipelineDomain, 1, "ComputePipeline");
    builder[0] = pipelineDesc.computeStep()->uniqueID();
    builder.finish();
    return pipelineKey;
}

ImmutableSamplerInfo DawnCaps::getImmutableSamplerInfo(const TextureInfo& textureInfo) const {
#if !defined(__EMSCRIPTEN__)
    const wgpu::YCbCrVkDescriptor& ycbcr =
            TextureInfoPriv::Get<DawnTextureInfo>(textureInfo).fYcbcrVkDescriptor;
    if (DawnDescriptorIsValid(ycbcr)) {
        return DawnDescriptorToImmutableSamplerInfo(ycbcr);
    }
#endif
    return {};
}

std::string DawnCaps::toString(const ImmutableSamplerInfo& immutableSamplerInfo) const {
#if defined(__EMSCRIPTEN__)
    return "";
#else
    ImmutableSamplerInfoData rsIn{immutableSamplerInfo.fNonFormatYcbcrConversionInfo,
                                  immutableSamplerInfo.fFormat};
    size_t len = skia_rs_graphite_dawn_format_immutable_sampler_info(rsIn, nullptr, 0);
    if (len == 0) {
        return "";
    }
    std::string out(len, '\0');
    skia_rs_graphite_dawn_format_immutable_sampler_info(
            rsIn, reinterpret_cast<uint8_t*>(out.data()), len);
    return out;
#endif
}

void DawnCaps::buildKeyForTexture(SkISize dimensions,
                                  const TextureInfo& info,
                                  ResourceType type,
                                  GraphiteResourceKey* key) const {
    const auto& dawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(info);
    SkASSERT(!dimensions.isEmpty());
    SkASSERT(dawnInfo.getViewFormat() != wgpu::TextureFormat::Undefined);

    DawnTextureInfoData rsInfo = to_rs_texture_info(dawnInfo);
    DawnTextureResourceKeyWords kw{};
    skia_rs_graphite_dawn_caps_build_texture_key(
            dimensions.width(), dimensions.height(), &rsInfo, &kw);
    GraphiteResourceKey::Builder builder(key, type, kw.count);
    for (uint16_t i = 0; i < kw.count; ++i) {
        builder[i] = kw.words[i];
    }
}

}  // namespace skgpu::graphite
