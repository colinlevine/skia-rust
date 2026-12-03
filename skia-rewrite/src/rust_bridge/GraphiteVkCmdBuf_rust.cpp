/*
 * Copyright 2022 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */
// Rust-backed bridge for:
// - src/gpu/graphite/vk/VulkanCommandBuffer.cpp

#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/BackendSemaphore.h"
#include "include/gpu/graphite/vk/VulkanGraphiteTypes.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "src/gpu/DataUtils.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/DescriptorData.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Surface_Graphite.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/compute/DispatchGroup.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/gpu/graphite/vk/VulkanBuffer.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanCommandBuffer.h"
#include "src/gpu/graphite/vk/VulkanComputePipeline.h"
#include "src/gpu/graphite/vk/VulkanDescriptorSet.h"
#include "src/gpu/graphite/vk/VulkanFramebuffer.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanRenderPass.h"
#include "src/gpu/graphite/vk/VulkanSampler.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanTexture.h"
#include "src/gpu/vk/VulkanMutableTextureStatePriv.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"

#include <chrono>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <thread>

using namespace skia_private;

namespace {

struct FfiImageStateUpdateDecision {
    uint8_t kind;
    uint32_t new_layout;
    uint32_t new_queue_family_index;
};

struct FfiSubmitFailureAction {
    bool wait_queue_idle;
    bool sleep_1ms;
    bool destroy_fence;
};

struct FfiImageLayoutTransition {
    uint32_t layout;
    uint32_t access_mask;
    uint32_t stage_flags;
};

struct FfiIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct FfiDrawBarrierParams {
    uint32_t src_stage_mask;
    uint32_t dst_stage_mask;
    uint32_t src_access_mask;
    uint32_t dst_access_mask;
};

extern "C" {
uint32_t skia_rs_graphite_vk_exec_command_pool_create_flags(bool is_protected);
uint64_t skia_rs_graphite_vk_exec_compute_elapsed_nanos(uint64_t start_ts,
                                                        uint64_t end_ts,
                                                        uint32_t valid_bits,
                                                        float timestamp_period);
bool skia_rs_graphite_vk_exec_decide_image_state_update(uint32_t current_layout,
                                                        uint32_t current_queue,
                                                        uint32_t requested_layout,
                                                        uint32_t requested_queue,
                                                        FfiImageStateUpdateDecision* out);
uint8_t skia_rs_graphite_vk_exec_classify_fence_status(int32_t vk_result);
bool skia_rs_graphite_vk_exec_classify_submit_failure(int32_t vk_result,
                                                      bool sleep_after_lost_device_wait,
                                                      FfiSubmitFailureAction* out);
bool skia_rs_graphite_vk_exec_should_retry_fence_wait(int32_t vk_result);
bool skia_rs_graphite_vk_exec_should_sleep_after_fence_wait(int32_t vk_result,
                                                            bool sleep_after_lost_device_wait);
bool skia_rs_graphite_vk_exec_color_texture_layout(bool rp_reads_dst_as_input,
                                                   FfiImageLayoutTransition* out);
bool skia_rs_graphite_vk_exec_resolve_texture_layout(bool load_msaa_from_resolve,
                                                     FfiImageLayoutTransition* out);
bool skia_rs_graphite_vk_exec_depth_stencil_texture_layout(FfiImageLayoutTransition* out);
bool skia_rs_graphite_vk_exec_compute_render_area(FfiIRect src,
                                                  uint32_t granularity_width,
                                                  uint32_t granularity_height,
                                                  int32_t max_width,
                                                  int32_t max_height,
                                                  FfiIRect* out);
bool skia_rs_graphite_vk_exec_draw_barrier_params(uint8_t barrier_type,
                                                  bool is_input_attachment_read_coherent,
                                                  FfiDrawBarrierParams* out);
int32_t skia_rs_graphite_vk_exec_uniform_slot_to_buffer_index(uint32_t slot);
bool skia_rs_graphite_vk_exec_post_copy_buffer_access(uint32_t buffer_usage_flags,
                                                      bool used_for_cpu_read,
                                                      uint32_t* out_access,
                                                      uint32_t* out_stage);
uint32_t skia_rs_graphite_vk_exec_compute_buffer_row_length(size_t buffer_row_bytes,
                                                            size_t bytes_per_block,
                                                            int32_t one_block_width);
bool skia_rs_graphite_vk_exec_validate_push_constants(uint32_t offset, uint32_t size);
bool skia_rs_graphite_vk_exec_image_barrier_mip_overlap(uint32_t new_base_mip,
                                                        uint32_t new_level_count,
                                                        uint32_t old_base_mip,
                                                        uint32_t old_level_count);
uint8_t skia_rs_graphite_vk_exec_decide_clear_buffer(size_t offset,
                                                     size_t size,
                                                     size_t buffer_size,
                                                     uint32_t usage_flags);
uint32_t skia_rs_graphite_vk_exec_resolve_storage_fallback_stage_flags(uint32_t vk_stage_flags);
bool skia_rs_graphite_vk_exec_compute_dispatch_texture_transition(
        uint32_t vk_descriptor_type,
        FfiImageLayoutTransition* out);
}

}  // namespace

namespace skgpu::graphite {

std::unique_ptr<VulkanCommandBuffer> VulkanCommandBuffer::Make(
        const VulkanSharedContext* sharedContext,
        VulkanResourceProvider* resourceProvider,
        Protected isProtected) {
    VkCommandPoolCreateFlags cmdPoolCreateFlags =
            skia_rs_graphite_vk_exec_command_pool_create_flags(isProtected == Protected::kYes);

    const VkCommandPoolCreateInfo cmdPoolInfo = {
            VK_STRUCTURE_TYPE_COMMAND_POOL_CREATE_INFO,
            nullptr,
            cmdPoolCreateFlags,
            sharedContext->queueIndex(),
    };
    VkResult result;
    VkCommandPool pool;
    VULKAN_CALL_RESULT(sharedContext,
                       result,
                       CreateCommandPool(sharedContext->device(), &cmdPoolInfo, nullptr, &pool));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    const VkCommandBufferAllocateInfo cmdInfo = {
            VK_STRUCTURE_TYPE_COMMAND_BUFFER_ALLOCATE_INFO,
            nullptr,
            pool,
            VK_COMMAND_BUFFER_LEVEL_PRIMARY,
            1
    };

    VkCommandBuffer primaryCmdBuffer;
    VULKAN_CALL_RESULT(
            sharedContext,
            result,
            AllocateCommandBuffers(sharedContext->device(), &cmdInfo, &primaryCmdBuffer));
    if (result != VK_SUCCESS) {
        VULKAN_CALL(sharedContext->interface(),
                    DestroyCommandPool(sharedContext->device(), pool, nullptr));
        return nullptr;
    }

    return std::unique_ptr<VulkanCommandBuffer>(new VulkanCommandBuffer(pool,
                                                                        primaryCmdBuffer,
                                                                        sharedContext,
                                                                        resourceProvider,
                                                                        isProtected));
}

VulkanCommandBuffer::VulkanCommandBuffer(VkCommandPool pool,
                                         VkCommandBuffer primaryCommandBuffer,
                                         const VulkanSharedContext* sharedContext,
                                         VulkanResourceProvider* resourceProvider,
                                         Protected isProtected)
        : CommandBuffer(isProtected)
        , fPool(pool)
        , fPrimaryCommandBuffer(primaryCommandBuffer)
        , fSharedContext(sharedContext)
        , fResourceProvider(resourceProvider) {
    this->begin();
}

VulkanCommandBuffer::~VulkanCommandBuffer() {
    if (fActive) {
        VULKAN_CALL(fSharedContext->interface(), EndCommandBuffer(fPrimaryCommandBuffer));
        fActive = false;
    }

    if (fTimestampQueryPool != VK_NULL_HANDLE) {
        VULKAN_CALL(fSharedContext->interface(),
                    DestroyQueryPool(fSharedContext->device(), fTimestampQueryPool, nullptr));
    }

    if (fOcclusionQueryPool != VK_NULL_HANDLE) {
        VULKAN_CALL(fSharedContext->interface(),
                    DestroyQueryPool(fSharedContext->device(), fOcclusionQueryPool, nullptr));
    }

    if (VK_NULL_HANDLE != fSubmitFence) {
        VULKAN_CALL(fSharedContext->interface(),
                    DestroyFence(fSharedContext->device(), fSubmitFence, nullptr));
    }

    VULKAN_CALL(fSharedContext->interface(),
                DestroyCommandPool(fSharedContext->device(), fPool, nullptr));
}

bool VulkanCommandBuffer::startStatsQuery(GpuStatsFlags flags) {
    if (fHasStatsQuery) {
        SKIA_LOG_W(
                "startTimerQuery called more than once for the same command "
                "buffer. Currently, stats queries are only supported when "
                "each recording gets its own submission.");
        return false;
    }
    bool hasElapsedTime = SkToBool(flags & GpuStatsFlags::kElapsedTime);
    bool hasOcclusion = SkToBool(flags & GpuStatsFlags::kOcclusionPassSamples);

    if (hasElapsedTime) {
        if (fTimestampQueryPool == VK_NULL_HANDLE) {
            VkQueryPoolCreateInfo info = {};
            info.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
            info.queryType = VK_QUERY_TYPE_TIMESTAMP;
            info.queryCount = 2;

            VkResult result;
            VULKAN_CALL_RESULT(
                    fSharedContext,
                    result,
                    CreateQueryPool(
                            fSharedContext->device(), &info, nullptr, &fTimestampQueryPool));
            if (result != VK_SUCCESS) {
                return false;
            }
        }
        VULKAN_CALL(fSharedContext->interface(),
                    CmdResetQueryPool(fPrimaryCommandBuffer, fTimestampQueryPool, 0, 2));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdWriteTimestamp(fPrimaryCommandBuffer,
                                      VK_PIPELINE_STAGE_TOP_OF_PIPE_BIT,
                                      fTimestampQueryPool,
                                      0));
    }

    if (hasOcclusion) {
        if (fOcclusionQueryPool == VK_NULL_HANDLE) {
            VkQueryPoolCreateInfo info = {};
            info.sType = VK_STRUCTURE_TYPE_QUERY_POOL_CREATE_INFO;
            info.queryType = VK_QUERY_TYPE_OCCLUSION;
            info.queryCount = 1;

            VkResult result;
            VULKAN_CALL_RESULT(
                    fSharedContext,
                    result,
                    CreateQueryPool(
                            fSharedContext->device(), &info, nullptr, &fOcclusionQueryPool));
            if (result != VK_SUCCESS) {
                return false;
            }
        }
        VULKAN_CALL(fSharedContext->interface(),
                    CmdResetQueryPool(fPrimaryCommandBuffer, fOcclusionQueryPool, 0, 1));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdBeginQuery(fPrimaryCommandBuffer,
                                  fOcclusionQueryPool,
                                  0,
                                  VK_QUERY_CONTROL_PRECISE_BIT));
    }

    fHasStatsQuery = true;
    return true;
}

void VulkanCommandBuffer::endStatsQuery(GpuStatsFlags flags) {
    if (flags & GpuStatsFlags::kOcclusionPassSamples) {
        VULKAN_CALL(fSharedContext->interface(),
                    CmdEndQuery(fPrimaryCommandBuffer, fOcclusionQueryPool, 0));
    }
    if (flags & GpuStatsFlags::kElapsedTime) {
        VULKAN_CALL(fSharedContext->interface(),
                    CmdWriteTimestamp(fPrimaryCommandBuffer,
                                      VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT,
                                      fTimestampQueryPool,
                                      1));
    }
}

