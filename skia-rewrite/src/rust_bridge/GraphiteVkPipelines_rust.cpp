/*
 * Copyright 2023 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */
// Rust-backed bridge for:
// - src/gpu/graphite/vk/VulkanComputePipeline.cpp
// - src/gpu/graphite/vk/VulkanGraphicsPipeline.cpp

#include "include/gpu/ShaderErrorHandler.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "src/core/SkSLTypeShared.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/SkSLToBackend.h"
#include "src/gpu/graphite/ComputePipelineDesc.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/ResourceTypes.h"
#include "src/gpu/graphite/RuntimeEffectDictionary.h"
#include "src/gpu/graphite/ShaderInfo.h"
#include "src/gpu/graphite/compute/ComputeStep.h"
#include "src/gpu/graphite/layout/Attribute.h"
#include "src/gpu/graphite/vk/VulkanCaps.h"
#include "src/gpu/graphite/vk/VulkanComputePipeline.h"
#include "src/gpu/graphite/vk/VulkanGraphicsPipeline.h"
#include "src/gpu/graphite/vk/VulkanGraphiteUtils.h"
#include "src/gpu/graphite/vk/VulkanRenderPass.h"
#include "src/gpu/graphite/vk/VulkanResourceProvider.h"
#include "src/gpu/graphite/vk/VulkanSharedContext.h"
#include "src/gpu/graphite/vk/VulkanSpirvTransforms.h"
#include "src/gpu/vk/VulkanUtilsPriv.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/utils/SkShaderUtils.h"

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <string>

namespace {

struct FfiComputeBindingPlan {
    uint8_t desc_type;
    uint8_t stage_flags;
    int32_t binding_index;
    uint32_t count;
    uint32_t buffer_access_flags;
};

struct FfiDescriptorDataInput {
    uint8_t desc_type;
    uint8_t stage_flags;
    int32_t binding_index;
    uint32_t count;
};

struct FfiVertexBindingDesc {
    uint32_t binding;
    uint32_t stride;
    uint32_t input_rate;
    uint32_t divisor;
};

struct FfiVertexAttributeDesc {
    uint32_t location;
    uint32_t binding;
    uint32_t vk_format;
    uint32_t offset;
};

struct FfiStencilFace {
    uint8_t stencil_fail_op;
    uint8_t depth_fail_op;
    uint8_t depth_stencil_pass_op;
    uint8_t compare_op;
};

struct FfiDepthStencilInput {
    bool depth_enabled;
    bool depth_write_enabled;
    uint8_t depth_compare_op;
    bool stencil_enabled;
    uint32_t read_mask;
    uint32_t write_mask;
    uint32_t reference_value;
    FfiStencilFace front_face;
    FfiStencilFace back_face;
};

struct FfiVkStencilOpState {
    uint32_t fail_op;
    uint32_t pass_op;
    uint32_t depth_fail_op;
    uint32_t compare_op;
    uint32_t compare_mask;
    uint32_t write_mask;
    uint32_t reference;
};

struct FfiDepthStencilStateDesc {
    bool depth_test_enable;
    bool depth_write_enable;
    uint32_t depth_compare_op;
    bool depth_bounds_test_enable;
    bool stencil_test_enable;
    FfiVkStencilOpState front;
    FfiVkStencilOpState back;
    float min_depth_bounds;
    float max_depth_bounds;
};

struct FfiColorBlendStateDesc {
    bool blend_enable;
    uint32_t src_color_blend_factor;
    uint32_t dst_color_blend_factor;
    uint32_t color_blend_op;
    uint32_t src_alpha_blend_factor;
    uint32_t dst_alpha_blend_factor;
    uint32_t alpha_blend_op;
    uint32_t color_write_mask;
    uint32_t color_blend_create_flags;
};

struct FfiRasterizationStateDesc {
    uint32_t polygon_mode;
    uint32_t cull_mode;
    uint32_t front_face;
    float line_width;
};

struct FfiPipelineDynamicSnapshot {
    uint8_t primitive_type;
    bool has_paint_param_attributes;
    uint32_t render_step_id;
    FfiDepthStencilInput depth_stencil;
};

struct FfiDynamicStateDiff {
    bool set_primitive_topology;
    uint32_t vk_primitive_topology;
    bool set_depth_test_enable;
    bool depth_test_enable;
    bool set_depth_compare_op;
    uint32_t vk_depth_compare_op;
    bool set_depth_write_enable;
    bool depth_write_enable;
    bool set_stencil_test_enable;
    bool stencil_test_enable;
    bool set_stencil_compare_mask;
    uint32_t stencil_read_mask;
    bool set_stencil_write_mask;
    uint32_t stencil_write_mask;
    bool set_stencil_reference;
    uint32_t stencil_reference;
    bool set_front_stencil_op;
    uint32_t front_fail_op;
    uint32_t front_pass_op;
    uint32_t front_depth_fail_op;
    uint32_t front_compare_op;
    bool set_back_stencil_op;
    uint32_t back_fail_op;
    uint32_t back_pass_op;
    uint32_t back_depth_fail_op;
    uint32_t back_compare_op;
    bool set_vertex_input;
};

extern "C" {
bool skia_rs_graphite_vk_exec_plan_compute_bindings(const uint8_t* resource_types,
                                                    size_t count,
                                                    FfiComputeBindingPlan* out_plans,
                                                    size_t out_cap);
uint32_t skia_rs_graphite_vk_exec_compute_stage_flags(bool use_subgroups);

bool skia_rs_graphite_vk_exec_compute_vertex_input_state(uint32_t append_input_rate,
                                                         const uint8_t* static_attrs,
                                                         size_t static_count,
                                                         const uint8_t* append_attrs,
                                                         size_t append_count,
                                                         FfiVertexBindingDesc* out_bindings,
                                                         size_t out_binding_cap,
                                                         size_t* out_binding_len,
                                                         FfiVertexAttributeDesc* out_attribs,
                                                         size_t out_attrib_cap,
                                                         size_t* out_attrib_len);
uint32_t skia_rs_graphite_vk_exec_input_assembly_topology(bool use_basic_dynamic_state,
                                                          uint8_t primitive_type);
bool skia_rs_graphite_vk_exec_build_depth_stencil_state(bool use_basic_dynamic_state,
                                                        const FfiDepthStencilInput* input,
                                                        FfiDepthStencilStateDesc* out);
bool skia_rs_graphite_vk_exec_build_color_blend_state(
        uint8_t equation,
        uint8_t src_coeff,
        uint8_t dst_coeff,
        bool writes_color,
        bool supports_rasterization_order_color_access,
        FfiColorBlendStateDesc* out);
bool skia_rs_graphite_vk_exec_build_raster_state(bool is_wireframe,
                                                 FfiRasterizationStateDesc* out);
uint32_t skia_rs_graphite_vk_exec_build_dynamic_states(bool use_basic_dynamic_state,
                                                       bool use_vertex_input_dynamic_state,
                                                       uint32_t* out_states,
                                                       size_t out_cap);
size_t skia_rs_graphite_vk_exec_build_uniform_descriptor_plan(bool storage_buffer_support,
                                                              bool has_combined_uniforms,
                                                              uint8_t storage_stage_flags,
                                                              FfiDescriptorDataInput* out_descs,
                                                              size_t out_cap);
uint32_t skia_rs_graphite_vk_exec_pipeline_protected_access_flags(
        bool supports_pipeline_protected_access,
        bool protected_support);
int32_t skia_rs_graphite_vk_exec_main_subpass_index(bool will_load_msaa_from_resolve);
const uint8_t* skia_rs_graphite_vk_exec_load_msaa_vertex_sksl(size_t* out_len);
const uint8_t* skia_rs_graphite_vk_exec_load_msaa_fragment_sksl(size_t* out_len);
bool skia_rs_graphite_vk_exec_compute_dynamic_state_diff(bool use_basic_dynamic_state,
                                                         bool use_vertex_input_dynamic_state,
                                                         const FfiPipelineDynamicSnapshot* current,
                                                         const FfiPipelineDynamicSnapshot* previous,
                                                         FfiDynamicStateDiff* out);
}

static FfiStencilFace to_ffi_stencil_face(const skgpu::graphite::StencilSettings::Face& f) {
    return {static_cast<uint8_t>(f.fStencilFailOp),
            static_cast<uint8_t>(f.fDepthFailOp),
            static_cast<uint8_t>(f.fDepthStencilPassOp),
            static_cast<uint8_t>(f.fCompareOp)};
}

static FfiDepthStencilInput to_ffi_depth_stencil(
        const skgpu::graphite::DepthStencilSettings& ds) {
    const auto& [depth, stencil] = ds;
    return {depth.enabled(),
            depth.fWriteEnabled,
            static_cast<uint8_t>(depth.fCompareOp),
            stencil.enabled(),
            stencil.fReadMask,
            stencil.fWriteMask,
            stencil.fReferenceValue,
            to_ffi_stencil_face(stencil.fFrontFace),
            to_ffi_stencil_face(stencil.fBackFace)};
}

static VkStencilOpState from_ffi_stencil_op_state(const FfiVkStencilOpState& s) {
    VkStencilOpState out = {};
    out.failOp = static_cast<VkStencilOp>(s.fail_op);
    out.passOp = static_cast<VkStencilOp>(s.pass_op);
    out.depthFailOp = static_cast<VkStencilOp>(s.depth_fail_op);
    out.compareOp = static_cast<VkCompareOp>(s.compare_op);
    out.compareMask = s.compare_mask;
    out.writeMask = s.write_mask;
    out.reference = s.reference;
    return out;
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// VulkanComputePipeline
// ============================================================================

sk_sp<VulkanComputePipeline> VulkanComputePipeline::Make(VulkanSharedContext* sharedContext,
                                                         const ComputePipelineDesc& desc) {
    const ComputeStep* step = desc.computeStep();
    SkASSERT(!step->resources().empty());

    std::string sksl = BuildComputeSkSL(sharedContext->caps(), step, BackendApi::kVulkan);
    SkSL::ProgramSettings settings;
    SkSL::NativeShader spirv;
    SkSL::ProgramInterface outInterface;
    if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(),
                            sksl,
                            SkSL::ProgramKind::kCompute,
                            settings,
                            &spirv,
                            &outInterface,
                            sharedContext->caps()->shaderErrorHandler())) {
        return nullptr;
    }

