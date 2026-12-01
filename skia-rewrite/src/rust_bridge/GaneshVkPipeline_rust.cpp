/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4A Module P4.15 (`skia-rs-ganesh-vk-gpu`):
//   - src/gpu/ganesh/vk/GrVkPipeline.cpp
//   - src/gpu/ganesh/vk/GrVkPipelineState.cpp
//   - src/gpu/ganesh/vk/GrVkPipelineStateBuilder.cpp
//   - src/gpu/ganesh/vk/GrVkPipelineStateCache.cpp
//   - src/gpu/ganesh/vk/GrVkPipelineStateDataManager.cpp
//   - src/gpu/ganesh/vk/GrVkUniformHandler.cpp
//   - src/gpu/ganesh/vk/GrVkVaryingHandler.cpp
//   - src/gpu/ganesh/vk/GrVkMSAALoadManager.cpp

#include "include/core/SkData.h"
#include "include/core/SkFourByteTag.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkSamplingOptions.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "include/gpu/vk/VulkanTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "include/private/gpu/vk/SkiaVulkan.h"
#include "src/core/SkAutoLocaleSetter.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkColorData.h"
#include "src/core/SkLRUCache.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/Blend.h"
#include "src/gpu/GpuRefCnt.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/ganesh/GrAttachment.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrManagedResource.h"
#include "src/gpu/ganesh/GrPersistentCacheUtils.h"
#include "src/gpu/ganesh/GrPipeline.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrSamplerState.h"
#include "src/gpu/ganesh/GrShaderVar.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrSurfaceProxy.h"
#include "src/gpu/ganesh/GrThreadSafePipelineBuilder.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/glsl/GrGLSLFragmentShaderBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLProgramBuilder.h"
#include "src/gpu/ganesh/glsl/GrGLSLVertexGeoBuilder.h"
#include "src/gpu/ganesh/vk/GrVkBuffer.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkCommandBuffer.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorSet.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorSetManager.h"
#include "src/gpu/ganesh/vk/GrVkGpu.h"
#include "src/gpu/ganesh/vk/GrVkImage.h"
#include "src/gpu/ganesh/vk/GrVkImageView.h"
#include "src/gpu/ganesh/vk/GrVkMSAALoadManager.h"
#include "src/gpu/ganesh/vk/GrVkPipeline.h"
#include "src/gpu/ganesh/vk/GrVkPipelineState.h"
#include "src/gpu/ganesh/vk/GrVkPipelineStateBuilder.h"
#include "src/gpu/ganesh/vk/GrVkPipelineStateDataManager.h"
#include "src/gpu/ganesh/vk/GrVkResourceProvider.h"
#include "src/gpu/ganesh/vk/GrVkSampler.h"
#include "src/gpu/ganesh/vk/GrVkTexture.h"
#include "src/gpu/ganesh/vk/GrVkUniformHandler.h"
#include "src/gpu/ganesh/vk/GrVkUtil.h"
#include "src/gpu/ganesh/vk/GrVkVaryingHandler.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/utils/SkShaderUtils.h"

#include <algorithm>
#include <array>
#include <cstdint>
#include <cstring>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
#include <sanitizer/lsan_interface.h>
#endif

using namespace skia_private;