std::optional<GpuStats> VulkanCommandBuffer::gpuStats() {
    GpuStats stats;

    if (fTimestampQueryPool != VK_NULL_HANDLE) {
        uint64_t timestamps[2];
        VkResult result;
        VULKAN_CALL_RESULT(fSharedContext,
                           result,
                           GetQueryPoolResults(fSharedContext->device(),
                                               fTimestampQueryPool,
                                               0,
                                               2,
                                               sizeof(timestamps),
                                               timestamps,
                                               sizeof(uint64_t),
                                               VK_QUERY_RESULT_64_BIT | VK_QUERY_RESULT_WAIT_BIT));
        if (result == VK_SUCCESS) {
            uint32_t validBits =
                    fSharedContext->vulkanCaps().timestampValidBits(fSharedContext->queueIndex());
            stats.elapsedTime = skia_rs_graphite_vk_exec_compute_elapsed_nanos(
                    timestamps[0],
                    timestamps[1],
                    validBits,
                    fSharedContext->vulkanCaps().timestampPeriod());
        }
    }

    if (fOcclusionQueryPool != VK_NULL_HANDLE) {
        uint64_t occlusion = 0;
        VkResult result;
        VULKAN_CALL_RESULT(fSharedContext,
                           result,
                           GetQueryPoolResults(fSharedContext->device(),
                                               fOcclusionQueryPool,
                                               0,
                                               1,
                                               sizeof(occlusion),
                                               &occlusion,
                                               sizeof(uint64_t),
                                               VK_QUERY_RESULT_64_BIT | VK_QUERY_RESULT_WAIT_BIT));
        if (result == VK_SUCCESS) {
            stats.numOcclusionPassSamples = occlusion;
        }
    }

    return stats;
}

void VulkanCommandBuffer::onResetCommandBuffer() {
    SkASSERT(!fActive);
    VULKAN_CALL_ERRCHECK(fSharedContext, ResetCommandPool(fSharedContext->device(), fPool, 0));
    fActiveGraphicsPipeline = nullptr;
    fBindUniformBuffers = true;
    fBoundIndirectBuffer = VK_NULL_HANDLE;
    fBoundIndirectBufferOffset = 0;
    fTargetTexture = nullptr;
    fBoundStorageFallbackTexture = nullptr;
    fTextureSamplerDescSetToBind = VK_NULL_HANDLE;
    fNumTextureSamplers = 0;
    fUniformBuffersToBind.fill({});
    for (int i = 0; i < 4; ++i) {
        fCachedBlendConstant[i] = -1.0;
    }
    fHasStatsQuery = false;
}

bool VulkanCommandBuffer::setNewCommandBufferResources() {
    this->begin();
    return true;
}

void VulkanCommandBuffer::begin() {
    SkASSERT(!fActive);
    VkCommandBufferBeginInfo cmdBufferBeginInfo = {};
    cmdBufferBeginInfo.sType = VK_STRUCTURE_TYPE_COMMAND_BUFFER_BEGIN_INFO;
    cmdBufferBeginInfo.flags = VK_COMMAND_BUFFER_USAGE_ONE_TIME_SUBMIT_BIT;

    VULKAN_CALL_ERRCHECK(fSharedContext,
                         BeginCommandBuffer(fPrimaryCommandBuffer, &cmdBufferBeginInfo));
    fActive = true;

    if (fSharedContext->caps()->useBasicDynamicState()) {
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetLineWidth(fPrimaryCommandBuffer, 1.0));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetDepthBias(fPrimaryCommandBuffer, 0.0f, 0.0f, 0.0f));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetDepthBounds(fPrimaryCommandBuffer, 0.0f, 1.0f));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetDepthBoundsTestEnable(fPrimaryCommandBuffer, VK_FALSE));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetDepthBiasEnable(fPrimaryCommandBuffer, VK_FALSE));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetPrimitiveRestartEnable(fPrimaryCommandBuffer, VK_FALSE));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetCullMode(fPrimaryCommandBuffer, VK_CULL_MODE_NONE));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetFrontFace(fPrimaryCommandBuffer, VK_FRONT_FACE_COUNTER_CLOCKWISE));
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetRasterizerDiscardEnable(fPrimaryCommandBuffer, VK_FALSE));
    }
}

void VulkanCommandBuffer::end() {
    SkASSERT(fActive);
    SkASSERT(!fActiveRenderPass);

    this->submitPipelineBarriers();

    VULKAN_CALL_ERRCHECK(fSharedContext, EndCommandBuffer(fPrimaryCommandBuffer));
    fActive = false;
}

void VulkanCommandBuffer::addWaitSemaphores(size_t numWaitSemaphores,
                                            const BackendSemaphore* waitSemaphores) {
    if (!waitSemaphores) {
        SkASSERT(numWaitSemaphores == 0);
        return;
    }

    for (size_t i = 0; i < numWaitSemaphores; ++i) {
        auto& semaphore = SK_UNSAFE_TODO(waitSemaphores[i]);
        if (semaphore.isValid() && semaphore.backend() == BackendApi::kVulkan) {
            fWaitSemaphores.push_back(BackendSemaphores::GetVkSemaphore(semaphore));
        }
    }
}

void VulkanCommandBuffer::addSignalSemaphores(size_t numSignalSemaphores,
                                              const BackendSemaphore* signalSemaphores) {
    if (!signalSemaphores) {
        SkASSERT(numSignalSemaphores == 0);
        return;
    }

    for (size_t i = 0; i < numSignalSemaphores; ++i) {
        auto& semaphore = SK_UNSAFE_TODO(signalSemaphores[i]);
        if (semaphore.isValid() && semaphore.backend() == BackendApi::kVulkan) {
            fSignalSemaphores.push_back(BackendSemaphores::GetVkSemaphore(semaphore));
        }
    }
}

namespace {

struct ImageStateUpdateInfo {
    VkImageLayout fNewLayout;
    VkAccessFlags fDstAccess;
    VkPipelineStageFlags fDstStage;
    uint32_t fNewQueueFamilyIndex;
};

std::optional<ImageStateUpdateInfo> get_state_update_info(const VulkanCaps& caps,
                                                          VkImageLayout currentLayout,
                                                          uint32_t currentQueueFamilyIndex,
                                                          VkImageUsageFlags usageFlags,
                                                          const MutableTextureState* newState) {
    VkImageLayout reqLayout = skgpu::MutableTextureStates::GetVkImageLayout(newState);
    uint32_t reqQueue = skgpu::MutableTextureStates::GetVkQueueFamilyIndex(newState);

    FfiImageStateUpdateDecision dec = {};
    skia_rs_graphite_vk_exec_decide_image_state_update(
            static_cast<uint32_t>(currentLayout),
            currentQueueFamilyIndex,
            static_cast<uint32_t>(reqLayout),
            reqQueue,
            &dec);

    if (dec.kind == 0) {
        return std::nullopt;
    }
    VkImageLayout resolvedLayout = static_cast<VkImageLayout>(dec.new_layout);
    if (dec.kind == 1) {
        return ImageStateUpdateInfo{
                resolvedLayout, 0, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, dec.new_queue_family_index};
    }
    return ImageStateUpdateInfo{
            resolvedLayout,
            VkImageLayoutToSrcAccessMask(resolvedLayout, usageFlags),
            VkImageLayoutToPipelineSrcStageFlags(resolvedLayout, caps),
            dec.new_queue_family_index};
}

VkResult submit_to_queue(const VulkanSharedContext* sharedContext,
                         VkQueue queue,
                         VkFence fence,
                         uint32_t waitCount,
                         const VkSemaphore* waitSemaphores,
                         const VkPipelineStageFlags* waitStages,
                         uint32_t commandBufferCount,
                         const VkCommandBuffer* commandBuffers,
                         uint32_t signalCount,
                         const VkSemaphore* signalSemaphores,
                         Protected protectedContext,
                         MarkFrameBoundary markFrameBoundary,
                         uint64_t frameID) {
    VkSubmitInfo submitInfo = {};
    submitInfo.sType = VK_STRUCTURE_TYPE_SUBMIT_INFO;

    VkProtectedSubmitInfo protectedSubmitInfo = {};
    if (protectedContext == Protected::kYes) {
        protectedSubmitInfo.sType = VK_STRUCTURE_TYPE_PROTECTED_SUBMIT_INFO;
        protectedSubmitInfo.protectedSubmit = VK_TRUE;
        AddToPNextChain(&submitInfo, &protectedSubmitInfo);
    }

    VkFrameBoundaryEXT frameBoundary;
    if (markFrameBoundary == MarkFrameBoundary::kYes &&
        sharedContext->vulkanCaps().supportsFrameBoundary()) {
        memset(&frameBoundary, 0, sizeof(VkFrameBoundaryEXT));
        frameBoundary.sType = VK_STRUCTURE_TYPE_FRAME_BOUNDARY_EXT;
        frameBoundary.flags = VK_FRAME_BOUNDARY_FRAME_END_BIT_EXT;
        frameBoundary.frameID = frameID;
        AddToPNextChain(&submitInfo, &frameBoundary);
    }

    submitInfo.waitSemaphoreCount = waitCount;
    submitInfo.pWaitSemaphores = waitSemaphores;
    submitInfo.pWaitDstStageMask = waitStages;
    submitInfo.commandBufferCount = commandBufferCount;
    submitInfo.pCommandBuffers = commandBuffers;
    submitInfo.signalSemaphoreCount = signalCount;
    submitInfo.pSignalSemaphores = signalSemaphores;

    VkResult result;
    VULKAN_CALL_RESULT(sharedContext, result, QueueSubmit(queue, 1, &submitInfo, fence));
    return result;
}

void setup_texture_layouts(VulkanCommandBuffer* cmdBuf,
                           VulkanTexture* colorTexture,
                           VulkanTexture* resolveTexture,
                           VulkanTexture* depthStencilTexture,
                           bool loadMSAAFromResolve,
                           bool rpReadsDstAsInput) {
    if (colorTexture) {
        FfiImageLayoutTransition t = {};
        skia_rs_graphite_vk_exec_color_texture_layout(rpReadsDstAsInput, &t);
        colorTexture->setImageLayout(cmdBuf,
                                     static_cast<VkImageLayout>(t.layout),
                                     t.access_mask,
                                     t.stage_flags);
        if (resolveTexture) {
            FfiImageLayoutTransition rt = {};
            skia_rs_graphite_vk_exec_resolve_texture_layout(loadMSAAFromResolve, &rt);
            resolveTexture->setImageLayout(cmdBuf,
                                           static_cast<VkImageLayout>(rt.layout),
                                           rt.access_mask,
                                           rt.stage_flags);
        }
    }

    if (depthStencilTexture) {
        FfiImageLayoutTransition dt = {};
        skia_rs_graphite_vk_exec_depth_stencil_texture_layout(&dt);
        depthStencilTexture->setImageLayout(cmdBuf,
                                            static_cast<VkImageLayout>(dt.layout),
                                            dt.access_mask,
                                            dt.stage_flags);
    }
}

static constexpr int kMaxNumAttachments = 3;
void gather_clear_values(const RenderPassDesc& rpDesc,
                         STArray<kMaxNumAttachments, VkClearValue>* clearValues) {
    if (rpDesc.fColorAttachment.fFormat != TextureFormat::kUnsupported) {
        VkClearValue& colorAttachmentClear = clearValues->push_back();
        colorAttachmentClear.color = {{rpDesc.fClearColor[0],
                                       rpDesc.fClearColor[1],
                                       rpDesc.fClearColor[2],
                                       rpDesc.fClearColor[3]}};
    }
    if (rpDesc.fColorResolveAttachment.fFormat != TextureFormat::kUnsupported) {
        SkASSERT(rpDesc.fColorResolveAttachment.fLoadOp != LoadOp::kClear);
        clearValues->push_back({});
    }
    if (rpDesc.fDepthStencilAttachment.fFormat != TextureFormat::kUnsupported) {
        VkClearValue& depthStencilAttachmentClear = clearValues->push_back();
        depthStencilAttachmentClear.depthStencil = {rpDesc.fClearDepth, rpDesc.fClearStencil};
    }
}

void populate_write_info(VulkanDescriptorSet* set,
                         TArray<VkDescriptorImageInfo>& descriptorImageInfos,
                         TArray<VkWriteDescriptorSet>& writeDescriptorSets,
                         const VulkanTexture* texture,
                         const VulkanSampler* sampler,
                         int32_t binding) {
    SkASSERT(set);
    VkDescriptorImageInfo& textureInfo = descriptorImageInfos.push_back();
    textureInfo = {};
    textureInfo.sampler = sampler ? sampler->vkSampler() : VK_NULL_HANDLE;
    textureInfo.imageView =
            texture->getImageView(VulkanImageView::Usage::kShaderInput)->imageView();
    textureInfo.imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;

    VkWriteDescriptorSet& writeInfo = writeDescriptorSets.push_back();
    writeInfo = {};
    writeInfo.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    writeInfo.dstSet = *set->descriptorSet();
    writeInfo.dstBinding = binding;
    writeInfo.dstArrayElement = 0;
    writeInfo.descriptorCount = 1;
    writeInfo.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
    writeInfo.pImageInfo = &textureInfo;
}

void update_uniform_descriptor_set(SkSpan<DescriptorData> requestedDescriptors,
                                   SkSpan<BindBufferInfo> bindUniformBufferInfo,
                                   const Texture* boundStorageFallbackTexture,
                                   VkDescriptorSet descSet,
                                   VulkanResourceProvider* resourceProvider,
                                   const VulkanSharedContext* sharedContext) {
    for (size_t i = 0; i < requestedDescriptors.size(); i++) {
        int descriptorBindingIndex = requestedDescriptors[i].fBindingIndex;
        if (requestedDescriptors[i].fType == DescriptorType::kTexture) {
            VkDescriptorImageInfo imageInfo = {};
            imageInfo.sampler = VK_NULL_HANDLE;

            const VulkanTexture* vkTex = nullptr;
            if (boundStorageFallbackTexture) {
                vkTex = static_cast<const VulkanTexture*>(boundStorageFallbackTexture);
            } else {
                SkASSERT(resourceProvider);
                vkTex = resourceProvider->getOrCreateNullTexture();
            }
            SkASSERT(vkTex);

            const VulkanImageView* view = vkTex->getImageView(VulkanImageView::Usage::kShaderInput);
            SkASSERT(view);
            imageInfo.imageView = view ? view->imageView() : VK_NULL_HANDLE;
            imageInfo.imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;

            VkWriteDescriptorSet writeInfo = {};
            writeInfo.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
            writeInfo.dstSet = descSet;
            writeInfo.dstBinding = descriptorBindingIndex;
            writeInfo.dstArrayElement = 0;
            writeInfo.descriptorCount = requestedDescriptors[i].fCount;
            writeInfo.descriptorType = VK_DESCRIPTOR_TYPE_SAMPLED_IMAGE;
            writeInfo.pImageInfo = &imageInfo;

            VULKAN_CALL(sharedContext->interface(),
                        UpdateDescriptorSets(sharedContext->device(),
                                             1,
                                             &writeInfo,
                                             0,
                                             nullptr));
            continue;
        }

        SkASSERT(SkTo<unsigned long>(descriptorBindingIndex) < bindUniformBufferInfo.size());
        const auto& bindInfo = bindUniformBufferInfo[descriptorBindingIndex];
        if (bindInfo.fBuffer) {
#if defined(SK_DEBUG)
            static uint64_t maxBufferRange =
                sharedContext->caps()->storageBufferSupport()
                    ? sharedContext->vulkanCaps().maxStorageBufferRange()
                    : sharedContext->vulkanCaps().maxUniformBufferRange();
            SkASSERT(bindInfo.fSize <= maxBufferRange);
#endif
            VkDescriptorBufferInfo bufferInfo = {};
            auto vulkanBuffer = static_cast<const VulkanBuffer*>(bindInfo.fBuffer);
            bufferInfo.buffer = vulkanBuffer->vkBuffer();
            bufferInfo.offset = 0;
            bufferInfo.range = bindInfo.fSize;

            VkWriteDescriptorSet writeInfo = {};
            writeInfo.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
            writeInfo.dstSet = descSet;
            writeInfo.dstBinding = descriptorBindingIndex;
            writeInfo.dstArrayElement = 0;
            writeInfo.descriptorCount = requestedDescriptors[i].fCount;
            writeInfo.descriptorType = DsTypeEnumToVkDs(requestedDescriptors[i].fType);
            writeInfo.pBufferInfo = &bufferInfo;

            VULKAN_CALL(sharedContext->interface(),
                        UpdateDescriptorSets(sharedContext->device(),
                                             1,
                                             &writeInfo,
                                             0,
                                             nullptr));
        }
    }
}

}  // anonymous namespace

