/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.27 C++/Rust FFI bridge (Graphite Dawn Pipelines):
// Replaces 2 C++ files under `src/gpu/graphite/dawn/`:
//   DawnGraphicsPipeline.cpp
//   DawnComputePipeline.cpp

#include "include/gpu/GpuTypes.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/dawn/DawnGraphiteTypes.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "include/private/SkTArray.h"
#include "src/core/SkTBlockList.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/SkSLToBackend.h"
#include "src/gpu/Swizzle.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/ComputePipelineDesc.h"
#include "src/gpu/graphite/ContextUtils.h"
#include "src/gpu/graphite/GraphicsPipelineDesc.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/RendererProvider.h"
#include "src/gpu/graphite/ShaderInfo.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/ThreadSafeResourceProvider.h"
#include "src/gpu/graphite/dawn/DawnAsyncWait.h"
#include "src/gpu/graphite/dawn/DawnCaps.h"
#include "src/gpu/graphite/dawn/DawnComputePipeline.h"
#include "src/gpu/graphite/dawn/DawnErrorChecker.h"
#include "src/gpu/graphite/dawn/DawnGraphicsPipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphiteUtils.h"
#include "src/gpu/graphite/dawn/DawnResourceProvider.h"
#include "src/gpu/graphite/dawn/DawnSampler.h"
#include "src/gpu/graphite/dawn/DawnSharedContext.h"
#include "src/gpu/graphite/layout/Attribute.h"
#include "src/gpu/graphite/layout/UniformManager.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/SkSLUtil.h"
#include "src/sksl/ir/SkSLProgram.h"

#include "webgpu/webgpu_cpp.h"  // NO_G3_REWRITE

#include <array>
#include <atomic>
#include <cstdint>
#include <limits>
#include <optional>
#include <string>
#include <vector>

using namespace skia_private;

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(skgpu::graphite::VertexAttribType::kFloat) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::VertexAttribType::kUByte4_norm) == 18);
static_assert(static_cast<uint8_t>(skgpu::graphite::VertexAttribType::kUShort4_norm) == 26);
static_assert(static_cast<uint8_t>(skgpu::graphite::CompareOp::kAlways) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::CompareOp::kNotEqual) == 7);
static_assert(static_cast<uint8_t>(skgpu::graphite::StencilOp::kKeep) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::StencilOp::kDecClamp) == 7);
static_assert(static_cast<uint8_t>(skgpu::BlendCoeff::kZero) == 0);
static_assert(static_cast<uint8_t>(skgpu::BlendCoeff::kIS2A) == 15);
static_assert(static_cast<uint8_t>(skgpu::BlendEquation::kAdd) == 0);
static_assert(static_cast<uint8_t>(skgpu::BlendEquation::kReverseSubtract) == 2);
static_assert(static_cast<uint8_t>(skgpu::graphite::PrimitiveType::kTriangles) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::PrimitiveType::kTriangleStrip) == 1);
static_assert(static_cast<uint8_t>(skgpu::graphite::PrimitiveType::kPoints) == 2);
static_assert(static_cast<uint32_t>(wgpu::VertexFormat::Float32) == 0x1C);
static_assert(static_cast<uint32_t>(wgpu::VertexStepMode::Vertex) == 1);
static_assert(static_cast<uint32_t>(wgpu::VertexStepMode::Instance) == 2);
static_assert(static_cast<uint32_t>(wgpu::BlendFactor::Src1) == 0x0E);
static_assert(static_cast<uint32_t>(wgpu::BlendOperation::Add) == 1);
static_assert(static_cast<uint32_t>(wgpu::CompareFunction::Always) == 8);
static_assert(static_cast<uint32_t>(wgpu::StencilOperation::DecrementWrap) == 8);
static_assert(static_cast<uint32_t>(wgpu::PrimitiveTopology::TriangleList) == 4);
static_assert(static_cast<uint32_t>(wgpu::PrimitiveTopology::TriangleStrip) == 5);
static_assert(static_cast<uint32_t>(wgpu::IndexFormat::Uint16) == 1);
static_assert(static_cast<uint32_t>(wgpu::FrontFace::CCW) == 1);
static_assert(static_cast<uint32_t>(wgpu::CullMode::None) == 1);
static_assert(static_cast<uint32_t>(wgpu::StorageTextureAccess::WriteOnly) == 2);

namespace {

struct RsDawnStencilFacePlan {
    uint32_t compare;
    uint32_t fail_op;
    uint32_t depth_fail_op;
    uint32_t pass_op;
};

struct RsDawnVertexAttributePlan {
    uint32_t format;
    uint64_t offset;
    uint32_t shader_location;
};

struct RsDawnGraphicsPipelineInput {
    uint8_t has_fragment_sksl;
    uint8_t dual_source_blending;
    uint8_t blend_equation;
    uint8_t blend_src_coeff;
    uint8_t blend_dst_coeff;
    uint8_t blend_writes_color;

    uint8_t color_format;
    uint8_t resolve_format;
    uint8_t resolve_load_op;
    uint8_t load_op_affects_msaa_pipelines;

    uint8_t ds_format;
    uint8_t depth_enabled;
    uint8_t depth_write_enabled;
    uint8_t depth_compare_op;

    uint8_t stencil_enabled;
    uint8_t stencil_front_compare;
    uint8_t stencil_front_fail;
    uint8_t stencil_front_depth_fail;
    uint8_t stencil_front_pass;
    uint8_t stencil_back_compare;
    uint8_t stencil_back_fail;
    uint8_t stencil_back_depth_fail;
    uint8_t stencil_back_pass;
    uint32_t stencil_read_mask;
    uint32_t stencil_write_mask;

