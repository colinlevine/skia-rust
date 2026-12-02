/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Phase 4B Module P4.19 C++/Rust FFI bridge (Descriptors & Core Resource Types):
// Replaces 9 C++ files under `src/gpu/graphite/`:
//   TextureInfo.cpp
//   BackendTexture.cpp
//   BackendSemaphore.cpp
//   YUVABackendTextures.cpp
//   GraphiteResourceKey.cpp
//   Resource.cpp
//   Texture.cpp
//   TextureProxy.cpp
//   Sampler.cpp

#include "include/core/SkFourByteTag.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTraceMemoryDump.h"
#include "include/gpu/GpuTypes.h"
#include "include/gpu/MutableTextureState.h"
#include "include/gpu/graphite/BackendSemaphore.h"
#include "include/gpu/graphite/BackendTexture.h"
#include "include/gpu/graphite/Recorder.h"
#include "include/gpu/graphite/TextureInfo.h"
#include "include/gpu/graphite/YUVABackendTextures.h"
#include "include/private/SkAssert.h"
#include "include/private/SkAttributes.h"
#include "include/private/SkPixelStorage.h"
#include "src/core/SkMipmap.h"
#include "src/core/SkYUVAInfoLocation.h"
#include "src/gpu/GpuTypesPriv.h"
#include "src/gpu/RefCntedCallback.h"
#include "src/gpu/graphite/BackendSemaphorePriv.h"
#include "src/gpu/graphite/BackendTexturePriv.h"
#include "src/gpu/graphite/Caps.h"
#include "src/gpu/graphite/GraphiteResourceKey.h"
#include "src/gpu/graphite/RecorderPriv.h"
#include "src/gpu/graphite/Resource.h"
#include "src/gpu/graphite/ResourceCache.h"
#include "src/gpu/graphite/ResourceProvider.h"
#include "src/gpu/graphite/Sampler.h"
#include "src/gpu/graphite/ScratchResourceManager.h"
#include "src/gpu/graphite/SharedContext.h"
#include "src/gpu/graphite/Texture.h"
#include "src/gpu/graphite/TextureFormat.h"
#include "src/gpu/graphite/TextureInfoPriv.h"
#include "src/gpu/graphite/TextureProxy.h"
#include "src/gpu/graphite/TextureUtils.h"

#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>

// ============================================================================
// ABI static_asserts & Rust FFI Declarations
// ============================================================================

static_assert(static_cast<uint32_t>(skgpu::BackendApi::kDawn) == 0);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kMetal) == 1);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kVulkan) == 2);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kMock) == 3);
static_assert(static_cast<uint32_t>(skgpu::BackendApi::kUnsupported) == 4);

static_assert(static_cast<uint8_t>(skgpu::graphite::Ownership::kOwned) == 0);
static_assert(static_cast<uint8_t>(skgpu::graphite::Ownership::kWrapped) == 1);

namespace {

struct RsYuvaPlaneTextureInfoDesc {
    bool is_valid;
    uint32_t backend;
    uint32_t channel_mask;
    int32_t required_channels;
};

struct RsYuvaPlaneBackendTextureDesc {
    bool is_valid;
    uint32_t backend;
    uint32_t channel_mask;
    int32_t required_channels;
    int32_t tex_width;
    int32_t tex_height;
    int32_t expected_width;
    int32_t expected_height;
};

}  // anonymous namespace

