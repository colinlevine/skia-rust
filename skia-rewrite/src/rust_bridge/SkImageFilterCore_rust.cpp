/*
 * Safe Rust bridge for:
 *   src/core/SkImageFilter.cpp, SkImageFilterCache.cpp, SkLocalMatrixImageFilter.cpp
 * (Phase 1 Layer 4.4 skia-rs-imagefilters, GN target :core).
 */

#include "include/core/SkColorFilter.h"
#include "include/core/SkImage.h"
#include "include/core/SkImageFilter.h"
#include "include/core/SkImageInfo.h"
#include "include/core/SkM44.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkTypes.h"
#include "include/private/SkMutex.h"
#include "include/private/SkOnce.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkImageFilterCache.h"
#include "src/core/SkImageFilterTypes.h"
#include "src/core/SkImageFilter_Base.h"
#include "src/core/SkLocalMatrixImageFilter.h"
#include "src/core/SkPicturePriv.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkRectPriv.h"
#include "src/core/SkSpecialImage.h"
#include "src/core/SkTHash.h"
#include "src/core/SkWriteBuffer.h"
#include "src/effects/colorfilters/SkColorFilterBase.h"
#include "src/rust_bridge/gen/skia_rs_imagefilters.h"

#include <bit>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <utility>

struct LocalMatrixDecision {
    int32_t action;  // 0=Reject, 1=ReturnInput, 2=Create
    SkMatrix invLocal;
};

static_assert(sizeof(SkMatrix) == 40);
static_assert(sizeof(SkRect) == sizeof(Rect));
static_assert(sizeof(SkIRect) == sizeof(IRect));
static_assert(sizeof(SkImageFilterCacheKey) == 88);

namespace {
#ifndef SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
#define SKIA_RS_U_const_Matrix_anonymous_as_mat_const_SkMatrix_5d5786
inline const Matrix* as_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
inline const CacheKey* as_key(const SkImageFilterCacheKey* k) { return reinterpret_cast<const CacheKey*>(k); }
#ifndef SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
#define SKIA_RS_U_Rect_anonymous_to_rect_SkRect_2bb673
inline Rect to_rect(SkRect r) { return std::bit_cast<Rect>(r); }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_from_rect_Rect_4a3c10
#define SKIA_RS_U_SkRect_anonymous_from_rect_Rect_4a3c10
inline SkRect from_rect(Rect r) { return std::bit_cast<SkRect>(r); }
#endif
#ifndef SKIA_RS_U_IRect_anonymous_to_irect_SkIRect_c6f8b8
#define SKIA_RS_U_IRect_anonymous_to_irect_SkIRect_c6f8b8
inline IRect to_irect(SkIRect r) { return std::bit_cast<IRect>(r); }
#endif
#ifndef SKIA_RS_U_SkIRect_anonymous_from_irect_IRect_36dbea
#define SKIA_RS_U_SkIRect_anonymous_from_irect_IRect_36dbea
inline SkIRect from_irect(IRect r) { return std::bit_cast<SkIRect>(r); }
#endif
}  // namespace

// ============================================================================
// SkImageFilter & SkImageFilter_Base
// ============================================================================

int SkImageFilter::countInputs() const { return as_IFB(this)->fInputs.count(); }
const SkImageFilter* SkImageFilter::getInput(int i) const {
    SkASSERT(i < this->countInputs());
    return as_IFB(this)->fInputs[i].get();
}
bool SkImageFilter::isColorFilterNode(SkColorFilter** filterPtr) const {
    return as_IFB(this)->onIsColorFilterNode(filterPtr);
}

SkIRect SkImageFilter::filterBounds(const SkIRect& src, const SkMatrix& ctm,
                                    MapDirection direction, const SkIRect* inputRect) const {
    skif::Mapping mapping{SkM44(ctm)};
    if (kReverse_MapDirection == direction) {
        std::optional<skif::LayerSpace<SkIRect>> content;
        if (inputRect) content = skif::LayerSpace<SkIRect>(*inputRect);
        return SkIRect(as_IFB(this)->onGetInputLayerBounds(mapping, skif::LayerSpace<SkIRect>(src), content));
    }
    SkASSERT(!inputRect);
    auto output = as_IFB(this)->onGetOutputLayerBounds(mapping, skif::LayerSpace<SkIRect>(src));
    return output ? SkIRect(*output) : SkRectPriv::MakeILarge();
}

