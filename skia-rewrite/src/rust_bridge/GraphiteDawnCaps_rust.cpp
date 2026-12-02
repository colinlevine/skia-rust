/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.27 C++/Rust FFI bridge (Graphite Dawn Caps, Utils, TextureInfo,
// BackendTexture):
// Replaces 4 C++ files under `src/gpu/graphite/dawn/`:
//   DawnCaps.cpp
//   DawnGraphiteUtils.cpp
//   DawnTextureInfo.cpp
//   DawnBackendTexture.cpp

#include "include/core/SkContext.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/ShaderErrorHandler.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/dawn/DawnBackendContext.h"
#include "include/gpu/graphite/dawn/DawnGraphiteTypes.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTArray.h"
#include "src/core/SkContextPriv.h"
#include "src/gpu/SwizzlePriv.h"
#include "src/gpu/graphite/BackendTexturePriv.h"
#include "src/gpu/graphite/ComputePipelineDesc.h"
#include "src/gpu/graphite/ContextPriv.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/GraphiteResourceKey.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/dawn/DawnCaps.h"
#include "src/gpu/graphite/dawn/DawnGraphicsPipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphiteUtils.h"
#include "src/gpu/graphite/dawn/DawnQueueManager.h"
#include "src/gpu/graphite/dawn/DawnSharedContext.h"
#include "src/sksl/SkSLUtil.h"

#include "webgpu/webgpu_cpp.h"  // NO_G3_REWRITE

#include <cstdint>
#include <limits>
#include <string>
#include <vector>

#if defined(__EMSCRIPTEN__)
#include <emscripten/version.h>
#endif

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kUnsupported) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kRGBA8) == 19);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kExternal) == 46);
static_assert(static_cast<uint8_t>(skgpu::graphite::TextureFormat::kD32F_S8) == 51);
static_assert(skgpu::graphite::kTextureFormatCount == 52);
static_assert(static_cast<uint32_t>(wgpu::TextureFormat::Undefined) == 0x00000000);
static_assert(static_cast<uint32_t>(wgpu::TextureFormat::R8Unorm) == 0x00000001);
static_assert(static_cast<uint32_t>(wgpu::TextureFormat::RGBA8Unorm) == 0x00000016);
static_assert(static_cast<uint32_t>(wgpu::TextureFormat::BGRA8Unorm) == 0x0000001B);
static_assert(static_cast<uint32_t>(wgpu::TextureFormat::Depth24PlusStencil8) == 0x0000002F);
static_assert(static_cast<uint32_t>(wgpu::TextureFormat::ETC2RGB8Unorm) == 0x00000040);
#if !defined(__EMSCRIPTEN__)
static_assert(static_cast<uint32_t>(wgpu::TextureFormat::R8BG8Biplanar420Unorm) == 0x00050000);
static_assert(static_cast<uint32_t>(wgpu::TextureFormat::OpaqueYCbCrAndroid) == 0x00050007);
static_assert(static_cast<uint32_t>(wgpu::TextureAspect::Plane0Only) == 0x00050000);
static_assert(static_cast<uint32_t>(wgpu::LoadOp::ExpandResolveTexture) == 0x00050003);
static_assert(static_cast<uint64_t>(wgpu::TextureUsage::TransientAttachment) == 0x20);
#endif
static_assert(static_cast<uint32_t>(wgpu::TextureAspect::All) == 0x00000001);
static_assert(static_cast<uint64_t>(wgpu::TextureUsage::CopySrc) == 0x01);
static_assert(static_cast<uint64_t>(wgpu::TextureUsage::CopyDst) == 0x02);
static_assert(static_cast<uint64_t>(wgpu::TextureUsage::TextureBinding) == 0x04);
static_assert(static_cast<uint64_t>(wgpu::TextureUsage::StorageBinding) == 0x08);
static_assert(static_cast<uint64_t>(wgpu::TextureUsage::RenderAttachment) == 0x10);
static_assert(static_cast<uint32_t>(wgpu::LoadOp::Undefined) == 0);
static_assert(static_cast<uint32_t>(wgpu::LoadOp::Load) == 1);
static_assert(static_cast<uint32_t>(wgpu::LoadOp::Clear) == 2);
static_assert(static_cast<uint32_t>(wgpu::StoreOp::Undefined) == 0);
static_assert(static_cast<uint32_t>(wgpu::StoreOp::Store) == 1);
static_assert(static_cast<uint32_t>(wgpu::StoreOp::Discard) == 2);
static_assert(static_cast<uint32_t>(wgpu::BackendType::Metal) == 5);
static_assert(static_cast<uint32_t>(wgpu::BackendType::Vulkan) == 6);
static_assert(static_cast<uint32_t>(wgpu::BackendType::OpenGL) == 7);
static_assert(static_cast<uint32_t>(wgpu::BackendType::OpenGLES) == 8);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kExact) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kApprox) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::Caps::AttachmentSizePolicy::kMSAARenderArea) == 2);

namespace {

struct RsYcbcrVkDescriptor {
    uint32_t vk_format;
    uint32_t vk_ycbcr_model;
    uint32_t vk_ycbcr_range;
    uint32_t vk_component_swizzle_red;
    uint32_t vk_component_swizzle_green;
    uint32_t vk_component_swizzle_blue;
    uint32_t vk_component_swizzle_alpha;
    uint32_t vk_x_chroma_offset;
    uint32_t vk_y_chroma_offset;
    uint32_t vk_chroma_filter;
    uint32_t force_explicit_reconstruction;
    uint64_t external_format;
};

struct RsImmutableSamplerInfo {
    uint32_t non_format_ycbcr_conversion_info;
    uint64_t format;
};

struct RsDawnTextureInfoData {
    uint8_t sample_count;
    uint8_t mipmapped;
    uint32_t format;
    uint32_t view_format;
    uint64_t usage;
    uint32_t aspect;
    uint32_t slice;
    RsYcbcrVkDescriptor ycbcr;
};

struct RsShaderCompilationMessage {
    uint32_t msg_type;
    uint64_t line_num;
    uint64_t line_pos;
    const uint8_t* message_ptr;
    size_t message_len;
};

struct RsDawnDeviceCapsInput {
    uint32_t max_texture_dimension_2d;
    uint32_t min_uniform_buffer_offset_alignment;
    uint32_t min_storage_buffer_offset_alignment;
    uint32_t max_inter_stage_shader_variables;
    uint32_t max_immediate_size;
    uint64_t max_storage_buffer_binding_size;
    uint32_t max_storage_buffers_in_vertex_stage;
    uint32_t max_storage_buffers_in_fragment_stage;
    uint32_t min_texel_copy_buffer_row_alignment;
    uint32_t backend_type;
    uint32_t feature_bits;
    uint8_t has_tick;
    uint8_t has_subgroup_id_wgsl;
};

struct RsDawnCapsInitOutput {
    int32_t max_texture_size;
    uint32_t required_transfer_buffer_alignment;
    uint32_t required_uniform_buffer_alignment;
    uint32_t required_storage_buffer_alignment;
    int32_t max_varyings;
    uint32_t texture_data_row_bytes_alignment;

