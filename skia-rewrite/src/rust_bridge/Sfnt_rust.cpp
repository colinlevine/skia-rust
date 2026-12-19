/*
 * Safe Rust bridge for Phase 6A module P6A.5 (skia-rs-sfnt):
 *   src/sfnt/SkOTTable_name.cpp
 *   src/sfnt/SkOTUtils.cpp
 *   src/utils/SkCharToGlyphCache.cpp
 *   src/utils/SkCustomTypeface.cpp
 *   src/utils/SkOrderedFontMgr.cpp
 *   src/ports/SkTypeface_proxy.cpp
 */

#include "include/core/SkCanvas.h"
#include "include/core/SkColor.h"
#include "include/core/SkData.h"
#include "include/core/SkDrawable.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontParameters.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAlign.h"
#include "include/private/SkFixed.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTo.h"
#include "include/utils/SkCustomTypeface.h"
#include "include/utils/SkOrderedFontMgr.h"
#include "src/core/SkAdvancedTypefaceMetrics.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkMask.h"
#include "src/core/SkScalerContext.h"
#include "src/core/SkStreamPriv.h"
#include "src/ports/SkTypeface_proxy.h"
#include "src/rust_bridge/gen/skia_rs_sfnt.h"
#include "src/sfnt/SkOTTableTypes.h"
#include "src/sfnt/SkOTTable_name.h"
#include "src/sfnt/SkOTUtils.h"
#include "src/utils/SkCharToGlyphCache.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <iterator>
#include <memory>
#include <optional>
#include <utility>
#include <vector>

class SkArenaAlloc;
class SkDescriptor;

namespace {

static_assert(sizeof(SkFontMetrics) == sizeof(SfntFontMetrics),
              "SkFontMetrics layout must match SfntFontMetrics");
static_assert(sizeof(SkFontStyle) == sizeof(int32_t),
              "SkFontStyle layout must match int32_t");
static_assert(SkMask::kARGB32_Format == 3,
              "SkMask::kARGB32_Format must match skia-rs-sfnt constant");

struct SfntOwnedBytes {
    SfntBytes buf{nullptr, 0, 0};
    SfntOwnedBytes() = default;
    explicit SfntOwnedBytes(SfntBytes b) : buf(b) {}
    SfntOwnedBytes(const SfntOwnedBytes&) = delete;
    SfntOwnedBytes& operator=(const SfntOwnedBytes&) = delete;
    ~SfntOwnedBytes() { skia_rs_sfnt_free_bytes(buf); }
};

struct SfntDeserializedGuard {
    SfntDeserializedCustomTypeface* ptr;
    explicit SfntDeserializedGuard(SfntDeserializedCustomTypeface* p) : ptr(p) {}
    SfntDeserializedGuard(const SfntDeserializedGuard&) = delete;
    SfntDeserializedGuard& operator=(const SfntDeserializedGuard&) = delete;
    ~SfntDeserializedGuard() { skia_rs_sfnt_custom_typeface_deserialized_destroy(ptr); }
};

inline void sfnt_assign_string(SkString& dst, const SfntBytes& bytes) {
    if (bytes.ptr && bytes.len > 0) {
        dst.set(reinterpret_cast<const char*>(bytes.ptr), bytes.len);
    } else {
        dst.reset();
    }
}

inline SfntRect sfnt_to_rect(const SkRect& r) {
    return SfntRect{r.fLeft, r.fTop, r.fRight, r.fBottom};
}

inline bool sfnt_is_pos_zero_f32(float v) {
    uint32_t bits = 0;
    std::memcpy(&bits, &v, sizeof(bits));
    return bits == 0;
}

inline bool sfnt_is_zero_rect(const SkRect& r) {
    return sfnt_is_pos_zero_f32(r.fLeft) &&
           sfnt_is_pos_zero_f32(r.fTop) &&
           sfnt_is_pos_zero_f32(r.fRight) &&
           sfnt_is_pos_zero_f32(r.fBottom);
}

inline bool sfnt_is_default_path(const SkPath& p, const SkPath& emptyPath) {
    return p.isEmpty() && p.getFillType() == SkPathFillType::kWinding && !p.isVolatile() &&
           p == emptyPath;
}

inline SfntFontMetrics sfnt_to_metrics(const SkFontMetrics& fm) {
    return SfntFontMetrics{
            fm.fFlags,
            fm.fTop,
            fm.fAscent,
            fm.fDescent,
            fm.fBottom,
            fm.fLeading,
            fm.fAvgCharWidth,
            fm.fMaxCharWidth,
            fm.fXMin,
            fm.fXMax,
            fm.fXHeight,
            fm.fCapHeight,
            fm.fUnderlineThickness,
            fm.fUnderlinePosition,
            fm.fStrikeoutThickness,
            fm.fStrikeoutPosition,
    };
}

inline SkFontMetrics sfnt_from_metrics(const SfntFontMetrics& fm) {
    SkFontMetrics out;
    out.fFlags = fm.flags;
    out.fTop = fm.top;
    out.fAscent = fm.ascent;
    out.fDescent = fm.descent;
    out.fBottom = fm.bottom;
    out.fLeading = fm.leading;
    out.fAvgCharWidth = fm.avg_char_width;
    out.fMaxCharWidth = fm.max_char_width;
    out.fXMin = fm.x_min;
    out.fXMax = fm.x_max;
    out.fXHeight = fm.x_height;
    out.fCapHeight = fm.cap_height;
    out.fUnderlineThickness = fm.underline_thickness;
    out.fUnderlinePosition = fm.underline_position;
    out.fStrikeoutThickness = fm.strikeout_thickness;
    out.fStrikeoutPosition = fm.strikeout_position;
    return out;
}

inline int32_t sfnt_style_to_i32(SkFontStyle style) {
    int32_t val = 0;
    std::memcpy(&val, &style, sizeof(val));
    return val;
}

inline SkFontStyle sfnt_style_from_i32(int32_t val) {
    SkFontStyle style;
    std::memcpy(static_cast<void*>(&style), &val, sizeof(style));
    return style;
}

size_t sfnt_stream_asset_read_cb(void* ctx, uint8_t* buf, size_t size) {
    return static_cast<SkStreamAsset*>(ctx)->read(buf, size);
}

size_t sfnt_stream_asset_skip_cb(void* ctx, size_t size) {
    return static_cast<SkStreamAsset*>(ctx)->skip(size);
}

bool sfnt_stream_asset_rewind_cb(void* ctx) {
    return static_cast<SkStreamAsset*>(ctx)->rewind();
}

size_t sfnt_custom_stream_read_cb(void* ctx, uint8_t* buf, size_t size) {
    return static_cast<SkStream*>(ctx)->read(buf, size);
}

bool sfnt_custom_stream_remaining_below_cb(void* ctx, size_t len) {
    return SkStreamPriv::RemainingLengthIsBelow(static_cast<SkStream*>(ctx), len);
}

class SfntAutoRestorePosition {
    SK_ONLY_STACK_ALLOCATABLE;

