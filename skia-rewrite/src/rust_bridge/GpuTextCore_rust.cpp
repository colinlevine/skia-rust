/*
 * Thin C++ bridge for `skia-rs-gpu-text` core files (`src/text/gpu/`).
 */
#include "include/core/SkFlattenable.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkScalar.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMath.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "include/private/chromium/SkChromeRemoteGlyphCache.h"
#include "src/core/SkArenaAlloc.h"
#include "src/core/SkDistanceFieldGen.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkMaskFilterBase.h"
#include "src/core/SkNoDestructor.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkStrike.h"
#include "src/core/SkStrikeCache.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkTraceEvent.h"
#include "src/core/SkWriteBuffer.h"
#include "src/gpu/MaskFormat.h"
#include "src/rust_bridge/gen/skia_rs_gpu_text.h"
#include "src/text/StrikeForGPU.h"
#include "src/text/gpu/DistanceFieldAdjustTable.h"
#include "src/text/gpu/GlyphVector.h"
#include "src/text/gpu/SDFMaskFilter.h"
#include "src/text/gpu/StrikeCache.h"
#include "src/text/gpu/SubRunAllocator.h"
#include "src/text/gpu/SubRunContainer.h"
#include "src/text/gpu/SubRunControl.h"
#include "src/text/gpu/VertexFiller.h"
#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <new>
#include <optional>
#include <tuple>
#include <utility>
using namespace skia_private;

static_assert(sizeof(SkMatrix) == sizeof(Matrix) && sizeof(SkRect) == sizeof(Rect) &&
              sizeof(SkPoint) == sizeof(SkiaRsPoint));
namespace {
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
#define SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
inline const Matrix* rs_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
#ifndef SKIA_RS_U_SkMatrix_anonymous_sk_mat_const_Matrix_0d7942
#define SKIA_RS_U_SkMatrix_anonymous_sk_mat_const_Matrix_0d7942
inline SkMatrix sk_mat(const Matrix& m) {
    SkMatrix out;
    std::memcpy(static_cast<void*>(&out), &m, sizeof(SkMatrix));
    return out;
}
#endif
#ifndef SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_2e79d8
#define SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_2e79d8
inline Rect rs_rect(SkRect r) { return {r.fLeft, r.fTop, r.fRight, r.fBottom}; }
#endif
#ifndef SKIA_RS_U_SkRect_anonymous_sk_rect_Rect_136254
#define SKIA_RS_U_SkRect_anonymous_sk_rect_Rect_136254
inline SkRect sk_rect(Rect r) { return {r.left, r.top, r.right, r.bottom}; }
#endif
}  // namespace

