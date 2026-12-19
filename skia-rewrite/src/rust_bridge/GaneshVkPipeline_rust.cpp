/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-ganesh-vk-gpu` (Pipeline, PipelineState, PipelineStateBuilder,
// PipelineStateCache, PipelineStateDataManager, UniformHandler, VaryingHandler, MSAALoadManager)
// with direct `VulkanInterface::fFunctions` execution in Rust.

#include "include/core/SkData.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/vk/GrVkBackendSurface.h"
#include "src/core/SkAutoLocaleSetter.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrPersistentCacheUtils.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrUtil.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/gpu/ganesh/vk/GrVkBuffer.h"
#include "src/gpu/ganesh/vk/GrVkCaps.h"
#include "src/gpu/ganesh/vk/GrVkCommandBuffer.h"
#include "src/gpu/ganesh/vk/GrVkDescriptorSet.h"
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
#include "src/rust_bridge/gen/skia_rs_gpu_vk_shared.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_core.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_vk_gpu.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/utils/SkShaderUtils.h"

#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
#include <sanitizer/lsan_interface.h>
#endif

using namespace skia_private;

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

#ifndef SKIA_RS_U_SkiaRsVkIRect_anonymous_to_ffi_irect_const_SkIRe_0c813c
#define SKIA_RS_U_SkiaRsVkIRect_anonymous_to_ffi_irect_const_SkIRe_0c813c
inline SkiaRsVkIRect to_ffi_irect(const SkIRect& r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_VkRect2D_anonymous_to_vk_rect2d_const_VkRect2DDa_c6138d
#define SKIA_RS_U_VkRect2D_anonymous_to_vk_rect2d_const_VkRect2DDa_c6138d
inline VkRect2D to_vk_rect2d(const VkRect2DData& r) { return {{r.offset_x, r.offset_y}, {r.extent_width, r.extent_height}}; }
#endif
inline VkViewport to_vk_viewport(const VkViewportData& v) { return {v.x, v.y, v.width, v.height, v.min_depth, v.max_depth}; }

inline StencilFaceInput to_stencil_face(const GrStencilSettings::Face& f) {
    return {f.fRef, static_cast<uint16_t>(f.fTest), f.fTestMask,
            static_cast<uint16_t>(f.fPassOp), static_cast<uint16_t>(f.fFailOp), f.fWriteMask};
}

inline void destroy_vk_handle(const GrVkGpu* gpu, SkiaRsVkDestroyKind kind, uint64_t handle) {
    if (handle != 0) {
        skia_rs_ganesh_vk_core_destroy_handle(VkCtx(gpu), kind, handle);
    }
}

inline void destroy_shader_modules(const GrVkGpu* gpu, VkShaderModule modules[], int count) {
    for (int i = 0; i < count; ++i) {
        destroy_vk_handle(gpu, SkiaRsVkDestroyKind_ShaderModule, vk_to_u64(modules[i]));
        modules[i] = VK_NULL_HANDLE;
    }
}

}  // namespace

// ============================================================================
// 1. GrVkPipeline (`src/gpu/ganesh/vk/GrVkPipeline.cpp`)
// ============================================================================

sk_sp<GrVkPipeline> GrVkPipeline::Make(
        GrVkGpu* gpu, const GrGeometryProcessor::AttributeSet& vertexAttribs,
        const GrGeometryProcessor::AttributeSet& instanceAttribs, GrPrimitiveType primitiveType,
        GrSurfaceOrigin origin, const GrStencilSettings& stencilSettings, int numSamples,
        bool /*isHWAntialiasState*/, const skgpu::BlendInfo& blendInfo, bool isWireframe,
        bool useConservativeRaster, uint32_t subpass,
        VkPipelineShaderStageCreateInfo* shaderStageInfo, int shaderStageCount,
        VkRenderPass compatibleRenderPass, VkPipelineLayout layout, bool ownsLayout,
        VkPipelineCache cache) {
    SkASSERT(vertexAttribs.count() + instanceAttribs.count() <= gpu->vkCaps().maxVertexAttributes());
    SkASSERT(!useConservativeRaster || gpu->caps()->conservativeRasterSupport());

    STArray<16, SkiaRsVkVertexAttribInput, true> vaInputs, iaInputs;
    for (auto a : vertexAttribs) {
        vaInputs.push_back({static_cast<uint32_t>(a.cpuType()), static_cast<uint32_t>(*a.offset())});
    }
    for (auto a : instanceAttribs) {
        iaInputs.push_back({static_cast<uint32_t>(a.cpuType()), static_cast<uint32_t>(*a.offset())});
    }

    StencilFaceInput frontFace = {}, backFace = {};
    if (!stencilSettings.isDisabled()) {
        if (!stencilSettings.isTwoSided()) {
            frontFace = to_stencil_face(stencilSettings.singleSidedFace());
        } else {
            frontFace = to_stencil_face(stencilSettings.postOriginCCWFace(origin));
            backFace = to_stencil_face(stencilSettings.postOriginCWFace(origin));
        }
    }

    SkiaRsVkGraphicsPipelineDesc desc = {
            static_cast<uint32_t>(vertexAttribs.stride()),
            static_cast<uint32_t>(instanceAttribs.stride()),
            static_cast<uint8_t>(primitiveType),
            stencilSettings.isDisabled(), stencilSettings.isTwoSided(),
            static_cast<uint8_t>(blendInfo.fEquation), static_cast<uint8_t>(blendInfo.fSrcBlend),
            static_cast<uint8_t>(blendInfo.fDstBlend), blendInfo.fWritesColor,
            isWireframe, gpu->caps()->wireframeMode(), useConservativeRaster,
            gpu->vkCaps().supportsPipelineCreationCacheControl(),
            numSamples, subpass, frontFace, backFace,
    };

    uint64_t vkPipelineRaw = 0;
    bool compileRequired = false;
    VkResult err;
    {
        TRACE_EVENT0_ALWAYS("skia.shaders", "CreateGraphicsPipeline");
#if defined(SK_ENABLE_SCOPED_LSAN_SUPPRESSIONS)
        __lsan::ScopedDisabler lsanDisabler;
#endif
        err = static_cast<VkResult>(skia_rs_ganesh_vk_gpu_create_graphics_pipeline(
                VkCtx(gpu), &desc, vaInputs.begin(), static_cast<size_t>(vaInputs.size()),
                iaInputs.begin(), static_cast<size_t>(iaInputs.size()), shaderStageInfo,
                static_cast<uint32_t>(shaderStageCount), vk_to_u64(compatibleRenderPass),
                vk_to_u64(layout), vk_to_u64(cache), &vkPipelineRaw, &compileRequired));
    }
    if (compileRequired) {
        gpu->pipelineCompileWasRequired();
    }
    if (err != VK_SUCCESS) {
        SkDebugf("Failed to create pipeline. Error: %d\n", err);
        return nullptr;
    }
    return sk_sp<GrVkPipeline>(
            new GrVkPipeline(gpu, u64_to_vk<VkPipeline>(vkPipelineRaw), ownsLayout ? layout : VK_NULL_HANDLE));
}

sk_sp<GrVkPipeline> GrVkPipeline::Make(
        GrVkGpu* gpu, const GrProgramInfo& programInfo,
        VkPipelineShaderStageCreateInfo* shaderStageInfo, int shaderStageCount,
        VkRenderPass compatibleRenderPass, VkPipelineLayout layout, VkPipelineCache cache,
        uint32_t subpass) {
    const auto& gp = programInfo.geomProc();
    const auto& pl = programInfo.pipeline();
    return Make(gpu, gp.vertexAttributes(), gp.instanceAttributes(), programInfo.primitiveType(),
                programInfo.origin(), programInfo.nonGLStencilSettings(), programInfo.numSamples(),
                programInfo.numSamples() > 1, pl.getXferProcessor().getBlendInfo(), pl.isWireframe(),
                pl.usesConservativeRaster(), subpass, shaderStageInfo, shaderStageCount,
                compatibleRenderPass, layout, /*ownsLayout=*/true, cache);
}

void GrVkPipeline::freeGPUData() const {
    destroy_vk_handle(fGpu, SkiaRsVkDestroyKind_Pipeline, vk_to_u64(fPipeline));
    destroy_vk_handle(fGpu, SkiaRsVkDestroyKind_PipelineLayout, vk_to_u64(fPipelineLayout));
}

void GrVkPipeline::SetDynamicScissorRectState(
        GrVkGpu* gpu, GrVkCommandBuffer* cmdBuffer, SkISize dims, GrSurfaceOrigin rtOrigin,
        const SkIRect& scissorRect) {
    SkASSERT(scissorRect.isEmpty() || SkIRect::MakeSize(dims).contains(scissorRect));
    VkRect2D scissor = to_vk_rect2d(skia_rs_ganesh_vk_gpu_pipeline_dynamic_scissor(
            dims.width(), dims.height(), static_cast<int32_t>(rtOrigin), to_ffi_irect(scissorRect)));
    SkASSERT(scissor.offset.x >= 0 && scissor.offset.y >= 0);
    cmdBuffer->setScissor(gpu, 0, 1, &scissor);
}

void GrVkPipeline::SetDynamicViewportState(
        GrVkGpu* gpu, GrVkCommandBuffer* cmdBuffer, SkISize dims) {
    VkViewport vp = to_vk_viewport(
            skia_rs_ganesh_vk_gpu_pipeline_dynamic_viewport(dims.width(), dims.height()));
    cmdBuffer->setViewport(gpu, 0, 1, &vp);
}

void GrVkPipeline::SetDynamicBlendConstantState(
        GrVkGpu* gpu, GrVkCommandBuffer* cmdBuffer, const skgpu::Swizzle& swizzle,
        const GrXferProcessor& xferProcessor) {
    const auto& bi = xferProcessor.getBlendInfo();
    float inConst[4] = {bi.fBlendConstant.fR, bi.fBlendConstant.fG, bi.fBlendConstant.fB, bi.fBlendConstant.fA};
    auto res = skia_rs_ganesh_vk_gpu_pipeline_dynamic_blend_constants(
            static_cast<uint8_t>(bi.fSrcBlend), static_cast<uint8_t>(bi.fDstBlend),
            swizzle.asKey(), inConst);
    if (res.should_set) {
        cmdBuffer->setBlendConstants(gpu, res.constants);
    }
}

// ============================================================================
// 2. GrVkPipelineState (`src/gpu/ganesh/vk/GrVkPipelineState.cpp`)
// ============================================================================

GrVkPipelineState::GrVkPipelineState(
        GrVkGpu* /*gpu*/, sk_sp<const GrVkPipeline> pipeline,
        const GrVkDescriptorSetManager::Handle& samplerDSHandle,
        const GrGLSLBuiltinUniformHandles& builtinUniformHandles, const UniformInfoArray& uniforms,
        uint32_t uniformSize, bool usePushConstants, const UniformInfoArray& samplers,
        std::unique_ptr<GrGeometryProcessor::ProgramImpl> gpImpl,
        std::unique_ptr<GrXferProcessor::ProgramImpl> xpImpl,
        std::vector<std::unique_ptr<GrFragmentProcessor::ProgramImpl>> fpImpls)
        : fPipeline(std::move(pipeline)), fSamplerDSHandle(samplerDSHandle)
        , fBuiltinUniformHandles(builtinUniformHandles), fGPImpl(std::move(gpImpl))
        , fXPImpl(std::move(xpImpl)), fFPImpls(std::move(fpImpls))
        , fDataManager(uniforms, uniformSize, usePushConstants) {
    fNumSamplers = samplers.count();
    for (const auto& s : samplers.items()) {
        if (s.fImmutableSampler) {
            s.fImmutableSampler->ref();
        }
        fImmutableSamplers.push_back(s.fImmutableSampler.get());
    }
}

GrVkPipelineState::~GrVkPipelineState() { SkASSERT(!fPipeline); }

void GrVkPipelineState::freeGPUResources(GrVkGpu* /*gpu*/) {
    fPipeline.reset();
    fDataManager.releaseData();
    for (const GrVkSampler*& s : fImmutableSamplers) {
        if (s) {
            s->unref();
            s = nullptr;
        }
    }
}

bool GrVkPipelineState::setAndBindUniforms(
        GrVkGpu* gpu, SkISize dims, const GrProgramInfo& programInfo,
        GrVkCommandBuffer* commandBuffer) {
    this->setRenderTargetState(dims, programInfo.origin());
    fGPImpl->setData(fDataManager, *gpu->caps()->shaderCaps(), programInfo.geomProc());
    for (int i = 0; i < programInfo.pipeline().numFragmentProcessors(); ++i) {
        programInfo.pipeline().getFragmentProcessor(i).visitWithImpls(
                [&](const GrFragmentProcessor& f, GrFragmentProcessor::ProgramImpl& impl) {
                    impl.setData(fDataManager, f);
                },
                *fFPImpls[i]);
    }
    programInfo.pipeline().setDstTextureUniforms(fDataManager, &fBuiltinUniformHandles);
    fXPImpl->setData(fDataManager, programInfo.pipeline().getXferProcessor());

    auto [uniformBuffer, success] = fDataManager.uploadUniforms(gpu, fPipeline->layout(), commandBuffer);
    if (!success) {
        return false;
    }
    if (uniformBuffer) {
        const auto* vkBuf = static_cast<GrVkBuffer*>(uniformBuffer.get());
        commandBuffer->bindDescriptorSets(gpu, fPipeline->layout(),
                                          GrVkUniformHandler::kUniformBufferDescSet, 1,
                                          vkBuf->uniformDescriptorSet(), 0, nullptr);
        commandBuffer->addGrBuffer(std::move(uniformBuffer));
    }
    return true;
}

bool GrVkPipelineState::setAndBindTextures(
        GrVkGpu* gpu, const GrGeometryProcessor& geomProc, const GrPipeline& pipeline,
        const GrSurfaceProxy* const geomProcTextures[], GrVkCommandBuffer* commandBuffer) {
    SkASSERT(geomProcTextures || !geomProc.numTextureSamplers());
    if (fNumSamplers <= 0) {
        return true;
    }
    struct SamplerBindings { GrSamplerState fState; GrVkTexture* fTexture; };
    AutoSTArray<8, SamplerBindings> bindings(fNumSamplers);
    int curr = 0;
    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        SkASSERT(geomProcTextures[i]->asTextureProxy());
        bindings[curr++] = {geomProc.textureSampler(i).samplerState(),
                            static_cast<GrVkTexture*>(geomProcTextures[i]->peekTexture())};
    }
    if (GrTexture* dstTex = pipeline.peekDstTexture()) {
        bindings[curr++] = {GrSamplerState::Filter::kNearest, static_cast<GrVkTexture*>(dstTex)};
    }
    pipeline.visitTextureEffects([&](const GrTextureEffect& te) {
        bindings[curr++] = {te.samplerState(), static_cast<GrVkTexture*>(te.texture())};
    });
    SkASSERT(fNumSamplers == curr);
    static const int kSamplerDSIdx = GrVkUniformHandler::kSamplerDescSet;

    const GrVkDescriptorSet* cachedSingleDS =
            (fNumSamplers == 1) ? bindings[0].fTexture->cachedSingleDescSet(bindings[0].fState) : nullptr;
    if (skia_rs_ganesh_vk_gpu_ps_plan_sampler_binding(fNumSamplers, cachedSingleDS != nullptr) == 1) {
        auto* tex = bindings[0].fTexture;
        auto* att = tex->textureImage();
        commandBuffer->addGrSurface(sk_ref_sp<const GrSurface>(tex));
        commandBuffer->addResource(att->textureView());
        commandBuffer->addResource(att->resource());
        commandBuffer->addRecycledResource(cachedSingleDS);
        commandBuffer->bindDescriptorSets(gpu, fPipeline->layout(), kSamplerDSIdx, 1,
                                          cachedSingleDS->descriptorSet(), 0, nullptr);
        return true;
    }

    const GrVkDescriptorSet* ds = gpu->resourceProvider().getSamplerDescriptorSet(fSamplerDSHandle);
    if (!ds) {
        return false;
    }
    AutoSTArray<8, VkDescriptorImageInfo> imageInfos(fNumSamplers);
    AutoSTArray<8, VkWriteDescriptorSet> descriptorWrites(fNumSamplers);
    for (int i = 0; i < fNumSamplers; ++i) {
        GrVkImage* att = bindings[i].fTexture->textureImage();
        const GrVkImageView* view = att->textureView();
        const GrVkSampler* sampler = fImmutableSamplers[i];
        if (!sampler) {
            sampler = gpu->resourceProvider().findOrCreateCompatibleSampler(
                    bindings[i].fState, att->ycbcrConversionInfo());
            if (!sampler) {
                ds->recycle();
                return false;
            }
        }
        imageInfos[i] = {
                fImmutableSamplers[i] ? VK_NULL_HANDLE : sampler->sampler(),
                view->imageView(),
                VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL,
        };
        VkWriteDescriptorSet& write = descriptorWrites[i];
        write = {};
        write.sType = VK_STRUCTURE_TYPE_WRITE_DESCRIPTOR_SET;
        write.pNext = nullptr;
        write.dstSet = *ds->descriptorSet();
        write.dstBinding = static_cast<uint32_t>(i);
        write.dstArrayElement = 0;
        write.descriptorCount = 1;
        write.descriptorType = VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER;
        write.pImageInfo = &imageInfos[i];

        commandBuffer->addResource(sampler);
        if (!fImmutableSamplers[i]) {
            sampler->unref();
        }
        commandBuffer->addResource(view);
        commandBuffer->addResource(att->resource());
    }
    skia_rs_ganesh_vk_gpu_update_descriptor_sets(
            VkCtx(gpu), static_cast<uint32_t>(fNumSamplers), descriptorWrites.get());
    if (fNumSamplers == 1) {
        bindings[0].fTexture->addDescriptorSetToCache(ds, bindings[0].fState);
    }
    commandBuffer->bindDescriptorSets(gpu, fPipeline->layout(), kSamplerDSIdx, 1,
                                      ds->descriptorSet(), 0, nullptr);
    commandBuffer->addRecycledResource(ds);
    ds->recycle();
    return true;
}

bool GrVkPipelineState::setAndBindInputAttachment(
        GrVkGpu* gpu, gr_rp<const GrVkDescriptorSet> inputDescSet, GrVkCommandBuffer* commandBuffer) {
    SkASSERT(inputDescSet);
    commandBuffer->bindDescriptorSets(gpu, fPipeline->layout(), GrVkUniformHandler::kInputDescSet,
                                      1, inputDescSet->descriptorSet(), 0, nullptr);
    commandBuffer->addRecycledResource(std::move(inputDescSet));
    return true;
}

void GrVkPipelineState::setRenderTargetState(SkISize dims, GrSurfaceOrigin origin) {
    SkASSERT(fBuiltinUniformHandles.fRTAdjustmentUni.isValid());
    if (fRenderTargetState.fRenderTargetOrigin != origin ||
        fRenderTargetState.fRenderTargetSize != dims) {
        fRenderTargetState.fRenderTargetSize = dims;
        fRenderTargetState.fRenderTargetOrigin = origin;
        auto vecs = skia_rs_ganesh_vk_gpu_ps_rt_adjust_and_flip(
                dims.width(), dims.height(), static_cast<int32_t>(origin));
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
        GrVkGpu* gpu, const GrProgramDesc& desc, const GrProgramInfo& programInfo,
        VkRenderPass compatibleRenderPass, bool overrideSubpassForResolveLoad) {
    gpu->resourceProvider().pipelineStateCache()->stats()->incShaderCompilations();
    SkAutoLocaleSetter als("C");
    GrVkPipelineStateBuilder builder(gpu, desc, programInfo);
    return builder.emitAndInstallProcs()
                   ? builder.finalize(desc, compatibleRenderPass, overrideSubpassForResolveLoad)
                   : nullptr;
}

GrVkPipelineStateBuilder::GrVkPipelineStateBuilder(
        GrVkGpu* gpu, const GrProgramDesc& desc, const GrProgramInfo& programInfo)
        : INHERITED(desc, programInfo), fGpu(gpu), fVaryingHandler(this), fUniformHandler(this) {}

const GrCaps* GrVkPipelineStateBuilder::caps() const { return fGpu->caps(); }

void GrVkPipelineStateBuilder::finalizeFragmentSecondaryColor(GrShaderVar& outputColor) {
    outputColor.addLayoutQualifier("location = 0, index = 1");
}

bool GrVkPipelineStateBuilder::createVkShaderModule(
        VkShaderStageFlagBits stage, const std::string& sksl, VkShaderModule* shaderModule,
        VkPipelineShaderStageCreateInfo* stageInfo, const SkSL::ProgramSettings& settings,
        SkSL::NativeShader* outSPIRV, SkSL::Program::Interface* outInterface) {
    if (!GrCompileVkShaderModule(fGpu, sksl, stage, shaderModule, stageInfo, settings, outSPIRV, outInterface)) {
        return false;
    }
    if (outInterface->fRTFlipUniform != SkSL::Program::Interface::kRTFlip_None) {
        this->addRTFlipUniform(SKSL_RTFLIP_NAME);
    }
    return true;
}

bool GrVkPipelineStateBuilder::installVkShaderModule(
        VkShaderStageFlagBits stage, const GrGLSLShaderBuilder& /*builder*/,
        VkShaderModule* shaderModule, VkPipelineShaderStageCreateInfo* stageInfo,
        const SkSL::NativeShader& spirv, SkSL::Program::Interface interface) {
    if (!GrInstallVkShaderModule(fGpu, spirv, stage, shaderModule, stageInfo)) {
        return false;
    }
    if (interface.fRTFlipUniform != SkSL::Program::Interface::kRTFlip_None) {
        this->addRTFlipUniform(SKSL_RTFLIP_NAME);
    }
    return true;
}

int GrVkPipelineStateBuilder::loadShadersFromCache(
        SkReadBuffer* cached, VkShaderModule outShaderModules[],
        VkPipelineShaderStageCreateInfo* outStageInfo) {
    SkSL::NativeShader shaders[kGrShaderTypeCount];
    SkSL::Program::Interface interfaces[kGrShaderTypeCount];
    if (!GrPersistentCacheUtils::UnpackCachedShaders(cached, shaders, true, interfaces, kGrShaderTypeCount)) {
        return 0;
    }
    bool ok = this->installVkShaderModule(VK_SHADER_STAGE_VERTEX_BIT, fVS, &outShaderModules[kVertex_GrShaderType],
                                          &outStageInfo[0], shaders[kVertex_GrShaderType], interfaces[kVertex_GrShaderType]) &&
              this->installVkShaderModule(VK_SHADER_STAGE_FRAGMENT_BIT, fFS, &outShaderModules[kFragment_GrShaderType],
                                          &outStageInfo[1], shaders[kFragment_GrShaderType], interfaces[kFragment_GrShaderType]);
    if (!ok) {
        destroy_shader_modules(fGpu, outShaderModules, kGrShaderTypeCount);
        return 0;
    }
    return 2;
}

void GrVkPipelineStateBuilder::storeShadersInCache(
        const SkSL::NativeShader shaders[], const SkSL::Program::Interface interfaces[]) {
    size_t keyLen = skia_rs_ganesh_vk_gpu_psb_cache_key_length(this->desc().initialKeyLength());
    sk_sp<SkData> key = SkData::MakeWithoutCopy(this->desc().asKey(), keyLen);
    SkString description = GrProgramDesc::Describe(fProgramInfo, *this->caps());
    SkFourByteTag tag = skia_rs_ganesh_vk_gpu_psb_select_store_tag(shaders[0].isBinary());
    sk_sp<SkData> data = GrPersistentCacheUtils::PackCachedShaders(tag, shaders, interfaces, kGrShaderTypeCount);
    this->gpu()->getContext()->priv().getPersistentCache()->store(*key, *data, description);
}

GrVkPipelineState* GrVkPipelineStateBuilder::finalize(
        const GrProgramDesc& desc, VkRenderPass compatibleRenderPass,
        bool overrideSubpassForResolveLoad) {
    TRACE_EVENT0("skia.shaders", TRACE_FUNC);

    VkDescriptorSetLayout dsLayout[GrVkUniformHandler::kDescSetCount];
    VkShaderModule shaderModules[kGrShaderTypeCount] = {VK_NULL_HANDLE, VK_NULL_HANDLE};

    GrVkResourceProvider& rp = fGpu->resourceProvider();
    dsLayout[GrVkUniformHandler::kUniformBufferDescSet] = rp.getUniformDSLayout();
    GrVkDescriptorSetManager::Handle samplerDSHandle;
    rp.getSamplerDescriptorSetHandle(VK_DESCRIPTOR_TYPE_COMBINED_IMAGE_SAMPLER, fUniformHandler, &samplerDSHandle);
    dsLayout[GrVkUniformHandler::kSamplerDescSet] = rp.getSamplerDSLayout(samplerDSHandle);
    dsLayout[GrVkUniformHandler::kInputDescSet] = rp.getInputDSLayout();

    this->finalizeShaders();

    bool usePushConstants = fUniformHandler.usePushConstants();
    VkPipelineShaderStageCreateInfo shaderStageInfo[3];
    SkSL::ProgramSettings settings;
    settings.fRTFlipBinding = this->gpu()->vkCaps().getFragmentUniformBinding();
    settings.fRTFlipSet = this->gpu()->vkCaps().getFragmentUniformSet();
    settings.fSharpenTextures = this->gpu()->getContext()->priv().options().fSharpenMipmappedTextures;
    settings.fRTFlipOffset = fUniformHandler.getRTFlipOffset();
    settings.fUseVulkanPushConstantsForGaneshRTAdjust = usePushConstants;
    if (fFS.fForceHighPrecision) {
        settings.fForceHighPrecision = true;
    }
    SkASSERT(!this->fragColorIsInOut());

    sk_sp<SkData> cached;
    SkReadBuffer reader;
    SkFourByteTag shaderType = 0;
    auto* persistentCache = fGpu->getContext()->priv().getPersistentCache();
    if (persistentCache) {
        size_t keyLen = skia_rs_ganesh_vk_gpu_psb_cache_key_length(desc.initialKeyLength());
        cached = persistentCache->load(*SkData::MakeWithoutCopy(desc.asKey(), keyLen));
        if (cached) {
            reader.setMemory(cached->data(), cached->size());
            shaderType = GrPersistentCacheUtils::GetType(&reader);
        }
    }

    uint32_t cacheAction = skia_rs_ganesh_vk_gpu_psb_classify_cache_tag(shaderType);
    int numShaderStages = (cacheAction == 1)
                                  ? this->loadShadersFromCache(&reader, shaderModules, shaderStageInfo)
                                  : 0;
    if (!numShaderStages) {
        numShaderStages = 2;
        SkSL::NativeShader shaders[kGrShaderTypeCount], cachedSksl[kGrShaderTypeCount];
        SkSL::Program::Interface interfaces[kGrShaderTypeCount];
        std::string* sksl[kGrShaderTypeCount] = {&fVS.fCompilerString, &fFS.fCompilerString};
        if (cacheAction == 2 &&
            GrPersistentCacheUtils::UnpackCachedShaders(&reader, cachedSksl, false, interfaces, kGrShaderTypeCount)) {
            for (int i = 0; i < kGrShaderTypeCount; ++i) {
                sksl[i] = &cachedSksl[i].fText;
            }
        }
        bool ok = this->createVkShaderModule(VK_SHADER_STAGE_VERTEX_BIT, *sksl[kVertex_GrShaderType],
                                             &shaderModules[kVertex_GrShaderType], &shaderStageInfo[0],
                                             settings, &shaders[kVertex_GrShaderType], &interfaces[kVertex_GrShaderType]) &&
                  this->createVkShaderModule(VK_SHADER_STAGE_FRAGMENT_BIT, *sksl[kFragment_GrShaderType],
                                             &shaderModules[kFragment_GrShaderType], &shaderStageInfo[1],
                                             settings, &shaders[kFragment_GrShaderType], &interfaces[kFragment_GrShaderType]);
        if (!ok) {
            destroy_shader_modules(fGpu, shaderModules, kGrShaderTypeCount);
            return nullptr;
        }
        if (persistentCache && !cached) {
            if (fGpu->getContext()->priv().options().fShaderCacheStrategy ==
                GrContextOptions::ShaderCacheStrategy::kSkSL) {
                SkSL::NativeShader pretty[kGrShaderTypeCount];
                for (int i = 0; i < kGrShaderTypeCount; ++i) {
                    pretty[i].fText = SkShaderUtils::PrettyPrint(*sksl[i]);
                }
                this->storeShadersInCache(pretty, interfaces);
            } else {
                this->storeShadersInCache(shaders, interfaces);
            }
        }
    }

    uint64_t layoutRaw = 0;
    if (!skia_rs_ganesh_vk_gpu_create_pipeline_layout(
                VkCtx(fGpu), dsLayout, 0, static_cast<uint32_t>(fProgramInfo.renderPassBarriers()),
                usePushConstants, fUniformHandler.currentOffset(),
                fGpu->vkCaps().getPushConstantStageFlags(), &layoutRaw)) {
        return nullptr;
    }

    uint32_t subpass = skia_rs_ganesh_vk_gpu_psb_compute_subpass(
            overrideSubpassForResolveLoad, static_cast<uint32_t>(fProgramInfo.colorLoadOp()),
            fGpu->vkCaps().programInfoWillUseDiscardableMSAA(fProgramInfo));
    sk_sp<const GrVkPipeline> pipeline = rp.makePipeline(
            fProgramInfo, shaderStageInfo, numShaderStages, compatibleRenderPass,
            u64_to_vk<VkPipelineLayout>(layoutRaw), subpass);
    destroy_shader_modules(fGpu, shaderModules, kGrShaderTypeCount);
    if (!pipeline) {
        destroy_vk_handle(fGpu, SkiaRsVkDestroyKind_PipelineLayout, layoutRaw);
        return nullptr;
    }

    return new GrVkPipelineState(fGpu, std::move(pipeline), samplerDSHandle, fUniformHandles,
                                 fUniformHandler.fUniforms, fUniformHandler.currentOffset(),
                                 fUniformHandler.usePushConstants(), fUniformHandler.fSamplers,
                                 std::move(fGPImpl), std::move(fXPImpl), std::move(fFPImpls));
}

// ============================================================================
// 4. GrVkPipelineStateCache (`src/gpu/ganesh/vk/GrVkPipelineStateCache.cpp`)
// ============================================================================

#ifdef SK_DEBUG
static const bool c_DisplayVkPipelineCache{false};
#endif

struct GrVkResourceProvider::PipelineStateCache::Entry {
    Entry(GrVkGpu* gpu, GrVkPipelineState* ps) : fGpu(gpu), fPipelineState(ps) {}
    ~Entry() { if (fPipelineState) { fPipelineState->freeGPUResources(fGpu); } }
    GrVkGpu* fGpu;
    std::unique_ptr<GrVkPipelineState> fPipelineState;
};

GrVkResourceProvider::PipelineStateCache::PipelineStateCache(GrVkGpu* gpu)
        : fMap(gpu->getContext()->priv().options().fRuntimeProgramCacheSize), fGpu(gpu) {}

GrVkResourceProvider::PipelineStateCache::~PipelineStateCache() {
    SkASSERT(0 == fMap.count());
#ifdef SK_DEBUG
    if (c_DisplayVkPipelineCache) {
        using CR = Stats::ProgramCacheResult;
        int misses = fStats.numInlineProgramCacheResult(CR::kMiss) + fStats.numPreProgramCacheResult(CR::kMiss);
        int total = misses + fStats.numInlineProgramCacheResult(CR::kHit) + fStats.numPreProgramCacheResult(CR::kHit);
        SkDebugf("--- Pipeline State Cache ---\nTotal requests: %d\nCache misses: %d\nCache miss %%: %f\n",
                 total, misses, (total > 0) ? 100.f * misses / total : 0.0f);
    }
#endif
}

void GrVkResourceProvider::PipelineStateCache::release() { fMap.reset(); }

GrVkPipelineState* GrVkResourceProvider::PipelineStateCache::findOrCreatePipelineState(
        GrRenderTarget* renderTarget, const GrProgramInfo& programInfo,
        VkRenderPass compatibleRenderPass, bool overrideSubpassForResolveLoad) {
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
    auto* tmp = this->findOrCreatePipelineStateImpl(
            desc, programInfo, compatibleRenderPass, overrideSubpassForResolveLoad, &stat);
    if (!tmp) {
        fStats.incNumInlineCompilationFailures();
    } else {
        fStats.incNumInlineProgramCacheResult(stat);
    }
    return tmp;
}

GrVkPipelineState* GrVkResourceProvider::PipelineStateCache::findOrCreatePipelineStateImpl(
        const GrProgramDesc& desc, const GrProgramInfo& programInfo,
        VkRenderPass compatibleRenderPass, bool overrideSubpassForResolveLoad,
        Stats::ProgramCacheResult* stat) {
    if (stat) {
        *stat = Stats::ProgramCacheResult::kHit;
    }
    std::unique_ptr<Entry>* entry = fMap.find(desc);
    if (!entry) {
        if (stat) {
            *stat = Stats::ProgramCacheResult::kMiss;
        }
        auto* ps = GrVkPipelineStateBuilder::CreatePipelineState(
                fGpu, desc, programInfo, compatibleRenderPass, overrideSubpassForResolveLoad);
        if (!ps) {
            return nullptr;
        }
        entry = fMap.insert(desc, std::make_unique<Entry>(fGpu, ps));
    }
    return (*entry)->fPipelineState.get();
}

// ============================================================================
// 5. GrVkPipelineStateDataManager (`src/gpu/ganesh/vk/GrVkPipelineStateDataManager.cpp`)
// ============================================================================

GrVkPipelineStateDataManager::GrVkPipelineStateDataManager(
        const UniformInfoArray& uniforms, uint32_t uniformSize, bool usePushConstants)
        : INHERITED(uniforms.count(), uniformSize), fUsePushConstants(usePushConstants) {
    int i = 0;
    auto memLayout = static_cast<GrVkUniformHandler::Layout>(
            skia_rs_ganesh_vk_gpu_data_mgr_select_layout(usePushConstants));
    for (const auto& ui : uniforms.items()) {
        Uniform& u = fUniforms[i++];
        SkASSERT(GrShaderVar::kNonArray == ui.fVariable.getArrayCount() || ui.fVariable.getArrayCount() > 0);
        SkDEBUGCODE(u.fArrayCount = ui.fVariable.getArrayCount();)
        u.fOffset = ui.fOffsets[memLayout];
        u.setType(ui.fVariable.getType());
    }
}

std::pair<sk_sp<GrGpuBuffer>, bool> GrVkPipelineStateDataManager::uploadUniforms(
        GrVkGpu* gpu, VkPipelineLayout layout, GrVkCommandBuffer* commandBuffer) {
    if (fUniformSize == 0) {
        return {nullptr, true};
    }
    if (fUsePushConstants) {
        commandBuffer->pushConstants(gpu, layout, gpu->vkCaps().getPushConstantStageFlags(),
                                     0, fUniformSize, fUniformData.get());
        fUniformBuffer = nullptr;
    } else if (fUniformsDirty) {
        fUniformBuffer = gpu->getContext()->priv().resourceProvider()->createBuffer(
                fUniformData.get(), fUniformSize, GrGpuBufferType::kUniform, kDynamic_GrAccessPattern);
        if (!fUniformBuffer) {
            return {nullptr, false};
        }
        fUniformsDirty = false;
    }
    return {fUniformBuffer, true};
}

#define VK_DATA_MGR_SET_STD430(METHOD, TYPE, T1, T2, COMPS)                                       \
    void GrVkPipelineStateDataManager::METHOD(UniformHandle u, int arrayCount, const TYPE v[]) const { \
        if (!fUsePushConstants) { this->INHERITED::METHOD(u, arrayCount, v); return; }            \
        const Uniform& uni = fUniforms[u.toIndex()];                                              \
        SkASSERT(uni.type() == SkSLType::T1 || uni.type() == SkSLType::T2);                       \
        SkASSERT(arrayCount > 0 && (arrayCount <= uni.fArrayCount ||                              \
                 (1 == arrayCount && GrShaderVar::kNonArray == uni.fArrayCount)));                \
        memcpy(this->getBufferPtrAndMarkDirty(uni), v,                                            \
               sizeof(TYPE) * static_cast<size_t>(COMPS) * static_cast<size_t>(arrayCount));      \
    }
VK_DATA_MGR_SET_STD430(set1iv, int32_t, kInt, kShort, 1)
VK_DATA_MGR_SET_STD430(set1fv, float, kFloat, kHalf, 1)
VK_DATA_MGR_SET_STD430(set2iv, int32_t, kInt2, kShort2, 2)
VK_DATA_MGR_SET_STD430(set2fv, float, kFloat2, kHalf2, 2)
VK_DATA_MGR_SET_STD430(setMatrix2fv, float, kFloat2x2, kHalf2x2, 4)
#undef VK_DATA_MGR_SET_STD430

void GrVkPipelineStateDataManager::releaseData() { fUniformBuffer.reset(); }

// ============================================================================
// 6. GrVkUniformHandler & GrVkVaryingHandler
// ============================================================================

static constexpr int kDstInputAttachmentIndex = 0;

GrGLSLUniformHandler::UniformHandle GrVkUniformHandler::internalAddUniformArray(
        const GrProcessor* owner, uint32_t visibility, SkSLType type, const char* name,
        bool mangleName, int arrayCount, const char** outName) {
    SkASSERT(name && strlen(name) && SkSLTypeCanBeUniformValue(type));
    char prefix = static_cast<char>(skia_rs_ganesh_vk_gpu_uniform_name_prefix(
            reinterpret_cast<const uint8_t*>(name), strlen(name)));
    VkUniformInfo info;
    info.fVariable = GrShaderVar{fProgramBuilder->nameVariable(prefix, name, mangleName), type,
                                 GrShaderVar::TypeModifier::None, arrayCount};
    info.fVisibility = visibility;
    info.fOwner = owner;
    info.fRawName = SkString(name);
    for (int layout = 0; layout < kLayoutCount; ++layout) {
        AlignedOffsetResult res = skia_rs_ganesh_vk_gpu_uniform_aligned_offset(
                fCurrentOffsets[layout], static_cast<uint8_t>(type), arrayCount, static_cast<uint32_t>(layout));
        SkASSERT(res.valid);
        info.fOffsets[layout] = res.uniform_offset;
        fCurrentOffsets[layout] = res.next_offset;
    }
    fUniforms.push_back(info);
    if (outName) {
        *outName = fUniforms.back().fVariable.c_str();
    }
    return UniformHandle(fUniforms.count() - 1);
}

GrGLSLUniformHandler::SamplerHandle GrVkUniformHandler::addSampler(
        const GrBackendFormat& backendFormat, GrSamplerState state, const skgpu::Swizzle& swizzle,
        const char* name, const GrShaderCaps* /*shaderCaps*/) {
    SkASSERT(name && strlen(name));
    VkUniformInfo info;
    info.fVariable = GrShaderVar{fProgramBuilder->nameVariable('u', name, true),
                                 SkSLCombinedSamplerTypeForTextureType(backendFormat.textureType()),
                                 GrShaderVar::TypeModifier::None, GrShaderVar::kNonArray,
                                 SkStringPrintf("vulkan, set=%d, binding=%d", kSamplerDescSet, fSamplers.count()),
                                 SkString()};
    info.fVisibility = kFragment_GrShaderFlag;
    info.fOwner = nullptr;
    info.fRawName = SkString(name);
    info.fOffsets[0] = info.fOffsets[1] = 0;
    fSamplers.push_back(info);

    if (auto ycbcr = GrBackendFormats::GetVkYcbcrConversionInfo(backendFormat); ycbcr && ycbcr->isValid()) {
        auto* gpu = static_cast<GrVkPipelineStateBuilder*>(fProgramBuilder)->gpu();
        GrVkSampler* s = gpu->resourceProvider().findOrCreateCompatibleSampler(state, *ycbcr);
        fSamplers.back().fImmutableSampler.reset(s);
        if (!s) {
            return {};
        }
    }
    fSamplerSwizzles.push_back(swizzle);
    SkASSERT(fSamplerSwizzles.size() == fSamplers.count());
    return SamplerHandle(fSamplers.count() - 1);
}

GrGLSLUniformHandler::SamplerHandle GrVkUniformHandler::addInputSampler(
        const skgpu::Swizzle& swizzle, const char* name) {
    SkASSERT(name && strlen(name) && fInputUniform.fVariable.getType() == SkSLType::kVoid);
    fInputUniform = {GrShaderVar{fProgramBuilder->nameVariable('u', name, true), SkSLType::kInput,
                                 GrShaderVar::TypeModifier::None, GrShaderVar::kNonArray,
                                 SkStringPrintf("vulkan, input_attachment_index=%d, set=%d, binding=%d",
                                                kDstInputAttachmentIndex, kInputDescSet, kInputBinding),
                                 SkString()},
                     kFragment_GrShaderFlag, nullptr, SkString(name)};
    fInputSwizzle = swizzle;
    return SamplerHandle(0);
}

void GrVkUniformHandler::appendUniformDecls(GrShaderFlags visibility, SkString* out) const {
    for (const VkUniformInfo& s : fSamplers.items()) {
        SkASSERT(s.fVariable.getType() == SkSLType::kTexture2DSampler ||
                 s.fVariable.getType() == SkSLType::kTextureExternalSampler);
        if (visibility == s.fVisibility) {
            s.fVariable.appendDecl(fProgramBuilder->shaderCaps(), out);
            out->append(";\n");
        }
    }
    if (fInputUniform.fVariable.getType() == SkSLType::kInput && visibility == fInputUniform.fVisibility) {
        SkASSERT(visibility == kFragment_GrShaderFlag);
        fInputUniform.fVariable.appendDecl(fProgramBuilder->shaderCaps(), out);
        out->append(";\n");
    }
#ifdef SK_DEBUG
    for (const VkUniformInfo& u : fUniforms.items()) {
        SkASSERT(0 == u.fOffsets[kStd140Layout] && 0 == u.fOffsets[kStd430Layout]);
        break;
    }
#endif
    this->determineIfUsePushConstants();
    SkString uniformsString;
    for (const VkUniformInfo& u : fUniforms.items()) {
        if ((visibility & u.fVisibility) && SkSLTypeCanBeUniformValue(u.fVariable.getType())) {
            uniformsString.appendf("layout(offset=%u) ",
                                   u.fOffsets[fUsePushConstants ? kStd430Layout : kStd140Layout]);
            u.fVariable.appendDecl(fProgramBuilder->shaderCaps(), &uniformsString);
            uniformsString.append(";\n");
        }
    }
    if (!uniformsString.isEmpty()) {
        if (fUsePushConstants) {
            out->append("layout (vulkan, push_constant) ");
        } else {
            out->appendf("layout (vulkan, set=%d, binding=%d) ", kUniformBufferDescSet, kUniformBinding);
        }
        out->appendf("uniform uniformBuffer\n{\n%s\n};\n", uniformsString.c_str());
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
            types.begin(), arrayCounts.begin(), static_cast<size_t>(count), locations.begin(), &totalLocations));
    int idx = 0;
    for (GrShaderVar& var : vars.items()) {
        var.addLayoutQualifier(SkStringPrintf("location = %u", locations[idx++]).c_str());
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
// 7. GrVkMSAALoadManager (`src/gpu/ganesh/vk/GrVkMSAALoadManager.cpp`)
// ============================================================================

GrVkMSAALoadManager::GrVkMSAALoadManager()
        : fVertShaderModule(VK_NULL_HANDLE), fFragShaderModule(VK_NULL_HANDLE), fPipelineLayout(VK_NULL_HANDLE) {}

GrVkMSAALoadManager::~GrVkMSAALoadManager() {}

bool GrVkMSAALoadManager::createMSAALoadProgram(GrVkGpu* gpu) {
    TRACE_EVENT0("skia", TRACE_FUNC);
    const uint8_t *vertPtr = nullptr, *fragPtr = nullptr;
    size_t vertLen = 0, fragLen = 0;
    skia_rs_ganesh_vk_gpu_msaa_load_vert_sksl(&vertPtr, &vertLen);
    skia_rs_ganesh_vk_gpu_msaa_load_frag_sksl(&fragPtr, &fragLen);

    SkSL::ProgramSettings settings;
    SkSL::NativeShader spirv;
    SkSL::Program::Interface interface;
    if (!GrCompileVkShaderModule(gpu, std::string(reinterpret_cast<const char*>(vertPtr), vertLen),
                                 VK_SHADER_STAGE_VERTEX_BIT, &fVertShaderModule, &fShaderStageInfo[0],
                                 settings, &spirv, &interface) ||
        !GrCompileVkShaderModule(gpu, std::string(reinterpret_cast<const char*>(fragPtr), fragLen),
                                 VK_SHADER_STAGE_FRAGMENT_BIT, &fFragShaderModule, &fShaderStageInfo[1],
                                 settings, &spirv, &interface)) {
        this->destroyResources(gpu);
        return false;
    }

    VkDescriptorSetLayout dsLayout[GrVkUniformHandler::kDescSetCount];
    GrVkResourceProvider& rp = gpu->resourceProvider();
    dsLayout[GrVkUniformHandler::kUniformBufferDescSet] = rp.getUniformDSLayout();
    GrVkDescriptorSetManager::Handle samplerHandle;
    rp.getZeroSamplerDescriptorSetHandle(&samplerHandle);
    dsLayout[GrVkUniformHandler::kSamplerDescSet] = rp.getSamplerDSLayout(samplerHandle);
    dsLayout[GrVkUniformHandler::kInputDescSet] = rp.getInputDSLayout();

    uint64_t layoutRaw = 0;
    if (!skia_rs_ganesh_vk_gpu_create_pipeline_layout(
                VkCtx(gpu), dsLayout, GrVkUniformHandler::kDescSetCount, 0, false, 0, 0, &layoutRaw)) {
        this->destroyResources(gpu);
        return false;
    }
    fPipelineLayout = u64_to_vk<VkPipelineLayout>(layoutRaw);
    return true;
}

bool GrVkMSAALoadManager::loadMSAAFromResolve(
        GrVkGpu* gpu, GrVkCommandBuffer* commandBuffer, const GrVkRenderPass& renderPass,
        GrAttachment* dst, GrVkImage* src, const SkIRect& rect) {
    if (!dst || !src || !src->supportsInputAttachmentUsage()) {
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

    auto pipeline = gpu->resourceProvider().findOrCreateMSAALoadPipeline(
            renderPass, dst->numSamples(), fShaderStageInfo, fPipelineLayout);
    if (!pipeline) {
        return false;
    }
    commandBuffer->bindPipeline(gpu, std::move(pipeline));

    MsaaLoadDrawParams p = skia_rs_ganesh_vk_gpu_msaa_load_draw_params(
            dst->width(), dst->height(), to_ffi_irect(rect));
    VkViewport vp = to_vk_viewport(p.viewport);
    VkRect2D sc = to_vk_rect2d(p.scissor);
    commandBuffer->setViewport(gpu, 0, 1, &vp);
    commandBuffer->setScissor(gpu, 0, 1, &sc);

    auto uniformBuffer = gpu->getContext()->priv().resourceProvider()->createBuffer(
            p.pos_xform, sizeof(p.pos_xform), GrGpuBufferType::kUniform, kDynamic_GrAccessPattern);
    if (!uniformBuffer) {
        return false;
    }
    static_assert(GrVkUniformHandler::kUniformBufferDescSet < GrVkUniformHandler::kInputDescSet);
    commandBuffer->bindDescriptorSets(
            gpu, fPipelineLayout, GrVkUniformHandler::kUniformBufferDescSet, 1,
            static_cast<GrVkBuffer*>(uniformBuffer.get())->uniformDescriptorSet(), 0, nullptr);
    commandBuffer->addGrBuffer(std::move(uniformBuffer));

    gr_rp<const GrVkDescriptorSet> inputDS = src->inputDescSetForMSAALoad(gpu);
    if (!inputDS) {
        return false;
    }
    commandBuffer->bindDescriptorSets(gpu, fPipelineLayout, GrVkUniformHandler::kInputDescSet, 1,
                                      inputDS->descriptorSet(), 0, nullptr);
    commandBuffer->addRecycledResource(std::move(inputDS));
    commandBuffer->draw(gpu, p.vertex_count, p.instance_count, 0, 0);
    return true;
}

void GrVkMSAALoadManager::destroyResources(GrVkGpu* gpu) {
    destroy_vk_handle(gpu, SkiaRsVkDestroyKind_ShaderModule, vk_to_u64(fVertShaderModule));
    fVertShaderModule = VK_NULL_HANDLE;
    destroy_vk_handle(gpu, SkiaRsVkDestroyKind_ShaderModule, vk_to_u64(fFragShaderModule));
    fFragShaderModule = VK_NULL_HANDLE;
    destroy_vk_handle(gpu, SkiaRsVkDestroyKind_PipelineLayout, vk_to_u64(fPipelineLayout));
    fPipelineLayout = VK_NULL_HANDLE;
}