void VulkanCommandBuffer::prepareSurfaceForStateUpdate(SkSurface* targetSurface,
                                                       const MutableTextureState* newState) {
    TextureProxy* textureProxy = static_cast<Surface*>(targetSurface)->target().proxy();
    VulkanTexture* texture = static_cast<VulkanTexture*>(textureProxy->texture());

    std::optional<ImageStateUpdateInfo> update =
            get_state_update_info(fSharedContext->vulkanCaps(),
                                  texture->currentLayout(),
                                  texture->currentQueueFamilyIndex(),
                                  texture->vulkanTextureInfo().fImageUsageFlags,
                                  newState);
    if (!update) {
        return;
    }

    this->trackResource(sk_ref_sp(texture));
    texture->setImageLayoutAndQueueIndex(this,
                                         update->fNewLayout,
                                         update->fDstAccess,
                                         update->fDstStage,
                                         update->fNewQueueFamilyIndex);
}

void VulkanCommandBuffer::prepareBackendTextureForStateUpdate(
        const BackendTexture& texture,
        const MutableTextureState* newState) {
    const auto& vulkanTextureInfo = TextureInfoPriv::Get<VulkanTextureInfo>(texture.info());
    VkImageLayout currentLayout = BackendTextures::GetVkImageLayout(texture);
    uint32_t currentQueueIndex = BackendTextures::GetVkQueueFamilyIndex(texture);

    std::optional<ImageStateUpdateInfo> update =
            get_state_update_info(fSharedContext->vulkanCaps(),
                                  currentLayout,
                                  currentQueueIndex,
                                  vulkanTextureInfo.fImageUsageFlags,
                                  newState);
    if (!update) {
        return;
    }

    std::optional<VkImageMemoryBarrier> imageMemoryBarrier =
            CreateVulkanImageMemoryBarrier(*fSharedContext,
                                           BackendTextures::GetVkImage(texture),
                                           vulkanTextureInfo,
                                           currentLayout,
                                           currentQueueIndex,
                                           update->fNewLayout,
                                           update->fDstAccess,
                                           update->fNewQueueFamilyIndex);
    if (!imageMemoryBarrier) {
        return;
    }

    VkPipelineStageFlags srcStageMask =
            VkImageLayoutToPipelineSrcStageFlags(currentLayout,
                                                 fSharedContext->vulkanCaps());
    this->addImageMemoryBarrier(srcStageMask, update->fDstStage,
                                /*byRegion=*/false, &imageMemoryBarrier.value());

    MutableTextureState* mutableState = BackendTextures::GetMutableState(texture).get();
    skgpu::MutableTextureStates::SetVkImageLayout(mutableState, imageMemoryBarrier->newLayout);
    skgpu::MutableTextureStates::SetVkQueueFamilyIndex(mutableState,
                                                       imageMemoryBarrier->dstQueueFamilyIndex);
}

const Sampler* VulkanCommandBuffer::getSampler(
        const DrawPassCommands::BindTexturesAndSamplers* command, int32_t index) {
    auto desc = SK_UNSAFE_TODO(command->fSamplers[index]);
    if (desc.isImmutable()) {
        const VulkanSampler* immutableSampler = fActiveGraphicsPipeline->immutableSampler(index);
        if (immutableSampler) {
            this->trackResource(sk_ref_sp<Sampler>(immutableSampler));
        }
        return immutableSampler;
    } else {
        return fSharedContext->globalCache()->getDynamicSampler(desc);
    }
}

bool VulkanCommandBuffer::submit(VkQueue queue, const SubmitInfo& submitInfo, bool includeFence) {
    this->end();

    auto device = fSharedContext->device();
    VkResult err;

    if (includeFence) {
        if (fSubmitFence == VK_NULL_HANDLE) {
            VkFenceCreateInfo fenceInfo = {};
            fenceInfo.sType = VK_STRUCTURE_TYPE_FENCE_CREATE_INFO;
            VULKAN_CALL_RESULT(
                    fSharedContext, err, CreateFence(device, &fenceInfo, nullptr, &fSubmitFence));
            if (err) {
                fSubmitFence = VK_NULL_HANDLE;
                return false;
            }
        } else {
            VULKAN_CALL_RESULT(fSharedContext, err, ResetFences(device, 1, &fSubmitFence));
            SkASSERT(err == VK_SUCCESS);
        }
        SkASSERT(fSubmitFence != VK_NULL_HANDLE);
    }

    int waitCount = fWaitSemaphores.size();
    TArray<VkPipelineStageFlags> vkWaitStages(waitCount);
    for (int i = 0; i < waitCount; ++i) {
        vkWaitStages.push_back(VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT |
                               VK_PIPELINE_STAGE_TRANSFER_BIT);
    }

    VkResult submitResult = submit_to_queue(fSharedContext,
                                            queue,
                                            includeFence ? fSubmitFence : VK_NULL_HANDLE,
                                            waitCount,
                                            fWaitSemaphores.data(),
                                            vkWaitStages.data(),
                                            1,
                                            &fPrimaryCommandBuffer,
                                            fSignalSemaphores.size(),
                                            fSignalSemaphores.data(),
                                            this->isProtected(),
                                            submitInfo.fMarkBoundary,
                                            submitInfo.fFrameID);
    fWaitSemaphores.clear();
    fSignalSemaphores.clear();
    if (submitResult != VK_SUCCESS) {
        FfiSubmitFailureAction act = {};
        skia_rs_graphite_vk_exec_classify_submit_failure(
                static_cast<int32_t>(submitResult),
                fSharedContext->vulkanCaps().sleepAfterLostDeviceWait(),
                &act);

        if (act.wait_queue_idle) {
            VULKAN_CALL(fSharedContext->interface(), QueueWaitIdle(queue));
            if (act.sleep_1ms) {
                std::this_thread::sleep_for(std::chrono::milliseconds(1));
            }
        } else {
            SkASSERT(submitResult == VK_ERROR_OUT_OF_HOST_MEMORY ||
                     submitResult == VK_ERROR_OUT_OF_DEVICE_MEMORY);
        }

        if (act.destroy_fence && fSubmitFence != VK_NULL_HANDLE) {
            VULKAN_CALL(fSharedContext->interface(), DestroyFence(device, fSubmitFence, nullptr));
            fSubmitFence = VK_NULL_HANDLE;
        }
        return false;
    }
    return true;
}