extern "C" {

bool skia_rs_graphite_core_generate_resource_type(uint32_t* out_type);

uint8_t skia_rs_graphite_core_texture_info_base_compatible(uint32_t lhs_backend,
                                                           uint8_t lhs_sc,
                                                           bool lhs_mip,
                                                           uint32_t rhs_backend,
                                                           uint8_t rhs_sc,
                                                           bool rhs_mip);

size_t skia_rs_graphite_core_texture_info_to_string(bool is_valid,
                                                    uint32_t backend,
                                                    uint8_t view_format,
                                                    const uint8_t* backend_str,
                                                    size_t backend_str_len,
                                                    uint8_t sample_count,
                                                    bool mipmapped,
                                                    bool is_protected,
                                                    uint8_t* out_buf,
                                                    size_t out_cap);

bool skia_rs_graphite_core_backend_texture_is_supported_api(uint32_t backend);
bool skia_rs_graphite_core_backend_texture_base_equal(bool lhs_valid,
                                                      bool rhs_valid,
                                                      int32_t lw,
                                                      int32_t lh,
                                                      int32_t rw,
                                                      int32_t rh,
                                                      bool info_equal);
bool skia_rs_graphite_core_backend_semaphore_supports_api(uint32_t backend);

bool skia_rs_graphite_core_yuva_validate_texture_infos(bool yuva_valid,
                                                       int32_t num_planes,
                                                       const RsYuvaPlaneTextureInfoDesc* planes,
                                                       size_t planes_len);

bool skia_rs_graphite_core_yuva_validate_backend_textures(
        bool yuva_valid,
        int32_t num_planes,
        const RsYuvaPlaneBackendTextureDesc* planes,
        size_t planes_len);

uint32_t skia_rs_graphite_core_create_resource_unique_id();
bool skia_rs_graphite_core_should_dump_resource_memory(uint8_t ownership,
                                                       bool budgeted,
                                                       size_t gpu_memory_size,
                                                       bool is_texture,
                                                       bool dump_wrapped,
                                                       bool dump_unbudgeted,
                                                       bool dump_sizeless);
size_t skia_rs_graphite_core_format_resource_dump_name(uint32_t unique_id,
                                                       uint8_t* out_buf,
                                                       size_t out_cap);

size_t skia_rs_graphite_core_texture_initial_gpu_memory_size(bool is_transient,
                                                             size_t computed_size);
size_t skia_rs_graphite_core_format_texture_dimensions(int32_t w,
                                                       int32_t h,
                                                       uint8_t* out_buf,
                                                       size_t out_cap);

bool skia_rs_graphite_core_texture_proxy_info_and_size_valid(int32_t w,
                                                             int32_t h,
                                                             bool info_valid,
                                                             int32_t max_tex_size);
bool skia_rs_graphite_core_texture_proxy_is_fully_lazy(int32_t w, int32_t h);
bool skia_rs_graphite_core_texture_proxy_should_instantiate_on_make(bool budgeted);

}  // extern "C"

