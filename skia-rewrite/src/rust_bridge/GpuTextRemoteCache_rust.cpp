/*
 * Safe Rust bridge for Phase 4A.2 `skia-rs-gpu-text` (Remote Glyph Cache):
 *   src/text/gpu/SkChromeRemoteGlyphCache.cpp
 * (GN target :gpu_shared)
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

struct RsSubRunControlParams {
    float min_distance_field_font_size;
    float max_distance_field_font_size;
    bool able_to_use_sdft;
    bool able_to_use_perspective_sdft;
    bool force_path_aa;
    bool use_bilerp;
};

struct RsReadFailureData {
    size_t memory_size;
    size_t bytes_read;
    uint64_t typeface_size;
    uint64_t strike_count;
    uint64_t glyph_images_count;
    uint64_t glyph_paths_count;
};

struct RsStrikeServerTracker;
struct RsStrikeDataReadState;
struct RsTypefaceIdMap;

extern "C" {

void skia_rs_gpu_text_remote_analysis_control(uint8_t platform,
                                              bool dft_support,
                                              bool use_device_independent_fonts,
                                              bool dft_persp_support,
                                              RsSubRunControlParams* out);

RsStrikeServerTracker* skia_rs_gpu_text_remote_server_tracker_new();
void skia_rs_gpu_text_remote_server_tracker_free(RsStrikeServerTracker* ptr);
void skia_rs_gpu_text_remote_server_set_max_entries(RsStrikeServerTracker* ptr, size_t count);
bool skia_rs_gpu_text_remote_server_register_typeface(RsStrikeServerTracker* ptr,
                                                      uint32_t typeface_id);
void skia_rs_gpu_text_remote_server_mark_pending(RsStrikeServerTracker* ptr, size_t strike_token);
bool skia_rs_gpu_text_remote_server_is_pending(const RsStrikeServerTracker* ptr,
                                               size_t strike_token);
void skia_rs_gpu_text_remote_server_clear_pending(RsStrikeServerTracker* ptr);
bool skia_rs_gpu_text_remote_server_is_over_max_entries(const RsStrikeServerTracker* ptr,
                                                        size_t current_map_size);
bool skia_rs_gpu_text_remote_server_should_evict(const RsStrikeServerTracker* ptr,
                                                 size_t current_map_size,
                                                 size_t strike_token,
                                                 bool handle_is_deleted);
bool skia_rs_gpu_text_remote_has_data_to_write(size_t strikes_with_pending_glyphs,
                                               size_t typefaces_to_send);

RsStrikeDataReadState* skia_rs_gpu_text_remote_read_state_new(size_t memory_size);
void skia_rs_gpu_text_remote_read_state_free(RsStrikeDataReadState* ptr);
void skia_rs_gpu_text_remote_read_state_set_typeface(RsStrikeDataReadState* ptr, int32_t idx);
void skia_rs_gpu_text_remote_read_state_set_strike(RsStrikeDataReadState* ptr, int32_t idx);
bool skia_rs_gpu_text_remote_read_state_validate_u32(RsStrikeDataReadState* ptr,
                                                     uint32_t value,
                                                     bool buf_valid,
                                                     uint8_t err_code);
bool skia_rs_gpu_text_remote_read_state_validate_bool(RsStrikeDataReadState* ptr,
                                                      bool value,
                                                      bool buf_valid);
bool skia_rs_gpu_text_remote_read_state_validate_new_strike_metrics(RsStrikeDataReadState* ptr,
                                                                    bool font_metrics_initialized);
void skia_rs_gpu_text_remote_read_state_build_failure(RsStrikeDataReadState* ptr,
                                                      size_t bytes_read,
                                                      RsReadFailureData* out);

RsTypefaceIdMap* skia_rs_gpu_text_remote_tf_map_new();
void skia_rs_gpu_text_remote_tf_map_free(RsTypefaceIdMap* ptr);
void skia_rs_gpu_text_remote_tf_map_insert(RsTypefaceIdMap* ptr,
                                           uint32_t server_id,
                                           uint32_t client_id);
bool skia_rs_gpu_text_remote_tf_map_translate(const RsTypefaceIdMap* ptr,
                                              uint32_t server_id,
                                              uint32_t* out_client_id);

}  // extern "C"

struct RsReadStateGuard {
    RsStrikeDataReadState* ptr;
    explicit RsReadStateGuard(size_t memorySize)
            : ptr(skia_rs_gpu_text_remote_read_state_new(memorySize)) {}
    ~RsReadStateGuard() { skia_rs_gpu_text_remote_read_state_free(ptr); }
    RsReadStateGuard(const RsReadStateGuard&) = delete;
    RsReadStateGuard& operator=(const RsReadStateGuard&) = delete;
};

// -- RemoteStrike ---------------------------------------------------------------------------------
class RemoteStrike final : public sktext::StrikeForGPU {
public:
    RemoteStrike(const SkStrikeSpec& strikeSpec,
                 std::unique_ptr<SkScalerContext> context,
                 SkDiscardableHandleId discardableHandleId)
            : fDescriptor{strikeSpec.descriptor()}
            , fDiscardableHandleId(discardableHandleId)
            , fRoundingSpec{context->isSubpixel(), context->computeAxisAlignmentForHText()}
            , fContext{std::move(context)}
            , fStrikeSpecTypefaceId(strikeSpec.typeface().uniqueID()) {
        SkASSERT(fDescriptor.getDesc() != nullptr);
        SkASSERT(fContext != nullptr);
    }
    ~RemoteStrike() override = default;

    void lock() override {}
    void unlock() override {}

    SkGlyphDigest digestFor(skglyph::ActionType actionType, SkPackedGlyphID packedGlyphID) override {
        SkGlyphDigest* digestPtr = fSentGlyphs.find(packedGlyphID);
        if (digestPtr != nullptr && digestPtr->actionFor(actionType) != GlyphAction::kUnset) {
            return *digestPtr;
        }

        SkGlyph* glyph;
        this->ensureScalerContext();
        switch (actionType) {
            case skglyph::kPath: {
                fPathsToSend.emplace_back(fContext->makeGlyph(packedGlyphID, &fAlloc));
                glyph = &fPathsToSend.back();
                break;
            }
            case skglyph::kDrawable: {
                fDrawablesToSend.emplace_back(fContext->makeGlyph(packedGlyphID, &fAlloc));
                glyph = &fDrawablesToSend.back();
                break;
            }
            default: {
                fMasksToSend.emplace_back(fContext->makeGlyph(packedGlyphID, &fAlloc));
                glyph = &fMasksToSend.back();
                break;
            }
        }

        if (digestPtr == nullptr) {
            digestPtr = fSentGlyphs.set(SkGlyphDigest{0, *glyph});
        }

        digestPtr->setActionFor(actionType, glyph, this);
        return *digestPtr;
    }

    bool prepareForImage(SkGlyph* glyph) override {
        this->ensureScalerContext();
        glyph->setImage(&fAlloc, fContext.get());
        return glyph->image() != nullptr;
    }

    bool prepareForPath(SkGlyph* glyph) override {
        this->ensureScalerContext();
        glyph->setPath(&fAlloc, fContext.get());
        return glyph->path() != nullptr;
    }

    bool prepareForDrawable(SkGlyph* glyph) override {
        this->ensureScalerContext();
        glyph->setDrawable(&fAlloc, fContext.get());
        return glyph->drawable() != nullptr;
    }

    void writePendingGlyphs(SkWriteBuffer& buffer) {
        SkASSERT(this->hasPendingGlyphs());

        buffer.writeUInt(fStrikeSpecTypefaceId);
        buffer.writeUInt(fDiscardableHandleId);
        fDescriptor.getDesc()->flatten(buffer);

        buffer.writeBool(fHaveSentFontMetrics);
        if (!fHaveSentFontMetrics) {
            SkFontMetrics fontMetrics;
            fContext->getFontMetrics(&fontMetrics);
            SkFontMetricsPriv::Flatten(buffer, fontMetrics);
            fHaveSentFontMetrics = true;
        }

        for (SkGlyph& glyph : fMasksToSend) {
            if (SkGlyphDigest::FitsInAtlas(glyph)) {
                this->prepareForImage(&glyph);
            }
        }
        for (SkGlyph& glyph : fPathsToSend) {
            this->prepareForPath(&glyph);
        }
        for (SkGlyph& glyph : fDrawablesToSend) {
            this->prepareForDrawable(&glyph);
        }

        SkStrike::FlattenGlyphsByType(buffer, fMasksToSend, fPathsToSend, fDrawablesToSend);

        fMasksToSend.clear();
        fPathsToSend.clear();
        fDrawablesToSend.clear();
        fAlloc.reset();
    }

    SkDiscardableHandleId discardableHandleId() const { return fDiscardableHandleId; }
    const SkDescriptor& getDescriptor() const override { return *fDescriptor.getDesc(); }
    void setStrikeSpec(const SkStrikeSpec& strikeSpec) { fStrikeSpec = &strikeSpec; }
    const SkGlyphPositionRoundingSpec& roundingSpec() const override { return fRoundingSpec; }
    sktext::SkStrikePromise strikePromise() override {
        return sktext::SkStrikePromise{*this->fStrikeSpec};
    }
    bool hasPendingGlyphs() const {
        return !fMasksToSend.empty() || !fPathsToSend.empty() || !fDrawablesToSend.empty();
    }
    void resetScalerContext() {
        fContext = nullptr;
        fStrikeSpec = nullptr;
    }

private:
    void ensureScalerContext() {
        if (fContext == nullptr) {
            fContext = fStrikeSpec->createScalerContext();
        }
    }

    const SkAutoDescriptor fDescriptor;
    const SkDiscardableHandleId fDiscardableHandleId;
    const SkGlyphPositionRoundingSpec fRoundingSpec;
    std::unique_ptr<SkScalerContext> fContext;
    SkTypefaceID fStrikeSpecTypefaceId;
    raw_ptr<const SkStrikeSpec> fStrikeSpec;
    bool fHaveSentFontMetrics{false};
    THashTable<SkGlyphDigest, SkPackedGlyphID, SkGlyphDigest> fSentGlyphs;
    std::vector<SkGlyph> fMasksToSend;
    std::vector<SkGlyph> fPathsToSend;
    std::vector<SkGlyph> fDrawablesToSend;
    SkArenaAllocWithReset fAlloc{256};
};

}  // namespace

// -- SkStrikeServerImpl ---------------------------------------------------------------------------
class SkStrikeServerImpl final : public sktext::StrikeForGPUCacheInterface {
public:
    explicit SkStrikeServerImpl(SkStrikeServer::DiscardableHandleManager* dhm)
            : fDiscardableHandleManager(dhm)
            , fTracker(skia_rs_gpu_text_remote_server_tracker_new()) {
        SkASSERT(fDiscardableHandleManager);
    }

    ~SkStrikeServerImpl() override { skia_rs_gpu_text_remote_server_tracker_free(fTracker); }

    void writeStrikeData(std::vector<uint8_t>* memory) {
        SkBinaryWriteBuffer buffer{nullptr, 0, {}};

        size_t strikesToSend = 0;
        fRemoteStrikesToSend.foreach([&](RemoteStrike* strike) {
            if (strike->hasPendingGlyphs()) {
                strikesToSend++;
            } else {
                strike->resetScalerContext();
            }
        });

        if (!skia_rs_gpu_text_remote_has_data_to_write(strikesToSend, fTypefacesToSend.size())) {
            fRemoteStrikesToSend.reset();
            skia_rs_gpu_text_remote_server_clear_pending(fTracker);
            return;
        }

        SkASSERT_RELEASE(SkTFitsIn<int>(fTypefacesToSend.size()));
        buffer.writeInt(fTypefacesToSend.size());
        for (const auto& typeface : fTypefacesToSend) {
            SkTypefaceProxyPrototype proto{typeface};
            proto.flatten(buffer);
        }
        fTypefacesToSend.clear();

        buffer.writeInt(strikesToSend);
        fRemoteStrikesToSend.foreach([&](RemoteStrike* strike) {
            if (strike->hasPendingGlyphs()) {
                strike->writePendingGlyphs(buffer);
                strike->resetScalerContext();
            }
        });
        fRemoteStrikesToSend.reset();
        skia_rs_gpu_text_remote_server_clear_pending(fTracker);

        auto data = buffer.snapshotAsData();
        memory->assign(data->bytes(), data->bytes() + data->size());
    }

    sk_sp<sktext::StrikeForGPU> findOrCreateScopedStrike(const SkStrikeSpec& strikeSpec) override {
        return this->getOrCreateCache(strikeSpec);
    }

    void setMaxEntriesInDescriptorMapForTesting(size_t count) {
        skia_rs_gpu_text_remote_server_set_max_entries(fTracker, count);
    }

    size_t remoteStrikeMapSizeForTesting() const { return fDescToRemoteStrike.size(); }

private:
    void checkForDeletedEntries() {
        auto it = fDescToRemoteStrike.begin();
        while (skia_rs_gpu_text_remote_server_is_over_max_entries(
                       fTracker, fDescToRemoteStrike.size()) &&
               it != fDescToRemoteStrike.end()) {
            RemoteStrike* strike = it->second.get();
            const size_t currentSize = fDescToRemoteStrike.size();
            const bool isDeleted =
                    fDiscardableHandleManager->isHandleDeleted(strike->discardableHandleId());
            if (skia_rs_gpu_text_remote_server_should_evict(
                        fTracker, currentSize, reinterpret_cast<size_t>(strike), isDeleted)) {
                it = fDescToRemoteStrike.erase(it);
                continue;
            }
            ++it;
        }
    }

    sk_sp<RemoteStrike> getOrCreateCache(const SkStrikeSpec& strikeSpec) {
        TRACE_EVENT1("skia",
                     "RecForDesc",
                     "rec",
                     TRACE_STR_COPY([&strikeSpec]() {
                         auto ptr = strikeSpec.descriptor().findEntry(kRec_SkDescriptorTag, nullptr);
                         SkScalerContextRec rec;
                         std::memcpy((void*)&rec, ptr, sizeof(rec));
                         return rec.dump();
                     }()
                                            .c_str()));

        if (auto it = fDescToRemoteStrike.find(&strikeSpec.descriptor());
            it != fDescToRemoteStrike.end()) {
            sk_sp<RemoteStrike> strike = it->second;
            strike->setStrikeSpec(strikeSpec);
            const size_t token = reinterpret_cast<size_t>(strike.get());
            if (skia_rs_gpu_text_remote_server_is_pending(fTracker, token)) {
                return strike;
            }

            bool locked = fDiscardableHandleManager->lockHandle(it->second->discardableHandleId());
            if (locked) {
                fRemoteStrikesToSend.add(strike.get());
                skia_rs_gpu_text_remote_server_mark_pending(fTracker, token);
                return strike;
            }

            fDescToRemoteStrike.erase(it);
        }

        const SkTypeface& typeface = strikeSpec.typeface();
        const SkTypefaceID typefaceId = typeface.uniqueID();
        if (skia_rs_gpu_text_remote_server_register_typeface(fTracker, typefaceId)) {
            fTypefacesToSend.emplace_back(typeface);
        }

        auto context = strikeSpec.createScalerContext();
        auto newHandle = fDiscardableHandleManager->createHandle();
        auto remoteStrike = sk_make_sp<RemoteStrike>(strikeSpec, std::move(context), newHandle);
        remoteStrike->setStrikeSpec(strikeSpec);
        fRemoteStrikesToSend.add(remoteStrike.get());
        skia_rs_gpu_text_remote_server_mark_pending(
                fTracker, reinterpret_cast<size_t>(remoteStrike.get()));
        auto d = &remoteStrike->getDescriptor();
        fDescToRemoteStrike[d] = remoteStrike;

        checkForDeletedEntries();

        return remoteStrike;
    }

    struct MapOps {
        size_t operator()(const SkDescriptor* key) const { return key->getChecksum(); }
        bool operator()(const SkDescriptor* lhs, const SkDescriptor* rhs) const {
            return *lhs == *rhs;
        }
    };

    using DescToRemoteStrike =
            std::unordered_map<const SkDescriptor*, sk_sp<RemoteStrike>, MapOps, MapOps>;
    DescToRemoteStrike fDescToRemoteStrike;
    const raw_ptr<SkStrikeServer::DiscardableHandleManager> fDiscardableHandleManager;
    RsStrikeServerTracker* fTracker;
    THashSet<RemoteStrike*> fRemoteStrikesToSend;
    std::vector<SkTypefaceProxyPrototype> fTypefacesToSend;
};

// -- GlyphTrackingDevice --------------------------------------------------------------------------
namespace {

class GlyphTrackingDevice final : public SkNoPixelsDevice {
public:
    GlyphTrackingDevice(const SkISize& dimensions,
                        const SkSurfaceProps& props,
                        SkStrikeServerImpl* server,
                        sk_sp<SkColorSpace> colorSpace,
                        sktext::gpu::SubRunControl subRunControl)
            : SkNoPixelsDevice(SkIRect::MakeSize(dimensions), props, std::move(colorSpace))
            , fStrikeServerImpl(server)
            , fSubRunControl(subRunControl) {
        SkASSERT(fStrikeServerImpl != nullptr);
    }

    sk_sp<SkDevice> createDevice(const CreateInfo& cinfo, const SkPaint*) override {
        const SkSurfaceProps surfaceProps =
                this->surfaceProps().cloneWithPixelGeometry(cinfo.fPixelGeometry);
        return sk_make_sp<GlyphTrackingDevice>(cinfo.fInfo.dimensions(),
                                               surfaceProps,
                                               fStrikeServerImpl,
                                               cinfo.fInfo.refColorSpace(),
                                               fSubRunControl);
    }

    SkStrikeDeviceInfo strikeDeviceInfo() const override {
        return {this->surfaceProps(), this->scalerContextFlags(), &fSubRunControl};
    }

protected:
    void onDrawGlyphRunList(SkCanvas*,
                            const sktext::GlyphRunList& glyphRunList,
                            const SkPaint& paint) override {
        SkMatrix drawMatrix = this->localToDevice();
        drawMatrix.preTranslate(glyphRunList.origin().x(), glyphRunList.origin().y());

        STSubRunAllocator<sizeof(SubRunContainer), alignof(SubRunContainer)> tempAlloc;
        auto container = SubRunContainer::MakeInAlloc(glyphRunList,
                                                      drawMatrix,
                                                      paint,
                                                      this->strikeDeviceInfo(),
                                                      fStrikeServerImpl,
                                                      &tempAlloc,
                                                      SubRunContainer::kStrikeCalculationsOnly,
                                                      "Cache Diff");
        SkASSERT(container->isEmpty());
    }

    sk_sp<sktext::gpu::Slug> convertGlyphRunListToSlug(const sktext::GlyphRunList& glyphRunList,
                                                       const SkPaint& paint) override {
        return sktext::gpu::MakeSlug(this->localToDevice(),
                                     glyphRunList,
                                     paint,
                                     this->strikeDeviceInfo(),
                                     fStrikeServerImpl);
    }

private:
    const raw_ptr<SkStrikeServerImpl> fStrikeServerImpl;
    const sktext::gpu::SubRunControl fSubRunControl;
};

}  // namespace

// -- SkStrikeServer -------------------------------------------------------------------------------
SkStrikeServer::SkStrikeServer(DiscardableHandleManager* dhm)
        : fImpl(new SkStrikeServerImpl{dhm}) {}

SkStrikeServer::~SkStrikeServer() = default;

std::unique_ptr<SkCanvas> SkStrikeServer::makeAnalysisCanvas(int width,
                                                             int height,
                                                             const SkSurfaceProps& props,
                                                             sk_sp<SkColorSpace> colorSpace,
                                                             bool DFTSupport,
                                                             bool DFTPerspSupport) {
#if !defined(SK_DISABLE_SDF_TEXT)
#if defined(SK_BUILD_FOR_ANDROID)
    constexpr uint8_t kPlatform = 1;
#elif defined(SK_BUILD_FOR_MAC)
    constexpr uint8_t kPlatform = 2;
#else
    constexpr uint8_t kPlatform = 0;
#endif
    RsSubRunControlParams cfg{};
    skia_rs_gpu_text_remote_analysis_control(
            kPlatform, DFTSupport, props.isUseDeviceIndependentFonts(), DFTPerspSupport, &cfg);
    auto control = sktext::gpu::SubRunControl{cfg.able_to_use_sdft,
                                              props.isUseDeviceIndependentFonts(),
                                              cfg.able_to_use_perspective_sdft,
                                              18.f,
                                              cfg.max_distance_field_font_size};
#else
    auto control = sktext::gpu::SubRunControl{};
#endif

    sk_sp<SkDevice> trackingDevice = sk_make_sp<GlyphTrackingDevice>(
            SkISize::Make(width, height), props, this->impl(), std::move(colorSpace), control);
    return std::make_unique<SkCanvas>(std::move(trackingDevice));
}

void SkStrikeServer::writeStrikeData(std::vector<uint8_t>* memory) {
    fImpl->writeStrikeData(memory);
}

SkStrikeServerImpl* SkStrikeServer::impl() { return fImpl.get(); }

void SkStrikeServer::setMaxEntriesInDescriptorMapForTesting(size_t count) {
    fImpl->setMaxEntriesInDescriptorMapForTesting(count);
}

size_t SkStrikeServer::remoteStrikeMapSizeForTesting() const {
    return fImpl->remoteStrikeMapSizeForTesting();
}

// -- DiscardableStrikePinner ----------------------------------------------------------------------
namespace {

class DiscardableStrikePinner : public SkStrikePinner {
public:
    DiscardableStrikePinner(SkDiscardableHandleId discardableHandleId,
                            sk_sp<SkStrikeClient::DiscardableHandleManager> manager)
            : fDiscardableHandleId(discardableHandleId), fManager(std::move(manager)) {}

    ~DiscardableStrikePinner() override = default;
    bool canDelete() override { return fManager->deleteHandle(fDiscardableHandleId); }
    void assertValid() override { fManager->assertHandleValid(fDiscardableHandleId); }

private:
    const SkDiscardableHandleId fDiscardableHandleId;
    sk_sp<SkStrikeClient::DiscardableHandleManager> fManager;
};

}  // namespace

// -- SkStrikeClientImpl ---------------------------------------------------------------------------
class SkStrikeClientImpl {
public:
    explicit SkStrikeClientImpl(sk_sp<SkStrikeClient::DiscardableHandleManager> discardableManager,
                                bool isLogging = true,
                                SkStrikeCache* strikeCache = nullptr)
            : fDiscardableHandleManager(std::move(discardableManager))
            , fStrikeCache{strikeCache ? strikeCache : SkStrikeCache::GlobalStrikeCache()}
            , fIsLogging{isLogging}
            , fTypefaceIdMap(skia_rs_gpu_text_remote_tf_map_new()) {}

    ~SkStrikeClientImpl() { skia_rs_gpu_text_remote_tf_map_free(fTypefaceIdMap); }

    bool readStrikeData(const volatile void* memory, size_t memorySize) {
        SkASSERT(memorySize != 0);
        SkASSERT(memory != nullptr);

        sk_sp<SkData> safeMemory =
                SkData::MakeWithCopy(const_cast<const void*>(memory), memorySize);

        SkReadBuffer buffer{safeMemory->data(), safeMemory->size()};
        buffer.setAllowSkSL(false);

        RsReadStateGuard readState{memorySize};

        auto postError = [&](int line) {
            SkDebugf("Read Error Posted %s : %d", __FILE__, line);
            RsReadFailureData rsData{};
            skia_rs_gpu_text_remote_read_state_build_failure(
                    readState.ptr, buffer.offset(), &rsData);
            SkStrikeClient::DiscardableHandleManager::ReadFailureData data{
                    rsData.memory_size,
                    rsData.bytes_read,
                    rsData.typeface_size,
                    rsData.strike_count,
                    rsData.glyph_images_count,
                    rsData.glyph_paths_count};
            fDiscardableHandleManager->notifyReadFailure(data);
        };

        const int typefaceCount = buffer.readInt();
        int curTypeface = 0;
        for (; curTypeface < typefaceCount; ++curTypeface) {
            skia_rs_gpu_text_remote_read_state_set_typeface(readState.ptr, curTypeface);
            auto proto = SkTypefaceProxyPrototype::MakeFromBuffer(buffer);
            if (proto) {
                this->addTypeface(proto.value());
            } else {
                postError(__LINE__);
                return false;
            }
        }
        skia_rs_gpu_text_remote_read_state_set_typeface(readState.ptr, curTypeface);

        const int strikeCount = buffer.readInt();
        for (int curStrike = 0; curStrike < strikeCount; ++curStrike) {
            skia_rs_gpu_text_remote_read_state_set_strike(readState.ptr, curStrike);

            const SkTypefaceID serverTypefaceID = buffer.readUInt();
            if (!skia_rs_gpu_text_remote_read_state_validate_u32(
                        readState.ptr, serverTypefaceID, buffer.isValid(), 2)) {
                postError(__LINE__);
                return false;
            }

            const SkDiscardableHandleId discardableHandleID = buffer.readUInt();
            if (!skia_rs_gpu_text_remote_read_state_validate_u32(
                        readState.ptr, discardableHandleID, buffer.isValid(), 3)) {
                postError(__LINE__);
                return false;
            }

            std::optional<SkAutoDescriptor> serverDescriptor =
                    SkAutoDescriptor::MakeFromBuffer(buffer);
            if (!buffer.validate(serverDescriptor.has_value())) {
                postError(__LINE__);
                return false;
            }

            const bool fontMetricsInitialized = buffer.readBool();
            if (!skia_rs_gpu_text_remote_read_state_validate_bool(
                        readState.ptr, fontMetricsInitialized, buffer.isValid())) {
                postError(__LINE__);
                return false;
            }

            std::optional<SkFontMetrics> fontMetrics;
            if (!fontMetricsInitialized) {
                fontMetrics = SkFontMetricsPriv::MakeFromBuffer(buffer);
                if (!fontMetrics || !buffer.isValid()) {
                    postError(__LINE__);
                    return false;
                }
            }

            auto* clientTypeface = fServerTypefaceIdToTypeface.find(serverTypefaceID);
            if (clientTypeface == nullptr) {
                postError(__LINE__);
                return false;
            }

            if (!this->translateTypefaceID(&serverDescriptor.value())) {
                postError(__LINE__);
                return false;
            }

            SkDescriptor* clientDescriptor = serverDescriptor->getDesc();
            auto strike = fStrikeCache->findStrike(*clientDescriptor);

            if (strike == nullptr) {
                if (!skia_rs_gpu_text_remote_read_state_validate_new_strike_metrics(
                            readState.ptr, fontMetricsInitialized)) {
                    postError(__LINE__);
                    return false;
                }
                SkStrikeSpec strikeSpec{*clientDescriptor, *clientTypeface};
                strike = fStrikeCache->createStrike(
                        strikeSpec,
                        &fontMetrics.value(),
                        std::make_unique<DiscardableStrikePinner>(
                                discardableHandleID, fDiscardableHandleManager));
            }

            strike->verifyPinnedStrike();

            if (!strike->mergeFromBuffer(buffer)) {
                postError(__LINE__);
                return false;
            }
        }

        return true;
    }

    bool translateTypefaceID(SkAutoDescriptor* toChange) const {
        SkDescriptor& descriptor = *toChange->getDesc();
        {
            uint32_t size;
            void* ptr = const_cast<void*>(descriptor.findEntry(kRec_SkDescriptorTag, &size));
            SkScalerContextRec rec;
            if (!ptr || size != sizeof(rec)) {
                return false;
            }
            std::memcpy((void*)&rec, ptr, size);
            uint32_t clientId = 0;
            if (!skia_rs_gpu_text_remote_tf_map_translate(
                        fTypefaceIdMap, rec.fTypefaceID, &clientId)) {
                return false;
            }
            rec.fTypefaceID = clientId;
            std::memcpy(ptr, &rec, size);
        }
        descriptor.computeChecksum();
        return true;
    }

    sk_sp<SkTypeface> retrieveTypefaceUsingServerID(SkTypefaceID typefaceID) const {
        auto* tfPtr = fServerTypefaceIdToTypeface.find(typefaceID);
        return tfPtr != nullptr ? *tfPtr : nullptr;
    }

private:
    sk_sp<SkTypeface> addTypeface(const SkTypefaceProxyPrototype& typefaceProto) {
        sk_sp<SkTypeface>* typeface =
                fServerTypefaceIdToTypeface.find(typefaceProto.serverTypefaceID());
        if (typeface != nullptr) {
            return *typeface;
        }

        auto newTypeface = sk_make_sp<SkTypefaceProxy>(
                typefaceProto, fDiscardableHandleManager, fIsLogging);
        fServerTypefaceIdToTypeface.set(typefaceProto.serverTypefaceID(), newTypeface);
        skia_rs_gpu_text_remote_tf_map_insert(
                fTypefaceIdMap, typefaceProto.serverTypefaceID(), newTypeface->uniqueID());
        return newTypeface;
    }

    THashMap<SkTypefaceID, sk_sp<SkTypeface>> fServerTypefaceIdToTypeface;
    sk_sp<SkStrikeClient::DiscardableHandleManager> fDiscardableHandleManager;
    const raw_ptr<SkStrikeCache> fStrikeCache;
    const bool fIsLogging;
    RsTypefaceIdMap* fTypefaceIdMap;
};

// -- SkStrikeClient -------------------------------------------------------------------------------
SkStrikeClient::SkStrikeClient(sk_sp<DiscardableHandleManager> discardableManager,
                               bool isLogging,
                               SkStrikeCache* strikeCache)
        : fImpl{new SkStrikeClientImpl{std::move(discardableManager), isLogging, strikeCache}} {}

SkStrikeClient::~SkStrikeClient() = default;

bool SkStrikeClient::readStrikeData(const volatile void* memory, size_t memorySize) {
    return fImpl->readStrikeData(memory, memorySize);
}

sk_sp<SkTypeface> SkStrikeClient::retrieveTypefaceUsingServerIDForTest(
        SkTypefaceID typefaceID) const {
    return fImpl->retrieveTypefaceUsingServerID(typefaceID);
}

bool SkStrikeClient::translateTypefaceID(SkAutoDescriptor* descriptor) const {
    return fImpl->translateTypefaceID(descriptor);
}

sk_sp<sktext::gpu::Slug> SkStrikeClient::deserializeSlugForTest(const void* data,
                                                                size_t size) const {
    return sktext::gpu::Slug::Deserialize(data, size, this);
}