SkRect SkImageFilter::computeFastBounds(const SkRect& src) const {
    if (0 == this->countInputs()) return src;
    SkRect combined = this->getInput(0) ? this->getInput(0)->computeFastBounds(src) : src;
    for (int i = 1; i < this->countInputs(); i++) {
        const SkImageFilter* input = this->getInput(i);
        combined.join(input ? input->computeFastBounds(src) : src);
    }
    return combined;
}

bool SkImageFilter::canComputeFastBounds() const { return !as_IFB(this)->affectsTransparentBlack(); }

bool SkImageFilter_Base::affectsTransparentBlack() const {
    if (this->onAffectsTransparentBlack()) return true;
    if (this->ignoreInputsAffectsTransparentBlack()) return false;
    for (int i = 0; i < this->countInputs(); i++) {
        if (const SkImageFilter* input = this->getInput(i); input && as_IFB(input)->affectsTransparentBlack()) {
            return true;
        }
    }
    return false;
}

bool SkImageFilter::asAColorFilter(SkColorFilter** filterPtr) const {
    SkASSERT(filterPtr);
    if (!this->isColorFilterNode(filterPtr)) return false;
    if (this->getInput(0) || as_CFB(*filterPtr)->affectsTransparentBlack()) {
        (*filterPtr)->unref();
        return false;
    }
    return true;
}

sk_sp<SkImageFilter> SkImageFilter::makeWithLocalMatrix(const SkMatrix& matrix) const {
    return SkLocalMatrixImageFilter::Make(matrix, this->refMe());
}

SkImageFilter_Base::SkImageFilter_Base(SkSpan<const sk_sp<SkImageFilter>> inputs,
                                       std::optional<bool> usesSrc)
        : fUsesSrcInput(usesSrc.value_or(false)), fUniqueID(skia_rs_if_next_unique_id()) {
    const int n = SkToInt(inputs.size());
    fInputs.reset(n);
    for (int i = 0; i < n; ++i) {
        if (!usesSrc.has_value() && (!inputs[i] || as_IFB(inputs[i])->usesSource())) fUsesSrcInput = true;
        fInputs[i] = inputs[i];
    }
}

SkImageFilter_Base::SkImageFilter_Base(sk_sp<SkImageFilter> const* inputs, int inputCount,
                                       std::optional<bool> usesSrc)
        : SkImageFilter_Base(SK_UNSAFE_TODO(SkSpan<const sk_sp<SkImageFilter>>(inputs, SkToSizeT(inputCount))),
                             usesSrc) {}

SkImageFilter_Base::~SkImageFilter_Base() { SkImageFilterCache::Get()->purgeByImageFilter(this); }

std::pair<sk_sp<SkImageFilter>, std::optional<SkRect>>
SkImageFilter_Base::Unflatten(SkReadBuffer& buffer) {
    Common common;
    return common.unflatten(buffer, 1) ? std::pair{common.getInput(0), common.cropRect()}
                                       : std::pair<sk_sp<SkImageFilter>, std::optional<SkRect>>{nullptr, std::nullopt};
}

bool SkImageFilter_Base::Common::unflatten(SkReadBuffer& buffer, int expectedCount) {
    const int count = buffer.readInt();
    if (!buffer.validate(skia_rs_if_validate_common_input_count(count, expectedCount))) return false;
#if defined(SK_BUILD_FOR_FUZZER)
    if (count > 4) return false;
#endif
    SkASSERT(fInputs.empty());
    for (int i = 0; i < count; i++) {
        fInputs.push_back(buffer.readBool() ? buffer.readImageFilter() : nullptr);
        if (!buffer.isValid()) return false;
    }
    if (buffer.isVersionLT(SkPicturePriv::kRemoveDeprecatedCropRect)) {
        SkRect rect;
        buffer.readRect(&rect);
        if (!buffer.isValid()) return false;
        uint32_t flags = buffer.readUInt();
        if (!buffer.isValid()) return false;
        LegacyCropResult res = skia_rs_if_validate_legacy_crop(to_rect(rect), flags);
        if (!buffer.validate(res != LegacyCropResult_Invalid)) return false;
        if (res == LegacyCropResult_HasCrop) fCropRect = rect;
    }
    return buffer.isValid();
}

