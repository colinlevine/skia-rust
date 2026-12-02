/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.27 C++/Rust FFI bridge (Graphite Dawn Resources):
// Replaces 5 C++ files under `src/gpu/graphite/dawn/`:
//   DawnBuffer.cpp
//   DawnTexture.cpp
//   DawnSampler.cpp
//   DawnSharedContext.cpp
//   DawnResourceProvider.cpp

#include "include/core/SkSamplingOptions.h"
#include "include/core/SkString.h"
#include "include/core/SkTraceMemoryDump.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/Context.h"
#include "include/gpu/graphite/ContextOptions.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/dawn/DawnBackendContext.h"
#include "include/gpu/graphite/dawn/DawnGraphiteTypes.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkLog.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkTHash.h"
#include "src/gpu/graphite/ComputePipeline.h"
#include "src/gpu/graphite/RenderPassDesc.h"
#include "src/gpu/graphite/Sampler.h"
#include "src/gpu/graphite/TextureUtils.h"
#include "src/gpu/graphite/dawn/DawnAsyncWait.h"
#include "src/gpu/graphite/dawn/DawnBuffer.h"
#include "src/gpu/graphite/dawn/DawnCaps.h"
#include "src/gpu/graphite/dawn/DawnCommandBuffer.h"
#include "src/gpu/graphite/dawn/DawnComputePipeline.h"
#include "src/gpu/graphite/dawn/DawnErrorChecker.h"
#include "src/gpu/graphite/dawn/DawnGraphicsPipeline.h"
#include "src/gpu/graphite/dawn/DawnGraphiteUtils.h"
#include "src/gpu/graphite/dawn/DawnResourceProvider.h"
#include "src/gpu/graphite/dawn/DawnSampler.h"
#include "src/gpu/graphite/dawn/DawnSharedContext.h"
#include "src/gpu/graphite/dawn/DawnTexture.h"
#include "src/gpu/graphite/layout/StorageContext.h"
#include "src/partition_alloc/raw_ptr.h"

#include "webgpu/webgpu_cpp.h"  // NO_G3_REWRITE

#include <array>
#include <chrono>
#include <cstdint>
#include <string>
#include <vector>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint64_t>(wgpu::BufferUsage::MapRead) == 0x001);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::MapWrite) == 0x002);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::CopySrc) == 0x004);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::CopyDst) == 0x008);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::Index) == 0x010);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::Vertex) == 0x020);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::Uniform) == 0x040);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::Storage) == 0x080);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::Indirect) == 0x100);
static_assert(static_cast<uint64_t>(wgpu::BufferUsage::QueryResolve) == 0x200);
static_assert(static_cast<uint32_t>(wgpu::BufferMapState::Unmapped) == 1);
static_assert(static_cast<uint32_t>(wgpu::MapAsyncStatus::Success) == 1);
static_assert(static_cast<uint32_t>(wgpu::FilterMode::Nearest) == 1);
static_assert(static_cast<uint32_t>(wgpu::FilterMode::Linear) == 2);
static_assert(static_cast<uint32_t>(wgpu::MipmapFilterMode::Nearest) == 1);
static_assert(static_cast<uint32_t>(wgpu::MipmapFilterMode::Linear) == 2);
static_assert(static_cast<uint32_t>(wgpu::AddressMode::ClampToEdge) == 1);
static_assert(static_cast<uint32_t>(wgpu::AddressMode::Repeat) == 2);
static_assert(static_cast<uint32_t>(wgpu::AddressMode::MirrorRepeat) == 3);
static_assert(static_cast<uint64_t>(wgpu::ShaderStage::Vertex) == 1);
static_assert(static_cast<uint64_t>(wgpu::ShaderStage::Fragment) == 2);
static_assert(static_cast<uint64_t>(wgpu::ShaderStage::Compute) == 4);
static_assert(static_cast<uint32_t>(wgpu::BufferBindingType::Uniform) == 2);
static_assert(static_cast<uint32_t>(wgpu::BufferBindingType::ReadOnlyStorage) == 4);
static_assert(static_cast<uint32_t>(wgpu::TextureSampleType::Float) == 2);
static_assert(static_cast<uint32_t>(wgpu::TextureSampleType::UnfilterableFloat) == 3);
static_assert(static_cast<uint32_t>(wgpu::TextureViewDimension::e2D) == 2);
static_assert(static_cast<uint32_t>(wgpu::SamplerBindingType::Filtering) == 2);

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

struct RsDawnBufferCreatePlan {
    uint8_t valid;
    uint64_t usage;
    size_t size;
    uint8_t mapped_at_creation;
    uint8_t reusable_requires_purgeable;
    uint8_t requires_prepare_for_return_to_cache;
};

struct RsDawnTextureCreatePlan {
    uint8_t valid;
    uint8_t too_large;
    uint64_t usage;
    uint32_t dimension;
    uint32_t width;
    uint32_t height;
    uint32_t depth_or_array_layers;
    uint32_t format;
    uint32_t mip_level_count;
    uint32_t sample_count;
};

struct RsDawnTextureViewsPlan {
    uint8_t is_all_aspect;
    uint8_t needs_separate_render_view;
    uint8_t attach_ycbcr;
    uint32_t view_format;
    uint32_t dimension;
    uint32_t aspect;
    uint32_t base_array_layer;
    uint32_t array_layer_count;
    uint32_t render_base_mip_level;
    uint32_t render_mip_level_count;
};

struct RsDawnSamplerCreatePlan {
    uint32_t address_mode_u;
    uint32_t address_mode_v;
    uint32_t mag_filter;
    uint32_t min_filter;
    uint32_t mipmap_filter;
    float lod_min_clamp;
    float lod_max_clamp;
    uint16_t max_anisotropy;
    uint32_t compare;
    uint8_t has_ycbcr;
    RsYcbcrVkDescriptor ycbcr;
};

struct RsDawnUniformBglEntryPlan {
    uint32_t binding;
    uint64_t visibility;
    uint8_t is_buffer;
    uint32_t buffer_type;
    uint8_t has_dynamic_offset;
    uint64_t min_binding_size;
    uint32_t texture_sample_type;
    uint32_t texture_view_dimension;
    uint8_t texture_multisampled;
};

struct RsDawnUniformBglPlan {
    RsDawnUniformBglEntryPlan entries[3];
    uint64_t visibilities[4];
};

struct RsDawnSingleTextureSamplerBglPlan {
    uint32_t sampler_binding;
    uint64_t sampler_visibility;
    uint32_t sampler_type;
    uint32_t texture_binding;
    uint64_t texture_visibility;
    uint32_t texture_sample_type;
    uint32_t texture_view_dimension;
    uint8_t texture_multisampled;
};

struct RsDawnNullBufferPlan {
    uint64_t usage;
    uint64_t size;
    uint8_t mapped_at_creation;
};

struct RsDawnNullTexturePlan {
    uint64_t usage;
    uint32_t dimension;
    uint32_t width;
    uint32_t height;
    uint32_t depth_or_array_layers;
    uint32_t format;
    uint32_t mip_level_count;
    uint32_t sample_count;
};

struct RsDawnBlitEncodePlan {
    uint32_t binding;
    uint32_t scissor_x;
    uint32_t scissor_y;
    uint32_t scissor_w;
    uint32_t scissor_h;
    float viewport_x;
    float viewport_y;
    float viewport_w;
    float viewport_h;
    uint32_t vertex_count;
    uint32_t instance_count;
    uint32_t first_vertex;
    uint32_t first_instance;
};

struct RsIntrinsicLookupResult {
    uint8_t action;
    uint64_t buffer_id;
    uint32_t offset;
    uint32_t size;
    size_t new_buffer_size;
    uint32_t stride;
};

struct RsIntrinsicTrackerOpaque;