    uint8_t supports_half_precision;
    uint32_t backend_api;
    uint8_t uniform_buffer_layout;
    uint8_t storage_buffer_layout;
    uint8_t separate_texture_and_sampler_binding;
    uint8_t use_push_constants_for_intrinsic_constants;
    uint32_t uniforms_set_idx;
    uint32_t texture_sampler_set_idx;
    uint32_t intrinsic_buffer_binding;
    uint32_t combined_uniform_buffer_binding;
    uint32_t storage_buffer_binding;
    int32_t max_storage_buffer_bytes;

    uint8_t storage_buffer_support;
    uint8_t draw_buffer_can_be_mapped;
    uint8_t compute_support;
    uint8_t clamp_to_border_support;
    uint8_t buffer_maps_are_async;
    uint8_t draw_buffer_can_be_mapped_for_readback;
    uint8_t msaa_render_to_single_sampled_support;

    uint64_t supported_transient_attachment_usage;
    uint8_t has_resolve_texture_load_op;
    uint32_t resolve_texture_load_op;
    uint8_t supports_partial_load_resolve;
    uint8_t supports_render_pass_render_area;
    uint32_t discard_load_op;
    uint32_t discard_store_op;
    uint8_t emulate_load_store_resolve;
    uint8_t attachment_size_policy;
    uint8_t has_attachment_size_policy_override;

    uint8_t supports_command_buffer_timestamps;
    uint32_t supported_gpu_stats;

    uint8_t allow_cpu_sync;
    uint8_t use_async_pipeline_creation;
    uint8_t allow_scoped_error_checks;
    uint8_t full_compressed_upload_size_must_align_to_block_dims;
};

struct RsDawnShaderCapsOutput {
    uint8_t infinity_support;
    uint8_t dual_source_blending_support;
    uint8_t fb_fetch_support;
    uint8_t subgroup_support;
    uint8_t subgroup_maximal_reconvergence;
};

struct RsDawnFormatSupportEntry {
    uint8_t supported_usage;
    uint8_t supported_sample_counts;
};

struct RsDawnTextureUsageResult {
    uint8_t usage;
    uint8_t tiling;
};

struct RsExtractedDawnGraphicsDescs {
    uint8_t valid;
    uint32_t render_step_id;
    uint32_t paint_params_id;

    uint8_t color_format;
    uint8_t color_load_op;
    uint8_t color_store_op;
    uint8_t color_sample_count;

    uint8_t has_depth_stencil;
    uint8_t depth_stencil_format;
    uint8_t depth_stencil_load_op;
    uint8_t depth_stencil_store_op;
    uint8_t depth_stencil_sample_count;

    uint8_t has_resolve;
    uint8_t resolve_format;
    uint8_t resolve_load_op;
    uint8_t resolve_store_op;
    uint8_t resolve_sample_count;

