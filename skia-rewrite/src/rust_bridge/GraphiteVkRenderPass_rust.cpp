/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.25 C++/Rust FFI bridge (Graphite Vulkan RenderPass, Framebuffer, YCbCr):
// Replaces 3 C++ files under `src/gpu/graphite/vk/`:
//   VulkanRenderPass.cpp
//   VulkanFramebuffer.cpp
//   VulkanYcbcrConversion.cpp

#include "include/gpu/graphite/vk/VulkanGraphiteTypes.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "include/private/SkTArray.h"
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

#include <cstdint>
#include <string>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<int>(skgpu::graphite::LoadOp::kLoad) ==
              static_cast<int>(VK_ATTACHMENT_LOAD_OP_LOAD));
static_assert(static_cast<int>(skgpu::graphite::LoadOp::kClear) ==
              static_cast<int>(VK_ATTACHMENT_LOAD_OP_CLEAR));
static_assert(static_cast<int>(skgpu::graphite::LoadOp::kDiscard) ==
              static_cast<int>(VK_ATTACHMENT_LOAD_OP_DONT_CARE));
static_assert(static_cast<int>(skgpu::graphite::StoreOp::kStore) ==
              static_cast<int>(VK_ATTACHMENT_STORE_OP_STORE));
static_assert(static_cast<int>(skgpu::graphite::StoreOp::kDiscard) ==
              static_cast<int>(VK_ATTACHMENT_STORE_OP_DONT_CARE));
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::BlendEquationSupport::kBasic) == 0);
static_assert(
        static_cast<uint8_t>(skgpu::graphite::Caps::BlendEquationSupport::kAdvancedNoncoherent) ==
        1);
static_assert(
        static_cast<uint8_t>(skgpu::graphite::Caps::BlendEquationSupport::kAdvancedCoherent) == 2);

namespace {

struct RsAttachmentDescInfo {
    uint8_t format;
    uint8_t load_op;
    uint8_t store_op;
    uint8_t sample_count;
};

struct RsRenderPassCoreDesc {
    RsAttachmentDescInfo color;
    RsAttachmentDescInfo resolve;
    RsAttachmentDescInfo depth_stencil;
    uint8_t sample_count;
    uint16_t write_swizzle_key;
    uint8_t dst_read_strategy;
};

struct RsVkAttachmentDescPlan {
    uint32_t format;
    uint32_t samples;
    uint32_t load_op;
    uint32_t store_op;
    uint32_t stencil_load_op;
    uint32_t stencil_store_op;
    uint32_t initial_layout;
    uint32_t final_layout;
};

struct RsVkAttachmentRefPlan {
    uint32_t attachment;
    uint32_t layout;
    uint32_t aspect_mask;
};

struct RsVkSubpassDependencyPlan {
    uint32_t src_subpass;
    uint32_t dst_subpass;
    uint32_t src_stage_mask;
    uint32_t dst_stage_mask;
    uint32_t src_access_mask;
    uint32_t dst_access_mask;
    uint32_t dependency_flags;
};

struct RsVulkanRenderPassPlan {
    bool use_render_pass_2;
    bool need_load_msaa_from_resolve;
    uint32_t msrtss_rasterization_samples;
    uint32_t subpass_flags;
    uint32_t ds_resolve_depth_mode;
    uint32_t ds_resolve_stencil_mode;

    uint32_t attachment_count;
    RsVkAttachmentDescPlan attachments[3];

    RsVkAttachmentRefPlan color_ref;
    RsVkAttachmentRefPlan resolve_ref;
    RsVkAttachmentRefPlan resolve_load_input_ref;
    RsVkAttachmentRefPlan depth_stencil_ref;