extern "C" {
void skia_rs_graphite_dawn_plan_buffer_create(size_t size,
                                              int32_t buffer_type,
                                              uint8_t access_pattern,
                                              uint8_t draw_buffer_can_be_mapped,
                                              RsDawnBufferCreatePlan* out);
uint8_t skia_rs_graphite_dawn_is_buffer_map_succeeded(uint32_t status);
size_t skia_rs_graphite_dawn_buffer_map_error_name(uint32_t status,
                                                   uint8_t* out_buf,
                                                   size_t out_cap);
uint8_t skia_rs_graphite_dawn_is_buffer_unmappable(uint32_t map_state);
uint64_t skia_rs_graphite_dawn_buffer_async_map_mode(uint64_t usage);

void skia_rs_graphite_dawn_plan_texture_create(int32_t width,
                                               int32_t height,
                                               int32_t max_texture_size,
                                               const RsDawnTextureInfoData* info,
                                               uint8_t is_texturable,
                                               uint8_t is_readable,
                                               uint8_t is_renderable,
                                               uint8_t is_storage,
                                               RsDawnTextureCreatePlan* out);
uint8_t skia_rs_graphite_dawn_has_transient_usage(uint64_t usage);
void skia_rs_graphite_dawn_plan_texture_views(const RsDawnTextureInfoData* info,
                                              RsDawnTextureViewsPlan* out);
void skia_rs_graphite_dawn_format_texture_view_labels(const uint8_t* label_ptr,
                                                      size_t label_len,
                                                      uint8_t same_view,
                                                      uint8_t* out_sample_buf,
                                                      size_t out_sample_cap,
                                                      size_t* out_sample_len,
                                                      uint8_t* out_render_buf,
                                                      size_t out_render_cap,
                                                      size_t* out_render_len);
void skia_rs_graphite_dawn_derive_discardable_msaa_load_info(const RsDawnTextureInfoData* msaa_info,
                                                             RsDawnTextureInfoData* out);

size_t skia_rs_graphite_dawn_plan_sampler_create(uint32_t tile_x,
                                                 uint32_t tile_y,
                                                 uint32_t filter,
                                                 uint32_t mipmap,
                                                 uint8_t is_immutable,
                                                 RsImmutableSamplerInfo immutable_info,
                                                 uint8_t set_backend_labels,
                                                 RsDawnSamplerCreatePlan* out_plan,
                                                 uint8_t* out_label_buf,
                                                 size_t out_label_cap);

size_t skia_rs_graphite_dawn_noop_fragment_wgsl(uint8_t* out_buf, size_t out_cap);
void skia_rs_graphite_dawn_plan_uniform_bgls(uint8_t storage_buffer_support,
                                             RsDawnUniformBglPlan* out);
void skia_rs_graphite_dawn_plan_single_tex_sampler_bgl(RsDawnSingleTextureSamplerBglPlan* out);

uint32_t skia_rs_graphite_dawn_align_buffer_binding_size(uint32_t size);
void skia_rs_graphite_dawn_plan_null_buffer(RsDawnNullBufferPlan* out);
void skia_rs_graphite_dawn_plan_null_texture(RsDawnNullTexturePlan* out);
void skia_rs_graphite_dawn_generate_blit_wgsl(uint8_t src_sample_count,
                                              uint8_t* out_wgsl_buf,
                                              size_t out_wgsl_cap,
                                              size_t* out_wgsl_len,
                                              uint8_t* out_entry_buf,
                                              size_t out_entry_cap,
                                              size_t* out_entry_len);
void skia_rs_graphite_dawn_plan_blit_encode(uint8_t src_is_msaa,
                                            int32_t src_offset_x,
                                            int32_t src_offset_y,
                                            int32_t dst_left,
                                            int32_t dst_top,
                                            int32_t dst_right,
                                            int32_t dst_bottom,
                                            RsDawnBlitEncodePlan* out);

RsIntrinsicTrackerOpaque* skia_rs_graphite_dawn_intrinsic_tracker_new();
void skia_rs_graphite_dawn_intrinsic_tracker_destroy(RsIntrinsicTrackerOpaque* tracker);
void skia_rs_graphite_dawn_intrinsic_tracker_lookup_or_prepare(RsIntrinsicTrackerOpaque* tracker,
                                                               const uint8_t* data_ptr,
                                                               size_t data_len,
                                                               size_t uniform_alignment,
                                                               uint64_t now_ns,
                                                               RsIntrinsicLookupResult* out);
uint64_t skia_rs_graphite_dawn_intrinsic_tracker_commit_new(RsIntrinsicTrackerOpaque* tracker,
                                                            const uint8_t* data_ptr,
                                                            size_t data_len,
                                                            uint64_t now_ns);
size_t skia_rs_graphite_dawn_intrinsic_tracker_purge(RsIntrinsicTrackerOpaque* tracker,
                                                     uint64_t purge_time_ns,
                                                     uint8_t has_quit_time,
                                                     uint64_t quit_time_ns,
                                                     uint64_t now_ns,
                                                     uint64_t* out_ids,
                                                     size_t out_cap);
size_t skia_rs_graphite_dawn_intrinsic_tracker_release_pending(RsIntrinsicTrackerOpaque* tracker,
                                                               uint64_t* out_ids,
                                                               size_t out_cap);
size_t skia_rs_graphite_dawn_intrinsic_tracker_clear_all(RsIntrinsicTrackerOpaque* tracker,
                                                         uint64_t* out_ids,
                                                         size_t out_cap);
}  // extern "C"

RsDawnTextureInfoData to_rs_tex_info(const skgpu::graphite::DawnTextureInfo& info) {
    RsDawnTextureInfoData out{};
    out.sample_count = static_cast<uint8_t>(info.fSampleCount);
    out.mipmapped = info.fMipmapped == skgpu::Mipmapped::kYes ? 1 : 0;
    out.format = static_cast<uint32_t>(info.fFormat);
    out.view_format = static_cast<uint32_t>(info.fViewFormat);
    out.usage = static_cast<uint64_t>(info.fUsage);
    out.aspect = static_cast<uint32_t>(info.fAspect);
    out.slice = info.fSlice;
#if !defined(__EMSCRIPTEN__)
    const auto& y = info.fYcbcrVkDescriptor;
    out.ycbcr = RsYcbcrVkDescriptor{
            y.vkFormat,
            y.vkYCbCrModel,
            y.vkYCbCrRange,
            y.vkComponentSwizzleRed,
            y.vkComponentSwizzleGreen,
            y.vkComponentSwizzleBlue,
            y.vkComponentSwizzleAlpha,
            y.vkXChromaOffset,
            y.vkYChromaOffset,
            static_cast<uint32_t>(y.vkChromaFilter),
            static_cast<uint32_t>(y.forceExplicitReconstruction),
            y.externalFormat,
    };
#endif
    return out;
}

uint64_t steady_tp_to_ns(skgpu::StdSteadyClock::time_point tp) {
    return static_cast<uint64_t>(
            std::chrono::duration_cast<std::chrono::nanoseconds>(tp.time_since_epoch()).count());
}

wgpu::ShaderModule create_wgsl_shader_module(const wgpu::Device& device,
                                             const char* source,
                                             const char* label = nullptr) {
#if defined(__EMSCRIPTEN__)
    wgpu::ShaderModuleWGSLDescriptor wgslDesc;
#else
    wgpu::ShaderSourceWGSL wgslDesc;
#endif
    wgslDesc.code = source;
    wgpu::ShaderModuleDescriptor descriptor;
    descriptor.nextInChain = &wgslDesc;
    if (label) {
        descriptor.label = label;
    }
    return device.CreateShaderModule(&descriptor);
}

wgpu::RenderPipeline create_blit_render_pipeline(
        const skgpu::graphite::DawnSharedContext* sharedContext,
        const char* label,
        wgpu::ShaderModule shaderModule,
        const char* vsEntryPoint,
        const char* fsEntryPoint,
        wgpu::TextureFormat renderPassColorFormat,
        wgpu::TextureFormat renderPassDepthStencilFormat,
        skgpu::graphite::SampleCount sampleCount) {
    wgpu::RenderPipelineDescriptor descriptor;
    descriptor.label = label;
    descriptor.layout = nullptr;

    wgpu::ColorTargetState colorTarget;
    colorTarget.format = renderPassColorFormat;
    colorTarget.blend = nullptr;
    colorTarget.writeMask = wgpu::ColorWriteMask::All;

    wgpu::DepthStencilState depthStencil;
    if (renderPassDepthStencilFormat != wgpu::TextureFormat::Undefined) {
        depthStencil.format = renderPassDepthStencilFormat;
        depthStencil.depthWriteEnabled = false;
        depthStencil.depthCompare = wgpu::CompareFunction::Always;
        descriptor.depthStencil = &depthStencil;
    }

    wgpu::FragmentState fragment;
    fragment.module = shaderModule;
    fragment.entryPoint = fsEntryPoint;
    fragment.constantCount = 0;
    fragment.constants = nullptr;
    fragment.targetCount = 1;
    fragment.targets = &colorTarget;
    descriptor.fragment = &fragment;

    descriptor.vertex.module = shaderModule;
    descriptor.vertex.entryPoint = vsEntryPoint;
    descriptor.vertex.constantCount = 0;
    descriptor.vertex.constants = nullptr;
    descriptor.vertex.bufferCount = 0;
    descriptor.vertex.buffers = nullptr;

    descriptor.primitive.frontFace = wgpu::FrontFace::CCW;
    descriptor.primitive.cullMode = wgpu::CullMode::None;
    descriptor.primitive.topology = wgpu::PrimitiveTopology::TriangleStrip;
    descriptor.primitive.stripIndexFormat = wgpu::IndexFormat::Undefined;

    descriptor.multisample.count = static_cast<uint8_t>(sampleCount);
    descriptor.multisample.mask = 0xFFFFFFFF;
    descriptor.multisample.alphaToCoverageEnabled = false;

    std::optional<skgpu::graphite::DawnErrorChecker> errorChecker;
    if (sharedContext->dawnCaps()->allowScopedErrorChecks()) {
        errorChecker.emplace(sharedContext);
    }
    auto pipeline = sharedContext->device().CreateRenderPipeline(&descriptor);
    if (errorChecker.has_value() &&
        errorChecker->popErrorScopes() != skgpu::graphite::DawnErrorType::kNoError) {
        return nullptr;
    }
    return pipeline;
}

}  // namespace