    uint8_t sample_count;
    uint16_t write_swizzle_key;
    uint8_t dst_read_strategy;
};

struct RsTextureResourceKeyWords {
    uint16_t count;
    uint32_t words[7];
};

extern "C" {
uint8_t skia_rs_graphite_dawn_format_to_texture_format(uint32_t wgpu_format);
uint32_t skia_rs_graphite_dawn_texture_format_to_dawn_format(uint8_t format);
uint32_t skia_rs_graphite_dawn_texture_format_support(uint32_t feature_bits, uint32_t wgpu_format);
uint8_t skia_rs_graphite_dawn_check_shader_compilation(const RsShaderCompilationMessage* messages,
                                                       size_t count,
                                                       uint8_t* out_err_buf,
                                                       size_t out_err_cap,
                                                       size_t* out_err_len);

uint8_t skia_rs_graphite_dawn_ycbcr_are_equivalent(const RsYcbcrVkDescriptor* a,
                                                   const RsYcbcrVkDescriptor* b);
uint8_t skia_rs_graphite_dawn_ycbcr_is_valid(const RsYcbcrVkDescriptor* desc);
uint8_t skia_rs_graphite_dawn_ycbcr_uses_external_format(const RsYcbcrVkDescriptor* desc);
void skia_rs_graphite_dawn_ycbcr_to_immutable_sampler_info(const RsYcbcrVkDescriptor* desc,
                                                           RsImmutableSamplerInfo* out);
void skia_rs_graphite_dawn_ycbcr_from_immutable_sampler_info(RsImmutableSamplerInfo info,
                                                             RsYcbcrVkDescriptor* out);
size_t skia_rs_graphite_dawn_format_immutable_sampler_info(RsImmutableSamplerInfo info,
                                                           uint8_t* out_buf,
                                                           size_t out_cap);

void skia_rs_graphite_dawn_texture_info_from_props(uint32_t sample_count_raw,
                                                   uint32_t mip_level_count,
                                                   uint32_t format,
                                                   uint64_t usage,
                                                   RsDawnTextureInfoData* out);
uint8_t skia_rs_graphite_dawn_texture_info_view_format(const RsDawnTextureInfoData* info);
size_t skia_rs_graphite_dawn_texture_info_to_backend_string(const RsDawnTextureInfoData* info,
                                                            uint8_t* out_buf,
                                                            size_t out_cap);
uint8_t skia_rs_graphite_dawn_texture_info_is_compatible(const RsDawnTextureInfoData* lhs,
                                                         const RsDawnTextureInfoData* rhs,
                                                         uint8_t require_exact);
uint64_t skia_rs_graphite_dawn_strip_copy_usage(uint64_t usage);
uint8_t skia_rs_graphite_dawn_is_valid_plane_aspect(uint32_t aspect);

void skia_rs_graphite_dawn_caps_init(const RsDawnDeviceCapsInput* input,
                                     RsDawnCapsInitOutput* out);
void skia_rs_graphite_dawn_shader_caps_init(const RsDawnDeviceCapsInput* input,
                                            RsDawnShaderCapsOutput* out);
void skia_rs_graphite_dawn_caps_init_format_table(uint32_t feature_bits,
                                                  uint8_t msaa_rtss,
                                                  RsDawnFormatSupportEntry* out_entries,
                                                  size_t out_count);
void skia_rs_graphite_dawn_caps_get_texture_usage(const RsDawnTextureInfoData* info,
                                                  uint8_t view_tf,
                                                  uint8_t msaa_rtss,
                                                  RsDawnTextureUsageResult* out);
void skia_rs_graphite_dawn_caps_get_default_texture_info(uint8_t usage,
                                                         uint8_t format,
                                                         uint8_t sample_count,
                                                         uint8_t mipmapped,
                                                         uint8_t discardable,
                                                         uint64_t supported_transient_usage,
                                                         uint8_t emulate_load_store_resolve,
                                                         RsDawnTextureInfoData* out);
void skia_rs_graphite_dawn_caps_get_depth_attachment_dims(uint32_t dawn_format,
                                                          uint32_t dawn_aspect,
                                                          int32_t color_w,
                                                          int32_t color_h,
                                                          int32_t* out_w,
                                                          int32_t* out_h);
uint32_t skia_rs_graphite_dawn_caps_get_rp_desc_key(uint8_t color_format,
                                                    uint8_t color_sample_count,
                                                    uint8_t ds_format,
                                                    uint8_t ds_sample_count,
                                                    uint8_t resolve_format,
                                                    uint8_t resolve_load_op,
                                                    uint8_t load_op_affects_msaa,
                                                    uint8_t additional_flag);
void skia_rs_graphite_dawn_caps_make_graphics_pipeline_key(uint32_t render_step_id,
                                                           uint32_t paint_params_id,
                                                           uint8_t color_format,
                                                           uint8_t color_sample_count,
                                                           uint8_t ds_format,
                                                           uint8_t ds_sample_count,
                                                           uint8_t resolve_format,
                                                           uint8_t resolve_load_op,
                                                           uint8_t load_op_affects_msaa,
                                                           uint16_t write_swizzle_key,
                                                           uint32_t* out_words);
void skia_rs_graphite_dawn_caps_extract_graphics_descs(const uint32_t* raw_key_data,
                                                       uint8_t avoid_msaa,
                                                       uint8_t avoid_depth_mode,
                                                       uint8_t dst_read_strategy,
                                                       RsExtractedDawnGraphicsDescs* out);
void skia_rs_graphite_dawn_caps_build_texture_key(int32_t width,
                                                  int32_t height,
                                                  const RsDawnTextureInfoData* info,
                                                  RsTextureResourceKeyWords* out);
}  // extern "C"

#if !defined(__EMSCRIPTEN__)
RsYcbcrVkDescriptor to_rs_ycbcr(const wgpu::YCbCrVkDescriptor& d) {
    return RsYcbcrVkDescriptor{
            d.vkFormat,
            d.vkYCbCrModel,
            d.vkYCbCrRange,
            d.vkComponentSwizzleRed,
            d.vkComponentSwizzleGreen,
            d.vkComponentSwizzleBlue,
            d.vkComponentSwizzleAlpha,
            d.vkXChromaOffset,
            d.vkYChromaOffset,
            static_cast<uint32_t>(d.vkChromaFilter),
            static_cast<uint32_t>(d.forceExplicitReconstruction),
            d.externalFormat,
    };
}

wgpu::YCbCrVkDescriptor from_rs_ycbcr(const RsYcbcrVkDescriptor& d) {
    wgpu::YCbCrVkDescriptor out{};
    out.vkFormat = d.vk_format;
    out.vkYCbCrModel = d.vk_ycbcr_model;
    out.vkYCbCrRange = d.vk_ycbcr_range;
    out.vkComponentSwizzleRed = d.vk_component_swizzle_red;
    out.vkComponentSwizzleGreen = d.vk_component_swizzle_green;
    out.vkComponentSwizzleBlue = d.vk_component_swizzle_blue;
    out.vkComponentSwizzleAlpha = d.vk_component_swizzle_alpha;
    out.vkXChromaOffset = d.vk_x_chroma_offset;
    out.vkYChromaOffset = d.vk_y_chroma_offset;
    out.vkChromaFilter = static_cast<wgpu::FilterMode>(d.vk_chroma_filter);
    out.forceExplicitReconstruction = d.force_explicit_reconstruction != 0;
    out.externalFormat = d.external_format;
    return out;
}
#endif

RsDawnTextureInfoData to_rs_texture_info(const skgpu::graphite::DawnTextureInfo& info) {
    RsDawnTextureInfoData out{};
    out.sample_count = static_cast<uint8_t>(info.fSampleCount);
    out.mipmapped = info.fMipmapped == skgpu::Mipmapped::kYes ? 1 : 0;
    out.format = static_cast<uint32_t>(info.fFormat);
    out.view_format = static_cast<uint32_t>(info.fViewFormat);
    out.usage = static_cast<uint64_t>(info.fUsage);
    out.aspect = static_cast<uint32_t>(info.fAspect);
    out.slice = info.fSlice;
#if !defined(__EMSCRIPTEN__)
    out.ycbcr = to_rs_ycbcr(info.fYcbcrVkDescriptor);
#endif
    return out;
}

uint32_t query_device_feature_bits(const wgpu::Device& device) {
    uint32_t bits = 0;
    auto check = [&](wgpu::FeatureName f, uint32_t bit) {
        if (device.HasFeature(f)) {
            bits |= bit;
        }
    };
    check(wgpu::FeatureName::CoreFeaturesAndLimits, 1u << 0);
    check(wgpu::FeatureName::TextureFormatsTier1, 1u << 1);
    check(wgpu::FeatureName::TextureFormatsTier2, 1u << 2);
    check(wgpu::FeatureName::BGRA8UnormStorage, 1u << 3);
    check(wgpu::FeatureName::Float32Filterable, 1u << 4);
    check(wgpu::FeatureName::Float32Blendable, 1u << 5);
    check(wgpu::FeatureName::RG11B10UfloatRenderable, 1u << 6);
    check(wgpu::FeatureName::TextureCompressionBC, 1u << 7);
    check(wgpu::FeatureName::TextureCompressionETC2, 1u << 8);
    check(wgpu::FeatureName::ShaderF16, 1u << 11);
    check(wgpu::FeatureName::TimestampQuery, 1u << 19);
    check(wgpu::FeatureName::DualSourceBlending, 1u << 20);
#if !defined(__EMSCRIPTEN__)
    check(wgpu::FeatureName::Unorm16TextureFormats, 1u << 9);
    check(wgpu::FeatureName::YCbCrVulkanSamplers, 1u << 10);
    check(wgpu::FeatureName::BufferMapExtendedUsages, 1u << 12);
    check(wgpu::FeatureName::MSAARenderToSingleSampled, 1u << 13);
    check(wgpu::FeatureName::TransientAttachments, 1u << 14);
    check(wgpu::FeatureName::DawnLoadResolveTexture, 1u << 15);
    check(wgpu::FeatureName::DawnPartialLoadResolveTexture, 1u << 16);
    check(wgpu::FeatureName::RenderPassRenderArea, 1u << 17);
    check(wgpu::FeatureName::DawnAllowUndefinedLoadStoreOp, 1u << 18);
    check(wgpu::FeatureName::FramebufferFetch, 1u << 21);
    check(wgpu::FeatureName::Subgroups, 1u << 22);
    check(wgpu::FeatureName::DawnTexelCopyBufferRowAlignment, 1u << 23);
#endif
    return bits;
}

skgpu::UniqueKey::Domain get_pipeline_domain() {
    static const skgpu::UniqueKey::Domain kDawnGraphicsPipelineDomain =
            skgpu::UniqueKey::GenerateDomain();
    return kDawnGraphicsPipelineDomain;
}

}  // namespace

// ============================================================================
// 1. DawnGraphiteUtils (`src/gpu/graphite/dawn/DawnGraphiteUtils.cpp`)
// ============================================================================

