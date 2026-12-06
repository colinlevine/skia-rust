/*
 * Safe Rust bridge for:
 *   src/core/SkFont.cpp
 *   src/core/SkFont_serial.cpp
 *   src/core/SkFontDescriptor.cpp
 *   src/core/SkFontMetricsPriv.cpp
 *   src/core/SkFontStream.cpp
 * (Phase 1 Layer 5.1 skia-rs-text, GN target :core).
 */

#include "include/core/SkData.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkMatrix.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPath.h"
#include "include/core/SkPathEffect.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkStream.h"
#include "include/core/SkStrikeRef.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkMalloc.h"
#include "include/private/SkOnlyStackAllocatable.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "src/core/SkAutoMalloc.h"
#include "src/core/SkFontDescriptor.h"
#include "src/core/SkFontMetricsPriv.h"
#include "src/core/SkFontPriv.h"
#include "src/core/SkFontStream.h"
#include "src/core/SkGlyph.h"
#include "src/core/SkPaintDefaults.h"
#include "src/core/SkReadBuffer.h"
#include "src/core/SkStreamPriv.h"
#include "src/core/SkStrike.h"
#include "src/core/SkStrikeSpec.h"
#include "src/core/SkWriteBuffer.h"
#include "src/core/SkZip.h"
#include "src/rust_bridge/gen/skia_rs_text.h"

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <optional>
#include <utility>

using namespace skia_private;

namespace {
static_assert(sizeof(SkFontMetrics) == 16 * 4, "SkFontMetrics layout");
static_assert(sizeof(SkRect) == 16, "SkRect layout");
static_assert(sizeof(SkPoint) == sizeof(SkiaRsPoint), "SkPoint layout");
static_assert(sizeof(SkMatrix) == sizeof(Matrix), "SkMatrix layout");

#ifndef SKIA_RS_U_const_Rect_anonymous_rs_rect_const_SkRect_82132a
#define SKIA_RS_U_const_Rect_anonymous_rs_rect_const_SkRect_82132a
inline const Rect* rs_rect(const SkRect* r) { return reinterpret_cast<const Rect*>(r); }
#endif
#ifndef SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_304e97
#define SKIA_RS_U_Rect_anonymous_rs_rect_SkRect_304e97
inline Rect* rs_rect(SkRect* r) { return reinterpret_cast<Rect*>(r); }
#endif
#ifndef SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_pt_const_SkPoint_a138a0
#define SKIA_RS_U_const_SkiaRsPoint_anonymous_rs_pt_const_SkPoint_a138a0
inline const SkiaRsPoint* rs_pt(const SkPoint* p) { return reinterpret_cast<const SkiaRsPoint*>(p); }
#endif
inline SkiaRsPoint* rs_pt(SkPoint* p) { return reinterpret_cast<SkiaRsPoint*>(p); }
#ifndef SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
#define SKIA_RS_U_const_Matrix_anonymous_rs_mat_const_SkMatrix_a2b1fd
inline const Matrix* rs_mat(const SkMatrix* m) { return reinterpret_cast<const Matrix*>(m); }
#endif
}  // namespace

// ============================================================================
// SkFont.cpp
// ============================================================================

#define kDefault_Size    SkPaintDefaults_TextSize
#define kDefault_Flags   SkFont::kBaselineSnap_PrivFlag
#define kDefault_Edging  SkFont::Edging::kAntiAlias
#define kDefault_Hinting SkPaintDefaults_Hinting

SkFont::SkFont(sk_sp<SkTypeface> face, SkScalar size, SkScalar scaleX, SkScalar skewX)
    : fTypeface(face ? std::move(face) : SkTypeface::MakeEmpty())
    , fSize(skia_rs_text_font_valid_size(size))
    , fScaleX(scaleX)
    , fSkewX(skewX)
    , fFlags(kDefault_Flags)
    , fEdging(static_cast<unsigned>(kDefault_Edging))
    , fHinting(static_cast<unsigned>(kDefault_Hinting)) {}

