/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for VulkanQueueManager and VulkanResourceProvider
// with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/core/SkSpan.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/vk/VulkanGraphiteTypes.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "src/gpu/graphite/ComputePipeline.h"
#include "src/gpu/graphite/GpuWorkSubmission.h"
#include "src/gpu/graphite/GraphicsPipeline.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Sampler.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/buffer/Buffer.h"
#include "src/gpu/graphite/layout/StorageContext.h"
#include "src/gpu/graphite/vk/VulkanBuffer.h"
#include "src/gpu/graphite/vk/VulkanCommandBuffer.h"
#include "src/gpu/graphite/vk/VulkanComputePipeline.h"
#include "src/gpu/graphite/vk/VulkanDescriptorPool.h"
#include "src/gpu/graphite/vk/VulkanDescriptorSet.h"
#include "src/gpu/graphite/vk/VulkanFramebuffer.h"
#include "src/gpu/graphite/vk/VulkanGraphicsPipeline.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanQueueManager.h"
#include "src/gpu/graphite/vk/VulkanRenderPass.h"
#include "src/gpu/graphite/vk/VulkanResourceProvider.h"
#include "src/gpu/graphite/vk/VulkanSampler.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanTexture.h"
#include "src/gpu/graphite/vk/VulkanYcbcrConversion.h"
#include "src/gpu/vk/VulkanMemory.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_graphite_vk_exec.h"

#ifdef SK_BUILD_FOR_ANDROID
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include <android/hardware_buffer.h>
#endif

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

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// VulkanQueueManager
// ============================================================================

VulkanQueueManager::VulkanQueueManager(VkQueue queue, const SharedContext* sharedContext)
        : QueueManager(sharedContext), fQueue(queue) {}

const VulkanSharedContext* VulkanQueueManager::vkSharedContext() const {
    return static_cast<const VulkanSharedContext*>(fSharedContext);
}

std::unique_ptr<CommandBuffer> VulkanQueueManager::getNewCommandBuffer(
        ResourceProvider* resourceProvider, Protected isProtected) {
    return VulkanCommandBuffer::Make(
            this->vkSharedContext(), static_cast<VulkanResourceProvider*>(resourceProvider),
            isProtected);
}

class VulkanWorkSubmission final : public GpuWorkSubmission {
public:
    VulkanWorkSubmission(std::unique_ptr<CommandBuffer> cmdBuffer,
                         std::unique_ptr<CommandBuffer> protectedCmdBuffer,
                         QueueManager* queueManager)
            : GpuWorkSubmission(std::move(cmdBuffer), std::move(protectedCmdBuffer), queueManager) {}
    VulkanWorkSubmission(std::unique_ptr<CommandBuffer> cmdBuffer, QueueManager* queueManager)
            : GpuWorkSubmission(std::move(cmdBuffer), queueManager) {}
    ~VulkanWorkSubmission() override {}

private:
    bool onIsFinished(const SharedContext*) override {
        bool hasU = this->commandBuffer() != nullptr;
        bool doneU = hasU ? static_cast<VulkanCommandBuffer*>(this->commandBuffer())->isFinished()
                          : true;
        if (!skia_rs_graphite_vk_exec_work_submission_is_finished(hasU, doneU, false, true)) {
            return false;
        }
        bool hasP = this->protectedCommandBuffer() != nullptr;
        bool doneP = hasP ? static_cast<VulkanCommandBuffer*>(
                                    this->protectedCommandBuffer())->isFinished()
                          : true;
        return skia_rs_graphite_vk_exec_work_submission_is_finished(hasU, doneU, hasP, doneP);
    }

    void onWaitUntilFinished(const SharedContext*) override {
        if (this->commandBuffer()) {
            static_cast<VulkanCommandBuffer*>(this->commandBuffer())->waitUntilFinished();
        }
        if (this->protectedCommandBuffer()) {
            static_cast<VulkanCommandBuffer*>(this->protectedCommandBuffer())->waitUntilFinished();
        }
    }
};