    SkStream* fStream;
    size_t fPosition;

public:
    explicit SfntAutoRestorePosition(SkStream* stream)
            : fStream(stream), fPosition(stream->getPosition()) {}

    ~SfntAutoRestorePosition() {
        if (fStream) {
            fStream->seek(fPosition);
        }
    }

    void markDone() { fStream = nullptr; }
};

struct SfntOrderedCountCtx {
    const std::vector<sk_sp<SkFontMgr>>* list;
};

int32_t sfnt_ordered_count_cb(void* ctx, size_t index) {
    const auto* c = static_cast<const SfntOrderedCountCtx*>(ctx);
    return (*c->list)[index]->countFamilies();
}

struct SfntOrderedMatchFamilyCtx {
    const std::vector<sk_sp<SkFontMgr>>* list;
    const char* familyName;
    sk_sp<SkFontStyleSet> result;
};

bool sfnt_ordered_match_family_cb(void* ctx, size_t index) {
    auto* c = static_cast<SfntOrderedMatchFamilyCtx*>(ctx);
    auto fs = (*c->list)[index]->matchFamily(c->familyName);
    if (fs->count() > 0) {
        c->result = std::move(fs);
        return true;
    }
    return false;
}

struct SfntOrderedMatchStyleCtx {
    const std::vector<sk_sp<SkFontMgr>>* list;
    const char* familyName;
    const SkFontStyle* style;
    sk_sp<SkTypeface> result;
};

bool sfnt_ordered_match_style_cb(void* ctx, size_t index) {
    auto* c = static_cast<SfntOrderedMatchStyleCtx*>(ctx);
    if (auto tf = (*c->list)[index]->matchFamilyStyle(c->familyName, *c->style)) {
        c->result = std::move(tf);
        return true;
    }
    return false;
}

struct SfntOrderedMatchCharCtx {
    const std::vector<sk_sp<SkFontMgr>>* list;
    const char* familyName;
    const SkFontStyle* style;
    const char** bcp47;
    int bcp47Count;
    SkUnichar uni;
    sk_sp<SkTypeface> result;
};

bool sfnt_ordered_match_char_cb(void* ctx, size_t index) {
    auto* c = static_cast<SfntOrderedMatchCharCtx*>(ctx);
    if (auto tf = (*c->list)[index]->matchFamilyStyleCharacter(
                c->familyName, *c->style, c->bcp47, c->bcp47Count, c->uni)) {
        c->result = std::move(tf);
        return true;
    }
    return false;
}

static inline constexpr bool kSfntShowTextBlitCoverage = false;

}  // namespace

// ============================================================================
// 1. SkOTTable_name (`src/sfnt/SkOTTable_name.cpp`)
// ============================================================================

bool SkOTTableName::Iterator::next(SkOTTableName::Iterator::Record& record) {
    SfntNameRecordOut out{};
    const bool ok = skia_rs_sfnt_name_iter_next(
            fNameTable.get(), fNameTableSize, &fIndex, fType, &out);
    SfntOwnedBytes ownedName(out.name);
    SfntOwnedBytes ownedLang(out.language);
    if (!ok) {
        return false;
    }
    record.type = out.type_raw_be;
    sfnt_assign_string(record.name, ownedName.buf);
    sfnt_assign_string(record.language, ownedLang.buf);
    return true;
}

// ============================================================================
// 2. SkOTUtils (`src/sfnt/SkOTUtils.cpp`)
// ============================================================================

uint32_t SkOTUtils::CalcTableChecksum(SK_OT_ULONG* data, size_t length) {
    return skia_rs_sfnt_calc_table_checksum(reinterpret_cast<const uint8_t*>(data), length);
}

