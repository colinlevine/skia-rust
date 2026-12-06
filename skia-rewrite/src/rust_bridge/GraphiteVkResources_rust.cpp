/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for Graphite Vulkan Buffer, ImageView, Sampler, SharedContext,
// Texture with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/core/SkData.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/PersistentPipelineStorage.h"
#include "include/gpu/graphite/vk/VulkanGraphiteTypes.h"
#include "include/gpu/vk/VulkanBackendContext.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/gpu/vk/VulkanMemoryAllocator.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "include/private/SkLog.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/Sampler.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/task/UploadTask.h"
#include "src/gpu/graphite/vk/VulkanBuffer.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanCommandBuffer.h"
#include "src/gpu/graphite/vk/VulkanDescriptorSet.h"
#include "src/gpu/graphite/vk/VulkanFramebuffer.h"
#include "src/gpu/graphite/vk/VulkanGraphicsPipeline.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanImageView.h"
#include "src/gpu/graphite/vk/VulkanResourceProvider.h"
#include "src/gpu/graphite/vk/VulkanSampler.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanTexture.h"
#include "src/gpu/graphite/vk/VulkanYcbcrConversion.h"
#include "src/gpu/vk/VulkanInterface.h"
#include "src/gpu/vk/VulkanMemory.h"
#include "src/gpu/vk/VulkanMutableTextureStatePriv.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_graphite_vk_core.h"

#include <cstdint>
#include <memory>
#include <type_traits>
#include <utility>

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

bool uses_lazy_memory(const skgpu::VulkanAlloc& alloc) {
    return alloc.fFlags & skgpu::VulkanAlloc::Flag::kLazilyAllocated_Flag;
}