    VkShaderModule shaderModule =
            CreateVulkanShaderModule(sharedContext, spirv, VK_SHADER_STAGE_COMPUTE_BIT);
    if (shaderModule == VK_NULL_HANDLE) {
        return nullptr;
    }

    const size_t resCount = step->resources().size();
    skia_private::TArray<uint8_t> rawTypes;
    rawTypes.reserve_exact(resCount);
    for (const ComputeStep::ResourceDesc& r : step->resources()) {
        rawTypes.push_back(static_cast<uint8_t>(r.fType));
    }

    skia_private::TArray<FfiComputeBindingPlan> plans;
    plans.resize(resCount);
    if (!skia_rs_graphite_vk_exec_plan_compute_bindings(
                rawTypes.data(), resCount, plans.data(), resCount)) {
        VULKAN_CALL(sharedContext->interface(),
                    DestroyShaderModule(sharedContext->device(), shaderModule, nullptr));
        SK_ABORT("Unsupported compute resource type");
    }

    skia_private::TArray<DescriptorData> descriptorData;
    descriptorData.reserve_exact(resCount);
    skia_private::TArray<VkAccessFlags> bufferAccessFlags;
    bufferAccessFlags.reserve_exact(resCount);
    for (const FfiComputeBindingPlan& p : plans) {
        descriptorData.push_back({static_cast<DescriptorType>(p.desc_type),
                                  p.count,
                                  p.binding_index,
                                  SkEnumBitMask<PipelineStageFlags>(
                                          static_cast<PipelineStageFlags>(p.stage_flags))});
        bufferAccessFlags.push_back(p.buffer_access_flags);
    }

    VkDescriptorSetLayout descriptorSetLayout = VK_NULL_HANDLE;
    DescriptorDataToVkDescSetLayout(sharedContext, descriptorData, &descriptorSetLayout);
    if (descriptorSetLayout == VK_NULL_HANDLE) {
        VULKAN_CALL(sharedContext->interface(),
                    DestroyShaderModule(sharedContext->device(), shaderModule, nullptr));
        return nullptr;
    }

    VkPipelineLayoutCreateInfo pipelineLayoutInfo = {};
    pipelineLayoutInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    pipelineLayoutInfo.setLayoutCount = 1;
    pipelineLayoutInfo.pSetLayouts = &descriptorSetLayout;

    VkPipelineLayout pipelineLayout = VK_NULL_HANDLE;
    VkResult result;
    VULKAN_CALL_RESULT(
            sharedContext,
            result,
            CreatePipelineLayout(
                    sharedContext->device(), &pipelineLayoutInfo, nullptr, &pipelineLayout));

    VULKAN_CALL(
            sharedContext->interface(),
            DestroyDescriptorSetLayout(sharedContext->device(), descriptorSetLayout, nullptr));

    if (result != VK_SUCCESS) {
        VULKAN_CALL(sharedContext->interface(),
                    DestroyShaderModule(sharedContext->device(), shaderModule, nullptr));
        return nullptr;
    }

    VkComputePipelineCreateInfo pipelineInfo = {};
    pipelineInfo.sType = VK_STRUCTURE_TYPE_COMPUTE_PIPELINE_CREATE_INFO;
    pipelineInfo.stage.sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    pipelineInfo.stage.stage = VK_SHADER_STAGE_COMPUTE_BIT;
    pipelineInfo.stage.module = shaderModule;
    pipelineInfo.stage.pName = "main";
    pipelineInfo.layout = pipelineLayout;
    if (outInterface.fUseSubgroups) {
        SkASSERT(sharedContext->caps()->shaderCaps()->fSubgroupSupport);
    }
    pipelineInfo.stage.flags |= skia_rs_graphite_vk_exec_compute_stage_flags(
            outInterface.fUseSubgroups);

    VkPipeline pipeline = VK_NULL_HANDLE;
    VULKAN_CALL_RESULT(sharedContext,
                       result,
                       CreateComputePipelines(sharedContext->device(),
                                              sharedContext->getPipelineCache(),
                                              1,
                                              &pipelineInfo,
                                              nullptr,
                                              &pipeline));

    VULKAN_CALL(sharedContext->interface(),
                DestroyShaderModule(sharedContext->device(), shaderModule, nullptr));

    if (result != VK_SUCCESS) {
        VULKAN_CALL(sharedContext->interface(),
                    DestroyPipelineLayout(sharedContext->device(), pipelineLayout, nullptr));
        return nullptr;
    }

    sharedContext->pipelineCompileWasRequired();

    return sk_sp<VulkanComputePipeline>(new VulkanComputePipeline(sharedContext,
                                                                  pipeline,
                                                                  pipelineLayout,
                                                                  std::move(descriptorData),
                                                                  std::move(bufferAccessFlags)));
}

VulkanComputePipeline::VulkanComputePipeline(
        const SharedContext* sharedContext,
        VkPipeline pipeline,
        VkPipelineLayout pipelineLayout,
        skia_private::TArray<DescriptorData> descriptorData,
        skia_private::TArray<VkAccessFlags> bufferAccessFlags)
        : ComputePipeline(sharedContext)
        , fPipeline(pipeline)
        , fPipelineLayout(pipelineLayout)
        , fDescriptorData(std::move(descriptorData))
        , fBufferAccessFlags(std::move(bufferAccessFlags)) {}

void VulkanComputePipeline::freeGpuData() {
    auto sharedCtxt = static_cast<const VulkanSharedContext*>(this->sharedContext());
    if (fPipeline != VK_NULL_HANDLE) {
        VULKAN_CALL(sharedCtxt->interface(),
                    DestroyPipeline(sharedCtxt->device(), fPipeline, nullptr));
        fPipeline = VK_NULL_HANDLE;
    }
    if (fPipelineLayout != VK_NULL_HANDLE) {
        VULKAN_CALL(sharedCtxt->interface(),
                    DestroyPipelineLayout(sharedCtxt->device(), fPipelineLayout, nullptr));
        fPipelineLayout = VK_NULL_HANDLE;
    }
}

VkDescriptorType VulkanComputePipeline::bindingType(size_t index) const {
    SkASSERT(index < SkToSizeT(fDescriptorData.size()));
    return DsTypeEnumToVkDs(fDescriptorData[index].fType);
}

VkAccessFlags VulkanComputePipeline::bufferAccessFlags(size_t index) const {
    SkASSERT(index < SkToSizeT(fBufferAccessFlags.size()));
    return fBufferAccessFlags[index];
}