SkData* SkOTUtils::RenameFont(SkStreamAsset* fontData, const char* fontName, int fontNameLen) {
    if (!fontData || !fontName || fontNameLen < 0) {
        return nullptr;
    }
    SfntOwnedBytes owned;
    const bool ok = skia_rs_sfnt_rename_font(fontData,
                                             fontData->getLength(),
                                             sfnt_stream_asset_read_cb,
                                             sfnt_stream_asset_skip_cb,
                                             sfnt_stream_asset_rewind_cb,
                                             reinterpret_cast<const uint8_t*>(fontName),
                                             fontNameLen,
                                             &owned.buf);
    if (!ok) {
        return nullptr;
    }
    auto rewrittenFontData = SkData::MakeUninitialized(owned.buf.len);
    if (owned.buf.len > 0 && owned.buf.ptr) {
        std::memcpy(rewrittenFontData->writable_data(), owned.buf.ptr, owned.buf.len);
    }
    return rewrittenFontData.release();
}

sk_sp<SkOTUtils::LocalizedStrings_NameTable> SkOTUtils::LocalizedStrings_NameTable::Make(
        const SkTypeface& typeface, SK_OT_USHORT types[], int typesCount) {
    static const SkFontTableTag nameTag = SkSetFourByteTag('n', 'a', 'm', 'e');
    const size_t nameTableSize = typeface.getTableSize(nameTag);
    if (0 == nameTableSize) {
        return nullptr;
    }
    std::unique_ptr<uint8_t[]> nameTableData(new uint8_t[nameTableSize]);
    const size_t copied = typeface.getTableData(nameTag, 0, nameTableSize, nameTableData.get());
    if (copied != nameTableSize) {
        return nullptr;
    }
    return sk_sp<SkOTUtils::LocalizedStrings_NameTable>(
            new SkOTUtils::LocalizedStrings_NameTable(
                    std::move(nameTableData), nameTableSize, types, typesCount));
}

sk_sp<SkOTUtils::LocalizedStrings_NameTable>
SkOTUtils::LocalizedStrings_NameTable::MakeForFamilyNames(const SkTypeface& typeface) {
    return Make(typeface,
                SkOTUtils::LocalizedStrings_NameTable::familyNameTypes,
                static_cast<int>(std::size(SkOTUtils::LocalizedStrings_NameTable::familyNameTypes)));
}

bool SkOTUtils::LocalizedStrings_NameTable::next(SkTypeface::LocalizedString* localizedString) {
    do {
        SkOTTableName::Iterator::Record record;
        if (fFamilyNameIter.next(record)) {
            localizedString->fString = record.name;
            localizedString->fLanguage = record.language;
            return true;
        }
        if (fTypesCount == fTypesIndex + 1) {
            return false;
        }
        ++fTypesIndex;
        fFamilyNameIter.reset(fTypes[fTypesIndex]);
    } while (true);
}

SK_OT_USHORT SkOTUtils::LocalizedStrings_NameTable::familyNameTypes[3] = {
        SkOTTableName::Record::NameID::Predefined::FontFamilyName,
        SkOTTableName::Record::NameID::Predefined::PreferredFamily,
        SkOTTableName::Record::NameID::Predefined::WWSFamilyName,
};

void SkOTUtils::SetAdvancedTypefaceFlags(SkOTTableOS2_V4::Type fsType,
                                         SkAdvancedTypefaceMetrics* info) {
    SkASSERT(info);
    const uint8_t flags = skia_rs_sfnt_advanced_typeface_flags(fsType.raw.value);
    if (flags != 0) {
        info->fFlags |= static_cast<SkAdvancedTypefaceMetrics::FontFlags>(flags);
    }
}

// ============================================================================
// 3. SkCharToGlyphCache (`src/utils/SkCharToGlyphCache.cpp`)
// ============================================================================

SkCharToGlyphCache::SkCharToGlyphCache() { this->reset(); }

SkCharToGlyphCache::~SkCharToGlyphCache() {}

void SkCharToGlyphCache::reset() {
    fKUnichar.reset();
    fVGlyph.reset();

    int32_t minKey = 0;
    int32_t maxKey = 0;
    skia_rs_sfnt_char_to_glyph_sentinels(&minKey, &maxKey, &fDenom);
    *fKUnichar.append() = minKey;
    *fVGlyph.append() = 0;
    *fKUnichar.append() = maxKey;
    *fVGlyph.append() = 0;
}

int SkCharToGlyphCache::findGlyphIndex(SkUnichar unichar) const {
    return skia_rs_sfnt_char_to_glyph_find(fKUnichar.begin(),
                                           fVGlyph.begin(),
                                           static_cast<size_t>(fKUnichar.size()),
                                           fDenom,
                                           unichar);
}

void SkCharToGlyphCache::insertCharAndGlyph(int index, SkUnichar unichar, SkGlyphID glyph) {
    SkASSERT(fKUnichar.size() == fVGlyph.size());
    SkASSERT(index < fKUnichar.size());
    SkASSERT(unichar < fKUnichar[index]);

    *fKUnichar.insert(index) = unichar;
    *fVGlyph.insert(index) = glyph;

    fDenom = skia_rs_sfnt_char_to_glyph_recompute_denom(
            fKUnichar.begin(), static_cast<size_t>(fKUnichar.size()), static_cast<size_t>(index), fDenom);

#ifdef SK_DEBUG
    for (int i = 1; i < fKUnichar.size(); ++i) {
        SkASSERT(fKUnichar[i - 1] < fKUnichar[i]);
    }
#endif
}

// ============================================================================
// 4. SkCustomTypeface (`src/utils/SkCustomTypeface.cpp`)
// ============================================================================

class SkUserScalerContext;

class SkUserTypeface final : public SkTypeface {
private:
    friend class SkCustomTypefaceBuilder;
    friend class SkUserScalerContext;

    struct SparseGlyph {
        SkPath            fPath;
        sk_sp<SkDrawable> fDrawable;
        SkRect            fBounds = {0, 0, 0, 0};
        SkGlyphID         fGlyphID = 0;