bool VulkanCommandBuffer::isFinished() {
    SkASSERT(!fActive);
    if (VK_NULL_HANDLE == fSubmitFence) {
        return true;
    }

    VkResult err;
    VULKAN_CALL_RESULT_NOCHECK(fSharedContext->interface(), err,
                               GetFenceStatus(fSharedContext->device(), fSubmitFence));
    uint8_t status = skia_rs_graphite_vk_exec_classify_fence_status(static_cast<int32_t>(err));
    if (status == 0) {
        return true;
    } else if (status == 1) {
        return false;
    } else {
        SK_ABORT("Error calling vkGetFenceStatus. Error: %d", err);
        return false;
    }
}

void VulkanCommandBuffer::waitUntilFinished() {
    if (fSubmitFence == VK_NULL_HANDLE) {
        return;
    }
    VkResult result = VK_TIMEOUT;
    while (skia_rs_graphite_vk_exec_should_retry_fence_wait(static_cast<int32_t>(result))) {
        VULKAN_CALL_RESULT_NOCHECK(fSharedContext->interface(),
                                   result,
                                   WaitForFences(fSharedContext->device(),
                                                 1,
                                                 &fSubmitFence,
                                                 /*waitAll=*/true,
                                                 /*timeout=*/UINT64_MAX));
    }
    if (skia_rs_graphite_vk_exec_should_sleep_after_fence_wait(
                static_cast<int32_t>(result),
                fSharedContext->vulkanCaps().sleepAfterLostDeviceWait())) {
        std::this_thread::sleep_for(std::chrono::milliseconds(1));
    }
    if (result != VK_SUCCESS && !fSharedContext->isDeviceLost()) {
        SkDebugf("vkWaitForFences() failed. Error: %d\n", result);
    }
    SkASSERT(VK_SUCCESS == result || VK_ERROR_DEVICE_LOST == result);
    fSharedContext->checkVkResult(result);
}

void VulkanCommandBuffer::pushConstants(const PushConstantInfo& pushConstantInfo,
                                        VkPipelineLayout compatibleLayout) {
    SkASSERT(skia_rs_graphite_vk_exec_validate_push_constants(
            pushConstantInfo.fOffset, pushConstantInfo.fSize));

    VULKAN_CALL(fSharedContext->interface(),
                CmdPushConstants(fPrimaryCommandBuffer,
                                 compatibleLayout,
                                 pushConstantInfo.fShaderStageFlagBits,
                                 pushConstantInfo.fOffset,
                                 pushConstantInfo.fSize,
                                 pushConstantInfo.fValues));
}

bool VulkanCommandBuffer::onAddRenderPass(const RenderPassDesc& rpDesc,
                                          const Texture* colorTexture,
                                          const Texture* resolveTexture,
                                          const Texture* depthStencilTexture,
                                          SkIPoint resolveOffset,
                                          SkIRect viewport,
                                          const DrawPassList& drawPasses) {
    SkASSERT(resolveOffset.isZero());
    for (const auto& drawPass : drawPasses) {
        if (!drawPass->addResourceRefs(fResourceProvider, this)) SK_UNLIKELY {
            return false;
        }

        for (const sk_sp<TextureProxy>& textureProxy : drawPass->sampledTextures()) {
            VulkanTexture* vulkanTexture = const_cast<VulkanTexture*>(
                    static_cast<const VulkanTexture*>(textureProxy->texture()));
            vulkanTexture->setImageLayout(this,
                                          VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                          VK_ACCESS_SHADER_READ_BIT,
                                          VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT);
        }

        if (const TextureProxy* storageProxy = drawPass->storageFallbackTexture()) {
            const Texture* texture = storageProxy->texture();
            SkASSERT(texture);
            auto* vulkanTexture =
                    const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(texture));
            VkPipelineStageFlags stageFlags =
                    skia_rs_graphite_vk_exec_resolve_storage_fallback_stage_flags(
                            PipelineStageFlagsToVkPipelineStageFlags(
                                    drawPass->storageBufferStages()));
            vulkanTexture->setImageLayout(this,
                                          VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                          VK_ACCESS_SHADER_READ_BIT,
                                          stageFlags);
        } else if (!fSharedContext->caps()->storageBufferSupport() &&
                   SkToBool(drawPass->storageBufferStages())) {
            if (const VulkanTexture* nullTex = fResourceProvider->getOrCreateNullTexture()) {
                VulkanTexture* vulkanTexture = const_cast<VulkanTexture*>(nullTex);
                vulkanTexture->setImageLayout(this,
                                              VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                              VK_ACCESS_SHADER_READ_BIT,
                                              VK_PIPELINE_STAGE_VERTEX_SHADER_BIT |
                                              VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT);
                this->trackResource(sk_ref_sp(nullTex));
            }
        }
    }
    if (fDstCopy.first) {
        VulkanTexture* vulkanTexture =
                const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(fDstCopy.first));
        vulkanTexture->setImageLayout(this,
                                      VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                      VK_ACCESS_SHADER_READ_BIT,
                                      VK_PIPELINE_STAGE_FRAGMENT_SHADER_BIT);
    }

    if (!this->beginRenderPass(
                rpDesc, viewport, colorTexture, resolveTexture, depthStencilTexture)) {
        return false;
    }

    this->performOncePerRPUpdates(
            viewport, rpDesc.fDstReadStrategy == DstReadStrategy::kReadFromInput);

    for (const auto& drawPass : drawPasses) {
        this->addDrawPass(drawPass.get());
    }

    this->endRenderPass();
    return true;
}

void VulkanCommandBuffer::performOncePerRPUpdates(SkIRect viewport, bool bindDstAsInputAttachment) {
    UniformManager intrinsicValues{Layout::kStd140};
    CollectIntrinsicUniforms(fSharedContext->caps(), viewport, fDstReadBounds, &intrinsicValues);
    SkSpan<const char> bytes = intrinsicValues.finish();
    SkASSERT(bytes.size_bytes() == VulkanResourceProvider::kIntrinsicConstantSize);

    PushConstantInfo pushConstantInfo;
    pushConstantInfo.fOffset = 0;
    pushConstantInfo.fSize = VulkanResourceProvider::kIntrinsicConstantSize;
    pushConstantInfo.fShaderStageFlagBits = VulkanResourceProvider::kIntrinsicConstantStageFlags;
    pushConstantInfo.fValues = bytes.data();
    this->pushConstants(pushConstantInfo, fResourceProvider->mockPipelineLayout());

    if (bindDstAsInputAttachment) {
        this->updateAndBindInputAttachment(*fTargetTexture,
                                           VulkanGraphicsPipeline::kDstAsInputDescSetIndex,
                                           fResourceProvider->mockPipelineLayout());
    }
}

bool VulkanCommandBuffer::updateAndBindInputAttachment(const VulkanTexture& texture,
                                                       const int setIdx,
                                                       VkPipelineLayout piplineLayout) {
    STArray<1, DescriptorData> inputDesc = {VulkanGraphicsPipeline::GetInputAttachmentDescriptor()};
    sk_sp<VulkanDescriptorSet> set = fResourceProvider->findOrCreateDescriptorSet(
            {&inputDesc.front(), (size_t)inputDesc.size()});
    if (!set) {
        return false;
    }

    VkDescriptorImageInfo textureInfo = {};
    textureInfo.sampler = VK_NULL_HANDLE;
    textureInfo.imageView =
            texture.getImageView(VulkanImageView::Usage::kAttachment)->imageView();
    textureInfo.imageLayout = VK_IMAGE_LAYOUT_GENERAL;

    VkWriteDescriptorSet writeInfo = {};
    writeInfo.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
    writeInfo.dstSet = *set->descriptorSet();
    writeInfo.dstBinding = 0;
    writeInfo.dstArrayElement = 0;
    writeInfo.descriptorCount = 1;
    writeInfo.descriptorType = DsTypeEnumToVkDs(DescriptorType::kInputAttachment);
    writeInfo.pImageInfo = &textureInfo;

    VULKAN_CALL(fSharedContext->interface(),
                UpdateDescriptorSets(fSharedContext->device(),
                                     1,
                                     &writeInfo,
                                     0,
                                     nullptr));

    VULKAN_CALL(fSharedContext->interface(),
                CmdBindDescriptorSets(fPrimaryCommandBuffer,
                                      VK_PIPELINE_BIND_POINT_GRAPHICS,
                                      piplineLayout,
                                      setIdx,
                                      1,
                                      set->descriptorSet(),
                                      0,
                                      nullptr));

    this->trackResource(std::move(set));
    return true;
}

bool VulkanCommandBuffer::loadMSAAFromResolve(const RenderPassDesc& rpDesc,
                                              VulkanTexture& resolveTexture,
                                              SkIRect renderArea) {
    sk_sp<VulkanGraphicsPipeline> loadPipeline =
            fResourceProvider->findOrCreateLoadMSAAPipeline(rpDesc);
    if (!loadPipeline) {
        SKIA_LOG_E("Unable to create pipeline to load resolve texture into MSAA attachment");
        return false;
    }

    this->setViewport(renderArea);
    this->setScissor(renderArea);

    this->bindGraphicsPipeline(loadPipeline.get());

    fBindUniformBuffers = false;
    fBindTextureSamplers = false;

    if (!this->updateAndBindInputAttachment(
            resolveTexture,
            VulkanGraphicsPipeline::kLoadMsaaFromResolveInputDescSetIndex,
            fActiveGraphicsPipeline->layout())) {
        SKIA_LOG_E("Unable to update and bind an input attachment descriptor for loading MSAA "
                   "from resolve");
        return false;
    }

    this->draw(PrimitiveType::kTriangleStrip, /*baseVertex=*/0, /*vertexCount=*/4);

    this->nextSubpass();
    resolveTexture.updateImageLayout(VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL);

    fBindUniformBuffers = true;
    fBindTextureSamplers = true;
    return true;
}

