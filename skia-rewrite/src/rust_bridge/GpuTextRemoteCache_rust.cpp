/*
 * Thin C++ bridge for `skia-rs-gpu-text` Remote Glyph Cache (`SkChromeRemoteGlyphCache.cpp`).
 */
#include "include/private/chromium/SkChromeRemoteGlyphCache.h"
#include "include/core/SkCanvas.h"
#include "include/core/SkColorSpace.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPicture.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkSize.h"
#include "include/core/SkString.h"
#include "include/core/SkSurfaceProps.h"
#include "include/core/SkTypeface.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/Slug.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkDescriptor.h"
#include "src/core/SkDevice.h"
#include "src/core/SkFontMetricsPriv.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkStrike.h"
#include "src/core/SkStrikeCache.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkTHash.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkTypeface_remote.h"
#include "src/core/SkWriteBuffer.h"
#include "src/partition_alloc/raw_ptr.h"
#include "src/rust_bridge/gen/skia_rs_gpu_text.h"
#include "src/text/GlyphRun.h"
#include "src/text/StrikeForGPU.h"
#include "src/text/gpu/SubRunAllocator.h"
#include "src/text/gpu/SubRunContainer.h"
#include "src/text/gpu/SubRunControl.h"
#include "src/text/gpu/TextBlob.h"
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <optional>
#include <unordered_map>
#include <utility>
#include <vector>
class SkPaint;
using namespace skia_private;
using namespace sktext;
using namespace sktext::gpu;
using namespace skglyph;

