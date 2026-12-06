/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `skia-rs-graphite-core` (TextureInfo, Backend*, YUVA*, GraphiteResourceKey, Resource, Texture, TextureProxy, Sampler).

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
#include "src/rust_bridge/gen/skia_rs_graphite_core.h"

#include <cstddef>
#include <cstdint>
#include <string>
#include <utility>

static_assert(static_cast<uint32_t>(skgpu::BackendApi::kDawn) == 0 &&
              static_cast<uint32_t>(skgpu::BackendApi::kUnsupported) == 4);
static_assert(static_cast<uint8_t>(skgpu::graphite::Ownership::kOwned) == 0 &&
              static_cast<uint8_t>(skgpu::graphite::Ownership::kWrapped) == 1);

namespace {
template <typename Fn>
SkString rs_fmt_skstring(Fn&& fn) {
    char buf[128];
    size_t n = fn(reinterpret_cast<uint8_t*>(buf), sizeof(buf));
    if (n <= sizeof(buf)) { return SkString(buf, n); }
    SkString out(n);
    fn(reinterpret_cast<uint8_t*>(out.data()), n);
    return out;
}
}  // namespace

namespace skgpu::graphite {

// ============================================================================
// 1. TextureInfo, BackendTexture, BackendSemaphore
// ============================================================================

TextureInfo::TextureInfo(const TextureInfo& that)
        : fBackend(that.fBackend), fViewFormat(that.fViewFormat), fProtected(that.fProtected) {
    if (that.fData.has_value()) { that.fData->copyTo(fData); }
    else { SkASSERT(!fData.has_value()); }
}

TextureInfo& TextureInfo::operator=(const TextureInfo& that) {
    if (this != &that) { this->~TextureInfo(); new (this) TextureInfo(that); }
    return *this;
}

bool TextureInfo::isCompatible(const TextureInfo& that, bool requireExact) const {
    uint8_t base = skia_rs_graphite_core_texture_info_base_compatible(
            static_cast<uint32_t>(fBackend),
            fData.has_value() ? static_cast<uint8_t>(fData->fSampleCount) : 1,
            fData.has_value() && (fData->fMipmapped == Mipmapped::kYes),
            static_cast<uint32_t>(that.fBackend),
            that.fData.has_value() ? static_cast<uint8_t>(that.fData->fSampleCount) : 1,
            that.fData.has_value() && (that.fData->fMipmapped == Mipmapped::kYes));
    if (base == 0) { return false; }
    if (base == 1) { SkASSERT(!fData.has_value() && !that.fData.has_value()); return true; }
    SkASSERT(fData.has_value() && that.fData.has_value());
    return fData->isCompatible(that, requireExact);
}

SkString TextureInfo::toString() const {
    const bool valid = this->isValid();
    SkString bStr = valid ? fData->toBackendString() : SkString();
    uint8_t sc = valid ? static_cast<uint8_t>(fData->fSampleCount) : 1;
    bool mip = valid && (fData->fMipmapped == Mipmapped::kYes);
    return rs_fmt_skstring([&](uint8_t* p, size_t cap) {
        return skia_rs_graphite_core_texture_info_to_string(
                valid, static_cast<uint32_t>(fBackend), static_cast<uint8_t>(fViewFormat),
                reinterpret_cast<const uint8_t*>(bStr.c_str()), bStr.size(), sc, mip,
                fProtected == Protected::kYes, p, cap);
    });
}

BackendTexture::BackendTexture() = default;
BackendTexture::~BackendTexture() = default;
BackendTexture::BackendTexture(const BackendTexture& that) { *this = that; }

BackendTexture& BackendTexture::operator=(const BackendTexture& that) {
    if (!that.isValid()) { fInfo = {}; return *this; }
    SkASSERT(!this->isValid() || this->backend() == that.backend());
    SkASSERT(skia_rs_graphite_core_backend_texture_is_supported_api(static_cast<uint32_t>(that.backend())));
    fDimensions = that.fDimensions;
    fInfo = that.fInfo;
    fTextureData.reset();
    that.fTextureData->copyTo(fTextureData);
    return *this;
}

bool BackendTexture::operator==(const BackendTexture& that) const {
    if (!skia_rs_graphite_core_backend_texture_base_equal(
                this->isValid(), that.isValid(), fDimensions.width(), fDimensions.height(),
                that.fDimensions.width(), that.fDimensions.height(), fInfo == that.fInfo)) {
        return false;
    }
    SkASSERT(skia_rs_graphite_core_backend_texture_is_supported_api(static_cast<uint32_t>(this->backend())));
    return fTextureData->equal(that.fTextureData.get());
}
BackendTextureData::~BackendTextureData() = default;

BackendSemaphore::BackendSemaphore() = default;
BackendSemaphore::~BackendSemaphore() = default;
BackendSemaphore::BackendSemaphore(const BackendSemaphore& that) { *this = that; }

BackendSemaphore& BackendSemaphore::operator=(const BackendSemaphore& that) {
    if (!that.isValid()) { fIsValid = false; return *this; }
    SkASSERT(!this->isValid() || this->backend() == that.backend());
    fIsValid = true;
    fBackend = that.fBackend;
    if (!skia_rs_graphite_core_backend_semaphore_supports_api(static_cast<uint32_t>(that.backend()))) {
        SK_ABORT("Unsupported Backend");
    }
    fSemaphoreData.reset();
    that.fSemaphoreData->copyTo(fSemaphoreData);
    return *this;
}
BackendSemaphoreData::~BackendSemaphoreData() = default;

// ============================================================================
// 2. YUVABackendTextures & GraphiteResourceKey
// ============================================================================

YUVABackendTextureInfo::YUVABackendTextureInfo(const SkYUVAInfo& yuvaInfo,
                                               SkSpan<const TextureInfo> textureInfo, Mipmapped mipmapped)
        : fYUVAInfo(yuvaInfo), fMipmapped(mipmapped) {
    int numPlanes = yuvaInfo.numPlanes();
    if (!yuvaInfo.isValid() || numPlanes == 0 || (size_t)numPlanes > textureInfo.size()) {
        *this = {}; SkASSERT(!this->isValid()); return;
    }
    FfiYuvaPlaneTextureInfoDesc descs[kMaxPlanes]{};
    for (int i = 0; i < numPlanes; ++i) {
        fPlaneChannelMasks[i] = TextureInfoPriv::ChannelMask(textureInfo[i]);
        descs[i] = {textureInfo[i].isValid(), static_cast<uint32_t>(textureInfo[i].backend()),
                    fPlaneChannelMasks[i], yuvaInfo.numChannelsInPlane(i)};
    }
    if (!skia_rs_graphite_core_yuva_validate_texture_infos(true, numPlanes, descs, static_cast<size_t>(numPlanes))) {
        *this = {}; SkASSERT(!this->isValid()); return;
    }
    for (int i = 0; i < numPlanes; ++i) { fPlaneTextureInfos[i] = textureInfo[i]; }
    SkASSERT(this->isValid());
}

bool YUVABackendTextureInfo::operator==(const YUVABackendTextureInfo& that) const {
    return fYUVAInfo == that.fYUVAInfo && fMipmapped == that.fMipmapped && fPlaneTextureInfos == that.fPlaneTextureInfos;
}

SkYUVAInfo::YUVALocations YUVABackendTextureInfo::toYUVALocations() const {
    auto res = fYUVAInfo.toYUVALocations(fPlaneChannelMasks.data());
    SkDEBUGCODE(int n; SkASSERT(SkYUVAInfo::YUVALocation::AreValidLocations(res, &n) && n == this->numPlanes());)
    return res;
}

YUVABackendTextures::YUVABackendTextures(const SkYUVAInfo& yuvaInfo, SkSpan<const BackendTexture> textures)
        : fYUVAInfo(yuvaInfo) {
    if (!yuvaInfo.isValid()) { SkASSERT(!this->isValid()); return; }
    SkISize planeDims[kMaxPlanes];
    int numPlanes = yuvaInfo.planeDimensions(planeDims);
    if (numPlanes == 0 || (size_t)numPlanes > textures.size()) {
        fYUVAInfo = {}; SkASSERT(!this->isValid()); return;
    }
    FfiYuvaPlaneBackendTextureDesc descs[kMaxPlanes]{};
    for (int i = 0; i < numPlanes; ++i) {
        fPlaneChannelMasks[i] = TextureInfoPriv::ChannelMask(textures[i].info());
        descs[i] = {textures[i].isValid(), static_cast<uint32_t>(textures[i].backend()),
                    fPlaneChannelMasks[i], yuvaInfo.numChannelsInPlane(i),
                    textures[i].dimensions().width(), textures[i].dimensions().height(),
                    SK_UNSAFE_TODO(planeDims[i]).width(), SK_UNSAFE_TODO(planeDims[i]).height()};
    }
    if (!skia_rs_graphite_core_yuva_validate_backend_textures(true, numPlanes, descs, static_cast<size_t>(numPlanes))) {
        fYUVAInfo = {}; SkASSERT(!this->isValid()); return;
    }
    for (int i = 0; i < numPlanes; ++i) { fPlaneTextures[i] = textures[i]; }
    SkASSERT(this->isValid());
}

SkYUVAInfo::YUVALocations YUVABackendTextures::toYUVALocations() const {
    auto res = fYUVAInfo.toYUVALocations(fPlaneChannelMasks.data());
    SkDEBUGCODE(int n; SkASSERT(SkYUVAInfo::YUVALocation::AreValidLocations(res, &n) && n == this->numPlanes());)
    return res;
}

ResourceType GraphiteResourceKey::GenerateResourceType() {
    uint32_t type = 0;
    if (!skia_rs_graphite_core_generate_resource_type(&type)) { SK_ABORT("Too many Graphite Resource Types"); }
    return static_cast<ResourceType>(type);
}

// ============================================================================
// 3. Resource, Texture, TextureProxy, Sampler
// ============================================================================

Resource::Resource(const SharedContext* sc, Ownership ownership, size_t gpuMemorySize, std::string_view label,
                   bool reusableRequiresPurgeable, bool requiresPrepareForReturnToCache)
        : fRefs(RefIncrement(RefType::kUsage))
        , fReusableRefMask((reusableRequiresPurgeable ? PurgeableMask() : RefMask(RefType::kUsage)) |
                           RefMask(RefType::kReturnQueue))
        , fSharedContext(sc), fUniqueID(skia_rs_graphite_core_create_resource_unique_id())
        , fOwnership(ownership), fRequiresPrepareForReturnToCache(requiresPrepareForReturnToCache)
        , fGpuMemorySize(gpuMemorySize), fLabel(label), fBackendLabelDirty(!label.empty()) {
    SkASSERT(fBudgeted == Budgeted::kNo && fShareable == Shareable::kNo && this->isUniquelyHeld());
}
Resource::~Resource() { SkASSERT(this->wasDestroyed()); }

void Resource::registerWithCache(sk_sp<ResourceCache> cache, const GraphiteResourceKey& key,
                                 Budgeted budgeted, Shareable shareable) {
    SkASSERT(this->isUniquelyHeld() && !fReturnCache && cache);
    fKey = key;
    fReturnCache = std::move(cache);
    this->addRef<RefType::kCache>();
    this->setBudgeted(budgeted);
    this->setShareable(shareable);
}

bool Resource::returnToCache() const {
    SkASSERT(!this->wasDestroyed() && fReturnCache && this->hasReturnQueueRef());
    return fReturnCache->returnResource(const_cast<Resource*>(this));
}

void Resource::internalDispose() {
    SkASSERT(fSharedContext);
    this->invokeReleaseProc();
    this->freeGpuData();
    fSharedContext = nullptr;
    delete this;
}

void Resource::dumpMemoryStatistics(SkTraceMemoryDump* dump, bool inPurgeableQueue) const {
    const size_t size = this->gpuMemorySize();
    if (!skia_rs_graphite_core_should_dump_resource_memory(
                static_cast<uint8_t>(this->ownership()), this->budgeted() == Budgeted::kYes,
                size, this->asTexture() != nullptr, dump->shouldDumpWrappedObjects(),
                dump->shouldDumpUnbudgetedObjects(), dump->shouldDumpSizelessObjects())) {
        return;
    }
    SkString name = rs_fmt_skstring([&](uint8_t* p, size_t cap) {
        return skia_rs_graphite_core_format_resource_dump_name(this->uniqueID().asUInt(), p, cap);
    });
    dump->dumpNumericValue(name.c_str(), "size", "bytes", size);
    dump->dumpStringValue(name.c_str(), "type", this->getResourceType());
    dump->dumpStringValue(name.c_str(), "label", this->getLabel().c_str());
    if (inPurgeableQueue) { dump->dumpNumericValue(name.c_str(), "purgeable_size", "bytes", size); }
    if (dump->shouldDumpWrappedObjects()) { dump->dumpWrappedState(name.c_str(), this->ownership() == Ownership::kWrapped); }
    if (dump->shouldDumpUnbudgetedObjects()) { dump->dumpBudgetedState(name.c_str(), this->budgeted() == Budgeted::kYes); }
    this->onDumpMemoryStatistics(dump, name.c_str());
}

Texture::Texture(const SharedContext* sc, SkISize dims, const TextureInfo& info, bool isTransient,
                 sk_sp<MutableTextureState> mutableState, Ownership ownership, std::string_view label)
        : Resource(sc, ownership, skia_rs_graphite_core_texture_initial_gpu_memory_size(
                           isTransient, isTransient ? 0 : ComputeSize(dims, info)), label)
        , fDimensions(dims), fInfo(info), fMutableState(std::move(mutableState)) {
    this->synchronizeBackendLabel();
}
Texture::~Texture() = default;
void Texture::setReleaseCallback(sk_sp<RefCntedCallback> cb) { fReleaseCallback = std::move(cb); }
void Texture::invokeReleaseProc() { fReleaseCallback.reset(); }
bool Texture::uploadDataOnHost(const UploadSource&) { SK_ABORT("Not implemented"); }
MutableTextureState* Texture::mutableState() const { return fMutableState.get(); }

void Texture::onDumpMemoryStatistics(SkTraceMemoryDump* dump, const char* dumpName) const {
    SkString dimsStr = rs_fmt_skstring([&](uint8_t* p, size_t cap) {
        return skia_rs_graphite_core_format_texture_dimensions(fDimensions.width(), fDimensions.height(), p, cap);
    });
    dump->dumpStringValue(dumpName, "dimensions", dimsStr.c_str());
    dump->dumpStringValue(dumpName, "textureInfo", fInfo.toString().c_str());
}

TextureProxy::TextureProxy(SkISize dims, const TextureInfo& info, Budgeted budgeted, std::string_view label)
        : SkPixelStorage(Type::kTextureProxy), fDimensions(dims), fInfo(info)
        , fBudgeted(budgeted), fVolatile(Volatile::kNo), fLabel(label) { SkASSERT(fInfo.isValid()); }

TextureProxy::TextureProxy(sk_sp<Texture> tex)
        : SkPixelStorage(Type::kTextureProxy), fDimensions(tex->dimensions()), fInfo(tex->textureInfo())
        , fBudgeted(tex->budgeted()), fVolatile(Volatile::kNo), fLabel(tex->getLabel())
        , fTexture(std::move(tex)) { SkASSERT(fInfo.isValid()); }

TextureProxy::TextureProxy(SkISize dims, const TextureInfo& info, Budgeted budgeted,
                           Volatile isVolatile, LazyInstantiateCallback&& cb)
        : SkPixelStorage(Type::kTextureProxy), fDimensions(dims), fInfo(info)
        , fBudgeted(budgeted), fVolatile(isVolatile), fLazyInstantiateCallback(std::move(cb)) {
    SkASSERT(fInfo.isValid() && fLazyInstantiateCallback);
}
TextureProxy::~TextureProxy() = default;

SkISize TextureProxy::dimensions() const {
    SkASSERT(!this->isFullyLazy() || this->isInstantiated());
    return this->isInstantiated() ? fTexture->dimensions() : fDimensions;
}
bool TextureProxy::isLazy() const { return SkToBool(fLazyInstantiateCallback); }
bool TextureProxy::isFullyLazy() const {
    bool r = skia_rs_graphite_core_texture_proxy_is_fully_lazy(fDimensions.width(), fDimensions.height());
    SkASSERT(!r || this->isLazy());
    return r;
}
bool TextureProxy::isVolatile() const {
    SkASSERT(fVolatile == Volatile::kNo || SkToBool(fLazyInstantiateCallback));
    return fVolatile == Volatile::kYes;
}
size_t TextureProxy::uninstantiatedGpuMemorySize() const { return ComputeSize(fDimensions, fInfo); }

bool TextureProxy::instantiate(ResourceProvider* rp) {
    SkASSERT(!this->isLazy());
    if (fTexture) { return true; }
    fTexture = rp->findOrCreateNonShareableTexture(fDimensions, fInfo, fLabel, fBudgeted);
    if (!fTexture) { return false; }
    SkDEBUGCODE(this->validateTexture(fTexture.get()));
    return true;
}

bool TextureProxy::lazyInstantiate(ResourceProvider* rp) {
    SkASSERT(this->isLazy());
    if (fTexture) { return true; }
    fTexture = fLazyInstantiateCallback(rp);
    if (!fTexture) { return false; }
    SkDEBUGCODE(this->validateTexture(fTexture.get()));
    return true;
}

bool TextureProxy::InstantiateIfNotLazy(ResourceProvider* rp, TextureProxy* p) {
    return p->isLazy() || p->instantiate(rp);
}

bool TextureProxy::InstantiateIfNotLazy(ScratchResourceManager* sm, TextureProxy* p) {
    if (p->isLazy() || p->isInstantiated()) { return true; }
    p->fTexture = sm->getScratchTexture(p->dimensions(), p->textureInfo(), p->fLabel);
    if (!p->fTexture) { return false; }
    SkDEBUGCODE(p->validateTexture(p->fTexture.get()));
    return true;
}

void TextureProxy::deinstantiate() {
    SkASSERT(fVolatile == Volatile::kYes && SkToBool(fLazyInstantiateCallback));
    fTexture.reset();
}
sk_sp<Texture> TextureProxy::refTexture() const { return fTexture; }
const Texture* TextureProxy::texture() const { return fTexture.get(); }

sk_sp<TextureProxy> TextureProxy::Make(const Caps* caps, ResourceProvider* rp, SkISize dims,
                                       const TextureInfo& info, Budgeted budgeted, std::string_view label) {
    if (!skia_rs_graphite_core_texture_proxy_info_and_size_valid(
                dims.width(), dims.height(), info.isValid(), caps->maxTextureSize())) {
        return nullptr;
    }
    sk_sp<TextureProxy> p{new TextureProxy(dims, info, budgeted, label)};
    if (skia_rs_graphite_core_texture_proxy_should_instantiate_on_make(budgeted == Budgeted::kYes) &&
        !p->instantiate(rp)) {
        return nullptr;
    }
    return p;
}

sk_sp<TextureProxy> TextureProxy::MakeLazy(const Caps* caps, SkISize dims, const TextureInfo& info,
                                           Budgeted budgeted, Volatile isVolatile, LazyInstantiateCallback&& cb) {
    if (!skia_rs_graphite_core_texture_proxy_info_and_size_valid(
                dims.width(), dims.height(), info.isValid(), caps->maxTextureSize())) {
        return nullptr;
    }
    return sk_sp<TextureProxy>(new TextureProxy(dims, info, budgeted, isVolatile, std::move(cb)));
}

sk_sp<TextureProxy> TextureProxy::MakeFullyLazy(const TextureInfo& info, Budgeted budgeted,
                                                Volatile isVolatile, LazyInstantiateCallback&& cb) {
    SkASSERT(info.isValid());
    return sk_sp<TextureProxy>(new TextureProxy(SkISize::Make(-1, -1), info, budgeted, isVolatile, std::move(cb)));
}

sk_sp<TextureProxy> TextureProxy::Wrap(sk_sp<Texture> tex) { return sk_sp<TextureProxy>(new TextureProxy(std::move(tex))); }

#ifdef SK_DEBUG
void TextureProxy::validateTexture(const Texture* tex) {
    SkASSERT(this->isFullyLazy() || fDimensions == tex->dimensions());
    SkASSERTF(fInfo.canBeFulfilledBy(tex->textureInfo()), "proxy->fInfo[%s] incompatible with texture->fInfo[%s]",
              fInfo.toString().c_str(), tex->textureInfo().toString().c_str());
}
#endif

Sampler::Sampler(const SharedContext* sc) : Resource(sc, Ownership::kOwned, 0) {}
Sampler::~Sampler() = default;

}  // namespace skgpu::graphite