        bool isDrawable() const {
            SkASSERT(!fDrawable || fPath.isEmpty());
            return fDrawable != nullptr;
        }
    };

    SkUserTypeface(SkFontStyle style,
                   SfntCustomTypeface* rustTypeface,
                   int glyphCount,
                   std::vector<SparseGlyph>&& sparseGlyphs)
            : SkTypeface(style)
            , fRustTypeface(rustTypeface)
            , fGlyphCount(glyphCount)
            , fSparseGlyphs(std::move(sparseGlyphs)) {}

    ~SkUserTypeface() override { skia_rs_sfnt_custom_typeface_destroy(fRustTypeface); }

    const SparseGlyph& findGlyph(SkGlyphID gid) const {
        auto it = std::lower_bound(
                fSparseGlyphs.begin(),
                fSparseGlyphs.end(),
                gid,
                [](const SparseGlyph& entry, SkGlyphID id) { return entry.fGlyphID < id; });
        if (it != fSparseGlyphs.end() && it->fGlyphID == gid) {
            return *it;
        }
        return fEmptyGlyph;
    }

    SfntCustomTypeface* fRustTypeface;
    const int fGlyphCount;
    const std::vector<SparseGlyph> fSparseGlyphs;
    const SparseGlyph fEmptyGlyph{};

    std::unique_ptr<SkScalerContext> onCreateScalerContext(const SkScalerContextEffects&,
                                                           const SkDescriptor* desc) const override;
    void onFilterRec(SkScalerContextRec* rec) const override {
        rec->useStrokeForFakeBold();
        rec->setHinting(SkFontHinting::kNone);
    }
    void getGlyphToUnicodeMap(SkSpan<SkUnichar> glyphToUnicode) const override {
        skia_rs_sfnt_custom_typeface_glyph_to_unicode(
                fRustTypeface, glyphToUnicode.data(), glyphToUnicode.size());
    }
    std::unique_ptr<SkAdvancedTypefaceMetrics> onGetAdvancedMetrics() const override {
        return nullptr;
    }
    void onGetFontDescriptor(SkFontDescriptor* desc, bool* isLocal) const override {
        desc->setFactoryId(SkCustomTypefaceBuilder::FactoryId);
        *isLocal = true;
    }
    void onCharsToGlyphs(SkSpan<const SkUnichar> chars, SkSpan<SkGlyphID> glyphs) const override {
        SkASSERT(chars.size() == glyphs.size());
        skia_rs_sfnt_custom_typeface_chars_to_glyphs(
                fRustTypeface, chars.data(), glyphs.data(), chars.size());
    }
    void onGetFamilyName(SkString* familyName) const override { *familyName = ""; }
    bool onGetPostScriptName(SkString*) const override { return false; }
    SkTypeface::LocalizedStrings* onCreateFamilyNameIterator() const override { return nullptr; }

    std::unique_ptr<SkStreamAsset> onOpenStream(int* ttcIndex) const override {
        const size_t glyphCount = SkToSizeT(fGlyphCount);
        sk_sp<SkData> emptyPathData = fEmptyGlyph.fPath.serialize();
        SkASSERT(SkIsAlign4(emptyPathData->size()));
        const SfntByteSlice emptySlice{emptyPathData->bytes(), emptyPathData->size()};

        std::vector<sk_sp<SkData>> serializedPaths;
        serializedPaths.reserve(fSparseGlyphs.size());
        std::vector<SfntByteSlice> pathSlices(glyphCount, emptySlice);

        for (const auto& entry : fSparseGlyphs) {
            sk_sp<SkData> data;
            if (entry.isDrawable()) {
                SkPath empty = SkPath::Rect(entry.fBounds);
                data = empty.serialize();
            } else {
                data = entry.fPath.serialize();
            }
            SkASSERT(SkIsAlign4(data->size()));
            SkASSERT(entry.fGlyphID < glyphCount);
            pathSlices[entry.fGlyphID] = SfntByteSlice{data->bytes(), data->size()};
            serializedPaths.push_back(std::move(data));
        }

        SfntOwnedBytes owned;
        if (!skia_rs_sfnt_custom_typeface_serialize(
                    fRustTypeface, pathSlices.data(), pathSlices.size(), &owned.buf)) {
            return nullptr;
        }
        *ttcIndex = 0;
        return SkMemoryStream::MakeCopy(owned.buf.ptr, owned.buf.len);
    }

    std::unique_ptr<SkStreamAsset> onOpenExistingStream(int*) const override { return nullptr; }
    sk_sp<SkTypeface> onMakeClone(const SkFontArguments&) const override { return sk_ref_sp(this); }
    int onCountGlyphs() const override {
        return skia_rs_sfnt_custom_typeface_glyph_count(fRustTypeface);
    }
    int onGetUPEM() const override { return skia_rs_sfnt_custom_typeface_upem(fRustTypeface); }
    bool onComputeBounds(SkRect* bounds) const override {
        SfntRect r{};
        if (!skia_rs_sfnt_custom_typeface_compute_bounds(fRustTypeface, &r)) {
            return false;
        }
        bounds->setLTRB(r.left, r.top, r.right, r.bottom);
        return true;
    }

    void getPostScriptGlyphNames(SkString*) const override {}
    bool onGlyphMaskNeedsCurrentColor() const override { return false; }
    int onGetVariationDesignPosition(
            SkSpan<SkFontArguments::VariationPosition::Coordinate>) const override {
        return 0;
    }
    int onGetVariationDesignParameters(SkSpan<SkFontParameters::Variation::Axis>) const override {
        return 0;
    }
    int onGetTableTags(SkSpan<SkFontTableTag>) const override { return 0; }
    size_t onGetTableData(SkFontTableTag, size_t, size_t, void*) const override { return 0; }
};