// ============================================================================
// VulkanGraphicsPipeline helpers
// ============================================================================

namespace {

template <typename VertexInputBindingDescription, typename VertexInputAttributeDescription>
void populate_vertex_input_state(
        VkVertexInputRate appendVertexRate,
        const SkSpan<const Attribute>& staticAttrs,
        const SkSpan<const Attribute>& appendAttrs,
        skia_private::STArray<2, VertexInputBindingDescription>& bindingDescs,
        skia_private::STArray<16, VertexInputAttributeDescription>& attributeDescs,
        const VertexInputBindingDescription& defaultBindingDesc,
        const VertexInputAttributeDescription& defaultAttributeDesc,
        bool setDivisor) {
    skia_private::STArray<16, uint8_t> staticTypes;
    staticTypes.reserve_exact(staticAttrs.size());
    for (const Attribute& a : staticAttrs) {
        staticTypes.push_back(static_cast<uint8_t>(a.cpuType()));
    }
    skia_private::STArray<16, uint8_t> appendTypes;
    appendTypes.reserve_exact(appendAttrs.size());
    for (const Attribute& a : appendAttrs) {
        appendTypes.push_back(static_cast<uint8_t>(a.cpuType()));
    }

    FfiVertexBindingDesc ffiBindings[2] = {};
    size_t bindingLen = 0;
    const size_t totalAttrs = staticTypes.size() + appendTypes.size();
    skia_private::STArray<16, FfiVertexAttributeDesc> ffiAttribs;
    ffiAttribs.resize(totalAttrs);
    size_t attribLen = 0;

    SkAssertResult(skia_rs_graphite_vk_exec_compute_vertex_input_state(
            static_cast<uint32_t>(appendVertexRate),
            staticTypes.data(),
            staticTypes.size(),
            appendTypes.data(),
            appendTypes.size(),
            ffiBindings,
            2,
            &bindingLen,
            ffiAttribs.data(),
            ffiAttribs.size(),
            &attribLen));

    for (size_t i = 0; i < attribLen; ++i) {
        VertexInputAttributeDescription vkAttrib = defaultAttributeDesc;
        vkAttrib.location = ffiAttribs[i].location;
        vkAttrib.binding = ffiAttribs[i].binding;
        vkAttrib.format = static_cast<VkFormat>(ffiAttribs[i].vk_format);
        vkAttrib.offset = ffiAttribs[i].offset;
        attributeDescs.push_back(vkAttrib);
    }

    for (size_t i = 0; i < bindingLen; ++i) {
        VertexInputBindingDescription vkBinding = defaultBindingDesc;
        vkBinding.binding = ffiBindings[i].binding;
        vkBinding.stride = ffiBindings[i].stride;
        vkBinding.inputRate = static_cast<VkVertexInputRate>(ffiBindings[i].input_rate);
        if constexpr (requires { vkBinding.divisor; }) {
            if (setDivisor) {
                vkBinding.divisor = ffiBindings[i].divisor;
            }
        }
        bindingDescs.push_back(vkBinding);
    }
}

void setup_vertex_input_state(
        VkVertexInputRate appendVertexRate,
        const SkSpan<const Attribute>& staticAttrs,
        const SkSpan<const Attribute>& appendAttrs,
        VkPipelineVertexInputStateCreateInfo* vertexInputInfo,
        skia_private::STArray<2, VkVertexInputBindingDescription>& bindingDescs,
        skia_private::STArray<16, VkVertexInputAttributeDescription>& attributeDescs) {
    populate_vertex_input_state(appendVertexRate,
                                staticAttrs,
                                appendAttrs,
                                bindingDescs,
                                attributeDescs,
                                VkVertexInputBindingDescription{},
                                VkVertexInputAttributeDescription{},
                                /*setDivisor=*/false);

    *vertexInputInfo = {};
    vertexInputInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_VERTEX_INPUT_STATE_CREATE_INFO;
    vertexInputInfo->vertexBindingDescriptionCount = bindingDescs.size();
    vertexInputInfo->pVertexBindingDescriptions = bindingDescs.begin();
    vertexInputInfo->vertexAttributeDescriptionCount = attributeDescs.size();
    vertexInputInfo->pVertexAttributeDescriptions = attributeDescs.begin();
}

void setup_input_assembly_state(const Caps& caps,
                                PrimitiveType primitiveType,
                                VkPipelineInputAssemblyStateCreateInfo* inputAssemblyInfo) {
    *inputAssemblyInfo = {};
    inputAssemblyInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_INPUT_ASSEMBLY_STATE_CREATE_INFO;
    inputAssemblyInfo->primitiveRestartEnable = VK_FALSE;
    inputAssemblyInfo->topology = static_cast<VkPrimitiveTopology>(
            skia_rs_graphite_vk_exec_input_assembly_topology(
                    caps.useBasicDynamicState(), static_cast<uint8_t>(primitiveType)));
}

void setup_depth_stencil_state(const Caps& caps,
                               const DepthStencilSettings& depthStencilSettings,
                               VkPipelineDepthStencilStateCreateInfo* stencilInfo) {
    *stencilInfo = {};
    stencilInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_DEPTH_STENCIL_STATE_CREATE_INFO;

    FfiDepthStencilInput input = to_ffi_depth_stencil(depthStencilSettings);
    FfiDepthStencilStateDesc desc = {};
    skia_rs_graphite_vk_exec_build_depth_stencil_state(
            caps.useBasicDynamicState(), &input, &desc);

    if (!caps.useBasicDynamicState()) {
        stencilInfo->depthTestEnable = desc.depth_test_enable;
        stencilInfo->depthWriteEnable = desc.depth_write_enable;
        stencilInfo->depthCompareOp = static_cast<VkCompareOp>(desc.depth_compare_op);
        stencilInfo->stencilTestEnable = desc.stencil_test_enable;
        if (stencilInfo->stencilTestEnable) {
            stencilInfo->front = from_ffi_stencil_op_state(desc.front);
            stencilInfo->back = from_ffi_stencil_op_state(desc.back);
        }
        stencilInfo->depthBoundsTestEnable = desc.depth_bounds_test_enable ? VK_TRUE : VK_FALSE;
        stencilInfo->minDepthBounds = desc.min_depth_bounds;
        stencilInfo->maxDepthBounds = desc.max_depth_bounds;
    }
}

void setup_viewport_scissor_state(VkPipelineViewportStateCreateInfo* viewportInfo) {
    *viewportInfo = {};
    viewportInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_VIEWPORT_STATE_CREATE_INFO;
    viewportInfo->viewportCount = 1;
    viewportInfo->scissorCount = 1;
}

void setup_multisample_state(SampleCount sampleCount,
                             VkPipelineMultisampleStateCreateInfo* multisampleInfo) {
    *multisampleInfo = {};
    multisampleInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_MULTISAMPLE_STATE_CREATE_INFO;
    multisampleInfo->rasterizationSamples = SampleCountToVkSampleCount(sampleCount);
    multisampleInfo->sampleShadingEnable = VK_FALSE;
    multisampleInfo->minSampleShading = 0.0f;
    multisampleInfo->pSampleMask = nullptr;
    multisampleInfo->alphaToCoverageEnable = VK_FALSE;
    multisampleInfo->alphaToOneEnable = VK_FALSE;
}

void setup_color_blend_state(const VulkanCaps& caps,
                             const skgpu::BlendInfo& blendInfo,
                             VkPipelineColorBlendStateCreateInfo* colorBlendInfo,
                             VkPipelineColorBlendAttachmentState* attachmentState) {
    FfiColorBlendStateDesc desc = {};
    skia_rs_graphite_vk_exec_build_color_blend_state(
            static_cast<uint8_t>(blendInfo.fEquation),
            static_cast<uint8_t>(blendInfo.fSrcBlend),
            static_cast<uint8_t>(blendInfo.fDstBlend),
            blendInfo.fWritesColor,
            caps.supportsRasterizationOrderColorAttachmentAccess(),
            &desc);

    *attachmentState = {};
    attachmentState->blendEnable = desc.blend_enable;
    if (desc.blend_enable) {
        attachmentState->srcColorBlendFactor =
                static_cast<VkBlendFactor>(desc.src_color_blend_factor);
        attachmentState->dstColorBlendFactor =
                static_cast<VkBlendFactor>(desc.dst_color_blend_factor);
        attachmentState->colorBlendOp = static_cast<VkBlendOp>(desc.color_blend_op);
        attachmentState->srcAlphaBlendFactor =
                static_cast<VkBlendFactor>(desc.src_alpha_blend_factor);
        attachmentState->dstAlphaBlendFactor =
                static_cast<VkBlendFactor>(desc.dst_alpha_blend_factor);
        attachmentState->alphaBlendOp = static_cast<VkBlendOp>(desc.alpha_blend_op);
    }
    attachmentState->colorWriteMask = desc.color_write_mask;

    *colorBlendInfo = {};
    colorBlendInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_COLOR_BLEND_STATE_CREATE_INFO;
    colorBlendInfo->logicOpEnable = VK_FALSE;
    colorBlendInfo->attachmentCount = 1;
    colorBlendInfo->pAttachments = attachmentState;
    colorBlendInfo->flags = desc.color_blend_create_flags;
}

void setup_raster_state(const Caps&,
                        bool isWireframe,
                        VkPipelineRasterizationStateCreateInfo* rasterInfo) {
    FfiRasterizationStateDesc desc = {};
    skia_rs_graphite_vk_exec_build_raster_state(isWireframe, &desc);

    *rasterInfo = {};
    rasterInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_RASTERIZATION_STATE_CREATE_INFO;
    rasterInfo->depthClampEnable = VK_FALSE;
    rasterInfo->rasterizerDiscardEnable = VK_FALSE;
    rasterInfo->polygonMode = static_cast<VkPolygonMode>(desc.polygon_mode);
    rasterInfo->cullMode = desc.cull_mode;
    rasterInfo->frontFace = static_cast<VkFrontFace>(desc.front_face);
    rasterInfo->depthBiasEnable = VK_FALSE;
    rasterInfo->depthBiasConstantFactor = 0.0f;
    rasterInfo->depthBiasClamp = 0.0f;
    rasterInfo->depthBiasSlopeFactor = 0.0f;
    rasterInfo->lineWidth = desc.line_width;
}

void setup_shader_stage_info(VkShaderStageFlagBits stage,
                             VkShaderModule shaderModule,
                             VkPipelineShaderStageCreateInfo* shaderStageInfo) {
    *shaderStageInfo = {};
    shaderStageInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_SHADER_STAGE_CREATE_INFO;
    shaderStageInfo->stage = stage;
    shaderStageInfo->module = shaderModule;
    shaderStageInfo->pName = "main";
}

VkDescriptorSetLayout descriptor_data_to_layout(
        const VulkanSharedContext* sharedContext, const SkSpan<DescriptorData>& descriptorData) {
    VkDescriptorSetLayout setLayout;
    DescriptorDataToVkDescSetLayout(sharedContext, descriptorData, &setLayout);
    if (setLayout == VK_NULL_HANDLE) {
        SKIA_LOG_E("Failed to create descriptor set layout; pipeline creation will fail.\n");
        return VK_NULL_HANDLE;
    }
    return setLayout;
}

void destroy_desc_set_layouts(const VulkanSharedContext* sharedContext,
                              skia_private::TArray<VkDescriptorSetLayout>& setLayouts) {
    for (int i = 0; i < setLayouts.size(); i++) {
        if (setLayouts[i] != VK_NULL_HANDLE) {
            VULKAN_CALL(sharedContext->interface(),
                        DestroyDescriptorSetLayout(sharedContext->device(),
                                                   setLayouts[i],
                                                   nullptr));
        }
    }
}

bool input_attachment_desc_set_layout(VkDescriptorSetLayout& outLayout,
                                      const VulkanSharedContext* sharedContext,
                                      bool mockOnly) {
    skia_private::STArray<1, DescriptorData> inputAttachmentDesc;
    if (!mockOnly) {
        inputAttachmentDesc.push_back(VulkanGraphicsPipeline::GetInputAttachmentDescriptor());
    }
    outLayout = descriptor_data_to_layout(sharedContext, {inputAttachmentDesc});
    return outLayout != VK_NULL_HANDLE;
}

bool uniform_desc_set_layout(VkDescriptorSetLayout& outLayout,
                             const VulkanSharedContext* sharedContext,
                             bool hasCombinedUniforms,
                             SkEnumBitMask<PipelineStageFlags> storageStageFlags) {
    FfiDescriptorDataInput ffiPlan[VulkanGraphicsPipeline::kMaxNumUniformBuffers] = {};
    size_t count = skia_rs_graphite_vk_exec_build_uniform_descriptor_plan(
            sharedContext->caps()->storageBufferSupport(),
            hasCombinedUniforms,
            static_cast<uint8_t>(storageStageFlags.value()),
            ffiPlan,
            VulkanGraphicsPipeline::kMaxNumUniformBuffers);

    skia_private::STArray<VulkanGraphicsPipeline::kMaxNumUniformBuffers, DescriptorData>
            uniformDescriptors;
    for (size_t i = 0; i < count; ++i) {
        uniformDescriptors.push_back({
                static_cast<DescriptorType>(ffiPlan[i].desc_type),
                ffiPlan[i].count,
                ffiPlan[i].binding_index,
                SkEnumBitMask<PipelineStageFlags>(
                        static_cast<PipelineStageFlags>(ffiPlan[i].stage_flags))});
    }

    outLayout = descriptor_data_to_layout(sharedContext, {uniformDescriptors});
    return true;
}

bool texture_sampler_desc_set_layout(VkDescriptorSetLayout& outLayout,
                                     const VulkanSharedContext* sharedContext,
                                     const int numTextureSamplers,
                                     SkSpan<sk_sp<VulkanSampler>> immutableSamplers) {
    SkASSERT(numTextureSamplers >= 0);
    SkASSERT(immutableSamplers.empty() ||
             SkTo<int>(immutableSamplers.size()) == numTextureSamplers);

    skia_private::TArray<DescriptorData> textureSamplerDescs(numTextureSamplers);
    for (int i = 0; i < numTextureSamplers; i++) {
        Sampler* immutableSampler = nullptr;
        if (!immutableSamplers.empty() && immutableSamplers[i]) {
            immutableSampler = immutableSamplers[i].get();
        }
        textureSamplerDescs.push_back({DescriptorType::kCombinedTextureSampler,
                                       /*count=*/1,
                                       /*bindingIdx=*/i,
                                       PipelineStageFlags::kFragmentShader,
                                       immutableSampler});
    }

    outLayout = descriptor_data_to_layout(sharedContext, {textureSamplerDescs});
    return outLayout != VK_NULL_HANDLE;
}

VkPipelineLayout setup_pipeline_layout(const VulkanSharedContext* sharedContext,
                                       uint32_t pushConstantSize,
                                       VkShaderStageFlagBits pushConstantPipelineStageFlags,
                                       bool hasCombinedUniforms,
                                       SkEnumBitMask<PipelineStageFlags> storageStageFlags,
                                       int numTextureSamplers,
                                       bool loadMsaaFromResolve,
                                       SkSpan<sk_sp<VulkanSampler>> immutableSamplers) {
    skia_private::STArray<VulkanGraphicsPipeline::kMaxNumDescSets, VkDescriptorSetLayout>
            setLayouts;
    setLayouts.push_back_n(VulkanGraphicsPipeline::kMaxNumDescSets, VkDescriptorSetLayout());

    if (!input_attachment_desc_set_layout(
                setLayouts[VulkanGraphicsPipeline::kDstAsInputDescSetIndex],
                sharedContext,
                /*mockOnly=*/false) ||
        !uniform_desc_set_layout(
                setLayouts[VulkanGraphicsPipeline::kUniformBufferDescSetIndex],
                sharedContext,
                hasCombinedUniforms,
                storageStageFlags) ||
        !texture_sampler_desc_set_layout(
                setLayouts[VulkanGraphicsPipeline::kTextureBindDescSetIndex],
                sharedContext,
                numTextureSamplers,
                immutableSamplers) ||
        !input_attachment_desc_set_layout(
                setLayouts[VulkanGraphicsPipeline::kLoadMsaaFromResolveInputDescSetIndex],
                sharedContext,
                /*mockOnly=*/!loadMsaaFromResolve)) {
        destroy_desc_set_layouts(sharedContext, setLayouts);
        return VK_NULL_HANDLE;
    }

    VkPushConstantRange pushConstantRange;
    if (pushConstantSize) {
        pushConstantRange.offset = 0;
        pushConstantRange.size = pushConstantSize;
        pushConstantRange.stageFlags = pushConstantPipelineStageFlags;
    }
    VkPipelineLayoutCreateInfo layoutCreateInfo = {};
    layoutCreateInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LAYOUT_CREATE_INFO;
    layoutCreateInfo.setLayoutCount = setLayouts.size();
    layoutCreateInfo.pSetLayouts = setLayouts.begin();
    layoutCreateInfo.pushConstantRangeCount = pushConstantSize ? 1 : 0;
    layoutCreateInfo.pPushConstantRanges = pushConstantSize ? &pushConstantRange : nullptr;

    VkResult result;
    VkPipelineLayout layout;
    VULKAN_CALL_RESULT(sharedContext,
                       result,
                       CreatePipelineLayout(sharedContext->device(),
                                            &layoutCreateInfo,
                                            nullptr,
                                            &layout));

    destroy_desc_set_layouts(sharedContext, setLayouts);
    return result == VK_SUCCESS ? layout : VK_NULL_HANDLE;
}

VkPipeline create_graphics_pipeline(VulkanSharedContext* sharedContext,
                                    VkGraphicsPipelineCreateInfo* pipelineCreateInfo) {
    VkPipeline vkPipeline = VK_NULL_HANDLE;
    VkResult result = VK_PIPELINE_COMPILE_REQUIRED;
    {
        TRACE_EVENT0_ALWAYS("skia.shaders", "CreateGraphicsPipeline");

        if (sharedContext->vulkanCaps().supportsPipelineCreationCacheControl()) {
            TRACE_EVENT0_ALWAYS("skia.shaders", "CreateGraphicsPipeline-CacheLookup");

            pipelineCreateInfo->flags |=
                    VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT;
            VULKAN_CALL_RESULT_NOCHECK(
                    sharedContext->interface(),
                    result,
                    CreateGraphicsPipelines(sharedContext->device(),
                                            sharedContext->getPipelineCache(),
                                            1,
                                            pipelineCreateInfo,
                                            nullptr,
                                            &vkPipeline));
            sharedContext->checkVkResult(result);
        }

        if (result == VK_PIPELINE_COMPILE_REQUIRED) {
            TRACE_EVENT0_ALWAYS(
                    "skia.shaders",
                    TRACE_STR_STATIC(sharedContext->vulkanCaps().supportsPipelineCreationCacheControl()
                                             ? "CreateGraphicsPipeline-CompileAfterCacheMiss"
                                             : "CreateGraphicsPipeline-CacheLookupOrCompile"));

            pipelineCreateInfo->flags &=
                    ~VK_PIPELINE_CREATE_FAIL_ON_PIPELINE_COMPILE_REQUIRED_BIT_EXT;
            VULKAN_CALL_RESULT(sharedContext,
                               result,
                               CreateGraphicsPipelines(sharedContext->device(),
                                                       sharedContext->getPipelineCache(),
                                                       1,
                                                       pipelineCreateInfo,
                                                       nullptr,
                                                       &vkPipeline));
            if (result == VK_SUCCESS) {
                sharedContext->pipelineCompileWasRequired();
            }
        }
    }
    if (result != VK_SUCCESS) {
        SKIA_LOG_E("Failed to create pipeline. Error: %d\n", result);
        return VK_NULL_HANDLE;
    }

    return vkPipeline;
}

bool create_shaders_pipeline(VulkanSharedContext* sharedContext,
                             VkGraphicsPipelineCreateInfo& completePipelineInfo,
                             VkPipelineLibraryCreateInfoKHR& shadersLibraryInfo,
                             VkGraphicsPipelineLibraryCreateInfoEXT& libraryInfo,
                             VkPipeline* shadersPipeline) {
    VkGraphicsPipelineCreateInfo shadersPipelineCreateInfo = {};
    shadersPipelineCreateInfo.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    shadersPipelineCreateInfo.flags = 0;
    shadersPipelineCreateInfo.stageCount = completePipelineInfo.stageCount;
    shadersPipelineCreateInfo.pStages = completePipelineInfo.pStages;
    shadersPipelineCreateInfo.pViewportState = completePipelineInfo.pViewportState;
    shadersPipelineCreateInfo.pRasterizationState = completePipelineInfo.pRasterizationState;
    shadersPipelineCreateInfo.pMultisampleState = completePipelineInfo.pMultisampleState;
    shadersPipelineCreateInfo.pDepthStencilState = completePipelineInfo.pDepthStencilState;
    shadersPipelineCreateInfo.pDynamicState = completePipelineInfo.pDynamicState;
    shadersPipelineCreateInfo.layout = completePipelineInfo.layout;
    shadersPipelineCreateInfo.renderPass = completePipelineInfo.renderPass;
    shadersPipelineCreateInfo.subpass = completePipelineInfo.subpass;

    shadersPipelineCreateInfo.flags |= skia_rs_graphite_vk_exec_pipeline_protected_access_flags(
            sharedContext->vulkanCaps().supportsPipelineProtectedAccess(),
            sharedContext->caps()->protectedSupport());

    libraryInfo.flags = VK_GRAPHICS_PIPELINE_LIBRARY_PRE_RASTERIZATION_SHADERS_BIT_EXT |
                        VK_GRAPHICS_PIPELINE_LIBRARY_FRAGMENT_SHADER_BIT_EXT;
    shadersPipelineCreateInfo.flags |= VK_PIPELINE_CREATE_LIBRARY_BIT_KHR;
    skgpu::AddToPNextChain(&shadersPipelineCreateInfo, &libraryInfo);

    *shadersPipeline = create_graphics_pipeline(sharedContext, &shadersPipelineCreateInfo);
    if (*shadersPipeline == VK_NULL_HANDLE) {
        return false;
    }

    completePipelineInfo.stageCount = 0;
    completePipelineInfo.pStages = nullptr;
    completePipelineInfo.pViewportState = nullptr;
    completePipelineInfo.pRasterizationState = nullptr;
    completePipelineInfo.pDepthStencilState = nullptr;

    libraryInfo.flags = VK_GRAPHICS_PIPELINE_LIBRARY_VERTEX_INPUT_INTERFACE_BIT_EXT |
                        VK_GRAPHICS_PIPELINE_LIBRARY_FRAGMENT_OUTPUT_INTERFACE_BIT_EXT;
    skgpu::AddToPNextChain(&completePipelineInfo, &libraryInfo);

    shadersLibraryInfo.libraryCount = 1;
    shadersLibraryInfo.pLibraries = shadersPipeline;
    AddToPNextChain(&completePipelineInfo, &shadersLibraryInfo);

    return true;
}

using VkDynamicStateList = std::array<VkDynamicState, 22>;
void setup_dynamic_state(const Caps& caps,
                         VkPipelineDynamicStateCreateInfo* dynamicInfo,
                         VkDynamicStateList* dynamicStates) {
    uint32_t rawStates[22] = {};
    uint32_t count = skia_rs_graphite_vk_exec_build_dynamic_states(
            caps.useBasicDynamicState(),
            caps.useVertexInputDynamicState(),
            rawStates,
            dynamicStates->size());
    for (uint32_t i = 0; i < count; ++i) {
        (*dynamicStates)[i] = static_cast<VkDynamicState>(rawStates[i]);
    }

    memset(dynamicInfo, 0, sizeof(VkPipelineDynamicStateCreateInfo));
    dynamicInfo->sType = VK_STRUCTURE_TYPE_PIPELINE_DYNAMIC_STATE_CREATE_INFO;
    dynamicInfo->dynamicStateCount = count;
    dynamicInfo->pDynamicStates = dynamicStates->data();
}

}  // anonymous namespace