bool VulkanCommandBuffer::beginRenderPass(const RenderPassDesc& rpDesc,
                                          SkIRect viewport,
                                          const Texture* colorTexture,
                                          const Texture* resolveTexture,
                                          const Texture* depthStencilTexture) {
    SkDEBUGCODE(const auto& colorInfo = rpDesc.fColorAttachment;)
    SkDEBUGCODE(const auto& resolveInfo = rpDesc.fColorResolveAttachment;)
    SkDEBUGCODE(const auto& depthStencilInfo = rpDesc.fDepthStencilAttachment;)
    SkASSERT(colorTexture ? colorInfo.isCompatible(colorTexture->textureInfo())
                          : colorInfo.fFormat == TextureFormat::kUnsupported);
    SkASSERT(resolveTexture ? resolveInfo.isCompatible(resolveTexture->textureInfo())
                            : resolveInfo.fFormat == TextureFormat::kUnsupported);
    SkASSERT(depthStencilTexture ? depthStencilInfo.isCompatible(depthStencilTexture->textureInfo())
                                 : depthStencilInfo.fFormat == TextureFormat::kUnsupported);

    fTargetTexture =
            const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(colorTexture));
    VulkanTexture* vulkanResolveTexture =
            const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(resolveTexture));
    VulkanTexture* vulkanDepthStencilTexture =
            const_cast<VulkanTexture*>(static_cast<const VulkanTexture*>(depthStencilTexture));

    const bool loadMSAAFromResolve = RenderPassDescWillLoadMSAAFromResolve(rpDesc);
    if (loadMSAAFromResolve && (!vulkanResolveTexture || !fTargetTexture ||
                                !vulkanResolveTexture->supportsInputAttachmentUsage())) {
        SKIA_LOG_E("Cannot begin render pass. In order to load MSAA from resolve, the color "
                   "attachment must have input attachment usage and both the color and resolve "
                   "attachments must be valid.");
        return false;
    }

    setup_texture_layouts(
            this,
            fTargetTexture,
            vulkanResolveTexture,
            vulkanDepthStencilTexture,
            loadMSAAFromResolve,
            /*rpReadsDstAsInput=*/rpDesc.fDstReadStrategy == DstReadStrategy::kReadFromInput);

    STArray<kMaxNumAttachments, VkClearValue> clearValues;
    gather_clear_values(rpDesc, &clearValues);

    sk_sp<VulkanRenderPass> vulkanRenderPass =
            fResourceProvider->findOrCreateRenderPass(rpDesc, /*compatibleOnly=*/false);
    if (!vulkanRenderPass) {
        SKIA_LOG_W("Could not create Vulkan RenderPass");
        return false;
    }
    this->submitPipelineBarriers();
    this->trackResource(vulkanRenderPass);

    sk_sp<VulkanFramebuffer> framebuffer =
            fResourceProvider->findOrCreateFramebuffer(fSharedContext,
                                                       fTargetTexture,
                                                       vulkanResolveTexture,
                                                       vulkanDepthStencilTexture,
                                                       rpDesc,
                                                       *vulkanRenderPass);
    if (!framebuffer) {
        SKIA_LOG_W("Could not find or create Vulkan Framebuffer");
        return false;
    }

    bool useFullBounds = loadMSAAFromResolve &&
                         fSharedContext->vulkanCaps().mustLoadFullImageForMSAA();

    SkISize framebufferDims = framebuffer->dimensions();
    SkIRect srcBounds = useFullBounds ? SkIRect::MakeSize(framebufferDims) : fRenderAreaBounds;
    VkExtent2D granularity = vulkanRenderPass->granularity();
    FfiIRect outArea = {};
    skia_rs_graphite_vk_exec_compute_render_area(
            {srcBounds.fLeft, srcBounds.fTop, srcBounds.fRight, srcBounds.fBottom},
            granularity.width,
            granularity.height,
            framebufferDims.width(),
            framebufferDims.height(),
            &outArea);
    SkIRect renderArea = SkIRect::MakeLTRB(outArea.left, outArea.top, outArea.right, outArea.bottom);

    VkRenderPassBeginInfo beginInfo = {};
    beginInfo.sType = VK_STRUCTURE_TYPE_RENDER_PASS_BEGIN_INFO;
    beginInfo.renderPass = vulkanRenderPass->renderPass();
    beginInfo.framebuffer = framebuffer->framebuffer();
    beginInfo.renderArea.offset = {renderArea.fLeft, renderArea.fTop};
    beginInfo.renderArea.extent = { (uint32_t)renderArea.width(), (uint32_t)renderArea.height() };
    beginInfo.clearValueCount = clearValues.size();
    beginInfo.pClearValues = clearValues.begin();

    this->submitPipelineBarriers();
    VULKAN_CALL(fSharedContext->interface(),
                CmdBeginRenderPass(fPrimaryCommandBuffer,
                                   &beginInfo,
                                   VK_SUBPASS_CONTENTS_INLINE));
    fActiveRenderPass = true;

    if (loadMSAAFromResolve && !this->loadMSAAFromResolve(rpDesc,
                                                          *vulkanResolveTexture,
                                                          renderArea)) {
        SKIA_LOG_E("Failed to load MSAA from resolve");
        this->endRenderPass();
        return false;
    }

    this->setViewport(viewport);
    this->trackResource(std::move(framebuffer));
    return true;
}

void VulkanCommandBuffer::endRenderPass() {
    SkASSERT(fActive);
    VULKAN_CALL(fSharedContext->interface(), CmdEndRenderPass(fPrimaryCommandBuffer));
    fActiveRenderPass = false;
    fTargetTexture = nullptr;
    fBoundStorageFallbackTexture = nullptr;
}

void VulkanCommandBuffer::addDrawPass(DrawPass* drawPass) {
    if (fSharedContext->caps()->storageBufferSupport()) {
        this->recordBufferBindingInfo(drawPass->storageBufferInfo(), UniformSlot::kStorage);
    } else {
        const TextureProxy* proxy = drawPass->storageFallbackTexture();
        fBoundStorageFallbackTexture = proxy ? proxy->texture() : nullptr;
        fBindUniformBuffers = true;
    }

    for (auto [type, cmdPtr] : drawPass->commands()) {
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
                this->recordBufferBindingInfo(bub->fInfo, bub->fSlot);
                break;
            }
            case DrawPassCommands::Type::kBindStaticDataBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindStaticDataBuffer*>(cmdPtr);
                this->bindInputBuffer(bdb->fStaticData.fBuffer, bdb->fStaticData.fOffset,
                                      VulkanGraphicsPipeline::kStaticDataBufferIndex);
                break;
            }
            case DrawPassCommands::Type::kBindAppendDataBuffer: {
                auto bdb = static_cast<DrawPassCommands::BindAppendDataBuffer*>(cmdPtr);
                this->bindInputBuffer(bdb->fAppendData.fBuffer, bdb->fAppendData.fOffset,
                                      VulkanGraphicsPipeline::kAppendDataBufferIndex);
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
                this->recordTextureAndSamplerDescSet(drawPass, bts);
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
                auto barrierCmd = static_cast<DrawPassCommands::AddBarrier*>(cmdPtr);
                this->addBarrier(barrierCmd->fType);
                break;
            }
        }
    }
}

void VulkanCommandBuffer::bindGraphicsPipeline(const GraphicsPipeline* graphicsPipeline) {
    SkASSERT(fActiveRenderPass);
    const auto* previousGraphicsPipeline = fActiveGraphicsPipeline;
    fActiveGraphicsPipeline = static_cast<const VulkanGraphicsPipeline*>(graphicsPipeline);
    VULKAN_CALL(fSharedContext->interface(), CmdBindPipeline(fPrimaryCommandBuffer,
                                                             VK_PIPELINE_BIND_POINT_GRAPHICS,
                                                             fActiveGraphicsPipeline->pipeline()));
    fBindUniformBuffers = true;

    fActiveGraphicsPipeline->updateDynamicState(
            fSharedContext, fPrimaryCommandBuffer, previousGraphicsPipeline);
}

void VulkanCommandBuffer::setBlendConstants(std::array<float, 4> blendConstants) {
    SkASSERT(fActive);
    if (fCachedBlendConstant != blendConstants) {
        VULKAN_CALL(fSharedContext->interface(),
                    CmdSetBlendConstants(fPrimaryCommandBuffer, blendConstants.data()));
        fCachedBlendConstant = blendConstants;
    }
}

void VulkanCommandBuffer::addBarrier(BarrierType type) {
    SkASSERT(fTargetTexture);

    FfiDrawBarrierParams params = {};
    if (!skia_rs_graphite_vk_exec_draw_barrier_params(
                static_cast<uint8_t>(type),
                fSharedContext->vulkanCaps().isInputAttachmentReadCoherent(),
                &params)) {
        return;
    }

    VkImageMemoryBarrier imageMemoryBarrier = {
            VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
            nullptr,
            params.src_access_mask,
            params.dst_access_mask,
            VK_IMAGE_LAYOUT_GENERAL,
            VK_IMAGE_LAYOUT_GENERAL,
            VK_QUEUE_FAMILY_IGNORED,
            VK_QUEUE_FAMILY_IGNORED,
            fTargetTexture->vkImage(),
            { VK_IMAGE_ASPECT_COLOR_BIT, 0, 1, 0, 1 }};
    this->addImageMemoryBarrier(params.src_stage_mask,
                                params.dst_stage_mask,
                                /*byRegion=*/true,
                                &imageMemoryBarrier);
}

void VulkanCommandBuffer::recordBufferBindingInfo(const BindBufferInfo& info, UniformSlot slot) {
    int32_t idx = skia_rs_graphite_vk_exec_uniform_slot_to_buffer_index(
            static_cast<uint32_t>(slot));
    SkASSERT(idx >= 0);
    unsigned int bufferIndex = idx >= 0 ? static_cast<unsigned int>(idx) : 0;
    fUniformBuffersToBind[bufferIndex] = info;
    fBindUniformBuffers = true;
}

void VulkanCommandBuffer::syncDescriptorSets() {
    if (fBindUniformBuffers) {
        this->bindUniformBuffers();
        fBindTextureSamplers = true;
    }
    if (fBindTextureSamplers) {
        this->bindTextureSamplers();
    }
}

void VulkanCommandBuffer::bindUniformBuffers() {
    fBindUniformBuffers = false;
    using Pipeline = VulkanGraphicsPipeline;

    const bool hasCombinedUbo =
            fActiveGraphicsPipeline->hasCombinedUniforms() &&
            fUniformBuffersToBind[Pipeline::kCombinedUniformIndex].fBuffer;
    const bool hasStorageSlot = fActiveGraphicsPipeline->usesStorageBuffer();

    if (!hasCombinedUbo && !hasStorageSlot) {
        return;
    }

    skia_private::STArray<2, DescriptorData> uniformDescriptorData;
    skia_private::STArray<2, uint32_t> dynamicOffsets;

    const VulkanBuffer* vulkanBuffer = nullptr;
    uint32_t combinedUboSize = 0;
    if (hasCombinedUbo) {
        const auto& combinedUboInfo = fUniformBuffersToBind[Pipeline::kCombinedUniformIndex];
        vulkanBuffer = static_cast<const VulkanBuffer*>(combinedUboInfo.fBuffer);
        combinedUboSize = combinedUboInfo.fSize;

        DescriptorType uniformBufferType =
                fSharedContext->caps()->storageBufferSupport()
                        ? DescriptorType::kStorageBufferDynamic
                        : DescriptorType::kUniformBufferDynamic;

        SkASSERT(uniformBufferType != DescriptorType::kStorageBufferDynamic ||
                 vulkanBuffer->bufferUsageFlags() | VK_BUFFER_USAGE_STORAGE_BUFFER_BIT);

        uniformDescriptorData.push_back({
                uniformBufferType,
                1,
                Pipeline::kCombinedUniformIndex,
                PipelineStageFlags::kVertexShader | PipelineStageFlags::kFragmentShader });
        dynamicOffsets.push_back(combinedUboInfo.fOffset);
    }

    if (hasStorageSlot) {
        if (fSharedContext->caps()->storageBufferSupport()) {
            uniformDescriptorData.push_back({DescriptorType::kStorageBufferDynamic,
                                             1,
                                             Pipeline::kStorageBufferIndex,
                                             fActiveGraphicsPipeline->storageBufferStages()});
            dynamicOffsets.push_back(fUniformBuffersToBind[Pipeline::kStorageBufferIndex].fOffset);
        } else {
            uniformDescriptorData.push_back({DescriptorType::kTexture,
                                             1,
                                             Pipeline::kStorageBufferIndex,
                                             fActiveGraphicsPipeline->storageBufferStages()});
        }
    }

    sk_sp<VulkanDescriptorSet> descSet;
    if (hasStorageSlot || !vulkanBuffer ||
        !(descSet = vulkanBuffer->getCachedSingleBufferDescriptorSet(combinedUboSize))) {

        descSet = fResourceProvider->findOrCreateDescriptorSet(uniformDescriptorData);
        if (!descSet) {
            SKIA_LOG_E("Unable to find or create uniform descriptor set");
            return;
        }

        update_uniform_descriptor_set(uniformDescriptorData,
                                      fUniformBuffersToBind,
                                      fBoundStorageFallbackTexture,
                                      *descSet->descriptorSet(),
                                      fResourceProvider,
                                      fSharedContext);

        if (!hasStorageSlot && vulkanBuffer) {
            const_cast<VulkanBuffer*>(vulkanBuffer)->
                    addCachedSingleBufferDescriptorSet(combinedUboSize, descSet);
        }
    }

    VULKAN_CALL(fSharedContext->interface(),
                CmdBindDescriptorSets(fPrimaryCommandBuffer,
                                      VK_PIPELINE_BIND_POINT_GRAPHICS,
                                      fActiveGraphicsPipeline->layout(),
                                      Pipeline::kUniformBufferDescSetIndex,
                                      1,
                                      descSet->descriptorSet(),
                                      dynamicOffsets.size(),
                                      dynamicOffsets.data()));

    this->trackResource(std::move(descSet));
}

