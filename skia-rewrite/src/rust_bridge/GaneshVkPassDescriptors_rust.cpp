/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-ganesh-vk-core` (Framebuffer, RenderPass, Sampler,
// SamplerYcbcrConversion, Semaphore, DescriptorPool/Set/SetManager) with direct
// `VulkanInterface::fFunctions` execution in Rust.

#include "include/core/SkSamplingOptions.h"
#include "include/core/SkSize.h"
#include "include/core/SkTypes.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSemaphore.h"
#include "include/gpu/ganesh/vk/GrVkBackendSemaphore.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkCommandBuffer.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorPool.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorSet.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorSetManager.h"
#include "src/gpu/ganesh/vk/GrVkFramebuffer.h"
#include "src/gpu/ganesh/vk/GrVkGpu.h"
#include "src/gpu/ganesh/vk/GrVkImage.h"
#include "src/gpu/ganesh/vk/GrVkImageView.h"
#include "src/gpu/ganesh/vk/GrVkRenderPass.h"
#include "src/gpu/ganesh/vk/GrVkRenderTarget.h"
#include "src/gpu/ganesh/vk/GrVkResourceProvider.h"
#include "src/gpu/ganesh/vk/GrVkSampler.h"
#include "src/gpu/ganesh/vk/GrVkSamplerYcbcrConversion.h"
#include "src/gpu/ganesh/vk/GrVkSemaphore.h"
#include "src/gpu/ganesh/vk/GrVkUniformHandler.h"
#include "src/gpu/ganesh/vk/GrVkUtil.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_core.h"

#include <cstdint>
#include <memory>
#include <optional>
#include <type_traits>
#include <utility>

#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
#include <sanitizer/lsan_interface.h>
#endif

#ifdef VK_USE_PLATFORM_WIN32_KHR
#undef CreateSemaphore
#endif

using namespace skia_private;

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

#ifndef SKIA_RS_U_SkiaRsVkDeviceCtx_anonymous_make_vk_ctx_GrVkGpu_e0051e
#define SKIA_RS_U_SkiaRsVkDeviceCtx_anonymous_make_vk_ctx_GrVkGpu_e0051e
inline SkiaRsVkDeviceCtx make_vk_ctx(GrVkGpu* gpu) {
    return {&gpu->vkInterface()->fFunctions, gpu->device(), gpu, &vk_check_result_cb};
}
#endif
inline SkiaRsVkDeviceCtx make_vk_ctx_const(const GrVkGpu* gpu) {
    return {&gpu->vkInterface()->fFunctions, gpu->device(), nullptr, nullptr};
}

inline SkiaRsVkLoadStoreOps to_ffi_ops(const GrVkRenderPass::LoadStoreOps& ops) {
    return {static_cast<uint32_t>(ops.fLoadOp), static_cast<uint32_t>(ops.fStoreOp)};
}
inline AttachmentDesc to_ffi_att(const GrVkRenderPass::AttachmentsDescriptor::AttachmentDesc& d) {
    return {static_cast<uint32_t>(d.fFormat), d.fSamples, to_ffi_ops(d.fLoadStoreOps)};
}
inline SkiaRsVkAttachmentsDescriptor to_ffi_desc(const GrVkRenderPass::AttachmentsDescriptor& d) {
    return {to_ffi_att(d.fColor), to_ffi_att(d.fResolve), to_ffi_att(d.fStencil), d.fAttachmentCount};
}
inline void from_ffi_desc(const SkiaRsVkAttachmentsDescriptor& src,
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
// 1. GrVkFramebuffer
// ============================================================================

sk_sp<const GrVkFramebuffer> GrVkFramebuffer::Make(
        GrVkGpu* gpu, SkISize dimensions, sk_sp<const GrVkRenderPass> compatibleRP,
        GrVkImage* colorAtt, GrVkImage* resolveAtt, GrVkImage* stencilAtt,
        GrVkResourceProvider::CompatibleRPHandle compatibleRPHandle) {
    SkASSERT(compatibleRP && colorAtt);
    SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
    uint64_t fb = 0;
    if (!skia_rs_ganesh_vk_core_create_framebuffer(
                &ctx, vk_to_u64(compatibleRP->vkRenderPass()),
                vk_to_u64(colorAtt->framebufferView()->imageView()),
                resolveAtt ? vk_to_u64(resolveAtt->framebufferView()->imageView()) : 0,
                stencilAtt ? vk_to_u64(stencilAtt->framebufferView()->imageView()) : 0,
                dimensions.width(), dimensions.height(), &fb)) {
        return nullptr;
    }
    return sk_sp<const GrVkFramebuffer>(new GrVkFramebuffer(
            gpu, u64_to_vk<VkFramebuffer>(fb), sk_ref_sp(colorAtt), sk_ref_sp(resolveAtt),
            sk_ref_sp(stencilAtt), std::move(compatibleRP), compatibleRPHandle));
}

GrVkFramebuffer::GrVkFramebuffer(const GrVkGpu* gpu, VkFramebuffer fb,
                                 sk_sp<GrVkImage> colorAtt, sk_sp<GrVkImage> resolveAtt,
                                 sk_sp<GrVkImage> stencilAtt, sk_sp<const GrVkRenderPass> rp,
                                 GrVkResourceProvider::CompatibleRPHandle rpHandle)
        : GrVkManagedResource(gpu), fFramebuffer(fb), fColorAttachment(std::move(colorAtt))
        , fResolveAttachment(std::move(resolveAtt)), fStencilAttachment(std::move(stencilAtt))
        , fCompatibleRenderPass(std::move(rp)), fCompatibleRenderPassHandle(rpHandle) {
    SkASSERT(fCompatibleRenderPassHandle.isValid());
}

GrVkFramebuffer::GrVkFramebuffer(const GrVkGpu* gpu, sk_sp<GrVkImage> colorAtt,
                                 sk_sp<const GrVkRenderPass> rp,
                                 std::unique_ptr<GrVkSecondaryCommandBuffer> externalCB)
        : GrVkManagedResource(gpu), fColorAttachment(std::move(colorAtt))
        , fExternalRenderPass(std::move(rp)), fExternalCommandBuffer(std::move(externalCB)) {}

GrVkFramebuffer::~GrVkFramebuffer() = default;

void GrVkFramebuffer::freeGPUData() const {
    SkASSERT(this->isExternal() || fFramebuffer != VK_NULL_HANDLE);
    if (!this->isExternal()) {
        SkiaRsVkDeviceCtx ctx = make_vk_ctx_const(fGpu);
        skia_rs_ganesh_vk_core_destroy_handle(
                &ctx, SkiaRsVkDestroyKind_Framebuffer, vk_to_u64(fFramebuffer));
    }
    const_cast<GrVkFramebuffer*>(this)->releaseResources();
}

void GrVkFramebuffer::releaseResources() {
    if (fExternalCommandBuffer) {
        fExternalCommandBuffer->releaseResources();
        fExternalCommandBuffer.reset();
    }
}

void GrVkFramebuffer::returnExternalGrSecondaryCommandBuffer(
        std::unique_ptr<GrVkSecondaryCommandBuffer> cmdBuffer) {
    SkASSERT(!fExternalCommandBuffer);
    fExternalCommandBuffer = std::move(cmdBuffer);
}

std::unique_ptr<GrVkSecondaryCommandBuffer> GrVkFramebuffer::externalCommandBuffer() {
    SkASSERT(fExternalCommandBuffer);
    return std::move(fExternalCommandBuffer);
}

// ============================================================================
// 2. GrVkRenderPass
// ============================================================================

GrVkRenderPass* GrVkRenderPass::CreateSimple(GrVkGpu* gpu, AttachmentsDescriptor* desc,
                                             AttachmentFlags flags, SelfDependencyFlags selfDep,
                                             LoadFromResolve loadFromResolve) {
    static const LoadStoreOps kBasic(VK_ATTACHMENT_LOAD_OP_LOAD, VK_ATTACHMENT_STORE_OP_STORE);
    SkiaRsVkLoadStoreOps co =
            skia_rs_ganesh_vk_core_simple_rp_color_ops(static_cast<uint32_t>(loadFromResolve));
    return Create(gpu, flags, desc,
                  LoadStoreOps(static_cast<VkAttachmentLoadOp>(co.load_op),
                               static_cast<VkAttachmentStoreOp>(co.store_op)),
                  kBasic, kBasic, selfDep, loadFromResolve);
}

GrVkRenderPass* GrVkRenderPass::Create(GrVkGpu* gpu, const GrVkRenderPass& compatRP,
                                       const LoadStoreOps& colorOp, const LoadStoreOps& resolveOp,
                                       const LoadStoreOps& stencilOp) {
    AttachmentsDescriptor desc = compatRP.fAttachmentsDescriptor;
    return Create(gpu, compatRP.fAttachmentFlags, &desc, colorOp, resolveOp, stencilOp,
                  compatRP.fSelfDepFlags, compatRP.fLoadFromResolve);
}

GrVkRenderPass* GrVkRenderPass::Create(GrVkGpu* gpu, AttachmentFlags attachmentFlags,
                                       AttachmentsDescriptor* attachmentsDescriptor,
                                       const LoadStoreOps& colorOp, const LoadStoreOps& resolveOp,
                                       const LoadStoreOps& stencilOp,
                                       SelfDependencyFlags selfDepFlags,
                                       LoadFromResolve loadFromResolve) {
    SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
    SkiaRsVkAttachmentsDescriptor ffiDesc = to_ffi_desc(*attachmentsDescriptor);
    uint64_t rp = 0;
    uint32_t granW = 0, granH = 0, clearCount = 0;
    if (!skia_rs_ganesh_vk_core_create_render_pass(
                &ctx, static_cast<uint32_t>(attachmentFlags), &ffiDesc, to_ffi_ops(colorOp),
                to_ffi_ops(resolveOp), to_ffi_ops(stencilOp), static_cast<uint32_t>(selfDepFlags),
                static_cast<uint32_t>(loadFromResolve), &rp, &granW, &granH, &clearCount)) {
        return nullptr;
    }
    from_ffi_desc(ffiDesc, attachmentsDescriptor);
    return new GrVkRenderPass(gpu, u64_to_vk<VkRenderPass>(rp), attachmentFlags,
                              *attachmentsDescriptor, selfDepFlags, loadFromResolve,
                              VkExtent2D{granW, granH}, clearCount);
}

GrVkRenderPass::GrVkRenderPass(const GrVkGpu* gpu, VkRenderPass rp, AttachmentFlags flags,
                               const AttachmentsDescriptor& desc, SelfDependencyFlags selfDep,
                               LoadFromResolve loadRes, const VkExtent2D& gran, uint32_t clears)
        : INHERITED(gpu), fRenderPass(rp), fAttachmentFlags(flags), fAttachmentsDescriptor(desc)
        , fSelfDepFlags(selfDep), fLoadFromResolve(loadRes), fGranularity(gran)
        , fClearValueCount(clears) {}

void GrVkRenderPass::freeGPUData() const {
    if (!(fAttachmentFlags & kExternal_AttachmentFlag)) {
        SkiaRsVkDeviceCtx ctx = make_vk_ctx_const(fGpu);
        skia_rs_ganesh_vk_core_destroy_handle(
                &ctx, SkiaRsVkDestroyKind_RenderPass, vk_to_u64(fRenderPass));
    }
}

bool GrVkRenderPass::colorAttachmentIndex(uint32_t* index) const {
    return skia_rs_ganesh_vk_core_rp_color_attachment_index(
            static_cast<uint32_t>(fAttachmentFlags), fColorAttachmentIndex, index);
}
bool GrVkRenderPass::stencilAttachmentIndex(uint32_t* index) const {
    return skia_rs_ganesh_vk_core_rp_stencil_attachment_index(
            static_cast<uint32_t>(fAttachmentFlags), index);
}

bool GrVkRenderPass::isCompatible(const AttachmentsDescriptor& desc, const AttachmentFlags& flags,
                                  SelfDependencyFlags selfDep, LoadFromResolve loadRes) const {
    SkASSERT(!(fAttachmentFlags & kExternal_AttachmentFlag));
    auto lhs = to_ffi_desc(fAttachmentsDescriptor), rhs = to_ffi_desc(desc);
    return skia_rs_ganesh_vk_core_rp_is_compatible(
            &lhs, static_cast<uint32_t>(fAttachmentFlags), static_cast<uint32_t>(fSelfDepFlags),
            static_cast<uint32_t>(fLoadFromResolve), &rhs, static_cast<uint32_t>(flags),
            static_cast<uint32_t>(selfDep), static_cast<uint32_t>(loadRes));
}
bool GrVkRenderPass::isCompatible(GrVkRenderTarget* target, SelfDependencyFlags selfDep,
                                  LoadFromResolve loadRes) const {
    SkASSERT(!(fAttachmentFlags & kExternal_AttachmentFlag));
    AttachmentsDescriptor desc;
    AttachmentFlags flags;
    return target->getAttachmentsDescriptor(
                   &desc, &flags, this->hasResolveAttachment(), this->hasStencilAttachment()) &&
           this->isCompatible(desc, flags, selfDep, loadRes);
}
bool GrVkRenderPass::isCompatible(const GrVkRenderPass& rp) const {
    return this->isCompatible(
            rp.fAttachmentsDescriptor, rp.fAttachmentFlags, rp.fSelfDepFlags, rp.fLoadFromResolve);
}
bool GrVkRenderPass::isCompatibleExternalRP(VkRenderPass rp) const {
    SkASSERT(fAttachmentFlags & kExternal_AttachmentFlag);
    return fRenderPass == rp;
}
bool GrVkRenderPass::equalLoadStoreOps(const LoadStoreOps& c, const LoadStoreOps& r,
                                       const LoadStoreOps& s) const {
    SkASSERT(!(fAttachmentFlags & kExternal_AttachmentFlag));
    auto desc = to_ffi_desc(fAttachmentsDescriptor);
    return skia_rs_ganesh_vk_core_rp_equal_load_store_ops(
            static_cast<uint32_t>(fAttachmentFlags), &desc, to_ffi_ops(c), to_ffi_ops(r),
            to_ffi_ops(s));
}
void GrVkRenderPass::genKey(skgpu::KeyBuilder* b) const {
    GenKey(b, fAttachmentFlags, fAttachmentsDescriptor, fSelfDepFlags, fLoadFromResolve,
           vk_to_u64(fRenderPass));
}
void GrVkRenderPass::GenKey(skgpu::KeyBuilder* b, AttachmentFlags flags,
                            const AttachmentsDescriptor& desc, SelfDependencyFlags selfDep,
                            LoadFromResolve loadRes, uint64_t externalRP) {
    auto ffiDesc = to_ffi_desc(desc);
    auto key = skia_rs_ganesh_vk_core_rp_gen_key(
            static_cast<uint32_t>(flags), &ffiDesc, static_cast<uint32_t>(selfDep),
            static_cast<uint32_t>(loadRes), externalRP);
    for (uint32_t i = 0; i < key.len; ++i) b->add32(key.words[i]);
}

// ============================================================================
// 3. GrVkSamplerYcbcrConversion & GrVkSampler
// ============================================================================

GrVkSamplerYcbcrConversion* GrVkSamplerYcbcrConversion::Create(
        GrVkGpu* gpu, const skgpu::VulkanYcbcrConversionInfo& info) {
    if (!gpu->vkCaps().supportsYcbcrConversion()) return nullptr;
    VkSamplerYcbcrConversionCreateInfo createInfo;
    std::optional<VkFilter> reqFilter;
    info.toVkSamplerYcbcrConversionCreateInfo(&createInfo, &reqFilter);
#ifdef SK_BUILD_FOR_ANDROID
    VkExternalFormatANDROID extFmt;
    if (info.hasExternalFormat()) {
        extFmt = {VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID, nullptr, info.externalFormat()};
        createInfo.pNext = &extFmt;
    }
#else
    SkASSERT(!info.hasExternalFormat());
#endif
    SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
    uint64_t conv = 0;
    if (!skia_rs_ganesh_vk_core_create_ycbcr_conversion(&ctx, &createInfo, &conv)) return nullptr;
    return new GrVkSamplerYcbcrConversion(
            gpu, u64_to_vk<VkSamplerYcbcrConversion>(conv), reqFilter, GenerateKey(info));
}

void GrVkSamplerYcbcrConversion::freeGPUData() const {
    SkASSERT(fYcbcrConversion);
    SkiaRsVkDeviceCtx ctx = make_vk_ctx_const(fGpu);
    skia_rs_ganesh_vk_core_destroy_handle(
            &ctx, SkiaRsVkDestroyKind_SamplerYcbcrConversion, vk_to_u64(fYcbcrConversion));
}

GrVkSamplerYcbcrConversion::Key GrVkSamplerYcbcrConversion::GenerateKey(
        const skgpu::VulkanYcbcrConversionInfo& y) {
    auto k = skia_rs_ganesh_vk_core_generate_ycbcr_conversion_key(
            static_cast<uint32_t>(y.format()), y.externalFormat(), static_cast<uint32_t>(y.model()),
            static_cast<uint32_t>(y.range()), static_cast<uint32_t>(y.xChromaOffset()),
            static_cast<uint32_t>(y.yChromaOffset()), static_cast<uint32_t>(y.chromaFilter()),
            static_cast<uint32_t>(y.forceExplicitReconstruction()),
            y.components().r, y.components().g, y.components().b, y.components().a);
    return Key{static_cast<VkFormat>(k.vk_format), k.external_format, k.conversion_key};
}

GrVkSampler* GrVkSampler::Create(GrVkGpu* gpu, GrSamplerState ss,
                                 const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    sk_sp<GrVkSamplerYcbcrConversion> conv;
    uint64_t convHandle = 0;
    bool hasReqFilter = false;
    uint32_t reqFilter = 0;
    if (ycbcrInfo.isValid()) {
        SkASSERT(gpu->vkCaps().supportsYcbcrConversion());
        conv.reset(gpu->resourceProvider().findOrCreateCompatibleSamplerYcbcrConversion(ycbcrInfo));
        if (!conv) return nullptr;
        convHandle = vk_to_u64(conv->ycbcrConversion());
        if (conv->requiredFilter().has_value()) {
            hasReqFilter = true;
            reqFilter = static_cast<uint32_t>(*conv->requiredFilter());
        }
    }
    SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
    uint64_t sampler = 0;
    if (!skia_rs_ganesh_vk_core_create_sampler(
                &ctx, static_cast<uint32_t>(ss.filter()), static_cast<uint8_t>(ss.mipmapMode()),
                static_cast<uint8_t>(ss.wrapModeX()), static_cast<uint8_t>(ss.wrapModeY()),
                ss.isAniso(), ss.maxAniso(), gpu->vkCaps().maxSamplerAnisotropy(),
                ss.mipmapped() == skgpu::Mipmapped::kYes, convHandle, hasReqFilter, reqFilter,
                &sampler)) {
        return nullptr;
    }
    return new GrVkSampler(gpu, u64_to_vk<VkSampler>(sampler), std::move(conv),
                           GenerateKey(ss, ycbcrInfo));
}

void GrVkSampler::freeGPUData() const {
    SkASSERT(fSampler);
    SkiaRsVkDeviceCtx ctx = make_vk_ctx_const(fGpu);
    skia_rs_ganesh_vk_core_destroy_handle(&ctx, SkiaRsVkDestroyKind_Sampler, vk_to_u64(fSampler));
    fYcbcrConversion.reset();
}

GrVkSampler::Key GrVkSampler::GenerateKey(GrSamplerState ss,
                                          const skgpu::VulkanYcbcrConversionInfo& y) {
    return {ss.asKey(/*anisoIsOrthogonal=*/true), GrVkSamplerYcbcrConversion::GenerateKey(y)};
}
uint32_t GrVkSampler::GenID() { return skia_rs_ganesh_vk_core_next_sampler_unique_id(); }

// ============================================================================
// 4. GrVkSemaphore & GrVkDescriptorPool / Set / SetManager
// ============================================================================

std::unique_ptr<GrVkSemaphore> GrVkSemaphore::Make(GrVkGpu* gpu, bool isOwned) {
    SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
    uint64_t sem = 0;
    if (!skia_rs_ganesh_vk_core_create_semaphore(&ctx, &sem)) return nullptr;
    return std::unique_ptr<GrVkSemaphore>(
            new GrVkSemaphore(gpu, u64_to_vk<VkSemaphore>(sem), false, false, isOwned));
}

std::unique_ptr<GrVkSemaphore> GrVkSemaphore::MakeWrapped(GrVkGpu* gpu, VkSemaphore sem,
                                                          GrSemaphoreWrapType wrapType,
                                                          GrWrapOwnership ownership) {
    if (VK_NULL_HANDLE == sem) {
        SkDEBUGFAIL("Trying to wrap an invalid VkSemaphore");
        return nullptr;
    }
    auto p = skia_rs_ganesh_vk_core_plan_semaphore_wrap(
            static_cast<uint32_t>(wrapType), static_cast<uint32_t>(ownership));
    return std::unique_ptr<GrVkSemaphore>(
            new GrVkSemaphore(gpu, sem, p.prohibit_signal, p.prohibit_wait, p.is_owned));
}

GrVkSemaphore::GrVkSemaphore(GrVkGpu* gpu, VkSemaphore sem, bool prohibitSignal,
                             bool prohibitWait, bool isOwned)
        : fResource(new Resource(gpu, sem, prohibitSignal, prohibitWait, isOwned)) {}

void GrVkSemaphore::Resource::freeGPUData() const {
    if (fIsOwned) {
        SkiaRsVkDeviceCtx ctx = make_vk_ctx_const(fGpu);
        skia_rs_ganesh_vk_core_destroy_handle(
                &ctx, SkiaRsVkDestroyKind_Semaphore, vk_to_u64(fSemaphore));
    }
}

GrBackendSemaphore GrVkSemaphore::backendSemaphore() const {
    return GrBackendSemaphores::MakeVk(fResource->semaphore());
}

GrVkDescriptorPool* GrVkDescriptorPool::Create(GrVkGpu* gpu, VkDescriptorType type, uint32_t count) {
    SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
    uint64_t pool = 0;
    if (!skia_rs_ganesh_vk_core_create_descriptor_pool(
                &ctx, static_cast<uint32_t>(type), count, &pool)) {
        return nullptr;
    }
    return new GrVkDescriptorPool(gpu, u64_to_vk<VkDescriptorPool>(pool), type, count);
}

GrVkDescriptorPool::GrVkDescriptorPool(const GrVkGpu* gpu, VkDescriptorPool pool,
                                       VkDescriptorType type, uint32_t count)
        : INHERITED(gpu), fType(type), fCount(count), fDescPool(pool) {}

bool GrVkDescriptorPool::isCompatible(VkDescriptorType type, uint32_t count) const {
    return skia_rs_ganesh_vk_core_descriptor_pool_is_compatible(
            static_cast<uint32_t>(fType), fCount, static_cast<uint32_t>(type), count);
}

void GrVkDescriptorPool::freeGPUData() const {
    if (fDescPool != VK_NULL_HANDLE) {
        SkiaRsVkDeviceCtx ctx = make_vk_ctx_const(fGpu);
        skia_rs_ganesh_vk_core_destroy_handle(
                &ctx, SkiaRsVkDestroyKind_DescriptorPool, vk_to_u64(fDescPool));
    }
}

GrVkDescriptorSet::GrVkDescriptorSet(GrVkGpu* gpu, VkDescriptorSet ds,
                                     sk_sp<GrVkDescriptorPool> pool,
                                     GrVkDescriptorSetManager::Handle handle)
        : INHERITED(gpu), fDescSet(ds), fPool(std::move(pool)), fHandle(handle) {}
GrVkDescriptorSet::~GrVkDescriptorSet() = default;
void GrVkDescriptorSet::freeGPUData() const { fPool.reset(); }
void GrVkDescriptorSet::onRecycle() const {
    fGpu->resourceProvider().recycleDescriptorSet(this, fHandle);
}

GrVkDescriptorSetManager* GrVkDescriptorSetManager::CreateUniformManager(GrVkGpu* gpu) {
    STArray<1, uint32_t> vis{kVertex_GrShaderFlag | kFragment_GrShaderFlag};
    return Create(gpu, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, vis, {});
}
GrVkDescriptorSetManager* GrVkDescriptorSetManager::CreateSamplerManager(
        GrVkGpu* gpu, VkDescriptorType type, const GrVkUniformHandler& uh) {
    STArray<4, uint32_t> vis;
    STArray<4, const GrVkSampler*> imm;
    SkASSERT(type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER);
    for (int i = 0; i < uh.numSamplers(); ++i) {
        vis.push_back(uh.samplerVisibility(i));
        imm.push_back(uh.immutableSampler(i));
    }
    return Create(gpu, type, vis, imm);
}
GrVkDescriptorSetManager* GrVkDescriptorSetManager::CreateZeroSamplerManager(GrVkGpu* gpu) {
    return Create(gpu, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, {}, {});
}
GrVkDescriptorSetManager* GrVkDescriptorSetManager::CreateInputManager(GrVkGpu* gpu) {
    STArray<1, uint32_t> vis{kFragment_GrShaderFlag};
    return Create(gpu, VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT, vis, {});
}

GrVkDescriptorSetManager* GrVkDescriptorSetManager::Create(
        GrVkGpu* gpu, VkDescriptorType type, const TArray<uint32_t>& visibilities,
        const TArray<const GrVkSampler*>& immutableSamplers) {
    STArray<4, uint64_t> samplerHandles;
    samplerHandles.reserve_exact(immutableSamplers.size());
    for (int i = 0; i < immutableSamplers.size(); ++i) {
        samplerHandles.push_back(immutableSamplers[i] ? vk_to_u64(immutableSamplers[i]->sampler()) : 0);
    }
    uint64_t layout = 0;
    uint32_t descCountPerSet = 0;
    {
#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
        __lsan::ScopedDisabler lsanDisabler;
#endif
        SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
        if (!skia_rs_ganesh_vk_core_create_descriptor_set_layout(
                    &ctx, static_cast<uint32_t>(type), GrVkUniformHandler::kUniformBinding,
                    visibilities.data(), samplerHandles.data(), visibilities.size(),
                    gpu->vkCaps().ycbcrCombinedImageSamplerDescriptorCount(), &layout,
                    &descCountPerSet)) {
            return nullptr;
        }
    }
    return new GrVkDescriptorSetManager(
            gpu, type, u64_to_vk<VkDescriptorSetLayout>(layout), descCountPerSet, visibilities,
            immutableSamplers);
}

GrVkDescriptorSetManager::GrVkDescriptorSetManager(
        GrVkGpu*, VkDescriptorType type, VkDescriptorSetLayout layout, uint32_t descCountPerSet,
        const TArray<uint32_t>& vis, const TArray<const GrVkSampler*>& imm)
        : fPoolManager(layout, type, descCountPerSet) {
    for (int i = 0; i < vis.size(); ++i) fBindingVisibilities.push_back(vis[i]);
    for (int i = 0; i < imm.size(); ++i) {
        if (imm[i]) imm[i]->ref();
        fImmutableSamplers.push_back(imm[i]);
    }
}
GrVkDescriptorSetManager::~GrVkDescriptorSetManager() = default;

const GrVkDescriptorSet* GrVkDescriptorSetManager::getDescriptorSet(GrVkGpu* gpu,
                                                                    const Handle& handle) {
    if (!fFreeSets.empty()) {
        const GrVkDescriptorSet* ds = fFreeSets.back();
        fFreeSets.pop_back();
        return ds;
    }
    VkDescriptorSet vkDS;
    if (!fPoolManager.getNewDescriptorSet(gpu, &vkDS)) return nullptr;
    return new GrVkDescriptorSet(gpu, vkDS, fPoolManager.fPool, handle);
}
void GrVkDescriptorSetManager::recycleDescriptorSet(const GrVkDescriptorSet* ds) {
    SkASSERT(ds);
    fFreeSets.push_back(ds);
}
void GrVkDescriptorSetManager::release(GrVkGpu* gpu) {
    fPoolManager.freeGPUResources(gpu);
    for (auto* ds : fFreeSets) ds->unref();
    fFreeSets.clear();
    for (auto* s : fImmutableSamplers) {
        if (s) s->unref();
    }
    fImmutableSamplers.clear();
}

bool GrVkDescriptorSetManager::isCompatible(VkDescriptorType type,
                                            const GrVkUniformHandler* uh) const {
    SkASSERT(uh);
    if (type != fPoolManager.fDescType) return false;
    int n = uh->numSamplers();
    STArray<4, uint32_t> reqVis;
    STArray<4, size_t> reqSamp, mgrSamp;
    reqVis.reserve_exact(n);
    reqSamp.reserve_exact(n);
    for (int i = 0; i < n; ++i) {
        reqVis.push_back(uh->samplerVisibility(i));
        reqSamp.push_back(reinterpret_cast<size_t>(uh->immutableSampler(i)));
    }
    mgrSamp.reserve_exact(fImmutableSamplers.size());
    for (int i = 0; i < fImmutableSamplers.size(); ++i) {
        mgrSamp.push_back(reinterpret_cast<size_t>(fImmutableSamplers[i]));
    }
    return skia_rs_ganesh_vk_core_descriptor_manager_is_compatible(
            static_cast<uint32_t>(fPoolManager.fDescType), static_cast<uint32_t>(type),
            fBindingVisibilities.data(), mgrSamp.data(), fBindingVisibilities.size(),
            reqVis.data(), reqSamp.data(), n);
}

bool GrVkDescriptorSetManager::isZeroSampler() const {
    return skia_rs_ganesh_vk_core_descriptor_manager_is_zero_sampler(
            static_cast<uint32_t>(fPoolManager.fDescType), fBindingVisibilities.size());
}

GrVkDescriptorSetManager::DescriptorPoolManager::DescriptorPoolManager(
        VkDescriptorSetLayout layout, VkDescriptorType type, uint32_t descCountPerSet)
        : fDescLayout(layout), fDescType(type), fDescCountPerSet(descCountPerSet)
        , fMaxDescriptors(kStartNumDescriptors), fCurrentDescriptorCount(0) {}

GrVkDescriptorSetManager::DescriptorPoolManager::~DescriptorPoolManager() {
    SkASSERT(!fDescLayout && !fPool);
}

bool GrVkDescriptorSetManager::DescriptorPoolManager::getNewPool(GrVkGpu* gpu) {
    if (fPool) {
        fPool.reset();
        uint32_t sz = fMaxDescriptors + ((fMaxDescriptors + 1) >> 1);
        fMaxDescriptors = (sz < kMaxDescriptors) ? sz : kMaxDescriptors;
    }
    fPool.reset(gpu->resourceProvider().findOrCreateCompatibleDescriptorPool(fDescType, fMaxDescriptors));
    return SkToBool(fPool);
}

bool GrVkDescriptorSetManager::DescriptorPoolManager::getNewDescriptorSet(GrVkGpu* gpu,
                                                                          VkDescriptorSet* ds) {
    auto step = skia_rs_ganesh_vk_core_advance_descriptor_pool_count(
            fMaxDescriptors, fCurrentDescriptorCount, fDescCountPerSet, SkToBool(fPool));
    if (!step.can_allocate) return false;
    if (step.needs_new_pool) {
        fPool.reset();
        fMaxDescriptors = step.next_max_descriptors;
        fPool.reset(gpu->resourceProvider().findOrCreateCompatibleDescriptorPool(
                fDescType, fMaxDescriptors));
        if (!fPool) return false;
    }
    fCurrentDescriptorCount = step.next_current_count;
    SkiaRsVkDeviceCtx ctx = make_vk_ctx(gpu);
    uint64_t rawDS = 0;
    bool shouldLeak = false;
    if (!skia_rs_ganesh_vk_core_allocate_descriptor_set(
                &ctx, vk_to_u64(fPool->descPool()), vk_to_u64(fDescLayout),
                gpu->vkCaps().mustLeakDescriptorPoolOnError(), &rawDS, &shouldLeak)) {
        if (shouldLeak) {
            fPool->markLeaked();
            fPool.reset();
        }
        return false;
    }
    *ds = u64_to_vk<VkDescriptorSet>(rawDS);
    return true;
}

void GrVkDescriptorSetManager::DescriptorPoolManager::freeGPUResources(GrVkGpu* gpu) {
    if (fDescLayout) {
        SkiaRsVkDeviceCtx ctx = make_vk_ctx_const(gpu);
        skia_rs_ganesh_vk_core_destroy_handle(
                &ctx, SkiaRsVkDestroyKind_DescriptorSetLayout, vk_to_u64(fDescLayout));
        fDescLayout = VK_NULL_HANDLE;
    }
    fPool.reset();
}
