/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for Graphite Vulkan Caps, Utils, TextureInfo, BackendTexture,
// BackendSemaphore with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/core/SkContext.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/BackendSemaphore.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/vk/VulkanGraphiteContext.h"
#include "include/gpu/graphite/vk/VulkanGraphiteTypes.h"
#include "include/gpu/vk/VulkanBackendContext.h"
#include "include/gpu/vk/VulkanExtensions.h"
#include "include/gpu/vk/VulkanMutableTextureState.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "include/private/gpu/vk/SkiaVulkan.h"
#include "src/core/SkContextPriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/SwizzlePriv.h"
#include "src/gpu/graphite/BackendSemaphorePriv.h"
#include "src/gpu/graphite/BackendTexturePriv.h"
#include "src/gpu/graphite/ComputePipelineDesc.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/GraphiteResourceKey.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanQueueManager.h"
#include "src/gpu/graphite/vk/VulkanRenderPass.h"
#include "src/gpu/graphite/vk/VulkanResourceProvider.h"
#include "src/gpu/graphite/vk/VulkanSampler.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanYcbcrConversion.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/sksl/SkSLUtil.h"
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_graphite_vk_core.h"

#ifdef SK_BUILD_FOR_ANDROID
#include <sys/system_properties.h>
#endif

#include <algorithm>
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

VulkanTextureInfoData to_rs_tex_info(const skgpu::graphite::VulkanTextureInfo& info) {
    return {static_cast<uint8_t>(info.fSampleCount),
            info.fMipmapped == skgpu::Mipmapped::kYes,
            static_cast<uint32_t>(info.fFlags),
            static_cast<uint32_t>(info.fFormat),
            static_cast<uint32_t>(info.fImageTiling),
            static_cast<uint32_t>(info.fImageUsageFlags),
            static_cast<uint32_t>(info.fSharingMode),
            static_cast<uint32_t>(info.fAspectMask),
            to_rs_ycbcr(info.fYcbcrConversionInfo)};
}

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

skgpu::UniqueKey::Domain get_vk_pipeline_domain() {
    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    return kDomain;
}

template <typename EnabledFeaturesT>
EnabledFeaturesData to_rs_features(const EnabledFeaturesT& f) {
    return {f.fDualSrcBlend, f.fOcclusionQueryPrecise, f.fProtectedMemory,
            f.fSamplerYcbcrConversion, f.fDeviceFault, f.fAdvancedBlendModes,
            f.fCoherentAdvancedBlendModes, f.fRasterizationOrderColorAttachmentAccess,
            f.fExtendedDynamicState, f.fExtendedDynamicState2, f.fVertexInputDynamicState,
            f.fGraphicsPipelineLibrary, f.fMultisampledRenderToSingleSampled, f.fHostImageCopy,
            f.fFrameBoundary, f.fPipelineCreationCacheControl, f.fPipelineProtectedAccess,
            f.fSubgroupSizeControl, f.fShaderMaximalReconvergence,
            f.fFormatRGBA10x6WithoutYCbCrSampler};
}

int get_android_api_version() {
#if defined(SK_BUILD_FOR_ANDROID)
    char str[PROP_VALUE_MAX];
    int len = __system_property_get("ro.build.version.sdk", str);
    return len == 0 ? 0 : atoi(str);
#else
    return 0;
#endif
}

}  // namespace

// ============================================================================
// SkContexts::MakeGraphite & ContextFactory::MakeVulkan
// ============================================================================

namespace SkContexts {

std::unique_ptr<SkContext> MakeGraphite(const skgpu::VulkanBackendContext& vkContext,
                                        const SkContextOptions& contextOptions,
                                        const skgpu::graphite::ContextOptions& graphiteOptions) {
    auto context = skgpu::graphite::ContextFactory::MakeVulkan(vkContext, graphiteOptions);
    if (!context) { return nullptr; }
    return SkContextCtorAccessor::MakeContext(
            contextOptions, skgpu::graphite::ContextPriv::AsGPUContext(std::move(context)));
}

}  // namespace SkContexts

namespace skgpu::graphite::ContextFactory {

std::unique_ptr<Context> MakeVulkan(const VulkanBackendContext& backendContext,
                                    const ContextOptions& options) {
    sk_sp<SharedContext> sharedContext = VulkanSharedContext::Make(backendContext, options);
    if (!sharedContext) { return nullptr; }
    std::unique_ptr<QueueManager> queueManager(
            new VulkanQueueManager(backendContext.fQueue, sharedContext.get()));
    if (!queueManager) { return nullptr; }
    return ContextCtorAccessor::MakeContext(
            std::move(sharedContext), std::move(queueManager), options);
}

}  // namespace skgpu::graphite::ContextFactory

// ============================================================================
// VulkanGraphiteUtils
// ============================================================================

