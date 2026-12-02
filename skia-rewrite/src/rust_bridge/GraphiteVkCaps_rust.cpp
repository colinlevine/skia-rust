/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.25 C++/Rust FFI bridge (Graphite Vulkan Caps, Utils, TextureInfo,
// BackendTexture, BackendSemaphore):
// Replaces 5 C++ files under `src/gpu/graphite/vk/`:
//   VulkanCaps.cpp
//   VulkanGraphiteUtils.cpp
//   VulkanTextureInfo.cpp
//   VulkanBackendTexture.cpp
//   VulkanBackendSemaphore.cpp

#include "include/core/SkContext.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/ShaderErrorHandler.h"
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
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkMath.h"
#include "include/private/SkTArray.h"
#include "include/private/gpu/vk/SkiaVulkan.h"
#include "src/core/SkContextPriv.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/SwizzlePriv.h"
#include "src/gpu/graphite/BackendSemaphorePriv.h"
#include "src/gpu/graphite/BackendTexturePriv.h"
#include "src/gpu/graphite/ComputePipelineDesc.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/GraphiteResourceKey.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanGraphicsPipeline.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanQueueManager.h"
#include "src/gpu/graphite/vk/VulkanRenderPass.h"
#include "src/gpu/graphite/vk/VulkanResourceProvider.h"
#include "src/gpu/graphite/vk/VulkanSampler.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanYcbcrConversion.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"

#ifdef SK_BUILD_FOR_ANDROID
#include <sys/system_properties.h>
#endif

#include <algorithm>
#include <cstdint>
#include <string>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kUnsupported) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kRGBA8) == 19);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kExternal) == 46);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kD32F_S8) == 51);
static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kLoad) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kClear) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::LoadOp::kDiscard) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::StoreOp::kStore) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::StoreOp::kDiscard) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::DescriptorType::kUniformBuffer) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::DescriptorType::kStorageTexture) == 8);
static_assert(static_cast<uint8_t>(skgpu::graphite::Tiling::kOptimal) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Tiling::kLinear) == 1);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kVulkan) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::DstReadStrategy::kReadFromInput) == 3);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::BlendEquationSupport::kBasic) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::BlendEquationSupport::kAdvancedNoncoherent) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::BlendEquationSupport::kAdvancedCoherent) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kExact) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kApprox) == 1);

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

struct RsVulkanTextureInfoData {
    uint8_t sample_count;
    bool mipmapped;
    uint32_t flags;
    uint32_t format;
    uint32_t image_tiling;
    uint32_t image_usage_flags;
    uint32_t sharing_mode;
    uint32_t aspect_mask;
    RsYcbcrConversionInfo ycbcr;
};

struct RsImageMemoryBarrierPlan {
    bool needed;
    uint32_t src_access_mask;
    uint32_t dst_access_mask;
    uint32_t old_layout;
    uint32_t new_layout;
    uint32_t src_queue_family_index;
    uint32_t dst_queue_family_index;
    uint32_t aspect_mask;
    uint32_t base_mip_level;
    uint32_t level_count;
    uint32_t base_array_layer;
    uint32_t layer_count;
};

struct RsDescriptorDataInput {
    uint8_t descriptor_type;
    uint8_t pipeline_stage_flags;
    uint32_t count;
    int32_t binding_index;
};

struct RsDescriptorLayoutBindingPlan {
    uint32_t binding;
    uint32_t descriptor_type;
    uint32_t descriptor_count;
    uint32_t stage_flags;
    uint32_t source_index;
};

struct RsEnabledFeaturesData {
    bool dual_src_blend;
    bool occlusion_query_precise;
    bool protected_memory;
    bool sampler_ycbcr_conversion;
    bool device_fault;
    bool advanced_blend_modes;
    bool coherent_advanced_blend_modes;
    bool rasterization_order_color_attachment_access;
    bool extended_dynamic_state;
    bool extended_dynamic_state_2;
    bool vertex_input_dynamic_state;
    bool graphics_pipeline_library;
    bool multisampled_render_to_single_sampled;
    bool host_image_copy;
    bool frame_boundary;
    bool pipeline_creation_cache_control;
    bool pipeline_protected_access;
    bool subgroup_size_control;
    bool shader_maximal_reconvergence;
    bool format_rgba10x6_without_ycbcr_sampler;
};

struct RsPhysicalDeviceCapsInput {
    uint32_t vendor_id;
    uint32_t device_id;
    uint32_t raw_driver_version;
    uint32_t driver_id;
    uint32_t max_image_dimension_2d;
    uint64_t min_uniform_buffer_offset_alignment;
    uint64_t min_storage_buffer_offset_alignment;
    uint64_t optimal_buffer_copy_row_pitch_alignment;
    uint32_t max_vertex_output_components;
    uint32_t max_fragment_input_components;
    uint32_t max_vertex_input_attributes;
    uint32_t max_uniform_buffer_range;
    uint32_t max_storage_buffer_range;
    uint32_t max_draw_indirect_count;
    float timestamp_period;
    bool timestamp_compute_and_graphics;
    bool gpl_fast_linking;
    bool hic_identical_memory_type_requirements;
    bool hic_has_shader_read_only_dst_layout;
    uint32_t subgroup_supported_stages;
    uint32_t subgroup_supported_operations;
    bool has_ahb_extensions;
    bool is_protected_context;
    bool disable_driver_correctness_workarounds;
    bool is_unix;
    bool is_windows;
    bool is_android;
    int32_t android_api_version;
};

struct RsVulkanCapsInitOutput {
    bool protected_support;
    int32_t max_texture_size;
    size_t required_uniform_buffer_alignment;
    size_t required_storage_buffer_alignment;
    size_t required_transfer_buffer_alignment;
    size_t texture_data_row_bytes_alignment;
    int32_t max_varyings;
    bool ndc_y_axis_points_down;
    bool storage_buffer_support;
    bool compute_support;
    bool storage_buffer_support_for_compute;
    bool supports_ahb_images;
    uint8_t blend_eq_support;
    uint32_t supported_gpu_stats;
    bool use_basic_dynamic_state;
    bool use_vertex_input_dynamic_state;
    bool use_pipeline_libraries;
    uint8_t attachment_size_policy;
    bool msaa_render_to_single_sampled_support;
    bool supports_host_image_copy;
    bool avoid_msaa;

    int32_t combined_uniform_buffer_binding;
    int32_t storage_buffer_binding;
    int32_t uniforms_set_idx;
    int32_t texture_sampler_set_idx;
    int32_t input_attachment_set_idx;
    int32_t max_storage_buffer_bytes;

    bool shader_adv_blend_eq_automatic;
    bool shader_force_std430_array_layout;
    bool shader_cannot_use_relaxed_precision_on_image_sample;
    bool shader_dual_source_blending_support;
    bool shader_subgroup_support;
    bool shader_subgroup_maximal_reconvergence;

    uint32_t max_vertex_attributes;
    uint64_t max_uniform_buffer_range;
    uint64_t max_storage_buffer_range;
    bool supports_memoryless_attachments;
    bool supports_ycbcr_conversion;
    bool should_always_use_dedicated_image_memory;
    bool gpu_only_buffers_more_performant;
    bool should_persistently_map_cpu_to_gpu_buffers;
    bool supports_device_fault_info;
    bool supports_rasterization_order_color_attachment_access;
    bool is_input_attachment_read_coherent;
    bool supports_frame_boundary;
    bool supports_pipeline_creation_cache_control;
    bool supports_pipeline_protected_access;
    bool occlusion_query_precise;
    bool must_load_full_image_for_msaa;
    bool sleep_after_lost_device_wait;
    bool must_leak_descriptor_pool_on_error;
    uint32_t shader_read_only_layout_src_stage_mask;
    float timestamp_period;
};

struct RsTextureSupportQueryPlan {
    uint32_t vk_format;
    bool needs_host_copy_query;
    bool needs_sample_count_query;
    uint32_t render_usage_flags;
};

struct RsSampleCountsFilterResult {
    uint8_t sample_counts;
    bool msrtss_inconsistent;
    bool failed;
};

struct RsFormatSupportPair {
    uint8_t usage;
    uint8_t sample_counts;
};

struct RsTextureUsageAndTiling {
    uint8_t usage;
    uint8_t tiling;
};

struct RsExtractedGraphicsDescs {
    bool valid;
    uint32_t render_step_id;
    uint32_t paint_params_id;
    RsRenderPassCoreDesc render_pass;
};

struct RsTextureResourceKeyWords {
    uint16_t count;
    uint32_t words[8];
};

