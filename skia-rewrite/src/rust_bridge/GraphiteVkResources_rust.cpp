/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.25 C++/Rust FFI bridge (Graphite Vulkan Resources & SharedContext):
// Replaces 5 C++ files under `src/gpu/graphite/vk/`:
//   VulkanBuffer.cpp
//   VulkanImageView.cpp
//   VulkanSampler.cpp
//   VulkanSharedContext.cpp
//   VulkanTexture.cpp

#include "include/core/SkData.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkTileMode.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/PersistentPipelineStorage.h"
#include "include/gpu/graphite/vk/VulkanGraphiteTypes.h"
#include "include/gpu/vk/VulkanBackendContext.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/gpu/vk/VulkanMemoryAllocator.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkMipmap.h"
#include "src/gpu/DataUtils.h"
#include "src/gpu/GpuTypesPriv.h"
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

#include <cstdint>
#include <memory>
#include <utility>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kVertex) == 0);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kIndex) == 1);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kXferCpuToGpu) == 2);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kXferGpuToCpu) == 3);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kUniform) == 4);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kStorage) == 5);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kQuery) == 6);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kIndirect) == 7);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kVertexStorage) == 8);
static_assert(static_cast<int32_t>(skgpu::graphite::BufferType::kIndexStorage) == 9);

static_assert(static_cast<uint8_t>(skgpu::graphite::AccessPattern::kGpuOnly) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::AccessPattern::kHostVisible) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::AccessPattern::kGpuOnlyCopySrc) == 2);

static_assert(static_cast<uint32_t>(skgpu::VulkanMemoryAllocator::BufferUsage::kGpuOnly) == 0);
static_assert(static_cast<uint32_t>(skgpu::VulkanMemoryAllocator::BufferUsage::kCpuWritesGpuReads) ==
              1);
static_assert(
        static_cast<uint32_t>(skgpu::VulkanMemoryAllocator::BufferUsage::kTransfersFromCpuToGpu) ==
        2);
static_assert(
        static_cast<uint32_t>(skgpu::VulkanMemoryAllocator::BufferUsage::kTransfersFromGpuToCpu) ==
        3);

static_assert(static_cast<uint32_t>(skgpu::graphite::VulkanImageView::Usage::kShaderInput) == 0);
static_assert(static_cast<uint32_t>(skgpu::graphite::VulkanImageView::Usage::kAttachment) == 1);

static_assert(static_cast<uint32_t>(SkFilterMode::kNearest) == 0);
static_assert(static_cast<uint32_t>(SkFilterMode::kLinear) == 1);
static_assert(static_cast<uint32_t>(SkMipmapMode::kNone) == 0);
static_assert(static_cast<uint32_t>(SkMipmapMode::kNearest) == 1);
static_assert(static_cast<uint32_t>(SkMipmapMode::kLinear) == 2);
static_assert(static_cast<uint32_t>(SkTileMode::kClamp) == 0);
static_assert(static_cast<uint32_t>(SkTileMode::kRepeat) == 1);
static_assert(static_cast<uint32_t>(SkTileMode::kMirror) == 2);
static_assert(static_cast<uint32_t>(SkTileMode::kDecal) == 3);