    uint8_t vs_uses_storage;
    uint8_t fs_uses_storage;
    int32_t num_textures_and_samplers;
    uint8_t first_sampler_is_immutable;
    uint8_t use_push_constants;

    uint64_t static_stride;
    uint64_t append_stride;
    uint8_t appends_vertices;

    uint8_t primitive_type;
    uint8_t sample_count;
    uint8_t caps_use_async_pipeline_creation;
    uint8_t pipeline_creation_flags;
};

struct RsDawnGraphicsPipelinePlan {
    uint8_t blend_on;
    uint32_t blend_color_op;
    uint32_t blend_color_src;
    uint32_t blend_color_dst;
    uint32_t blend_alpha_op;
    uint32_t blend_alpha_src;
    uint32_t blend_alpha_dst;

    uint32_t color_format;
    uint64_t color_write_mask;
    uint8_t expand_resolve_texture;

    uint8_t has_depth_stencil;
    uint32_t ds_format;
    uint8_t depth_write_enabled;
    uint32_t depth_compare;
    uint8_t has_stencil;
    RsDawnStencilFacePlan stencil_front;
    RsDawnStencilFacePlan stencil_back;
    uint32_t stencil_read_mask;
    uint32_t stencil_write_mask;

    uint64_t storage_visibility;
    uint8_t has_fragment_samplers;
    uint8_t use_single_texture_sampler_layout;
    uint32_t bind_group_layout_count;
    uint32_t immediate_size;

    uint32_t static_step_mode;
    uint32_t append_step_mode;

    uint32_t front_face;
    uint32_t cull_mode;
    uint32_t topology;
    uint32_t strip_index_format;

    uint32_t multisample_count;
    uint32_t multisample_mask;

    uint8_t for_precompilation;
    uint8_t use_async;
};

struct RsDawnComputeBglEntryPlan {
    uint32_t binding;
    uint64_t visibility;
    uint8_t kind;
    uint32_t buffer_type;
    uint32_t texture_sample_type;
    uint32_t view_dimension;
    uint32_t storage_access;
    uint32_t storage_format;
    uint32_t sampler_type;
};

extern "C" {
uint64_t skia_rs_graphite_dawn_build_vertex_attributes(const uint8_t* cpu_types,
                                                       const uint32_t* align4_sizes,
                                                       size_t count,
                                                       uint32_t shader_location_offset,
                                                       RsDawnVertexAttributePlan* out_attrs,
                                                       size_t out_cap);
void skia_rs_graphite_dawn_plan_graphics_pipeline(const RsDawnGraphicsPipelineInput* input,
                                                  RsDawnGraphicsPipelinePlan* out);
uint8_t skia_rs_graphite_dawn_check_async_pipeline_failed(uint8_t has_async_info,
                                                          uint8_t finished,
                                                          uint8_t has_pipeline,
                                                          const uint8_t* err_ptr,
                                                          size_t err_len,
                                                          uint8_t* out_buf,
                                                          size_t out_cap,
                                                          size_t* out_len);
size_t skia_rs_graphite_dawn_plan_compute_bgl(const uint8_t* resource_types,
                                              const uint32_t* storage_formats,
                                              size_t count,
                                              RsDawnComputeBglEntryPlan* out_entries,
                                              size_t out_cap);
}  // extern "C"

size_t build_wgpu_vertex_attributes(SkSpan<const skgpu::graphite::Attribute> attrs,
                                    int shaderLocationOffset,
                                    TArray<wgpu::VertexAttribute>* out) {
    SkASSERT(out && out->empty());
    if (attrs.empty()) {
        return 0;
    }
    std::vector<uint8_t> types(attrs.size());
    std::vector<uint32_t> sizes(attrs.size());
    for (size_t i = 0; i < attrs.size(); ++i) {
        types[i] = static_cast<uint8_t>(attrs[i].cpuType());
        sizes[i] = static_cast<uint32_t>(attrs[i].sizeAlign4());
    }
    std::vector<RsDawnVertexAttributePlan> plans(attrs.size());
    uint64_t stride = skia_rs_graphite_dawn_build_vertex_attributes(
            types.data(),
            sizes.data(),
            attrs.size(),
            static_cast<uint32_t>(shaderLocationOffset),
            plans.data(),
            plans.size());
    out->resize(attrs.size());
    for (size_t i = 0; i < attrs.size(); ++i) {
        (*out)[i].format = static_cast<wgpu::VertexFormat>(plans[i].format);
        (*out)[i].offset = plans[i].offset;
        (*out)[i].shaderLocation = plans[i].shader_location;
    }
    return static_cast<size_t>(stride);
}

wgpu::StencilFaceState to_wgpu_stencil_face(const RsDawnStencilFacePlan& p) {
    wgpu::StencilFaceState state;
    state.compare = static_cast<wgpu::CompareFunction>(p.compare);
    state.failOp = static_cast<wgpu::StencilOperation>(p.fail_op);
    state.depthFailOp = static_cast<wgpu::StencilOperation>(p.depth_fail_op);
    state.passOp = static_cast<wgpu::StencilOperation>(p.pass_op);
    return state;
}

struct AsyncPipelineCreationBase {
    AsyncPipelineCreationBase(const skgpu::UniqueKey& key) : fKey(key) {}