// ============================================================================
// VulkanProgramInfo & VulkanGraphicsPipeline
// ============================================================================

VulkanProgramInfo::~VulkanProgramInfo() {
    if (fVS != VK_NULL_HANDLE) {
        VULKAN_CALL(fSharedContext->interface(),
                    DestroyShaderModule(fSharedContext->device(), fVS, nullptr));
        fVS = VK_NULL_HANDLE;
    }
    if (fFS != VK_NULL_HANDLE) {
        VULKAN_CALL(fSharedContext->interface(),
                    DestroyShaderModule(fSharedContext->device(), fFS, nullptr));
        fFS = VK_NULL_HANDLE;
    }
    if (fLayout != VK_NULL_HANDLE) {
        VULKAN_CALL(fSharedContext->interface(),
                    DestroyPipelineLayout(fSharedContext->device(), fLayout, nullptr));
        fLayout = VK_NULL_HANDLE;
    }
}

const DescriptorData& VulkanGraphicsPipeline::GetInputAttachmentDescriptor() {
    static const DescriptorData descriptor = {
            DescriptorType::kInputAttachment,
            /*count=*/1,
            /*bindingIdx=*/0,
            PipelineStageFlags::kFragmentShader};
    return descriptor;
}

sk_sp<VulkanGraphicsPipeline> VulkanGraphicsPipeline::Make(
        VulkanSharedContext* sharedContext,
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    VulkanThreadSafeResourceProvider* threadSafeResourceProvider =
            sharedContext->threadSafeResourceProvider();

    SkSL::ProgramSettings settings;
    settings.fSharpenTextures = true;
    settings.fForceNoRTFlip = true;

    ShaderErrorHandler* errorHandler = sharedContext->caps()->shaderErrorHandler();

    const RenderStep* step = sharedContext->rendererProvider()->lookup(pipelineDesc.renderStepID());

    skia_private::TArray<SamplerDesc> descContainer {};
    std::unique_ptr<ShaderInfo> shaderInfo =
            ShaderInfo::Make(sharedContext->caps(),
                             sharedContext->shaderCodeDictionary(),
                             runtimeDict,
                             renderPassDesc,
                             step,
                             pipelineDesc.paintParamsID(),
                             &descContainer);

    if (step->staticAttributes().size() + shaderInfo->appendAttributes().size() >
        sharedContext->vulkanCaps().maxVertexAttributes()) {
        SKIA_LOG_W("Requested more than the supported number of vertex attributes");
        return nullptr;
    }

    skia_private::TArray<sk_sp<VulkanSampler>> immutableSamplers;
    immutableSamplers.push_back_n(shaderInfo->numFragmentTexturesAndSamplers());

    SkASSERT(!sharedContext->caps()->resourceBindingRequirements().fSeparateTextureAndSamplerBinding
             && shaderInfo->numFragmentTexturesAndSamplers() == descContainer.size());
    for (int i = 0; i < descContainer.size(); i++) {
        if (descContainer.at(i) != SamplerDesc()) {
            sk_sp<Sampler> immutableSampler =
                    threadSafeResourceProvider->findOrCreateCompatibleSampler(descContainer.at(i));
            sk_sp<VulkanSampler> vulkanSampler =
                    sk_ref_sp<VulkanSampler>(static_cast<VulkanSampler*>(immutableSampler.get()));
            SkASSERT(vulkanSampler);
            immutableSamplers[i] = std::move(vulkanSampler);
        }
    }

    auto program = VulkanProgramInfo::Make(sharedContext);

    const std::string& fsSkSL = shaderInfo->fragmentSkSL();
    const bool hasFragmentSkSL = !fsSkSL.empty();
    SkSL::NativeShader vsSPIRV, fsSPIRV;
    SkSL::Program::Interface vsInterface, fsInterface;
    if (hasFragmentSkSL) {
        if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(),
                                fsSkSL,
                                SkSL::ProgramKind::kGraphiteFragment,
                                settings,
                                &fsSPIRV,
                                &fsInterface,
                                errorHandler)) {
            return nullptr;
        }

        SPIRVTransformOptions options;
        options.fMultisampleInputLoad =
                renderPassDesc.fSampleCount > SampleCount::k1 &&
                shaderInfo->dstReadStrategy() == DstReadStrategy::kReadFromInput;
        if (options.fMultisampleInputLoad) {
            fsSPIRV = TransformSPIRV(fsSPIRV, options);
        }

        if (!program->setFragmentShader(CreateVulkanShaderModule(
                    sharedContext, fsSPIRV, VK_SHADER_STAGE_FRAGMENT_BIT))) {
            return nullptr;
        }
    }

    const std::string& vsSkSL = shaderInfo->vertexSkSL();
    if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(),
                            vsSkSL,
                            SkSL::ProgramKind::kGraphiteVertex,
                            settings,
                            &vsSPIRV,
                            &vsInterface,
                            errorHandler)) {
        return nullptr;
    }
    if (!program->setVertexShader(CreateVulkanShaderModule(
                sharedContext, vsSPIRV, VK_SHADER_STAGE_VERTEX_BIT))) {
        return nullptr;
    }

    if (!program->setLayout(setup_pipeline_layout(
                sharedContext,
                VulkanResourceProvider::kIntrinsicConstantSize,
                VulkanResourceProvider::kIntrinsicConstantStageFlags,
                shaderInfo->hasCombinedUniforms(),
                shaderInfo->storageBufferStages(),
                shaderInfo->numFragmentTexturesAndSamplers(),
                /*loadMsaaFromResolve=*/false,
                SkSpan<sk_sp<VulkanSampler>>(immutableSamplers)))) {
        return nullptr;
    }

    int subpassIndex = skia_rs_graphite_vk_exec_main_subpass_index(
            RenderPassDescWillLoadMSAAFromResolve(renderPassDesc));
    VertexInputBindingDescriptions vertexBindingDescriptions;
    VertexInputAttributeDescriptions vertexAttributeDescriptions;
    VkPipeline shadersPipeline = VK_NULL_HANDLE;
    VkPipeline vkPipeline = MakePipeline(
            sharedContext,
            *program,
            subpassIndex,
            step->primitiveType(),
            step->appendsVertices() ? VK_VERTEX_INPUT_RATE_VERTEX : VK_VERTEX_INPUT_RATE_INSTANCE,
            step->staticAttributes(),
            shaderInfo->appendAttributes(),
            vertexBindingDescriptions,
            vertexAttributeDescriptions,
            shaderInfo->depthStencilSettings(),
            shaderInfo->blendInfo(),
            renderPassDesc,
            &shadersPipeline);

    sk_sp<VulkanGraphicsPipeline> pipeline;
    if (vkPipeline) {
        PipelineInfo pipelineInfo{ *shaderInfo, pipelineCreationFlags,
                                   pipelineKey.hash(), compilationID };
#if defined(GPU_TEST_UTILS)
        pipelineInfo.fNativeVertexShader = SkShaderUtils::SpirvAsHexStream(vsSPIRV.fBinary);
        pipelineInfo.fNativeFragmentShader = SkShaderUtils::SpirvAsHexStream(fsSPIRV.fBinary);
#endif

        bool hasPaintParamAttributes = !shaderInfo->appendAttributes().empty();
        pipeline = sk_sp<VulkanGraphicsPipeline>(
                new VulkanGraphicsPipeline(sharedContext,
                                           pipelineInfo,
                                           shaderInfo->pipelineLabel(),
                                           program->releaseLayout(),
                                           vkPipeline,
                                           shadersPipeline,
                                           /*ownsPipelineLayout=*/true,
                                           std::move(immutableSamplers),
                                           step->renderStepID(),
                                           step->primitiveType(),
                                           shaderInfo->depthStencilSettings(),
                                           std::move(vertexBindingDescriptions),
                                           std::move(vertexAttributeDescriptions),
                                           hasPaintParamAttributes));
    }

    return pipeline;
}