namespace skgpu::graphite {

// ============================================================================
// 1. TextureInfo (`src/gpu/graphite/TextureInfo.cpp`)
// ============================================================================

TextureInfo::TextureInfo(const TextureInfo& that)
        : fBackend(that.fBackend)
        , fViewFormat(that.fViewFormat)
        , fProtected(that.fProtected) {
    if (!that.fData.has_value()) {
        SkASSERT(!fData.has_value());
        return;
    }

    that.fData->copyTo(fData);
}

TextureInfo& TextureInfo::operator=(const TextureInfo& that) {
    if (this != &that) {
        this->~TextureInfo();
        new (this) TextureInfo(that);
    }
    return *this;
}

bool TextureInfo::isCompatible(const TextureInfo& that, bool requireExact) const {
    uint8_t lhsSc = fData.has_value() ? static_cast<uint8_t>(fData->fSampleCount) : 1;
    bool lhsMip = fData.has_value() ? (fData->fMipmapped == Mipmapped::kYes) : false;
    uint8_t rhsSc = that.fData.has_value() ? static_cast<uint8_t>(that.fData->fSampleCount) : 1;
    bool rhsMip = that.fData.has_value() ? (that.fData->fMipmapped == Mipmapped::kYes) : false;

    uint8_t base = skia_rs_graphite_core_texture_info_base_compatible(
            static_cast<uint32_t>(fBackend),
            lhsSc,
            lhsMip,
            static_cast<uint32_t>(that.fBackend),
            rhsSc,
            rhsMip);
    if (base == 0) {
        return false;
    } else if (base == 1) {
        SkASSERT(!fData.has_value() && !that.fData.has_value());
        return true;
    } else {
        SkASSERT(fData.has_value() && that.fData.has_value());
        return fData->isCompatible(that, requireExact);
    }
}

SkString TextureInfo::toString() const {
    const bool valid = this->isValid();
    SkString backendStr = valid ? fData->toBackendString() : SkString();
    uint8_t sc = valid ? static_cast<uint8_t>(fData->fSampleCount) : 1;
    bool mip = valid ? (fData->fMipmapped == Mipmapped::kYes) : false;

    size_t needed = skia_rs_graphite_core_texture_info_to_string(
            valid,
            static_cast<uint32_t>(fBackend),
            static_cast<uint8_t>(fViewFormat),
            reinterpret_cast<const uint8_t*>(backendStr.c_str()),
            backendStr.size(),
            sc,
            mip,
            fProtected == Protected::kYes,
            nullptr,
            0);
    SkString out(needed);
    skia_rs_graphite_core_texture_info_to_string(
            valid,
            static_cast<uint32_t>(fBackend),
            static_cast<uint8_t>(fViewFormat),
            reinterpret_cast<const uint8_t*>(backendStr.c_str()),
            backendStr.size(),
            sc,
            mip,
            fProtected == Protected::kYes,
            reinterpret_cast<uint8_t*>(out.data()),
            needed);
    return out;
}

// ============================================================================
// 2. BackendTexture (`src/gpu/graphite/BackendTexture.cpp`)
// ============================================================================

BackendTexture::BackendTexture() = default;
BackendTexture::~BackendTexture() = default;

BackendTexture::BackendTexture(const BackendTexture& that) { *this = that; }

BackendTexture& BackendTexture::operator=(const BackendTexture& that) {
    if (!that.isValid()) {
        fInfo = {};
        return *this;
    }
    SkASSERT(!this->isValid() || this->backend() == that.backend());
    SkASSERT(skia_rs_graphite_core_backend_texture_is_supported_api(
            static_cast<uint32_t>(that.backend())));
    fDimensions = that.fDimensions;
    fInfo = that.fInfo;

    fTextureData.reset();
    that.fTextureData->copyTo(fTextureData);
    return *this;
}

bool BackendTexture::operator==(const BackendTexture& that) const {
    if (!skia_rs_graphite_core_backend_texture_base_equal(this->isValid(),
                                                          that.isValid(),
                                                          fDimensions.width(),
                                                          fDimensions.height(),
                                                          that.fDimensions.width(),
                                                          that.fDimensions.height(),
                                                          fInfo == that.fInfo)) {
        return false;
    }
    SkASSERT(skia_rs_graphite_core_backend_texture_is_supported_api(
            static_cast<uint32_t>(this->backend())));
    return fTextureData->equal(that.fTextureData.get());
}

BackendTextureData::~BackendTextureData() {}

// ============================================================================
// 3. BackendSemaphore (`src/gpu/graphite/BackendSemaphore.cpp`)
// ============================================================================

BackendSemaphore::BackendSemaphore() = default;
BackendSemaphore::~BackendSemaphore() = default;

BackendSemaphore::BackendSemaphore(const BackendSemaphore& that) { *this = that; }

BackendSemaphore& BackendSemaphore::operator=(const BackendSemaphore& that) {
    if (!that.isValid()) {
        fIsValid = false;
        return *this;
    }
    SkASSERT(!this->isValid() || this->backend() == that.backend());
    fIsValid = true;
    fBackend = that.fBackend;

    if (!skia_rs_graphite_core_backend_semaphore_supports_api(
                static_cast<uint32_t>(that.backend()))) {
        SK_ABORT("Unsupported Backend");
    }

    fSemaphoreData.reset();
    that.fSemaphoreData->copyTo(fSemaphoreData);
    return *this;
}

BackendSemaphoreData::~BackendSemaphoreData() {}

// ============================================================================
// 4. YUVABackendTextures (`src/gpu/graphite/YUVABackendTextures.cpp`)
// ============================================================================

YUVABackendTextureInfo::YUVABackendTextureInfo(const SkYUVAInfo& yuvaInfo,
                                               SkSpan<const TextureInfo> textureInfo,
                                               Mipmapped mipmapped)
        : fYUVAInfo(yuvaInfo)
        , fMipmapped(mipmapped) {
    int numPlanes = yuvaInfo.numPlanes();
    if (!yuvaInfo.isValid() || numPlanes == 0 || (size_t)numPlanes > textureInfo.size()) {
        *this = {};
        SkASSERT(!this->isValid());
        return;
    }

    RsYuvaPlaneTextureInfoDesc descs[kMaxPlanes]{};
    for (int i = 0; i < numPlanes; ++i) {
        fPlaneChannelMasks[i] = TextureInfoPriv::ChannelMask(textureInfo[i]);
        descs[i] = {
                textureInfo[i].isValid(),
                static_cast<uint32_t>(textureInfo[i].backend()),
                fPlaneChannelMasks[i],
                yuvaInfo.numChannelsInPlane(i),
        };
    }

    if (!skia_rs_graphite_core_yuva_validate_texture_infos(
                yuvaInfo.isValid(), numPlanes, descs, static_cast<size_t>(numPlanes))) {
        *this = {};
        SkASSERT(!this->isValid());
        return;
    }

    for (int i = 0; i < numPlanes; ++i) {
        fPlaneTextureInfos[i] = textureInfo[i];
    }
    SkASSERT(this->isValid());
}

bool YUVABackendTextureInfo::operator==(const YUVABackendTextureInfo& that) const {
    if (fYUVAInfo != that.fYUVAInfo || fMipmapped != that.fMipmapped) {
        return false;
    }
    return fPlaneTextureInfos == that.fPlaneTextureInfos;
}

SkYUVAInfo::YUVALocations YUVABackendTextureInfo::toYUVALocations() const {
    auto result = fYUVAInfo.toYUVALocations(fPlaneChannelMasks.data());
    SkDEBUGCODE(int numPlanes;)
    SkASSERT(SkYUVAInfo::YUVALocation::AreValidLocations(result, &numPlanes));
    SkASSERT(numPlanes == this->numPlanes());
    return result;
}

YUVABackendTextures::YUVABackendTextures(const SkYUVAInfo& yuvaInfo,
                                         SkSpan<const BackendTexture> textures)
        : fYUVAInfo(yuvaInfo) {
    if (!yuvaInfo.isValid()) {
        SkASSERT(!this->isValid());
        return;
    }
    SkISize planeDimensions[kMaxPlanes];
    int numPlanes = yuvaInfo.planeDimensions(planeDimensions);
    if (numPlanes == 0 || (size_t)numPlanes > textures.size()) {
        fYUVAInfo = {};
        SkASSERT(!this->isValid());
        return;
    }

    RsYuvaPlaneBackendTextureDesc descs[kMaxPlanes]{};
    for (int i = 0; i < numPlanes; ++i) {
        fPlaneChannelMasks[i] = TextureInfoPriv::ChannelMask(textures[i].info());
        descs[i] = {
                textures[i].isValid(),
                static_cast<uint32_t>(textures[i].backend()),
                fPlaneChannelMasks[i],
                yuvaInfo.numChannelsInPlane(i),
                textures[i].dimensions().width(),
                textures[i].dimensions().height(),
                SK_UNSAFE_TODO(planeDimensions[i]).width(),
                SK_UNSAFE_TODO(planeDimensions[i]).height(),
        };
    }

    if (!skia_rs_graphite_core_yuva_validate_backend_textures(
                yuvaInfo.isValid(), numPlanes, descs, static_cast<size_t>(numPlanes))) {
        fYUVAInfo = {};
        SkASSERT(!this->isValid());
        return;
    }

    for (int i = 0; i < numPlanes; ++i) {
        fPlaneTextures[i] = textures[i];
    }
    SkASSERT(this->isValid());
}

SkYUVAInfo::YUVALocations YUVABackendTextures::toYUVALocations() const {
    auto result = fYUVAInfo.toYUVALocations(fPlaneChannelMasks.data());
    SkDEBUGCODE(int numPlanes;)
    SkASSERT(SkYUVAInfo::YUVALocation::AreValidLocations(result, &numPlanes));
    SkASSERT(numPlanes == this->numPlanes());
    return result;
}

// ============================================================================
// 5. GraphiteResourceKey (`src/gpu/graphite/GraphiteResourceKey.cpp`)
// ============================================================================

ResourceType GraphiteResourceKey::GenerateResourceType() {
    uint32_t type = 0;
    if (!skia_rs_graphite_core_generate_resource_type(&type)) {
        SK_ABORT("Too many Graphite Resource Types");
    }
    return static_cast<ResourceType>(type);
}

// ============================================================================
// 6. Resource (`src/gpu/graphite/Resource.cpp`)
// ============================================================================

Resource::Resource(const SharedContext* sharedContext,
                   Ownership ownership,
                   size_t gpuMemorySize,
                   std::string_view label,
                   bool reusableRequiresPurgeable,
                   bool requiresPrepareForReturnToCache)
        : fRefs(RefIncrement(RefType::kUsage))
        , fReusableRefMask((reusableRequiresPurgeable ? PurgeableMask()
                                                      : RefMask(RefType::kUsage)) |
                           RefMask(RefType::kReturnQueue))
        , fSharedContext(sharedContext)
        , fUniqueID(skia_rs_graphite_core_create_resource_unique_id())
        , fOwnership(ownership)
        , fRequiresPrepareForReturnToCache(requiresPrepareForReturnToCache)
        , fGpuMemorySize(gpuMemorySize)
        , fLabel(label)
        , fBackendLabelDirty(!label.empty()) {
    SkASSERT(fBudgeted == Budgeted::kNo);
    SkASSERT(fShareable == Shareable::kNo);
    SkASSERT(this->isUniquelyHeld());
}

Resource::~Resource() { SkASSERT(this->wasDestroyed()); }

void Resource::registerWithCache(sk_sp<ResourceCache> returnCache,
                                 const GraphiteResourceKey& key,
                                 Budgeted initialBudgetedState,
                                 Shareable initialShareableState) {
    SkASSERT(this->isUniquelyHeld());
    SkASSERT(!fReturnCache);
    SkASSERT(returnCache);

    fKey = key;
    fReturnCache = std::move(returnCache);

    this->addRef<RefType::kCache>();

    this->setBudgeted(initialBudgetedState);
    this->setShareable(initialShareableState);
}

bool Resource::returnToCache() const {
    SkASSERT(!this->wasDestroyed());
    SkASSERT(fReturnCache);
    SkASSERT(this->hasReturnQueueRef());
    return fReturnCache->returnResource(const_cast<Resource*>(this));
}

void Resource::internalDispose() {
    SkASSERT(fSharedContext);
    this->invokeReleaseProc();
    this->freeGpuData();
    fSharedContext = nullptr;
    delete this;
}

void Resource::dumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump,
                                    bool inPurgeableQueue) const {
    const size_t size = this->gpuMemorySize();
    if (!skia_rs_graphite_core_should_dump_resource_memory(
                static_cast<uint8_t>(this->ownership()),
                this->budgeted() == skgpu::Budgeted::kYes,
                size,
                this->asTexture() != nullptr,
                traceMemoryDump->shouldDumpWrappedObjects(),
                traceMemoryDump->shouldDumpUnbudgetedObjects(),
                traceMemoryDump->shouldDumpSizelessObjects())) {
        return;
    }

    size_t nameLen = skia_rs_graphite_core_format_resource_dump_name(
            this->uniqueID().asUInt(), nullptr, 0);
    SkString resourceName(nameLen);
    skia_rs_graphite_core_format_resource_dump_name(
            this->uniqueID().asUInt(), reinterpret_cast<uint8_t*>(resourceName.data()), nameLen);

    traceMemoryDump->dumpNumericValue(resourceName.c_str(), "size", "bytes", size);
    traceMemoryDump->dumpStringValue(resourceName.c_str(), "type", this->getResourceType());
    traceMemoryDump->dumpStringValue(resourceName.c_str(), "label", this->getLabel().c_str());
    if (inPurgeableQueue) {
        traceMemoryDump->dumpNumericValue(resourceName.c_str(), "purgeable_size", "bytes", size);
    }
    if (traceMemoryDump->shouldDumpWrappedObjects()) {
        traceMemoryDump->dumpWrappedState(resourceName.c_str(),
                                          this->ownership() == Ownership::kWrapped);
    }
    if (traceMemoryDump->shouldDumpUnbudgetedObjects()) {
        traceMemoryDump->dumpBudgetedState(resourceName.c_str(),
                                           this->budgeted() == skgpu::Budgeted::kYes);
    }

    this->onDumpMemoryStatistics(traceMemoryDump, resourceName.c_str());
}