class SkUserScalerContext : public SkScalerContext {
public:
    SkUserScalerContext(SkUserTypeface& face,
                        const SkScalerContextEffects& effects,
                        const SkDescriptor* desc)
            : SkScalerContext(face, effects, desc), fMatrix(fRec.getSingleMatrix()) {}

    const SkUserTypeface* userTF() const {
        return static_cast<SkUserTypeface*>(this->getTypeface());
    }

protected:
    GlyphMetrics generateMetrics(const SkGlyph& glyph, SkArenaAlloc*) override {
        GlyphMetrics mx(glyph.maskFormat());
        SkScalar m9[9];
        fMatrix.get9(m9);

        SfntGlyphMetricsOut out{};
        skia_rs_sfnt_custom_typeface_generate_glyph_metrics(
                this->userTF()->fRustTypeface,
                glyph.getGlyphID(),
                m9,
                glyph.getSubXFixed(),
                glyph.getSubYFixed(),
                static_cast<uint8_t>(glyph.maskFormat()),
                &out);

        mx.advance = {out.advance_x, out.advance_y};
        mx.maskFormat = static_cast<SkMask::Format>(out.mask_format);
        mx.bounds.setLTRB(out.bounds.left, out.bounds.top, out.bounds.right, out.bounds.bottom);
        mx.neverRequestPath = out.never_request_path;
        mx.computeFromPath = out.compute_from_path;
        return mx;
    }

    void generateImage(const SkGlyph& glyph, void* imageBuffer) override {
        const auto& rec = this->userTF()->findGlyph(glyph.getGlyphID());
        if (!rec.isDrawable()) {
            this->generateImageFromPath(glyph, imageBuffer);
            return;
        }

        auto canvas = SkCanvas::MakeRasterDirectN32(glyph.width(),
                                                    glyph.height(),
                                                    static_cast<SkPMColor*>(imageBuffer),
                                                    glyph.rowBytes());
        if constexpr (kSfntShowTextBlitCoverage) {
            canvas->clear(0x33FF0000);
        } else {
            canvas->clear(SK_ColorTRANSPARENT);
        }

        canvas->translate(-glyph.left(), -glyph.top());
        canvas->translate(SkFixedToScalar(glyph.getSubXFixed()),
                          SkFixedToScalar(glyph.getSubYFixed()));
        canvas->drawDrawable(rec.fDrawable.get(), &fMatrix);
    }

    std::optional<SkScalerContext::GeneratedPath> generatePath(const SkGlyph& glyph) override {
        const auto& rec = this->userTF()->findGlyph(glyph.getGlyphID());
        SkASSERT(!rec.isDrawable());
        return {{rec.fPath.makeTransform(fMatrix), false}};
    }

    sk_sp<SkDrawable> generateDrawable(const SkGlyph& glyph) override {
        class DrawableMatrixWrapper final : public SkDrawable {
        public:
            DrawableMatrixWrapper(sk_sp<SkDrawable> drawable, const SkMatrix& m)
                    : fDrawable(std::move(drawable)), fMatrix(m) {}

            SkRect onGetBounds() override { return fMatrix.mapRect(fDrawable->getBounds()); }

            size_t onApproximateBytesUsed() override {
                return fDrawable->approximateBytesUsed() + sizeof(DrawableMatrixWrapper);
            }

            void onDraw(SkCanvas* canvas) override {
                if constexpr (kSfntShowTextBlitCoverage) {
                    SkPaint paint;
                    paint.setColor(0x3300FF00);
                    paint.setStyle(SkPaint::kFill_Style);
                    canvas->drawRect(this->onGetBounds(), paint);
                }
                canvas->drawDrawable(fDrawable.get(), &fMatrix);
            }

        private:
            const sk_sp<SkDrawable> fDrawable;
            const SkMatrix fMatrix;
        };

        const auto& rec = this->userTF()->findGlyph(glyph.getGlyphID());
        return rec.fDrawable ? sk_make_sp<DrawableMatrixWrapper>(rec.fDrawable, fMatrix) : nullptr;
    }

    void generateFontMetrics(SkFontMetrics* metrics) override {
        SkScalar m9[9];
        fMatrix.get9(m9);
        SfntFontMetrics out{};
        skia_rs_sfnt_custom_typeface_generate_font_metrics(
                this->userTF()->fRustTypeface, m9, &out);
        *metrics = sfnt_from_metrics(out);
    }

private:
    const SkMatrix fMatrix;
};

std::unique_ptr<SkScalerContext> SkUserTypeface::onCreateScalerContext(
        const SkScalerContextEffects& effects, const SkDescriptor* desc) const {
    return std::make_unique<SkUserScalerContext>(
            *const_cast<SkUserTypeface*>(this), effects, desc);
}

SkCustomTypefaceBuilder::SkCustomTypefaceBuilder() { sk_bzero(&fMetrics, sizeof(fMetrics)); }

void SkCustomTypefaceBuilder::setMetrics(const SkFontMetrics& fm, float scale) {
    const SfntFontMetrics src = sfnt_to_metrics(fm);
    SfntFontMetrics dst{};
    skia_rs_sfnt_scale_font_metrics(&src, scale, scale, &dst);
    fMetrics = sfnt_from_metrics(dst);
}

void SkCustomTypefaceBuilder::setFontStyle(SkFontStyle style) { fStyle = style; }