QueueManager::OutstandingSubmission VulkanQueueManager::onSubmitToGpu(
        const SubmitInfo& submitInfo) {
    FfiQueueSubmissionPlan plan{};
    if (!skia_rs_graphite_vk_exec_plan_queue_submission(
                fCurrentCommandBuffer != nullptr,
                fCurrentProtectedCommandBuffer != nullptr, &plan)) {
        return nullptr;
    }
    auto fail = [this]() { fCurrentCommandBuffer.reset(); fCurrentProtectedCommandBuffer.reset(); };
    if (plan.submit_unprotected &&
        !static_cast<VulkanCommandBuffer*>(fCurrentCommandBuffer.get())
                 ->submit(fQueue, submitInfo, plan.unprotected_include_fence)) {
        fail();
        return nullptr;
    }
    if (plan.submit_protected &&
        !static_cast<VulkanCommandBuffer*>(fCurrentProtectedCommandBuffer.get())
                 ->submit(fQueue, submitInfo, plan.protected_include_fence)) {
        fail();
        return nullptr;
    }
    return std::make_unique<VulkanWorkSubmission>(
            std::move(fCurrentCommandBuffer), std::move(fCurrentProtectedCommandBuffer), this);
}

// ============================================================================
// VulkanResourceProvider
// ============================================================================

namespace {

GraphiteResourceKey build_desc_set_key(const SkSpan<const DescriptorData>& requestedDescriptors) {
    static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();
    skia_private::TArray<uint32_t> keyData(requestedDescriptors.size() + 1);
    keyData.push_back(requestedDescriptors.size());
    for (const DescriptorData& desc : requestedDescriptors) {
        uint32_t packed = 0;
        SkAssertResult(skia_rs_graphite_vk_exec_pack_descriptor_key_word(
                static_cast<uint8_t>(desc.fType),
                static_cast<uint8_t>(desc.fPipelineStageFlags.value()),
                desc.fBindingIndex, desc.fCount, &packed));
        keyData.push_back(packed);
        if (desc.fImmutableSampler) {
            auto* sampler = static_cast<const VulkanSampler*>(desc.fImmutableSampler);
            keyData.push_back_n(sampler->samplerDesc().asSpan().size(),
                                sampler->samplerDesc().asSpan().data());
        }
    }
    GraphiteResourceKey key;
    GraphiteResourceKey::Builder builder(&key, kType, SkTo<uint16_t>(keyData.size()));
    for (int i = 0; i < keyData.size(); ++i) { builder[i] = keyData[i]; }
    builder.finish();
    return key;
}

sk_sp<VulkanDescriptorSet> add_new_desc_set_to_cache(const VulkanSharedContext* context,
                                                     const sk_sp<VulkanDescriptorPool>& pool,
                                                     const GraphiteResourceKey& key,
                                                     ResourceCache* cache) {
    auto descSet = VulkanDescriptorSet::Make(context, pool);
    if (!descSet) { return nullptr; }
    cache->insertResource(descSet.get(), key, Budgeted::kYes, Shareable::kNo);
    return descSet;
}

}  // namespace

VulkanResourceProvider::VulkanResourceProvider(SharedContext* sharedContext,
                                               SingleOwner* singleOwner,
                                               uint32_t recorderID,
                                               size_t resourceBudget)
        : ResourceProvider(sharedContext, singleOwner, recorderID, resourceBudget)
        , fMockPipelineLayout(u64_to_vk<VkPipelineLayout>(
                  skia_rs_graphite_vk_exec_create_mock_pipeline_layout(
                          GrVkCtx(static_cast<const VulkanSharedContext*>(sharedContext)),
                          kIntrinsicConstantSize, kIntrinsicConstantStageFlags))) {}

VulkanResourceProvider::~VulkanResourceProvider() {
    if (fMockPipelineLayout) {
        skia_rs_graphite_vk_exec_destroy_pipeline_layout(
                GrVkCtx(this->vulkanSharedContext()), vk_to_u64(fMockPipelineLayout));
    }
}

const VulkanSharedContext* VulkanResourceProvider::vulkanSharedContext() const {
    return static_cast<const VulkanSharedContext*>(fSharedContext);
}
VulkanSharedContext* VulkanResourceProvider::nonConstVulkanSharedContext() {
    return static_cast<VulkanSharedContext*>(fSharedContext);
}

sk_sp<Texture> VulkanResourceProvider::onCreateWrappedTexture(const BackendTexture& texture,
                                                              std::string_view label) {
    sk_sp<VulkanYcbcrConversion> ycbcr;
    const auto& vkInfo = TextureInfoPriv::Get<VulkanTextureInfo>(texture.info());
    if (vkInfo.fYcbcrConversionInfo.isValid()) {
        ycbcr = this->findOrCreateCompatibleYcbcrConversion(vkInfo.fYcbcrConversionInfo);
        if (!ycbcr) { return nullptr; }
    }
    return VulkanTexture::MakeWrapped(
            this->vulkanSharedContext(), texture.dimensions(), texture.info(),
            BackendTextures::GetMutableState(texture), BackendTextures::GetVkImage(texture),
            {}, std::move(ycbcr), label);
}