namespace skgpu::graphite {

// ============================================================================
// 1. DawnBuffer (`src/gpu/graphite/dawn/DawnBuffer.cpp`)
// ============================================================================

sk_sp<DawnBuffer> DawnBuffer::Make(const DawnSharedContext* sharedContext,
                                   size_t size,
                                   BufferType type,
                                   AccessPattern accessPattern,
                                   std::string_view label) {
    RsDawnBufferCreatePlan plan{};
    skia_rs_graphite_dawn_plan_buffer_create(
            size,
            static_cast<int32_t>(type),
            static_cast<uint8_t>(accessPattern),
            sharedContext->caps()->drawBufferCanBeMapped() ? 1 : 0,
            &plan);
    if (!plan.valid) {
        return nullptr;
    }

    wgpu::BufferDescriptor desc;
    desc.usage = static_cast<wgpu::BufferUsage>(plan.usage);
    desc.size = plan.size;
    desc.mappedAtCreation = plan.mapped_at_creation != 0;

    auto buffer = sharedContext->device().CreateBuffer(&desc);
    if (!buffer) {
        return {};
    }

    void* mappedAtCreationPtr = nullptr;
    if (desc.mappedAtCreation) {
        mappedAtCreationPtr = buffer.GetMappedRange();
        SkASSERT(mappedAtCreationPtr);
    }

    return sk_sp<DawnBuffer>(
            new DawnBuffer(sharedContext, size, std::move(buffer), mappedAtCreationPtr, label));
}

DawnBuffer::DawnBuffer(const DawnSharedContext* sharedContext,
                       size_t size,
                       wgpu::Buffer buffer,
                       void* mappedAtCreationPtr,
                       std::string_view label)
        : Buffer(sharedContext,
                 size,
                 Protected::kNo,
                 label,
                 /*reusableRequiresPurgeable=*/buffer.GetUsage() & wgpu::BufferUsage::MapWrite,
                 /*requiresPrepareForReturnToCache=*/
                 buffer.GetUsage() & wgpu::BufferUsage::MapWrite)
        , fBuffer(std::move(buffer)) {
    fMapPtr = mappedAtCreationPtr;
    this->synchronizeBackendLabel();
}

bool DawnBuffer::prepareForReturnToCache(Resource::TakeRefFunc takeRef, void* takeRefCtx) {
    SkASSERT(fBuffer.GetUsage() & wgpu::BufferUsage::MapWrite);
    if (this->isMapped()) {
        return false;
    }
    takeRef(takeRefCtx);
    this->asyncMap(
            [](void* ctx, skgpu::CallbackResult result) {
                sk_sp<DawnBuffer> buffer(static_cast<DawnBuffer*>(ctx));
                if (result != skgpu::CallbackResult::kSuccess) {
                    buffer->setDeleteASAP();
                }
            },
            this);
    return true;
}

void DawnBuffer::onAsyncMap(GpuFinishedProc proc, GpuFinishedContext ctx) {
    SkASSERT(this->sharedContext()->caps()->bufferMapsAreAsync());

    if (proc) {
        SKGPU_ASSERT_SINGLE_OWNER(&fSingleAsyncMapCallbacksOwner)
        if (this->isMapped()) {
            proc(ctx, CallbackResult::kSuccess);
            return;
        }
        fAsyncMapCallbacks.emplace_back(proc, ctx);
    }
    if (this->isUnmappable()) {
        return;
    }
    SkASSERT(fBuffer);
    SkASSERT((fBuffer.GetUsage() & wgpu::BufferUsage::MapRead) ||
             (fBuffer.GetUsage() & wgpu::BufferUsage::MapWrite));
    SkASSERT(fBuffer.GetMapState() == wgpu::BufferMapState::Unmapped);

    wgpu::MapMode mode = static_cast<wgpu::MapMode>(
            skia_rs_graphite_dawn_buffer_async_map_mode(static_cast<uint64_t>(fBuffer.GetUsage())));
    auto buffer = sk_ref_sp(this);

#if defined(__EMSCRIPTEN__)
    fBuffer.MapAsync(
            mode,
            0,
            fBuffer.GetSize(),
            [](WGPUBufferMapAsyncStatus s, void* userData) {
                sk_sp<DawnBuffer> buffer(static_cast<DawnBuffer*>(userData));
                buffer->mapCallback(s, /*message=*/nullptr);
            },
            buffer.release());
#else
    fBuffer.MapAsync(
            mode,
            0,
            fBuffer.GetSize(),
            wgpu::CallbackMode::AllowSpontaneous,
            [buffer](wgpu::MapAsyncStatus s, wgpu::StringView m) {
                buffer->mapCallback(s, m);
            });
#endif
}

void DawnBuffer::onMap() {
    SKIA_LOG_W("Synchronous buffer mapping not supported in Dawn. Failing map request.");
}

void DawnBuffer::onUnmap() {
    SkASSERT(fBuffer);
    SkASSERT(this->isUnmappable());

    fMapPtr = nullptr;
    fBuffer.Unmap();
}

template <typename StatusT, typename MessageT>
void DawnBuffer::mapCallback(StatusT status, MessageT message) {
    SKGPU_ASSERT_SINGLE_OWNER(&fSingleAsyncMapCallbacksOwner)

    uint32_t rawStatus = static_cast<uint32_t>(status);
    if (skia_rs_graphite_dawn_is_buffer_map_succeeded(rawStatus)) {
        if (this->fBuffer.GetUsage() & wgpu::BufferUsage::MapWrite) {
            this->fMapPtr = this->fBuffer.GetMappedRange();
        } else {
            this->fMapPtr = const_cast<void*>(this->fBuffer.GetConstMappedRange());
        }
    } else {
#if !defined(__EMSCRIPTEN__)
        char statusBuf[64]{};
        size_t n = skia_rs_graphite_dawn_buffer_map_error_name(
                rawStatus, reinterpret_cast<uint8_t*>(statusBuf), sizeof(statusBuf) - 1);
        statusBuf[n < sizeof(statusBuf) ? n : sizeof(statusBuf) - 1] = '\0';
        SKIA_LOG(SkLogPriority::kError,
                 "Buffer async map failed with status %s, message '%.*s'.",
                 statusBuf,
                 static_cast<int>(message.length),
                 message.data);
#endif
        for (auto& cb : this->fAsyncMapCallbacks) {
            cb.setFailureResult();
        }
    }
    this->fAsyncMapCallbacks.clear();
}

bool DawnBuffer::isUnmappable() const {
    return skia_rs_graphite_dawn_is_buffer_unmappable(
                   static_cast<uint32_t>(fBuffer.GetMapState())) != 0;
}

void DawnBuffer::freeGpuData() {
    if (fBuffer) {
        fBuffer.Destroy();
        fBuffer = nullptr;
    }
}

void DawnBuffer::setBackendLabel(char const* label) {
    SkASSERT(label);
    if (sharedContext()->caps()->setBackendLabels()) {
        fBuffer.SetLabel(label);
    }
}

const wgpu::BindGroup* DawnBuffer::getCachedSingleBufferBindGroup(size_t bindingSize) const {
    for (auto& cachedGroup : fCachedSingleBufferBindGroups) {
        if (cachedGroup.first == bindingSize) {
            return &cachedGroup.second;
        }
    }
    return nullptr;
}

void DawnBuffer::addCachedSingleBufferBindGroup(wgpu::BindGroup bindGroup,
                                                size_t bindingSize) const {
    fCachedSingleBufferBindGroups.push_back({bindingSize, bindGroup});
}

// ============================================================================
// 2. DawnTexture (`src/gpu/graphite/dawn/DawnTexture.cpp`)
// ============================================================================

wgpu::Texture DawnTexture::MakeDawnTexture(const DawnSharedContext* sharedContext,
                                           SkISize dimensions,
                                           const TextureInfo& info) {
    const auto* caps = sharedContext->dawnCaps();
    const auto& dawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(info);
    RsDawnTextureInfoData rsInfo = to_rs_tex_info(dawnInfo);

    RsDawnTextureCreatePlan plan{};
    skia_rs_graphite_dawn_plan_texture_create(
            dimensions.width(),
            dimensions.height(),
            caps->maxTextureSize(),
            &rsInfo,
            caps->isTexturable(info, /*allowMSAA=*/true) ? 1 : 0,
            caps->isReadable(info, /*allowMSAA=*/true) ? 1 : 0,
            caps->isRenderable(info) ? 1 : 0,
            caps->isStorage(info) ? 1 : 0,
            &plan);

    if (!plan.valid) {
        if (plan.too_large) {
            SKIA_LOG_E("Texture creation failure: dimensions %d x %d too large.",
                       dimensions.width(),
                       dimensions.height());
        }
        return {};
    }

    wgpu::TextureDescriptor desc;
    desc.usage = static_cast<wgpu::TextureUsage>(plan.usage);
    desc.dimension = static_cast<wgpu::TextureDimension>(plan.dimension);
    desc.size.width = plan.width;
    desc.size.height = plan.height;
    desc.size.depthOrArrayLayers = plan.depth_or_array_layers;
    desc.format = static_cast<wgpu::TextureFormat>(plan.format);
    desc.mipLevelCount = plan.mip_level_count;
    desc.sampleCount = plan.sample_count;
    desc.viewFormatCount = 0;
    desc.viewFormats = nullptr;

    auto texture = sharedContext->device().CreateTexture(&desc);
    if (!texture) {
        return {};
    }
    return texture;
}

static bool has_transient_usage(const TextureInfo& info) {
    const auto& dawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(info);
    return skia_rs_graphite_dawn_has_transient_usage(static_cast<uint64_t>(dawnInfo.fUsage)) != 0;
}

DawnTexture::DawnTexture(const DawnSharedContext* sharedContext,
                         SkISize dimensions,
                         const TextureInfo& info,
                         wgpu::Texture texture,
                         wgpu::TextureView sampleTextureView,
                         wgpu::TextureView renderTextureView,
                         Ownership ownership,
                         std::string_view label)
        : Texture(sharedContext,
                  dimensions,
                  info,
                  /*isTransient=*/has_transient_usage(info),
                  /*mutableState=*/nullptr,
                  ownership,
                  label)
        , fTexture(std::move(texture))
        , fSampleTextureView(std::move(sampleTextureView))
        , fRenderTextureView(std::move(renderTextureView)) {
    this->synchronizeBackendLabel();
}

std::pair<wgpu::TextureView, wgpu::TextureView> DawnTexture::CreateTextureViews(
        const wgpu::Texture& texture, const TextureInfo& info) {
    const auto& dawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(info);
    RsDawnTextureInfoData rsInfo = to_rs_tex_info(dawnInfo);
    RsDawnTextureViewsPlan plan{};
    skia_rs_graphite_dawn_plan_texture_views(&rsInfo, &plan);

    if (plan.is_all_aspect) {
        wgpu::TextureViewDescriptor viewDesc = {};
        viewDesc.dimension = static_cast<wgpu::TextureViewDimension>(plan.dimension);
        viewDesc.baseArrayLayer = plan.base_array_layer;
        viewDesc.arrayLayerCount = plan.array_layer_count;
#if !defined(__EMSCRIPTEN__)
        if (plan.attach_ycbcr) {
            viewDesc.nextInChain = &dawnInfo.fYcbcrVkDescriptor;
        }
#endif
        wgpu::TextureView sampleTextureView = texture.CreateView(&viewDesc);
        wgpu::TextureView renderTextureView;
        if (plan.needs_separate_render_view) {
            viewDesc.baseMipLevel = plan.render_base_mip_level;
            viewDesc.mipLevelCount = plan.render_mip_level_count;
            renderTextureView = texture.CreateView(&viewDesc);
        } else {
            renderTextureView = sampleTextureView;
        }
        return {sampleTextureView, renderTextureView};
    }

#if defined(__EMSCRIPTEN__)
    SkASSERT(false);
    return {};
#else
    SkASSERT(dawnInfo.fAspect == wgpu::TextureAspect::Plane0Only ||
             dawnInfo.fAspect == wgpu::TextureAspect::Plane1Only ||
             dawnInfo.fAspect == wgpu::TextureAspect::Plane2Only);
    wgpu::TextureViewDescriptor planeViewDesc = {};
    planeViewDesc.format = static_cast<wgpu::TextureFormat>(plan.view_format);
    planeViewDesc.dimension = static_cast<wgpu::TextureViewDimension>(plan.dimension);
    planeViewDesc.aspect = static_cast<wgpu::TextureAspect>(plan.aspect);
    planeViewDesc.baseArrayLayer = plan.base_array_layer;
    planeViewDesc.arrayLayerCount = plan.array_layer_count;
    wgpu::TextureView planeTextureView = texture.CreateView(&planeViewDesc);
    return {planeTextureView, planeTextureView};
#endif
}

sk_sp<Texture> DawnTexture::Make(const DawnSharedContext* sharedContext,
                                 SkISize dimensions,
                                 const TextureInfo& info,
                                 std::string_view label) {
    auto texture = MakeDawnTexture(sharedContext, dimensions, info);
    if (!texture) {
        return {};
    }
    auto [sampleTextureView, renderTextureView] = CreateTextureViews(texture, info);
    return sk_sp<Texture>(new DawnTexture(sharedContext,
                                          dimensions,
                                          info,
                                          std::move(texture),
                                          std::move(sampleTextureView),
                                          std::move(renderTextureView),
                                          Ownership::kOwned,
                                          label));
}

sk_sp<Texture> DawnTexture::MakeWrapped(const DawnSharedContext* sharedContext,
                                        SkISize dimensions,
                                        const TextureInfo& info,
                                        wgpu::Texture texture,
                                        std::string_view label) {
    if (!texture) {
        SKIA_LOG_E("No valid texture passed into MakeWrapped\n");
        return {};
    }
    auto [sampleTextureView, renderTextureView] = CreateTextureViews(texture, info);
    return sk_sp<Texture>(new DawnTexture(sharedContext,
                                          dimensions,
                                          info,
                                          std::move(texture),
                                          std::move(sampleTextureView),
                                          std::move(renderTextureView),
                                          Ownership::kWrapped,
                                          label));
}

sk_sp<Texture> DawnTexture::MakeWrapped(const DawnSharedContext* sharedContext,
                                        SkISize dimensions,
                                        const TextureInfo& info,
                                        const wgpu::TextureView& textureView,
                                        std::string_view label) {
    if (!textureView) {
        SKIA_LOG_E("No valid texture view passed into MakeWrapped\n");
        return {};
    }
    return sk_sp<Texture>(new DawnTexture(sharedContext,
                                          dimensions,
                                          info,
                                          /*texture=*/nullptr,
                                          /*sampleTextureView=*/textureView,
                                          /*renderTextureView=*/textureView,
                                          Ownership::kWrapped,
                                          label));
}

void DawnTexture::freeGpuData() {
    if (this->ownership() != Ownership::kWrapped && fTexture) {
        fTexture.Destroy();
    }
    fTexture = nullptr;
    fSampleTextureView = nullptr;
    fRenderTextureView = nullptr;
}

void DawnTexture::setBackendLabel(char const* label) {
    if (!sharedContext()->caps()->setBackendLabels()) {
        return;
    }
    SkASSERT(label);
    if (fTexture) {
        fTexture.SetLabel(label);
    }
    SkASSERT(fSampleTextureView);
    SkASSERT(fRenderTextureView);
    bool sameView = (fSampleTextureView.Get() == fRenderTextureView.Get());
    size_t labelLen = std::char_traits<char>::length(label);
    size_t sLen = 0, rLen = 0;
    skia_rs_graphite_dawn_format_texture_view_labels(
            reinterpret_cast<const uint8_t*>(label),
            labelLen,
            sameView ? 1 : 0,
            nullptr,
            0,
            &sLen,
            nullptr,
            0,
            &rLen);
    std::string sBuf(sLen, '\0');
    std::string rBuf(rLen, '\0');
    skia_rs_graphite_dawn_format_texture_view_labels(
            reinterpret_cast<const uint8_t*>(label),
            labelLen,
            sameView ? 1 : 0,
            reinterpret_cast<uint8_t*>(sBuf.data()),
            sBuf.size(),
            &sLen,
            reinterpret_cast<uint8_t*>(rBuf.data()),
            rBuf.size(),
            &rLen);
    if (sameView) {
        fSampleTextureView.SetLabel(sBuf.c_str());
    } else {
        fSampleTextureView.SetLabel(sBuf.c_str());
        fRenderTextureView.SetLabel(rBuf.c_str());
    }
}

const wgpu::BindGroup* DawnTexture::getCachedSingleTextureBindGroup(const Sampler* sampler) const {
    SkASSERT(sampler);
    for (auto& cachedGroup : fCachedSingleTextureBindGroups) {
        if (cachedGroup.first->uniqueID() == sampler->uniqueID()) {
            return &cachedGroup.second;
        }
    }
    return nullptr;
}

void DawnTexture::addCachedSingleTextureBindGroup(wgpu::BindGroup bindGroup,
                                                  const Sampler* sampler) const {
    SkASSERT(sampler);
    fCachedSingleTextureBindGroups.push_back({sampler, bindGroup});
}

// ============================================================================
// 3. DawnSampler (`src/gpu/graphite/dawn/DawnSampler.cpp`)
// ============================================================================

DawnSampler::DawnSampler(const DawnSharedContext* sharedContext,
                         SamplerDesc samplerDesc,
                         wgpu::Sampler sampler)
        : Sampler(sharedContext), fSampler(std::move(sampler)), fSamplerDesc(samplerDesc) {}

sk_sp<DawnSampler> DawnSampler::Make(const DawnSharedContext* sharedContext,
                                     SamplerDesc samplerDesc) {
    const SkSamplingOptions& samplingOptions = samplerDesc.samplingOptions();
    RsImmutableSamplerInfo immInfo{};
    if (samplerDesc.isImmutable()) {
        ImmutableSamplerInfo info = samplerDesc.immutableSamplerInfo();
        immInfo.non_format_ycbcr_conversion_info = info.fNonFormatYcbcrConversionInfo;
        immInfo.format = info.fFormat;
    }

    RsDawnSamplerCreatePlan plan{};
    bool setLabels = sharedContext->caps()->setBackendLabels();
    size_t labelLen = skia_rs_graphite_dawn_plan_sampler_create(
            static_cast<uint32_t>(samplerDesc.tileModeX()),
            static_cast<uint32_t>(samplerDesc.tileModeY()),
            static_cast<uint32_t>(samplingOptions.filter),
            static_cast<uint32_t>(samplingOptions.mipmap),
            samplerDesc.isImmutable() ? 1 : 0,
            immInfo,
            setLabels ? 1 : 0,
            &plan,
            nullptr,
            0);

    std::string label;
    if (setLabels && labelLen > 0) {
        label.resize(labelLen);
        skia_rs_graphite_dawn_plan_sampler_create(
                static_cast<uint32_t>(samplerDesc.tileModeX()),
                static_cast<uint32_t>(samplerDesc.tileModeY()),
                static_cast<uint32_t>(samplingOptions.filter),
                static_cast<uint32_t>(samplingOptions.mipmap),
                samplerDesc.isImmutable() ? 1 : 0,
                immInfo,
                1,
                nullptr,
                reinterpret_cast<uint8_t*>(label.data()),
                label.size());
    }

    wgpu::SamplerDescriptor desc;
    desc.addressModeU = static_cast<wgpu::AddressMode>(plan.address_mode_u);
    desc.addressModeV = static_cast<wgpu::AddressMode>(plan.address_mode_v);
    desc.magFilter = static_cast<wgpu::FilterMode>(plan.mag_filter);
    desc.minFilter = static_cast<wgpu::FilterMode>(plan.min_filter);
    desc.mipmapFilter = static_cast<wgpu::MipmapFilterMode>(plan.mipmap_filter);
    desc.lodMinClamp = plan.lod_min_clamp;
    desc.lodMaxClamp = plan.lod_max_clamp;
    desc.maxAnisotropy = plan.max_anisotropy;
    desc.compare = static_cast<wgpu::CompareFunction>(plan.compare);

#if !defined(__EMSCRIPTEN__)
    wgpu::YCbCrVkDescriptor ycbcrDescriptor{};
    if (plan.has_ycbcr) {
        ycbcrDescriptor.vkFormat = plan.ycbcr.vk_format;
        ycbcrDescriptor.vkYCbCrModel = plan.ycbcr.vk_ycbcr_model;
        ycbcrDescriptor.vkYCbCrRange = plan.ycbcr.vk_ycbcr_range;
        ycbcrDescriptor.vkComponentSwizzleRed = plan.ycbcr.vk_component_swizzle_red;
        ycbcrDescriptor.vkComponentSwizzleGreen = plan.ycbcr.vk_component_swizzle_green;
        ycbcrDescriptor.vkComponentSwizzleBlue = plan.ycbcr.vk_component_swizzle_blue;
        ycbcrDescriptor.vkComponentSwizzleAlpha = plan.ycbcr.vk_component_swizzle_alpha;
        ycbcrDescriptor.vkXChromaOffset = plan.ycbcr.vk_x_chroma_offset;
        ycbcrDescriptor.vkYChromaOffset = plan.ycbcr.vk_y_chroma_offset;
        ycbcrDescriptor.vkChromaFilter =
                static_cast<wgpu::FilterMode>(plan.ycbcr.vk_chroma_filter);
        ycbcrDescriptor.forceExplicitReconstruction =
                plan.ycbcr.force_explicit_reconstruction != 0;
        ycbcrDescriptor.externalFormat = plan.ycbcr.external_format;
        desc.nextInChain = &ycbcrDescriptor;
    }
#endif

    if (setLabels) {
        desc.label = label.c_str();
    }

    auto sampler = sharedContext->device().CreateSampler(&desc);
    if (!sampler) {
        return {};
    }
    return sk_sp<DawnSampler>(new DawnSampler(sharedContext, samplerDesc, std::move(sampler)));
}

void DawnSampler::freeGpuData() {
    fSampler = nullptr;
}

// ============================================================================
// 4. DawnSharedContext (`src/gpu/graphite/dawn/DawnSharedContext.cpp`)
// ============================================================================

sk_sp<SharedContext> DawnSharedContext::Make(const DawnBackendContext& backendContext,
                                             const ContextOptions& options) {
    if (!backendContext.fDevice || !backendContext.fQueue) {
        return {};
    }

    size_t wgslLen = skia_rs_graphite_dawn_noop_fragment_wgsl(nullptr, 0);
    std::string noopCode(wgslLen, '\0');
    skia_rs_graphite_dawn_noop_fragment_wgsl(
            reinterpret_cast<uint8_t*>(noopCode.data()), noopCode.size());
    auto noopFragment = create_wgsl_shader_module(backendContext.fDevice, noopCode.c_str(), "no-op");
    if (!noopFragment) {
        return {};
    }

    auto caps = std::make_unique<const DawnCaps>(backendContext, options);
    return sk_sp<SharedContext>(new DawnSharedContext(backendContext,
                                                      std::move(caps),
                                                      std::move(noopFragment),
                                                      options.fExecutor,
                                                      options.fUserDefinedKnownRuntimeEffects));
}

DawnSharedContext::DawnSharedContext(const DawnBackendContext& backendContext,
                                     std::unique_ptr<const DawnCaps> caps,
                                     wgpu::ShaderModule noopFragment,
                                     ExecutorType* executor,
                                     SkSpan<sk_sp<SkRuntimeEffect>> userDefinedKnownRuntimeEffects)
        : SharedContext(std::move(caps),
                        BackendApi::kDawn,
                        executor,
                        userDefinedKnownRuntimeEffects)
        , fInstance(backendContext.fInstance)
        , fDevice(backendContext.fDevice)
        , fQueue(backendContext.fQueue)
        , fTick(backendContext.fTick)
        , fNoopFragment(std::move(noopFragment)) {
    fThreadSafeResourceProvider = std::make_unique<DawnThreadSafeResourceProvider>(
            this->makeResourceProvider(&fSingleOwner, SK_InvalidGenID, kThreadedSafeResourceBudget));

    this->createUniformBuffersBindGroupLayout();
    this->createSingleTextureSamplerBindGroupLayout();
}

DawnSharedContext::~DawnSharedContext() {
    fThreadSafeResourceProvider.reset();
    this->globalCache()->deleteResources();
}

DawnThreadSafeResourceProvider* DawnSharedContext::threadSafeResourceProvider() const {
    return static_cast<DawnThreadSafeResourceProvider*>(fThreadSafeResourceProvider.get());
}

std::unique_ptr<ResourceProvider> DawnSharedContext::makeResourceProvider(
        SingleOwner* singleOwner, uint32_t recorderID, size_t resourceBudget) {
    return std::unique_ptr<ResourceProvider>(
            new DawnResourceProvider(this, singleOwner, recorderID, resourceBudget));
}

void DawnSharedContext::deviceTick(Context* context) {
#if !defined(__EMSCRIPTEN__)
    this->device().Tick();
#endif
    context->checkAsyncWorkCompletion();
}

void DawnSharedContext::createUniformBuffersBindGroupLayout() {
    const Caps* caps = this->caps();
    RsDawnUniformBglPlan plan{};
    skia_rs_graphite_dawn_plan_uniform_bgls(caps->storageBufferSupport() ? 1 : 0, &plan);

    std::array<wgpu::BindGroupLayoutEntry, DawnGraphicsPipeline::kMaxNumUniformBuffers> entries;
    for (size_t i = 0; i < entries.size(); ++i) {
        const auto& pe = plan.entries[i];
        entries[i].binding = pe.binding;
        entries[i].visibility = static_cast<wgpu::ShaderStage>(pe.visibility);
        if (pe.is_buffer) {
            entries[i].buffer.type = static_cast<wgpu::BufferBindingType>(pe.buffer_type);
            entries[i].buffer.hasDynamicOffset = pe.has_dynamic_offset != 0;
            entries[i].buffer.minBindingSize = pe.min_binding_size;
        } else {
            entries[i].texture.sampleType =
                    static_cast<wgpu::TextureSampleType>(pe.texture_sample_type);
            entries[i].texture.viewDimension =
                    static_cast<wgpu::TextureViewDimension>(pe.texture_view_dimension);
            entries[i].texture.multisampled = pe.texture_multisampled != 0;
        }
    }

    wgpu::BindGroupLayoutDescriptor groupLayoutDesc;
    if (caps->setBackendLabels()) {
        groupLayoutDesc.label = "Uniform buffers bind group layout";
    }
    groupLayoutDesc.entryCount = entries.size();
    groupLayoutDesc.entries = entries.data();

    for (size_t i = 0; i < 4; ++i) {
        entries[2].visibility = static_cast<wgpu::ShaderStage>(plan.visibilities[i]);
        fUniformBuffersBindGroupLayouts[i] = this->device().CreateBindGroupLayout(&groupLayoutDesc);
    }
}

void DawnSharedContext::createSingleTextureSamplerBindGroupLayout() {
    const Caps* caps = this->caps();
    RsDawnSingleTextureSamplerBglPlan plan{};
    skia_rs_graphite_dawn_plan_single_tex_sampler_bgl(&plan);

    std::array<wgpu::BindGroupLayoutEntry, 2> entries;
    entries[0].binding = plan.sampler_binding;
    entries[0].visibility = static_cast<wgpu::ShaderStage>(plan.sampler_visibility);
    entries[0].sampler.type = static_cast<wgpu::SamplerBindingType>(plan.sampler_type);

    entries[1].binding = plan.texture_binding;
    entries[1].visibility = static_cast<wgpu::ShaderStage>(plan.texture_visibility);
    entries[1].texture.sampleType = static_cast<wgpu::TextureSampleType>(plan.texture_sample_type);
    entries[1].texture.viewDimension =
            static_cast<wgpu::TextureViewDimension>(plan.texture_view_dimension);
    entries[1].texture.multisampled = plan.texture_multisampled != 0;

    wgpu::BindGroupLayoutDescriptor groupLayoutDesc;
    if (caps->setBackendLabels()) {
        groupLayoutDesc.label = "Single texture + sampler bind group layout";
    }
    groupLayoutDesc.entryCount = entries.size();
    groupLayoutDesc.entries = entries.data();
    fSingleTextureSamplerBindGroupLayout = this->device().CreateBindGroupLayout(&groupLayoutDesc);
}

sk_sp<GraphicsPipeline> DawnSharedContext::createGraphicsPipeline(
        const RuntimeEffectDictionary* runtimeDict,
        const UniqueKey& pipelineKey,
        const GraphicsPipelineDesc& pipelineDesc,
        const RenderPassDesc& renderPassDesc,
        SkEnumBitMask<PipelineCreationFlags> pipelineCreationFlags,
        uint32_t compilationID) {
    return DawnGraphicsPipeline::Make(this,
                                      runtimeDict,
                                      pipelineKey,
                                      pipelineDesc,
                                      renderPassDesc,
                                      pipelineCreationFlags,
                                      compilationID);
}

// ============================================================================
// 5. DawnResourceProvider (`src/gpu/graphite/dawn/DawnResourceProvider.cpp`)
// ============================================================================

class DawnResourceProvider::IntrinsicConstantsManager {
public:
    explicit IntrinsicConstantsManager(DawnResourceProvider* resourceProvider)
            : fResourceProvider(resourceProvider)
            , fTracker(skia_rs_graphite_dawn_intrinsic_tracker_new()) {}