SkFont::SkFont(sk_sp<SkTypeface> face, SkScalar size) : SkFont(std::move(face), size, 1, 0) {}
SkFont::SkFont(sk_sp<SkTypeface> face) : SkFont(std::move(face), kDefault_Size, 1, 0) {}
SkFont::SkFont() : SkFont(nullptr, kDefault_Size) {}

bool SkFont::operator==(const SkFont& b) const {
    return fTypeface.get() == b.fTypeface.get() && fSize == b.fSize &&
           fScaleX == b.fScaleX && fSkewX == b.fSkewX && fFlags == b.fFlags &&
           fEdging == b.fEdging && fHinting == b.fHinting;
}

void SkFont::dump() const {
    SkDebugf("typeface %p\nsize %g\nskewx %g\nscalex %g\nflags 0x%X\nedging %u\nhinting %u\n",
             fTypeface.get(), fSize, fSkewX, fScaleX, fFlags,
             (unsigned)fEdging, (unsigned)fHinting);
}

void SkFont::setTypeface(sk_sp<SkTypeface> tf) {
    fTypeface = tf ? std::move(tf) : SkTypeface::MakeEmpty();
}

#define SKIA_RS_FONT_FLAG_SETTER(Name, Mask) \
    void SkFont::set##Name(bool predicate) { \
        fFlags = skia_rs_text_font_set_clear_mask(fFlags, predicate, Mask); \
    }
SKIA_RS_FONT_FLAG_SETTER(ForceAutoHinting, kForceAutoHinting_PrivFlag)
SKIA_RS_FONT_FLAG_SETTER(EmbeddedBitmaps,  kEmbeddedBitmaps_PrivFlag)
SKIA_RS_FONT_FLAG_SETTER(Subpixel,         kSubpixel_PrivFlag)
SKIA_RS_FONT_FLAG_SETTER(LinearMetrics,    kLinearMetrics_PrivFlag)
SKIA_RS_FONT_FLAG_SETTER(Embolden,         kEmbolden_PrivFlag)
SKIA_RS_FONT_FLAG_SETTER(BaselineSnap,     kBaselineSnap_PrivFlag)
#undef SKIA_RS_FONT_FLAG_SETTER

void SkFont::setEdging(Edging e) { fEdging = SkToU8(e); }
void SkFont::setHinting(SkFontHinting h) { fHinting = SkToU8(h); }
void SkFont::setSize(SkScalar size) { fSize = skia_rs_text_font_valid_size(size); }
void SkFont::setScaleX(SkScalar scale) { fScaleX = scale; }
void SkFont::setSkewX(SkScalar skew) { fSkewX = skew; }

SkFont SkFont::makeWithSize(SkScalar newSize) const {
    SkFont font = *this;
    font.setSize(newSize);
    return font;
}

SkScalar SkFont::setupForAsPaths(SkPaint* paint) {
    const SetupForAsPathsResult res = skia_rs_text_font_setup_for_as_paths(fFlags, fEdging, fSize);
    fFlags = res.flags;
    fEdging = res.edging;
    fHinting = res.hinting;
    fSize = res.size;
    if (paint) {
        paint->setStyle(SkPaint::kFill_Style);
        paint->setPathEffect(nullptr);
    }
    return res.scale;
}

bool SkFont::hasSomeAntiAliasing() const { return skia_rs_text_font_has_some_aa(fEdging); }
SkGlyphID SkFont::unicharToGlyph(SkUnichar uni) const { return this->getTypeface()->unicharToGlyph(uni); }
void SkFont::unicharsToGlyphs(SkSpan<const SkUnichar> unis, SkSpan<SkGlyphID> glyphs) const {
    this->getTypeface()->unicharsToGlyphs(unis, glyphs);
}
size_t SkFont::textToGlyphs(const void* text, size_t byteLength, SkTextEncoding encoding,
                            SkSpan<SkGlyphID> glyphs) const {
    return this->getTypeface()->textToGlyphs(text, byteLength, encoding, glyphs);
}