// ============================================================================
// 7. Texture (`src/gpu/graphite/Texture.cpp`)
// ============================================================================

Texture::Texture(const SharedContext* sharedContext,
                 SkISize dimensions,
                 const TextureInfo& info,
                 bool isTransient,
                 sk_sp<MutableTextureState> mutableState,
                 Ownership ownership,
                 std::string_view label)
        : Resource(sharedContext,
                   ownership,
                   skia_rs_graphite_core_texture_initial_gpu_memory_size(
                           isTransient, isTransient ? 0 : ComputeSize(dimensions, info)),
                   label)
        , fDimensions(dimensions)
        , fInfo(info)
        , fMutableState(std::move(mutableState)) {
    this->synchronizeBackendLabel();
}

Texture::~Texture() = default;

void Texture::setReleaseCallback(sk_sp<RefCntedCallback> releaseCallback) {
    fReleaseCallback = std::move(releaseCallback);
}

void Texture::invokeReleaseProc() {
    if (fReleaseCallback) {
        fReleaseCallback.reset();
    }
}

bool Texture::uploadDataOnHost(const UploadSource& source) { SK_ABORT("Not implemented"); }

MutableTextureState* Texture::mutableState() const { return fMutableState.get(); }

void Texture::onDumpMemoryStatistics(SkTraceMemoryDump* traceMemoryDump,
                                     const char* dumpName) const {
    size_t len = skia_rs_graphite_core_format_texture_dimensions(
            fDimensions.width(), fDimensions.height(), nullptr, 0);
    SkString dimensionsStr(len);
    skia_rs_graphite_core_format_texture_dimensions(
            fDimensions.width(),
            fDimensions.height(),
            reinterpret_cast<uint8_t*>(dimensionsStr.data()),
            len);
    traceMemoryDump->dumpStringValue(dumpName, "dimensions", dimensionsStr.c_str());
    traceMemoryDump->dumpStringValue(dumpName, "textureInfo", fInfo.toString().c_str());
}