VkPipeline VulkanGraphicsPipeline::MakePipeline(
        VulkanSharedContext* sharedContext,
        const VulkanProgramInfo& program,
        int subpassIndex,
        PrimitiveType primitiveType,
        VkVertexInputRate appendInputRate,
        SkSpan<const Attribute> staticAttrs,
        SkSpan<const Attribute> appendAttrs,
        VertexInputBindingDescriptions& vertexBindingDescriptions,
        VertexInputAttributeDescriptions& vertexAttributeDescriptions,
        const DepthStencilSettings& depthStencilSettings,
        const BlendInfo& blendInfo,
        const RenderPassDesc& renderPassDesc,
        VkPipeline* shadersPipeline) {
    SkASSERT(program.layout() && program.vs());

    VulkanThreadSafeResourceProvider* threadSafeResourceProvider =
            sharedContext->threadSafeResourceProvider();

    VkPipelineVertexInputStateCreateInfo vertexInputInfo;
    skia_private::STArray<2, VkVertexInputBindingDescription> bindingDescs;
    skia_private::STArray<16, VkVertexInputAttributeDescription> attributeDescs;
    if (sharedContext->caps()->useVertexInputDynamicState()) {
        VkVertexInputBindingDescription2EXT defaultBindingDesc = {};
        defaultBindingDesc.sType = VK_STRUCTURE_TYPE_VERTEX_INPUT_BINDING_DESCRIPTION_2_EXT;
        defaultBindingDesc.divisor = 1;

        VkVertexInputAttributeDescription2EXT defaultAttributeDesc = {};
        defaultAttributeDesc.sType = VK_STRUCTURE_TYPE_VERTEX_INPUT_ATTRIBUTE_DESCRIPTION_2_EXT;

        populate_vertex_input_state(appendInputRate,
                                    staticAttrs,
                                    appendAttrs,
                                    vertexBindingDescriptions,
                                    vertexAttributeDescriptions,
                                    defaultBindingDesc,
                                    defaultAttributeDesc,
                                    /*setDivisor=*/true);
    } else {
        setup_vertex_input_state(appendInputRate,
                                 staticAttrs,
                                 appendAttrs,
                                 &vertexInputInfo,
                                 bindingDescs,
                                 attributeDescs);
    }

    VkPipelineInputAssemblyStateCreateInfo inputAssemblyInfo;
    setup_input_assembly_state(*sharedContext->caps(), primitiveType, &inputAssemblyInfo);

    VkPipelineDepthStencilStateCreateInfo depthStencilInfo;
    setup_depth_stencil_state(*sharedContext->caps(), depthStencilSettings, &depthStencilInfo);

    VkPipelineViewportStateCreateInfo viewportInfo;
    setup_viewport_scissor_state(&viewportInfo);

    VkPipelineMultisampleStateCreateInfo multisampleInfo;
    setup_multisample_state(renderPassDesc.fSampleCount, &multisampleInfo);

    VkPipelineColorBlendAttachmentState attachmentStates[1];
    VkPipelineColorBlendStateCreateInfo colorBlendInfo;
    setup_color_blend_state(
            sharedContext->vulkanCaps(), blendInfo, &colorBlendInfo, attachmentStates);

    VkPipelineRasterizationStateCreateInfo rasterInfo;
    setup_raster_state(*sharedContext->caps(), /*isWireframe=*/false, &rasterInfo);

    VkPipelineShaderStageCreateInfo pipelineShaderStages[2];
    setup_shader_stage_info(VK_SHADER_STAGE_VERTEX_BIT,
                            program.vs(),
                            &pipelineShaderStages[0]);
    if (program.fs()) {
        setup_shader_stage_info(VK_SHADER_STAGE_FRAGMENT_BIT,
                                program.fs(),
                                &pipelineShaderStages[1]);
    }

    VkDynamicStateList dynamicStates;
    VkPipelineDynamicStateCreateInfo dynamicInfo;
    setup_dynamic_state(*sharedContext->caps(), &dynamicInfo, &dynamicStates);

    sk_sp<VulkanRenderPass> compatibleRenderPass =
            threadSafeResourceProvider->findOrCreateRenderPass(renderPassDesc,
                                                               /*compatibleOnly=*/true);
    if (!compatibleRenderPass) {
        SKIA_LOG_E("Failed to create compatible renderpass for pipeline");
        return VK_NULL_HANDLE;
    }
    SkDEBUGCODE(int subpassCount = RenderPassDescWillLoadMSAAFromResolve(renderPassDesc) ? 2 : 1;)
    SkASSERT(subpassIndex >= 0 && subpassIndex < subpassCount);

    VkGraphicsPipelineCreateInfo pipelineCreateInfo = {};
    pipelineCreateInfo.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_CREATE_INFO;
    pipelineCreateInfo.stageCount = program.fs() ? 2 : 1;
    pipelineCreateInfo.pStages = &pipelineShaderStages[0];
    pipelineCreateInfo.pVertexInputState =
            sharedContext->caps()->useVertexInputDynamicState() ? nullptr : &vertexInputInfo;
    pipelineCreateInfo.pInputAssemblyState = &inputAssemblyInfo;
    pipelineCreateInfo.pTessellationState = nullptr;
    pipelineCreateInfo.pViewportState = &viewportInfo;
    pipelineCreateInfo.pRasterizationState = &rasterInfo;
    pipelineCreateInfo.pMultisampleState = &multisampleInfo;
    pipelineCreateInfo.pDepthStencilState = &depthStencilInfo;
    pipelineCreateInfo.pColorBlendState = &colorBlendInfo;
    pipelineCreateInfo.pDynamicState = &dynamicInfo;
    pipelineCreateInfo.layout = program.layout();
    pipelineCreateInfo.renderPass = compatibleRenderPass->renderPass();
    pipelineCreateInfo.subpass = subpassIndex;
    pipelineCreateInfo.basePipelineHandle = VK_NULL_HANDLE;
    pipelineCreateInfo.basePipelineIndex = -1;

    pipelineCreateInfo.flags |= skia_rs_graphite_vk_exec_pipeline_protected_access_flags(
            sharedContext->vulkanCaps().supportsPipelineProtectedAccess(),
            sharedContext->caps()->protectedSupport());

    VkPipelineLibraryCreateInfoKHR shadersLibraryInfo = {};
    shadersLibraryInfo.sType = VK_STRUCTURE_TYPE_PIPELINE_LIBRARY_CREATE_INFO_KHR;

    VkGraphicsPipelineLibraryCreateInfoEXT libraryInfo = {};
    libraryInfo.sType = VK_STRUCTURE_TYPE_GRAPHICS_PIPELINE_LIBRARY_CREATE_INFO_EXT;

    if (shadersPipeline && sharedContext->caps()->usePipelineLibraries()) {
        if (!create_shaders_pipeline(sharedContext,
                                     pipelineCreateInfo,
                                     shadersLibraryInfo,
                                     libraryInfo,
                                     shadersPipeline)) {
            return VK_NULL_HANDLE;
        }
    }

    return create_graphics_pipeline(sharedContext, &pipelineCreateInfo);
}