SkScalar SkFont::measureText(const void* text, size_t length, SkTextEncoding encoding,
                             SkRect* bounds, const SkPaint* paint) const {
    SkAutoToGlyphs atg(*this, text, length, encoding);
    const SkSpan<const SkGlyphID> glyphIDs = atg.glyphs();
    if (glyphIDs.empty()) {
        if (bounds) { bounds->setEmpty(); }
        return 0;
    }

    auto [strikeSpec, strikeToSourceScale] = SkStrikeSpec::MakeCanonicalized(*this, paint);
    SkBulkGlyphMetrics metrics{strikeSpec};
    SkSpan<const SkGlyph*> glyphs = metrics.glyphs(glyphIDs);

    const size_t n = glyphs.size();
    AutoSTArray<64, float> advances(n);
    AutoSTArray<64, SkRect> rects(bounds ? n : 0);
    for (size_t i = 0; i < n; ++i) {
        advances[i] = glyphs[i]->advanceX();
        if (bounds) { rects[i] = glyphs[i]->rect(); }
    }
    return skia_rs_text_measure_glyphs(
            advances.data(), bounds ? rs_rect(rects.data()) : nullptr, n,
            strikeToSourceScale, rs_rect(bounds));
}

SkStrikeRef SkFont::makeStrikeRef() const {
    auto [strikeSpec, strikeToSourceScale] = SkStrikeSpec::MakeCanonicalized(*this);
    return SkStrikeRef(strikeSpec.findOrCreateStrike(), strikeToSourceScale);
}

void SkFont::getWidthsBounds(SkSpan<const SkGlyphID> glyphIDs, SkSpan<SkScalar> widths,
                             SkSpan<SkRect> bounds, const SkPaint* paint) const {
    auto [strikeSpec, strikeToSourceScale] = SkStrikeSpec::MakeCanonicalized(*this, paint);
    SkBulkGlyphMetrics metrics{strikeSpec};
    SkSpan<const SkGlyph*> glyphs = metrics.glyphs(glyphIDs);

    if (!bounds.empty()) {
        const size_t n = std::min(bounds.size(), glyphs.size());
        for (size_t i = 0; i < n; ++i) {
            bounds[i] = glyphs[i]->rect();
        }
        skia_rs_text_scale_rects(rs_rect(bounds.data()), n, strikeToSourceScale);
    }
    if (!widths.empty()) {
        const size_t n = std::min(widths.size(), glyphs.size());
        for (auto [width, glyph] : SkMakeZip(widths.first(n), glyphs.first(n))) {
            width = glyph->advanceX() * strikeToSourceScale;
        }
    }
}

void SkFont::getPos(SkSpan<const SkGlyphID> glyphIDs, SkSpan<SkPoint> pos, SkPoint origin) const {
    auto [strikeSpec, strikeToSourceScale] = SkStrikeSpec::MakeCanonicalized(*this);
    SkBulkGlyphMetrics metrics{strikeSpec};
    SkSpan<const SkGlyph*> glyphs = metrics.glyphs(glyphIDs);

    const size_t n = std::min(pos.size(), glyphs.size());
    AutoSTArray<64, SkPoint> advances(n);
    for (size_t i = 0; i < n; ++i) { advances[i] = glyphs[i]->advanceVector(); }
    skia_rs_text_accumulate_positions(
            rs_pt(advances.data()), n, strikeToSourceScale, rs_pt(&origin), rs_pt(pos.data()));
}

void SkFont::getXPos(SkSpan<const SkGlyphID> gIDs, SkSpan<SkScalar> xpos, SkScalar origin) const {
    auto [strikeSpec, strikeToSourceScale] = SkStrikeSpec::MakeCanonicalized(*this);
    SkBulkGlyphMetrics metrics{strikeSpec};
    SkSpan<const SkGlyph*> glyphs = metrics.glyphs(gIDs);

    const size_t n = std::min(xpos.size(), glyphs.size());
    AutoSTArray<64, float> advances(n);
    for (size_t i = 0; i < n; ++i) { advances[i] = glyphs[i]->advanceX(); }
    skia_rs_text_accumulate_x_positions(advances.data(), n, strikeToSourceScale, origin, xpos.data());
}