    uint32_t dependency_count;
    RsVkSubpassDependencyPlan dependencies[2];
};

struct RsYcbcrConversionInfo {
    uint32_t format;
    uint64_t external_format;
    uint32_t model;
    uint32_t range;
    uint32_t x_chroma_offset;
    uint32_t y_chroma_offset;
    uint32_t chroma_filter;
    uint32_t force_explicit_reconstruction;
    uint32_t component_r;
    uint32_t component_g;
    uint32_t component_b;
    uint32_t component_a;
    bool sampler_filter_must_match_chroma_filter;
    bool supports_linear_filter;
};

struct RsImmutableSamplerInfoData {
    uint32_t non_format_ycbcr_conversion_info;
    uint64_t format;
};

extern "C" {
uint32_t skia_rs_graphite_vk_core_get_render_pass_key(const RsRenderPassCoreDesc* desc,
                                                      bool compatible_for_pipeline_key);
void skia_rs_graphite_vk_core_extract_render_pass_desc(uint32_t key,
                                                       uint16_t write_swizzle_key,
                                                       uint8_t dst_read_strategy,
                                                       RsRenderPassCoreDesc* out_desc);
void skia_rs_graphite_vk_core_plan_render_pass(const RsRenderPassCoreDesc* desc,
                                               bool supports_roaa,
                                               uint8_t blend_eq_support,
                                               RsVulkanRenderPassPlan* out_plan);
bool skia_rs_graphite_vk_core_framebuffer_is_compatible(bool stored_load_msaa_from_resolve,
                                                        const RsRenderPassCoreDesc* desc,
                                                        bool has_stored_msaa,
                                                        uint32_t stored_msaa_uid,
                                                        bool has_query_msaa,
                                                        uint32_t query_msaa_uid,
                                                        bool has_stored_ds,
                                                        uint32_t stored_ds_uid,
                                                        bool has_query_ds,
                                                        uint32_t query_ds_uid);
void skia_rs_graphite_vk_core_ycbcr_to_immutable_sampler_info(
        const RsYcbcrConversionInfo* info, RsImmutableSamplerInfoData* out_info);
void skia_rs_graphite_vk_core_ycbcr_from_immutable_sampler_info(
        RsImmutableSamplerInfoData info, RsYcbcrConversionInfo* out_info);
size_t skia_rs_graphite_vk_core_ycbcr_info_to_string(const RsYcbcrConversionInfo* info,
                                                     uint8_t* out_buf,
                                                     size_t out_cap);
}  // extern "C"

RsAttachmentDescInfo to_rs_attachment(const skgpu::graphite::AttachmentDesc& a) {
    return RsAttachmentDescInfo{
            static_cast<uint8_t>(a.fFormat),
            static_cast<uint8_t>(a.fLoadOp),
            static_cast<uint8_t>(a.fStoreOp),
            static_cast<uint8_t>(a.fSampleCount),
    };
}

skgpu::graphite::AttachmentDesc from_rs_attachment(const RsAttachmentDescInfo& a) {
    return skgpu::graphite::AttachmentDesc{
            static_cast<skgpu::graphite::TextureFormat>(a.format),
            static_cast<skgpu::graphite::LoadOp>(a.load_op),
            static_cast<skgpu::graphite::StoreOp>(a.store_op),
            static_cast<skgpu::graphite::SampleCount>(a.sample_count),
    };
}

RsRenderPassCoreDesc to_rs_rp(const skgpu::graphite::RenderPassDesc& rp) {
    return RsRenderPassCoreDesc{
            to_rs_attachment(rp.fColorAttachment),
            to_rs_attachment(rp.fColorResolveAttachment),
            to_rs_attachment(rp.fDepthStencilAttachment),
            static_cast<uint8_t>(rp.fSampleCount),
            rp.fWriteSwizzle.asKey(),
            static_cast<uint8_t>(rp.fDstReadStrategy),
    };
}

RsYcbcrConversionInfo to_rs_ycbcr(const skgpu::VulkanYcbcrConversionInfo& info) {
    return RsYcbcrConversionInfo{
            static_cast<uint32_t>(info.format()),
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
            info.supportsLinearFilter(),
    };
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// VulkanRenderPass (`VulkanRenderPass.cpp`)
// ============================================================================

uint32_t VulkanRenderPass::GetRenderPassKey(const RenderPassDesc& originalRenderPassDesc,
                                            bool compatibleForPipelineKey) {
    RsRenderPassCoreDesc rsDesc = to_rs_rp(originalRenderPassDesc);
    return skia_rs_graphite_vk_core_get_render_pass_key(&rsDesc, compatibleForPipelineKey);
}

void VulkanRenderPass::ExtractRenderPassDesc(uint32_t key,
                                             Swizzle writeSwizzle,
                                             DstReadStrategy dstReadStrategy,
                                             RenderPassDesc* renderPassDesc) {
    RsRenderPassCoreDesc rsOut{};
    skia_rs_graphite_vk_core_extract_render_pass_desc(
            key, writeSwizzle.asKey(), static_cast<uint8_t>(dstReadStrategy), &rsOut);

    *renderPassDesc = {};
    renderPassDesc->fColorAttachment = from_rs_attachment(rsOut.color);
    renderPassDesc->fColorResolveAttachment = from_rs_attachment(rsOut.resolve);
    renderPassDesc->fDepthStencilAttachment = from_rs_attachment(rsOut.depth_stencil);
    renderPassDesc->fSampleCount = static_cast<SampleCount>(rsOut.sample_count);
    renderPassDesc->fWriteSwizzle = writeSwizzle;
    renderPassDesc->fDstReadStrategy = dstReadStrategy;
}

sk_sp<VulkanRenderPass> VulkanRenderPass::Make(const VulkanSharedContext* context,
                                               const RenderPassDesc& renderPassDesc) {
    RsRenderPassCoreDesc rsDesc = to_rs_rp(renderPassDesc);
    RsVulkanRenderPassPlan plan{};
    skia_rs_graphite_vk_core_plan_render_pass(
            &rsDesc,
            context->vulkanCaps().supportsRasterizationOrderColorAttachmentAccess(),
            static_cast<uint8_t>(context->vulkanCaps().blendEquationSupport()),
            &plan);

    VkResult result;
    VkRenderPass renderPass = VK_NULL_HANDLE;

    if (plan.use_render_pass_2) {
        SkASSERT(renderPassDesc.fColorResolveAttachment.fFormat == TextureFormat::kUnsupported);
        SkASSERT(!plan.need_load_msaa_from_resolve);
        SkASSERT(renderPassDesc.fDepthStencilAttachment.fStoreOp == StoreOp::kDiscard);

        skia_private::STArray<3, VkAttachmentDescription2> attachmentDescs;
        for (uint32_t i = 0; i < plan.attachment_count; ++i) {
            const RsVkAttachmentDescPlan& src = plan.attachments[i];
            VkAttachmentDescription2& dst = attachmentDescs.push_back();
            dst = {};
            dst.sType = VK_STRUCTURE_TYPE_ATTACHMENT_DESCRIPTION_2;
            dst.format = static_cast<VkFormat>(src.format);
            dst.samples = static_cast<VkSampleCountFlagBits>(src.samples);
            dst.loadOp = static_cast<VkAttachmentLoadOp>(src.load_op);
            dst.storeOp = static_cast<VkAttachmentStoreOp>(src.store_op);
            dst.stencilLoadOp = static_cast<VkAttachmentLoadOp>(src.stencil_load_op);
            dst.stencilStoreOp = static_cast<VkAttachmentStoreOp>(src.stencil_store_op);
            dst.initialLayout = static_cast<VkImageLayout>(src.initial_layout);
            dst.finalLayout = static_cast<VkImageLayout>(src.final_layout);
        }

        auto makeRef2 = [](const RsVkAttachmentRefPlan& r) {
            VkAttachmentReference2 out = {};
            out.sType = VK_STRUCTURE_TYPE_ATTACHMENT_REFERENCE_2;
            out.attachment = r.attachment;
            out.layout = static_cast<VkImageLayout>(r.layout);
            out.aspectMask = r.aspect_mask;
            return out;
        };

        VkAttachmentReference2 colorRef = makeRef2(plan.color_ref);
        VkAttachmentReference2 resolveRef = makeRef2(plan.resolve_ref);
        VkAttachmentReference2 depthStencilRef = makeRef2(plan.depth_stencil_ref);

        VkSubpassDescription2 mainSubpassDesc = {};
        mainSubpassDesc.sType = VK_STRUCTURE_TYPE_SUBPASS_DESCRIPTION_2;
        mainSubpassDesc.flags = plan.subpass_flags;
        mainSubpassDesc.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS;
        mainSubpassDesc.inputAttachmentCount = 1;
        mainSubpassDesc.pInputAttachments = &colorRef;
        mainSubpassDesc.colorAttachmentCount = 1;
        mainSubpassDesc.pColorAttachments = &colorRef;
        mainSubpassDesc.pResolveAttachments = &resolveRef;
        mainSubpassDesc.pDepthStencilAttachment = &depthStencilRef;

        VkMultisampledRenderToSingleSampledInfoEXT msrtss = {};
        msrtss.sType = VK_STRUCTURE_TYPE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_INFO_EXT;
        msrtss.multisampledRenderToSingleSampledEnable = VK_TRUE;
        msrtss.rasterizationSamples =
                static_cast<VkSampleCountFlagBits>(plan.msrtss_rasterization_samples);
        AddToPNextChain(&mainSubpassDesc, &msrtss);

        VkSubpassDescriptionDepthStencilResolve dsResolve = {};
        dsResolve.sType = VK_STRUCTURE_TYPE_SUBPASS_DESCRIPTION_DEPTH_STENCIL_RESOLVE;
        dsResolve.depthResolveMode = static_cast<VkResolveModeFlagBits>(plan.ds_resolve_depth_mode);
        dsResolve.stencilResolveMode =
                static_cast<VkResolveModeFlagBits>(plan.ds_resolve_stencil_mode);
        AddToPNextChain(&mainSubpassDesc, &dsResolve);

        skia_private::STArray<2, VkSubpassDependency2> dependencies;
        for (uint32_t i = 0; i < plan.dependency_count; ++i) {
            const RsVkSubpassDependencyPlan& src = plan.dependencies[i];
            VkSubpassDependency2& dst = dependencies.push_back();
            dst = {};
            dst.sType = VK_STRUCTURE_TYPE_SUBPASS_DEPENDENCY_2;
            dst.srcSubpass = src.src_subpass;
            dst.dstSubpass = src.dst_subpass;
            dst.srcStageMask = src.src_stage_mask;
            dst.dstStageMask = src.dst_stage_mask;
            dst.srcAccessMask = src.src_access_mask;
            dst.dstAccessMask = src.dst_access_mask;
            dst.dependencyFlags = src.dependency_flags;
        }

        VkRenderPassCreateInfo2 renderPassInfo = {};
        renderPassInfo.sType = VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO_2;
        renderPassInfo.subpassCount = 1;
        renderPassInfo.pSubpasses = &mainSubpassDesc;
        renderPassInfo.dependencyCount = dependencies.size();
        renderPassInfo.pDependencies = dependencies.data();
        renderPassInfo.attachmentCount = attachmentDescs.size();
        renderPassInfo.pAttachments = attachmentDescs.data();

        VULKAN_CALL_RESULT(
                context,
                result,
                CreateRenderPass2(context->device(), &renderPassInfo, nullptr, &renderPass));
    } else {
        skia_private::STArray<3, VkAttachmentDescription> attachmentDescs;
        for (uint32_t i = 0; i < plan.attachment_count; ++i) {
            const RsVkAttachmentDescPlan& src = plan.attachments[i];
            VkAttachmentDescription& dst = attachmentDescs.push_back();
            dst = {};
            dst.format = static_cast<VkFormat>(src.format);
            dst.samples = static_cast<VkSampleCountFlagBits>(src.samples);
            dst.loadOp = static_cast<VkAttachmentLoadOp>(src.load_op);
            dst.storeOp = static_cast<VkAttachmentStoreOp>(src.store_op);
            dst.stencilLoadOp = static_cast<VkAttachmentLoadOp>(src.stencil_load_op);
            dst.stencilStoreOp = static_cast<VkAttachmentStoreOp>(src.stencil_store_op);
            dst.initialLayout = static_cast<VkImageLayout>(src.initial_layout);
            dst.finalLayout = static_cast<VkImageLayout>(src.final_layout);
        }

        auto makeRef1 = [](const RsVkAttachmentRefPlan& r) {
            return VkAttachmentReference{r.attachment, static_cast<VkImageLayout>(r.layout)};
        };

        VkAttachmentReference colorRef = makeRef1(plan.color_ref);
        VkAttachmentReference resolveRef = makeRef1(plan.resolve_ref);
        VkAttachmentReference resolveLoadInputRef = makeRef1(plan.resolve_load_input_ref);
        VkAttachmentReference depthStencilRef = makeRef1(plan.depth_stencil_ref);

        skia_private::STArray<2, VkSubpassDescription> subpassDescs;
        if (plan.need_load_msaa_from_resolve) {
            VkSubpassDescription& loadSubpassDesc = subpassDescs.push_back();
            loadSubpassDesc = {};
            loadSubpassDesc.flags = plan.subpass_flags;
            loadSubpassDesc.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS;
            loadSubpassDesc.inputAttachmentCount = 1;
            loadSubpassDesc.pInputAttachments = &resolveLoadInputRef;
            loadSubpassDesc.colorAttachmentCount = 1;
            loadSubpassDesc.pColorAttachments = &colorRef;
        }

        VkSubpassDescription& mainSubpassDesc = subpassDescs.push_back();
        mainSubpassDesc = {};
        mainSubpassDesc.flags = plan.subpass_flags;
        mainSubpassDesc.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS;
        mainSubpassDesc.inputAttachmentCount = 1;
        mainSubpassDesc.pInputAttachments = &colorRef;
        mainSubpassDesc.colorAttachmentCount = 1;
        mainSubpassDesc.pColorAttachments = &colorRef;
        mainSubpassDesc.pResolveAttachments = &resolveRef;
        mainSubpassDesc.pDepthStencilAttachment = &depthStencilRef;

        skia_private::STArray<2, VkSubpassDependency> dependencies;
        for (uint32_t i = 0; i < plan.dependency_count; ++i) {
            const RsVkSubpassDependencyPlan& src = plan.dependencies[i];
            VkSubpassDependency& dst = dependencies.push_back();
            dst = {};
            dst.srcSubpass = src.src_subpass;
            dst.dstSubpass = src.dst_subpass;
            dst.srcStageMask = src.src_stage_mask;
            dst.dstStageMask = src.dst_stage_mask;
            dst.srcAccessMask = src.src_access_mask;
            dst.dstAccessMask = src.dst_access_mask;
            dst.dependencyFlags = src.dependency_flags;
        }

        VkRenderPassCreateInfo renderPassInfo = {};
        renderPassInfo.sType = VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO;
        renderPassInfo.subpassCount = subpassDescs.size();
        renderPassInfo.pSubpasses = subpassDescs.begin();
        renderPassInfo.dependencyCount = dependencies.size();
        renderPassInfo.pDependencies = dependencies.data();
        renderPassInfo.attachmentCount = attachmentDescs.size();
        renderPassInfo.pAttachments = attachmentDescs.data();

        VULKAN_CALL_RESULT(
                context,
                result,
                CreateRenderPass(context->device(), &renderPassInfo, nullptr, &renderPass));
    }

    if (result != VK_SUCCESS) {
        return nullptr;
    }

    VkExtent2D granularity;
    VULKAN_CALL(context->interface(),
                GetRenderAreaGranularity(context->device(), renderPass, &granularity));
    return sk_sp<VulkanRenderPass>(new VulkanRenderPass(context, renderPass, granularity));
}

VulkanRenderPass::VulkanRenderPass(const VulkanSharedContext* context,
                                   VkRenderPass renderPass,
                                   VkExtent2D granularity)
        : Resource(context,
                   Ownership::kOwned,
                   /*gpuMemorySize=*/0,
                   /*label=*/"",
                   /*reusableRequiresPurgeable=*/false)
        , fSharedContext(context)
        , fRenderPass(renderPass)
        , fGranularity(granularity) {}

void VulkanRenderPass::freeGpuData() {
    VULKAN_CALL(fSharedContext->interface(),
                DestroyRenderPass(fSharedContext->device(), fRenderPass, nullptr));
}

// ============================================================================
// VulkanFramebuffer (`VulkanFramebuffer.cpp`)
// ============================================================================

sk_sp<VulkanFramebuffer> VulkanFramebuffer::Make(const VulkanSharedContext* context,
                                                 const VkFramebufferCreateInfo& framebufferInfo,
                                                 const RenderPassDesc& renderPassDesc,
                                                 sk_sp<VulkanTexture> msaaTexture,
                                                 sk_sp<VulkanTexture> depthStencilTexture) {
    SkASSERT(!msaaTexture ||
             (msaaTexture->dimensions().width() >= SkTo<int>(framebufferInfo.width) &&
              msaaTexture->dimensions().height() >= SkTo<int>(framebufferInfo.height)));
    SkASSERT(!depthStencilTexture ||
             (depthStencilTexture->dimensions().width() >= SkTo<int>(framebufferInfo.width) &&
              depthStencilTexture->dimensions().height() >= SkTo<int>(framebufferInfo.height)));

    VkFramebuffer framebuffer;
    VkResult result;
    VULKAN_CALL_RESULT(
            context,
            result,
            CreateFramebuffer(context->device(), &framebufferInfo, nullptr, &framebuffer));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    bool loadMSAAFromResolve = RenderPassDescWillLoadMSAAFromResolve(renderPassDesc);

    return sk_sp<VulkanFramebuffer>(new VulkanFramebuffer(
            context,
            framebuffer,
            {SkTo<int>(framebufferInfo.width), SkTo<int>(framebufferInfo.height)},
            std::move(msaaTexture),
            std::move(depthStencilTexture),
            loadMSAAFromResolve));
}

VulkanFramebuffer::VulkanFramebuffer(const VulkanSharedContext* context,
                                     VkFramebuffer framebuffer,
                                     SkISize dimensions,
                                     sk_sp<VulkanTexture> msaaTexture,
                                     sk_sp<VulkanTexture> depthStencilTexture,
                                     bool loadMSAAFromResolve)
        : Resource(context, Ownership::kOwned, /*gpuMemorySize=*/0)
        , fFramebuffer(framebuffer)
        , fDimensions(dimensions)
        , fMsaaTexture(std::move(msaaTexture))
        , fDepthStencilTexture(std::move(depthStencilTexture))
        , fLoadMSAAFromResolve(loadMSAAFromResolve) {}

bool VulkanFramebuffer::compatible(const RenderPassDesc& renderPassDesc,
                                   const VulkanTexture* msaaTexture,
                                   const VulkanTexture* depthStencilTexture) {
    RsRenderPassCoreDesc rsDesc = to_rs_rp(renderPassDesc);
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
    auto context = static_cast<const VulkanSharedContext*>(this->sharedContext());
    VULKAN_CALL(context->interface(), DestroyFramebuffer(context->device(), fFramebuffer, nullptr));
}

// ============================================================================
// VulkanYcbcrConversion (`VulkanYcbcrConversion.cpp`)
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
        SkASSERT(conversionInfo.fFormat == VK_FORMAT_UNDEFINED);
        externalFormat.sType = VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID;
        externalFormat.pNext = nullptr;
        externalFormat.externalFormat = conversionInfo.externalFormat();
        SkASSERT(ycbcrCreateInfo.pNext == nullptr);
        ycbcrCreateInfo.pNext = &externalFormat;
    }
#else
    SkASSERT(!conversionInfo.hasExternalFormat());
#endif

