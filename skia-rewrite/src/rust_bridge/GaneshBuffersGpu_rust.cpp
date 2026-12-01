/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4A Module P4.6 C++/Rust FFI bridge (Buffers, GPU, Resources, Provider):
// Replaces 16 C++ files under `src/gpu/ganesh/`:
//   GrAttachment.cpp, GrBufferAllocPool.cpp, GrClientMappedBufferManager.cpp,
//   GrEagerVertexAllocator.cpp, GrGpu.cpp, GrGpuBuffer.cpp, GrGpuResource.cpp,
//   GrManagedResource.cpp, GrMeshBuffers.cpp, GrRenderTarget.cpp,
//   GrResourceProvider.cpp, GrRingBuffer.cpp, GrStagingBufferManager.cpp,
//   GrSurface.cpp, GrTexture.cpp, GrVertexChunkArray.cpp

#include "include/core/SkAlphaType.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkMesh.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkSurface.h"
#include "include/core/SkTextureCompressionType.h"
#include "include/core/SkTraceMemoryDump.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/ganesh/GrBackendSemaphore.h"
#include "include/gpu/ganesh/GrBackendSurface.h"
#include "include/gpu/ganesh/GrContextOptions.h"
#include "include/gpu/ganesh/GrDirectContext.h"
#include "include/gpu/ganesh/GrTypes.h"
#include "include/gpu/ganesh/SkMeshGanesh.h"
#include "include/private/SingleOwner.h"
#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/gpu/ganesh/GrTypesPriv.h"
#include "src/core/SkCompressedDataUtils.h"
#include "src/core/SkMathPriv.h"
#include "src/core/SkMeshPriv.h"
#include "src/core/SkMessageBus.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkSafeMath.h"
#include "src/core/SkTraceEvent.h"
#include "src/gpu/BufferWriter.h"
#include "src/gpu/DataUtils.h"
#include "src/gpu/GlobalResourceStats.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/ResourceKey.h"
#include "src/gpu/SkBackingFit.h"
#include "src/gpu/ganesh/GrAttachment.h"
#include "src/gpu/ganesh/GrBackendUtils.h"
#include "src/gpu/ganesh/GrBuffer.h"
#include "src/gpu/ganesh/GrBufferAllocPool.h"
#include "src/gpu/ganesh/GrCaps.h"
#include "src/gpu/ganesh/GrClientMappedBufferManager.h"
#include "src/gpu/ganesh/GrCpuBuffer.h"
#include "src/gpu/ganesh/GrDataUtils.h"
#include "src/gpu/ganesh/GrDirectContextPriv.h"
#include "src/gpu/ganesh/GrDrawingManager.h"
#include "src/gpu/ganesh/GrEagerVertexAllocator.h"
#include "src/gpu/ganesh/GrGpu.h"
#include "src/gpu/ganesh/GrGpuBuffer.h"
#include "src/gpu/ganesh/GrGpuResource.h"
#include "src/gpu/ganesh/GrGpuResourcePriv.h"
#include "src/gpu/ganesh/GrImageInfo.h"
#include "src/gpu/ganesh/GrManagedResource.h"
#include "src/gpu/ganesh/GrMeshBuffers.h"
#include "src/gpu/ganesh/GrMeshDrawTarget.h"
#include "src/gpu/ganesh/GrPixmap.h"
#include "src/gpu/ganesh/GrRenderTarget.h"
#include "src/gpu/ganesh/GrResourceCache.h"
#include "src/gpu/ganesh/GrResourceProvider.h"
#include "src/gpu/ganesh/GrRingBuffer.h"
#include "src/gpu/ganesh/GrSemaphore.h"
#include "src/gpu/ganesh/GrStagingBufferManager.h"
#include "src/gpu/ganesh/GrSurface.h"
#include "src/gpu/ganesh/GrTexture.h"
#include "src/gpu/ganesh/GrVertexChunkArray.h"

#ifdef SK_ENABLE_DUMP_GPU
#include "src/utils/SkJSONWriter.h"
#endif

#include <algorithm>
#include <atomic>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <string>
#include <utility>
#include <vector>

using namespace skia_private;

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint8_t>(GrAttachment::UsageFlags::kStencilAttachment) == 0x1);
static_assert(static_cast<uint8_t>(GrAttachment::UsageFlags::kColorAttachment) == 0x2);
static_assert(static_cast<uint8_t>(GrAttachment::UsageFlags::kTexture) == 0x4);
static_assert(static_cast<uint8_t>(GrMipmapStatus::kNotAllocated) == 0);
static_assert(static_cast<uint8_t>(GrMipmapStatus::kDirty) == 1);
static_assert(static_cast<uint8_t>(GrMipmapStatus::kValid) == 2);
static_assert(static_cast<int>(SkTextureCompressionType::kNone) == 0);
static_assert(static_cast<int>(SkTextureCompressionType::kETC2_RGB8_UNORM) == 1);
static_assert(static_cast<int>(SkTextureCompressionType::kBC1_RGB8_UNORM) == 2);
static_assert(static_cast<int>(SkTextureCompressionType::kBC1_RGBA8_UNORM) == 3);

namespace {

struct RsMakeSpacePlan {
    uint8_t kind;
    size_t used_bytes;
    size_t pad;
    size_t offset;
    size_t aligned_size;
};

struct RsMakeSpaceAtLeastPlan {
    uint8_t kind;
    size_t used_bytes;
    size_t pad;
    size_t request_size;
};

struct RsGpuStats {
    int32_t texture_creates;
    int32_t texture_uploads;
    int32_t transfers_to_texture;
    int32_t transfers_from_surface;
    int32_t stencil_attachment_creates;
    int32_t msaa_attachment_creates;
    int32_t num_draws;
    int32_t num_scratch_textures_reused;
    int32_t num_scratch_msaa_attachments_reused;
    int32_t render_passes;
    int32_t num_reordered_dags_over_budget;
};

extern "C" {

// Buffer pools
void skia_rs_ganesh_pool_plan_make_space(size_t size,
                                         size_t alignment,
                                         bool has_active_ptr,
                                         size_t block_size,
                                         size_t block_bytes_free,
                                         RsMakeSpacePlan* out);
void skia_rs_ganesh_pool_plan_make_space_at_least(size_t min_size,
                                                  size_t fallback_size,
                                                  size_t alignment,
                                                  bool has_active_block,
                                                  size_t block_size,
                                                  size_t block_bytes_free,
                                                  RsMakeSpaceAtLeastPlan* out);
size_t skia_rs_ganesh_pool_align_down(size_t x, size_t alignment);
bool skia_rs_ganesh_pool_create_block_size(size_t request_size, size_t* out_size);
bool skia_rs_ganesh_pool_valid_block_size(size_t actual_size, size_t requested_size);
bool skia_rs_ganesh_pool_put_back(size_t bytes,
                                  size_t block_size,
                                  size_t block_bytes_free,
                                  size_t bytes_in_use,
                                  size_t* out_new_free,
                                  size_t* out_new_in_use);
bool skia_rs_ganesh_pool_should_map(uint32_t map_flags, size_t size, size_t map_threshold);
bool skia_rs_ganesh_pool_should_use_cpu(bool prefer_client_side_dynamic,
                                        bool is_draw_indirect,
                                        bool use_client_side_indirect);
bool skia_rs_ganesh_pool_vertex_bytes(size_t vertex_size, int32_t vertex_count, size_t* out_bytes);
bool skia_rs_ganesh_pool_vertex_at_least_bytes(size_t vertex_size,
                                               int32_t min_count,
                                               int32_t fallback_count,
                                               size_t* out_min,
                                               size_t* out_fallback);
bool skia_rs_ganesh_pool_index_bytes(int32_t index_count, size_t* out_bytes);
bool skia_rs_ganesh_pool_index_at_least_bytes(int32_t min_count,
                                              int32_t fallback_count,
                                              size_t* out_min,
                                              size_t* out_fallback);
bool skia_rs_ganesh_pool_draw_indirect_bytes(int32_t draw_count, bool indexed, size_t* out_bytes);
uint8_t skia_rs_ganesh_cpu_cache_select_slot(size_t size,
                                             const bool* has_buffer,
                                             const bool* is_unique,
                                             size_t max_slots,
                                             size_t* out_slot);

// Ring buffer / Staging / VertexChunk / Eager / Mesh / ClientMapped
size_t skia_rs_ganesh_ring_get_offset(
        size_t total_size, size_t alignment, size_t* head, size_t tail, size_t size);
bool skia_rs_ganesh_ring_suballocate(size_t* total_size,
                                     size_t alignment,
                                     size_t* head,
                                     size_t* tail,
                                     uint64_t* gen_id,
                                     bool has_current_buffer,
                                     size_t size,
                                     size_t* out_offset);
bool skia_rs_ganesh_staging_plan_slice(const size_t* total_sizes,
                                       const size_t* current_offsets,
                                       size_t num_buffers,
                                       size_t size,
                                       size_t required_alignment,
                                       size_t min_staging_buffer_size,
                                       size_t* out_buffer_index,
                                       size_t* out_offset,
                                       size_t* out_next_offset,
                                       size_t* out_new_buffer_size);
void skia_rs_ganesh_vertex_chunk_prepare(bool is_first_chunk,
                                         size_t stride,
                                         int32_t min_count,
                                         int32_t current_min_per_chunk,
                                         int32_t* out_clamped_min,
                                         int32_t* out_min_alloc);
int32_t skia_rs_ganesh_vertex_chunk_fallback(size_t stride, int32_t min_count);
int32_t skia_rs_ganesh_vertex_chunk_grow(size_t stride, int32_t current_min_per_chunk);
int32_t skia_rs_ganesh_eager_put_back_count(int32_t lock_count, int32_t actual_count);
size_t skia_rs_ganesh_eager_cpu_realloc_bytes(int32_t actual_count, size_t stride);
uint8_t skia_rs_ganesh_mesh_buffer_update_path(bool context_valid_and_matches,
                                               bool transfer_b2b_supported);
bool skia_rs_ganesh_should_post_buffer_finished(uint32_t intended_recipient,
                                                uint32_t potential_recipient);

// Resources, Attachment, Surface, Texture, GpuBuffer, RenderTarget, Gpu, ResourceProvider
uint32_t skia_rs_ganesh_create_resource_unique_id();
bool skia_rs_ganesh_resource_is_purgeable(bool has_ref,
                                          bool has_no_cmd_buf_usages,
                                          uint8_t budgeted_type,
                                          bool has_unique_key);
bool skia_rs_ganesh_resource_can_set_unique_key(uint8_t budgeted_type,
                                                bool refs_wrapped,
                                                bool was_destroyed);
bool skia_rs_ganesh_resource_can_make_budgeted(bool was_destroyed, uint8_t budgeted_type);
bool skia_rs_ganesh_resource_can_make_unbudgeted(bool was_destroyed,
                                                 uint8_t budgeted_type,
                                                 bool has_unique_key);
size_t skia_rs_ganesh_resource_name(uint32_t unique_id, uint8_t* out_buf, size_t out_cap);
const char* skia_rs_ganesh_resource_memory_dump_category(bool has_unique_key,
                                                         const char* unique_key_tag);

size_t skia_rs_ganesh_attachment_gpu_memory_size(uint8_t supported_usages,
                                                 bool is_memoryless,
                                                 int32_t compression_type,
                                                 int32_t width,
                                                 int32_t height,
                                                 size_t bytes_per_block,
                                                 int32_t sample_cnt);
void skia_rs_ganesh_attachment_build_key_words(int32_t width,
                                               int32_t height,
                                               uint64_t format_key,
                                               uint8_t required_usage,
                                               int32_t sample_cnt,
                                               bool is_protected,
                                               bool is_memoryless,
                                               uint32_t* out_words);
bool skia_rs_ganesh_attachment_should_compute_scratch_key(uint8_t supported_usages);

size_t skia_rs_ganesh_surface_compute_size(bool is_external,
                                           int32_t compression_type,
                                           size_t bytes_per_pixel,
                                           int32_t width,
                                           int32_t height,
                                           int32_t color_samples_per_pixel,
                                           bool mipmapped,
                                           bool bin_size);

int32_t skia_rs_ganesh_texture_max_mipmap_level(uint8_t mipmap_status,
                                                int32_t width,
                                                int32_t height);
uint8_t skia_rs_ganesh_texture_mark_mipmaps_dirty(uint8_t status);
void skia_rs_ganesh_texture_build_scratch_key_words(int32_t width,
                                                    int32_t height,
                                                    uint64_t format_key,
                                                    bool renderable,
                                                    int32_t sample_cnt,
                                                    bool mipmapped,
                                                    bool is_protected,
                                                    uint32_t* out_words);

size_t skia_rs_ganesh_gpu_buffer_scratch_key_words(size_t size,
                                                   uint32_t intended_type,
                                                   uint32_t* out_words);
bool skia_rs_ganesh_gpu_buffer_can_clear_to_zero(bool was_destroyed, bool is_xfer_gpu_to_cpu);
bool skia_rs_ganesh_gpu_buffer_can_update_data(bool was_destroyed,
                                               bool is_xfer_gpu_to_cpu,
                                               bool preserve,
                                               size_t offset,
                                               size_t size,
                                               size_t preserve_alignment);

bool skia_rs_ganesh_rt_should_attach_stencil(bool has_new, bool has_existing);

bool skia_rs_ganesh_gpu_validate_texel_levels(int32_t width,
                                              int32_t height,
                                              size_t bpp,
                                              const bool* has_pixels,
                                              const size_t* row_bytes,
                                              size_t level_count,
                                              bool write_pixels_row_bytes_support);
int32_t skia_rs_ganesh_gpu_mip_level_count(int32_t width, int32_t height, bool mipmapped);
uint32_t skia_rs_ganesh_gpu_level_clear_mask(bool should_init,
                                             int32_t texel_level_count,
                                             bool base_has_pixels);
bool skia_rs_ganesh_gpu_can_create_buffer(bool is_xfer_buffer, bool is_static);
bool skia_rs_ganesh_gpu_validate_read_pixels(int32_t surf_w,
                                             int32_t surf_h,
                                             int32_t rect_l,
                                             int32_t rect_t,
                                             int32_t rect_r,
                                             int32_t rect_b,
                                             size_t dst_bpp,
                                             size_t row_bytes,
                                             bool read_pixels_row_bytes_support);
bool skia_rs_ganesh_gpu_validate_write_pixels_rect(bool read_only,
                                                   int32_t surf_w,
                                                   int32_t surf_h,
                                                   int32_t rect_l,
                                                   int32_t rect_t,
                                                   int32_t rect_r,
                                                   int32_t rect_b,
                                                   int32_t mip_level_count);
bool skia_rs_ganesh_gpu_validate_transfer_pixels_to(bool read_only,
                                                    int32_t tex_w,
                                                    int32_t tex_h,
                                                    int32_t rect_l,
                                                    int32_t rect_t,
                                                    int32_t rect_r,
                                                    int32_t rect_b,
                                                    size_t buffer_bpp,
                                                    size_t row_bytes,
                                                    bool write_pixels_row_bytes_support);
bool skia_rs_ganesh_gpu_validate_transfer_pixels_from(int32_t surf_w,
                                                      int32_t surf_h,
                                                      int32_t rect_l,
                                                      int32_t rect_t,
                                                      int32_t rect_r,
                                                      int32_t rect_b);
bool skia_rs_ganesh_gpu_compressed_data_is_correct(int32_t width,
                                                   int32_t height,
                                                   int32_t compression_type,
                                                   bool mipmapped,
                                                   size_t length);
bool skia_rs_ganesh_gpu_validate_create_compressed_texture(int32_t width,
                                                           int32_t height,
                                                           int32_t max_texture_size,
                                                           bool has_data,
                                                           int32_t compression_type,
                                                           bool is_texturable_2d,
                                                           bool mipmapped,
                                                           size_t data_size);
bool skia_rs_ganesh_gpu_validate_create_backend_texture(bool format_valid,
                                                        bool is_compressed,
                                                        int32_t width,
                                                        int32_t height,
                                                        int32_t max_texture_size,
                                                        bool mipmapped,
                                                        bool mipmap_support);
bool skia_rs_ganesh_gpu_validate_create_compressed_backend_texture(bool format_valid,
                                                                   int32_t compression_type,
                                                                   int32_t width,
                                                                   int32_t height,
                                                                   int32_t max_texture_size,
                                                                   bool mipmapped,
                                                                   bool mipmap_support);
size_t skia_rs_ganesh_gpu_stats_dump(const RsGpuStats* stats, uint8_t* out_buf, size_t out_cap);

size_t skia_rs_ganesh_rp_dynamic_buffer_size(size_t size, bool is_uniform);
void skia_rs_ganesh_rp_fill_patterned_indices(const uint16_t* pattern,
                                              size_t pattern_size,
                                              size_t reps,
                                              size_t vert_count,
                                              uint16_t* out_indices);
const uint16_t* skia_rs_ganesh_rp_quad_constants(bool aa,
                                                 int32_t* out_max_quads,
                                                 int32_t* out_verts_per_quad,
                                                 int32_t* out_indices_per_quad);
uint8_t skia_rs_ganesh_rp_plan_prepare_level(bool has_pixels,
                                             int32_t width,
                                             int32_t height,
                                             bool row_bytes_support,
                                             int32_t orig_ct,
                                             size_t orig_bpp,
                                             int32_t allowed_ct,
                                             size_t allowed_bpp,
                                             size_t in_row_bytes,
                                             size_t* out_actual_rb,
                                             size_t* out_temp_rb,
                                             size_t* out_temp_bytes);
int32_t skia_rs_ganesh_rp_num_stencil_samples(int32_t rt_samples,
                                              bool use_msaa_surface,
                                              int32_t internal_msaa_count);

}  // extern "C"

}  // namespace