void SkFont::getPaths(SkSpan<const SkGlyphID> glyphIDs,
                      void (*proc)(const SkPath*, const SkMatrix&, void*), void* ctx) const {
    SkFont font(*this);
    SkScalar scale = font.setupForAsPaths(nullptr);
    const SkMatrix mx = SkMatrix::Scale(scale, scale);

    SkStrikeSpec strikeSpec = SkStrikeSpec::MakeWithNoDevice(font);
    SkBulkGlyphMetricsAndPaths paths{strikeSpec};
    for (auto glyph : paths.glyphs(glyphIDs)) {
        proc(glyph->path(), mx, ctx);
    }
}

std::optional<SkPath> SkFont::getPath(SkGlyphID glyphID) const {
    std::optional<SkPath> result;
    this->getPaths({&glyphID, 1}, [](const SkPath* path, const SkMatrix& mx, void* ctx) {
        if (path) {
            *static_cast<std::optional<SkPath>*>(ctx) = path->tryMakeTransform(mx);
        }
    }, &result);
    return result;
}

SkScalar SkFont::getMetrics(SkFontMetrics* metrics) const {
    auto [strikeSpec, strikeToSourceScale] = SkStrikeSpec::MakeCanonicalized(*this, nullptr);
    SkFontMetrics storage;
    if (!metrics) { metrics = &storage; }
    *metrics = strikeSpec.findOrCreateStrike()->getFontMetrics();
    if (strikeToSourceScale != 1) {
        SkFontPriv::ScaleFontMetrics(metrics, strikeToSourceScale);
    }
    return skia_rs_text_font_metrics_spacing(reinterpret_cast<const FontMetrics*>(metrics));
}

void SkFontPriv::ScaleFontMetrics(SkFontMetrics* metrics, SkScalar scale) {
    skia_rs_text_scale_font_metrics(reinterpret_cast<FontMetrics*>(metrics), scale);
}

SkRect SkFontPriv::GetFontBounds(const SkFont& font) {
    SkRect tfBounds = font.getTypeface()->getBounds();
    SkRect out;
    skia_rs_text_font_get_bounds(
            font.getSize(), font.getScaleX(), font.getSkewX(), rs_rect(&tfBounds), rs_rect(&out));
    return out;
}

SkScalar SkFontPriv::ApproximateTransformedTextSize(const SkFont& font, const SkMatrix& matrix,
                                                    const SkPoint& textLocation) {
    return skia_rs_text_font_approx_transformed_size(font.getSize(), rs_mat(&matrix), rs_pt(&textLocation));
}

size_t SkFontPriv::CountTextElements(const void* text, size_t byteLength, SkTextEncoding encoding) {
    return skia_rs_text_count_elements(
            static_cast<const uint8_t*>(text), byteLength, static_cast<int32_t>(encoding));
}

void SkFontPriv::GlyphsToUnichars(const SkFont& font, const SkGlyphID glyphs[], int count,
                                  SkUnichar text[]) {
    if (count <= 0) { return; }
    auto typeface = font.getTypeface();
    const unsigned numGlyphsInTypeface = typeface->countGlyphs();
    AutoTArray<SkUnichar> unichars(static_cast<size_t>(numGlyphsInTypeface));
    typeface->getGlyphToUnicodeMap(unichars);
    skia_rs_text_glyphs_to_unichars(
            glyphs, static_cast<size_t>(count), unichars.data(), numGlyphsInTypeface, text);
}

// ============================================================================
// SkFont_serial.cpp
// ============================================================================