namespace {

struct FfiIRect {
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
};

struct FfiVkRect2D {
    int32_t offset_x;
    int32_t offset_y;
    uint32_t extent_width;
    uint32_t extent_height;
};

struct FfiVkViewport {
    float x;
    float y;
    float width;
    float height;
    float min_depth;
    float max_depth;
};

struct FfiVertexAttribInput {
    uint32_t cpu_type;
    uint32_t offset;
};

struct FfiPlannedVertexBinding {
    uint32_t binding;
    uint32_t stride;
    uint32_t input_rate;
};

struct FfiPlannedVertexAttrib {
    uint32_t location;
    uint32_t binding;
    uint32_t format;
    uint32_t offset;
};

struct FfiStencilFaceInput {
    uint16_t ref_val;
    uint16_t test;
    uint16_t test_mask;
    uint16_t pass_op;
    uint16_t fail_op;
    uint16_t write_mask;
};

struct FfiPlannedStencilOpState {
    uint32_t fail_op;
    uint32_t pass_op;
    uint32_t depth_fail_op;
    uint32_t compare_op;
    uint32_t compare_mask;
    uint32_t write_mask;
    uint32_t reference;
};

struct FfiDepthStencilStatePlan {
    uint32_t depth_test_enable;
    uint32_t depth_write_enable;
    uint32_t depth_compare_op;
    uint32_t depth_bounds_test_enable;
    uint32_t stencil_test_enable;
    FfiPlannedStencilOpState front;
    FfiPlannedStencilOpState back;
    float min_depth_bounds;
    float max_depth_bounds;
};

struct FfiColorBlendStatePlan {
    uint32_t blend_enable;
    uint32_t src_color_blend_factor;
    uint32_t dst_color_blend_factor;
    uint32_t color_blend_op;
    uint32_t src_alpha_blend_factor;
    uint32_t dst_alpha_blend_factor;
    uint32_t alpha_blend_op;
    uint32_t color_write_mask;
};

struct FfiRasterStatePlan {
    uint32_t polygon_mode;
    uint32_t cull_mode;
    uint32_t front_face;
    float line_width;
    bool use_conservative_raster;
    uint32_t conservative_mode;
};

struct FfiDynamicBlendConstantsResult {
    bool should_set;
    float constants[4];
};

struct FfiAlignedOffsetResult {
    bool valid;
    uint32_t uniform_offset;
    uint32_t next_offset;
};

struct FfiRenderTargetUniformVectors {
    float rt_adjust[4];
    float rt_flip[2];
};

struct FfiPipelineLayoutPlan {
    uint32_t set_layout_count;
    uint32_t push_constant_range_count;
    uint32_t push_constant_stage_flags;
    uint32_t push_constant_offset;
    uint32_t push_constant_size;
};

struct FfiMsaaLoadDrawParams {
    FfiVkViewport viewport;
    FfiVkRect2D scissor;
    float pos_xform[4];
    uint32_t vertex_count;
    uint32_t instance_count;
};

inline FfiIRect to_ffi_irect(const SkIRect& r) {
    return {r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline VkRect2D from_ffi_vk_rect2d(const FfiVkRect2D& r) {
    VkRect2D out;
    out.offset = {r.offset_x, r.offset_y};
    out.extent = {r.extent_width, r.extent_height};
    return out;
}

inline VkViewport from_ffi_vk_viewport(const FfiVkViewport& vp) {
    VkViewport out;
    out.x = vp.x;
    out.y = vp.y;
    out.width = vp.width;
    out.height = vp.height;
    out.minDepth = vp.min_depth;
    out.maxDepth = vp.max_depth;
    return out;
}

inline FfiStencilFaceInput to_ffi_stencil_face(const GrStencilSettings::Face& f) {
    return {
            f.fRef,
            static_cast<uint16_t>(f.fTest),
            f.fTestMask,
            static_cast<uint16_t>(f.fPassOp),
            static_cast<uint16_t>(f.fFailOp),
            f.fWriteMask,
    };
}

inline VkStencilOpState from_ffi_stencil_op(const FfiPlannedStencilOpState& s) {
    VkStencilOpState out;
    out.failOp = static_cast<VkStencilOp>(s.fail_op);
    out.passOp = static_cast<VkStencilOp>(s.pass_op);
    out.depthFailOp = static_cast<VkStencilOp>(s.depth_fail_op);
    out.compareOp = static_cast<VkCompareOp>(s.compare_op);
    out.compareMask = s.compare_mask;
    out.writeMask = s.write_mask;
    out.reference = s.reference;
    return out;
}

extern "C" {
bool skia_rs_ganesh_vk_gpu_pipeline_plan_vertex_input(const FfiVertexAttribInput* vertex_attribs,
                                                      size_t vertex_count,
                                                      uint32_t vertex_stride,
                                                      const FfiVertexAttribInput* instance_attribs,
                                                      size_t instance_count,
                                                      uint32_t instance_stride,
                                                      FfiPlannedVertexBinding* out_bindings,
                                                      uint32_t* out_binding_count,
                                                      FfiPlannedVertexAttrib* out_attribs);
uint32_t skia_rs_ganesh_vk_gpu_pipeline_primitive_topology(uint8_t prim_type);
FfiDepthStencilStatePlan skia_rs_ganesh_vk_gpu_pipeline_plan_depth_stencil(
        bool stencil_disabled,
        bool is_two_sided,
        FfiStencilFaceInput front_face,
        FfiStencilFaceInput back_face);
FfiColorBlendStatePlan skia_rs_ganesh_vk_gpu_pipeline_plan_color_blend(uint8_t equation_code,
                                                                       uint8_t src_coeff_code,
                                                                       uint8_t dst_coeff_code,
                                                                       bool writes_color);
FfiRasterStatePlan skia_rs_ganesh_vk_gpu_pipeline_plan_raster(bool is_wireframe,
                                                              bool caps_wireframe_mode,
                                                              bool use_conservative_raster);
uint32_t skia_rs_ganesh_vk_gpu_pipeline_sample_count_bits(int32_t num_samples);
uint32_t skia_rs_ganesh_vk_gpu_pipeline_dynamic_states(uint32_t* out_states);
FfiVkRect2D skia_rs_ganesh_vk_gpu_pipeline_dynamic_scissor(int32_t dims_w,
                                                           int32_t dims_h,
                                                           int32_t origin,
                                                           FfiIRect scissor_rect);
FfiVkViewport skia_rs_ganesh_vk_gpu_pipeline_dynamic_viewport(int32_t dims_w, int32_t dims_h);
FfiDynamicBlendConstantsResult skia_rs_ganesh_vk_gpu_pipeline_dynamic_blend_constants(
        uint8_t src_coeff_code,
        uint8_t dst_coeff_code,
        uint16_t swizzle_key,
        const float* blend_const);
bool skia_rs_ganesh_vk_gpu_pipeline_needs_compile_after_cache(int32_t first_pass_err);

FfiAlignedOffsetResult skia_rs_ganesh_vk_gpu_uniform_aligned_offset(uint32_t current_offset,
                                                                    uint8_t type_code,
                                                                    int32_t array_count,
                                                                    uint32_t layout);
uint32_t skia_rs_ganesh_vk_gpu_uniform_rt_flip_offset(uint32_t std140_current_offset,
                                                      uint32_t std430_current_offset,
                                                      bool use_push_constants);
bool skia_rs_ganesh_vk_gpu_uniform_should_use_push_constants(uint32_t std430_current_offset,
                                                             uint32_t max_push_constants_size);
uint8_t skia_rs_ganesh_vk_gpu_uniform_name_prefix(const uint8_t* raw_name, size_t raw_name_len);
bool skia_rs_ganesh_vk_gpu_varying_assign_locations(const uint8_t* types,
                                                    const int32_t* array_counts,
                                                    size_t count,
                                                    uint32_t* out_locations,
                                                    uint32_t* out_total);
uint32_t skia_rs_ganesh_vk_gpu_data_mgr_select_layout(bool use_push_constants);
uint32_t skia_rs_ganesh_vk_gpu_data_mgr_plan_upload(uint32_t uniform_size,
                                                    bool use_push_constants,
                                                    bool uniforms_dirty);
size_t skia_rs_ganesh_vk_gpu_data_mgr_std430_copy_bytes(size_t components_per_element,
                                                        size_t array_count);

FfiRenderTargetUniformVectors skia_rs_ganesh_vk_gpu_ps_rt_adjust_and_flip(int32_t width,
                                                                          int32_t height,
                                                                          int32_t origin);
uint32_t skia_rs_ganesh_vk_gpu_ps_plan_sampler_binding(int32_t num_samplers,
                                                       bool has_cached_single_ds);
uint32_t skia_rs_ganesh_vk_gpu_psb_classify_cache_tag(uint32_t tag);
size_t skia_rs_ganesh_vk_gpu_psb_cache_key_length(size_t initial_key_length);
uint32_t skia_rs_ganesh_vk_gpu_psb_select_store_tag(bool is_binary);
FfiPipelineLayoutPlan skia_rs_ganesh_vk_gpu_psb_plan_pipeline_layout(
        uint32_t render_pass_barriers,
        bool use_push_constants,
        uint32_t current_uniform_offset,
        uint32_t push_constant_stage_flags);
uint32_t skia_rs_ganesh_vk_gpu_psb_compute_subpass(bool override_subpass_for_resolve_load,
                                                   uint32_t color_load_op,
                                                   bool will_use_discardable_msaa);
uint32_t skia_rs_ganesh_vk_gpu_psc_override_flags(bool override_subpass_for_resolve_load);
FfiMsaaLoadDrawParams skia_rs_ganesh_vk_gpu_msaa_load_draw_params(int32_t dst_w,
                                                                  int32_t dst_h,
                                                                  FfiIRect rect);
void skia_rs_ganesh_vk_gpu_msaa_load_vert_sksl(const uint8_t** out_ptr, size_t* out_len);
void skia_rs_ganesh_vk_gpu_msaa_load_frag_sksl(const uint8_t** out_ptr, size_t* out_len);
}

}  // namespace

// ============================================================================
// 1. GrVkPipeline (`src/gpu/ganesh/vk/GrVkPipeline.cpp`)
// ============================================================================

sk_sp<GrVkPipeline> GrVkPipeline::Make(GrVkGpu* gpu,
                                       const GrGeometryProcessor::AttributeSet& vertexAttribs,
                                       const GrGeometryProcessor::AttributeSet& instanceAttribs,
                                       GrPrimitiveType primitiveType,
                                       GrSurfaceOrigin origin,
                                       const GrStencilSettings& stencilSettings,
                                       int numSamples,
                                       bool isHWAntialiasState,
                                       const skgpu::BlendInfo& blendInfo,
                                       bool isWireframe,
                                       bool useConservativeRaster,
                                       uint32_t subpass,
                                       VkPipelineShaderStageCreateInfo* shaderStageInfo,
                                       int shaderStageCount,
                                       VkRenderPass compatibleRenderPass,
                                       VkPipelineLayout layout,
                                       bool ownsLayout,
                                       VkPipelineCache cache) {
    int totalAttributeCnt = vertexAttribs.count() + instanceAttribs.count();
    SkASSERT(totalAttributeCnt <= gpu->vkCaps().maxVertexAttributes());

    STArray<16, FfiVertexAttribInput, true> vaInputs;
    for (auto attrib : vertexAttribs) {
        vaInputs.push_back(
                {static_cast<uint32_t>(attrib.cpuType()), static_cast<uint32_t>(*attrib.offset())});
    }
    STArray<16, FfiVertexAttribInput, true> iaInputs;
    for (auto attrib : instanceAttribs) {
        iaInputs.push_back(
                {static_cast<uint32_t>(attrib.cpuType()), static_cast<uint32_t>(*attrib.offset())});
    }

    FfiPlannedVertexBinding plannedBindings[2];
    uint32_t plannedBindingCount = 0;
    STArray<16, FfiPlannedVertexAttrib, true> plannedAttribs;
    plannedAttribs.push_back_n(totalAttributeCnt);

    SkAssertResult(skia_rs_ganesh_vk_gpu_pipeline_plan_vertex_input(
            vaInputs.begin(),
            static_cast<size_t>(vaInputs.size()),
            static_cast<uint32_t>(vertexAttribs.stride()),
            iaInputs.begin(),
            static_cast<size_t>(iaInputs.size()),
            static_cast<uint32_t>(instanceAttribs.stride()),
            plannedBindings,
            &plannedBindingCount,
            plannedAttribs.begin()));

    STArray<2, VkVertexInputBindingDescription, true> bindingDescs;
    for (uint32_t i = 0; i < plannedBindingCount; ++i) {
        bindingDescs.push_back() = {
                plannedBindings[i].binding,
                plannedBindings[i].stride,
                static_cast<VkVertexInputRate>(plannedBindings[i].input_rate),
        };
    }
    STArray<16, VkVertexInputAttributeDescription> attributeDesc;
    attributeDesc.reserve_exact(totalAttributeCnt);
    for (int i = 0; i < totalAttributeCnt; ++i) {
        VkVertexInputAttributeDescription& vkAttrib = attributeDesc.push_back();
        vkAttrib.location = plannedAttribs[i].location;
        vkAttrib.binding = plannedAttribs[i].binding;
        vkAttrib.format = static_cast<VkFormat>(plannedAttribs[i].format);
        vkAttrib.offset = plannedAttribs[i].offset;
    }

    VkPipelineVertexInputStateCreateInfo vertexInputInfo;
    memset(&vertexInputInfo, 0, sizeof(VkPipelineVertexInputStateCreateInfo));
    vertexInputInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    vertexInputInfo.pNext = nullptr;
    vertexInputInfo.flags = 0;
    vertexInputInfo.vertexBindingDescriptionCount = bindingDescs.size();
    vertexInputInfo.pVertexBindingDescriptions = bindingDescs.begin();
    vertexInputInfo.vertexAttributeDescriptionCount = totalAttributeCnt;
    vertexInputInfo.pVertexAttributeDescriptions = attributeDesc.begin();

    VkPipelineInputAssemblyStateCreateInfo inputAssemblyInfo;
    memset(&inputAssemblyInfo, 0, sizeof(VkPipelineInputAssemblyStateCreateInfo));
    inputAssemblyInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    inputAssemblyInfo.pNext = nullptr;
    inputAssemblyInfo.flags = 0;
    inputAssemblyInfo.primitiveRestartEnable = false;
    inputAssemblyInfo.topology = static_cast<VkPrimitiveTopology>(
            skia_rs_ganesh_vk_gpu_pipeline_primitive_topology(static_cast<uint8_t>(primitiveType)));

    FfiStencilFaceInput frontFace = {};
    FfiStencilFaceInput backFace = {};
    if (!stencilSettings.isDisabled()) {
        if (!stencilSettings.isTwoSided()) {
            frontFace = to_ffi_stencil_face(stencilSettings.singleSidedFace());
        } else {
            frontFace = to_ffi_stencil_face(stencilSettings.postOriginCCWFace(origin));
            backFace = to_ffi_stencil_face(stencilSettings.postOriginCWFace(origin));
        }
    }
    FfiDepthStencilStatePlan dsPlan = skia_rs_ganesh_vk_gpu_pipeline_plan_depth_stencil(
            stencilSettings.isDisabled(), stencilSettings.isTwoSided(), frontFace, backFace);
    VkPipelineDepthStencilStateCreateInfo depthStencilInfo;
    memset(&depthStencilInfo, 0, sizeof(VkPipelineDepthStencilStateCreateInfo));
    depthStencilInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;
    depthStencilInfo.pNext = nullptr;
    depthStencilInfo.flags = 0;
    depthStencilInfo.depthTestEnable = dsPlan.depth_test_enable;
    depthStencilInfo.depthWriteEnable = dsPlan.depth_write_enable;
    depthStencilInfo.depthCompareOp = static_cast<VkCompareOp>(dsPlan.depth_compare_op);
    depthStencilInfo.depthBoundsTestEnable = dsPlan.depth_bounds_test_enable;
    depthStencilInfo.stencilTestEnable = dsPlan.stencil_test_enable;
    depthStencilInfo.front = from_ffi_stencil_op(dsPlan.front);
    depthStencilInfo.back = from_ffi_stencil_op(dsPlan.back);
    depthStencilInfo.minDepthBounds = dsPlan.min_depth_bounds;
    depthStencilInfo.maxDepthBounds = dsPlan.max_depth_bounds;

    VkPipelineViewportStateCreateInfo viewportInfo;
    memset(&viewportInfo, 0, sizeof(VkPipelineViewportStateCreateInfo));
    viewportInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    viewportInfo.pNext = nullptr;
    viewportInfo.flags = 0;
    viewportInfo.viewportCount = 1;
    viewportInfo.pViewports = nullptr;
    viewportInfo.scissorCount = 1;
    viewportInfo.pScissors = nullptr;

    VkPipelineMultisampleStateCreateInfo multisampleInfo;
    memset(&multisampleInfo, 0, sizeof(VkPipelineMultisampleStateCreateInfo));
    multisampleInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    multisampleInfo.pNext = nullptr;
    multisampleInfo.flags = 0;
    uint32_t sampleBits = skia_rs_ganesh_vk_gpu_pipeline_sample_count_bits(numSamples);
    SkASSERT(sampleBits != 0);
    multisampleInfo.rasterizationSamples = static_cast<VkSampleCountFlagBits>(sampleBits);
    multisampleInfo.sampleShadingEnable = VK_FALSE;
    multisampleInfo.minSampleShading = 0.0f;
    multisampleInfo.pSampleMask = nullptr;
    multisampleInfo.alphaToCoverageEnable = VK_FALSE;
    multisampleInfo.alphaToOneEnable = VK_FALSE;

    FfiColorBlendStatePlan cbPlan = skia_rs_ganesh_vk_gpu_pipeline_plan_color_blend(
            static_cast<uint8_t>(blendInfo.fEquation),
            static_cast<uint8_t>(blendInfo.fSrcBlend),
            static_cast<uint8_t>(blendInfo.fDstBlend),
            blendInfo.fWritesColor);
    VkPipelineColorBlendAttachmentState attachmentStates[1];
    memset(attachmentStates, 0, sizeof(attachmentStates));
    attachmentStates[0].blendEnable = cbPlan.blend_enable;
    attachmentStates[0].srcColorBlendFactor =
            static_cast<VkBlendFactor>(cbPlan.src_color_blend_factor);
    attachmentStates[0].dstColorBlendFactor =
            static_cast<VkBlendFactor>(cbPlan.dst_color_blend_factor);
    attachmentStates[0].colorBlendOp = static_cast<VkBlendOp>(cbPlan.color_blend_op);
    attachmentStates[0].srcAlphaBlendFactor =
            static_cast<VkBlendFactor>(cbPlan.src_alpha_blend_factor);
    attachmentStates[0].dstAlphaBlendFactor =
            static_cast<VkBlendFactor>(cbPlan.dst_alpha_blend_factor);
    attachmentStates[0].alphaBlendOp = static_cast<VkBlendOp>(cbPlan.alpha_blend_op);
    attachmentStates[0].colorWriteMask = cbPlan.color_write_mask;

    VkPipelineColorBlendStateCreateInfo colorBlendInfo;
    memset(&colorBlendInfo, 0, sizeof(VkPipelineColorBlendStateCreateInfo));
    colorBlendInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    colorBlendInfo.pNext = nullptr;
    colorBlendInfo.flags = 0;
    colorBlendInfo.logicOpEnable = VK_FALSE;
    colorBlendInfo.attachmentCount = 1;
    colorBlendInfo.pAttachments = attachmentStates;

    FfiRasterStatePlan rasterPlan = skia_rs_ganesh_vk_gpu_pipeline_plan_raster(
            isWireframe, gpu->caps()->wireframeMode(), useConservativeRaster);
    VkPipelineRasterizationStateCreateInfo rasterInfo;
    memset(&rasterInfo, 0, sizeof(VkPipelineRasterizationStateCreateInfo));
    rasterInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    rasterInfo.pNext = nullptr;
    rasterInfo.flags = 0;
    rasterInfo.depthClampEnable = VK_FALSE;
    rasterInfo.rasterizerDiscardEnable = VK_FALSE;
    rasterInfo.polygonMode = static_cast<VkPolygonMode>(rasterPlan.polygon_mode);
    rasterInfo.cullMode = rasterPlan.cull_mode;
    rasterInfo.frontFace = static_cast<VkFrontFace>(rasterPlan.front_face);
    rasterInfo.depthBiasEnable = VK_FALSE;
    rasterInfo.depthBiasConstantFactor = 0.0f;
    rasterInfo.depthBiasClamp = 0.0f;
    rasterInfo.depthBiasSlopeFactor = 0.0f;
    rasterInfo.lineWidth = rasterPlan.line_width;

    VkPipelineRasterizationConservativeStateCreateInfoEXT conservativeRasterInfo;
    if (rasterPlan.use_conservative_raster) {
        SkASSERT(gpu->caps()->conservativeRasterSupport());
        memset(&conservativeRasterInfo,
               0,
               sizeof(VkPipelineRasterizationConservativeStateCreateInfoEXT));
        conservativeRasterInfo.sType =
                VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_CONSERVATIVE_STATE_CREATE_INFO_EXT;
        conservativeRasterInfo.pNext = rasterInfo.pNext;
        conservativeRasterInfo.flags = 0;
        conservativeRasterInfo.conservativeRasterizationMode =
                static_cast<VkConservativeRasterizationModeEXT>(rasterPlan.conservative_mode);
        conservativeRasterInfo.extraPrimitiveOverestimationSize = 0;
        rasterInfo.pNext = &conservativeRasterInfo;
    }

    uint32_t rawDynStates[3];
    uint32_t dynCount = skia_rs_ganesh_vk_gpu_pipeline_dynamic_states(rawDynStates);
    VkDynamicState dynamicStates[3];
    for (uint32_t i = 0; i < dynCount; ++i) {
        dynamicStates[i] = static_cast<VkDynamicState>(rawDynStates[i]);
    }
    VkPipelineDynamicStateCreateInfo dynamicInfo;
    memset(&dynamicInfo, 0, sizeof(VkPipelineDynamicStateCreateInfo));
    dynamicInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamicInfo.pNext = VK_NULL_HANDLE;
    dynamicInfo.flags = 0;
    dynamicInfo.dynamicStateCount = dynCount;
    dynamicInfo.pDynamicStates = dynamicStates;

    VkGraphicsPipelineCreateInfo pipelineCreateInfo;
    memset(&pipelineCreateInfo, 0, sizeof(VkGraphicsPipelineCreateInfo));
    pipelineCreateInfo.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    pipelineCreateInfo.pNext = nullptr;
    pipelineCreateInfo.flags = 0;
    pipelineCreateInfo.stageCount = shaderStageCount;
    pipelineCreateInfo.pStages = shaderStageInfo;
    pipelineCreateInfo.pVertexInputState = &vertexInputInfo;
    pipelineCreateInfo.pInputAssemblyState = &inputAssemblyInfo;
    pipelineCreateInfo.pTessellationState = nullptr;
    pipelineCreateInfo.pViewportState = &viewportInfo;
    pipelineCreateInfo.pRasterizationState = &rasterInfo;
    pipelineCreateInfo.pMultisampleState = &multisampleInfo;
    pipelineCreateInfo.pDepthStencilState = &depthStencilInfo;
    pipelineCreateInfo.pColorBlendState = &colorBlendInfo;
    pipelineCreateInfo.pDynamicState = &dynamicInfo;
    pipelineCreateInfo.layout = layout;
    pipelineCreateInfo.renderPass = compatibleRenderPass;
    pipelineCreateInfo.subpass = subpass;
    pipelineCreateInfo.basePipelineHandle = VK_NULL_HANDLE;
    pipelineCreateInfo.basePipelineIndex = -1;

    VkPipeline vkPipeline = VK_NULL_HANDLE;
    VkResult err = VK_PIPELINE_COMPILE_REQUIRED;
    {
        TRACE_EVENT0_ALWAYS("skia.shaders", "CreateGraphicsPipeline");
#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
        __lsan::ScopedDisabler lsanDisabler;
#endif

        if (gpu->vkCaps().supportsPipelineCreationCacheControl()) {
            TRACE_EVENT0_ALWAYS("skia.shaders", "CreateGraphicsPipeline-CacheLookup");

            pipelineCreateInfo.flags |=
                    VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT;
            GR_VK_CALL_RESULT_NOCHECK(
                    gpu,
                    err,
                    CreateGraphicsPipelines(
                            gpu->device(), cache, 1, &pipelineCreateInfo, nullptr, &vkPipeline));
            gpu->checkVkResult(err);
        }

        if (skia_rs_ganesh_vk_gpu_pipeline_needs_compile_after_cache(static_cast<int32_t>(err))) {
            TRACE_EVENT0_ALWAYS(
                    "skia.shaders",
                    TRACE_STR_STATIC(gpu->vkCaps().supportsPipelineCreationCacheControl()
                                             ? "CreateGraphicsPipeline-CompileAfterCacheMiss"
                                             : "CreateGraphicsPipeline-CacheLookupOrCompile"));

            pipelineCreateInfo.flags &=
                    ~VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT;
            GR_VK_CALL_RESULT(
                    gpu,
                    err,
                    CreateGraphicsPipelines(
                            gpu->device(), cache, 1, &pipelineCreateInfo, nullptr, &vkPipeline));

            if (err == VK_SUCCESS) {
                gpu->pipelineCompileWasRequired();
            }
        }
    }
    if (err) {
        SkDebugf("Failed to create pipeline. Error: %d\n", err);
        return nullptr;
    }

    if (!ownsLayout) {
        layout = VK_NULL_HANDLE;
    }
    return sk_sp<GrVkPipeline>(new GrVkPipeline(gpu, vkPipeline, layout));
}

sk_sp<GrVkPipeline> GrVkPipeline::Make(GrVkGpu* gpu,
                                       const GrProgramInfo& programInfo,
                                       VkPipelineShaderStageCreateInfo* shaderStageInfo,
                                       int shaderStageCount,
                                       VkRenderPass compatibleRenderPass,
                                       VkPipelineLayout layout,
                                       VkPipelineCache cache,
                                       uint32_t subpass) {
    const GrGeometryProcessor& geomProc = programInfo.geomProc();
    const GrPipeline& pipeline = programInfo.pipeline();

    return Make(gpu,
                geomProc.vertexAttributes(),
                geomProc.instanceAttributes(),
                programInfo.primitiveType(),
                programInfo.origin(),
                programInfo.nonGLStencilSettings(),
                programInfo.numSamples(),
                programInfo.numSamples() > 1,
                pipeline.getXferProcessor().getBlendInfo(),
                pipeline.isWireframe(),
                pipeline.usesConservativeRaster(),
                subpass,
                shaderStageInfo,
                shaderStageCount,
                compatibleRenderPass,
                layout,
                /*ownsLayout=*/true,
                cache);
}

void GrVkPipeline::freeGPUData() const {
    GR_VK_CALL(fGpu->vkInterface(), DestroyPipeline(fGpu->device(), fPipeline, nullptr));
    if (fPipelineLayout != VK_NULL_HANDLE) {
        GR_VK_CALL(fGpu->vkInterface(),
                   DestroyPipelineLayout(fGpu->device(), fPipelineLayout, nullptr));
    }
}

void GrVkPipeline::SetDynamicScissorRectState(GrVkGpu* gpu,
                                              GrVkCommandBuffer* cmdBuffer,
                                              SkISize colorAttachmentDimensions,
                                              GrSurfaceOrigin rtOrigin,
                                              const SkIRect& scissorRect) {
    SkASSERT(scissorRect.isEmpty() ||
             SkIRect::MakeSize(colorAttachmentDimensions).contains(scissorRect));
    VkRect2D scissor = from_ffi_vk_rect2d(skia_rs_ganesh_vk_gpu_pipeline_dynamic_scissor(
            colorAttachmentDimensions.width(),
            colorAttachmentDimensions.height(),
            static_cast<int32_t>(rtOrigin),
            to_ffi_irect(scissorRect)));
    SkASSERT(scissor.offset.x >= 0);
    SkASSERT(scissor.offset.y >= 0);
    cmdBuffer->setScissor(gpu, 0, 1, &scissor);
}

void GrVkPipeline::SetDynamicViewportState(GrVkGpu* gpu,
                                           GrVkCommandBuffer* cmdBuffer,
                                           SkISize colorAttachmentDimensions) {
    VkViewport viewport = from_ffi_vk_viewport(skia_rs_ganesh_vk_gpu_pipeline_dynamic_viewport(
            colorAttachmentDimensions.width(), colorAttachmentDimensions.height()));
    cmdBuffer->setViewport(gpu, 0, 1, &viewport);
}

void GrVkPipeline::SetDynamicBlendConstantState(GrVkGpu* gpu,
                                                GrVkCommandBuffer* cmdBuffer,
                                                const skgpu::Swizzle& swizzle,
                                                const GrXferProcessor& xferProcessor) {
    const skgpu::BlendInfo& blendInfo = xferProcessor.getBlendInfo();
    float inConst[4] = {
            blendInfo.fBlendConstant.fR,
            blendInfo.fBlendConstant.fG,
            blendInfo.fBlendConstant.fB,
            blendInfo.fBlendConstant.fA,
    };
    FfiDynamicBlendConstantsResult res = skia_rs_ganesh_vk_gpu_pipeline_dynamic_blend_constants(
            static_cast<uint8_t>(blendInfo.fSrcBlend),
            static_cast<uint8_t>(blendInfo.fDstBlend),
            swizzle.asKey(),
            inConst);
    if (res.should_set) {
        cmdBuffer->setBlendConstants(gpu, res.constants);
    }
}

// ============================================================================
// 2. GrVkPipelineState (`src/gpu/ganesh/vk/GrVkPipelineState.cpp`)
// ============================================================================

GrVkPipelineState::GrVkPipelineState(
        GrVkGpu* gpu,
        sk_sp<const GrVkPipeline> pipeline,
        const GrVkDescriptorSetManager::Handle& samplerDSHandle,
        const GrGLSLBuiltinUniformHandles& builtinUniformHandles,
        const UniformInfoArray& uniforms,
        uint32_t uniformSize,
        bool usePushConstants,
        const UniformInfoArray& samplers,
        std::unique_ptr<GrGeometryProcessor::ProgramImpl> gpImpl,
        std::unique_ptr<GrXferProcessor::ProgramImpl> xpImpl,
        std::vector<std::unique_ptr<GrFragmentProcessor::ProgramImpl>> fpImpls)
        : fPipeline(std::move(pipeline))
        , fSamplerDSHandle(samplerDSHandle)
        , fBuiltinUniformHandles(builtinUniformHandles)
        , fGPImpl(std::move(gpImpl))
        , fXPImpl(std::move(xpImpl))
        , fFPImpls(std::move(fpImpls))
        , fDataManager(uniforms, uniformSize, usePushConstants) {
    fNumSamplers = samplers.count();
    for (const auto& sampler : samplers.items()) {
        if (sampler.fImmutableSampler) {
            sampler.fImmutableSampler->ref();
        }
        fImmutableSamplers.push_back(sampler.fImmutableSampler.get());
    }
}

GrVkPipelineState::~GrVkPipelineState() {
    SkASSERT(!fPipeline);
}

void GrVkPipelineState::freeGPUResources(GrVkGpu* gpu) {
    fPipeline.reset();
    fDataManager.releaseData();
    for (int i = 0; i < fImmutableSamplers.size(); ++i) {
        if (fImmutableSamplers[i]) {
            fImmutableSamplers[i]->unref();
            fImmutableSamplers[i] = nullptr;
        }
    }
}

bool GrVkPipelineState::setAndBindUniforms(GrVkGpu* gpu,
                                           SkISize colorAttachmentDimensions,
                                           const GrProgramInfo& programInfo,
                                           GrVkCommandBuffer* commandBuffer) {
    this->setRenderTargetState(colorAttachmentDimensions, programInfo.origin());

    fGPImpl->setData(fDataManager, *gpu->caps()->shaderCaps(), programInfo.geomProc());

    for (int i = 0; i < programInfo.pipeline().numFragmentProcessors(); ++i) {
        const auto& fp = programInfo.pipeline().getFragmentProcessor(i);
        fp.visitWithImpls(
                [&](const GrFragmentProcessor& fp, GrFragmentProcessor::ProgramImpl& impl) {
                    impl.setData(fDataManager, fp);
                },
                *fFPImpls[i]);
    }

    programInfo.pipeline().setDstTextureUniforms(fDataManager, &fBuiltinUniformHandles);
    fXPImpl->setData(fDataManager, programInfo.pipeline().getXferProcessor());

    auto [uniformBuffer, success] =
            fDataManager.uploadUniforms(gpu, fPipeline->layout(), commandBuffer);
    if (!success) {
        return false;
    }
    if (uniformBuffer) {
        const GrVkBuffer* vkBuffer = static_cast<GrVkBuffer*>(uniformBuffer.get());
        static const int kUniformDSIdx = GrVkUniformHandler::kUniformBufferDescSet;
        commandBuffer->bindDescriptorSets(gpu,
                                          fPipeline->layout(),
                                          kUniformDSIdx,
                                          /*setCount=*/1,
                                          vkBuffer->uniformDescriptorSet(),
                                          /*dynamicOffsetCount=*/0,
                                          /*dynamicOffsets=*/nullptr);
        commandBuffer->addGrBuffer(std::move(uniformBuffer));
    }
    return true;
}

bool GrVkPipelineState::setAndBindTextures(GrVkGpu* gpu,
                                           const GrGeometryProcessor& geomProc,
                                           const GrPipeline& pipeline,
                                           const GrSurfaceProxy* const geomProcTextures[],
                                           GrVkCommandBuffer* commandBuffer) {
    SkASSERT(geomProcTextures || !geomProc.numTextureSamplers());
    if (skia_rs_ganesh_vk_gpu_ps_plan_sampler_binding(fNumSamplers, false) == 0) {
        return true;
    }
    struct SamplerBindings {
        GrSamplerState fState;
        GrVkTexture* fTexture;
    };
    AutoSTArray<8, SamplerBindings> samplerBindings(fNumSamplers);
    int currTextureBinding = 0;

    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        SkASSERT(geomProcTextures[i]->asTextureProxy());
        const auto& sampler = geomProc.textureSampler(i);
        auto texture = static_cast<GrVkTexture*>(geomProcTextures[i]->peekTexture());
        samplerBindings[currTextureBinding++] = {sampler.samplerState(), texture};
    }

    if (GrTexture* dstTexture = pipeline.peekDstTexture()) {
        samplerBindings[currTextureBinding++] = {GrSamplerState::Filter::kNearest,
                                                 static_cast<GrVkTexture*>(dstTexture)};
    }

    pipeline.visitTextureEffects([&](const GrTextureEffect& te) {
        GrSamplerState samplerState = te.samplerState();
        auto* texture = static_cast<GrVkTexture*>(te.texture());
        samplerBindings[currTextureBinding++] = {samplerState, texture};
    });

    SkASSERT(fNumSamplers == currTextureBinding);
    static const int kSamplerDSIdx = GrVkUniformHandler::kSamplerDescSet;

    const GrVkDescriptorSet* cachedSingleDS = nullptr;
    if (fNumSamplers == 1) {
        cachedSingleDS =
                samplerBindings[0].fTexture->cachedSingleDescSet(samplerBindings[0].fState);
    }
    if (skia_rs_ganesh_vk_gpu_ps_plan_sampler_binding(fNumSamplers, cachedSingleDS != nullptr) ==
        1) {
        auto texture = samplerBindings[0].fTexture;
        auto texAttachment = texture->textureImage();
        commandBuffer->addGrSurface(sk_ref_sp<const GrSurface>(texture));
        commandBuffer->addResource(texAttachment->textureView());
        commandBuffer->addResource(texAttachment->resource());
        commandBuffer->addRecycledResource(cachedSingleDS);
        commandBuffer->bindDescriptorSets(gpu,
                                          fPipeline->layout(),
                                          kSamplerDSIdx,
                                          /*setCount=*/1,
                                          cachedSingleDS->descriptorSet(),
                                          /*dynamicOffsetCount=*/0,
                                          /*dynamicOffsets=*/nullptr);
        return true;
    }

    const GrVkDescriptorSet* descriptorSet =
            gpu->resourceProvider().getSamplerDescriptorSet(fSamplerDSHandle);
    if (!descriptorSet) {
        return false;
    }

    for (int i = 0; i < fNumSamplers; ++i) {
        GrSamplerState state = samplerBindings[i].fState;
        GrVkTexture* texture = samplerBindings[i].fTexture;
        auto texAttachment = texture->textureImage();

        const GrVkImageView* textureView = texAttachment->textureView();
        const GrVkSampler* sampler = nullptr;
        if (fImmutableSamplers[i]) {
            sampler = fImmutableSamplers[i];
        } else {
            sampler = gpu->resourceProvider().findOrCreateCompatibleSampler(
                    state, texAttachment->ycbcrConversionInfo());
            if (!sampler) {
                descriptorSet->recycle();
                return false;
            }
        }
        SkASSERT(sampler);

        VkDescriptorImageInfo imageInfo;
        memset(&imageInfo, 0, sizeof(VkDescriptorImageInfo));
        imageInfo.sampler = fImmutableSamplers[i] ? VK_NULL_HANDLE : sampler->sampler();
        imageInfo.imageView = textureView->imageView();
        imageInfo.imageLayout = VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL;

        VkWriteDescriptorSet writeInfo;
        memset(&writeInfo, 0, sizeof(VkWriteDescriptorSet));
        writeInfo.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        writeInfo.pNext = nullptr;
        writeInfo.dstSet = *descriptorSet->descriptorSet();
        writeInfo.dstBinding = i;
        writeInfo.dstArrayElement = 0;
        writeInfo.descriptorCount = 1;
        writeInfo.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        writeInfo.pImageInfo = &imageInfo;
        writeInfo.pBufferInfo = nullptr;
        writeInfo.pTexelBufferView = nullptr;

        GR_VK_CALL(gpu->vkInterface(),
                   UpdateDescriptorSets(gpu->device(), 1, &writeInfo, 0, nullptr));
        commandBuffer->addResource(sampler);
        if (!fImmutableSamplers[i]) {
            sampler->unref();
        }
        commandBuffer->addResource(textureView);
        commandBuffer->addResource(texAttachment->resource());
    }
    if (fNumSamplers == 1) {
        GrSamplerState state = samplerBindings[0].fState;
        GrVkTexture* texture = samplerBindings[0].fTexture;
        texture->addDescriptorSetToCache(descriptorSet, state);
    }

    commandBuffer->bindDescriptorSets(gpu,
                                      fPipeline->layout(),
                                      kSamplerDSIdx,
                                      /*setCount=*/1,
                                      descriptorSet->descriptorSet(),
                                      /*dynamicOffsetCount=*/0,
                                      /*dynamicOffsets=*/nullptr);
    commandBuffer->addRecycledResource(descriptorSet);
    descriptorSet->recycle();
    return true;
}

bool GrVkPipelineState::setAndBindInputAttachment(GrVkGpu* gpu,
                                                  gr_rp<const GrVkDescriptorSet> inputDescSet,
                                                  GrVkCommandBuffer* commandBuffer) {
    SkASSERT(inputDescSet);
    commandBuffer->bindDescriptorSets(gpu,
                                      fPipeline->layout(),
                                      GrVkUniformHandler::kInputDescSet,
                                      /*setCount=*/1,
                                      inputDescSet->descriptorSet(),
                                      /*dynamicOffsetCount=*/0,
                                      /*dynamicOffsets=*/nullptr);
    commandBuffer->addRecycledResource(std::move(inputDescSet));
    return true;
}

void GrVkPipelineState::setRenderTargetState(SkISize colorAttachmentDimensions,
                                             GrSurfaceOrigin origin) {
    SkASSERT(fBuiltinUniformHandles.fRTAdjustmentUni.isValid());
    if (fRenderTargetState.fRenderTargetOrigin != origin ||
        fRenderTargetState.fRenderTargetSize != colorAttachmentDimensions) {
        fRenderTargetState.fRenderTargetSize = colorAttachmentDimensions;
        fRenderTargetState.fRenderTargetOrigin = origin;

        FfiRenderTargetUniformVectors vecs = skia_rs_ganesh_vk_gpu_ps_rt_adjust_and_flip(
                colorAttachmentDimensions.width(),
                colorAttachmentDimensions.height(),
                static_cast<int32_t>(origin));
        fDataManager.set4fv(fBuiltinUniformHandles.fRTAdjustmentUni, 1, vecs.rt_adjust);
        if (fBuiltinUniformHandles.fRTFlipUni.isValid()) {
            fDataManager.set2fv(fBuiltinUniformHandles.fRTFlipUni, 1, vecs.rt_flip);
        }
    }
}

void GrVkPipelineState::bindPipeline(const GrVkGpu* gpu, GrVkCommandBuffer* commandBuffer) {
    commandBuffer->bindPipeline(gpu, fPipeline);
}

// ============================================================================
// 3. GrVkPipelineStateBuilder (`src/gpu/ganesh/vk/GrVkPipelineStateBuilder.cpp`)
// ============================================================================

GrVkPipelineState* GrVkPipelineStateBuilder::CreatePipelineState(
        GrVkGpu* gpu,
        const GrProgramDesc& desc,
        const GrProgramInfo& programInfo,
        VkRenderPass compatibleRenderPass,
        bool overrideSubpassForResolveLoad) {
    GrVkResourceProvider& resourceProvider = gpu->resourceProvider();
    resourceProvider.pipelineStateCache()->stats()->incShaderCompilations();

    SkAutoLocaleSetter als("C");
    GrVkPipelineStateBuilder builder(gpu, desc, programInfo);
    if (!builder.emitAndInstallProcs()) {
        return nullptr;
    }
    return builder.finalize(desc, compatibleRenderPass, overrideSubpassForResolveLoad);
}

GrVkPipelineStateBuilder::GrVkPipelineStateBuilder(GrVkGpu* gpu,
                                                   const GrProgramDesc& desc,
                                                   const GrProgramInfo& programInfo)
        : INHERITED(desc, programInfo), fGpu(gpu), fVaryingHandler(this), fUniformHandler(this) {}

const GrCaps* GrVkPipelineStateBuilder::caps() const {
    return fGpu->caps();
}

void GrVkPipelineStateBuilder::finalizeFragmentSecondaryColor(GrShaderVar& outputColor) {
    outputColor.addLayoutQualifier("location = 0, index = 1");
}

bool GrVkPipelineStateBuilder::createVkShaderModule(VkShaderStageFlagBits stage,
                                                    const std::string& sksl,
                                                    VkShaderModule* shaderModule,
                                                    VkPipelineShaderStageCreateInfo* stageInfo,
                                                    const SkSL::ProgramSettings& settings,
                                                    SkSL::NativeShader* outSPIRV,
                                                    SkSL::Program::Interface* outInterface) {
    if (!GrCompileVkShaderModule(
                fGpu, sksl, stage, shaderModule, stageInfo, settings, outSPIRV, outInterface)) {
        return false;
    }
    if (outInterface->fRTFlipUniform != SkSL::Program::Interface::kRTFlip_None) {
        this->addRTFlipUniform(SKSL_RTFLIP_NAME);
    }
    return true;
}

bool GrVkPipelineStateBuilder::installVkShaderModule(VkShaderStageFlagBits stage,
                                                     const GrGLSLShaderBuilder& builder,
                                                     VkShaderModule* shaderModule,
                                                     VkPipelineShaderStageCreateInfo* stageInfo,
                                                     const SkSL::NativeShader& spirv,
                                                     SkSL::Program::Interface interface) {
    if (!GrInstallVkShaderModule(fGpu, spirv, stage, shaderModule, stageInfo)) {
        return false;
    }
    if (interface.fRTFlipUniform != SkSL::Program::Interface::kRTFlip_None) {
        this->addRTFlipUniform(SKSL_RTFLIP_NAME);
    }
    return true;
}

int GrVkPipelineStateBuilder::loadShadersFromCache(SkReadBuffer* cached,
                                                   VkShaderModule outShaderModules[],
                                                   VkPipelineShaderStageCreateInfo* outStageInfo) {
    SkSL::NativeShader shaders[kGrShaderTypeCount];
    SkSL::Program::Interface interfaces[kGrShaderTypeCount];

    if (!GrPersistentCacheUtils::UnpackCachedShaders(
                cached, shaders, /*areShadersBinary=*/true, interfaces, kGrShaderTypeCount)) {
        return 0;
    }

    bool success = this->installVkShaderModule(VK_SHADER_STAGE_VERTEX_BIT,
                                               fVS,
                                               &outShaderModules[kVertex_GrShaderType],
                                               &outStageInfo[0],
                                               shaders[kVertex_GrShaderType],
                                               interfaces[kVertex_GrShaderType]);

    success = success && this->installVkShaderModule(VK_SHADER_STAGE_FRAGMENT_BIT,
                                                     fFS,
                                                     &outShaderModules[kFragment_GrShaderType],
                                                     &outStageInfo[1],
                                                     shaders[kFragment_GrShaderType],
                                                     interfaces[kFragment_GrShaderType]);

    if (!success) {
        for (int i = 0; i < kGrShaderTypeCount; ++i) {
            if (outShaderModules[i]) {
                GR_VK_CALL(fGpu->vkInterface(),
                           DestroyShaderModule(fGpu->device(), outShaderModules[i], nullptr));
                outShaderModules[i] = VK_NULL_HANDLE;
            }
        }
        return 0;
    }
    return 2;
}

void GrVkPipelineStateBuilder::storeShadersInCache(const SkSL::NativeShader shaders[],
                                                   const SkSL::Program::Interface interfaces[]) {
    size_t keyLen = skia_rs_ganesh_vk_gpu_psb_cache_key_length(this->desc().initialKeyLength());
    sk_sp<SkData> key = SkData::MakeWithoutCopy(this->desc().asKey(), keyLen);
    SkString description = GrProgramDesc::Describe(fProgramInfo, *this->caps());

    SkFourByteTag tag = skia_rs_ganesh_vk_gpu_psb_select_store_tag(shaders[0].isBinary());
    sk_sp<SkData> data = GrPersistentCacheUtils::PackCachedShaders(
            tag, shaders, interfaces, kGrShaderTypeCount);

    this->gpu()->getContext()->priv().getPersistentCache()->store(*key, *data, description);
}

GrVkPipelineState* GrVkPipelineStateBuilder::finalize(const GrProgramDesc& desc,
                                                      VkRenderPass compatibleRenderPass,
                                                      bool overrideSubpassForResolveLoad) {
    TRACE_EVENT0("skia.shaders", TRACE_FUNC);

    VkDescriptorSetLayout dsLayout[GrVkUniformHandler::kDescSetCount];
    VkShaderModule shaderModules[kGrShaderTypeCount] = {VK_NULL_HANDLE, VK_NULL_HANDLE};

    GrVkResourceProvider& resourceProvider = fGpu->resourceProvider();
    dsLayout[GrVkUniformHandler::kUniformBufferDescSet] = resourceProvider.getUniformDSLayout();

    GrVkDescriptorSetManager::Handle samplerDSHandle;
    resourceProvider.getSamplerDescriptorSetHandle(
            VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, fUniformHandler, &samplerDSHandle);
    dsLayout[GrVkUniformHandler::kSamplerDescSet] =
            resourceProvider.getSamplerDSLayout(samplerDSHandle);
    dsLayout[GrVkUniformHandler::kInputDescSet] = resourceProvider.getInputDSLayout();

    this->finalizeShaders();

    bool usePushConstants = fUniformHandler.usePushConstants();
    VkPipelineShaderStageCreateInfo shaderStageInfo[3];
    SkSL::ProgramSettings settings;
    settings.fRTFlipBinding = this->gpu()->vkCaps().getFragmentUniformBinding();
    settings.fRTFlipSet = this->gpu()->vkCaps().getFragmentUniformSet();
    settings.fSharpenTextures =
            this->gpu()->getContext()->priv().options().fSharpenMipmappedTextures;
    settings.fRTFlipOffset = fUniformHandler.getRTFlipOffset();
    settings.fUseVulkanPushConstantsForGaneshRTAdjust = usePushConstants;
    if (fFS.fForceHighPrecision) {
        settings.fForceHighPrecision = true;
    }
    SkASSERT(!this->fragColorIsInOut());

    sk_sp<SkData> cached;
    SkReadBuffer reader;
    SkFourByteTag shaderType = 0;
    auto persistentCache = fGpu->getContext()->priv().getPersistentCache();
    if (persistentCache) {
        size_t keyLen = skia_rs_ganesh_vk_gpu_psb_cache_key_length(desc.initialKeyLength());
        sk_sp<SkData> key = SkData::MakeWithoutCopy(desc.asKey(), keyLen);
        cached = persistentCache->load(*key);
        if (cached) {
            reader.setMemory(cached->data(), cached->size());
            shaderType = GrPersistentCacheUtils::GetType(&reader);
        }
    }

    uint32_t cacheAction = skia_rs_ganesh_vk_gpu_psb_classify_cache_tag(shaderType);
    int numShaderStages = 0;
    if (cacheAction == 1) {  // LoadSpirvFromCache
        numShaderStages = this->loadShadersFromCache(&reader, shaderModules, shaderStageInfo);
    }

    if (!numShaderStages) {
        numShaderStages = 2;
        SkSL::NativeShader shaders[kGrShaderTypeCount];
        SkSL::Program::Interface interfaces[kGrShaderTypeCount];

        std::string* sksl[kGrShaderTypeCount] = {
                &fVS.fCompilerString,
                &fFS.fCompilerString,
        };
        SkSL::NativeShader cached_sksl[kGrShaderTypeCount];
        if (cacheAction == 2) {  // CompileFromCachedSksl
            if (GrPersistentCacheUtils::UnpackCachedShaders(&reader,
                                                            cached_sksl,
                                                            /*areShadersBinary=*/false,
                                                            interfaces,
                                                            kGrShaderTypeCount)) {
                for (int i = 0; i < kGrShaderTypeCount; ++i) {
                    sksl[i] = &cached_sksl[i].fText;
                }
            }
        }

        bool success = this->createVkShaderModule(VK_SHADER_STAGE_VERTEX_BIT,
                                                  *sksl[kVertex_GrShaderType],
                                                  &shaderModules[kVertex_GrShaderType],
                                                  &shaderStageInfo[0],
                                                  settings,
                                                  &shaders[kVertex_GrShaderType],
                                                  &interfaces[kVertex_GrShaderType]);

        success = success && this->createVkShaderModule(VK_SHADER_STAGE_FRAGMENT_BIT,
                                                        *sksl[kFragment_GrShaderType],
                                                        &shaderModules[kFragment_GrShaderType],
                                                        &shaderStageInfo[1],
                                                        settings,
                                                        &shaders[kFragment_GrShaderType],
                                                        &interfaces[kFragment_GrShaderType]);

        if (!success) {
            for (int i = 0; i < kGrShaderTypeCount; ++i) {
                if (shaderModules[i]) {
                    GR_VK_CALL(fGpu->vkInterface(),
                               DestroyShaderModule(fGpu->device(), shaderModules[i], nullptr));
                    shaderModules[i] = VK_NULL_HANDLE;
                }
            }
            return nullptr;
        }

        if (persistentCache && !cached) {
            if (fGpu->getContext()->priv().options().fShaderCacheStrategy ==
                GrContextOptions::ShaderCacheStrategy::kSkSL) {
                SkSL::NativeShader prettySkSL[kGrShaderTypeCount];
                for (int i = 0; i < kGrShaderTypeCount; ++i) {
                    prettySkSL[i].fText = SkShaderUtils::PrettyPrint(*sksl[i]);
                }
                this->storeShadersInCache(prettySkSL, interfaces);
            } else {
                this->storeShadersInCache(shaders, interfaces);
            }
        }
    }

    FfiPipelineLayoutPlan layoutPlan = skia_rs_ganesh_vk_gpu_psb_plan_pipeline_layout(
            static_cast<uint32_t>(fProgramInfo.renderPassBarriers()),
            usePushConstants,
            fUniformHandler.currentOffset(),
            fGpu->vkCaps().getPushConstantStageFlags());

    VkPipelineLayoutCreateInfo layoutCreateInfo;
    memset(&layoutCreateInfo, 0, sizeof(VkPipelineLayoutCreateInfo));
    layoutCreateInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutCreateInfo.pNext = nullptr;
    layoutCreateInfo.flags = 0;
    layoutCreateInfo.setLayoutCount = layoutPlan.set_layout_count;
    layoutCreateInfo.pSetLayouts = dsLayout;
    VkPushConstantRange pushConstantRange = {};
    if (layoutPlan.push_constant_range_count > 0) {
        SkASSERT(!SkToBool(layoutPlan.push_constant_size & 0x3));
        pushConstantRange.stageFlags = layoutPlan.push_constant_stage_flags;
        pushConstantRange.offset = layoutPlan.push_constant_offset;
        pushConstantRange.size = layoutPlan.push_constant_size;
        layoutCreateInfo.pushConstantRangeCount = layoutPlan.push_constant_range_count;
        layoutCreateInfo.pPushConstantRanges = &pushConstantRange;
    } else {
        layoutCreateInfo.pushConstantRangeCount = 0;
        layoutCreateInfo.pPushConstantRanges = nullptr;
    }

    VkPipelineLayout pipelineLayout;
    VkResult result;
    GR_VK_CALL_RESULT(
            fGpu,
            result,
            CreatePipelineLayout(fGpu->device(), &layoutCreateInfo, nullptr, &pipelineLayout));
    if (result != VK_SUCCESS) {
        return nullptr;
    }

    uint32_t subpass = skia_rs_ganesh_vk_gpu_psb_compute_subpass(
            overrideSubpassForResolveLoad,
            static_cast<uint32_t>(fProgramInfo.colorLoadOp()),
            fGpu->vkCaps().programInfoWillUseDiscardableMSAA(fProgramInfo));

    sk_sp<const GrVkPipeline> pipeline = resourceProvider.makePipeline(
            fProgramInfo, shaderStageInfo, numShaderStages, compatibleRenderPass, pipelineLayout, subpass);

    for (int i = 0; i < kGrShaderTypeCount; ++i) {
        if (shaderModules[i]) {
            GR_VK_CALL(fGpu->vkInterface(),
                       DestroyShaderModule(fGpu->device(), shaderModules[i], nullptr));
            shaderModules[i] = VK_NULL_HANDLE;
        }
    }

    if (!pipeline) {
        GR_VK_CALL(fGpu->vkInterface(),
                   DestroyPipelineLayout(fGpu->device(), pipelineLayout, nullptr));
        return nullptr;
    }

    return new GrVkPipelineState(fGpu,
                                 std::move(pipeline),
                                 samplerDSHandle,
                                 fUniformHandles,
                                 fUniformHandler.fUniforms,
                                 fUniformHandler.currentOffset(),
                                 fUniformHandler.usePushConstants(),
                                 fUniformHandler.fSamplers,
                                 std::move(fGPImpl),
                                 std::move(fXPImpl),
                                 std::move(fFPImpls));
}

// ============================================================================
// 4. GrVkPipelineStateCache (`src/gpu/ganesh/vk/GrVkPipelineStateCache.cpp`)
// ============================================================================

#ifdef SK_DEBUG
static const bool c_DisplayVkPipelineCache{false};
#endif

struct GrVkResourceProvider::PipelineStateCache::Entry {
    Entry(GrVkGpu* gpu, GrVkPipelineState* pipelineState)
            : fGpu(gpu), fPipelineState(pipelineState) {}