extern "C" {
uint8_t skia_rs_graphite_vk_core_vk_format_to_texture_format(uint32_t vk_format);
uint32_t skia_rs_graphite_vk_core_texture_format_to_vk_format(uint8_t format);
uint32_t skia_rs_graphite_vk_core_get_vk_image_aspect_flags(uint8_t format);
uint32_t skia_rs_graphite_vk_core_ds_type_to_vk_ds(uint8_t ds_type);
uint32_t skia_rs_graphite_vk_core_pipeline_stage_to_vk_shader_stage(uint8_t stage_flags);
uint32_t skia_rs_graphite_vk_core_pipeline_stage_to_vk_pipeline_stage(uint8_t stage_flags);
uint32_t skia_rs_graphite_vk_core_image_layout_to_src_stage(
        uint32_t layout, uint32_t shader_read_only_src_stage_mask);
uint32_t skia_rs_graphite_vk_core_image_layout_to_src_access(uint32_t layout, uint32_t usage_flags);
void skia_rs_graphite_vk_core_plan_image_memory_barrier(uint32_t shared_context_queue_index,
                                                       uint32_t sharing_mode,
                                                       uint32_t image_usage_flags,
                                                       uint32_t aspect_mask,
                                                       uint32_t current_layout,
                                                       uint32_t current_queue_index,
                                                       uint32_t new_layout,
                                                       uint32_t dst_access_mask,
                                                       uint32_t new_queue_family_index,
                                                       RsImageMemoryBarrierPlan* out_plan);
bool skia_rs_graphite_vk_core_rp_will_load_msaa_from_resolve(const RsRenderPassCoreDesc* desc);
bool skia_rs_graphite_vk_core_rp_will_implicitly_load_msaa(const RsRenderPassCoreDesc* desc);
void skia_rs_graphite_vk_core_make_pipeline_compatible_rp(const RsRenderPassCoreDesc* desc,
                                                          RsRenderPassCoreDesc* out_desc);
size_t skia_rs_graphite_vk_core_plan_descriptor_set_layout_bindings(
        const RsDescriptorDataInput* descriptors,
        size_t count,
        RsDescriptorLayoutBindingPlan* out_plans,
        size_t out_cap);

uint8_t skia_rs_graphite_vk_core_texture_info_view_format(const RsVulkanTextureInfoData* info);
bool skia_rs_graphite_vk_core_texture_info_is_compatible(const RsVulkanTextureInfoData* lhs,
                                                         const RsVulkanTextureInfoData* rhs,
                                                         bool require_exact);
size_t skia_rs_graphite_vk_core_texture_info_to_backend_string(const RsVulkanTextureInfoData* info,
                                                               uint8_t* out_buf,
                                                               size_t out_cap);
bool skia_rs_graphite_vk_core_is_valid_vulkan_backend(bool is_valid, uint32_t backend_api);
bool skia_rs_graphite_vk_core_backend_texture_handles_equal(uint64_t lhs_image, uint64_t rhs_image);

uint32_t skia_rs_graphite_vk_core_fallback_driver_id(uint32_t vendor_id, bool is_windows);
void skia_rs_graphite_vk_core_compute_caps_init(const RsPhysicalDeviceCapsInput* input,
                                                const RsEnabledFeaturesData* features,
                                                const uint32_t* memory_type_flags,
                                                size_t memory_type_count,
                                                RsVulkanCapsInitOutput* out);
bool skia_rs_graphite_vk_core_is_format_disabled_in_table(uint8_t format,
                                                          bool protected_support,
                                                          uint32_t vendor_id,
                                                          bool format_rgba10x6_without_ycbcr);
void skia_rs_graphite_vk_core_plan_texture_support_queries(uint8_t format,
                                                           uint8_t tiling,
                                                           uint32_t feature_flags,
                                                           bool supports_host_image_copy,
                                                           RsTextureSupportQueryPlan* out_plan);
void skia_rs_graphite_vk_core_filter_supported_sample_counts(int32_t base_result,
                                                             uint32_t raw_sample_counts,
                                                             bool avoid_msaa,
                                                             bool msrtss_support,
                                                             bool msrtss_query_performed,
                                                             int32_t msrtss_result,
                                                             uint32_t msrtss_sample_counts,
                                                             RsSampleCountsFilterResult* out);
void skia_rs_graphite_vk_core_compute_texture_support(uint8_t format,
                                                      uint8_t tiling,
                                                      uint32_t feature_flags,
                                                      uint8_t queried_optimal_sample_counts,
                                                      bool queried_efficient_host_copy,
                                                      bool msrtss_support,
                                                      RsFormatSupportPair* out);
void skia_rs_graphite_vk_core_get_texture_usage(const RsVulkanTextureInfoData* vk_info,
                                                bool msrtss_support,
                                                RsTextureUsageAndTiling* out);
void skia_rs_graphite_vk_core_build_default_texture_info(uint8_t usage,
                                                         uint8_t format,
                                                         uint8_t sample_count,
                                                         bool mipmapped,
                                                         bool is_protected,
                                                         bool discardable,
                                                         bool supports_memoryless_attachments,
                                                         RsVulkanTextureInfoData* out);
uint8_t skia_rs_graphite_vk_core_get_dst_read_strategy();
void skia_rs_graphite_vk_core_get_immutable_sampler_info(const RsVulkanTextureInfoData* vk_info,
                                                         RsImmutableSamplerInfoData* out);
void skia_rs_graphite_vk_core_encode_graphics_pipeline_key(
        uint32_t render_step_id,
        uint32_t paint_params_id,
        const RsRenderPassCoreDesc* render_pass_desc,
        uint32_t* out_words);
void skia_rs_graphite_vk_core_decode_graphics_pipeline_key(const uint32_t* raw_words,
                                                           uint8_t dst_read_strategy,
                                                           bool avoid_msaa,
                                                           bool avoid_depth_mode,
                                                           RsExtractedGraphicsDescs* out);
void skia_rs_graphite_vk_core_build_texture_resource_key(int32_t width,
                                                         int32_t height,
                                                         const RsVulkanTextureInfoData* vk_info,
                                                         RsTextureResourceKeyWords* out);
}  // extern "C"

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

RsVulkanTextureInfoData to_rs_tex_info(const skgpu::graphite::VulkanTextureInfo& info) {
    return RsVulkanTextureInfoData{
            static_cast<uint8_t>(info.fSampleCount),
            info.fMipmapped == skgpu::Mipmapped::kYes,
            static_cast<uint32_t>(info.fFlags),
            static_cast<uint32_t>(info.fFormat),
            static_cast<uint32_t>(info.fImageTiling),
            static_cast<uint32_t>(info.fImageUsageFlags),
            static_cast<uint32_t>(info.fSharingMode),
            static_cast<uint32_t>(info.fAspectMask),
            to_rs_ycbcr(info.fYcbcrConversionInfo),
    };
}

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

void apply_rs_rp(const RsRenderPassCoreDesc& src, skgpu::graphite::RenderPassDesc* dst) {
    *dst = {};
    dst->fColorAttachment = from_rs_attachment(src.color);
    dst->fColorResolveAttachment = from_rs_attachment(src.resolve);
    dst->fDepthStencilAttachment = from_rs_attachment(src.depth_stencil);
    dst->fSampleCount = static_cast<skgpu::graphite::SampleCount>(src.sample_count);
    dst->fWriteSwizzle = skgpu::SwizzleCtorAccessor::Make(src.write_swizzle_key);
    dst->fDstReadStrategy = static_cast<skgpu::graphite::DstReadStrategy>(src.dst_read_strategy);
}

skgpu::UniqueKey::Domain get_vk_pipeline_domain() {
    static const skgpu::UniqueKey::Domain kVulkanGraphicsPipelineDomain =
            skgpu::UniqueKey::GenerateDomain();
    return kVulkanGraphicsPipelineDomain;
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
    if (!context) {
        return nullptr;
    }
    return SkContextCtorAccessor::MakeContext(
            contextOptions, skgpu::graphite::ContextPriv::AsGPUContext(std::move(context)));
}

}  // namespace SkContexts