void VulkanCommandBuffer::bindInputBuffer(const Buffer* inputBuffer, VkDeviceSize offset,
                                          uint32_t binding) {
    if (inputBuffer) {
        SkASSERT(inputBuffer->isProtected() == Protected::kNo);
        VkBuffer vkBuffer = static_cast<const VulkanBuffer*>(inputBuffer)->vkBuffer();
        SkASSERT(vkBuffer != VK_NULL_HANDLE);
        VULKAN_CALL(fSharedContext->interface(), CmdBindVertexBuffers(fPrimaryCommandBuffer,
                                                                      binding,
                                                                      1,
                                                                      &vkBuffer,
                                                                      &offset));
    }
}

void VulkanCommandBuffer::bindIndexBuffer(const Buffer* indexBuffer, size_t offset) {
    if (indexBuffer) {
        SkASSERT(indexBuffer->isProtected() == Protected::kNo);
        VkBuffer vkBuffer = static_cast<const VulkanBuffer*>(indexBuffer)->vkBuffer();
        SkASSERT(vkBuffer != VK_NULL_HANDLE);
        VULKAN_CALL(fSharedContext->interface(), CmdBindIndexBuffer(fPrimaryCommandBuffer,
                                                                     vkBuffer,
                                                                     offset,
                                                                     VK_INDEX_TYPE_UINT16));
    }
}

void VulkanCommandBuffer::bindIndirectBuffer(const Buffer* indirectBuffer, size_t offset) {
    if (indirectBuffer) {
        SkASSERT(indirectBuffer->isProtected() == Protected::kNo);
        fBoundIndirectBuffer = static_cast<const VulkanBuffer*>(indirectBuffer)->vkBuffer();
        fBoundIndirectBufferOffset = offset;
    } else {
        fBoundIndirectBuffer = VK_NULL_HANDLE;
        fBoundIndirectBufferOffset = 0;
    }
}

void VulkanCommandBuffer::recordTextureAndSamplerDescSet(
        const DrawPass* drawPass, const DrawPassCommands::BindTexturesAndSamplers* command) {
    SkASSERT(SkToBool(drawPass) == SkToBool(command));
    SkASSERT(fActiveGraphicsPipeline);
    auto resetTextureAndSamplerState = [&]() {
        fNumTextureSamplers = 0;
        fTextureSamplerDescSetToBind = VK_NULL_HANDLE;
        fBindTextureSamplers = false;
    };

    bool hasDstCopy = fActiveGraphicsPipeline->dstReadStrategy() == DstReadStrategy::kTextureCopy;
    int numTexSamplers = (command ? command->fNumTexSamplers : 0) + hasDstCopy;
    if (numTexSamplers == 0) {
        resetTextureAndSamplerState();
        return;
    }

    sk_sp<VulkanDescriptorSet> set;
    const VulkanTexture* singleTexture = nullptr;
    sk_sp<Sampler> singleSampler = nullptr;
    if (numTexSamplers == 1) {
        SkASSERT(hasDstCopy || command);
        singleTexture = static_cast<const VulkanTexture*>(
                hasDstCopy ? fDstCopy.first : command->fTextures[0]->texture());
        singleSampler = sk_ref_sp<Sampler>(hasDstCopy ? fDstCopy.second : getSampler(command, 0));
        SkASSERT(singleTexture && singleSampler);
        set = singleTexture->getCachedSingleTextureDescriptorSet(singleSampler.get());
    }

    if (!set) {
        TArray<DescriptorData> descriptors(numTexSamplers);
        if (command) {
            for (int i = 0; i < command->fNumTexSamplers; i++) {
                const Sampler* immutableSampler = fActiveGraphicsPipeline->immutableSampler(i);
                SkASSERT(SkToBool(immutableSampler) ==
                         SK_UNSAFE_TODO(command->fSamplers[i].isImmutable()));
                descriptors.push_back({DescriptorType::kCombinedTextureSampler,
                                       1,
                                       i,
                                       PipelineStageFlags::kFragmentShader,
                                       immutableSampler});
            }
        }
        if (hasDstCopy) {
            descriptors.push_back({DescriptorType::kCombinedTextureSampler,
                                   1,
                                   numTexSamplers - 1,
                                   PipelineStageFlags::kFragmentShader,
                                   nullptr});
        }
        SkASSERT(descriptors.size() == numTexSamplers);
        set = fResourceProvider->findOrCreateDescriptorSet(
                {&descriptors.front(), (size_t)descriptors.size()});
        if (!set) {
            SKIA_LOG_E("Unable to find or create descriptor set");
            resetTextureAndSamplerState();
            return;
        }

        TArray<VkWriteDescriptorSet> writeDescriptorSets(numTexSamplers);
        TArray<VkDescriptorImageInfo> descriptorImageInfos(numTexSamplers);
        if (command) {
            for (int i = 0; i < command->fNumTexSamplers; ++i) {
                auto texture = static_cast<const VulkanTexture*>(
                        SK_UNSAFE_TODO(command->fTextures[i]->texture()));
                if (!texture) {
                    SKIA_LOG_E("Invalid texture in BindTexturesAndSamplers command.");
                    resetTextureAndSamplerState();
                    return;
                }

                if (SK_UNSAFE_TODO(command->fSamplers[i].isImmutable())) {
                    populate_write_info(set.get(), descriptorImageInfos, writeDescriptorSets,
                                        texture, nullptr, i);
                } else {
                    auto sampler = static_cast<const VulkanSampler*>(
                            fSharedContext->globalCache()->getDynamicSampler(
                                    SK_UNSAFE_TODO(command->fSamplers[i])));
                    if (!sampler) {
                        SKIA_LOG_E("Invalid dynamic sampler.");
                        resetTextureAndSamplerState();
                        return;
                    }
                    populate_write_info(set.get(), descriptorImageInfos, writeDescriptorSets,
                                        texture, sampler, i);
                }
            }
        }

        if (fActiveGraphicsPipeline->dstReadStrategy() == DstReadStrategy::kTextureCopy) {
            auto texture = static_cast<const VulkanTexture*>(fDstCopy.first);
            auto sampler = static_cast<const VulkanSampler*>(fDstCopy.second);
            if (!texture || !sampler) {
                SKIA_LOG_E("Invalid texture or sampler for dst-copy path.");
                resetTextureAndSamplerState();
                return;
            }
            populate_write_info(set.get(), descriptorImageInfos, writeDescriptorSets,
                                texture, sampler, numTexSamplers - 1);
        }

        SkASSERT(writeDescriptorSets.size() == numTexSamplers);
        VULKAN_CALL(fSharedContext->interface(),
                    UpdateDescriptorSets(fSharedContext->device(),
                                         writeDescriptorSets.size(),
                                         writeDescriptorSets.begin(),
                                         0,
                                         nullptr));

        if (numTexSamplers == 1) {
            SkASSERT(singleTexture && singleSampler);
            singleTexture->addCachedSingleTextureDescriptorSet(set, singleSampler);
        }
    }

    fTextureSamplerDescSetToBind = *set->descriptorSet();
    fBindTextureSamplers = true;
    fNumTextureSamplers = numTexSamplers;
    this->trackResource(std::move(set));
}

void VulkanCommandBuffer::bindTextureSamplers() {
    fBindTextureSamplers = false;
    if (fTextureSamplerDescSetToBind != VK_NULL_HANDLE &&
        fActiveGraphicsPipeline->numFragTexturesAndSamplers() == fNumTextureSamplers) {
        VULKAN_CALL(fSharedContext->interface(),
                    CmdBindDescriptorSets(fPrimaryCommandBuffer,
                                          VK_PIPELINE_BIND_POINT_GRAPHICS,
                                          fActiveGraphicsPipeline->layout(),
                                          VulkanGraphicsPipeline::kTextureBindDescSetIndex,
                                          1,
                                          &fTextureSamplerDescSetToBind,
                                          0,
                                          nullptr));
    }
}

void VulkanCommandBuffer::setScissor(const Scissor& scissor) {
    this->setScissor(scissor.getRect(fReplayTranslation, fRenderAreaBounds));
}

void VulkanCommandBuffer::setScissor(const SkIRect& rect) {
    VkRect2D scissor = {
            {rect.x(), rect.y()},
            {static_cast<unsigned int>(rect.width()), static_cast<unsigned int>(rect.height())}};
    VULKAN_CALL(fSharedContext->interface(),
                CmdSetScissor(fPrimaryCommandBuffer, 0, 1, &scissor));
}

void VulkanCommandBuffer::draw(PrimitiveType,
                               unsigned int baseVertex,
                               unsigned int vertexCount) {
    SkASSERT(fActiveRenderPass);
    this->syncDescriptorSets();
    VULKAN_CALL(fSharedContext->interface(),
                CmdDraw(fPrimaryCommandBuffer, vertexCount, 1, baseVertex, 0));
}

void VulkanCommandBuffer::drawIndexed(PrimitiveType,
                                      unsigned int baseIndex,
                                      unsigned int indexCount,
                                      unsigned int baseVertex) {
    SkASSERT(fActiveRenderPass);
    this->syncDescriptorSets();
    VULKAN_CALL(fSharedContext->interface(),
                CmdDrawIndexed(fPrimaryCommandBuffer, indexCount, 1, baseIndex, baseVertex, 0));
}

void VulkanCommandBuffer::drawInstanced(PrimitiveType,
                                        unsigned int baseVertex,
                                        unsigned int vertexCount,
                                        unsigned int baseInstance,
                                        unsigned int instanceCount) {
    SkASSERT(fActiveRenderPass);
    this->syncDescriptorSets();
    VULKAN_CALL(fSharedContext->interface(),
                CmdDraw(fPrimaryCommandBuffer,
                        vertexCount,
                        instanceCount,
                        baseVertex,
                        baseInstance));
}

void VulkanCommandBuffer::drawIndexedInstanced(PrimitiveType,
                                               unsigned int baseIndex,
                                               unsigned int indexCount,
                                               unsigned int baseVertex,
                                               unsigned int baseInstance,
                                               unsigned int instanceCount) {
    SkASSERT(fActiveRenderPass);
    this->syncDescriptorSets();
    VULKAN_CALL(fSharedContext->interface(),
                CmdDrawIndexed(fPrimaryCommandBuffer,
                               indexCount,
                               instanceCount,
                               baseIndex,
                               baseVertex,
                               baseInstance));
}

void VulkanCommandBuffer::drawIndirect(PrimitiveType) {
    SkASSERT(fActiveRenderPass);
    this->syncDescriptorSets();
    VULKAN_CALL(fSharedContext->interface(),
                CmdDrawIndirect(fPrimaryCommandBuffer,
                                fBoundIndirectBuffer,
                                fBoundIndirectBufferOffset,
                                1,
                                0));
}

void VulkanCommandBuffer::drawIndexedIndirect(PrimitiveType) {
    SkASSERT(fActiveRenderPass);
    this->syncDescriptorSets();
    VULKAN_CALL(fSharedContext->interface(),
                CmdDrawIndexedIndirect(fPrimaryCommandBuffer,
                                       fBoundIndirectBuffer,
                                       fBoundIndirectBufferOffset,
                                       1,
                                       0));
}