namespace SkContexts {
std::unique_ptr<SkContext> MakeGraphite(const skgpu::graphite::DawnBackendContext& dawnContext,
                                        const SkContextOptions& contextOptions,
                                        const skgpu::graphite::ContextOptions& graphiteOptions) {
    auto context = skgpu::graphite::ContextFactory::MakeDawn(dawnContext, graphiteOptions);
    if (!context) {
        return nullptr;
    }
    return SkContextCtorAccessor::MakeContext(
            contextOptions, skgpu::graphite::ContextPriv::AsGPUContext(std::move(context)));
}
}  // namespace SkContexts

namespace skgpu::graphite {

namespace ContextFactory {
std::unique_ptr<Context> MakeDawn(const DawnBackendContext& backendContext,
                                  const ContextOptions& options) {
    sk_sp<SharedContext> sharedContext = DawnSharedContext::Make(backendContext, options);
    if (!sharedContext) {
        return nullptr;
    }

    auto queueManager =
            std::make_unique<DawnQueueManager>(backendContext.fQueue, sharedContext.get());
    if (!queueManager) {
        return nullptr;
    }

    auto context = ContextCtorAccessor::MakeContext(
            std::move(sharedContext), std::move(queueManager), options);
    SkASSERT(context);
    return context;
}
}  // namespace ContextFactory

SkEnumBitMask<DawnFormatFlag> DawnTextureFormatSupport(wgpu::Device device,
                                                       wgpu::TextureFormat format) {
    uint32_t bits = query_device_feature_bits(device);
    uint32_t flags = skia_rs_graphite_dawn_texture_format_support(
            bits, static_cast<uint32_t>(format));
    return static_cast<DawnFormatFlag>(flags);
}

TextureFormat DawnFormatToTextureFormat(wgpu::TextureFormat format) {
    return static_cast<TextureFormat>(
            skia_rs_graphite_dawn_format_to_texture_format(static_cast<uint32_t>(format)));
}

wgpu::TextureFormat TextureFormatToDawnFormat(TextureFormat format) {
    return static_cast<wgpu::TextureFormat>(
            skia_rs_graphite_dawn_texture_format_to_dawn_format(static_cast<uint8_t>(format)));
}

static bool check_shader_module([[maybe_unused]] const DawnSharedContext* sharedContext,
                                wgpu::ShaderModule* module,
                                const char* shaderText,
                                ShaderErrorHandler* errorHandler) {
#if defined(__EMSCRIPTEN__) &&                                                                    \
        ((__EMSCRIPTEN_major__ < 3 || (__EMSCRIPTEN_major__ == 3 && __EMSCRIPTEN_minor__ < 1) ||  \
          (__EMSCRIPTEN_major__ == 3 && __EMSCRIPTEN_minor__ == 1 && __EMSCRIPTEN_tiny__ < 51)))
    return true;
#else
    struct Handler {
        SK_ONLY_STACK_ALLOCATABLE;
        static void Fn(WGPUCompilationInfoRequestStatus status,
                       const WGPUCompilationInfo* info,
                       void* userdata) {
            Handler* self = reinterpret_cast<Handler*>(userdata);
            SkASSERT(status == WGPUCompilationInfoRequestStatus_Success);

            std::vector<RsShaderCompilationMessage> msgs;
            msgs.reserve(info->messageCount);
            for (size_t i = 0; i < info->messageCount; ++i) {
                const WGPUCompilationMessage& entry = SK_UNSAFE_TODO(info->messages[i]);
                msgs.push_back(RsShaderCompilationMessage{
                        static_cast<uint32_t>(entry.type),
                        entry.lineNum,
                        entry.linePos,
                        reinterpret_cast<const uint8_t*>(entry.message.data),
                        entry.message.length,
                });
            }

            size_t needed = 0;
            uint8_t ok = skia_rs_graphite_dawn_check_shader_compilation(
                    msgs.data(), msgs.size(), nullptr, 0, &needed);
            self->fSuccess = ok != 0;
            if (!self->fSuccess) {
                std::string errors(needed, '\0');
                size_t dummy = 0;
                skia_rs_graphite_dawn_check_shader_compilation(
                        msgs.data(),
                        msgs.size(),
                        reinterpret_cast<uint8_t*>(errors.data()),
                        errors.size(),
                        &dummy);
                self->fErrorHandler->compileError(
                        self->fShaderText, errors.c_str(), /*shaderWasCached=*/false);
            }
        }

        const char* fShaderText;
        ShaderErrorHandler* fErrorHandler;
        bool fSuccess = false;
    };

    Handler handler;
    handler.fShaderText = shaderText;
    handler.fErrorHandler = errorHandler;
#if defined(__EMSCRIPTEN__)
    module->GetCompilationInfo(&Handler::Fn, &handler);
#else
    wgpu::FutureWaitInfo waitInfo{};
    waitInfo.future = module->GetCompilationInfo(
            wgpu::CallbackMode::WaitAnyOnly,
            [handlerPtr = &handler](wgpu::CompilationInfoRequestStatus status,
                                    const wgpu::CompilationInfo* info) {
                Handler::Fn(static_cast<WGPUCompilationInfoRequestStatus>(status),
                            reinterpret_cast<const WGPUCompilationInfo*>(info),
                            handlerPtr);
            });

    const auto& instance = static_cast<const DawnSharedContext*>(sharedContext)->instance();
    [[maybe_unused]] auto status =
            instance.WaitAny(1, &waitInfo, /*timeoutNS=*/std::numeric_limits<uint64_t>::max());
    SkASSERT(status == wgpu::WaitStatus::Success);
#endif
    return handler.fSuccess;
#endif
}

bool DawnCompileWGSLShaderModule(const DawnSharedContext* sharedContext,
                                 const char* label,
                                 const SkSL::NativeShader& wgsl,
                                 wgpu::ShaderModule* module,
                                 ShaderErrorHandler* errorHandler) {
#if defined(__EMSCRIPTEN__)
    wgpu::ShaderModuleWGSLDescriptor wgslDesc;
#else
    wgpu::ShaderSourceWGSL wgslDesc;
#endif
    wgslDesc.code = wgsl.fText.c_str();

    wgpu::ShaderModuleDescriptor desc;
    desc.nextInChain = &wgslDesc;
    if (sharedContext->caps()->setBackendLabels()) {
        desc.label = label;
    }

    *module = sharedContext->device().CreateShaderModule(&desc);
    return check_shader_module(sharedContext, module, wgsl.fText.c_str(), errorHandler);
}

#if !defined(__EMSCRIPTEN__)
bool DawnDescriptorsAreEquivalent(const wgpu::YCbCrVkDescriptor& desc1,
                                  const wgpu::YCbCrVkDescriptor& desc2) {
    RsYcbcrVkDescriptor a = to_rs_ycbcr(desc1);
    RsYcbcrVkDescriptor b = to_rs_ycbcr(desc2);
    return skia_rs_graphite_dawn_ycbcr_are_equivalent(&a, &b) != 0;
}

bool DawnDescriptorIsValid(const wgpu::YCbCrVkDescriptor& desc) {
    RsYcbcrVkDescriptor d = to_rs_ycbcr(desc);
    return skia_rs_graphite_dawn_ycbcr_is_valid(&d) != 0;
}

bool DawnDescriptorUsesExternalFormat(const wgpu::YCbCrVkDescriptor& desc) {
    SkASSERT(desc.externalFormat != 0 || desc.vkFormat != 0);
    RsYcbcrVkDescriptor d = to_rs_ycbcr(desc);
    return skia_rs_graphite_dawn_ycbcr_uses_external_format(&d) != 0;
}

ImmutableSamplerInfo DawnDescriptorToImmutableSamplerInfo(const wgpu::YCbCrVkDescriptor& desc) {
    RsYcbcrVkDescriptor d = to_rs_ycbcr(desc);
    RsImmutableSamplerInfo rsOut{};
    skia_rs_graphite_dawn_ycbcr_to_immutable_sampler_info(&d, &rsOut);
    ImmutableSamplerInfo info;
    info.fNonFormatYcbcrConversionInfo = rsOut.non_format_ycbcr_conversion_info;
    info.fFormat = rsOut.format;
    return info;
}

wgpu::YCbCrVkDescriptor DawnDescriptorFromImmutableSamplerInfo(ImmutableSamplerInfo info) {
    RsImmutableSamplerInfo rsIn{info.fNonFormatYcbcrConversionInfo, info.fFormat};
    RsYcbcrVkDescriptor rsOut{};
    skia_rs_graphite_dawn_ycbcr_from_immutable_sampler_info(rsIn, &rsOut);
    return from_rs_ycbcr(rsOut);
}
#endif

// ============================================================================
// 2. DawnTextureInfo (`src/gpu/graphite/dawn/DawnTextureInfo.cpp`)
// ============================================================================

DawnTextureInfo::DawnTextureInfo(WGPUTexture texture) {
    RsDawnTextureInfoData rs{};
    skia_rs_graphite_dawn_texture_info_from_props(
            wgpuTextureGetSampleCount(texture),
            wgpuTextureGetMipLevelCount(texture),
            static_cast<uint32_t>(wgpuTextureGetFormat(texture)),
            static_cast<uint64_t>(wgpuTextureGetUsage(texture)),
            &rs);
    fSampleCount = static_cast<SampleCount>(rs.sample_count);
    fMipmapped = rs.mipmapped ? Mipmapped::kYes : Mipmapped::kNo;
    fFormat = static_cast<wgpu::TextureFormat>(rs.format);
    fViewFormat = static_cast<wgpu::TextureFormat>(rs.view_format);
    fUsage = static_cast<wgpu::TextureUsage>(rs.usage);
    fAspect = static_cast<wgpu::TextureAspect>(rs.aspect);
    fSlice = rs.slice;
}

TextureFormat DawnTextureInfo::viewFormat() const {
    RsDawnTextureInfoData rs = to_rs_texture_info(*this);
    return static_cast<TextureFormat>(skia_rs_graphite_dawn_texture_info_view_format(&rs));
}

SkString DawnTextureInfo::toBackendString() const {
    RsDawnTextureInfoData rs = to_rs_texture_info(*this);
    size_t len = skia_rs_graphite_dawn_texture_info_to_backend_string(&rs, nullptr, 0);
    SkString out(len);
    if (len > 0) {
        skia_rs_graphite_dawn_texture_info_to_backend_string(
                &rs, reinterpret_cast<uint8_t*>(out.data()), len);
    }
    return out;
}

bool DawnTextureInfo::isCompatible(const TextureInfo& that, bool requireExact) const {
    const auto& dt = TextureInfoPriv::Get<DawnTextureInfo>(that);
    RsDawnTextureInfoData lhs = to_rs_texture_info(*this);
    RsDawnTextureInfoData rhs = to_rs_texture_info(dt);
    return skia_rs_graphite_dawn_texture_info_is_compatible(
                   &lhs, &rhs, requireExact ? 1 : 0) != 0;
}

namespace TextureInfos {

TextureInfo MakeDawn(const DawnTextureInfo& dawnInfo) {
    return TextureInfoPriv::Make(dawnInfo);
}

bool GetDawnTextureInfo(const TextureInfo& info, DawnTextureInfo* out) {
    return TextureInfoPriv::Copy(info, out);
}

}  // namespace TextureInfos

// ============================================================================
// 3. DawnBackendTexture (`src/gpu/graphite/dawn/DawnBackendTexture.cpp`)
// ============================================================================

class DawnBackendTextureData final : public BackendTextureData {
public:
    DawnBackendTextureData(WGPUTexture tex, WGPUTextureView tv)
            : fTexture(tex), fTextureView(tv) {}

#if defined(SK_DEBUG)
    skgpu::BackendApi type() const override { return skgpu::BackendApi::kDawn; }
#endif