// ============================================================================
// 1. GrAttachment (`src/gpu/ganesh/GrAttachment.cpp`)
// ============================================================================

size_t GrAttachment::onGpuMemorySize() const {
    GrBackendFormat format = this->backendFormat();
    SkTextureCompressionType compression = GrBackendFormatToCompressionType(format);
    return skia_rs_ganesh_attachment_gpu_memory_size(
            static_cast<uint8_t>(fSupportedUsages),
            fMemoryless == GrMemoryless::kYes,
            static_cast<int32_t>(compression),
            this->dimensions().width(),
            this->dimensions().height(),
            GrBackendFormatBytesPerBlock(format),
            this->numSamples());
}

static void build_attachment_key(skgpu::ResourceKey::Builder* builder,
                                 const GrCaps& caps,
                                 const GrBackendFormat& format,
                                 SkISize dimensions,
                                 GrAttachment::UsageFlags requiredUsage,
                                 int sampleCnt,
                                 GrProtected isProtected,
                                 GrMemoryless memoryless) {
    SkASSERT(!dimensions.isEmpty());
    uint64_t formatKey = caps.computeFormatKey(format);
    uint32_t words[5];
    skia_rs_ganesh_attachment_build_key_words(dimensions.width(),
                                              dimensions.height(),
                                              formatKey,
                                              static_cast<uint8_t>(requiredUsage),
                                              sampleCnt,
                                              isProtected == GrProtected::kYes,
                                              memoryless == GrMemoryless::kYes,
                                              words);
    for (int i = 0; i < 5; ++i) {
        (*builder)[i] = words[i];
    }
}

void GrAttachment::ComputeSharedAttachmentUniqueKey(const GrCaps& caps,
                                                    const GrBackendFormat& format,
                                                    SkISize dimensions,
                                                    UsageFlags requiredUsage,
                                                    int sampleCnt,
                                                    skgpu::Mipmapped mipmapped,
                                                    GrProtected isProtected,
                                                    GrMemoryless memoryless,
                                                    skgpu::UniqueKey* key) {
    static const skgpu::UniqueKey::Domain kDomain = skgpu::UniqueKey::GenerateDomain();
    skgpu::UniqueKey::Builder builder(key, kDomain, 5);
    build_attachment_key(
            &builder, caps, format, dimensions, requiredUsage, sampleCnt, isProtected, memoryless);
}

void GrAttachment::ComputeScratchKey(const GrCaps& caps,
                                     const GrBackendFormat& format,
                                     SkISize dimensions,
                                     UsageFlags requiredUsage,
                                     int sampleCnt,
                                     skgpu::Mipmapped mipmapped,
                                     GrProtected isProtected,
                                     GrMemoryless memoryless,
                                     skgpu::ScratchKey* key) {
    static const skgpu::ScratchKey::ResourceType kType = skgpu::ScratchKey::GenerateResourceType();
    skgpu::ScratchKey::Builder builder(key, kType, 5);
    build_attachment_key(
            &builder, caps, format, dimensions, requiredUsage, sampleCnt, isProtected, memoryless);
}

void GrAttachment::computeScratchKey(skgpu::ScratchKey* key) const {
    if (skia_rs_ganesh_attachment_should_compute_scratch_key(
                static_cast<uint8_t>(fSupportedUsages))) {
        auto isProtected = this->isProtected() ? GrProtected::kYes : GrProtected::kNo;
        ComputeScratchKey(*this->getGpu()->caps(),
                          this->backendFormat(),
                          this->dimensions(),
                          fSupportedUsages,
                          this->numSamples(),
                          this->mipmapped(),
                          isProtected,
                          fMemoryless,
                          key);
    }
}

// ============================================================================
// 2. GrBufferAllocPool (`src/gpu/ganesh/GrBufferAllocPool.cpp`)
// ============================================================================

sk_sp<GrBufferAllocPool::CpuBufferCache> GrBufferAllocPool::CpuBufferCache::Make(
        int maxBuffersToCache) {
    return sk_sp<CpuBufferCache>(new CpuBufferCache(maxBuffersToCache));
}

GrBufferAllocPool::CpuBufferCache::CpuBufferCache(int maxBuffersToCache)
        : fMaxBuffersToCache(maxBuffersToCache) {
    if (fMaxBuffersToCache) {
        fBuffers = std::make_unique<Buffer[]>(fMaxBuffersToCache);
    }
}

sk_sp<GrCpuBuffer> GrBufferAllocPool::CpuBufferCache::makeBuffer(size_t size,
                                                                 bool mustBeInitialized) {
    auto hasBuf = std::make_unique<bool[]>(fMaxBuffersToCache);
    auto isUnique = std::make_unique<bool[]>(fMaxBuffersToCache);
    for (int i = 0; i < fMaxBuffersToCache; ++i) {
        hasBuf[i] = (fBuffers[i].fBuffer != nullptr);
        isUnique[i] = hasBuf[i] && fBuffers[i].fBuffer->unique();
    }
    size_t slot = 0;
    uint8_t action = skia_rs_ganesh_cpu_cache_select_slot(
            size,
            fMaxBuffersToCache > 0 ? hasBuf.get() : nullptr,
            fMaxBuffersToCache > 0 ? isUnique.get() : nullptr,
            static_cast<size_t>(fMaxBuffersToCache),
            &slot);
    if (action == 0) {
        return nullptr;
    }
    Buffer tempResult;
    Buffer* result = nullptr;
    if (action == 1) {
        result = &fBuffers[slot];
    } else if (action == 2) {
        fBuffers[slot].fBuffer = GrCpuBuffer::Make(size);
        if (!fBuffers[slot].fBuffer) {
            return nullptr;
        }
        result = &fBuffers[slot];
    } else {
        tempResult.fBuffer = GrCpuBuffer::Make(size);
        if (!tempResult.fBuffer) {
            return nullptr;
        }
        result = &tempResult;
    }
    if (mustBeInitialized && !result->fCleared) {
        result->fCleared = true;
        memset(result->fBuffer->data(), 0, result->fBuffer->size());
    }
    return result->fBuffer;
}

void GrBufferAllocPool::CpuBufferCache::releaseAll() {
    for (int i = 0; i < fMaxBuffersToCache && fBuffers[i].fBuffer; ++i) {
        fBuffers[i].fBuffer.reset();
        fBuffers[i].fCleared = false;
    }
}

#ifdef SK_DEBUG
#define POOL_VALIDATE validate
#else
static void POOL_VALIDATE(bool = false) {}
#endif

#define POOL_UNMAP_BUFFER(block)                                                     \
    do {                                                                             \
        TRACE_EVENT_INSTANT1("skia.gpu", "GrBufferAllocPool Unmapping Buffer",       \
                             TRACE_EVENT_SCOPE_THREAD, "percent_unwritten",          \
                             (float)((block).fBytesFree) / (block).fBuffer->size()); \
        SkASSERT(!block.fBuffer->isCpuBuffer());                                     \
        static_cast<GrGpuBuffer*>(block.fBuffer.get())->unmap();                     \
    } while (false)

GrBufferAllocPool::GrBufferAllocPool(GrGpu* gpu,
                                     GrGpuBufferType bufferType,
                                     sk_sp<CpuBufferCache> cpuBufferCache)
        : fBlocks(8)
        , fCpuBufferCache(std::move(cpuBufferCache))
        , fGpu(gpu)
        , fBufferType(bufferType) {}

void GrBufferAllocPool::deleteBlocks() {
    if (!fBlocks.empty()) {
        GrBuffer* buffer = fBlocks.back().fBuffer.get();
        if (!buffer->isCpuBuffer() && static_cast<GrGpuBuffer*>(buffer)->isMapped()) {
            POOL_UNMAP_BUFFER(fBlocks.back());
        }
    }
    while (!fBlocks.empty()) {
        this->destroyBlock();
    }
    SkASSERT(!fBufferPtr);
}

GrBufferAllocPool::~GrBufferAllocPool() {
    POOL_VALIDATE();
    this->deleteBlocks();
}

void GrBufferAllocPool::reset() {
    POOL_VALIDATE();
    fBytesInUse = 0;
    this->deleteBlocks();
    (void)this->resetCpuData(0);
    POOL_VALIDATE();
}

bool GrBufferAllocPool::unmap() {
    POOL_VALIDATE();
    bool success = true;
    if (fBufferPtr) {
        BufferBlock& block = fBlocks.back();
        GrBuffer* buffer = block.fBuffer.get();
        if (!buffer->isCpuBuffer()) {
            if (static_cast<GrGpuBuffer*>(buffer)->isMapped()) {
                POOL_UNMAP_BUFFER(block);
            } else {
                size_t flushSize = block.fBuffer->size() - block.fBytesFree;
                success = this->flushCpuData(fBlocks.back(), flushSize);
            }
        }
        fBufferPtr = nullptr;
    }
    POOL_VALIDATE();
    return success;
}

#ifdef SK_DEBUG
void GrBufferAllocPool::validate(bool unusedBlockAllowed) const {
    bool wasDestroyed = false;
    if (fBufferPtr) {
        SkASSERT(!fBlocks.empty());
        const GrBuffer* buffer = fBlocks.back().fBuffer.get();
        if (!buffer->isCpuBuffer() && !static_cast<const GrGpuBuffer*>(buffer)->isMapped()) {
            SkASSERT(fCpuStagingBuffer && fCpuStagingBuffer->data() == fBufferPtr);
        }
    } else if (!fBlocks.empty()) {
        const GrBuffer* buffer = fBlocks.back().fBuffer.get();
        SkASSERT(buffer->isCpuBuffer() || !static_cast<const GrGpuBuffer*>(buffer)->isMapped());
    }
    size_t bytesInUse = 0;
    for (int i = 0; i < fBlocks.size() - 1; ++i) {
        const GrBuffer* buffer = fBlocks[i].fBuffer.get();
        SkASSERT(buffer->isCpuBuffer() || !static_cast<const GrGpuBuffer*>(buffer)->isMapped());
    }
    for (int i = 0; !wasDestroyed && i < fBlocks.size(); ++i) {
        GrBuffer* buffer = fBlocks[i].fBuffer.get();
        if (!buffer->isCpuBuffer() && static_cast<GrGpuBuffer*>(buffer)->wasDestroyed()) {
            wasDestroyed = true;
        } else {
            size_t bytes = fBlocks[i].fBuffer->size() - fBlocks[i].fBytesFree;
            bytesInUse += bytes;
            SkASSERT(bytes || unusedBlockAllowed);
        }
    }
    if (!wasDestroyed) {
        SkASSERT(bytesInUse == fBytesInUse);
        if (unusedBlockAllowed) {
            SkASSERT((fBytesInUse && !fBlocks.empty()) || (!fBytesInUse && (fBlocks.size() < 2)));
        } else {
            SkASSERT((0 == fBytesInUse) == fBlocks.empty());
        }
    }
}
#endif

void* GrBufferAllocPool::makeSpace(size_t size,
                                   size_t alignment,
                                   sk_sp<const GrBuffer>* buffer,
                                   size_t* offset) {
    POOL_VALIDATE();
    SkASSERT(buffer);
    SkASSERT(offset);

    buffer->reset();
    *offset = 0;

    RsMakeSpacePlan plan{};
    skia_rs_ganesh_pool_plan_make_space(size,
                                        alignment,
                                        fBufferPtr != nullptr,
                                        fBlocks.empty() ? 0 : fBlocks.back().fBuffer->size(),
                                        fBlocks.empty() ? 0 : fBlocks.back().fBytesFree,
                                        &plan);
    if (plan.kind == 0) {
        return nullptr;
    }
    if (plan.kind == 1) {
        BufferBlock& back = fBlocks.back();
        memset(static_cast<char*>(fBufferPtr) + plan.used_bytes, 0, plan.pad);
        *offset = plan.offset;
        *buffer = back.fBuffer;
        back.fBytesFree -= plan.aligned_size;
        fBytesInUse += plan.aligned_size;
        POOL_VALIDATE();
        return static_cast<char*>(fBufferPtr) + plan.offset;
    }

    if (!this->createBlock(size)) {
        return nullptr;
    }
    SkASSERT(fBufferPtr);

    *offset = 0;
    BufferBlock& back = fBlocks.back();
    *buffer = back.fBuffer;
    back.fBytesFree -= size;
    fBytesInUse += size;
    POOL_VALIDATE();
    return fBufferPtr;
}

void* GrBufferAllocPool::makeSpaceAtLeast(size_t minSize,
                                          size_t fallbackSize,
                                          size_t alignment,
                                          sk_sp<const GrBuffer>* buffer,
                                          size_t* offset,
                                          size_t* actualSize) {
    POOL_VALIDATE();
    SkASSERT(buffer);
    SkASSERT(offset);
    SkASSERT(actualSize);

    buffer->reset();
    *offset = 0;
    *actualSize = 0;

    RsMakeSpaceAtLeastPlan plan{};
    skia_rs_ganesh_pool_plan_make_space_at_least(
            minSize,
            fallbackSize,
            alignment,
            fBufferPtr != nullptr && !fBlocks.empty(),
            fBlocks.empty() ? 0 : fBlocks.back().fBuffer->size(),
            fBlocks.empty() ? 0 : fBlocks.back().fBytesFree,
            &plan);
    if (plan.kind == 0) {
        return nullptr;
    }
    size_t usedBytes = plan.used_bytes;
    size_t pad = plan.pad;
    if (plan.kind == 2) {
        if (!this->createBlock(plan.request_size)) {
            return nullptr;
        }
        usedBytes = 0;
        pad = 0;
    }
    SkASSERT(fBufferPtr);

    memset(static_cast<char*>(fBufferPtr) + usedBytes, 0, pad);
    usedBytes += pad;
    fBlocks.back().fBytesFree -= pad;
    fBytesInUse += pad;

    size_t size = skia_rs_ganesh_pool_align_down(fBlocks.back().fBytesFree, alignment);
    *offset = usedBytes;
    *buffer = fBlocks.back().fBuffer;
    *actualSize = size;
    fBlocks.back().fBytesFree -= size;
    fBytesInUse += size;
    POOL_VALIDATE();
    return static_cast<char*>(fBufferPtr) + usedBytes;
}

void GrBufferAllocPool::putBack(size_t bytes) {
    POOL_VALIDATE();
    if (!bytes) {
        return;
    }
    SkASSERT(!fBlocks.empty());
    BufferBlock& block = fBlocks.back();
    SkASSERT(bytes <= (block.fBuffer->size() - block.fBytesFree));
    size_t newFree = 0;
    size_t newInUse = 0;
    bool destroy = skia_rs_ganesh_pool_put_back(
            bytes, block.fBuffer->size(), block.fBytesFree, fBytesInUse, &newFree, &newInUse);
    block.fBytesFree = newFree;
    fBytesInUse = newInUse;

    if (destroy) {
        GrBuffer* buffer = block.fBuffer.get();
        if (!buffer->isCpuBuffer() && static_cast<GrGpuBuffer*>(buffer)->isMapped()) {
            POOL_UNMAP_BUFFER(block);
        }
        this->destroyBlock();
    }
    POOL_VALIDATE();
}

bool GrBufferAllocPool::createBlock(size_t requestSize) {
    size_t size = 0;
    if (!skia_rs_ganesh_pool_create_block_size(requestSize, &size)) {
        return false;
    }

    POOL_VALIDATE();
    BufferBlock& block = fBlocks.push_back();
    block.fBuffer = this->getBuffer(size);
    if (!block.fBuffer ||
        !skia_rs_ganesh_pool_valid_block_size(block.fBuffer->size(), size)) {
        fBlocks.pop_back();
        return false;
    }

    block.fBytesFree = block.fBuffer->size();
    if (fBufferPtr) {
        SkASSERT(fBlocks.size() > 1);
        BufferBlock& prev = fBlocks.fromBack(1);
        GrBuffer* buffer = prev.fBuffer.get();
        if (!buffer->isCpuBuffer()) {
            if (static_cast<GrGpuBuffer*>(buffer)->isMapped()) {
                POOL_UNMAP_BUFFER(prev);
            } else {
                if (!this->flushCpuData(prev, prev.fBuffer->size() - prev.fBytesFree)) {
                    fBufferPtr = nullptr;
                    this->destroyBlock();
                    return false;
                }
            }
        }
        fBufferPtr = nullptr;
    }

    SkASSERT(!fBufferPtr);
    if (block.fBuffer->isCpuBuffer()) {
        fBufferPtr = static_cast<GrCpuBuffer*>(block.fBuffer.get())->data();
        SkASSERT(fBufferPtr);
    } else if (skia_rs_ganesh_pool_should_map(
                       static_cast<uint32_t>(fGpu->caps()->mapBufferFlags()),
                       size,
                       fGpu->caps()->bufferMapThreshold())) {
        fBufferPtr = static_cast<GrGpuBuffer*>(block.fBuffer.get())->map();
    }
    if (!fBufferPtr) {
        if (!this->resetCpuData(block.fBytesFree)) {
            this->destroyBlock();
            return false;
        }
        fBufferPtr = fCpuStagingBuffer->data();
    }

    POOL_VALIDATE(true);
    return true;
}

void GrBufferAllocPool::destroyBlock() {
    SkASSERT(!fBlocks.empty());
    SkASSERT(fBlocks.back().fBuffer->isCpuBuffer() ||
             !static_cast<GrGpuBuffer*>(fBlocks.back().fBuffer.get())->isMapped());
    fBlocks.pop_back();
    fBufferPtr = nullptr;
}