// ============================================================================
// 8. TextureProxy (`src/gpu/graphite/TextureProxy.cpp`)
// ============================================================================

TextureProxy::TextureProxy(SkISize dimensions,
                           const TextureInfo& info,
                           skgpu::Budgeted budgeted,
                           std::string_view label)
        : SkPixelStorage(SkPixelStorage::Type::kTextureProxy)
        , fDimensions(dimensions)
        , fInfo(info)
        , fBudgeted(budgeted)
        , fVolatile(Volatile::kNo)
        , fLabel(label) {
    SkASSERT(fInfo.isValid());
}

TextureProxy::TextureProxy(sk_sp<Texture> texture)
        : SkPixelStorage(SkPixelStorage::Type::kTextureProxy)
        , fDimensions(texture->dimensions())
        , fInfo(texture->textureInfo())
        , fBudgeted(texture->budgeted())
        , fVolatile(Volatile::kNo)
        , fLabel(texture->getLabel())
        , fTexture(std::move(texture)) {
    SkASSERT(fInfo.isValid());
}

TextureProxy::TextureProxy(SkISize dimensions,
                           const TextureInfo& textureInfo,
                           skgpu::Budgeted budgeted,
                           Volatile isVolatile,
                           LazyInstantiateCallback&& callback)
        : SkPixelStorage(SkPixelStorage::Type::kTextureProxy)
        , fDimensions(dimensions)
        , fInfo(textureInfo)
        , fBudgeted(budgeted)
        , fVolatile(isVolatile)
        , fLazyInstantiateCallback(std::move(callback)) {
    SkASSERT(fInfo.isValid());
    SkASSERT(fLazyInstantiateCallback);
}