    ~Entry() {
        if (fPipelineState) {
            fPipelineState->freeGPUResources(fGpu);
        }
    }

    GrVkGpu* fGpu;
    std::unique_ptr<GrVkPipelineState> fPipelineState;
};

GrVkResourceProvider::PipelineStateCache::PipelineStateCache(GrVkGpu* gpu)
        : fMap(gpu->getContext()->priv().options().fRuntimeProgramCacheSize), fGpu(gpu) {}

GrVkResourceProvider::PipelineStateCache::~PipelineStateCache() {
    SkASSERT(0 == fMap.count());
#ifdef SK_DEBUG
    if (c_DisplayVkPipelineCache) {
        using CacheResult = Stats::ProgramCacheResult;
        int misses = fStats.numInlineProgramCacheResult(CacheResult::kMiss) +
                     fStats.numPreProgramCacheResult(CacheResult::kMiss);
        int total = misses + fStats.numInlineProgramCacheResult(CacheResult::kHit) +
                    fStats.numPreProgramCacheResult(CacheResult::kHit);
        SkDebugf("--- Pipeline State Cache ---\n");
        SkDebugf("Total requests: %d\n", total);
        SkDebugf("Cache misses: %d\n", misses);
        SkDebugf("Cache miss %%: %f\n", (total > 0) ? 100.f * misses / total : 0.0f);
    }
#endif
}

void GrVkResourceProvider::PipelineStateCache::release() {
    fMap.reset();
}

GrVkPipelineState* GrVkResourceProvider::PipelineStateCache::findOrCreatePipelineState(
        GrRenderTarget* renderTarget,
        const GrProgramInfo& programInfo,
        VkRenderPass compatibleRenderPass,
        bool overrideSubpassForResolveLoad) {
#ifdef SK_DEBUG
    if (programInfo.isStencilEnabled()) {
        SkASSERT(renderTarget->getStencilAttachment(programInfo.numSamples() > 1));
        SkASSERT(renderTarget->numStencilBits(programInfo.numSamples() > 1) == 8);
        SkASSERT(renderTarget->getStencilAttachment(programInfo.numSamples() > 1)->numSamples() ==
                 programInfo.numSamples());
    }
#endif

    auto flags = static_cast<GrCaps::ProgramDescOverrideFlags>(
            skia_rs_ganesh_vk_gpu_psc_override_flags(overrideSubpassForResolveLoad));

    GrProgramDesc desc = fGpu->caps()->makeDesc(renderTarget, programInfo, flags);
    if (!desc.isValid()) {
        GrCapsDebugf(fGpu->caps(), "Failed to build vk program descriptor!\n");
        return nullptr;
    }

    Stats::ProgramCacheResult stat;
    auto tmp = this->findOrCreatePipelineStateImpl(
            desc, programInfo, compatibleRenderPass, overrideSubpassForResolveLoad, &stat);
    if (!tmp) {
        fStats.incNumInlineCompilationFailures();
    } else {
        fStats.incNumInlineProgramCacheResult(stat);
    }

    return tmp;
}

GrVkPipelineState* GrVkResourceProvider::PipelineStateCache::findOrCreatePipelineStateImpl(
        const GrProgramDesc& desc,
        const GrProgramInfo& programInfo,
        VkRenderPass compatibleRenderPass,
        bool overrideSubpassForResolveLoad,
        Stats::ProgramCacheResult* stat) {
    if (stat) {
        *stat = Stats::ProgramCacheResult::kHit;
    }

    std::unique_ptr<Entry>* entry = fMap.find(desc);
    if (!entry) {
        if (stat) {
            *stat = Stats::ProgramCacheResult::kMiss;
        }
        GrVkPipelineState* pipelineState(GrVkPipelineStateBuilder::CreatePipelineState(
                fGpu, desc, programInfo, compatibleRenderPass, overrideSubpassForResolveLoad));
        if (!pipelineState) {
            return nullptr;
        }
        entry = fMap.insert(desc, std::make_unique<Entry>(fGpu, pipelineState));
        return (*entry)->fPipelineState.get();
    }
    return (*entry)->fPipelineState.get();
}

// ============================================================================
// 5. GrVkPipelineStateDataManager (`src/gpu/ganesh/vk/GrVkPipelineStateDataManager.cpp`)
// ============================================================================

GrVkPipelineStateDataManager::GrVkPipelineStateDataManager(const UniformInfoArray& uniforms,
                                                           uint32_t uniformSize,
                                                           bool usePushConstants)
        : INHERITED(uniforms.count(), uniformSize), fUsePushConstants(usePushConstants) {
    int i = 0;
    GrVkUniformHandler::Layout memLayout = static_cast<GrVkUniformHandler::Layout>(
            skia_rs_ganesh_vk_gpu_data_mgr_select_layout(usePushConstants));
    for (const auto& uniformInfo : uniforms.items()) {
        Uniform& uniform = fUniforms[i];
        SkASSERT(GrShaderVar::kNonArray == uniformInfo.fVariable.getArrayCount() ||
                 uniformInfo.fVariable.getArrayCount() > 0);
        SkDEBUGCODE(uniform.fArrayCount = uniformInfo.fVariable.getArrayCount();)
        uniform.fOffset = uniformInfo.fOffsets[memLayout];
        uniform.setType(uniformInfo.fVariable.getType());
        ++i;
    }
}

std::pair<sk_sp<GrGpuBuffer>, bool> GrVkPipelineStateDataManager::uploadUniforms(
        GrVkGpu* gpu, VkPipelineLayout layout, GrVkCommandBuffer* commandBuffer) {
    uint32_t action = skia_rs_ganesh_vk_gpu_data_mgr_plan_upload(
            fUniformSize, fUsePushConstants, fUniformsDirty);
    switch (action) {
        case 0:  // SkipEmpty
            return std::make_pair(nullptr, true);
        case 1:  // PushConstants
            commandBuffer->pushConstants(gpu,
                                         layout,
                                         gpu->vkCaps().getPushConstantStageFlags(),
                                         0,
                                         fUniformSize,
                                         fUniformData.get());
            fUniformBuffer = nullptr;
            break;
        case 2:  // CreateUbo
        {
            GrResourceProvider* resourceProvider = gpu->getContext()->priv().resourceProvider();
            fUniformBuffer = resourceProvider->createBuffer(fUniformData.get(),
                                                            fUniformSize,
                                                            GrGpuBufferType::kUniform,
                                                            kDynamic_GrAccessPattern);
            if (!fUniformBuffer) {
                return std::make_pair(nullptr, false);
            }
            fUniformsDirty = false;
            break;
        }
        default:  // ReuseUbo
            break;
    }

    return std::make_pair(fUniformBuffer, true);
}

void GrVkPipelineStateDataManager::set1iv(UniformHandle u,
                                          int arrayCount,
                                          const int32_t v[]) const {
    if (fUsePushConstants) {
        const Uniform& uni = fUniforms[u.toIndex()];
        SkASSERT(uni.type() == SkSLType::kInt || uni.type() == SkSLType::kShort);
        SkASSERT(arrayCount > 0);
        SkASSERT(arrayCount <= uni.fArrayCount ||
                 (1 == arrayCount && GrShaderVar::kNonArray == uni.fArrayCount));

        void* buffer = this->getBufferPtrAndMarkDirty(uni);
        memcpy(buffer, v, skia_rs_ganesh_vk_gpu_data_mgr_std430_copy_bytes(1, arrayCount));
    } else {
        return this->INHERITED::set1iv(u, arrayCount, v);
    }
}

void GrVkPipelineStateDataManager::set1fv(UniformHandle u,
                                          int arrayCount,
                                          const float v[]) const {
    if (fUsePushConstants) {
        const Uniform& uni = fUniforms[u.toIndex()];
        SkASSERT(uni.type() == SkSLType::kFloat || uni.type() == SkSLType::kHalf);
        SkASSERT(arrayCount > 0);
        SkASSERT(arrayCount <= uni.fArrayCount ||
                 (1 == arrayCount && GrShaderVar::kNonArray == uni.fArrayCount));

        void* buffer = this->getBufferPtrAndMarkDirty(uni);
        memcpy(buffer, v, skia_rs_ganesh_vk_gpu_data_mgr_std430_copy_bytes(1, arrayCount));
    } else {
        return this->INHERITED::set1fv(u, arrayCount, v);
    }
}

void GrVkPipelineStateDataManager::set2iv(UniformHandle u,
                                          int arrayCount,
                                          const int32_t v[]) const {
    if (fUsePushConstants) {
        const Uniform& uni = fUniforms[u.toIndex()];
        SkASSERT(uni.type() == SkSLType::kInt2 || uni.type() == SkSLType::kShort2);
        SkASSERT(arrayCount > 0);
        SkASSERT(arrayCount <= uni.fArrayCount ||
                 (1 == arrayCount && GrShaderVar::kNonArray == uni.fArrayCount));

        void* buffer = this->getBufferPtrAndMarkDirty(uni);
        memcpy(buffer, v, skia_rs_ganesh_vk_gpu_data_mgr_std430_copy_bytes(2, arrayCount));
    } else {
        return this->INHERITED::set2iv(u, arrayCount, v);
    }
}

void GrVkPipelineStateDataManager::set2fv(UniformHandle u,
                                          int arrayCount,
                                          const float v[]) const {
    if (fUsePushConstants) {
        const Uniform& uni = fUniforms[u.toIndex()];
        SkASSERT(uni.type() == SkSLType::kFloat2 || uni.type() == SkSLType::kHalf2);
        SkASSERT(arrayCount > 0);
        SkASSERT(arrayCount <= uni.fArrayCount ||
                 (1 == arrayCount && GrShaderVar::kNonArray == uni.fArrayCount));

        void* buffer = this->getBufferPtrAndMarkDirty(uni);
        memcpy(buffer, v, skia_rs_ganesh_vk_gpu_data_mgr_std430_copy_bytes(2, arrayCount));
    } else {
        return this->INHERITED::set2fv(u, arrayCount, v);
    }
}

void GrVkPipelineStateDataManager::setMatrix2fv(UniformHandle u,
                                                int arrayCount,
                                                const float m[]) const {
    if (fUsePushConstants) {
        const Uniform& uni = fUniforms[u.toIndex()];
        SkASSERT(uni.type() == SkSLType::kFloat2x2 || uni.type() == SkSLType::kHalf2x2);
        SkASSERT(arrayCount > 0);
        SkASSERT(arrayCount <= uni.fArrayCount ||
                 (1 == arrayCount && GrShaderVar::kNonArray == uni.fArrayCount));

        void* buffer = fUniformData.get();
        fUniformsDirty = true;

        static_assert(sizeof(float) == 4);
        buffer = static_cast<char*>(buffer) + uni.fOffset;
        memcpy(buffer, m, skia_rs_ganesh_vk_gpu_data_mgr_std430_copy_bytes(4, arrayCount));
    } else {
        this->INHERITED::setMatrix2fv(u, arrayCount, m);
    }
}

void GrVkPipelineStateDataManager::releaseData() { fUniformBuffer.reset(); }

// ============================================================================
// 6. GrVkUniformHandler (`src/gpu/ganesh/vk/GrVkUniformHandler.cpp`)
// ============================================================================

static constexpr int kDstInputAttachmentIndex = 0;

GrGLSLUniformHandler::UniformHandle GrVkUniformHandler::internalAddUniformArray(
        const GrProcessor* owner,
        uint32_t visibility,
        SkSLType type,
        const char* name,
        bool mangleName,
        int arrayCount,
        const char** outName) {
    SkASSERT(name && strlen(name));
    SkASSERT(SkSLTypeCanBeUniformValue(type));

    char prefix = static_cast<char>(skia_rs_ganesh_vk_gpu_uniform_name_prefix(
            reinterpret_cast<const uint8_t*>(name), strlen(name)));
    SkString resolvedName = fProgramBuilder->nameVariable(prefix, name, mangleName);

    VkUniformInfo tempInfo;
    tempInfo.fVariable =
            GrShaderVar{std::move(resolvedName), type, GrShaderVar::TypeModifier::None, arrayCount};
    tempInfo.fVisibility = visibility;
    tempInfo.fOwner = owner;
    tempInfo.fRawName = SkString(name);

    for (int layout = 0; layout < kLayoutCount; ++layout) {
        FfiAlignedOffsetResult res = skia_rs_ganesh_vk_gpu_uniform_aligned_offset(
                fCurrentOffsets[layout],
                static_cast<uint8_t>(type),
                arrayCount,
                static_cast<uint32_t>(layout));
        SkASSERT(res.valid);
        tempInfo.fOffsets[layout] = res.uniform_offset;
        fCurrentOffsets[layout] = res.next_offset;
    }

    fUniforms.push_back(tempInfo);

    if (outName) {
        *outName = fUniforms.back().fVariable.c_str();
    }

    return GrGLSLUniformHandler::UniformHandle(fUniforms.count() - 1);
}

GrGLSLUniformHandler::SamplerHandle GrVkUniformHandler::addSampler(
        const GrBackendFormat& backendFormat,
        GrSamplerState state,
        const skgpu::Swizzle& swizzle,
        const char* name,
        const GrShaderCaps* shaderCaps) {
    SkASSERT(name && strlen(name));

    const char prefix = 'u';
    SkString mangleName = fProgramBuilder->nameVariable(prefix, name, /*mangle=*/true);

    SkString layoutQualifier;
    layoutQualifier.appendf("vulkan, set=%d, binding=%d", kSamplerDescSet, fSamplers.count());

    VkUniformInfo tempInfo;
    tempInfo.fVariable =
            GrShaderVar{std::move(mangleName),
                        SkSLCombinedSamplerTypeForTextureType(backendFormat.textureType()),
                        GrShaderVar::TypeModifier::None,
                        GrShaderVar::kNonArray,
                        std::move(layoutQualifier),
                        SkString()};

    tempInfo.fVisibility = kFragment_GrShaderFlag;
    tempInfo.fOwner = nullptr;
    tempInfo.fRawName = SkString(name);
    tempInfo.fOffsets[0] = 0;
    tempInfo.fOffsets[1] = 0;

    fSamplers.push_back(tempInfo);

    auto ycbcrInfo = GrBackendFormats::GetVkYcbcrConversionInfo(backendFormat);
    if (ycbcrInfo && ycbcrInfo->isValid()) {
        GrVkGpu* gpu = static_cast<GrVkPipelineStateBuilder*>(fProgramBuilder)->gpu();
        GrVkSampler* sampler =
                gpu->resourceProvider().findOrCreateCompatibleSampler(state, *ycbcrInfo);
        fSamplers.back().fImmutableSampler.reset(sampler);
        if (!sampler) {
            return {};
        }
    }

    fSamplerSwizzles.push_back(swizzle);
    SkASSERT(fSamplerSwizzles.size() == fSamplers.count());
    return GrGLSLUniformHandler::SamplerHandle(fSamplers.count() - 1);
}

GrGLSLUniformHandler::SamplerHandle GrVkUniformHandler::addInputSampler(
        const skgpu::Swizzle& swizzle, const char* name) {
    SkASSERT(name && strlen(name));
    SkASSERT(fInputUniform.fVariable.getType() == SkSLType::kVoid);

    const char prefix = 'u';
    SkString mangleName = fProgramBuilder->nameVariable(prefix, name, /*mangle=*/true);

    auto layoutQualifier = SkStringPrintf("vulkan, input_attachment_index=%d, set=%d, binding=%d",
                                          kDstInputAttachmentIndex,
                                          kInputDescSet,
                                          kInputBinding);

    fInputUniform = {GrShaderVar{std::move(mangleName),
                                 SkSLType::kInput,
                                 GrShaderVar::TypeModifier::None,
                                 GrShaderVar::kNonArray,
                                 std::move(layoutQualifier),
                                 SkString()},
                     kFragment_GrShaderFlag,
                     nullptr,
                     SkString(name)};
    fInputSwizzle = swizzle;
    return GrGLSLUniformHandler::SamplerHandle(0);
}

void GrVkUniformHandler::appendUniformDecls(GrShaderFlags visibility, SkString* out) const {
    for (const VkUniformInfo& sampler : fSamplers.items()) {
        SkASSERT(sampler.fVariable.getType() == SkSLType::kTexture2DSampler ||
                 sampler.fVariable.getType() == SkSLType::kTextureExternalSampler);
        if (visibility == sampler.fVisibility) {
            sampler.fVariable.appendDecl(fProgramBuilder->shaderCaps(), out);
            out->append(";\n");
        }
    }
    if (fInputUniform.fVariable.getType() == SkSLType::kInput) {
        if (visibility == fInputUniform.fVisibility) {
            SkASSERT(visibility == kFragment_GrShaderFlag);
            fInputUniform.fVariable.appendDecl(fProgramBuilder->shaderCaps(), out);
            out->append(";\n");
        }
    }

#ifdef SK_DEBUG
    bool firstOffsetCheck = false;
    for (const VkUniformInfo& localUniform : fUniforms.items()) {
        if (!firstOffsetCheck) {
            SkASSERT(0 == localUniform.fOffsets[kStd140Layout] &&
                     0 == localUniform.fOffsets[kStd430Layout]);
            firstOffsetCheck = true;
        }
    }
#endif

    this->determineIfUsePushConstants();
    SkString uniformsString;
    for (const VkUniformInfo& localUniform : fUniforms.items()) {
        if (visibility & localUniform.fVisibility) {
            if (SkSLTypeCanBeUniformValue(localUniform.fVariable.getType())) {
                Layout layout = fUsePushConstants ? kStd430Layout : kStd140Layout;
                uniformsString.appendf("layout(offset=%u) ", localUniform.fOffsets[layout]);
                localUniform.fVariable.appendDecl(fProgramBuilder->shaderCaps(), &uniformsString);
                uniformsString.append(";\n");
            }
        }
    }

    if (!uniformsString.isEmpty()) {
        if (fUsePushConstants) {
            out->append("layout (vulkan, push_constant) ");
        } else {
            out->appendf(
                    "layout (vulkan, set=%d, binding=%d) ", kUniformBufferDescSet, kUniformBinding);
        }
        out->append("uniform uniformBuffer\n{\n");
        out->appendf("%s\n};\n", uniformsString.c_str());
    }
}

uint32_t GrVkUniformHandler::getRTFlipOffset() const {
    return skia_rs_ganesh_vk_gpu_uniform_rt_flip_offset(
            fCurrentOffsets[kStd140Layout], fCurrentOffsets[kStd430Layout], fUsePushConstants);
}

void GrVkUniformHandler::determineIfUsePushConstants() const {
    fUsePushConstants = skia_rs_ganesh_vk_gpu_uniform_should_use_push_constants(
            fCurrentOffsets[kStd430Layout], fProgramBuilder->caps()->maxPushConstantsSize());
}

// ============================================================================
// 7. GrVkVaryingHandler (`src/gpu/ganesh/vk/GrVkVaryingHandler.cpp`)
// ============================================================================

static void finalize_helper(GrVkVaryingHandler::VarArray& vars) {
    int count = vars.count();
    if (count == 0) {
        return;
    }
    STArray<16, uint8_t, true> types;
    STArray<16, int32_t, true> arrayCounts;
    STArray<16, uint32_t, true> locations;
    types.reserve_exact(count);
    arrayCounts.reserve_exact(count);
    locations.push_back_n(count);

    for (const GrShaderVar& var : vars.items()) {
        types.push_back(static_cast<uint8_t>(var.getType()));
        arrayCounts.push_back(var.isArray() ? var.getArrayCount() : 0);
    }

    uint32_t totalLocations = 0;
    SkAssertResult(skia_rs_ganesh_vk_gpu_varying_assign_locations(
            types.begin(),
            arrayCounts.begin(),
            static_cast<size_t>(count),
            locations.begin(),
            &totalLocations));

    int idx = 0;
    for (GrShaderVar& var : vars.items()) {
        SkString location;
        location.appendf("location = %u", locations[idx++]);
        var.addLayoutQualifier(location.c_str());
    }
    SkASSERT(totalLocations <= 64);
}

void GrVkVaryingHandler::onFinalize() {
    finalize_helper(fVertexInputs);
    finalize_helper(fVertexOutputs);
    finalize_helper(fFragInputs);
    finalize_helper(fFragOutputs);
}

// ============================================================================
// 8. GrVkMSAALoadManager (`src/gpu/ganesh/vk/GrVkMSAALoadManager.cpp`)
// ============================================================================

GrVkMSAALoadManager::GrVkMSAALoadManager()
        : fVertShaderModule(VK_NULL_HANDLE)
        , fFragShaderModule(VK_NULL_HANDLE)
        , fPipelineLayout(VK_NULL_HANDLE) {}

GrVkMSAALoadManager::~GrVkMSAALoadManager() {}

bool GrVkMSAALoadManager::createMSAALoadProgram(GrVkGpu* gpu) {
    TRACE_EVENT0("skia", TRACE_FUNC);

    const uint8_t* vertPtr = nullptr;
    size_t vertLen = 0;
    skia_rs_ganesh_vk_gpu_msaa_load_vert_sksl(&vertPtr, &vertLen);
    std::string vertShaderText(reinterpret_cast<const char*>(vertPtr), vertLen);

    const uint8_t* fragPtr = nullptr;
    size_t fragLen = 0;
    skia_rs_ganesh_vk_gpu_msaa_load_frag_sksl(&fragPtr, &fragLen);
    std::string fragShaderText(reinterpret_cast<const char*>(fragPtr), fragLen);

    SkSL::ProgramSettings settings;
    SkSL::NativeShader spirv;
    SkSL::Program::Interface interface;
    if (!GrCompileVkShaderModule(gpu,
                                 vertShaderText,
                                 VK_SHADER_STAGE_VERTEX_BIT,
                                 &fVertShaderModule,
                                 &fShaderStageInfo[0],
                                 settings,
                                 &spirv,
                                 &interface)) {
        this->destroyResources(gpu);
        return false;
    }
    SkASSERT(interface == SkSL::Program::Interface());

    if (!GrCompileVkShaderModule(gpu,
                                 fragShaderText,
                                 VK_SHADER_STAGE_FRAGMENT_BIT,
                                 &fFragShaderModule,
                                 &fShaderStageInfo[1],
                                 settings,
                                 &spirv,
                                 &interface)) {
        this->destroyResources(gpu);
        return false;
    }
    SkASSERT(interface == SkSL::Program::Interface());

    VkDescriptorSetLayout dsLayout[GrVkUniformHandler::kDescSetCount];
    GrVkResourceProvider& resourceProvider = gpu->resourceProvider();
    dsLayout[GrVkUniformHandler::kUniformBufferDescSet] = resourceProvider.getUniformDSLayout();

    GrVkDescriptorSetManager::Handle samplerHandle;
    resourceProvider.getZeroSamplerDescriptorSetHandle(&samplerHandle);
    dsLayout[GrVkUniformHandler::kSamplerDescSet] =
            resourceProvider.getSamplerDSLayout(samplerHandle);
    dsLayout[GrVkUniformHandler::kInputDescSet] = resourceProvider.getInputDSLayout();

    VkPipelineLayoutCreateInfo layoutCreateInfo;
    memset(&layoutCreateInfo, 0, sizeof(VkPipelineLayoutCreateInfo));
    layoutCreateInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutCreateInfo.pNext = nullptr;
    layoutCreateInfo.flags = 0;
    layoutCreateInfo.setLayoutCount = GrVkUniformHandler::kDescSetCount;
    layoutCreateInfo.pSetLayouts = dsLayout;
    layoutCreateInfo.pushConstantRangeCount = 0;
    layoutCreateInfo.pPushConstantRanges = nullptr;

    VkResult err;
    GR_VK_CALL_RESULT(
            gpu, err, CreatePipelineLayout(gpu->device(), &layoutCreateInfo, nullptr, &fPipelineLayout));
    if (err) {
        this->destroyResources(gpu);
        return false;
    }

    return true;
}

bool GrVkMSAALoadManager::loadMSAAFromResolve(GrVkGpu* gpu,
                                              GrVkCommandBuffer* commandBuffer,
                                              const GrVkRenderPass& renderPass,
                                              GrAttachment* dst,
                                              GrVkImage* src,
                                              const SkIRect& rect) {
    if (!dst) {
        return false;
    }
    if (!src || !src->supportsInputAttachmentUsage()) {
        return false;
    }

    if (VK_NULL_HANDLE == fVertShaderModule) {
        SkASSERT(fFragShaderModule == VK_NULL_HANDLE && fPipelineLayout == VK_NULL_HANDLE);
        if (!this->createMSAALoadProgram(gpu)) {
            SkDebugf("Failed to create copy program.\n");
            return false;
        }
    }
    SkASSERT(fPipelineLayout != VK_NULL_HANDLE);

    GrVkResourceProvider& resourceProv = gpu->resourceProvider();

    sk_sp<const GrVkPipeline> pipeline = resourceProv.findOrCreateMSAALoadPipeline(
            renderPass, dst->numSamples(), fShaderStageInfo, fPipelineLayout);
    if (!pipeline) {
        return false;
    }
    commandBuffer->bindPipeline(gpu, std::move(pipeline));

    FfiMsaaLoadDrawParams drawParams = skia_rs_ganesh_vk_gpu_msaa_load_draw_params(
            dst->width(), dst->height(), to_ffi_irect(rect));

    VkViewport viewport = from_ffi_vk_viewport(drawParams.viewport);
    commandBuffer->setViewport(gpu, 0, 1, &viewport);

    VkRect2D scissor = from_ffi_vk_rect2d(drawParams.scissor);
    commandBuffer->setScissor(gpu, 0, 1, &scissor);

    GrResourceProvider* resourceProvider = gpu->getContext()->priv().resourceProvider();
    sk_sp<GrGpuBuffer> uniformBuffer = resourceProvider->createBuffer(drawParams.pos_xform,
                                                                      sizeof(drawParams.pos_xform),
                                                                      GrGpuBufferType::kUniform,
                                                                      kDynamic_GrAccessPattern);
    if (!uniformBuffer) {
        return false;
    }
    GrVkBuffer* vkUniformBuffer = static_cast<GrVkBuffer*>(uniformBuffer.get());
    static_assert(GrVkUniformHandler::kUniformBufferDescSet < GrVkUniformHandler::kInputDescSet);
    commandBuffer->bindDescriptorSets(gpu,
                                      fPipelineLayout,
                                      GrVkUniformHandler::kUniformBufferDescSet,
                                      /*setCount=*/1,
                                      vkUniformBuffer->uniformDescriptorSet(),
                                      /*dynamicOffsetCount=*/0,
                                      /*dynamicOffsets=*/nullptr);
    commandBuffer->addGrBuffer(std::move(uniformBuffer));

    gr_rp<const GrVkDescriptorSet> inputDS = src->inputDescSetForMSAALoad(gpu);
    if (!inputDS) {
        return false;
    }
    commandBuffer->bindDescriptorSets(gpu,
                                      fPipelineLayout,
                                      GrVkUniformHandler::kInputDescSet,
                                      /*setCount=*/1,
                                      inputDS->descriptorSet(),
                                      /*dynamicOffsetCount=*/0,
                                      /*dynamicOffsets=*/nullptr);
    commandBuffer->addRecycledResource(std::move(inputDS));

    commandBuffer->draw(gpu, drawParams.vertex_count, drawParams.instance_count, 0, 0);

    return true;
}

void GrVkMSAALoadManager::destroyResources(GrVkGpu* gpu) {
    if (fVertShaderModule != VK_NULL_HANDLE) {
        GR_VK_CALL(gpu->vkInterface(),
                   DestroyShaderModule(gpu->device(), fVertShaderModule, nullptr));
        fVertShaderModule = VK_NULL_HANDLE;
    }

    if (fFragShaderModule != VK_NULL_HANDLE) {
        GR_VK_CALL(gpu->vkInterface(),
                   DestroyShaderModule(gpu->device(), fFragShaderModule, nullptr));
        fFragShaderModule = VK_NULL_HANDLE;
    }

    if (fPipelineLayout != VK_NULL_HANDLE) {
        GR_VK_CALL(gpu->vkInterface(),
                   DestroyPipelineLayout(gpu->device(), fPipelineLayout, nullptr));
        fPipelineLayout = VK_NULL_HANDLE;
    }
}