    if (!conversionInfo.hasExternalFormat()) {
        SkASSERT(conversionInfo.format() != VK_FORMAT_UNDEFINED);
    }

    VkSamplerYcbcrConversion conversion;
    VkResult result;
    VULKAN_CALL_RESULT(context,
                       result,
                       CreateSamplerYcbcrConversion(
                               context->device(), &ycbcrCreateInfo, nullptr, &conversion));
    if (result != VK_SUCCESS) {
        return nullptr;
    }
    return sk_sp<VulkanYcbcrConversion>(
            new VulkanYcbcrConversion(context, conversion, requiredSamplerFilter));
}

ImmutableSamplerInfo VulkanYcbcrConversion::ToImmutableSamplerInfo(
        const VulkanYcbcrConversionInfo& conversionInfo) {
    SkASSERT(conversionInfo.isValid());
    RsYcbcrConversionInfo rsIn = to_rs_ycbcr(conversionInfo);
    RsImmutableSamplerInfoData rsOut{};
    skia_rs_graphite_vk_core_ycbcr_to_immutable_sampler_info(&rsIn, &rsOut);

    ImmutableSamplerInfo info;
    info.fNonFormatYcbcrConversionInfo = rsOut.non_format_ycbcr_conversion_info;
    info.fFormat = rsOut.format;
    SkASSERT(info.fNonFormatYcbcrConversionInfo >> SamplerDesc::kMaxNumConversionInfoBits == 0);
    return info;
}