namespace {
struct RsReadStateGuard {
    StrikeDataReadState* ptr;
    explicit RsReadStateGuard(size_t sz) : ptr(skia_rs_gpu_text_remote_read_state_new(sz)) {}
    ~RsReadStateGuard() { skia_rs_gpu_text_remote_read_state_free(ptr); }
    RsReadStateGuard(const RsReadStateGuard&) = delete;
    RsReadStateGuard& operator=(const RsReadStateGuard&) = delete;
};

class RemoteStrike final : public sktext::StrikeForGPU {
public: RemoteStrike(const SkStrikeSpec& strikeSpec, std::unique_ptr<SkScalerContext> context,
                 SkDiscardableHandleId discardableHandleId) : fDescriptor{strikeSpec.descriptor()}
            , fDiscardableHandleId(discardableHandleId)
            , fRoundingSpec{context->isSubpixel(), context->computeAxisAlignmentForHText()}
            , fContext{std::move(context)}
            , fStrikeSpecTypefaceId(strikeSpec.typeface().uniqueID()) {
        SkASSERT(fDescriptor.getDesc() != nullptr && fContext != nullptr);
    }
    void lock() override {}
    void unlock() override {}
    SkGlyphDigest digestFor(skglyph::ActionType actionType, SkPackedGlyphID packedGlyphID) override {
        SkGlyphDigest* digestPtr = fSentGlyphs.find(packedGlyphID);
        if (digestPtr && digestPtr->actionFor(actionType) != GlyphAction::kUnset) { return *digestPtr; }
        this->ensureScalerContext();
        auto& vec = actionType == skglyph::kPath     ? fPathsToSend
                  : actionType == skglyph::kDrawable ? fDrawablesToSend : fMasksToSend;
        vec.emplace_back(fContext->makeGlyph(packedGlyphID, &fAlloc));
        SkGlyph* glyph = &vec.back();
        if (!digestPtr) { digestPtr = fSentGlyphs.set(SkGlyphDigest{0, *glyph}); }
        digestPtr->setActionFor(actionType, glyph, this);
        return *digestPtr;
    }
    bool prepareForImage(SkGlyph* g) override { this->ensureScalerContext(); g->setImage(&fAlloc, fContext.get()); return g->image() != nullptr; }
    bool prepareForPath(SkGlyph* g) override { this->ensureScalerContext(); g->setPath(&fAlloc, fContext.get()); return g->path() != nullptr; }
    bool prepareForDrawable(SkGlyph* g) override { this->ensureScalerContext(); g->setDrawable(&fAlloc, fContext.get()); return g->drawable() != nullptr; }
    void writePendingGlyphs(SkWriteBuffer& buffer) {
        SkASSERT(this->hasPendingGlyphs());
        buffer.writeUInt(fStrikeSpecTypefaceId);
        buffer.writeUInt(fDiscardableHandleId);
        fDescriptor.getDesc()->flatten(buffer);
        buffer.writeBool(fHaveSentFontMetrics);
        if (!fHaveSentFontMetrics) {
            SkFontMetrics fm;
            fContext->getFontMetrics(&fm);
            SkFontMetricsPriv::Flatten(buffer, fm);
            fHaveSentFontMetrics = true;
        }
        for (SkGlyph& g : fMasksToSend) { if (SkGlyphDigest::FitsInAtlas(g)) { this->prepareForImage(&g); } }
        for (SkGlyph& g : fPathsToSend) { this->prepareForPath(&g); }
        for (SkGlyph& g : fDrawablesToSend) { this->prepareForDrawable(&g); }
        SkStrike::FlattenGlyphsByType(buffer, fMasksToSend, fPathsToSend, fDrawablesToSend);
        fMasksToSend.clear();
        fPathsToSend.clear();
        fDrawablesToSend.clear();
        fAlloc.reset();
    }
    SkDiscardableHandleId discardableHandleId() const { return fDiscardableHandleId; }
    const SkDescriptor& getDescriptor() const override { return *fDescriptor.getDesc(); }
    void setStrikeSpec(const SkStrikeSpec& s) { fStrikeSpec = &s; }
    const SkGlyphPositionRoundingSpec& roundingSpec() const override { return fRoundingSpec; }
    sktext::SkStrikePromise strikePromise() override { return sktext::SkStrikePromise{*fStrikeSpec}; }
    bool hasPendingGlyphs() const {
        return !fMasksToSend.empty() || !fPathsToSend.empty() || !fDrawablesToSend.empty();
    }
    void resetScalerContext() { fContext = nullptr; fStrikeSpec = nullptr; }
private: void ensureScalerContext() { if (!fContext) { fContext = fStrikeSpec->createScalerContext(); } }
    const SkAutoDescriptor fDescriptor;
    const SkDiscardableHandleId fDiscardableHandleId;
    const SkGlyphPositionRoundingSpec fRoundingSpec;
    std::unique_ptr<SkScalerContext> fContext;
    SkTypefaceID fStrikeSpecTypefaceId;
    raw_ptr<const SkStrikeSpec> fStrikeSpec;
    bool fHaveSentFontMetrics{false};
    THashTable<SkGlyphDigest, SkPackedGlyphID, SkGlyphDigest> fSentGlyphs;
    std::vector<SkGlyph> fMasksToSend, fPathsToSend, fDrawablesToSend;
    SkArenaAllocWithReset fAlloc{256};
};
}  // namespace

