/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge shim for Phase 4B Module P4.18 (`skia-rs-graphite-geom`),
// covering:
//   - src/gpu/graphite/layout/StorageContext.cpp
//   - src/gpu/graphite/layout/UniformManager.cpp

#include "src/gpu/graphite/layout/StorageContext.h"
#include "src/gpu/graphite/layout/UniformManager.h"

#include "include/private/SkAlign.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureProxyView.h"
#include "src/gpu/graphite/buffer/BufferManager.h"
#include "src/gpu/graphite/draw/DrawContext.h"
#include "src/gpu/graphite/layout/PipelineData.h"
#include "src/gpu/graphite/task/UploadTask.h"
#include "src/shaders/gradients/SkGradientBaseShader.h"

#include <algorithm>
#include <cstdint>
#include <cstring>

static_assert(sizeof(int32_t) == 4);
static_assert(sizeof(float) == 4);
static_assert(sizeof(SkHalf) == 2);

namespace {

struct RsUniformWritePlan {
    int32_t alignment;
    int32_t pre_padding;
    int32_t payload_bytes;
    int32_t total_append_bytes;
    int32_t vec_len;
    int32_t elem_count;
    int32_t dst_stride;
    int32_t dst_elem_bytes;
    int32_t src_stride;
    bool convert_to_half;
    int8_t flat_type;
    int32_t flat_count;
};

struct RsGradientAllocPlan {
    int32_t float_offset;
    int32_t float_count;
};

struct RsAppendVerticesPlan {
    bool valid;
    uint32_t pad_bytes;
    uint32_t required_bytes;
    size_t padded_stride;
    uint32_t return_offset;
};

struct RsFallbackTextureLayout {
    bool valid;
    int32_t width;
    int32_t height;
    int32_t row_bytes;
    size_t padded_bytes;
};

extern "C" {

// UniformOffsetCalculator & UniformManager
int32_t skia_rs_graphite_geom_uniform_advance_offset(uint8_t layout,
                                                     int32_t* offset,
                                                     int32_t* req_alignment,
                                                     int8_t sksl_type,
                                                     int32_t count);
int32_t skia_rs_graphite_geom_uniform_advance_struct(uint8_t layout,
                                                     int32_t* offset,
                                                     int32_t* req_alignment,
                                                     uint8_t sub_layout,
                                                     int32_t sub_offset,
                                                     int32_t sub_req_alignment,
                                                     int32_t count);
void skia_rs_graphite_geom_uniform_adjust_matrix_type(int8_t sksl_type,
                                                      int32_t count,
                                                      int8_t* out_type,
                                                      int32_t* out_count);
void skia_rs_graphite_geom_uniform_plan_write(uint8_t layout,
                                              int32_t cur_storage_size,
                                              int8_t sksl_type,
                                              int32_t count,
                                              RsUniformWritePlan* out_plan);
void skia_rs_graphite_geom_uniform_encode_write(const RsUniformWritePlan* plan,
                                                const uint8_t* src,
                                                uint8_t* dst);

// StorageContext
int32_t skia_rs_graphite_geom_storage_max_bytes(int32_t max_fallback_tex_size,
                                                bool storage_buffer_support,
                                                int32_t max_storage_buffer_bytes);
bool skia_rs_graphite_geom_storage_plan_gradient_alloc(int32_t num_stops,
                                                       int32_t current_float_len,
                                                       bool storage_buffer_support,
                                                       int32_t max_storage_bytes,
                                                       RsGradientAllocPlan* out_plan);
uint32_t skia_rs_graphite_geom_storage_record_alignment(uint32_t running_lcm,
                                                        size_t stride,
                                                        size_t align,
                                                        bool storage_buffer_support);
void skia_rs_graphite_geom_storage_plan_append_vertices(size_t cur_vertex_bytes,
                                                        size_t grad_data_size,
                                                        size_t max_storage_bytes,
                                                        bool storage_buffer_support,
                                                        uint32_t running_lcm,
                                                        size_t count,
                                                        size_t stride,
                                                        size_t align,
                                                        RsAppendVerticesPlan* out_plan);
void skia_rs_graphite_geom_storage_copy_padded_vertices(const uint8_t* src,
                                                        uint8_t* dst,
                                                        size_t count,
                                                        size_t stride,
                                                        size_t padded_stride);
size_t skia_rs_graphite_geom_storage_finalize_precached_size(size_t grad_bytes_len,
                                                             uint32_t running_lcm);
void skia_rs_graphite_geom_storage_fallback_texture_layout(size_t grad_size,
                                                           size_t vert_size,
                                                           size_t max_storage_bytes,
                                                           int32_t max_fallback_tex_size,
                                                           RsFallbackTextureLayout* out_layout);
void skia_rs_graphite_geom_storage_pack_fallback_texture(const uint8_t* grad_raw_bytes,
                                                         size_t grad_raw_len,
                                                         size_t grad_padded_size,
                                                         const uint8_t* vert_bytes,
                                                         size_t vert_len,
                                                         uint8_t* dst_padded,
                                                         size_t dst_len);

}  // extern "C"

}  // anonymous namespace