bool VulkanCommandBuffer::bindDispatchResources(const DispatchGroup& group,
                                                const DispatchGroup::Dispatch& dispatch) {
    SkASSERT(fActiveComputePipeline);

    if (dispatch.fBindings.empty()) {
        return true;
    }

    sk_sp<VulkanDescriptorSet> descSet =
            fResourceProvider->findOrCreateDescriptorSet(fActiveComputePipeline->descriptorData());
    if (!descSet) {
        SKIA_LOG_E("Unable to find or create compute descriptor set");
        return false;
    }

    struct BindingWrite {
        VkDescriptorType fType = VK_DESCRIPTOR_TYPE_MAX_ENUM;
        VkDescriptorBufferInfo fBufferInfo = {};
        VkDescriptorImageInfo fImageInfo = {};
        bool fHasBuffer = false;
        bool fHasTexture = false;
        bool fHasSampler = false;
    };

    size_t numBindings = fActiveComputePipeline->descriptorData().size();
    constexpr int kInlineBindings = 8;
    STArray<kInlineBindings, BindingWrite> bindingWrites;
    bindingWrites.resize(numBindings);
    for (size_t i = 0; i < numBindings; ++i) {
        bindingWrites[i].fType = fActiveComputePipeline->bindingType(i);
    }

    for (const ResourceBinding& binding : dispatch.fBindings) {
        SkASSERT(binding.fIndex < SkTo<uint32_t>(bindingWrites.size()));
        BindingWrite& bWrite = bindingWrites[binding.fIndex];

        if (const BindBufferInfo* buffer = std::get_if<BindBufferInfo>(&binding.fResource)) {
            if (!buffer->fBuffer) {
                SKIA_LOG_E("Encountered null buffer binding for compute dispatch");
                return false;
            }
            SkASSERT(buffer->fSize > 0);
#if defined(SK_DEBUG)
            if (bWrite.fType == VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER) {
                SkASSERT(buffer->fSize <= fSharedContext->vulkanCaps().maxUniformBufferRange());
            } else if (bWrite.fType == VK_DESCRIPTOR_TYPE_STORAGE_BUFFER) {
                SkASSERT(buffer->fSize <= fSharedContext->vulkanCaps().maxStorageBufferRange());
            }
#endif
            const auto* vkBuffer = static_cast<const VulkanBuffer*>(buffer->fBuffer);
            bWrite.fBufferInfo.buffer = vkBuffer->vkBuffer();
            bWrite.fBufferInfo.offset = buffer->fOffset;
            bWrite.fBufferInfo.range = buffer->fSize;
            bWrite.fHasBuffer = true;
            VkAccessFlags accessFlags = fActiveComputePipeline->bufferAccessFlags(binding.fIndex);
            SkASSERT(accessFlags != 0);
            vkBuffer->setBufferAccess(this, accessFlags, VK_PIPELINE_STAGE_COMPUTE_SHADER_BIT);
        } else if (const TextureIndex* texIdx = std::get_if<TextureIndex>(&binding.fResource)) {
            const auto* texture =
                    static_cast<const VulkanTexture*>(group.getTexture(texIdx->fValue));
            SkASSERT(texture);
            FfiImageLayoutTransition t = {};
            skia_rs_graphite_vk_exec_compute_dispatch_texture_transition(
                    static_cast<uint32_t>(bWrite.fType), &t);
            const_cast<VulkanTexture*>(texture)->setImageLayout(
                    this,
                    static_cast<VkImageLayout>(t.layout),
                    t.access_mask,
                    t.stage_flags);
            bWrite.fImageInfo.imageLayout = static_cast<VkImageLayout>(t.layout);
            bWrite.fImageInfo.imageView =
                    texture->getImageView(VulkanImageView::Usage::kShaderInput)->imageView();
            bWrite.fHasTexture = true;
        } else if (const SamplerIndex* samplerIdx = std::get_if<SamplerIndex>(&binding.fResource)) {
            const auto* sampler =
                    static_cast<const VulkanSampler*>(group.getSampler(samplerIdx->fValue));
            SkASSERT(sampler);
            bWrite.fImageInfo.sampler = sampler->vkSampler();
            bWrite.fHasSampler = true;
        }
    }

    STArray<kInlineBindings, VkWriteDescriptorSet> writes;
    writes.reserve_exact(bindingWrites.size());
    const auto& descData = fActiveComputePipeline->descriptorData();
    for (int i = 0; i < bindingWrites.size(); ++i) {
        BindingWrite& bWrite = bindingWrites[i];
        VkWriteDescriptorSet write = {};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.dstSet = *descSet->descriptorSet();
        write.dstBinding = descData[i].fBindingIndex;
        write.dstArrayElement = 0;
        write.descriptorCount = 1;
        write.descriptorType = bWrite.fType;

        if (bWrite.fHasBuffer) {
            write.pBufferInfo = &bWrite.fBufferInfo;
            writes.push_back(write);
        } else if (bWrite.fHasTexture || bWrite.fHasSampler) {
            SkASSERT(bWrite.fType != VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER ||
                     (bWrite.fHasTexture && bWrite.fHasSampler));
            write.pImageInfo = &bWrite.fImageInfo;
            writes.push_back(write);
        }
    }

    if (!writes.empty()) {
        VULKAN_CALL(fSharedContext->interface(),
                    UpdateDescriptorSets(fSharedContext->device(),
                                         writes.size(),
                                         writes.data(),
                                         0,
                                         nullptr));
    }

    VULKAN_CALL(fSharedContext->interface(),
                CmdBindDescriptorSets(fPrimaryCommandBuffer,
                                      VK_PIPELINE_BIND_POINT_COMPUTE,
                                      fActiveComputePipeline->vkPipelineLayout(),
                                      0,
                                      1,
                                      descSet->descriptorSet(),
                                      0,
                                      nullptr));

    this->trackResource(std::move(descSet));
    return true;
}

bool VulkanCommandBuffer::onAddComputePass(DispatchGroupSpan groups) {
    for (const auto& group : groups) {
        group->addResourceRefs(this);
        for (const auto& dispatch : group->dispatches()) {
            const ComputePipeline* pipeline = group->getPipeline(dispatch.fPipelineIndex);
            if (!pipeline) {
                fActiveComputePipeline = nullptr;
                return false;
            }
            const auto* vkComputePipeline = static_cast<const VulkanComputePipeline*>(pipeline);
            if (fActiveComputePipeline != vkComputePipeline) {
                fActiveComputePipeline = vkComputePipeline;
                VULKAN_CALL(fSharedContext->interface(),
                            CmdBindPipeline(fPrimaryCommandBuffer,
                                            VK_PIPELINE_BIND_POINT_COMPUTE,
                                            vkComputePipeline->vkPipeline()));
            }

            if (!this->bindDispatchResources(*group, dispatch)) {
                fActiveComputePipeline = nullptr;
                return false;
            }

            if (const BindBufferInfo* indirect =
                        std::get_if<BindBufferInfo>(&dispatch.fGlobalSizeOrIndirect)) {
                const auto* indirectBuffer = static_cast<const VulkanBuffer*>(indirect->fBuffer);
                indirectBuffer->setBufferAccess(this,
                                                VK_ACCESS_INDIRECT_COMMAND_READ_BIT,
                                                VK_PIPELINE_STAGE_DRAW_INDIRECT_BIT);
            }

            this->submitPipelineBarriers();

            if (const WorkgroupSize* globalSize =
                        std::get_if<WorkgroupSize>(&dispatch.fGlobalSizeOrIndirect)) {
                VULKAN_CALL(fSharedContext->interface(),
                            CmdDispatch(fPrimaryCommandBuffer,
                                        globalSize->fWidth,
                                        globalSize->fHeight,
                                        globalSize->fDepth));
            } else {
                SkASSERT(std::holds_alternative<BindBufferInfo>(dispatch.fGlobalSizeOrIndirect));
                const BindBufferInfo& indirect =
                        *std::get_if<BindBufferInfo>(&dispatch.fGlobalSizeOrIndirect);
                const auto* indirectBuffer = static_cast<const VulkanBuffer*>(indirect.fBuffer);
                VULKAN_CALL(fSharedContext->interface(),
                            CmdDispatchIndirect(fPrimaryCommandBuffer,
                                                indirectBuffer->vkBuffer(),
                                                indirect.fOffset));
            }
        }
    }
    fActiveComputePipeline = nullptr;
    return true;
}