std::unique_ptr<VulkanProgramInfo> VulkanGraphicsPipeline::CreateLoadMSAAProgram(
        const VulkanSharedContext* sharedContext) {
    SkSL::ProgramSettings settings;
    settings.fForceNoRTFlip = true;
    SkSL::NativeShader vsSPIRV, fsSPIRV;
    ShaderErrorHandler* errorHandler = sharedContext->caps()->shaderErrorHandler();

    size_t vsLen = 0;
    const uint8_t* vsPtr = skia_rs_graphite_vk_exec_load_msaa_vertex_sksl(&vsLen);
    std::string vertShaderText(reinterpret_cast<const char*>(vsPtr), vsLen);

    size_t fsLen = 0;
    const uint8_t* fsPtr = skia_rs_graphite_vk_exec_load_msaa_fragment_sksl(&fsLen);
    std::string fragShaderText(reinterpret_cast<const char*>(fsPtr), fsLen);

    auto program = VulkanProgramInfo::Make(sharedContext);

    SkSL::Program::Interface vsInterface, fsInterface;
    if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(),
                            vertShaderText,
                            SkSL::ProgramKind::kGraphiteVertex,
                            settings,
                            &vsSPIRV,
                            &vsInterface,
                            errorHandler)) {
        return nullptr;
    }
    if (!program->setVertexShader(CreateVulkanShaderModule(
                sharedContext, vsSPIRV, VK_SHADER_STAGE_VERTEX_BIT))) {
        return nullptr;
    }

    if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(),
                            fragShaderText,
                            SkSL::ProgramKind::kGraphiteFragment,
                            settings,
                            &fsSPIRV,
                            &fsInterface,
                            errorHandler)) {
        return nullptr;
    }
    if (!program->setFragmentShader(CreateVulkanShaderModule(
                sharedContext, fsSPIRV, VK_SHADER_STAGE_FRAGMENT_BIT))) {
        return nullptr;
    }

    if (!program->setLayout(setup_pipeline_layout(
                sharedContext,
                /*pushConstantSize=*/0,
                (VkShaderStageFlagBits)VK_SHADER_STAGE_VERTEX_BIT,
                /*hasCombinedUniforms=*/false,
                /*storageStageFlags=*/{},
                /*numTextureSamplers=*/0,
                /*loadMsaaFromResolve=*/true,
                /*immutableSamplers=*/{}))) {
        return nullptr;
    }

    return program;
}