namespace skgpu::graphite::ContextFactory {

std::unique_ptr<Context> MakeVulkan(const VulkanBackendContext& backendContext,
                                    const ContextOptions& options) {
    sk_sp<SharedContext> sharedContext = VulkanSharedContext::Make(backendContext, options);
    if (!sharedContext) {
        return nullptr;
    }

    std::unique_ptr<QueueManager> queueManager(
            new VulkanQueueManager(backendContext.fQueue, sharedContext.get()));
    if (!queueManager) {
        return nullptr;
    }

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
                                        VkShaderStageFlagBits stage) {
    TRACE_EVENT0("skia.shaders", "InstallVkShaderModule");
    VkShaderModuleCreateInfo moduleCreateInfo = {};
    moduleCreateInfo.sType = VK_STRUCTURE_TYPE_SHADER_MODULE_CREATE_INFO;
    moduleCreateInfo.codeSize = spirv.fBinary.size() * sizeof(uint32_t);
    moduleCreateInfo.pCode = spirv.fBinary.data();

    VkShaderModule shaderModule;
    VkResult result;
    VULKAN_CALL_RESULT(context,
                       result,
                       CreateShaderModule(context->device(),
                                          &moduleCreateInfo,
                                          nullptr,
                                          &shaderModule));
    if (result != VK_SUCCESS) {
        SKIA_LOG_E("Failed to create VkShaderModule");
        return VK_NULL_HANDLE;
    }
    return shaderModule;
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
    SkASSERT(newLayout == currentLayout ||
             (VK_IMAGE_LAYOUT_UNDEFINED != newLayout &&
              VK_IMAGE_LAYOUT_PREINITIALIZED != newLayout));

    RsImageMemoryBarrierPlan plan{};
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

    if (!plan.needed) {
        return std::nullopt;
    }

    return VkImageMemoryBarrier{
            VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER,
            nullptr,
            plan.src_access_mask,
            plan.dst_access_mask,
            static_cast<VkImageLayout>(plan.old_layout),
            static_cast<VkImageLayout>(plan.new_layout),
            plan.src_queue_family_index,
            plan.dst_queue_family_index,
            image,
            {plan.aspect_mask,
             plan.base_mip_level,
             plan.level_count,
             plan.base_array_layer,
             plan.layer_count},
    };
}

VkPipelineStageFlags VkImageLayoutToPipelineSrcStageFlags(const VkImageLayout layout,
                                                          const VulkanCaps& caps) {
    return skia_rs_graphite_vk_core_image_layout_to_src_stage(
            static_cast<uint32_t>(layout),
            static_cast<uint32_t>(caps.shaderReadOnlySrcStageMask()));
}

VkAccessFlags VkImageLayoutToSrcAccessMask(const VkImageLayout layout,
                                           VkImageUsageFlags usageFlags) {
    return skia_rs_graphite_vk_core_image_layout_to_src_access(
            static_cast<uint32_t>(layout), static_cast<uint32_t>(usageFlags));
}

void DescriptorDataToVkDescSetLayout(const VulkanSharedContext* ctxt,
                                     const SkSpan<const DescriptorData>& requestedDescriptors,
                                     VkDescriptorSetLayout* outLayout) {
    constexpr int32_t kInlineCount = 16;
    skia_private::STArray<kInlineCount, RsDescriptorDataInput> inputs;
    inputs.reserve_exact(requestedDescriptors.size());
    for (const DescriptorData& d : requestedDescriptors) {
        inputs.push_back(RsDescriptorDataInput{
                static_cast<uint8_t>(d.fType),
                static_cast<uint8_t>(d.fPipelineStageFlags.value()),
                d.fCount,
                d.fBindingIndex,
        });
    }

    skia_private::STArray<kInlineCount, RsDescriptorLayoutBindingPlan> plans;
    plans.resize_back(requestedDescriptors.size());
    size_t numBindings = skia_rs_graphite_vk_core_plan_descriptor_set_layout_bindings(
            inputs.data(), inputs.size(), plans.data(), plans.size());

    skia_private::STArray<kInlineCount, VkDescriptorSetLayoutBinding> bindingLayouts;
    bindingLayouts.reserve_exact(numBindings);
    for (size_t i = 0; i < numBindings; ++i) {
        const RsDescriptorLayoutBindingPlan& p = plans[i];
        const DescriptorData& currDescriptor = requestedDescriptors[p.source_index];
        VkDescriptorSetLayoutBinding& layoutBinding = bindingLayouts.push_back();
        layoutBinding = {};
        layoutBinding.binding = p.binding;
        layoutBinding.descriptorType = static_cast<VkDescriptorType>(p.descriptor_type);
        layoutBinding.descriptorCount = p.descriptor_count;
        layoutBinding.stageFlags = static_cast<VkShaderStageFlags>(p.stage_flags);
        layoutBinding.pImmutableSamplers =
                currDescriptor.fImmutableSampler
                        ? static_cast<const VulkanSampler*>(currDescriptor.fImmutableSampler)
                                  ->constVkSamplerPtr()
                        : nullptr;
    }

    VkDescriptorSetLayoutCreateInfo layoutCreateInfo = {};
    layoutCreateInfo.sType = VK_STRUCTURE_TYPE_DESCRIPTOR_SET_LAYOUT_CREATE_INFO;
    layoutCreateInfo.bindingCount = bindingLayouts.size();
    layoutCreateInfo.pBindings = bindingLayouts.data();

    VkResult result;
    VULKAN_CALL_RESULT(
            ctxt,
            result,
            CreateDescriptorSetLayout(ctxt->device(), &layoutCreateInfo, nullptr, outLayout));
    if (result != VK_SUCCESS) {
        SkDebugf("Failed to create VkDescriptorSetLayout\n");
        outLayout = VK_NULL_HANDLE;
    }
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
    RsRenderPassCoreDesc rp = to_rs_rp(renderPassDesc);
    return skia_rs_graphite_vk_core_rp_will_load_msaa_from_resolve(&rp);
}

bool RenderPassDescWillImplicitlyLoadMSAA(const RenderPassDesc& renderPassDesc) {
    SkASSERT(renderPassDesc.fColorAttachment.fFormat != TextureFormat::kUnsupported);
    SkASSERT(renderPassDesc.fColorAttachment.fSampleCount > SampleCount::k1 ||
             renderPassDesc.fColorResolveAttachment.fFormat == TextureFormat::kUnsupported);
    RsRenderPassCoreDesc rp = to_rs_rp(renderPassDesc);
    return skia_rs_graphite_vk_core_rp_will_implicitly_load_msaa(&rp);
}

RenderPassDesc MakePipelineCompatibleRenderPass(const RenderPassDesc& renderPassDesc) {
    RsRenderPassCoreDesc in = to_rs_rp(renderPassDesc);
    RsRenderPassCoreDesc out{};
    skia_rs_graphite_vk_core_make_pipeline_compatible_rp(&in, &out);

    RenderPassDesc compatible = renderPassDesc;
    compatible.fColorAttachment = from_rs_attachment(out.color);
    compatible.fColorResolveAttachment = from_rs_attachment(out.resolve);
    compatible.fDepthStencilAttachment = from_rs_attachment(out.depth_stencil);
    return compatible;
}

// ============================================================================
// VulkanTextureInfo (`VulkanTextureInfo.cpp`)
// ============================================================================

SkString VulkanTextureInfo::toBackendString() const {
    RsVulkanTextureInfoData rsInfo = to_rs_tex_info(*this);
    size_t len = skia_rs_graphite_vk_core_texture_info_to_backend_string(&rsInfo, nullptr, 0);
    SkString out(len);
    if (len > 0) {
        skia_rs_graphite_vk_core_texture_info_to_backend_string(
                &rsInfo, reinterpret_cast<uint8_t*>(out.data()), len);
    }
    return out;
}

TextureFormat VulkanTextureInfo::viewFormat() const {
    RsVulkanTextureInfoData rsInfo = to_rs_tex_info(*this);
    return static_cast<TextureFormat>(
            skia_rs_graphite_vk_core_texture_info_view_format(&rsInfo));
}

bool VulkanTextureInfo::isCompatible(const TextureInfo& that, bool requireExact) const {
    const auto& vt = TextureInfoPriv::Get<VulkanTextureInfo>(that);
    RsVulkanTextureInfoData lhs = to_rs_tex_info(*this);
    RsVulkanTextureInfoData rhs = to_rs_tex_info(vt);
    return skia_rs_graphite_vk_core_texture_info_is_compatible(&lhs, &rhs, requireExact);
}

namespace TextureInfos {

TextureInfo MakeVulkan(const VulkanTextureInfo& vkInfo) {
    return TextureInfoPriv::Make(vkInfo);
}

bool GetVulkanTextureInfo(const TextureInfo& info, VulkanTextureInfo* out) {
    return TextureInfoPriv::Copy(info, out);
}

}  // namespace TextureInfos

// ============================================================================
// VulkanBackendSemaphore (`VulkanBackendSemaphore.cpp`)
// ============================================================================

class VulkanBackendSemaphoreData final : public BackendSemaphoreData {
public:
    VulkanBackendSemaphoreData(VkSemaphore sem) : fVkSemaphore(sem) {}

#if defined(SK_DEBUG)
    skgpu::BackendApi type() const override { return skgpu::BackendApi::kVulkan; }
#endif

    VkSemaphore semaphore() const { return fVkSemaphore; }

private:
    VkSemaphore fVkSemaphore;