namespace skgpu::graphite {

VkShaderModule CreateVulkanShaderModule(const VulkanSharedContext* context,
                                        const SkSL::NativeShader& spirv,
                                        VkShaderStageFlagBits) {
    TRACE_EVENT0("skia.shaders", "InstallVkShaderModule");
    uint64_t mod = 0;
    if (!skia_rs_graphite_vk_core_create_shader_module(
                GrVkCtx(context), spirv.fBinary.data(), spirv.fBinary.size(), &mod)) {
        SKIA_LOG_E("Failed to create VkShaderModule");
        return VK_NULL_HANDLE;
    }
    return u64_to_vk<VkShaderModule>(mod);
}

std::optional<VkImageMemoryBarrier> CreateVulkanImageMemoryBarrier(
        const VulkanSharedContext& sharedContext,
        VkImage image,
        const VulkanTextureInfo& textureInfo,
        VkImageLayout currentLayout,
        uint32_t currentQueueIndex,
        VkImageLayout newLayout,
        VkAccessFlags dstAccessMask,
        uint32_t newQueueFamilyIndex) {
    ImageMemoryBarrierPlan plan{};
    skia_rs_graphite_vk_core_plan_image_memory_barrier(
            sharedContext.queueIndex(),
            static_cast<uint32_t>(textureInfo.fSharingMode),
            static_cast<uint32_t>(textureInfo.fImageUsageFlags),
            static_cast<uint32_t>(textureInfo.fAspectMask),
            static_cast<uint32_t>(currentLayout),
            currentQueueIndex,
            static_cast<uint32_t>(newLayout),
            static_cast<uint32_t>(dstAccessMask),
            newQueueFamilyIndex,
            &plan);
    if (!plan.needed) { return std::nullopt; }
    return VkImageMemoryBarrier{
            VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER, nullptr, plan.src_access_mask,
            plan.dst_access_mask, static_cast<VkImageLayout>(plan.old_layout),
            static_cast<VkImageLayout>(plan.new_layout), plan.src_queue_family_index,
            plan.dst_queue_family_index, image,
            {plan.aspect_mask, plan.base_mip_level, plan.level_count,
             plan.base_array_layer, plan.layer_count}};
}

VkPipelineStageFlags VkImageLayoutToPipelineSrcStageFlags(const VkImageLayout layout,
                                                          const VulkanCaps& caps) {
    return skia_rs_graphite_vk_core_image_layout_to_src_stage(
            static_cast<uint32_t>(layout), static_cast<uint32_t>(caps.shaderReadOnlySrcStageMask()));
}

VkAccessFlags VkImageLayoutToSrcAccessMask(const VkImageLayout layout,
                                           VkImageUsageFlags usageFlags) {
    return skia_rs_graphite_vk_core_image_layout_to_src_access(
            static_cast<uint32_t>(layout), static_cast<uint32_t>(usageFlags));
}

void DescriptorDataToVkDescSetLayout(const VulkanSharedContext* ctxt,
                                     const SkSpan<const DescriptorData>& requestedDescriptors,
                                     VkDescriptorSetLayout* outLayout) {
    constexpr int32_t kInline = 16;
    skia_private::STArray<kInline, DescriptorDataInput> inputs;
    skia_private::STArray<kInline, uint64_t> immSamplers;
    inputs.reserve_exact(requestedDescriptors.size());
    immSamplers.reserve_exact(requestedDescriptors.size());
    for (const DescriptorData& d : requestedDescriptors) {
        inputs.push_back({static_cast<uint8_t>(d.fType),
                          static_cast<uint8_t>(d.fPipelineStageFlags.value()),
                          d.fCount, d.fBindingIndex});
        immSamplers.push_back(d.fImmutableSampler
                ? vk_to_u64(static_cast<const VulkanSampler*>(d.fImmutableSampler)->vkSampler())
                : 0);
    }
    uint64_t rawLayout = 0;
    if (!skia_rs_graphite_vk_core_create_descriptor_set_layout(
                GrVkCtx(ctxt), inputs.data(), immSamplers.data(), inputs.size(), &rawLayout)) {
        SkDebugf("Failed to create VkDescriptorSetLayout\n");
        return;
    }
    *outLayout = u64_to_vk<VkDescriptorSetLayout>(rawLayout);
}

VkDescriptorType DsTypeEnumToVkDs(DescriptorType type) {
    return static_cast<VkDescriptorType>(
            skia_rs_graphite_vk_core_ds_type_to_vk_ds(static_cast<uint8_t>(type)));
}

TextureFormat VkFormatToTextureFormat(VkFormat format) {
    return static_cast<TextureFormat>(
            skia_rs_graphite_vk_core_vk_format_to_texture_format(static_cast<uint32_t>(format)));
}

VkFormat TextureFormatToVkFormat(TextureFormat format) {
    return static_cast<VkFormat>(
            skia_rs_graphite_vk_core_texture_format_to_vk_format(static_cast<uint8_t>(format)));
}

VkImageAspectFlags GetVkImageAspectFlags(TextureFormat format) {
    return static_cast<VkImageAspectFlags>(
            skia_rs_graphite_vk_core_get_vk_image_aspect_flags(static_cast<uint8_t>(format)));
}

VkShaderStageFlags PipelineStageFlagsToVkShaderStageFlags(
        SkEnumBitMask<PipelineStageFlags> stageFlags) {
    return static_cast<VkShaderStageFlags>(
            skia_rs_graphite_vk_core_pipeline_stage_to_vk_shader_stage(
                    static_cast<uint8_t>(stageFlags.value())));
}

VkPipelineStageFlags PipelineStageFlagsToVkPipelineStageFlags(
        SkEnumBitMask<PipelineStageFlags> stageFlags) {
    return static_cast<VkPipelineStageFlags>(
            skia_rs_graphite_vk_core_pipeline_stage_to_vk_pipeline_stage(
                    static_cast<uint8_t>(stageFlags.value())));
}

bool RenderPassDescWillLoadMSAAFromResolve(const RenderPassDesc& renderPassDesc) {
    RenderPassCoreDesc rp = to_rs_rp(renderPassDesc);
    return skia_rs_graphite_vk_core_rp_will_load_msaa_from_resolve(&rp);
}

bool RenderPassDescWillImplicitlyLoadMSAA(const RenderPassDesc& renderPassDesc) {
    RenderPassCoreDesc rp = to_rs_rp(renderPassDesc);
    return skia_rs_graphite_vk_core_rp_will_implicitly_load_msaa(&rp);
}

RenderPassDesc MakePipelineCompatibleRenderPass(const RenderPassDesc& renderPassDesc) {
    RenderPassCoreDesc in = to_rs_rp(renderPassDesc), out{};
    skia_rs_graphite_vk_core_make_pipeline_compatible_rp(&in, &out);
    RenderPassDesc compatible = renderPassDesc;
    compatible.fColorAttachment = from_rs_att(out.color);
    compatible.fColorResolveAttachment = from_rs_att(out.resolve);
    compatible.fDepthStencilAttachment = from_rs_att(out.depth_stencil);
    return compatible;
}

// ============================================================================
// VulkanTextureInfo / BackendSemaphore / BackendTexture
// ============================================================================

SkString VulkanTextureInfo::toBackendString() const {
    VulkanTextureInfoData rsInfo = to_rs_tex_info(*this);
    size_t len = skia_rs_graphite_vk_core_texture_info_to_backend_string(&rsInfo, nullptr, 0);
    SkString out(len);
    if (len > 0) {
        skia_rs_graphite_vk_core_texture_info_to_backend_string(
                &rsInfo, reinterpret_cast<uint8_t*>(out.data()), len);
    }
    return out;
}

TextureFormat VulkanTextureInfo::viewFormat() const {
    VulkanTextureInfoData rsInfo = to_rs_tex_info(*this);
    return static_cast<TextureFormat>(skia_rs_graphite_vk_core_texture_info_view_format(&rsInfo));
}

bool VulkanTextureInfo::isCompatible(const TextureInfo& that, bool requireExact) const {
    VulkanTextureInfoData lhs = to_rs_tex_info(*this);
    VulkanTextureInfoData rhs = to_rs_tex_info(TextureInfoPriv::Get<VulkanTextureInfo>(that));
    return skia_rs_graphite_vk_core_texture_info_is_compatible(&lhs, &rhs, requireExact);
}

namespace TextureInfos {
TextureInfo MakeVulkan(const VulkanTextureInfo& vkInfo) { return TextureInfoPriv::Make(vkInfo); }
bool GetVulkanTextureInfo(const TextureInfo& info, VulkanTextureInfo* out) {
    return TextureInfoPriv::Copy(info, out);
}
}  // namespace TextureInfos

class VulkanBackendSemaphoreData final : public BackendSemaphoreData {
public:
    VulkanBackendSemaphoreData(VkSemaphore sem) : fVkSemaphore(sem) {}
#if defined(SK_DEBUG)
    skgpu::BackendApi type() const override { return skgpu::BackendApi::kVulkan; }
#endif
    VkSemaphore semaphore() const { return fVkSemaphore; }
private:
    VkSemaphore fVkSemaphore;
    void copyTo(AnyBackendSemaphoreData& dst) const override {
        dst.emplace<VulkanBackendSemaphoreData>(fVkSemaphore);
    }
};

namespace BackendSemaphores {
BackendSemaphore MakeVulkan(VkSemaphore sem) {
    return BackendSemaphorePriv::Make(skgpu::BackendApi::kVulkan, VulkanBackendSemaphoreData(sem));
}
VkSemaphore GetVkSemaphore(const BackendSemaphore& sem) {
    if (!skia_rs_graphite_vk_core_is_valid_vulkan_backend(
                sem.isValid(), static_cast<uint32_t>(sem.backend()))) {
        return VK_NULL_HANDLE;
    }
    return static_cast<const VulkanBackendSemaphoreData*>(BackendSemaphorePriv::GetData(sem))
            ->semaphore();
}
}  // namespace BackendSemaphores

class VulkanBackendTextureData final : public BackendTextureData {
public:
    VulkanBackendTextureData(VulkanAlloc alloc, sk_sp<skgpu::MutableTextureState> mts, VkImage img)
            : fMemoryAlloc(alloc), fMutableState(mts), fVkImage(img) {}
#if defined(SK_DEBUG)
    skgpu::BackendApi type() const override { return skgpu::BackendApi::kVulkan; }
#endif
    VkImage image() const { return fVkImage; }
    VulkanAlloc memoryAllocator() const { return fMemoryAlloc; }
    sk_sp<skgpu::MutableTextureState> mutableState() const { return fMutableState; }
private:
    VulkanAlloc fMemoryAlloc;
    sk_sp<skgpu::MutableTextureState> fMutableState;
    VkImage fVkImage;
    void copyTo(AnyBackendTextureData& dst) const override {
        dst.emplace<VulkanBackendTextureData>(fMemoryAlloc, fMutableState, fVkImage);
    }
    bool equal(const BackendTextureData* that) const override {
        if (auto* o = static_cast<const VulkanBackendTextureData*>(that)) {
            return skia_rs_graphite_vk_core_backend_texture_handles_equal(
                    vk_to_u64(fVkImage), vk_to_u64(o->fVkImage));
        }
        return false;
    }
};

static const VulkanBackendTextureData* cast_tex_data(const BackendTexture& tex) {
    return static_cast<const VulkanBackendTextureData*>(BackendTexturePriv::GetData(tex));
}

namespace BackendTextures {
BackendTexture MakeVulkan(SkISize dimensions,
                          const VulkanTextureInfo& info,
                          VkImageLayout layout,
                          uint32_t queueFamilyIndex,
                          VkImage image,
                          VulkanAlloc alloc) {
    return BackendTexturePriv::Make(
            dimensions,
            TextureInfos::MakeVulkan(info),
            VulkanBackendTextureData(
                    alloc,
                    sk_make_sp<skgpu::MutableTextureState>(
                            skgpu::MutableTextureStates::MakeVulkan(layout, queueFamilyIndex)),
                    image));
}

static bool valid_vk(const BackendTexture& t) {
    return skia_rs_graphite_vk_core_is_valid_vulkan_backend(
            t.isValid(), static_cast<uint32_t>(t.backend()));
}
VkImage GetVkImage(const BackendTexture& t) {
    return valid_vk(t) ? cast_tex_data(t)->image() : VK_NULL_HANDLE;
}
VkImageLayout GetVkImageLayout(const BackendTexture& t) {
    return valid_vk(t) ? skgpu::MutableTextureStates::GetVkImageLayout(
                                 cast_tex_data(t)->mutableState().get())
                       : VK_IMAGE_LAYOUT_UNDEFINED;
}
uint32_t GetVkQueueFamilyIndex(const BackendTexture& t) {
    return valid_vk(t) ? skgpu::MutableTextureStates::GetVkQueueFamilyIndex(
                                 cast_tex_data(t)->mutableState().get())
                       : 0;
}
VulkanAlloc GetMemoryAlloc(const BackendTexture& t) {
    return valid_vk(t) ? cast_tex_data(t)->memoryAllocator() : VulkanAlloc{};
}
sk_sp<skgpu::MutableTextureState> GetMutableState(const BackendTexture& t) {
    return valid_vk(t) ? cast_tex_data(t)->mutableState() : sk_sp<skgpu::MutableTextureState>{};
}
void SetMutableState(BackendTexture* t, const skgpu::MutableTextureState& newState) {
    if (t && valid_vk(*t)) {
        static_cast<VulkanBackendTextureData*>(BackendTexturePriv::GetData(t))
                ->mutableState()->set(newState);
    }
}
}  // namespace BackendTextures

// ============================================================================
// VulkanCaps
// ============================================================================

VulkanCaps::VulkanCaps(const ContextOptions& contextOptions,
                       const skgpu::VulkanInterface* vkInterface,
                       VkPhysicalDevice physDev,
                       uint32_t physicalDeviceVersion,
                       const VkPhysicalDeviceFeatures2* features,
                       const skgpu::VulkanExtensions* extensions,
                       Protected isProtected)
        : Caps() {
    this->init(contextOptions, vkInterface, physDev, physicalDeviceVersion,
               features, extensions, isProtected);
}

VulkanCaps::~VulkanCaps() {}

void VulkanCaps::init(const ContextOptions& contextOptions,
                      const skgpu::VulkanInterface* vkInterface,
                      VkPhysicalDevice physDev,
                      uint32_t physicalDeviceVersion,
                      const VkPhysicalDeviceFeatures2* features,
                      const skgpu::VulkanExtensions* extensions,
                      Protected isProtected) {
    const EnabledFeatures enabledFeatures =
            this->getEnabledFeatures(features, physicalDeviceVersion);
    PhysicalDeviceProperties deviceProperties;
    this->getProperties(vkInterface, physDev, physicalDeviceVersion,
                        extensions, enabledFeatures, &deviceProperties);
    const VkPhysicalDeviceLimits& limits = deviceProperties.fBase.properties.limits;

#if defined(GPU_TEST_UTILS)
    this->setDeviceName(deviceProperties.fBase.properties.deviceName);
#endif

    fPhysicalDeviceMemoryProperties2 = {};
    fPhysicalDeviceMemoryProperties2.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_PROPERTIES_2;
    VULKAN_CALL(vkInterface,
                GetPhysicalDeviceMemoryProperties2(physDev, &fPhysicalDeviceMemoryProperties2));

    VkPhysicalDeviceMemoryProperties memProps;
    VULKAN_CALL(vkInterface, GetPhysicalDeviceMemoryProperties(physDev, &memProps));
    uint32_t memTypeFlags[VK_MAX_MEMORY_TYPES] = {};
    const uint32_t memTypeCount = std::min<uint32_t>(memProps.memoryTypeCount, VK_MAX_MEMORY_TYPES);
    for (uint32_t i = 0; i < memTypeCount; ++i) {
        memTypeFlags[i] = SK_UNSAFE_TODO(memProps.memoryTypes[i].propertyFlags);
    }

    uint32_t queueFamilyCount = 0;
    VULKAN_CALL(vkInterface,
                GetPhysicalDeviceQueueFamilyProperties(physDev, &queueFamilyCount, nullptr));
    if (queueFamilyCount > 0) {
        skia_private::TArray<VkQueueFamilyProperties> queueProps;
        queueProps.resize_back(queueFamilyCount);
        VULKAN_CALL(vkInterface,
                    GetPhysicalDeviceQueueFamilyProperties(
                            physDev, &queueFamilyCount, queueProps.data()));
        fQueueFamilyTimestampValidBits.reserve(queueFamilyCount);
        for (uint32_t i = 0; i < queueFamilyCount; ++i) {
            fQueueFamilyTimestampValidBits.push_back(queueProps[i].timestampValidBits);
        }
    }

    bool hasAhb = false;
#ifdef SK_BUILD_FOR_ANDROID
    hasAhb = extensions->hasExtension(
                     VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME, 2) &&
             extensions->hasExtension(VK_EXT_QUEUE_FAMILY_FOREIGN_EXTENSION_NAME, 1);
#endif

    PhysicalDeviceCapsInput rsIn{};
    rsIn.vendor_id = deviceProperties.fBase.properties.vendorID;
    rsIn.device_id = deviceProperties.fBase.properties.deviceID;
    rsIn.raw_driver_version = deviceProperties.fBase.properties.driverVersion;
    rsIn.driver_id = static_cast<uint32_t>(deviceProperties.fDriver.driverID);
    rsIn.max_image_dimension_2d = limits.maxImageDimension2D;
    rsIn.min_uniform_buffer_offset_alignment = limits.minUniformBufferOffsetAlignment;
    rsIn.min_storage_buffer_offset_alignment = limits.minStorageBufferOffsetAlignment;
    rsIn.optimal_buffer_copy_row_pitch_alignment = limits.optimalBufferCopyRowPitchAlignment;
    rsIn.max_vertex_output_components = limits.maxVertexOutputComponents;
    rsIn.max_fragment_input_components = limits.maxFragmentInputComponents;
    rsIn.max_vertex_input_attributes = limits.maxVertexInputAttributes;
    rsIn.max_uniform_buffer_range = limits.maxUniformBufferRange;
    rsIn.max_storage_buffer_range = limits.maxStorageBufferRange;
    rsIn.max_draw_indirect_count = limits.maxDrawIndirectCount;
    rsIn.timestamp_period = limits.timestampPeriod;
    rsIn.timestamp_compute_and_graphics = limits.timestampComputeAndGraphics != 0;
    rsIn.gpl_fast_linking = deviceProperties.fGpl.graphicsPipelineLibraryFastLinking != 0;
    rsIn.hic_identical_memory_type_requirements =
            deviceProperties.fHic.identicalMemoryTypeRequirements != 0;
    rsIn.hic_has_shader_read_only_dst_layout = deviceProperties.fHicHasShaderReadOnlyDstLayout;
    rsIn.subgroup_supported_stages = deviceProperties.fSubgroup.supportedStages;
    rsIn.subgroup_supported_operations = deviceProperties.fSubgroup.supportedOperations;
    rsIn.has_ahb_extensions = hasAhb;
    rsIn.is_protected_context = (isProtected == Protected::kYes);
    rsIn.disable_driver_correctness_workarounds =
            contextOptions.fDisableDriverCorrectnessWorkarounds;
#ifdef SK_BUILD_FOR_UNIX
    rsIn.is_unix = true;
#endif
#ifdef SK_BUILD_FOR_WIN
    rsIn.is_windows = true;
#endif
#ifdef SK_BUILD_FOR_ANDROID
    rsIn.is_android = true;
#endif
    rsIn.android_api_version = get_android_api_version();

    EnabledFeaturesData rsFeat = to_rs_features(enabledFeatures);
    VulkanCapsInitOutput out{};
    skia_rs_graphite_vk_core_compute_caps_init(&rsIn, &rsFeat, memTypeFlags, memTypeCount, &out);

    fProtectedSupport = out.protected_support;
    fMaxTextureSize = out.max_texture_size;
    fRequiredUniformBufferAlignment = out.required_uniform_buffer_alignment;
    fRequiredStorageBufferAlignment = out.required_storage_buffer_alignment;
    fRequiredTransferBufferAlignment = out.required_transfer_buffer_alignment;
    fTextureDataRowBytesAlignment = out.texture_data_row_bytes_alignment;
    fMaxVaryings = out.max_varyings;
    fNDCYAxisPointsDown = out.ndc_y_axis_points_down;

    fResourceBindingReqs.fBackendApi = BackendApi::kVulkan;
    fResourceBindingReqs.fStorageBufferLayout = Layout::kStd430;
    fResourceBindingReqs.fUniformBufferLayout = Layout::kStd140;
    fResourceBindingReqs.fSeparateTextureAndSamplerBinding = false;
    fResourceBindingReqs.fUsePushConstantsForIntrinsicConstants = true;
    fResourceBindingReqs.fCombinedUniformBufferBinding = out.combined_uniform_buffer_binding;
    fResourceBindingReqs.fStorageBufferBinding = out.storage_buffer_binding;
    fResourceBindingReqs.fUniformsSetIdx = out.uniforms_set_idx;
    fResourceBindingReqs.fTextureSamplerSetIdx = out.texture_sampler_set_idx;
    fResourceBindingReqs.fInputAttachmentSetIdx = out.input_attachment_set_idx;
    fResourceBindingReqs.fMaxStorageBufferBytes = out.max_storage_buffer_bytes;

    fStorageBufferSupport = out.storage_buffer_support;
    fComputeSupport = out.compute_support;
    fStorageBufferSupportForCompute = out.storage_buffer_support_for_compute;
    fSupportsAHardwareBufferImages = out.supports_ahb_images;
    fBlendEqSupport = static_cast<BlendEquationSupport>(out.blend_eq_support);
    if (out.shader_adv_blend_eq_automatic) {
        fShaderCaps->fAdvBlendEqInteraction =
                SkSL::ShaderCaps::AdvBlendEqInteraction::kAutomatic_AdvBlendEqInteraction;
    }
    fSupportedGpuStats = static_cast<GpuStatsFlags>(out.supported_gpu_stats);
    fUseBasicDynamicState = out.use_basic_dynamic_state;
    fUseVertexInputDynamicState = out.use_vertex_input_dynamic_state;
    fUsePipelineLibraries = out.use_pipeline_libraries;
    fAttachmentSizePolicy = static_cast<AttachmentSizePolicy>(out.attachment_size_policy);
    fMSAARenderToSingleSampledSupport = out.msaa_render_to_single_sampled_support;
    fSupportsHostImageCopy = out.supports_host_image_copy;
    fAvoidMSAA = out.avoid_msaa;

    fShaderCaps->fForceStd430ArrayLayout = out.shader_force_std430_array_layout;
    fShaderCaps->fCannotUseRelaxedPrecisionOnImageSample =
            out.shader_cannot_use_relaxed_precision_on_image_sample;
    fShaderCaps->fDualSourceBlendingSupport = out.shader_dual_source_blending_support;
    fShaderCaps->fSubgroupSupport = out.shader_subgroup_support;
    fShaderCaps->fSubgroupMaximalReconvergence = out.shader_subgroup_maximal_reconvergence;

    fMaxVertexAttributes = out.max_vertex_attributes;
    fMaxUniformBufferRange = out.max_uniform_buffer_range;
    fMaxStorageBufferRange = out.max_storage_buffer_range;
    fSupportsMemorylessAttachments = out.supports_memoryless_attachments;
    fSupportsYcbcrConversion = out.supports_ycbcr_conversion;
    fShouldAlwaysUseDedicatedImageMemory = out.should_always_use_dedicated_image_memory;
    fGpuOnlyBuffersMorePerformant = out.gpu_only_buffers_more_performant;
    fShouldPersistentlyMapCpuToGpuBuffers = out.should_persistently_map_cpu_to_gpu_buffers;
    fSupportsDeviceFaultInfo = out.supports_device_fault_info;
    fSupportsRasterizationOrderColorAttachmentAccess =
            out.supports_rasterization_order_color_attachment_access;
    fIsInputAttachmentReadCoherent = out.is_input_attachment_read_coherent;
    fSupportsFrameBoundary = out.supports_frame_boundary;
    fSupportsPipelineCreationCacheControl = out.supports_pipeline_creation_cache_control;
    fSupportsPipelineProtectedAccess = out.supports_pipeline_protected_access;
    fOcclusionQueryPrecise = out.occlusion_query_precise;
    fMustLoadFullImageForMSAA = out.must_load_full_image_for_msaa;
    fSleepAfterLostDeviceWait = out.sleep_after_lost_device_wait;
    fMustLeakDescriptorPoolOnError = out.must_leak_descriptor_pool_on_error;
    fShaderReadOnlyLayoutSrcStageMask = out.shader_read_only_layout_src_stage_mask;
    fTimestampPeriod = out.timestamp_period;

    this->initFormatTable(vkInterface, physDev, deviceProperties.fBase.properties, enabledFeatures);
    this->finishInitialization(contextOptions);
}

VulkanCaps::EnabledFeatures VulkanCaps::getEnabledFeatures(
        const VkPhysicalDeviceFeatures2* features, uint32_t physicalDeviceVersion) {
    EnabledFeaturesData rs{};
    skia_rs_graphite_vk_core_parse_enabled_features(features, physicalDeviceVersion, &rs);
    EnabledFeatures e;
    e.fDualSrcBlend = rs.dual_src_blend;
    e.fOcclusionQueryPrecise = rs.occlusion_query_precise;
    e.fProtectedMemory = rs.protected_memory;
    e.fSamplerYcbcrConversion = rs.sampler_ycbcr_conversion;
    e.fDeviceFault = rs.device_fault;
    e.fAdvancedBlendModes = rs.advanced_blend_modes;
    e.fCoherentAdvancedBlendModes = rs.coherent_advanced_blend_modes;
    e.fRasterizationOrderColorAttachmentAccess = rs.rasterization_order_color_attachment_access;
    e.fExtendedDynamicState = rs.extended_dynamic_state;
    e.fExtendedDynamicState2 = rs.extended_dynamic_state_2;
    e.fVertexInputDynamicState = rs.vertex_input_dynamic_state;
    e.fGraphicsPipelineLibrary = rs.graphics_pipeline_library;
    e.fMultisampledRenderToSingleSampled = rs.multisampled_render_to_single_sampled;
    e.fHostImageCopy = rs.host_image_copy;
    e.fFrameBoundary = rs.frame_boundary;
    e.fPipelineCreationCacheControl = rs.pipeline_creation_cache_control;
    e.fPipelineProtectedAccess = rs.pipeline_protected_access;
    e.fSubgroupSizeControl = rs.subgroup_size_control;
    e.fShaderMaximalReconvergence = rs.shader_maximal_reconvergence;
    e.fFormatRGBA10x6WithoutYCbCrSampler = rs.format_rgba10x6_without_ycbcr_sampler;
    return e;
}

void VulkanCaps::getProperties(const skgpu::VulkanInterface* vkInterface,
                               VkPhysicalDevice physDev,
                               uint32_t physicalDeviceVersion,
                               const skgpu::VulkanExtensions* extensions,
                               const EnabledFeatures& features,
                               PhysicalDeviceProperties* props) {
    props->fBase = {};
    props->fBase.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2;
    props->fDriver = {};
    props->fDriver.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_DRIVER_PROPERTIES;
    props->fGpl = {};
    props->fGpl.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_PROPERTIES_EXT;
    props->fHic = {};
    props->fHic.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_PROPERTIES;
    VkImageLayout hicDstLayouts[50] = {};
    props->fHic.copyDstLayoutCount = 50;
    props->fHic.pCopyDstLayouts = hicDstLayouts;
    props->fSubgroup = {};
    props->fSubgroup.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_PROPERTIES;
    AddToPNextChain(&props->fBase, &props->fSubgroup);

    if (physicalDeviceVersion >= VK_API_VERSION_1_2 ||
        extensions->hasExtension(VK_KHR_DRIVER_PROPERTIES_EXTENSION_NAME, 1)) {
        AddToPNextChain(&props->fBase, &props->fDriver);
    }
    if (features.fGraphicsPipelineLibrary) { AddToPNextChain(&props->fBase, &props->fGpl); }
    if (features.fHostImageCopy) { AddToPNextChain(&props->fBase, &props->fHic); }

    VULKAN_CALL(vkInterface, GetPhysicalDeviceProperties2(physDev, &props->fBase));

    if (features.fHostImageCopy) {
        SkSpan<const VkImageLayout> dsts(props->fHic.pCopyDstLayouts, props->fHic.copyDstLayoutCount);
        props->fHicHasShaderReadOnlyDstLayout =
                std::find(dsts.begin(), dsts.end(), VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) !=
                dsts.end();
    }
    if (props->fDriver.driverID == 0) {
        bool isWin = false;
#ifdef SK_BUILD_FOR_WIN
        isWin = true;
#endif
        props->fDriver.driverID = static_cast<VkDriverId>(
                skia_rs_graphite_vk_core_fallback_driver_id(
                        props->fBase.properties.vendorID, isWin));
    }
}

void VulkanCaps::applyDriverCorrectnessWorkarounds(const PhysicalDeviceProperties& properties) {
    PhysicalDeviceCapsInput rsIn{};
    rsIn.vendor_id = properties.fBase.properties.vendorID;
    rsIn.device_id = properties.fBase.properties.deviceID;
    rsIn.raw_driver_version = properties.fBase.properties.driverVersion;
    rsIn.driver_id = static_cast<uint32_t>(properties.fDriver.driverID);
    rsIn.max_draw_indirect_count = properties.fBase.properties.limits.maxDrawIndirectCount;
#ifdef SK_BUILD_FOR_WIN
    rsIn.is_windows = true;
#endif
#ifdef SK_BUILD_FOR_ANDROID
    rsIn.is_android = true;
#endif
    rsIn.android_api_version = get_android_api_version();

    EnabledFeaturesData rsFeat{};
    rsFeat.extended_dynamic_state = fUseBasicDynamicState;
    rsFeat.extended_dynamic_state_2 = fUseBasicDynamicState;
    rsFeat.vertex_input_dynamic_state = fUseVertexInputDynamicState;
    rsFeat.multisampled_render_to_single_sampled = fMSAARenderToSingleSampledSupport;

    VulkanCapsInitOutput out{};
    skia_rs_graphite_vk_core_compute_caps_init(&rsIn, &rsFeat, nullptr, 0, &out);
    if (out.should_always_use_dedicated_image_memory) { fShouldAlwaysUseDedicatedImageMemory = true; }
    if (out.sleep_after_lost_device_wait) { fSleepAfterLostDeviceWait = true; }
    if (out.must_load_full_image_for_msaa) { fMustLoadFullImageForMSAA = true; }
    if (out.attachment_size_policy == static_cast<uint8_t>(AttachmentSizePolicy::kExact)) {
        fAttachmentSizePolicy = AttachmentSizePolicy::kExact;
    }
    if (out.avoid_msaa) { fAvoidMSAA = true; }
    if (!out.use_basic_dynamic_state) { fUseBasicDynamicState = false; }
    if (!out.use_vertex_input_dynamic_state) { fUseVertexInputDynamicState = false; }
    if (!out.msaa_render_to_single_sampled_support) { fMSAARenderToSingleSampledSupport = false; }
    if (out.must_leak_descriptor_pool_on_error) { fMustLeakDescriptorPoolOnError = true; }
#if defined(SK_BUILD_FOR_ANDROID)
    if (properties.fBase.properties.vendorID == skgpu::kImagination_VkVendor) {
        fShaderCaps->fSubgroupMaximalReconvergence = false;
    }
#endif
}

void VulkanCaps::initShaderCaps(const EnabledFeatures enabledFeatures,
                                const uint32_t vendorID,
                                const VkPhysicalDeviceSubgroupProperties& subgroupProperties) {
    PhysicalDeviceCapsInput rsIn{};
    rsIn.vendor_id = vendorID;
    rsIn.subgroup_supported_stages = subgroupProperties.supportedStages;
    rsIn.subgroup_supported_operations = subgroupProperties.supportedOperations;
    rsIn.disable_driver_correctness_workarounds = true;
    EnabledFeaturesData rsFeat = to_rs_features(enabledFeatures);
    VulkanCapsInitOutput out{};
    skia_rs_graphite_vk_core_compute_caps_init(&rsIn, &rsFeat, nullptr, 0, &out);
    fShaderCaps->fForceStd430ArrayLayout =
            fStorageBufferSupport && fResourceBindingReqs.fStorageBufferLayout == Layout::kStd430;
    fShaderCaps->fCannotUseRelaxedPrecisionOnImageSample =
            out.shader_cannot_use_relaxed_precision_on_image_sample;
    fShaderCaps->fDualSourceBlendingSupport = out.shader_dual_source_blending_support;
    fShaderCaps->fSubgroupSupport = out.shader_subgroup_support;
    fShaderCaps->fSubgroupMaximalReconvergence = out.shader_subgroup_maximal_reconvergence;
}

void VulkanCaps::initFormatTable(const skgpu::VulkanInterface* interface,
                                 VkPhysicalDevice physDev,
                                 const VkPhysicalDeviceProperties& properties,
                                 const EnabledFeatures& enabledFeatures) {
    FormatSupportPair opt[kTextureFormatCount]{}, lin[kTextureFormatCount]{};
    skia_rs_graphite_vk_core_init_format_table(
            &interface->fFunctions, physDev, this->protectedSupport(), properties.vendorID,
            enabledFeatures.fFormatRGBA10x6WithoutYCbCrSampler, this->supportsHostImageCopy(),
            this->avoidMSAA(), this->msaaRenderToSingleSampledSupport(),
            opt, lin, kTextureFormatCount);
    for (int i = 0; i < kTextureFormatCount; ++i) {
        fFormatSupport[(int)Tiling::kOptimal][i] = {
                static_cast<TextureUsage>(opt[i].usage),
                static_cast<SampleCount>(opt[i].sample_counts)};
        fFormatSupport[(int)Tiling::kLinear][i] = {
                static_cast<TextureUsage>(lin[i].usage),
                static_cast<SampleCount>(lin[i].sample_counts)};
    }
}

std::pair<SkEnumBitMask<TextureUsage>, SkEnumBitMask<SampleCount>> VulkanCaps::getTextureSupport(
        const skgpu::VulkanInterface* interface,
        VkPhysicalDevice physDev,
        TextureFormat format,
        Tiling tiling,
        const VkFormatProperties& props) const {
    FormatSupportPair pair{};
    skia_rs_graphite_vk_core_get_texture_support(
            &interface->fFunctions, physDev, static_cast<uint8_t>(format),
            static_cast<uint8_t>(tiling), props.optimalTilingFeatures, props.linearTilingFeatures,
            this->supportsHostImageCopy(), this->avoidMSAA(),
            this->msaaRenderToSingleSampledSupport(), &pair);
    return {static_cast<TextureUsage>(pair.usage), static_cast<SampleCount>(pair.sample_counts)};
}

std::pair<SkEnumBitMask<TextureUsage>, Tiling> VulkanCaps::getTextureUsage(
        const TextureInfo& info) const {
    VulkanTextureInfoData rsInfo = to_rs_tex_info(TextureInfoPriv::Get<VulkanTextureInfo>(info));
    TextureUsageAndTiling out{};
    skia_rs_graphite_vk_core_get_texture_usage(
            &rsInfo, this->msaaRenderToSingleSampledSupport(), &out);
    return {static_cast<TextureUsage>(out.usage), static_cast<Tiling>(out.tiling)};
}

TextureInfo VulkanCaps::onGetDefaultTextureInfo(SkEnumBitMask<TextureUsage> usage,
                                                TextureFormat format,
                                                SampleCount sampleCount,
                                                Mipmapped mipmapped,
                                                Protected isProtected,
                                                Discardable discardable) const {
    VulkanTextureInfoData rsOut{};
    skia_rs_graphite_vk_core_build_default_texture_info(
            static_cast<uint8_t>(usage.value()), static_cast<uint8_t>(format),
            static_cast<uint8_t>(sampleCount), mipmapped == Mipmapped::kYes,
            isProtected == Protected::kYes, discardable == Discardable::kYes,
            fSupportsMemorylessAttachments, &rsOut);
    VulkanTextureInfo info;
    info.fSampleCount = static_cast<SampleCount>(rsOut.sample_count);
    info.fMipmapped = rsOut.mipmapped ? Mipmapped::kYes : Mipmapped::kNo;
    info.fFlags = rsOut.flags;
    info.fFormat = static_cast<VkFormat>(rsOut.format);
    info.fImageTiling = static_cast<VkImageTiling>(rsOut.image_tiling);
    info.fImageUsageFlags = rsOut.image_usage_flags;
    info.fSharingMode = static_cast<VkSharingMode>(rsOut.sharing_mode);
    info.fAspectMask = rsOut.aspect_mask;
    return TextureInfos::MakeVulkan(info);
}

SkEnumBitMask<SampleCount> VulkanCaps::getSupportedSampleCounts(
        const skgpu::VulkanInterface* interface,
        VkPhysicalDevice physDev,
        VkFormat format,
        VkImageUsageFlags usage) const {
    return static_cast<SampleCount>(skia_rs_graphite_vk_core_get_supported_sample_counts(
            &interface->fFunctions, physDev, static_cast<uint32_t>(format),
            static_cast<uint32_t>(usage), this->avoidMSAA(),
            this->msaaRenderToSingleSampledSupport()));
}

bool VulkanCaps::isEfficientWithHostCopy(const skgpu::VulkanInterface* interface,
                                         VkPhysicalDevice physDev,
                                         VkFormat format) const {
    return skia_rs_graphite_vk_core_is_efficient_with_host_copy(
            &interface->fFunctions, physDev, static_cast<uint32_t>(format),
            this->supportsHostImageCopy());
}

UniqueKey VulkanCaps::makeGraphicsPipelineKey(const GraphicsPipelineDesc& pipelineDesc,
                                              const RenderPassDesc& renderPassDesc) const {
    RenderPassCoreDesc rp = to_rs_rp(renderPassDesc);
    uint32_t words[4] = {};
    skia_rs_graphite_vk_core_encode_graphics_pipeline_key(
            static_cast<uint32_t>(pipelineDesc.renderStepID()),
            pipelineDesc.paintParamsID().asUInt(), &rp, words);
    UniqueKey pipelineKey;
    UniqueKey::Builder builder(&pipelineKey, get_vk_pipeline_domain(), 4, "GraphicsPipeline");
    for (int i = 0; i < 4; ++i) { builder[i] = words[i]; }
    builder.finish();
    return pipelineKey;
}

bool VulkanCaps::extractGraphicsDescs(const UniqueKey& key,
                                      GraphicsPipelineDesc* pipelineDesc,
                                      RenderPassDesc* renderPassDesc,
                                      const RendererProvider*) const {
    ExtractedGraphicsDescs ex{};
    skia_rs_graphite_vk_core_decode_graphics_pipeline_key(
            key.data(), static_cast<uint8_t>(this->getDstReadStrategy()),
            this->avoidMSAA(), this->avoidDepthMode(), &ex);
    *pipelineDesc = GraphicsPipelineDesc(
            static_cast<RenderStep::RenderStepID>(ex.render_step_id),
            UniquePaintParamsID(ex.paint_params_id));
    if (!ex.valid) { *renderPassDesc = {}; return false; }
    *renderPassDesc = {};
    renderPassDesc->fColorAttachment = from_rs_att(ex.render_pass.color);
    renderPassDesc->fColorResolveAttachment = from_rs_att(ex.render_pass.resolve);
    renderPassDesc->fDepthStencilAttachment = from_rs_att(ex.render_pass.depth_stencil);
    renderPassDesc->fSampleCount = static_cast<SampleCount>(ex.render_pass.sample_count);
    renderPassDesc->fWriteSwizzle =
            skgpu::SwizzleCtorAccessor::Make(ex.render_pass.write_swizzle_key);
    renderPassDesc->fDstReadStrategy =
            static_cast<DstReadStrategy>(ex.render_pass.dst_read_strategy);
    return true;
}

UniqueKey VulkanCaps::makeComputePipelineKey(const ComputePipelineDesc& pipelineDesc) const {
    UniqueKey pipelineKey;
    static const skgpu::UniqueKey::Domain kDomain = UniqueKey::GenerateDomain();
    UniqueKey::Builder builder(&pipelineKey, kDomain, 1, "ComputePipeline");
    builder[0] = pipelineDesc.computeStep()->uniqueID();
    builder.finish();
    return pipelineKey;
}

void VulkanCaps::buildKeyForTexture(SkISize dimensions,
                                    const TextureInfo& info,
                                    ResourceType type,
                                    GraphiteResourceKey* key) const {
    VulkanTextureInfoData rsInfo = to_rs_tex_info(TextureInfoPriv::Get<VulkanTextureInfo>(info));
    VkTextureResourceKeyWords encoded{};
    skia_rs_graphite_vk_core_build_texture_resource_key(
            dimensions.width(), dimensions.height(), &rsInfo, &encoded);
    GraphiteResourceKey::Builder builder(key, type, encoded.count);
    for (uint16_t i = 0; i < encoded.count; ++i) { builder[i] = encoded.words[i]; }
}

DstReadStrategy VulkanCaps::getDstReadStrategy() const {
    return static_cast<DstReadStrategy>(skia_rs_graphite_vk_core_get_dst_read_strategy());
}

ImmutableSamplerInfo VulkanCaps::getImmutableSamplerInfo(const TextureInfo& textureInfo) const {
    VulkanTextureInfoData rsInfo =
            to_rs_tex_info(TextureInfoPriv::Get<VulkanTextureInfo>(textureInfo));
    ImmutableSamplerInfoData out{};
    skia_rs_graphite_vk_core_get_immutable_sampler_info(&rsInfo, &out);
    return {out.non_format_ycbcr_conversion_info, out.format};
}

std::string VulkanCaps::toString(const ImmutableSamplerInfo& immutableSamplerInfo) const {
    return VulkanYcbcrConversion::InfoToString(
            VulkanYcbcrConversion::FromImmutableSamplerInfo(immutableSamplerInfo));
}

}  // namespace skgpu::graphite