void SkFontPriv::Flatten(const SkFont& font, SkWriteBuffer& buffer) {
    const FontSerialPackResult res = skia_rs_text_font_pack_serial(
            font.fSize, font.fScaleX, font.fSkewX, font.fFlags, font.fEdging, font.fHinting,
            font.fTypeface != nullptr);
    buffer.write32(res.packed);
    if (res.write_size)     { buffer.writeScalar(font.fSize); }
    if (res.write_scale_x)  { buffer.writeScalar(font.fScaleX); }
    if (res.write_skew_x)   { buffer.writeScalar(font.fSkewX); }
    if (res.write_typeface) { buffer.writeTypeface(font.fTypeface.get()); }
}

bool SkFontPriv::Unflatten(SkFont* font, SkReadBuffer& buffer) {
    const FontSerialUnpackResult res = skia_rs_text_font_unpack_serial(buffer.read32());
    font->fSize = res.has_byte_size ? res.byte_size : buffer.readScalar();
    if (res.has_scale_x)  { font->fScaleX = buffer.readScalar(); }
    if (res.has_skew_x)   { font->fSkewX = buffer.readScalar(); }
    if (res.has_typeface) { font->setTypeface(buffer.readTypeface()); }
    font->fFlags = res.flags;
    font->fEdging = res.edging;
    font->fHinting = res.hinting;
    return buffer.isValid();
}

// ============================================================================
// SkFontMetricsPriv.cpp
// ============================================================================

void SkFontMetricsPriv::Flatten(SkWriteBuffer& buffer, const SkFontMetrics& m) {
    buffer.writeUInt(m.fFlags);
    const SkScalar scalars[15] = {
        m.fTop, m.fAscent, m.fDescent, m.fBottom, m.fLeading, m.fAvgCharWidth,
        m.fMaxCharWidth, m.fXMin, m.fXMax, m.fXHeight, m.fCapHeight,
        m.fUnderlineThickness, m.fUnderlinePosition, m.fStrikeoutThickness, m.fStrikeoutPosition,
    };
    for (SkScalar s : scalars) { buffer.writeScalar(s); }
}

std::optional<SkFontMetrics> SkFontMetricsPriv::MakeFromBuffer(SkReadBuffer& buffer) {
    SkASSERT(buffer.isValid());
    SkFontMetrics m;
    m.fFlags = buffer.readUInt();
    SkScalar* dsts[15] = {
        &m.fTop, &m.fAscent, &m.fDescent, &m.fBottom, &m.fLeading, &m.fAvgCharWidth,
        &m.fMaxCharWidth, &m.fXMin, &m.fXMax, &m.fXHeight, &m.fCapHeight,
        &m.fUnderlineThickness, &m.fUnderlinePosition, &m.fStrikeoutThickness, &m.fStrikeoutPosition,
    };
    for (SkScalar* p : dsts) { *p = buffer.readScalar(); }
    return buffer.isValid() ? std::optional<SkFontMetrics>(m) : std::nullopt;
}

// ============================================================================
// SkFontDescriptor.cpp
// ============================================================================

namespace {
enum FontDescriptorTag {
    kInvalid = 0x00, kFontFamilyName = 0x01, kFullName = 0x04, kPostscriptName = 0x06,
    kWeight = 0x10, kWidth = 0x11, kSlant = 0x12, kItalic = 0x13,
    kSyntheticBold = 0xF6, kSyntheticOblique = 0xF7, kPaletteIndex = 0xF8,
    kPaletteEntryOverrides = 0xF9, kFontVariation = 0xFA, kFactoryId = 0xFC,
    kFontIndex = 0xFD, kSentinel = 0xFF,
};

bool write_id(SkWStream* s, uint32_t id) { return s->writePackedUInt(id); }
bool write_uint(SkWStream* s, size_t n, uint32_t id) { return write_id(s, id) && s->writePackedUInt(n); }
bool write_scalar(SkWStream* s, SkScalar n, uint32_t id) { return write_id(s, id) && s->writeScalar(n); }
bool write_string(SkWStream* s, const SkString& str, uint32_t id) {
    return str.isEmpty() || (write_id(s, id) && s->writePackedUInt(str.size()) && s->write(str.c_str(), str.size()));
}
[[nodiscard]] size_t read_id(SkStream* s) {
    size_t i;
    return s->readPackedUInt(&i) ? i : static_cast<size_t>(kInvalid);
}
[[nodiscard]] bool read_string(SkStream* s, SkString* str) {
    size_t length;
    if (!s->readPackedUInt(&length)) { return false; }
    if (length > 0) {
        if (SkStreamPriv::RemainingLengthIsBelow(s, length)) { return false; }
        str->resize(length);
        if (s->read(str->data(), length) != length) { return false; }
    }
    return true;
}
template <typename T>
[[nodiscard]] bool read_packed_fit(SkStream* s, T* out) {
    size_t v;
    if (!s->readPackedUInt(&v) || !SkTFitsIn<T>(v)) { return false; }
    *out = SkTo<T>(v);
    return true;
}
}  // namespace