SkCustomTypefaceBuilder::GlyphRec& SkCustomTypefaceBuilder::ensureStorage(SkGlyphID index) {
    if (index >= fGlyphRecs.size()) {
        fGlyphRecs.resize(SkToSizeT(index) + 1);
    }
    return fGlyphRecs[index];
}

void SkCustomTypefaceBuilder::setGlyph(SkGlyphID index, float advance, const SkPath& path) {
    auto& rec = this->ensureStorage(index);
    rec.fAdvance = advance;
    rec.fPath = path;
    rec.fDrawable = nullptr;
}

void SkCustomTypefaceBuilder::setGlyph(SkGlyphID index,
                                       float advance,
                                       sk_sp<SkDrawable> drawable,
                                       const SkRect& bounds) {
    auto& rec = this->ensureStorage(index);
    rec.fAdvance = advance;
    rec.fDrawable = std::move(drawable);
    rec.fBounds = bounds;
    rec.fPath = SkPath();
}

sk_sp<SkTypeface> SkCustomTypefaceBuilder::detach() {
    if (fGlyphRecs.empty()) {
        return nullptr;
    }

    const size_t glyphCount = fGlyphRecs.size();
    const SkPath defaultPath;

    std::vector<SkUserTypeface::SparseGlyph> sparseGlyphs;
    std::vector<SfntSparseGlyphInput> sparseInputs;

    for (size_t i = 0; i < glyphCount; ++i) {
        auto& rec = fGlyphRecs[i];
        const bool isDraw = rec.isDrawable();
        const bool defaultPathRec = !isDraw && sfnt_is_default_path(rec.fPath, defaultPath);
        const SkRect unionRect = isDraw ? rec.fBounds : rec.fPath.getBounds();

        if (isDraw || !defaultPathRec) {
            sparseGlyphs.push_back(SkUserTypeface::SparseGlyph{
                    std::move(rec.fPath),
                    std::move(rec.fDrawable),
                    rec.fBounds,
                    SkTo<SkGlyphID>(i),
            });
        }

        if (isDraw || !sfnt_is_pos_zero_f32(rec.fAdvance) || !sfnt_is_zero_rect(rec.fBounds) ||
            !unionRect.isEmpty()) {
            sparseInputs.push_back(SfntSparseGlyphInput{
                    rec.fAdvance,
                    sfnt_to_rect(rec.fBounds),
                    sfnt_to_rect(unionRect),
                    SkTo<SkGlyphID>(i),
                    isDraw,
            });
        }
    }

    // Release the dense builder storage immediately so it never lingers in RSS.
    std::vector<GlyphRec>().swap(fGlyphRecs);
    sparseGlyphs.shrink_to_fit();

    const SfntFontMetrics baseFm = sfnt_to_metrics(fMetrics);
    SfntFontMetrics finalFm{};
    SfntCustomTypeface* rustTf = skia_rs_sfnt_custom_typeface_create_sparse(
            sfnt_style_to_i32(fStyle),
            &baseFm,
            glyphCount,
            sparseInputs.data(),
            sparseInputs.size(),
            &finalFm);
    if (!rustTf) {
        return nullptr;
    }
    fMetrics = sfnt_from_metrics(finalFm);

    return sk_sp<SkUserTypeface>(new SkUserTypeface(
            fStyle, rustTf, SkToInt(glyphCount), std::move(sparseGlyphs)));
}

sk_sp<SkTypeface> SkCustomTypefaceBuilder::Deserialize(SkStream* stream) {
    SfntAutoRestorePosition arp(stream);

    SfntDeserializedGuard parsed(skia_rs_sfnt_custom_typeface_deserialize(
            stream, sfnt_custom_stream_read_cb, sfnt_custom_stream_remaining_below_cb));
    if (!parsed.ptr) {
        return nullptr;
    }

    SfntFontMetrics rawMetrics{};
    int32_t rawStyle = 0;
    size_t glyphCount = 0;
    if (!skia_rs_sfnt_custom_typeface_deserialized_header(
                parsed.ptr, &rawMetrics, &rawStyle, &glyphCount)) {
        return nullptr;
    }
    if (glyphCount == 0) {
        arp.markDone();
        return nullptr;
    }

    SfntFontMetrics baseFm{};
    skia_rs_sfnt_scale_font_metrics(&rawMetrics, 1.0f, 1.0f, &baseFm);
    const SkFontStyle style = sfnt_style_from_i32(rawStyle);
    const SkPath defaultPath;

    std::vector<SkUserTypeface::SparseGlyph> sparseGlyphs;
    std::vector<SfntSparseGlyphInput> sparseInputs;

    for (size_t i = 0; i < glyphCount; ++i) {
        SfntDeserializedGlyph g{};
        if (!skia_rs_sfnt_custom_typeface_deserialized_glyph(parsed.ptr, i, &g)) {
            return nullptr;
        }
        size_t bytesRead = 0;
        auto path = SkPath::ReadFromMemory(g.path_data.ptr, g.path_data.len, &bytesRead);
        if (!path.has_value() || (bytesRead != g.path_data.len)) {
            return nullptr;
        }
        const SkRect unionRect = path->getBounds();
        if (!sfnt_is_default_path(*path, defaultPath)) {
            sparseGlyphs.push_back(SkUserTypeface::SparseGlyph{
                    std::move(*path),
                    nullptr,
                    SkRect::MakeEmpty(),
                    SkTo<SkGlyphID>(i),
            });
        }
        if (!sfnt_is_pos_zero_f32(g.advance) || !unionRect.isEmpty()) {
            sparseInputs.push_back(SfntSparseGlyphInput{
                    g.advance,
                    SfntRect{0.0f, 0.0f, 0.0f, 0.0f},
                    sfnt_to_rect(unionRect),
                    SkTo<SkGlyphID>(i),
                    false,
            });
        }
    }

    sparseGlyphs.shrink_to_fit();
    SfntFontMetrics finalFm{};
    SfntCustomTypeface* rustTf = skia_rs_sfnt_custom_typeface_create_sparse(
            rawStyle,
            &baseFm,
            glyphCount,
            sparseInputs.data(),
            sparseInputs.size(),
            &finalFm);
    if (!rustTf) {
        return nullptr;
    }

    arp.markDone();
    return sk_sp<SkUserTypeface>(new SkUserTypeface(
            style, rustTf, SkToInt(glyphCount), std::move(sparseGlyphs)));
}