void store_pipeline_cache_cb(void* ctx, const uint8_t* data, size_t len) {
    static_cast<skgpu::graphite::PersistentPipelineStorage*>(ctx)->store(
            *SkData::MakeWithoutCopy(data, len));
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// VulkanBuffer
// ============================================================================

sk_sp<Buffer> VulkanBuffer::Make(const VulkanSharedContext* sharedContext,
                                 size_t size,
                                 BufferType type,
                                 AccessPattern accessPattern,
                                 std::string_view label) {
    VulkanBufferCreatePlan plan{};
    uint64_t rawBuf = 0;
    GrVkCtx ctx(sharedContext);
    bool ok = skia_rs_graphite_vk_core_create_buffer(
            ctx, size, static_cast<int32_t>(type), static_cast<uint8_t>(accessPattern),
            sharedContext->isProtected() == Protected::kYes,
            sharedContext->vulkanCaps().gpuOnlyBuffersMorePerformant(), &plan, &rawBuf);
    if (plan.is_query_abort) {
        SK_ABORT("Query buffers not supported on Vulkan");
    }
    if (!ok) {
        return nullptr;
    }

    VkBuffer buffer = u64_to_vk<VkBuffer>(rawBuf);
    auto allocator = sharedContext->memoryAllocator();
    auto checkResult = [sharedContext](VkResult r) { return sharedContext->checkVkResult(r); };
    skgpu::VulkanAlloc alloc;
    if (!skgpu::VulkanMemory::AllocBufferMemory(
                allocator, buffer, skgpu::Protected(plan.is_protected),
                static_cast<skgpu::VulkanMemoryAllocator::BufferUsage>(plan.alloc_usage),
                sharedContext->vulkanCaps().shouldPersistentlyMapCpuToGpuBuffers(),
                checkResult, &alloc)) {
        skia_rs_graphite_vk_core_destroy_buffer(ctx, rawBuf);
        return nullptr;
    }
    if (!skia_rs_graphite_vk_core_bind_buffer_memory(
                ctx, rawBuf, vk_to_u64(alloc.fMemory), alloc.fOffset)) {
        skgpu::VulkanMemory::FreeBufferMemory(allocator, alloc);
        skia_rs_graphite_vk_core_destroy_buffer(ctx, rawBuf);
        return nullptr;
    }
    return sk_sp<Buffer>(new VulkanBuffer(
            sharedContext, size, type, accessPattern, buffer, alloc,
            plan.usage_flags, Protected(plan.is_protected), label));
}

VulkanBuffer::VulkanBuffer(const VulkanSharedContext* sharedContext,
                           size_t size,
                           BufferType type,
                           AccessPattern,
                           VkBuffer buffer,
                           const skgpu::VulkanAlloc& alloc,
                           const VkBufferUsageFlags usageFlags,
                           Protected isProtected,
                           std::string_view label)
        : Buffer(sharedContext, size, isProtected, label,
                 alloc.fFlags & skgpu::VulkanAlloc::kMappable_Flag)
        , fBuffer(buffer)
        , fAlloc(alloc)
        , fBufferUsageFlags(usageFlags)
        , fBufferUsedForCPURead(type == BufferType::kXferGpuToCpu) {
    this->synchronizeBackendLabel();
}

void VulkanBuffer::freeGpuData() {
    if (fMapPtr) {
        this->internalUnmap(0, this->size());
        fMapPtr = nullptr;
    }
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    skia_rs_graphite_vk_core_destroy_buffer(GrVkCtx(sc), vk_to_u64(fBuffer));
    fBuffer = VK_NULL_HANDLE;
    skgpu::VulkanMemory::FreeBufferMemory(sc->memoryAllocator(), fAlloc);
    fAlloc.fMemory = VK_NULL_HANDLE;
    fAlloc.fBackendMemory = 0;
}

void VulkanBuffer::internalMap(size_t readOffset, size_t readSize) {
    if (!this->isMappable()) { return; }
    const VulkanSharedContext* sc = this->vulkanSharedContext();
    auto allocator = sc->memoryAllocator();
    fMapPtr = skgpu::VulkanMemory::MapAlloc(allocator, fAlloc, [sc](VkResult r) {
        VULKAN_LOG_IF_NOT_SUCCESS(sc, r, "skgpu::VulkanMemory::MapAlloc");
        return sc->checkVkResult(r);
    });
    if (fMapPtr && readSize != 0) {
        skgpu::VulkanMemory::InvalidateMappedAlloc(
                allocator, fAlloc, readOffset, readSize, [sc](VkResult r) {
                    VULKAN_LOG_IF_NOT_SUCCESS(sc, r, "skgpu::VulkanMemory::InvalidateMappedAlloc");
                    return sc->checkVkResult(r);
                });
    }
}

void VulkanBuffer::internalUnmap(size_t flushOffset, size_t flushSize) {
    const VulkanSharedContext* sc = this->vulkanSharedContext();
    auto allocator = sc->memoryAllocator();
    skgpu::VulkanMemory::FlushMappedAlloc(
            allocator, fAlloc, flushOffset, flushSize, [sc](VkResult r) {
                VULKAN_LOG_IF_NOT_SUCCESS(sc, r, "skgpu::VulkanMemory::FlushMappedAlloc");
                return sc->checkVkResult(r);
            });
    skgpu::VulkanMemory::UnmapAlloc(allocator, fAlloc);
}

void VulkanBuffer::onMap() { this->internalMap(0, fBufferUsedForCPURead ? this->size() : 0); }
void VulkanBuffer::onUnmap() { this->internalUnmap(0, fBufferUsedForCPURead ? 0 : this->size()); }

void VulkanBuffer::setBufferAccess(VulkanCommandBuffer* cmdBuffer,
                                   VkAccessFlags dstAccess,
                                   VkPipelineStageFlags dstStageMask) const {
    BufferAccessBarrierPlan plan{};
    skia_rs_graphite_vk_core_plan_buffer_access_barrier(
            static_cast<uint32_t>(fCurrentAccess), static_cast<uint32_t>(dstAccess), &plan);
    if (plan.needs_barrier) {
        VkBufferMemoryBarrier b = {VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER, nullptr,
                                   plan.src_access_mask, plan.dst_access_mask,
                                   VK_QUEUE_FAMILY_IGNORED, VK_QUEUE_FAMILY_IGNORED,
                                   fBuffer, 0, this->size()};
        cmdBuffer->addBufferMemoryBarrier(plan.src_stage_mask, dstStageMask, &b);
    }
    fCurrentAccess = dstAccess;
}

sk_sp<VulkanDescriptorSet> VulkanBuffer::getCachedSingleBufferDescriptorSet(
        size_t bufferSize) const {
    for (auto& s : fCachedSingleBufferDescriptorSets) {
        if (bufferSize == s.first) { return s.second; }
    }
    return nullptr;
}

void VulkanBuffer::addCachedSingleBufferDescriptorSet(size_t bufferSize,
                                                      sk_sp<VulkanDescriptorSet> set) {
    fCachedSingleBufferDescriptorSets.push_back(std::make_pair(bufferSize, std::move(set)));
}

// ============================================================================
// VulkanImageView
// ============================================================================

std::unique_ptr<const VulkanImageView> VulkanImageView::Make(
        const VulkanSharedContext* sharedCtx,
        VkImage image,
        VkFormat format,
        Usage usage,
        uint32_t miplevels,
        sk_sp<VulkanYcbcrConversion> ycbcrConversion) {
    uint64_t rawView = 0;
    if (!skia_rs_graphite_vk_core_create_image_view(
                GrVkCtx(sharedCtx), vk_to_u64(image), static_cast<uint32_t>(format),
                static_cast<uint32_t>(usage), miplevels,
                ycbcrConversion ? vk_to_u64(ycbcrConversion->ycbcrConversion()) : 0, &rawView)) {
        return nullptr;
    }
    return std::unique_ptr<VulkanImageView>(new VulkanImageView(
            sharedCtx, u64_to_vk<VkImageView>(rawView), usage, std::move(ycbcrConversion)));
}

VulkanImageView::VulkanImageView(const VulkanSharedContext* sharedContext,
                                 VkImageView imageView,
                                 Usage usage,
                                 sk_sp<VulkanYcbcrConversion> ycbcrConversion)
        : fSharedContext(sharedContext)
        , fImageView(imageView)
        , fUsage(usage)
        , fYcbcrConversion(std::move(ycbcrConversion)) {}

VulkanImageView::~VulkanImageView() {
    skia_rs_graphite_vk_core_destroy_image_view(GrVkCtx(fSharedContext), vk_to_u64(fImageView));
}

// ============================================================================
// VulkanSampler
// ============================================================================

VulkanSampler::VulkanSampler(const VulkanSharedContext* sharedContext,
                             const SamplerDesc& desc,
                             VkSampler sampler,
                             sk_sp<VulkanYcbcrConversion> ycbcrConversion)
        : Sampler(sharedContext)
        , fDesc(desc)
        , fSampler(sampler)
        , fYcbcrConversion(std::move(ycbcrConversion)) {}

sk_sp<VulkanSampler> VulkanSampler::Make(const VulkanSharedContext* sharedContext,
                                         const SamplerDesc& desc,
                                         sk_sp<VulkanYcbcrConversion> ycbcrConversion) {
    const bool hasReq = ycbcrConversion && ycbcrConversion->requiredFilter().has_value();
    const uint32_t req = hasReq ? static_cast<uint32_t>(*ycbcrConversion->requiredFilter()) : 0;
    uint64_t rawSampler = 0;
    if (!skia_rs_graphite_vk_core_create_sampler(
                GrVkCtx(sharedContext),
                static_cast<uint32_t>(desc.samplingOptions().filter),
                static_cast<uint32_t>(desc.samplingOptions().mipmap),
                static_cast<uint32_t>(desc.tileModeX()),
                static_cast<uint32_t>(desc.tileModeY()),
                hasReq, req,
                ycbcrConversion ? vk_to_u64(ycbcrConversion->ycbcrConversion()) : 0,
                &rawSampler)) {
        return nullptr;
    }
    return sk_sp<VulkanSampler>(new VulkanSampler(
            sharedContext, desc, u64_to_vk<VkSampler>(rawSampler), std::move(ycbcrConversion)));
}

void VulkanSampler::freeGpuData() {
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    skia_rs_graphite_vk_core_destroy_sampler(GrVkCtx(sc), vk_to_u64(fSampler));
    fSampler = VK_NULL_HANDLE;
}

// ============================================================================
// VulkanSharedContext
// ============================================================================

sk_sp<SharedContext> VulkanSharedContext::Make(const VulkanBackendContext& context,
                                               const ContextOptions& options) {
    uint32_t v = skia_rs_graphite_vk_core_validate_shared_context_handles(
            context.fInstance != VK_NULL_HANDLE, context.fPhysicalDevice != VK_NULL_HANDLE,
            context.fDevice != VK_NULL_HANDLE, context.fQueue != VK_NULL_HANDLE,
            static_cast<bool>(context.fGetProc));
    if (v != 0) {
        SKIA_LOG_E("Failed to create VulkanSharedContext (invalid backend handles: %u).", v);
        return nullptr;
    }
    skgpu::VulkanExtensions noExtensions;
    const skgpu::VulkanExtensions* extensions =
            context.fVkExtensions ? context.fVkExtensions : &noExtensions;
    uint32_t physDevVersion = 0;
    sk_sp<const skgpu::VulkanInterface> interface =
            skgpu::MakeInterface(context, extensions, nullptr, &physDevVersion);
    if (!interface) { return nullptr; }

    VkPhysicalDeviceFeatures2 features;
    const VkPhysicalDeviceFeatures2* featuresPtr = context.fDeviceFeatures2;
    if (!featuresPtr && context.fDeviceFeatures) {
        features.pNext = nullptr;
        features.features = *context.fDeviceFeatures;
        featuresPtr = &features;
    }
    std::unique_ptr<const VulkanCaps> caps(new VulkanCaps(
            options, interface.get(), context.fPhysicalDevice, physDevVersion,
            featuresPtr, extensions, context.fProtectedContext));
    if (!context.fMemoryAllocator) { return nullptr; }

    return sk_sp<SharedContext>(new VulkanSharedContext(
            context, std::move(interface), context.fMemoryAllocator, std::move(caps),
            options.fExecutor, options.fPersistentPipelineStorage,
            options.fUserDefinedKnownRuntimeEffects));
}

VulkanSharedContext::VulkanSharedContext(
        const VulkanBackendContext& backendContext,
        sk_sp<const skgpu::VulkanInterface> interface,
        sk_sp<skgpu::VulkanMemoryAllocator> memoryAllocator,
        std::unique_ptr<const VulkanCaps> caps,
        ExecutorType* executor,
        PersistentPipelineStorage* persistentPipelineStorage,
        SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects)
        : SharedContext(std::move(caps), BackendApi::kVulkan, executor,
                        userDefinedKnownRuntimeEffects)
        , fInterface(std::move(interface))
        , fMemoryAllocator(std::move(memoryAllocator))
        , fPhysDevice(backendContext.fPhysicalDevice)
        , fDevice(backendContext.fDevice)
        , fQueueIndex(backendContext.fGraphicsQueueIndex)
        , fDeviceLostContext(backendContext.fDeviceLostContext)
        , fDeviceLostProc(backendContext.fDeviceLostProc) {
    fPipelineCache = this->createPipelineCache(backendContext.fPhysicalDevice,
                                               persistentPipelineStorage);
    fThreadSafeResourceProvider = std::make_unique<VulkanThreadSafeResourceProvider>(
            this->makeResourceProvider(&fSingleOwner, SK_InvalidGenID, kThreadedSafeResourceBudget));
}

VulkanSharedContext::~VulkanSharedContext() {
    if (fPipelineCache != VK_NULL_HANDLE) {
        skia_rs_graphite_vk_core_destroy_pipeline_cache(GrVkCtx(this), vk_to_u64(fPipelineCache));
        fPipelineCache = VK_NULL_HANDLE;
    }
    fThreadSafeResourceProvider.reset();
    this->globalCache()->deleteResources();
}

VkPipelineCache VulkanSharedContext::createPipelineCache(
        VkPhysicalDevice physDev, PersistentPipelineStorage* persistentPipelineStorage) {
    sk_sp<SkData> cachedData = persistentPipelineStorage ? persistentPipelineStorage->load() : nullptr;
    uint64_t rawCache = 0;
    size_t lastKnown = fLastKnownPersistentPipelineStorageSize;
    if (!skia_rs_graphite_vk_core_create_pipeline_cache(
                GrVkCtx(this), physDev,
                cachedData ? cachedData->bytes() : nullptr,
                cachedData ? cachedData->size() : 0,
                &rawCache, &lastKnown)) {
        SKIA_LOG_W("CreatePipelineCache failed");
        return VK_NULL_HANDLE;
    }
    fLastKnownPersistentPipelineStorageSize = lastKnown;
    return u64_to_vk<VkPipelineCache>(rawCache);
}

VulkanThreadSafeResourceProvider* VulkanSharedContext::threadSafeResourceProvider() const {
    return static_cast<VulkanThreadSafeResourceProvider*>(fThreadSafeResourceProvider.get());
}

void VulkanSharedContext::syncPipelineData(PersistentPipelineStorage* storage, size_t maxSize) {
    if (fPipelineCache == VK_NULL_HANDLE || !fHasNewVkPipelineCacheData) { return; }
    size_t newSize = fLastKnownPersistentPipelineStorageSize;
    if (skia_rs_graphite_vk_core_sync_pipeline_data(
                GrVkCtx(this), vk_to_u64(fPipelineCache),
                this->vulkanCaps().supportsPipelineCreationCacheControl(),
                fLastKnownPersistentPipelineStorageSize, maxSize,
                store_pipeline_cache_cb, storage, &newSize)) {
        fLastKnownPersistentPipelineStorageSize = newSize;
        fHasNewVkPipelineCacheData = false;
    }
}

std::unique_ptr<ResourceProvider> VulkanSharedContext::makeResourceProvider(
        SingleOwner* singleOwner, uint32_t recorderID, size_t resourceBudget) {
    return std::unique_ptr<ResourceProvider>(
            new VulkanResourceProvider(this, singleOwner, recorderID, resourceBudget));
}

sk_sp<GraphicsPipeline> VulkanSharedContext::createGraphicsPipeline(
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    return VulkanGraphicsPipeline::Make(this, runtimeDict, pipelineKey, pipelineDesc,
                                        renderPassDesc, pipelineCreationFlags, compilationID);
}

bool VulkanSharedContext::checkVkResult(VkResult result) const {
    uint32_t action = skia_rs_graphite_vk_core_classify_vk_result(static_cast<int32_t>(result));
    if (action == 0) { return true; }
    if (action == 1 || action == 2) {
        {
            SkAutoMutexExclusive lock(fDeviceIsLostMutex);
            if (fDeviceIsLost) { return false; }
            fDeviceIsLost = true;
        }
        skgpu::InvokeDeviceLostCallback(interface(), device(), fDeviceLostContext, fDeviceLostProc,
                                        vulkanCaps().supportsDeviceFaultInfo(), action == 2);
    } else if (action == 3) {
        this->setOOMed();
    }
    return false;
}

// ============================================================================
// VulkanTexture
// ============================================================================

bool VulkanTexture::MakeVkImage(const VulkanSharedContext* sharedContext,
                                SkISize dimensions,
                                const TextureInfo& info,
                                CreatedImageInfo* outInfo) {
    const VulkanCaps& caps = sharedContext->vulkanCaps();
    const auto& vkInfo = TextureInfoPriv::Get<VulkanTextureInfo>(info);
    GrVkCtx ctx(sharedContext);

    VulkanImageCreatePlan plan{};
    uint64_t rawImg = 0;
    int32_t vkRes = VK_SUCCESS;
    if (!skia_rs_graphite_vk_core_create_image(
                ctx, dimensions.width(), dimensions.height(), caps.maxTextureSize(),
                info.isProtected() == Protected::kYes, caps.protectedSupport(),
                static_cast<uint32_t>(vkInfo.fFlags), static_cast<uint32_t>(vkInfo.fFormat),
                static_cast<uint32_t>(vkInfo.fImageTiling), static_cast<uint8_t>(info.sampleCount()),
                vkInfo.fMipmapped == Mipmapped::kYes,
                static_cast<uint32_t>(vkInfo.fImageUsageFlags),
                static_cast<uint32_t>(vkInfo.fSharingMode),
                caps.shouldAlwaysUseDedicatedImageMemory(), &plan, &rawImg, &vkRes)) {
        return false;
    }

    VkImage image = u64_to_vk<VkImage>(rawImg);
    auto allocator = sharedContext->memoryAllocator();
    auto checkResult = [sharedContext](VkResult r) { return sharedContext->checkVkResult(r); };
    if (!skgpu::VulkanMemory::AllocImageMemory(
                allocator, image, info.isProtected(), plan.force_dedicated_memory,
                plan.use_lazy_allocation, checkResult, &outInfo->fMemoryAlloc)) {
        if (!(plan.use_lazy_allocation &&
              skgpu::VulkanMemory::AllocImageMemory(
                      allocator, image, info.isProtected(), plan.force_dedicated_memory,
                      false, checkResult, &outInfo->fMemoryAlloc))) {
            skia_rs_graphite_vk_core_destroy_image(ctx, rawImg);
            return false;
        }
    }
    if (!skia_rs_graphite_vk_core_bind_image_memory(
                ctx, rawImg, vk_to_u64(outInfo->fMemoryAlloc.fMemory),
                outInfo->fMemoryAlloc.fOffset)) {
        skgpu::VulkanMemory::FreeImageMemory(allocator, outInfo->fMemoryAlloc);
        skia_rs_graphite_vk_core_destroy_image(ctx, rawImg);
        return false;
    }
    outInfo->fImage = image;
    outInfo->fMutableState = sk_make_sp<MutableTextureState>(
            skgpu::MutableTextureStates::MakeVulkan(
                    static_cast<VkImageLayout>(plan.initial_layout), VK_QUEUE_FAMILY_IGNORED));
    return true;
}

sk_sp<Texture> VulkanTexture::Make(const VulkanSharedContext* sharedContext,
                                   SkISize dimensions,
                                   const TextureInfo& info,
                                   sk_sp<VulkanYcbcrConversion> ycbcrConversion,
                                   std::string_view label) {
    CreatedImageInfo imageInfo;
    if (!MakeVkImage(sharedContext, dimensions, info, &imageInfo)) { return nullptr; }
    return sk_sp<Texture>(new VulkanTexture(
            sharedContext, dimensions, info, std::move(imageInfo.fMutableState),
            imageInfo.fImage, imageInfo.fMemoryAlloc, Ownership::kOwned,
            std::move(ycbcrConversion), label));
}

sk_sp<Texture> VulkanTexture::MakeWrapped(const VulkanSharedContext* sharedContext,
                                          SkISize dimensions,
                                          const TextureInfo& info,
                                          sk_sp<MutableTextureState> mutableState,
                                          VkImage image,
                                          const VulkanAlloc& alloc,
                                          sk_sp<VulkanYcbcrConversion> ycbcrConversion,
                                          std::string_view label) {
    return sk_sp<Texture>(new VulkanTexture(
            sharedContext, dimensions, info, std::move(mutableState), image, alloc,
            Ownership::kWrapped, std::move(ycbcrConversion), label));
}

VulkanTexture::~VulkanTexture() {}

void VulkanTexture::setImageLayoutAndQueueIndex(VulkanCommandBuffer* cmdBuffer,
                                                VkImageLayout newLayout,
                                                VkAccessFlags dstAccessMask,
                                                VkPipelineStageFlags dstStageMask,
                                                uint32_t newQueueFamilyIndex) const {
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    VkImageLayout curLayout = this->currentLayout();
    auto barrier = CreateVulkanImageMemoryBarrier(
            *sc, fImage, this->vulkanTextureInfo(), curLayout,
            this->currentQueueFamilyIndex(), newLayout, dstAccessMask, newQueueFamilyIndex);
    if (!barrier) { return; }
    cmdBuffer->addImageMemoryBarrier(
            VkImageLayoutToPipelineSrcStageFlags(curLayout, sc->vulkanCaps()),
            dstStageMask, false, &barrier.value());
    skgpu::MutableTextureStates::SetVkImageLayout(this->mutableState(), barrier->newLayout);
    skgpu::MutableTextureStates::SetVkQueueFamilyIndex(
            this->mutableState(), barrier->dstQueueFamilyIndex);
}

VulkanTexture::VulkanTexture(const VulkanSharedContext* sharedContext,
                             SkISize dimensions,
                             const TextureInfo& info,
                             sk_sp<MutableTextureState> mutableState,
                             VkImage image,
                             const VulkanAlloc& alloc,
                             Ownership ownership,
                             sk_sp<VulkanYcbcrConversion> ycbcrConversion,
                             std::string_view label)
        : Texture(sharedContext, dimensions, info, uses_lazy_memory(alloc),
                  std::move(mutableState), ownership, label)
        , fImage(image)
        , fMemoryAlloc(alloc)
        , fYcbcrConversion(std::move(ycbcrConversion)) {
    this->synchronizeBackendLabel();
}

void VulkanTexture::freeGpuData() {
    fImageViews.clear();
    if (this->ownership() != Ownership::kWrapped) {
        auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
        skia_rs_graphite_vk_core_destroy_image(GrVkCtx(sc), vk_to_u64(fImage));
        skgpu::VulkanMemory::FreeImageMemory(sc->memoryAllocator(), fMemoryAlloc);
    }
}

void VulkanTexture::updateImageLayout(VkImageLayout newLayout) {
    skgpu::MutableTextureStates::SetVkImageLayout(this->mutableState(), newLayout);
}
VkImageLayout VulkanTexture::currentLayout() const {
    return skgpu::MutableTextureStates::GetVkImageLayout(this->mutableState());
}
uint32_t VulkanTexture::currentQueueFamilyIndex() const {
    return skgpu::MutableTextureStates::GetVkQueueFamilyIndex(this->mutableState());
}

const VulkanImageView* VulkanTexture::getImageView(VulkanImageView::Usage usage) const {
    for (int i = 0; i < fImageViews.size(); ++i) {
        if (fImageViews[i]->usage() == usage) { return fImageViews[i].get(); }
    }
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    const auto& info = this->vulkanTextureInfo();
    uint32_t mips = skia_rs_graphite_vk_core_compute_mip_level_count(
            this->dimensions().width(), this->dimensions().height(),
            info.fMipmapped == Mipmapped::kYes);
    return fImageViews.push_back(VulkanImageView::Make(
            sc, fImage, info.fFormat, usage, mips, fYcbcrConversion)).get();
}

bool VulkanTexture::supportsInputAttachmentUsage() const {
    return skia_rs_graphite_vk_core_texture_supports_input_attachment_usage(
            static_cast<uint32_t>(this->vulkanTextureInfo().fImageUsageFlags));
}

size_t VulkanTexture::onUpdateGpuMemorySize() {
    if (!uses_lazy_memory(fMemoryAlloc)) { return this->gpuMemorySize(); }
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    return skia_rs_graphite_vk_core_get_device_memory_commitment(
            GrVkCtx(sc), vk_to_u64(fMemoryAlloc.fMemory));
}

sk_sp<VulkanDescriptorSet> VulkanTexture::getCachedSingleTextureDescriptorSet(
        const Sampler* sampler) const {
    for (auto& c : fCachedSingleTextureDescSets) {
        if (c.first->uniqueID() == sampler->uniqueID()) { return c.second; }
    }
    return nullptr;
}

void VulkanTexture::addCachedSingleTextureDescriptorSet(sk_sp<VulkanDescriptorSet> set,
                                                        sk_sp<const Sampler> sampler) const {
    fCachedSingleTextureDescSets.push_back(std::make_pair(std::move(sampler), std::move(set)));
}

sk_sp<VulkanFramebuffer> VulkanTexture::getCachedFramebuffer(
        const RenderPassDesc& rpDesc,
        const VulkanTexture* msaaTex,
        const VulkanTexture* dsTex) const {
    for (auto& fb : fCachedFramebuffers) {
        if (fb->compatible(rpDesc, msaaTex, dsTex)) { return fb; }
    }
    return nullptr;
}

void VulkanTexture::addCachedFramebuffer(sk_sp<VulkanFramebuffer> fb) {
    fCachedFramebuffers.push_back(std::move(fb));
}

bool VulkanTexture::canUploadOnHost() const {
    return skia_rs_graphite_vk_core_texture_can_upload_on_host(
            static_cast<uint32_t>(this->vulkanTextureInfo().fImageUsageFlags),
            this->shareable() != Shareable::kNo, this->isBusyOnGPU(),
            static_cast<uint32_t>(this->currentLayout()));
}

bool VulkanTexture::uploadDataOnHost(const UploadSource& source) {
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    SkSpan<const MipLevel> levels = source.levels();
    const size_t mipCount = levels.size();
    const TextureFormat format = TextureInfoPriv::ViewFormat(this->textureInfo());
    skia_private::STArray<16, const void*> pixels;
    skia_private::STArray<16, size_t> rowBytes;
    pixels.reserve_exact(mipCount);
    rowBytes.reserve_exact(mipCount);
    for (size_t i = 0; i < mipCount; ++i) {
        pixels.push_back(levels[i].fPixels);
        rowBytes.push_back(levels[i].fRowBytes);
    }
    const SkIRect& dstRect = source.dstRect();
    bool transitioned = false;
    bool ok = skia_rs_graphite_vk_core_upload_texture_on_host(
            GrVkCtx(sc), vk_to_u64(fImage), static_cast<uint8_t>(format),
            dstRect.x(), dstRect.y(), dstRect.width(), dstRect.height(),
            pixels.data(), rowBytes.data(), mipCount,
            TextureFormatBytesPerBlock(format), &transitioned);
    if (transitioned) {
        this->updateImageLayout(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);
    }
    return ok;
}

}  // namespace skgpu::graphite