SkFontDescriptor::SkFontDescriptor() {}

bool SkFontDescriptor::Deserialize(SkStream* stream, SkFontDescriptor* result,
                                   SkTypeface::SkTypefaceStreamSanitizerProc sanitizer) {
    size_t styleBits;
    if (!stream->readPackedUInt(&styleBits)) { return false; }
    DescriptorStyleAxes axes = skia_rs_text_descriptor_unpack_style_bits(styleBits);

    for (size_t id; (id = read_id(stream)) != kSentinel;) {
        switch (id) {
            case kFontFamilyName: if (!read_string(stream, &result->fFamilyName)) { return false; } break;
            case kFullName:       if (!read_string(stream, &result->fFullName)) { return false; } break;
            case kPostscriptName: if (!read_string(stream, &result->fPostscriptName)) { return false; } break;
            case kWeight:         if (!stream->readScalar(&axes.weight)) { return false; } break;
            case kWidth:          if (!stream->readScalar(&axes.width)) { return false; } break;
            case kSlant:          if (!stream->readScalar(&axes.slant)) { return false; } break;
            case kItalic:         if (!stream->readScalar(&axes.italic)) { return false; } break;
            case kFontVariation: {
                if (!read_packed_fit(stream, &result->fCoordinateCount)) { return false; }
                const size_t n = static_cast<size_t>(result->fCoordinateCount);
                if (SkStreamPriv::RemainingLengthIsBelow(stream, n)) { return false; }
                result->fVariation.reset(n);
                for (size_t i = 0; i < n; ++i) {
                    if (!stream->readU32(&result->fVariation[i].axis) ||
                        !stream->readScalar(&result->fVariation[i].value)) { return false; }
                }
                break;
            }
            case kFontIndex:    if (!read_packed_fit(stream, &result->fCollectionIndex)) { return false; } break;
            case kPaletteIndex: if (!read_packed_fit(stream, &result->fPaletteIndex)) { return false; } break;
            case kPaletteEntryOverrides: {
                if (!read_packed_fit(stream, &result->fPaletteEntryOverrideCount)) { return false; }
                const size_t n = static_cast<size_t>(result->fPaletteEntryOverrideCount);
                if (SkStreamPriv::RemainingLengthIsBelow(stream, n)) { return false; }
                result->fPaletteEntryOverrides.reset(n);
                for (size_t i = 0; i < n; ++i) {
                    if (!read_packed_fit(stream, &result->fPaletteEntryOverrides[i].index) ||
                        !stream->readU32(&result->fPaletteEntryOverrides[i].color)) { return false; }
                }
                break;
            }
            case kSyntheticBold:    result->fSyntheticBold = true; break;
            case kSyntheticOblique: result->fSyntheticOblique = true; break;
            case kFactoryId:        if (!read_packed_fit(stream, &result->fFactoryId)) { return false; } break;
            default:
                SkDEBUGFAIL("Unknown id used by a font descriptor");
                return false;
        }
    }

    const TextFontStyle style = skia_rs_text_font_style_from_axes(axes);
    result->fStyle = SkFontStyle(style.weight,
                                 static_cast<SkFontStyle::Width>(style.width),
                                 static_cast<SkFontStyle::Slant>(style.slant));

    size_t length;
    if (!stream->readPackedUInt(&length)) { return false; }
    if (length > 0) {
        if (SkStreamPriv::RemainingLengthIsBelow(stream, length)) { return false; }
        sk_sp<SkData> data(SkData::MakeUninitialized(length));
        if (stream->read(data->writable_data(), length) != length) {
            SkDEBUGFAIL("Could not read font data");
            return false;
        }
        if (sanitizer) {
            data = sanitizer(std::move(data));
            if (!data) { return false; }
        }
        result->fStream = SkMemoryStream::Make(std::move(data));
    }
    return true;
}