TextureProxy::~TextureProxy() {}

SkISize TextureProxy::dimensions() const {
    SkASSERT(!this->isFullyLazy() || this->isInstantiated());
    return this->isInstantiated() ? fTexture->dimensions() : fDimensions;
}

bool TextureProxy::isLazy() const { return SkToBool(fLazyInstantiateCallback); }

bool TextureProxy::isFullyLazy() const {
    bool result = skia_rs_graphite_core_texture_proxy_is_fully_lazy(
            fDimensions.width(), fDimensions.height());
    SkASSERT(!result || this->isLazy());
    return result;
}

bool TextureProxy::isVolatile() const {
    SkASSERT(fVolatile == Volatile::kNo || SkToBool(fLazyInstantiateCallback));
    return fVolatile == Volatile::kYes;
}

size_t TextureProxy::uninstantiatedGpuMemorySize() const {
    return ComputeSize(fDimensions, fInfo);
}

bool TextureProxy::instantiate(ResourceProvider* resourceProvider) {
    SkASSERT(!this->isLazy());
    if (fTexture) {
        return true;
    }

    fTexture = resourceProvider->findOrCreateNonShareableTexture(
            fDimensions, fInfo, fLabel, fBudgeted);
    if (!fTexture) {
        return false;
    }
    SkDEBUGCODE(this->validateTexture(fTexture.get()));
    return true;
}

bool TextureProxy::lazyInstantiate(ResourceProvider* resourceProvider) {
    SkASSERT(this->isLazy());
    if (fTexture) {
        return true;
    }

    fTexture = fLazyInstantiateCallback(resourceProvider);
    if (!fTexture) {
        return false;
    }
    SkDEBUGCODE(this->validateTexture(fTexture.get()));
    return true;
}