bool GrBufferAllocPool::resetCpuData(size_t newSize) {
    SkASSERT(newSize >= kDefaultBufferSize || !newSize);
    if (!newSize) {
        fCpuStagingBuffer.reset();
        return true;
    }
    if (fCpuStagingBuffer && newSize <= fCpuStagingBuffer->size()) {
        return true;
    }
    bool mustInitialize = fGpu->caps()->mustClearUploadedBufferData();
    sk_sp<GrCpuBuffer> buffer = fCpuBufferCache
                                        ? fCpuBufferCache->makeBuffer(newSize, mustInitialize)
                                        : GrCpuBuffer::Make(newSize);
    if (!buffer) {
        return false;
    }
    fCpuStagingBuffer = std::move(buffer);
    return true;
}

bool GrBufferAllocPool::flushCpuData(const BufferBlock& block, size_t flushSize) {
    SkASSERT(block.fBuffer.get());
    SkASSERT(!block.fBuffer.get()->isCpuBuffer());
    GrGpuBuffer* buffer = static_cast<GrGpuBuffer*>(block.fBuffer.get());
    SkASSERT(!buffer->isMapped());
    SkASSERT(fCpuStagingBuffer && fCpuStagingBuffer->data() == fBufferPtr);
    SkASSERT(flushSize <= buffer->size());
    POOL_VALIDATE(true);

    if (skia_rs_ganesh_pool_should_map(static_cast<uint32_t>(fGpu->caps()->mapBufferFlags()),
                                       flushSize,
                                       fGpu->caps()->bufferMapThreshold())) {
        void* data = buffer->map();
        if (data) {
            memcpy(data, fBufferPtr, flushSize);
            POOL_UNMAP_BUFFER(block);
            return true;
        }
    }
    bool result = buffer->updateData(fBufferPtr, /*offset=*/0, flushSize, /*preserve=*/false);
    POOL_VALIDATE(true);
    return result;
}

sk_sp<GrBuffer> GrBufferAllocPool::getBuffer(size_t size) {
    const GrCaps& caps = *fGpu->caps();
    auto resourceProvider = fGpu->getContext()->priv().resourceProvider();
    if (skia_rs_ganesh_pool_should_use_cpu(caps.preferClientSideDynamicBuffers(),
                                           fBufferType == GrGpuBufferType::kDrawIndirect,
                                           caps.useClientSideIndirectBuffers())) {
        bool mustInitialize = caps.mustClearUploadedBufferData();
        return fCpuBufferCache ? fCpuBufferCache->makeBuffer(size, mustInitialize)
                               : GrCpuBuffer::Make(size);
    }
    return resourceProvider->createBuffer(size,
                                          fBufferType,
                                          kDynamic_GrAccessPattern,
                                          GrResourceProvider::ZeroInit::kNo);
}

GrVertexBufferAllocPool::GrVertexBufferAllocPool(GrGpu* gpu, sk_sp<CpuBufferCache> cpuBufferCache)
        : GrBufferAllocPool(gpu, GrGpuBufferType::kVertex, std::move(cpuBufferCache)) {}

void* GrVertexBufferAllocPool::makeSpace(size_t vertexSize,
                                         int vertexCount,
                                         sk_sp<const GrBuffer>* buffer,
                                         int* startVertex) {
    SkASSERT(vertexCount > 0);
    SkASSERT(buffer);
    SkASSERT(startVertex);

    buffer->reset();
    *startVertex = 0;

    size_t size = 0;
    if (!skia_rs_ganesh_pool_vertex_bytes(vertexSize, vertexCount, &size)) {
        return nullptr;
    }
    size_t offset = 0;
    void* ptr = INHERITED::makeSpace(size, vertexSize, buffer, &offset);
    if (!ptr) {
        return nullptr;
    }
    SkASSERT(0 == offset % vertexSize);
    *startVertex = SkToInt(offset / vertexSize);
    return ptr;
}

void* GrVertexBufferAllocPool::makeSpaceAtLeast(size_t vertexSize,
                                                int minVertexCount,
                                                int fallbackVertexCount,
                                                sk_sp<const GrBuffer>* buffer,
                                                int* startVertex,
                                                int* actualVertexCount) {
    SkASSERT(minVertexCount > 0);
    SkASSERT(fallbackVertexCount >= minVertexCount);
    SkASSERT(buffer);
    SkASSERT(startVertex);
    SkASSERT(actualVertexCount);

    buffer->reset();
    *startVertex = 0;
    *actualVertexCount = 0;

    size_t minSize = 0;
    size_t fallbackSize = 0;
    if (!skia_rs_ganesh_pool_vertex_at_least_bytes(
                vertexSize, minVertexCount, fallbackVertexCount, &minSize, &fallbackSize)) {
        return nullptr;
    }
    size_t offset = 0;
    size_t actualSize = 0;
    void* ptr = INHERITED::makeSpaceAtLeast(
            minSize, fallbackSize, vertexSize, buffer, &offset, &actualSize);
    if (!ptr) {
        return nullptr;
    }
    SkASSERT(0 == offset % vertexSize);
    *startVertex = SkToInt(offset / vertexSize);
    SkASSERT(0 == actualSize % vertexSize);
    SkASSERT(actualSize >= minSize);
    *actualVertexCount = SkToInt(actualSize / vertexSize);
    return ptr;
}

GrIndexBufferAllocPool::GrIndexBufferAllocPool(GrGpu* gpu, sk_sp<CpuBufferCache> cpuBufferCache)
        : GrBufferAllocPool(gpu, GrGpuBufferType::kIndex, std::move(cpuBufferCache)) {}

void* GrIndexBufferAllocPool::makeSpace(int indexCount,
                                        sk_sp<const GrBuffer>* buffer,
                                        int* startIndex) {
    SkASSERT(indexCount > 0);
    SkASSERT(buffer);
    SkASSERT(startIndex);

    buffer->reset();
    *startIndex = 0;

    size_t size = 0;
    if (!skia_rs_ganesh_pool_index_bytes(indexCount, &size)) {
        return nullptr;
    }
    size_t offset = 0;
    void* ptr = INHERITED::makeSpace(size, sizeof(uint16_t), buffer, &offset);
    if (!ptr) {
        return nullptr;
    }
    SkASSERT(0 == offset % sizeof(uint16_t));
    *startIndex = SkToInt(offset / sizeof(uint16_t));
    return ptr;
}

void* GrIndexBufferAllocPool::makeSpaceAtLeast(int minIndexCount,
                                               int fallbackIndexCount,
                                               sk_sp<const GrBuffer>* buffer,
                                               int* startIndex,
                                               int* actualIndexCount) {
    SkASSERT(minIndexCount > 0);
    SkASSERT(fallbackIndexCount >= minIndexCount);
    SkASSERT(buffer);
    SkASSERT(startIndex);
    SkASSERT(actualIndexCount);

    buffer->reset();
    *startIndex = 0;
    *actualIndexCount = 0;

    size_t minSize = 0;
    size_t fallbackSize = 0;
    if (!skia_rs_ganesh_pool_index_at_least_bytes(
                minIndexCount, fallbackIndexCount, &minSize, &fallbackSize)) {
        return nullptr;
    }
    size_t offset = 0;
    size_t actualSize = 0;
    void* ptr = INHERITED::makeSpaceAtLeast(
            minSize, fallbackSize, sizeof(uint16_t), buffer, &offset, &actualSize);
    if (!ptr) {
        return nullptr;
    }
    SkASSERT(0 == offset % sizeof(uint16_t));
    *startIndex = SkToInt(offset / sizeof(uint16_t));
    SkASSERT(0 == actualSize % sizeof(uint16_t));
    SkASSERT(actualSize >= minSize);
    *actualIndexCount = SkToInt(actualSize / sizeof(uint16_t));
    return ptr;
}

static constexpr size_t kIndirectCommandAlignment = 4;

GrDrawIndirectWriter GrDrawIndirectBufferAllocPool::makeSpace(int drawCount,
                                                              sk_sp<const GrBuffer>* buffer,
                                                              size_t* offset) {
    SkASSERT(drawCount > 0);
    SkASSERT(buffer);
    SkASSERT(offset);

    size_t size = 0;
    if (!skia_rs_ganesh_pool_draw_indirect_bytes(drawCount, /*indexed=*/false, &size)) {
        buffer->reset();
        *offset = 0;
        return nullptr;
    }
    return this->GrBufferAllocPool::makeSpace(size, kIndirectCommandAlignment, buffer, offset);
}

void GrDrawIndirectBufferAllocPool::putBack(int drawCount) {
    SkASSERT(drawCount >= 0);
    size_t bytes = 0;
    if (skia_rs_ganesh_pool_draw_indirect_bytes(drawCount, /*indexed=*/false, &bytes)) {
        this->GrBufferAllocPool::putBack(bytes);
    }
}

GrDrawIndexedIndirectWriter GrDrawIndirectBufferAllocPool::makeIndexedSpace(
        int drawCount, sk_sp<const GrBuffer>* buffer, size_t* offset) {
    SkASSERT(drawCount > 0);
    SkASSERT(buffer);
    SkASSERT(offset);

    size_t size = 0;
    if (!skia_rs_ganesh_pool_draw_indirect_bytes(drawCount, /*indexed=*/true, &size)) {
        buffer->reset();
        *offset = 0;
        return nullptr;
    }
    return this->GrBufferAllocPool::makeSpace(size, kIndirectCommandAlignment, buffer, offset);
}

void GrDrawIndirectBufferAllocPool::putBackIndexed(int drawCount) {
    SkASSERT(drawCount >= 0);
    size_t bytes = 0;
    if (skia_rs_ganesh_pool_draw_indirect_bytes(drawCount, /*indexed=*/true, &bytes)) {
        this->GrBufferAllocPool::putBack(bytes);
    }
}

// ============================================================================
// 3. GrClientMappedBufferManager (`src/gpu/ganesh/GrClientMappedBufferManager.cpp`)
// ============================================================================

DECLARE_SKMESSAGEBUS_MESSAGE(GrClientMappedBufferManager::BufferFinishedMessage,
                             GrDirectContext::DirectContextID,
                             false)

bool SkShouldPostMessageToBus(const GrClientMappedBufferManager::BufferFinishedMessage& m,
                              GrDirectContext::DirectContextID potentialRecipient) {
    static_assert(sizeof(GrDirectContext::DirectContextID) == sizeof(uint32_t));
    uint32_t intended = 0, potential = 0;
    std::memcpy(&intended, &m.fIntendedRecipient, sizeof(uint32_t));
    std::memcpy(&potential, &potentialRecipient, sizeof(uint32_t));
    return skia_rs_ganesh_should_post_buffer_finished(intended, potential);
}

// ============================================================================
// 4. GrEagerVertexAllocator (`src/gpu/ganesh/GrEagerVertexAllocator.cpp`)
// ============================================================================

void* GrEagerDynamicVertexAllocator::lock(size_t stride, int eagerCount) {
    SkASSERT(!fLockCount);
    SkASSERT(eagerCount);
    if (void* data = fTarget->makeVertexSpace(stride, eagerCount, fVertexBuffer, fBaseVertex)) {
        fLockStride = stride;
        fLockCount = eagerCount;
        return data;
    }
    fVertexBuffer->reset();
    *fBaseVertex = 0;
    return nullptr;
}

void GrEagerDynamicVertexAllocator::unlock(int actualCount) {
    SkASSERT(fLockCount);
    SkASSERT(actualCount <= fLockCount);
    int putBack = skia_rs_ganesh_eager_put_back_count(fLockCount, actualCount);
    fTarget->putBackVertices(putBack, fLockStride);
    if (!actualCount) {
        fVertexBuffer->reset();
        *fBaseVertex = 0;
    }
    fLockCount = 0;
}

void* GrCpuVertexAllocator::lock(size_t stride, int eagerCount) {
    SkASSERT(!fLockStride && !fVertices && !fVertexData);
    SkASSERT(stride && eagerCount);
    fVertices = sk_malloc_throw(stride, eagerCount);
    fLockStride = stride;
    return fVertices;
}

void GrCpuVertexAllocator::unlock(int actualCount) {
    SkASSERT(fLockStride && fVertices && !fVertexData);
    size_t reallocBytes = skia_rs_ganesh_eager_cpu_realloc_bytes(actualCount, fLockStride);
    fVertices = sk_realloc_throw(fVertices, reallocBytes);
    fVertexData = GrThreadSafeCache::MakeVertexData(fVertices, actualCount, fLockStride);
    fVertices = nullptr;
    fLockStride = 0;
}

sk_sp<GrThreadSafeCache::VertexData> GrCpuVertexAllocator::detachVertexData() {
    SkASSERT(!fLockStride && !fVertices && fVertexData);
    return std::move(fVertexData);
}

// ============================================================================
// 5. GrRingBuffer (`src/gpu/ganesh/GrRingBuffer.cpp`)
// ============================================================================

size_t GrRingBuffer::getAllocationOffset(size_t size) {
    size_t head = fHead;
    size_t tail = fTail;
    size_t offset = skia_rs_ganesh_ring_get_offset(fTotalSize, fAlignment, &head, tail, size);
    if (offset < fTotalSize) {
        fHead = head;
    }
    return offset;
}

GrRingBuffer::Slice GrRingBuffer::suballocate(size_t size) {
    fNewAllocation = true;
    size_t offset = 0;
    bool hadCurrent = (fCurrentBuffer != nullptr);
    bool needNewBuffer = skia_rs_ganesh_ring_suballocate(
            &fTotalSize, fAlignment, &fHead, &fTail, &fGenID, hadCurrent, size, &offset);
    if (!needNewBuffer) {
        return {fCurrentBuffer.get(), offset};
    }
    if (hadCurrent) {
        fPreviousBuffers.push_back(std::move(fCurrentBuffer));
    }
    GrResourceProvider* resourceProvider = fGpu->getContext()->priv().resourceProvider();
    fCurrentBuffer = resourceProvider->createBuffer(
            fTotalSize, fType, kDynamic_GrAccessPattern, GrResourceProvider::ZeroInit::kNo);
    SkASSERT(fCurrentBuffer);
    SkASSERT(offset < fTotalSize);
    return {fCurrentBuffer.get(), offset};
}

void GrRingBuffer::startSubmit(GrGpu* gpu) {
    for (unsigned int i = 0; i < fPreviousBuffers.size(); ++i) {
        fPreviousBuffers[i]->unmap();
        gpu->takeOwnershipOfBuffer(std::move(fPreviousBuffers[i]));
    }
    fPreviousBuffers.clear();

    if (fNewAllocation) {
#ifdef SK_BUILD_FOR_MAC
        fCurrentBuffer->unmap();
#endif
        SubmitData* submitData = new SubmitData();
        submitData->fOwner = this;
        submitData->fLastHead = fHead;
        submitData->fGenID = fGenID;
        gpu->addFinishedCallback(skgpu::AutoCallback(FinishSubmit, submitData));
        fNewAllocation = false;
    }
}

void GrRingBuffer::FinishSubmit(void* finishedContext) {
    GrRingBuffer::SubmitData* submitData = (GrRingBuffer::SubmitData*)finishedContext;
    if (submitData && submitData->fOwner && submitData->fGenID == submitData->fOwner->fGenID) {
        submitData->fOwner->fTail = submitData->fLastHead;
        submitData->fOwner = nullptr;
    }
    delete submitData;
}

// ============================================================================
// 6. GrStagingBufferManager (`src/gpu/ganesh/GrStagingBufferManager.cpp`)
// ============================================================================

GrStagingBufferManager::Slice GrStagingBufferManager::allocateStagingBufferSlice(
        size_t size, size_t requiredAlignment) {
    std::vector<size_t> totalSizes(fBuffers.size());
    std::vector<size_t> currentOffsets(fBuffers.size());
    for (size_t i = 0; i < fBuffers.size(); ++i) {
        totalSizes[i] = fBuffers[i].fBuffer->size();
        currentOffsets[i] = fBuffers[i].fOffset;
    }
    size_t minSize = fGpu->getContext()->priv().options().fMinimumStagingBufferSize;
    size_t bufIdx = 0;
    size_t offset = 0;
    size_t nextOffset = 0;
    size_t newBufSize = 0;
    bool useExisting = skia_rs_ganesh_staging_plan_slice(
            totalSizes.empty() ? nullptr : totalSizes.data(),
            currentOffsets.empty() ? nullptr : currentOffsets.data(),
            fBuffers.size(),
            size,
            requiredAlignment,
            minSize,
            &bufIdx,
            &offset,
            &nextOffset,
            &newBufSize);

    StagingBuffer* buffer = nullptr;
    if (useExisting) {
        buffer = &fBuffers[bufIdx];
    } else {
        GrResourceProvider* resourceProvider = fGpu->getContext()->priv().resourceProvider();
        sk_sp<GrGpuBuffer> newBuffer = resourceProvider->createBuffer(
                newBufSize,
                GrGpuBufferType::kXferCpuToGpu,
                kDynamic_GrAccessPattern,
                GrResourceProvider::ZeroInit::kNo);
        if (!newBuffer) {
            return {};
        }
        void* mapPtr = newBuffer->map();
        if (!mapPtr) {
            return {};
        }
        fBuffers.emplace_back(std::move(newBuffer), mapPtr);
        buffer = &fBuffers.back();
    }

    SkASSERT(buffer);
    SkASSERT(buffer->remaining() >= size);
    buffer->fOffset = nextOffset;
    char* offsetMapPtr = static_cast<char*>(buffer->fMapPtr) + offset;
    return {buffer->fBuffer.get(), offset, offsetMapPtr};
}

void GrStagingBufferManager::detachBuffers() {
    for (size_t i = 0; i < fBuffers.size(); ++i) {
        fBuffers[i].fBuffer->unmap();
        fGpu->takeOwnershipOfBuffer(std::move(fBuffers[i].fBuffer));
    }
    fBuffers.clear();
}