sk_sp<ComputePipeline> VulkanResourceProvider::createComputePipeline(
        const ComputePipelineDesc& desc) {
    return VulkanComputePipeline::Make(this->nonConstVulkanSharedContext(), desc);
}

const VulkanTexture* VulkanResourceProvider::getOrCreateNullTexture() {
    if (!fNullTexture) {
        TextureInfo info = this->vulkanSharedContext()->caps()->getDefaultReadableTextureInfo(
                StorageContext::kTextureFormat, Protected::kNo);
        fNullTexture = this->createTexture(SkISize::Make(1, 1), info, "UnusedTextureSlot");
    }
    return static_cast<const VulkanTexture*>(fNullTexture.get());
}

sk_sp<Texture> VulkanResourceProvider::createTexture(SkISize size,
                                                     const TextureInfo& info,
                                                     std::string_view label) {
    sk_sp<VulkanYcbcrConversion> ycbcr;
    const auto& vkInfo = TextureInfoPriv::Get<VulkanTextureInfo>(info);
    if (vkInfo.fYcbcrConversionInfo.isValid()) {
        ycbcr = this->findOrCreateCompatibleYcbcrConversion(vkInfo.fYcbcrConversionInfo);
        if (!ycbcr) { return nullptr; }
    }
    return VulkanTexture::Make(this->vulkanSharedContext(), size, info, std::move(ycbcr), label);
}

sk_sp<Buffer> VulkanResourceProvider::createBuffer(size_t size,
                                                   BufferType type,
                                                   AccessPattern accessPattern,
                                                   std::string_view label) {
    return VulkanBuffer::Make(this->vulkanSharedContext(), size, type, accessPattern, label);
}

sk_sp<Sampler> VulkanResourceProvider::createSampler(const SamplerDesc& samplerDesc) {
    sk_sp<VulkanYcbcrConversion> ycbcr;
    if (samplerDesc.isImmutable()) {
        ycbcr = this->findOrCreateCompatibleYcbcrConversion(
                VulkanYcbcrConversion::FromImmutableSamplerInfo(
                        samplerDesc.immutableSamplerInfo()));
        if (!ycbcr) { return nullptr; }
    }
    return VulkanSampler::Make(this->vulkanSharedContext(), samplerDesc, std::move(ycbcr));
}

BackendTexture VulkanResourceProvider::onCreateBackendTexture(SkISize dimensions,
                                                              const TextureInfo& info) {
    const auto& vkTexInfo = TextureInfoPriv::Get<VulkanTextureInfo>(info);
    VulkanTexture::CreatedImageInfo created;
    if (!VulkanTexture::MakeVkImage(this->vulkanSharedContext(), dimensions, info, &created)) {
        return {};
    }
    return BackendTextures::MakeVulkan(
            dimensions, vkTexInfo,
            skgpu::MutableTextureStates::GetVkImageLayout(created.fMutableState.get()),
            skgpu::MutableTextureStates::GetVkQueueFamilyIndex(created.fMutableState.get()),
            created.fImage, created.fMemoryAlloc);
}

sk_sp<VulkanDescriptorSet> VulkanResourceProvider::findOrCreateDescriptorSet(
        SkSpan<const DescriptorData> requestedDescriptors) {
    if (requestedDescriptors.empty()) { return nullptr; }
    GraphiteResourceKey key = build_desc_set_key(requestedDescriptors);
    if (auto* ds = fResourceCache->findAndRefResource(key, Budgeted::kYes, Shareable::kNo)) {
        return sk_sp<VulkanDescriptorSet>(static_cast<VulkanDescriptorSet*>(ds));
    }
    VkDescriptorSetLayout layout = VK_NULL_HANDLE;
    const VulkanSharedContext* context = this->vulkanSharedContext();
    DescriptorDataToVkDescSetLayout(context, requestedDescriptors, &layout);
    if (!layout) { return nullptr; }

    bool found = false;
    uint32_t numSets = 0;
    for (int i = 0; i < fCurrentPoolSizes.size(); ++i) {
        if (key == fCurrentPoolSizes.at(i).first) {
            numSets = skia_rs_graphite_vk_exec_next_descriptor_pool_size(
                    true, fCurrentPoolSizes.at(i).second);
            fCurrentPoolSizes.at(i).second = numSets;
            found = true;
            break;
        }
    }
    if (!found) {
        numSets = skia_rs_graphite_vk_exec_next_descriptor_pool_size(false, 0);
        fCurrentPoolSizes.push_back(std::make_pair(key, numSets));
    }

    auto pool = VulkanDescriptorPool::Make(context, requestedDescriptors, layout, numSets);
    if (!pool) {
        skia_rs_graphite_vk_exec_destroy_desc_set_layout(GrVkCtx(context), vk_to_u64(layout));
        return nullptr;
    }
    auto first = add_new_desc_set_to_cache(context, pool, key, fResourceCache.get());
    if (!first) { return nullptr; }
    for (uint32_t i = 1; i < numSets; ++i) {
        if (!add_new_desc_set_to_cache(context, pool, key, fResourceCache.get())) { break; }
    }
    return first;
}

