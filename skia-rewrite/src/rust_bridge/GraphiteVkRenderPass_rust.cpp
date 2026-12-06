/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for Graphite Vulkan RenderPass, Framebuffer, YCbCr
// with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/gpu/graphite/vk/VulkanGraphiteTypes.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "src/gpu/SwizzlePriv.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanCommandBuffer.h"
#include "src/gpu/graphite/vk/VulkanFramebuffer.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanRenderPass.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanTexture.h"
#include "src/gpu/graphite/vk/VulkanYcbcrConversion.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_graphite_vk_core.h"

#include <cstdint>
#include <string>
#include <type_traits>

namespace {

#ifndef SKIA_RS_U_template_class_H_uint64_t_anonymous_vk_to_u64_H_b32aa1
#define SKIA_RS_U_template_class_H_uint64_t_anonymous_vk_to_u64_H_b32aa1
template <typename H> inline uint64_t vk_to_u64(H h) {
    if constexpr (std::is_pointer_v<H>) { return reinterpret_cast<uintptr_t>(h); }
    else { return static_cast<uint64_t>(h); }
}
#endif
#ifndef SKIA_RS_U_template_class_H_H_anonymous_u64_to_vk_uint64_t_6a4072
#define SKIA_RS_U_template_class_H_H_anonymous_u64_to_vk_uint64_t_6a4072
template <typename H> inline H u64_to_vk(uint64_t v) {
    if constexpr (std::is_pointer_v<H>) { return reinterpret_cast<H>(static_cast<uintptr_t>(v)); }
    else { return static_cast<H>(v); }
}
#endif

#ifndef SKIA_RS_U_bool_anonymous_vk_check_result_cb_void_int32_t_c_d40754
#define SKIA_RS_U_bool_anonymous_vk_check_result_cb_void_int32_t_c_d40754
bool vk_check_result_cb(void* ctx, int32_t res, const char* op, bool logOnErr) {
    auto* sc = static_cast<const skgpu::graphite::VulkanSharedContext*>(ctx);
    VkResult vkRes = static_cast<VkResult>(res);
    if (logOnErr) {
        SkASSERT(VK_SUCCESS == vkRes || VK_ERROR_DEVICE_LOST == vkRes);
        VULKAN_LOG_IF_NOT_SUCCESS(sc, vkRes, "%s", op ? op : "");
    }
    return sc->checkVkResult(vkRes);
}
#endif

#ifndef SKIA_RS_U_struct_anonymous_GrVkCtx_c82ec8
#define SKIA_RS_U_struct_anonymous_GrVkCtx_c82ec8
struct GrVkCtx {
    SkiaRsVkDeviceCtx c;
    explicit GrVkCtx(const skgpu::graphite::VulkanSharedContext* sc)
            : c{&sc->interface()->fFunctions, sc->device(),
                const_cast<skgpu::graphite::VulkanSharedContext*>(sc), vk_check_result_cb} {}
    operator const SkiaRsVkDeviceCtx*() const { return &c; }
};
#endif

#ifndef SKIA_RS_U_AttachmentDescInfo_anonymous_to_rs_att_const_skg_660498
#define SKIA_RS_U_AttachmentDescInfo_anonymous_to_rs_att_const_skg_660498
AttachmentDescInfo to_rs_att(const skgpu::graphite::AttachmentDesc& a) {
    return {static_cast<uint8_t>(a.fFormat), static_cast<uint8_t>(a.fLoadOp),
            static_cast<uint8_t>(a.fStoreOp), static_cast<uint8_t>(a.fSampleCount)};
}
#endif

#ifndef SKIA_RS_U_skgpu_graphite_AttachmentDesc_anonymous_from_rs__a1b488
#define SKIA_RS_U_skgpu_graphite_AttachmentDesc_anonymous_from_rs__a1b488
skgpu::graphite::AttachmentDesc from_rs_att(const AttachmentDescInfo& a) {
    return {static_cast<skgpu::graphite::TextureFormat>(a.format),
            static_cast<skgpu::graphite::LoadOp>(a.load_op),
            static_cast<skgpu::graphite::StoreOp>(a.store_op),
            static_cast<skgpu::graphite::SampleCount>(a.sample_count)};
}
#endif

#ifndef SKIA_RS_U_RenderPassCoreDesc_anonymous_to_rs_rp_const_skgp_54e105
#define SKIA_RS_U_RenderPassCoreDesc_anonymous_to_rs_rp_const_skgp_54e105
RenderPassCoreDesc to_rs_rp(const skgpu::graphite::RenderPassDesc& rp) {
    return {to_rs_att(rp.fColorAttachment), to_rs_att(rp.fColorResolveAttachment),
            to_rs_att(rp.fDepthStencilAttachment), static_cast<uint8_t>(rp.fSampleCount),
            rp.fWriteSwizzle.asKey(), static_cast<uint8_t>(rp.fDstReadStrategy)};
}
#endif

#ifndef SKIA_RS_U_YcbcrConversionInfo_anonymous_to_rs_ycbcr_const__1ee7ff
#define SKIA_RS_U_YcbcrConversionInfo_anonymous_to_rs_ycbcr_const__1ee7ff
YcbcrConversionInfo to_rs_ycbcr(const skgpu::VulkanYcbcrConversionInfo& info) {
    return {static_cast<uint32_t>(info.format()),
            info.externalFormat(),
            static_cast<uint32_t>(info.model()),
            static_cast<uint32_t>(info.range()),
            static_cast<uint32_t>(info.xChromaOffset()),
            static_cast<uint32_t>(info.yChromaOffset()),
            static_cast<uint32_t>(info.chromaFilter()),
            static_cast<uint32_t>(info.forceExplicitReconstruction()),
            static_cast<uint32_t>(info.components().r),
            static_cast<uint32_t>(info.components().g),
            static_cast<uint32_t>(info.components().b),
            static_cast<uint32_t>(info.components().a),
            info.samplerFilterMustMatchChromaFilter(),
            info.supportsLinearFilter()};
}
#endif

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// VulkanRenderPass
// ============================================================================

uint32_t VulkanRenderPass::GetRenderPassKey(const RenderPassDesc& originalRenderPassDesc,
                                            bool compatibleForPipelineKey) {
    RenderPassCoreDesc rsDesc = to_rs_rp(originalRenderPassDesc);
    return skia_rs_graphite_vk_core_get_render_pass_key(&rsDesc, compatibleForPipelineKey);
}

void VulkanRenderPass::ExtractRenderPassDesc(uint32_t key,
                                             Swizzle writeSwizzle,
                                             DstReadStrategy dstReadStrategy,
                                             RenderPassDesc* renderPassDesc) {
    RenderPassCoreDesc rsOut{};
    skia_rs_graphite_vk_core_extract_render_pass_desc(
            key, writeSwizzle.asKey(), static_cast<uint8_t>(dstReadStrategy), &rsOut);
    *renderPassDesc = {};
    renderPassDesc->fColorAttachment = from_rs_att(rsOut.color);
    renderPassDesc->fColorResolveAttachment = from_rs_att(rsOut.resolve);
    renderPassDesc->fDepthStencilAttachment = from_rs_att(rsOut.depth_stencil);
    renderPassDesc->fSampleCount = static_cast<SampleCount>(rsOut.sample_count);
    renderPassDesc->fWriteSwizzle = writeSwizzle;
    renderPassDesc->fDstReadStrategy = dstReadStrategy;
}

sk_sp<VulkanRenderPass> VulkanRenderPass::Make(const VulkanSharedContext* context,
                                               const RenderPassDesc& renderPassDesc) {
    RenderPassCoreDesc rsDesc = to_rs_rp(renderPassDesc);
    uint64_t rawRp = 0;
    uint32_t granW = 0, granH = 0;
    if (!skia_rs_graphite_vk_core_create_render_pass(
                GrVkCtx(context),
                &rsDesc,
                context->vulkanCaps().supportsRasterizationOrderColorAttachmentAccess(),
                static_cast<uint8_t>(context->vulkanCaps().blendEquationSupport()),
                &rawRp,
                &granW,
                &granH)) {
        return nullptr;
    }
    return sk_sp<VulkanRenderPass>(
            new VulkanRenderPass(context, u64_to_vk<VkRenderPass>(rawRp), {granW, granH}));
}

VulkanRenderPass::VulkanRenderPass(const VulkanSharedContext* context,
                                   VkRenderPass renderPass,
                                   VkExtent2D granularity)
        : Resource(context, Ownership::kOwned, 0, "", false)
        , fSharedContext(context)
        , fRenderPass(renderPass)
        , fGranularity(granularity) {}

void VulkanRenderPass::freeGpuData() {
    skia_rs_graphite_vk_core_destroy_render_pass(GrVkCtx(fSharedContext), vk_to_u64(fRenderPass));
}

// ============================================================================
// VulkanFramebuffer
// ============================================================================

sk_sp<VulkanFramebuffer> VulkanFramebuffer::Make(const VulkanSharedContext* context,
                                                 const VkFramebufferCreateInfo& framebufferInfo,
                                                 const RenderPassDesc& renderPassDesc,
                                                 sk_sp<VulkanTexture> msaaTexture,
                                                 sk_sp<VulkanTexture> depthStencilTexture) {
    uint64_t rawFb = 0;
    if (!skia_rs_graphite_vk_core_create_framebuffer(GrVkCtx(context), &framebufferInfo, &rawFb)) {
        return nullptr;
    }
    return sk_sp<VulkanFramebuffer>(new VulkanFramebuffer(
            context,
            u64_to_vk<VkFramebuffer>(rawFb),
            {SkTo<int>(framebufferInfo.width), SkTo<int>(framebufferInfo.height)},
            std::move(msaaTexture),
            std::move(depthStencilTexture),
            RenderPassDescWillLoadMSAAFromResolve(renderPassDesc)));
}

VulkanFramebuffer::VulkanFramebuffer(const VulkanSharedContext* context,
                                     VkFramebuffer framebuffer,
                                     SkISize dimensions,
                                     sk_sp<VulkanTexture> msaaTexture,
                                     sk_sp<VulkanTexture> depthStencilTexture,
                                     bool loadMSAAFromResolve)
        : Resource(context, Ownership::kOwned, 0)
        , fFramebuffer(framebuffer)
        , fDimensions(dimensions)
        , fMsaaTexture(std::move(msaaTexture))
        , fDepthStencilTexture(std::move(depthStencilTexture))
        , fLoadMSAAFromResolve(loadMSAAFromResolve) {}

bool VulkanFramebuffer::compatible(const RenderPassDesc& renderPassDesc,
                                   const VulkanTexture* msaaTexture,
                                   const VulkanTexture* depthStencilTexture) {
    RenderPassCoreDesc rsDesc = to_rs_rp(renderPassDesc);
    return skia_rs_graphite_vk_core_framebuffer_is_compatible(
            fLoadMSAAFromResolve,
            &rsDesc,
            fMsaaTexture != nullptr,
            fMsaaTexture ? fMsaaTexture->uniqueID().asUInt() : 0,
            msaaTexture != nullptr,
            msaaTexture ? msaaTexture->uniqueID().asUInt() : 0,
            fDepthStencilTexture != nullptr,
            fDepthStencilTexture ? fDepthStencilTexture->uniqueID().asUInt() : 0,
            depthStencilTexture != nullptr,
            depthStencilTexture ? depthStencilTexture->uniqueID().asUInt() : 0);
}

void VulkanFramebuffer::freeGpuData() {
    auto* context = static_cast<const VulkanSharedContext*>(this->sharedContext());
    skia_rs_graphite_vk_core_destroy_framebuffer(GrVkCtx(context), vk_to_u64(fFramebuffer));
}

// ============================================================================
// VulkanYcbcrConversion
// ============================================================================

sk_sp<VulkanYcbcrConversion> VulkanYcbcrConversion::Make(
        const VulkanSharedContext* context, const VulkanYcbcrConversionInfo& conversionInfo) {
    if (!context->vulkanCaps().supportsYcbcrConversion()) {
        return nullptr;
    }
    VkSamplerYcbcrConversionCreateInfo ycbcrCreateInfo;
    std::optional<VkFilter> requiredSamplerFilter;
    conversionInfo.toVkSamplerYcbcrConversionCreateInfo(&ycbcrCreateInfo, &requiredSamplerFilter);

#ifdef SK_BUILD_FOR_ANDROID
    VkExternalFormatANDROID externalFormat;
    if (conversionInfo.hasExternalFormat()) {
        externalFormat.sType = VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID;
        externalFormat.pNext = nullptr;
        externalFormat.externalFormat = conversionInfo.externalFormat();
        ycbcrCreateInfo.pNext = &externalFormat;
    }
#endif

    uint64_t rawConv = 0;
    if (!skia_rs_graphite_vk_core_create_ycbcr_conversion(
                GrVkCtx(context), &ycbcrCreateInfo, &rawConv)) {
        return nullptr;
    }
    return sk_sp<VulkanYcbcrConversion>(new VulkanYcbcrConversion(
            context, u64_to_vk<VkSamplerYcbcrConversion>(rawConv), requiredSamplerFilter));
}

ImmutableSamplerInfo VulkanYcbcrConversion::ToImmutableSamplerInfo(
        const VulkanYcbcrConversionInfo& conversionInfo) {
    YcbcrConversionInfo rsIn = to_rs_ycbcr(conversionInfo);
    ImmutableSamplerInfoData rsOut{};
    skia_rs_graphite_vk_core_ycbcr_to_immutable_sampler_info(&rsIn, &rsOut);
    return {rsOut.non_format_ycbcr_conversion_info, rsOut.format};
}

VulkanYcbcrConversionInfo VulkanYcbcrConversion::FromImmutableSamplerInfo(
        ImmutableSamplerInfo info) {
    ImmutableSamplerInfoData rsIn{info.fNonFormatYcbcrConversionInfo, info.fFormat};
    YcbcrConversionInfo rsOut{};
    skia_rs_graphite_vk_core_ycbcr_from_immutable_sampler_info(rsIn, &rsOut);
    VkComponentMapping components = {
            static_cast<VkComponentSwizzle>(rsOut.component_r),
            static_cast<VkComponentSwizzle>(rsOut.component_g),
            static_cast<VkComponentSwizzle>(rsOut.component_b),
            static_cast<VkComponentSwizzle>(rsOut.component_a)};
    return VulkanYcbcrConversionInfo(
            static_cast<VkFormat>(rsOut.format),
            rsOut.external_format,
            static_cast<VkSamplerYcbcrModelConversion>(rsOut.model),
            static_cast<VkSamplerYcbcrRange>(rsOut.range),
            static_cast<VkChromaLocation>(rsOut.x_chroma_offset),
            static_cast<VkChromaLocation>(rsOut.y_chroma_offset),
            static_cast<VkFilter>(rsOut.chroma_filter),
            static_cast<VkBool32>(rsOut.force_explicit_reconstruction),
            components,
            rsOut.sampler_filter_must_match_chroma_filter,
            rsOut.supports_linear_filter);
}

std::string VulkanYcbcrConversion::InfoToString(const VulkanYcbcrConversionInfo& info) {
    YcbcrConversionInfo rsIn = to_rs_ycbcr(info);
    size_t len = skia_rs_graphite_vk_core_ycbcr_info_to_string(&rsIn, nullptr, 0);
    std::string result(len, '\0');
    if (len > 0) {
        skia_rs_graphite_vk_core_ycbcr_info_to_string(
                &rsIn, reinterpret_cast<uint8_t*>(result.data()), len);
    }
    return result;
}

VulkanYcbcrConversion::VulkanYcbcrConversion(const VulkanSharedContext* context,
                                             VkSamplerYcbcrConversion ycbcrConversion,
                                             std::optional<VkFilter> requiredFilter)
        : Resource(context, Ownership::kOwned, 0, "", false)
        , fYcbcrConversion(ycbcrConversion)
        , fRequiredFilter(requiredFilter) {}

void VulkanYcbcrConversion::freeGpuData() {
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    skia_rs_graphite_vk_core_destroy_ycbcr_conversion(GrVkCtx(sc), vk_to_u64(fYcbcrConversion));
}

}  // namespace skgpu::graphite