// ============================================================================
// 7. GrVertexChunkArray (`src/gpu/ganesh/GrVertexChunkArray.cpp`)
// ============================================================================

GrVertexChunkBuilder::~GrVertexChunkBuilder() {
    if (!fChunks->empty()) {
        fTarget->putBackVertices(fCurrChunkVertexCapacity - fCurrChunkVertexCount, fStride);
        fChunks->back().fCount = fCurrChunkVertexCount;
    }
}

bool GrVertexChunkBuilder::allocChunk(int minCount) {
    bool isFirst = fChunks->empty();
    if (!isFirst) {
        fChunks->back().fCount = fCurrChunkVertexCount;
    }
    int32_t clampedMin = fMinVerticesPerChunk;
    int32_t minAllocCount = minCount;
    skia_rs_ganesh_vertex_chunk_prepare(
            isFirst, fStride, minCount, fMinVerticesPerChunk, &clampedMin, &minAllocCount);
    fMinVerticesPerChunk = clampedMin;

    fCurrChunkVertexCount = 0;
    GrVertexChunk* chunk = &fChunks->push_back();
    fCurrChunkVertexWriter = fTarget->makeVertexWriterAtLeast(fStride,
                                                              minAllocCount,
                                                              minAllocCount,
                                                              &chunk->fBuffer,
                                                              &chunk->fBase,
                                                              &fCurrChunkVertexCapacity);
    if (!fCurrChunkVertexWriter && minAllocCount > minCount) SK_UNLIKELY {
        fMinVerticesPerChunk = skia_rs_ganesh_vertex_chunk_fallback(fStride, minCount);
        fCurrChunkVertexWriter = fTarget->makeVertexWriterAtLeast(fStride,
                                                                  minCount,
                                                                  fMinVerticesPerChunk,
                                                                  &chunk->fBuffer,
                                                                  &chunk->fBase,
                                                                  &fCurrChunkVertexCapacity);
    }
    if (!fCurrChunkVertexWriter || !chunk->fBuffer ||
        fCurrChunkVertexCapacity < minCount) SK_UNLIKELY {
        SkDebugf("WARNING: Failed to allocate vertex buffer for GrVertexChunk.\n");
        fChunks->pop_back();
        SkASSERT(fCurrChunkVertexCount == 0);
        fCurrChunkVertexCapacity = 0;
        return false;
    }

    fMinVerticesPerChunk = skia_rs_ganesh_vertex_chunk_grow(fStride, fMinVerticesPerChunk);
    return true;
}

// ============================================================================
// 8. GrMeshBuffers (`src/gpu/ganesh/GrMeshBuffers.cpp`)
// ============================================================================

template <typename Base, GrGpuBufferType Type>
GrMeshBuffer<Base, Type>::~GrMeshBuffer() {
    GrResourceCache::ReturnResourceFromThread(std::move(fBuffer), fContextID);
}

template <typename Base, GrGpuBufferType Type>
sk_sp<Base> GrMeshBuffer<Base, Type>::Make(GrDirectContext* dc, const void* data, size_t size) {
    SkASSERT(dc);
    sk_sp<GrGpuBuffer> buffer = dc->priv().resourceProvider()->createBuffer(
            size,
            Type,
            kStatic_GrAccessPattern,
            data ? GrResourceProvider::ZeroInit::kNo : GrResourceProvider::ZeroInit::kYes);
    if (!buffer) {
        return nullptr;
    }
    if (data && !buffer->updateData(data, 0, size, /*preserve=*/false)) {
        return nullptr;
    }
    auto result = new GrMeshBuffer;
    result->fBuffer = std::move(buffer);
    result->fContextID = dc->directContextID();
    return sk_sp<Base>(result);
}

template <typename Base, GrGpuBufferType Type>
bool GrMeshBuffer<Base, Type>::onUpdate(GrDirectContext* dc,
                                        const void* data,
                                        size_t offset,
                                        size_t size) {
    uint8_t path = skia_rs_ganesh_mesh_buffer_update_path(
            dc != nullptr && dc == fBuffer->getContext(),
            dc != nullptr && dc->priv().caps()->transferFromBufferToBufferSupport());
    if (path == 0) {
        return false;
    }
    SkASSERT(!dc->abandoned());
    if (path == 1) {
        auto ownedData = SkData::MakeWithCopy(data, size);
        dc->priv().drawingManager()->newBufferUpdateTask(std::move(ownedData), fBuffer, offset);
        return true;
    }

    sk_sp<GrGpuBuffer> tempBuffer;
    size_t tempOffset = 0;
    if (auto* sbm = dc->priv().getGpu()->stagingBufferManager()) {
        auto alignment = dc->priv().caps()->transferFromBufferToBufferAlignment();
        auto [sliceBuffer, sliceOffset, ptr] = sbm->allocateStagingBufferSlice(size, alignment);
        if (sliceBuffer) {
            std::memcpy(ptr, data, size);
            tempBuffer.reset(SkRef(sliceBuffer));
            tempOffset = sliceOffset;
        }
    }
    if (!tempBuffer) {
        tempBuffer = dc->priv().resourceProvider()->createBuffer(
                size,
                GrGpuBufferType::kXferCpuToGpu,
                kDynamic_GrAccessPattern,
                GrResourceProvider::ZeroInit::kNo);
        if (!tempBuffer) {
            return false;
        }
        if (!tempBuffer->updateData(data, 0, size, /*preserve=*/false)) {
            return false;
        }
    }
    dc->priv().drawingManager()->newBufferTransferTask(
            std::move(tempBuffer), tempOffset, fBuffer, offset, size);
    return true;
}

namespace SkMeshes {
sk_sp<SkMesh::IndexBuffer> MakeIndexBuffer(GrDirectContext* dc, const void* data, size_t size) {
    if (!dc) {
        return MakeIndexBuffer(data, size);
    }
    return SkMeshPriv::GaneshIndexBuffer::Make(dc, data, size);
}

sk_sp<SkMesh::IndexBuffer> CopyIndexBuffer(GrDirectContext* dc, sk_sp<SkMesh::IndexBuffer> src) {
    if (!src) {
        return nullptr;
    }
    auto* ib = static_cast<SkMeshPriv::IB*>(src.get());
    const void* data = ib->peek();
    if (!data) {
        return nullptr;
    }
    if (!dc) {
        return MakeIndexBuffer(data, ib->size());
    }
    return MakeIndexBuffer(dc, data, ib->size());
}

sk_sp<SkMesh::VertexBuffer> MakeVertexBuffer(GrDirectContext* dc, const void* data, size_t size) {
    if (!dc) {
        return MakeVertexBuffer(data, size);
    }
    return SkMeshPriv::GaneshVertexBuffer::Make(dc, data, size);
}

sk_sp<SkMesh::VertexBuffer> CopyVertexBuffer(GrDirectContext* dc, sk_sp<SkMesh::VertexBuffer> src) {
    if (!src) {
        return nullptr;
    }
    auto* vb = static_cast<SkMeshPriv::VB*>(src.get());
    const void* data = vb->peek();
    if (!data) {
        return nullptr;
    }
    if (!dc) {
        return MakeVertexBuffer(data, vb->size());
    }
    return MakeVertexBuffer(dc, data, vb->size());
}
}  // namespace SkMeshes

// ============================================================================
// 9. GrManagedResource (`src/gpu/ganesh/GrManagedResource.cpp`)
// ============================================================================

#ifdef SK_TRACE_MANAGED_RESOURCES
std::atomic<uint32_t> GrManagedResource::fKeyCounter{0};

GrManagedResource::Trace* GrManagedResource::GetTrace() {
    static Trace kTrace;
    return &kTrace;
}
#endif

// ============================================================================
// 10. GrGpuResource (`src/gpu/ganesh/GrGpuResource.cpp`)
// ============================================================================

static inline GrResourceCache* get_resource_cache_for_gpu(GrGpu* gpu) {
    SkASSERT(gpu);
    SkASSERT(gpu->getContext());
    SkASSERT(gpu->getContext()->priv().getResourceCache());
    return gpu->getContext()->priv().getResourceCache();
}

GrGpuResource::GrGpuResource(GrGpu* gpu, std::string_view label)
        : fGpu(gpu), fUniqueID(CreateUniqueID()), fLabel(label) {
    SkDEBUGCODE(fCacheArrayIndex = -1);
}

void GrGpuResource::registerWithCache(skgpu::Budgeted budgeted) {
    SkASSERT(fBudgetedType == GrBudgetedType::kUnbudgetedUncacheable);
    fBudgetedType = budgeted == skgpu::Budgeted::kYes ? GrBudgetedType::kBudgeted
                                                      : GrBudgetedType::kUnbudgetedUncacheable;
    this->computeScratchKey(&fScratchKey);
    get_resource_cache_for_gpu(fGpu)->resourceAccess().insertResource(this);
}

void GrGpuResource::registerWithCacheWrapped(GrWrapCacheable wrapType) {
    SkASSERT(fBudgetedType == GrBudgetedType::kUnbudgetedUncacheable);
    fBudgetedType = wrapType == GrWrapCacheable::kNo ? GrBudgetedType::kUnbudgetedUncacheable
                                                     : GrBudgetedType::kUnbudgetedCacheable;
    fRefsWrappedObjects = true;
    get_resource_cache_for_gpu(fGpu)->resourceAccess().insertResource(this);
}

GrGpuResource::~GrGpuResource() { SkASSERT(this->wasDestroyed()); }

void GrGpuResource::release() {
    SkASSERT(fGpu);
    this->onRelease();
    get_resource_cache_for_gpu(fGpu)->resourceAccess().removeResource(this);
    fGpu = nullptr;
    fGpuMemorySize = 0;
}

void GrGpuResource::abandon() {
    if (this->wasDestroyed()) {
        return;
    }
    SkASSERT(fGpu);
    this->onAbandon();
    get_resource_cache_for_gpu(fGpu)->resourceAccess().removeResource(this);
    fGpu = nullptr;
    fGpuMemorySize = 0;
}

void GrGpuResource::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump) const {
    if (this->fRefsWrappedObjects && !traceMemoryDump->shouldDumpWrappedObjects()) {
        return;
    }
    this->dumpMemoryStatisticsPriv(traceMemoryDump,
                                   this->getResourceName(),
                                   this->getResourceType(),
                                   this->gpuMemorySize());
}

void GrGpuResource::dumpMemoryStatisticsPriv(SkTraceMemoryDump* traceMemoryDump,
                                             const SkString& resourceName,
                                             const char* type,
                                             size_t size) const {
    const char* tag = skia_rs_ganesh_resource_memory_dump_category(
            fUniqueKey.isValid(), fUniqueKey.isValid() ? fUniqueKey.tag() : nullptr);

    traceMemoryDump->dumpNumericValue(resourceName.c_str(), "size", "bytes", size);
    traceMemoryDump->dumpStringValue(resourceName.c_str(), "type", type);
    traceMemoryDump->dumpStringValue(resourceName.c_str(), "label", this->getLabel().c_str());
    traceMemoryDump->dumpStringValue(resourceName.c_str(), "category", tag);
    if (this->isPurgeable()) {
        traceMemoryDump->dumpNumericValue(resourceName.c_str(), "purgeable_size", "bytes", size);
    }
    if (traceMemoryDump->shouldDumpWrappedObjects()) {
        traceMemoryDump->dumpWrappedState(resourceName.c_str(), fRefsWrappedObjects);
    }
    this->setMemoryBacking(traceMemoryDump, resourceName);
}

bool GrGpuResource::isPurgeable() const {
    return skia_rs_ganesh_resource_is_purgeable(this->hasRef(),
                                                this->hasNoCommandBufferUsages(),
                                                static_cast<uint8_t>(fBudgetedType),
                                                fUniqueKey.isValid());
}

bool GrGpuResource::hasRef() const { return this->internalHasRef(); }

bool GrGpuResource::hasNoCommandBufferUsages() const {
    return this->internalHasNoCommandBufferUsages();
}

SkString GrGpuResource::getResourceName() const {
    size_t len = skia_rs_ganesh_resource_name(this->uniqueID().asUInt(), nullptr, 0);
    SkString out(len);
    skia_rs_ganesh_resource_name(
            this->uniqueID().asUInt(), reinterpret_cast<uint8_t*>(out.data()), len);
    return out;
}

const GrDirectContext* GrGpuResource::getContext() const {
    return fGpu ? fGpu->getContext() : nullptr;
}

GrDirectContext* GrGpuResource::getContext() { return fGpu ? fGpu->getContext() : nullptr; }

void GrGpuResource::removeUniqueKey() {
    if (this->wasDestroyed()) {
        return;
    }
    SkASSERT(fUniqueKey.isValid());
    get_resource_cache_for_gpu(fGpu)->resourceAccess().removeUniqueKey(this);
}

void GrGpuResource::setUniqueKey(const skgpu::UniqueKey& key) {
    SkASSERT(this->internalHasRef());
    SkASSERT(key.isValid());
    if (!skia_rs_ganesh_resource_can_set_unique_key(
                static_cast<uint8_t>(this->resourcePriv().budgetedType()),
                this->fRefsWrappedObjects,
                this->wasDestroyed())) {
        return;
    }
    get_resource_cache_for_gpu(fGpu)->resourceAccess().changeUniqueKey(this, key);
}

void GrGpuResource::notifyARefCntIsZero(LastRemovedRef removedRef) const {
    if (this->wasDestroyed()) {
        if (this->hasNoCommandBufferUsages() && !this->hasRef()) {
            delete this;
        }
        return;
    }
    GrGpuResource* mutableThis = const_cast<GrGpuResource*>(this);
    get_resource_cache_for_gpu(fGpu)->resourceAccess().notifyARefCntReachedZero(
            mutableThis, removedRef);
}

void GrGpuResource::removeScratchKey() {
    if (!this->wasDestroyed() && fScratchKey.isValid()) {
        get_resource_cache_for_gpu(fGpu)->resourceAccess().willRemoveScratchKey(this);
        fScratchKey.reset();
    }
}

void GrGpuResource::makeBudgeted() {
    SkASSERT(!fRefsWrappedObjects);
    SkASSERT(fBudgetedType != GrBudgetedType::kUnbudgetedCacheable);
    if (skia_rs_ganesh_resource_can_make_budgeted(
                this->wasDestroyed(), static_cast<uint8_t>(fBudgetedType))) {
        fBudgetedType = GrBudgetedType::kBudgeted;
        get_resource_cache_for_gpu(fGpu)->resourceAccess().didChangeBudgetStatus(this);
    }
}

void GrGpuResource::makeUnbudgeted() {
    if (skia_rs_ganesh_resource_can_make_unbudgeted(this->wasDestroyed(),
                                                    static_cast<uint8_t>(fBudgetedType),
                                                    fUniqueKey.isValid())) {
        fBudgetedType = GrBudgetedType::kUnbudgetedUncacheable;
        get_resource_cache_for_gpu(fGpu)->resourceAccess().didChangeBudgetStatus(this);
    }
}

uint32_t GrGpuResource::CreateUniqueID() { return skia_rs_ganesh_create_resource_unique_id(); }

void GrGpuResource::ProxyAccess::ref(GrResourceCache* cache) {
    SkASSERT(cache == fResource->getContext()->priv().getResourceCache());
    cache->resourceAccess().refResource(fResource);
}

// ============================================================================
// 11. GrGpuBuffer (`src/gpu/ganesh/GrGpuBuffer.cpp`)
// ============================================================================

GrGpuBuffer::GrGpuBuffer(GrGpu* gpu,
                         size_t sizeInBytes,
                         GrGpuBufferType type,
                         GrAccessPattern pattern,
                         std::string_view label)
        : GrGpuResource(gpu, label)
        , fMapPtr(nullptr)
        , fSizeInBytes(sizeInBytes)
        , fAccessPattern(pattern)
        , fIntendedType(type) {}

void* GrGpuBuffer::map() {
    if (this->wasDestroyed()) {
        return nullptr;
    }
    if (!fMapPtr) {
        this->onMap(this->mapType());
    }
    return fMapPtr;
}

void GrGpuBuffer::unmap() {
    if (this->wasDestroyed()) {
        return;
    }
    SkASSERT(fMapPtr);
    this->onUnmap(this->mapType());
    fMapPtr = nullptr;
}

bool GrGpuBuffer::isMapped() const { return SkToBool(fMapPtr); }

bool GrGpuBuffer::clearToZero() {
    SkASSERT(!this->isMapped());
    if (!skia_rs_ganesh_gpu_buffer_can_clear_to_zero(
                this->wasDestroyed(), this->intendedType() == GrGpuBufferType::kXferGpuToCpu)) {
        return false;
    }
    return this->onClearToZero();
}

bool GrGpuBuffer::updateData(const void* src, size_t offset, size_t size, bool preserve) {
    SkASSERT(!this->isMapped());
    SkASSERT(size > 0 && offset + size <= fSizeInBytes);
    SkASSERT(src);

    size_t align = (preserve && !this->wasDestroyed())
                           ? this->getGpu()->caps()->bufferUpdateDataPreserveAlignment()
                           : 1;
    if (!skia_rs_ganesh_gpu_buffer_can_update_data(
                this->wasDestroyed(),
                this->intendedType() == GrGpuBufferType::kXferGpuToCpu,
                preserve,
                offset,
                size,
                align)) {
        return false;
    }
    return this->onUpdateData(src, offset, size, preserve);
}

void GrGpuBuffer::ComputeScratchKeyForDynamicBuffer(size_t size,
                                                    GrGpuBufferType intendedType,
                                                    skgpu::ScratchKey* key) {
    static const skgpu::ScratchKey::ResourceType kType = skgpu::ScratchKey::GenerateResourceType();
    uint32_t words[3] = {};
    size_t count = skia_rs_ganesh_gpu_buffer_scratch_key_words(
            size, SkToU32(intendedType), words);
    skgpu::ScratchKey::Builder builder(key, kType, SkToU16(count));
    for (size_t i = 0; i < count; ++i) {
        builder[SkToInt(i)] = words[i];
    }
}

