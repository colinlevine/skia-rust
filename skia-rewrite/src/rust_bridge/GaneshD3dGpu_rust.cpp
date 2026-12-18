/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-ganesh-d3d-gpu` (P6B.6: 11 Ganesh Direct3D 12 GPU execution files:
// GrD3DGpu, GrD3DCommandList, GrD3DCommandSignature, GrD3DDirectContext, GrD3DOpsRenderPass,
// GrD3DPipelineState, GrD3DPipelineStateBuilder, GrD3DPipelineStateDataManager,
// GrD3DRenderTarget, GrD3DResourceProvider, GrD3DSemaphore).

#include "include/core/SkColorSpace.h"
#include "include/core/SkContext.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/d3d/GrD3DBackendContext.h"
#include "include/gpu/ganesh/d3d/GrD3DBackendSemaphore.h"
#include "include/gpu/ganesh/d3d/GrD3DDirectContext.h"
#include "include/gpu/ganesh/d3d/GrD3DTypes.h"
#include "include/private/SkTemplates.h"
#include "src/core/SkAutoLocaleSetter.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkContextPriv.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkRectMemcpy.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/KeyBuilder.h"
#include "src/gpu/SkSLToBackend.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrContextThreadSafeProxyPriv.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrFragmentProcessor.h"
#include "src/gpu/ganesh/GrGeometryProcessor.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrOpFlushState.h"
#include "src/gpu/ganesh/GrPersistentCacheUtils.h"
#include "src/gpu/ganesh/GrProgramDesc.h"
#include "src/gpu/ganesh/GrProgramInfo.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrScissorState.h"
#include "src/gpu/ganesh/GrShaderCaps.h"
#include "src/gpu/ganesh/GrStencilSettings.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrThreadSafePipelineBuilder.h"
#include "src/gpu/ganesh/GrXferProcessor.h"
#include "src/gpu/ganesh/SkGaneshGPUContextAdapter.h"
#include "src/gpu/ganesh/d3d/GrD3DAMDMemoryAllocator.h"
#include "src/gpu/ganesh/d3d/GrD3DAttachment.h"
#include "src/gpu/ganesh/d3d/GrD3DBackendSurfacePriv.h"
#include "src/gpu/ganesh/d3d/GrD3DBuffer.h"
#include "src/gpu/ganesh/d3d/GrD3DCaps.h"
#include "src/gpu/ganesh/d3d/GrD3DCommandList.h"
#include "src/gpu/ganesh/d3d/GrD3DCommandSignature.h"
#include "src/gpu/ganesh/d3d/GrD3DGpu.h"
#include "src/gpu/ganesh/d3d/GrD3DOpsRenderPass.h"
#include "src/gpu/ganesh/d3d/GrD3DPipeline.h"
#include "src/gpu/ganesh/d3d/GrD3DPipelineState.h"
#include "src/gpu/ganesh/d3d/GrD3DPipelineStateBuilder.h"
#include "src/gpu/ganesh/d3d/GrD3DPipelineStateDataManager.h"
#include "src/gpu/ganesh/d3d/GrD3DRenderTarget.h"
#include "src/gpu/ganesh/d3d/GrD3DResourceProvider.h"
#include "src/gpu/ganesh/d3d/GrD3DRootSignature.h"
#include "src/gpu/ganesh/d3d/GrD3DSemaphore.h"
#include "src/gpu/ganesh/d3d/GrD3DTexture.h"
#include "src/gpu/ganesh/d3d/GrD3DTextureRenderTarget.h"
#include "src/gpu/ganesh/d3d/GrD3DTextureResource.h"
#include "src/gpu/ganesh/d3d/GrD3DUtil.h"
#include "src/gpu/ganesh/effects/GrTextureEffect.h"
#include "src/rust_bridge/gen/skia_rs_ganesh_d3d_gpu.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLProgramKind.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/sksl/codegen/SkSLNativeShader.h"
#include "src/utils/SkShaderUtils.h"

#include <d3dcompiler.h>
#if defined(GPU_TEST_UTILS)
#include <DXProgrammableCapture.h>
#endif

#include <algorithm>
#include <array>
#include <cstdint>
#include <cstring>
#include <limits>
#include <memory>
#include <mutex>
#include <string>
#include <tuple>
#include <unordered_map>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

// ============================================================================
// Compile-time ABI checks against Windows SDK D3D12/DXGI/D3DCompiler & Skia
// ============================================================================

static_assert(sizeof(D3D12_DRAW_ARGUMENTS) == 16);
static_assert(sizeof(D3D12_DRAW_INDEXED_ARGUMENTS) == 20);
static_assert(static_cast<uint32_t>(D3D12_INDIRECT_ARGUMENT_TYPE_DRAW) == 0);
static_assert(static_cast<uint32_t>(D3D12_INDIRECT_ARGUMENT_TYPE_DRAW_INDEXED) == 1);

static_assert(static_cast<uint32_t>(D3D12_RESOURCE_BARRIER_TYPE_TRANSITION) == 0);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_BARRIER_TYPE_ALIASING) == 1);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_BARRIER_TYPE_UAV) == 2);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_BARRIER_FLAG_NONE) == 0);

static_assert(static_cast<uint32_t>(D3D12_BLEND_ZERO) == 1);
static_assert(static_cast<uint32_t>(D3D12_BLEND_ONE) == 2);
static_assert(static_cast<uint32_t>(D3D12_BLEND_SRC_COLOR) == 3);
static_assert(static_cast<uint32_t>(D3D12_BLEND_INV_SRC_COLOR) == 4);
static_assert(static_cast<uint32_t>(D3D12_BLEND_SRC_ALPHA) == 5);
static_assert(static_cast<uint32_t>(D3D12_BLEND_INV_SRC_ALPHA) == 6);
static_assert(static_cast<uint32_t>(D3D12_BLEND_DEST_ALPHA) == 7);
static_assert(static_cast<uint32_t>(D3D12_BLEND_INV_DEST_ALPHA) == 8);
static_assert(static_cast<uint32_t>(D3D12_BLEND_DEST_COLOR) == 9);
static_assert(static_cast<uint32_t>(D3D12_BLEND_INV_DEST_COLOR) == 10);
static_assert(static_cast<uint32_t>(D3D12_BLEND_BLEND_FACTOR) == 14);
static_assert(static_cast<uint32_t>(D3D12_BLEND_INV_BLEND_FACTOR) == 15);
static_assert(static_cast<uint32_t>(D3D12_BLEND_SRC1_COLOR) == 16);
static_assert(static_cast<uint32_t>(D3D12_BLEND_INV_SRC1_COLOR) == 17);
static_assert(static_cast<uint32_t>(D3D12_BLEND_SRC1_ALPHA) == 18);
static_assert(static_cast<uint32_t>(D3D12_BLEND_INV_SRC1_ALPHA) == 19);

static_assert(static_cast<uint32_t>(D3D12_BLEND_OP_ADD) == 1);
static_assert(static_cast<uint32_t>(D3D12_BLEND_OP_SUBTRACT) == 2);
static_assert(static_cast<uint32_t>(D3D12_BLEND_OP_REV_SUBTRACT) == 3);
static_assert(static_cast<uint32_t>(D3D12_COLOR_WRITE_ENABLE_ALL) == 0xF);

static_assert(static_cast<uint32_t>(D3D12_FILL_MODE_WIREFRAME) == 2);
static_assert(static_cast<uint32_t>(D3D12_FILL_MODE_SOLID) == 3);
static_assert(static_cast<uint32_t>(D3D12_CULL_MODE_NONE) == 1);
static_assert(static_cast<uint32_t>(D3D12_CONSERVATIVE_RASTERIZATION_MODE_OFF) == 0);

static_assert(static_cast<uint32_t>(D3D12_STENCIL_OP_KEEP) == 1);
static_assert(static_cast<uint32_t>(D3D12_STENCIL_OP_ZERO) == 2);
static_assert(static_cast<uint32_t>(D3D12_STENCIL_OP_REPLACE) == 3);
static_assert(static_cast<uint32_t>(D3D12_STENCIL_OP_INCR_SAT) == 4);
static_assert(static_cast<uint32_t>(D3D12_STENCIL_OP_DECR_SAT) == 5);
static_assert(static_cast<uint32_t>(D3D12_STENCIL_OP_INVERT) == 6);
static_assert(static_cast<uint32_t>(D3D12_STENCIL_OP_INCR) == 7);
static_assert(static_cast<uint32_t>(D3D12_STENCIL_OP_DECR) == 8);

static_assert(static_cast<uint32_t>(D3D12_COMPARISON_FUNC_NEVER) == 1);
static_assert(static_cast<uint32_t>(D3D12_COMPARISON_FUNC_LESS) == 2);
static_assert(static_cast<uint32_t>(D3D12_COMPARISON_FUNC_EQUAL) == 3);
static_assert(static_cast<uint32_t>(D3D12_COMPARISON_FUNC_LESS_EQUAL) == 4);
static_assert(static_cast<uint32_t>(D3D12_COMPARISON_FUNC_GREATER) == 5);
static_assert(static_cast<uint32_t>(D3D12_COMPARISON_FUNC_NOT_EQUAL) == 6);
static_assert(static_cast<uint32_t>(D3D12_COMPARISON_FUNC_GREATER_EQUAL) == 7);
static_assert(static_cast<uint32_t>(D3D12_COMPARISON_FUNC_ALWAYS) == 8);

static_assert(static_cast<uint32_t>(D3D12_PRIMITIVE_TOPOLOGY_TYPE_POINT) == 1);
static_assert(static_cast<uint32_t>(D3D12_PRIMITIVE_TOPOLOGY_TYPE_LINE) == 2);
static_assert(static_cast<uint32_t>(D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE) == 3);
static_assert(static_cast<uint32_t>(D3D_PRIMITIVE_TOPOLOGY_POINTLIST) == 1);
static_assert(static_cast<uint32_t>(D3D_PRIMITIVE_TOPOLOGY_LINELIST) == 2);
static_assert(static_cast<uint32_t>(D3D_PRIMITIVE_TOPOLOGY_LINESTRIP) == 3);
static_assert(static_cast<uint32_t>(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST) == 4);
static_assert(static_cast<uint32_t>(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP) == 5);

static_assert(static_cast<uint32_t>(D3D12_TEXTURE_ADDRESS_MODE_WRAP) == 1);
static_assert(static_cast<uint32_t>(D3D12_TEXTURE_ADDRESS_MODE_MIRROR) == 2);
static_assert(static_cast<uint32_t>(D3D12_TEXTURE_ADDRESS_MODE_CLAMP) == 3);
static_assert(static_cast<uint32_t>(D3D12_TEXTURE_ADDRESS_MODE_BORDER) == 4);

static_assert(static_cast<uint32_t>(D3D12_FILTER_MIN_MAG_MIP_POINT) == 0x00);
static_assert(static_cast<uint32_t>(D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR) == 0x01);
static_assert(static_cast<uint32_t>(D3D12_FILTER_MIN_MAG_LINEAR_MIP_POINT) == 0x14);
static_assert(static_cast<uint32_t>(D3D12_FILTER_MIN_MAG_MIP_LINEAR) == 0x15);
static_assert(static_cast<uint32_t>(D3D12_FILTER_ANISOTROPIC) == 0x55);

static_assert(static_cast<uint32_t>(D3D12_TEXTURE_LAYOUT_64KB_STANDARD_SWIZZLE) == 3);
static_assert(static_cast<uint32_t>(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE) == 0x8);
static_assert(static_cast<uint32_t>(D3D12_CLEAR_FLAG_STENCIL) == 0x2);
static_assert(static_cast<uint32_t>(D3D12_RESOLVE_MODE_AVERAGE) == 3);
static_assert(D3DCOMPILE_DEBUG == (1u << 0));
static_assert(D3DCOMPILE_SKIP_OPTIMIZATION == (1u << 2));
static_assert(D3DCOMPILE_PACK_MATRIX_ROW_MAJOR == (1u << 3));

static_assert(static_cast<int>(GrPrimitiveType::kTriangles) == 0);
static_assert(static_cast<int>(GrPrimitiveType::kLineStrip) == 4);
static_assert(static_cast<int>(kGrVertexAttribTypeCount) == 26);
static_assert(static_cast<int>(GrLoadOp::kLoad) == 0);
static_assert(static_cast<int>(GrLoadOp::kClear) == 1);
static_assert(static_cast<int>(GrLoadOp::kDiscard) == 2);
static_assert(static_cast<int>(SkSL::ProgramKind::kFragment) == 0);
static_assert(static_cast<int>(SkSL::ProgramKind::kVertex) == 1);
static_assert(static_cast<int>(SkSL::ProgramKind::kCompute) == 2);
static_assert(static_cast<int>(GrD3DCommandList::SubmitResult::kNoWork) == 0);
static_assert(static_cast<int>(GrD3DCommandList::SubmitResult::kSuccess) == 1);
static_assert(static_cast<int>(GrD3DCommandList::SubmitResult::kFailure) == 2);

// ============================================================================
// Rust-owned state handle tables (keeps upstream C++ class layouts intact)
// ============================================================================

struct CmdListStateDeleter {
    void operator()(GaneshD3dGpuCommandListState* s) const {
        skia_rs_ganesh_d3d_gpu_cmdlist_state_destroy(s);
    }
};

struct SubmissionTrackerDeleter {
    void operator()(GaneshD3dGpuSubmissionTracker* t) const {
        skia_rs_ganesh_d3d_gpu_submission_tracker_destroy(t);
    }
};

class CmdListStateTable {
public:
    static CmdListStateTable& Instance() {
        static CmdListStateTable table;
        return table;
    }

    GaneshD3dGpuCommandListState* createOrReset(const GrD3DCommandList* key,
                                                bool resolveSubregionSupported) {
        std::lock_guard<std::mutex> lock(fMutex);
        auto it = fMap.find(key);
        if (it != fMap.end()) {
            skia_rs_ganesh_d3d_gpu_cmdlist_reset(it->second.get());
            return it->second.get();
        }
        auto ptr = std::unique_ptr<GaneshD3dGpuCommandListState, CmdListStateDeleter>(
                skia_rs_ganesh_d3d_gpu_cmdlist_state_create(resolveSubregionSupported));
        auto* raw = ptr.get();
        fMap.emplace(key, std::move(ptr));
        return raw;
    }

    GaneshD3dGpuCommandListState* getOrCreate(const GrD3DCommandList* key) {
        std::lock_guard<std::mutex> lock(fMutex);
        auto it = fMap.find(key);
        if (it != fMap.end()) {
            return it->second.get();
        }
        auto ptr = std::unique_ptr<GaneshD3dGpuCommandListState, CmdListStateDeleter>(
                skia_rs_ganesh_d3d_gpu_cmdlist_state_create(false));
        auto* raw = ptr.get();
        fMap.emplace(key, std::move(ptr));
        return raw;
    }

    void remove(const GrD3DCommandList* key) {
        std::lock_guard<std::mutex> lock(fMutex);
        fMap.erase(key);
    }

private:
    std::mutex fMutex;
    std::unordered_map<const GrD3DCommandList*,
                       std::unique_ptr<GaneshD3dGpuCommandListState, CmdListStateDeleter>>
            fMap;
};

class GpuSubmissionTable {
public:
    static GpuSubmissionTable& Instance() {
        static GpuSubmissionTable table;
        return table;
    }

    GaneshD3dGpuSubmissionTracker* create(const GrD3DGpu* key) {
        std::lock_guard<std::mutex> lock(fMutex);
        auto ptr = std::unique_ptr<GaneshD3dGpuSubmissionTracker, SubmissionTrackerDeleter>(
                skia_rs_ganesh_d3d_gpu_submission_tracker_create());
        auto* raw = ptr.get();
        fMap[key] = std::move(ptr);
        return raw;
    }

    GaneshD3dGpuSubmissionTracker* get(const GrD3DGpu* key) {
        std::lock_guard<std::mutex> lock(fMutex);
        auto it = fMap.find(key);
        return (it != fMap.end()) ? it->second.get() : nullptr;
    }

    void remove(const GrD3DGpu* key) {
        std::lock_guard<std::mutex> lock(fMutex);
        fMap.erase(key);
    }

private:
    std::mutex fMutex;
    std::unordered_map<const GrD3DGpu*,
                       std::unique_ptr<GaneshD3dGpuSubmissionTracker, SubmissionTrackerDeleter>>
            fMap;
};

// ============================================================================
// Small C++ <-> FFI conversion helpers
// ============================================================================

inline std::wstring wstring_from_gpu_utf16(GaneshD3dGpuUtf16Buf buf) {
    std::wstring out;
    if (buf.ptr && buf.len > 0) {
        out.resize(buf.len);
        for (size_t i = 0; i < buf.len; ++i) {
            out[i] = static_cast<wchar_t>(buf.ptr[i]);
        }
    }
    skia_rs_ganesh_d3d_gpu_free_utf16(buf);
    return out;
}

inline GaneshD3dGpuIRect to_ffi_irect(const SkIRect& r) {
    return GaneshD3dGpuIRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline D3D12_RECT to_d3d_rect(const GaneshD3dGpuIRect& r) {
    D3D12_RECT out;
    out.left = r.left;
    out.top = r.top;
    out.right = r.right;
    out.bottom = r.bottom;
    return out;
}

inline D3D12_RESOURCE_DESC resource_desc_from_gpu_plan(const GaneshD3dGpuTextureDescPlan& plan) {
    D3D12_RESOURCE_DESC desc = {};
    desc.Dimension = static_cast<D3D12_RESOURCE_DIMENSION>(plan.dimension);
    desc.Alignment = plan.alignment;
    desc.Width = plan.width;
    desc.Height = plan.height;
    desc.DepthOrArraySize = plan.depth_or_array_size;
    desc.MipLevels = plan.mip_levels;
    desc.Format = static_cast<DXGI_FORMAT>(plan.format);
    desc.SampleDesc.Count = plan.sample_count;
    desc.SampleDesc.Quality = plan.sample_quality;
    desc.Layout = static_cast<D3D12_TEXTURE_LAYOUT>(plan.layout);
    desc.Flags = static_cast<D3D12_RESOURCE_FLAGS>(plan.flags);
    return desc;
}

inline D3D12_RESOURCE_BARRIER to_d3d_barrier(const GaneshD3dGpuPendingBarrier& b) {
    D3D12_RESOURCE_BARRIER out = {};
    out.Type = static_cast<D3D12_RESOURCE_BARRIER_TYPE>(b.barrier_type);
    out.Flags = static_cast<D3D12_RESOURCE_BARRIER_FLAGS>(b.flags);
    switch (out.Type) {
        case D3D12_RESOURCE_BARRIER_TYPE_TRANSITION:
            out.Transition.pResource = reinterpret_cast<ID3D12Resource*>(b.resource_ptr);
            out.Transition.Subresource = b.subresource;
            out.Transition.StateBefore = static_cast<D3D12_RESOURCE_STATES>(b.state_before);
            out.Transition.StateAfter = static_cast<D3D12_RESOURCE_STATES>(b.state_after);
            break;
        case D3D12_RESOURCE_BARRIER_TYPE_UAV:
            out.UAV.pResource = reinterpret_cast<ID3D12Resource*>(b.resource_ptr);
            break;
        case D3D12_RESOURCE_BARRIER_TYPE_ALIASING:
            out.Aliasing.pResourceBefore = reinterpret_cast<ID3D12Resource*>(b.resource_ptr);
            out.Aliasing.pResourceAfter = reinterpret_cast<ID3D12Resource*>(b.resource_after_ptr);
            break;
    }
    return out;
}

static gr_cp<ID3DBlob> compile_hlsl_shader(GrD3DGpu* gpu,
                                           const char* hlslData,
                                           size_t hlslLen,
                                           SkSL::ProgramKind kind) {
    TRACE_EVENT0("skia.shaders", "driver_compile_shader");
#ifdef SK_DEBUG
    constexpr bool kIsDebug = true;
#else
    constexpr bool kIsDebug = false;
#endif
    GaneshD3dGpuHlslCompilePlan plan =
            skia_rs_ganesh_d3d_gpu_plan_hlsl_compile(static_cast<int8_t>(kind), kIsDebug);
    SkASSERT(plan.is_valid);

    gr_cp<ID3DBlob> shader;
    gr_cp<ID3DBlob> errors;
    HRESULT hr = D3DCompile(hlslData, hlslLen, nullptr, nullptr, nullptr, plan.entry_point,
                            plan.target_profile, plan.compile_flags, 0, &shader, &errors);
    if (!SUCCEEDED(hr)) {
        const char* errMsg = errors ? reinterpret_cast<const char*>(errors->GetBufferPointer())
                                    : "D3DCompile failed";
        gpu->getContext()->priv().getShaderErrorHandler()->compileError(hlslData, errMsg);
        return gr_cp<ID3DBlob>();
    }
    return shader;
}

static gr_cp<ID3D12PipelineState> create_graphics_pipeline_state(
        GrD3DGpu* gpu,
        const GrProgramInfo& programInfo,
        const sk_sp<GrD3DRootSignature>& rootSig,
        gr_cp<ID3DBlob> vertexShader,
        gr_cp<ID3DBlob> pixelShader,
        DXGI_FORMAT renderTargetFormat,
        DXGI_FORMAT depthStencilFormat,
        unsigned int sampleQualityPattern) {
    D3D12_GRAPHICS_PIPELINE_STATE_DESC psoDesc = {};
    psoDesc.pRootSignature = rootSig->rootSignature();
    psoDesc.VS = {reinterpret_cast<UINT8*>(vertexShader->GetBufferPointer()),
                  vertexShader->GetBufferSize()};
    psoDesc.PS = {reinterpret_cast<UINT8*>(pixelShader->GetBufferPointer()),
                  pixelShader->GetBufferSize()};
    psoDesc.StreamOutput = {nullptr, 0, nullptr, 0, 0};

    // Blend state via Rust
    const skgpu::BlendInfo& blendInfo = programInfo.pipeline().getXferProcessor().getBlendInfo();
    GaneshD3dGpuBlendDescPlan blendPlan = skia_rs_ganesh_d3d_gpu_build_blend_desc(
            static_cast<uint8_t>(blendInfo.fEquation),
            static_cast<uint8_t>(blendInfo.fSrcBlend),
            static_cast<uint8_t>(blendInfo.fDstBlend),
            blendInfo.fWritesColor);
    psoDesc.BlendState.AlphaToCoverageEnable = blendPlan.alpha_to_coverage_enable;
    psoDesc.BlendState.IndependentBlendEnable = blendPlan.independent_blend_enable;
    auto& rtBlend = psoDesc.BlendState.RenderTarget[0];
    rtBlend.BlendEnable = blendPlan.blend_enable;
    if (blendPlan.blend_enable) {
        rtBlend.SrcBlend = static_cast<D3D12_BLEND>(blendPlan.src_blend);
        rtBlend.DestBlend = static_cast<D3D12_BLEND>(blendPlan.dest_blend);
        rtBlend.BlendOp = static_cast<D3D12_BLEND_OP>(blendPlan.blend_op);
        rtBlend.SrcBlendAlpha = static_cast<D3D12_BLEND>(blendPlan.src_blend_alpha);
        rtBlend.DestBlendAlpha = static_cast<D3D12_BLEND>(blendPlan.dest_blend_alpha);
        rtBlend.BlendOpAlpha = static_cast<D3D12_BLEND_OP>(blendPlan.blend_op_alpha);
    }
    rtBlend.RenderTargetWriteMask = blendPlan.render_target_write_mask;

    // Rasterizer state via Rust
    GaneshD3dGpuRasterizerDescPlan rastPlan = skia_rs_ganesh_d3d_gpu_build_rasterizer_desc(
            gpu->caps()->wireframeMode(),
            programInfo.pipeline().isWireframe(),
            programInfo.numSamples() > 1);
    psoDesc.RasterizerState.FillMode = static_cast<D3D12_FILL_MODE>(rastPlan.fill_mode);
    psoDesc.RasterizerState.CullMode = static_cast<D3D12_CULL_MODE>(rastPlan.cull_mode);
    psoDesc.RasterizerState.FrontCounterClockwise = rastPlan.front_counter_clockwise;
    psoDesc.RasterizerState.DepthBias = rastPlan.depth_bias;
    psoDesc.RasterizerState.DepthBiasClamp = rastPlan.depth_bias_clamp;
    psoDesc.RasterizerState.SlopeScaledDepthBias = rastPlan.slope_scaled_depth_bias;
    psoDesc.RasterizerState.DepthClipEnable = rastPlan.depth_clip_enable;
    psoDesc.RasterizerState.MultisampleEnable = rastPlan.multisample_enable;
    psoDesc.RasterizerState.AntialiasedLineEnable = rastPlan.antialiased_line_enable;
    psoDesc.RasterizerState.ForcedSampleCount = rastPlan.forced_sample_count;
    psoDesc.RasterizerState.ConservativeRaster =
            static_cast<D3D12_CONSERVATIVE_RASTERIZATION_MODE>(rastPlan.conservative_raster);

    // Depth-stencil state via Rust
    GrStencilSettings stencilSettings = programInfo.nonGLStencilSettings();
    GrSurfaceOrigin origin = programInfo.origin();
    GaneshD3dGpuStencilFaceInput frontFaceInput = {};
    GaneshD3dGpuStencilFaceInput backFaceInput = {};
    const bool stencilDisabled = stencilSettings.isDisabled();
    const bool twoSided = !stencilDisabled && stencilSettings.isTwoSided();
    if (!stencilDisabled) {
        if (twoSided) {
            const auto& frontFace = stencilSettings.postOriginCCWFace(origin);
            const auto& backFace = stencilSettings.postOriginCWFace(origin);
            SkASSERT(frontFace.fTestMask == backFace.fTestMask);
            SkASSERT(frontFace.fWriteMask == backFace.fWriteMask);
            frontFaceInput = {static_cast<uint8_t>(frontFace.fTestMask),
                              static_cast<uint8_t>(frontFace.fWriteMask),
                              static_cast<uint8_t>(frontFace.fFailOp),
                              static_cast<uint8_t>(frontFace.fPassOp),
                              static_cast<uint16_t>(frontFace.fTest)};
            backFaceInput = {static_cast<uint8_t>(backFace.fTestMask),
                             static_cast<uint8_t>(backFace.fWriteMask),
                             static_cast<uint8_t>(backFace.fFailOp),
                             static_cast<uint8_t>(backFace.fPassOp),
                             static_cast<uint16_t>(backFace.fTest)};
        } else {
            const auto& single = stencilSettings.singleSidedFace();
            frontFaceInput = {static_cast<uint8_t>(single.fTestMask),
                              static_cast<uint8_t>(single.fWriteMask),
                              static_cast<uint8_t>(single.fFailOp),
                              static_cast<uint8_t>(single.fPassOp),
                              static_cast<uint16_t>(single.fTest)};
        }
    }
    GaneshD3dGpuDepthStencilDescPlan dsPlan = skia_rs_ganesh_d3d_gpu_build_depth_stencil_desc(
            stencilDisabled, twoSided, frontFaceInput, backFaceInput);
    psoDesc.DepthStencilState.DepthEnable = dsPlan.depth_enable;
    psoDesc.DepthStencilState.DepthWriteMask =
            static_cast<D3D12_DEPTH_WRITE_MASK>(dsPlan.depth_write_mask);
    psoDesc.DepthStencilState.DepthFunc = static_cast<D3D12_COMPARISON_FUNC>(dsPlan.depth_func);
    psoDesc.DepthStencilState.StencilEnable = dsPlan.stencil_enable;
    if (dsPlan.stencil_enable) {
        psoDesc.DepthStencilState.StencilReadMask = dsPlan.stencil_read_mask;
        psoDesc.DepthStencilState.StencilWriteMask = dsPlan.stencil_write_mask;
        psoDesc.DepthStencilState.FrontFace.StencilFailOp =
                static_cast<D3D12_STENCIL_OP>(dsPlan.front_face.stencil_fail_op);
        psoDesc.DepthStencilState.FrontFace.StencilDepthFailOp =
                static_cast<D3D12_STENCIL_OP>(dsPlan.front_face.stencil_depth_fail_op);
        psoDesc.DepthStencilState.FrontFace.StencilPassOp =
                static_cast<D3D12_STENCIL_OP>(dsPlan.front_face.stencil_pass_op);
        psoDesc.DepthStencilState.FrontFace.StencilFunc =
                static_cast<D3D12_COMPARISON_FUNC>(dsPlan.front_face.stencil_func);
        psoDesc.DepthStencilState.BackFace.StencilFailOp =
                static_cast<D3D12_STENCIL_OP>(dsPlan.back_face.stencil_fail_op);
        psoDesc.DepthStencilState.BackFace.StencilDepthFailOp =
                static_cast<D3D12_STENCIL_OP>(dsPlan.back_face.stencil_depth_fail_op);
        psoDesc.DepthStencilState.BackFace.StencilPassOp =
                static_cast<D3D12_STENCIL_OP>(dsPlan.back_face.stencil_pass_op);
        psoDesc.DepthStencilState.BackFace.StencilFunc =
                static_cast<D3D12_COMPARISON_FUNC>(dsPlan.back_face.stencil_func);
    }

    // Vertex input layout via Rust
    const GrGeometryProcessor& geomProc = programInfo.geomProc();
    unsigned int totalAttributeCnt =
            geomProc.numVertexAttributes() + geomProc.numInstanceAttributes();
    AutoSTArray<4, GaneshD3dGpuVertexAttribInput> attribInputs(totalAttributeCnt);
    unsigned int idx = 0;
    for (auto attrib : geomProc.vertexAttributes()) {
        attribInputs[idx++] = {static_cast<int32_t>(attrib.cpuType()),
                               SkToU32(*attrib.offset()),
                               false};
    }
    for (auto attrib : geomProc.instanceAttributes()) {
        attribInputs[idx++] = {static_cast<int32_t>(attrib.cpuType()),
                               SkToU32(*attrib.offset()),
                               true};
    }

    AutoSTArray<4, GaneshD3dGpuInputElementSpec> elemSpecs(totalAttributeCnt);
    AutoSTArray<4, D3D12_INPUT_ELEMENT_DESC> inputElements(totalAttributeCnt);
    if (totalAttributeCnt > 0) {
        size_t built = skia_rs_ganesh_d3d_gpu_build_vertex_input_layout(
                attribInputs.get(), totalAttributeCnt, elemSpecs.get());
        SkASSERT(built == totalAttributeCnt);
        for (unsigned int i = 0; i < totalAttributeCnt; ++i) {
            inputElements[i] = {
                    "TEXCOORD",
                    elemSpecs[i].semantic_index,
                    static_cast<DXGI_FORMAT>(elemSpecs[i].format),
                    elemSpecs[i].input_slot,
                    elemSpecs[i].aligned_byte_offset,
                    static_cast<D3D12_INPUT_CLASSIFICATION>(elemSpecs[i].input_slot_class),
                    elemSpecs[i].instance_data_step_rate,
            };
        }
    }
    psoDesc.InputLayout = {inputElements.get(), totalAttributeCnt};

    // Remaining PSO metadata via Rust
    GaneshD3dGpuGraphicsPsoMetaPlan meta = skia_rs_ganesh_d3d_gpu_plan_graphics_pso_meta(
            static_cast<uint8_t>(programInfo.primitiveType()),
            static_cast<uint32_t>(renderTargetFormat),
            static_cast<uint32_t>(depthStencilFormat),
            programInfo.numSamples(),
            sampleQualityPattern);
    psoDesc.SampleMask = meta.sample_mask;
    psoDesc.IBStripCutValue =
            static_cast<D3D12_INDEX_BUFFER_STRIP_CUT_VALUE>(meta.ib_strip_cut_value);
    psoDesc.PrimitiveTopologyType =
            static_cast<D3D12_PRIMITIVE_TOPOLOGY_TYPE>(meta.primitive_topology_type);
    psoDesc.NumRenderTargets = meta.num_render_targets;
    psoDesc.RTVFormats[0] = static_cast<DXGI_FORMAT>(meta.rtv_format);
    psoDesc.DSVFormat = static_cast<DXGI_FORMAT>(meta.dsv_format);
    psoDesc.SampleDesc = {meta.sample_count, meta.sample_quality};
    psoDesc.NodeMask = meta.node_mask;
    psoDesc.CachedPSO = {nullptr, 0};
    psoDesc.Flags = static_cast<D3D12_PIPELINE_STATE_FLAGS>(meta.flags);

    gr_cp<ID3D12PipelineState> pipelineState;
    {
        TRACE_EVENT0("skia.shaders", "CreateGraphicsPipelineState");
        GR_D3D_CALL_ERRCHECK(
                gpu->device()->CreateGraphicsPipelineState(&psoDesc, IID_PPV_ARGS(&pipelineState)));
    }
    return pipelineState;
}

static int get_surface_sample_cnt(GrSurface* surf) {
    if (const GrRenderTarget* rt = surf->asRenderTarget()) {
        return rt->numSamples();
    }
    return 0;
}

static void copy_compressed_data(char* mapPtr,
                                 DXGI_FORMAT dxgiFormat,
                                 D3D12_PLACED_SUBRESOURCE_FOOTPRINT* placedFootprints,
                                 UINT* numRows,
                                 UINT64* rowSizeInBytes,
                                 const void* compressedData,
                                 int numMipLevels) {
    SkASSERT(compressedData && numMipLevels);
    SkASSERT(GrDxgiFormatIsCompressed(dxgiFormat));
    SkASSERT(mapPtr);

    const char* src = static_cast<const char*>(compressedData);
    for (int currentMipLevel = 0; currentMipLevel < numMipLevels; currentMipLevel++) {
        char* dst = mapPtr + placedFootprints[currentMipLevel].Offset;
        SkRectMemcpy(dst,
                     placedFootprints[currentMipLevel].Footprint.RowPitch,
                     src,
                     rowSizeInBytes[currentMipLevel],
                     rowSizeInBytes[currentMipLevel],
                     numRows[currentMipLevel]);
        src += numRows[currentMipLevel] * rowSizeInBytes[currentMipLevel];
    }
}

static bool copy_color_data(const GrD3DCaps& caps,
                            char* mapPtr,
                            DXGI_FORMAT dxgiFormat,
                            SkISize dimensions,
                            D3D12_PLACED_SUBRESOURCE_FOOTPRINT* placedFootprints,
                            std::array<float, 4> color) {
    auto colorType = caps.getFormatColorType(dxgiFormat);
    if (colorType == GrColorType::kUnknown) {
        return false;
    }
    GrImageInfo ii(colorType, kUnpremul_SkAlphaType, nullptr, dimensions);
    return GrClearImage(ii, mapPtr, placedFootprints[0].Footprint.RowPitch, color);
}

static void update_sampled_texture_state(GrTexture* tex, GrRenderTarget* rt, GrD3DGpu* gpu) {
    SkASSERT(!tex->isProtected() || (rt->isProtected() && gpu->protectedContext()));
    GrD3DTexture* d3dTex = static_cast<GrD3DTexture*>(tex);
    SkASSERT(d3dTex);
    d3dTex->setResourceState(gpu, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
}

}  // namespace

// ============================================================================
// 1. GrD3DCommandSignature (`GrD3DCommandSignature.cpp`)
// ============================================================================

sk_sp<GrD3DCommandSignature> GrD3DCommandSignature::Make(GrD3DGpu* gpu,
                                                         ForIndexed forIndexed,
                                                         unsigned int slot) {
    GaneshD3dGpuCommandSignaturePlan plan =
            skia_rs_ganesh_d3d_gpu_plan_command_signature(forIndexed == ForIndexed::kYes, slot);

    D3D12_INDIRECT_ARGUMENT_DESC argumentDesc = {};
    argumentDesc.Type = static_cast<D3D12_INDIRECT_ARGUMENT_TYPE>(plan.argument_type);
    argumentDesc.VertexBuffer.Slot = plan.vertex_buffer_slot;

    D3D12_COMMAND_SIGNATURE_DESC commandSigDesc = {};
    commandSigDesc.ByteStride = plan.byte_stride;
    commandSigDesc.NumArgumentDescs = plan.num_argument_descs;
    commandSigDesc.pArgumentDescs = &argumentDesc;
    commandSigDesc.NodeMask = plan.node_mask;

    gr_cp<ID3D12CommandSignature> commandSig;
    HRESULT hr = gpu->device()->CreateCommandSignature(&commandSigDesc, nullptr,
                                                       IID_PPV_ARGS(&commandSig));
    if (!SUCCEEDED(hr)) {
        SkDebugf("Failed to create command signature.\n");
        return nullptr;
    }

    return sk_sp<GrD3DCommandSignature>(
            new GrD3DCommandSignature(std::move(commandSig), forIndexed, slot));
}

// ============================================================================
// 2. GrD3DDirectContext (`GrD3DDirectContext.cpp`)
// ============================================================================

namespace GrDirectContexts {

sk_sp<GrDirectContext> MakeD3D(const GrD3DBackendContext& backendContext) {
    GrContextOptions defaultOptions;
    return GrDirectContexts::MakeD3D(backendContext, defaultOptions);
}

sk_sp<GrDirectContext> MakeD3D(const GrD3DBackendContext& backendContext,
                               const GrContextOptions& options) {
    auto direct = GrDirectContextPriv::Make(
            GrBackendApi::kDirect3D,
            options,
            GrContextThreadSafeProxyPriv::Make(GrBackendApi::kDirect3D, options));

    GrDirectContextPriv::SetGpu(direct, GrD3DGpu::Make(backendContext, options, direct.get()));
    if (!GrDirectContextPriv::Init(direct)) {
        return nullptr;
    }

    return direct;
}

}  // namespace GrDirectContexts

namespace SkContexts {

std::unique_ptr<SkContext> MakeGanesh(const GrD3DBackendContext& backendContext,
                                      const SkContextOptions& contextOptions,
                                      const GrContextOptions& grOptions) {
    auto direct = GrDirectContexts::MakeD3D(backendContext, grOptions);
    if (!direct) {
        return nullptr;
    }
    return SkContextCtorAccessor::MakeContext(
            contextOptions, std::make_unique<SkGaneshGPUContextAdapter>(std::move(direct)));
}

}  // namespace SkContexts

// ============================================================================
// 3. GrD3DSemaphore (`GrD3DSemaphore.cpp`)
// ============================================================================

std::unique_ptr<GrD3DSemaphore> GrD3DSemaphore::Make(GrD3DGpu* gpu) {
    GaneshD3dGpuSemaphorePlan plan = skia_rs_ganesh_d3d_gpu_plan_semaphore_create();
    GrD3DFenceInfo fenceInfo;
    gpu->device()->CreateFence(plan.initial_fence_value,
                               static_cast<D3D12_FENCE_FLAGS>(plan.fence_flags),
                               IID_PPV_ARGS(&fenceInfo.fFence));
    fenceInfo.fValue = plan.signal_value;

    return std::unique_ptr<GrD3DSemaphore>(new GrD3DSemaphore(fenceInfo));
}

std::unique_ptr<GrD3DSemaphore> GrD3DSemaphore::MakeWrapped(const GrD3DFenceInfo& fenceInfo) {
    return std::unique_ptr<GrD3DSemaphore>(new GrD3DSemaphore(fenceInfo));
}

GrD3DSemaphore::GrD3DSemaphore(const GrD3DFenceInfo& fenceInfo) : fFenceInfo(fenceInfo) {}

GrBackendSemaphore GrD3DSemaphore::backendSemaphore() const {
    return GrBackendSemaphores::MakeD3D(fFenceInfo);
}

// ============================================================================
// 4. GrD3DPipelineStateDataManager (`GrD3DPipelineStateDataManager.cpp`)
// ============================================================================

GrD3DPipelineStateDataManager::GrD3DPipelineStateDataManager(const UniformInfoArray& uniforms,
                                                             uint32_t uniformSize)
        : INHERITED(uniforms.count(), uniformSize), fConstantBufferAddress(0) {
    int i = 0;
    for (const auto& uniformInfo : uniforms.items()) {
        Uniform& uniform = fUniforms[i];
        SkASSERT(GrShaderVar::kNonArray == uniformInfo.fVariable.getArrayCount() ||
                 uniformInfo.fVariable.getArrayCount() > 0);
        SkDEBUGCODE(
            uniform.fArrayCount = uniformInfo.fVariable.getArrayCount();
            uniform.setType(uniformInfo.fVariable.getType());
        )
        uniform.fOffset = uniformInfo.fUBOOffset;
        ++i;
    }
}

D3D12_GPU_VIRTUAL_ADDRESS GrD3DPipelineStateDataManager::uploadConstants(GrD3DGpu* gpu) {
    GaneshD3dGpuConstantUploadPlan plan = skia_rs_ganesh_d3d_gpu_plan_constant_upload(
            fUniformsDirty, fUniformSize, fConstantBufferAddress);
    if (plan.needs_upload) {
        fConstantBufferAddress =
                gpu->resourceProvider().uploadConstantData(fUniformData.get(), fUniformSize);
        fUniformsDirty = false;
    }
    return fConstantBufferAddress;
}

// ============================================================================
// 5. GrD3DPipelineState (`GrD3DPipelineState.cpp`)
// ============================================================================

GrD3DPipelineState::GrD3DPipelineState(
        sk_sp<GrD3DPipeline> pipeline,
        sk_sp<GrD3DRootSignature> rootSignature,
        const GrGLSLBuiltinUniformHandles& builtinUniformHandles,
        const UniformInfoArray& uniforms,
        uint32_t uniformSize,
        uint32_t numSamplers,
        std::unique_ptr<GrGeometryProcessor::ProgramImpl> gpImpl,
        std::unique_ptr<GrXferProcessor::ProgramImpl> xpImpl,
        std::vector<std::unique_ptr<GrFragmentProcessor::ProgramImpl>> fpImpls,
        size_t vertexStride,
        size_t instanceStride)
        : fPipeline(std::move(pipeline))
        , fRootSignature(std::move(rootSignature))
        , fBuiltinUniformHandles(builtinUniformHandles)
        , fGPImpl(std::move(gpImpl))
        , fXPImpl(std::move(xpImpl))
        , fFPImpls(std::move(fpImpls))
        , fDataManager(uniforms, uniformSize)
        , fNumSamplers(numSamplers)
        , fVertexStride(vertexStride)
        , fInstanceStride(instanceStride) {}

void GrD3DPipelineState::setAndBindConstants(GrD3DGpu* gpu,
                                             const GrRenderTarget* renderTarget,
                                             const GrProgramInfo& programInfo) {
    this->setRenderTargetState(renderTarget, programInfo.origin());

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

    D3D12_GPU_VIRTUAL_ADDRESS constantsAddress = fDataManager.uploadConstants(gpu);
    gpu->currentCommandList()->setGraphicsRootConstantBufferView(
            static_cast<unsigned int>(GrD3DRootSignature::ParamIndex::kConstantBufferView),
            constantsAddress);
}

void GrD3DPipelineState::setRenderTargetState(const GrRenderTarget* rt, GrSurfaceOrigin origin) {
    SkISize dimensions = rt->dimensions();
    SkASSERT(fBuiltinUniformHandles.fRTAdjustmentUni.isValid());
    GaneshD3dGpuRtUniformsUpdate upd = skia_rs_ganesh_d3d_gpu_compute_rt_uniforms(
            fRenderTargetState.fRenderTargetSize.fWidth,
            fRenderTargetState.fRenderTargetSize.fHeight,
            static_cast<int32_t>(fRenderTargetState.fRenderTargetOrigin),
            dimensions.width(),
            dimensions.height(),
            static_cast<int32_t>(origin));
    if (upd.changed) {
        fRenderTargetState.fRenderTargetSize = dimensions;
        fRenderTargetState.fRenderTargetOrigin = origin;
        fDataManager.set4fv(fBuiltinUniformHandles.fRTAdjustmentUni, 1, upd.rt_adjust);
        if (fBuiltinUniformHandles.fRTFlipUni.isValid()) {
            fDataManager.set2fv(fBuiltinUniformHandles.fRTFlipUni, 1, upd.rt_flip);
        }
    }
}

void GrD3DPipelineState::setAndBindTextures(GrD3DGpu* gpu,
                                            const GrGeometryProcessor& geomProc,
                                            const GrSurfaceProxy* const geomProcTextures[],
                                            const GrPipeline& pipeline) {
    SkASSERT(geomProcTextures || !geomProc.numTextureSamplers());

    std::vector<D3D12_CPU_DESCRIPTOR_HANDLE> shaderResourceViews(fNumSamplers);
    std::vector<D3D12_CPU_DESCRIPTOR_HANDLE> samplers(fNumSamplers);
    unsigned int currTextureBinding = 0;

    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        SkASSERT(geomProcTextures[i]->asTextureProxy());
        const auto& sampler = geomProc.textureSampler(i);
        auto texture = static_cast<GrD3DTexture*>(geomProcTextures[i]->peekTexture());
        shaderResourceViews[currTextureBinding] = texture->shaderResourceView();
        samplers[currTextureBinding++] =
                gpu->resourceProvider().findOrCreateCompatibleSampler(sampler.samplerState());
        gpu->currentCommandList()->addSampledTextureRef(texture);
    }

    if (GrTexture* dstTexture = pipeline.peekDstTexture()) {
        auto texture = static_cast<GrD3DTexture*>(dstTexture);
        shaderResourceViews[currTextureBinding] = texture->shaderResourceView();
        samplers[currTextureBinding++] = gpu->resourceProvider().findOrCreateCompatibleSampler(
                GrSamplerState::Filter::kNearest);
        gpu->currentCommandList()->addSampledTextureRef(texture);
    }

    pipeline.visitTextureEffects([&](const GrTextureEffect& te) {
        GrSamplerState samplerState = te.samplerState();
        auto* texture = static_cast<GrD3DTexture*>(te.texture());
        shaderResourceViews[currTextureBinding] = texture->shaderResourceView();
        samplers[currTextureBinding++] =
                gpu->resourceProvider().findOrCreateCompatibleSampler(samplerState);
        gpu->currentCommandList()->addSampledTextureRef(texture);
    });

    SkASSERT(fNumSamplers == currTextureBinding);

    if (fNumSamplers > 0) {
        sk_sp<GrD3DDescriptorTable> srvTable =
                gpu->resourceProvider().findOrCreateShaderViewTable(shaderResourceViews);
        sk_sp<GrD3DDescriptorTable> samplerTable =
                gpu->resourceProvider().findOrCreateSamplerTable(samplers);
        gpu->currentCommandList()->setDescriptorHeaps(srvTable->heap(), samplerTable->heap());

        gpu->currentCommandList()->setGraphicsRootDescriptorTable(
                static_cast<unsigned int>(
                        GrD3DRootSignature::ParamIndex::kShaderViewDescriptorTable),
                srvTable->baseGpuDescriptor());
        gpu->currentCommandList()->setGraphicsRootDescriptorTable(
                static_cast<unsigned int>(GrD3DRootSignature::ParamIndex::kSamplerDescriptorTable),
                samplerTable->baseGpuDescriptor());
    }
}

void GrD3DPipelineState::bindBuffers(GrD3DGpu* gpu,
                                     sk_sp<const GrBuffer> indexBuffer,
                                     sk_sp<const GrBuffer> instanceBuffer,
                                     sk_sp<const GrBuffer> vertexBuffer,
                                     GrD3DDirectCommandList* commandList) {
    if (vertexBuffer) {
        auto* d3dVertexBuffer = static_cast<const GrD3DBuffer*>(vertexBuffer.get());
        SkASSERT(!d3dVertexBuffer->isCpuBuffer());
        SkASSERT(!d3dVertexBuffer->isMapped());
        const_cast<GrD3DBuffer*>(d3dVertexBuffer)
                ->setResourceState(gpu, D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER);
    }
    if (instanceBuffer) {
        auto* d3dInstanceBuffer = static_cast<const GrD3DBuffer*>(instanceBuffer.get());
        SkASSERT(!d3dInstanceBuffer->isCpuBuffer());
        SkASSERT(!d3dInstanceBuffer->isMapped());
        const_cast<GrD3DBuffer*>(d3dInstanceBuffer)
                ->setResourceState(gpu, D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER);
    }
    commandList->setVertexBuffers(0, std::move(vertexBuffer), fVertexStride,
                                  std::move(instanceBuffer), fInstanceStride);

    if (auto* d3dIndexBuffer = static_cast<const GrD3DBuffer*>(indexBuffer.get())) {
        SkASSERT(!d3dIndexBuffer->isCpuBuffer());
        SkASSERT(!d3dIndexBuffer->isMapped());
        const_cast<GrD3DBuffer*>(d3dIndexBuffer)
                ->setResourceState(gpu, D3D12_RESOURCE_STATE_INDEX_BUFFER);
        commandList->setIndexBuffer(std::move(indexBuffer));
    }
}

// ============================================================================
// 6. GrD3DPipelineStateBuilder (`GrD3DPipelineStateBuilder.cpp`)
// ============================================================================

std::unique_ptr<GrD3DPipelineState> GrD3DPipelineStateBuilder::MakePipelineState(
        GrD3DGpu* gpu,
        GrD3DRenderTarget* renderTarget,
        const GrProgramDesc& desc,
        const GrProgramInfo& programInfo) {
    SkAutoLocaleSetter als("C");
    GrD3DPipelineStateBuilder builder(gpu, renderTarget, desc, programInfo);
    if (!builder.emitAndInstallProcs()) {
        return nullptr;
    }
    return builder.finalize();
}

GrD3DPipelineStateBuilder::GrD3DPipelineStateBuilder(GrD3DGpu* gpu,
                                                     GrD3DRenderTarget* renderTarget,
                                                     const GrProgramDesc& desc,
                                                     const GrProgramInfo& programInfo)
        : INHERITED(desc, programInfo)
        , fGpu(gpu)
        , fVaryingHandler(this)
        , fUniformHandler(this)
        , fRenderTarget(renderTarget) {}

const GrCaps* GrD3DPipelineStateBuilder::caps() const {
    return fGpu->caps();
}

void GrD3DPipelineStateBuilder::finalizeFragmentSecondaryColor(GrShaderVar& outputColor) {
    outputColor.addLayoutQualifier(skia_rs_ganesh_d3d_gpu_secondary_color_qualifier());
}

bool GrD3DPipelineStateBuilder::loadHLSLFromCache(SkReadBuffer* reader, gr_cp<ID3DBlob> shaders[]) {
    SkSL::NativeShader hlsl[kGrShaderTypeCount];
    SkSL::Program::Interface intfs[kGrShaderTypeCount];

    if (!GrPersistentCacheUtils::UnpackCachedShaders(
                reader, hlsl, /*areShadersBinary=*/false, intfs, kGrShaderTypeCount)) {
        return false;
    }

    auto compile = [&](SkSL::ProgramKind kind, GrShaderType shaderType) {
        if (intfs[shaderType].fRTFlipUniform != SkSL::Program::Interface::kRTFlip_None) {
            this->addRTFlipUniform(SKSL_RTFLIP_NAME);
        }
        shaders[shaderType] = compile_hlsl_shader(
                fGpu, hlsl[shaderType].fText.c_str(), hlsl[shaderType].fText.length(), kind);
        return shaders[shaderType].get();
    };

    return compile(SkSL::ProgramKind::kVertex, kVertex_GrShaderType) &&
           compile(SkSL::ProgramKind::kFragment, kFragment_GrShaderType);
}

gr_cp<ID3DBlob> GrD3DPipelineStateBuilder::compileD3DProgram(
        SkSL::ProgramKind kind,
        const std::string& sksl,
        const SkSL::ProgramSettings& settings,
        SkSL::Program::Interface* outInterface,
        SkSL::NativeShader* outHLSL) {
    if (!skgpu::SkSLToHLSL(this->caps()->shaderCaps(),
                           sksl,
                           kind,
                           settings,
                           outHLSL,
                           outInterface,
                           fGpu->getContext()->priv().getShaderErrorHandler())) {
        return gr_cp<ID3DBlob>();
    }

    if (outInterface->fRTFlipUniform != SkSL::Program::Interface::kRTFlip_None) {
        this->addRTFlipUniform(SKSL_RTFLIP_NAME);
    }

    return compile_hlsl_shader(fGpu, outHLSL->fText.c_str(), outHLSL->fText.length(), kind);
}

std::unique_ptr<GrD3DPipelineState> GrD3DPipelineStateBuilder::finalize() {
    TRACE_EVENT0("skia.shaders", TRACE_FUNC);

    this->finalizeShaders();

    SkSL::ProgramSettings settings;
    settings.fSharpenTextures =
            this->gpu()->getContext()->priv().options().fSharpenMipmappedTextures;
    settings.fRTFlipOffset = fUniformHandler.getRTFlipOffset();
    settings.fRTFlipBinding = 0;
    settings.fRTFlipSet = 0;

    sk_sp<SkData> cached;
    SkReadBuffer reader;
    SkFourByteTag shaderType = 0;
    auto persistentCache = fGpu->getContext()->priv().getPersistentCache();
    if (persistentCache) {
        sk_sp<SkData> key =
                SkData::MakeWithoutCopy(this->desc().asKey(), this->desc().initialKeyLength());
        cached = persistentCache->load(*key);
        if (cached) {
            reader.setMemory(cached->data(), cached->size());
            shaderType = GrPersistentCacheUtils::GetType(&reader);
        }
    }

    const GrGeometryProcessor& geomProc = this->geometryProcessor();
    gr_cp<ID3DBlob> shaders[kGrShaderTypeCount];

    int32_t cacheLoadMode = skia_rs_ganesh_d3d_gpu_plan_shader_cache_load(shaderType);
    if (cacheLoadMode == 1 && this->loadHLSLFromCache(&reader, shaders)) {
        // Loaded and compiled cached HLSL.
    } else {
        SkSL::Program::Interface intfs[kGrShaderTypeCount];
        std::string* sksl[kGrShaderTypeCount] = {
                &fVS.fCompilerString,
                &fFS.fCompilerString,
        };
        SkSL::NativeShader cached_sksl[kGrShaderTypeCount];
        SkSL::NativeShader hlsl[kGrShaderTypeCount];

        if (cacheLoadMode == 2) {
            if (GrPersistentCacheUtils::UnpackCachedShaders(&reader,
                                                            cached_sksl,
                                                            /*areShadersBinary=*/false,
                                                            intfs,
                                                            kGrShaderTypeCount)) {
                for (int i = 0; i < kGrShaderTypeCount; ++i) {
                    sksl[i] = &cached_sksl[i].fText;
                }
            }
        }

        auto compile = [&](SkSL::ProgramKind kind, GrShaderType st) {
            shaders[st] = this->compileD3DProgram(kind, *sksl[st], settings, &intfs[st], &hlsl[st]);
            return shaders[st].get();
        };

        if (!compile(SkSL::ProgramKind::kVertex, kVertex_GrShaderType) ||
            !compile(SkSL::ProgramKind::kFragment, kFragment_GrShaderType)) {
            return nullptr;
        }

        if (persistentCache && !cached) {
            const bool cacheSkSL = fGpu->getContext()->priv().options().fShaderCacheStrategy ==
                                   GrContextOptions::ShaderCacheStrategy::kSkSL;
            if (cacheSkSL) {
                for (int i = 0; i < kGrShaderTypeCount; ++i) {
                    hlsl[i].fText = SkShaderUtils::PrettyPrint(*sksl[i]);
                }
            }
            sk_sp<SkData> key =
                    SkData::MakeWithoutCopy(this->desc().asKey(), this->desc().initialKeyLength());
            SkString description = GrProgramDesc::Describe(fProgramInfo, *this->caps());
            uint32_t storeTag = skia_rs_ganesh_d3d_gpu_select_shader_cache_store_tag(cacheSkSL);
            sk_sp<SkData> data = GrPersistentCacheUtils::PackCachedShaders(
                    storeTag, hlsl, intfs, kGrShaderTypeCount);
            persistentCache->store(*key, *data, description);
        }
    }

    sk_sp<GrD3DRootSignature> rootSig =
            fGpu->resourceProvider().findOrCreateRootSignature(fUniformHandler.fSamplers.count());
    if (!rootSig) {
        return nullptr;
    }

    const GrD3DRenderTarget* rt = static_cast<const GrD3DRenderTarget*>(fRenderTarget);
    gr_cp<ID3D12PipelineState> pipelineState = create_graphics_pipeline_state(
            fGpu, fProgramInfo, rootSig, std::move(shaders[kVertex_GrShaderType]),
            std::move(shaders[kFragment_GrShaderType]), rt->dxgiFormat(), rt->stencilDxgiFormat(),
            rt->sampleQualityPattern());
    sk_sp<GrD3DPipeline> pipeline = GrD3DPipeline::Make(std::move(pipelineState));
    if (!pipeline) {
        return nullptr;
    }

    return std::unique_ptr<GrD3DPipelineState>(
            new GrD3DPipelineState(std::move(pipeline),
                                   std::move(rootSig),
                                   fUniformHandles,
                                   fUniformHandler.fUniforms,
                                   fUniformHandler.fCurrentUBOOffset,
                                   fUniformHandler.fSamplers.count(),
                                   std::move(fGPImpl),
                                   std::move(fXPImpl),
                                   std::move(fFPImpls),
                                   geomProc.vertexStride(),
                                   geomProc.instanceStride()));
}

sk_sp<GrD3DPipeline> GrD3DPipelineStateBuilder::MakeComputePipeline(GrD3DGpu* gpu,
                                                                    GrD3DRootSignature* rootSig,
                                                                    const char* shader) {
    D3D12_COMPUTE_PIPELINE_STATE_DESC psoDesc = {};
    psoDesc.pRootSignature = rootSig->rootSignature();

    gr_cp<ID3DBlob> shaderBlob =
            compile_hlsl_shader(gpu, shader, std::strlen(shader), SkSL::ProgramKind::kCompute);
    if (!shaderBlob) {
        return nullptr;
    }
    psoDesc.CS = {reinterpret_cast<UINT8*>(shaderBlob->GetBufferPointer()),
                  shaderBlob->GetBufferSize()};
    psoDesc.NodeMask = 0;
    psoDesc.CachedPSO = {nullptr, 0};
    psoDesc.Flags = D3D12_PIPELINE_STATE_FLAG_NONE;

    gr_cp<ID3D12PipelineState> pipelineState;
    {
        TRACE_EVENT0("skia.shaders", "CreateComputePipelineState");
        GR_D3D_CALL_ERRCHECK(
                gpu->device()->CreateComputePipelineState(&psoDesc, IID_PPV_ARGS(&pipelineState)));
    }
    return GrD3DPipeline::Make(std::move(pipelineState));
}

// ============================================================================
// 7. GrD3DRenderTarget (`GrD3DRenderTarget.cpp`)
// ============================================================================

GrD3DRenderTarget::GrD3DRenderTarget(GrD3DGpu* gpu,
                                     SkISize dimensions,
                                     const GrD3DTextureResourceInfo& info,
                                     sk_sp<GrD3DResourceState> state,
                                     const GrD3DTextureResourceInfo& msaaInfo,
                                     sk_sp<GrD3DResourceState> msaaState,
                                     const GrD3DDescriptorHeap::CPUHandle& colorRenderTargetView,
                                     const GrD3DDescriptorHeap::CPUHandle& resolveRenderTargetView,
                                     Wrapped,
                                     std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, std::move(state))
        , GrRenderTarget(gpu, dimensions, msaaInfo.fSampleCount, info.fProtected, label)
        , fMSAATextureResource(new GrD3DTextureResource(msaaInfo, std::move(msaaState)))
        , fColorRenderTargetView(colorRenderTargetView)
        , fResolveRenderTargetView(resolveRenderTargetView) {
    SkASSERT(info.fProtected == msaaInfo.fProtected);
    SkASSERT(msaaInfo.fSampleCount > 1);
    this->registerWithCacheWrapped(GrWrapCacheable::kNo);
}

GrD3DRenderTarget::GrD3DRenderTarget(GrD3DGpu* gpu,
                                     SkISize dimensions,
                                     const GrD3DTextureResourceInfo& info,
                                     sk_sp<GrD3DResourceState> state,
                                     const GrD3DTextureResourceInfo& msaaInfo,
                                     sk_sp<GrD3DResourceState> msaaState,
                                     const GrD3DDescriptorHeap::CPUHandle& colorRenderTargetView,
                                     const GrD3DDescriptorHeap::CPUHandle& resolveRenderTargetView,
                                     std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, std::move(state))
        , GrRenderTarget(gpu, dimensions, msaaInfo.fSampleCount, info.fProtected, label)
        , fMSAATextureResource(new GrD3DTextureResource(msaaInfo, std::move(msaaState)))
        , fColorRenderTargetView(colorRenderTargetView)
        , fResolveRenderTargetView(resolveRenderTargetView) {
    SkASSERT(info.fProtected == msaaInfo.fProtected);
    SkASSERT(msaaInfo.fSampleCount > 1);
}

GrD3DRenderTarget::GrD3DRenderTarget(GrD3DGpu* gpu,
                                     SkISize dimensions,
                                     const GrD3DTextureResourceInfo& info,
                                     sk_sp<GrD3DResourceState> state,
                                     const GrD3DDescriptorHeap::CPUHandle& renderTargetView,
                                     Wrapped,
                                     std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, std::move(state))
        , GrRenderTarget(gpu, dimensions, info.fSampleCount, info.fProtected, label)
        , fMSAATextureResource(nullptr)
        , fColorRenderTargetView(renderTargetView) {
    this->registerWithCacheWrapped(GrWrapCacheable::kNo);
}

GrD3DRenderTarget::GrD3DRenderTarget(GrD3DGpu* gpu,
                                     SkISize dimensions,
                                     const GrD3DTextureResourceInfo& info,
                                     sk_sp<GrD3DResourceState> state,
                                     const GrD3DDescriptorHeap::CPUHandle& renderTargetView,
                                     std::string_view label)
        : GrSurface(gpu, dimensions, info.fProtected, label)
        , GrD3DTextureResource(info, std::move(state))
        , GrRenderTarget(gpu, dimensions, info.fSampleCount, info.fProtected, label)
        , fMSAATextureResource(nullptr)
        , fColorRenderTargetView(renderTargetView) {}

sk_sp<GrD3DRenderTarget> GrD3DRenderTarget::MakeWrappedRenderTarget(
        GrD3DGpu* gpu,
        SkISize dimensions,
        int sampleCnt,
        const GrD3DTextureResourceInfo& info,
        sk_sp<GrD3DResourceState> state) {
    SkASSERT(info.fResource.get());
    SkASSERT(info.fLevelCount == 1);
    SkASSERT(sampleCnt >= 1 && info.fSampleCount >= 1);

    GaneshD3dGpuWrappedRtPlan plan = skia_rs_ganesh_d3d_gpu_plan_wrapped_rt(
            sampleCnt, static_cast<int32_t>(info.fSampleCount));
    if (!plan.is_valid) {
        return nullptr;
    }

    GrD3DDescriptorHeap::CPUHandle renderTargetView =
            gpu->resourceProvider().createRenderTargetView(info.fResource.get());

    GrD3DRenderTarget* d3dRT;
    if (plan.needs_msaa_surface) {
        GrD3DTextureResourceInfo msInfo;
        sk_sp<GrD3DResourceState> msState;
        SkColor4f clearColor = {plan.msaa_clear_color[0], plan.msaa_clear_color[1],
                                plan.msaa_clear_color[2], plan.msaa_clear_color[3]};
        std::tie(msInfo, msState) =
                GrD3DTextureResource::CreateMSAA(gpu, dimensions, sampleCnt, info, clearColor);

        GrD3DDescriptorHeap::CPUHandle msaaRenderTargetView =
                gpu->resourceProvider().createRenderTargetView(msInfo.fResource.get());

        d3dRT = new GrD3DRenderTarget(gpu, dimensions, info, std::move(state), msInfo,
                                      std::move(msState), msaaRenderTargetView, renderTargetView,
                                      kWrapped,
                                      /*label=*/"MakeWrappedRenderTargetWithMSAASurface");
    } else {
        d3dRT = new GrD3DRenderTarget(gpu, dimensions, info, std::move(state), renderTargetView,
                                      kWrapped, /*label=*/"MakeWrappedRenderTarget");
    }
    return sk_sp<GrD3DRenderTarget>(d3dRT);
}

GrD3DRenderTarget::~GrD3DRenderTarget() {
    SkASSERT(!fMSAATextureResource);
}

const GrD3DTextureResource* GrD3DRenderTarget::msaaTextureResource() const {
    if (this->numSamples() == 1) {
        SkASSERT(!fMSAATextureResource);
        return nullptr;
    }
    if (fMSAATextureResource) {
        return fMSAATextureResource.get();
    }
    SkASSERT(!fMSAATextureResource);
    return this;
}

GrD3DTextureResource* GrD3DRenderTarget::msaaTextureResource() {
    auto* constThis = const_cast<const GrD3DRenderTarget*>(this);
    return const_cast<GrD3DTextureResource*>(constThis->msaaTextureResource());
}

void GrD3DRenderTarget::releaseInternalObjects() {
    GrD3DGpu* gpu = this->getD3DGpu();

    if (fMSAATextureResource) {
        fMSAATextureResource->releaseResource(gpu);
        fMSAATextureResource.reset();
        gpu->resourceProvider().recycleRenderTargetView(fResolveRenderTargetView);
    }

    gpu->resourceProvider().recycleRenderTargetView(fColorRenderTargetView);
}

void GrD3DRenderTarget::onRelease() {
    this->releaseInternalObjects();
    this->releaseResource(this->getD3DGpu());
    GrRenderTarget::onRelease();
}

void GrD3DRenderTarget::onAbandon() {
    this->releaseInternalObjects();
    this->releaseResource(this->getD3DGpu());
    GrRenderTarget::onAbandon();
}

GrBackendRenderTarget GrD3DRenderTarget::getBackendRenderTarget() const {
    return GrBackendRenderTargets::MakeD3D(
            this->width(), this->height(), fInfo, this->grD3DResourceState());
}

GrD3DGpu* GrD3DRenderTarget::getD3DGpu() const {
    SkASSERT(!this->wasDestroyed());
    return static_cast<GrD3DGpu*>(this->getGpu());
}

DXGI_FORMAT GrD3DRenderTarget::stencilDxgiFormat() const {
    if (auto stencil = this->getStencilAttachment()) {
        auto d3dStencil = static_cast<GrD3DAttachment*>(stencil);
        return d3dStencil->dxgiFormat();
    }
    return DXGI_FORMAT_UNKNOWN;
}

void GrD3DRenderTarget::genKey(skgpu::KeyBuilder* b) const {
#ifdef SK_DEBUG
    if (const GrAttachment* stencil = this->getStencilAttachment()) {
        SkASSERT(stencil->numSamples() == this->numSamples());
    }
#endif
    GaneshD3dGpuRtKeyWords kw = skia_rs_ganesh_d3d_gpu_rt_gen_key(
            static_cast<uint32_t>(this->dxgiFormat()),
            static_cast<uint32_t>(this->numSamples()),
            static_cast<uint32_t>(this->stencilDxgiFormat()),
            this->sampleQualityPattern());
    for (int i = 0; i < 4; ++i) {
        b->add32(kw.words[i]);
    }
}

void GrD3DRenderTarget::onSetLabel() {
    SkASSERT(this->d3dResource());
    const std::string& label = this->getLabel();
    if (!label.empty()) {
        GaneshD3dGpuRtLabelsUtf16 labels = skia_rs_ganesh_d3d_gpu_rt_format_labels_utf16(
                reinterpret_cast<const uint8_t*>(label.data()),
                label.size(),
                fMSAATextureResource != nullptr);
        std::wstring primaryOrMsaa = wstring_from_gpu_utf16(labels.primary_or_msaa);
        std::wstring resolve = wstring_from_gpu_utf16(labels.resolve);
        if (fMSAATextureResource) {
            SkASSERT(fMSAATextureResource->d3dResource());
            fMSAATextureResource->d3dResource()->SetName(primaryOrMsaa.c_str());
            this->d3dResource()->SetName(resolve.c_str());
        } else {
            this->d3dResource()->SetName(primaryOrMsaa.c_str());
        }
    }
}

// ============================================================================
// 8. GrD3DOpsRenderPass (`GrD3DOpsRenderPass.cpp`)
// ============================================================================

GrD3DOpsRenderPass::GrD3DOpsRenderPass(GrD3DGpu* gpu) : fGpu(gpu) {}

bool GrD3DOpsRenderPass::set(GrRenderTarget* rt,
                             GrSurfaceOrigin origin,
                             const SkIRect& bounds,
                             const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
                             const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo,
                             const TArray<GrSurfaceProxy*, true>& sampledProxies) {
    SkASSERT(!fRenderTarget);
    SkASSERT(fGpu == rt->getContext()->priv().getGpu());

    this->INHERITED::set(rt, origin);
    fBounds = bounds;
    fColorLoadOp = colorInfo.fLoadOp;
    fClearColor = colorInfo.fClearColor;
    fStencilLoadOp = stencilInfo.fLoadOp;
    return true;
}

GrD3DOpsRenderPass::~GrD3DOpsRenderPass() {}

GrGpu* GrD3DOpsRenderPass::gpu() { return fGpu; }

void GrD3DOpsRenderPass::onBegin() {
    GrD3DRenderTarget* d3dRT = static_cast<GrD3DRenderTarget*>(fRenderTarget);
    auto* stencil = d3dRT->getStencilAttachment();

    GaneshD3dGpuOpsBeginPlan plan = skia_rs_ganesh_d3d_gpu_ops_plan_begin(
            d3dRT->numSamples(),
            stencil != nullptr,
            static_cast<int32_t>(fColorLoadOp),
            fClearColor[0], fClearColor[1], fClearColor[2], fClearColor[3],
            static_cast<int32_t>(fStencilLoadOp));

    if (plan.use_msaa_resource) {
        d3dRT->msaaTextureResource()->setResourceState(fGpu, D3D12_RESOURCE_STATE_RENDER_TARGET);
    } else {
        d3dRT->setResourceState(fGpu, D3D12_RESOURCE_STATE_RENDER_TARGET);
    }
    fGpu->currentCommandList()->setRenderTarget(d3dRT);

    if (plan.clear_color_rtv) {
        std::array<float, 4> clr = {plan.clear_color[0], plan.clear_color[1],
                                    plan.clear_color[2], plan.clear_color[3]};
        fGpu->currentCommandList()->clearRenderTargetView(d3dRT, clr, nullptr);
    }

    if (plan.transition_stencil_depth_write && stencil) {
        GrD3DAttachment* d3dStencil = static_cast<GrD3DAttachment*>(stencil);
        d3dStencil->setResourceState(fGpu, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        if (plan.clear_stencil_dsv) {
            fGpu->currentCommandList()->clearDepthStencilView(d3dStencil, 0, nullptr);
        }
    }
}

bool GrD3DOpsRenderPass::onBindPipeline(const GrProgramInfo& info, const SkRect& drawBounds) {
    GaneshD3dGpuIRect pb = skia_rs_ganesh_d3d_gpu_ops_compute_pipeline_bounds(
            to_ffi_irect(fBounds),
            GaneshD3dGpuFRect{drawBounds.fLeft, drawBounds.fTop,
                              drawBounds.fRight, drawBounds.fBottom},
            to_ffi_irect(info.pipeline().dstReadBounds()));
    fCurrentPipelineBounds.setLTRB(pb.left, pb.top, pb.right, pb.bottom);

    GrD3DRenderTarget* d3dRT = static_cast<GrD3DRenderTarget*>(fRenderTarget);
    fCurrentPipelineState =
            fGpu->resourceProvider().findOrCreateCompatiblePipelineState(d3dRT, info);
    if (!fCurrentPipelineState) {
        return false;
    }

    fGpu->currentCommandList()->setGraphicsRootSignature(fCurrentPipelineState->rootSignature());
    fGpu->currentCommandList()->setPipelineState(fCurrentPipelineState->pipeline());
    fCurrentPipelineState->setAndBindConstants(fGpu, fRenderTarget, info);

    // Stencil ref via Rust
    GrStencilSettings stencilSettings = info.nonGLStencilSettings();
    uint32_t singleRef = 0;
    uint32_t ccwRef = 0;
    if (!stencilSettings.isDisabled()) {
        if (stencilSettings.isTwoSided()) {
            SkASSERT(stencilSettings.postOriginCCWFace(info.origin()).fRef ==
                     stencilSettings.postOriginCWFace(info.origin()).fRef);
            ccwRef = stencilSettings.postOriginCCWFace(info.origin()).fRef;
        } else {
            singleRef = stencilSettings.singleSidedFace().fRef;
        }
    }
    GaneshD3dGpuStencilRefPlan sref = skia_rs_ganesh_d3d_gpu_ops_compute_stencil_ref(
            stencilSettings.isDisabled(),
            !stencilSettings.isDisabled() && stencilSettings.isTwoSided(),
            singleRef,
            ccwRef);
    if (sref.should_set) {
        fGpu->currentCommandList()->setStencilRef(sref.stencil_ref);
    }

    // Blend factor via Rust
    const skgpu::BlendInfo& blendInfo = info.pipeline().getXferProcessor().getBlendInfo();
    GaneshD3dGpuBlendFactor bf = skia_rs_ganesh_d3d_gpu_ops_compute_blend_factor(
            static_cast<uint8_t>(blendInfo.fSrcBlend),
            static_cast<uint8_t>(blendInfo.fDstBlend),
            blendInfo.fBlendConstant.fR,
            blendInfo.fBlendConstant.fG,
            blendInfo.fBlendConstant.fB,
            blendInfo.fBlendConstant.fA,
            info.pipeline().writeSwizzle().asKey());
    fGpu->currentCommandList()->setBlendFactor(bf.rgba);

    // Primitive topology via Rust
    D3D12_PRIMITIVE_TOPOLOGY topology = static_cast<D3D12_PRIMITIVE_TOPOLOGY>(
            skia_rs_ganesh_d3d_gpu_ops_primitive_topology(
                    static_cast<uint8_t>(info.primitiveType())));
    fGpu->currentCommandList()->setPrimitiveTopology(topology);

    // Scissor rect via Rust
    if (!info.pipeline().isScissorTestEnabled()) {
        SkASSERT(fCurrentPipelineBounds.isEmpty() ||
                 SkIRect::MakeWH(fRenderTarget->width(), fRenderTarget->height())
                         .contains(fCurrentPipelineBounds));
        D3D12_RECT scissor = to_d3d_rect(skia_rs_ganesh_d3d_gpu_ops_compute_scissor_rect(
                fRenderTarget->height(),
                static_cast<int32_t>(fOrigin),
                to_ffi_irect(fCurrentPipelineBounds)));
        SkASSERT(scissor.left >= 0 && scissor.top >= 0);
        fGpu->currentCommandList()->setScissorRects(1, &scissor);
    }

    // Viewport via Rust
    GaneshD3dGpuViewport vpPlan = skia_rs_ganesh_d3d_gpu_ops_compute_viewport(
            fRenderTarget->width(), fRenderTarget->height());
    D3D12_VIEWPORT viewport;
    viewport.TopLeftX = vpPlan.top_left_x;
    viewport.TopLeftY = vpPlan.top_left_y;
    viewport.Width = vpPlan.width;
    viewport.Height = vpPlan.height;
    viewport.MinDepth = vpPlan.min_depth;
    viewport.MaxDepth = vpPlan.max_depth;
    fGpu->currentCommandList()->setViewports(1, &viewport);

    return true;
}

void GrD3DOpsRenderPass::onSetScissorRect(const SkIRect& scissor) {
    D3D12_RECT d3dScissor = to_d3d_rect(skia_rs_ganesh_d3d_gpu_ops_compute_combined_scissor_rect(
            fRenderTarget->height(),
            static_cast<int32_t>(fOrigin),
            to_ffi_irect(fCurrentPipelineBounds),
            to_ffi_irect(scissor)));
    SkASSERT(d3dScissor.left >= 0 && d3dScissor.top >= 0);
    fGpu->currentCommandList()->setScissorRects(1, &d3dScissor);
}

bool GrD3DOpsRenderPass::onBindTextures(const GrGeometryProcessor& geomProc,
                                        const GrSurfaceProxy* const geomProcTextures[],
                                        const GrPipeline& pipeline) {
    SkASSERT(fCurrentPipelineState);

    for (int i = 0; i < geomProc.numTextureSamplers(); ++i) {
        update_sampled_texture_state(geomProcTextures[i]->peekTexture(), fRenderTarget, fGpu);
    }
    pipeline.visitTextureEffects([&](const GrTextureEffect& te) {
        update_sampled_texture_state(te.texture(), fRenderTarget, fGpu);
    });
    if (GrTexture* dstTexture = pipeline.peekDstTexture()) {
        update_sampled_texture_state(dstTexture, fRenderTarget, fGpu);
    }

    fCurrentPipelineState->setAndBindTextures(fGpu, geomProc, geomProcTextures, pipeline);
    return true;
}

void GrD3DOpsRenderPass::onBindBuffers(sk_sp<const GrBuffer> indexBuffer,
                                       sk_sp<const GrBuffer> instanceBuffer,
                                       sk_sp<const GrBuffer> vertexBuffer,
                                       GrPrimitiveRestart primRestart) {
    SkASSERT(GrPrimitiveRestart::kNo == primRestart);
    SkASSERT(fCurrentPipelineState);
    SkASSERT(!fGpu->caps()->usePrimitiveRestart());

    GrD3DDirectCommandList* currCmdList = fGpu->currentCommandList();
    SkASSERT(currCmdList);
    fCurrentPipelineState->bindBuffers(fGpu, std::move(indexBuffer), std::move(instanceBuffer),
                                       std::move(vertexBuffer), currCmdList);
}

void GrD3DOpsRenderPass::onDrawInstanced(int instanceCount,
                                         int baseInstance,
                                         int vertexCount,
                                         int baseVertex) {
    SkASSERT(fCurrentPipelineState);
    fGpu->currentCommandList()->drawInstanced(vertexCount, instanceCount, baseVertex, baseInstance);
    fGpu->stats()->incNumDraws();
}

void GrD3DOpsRenderPass::onDrawIndexedInstanced(int indexCount,
                                                int baseIndex,
                                                int instanceCount,
                                                int baseInstance,
                                                int baseVertex) {
    SkASSERT(fCurrentPipelineState);
    fGpu->currentCommandList()->drawIndexedInstanced(indexCount, instanceCount, baseIndex,
                                                     baseVertex, baseInstance);
    fGpu->stats()->incNumDraws();
}

void GrD3DOpsRenderPass::onDrawIndirect(const GrBuffer* buffer, size_t offset, int drawCount) {
    constexpr unsigned int kSlot = 0;
    sk_sp<GrD3DCommandSignature> cmdSig = fGpu->resourceProvider().findOrCreateCommandSignature(
            GrD3DCommandSignature::ForIndexed::kNo, kSlot);
    fGpu->currentCommandList()->executeIndirect(
            cmdSig, drawCount, static_cast<const GrD3DBuffer*>(buffer), offset);
    fGpu->stats()->incNumDraws();
}

void GrD3DOpsRenderPass::onDrawIndexedIndirect(const GrBuffer* buffer,
                                               size_t offset,
                                               int drawCount) {
    constexpr unsigned int kSlot = 0;
    sk_sp<GrD3DCommandSignature> cmdSig = fGpu->resourceProvider().findOrCreateCommandSignature(
            GrD3DCommandSignature::ForIndexed::kYes, kSlot);
    fGpu->currentCommandList()->executeIndirect(
            cmdSig, drawCount, static_cast<const GrD3DBuffer*>(buffer), offset);
    fGpu->stats()->incNumDraws();
}

void GrD3DOpsRenderPass::onClear(const GrScissorState& scissor, std::array<float, 4> color) {
    D3D12_RECT clearRect = to_d3d_rect(skia_rs_ganesh_d3d_gpu_ops_compute_clear_rect(
            scissor.enabled(),
            scissor.enabled() ? to_ffi_irect(scissor.rect()) : GaneshD3dGpuIRect{0, 0, 0, 0},
            fRenderTarget->width(),
            fRenderTarget->height(),
            static_cast<int32_t>(fOrigin)));
    auto d3dRT = static_cast<GrD3DRenderTarget*>(fRenderTarget);
    SkASSERT(d3dRT->grD3DResourceState()->getResourceState() == D3D12_RESOURCE_STATE_RENDER_TARGET);
    fGpu->currentCommandList()->clearRenderTargetView(d3dRT, color, &clearRect);
}

void GrD3DOpsRenderPass::onClearStencilClip(const GrScissorState& scissor, bool insideStencilMask) {
    GrAttachment* sb = fRenderTarget->getStencilAttachment();
    SkASSERT(sb);
    int stencilBitCount = GrBackendFormatStencilBits(sb->backendFormat());

    uint8_t stencilColor = skia_rs_ganesh_d3d_gpu_ops_compute_stencil_clip_clear_value(
            stencilBitCount, insideStencilMask);
    D3D12_RECT clearRect = to_d3d_rect(skia_rs_ganesh_d3d_gpu_ops_compute_clear_rect(
            scissor.enabled(),
            scissor.enabled() ? to_ffi_irect(scissor.rect()) : GaneshD3dGpuIRect{0, 0, 0, 0},
            fRenderTarget->width(),
            fRenderTarget->height(),
            static_cast<int32_t>(fOrigin)));

    auto d3dStencil = static_cast<GrD3DAttachment*>(sb);
    fGpu->currentCommandList()->clearDepthStencilView(d3dStencil, stencilColor, &clearRect);
}

bool GrD3DOpsRenderPass::inlineUpload(GrOpFlushState* state, GrDeferredTextureUploadFn& upload) {
    fGpu->endRenderPass(fRenderTarget, fOrigin, fBounds);
    return state->doUpload(upload, true);
}

void GrD3DOpsRenderPass::submit() {
    if (!fRenderTarget) {
        return;
    }
    fGpu->endRenderPass(fRenderTarget, fOrigin, fBounds);
}

// ============================================================================
// 9. GrD3DCommandList / DirectCommandList / CopyCommandList (`GrD3DCommandList.cpp`)
// ============================================================================

GrD3DCommandList::GrD3DCommandList(gr_cp<ID3D12CommandAllocator> allocator,
                                   gr_cp<ID3D12GraphicsCommandList> commandList)
        : fCommandList(std::move(commandList)), fAllocator(std::move(allocator)) {
    CmdListStateTable::Instance().createOrReset(this, false);
}

bool GrD3DCommandList::close() {
    SkASSERT(fIsActive);
    this->submitResourceBarriers();
    HRESULT hr = fCommandList->Close();
    SkDEBUGCODE(fIsActive = false;)
    return SUCCEEDED(hr);
}

GrD3DCommandList::SubmitResult GrD3DCommandList::submit(ID3D12CommandQueue* queue) {
    SkASSERT(fIsActive);
    if (!this->hasWork()) {
        this->callFinishedCallbacks();
        return SubmitResult::kNoWork;
    }

    if (!this->close()) {
        return SubmitResult::kFailure;
    }
    SkASSERT(!fIsActive);
    ID3D12CommandList* ppCommandLists[] = {fCommandList.get()};
    queue->ExecuteCommandLists(1, ppCommandLists);
    return SubmitResult::kSuccess;
}

void GrD3DCommandList::reset() {
    SkASSERT(!fIsActive);
    GR_D3D_CALL_ERRCHECK(fAllocator->Reset());
    GR_D3D_CALL_ERRCHECK(fCommandList->Reset(fAllocator.get(), nullptr));
    this->onReset();
    this->releaseResources();

    CmdListStateTable::Instance().createOrReset(this, false);

    SkDEBUGCODE(fIsActive = true;)
    fHasWork = false;
}

void GrD3DCommandList::releaseResources() {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    // Always remove Rust state entry so ~GrD3DCommandList never leaks.
    CmdListStateTable::Instance().remove(this);

    if (!skia_rs_ganesh_d3d_gpu_should_release_tracked_resources(
                fTrackedResources.size(), fTrackedRecycledResources.size())) {
        return;
    }
    SkASSERT(!fIsActive);
    for (int i = 0; i < fTrackedRecycledResources.size(); ++i) {
        auto resource = fTrackedRecycledResources[i].release();
        resource->recycle();
    }

    fTrackedResources.clear();
    fTrackedRecycledResources.clear();
    fTrackedGpuBuffers.clear();

    this->callFinishedCallbacks();
}

void GrD3DCommandList::addFinishedCallback(sk_sp<skgpu::RefCntedCallback> callback) {
    fFinishedCallbacks.push_back(std::move(callback));
}

void GrD3DCommandList::resourceBarrier(sk_sp<GrManagedResource> resource,
                                       int numBarriers,
                                       const D3D12_RESOURCE_TRANSITION_BARRIER* barriers) {
    SkASSERT(fIsActive);
    SkASSERT(barriers);
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    for (int i = 0; i < numBarriers; ++i) {
        skia_rs_ganesh_d3d_gpu_cmdlist_push_transition_barrier(
                st,
                reinterpret_cast<size_t>(barriers[i].pResource),
                barriers[i].Subresource,
                static_cast<uint32_t>(barriers[i].StateBefore),
                static_cast<uint32_t>(barriers[i].StateAfter));
    }

    fHasWork = true;
    if (resource) {
        this->addResource(std::move(resource));
    }
}

void GrD3DCommandList::uavBarrier(sk_sp<GrManagedResource> resource, ID3D12Resource* uavResource) {
    SkASSERT(fIsActive);
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    skia_rs_ganesh_d3d_gpu_cmdlist_push_uav_barrier(st, reinterpret_cast<size_t>(uavResource));

    fHasWork = true;
    if (resource) {
        this->addResource(std::move(resource));
    }
}

void GrD3DCommandList::aliasingBarrier(sk_sp<GrManagedResource> beforeManagedResource,
                                       ID3D12Resource* beforeResource,
                                       sk_sp<GrManagedResource> afterManagedResource,
                                       ID3D12Resource* afterResource) {
    SkASSERT(fIsActive);
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    skia_rs_ganesh_d3d_gpu_cmdlist_push_aliasing_barrier(
            st,
            reinterpret_cast<size_t>(beforeResource),
            reinterpret_cast<size_t>(afterResource));

    fHasWork = true;
    if (beforeResource) {
        SkASSERT(beforeManagedResource);
        this->addResource(std::move(beforeManagedResource));
    }
    SkASSERT(afterResource);
    SkASSERT(afterManagedResource);
    this->addResource(std::move(afterManagedResource));
}

void GrD3DCommandList::submitResourceBarriers() {
    SkASSERT(fIsActive);
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    size_t count = skia_rs_ganesh_d3d_gpu_cmdlist_barrier_count(st);
    if (count > 0) {
        AutoSTArray<8, GaneshD3dGpuPendingBarrier> pending(count);
        size_t drained = skia_rs_ganesh_d3d_gpu_cmdlist_drain_barriers(st, pending.get(), count);
        fResourceBarriers.clear();
        fResourceBarriers.reserve_exact(static_cast<int>(drained));
        for (size_t i = 0; i < drained; ++i) {
            fResourceBarriers.push_back(to_d3d_barrier(pending[i]));
        }
        fCommandList->ResourceBarrier(fResourceBarriers.size(), fResourceBarriers.begin());
        fResourceBarriers.clear();
    }
    SkASSERT(fResourceBarriers.empty());
}

void GrD3DCommandList::copyBufferToTexture(ID3D12Resource* srcBuffer,
                                           const GrD3DTextureResource* dstTexture,
                                           uint32_t subresourceCount,
                                           D3D12_PLACED_SUBRESOURCE_FOOTPRINT* bufferFootprints,
                                           int left,
                                           int top) {
    SkASSERT(fIsActive);
    SkASSERT(subresourceCount == 1 || (left == 0 && top == 0));

    this->addingWork();
    this->addResource(dstTexture->resource());

    for (uint32_t subresource = 0; subresource < subresourceCount; ++subresource) {
        D3D12_TEXTURE_COPY_LOCATION src = {};
        src.pResource = srcBuffer;
        src.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
        src.PlacedFootprint = bufferFootprints[subresource];

        D3D12_TEXTURE_COPY_LOCATION dst = {};
        dst.pResource = dstTexture->d3dResource();
        dst.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        dst.SubresourceIndex = subresource;

        fCommandList->CopyTextureRegion(&dst, left, top, 0, &src, nullptr);
    }
}

void GrD3DCommandList::copyTextureRegionToTexture(sk_sp<GrManagedResource> dst,
                                                  const D3D12_TEXTURE_COPY_LOCATION* dstLocation,
                                                  UINT dstX,
                                                  UINT dstY,
                                                  sk_sp<GrManagedResource> src,
                                                  const D3D12_TEXTURE_COPY_LOCATION* srcLocation,
                                                  const D3D12_BOX* srcBox) {
    SkASSERT(fIsActive);
    SkASSERT(dst);
    this->addingWork();
    this->addResource(dst);
    this->addResource(std::move(src));
    fCommandList->CopyTextureRegion(dstLocation, dstX, dstY, 0, srcLocation, srcBox);
}

void GrD3DCommandList::copyTextureRegionToBuffer(sk_sp<const GrBuffer> dst,
                                                 const D3D12_TEXTURE_COPY_LOCATION* dstLocation,
                                                 UINT dstX,
                                                 UINT dstY,
                                                 sk_sp<GrManagedResource> src,
                                                 const D3D12_TEXTURE_COPY_LOCATION* srcLocation,
                                                 const D3D12_BOX* srcBox) {
    SkASSERT(fIsActive);
    SkASSERT(dst);
    this->addingWork();
    this->addGrBuffer(std::move(dst));
    this->addResource(std::move(src));
    fCommandList->CopyTextureRegion(dstLocation, dstX, dstY, 0, srcLocation, srcBox);
}

void GrD3DCommandList::copyTextureToTexture(const GrD3DTexture* dst,
                                            const GrD3DTexture* src,
                                            UINT subresourceIndex) {
    SkASSERT(fIsActive);
    SkASSERT(src);
    SkASSERT(dst);
    SkASSERT(src->width() == dst->width() && src->height() == dst->height());

    this->addingWork();
    ID3D12Resource* dstTexture = dst->d3dResource();
    ID3D12Resource* srcTexture = src->d3dResource();
    if (skia_rs_ganesh_d3d_gpu_plan_copy_texture_to_texture(subresourceIndex) == 0) {
        fCommandList->CopyResource(dstTexture, srcTexture);
    } else {
        SkASSERT(subresourceIndex < src->mipLevels() && subresourceIndex < dst->mipLevels());
        D3D12_TEXTURE_COPY_LOCATION srcLoc = {};
        srcLoc.pResource = srcTexture;
        srcLoc.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        srcLoc.SubresourceIndex = subresourceIndex;

        D3D12_TEXTURE_COPY_LOCATION dstLoc = {};
        dstLoc.pResource = dstTexture;
        dstLoc.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
        dstLoc.SubresourceIndex = subresourceIndex;

        fCommandList->CopyTextureRegion(&dstLoc, 0, 0, 0, &srcLoc, nullptr);
    }
    this->addResource(dst->resource());
    this->addResource(src->resource());
}

void GrD3DCommandList::copyBufferToBuffer(sk_sp<GrD3DBuffer> dst,
                                          uint64_t dstOffset,
                                          ID3D12Resource* srcBuffer,
                                          uint64_t srcOffset,
                                          uint64_t numBytes) {
    SkASSERT(fIsActive);
    this->addingWork();
    ID3D12Resource* dstBuffer = dst->d3dResource();
    uint64_t dstSize = dstBuffer->GetDesc().Width;
    uint64_t srcSize = srcBuffer->GetDesc().Width;
    if (skia_rs_ganesh_d3d_gpu_plan_copy_buffer_to_buffer(dstSize, srcSize, numBytes) == 0) {
        fCommandList->CopyResource(dstBuffer, srcBuffer);
    } else {
        fCommandList->CopyBufferRegion(dstBuffer, dstOffset, srcBuffer, srcOffset, numBytes);
    }
    this->addGrBuffer(std::move(dst));
}

void GrD3DCommandList::addingWork() {
    this->submitResourceBarriers();
    fHasWork = true;
}

std::unique_ptr<GrD3DDirectCommandList> GrD3DDirectCommandList::Make(GrD3DGpu* gpu) {
    ID3D12Device* device = gpu->device();
    gr_cp<ID3D12CommandAllocator> allocator;
    GR_D3D_CALL_ERRCHECK(
            device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator)));

    gr_cp<ID3D12GraphicsCommandList> commandList;
    GR_D3D_CALL_ERRCHECK(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT,
                                                   allocator.get(), nullptr,
                                                   IID_PPV_ARGS(&commandList)));

    auto grCL = new GrD3DDirectCommandList(std::move(allocator), std::move(commandList),
                                           gpu->d3dCaps().resolveSubresourceRegionSupport());
    return std::unique_ptr<GrD3DDirectCommandList>(grCL);
}

GrD3DDirectCommandList::GrD3DDirectCommandList(gr_cp<ID3D12CommandAllocator> allocator,
                                               gr_cp<ID3D12GraphicsCommandList> commandList,
                                               bool resolveSubregionSupported)
        : GrD3DCommandList(std::move(allocator), std::move(commandList))
        , fResolveSubregionSupported(resolveSubregionSupported) {
    sk_bzero(fCurrentGraphicsRootDescTable, sizeof(fCurrentGraphicsRootDescTable));
    sk_bzero(fCurrentComputeRootDescTable, sizeof(fCurrentComputeRootDescTable));
    CmdListStateTable::Instance().createOrReset(this, resolveSubregionSupported);
}

void GrD3DDirectCommandList::onReset() {
    fCurrentPipeline = nullptr;
    fCurrentGraphicsRootSignature = nullptr;
    fCurrentComputeRootSignature = nullptr;
    fCurrentVertexBuffer = nullptr;
    fCurrentVertexStride = 0;
    fCurrentInstanceBuffer = nullptr;
    fCurrentInstanceStride = 0;
    fCurrentIndexBuffer = nullptr;
    fCurrentGraphicsConstantBufferAddress = 0;
    fCurrentComputeConstantBufferAddress = 0;
    sk_bzero(fCurrentGraphicsRootDescTable, sizeof(fCurrentGraphicsRootDescTable));
    sk_bzero(fCurrentComputeRootDescTable, sizeof(fCurrentComputeRootDescTable));
    fCurrentSRVCRVDescriptorHeap = nullptr;
    fCurrentSamplerDescriptorHeap = nullptr;
}

void GrD3DDirectCommandList::setPipelineState(const sk_sp<GrD3DPipeline>& pipeline) {
    SkASSERT(fIsActive);
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_pipeline(
                st, reinterpret_cast<size_t>(pipeline.get()))) {
        fCommandList->SetPipelineState(pipeline->d3dPipelineState());
        this->addResource(pipeline);
        fCurrentPipeline = pipeline.get();
    }
}

void GrD3DDirectCommandList::setStencilRef(unsigned int stencilRef) {
    SkASSERT(fIsActive);
    fCommandList->OMSetStencilRef(stencilRef);
}

void GrD3DDirectCommandList::setBlendFactor(const float blendFactor[4]) {
    SkASSERT(fIsActive);
    fCommandList->OMSetBlendFactor(blendFactor);
}

void GrD3DDirectCommandList::setPrimitiveTopology(D3D12_PRIMITIVE_TOPOLOGY primitiveTopology) {
    SkASSERT(fIsActive);
    fCommandList->IASetPrimitiveTopology(primitiveTopology);
}

void GrD3DDirectCommandList::setScissorRects(unsigned int numRects, const D3D12_RECT* rects) {
    SkASSERT(fIsActive);
    fCommandList->RSSetScissorRects(numRects, rects);
}

void GrD3DDirectCommandList::setViewports(unsigned int numViewports,
                                          const D3D12_VIEWPORT* viewports) {
    SkASSERT(fIsActive);
    fCommandList->RSSetViewports(numViewports, viewports);
}

void GrD3DDirectCommandList::setGraphicsRootSignature(const sk_sp<GrD3DRootSignature>& rootSig) {
    SkASSERT(fIsActive);
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_graphics_root_sig(
                st, reinterpret_cast<size_t>(rootSig.get()))) {
        fCommandList->SetGraphicsRootSignature(rootSig->rootSignature());
        this->addResource(rootSig);
        fCurrentGraphicsRootSignature = rootSig.get();
        sk_bzero(fCurrentGraphicsRootDescTable, sizeof(fCurrentGraphicsRootDescTable));
    }
}

void GrD3DDirectCommandList::setComputeRootSignature(const sk_sp<GrD3DRootSignature>& rootSig) {
    SkASSERT(fIsActive);
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_compute_root_sig(
                st, reinterpret_cast<size_t>(rootSig.get()))) {
        fCommandList->SetComputeRootSignature(rootSig->rootSignature());
        this->addResource(rootSig);
        fCurrentComputeRootSignature = rootSig.get();
        sk_bzero(fCurrentComputeRootDescTable, sizeof(fCurrentComputeRootDescTable));
    }
}

void GrD3DDirectCommandList::setVertexBuffers(unsigned int startSlot,
                                              sk_sp<const GrBuffer> vertexBuffer,
                                              size_t vertexStride,
                                              sk_sp<const GrBuffer> instanceBuffer,
                                              size_t instanceStride) {
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_vertex_buffers(
                st,
                reinterpret_cast<size_t>(vertexBuffer.get()),
                vertexStride,
                reinterpret_cast<size_t>(instanceBuffer.get()),
                instanceStride)) {
        fCurrentVertexBuffer = vertexBuffer.get();
        fCurrentVertexStride = vertexStride;
        fCurrentInstanceBuffer = instanceBuffer.get();
        fCurrentInstanceStride = instanceStride;

        D3D12_VERTEX_BUFFER_VIEW views[2];
        int numViews = 0;
        if (vertexBuffer) {
            auto* d3dBuffer = static_cast<const GrD3DBuffer*>(vertexBuffer.get());
            views[numViews].BufferLocation = d3dBuffer->d3dResource()->GetGPUVirtualAddress();
            views[numViews].SizeInBytes = vertexBuffer->size();
            views[numViews++].StrideInBytes = vertexStride;
            this->addGrBuffer(std::move(vertexBuffer));
        }
        if (instanceBuffer) {
            auto* d3dBuffer = static_cast<const GrD3DBuffer*>(instanceBuffer.get());
            views[numViews].BufferLocation = d3dBuffer->d3dResource()->GetGPUVirtualAddress();
            views[numViews].SizeInBytes = instanceBuffer->size();
            views[numViews++].StrideInBytes = instanceStride;
            this->addGrBuffer(std::move(instanceBuffer));
        }
        fCommandList->IASetVertexBuffers(startSlot, numViews, views);
    }
}

void GrD3DDirectCommandList::setIndexBuffer(sk_sp<const GrBuffer> indexBuffer) {
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_index_buffer(
                st, reinterpret_cast<size_t>(indexBuffer.get()))) {
        auto* d3dBuffer = static_cast<const GrD3DBuffer*>(indexBuffer.get());

        D3D12_INDEX_BUFFER_VIEW view = {};
        view.BufferLocation = d3dBuffer->d3dResource()->GetGPUVirtualAddress();
        view.SizeInBytes = indexBuffer->size();
        view.Format = DXGI_FORMAT_R16_UINT;
        fCommandList->IASetIndexBuffer(&view);

        fCurrentIndexBuffer = indexBuffer.get();
        this->addGrBuffer(std::move(indexBuffer));
    }
}

void GrD3DDirectCommandList::drawInstanced(unsigned int vertexCount,
                                           unsigned int instanceCount,
                                           unsigned int startVertex,
                                           unsigned int startInstance) {
    SkASSERT(fIsActive);
    this->addingWork();
    fCommandList->DrawInstanced(vertexCount, instanceCount, startVertex, startInstance);
}

void GrD3DDirectCommandList::drawIndexedInstanced(unsigned int indexCount,
                                                  unsigned int instanceCount,
                                                  unsigned int startIndex,
                                                  unsigned int baseVertex,
                                                  unsigned int startInstance) {
    SkASSERT(fIsActive);
    this->addingWork();
    fCommandList->DrawIndexedInstanced(
            indexCount, instanceCount, startIndex, baseVertex, startInstance);
}

void GrD3DDirectCommandList::executeIndirect(const sk_sp<GrD3DCommandSignature> commandSignature,
                                             unsigned int maxCommandCount,
                                             const GrD3DBuffer* argumentBuffer,
                                             size_t argumentBufferOffset) {
    SkASSERT(fIsActive);
    this->addingWork();
    this->addResource(commandSignature);
    fCommandList->ExecuteIndirect(commandSignature->commandSignature(),
                                  maxCommandCount,
                                  argumentBuffer->d3dResource(),
                                  argumentBufferOffset,
                                  nullptr,
                                  0);
    this->addGrBuffer(sk_ref_sp<const GrBuffer>(argumentBuffer));
}

void GrD3DDirectCommandList::dispatch(unsigned int threadGroupCountX,
                                      unsigned int threadGroupCountY,
                                      unsigned int threadGroupCountZ) {
    SkASSERT(fIsActive);
    this->addingWork();
    fCommandList->Dispatch(threadGroupCountX, threadGroupCountY, threadGroupCountZ);
}

void GrD3DDirectCommandList::clearRenderTargetView(const GrD3DRenderTarget* renderTarget,
                                                   std::array<float, 4> color,
                                                   const D3D12_RECT* rect) {
    this->addingWork();
    this->addResource(renderTarget->resource());
    const GrD3DTextureResource* msaaTextureResource = renderTarget->msaaTextureResource();
    if (msaaTextureResource && msaaTextureResource != renderTarget) {
        this->addResource(msaaTextureResource->resource());
    }
    unsigned int numRects = rect ? 1 : 0;
    fCommandList->ClearRenderTargetView(
            renderTarget->colorRenderTargetView(), color.data(), numRects, rect);
}

void GrD3DDirectCommandList::clearDepthStencilView(const GrD3DAttachment* stencil,
                                                   uint8_t stencilClearValue,
                                                   const D3D12_RECT* rect) {
    this->addingWork();
    this->addResource(stencil->resource());
    unsigned int numRects = rect ? 1 : 0;
    fCommandList->ClearDepthStencilView(
            stencil->view(), D3D12_CLEAR_FLAG_STENCIL, 0, stencilClearValue, numRects, rect);
}

void GrD3DDirectCommandList::setRenderTarget(const GrD3DRenderTarget* renderTarget) {
    this->addingWork();
    this->addResource(renderTarget->resource());
    const GrD3DTextureResource* msaaTextureResource = renderTarget->msaaTextureResource();
    if (msaaTextureResource && msaaTextureResource != renderTarget) {
        this->addResource(msaaTextureResource->resource());
    }
    D3D12_CPU_DESCRIPTOR_HANDLE rtvDescriptor = renderTarget->colorRenderTargetView();

    D3D12_CPU_DESCRIPTOR_HANDLE dsDescriptor;
    D3D12_CPU_DESCRIPTOR_HANDLE* dsDescriptorPtr = nullptr;
    if (auto stencil = renderTarget->getStencilAttachment()) {
        GrD3DAttachment* d3dStencil = static_cast<GrD3DAttachment*>(stencil);
        this->addResource(d3dStencil->resource());
        dsDescriptor = d3dStencil->view();
        dsDescriptorPtr = &dsDescriptor;
    }

    fCommandList->OMSetRenderTargets(1, &rtvDescriptor, false, dsDescriptorPtr);
}

void GrD3DDirectCommandList::resolveSubresourceRegion(const GrD3DTextureResource* dstTexture,
                                                      unsigned int dstX,
                                                      unsigned int dstY,
                                                      const GrD3DTextureResource* srcTexture,
                                                      D3D12_RECT* srcRect) {
    SkASSERT(dstTexture->dxgiFormat() == srcTexture->dxgiFormat());
    SkASSERT(dstTexture->currentState() == D3D12_RESOURCE_STATE_RESOLVE_DEST);
    SkASSERT(srcTexture->currentState() == D3D12_RESOURCE_STATE_RESOLVE_SOURCE);
    this->addingWork();
    this->addResource(dstTexture->resource());
    this->addResource(srcTexture->resource());

    gr_cp<ID3D12GraphicsCommandList1> commandList1;
    bool qiOk = false;
    if (fResolveSubregionSupported) {
        qiOk = SUCCEEDED(fCommandList->QueryInterface(IID_PPV_ARGS(&commandList1)));
    }
    if (skia_rs_ganesh_d3d_gpu_plan_resolve_subresource(fResolveSubregionSupported, qiOk) == 1) {
        commandList1->ResolveSubresourceRegion(dstTexture->d3dResource(), 0, dstX, dstY,
                                               srcTexture->d3dResource(), 0, srcRect,
                                               srcTexture->dxgiFormat(),
                                               D3D12_RESOLVE_MODE_AVERAGE);
        return;
    }

    fCommandList->ResolveSubresource(
            dstTexture->d3dResource(), 0, srcTexture->d3dResource(), 0, srcTexture->dxgiFormat());
}

void GrD3DDirectCommandList::setGraphicsRootConstantBufferView(
        unsigned int rootParameterIndex, D3D12_GPU_VIRTUAL_ADDRESS bufferLocation) {
    SkASSERT(rootParameterIndex ==
             static_cast<unsigned int>(GrD3DRootSignature::ParamIndex::kConstantBufferView));
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_graphics_cbv(
                st, rootParameterIndex, bufferLocation)) {
        fCommandList->SetGraphicsRootConstantBufferView(rootParameterIndex, bufferLocation);
        fCurrentGraphicsConstantBufferAddress = bufferLocation;
    }
}

void GrD3DDirectCommandList::setComputeRootConstantBufferView(
        unsigned int rootParameterIndex, D3D12_GPU_VIRTUAL_ADDRESS bufferLocation) {
    SkASSERT(rootParameterIndex ==
             static_cast<unsigned int>(GrD3DRootSignature::ParamIndex::kConstantBufferView));
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_compute_cbv(
                st, rootParameterIndex, bufferLocation)) {
        fCommandList->SetComputeRootConstantBufferView(rootParameterIndex, bufferLocation);
        fCurrentComputeConstantBufferAddress = bufferLocation;
    }
}

void GrD3DDirectCommandList::setGraphicsRootDescriptorTable(
        unsigned int rootParameterIndex, D3D12_GPU_DESCRIPTOR_HANDLE baseDescriptor) {
    SkASSERT(rootParameterIndex ==
                     static_cast<unsigned int>(
                             GrD3DRootSignature::ParamIndex::kSamplerDescriptorTable) ||
             rootParameterIndex ==
                     static_cast<unsigned int>(
                             GrD3DRootSignature::ParamIndex::kShaderViewDescriptorTable));
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_graphics_desc_table(
                st, rootParameterIndex, baseDescriptor.ptr)) {
        fCommandList->SetGraphicsRootDescriptorTable(rootParameterIndex, baseDescriptor);
        fCurrentGraphicsRootDescTable[rootParameterIndex] = baseDescriptor;
    }
}

void GrD3DDirectCommandList::setComputeRootDescriptorTable(
        unsigned int rootParameterIndex, D3D12_GPU_DESCRIPTOR_HANDLE baseDescriptor) {
    SkASSERT(rootParameterIndex ==
                     static_cast<unsigned int>(
                             GrD3DRootSignature::ParamIndex::kSamplerDescriptorTable) ||
             rootParameterIndex ==
                     static_cast<unsigned int>(
                             GrD3DRootSignature::ParamIndex::kShaderViewDescriptorTable));
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_compute_desc_table(
                st, rootParameterIndex, baseDescriptor.ptr)) {
        fCommandList->SetComputeRootDescriptorTable(rootParameterIndex, baseDescriptor);
        fCurrentComputeRootDescTable[rootParameterIndex] = baseDescriptor;
    }
}

void GrD3DDirectCommandList::setDescriptorHeaps(ID3D12DescriptorHeap* srvCrvDescriptorHeap,
                                                ID3D12DescriptorHeap* samplerDescriptorHeap) {
    auto* st = CmdListStateTable::Instance().getOrCreate(this);
    if (skia_rs_ganesh_d3d_gpu_cmdlist_try_bind_descriptor_heaps(
                st,
                reinterpret_cast<size_t>(srvCrvDescriptorHeap),
                reinterpret_cast<size_t>(samplerDescriptorHeap))) {
        ID3D12DescriptorHeap* heaps[2] = {srvCrvDescriptorHeap, samplerDescriptorHeap};
        fCommandList->SetDescriptorHeaps(2, heaps);
        fCurrentSRVCRVDescriptorHeap = srvCrvDescriptorHeap;
        fCurrentSamplerDescriptorHeap = samplerDescriptorHeap;
    }
}

void GrD3DDirectCommandList::addSampledTextureRef(GrD3DTexture* texture) {
    this->addResource(texture->resource());
}

std::unique_ptr<GrD3DCopyCommandList> GrD3DCopyCommandList::Make(GrD3DGpu* gpu) {
    ID3D12Device* device = gpu->device();
    gr_cp<ID3D12CommandAllocator> allocator;
    GR_D3D_CALL_ERRCHECK(
            device->CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT, IID_PPV_ARGS(&allocator)));

    gr_cp<ID3D12GraphicsCommandList> commandList;
    GR_D3D_CALL_ERRCHECK(device->CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COPY, allocator.get(),
                                                   nullptr, IID_PPV_ARGS(&commandList)));
    auto grCL = new GrD3DCopyCommandList(std::move(allocator), std::move(commandList));
    return std::unique_ptr<GrD3DCopyCommandList>(grCL);
}

GrD3DCopyCommandList::GrD3DCopyCommandList(gr_cp<ID3D12CommandAllocator> allocator,
                                           gr_cp<ID3D12GraphicsCommandList> commandList)
        : GrD3DCommandList(std::move(allocator), std::move(commandList)) {}

// ============================================================================
// 10. GrD3DResourceProvider (`GrD3DResourceProvider.cpp`)
// ============================================================================

GrD3DResourceProvider::GrD3DResourceProvider(GrD3DGpu* gpu)
        : fGpu(gpu)
        , fCpuDescriptorManager(gpu)
        , fDescriptorTableManager(gpu)
        , fPipelineStateCache(new PipelineStateCache(gpu))
        , fShaderResourceDescriptorTableCache(gpu)
        , fSamplerDescriptorTableCache(gpu) {}

void GrD3DResourceProvider::destroyResources() {
    fSamplers.reset();
    fPipelineStateCache->release();
}

std::unique_ptr<GrD3DDirectCommandList> GrD3DResourceProvider::findOrCreateDirectCommandList() {
    if (fAvailableDirectCommandLists.size()) {
        std::unique_ptr<GrD3DDirectCommandList> list =
                std::move(fAvailableDirectCommandLists.back());
        fAvailableDirectCommandLists.pop_back();
        return list;
    }
    return GrD3DDirectCommandList::Make(fGpu);
}

void GrD3DResourceProvider::recycleDirectCommandList(
        std::unique_ptr<GrD3DDirectCommandList> commandList) {
    commandList->reset();
    fAvailableDirectCommandLists.push_back(std::move(commandList));
}

sk_sp<GrD3DRootSignature> GrD3DResourceProvider::findOrCreateRootSignature(int numTextureSamplers,
                                                                           int numUAVs) {
    for (int i = 0; i < fRootSignatures.size(); ++i) {
        if (fRootSignatures[i]->isCompatible(numTextureSamplers, numUAVs)) {
            return fRootSignatures[i];
        }
    }

    auto rootSig = GrD3DRootSignature::Make(fGpu, numTextureSamplers, numUAVs);
    if (!rootSig) {
        return nullptr;
    }
    fRootSignatures.push_back(rootSig);
    return rootSig;
}

sk_sp<GrD3DCommandSignature> GrD3DResourceProvider::findOrCreateCommandSignature(
        GrD3DCommandSignature::ForIndexed indexed, unsigned int slot) {
    for (int i = 0; i < fCommandSignatures.size(); ++i) {
        if (fCommandSignatures[i]->isCompatible(indexed, slot)) {
            return fCommandSignatures[i];
        }
    }

    auto commandSig = GrD3DCommandSignature::Make(fGpu, indexed, slot);
    if (!commandSig) {
        return nullptr;
    }
    fCommandSignatures.push_back(commandSig);
    return commandSig;
}

GrD3DDescriptorHeap::CPUHandle GrD3DResourceProvider::createRenderTargetView(
        ID3D12Resource* textureResource) {
    return fCpuDescriptorManager.createRenderTargetView(fGpu, textureResource);
}

void GrD3DResourceProvider::recycleRenderTargetView(
        const GrD3DDescriptorHeap::CPUHandle& rtvDescriptor) {
    fCpuDescriptorManager.recycleRenderTargetView(rtvDescriptor);
}

GrD3DDescriptorHeap::CPUHandle GrD3DResourceProvider::createDepthStencilView(
        ID3D12Resource* textureResource) {
    return fCpuDescriptorManager.createDepthStencilView(fGpu, textureResource);
}

void GrD3DResourceProvider::recycleDepthStencilView(
        const GrD3DDescriptorHeap::CPUHandle& dsvDescriptor) {
    fCpuDescriptorManager.recycleDepthStencilView(dsvDescriptor);
}

GrD3DDescriptorHeap::CPUHandle GrD3DResourceProvider::createConstantBufferView(
        ID3D12Resource* bufferResource, size_t offset, size_t size) {
    return fCpuDescriptorManager.createConstantBufferView(fGpu, bufferResource, offset, size);
}

GrD3DDescriptorHeap::CPUHandle GrD3DResourceProvider::createShaderResourceView(
        ID3D12Resource* resource, unsigned int highestMip, unsigned int mipLevels) {
    return fCpuDescriptorManager.createShaderResourceView(fGpu, resource, highestMip, mipLevels);
}

GrD3DDescriptorHeap::CPUHandle GrD3DResourceProvider::createUnorderedAccessView(
        ID3D12Resource* resource, unsigned int mipSlice) {
    return fCpuDescriptorManager.createUnorderedAccessView(fGpu, resource, mipSlice);
}

void GrD3DResourceProvider::recycleShaderView(const GrD3DDescriptorHeap::CPUHandle& view) {
    fCpuDescriptorManager.recycleShaderView(view);
}

D3D12_CPU_DESCRIPTOR_HANDLE GrD3DResourceProvider::findOrCreateCompatibleSampler(
        const GrSamplerState& params) {
    uint32_t key = params.asKey(/*anisoIsOrthogonal=*/false);
    D3D12_CPU_DESCRIPTOR_HANDLE* samplerPtr = fSamplers.find(key);
    if (samplerPtr) {
        return *samplerPtr;
    }

    GaneshD3dGpuSamplerDescPlan plan = skia_rs_ganesh_d3d_gpu_plan_sampler_desc(
            static_cast<uint8_t>(params.wrapModeX()),
            static_cast<uint8_t>(params.wrapModeY()),
            static_cast<int32_t>(params.filter()),
            static_cast<int32_t>(params.mipmapMode()),
            params.isAniso(),
            static_cast<uint32_t>(params.maxAniso()));

    D3D12_CPU_DESCRIPTOR_HANDLE sampler =
            fCpuDescriptorManager
                    .createSampler(fGpu,
                                   static_cast<D3D12_FILTER>(plan.filter),
                                   plan.max_lod,
                                   plan.max_anisotropy,
                                   static_cast<D3D12_TEXTURE_ADDRESS_MODE>(plan.address_mode_u),
                                   static_cast<D3D12_TEXTURE_ADDRESS_MODE>(plan.address_mode_v))
                    .fHandle;
    fSamplers.set(key, sampler);
    return sampler;
}

sk_sp<GrD3DDescriptorTable> GrD3DResourceProvider::findOrCreateShaderViewTable(
        const std::vector<D3D12_CPU_DESCRIPTOR_HANDLE>& shaderViews) {
    auto createFunc = [this](GrD3DGpu* gpu, unsigned int numDesc) {
        return this->fDescriptorTableManager.createShaderViewTable(gpu, numDesc);
    };
    return fShaderResourceDescriptorTableCache.findOrCreateDescTable(shaderViews, createFunc);
}

sk_sp<GrD3DDescriptorTable> GrD3DResourceProvider::findOrCreateSamplerTable(
        const std::vector<D3D12_CPU_DESCRIPTOR_HANDLE>& samplers) {
    auto createFunc = [this](GrD3DGpu* gpu, unsigned int numDesc) {
        return this->fDescriptorTableManager.createSamplerTable(gpu, numDesc);
    };
    return fSamplerDescriptorTableCache.findOrCreateDescTable(samplers, createFunc);
}

GrD3DPipelineState* GrD3DResourceProvider::findOrCreateCompatiblePipelineState(
        GrD3DRenderTarget* rt, const GrProgramInfo& info) {
    return fPipelineStateCache->refPipelineState(rt, info);
}

sk_sp<GrD3DPipeline> GrD3DResourceProvider::findOrCreateMipmapPipeline() {
    if (!fMipmapPipeline) {
        const char* shader = skia_rs_ganesh_d3d_gpu_mipmap_compute_shader_hlsl();
        sk_sp<GrD3DRootSignature> rootSig = this->findOrCreateRootSignature(1, 1);
        fMipmapPipeline =
                GrD3DPipelineStateBuilder::MakeComputePipeline(fGpu, rootSig.get(), shader);
    }
    return fMipmapPipeline;
}

D3D12_GPU_VIRTUAL_ADDRESS GrD3DResourceProvider::uploadConstantData(void* data, size_t size) {
    size_t paddedSize = skia_rs_ganesh_d3d_gpu_plan_constant_upload_size(size);
    GrRingBuffer::Slice slice = fGpu->uniformsRingBuffer()->suballocate(paddedSize);
    char* destPtr = static_cast<char*>(slice.fBuffer->map()) + slice.fOffset;
    std::memcpy(destPtr, data, size);

    GrD3DBuffer* d3dBuffer = static_cast<GrD3DBuffer*>(slice.fBuffer);
    D3D12_GPU_VIRTUAL_ADDRESS gpuAddress = d3dBuffer->d3dResource()->GetGPUVirtualAddress();
    return skia_rs_ganesh_d3d_gpu_compute_constant_gpu_address(gpuAddress, slice.fOffset);
}

void GrD3DResourceProvider::prepForSubmit() {
    fDescriptorTableManager.prepForSubmit(fGpu);
    fShaderResourceDescriptorTableCache.release();
    fSamplerDescriptorTableCache.release();
}

#ifdef GR_PIPELINE_STATE_CACHE_STATS
static const bool c_DisplayD3DPipelineCache{false};
#endif

struct GrD3DResourceProvider::PipelineStateCache::Entry {
    Entry(GrD3DGpu* gpu, std::unique_ptr<GrD3DPipelineState> pipelineState)
            : fGpu(gpu), fPipelineState(std::move(pipelineState)) {}

    GrD3DGpu* fGpu;
    std::unique_ptr<GrD3DPipelineState> fPipelineState;
};

GrD3DResourceProvider::PipelineStateCache::PipelineStateCache(GrD3DGpu* gpu)
        : fMap(gpu->getContext()->priv().options().fRuntimeProgramCacheSize)
        , fGpu(gpu)
#ifdef GR_PIPELINE_STATE_CACHE_STATS
        , fTotalRequests(0)
        , fCacheMisses(0)
#endif
{
}

GrD3DResourceProvider::PipelineStateCache::~PipelineStateCache() {
#ifdef GR_PIPELINE_STATE_CACHE_STATS
    if (c_DisplayD3DPipelineCache) {
        float missPct = skia_rs_ganesh_d3d_gpu_pipeline_cache_miss_percent(
                static_cast<uint64_t>(fTotalRequests), static_cast<uint64_t>(fCacheMisses));
        SkDebugf("--- Pipeline State Cache ---\n");
        SkDebugf("Total requests: %d\n", fTotalRequests);
        SkDebugf("Cache misses: %d\n", fCacheMisses);
        SkDebugf("Cache miss %%: %f\n", missPct);
        SkDebugf("---------------------\n");
    }
#endif
}

void GrD3DResourceProvider::PipelineStateCache::release() {
    fMap.reset();
}

GrD3DPipelineState* GrD3DResourceProvider::PipelineStateCache::refPipelineState(
        GrD3DRenderTarget* renderTarget, const GrProgramInfo& programInfo) {
#ifdef GR_PIPELINE_STATE_CACHE_STATS
    ++fTotalRequests;
#endif

    const GrCaps* caps = fGpu->caps();
    GrProgramDesc desc = caps->makeDesc(renderTarget, programInfo);
    if (!desc.isValid()) {
        GrCapsDebugf(fGpu->caps(), "Failed to build d3d program descriptor!\n");
        return nullptr;
    }

    std::unique_ptr<Entry>* entry = fMap.find(desc);
    if (!entry) {
#ifdef GR_PIPELINE_STATE_CACHE_STATS
        ++fCacheMisses;
#endif
        std::unique_ptr<GrD3DPipelineState> pipelineState =
                GrD3DPipelineStateBuilder::MakePipelineState(fGpu, renderTarget, desc, programInfo);
        if (!pipelineState) {
            return nullptr;
        }
        entry = fMap.insert(
                desc, std::unique_ptr<Entry>(new Entry(fGpu, std::move(pipelineState))));
        return ((*entry)->fPipelineState).get();
    }
    return ((*entry)->fPipelineState).get();
}

void GrD3DResourceProvider::PipelineStateCache::markPipelineStateUniformsDirty() {
    fMap.foreach ([](const GrProgramDesc*, std::unique_ptr<Entry>* entry) {
        (*entry)->fPipelineState->markUniformsDirty();
    });
}

void GrD3DResourceProvider::DescriptorTableCache::release() {
    fMap.reset();
}

sk_sp<GrD3DDescriptorTable> GrD3DResourceProvider::DescriptorTableCache::findOrCreateDescTable(
        const std::vector<D3D12_CPU_DESCRIPTOR_HANDLE>& cpuDescriptors,
        std::function<sk_sp<GrD3DDescriptorTable>(GrD3DGpu*, unsigned int numDesc)> createFunc) {
    sk_sp<GrD3DDescriptorTable>* entry = fMap.find(cpuDescriptors);
    if (entry) {
        return *entry;
    }

    unsigned int numDescriptors = static_cast<unsigned int>(cpuDescriptors.size());
    SkASSERT(numDescriptors <= kRangeSizesCount);
    sk_sp<GrD3DDescriptorTable> descTable = createFunc(fGpu, numDescriptors);
    fGpu->device()->CopyDescriptors(1, descTable->baseCpuDescriptorPtr(), &numDescriptors,
                                    numDescriptors, cpuDescriptors.data(), fRangeSizes,
                                    descTable->type());
    entry = fMap.insert(cpuDescriptors, std::move(descTable));
    return *entry;
}

// ============================================================================
// 11. GrD3DGpu (`GrD3DGpu.cpp`)
// ============================================================================

GrThreadSafePipelineBuilder* GrD3DGpu::pipelineBuilder() { return nullptr; }

sk_sp<GrThreadSafePipelineBuilder> GrD3DGpu::refPipelineBuilder() { return nullptr; }

std::unique_ptr<GrGpu> GrD3DGpu::Make(const GrD3DBackendContext& backendContext,
                                      const GrContextOptions& contextOptions,
                                      GrDirectContext* direct) {
    sk_sp<GrD3DMemoryAllocator> memoryAllocator = backendContext.fMemoryAllocator;
    if (!memoryAllocator) {
        memoryAllocator = GrD3DAMDMemoryAllocator::Make(
                backendContext.fAdapter.get(), backendContext.fDevice.get());
    }
    if (!memoryAllocator) {
        SkDEBUGFAIL("No supplied Direct3D memory allocator and unable to create one internally.");
        return nullptr;
    }

    return std::unique_ptr<GrGpu>(
            new GrD3DGpu(direct, contextOptions, backendContext, std::move(memoryAllocator)));
}

static const int kDefaultOutstandingAllocCnt = 8;
constexpr int kConstantAlignment = 256;

GrD3DGpu::GrD3DGpu(GrDirectContext* direct,
                   const GrContextOptions& contextOptions,
                   const GrD3DBackendContext& backendContext,
                   sk_sp<GrD3DMemoryAllocator> allocator)
        : INHERITED(direct)
        , fDevice(backendContext.fDevice)
        , fQueue(backendContext.fQueue)
        , fMemoryAllocator(std::move(allocator))
        , fResourceProvider(this)
        , fStagingBufferManager(this)
        , fConstantsRingBuffer(this, 128 * 1024, kConstantAlignment, GrGpuBufferType::kVertex)
        , fOutstandingCommandLists(sizeof(OutstandingCommandList), kDefaultOutstandingAllocCnt) {
    this->initCaps(sk_make_sp<GrD3DCaps>(
            contextOptions, backendContext.fAdapter.get(), backendContext.fDevice.get()));

    GpuSubmissionTable::Instance().create(this);

    fCurrentDirectCommandList = fResourceProvider.findOrCreateDirectCommandList();
    SkASSERT(fCurrentDirectCommandList);

    SkASSERT(fCurrentFenceValue == 0);
    GR_D3D_CALL_ERRCHECK(
            fDevice->CreateFence(fCurrentFenceValue, D3D12_FENCE_FLAG_NONE, IID_PPV_ARGS(&fFence)));

#if defined(GPU_TEST_UTILS)
    HRESULT getAnalysis = DXGIGetDebugInterface1(0, IID_PPV_ARGS(&fGraphicsAnalysis));
    if (FAILED(getAnalysis)) {
        fGraphicsAnalysis = nullptr;
    }
#endif
}

GrD3DGpu::~GrD3DGpu() {
    this->destroyResources();
    GpuSubmissionTable::Instance().remove(this);
}

void GrD3DGpu::destroyResources() {
    if (fCurrentDirectCommandList) {
        fCurrentDirectCommandList->close();
        fCurrentDirectCommandList->reset();
    }

    this->waitForQueueCompletion();

    SkDEBUGCODE(uint64_t fenceValue = fFence->GetCompletedValue();)

    while (!fOutstandingCommandLists.empty()) {
        OutstandingCommandList* list = (OutstandingCommandList*)fOutstandingCommandLists.front();
        SkASSERT(list->fFenceValue <= fenceValue);
        list->~OutstandingCommandList();
        fOutstandingCommandLists.pop_front();
    }

    fStagingBufferManager.reset();
    fResourceProvider.destroyResources();
}

GrOpsRenderPass* GrD3DGpu::onGetOpsRenderPass(
        GrRenderTarget* rt,
        bool /*useMSAASurface*/,
        GrAttachment*,
        GrSurfaceOrigin origin,
        const SkIRect& bounds,
        const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
        const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo,
        const TArray<GrSurfaceProxy*, true>& sampledProxies,
        GrXferBarrierFlags renderPassXferBarriers) {
    if (!fCachedOpsRenderPass) {
        fCachedOpsRenderPass.reset(new GrD3DOpsRenderPass(this));
    }

    if (!fCachedOpsRenderPass->set(rt, origin, bounds, colorInfo, stencilInfo, sampledProxies)) {
        return nullptr;
    }
    return fCachedOpsRenderPass.get();
}

bool GrD3DGpu::submitDirectCommandList(SyncQueue sync) {
    SkASSERT(fCurrentDirectCommandList);

    fResourceProvider.prepForSubmit();
    for (int i = 0; i < fMipmapCPUDescriptors.size(); ++i) {
        fResourceProvider.recycleShaderView(fMipmapCPUDescriptors[i]);
    }
    fMipmapCPUDescriptors.clear();

    GrD3DDirectCommandList::SubmitResult sResult = fCurrentDirectCommandList->submit(fQueue.get());
    auto* tracker = GpuSubmissionTable::Instance().get(this);
    GaneshD3dGpuSubmitActionPlan plan = skia_rs_ganesh_d3d_gpu_submission_on_submitted(
            tracker,
            static_cast<int32_t>(sResult),
            sync == SyncQueue::kForce,
            reinterpret_cast<uint64_t>(fCurrentDirectCommandList.get()));

    if (plan.mark_pipeline_uniforms_dirty) {
        fResourceProvider.markPipelineStateUniformsDirty();
    }

    if (plan.signal_fence) {
        fCurrentFenceValue = plan.new_fence_value;
        GR_D3D_CALL_ERRCHECK(fQueue->Signal(fFence.get(), fCurrentFenceValue));
    }

    if (plan.enqueue_outstanding) {
        new (fOutstandingCommandLists.push_back())
                OutstandingCommandList(std::move(fCurrentDirectCommandList), fCurrentFenceValue);
    }

    if (plan.wait_for_queue) {
        this->waitForQueueCompletion();
    }

    if (plan.replace_current_command_list) {
        fCurrentDirectCommandList = fResourceProvider.findOrCreateDirectCommandList();
    }

    if (plan.check_finished_command_lists) {
        this->checkForFinishedCommandLists();
    }

    SkASSERT(fCurrentDirectCommandList);
    return plan.return_value;
}

void GrD3DGpu::checkForFinishedCommandLists() {
    uint64_t currentFenceValue = fFence->GetCompletedValue();

    OutstandingCommandList* front = (OutstandingCommandList*)fOutstandingCommandLists.front();
    while (front && front->fFenceValue <= currentFenceValue) {
        std::unique_ptr<GrD3DDirectCommandList> currList(std::move(front->fCommandList));
        front->~OutstandingCommandList();
        fOutstandingCommandLists.pop_front();
        fResourceProvider.recycleDirectCommandList(std::move(currList));
        front = (OutstandingCommandList*)fOutstandingCommandLists.front();
    }
}

void GrD3DGpu::waitForQueueCompletion() {
    auto* tracker = GpuSubmissionTable::Instance().get(this);
    uint64_t completed = fFence->GetCompletedValue();
    bool needsWait = tracker
                             ? skia_rs_ganesh_d3d_gpu_submission_needs_wait(tracker, completed)
                             : (completed < fCurrentFenceValue);
    if (needsWait) {
        HANDLE fenceEvent = CreateEvent(nullptr, FALSE, FALSE, nullptr);
        SkASSERT(fenceEvent);
        GR_D3D_CALL_ERRCHECK(fFence->SetEventOnCompletion(fCurrentFenceValue, fenceEvent));
        WaitForSingleObject(fenceEvent, INFINITE);
        CloseHandle(fenceEvent);
    }
}

void GrD3DGpu::submit(GrOpsRenderPass* renderPass) {
    SkASSERT(fCachedOpsRenderPass.get() == renderPass);
    fCachedOpsRenderPass->submit();
    fCachedOpsRenderPass.reset();
}

void GrD3DGpu::endRenderPass(GrRenderTarget* target,
                             GrSurfaceOrigin origin,
                             const SkIRect& bounds) {
    this->didWriteToSurface(target, origin, &bounds);
}

void GrD3DGpu::addFinishedCallback(sk_sp<skgpu::RefCntedCallback> finishedCallback) {
    SkASSERT(finishedCallback);
    OutstandingCommandList* back = (OutstandingCommandList*)fOutstandingCommandLists.back();
    if (back) {
        back->fCommandList->addFinishedCallback(finishedCallback);
    }
    fCurrentDirectCommandList->addFinishedCallback(std::move(finishedCallback));
}

sk_sp<GrD3DTexture> GrD3DGpu::createD3DTexture(SkISize dimensions,
                                               DXGI_FORMAT dxgiFormat,
                                               GrRenderable renderable,
                                               int renderTargetSampleCnt,
                                               skgpu::Budgeted budgeted,
                                               GrProtected isProtected,
                                               int mipLevelCount,
                                               GrMipmapStatus mipmapStatus,
                                               std::string_view label) {
    SkASSERT(mipLevelCount > 0);
    GaneshD3dGpuTextureDescPlan plan = skia_rs_ganesh_d3d_gpu_plan_create_d3d_texture(
            dimensions.width(),
            dimensions.height(),
            static_cast<uint32_t>(dxgiFormat),
            renderable == GrRenderable::kYes,
            mipLevelCount);
    D3D12_RESOURCE_DESC resourceDesc = resource_desc_from_gpu_plan(plan);

    if (renderable == GrRenderable::kYes) {
        return GrD3DTextureRenderTarget::MakeNewTextureRenderTarget(
                this, budgeted, dimensions, renderTargetSampleCnt, resourceDesc, isProtected,
                mipmapStatus, label);
    } else {
        return GrD3DTexture::MakeNewTexture(
                this, budgeted, dimensions, resourceDesc, isProtected, mipmapStatus, label);
    }
}

sk_sp<GrTexture> GrD3DGpu::onCreateTexture(SkISize dimensions,
                                           const GrBackendFormat& format,
                                           GrRenderable renderable,
                                           int renderTargetSampleCnt,
                                           skgpu::Budgeted budgeted,
                                           GrProtected isProtected,
                                           int mipLevelCount,
                                           uint32_t levelClearMask,
                                           std::string_view label) {
    DXGI_FORMAT dxgiFormat = GrBackendFormats::AsDxgiFormat(format);
    SkASSERT(!GrDxgiFormatIsCompressed(dxgiFormat));

    GrMipmapStatus mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_ganesh_d3d_gpu_compute_new_texture_mipmap_status(mipLevelCount, false));

    sk_sp<GrD3DTexture> tex = this->createD3DTexture(dimensions, dxgiFormat, renderable,
                                                     renderTargetSampleCnt, budgeted, isProtected,
                                                     mipLevelCount, mipmapStatus, label);
    if (!tex) {
        return nullptr;
    }
    (void)levelClearMask;
    return std::move(tex);
}

sk_sp<GrTexture> GrD3DGpu::onCreateCompressedTexture(SkISize dimensions,
                                                     const GrBackendFormat& format,
                                                     skgpu::Budgeted budgeted,
                                                     skgpu::Mipmapped mipmapped,
                                                     GrProtected isProtected,
                                                     const void* data,
                                                     size_t dataSize) {
    DXGI_FORMAT dxgiFormat = GrBackendFormats::AsDxgiFormat(format);
    SkASSERT(GrDxgiFormatIsCompressed(dxgiFormat));

    SkDEBUGCODE(SkTextureCompressionType compression = GrBackendFormatToCompressionType(format));
    SkASSERT(dataSize == SkCompressedFormatDataSize(
                                 compression, dimensions, mipmapped == skgpu::Mipmapped::kYes));

    int mipLevelCount = static_cast<int>(skia_rs_ganesh_d3d_gpu_compute_mipmap_level_count(
            dimensions.width(), dimensions.height(), mipmapped == skgpu::Mipmapped::kYes));
    GrMipmapStatus mipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_ganesh_d3d_gpu_compute_new_texture_mipmap_status(mipLevelCount, true));

    sk_sp<GrD3DTexture> d3dTex = this->createD3DTexture(
            dimensions,
            dxgiFormat,
            GrRenderable::kNo,
            1,
            budgeted,
            isProtected,
            mipLevelCount,
            mipmapStatus,
            /*label=*/"D3DGpu_CreateCompressedTexture");
    if (!d3dTex) {
        return nullptr;
    }

    ID3D12Resource* d3dResource = d3dTex->d3dResource();
    SkASSERT(d3dResource);
    D3D12_RESOURCE_DESC desc = d3dResource->GetDesc();
    SkASSERT(1 == mipLevelCount || mipLevelCount == (int)desc.MipLevels);

    AutoTMalloc<D3D12_PLACED_SUBRESOURCE_FOOTPRINT> placedFootprints(mipLevelCount);
    AutoTMalloc<UINT> numRows(mipLevelCount);
    AutoTMalloc<UINT64> rowSizeInBytes(mipLevelCount);
    UINT64 combinedBufferSize;
    desc.Width = dimensions.width();
    desc.Height = dimensions.height();
    fDevice->GetCopyableFootprints(&desc, 0, mipLevelCount, 0, placedFootprints.get(),
                                   numRows.get(), rowSizeInBytes.get(), &combinedBufferSize);
    SkASSERT(combinedBufferSize);

    GrStagingBufferManager::Slice slice = fStagingBufferManager.allocateStagingBufferSlice(
            combinedBufferSize, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT);
    if (!slice.fBuffer) {
        return nullptr;
    }

    char* bufferData = static_cast<char*>(slice.fOffsetMapPtr);
    copy_compressed_data(bufferData, desc.Format, placedFootprints.get(), numRows.get(),
                         rowSizeInBytes.get(), data, mipLevelCount);

    for (int i = 0; i < mipLevelCount; ++i) {
        placedFootprints[i].Offset += slice.fOffset;
    }

    ID3D12Resource* d3dBuffer = static_cast<GrD3DBuffer*>(slice.fBuffer)->d3dResource();
    fCurrentDirectCommandList->copyBufferToTexture(
            d3dBuffer, d3dTex.get(), mipLevelCount, placedFootprints.get(), 0, 0);

    return std::move(d3dTex);
}

bool GrD3DGpu::onCopySurface(GrSurface* dst,
                             const SkIRect& dstRect,
                             GrSurface* src,
                             const SkIRect& srcRect,
                             GrSamplerState::Filter) {
    int dstSampleCnt = get_surface_sample_cnt(dst);
    int srcSampleCnt = get_surface_sample_cnt(src);

    GrD3DTextureResource* dstTexResource;
    GrD3DTextureResource* srcTexResource;
    if (GrRenderTarget* dstRT = dst->asRenderTarget()) {
        GrD3DRenderTarget* d3dRT = static_cast<GrD3DRenderTarget*>(dstRT);
        dstTexResource = d3dRT->numSamples() > 1 ? d3dRT->msaaTextureResource() : d3dRT;
    } else {
        SkASSERT(dst->asTexture());
        dstTexResource = static_cast<GrD3DTexture*>(dst->asTexture());
    }
    if (GrRenderTarget* srcRT = src->asRenderTarget()) {
        GrD3DRenderTarget* d3dRT = static_cast<GrD3DRenderTarget*>(srcRT);
        srcTexResource = d3dRT->numSamples() > 1 ? d3dRT->msaaTextureResource() : d3dRT;
    } else {
        SkASSERT(src->asTexture());
        srcTexResource = static_cast<GrD3DTexture*>(src->asTexture());
    }

    int32_t strategy = skia_rs_ganesh_d3d_gpu_plan_copy_surface(
            dstRect.width(), dstRect.height(),
            srcRect.width(), srcRect.height(),
            src->isProtected(), dst->isProtected(),
            static_cast<uint32_t>(dstTexResource->dxgiFormat()), dstSampleCnt,
            static_cast<uint32_t>(srcTexResource->dxgiFormat()), srcSampleCnt);

    const SkIPoint dstPoint = dstRect.topLeft();
    if (strategy == 1) {
        this->copySurfaceAsResolve(dst, src, srcRect, dstPoint);
        return true;
    }
    if (strategy == 2) {
        this->copySurfaceAsCopyTexture(dst, src, dstTexResource, srcTexResource, srcRect, dstPoint);
        return true;
    }
    return false;
}

void GrD3DGpu::copySurfaceAsCopyTexture(GrSurface* dst,
                                        GrSurface* src,
                                        GrD3DTextureResource* dstResource,
                                        GrD3DTextureResource* srcResource,
                                        const SkIRect& srcRect,
                                        const SkIPoint& dstPoint) {
#ifdef SK_DEBUG
    int dstSampleCnt = get_surface_sample_cnt(dst);
    int srcSampleCnt = get_surface_sample_cnt(src);
    DXGI_FORMAT dstFormat = dstResource->dxgiFormat();
    DXGI_FORMAT srcFormat = srcResource->dxgiFormat();
    SkASSERT(this->d3dCaps().canCopyTexture(dstFormat, dstSampleCnt, srcFormat, srcSampleCnt));
#endif
    if (src->isProtected() && !dst->isProtected()) {
        SkDebugf("Can't copy from protected memory to non-protected");
        return;
    }

    dstResource->setResourceState(this, D3D12_RESOURCE_STATE_COPY_DEST);
    srcResource->setResourceState(this, D3D12_RESOURCE_STATE_COPY_SOURCE);

    D3D12_TEXTURE_COPY_LOCATION dstLocation = {};
    dstLocation.pResource = dstResource->d3dResource();
    dstLocation.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    dstLocation.SubresourceIndex = 0;

    D3D12_TEXTURE_COPY_LOCATION srcLocation = {};
    srcLocation.pResource = srcResource->d3dResource();
    srcLocation.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    srcLocation.SubresourceIndex = 0;

    D3D12_BOX srcBox = {};
    srcBox.left = srcRect.fLeft;
    srcBox.top = srcRect.fTop;
    srcBox.right = srcRect.fRight;
    srcBox.bottom = srcRect.fBottom;
    srcBox.front = 0;
    srcBox.back = 1;
    fCurrentDirectCommandList->copyTextureRegionToTexture(dstResource->resource(),
                                                          &dstLocation,
                                                          dstPoint.fX,
                                                          dstPoint.fY,
                                                          srcResource->resource(),
                                                          &srcLocation,
                                                          &srcBox);

    SkIRect dstRect = SkIRect::MakeXYWH(dstPoint.fX, dstPoint.fY,
                                        srcRect.width(), srcRect.height());
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

void GrD3DGpu::copySurfaceAsResolve(GrSurface* dst,
                                    GrSurface* src,
                                    const SkIRect& srcRect,
                                    const SkIPoint& dstPoint) {
    GrD3DRenderTarget* srcRT = static_cast<GrD3DRenderTarget*>(src->asRenderTarget());
    SkASSERT(srcRT);

    this->resolveTexture(dst, dstPoint.fX, dstPoint.fY, srcRT, srcRect);
    SkIRect dstRect = SkIRect::MakeXYWH(dstPoint.fX, dstPoint.fY,
                                        srcRect.width(), srcRect.height());
    this->didWriteToSurface(dst, kTopLeft_GrSurfaceOrigin, &dstRect);
}

void GrD3DGpu::resolveTexture(GrSurface* dst,
                              int32_t dstX,
                              int32_t dstY,
                              GrD3DRenderTarget* src,
                              const SkIRect& srcIRect) {
    SkASSERT(dst);
    SkASSERT(src && src->numSamples() > 1 && src->msaaTextureResource());

    D3D12_RECT srcRect = {srcIRect.fLeft, srcIRect.fTop, srcIRect.fRight, srcIRect.fBottom};

    GrD3DTextureResource* dstTextureResource;
    if (GrRenderTarget* dstRT = dst->asRenderTarget()) {
        dstTextureResource = static_cast<GrD3DRenderTarget*>(dstRT);
    } else {
        SkASSERT(dst->asTexture());
        dstTextureResource = static_cast<GrD3DTexture*>(dst->asTexture());
    }

    dstTextureResource->setResourceState(this, D3D12_RESOURCE_STATE_RESOLVE_DEST);
    src->msaaTextureResource()->setResourceState(this, D3D12_RESOURCE_STATE_RESOLVE_SOURCE);

    fCurrentDirectCommandList->resolveSubresourceRegion(
            dstTextureResource, dstX, dstY, src->msaaTextureResource(), &srcRect);
}

void GrD3DGpu::onResolveRenderTarget(GrRenderTarget* target, const SkIRect& resolveRect) {
    SkASSERT(target->numSamples() > 1);
    GrD3DRenderTarget* rt = static_cast<GrD3DRenderTarget*>(target);
    SkASSERT(rt->msaaTextureResource() && rt != rt->msaaTextureResource());

    this->resolveTexture(target, resolveRect.fLeft, resolveRect.fTop, rt, resolveRect);
}

bool GrD3DGpu::onReadPixels(GrSurface* surface,
                            SkIRect rect,
                            GrColorType surfaceColorType,
                            GrColorType dstColorType,
                            void* buffer,
                            size_t rowBytes) {
    SkASSERT(surface);
    if (surfaceColorType != dstColorType) {
        return false;
    }

    GrD3DTextureResource* texResource = nullptr;
    if (GrD3DRenderTarget* rt = static_cast<GrD3DRenderTarget*>(surface->asRenderTarget())) {
        texResource = rt;
    } else {
        texResource = static_cast<GrD3DTexture*>(surface->asTexture());
    }
    if (!texResource) {
        return false;
    }

    D3D12_RESOURCE_DESC desc = texResource->d3dResource()->GetDesc();
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT placedFootprint;
    UINT64 transferTotalBytes;
    fDevice->GetCopyableFootprints(&desc, 0, 1, 0, &placedFootprint, nullptr, nullptr,
                                   &transferTotalBytes);
    SkASSERT(transferTotalBytes);
    GrResourceProvider* resourceProvider = this->getContext()->priv().resourceProvider();
    sk_sp<GrGpuBuffer> transferBuffer = resourceProvider->createBuffer(
            transferTotalBytes,
            GrGpuBufferType::kXferGpuToCpu,
            kDynamic_GrAccessPattern,
            GrResourceProvider::ZeroInit::kNo);
    if (!transferBuffer) {
        return false;
    }

    this->readOrTransferPixels(texResource, rect, transferBuffer, placedFootprint);
    this->submitDirectCommandList(SyncQueue::kForce);

    size_t bpp = GrColorTypeBytesPerPixel(dstColorType);
    if (GrDxgiFormatBytesPerBlock(texResource->dxgiFormat()) != bpp) {
        return false;
    }
    size_t tightRowBytes = bpp * rect.width();

    const void* mappedMemory = transferBuffer->map();
    if (!mappedMemory) {
        return false;
    }

    SkRectMemcpy(buffer, rowBytes, mappedMemory, placedFootprint.Footprint.RowPitch, tightRowBytes,
                 rect.height());

    transferBuffer->unmap();
    return true;
}

void GrD3DGpu::readOrTransferPixels(GrD3DTextureResource* texResource,
                                    SkIRect rect,
                                    sk_sp<GrGpuBuffer> transferBuffer,
                                    const D3D12_PLACED_SUBRESOURCE_FOOTPRINT& placedFootprint) {
    D3D12_TEXTURE_COPY_LOCATION srcLocation = {};
    srcLocation.pResource = texResource->d3dResource();
    SkASSERT(srcLocation.pResource);
    srcLocation.Type = D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX;
    srcLocation.SubresourceIndex = 0;

    D3D12_BOX srcBox = {};
    srcBox.left = rect.left();
    srcBox.top = rect.top();
    srcBox.right = rect.right();
    srcBox.bottom = rect.bottom();
    srcBox.front = 0;
    srcBox.back = 1;

    D3D12_TEXTURE_COPY_LOCATION dstLocation = {};
    dstLocation.Type = D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT;
    dstLocation.PlacedFootprint = placedFootprint;
    GrD3DBuffer* d3dBuf = static_cast<GrD3DBuffer*>(transferBuffer.get());
    dstLocation.pResource = d3dBuf->d3dResource();

    texResource->setResourceState(this, D3D12_RESOURCE_STATE_COPY_SOURCE);
    fCurrentDirectCommandList->copyTextureRegionToBuffer(
            transferBuffer, &dstLocation, 0, 0, texResource->resource(), &srcLocation, &srcBox);
}

bool GrD3DGpu::onWritePixels(GrSurface* surface,
                             SkIRect rect,
                             GrColorType surfaceColorType,
                             GrColorType srcColorType,
                             const GrMipLevel texels[],
                             int mipLevelCount,
                             bool prepForTexSampling) {
    GrD3DTexture* d3dTex = static_cast<GrD3DTexture*>(surface->asTexture());
    if (!d3dTex) {
        return false;
    }
    if (!mipLevelCount || !texels[0].fPixels) {
        return false;
    }

    SkASSERT(!GrDxgiFormatIsCompressed(d3dTex->dxgiFormat()));
    d3dTex->setResourceState(this, D3D12_RESOURCE_STATE_COPY_DEST);

    SkASSERT(mipLevelCount <= d3dTex->maxMipmapLevel() + 1);
    bool success = this->uploadToTexture(d3dTex, rect, srcColorType, texels, mipLevelCount);

    if (prepForTexSampling) {
        d3dTex->setResourceState(this, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
    }
    return success;
}

bool GrD3DGpu::uploadToTexture(GrD3DTexture* tex,
                               SkIRect rect,
                               GrColorType colorType,
                               const GrMipLevel* texels,
                               int mipLevelCount) {
    SkASSERT(this->d3dCaps().isFormatTexturable(tex->dxgiFormat()));
    SkASSERT(mipLevelCount == 1 || rect == SkIRect::MakeSize(tex->dimensions()));
    SkASSERT(mipLevelCount == 1 || mipLevelCount == (tex->maxMipmapLevel() + 1));

    if (rect.isEmpty()) {
        return false;
    }

    SkASSERT(this->d3dCaps().surfaceSupportsWritePixels(tex));
    SkASSERT(this->d3dCaps().areColorTypeAndFormatCompatible(colorType, tex->backendFormat()));

    ID3D12Resource* d3dResource = tex->d3dResource();
    SkASSERT(d3dResource);
    D3D12_RESOURCE_DESC desc = d3dResource->GetDesc();
    SkASSERT(1 == mipLevelCount || mipLevelCount == (int)desc.MipLevels);

    if (1 == mipLevelCount && !texels[0].fPixels) {
        return true;
    }
    for (int i = 0; i < mipLevelCount; ++i) {
        if (!texels[i].fPixels) {
            return false;
        }
    }

    AutoTMalloc<D3D12_PLACED_SUBRESOURCE_FOOTPRINT> placedFootprints(mipLevelCount);
    UINT64 combinedBufferSize;
    desc.Width = rect.width();
    desc.Height = rect.height();
    fDevice->GetCopyableFootprints(&desc, 0, mipLevelCount, 0, placedFootprints.get(), nullptr,
                                   nullptr, &combinedBufferSize);
    size_t bpp = GrColorTypeBytesPerPixel(colorType);
    SkASSERT(combinedBufferSize);

    GrStagingBufferManager::Slice slice = fStagingBufferManager.allocateStagingBufferSlice(
            combinedBufferSize, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT);
    if (!slice.fBuffer) {
        return false;
    }

    char* bufferData = static_cast<char*>(slice.fOffsetMapPtr);

    AutoSTArray<16, GaneshD3dGpuUploadMipStep> steps(mipLevelCount);
    size_t stepCount = skia_rs_ganesh_d3d_gpu_plan_upload_mip_steps(
            rect.width(), rect.height(), bpp, mipLevelCount, steps.get(), mipLevelCount);
    for (size_t lvl = 0; lvl < stepCount; ++lvl) {
        if (texels[lvl].fPixels) {
            char* dst = bufferData + placedFootprints[lvl].Offset;
            const char* src = static_cast<const char*>(texels[lvl].fPixels);
            SkRectMemcpy(dst, placedFootprints[lvl].Footprint.RowPitch, src,
                         texels[lvl].fRowBytes, steps[lvl].trim_row_bytes, steps[lvl].height);
        }
    }

    for (int i = 0; i < mipLevelCount; ++i) {
        placedFootprints[i].Offset += slice.fOffset;
    }

    ID3D12Resource* d3dBuffer = static_cast<GrD3DBuffer*>(slice.fBuffer)->d3dResource();
    fCurrentDirectCommandList->copyBufferToTexture(
            d3dBuffer, tex, mipLevelCount, placedFootprints.get(), rect.left(), rect.top());

    if (mipLevelCount < (int)desc.MipLevels) {
        tex->markMipmapsDirty();
    }
    return true;
}

bool GrD3DGpu::onTransferFromBufferToBuffer(sk_sp<GrGpuBuffer> src,
                                            size_t srcOffset,
                                            sk_sp<GrGpuBuffer> dst,
                                            size_t dstOffset,
                                            size_t size) {
    if (!this->currentCommandList()) {
        return false;
    }

    sk_sp<GrD3DBuffer> d3dSrc(static_cast<GrD3DBuffer*>(src.release()));
    sk_sp<GrD3DBuffer> d3dDst(static_cast<GrD3DBuffer*>(dst.release()));

    fCurrentDirectCommandList->copyBufferToBuffer(
            std::move(d3dDst), dstOffset, d3dSrc->d3dResource(), srcOffset, size);
    this->currentCommandList()->addGrBuffer(std::move(d3dSrc));
    return true;
}

bool GrD3DGpu::onTransferPixelsTo(GrTexture* texture,
                                  SkIRect rect,
                                  GrColorType surfaceColorType,
                                  GrColorType bufferColorType,
                                  sk_sp<GrGpuBuffer> transferBuffer,
                                  size_t bufferOffset,
                                  size_t rowBytes) {
    if (!this->currentCommandList() || !transferBuffer) {
        return false;
    }

    size_t bpp = GrColorTypeBytesPerPixel(bufferColorType);
    if (GrBackendFormatBytesPerPixel(texture->backendFormat()) != bpp) {
        return false;
    }

    if (!skia_rs_ganesh_d3d_gpu_is_transfer_offset_aligned(bufferOffset)) {
        return false;
    }

    GrD3DTexture* d3dTex = static_cast<GrD3DTexture*>(texture);
    if (!d3dTex) {
        return false;
    }

    SkDEBUGCODE(DXGI_FORMAT format = d3dTex->dxgiFormat());
    SkASSERT(!GrDxgiFormatIsCompressed(format));
    SkASSERT(GrDxgiFormatBytesPerBlock(format) == GrColorTypeBytesPerPixel(bufferColorType));
    SkASSERT(SkIRect::MakeSize(texture->dimensions()).contains(rect));

    D3D12_PLACED_SUBRESOURCE_FOOTPRINT placedFootprint = {};
    ID3D12Resource* d3dResource = d3dTex->d3dResource();
    SkASSERT(d3dResource);
    D3D12_RESOURCE_DESC desc = d3dResource->GetDesc();
    desc.Width = rect.width();
    desc.Height = rect.height();
    UINT64 totalBytes;
    fDevice->GetCopyableFootprints(&desc, 0, 1, 0, &placedFootprint, nullptr, nullptr, &totalBytes);
    placedFootprint.Offset = bufferOffset;

    d3dTex->setResourceState(this, D3D12_RESOURCE_STATE_COPY_DEST);

    ID3D12Resource* d3dBuffer = static_cast<GrD3DBuffer*>(transferBuffer.get())->d3dResource();
    fCurrentDirectCommandList->copyBufferToTexture(
            d3dBuffer, d3dTex, 1, &placedFootprint, rect.left(), rect.top());
    this->currentCommandList()->addGrBuffer(std::move(transferBuffer));

    d3dTex->markMipmapsDirty();
    return true;
}

bool GrD3DGpu::onTransferPixelsFrom(GrSurface* surface,
                                    SkIRect rect,
                                    GrColorType surfaceColorType,
                                    GrColorType bufferColorType,
                                    sk_sp<GrGpuBuffer> transferBuffer,
                                    size_t offset) {
    if (!this->currentCommandList()) {
        return false;
    }
    SkASSERT(surface);
    SkASSERT(transferBuffer);

    if (!skia_rs_ganesh_d3d_gpu_is_transfer_offset_aligned(offset)) {
        return false;
    }

    GrD3DTextureResource* texResource = nullptr;
    if (GrD3DRenderTarget* rt = static_cast<GrD3DRenderTarget*>(surface->asRenderTarget())) {
        texResource = rt;
    } else {
        texResource = static_cast<GrD3DTexture*>(surface->asTexture());
    }
    if (!texResource) {
        return false;
    }

    SkDEBUGCODE(DXGI_FORMAT format = texResource->dxgiFormat());
    SkASSERT(GrDxgiFormatBytesPerBlock(format) == GrColorTypeBytesPerPixel(bufferColorType));

    D3D12_RESOURCE_DESC desc = texResource->d3dResource()->GetDesc();
    desc.Width = rect.width();
    desc.Height = rect.height();
    D3D12_PLACED_SUBRESOURCE_FOOTPRINT placedFootprint;
    UINT64 transferTotalBytes;
    fDevice->GetCopyableFootprints(&desc, 0, 1, offset, &placedFootprint, nullptr, nullptr,
                                   &transferTotalBytes);
    SkASSERT(transferTotalBytes);

    this->readOrTransferPixels(texResource, rect, transferBuffer, placedFootprint);
    return true;
}

sk_sp<GrTexture> GrD3DGpu::onWrapBackendTexture(const GrBackendTexture& tex,
                                                GrWrapOwnership,
                                                GrWrapCacheable wrapType,
                                                GrIOType ioType) {
    GrD3DTextureResourceInfo textureInfo = GrBackendTextures::GetD3DTextureResourceInfo(tex);
    if (!skia_rs_ganesh_d3d_gpu_validate_wrap_backend_texture(
                textureInfo.fResource.get() != nullptr,
                this->d3dCaps().isFormatTexturable(textureInfo.fFormat),
                textureInfo.fSampleCount,
                tex.isProtected())) {
        return nullptr;
    }

    sk_sp<GrD3DResourceState> state = GrBackendTextures::GetD3DResourceState(tex);
    SkASSERT(state);
    return GrD3DTexture::MakeWrappedTexture(
            this, tex.dimensions(), wrapType, ioType, textureInfo, std::move(state));
}

sk_sp<GrTexture> GrD3DGpu::onWrapCompressedBackendTexture(const GrBackendTexture& tex,
                                                          GrWrapOwnership ownership,
                                                          GrWrapCacheable wrapType) {
    return this->onWrapBackendTexture(tex, ownership, wrapType, kRead_GrIOType);
}

sk_sp<GrTexture> GrD3DGpu::onWrapRenderableBackendTexture(const GrBackendTexture& tex,
                                                          int sampleCnt,
                                                          GrWrapOwnership ownership,
                                                          GrWrapCacheable cacheable) {
    GrD3DTextureResourceInfo textureInfo = GrBackendTextures::GetD3DTextureResourceInfo(tex);
    if (!skia_rs_ganesh_d3d_gpu_validate_wrap_renderable_backend_texture(
                textureInfo.fResource.get() != nullptr,
                this->d3dCaps().isFormatTexturable(textureInfo.fFormat),
                textureInfo.fSampleCount,
                this->d3dCaps().isFormatRenderable(textureInfo.fFormat, sampleCnt),
                tex.isProtected())) {
        return nullptr;
    }

    sampleCnt = this->d3dCaps().getRenderTargetSampleCount(sampleCnt, textureInfo.fFormat);
    sk_sp<GrD3DResourceState> state = GrBackendTextures::GetD3DResourceState(tex);
    SkASSERT(state);
    return GrD3DTextureRenderTarget::MakeWrappedTextureRenderTarget(
            this, tex.dimensions(), sampleCnt, cacheable, textureInfo, std::move(state));
}

sk_sp<GrRenderTarget> GrD3DGpu::onWrapBackendRenderTarget(const GrBackendRenderTarget& rt) {
    GrD3DTextureResourceInfo info = GrBackendRenderTargets::GetD3DTextureResourceInfo(rt);
    if (!skia_rs_ganesh_d3d_gpu_validate_wrap_backend_rt(
                info.fResource.get() != nullptr,
                this->d3dCaps().isFormatRenderable(info.fFormat, rt.sampleCnt()),
                rt.isProtected())) {
        return nullptr;
    }

    sk_sp<GrD3DResourceState> state = GrBackendRenderTargets::GetD3DResourceState(rt);
    sk_sp<GrD3DRenderTarget> tgt = GrD3DRenderTarget::MakeWrappedRenderTarget(
            this, rt.dimensions(), rt.sampleCnt(), info, std::move(state));

    SkASSERT(!rt.stencilBits());
    if (tgt) {
        SkASSERT(tgt->canAttemptStencilAttachment(tgt->numSamples() > 1));
    }
    return std::move(tgt);
}

bool GrD3DGpu::onRegenerateMipMapLevels(GrTexture* tex) {
    auto* d3dTex = static_cast<GrD3DTexture*>(tex);
    SkASSERT(tex->textureType() == GrTextureType::k2D);
    int width = tex->width();
    int height = tex->height();

    const GrD3DCaps& caps = this->d3dCaps();
    DXGI_FORMAT originalFormat = d3dTex->dxgiFormat();
    D3D12_RESOURCE_DESC originalDesc = d3dTex->d3dResource()->GetDesc();

    GaneshD3dGpuMipmapGenSetupPlan setup = skia_rs_ganesh_d3d_gpu_plan_mipmap_gen_setup(
            static_cast<uint32_t>(originalFormat),
            static_cast<uint32_t>(originalDesc.Flags),
            static_cast<uint32_t>(originalDesc.Layout),
            caps.isFormatTexturable(originalFormat),
            caps.mipmapSupport(),
            caps.isFormatUnorderedAccessible(originalFormat),
            caps.standardSwizzleLayoutSupport());
    if (setup.strategy == 0) {
        return false;
    }

    sk_sp<GrD3DTexture> uavTexture;
    sk_sp<GrD3DTexture> bgraAliasTexture;
    if (setup.strategy == 1) {
        uavTexture = sk_ref_sp(d3dTex);
    } else {
        D3D12_RESOURCE_DESC uavDesc = originalDesc;
        uavDesc.Format = static_cast<DXGI_FORMAT>(setup.uav_format);
        uavDesc.Flags = static_cast<D3D12_RESOURCE_FLAGS>(setup.uav_flags);
        uavDesc.Layout = static_cast<D3D12_TEXTURE_LAYOUT>(setup.uav_layout);

        GrProtected grProtected = tex->isProtected() ? GrProtected::kYes : GrProtected::kNo;
        uavTexture = GrD3DTexture::MakeNewTexture(this,
                                                  skgpu::Budgeted::kNo,
                                                  tex->dimensions(),
                                                  uavDesc,
                                                  grProtected,
                                                  GrMipmapStatus::kDirty,
                                                  /*label=*/"RegenerateMipMapLevels");
        if (!uavTexture) {
            return false;
        }

        d3dTex->setResourceState(this, D3D12_RESOURCE_STATE_COPY_SOURCE);
        if (setup.strategy == 3) {
            bgraAliasTexture = GrD3DTexture::MakeAliasingTexture(
                    this, uavTexture, originalDesc, D3D12_RESOURCE_STATE_COPY_DEST);
            this->currentCommandList()->aliasingBarrier(nullptr,
                                                        nullptr,
                                                        bgraAliasTexture->resource(),
                                                        bgraAliasTexture->d3dResource());
            this->currentCommandList()->copyTextureToTexture(bgraAliasTexture.get(), d3dTex, 0);
            this->currentCommandList()->aliasingBarrier(bgraAliasTexture->resource(),
                                                        bgraAliasTexture->d3dResource(),
                                                        uavTexture->resource(),
                                                        uavTexture->d3dResource());
        } else {
            uavTexture->setResourceState(this, D3D12_RESOURCE_STATE_COPY_DEST);
            this->currentCommandList()->copyTextureToTexture(uavTexture.get(), d3dTex, 0);
        }
    }

    uint32_t levelCount = d3dTex->mipLevels();
    SkASSERT((int)levelCount == SkMipmap::ComputeLevelCount(tex->width(), tex->height()) + 1);

    sk_sp<GrD3DRootSignature> rootSig = fResourceProvider.findOrCreateRootSignature(1, 1);
    this->currentCommandList()->setComputeRootSignature(rootSig);

    sk_sp<GrD3DPipeline> pipeline = this->resourceProvider().findOrCreateMipmapPipeline();
    if (!pipeline) {
        return false;
    }
    this->currentCommandList()->setPipelineState(std::move(pipeline));

    GrSamplerState samplerState(SkFilterMode::kLinear, SkMipmapMode::kNearest);
    std::vector<D3D12_CPU_DESCRIPTOR_HANDLE> samplers(1);
    samplers[0] = fResourceProvider.findOrCreateCompatibleSampler(samplerState);
    this->currentCommandList()->addSampledTextureRef(uavTexture.get());
    sk_sp<GrD3DDescriptorTable> samplerTable = fResourceProvider.findOrCreateSamplerTable(samplers);

    D3D12_RESOURCE_STATES currentResourceState = uavTexture->currentState();
    D3D12_RESOURCE_TRANSITION_BARRIER barrier;
    barrier.pResource = uavTexture->d3dResource();
    barrier.Subresource = 0;
    barrier.StateBefore = currentResourceState;
    barrier.StateAfter = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
    this->addResourceBarriers(uavTexture->resource(), 1, &barrier);

    size_t maxSteps = levelCount > 1 ? (levelCount - 1) : 0;
    AutoSTArray<16, GaneshD3dGpuMipmapLevelStep> steps(maxSteps);
    size_t stepCount = skia_rs_ganesh_d3d_gpu_plan_mipmap_level_steps(
            width, height, levelCount, steps.get(), maxSteps);

    for (size_t i = 0; i < stepCount; ++i) {
        const GaneshD3dGpuMipmapLevelStep& step = steps[i];

        struct {
            SkSize inverseSize;
            uint32_t mipLevel;
            uint32_t sampleMode;
        } constantData = {{step.inverse_width, step.inverse_height}, step.src_mip, step.sample_mode};

        D3D12_GPU_VIRTUAL_ADDRESS constantsAddress =
                fResourceProvider.uploadConstantData(&constantData, sizeof(constantData));
        this->currentCommandList()->setComputeRootConstantBufferView(
                static_cast<unsigned int>(GrD3DRootSignature::ParamIndex::kConstantBufferView),
                constantsAddress);

        std::vector<D3D12_CPU_DESCRIPTOR_HANDLE> shaderViews;
        GrD3DDescriptorHeap::CPUHandle srvHandle =
                fResourceProvider.createShaderResourceView(uavTexture->d3dResource(), step.src_mip, 1);
        shaderViews.push_back(srvHandle.fHandle);
        fMipmapCPUDescriptors.push_back(srvHandle);

        GrD3DDescriptorHeap::CPUHandle uavHandle =
                fResourceProvider.createUnorderedAccessView(uavTexture->d3dResource(), step.dst_mip);
        shaderViews.push_back(uavHandle.fHandle);
        fMipmapCPUDescriptors.push_back(uavHandle);

        sk_sp<GrD3DDescriptorTable> srvTable =
                fResourceProvider.findOrCreateShaderViewTable(shaderViews);

        this->currentCommandList()->setDescriptorHeaps(srvTable->heap(), samplerTable->heap());
        this->currentCommandList()->setComputeRootDescriptorTable(
                static_cast<unsigned int>(
                        GrD3DRootSignature::ParamIndex::kShaderViewDescriptorTable),
                srvTable->baseGpuDescriptor());
        this->currentCommandList()->setComputeRootDescriptorTable(
                static_cast<unsigned int>(GrD3DRootSignature::ParamIndex::kSamplerDescriptorTable),
                samplerTable->baseGpuDescriptor());

        barrier.Subresource = step.dst_mip;
        barrier.StateBefore = currentResourceState;
        barrier.StateAfter = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        this->addResourceBarriers(uavTexture->resource(), 1, &barrier);

        this->currentCommandList()->dispatch(step.dispatch_x, step.dispatch_y);
        this->currentCommandList()->uavBarrier(uavTexture->resource(), uavTexture->d3dResource());

        barrier.StateBefore = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        barrier.StateAfter = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        this->addResourceBarriers(uavTexture->resource(), 1, &barrier);
    }

    if (uavTexture.get() != d3dTex) {
        d3dTex->setResourceState(this, D3D12_RESOURCE_STATE_COPY_DEST);
        if (bgraAliasTexture) {
            this->currentCommandList()->aliasingBarrier(uavTexture->resource(),
                                                        uavTexture->d3dResource(),
                                                        bgraAliasTexture->resource(),
                                                        bgraAliasTexture->d3dResource());
            bgraAliasTexture->setResourceState(this, D3D12_RESOURCE_STATE_COPY_SOURCE);
            this->currentCommandList()->copyTextureToTexture(d3dTex, bgraAliasTexture.get());
        } else {
            barrier.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
            barrier.StateBefore = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
            barrier.StateAfter = D3D12_RESOURCE_STATE_COPY_SOURCE;
            this->addResourceBarriers(uavTexture->resource(), 1, &barrier);
            this->currentCommandList()->copyTextureToTexture(d3dTex, uavTexture.get());
        }
    } else {
        barrier.Subresource = D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES;
        barrier.StateBefore = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        barrier.StateAfter = currentResourceState;
        this->addResourceBarriers(d3dTex->resource(), 1, &barrier);
    }

    return true;
}

sk_sp<GrGpuBuffer> GrD3DGpu::onCreateBuffer(size_t sizeInBytes,
                                            GrGpuBufferType type,
                                            GrAccessPattern accessPattern) {
    return GrD3DBuffer::Make(this, sizeInBytes, type, accessPattern);
}

sk_sp<GrAttachment> GrD3DGpu::makeStencilAttachment(const GrBackendFormat& /*colorFormat*/,
                                                    SkISize dimensions,
                                                    int numStencilSamples) {
    DXGI_FORMAT sFmt = this->d3dCaps().preferredStencilFormat();
    fStats.incStencilAttachmentCreates();
    return GrD3DAttachment::MakeStencil(this, dimensions, numStencilSamples, sFmt);
}

bool GrD3DGpu::createTextureResourceForBackendSurface(DXGI_FORMAT dxgiFormat,
                                                      SkISize dimensions,
                                                      GrTexturable texturable,
                                                      GrRenderable renderable,
                                                      skgpu::Mipmapped mipmapped,
                                                      int sampleCnt,
                                                      GrD3DTextureResourceInfo* info,
                                                      GrProtected isProtected) {
    SkASSERT(texturable == GrTexturable::kYes || renderable == GrRenderable::kYes);

    GaneshD3dGpuTextureDescPlan plan = skia_rs_ganesh_d3d_gpu_plan_backend_surface_texture(
            static_cast<uint32_t>(dxgiFormat),
            dimensions.width(),
            dimensions.height(),
            texturable == GrTexturable::kYes,
            renderable == GrRenderable::kYes,
            mipmapped == skgpu::Mipmapped::kYes,
            sampleCnt,
            isProtected == GrProtected::kYes,
            this->protectedContext(),
            this->d3dCaps().isFormatTexturable(dxgiFormat),
            this->d3dCaps().isFormatRenderable(dxgiFormat, 1));
    if (!plan.is_valid) {
        return false;
    }

    D3D12_RESOURCE_DESC resourceDesc = resource_desc_from_gpu_plan(plan);
    D3D12_CLEAR_VALUE* clearValuePtr = nullptr;
    D3D12_CLEAR_VALUE clearValue = {};
    if (plan.has_clear_value) {
        clearValue.Format = dxgiFormat;
        std::memcpy(clearValue.Color, plan.clear_color, sizeof(clearValue.Color));
        clearValuePtr = &clearValue;
    }

    D3D12_RESOURCE_STATES initialState = static_cast<D3D12_RESOURCE_STATES>(plan.initial_state);
    if (!GrD3DTextureResource::InitTextureResourceInfo(
                this, resourceDesc, initialState, isProtected, clearValuePtr, info)) {
        SkDebugf("Failed to init texture resource info\n");
        return false;
    }
    return true;
}

GrBackendTexture GrD3DGpu::onCreateBackendTexture(SkISize dimensions,
                                                  const GrBackendFormat& format,
                                                  GrRenderable renderable,
                                                  skgpu::Mipmapped mipmapped,
                                                  GrProtected isProtected,
                                                  std::string_view label) {
    const GrD3DCaps& caps = this->d3dCaps();
    if (this->protectedContext() != (isProtected == GrProtected::kYes)) {
        return {};
    }

    DXGI_FORMAT dxgiFormat = GrBackendFormats::AsDxgiFormat(format);
    if (!caps.isFormatTexturable(dxgiFormat)) {
        return {};
    }

    GrD3DTextureResourceInfo info;
    if (!this->createTextureResourceForBackendSurface(dxgiFormat, dimensions, GrTexturable::kYes,
                                                      renderable, mipmapped, 1, &info,
                                                      isProtected)) {
        return {};
    }
    return GrBackendTextures::MakeD3D(dimensions.width(), dimensions.height(), info);
}

bool GrD3DGpu::onClearBackendTexture(const GrBackendTexture& backendTexture,
                                     sk_sp<skgpu::RefCntedCallback> finishedCallback,
                                     std::array<float, 4> color) {
    GrD3DTextureResourceInfo info = GrBackendTextures::GetD3DTextureResourceInfo(backendTexture);
    SkASSERT(!GrDxgiFormatIsCompressed(info.fFormat));

    sk_sp<GrD3DResourceState> state = GrBackendTextures::GetD3DResourceState(backendTexture);
    SkASSERT(state);
    sk_sp<GrD3DTexture> texture = GrD3DTexture::MakeWrappedTexture(
            this, backendTexture.dimensions(), GrWrapCacheable::kNo, kRW_GrIOType, info,
            std::move(state));
    if (!texture) {
        return false;
    }

    GrD3DDirectCommandList* cmdList = this->currentCommandList();
    if (!cmdList) {
        return false;
    }

    texture->setResourceState(this, D3D12_RESOURCE_STATE_COPY_DEST);

    ID3D12Resource* d3dResource = texture->d3dResource();
    SkASSERT(d3dResource);
    D3D12_RESOURCE_DESC desc = d3dResource->GetDesc();
    unsigned int mipLevelCount = skia_rs_ganesh_d3d_gpu_compute_mipmap_level_count(
            backendTexture.dimensions().width(),
            backendTexture.dimensions().height(),
            backendTexture.hasMipmaps());
    SkASSERT(mipLevelCount == info.fLevelCount);

    AutoSTMalloc<15, D3D12_PLACED_SUBRESOURCE_FOOTPRINT> placedFootprints(mipLevelCount);
    UINT numRows;
    UINT64 rowSizeInBytes;
    UINT64 combinedBufferSize;
    fDevice->GetCopyableFootprints(&desc, 0, 1, 0, placedFootprints.get(), &numRows,
                                   &rowSizeInBytes, &combinedBufferSize);
    SkASSERT(combinedBufferSize);

    GrStagingBufferManager::Slice slice = fStagingBufferManager.allocateStagingBufferSlice(
            combinedBufferSize, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT);
    if (!slice.fBuffer) {
        return false;
    }

    char* bufferData = static_cast<char*>(slice.fOffsetMapPtr);
    SkASSERT(bufferData);
    if (!copy_color_data(this->d3dCaps(), bufferData, info.fFormat, backendTexture.dimensions(),
                         placedFootprints, color)) {
        return false;
    }

    placedFootprints[0].Offset += slice.fOffset;
    if (mipLevelCount > 1) {
        size_t extraLevels = mipLevelCount - 1;
        AutoSTArray<15, GaneshD3dGpuClearMipDims> mipDims(extraLevels);
        size_t n = skia_rs_ganesh_d3d_gpu_compute_clear_mip_dims(
                placedFootprints[0].Footprint.Width,
                placedFootprints[0].Footprint.Height,
                mipLevelCount,
                mipDims.get(),
                extraLevels);
        for (size_t i = 0; i < n; ++i) {
            placedFootprints[i + 1].Offset = placedFootprints[0].Offset;
            placedFootprints[i + 1].Footprint.Format = placedFootprints[0].Footprint.Format;
            placedFootprints[i + 1].Footprint.Width = mipDims[i].width;
            placedFootprints[i + 1].Footprint.Height = mipDims[i].height;
            placedFootprints[i + 1].Footprint.Depth = mipDims[i].depth;
            placedFootprints[i + 1].Footprint.RowPitch = placedFootprints[0].Footprint.RowPitch;
        }
    }

    ID3D12Resource* d3dBuffer = static_cast<GrD3DBuffer*>(slice.fBuffer)->d3dResource();
    cmdList->copyBufferToTexture(
            d3dBuffer, texture.get(), mipLevelCount, placedFootprints.get(), 0, 0);

    if (finishedCallback) {
        this->addFinishedCallback(std::move(finishedCallback));
    }
    return true;
}

GrBackendTexture GrD3DGpu::onCreateCompressedBackendTexture(SkISize dimensions,
                                                            const GrBackendFormat& format,
                                                            skgpu::Mipmapped mipmapped,
                                                            GrProtected isProtected) {
    return this->onCreateBackendTexture(dimensions,
                                        format,
                                        GrRenderable::kNo,
                                        mipmapped,
                                        isProtected,
                                        /*label=*/"D3DGpu_CreateCompressedBackendTexture");
}

bool GrD3DGpu::onUpdateCompressedBackendTexture(const GrBackendTexture& backendTexture,
                                                sk_sp<skgpu::RefCntedCallback> finishedCallback,
                                                const void* data,
                                                size_t size) {
    GrD3DTextureResourceInfo info = GrBackendTextures::GetD3DTextureResourceInfo(backendTexture);
    sk_sp<GrD3DResourceState> state = GrBackendTextures::GetD3DResourceState(backendTexture);
    SkASSERT(state);
    sk_sp<GrD3DTexture> texture = GrD3DTexture::MakeWrappedTexture(
            this, backendTexture.dimensions(), GrWrapCacheable::kNo, kRW_GrIOType, info,
            std::move(state));
    if (!texture) {
        return false;
    }

    GrD3DDirectCommandList* cmdList = this->currentCommandList();
    if (!cmdList) {
        return false;
    }

    texture->setResourceState(this, D3D12_RESOURCE_STATE_COPY_DEST);

    ID3D12Resource* d3dResource = texture->d3dResource();
    SkASSERT(d3dResource);
    D3D12_RESOURCE_DESC desc = d3dResource->GetDesc();
    unsigned int mipLevelCount = skia_rs_ganesh_d3d_gpu_compute_mipmap_level_count(
            backendTexture.dimensions().width(),
            backendTexture.dimensions().height(),
            backendTexture.hasMipmaps());
    SkASSERT(mipLevelCount == info.fLevelCount);

    AutoTMalloc<D3D12_PLACED_SUBRESOURCE_FOOTPRINT> placedFootprints(mipLevelCount);
    UINT64 combinedBufferSize;
    AutoTMalloc<UINT> numRows(mipLevelCount);
    AutoTMalloc<UINT64> rowSizeInBytes(mipLevelCount);
    fDevice->GetCopyableFootprints(&desc, 0, mipLevelCount, 0, placedFootprints.get(),
                                   numRows.get(), rowSizeInBytes.get(), &combinedBufferSize);
    SkASSERT(combinedBufferSize);
    SkASSERT(GrDxgiFormatIsCompressed(info.fFormat));

    GrStagingBufferManager::Slice slice = fStagingBufferManager.allocateStagingBufferSlice(
            combinedBufferSize, D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT);
    if (!slice.fBuffer) {
        return false;
    }

    char* bufferData = static_cast<char*>(slice.fOffsetMapPtr);
    SkASSERT(bufferData);
    copy_compressed_data(bufferData, info.fFormat, placedFootprints.get(), numRows.get(),
                         rowSizeInBytes.get(), data, info.fLevelCount);

    for (unsigned int i = 0; i < mipLevelCount; ++i) {
        placedFootprints[i].Offset += slice.fOffset;
    }

    ID3D12Resource* d3dBuffer = static_cast<GrD3DBuffer*>(slice.fBuffer)->d3dResource();
    cmdList->copyBufferToTexture(
            d3dBuffer, texture.get(), mipLevelCount, placedFootprints.get(), 0, 0);

    if (finishedCallback) {
        this->addFinishedCallback(std::move(finishedCallback));
    }
    return true;
}

void GrD3DGpu::onDeleteBackendTexture(const GrBackendTexture& tex) {
    SkASSERT(GrBackendApi::kDirect3D == tex.backend());
}

bool GrD3DGpu::compile(const GrProgramDesc&, const GrProgramInfo&) { return false; }

#if defined(GPU_TEST_UTILS)
bool GrD3DGpu::isTestingOnlyBackendTexture(const GrBackendTexture& tex) const {
    SkASSERT(GrBackendApi::kDirect3D == tex.backend());
    GrD3DTextureResourceInfo info = GrBackendTextures::GetD3DTextureResourceInfo(tex);
    ID3D12Resource* textureResource = info.fResource.get();
    uint32_t flags = textureResource ? static_cast<uint32_t>(textureResource->GetDesc().Flags) : 0;
    return skia_rs_ganesh_d3d_gpu_is_testing_only_backend_texture(textureResource != nullptr, flags);
}

GrBackendRenderTarget GrD3DGpu::createTestingOnlyBackendRenderTarget(SkISize dimensions,
                                                                     GrColorType colorType,
                                                                     int sampleCnt,
                                                                     GrProtected isProtected) {
    if (dimensions.width() > this->caps()->maxRenderTargetSize() ||
        dimensions.height() > this->caps()->maxRenderTargetSize()) {
        return {};
    }

    DXGI_FORMAT dxgiFormat = this->d3dCaps().getFormatFromColorType(colorType);
    GrD3DTextureResourceInfo info;
    if (!this->createTextureResourceForBackendSurface(dxgiFormat, dimensions, GrTexturable::kNo,
                                                      GrRenderable::kYes, skgpu::Mipmapped::kNo,
                                                      sampleCnt, &info, isProtected)) {
        return {};
    }
    return GrBackendRenderTargets::MakeD3D(dimensions.width(), dimensions.height(), info);
}

void GrD3DGpu::deleteTestingOnlyBackendRenderTarget(const GrBackendRenderTarget& rt) {
    SkASSERT(GrBackendApi::kDirect3D == rt.backend());
    GrSubmitInfo submitInfo;
    submitInfo.fSync = GrSyncCpu::kYes;
    this->submitToGpu(submitInfo);
}

void GrD3DGpu::testingOnly_startCapture() {
    if (fGraphicsAnalysis) {
        fGraphicsAnalysis->BeginCapture();
    }
}

void GrD3DGpu::testingOnly_stopCapture() {
    if (fGraphicsAnalysis) {
        fGraphicsAnalysis->EndCapture();
    }
}
#endif

void GrD3DGpu::addResourceBarriers(sk_sp<GrManagedResource> resource,
                                   int numBarriers,
                                   D3D12_RESOURCE_TRANSITION_BARRIER* barriers) const {
    SkASSERT(fCurrentDirectCommandList);
    SkASSERT(resource);
    fCurrentDirectCommandList->resourceBarrier(std::move(resource), numBarriers, barriers);
}

void GrD3DGpu::addBufferResourceBarriers(GrD3DBuffer* buffer,
                                         int numBarriers,
                                         D3D12_RESOURCE_TRANSITION_BARRIER* barriers) const {
    SkASSERT(fCurrentDirectCommandList);
    SkASSERT(buffer);
    fCurrentDirectCommandList->resourceBarrier(nullptr, numBarriers, barriers);
    fCurrentDirectCommandList->addGrBuffer(sk_ref_sp<const GrBuffer>(buffer));
}

void GrD3DGpu::prepareSurfacesForBackendAccessAndStateUpdates(
        SkSpan<GrSurfaceProxy*> proxies,
        SkSurfaces::BackendSurfaceAccess access,
        const skgpu::MutableTextureState* newState) {
    if (!proxies.empty() && access == SkSurfaces::BackendSurfaceAccess::kPresent) {
        GrD3DTextureResource* resource;
        for (GrSurfaceProxy* proxy : proxies) {
            SkASSERT(proxy->isInstantiated());
            if (GrTexture* tex = proxy->peekTexture()) {
                resource = static_cast<GrD3DTexture*>(tex);
            } else {
                GrRenderTarget* rt = proxy->peekRenderTarget();
                SkASSERT(rt);
                resource = static_cast<GrD3DRenderTarget*>(rt);
            }
            resource->prepareForPresent(this);
        }
    }
}

void GrD3DGpu::takeOwnershipOfBuffer(sk_sp<GrGpuBuffer> buffer) {
    fCurrentDirectCommandList->addGrBuffer(std::move(buffer));
}

bool GrD3DGpu::onSubmitToGpu(const GrSubmitInfo& info) {
    if (info.fSync == GrSyncCpu::kYes) {
        return this->submitDirectCommandList(SyncQueue::kForce);
    } else {
        return this->submitDirectCommandList(SyncQueue::kSkip);
    }
}

[[nodiscard]] std::unique_ptr<GrSemaphore> GrD3DGpu::makeSemaphore(bool) {
    return GrD3DSemaphore::Make(this);
}

std::unique_ptr<GrSemaphore> GrD3DGpu::wrapBackendSemaphore(const GrBackendSemaphore& semaphore,
                                                            GrSemaphoreWrapType /* wrapType */,
                                                            GrWrapOwnership /* ownership */) {
    SkASSERT(semaphore.backend() == GrBackendApi::kDirect3D);
    SkASSERT(this->caps()->backendSemaphoreSupport());
    GrD3DFenceInfo fenceInfo = GrBackendSemaphores::GetD3DFenceInfo(semaphore);
    return GrD3DSemaphore::MakeWrapped(fenceInfo);
}

void GrD3DGpu::insertSemaphore(GrSemaphore* semaphore) {
    SkASSERT(semaphore);
    GrD3DSemaphore* d3dSem = static_cast<GrD3DSemaphore*>(semaphore);
    fQueue->Signal(d3dSem->fence(), d3dSem->value());
}

void GrD3DGpu::waitSemaphore(GrSemaphore* semaphore) {
    SkASSERT(semaphore);
    GrD3DSemaphore* d3dSem = static_cast<GrD3DSemaphore*>(semaphore);
    fQueue->Wait(d3dSem->fence(), d3dSem->value());
}

void GrD3DGpu::finishOutstandingGpuWork() {
    this->waitForQueueCompletion();
}