sk_sp<VulkanGraphicsPipeline> VulkanGraphicsPipeline::MakeLoadMSAAPipeline(
        VulkanSharedContext* sharedContext,
        const VulkanProgramInfo& loadMSAAProgram,
        const RenderPassDesc& renderPassDesc) {
    SkASSERT(RenderPassDescWillLoadMSAAFromResolve(renderPassDesc));
    VertexInputBindingDescriptions vertexBindingDescriptions;
    VertexInputAttributeDescriptions vertexAttributeDescriptions;
    VkPipeline vkPipeline = MakePipeline(sharedContext,
                                         loadMSAAProgram,
                                         /*subpassIndex=*/0,
                                         PrimitiveType::kTriangleStrip,
                                         /*appendInputRate=*/{},
                                         /*staticAttrs=*/{},
                                         /*appendAttrs=*/{},
                                         vertexBindingDescriptions,
                                         vertexAttributeDescriptions,
                                         /*depthStencilSettings=*/{},
                                         /*blendInfo=*/{},
                                         renderPassDesc,
                                         /*shadersPipeline=*/nullptr);
    if (!vkPipeline) {
        return nullptr;
    }

    SkASSERT(vertexBindingDescriptions.empty());
    SkASSERT(vertexAttributeDescriptions.empty());

    std::string pipelineLabel = "LoadMSAAFromResolve + ";
    pipelineLabel += renderPassDesc.toString().c_str();
    return sk_sp<VulkanGraphicsPipeline>(
            new VulkanGraphicsPipeline(sharedContext,
                                       /*pipelineInfo=*/{},
                                       pipelineLabel,
                                       loadMSAAProgram.layout(),
                                       vkPipeline,
                                       /*shadersPipeline=*/VK_NULL_HANDLE,
                                       /*ownsPipelineLayout=*/false,
                                       /*immutableSamplers=*/{},
                                       RenderStep::RenderStepID::kInvalid,
                                       PrimitiveType::kTriangleStrip,
                                       /*depthStencilSettings=*/{},
                                       /*vertexBindingDescriptions=*/{},
                                       /*vertexAttributeDescriptions=*/{},
                                       /*hasPaintParamAttributes=*/false));
}