namespace {

struct RsVulkanBufferCreatePlan {
    bool valid;
    bool is_query_abort;
    bool is_protected;
    bool requires_mappable;
    uint32_t alloc_usage;
    uint32_t create_flags;
    uint32_t usage_flags;
    bool used_for_cpu_read;
};

struct RsBufferAccessBarrierPlan {
    bool needs_barrier;
    uint32_t src_stage_mask;
    uint32_t src_access_mask;
    uint32_t dst_access_mask;
};

struct RsVulkanImageCreatePlan {
    uint32_t error;
    uint32_t width;
    uint32_t height;
    uint32_t mip_levels;
    uint32_t initial_layout;
    uint32_t samples;
    bool force_dedicated_memory;
    bool use_lazy_allocation;
};

struct RsHostUploadCopyRegionPlan {
    uint32_t memory_row_length;
    uint32_t aspect_mask;
    uint32_t mip_level;
    int32_t offset_x;
    int32_t offset_y;
    uint32_t extent_width;
    uint32_t extent_height;
};

struct RsVulkanImageViewPlan {
    uint32_t aspect_flags;
    uint32_t mip_levels;
};

struct RsVulkanSamplerCreatePlan {
    uint32_t mag_filter;
    uint32_t min_filter;
    uint32_t mipmap_mode;
    uint32_t address_mode_u;
    uint32_t address_mode_v;
    uint32_t address_mode_w;
    float mip_lod_bias;
    uint32_t anisotropy_enable;
    float max_anisotropy;
    uint32_t compare_enable;
    uint32_t compare_op;
    float min_lod;
    float max_lod;
    uint32_t border_color;
    uint32_t unnormalized_coordinates;
};

struct RsSyncPipelineDataPlan {
    bool should_read_data;
    size_t capped_size;
};

extern "C" {
void skia_rs_graphite_vk_core_plan_buffer_create(size_t size,
                                                 int32_t buffer_type,
                                                 uint8_t access_pattern,
                                                 bool context_is_protected,
                                                 bool gpu_only_buffers_more_performant,
                                                 RsVulkanBufferCreatePlan* out);
void skia_rs_graphite_vk_core_plan_buffer_access_barrier(uint32_t current_access,
                                                         uint32_t dst_access,
                                                         RsBufferAccessBarrierPlan* out);
uint32_t skia_rs_graphite_vk_core_compute_mip_level_count(int32_t width,
                                                          int32_t height,
                                                          bool mipmapped);
void skia_rs_graphite_vk_core_plan_image_create(int32_t width,
                                                int32_t height,
                                                int32_t max_texture_size,
                                                bool info_is_protected,
                                                bool caps_protected_support,
                                                uint32_t image_tiling,
                                                uint8_t sample_count,
                                                bool mipmapped,
                                                uint32_t image_usage_flags,
                                                bool should_always_use_dedicated_memory,
                                                RsVulkanImageCreatePlan* out);
bool skia_rs_graphite_vk_core_texture_can_upload_on_host(uint32_t image_usage_flags,
                                                         bool is_shareable,
                                                         bool is_busy_on_gpu,
                                                         uint32_t current_layout);
bool skia_rs_graphite_vk_core_texture_supports_input_attachment_usage(uint32_t image_usage_flags);
size_t skia_rs_graphite_vk_core_plan_host_upload_copy_regions(
        uint8_t format,
        int32_t dst_x,
        int32_t dst_y,
        int32_t dst_width,
        int32_t dst_height,
        const size_t* row_bytes,
        size_t mip_count,
        int32_t bytes_per_block,
        RsHostUploadCopyRegionPlan* out_regions,
        size_t out_cap);
void skia_rs_graphite_vk_core_plan_image_view(uint32_t vk_format,
                                              uint32_t usage,
                                              uint32_t requested_mip_levels,
                                              RsVulkanImageViewPlan* out);
void skia_rs_graphite_vk_core_plan_sampler_create(uint32_t filter_mode,
                                                  uint32_t mipmap_mode,
                                                  uint32_t tile_mode_x,
                                                  uint32_t tile_mode_y,
                                                  bool has_required_ycbcr_filter,
                                                  uint32_t required_ycbcr_filter,
                                                  RsVulkanSamplerCreatePlan* out);
uint32_t skia_rs_graphite_vk_core_validate_shared_context_handles(bool has_instance,
                                                                  bool has_phys_device,
                                                                  bool has_device,
                                                                  bool has_queue,
                                                                  bool has_get_proc);
bool skia_rs_graphite_vk_core_pipeline_cache_has_v1_header(const uint8_t* data, size_t len);
bool skia_rs_graphite_vk_core_validate_pipeline_cache_v1_header(const uint8_t* data,
                                                                size_t len,
                                                                uint32_t vendor_id,
                                                                uint32_t device_id,
                                                                const uint8_t* uuid);
void skia_rs_graphite_vk_core_plan_sync_pipeline_data(bool supports_cache_control,
                                                      size_t last_known_size,
                                                      size_t orig_data_size,
                                                      size_t max_size,
                                                      RsSyncPipelineDataPlan* out);
uint32_t skia_rs_graphite_vk_core_classify_vk_result(int32_t vk_result);
}  // extern "C"

bool uses_lazy_memory(const skgpu::VulkanAlloc& alloc) {
    return alloc.fFlags & skgpu::VulkanAlloc::Flag::kLazilyAllocated_Flag;
}

#ifdef SK_DEBUG
bool has_transient_usage(const skgpu::graphite::TextureInfo& info) {
    const auto& vkInfo =
            skgpu::graphite::TextureInfoPriv::Get<skgpu::graphite::VulkanTextureInfo>(info);
    return vkInfo.fImageUsageFlags & VK_IMAGE_USAGE_TRANSIENT_ATTACHMENT_BIT;
}
#endif

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// VulkanBuffer (`VulkanBuffer.cpp`)
// ============================================================================

sk_sp<Buffer> VulkanBuffer::Make(const VulkanSharedContext* sharedContext,
                                 size_t size,
                                 BufferType type,
                                 AccessPattern accessPattern,
                                 std::string_view label) {
    RsVulkanBufferCreatePlan plan{};
    skia_rs_graphite_vk_core_plan_buffer_create(
            size,
            static_cast<int32_t>(type),
            static_cast<uint8_t>(accessPattern),
            sharedContext->isProtected() == Protected::kYes,
            sharedContext->vulkanCaps().gpuOnlyBuffersMorePerformant(),
            &plan);

    if (plan.is_query_abort) {
        SK_ABORT("Query buffers not supported on Vulkan");
    }
    if (!plan.valid) {
        return nullptr;
    }

    SkASSERT(!plan.is_protected || accessPattern != AccessPattern::kGpuOnlyCopySrc);

    VkBufferCreateInfo bufInfo = {};
    bufInfo.sType = VK_STRUCTURE_TYPE_BUFFER_CREATE_INFO;
    bufInfo.flags = plan.create_flags;
    bufInfo.size = size;
    bufInfo.usage = plan.usage_flags;
    bufInfo.sharingMode = VK_SHARING_MODE_EXCLUSIVE;
    bufInfo.queueFamilyIndexCount = 0;
    bufInfo.pQueueFamilyIndices = nullptr;

    VkBuffer buffer;
    VkResult result;
    VULKAN_CALL_RESULT(sharedContext,
                       result,
                       CreateBuffer(sharedContext->device(),
                                    &bufInfo,
                                    nullptr,
                                    &buffer));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    auto allocator = sharedContext->memoryAllocator();
    bool shouldPersistentlyMapCpuToGpu =
            sharedContext->vulkanCaps().shouldPersistentlyMapCpuToGpuBuffers();
    auto checkResult = [sharedContext](VkResult r) { return sharedContext->checkVkResult(r); };

    skgpu::VulkanAlloc alloc;
    if (!skgpu::VulkanMemory::AllocBufferMemory(
                allocator,
                buffer,
                skgpu::Protected(plan.is_protected),
                static_cast<skgpu::VulkanMemoryAllocator::BufferUsage>(plan.alloc_usage),
                shouldPersistentlyMapCpuToGpu,
                checkResult,
                &alloc)) {
        VULKAN_CALL(sharedContext->interface(),
                    DestroyBuffer(sharedContext->device(), buffer, nullptr));
        return nullptr;
    }

    VULKAN_CALL_RESULT(
            sharedContext,
            result,
            BindBufferMemory(sharedContext->device(), buffer, alloc.fMemory, alloc.fOffset));
    if (result != VK_SUCCESS) {
        skgpu::VulkanMemory::FreeBufferMemory(allocator, alloc);
        VULKAN_CALL(sharedContext->interface(),
                    DestroyBuffer(sharedContext->device(), buffer, nullptr));
        return nullptr;
    }

    return sk_sp<Buffer>(new VulkanBuffer(sharedContext,
                                          size,
                                          type,
                                          accessPattern,
                                          std::move(buffer),
                                          alloc,
                                          bufInfo.usage,
                                          Protected(plan.is_protected),
                                          label));
}

VulkanBuffer::VulkanBuffer(const VulkanSharedContext* sharedContext,
                           size_t size,
                           BufferType type,
                           AccessPattern accessPattern,
                           VkBuffer buffer,
                           const skgpu::VulkanAlloc& alloc,
                           const VkBufferUsageFlags usageFlags,
                           Protected isProtected,
                           std::string_view label)
        : Buffer(sharedContext,
                 size,
                 isProtected,
                 label,
                 /*reusableRequiresPurgeable=*/alloc.fFlags & skgpu::VulkanAlloc::kMappable_Flag)
        , fBuffer(std::move(buffer))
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