    ~IntrinsicConstantsManager() {
        this->dropIds([this](uint64_t* buf, size_t cap) {
            return skia_rs_graphite_dawn_intrinsic_tracker_clear_all(fTracker, buf, cap);
        });
        skia_rs_graphite_dawn_intrinsic_tracker_destroy(fTracker);
    }

    BindBufferInfo add(DawnCommandBuffer* cb, UniformDataBlock intrinsicValues) {
        const Caps* caps = fResourceProvider->dawnSharedContext()->caps();
        uint64_t nowNs = steady_tp_to_ns(skgpu::StdSteadyClock::now());

        RsIntrinsicLookupResult res{};
        skia_rs_graphite_dawn_intrinsic_tracker_lookup_or_prepare(
                fTracker,
                reinterpret_cast<const uint8_t*>(intrinsicValues.data()),
                intrinsicValues.size(),
                caps->requiredUniformBufferAlignment(),
                nowNs,
                &res);

        if (res.action == 0) {
            // Cache hit
            sk_sp<DawnBuffer>* found = fBuffers.find(res.buffer_id);
            SkASSERT(found && *found);
            cb->trackResource(*found);
            return {found->get(), res.offset, res.size};
        }

        SkASSERT(!cb->hasActivePassEncoder());

        sk_sp<DawnBuffer> targetBuffer;
        uint32_t offset = res.offset;

        if (res.action == 2) {
            // Need new buffer
            targetBuffer = fResourceProvider->findOrCreateDawnBuffer(
                    res.new_buffer_size,
                    BufferType::kUniform,
                    AccessPattern::kGpuOnly,
                    "IntrinsicConstantBuffer");
            if (!targetBuffer) {
                return {};
            }
            uint64_t newId = skia_rs_graphite_dawn_intrinsic_tracker_commit_new(
                    fTracker,
                    reinterpret_cast<const uint8_t*>(intrinsicValues.data()),
                    intrinsicValues.size(),
                    nowNs);
            fBuffers.set(newId, targetBuffer);
            offset = 0;
        } else {
            sk_sp<DawnBuffer>* found = fBuffers.find(res.buffer_id);
            SkASSERT(found && *found);
            targetBuffer = *found;
        }

        fResourceProvider->dawnSharedContext()->queue().WriteBuffer(
                targetBuffer->dawnBuffer(),
                offset,
                intrinsicValues.data(),
                intrinsicValues.size());
        cb->trackResource(targetBuffer);
        return {targetBuffer.get(), offset, res.size};
    }