VulkanGraphicsPipeline::VulkanGraphicsPipeline(
        const VulkanSharedContext* sharedContext,
        const PipelineInfo& pipelineInfo,
        std::string_view pipelineLabel,
        VkPipelineLayout pipelineLayout,
        VkPipeline pipeline,
        VkPipeline shadersPipeline,
        bool ownsPipelineLayout,
        skia_private::TArray<sk_sp<VulkanSampler>>&& immutableSamplers,
        RenderStep::RenderStepID renderStepID,
        PrimitiveType primitiveType,
        const DepthStencilSettings& depthStencilSettings,
        VertexInputBindingDescriptions&& vertexBindingDescriptions,
        VertexInputAttributeDescriptions&& vertexAttributeDescriptions,
        bool hasPaintParamAttributes)
    : GraphicsPipeline(sharedContext, pipelineInfo, pipelineLabel)
    , fPipelineLayout(pipelineLayout)
    , fPipeline(pipeline)
    , fShadersPipeline(shadersPipeline)
    , fOwnsPipelineLayout(ownsPipelineLayout)
    , fImmutableSamplers(std::move(immutableSamplers))
    , fPrimitiveType(primitiveType)
    , fDepthStencilSettings(depthStencilSettings)
    , fRenderStepID(renderStepID)
    , fHasPaintParamAttributes(hasPaintParamAttributes)
    , fVertexBindingDescriptions(std::move(vertexBindingDescriptions))
    , fVertexAttributeDescriptions(std::move(vertexAttributeDescriptions)) {
    this->synchronizeBackendLabel();
}

void VulkanGraphicsPipeline::freeGpuData() {
    auto sharedCtxt = static_cast<const VulkanSharedContext*>(this->sharedContext());
    if (fShadersPipeline != VK_NULL_HANDLE) {
        VULKAN_CALL(sharedCtxt->interface(),
                    DestroyPipeline(sharedCtxt->device(), fShadersPipeline, nullptr));
    }
    if (fPipeline != VK_NULL_HANDLE) {
        VULKAN_CALL(sharedCtxt->interface(),
                    DestroyPipeline(sharedCtxt->device(), fPipeline, nullptr));
    }
    if (fOwnsPipelineLayout && fPipelineLayout != VK_NULL_HANDLE) {
        VULKAN_CALL(sharedCtxt->interface(),
                    DestroyPipelineLayout(sharedCtxt->device(), fPipelineLayout, nullptr));
    }
}

void VulkanGraphicsPipeline::updateDynamicState(const VulkanSharedContext* sharedContext,
                                                VkCommandBuffer commandBuffer,
                                                const VulkanGraphicsPipeline* previous) const {
    const bool useBasic = sharedContext->caps()->useBasicDynamicState();
    const bool useVertInput = sharedContext->caps()->useVertexInputDynamicState();
    if (!useBasic && !useVertInput) {
        return;
    }

    FfiPipelineDynamicSnapshot curSnap = {
            static_cast<uint8_t>(fPrimitiveType),
            fHasPaintParamAttributes,
            static_cast<uint32_t>(fRenderStepID),
            to_ffi_depth_stencil(fDepthStencilSettings)};

    FfiPipelineDynamicSnapshot prevSnap = {};
    const FfiPipelineDynamicSnapshot* prevPtr = nullptr;
    if (previous) {
        prevSnap = {static_cast<uint8_t>(previous->fPrimitiveType),
                    previous->fHasPaintParamAttributes,
                    static_cast<uint32_t>(previous->fRenderStepID),
                    to_ffi_depth_stencil(previous->fDepthStencilSettings)};
        prevPtr = &prevSnap;
    }

    FfiDynamicStateDiff diff = {};
    skia_rs_graphite_vk_exec_compute_dynamic_state_diff(
            useBasic, useVertInput, &curSnap, prevPtr, &diff);

    if (diff.set_primitive_topology) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetPrimitiveTopology(
                            commandBuffer,
                            static_cast<VkPrimitiveTopology>(diff.vk_primitive_topology)));
    }
    if (diff.set_depth_test_enable) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetDepthTestEnable(commandBuffer, diff.depth_test_enable));
    }
    if (diff.set_depth_compare_op) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetDepthCompareOp(commandBuffer,
                                         static_cast<VkCompareOp>(diff.vk_depth_compare_op)));
    }
    if (diff.set_depth_write_enable) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetDepthWriteEnable(commandBuffer, diff.depth_write_enable));
    }
    if (diff.set_stencil_test_enable) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetStencilTestEnable(commandBuffer, diff.stencil_test_enable));
    }
    if (diff.set_stencil_compare_mask) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetStencilCompareMask(commandBuffer,
                                             VK_STENCIL_FACE_FRONT_AND_BACK,
                                             diff.stencil_read_mask));
    }
    if (diff.set_stencil_write_mask) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetStencilWriteMask(commandBuffer,
                                           VK_STENCIL_FACE_FRONT_AND_BACK,
                                           diff.stencil_write_mask));
    }
    if (diff.set_stencil_reference) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetStencilReference(commandBuffer,
                                           VK_STENCIL_FACE_FRONT_AND_BACK,
                                           diff.stencil_reference));
    }
    if (diff.set_front_stencil_op) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetStencilOp(commandBuffer,
                                    VK_STENCIL_FACE_FRONT_BIT,
                                    static_cast<VkStencilOp>(diff.front_fail_op),
                                    static_cast<VkStencilOp>(diff.front_pass_op),
                                    static_cast<VkStencilOp>(diff.front_depth_fail_op),
                                    static_cast<VkCompareOp>(diff.front_compare_op)));
    }
    if (diff.set_back_stencil_op) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetStencilOp(commandBuffer,
                                    VK_STENCIL_FACE_BACK_BIT,
                                    static_cast<VkStencilOp>(diff.back_fail_op),
                                    static_cast<VkStencilOp>(diff.back_pass_op),
                                    static_cast<VkStencilOp>(diff.back_depth_fail_op),
                                    static_cast<VkCompareOp>(diff.back_compare_op)));
    }
    if (diff.set_vertex_input) {
        VULKAN_CALL(sharedContext->interface(),
                    CmdSetVertexInput(commandBuffer,
                                      fVertexBindingDescriptions.size(),
                                      fVertexBindingDescriptions.begin(),
                                      fVertexAttributeDescriptions.size(),
                                      fVertexAttributeDescriptions.begin()));
    }
}

}  // namespace skgpu::graphite