void SkImageFilter_Base::flatten(SkWriteBuffer& buffer) const {
    buffer.writeInt(fInputs.count());
    for (int i = 0; i < fInputs.count(); i++) {
        const SkImageFilter* input = this->getInput(i);
        buffer.writeBool(input != nullptr);
        if (input) buffer.writeFlattenable(input);
    }
}

skif::FilterResult SkImageFilter_Base::filterImage(const skif::Context& context) const {
    context.markVisitedImageFilter();
    skif::FilterResult result;
    if (context.desiredOutput().isEmpty() || !context.mapping().layerMatrix().isFinite()) return result;

    const bool srcInKey = fUsesSrcInput && context.source();
    SkImageFilterCacheKey key(fUniqueID, context.mapping().layerMatrix().asM33(),
                              SkIRect(context.desiredOutput()),
                              srcInKey ? context.source().image()->uniqueID() : SK_InvalidUniqueID,
                              srcInKey ? context.source().image()->subset() : SkIRect::MakeWH(0, 0));
    if (context.backend()->cache() && context.backend()->cache()->get(key, &result)) {
        context.markCacheHit();
        return result;
    }
    result = this->onFilterImage(context);
    if (context.backend()->cache()) context.backend()->cache()->set(key, this, result);
    return result;
}

sk_sp<SkImage> SkImageFilter_Base::makeImageWithFilter(
        sk_sp<skif::Backend> backend, sk_sp<SkImage> src, const SkIRect& subset,
        const SkIRect& clipBounds, SkIRect* outSubset, SkIPoint* offset) const {
    if (!outSubset || !offset || !src->bounds().contains(subset)) return nullptr;
    auto srcSpecial = backend->makeImage(subset, src);
    if (!srcSpecial) return nullptr;
    skif::Stats stats;
    const skif::Context ctx{std::move(backend), skif::Mapping(SkM44()),
                            skif::LayerSpace<SkIRect>(clipBounds),
                            skif::FilterResult(std::move(srcSpecial), skif::LayerSpace<SkIPoint>(subset.topLeft())),
                            src->imageInfo().colorSpace(), &stats};
    sk_sp<SkSpecialImage> result = this->filterImage(ctx).imageAndOffset(ctx, offset);
    stats.reportStats();
    if (!result) return nullptr;
    SkASSERT(clipBounds.contains(SkIRect::MakeXYWH(offset->fX, offset->fY, result->width(), result->height())));
    *outSubset = result->subset();
    return result->asImage();
}

skif::LayerSpace<SkIRect> SkImageFilter_Base::getInputBounds(
        const skif::Mapping& mapping, const skif::DeviceSpace<SkIRect>& desiredOutput,
        std::optional<skif::ParameterSpace<SkRect>> knownContentBounds) const {
    std::optional<skif::LayerSpace<SkIRect>> content;
    if (knownContentBounds) content = mapping.paramToLayer(*knownContentBounds).roundOut();
    return this->onGetInputLayerBounds(mapping, mapping.deviceToLayer(desiredOutput), content);
}

std::optional<skif::DeviceSpace<SkIRect>> SkImageFilter_Base::getOutputBounds(
        const skif::Mapping& mapping, const skif::ParameterSpace<SkRect>& contentBounds) const {
    auto out = this->onGetOutputLayerBounds(mapping, mapping.paramToLayer(contentBounds).roundOut());
    return out ? std::optional{mapping.layerToDevice(*out)} : std::nullopt;
}