    const VulkanSharedContext* sharedContext =
            static_cast<const VulkanSharedContext*>(this->sharedContext());
    SkASSERT(fBuffer);
    SkASSERT(fAlloc.fMemory && fAlloc.fBackendMemory);
    VULKAN_CALL(sharedContext->interface(),
                DestroyBuffer(sharedContext->device(), fBuffer, nullptr));
    fBuffer = VK_NULL_HANDLE;

    skgpu::VulkanMemory::FreeBufferMemory(sharedContext->memoryAllocator(), fAlloc);
    fAlloc.fMemory = VK_NULL_HANDLE;
    fAlloc.fBackendMemory = 0;
}

void VulkanBuffer::internalMap(size_t readOffset, size_t readSize) {
    SkASSERT(!fMapPtr);
    if (this->isMappable()) {
        SkASSERT(fAlloc.fSize > 0);
        SkASSERT(fAlloc.fSize >= readOffset + readSize);

        const VulkanSharedContext* sharedContext = this->vulkanSharedContext();
        auto allocator = sharedContext->memoryAllocator();
        auto checkResult = [sharedContext](VkResult result) {
            VULKAN_LOG_IF_NOT_SUCCESS(sharedContext, result, "skgpu::VulkanMemory::MapAlloc");
            return sharedContext->checkVkResult(result);
        };
        fMapPtr = skgpu::VulkanMemory::MapAlloc(allocator, fAlloc, checkResult);
        if (fMapPtr && readSize != 0) {
            auto checkResultInvalidate = [sharedContext, readOffset, readSize](VkResult result) {
                VULKAN_LOG_IF_NOT_SUCCESS(sharedContext,
                                          result,
                                          "skgpu::VulkanMemory::InvalidateMappedAlloc "
                                          "(readOffset:%zu, readSize:%zu)",
                                          readOffset,
                                          readSize);
                return sharedContext->checkVkResult(result);
            };
            skgpu::VulkanMemory::InvalidateMappedAlloc(
                    allocator, fAlloc, readOffset, readSize, checkResultInvalidate);
        }
    }
}

void VulkanBuffer::internalUnmap(size_t flushOffset, size_t flushSize) {
    SkASSERT(fMapPtr && this->isMappable());
    SkASSERT(fAlloc.fSize > 0);
    SkASSERT(fAlloc.fSize >= flushOffset + flushSize);

    const VulkanSharedContext* sharedContext = this->vulkanSharedContext();
    auto checkResult = [sharedContext, flushOffset, flushSize](VkResult result) {
        VULKAN_LOG_IF_NOT_SUCCESS(sharedContext,
                                  result,
                                  "skgpu::VulkanMemory::FlushMappedAlloc "
                                  "(flushOffset:%zu, flushSize:%zu)",
                                  flushOffset,
                                  flushSize);
        return sharedContext->checkVkResult(result);
    };

    auto allocator = sharedContext->memoryAllocator();
    skgpu::VulkanMemory::FlushMappedAlloc(allocator, fAlloc, flushOffset, flushSize, checkResult);
    skgpu::VulkanMemory::UnmapAlloc(allocator, fAlloc);
}

void VulkanBuffer::onMap() {
    SkASSERT(fBuffer);
    SkASSERT(!this->isMapped());
    this->internalMap(0, fBufferUsedForCPURead ? this->size() : 0);
}

void VulkanBuffer::onUnmap() {
    SkASSERT(fBuffer);
    SkASSERT(this->isMapped());
    this->internalUnmap(0, fBufferUsedForCPURead ? 0 : this->size());
}

void VulkanBuffer::setBufferAccess(VulkanCommandBuffer* cmdBuffer,
                                   VkAccessFlags dstAccess,
                                   VkPipelineStageFlags dstStageMask) const {
    SkASSERT(dstAccess != 0);

    RsBufferAccessBarrierPlan plan{};
    skia_rs_graphite_vk_core_plan_buffer_access_barrier(
            static_cast<uint32_t>(fCurrentAccess), static_cast<uint32_t>(dstAccess), &plan);
    SkASSERT(plan.src_stage_mask != 0);

    if (plan.needs_barrier) {
        VkBufferMemoryBarrier bufferMemoryBarrier = {
                VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER,
                nullptr,
                plan.src_access_mask,
                plan.dst_access_mask,
                VK_QUEUE_FAMILY_IGNORED,
                VK_QUEUE_FAMILY_IGNORED,
                fBuffer,
                0,
                this->size(),
        };
        cmdBuffer->addBufferMemoryBarrier(
                plan.src_stage_mask, dstStageMask, &bufferMemoryBarrier);
    }

    fCurrentAccess = dstAccess;
}

sk_sp<VulkanDescriptorSet> VulkanBuffer::getCachedSingleBufferDescriptorSet(
        size_t bufferSize) const {
    for (auto& sizeAndSet : fCachedSingleBufferDescriptorSets) {
        if (bufferSize == sizeAndSet.first) {
            return sizeAndSet.second;
        }
    }
    return nullptr;
}

void VulkanBuffer::addCachedSingleBufferDescriptorSet(size_t bufferSize,
                                                      sk_sp<VulkanDescriptorSet> set) {
    SkASSERT(!this->getCachedSingleBufferDescriptorSet(bufferSize));
    fCachedSingleBufferDescriptorSets.push_back(std::make_pair(bufferSize, std::move(set)));
}