void GrGpuBuffer::computeScratchKey(skgpu::ScratchKey* key) const {
    if (kDynamic_GrAccessPattern == fAccessPattern) {
        ComputeScratchKeyForDynamicBuffer(fSizeInBytes, fIntendedType, key);
    }
}

// ============================================================================
// 12. GrSurface (`src/gpu/ganesh/GrSurface.cpp`)
// ============================================================================

size_t GrSurface::ComputeSize(const GrBackendFormat& format,
                              SkISize dimensions,
                              int colorSamplesPerPixel,
                              skgpu::Mipmapped mipmapped,
                              bool binSize) {
    bool isExternal = (format.textureType() == GrTextureType::kExternal);
    SkTextureCompressionType comp =
            isExternal ? SkTextureCompressionType::kNone : GrBackendFormatToCompressionType(format);
    size_t bpp = (isExternal || comp != SkTextureCompressionType::kNone)
                         ? 0
                         : GrBackendFormatBytesPerPixel(format);
    return skia_rs_ganesh_surface_compute_size(isExternal,
                                               static_cast<int32_t>(comp),
                                               bpp,
                                               dimensions.width(),
                                               dimensions.height(),
                                               colorSamplesPerPixel,
                                               mipmapped == skgpu::Mipmapped::kYes,
                                               binSize);
}

void GrSurface::setRelease(sk_sp<skgpu::RefCntedCallback> releaseHelper) {
    SkASSERT(this->getContext());
    fReleaseHelper.reset(
            new RefCntedReleaseProc(std::move(releaseHelper), sk_ref_sp(this->getContext())));
    this->onSetRelease(fReleaseHelper);
}

GrSurface::RefCntedReleaseProc::RefCntedReleaseProc(sk_sp<skgpu::RefCntedCallback> callback,
                                                    sk_sp<GrDirectContext> directContext)
        : fCallback(std::move(callback)), fDirectContext(std::move(directContext)) {
    SkASSERT(fCallback && fDirectContext);
}

GrSurface::RefCntedReleaseProc::~RefCntedReleaseProc() {
    fDirectContext->priv().setInsideReleaseProc(true);
    fCallback.reset();
    fDirectContext->priv().setInsideReleaseProc(false);
}

void GrSurface::onRelease() {
    this->invokeReleaseProc();
    this->INHERITED::onRelease();
}

void GrSurface::onAbandon() {
    this->invokeReleaseProc();
    this->INHERITED::onAbandon();
}

// ============================================================================
// 13. GrTexture (`src/gpu/ganesh/GrTexture.cpp`)
// ============================================================================

void GrTexture::markMipmapsDirty() {
    fMipmapStatus = static_cast<GrMipmapStatus>(
            skia_rs_ganesh_texture_mark_mipmaps_dirty(static_cast<uint8_t>(fMipmapStatus)));
}

void GrTexture::markMipmapsClean() {
    SkASSERT(GrMipmapStatus::kNotAllocated != fMipmapStatus);
    fMipmapStatus = GrMipmapStatus::kValid;
}

size_t GrTexture::onGpuMemorySize() const {
    return GrSurface::ComputeSize(
            this->backendFormat(), this->dimensions(), /*colorSamplesPerPixel=*/1, this->mipmapped());
}

GrTexture::GrTexture(GrGpu* gpu,
                     const SkISize& dimensions,
                     GrProtected isProtected,
                     GrTextureType textureType,
                     GrMipmapStatus mipmapStatus,
                     std::string_view label)
        : GrSurface(gpu, dimensions, isProtected, label)
        , fTextureType(textureType)
        , fMipmapStatus(mipmapStatus) {
    fMaxMipmapLevel = skia_rs_ganesh_texture_max_mipmap_level(
            static_cast<uint8_t>(fMipmapStatus), this->width(), this->height());
    if (textureType == GrTextureType::kExternal) {
        this->setReadOnly();
    }
}

bool GrTexture::StealBackendTexture(sk_sp<GrTexture> texture,
                                    GrBackendTexture* backendTexture,
                                    SkImages::BackendTextureReleaseProc* releaseProc) {
    if (!texture->unique()) {
        return false;
    }
    if (!texture->onStealBackendTexture(backendTexture, releaseProc)) {
        return false;
    }
#ifdef SK_DEBUG
    GrResourceCache* cache = texture->getContext()->priv().getResourceCache();
    int preCount = cache->getResourceCount();
#endif
    if (texture->getUniqueKey().isValid()) {
        texture->resourcePriv().removeUniqueKey();
    }
    if (texture->resourcePriv().getScratchKey().isValid()) {
        texture->resourcePriv().removeScratchKey();
    }
#ifdef SK_DEBUG
    texture.reset();
    int postCount = cache->getResourceCount();
    SkASSERT(postCount < preCount);
#endif
    return true;
}

void GrTexture::computeScratchKey(skgpu::ScratchKey* key) const {
    if (!this->getGpu()->caps()->isFormatCompressed(this->backendFormat())) {
        int sampleCount = 1;
        GrRenderable renderable = GrRenderable::kNo;
        if (const auto* rt = this->asRenderTarget()) {
            sampleCount = rt->numSamples();
            renderable = GrRenderable::kYes;
        }
        auto isProtected = this->isProtected() ? GrProtected::kYes : GrProtected::kNo;
        ComputeScratchKey(*this->getGpu()->caps(),
                          this->backendFormat(),
                          this->dimensions(),
                          renderable,
                          sampleCount,
                          this->mipmapped(),
                          isProtected,
                          key);
    }
}

void GrTexture::ComputeScratchKey(const GrCaps& caps,
                                  const GrBackendFormat& format,
                                  SkISize dimensions,
                                  GrRenderable renderable,
                                  int sampleCnt,
                                  skgpu::Mipmapped mipmapped,
                                  GrProtected isProtected,
                                  skgpu::ScratchKey* key) {
    static const skgpu::ScratchKey::ResourceType kType = skgpu::ScratchKey::GenerateResourceType();
    SkASSERT(!dimensions.isEmpty());
    SkASSERT(sampleCnt > 0);
    SkASSERT(1 == sampleCnt || renderable == GrRenderable::kYes);

    uint64_t formatKey = caps.computeFormatKey(format);
    uint32_t words[5];
    skia_rs_ganesh_texture_build_scratch_key_words(dimensions.width(),
                                                   dimensions.height(),
                                                   formatKey,
                                                   renderable == GrRenderable::kYes,
                                                   sampleCnt,
                                                   mipmapped == skgpu::Mipmapped::kYes,
                                                   isProtected == GrProtected::kYes,
                                                   words);
    skgpu::ScratchKey::Builder builder(key, kType, 5);
    for (int i = 0; i < 5; ++i) {
        builder[i] = words[i];
    }
}

// ============================================================================
// 14. GrRenderTarget (`src/gpu/ganesh/GrRenderTarget.cpp`)
// ============================================================================

GrRenderTarget::GrRenderTarget(GrGpu* gpu,
                               const SkISize& dimensions,
                               int sampleCount,
                               GrProtected isProtected,
                               std::string_view label,
                               sk_sp<GrAttachment> stencil)
        : INHERITED(gpu, dimensions, isProtected, label), fSampleCnt(sampleCount) {
    if (this->numSamples() > 1) {
        fMSAAStencilAttachment = std::move(stencil);
    } else {
        fStencilAttachment = std::move(stencil);
    }
}

GrRenderTarget::~GrRenderTarget() = default;

void GrRenderTarget::onRelease() {
    fStencilAttachment = nullptr;
    fMSAAStencilAttachment = nullptr;
    INHERITED::onRelease();
}

void GrRenderTarget::onAbandon() {
    fStencilAttachment = nullptr;
    fMSAAStencilAttachment = nullptr;
    INHERITED::onAbandon();
}

void GrRenderTarget::attachStencilAttachment(sk_sp<GrAttachment> stencil, bool useMSAASurface) {
    auto stencilAttachment = (useMSAASurface) ? &GrRenderTarget::fMSAAStencilAttachment
                                              : &GrRenderTarget::fStencilAttachment;
    if (!skia_rs_ganesh_rt_should_attach_stencil(stencil != nullptr,
                                                 (this->*stencilAttachment) != nullptr)) {
        return;
    }
    if (!this->completeStencilAttachment(stencil.get(), useMSAASurface)) {
        return;
    }
    this->*stencilAttachment = std::move(stencil);
}

int GrRenderTarget::numStencilBits(bool useMSAASurface) const {
    return GrBackendFormatStencilBits(this->getStencilAttachment(useMSAASurface)->backendFormat());
}

// ============================================================================
// 15. GrGpu (`src/gpu/ganesh/GrGpu.cpp`)
// ============================================================================

GrGpu::GrGpu(GrDirectContext* direct) : fResetBits(kAll_GrBackendState), fContext(direct) {}

GrGpu::~GrGpu() { this->callSubmittedProcs(false); }

void GrGpu::initCaps(sk_sp<const GrCaps> caps) { fCaps = std::move(caps); }

void GrGpu::disconnect(DisconnectType) { this->callSubmittedProcs(false); }

static bool validate_texel_levels_rs(SkISize dimensions,
                                     GrColorType texelColorType,
                                     const GrMipLevel* texels,
                                     int mipLevelCount,
                                     const GrCaps* caps) {
    SkASSERT(mipLevelCount > 0);
    auto hasPixels = std::make_unique<bool[]>(mipLevelCount);
    std::vector<size_t> rowBytes(mipLevelCount);
    for (int i = 0; i < mipLevelCount; ++i) {
        hasPixels[i] = (texels[i].fPixels != nullptr);
        rowBytes[i] = texels[i].fRowBytes;
    }
    return skia_rs_ganesh_gpu_validate_texel_levels(dimensions.width(),
                                                    dimensions.height(),
                                                    GrColorTypeBytesPerPixel(texelColorType),
                                                    hasPixels.get(),
                                                    rowBytes.data(),
                                                    static_cast<size_t>(mipLevelCount),
                                                    caps->writePixelsRowBytesSupport());
}

sk_sp<GrTexture> GrGpu::createTextureCommon(SkISize dimensions,
                                            const GrBackendFormat& format,
                                            GrTextureType textureType,
                                            GrRenderable renderable,
                                            int renderTargetSampleCnt,
                                            skgpu::Budgeted budgeted,
                                            GrProtected isProtected,
                                            int mipLevelCount,
                                            uint32_t levelClearMask,
                                            std::string_view label) {
    if (this->caps()->isFormatCompressed(format)) {
        return nullptr;
    }
    skgpu::Mipmapped mipmapped = mipLevelCount > 1 ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;
    if (!this->caps()->validateSurfaceParams(
                dimensions, format, renderable, renderTargetSampleCnt, mipmapped, textureType)) {
        return nullptr;
    }
    if (renderable == GrRenderable::kYes) {
        renderTargetSampleCnt =
                this->caps()->getRenderTargetSampleCount(renderTargetSampleCnt, format);
    }
    SkASSERT(renderTargetSampleCnt > 0 && renderTargetSampleCnt <= 64);
    this->handleDirtyContext();
    auto tex = this->onCreateTexture(dimensions,
                                     format,
                                     renderable,
                                     renderTargetSampleCnt,
                                     budgeted,
                                     isProtected,
                                     mipLevelCount,
                                     levelClearMask,
                                     label);
    if (tex) {
        SkASSERT(tex->backendFormat() == format);
        SkASSERT(GrRenderable::kNo == renderable || tex->asRenderTarget());
        if (!this->caps()->reuseScratchTextures() && renderable == GrRenderable::kNo) {
            tex->resourcePriv().removeScratchKey();
        }
        fStats.incTextureCreates();
        if (renderTargetSampleCnt > 1 && !this->caps()->msaaResolvesAutomatically()) {
            SkASSERT(GrRenderable::kYes == renderable);
            tex->asRenderTarget()->setRequiresManualMSAAResolve();
        }
    }
    return tex;
}

sk_sp<GrTexture> GrGpu::createTexture(SkISize dimensions,
                                      const GrBackendFormat& format,
                                      GrTextureType textureType,
                                      GrRenderable renderable,
                                      int renderTargetSampleCnt,
                                      skgpu::Mipmapped mipmapped,
                                      skgpu::Budgeted budgeted,
                                      GrProtected isProtected,
                                      std::string_view label) {
    int mipLevelCount = skia_rs_ganesh_gpu_mip_level_count(
            dimensions.width(), dimensions.height(), mipmapped == skgpu::Mipmapped::kYes);
    uint32_t levelClearMask = this->caps()->shouldInitializeTextures() ? 1 : 0;
    return this->createTextureCommon(dimensions,
                                     format,
                                     textureType,
                                     renderable,
                                     renderTargetSampleCnt,
                                     budgeted,
                                     isProtected,
                                     mipLevelCount,
                                     levelClearMask,
                                     label);
}

sk_sp<GrTexture> GrGpu::createTexture(SkISize dimensions,
                                      const GrBackendFormat& format,
                                      GrTextureType textureType,
                                      GrRenderable renderable,
                                      int renderTargetSampleCnt,
                                      skgpu::Budgeted budgeted,
                                      GrProtected isProtected,
                                      GrColorType textureColorType,
                                      GrColorType srcColorType,
                                      const GrMipLevel texels[],
                                      int texelLevelCount,
                                      std::string_view label) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    if (texelLevelCount) {
        if (!validate_texel_levels_rs(dimensions, srcColorType, texels, texelLevelCount,
                                      this->caps())) {
            return nullptr;
        }
    }

    int mipLevelCount = std::max(1, texelLevelCount);
    uint32_t levelClearMask = skia_rs_ganesh_gpu_level_clear_mask(
            this->caps()->shouldInitializeTextures(),
            texelLevelCount,
            texelLevelCount > 0 && texels[0].fPixels != nullptr);

    auto tex = this->createTextureCommon(dimensions,
                                         format,
                                         textureType,
                                         renderable,
                                         renderTargetSampleCnt,
                                         budgeted,
                                         isProtected,
                                         texelLevelCount,
                                         levelClearMask,
                                         label);
    if (tex) {
        bool markMipLevelsClean = false;
        if (texelLevelCount && texels[0].fPixels) {
            if (!this->writePixels(tex.get(),
                                   SkIRect::MakeSize(dimensions),
                                   textureColorType,
                                   srcColorType,
                                   texels,
                                   texelLevelCount)) {
                return nullptr;
            }
            markMipLevelsClean = (texelLevelCount > 1 && !levelClearMask && texels[1].fPixels);
            fStats.incTextureUploads();
        } else if (levelClearMask && mipLevelCount > 1) {
            markMipLevelsClean = true;
        }
        if (markMipLevelsClean) {
            tex->markMipmapsClean();
        }
    }
    return tex;
}

sk_sp<GrTexture> GrGpu::createCompressedTexture(SkISize dimensions,
                                                const GrBackendFormat& format,
                                                skgpu::Budgeted budgeted,
                                                skgpu::Mipmapped mipmapped,
                                                GrProtected isProtected,
                                                const void* data,
                                                size_t dataSize) {
    this->handleDirtyContext();
    SkTextureCompressionType compressionType = GrBackendFormatToCompressionType(format);
    if (!skia_rs_ganesh_gpu_validate_create_compressed_texture(
                dimensions.width(),
                dimensions.height(),
                this->caps()->maxTextureSize(),
                data != nullptr,
                static_cast<int32_t>(compressionType),
                this->caps()->isFormatTexturable(format, GrTextureType::k2D),
                mipmapped == skgpu::Mipmapped::kYes,
                dataSize)) {
        return nullptr;
    }
    return this->onCreateCompressedTexture(
            dimensions, format, budgeted, mipmapped, isProtected, data, dataSize);
}

sk_sp<GrTexture> GrGpu::wrapBackendTexture(const GrBackendTexture& backendTex,
                                           GrWrapOwnership ownership,
                                           GrWrapCacheable cacheable,
                                           GrIOType ioType) {
    SkASSERT(ioType != kWrite_GrIOType);
    this->handleDirtyContext();
    const GrCaps* caps = this->caps();
    SkASSERT(caps);
    if (!caps->isFormatTexturable(backendTex.getBackendFormat(), backendTex.textureType())) {
        return nullptr;
    }
    if (backendTex.width() > caps->maxTextureSize() ||
        backendTex.height() > caps->maxTextureSize()) {
        return nullptr;
    }
    return this->onWrapBackendTexture(backendTex, ownership, cacheable, ioType);
}

sk_sp<GrTexture> GrGpu::wrapCompressedBackendTexture(const GrBackendTexture& backendTex,
                                                     GrWrapOwnership ownership,
                                                     GrWrapCacheable cacheable) {
    this->handleDirtyContext();
    const GrCaps* caps = this->caps();
    SkASSERT(caps);
    if (!caps->isFormatTexturable(backendTex.getBackendFormat(), backendTex.textureType())) {
        return nullptr;
    }
    if (backendTex.width() > caps->maxTextureSize() ||
        backendTex.height() > caps->maxTextureSize()) {
        return nullptr;
    }
    return this->onWrapCompressedBackendTexture(backendTex, ownership, cacheable);
}