sk_sp<VulkanRenderPass> VulkanResourceProvider::findOrCreateRenderPass(
        const RenderPassDesc& originalRenderPassDesc, bool compatibleOnly) {
    static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();
    const RenderPassDesc rpDesc = compatibleOnly
            ? MakePipelineCompatibleRenderPass(originalRenderPassDesc)
            : originalRenderPassDesc;
    GraphiteResourceKey key;
    {
        GraphiteResourceKey::Builder builder(&key, kType, 1);
        builder[0] = VulkanRenderPass::GetRenderPassKey(rpDesc, false);
    }
    if (Resource* r = fResourceCache->findAndRefResource(key, Budgeted::kYes, Shareable::kYes)) {
        return sk_sp<VulkanRenderPass>(static_cast<VulkanRenderPass*>(r));
    }
    auto rp = VulkanRenderPass::Make(this->vulkanSharedContext(), rpDesc);
    if (!rp) { return nullptr; }
    fResourceCache->insertResource(rp.get(), key, Budgeted::kYes, Shareable::kYes);
    return rp;
}

sk_sp<VulkanFramebuffer> VulkanResourceProvider::findOrCreateFramebuffer(
        const VulkanSharedContext* context,
        VulkanTexture* colorTexture,
        VulkanTexture* resolveTexture,
        VulkanTexture* depthStencilTexture,
        const RenderPassDesc& renderPassDesc,
        const VulkanRenderPass& renderPass) {
    FfiFramebufferSelection sel{};
    skia_rs_graphite_vk_exec_select_framebuffer_attachments(
            colorTexture != nullptr, resolveTexture != nullptr,
            depthStencilTexture != nullptr, &sel);
    VulkanTexture* texByIdx[3] = {colorTexture, resolveTexture, depthStencilTexture};
    VulkanTexture* mainTex = (sel.main_role >= 1 && sel.main_role <= 3)
            ? texByIdx[sel.main_role - 1] : nullptr;
    VulkanTexture* msaaTex = sel.msaa_is_color ? colorTexture : nullptr;
    if (auto fb = mainTex->getCachedFramebuffer(renderPassDesc, msaaTex, depthStencilTexture)) {
        return fb;
    }
    skia_private::STArray<3, VkImageView> views;
    for (uint8_t i = 0; i < sel.attachment_count; ++i) {
        views.push_back(
                texByIdx[sel.attachments[i]]->getImageView(VulkanImageView::Usage::kAttachment)
                        ->imageView());
    }
    VkFramebufferCreateInfo fbInfo = {};
    fbInfo.sType = VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO;
    fbInfo.renderPass = renderPass.renderPass();
    fbInfo.attachmentCount = views.size();
    fbInfo.pAttachments = views.begin();
    fbInfo.width = mainTex->dimensions().width();
    fbInfo.height = mainTex->dimensions().height();
    fbInfo.layers = 1;
    auto fb = VulkanFramebuffer::Make(
            context, fbInfo, renderPassDesc, sk_ref_sp(msaaTex), sk_ref_sp(depthStencilTexture));
    mainTex->addCachedFramebuffer(fb);
    return fb;
}

void VulkanResourceProvider::onDeleteBackendTexture(const BackendTexture& texture) {
    VulkanAlloc alloc = BackendTextures::GetMemoryAlloc(texture);
    skia_rs_graphite_vk_exec_destroy_backend_image(
            GrVkCtx(this->vulkanSharedContext()),
            vk_to_u64(BackendTextures::GetVkImage(texture)),
            alloc.fBackendMemory ? 0 : vk_to_u64(alloc.fMemory));
    if (alloc.fBackendMemory) {
        skgpu::VulkanMemory::FreeImageMemory(this->vulkanSharedContext()->memoryAllocator(), alloc);
    }
}