namespace sktext::gpu {
// 1. DistanceFieldAdjustTable
SkScalar* build_distance_adjust_table(SkScalar deviceGamma) {
    int width = 0, height = 0;
    size_t size = SkScalerContext::GetGammaLUTSize(SK_GAMMA_CONTRAST, deviceGamma, &width, &height);
    SkASSERT(8 == height);
    SkScalar* table = new SkScalar[height];
    AutoTArray<uint8_t> data((int)size);
    if (!SkScalerContext::GetGammaLUTData(SK_GAMMA_CONTRAST, deviceGamma, data.get())) {
        skia_rs_gpu_text_build_distance_adjust_table(nullptr, 0, width, height, table);
    } else { skia_rs_gpu_text_build_distance_adjust_table(data.get(), size, width, height, table); }
    return table;
}

const DistanceFieldAdjustTable* DistanceFieldAdjustTable::Get() {
    static const SkNoDestructor<DistanceFieldAdjustTable> dfat;
    return dfat.get();
}

DistanceFieldAdjustTable::DistanceFieldAdjustTable() : fTable(build_distance_adjust_table(SK_GAMMA_EXPONENT))
        , fGammaCorrectTable(build_distance_adjust_table(SK_Scalar1)) {}
// 2. SDFMaskFilter
#if !defined(SK_DISABLE_SDF_TEXT)
class SDFMaskFilterImpl : public SkMaskFilterBase {
public: SkMask::Format getFormat() const override { return SkMask::kSDF_Format; }
    bool filterMask(SkMaskBuilder* dst, const SkMask& src, const SkMatrix&, SkIPoint* margin) const override {
        size_t dstSize = skia_rs_gpu_text_sdf_validate_dst_size(
                static_cast<uint8_t>(src.fFormat), src.fBounds.width(), src.fBounds.height());
        if (dstSize == 0) {
            if (src.fFormat == SkMask::kA8_Format || src.fFormat == SkMask::kBW_Format ||
                src.fFormat == SkMask::kLCD16_Format) {
                dst->image() = nullptr;
                dst->bounds().setEmpty();
            }
            return false;
        }
        *dst = SkMaskBuilder::PrepareDestination(SK_DistanceFieldPad, SK_DistanceFieldPad, src);
        dst->format() = SkMask::kSDF_Format;
        if (margin) { margin->set(SK_DistanceFieldPad, SK_DistanceFieldPad); }
        if (src.fImage == nullptr) { return true; }
        if (dst->fImage == nullptr) { dst->bounds().setEmpty(); return false; }
        if (!skia_rs_gpu_text_sdf_generate_mask(static_cast<uint8_t>(src.fFormat), dst->image(), dstSize, src.fImage,
                    src.computeImageSize(), src.fBounds.width(), src.fBounds.height(), src.fRowBytes)) {
            SkMaskBuilder::FreeImage(dst->image());
            dst->image() = nullptr;
            dst->bounds().setEmpty();
            return false;
        }
        return true;
    }
    SkMaskFilterBase::Type type() const override { return SkMaskFilterBase::Type::kSDF; }
    void computeFastBounds(const SkRect& src, SkRect* dst) const override {
        *dst = sk_rect(skia_rs_gpu_text_sdf_compute_fast_bounds(rs_rect(src)));
    }
private: SK_FLATTENABLE_HOOKS(SDFMaskFilterImpl)
};

sk_sp<SkFlattenable> SDFMaskFilterImpl::CreateProc(SkReadBuffer&) { return SDFMaskFilter::Make(); }
sk_sp<SkMaskFilter> SDFMaskFilter::Make() { return sk_sp<SkMaskFilter>(new SDFMaskFilterImpl()); }
#endif

// 3. SubRunAllocator / BagOfBytes
BagOfBytes::BagOfBytes(char* bytes, size_t size, size_t firstHeapAllocation)
        : fFibProgression(size, firstHeapAllocation) {
    SkASSERT_RELEASE(size < kMaxByteSize && firstHeapAllocation < kMaxByteSize);
    if (bytes && skia_rs_gpu_text_bag_can_use_initial_block(
                         reinterpret_cast<size_t>(bytes), size, sizeof(Block), kMaxAlignment)) {
        this->setupBytesAndCapacity(bytes, size);
        new (fEndByte) Block(nullptr, nullptr);
    }
}
BagOfBytes::BagOfBytes(size_t firstHeapAllocation) : BagOfBytes(nullptr, 0, firstHeapAllocation) {}
BagOfBytes::~BagOfBytes() {
    Block* cursor = reinterpret_cast<Block*>(fEndByte.get());
    fEndByte = nullptr;
    while (cursor != nullptr) {
        char* toDelete = cursor->fBlockStart;
        cursor = cursor->fPrevious;
        delete[] toDelete;
    }
}
BagOfBytes::Block::Block(char* previous, char* startOfBlock)
        : fBlockStart{startOfBlock}, fPrevious{reinterpret_cast<Block*>(previous)} {}
void* BagOfBytes::alignedBytes(int size, int alignment) {
    SkASSERT_RELEASE(skia_rs_gpu_text_bag_validate_aligned_bytes(size, alignment, kMaxAlignment));
    return this->allocateBytes(size, alignment);
}

void BagOfBytes::setupBytesAndCapacity(char* bytes, int size) {
    BlockLayout layout = skia_rs_gpu_text_bag_compute_block_layout(
            reinterpret_cast<size_t>(bytes), size, sizeof(Block), kMaxAlignment);
    fEndByte = reinterpret_cast<char*>(layout.end_byte_addr);
    fCapacity = layout.capacity;
}

void BagOfBytes::needMoreBytes(int requestedSize, int alignment) {
    const int size = skia_rs_gpu_text_bag_next_heap_block_size(
            requestedSize, fFibProgression.nextBlockSize(), kAllocationAlignment, sizeof(Block), kMaxAlignment);
    SkASSERT_RELEASE(size > 0);
    char* const bytes = new char[size];
    char* const prev = fEndByte;
    this->setupBytesAndCapacity(bytes, size);
    new (fEndByte) Block{prev, bytes};
    fCapacity = skia_rs_gpu_text_bag_align_capacity(fCapacity, alignment);
    SkASSERT(fCapacity >= requestedSize);
}

SubRunAllocator::SubRunAllocator(char* bytes, int size, int firstHeapAllocation)
        : fAlloc{bytes, SkTo<size_t>(size), SkTo<size_t>(firstHeapAllocation)} {
    SkASSERT_RELEASE(SkTFitsIn<size_t>(size) && SkTFitsIn<size_t>(firstHeapAllocation));
}
SubRunAllocator::SubRunAllocator(int firstHeapAllocation) : SubRunAllocator(nullptr, 0, firstHeapAllocation) {}
void* SubRunAllocator::alignedBytes(int unsafeSize, int unsafeAlignment) {
    return fAlloc.alignedBytes(unsafeSize, unsafeAlignment);
}

// 4. SubRunControl
#if !defined(SK_DISABLE_SDF_TEXT)
SkScalar SubRunControl::MinSDFTRange(bool useSDFTForSmallText, SkScalar min) {
    return skia_rs_gpu_text_min_sdft_range(useSDFTForSmallText, min);
}

SubRunControl::SubRunControl(bool ableToUseSDFT, bool useSDFTForSmallText,
                             bool useSDFTForPerspectiveText, SkScalar min, SkScalar max,
                             bool forcePathAA, bool useBilerp)
        : fMinDistanceFieldFontSize{MinSDFTRange(useSDFTForSmallText, min)}
        , fMaxDistanceFieldFontSize{max}
        , fAbleToUseSDFT{ableToUseSDFT}
        , fAbleToUsePerspectiveSDFT{useSDFTForPerspectiveText}
        , fForcePathAA{forcePathAA}
        , fUseBilerp{useBilerp} { SkASSERT_RELEASE(0 < min && min <= max); }
bool SubRunControl::isSDFT(SkScalar approximateDeviceTextSize, const SkPaint& paint, const SkMatrix& matrix) const {
    return skia_rs_gpu_text_control_is_sdft({fMinDistanceFieldFontSize, fMaxDistanceFieldFontSize, fAbleToUseSDFT,
             fAbleToUsePerspectiveSDFT, fForcePathAA, fUseBilerp},
            approximateDeviceTextSize, static_cast<uint8_t>(paint.getStyle()),
            paint.getStrokeWidth(), paint.getMaskFilter() != nullptr, matrix.hasPerspective());
}

std::tuple<SkFont, SkScalar, SDFTMatrixRange> SubRunControl::getSDFFont(
        const SkFont& font, const SkMatrix& viewMatrix, const SkPoint& textLoc) const {
#ifdef SK_BUILD_FOR_MAC
    constexpr bool kIsMac = true;
#else
    constexpr bool kIsMac = false;
#endif
    SdfFontSpec spec = skia_rs_gpu_text_control_get_sdf_font_spec(
            {fMinDistanceFieldFontSize, fMaxDistanceFieldFontSize, fAbleToUseSDFT,
             fAbleToUsePerspectiveSDFT, fForcePathAA, fUseBilerp}, font.getSize(),
            SkFontPriv::ApproximateTransformedTextSize(font, viewMatrix, textLoc), kIsMac);
    SkFont dfFont{font};
    dfFont.setSize(spec.df_mask_size);
    dfFont.setForceAutoHinting(false);
    dfFont.setHinting(SkFontHinting::kNormal);
    dfFont.setSubpixel(false);
    dfFont.setEdging(SkFont::Edging::kAntiAlias);
    return {dfFont, spec.strike_to_source_scale, SDFTMatrixRange{spec.matrix_range.min, spec.matrix_range.max}};
}

bool SDFTMatrixRange::matrixInRange(const SkMatrix& matrix) const {
    return skia_rs_gpu_text_sdft_range_matrix_in_range(fMatrixMin, fMatrixMax, rs_mat(&matrix));
}
bool SDFTMatrixRange::isValid() const { return skia_rs_gpu_text_sdft_range_is_valid(fMatrixMin, fMatrixMax); }
void SDFTMatrixRange::flatten(SkWriteBuffer& buffer) const {
    buffer.writeScalar(fMatrixMin);
    buffer.writeScalar(fMatrixMax);
}
SDFTMatrixRange SDFTMatrixRange::MakeFromBuffer(SkReadBuffer& buffer) {
    SkScalar min = buffer.readScalar(), max = buffer.readScalar();
    SDFTMatrixRange range{min, max};
    return buffer.validate(range.isValid()) ? range : SDFTMatrixRange{0, 0};
}
#endif

bool SubRunControl::isDirect(SkScalar approximateDeviceTextSize, const SkPaint& paint, const SkMatrix& matrix) const {
#if !defined(SK_DISABLE_SDF_TEXT)
    SubRunControlParams params{fMinDistanceFieldFontSize, fMaxDistanceFieldFontSize,
                               fAbleToUseSDFT, fAbleToUsePerspectiveSDFT, fForcePathAA, fUseBilerp};
    constexpr bool kSdfDisabled = false;
#else
    SubRunControlParams params{0.0f, 0.0f, false, false, fForcePathAA, fUseBilerp};
    constexpr bool kSdfDisabled = true;
#endif
    return skia_rs_gpu_text_control_is_direct(params, approximateDeviceTextSize, static_cast<uint8_t>(paint.getStyle()),
            paint.getStrokeWidth(), paint.getMaskFilter() != nullptr, matrix.hasPerspective(), kSdfDisabled);
}

// 5. VertexFiller
bool VertexFiller::ValidDirectPosition(SkPoint pt) { return skia_rs_gpu_text_vf_valid_direct_position(pt.x(), pt.y()); }

VertexFiller::VertexFiller(skgpu::MaskFormat maskFormat, const SkMatrix& creationMatrix,
                           SkRect creationBounds, SkSpan<const SkPoint> leftTop, bool canDrawDirect)
        : fMaskFormat{maskFormat}, fCanDrawDirect{canDrawDirect}, fCreationMatrix{creationMatrix}
        , fCreationBounds{creationBounds}, fLeftTop{leftTop} {}
VertexFiller VertexFiller::Make(skgpu::MaskFormat maskType, const SkMatrix& creationMatrix,
                                SkRect creationBounds, SkSpan<const SkPoint> positions,
                                SubRunAllocator* alloc, FillerType fillerType) {
    SkSpan<SkPoint> leftTop = alloc->makePODSpan<SkPoint>(positions);
#if defined(SK_DEBUG)
    if (fillerType == kIsDirect) {
        for (const SkPoint& pt : leftTop) { SkASSERT(ValidDirectPosition(pt)); }
    }
#endif
    return VertexFiller{maskType, creationMatrix, creationBounds, leftTop, fillerType == kIsDirect};
}

SkMatrix VertexFiller::viewDifference(const SkMatrix& positionMatrix) const {
    return sk_mat(skia_rs_gpu_text_vf_view_difference(rs_mat(&fCreationMatrix), rs_mat(&positionMatrix)));
}

std::tuple<bool, SkVector> VertexFiller::CanUseDirect(const SkMatrix& creationMatrix, const SkMatrix& positionMatrix) {
    auto r = skia_rs_gpu_text_vf_can_use_direct(rs_mat(&creationMatrix), rs_mat(&positionMatrix));
    return {r.can_use_direct, SkVector{r.offset.x, r.offset.y}};
}

bool VertexFiller::isLCD() const { return skia_rs_gpu_text_vf_is_lcd(static_cast<int32_t>(fMaskFormat)); }
std::tuple<bool, SkRect> VertexFiller::deviceRectAndCheckTransform(const SkMatrix& positionMatrix) const {
    auto r = skia_rs_gpu_text_vf_device_rect_and_check_transform(
            fCanDrawDirect, rs_mat(&fCreationMatrix), rs_rect(fCreationBounds), rs_mat(&positionMatrix));
    return {r.is_direct, sk_rect(r.device_rect)};
}

std::tuple<SkRect, SkMatrix> VertexFiller::boundsAndDeviceMatrix(const SkMatrix& localToDevice, SkPoint drawOrigin,
                                                                 bool supportBilerpAtlas) const {
    auto r = skia_rs_gpu_text_vf_bounds_and_device_matrix(
            fCanDrawDirect, rs_mat(&fCreationMatrix), rs_rect(fCreationBounds),
            rs_mat(&localToDevice), {drawOrigin.fX, drawOrigin.fY}, supportBilerpAtlas);
    return {sk_rect(r.bounds), sk_mat(r.device_matrix)};
}

// 6. GlyphVector
GlyphVector::GlyphVector(SkStrikePromise&& strikePromise, SkSpan<GlyphBytes> glyphs)
        : fStrikePromise{std::move(strikePromise)}, fGlyphs{glyphs} { SkASSERT(!fGlyphs.empty()); }
GlyphVector::GlyphVector(GlyphVector&& that) : fStrikePromise{std::move(that.fStrikePromise)}, fGlyphs{that.fGlyphs} {
    SkASSERT(!that.hasBackendData());
}

GlyphVector::~GlyphVector() {
    if (this->hasBackendData()) { fBackendDataReleaser(fBackendDataBytes.data()); }
}

GlyphVector GlyphVector::Make(SkStrikePromise&& promise, SkSpan<const SkPackedGlyphID> packedIDs,
                              SubRunAllocator* alloc) {
    SkASSERT(!packedIDs.empty());
    int count = SkToInt(packedIDs.size());
    GlyphBytes* glyphs = alloc->makePODArray<GlyphBytes, GlyphVector_Concepts::kMaxGlyphTypeSize>(count);
    for (int i = 0; i < count; i++) { *reinterpret_cast<SkPackedGlyphID*>(glyphs[i].data()) = packedIDs[i]; }
    return GlyphVector{std::move(promise), SkSpan{glyphs, count}};
}

std::optional<GlyphVector> GlyphVector::MakeFromBuffer(SkReadBuffer& buffer, const SkStrikeClient* client,
                                                       SubRunAllocator* alloc) {
    auto promise = SkStrikePromise::MakeFromBuffer(buffer, client, SkStrikeCache::GlobalStrikeCache());
    if (!buffer.validate(promise.has_value())) { return std::nullopt; }
    int32_t glyphCount = buffer.read32();
    static_assert(sizeof(GlyphBytes) >= sizeof(uint32_t));
    if (!buffer.validate(skia_rs_gpu_text_glyph_vector_validate_deserial(
                glyphCount, sizeof(GlyphBytes), buffer.available()))) { return std::nullopt; }
    GlyphBytes* glyphs = alloc->makePODArray<GlyphBytes>(glyphCount);
    for (int i = 0; i < glyphCount; i++) {
        *reinterpret_cast<SkPackedGlyphID*>(glyphs[i].data()) = SkPackedGlyphID(buffer.readUInt());
    }
    return GlyphVector{std::move(promise.value()), SkSpan{glyphs, glyphCount}};
}

void GlyphVector::flatten(SkWriteBuffer& buffer) const {
    SkASSERT(!fGlyphs.empty());
    fStrikePromise.flatten(buffer);
    buffer.write32(SkTo<int32_t>(fGlyphs.size()));
    for (const auto& g : fGlyphs) {
        SkPackedGlyphID id = this->hasBackendData() ? fGetGlyphID(g.data())
                : *reinterpret_cast<const SkPackedGlyphID*>(g.data());
        buffer.writeUInt(id.value());
    }
}

// 7. StrikeCache
void TextStrikeBase::addMemoryUsed(size_t bytes) {
    fMemoryUsed += bytes;
    if (!fRemoved) { fStrikeCache->fTotalMemoryUsed += bytes; }
}
StrikeCache::~StrikeCache() { this->freeAll(); }
void StrikeCache::freeAll() { this->internalPurge(fTotalMemoryUsed); }
size_t StrikeCache::internalPurge(size_t minBytesNeeded) {
    StrikePurgePlan plan = skia_rs_gpu_text_strike_cache_purge_plan(
            fTotalMemoryUsed, fCacheSizeLimit, minBytesNeeded, fCacheCount, fCacheCountLimit);
    if (plan.count_needed == 0 && plan.bytes_needed == 0) { return 0; }
    TRACE_EVENT2_ALWAYS("skia.gpu.cache", "StrikeCache::internalPurge",
                        "totalMemoryUsed", fTotalMemoryUsed, "cacheCount", fCacheCount);
    size_t bytesFreed = 0;
    int countFreed = 0;
    for (TextStrikeBase* strike = fTail;
         strike != nullptr && (bytesFreed < plan.bytes_needed || countFreed < plan.count_needed);) {
        TextStrikeBase* prev = strike->fPrev;
        bytesFreed += strike->fMemoryUsed;
        ++countFreed;
        this->internalRemoveStrike(strike);
        strike = prev;
    }
    this->validate();
    return bytesFreed;
}

void StrikeCache::internalAttachToHead(sk_sp<TextStrikeBase> strike) {
    SkASSERT(fCache.find(strike->getDescriptor()) == nullptr);
    TextStrikeBase* strikePtr = strike.get();
    fCache.set(std::move(strike));
    SkASSERT(nullptr == strikePtr->fPrev && nullptr == strikePtr->fNext);
    fCacheCount += 1;
    fTotalMemoryUsed += strikePtr->fMemoryUsed;
    if (fHead != nullptr) { fHead->fPrev = strikePtr; strikePtr->fNext = fHead; }
    if (fTail == nullptr) { fTail = strikePtr; }
    fHead = strikePtr;
}

void StrikeCache::internalRemoveStrike(TextStrikeBase* strike) {
    SkASSERT(fCacheCount > 0);
    fCacheCount -= 1;
    fTotalMemoryUsed -= strike->fMemoryUsed;
    (strike->fPrev ? strike->fPrev->fNext : fHead) = strike->fNext;
    (strike->fNext ? strike->fNext->fPrev : fTail) = strike->fPrev;
    strike->fPrev = strike->fNext = nullptr;
    strike->fRemoved = true;
    fCache.remove(strike->getDescriptor());
}

void StrikeCache::validate() const {
#ifdef SK_DEBUG
    size_t bytes = 0;
    int count = 0;
    for (const TextStrikeBase* s = fHead; s != nullptr; s = s->fNext) {
        bytes += s->fMemoryUsed;
        ++count;
        SkASSERT(fCache.findOrNull(s->getDescriptor()) != nullptr);
    }
    SkASSERT(fCacheCount == count && fTotalMemoryUsed == bytes);
#endif
}

const SkDescriptor& StrikeCache::HashTraits::GetKey(const sk_sp<TextStrikeBase>& strike) {
    return strike->fStrikeSpec.descriptor();
}
uint32_t StrikeCache::HashTraits::Hash(const SkDescriptor& descriptor) { return descriptor.getChecksum(); }
}  // namespace sktext::gpu

namespace sktext {
std::optional<SkStrikePromise> SkStrikePromise::MakeFromBuffer(SkReadBuffer& buffer, const SkStrikeClient* client,
                                                               SkStrikeCache* strikeCache) {
    auto descriptor = SkAutoDescriptor::MakeFromBuffer(buffer);
    if (!buffer.validate(descriptor.has_value()) ||
        (client != nullptr && !client->translateTypefaceID(&descriptor.value()))) { return std::nullopt; }
    sk_sp<SkStrike> strike = strikeCache->findStrike(*descriptor->getDesc());
    SkASSERT(strike != nullptr);
    if (!buffer.validate(strike != nullptr)) { return std::nullopt; }
    return SkStrikePromise{std::move(strike)};
}
}  // namespace sktext