    void purgeResourcesNotUsedSince(StdSteadyClock::time_point purgeTime,
                                    std::optional<StdSteadyClock::time_point> quitPurgingTime) {
        uint64_t purgeNs = steady_tp_to_ns(purgeTime);
        uint64_t quitNs = quitPurgingTime.has_value() ? steady_tp_to_ns(*quitPurgingTime) : 0;
        uint64_t nowNs = steady_tp_to_ns(skgpu::StdSteadyClock::now());
        this->dropIds([&](uint64_t* buf, size_t cap) {
            return skia_rs_graphite_dawn_intrinsic_tracker_purge(
                    fTracker,
                    purgeNs,
                    quitPurgingTime.has_value() ? 1 : 0,
                    quitNs,
                    nowNs,
                    buf,
                    cap);
        });
    }

    void releasePendingIntrinsicBuffers() {
        this->dropIds([this](uint64_t* buf, size_t cap) {
            return skia_rs_graphite_dawn_intrinsic_tracker_release_pending(fTracker, buf, cap);
        });
    }

    void freeGpuResources() {
        this->purgeResourcesNotUsedSince(skgpu::StdSteadyClock::now(), std::nullopt);
    }

private:
    template <typename Fn>
    void dropIds(Fn&& fn) {
        uint64_t stackBuf[32];
        size_t n = fn(stackBuf, std::size(stackBuf));
        size_t limit = n < std::size(stackBuf) ? n : std::size(stackBuf);
        for (size_t i = 0; i < limit; ++i) {
            fBuffers.remove(stackBuf[i]);
        }
    }