VulkanYcbcrConversionInfo VulkanYcbcrConversion::FromImmutableSamplerInfo(
        ImmutableSamplerInfo info) {
    RsImmutableSamplerInfoData rsIn{info.fNonFormatYcbcrConversionInfo, info.fFormat};
    RsYcbcrConversionInfo rsOut{};
    skia_rs_graphite_vk_core_ycbcr_from_immutable_sampler_info(rsIn, &rsOut);

    VkComponentMapping components = {
            static_cast<VkComponentSwizzle>(rsOut.component_r),
            static_cast<VkComponentSwizzle>(rsOut.component_g),
            static_cast<VkComponentSwizzle>(rsOut.component_b),
            static_cast<VkComponentSwizzle>(rsOut.component_a),
    };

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
    RsYcbcrConversionInfo rsIn = to_rs_ycbcr(info);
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
        : Resource(context,
                   Ownership::kOwned,
                   /*gpuMemorySize=*/0,
                   /*label=*/"",
                   /*reusableRequiresPurgeable=*/false)
        , fYcbcrConversion(ycbcrConversion)
        , fRequiredFilter(requiredFilter) {}

void VulkanYcbcrConversion::freeGpuData() {
    auto sharedContext = static_cast<const VulkanSharedContext*>(this->sharedContext());
    SkASSERT(fYcbcrConversion != VK_NULL_HANDLE);
    VULKAN_CALL(sharedContext->interface(),
                DestroySamplerYcbcrConversion(sharedContext->device(), fYcbcrConversion, nullptr));
}

}  // namespace skgpu::graphite