class SkStrikeServerImpl final : public sktext::StrikeForGPUCacheInterface {
public: explicit SkStrikeServerImpl(SkStrikeServer::DiscardableHandleManager* dhm) : fDiscardableHandleManager(dhm)
            , fTracker(skia_rs_gpu_text_remote_server_tracker_new()) { SkASSERT(fDiscardableHandleManager); }
    ~SkStrikeServerImpl() override { skia_rs_gpu_text_remote_server_tracker_free(fTracker); }
    void writeStrikeData(std::vector<uint8_t>* memory) {
        SkBinaryWriteBuffer buffer{nullptr, 0, {}};
        size_t strikesToSend = 0;
        fRemoteStrikesToSend.foreach([&](RemoteStrike* s) {
            if (s->hasPendingGlyphs()) { ++strikesToSend; } else { s->resetScalerContext(); }
        });
        if (!skia_rs_gpu_text_remote_has_data_to_write(strikesToSend, fTypefacesToSend.size())) {
            fRemoteStrikesToSend.reset();
            skia_rs_gpu_text_remote_server_clear_pending(fTracker);
            return;
        }
        SkASSERT_RELEASE(SkTFitsIn<int>(fTypefacesToSend.size()));
        buffer.writeInt(fTypefacesToSend.size());
        for (const auto& tf : fTypefacesToSend) { SkTypefaceProxyPrototype{tf}.flatten(buffer); }
        fTypefacesToSend.clear();
        buffer.writeInt(strikesToSend);
        fRemoteStrikesToSend.foreach([&](RemoteStrike* s) {
            if (s->hasPendingGlyphs()) { s->writePendingGlyphs(buffer); s->resetScalerContext(); }
        });
        fRemoteStrikesToSend.reset();
        skia_rs_gpu_text_remote_server_clear_pending(fTracker);
        auto data = buffer.snapshotAsData();
        memory->assign(data->bytes(), data->bytes() + data->size());
    }
    sk_sp<sktext::StrikeForGPU> findOrCreateScopedStrike(const SkStrikeSpec& s) override {
        return this->getOrCreateCache(s);
    }
    void setMaxEntriesInDescriptorMapForTesting(size_t count) {
        skia_rs_gpu_text_remote_server_set_max_entries(fTracker, count);
    }
    size_t remoteStrikeMapSizeForTesting() const { return fDescToRemoteStrike.size(); }
private: void checkForDeletedEntries() {
        for (auto it = fDescToRemoteStrike.begin();
             skia_rs_gpu_text_remote_server_is_over_max_entries(fTracker, fDescToRemoteStrike.size()) &&
             it != fDescToRemoteStrike.end();) {
            RemoteStrike* s = it->second.get();
            bool del = fDiscardableHandleManager->isHandleDeleted(s->discardableHandleId());
            if (skia_rs_gpu_text_remote_server_should_evict(
                        fTracker, fDescToRemoteStrike.size(), reinterpret_cast<size_t>(s), del)) {
                it = fDescToRemoteStrike.erase(it);
            } else { ++it; }
        }
    }
    sk_sp<RemoteStrike> getOrCreateCache(const SkStrikeSpec& strikeSpec) {
        if (auto it = fDescToRemoteStrike.find(&strikeSpec.descriptor());
            it != fDescToRemoteStrike.end()) {
            sk_sp<RemoteStrike> strike = it->second;
            strike->setStrikeSpec(strikeSpec);
            const size_t tok = reinterpret_cast<size_t>(strike.get());
            if (skia_rs_gpu_text_remote_server_is_pending(fTracker, tok)) { return strike; }
            if (fDiscardableHandleManager->lockHandle(strike->discardableHandleId())) {
                fRemoteStrikesToSend.add(strike.get());
                skia_rs_gpu_text_remote_server_mark_pending(fTracker, tok);
                return strike;
            }
            fDescToRemoteStrike.erase(it);
        }
        const SkTypeface& typeface = strikeSpec.typeface();
        if (skia_rs_gpu_text_remote_server_register_typeface(fTracker, typeface.uniqueID())) {
            fTypefacesToSend.emplace_back(typeface);
        }
        auto remoteStrike = sk_make_sp<RemoteStrike>(strikeSpec, strikeSpec.createScalerContext(),
                fDiscardableHandleManager->createHandle());
        remoteStrike->setStrikeSpec(strikeSpec);
        fRemoteStrikesToSend.add(remoteStrike.get());
        skia_rs_gpu_text_remote_server_mark_pending(fTracker, reinterpret_cast<size_t>(remoteStrike.get()));
        fDescToRemoteStrike[&remoteStrike->getDescriptor()] = remoteStrike;
        checkForDeletedEntries();
        return remoteStrike;
    }
    struct MapOps {
        size_t operator()(const SkDescriptor* k) const { return k->getChecksum(); }
        bool operator()(const SkDescriptor* a, const SkDescriptor* b) const { return *a == *b; }
    };
    std::unordered_map<const SkDescriptor*, sk_sp<RemoteStrike>, MapOps, MapOps> fDescToRemoteStrike;
    const raw_ptr<SkStrikeServer::DiscardableHandleManager> fDiscardableHandleManager;
    StrikeServerTracker* fTracker;
    THashSet<RemoteStrike*> fRemoteStrikesToSend;
    std::vector<SkTypefaceProxyPrototype> fTypefacesToSend;
};