SkImageFilter_Base::MatrixCapability SkImageFilter_Base::getCTMCapability() const {
    MatrixCapability result = this->onGetCTMCapability();
    for (int i = 0; i < this->countInputs(); ++i) {
        if (const auto* input = as_IFB(this->getInput(i))) {
            result = static_cast<MatrixCapability>(skia_rs_if_combine_ctm_capability(
                    static_cast<int32_t>(result), static_cast<int32_t>(input->getCTMCapability())));
        }
    }
    return result;
}

skif::LayerSpace<SkIRect> SkImageFilter_Base::getChildInputLayerBounds(
        int index, const skif::Mapping& mapping, const skif::LayerSpace<SkIRect>& desiredOutput,
        std::optional<skif::LayerSpace<SkIRect>> contentBounds) const {
    if (const SkImageFilter* child = this->getInput(index)) {
        return as_IFB(child)->onGetInputLayerBounds(mapping, desiredOutput, contentBounds);
    }
    SkIRect cb = contentBounds ? SkIRect(*contentBounds) : SkIRect::MakeEmpty();
    return skif::LayerSpace<SkIRect>(from_irect(skia_rs_if_child_input_layer_bounds_null(
            to_irect(SkIRect(desiredOutput)), contentBounds.has_value(), to_irect(cb))));
}

std::optional<skif::LayerSpace<SkIRect>> SkImageFilter_Base::getChildOutputLayerBounds(
        int index, const skif::Mapping& mapping,
        std::optional<skif::LayerSpace<SkIRect>> contentBounds) const {
    const SkImageFilter* child = this->getInput(index);
    return child ? as_IFB(child)->onGetOutputLayerBounds(mapping, contentBounds) : contentBounds;
}

skif::FilterResult SkImageFilter_Base::getChildOutput(int index, const skif::Context& ctx) const {
    const SkImageFilter* input = this->getInput(index);
    return input ? as_IFB(input)->filterImage(ctx) : ctx.source();
}

void SkImageFilter_Base::PurgeCache() {
    if (auto cache = SkImageFilterCache::Get(SkImageFilterCache::CreateIfNecessary::kNo)) cache->purge();
}

// ============================================================================
// SkImageFilterCache (backed by safe Rust LRU index)
// ============================================================================

namespace {
#ifdef SK_BUILD_FOR_IOS
enum { kDefaultCacheSize = 2 * 1024 * 1024 };
#else
enum { kDefaultCacheSize = 128 * 1024 * 1024 };
#endif

class CacheImpl final : public SkImageFilterCache {
public:
    explicit CacheImpl(size_t maxBytes) : fIndex(skia_rs_if_cache_create(maxBytes)) {}
    ~CacheImpl() override { skia_rs_if_cache_destroy(fIndex); fValues.reset(); }

    bool get(const SkImageFilterCacheKey& key, skif::FilterResult* result) const override {
        SkASSERT(result);
        SkAutoMutexExclusive mutex(fMutex);
        if (fValues.empty()) return false;
        uint64_t handle = 0;
        if (skia_rs_if_cache_get(fIndex, as_key(&key), &handle)) {
            if (const auto* found = fValues.find(handle)) { *result = *found; return true; }
        }
        return false;
    }

    void set(const SkImageFilterCacheKey& key, const SkImageFilter* filter,
             const skif::FilterResult& result) override {
        SkAutoMutexExclusive mutex(fMutex);
        const size_t bytes = result.image() ? result.image()->getSize() : 0;
        uint64_t handle = skia_rs_if_cache_set(
                fIndex, as_key(&key), reinterpret_cast<size_t>(filter), bytes, &OnEvict, this);
        fValues.set(handle, result);
    }

    void purge() override {
        SkAutoMutexExclusive mutex(fMutex);
        if (fValues.empty()) return;
        skia_rs_if_cache_purge(fIndex, &OnEvict, this);
    }

    void purgeByImageFilter(const SkImageFilter* filter) override {
        SkAutoMutexExclusive mutex(fMutex);
        if (fValues.empty()) return;
        skia_rs_if_cache_purge_by_filter(fIndex, reinterpret_cast<size_t>(filter), &OnEvict, this);
    }