    void copyTo(AnyBackendSemaphoreData& dstData) const override {
        dstData.emplace<VulkanBackendSemaphoreData>(fVkSemaphore);
    }
};

static const VulkanBackendSemaphoreData* get_and_cast_sem_data(const BackendSemaphore& sem) {
    auto data = BackendSemaphorePriv::GetData(sem);
    SkASSERT(!data || data->type() == skgpu::BackendApi::kVulkan);
    return static_cast<const VulkanBackendSemaphoreData*>(data);
}

namespace BackendSemaphores {

BackendSemaphore MakeVulkan(VkSemaphore sem) {
    return BackendSemaphorePriv::Make(skgpu::BackendApi::kVulkan, VulkanBackendSemaphoreData(sem));
}

VkSemaphore GetVkSemaphore(const BackendSemaphore& sem) {
    if (!skia_rs_graphite_vk_core_is_valid_vulkan_backend(
                sem.isValid(), static_cast<uint32_t>(sem.backend()))) {
        return VK_NULL_HANDLE;
    }
    const VulkanBackendSemaphoreData* vkData = get_and_cast_sem_data(sem);
    SkASSERT(vkData);
    return vkData->semaphore();
}

}  // namespace BackendSemaphores

// ============================================================================
// VulkanBackendTexture (`VulkanBackendTexture.cpp`)
// ============================================================================

class VulkanBackendTextureData final : public BackendTextureData {
public:
    VulkanBackendTextureData(VulkanAlloc alloc,
                             sk_sp<skgpu::MutableTextureState> mts,
                             VkImage vImg)
            : fMemoryAlloc(alloc), fMutableState(mts), fVkImage(vImg) {}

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

    void copyTo(AnyBackendTextureData& dstData) const override {
        dstData.emplace<VulkanBackendTextureData>(fMemoryAlloc, fMutableState, fVkImage);
    }

    bool equal(const BackendTextureData* that) const override {
        SkASSERT(!that || that->type() == skgpu::BackendApi::kVulkan);
        if (auto otherVk = static_cast<const VulkanBackendTextureData*>(that)) {
            return skia_rs_graphite_vk_core_backend_texture_handles_equal(
                    reinterpret_cast<uint64_t>(fVkImage),
                    reinterpret_cast<uint64_t>(otherVk->fVkImage));
        }
        return false;
    }
};

static const VulkanBackendTextureData* get_and_cast_tex_data(const BackendTexture& tex) {
    auto data = BackendTexturePriv::GetData(tex);
    SkASSERT(!data || data->type() == skgpu::BackendApi::kVulkan);
    return static_cast<const VulkanBackendTextureData*>(data);
}

static VulkanBackendTextureData* get_and_cast_tex_data(BackendTexture* tex) {
    auto data = BackendTexturePriv::GetData(tex);
    SkASSERT(!data || data->type() == skgpu::BackendApi::kVulkan);
    return static_cast<VulkanBackendTextureData*>(data);
}

namespace BackendTextures {

BackendTexture MakeVulkan(SkISize dimensions,
                          const VulkanTextureInfo& info,
                          VkImageLayout layout,
                          uint32_t queueFamilyIndex,
                          VkImage image,
                          VulkanAlloc vulkanMemoryAllocation) {
    return BackendTexturePriv::Make(
            dimensions,
            TextureInfos::MakeVulkan(info),
            VulkanBackendTextureData(
                    vulkanMemoryAllocation,
                    sk_make_sp<skgpu::MutableTextureState>(
                            skgpu::MutableTextureStates::MakeVulkan(layout, queueFamilyIndex)),
                    image));
}

VkImage GetVkImage(const BackendTexture& tex) {
    if (!skia_rs_graphite_vk_core_is_valid_vulkan_backend(
                tex.isValid(), static_cast<uint32_t>(tex.backend()))) {
        return VK_NULL_HANDLE;
    }
    const VulkanBackendTextureData* vkData = get_and_cast_tex_data(tex);
    SkASSERT(vkData);
    return vkData->image();
}

VkImageLayout GetVkImageLayout(const BackendTexture& tex) {
    if (!skia_rs_graphite_vk_core_is_valid_vulkan_backend(
                tex.isValid(), static_cast<uint32_t>(tex.backend()))) {
        return VK_IMAGE_LAYOUT_UNDEFINED;
    }
    const VulkanBackendTextureData* vkData = get_and_cast_tex_data(tex);
    SkASSERT(vkData);
    return skgpu::MutableTextureStates::GetVkImageLayout(vkData->mutableState().get());
}

uint32_t GetVkQueueFamilyIndex(const BackendTexture& tex) {
    if (!skia_rs_graphite_vk_core_is_valid_vulkan_backend(
                tex.isValid(), static_cast<uint32_t>(tex.backend()))) {
        return 0;
    }
    const VulkanBackendTextureData* vkData = get_and_cast_tex_data(tex);
    SkASSERT(vkData);
    return skgpu::MutableTextureStates::GetVkQueueFamilyIndex(vkData->mutableState().get());
}

VulkanAlloc GetMemoryAlloc(const BackendTexture& tex) {
    if (!skia_rs_graphite_vk_core_is_valid_vulkan_backend(
                tex.isValid(), static_cast<uint32_t>(tex.backend()))) {
        return {};
    }
    const VulkanBackendTextureData* vkData = get_and_cast_tex_data(tex);
    SkASSERT(vkData);
    return vkData->memoryAllocator();
}

sk_sp<skgpu::MutableTextureState> GetMutableState(const BackendTexture& tex) {
    if (!skia_rs_graphite_vk_core_is_valid_vulkan_backend(
                tex.isValid(), static_cast<uint32_t>(tex.backend()))) {
        return {};
    }
    const VulkanBackendTextureData* vkData = get_and_cast_tex_data(tex);
    SkASSERT(vkData);
    return vkData->mutableState();
}

void SetMutableState(BackendTexture* tex, const skgpu::MutableTextureState& newState) {
    SkASSERT(tex);
    if (!skia_rs_graphite_vk_core_is_valid_vulkan_backend(
                tex->isValid(), static_cast<uint32_t>(tex->backend()))) {
        return;
    }
    VulkanBackendTextureData* vkData = get_and_cast_tex_data(tex);
    SkASSERT(vkData);
    vkData->mutableState()->set(newState);
}

}  // namespace BackendTextures

// ============================================================================
// VulkanCaps (`VulkanCaps.cpp`)
// ============================================================================

VulkanCaps::VulkanCaps(const ContextOptions& contextOptions,
                       const skgpu::VulkanInterface* vkInterface,
                       VkPhysicalDevice physDev,
                       uint32_t physicalDeviceVersion,
                       const VkPhysicalDeviceFeatures2* features,
                       const skgpu::VulkanExtensions* extensions,
                       Protected isProtected)
        : Caps() {
    this->init(contextOptions,
               vkInterface,
               physDev,
               physicalDeviceVersion,
               features,
               extensions,
               isProtected);
}

VulkanCaps::~VulkanCaps() {}

template <typename EnabledFeaturesT>
static RsEnabledFeaturesData to_rs_features(const EnabledFeaturesT& f) {
    return RsEnabledFeaturesData{
            f.fDualSrcBlend,
            f.fOcclusionQueryPrecise,
            f.fProtectedMemory,
            f.fSamplerYcbcrConversion,
            f.fDeviceFault,
            f.fAdvancedBlendModes,
            f.fCoherentAdvancedBlendModes,
            f.fRasterizationOrderColorAttachmentAccess,
            f.fExtendedDynamicState,
            f.fExtendedDynamicState2,
            f.fVertexInputDynamicState,
            f.fGraphicsPipelineLibrary,
            f.fMultisampledRenderToSingleSampled,
            f.fHostImageCopy,
            f.fFrameBoundary,
            f.fPipelineCreationCacheControl,
            f.fPipelineProtectedAccess,
            f.fSubgroupSizeControl,
            f.fShaderMaximalReconvergence,
            f.fFormatRGBA10x6WithoutYCbCrSampler,
    };
}

static int get_android_api_version() {
    int androidAPIVersion = 0;
#if defined(SK_BUILD_FOR_ANDROID)
    char androidAPIVersionStr[PROP_VALUE_MAX];
    int strLength = __system_property_get("ro.build.version.sdk", androidAPIVersionStr);
    androidAPIVersion = (strLength == 0) ? 0 : atoi(androidAPIVersionStr);
#endif
    return androidAPIVersion;
}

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
    this->getProperties(vkInterface,
                        physDev,
                        physicalDeviceVersion,
                        extensions,
                        enabledFeatures,
                        &deviceProperties);

    const VkPhysicalDeviceLimits& deviceLimits = deviceProperties.fBase.properties.limits;

#if defined(GPU_TEST_UTILS)
    this->setDeviceName(deviceProperties.fBase.properties.deviceName);
#endif

    fPhysicalDeviceMemoryProperties2.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MEMORY_PROPERTIES_2;
    fPhysicalDeviceMemoryProperties2.pNext = nullptr;
    VULKAN_CALL(vkInterface,
                GetPhysicalDeviceMemoryProperties2(physDev, &fPhysicalDeviceMemoryProperties2));

    static_assert(VulkanResourceProvider::kIntrinsicConstantSize < 128);
    SkASSERT(deviceLimits.maxComputeWorkGroupInvocations > 0);
    SkASSERT(deviceLimits.maxPerStageDescriptorStorageBuffers > 0);