bool SkFontDescriptor::serialize(SkWStream* stream) const {
    const DescriptorStylePackResult packed = skia_rs_text_descriptor_pack_style(
            fStyle.weight(), fStyle.width(), static_cast<uint8_t>(fStyle.slant()));
    if (!stream->writePackedUInt(packed.style_bits) ||
        !write_string(stream, fFamilyName, kFontFamilyName) ||
        !write_string(stream, fFullName, kFullName) ||
        !write_string(stream, fPostscriptName, kPostscriptName) ||
        !write_scalar(stream, packed.axes.weight, kWeight) ||
        !write_scalar(stream, packed.axes.width, kWidth) ||
        !write_scalar(stream, packed.axes.slant, kSlant) ||
        !write_scalar(stream, packed.axes.italic, kItalic)) { return false; }

    if (fCollectionIndex > 0 && !write_uint(stream, fCollectionIndex, kFontIndex)) { return false; }
    if (fPaletteIndex > 0 && !write_uint(stream, fPaletteIndex, kPaletteIndex)) { return false; }
    if (fCoordinateCount > 0) {
        if (!write_uint(stream, fCoordinateCount, kFontVariation)) { return false; }
        for (int i = 0; i < fCoordinateCount; ++i) {
            if (!stream->write32(fVariation[i].axis) || !stream->writeScalar(fVariation[i].value)) {
                return false;
            }
        }
    }
    if (fPaletteEntryOverrideCount > 0) {
        if (!write_uint(stream, fPaletteEntryOverrideCount, kPaletteEntryOverrides)) { return false; }
        for (int i = 0; i < fPaletteEntryOverrideCount; ++i) {
            if (!stream->writePackedUInt(fPaletteEntryOverrides[i].index) ||
                !stream->write32(fPaletteEntryOverrides[i].color)) { return false; }
        }
    }
    if (fSyntheticBold && !write_id(stream, kSyntheticBold)) { return false; }
    if (fSyntheticOblique && !write_id(stream, kSyntheticOblique)) { return false; }
    if (!write_uint(stream, fFactoryId, kFactoryId) || !stream->writePackedUInt(kSentinel)) {
        return false;
    }

    if (fStream) {
        std::unique_ptr<SkStreamAsset> fontStream = fStream->duplicate();
        size_t length = fontStream->getLength();
        return stream->writePackedUInt(length) && stream->writeStream(fontStream.get(), length);
    }
    return stream->writePackedUInt(0);
}

SkFontStyle::Width SkFontDescriptor::SkFontStyleWidthForWidthAxisValue(SkScalar width) {
    return static_cast<SkFontStyle::Width>(skia_rs_text_font_style_width_for_axis(width));
}
SkScalar SkFontDescriptor::SkFontWidthAxisValueForStyleWidth(int width) {
    return skia_rs_text_font_width_axis_for_style(width);
}

// ============================================================================
// SkFontStream.cpp
// ============================================================================