namespace skgpu::graphite {

static_assert(static_cast<uint8_t>(Layout::kInvalid) == 0);
static_assert(static_cast<uint8_t>(Layout::kStd140) == 1);
static_assert(static_cast<uint8_t>(Layout::kStd140_F16) == 2);
static_assert(static_cast<uint8_t>(Layout::kStd430) == 3);
static_assert(static_cast<uint8_t>(Layout::kStd430_F16) == 4);
static_assert(static_cast<uint8_t>(Layout::kMetal) == 5);

// ============================================================================
// 1. UniformOffsetCalculator
// ============================================================================

int UniformOffsetCalculator::advanceOffset(SkSLType type, int count) {
    SkASSERT(SkSLTypeCanBeUniformValue(type));
    return skia_rs_graphite_geom_uniform_advance_offset(static_cast<uint8_t>(fLayout),
                                                        &fOffset,
                                                        &fReqAlignment,
                                                        static_cast<int8_t>(type),
                                                        count);
}

int UniformOffsetCalculator::advanceStruct(const UniformOffsetCalculator& substruct, int count) {
    SkASSERT(substruct.fLayout == fLayout);
    return skia_rs_graphite_geom_uniform_advance_struct(static_cast<uint8_t>(fLayout),
                                                        &fOffset,
                                                        &fReqAlignment,
                                                        static_cast<uint8_t>(substruct.fLayout),
                                                        substruct.fOffset,
                                                        substruct.fReqAlignment,
                                                        count);
}

// ============================================================================
// 2. UniformManager
// ============================================================================

void UniformManager::resetWithNewLayout(Layout layout) {
    fStorage.clear();
    fLayout = layout;
    fReqAlignment = 1;
    fEndPaintAlignment = 1;
    fEndPaintOffset = 0;
    fNonShadingOffset = 0;
    fStructBaseAlignment = 0;
    fWrotePaintColor = false;

#ifdef SK_DEBUG
    fOffsetCalculator = UniformOffsetCalculator::ForTopLevel(layout);
    fMarkedOffsetCalculator = fOffsetCalculator;
    fSubstructCalculator = {};
    fExpectedUniforms = {};
    fExpectedUniformIndex = 0;
#endif
}

void UniformManager::rewindToMark() {
    fStorage.resize(fEndPaintOffset);
    fReqAlignment = fEndPaintAlignment;
    fNonShadingOffset = 0;
    SkDEBUGCODE(fOffsetCalculator = fMarkedOffsetCalculator);

    SkASSERT(fSubstructStartingOffset == -1);
    SkASSERT(fStructBaseAlignment == 0);
}

void UniformManager::write(const Uniform& u, const void* data) {
    SkASSERT(SkSLTypeCanBeUniformValue(u.type()));
    SkASSERT(!u.isPaintColor());

    RsUniformWritePlan plan{};
    skia_rs_graphite_geom_uniform_plan_write(static_cast<uint8_t>(fLayout),
                                             fStorage.size(),
                                             static_cast<int8_t>(u.type()),
                                             u.count(),
                                             &plan);

    SkASSERT(fStructBaseAlignment <= 0 || plan.alignment <= fStructBaseAlignment);

    char* dst = fStorage.push_back_n(plan.total_append_bytes);
    fReqAlignment = std::max(fReqAlignment, plan.alignment);

    SkDEBUGCODE(this->checkExpected(SK_UNSAFE_TODO(dst + plan.pre_padding),
                                    static_cast<SkSLType>(plan.flat_type),
                                    plan.flat_count));

    skia_rs_graphite_geom_uniform_encode_write(
            &plan, static_cast<const uint8_t*>(data), reinterpret_cast<uint8_t*>(dst));
}

#if defined(SK_DEBUG)

void UniformManager::checkBeginStruct(int baseAlignment) {
    SkASSERT(fExpectedUniformIndex == 0);
    SkASSERT(fSubstructCalculator.layout() != Layout::kInvalid);
    SkASSERT(fStructBaseAlignment <= 0);
    SkASSERT(!fExpectedUniforms.empty());

    auto structCalculator = UniformOffsetCalculator::ForStruct(fLayout);
    for (const Uniform& f : fExpectedUniforms) {
        structCalculator.advanceOffset(f.type(), f.count());
    }

    SkASSERT(baseAlignment == structCalculator.requiredAlignment());
    fSubstructStartingOffset = fOffsetCalculator.advanceStruct(structCalculator);
}

void UniformManager::checkEndStruct() {
    SkASSERT(fExpectedUniformIndex == (int)fExpectedUniforms.size());
    SkASSERT(fSubstructCalculator.layout() != Layout::kInvalid);
    SkASSERT(fStructBaseAlignment > 0);

    const int structSize = SkAlignTo(fSubstructCalculator.size(),
                                     fSubstructCalculator.requiredAlignment());
    SkASSERT(fStorage.size() == fSubstructStartingOffset + structSize);
    SkASSERT(fReqAlignment == fOffsetCalculator.requiredAlignment());
    SkASSERT(fReqAlignment >= fSubstructCalculator.requiredAlignment());

    fSubstructCalculator = {};
}

void UniformManager::checkExpected(const void* dst, SkSLType type, int count) {
    SkASSERT(fExpectedUniformIndex < SkTo<int>(fExpectedUniforms.size()));

    if (fSubstructCalculator.layout() != Layout::kInvalid) {
        SkASSERT(fStructBaseAlignment > 0);
    } else {
        SkASSERT(fStructBaseAlignment <= 0);
    }

    const Uniform& expected = fExpectedUniforms[fExpectedUniformIndex++];
    SkASSERT(SkSLTypeCanBeUniformValue(expected.type()));

    int8_t adjType = 0;
    int32_t adjCount = 0;
    skia_rs_graphite_geom_uniform_adjust_matrix_type(
            static_cast<int8_t>(expected.type()), expected.count(), &adjType, &adjCount);
    SkASSERT(static_cast<SkSLType>(adjType) == type && adjCount == count);

    if (dst) {
        int offset = static_cast<int>(reinterpret_cast<intptr_t>(dst) -
                                      reinterpret_cast<intptr_t>(fStorage.data()) -
                                      fNonShadingOffset);

        if (fSubstructCalculator.layout() == Layout::kInvalid) {
            SkASSERT(offset == fOffsetCalculator.advanceOffset(expected.type(), expected.count()));
            SkASSERT(fReqAlignment == fOffsetCalculator.requiredAlignment());
            SkASSERT(!(fWrotePaintColor && expected.isPaintColor()));
        } else {
            int relOffset = fSubstructCalculator.advanceOffset(expected.type(), expected.count());
            SkASSERT(offset == fSubstructStartingOffset + relOffset);
            SkASSERT(fReqAlignment >= fSubstructCalculator.requiredAlignment());
            SkASSERT(!expected.isPaintColor());
        }
    } else {
        SkASSERT(fWrotePaintColor);
        SkASSERT(fSubstructCalculator.layout() == Layout::kInvalid);
        SkASSERT(expected.isPaintColor());
    }
}

bool UniformManager::isReset() const {
    return fStorage.empty();
}

void UniformManager::setExpectedUniforms(SkSpan<const Uniform> expected, bool isSubstruct) {
    fExpectedUniforms = expected;
    fExpectedUniformIndex = 0;

    if (isSubstruct) {
        fSubstructCalculator = UniformOffsetCalculator::ForStruct(fLayout);
    } else {
        SkASSERT(fSubstructCalculator.layout() == Layout::kInvalid);
    }
}

void UniformManager::doneWithExpectedUniforms() {
    SkASSERT(fExpectedUniformIndex == static_cast<int>(fExpectedUniforms.size()));
    SkASSERT(fSubstructCalculator.layout() == Layout::kInvalid);
    fExpectedUniforms = {};
}

#endif  // SK_DEBUG

// ============================================================================
// 3. StorageContext
// ============================================================================

namespace {

sk_sp<TextureProxy> create_storage_fallback_proxy(Recorder* recorder, int width, int height) {
    const Caps* caps = recorder->priv().caps();
    TextureInfo info = caps->getDefaultReadableTextureInfo(
            StorageContext::kTextureFormat,
            recorder->priv().isProtected());

    return TextureProxy::Make(caps,
                              recorder->priv().resourceProvider(),
                              SkISize::Make(width, height),
                              info,
                              Budgeted::kYes,
                              "StorageFallbackTexture");
}

}  // anonymous namespace

StorageContext::StorageContext(const ResourceBindingRequirements& bindingReqs,
                               bool storageBufferSupport)
        : StorageContext(bindingReqs.fMaxFallbackTextureSize,
                         storageBufferSupport,
                         bindingReqs.fMaxStorageBufferBytes) {}

StorageContext::StorageContext(int maxFallbackTextureSize,
                               bool storageBufferSupport,
                               int maxStorageBufferBytes)
        : fRunningLCM(1)
        , fMaxFallbackTextureSize(maxFallbackTextureSize)
        , fMaxStorageBytes(skia_rs_graphite_geom_storage_max_bytes(maxFallbackTextureSize,
                                                                   storageBufferSupport,
                                                                   maxStorageBufferBytes))
        , fStorageBufferSupport(storageBufferSupport) {
    SkASSERT(fMaxFallbackTextureSize > 0);
    SkASSERT(fMaxStorageBytes > 0);
}

StorageContext::~StorageContext() {
    this->resetCache();
}

void StorageContext::GradientCache::reset() {
    fLocalGradientOffsetCache.foreach([](const SkGradientBaseShader* shader, int*) {
        shader->unref();
    });
    fLocalGradientOffsetCache.reset();
    fGradientData.clear();
    fGradientDataSize = 0;
}

void StorageContext::resetCache() {
    fGradientCache.reset();
    fVertexData.clear();
    fRunningLCM = 1;
    SkDEBUGCODE(fFinalized = false;)
}

std::pair<float*, int> StorageContext::allocateGradientData(int numStops,
                                                            const SkGradientBaseShader* shader) {
    SkASSERT(!fFinalized);
    if (numStops < 1 || numStops > GradientCache::kMaxGradientStops) {
        return {nullptr, -1};
    }

    int* existingLocalOffset = fGradientCache.fLocalGradientOffsetCache.find(shader);
    if (existingLocalOffset) {
        return {nullptr, *existingLocalOffset};
    }

    RsGradientAllocPlan plan{};
    if (!skia_rs_graphite_geom_storage_plan_gradient_alloc(numStops,
                                                           fGradientCache.fGradientData.size(),
                                                           fStorageBufferSupport,
                                                           fMaxStorageBytes,
                                                           &plan)) {
        return {nullptr, -1};
    }

    fGradientCache.fGradientData.resize(plan.float_offset + plan.float_count);
    float* dstData = SK_UNSAFE_TODO(fGradientCache.fGradientData.data() + plan.float_offset);
    SK_UNSAFE_TODO(memset(dstData, 0, static_cast<size_t>(plan.float_count) * sizeof(float)));

    shader->ref();
    fGradientCache.fLocalGradientOffsetCache.set(shader, plan.float_offset);
    fGradientCache.fGradientDataSize = fGradientCache.fGradientData.size_bytes();

    return {dstData, plan.float_offset};
}

void StorageContext::recordAlignment(size_t stride, size_t align) {
    SkASSERT(stride > 0 && align > 0);
    SkASSERT(!fFinalized);
    fRunningLCM = skia_rs_graphite_geom_storage_record_alignment(
            fRunningLCM, stride, align, fStorageBufferSupport);
}

uint32_t StorageContext::appendVertices(const void* data,
                                        size_t count,
                                        size_t stride,
                                        size_t align) {
    SkASSERT(data && count > 0 && stride > 0 && align > 0);

    RsAppendVerticesPlan plan{};
    skia_rs_graphite_geom_storage_plan_append_vertices(static_cast<size_t>(fVertexData.size()),
                                                       fGradientCache.fGradientDataSize,
                                                       static_cast<size_t>(fMaxStorageBytes),
                                                       fStorageBufferSupport,
                                                       fRunningLCM,
                                                       count,
                                                       stride,
                                                       align,
                                                       &plan);
    if (!plan.valid) {
        return 0;
    }

    if (plan.pad_bytes > 0) {
        SK_UNSAFE_TODO(memset(fVertexData.append(static_cast<int>(plan.pad_bytes)),
                              0,
                              plan.pad_bytes));
    }

    char* dst = fVertexData.append(static_cast<int>(plan.required_bytes));
    skia_rs_graphite_geom_storage_copy_padded_vertices(static_cast<const uint8_t*>(data),
                                                       reinterpret_cast<uint8_t*>(dst),
                                                       count,
                                                       stride,
                                                       plan.padded_stride);

    return plan.return_offset;
}

void StorageContext::finalizePrecachedStorageData() {
    fGradientCache.fGradientDataSize = skia_rs_graphite_geom_storage_finalize_precached_size(
            fGradientCache.fGradientData.size_bytes(), fRunningLCM);
    SkDEBUGCODE(fFinalized = true;)
}

std::optional<StorageContextResult> StorageContext::finalize(Recorder* recorder,
                                                             DrawContext* drawContext) {
    SkASSERT(recorder);
    SkASSERT(fFinalized);
    SkDEBUGCODE(fFinalized = false;)

    std::optional<StorageContextResult> result;
    if (!this->isEmpty()) {
        if (fStorageBufferSupport) {
            if (BindBufferInfo info = this->finalizeStorageBuffer(recorder)) {
                result = info;
            }
        } else {
            if (sk_sp<TextureProxy> proxy = this->finalizeTexture(recorder, drawContext)) {
                result = std::move(proxy);
            }
        }
    }

    fVertexData.clear();
    fRunningLCM = 1;
    fGradientCache.fGradientDataSize = fGradientCache.fGradientData.size_bytes();

    return result;
}

BindBufferInfo StorageContext::finalizeStorageBuffer(Recorder* recorder) {
    DrawBufferManager* bufferMgr = recorder->priv().drawBufferManager();
    SkASSERT(bufferMgr);

    size_t totalBytes = fGradientCache.fGradientDataSize + fVertexData.size_bytes();
    if (totalBytes == 0 || totalBytes > static_cast<size_t>(fMaxStorageBytes)) {
        return {};
    }

    BindBufferInfo result;
    auto [writer, bufferInfo, _] = bufferMgr->getMappedStorageBuffer(totalBytes, /*stride=*/1);
    if (writer) {
        if (!fGradientCache.isEmpty()) {
            writer.write(fGradientCache.fGradientData.data(),
                         fGradientCache.fGradientData.size_bytes());
            if (fGradientCache.fGradientDataSize > fGradientCache.fGradientData.size_bytes()) {
                writer.zeroBytes(fGradientCache.fGradientDataSize -
                                 fGradientCache.fGradientData.size_bytes());
            }
        }
        if (!fVertexData.empty()) {
            writer.write(fVertexData.data(), fVertexData.size_bytes());
        }

        result = bufferInfo;
    }

    return result;
}

sk_sp<TextureProxy> StorageContext::finalizeTexture(Recorder* recorder, DrawContext* drawContext) {
    SkASSERT(drawContext);
    const size_t gradSize = fGradientCache.fGradientDataSize;
    const size_t vertSize = fVertexData.size_bytes();

    RsFallbackTextureLayout layout{};
    skia_rs_graphite_geom_storage_fallback_texture_layout(gradSize,
                                                          vertSize,
                                                          static_cast<size_t>(fMaxStorageBytes),
                                                          fMaxFallbackTextureSize,
                                                          &layout);
    if (!layout.valid) {
        return nullptr;
    }

    SkTDArray<char> uploadBuffer;
    uploadBuffer.resize(static_cast<int>(layout.padded_bytes));
    skia_rs_graphite_geom_storage_pack_fallback_texture(
            reinterpret_cast<const uint8_t*>(fGradientCache.fGradientData.data()),
            fGradientCache.fGradientData.size_bytes(),
            gradSize,
            reinterpret_cast<const uint8_t*>(fVertexData.data()),
            vertSize,
            reinterpret_cast<uint8_t*>(uploadBuffer.data()),
            layout.padded_bytes);

    sk_sp<TextureProxy> proxy =
            create_storage_fallback_proxy(recorder, layout.width, layout.height);
    if (!proxy) {
        return nullptr;
    }

    MipLevel level;
    level.fPixels = uploadBuffer.data();
    level.fRowBytes = layout.row_bytes;
    SkIRect dstRect = SkIRect::MakeWH(layout.width, layout.height);

    Swizzle readSwizzle = ReadSwizzleForColorType(StorageContext::kColorType, proxy->format());
    TextureProxyView proxyView(std::move(proxy), readSwizzle);

    SkColorInfo colorInfo(StorageContext::kColorType, kPremul_SkAlphaType, nullptr);
    UploadSource source = UploadSource::Make(recorder->priv().caps(),
                                             proxyView,
                                             colorInfo,
                                             colorInfo,
                                             SkSpan<const MipLevel>(&level, 1),
                                             dstRect);

    UploadInstance uploadInstance = UploadInstance::Make(recorder, source, nullptr);
    if (!uploadInstance.isValid()) {
        return nullptr;
    }

    sk_sp<Task> uploadTask = UploadTask::Make(std::move(uploadInstance));
    if (!uploadTask) {
        return nullptr;
    }
    drawContext->recordDependency(std::move(uploadTask));

    return proxyView.refProxy();
}

}  // namespace skgpu::graphite