    wgpu::RenderPipeline fRenderPipeline;
    std::string fErrorMessage;
    std::atomic<bool> fFinished = false;
    skgpu::UniqueKey fKey;
#if SK_HISTOGRAMS_ENABLED
    skgpu::StdSteadyClock::time_point fStartTime;
    bool fFromPrecompile;
    bool fAsynchronous = false;
#endif
};

void log_pipeline_creation(const AsyncPipelineCreationBase* apcb) {
#if SK_HISTOGRAMS_ENABLED
    [[maybe_unused]] static constexpr int kBucketCount = 100;
    [[maybe_unused]] static constexpr int kOneSecInUS = 1000000;
    SkASSERT(apcb->fFinished);
    if (!apcb->fRenderPipeline) {
        return;
    }
    [[maybe_unused]] auto micros_since = [](skgpu::StdSteadyClock::time_point start) {
        skgpu::StdSteadyClock::duration elapsed = skgpu::StdSteadyClock::now() - start;
        return std::chrono::duration_cast<std::chrono::microseconds>(elapsed).count();
    };
    if (apcb->fFromPrecompile) {
        SkASSERT(!apcb->fAsynchronous);
        SK_HISTOGRAM_CUSTOM_MICROSECONDS_TIMES("Graphite.PipelineCreationTimes.Precompile",
                                               micros_since(apcb->fStartTime),
                                               1,
                                               kOneSecInUS,
                                               kBucketCount);
    } else if (apcb->fAsynchronous) {
        SK_HISTOGRAM_CUSTOM_MICROSECONDS_TIMES("Graphite.PipelineCreationTimes.Asynchronous",
                                               micros_since(apcb->fStartTime),
                                               1,
                                               kOneSecInUS,
                                               kBucketCount);
    } else {
        SK_HISTOGRAM_CUSTOM_MICROSECONDS_TIMES("Graphite.PipelineCreationTimes.Synchronous",
                                               micros_since(apcb->fStartTime),
                                               1,
                                               kOneSecInUS,
                                               kBucketCount);
    }
#else
    (void)apcb;
#endif
}

struct ComputeShaderInfo {
    wgpu::ShaderModule fModule;
    std::string fEntryPoint;
};

ComputeShaderInfo compile_compute_shader_module(
        const skgpu::graphite::DawnSharedContext* sharedContext,
        const skgpu::graphite::ComputePipelineDesc& pipelineDesc) {
    SkASSERT(sharedContext);
    ComputeShaderInfo info;

    const skgpu::graphite::DawnCaps* caps =
            static_cast<const skgpu::graphite::DawnCaps*>(sharedContext->caps());
    const skgpu::graphite::ComputeStep* step = pipelineDesc.computeStep();
    skgpu::ShaderErrorHandler* errorHandler = caps->shaderErrorHandler();

    if (step->supportsNativeShader()) {
        auto nativeShader =
                step->nativeShaderSource(skgpu::graphite::ComputeStep::NativeShaderFormat::kWGSL);
        SkSL::NativeShader wgsl;
        wgsl.fText = nativeShader.fSource;
        if (!skgpu::graphite::DawnCompileWGSLShaderModule(
                    sharedContext, step->name(), wgsl, &info.fModule, errorHandler)) {
            return {};
        }
        info.fEntryPoint = std::move(nativeShader.fEntryPoint);
    } else {
        SkSL::NativeShader wgsl;
        SkSL::Program::Interface interface;
        SkSL::ProgramSettings settings;
        settings.fForceHighPrecision = !caps->supportsHalfPrecision();

        std::string sksl = skgpu::graphite::BuildComputeSkSL(caps, step, skgpu::BackendApi::kDawn);
        if (skgpu::SkSLToWGSL(caps->shaderCaps(),
                              sksl,
                              SkSL::ProgramKind::kCompute,
                              settings,
                              &wgsl,
                              &interface,
                              errorHandler)) {
            if (!skgpu::graphite::DawnCompileWGSLShaderModule(
                        sharedContext, step->name(), wgsl, &info.fModule, errorHandler)) {
                return {};
            }
            info.fEntryPoint = "main";
        }
    }
    return info;
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// 1. DawnGraphicsPipeline (`src/gpu/graphite/dawn/DawnGraphicsPipeline.cpp`)
// ============================================================================

#if defined(__EMSCRIPTEN__)
struct DawnGraphicsPipeline::AsyncPipelineCreation : public AsyncPipelineCreationBase {
    AsyncPipelineCreation(const UniqueKey& key) : AsyncPipelineCreationBase(key) {}
};
#else
struct DawnGraphicsPipeline::AsyncPipelineCreation : public AsyncPipelineCreationBase {
    AsyncPipelineCreation(const UniqueKey& key) : AsyncPipelineCreationBase(key) {}
    wgpu::Future fFuture;
};
#endif

sk_sp<DawnGraphicsPipeline> DawnGraphicsPipeline::Make(
        const DawnSharedContext* sharedContext,
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    const DawnCaps& caps = *static_cast<const DawnCaps*>(sharedContext->caps());
    const auto& device = sharedContext->device();

    SkSL::Program::Interface vsInterface, fsInterface;
    SkSL::ProgramSettings settings;
    settings.fSharpenTextures = true;
    settings.fForceNoRTFlip = true;
    settings.fForceHighPrecision = !caps.supportsHalfPrecision();

    ShaderErrorHandler* errorHandler = caps.shaderErrorHandler();
    const RenderStep* step = sharedContext->rendererProvider()->lookup(pipelineDesc.renderStepID());

    SkSL::NativeShader vsCode, fsCode;
    wgpu::ShaderModule fsModule, vsModule;
    UniquePaintParamsID paintID = pipelineDesc.paintParamsID();

    TArray<SamplerDesc>* samplerDescArrPtr = nullptr;
#if !defined(__EMSCRIPTEN__)
    TArray<SamplerDesc> samplerDescArr{};
    samplerDescArrPtr = &samplerDescArr;
#endif

    std::unique_ptr<ShaderInfo> shaderInfo = ShaderInfo::Make(&caps,
                                                              sharedContext->shaderCodeDictionary(),
                                                              runtimeDict,
                                                              renderPassDesc,
                                                              step,
                                                              paintID,
                                                              samplerDescArrPtr);

    const std::string& fsSkSL = shaderInfo->fragmentSkSL();
    const BlendInfo& blendInfo = shaderInfo->blendInfo();
    const int numTexturesAndSamplers = shaderInfo->numFragmentTexturesAndSamplers();
    const bool hasFragmentSkSL = !fsSkSL.empty();

    if (hasFragmentSkSL) {
        if (!skgpu::SkSLToWGSL(caps.shaderCaps(),
                               fsSkSL,
                               SkSL::ProgramKind::kGraphiteFragment,
                               settings,
                               &fsCode,
                               &fsInterface,
                               errorHandler)) {
            return {};
        }
        if (!DawnCompileWGSLShaderModule(
                    sharedContext, shaderInfo->fsLabel().c_str(), fsCode, &fsModule, errorHandler)) {
            return {};
        }
    }

    const std::string& vsSkSL = shaderInfo->vertexSkSL();
    if (!skgpu::SkSLToWGSL(caps.shaderCaps(),
                           vsSkSL,
                           SkSL::ProgramKind::kGraphiteVertex,
                           settings,
                           &vsCode,
                           &vsInterface,
                           errorHandler)) {
        return {};
    }
    if (!DawnCompileWGSLShaderModule(
                sharedContext, shaderInfo->vsLabel().c_str(), vsCode, &vsModule, errorHandler)) {
        return {};
    }

    // Build vertex attribute arrays via Rust
    TArray<wgpu::VertexAttribute> staticDataAttributes;
    size_t staticStride =
            build_wgpu_vertex_attributes(step->staticAttributes(), 0, &staticDataAttributes);
    TArray<wgpu::VertexAttribute> appendDataAttributes;
    size_t appendStride = build_wgpu_vertex_attributes(
            shaderInfo->appendAttributes(), step->staticAttributes().size(), &appendDataAttributes);

    // Plan full graphics pipeline state in Rust
    const auto& [depthSettings, stencilSettings] = shaderInfo->depthStencilSettings();
    RsDawnGraphicsPipelineInput rsIn{};
    rsIn.has_fragment_sksl = hasFragmentSkSL ? 1 : 0;
#if !defined(__EMSCRIPTEN__)
    rsIn.dual_source_blending = caps.shaderCaps()->fDualSourceBlendingSupport ? 1 : 0;
#else
    rsIn.dual_source_blending = 0;
#endif
    rsIn.blend_equation = static_cast<uint8_t>(blendInfo.fEquation);
    rsIn.blend_src_coeff = static_cast<uint8_t>(blendInfo.fSrcBlend);
    rsIn.blend_dst_coeff = static_cast<uint8_t>(blendInfo.fDstBlend);
    rsIn.blend_writes_color = blendInfo.fWritesColor ? 1 : 0;

    rsIn.color_format = static_cast<uint8_t>(renderPassDesc.fColorAttachment.fFormat);
    rsIn.resolve_format = static_cast<uint8_t>(renderPassDesc.fColorResolveAttachment.fFormat);
    rsIn.resolve_load_op = static_cast<uint8_t>(renderPassDesc.fColorResolveAttachment.fLoadOp);
    rsIn.load_op_affects_msaa_pipelines =
            sharedContext->dawnCaps()->loadOpAffectsMSAAPipelines() ? 1 : 0;

    rsIn.ds_format = static_cast<uint8_t>(renderPassDesc.fDepthStencilAttachment.fFormat);
    rsIn.depth_enabled = depthSettings.enabled() ? 1 : 0;
    rsIn.depth_write_enabled = depthSettings.fWriteEnabled ? 1 : 0;
    rsIn.depth_compare_op = static_cast<uint8_t>(depthSettings.fCompareOp);

    rsIn.stencil_enabled = stencilSettings.enabled() ? 1 : 0;
    rsIn.stencil_front_compare = static_cast<uint8_t>(stencilSettings.fFrontFace.fCompareOp);
    rsIn.stencil_front_fail = static_cast<uint8_t>(stencilSettings.fFrontFace.fStencilFailOp);
    rsIn.stencil_front_depth_fail = static_cast<uint8_t>(stencilSettings.fFrontFace.fDepthFailOp);
    rsIn.stencil_front_pass = static_cast<uint8_t>(stencilSettings.fFrontFace.fDepthStencilPassOp);
    rsIn.stencil_back_compare = static_cast<uint8_t>(stencilSettings.fBackFace.fCompareOp);
    rsIn.stencil_back_fail = static_cast<uint8_t>(stencilSettings.fBackFace.fStencilFailOp);
    rsIn.stencil_back_depth_fail = static_cast<uint8_t>(stencilSettings.fBackFace.fDepthFailOp);
    rsIn.stencil_back_pass = static_cast<uint8_t>(stencilSettings.fBackFace.fDepthStencilPassOp);
    rsIn.stencil_read_mask = stencilSettings.fReadMask;
    rsIn.stencil_write_mask = stencilSettings.fWriteMask;

    rsIn.vs_uses_storage = shaderInfo->vsUsesStorage() ? 1 : 0;
    rsIn.fs_uses_storage = shaderInfo->fsUsesStorage() ? 1 : 0;
    rsIn.num_textures_and_samplers = numTexturesAndSamplers;
    rsIn.first_sampler_is_immutable =
            (samplerDescArrPtr && !samplerDescArrPtr->empty() &&
             samplerDescArrPtr->at(0).isImmutable())
                    ? 1
                    : 0;
#if !defined(__EMSCRIPTEN__)
    rsIn.use_push_constants =
            sharedContext->caps()->resourceBindingRequirements().fUsePushConstantsForIntrinsicConstants
                    ? 1
                    : 0;
#else
    rsIn.use_push_constants = 0;
#endif
    rsIn.static_stride = staticStride;
    rsIn.append_stride = appendStride;
    rsIn.appends_vertices = step->appendsVertices() ? 1 : 0;
    rsIn.primitive_type = static_cast<uint8_t>(step->primitiveType());
    rsIn.sample_count = static_cast<uint8_t>(renderPassDesc.fSampleCount);
    rsIn.caps_use_async_pipeline_creation = caps.useAsyncPipelineCreation() ? 1 : 0;
    rsIn.pipeline_creation_flags = static_cast<uint8_t>(pipelineCreationFlags.value());

    RsDawnGraphicsPipelinePlan plan{};
    skia_rs_graphite_dawn_plan_graphics_pipeline(&rsIn, &plan);

    wgpu::RenderPipelineDescriptor descriptor;
    descriptor.label = shaderInfo->pipelineLabel().c_str();

    wgpu::BlendState blend;
    if (plan.blend_on) {
        blend.color.operation = static_cast<wgpu::BlendOperation>(plan.blend_color_op);
        blend.color.srcFactor = static_cast<wgpu::BlendFactor>(plan.blend_color_src);
        blend.color.dstFactor = static_cast<wgpu::BlendFactor>(plan.blend_color_dst);
        blend.alpha.operation = static_cast<wgpu::BlendOperation>(plan.blend_alpha_op);
        blend.alpha.srcFactor = static_cast<wgpu::BlendFactor>(plan.blend_alpha_src);
        blend.alpha.dstFactor = static_cast<wgpu::BlendFactor>(plan.blend_alpha_dst);
    }

    wgpu::ColorTargetState colorTarget;
    colorTarget.format = static_cast<wgpu::TextureFormat>(plan.color_format);
    colorTarget.blend = plan.blend_on ? &blend : nullptr;
    colorTarget.writeMask = static_cast<wgpu::ColorWriteMask>(plan.color_write_mask);

#if !defined(__EMSCRIPTEN__)
    wgpu::ColorTargetStateExpandResolveTextureDawn pipelineMSAALoadResolveTextureDesc;
    if (plan.expand_resolve_texture) {
        SkASSERT(device.HasFeature(wgpu::FeatureName::DawnLoadResolveTexture));
        colorTarget.nextInChain = &pipelineMSAALoadResolveTextureDesc;
        pipelineMSAALoadResolveTextureDesc.enabled = true;
    }
#endif

    wgpu::FragmentState fragment;
    fragment.module = hasFragmentSkSL ? std::move(fsModule) : sharedContext->noopFragment();
    fragment.entryPoint = "main";
    fragment.constantCount = 0;
    fragment.constants = nullptr;
    fragment.targetCount = 1;
    fragment.targets = &colorTarget;
    descriptor.fragment = &fragment;

    wgpu::DepthStencilState depthStencil;
    if (plan.has_depth_stencil) {
        depthStencil.format = static_cast<wgpu::TextureFormat>(plan.ds_format);
        if (depthSettings.enabled()) {
            depthStencil.depthWriteEnabled = plan.depth_write_enabled != 0;
            depthStencil.depthCompare = static_cast<wgpu::CompareFunction>(plan.depth_compare);
        }
        if (plan.has_stencil) {
            depthStencil.stencilFront = to_wgpu_stencil_face(plan.stencil_front);
            depthStencil.stencilBack = to_wgpu_stencil_face(plan.stencil_back);
            depthStencil.stencilReadMask = plan.stencil_read_mask;
            depthStencil.stencilWriteMask = plan.stencil_write_mask;
        }
        descriptor.depthStencil = &depthStencil;
    }

    BindGroupLayouts groupLayouts;
    TArray<sk_sp<DawnSampler>> immutableSamplers;
    {
        groupLayouts[0] = sharedContext->getUniformBuffersBindGroupLayout(
                static_cast<wgpu::ShaderStage>(plan.storage_visibility));
        if (!groupLayouts[0]) {
            return {};
        }

        if (plan.has_fragment_samplers) {
            if (plan.use_single_texture_sampler_layout) {
                groupLayouts[1] = sharedContext->getSingleTextureSamplerBindGroupLayout();
            } else {
                TArray<wgpu::BindGroupLayoutEntry> entries;
                entries.reset(numTexturesAndSamplers);

#if !defined(__EMSCRIPTEN__)
                SkTBlockList<wgpu::StaticSamplerBindingLayout, 1> staticSamplerLayouts;
                SkASSERT(samplerDescArrPtr && samplerDescArr.size() == numTexturesAndSamplers / 2);
                immutableSamplers.reset(samplerDescArr.size());
#endif

                for (int i = 0; i < numTexturesAndSamplers;) {
                    entries[i].binding = i;
                    entries[i].visibility = wgpu::ShaderStage::Fragment;
#if !defined(__EMSCRIPTEN__)
                    const SamplerDesc& samplerDesc = samplerDescArr.at(i / 2);
                    if (samplerDesc.isImmutable()) {
                        DawnThreadSafeResourceProvider* resourceProvider =
                                sharedContext->threadSafeResourceProvider();
                        sk_sp<Sampler> immutableSampler =
                                resourceProvider->findOrCreateCompatibleSampler(samplerDesc);
                        if (!immutableSampler) {
                            SKIA_LOG_E("Failed to find/create immutable sampler for pipeline");
                            return {};
                        }
                        sk_sp<DawnSampler> dawnImmutableSampler =
                                sk_ref_sp<DawnSampler>(static_cast<DawnSampler*>(immutableSampler.get()));
                        SkASSERT(dawnImmutableSampler);

                        wgpu::StaticSamplerBindingLayout& immutableSamplerBinding =
                                staticSamplerLayouts.emplace_back();
                        immutableSamplerBinding.sampler = dawnImmutableSampler->dawnSampler();
                        immutableSamplerBinding.sampledTextureBinding = i + 1;

                        immutableSamplers[i / 2] = std::move(dawnImmutableSampler);
                        entries[i].nextInChain = &immutableSamplerBinding;
                    } else {
#endif
                        entries[i].sampler.type = wgpu::SamplerBindingType::Filtering;
#if !defined(__EMSCRIPTEN__)
                    }
#endif
                    ++i;

                    entries[i].binding = i;
                    entries[i].visibility = wgpu::ShaderStage::Fragment;
                    entries[i].texture.sampleType = wgpu::TextureSampleType::Float;
                    entries[i].texture.viewDimension = wgpu::TextureViewDimension::e2D;
                    entries[i].texture.multisampled = false;
                    ++i;
                }

                wgpu::BindGroupLayoutDescriptor groupLayoutDesc;
                if (sharedContext->caps()->setBackendLabels()) {
                    groupLayoutDesc.label = shaderInfo->vsLabel().c_str();
                }
                groupLayoutDesc.entryCount = entries.size();
                groupLayoutDesc.entries = entries.data();
                groupLayouts[1] = device.CreateBindGroupLayout(&groupLayoutDesc);
            }
            if (!groupLayouts[1]) {
                return {};
            }
        }

        wgpu::PipelineLayoutDescriptor layoutDesc;
        if (sharedContext->caps()->setBackendLabels()) {
            layoutDesc.label = shaderInfo->fsLabel().c_str();
        }
        layoutDesc.bindGroupLayoutCount = plan.bind_group_layout_count;
        layoutDesc.bindGroupLayouts = groupLayouts.data();
#if !defined(__EMSCRIPTEN__)
        if (plan.immediate_size > 0) {
            layoutDesc.immediateSize = plan.immediate_size;
        }
#endif
        auto layout = device.CreatePipelineLayout(&layoutDesc);
        if (!layout) {
            return {};
        }
        descriptor.layout = std::move(layout);
    }

    std::array<wgpu::VertexBufferLayout, kNumVertexBuffers> vertexBufferLayouts;
    {
        auto& layout = vertexBufferLayouts[kStaticDataBufferIndex];
        layout.arrayStride = staticStride;
        layout.stepMode = static_cast<wgpu::VertexStepMode>(plan.static_step_mode);
        layout.attributeCount = staticStride ? staticDataAttributes.size() : 0;
        layout.attributes = staticStride ? staticDataAttributes.data() : nullptr;
    }
    {
        auto& layout = vertexBufferLayouts[kAppendDataBufferIndex];
        layout.arrayStride = appendStride;
        layout.stepMode = static_cast<wgpu::VertexStepMode>(plan.append_step_mode);
        layout.attributeCount = appendStride ? appendDataAttributes.size() : 0;
        layout.attributes = appendStride ? appendDataAttributes.data() : nullptr;
    }

    auto& vertex = descriptor.vertex;
    vertex.module = std::move(vsModule);
    vertex.entryPoint = "main";
    vertex.constantCount = 0;
    vertex.constants = nullptr;
    vertex.bufferCount = vertexBufferLayouts.size();
    vertex.buffers = vertexBufferLayouts.data();

    descriptor.primitive.frontFace = static_cast<wgpu::FrontFace>(plan.front_face);
    descriptor.primitive.cullMode = static_cast<wgpu::CullMode>(plan.cull_mode);
    descriptor.primitive.topology = static_cast<wgpu::PrimitiveTopology>(plan.topology);
    if (plan.strip_index_format != 0) {
        descriptor.primitive.stripIndexFormat = static_cast<wgpu::IndexFormat>(plan.strip_index_format);
    }

    descriptor.multisample.count = plan.multisample_count;
    descriptor.multisample.mask = plan.multisample_mask;
    descriptor.multisample.alphaToCoverageEnabled = false;

    auto asyncCreation = std::make_unique<AsyncPipelineCreation>(pipelineKey);
#if SK_HISTOGRAMS_ENABLED
    asyncCreation->fStartTime = skgpu::StdSteadyClock::now();
    asyncCreation->fFromPrecompile = plan.for_precompilation != 0;
    asyncCreation->fAsynchronous = plan.use_async != 0;
#endif

    if (plan.use_async) {
#if defined(__EMSCRIPTEN__)
        SK_ABORT("CreateRenderPipelineAsync shouldn't be used in WASM");
#else
        asyncCreation->fFuture = device.CreateRenderPipelineAsync(
                &descriptor,
                wgpu::CallbackMode::WaitAnyOnly,
                [asyncCreationPtr = asyncCreation.get()](wgpu::CreatePipelineAsyncStatus status,
                                                         wgpu::RenderPipeline pipeline,
                                                         wgpu::StringView message) {
                    if (status != wgpu::CreatePipelineAsyncStatus::Success) {
                        asyncCreationPtr->fErrorMessage = std::string(message.data, message.length);
                        SKIA_LOG_E("Failed to create render pipeline (%d): %s",
                                   static_cast<int>(status),
                                   asyncCreationPtr->fErrorMessage.c_str());
                        asyncCreationPtr->fRenderPipeline = nullptr;
                    } else {
                        asyncCreationPtr->fRenderPipeline = std::move(pipeline);
                    }
                    asyncCreationPtr->fFinished = true;
                    log_pipeline_creation(asyncCreationPtr);
                });
#endif
    } else {
        std::optional<DawnErrorChecker> errorChecker;
        if (sharedContext->dawnCaps()->allowScopedErrorChecks()) {
            errorChecker.emplace(sharedContext);
        }
        asyncCreation->fRenderPipeline = device.CreateRenderPipeline(&descriptor);
        asyncCreation->fFinished = true;

        if (errorChecker.has_value() && errorChecker->popErrorScopes() != DawnErrorType::kNoError) {
            asyncCreation->fRenderPipeline = nullptr;
        }
        if (!asyncCreation->fRenderPipeline) {
            return nullptr;
        }
        log_pipeline_creation(asyncCreation.get());
    }

    PipelineInfo pipelineInfo{*shaderInfo, pipelineCreationFlags, pipelineKey.hash(), compilationID};
#if defined(GPU_TEST_UTILS)
    pipelineInfo.fNativeVertexShader = std::move(vsCode.fText);
    pipelineInfo.fNativeFragmentShader = std::move(fsCode.fText);
#endif

    return sk_sp<DawnGraphicsPipeline>(new DawnGraphicsPipeline(sharedContext,
                                                                pipelineInfo,
                                                                shaderInfo->pipelineLabel(),
                                                                std::move(asyncCreation),
                                                                std::move(groupLayouts),
                                                                step->primitiveType(),
                                                                stencilSettings.fReferenceValue,
                                                                std::move(immutableSamplers)));
}

DawnGraphicsPipeline::DawnGraphicsPipeline(
        const skgpu::graphite::SharedContext* sharedContext,
        const PipelineInfo& pipelineInfo,
        std::string_view pipelineLabel,
        std::unique_ptr<AsyncPipelineCreation> asyncCreationInfo,
        BindGroupLayouts groupLayouts,
        PrimitiveType primitiveType,
        uint32_t refValue,
        skia_private::TArray<sk_sp<DawnSampler>> immutableSamplers)
        : GraphicsPipeline(sharedContext, pipelineInfo, pipelineLabel)
        , fAsyncPipelineCreation(std::move(asyncCreationInfo))
        , fGroupLayouts(std::move(groupLayouts))
        , fPrimitiveType(primitiveType)
        , fStencilReferenceValue(refValue)
        , fImmutableSamplers(std::move(immutableSamplers)) {
    this->synchronizeBackendLabel();
}

DawnGraphicsPipeline::~DawnGraphicsPipeline() {
    this->freeGpuData();
}

void DawnGraphicsPipeline::freeGpuData() {
    (void)this->dawnRenderPipeline();
    fAsyncPipelineCreation = nullptr;
}

std::optional<std::string> DawnGraphicsPipeline::didAsyncCompilationFail() const {
    const uint8_t hasInfo = fAsyncPipelineCreation != nullptr ? 1 : 0;
    const uint8_t finished = (hasInfo && fAsyncPipelineCreation->fFinished) ? 1 : 0;
    const uint8_t hasPipe = (hasInfo && fAsyncPipelineCreation->fRenderPipeline) ? 1 : 0;
    const uint8_t* errPtr =
            hasInfo ? reinterpret_cast<const uint8_t*>(fAsyncPipelineCreation->fErrorMessage.data())
                    : nullptr;
    const size_t errLen = hasInfo ? fAsyncPipelineCreation->fErrorMessage.size() : 0;

    size_t outLen = 0;
    uint8_t failed = skia_rs_graphite_dawn_check_async_pipeline_failed(
            hasInfo, finished, hasPipe, errPtr, errLen, nullptr, 0, &outLen);
    if (!failed) {
        return std::nullopt;
    }
    std::string out(outLen, '\0');
    skia_rs_graphite_dawn_check_async_pipeline_failed(
            hasInfo,
            finished,
            hasPipe,
            errPtr,
            errLen,
            reinterpret_cast<uint8_t*>(out.data()),
            out.size(),
            &outLen);
    return out;
}

const wgpu::RenderPipeline& DawnGraphicsPipeline::dawnRenderPipeline() const {
    if (!fAsyncPipelineCreation) {
        static const wgpu::RenderPipeline kNullPipeline = nullptr;
        return kNullPipeline;
    }
    if (fAsyncPipelineCreation->fFinished) {
        return fAsyncPipelineCreation->fRenderPipeline;
    }
#if defined(__EMSCRIPTEN__)
    SK_ABORT("CreateRenderPipelineAsync shouldn't be used in WASM");
#else
#if defined(SK_PIPELINE_LIFETIME_LOGGING)
    TRACE_EVENT_INSTANT2("skia.gpu",
                         TRACE_STR_STATIC("WaitBeginN"),
                         TRACE_EVENT_SCOPE_THREAD,
                         "key",
                         fAsyncPipelineCreation->fKey.hash(),
                         "compilationID",
                         this->getPipelineInfo().fCompilationID);
#endif
    wgpu::FutureWaitInfo waitInfo{};
    waitInfo.future = fAsyncPipelineCreation->fFuture;
    const auto& instance = static_cast<const DawnSharedContext*>(sharedContext())->instance();

    [[maybe_unused]] auto status =
            instance.WaitAny(1, &waitInfo, /*timeoutNS=*/std::numeric_limits<uint64_t>::max());
    SkASSERT(status == wgpu::WaitStatus::Success);
    SkASSERT(waitInfo.completed);

#if defined(SK_PIPELINE_LIFETIME_LOGGING)
    TRACE_EVENT_INSTANT2("skia.gpu",
                         TRACE_STR_STATIC("WaitEndN"),
                         TRACE_EVENT_SCOPE_THREAD,
                         "key",
                         fAsyncPipelineCreation->fKey.hash(),
                         "compilationID",
                         this->getPipelineInfo().fCompilationID);
#endif
#endif
    return fAsyncPipelineCreation->fRenderPipeline;
}

// ============================================================================
// 2. DawnComputePipeline (`src/gpu/graphite/dawn/DawnComputePipeline.cpp`)
// ============================================================================

sk_sp<DawnComputePipeline> DawnComputePipeline::Make(const DawnSharedContext* sharedContext,
                                                     const ComputePipelineDesc& pipelineDesc) {
    auto [shaderModule, entryPointName] =
            compile_compute_shader_module(sharedContext, pipelineDesc);
    if (!shaderModule) {
        return nullptr;
    }

    const ComputeStep* step = pipelineDesc.computeStep();
    auto resources = step->resources();

    std::vector<uint8_t> resourceTypes;
    std::vector<uint32_t> storageFormats;
    resourceTypes.reserve(resources.size());
    storageFormats.reserve(resources.size());

    int declarationIndex = 0;
    for (const ComputeStep::ResourceDesc& r : resources) {
        resourceTypes.push_back(static_cast<uint8_t>(r.fType));
        if (r.fType == ComputeStep::ResourceType::kWriteOnlyStorageTexture) {
            auto [_, colorType] = step->calculateTextureParameters(declarationIndex, r);
            auto textureInfo = sharedContext->caps()->getDefaultStorageTextureInfo(colorType);
            storageFormats.push_back(static_cast<uint32_t>(
                    TextureInfoPriv::Get<DawnTextureInfo>(textureInfo).getViewFormat()));
        } else {
            storageFormats.push_back(0);
        }
        declarationIndex++;
    }

    size_t entryCount = skia_rs_graphite_dawn_plan_compute_bgl(
            resourceTypes.data(), storageFormats.data(), resourceTypes.size(), nullptr, 0);
    std::vector<RsDawnComputeBglEntryPlan> plans(entryCount);
    if (entryCount > 0) {
        skia_rs_graphite_dawn_plan_compute_bgl(
                resourceTypes.data(),
                storageFormats.data(),
                resourceTypes.size(),
                plans.data(),
                plans.size());
    }

    std::vector<wgpu::BindGroupLayoutEntry> bindGroupLayoutEntries(entryCount);
    for (size_t i = 0; i < entryCount; ++i) {
        const auto& p = plans[i];
        auto& entry = bindGroupLayoutEntries[i];
        entry.binding = p.binding;
        entry.visibility = static_cast<wgpu::ShaderStage>(p.visibility);
        switch (p.kind) {
            case 0:  // BUFFER
                entry.buffer.type = static_cast<wgpu::BufferBindingType>(p.buffer_type);
                break;
            case 1:  // TEXTURE
                entry.texture.sampleType =
                        static_cast<wgpu::TextureSampleType>(p.texture_sample_type);
                entry.texture.viewDimension =
                        static_cast<wgpu::TextureViewDimension>(p.view_dimension);
                break;
            case 2:  // STORAGE_TEXTURE
                entry.storageTexture.access =
                        static_cast<wgpu::StorageTextureAccess>(p.storage_access);
                entry.storageTexture.viewDimension =
                        static_cast<wgpu::TextureViewDimension>(p.view_dimension);
                entry.storageTexture.format = static_cast<wgpu::TextureFormat>(p.storage_format);
                break;
            case 3:  // SAMPLER
                entry.sampler.type = static_cast<wgpu::SamplerBindingType>(p.sampler_type);
                break;
        }
    }

    const wgpu::Device& device = sharedContext->device();

    wgpu::BindGroupLayoutDescriptor bindGroupLayoutDesc;
    bindGroupLayoutDesc.entryCount = bindGroupLayoutEntries.size();
    bindGroupLayoutDesc.entries = bindGroupLayoutEntries.data();
    wgpu::BindGroupLayout bindGroupLayout = device.CreateBindGroupLayout(&bindGroupLayoutDesc);
    if (!bindGroupLayout) {
        return nullptr;
    }

    wgpu::PipelineLayoutDescriptor pipelineLayoutDesc;
    if (sharedContext->caps()->setBackendLabels()) {
        pipelineLayoutDesc.label = step->name();
    }
    pipelineLayoutDesc.bindGroupLayoutCount = 1;
    pipelineLayoutDesc.bindGroupLayouts = &bindGroupLayout;
    wgpu::PipelineLayout layout = device.CreatePipelineLayout(&pipelineLayoutDesc);
    if (!layout) {
        return nullptr;
    }

    wgpu::ComputePipelineDescriptor descriptor;
    descriptor.label = step->name();
    descriptor.compute.module = std::move(shaderModule);
    descriptor.compute.entryPoint = entryPointName.c_str();
    descriptor.layout = std::move(layout);

    std::optional<DawnErrorChecker> errorChecker;
    if (sharedContext->dawnCaps()->allowScopedErrorChecks()) {
        errorChecker.emplace(sharedContext);
    }
    wgpu::ComputePipeline pipeline = device.CreateComputePipeline(&descriptor);
    SkASSERT(pipeline);
    if (errorChecker.has_value() && errorChecker->popErrorScopes() != DawnErrorType::kNoError) {
        return nullptr;
    }

    return sk_sp<DawnComputePipeline>(
            new DawnComputePipeline(sharedContext, std::move(pipeline), std::move(bindGroupLayout)));
}

DawnComputePipeline::DawnComputePipeline(const SharedContext* sharedContext,
                                         wgpu::ComputePipeline pso,
                                         wgpu::BindGroupLayout groupLayout)
        : ComputePipeline(sharedContext)
        , fPipeline(std::move(pso))
        , fGroupLayout(std::move(groupLayout)) {}

void DawnComputePipeline::freeGpuData() {
    fPipeline = nullptr;
}

}  // namespace skgpu::graphite