    const raw_ptr<DawnResourceProvider> fResourceProvider;
    RsIntrinsicTrackerOpaque* fTracker;
    skia_private::THashMap<uint64_t, sk_sp<DawnBuffer>> fBuffers;
};

DawnResourceProvider::BlitWithDrawEncoder::BlitWithDrawEncoder(wgpu::RenderPipeline pipeline,
                                                               bool srcIsMSAA)
        : fPipeline(std::move(pipeline)), fSrcIsMSAA(srcIsMSAA) {}

void DawnResourceProvider::BlitWithDrawEncoder::EncodeBlit(
        const wgpu::Device& device,
        const wgpu::RenderPassEncoder& renderEncoder,
        const wgpu::TextureView& srcTextureView,
        const SkIPoint& srcOffset,
        const SkIRect& dstBounds) {
    SkASSERT(fPipeline);
    RsDawnBlitEncodePlan plan{};
    skia_rs_graphite_dawn_plan_blit_encode(
            fSrcIsMSAA ? 1 : 0,
            srcOffset.x(),
            srcOffset.y(),
            dstBounds.left(),
            dstBounds.top(),
            dstBounds.right(),
            dstBounds.bottom(),
            &plan);

    renderEncoder.SetPipeline(fPipeline);

    wgpu::BindGroupEntry entry;
    entry.binding = plan.binding;
    entry.textureView = srcTextureView;

    wgpu::BindGroupDescriptor desc;
    desc.layout = fPipeline.GetBindGroupLayout(0);
    desc.entryCount = 1;
    desc.entries = &entry;

    auto bindGroup = device.CreateBindGroup(&desc);
    renderEncoder.SetBindGroup(0, bindGroup);
    renderEncoder.SetScissorRect(plan.scissor_x, plan.scissor_y, plan.scissor_w, plan.scissor_h);
    renderEncoder.SetViewport(
            plan.viewport_x, plan.viewport_y, plan.viewport_w, plan.viewport_h, 0, 1);
    renderEncoder.Draw(plan.vertex_count, plan.instance_count, plan.first_vertex, plan.first_instance);
}

DawnResourceProvider::DawnResourceProvider(SharedContext* sharedContext,
                                           SingleOwner* singleOwner,
                                           uint32_t recorderID,
                                           size_t resourceBudget)
        : ResourceProvider(sharedContext, singleOwner, recorderID, resourceBudget)
        , fSingleOwner(singleOwner) {
    fIntrinsicConstantsManager = std::make_unique<IntrinsicConstantsManager>(this);
    (void)fSingleOwner;
}

DawnResourceProvider::~DawnResourceProvider() = default;

DawnResourceProvider::BlitWithDrawEncoder DawnResourceProvider::findOrCreateBlitWithDrawEncoder(
        const RenderPassDesc& renderPassDesc, SampleCount srcSampleCount) {
    SkASSERT(srcSampleCount == SampleCount::k1 || srcSampleCount == SampleCount::k4);
    const bool srcIsMSAA = srcSampleCount > SampleCount::k1;
    const uint32_t pipelineKey =
            this->dawnSharedContext()->dawnCaps()->getRenderPassDescKeyForPipeline(
                    renderPassDesc, srcIsMSAA);
    wgpu::RenderPipeline pipeline = fBlitWithDrawPipelines[pipelineKey];
    if (!pipeline) {
        size_t wgslLen = 0, entryLen = 0;
        skia_rs_graphite_dawn_generate_blit_wgsl(
                static_cast<uint8_t>(srcSampleCount),
                nullptr,
                0,
                &wgslLen,
                nullptr,
                0,
                &entryLen);
        std::string wgsl(wgslLen, '\0');
        std::string fsEntry(entryLen, '\0');
        skia_rs_graphite_dawn_generate_blit_wgsl(
                static_cast<uint8_t>(srcSampleCount),
                reinterpret_cast<uint8_t*>(wgsl.data()),
                wgsl.size(),
                &wgslLen,
                reinterpret_cast<uint8_t*>(fsEntry.data()),
                fsEntry.size(),
                &entryLen);

        auto shaderModule = create_wgsl_shader_module(dawnSharedContext()->device(), wgsl.c_str());
        pipeline = create_blit_render_pipeline(
                dawnSharedContext(),
                "BlitWithDraw",
                std::move(shaderModule),
                "VS",
                fsEntry.c_str(),
                TextureFormatToDawnFormat(renderPassDesc.fColorAttachment.fFormat),
                TextureFormatToDawnFormat(renderPassDesc.fDepthStencilAttachment.fFormat),
                renderPassDesc.fColorAttachment.fSampleCount);

        if (pipeline) {
            fBlitWithDrawPipelines.set(pipelineKey, pipeline);
        }
    }
    return BlitWithDrawEncoder(std::move(pipeline), srcIsMSAA);
}

sk_sp<Texture> DawnResourceProvider::onCreateWrappedTexture(const BackendTexture& texture,
                                                            std::string_view label) {
    wgpu::Texture dawnTexture = BackendTextures::GetDawnTexturePtr(texture);
    wgpu::TextureView dawnTextureView = BackendTextures::GetDawnTextureViewPtr(texture);
    SkASSERT(!dawnTexture || !dawnTextureView);

    if (!dawnTexture && !dawnTextureView) {
        return {};
    }
    if (dawnTexture) {
        return DawnTexture::MakeWrapped(this->dawnSharedContext(),
                                        texture.dimensions(),
                                        texture.info(),
                                        std::move(dawnTexture),
                                        label);
    } else {
        return DawnTexture::MakeWrapped(this->dawnSharedContext(),
                                        texture.dimensions(),
                                        texture.info(),
                                        std::move(dawnTextureView),
                                        label);
    }
}

sk_sp<DawnTexture> DawnResourceProvider::findOrCreateDiscardableMSAALoadTexture(
        SkISize dimensions, const TextureInfo& msaaInfo) {
    SkASSERT(msaaInfo.isValid());
    const DawnTextureInfo& msaaDawnInfo = TextureInfoPriv::Get<DawnTextureInfo>(msaaInfo);
    RsDawnTextureInfoData rsIn = to_rs_tex_info(msaaDawnInfo);
    RsDawnTextureInfoData rsOut{};
    skia_rs_graphite_dawn_derive_discardable_msaa_load_info(&rsIn, &rsOut);

    DawnTextureInfo loadInfo = msaaDawnInfo;
    loadInfo.fSampleCount = static_cast<SampleCount>(rsOut.sample_count);
    loadInfo.fUsage = static_cast<wgpu::TextureUsage>(rsOut.usage);

    auto texture = this->findOrCreateShareableTexture(
            dimensions, TextureInfos::MakeDawn(loadInfo), "DiscardableLoadMSAATexture");
    return sk_sp<DawnTexture>(static_cast<DawnTexture*>(texture.release()));
}

sk_sp<ComputePipeline> DawnResourceProvider::createComputePipeline(
        const ComputePipelineDesc& desc) {
    return DawnComputePipeline::Make(this->dawnSharedContext(), desc);
}

sk_sp<Texture> DawnResourceProvider::createTexture(SkISize dimensions,
                                                   const TextureInfo& info,
                                                   std::string_view label) {
    return DawnTexture::Make(this->dawnSharedContext(), dimensions, info, label);
}

sk_sp<Buffer> DawnResourceProvider::createBuffer(size_t size,
                                                 BufferType type,
                                                 AccessPattern accessPattern,
                                                 std::string_view label) {
    return DawnBuffer::Make(this->dawnSharedContext(), size, type, accessPattern, label);
}

sk_sp<Sampler> DawnResourceProvider::createSampler(const SamplerDesc& samplerDesc) {
    return DawnSampler::Make(this->dawnSharedContext(), samplerDesc);
}

BackendTexture DawnResourceProvider::onCreateBackendTexture(SkISize dimensions,
                                                            const TextureInfo& info) {
    wgpu::Texture texture =
            DawnTexture::MakeDawnTexture(this->dawnSharedContext(), dimensions, info);
    if (!texture) {
        return {};
    }
    return BackendTextures::MakeDawn(texture.MoveToCHandle());
}

void DawnResourceProvider::onDeleteBackendTexture(const BackendTexture& texture) {
    SkASSERT(texture.isValid());
    SkASSERT(texture.backend() == BackendApi::kDawn);
    wgpu::TextureView::Acquire(BackendTextures::GetDawnTextureViewPtr(texture));
    wgpu::Texture::Acquire(BackendTextures::GetDawnTexturePtr(texture)).Destroy();
}

DawnSharedContext* DawnResourceProvider::dawnSharedContext() const {
    return static_cast<DawnSharedContext*>(fSharedContext);
}

sk_sp<DawnBuffer> DawnResourceProvider::findOrCreateDawnBuffer(size_t size,
                                                               BufferType type,
                                                               AccessPattern accessPattern,
                                                               std::string_view label) {
    sk_sp<Buffer> buffer = this->findOrCreateNonShareableBuffer(size, type, accessPattern, label);
    DawnBuffer* ptr = static_cast<DawnBuffer*>(buffer.release());
    return sk_sp<DawnBuffer>(ptr);
}

const wgpu::Buffer& DawnResourceProvider::getOrCreateNullBuffer() {
    if (!fNullBuffer) {
        RsDawnNullBufferPlan plan{};
        skia_rs_graphite_dawn_plan_null_buffer(&plan);

        wgpu::BufferDescriptor desc;
        if (fSharedContext->caps()->setBackendLabels()) {
            desc.label = "UnusedBufferSlot";
        }
        desc.usage = static_cast<wgpu::BufferUsage>(plan.usage);
        desc.size = plan.size;
        desc.mappedAtCreation = plan.mapped_at_creation != 0;

        fNullBuffer = this->dawnSharedContext()->device().CreateBuffer(&desc);
        SkASSERT(fNullBuffer);
    }
    return fNullBuffer;
}

const wgpu::TextureView& DawnResourceProvider::getOrCreateNullTextureView() {
    if (!fNullTextureView) {
        RsDawnNullTexturePlan plan{};
        skia_rs_graphite_dawn_plan_null_texture(&plan);

        wgpu::TextureDescriptor desc;
        if (fSharedContext->caps()->setBackendLabels()) {
            desc.label = "UnusedTextureSlot";
        }
        desc.usage = static_cast<wgpu::TextureUsage>(plan.usage);
        desc.dimension = static_cast<wgpu::TextureDimension>(plan.dimension);
        desc.size = {plan.width, plan.height, plan.depth_or_array_layers};
        desc.format = static_cast<wgpu::TextureFormat>(plan.format);
        desc.mipLevelCount = plan.mip_level_count;
        desc.sampleCount = plan.sample_count;

        wgpu::Texture nullTexture = this->dawnSharedContext()->device().CreateTexture(&desc);
        if (nullTexture) {
            fNullTextureView = nullTexture.CreateView();
        }
        SkASSERT(fNullTextureView);
    }
    return fNullTextureView;
}

wgpu::BindGroup DawnResourceProvider::createBindGroup(SkSpan<wgpu::BindGroupEntry> entries,
                                                      const wgpu::BindGroupLayout layout) {
    const auto& device = this->dawnSharedContext()->device();
    wgpu::BindGroupDescriptor desc;
    desc.layout = layout;
    desc.entryCount = entries.size();
    desc.entries = entries.data();
    return device.CreateBindGroup(&desc);
}

wgpu::BindGroup DawnResourceProvider::findOrCreateSingleUniformBindGroup(
        const BindBufferInfo& bufferInfo) {
    SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)
    SkASSERT(this->dawnSharedContext()
                     ->dawnCaps()
                     ->resourceBindingRequirements()
                     .fUsePushConstantsForIntrinsicConstants);

