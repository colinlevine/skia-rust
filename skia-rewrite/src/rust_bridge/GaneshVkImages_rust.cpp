/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-ganesh-vk-core` (Buffer, Image, ImageView, Texture,
// RenderTarget, TextureRenderTarget) with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/vk/GrVkBackendSurfacePriv.h"
#include "src/gpu/ganesh/vk/GrVkBuffer.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkCommandBuffer.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorSet.h"
#include "src/gpu/ganesh/vk/GrVkFramebuffer.h"
#include "src/gpu/ganesh/vk/GrVkGpu.h"
#include "src/gpu/ganesh/vk/GrVkImage.h"
#include "src/gpu/ganesh/vk/GrVkImageView.h"
#include "src/gpu/ganesh/vk/GrVkRenderPass.h"
#include "src/gpu/ganesh/vk/GrVkRenderTarget.h"
#include "src/gpu/ganesh/vk/GrVkResourceProvider.h"
#include "src/gpu/ganesh/vk/GrVkSamplerYcbcrConversion.h"
#include "src/gpu/ganesh/vk/GrVkTexture.h"
#include "src/gpu/ganesh/vk/GrVkTextureRenderTarget.h"
#include "src/gpu/ganesh/vk/GrVkUniformHandler.h"
#include "src/gpu/ganesh/vk/GrVkUtil.h"
#include "src/gpu/vk/VulkanMemory.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_core.h"

#include <cstdint>
#include <cstring>
#include <memory>
#include <type_traits>
#include <utility>

namespace {

#ifndef SKIA_RS_U_template_class_H_uint64_t_anonymous_vk_to_u64_H_b32aa1
#define SKIA_RS_U_template_class_H_uint64_t_anonymous_vk_to_u64_H_b32aa1
template <typename H>
inline uint64_t vk_to_u64(H h) {
    if constexpr (std::is_pointer_v<H>) {
        return reinterpret_cast<uintptr_t>(h);
    } else {
        return static_cast<uint64_t>(h);
    }
}
#endif

#ifndef SKIA_RS_U_template_class_H_H_anonymous_u64_to_vk_uint64_t_6a4072
#define SKIA_RS_U_template_class_H_H_anonymous_u64_to_vk_uint64_t_6a4072
template <typename H>
inline H u64_to_vk(uint64_t v) {
    if constexpr (std::is_pointer_v<H>) {
        return reinterpret_cast<H>(static_cast<uintptr_t>(v));
    } else {
        return static_cast<H>(v);
    }
}
#endif

#ifndef SKIA_RS_U_bool_anonymous_vk_check_result_cb_void_int32_t_c_d40754
#define SKIA_RS_U_bool_anonymous_vk_check_result_cb_void_int32_t_c_d40754
bool vk_check_result_cb(void* gpuCtx, int32_t res, const char* opName, bool logOnErr) {
    auto* gpu = static_cast<GrVkGpu*>(gpuCtx);
    VkResult vkRes = static_cast<VkResult>(res);
    if (logOnErr) {
        GR_VK_LOG_IF_NOT_SUCCESS(gpu, vkRes, "%s", opName ? opName : "");
        SkASSERT(VK_SUCCESS == vkRes || VK_ERROR_DEVICE_LOST == vkRes);
    }
    return gpu->checkVkResult(vkRes);
}
#endif

#ifndef SKIA_RS_U_struct_anonymous_VkCtx_84e9ac
#define SKIA_RS_U_struct_anonymous_VkCtx_84e9ac
struct VkCtx {
    SkiaRsVkDeviceCtx c;
    explicit VkCtx(const GrVkGpu* g)
            : c{&g->vkInterface()->fFunctions, g->device(), const_cast<GrVkGpu*>(g), vk_check_result_cb} {}
    operator const SkiaRsVkDeviceCtx*() const { return &c; }
};
#endif

inline void copy_ffi_attachments_desc(const SkiaRsVkAttachmentsDescriptor& src,
                                      GrVkRenderPass::AttachmentsDescriptor* dst) {
    auto cp = [](const AttachmentDesc& s, GrVkRenderPass::AttachmentsDescriptor::AttachmentDesc& d) {
        d.fFormat = static_cast<VkFormat>(s.format);
        d.fSamples = s.samples;
        d.fLoadStoreOps = GrVkRenderPass::LoadStoreOps(
                static_cast<VkAttachmentLoadOp>(s.load_store_ops.load_op),
                static_cast<VkAttachmentStoreOp>(s.load_store_ops.store_op));
    };
    cp(src.color, dst->fColor);
    cp(src.resolve, dst->fResolve);
    cp(src.stencil, dst->fStencil);
    dst->fAttachmentCount = src.attachment_count;
}

}  // namespace

// ============================================================================
// 1. GrVkBuffer
// ============================================================================

GrVkBuffer::GrVkBuffer(GrVkGpu* gpu, size_t sizeInBytes, GrGpuBufferType bufferType,
                       GrAccessPattern accessPattern, VkBuffer buffer,
                       const skgpu::VulkanAlloc& alloc, const GrVkDescriptorSet* uniformDS,
                       std::string_view label)
        : GrGpuBuffer(gpu, sizeInBytes, bufferType, accessPattern, label)
        , fBuffer(buffer), fAlloc(alloc), fUniformDescriptorSet(uniformDS) {
    SkASSERT(accessPattern != kDynamic_GrAccessPattern || this->isVkMappable());
    SkASSERT(bufferType != GrGpuBufferType::kUniform || uniformDS);
    this->registerWithCache(skgpu::Budgeted::kYes);
}
GrVkBuffer::~GrVkBuffer() = default;

sk_sp<GrVkBuffer> GrVkBuffer::Make(
        GrVkGpu* gpu, size_t size, GrGpuBufferType bufferType, GrAccessPattern accessPattern) {
    uint64_t rawBuf = 0;
    bool isProtected = false;
    uint32_t allocUsageU32 = 0;
    if (!skia_rs_ganesh_vk_core_create_buffer(
                VkCtx(gpu), size, static_cast<uint32_t>(bufferType), static_cast<uint32_t>(accessPattern),
                gpu->protectedContext(), gpu->vkCaps().gpuOnlyBuffersMorePerformant(),
                &rawBuf, &isProtected, &allocUsageU32)) {
        return nullptr;
    }
    VkBuffer buffer = u64_to_vk<VkBuffer>(rawBuf);
    auto allocUsage = static_cast<skgpu::VulkanMemoryAllocator::BufferUsage>(allocUsageU32);
    bool persistMap = gpu->vkCaps().shouldPersistentlyMapCpuToGpuBuffers();
    auto checkRes = [gpu, allocUsage, persistMap](VkResult r) {
        GR_VK_LOG_IF_NOT_SUCCESS(gpu, r, "AllocBufferMemory (usage:%d, persist:%d)", (int)allocUsage, (int)persistMap);
        return gpu->checkVkResult(r);
    };
    auto* allocator = gpu->memoryAllocator();
    skgpu::VulkanAlloc alloc;
    if (!skgpu::VulkanMemory::AllocBufferMemory(
                allocator, buffer, skgpu::Protected(isProtected), allocUsage, persistMap, checkRes, &alloc)) {
        skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), SkiaRsVkDestroyKind_Buffer, rawBuf);
        return nullptr;
    }
    if (!skia_rs_ganesh_vk_core_bind_buffer_memory(VkCtx(gpu), rawBuf, vk_to_u64(alloc.fMemory), alloc.fOffset)) {
        skgpu::VulkanMemory::FreeBufferMemory(allocator, alloc);
        skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), SkiaRsVkDestroyKind_Buffer, rawBuf);
        return nullptr;
    }
    const GrVkDescriptorSet* uniformDS = nullptr;
    if (bufferType == GrGpuBufferType::kUniform) {
        uniformDS = gpu->resourceProvider().getUniformDescriptorSet();
        if (!uniformDS) {
            skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), SkiaRsVkDestroyKind_Buffer, rawBuf);
            skgpu::VulkanMemory::FreeBufferMemory(allocator, alloc);
            return nullptr;
        }
        skia_rs_ganesh_vk_core_write_uniform_descriptor_set(
                VkCtx(gpu), vk_to_u64(*uniformDS->descriptorSet()), GrVkUniformHandler::kUniformBinding, rawBuf, size);
    }
    return sk_sp<GrVkBuffer>(new GrVkBuffer(gpu, size, bufferType, accessPattern, buffer, alloc, uniformDS, "MakeVkBuffer"));
}

void GrVkBuffer::vkMap(size_t readOffset, size_t readSize) {
    SkASSERT(!fMapPtr);
    if (!this->isVkMappable()) return;
    SkASSERT(this->internalHasNoCommandBufferUsages() && fAlloc.fSize >= readOffset + readSize);
    GrVkGpu* gpu = this->getVkGpu();
    auto* alloc = gpu->memoryAllocator();
    auto checkRes = [gpu](VkResult r) {
        GR_VK_LOG_IF_NOT_SUCCESS(gpu, r, "skgpu::VulkanMemory::Map/Invalidate");
        return gpu->checkVkResult(r);
    };
    fMapPtr = skgpu::VulkanMemory::MapAlloc(alloc, fAlloc, checkRes);
    if (fMapPtr && readSize != 0) {
        skgpu::VulkanMemory::InvalidateMappedAlloc(alloc, fAlloc, readOffset, readSize, checkRes);
    }
}

void GrVkBuffer::vkUnmap(size_t flushOffset, size_t flushSize) {
    SkASSERT(fMapPtr && this->isVkMappable() && fAlloc.fSize >= flushOffset + flushSize);
    GrVkGpu* gpu = this->getVkGpu();
    auto* alloc = gpu->memoryAllocator();
    auto checkRes = [gpu](VkResult r) {
        GR_VK_LOG_IF_NOT_SUCCESS(gpu, r, "skgpu::VulkanMemory::FlushMappedAlloc");
        return gpu->checkVkResult(r);
    };
    skgpu::VulkanMemory::FlushMappedAlloc(alloc, fAlloc, flushOffset, flushSize, checkRes);
    skgpu::VulkanMemory::UnmapAlloc(alloc, fAlloc);
}

void GrVkBuffer::copyCpuDataToGpuBuffer(const void* src, size_t offset, size_t size) {
    SkASSERT(src);
    GrVkGpu* gpu = this->getVkGpu();
    if (skia_rs_ganesh_vk_core_can_use_cmd_update_buffer(
                offset, size, gpu->vkCaps().avoidUpdateBuffers())) {
        gpu->updateBuffer(sk_ref_sp(this), src, offset, size);
    } else {
        auto transferBuf = gpu->getContext()->priv().resourceProvider()->createBuffer(
                src, size, GrGpuBufferType::kXferCpuToGpu, kDynamic_GrAccessPattern);
        if (transferBuf) {
            gpu->transferFromBufferToBuffer(
                    std::move(transferBuf), 0, sk_ref_sp(this), offset, size);
        }
    }
}

void GrVkBuffer::addMemoryBarrier(VkAccessFlags srcAccess, VkAccessFlags dstAccess,
                                  VkPipelineStageFlags srcStage, VkPipelineStageFlags dstStage,
                                  bool byRegion) const {
    VkBufferMemoryBarrier barrier = {
            VK_STRUCTURE_TYPE_BUFFER_MEMORY_BARRIER, nullptr, srcAccess, dstAccess,
            VK_QUEUE_FAMILY_IGNORED, VK_QUEUE_FAMILY_IGNORED, fBuffer, 0, this->size(),
    };
    this->getVkGpu()->addBufferMemoryBarrier(srcStage, dstStage, byRegion, &barrier);
}

void GrVkBuffer::vkRelease() {
    if (this->wasDestroyed()) return;
    if (fMapPtr) {
        this->vkUnmap(0, this->size());
        fMapPtr = nullptr;
    }
    fUniformDescriptorSet.reset();
    SkASSERT(fBuffer && fAlloc.fMemory && fAlloc.fBackendMemory);
    skia_rs_ganesh_vk_core_destroy_handle(VkCtx(this->getVkGpu()), SkiaRsVkDestroyKind_Buffer, vk_to_u64(fBuffer));
    fBuffer = VK_NULL_HANDLE;
    skgpu::VulkanMemory::FreeBufferMemory(this->getVkGpu()->memoryAllocator(), fAlloc);
    fAlloc.fMemory = VK_NULL_HANDLE;
    fAlloc.fBackendMemory = 0;
}

void GrVkBuffer::onRelease() { this->vkRelease(); this->GrGpuBuffer::onRelease(); }
void GrVkBuffer::onAbandon() { this->vkRelease(); this->GrGpuBuffer::onAbandon(); }
void GrVkBuffer::onMap(MapType type) {
    this->vkMap(0, skia_rs_ganesh_vk_core_buffer_map_read_size(type == MapType::kRead, this->size()));
}
void GrVkBuffer::onUnmap(MapType type) {
    this->vkUnmap(0, skia_rs_ganesh_vk_core_buffer_unmap_flush_size(
                             type == MapType::kWriteDiscard, this->size()));
}
bool GrVkBuffer::onClearToZero() { return this->getVkGpu()->zeroBuffer(sk_ref_sp(this)); }
bool GrVkBuffer::onUpdateData(const void* src, size_t offset, size_t size, bool) {
    if (this->isVkMappable()) {
        this->vkMap(0, 0);
        if (!fMapPtr) return false;
        memcpy(SkTAddOffset<void>(fMapPtr, offset), src, size);
        this->vkUnmap(offset, size);
        fMapPtr = nullptr;
    } else {
        this->copyCpuDataToGpuBuffer(src, offset, size);
    }
    return true;
}
GrVkGpu* GrVkBuffer::getVkGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrVkGpu*>(this->getGpu());
}
const VkDescriptorSet* GrVkBuffer::uniformDescriptorSet() const {
    SkASSERT(fUniformDescriptorSet);
    return fUniformDescriptorSet->descriptorSet();
}

// ============================================================================
// 2. GrVkImageView
// ============================================================================

sk_sp<const GrVkImageView> GrVkImageView::Make(GrVkGpu* gpu, VkImage image, VkFormat format,
                                               Type viewType, uint32_t miplevels,
                                               const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    sk_sp<GrVkSamplerYcbcrConversion> conv;
    uint64_t convHandle = 0;
    if (ycbcrInfo.isValid()) {
        SkASSERT(gpu->vkCaps().supportsYcbcrConversion() && format == ycbcrInfo.format());
        conv.reset(gpu->resourceProvider().findOrCreateCompatibleSamplerYcbcrConversion(ycbcrInfo));
        if (!conv) return nullptr;
        convHandle = vk_to_u64(conv->ycbcrConversion());
    }
    uint64_t view = 0;
    if (!skia_rs_ganesh_vk_core_create_image_view(
                VkCtx(gpu), vk_to_u64(image), static_cast<uint32_t>(format), viewType == kStencil_Type,
                miplevels, convHandle, &view)) {
        return nullptr;
    }
    return sk_sp<const GrVkImageView>(new GrVkImageView(gpu, u64_to_vk<VkImageView>(view), std::move(conv)));
}

GrVkImageView::~GrVkImageView() = default;

void GrVkImageView::freeGPUData() const {
    skia_rs_ganesh_vk_core_destroy_handle(VkCtx(fGpu), SkiaRsVkDestroyKind_ImageView, vk_to_u64(fImageView));
    fYcbcrConversion.reset();
}

// ============================================================================
// 3. GrVkImage
// ============================================================================

sk_sp<GrVkImage> GrVkImage::MakeStencil(GrVkGpu* gpu, SkISize dims, int samples, VkFormat fmt) {
    return GrVkImage::Make(gpu, dims, UsageFlags::kStencilAttachment, samples, fmt, 1,
                           skia_rs_ganesh_vk_core_stencil_image_usage_flags(), GrProtected::kNo,
                           GrMemoryless::kNo, skgpu::Budgeted::kYes);
}
sk_sp<GrVkImage> GrVkImage::MakeMSAA(GrVkGpu* gpu, SkISize dims, int samples, VkFormat fmt,
                                     GrProtected isProt, GrMemoryless memoryless) {
    SkASSERT(samples > 1);
    return GrVkImage::Make(gpu, dims, UsageFlags::kColorAttachment, samples, fmt, 1,
                           skia_rs_ganesh_vk_core_msaa_image_usage_flags(
                                   memoryless == GrMemoryless::kYes),
                           isProt, memoryless, skgpu::Budgeted::kYes);
}
sk_sp<GrVkImage> GrVkImage::MakeTexture(GrVkGpu* gpu, SkISize dims, VkFormat fmt, uint32_t mips,
                                        GrRenderable renderable, int samples,
                                        skgpu::Budgeted budgeted, GrProtected isProt) {
    auto plan = skia_rs_ganesh_vk_core_texture_image_usage_plan(renderable == GrRenderable::kYes);
    return GrVkImage::Make(gpu, dims, static_cast<UsageFlags>(plan.attachment_usages), samples, fmt,
                           mips, plan.vk_usage_flags, isProt, GrMemoryless::kNo, budgeted);
}

static bool make_views(GrVkGpu* gpu, const GrVkImageInfo& info,
                       GrAttachment::UsageFlags usages,
                       sk_sp<const GrVkImageView>* fbView,
                       sk_sp<const GrVkImageView>* texView) {
    auto plan = skia_rs_ganesh_vk_core_plan_image_views(static_cast<uint8_t>(usages));
    auto vt = plan.is_stencil_view ? GrVkImageView::kStencil_Type : GrVkImageView::kColor_Type;
    if (plan.create_framebuffer_view) {
        *fbView = GrVkImageView::Make(gpu, info.fImage, info.fFormat, vt, 1, info.fYcbcrConversionInfo);
        if (!*fbView) return false;
    }
    if (plan.create_texture_view) {
        *texView = GrVkImageView::Make(gpu, info.fImage, info.fFormat, vt, info.fLevelCount,
                                       info.fYcbcrConversionInfo);
        if (!*texView) return false;
    }
    return true;
}

sk_sp<GrVkImage> GrVkImage::Make(GrVkGpu* gpu, SkISize dims, UsageFlags usages, int samples,
                                 VkFormat fmt, uint32_t mips, VkImageUsageFlags vkUsage,
                                 GrProtected isProt, GrMemoryless, skgpu::Budgeted budgeted) {
    ImageDesc desc;
    desc.fImageType = VK_IMAGE_TYPE_2D;
    desc.fFormat = fmt;
    desc.fWidth = dims.width();
    desc.fHeight = dims.height();
    desc.fLevels = mips;
    desc.fSamples = samples;
    desc.fImageTiling = VK_IMAGE_TILING_OPTIMAL;
    desc.fUsageFlags = vkUsage;
    desc.fIsProtected = isProt;
    GrVkImageInfo info;
    if (!GrVkImage::InitImageInfo(gpu, desc, &info)) return nullptr;
    sk_sp<const GrVkImageView> fbView, texView;
    if (!make_views(gpu, info, usages, &fbView, &texView)) {
        GrVkImage::DestroyImageInfo(gpu, &info);
        return nullptr;
    }
    auto mts = sk_make_sp<skgpu::MutableTextureState>(
            skgpu::MutableTextureStates::MakeVulkan(info.fImageLayout, info.fCurrentQueueFamily));
    return sk_sp<GrVkImage>(new GrVkImage(gpu, dims, usages, info, std::move(mts),
                                          std::move(fbView), std::move(texView), budgeted,
                                          "MakeVkImage"));
}

sk_sp<GrVkImage> GrVkImage::MakeWrapped(GrVkGpu* gpu, SkISize dims, const GrVkImageInfo& info,
                                        sk_sp<skgpu::MutableTextureState> mts, UsageFlags usages,
                                        GrWrapOwnership ownership, GrWrapCacheable cacheable,
                                        std::string_view label, bool forSecondaryCB) {
    sk_sp<const GrVkImageView> fbView, texView;
    if (!forSecondaryCB && !make_views(gpu, info, usages, &fbView, &texView)) return nullptr;
    auto own = kBorrow_GrWrapOwnership == ownership ? GrBackendObjectOwnership::kBorrowed
                                                    : GrBackendObjectOwnership::kOwned;
    return sk_sp<GrVkImage>(new GrVkImage(gpu, dims, usages, info, std::move(mts),
                                          std::move(fbView), std::move(texView), own, cacheable,
                                          forSecondaryCB, label));
}

GrVkImage::GrVkImage(GrVkGpu* gpu, SkISize dims, UsageFlags usages, const GrVkImageInfo& info,
                     sk_sp<skgpu::MutableTextureState> mts, sk_sp<const GrVkImageView> fbView,
                     sk_sp<const GrVkImageView> texView, skgpu::Budgeted budgeted,
                     std::string_view label)
        : GrAttachment(gpu, dims, usages, info.fSampleCount,
                       info.fLevelCount > 1 ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo,
                       info.fProtected, label,
                       (info.fAlloc.fFlags & skgpu::VulkanAlloc::kLazilyAllocated_Flag)
                               ? GrMemoryless::kYes : GrMemoryless::kNo)
        , fInfo(info), fInitialQueueFamily(info.fCurrentQueueFamily), fMutableState(std::move(mts))
        , fFramebufferView(std::move(fbView)), fTextureView(std::move(texView)), fIsBorrowed(false) {
    this->init(gpu, false);
    this->registerWithCache(budgeted);
}

GrVkImage::GrVkImage(GrVkGpu* gpu, SkISize dims, UsageFlags usages, const GrVkImageInfo& info,
                     sk_sp<skgpu::MutableTextureState> mts, sk_sp<const GrVkImageView> fbView,
                     sk_sp<const GrVkImageView> texView, GrBackendObjectOwnership ownership,
                     GrWrapCacheable cacheable, bool forSecondaryCB, std::string_view label)
        : GrAttachment(gpu, dims, usages, info.fSampleCount,
                       info.fLevelCount > 1 ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo,
                       info.fProtected, label)
        , fInfo(info), fInitialQueueFamily(info.fCurrentQueueFamily), fMutableState(std::move(mts))
        , fFramebufferView(std::move(fbView)), fTextureView(std::move(texView))
        , fIsBorrowed(GrBackendObjectOwnership::kBorrowed == ownership) {
    this->init(gpu, forSecondaryCB);
    this->registerWithCacheWrapped(cacheable);
}

void GrVkImage::init(GrVkGpu* gpu, bool forSecondaryCB) {
    if (forSecondaryCB) {
        fResource.reset();
    } else if (fIsBorrowed) {
        fResource.reset(new BorrowedResource(gpu, fInfo.fImage, fInfo.fAlloc, fInfo.fImageTiling));
    } else {
        SkASSERT(VK_NULL_HANDLE != fInfo.fAlloc.fMemory);
        fResource.reset(new Resource(gpu, fInfo.fImage, fInfo.fAlloc, fInfo.fImageTiling));
    }
}

VkPipelineStageFlags GrVkImage::LayoutToPipelineSrcStageFlags(const VkImageLayout layout) {
    return static_cast<VkPipelineStageFlags>(
            skia_rs_ganesh_vk_core_layout_to_pipeline_src_stage_flags(static_cast<uint32_t>(layout)));
}
VkAccessFlags GrVkImage::LayoutToSrcAccessMask(const VkImageLayout layout) {
    return static_cast<VkAccessFlags>(
            skia_rs_ganesh_vk_core_layout_to_src_access_mask(static_cast<uint32_t>(layout)));
}

void GrVkImage::setImageLayoutAndQueueIndex(const GrVkGpu* gpu, VkImageLayout newLayout,
                                            VkAccessFlags dstAccessMask,
                                            VkPipelineStageFlags dstStageMask, bool byRegion,
                                            uint32_t newQueueFamilyIndex) {
    SkASSERT(!gpu->isDeviceLost());
    VkImageLayout curLayout = this->currentLayout();
    auto plan = skia_rs_ganesh_vk_core_solve_image_layout_transition(
            static_cast<uint32_t>(fInfo.fSharingMode), gpu->queueIndex(),
            static_cast<uint32_t>(curLayout), static_cast<uint32_t>(newLayout),
            this->currentQueueFamilyIndex(), newQueueFamilyIndex,
            static_cast<uint32_t>(fInfo.fFormat));
    if (!plan.emit_barrier) return;

    VkImageMemoryBarrier barrier = {
            VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, nullptr,
            plan.src_access_mask, dstAccessMask, curLayout, newLayout,
            plan.src_queue_family, plan.dst_queue_family, fInfo.fImage,
            {plan.aspect_flags, 0, fInfo.fLevelCount, 0, 1},
    };
    gpu->addImageMemoryBarrier(this->resource(), plan.src_stage_mask, dstStageMask, byRegion, &barrier);
    this->updateImageLayout(newLayout);
    this->setQueueFamilyIndex(plan.dst_queue_family);
}

bool GrVkImage::InitImageInfo(GrVkGpu* gpu, const ImageDesc& d, GrVkImageInfo* info) {
    uint64_t rawImg = 0;
    uint32_t initLayout = 0;
    bool useLazy = false, isProtRes = false;
    if (!skia_rs_ganesh_vk_core_create_image(
                VkCtx(gpu), static_cast<uint32_t>(d.fImageType), static_cast<uint32_t>(d.fFormat),
                d.fWidth, d.fHeight, d.fLevels, d.fSamples, static_cast<uint32_t>(d.fImageTiling),
                static_cast<uint32_t>(d.fUsageFlags), d.fIsProtected == GrProtected::kYes,
                gpu->protectedContext(), gpu->vkCaps().supportsProtectedContent(),
                &rawImg, &initLayout, &useLazy, &isProtRes)) {
        return false;
    }
    VkImage image = u64_to_vk<VkImage>(rawImg);
    auto checkRes = [gpu](VkResult r) {
        GR_VK_LOG_IF_NOT_SUCCESS(gpu, r, "skgpu::VulkanMemory::AllocImageMemory");
        return gpu->checkVkResult(r);
    };
    auto* allocator = gpu->memoryAllocator();
    skgpu::VulkanAlloc alloc;
    if (!skgpu::VulkanMemory::AllocImageMemory(
                allocator, image, skgpu::Protected(gpu->protectedContext()),
                gpu->vkCaps().shouldAlwaysUseDedicatedImageMemory(), useLazy, checkRes, &alloc) ||
        (useLazy && !SkToBool(alloc.fFlags & skgpu::VulkanAlloc::kLazilyAllocated_Flag))) {
        skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), SkiaRsVkDestroyKind_Image, rawImg);
        return false;
    }
    if (!skia_rs_ganesh_vk_core_bind_image_memory(VkCtx(gpu), rawImg, vk_to_u64(alloc.fMemory), alloc.fOffset)) {
        skgpu::VulkanMemory::FreeImageMemory(allocator, alloc);
        skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), SkiaRsVkDestroyKind_Image, rawImg);
        return false;
    }
    info->fImage = image; info->fAlloc = alloc; info->fImageTiling = d.fImageTiling;
    info->fImageLayout = static_cast<VkImageLayout>(initLayout); info->fFormat = d.fFormat;
    info->fImageUsageFlags = d.fUsageFlags; info->fSampleCount = d.fSamples; info->fLevelCount = d.fLevels;
    info->fCurrentQueueFamily = VK_QUEUE_FAMILY_IGNORED;
    info->fProtected = isProtRes ? GrProtected::kYes : GrProtected::kNo;
    info->fSharingMode = VK_SHARING_MODE_EXCLUSIVE;
    return true;
}

void GrVkImage::DestroyImageInfo(const GrVkGpu* gpu, GrVkImageInfo* info) {
    skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), SkiaRsVkDestroyKind_Image, vk_to_u64(info->fImage));
    skgpu::VulkanMemory::FreeImageMemory(gpu->memoryAllocator(), info->fAlloc);
}

GrVkImage::~GrVkImage() { SkASSERT(!fResource && !fFramebufferView && !fTextureView); }

void GrVkImage::prepareForPresent(GrVkGpu* gpu) {
    auto layout = static_cast<VkImageLayout>(skia_rs_ganesh_vk_core_prepare_for_present_layout(
            static_cast<uint32_t>(this->currentLayout()), fInitialQueueFamily,
            gpu->vkCaps().supportsSwapchain()));
    this->setImageLayoutAndQueueIndex(
            gpu, layout, 0, VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, false, fInitialQueueFamily);
}
void GrVkImage::prepareForExternal(GrVkGpu* gpu) {
    this->setImageLayoutAndQueueIndex(gpu, this->currentLayout(), 0,
                                      VK_PIPELINE_STAGE_BOTTOM_OF_PIPE_BIT, false,
                                      fInitialQueueFamily);
}
void GrVkImage::releaseImage() {
    fResource.reset();
    fFramebufferView.reset();
    fTextureView.reset();
    fCachedBlendingInputDescSet.reset();
    fCachedMSAALoadInputDescSet.reset();
}
void GrVkImage::onRelease() { this->releaseImage(); GrAttachment::onRelease(); }
void GrVkImage::onAbandon() { this->releaseImage(); GrAttachment::onAbandon(); }
void GrVkImage::setResourceRelease(sk_sp<RefCntedReleaseProc> h) {
    SkASSERT(fResource);
    fResource->setRelease(std::move(h));
}

void GrVkImage::Resource::freeGPUData() const {
    this->invokeReleaseProc();
    skia_rs_ganesh_vk_core_destroy_handle(VkCtx(fGpu), SkiaRsVkDestroyKind_Image, vk_to_u64(fImage));
    skgpu::VulkanMemory::FreeImageMemory(fGpu->memoryAllocator(), fAlloc);
}
void GrVkImage::BorrowedResource::freeGPUData() const { this->invokeReleaseProc(); }

static gr_rp<const GrVkDescriptorSet> get_or_create_input_ds(
        GrVkGpu* gpu, bool supportsInput, VkImageView view, VkImageLayout layout,
        gr_rp<const GrVkDescriptorSet>& slot) {
    if (!supportsInput) return nullptr;
    if (slot) return slot;
    slot.reset(gpu->resourceProvider().getInputDescriptorSet());
    if (!slot) return nullptr;
    skia_rs_ganesh_vk_core_write_input_descriptor_set(
            VkCtx(gpu), vk_to_u64(*slot->descriptorSet()), GrVkUniformHandler::kInputBinding,
            vk_to_u64(view), static_cast<uint32_t>(layout));
    return slot;
}

gr_rp<const GrVkDescriptorSet> GrVkImage::inputDescSetForBlending(GrVkGpu* gpu) {
    return get_or_create_input_ds(gpu, this->supportsInputAttachmentUsage(),
                                  this->framebufferView()->imageView(), VK_IMAGE_LAYOUT_GENERAL,
                                  fCachedBlendingInputDescSet);
}
gr_rp<const GrVkDescriptorSet> GrVkImage::inputDescSetForMSAALoad(GrVkGpu* gpu) {
    return get_or_create_input_ds(gpu, this->supportsInputAttachmentUsage(),
                                  this->framebufferView()->imageView(),
                                  VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
                                  fCachedMSAALoadInputDescSet);
}
GrVkGpu* GrVkImage::getVkGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrVkGpu*>(this->getGpu());
}
#if defined(GPU_TEST_UTILS)
void GrVkImage::setCurrentQueueFamilyToGraphicsQueue(GrVkGpu* gpu) {
    skgpu::MutableTextureStates::SetVkQueueFamilyIndex(fMutableState.get(), gpu->queueIndex());
}
#endif

// ============================================================================
// 4. GrVkTexture
// ============================================================================

struct GrVkTexture::DescriptorCacheEntry {
    DescriptorCacheEntry(gr_rp<const GrVkDescriptorSet> ds, GrVkGpu* gpu)
            : fDescriptorSet(std::move(ds)), fGpu(gpu) {}
    gr_rp<const GrVkDescriptorSet> fDescriptorSet;
    GrVkGpu* fGpu;
};

GrVkTexture::GrVkTexture(GrVkGpu* gpu, skgpu::Budgeted budgeted, SkISize dims,
                         sk_sp<GrVkImage> tex, GrMipmapStatus mipStatus, std::string_view label)
        : GrSurface(gpu, dims, tex->isProtected() ? GrProtected::kYes : GrProtected::kNo, label)
        , GrTexture(gpu, dims, tex->isProtected() ? GrProtected::kYes : GrProtected::kNo,
                    GrTextureType::k2D, mipStatus, label)
        , fTexture(std::move(tex)), fDescSetCache(kMaxCachedDescSets) {
    this->registerWithCache(budgeted);
    if (skgpu::VkFormatIsCompressed(fTexture->imageFormat())) this->setReadOnly();
}

GrVkTexture::GrVkTexture(GrVkGpu* gpu, SkISize dims, sk_sp<GrVkImage> tex,
                         GrMipmapStatus mipStatus, GrWrapCacheable cacheable, GrIOType ioType,
                         bool isExternal, std::string_view label)
        : GrSurface(gpu, dims, tex->isProtected() ? GrProtected::kYes : GrProtected::kNo, label)
        , GrTexture(gpu, dims, tex->isProtected() ? GrProtected::kYes : GrProtected::kNo,
                    isExternal ? GrTextureType::kExternal : GrTextureType::k2D, mipStatus, label)
        , fTexture(std::move(tex)), fDescSetCache(kMaxCachedDescSets) {
    if (ioType == kRead_GrIOType) this->setReadOnly();
    this->registerWithCacheWrapped(cacheable);
}

GrVkTexture::GrVkTexture(GrVkGpu* gpu, SkISize dims, sk_sp<GrVkImage> tex,
                         GrMipmapStatus mipStatus, std::string_view label)
        : GrSurface(gpu, dims, tex->isProtected() ? GrProtected::kYes : GrProtected::kNo, label)
        , GrTexture(gpu, dims, tex->isProtected() ? GrProtected::kYes : GrProtected::kNo,
                    GrTextureType::k2D, mipStatus, label)
        , fTexture(std::move(tex)), fDescSetCache(kMaxCachedDescSets) {}

sk_sp<GrVkTexture> GrVkTexture::MakeNewTexture(GrVkGpu* gpu, skgpu::Budgeted budgeted,
                                               SkISize dims, VkFormat fmt, uint32_t mips,
                                               GrProtected isProt, GrMipmapStatus mipStatus,
                                               std::string_view label) {
    auto tex = GrVkImage::MakeTexture(gpu, dims, fmt, mips, GrRenderable::kNo, 1, budgeted, isProt);
    return tex ? sk_sp<GrVkTexture>(
                         new GrVkTexture(gpu, budgeted, dims, std::move(tex), mipStatus, label))
               : nullptr;
}

sk_sp<GrVkTexture> GrVkTexture::MakeWrappedTexture(GrVkGpu* gpu, SkISize dims,
                                                   GrWrapOwnership own, GrWrapCacheable cacheable,
                                                   GrIOType ioType, const GrVkImageInfo& info,
                                                   sk_sp<skgpu::MutableTextureState> mts) {
    auto tex = GrVkImage::MakeWrapped(gpu, dims, info, std::move(mts),
                                      GrAttachment::UsageFlags::kTexture, own, cacheable,
                                      "VkImage_MakeWrappedTexture");
    if (!tex) return nullptr;
    auto mipStatus = info.fLevelCount > 1 ? GrMipmapStatus::kValid : GrMipmapStatus::kNotAllocated;
    bool isExt = (info.fYcbcrConversionInfo.isValid() &&
                  info.fYcbcrConversionInfo.hasExternalFormat()) ||
                 (info.fImageTiling == VK_IMAGE_TILING_DRM_FORMAT_MODIFIER_EXT);
    return sk_sp<GrVkTexture>(new GrVkTexture(gpu, dims, std::move(tex), mipStatus, cacheable,
                                              ioType, isExt, "Vk_MakeWrappedTexture"));
}

GrVkTexture::~GrVkTexture() { SkASSERT(!fTexture); }
void GrVkTexture::onRelease() { fTexture.reset(); fDescSetCache.reset(); GrTexture::onRelease(); }
void GrVkTexture::onAbandon() { fTexture.reset(); fDescSetCache.reset(); GrTexture::onAbandon(); }
GrBackendTexture GrVkTexture::getBackendTexture() const {
    return GrBackendTextures::MakeVk(fTexture->width(), fTexture->height(),
                                     fTexture->vkImageInfo(), fTexture->getMutableState());
}
GrVkGpu* GrVkTexture::getVkGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrVkGpu*>(this->getGpu());
}
const GrVkImageView* GrVkTexture::textureView() { return fTexture->textureView(); }
const GrVkDescriptorSet* GrVkTexture::cachedSingleDescSet(GrSamplerState state) {
    auto* e = fDescSetCache.find(state);
    return e ? (*e)->fDescriptorSet.get() : nullptr;
}
void GrVkTexture::addDescriptorSetToCache(const GrVkDescriptorSet* ds, GrSamplerState state) {
    SkASSERT(!fDescSetCache.find(state));
    fDescSetCache.insert(state, std::make_unique<DescriptorCacheEntry>(gr_ref_rp(ds), this->getVkGpu()));
}

// ============================================================================
// 5. GrVkRenderTarget & GrVkTextureRenderTarget
// ============================================================================

GrVkRenderTarget::GrVkRenderTarget(GrVkGpu* gpu, SkISize dims, sk_sp<GrVkImage> colorAtt,
                                   sk_sp<GrVkImage> resolveAtt, CreateType createType,
                                   std::string_view label)
        : GrSurface(gpu, dims, colorAtt->isProtected() ? GrProtected::kYes : GrProtected::kNo, label)
        , GrRenderTarget(gpu, dims, colorAtt->numSamples(),
                         colorAtt->isProtected() ? GrProtected::kYes : GrProtected::kNo, label)
        , fColorAttachment(std::move(colorAtt)), fResolveAttachment(std::move(resolveAtt))
        , fCachedFramebuffers() {
    SkASSERT(fColorAttachment);
    if (fColorAttachment->numSamples() == 1 && fColorAttachment->supportsInputAttachmentUsage()) {
        SkASSERT(!fResolveAttachment);
        fResolveAttachment = fColorAttachment;
    }
    this->setFlags();
    if (createType == CreateType::kDirectlyWrapped) this->registerWithCacheWrapped(GrWrapCacheable::kNo);
}

GrVkRenderTarget::GrVkRenderTarget(GrVkGpu* gpu, SkISize dims, sk_sp<GrVkFramebuffer> extFB,
                                   std::string_view label)
        : GrSurface(gpu, dims,
                    extFB->colorAttachment()->isProtected() ? GrProtected::kYes : GrProtected::kNo,
                    label)
        , GrRenderTarget(gpu, dims, 1,
                         extFB->colorAttachment()->isProtected() ? GrProtected::kYes
                                                                 : GrProtected::kNo,
                         label)
        , fCachedFramebuffers(), fExternalFramebuffer(extFB) {
    SkASSERT(fExternalFramebuffer);
    this->setFlags();
    this->registerWithCacheWrapped(GrWrapCacheable::kNo);
}

void GrVkRenderTarget::setFlags() {
    if (this->wrapsSecondaryCommandBuffer()) return;
    if (auto* a = this->nonMSAAAttachment(); a && a->supportsInputAttachmentUsage()) {
        this->setVkRTSupportsInputAttachment();
    }
}

sk_sp<GrVkRenderTarget> GrVkRenderTarget::MakeWrappedRenderTarget(
        GrVkGpu* gpu, SkISize dims, int sampleCnt, const GrVkImageInfo& info,
        sk_sp<skgpu::MutableTextureState> mts) {
    if (!skia_rs_ganesh_vk_core_wrapped_rt_sample_count_valid(sampleCnt, (int)info.fSampleCount)) {
        return nullptr;
    }
    auto att = GrVkImage::MakeWrapped(gpu, dims, info, std::move(mts),
                                      GrAttachment::UsageFlags::kColorAttachment,
                                      kBorrow_GrWrapOwnership, GrWrapCacheable::kNo,
                                      "VkImage_WrappedAttachment");
    return att ? sk_sp<GrVkRenderTarget>(new GrVkRenderTarget(
                         gpu, dims, std::move(att), nullptr, CreateType::kDirectlyWrapped,
                         "Vk_MakeWrappedRenderTarget"))
               : nullptr;
}

sk_sp<GrVkRenderTarget> GrVkRenderTarget::MakeSecondaryCBRenderTarget(
        GrVkGpu* gpu, SkISize dims, const GrVkDrawableInfo& vkInfo) {
    const GrVkRenderPass* rp = gpu->resourceProvider().findCompatibleExternalRenderPass(
            vkInfo.fCompatibleRenderPass, vkInfo.fColorAttachmentIndex);
    if (!rp || vkInfo.fSecondaryCommandBuffer == VK_NULL_HANDLE) return nullptr;
    GrVkImageInfo info;
    info.fImageLayout = VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL;
    info.fFormat = vkInfo.fFormat;
    info.fImageUsageFlags = VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT |
                            VK_IMAGE_USAGE_TRANSFER_SRC_BIT;
    auto mts = sk_make_sp<skgpu::MutableTextureState>(skgpu::MutableTextureStates::MakeVulkan(
            VK_IMAGE_LAYOUT_COLOR_ATTACHMENT_OPTIMAL, VK_QUEUE_FAMILY_IGNORED));
    auto colorAtt = GrVkImage::MakeWrapped(gpu, dims, info, std::move(mts),
                                           GrAttachment::UsageFlags::kColorAttachment,
                                           kBorrow_GrWrapOwnership, GrWrapCacheable::kNo,
                                           "VkImage_ColorAttachment", true);
    std::unique_ptr<GrVkSecondaryCommandBuffer> scb(
            GrVkSecondaryCommandBuffer::Create(vkInfo.fSecondaryCommandBuffer, rp));
    if (!scb) return nullptr;
    auto fb = sk_make_sp<GrVkFramebuffer>(
            gpu, std::move(colorAtt), sk_sp<const GrVkRenderPass>(rp), std::move(scb));
    return sk_sp<GrVkRenderTarget>(
            new GrVkRenderTarget(gpu, dims, std::move(fb), "Vk_MakeSecondaryCBRenderTarget"));
}

GrBackendFormat GrVkRenderTarget::backendFormat() const {
    return (this->wrapsSecondaryCommandBuffer() ? fExternalFramebuffer->colorAttachment()
                                                : fColorAttachment.get())
            ->backendFormat();
}
GrVkImage* GrVkRenderTarget::nonMSAAAttachment() const {
    return fColorAttachment->numSamples() == 1 ? fColorAttachment.get() : fResolveAttachment.get();
}
GrVkImage* GrVkRenderTarget::dynamicMSAAAttachment() {
    if (fDynamicMSAAAttachment) return fDynamicMSAAAttachment.get();
    const GrVkImage* nonMSAA = this->colorAttachment();
    GrVkGpu* gpu = this->getVkGpu();
    auto msaa = gpu->getContext()->priv().resourceProvider()->getDiscardableMSAAAttachment(
            nonMSAA->dimensions(), nonMSAA->backendFormat(),
            gpu->caps()->internalMultisampleCount(nonMSAA->backendFormat()),
            GrProtected(nonMSAA->isProtected()),
            gpu->vkCaps().supportsMemorylessAttachments() ? GrMemoryless::kYes : GrMemoryless::kNo);
    if (!msaa) return nullptr;
    fDynamicMSAAAttachment = sk_sp<GrVkImage>(static_cast<GrVkImage*>(msaa.release()));
    return fDynamicMSAAAttachment.get();
}
GrVkImage* GrVkRenderTarget::msaaAttachment() {
    return this->colorAttachment()->numSamples() == 1 ? this->dynamicMSAAAttachment()
                                                      : this->colorAttachment();
}
bool GrVkRenderTarget::canAttemptStencilAttachment(bool useMSAA) const {
    bool colorInput = !this->wrapsSecondaryCommandBuffer() && fColorAttachment &&
                      fColorAttachment->supportsInputAttachmentUsage();
    return skia_rs_ganesh_vk_core_can_attempt_stencil_attachment(
            useMSAA, this->numSamples(), this->getVkGpu()->vkCaps().supportsDiscardableMSAAForDMSAA(),
            colorInput, this->wrapsSecondaryCommandBuffer());
}
bool GrVkRenderTarget::completeStencilAttachment(GrAttachment*, bool) { return true; }
sk_sp<GrVkFramebuffer> GrVkRenderTarget::externalFramebuffer() const { return fExternalFramebuffer; }

GrVkResourceProvider::CompatibleRPHandle GrVkRenderTarget::compatibleRenderPassHandle(
        bool withResolve, bool withStencil, SelfDependencyFlags selfDep, LoadFromResolve loadRes) {
    const auto* fb = this->getFramebuffer(withResolve, withStencil, selfDep, loadRes);
    return fb ? fb->compatibleRenderPassHandle() : GrVkResourceProvider::CompatibleRPHandle{};
}
const GrVkRenderPass* GrVkRenderTarget::getSimpleRenderPass(
        bool withResolve, bool withStencil, SelfDependencyFlags selfDep, LoadFromResolve loadRes) {
    if (this->wrapsSecondaryCommandBuffer()) return fExternalFramebuffer->externalRenderPass();
    const auto* fb = this->getFramebuffer(withResolve, withStencil, selfDep, loadRes);
    return fb ? fb->compatibleRenderPass() : nullptr;
}
std::pair<const GrVkRenderPass*, GrVkResourceProvider::CompatibleRPHandle>
GrVkRenderTarget::createSimpleRenderPass(bool withResolve, bool withStencil,
                                         SelfDependencyFlags selfDep, LoadFromResolve loadRes) {
    GrVkResourceProvider::CompatibleRPHandle handle;
    const auto* rp = this->getVkGpu()->resourceProvider().findCompatibleRenderPass(
            this, &handle, withResolve, withStencil, selfDep, loadRes);
    return {rp, handle};
}
const GrVkFramebuffer* GrVkRenderTarget::getFramebuffer(
        bool withResolve, bool withStencil, SelfDependencyFlags selfDep, LoadFromResolve loadRes) {
    int idx = skia_rs_ganesh_vk_core_renderpass_features_to_index(
            withResolve, withStencil, static_cast<uint32_t>(selfDep),
            static_cast<uint32_t>(loadRes));
    if (!fCachedFramebuffers[idx]) {
        this->createFramebuffer(withResolve, withStencil, selfDep, loadRes);
    }
    return fCachedFramebuffers[idx].get();
}
void GrVkRenderTarget::createFramebuffer(bool withResolve, bool withStencil,
                                         SelfDependencyFlags selfDep, LoadFromResolve loadRes) {
    auto [rp, handle] = this->createSimpleRenderPass(withResolve, withStencil, selfDep, loadRes);
    if (!rp) return;
    int idx = skia_rs_ganesh_vk_core_renderpass_features_to_index(
            withResolve, withStencil, static_cast<uint32_t>(selfDep),
            static_cast<uint32_t>(loadRes));
    GrVkImage* resolve = withResolve ? this->resolveAttachment() : nullptr;
    GrVkImage* color = withResolve ? this->msaaAttachment() : this->colorAttachment();
    GrVkImage* stencil = withStencil ? static_cast<GrVkImage*>(this->getStencilAttachment(
                                               this->numSamples() > 1 || withResolve))
                                     : nullptr;
    fCachedFramebuffers[idx] = GrVkFramebuffer::Make(
            this->getVkGpu(), this->dimensions(), sk_sp<const GrVkRenderPass>(rp),
            color, resolve, stencil, handle);
}

bool GrVkRenderTarget::getAttachmentsDescriptor(GrVkRenderPass::AttachmentsDescriptor* desc,
                                                GrVkRenderPass::AttachmentFlags* flags,
                                                bool withResolve, bool withStencil) {
    const GrVkImage* color = withResolve ? this->msaaAttachment() : this->colorAttachment();
    if (!color) return false;
    uint32_t sFmt = VK_FORMAT_UNDEFINED;
    int32_t sSamp = 0;
    if (withStencil) {
        auto* s = static_cast<const GrVkImage*>(
                this->getStencilAttachment(this->numSamples() > 1 || withResolve));
        SkASSERT(s);
        sFmt = static_cast<uint32_t>(s->imageFormat());
        sSamp = s->numSamples();
    }
    auto built = skia_rs_ganesh_vk_core_build_attachments_descriptor(
            static_cast<uint32_t>(color->imageFormat()), color->numSamples(),
            withResolve, withStencil, sFmt, sSamp);
    copy_ffi_attachments_desc(built.desc, desc);
    *flags = static_cast<GrVkRenderPass::AttachmentFlags>(built.flags);
    return true;
}

void GrVkRenderTarget::ReconstructAttachmentsDescriptor(
        const GrVkCaps& caps, const GrProgramInfo& pi,
        GrVkRenderPass::AttachmentsDescriptor* desc, GrVkRenderPass::AttachmentFlags* flags) {
    VkFormat fmt;
    SkAssertResult(GrBackendFormats::AsVkFormat(pi.backendFormat(), &fmt));
    bool withResolve = caps.programInfoWillUseDiscardableMSAA(pi);
    bool withStencil = pi.needsStencil();
    auto built = skia_rs_ganesh_vk_core_build_attachments_descriptor(
            static_cast<uint32_t>(fmt), pi.numSamples(), withResolve, withStencil,
            withStencil ? static_cast<uint32_t>(caps.preferredStencilFormat()) : 0u,
            pi.numSamples());
    copy_ffi_attachments_desc(built.desc, desc);
    *flags = static_cast<GrVkRenderPass::AttachmentFlags>(built.flags);
}

GrVkRenderTarget::~GrVkRenderTarget() { SkASSERT(!fColorAttachment && !fResolveAttachment); }
void GrVkRenderTarget::releaseInternalObjects() {
    fColorAttachment.reset();
    fResolveAttachment.reset();
    fDynamicMSAAAttachment.reset();
    for (auto& fb : fCachedFramebuffers) fb.reset();
    fCachedInputDescriptorSet.reset();
    fExternalFramebuffer.reset();
}
void GrVkRenderTarget::onRelease() { this->releaseInternalObjects(); GrRenderTarget::onRelease(); }
void GrVkRenderTarget::onAbandon() { this->releaseInternalObjects(); GrRenderTarget::onAbandon(); }
GrBackendRenderTarget GrVkRenderTarget::getBackendRenderTarget() const {
    const GrVkImage* a = this->externalAttachment();
    return GrBackendRenderTargets::MakeVk(a->width(), a->height(), a->vkImageInfo(),
                                          a->getMutableState());
}
GrVkGpu* GrVkRenderTarget::getVkGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrVkGpu*>(this->getGpu());
}

GrVkTextureRenderTarget::GrVkTextureRenderTarget(GrVkGpu* gpu, skgpu::Budgeted budgeted,
                                                 SkISize dims, sk_sp<GrVkImage> tex,
                                                 sk_sp<GrVkImage> color, sk_sp<GrVkImage> resolve,
                                                 GrMipmapStatus mipStatus, std::string_view label)
        : GrSurface(gpu, dims, tex->isProtected() ? GrProtected::kYes : GrProtected::kNo, label)
        , GrVkTexture(gpu, dims, std::move(tex), mipStatus, label)
        , GrVkRenderTarget(gpu, dims, std::move(color), std::move(resolve),
                           CreateType::kFromTextureRT, label) {
    this->registerWithCache(budgeted);
}

GrVkTextureRenderTarget::GrVkTextureRenderTarget(GrVkGpu* gpu, SkISize dims, sk_sp<GrVkImage> tex,
                                                 sk_sp<GrVkImage> color, sk_sp<GrVkImage> resolve,
                                                 GrMipmapStatus mipStatus, GrWrapCacheable cache,
                                                 std::string_view label)
        : GrSurface(gpu, dims, tex->isProtected() ? GrProtected::kYes : GrProtected::kNo, label)
        , GrVkTexture(gpu, dims, std::move(tex), mipStatus, label)
        , GrVkRenderTarget(gpu, dims, std::move(color), std::move(resolve),
                           CreateType::kFromTextureRT, label) {
    this->registerWithCacheWrapped(cache);
}

static bool create_rt_attachments(GrVkGpu* gpu, SkISize dims, VkFormat fmt, int samples,
                                  GrProtected isProt, sk_sp<GrVkImage> tex,
                                  sk_sp<GrVkImage>* color, sk_sp<GrVkImage>* resolve) {
    if (samples > 1) {
        auto msaa = gpu->getContext()->priv().resourceProvider()->makeMSAAAttachment(
                dims, GrBackendFormats::MakeVk(fmt), samples, isProt, GrMemoryless::kNo);
        if (!msaa) return false;
        *color = sk_sp<GrVkImage>(static_cast<GrVkImage*>(msaa.release()));
        *resolve = std::move(tex);
    } else {
        *color = std::move(tex);
    }
    return true;
}

sk_sp<GrVkTextureRenderTarget> GrVkTextureRenderTarget::MakeNewTextureRenderTarget(
        GrVkGpu* gpu, skgpu::Budgeted budgeted, SkISize dims, VkFormat fmt, uint32_t mips,
        int samples, GrMipmapStatus mipStatus, GrProtected isProt, std::string_view label) {
    auto tex = GrVkImage::MakeTexture(gpu, dims, fmt, mips, GrRenderable::kYes, 1, budgeted, isProt);
    if (!tex) return nullptr;
    sk_sp<GrVkImage> color, resolve;
    if (!create_rt_attachments(gpu, dims, fmt, samples, isProt, tex, &color, &resolve)) {
        return nullptr;
    }
    return sk_sp<GrVkTextureRenderTarget>(new GrVkTextureRenderTarget(
            gpu, budgeted, dims, std::move(tex), std::move(color), std::move(resolve), mipStatus,
            label));
}

sk_sp<GrVkTextureRenderTarget> GrVkTextureRenderTarget::MakeWrappedTextureRenderTarget(
        GrVkGpu* gpu, SkISize dims, int samples, GrWrapOwnership own, GrWrapCacheable cacheable,
        const GrVkImageInfo& info, sk_sp<skgpu::MutableTextureState> mts) {
    auto usages = static_cast<GrAttachment::UsageFlags>(
            skia_rs_ganesh_vk_core_wrapped_texture_rt_usage_flags(
                    static_cast<uint32_t>(info.fImageUsageFlags)));
    auto tex = GrVkImage::MakeWrapped(gpu, dims, info, std::move(mts), usages, own, cacheable,
                                      "VkImage_MakeWrappedTextureRenderTarget");
    if (!tex) return nullptr;
    sk_sp<GrVkImage> color, resolve;
    if (!create_rt_attachments(gpu, dims, info.fFormat, samples, info.fProtected, tex, &color,
                               &resolve)) {
        return nullptr;
    }
    auto mipStatus = info.fLevelCount > 1 ? GrMipmapStatus::kDirty : GrMipmapStatus::kNotAllocated;
    return sk_sp<GrVkTextureRenderTarget>(new GrVkTextureRenderTarget(
            gpu, dims, std::move(tex), std::move(color), std::move(resolve), mipStatus, cacheable,
            "Vk_MakeWrappedTextureRenderTarget"));
}

size_t GrVkTextureRenderTarget::onGpuMemorySize() const {
    return GrSurface::ComputeSize(this->backendFormat(), this->dimensions(), 1, this->mipmapped());
}