// ============================================================================
// VulkanImageView (`VulkanImageView.cpp`)
// ============================================================================

std::unique_ptr<const VulkanImageView> VulkanImageView::Make(
        const VulkanSharedContext* sharedCtx,
        VkImage image,
        VkFormat format,
        Usage usage,
        uint32_t miplevels,
        sk_sp<VulkanYcbcrConversion> ycbcrConversion) {
    void* pNext = nullptr;
    VkSamplerYcbcrConversionInfo conversionInfo;
    if (ycbcrConversion) {
        conversionInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO;
        conversionInfo.pNext = nullptr;
        conversionInfo.conversion = ycbcrConversion->ycbcrConversion();
        pNext = &conversionInfo;
    }

    RsVulkanImageViewPlan plan{};
    skia_rs_graphite_vk_core_plan_image_view(
            static_cast<uint32_t>(format), static_cast<uint32_t>(usage), miplevels, &plan);

    VkImageViewCreateInfo viewInfo = {
            VK_STRUCTURE_TYPE_IMAGE_VIEW_CREATE_INFO,
            pNext,
            0,
            image,
            VK_IMAGE_VIEW_TYPE_2D,
            format,
            {VK_COMPONENT_SWIZZLE_IDENTITY,
             VK_COMPONENT_SWIZZLE_IDENTITY,
             VK_COMPONENT_SWIZZLE_IDENTITY,
             VK_COMPONENT_SWIZZLE_IDENTITY},
            {plan.aspect_flags, 0, plan.mip_levels, 0, 1},
    };

    VkImageView imageView;
    VkResult result;
    VULKAN_CALL_RESULT(sharedCtx,
                       result,
                       CreateImageView(sharedCtx->device(), &viewInfo, nullptr, &imageView));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    return std::unique_ptr<VulkanImageView>(
            new VulkanImageView(sharedCtx, imageView, usage, std::move(ycbcrConversion)));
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
    VULKAN_CALL(fSharedContext->interface(),
                DestroyImageView(fSharedContext->device(), fImageView, nullptr));
}

// ============================================================================
// VulkanSampler (`VulkanSampler.cpp`)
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
    const bool hasReqFilter = ycbcrConversion && ycbcrConversion->requiredFilter().has_value();
    const uint32_t reqFilter =
            hasReqFilter ? static_cast<uint32_t>(ycbcrConversion->requiredFilter().value()) : 0;

    RsVulkanSamplerCreatePlan plan{};
    skia_rs_graphite_vk_core_plan_sampler_create(
            static_cast<uint32_t>(desc.samplingOptions().filter),
            static_cast<uint32_t>(desc.samplingOptions().mipmap),
            static_cast<uint32_t>(desc.tileModeX()),
            static_cast<uint32_t>(desc.tileModeY()),
            hasReqFilter,
            reqFilter,
            &plan);

    VkSamplerCreateInfo samplerInfo = {};
    samplerInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;

    VkSamplerYcbcrConversionInfo conversionInfo = {};
    if (ycbcrConversion) {
        conversionInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO;
        conversionInfo.conversion = ycbcrConversion->ycbcrConversion();
        samplerInfo.pNext = &conversionInfo;
    }

    samplerInfo.magFilter = static_cast<VkFilter>(plan.mag_filter);
    samplerInfo.minFilter = static_cast<VkFilter>(plan.min_filter);
    samplerInfo.mipmapMode = static_cast<VkSamplerMipmapMode>(plan.mipmap_mode);
    samplerInfo.addressModeU = static_cast<VkSamplerAddressMode>(plan.address_mode_u);
    samplerInfo.addressModeV = static_cast<VkSamplerAddressMode>(plan.address_mode_v);
    samplerInfo.addressModeW = static_cast<VkSamplerAddressMode>(plan.address_mode_w);
    samplerInfo.mipLodBias = plan.mip_lod_bias;
    samplerInfo.anisotropyEnable = plan.anisotropy_enable;
    samplerInfo.maxAnisotropy = plan.max_anisotropy;
    samplerInfo.compareEnable = plan.compare_enable;
    samplerInfo.compareOp = static_cast<VkCompareOp>(plan.compare_op);
    samplerInfo.minLod = plan.min_lod;
    samplerInfo.maxLod = plan.max_lod;
    samplerInfo.borderColor = static_cast<VkBorderColor>(plan.border_color);
    samplerInfo.unnormalizedCoordinates = plan.unnormalized_coordinates;

    VkSampler sampler;
    VkResult result;
    VULKAN_CALL_RESULT(sharedContext,
                       result,
                       CreateSampler(sharedContext->device(), &samplerInfo, nullptr, &sampler));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    return sk_sp<VulkanSampler>(
            new VulkanSampler(sharedContext, desc, sampler, std::move(ycbcrConversion)));
}

void VulkanSampler::freeGpuData() {
    const VulkanSharedContext* sharedContext =
            static_cast<const VulkanSharedContext*>(this->sharedContext());
    SkASSERT(fSampler);
    VULKAN_CALL(sharedContext->interface(),
                DestroySampler(sharedContext->device(), fSampler, nullptr));
    fSampler = VK_NULL_HANDLE;
}

// ============================================================================
// VulkanSharedContext (`VulkanSharedContext.cpp`)
// ============================================================================

