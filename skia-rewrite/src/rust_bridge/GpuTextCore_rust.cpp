/*
 * Safe Rust bridge for Phase 4A.2 `skia-rs-gpu-text` (core GPU text files):
 *   src/text/gpu/DistanceFieldAdjustTable.cpp
 *   src/text/gpu/SDFMaskFilter.cpp
 *   src/text/gpu/SubRunAllocator.cpp
 *   src/text/gpu/SubRunControl.cpp
 *   src/text/gpu/VertexFiller.cpp
 *   src/text/gpu/GlyphVector.cpp
 *   src/text/gpu/StrikeCache.cpp
 * (GN target :gpu_shared)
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
#include <climits>
#include <cstddef>
#include <cstdint>
#include <new>
#include <optional>
#include <tuple>
#include <utility>

using namespace skia_private;

namespace {

struct RsBlockLayout {
    size_t end_byte_addr;
    int32_t capacity;
};

struct RsSubRunControlParams {
    float min_distance_field_font_size;
    float max_distance_field_font_size;
    bool able_to_use_sdft;
    bool able_to_use_perspective_sdft;
    bool force_path_aa;
    bool use_bilerp;
};

struct RsSdftMatrixRange {
    float min;
    float max;
};

struct RsSdfFontSpec {
    float df_mask_size;
    float strike_to_source_scale;
    RsSdftMatrixRange matrix_range;
};

struct RsCanUseDirectResult {
    bool can_use_direct;
    SkVector offset;
};

struct RsDeviceRectTransformResult {
    bool is_direct;
    SkRect device_rect;
};

struct RsBoundsAndDeviceMatrixResult {
    SkRect bounds;
    SkMatrix device_matrix;
};

struct RsStrikePurgePlan {
    size_t bytes_needed;
    int32_t count_needed;
};

extern "C" {

// DistanceFieldAdjustTable
void skia_rs_gpu_text_build_distance_adjust_table(
        const uint8_t* lut_data, size_t lut_len, size_t width, size_t height, float* out_table);

// SDFMaskFilter
size_t skia_rs_gpu_text_sdf_validate_dst_size(uint8_t src_format, int32_t width, int32_t height);
void skia_rs_gpu_text_sdf_compute_fast_bounds(const SkRect* src, SkRect* dst);
bool skia_rs_gpu_text_sdf_generate_mask(uint8_t src_format,
                                        uint8_t* dst,
                                        size_t dst_len,
                                        const uint8_t* src,
                                        size_t src_len,
                                        int32_t width,
                                        int32_t height,
                                        size_t row_bytes);

// SubRunAllocator / BagOfBytes
bool skia_rs_gpu_text_bag_can_use_initial_block(
        size_t block_start_addr, size_t block_size, size_t sizeof_block, size_t max_alignment);
void skia_rs_gpu_text_bag_compute_block_layout(size_t block_start_addr,
                                               int32_t block_size,
                                               size_t sizeof_block,
                                               size_t max_alignment,
                                               RsBlockLayout* out);
bool skia_rs_gpu_text_bag_validate_aligned_bytes(
        int32_t size, int32_t alignment, int32_t max_alignment);
int32_t skia_rs_gpu_text_bag_next_heap_block_size(int32_t requested_size,
                                                  int32_t next_fib_size,
                                                  int32_t alloc_alignment,
                                                  int32_t sizeof_block,
                                                  int32_t max_alignment);
int32_t skia_rs_gpu_text_bag_align_capacity(int32_t capacity, int32_t alignment);

// SubRunControl
float skia_rs_gpu_text_min_sdft_range(bool use_sdft_for_small_text, float min_val);
bool skia_rs_gpu_text_control_is_sdft(const RsSubRunControlParams* params,
                                      float approximate_device_text_size,
                                      uint8_t paint_style,
                                      float stroke_width,
                                      bool has_mask_filter,
                                      bool matrix_has_perspective);
bool skia_rs_gpu_text_control_is_direct(const RsSubRunControlParams* params,
                                        float approximate_device_text_size,
                                        uint8_t paint_style,
                                        float stroke_width,
                                        bool has_mask_filter,
                                        bool matrix_has_perspective,
                                        bool sdf_text_disabled);
void skia_rs_gpu_text_control_get_sdf_font_spec(const RsSubRunControlParams* params,
                                                float text_size,
                                                float approximate_transformed_text_size,
                                                bool is_mac,
                                                RsSdfFontSpec* out);
bool skia_rs_gpu_text_sdft_range_matrix_in_range(
        float min_val, float max_val, const SkMatrix* matrix);
bool skia_rs_gpu_text_sdft_range_is_valid(float min_val, float max_val);

// VertexFiller
bool skia_rs_gpu_text_vf_valid_direct_position(float x, float y);
bool skia_rs_gpu_text_vf_is_lcd(int32_t mask_format);
void skia_rs_gpu_text_vf_can_use_direct(const SkMatrix* creation_matrix,
                                        const SkMatrix* position_matrix,
                                        RsCanUseDirectResult* out);
void skia_rs_gpu_text_vf_view_difference(const SkMatrix* creation_matrix,
                                         const SkMatrix* position_matrix,
                                         SkMatrix* out);
void skia_rs_gpu_text_vf_device_rect_and_check_transform(bool can_draw_direct,
                                                         const SkMatrix* creation_matrix,
                                                         const SkRect* creation_bounds,
                                                         const SkMatrix* position_matrix,
                                                         RsDeviceRectTransformResult* out);
void skia_rs_gpu_text_vf_bounds_and_device_matrix(bool can_draw_direct,
                                                  const SkMatrix* creation_matrix,
                                                  const SkRect* creation_bounds,
                                                  const SkMatrix* local_to_device,
                                                  SkPoint draw_origin,
                                                  bool support_bilerp_atlas,
                                                  RsBoundsAndDeviceMatrixResult* out);

// GlyphVector
bool skia_rs_gpu_text_glyph_vector_validate_deserial(
        int32_t glyph_count, size_t glyph_bytes_size, size_t buffer_available);

// StrikeCache
void skia_rs_gpu_text_strike_cache_purge_plan(size_t total_memory_used,
                                              size_t cache_size_limit,
                                              size_t min_bytes_needed,
                                              int32_t cache_count,
                                              int32_t cache_count_limit,
                                              RsStrikePurgePlan* out);

}  // extern "C"

}  // namespace

namespace sktext::gpu {

// ============================================================================
// DistanceFieldAdjustTable.cpp
// ============================================================================

SkDEBUGCODE(static const int kExpectedDistanceAdjustTableSize = 8;)

SkScalar* build_distance_adjust_table(SkScalar deviceGamma) {
    int width = 0, height = 0;
    SkScalar contrast = SK_GAMMA_CONTRAST;

    size_t size = SkScalerContext::GetGammaLUTSize(contrast, deviceGamma, &width, &height);
    SkASSERT(kExpectedDistanceAdjustTableSize == height);
    SkScalar* table = new SkScalar[height];

    AutoTArray<uint8_t> data((int)size);
    if (!SkScalerContext::GetGammaLUTData(contrast, deviceGamma, data.get())) {
        skia_rs_gpu_text_build_distance_adjust_table(nullptr, 0, width, height, table);
        return table;
    }

    skia_rs_gpu_text_build_distance_adjust_table(data.get(), size, width, height, table);
    return table;
}

const DistanceFieldAdjustTable* DistanceFieldAdjustTable::Get() {
    static const SkNoDestructor<DistanceFieldAdjustTable> dfat;
    return dfat.get();
}

DistanceFieldAdjustTable::DistanceFieldAdjustTable() {
    fTable = build_distance_adjust_table(SK_GAMMA_EXPONENT);
    fGammaCorrectTable = build_distance_adjust_table(SK_Scalar1);
}

// ============================================================================
// SDFMaskFilter.cpp
// ============================================================================

#if !defined(SK_DISABLE_SDF_TEXT)

class SDFMaskFilterImpl : public SkMaskFilterBase {
public:
    SDFMaskFilterImpl() = default;

    SkMask::Format getFormat() const override { return SkMask::kSDF_Format; }

    bool filterMask(SkMaskBuilder* dst,
                    const SkMask& src,
                    const SkMatrix& matrix,
                    SkIPoint* margin) const override {
        size_t dstSize = skia_rs_gpu_text_sdf_validate_dst_size(
                static_cast<uint8_t>(src.fFormat), src.fBounds.width(), src.fBounds.height());
        if (dstSize == 0) {
            if (src.fFormat == SkMask::kA8_Format ||
                src.fFormat == SkMask::kBW_Format ||
                src.fFormat == SkMask::kLCD16_Format) {
                dst->image() = nullptr;
                dst->bounds().setEmpty();
            }
            return false;
        }

        *dst = SkMaskBuilder::PrepareDestination(SK_DistanceFieldPad, SK_DistanceFieldPad, src);
        dst->format() = SkMask::kSDF_Format;

        if (margin) {
            margin->set(SK_DistanceFieldPad, SK_DistanceFieldPad);
        }

        if (src.fImage == nullptr) {
            return true;
        }
        if (dst->fImage == nullptr) {
            dst->bounds().setEmpty();
            return false;
        }

        bool success = skia_rs_gpu_text_sdf_generate_mask(
                static_cast<uint8_t>(src.fFormat),
                dst->image(),
                dstSize,
                src.fImage,
                src.computeImageSize(),
                src.fBounds.width(),
                src.fBounds.height(),
                src.fRowBytes);

        if (!success) {
            SkMaskBuilder::FreeImage(dst->image());
            dst->image() = nullptr;
            dst->bounds().setEmpty();
            return false;
        }
        return true;
    }

    SkMaskFilterBase::Type type() const override { return SkMaskFilterBase::Type::kSDF; }

    void computeFastBounds(const SkRect& src, SkRect* dst) const override {
        skia_rs_gpu_text_sdf_compute_fast_bounds(&src, dst);
    }

private:
    SK_FLATTENABLE_HOOKS(SDFMaskFilterImpl)
};

sk_sp<SkFlattenable> SDFMaskFilterImpl::CreateProc(SkReadBuffer& buffer) {
    return SDFMaskFilter::Make();
}

sk_sp<SkMaskFilter> SDFMaskFilter::Make() {
    return sk_sp<SkMaskFilter>(new SDFMaskFilterImpl());
}

#endif  // !defined(SK_DISABLE_SDF_TEXT)

// ============================================================================
// SubRunAllocator.cpp
// ============================================================================

BagOfBytes::BagOfBytes(char* bytes, size_t size, size_t firstHeapAllocation)
        : fFibProgression(size, firstHeapAllocation) {
    SkASSERT_RELEASE(size < kMaxByteSize);
    SkASSERT_RELEASE(firstHeapAllocation < kMaxByteSize);

    if (bytes && skia_rs_gpu_text_bag_can_use_initial_block(
                         reinterpret_cast<size_t>(bytes), size, sizeof(Block), kMaxAlignment)) {
        this->setupBytesAndCapacity(bytes, size);
        new (fEndByte) Block(nullptr, nullptr);
    }
}

BagOfBytes::BagOfBytes(size_t firstHeapAllocation)
        : BagOfBytes(nullptr, 0, firstHeapAllocation) {}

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
        : fBlockStart{startOfBlock}
        , fPrevious{reinterpret_cast<Block*>(previous)} {}

void* BagOfBytes::alignedBytes(int size, int alignment) {
    SkASSERT_RELEASE(skia_rs_gpu_text_bag_validate_aligned_bytes(size, alignment, kMaxAlignment));
    return this->allocateBytes(size, alignment);
}

void BagOfBytes::setupBytesAndCapacity(char* bytes, int size) {
    RsBlockLayout layout{};
    skia_rs_gpu_text_bag_compute_block_layout(
            reinterpret_cast<size_t>(bytes), size, sizeof(Block), kMaxAlignment, &layout);
    fEndByte = reinterpret_cast<char*>(layout.end_byte_addr);
    fCapacity = layout.capacity;
}

void BagOfBytes::needMoreBytes(int requestedSize, int alignment) {
    int nextBlockSize = fFibProgression.nextBlockSize();
    const int size = skia_rs_gpu_text_bag_next_heap_block_size(
            requestedSize, nextBlockSize, kAllocationAlignment, sizeof(Block), kMaxAlignment);
    SkASSERT_RELEASE(size > 0);
    char* const bytes = new char[size];
    char* const previousBlock = fEndByte;
    this->setupBytesAndCapacity(bytes, size);

    new (fEndByte) Block{previousBlock, bytes};

    fCapacity = skia_rs_gpu_text_bag_align_capacity(fCapacity, alignment);
    SkASSERT(fCapacity >= requestedSize);
}

SubRunAllocator::SubRunAllocator(char* bytes, int size, int firstHeapAllocation)
        : fAlloc{bytes, SkTo<size_t>(size), SkTo<size_t>(firstHeapAllocation)} {
    SkASSERT_RELEASE(SkTFitsIn<size_t>(size));
    SkASSERT_RELEASE(SkTFitsIn<size_t>(firstHeapAllocation));
}

SubRunAllocator::SubRunAllocator(int firstHeapAllocation)
        : SubRunAllocator(nullptr, 0, firstHeapAllocation) {}

void* SubRunAllocator::alignedBytes(int unsafeSize, int unsafeAlignment) {
    return fAlloc.alignedBytes(unsafeSize, unsafeAlignment);
}

// ============================================================================
// SubRunControl.cpp
// ============================================================================

#if !defined(SK_DISABLE_SDF_TEXT)

SkScalar SubRunControl::MinSDFTRange(bool useSDFTForSmallText, SkScalar min) {
    return skia_rs_gpu_text_min_sdft_range(useSDFTForSmallText, min);
}

SubRunControl::SubRunControl(bool ableToUseSDFT,
                             bool useSDFTForSmallText,
                             bool useSDFTForPerspectiveText,
                             SkScalar min,
                             SkScalar max,
                             bool forcePathAA,
                             bool useBilerp)
        : fMinDistanceFieldFontSize{MinSDFTRange(useSDFTForSmallText, min)}
        , fMaxDistanceFieldFontSize{max}
        , fAbleToUseSDFT{ableToUseSDFT}
        , fAbleToUsePerspectiveSDFT{useSDFTForPerspectiveText}
        , fForcePathAA{forcePathAA}
        , fUseBilerp{useBilerp} {
    SkASSERT_RELEASE(0 < min && min <= max);
}

bool SubRunControl::isSDFT(SkScalar approximateDeviceTextSize,
                           const SkPaint& paint,
                           const SkMatrix& matrix) const {
    RsSubRunControlParams params{
            fMinDistanceFieldFontSize,
            fMaxDistanceFieldFontSize,
            fAbleToUseSDFT,
            fAbleToUsePerspectiveSDFT,
            fForcePathAA,
            fUseBilerp,
    };
    return skia_rs_gpu_text_control_is_sdft(
            &params,
            approximateDeviceTextSize,
            static_cast<uint8_t>(paint.getStyle()),
            paint.getStrokeWidth(),
            paint.getMaskFilter() != nullptr,
            matrix.hasPerspective());
}

std::tuple<SkFont, SkScalar, SDFTMatrixRange> SubRunControl::getSDFFont(
        const SkFont& font, const SkMatrix& viewMatrix, const SkPoint& textLoc) const {
    SkScalar textSize = font.getSize();
    SkScalar scaledTextSize = SkFontPriv::ApproximateTransformedTextSize(font, viewMatrix, textLoc);

    RsSubRunControlParams params{
            fMinDistanceFieldFontSize,
            fMaxDistanceFieldFontSize,
            fAbleToUseSDFT,
            fAbleToUsePerspectiveSDFT,
            fForcePathAA,
            fUseBilerp,
    };
#ifdef SK_BUILD_FOR_MAC
    constexpr bool kIsMac = true;
#else
    constexpr bool kIsMac = false;
#endif
    RsSdfFontSpec spec{};
    skia_rs_gpu_text_control_get_sdf_font_spec(&params, textSize, scaledTextSize, kIsMac, &spec);

    SkFont dfFont{font};
    dfFont.setSize(spec.df_mask_size);
    dfFont.setForceAutoHinting(false);
    dfFont.setHinting(SkFontHinting::kNormal);
    dfFont.setSubpixel(false);
    dfFont.setEdging(SkFont::Edging::kAntiAlias);

    return {dfFont,
            spec.strike_to_source_scale,
            SDFTMatrixRange{spec.matrix_range.min, spec.matrix_range.max}};
}

bool SDFTMatrixRange::matrixInRange(const SkMatrix& matrix) const {
    return skia_rs_gpu_text_sdft_range_matrix_in_range(fMatrixMin, fMatrixMax, &matrix);
}

bool SDFTMatrixRange::isValid() const {
    return skia_rs_gpu_text_sdft_range_is_valid(fMatrixMin, fMatrixMax);
}

void SDFTMatrixRange::flatten(SkWriteBuffer& buffer) const {
    buffer.writeScalar(fMatrixMin);
    buffer.writeScalar(fMatrixMax);
}

SDFTMatrixRange SDFTMatrixRange::MakeFromBuffer(SkReadBuffer& buffer) {
    SkScalar min = buffer.readScalar();
    SkScalar max = buffer.readScalar();
    SDFTMatrixRange range{min, max};
    if (!buffer.validate(range.isValid())) {
        return SDFTMatrixRange{0, 0};
    }
    return range;
}

#endif  // !defined(SK_DISABLE_SDF_TEXT)

bool SubRunControl::isDirect(SkScalar approximateDeviceTextSize,
                             const SkPaint& paint,
                             const SkMatrix& matrix) const {
#if !defined(SK_DISABLE_SDF_TEXT)
    RsSubRunControlParams params{
            fMinDistanceFieldFontSize,
            fMaxDistanceFieldFontSize,
            fAbleToUseSDFT,
            fAbleToUsePerspectiveSDFT,
            fForcePathAA,
            fUseBilerp,
    };
    constexpr bool kSdfDisabled = false;
#else
    RsSubRunControlParams params{0.0f, 0.0f, false, false, fForcePathAA, fUseBilerp};
    constexpr bool kSdfDisabled = true;
#endif
    return skia_rs_gpu_text_control_is_direct(
            &params,
            approximateDeviceTextSize,
            static_cast<uint8_t>(paint.getStyle()),
            paint.getStrokeWidth(),
            paint.getMaskFilter() != nullptr,
            matrix.hasPerspective(),
            kSdfDisabled);
}

// ============================================================================
// VertexFiller.cpp
// ============================================================================

using MaskFormat = skgpu::MaskFormat;

bool VertexFiller::ValidDirectPosition(SkPoint pt) {
    return skia_rs_gpu_text_vf_valid_direct_position(pt.x(), pt.y());
}

VertexFiller::VertexFiller(MaskFormat maskFormat,
                           const SkMatrix& creationMatrix,
                           SkRect creationBounds,
                           SkSpan<const SkPoint> leftTop,
                           bool canDrawDirect)
        : fMaskFormat{maskFormat}
        , fCanDrawDirect{canDrawDirect}
        , fCreationMatrix{creationMatrix}
        , fCreationBounds{creationBounds}
        , fLeftTop{leftTop} {}

VertexFiller VertexFiller::Make(MaskFormat maskType,
                                const SkMatrix& creationMatrix,
                                SkRect creationBounds,
                                SkSpan<const SkPoint> positions,
                                SubRunAllocator* alloc,
                                FillerType fillerType) {
    SkSpan<SkPoint> leftTop = alloc->makePODSpan<SkPoint>(positions);
#if defined(SK_DEBUG)
    if (fillerType == kIsDirect) {
        for (const SkPoint& pt : leftTop) {
            SkASSERT(ValidDirectPosition(pt));
        }
    }
#endif
    return VertexFiller{
            maskType, creationMatrix, creationBounds, leftTop, fillerType == kIsDirect};
}

SkMatrix VertexFiller::viewDifference(const SkMatrix& positionMatrix) const {
    SkMatrix out;
    skia_rs_gpu_text_vf_view_difference(&fCreationMatrix, &positionMatrix, &out);
    return out;
}

std::tuple<bool, SkVector> VertexFiller::CanUseDirect(const SkMatrix& creationMatrix,
                                                      const SkMatrix& positionMatrix) {
    RsCanUseDirectResult res{};
    skia_rs_gpu_text_vf_can_use_direct(&creationMatrix, &positionMatrix, &res);
    return {res.can_use_direct, res.offset};
}

bool VertexFiller::isLCD() const {
    return skia_rs_gpu_text_vf_is_lcd(static_cast<int32_t>(fMaskFormat));
}

std::tuple<bool, SkRect> VertexFiller::deviceRectAndCheckTransform(
        const SkMatrix& positionMatrix) const {
    RsDeviceRectTransformResult res{};
    skia_rs_gpu_text_vf_device_rect_and_check_transform(
            fCanDrawDirect, &fCreationMatrix, &fCreationBounds, &positionMatrix, &res);
    return {res.is_direct, res.device_rect};
}

std::tuple<SkRect, SkMatrix> VertexFiller::boundsAndDeviceMatrix(const SkMatrix& localToDevice,
                                                                 SkPoint drawOrigin,
                                                                 bool supportBilerpAtlas) const {
    RsBoundsAndDeviceMatrixResult res{};
    skia_rs_gpu_text_vf_bounds_and_device_matrix(fCanDrawDirect,
                                                 &fCreationMatrix,
                                                 &fCreationBounds,
                                                 &localToDevice,
                                                 drawOrigin,
                                                 supportBilerpAtlas,
                                                 &res);
    return {res.bounds, res.device_matrix};
}

// ============================================================================
// GlyphVector.cpp
// ============================================================================

GlyphVector::GlyphVector(SkStrikePromise&& strikePromise, SkSpan<GlyphBytes> glyphs)
        : fStrikePromise{std::move(strikePromise)}, fGlyphs{glyphs} {
    SkASSERT(!fGlyphs.empty());
}

GlyphVector::GlyphVector(GlyphVector&& that)
        : fStrikePromise{std::move(that.fStrikePromise)}, fGlyphs{that.fGlyphs} {
    SkASSERT(!that.hasBackendData());
}

GlyphVector::~GlyphVector() {
    if (!this->hasBackendData()) {
        return;
    }
    fBackendDataReleaser(fBackendDataBytes.data());
}

GlyphVector GlyphVector::Make(SkStrikePromise&& promise,
                              SkSpan<const SkPackedGlyphID> packedIDs,
                              SubRunAllocator* alloc) {
    SkASSERT(!packedIDs.empty());
    int count = SkToInt(packedIDs.size());
    GlyphBytes* glyphs =
            alloc->makePODArray<GlyphBytes, GlyphVector_Concepts::kMaxGlyphTypeSize>(count);
    for (int i = 0; i < count; i++) {
        *reinterpret_cast<SkPackedGlyphID*>(glyphs[i].data()) = packedIDs[i];
    }
    return GlyphVector{std::move(promise), SkSpan{glyphs, count}};
}

std::optional<GlyphVector> GlyphVector::MakeFromBuffer(SkReadBuffer& buffer,
                                                       const SkStrikeClient* client,
                                                       SubRunAllocator* alloc) {
    std::optional<SkStrikePromise> promise =
            SkStrikePromise::MakeFromBuffer(buffer, client, SkStrikeCache::GlobalStrikeCache());
    if (!buffer.validate(promise.has_value())) {
        return std::nullopt;
    }

    int32_t glyphCount = buffer.read32();
    static_assert(sizeof(GlyphBytes) >= sizeof(uint32_t));
    if (!buffer.validate(skia_rs_gpu_text_glyph_vector_validate_deserial(
                glyphCount, sizeof(GlyphBytes), buffer.available()))) {
        return std::nullopt;
    }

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
        SkPackedGlyphID id;
        if (this->hasBackendData()) {
            id = fGetGlyphID(g.data());
        } else {
            id = *reinterpret_cast<const SkPackedGlyphID*>(g.data());
        }
        buffer.writeUInt(id.value());
    }
}

// ============================================================================
// StrikeCache.cpp
// ============================================================================

void TextStrikeBase::addMemoryUsed(size_t bytes) {
    fMemoryUsed += bytes;
    if (!fRemoved) {
        fStrikeCache->fTotalMemoryUsed += bytes;
    }
}

StrikeCache::~StrikeCache() {
    this->freeAll();
}

void StrikeCache::freeAll() {
    this->internalPurge(fTotalMemoryUsed);
}

size_t StrikeCache::internalPurge(size_t minBytesNeeded) {
    RsStrikePurgePlan plan{};
    skia_rs_gpu_text_strike_cache_purge_plan(
            fTotalMemoryUsed, fCacheSizeLimit, minBytesNeeded, fCacheCount, fCacheCountLimit, &plan);

    if (plan.count_needed == 0 && plan.bytes_needed == 0) {
        return 0;
    }

    TRACE_EVENT2_ALWAYS("skia.gpu.cache",
                        "StrikeCache::internalPurge",
                        "totalMemoryUsed",
                        fTotalMemoryUsed,
                        "cacheCount",
                        fCacheCount);

    size_t bytesFreed = 0;
    int countFreed = 0;

    TextStrikeBase* strike = fTail;
    while (strike != nullptr &&
           (bytesFreed < plan.bytes_needed || countFreed < plan.count_needed)) {
        TextStrikeBase* prev = strike->fPrev;

        bytesFreed += strike->fMemoryUsed;
        countFreed += 1;
        this->internalRemoveStrike(strike);

        strike = prev;
    }

    this->validate();

#ifdef SPEW_PURGE_STATUS
    if (countFreed) {
        SkDebugf("purging %dK from font cache [%d entries]\n",
                 (int)(bytesFreed >> 10),
                 countFreed);
    }
#endif

    return bytesFreed;
}

void StrikeCache::internalAttachToHead(sk_sp<TextStrikeBase> strike) {
    SkASSERT(fCache.find(strike->getDescriptor()) == nullptr);
    TextStrikeBase* strikePtr = strike.get();
    fCache.set(std::move(strike));
    SkASSERT(nullptr == strikePtr->fPrev && nullptr == strikePtr->fNext);

    fCacheCount += 1;
    fTotalMemoryUsed += strikePtr->fMemoryUsed;

    if (fHead != nullptr) {
        fHead->fPrev = strikePtr;
        strikePtr->fNext = fHead;
    }

    if (fTail == nullptr) {
        fTail = strikePtr;
    }

    fHead = strikePtr;
}

void StrikeCache::internalRemoveStrike(TextStrikeBase* strike) {
    SkASSERT(fCacheCount > 0);
    fCacheCount -= 1;
    fTotalMemoryUsed -= strike->fMemoryUsed;

    if (strike->fPrev) {
        strike->fPrev->fNext = strike->fNext;
    } else {
        fHead = strike->fNext;
    }
    if (strike->fNext) {
        strike->fNext->fPrev = strike->fPrev;
    } else {
        fTail = strike->fPrev;
    }

    strike->fPrev = strike->fNext = nullptr;
    strike->fRemoved = true;
    fCache.remove(strike->getDescriptor());
}

void StrikeCache::validate() const {
#ifdef SK_DEBUG
    size_t computedBytes = 0;
    int computedCount = 0;

    const TextStrikeBase* strike = fHead;
    while (strike != nullptr) {
        computedBytes += strike->fMemoryUsed;
        computedCount += 1;
        SkASSERT(fCache.findOrNull(strike->getDescriptor()) != nullptr);
        strike = strike->fNext;
    }

    if (fCacheCount != computedCount) {
        SkDebugf("fCacheCount: %d, computedCount: %d", fCacheCount, computedCount);
        SK_ABORT("fCacheCount != computedCount");
    }
    if (fTotalMemoryUsed != computedBytes) {
        SkDebugf("fTotalMemoryUsed: %zu, computedBytes: %zu", fTotalMemoryUsed, computedBytes);
        SK_ABORT("fTotalMemoryUsed == computedBytes");
    }
#endif
}

const SkDescriptor& StrikeCache::HashTraits::GetKey(const sk_sp<TextStrikeBase>& strike) {
    return strike->fStrikeSpec.descriptor();
}

uint32_t StrikeCache::HashTraits::Hash(const SkDescriptor& descriptor) {
    return descriptor.getChecksum();
}

}  // namespace sktext::gpu

namespace sktext {

std::optional<SkStrikePromise> SkStrikePromise::MakeFromBuffer(SkReadBuffer& buffer,
                                                               const SkStrikeClient* client,
                                                               SkStrikeCache* strikeCache) {
    std::optional<SkAutoDescriptor> descriptor = SkAutoDescriptor::MakeFromBuffer(buffer);
    if (!buffer.validate(descriptor.has_value())) {
        return std::nullopt;
    }

    if (client != nullptr) {
        if (!client->translateTypefaceID(&descriptor.value())) {
            return std::nullopt;
        }
    }

    sk_sp<SkStrike> strike = strikeCache->findStrike(*descriptor->getDesc());
    SkASSERT(strike != nullptr);
    if (!buffer.validate(strike != nullptr)) {
        return std::nullopt;
    }

    return SkStrikePromise{std::move(strike)};
}

}  // namespace sktext