    SkDEBUGCODE(int count() const override { return skia_rs_if_cache_count(fIndex); })

private:
    static void OnEvict(void* userData, uint64_t handle) {
        static_cast<CacheImpl*>(userData)->fValues.remove(handle);
    }
    mutable SkiaRsIfCache* fIndex;
    skia_private::THashMap<uint64_t, skif::FilterResult> fValues;
    mutable SkMutex fMutex;
};
}  // namespace

sk_sp<SkImageFilterCache> SkImageFilterCache::Create(size_t maxBytes) { return sk_make_sp<CacheImpl>(maxBytes); }

sk_sp<SkImageFilterCache> SkImageFilterCache::Get(CreateIfNecessary createIfNecessary) {
    static SkOnce once;
    static SkImageFilterCache* cache = nullptr;
    if (createIfNecessary == CreateIfNecessary::kNo) return sk_ref_sp(cache);
    once([] { cache = SkImageFilterCache::Create(kDefaultCacheSize).release(); });
    return sk_ref_sp(cache);
}

// ============================================================================
// SkLocalMatrixImageFilter
// ============================================================================

sk_sp<SkImageFilter> SkLocalMatrixImageFilter::Make(const SkMatrix& localMatrix,
                                                    sk_sp<SkImageFilter> input) {
    if (!input) return nullptr;
    LocalMatrixDecision d;
    skia_rs_if_validate_local_matrix(
            as_mat(&localMatrix), static_cast<int32_t>(as_IFB(input)->getCTMCapability()), &d);
    if (d.action == 1) return input;
    if (d.action == 2) return sk_sp<SkImageFilter>(new SkLocalMatrixImageFilter(localMatrix, d.invLocal, &input));
    return nullptr;
}

sk_sp<SkFlattenable> SkLocalMatrixImageFilter::CreateProc(SkReadBuffer& buffer) {
    SK_IMAGEFILTER_UNFLATTEN_COMMON(common, 1);
    SkMatrix lm;
    buffer.readMatrix(&lm);
    return Make(lm, common.getInput(0));
}

void SkLocalMatrixImageFilter::flatten(SkWriteBuffer& buffer) const {
    this->SkImageFilter_Base::flatten(buffer);
    buffer.writeMatrix(fLocalMatrix);
}

skif::Mapping SkLocalMatrixImageFilter::localMapping(const skif::Mapping& mapping) const {
    skif::Mapping m = mapping;
    m.concatLocal(fLocalMatrix);
    return m;
}

skif::FilterResult SkLocalMatrixImageFilter::onFilterImage(const skif::Context& ctx) const {
    return this->getChildOutput(0, ctx.withNewMapping(this->localMapping(ctx.mapping())));
}
skif::LayerSpace<SkIRect> SkLocalMatrixImageFilter::onGetInputLayerBounds(
        const skif::Mapping& mapping, const skif::LayerSpace<SkIRect>& desiredOutput,
        std::optional<skif::LayerSpace<SkIRect>> contentBounds) const {
    return this->getChildInputLayerBounds(0, this->localMapping(mapping), desiredOutput, contentBounds);
}
std::optional<skif::LayerSpace<SkIRect>> SkLocalMatrixImageFilter::onGetOutputLayerBounds(
        const skif::Mapping& mapping, std::optional<skif::LayerSpace<SkIRect>> contentBounds) const {
    return this->getChildOutputLayerBounds(0, this->localMapping(mapping), contentBounds);
}

SkRect SkLocalMatrixImageFilter::computeFastBounds(const SkRect& bounds) const {
    SkRect localBounds = from_rect(skia_rs_if_local_matrix_map_rect(as_mat(&fInvLocalMatrix), to_rect(bounds)));
    return from_rect(skia_rs_if_local_matrix_map_rect(
            as_mat(&fLocalMatrix), to_rect(this->getInput(0)->computeFastBounds(localBounds))));
}