bool VulkanCommandBuffer::onCopyBufferToBuffer(const Buffer* srcBuffer,
                                               size_t srcOffset,
                                               const Buffer* dstBuffer,
                                               size_t dstOffset,
                                               size_t size) {
    auto vkSrcBuffer = static_cast<const VulkanBuffer*>(srcBuffer);
    auto vkDstBuffer = static_cast<const VulkanBuffer*>(dstBuffer);

    SkASSERT(vkSrcBuffer->bufferUsageFlags() & VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
    SkASSERT(vkDstBuffer->bufferUsageFlags() & VK_BUFFER_USAGE_TRANSFER_DST_BIT);

    vkSrcBuffer->setBufferAccess(this, VK_ACCESS_TRANSFER_READ_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    vkDstBuffer->setBufferAccess(
            this, VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);

    VkBufferCopy region = {};
    region.srcOffset = srcOffset;
    region.dstOffset = dstOffset;
    region.size = size;

    this->submitPipelineBarriers();

    VULKAN_CALL(fSharedContext->interface(),
                CmdCopyBuffer(fPrimaryCommandBuffer,
                              vkSrcBuffer->vkBuffer(),
                              vkDstBuffer->vkBuffer(),
                              1,
                              &region));

    uint32_t dstAccess = 0;
    uint32_t dstStageMask = 0;
    if (!skia_rs_graphite_vk_exec_post_copy_buffer_access(
                vkDstBuffer->bufferUsageFlags(),
                vkDstBuffer->bufferUsedForCpuRead(),
                &dstAccess,
                &dstStageMask)) {
        SkDEBUGFAIL("Unhandled type of buffer to buffer copy\n");
        return false;
    }
    SkASSERT(dstAccess);
    vkDstBuffer->setBufferAccess(this, dstAccess, dstStageMask);

    return true;
}

bool VulkanCommandBuffer::onCopyTextureToBuffer(const Texture* texture,
                                                SkIRect srcRect,
                                                const Buffer* buffer,
                                                size_t bufferOffset,
                                                size_t bufferRowBytes) {
    const VulkanTexture* srcTexture = static_cast<const VulkanTexture*>(texture);
    auto dstBuffer = static_cast<const VulkanBuffer*>(buffer);
    SkASSERT(dstBuffer->bufferUsageFlags() & VK_BUFFER_USAGE_TRANSFER_DST_BIT);

    const size_t bytesPerBlock = TextureFormatBytesPerBlock(
            TextureInfoPriv::ViewFormat(srcTexture->textureInfo()));

    VkBufferImageCopy region = {};
    region.bufferOffset = bufferOffset;
    region.bufferRowLength = skia_rs_graphite_vk_exec_compute_buffer_row_length(
            bufferRowBytes, bytesPerBlock, 1);
    region.bufferImageHeight = 0;
    region.imageSubresource = { VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1 };
    region.imageOffset = { srcRect.left(), srcRect.top(), 0 };
    region.imageExtent = { (uint32_t)srcRect.width(), (uint32_t)srcRect.height(), 1 };

    const_cast<VulkanTexture*>(srcTexture)->setImageLayout(this,
                                                           VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                                           VK_ACCESS_TRANSFER_READ_BIT,
                                                           VK_PIPELINE_STAGE_TRANSFER_BIT);
    const_cast<VulkanBuffer*>(dstBuffer)->setBufferAccess(this,
                                                          VK_ACCESS_TRANSFER_WRITE_BIT,
                                                          VK_PIPELINE_STAGE_TRANSFER_BIT);

    this->submitPipelineBarriers();

    VULKAN_CALL(fSharedContext->interface(),
                CmdCopyImageToBuffer(fPrimaryCommandBuffer,
                                     srcTexture->vkImage(),
                                     VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                     dstBuffer->vkBuffer(),
                                     1,
                                     &region));
    return true;
}

bool VulkanCommandBuffer::onCopyBufferToTexture(const Buffer* buffer,
                                                const Texture* texture,
                                                const BufferTextureCopyData* copyData,
                                                int count) {
    auto srcBuffer = static_cast<const VulkanBuffer*>(buffer);
    SkASSERT(srcBuffer->bufferUsageFlags() & VK_BUFFER_USAGE_TRANSFER_SRC_BIT);
    const VulkanTexture* dstTexture = static_cast<const VulkanTexture*>(texture);

    TextureFormat format = TextureInfoPriv::ViewFormat(dstTexture->textureInfo());
    int bytesPerBlock = TextureFormatBytesPerBlock(format);
    SkISize oneBlockDims = CompressedDimensions(TextureFormatCompressionType(format), {1, 1});

    TArray<VkBufferImageCopy> regions(count);
    for (int i = 0; i < count; ++i) {
        VkBufferImageCopy& region = regions.push_back();
        region = {};
        region.bufferOffset = SK_UNSAFE_TODO(copyData[i].fBufferOffset);
        region.bufferRowLength = skia_rs_graphite_vk_exec_compute_buffer_row_length(
                SK_UNSAFE_TODO(copyData[i].fBufferRowBytes),
                static_cast<size_t>(bytesPerBlock),
                oneBlockDims.fWidth);
        region.bufferImageHeight = 0;
        region.imageSubresource = {
                VK_IMAGE_ASPECT_COLOR_BIT, SK_UNSAFE_TODO(copyData[i].fMipLevel), 0, 1};
        region.imageOffset = {SK_UNSAFE_TODO(copyData[i].fRect.left()),
                              SK_UNSAFE_TODO(copyData[i].fRect.top()),
                              0};
        region.imageExtent = {(uint32_t)SK_UNSAFE_TODO(copyData[i].fRect.width()),
                              (uint32_t)SK_UNSAFE_TODO(copyData[i].fRect.height()),
                              1};
    }

    const_cast<VulkanTexture*>(dstTexture)->setImageLayout(this,
                                                           VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                                           VK_ACCESS_TRANSFER_WRITE_BIT,
                                                           VK_PIPELINE_STAGE_TRANSFER_BIT);

    this->submitPipelineBarriers();

    VULKAN_CALL(fSharedContext->interface(),
                CmdCopyBufferToImage(fPrimaryCommandBuffer,
                                     srcBuffer->vkBuffer(),
                                     dstTexture->vkImage(),
                                     VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                     regions.size(),
                                     regions.begin()));
    return true;
}

bool VulkanCommandBuffer::onCopyTextureToTexture(const Texture* src,
                                                 SkIRect srcRect,
                                                 const Texture* dst,
                                                 SkIPoint dstPoint,
                                                 int mipLevel) {
    const VulkanTexture* srcTexture = static_cast<const VulkanTexture*>(src);
    const VulkanTexture* dstTexture = static_cast<const VulkanTexture*>(dst);

    VkImageCopy copyRegion = {};
    copyRegion.srcSubresource = { VK_IMAGE_ASPECT_COLOR_BIT, 0, 0, 1 };
    copyRegion.srcOffset = { srcRect.fLeft, srcRect.fTop, 0 };
    copyRegion.dstSubresource = { VK_IMAGE_ASPECT_COLOR_BIT, (uint32_t)mipLevel, 0, 1 };
    copyRegion.dstOffset = { dstPoint.fX, dstPoint.fY, 0 };
    copyRegion.extent = { (uint32_t)srcRect.width(), (uint32_t)srcRect.height(), 1 };

    const_cast<VulkanTexture*>(srcTexture)->setImageLayout(this,
                                                           VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                                                           VK_ACCESS_TRANSFER_READ_BIT,
                                                           VK_PIPELINE_STAGE_TRANSFER_BIT);
    const_cast<VulkanTexture*>(dstTexture)->setImageLayout(this,
                                                           VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                                                           VK_ACCESS_TRANSFER_WRITE_BIT,
                                                           VK_PIPELINE_STAGE_TRANSFER_BIT);

    this->submitPipelineBarriers();

    VULKAN_CALL(fSharedContext->interface(),
                CmdCopyImage(fPrimaryCommandBuffer,
                             srcTexture->vkImage(),
                             VK_IMAGE_LAYOUT_TRANSFER_SRC_OPTIMAL,
                             dstTexture->vkImage(),
                             VK_IMAGE_LAYOUT_TRANSFER_DST_OPTIMAL,
                             1,
                             &copyRegion));

    return true;
}

bool VulkanCommandBuffer::onSynchronizeBufferToCpu(const Buffer* buffer, bool* outDidResultInWork) {
    static_cast<const VulkanBuffer*>(buffer)->setBufferAccess(this,
                                                              VK_ACCESS_HOST_READ_BIT,
                                                              VK_PIPELINE_STAGE_HOST_BIT);

    *outDidResultInWork = true;
    return true;
}

bool VulkanCommandBuffer::onClearBuffer(const Buffer* buffer, size_t offset, size_t size) {
    SkASSERT(fActive);
    SkASSERT(!fActiveRenderPass);

    const auto* vkBuffer = static_cast<const VulkanBuffer*>(buffer);
    uint8_t dec = skia_rs_graphite_vk_exec_decide_clear_buffer(
            offset, size, vkBuffer->size(), vkBuffer->bufferUsageFlags());
    if (dec == 0) {
        return true;
    }
    SkASSERT(dec == 1);

    vkBuffer->setBufferAccess(this, VK_ACCESS_TRANSFER_WRITE_BIT, VK_PIPELINE_STAGE_TRANSFER_BIT);
    this->submitPipelineBarriers();

    VULKAN_CALL(fSharedContext->interface(),
                CmdFillBuffer(fPrimaryCommandBuffer,
                              vkBuffer->vkBuffer(),
                              offset,
                              size,
                              0));

    return true;
}

void VulkanCommandBuffer::addBufferMemoryBarrier(VkPipelineStageFlags srcStageMask,
                                                 VkPipelineStageFlags dstStageMask,
                                                 VkBufferMemoryBarrier* barrier) {
    this->pipelineBarrier(srcStageMask,
                          dstStageMask,
                          /*byRegion=*/false,
                          kBufferMemory_BarrierType,
                          barrier);
}

void VulkanCommandBuffer::addImageMemoryBarrier(VkPipelineStageFlags srcStageMask,
                                                VkPipelineStageFlags dstStageMask,
                                                bool byRegion,
                                                VkImageMemoryBarrier* barrier) {
    this->pipelineBarrier(srcStageMask,
                          dstStageMask,
                          byRegion,
                          kImageMemory_BarrierType,
                          barrier);
}

void VulkanCommandBuffer::pipelineBarrier(VkPipelineStageFlags srcStageMask,
                                          VkPipelineStageFlags dstStageMask,
                                          bool byRegion,
                                          PipelineBarrierType barrierType,
                                          void* barrier) {
    SkASSERT(fActive);
#ifdef SK_DEBUG
    bool isValidSubpassBarrier = false;
    if (barrierType == kImageMemory_BarrierType) {
        VkImageMemoryBarrier* imgBarrier = static_cast<VkImageMemoryBarrier*>(barrier);
        isValidSubpassBarrier = (imgBarrier->newLayout == imgBarrier->oldLayout) &&
            (imgBarrier->srcQueueFamilyIndex == VK_QUEUE_FAMILY_IGNORED) &&
            (imgBarrier->dstQueueFamilyIndex == VK_QUEUE_FAMILY_IGNORED) &&
            byRegion;
    }
    SkASSERT(!fActiveRenderPass || isValidSubpassBarrier);
#endif

    if (barrierType == kBufferMemory_BarrierType) {
        const VkBufferMemoryBarrier* barrierPtr = static_cast<VkBufferMemoryBarrier*>(barrier);
        fBufferBarriers.push_back(*barrierPtr);
    } else {
        SkASSERT(barrierType == kImageMemory_BarrierType);
        const VkImageMemoryBarrier* barrierPtr = static_cast<VkImageMemoryBarrier*>(barrier);
        for (int i = 0; i < fImageBarriers.size(); ++i) {
            VkImageMemoryBarrier& currentBarrier = fImageBarriers[i];
            if (barrierPtr->image == currentBarrier.image) {
                const VkImageSubresourceRange newRange = barrierPtr->subresourceRange;
                const VkImageSubresourceRange oldRange = currentBarrier.subresourceRange;
                SkASSERT(newRange.aspectMask == oldRange.aspectMask);
                SkASSERT(newRange.baseArrayLayer == oldRange.baseArrayLayer);
                SkASSERT(newRange.layerCount == oldRange.layerCount);
                if (skia_rs_graphite_vk_exec_image_barrier_mip_overlap(
                            newRange.baseMipLevel,
                            newRange.levelCount,
                            oldRange.baseMipLevel,
                            oldRange.levelCount)) {
                    this->submitPipelineBarriers();
                    break;
                }
            }
        }
        fImageBarriers.push_back(*barrierPtr);
    }
    fBarriersByRegion |= byRegion;
    fSrcStageMask = fSrcStageMask | srcStageMask;
    fDstStageMask = fDstStageMask | dstStageMask;

    if (fActiveRenderPass) {
        this->submitPipelineBarriers(true);
    }
}

void VulkanCommandBuffer::submitPipelineBarriers(bool forSelfDependency) {
    SkASSERT(fActive);

    if (!fBufferBarriers.empty() || !fImageBarriers.empty()) {
        SkASSERT(!fActiveRenderPass || forSelfDependency);
        SkASSERT(fSrcStageMask && fDstStageMask);

        VkDependencyFlags dependencyFlags = fBarriersByRegion ? VK_DEPENDENCY_BY_REGION_BIT : 0;
        VULKAN_CALL(fSharedContext->interface(),
                    CmdPipelineBarrier(fPrimaryCommandBuffer, fSrcStageMask, fDstStageMask,
                                       dependencyFlags,
                                       0, nullptr,
                                       fBufferBarriers.size(), fBufferBarriers.begin(),
                                       fImageBarriers.size(), fImageBarriers.begin()));
        fBufferBarriers.clear();
        fImageBarriers.clear();
        fBarriersByRegion = false;
        fSrcStageMask = 0;
        fDstStageMask = 0;
    }
    SkASSERT(fBufferBarriers.empty());
    SkASSERT(fImageBarriers.empty());
    SkASSERT(!fBarriersByRegion);
    SkASSERT(!fSrcStageMask);
    SkASSERT(!fDstStageMask);
}

void VulkanCommandBuffer::nextSubpass() {
    VULKAN_CALL(fSharedContext->interface(),
                CmdNextSubpass(fPrimaryCommandBuffer, VK_SUBPASS_CONTENTS_INLINE));
}

void VulkanCommandBuffer::setViewport(SkIRect viewport) {
    VkViewport vkViewport = {
        (float)viewport.fLeft,
        (float)viewport.fTop,
        (float)viewport.width(),
        (float)viewport.height(),
        0.0f,
        1.0f,
    };
    VULKAN_CALL(fSharedContext->interface(),
                CmdSetViewport(fPrimaryCommandBuffer, 0, 1, &vkViewport));
}

}  // namespace skgpu::graphite