    WGPUTexture texture() const { return fTexture; }
    WGPUTextureView textureView() const { return fTextureView; }

private:
    WGPUTexture fTexture;
    WGPUTextureView fTextureView;

    void copyTo(AnyBackendTextureData& dstData) const override {
        dstData.emplace<DawnBackendTextureData>(fTexture, fTextureView);
    }

    bool equal(const BackendTextureData* that) const override {
        SkASSERT(!that || that->type() == skgpu::BackendApi::kDawn);
        if (auto otherDawn = static_cast<const DawnBackendTextureData*>(that)) {
            return fTexture == otherDawn->fTexture && fTextureView == otherDawn->fTextureView;
        }
        return false;
    }
};

static const DawnBackendTextureData* get_and_cast_data(const BackendTexture& tex) {
    auto data = BackendTexturePriv::GetData(tex);
    SkASSERT(!data || data->type() == skgpu::BackendApi::kDawn);
    return static_cast<const DawnBackendTextureData*>(data);
}

namespace BackendTextures {

BackendTexture MakeDawn(WGPUTexture texture) {
    return BackendTexturePriv::Make(
            {
                    static_cast<int32_t>(wgpuTextureGetWidth(texture)),
                    static_cast<int32_t>(wgpuTextureGetHeight(texture)),
            },
            TextureInfos::MakeDawn(DawnTextureInfo(texture)),
            DawnBackendTextureData(texture, nullptr));
}

BackendTexture MakeDawn(SkISize planeDimensions, const DawnTextureInfo& info, WGPUTexture texture) {
    SkASSERT(skia_rs_graphite_dawn_is_valid_plane_aspect(static_cast<uint32_t>(info.fAspect)) != 0);
    return BackendTexturePriv::Make(planeDimensions,
                                    TextureInfos::MakeDawn(info),
                                    DawnBackendTextureData(texture, nullptr));
}

BackendTexture MakeDawn(SkISize dimensions,
                        const DawnTextureInfo& info,
                        WGPUTextureView textureView) {
    DawnTextureInfo stripped = info;
    stripped.fUsage = static_cast<wgpu::TextureUsage>(
            skia_rs_graphite_dawn_strip_copy_usage(static_cast<uint64_t>(info.fUsage)));
    return BackendTexturePriv::Make(dimensions,
                                    TextureInfos::MakeDawn(stripped),
                                    DawnBackendTextureData(nullptr, textureView));
}

WGPUTexture GetDawnTexturePtr(const BackendTexture& tex) {
    if (!tex.isValid() || tex.backend() != skgpu::BackendApi::kDawn) {
        return nullptr;
    }
    const DawnBackendTextureData* dawnData = get_and_cast_data(tex);
    SkASSERT(dawnData);
    return dawnData->texture();
}

WGPUTextureView GetDawnTextureViewPtr(const BackendTexture& tex) {
    if (!tex.isValid() || tex.backend() != skgpu::BackendApi::kDawn) {
        return nullptr;
    }
    const DawnBackendTextureData* dawnData = get_and_cast_data(tex);
    SkASSERT(dawnData);
    return dawnData->textureView();
}

}  // namespace BackendTextures

// ============================================================================
// 4. DawnCaps (`src/gpu/graphite/dawn/DawnCaps.cpp`)
// ============================================================================

DawnCaps::DawnCaps(const DawnBackendContext& backendContext, const ContextOptions& options)
        : Caps() {
    this->initCaps(backendContext, options);
    this->initShaderCaps(backendContext.fDevice);
    this->initFormatTable(backendContext.fDevice);
    this->finishInitialization(options);
}

DawnCaps::~DawnCaps() = default;

void DawnCaps::initFormatTable(const wgpu::Device& device) {
    uint32_t featureBits = query_device_feature_bits(device);
    RsDawnFormatSupportEntry entries[kTextureFormatCount]{};
    skia_rs_graphite_dawn_caps_init_format_table(
            featureBits,
            this->msaaRenderToSingleSampledSupport() ? 1 : 0,
            entries,
            kTextureFormatCount);
    for (int i = 0; i < kTextureFormatCount; ++i) {
        auto& [supportedUsage, supportedSampleCounts] = fFormatSupport[(int)Tiling::kOptimal][i];
        supportedUsage = static_cast<TextureUsage>(entries[i].supported_usage);
        supportedSampleCounts = static_cast<SampleCount>(entries[i].supported_sample_counts);
    }
}

std::pair<SkEnumBitMask<TextureUsage>, Tiling> DawnCaps::getTextureUsage(
        const TextureInfo& info) const {
    const auto& dawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(info);
    RsDawnTextureInfoData rsInfo = to_rs_texture_info(dawnInfo);
    RsDawnTextureUsageResult res{};
    skia_rs_graphite_dawn_caps_get_texture_usage(
            &rsInfo,
            static_cast<uint8_t>(TextureInfoPriv::ViewFormat(info)),
            this->msaaRenderToSingleSampledSupport() ? 1 : 0,
            &res);
    return {static_cast<TextureUsage>(res.usage), static_cast<Tiling>(res.tiling)};
}

TextureInfo DawnCaps::onGetDefaultTextureInfo(SkEnumBitMask<TextureUsage> usage,
                                              TextureFormat format,
                                              SampleCount sampleCount,
                                              Mipmapped mipmapped,
                                              Protected,
                                              Discardable discardable) const {
    SkASSERT(!SkToBool(usage & TextureUsage::kHostCopy));
    RsDawnTextureInfoData rs{};
    skia_rs_graphite_dawn_caps_get_default_texture_info(
            static_cast<uint8_t>(usage.value()),
            static_cast<uint8_t>(format),
            static_cast<uint8_t>(sampleCount),
            mipmapped == Mipmapped::kYes ? 1 : 0,
            discardable == Discardable::kYes ? 1 : 0,
            static_cast<uint64_t>(fSupportedTransientAttachmentUsage),
            fEmulateLoadStoreResolve ? 1 : 0,
            &rs);
    SkASSERT(static_cast<wgpu::TextureFormat>(rs.format) != wgpu::TextureFormat::Undefined);

    DawnTextureInfo info;
    info.fSampleCount = static_cast<SampleCount>(rs.sample_count);
    info.fMipmapped = rs.mipmapped ? Mipmapped::kYes : Mipmapped::kNo;
    info.fFormat = static_cast<wgpu::TextureFormat>(rs.format);
    info.fUsage = static_cast<wgpu::TextureUsage>(rs.usage);
    return TextureInfos::MakeDawn(info);
}

SkISize DawnCaps::getDepthAttachmentDimensions(const TextureInfo& textureInfo,
                                               const SkISize colorAttachmentDimensions) const {
    const auto& dawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(textureInfo);
    int32_t outW = colorAttachmentDimensions.width();
    int32_t outH = colorAttachmentDimensions.height();
    skia_rs_graphite_dawn_caps_get_depth_attachment_dims(
            static_cast<uint32_t>(dawnInfo.fFormat),
            static_cast<uint32_t>(dawnInfo.fAspect),
            colorAttachmentDimensions.width(),
            colorAttachmentDimensions.height(),
            &outW,
            &outH);
    return SkISize::Make(outW, outH);
}

void DawnCaps::initCaps(const DawnBackendContext& backendContext, const ContextOptions&) {
    RsDawnDeviceCapsInput input{};
#if !defined(__EMSCRIPTEN__)
    wgpu::AdapterInfo info;
    backendContext.fDevice.GetAdapter().GetInfo(&info);
#if defined(GPU_TEST_UTILS)
    this->setDeviceName(std::string(info.device));
#endif
    input.backend_type = static_cast<uint32_t>(info.backendType);

    wgpu::CompatibilityModeLimits compatLimits;
    wgpu::Limits limits{.nextInChain = &compatLimits};
    wgpu::DawnTexelCopyBufferRowAlignmentLimits alignmentLimits{};
    if (backendContext.fDevice.HasFeature(wgpu::FeatureName::DawnTexelCopyBufferRowAlignment)) {
        compatLimits.nextInChain = &alignmentLimits;
    }
    [[maybe_unused]] wgpu::Status status = backendContext.fDevice.GetLimits(&limits);
    SkASSERT(status == wgpu::Status::Success);

    input.max_immediate_size = limits.maxImmediateSize;
    input.max_storage_buffers_in_vertex_stage = compatLimits.maxStorageBuffersInVertexStage;
    input.max_storage_buffers_in_fragment_stage = compatLimits.maxStorageBuffersInFragmentStage;
    input.min_texel_copy_buffer_row_alignment = alignmentLimits.minTexelCopyBufferRowAlignment;
#else
    wgpu::SupportedLimits supportedLimits;
    [[maybe_unused]] wgpu::Status status = backendContext.fDevice.GetLimits(&supportedLimits);
    SkASSERT(status == wgpu::Status::Success);
    wgpu::Limits& limits = supportedLimits.limits;
#endif

    input.max_texture_dimension_2d = limits.maxTextureDimension2D;
    input.min_uniform_buffer_offset_alignment = limits.minUniformBufferOffsetAlignment;
    input.min_storage_buffer_offset_alignment = limits.minStorageBufferOffsetAlignment;
    input.max_inter_stage_shader_variables = limits.maxInterStageShaderVariables;
    input.max_storage_buffer_binding_size = limits.maxStorageBufferBindingSize;
    input.feature_bits = query_device_feature_bits(backendContext.fDevice);
    input.has_tick = backendContext.fTick ? 1 : 0;

    RsDawnCapsInitOutput out{};
    skia_rs_graphite_dawn_caps_init(&input, &out);

    fMaxTextureSize = out.max_texture_size;
    fRequiredTransferBufferAlignment = out.required_transfer_buffer_alignment;
    fRequiredUniformBufferAlignment = out.required_uniform_buffer_alignment;
    fRequiredStorageBufferAlignment = out.required_storage_buffer_alignment;
    fMaxVaryings = out.max_varyings;
    fTextureDataRowBytesAlignment = out.texture_data_row_bytes_alignment;

    fSupportsHalfPrecision = out.supports_half_precision != 0;
    fResourceBindingReqs.fBackendApi = static_cast<BackendApi>(out.backend_api);
    fResourceBindingReqs.fUniformBufferLayout = static_cast<Layout>(out.uniform_buffer_layout);
    fResourceBindingReqs.fStorageBufferLayout = static_cast<Layout>(out.storage_buffer_layout);
    fResourceBindingReqs.fSeparateTextureAndSamplerBinding =
            out.separate_texture_and_sampler_binding != 0;
    fResourceBindingReqs.fUsePushConstantsForIntrinsicConstants =
            out.use_push_constants_for_intrinsic_constants != 0;
    fResourceBindingReqs.fUniformsSetIdx = out.uniforms_set_idx;
    fResourceBindingReqs.fTextureSamplerSetIdx = out.texture_sampler_set_idx;
    fResourceBindingReqs.fIntrinsicBufferBinding = out.intrinsic_buffer_binding;
    fResourceBindingReqs.fCombinedUniformBufferBinding = out.combined_uniform_buffer_binding;
    fResourceBindingReqs.fStorageBufferBinding = out.storage_buffer_binding;
    fResourceBindingReqs.fMaxStorageBufferBytes = out.max_storage_buffer_bytes;

    fStorageBufferSupport = out.storage_buffer_support != 0;
    fDrawBufferCanBeMapped = out.draw_buffer_can_be_mapped != 0;
    fComputeSupport = out.compute_support != 0;
    fClampToBorderSupport = out.clamp_to_border_support != 0;
    fBufferMapsAreAsync = out.buffer_maps_are_async != 0;
#if defined(GPU_TEST_UTILS)
    fDrawBufferCanBeMappedForReadback = out.draw_buffer_can_be_mapped_for_readback != 0;
#endif
    fMSAARenderToSingleSampledSupport = out.msaa_render_to_single_sampled_support != 0;
    fSupportedTransientAttachmentUsage =
            static_cast<wgpu::TextureUsage>(out.supported_transient_attachment_usage);
    if (out.has_resolve_texture_load_op) {
        fSupportedResolveTextureLoadOp = static_cast<wgpu::LoadOp>(out.resolve_texture_load_op);
    } else {
        fSupportedResolveTextureLoadOp = std::nullopt;
    }
    fSupportsPartialLoadResolve = out.supports_partial_load_resolve != 0;
    fSupportsRenderPassRenderArea = out.supports_render_pass_render_area != 0;
    fDiscardLoadOp = static_cast<wgpu::LoadOp>(out.discard_load_op);
    fDiscardStoreOp = static_cast<wgpu::StoreOp>(out.discard_store_op);
    fEmulateLoadStoreResolve = out.emulate_load_store_resolve != 0;
    if (out.has_attachment_size_policy_override) {
        fAttachmentSizePolicy = static_cast<AttachmentSizePolicy>(out.attachment_size_policy);
    }
    fSupportsCommandBufferTimestamps = out.supports_command_buffer_timestamps != 0;
    fSupportedGpuStats |= static_cast<GpuStatsFlags>(out.supported_gpu_stats);
    if (!out.allow_cpu_sync) {
        fAllowCpuSync = false;
    }
    fUseAsyncPipelineCreation = out.use_async_pipeline_creation != 0;
    fAllowScopedErrorChecks = out.allow_scoped_error_checks != 0;
    fFullCompressedUploadSizeMustAlignToBlockDims =
            out.full_compressed_upload_size_must_align_to_block_dims != 0;
}

void DawnCaps::initShaderCaps(const wgpu::Device& device) {
    RsDawnDeviceCapsInput input{};
    input.feature_bits = query_device_feature_bits(device);
#if !defined(__EMSCRIPTEN__)
    input.has_subgroup_id_wgsl = device.GetAdapter().GetInstance().HasWGSLLanguageFeature(
                                         wgpu::WGSLLanguageFeatureName::SubgroupId)
                                         ? 1
                                         : 0;
    if (device.HasFeature(wgpu::FeatureName::Subgroups) && input.has_subgroup_id_wgsl) {
        wgpu::AdapterInfo info;
        device.GetAdapter().GetInfo(&info);
        input.backend_type = static_cast<uint32_t>(info.backendType);
    }
#endif

    RsDawnShaderCapsOutput out{};
    skia_rs_graphite_dawn_shader_caps_init(&input, &out);

    SkSL::ShaderCaps* shaderCaps = fShaderCaps.get();
    shaderCaps->fInfinitySupport = out.infinity_support != 0;
    if (out.dual_source_blending_support) {
        shaderCaps->fDualSourceBlendingSupport = true;
    }
    if (out.fb_fetch_support) {
        shaderCaps->fFBFetchSupport = true;
    }
    if (out.subgroup_support) {
        shaderCaps->fSubgroupSupport = true;
    }
    shaderCaps->fSubgroupMaximalReconvergence = out.subgroup_maximal_reconvergence != 0;
}

uint32_t DawnCaps::getRenderPassDescKeyForPipeline(const RenderPassDesc& renderPassDesc,
                                                   bool additionalFlag) const {
    const auto& color = renderPassDesc.fColorAttachment;
    const auto& depthStencil = renderPassDesc.fDepthStencilAttachment;
    const auto& resolve = renderPassDesc.fColorResolveAttachment;
    SkASSERT(color.fFormat != TextureFormat::kUnsupported);

    return skia_rs_graphite_dawn_caps_get_rp_desc_key(
            static_cast<uint8_t>(color.fFormat),
            static_cast<uint8_t>(color.fSampleCount),
            static_cast<uint8_t>(depthStencil.fFormat),
            static_cast<uint8_t>(depthStencil.fSampleCount),
            static_cast<uint8_t>(resolve.fFormat),
            static_cast<uint8_t>(resolve.fLoadOp),
            this->loadOpAffectsMSAAPipelines() ? 1 : 0,
            additionalFlag ? 1 : 0);
}

static constexpr uint16_t kDawnGraphicsPipelineKeyData32Count = 4;

UniqueKey DawnCaps::makeGraphicsPipelineKey(const GraphicsPipelineDesc& pipelineDesc,
                                            const RenderPassDesc& renderPassDesc) const {
    uint32_t words[kDawnGraphicsPipelineKeyData32Count]{};
    const auto& color = renderPassDesc.fColorAttachment;
    const auto& ds = renderPassDesc.fDepthStencilAttachment;
    const auto& resolve = renderPassDesc.fColorResolveAttachment;
    skia_rs_graphite_dawn_caps_make_graphics_pipeline_key(
            static_cast<uint32_t>(pipelineDesc.renderStepID()),
            pipelineDesc.paintParamsID().asUInt(),
            static_cast<uint8_t>(color.fFormat),
            static_cast<uint8_t>(color.fSampleCount),
            static_cast<uint8_t>(ds.fFormat),
            static_cast<uint8_t>(ds.fSampleCount),
            static_cast<uint8_t>(resolve.fFormat),
            static_cast<uint8_t>(resolve.fLoadOp),
            this->loadOpAffectsMSAAPipelines() ? 1 : 0,
            renderPassDesc.fWriteSwizzle.asKey(),
            words);

    UniqueKey pipelineKey;
    {
        UniqueKey::Builder builder(&pipelineKey,
                                   get_pipeline_domain(),
                                   kDawnGraphicsPipelineKeyData32Count,
                                   "DawnGraphicsPipeline");
        for (uint16_t i = 0; i < kDawnGraphicsPipelineKeyData32Count; ++i) {
            builder[i] = words[i];
        }
        builder.finish();
    }
    return pipelineKey;
}

bool DawnCaps::extractGraphicsDescs(const UniqueKey& key,
                                    GraphicsPipelineDesc* pipelineDesc,
                                    RenderPassDesc* renderPassDesc,
                                    const RendererProvider*) const {
    SkASSERT(key.domain() == get_pipeline_domain());
    SkASSERT(key.dataSize() == 4 * kDawnGraphicsPipelineKeyData32Count);

    RsExtractedDawnGraphicsDescs ex{};
    skia_rs_graphite_dawn_caps_extract_graphics_descs(
            key.data(),
            this->avoidMSAA() ? 1 : 0,
            this->avoidDepthMode() ? 1 : 0,
            static_cast<uint8_t>(this->getDstReadStrategy()),
            &ex);

    if (!ex.valid) {
        return false;
    }

    SkASSERT(RenderStep::IsValidRenderStepID(ex.render_step_id));
    *pipelineDesc = GraphicsPipelineDesc(
            static_cast<RenderStep::RenderStepID>(ex.render_step_id),
            UniquePaintParamsID(ex.paint_params_id));

    *renderPassDesc = {};
    renderPassDesc->fColorAttachment = {
            static_cast<TextureFormat>(ex.color_format),
            static_cast<LoadOp>(ex.color_load_op),
            static_cast<StoreOp>(ex.color_store_op),
            static_cast<SampleCount>(ex.color_sample_count),
    };
    if (ex.has_depth_stencil) {
        renderPassDesc->fDepthStencilAttachment = {
                static_cast<TextureFormat>(ex.depth_stencil_format),
                static_cast<LoadOp>(ex.depth_stencil_load_op),
                static_cast<StoreOp>(ex.depth_stencil_store_op),
                static_cast<SampleCount>(ex.depth_stencil_sample_count),
        };
    }
    if (ex.has_resolve) {
        renderPassDesc->fColorResolveAttachment = {
                static_cast<TextureFormat>(ex.resolve_format),
                static_cast<LoadOp>(ex.resolve_load_op),
                static_cast<StoreOp>(ex.resolve_store_op),
                static_cast<SampleCount>(ex.resolve_sample_count),
        };
    }
    renderPassDesc->fSampleCount = static_cast<SampleCount>(ex.sample_count);
    renderPassDesc->fWriteSwizzle = SwizzleCtorAccessor::Make(ex.write_swizzle_key);
    renderPassDesc->fDstReadStrategy = static_cast<DstReadStrategy>(ex.dst_read_strategy);
    return true;
}

UniqueKey DawnCaps::makeComputePipelineKey(const ComputePipelineDesc& pipelineDesc) const {
    UniqueKey pipelineKey;
    {
        static const skgpu::UniqueKey::Domain kComputePipelineDomain = UniqueKey::GenerateDomain();
        UniqueKey::Builder builder(&pipelineKey, kComputePipelineDomain, 1, "ComputePipeline");
        builder[0] = pipelineDesc.computeStep()->uniqueID();
        builder.finish();
    }
    return pipelineKey;
}

ImmutableSamplerInfo DawnCaps::getImmutableSamplerInfo(const TextureInfo& textureInfo) const {
#if !defined(__EMSCRIPTEN__)
    const wgpu::YCbCrVkDescriptor& ycbcrConversionInfo =
            TextureInfoPriv::Get<DawnTextureInfo>(textureInfo).fYcbcrVkDescriptor;
    if (DawnDescriptorIsValid(ycbcrConversionInfo)) {
        return DawnDescriptorToImmutableSamplerInfo(ycbcrConversionInfo);
    }
#endif
    return {};
}

std::string DawnCaps::toString(const ImmutableSamplerInfo& immutableSamplerInfo) const {
#if defined(__EMSCRIPTEN__)
    return "";
#else
    RsImmutableSamplerInfo rsIn{
            immutableSamplerInfo.fNonFormatYcbcrConversionInfo,
            immutableSamplerInfo.fFormat,
    };
    size_t len = skia_rs_graphite_dawn_format_immutable_sampler_info(rsIn, nullptr, 0);
    if (len == 0) {
        return "";
    }
    std::string out(len, '\0');
    skia_rs_graphite_dawn_format_immutable_sampler_info(
            rsIn, reinterpret_cast<uint8_t*>(out.data()), len);
    return out;
#endif
}

void DawnCaps::buildKeyForTexture(SkISize dimensions,
                                  const TextureInfo& info,
                                  ResourceType type,
                                  GraphiteResourceKey* key) const {
    const auto& dawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(info);
    SkASSERT(!dimensions.isEmpty());
    SkASSERT(dawnInfo.getViewFormat() != wgpu::TextureFormat::Undefined);

    RsDawnTextureInfoData rsInfo = to_rs_texture_info(dawnInfo);
    RsTextureResourceKeyWords kw{};
    skia_rs_graphite_dawn_caps_build_texture_key(
            dimensions.width(), dimensions.height(), &rsInfo, &kw);

    GraphiteResourceKey::Builder builder(key, type, kw.count);
    for (uint16_t i = 0; i < kw.count; ++i) {
        builder[i] = kw.words[i];
    }
}

}  // namespace skgpu::graphite