sk_sp<GrTexture> GrGpu::wrapRenderableBackendTexture(const GrBackendTexture& backendTex,
                                                     int sampleCnt,
                                                     GrWrapOwnership ownership,
                                                     GrWrapCacheable cacheable) {
    this->handleDirtyContext();
    if (sampleCnt < 1) {
        return nullptr;
    }
    const GrCaps* caps = this->caps();
    if (!caps->isFormatTexturable(backendTex.getBackendFormat(), backendTex.textureType()) ||
        !caps->isFormatRenderable(backendTex.getBackendFormat(), sampleCnt)) {
        return nullptr;
    }
    if (backendTex.width() > caps->maxRenderTargetSize() ||
        backendTex.height() > caps->maxRenderTargetSize()) {
        return nullptr;
    }
    sampleCnt = caps->getRenderTargetSampleCount(
            sampleCnt, backendTex.getBackendFormat(), backendTex.dimensions());
    if (!sampleCnt) {
        return nullptr;
    }
    sk_sp<GrTexture> tex =
            this->onWrapRenderableBackendTexture(backendTex, sampleCnt, ownership, cacheable);
    SkASSERT(!tex || tex->asRenderTarget());
    if (tex && sampleCnt > 1 && !caps->msaaResolvesAutomatically()) {
        tex->asRenderTarget()->setRequiresManualMSAAResolve();
    }
    return tex;
}

sk_sp<GrRenderTarget> GrGpu::wrapBackendRenderTarget(const GrBackendRenderTarget& backendRT) {
    this->handleDirtyContext();
    const GrCaps* caps = this->caps();
    if (!caps->isFormatRenderable(backendRT.getBackendFormat(), backendRT.sampleCnt()) ||
        !caps->getRenderTargetSampleCount(
                backendRT.sampleCnt(), backendRT.getBackendFormat(), backendRT.dimensions())) {
        return nullptr;
    }
    sk_sp<GrRenderTarget> rt = this->onWrapBackendRenderTarget(backendRT);
    if (backendRT.isFramebufferOnly()) {
        rt->setFramebufferOnly();
    }
    return rt;
}

sk_sp<GrRenderTarget> GrGpu::wrapVulkanSecondaryCBAsRenderTarget(const SkImageInfo& imageInfo,
                                                                 const GrVkDrawableInfo& vkInfo) {
    return this->onWrapVulkanSecondaryCBAsRenderTarget(imageInfo, vkInfo);
}

sk_sp<GrRenderTarget> GrGpu::onWrapVulkanSecondaryCBAsRenderTarget(const SkImageInfo&,
                                                                   const GrVkDrawableInfo&) {
    return nullptr;
}

sk_sp<GrGpuBuffer> GrGpu::createBuffer(size_t size,
                                       GrGpuBufferType intendedType,
                                       GrAccessPattern accessPattern) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    this->handleDirtyContext();
    bool isXfer = (intendedType == GrGpuBufferType::kXferCpuToGpu ||
                   intendedType == GrGpuBufferType::kXferGpuToCpu);
    if (!skia_rs_ganesh_gpu_can_create_buffer(isXfer, accessPattern == kStatic_GrAccessPattern)) {
        return nullptr;
    }
    sk_sp<GrGpuBuffer> buffer = this->onCreateBuffer(size, intendedType, accessPattern);
    if (buffer && !this->caps()->reuseScratchBuffers()) {
        buffer->resourcePriv().removeScratchKey();
    }
    return buffer;
}

bool GrGpu::copySurface(GrSurface* dst,
                        const SkIRect& dstRect,
                        GrSurface* src,
                        const SkIRect& srcRect,
                        GrSamplerState::Filter filter) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(dst && src);
    SkASSERT(!src->framebufferOnly());
    if (dst->readOnly()) {
        return false;
    }
    this->handleDirtyContext();
    return this->onCopySurface(dst, dstRect, src, srcRect, filter);
}

bool GrGpu::readPixels(GrSurface* surface,
                       SkIRect rect,
                       GrColorType surfaceColorType,
                       GrColorType dstColorType,
                       void* buffer,
                       size_t rowBytes) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(surface);
    SkASSERT(!surface->framebufferOnly());
    SkASSERT(this->caps()->areColorTypeAndFormatCompatible(surfaceColorType,
                                                           surface->backendFormat()));
    SkASSERT(dstColorType != GrColorType::kUnknown);

    if (!skia_rs_ganesh_gpu_validate_read_pixels(surface->width(),
                                                 surface->height(),
                                                 rect.fLeft,
                                                 rect.fTop,
                                                 rect.fRight,
                                                 rect.fBottom,
                                                 GrColorTypeBytesPerPixel(dstColorType),
                                                 rowBytes,
                                                 this->caps()->readPixelsRowBytesSupport())) {
        return false;
    }
    this->handleDirtyContext();
    return this->onReadPixels(surface, rect, surfaceColorType, dstColorType, buffer, rowBytes);
}

bool GrGpu::writePixels(GrSurface* surface,
                        SkIRect rect,
                        GrColorType surfaceColorType,
                        GrColorType srcColorType,
                        const GrMipLevel texels[],
                        int mipLevelCount,
                        bool prepForTexSampling) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    ATRACE_ANDROID_FRAMEWORK_ALWAYS("Texture upload(%u) %ix%i",
                                    surface->uniqueID().asUInt(),
                                    rect.width(),
                                    rect.height());
    SkASSERT(surface);
    SkASSERT(!surface->framebufferOnly());

    if (!skia_rs_ganesh_gpu_validate_write_pixels_rect(surface->readOnly(),
                                                       surface->width(),
                                                       surface->height(),
                                                       rect.fLeft,
                                                       rect.fTop,
                                                       rect.fRight,
                                                       rect.fBottom,
                                                       mipLevelCount)) {
        return false;
    }
    if (!validate_texel_levels_rs(rect.size(), srcColorType, texels, mipLevelCount, this->caps())) {
        return false;
    }
    this->handleDirtyContext();
    if (!this->onWritePixels(surface,
                             rect,
                             surfaceColorType,
                             srcColorType,
                             texels,
                             mipLevelCount,
                             prepForTexSampling)) {
        return false;
    }
    this->didWriteToSurface(surface, kTopLeft_GrSurfaceOrigin, &rect, mipLevelCount);
    fStats.incTextureUploads();
    return true;
}

bool GrGpu::transferFromBufferToBuffer(sk_sp<GrGpuBuffer> src,
                                       size_t srcOffset,
                                       sk_sp<GrGpuBuffer> dst,
                                       size_t dstOffset,
                                       size_t size) {
    SkASSERT(src);
    SkASSERT(dst);
    SkASSERT(srcOffset % this->caps()->transferFromBufferToBufferAlignment() == 0);
    SkASSERT(dstOffset % this->caps()->transferFromBufferToBufferAlignment() == 0);
    SkASSERT(size % this->caps()->transferFromBufferToBufferAlignment() == 0);
    SkASSERT(srcOffset + size <= src->size());
    SkASSERT(dstOffset + size <= dst->size());
    SkASSERT(src->intendedType() == GrGpuBufferType::kXferCpuToGpu);
    SkASSERT(dst->intendedType() != GrGpuBufferType::kXferCpuToGpu);

    this->handleDirtyContext();
    if (!this->onTransferFromBufferToBuffer(
                std::move(src), srcOffset, std::move(dst), dstOffset, size)) {
        return false;
    }
    fStats.incBufferTransfers();
    return true;
}

bool GrGpu::transferPixelsTo(GrTexture* texture,
                             SkIRect rect,
                             GrColorType textureColorType,
                             GrColorType bufferColorType,
                             sk_sp<GrGpuBuffer> transferBuffer,
                             size_t offset,
                             size_t rowBytes) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(texture);
    SkASSERT(transferBuffer);
    SkASSERT(transferBuffer->intendedType() == GrGpuBufferType::kXferCpuToGpu);

    if (!skia_rs_ganesh_gpu_validate_transfer_pixels_to(
                texture->readOnly(),
                texture->width(),
                texture->height(),
                rect.fLeft,
                rect.fTop,
                rect.fRight,
                rect.fBottom,
                GrColorTypeBytesPerPixel(bufferColorType),
                rowBytes,
                this->caps()->writePixelsRowBytesSupport())) {
        return false;
    }
    this->handleDirtyContext();
    if (!this->onTransferPixelsTo(texture,
                                  rect,
                                  textureColorType,
                                  bufferColorType,
                                  std::move(transferBuffer),
                                  offset,
                                  rowBytes)) {
        return false;
    }
    this->didWriteToSurface(texture, kTopLeft_GrSurfaceOrigin, &rect);
    fStats.incTransfersToTexture();
    return true;
}

bool GrGpu::transferPixelsFrom(GrSurface* surface,
                               SkIRect rect,
                               GrColorType surfaceColorType,
                               GrColorType bufferColorType,
                               sk_sp<GrGpuBuffer> transferBuffer,
                               size_t offset) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(surface);
    SkASSERT(transferBuffer);
    SkASSERT(transferBuffer->intendedType() == GrGpuBufferType::kXferGpuToCpu);
    SkASSERT(this->caps()->areColorTypeAndFormatCompatible(surfaceColorType,
                                                           surface->backendFormat()));
#ifdef SK_DEBUG
    auto supportedRead = this->caps()->supportedReadPixelsColorType(
            surfaceColorType, surface->backendFormat(), bufferColorType);
    SkASSERT(supportedRead.fOffsetAlignmentForTransferBuffer);
    SkASSERT(offset % supportedRead.fOffsetAlignmentForTransferBuffer == 0);
#endif
    if (!skia_rs_ganesh_gpu_validate_transfer_pixels_from(surface->width(),
                                                          surface->height(),
                                                          rect.fLeft,
                                                          rect.fTop,
                                                          rect.fRight,
                                                          rect.fBottom)) {
        return false;
    }
    this->handleDirtyContext();
    if (!this->onTransferPixelsFrom(surface,
                                    rect,
                                    surfaceColorType,
                                    bufferColorType,
                                    std::move(transferBuffer),
                                    offset)) {
        return false;
    }
    fStats.incTransfersFromSurface();
    return true;
}

bool GrGpu::regenerateMipMapLevels(GrTexture* texture) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    SkASSERT(texture);
    SkASSERT(this->caps()->mipmapSupport());
    SkASSERT(texture->mipmapped() == skgpu::Mipmapped::kYes);
    if (!texture->mipmapsAreDirty()) {
        return true;
    }
    if (texture->readOnly()) {
        return false;
    }
    if (this->onRegenerateMipMapLevels(texture)) {
        texture->markMipmapsClean();
        return true;
    }
    return false;
}

void GrGpu::resetTextureBindings() {
    this->handleDirtyContext();
    this->onResetTextureBindings();
}

void GrGpu::resolveRenderTarget(GrRenderTarget* target, const SkIRect& resolveRect) {
    SkASSERT(target);
    this->handleDirtyContext();
    this->onResolveRenderTarget(target, resolveRect);
}

void GrGpu::didWriteToSurface(GrSurface* surface,
                              GrSurfaceOrigin,
                              const SkIRect* bounds,
                              uint32_t mipLevels) const {
    SkASSERT(surface);
    SkASSERT(!surface->readOnly());
    if (nullptr == bounds || !bounds->isEmpty()) {
        if (GrTexture* texture = surface->asTexture()) {
            if (mipLevels == 1) {
                texture->markMipmapsDirty();
            } else {
                texture->markMipmapsClean();
            }
        }
    }
}

GrDirectContext::FlushResult GrGpu::executeFlushInfo(SkSpan<GrSurfaceProxy*> proxies,
                                                     SkSurfaces::BackendSurfaceAccess access,
                                                     const GrFlushInfo& info,
                                                     std::optional<GrTimerQuery> timerQuery,
                                                     const skgpu::MutableTextureState* newState) {
    TRACE_EVENT0("skia.gpu", TRACE_FUNC);
    GrSemaphoresSubmitted submitted = GrSemaphoresSubmitted::kNo;
    GrResourceProvider* resourceProvider = fContext->priv().resourceProvider();

    std::unique_ptr<std::unique_ptr<GrSemaphore>[]> semaphores(
            new std::unique_ptr<GrSemaphore>[info.fNumSemaphores]);
    if (this->caps()->backendSemaphoreSupport() && info.fNumSemaphores) {
        for (size_t i = 0; i < info.fNumSemaphores; ++i) {
            if (info.fSignalSemaphores[i].isInitialized()) {
                semaphores[i] = resourceProvider->wrapBackendSemaphore(
                        info.fSignalSemaphores[i],
                        GrSemaphoreWrapType::kWillSignal,
                        kBorrow_GrWrapOwnership);
                if (semaphores[i]) {
                    this->insertSemaphore(semaphores[i].get());
                }
            } else {
                semaphores[i] = resourceProvider->makeSemaphore(false);
                if (semaphores[i]) {
                    this->insertSemaphore(semaphores[i].get());
                    info.fSignalSemaphores[i] = semaphores[i]->backendSemaphore();
                }
            }
        }
        submitted = GrSemaphoresSubmitted::kYes;
    }

    if (timerQuery) {
        this->endTimerQuery(*timerQuery);
    }

    skgpu::AutoCallback callback;
    if (info.fFinishedWithStatsProc) {
        callback = skgpu::AutoCallback(info.fFinishedWithStatsProc, info.fFinishedContext);
    } else {
        callback = skgpu::AutoCallback(info.fFinishedProc, info.fFinishedContext);
    }
    if (callback) {
        this->addFinishedCallback(std::move(callback), std::move(timerQuery));
    }

    if (info.fSubmittedProc) {
        fSubmittedProcs.emplace_back(info.fSubmittedProc, info.fSubmittedContext);
    }

    SkASSERT(!newState || proxies.size() == 1);
    SkASSERT(!newState || access == SkSurfaces::BackendSurfaceAccess::kNoAccess);
    this->prepareSurfacesForBackendAccessAndStateUpdates(proxies, access, newState);

    bool semaphoreFailure = !this->caps()->backendSemaphoreSupport() && info.fNumSemaphores;
    return {!semaphoreFailure, submitted};
}

GrOpsRenderPass* GrGpu::getOpsRenderPass(
        GrRenderTarget* renderTarget,
        bool useMSAASurface,
        GrAttachment* stencil,
        GrSurfaceOrigin origin,
        const SkIRect& bounds,
        const GrOpsRenderPass::LoadAndStoreInfo& colorInfo,
        const GrOpsRenderPass::StencilLoadAndStoreInfo& stencilInfo,
        const TArray<GrSurfaceProxy*, true>& sampledProxies,
        GrXferBarrierFlags renderPassXferBarriers) {
    fCurrentSubmitRenderPassCount++;
    fStats.incRenderPasses();
    return this->onGetOpsRenderPass(renderTarget,
                                    useMSAASurface,
                                    stencil,
                                    origin,
                                    bounds,
                                    colorInfo,
                                    stencilInfo,
                                    sampledProxies,
                                    renderPassXferBarriers);
}

bool GrGpu::submitToGpu(const GrSubmitInfo& info) {
    this->stats()->incNumSubmitToGpus();
    if (auto manager = this->stagingBufferManager()) {
        manager->detachBuffers();
    }
    if (auto uniformsBuffer = this->uniformsRingBuffer()) {
        uniformsBuffer->startSubmit(this);
    }
    bool submitted = this->onSubmitToGpu(info);
    this->callSubmittedProcs(submitted);
    this->reportSubmitHistograms();
    fCurrentSubmitRenderPassCount = 0;
    return submitted;
}

void GrGpu::reportSubmitHistograms() {
#if SK_HISTOGRAMS_ENABLED
    [[maybe_unused]] static constexpr int kMaxRenderPassBucketValue = 100;
    SK_HISTOGRAM_EXACT_LINEAR("SubmitRenderPasses",
                              std::min(fCurrentSubmitRenderPassCount, kMaxRenderPassBucketValue),
                              kMaxRenderPassBucketValue);
#endif
    this->onReportSubmitHistograms();
}

bool GrGpu::checkAndResetOOMed() {
    if (fOOMed) {
        fOOMed = false;
        return true;
    }
    return false;
}

void GrGpu::callSubmittedProcs(bool success) {
    for (int i = 0; i < fSubmittedProcs.size(); ++i) {
        fSubmittedProcs[i].fProc(fSubmittedProcs[i].fContext, success);
    }
    fSubmittedProcs.clear();
}

#ifdef SK_ENABLE_DUMP_GPU
void GrGpu::dumpJSON(SkJSONWriter* writer) const {
    writer->beginObject();
    this->onDumpJSON(writer);
    writer->endObject();
}
#else
void GrGpu::dumpJSON(SkJSONWriter*) const {}
#endif

#if defined(GPU_TEST_UTILS) && GR_GPU_STATS
void GrGpu::Stats::dump(SkString* out) {
    RsGpuStats rs{
            fTextureCreates,
            fTextureUploads,
            fTransfersToTexture,
            fTransfersFromSurface,
            fStencilAttachmentCreates,
            fMSAAAttachmentCreates,
            fNumDraws,
            fNumScratchTexturesReused,
            fNumScratchMSAAAttachmentsReused,
            fRenderPasses,
            fNumReorderedDAGsOverBudget,
    };
    size_t len = skia_rs_ganesh_gpu_stats_dump(&rs, nullptr, 0);
    std::string buf(len, '\0');
    skia_rs_ganesh_gpu_stats_dump(&rs, reinterpret_cast<uint8_t*>(buf.data()), len);
    out->append(buf.data(), buf.size());
}

void GrGpu::Stats::dumpKeyValuePairs(TArray<SkString>* keys, TArray<double>* values) {
    keys->push_back(SkString("render_passes"));
    values->push_back(fRenderPasses);
    keys->push_back(SkString("reordered_dags_over_budget"));
    values->push_back(fNumReorderedDAGsOverBudget);
}
#endif

