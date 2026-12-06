/*
 * Copyright 2023 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for VulkanComputePipeline & VulkanGraphicsPipeline
// with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/gpu/ShaderErrorHandler.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/private/SkAssert.h"
#include "include/private/SkLog.h"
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
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_graphite_vk_exec.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/ir/SkSLProgram.h"
#include "src/utils/SkShaderUtils.h"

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

FfiStencilFace to_ffi_face(const skgpu::graphite::StencilSettings::Face& f) {
    return {static_cast<uint8_t>(f.fStencilFailOp), static_cast<uint8_t>(f.fDepthFailOp),
            static_cast<uint8_t>(f.fDepthStencilPassOp), static_cast<uint8_t>(f.fCompareOp)};
}

FfiDepthStencilInput to_ffi_ds(const skgpu::graphite::DepthStencilSettings& ds) {
    const auto& [d, s] = ds;
    return {d.enabled(), d.fWriteEnabled, static_cast<uint8_t>(d.fCompareOp),
            s.enabled(), s.fReadMask, s.fWriteMask, s.fReferenceValue,
            to_ffi_face(s.fFrontFace), to_ffi_face(s.fBackFace)};
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// VulkanComputePipeline
// ============================================================================

sk_sp<VulkanComputePipeline> VulkanComputePipeline::Make(VulkanSharedContext* sharedContext,
                                                         const ComputePipelineDesc& desc) {
    const ComputeStep* step = desc.computeStep();
    std::string sksl = BuildComputeSkSL(sharedContext->caps(), step, BackendApi::kVulkan);
    SkSL::ProgramSettings settings;
    SkSL::NativeShader spirv;
    SkSL::ProgramInterface outInterface;
    if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(), sksl,
                            SkSL::ProgramKind::kCompute, settings, &spirv, &outInterface,
                            sharedContext->caps()->shaderErrorHandler())) {
        return nullptr;
    }
    VkShaderModule shaderModule =
            CreateVulkanShaderModule(sharedContext, spirv, VK_SHADER_STAGE_COMPUTE_BIT);
    if (shaderModule == VK_NULL_HANDLE) { return nullptr; }

    const size_t resCount = step->resources().size();
    skia_private::TArray<uint8_t> rawTypes(resCount);
    for (const auto& r : step->resources()) { rawTypes.push_back(static_cast<uint8_t>(r.fType)); }

    skia_private::TArray<FfiComputeBindingPlan> plans;
    plans.resize(resCount);
    uint64_t rawPipe = 0, rawLayout = 0;
    int32_t rc = skia_rs_graphite_vk_exec_create_compute_pipeline(
            GrVkCtx(sharedContext), vk_to_u64(sharedContext->getPipelineCache()),
            vk_to_u64(shaderModule), rawTypes.data(), resCount, outInterface.fUseSubgroups,
            plans.data(), &rawPipe, &rawLayout);
    if (rc == 1) { SK_ABORT("Unsupported compute resource type"); }
    if (rc != 0) { return nullptr; }

    skia_private::TArray<DescriptorData> descriptorData(resCount);
    skia_private::TArray<VkAccessFlags> bufferAccessFlags(resCount);
    for (const auto& p : plans) {
        descriptorData.push_back({static_cast<DescriptorType>(p.desc_type), p.count,
                                  p.binding_index,
                                  SkEnumBitMask<PipelineStageFlags>(
                                          static_cast<PipelineStageFlags>(p.stage_flags))});
        bufferAccessFlags.push_back(p.buffer_access_flags);
    }
    sharedContext->pipelineCompileWasRequired();
    return sk_sp<VulkanComputePipeline>(new VulkanComputePipeline(
            sharedContext, u64_to_vk<VkPipeline>(rawPipe), u64_to_vk<VkPipelineLayout>(rawLayout),
            std::move(descriptorData), std::move(bufferAccessFlags)));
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
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    skia_rs_graphite_vk_exec_destroy_compute_pipeline(
            GrVkCtx(sc), vk_to_u64(fPipeline), vk_to_u64(fPipelineLayout));
    fPipeline = VK_NULL_HANDLE;
    fPipelineLayout = VK_NULL_HANDLE;
}

VkDescriptorType VulkanComputePipeline::bindingType(size_t index) const {
    return DsTypeEnumToVkDs(fDescriptorData[index].fType);
}
VkAccessFlags VulkanComputePipeline::bufferAccessFlags(size_t index) const {
    return fBufferAccessFlags[index];
}

// ============================================================================
// VulkanProgramInfo & VulkanGraphicsPipeline
// ============================================================================

VulkanProgramInfo::~VulkanProgramInfo() {
    skia_rs_graphite_vk_exec_destroy_program_info(
            GrVkCtx(fSharedContext), vk_to_u64(fVS), vk_to_u64(fFS), vk_to_u64(fLayout));
    fVS = VK_NULL_HANDLE;
    fFS = VK_NULL_HANDLE;
    fLayout = VK_NULL_HANDLE;
}

const DescriptorData& VulkanGraphicsPipeline::GetInputAttachmentDescriptor() {
    static const DescriptorData kDesc = {
            DescriptorType::kInputAttachment, 1, 0, PipelineStageFlags::kFragmentShader};
    return kDesc;
}

sk_sp<VulkanGraphicsPipeline> VulkanGraphicsPipeline::Make(
        VulkanSharedContext* sharedContext,
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    SkSL::ProgramSettings settings;
    settings.fSharpenTextures = true;
    settings.fForceNoRTFlip = true;
    ShaderErrorHandler* errorHandler = sharedContext->caps()->shaderErrorHandler();
    const RenderStep* step = sharedContext->rendererProvider()->lookup(pipelineDesc.renderStepID());

    skia_private::TArray<SamplerDesc> descContainer{};
    std::unique_ptr<ShaderInfo> shaderInfo = ShaderInfo::Make(
            sharedContext->caps(), sharedContext->shaderCodeDictionary(), runtimeDict,
            renderPassDesc, step, pipelineDesc.paintParamsID(), &descContainer);
    if (step->staticAttributes().size() + shaderInfo->appendAttributes().size() >
        sharedContext->vulkanCaps().maxVertexAttributes()) {
        return nullptr;
    }

    auto* tsProvider = sharedContext->threadSafeResourceProvider();
    skia_private::TArray<sk_sp<VulkanSampler>> immutableSamplers;
    immutableSamplers.push_back_n(shaderInfo->numFragmentTexturesAndSamplers());
    skia_private::TArray<uint64_t> immHandles(descContainer.size());
    for (int i = 0; i < descContainer.size(); ++i) {
        if (descContainer.at(i) != SamplerDesc()) {
            auto s = tsProvider->findOrCreateCompatibleSampler(descContainer.at(i));
            auto vs = sk_ref_sp<VulkanSampler>(static_cast<VulkanSampler*>(s.get()));
            immHandles.push_back(vk_to_u64(vs->vkSampler()));
            immutableSamplers[i] = std::move(vs);
        } else {
            immHandles.push_back(0);
        }
    }

    auto program = VulkanProgramInfo::Make(sharedContext);
    SkSL::NativeShader vsSPIRV, fsSPIRV;
    SkSL::Program::Interface vsInterface, fsInterface;
    if (!shaderInfo->fragmentSkSL().empty()) {
        if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(), shaderInfo->fragmentSkSL(),
                                SkSL::ProgramKind::kGraphiteFragment, settings, &fsSPIRV,
                                &fsInterface, errorHandler)) {
            return nullptr;
        }
        SPIRVTransformOptions opts;
        opts.fMultisampleInputLoad = renderPassDesc.fSampleCount > SampleCount::k1 &&
                shaderInfo->dstReadStrategy() == DstReadStrategy::kReadFromInput;
        if (opts.fMultisampleInputLoad) { fsSPIRV = TransformSPIRV(fsSPIRV, opts); }
        if (!program->setFragmentShader(CreateVulkanShaderModule(
                    sharedContext, fsSPIRV, VK_SHADER_STAGE_FRAGMENT_BIT))) {
            return nullptr;
        }
    }
    if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(), shaderInfo->vertexSkSL(),
                            SkSL::ProgramKind::kGraphiteVertex, settings, &vsSPIRV,
                            &vsInterface, errorHandler)) {
        return nullptr;
    }
    if (!program->setVertexShader(CreateVulkanShaderModule(
                sharedContext, vsSPIRV, VK_SHADER_STAGE_VERTEX_BIT))) {
        return nullptr;
    }

    uint64_t rawLayout = 0;
    if (!skia_rs_graphite_vk_exec_create_graphics_pipeline_layout(
                GrVkCtx(sharedContext),
                VulkanResourceProvider::kIntrinsicConstantSize,
                VulkanResourceProvider::kIntrinsicConstantStageFlags,
                sharedContext->caps()->storageBufferSupport(),
                shaderInfo->hasCombinedUniforms(),
                static_cast<uint8_t>(shaderInfo->storageBufferStages().value()),
                shaderInfo->numFragmentTexturesAndSamplers(),
                false, immHandles.data(), immHandles.size(), &rawLayout) ||
        !program->setLayout(u64_to_vk<VkPipelineLayout>(rawLayout))) {
        return nullptr;
    }

    int subpassIndex = skia_rs_graphite_vk_exec_main_subpass_index(
            RenderPassDescWillLoadMSAAFromResolve(renderPassDesc));
    VertexInputBindingDescriptions vertexBindingDescs;
    VertexInputAttributeDescriptions vertexAttribDescs;
    VkPipeline shadersPipeline = VK_NULL_HANDLE;
    VkPipeline vkPipeline = MakePipeline(
            sharedContext, *program, subpassIndex, step->primitiveType(),
            step->appendsVertices() ? VK_VERTEX_INPUT_RATE_VERTEX : VK_VERTEX_INPUT_RATE_INSTANCE,
            step->staticAttributes(), shaderInfo->appendAttributes(),
            vertexBindingDescs, vertexAttribDescs, shaderInfo->depthStencilSettings(),
            shaderInfo->blendInfo(), renderPassDesc, &shadersPipeline);
    if (!vkPipeline) { return nullptr; }

    PipelineInfo pipelineInfo{*shaderInfo, pipelineCreationFlags, pipelineKey.hash(), compilationID};
#if defined(GPU_TEST_UTILS)
    pipelineInfo.fNativeVertexShader = SkShaderUtils::SpirvAsHexStream(vsSPIRV.fBinary);
    pipelineInfo.fNativeFragmentShader = SkShaderUtils::SpirvAsHexStream(fsSPIRV.fBinary);
#endif
    return sk_sp<VulkanGraphicsPipeline>(new VulkanGraphicsPipeline(
            sharedContext, pipelineInfo, shaderInfo->pipelineLabel(), program->releaseLayout(),
            vkPipeline, shadersPipeline, true, std::move(immutableSamplers), step->renderStepID(),
            step->primitiveType(), shaderInfo->depthStencilSettings(),
            std::move(vertexBindingDescs), std::move(vertexAttribDescs),
            !shaderInfo->appendAttributes().empty()));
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
    TRACE_EVENT0_ALWAYS("skia.shaders", "CreateGraphicsPipeline");
    auto compatibleRP = sharedContext->threadSafeResourceProvider()->findOrCreateRenderPass(
            renderPassDesc, true);
    if (!compatibleRP) { return VK_NULL_HANDLE; }

    skia_private::STArray<16, uint8_t> staticTypes, appendTypes;
    for (const Attribute& a : staticAttrs) { staticTypes.push_back(static_cast<uint8_t>(a.cpuType())); }
    for (const Attribute& a : appendAttrs) { appendTypes.push_back(static_cast<uint8_t>(a.cpuType())); }

    FfiGraphicsPipelineCreateParams params{};
    params.pipeline_cache = vk_to_u64(sharedContext->getPipelineCache());
    params.layout = vk_to_u64(program.layout());
    params.render_pass = vk_to_u64(compatibleRP->renderPass());
    params.subpass_index = static_cast<uint32_t>(subpassIndex);
    params.vs_module = vk_to_u64(program.vs());
    params.fs_module = vk_to_u64(program.fs());
    params.primitive_type = static_cast<uint8_t>(primitiveType);
    params.append_input_rate = static_cast<uint32_t>(appendInputRate);
    params.sample_count_vk = static_cast<uint32_t>(SampleCountToVkSampleCount(renderPassDesc.fSampleCount));
    params.blend_equation = static_cast<uint8_t>(blendInfo.fEquation);
    params.blend_src_coeff = static_cast<uint8_t>(blendInfo.fSrcBlend);
    params.blend_dst_coeff = static_cast<uint8_t>(blendInfo.fDstBlend);
    params.blend_writes_color = blendInfo.fWritesColor;
    params.depth_stencil = to_ffi_ds(depthStencilSettings);
    params.use_basic_dynamic_state = sharedContext->caps()->useBasicDynamicState();
    params.use_vertex_input_dynamic_state = sharedContext->caps()->useVertexInputDynamicState();
    params.use_pipeline_libraries = sharedContext->caps()->usePipelineLibraries();
    params.want_shaders_pipeline = shadersPipeline != nullptr;
    params.supports_roaa =
            sharedContext->vulkanCaps().supportsRasterizationOrderColorAttachmentAccess();
    params.supports_cache_control =
            sharedContext->vulkanCaps().supportsPipelineCreationCacheControl();
    params.supports_protected_access =
            sharedContext->vulkanCaps().supportsPipelineProtectedAccess();
    params.protected_support = sharedContext->caps()->protectedSupport();

    FfiVertexBindingDesc dynBindings[2]{};
    size_t dynBindingLen = 0, dynAttribLen = 0;
    const size_t totalAttrs = staticTypes.size() + appendTypes.size();
    skia_private::STArray<16, FfiVertexAttributeDesc> dynAttribs;
    dynAttribs.resize(totalAttrs);

    uint64_t rawPipe = 0, rawShadersPipe = 0;
    bool compileRequired = false;
    if (!skia_rs_graphite_vk_exec_create_graphics_pipeline(
                GrVkCtx(sharedContext), &params,
                staticTypes.data(), staticTypes.size(),
                appendTypes.data(), appendTypes.size(),
                dynBindings, 2, &dynBindingLen,
                dynAttribs.data(), dynAttribs.size(), &dynAttribLen,
                &rawPipe, &rawShadersPipe, &compileRequired)) {
        return VK_NULL_HANDLE;
    }
    if (compileRequired) { sharedContext->pipelineCompileWasRequired(); }
    if (shadersPipeline) { *shadersPipeline = u64_to_vk<VkPipeline>(rawShadersPipe); }
    if (params.use_vertex_input_dynamic_state) {
        for (size_t i = 0; i < dynBindingLen; ++i) {
            VkVertexInputBindingDescription2EXT b{};
            b.sType = VK_STRUCTURE_TYPE_VERTEX_INPUT_BINDING_DESCRIPTION_2_EXT;
            b.binding = dynBindings[i].binding;
            b.stride = dynBindings[i].stride;
            b.inputRate = static_cast<VkVertexInputRate>(dynBindings[i].input_rate);
            b.divisor = dynBindings[i].divisor;
            vertexBindingDescriptions.push_back(b);
        }
        for (size_t i = 0; i < dynAttribLen; ++i) {
            VkVertexInputAttributeDescription2EXT a{};
            a.sType = VK_STRUCTURE_TYPE_VERTEX_INPUT_ATTRIBUTE_DESCRIPTION_2_EXT;
            a.location = dynAttribs[i].location;
            a.binding = dynAttribs[i].binding;
            a.format = static_cast<VkFormat>(dynAttribs[i].vk_format);
            a.offset = dynAttribs[i].offset;
            vertexAttributeDescriptions.push_back(a);
        }
    }
    return u64_to_vk<VkPipeline>(rawPipe);
}

std::unique_ptr<VulkanProgramInfo> VulkanGraphicsPipeline::CreateLoadMSAAProgram(
        const VulkanSharedContext* sharedContext) {
    SkSL::ProgramSettings settings;
    settings.fForceNoRTFlip = true;
    ShaderErrorHandler* err = sharedContext->caps()->shaderErrorHandler();
    size_t vsLen = 0, fsLen = 0;
    const uint8_t* vsPtr = skia_rs_graphite_vk_exec_load_msaa_vertex_sksl(&vsLen);
    const uint8_t* fsPtr = skia_rs_graphite_vk_exec_load_msaa_fragment_sksl(&fsLen);
    std::string vsText(reinterpret_cast<const char*>(vsPtr), vsLen);
    std::string fsText(reinterpret_cast<const char*>(fsPtr), fsLen);

    auto program = VulkanProgramInfo::Make(sharedContext);
    SkSL::NativeShader vsSPIRV, fsSPIRV;
    SkSL::Program::Interface vsIf, fsIf;
    if (!skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(), vsText,
                            SkSL::ProgramKind::kGraphiteVertex, settings, &vsSPIRV, &vsIf, err) ||
        !program->setVertexShader(CreateVulkanShaderModule(
                sharedContext, vsSPIRV, VK_SHADER_STAGE_VERTEX_BIT)) ||
        !skgpu::SkSLToSPIRV(sharedContext->caps()->shaderCaps(), fsText,
                            SkSL::ProgramKind::kGraphiteFragment, settings, &fsSPIRV, &fsIf, err) ||
        !program->setFragmentShader(CreateVulkanShaderModule(
                sharedContext, fsSPIRV, VK_SHADER_STAGE_FRAGMENT_BIT))) {
        return nullptr;
    }
    uint64_t rawLayout = 0;
    if (!skia_rs_graphite_vk_exec_create_graphics_pipeline_layout(
                GrVkCtx(sharedContext), 0, VK_SHADER_STAGE_VERTEX_BIT,
                sharedContext->caps()->storageBufferSupport(), false, 0, 0, true,
                nullptr, 0, &rawLayout) ||
        !program->setLayout(u64_to_vk<VkPipelineLayout>(rawLayout))) {
        return nullptr;
    }
    return program;
}

sk_sp<VulkanGraphicsPipeline> VulkanGraphicsPipeline::MakeLoadMSAAPipeline(
        VulkanSharedContext* sharedContext,
        const VulkanProgramInfo& loadMSAAProgram,
        const RenderPassDesc& renderPassDesc) {
    VertexInputBindingDescriptions vb;
    VertexInputAttributeDescriptions va;
    VkPipeline vkPipe = MakePipeline(
            sharedContext, loadMSAAProgram, 0, PrimitiveType::kTriangleStrip, {}, {}, {},
            vb, va, {}, {}, renderPassDesc, nullptr);
    if (!vkPipe) { return nullptr; }
    std::string label = "LoadMSAAFromResolve + ";
    label += renderPassDesc.toString().c_str();
    return sk_sp<VulkanGraphicsPipeline>(new VulkanGraphicsPipeline(
            sharedContext, {}, label, loadMSAAProgram.layout(), vkPipe, VK_NULL_HANDLE, false,
            {}, RenderStep::RenderStepID::kInvalid, PrimitiveType::kTriangleStrip, {}, {}, {}, false));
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
    auto* sc = static_cast<const VulkanSharedContext*>(this->sharedContext());
    skia_rs_graphite_vk_exec_destroy_graphics_pipeline(
            GrVkCtx(sc), vk_to_u64(fShadersPipeline), vk_to_u64(fPipeline),
            fOwnsPipelineLayout, vk_to_u64(fPipelineLayout));
}

void VulkanGraphicsPipeline::updateDynamicState(const VulkanSharedContext* sharedContext,
                                                VkCommandBuffer commandBuffer,
                                                const VulkanGraphicsPipeline* previous) const {
    FfiPipelineDynamicSnapshot cur = {static_cast<uint8_t>(fPrimitiveType),
                                      fHasPaintParamAttributes,
                                      static_cast<uint32_t>(fRenderStepID),
                                      to_ffi_ds(fDepthStencilSettings)};
    FfiPipelineDynamicSnapshot prev{};
    const FfiPipelineDynamicSnapshot* prevPtr = nullptr;
    if (previous) {
        prev = {static_cast<uint8_t>(previous->fPrimitiveType),
                previous->fHasPaintParamAttributes,
                static_cast<uint32_t>(previous->fRenderStepID),
                to_ffi_ds(previous->fDepthStencilSettings)};
        prevPtr = &prev;
    }
    skia_rs_graphite_vk_exec_update_dynamic_state(
            GrVkCtx(sharedContext), commandBuffer,
            sharedContext->caps()->useBasicDynamicState(),
            sharedContext->caps()->useVertexInputDynamicState(),
            &cur, prevPtr,
            fVertexBindingDescriptions.begin(), fVertexBindingDescriptions.size(),
            fVertexAttributeDescriptions.begin(), fVertexAttributeDescriptions.size());
}

}  // namespace skgpu::graphite