sk_sp<SharedContext> VulkanSharedContext::Make(const VulkanBackendContext& context,
                                               const ContextOptions& options) {
    uint32_t validation = skia_rs_graphite_vk_core_validate_shared_context_handles(
            context.fInstance != VK_NULL_HANDLE,
            context.fPhysicalDevice != VK_NULL_HANDLE,
            context.fDevice != VK_NULL_HANDLE,
            context.fQueue != VK_NULL_HANDLE,
            static_cast<bool>(context.fGetProc));
    if (validation == 1) {
        SKIA_LOG_E("Failed to create VulkanSharedContext because either fInstance,"
                   "fPhysicalDevice, fDevice, or fQueue in the VulkanBackendContext is"
                   "VK_NULL_HANDLE.");
        return nullptr;
    }
    if (validation == 2) {
        SKIA_LOG_E("Failed to create VulkanSharedContext because there is no valid VulkanGetProc"
                   "on the VulkanBackendContext");
        return nullptr;
    }

    skgpu::VulkanExtensions noExtensions;
    const skgpu::VulkanExtensions* extensions = &noExtensions;
    if (context.fVkExtensions) {
        extensions = context.fVkExtensions;
    }

    uint32_t physDevVersion = 0;
    sk_sp<const skgpu::VulkanInterface> interface =
            skgpu::MakeInterface(context, extensions, nullptr, &physDevVersion);
    if (!interface) {
        SKIA_LOG_E("Failed to create VulkanInterface.");
        return nullptr;
    }

    VkPhysicalDeviceFeatures2 features;
    const VkPhysicalDeviceFeatures2* featuresPtr;
    if (!context.fDeviceFeatures2 && context.fDeviceFeatures) {
        features.pNext = nullptr;
        features.features = *context.fDeviceFeatures;
        featuresPtr = &features;
    } else {
        featuresPtr = context.fDeviceFeatures2;
    }

    std::unique_ptr<const VulkanCaps> caps(new VulkanCaps(options,
                                                          interface.get(),
                                                          context.fPhysicalDevice,
                                                          physDevVersion,
                                                          featuresPtr,
                                                          extensions,
                                                          context.fProtectedContext));

    sk_sp<skgpu::VulkanMemoryAllocator> memoryAllocator = context.fMemoryAllocator;
    if (!memoryAllocator) {
        SKIA_LOG_E("No supplied vulkan memory allocator and unable to create one internally.");
        return nullptr;
    }

    return sk_sp<SharedContext>(new VulkanSharedContext(context,
                                                        std::move(interface),
                                                        std::move(memoryAllocator),
                                                        std::move(caps),
                                                        options.fExecutor,
                                                        options.fPersistentPipelineStorage,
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
        : SharedContext(std::move(caps),
                        BackendApi::kVulkan,
                        executor,
                        userDefinedKnownRuntimeEffects)
        , fInterface(std::move(interface))
        , fMemoryAllocator(std::move(memoryAllocator))
        , fPhysDevice(backendContext.fPhysicalDevice)
        , fDevice(backendContext.fDevice)
        , fQueueIndex(backendContext.fGraphicsQueueIndex)
        , fDeviceLostContext(backendContext.fDeviceLostContext)
        , fDeviceLostProc(backendContext.fDeviceLostProc) {
    fPipelineCache =
            this->createPipelineCache(backendContext.fPhysicalDevice, persistentPipelineStorage);
    fThreadSafeResourceProvider = std::make_unique<VulkanThreadSafeResourceProvider>(
            this->makeResourceProvider(&fSingleOwner,
                                       SK_InvalidGenID,
                                       kThreadedSafeResourceBudget));
}

VulkanSharedContext::~VulkanSharedContext() {
    if (fPipelineCache != VK_NULL_HANDLE) {
        VULKAN_CALL(this->interface(),
                    DestroyPipelineCache(this->device(), fPipelineCache, nullptr));
        fPipelineCache = VK_NULL_HANDLE;
    }
    fThreadSafeResourceProvider.reset();
    this->globalCache()->deleteResources();
}

VkPipelineCache VulkanSharedContext::createPipelineCache(
        VkPhysicalDevice physDev, PersistentPipelineStorage* persistentPipelineStorage) {
    VkPipelineCacheCreateInfo createInfo = {};
    createInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_CACHE_CREATE_INFO;
    createInfo.initialDataSize = 0;
    createInfo.pInitialData = nullptr;

    sk_sp<SkData> cachedData;
    if (persistentPipelineStorage) {
        cachedData = persistentPipelineStorage->load();
        if (cachedData &&
            skia_rs_graphite_vk_core_pipeline_cache_has_v1_header(
                    cachedData->bytes(), cachedData->size())) {
            VkPhysicalDeviceProperties2 props;
            props.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2;
            props.pNext = nullptr;
            VULKAN_CALL(fInterface.get(), GetPhysicalDeviceProperties2(physDev, &props));

            const VkPhysicalDeviceProperties& physDevProps = props.properties;
            if (skia_rs_graphite_vk_core_validate_pipeline_cache_v1_header(
                        cachedData->bytes(),
                        cachedData->size(),
                        physDevProps.vendorID,
                        physDevProps.deviceID,
                        physDevProps.pipelineCacheUUID)) {
                createInfo.initialDataSize = cachedData->size();
                createInfo.pInitialData = cachedData->data();
                fLastKnownPersistentPipelineStorageSize = createInfo.initialDataSize;
            }
        }
    }

    VkResult result;
    VkPipelineCache pipelineCache = VK_NULL_HANDLE;
    VULKAN_CALL_RESULT(
            this,
            result,
            CreatePipelineCache(this->device(), &createInfo, nullptr, &pipelineCache));
    if (VK_SUCCESS != result) {
        SKIA_LOG_W("CreatePipelineCache failed");
        return VK_NULL_HANDLE;
    }

    return pipelineCache;
}

VulkanThreadSafeResourceProvider* VulkanSharedContext::threadSafeResourceProvider() const {
    return static_cast<VulkanThreadSafeResourceProvider*>(fThreadSafeResourceProvider.get());
}

void VulkanSharedContext::syncPipelineData(PersistentPipelineStorage* persistentPipelineStorage,
                                           size_t maxSize) {
    SkASSERT(persistentPipelineStorage);

    if (fPipelineCache == VK_NULL_HANDLE || !fHasNewVkPipelineCacheData) {
        return;
    }

    size_t origDataSize = 0;
    VkResult result;
    VULKAN_CALL_RESULT(
            this,
            result,
            GetPipelineCacheData(this->device(), fPipelineCache, &origDataSize, nullptr));
    if (result != VK_SUCCESS) {
        return;
    }

    RsSyncPipelineDataPlan plan{};
    skia_rs_graphite_vk_core_plan_sync_pipeline_data(
            this->vulkanCaps().supportsPipelineCreationCacheControl(),
            fLastKnownPersistentPipelineStorageSize,
            origDataSize,
            maxSize,
            &plan);
    if (!plan.should_read_data) {
        return;
    }

    size_t cappedDataSize = plan.capped_size;
    std::unique_ptr<uint8_t[]> data(new uint8_t[cappedDataSize]);

    VULKAN_CALL_RESULT_NOCHECK(
            this->interface(),
            result,
            GetPipelineCacheData(
                    this->device(), fPipelineCache, &cappedDataSize, static_cast<void*>(data.get())));
    this->checkVkResult(result);
    if ((result != VK_SUCCESS) && (result != VK_INCOMPLETE)) {
        return;
    }

    fLastKnownPersistentPipelineStorageSize = origDataSize;
    fHasNewVkPipelineCacheData = false;
    persistentPipelineStorage->store(*SkData::MakeWithoutCopy(data.get(), cappedDataSize));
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
    return VulkanGraphicsPipeline::Make(this,
                                        runtimeDict,
                                        pipelineKey,
                                        pipelineDesc,
                                        renderPassDesc,
                                        pipelineCreationFlags,
                                        compilationID);
}

bool VulkanSharedContext::checkVkResult(VkResult result) const {
    uint32_t action = skia_rs_graphite_vk_core_classify_vk_result(static_cast<int32_t>(result));
    switch (action) {
        case 0:  // Success
            return true;
        case 1:  // DeviceLost
        case 2:  // UnknownError
        {
            SkAutoMutexExclusive lock(fDeviceIsLostMutex);
            if (fDeviceIsLost) {
                return false;
            }
            fDeviceIsLost = true;
        }
            skgpu::InvokeDeviceLostCallback(interface(),
                                            device(),
                                            fDeviceLostContext,
                                            fDeviceLostProc,
                                            vulkanCaps().supportsDeviceFaultInfo(),
                                            /*isUnknownError=*/action == 2);
            return false;
        case 3:  // OutOfMemory
            this->setOOMed();
            return false;
        default:
            return false;
    }
}

// ============================================================================
// VulkanTexture (`VulkanTexture.cpp`)
// ============================================================================

bool VulkanTexture::MakeVkImage(const VulkanSharedContext* sharedContext,
                                SkISize dimensions,
                                const TextureInfo& info,
                                CreatedImageInfo* outInfo) {
    SkASSERT(outInfo);
    const VulkanCaps& caps = sharedContext->vulkanCaps();
    const auto& vkInfo = TextureInfoPriv::Get<VulkanTextureInfo>(info);

    RsVulkanImageCreatePlan plan{};
    skia_rs_graphite_vk_core_plan_image_create(
            dimensions.width(),
            dimensions.height(),
            caps.maxTextureSize(),
            info.isProtected() == Protected::kYes,
            caps.protectedSupport(),
            static_cast<uint32_t>(vkInfo.fImageTiling),
            static_cast<uint8_t>(info.sampleCount()),
            vkInfo.fMipmapped == Mipmapped::kYes,
            static_cast<uint32_t>(vkInfo.fImageUsageFlags),
            caps.shouldAlwaysUseDedicatedImageMemory(),
            &plan);

    if (plan.error == 1) {
        SKIA_LOG_E("Tried to create VkImage with empty dimensions.");
        return false;
    }
    if (plan.error == 2) {
        SKIA_LOG_E("Tried to create VkImage with too large a size.");
        return false;
    }
    if (plan.error == 3) {
        SKIA_LOG_E("Tried to create %s VkImage in %s Context.",
                   info.isProtected() == Protected::kYes ? "protected" : "unprotected",
                   caps.protectedSupport() ? "protected" : "unprotected");
        return false;
    }

    SkASSERT(vkInfo.fImageTiling != VK_IMAGE_TILING_LINEAR ||
             plan.samples == VK_SAMPLE_COUNT_1_BIT);
    SkASSERT(info.isProtected() == Protected::kNo ||
             (caps.protectedSupport() && SkToBool(VK_IMAGE_CREATE_PROTECTED_BIT & vkInfo.fFlags)));

    const VkImageCreateInfo imageCreateInfo = {
            VK_STRUCTURE_TYPE_IMAGE_CREATE_INFO,
            nullptr,
            vkInfo.fFlags,
            VK_IMAGE_TYPE_2D,
            vkInfo.fFormat,
            {plan.width, plan.height, 1},
            plan.mip_levels,
            1,
            static_cast<VkSampleCountFlagBits>(plan.samples),
            vkInfo.fImageTiling,
            vkInfo.fImageUsageFlags,
            vkInfo.fSharingMode,
            0,
            nullptr,
            static_cast<VkImageLayout>(plan.initial_layout),
    };

    auto device = sharedContext->device();
    VkImage image = VK_NULL_HANDLE;
    VkResult result;
    VULKAN_CALL_RESULT(
            sharedContext, result, CreateImage(device, &imageCreateInfo, nullptr, &image));
    if (result != VK_SUCCESS) {
        SKIA_LOG_E("Failed call to vkCreateImage with error: %d", result);
        return false;
    }

    auto allocator = sharedContext->memoryAllocator();
    bool forceDedicatedMemory = plan.force_dedicated_memory;
    bool useLazyAllocation = plan.use_lazy_allocation;

    auto checkResult = [sharedContext](VkResult r) { return sharedContext->checkVkResult(r); };
    if (!skgpu::VulkanMemory::AllocImageMemory(allocator,
                                               image,
                                               info.isProtected(),
                                               forceDedicatedMemory,
                                               useLazyAllocation,
                                               checkResult,
                                               &outInfo->fMemoryAlloc)) {
        if (useLazyAllocation &&
            skgpu::VulkanMemory::AllocImageMemory(allocator,
                                                  image,
                                                  info.isProtected(),
                                                  forceDedicatedMemory,
                                                  /*useLazyAllocation=*/false,
                                                  checkResult,
                                                  &outInfo->fMemoryAlloc)) {
            SKIA_LOG_W("Could not allocate lazy image memory; using non-lazy instead.");
            useLazyAllocation = false;
        } else {
            const char* protectednessStr =
                    info.isProtected() == Protected::kYes ? "protected" : "unprotected";
            const char* memoryTypeStr = forceDedicatedMemory ? "dedicated" : "shared";
            SKIA_LOG_E("Failed to allocate %s %s image memory.", protectednessStr, memoryTypeStr);

            VULKAN_CALL(sharedContext->interface(), DestroyImage(device, image, nullptr));
            return false;
        }
    }

    VULKAN_CALL_RESULT(
            sharedContext,
            result,
            BindImageMemory(
                    device, image, outInfo->fMemoryAlloc.fMemory, outInfo->fMemoryAlloc.fOffset));
    if (result != VK_SUCCESS) {
        skgpu::VulkanMemory::FreeImageMemory(allocator, outInfo->fMemoryAlloc);
        VULKAN_CALL(sharedContext->interface(), DestroyImage(device, image, nullptr));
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
    if (!MakeVkImage(sharedContext, dimensions, info, &imageInfo)) {
        return nullptr;
    }

    return sk_sp<Texture>(new VulkanTexture(sharedContext,
                                            dimensions,
                                            info,
                                            std::move(imageInfo.fMutableState),
                                            imageInfo.fImage,
                                            imageInfo.fMemoryAlloc,
                                            Ownership::kOwned,
                                            std::move(ycbcrConversion),
                                            label));
}

sk_sp<Texture> VulkanTexture::MakeWrapped(const VulkanSharedContext* sharedContext,
                                          SkISize dimensions,
                                          const TextureInfo& info,
                                          sk_sp<MutableTextureState> mutableState,
                                          VkImage image,
                                          const VulkanAlloc& alloc,
                                          sk_sp<VulkanYcbcrConversion> ycbcrConversion,
                                          std::string_view label) {
    return sk_sp<Texture>(new VulkanTexture(sharedContext,
                                            dimensions,
                                            info,
                                            std::move(mutableState),
                                            image,
                                            alloc,
                                            Ownership::kWrapped,
                                            std::move(ycbcrConversion),
                                            label));
}

VulkanTexture::~VulkanTexture() {}

void VulkanTexture::setImageLayoutAndQueueIndex(VulkanCommandBuffer* cmdBuffer,
                                                VkImageLayout newLayout,
                                                VkAccessFlags dstAccessMask,
                                                VkPipelineStageFlags dstStageMask,
                                                uint32_t newQueueFamilyIndex) const {
    auto sharedContext = static_cast<const VulkanSharedContext*>(this->sharedContext());
    VkImageLayout currentLayout = this->currentLayout();

    std::optional<VkImageMemoryBarrier> imageMemoryBarrier =
            CreateVulkanImageMemoryBarrier(*sharedContext,
                                           fImage,
                                           this->vulkanTextureInfo(),
                                           currentLayout,
                                           this->currentQueueFamilyIndex(),
                                           newLayout,
                                           dstAccessMask,
                                           newQueueFamilyIndex);
    if (!imageMemoryBarrier) {
        return;
    }

    VkPipelineStageFlags srcStageMask =
            VkImageLayoutToPipelineSrcStageFlags(currentLayout, sharedContext->vulkanCaps());
    cmdBuffer->addImageMemoryBarrier(
            srcStageMask, dstStageMask, /*byRegion=*/false, &imageMemoryBarrier.value());

    skgpu::MutableTextureStates::SetVkImageLayout(this->mutableState(),
                                                  imageMemoryBarrier->newLayout);
    skgpu::MutableTextureStates::SetVkQueueFamilyIndex(this->mutableState(),
                                                       imageMemoryBarrier->dstQueueFamilyIndex);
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
        : Texture(sharedContext,
                  dimensions,
                  info,
                  uses_lazy_memory(alloc),
                  std::move(mutableState),
                  ownership,
                  label)
        , fImage(image)
        , fMemoryAlloc(alloc)
        , fYcbcrConversion(std::move(ycbcrConversion)) {
    SkASSERT(!uses_lazy_memory(fMemoryAlloc) || has_transient_usage(info));
    this->synchronizeBackendLabel();
}

void VulkanTexture::freeGpuData() {
    fImageViews.clear();

    if (this->ownership() != Ownership::kWrapped) {
        auto sharedContext = static_cast<const VulkanSharedContext*>(this->sharedContext());
        VULKAN_CALL(sharedContext->interface(),
                    DestroyImage(sharedContext->device(), fImage, nullptr));
        skgpu::VulkanMemory::FreeImageMemory(sharedContext->memoryAllocator(), fMemoryAlloc);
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
        if (fImageViews[i]->usage() == usage) {
            return fImageViews[i].get();
        }
    }

    auto sharedContext = static_cast<const VulkanSharedContext*>(this->sharedContext());
    const auto& vkTexInfo = this->vulkanTextureInfo();
    uint32_t miplevels = skia_rs_graphite_vk_core_compute_mip_level_count(
            this->dimensions().width(),
            this->dimensions().height(),
            vkTexInfo.fMipmapped == Mipmapped::kYes);
    auto imageView = VulkanImageView::Make(
            sharedContext, fImage, vkTexInfo.fFormat, usage, miplevels, fYcbcrConversion);
    return fImageViews.push_back(std::move(imageView)).get();
}

bool VulkanTexture::supportsInputAttachmentUsage() const {
    return skia_rs_graphite_vk_core_texture_supports_input_attachment_usage(
            static_cast<uint32_t>(this->vulkanTextureInfo().fImageUsageFlags));
}

size_t VulkanTexture::onUpdateGpuMemorySize() {
    if (!uses_lazy_memory(fMemoryAlloc)) {
        return this->gpuMemorySize();
    }

    auto sharedContext = static_cast<const VulkanSharedContext*>(this->sharedContext());
    VkDeviceSize committedMemory;
    VULKAN_CALL(sharedContext->interface(),
                GetDeviceMemoryCommitment(
                        sharedContext->device(), fMemoryAlloc.fMemory, &committedMemory));
    return committedMemory;
}

sk_sp<VulkanDescriptorSet> VulkanTexture::getCachedSingleTextureDescriptorSet(
        const Sampler* sampler) const {
    SkASSERT(sampler);
    for (auto& cachedSet : fCachedSingleTextureDescSets) {
        if (cachedSet.first->uniqueID() == sampler->uniqueID()) {
            return cachedSet.second;
        }
    }
    return nullptr;
}

void VulkanTexture::addCachedSingleTextureDescriptorSet(sk_sp<VulkanDescriptorSet> set,
                                                        sk_sp<const Sampler> sampler) const {
    SkASSERT(set);
    SkASSERT(sampler);
    fCachedSingleTextureDescSets.push_back(std::make_pair(std::move(sampler), std::move(set)));
}

sk_sp<VulkanFramebuffer> VulkanTexture::getCachedFramebuffer(
        const RenderPassDesc& renderPassDesc,
        const VulkanTexture* msaaTexture,
        const VulkanTexture* depthStencilTexture) const {
    for (auto& cachedFB : fCachedFramebuffers) {
        if (cachedFB->compatible(renderPassDesc, msaaTexture, depthStencilTexture)) {
            return cachedFB;
        }
    }
    return nullptr;
}

void VulkanTexture::addCachedFramebuffer(sk_sp<VulkanFramebuffer> fb) {
    SkASSERT(fb);
    fCachedFramebuffers.push_back(std::move(fb));
}

bool VulkanTexture::canUploadOnHost() const {
    return skia_rs_graphite_vk_core_texture_can_upload_on_host(
            static_cast<uint32_t>(this->vulkanTextureInfo().fImageUsageFlags),
            this->shareable() != Shareable::kNo,
            this->isBusyOnGPU(),
            static_cast<uint32_t>(this->currentLayout()));
}

bool VulkanTexture::uploadDataOnHost(const UploadSource& source) {
    SkASSERT(source.formatXferFn().isIdentity());
    SkASSERT(source.view().proxy()->unique());
    SkASSERT(source.view().proxy()->texture() == this);
    SkASSERT(this->shareable() == Shareable::kNo);
    SkASSERT(!this->isBusyOnGPU());
    SkASSERT(this->vulkanTextureInfo().fImageUsageFlags & VK_IMAGE_USAGE_HOST_TRANSFER_BIT);
    SkASSERT(this->currentLayout() == VK_IMAGE_LAYOUT_UNDEFINED);

    auto sharedContext = static_cast<const VulkanSharedContext*>(this->sharedContext());
    SkSpan<const MipLevel> levels = source.levels();
    const unsigned int mipLevelCount = levels.size();

    const TextureInfo& textureInfo = this->textureInfo();
    const TextureFormat format = TextureInfoPriv::ViewFormat(textureInfo);
    const VkImageAspectFlags aspectFlags = GetVkImageAspectFlags(format);

    VkHostImageLayoutTransitionInfo transition = {};
    transition.sType = VK_STRUCTURE_TYPE_HOST_IMAGE_LAYOUT_TRANSITION_INFO;
    transition.image = fImage;
    transition.oldLayout = VK_IMAGE_LAYOUT_UNDEFINED;
    transition.newLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    transition.subresourceRange.aspectMask = aspectFlags;
    transition.subresourceRange.levelCount = mipLevelCount;
    transition.subresourceRange.layerCount = 1;

    if (VULKAN_CALL(sharedContext->interface(),
                    TransitionImageLayout(sharedContext->device(), 1, &transition)) != VK_SUCCESS) {
        return false;
    }
    this->updateImageLayout(VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL);

    const SkIRect& dstRect = source.dstRect();
    SkASSERT(mipLevelCount == 1 || dstRect == SkIRect::MakeSize(this->dimensions()));

    skia_private::STArray<16, size_t> rowBytes;
    rowBytes.reserve_exact(mipLevelCount);
    for (unsigned int i = 0; i < mipLevelCount; ++i) {
        rowBytes.push_back(levels[i].fRowBytes);
    }

    skia_private::STArray<16, RsHostUploadCopyRegionPlan> regionPlans;
    regionPlans.resize_back(mipLevelCount);
    const int bpp = TextureFormatBytesPerBlock(format);
    size_t plannedCount = skia_rs_graphite_vk_core_plan_host_upload_copy_regions(
            static_cast<uint8_t>(format),
            dstRect.x(),
            dstRect.y(),
            dstRect.width(),
            dstRect.height(),
            rowBytes.data(),
            rowBytes.size(),
            bpp,
            regionPlans.data(),
            regionPlans.size());

    skia_private::TArray<VkMemoryToImageCopy> copyRegions(plannedCount);
    for (size_t i = 0; i < plannedCount; ++i) {
        const RsHostUploadCopyRegionPlan& p = regionPlans[i];
        VkMemoryToImageCopy copyRegion = {};
        copyRegion.sType = VK_STRUCTURE_TYPE_MEMORY_TO_IMAGE_COPY;
        copyRegion.pHostPointer = levels[i].fPixels;
        copyRegion.memoryRowLength = p.memory_row_length;
        copyRegion.memoryImageHeight = 0;
        copyRegion.imageSubresource.aspectMask = p.aspect_mask;
        copyRegion.imageSubresource.mipLevel = p.mip_level;
        copyRegion.imageSubresource.layerCount = 1;
        copyRegion.imageOffset.x = p.offset_x;
        copyRegion.imageOffset.y = p.offset_y;
        copyRegion.imageExtent.width = p.extent_width;
        copyRegion.imageExtent.height = p.extent_height;
        copyRegion.imageExtent.depth = 1;
        copyRegions.push_back(copyRegion);
    }

    VkCopyMemoryToImageInfo copyInfo = {};
    copyInfo.sType = VK_STRUCTURE_TYPE_COPY_MEMORY_TO_IMAGE_INFO;
    copyInfo.dstImage = fImage;
    copyInfo.dstImageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;
    copyInfo.regionCount = copyRegions.size();
    copyInfo.pRegions = copyRegions.data();

    const VkResult result = VULKAN_CALL(sharedContext->interface(),
                                        CopyMemoryToImage(sharedContext->device(), &copyInfo));
    return result == VK_SUCCESS;
}

}  // namespace skgpu::graphite