bool GrGpu::CompressedDataIsCorrect(SkISize dimensions,
                                    SkTextureCompressionType compressionType,
                                    skgpu::Mipmapped mipmapped,
                                    const void*,
                                    size_t length) {
    return skia_rs_ganesh_gpu_compressed_data_is_correct(dimensions.width(),
                                                         dimensions.height(),
                                                         static_cast<int32_t>(compressionType),
                                                         mipmapped == skgpu::Mipmapped::kYes,
                                                         length);
}

GrBackendTexture GrGpu::createBackendTexture(SkISize dimensions,
                                             const GrBackendFormat& format,
                                             GrRenderable renderable,
                                             skgpu::Mipmapped mipmapped,
                                             GrProtected isProtected,
                                             std::string_view label) {
    const GrCaps* caps = this->caps();
    if (!skia_rs_ganesh_gpu_validate_create_backend_texture(format.isValid(),
                                                            format.isValid() &&
                                                                    caps->isFormatCompressed(format),
                                                            dimensions.width(),
                                                            dimensions.height(),
                                                            caps->maxTextureSize(),
                                                            mipmapped == skgpu::Mipmapped::kYes,
                                                            caps->mipmapSupport())) {
        return {};
    }
    auto beTex = this->onCreateBackendTexture(
            dimensions, format, renderable, mipmapped, isProtected, label);
    if (beTex.isValid()) {
        skgpu::GlobalResourceStats::RecordCreateBackendTexture(
                isProtected == GrProtected::kYes ? skgpu::Protected::kYes : skgpu::Protected::kNo,
                GrSurface::ComputeSize(beTex.getBackendFormat(), dimensions, 1, mipmapped));
    }
    return beTex;
}

bool GrGpu::clearBackendTexture(const GrBackendTexture& backendTexture,
                                sk_sp<skgpu::RefCntedCallback> finishedCallback,
                                std::array<float, 4> color) {
    if (!backendTexture.isValid()) {
        return false;
    }
    if (backendTexture.hasMipmaps() && !this->caps()->mipmapSupport()) {
        return false;
    }
    return this->onClearBackendTexture(backendTexture, std::move(finishedCallback), color);
}

GrBackendTexture GrGpu::createCompressedBackendTexture(SkISize dimensions,
                                                       const GrBackendFormat& format,
                                                       skgpu::Mipmapped mipmapped,
                                                       GrProtected isProtected) {
    const GrCaps* caps = this->caps();
    SkTextureCompressionType comp =
            format.isValid() ? GrBackendFormatToCompressionType(format)
                             : SkTextureCompressionType::kNone;
    if (!skia_rs_ganesh_gpu_validate_create_compressed_backend_texture(
                format.isValid(),
                static_cast<int32_t>(comp),
                dimensions.width(),
                dimensions.height(),
                caps->maxTextureSize(),
                mipmapped == skgpu::Mipmapped::kYes,
                caps->mipmapSupport())) {
        return {};
    }
    auto tex = this->onCreateCompressedBackendTexture(dimensions, format, mipmapped, isProtected);
    if (tex.isValid()) {
        skgpu::GlobalResourceStats::RecordCreateBackendTexture(
                isProtected == GrProtected::kYes ? skgpu::Protected::kYes : skgpu::Protected::kNo,
                GrSurface::ComputeSize(format, dimensions, /*colorSamplesPerPixel=*/1, mipmapped));
    }
    return tex;
}

void GrGpu::deleteBackendTexture(const GrBackendTexture& beTex) {
    if (beTex.isValid()) {
        skgpu::GlobalResourceStats::RecordDeleteBackendTexture(
                beTex.isProtected() ? skgpu::Protected::kYes : skgpu::Protected::kNo,
                GrSurface::ComputeSize(beTex.getBackendFormat(),
                                       beTex.dimensions(),
                                       /*colorSamplesPerPixel=*/1,
                                       beTex.mipmapped()));
        this->onDeleteBackendTexture(beTex);
    }
}

bool GrGpu::updateCompressedBackendTexture(const GrBackendTexture& backendTexture,
                                           sk_sp<skgpu::RefCntedCallback> finishedCallback,
                                           const void* data,
                                           size_t length) {
    SkASSERT(data);
    if (!backendTexture.isValid()) {
        return false;
    }
    GrBackendFormat format = backendTexture.getBackendFormat();
    SkTextureCompressionType compressionType = GrBackendFormatToCompressionType(format);
    if (compressionType == SkTextureCompressionType::kNone) {
        return false;
    }
    if (backendTexture.hasMipmaps() && !this->caps()->mipmapSupport()) {
        return false;
    }
    skgpu::Mipmapped mipmapped =
            backendTexture.hasMipmaps() ? skgpu::Mipmapped::kYes : skgpu::Mipmapped::kNo;
    if (!CompressedDataIsCorrect(
                backendTexture.dimensions(), compressionType, mipmapped, data, length)) {
        return false;
    }
    return this->onUpdateCompressedBackendTexture(
            backendTexture, std::move(finishedCallback), data, length);
}

// ============================================================================
// 16. GrResourceProvider (`src/gpu/ganesh/GrResourceProvider.cpp`)
// ============================================================================

#define RP_ASSERT_SINGLE_OWNER SKGPU_ASSERT_SINGLE_OWNER(fSingleOwner)

GrResourceProvider::GrResourceProvider(GrGpu* gpu,
                                       GrResourceCache* cache,
                                       skgpu::SingleOwner* owner)
        : fCache(cache)
        , fGpu(gpu)
#ifdef SK_DEBUG
        , fSingleOwner(owner)
#endif
{
    fCaps = sk_ref_sp(fGpu->caps());
}

sk_sp<GrTexture> GrResourceProvider::createTexture(SkISize dimensions,
                                                   const GrBackendFormat& format,
                                                   GrTextureType textureType,
                                                   GrColorType colorType,
                                                   GrRenderable renderable,
                                                   int renderTargetSampleCnt,
                                                   skgpu::Budgeted budgeted,
                                                   skgpu::Mipmapped mipmapped,
                                                   GrProtected isProtected,
                                                   const GrMipLevel texels[],
                                                   std::string_view label) {
    RP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    int numMipLevels = 1;
    if (mipmapped == skgpu::Mipmapped::kYes) {
        numMipLevels = SkMipmap::ComputeLevelCount(dimensions) + 1;
    }
    if (!fCaps->validateSurfaceParams(
                dimensions, format, renderable, renderTargetSampleCnt, mipmapped, textureType)) {
        return nullptr;
    }
    bool hasPixels = texels[0].fPixels;
    auto scratch = this->getExactScratch(dimensions,
                                         format,
                                         textureType,
                                         renderable,
                                         renderTargetSampleCnt,
                                         budgeted,
                                         mipmapped,
                                         isProtected,
                                         label);
    if (scratch) {
        if (!hasPixels) {
            return scratch;
        }
        return this->writePixels(std::move(scratch), colorType, dimensions, texels, numMipLevels);
    }
    AutoSTArray<14, GrMipLevel> tmpTexels;
    AutoSTArray<14, std::unique_ptr<char[]>> tmpDatas;
    GrColorType tempColorType = GrColorType::kUnknown;
    if (hasPixels) {
        tempColorType = this->prepareLevels(
                format, colorType, dimensions, texels, numMipLevels, &tmpTexels, &tmpDatas);
        if (tempColorType == GrColorType::kUnknown) {
            return nullptr;
        }
    }
    return fGpu->createTexture(dimensions,
                               format,
                               textureType,
                               renderable,
                               renderTargetSampleCnt,
                               budgeted,
                               isProtected,
                               colorType,
                               tempColorType,
                               tmpTexels.get(),
                               numMipLevels,
                               label);
}

sk_sp<GrTexture> GrResourceProvider::getExactScratch(SkISize dimensions,
                                                     const GrBackendFormat& format,
                                                     GrTextureType textureType,
                                                     GrRenderable renderable,
                                                     int renderTargetSampleCnt,
                                                     skgpu::Budgeted budgeted,
                                                     skgpu::Mipmapped mipmapped,
                                                     GrProtected isProtected,
                                                     std::string_view label) {
    sk_sp<GrTexture> tex(this->findAndRefScratchTexture(dimensions,
                                                        format,
                                                        textureType,
                                                        renderable,
                                                        renderTargetSampleCnt,
                                                        mipmapped,
                                                        isProtected,
                                                        label));
    if (tex && skgpu::Budgeted::kNo == budgeted) {
        tex->resourcePriv().makeUnbudgeted();
    }
    return tex;
}

sk_sp<GrTexture> GrResourceProvider::createTexture(SkISize dimensions,
                                                   const GrBackendFormat& format,
                                                   GrTextureType textureType,
                                                   GrColorType colorType,
                                                   GrRenderable renderable,
                                                   int renderTargetSampleCnt,
                                                   skgpu::Budgeted budgeted,
                                                   SkBackingFit fit,
                                                   GrProtected isProtected,
                                                   const GrMipLevel& mipLevel,
                                                   std::string_view label) {
    RP_ASSERT_SINGLE_OWNER
    if (!mipLevel.fPixels) {
        return nullptr;
    }
    if (SkBackingFit::kApprox == fit) {
        if (this->isAbandoned()) {
            return nullptr;
        }
        if (!fCaps->validateSurfaceParams(dimensions,
                                          format,
                                          renderable,
                                          renderTargetSampleCnt,
                                          skgpu::Mipmapped::kNo,
                                          textureType)) {
            return nullptr;
        }
        auto tex = this->createApproxTexture(dimensions,
                                             format,
                                             textureType,
                                             renderable,
                                             renderTargetSampleCnt,
                                             isProtected,
                                             label);
        if (!tex) {
            return nullptr;
        }
        return this->writePixels(std::move(tex), colorType, dimensions, &mipLevel, 1);
    } else {
        return this->createTexture(dimensions,
                                   format,
                                   textureType,
                                   colorType,
                                   renderable,
                                   renderTargetSampleCnt,
                                   budgeted,
                                   skgpu::Mipmapped::kNo,
                                   isProtected,
                                   &mipLevel,
                                   label);
    }
}

sk_sp<GrTexture> GrResourceProvider::createCompressedTexture(SkISize dimensions,
                                                             const GrBackendFormat& format,
                                                             skgpu::Budgeted budgeted,
                                                             skgpu::Mipmapped mipmapped,
                                                             GrProtected isProtected,
                                                             SkData* data,
                                                             std::string_view) {
    RP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    return fGpu->createCompressedTexture(
            dimensions, format, budgeted, mipmapped, isProtected, data->data(), data->size());
}

sk_sp<GrTexture> GrResourceProvider::createTexture(SkISize dimensions,
                                                   const GrBackendFormat& format,
                                                   GrTextureType textureType,
                                                   GrRenderable renderable,
                                                   int renderTargetSampleCnt,
                                                   skgpu::Mipmapped mipmapped,
                                                   skgpu::Budgeted budgeted,
                                                   GrProtected isProtected,
                                                   std::string_view label) {
    RP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    if (!fCaps->validateSurfaceParams(
                dimensions, format, renderable, renderTargetSampleCnt, mipmapped, textureType)) {
        return nullptr;
    }
    SkASSERT(!this->caps()->isFormatCompressed(format));
    sk_sp<GrTexture> tex = this->getExactScratch(dimensions,
                                                 format,
                                                 textureType,
                                                 renderable,
                                                 renderTargetSampleCnt,
                                                 budgeted,
                                                 mipmapped,
                                                 isProtected,
                                                 label);
    if (tex) {
        return tex;
    }
    return fGpu->createTexture(dimensions,
                               format,
                               textureType,
                               renderable,
                               renderTargetSampleCnt,
                               mipmapped,
                               budgeted,
                               isProtected,
                               label);
}

sk_sp<GrTexture> GrResourceProvider::createApproxTexture(SkISize dimensions,
                                                         const GrBackendFormat& format,
                                                         GrTextureType textureType,
                                                         GrRenderable renderable,
                                                         int renderTargetSampleCnt,
                                                         GrProtected isProtected,
                                                         std::string_view label) {
    RP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    SkASSERT(!this->caps()->isFormatCompressed(format));
    if (!fCaps->validateSurfaceParams(dimensions,
                                      format,
                                      renderable,
                                      renderTargetSampleCnt,
                                      skgpu::Mipmapped::kNo,
                                      textureType)) {
        return nullptr;
    }
    auto copyDimensions = skgpu::GetApproxSize(dimensions);
    if (auto tex = this->findAndRefScratchTexture(copyDimensions,
                                                  format,
                                                  textureType,
                                                  renderable,
                                                  renderTargetSampleCnt,
                                                  skgpu::Mipmapped::kNo,
                                                  isProtected,
                                                  label)) {
        return tex;
    }
    return fGpu->createTexture(copyDimensions,
                               format,
                               textureType,
                               renderable,
                               renderTargetSampleCnt,
                               skgpu::Mipmapped::kNo,
                               skgpu::Budgeted::kYes,
                               isProtected,
                               label);
}

sk_sp<GrTexture> GrResourceProvider::findAndRefScratchTexture(const skgpu::ScratchKey& key,
                                                              std::string_view label) {
    RP_ASSERT_SINGLE_OWNER
    SkASSERT(!this->isAbandoned());
    SkASSERT(key.isValid());
    if (GrGpuResource* resource = fCache->findAndRefScratchResource(key)) {
        fGpu->stats()->incNumScratchTexturesReused();
        GrSurface* surface = static_cast<GrSurface*>(resource);
        resource->setLabel(label);
        return sk_sp<GrTexture>(surface->asTexture());
    }
    return nullptr;
}

sk_sp<GrTexture> GrResourceProvider::findAndRefScratchTexture(SkISize dimensions,
                                                              const GrBackendFormat& format,
                                                              GrTextureType textureType,
                                                              GrRenderable renderable,
                                                              int renderTargetSampleCnt,
                                                              skgpu::Mipmapped mipmapped,
                                                              GrProtected isProtected,
                                                              std::string_view label) {
    RP_ASSERT_SINGLE_OWNER
    SkASSERT(!this->isAbandoned());
    SkASSERT(!this->caps()->isFormatCompressed(format));
    SkASSERT(fCaps->validateSurfaceParams(dimensions,
                                          format,
                                          renderable,
                                          renderTargetSampleCnt,
                                          skgpu::Mipmapped::kNo,
                                          textureType));

    if (fGpu->caps()->reuseScratchTextures() || renderable == GrRenderable::kYes) {
        skgpu::ScratchKey key;
        GrTexture::ComputeScratchKey(*this->caps(),
                                     format,
                                     dimensions,
                                     renderable,
                                     renderTargetSampleCnt,
                                     mipmapped,
                                     isProtected,
                                     &key);
        return this->findAndRefScratchTexture(key, label);
    }
    return nullptr;
}

sk_sp<GrTexture> GrResourceProvider::wrapBackendTexture(const GrBackendTexture& tex,
                                                        GrWrapOwnership ownership,
                                                        GrWrapCacheable cacheable,
                                                        GrIOType ioType) {
    RP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    return fGpu->wrapBackendTexture(tex, ownership, cacheable, ioType);
}

sk_sp<GrTexture> GrResourceProvider::wrapCompressedBackendTexture(const GrBackendTexture& tex,
                                                                  GrWrapOwnership ownership,
                                                                  GrWrapCacheable cacheable) {
    RP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    return fGpu->wrapCompressedBackendTexture(tex, ownership, cacheable);
}

sk_sp<GrTexture> GrResourceProvider::wrapRenderableBackendTexture(const GrBackendTexture& tex,
                                                                  int sampleCnt,
                                                                  GrWrapOwnership ownership,
                                                                  GrWrapCacheable cacheable) {
    RP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned()) {
        return nullptr;
    }
    return fGpu->wrapRenderableBackendTexture(tex, sampleCnt, ownership, cacheable);
}

sk_sp<GrRenderTarget> GrResourceProvider::wrapBackendRenderTarget(
        const GrBackendRenderTarget& backendRT) {
    RP_ASSERT_SINGLE_OWNER
    return this->isAbandoned() ? nullptr : fGpu->wrapBackendRenderTarget(backendRT);
}

sk_sp<GrRenderTarget> GrResourceProvider::wrapVulkanSecondaryCBAsRenderTarget(
        const SkImageInfo& imageInfo, const GrVkDrawableInfo& vkInfo) {
    RP_ASSERT_SINGLE_OWNER
    return this->isAbandoned() ? nullptr
                               : fGpu->wrapVulkanSecondaryCBAsRenderTarget(imageInfo, vkInfo);
}

void GrResourceProvider::assignUniqueKeyToResource(const skgpu::UniqueKey& key,
                                                   GrGpuResource* resource) {
    RP_ASSERT_SINGLE_OWNER
    if (this->isAbandoned() || !resource) {
        return;
    }
    resource->resourcePriv().setUniqueKey(key);
}

sk_sp<GrGpuResource> GrResourceProvider::findResourceByUniqueKey(const skgpu::UniqueKey& key) {
    RP_ASSERT_SINGLE_OWNER
    return this->isAbandoned() ? nullptr
                               : sk_sp<GrGpuResource>(fCache->findAndRefUniqueResource(key));
}

sk_sp<const GrGpuBuffer> GrResourceProvider::findOrMakeStaticBuffer(GrGpuBufferType intendedType,
                                                                    size_t size,
                                                                    const void* staticData,
                                                                    const skgpu::UniqueKey& key) {
    if (auto buffer = this->findByUniqueKey<GrGpuBuffer>(key)) {
        return buffer;
    }
    auto buffer = this->createBuffer(staticData, size, intendedType, kStatic_GrAccessPattern);
    if (!buffer) {
        return nullptr;
    }
    SkASSERT(buffer->size() == size);
    SkASSERT(!buffer->resourcePriv().getScratchKey().isValid());
    buffer->resourcePriv().setUniqueKey(key);
    return buffer;
}