sk_sp<SkTypeface> SkCustomTypefaceBuilder::MakeFromStream(std::unique_ptr<SkStreamAsset> stream,
                                                          const SkFontArguments&) {
    return Deserialize(stream.get());
}

// ============================================================================
// 5. SkOrderedFontMgr (`src/utils/SkOrderedFontMgr.cpp`)
// ============================================================================

SkOrderedFontMgr::SkOrderedFontMgr() {}
SkOrderedFontMgr::~SkOrderedFontMgr() {}

void SkOrderedFontMgr::append(sk_sp<SkFontMgr> fm) { fList.push_back(std::move(fm)); }

int SkOrderedFontMgr::onCountFamilies() const {
    SfntOrderedCountCtx ctx{&fList};
    return skia_rs_sfnt_ordered_fm_count_families(fList.size(), &ctx, sfnt_ordered_count_cb);
}

void SkOrderedFontMgr::onGetFamilyName(int index, SkString* familyName) const {
    SfntOrderedCountCtx ctx{&fList};
    const SfntOrderedFamilyResolveOut res = skia_rs_sfnt_ordered_fm_resolve_family_index(
            fList.size(), index, &ctx, sfnt_ordered_count_cb);
    if (res.found) {
        fList[res.fm_index]->getFamilyName(res.local_index, familyName);
    }
}

sk_sp<SkFontStyleSet> SkOrderedFontMgr::onCreateStyleSet(int index) const {
    SfntOrderedCountCtx ctx{&fList};
    const SfntOrderedFamilyResolveOut res = skia_rs_sfnt_ordered_fm_resolve_family_index(
            fList.size(), index, &ctx, sfnt_ordered_count_cb);
    if (res.found) {
        return fList[res.fm_index]->createStyleSet(res.local_index);
    }
    return nullptr;
}

sk_sp<SkFontStyleSet> SkOrderedFontMgr::onMatchFamily(const char familyName[]) const {
    SfntOrderedMatchFamilyCtx ctx{&fList, familyName, nullptr};
    size_t idx = 0;
    if (skia_rs_sfnt_ordered_fm_find_first(
                fList.size(), &ctx, sfnt_ordered_match_family_cb, &idx)) {
        return std::move(ctx.result);
    }
    return nullptr;
}

sk_sp<SkTypeface> SkOrderedFontMgr::onMatchFamilyStyle(const char family[],
                                                       const SkFontStyle& style) const {
    SfntOrderedMatchStyleCtx ctx{&fList, family, &style, nullptr};
    size_t idx = 0;
    if (skia_rs_sfnt_ordered_fm_find_first(
                fList.size(), &ctx, sfnt_ordered_match_style_cb, &idx)) {
        return std::move(ctx.result);
    }
    return nullptr;
}

sk_sp<SkTypeface> SkOrderedFontMgr::onMatchFamilyStyleCharacter(const char familyName[],
                                                                const SkFontStyle& style,
                                                                const char* bcp47[],
                                                                int bcp47Count,
                                                                SkUnichar uni) const {
    SfntOrderedMatchCharCtx ctx{&fList, familyName, &style, bcp47, bcp47Count, uni, nullptr};
    size_t idx = 0;
    if (skia_rs_sfnt_ordered_fm_find_first(
                fList.size(), &ctx, sfnt_ordered_match_char_cb, &idx)) {
        return std::move(ctx.result);
    }
    return nullptr;
}

sk_sp<SkTypeface> SkOrderedFontMgr::onLegacyMakeTypeface(const char family[],
                                                         SkFontStyle style) const {
    SfntOrderedMatchStyleCtx ctx{&fList, family, &style, nullptr};
    size_t idx = 0;
    if (skia_rs_sfnt_ordered_fm_find_first(
                fList.size(), &ctx, sfnt_ordered_match_style_cb, &idx)) {
        return fList[idx]->legacyMakeTypeface(family, style);
    }
    return nullptr;
}

sk_sp<SkTypeface> SkOrderedFontMgr::onMakeFromData(sk_sp<SkData>, int) const { return nullptr; }

sk_sp<SkTypeface> SkOrderedFontMgr::onMakeFromStreamIndex(std::unique_ptr<SkStreamAsset>,
                                                          int) const {
    return nullptr;
}

sk_sp<SkTypeface> SkOrderedFontMgr::onMakeFromStreamArgs(std::unique_ptr<SkStreamAsset>,
                                                         const SkFontArguments&) const {
    return nullptr;
}

sk_sp<SkTypeface> SkOrderedFontMgr::onMakeFromFile(const char[], int) const { return nullptr; }

// ============================================================================
// 6. SkTypeface_proxy & SkScalerContext_proxy (`src/ports/SkTypeface_proxy.cpp`)
// ============================================================================