    VkPhysicalDeviceMemoryProperties deviceMemoryProperties;
    VULKAN_CALL(vkInterface, GetPhysicalDeviceMemoryProperties(physDev, &deviceMemoryProperties));
    uint32_t memTypeFlags[VK_MAX_MEMORY_TYPES] = {};
    const uint32_t memTypeCount =
            std::min<uint32_t>(deviceMemoryProperties.memoryTypeCount, VK_MAX_MEMORY_TYPES);
    for (uint32_t i = 0; i < memTypeCount; ++i) {
        memTypeFlags[i] = SK_UNSAFE_TODO(deviceMemoryProperties.memoryTypes[i].propertyFlags);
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

    bool hasAhbExtensions = false;
#ifdef SK_BUILD_FOR_ANDROID
    if (extensions->hasExtension(
                VK_ANDROID_EXTERNAL_MEMORY_ANDROID_HARDWARE_BUFFER_EXTENSION_NAME, 2) &&
        extensions->hasExtension(VK_EXT_QUEUE_FAMILY_FOREIGN_EXTENSION_NAME, 1)) {
        hasAhbExtensions = true;
    }
#endif

    RsPhysicalDeviceCapsInput rsInput{};
    rsInput.vendor_id = deviceProperties.fBase.properties.vendorID;
    rsInput.device_id = deviceProperties.fBase.properties.deviceID;
    rsInput.raw_driver_version = deviceProperties.fBase.properties.driverVersion;
    rsInput.driver_id = static_cast<uint32_t>(deviceProperties.fDriver.driverID);
    rsInput.max_image_dimension_2d = deviceLimits.maxImageDimension2D;
    rsInput.min_uniform_buffer_offset_alignment = deviceLimits.minUniformBufferOffsetAlignment;
    rsInput.min_storage_buffer_offset_alignment = deviceLimits.minStorageBufferOffsetAlignment;
    rsInput.optimal_buffer_copy_row_pitch_alignment =
            deviceLimits.optimalBufferCopyRowPitchAlignment;
    rsInput.max_vertex_output_components = deviceLimits.maxVertexOutputComponents;
    rsInput.max_fragment_input_components = deviceLimits.maxFragmentInputComponents;
    rsInput.max_vertex_input_attributes = deviceLimits.maxVertexInputAttributes;
    rsInput.max_uniform_buffer_range = deviceLimits.maxUniformBufferRange;
    rsInput.max_storage_buffer_range = deviceLimits.maxStorageBufferRange;
    rsInput.max_draw_indirect_count = deviceLimits.maxDrawIndirectCount;
    rsInput.timestamp_period = deviceLimits.timestampPeriod;
    rsInput.timestamp_compute_and_graphics = deviceLimits.timestampComputeAndGraphics != 0;
    rsInput.gpl_fast_linking = deviceProperties.fGpl.graphicsPipelineLibraryFastLinking != 0;
    rsInput.hic_identical_memory_type_requirements =
            deviceProperties.fHic.identicalMemoryTypeRequirements != 0;
    rsInput.hic_has_shader_read_only_dst_layout = deviceProperties.fHicHasShaderReadOnlyDstLayout;
    rsInput.subgroup_supported_stages = deviceProperties.fSubgroup.supportedStages;
    rsInput.subgroup_supported_operations = deviceProperties.fSubgroup.supportedOperations;
    rsInput.has_ahb_extensions = hasAhbExtensions;
    rsInput.is_protected_context = (isProtected == Protected::kYes);
    rsInput.disable_driver_correctness_workarounds =
            contextOptions.fDisableDriverCorrectnessWorkarounds;
#ifdef SK_BUILD_FOR_UNIX
    rsInput.is_unix = true;
#endif
#ifdef SK_BUILD_FOR_WIN
    rsInput.is_windows = true;
#endif
#ifdef SK_BUILD_FOR_ANDROID
    rsInput.is_android = true;
#endif
    rsInput.android_api_version = get_android_api_version();

    RsEnabledFeaturesData rsFeatures = to_rs_features(enabledFeatures);
    RsVulkanCapsInitOutput rsOut{};
    skia_rs_graphite_vk_core_compute_caps_init(
            &rsInput, &rsFeatures, memTypeFlags, memTypeCount, &rsOut);

    fProtectedSupport = rsOut.protected_support;
    fMaxTextureSize = rsOut.max_texture_size;
    fRequiredUniformBufferAlignment = rsOut.required_uniform_buffer_alignment;
    fRequiredStorageBufferAlignment = rsOut.required_storage_buffer_alignment;
    fRequiredTransferBufferAlignment = rsOut.required_transfer_buffer_alignment;
    fTextureDataRowBytesAlignment = rsOut.texture_data_row_bytes_alignment;
    fMaxVaryings = rsOut.max_varyings;
    fNDCYAxisPointsDown = rsOut.ndc_y_axis_points_down;

    fResourceBindingReqs.fBackendApi = BackendApi::kVulkan;
    fResourceBindingReqs.fStorageBufferLayout = Layout::kStd430;
    fResourceBindingReqs.fUniformBufferLayout = Layout::kStd140;
    fResourceBindingReqs.fSeparateTextureAndSamplerBinding = false;
    fResourceBindingReqs.fUsePushConstantsForIntrinsicConstants = true;
    fResourceBindingReqs.fCombinedUniformBufferBinding = rsOut.combined_uniform_buffer_binding;
    fResourceBindingReqs.fStorageBufferBinding = rsOut.storage_buffer_binding;
    fResourceBindingReqs.fUniformsSetIdx = rsOut.uniforms_set_idx;
    fResourceBindingReqs.fTextureSamplerSetIdx = rsOut.texture_sampler_set_idx;
    fResourceBindingReqs.fInputAttachmentSetIdx = rsOut.input_attachment_set_idx;
    fResourceBindingReqs.fMaxStorageBufferBytes = rsOut.max_storage_buffer_bytes;

    fStorageBufferSupport = rsOut.storage_buffer_support;
    fComputeSupport = rsOut.compute_support;
    fStorageBufferSupportForCompute = rsOut.storage_buffer_support_for_compute;
    fSupportsAHardwareBufferImages = rsOut.supports_ahb_images;
    fBlendEqSupport = static_cast<BlendEquationSupport>(rsOut.blend_eq_support);
    if (rsOut.shader_adv_blend_eq_automatic) {
        fShaderCaps->fAdvBlendEqInteraction =
                SkSL::ShaderCaps::AdvBlendEqInteraction::kAutomatic_AdvBlendEqInteraction;
    }
    fSupportedGpuStats = static_cast<GpuStatsFlags>(rsOut.supported_gpu_stats);
    fUseBasicDynamicState = rsOut.use_basic_dynamic_state;
    fUseVertexInputDynamicState = rsOut.use_vertex_input_dynamic_state;
    fUsePipelineLibraries = rsOut.use_pipeline_libraries;
    fAttachmentSizePolicy = static_cast<AttachmentSizePolicy>(rsOut.attachment_size_policy);
    fMSAARenderToSingleSampledSupport = rsOut.msaa_render_to_single_sampled_support;
    fSupportsHostImageCopy = rsOut.supports_host_image_copy;
    fAvoidMSAA = rsOut.avoid_msaa;

    fShaderCaps->fForceStd430ArrayLayout = rsOut.shader_force_std430_array_layout;
    fShaderCaps->fCannotUseRelaxedPrecisionOnImageSample =
            rsOut.shader_cannot_use_relaxed_precision_on_image_sample;
    fShaderCaps->fDualSourceBlendingSupport = rsOut.shader_dual_source_blending_support;
    fShaderCaps->fSubgroupSupport = rsOut.shader_subgroup_support;
    fShaderCaps->fSubgroupMaximalReconvergence = rsOut.shader_subgroup_maximal_reconvergence;

    fMaxVertexAttributes = rsOut.max_vertex_attributes;
    fMaxUniformBufferRange = rsOut.max_uniform_buffer_range;
    fMaxStorageBufferRange = rsOut.max_storage_buffer_range;
    fSupportsMemorylessAttachments = rsOut.supports_memoryless_attachments;
    fSupportsYcbcrConversion = rsOut.supports_ycbcr_conversion;
    fShouldAlwaysUseDedicatedImageMemory = rsOut.should_always_use_dedicated_image_memory;
    fGpuOnlyBuffersMorePerformant = rsOut.gpu_only_buffers_more_performant;
    fShouldPersistentlyMapCpuToGpuBuffers = rsOut.should_persistently_map_cpu_to_gpu_buffers;
    fSupportsDeviceFaultInfo = rsOut.supports_device_fault_info;
    fSupportsRasterizationOrderColorAttachmentAccess =
            rsOut.supports_rasterization_order_color_attachment_access;
    fIsInputAttachmentReadCoherent = rsOut.is_input_attachment_read_coherent;
    fSupportsFrameBoundary = rsOut.supports_frame_boundary;
    fSupportsPipelineCreationCacheControl = rsOut.supports_pipeline_creation_cache_control;
    fSupportsPipelineProtectedAccess = rsOut.supports_pipeline_protected_access;
    fOcclusionQueryPrecise = rsOut.occlusion_query_precise;
    fMustLoadFullImageForMSAA = rsOut.must_load_full_image_for_msaa;
    fSleepAfterLostDeviceWait = rsOut.sleep_after_lost_device_wait;
    fMustLeakDescriptorPoolOnError = rsOut.must_leak_descriptor_pool_on_error;
    fShaderReadOnlyLayoutSrcStageMask = rsOut.shader_read_only_layout_src_stage_mask;
    fTimestampPeriod = rsOut.timestamp_period;

    this->initFormatTable(vkInterface, physDev, deviceProperties.fBase.properties, enabledFeatures);
    this->finishInitialization(contextOptions);
}

VulkanCaps::EnabledFeatures VulkanCaps::getEnabledFeatures(
        const VkPhysicalDeviceFeatures2* features, uint32_t physicalDeviceVersion) {
    EnabledFeatures enabled;
    if (features) {
        enabled.fDualSrcBlend = features->features.dualSrcBlend;
        enabled.fOcclusionQueryPrecise = features->features.occlusionQueryPrecise;

        if (physicalDeviceVersion >= VK_API_VERSION_1_3) {
            enabled.fExtendedDynamicState = true;
            enabled.fExtendedDynamicState2 = true;
        }

        const VkBaseInStructure* pNext = static_cast<const VkBaseInStructure*>(features->pNext);
        while (pNext) {
            switch (pNext->sType) {
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_1_FEATURES: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceVulkan11Features*>(pNext);
                    enabled.fSamplerYcbcrConversion = feature->samplerYcbcrConversion;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_3_FEATURES: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceVulkan13Features*>(pNext);
                    enabled.fPipelineCreationCacheControl = feature->pipelineCreationCacheControl;
                    enabled.fSubgroupSizeControl = feature->subgroupSizeControl;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VULKAN_1_4_FEATURES: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceVulkan14Features*>(pNext);
                    enabled.fHostImageCopy = feature->hostImageCopy;
                    enabled.fPipelineProtectedAccess = feature->pipelineProtectedAccess;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_CREATION_CACHE_CONTROL_FEATURES: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDevicePipelineCreationCacheControlFeatures*>(pNext);
                    enabled.fPipelineCreationCacheControl = feature->pipelineCreationCacheControl;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_SIZE_CONTROL_FEATURES: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceSubgroupSizeControlFeatures*>(
                                    pNext);
                    enabled.fSubgroupSizeControl = feature->subgroupSizeControl;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SHADER_MAXIMAL_RECONVERGENCE_FEATURES_KHR: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDeviceShaderMaximalReconvergenceFeaturesKHR*>(pNext);
                    enabled.fShaderMaximalReconvergence = feature->shaderMaximalReconvergence;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SAMPLER_YCBCR_CONVERSION_FEATURES: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceSamplerYcbcrConversionFeatures*>(
                                    pNext);
                    enabled.fSamplerYcbcrConversion = feature->samplerYcbcrConversion;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FAULT_FEATURES_EXT: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceFaultFeaturesEXT*>(pNext);
                    enabled.fDeviceFault = feature->deviceFault;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_BLEND_OPERATION_ADVANCED_FEATURES_EXT: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDeviceBlendOperationAdvancedFeaturesEXT*>(pNext);
                    enabled.fAdvancedBlendModes = true;
                    enabled.fCoherentAdvancedBlendModes =
                            feature->advancedBlendCoherentOperations == VK_TRUE;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_FEATURES_EXT: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDeviceRasterizationOrderAttachmentAccessFeaturesEXT*>(
                            pNext);
                    enabled.fRasterizationOrderColorAttachmentAccess =
                            feature->rasterizationOrderColorAttachmentAccess;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_FEATURES_EXT: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDeviceExtendedDynamicStateFeaturesEXT*>(pNext);
                    enabled.fExtendedDynamicState = feature->extendedDynamicState;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_EXTENDED_DYNAMIC_STATE_2_FEATURES_EXT: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDeviceExtendedDynamicState2FeaturesEXT*>(pNext);
                    enabled.fExtendedDynamicState2 = feature->extendedDynamicState2;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_VERTEX_INPUT_DYNAMIC_STATE_FEATURES_EXT: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDeviceVertexInputDynamicStateFeaturesEXT*>(pNext);
                    enabled.fVertexInputDynamicState = feature->vertexInputDynamicState;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_GRAPHICS_PIPELINE_LIBRARY_FEATURES_EXT: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDeviceGraphicsPipelineLibraryFeaturesEXT*>(pNext);
                    enabled.fGraphicsPipelineLibrary = feature->graphicsPipelineLibrary;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_FEATURES_EXT: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDeviceMultisampledRenderToSingleSampledFeaturesEXT*>(
                            pNext);
                    enabled.fMultisampledRenderToSingleSampled =
                            feature->multisampledRenderToSingleSampled;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_HOST_IMAGE_COPY_FEATURES: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceHostImageCopyFeatures*>(pNext);
                    enabled.fHostImageCopy = feature->hostImageCopy;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_FRAME_BOUNDARY_FEATURES_EXT: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceFrameBoundaryFeaturesEXT*>(
                                    pNext);
                    enabled.fFrameBoundary = feature->frameBoundary;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_RGBA10X6_FORMATS_FEATURES_EXT: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceRGBA10X6FormatsFeaturesEXT*>(
                                    pNext);
                    enabled.fFormatRGBA10x6WithoutYCbCrSampler =
                            feature->formatRgba10x6WithoutYCbCrSampler;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROTECTED_MEMORY_FEATURES: {
                    const auto* feature =
                            reinterpret_cast<const VkPhysicalDeviceProtectedMemoryFeatures*>(pNext);
                    enabled.fProtectedMemory = feature->protectedMemory;
                    break;
                }
                case VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PIPELINE_PROTECTED_ACCESS_FEATURES_EXT: {
                    const auto* feature = reinterpret_cast<
                            const VkPhysicalDevicePipelineProtectedAccessFeaturesEXT*>(pNext);
                    enabled.fPipelineProtectedAccess = feature->pipelineProtectedAccess;
                    break;
                }
                default:
                    break;
            }
            pNext = pNext->pNext;
        }
    }
    return enabled;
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

    constexpr uint32_t kHicCopyDstLayoutMax = 50;
    VkImageLayout hicCopyDstLayoutStorage[kHicCopyDstLayoutMax] = {};
    props->fHic.copyDstLayoutCount = kHicCopyDstLayoutMax;
    props->fHic.pCopyDstLayouts = hicCopyDstLayoutStorage;

    props->fSubgroup = {};
    props->fSubgroup.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_SUBGROUP_PROPERTIES;
    AddToPNextChain(&props->fBase, &props->fSubgroup);

    const bool hasDriverProperties =
            physicalDeviceVersion >= VK_API_VERSION_1_2 ||
            extensions->hasExtension(VK_KHR_DRIVER_PROPERTIES_EXTENSION_NAME, 1);
    if (hasDriverProperties) {
        AddToPNextChain(&props->fBase, &props->fDriver);
    } else {
        SKIA_LOG_W("VK_KHR_driver_properties is not enabled, driver workarounds cannot "
                   "be correctly applied");
    }

    if (features.fGraphicsPipelineLibrary) {
        AddToPNextChain(&props->fBase, &props->fGpl);
    }

    if (features.fHostImageCopy) {
        AddToPNextChain(&props->fBase, &props->fHic);
    }

    VULKAN_CALL(vkInterface, GetPhysicalDeviceProperties2(physDev, &props->fBase));

    if (features.fHostImageCopy) {
        SkSpan<const VkImageLayout> dstLayouts(props->fHic.pCopyDstLayouts,
                                               props->fHic.copyDstLayoutCount);
        props->fHicHasShaderReadOnlyDstLayout =
                std::find(dstLayouts.begin(),
                          dstLayouts.end(),
                          VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL) != dstLayouts.end();
    }

    if (props->fDriver.driverID == 0) {
        bool isWindows = false;
#ifdef SK_BUILD_FOR_WIN
        isWindows = true;
#endif
        props->fDriver.driverID = static_cast<VkDriverId>(
                skia_rs_graphite_vk_core_fallback_driver_id(props->fBase.properties.vendorID,
                                                            isWindows));
    }
}

void VulkanCaps::applyDriverCorrectnessWorkarounds(const PhysicalDeviceProperties& properties) {
    RsPhysicalDeviceCapsInput rsInput{};
    rsInput.vendor_id = properties.fBase.properties.vendorID;
    rsInput.device_id = properties.fBase.properties.deviceID;
    rsInput.raw_driver_version = properties.fBase.properties.driverVersion;
    rsInput.driver_id = static_cast<uint32_t>(properties.fDriver.driverID);
    rsInput.max_draw_indirect_count = properties.fBase.properties.limits.maxDrawIndirectCount;
#ifdef SK_BUILD_FOR_WIN
    rsInput.is_windows = true;
#endif
#ifdef SK_BUILD_FOR_ANDROID
    rsInput.is_android = true;
#endif
    rsInput.android_api_version = get_android_api_version();

    RsEnabledFeaturesData rsFeat{};
    rsFeat.extended_dynamic_state = fUseBasicDynamicState;
    rsFeat.extended_dynamic_state_2 = fUseBasicDynamicState;
    rsFeat.vertex_input_dynamic_state = fUseVertexInputDynamicState;
    rsFeat.multisampled_render_to_single_sampled = fMSAARenderToSingleSampledSupport;

    RsVulkanCapsInitOutput rsOut{};
    skia_rs_graphite_vk_core_compute_caps_init(&rsInput, &rsFeat, nullptr, 0, &rsOut);

    if (rsOut.should_always_use_dedicated_image_memory) {
        fShouldAlwaysUseDedicatedImageMemory = true;
    }
    if (rsOut.sleep_after_lost_device_wait) {
        fSleepAfterLostDeviceWait = true;
    }
    if (rsOut.must_load_full_image_for_msaa) {
        fMustLoadFullImageForMSAA = true;
    }
    if (rsOut.attachment_size_policy == static_cast<uint8_t>(AttachmentSizePolicy::kExact)) {
        fAttachmentSizePolicy = AttachmentSizePolicy::kExact;
    }
    if (rsOut.avoid_msaa) {
        fAvoidMSAA = true;
    }
    if (!rsOut.use_basic_dynamic_state) {
        fUseBasicDynamicState = false;
    }
    if (!rsOut.use_vertex_input_dynamic_state) {
        fUseVertexInputDynamicState = false;
    }
    if (!rsOut.msaa_render_to_single_sampled_support) {
        fMSAARenderToSingleSampledSupport = false;
    }
    if (rsOut.must_leak_descriptor_pool_on_error) {
        fMustLeakDescriptorPoolOnError = true;
    }
#if defined(SK_BUILD_FOR_ANDROID)
    if (properties.fBase.properties.vendorID == skgpu::kImagination_VkVendor) {
        fShaderCaps->fSubgroupMaximalReconvergence = false;
    }
#endif
}

void VulkanCaps::initShaderCaps(const EnabledFeatures enabledFeatures,
                                const uint32_t vendorID,
                                const VkPhysicalDeviceSubgroupProperties& subgroupProperties) {
    RsPhysicalDeviceCapsInput rsInput{};
    rsInput.vendor_id = vendorID;
    rsInput.subgroup_supported_stages = subgroupProperties.supportedStages;
    rsInput.subgroup_supported_operations = subgroupProperties.supportedOperations;
    rsInput.disable_driver_correctness_workarounds = true;
    RsEnabledFeaturesData rsFeatures = to_rs_features(enabledFeatures);
    RsVulkanCapsInitOutput rsOut{};
    skia_rs_graphite_vk_core_compute_caps_init(&rsInput, &rsFeatures, nullptr, 0, &rsOut);

    fShaderCaps->fForceStd430ArrayLayout =
            fStorageBufferSupport && fResourceBindingReqs.fStorageBufferLayout == Layout::kStd430;
    fShaderCaps->fCannotUseRelaxedPrecisionOnImageSample =
            rsOut.shader_cannot_use_relaxed_precision_on_image_sample;
    fShaderCaps->fDualSourceBlendingSupport = rsOut.shader_dual_source_blending_support;
    fShaderCaps->fSubgroupSupport = rsOut.shader_subgroup_support;
    fShaderCaps->fSubgroupMaximalReconvergence = rsOut.shader_subgroup_maximal_reconvergence;
}

void VulkanCaps::initFormatTable(const skgpu::VulkanInterface* interface,
                                 VkPhysicalDevice physDev,
                                 const VkPhysicalDeviceProperties& properties,
                                 const EnabledFeatures& enabledFeatures) {
    for (int i = 0; i < kTextureFormatCount; ++i) {
        SkASSERT(!SkToBool(fFormatSupport[0][i].first) && !SkToBool(fFormatSupport[0][i].second));
        SkASSERT(!SkToBool(fFormatSupport[1][i].first) && !SkToBool(fFormatSupport[1][i].second));

        TextureFormat format = static_cast<TextureFormat>(i);
        if (skia_rs_graphite_vk_core_is_format_disabled_in_table(
                    static_cast<uint8_t>(format),
                    this->protectedSupport(),
                    properties.vendorID,
                    enabledFeatures.fFormatRGBA10x6WithoutYCbCrSampler)) {
            continue;
        }

        VkFormatProperties formatProperties;
        if (format == TextureFormat::kExternal) {
            formatProperties = {0, VK_FORMAT_FEATURE_SAMPLED_IMAGE_BIT, 0};
        } else {
            VULKAN_CALL(interface,
                        GetPhysicalDeviceFormatProperties(
                                physDev, TextureFormatToVkFormat(format), &formatProperties));
        }

        for (Tiling tiling : {Tiling::kOptimal, Tiling::kLinear}) {
            fFormatSupport[(int)tiling][i] =
                    this->getTextureSupport(interface, physDev, format, tiling, formatProperties);
        }
    }
}

std::pair<SkEnumBitMask<TextureUsage>, SkEnumBitMask<SampleCount>> VulkanCaps::getTextureSupport(
        const skgpu::VulkanInterface* interface,
        VkPhysicalDevice physDev,
        TextureFormat format,
        Tiling tiling,
        const VkFormatProperties& props) const {
    VkFormatFeatureFlags featureFlags =
            tiling == Tiling::kOptimal ? props.optimalTilingFeatures : props.linearTilingFeatures;

    RsTextureSupportQueryPlan qplan{};
    skia_rs_graphite_vk_core_plan_texture_support_queries(static_cast<uint8_t>(format),
                                                          static_cast<uint8_t>(tiling),
                                                          static_cast<uint32_t>(featureFlags),
                                                          this->supportsHostImageCopy(),
                                                          &qplan);

    bool efficientHostCopy = false;
    if (qplan.needs_host_copy_query) {
        efficientHostCopy = this->isEfficientWithHostCopy(
                interface, physDev, static_cast<VkFormat>(qplan.vk_format));
    }

    uint8_t optimalSamples = 0;
    if (qplan.needs_sample_count_query) {
        optimalSamples = static_cast<uint8_t>(
                this->getSupportedSampleCounts(interface,
                                               physDev,
                                               static_cast<VkFormat>(qplan.vk_format),
                                               qplan.render_usage_flags)
                        .value());
    }

    RsFormatSupportPair pair{};
    skia_rs_graphite_vk_core_compute_texture_support(static_cast<uint8_t>(format),
                                                     static_cast<uint8_t>(tiling),
                                                     static_cast<uint32_t>(featureFlags),
                                                     optimalSamples,
                                                     efficientHostCopy,
                                                     this->msaaRenderToSingleSampledSupport(),
                                                     &pair);

    return {static_cast<TextureUsage>(pair.usage), static_cast<SampleCount>(pair.sample_counts)};
}

std::pair<SkEnumBitMask<TextureUsage>, Tiling> VulkanCaps::getTextureUsage(
        const TextureInfo& info) const {
    const auto& vkInfo = TextureInfoPriv::Get<VulkanTextureInfo>(info);
    RsVulkanTextureInfoData rsInfo = to_rs_tex_info(vkInfo);
    RsTextureUsageAndTiling out{};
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
    RsVulkanTextureInfoData rsOut{};
    skia_rs_graphite_vk_core_build_default_texture_info(
            static_cast<uint8_t>(usage.value()),
            static_cast<uint8_t>(format),
            static_cast<uint8_t>(sampleCount),
            mipmapped == Mipmapped::kYes,
            isProtected == Protected::kYes,
            discardable == Discardable::kYes,
            fSupportsMemorylessAttachments,
            &rsOut);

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
    VkImageFormatProperties properties{};
    VkResult baseResult;
    VULKAN_CALL_RESULT_NOCHECK(interface,
                               baseResult,
                               GetPhysicalDeviceImageFormatProperties(physDev,
                                                                      format,
                                                                      VK_IMAGE_TYPE_2D,
                                                                      VK_IMAGE_TILING_OPTIMAL,
                                                                      usage,
                                                                      0,
                                                                      &properties));
    if (baseResult != VK_SUCCESS) {
        SKIA_LOG_W("Vulkan call GetPhysicalDeviceImageFormatProperties failed: %d", baseResult);
        return {};
    }

    uint32_t rawSampleCounts = properties.sampleCounts;
    bool msrtssQueryPerformed = false;
    VkResult msrtssResult = VK_SUCCESS;
    uint32_t msrtssSampleCounts = VK_SAMPLE_COUNT_1_BIT;

    RsSampleCountsFilterResult pre{};
    skia_rs_graphite_vk_core_filter_supported_sample_counts(
            static_cast<int32_t>(baseResult),
            rawSampleCounts,
            this->avoidMSAA(),
            this->msaaRenderToSingleSampledSupport(),
            false,
            VK_SUCCESS,
            0,
            &pre);

    if (this->msaaRenderToSingleSampledSupport() && pre.sample_counts > VK_SAMPLE_COUNT_1_BIT) {
        msrtssQueryPerformed = true;
        VkImageFormatProperties msrtssProps{};
        msrtssProps.sampleCounts = VK_SAMPLE_COUNT_1_BIT;
        VULKAN_CALL_RESULT_NOCHECK(
                interface,
                msrtssResult,
                GetPhysicalDeviceImageFormatProperties(
                        physDev,
                        format,
                        VK_IMAGE_TYPE_2D,
                        VK_IMAGE_TILING_OPTIMAL,
                        usage,
                        VK_IMAGE_CREATE_MULTISAMPLED_RENDER_TO_SINGLE_SAMPLED_BIT_EXT,
                        &msrtssProps));
        msrtssSampleCounts = msrtssProps.sampleCounts;
        if (msrtssResult != VK_SUCCESS && msrtssResult != VK_ERROR_FORMAT_NOT_SUPPORTED) {
            SKIA_LOG_W("Vulkan call GetPhysicalDeviceImageFormatProperties failed for msaa: %d",
                       msrtssResult);
            return {};
        }
    }

    RsSampleCountsFilterResult finalRes{};
    skia_rs_graphite_vk_core_filter_supported_sample_counts(
            static_cast<int32_t>(baseResult),
            rawSampleCounts,
            this->avoidMSAA(),
            this->msaaRenderToSingleSampledSupport(),
            msrtssQueryPerformed,
            static_cast<int32_t>(msrtssResult),
            msrtssSampleCounts,
            &finalRes);
    if (finalRes.failed) {
        return {};
    }
    if (finalRes.msrtss_inconsistent) {
        SKIA_LOG_W("Inconsistent MSAA rendering support in the presence of "
                   "VK_EXT_multisampled_render_to_single_sampled (Supported MSAA bits: %#X vs "
                   "with MSRTSS: %#X)",
                   pre.sample_counts,
                   msrtssResult == VK_ERROR_FORMAT_NOT_SUPPORTED ? 0 : msrtssSampleCounts);
    }

    return static_cast<SampleCount>(finalRes.sample_counts);
}

bool VulkanCaps::isEfficientWithHostCopy(const skgpu::VulkanInterface* interface,
                                         VkPhysicalDevice physDev,
                                         VkFormat format) const {
    if (!this->supportsHostImageCopy() || format == VK_FORMAT_UNDEFINED) {
        return false;
    }

    VkHostImageCopyDevicePerformanceQuery perfQuery = {};
    perfQuery.sType = VK_STRUCTURE_TYPE_HOST_IMAGE_COPY_DEVICE_PERFORMANCE_QUERY_EXT;

    VkPhysicalDeviceImageFormatInfo2 imageFormatInfo = {};
    imageFormatInfo.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_IMAGE_FORMAT_INFO_2;
    imageFormatInfo.format = format;
    imageFormatInfo.type = VK_IMAGE_TYPE_2D;
    imageFormatInfo.tiling = VK_IMAGE_TILING_OPTIMAL;
    imageFormatInfo.usage = VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT |
                            VK_IMAGE_USAGE_SAMPLED_BIT | VK_IMAGE_USAGE_HOST_TRANSFER_BIT;
    imageFormatInfo.flags = 0;

    VkImageFormatProperties2 imageFormatProperties2 = {};
    imageFormatProperties2.sType = VK_STRUCTURE_TYPE_IMAGE_FORMAT_PROPERTIES_2;
    imageFormatProperties2.pNext = &perfQuery;

    bool isEfficient = false;
    if (VULKAN_CALL(interface,
                    GetPhysicalDeviceImageFormatProperties2(
                            physDev, &imageFormatInfo, &imageFormatProperties2)) == VK_SUCCESS) {
        isEfficient = perfQuery.identicalMemoryLayout;
    }
    return isEfficient;
}

UniqueKey VulkanCaps::makeGraphicsPipelineKey(const GraphicsPipelineDesc& pipelineDesc,
                                              const RenderPassDesc& renderPassDesc) const {
    RsRenderPassCoreDesc rp = to_rs_rp(renderPassDesc);
    uint32_t words[4] = {};
    skia_rs_graphite_vk_core_encode_graphics_pipeline_key(
            static_cast<uint32_t>(pipelineDesc.renderStepID()),
            pipelineDesc.paintParamsID().asUInt(),
            &rp,
            words);

    UniqueKey pipelineKey;
    {
        UniqueKey::Builder builder(&pipelineKey, get_vk_pipeline_domain(), 4, "GraphicsPipeline");
        for (int i = 0; i < 4; ++i) {
            builder[i] = words[i];
        }
        builder.finish();
    }
    return pipelineKey;
}

bool VulkanCaps::extractGraphicsDescs(const UniqueKey& key,
                                      GraphicsPipelineDesc* pipelineDesc,
                                      RenderPassDesc* renderPassDesc,
                                      const RendererProvider* rendererProvider) const {
    SkASSERT(key.domain() == get_vk_pipeline_domain());
    SkASSERT(key.dataSize() == 4 * 4);

    RsExtractedGraphicsDescs extracted{};
    skia_rs_graphite_vk_core_decode_graphics_pipeline_key(
            key.data(),
            static_cast<uint8_t>(this->getDstReadStrategy()),
            this->avoidMSAA(),
            this->avoidDepthMode(),
            &extracted);

    SkASSERT(RenderStep::IsValidRenderStepID(extracted.render_step_id));
    *pipelineDesc = GraphicsPipelineDesc(
            static_cast<RenderStep::RenderStepID>(extracted.render_step_id),
            UniquePaintParamsID(extracted.paint_params_id));

    if (!extracted.valid) {
        *renderPassDesc = {};
        return false;
    }

    apply_rs_rp(extracted.render_pass, renderPassDesc);
    return true;
}

UniqueKey VulkanCaps::makeComputePipelineKey(const ComputePipelineDesc& pipelineDesc) const {
    UniqueKey pipelineKey;
    {
        static const skgpu::UniqueKey::Domain kComputePipelineDomain = UniqueKey::GenerateDomain();
        UniqueKey::Builder builder(&pipelineKey, kComputePipelineDomain, 1, "ComputePipeline");
        builder[0] = pipelineDesc.computeStep()->uniqueID();
        builder.finish();
    }
    return pipelineKey;
}

void VulkanCaps::buildKeyForTexture(SkISize dimensions,
                                    const TextureInfo& info,
                                    ResourceType type,
                                    GraphiteResourceKey* key) const {
    SkASSERT(!dimensions.isEmpty());
    const auto& vkInfo = TextureInfoPriv::Get<VulkanTextureInfo>(info);
    static_assert(VK_FORMAT_MAX_ENUM == 0x7FFFFFFF);
    SkASSERT(vkInfo.fFormat != VK_FORMAT_UNDEFINED || vkInfo.fYcbcrConversionInfo.isValid());

    RsVulkanTextureInfoData rsInfo = to_rs_tex_info(vkInfo);
    RsTextureResourceKeyWords encoded{};
    skia_rs_graphite_vk_core_build_texture_resource_key(
            dimensions.width(), dimensions.height(), &rsInfo, &encoded);

    GraphiteResourceKey::Builder builder(key, type, encoded.count);
    for (uint16_t i = 0; i < encoded.count; ++i) {
        builder[i] = encoded.words[i];
    }
}

DstReadStrategy VulkanCaps::getDstReadStrategy() const {
    SkASSERT(!this->shaderCaps()->fFBFetchSupport);
    return static_cast<DstReadStrategy>(skia_rs_graphite_vk_core_get_dst_read_strategy());
}

ImmutableSamplerInfo VulkanCaps::getImmutableSamplerInfo(const TextureInfo& textureInfo) const {
    const auto& vkInfo = TextureInfoPriv::Get<VulkanTextureInfo>(textureInfo);
    RsVulkanTextureInfoData rsInfo = to_rs_tex_info(vkInfo);
    RsImmutableSamplerInfoData out{};
    skia_rs_graphite_vk_core_get_immutable_sampler_info(&rsInfo, &out);

    ImmutableSamplerInfo info;
    info.fNonFormatYcbcrConversionInfo = out.non_format_ycbcr_conversion_info;
    info.fFormat = out.format;
    return info;
}

std::string VulkanCaps::toString(const ImmutableSamplerInfo& immutableSamplerInfo) const {
    return VulkanYcbcrConversion::InfoToString(
            VulkanYcbcrConversion::FromImmutableSamplerInfo(immutableSamplerInfo));
}

}  // namespace skgpu::graphite