sk_sp<const GrGpuBuffer> GrResourceProvider::findOrMakeStaticBuffer(
        GrGpuBufferType intendedType,
        size_t size,
        const skgpu::UniqueKey& uniqueKey,
        InitializeBufferFn initializeBufferFn) {
    if (auto buffer = this->findByUniqueKey<GrGpuBuffer>(uniqueKey)) {
        return buffer;
    }
    auto buffer = this->createBuffer(size, intendedType, kStatic_GrAccessPattern, ZeroInit::kNo);
    if (!buffer) {
        return nullptr;
    }
    SkASSERT(buffer->size() == size);
    SkASSERT(!buffer->resourcePriv().getScratchKey().isValid());

    skgpu::VertexWriter vertexWriter = {buffer->map(), size};
    AutoTMalloc<char> stagingBuffer;
    if (!vertexWriter) {
        SkASSERT(!buffer->isMapped());
        vertexWriter = skgpu::VertexWriter{stagingBuffer.reset(size), size};
    }
    initializeBufferFn(std::move(vertexWriter), size);
    if (buffer->isMapped()) {
        buffer->unmap();
    } else {
        if (!buffer->updateData(stagingBuffer, /*offset=*/0, size, /*preserve=*/false)) {
            return nullptr;
        }
    }
    buffer->resourcePriv().setUniqueKey(uniqueKey);
    return buffer;
}

sk_sp<const GrGpuBuffer> GrResourceProvider::createPatternedIndexBuffer(
        const uint16_t* pattern,
        int patternSize,
        int reps,
        int vertCount,
        const skgpu::UniqueKey* key) {
    size_t bufferSize = static_cast<size_t>(patternSize) * reps * sizeof(uint16_t);
    sk_sp<GrGpuBuffer> buffer = this->createBuffer(
            bufferSize, GrGpuBufferType::kIndex, kStatic_GrAccessPattern, ZeroInit::kNo);
    if (!buffer) {
        return nullptr;
    }
    uint16_t* data = static_cast<uint16_t*>(buffer->map());
    AutoTArray<uint16_t> temp;
    if (!data) {
        temp.reset(reps * patternSize);
        data = temp.get();
    }
    skia_rs_ganesh_rp_fill_patterned_indices(
            pattern, static_cast<size_t>(patternSize), static_cast<size_t>(reps),
            static_cast<size_t>(vertCount), data);
    if (temp.get()) {
        if (!buffer->updateData(data, /*offset=*/0, bufferSize, /*preserve=*/false)) {
            return nullptr;
        }
    } else {
        buffer->unmap();
    }
    if (key) {
        SkASSERT(key->isValid());
        this->assignUniqueKeyToResource(*key, buffer.get());
    }
    return buffer;
}

sk_sp<const GrGpuBuffer> GrResourceProvider::createNonAAQuadIndexBuffer() {
    int32_t maxQuads = 0, verts = 0, indices = 0;
    const uint16_t* pat = skia_rs_ganesh_rp_quad_constants(false, &maxQuads, &verts, &indices);
    return this->createPatternedIndexBuffer(pat, indices, maxQuads, verts, nullptr);
}

int GrResourceProvider::MaxNumNonAAQuads() {
    int32_t v = 0;
    skia_rs_ganesh_rp_quad_constants(false, &v, nullptr, nullptr);
    return v;
}
int GrResourceProvider::NumVertsPerNonAAQuad() {
    int32_t v = 0;
    skia_rs_ganesh_rp_quad_constants(false, nullptr, &v, nullptr);
    return v;
}
int GrResourceProvider::NumIndicesPerNonAAQuad() {
    int32_t v = 0;
    skia_rs_ganesh_rp_quad_constants(false, nullptr, nullptr, &v);
    return v;
}

sk_sp<const GrGpuBuffer> GrResourceProvider::createAAQuadIndexBuffer() {
    int32_t maxQuads = 0, verts = 0, indices = 0;
    const uint16_t* pat = skia_rs_ganesh_rp_quad_constants(true, &maxQuads, &verts, &indices);
    return this->createPatternedIndexBuffer(pat, indices, maxQuads, verts, nullptr);
}

int GrResourceProvider::MaxNumAAQuads() {
    int32_t v = 0;
    skia_rs_ganesh_rp_quad_constants(true, &v, nullptr, nullptr);
    return v;
}
int GrResourceProvider::NumVertsPerAAQuad() {
    int32_t v = 0;
    skia_rs_ganesh_rp_quad_constants(true, nullptr, &v, nullptr);
    return v;
}
int GrResourceProvider::NumIndicesPerAAQuad() {
    int32_t v = 0;
    skia_rs_ganesh_rp_quad_constants(true, nullptr, nullptr, &v);
    return v;
}

sk_sp<GrGpuBuffer> GrResourceProvider::createBuffer(size_t size,
                                                    GrGpuBufferType intendedType,
                                                    GrAccessPattern accessPattern,
                                                    ZeroInit zeroInit) {
    if (this->isAbandoned()) {
        return nullptr;
    }
    if (kDynamic_GrAccessPattern != accessPattern) {
        if (this->caps()->buffersAreInitiallyZero()) {
            zeroInit = ZeroInit::kNo;
        }
        sk_sp<GrGpuBuffer> buffer = this->gpu()->createBuffer(size, intendedType, accessPattern);
        if (buffer && zeroInit == ZeroInit::kYes && !buffer->clearToZero()) {
            return nullptr;
        }
        return buffer;
    }

    size_t allocSize = skia_rs_ganesh_rp_dynamic_buffer_size(
            size, intendedType == GrGpuBufferType::kUniform);

    skgpu::ScratchKey key;
    GrGpuBuffer::ComputeScratchKeyForDynamicBuffer(allocSize, intendedType, &key);
    auto buffer = sk_sp<GrGpuBuffer>(
            static_cast<GrGpuBuffer*>(this->cache()->findAndRefScratchResource(key)));
    if (!buffer) {
        if (this->caps()->buffersAreInitiallyZero()) {
            zeroInit = ZeroInit::kNo;
        }
        buffer = this->gpu()->createBuffer(allocSize, intendedType, kDynamic_GrAccessPattern);
    }
    if (buffer && zeroInit == ZeroInit::kYes && !buffer->clearToZero()) {
        return nullptr;
    }
    return buffer;
}

sk_sp<GrGpuBuffer> GrResourceProvider::createBuffer(const void* data,
                                                    size_t size,
                                                    GrGpuBufferType type,
                                                    GrAccessPattern pattern) {
    SkASSERT(data);
    auto buffer = this->createBuffer(size, type, pattern, ZeroInit::kNo);
    if (!buffer) {
        return nullptr;
    }
    if (!buffer->updateData(data, /*offset=*/0, size, /*preserve=*/false)) {
        return nullptr;
    }
    return buffer;
}

static int num_stencil_samples_rs(const GrRenderTarget* rt,
                                  bool useMSAASurface,
                                  const GrCaps& caps) {
    int internalCount = (rt->numSamples() == 1 && useMSAASurface)
                                ? caps.internalMultisampleCount(rt->backendFormat())
                                : 0;
    return skia_rs_ganesh_rp_num_stencil_samples(rt->numSamples(), useMSAASurface, internalCount);
}

bool GrResourceProvider::attachStencilAttachment(GrRenderTarget* rt, bool useMSAASurface) {
    SkASSERT(rt);
    SkASSERT(!this->caps()->avoidStencilBuffers());

    GrAttachment* stencil = rt->getStencilAttachment(useMSAASurface);
    if (stencil) {
        SkASSERT(stencil->numSamples() == num_stencil_samples_rs(rt, useMSAASurface, *this->caps()));
        return true;
    }
    if (!rt->wasDestroyed() && rt->canAttemptStencilAttachment(useMSAASurface)) {
        skgpu::UniqueKey sbKey;
        GrBackendFormat stencilFormat = this->gpu()->getPreferredStencilFormat(rt->backendFormat());
        if (!stencilFormat.isValid()) {
            return false;
        }
        GrProtected isProtected = rt->isProtected() ? GrProtected::kYes : GrProtected::kNo;
        int numStencilSamples = num_stencil_samples_rs(rt, useMSAASurface, *this->caps());
        GrAttachment::ComputeSharedAttachmentUniqueKey(*this->caps(),
                                                       stencilFormat,
                                                       rt->dimensions(),
                                                       GrAttachment::UsageFlags::kStencilAttachment,
                                                       numStencilSamples,
                                                       skgpu::Mipmapped::kNo,
                                                       isProtected,
                                                       GrMemoryless::kNo,
                                                       &sbKey);
        auto keyedStencil = this->findByUniqueKey<GrAttachment>(sbKey);
        if (!keyedStencil) {
            keyedStencil = this->gpu()->makeStencilAttachment(
                    rt->backendFormat(), rt->dimensions(), numStencilSamples);
            if (!keyedStencil) {
                return false;
            }
            this->assignUniqueKeyToResource(sbKey, keyedStencil.get());
        }
        rt->attachStencilAttachment(std::move(keyedStencil), useMSAASurface);
    }
    stencil = rt->getStencilAttachment(useMSAASurface);
    SkASSERT(!stencil ||
             stencil->numSamples() == num_stencil_samples_rs(rt, useMSAASurface, *this->caps()));
    return stencil != nullptr;
}

sk_sp<GrAttachment> GrResourceProvider::getDiscardableMSAAAttachment(SkISize dimensions,
                                                                     const GrBackendFormat& format,
                                                                     int sampleCnt,
                                                                     GrProtected isProtected,
                                                                     GrMemoryless memoryless) {
    RP_ASSERT_SINGLE_OWNER
    SkASSERT(sampleCnt > 1);
    if (this->isAbandoned()) {
        return nullptr;
    }
    if (!fCaps->validateSurfaceParams(dimensions,
                                      format,
                                      GrRenderable::kYes,
                                      sampleCnt,
                                      skgpu::Mipmapped::kNo,
                                      GrTextureType::kNone)) {
        return nullptr;
    }
    skgpu::UniqueKey key;
    GrAttachment::ComputeSharedAttachmentUniqueKey(*this->caps(),
                                                   format,
                                                   dimensions,
                                                   GrAttachment::UsageFlags::kColorAttachment,
                                                   sampleCnt,
                                                   skgpu::Mipmapped::kNo,
                                                   isProtected,
                                                   memoryless,
                                                   &key);
    auto msaaAttachment = this->findByUniqueKey<GrAttachment>(key);
    if (msaaAttachment) {
        return msaaAttachment;
    }
    msaaAttachment =
            this->makeMSAAAttachment(dimensions, format, sampleCnt, isProtected, memoryless);
    if (msaaAttachment) {
        this->assignUniqueKeyToResource(key, msaaAttachment.get());
    }
    return msaaAttachment;
}

sk_sp<GrAttachment> GrResourceProvider::makeMSAAAttachment(SkISize dimensions,
                                                           const GrBackendFormat& format,
                                                           int sampleCnt,
                                                           GrProtected isProtected,
                                                           GrMemoryless memoryless) {
    RP_ASSERT_SINGLE_OWNER
    SkASSERT(sampleCnt > 1);
    if (this->isAbandoned()) {
        return nullptr;
    }
    if (!fCaps->validateSurfaceParams(dimensions,
                                      format,
                                      GrRenderable::kYes,
                                      sampleCnt,
                                      skgpu::Mipmapped::kNo,
                                      GrTextureType::kNone)) {
        return nullptr;
    }
    auto scratch = this->refScratchMSAAAttachment(
            dimensions, format, sampleCnt, isProtected, memoryless, "MakeMSAAAttachment");
    if (scratch) {
        return scratch;
    }
    return fGpu->makeMSAAAttachment(dimensions, format, sampleCnt, isProtected, memoryless);
}

sk_sp<GrAttachment> GrResourceProvider::refScratchMSAAAttachment(SkISize dimensions,
                                                                 const GrBackendFormat& format,
                                                                 int sampleCnt,
                                                                 GrProtected isProtected,
                                                                 GrMemoryless memoryless,
                                                                 std::string_view label) {
    RP_ASSERT_SINGLE_OWNER
    SkASSERT(!this->isAbandoned());
    SkASSERT(!this->caps()->isFormatCompressed(format));
    SkASSERT(fCaps->validateSurfaceParams(dimensions,
                                          format,
                                          GrRenderable::kYes,
                                          sampleCnt,
                                          skgpu::Mipmapped::kNo,
                                          GrTextureType::kNone));
    skgpu::ScratchKey key;
    GrAttachment::ComputeScratchKey(*this->caps(),
                                    format,
                                    dimensions,
                                    GrAttachment::UsageFlags::kColorAttachment,
                                    sampleCnt,
                                    skgpu::Mipmapped::kNo,
                                    isProtected,
                                    memoryless,
                                    &key);
    GrGpuResource* resource = fCache->findAndRefScratchResource(key);
    if (resource) {
        fGpu->stats()->incNumScratchMSAAAttachmentsReused();
        GrAttachment* attachment = static_cast<GrAttachment*>(resource);
        resource->setLabel(label);
        return sk_sp<GrAttachment>(attachment);
    }
    return nullptr;
}

std::unique_ptr<GrSemaphore> GrResourceProvider::makeSemaphore(bool isOwned) {
    return this->isAbandoned() ? nullptr : fGpu->makeSemaphore(isOwned);
}

std::unique_ptr<GrSemaphore> GrResourceProvider::wrapBackendSemaphore(
        const GrBackendSemaphore& semaphore,
        GrSemaphoreWrapType wrapType,
        GrWrapOwnership ownership) {
    RP_ASSERT_SINGLE_OWNER
    return this->isAbandoned() ? nullptr
                               : fGpu->wrapBackendSemaphore(semaphore, wrapType, ownership);
}

GrColorType GrResourceProvider::prepareLevels(const GrBackendFormat& format,
                                              GrColorType colorType,
                                              SkISize baseSize,
                                              const GrMipLevel texels[],
                                              int mipLevelCount,
                                              TempLevels* tempLevels,
                                              TempLevelDatas* tempLevelDatas) const {
    SkASSERT(mipLevelCount && texels && texels[0].fPixels);
    auto allowedColorType =
            this->caps()->supportedWritePixelsColorType(colorType, format, colorType).fColorType;
    if (allowedColorType == GrColorType::kUnknown) {
        return GrColorType::kUnknown;
    }
    bool rowBytesSupport = this->caps()->writePixelsRowBytesSupport();
    tempLevels->reset(mipLevelCount);
    tempLevelDatas->reset(mipLevelCount);
    auto size = baseSize;
    size_t origBpp = GrColorTypeBytesPerPixel(colorType);
    size_t allowedBpp = GrColorTypeBytesPerPixel(allowedColorType);

    for (int i = 0; i < mipLevelCount; ++i) {
        size_t actualRB = 0, tempRB = 0, tempBytes = 0;
        uint8_t plan = skia_rs_ganesh_rp_plan_prepare_level(texels[i].fPixels != nullptr,
                                                            size.width(),
                                                            size.height(),
                                                            rowBytesSupport,
                                                            static_cast<int32_t>(colorType),
                                                            origBpp,
                                                            static_cast<int32_t>(allowedColorType),
                                                            allowedBpp,
                                                            texels[i].fRowBytes,
                                                            &actualRB,
                                                            &tempRB,
                                                            &tempBytes);
        if (plan == 0) {
            (*tempLevels)[i].fPixels = nullptr;
            (*tempLevels)[i].fRowBytes = 0;
        } else if (plan == 1) {
            return GrColorType::kUnknown;
        } else if (plan == 2) {
            (*tempLevels)[i].fRowBytes = actualRB;
            (*tempLevels)[i].fPixels = texels[i].fPixels;
        } else {
            (*tempLevelDatas)[i].reset(new char[tempBytes]);
            (*tempLevels)[i].fPixels = (*tempLevelDatas)[i].get();
            (*tempLevels)[i].fRowBytes = tempRB;
            GrImageInfo srcInfo(colorType, kUnpremul_SkAlphaType, nullptr, size);
            GrImageInfo dstInfo(allowedColorType, kUnpremul_SkAlphaType, nullptr, size);
            if (!GrConvertPixels(GrPixmap(dstInfo, (*tempLevelDatas)[i].get(), tempRB),
                                 GrCPixmap(srcInfo, texels[i].fPixels, actualRB))) {
                return GrColorType::kUnknown;
            }
        }
        size = {std::max(size.fWidth / 2, 1), std::max(size.fHeight / 2, 1)};
    }
    return allowedColorType;
}

sk_sp<GrTexture> GrResourceProvider::writePixels(sk_sp<GrTexture> texture,
                                                 GrColorType colorType,
                                                 SkISize baseSize,
                                                 const GrMipLevel texels[],
                                                 int mipLevelCount) const {
    SkASSERT(!this->isAbandoned());
    SkASSERT(texture);
    SkASSERT(colorType != GrColorType::kUnknown);
    SkASSERT(mipLevelCount && texels && texels[0].fPixels);

    AutoSTArray<14, GrMipLevel> tmpTexels;
    AutoSTArray<14, std::unique_ptr<char[]>> tmpDatas;
    auto tempColorType = this->prepareLevels(
            texture->backendFormat(), colorType, baseSize, texels, mipLevelCount, &tmpTexels,
            &tmpDatas);
    if (tempColorType == GrColorType::kUnknown) {
        return nullptr;
    }
    if (!fGpu->writePixels(texture.get(),
                           SkIRect::MakeSize(baseSize),
                           colorType,
                           tempColorType,
                           tmpTexels.get(),
                           mipLevelCount)) {
        return nullptr;
    }
    return texture;
}