sk_sp<VulkanYcbcrConversion> VulkanResourceProvider::findOrCreateCompatibleYcbcrConversion(
        const VulkanYcbcrConversionInfo& ycbcrInfo) const {
    if (!ycbcrInfo.isValid()) { return nullptr; }
    GraphiteResourceKey key;
    {
        static const ResourceType kType = GraphiteResourceKey::GenerateResourceType();
        GraphiteResourceKey::Builder builder(&key, kType, 3);
        ImmutableSamplerInfo packed = VulkanYcbcrConversion::ToImmutableSamplerInfo(ycbcrInfo);
        uint32_t words[3] = {};
        skia_rs_graphite_vk_exec_pack_ycbcr_conversion_key(
                packed.fNonFormatYcbcrConversionInfo, packed.fFormat, words);
        builder[0] = words[0]; builder[1] = words[1]; builder[2] = words[2];
    }
    if (Resource* r = fResourceCache->findAndRefResource(key, Budgeted::kYes, Shareable::kYes)) {
        return sk_sp(static_cast<VulkanYcbcrConversion*>(r));
    }
    auto conv = VulkanYcbcrConversion::Make(this->vulkanSharedContext(), ycbcrInfo);
    if (!conv) { return nullptr; }
    fResourceCache->insertResource(conv.get(), key, Budgeted::kYes, Shareable::kYes);
    return conv;
}

sk_sp<VulkanGraphicsPipeline> VulkanResourceProvider::findOrCreateLoadMSAAPipeline(
        const RenderPassDesc& renderPassDesc) {
    if (!skia_rs_graphite_vk_exec_can_create_load_msaa_pipeline(
                renderPassDesc.fColorAttachment.fFormat != TextureFormat::kUnsupported,
                renderPassDesc.fColorResolveAttachment.fFormat != TextureFormat::kUnsupported)) {
        return nullptr;
    }
    const uint32_t hash = VulkanRenderPass::GetRenderPassKey(renderPassDesc, true);
    for (int i = 0; i < fLoadMSAAPipelines.size(); ++i) {
        if (hash == fLoadMSAAPipelines.at(i).first) { return fLoadMSAAPipelines.at(i).second; }
    }
    if (!fLoadMSAAProgram) {
        fLoadMSAAProgram = VulkanGraphicsPipeline::CreateLoadMSAAProgram(
                this->vulkanSharedContext());
        if (!fLoadMSAAProgram) { return nullptr; }
    }
    auto pipeline = VulkanGraphicsPipeline::MakeLoadMSAAPipeline(
            this->nonConstVulkanSharedContext(), *fLoadMSAAProgram, renderPassDesc);
    if (!pipeline) { return nullptr; }
    fLoadMSAAPipelines.push_back(std::make_pair(hash, pipeline));
    return pipeline;
}

VulkanThreadSafeResourceProvider::VulkanThreadSafeResourceProvider(
        std::unique_ptr<ResourceProvider> resourceProvider)
        : ThreadSafeResourceProvider(std::move(resourceProvider)) {}

sk_sp<VulkanRenderPass> VulkanThreadSafeResourceProvider::findOrCreateRenderPass(
        const RenderPassDesc& renderPassDesc, bool compatibleOnly) {
    SkAutoSpinlock lock{fSpinLock};
    return static_cast<VulkanResourceProvider*>(fWrappedProvider.get())
            ->findOrCreateRenderPass(renderPassDesc, compatibleOnly);
}

