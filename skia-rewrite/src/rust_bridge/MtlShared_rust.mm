/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin Objective-C++ bridge for `skia-rs-mtl-shared` shared Metal targets (`:gpu_shared`):
// - `src/gpu/mtl/MtlMemoryAllocatorImpl.mm`
// - `src/gpu/mtl/MtlUtils.mm`
// Shared by BOTH Ganesh Metal and Graphite Metal.

#include "src/gpu/mtl/MtlMemoryAllocatorImpl.h"
#include "src/gpu/mtl/MtlUtilsPriv.h"

#include "include/gpu/ShaderErrorHandler.h"
#include "include/private/SkMutex.h"
#include "src/core/SkImageInfoPriv.h"
#include "src/rust_bridge/gen/skia_rs_mtl_shared.h"
#include "src/sksl/SkSLCompiler.h"
#include "src/sksl/SkSLProgramSettings.h"
#include "src/utils/SkShaderUtils.h"

namespace {

#ifdef SK_BUILD_FOR_MAC
constexpr bool kMtlSharedIsMacBuild = true;
#else
constexpr bool kMtlSharedIsMacBuild = false;
#endif

static_assert(static_cast<uint32_t>(SkTextureCompressionType::kNone) == 0);
static_assert(static_cast<uint32_t>(SkTextureCompressionType::kETC2_RGB8_UNORM) == 1);
static_assert(static_cast<uint32_t>(SkTextureCompressionType::kBC1_RGB8_UNORM) == 2);
static_assert(static_cast<uint32_t>(SkTextureCompressionType::kBC1_RGBA8_UNORM) == 3);
static_assert(kRed_SkColorChannelFlag == 1u);
static_assert(kGreen_SkColorChannelFlag == 2u);
static_assert(kBlue_SkColorChannelFlag == 4u);
static_assert(kAlpha_SkColorChannelFlag == 8u);
static_assert(MTLPixelFormatInvalid == 0);
static_assert(MTLPixelFormatA8Unorm == 1);
static_assert(MTLPixelFormatR8Unorm == 10);
static_assert(MTLPixelFormatRGBA8Unorm == 70);
static_assert(MTLPixelFormatBGRA8Unorm == 80);
static_assert(MTLPixelFormatStencil8 == 253);

struct GlobalMtlAllocatorHolder {
    SkMutex mutex;
    MtlSharedMemoryAllocator* state = nullptr;

    MtlSharedMemoryAllocator* getLocked() {
        if (!state) {
            state = skia_rs_mtl_shared_allocator_create();
        }
        return state;
    }
};

GlobalMtlAllocatorHolder& global_mtl_allocator() {
    static GlobalMtlAllocatorHolder* holder = new GlobalMtlAllocatorHolder();
    return *holder;
}

class RustTrackedMtlAlloc final : public skgpu::MtlMemoryAllocatorImpl::Alloc {
public:
    explicit RustTrackedMtlAlloc(uint64_t allocId) : fAllocId(allocId) {}

    ~RustTrackedMtlAlloc() override {
        if (fAllocId != 0) {
            auto& holder = global_mtl_allocator();
            SkAutoMutexExclusive lock(holder.mutex);
            if (holder.state) {
                skia_rs_mtl_shared_allocator_free_alloc(holder.state, fAllocId);
            }
        }
    }

private:
    uint64_t fAllocId;
};

}  // namespace

namespace skgpu {

// ============================================================================
// 1. MtlMemoryAllocatorImpl (`src/gpu/mtl/MtlMemoryAllocatorImpl.mm`)
// ============================================================================

sk_sp<MtlMemoryAllocator> MtlMemoryAllocatorImpl::Make(id<MTLDevice> device) {
    return sk_sp<MtlMemoryAllocator>(new MtlMemoryAllocatorImpl(device));
}

id<MTLBuffer> MtlMemoryAllocatorImpl::newBufferWithLength(NSUInteger length,
                                                          MTLResourceOptions options,
                                                          sk_sp<MtlAlloc>* allocation) {
    MtlSharedAllocPlan plan;
    {
        auto& holder = global_mtl_allocator();
        SkAutoMutexExclusive lock(holder.mutex);
        plan = skia_rs_mtl_shared_allocator_plan_buffer(
                holder.getLocked(), static_cast<size_t>(length), static_cast<uint64_t>(options));
    }
    allocation->reset(new RustTrackedMtlAlloc(plan.alloc_id));
    return [fDevice newBufferWithLength:length options:options];
}

id<MTLTexture> MtlMemoryAllocatorImpl::newTextureWithDescriptor(MTLTextureDescriptor* texDesc,
                                                                sk_sp<MtlAlloc>* allocation) {
    MtlSharedTextureAllocReq req = {};
    req.width = static_cast<uint32_t>(texDesc.width);
    req.height = static_cast<uint32_t>(texDesc.height);
    req.depth = static_cast<uint32_t>(texDesc.depth);
    req.mip_level_count = static_cast<uint32_t>(texDesc.mipmapLevelCount);
    req.sample_count = static_cast<uint32_t>(texDesc.sampleCount);
    req.array_length = static_cast<uint32_t>(texDesc.arrayLength);
    req.pixel_format = static_cast<uint32_t>(texDesc.pixelFormat);
    if (@available(macOS 10.11, iOS 9.0, tvOS 9.0, *)) {
        req.usage = static_cast<uint32_t>(texDesc.usage);
        req.storage_mode = static_cast<uint32_t>(texDesc.storageMode);
    }

    MtlSharedAllocPlan plan;
    {
        auto& holder = global_mtl_allocator();
        SkAutoMutexExclusive lock(holder.mutex);
        plan = skia_rs_mtl_shared_allocator_plan_texture(
                holder.getLocked(), &req, kMtlSharedIsMacBuild);
    }
    allocation->reset(new RustTrackedMtlAlloc(plan.alloc_id));
    return [fDevice newTextureWithDescriptor:texDesc];
}

// ============================================================================
// 2. MtlUtils (`src/gpu/mtl/MtlUtils.mm`)
// ============================================================================

bool MtlFormatIsCompressed(MTLPixelFormat mtlFormat) {
    return skia_rs_mtl_shared_format_is_compressed(static_cast<uint32_t>(mtlFormat),
                                                   kMtlSharedIsMacBuild);
}

const char* MtlFormatToString(MTLPixelFormat mtlFormat) {
    return skia_rs_mtl_shared_format_to_string(static_cast<uint32_t>(mtlFormat),
                                               kMtlSharedIsMacBuild);
}

uint32_t MtlFormatChannels(MTLPixelFormat mtlFormat) {
    return skia_rs_mtl_shared_format_channels(static_cast<uint32_t>(mtlFormat),
                                              kMtlSharedIsMacBuild);
}

size_t MtlFormatBytesPerBlock(MTLPixelFormat mtlFormat) {
    return skia_rs_mtl_shared_format_bytes_per_block(static_cast<uint32_t>(mtlFormat),
                                                     kMtlSharedIsMacBuild);
}

SkTextureCompressionType MtlFormatToCompressionType(MTLPixelFormat mtlFormat) {
    return static_cast<SkTextureCompressionType>(skia_rs_mtl_shared_format_to_compression_type(
            static_cast<uint32_t>(mtlFormat), kMtlSharedIsMacBuild));
}

}  // namespace skgpu