int SkTypeface_proxy::onGetUPEM() const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->getUnitsPerEm();
}

std::unique_ptr<SkStreamAsset> SkTypeface_proxy::onOpenStream(int* ttcIndex) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onOpenStream(ttcIndex);
}

sk_sp<SkTypeface> SkTypeface_proxy::onMakeClone(const SkFontArguments& args) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onMakeClone(args);
}

bool SkTypeface_proxy::onGlyphMaskNeedsCurrentColor() const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->glyphMaskNeedsCurrentColor();
}

int SkTypeface_proxy::onGetVariationDesignPosition(
        SkSpan<SkFontArguments::VariationPosition::Coordinate> coordinates) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onGetVariationDesignPosition(coordinates);
}

int SkTypeface_proxy::onGetVariationDesignParameters(
        SkSpan<SkFontParameters::Variation::Axis> parameters) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onGetVariationDesignParameters(parameters);
}

SkFontStyle SkTypeface_proxy::onGetFontStyle() const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onGetFontStyle();
}

bool SkTypeface_proxy::onGetFixedPitch() const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onGetFixedPitch();
}

void SkTypeface_proxy::onGetFamilyName(SkString* familyName) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    fRealTypeface->onGetFamilyName(familyName);
}

bool SkTypeface_proxy::onGetPostScriptName(SkString* postScriptName) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->getPostScriptName(postScriptName);
}

int SkTypeface_proxy::onGetResourceName(SkString* resourceName) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->getResourceName(resourceName);
}

SkTypeface::LocalizedStrings* SkTypeface_proxy::onCreateFamilyNameIterator() const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->createFamilyNameIterator();
}

int SkTypeface_proxy::onGetTableTags(SkSpan<SkFontTableTag> tags) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->readTableTags(tags);
}

size_t SkTypeface_proxy::onGetTableData(SkFontTableTag tag,
                                        size_t offset,
                                        size_t length,
                                        void* data) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->getTableData(tag, offset, length, data);
}

std::unique_ptr<SkScalerContext> SkTypeface_proxy::onCreateScalerContext(
        const SkScalerContextEffects& effects, const SkDescriptor* desc) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return std::make_unique<SkScalerContext_proxy>(
            fRealTypeface->onCreateScalerContextAsProxyTypeface(
                    effects, desc, const_cast<SkTypeface_proxy*>(this)),
            *const_cast<SkTypeface_proxy*>(this),
            effects,
            desc);
}

void SkTypeface_proxy::onFilterRec(SkScalerContextRec* rec) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    fRealTypeface->onFilterRec(rec);
}

void SkTypeface_proxy::onGetFontDescriptor(SkFontDescriptor* desc, bool* serialize) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    fRealTypeface->onGetFontDescriptor(desc, serialize);
}

void SkTypeface_proxy::getGlyphToUnicodeMap(SkSpan<SkUnichar> glyphToUnicode) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    fRealTypeface->getGlyphToUnicodeMap(glyphToUnicode);
}

void SkTypeface_proxy::getPostScriptGlyphNames(SkString* names) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->getPostScriptGlyphNames(names);
}

std::unique_ptr<SkAdvancedTypefaceMetrics> SkTypeface_proxy::onGetAdvancedMetrics() const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onGetAdvancedMetrics();
}

void SkTypeface_proxy::onCharsToGlyphs(SkSpan<const SkUnichar> chars,
                                       SkSpan<SkGlyphID> glyphs) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    fRealTypeface->unicharsToGlyphs(chars, glyphs);
}

int SkTypeface_proxy::onCountGlyphs() const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->countGlyphs();
}

void* SkTypeface_proxy::onGetCTFontRef() const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onGetCTFontRef();
}

bool SkTypeface_proxy::onGetKerningPairAdjustments(SkSpan<const SkGlyphID> glyphs,
                                                   SkSpan<int32_t> adjustments) const {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealTypeface.get()));
    return fRealTypeface->onGetKerningPairAdjustments(glyphs, adjustments);
}

SkScalerContext_proxy::SkScalerContext_proxy(std::unique_ptr<SkScalerContext> realScalerContext,
                                             SkTypeface_proxy& proxyTypeface,
                                             const SkScalerContextEffects& effects,
                                             const SkDescriptor* desc)
        : SkScalerContext(proxyTypeface, effects, desc)
        , fRealScalerContext(std::move(realScalerContext)) {}

SkScalerContext::GlyphMetrics SkScalerContext_proxy::generateMetrics(const SkGlyph& glyph,
                                                                     SkArenaAlloc* alloc) {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealScalerContext.get()));
    return fRealScalerContext->generateMetrics(glyph, alloc);
}

void SkScalerContext_proxy::generateImage(const SkGlyph& glyph, void* imageBuffer) {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealScalerContext.get()));
    fRealScalerContext->generateImage(glyph, imageBuffer);
}

std::optional<SkScalerContext::GeneratedPath> SkScalerContext_proxy::generatePath(
        const SkGlyph& glyph) {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealScalerContext.get()));
    return fRealScalerContext->generatePath(glyph);
}

sk_sp<SkDrawable> SkScalerContext_proxy::generateDrawable(const SkGlyph& glyph) {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealScalerContext.get()));
    return fRealScalerContext->generateDrawable(glyph);
}

void SkScalerContext_proxy::generateFontMetrics(SkFontMetrics* metrics) {
    SkASSERT(skia_rs_sfnt_proxy_validate_target(fRealScalerContext.get()));
    fRealScalerContext->generateFontMetrics(metrics);
}