#ifdef SK_BUILD_FOR_ANDROID
BackendTexture VulkanResourceProvider::onCreateBackendTexture(AHardwareBuffer* hardwareBuffer,
                                                              bool isRenderable,
                                                              bool isProtectedContent,
                                                              SkISize dimensions,
                                                              bool) const {
    const VulkanSharedContext* vkContext = this->vulkanSharedContext();
    VkDevice device = vkContext->device();
    const VulkanCaps& vkCaps = vkContext->vulkanCaps();
    VkAndroidHardwareBufferFormatPropertiesANDROID hwbFormatProps;
    VkAndroidHardwareBufferPropertiesANDROID hwbProps;
    if (!skgpu::GetAHardwareBufferProperties(
                &hwbFormatProps, &hwbProps, vkContext->interface(), hardwareBuffer, device)) {
        return {};
    }
    bool importAsExternalFormat = hwbFormatProps.format == VK_FORMAT_UNDEFINED ||
            VkFormatToTextureFormat(hwbFormatProps.format) == TextureFormat::kUnsupported;
    VkImageCreateFlags imgCreateflags = isProtectedContent ? VK_IMAGE_CREATE_PROTECTED_BIT : 0;
    VkImageUsageFlags usageFlags = VK_IMAGE_USAGE_SAMPLED_BIT;
    if (!importAsExternalFormat) {
        usageFlags |= VK_IMAGE_USAGE_TRANSFER_DST_BIT;
        if (!isProtectedContent) { usageFlags |= VK_IMAGE_USAGE_TRANSFER_SRC_BIT; }
        if (isRenderable) {
            usageFlags |= VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_INPUT_ATTACHMENT_BIT;
            if (vkCaps.msaaRenderToSingleSampledSupport()) {
                imgCreateflags |= VK_IMAGE_CREATE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_BIT_EXT;
            }
        }
    }
    VulkanTextureInfo vkTexInfo{VK_SAMPLE_COUNT_1_BIT, Mipmapped::kNo, imgCreateflags,
                                importAsExternalFormat ? VK_FORMAT_UNDEFINED : hwbFormatProps.format,
                                VK_IMAGE_TILING_OPTIMAL, usageFlags, VK_SHARING_MODE_EXCLUSIVE,
                                VK_IMAGE_ASPECT_COLOR_BIT, VulkanYcbcrConversionInfo()};
    TextureInfo texInfo = TextureInfos::MakeVulkan(vkTexInfo);
    if (isRenderable && (importAsExternalFormat || !vkCaps.isRenderable(texInfo))) { return {}; }
    if (!importAsExternalFormat && (!(vkCaps.isCopyableSrc(texInfo) || isProtectedContent) ||
                                    !vkCaps.isCopyableDst(texInfo) || !vkCaps.isTexturable(texInfo))) {
        if (isRenderable) { return {}; }
        importAsExternalFormat = true;
        vkTexInfo.fFormat = VK_FORMAT_UNDEFINED;
        vkTexInfo.fImageUsageFlags = VK_IMAGE_USAGE_SAMPLED_BIT;
    }
    VulkanYcbcrConversionInfo ycbcrInfo;
    VkExternalFormatANDROID externalFormat{VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID, nullptr, 0};
    if (importAsExternalFormat || skgpu::VkFormatNeedsYcbcrSampler(hwbFormatProps.format)) {
        GetYcbcrConversionInfoFromFormatProps(&ycbcrInfo, hwbFormatProps);
        if (!ycbcrInfo.isValid()) { return {}; }
        vkTexInfo.fYcbcrConversionInfo = ycbcrInfo;
        externalFormat.externalFormat = hwbFormatProps.externalFormat;
    }
    const VkExternalMemoryImageCreateInfo extMemInfo{
            VK_STRUCTURE_TYPE_EXTERNAL_MEMORY_IMAGE_CREATE_INFO, &externalFormat,
            VK_EXTERNAL_MEMORY_HANDLE_TYPE_ANDROID_HARDWARE_BUFFER_BIT_ANDROID};
    const VkImageCreateInfo imageCreateInfo{
            VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO, &extMemInfo, vkTexInfo.fFlags, VK_IMAGE_TYPE_2D,
            vkTexInfo.fFormat, {(uint32_t)dimensions.fWidth, (uint32_t)dimensions.fHeight, 1},
            1, 1, VK_SAMPLE_COUNT_1_BIT, vkTexInfo.fImageTiling, vkTexInfo.fImageUsageFlags,
            vkTexInfo.fSharingMode, 0, nullptr, VK_IMAGE_LAYOUT_UNDEFINED};
    VkResult result;
    VkImage image;
    VULKAN_CALL_RESULT(vkContext, result, CreateImage(device, &imageCreateInfo, nullptr, &image));
    if (result != VK_SUCCESS) { return {}; }
    VulkanAlloc alloc;
    if (!AllocateAndBindImageMemory(&alloc, image, vkCaps.physicalDeviceMemoryProperties2(),
                                    hwbProps, hardwareBuffer, vkContext->interface(), device)) {
        VULKAN_CALL(vkContext->interface(), DestroyImage(device, image, nullptr));
        return {};
    }
    return BackendTextures::MakeVulkan(
            dimensions, vkTexInfo, VK_IMAGE_LAYOUT_UNDEFINED, VK_QUEUE_FAMILY_FOREIGN_EXT, image, alloc);
}
#endif

}  // namespace skgpu::graphite