bool TextureProxy::InstantiateIfNotLazy(ResourceProvider* resourceProvider,
                                        TextureProxy* textureProxy) {
    if (textureProxy->isLazy()) {
        return true;
    }
    return textureProxy->instantiate(resourceProvider);
}

bool TextureProxy::InstantiateIfNotLazy(ScratchResourceManager* scratchManager,
                                        TextureProxy* textureProxy) {
    if (textureProxy->isLazy() || textureProxy->isInstantiated()) {
        return true;
    }

    textureProxy->fTexture = scratchManager->getScratchTexture(
            textureProxy->dimensions(), textureProxy->textureInfo(), textureProxy->fLabel);
    if (!textureProxy->fTexture) {
        return false;
    }
    SkDEBUGCODE(textureProxy->validateTexture(textureProxy->fTexture.get()));
    return true;
}

void TextureProxy::deinstantiate() {
    SkASSERT(fVolatile == Volatile::kYes && SkToBool(fLazyInstantiateCallback));
    fTexture.reset();
}

sk_sp<Texture> TextureProxy::refTexture() const { return fTexture; }
const Texture* TextureProxy::texture() const { return fTexture.get(); }

sk_sp<TextureProxy> TextureProxy::Make(const Caps* caps,
                                       ResourceProvider* resourceProvider,
                                       SkISize dimensions,
                                       const TextureInfo& textureInfo,
                                       skgpu::Budgeted budgeted,
                                       std::string_view label) {
    if (!skia_rs_graphite_core_texture_proxy_info_and_size_valid(
                dimensions.width(), dimensions.height(), textureInfo.isValid(),
                caps->maxTextureSize())) {
        return nullptr;
    }

    sk_sp<TextureProxy> proxy{new TextureProxy(dimensions, textureInfo, budgeted, label)};
    if (skia_rs_graphite_core_texture_proxy_should_instantiate_on_make(
                budgeted == Budgeted::kYes)) {
        if (!proxy->instantiate(resourceProvider)) {
            return nullptr;
        }
    }
    return proxy;
}

sk_sp<TextureProxy> TextureProxy::MakeLazy(const Caps* caps,
                                           SkISize dimensions,
                                           const TextureInfo& textureInfo,
                                           skgpu::Budgeted budgeted,
                                           Volatile isVolatile,
                                           LazyInstantiateCallback&& callback) {
    if (!skia_rs_graphite_core_texture_proxy_info_and_size_valid(
                dimensions.width(), dimensions.height(), textureInfo.isValid(),
                caps->maxTextureSize())) {
        return nullptr;
    }

    return sk_sp<TextureProxy>(new TextureProxy(
            dimensions, textureInfo, budgeted, isVolatile, std::move(callback)));
}

sk_sp<TextureProxy> TextureProxy::MakeFullyLazy(const TextureInfo& textureInfo,
                                                skgpu::Budgeted budgeted,
                                                Volatile isVolatile,
                                                LazyInstantiateCallback&& callback) {
    SkASSERT(textureInfo.isValid());
    return sk_sp<TextureProxy>(new TextureProxy(
            SkISize::Make(-1, -1), textureInfo, budgeted, isVolatile, std::move(callback)));
}

sk_sp<TextureProxy> TextureProxy::Wrap(sk_sp<Texture> texture) {
    return sk_sp<TextureProxy>(new TextureProxy(std::move(texture)));
}

#ifdef SK_DEBUG
void TextureProxy::validateTexture(const Texture* texture) {
    SkASSERT(this->isFullyLazy() || fDimensions == texture->dimensions());
    SkASSERTF(fInfo.canBeFulfilledBy(texture->textureInfo()),
              "proxy->fInfo[%s] incompatible with texture->fInfo[%s]",
              fInfo.toString().c_str(),
              texture->textureInfo().toString().c_str());
}
#endif

// ============================================================================
// 9. Sampler (`src/gpu/graphite/Sampler.cpp`)
// ============================================================================

Sampler::Sampler(const SharedContext* sharedContext)
        : Resource(sharedContext, Ownership::kOwned, /*gpuMemorySize=*/0) {}

Sampler::~Sampler() = default;

}  // namespace skgpu::graphite