namespace {
constexpr size_t kSharedTTHeaderSize = 16;
constexpr size_t kSFNTHeaderSize     = 12;
constexpr size_t kSFNTDirEntrySize   = 16;

bool read_exact(SkStream* s, void* buf, size_t n) { return s->read(buf, n) == n; }
bool skip_exact(SkStream* s, size_t n) { return s->skip(n) == n; }

int count_tables_rs(SkStream* stream, int ttcIndex, size_t* offsetToDir) {
    SkASSERT(ttcIndex >= 0);
    SkAutoSMalloc<1024> storage(kSharedTTHeaderSize);
    auto* header = static_cast<uint8_t*>(storage.get());
    if (!read_exact(stream, header, kSharedTTHeaderSize)) { return 0; }

    const SfntHeaderProbeResult probe =
            skia_rs_text_sfnt_probe_shared_header(header, kSharedTTHeaderSize);
    if (!probe.ok) { return 0; }

    size_t offset = 0;
    uint16_t numTables = probe.single_num_tables;
    if (probe.is_collection) {
        if (static_cast<uint32_t>(ttcIndex) >= probe.ttc_count) { return 0; }
        uint32_t entryOffset = probe.ttc_offset0;
        if (ttcIndex > 0) {
            stream->rewind();
            size_t amount = kSharedTTHeaderSize + static_cast<size_t>(ttcIndex) * sizeof(uint32_t);
            header = static_cast<uint8_t*>(storage.reset(amount));
            if (!read_exact(stream, header, amount) ||
                !skia_rs_text_sfnt_parse_ttc_offset(
                        header, amount, static_cast<size_t>(ttcIndex), &entryOffset)) {
                return 0;
            }
        }
        offset = entryOffset;
        stream->rewind();
        uint8_t sfntHdr[kSFNTHeaderSize];
        if (!skip_exact(stream, offset) || !read_exact(stream, sfntHdr, kSFNTHeaderSize) ||
            !skia_rs_text_sfnt_parse_num_tables(sfntHdr, kSFNTHeaderSize, &numTables)) {
            return 0;
        }
    }
    if (offsetToDir) { *offsetToDir = offset + kSFNTHeaderSize; }
    return numTables;
}

struct SfntDirHolder {
    SK_ONLY_STACK_ALLOCATABLE;
    int fCount = 0;
    uint8_t* fDirBytes = nullptr;
    size_t fDirSize = 0;
    ~SfntDirHolder() { sk_free(fDirBytes); }

    bool init(SkStream* stream, int ttcIndex) {
        stream->rewind();
        size_t offsetToDir;
        fCount = count_tables_rs(stream, ttcIndex, &offsetToDir);
        if (fCount == 0) { return false; }
        stream->rewind();
        if (!skip_exact(stream, offsetToDir)) { return false; }
        fDirSize = static_cast<size_t>(fCount) * kSFNTDirEntrySize;
        fDirBytes = static_cast<uint8_t*>(sk_malloc_throw(fDirSize));
        return read_exact(stream, fDirBytes, fDirSize);
    }
};
}  // namespace

int SkFontStream::CountTTCEntries(SkStream* stream) {
    stream->rewind();
    uint8_t shared[kSharedTTHeaderSize];
    return read_exact(stream, shared, kSharedTTHeaderSize)
                   ? skia_rs_text_sfnt_count_ttc_entries(shared, kSharedTTHeaderSize)
                   : 0;
}

int SkFontStream::GetTableTags(SkStream* stream, int ttcIndex, SkSpan<SkFontTableTag> tags) {
    SfntDirHolder header;
    if (!header.init(stream, ttcIndex)) { return 0; }
    return static_cast<int>(skia_rs_text_sfnt_extract_tags(
            header.fDirBytes, header.fDirSize, static_cast<size_t>(header.fCount),
            tags.data(), tags.size()));
}

size_t SkFontStream::GetTableData(SkStream* stream, int ttcIndex, SkFontTableTag tag,
                                  size_t offset, size_t length, void* data) {
    SfntDirHolder header;
    if (!header.init(stream, ttcIndex)) { return 0; }
    const TableRangeResult range = skia_rs_text_sfnt_find_table_range(
            header.fDirBytes, header.fDirSize, static_cast<size_t>(header.fCount),
            tag, offset, length);
    if (!range.found) { return 0; }
    if (data) {
        stream->rewind();
        if (!skip_exact(stream, range.stream_offset) ||
            !read_exact(stream, data, range.clamped_length)) {
            return 0;
        }
    }
    return range.clamped_length;
}