    auto buffer = static_cast<const DawnBuffer*>(bufferInfo.fBuffer);
    if (auto cachedBindGroup = buffer->getCachedSingleBufferBindGroup(bufferInfo.fSize)) {
        return *cachedBindGroup;
    }

    wgpu::BindGroupEntry intrinsicConstantNullEntry;
    intrinsicConstantNullEntry.binding = DawnGraphicsPipeline::kIntrinsicUniformBufferIndex;
    intrinsicConstantNullEntry.buffer = this->getOrCreateNullBuffer();

    wgpu::BindGroupEntry combinedUniformEntry;
    combinedUniformEntry.binding = DawnGraphicsPipeline::kCombinedUniformIndex;
    combinedUniformEntry.offset = 0;
    combinedUniformEntry.buffer = buffer->dawnBuffer();
    combinedUniformEntry.size = skia_rs_graphite_dawn_align_buffer_binding_size(bufferInfo.fSize);

    wgpu::BindGroupEntry storageBufferNullEntry;
    storageBufferNullEntry.binding = DawnGraphicsPipeline::kStorageBufferIndex;
    if (this->dawnSharedContext()->caps()->storageBufferSupport()) {
        storageBufferNullEntry.buffer = this->getOrCreateNullBuffer();
    } else {
        storageBufferNullEntry.textureView = this->getOrCreateNullTextureView();
    }

