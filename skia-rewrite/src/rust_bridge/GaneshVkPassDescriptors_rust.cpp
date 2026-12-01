/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.14 (`skia-rs-ganesh-vk-core`):
//   - src/gpu/ganesh/vk/GrVkFramebuffer.cpp
//   - src/gpu/ganesh/vk/GrVkRenderPass.cpp
//   - src/gpu/ganesh/vk/GrVkSampler.cpp
//   - src/gpu/ganesh/vk/GrVkSamplerYcbcrConversion.cpp
//   - src/gpu/ganesh/vk/GrVkSemaphore.cpp
//   - src/gpu/ganesh/vk/GrVkDescriptorPool.cpp
//   - src/gpu/ganesh/vk/GrVkDescriptorSet.cpp
//   - src/gpu/ganesh/vk/GrVkDescriptorSetManager.cpp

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

#include <algorithm>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <utility>

#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
#include <sanitizer/lsan_interface.h>
#endif

#ifdef VK_USE_PLATFORM_WIN32_KHR
#undef CreateSemaphore
#endif

using namespace skia_private;

namespace {

struct FfiLoadStoreOps {
    uint32_t load_op;
    uint32_t store_op;
};

struct FfiAttachmentDesc {
    uint32_t format;
    int32_t samples;
    FfiLoadStoreOps load_store_ops;
};

struct FfiAttachmentsDescriptor {
    FfiAttachmentDesc color;
    FfiAttachmentDesc resolve;
    FfiAttachmentDesc stencil;
    uint32_t attachment_count;
};

struct FfiPlannedVkAttachmentDescription {
    uint32_t flags;
    uint32_t format;
    uint32_t samples;
    uint32_t load_op;
    uint32_t store_op;
    uint32_t stencil_load_op;
    uint32_t stencil_store_op;
    uint32_t initial_layout;
    uint32_t final_layout;
};

struct FfiPlannedVkAttachmentRef {
    uint32_t attachment;
    uint32_t layout;
};

struct FfiPlannedVkSubpassDependency {
    uint32_t src_subpass;
    uint32_t dst_subpass;
    uint32_t src_stage_mask;
    uint32_t dst_stage_mask;
    uint32_t src_access_mask;
    uint32_t dst_access_mask;
    uint32_t dependency_flags;
};

struct FfiRenderPassCreatePlan {
    FfiPlannedVkAttachmentDescription attachments[3];
    uint32_t attachment_count;
    FfiPlannedVkAttachmentRef color_ref;
    FfiPlannedVkAttachmentRef resolve_ref;
    FfiPlannedVkAttachmentRef resolve_load_input_ref;
    FfiPlannedVkAttachmentRef stencil_ref;
    uint32_t main_subpass_index;
    uint32_t subpass_count;
    uint32_t main_color_attachment_count;
    bool main_has_input_attachment;
    bool main_has_resolve_attachment;
    bool has_load_subpass;
    FfiPlannedVkSubpassDependency dependencies[2];
    uint32_t dependency_count;
    uint32_t clear_value_count;
    FfiAttachmentsDescriptor updated_descriptor;
};

struct FfiRenderPassKeyWords {
    uint32_t words[10];
    uint32_t len;
};

struct FfiFramebufferAttachmentsPlan {
    uint32_t num_attachments;
    int32_t resolve_slot;
    int32_t stencil_slot;
};

struct FfiVkSamplerCreatePlan {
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

struct FfiYcbcrConversionKey {
    uint32_t vk_format;
    uint32_t conversion_key;
    uint64_t external_format;
};

struct FfiSemaphoreWrapPlan {
    bool prohibit_signal;
    bool prohibit_wait;
    bool is_owned;
};

struct FfiDescriptorAllocStep {
    bool can_allocate;
    bool needs_new_pool;
    uint32_t next_max_descriptors;
    uint32_t next_current_count;
};

static FfiLoadStoreOps to_ffi_ops(const GrVkRenderPass::LoadStoreOps& ops) {
    return {static_cast<uint32_t>(ops.fLoadOp), static_cast<uint32_t>(ops.fStoreOp)};
}

static FfiAttachmentDesc to_ffi_att(
        const GrVkRenderPass::AttachmentsDescriptor::AttachmentDesc& d) {
    return {static_cast<uint32_t>(d.fFormat), d.fSamples, to_ffi_ops(d.fLoadStoreOps)};
}

static FfiAttachmentsDescriptor to_ffi_desc(const GrVkRenderPass::AttachmentsDescriptor& d) {
    return {to_ffi_att(d.fColor), to_ffi_att(d.fResolve), to_ffi_att(d.fStencil),
            d.fAttachmentCount};
}

static void from_ffi_desc(const FfiAttachmentsDescriptor& src,
                          GrVkRenderPass::AttachmentsDescriptor* dst) {
    dst->fColor.fFormat = static_cast<VkFormat>(src.color.format);
    dst->fColor.fSamples = src.color.samples;
    dst->fColor.fLoadStoreOps = GrVkRenderPass::LoadStoreOps(
            static_cast<VkAttachmentLoadOp>(src.color.load_store_ops.load_op),
            static_cast<VkAttachmentStoreOp>(src.color.load_store_ops.store_op));

    dst->fResolve.fFormat = static_cast<VkFormat>(src.resolve.format);
    dst->fResolve.fSamples = src.resolve.samples;
    dst->fResolve.fLoadStoreOps = GrVkRenderPass::LoadStoreOps(
            static_cast<VkAttachmentLoadOp>(src.resolve.load_store_ops.load_op),
            static_cast<VkAttachmentStoreOp>(src.resolve.load_store_ops.store_op));

    dst->fStencil.fFormat = static_cast<VkFormat>(src.stencil.format);
    dst->fStencil.fSamples = src.stencil.samples;
    dst->fStencil.fLoadStoreOps = GrVkRenderPass::LoadStoreOps(
            static_cast<VkAttachmentLoadOp>(src.stencil.load_store_ops.load_op),
            static_cast<VkAttachmentStoreOp>(src.stencil.load_store_ops.store_op));

    dst->fAttachmentCount = src.attachment_count;
}

static void fill_vk_att_desc(const FfiPlannedVkAttachmentDescription& src,
                             VkAttachmentDescription* dst) {
    dst->flags = static_cast<VkAttachmentDescriptionFlags>(src.flags);
    dst->format = static_cast<VkFormat>(src.format);
    dst->samples = static_cast<VkSampleCountFlagBits>(src.samples);
    dst->loadOp = static_cast<VkAttachmentLoadOp>(src.load_op);
    dst->storeOp = static_cast<VkAttachmentStoreOp>(src.store_op);
    dst->stencilLoadOp = static_cast<VkAttachmentLoadOp>(src.stencil_load_op);
    dst->stencilStoreOp = static_cast<VkAttachmentStoreOp>(src.stencil_store_op);
    dst->initialLayout = static_cast<VkImageLayout>(src.initial_layout);
    dst->finalLayout = static_cast<VkImageLayout>(src.final_layout);
}

}  // namespace

extern "C" {

// RenderPass & Framebuffer
bool skia_rs_ganesh_vk_core_setup_vk_attachment_description(
        const FfiAttachmentDesc* desc,
        uint32_t start_layout,
        uint32_t end_layout,
        FfiPlannedVkAttachmentDescription* out);
FfiLoadStoreOps skia_rs_ganesh_vk_core_simple_rp_color_ops(uint32_t load_from_resolve);
bool skia_rs_ganesh_vk_core_plan_render_pass_create(uint32_t attachment_flags,
                                                    const FfiAttachmentsDescriptor* desc,
                                                    FfiLoadStoreOps color_op,
                                                    FfiLoadStoreOps resolve_op,
                                                    FfiLoadStoreOps stencil_op,
                                                    uint32_t self_dep_flags,
                                                    uint32_t load_from_resolve,
                                                    FfiRenderPassCreatePlan* out);
bool skia_rs_ganesh_vk_core_rp_color_attachment_index(uint32_t attachment_flags,
                                                      uint32_t stored_color_attachment_index,
                                                      uint32_t* out_index);
bool skia_rs_ganesh_vk_core_rp_stencil_attachment_index(uint32_t attachment_flags,
                                                        uint32_t* out_index);
bool skia_rs_ganesh_vk_core_rp_is_compatible(const FfiAttachmentsDescriptor* lhs_desc,
                                             uint32_t lhs_flags,
                                             uint32_t lhs_self_dep,
                                             uint32_t lhs_load_from_resolve,
                                             const FfiAttachmentsDescriptor* rhs_desc,
                                             uint32_t rhs_flags,
                                             uint32_t rhs_self_dep,
                                             uint32_t rhs_load_from_resolve);
bool skia_rs_ganesh_vk_core_rp_equal_load_store_ops(uint32_t attachment_flags,
                                                    const FfiAttachmentsDescriptor* desc,
                                                    FfiLoadStoreOps color_ops,
                                                    FfiLoadStoreOps resolve_ops,
                                                    FfiLoadStoreOps stencil_ops);
FfiRenderPassKeyWords skia_rs_ganesh_vk_core_rp_gen_key(uint32_t attachment_flags,
                                                        const FfiAttachmentsDescriptor* desc,
                                                        uint32_t self_dep_flags,
                                                        uint32_t load_from_resolve,
                                                        uint64_t external_render_pass);
FfiFramebufferAttachmentsPlan skia_rs_ganesh_vk_core_plan_framebuffer_attachments(
        bool has_resolve, bool has_stencil);

// Sampler & SamplerYcbcrConversion
FfiVkSamplerCreatePlan skia_rs_ganesh_vk_core_plan_sampler_create(
        uint32_t filter_mode,
        uint8_t mipmap_mode,
        uint8_t wrap_x,
        uint8_t wrap_y,
        bool is_aniso,
        int32_t max_aniso,
        float caps_max_sampler_anisotropy,
        bool use_mipmaps,
        bool has_ycbcr_conversion,
        bool has_required_ycbcr_filter,
        uint32_t required_ycbcr_filter);
FfiYcbcrConversionKey skia_rs_ganesh_vk_core_generate_ycbcr_conversion_key(
        uint32_t vk_format,
        uint64_t external_format,
        uint32_t model,
        uint32_t range,
        uint32_t x_chroma_offset,
        uint32_t y_chroma_offset,
        uint32_t chroma_filter,
        uint32_t force_explicit_reconstruction,
        uint32_t comp_r,
        uint32_t comp_g,
        uint32_t comp_b,
        uint32_t comp_a);
uint32_t skia_rs_ganesh_vk_core_next_sampler_unique_id();

// Semaphore & Descriptors
FfiSemaphoreWrapPlan skia_rs_ganesh_vk_core_plan_semaphore_wrap(uint32_t wrap_type,
                                                                uint32_t ownership);
bool skia_rs_ganesh_vk_core_descriptor_pool_is_compatible(uint32_t pool_type,
                                                          uint32_t pool_count,
                                                          uint32_t req_type,
                                                          uint32_t req_count);
uint32_t skia_rs_ganesh_vk_core_visibility_to_vk_stage_flags(uint32_t visibility);
uint32_t skia_rs_ganesh_vk_core_compute_descriptor_count_per_set(
        uint32_t descriptor_type,
        const bool* has_immutable_sampler,
        size_t count,
        uint32_t ycbcr_combined_image_sampler_descriptor_count);
FfiDescriptorAllocStep skia_rs_ganesh_vk_core_advance_descriptor_pool_count(
        uint32_t max_descriptors,
        uint32_t current_descriptor_count,
        uint32_t desc_count_per_set,
        bool has_pool);
bool skia_rs_ganesh_vk_core_should_leak_descriptor_pool_on_error(bool must_leak_on_error,
                                                                 int32_t vk_result);
bool skia_rs_ganesh_vk_core_descriptor_manager_is_zero_sampler(uint32_t desc_type,
                                                               size_t binding_visibilities_len);
bool skia_rs_ganesh_vk_core_descriptor_manager_is_compatible(uint32_t manager_desc_type,
                                                             uint32_t req_desc_type,
                                                             const uint32_t* manager_visibilities,
                                                             const size_t* manager_sampler_ptrs,
                                                             size_t manager_len,
                                                             const uint32_t* req_visibilities,
                                                             const size_t* req_sampler_ptrs,
                                                             size_t req_len);

}  // extern "C"

// ============================================================================
// 1. GrVkFramebuffer.cpp
// ============================================================================

sk_sp<const GrVkFramebuffer> GrVkFramebuffer::Make(
        GrVkGpu* gpu,
        SkISize dimensions,
        sk_sp<const GrVkRenderPass> compatibleRenderPass,
        GrVkImage* colorAttachment,
        GrVkImage* resolveAttachment,
        GrVkImage* stencilAttachment,
        GrVkResourceProvider::CompatibleRPHandle compatibleRenderPassHandle) {
    SkASSERT(compatibleRenderPass);
    SkASSERT(colorAttachment);

    FfiFramebufferAttachmentsPlan plan = skia_rs_ganesh_vk_core_plan_framebuffer_attachments(
            resolveAttachment != nullptr, stencilAttachment != nullptr);

    VkImageView attachments[3];
    attachments[0] = colorAttachment->framebufferView()->imageView();
    if (plan.resolve_slot >= 0) {
        attachments[plan.resolve_slot] = resolveAttachment->framebufferView()->imageView();
    }
    if (plan.stencil_slot >= 0) {
        attachments[plan.stencil_slot] = stencilAttachment->framebufferView()->imageView();
    }

    VkFramebufferCreateInfo createInfo{};
    createInfo.sType = VK_STRUCTURE_TYPE_FRAMEBUFFER_CREATE_INFO;
    createInfo.pNext = nullptr;
    createInfo.flags = 0;
    createInfo.renderPass = compatibleRenderPass->vkRenderPass();
    createInfo.attachmentCount = plan.num_attachments;
    createInfo.pAttachments = attachments;
    createInfo.width = dimensions.width();
    createInfo.height = dimensions.height();
    createInfo.layers = 1;

    VkFramebuffer framebuffer;
    VkResult err;
    GR_VK_CALL_RESULT(
            gpu, err, CreateFramebuffer(gpu->device(), &createInfo, nullptr, &framebuffer));
    if (err) {
        return nullptr;
    }

    auto fb = new GrVkFramebuffer(gpu,
                                  framebuffer,
                                  sk_ref_sp(colorAttachment),
                                  sk_ref_sp(resolveAttachment),
                                  sk_ref_sp(stencilAttachment),
                                  std::move(compatibleRenderPass),
                                  compatibleRenderPassHandle);
    return sk_sp<const GrVkFramebuffer>(fb);
}

GrVkFramebuffer::GrVkFramebuffer(const GrVkGpu* gpu,
                                 VkFramebuffer framebuffer,
                                 sk_sp<GrVkImage> colorAttachment,
                                 sk_sp<GrVkImage> resolveAttachment,
                                 sk_sp<GrVkImage> stencilAttachment,
                                 sk_sp<const GrVkRenderPass> compatibleRenderPass,
                                 GrVkResourceProvider::CompatibleRPHandle compatibleRPHandle)
        : GrVkManagedResource(gpu)
        , fFramebuffer(framebuffer)
        , fColorAttachment(std::move(colorAttachment))
        , fResolveAttachment(std::move(resolveAttachment))
        , fStencilAttachment(std::move(stencilAttachment))
        , fCompatibleRenderPass(std::move(compatibleRenderPass))
        , fCompatibleRenderPassHandle(compatibleRPHandle) {
    SkASSERT(fCompatibleRenderPassHandle.isValid());
}

GrVkFramebuffer::GrVkFramebuffer(
        const GrVkGpu* gpu,
        sk_sp<GrVkImage> colorAttachment,
        sk_sp<const GrVkRenderPass> renderPass,
        std::unique_ptr<GrVkSecondaryCommandBuffer> externalCommandBuffer)
        : GrVkManagedResource(gpu)
        , fColorAttachment(std::move(colorAttachment))
        , fExternalRenderPass(std::move(renderPass))
        , fExternalCommandBuffer(std::move(externalCommandBuffer)) {}

GrVkFramebuffer::~GrVkFramebuffer() {}

void GrVkFramebuffer::freeGPUData() const {
    SkASSERT(this->isExternal() || fFramebuffer != VK_NULL_HANDLE);
    if (!this->isExternal()) {
        GR_VK_CALL(fGpu->vkInterface(), DestroyFramebuffer(fGpu->device(), fFramebuffer, nullptr));
    }
    GrVkFramebuffer* nonConstThis = const_cast<GrVkFramebuffer*>(this);
    nonConstThis->releaseResources();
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
// 2. GrVkRenderPass.cpp
// ============================================================================

typedef GrVkRenderPass::AttachmentsDescriptor::AttachmentDesc AttachmentDesc;

void setup_vk_attachment_description(VkAttachmentDescription* attachment,
                                     const AttachmentDesc& desc,
                                     VkImageLayout startLayout,
                                     VkImageLayout endLayout) {
    FfiAttachmentDesc ffiDesc = to_ffi_att(desc);
    FfiPlannedVkAttachmentDescription planned{};
    if (!skia_rs_ganesh_vk_core_setup_vk_attachment_description(
                &ffiDesc,
                static_cast<uint32_t>(startLayout),
                static_cast<uint32_t>(endLayout),
                &planned)) {
        SK_ABORT("Unexpected attachment layout");
    }
    fill_vk_att_desc(planned, attachment);
}

GrVkRenderPass* GrVkRenderPass::CreateSimple(GrVkGpu* gpu,
                                             AttachmentsDescriptor* attachmentsDescriptor,
                                             AttachmentFlags attachmentFlags,
                                             SelfDependencyFlags selfDepFlags,
                                             LoadFromResolve loadFromResolve) {
    static const GrVkRenderPass::LoadStoreOps kBasicLoadStoreOps(VK_ATTACHMENT_LOAD_OP_LOAD,
                                                                 VK_ATTACHMENT_STORE_OP_STORE);
    FfiLoadStoreOps colorOpsFfi =
            skia_rs_ganesh_vk_core_simple_rp_color_ops(static_cast<uint32_t>(loadFromResolve));
    GrVkRenderPass::LoadStoreOps colorOps(
            static_cast<VkAttachmentLoadOp>(colorOpsFfi.load_op),
            static_cast<VkAttachmentStoreOp>(colorOpsFfi.store_op));
    return Create(gpu,
                  attachmentFlags,
                  attachmentsDescriptor,
                  colorOps,
                  kBasicLoadStoreOps,
                  kBasicLoadStoreOps,
                  selfDepFlags,
                  loadFromResolve);
}

GrVkRenderPass* GrVkRenderPass::Create(GrVkGpu* gpu,
                                       const GrVkRenderPass& compatibleRenderPass,
                                       const LoadStoreOps& colorOp,
                                       const LoadStoreOps& resolveOp,
                                       const LoadStoreOps& stencilOp) {
    AttachmentFlags attachmentFlags = compatibleRenderPass.fAttachmentFlags;
    AttachmentsDescriptor attachmentsDescriptor = compatibleRenderPass.fAttachmentsDescriptor;
    SelfDependencyFlags selfDepFlags = compatibleRenderPass.fSelfDepFlags;
    LoadFromResolve loadFromResolve = compatibleRenderPass.fLoadFromResolve;
    return Create(gpu,
                  attachmentFlags,
                  &attachmentsDescriptor,
                  colorOp,
                  resolveOp,
                  stencilOp,
                  selfDepFlags,
                  loadFromResolve);
}

GrVkRenderPass* GrVkRenderPass::Create(GrVkGpu* gpu,
                                       AttachmentFlags attachmentFlags,
                                       AttachmentsDescriptor* attachmentsDescriptor,
                                       const LoadStoreOps& colorOp,
                                       const LoadStoreOps& resolveOp,
                                       const LoadStoreOps& stencilOp,
                                       SelfDependencyFlags selfDepFlags,
                                       LoadFromResolve loadFromResolve) {
    SkASSERT(!SkToBool(selfDepFlags & SelfDependencyFlags::kForNonCoherentAdvBlend) ||
             gpu->caps()->advancedBlendEquationSupport());
    SkASSERT(!SkToBool(selfDepFlags & SelfDependencyFlags::kForInputAttachment) ||
             gpu->caps()->textureBarrierSupport());
    SkASSERT(!SkToBool(attachmentFlags & kResolve_AttachmentFlag) ||
             resolveOp.fStoreOp == VK_ATTACHMENT_STORE_OP_STORE);
    SkASSERT(loadFromResolve == LoadFromResolve::kNo ||
             (SkToBool(attachmentFlags & kColor_AttachmentFlag) &&
              SkToBool(attachmentFlags & kResolve_AttachmentFlag)));

#ifdef SK_DEBUG
    if (loadFromResolve == LoadFromResolve::kLoad) {
        SkASSERT(colorOp.fLoadOp == VK_ATTACHMENT_LOAD_OP_DONT_CARE);
        SkASSERT(colorOp.fStoreOp == VK_ATTACHMENT_STORE_OP_DONT_CARE);
        SkASSERT(resolveOp.fLoadOp == VK_ATTACHMENT_LOAD_OP_LOAD);
    }
    if (attachmentFlags & kColor_AttachmentFlag) {
        if (selfDepFlags & SelfDependencyFlags::kForNonCoherentAdvBlend) {
            SkASSERT(!gpu->caps()->advancedCoherentBlendEquationSupport());
        }
        if (selfDepFlags & SelfDependencyFlags::kForInputAttachment) {
            SkASSERT(gpu->vkCaps().maxInputAttachmentDescriptors());
        }
    } else {
        SkASSERT(false);
        SkASSERT(selfDepFlags == SelfDependencyFlags::kNone);
    }
#endif

    FfiAttachmentsDescriptor ffiDesc = to_ffi_desc(*attachmentsDescriptor);
    FfiRenderPassCreatePlan plan{};
    if (!skia_rs_ganesh_vk_core_plan_render_pass_create(static_cast<uint32_t>(attachmentFlags),
                                                        &ffiDesc,
                                                        to_ffi_ops(colorOp),
                                                        to_ffi_ops(resolveOp),
                                                        to_ffi_ops(stencilOp),
                                                        static_cast<uint32_t>(selfDepFlags),
                                                        static_cast<uint32_t>(loadFromResolve),
                                                        &plan)) {
        return nullptr;
    }

    from_ffi_desc(plan.updated_descriptor, attachmentsDescriptor);
    SkASSERT(attachmentsDescriptor->fAttachmentCount == plan.attachment_count);

    VkAttachmentDescription attachments[3];
    memset(attachments, 0, sizeof(attachments));
    for (uint32_t i = 0; i < plan.attachment_count; ++i) {
        fill_vk_att_desc(plan.attachments[i], &attachments[i]);
    }

    VkAttachmentReference colorRef{plan.color_ref.attachment,
                                   static_cast<VkImageLayout>(plan.color_ref.layout)};
    VkAttachmentReference resolveRef{plan.resolve_ref.attachment,
                                     static_cast<VkImageLayout>(plan.resolve_ref.layout)};
    VkAttachmentReference resolveLoadInputRef{
            plan.resolve_load_input_ref.attachment,
            static_cast<VkImageLayout>(plan.resolve_load_input_ref.layout)};
    VkAttachmentReference stencilRef{plan.stencil_ref.attachment,
                                     static_cast<VkImageLayout>(plan.stencil_ref.layout)};

    VkSubpassDescription subpassDescs[2];
    memset(subpassDescs, 0, sizeof(subpassDescs));

    VkSubpassDescription& subpassDescMain = subpassDescs[plan.main_subpass_index];
    subpassDescMain.flags = 0;
    subpassDescMain.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS;
    subpassDescMain.inputAttachmentCount = plan.main_has_input_attachment ? 1 : 0;
    subpassDescMain.pInputAttachments = plan.main_has_input_attachment ? &colorRef : nullptr;
    subpassDescMain.colorAttachmentCount = plan.main_color_attachment_count;
    subpassDescMain.pColorAttachments = &colorRef;
    subpassDescMain.pResolveAttachments = plan.main_has_resolve_attachment ? &resolveRef : nullptr;
    subpassDescMain.pDepthStencilAttachment = &stencilRef;
    subpassDescMain.preserveAttachmentCount = 0;
    subpassDescMain.pPreserveAttachments = nullptr;

    if (plan.has_load_subpass) {
        VkSubpassDescription& subpassDescLoad = subpassDescs[0];
        subpassDescLoad.flags = 0;
        subpassDescLoad.pipelineBindPoint = VK_PIPELINE_BIND_POINT_GRAPHICS;
        subpassDescLoad.inputAttachmentCount = 1;
        subpassDescLoad.pInputAttachments = &resolveLoadInputRef;
        subpassDescLoad.colorAttachmentCount = 1;
        subpassDescLoad.pColorAttachments = &colorRef;
        subpassDescLoad.pResolveAttachments = nullptr;
        subpassDescLoad.pDepthStencilAttachment = nullptr;
        subpassDescLoad.preserveAttachmentCount = 0;
        subpassDescLoad.pPreserveAttachments = nullptr;
    }

    VkSubpassDependency dependencies[2];
    memset(dependencies, 0, sizeof(dependencies));
    for (uint32_t i = 0; i < plan.dependency_count; ++i) {
        dependencies[i].srcSubpass = plan.dependencies[i].src_subpass;
        dependencies[i].dstSubpass = plan.dependencies[i].dst_subpass;
        dependencies[i].srcStageMask =
                static_cast<VkPipelineStageFlags>(plan.dependencies[i].src_stage_mask);
        dependencies[i].dstStageMask =
                static_cast<VkPipelineStageFlags>(plan.dependencies[i].dst_stage_mask);
        dependencies[i].srcAccessMask =
                static_cast<VkAccessFlags>(plan.dependencies[i].src_access_mask);
        dependencies[i].dstAccessMask =
                static_cast<VkAccessFlags>(plan.dependencies[i].dst_access_mask);
        dependencies[i].dependencyFlags =
                static_cast<VkDependencyFlags>(plan.dependencies[i].dependency_flags);
    }

    VkRenderPassCreateInfo createInfo{};
    createInfo.sType = VK_STRUCTURE_TYPE_RENDER_PASS_CREATE_INFO;
    createInfo.pNext = nullptr;
    createInfo.flags = 0;
    createInfo.attachmentCount = plan.attachment_count;
    createInfo.pAttachments = attachments;
    createInfo.subpassCount = plan.subpass_count;
    createInfo.pSubpasses = subpassDescs;
    createInfo.dependencyCount = plan.dependency_count;
    createInfo.pDependencies = dependencies;

    VkResult result;
    VkRenderPass renderPass;
    GR_VK_CALL_RESULT(
            gpu, result, CreateRenderPass(gpu->device(), &createInfo, nullptr, &renderPass));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    VkExtent2D granularity;
    GR_VK_CALL(gpu->vkInterface(),
               GetRenderAreaGranularity(gpu->device(), renderPass, &granularity));

    return new GrVkRenderPass(gpu,
                              renderPass,
                              attachmentFlags,
                              *attachmentsDescriptor,
                              selfDepFlags,
                              loadFromResolve,
                              granularity,
                              plan.clear_value_count);
}

GrVkRenderPass::GrVkRenderPass(const GrVkGpu* gpu,
                               VkRenderPass renderPass,
                               AttachmentFlags flags,
                               const AttachmentsDescriptor& descriptor,
                               SelfDependencyFlags selfDepFlags,
                               LoadFromResolve loadFromResolve,
                               const VkExtent2D& granularity,
                               uint32_t clearValueCount)
        : INHERITED(gpu)
        , fRenderPass(renderPass)
        , fAttachmentFlags(flags)
        , fAttachmentsDescriptor(descriptor)
        , fSelfDepFlags(selfDepFlags)
        , fLoadFromResolve(loadFromResolve)
        , fGranularity(granularity)
        , fClearValueCount(clearValueCount) {}

void GrVkRenderPass::freeGPUData() const {
    if (!(fAttachmentFlags & kExternal_AttachmentFlag)) {
        GR_VK_CALL(fGpu->vkInterface(), DestroyRenderPass(fGpu->device(), fRenderPass, nullptr));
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

bool GrVkRenderPass::isCompatible(const AttachmentsDescriptor& desc,
                                  const AttachmentFlags& flags,
                                  SelfDependencyFlags selfDepFlags,
                                  LoadFromResolve loadFromResolve) const {
    SkASSERT(!(fAttachmentFlags & kExternal_AttachmentFlag));
    FfiAttachmentsDescriptor lhs = to_ffi_desc(fAttachmentsDescriptor);
    FfiAttachmentsDescriptor rhs = to_ffi_desc(desc);
    return skia_rs_ganesh_vk_core_rp_is_compatible(&lhs,
                                                   static_cast<uint32_t>(fAttachmentFlags),
                                                   static_cast<uint32_t>(fSelfDepFlags),
                                                   static_cast<uint32_t>(fLoadFromResolve),
                                                   &rhs,
                                                   static_cast<uint32_t>(flags),
                                                   static_cast<uint32_t>(selfDepFlags),
                                                   static_cast<uint32_t>(loadFromResolve));
}

bool GrVkRenderPass::isCompatible(GrVkRenderTarget* target,
                                  SelfDependencyFlags selfDepFlags,
                                  LoadFromResolve loadFromResolve) const {
    SkASSERT(!(fAttachmentFlags & kExternal_AttachmentFlag));
    AttachmentsDescriptor desc;
    AttachmentFlags flags;
    if (!target->getAttachmentsDescriptor(
                &desc, &flags, this->hasResolveAttachment(), this->hasStencilAttachment())) {
        return false;
    }
    return this->isCompatible(desc, flags, selfDepFlags, loadFromResolve);
}

bool GrVkRenderPass::isCompatible(const GrVkRenderPass& renderPass) const {
    SkASSERT(!(fAttachmentFlags & kExternal_AttachmentFlag));
    return this->isCompatible(renderPass.fAttachmentsDescriptor,
                              renderPass.fAttachmentFlags,
                              renderPass.fSelfDepFlags,
                              renderPass.fLoadFromResolve);
}

bool GrVkRenderPass::isCompatibleExternalRP(VkRenderPass renderPass) const {
    SkASSERT(fAttachmentFlags & kExternal_AttachmentFlag);
    return fRenderPass == renderPass;
}

bool GrVkRenderPass::equalLoadStoreOps(const LoadStoreOps& colorOps,
                                       const LoadStoreOps& resolveOps,
                                       const LoadStoreOps& stencilOps) const {
    SkASSERT(!(fAttachmentFlags & kExternal_AttachmentFlag));
    FfiAttachmentsDescriptor desc = to_ffi_desc(fAttachmentsDescriptor);
    return skia_rs_ganesh_vk_core_rp_equal_load_store_ops(static_cast<uint32_t>(fAttachmentFlags),
                                                          &desc,
                                                          to_ffi_ops(colorOps),
                                                          to_ffi_ops(resolveOps),
                                                          to_ffi_ops(stencilOps));
}

void GrVkRenderPass::genKey(skgpu::KeyBuilder* b) const {
    GenKey(b,
           fAttachmentFlags,
           fAttachmentsDescriptor,
           fSelfDepFlags,
           fLoadFromResolve,
           (uint64_t)fRenderPass);
}

void GrVkRenderPass::GenKey(skgpu::KeyBuilder* b,
                            AttachmentFlags attachmentFlags,
                            const AttachmentsDescriptor& attachmentsDescriptor,
                            SelfDependencyFlags selfDepFlags,
                            LoadFromResolve loadFromResolve,
                            uint64_t externalRenderPass) {
    SkASSERT(static_cast<uint32_t>(selfDepFlags) < (1u << 30));
    SkASSERT(static_cast<uint32_t>(loadFromResolve) <= 2);
    SkASSERT(!(attachmentFlags & kExternal_AttachmentFlag) ||
             !(attachmentFlags & ~kExternal_AttachmentFlag));

    FfiAttachmentsDescriptor ffiDesc = to_ffi_desc(attachmentsDescriptor);
    FfiRenderPassKeyWords key = skia_rs_ganesh_vk_core_rp_gen_key(
            static_cast<uint32_t>(attachmentFlags),
            &ffiDesc,
            static_cast<uint32_t>(selfDepFlags),
            static_cast<uint32_t>(loadFromResolve),
            externalRenderPass);
    for (uint32_t i = 0; i < key.len; ++i) {
        b->add32(key.words[i]);
    }
}

// ============================================================================
// 3. GrVkSamplerYcbcrConversion.cpp
// ============================================================================

GrVkSamplerYcbcrConversion* GrVkSamplerYcbcrConversion::Create(
        GrVkGpu* gpu, const skgpu::VulkanYcbcrConversionInfo& info) {
    if (!gpu->vkCaps().supportsYcbcrConversion()) {
        return nullptr;
    }

    VkSamplerYcbcrConversionCreateInfo ycbcrCreateInfo;
    std::optional<VkFilter> requiredSamplerFilter;
    info.toVkSamplerYcbcrConversionCreateInfo(&ycbcrCreateInfo, &requiredSamplerFilter);

#ifdef SK_BUILD_FOR_ANDROID
    VkExternalFormatANDROID externalFormat;
    if (info.hasExternalFormat()) {
        SkASSERT(info.format() == VK_FORMAT_UNDEFINED);
        externalFormat.sType = VK_STRUCTURE_TYPE_EXTERNAL_FORMAT_ANDROID;
        externalFormat.pNext = nullptr;
        externalFormat.externalFormat = info.externalFormat();
        SkASSERT(ycbcrCreateInfo.pNext == nullptr);
        ycbcrCreateInfo.pNext = &externalFormat;
    }
#else
    SkASSERT(!info.hasExternalFormat());
#endif

    if (!info.hasExternalFormat()) {
        SkASSERT(info.format() != VK_FORMAT_UNDEFINED);
    }

    VkSamplerYcbcrConversion conversion;
    VkResult result;
    GR_VK_CALL_RESULT(
            gpu,
            result,
            CreateSamplerYcbcrConversion(gpu->device(), &ycbcrCreateInfo, nullptr, &conversion));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    return new GrVkSamplerYcbcrConversion(
            gpu, conversion, requiredSamplerFilter, GenerateKey(info));
}

void GrVkSamplerYcbcrConversion::freeGPUData() const {
    SkASSERT(fYcbcrConversion);
    GR_VK_CALL(fGpu->vkInterface(),
               DestroySamplerYcbcrConversion(fGpu->device(), fYcbcrConversion, nullptr));
}

GrVkSamplerYcbcrConversion::Key GrVkSamplerYcbcrConversion::GenerateKey(
        const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    SkASSERT(static_cast<int>(ycbcrInfo.model()) <= 7);
    SkASSERT(static_cast<int>(ycbcrInfo.range()) <= 1);
    SkASSERT(static_cast<int>(ycbcrInfo.xChromaOffset()) <= 1);
    SkASSERT(static_cast<int>(ycbcrInfo.yChromaOffset()) <= 1);
    SkASSERT(static_cast<int>(ycbcrInfo.chromaFilter()) <= 1);
    SkASSERT(static_cast<int>(ycbcrInfo.forceExplicitReconstruction()) <= 1);
    SkASSERT(static_cast<int>(ycbcrInfo.components().r) <= 6 &&
             static_cast<int>(ycbcrInfo.components().g) <= 6 &&
             static_cast<int>(ycbcrInfo.components().b) <= 6 &&
             static_cast<int>(ycbcrInfo.components().a) <= 6);

    FfiYcbcrConversionKey k = skia_rs_ganesh_vk_core_generate_ycbcr_conversion_key(
            static_cast<uint32_t>(ycbcrInfo.format()),
            ycbcrInfo.externalFormat(),
            static_cast<uint32_t>(ycbcrInfo.model()),
            static_cast<uint32_t>(ycbcrInfo.range()),
            static_cast<uint32_t>(ycbcrInfo.xChromaOffset()),
            static_cast<uint32_t>(ycbcrInfo.yChromaOffset()),
            static_cast<uint32_t>(ycbcrInfo.chromaFilter()),
            static_cast<uint32_t>(ycbcrInfo.forceExplicitReconstruction()),
            static_cast<uint32_t>(ycbcrInfo.components().r),
            static_cast<uint32_t>(ycbcrInfo.components().g),
            static_cast<uint32_t>(ycbcrInfo.components().b),
            static_cast<uint32_t>(ycbcrInfo.components().a));
    return Key{static_cast<VkFormat>(k.vk_format), k.external_format, k.conversion_key};
}

// ============================================================================
// 4. GrVkSampler.cpp
// ============================================================================

GrVkSampler* GrVkSampler::Create(GrVkGpu* gpu,
                                 GrSamplerState samplerState,
                                 const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    VkSamplerYcbcrConversionInfo conversionInfo{};
    sk_sp<GrVkSamplerYcbcrConversion> ycbcrConversion;
    bool hasYcbcr = false;
    bool hasRequiredFilter = false;
    uint32_t requiredFilter = 0;

    if (ycbcrInfo.isValid()) {
        SkASSERT(gpu->vkCaps().supportsYcbcrConversion());
        ycbcrConversion.reset(
                gpu->resourceProvider().findOrCreateCompatibleSamplerYcbcrConversion(ycbcrInfo));
        if (!ycbcrConversion) {
            return nullptr;
        }
        hasYcbcr = true;
        conversionInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_YCBCR_CONVERSION_INFO;
        conversionInfo.pNext = nullptr;
        conversionInfo.conversion = ycbcrConversion->ycbcrConversion();
        if (ycbcrConversion->requiredFilter().has_value()) {
            hasRequiredFilter = true;
            requiredFilter = static_cast<uint32_t>(ycbcrConversion->requiredFilter().value());
        }
    }

    FfiVkSamplerCreatePlan plan = skia_rs_ganesh_vk_core_plan_sampler_create(
            static_cast<uint32_t>(samplerState.filter()),
            static_cast<uint8_t>(samplerState.mipmapMode()),
            static_cast<uint8_t>(samplerState.wrapModeX()),
            static_cast<uint8_t>(samplerState.wrapModeY()),
            samplerState.isAniso(),
            samplerState.maxAniso(),
            gpu->vkCaps().maxSamplerAnisotropy(),
            samplerState.mipmapped() == skgpu::Mipmapped::kYes,
            hasYcbcr,
            hasRequiredFilter,
            requiredFilter);

    VkSamplerCreateInfo createInfo{};
    createInfo.sType = VK_STRUCTURE_TYPE_SAMPLER_CREATE_INFO;
    createInfo.pNext = hasYcbcr ? &conversionInfo : nullptr;
    createInfo.flags = 0;
    createInfo.magFilter = static_cast<VkFilter>(plan.mag_filter);
    createInfo.minFilter = static_cast<VkFilter>(plan.min_filter);
    createInfo.mipmapMode = static_cast<VkSamplerMipmapMode>(plan.mipmap_mode);
    createInfo.addressModeU = static_cast<VkSamplerAddressMode>(plan.address_mode_u);
    createInfo.addressModeV = static_cast<VkSamplerAddressMode>(plan.address_mode_v);
    createInfo.addressModeW = static_cast<VkSamplerAddressMode>(plan.address_mode_w);
    createInfo.mipLodBias = plan.mip_lod_bias;
    createInfo.anisotropyEnable = static_cast<VkBool32>(plan.anisotropy_enable);
    createInfo.maxAnisotropy = plan.max_anisotropy;
    createInfo.compareEnable = static_cast<VkBool32>(plan.compare_enable);
    createInfo.compareOp = static_cast<VkCompareOp>(plan.compare_op);
    createInfo.minLod = plan.min_lod;
    createInfo.maxLod = plan.max_lod;
    createInfo.borderColor = static_cast<VkBorderColor>(plan.border_color);
    createInfo.unnormalizedCoordinates = static_cast<VkBool32>(plan.unnormalized_coordinates);

    VkSampler sampler;
    VkResult result;
    GR_VK_CALL_RESULT(gpu, result, CreateSampler(gpu->device(), &createInfo, nullptr, &sampler));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    return new GrVkSampler(
            gpu, sampler, std::move(ycbcrConversion), GenerateKey(samplerState, ycbcrInfo));
}

void GrVkSampler::freeGPUData() const {
    SkASSERT(fSampler);
    GR_VK_CALL(fGpu->vkInterface(), DestroySampler(fGpu->device(), fSampler, nullptr));
    fYcbcrConversion.reset();
}

GrVkSampler::Key GrVkSampler::GenerateKey(GrSamplerState samplerState,
                                          const skgpu::VulkanYcbcrConversionInfo& ycbcrInfo) {
    return {samplerState.asKey(/*anisoIsOrthogonal=*/true),
            GrVkSamplerYcbcrConversion::GenerateKey(ycbcrInfo)};
}

uint32_t GrVkSampler::GenID() { return skia_rs_ganesh_vk_core_next_sampler_unique_id(); }

// ============================================================================
// 5. GrVkSemaphore.cpp
// ============================================================================

std::unique_ptr<GrVkSemaphore> GrVkSemaphore::Make(GrVkGpu* gpu, bool isOwned) {
    VkSemaphoreCreateInfo createInfo{};
    createInfo.sType = VK_STRUCTURE_TYPE_SEMAPHORE_CREATE_INFO;
    createInfo.pNext = nullptr;
    createInfo.flags = 0;
    VkSemaphore semaphore = VK_NULL_HANDLE;
    VkResult result;
    GR_VK_CALL_RESULT(
            gpu, result, CreateSemaphore(gpu->device(), &createInfo, nullptr, &semaphore));
    if (result != VK_SUCCESS) {
        return nullptr;
    }
    return std::unique_ptr<GrVkSemaphore>(new GrVkSemaphore(gpu, semaphore, false, false, isOwned));
}

std::unique_ptr<GrVkSemaphore> GrVkSemaphore::MakeWrapped(GrVkGpu* gpu,
                                                          VkSemaphore semaphore,
                                                          GrSemaphoreWrapType wrapType,
                                                          GrWrapOwnership ownership) {
    if (VK_NULL_HANDLE == semaphore) {
        SkDEBUGFAIL("Trying to wrap an invalid VkSemaphore");
        return nullptr;
    }
    FfiSemaphoreWrapPlan plan = skia_rs_ganesh_vk_core_plan_semaphore_wrap(
            static_cast<uint32_t>(wrapType), static_cast<uint32_t>(ownership));
    return std::unique_ptr<GrVkSemaphore>(new GrVkSemaphore(
            gpu, semaphore, plan.prohibit_signal, plan.prohibit_wait, plan.is_owned));
}

GrVkSemaphore::GrVkSemaphore(GrVkGpu* gpu,
                             VkSemaphore semaphore,
                             bool prohibitSignal,
                             bool prohibitWait,
                             bool isOwned)
        : fResource(new Resource(gpu, semaphore, prohibitSignal, prohibitWait, isOwned)) {}

void GrVkSemaphore::Resource::freeGPUData() const {
    if (fIsOwned) {
        GR_VK_CALL(fGpu->vkInterface(), DestroySemaphore(fGpu->device(), fSemaphore, nullptr));
    }
}

GrBackendSemaphore GrVkSemaphore::backendSemaphore() const {
    return GrBackendSemaphores::MakeVk(fResource->semaphore());
}

// ============================================================================
// 6. GrVkDescriptorPool.cpp
// ============================================================================

GrVkDescriptorPool* GrVkDescriptorPool::Create(GrVkGpu* gpu,
                                               VkDescriptorType type,
                                               uint32_t count) {
    VkDescriptorPoolSize poolSize{};
    poolSize.descriptorCount = count;
    poolSize.type = type;

    VkDescriptorPoolCreateInfo createInfo{};
    createInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_POOL_CREATE_INFO;
    createInfo.pNext = nullptr;
    createInfo.flags = 0;
    createInfo.maxSets = count;
    createInfo.poolSizeCount = 1;
    createInfo.pPoolSizes = &poolSize;

    VkDescriptorPool pool;
    VkResult result;
    GR_VK_CALL_RESULT(
            gpu, result, CreateDescriptorPool(gpu->device(), &createInfo, nullptr, &pool));
    if (result != VK_SUCCESS) {
        return nullptr;
    }
    return new GrVkDescriptorPool(gpu, pool, type, count);
}

GrVkDescriptorPool::GrVkDescriptorPool(const GrVkGpu* gpu,
                                       VkDescriptorPool pool,
                                       VkDescriptorType type,
                                       uint32_t count)
        : INHERITED(gpu), fType(type), fCount(count), fDescPool(pool) {}

bool GrVkDescriptorPool::isCompatible(VkDescriptorType type, uint32_t count) const {
    return skia_rs_ganesh_vk_core_descriptor_pool_is_compatible(
            static_cast<uint32_t>(fType), fCount, static_cast<uint32_t>(type), count);
}

void GrVkDescriptorPool::freeGPUData() const {
    if (fDescPool != VK_NULL_HANDLE) {
        GR_VK_CALL(fGpu->vkInterface(), DestroyDescriptorPool(fGpu->device(), fDescPool, nullptr));
    }
}

// ============================================================================
// 7. GrVkDescriptorSet.cpp
// ============================================================================

GrVkDescriptorSet::GrVkDescriptorSet(GrVkGpu* gpu,
                                     VkDescriptorSet descSet,
                                     sk_sp<GrVkDescriptorPool> pool,
                                     GrVkDescriptorSetManager::Handle handle)
        : INHERITED(gpu), fDescSet(descSet), fPool(std::move(pool)), fHandle(handle) {}

GrVkDescriptorSet::~GrVkDescriptorSet() = default;

void GrVkDescriptorSet::freeGPUData() const { fPool.reset(); }

void GrVkDescriptorSet::onRecycle() const {
    fGpu->resourceProvider().recycleDescriptorSet(this, fHandle);
}

// ============================================================================
// 8. GrVkDescriptorSetManager.cpp
// ============================================================================

GrVkDescriptorSetManager* GrVkDescriptorSetManager::CreateUniformManager(GrVkGpu* gpu) {
    STArray<1, uint32_t> visibilities;
    uint32_t stages = kVertex_GrShaderFlag | kFragment_GrShaderFlag;
    visibilities.push_back(stages);
    TArray<const GrVkSampler*> samplers;
    return Create(gpu, VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER, visibilities, samplers);
}

GrVkDescriptorSetManager* GrVkDescriptorSetManager::CreateSamplerManager(
        GrVkGpu* gpu, VkDescriptorType type, const GrVkUniformHandler& uniformHandler) {
    STArray<4, uint32_t> visibilities;
    STArray<4, const GrVkSampler*> immutableSamplers;
    SkASSERT(type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER);
    for (int i = 0; i < uniformHandler.numSamplers(); ++i) {
        visibilities.push_back(uniformHandler.samplerVisibility(i));
        immutableSamplers.push_back(uniformHandler.immutableSampler(i));
    }
    return Create(gpu, type, visibilities, immutableSamplers);
}

GrVkDescriptorSetManager* GrVkDescriptorSetManager::CreateZeroSamplerManager(GrVkGpu* gpu) {
    TArray<uint32_t> visibilities;
    TArray<const GrVkSampler*> immutableSamplers;
    return Create(gpu, VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, visibilities, immutableSamplers);
}

GrVkDescriptorSetManager* GrVkDescriptorSetManager::CreateInputManager(GrVkGpu* gpu) {
    STArray<1, uint32_t> visibilities;
    visibilities.push_back(kFragment_GrShaderFlag);
    TArray<const GrVkSampler*> samplers;
    return Create(gpu, VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT, visibilities, samplers);
}

VkShaderStageFlags visibility_to_vk_stage_flags(uint32_t visibility) {
    return static_cast<VkShaderStageFlags>(
            skia_rs_ganesh_vk_core_visibility_to_vk_stage_flags(visibility));
}

static bool get_layout_and_desc_count(GrVkGpu* gpu,
                                      VkDescriptorType type,
                                      const TArray<uint32_t>& visibilities,
                                      const TArray<const GrVkSampler*>& immutableSamplers,
                                      VkDescriptorSetLayout* descSetLayout,
                                      uint32_t* descCountPerSet) {
    if (VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER == type ||
        VK_DESCRIPTOR_TYPE_UNIFORM_TEXEL_BUFFER == type) {
        uint32_t numBindings = visibilities.size();
        std::unique_ptr<VkDescriptorSetLayoutBinding[]> dsSamplerBindings(
                new VkDescriptorSetLayoutBinding[numBindings]);
        std::unique_ptr<bool[]> hasImmutable(new bool[numBindings]);
        for (uint32_t i = 0; i < numBindings; ++i) {
            uint32_t visibility = visibilities[i];
            dsSamplerBindings[i].binding = i;
            dsSamplerBindings[i].descriptorType = type;
            dsSamplerBindings[i].descriptorCount = 1;
            dsSamplerBindings[i].stageFlags = visibility_to_vk_stage_flags(visibility);
            if (VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER == type && immutableSamplers[i]) {
                hasImmutable[i] = true;
                dsSamplerBindings[i].pImmutableSamplers = immutableSamplers[i]->samplerPtr();
            } else {
                hasImmutable[i] = false;
                dsSamplerBindings[i].pImmutableSamplers = nullptr;
            }
        }
        *descCountPerSet = skia_rs_ganesh_vk_core_compute_descriptor_count_per_set(
                static_cast<uint32_t>(type),
                hasImmutable.get(),
                numBindings,
                gpu->vkCaps().ycbcrCombinedImageSamplerDescriptorCount());

        VkDescriptorSetLayoutCreateInfo dsSamplerLayoutCreateInfo{};
        dsSamplerLayoutCreateInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
        dsSamplerLayoutCreateInfo.pNext = nullptr;
        dsSamplerLayoutCreateInfo.flags = 0;
        dsSamplerLayoutCreateInfo.bindingCount = numBindings;
        dsSamplerLayoutCreateInfo.pBindings = numBindings ? dsSamplerBindings.get() : nullptr;

#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
        __lsan::ScopedDisabler lsanDisabler;
#endif
        VkResult result;
        GR_VK_CALL_RESULT(
                gpu,
                result,
                CreateDescriptorSetLayout(
                        gpu->device(), &dsSamplerLayoutCreateInfo, nullptr, descSetLayout));
        if (result != VK_SUCCESS) {
            return false;
        }
    } else if (type == VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER) {
        SkASSERT(1 == visibilities.size());
        VkDescriptorSetLayoutBinding dsUniBinding{};
        dsUniBinding.binding = GrVkUniformHandler::kUniformBinding;
        dsUniBinding.descriptorType = VK_DESCRIPTOR_TYPE_UNIFORM_BUFFER;
        dsUniBinding.descriptorCount = 1;
        dsUniBinding.stageFlags = visibility_to_vk_stage_flags(visibilities[0]);
        dsUniBinding.pImmutableSamplers = nullptr;

        VkDescriptorSetLayoutCreateInfo uniformLayoutCreateInfo{};
        uniformLayoutCreateInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
        uniformLayoutCreateInfo.pNext = nullptr;
        uniformLayoutCreateInfo.flags = 0;
        uniformLayoutCreateInfo.bindingCount = 1;
        uniformLayoutCreateInfo.pBindings = &dsUniBinding;

#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
        __lsan::ScopedDisabler lsanDisabler;
#endif
        VkResult result;
        GR_VK_CALL_RESULT(
                gpu,
                result,
                CreateDescriptorSetLayout(
                        gpu->device(), &uniformLayoutCreateInfo, nullptr, descSetLayout));
        if (result != VK_SUCCESS) {
            return false;
        }
        *descCountPerSet = skia_rs_ganesh_vk_core_compute_descriptor_count_per_set(
                static_cast<uint32_t>(type), nullptr, 0, 0);
    } else {
        SkASSERT(type == VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT);
        SkASSERT(1 == visibilities.size());
        SkASSERT(visibilities[0] == kFragment_GrShaderFlag);

        VkDescriptorSetLayoutBinding dsInpuBinding{};
        dsInpuBinding.binding = 0;
        dsInpuBinding.descriptorType = VK_DESCRIPTOR_TYPE_INPUT_ATTACHMENT;
        dsInpuBinding.descriptorCount = 1;
        dsInpuBinding.stageFlags = visibility_to_vk_stage_flags(visibilities[0]);
        dsInpuBinding.pImmutableSamplers = nullptr;

        VkDescriptorSetLayoutCreateInfo inputLayoutCreateInfo{};
        inputLayoutCreateInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
        inputLayoutCreateInfo.pNext = nullptr;
        inputLayoutCreateInfo.flags = 0;
        inputLayoutCreateInfo.bindingCount = 1;
        inputLayoutCreateInfo.pBindings = &dsInpuBinding;

#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
        __lsan::ScopedDisabler lsanDisabler;
#endif
        VkResult result;
        GR_VK_CALL_RESULT(
                gpu,
                result,
                CreateDescriptorSetLayout(
                        gpu->device(), &inputLayoutCreateInfo, nullptr, descSetLayout));
        if (result != VK_SUCCESS) {
            return false;
        }
        *descCountPerSet = skia_rs_ganesh_vk_core_compute_descriptor_count_per_set(
                static_cast<uint32_t>(type), nullptr, 0, 0);
    }
    return true;
}

GrVkDescriptorSetManager* GrVkDescriptorSetManager::Create(
        GrVkGpu* gpu,
        VkDescriptorType type,
        const TArray<uint32_t>& visibilities,
        const TArray<const GrVkSampler*>& immutableSamplers) {
#ifdef SK_DEBUG
    if (type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER) {
        SkASSERT(visibilities.size() == immutableSamplers.size());
    } else {
        SkASSERT(immutableSamplers.empty());
    }
#endif

    VkDescriptorSetLayout descSetLayout;
    uint32_t descCountPerSet;
    if (!get_layout_and_desc_count(
                gpu, type, visibilities, immutableSamplers, &descSetLayout, &descCountPerSet)) {
        return nullptr;
    }
    return new GrVkDescriptorSetManager(
            gpu, type, descSetLayout, descCountPerSet, visibilities, immutableSamplers);
}

GrVkDescriptorSetManager::GrVkDescriptorSetManager(
        GrVkGpu* /*gpu*/,
        VkDescriptorType type,
        VkDescriptorSetLayout descSetLayout,
        uint32_t descCountPerSet,
        const TArray<uint32_t>& visibilities,
        const TArray<const GrVkSampler*>& immutableSamplers)
        : fPoolManager(descSetLayout, type, descCountPerSet) {
    for (int i = 0; i < visibilities.size(); ++i) {
        fBindingVisibilities.push_back(visibilities[i]);
    }
    for (int i = 0; i < immutableSamplers.size(); ++i) {
        const GrVkSampler* sampler = immutableSamplers[i];
        if (sampler) {
            sampler->ref();
        }
        fImmutableSamplers.push_back(sampler);
    }
}

GrVkDescriptorSetManager::~GrVkDescriptorSetManager() = default;

const GrVkDescriptorSet* GrVkDescriptorSetManager::getDescriptorSet(GrVkGpu* gpu,
                                                                    const Handle& handle) {
    const GrVkDescriptorSet* ds = nullptr;
    int count = fFreeSets.size();
    if (count > 0) {
        ds = fFreeSets[count - 1];
        fFreeSets.removeShuffle(count - 1);
    } else {
        VkDescriptorSet vkDS;
        if (!fPoolManager.getNewDescriptorSet(gpu, &vkDS)) {
            return nullptr;
        }
        ds = new GrVkDescriptorSet(gpu, vkDS, fPoolManager.fPool, handle);
    }
    SkASSERT(ds);
    return ds;
}

void GrVkDescriptorSetManager::recycleDescriptorSet(const GrVkDescriptorSet* descSet) {
    SkASSERT(descSet);
    fFreeSets.push_back(descSet);
}

void GrVkDescriptorSetManager::release(GrVkGpu* gpu) {
    fPoolManager.freeGPUResources(gpu);
    for (int i = 0; i < fFreeSets.size(); ++i) {
        fFreeSets[i]->unref();
    }
    fFreeSets.clear();
    for (int i = 0; i < fImmutableSamplers.size(); ++i) {
        if (fImmutableSamplers[i]) {
            fImmutableSamplers[i]->unref();
        }
    }
    fImmutableSamplers.clear();
}

bool GrVkDescriptorSetManager::isCompatible(VkDescriptorType type,
                                            const GrVkUniformHandler* uniHandler) const {
    SkASSERT(uniHandler);
    if (type != fPoolManager.fDescType) {
        return false;
    }
    SkASSERT(type == VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER);

    int reqCount = uniHandler->numSamplers();
    STArray<4, uint32_t> reqVis;
    STArray<4, size_t> reqSamplers;
    reqVis.reserve_exact(reqCount);
    reqSamplers.reserve_exact(reqCount);
    for (int i = 0; i < reqCount; ++i) {
        reqVis.push_back(uniHandler->samplerVisibility(i));
        reqSamplers.push_back(reinterpret_cast<size_t>(uniHandler->immutableSampler(i)));
    }

    STArray<4, size_t> mgrSamplers;
    mgrSamplers.reserve_exact(fImmutableSamplers.size());
    for (int i = 0; i < fImmutableSamplers.size(); ++i) {
        mgrSamplers.push_back(reinterpret_cast<size_t>(fImmutableSamplers[i]));
    }

    return skia_rs_ganesh_vk_core_descriptor_manager_is_compatible(
            static_cast<uint32_t>(fPoolManager.fDescType),
            static_cast<uint32_t>(type),
            fBindingVisibilities.data(),
            mgrSamplers.data(),
            fBindingVisibilities.size(),
            reqVis.data(),
            reqSamplers.data(),
            reqCount);
}

bool GrVkDescriptorSetManager::isZeroSampler() const {
    return skia_rs_ganesh_vk_core_descriptor_manager_is_zero_sampler(
            static_cast<uint32_t>(fPoolManager.fDescType), fBindingVisibilities.size());
}

GrVkDescriptorSetManager::DescriptorPoolManager::DescriptorPoolManager(
        VkDescriptorSetLayout layout, VkDescriptorType type, uint32_t descCountPerSet)
        : fDescLayout(layout)
        , fDescType(type)
        , fDescCountPerSet(descCountPerSet)
        , fMaxDescriptors(kStartNumDescriptors)
        , fCurrentDescriptorCount(0) {}

GrVkDescriptorSetManager::DescriptorPoolManager::~DescriptorPoolManager() {
    SkASSERT(!fDescLayout);
    SkASSERT(!fPool);
}

bool GrVkDescriptorSetManager::DescriptorPoolManager::getNewPool(GrVkGpu* gpu) {
    if (fPool) {
        fPool.reset();
        uint32_t newPoolSize = fMaxDescriptors + ((fMaxDescriptors + 1) >> 1);
        fMaxDescriptors = (newPoolSize < kMaxDescriptors) ? newPoolSize : kMaxDescriptors;
    }
    fPool.reset(
            gpu->resourceProvider().findOrCreateCompatibleDescriptorPool(fDescType, fMaxDescriptors));
    return SkToBool(fPool);
}

bool GrVkDescriptorSetManager::DescriptorPoolManager::getNewDescriptorSet(GrVkGpu* gpu,
                                                                          VkDescriptorSet* ds) {
    FfiDescriptorAllocStep step = skia_rs_ganesh_vk_core_advance_descriptor_pool_count(
            fMaxDescriptors, fCurrentDescriptorCount, fDescCountPerSet, SkToBool(fPool));
    if (!step.can_allocate) {
        return false;
    }
    if (step.needs_new_pool) {
        fPool.reset();
        fMaxDescriptors = step.next_max_descriptors;
        fPool.reset(gpu->resourceProvider().findOrCreateCompatibleDescriptorPool(
                fDescType, fMaxDescriptors));
        if (!fPool) {
            return false;
        }
    }
    fCurrentDescriptorCount = step.next_current_count;

    VkDescriptorSetAllocateInfo dsAllocateInfo{};
    dsAllocateInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_ALLOCATE_INFO;
    dsAllocateInfo.pNext = nullptr;
    dsAllocateInfo.descriptorPool = fPool->descPool();
    dsAllocateInfo.descriptorSetCount = 1;
    dsAllocateInfo.pSetLayouts = &fDescLayout;
    VkResult result;
    GR_VK_CALL_RESULT(
            gpu, result, AllocateDescriptorSets(gpu->device(), &dsAllocateInfo, ds));
    if (result != VK_SUCCESS) {
        if (skia_rs_ganesh_vk_core_should_leak_descriptor_pool_on_error(
                    gpu->vkCaps().mustLeakDescriptorPoolOnError(), static_cast<int32_t>(result))) {
            fPool->markLeaked();
            fPool.reset();
        }
        return false;
    }
    return true;
}

void GrVkDescriptorSetManager::DescriptorPoolManager::freeGPUResources(GrVkGpu* gpu) {
    if (fDescLayout) {
        GR_VK_CALL(gpu->vkInterface(),
                   DestroyDescriptorSetLayout(gpu->device(), fDescLayout, nullptr));
        fDescLayout = VK_NULL_HANDLE;
    }
    fPool.reset();
}