namespace {
class GlyphTrackingDevice final : public SkNoPixelsDevice {
public: GlyphTrackingDevice(const SkISize& dim, const SkSurfaceProps& props,
                        SkStrikeServerImpl* server, sk_sp<SkColorSpace> cs, SubRunControl ctrl)
            : SkNoPixelsDevice(SkIRect::MakeSize(dim), props, std::move(cs))
            , fStrikeServerImpl(server), fSubRunControl(ctrl) { SkASSERT(fStrikeServerImpl != nullptr); }
    sk_sp<SkDevice> createDevice(const CreateInfo& ci, const SkPaint*) override {
        return sk_make_sp<GlyphTrackingDevice>(ci.fInfo.dimensions(),
                this->surfaceProps().cloneWithPixelGeometry(ci.fPixelGeometry),
                fStrikeServerImpl, ci.fInfo.refColorSpace(), fSubRunControl);
    }
    SkStrikeDeviceInfo strikeDeviceInfo() const override {
        return {this->surfaceProps(), this->scalerContextFlags(), &fSubRunControl};
    }
protected: void onDrawGlyphRunList(SkCanvas*, const sktext::GlyphRunList& list, const SkPaint& paint) override {
        SkMatrix m = this->localToDevice();
        m.preTranslate(list.origin().x(), list.origin().y());
        STSubRunAllocator<sizeof(SubRunContainer), alignof(SubRunContainer)> alloc;
        auto c = SubRunContainer::MakeInAlloc(list, m, paint, this->strikeDeviceInfo(), fStrikeServerImpl, &alloc,
                                              SubRunContainer::kStrikeCalculationsOnly, "Cache Diff");
        SkASSERT(c->isEmpty());
    }
    sk_sp<sktext::gpu::Slug> convertGlyphRunListToSlug(const sktext::GlyphRunList& list,
                                                       const SkPaint& paint) override {
        return sktext::gpu::MakeSlug(this->localToDevice(), list, paint, this->strikeDeviceInfo(), fStrikeServerImpl);
    }
private: const raw_ptr<SkStrikeServerImpl> fStrikeServerImpl;
    const SubRunControl fSubRunControl;
};

class DiscardableStrikePinner : public SkStrikePinner {
public: DiscardableStrikePinner(SkDiscardableHandleId id, sk_sp<SkStrikeClient::DiscardableHandleManager> mgr)
            : fId(id), fManager(std::move(mgr)) {}
    bool canDelete() override { return fManager->deleteHandle(fId); }
    void assertValid() override { fManager->assertHandleValid(fId); }
private: const SkDiscardableHandleId fId;
    sk_sp<SkStrikeClient::DiscardableHandleManager> fManager;
};
}  // namespace

SkStrikeServer::SkStrikeServer(DiscardableHandleManager* dhm) : fImpl(new SkStrikeServerImpl{dhm}) {}
SkStrikeServer::~SkStrikeServer() = default;
std::unique_ptr<SkCanvas> SkStrikeServer::makeAnalysisCanvas(int width, int height, const SkSurfaceProps& props,
                                                             sk_sp<SkColorSpace> colorSpace, bool DFTSupport,
                                                             bool DFTPerspSupport) {
#if !defined(SK_DISABLE_SDF_TEXT)
#if defined(SK_BUILD_FOR_ANDROID)
    constexpr uint8_t kPlatform = 1;
#elif defined(SK_BUILD_FOR_MAC)
    constexpr uint8_t kPlatform = 2;
#else
    constexpr uint8_t kPlatform = 0;
#endif
    auto cfg = skia_rs_gpu_text_remote_analysis_control(
            kPlatform, DFTSupport, props.isUseDeviceIndependentFonts(), DFTPerspSupport);
    SubRunControl control{cfg.able_to_use_sdft, props.isUseDeviceIndependentFonts(),
                          cfg.able_to_use_perspective_sdft, 18.f, cfg.max_distance_field_font_size};
#else
    SubRunControl control{};
#endif
    return std::make_unique<SkCanvas>(sk_make_sp<GlyphTrackingDevice>(
            SkISize::Make(width, height), props, this->impl(), std::move(colorSpace), control));
}