    std::array<wgpu::BindGroupEntry, kNumUniformEntries> entries = {
            intrinsicConstantNullEntry, combinedUniformEntry, storageBufferNullEntry};

    wgpu::BindGroup bindGroup = this->createBindGroup(
            entries,
            this->dawnSharedContext()->getUniformBuffersBindGroupLayout(wgpu::ShaderStage::None));
    buffer->addCachedSingleBufferBindGroup(bindGroup, bufferInfo.fSize);
    return bindGroup;
}

wgpu::BindGroup DawnResourceProvider::findOrCreateSingleTextureSamplerBindGroup(
        const DawnSampler* sampler, const DawnTexture* texture) {
    SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)
    auto cachedBindGroup = texture->getCachedSingleTextureBindGroup(sampler);
    if (cachedBindGroup) {
        return *cachedBindGroup;
    }

    std::array<wgpu::BindGroupEntry, 2> entries;
    entries[0].binding = 0;
    entries[0].sampler = sampler->dawnSampler();
    entries[1].binding = 1;
    entries[1].textureView = texture->sampleTextureView();

    wgpu::BindGroup bindGroup = this->createBindGroup(
            entries, this->dawnSharedContext()->getSingleTextureSamplerBindGroupLayout());
    texture->addCachedSingleTextureBindGroup(bindGroup, sampler);
    return bindGroup;
}

void DawnResourceProvider::onFreeGpuResources() {
    SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)
    fIntrinsicConstantsManager->freeGpuResources();
}

void DawnResourceProvider::onPurgeResourcesNotUsedSince(
        StdSteadyClock::time_point purgeTime,
        std::optional<StdSteadyClock::time_point> quitPurgingTime) {
    fIntrinsicConstantsManager->purgeResourcesNotUsedSince(purgeTime, quitPurgingTime);
}

BindBufferInfo DawnResourceProvider::findOrCreateIntrinsicBindBufferInfo(
        DawnCommandBuffer* cb, UniformDataBlock intrinsicValues) {
    return fIntrinsicConstantsManager->add(cb, intrinsicValues);
}

void DawnResourceProvider::releasePendingIntrinsicBuffers() {
    fIntrinsicConstantsManager->releasePendingIntrinsicBuffers();
}

DawnThreadSafeResourceProvider::DawnThreadSafeResourceProvider(
        std::unique_ptr<ResourceProvider> resourceProvider)
        : ThreadSafeResourceProvider(std::move(resourceProvider)) {}

}  // namespace skgpu::graphite