void SkStrikeServer::writeStrikeData(std::vector<uint8_t>* m) { fImpl->writeStrikeData(m); }
SkStrikeServerImpl* SkStrikeServer::impl() { return fImpl.get(); }
void SkStrikeServer::setMaxEntriesInDescriptorMapForTesting(size_t n) {
    fImpl->setMaxEntriesInDescriptorMapForTesting(n);
}
size_t SkStrikeServer::remoteStrikeMapSizeForTesting() const { return fImpl->remoteStrikeMapSizeForTesting(); }
class SkStrikeClientImpl {
public: explicit SkStrikeClientImpl(sk_sp<SkStrikeClient::DiscardableHandleManager> mgr,
                                bool isLogging = true, SkStrikeCache* cache = nullptr)
            : fDiscardableHandleManager(std::move(mgr))
            , fStrikeCache{cache ? cache : SkStrikeCache::GlobalStrikeCache()}
            , fIsLogging{isLogging}
            , fTypefaceIdMap(skia_rs_gpu_text_remote_tf_map_new()) {}
    ~SkStrikeClientImpl() { skia_rs_gpu_text_remote_tf_map_free(fTypefaceIdMap); }
    bool readStrikeData(const volatile void* memory, size_t memorySize) {
        SkASSERT(memorySize != 0 && memory != nullptr);
        sk_sp<SkData> safeMemory = SkData::MakeWithCopy(const_cast<const void*>(memory), memorySize);
        SkReadBuffer buffer{safeMemory->data(), safeMemory->size()};
        buffer.setAllowSkSL(false);
        RsReadStateGuard rs{memorySize};
        auto fail = [&](int line) {
            SkDebugf("Read Error Posted %s : %d", __FILE__, line);
            auto d = skia_rs_gpu_text_remote_read_state_build_failure(rs.ptr, buffer.offset());
            fDiscardableHandleManager->notifyReadFailure({d.memory_size, d.bytes_read, d.typeface_size, d.strike_count,
                     d.glyph_images_count, d.glyph_paths_count});
            return false;
        };
        const int typefaceCount = buffer.readInt();
        int curTypeface = 0;
        for (; curTypeface < typefaceCount; ++curTypeface) {
            skia_rs_gpu_text_remote_read_state_set_typeface(rs.ptr, curTypeface);
            auto proto = SkTypefaceProxyPrototype::MakeFromBuffer(buffer);
            if (!proto) { return fail(__LINE__); }
            this->addTypeface(proto.value());
        }
        skia_rs_gpu_text_remote_read_state_set_typeface(rs.ptr, curTypeface);
        const int strikeCount = buffer.readInt();
        for (int curStrike = 0; curStrike < strikeCount; ++curStrike) {
            skia_rs_gpu_text_remote_read_state_set_strike(rs.ptr, curStrike);
            const SkTypefaceID serverTypefaceID = buffer.readUInt();
            if (!skia_rs_gpu_text_remote_read_state_validate_u32(rs.ptr, serverTypefaceID, buffer.isValid(), 2)) { return fail(__LINE__); }
            const SkDiscardableHandleId handleID = buffer.readUInt();
            if (!skia_rs_gpu_text_remote_read_state_validate_u32(rs.ptr, handleID, buffer.isValid(), 3)) { return fail(__LINE__); }
            auto serverDesc = SkAutoDescriptor::MakeFromBuffer(buffer);
            if (!buffer.validate(serverDesc.has_value())) { return fail(__LINE__); }
            const bool fmInit = buffer.readBool();
            if (!skia_rs_gpu_text_remote_read_state_validate_bool(rs.ptr, fmInit, buffer.isValid())) { return fail(__LINE__); }
            std::optional<SkFontMetrics> fm;
            if (!fmInit) {
                fm = SkFontMetricsPriv::MakeFromBuffer(buffer);
                if (!fm || !buffer.isValid()) { return fail(__LINE__); }
            }
            auto* clientTf = fServerTypefaceIdToTypeface.find(serverTypefaceID);
            if (!clientTf || !this->translateTypefaceID(&serverDesc.value())) { return fail(__LINE__); }
            SkDescriptor* clientDesc = serverDesc->getDesc();
            auto strike = fStrikeCache->findStrike(*clientDesc);
            if (!strike) {
                if (!skia_rs_gpu_text_remote_read_state_validate_new_strike_metrics(rs.ptr, fmInit)) {
                    return fail(__LINE__);
                }
                strike = fStrikeCache->createStrike(SkStrikeSpec{*clientDesc, *clientTf}, &fm.value(),
                        std::make_unique<DiscardableStrikePinner>(handleID, fDiscardableHandleManager));
            }
            strike->verifyPinnedStrike();
            if (!strike->mergeFromBuffer(buffer)) { return fail(__LINE__); }
        }
        return true;
    }
    bool translateTypefaceID(SkAutoDescriptor* toChange) const {
        SkDescriptor& desc = *toChange->getDesc();
        uint32_t size = 0;
        void* ptr = const_cast<void*>(desc.findEntry(kRec_SkDescriptorTag, &size));
        SkScalerContextRec rec;
        if (!ptr || size != sizeof(rec)) { return false; }
        std::memcpy((void*)&rec, ptr, size);
        uint32_t clientId = 0;
        if (!skia_rs_gpu_text_remote_tf_map_translate(fTypefaceIdMap, rec.fTypefaceID, &clientId)) { return false; }
        rec.fTypefaceID = clientId;
        std::memcpy(ptr, &rec, size);
        desc.computeChecksum();
        return true;
    }
    sk_sp<SkTypeface> retrieveTypefaceUsingServerID(SkTypefaceID id) const {
        auto* p = fServerTypefaceIdToTypeface.find(id);
        return p ? *p : nullptr;
    }
private: sk_sp<SkTypeface> addTypeface(const SkTypefaceProxyPrototype& proto) {
        if (auto* tf = fServerTypefaceIdToTypeface.find(proto.serverTypefaceID())) { return *tf; }
        auto newTf = sk_make_sp<SkTypefaceProxy>(proto, fDiscardableHandleManager, fIsLogging);
        fServerTypefaceIdToTypeface.set(proto.serverTypefaceID(), newTf);
        skia_rs_gpu_text_remote_tf_map_insert(fTypefaceIdMap, proto.serverTypefaceID(), newTf->uniqueID());
        return newTf;
    }
    THashMap<SkTypefaceID, sk_sp<SkTypeface>> fServerTypefaceIdToTypeface;
    sk_sp<SkStrikeClient::DiscardableHandleManager> fDiscardableHandleManager;
    const raw_ptr<SkStrikeCache> fStrikeCache;
    const bool fIsLogging;
    TypefaceIdTranslationMap* fTypefaceIdMap;
};

SkStrikeClient::SkStrikeClient(sk_sp<DiscardableHandleManager> mgr, bool isLogging, SkStrikeCache* cache)
        : fImpl{new SkStrikeClientImpl{std::move(mgr), isLogging, cache}} {}
SkStrikeClient::~SkStrikeClient() = default;
bool SkStrikeClient::readStrikeData(const volatile void* m, size_t sz) { return fImpl->readStrikeData(m, sz); }
sk_sp<SkTypeface> SkStrikeClient::retrieveTypefaceUsingServerIDForTest(SkTypefaceID id) const {
    return fImpl->retrieveTypefaceUsingServerID(id);
}
bool SkStrikeClient::translateTypefaceID(SkAutoDescriptor* d) const { return fImpl->translateTypefaceID(d); }
sk_sp<sktext::gpu::Slug> SkStrikeClient::deserializeSlugForTest(const void* d, size_t sz) const {
    return sktext::gpu::Slug::Deserialize(d, sz, this);
}
