/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for `modules/skshaper/` delegating all shaping logic and
// direct HarfBuzz C ABI calls to Rust (`skia-rs-shaper` + `skia-rs-ffi/src/shaper.rs`).

#include "include/core/SkData.h"
#include "include/core/SkFont.h"
#include "include/core/SkFontArguments.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkFontStyle.h"
#include "include/core/SkFontTypes.h"
#include "include/core/SkPaint.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkSpan.h"
#include "include/core/SkStream.h"
#include "include/core/SkString.h"
#include "include/core/SkTypeface.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "modules/skshaper/include/SkShaper.h"
#include "modules/skshaper/include/SkShaper_factory.h"
#include "src/rust_bridge/gen/skia_rs_shaper.h"

#if defined(SK_SHAPER_UNICODE_AVAILABLE)
#include "modules/skshaper/include/SkShaper_skunicode.h"
#include "modules/skunicode/include/SkUnicode.h"
#endif
#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE)
#include "modules/skshaper/include/SkShaper_harfbuzz.h"
#endif

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
#if defined(SK_SHAPER_CORETEXT_AVAILABLE)
#include "modules/skshaper/include/SkShaper_coretext.h"
#endif
#if defined(SK_UNICODE_ICU_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_icu.h"
#endif
#if defined(SK_UNICODE_LIBGRAPHEME_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_libgrapheme.h"
#endif
#if defined(SK_UNICODE_ICU4X_IMPLEMENTATION)
#include "modules/skunicode/include/SkUnicode_icu4x.h"
#endif
#endif

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <locale>
#include <memory>
#include <utility>
#include <vector>

using namespace skia_private;

static_assert(sizeof(SkPoint) == 2 * sizeof(float), "SkPoint layout mismatch");
static_assert(sizeof(SkRect) == 4 * sizeof(float), "SkRect layout mismatch");
static_assert(sizeof(SkShaper::Feature) == sizeof(SkiaRsFeature), "Feature layout mismatch");
static_assert(offsetof(SkShaper::Feature, tag) == offsetof(SkiaRsFeature, tag));
static_assert(offsetof(SkShaper::Feature, value) == offsetof(SkiaRsFeature, value));
static_assert(offsetof(SkShaper::Feature, start) == offsetof(SkiaRsFeature, start));
static_assert(offsetof(SkShaper::Feature, end) == offsetof(SkiaRsFeature, end));

// ============================================================================
// Part 1: SkShaper core, FontMgrRunIterator, SkTextBlobBuilderRunHandler
// ============================================================================

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
#if defined(SK_SHAPER_UNICODE_AVAILABLE)
static sk_sp<SkUnicode> skshaper_get_unicode() {
#if defined(SK_UNICODE_ICU_IMPLEMENTATION)
    if (auto u = SkUnicodes::ICU::Make()) return u;
#endif
#if defined(SK_UNICODE_LIBGRAPHEME_IMPLEMENTATION)
    if (auto u = SkUnicodes::Libgrapheme::Make()) return u;
#endif
#if defined(SK_UNICODE_ICU4X_IMPLEMENTATION)
    if (auto u = SkUnicodes::ICU4X::Make()) return u;
#endif
    return nullptr;
}
#endif

std::unique_ptr<SkShaper> SkShaper::Make(sk_sp<SkFontMgr> fallback) {
#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
    if (auto s = MakeShapeThenWrap(std::move(fallback))) return s;
#elif defined(SK_SHAPER_CORETEXT_AVAILABLE)
    if (auto s = SkShapers::CT::CoreText()) return s;
#endif
    return SkShapers::Primitive::PrimitiveText();
}

void SkShaper::PurgeCaches() {
#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
    SkShapers::HB::PurgeCaches();
#endif
}

std::unique_ptr<SkShaper::BiDiRunIterator>
SkShaper::MakeBiDiRunIterator(const char* utf8, size_t utf8Bytes, uint8_t bidiLevel) {
#if defined(SK_SHAPER_UNICODE_AVAILABLE)
    if (auto b = MakeIcuBiDiRunIterator(utf8, utf8Bytes, bidiLevel)) return b;
#endif
    return std::make_unique<SkShaper::TrivialBiDiRunIterator>(bidiLevel, utf8Bytes);
}

std::unique_ptr<SkShaper::ScriptRunIterator>
SkShaper::MakeScriptRunIterator(const char* utf8, size_t utf8Bytes, SkFourByteTag scriptTag) {
#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
    if (auto s = SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes, scriptTag)) return s;
#endif
    return std::make_unique<SkShaper::TrivialScriptRunIterator>(scriptTag, utf8Bytes);
}
#endif

SkShaper::SkShaper() {}
SkShaper::~SkShaper() {}

namespace {

class RustFontMgrRunIterator final : public SkShaper::FontRunIterator {
public:
    RustFontMgrRunIterator(const char* utf8,
                           size_t utf8Bytes,
                           const SkFont& font,
                           sk_sp<SkFontMgr> fallbackMgr,
                           const char* requestName = nullptr,
                           SkFontStyle requestStyle = SkFontStyle(),
                           const SkShaper::LanguageRunIterator* lang = nullptr,
                           bool useFontStyle = false)
            : fBegin(utf8)
            , fUtf8Bytes(utf8Bytes)
            , fFallbackMgr(std::move(fallbackMgr))
            , fFont(font)
            , fFallbackFont(fFont)
            , fRequestName(requestName)
            , fRequestStyle(useFontStyle && font.getTypeface() ? font.getTypeface()->fontStyle()
                                                               : requestStyle)
            , fLanguage(lang)
            , fRustState(skia_rs_shaper_font_mgr_create(utf8Bytes)) {
        fFont.setTypeface(font.refTypeface());
        fFallbackFont.setTypeface(nullptr);
    }

    ~RustFontMgrRunIterator() override { skia_rs_shaper_font_mgr_destroy(fRustState); }

    void consume() override {
        SkASSERT(!fLanguage || this->endOfCurrentRun() <= fLanguage->endOfCurrentRun());
        SkiaRsFontFallbackCallbacks cbs{
                this,
                fFallbackMgr != nullptr,
                [](void* c, int32_t u) -> bool {
                    return static_cast<RustFontMgrRunIterator*>(c)->fFont.unicharToGlyph(u) != 0;
                },
                [](void* c, int32_t u) -> bool {
                    auto* s = static_cast<RustFontMgrRunIterator*>(c);
                    return s->fFallbackFont.getTypeface() && s->fFallbackFont.unicharToGlyph(u) != 0;
                },
                [](void* c, int32_t u) -> bool {
                    auto* s = static_cast<RustFontMgrRunIterator*>(c);
                    if (auto tf = s->matchFallback(u)) {
                        s->fFallbackFont.setTypeface(std::move(tf));
                        return true;
                    }
                    return false;
                },
                [](void* c, int32_t u) -> bool {
                    return static_cast<RustFontMgrRunIterator*>(c)->matchFallback(u) != nullptr;
                },
                [](void* c, bool fb) -> bool {
                    auto* s = static_cast<RustFontMgrRunIterator*>(c);
                    return (fb ? s->fFallbackFont : s->fFont).getTypeface() == s->fFont.getTypeface();
                },
                [](void* c, bool fb, int32_t u) -> bool {
                    auto* s = static_cast<RustFontMgrRunIterator*>(c);
                    return (fb ? s->fFallbackFont : s->fFont).unicharToGlyph(u) != 0;
                },
                [](void* c, bool fb, uint64_t* outLo, uint64_t* outHi) -> bool {
                    auto* s = static_cast<RustFontMgrRunIterator*>(c);
                    const SkFont& font = fb ? s->fFallbackFont : s->fFont;
                    if (fb && !font.getTypeface()) {
                        *outLo = 0;
                        *outHi = 0;
                        return true;
                    }
                    static const char kAscii128[128] = {
                        0,  1,  2,  3,  4,  5,  6,  7,  8,  9,  10, 11, 12, 13, 14, 15,
                        16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31,
                        32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 42, 43, 44, 45, 46, 47,
                        48, 49, 50, 51, 52, 53, 54, 55, 56, 57, 58, 59, 60, 61, 62, 63,
                        64, 65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79,
                        80, 81, 82, 83, 84, 85, 86, 87, 88, 89, 90, 91, 92, 93, 94, 95,
                        96, 97, 98, 99, 100,101,102,103,104,105,106,107,108,109,110,111,
                        112,113,114,115,116,117,118,119,120,121,122,123,124,125,126,127,
                    };
                    SkGlyphID glyphs[128];
                    font.textToGlyphs(kAscii128, 128, SkTextEncoding::kUTF8, {glyphs, 128});
                    uint64_t lo = 0, hi = 0;
                    for (int i = 0; i < 64; ++i) {
                        if (glyphs[i] != 0) lo |= (uint64_t{1} << i);
                    }
                    for (int i = 0; i < 64; ++i) {
                        if (glyphs[64 + i] != 0) hi |= (uint64_t{1} << i);
                    }
                    *outLo = lo;
                    *outHi = hi;
                    return true;
                },
                [](void* c, bool fb, const int32_t* cps, size_t n, bool* outHas) {
                    auto* s = static_cast<RustFontMgrRunIterator*>(c);
                    const SkFont& font = fb ? s->fFallbackFont : s->fFont;
                    if (fb && !font.getTypeface()) {
                        for (size_t i = 0; i < n; ++i) outHas[i] = false;
                        return;
                    }
                    AutoSTMalloc<64, SkGlyphID> glyphs(n);
                    font.textToGlyphs(cps, n * sizeof(SkUnichar), SkTextEncoding::kUTF32,
                                      {glyphs.get(), n});
                    for (size_t i = 0; i < n; ++i) outHas[i] = glyphs[i] != 0;
                },
        };
        skia_rs_shaper_font_mgr_consume(
                fRustState, reinterpret_cast<const uint8_t*>(fBegin), fUtf8Bytes, &cbs);
    }

    size_t endOfCurrentRun() const override { return skia_rs_shaper_font_mgr_end_of_current_run(fRustState); }
    bool atEnd() const override { return skia_rs_shaper_font_mgr_at_end(fRustState); }
    const SkFont& currentFont() const override {
        return skia_rs_shaper_font_mgr_using_fallback(fRustState) ? fFallbackFont : fFont;
    }

private:
    sk_sp<SkTypeface> matchFallback(int32_t u) const {
        if (!fFallbackMgr) return nullptr;
        const char* lang = fLanguage ? fLanguage->currentLanguage() : nullptr;
        return fFallbackMgr->matchFamilyStyleCharacter(
                fRequestName, fRequestStyle, &lang, fLanguage ? 1 : 0, u);
    }

    const char* const fBegin;
    const size_t fUtf8Bytes;
    const sk_sp<SkFontMgr> fFallbackMgr;
    SkFont fFont;
    SkFont fFallbackFont;
    const char* const fRequestName;
    const SkFontStyle fRequestStyle;
    const SkShaper::LanguageRunIterator* const fLanguage;
    void* fRustState;
};

}  // namespace

std::unique_ptr<SkShaper::FontRunIterator>
SkShaper::MakeFontMgrRunIterator(const char* utf8, size_t utf8Bytes, const SkFont& font,
                                 sk_sp<SkFontMgr> fallback) {
    return std::make_unique<RustFontMgrRunIterator>(
            utf8, utf8Bytes, font, std::move(fallback), nullptr, SkFontStyle(), nullptr, true);
}

std::unique_ptr<SkShaper::FontRunIterator>
SkShaper::MakeFontMgrRunIterator(const char* utf8, size_t utf8Bytes, const SkFont& font,
                                 sk_sp<SkFontMgr> fallback, const char* requestName,
                                 SkFontStyle requestStyle, const LanguageRunIterator* language) {
    return std::make_unique<RustFontMgrRunIterator>(
            utf8, utf8Bytes, font, std::move(fallback), requestName, requestStyle, language, false);
}

std::unique_ptr<SkShaper::LanguageRunIterator>
SkShaper::MakeStdLanguageRunIterator(const char*, size_t utf8Bytes) {
    return std::make_unique<TrivialLanguageRunIterator>(std::locale().name().c_str(), utf8Bytes);
}

void SkTextBlobBuilderRunHandler::beginLine() {
    SkiaRsBlobHandlerState s{fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                             fMaxRunLeading, fCurrentPosition.fX, fCurrentPosition.fY,
                             fOffset.fX, fOffset.fY};
    skia_rs_shaper_blob_begin_line(&s);
    fMaxRunAscent = s.max_run_ascent;
    fMaxRunDescent = s.max_run_descent;
    fMaxRunLeading = s.max_run_leading;
    fCurrentPosition = {s.current_x, s.current_y};
}

void SkTextBlobBuilderRunHandler::runInfo(const RunInfo& info) {
    SkFontMetrics m;
    info.fFont.getMetrics(&m);
    SkiaRsBlobHandlerState s{fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                             fMaxRunLeading, fCurrentPosition.fX, fCurrentPosition.fY,
                             fOffset.fX, fOffset.fY};
    skia_rs_shaper_blob_run_info(&s, m.fAscent, m.fDescent, m.fLeading);
    fMaxRunAscent = s.max_run_ascent;
    fMaxRunDescent = s.max_run_descent;
    fMaxRunLeading = s.max_run_leading;
}

void SkTextBlobBuilderRunHandler::commitRunInfo() {
    SkiaRsBlobHandlerState s{fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                             fMaxRunLeading, fCurrentPosition.fX, fCurrentPosition.fY,
                             fOffset.fX, fOffset.fY};
    skia_rs_shaper_blob_commit_run_info(&s);
    fCurrentPosition = {s.current_x, s.current_y};
}

SkShaper::RunHandler::Buffer SkTextBlobBuilderRunHandler::runBuffer(const RunInfo& info) {
    SkiaRsBlobHandlerState s{fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                             fMaxRunLeading, fCurrentPosition.fX, fCurrentPosition.fY,
                             fOffset.fX, fOffset.fY};
    int32_t glyphCount = 0, utf8Size = 0;
    float posX = 0, posY = 0;
    skia_rs_shaper_blob_prepare_run_buffer(&s, info.glyphCount, info.utf8Range.begin(),
                                           info.utf8Range.size(), &glyphCount, &utf8Size,
                                           &posX, &posY);
    fGlyphCount = s.glyph_count;
    fClusterOffset = s.cluster_offset;
    const auto& rb = fBuilder.allocRunTextPos(info.fFont, glyphCount, utf8Size);
    if (rb.utf8text && fUtf8Text) {
        memcpy(rb.utf8text, fUtf8Text + info.utf8Range.begin(), utf8Size);
    }
    fClusters = rb.clusters;
    return {rb.glyphs, rb.points(), nullptr, rb.clusters, {posX, posY}};
}

void SkTextBlobBuilderRunHandler::commitRunBuffer(const RunInfo& info) {
    SkiaRsBlobHandlerState s{fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                             fMaxRunLeading, fCurrentPosition.fX, fCurrentPosition.fY,
                             fOffset.fX, fOffset.fY};
    skia_rs_shaper_blob_commit_run_buffer(&s, fClusters, info.fAdvance.fX, info.fAdvance.fY);
    fCurrentPosition = {s.current_x, s.current_y};
}

void SkTextBlobBuilderRunHandler::commitLine() {
    SkiaRsBlobHandlerState s{fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                             fMaxRunLeading, fCurrentPosition.fX, fCurrentPosition.fY,
                             fOffset.fX, fOffset.fY};
    skia_rs_shaper_blob_commit_line(&s);
    fOffset = {s.offset_x, s.offset_y};
}

sk_sp<SkTextBlob> SkTextBlobBuilderRunHandler::makeBlob() { return fBuilder.make(); }

// ============================================================================
// Part 2 & 3: Primitive Factory & Primitive Shaper
// ============================================================================

namespace {

class PrimitiveFactory final : public SkShapers::Factory {
    std::unique_ptr<SkShaper> makeShaper(sk_sp<SkFontMgr>) override {
        return SkShapers::Primitive::PrimitiveText();
    }
    std::unique_ptr<SkShaper::BiDiRunIterator> makeBidiRunIterator(const char*, size_t, uint8_t) override {
        return std::make_unique<SkShaper::TrivialBiDiRunIterator>(0, 0);
    }
    std::unique_ptr<SkShaper::ScriptRunIterator> makeScriptRunIterator(const char*, size_t, SkFourByteTag) override {
        return std::make_unique<SkShaper::TrivialScriptRunIterator>(0, 0);
    }
    SkUnicode* getUnicode() override { return nullptr; }
};

class SkShaperPrimitive final : public SkShaper {
#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
    void shape(const char* utf8, size_t utf8Bytes, const SkFont& srcFont, bool, SkScalar width,
               RunHandler* handler) const override {
        auto fontRuns = MakeFontMgrRunIterator(utf8, utf8Bytes, srcFont, nullptr);
        if (!fontRuns) return;
        TrivialBiDiRunIterator bidi{0, 0};
        TrivialScriptRunIterator script{0, 0};
        TrivialLanguageRunIterator lang{nullptr, 0};
        this->shape({utf8, utf8Bytes}, *fontRuns, bidi, script, lang, {}, {.width = width}, handler);
    }
    void shape(const char* utf8, size_t utf8Bytes, FontRunIterator& font, BiDiRunIterator& bidi,
               ScriptRunIterator& script, LanguageRunIterator& lang, SkScalar width,
               RunHandler* handler) const override {
        this->shape({utf8, utf8Bytes}, font, bidi, script, lang, {}, {.width = width}, handler);
    }
#endif
    void shape(const char* utf8, size_t utf8Bytes, FontRunIterator& font, BiDiRunIterator& bidi,
               ScriptRunIterator& script, LanguageRunIterator& lang, const Feature* features,
               size_t featuresSize, SkScalar width, RunHandler* handler) const override {
        this->shape({utf8, utf8Bytes}, font, bidi, script, lang, {features, featuresSize},
                    {.width = width}, handler);
    }

    void shape(SkSpan<const char> utf8, FontRunIterator& fontRuns, BiDiRunIterator&,
               ScriptRunIterator&, LanguageRunIterator&, SkSpan<const Feature>,
               const Options& opts, RunHandler* handler) const override {
        SkFont font;
        if (!fontRuns.atEnd()) {
            fontRuns.consume();
            font = fontRuns.currentFont();
        }
        SkASSERT(font.getTypeface());
        int glyphCount = font.countText(utf8.data(), utf8.size(), SkTextEncoding::kUTF8);
        if (glyphCount < 0) return;

        AutoSTArray<64, SkGlyphID> glyphs(glyphCount);
        font.textToGlyphs(utf8.data(), utf8.size(), SkTextEncoding::kUTF8, glyphs);
        AutoSTArray<64, SkScalar> advances(glyphCount);
        font.getWidths(glyphs, advances);

        struct Ctx {
            const char* utf8; size_t utf8Len; const SkFont* font;
            const SkGlyphID* glyphs; const SkScalar* advances; size_t count; RunHandler* handler;
        } ctx{utf8.data(), utf8.size(), &font, glyphs.data(), advances.data(),
              static_cast<size_t>(glyphCount), handler};

        skia_rs_shaper_primitive_shape(
                reinterpret_cast<const uint8_t*>(utf8.data()), utf8.size(), advances.data(),
                static_cast<size_t>(glyphCount), font.getSize(), font.getScaleX(),
                opts.width, opts.tracking, &ctx,
                [](void* c, size_t off, size_t len) -> float {
                    auto* p = static_cast<Ctx*>(c);
                    return p->font->measureText(p->utf8 + off, len, SkTextEncoding::kUTF8);
                },
                [](void* c, const SkiaRsPrimitiveLine* line) {
                    auto* p = static_cast<Ctx*>(c);
                    const RunHandler::RunInfo info{*p->font, 0, 0, "", {line->advance_x, 0},
                                                   line->num_glyphs,
                                                   RunHandler::Range(line->utf8_begin, line->utf8_size)};
                    p->handler->beginLine();
                    if (info.glyphCount) p->handler->runInfo(info);
                    p->handler->commitRunInfo();
                    if (info.glyphCount) {
                        const auto buf = p->handler->runBuffer(info);
                        skia_rs_shaper_primitive_fill_buffer(
                                reinterpret_cast<const uint8_t*>(p->utf8), p->utf8Len, line,
                                p->glyphs, p->advances, p->count, buf.point.fX, buf.point.fY,
                                buf.glyphs, reinterpret_cast<float*>(buf.positions), buf.clusters);
                        p->handler->commitRunBuffer(info);
                    }
                    p->handler->commitLine();
                });
    }
};

}  // namespace

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
std::unique_ptr<SkShaper> SkShaper::MakePrimitive() { return SkShapers::Primitive::PrimitiveText(); }
#endif

namespace SkShapers::Primitive {
sk_sp<SkShapers::Factory> Factory() { return sk_make_sp<PrimitiveFactory>(); }
std::unique_ptr<SkShaper> PrimitiveText() { return std::make_unique<SkShaperPrimitive>(); }
}  // namespace SkShapers::Primitive

// ============================================================================
// Part 4: SkUnicode BiDi run iterator
// ============================================================================

#if defined(SK_SHAPER_UNICODE_AVAILABLE)

namespace {
class RustUnicodeBidiRunIterator final : public SkShaper::BiDiRunIterator {
public:
    RustUnicodeBidiRunIterator(const char* utf8, size_t utf8Bytes, std::unique_ptr<SkBidiIterator> bidi)
            : fBidi(std::move(bidi)), fUtf8(utf8), fUtf8Bytes(utf8Bytes)
            , fRustState(skia_rs_shaper_bidi_create(fBidi->getLength())) {}
    ~RustUnicodeBidiRunIterator() override { skia_rs_shaper_bidi_destroy(fRustState); }
    void consume() override {
        skia_rs_shaper_bidi_consume(
                fRustState, reinterpret_cast<const uint8_t*>(fUtf8), fUtf8Bytes, fBidi.get(),
                [](void* ctx, int32_t pos) -> uint8_t {
                    return static_cast<SkBidiIterator*>(ctx)->getLevelAt(pos);
                });
    }
    size_t endOfCurrentRun() const override { return skia_rs_shaper_bidi_end_of_current_run(fRustState); }
    bool atEnd() const override { return skia_rs_shaper_bidi_at_end(fRustState); }
    SkBidiIterator::Level currentLevel() const override { return skia_rs_shaper_bidi_current_level(fRustState); }

private:
    std::unique_ptr<SkBidiIterator> fBidi;
    const char* const fUtf8;
    const size_t fUtf8Bytes;
    void* fRustState;
};
}  // namespace

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
std::unique_ptr<SkShaper::BiDiRunIterator>
SkShaper::MakeIcuBiDiRunIterator(const char* utf8, size_t utf8Bytes, uint8_t bidiLevel) {
    static auto unicode = skshaper_get_unicode();
    return unicode ? SkShapers::unicode::BidiRunIterator(unicode, utf8, utf8Bytes, bidiLevel) : nullptr;
}
#endif

namespace SkShapers::unicode {
std::unique_ptr<SkShaper::BiDiRunIterator> BidiRunIterator(sk_sp<SkUnicode> unicode,
                                                           const char* utf8,
                                                           size_t utf8Bytes,
                                                           uint8_t bidiLevel) {
    if (!unicode || !SkTFitsIn<int32_t>(utf8Bytes)) return nullptr;
    AutoSTMalloc<256, uint16_t> utf16(utf8Bytes > 0 ? utf8Bytes : 1);
    size_t utf16Len = 0;
    if (utf8Bytes > 0 && !skia_rs_shaper_utf8_to_utf16_into(
                                 reinterpret_cast<const uint8_t*>(utf8), utf8Bytes, utf16.get(),
                                 utf8Bytes, &utf16Len)) {
        return nullptr;
    }
    if (!SkTFitsIn<int32_t>(utf16Len)) return nullptr;
    static const uint16_t kEmpty = 0;
    auto bidi = unicode->makeBidiIterator(
            utf16Len ? utf16.get() : &kEmpty, static_cast<int32_t>(utf16Len),
            (bidiLevel % 2 == 0) ? SkBidiIterator::kLTR : SkBidiIterator::kRTL);
    return bidi ? std::make_unique<RustUnicodeBidiRunIterator>(utf8, utf8Bytes, std::move(bidi)) : nullptr;
}
}  // namespace SkShapers::unicode

#endif  // SK_SHAPER_UNICODE_AVAILABLE

// ============================================================================
// Part 5: HarfBuzz shaper & script run iterator (direct HB C ABI in Rust)
// ============================================================================

#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)

namespace {

static const SkiaRsShaperFontOps kSkiaFontOps = {
        /*clone_font=*/[](const void* f) -> void* { return new SkFont(*static_cast<const SkFont*>(f)); },
        /*destroy_font=*/[](void* f) { delete static_cast<SkFont*>(f); },
        /*font_info=*/[](const void* f, float* sz, float* sx, bool* sub, uint32_t* tid) -> bool {
            const auto& font = *static_cast<const SkFont*>(f);
            SkTypeface* tf = font.getTypeface();
            if (!tf) return false;
            *sz = font.getSize();
            *sx = font.getScaleX();
            *sub = font.isSubpixel();
            *tid = tf->uniqueID();
            return true;
        },
        /*unichar_to_glyph=*/[](const void* f, int32_t u) -> uint16_t {
            return static_cast<const SkFont*>(f)->unicharToGlyph(u);
        },
        /*text_to_glyphs_utf32=*/[](const void* f, const uint32_t* u, uint32_t n, uint16_t* out) {
            static_cast<const SkFont*>(f)->textToGlyphs(
                    u, static_cast<size_t>(n) * sizeof(SkUnichar), SkTextEncoding::kUTF32, {out, n});
        },
        /*get_widths=*/[](const void* f, const uint16_t* g, uint32_t n, float* out) {
            static_cast<const SkFont*>(f)->getWidths({g, n}, {out, n});
        },
        /*get_bounds=*/[](const void* f, const uint16_t* g, uint32_t n, bool withPaint, float* out) {
            SkPaint paint;
            static_cast<const SkFont*>(f)->getBounds(
                    {g, n}, {reinterpret_cast<SkRect*>(out), n}, withPaint ? &paint : nullptr);
        },
        /*typeface_open_stream=*/[](const void* f, const uint8_t** data, size_t* len, void** owner,
                                    SkiaRsShaperDestroyFn* destroy, int32_t* ttcIndex, uint32_t* upem,
                                    void** refedTf, SkiaRsShaperDestroyFn* unrefTf) {
            SkTypeface* tf = static_cast<const SkFont*>(f)->getTypeface();
            int index = 0;
            auto asset = tf->openExistingStream(&index);
            *ttcIndex = index;
            *upem = static_cast<uint32_t>(tf->getUnitsPerEm());
            if (asset && asset->getMemoryBase()) {
                *data = static_cast<const uint8_t*>(asset->getMemoryBase());
                *len = asset->getLength();
                *owner = asset.release();
                *destroy = [](void* p) { delete static_cast<SkStreamAsset*>(p); };
            } else {
                *data = nullptr;
                *len = 0;
                *owner = nullptr;
                *destroy = nullptr;
            }
            *refedTf = SkRef(tf);
            *unrefTf = [](void* p) { SkSafeUnref(static_cast<SkTypeface*>(p)); };
        },
        /*typeface_get_variations=*/[](const void* f, uint32_t* axes, float* vals, size_t cap) -> size_t {
            SkTypeface* tf = static_cast<const SkFont*>(f)->getTypeface();
            int count = tf->getVariationDesignPosition({});
            if (count <= 0) return 0;
            if (static_cast<size_t>(count) > cap) return static_cast<size_t>(count);
            AutoSTMalloc<8, SkFontArguments::VariationPosition::Coordinate> coords(count);
            if (tf->getVariationDesignPosition({coords.get(), static_cast<size_t>(count)}) != count) {
                return 0;
            }
            for (int i = 0; i < count; ++i) {
                axes[i] = coords[i].axis;
                vals[i] = coords[i].value;
            }
            return static_cast<size_t>(count);
        },
        /*typeface_copy_table=*/[](void* tfRaw, uint32_t tag, const uint8_t** data, size_t* len,
                                   void** owner, SkiaRsShaperDestroyFn* destroy) -> bool {
            auto tbl = static_cast<SkTypeface*>(tfRaw)->copyTableData(tag);
            if (!tbl) return false;
            SkData* raw = tbl.release();
            *data = raw->bytes();
            *len = raw->size();
            *owner = raw;
            *destroy = [](void* p) { SkSafeUnref(static_cast<SkData*>(p)); };
            return true;
        },
};

class RustUnicodeHbScriptRunIterator final : public SkShaper::ScriptRunIterator {
public:
    RustUnicodeHbScriptRunIterator(const char* utf8, size_t utf8Bytes, bool useUnknown, uint32_t tag)
            : fUtf8(utf8), fUtf8Bytes(utf8Bytes)
            , fRustState(skia_rs_shaper_script_create_hb(utf8Bytes, useUnknown, tag)) {}
    ~RustUnicodeHbScriptRunIterator() override { skia_rs_shaper_script_destroy(fRustState); }
    void consume() override {
        skia_rs_shaper_script_consume_hb(fRustState, reinterpret_cast<const uint8_t*>(fUtf8), fUtf8Bytes);
    }
    size_t endOfCurrentRun() const override { return skia_rs_shaper_script_end_of_current_run(fRustState); }
    bool atEnd() const override { return skia_rs_shaper_script_at_end(fRustState); }
    SkFourByteTag currentScript() const override { return skia_rs_shaper_script_current_script(fRustState); }

private:
    const char* const fUtf8;
    const size_t fUtf8Bytes;
    void* fRustState;
};

class ShaperHarfBuzz final : public SkShaper {
public:
    enum class Mode : uint32_t { kShaperDrivenWrapper = 0, kShapeThenWrap = 1, kShapeDontWrapOrReorder = 2 };

    ShaperHarfBuzz(sk_sp<SkUnicode> unicode, SkiaRsHbBuffer* buf, sk_sp<SkFontMgr> fallback, Mode mode)
            : fUnicode(std::move(unicode))
            , fFontMgr(fallback ? std::move(fallback) : SkFontMgr::RefEmpty())
            , fBuffer(buf)
            , fMode(mode) {}
    ~ShaperHarfBuzz() override { skia_rs_shaper_hb_buffer_destroy(fBuffer); }

private:
#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
    void shape(const char* utf8, size_t utf8Bytes, const SkFont& srcFont, bool leftToRight,
               SkScalar width, RunHandler* handler) const override {
        auto bidi = SkShapers::unicode::BidiRunIterator(
                fUnicode, utf8, utf8Bytes, leftToRight ? SkBidiIterator::kLTR : SkBidiIterator::kRTL);
        auto lang = MakeStdLanguageRunIterator(utf8, utf8Bytes);
        auto script = SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes);
        auto font = MakeFontMgrRunIterator(utf8, utf8Bytes, srcFont, fFontMgr);
        if (bidi && lang && script && font) {
            this->shape({utf8, utf8Bytes}, *font, *bidi, *script, *lang, {}, {.width = width}, handler);
        }
    }
    void shape(const char* utf8, size_t utf8Bytes, FontRunIterator& font, BiDiRunIterator& bidi,
               ScriptRunIterator& script, LanguageRunIterator& lang, SkScalar width,
               RunHandler* handler) const override {
        this->shape({utf8, utf8Bytes}, font, bidi, script, lang, {}, {.width = width}, handler);
    }
#endif
    void shape(const char* utf8, size_t utf8Bytes, FontRunIterator& font, BiDiRunIterator& bidi,
               ScriptRunIterator& script, LanguageRunIterator& lang, const Feature* features,
               size_t featuresSize, SkScalar width, RunHandler* handler) const override {
        this->shape({utf8, utf8Bytes}, font, bidi, script, lang, {features, featuresSize},
                    {.width = width}, handler);
    }

    void shape(SkSpan<const char> utf8, FontRunIterator& font, BiDiRunIterator& bidi,
               ScriptRunIterator& script, LanguageRunIterator& language,
               SkSpan<const Feature> features, const Options& opts,
               RunHandler* handler) const override {
        SkASSERT(handler);
        struct RunMeta { SkFont font; const char* language; };
        struct WrapCtx {
            const ShaperHarfBuzz* shaper;
            const char* utf8;
            RunIterator* iters[4];
            FontRunIterator* font;
            BiDiRunIterator* bidi;
            ScriptRunIterator* script;
            LanguageRunIterator* language;
            RunHandler* handler;
            STArray<4, RunMeta> metas;
            std::vector<int32_t> lineBreaks;
            std::vector<int32_t> graphemeBreaks;
            bool needBreakInit = true;
            SkString cachedLang;
            std::unique_ptr<SkBreakIterator> cachedLB, cachedGB;
        } ctx{this, utf8.data(), {&language, &script, &bidi, &font},
              &font, &bidi, &script, &language, handler, {}, {}, {}, true, {}, {}, {}};

        SkiaRsHbWrapCallbacks cbs{};
        cbs.ctx = &ctx;
        cbs.font_ops = &kSkiaFontOps;
        cbs.iter_state = [](void* c, size_t id, size_t* end, bool* atEnd) {
            auto* it = static_cast<WrapCtx*>(c)->iters[id];
            *end = it->endOfCurrentRun();
            *atEnd = it->atEnd();
        };
        cbs.iter_consume = [](void* c, size_t id, size_t* end, bool* atEnd) {
            auto* it = static_cast<WrapCtx*>(c)->iters[id];
            it->consume();
            *end = it->endOfCurrentRun();
            *atEnd = it->atEnd();
        };
        cbs.current_language = [](void* c, const uint8_t** ptr, size_t* len, size_t* end) {
            auto* w = static_cast<WrapCtx*>(c);
            const char* l = w->language->currentLanguage();
            *ptr = reinterpret_cast<const uint8_t*>(l);
            *len = l ? strlen(l) : 0;
            *end = w->language->endOfCurrentRun();
        };
        cbs.current_segment_meta = [](void* c, size_t* mid, const void** skFont, uint8_t* lvl,
                                      uint32_t* sc, const char** lang) {
            auto* w = static_cast<WrapCtx*>(c);
            *mid = static_cast<size_t>(w->metas.size());
            w->metas.push_back(RunMeta{w->font->currentFont(), w->language->currentLanguage()});
            *skFont = &w->metas.back().font;
            *lvl = w->bidi->currentLevel();
            *sc = w->script->currentScript();
            *lang = w->metas.back().language;
        };
        cbs.fetch_line_breaks = [](void* c, const uint8_t* lp, size_t ll, size_t off, size_t len,
                                   const int32_t** outP, size_t* outN) -> bool {
            auto* w = static_cast<WrapCtx*>(c);
            SkString lang(reinterpret_cast<const char*>(lp), ll);
            auto lb = w->shaper->fUnicode->makeBreakIterator(lang.c_str(), SkUnicode::BreakType::kLines);
            if (!lb || !lb->setText(w->utf8 + off, len)) return false;
            w->lineBreaks.clear();
            for (auto p = lb->next(); !lb->isDone(); p = lb->next()) w->lineBreaks.push_back(p);
            *outP = w->lineBreaks.data();
            *outN = w->lineBreaks.size();
            return true;
        };
        cbs.fetch_line_and_grapheme_breaks =
                [](void* c, const uint8_t* lp, size_t ll, size_t off, size_t len,
                   const int32_t** outLbP, size_t* outLbN,
                   const int32_t** outGbP, size_t* outGbN) -> bool {
            auto* w = static_cast<WrapCtx*>(c);
            SkString lang(reinterpret_cast<const char*>(lp), ll);
            if (w->needBreakInit || !w->cachedLang.equals(lang)) {
                w->cachedLang = lang;
                w->cachedLB = w->shaper->fUnicode->makeBreakIterator(
                        w->cachedLang.c_str(), SkUnicode::BreakType::kLines);
                w->cachedGB = w->shaper->fUnicode->makeBreakIterator(
                        w->cachedLang.c_str(), SkUnicode::BreakType::kGraphemes);
                if (!w->cachedLB || !w->cachedGB) return false;
                w->needBreakInit = false;
            }
            if (!w->cachedLB->setText(w->utf8 + off, len) || !w->cachedGB->setText(w->utf8 + off, len)) {
                return false;
            }
            auto drain = [](SkBreakIterator* it, std::vector<int32_t>& dst) {
                dst.clear();
                if (!it->isDone()) {
                    dst.push_back(it->current());
                    for (auto p = it->next(); !it->isDone(); p = it->next()) dst.push_back(p);
                }
            };
            drain(w->cachedLB.get(), w->lineBreaks);
            drain(w->cachedGB.get(), w->graphemeBreaks);
            *outLbP = w->lineBreaks.data();
            *outLbN = w->lineBreaks.size();
            *outGbP = w->graphemeBreaks.data();
            *outGbN = w->graphemeBreaks.size();
            return true;
        };
        cbs.reorder_visual = [](void* c, const uint8_t* lvls, size_t n, int32_t* out) {
            static_cast<WrapCtx*>(c)->shaper->fUnicode->reorderVisual(lvls, static_cast<int>(n), out);
        };
        cbs.begin_line = [](void* c) { static_cast<WrapCtx*>(c)->handler->beginLine(); };
        cbs.run_info = [](void* c, size_t m, uint8_t l, uint32_t s, float ax, float ay,
                          size_t gc, size_t ub, size_t us) {
            auto* w = static_cast<WrapCtx*>(c);
            const auto& meta = w->metas[m];
            w->handler->runInfo({meta.font, l, s, meta.language, {ax, ay}, gc, {ub, us}});
        };
        cbs.commit_run_info = [](void* c) { static_cast<WrapCtx*>(c)->handler->commitRunInfo(); };
        cbs.run_buffer = [](void* c, size_t m, uint8_t l, uint32_t s, float ax, float ay,
                            size_t gc, size_t ub, size_t us, uint16_t** g, float** p, float** o,
                            uint32_t** cl, float* px, float* py) {
            auto* w = static_cast<WrapCtx*>(c);
            const auto& meta = w->metas[m];
            const auto buf = w->handler->runBuffer({meta.font, l, s, meta.language, {ax, ay}, gc, {ub, us}});
            *g = buf.glyphs;
            *p = reinterpret_cast<float*>(buf.positions);
            *o = reinterpret_cast<float*>(buf.offsets);
            *cl = buf.clusters;
            *px = buf.point.fX;
            *py = buf.point.fY;
        };
        cbs.commit_run_buffer = [](void* c, size_t m, uint8_t l, uint32_t s, float ax, float ay,
                                   size_t gc, size_t ub, size_t us) {
            auto* w = static_cast<WrapCtx*>(c);
            const auto& meta = w->metas[m];
            w->handler->commitRunBuffer({meta.font, l, s, meta.language, {ax, ay}, gc, {ub, us}});
        };
        cbs.commit_line = [](void* c) { static_cast<WrapCtx*>(c)->handler->commitLine(); };

        skia_rs_shaper_hb_wrap(
                fBuffer,
                static_cast<uint32_t>(fMode),
                reinterpret_cast<const uint8_t*>(utf8.data()),
                utf8.size(),
                reinterpret_cast<const SkiaRsFeature*>(features.data()),
                features.size(),
                opts.width,
                opts.tracking,
                &cbs);
    }

    sk_sp<SkUnicode> fUnicode;
    const sk_sp<SkFontMgr> fFontMgr;
    SkiaRsHbBuffer* fBuffer;
    Mode fMode;
};

static std::unique_ptr<SkShaper> make_hb_shaper(
        sk_sp<SkUnicode> unicode, sk_sp<SkFontMgr> fallback, ShaperHarfBuzz::Mode mode) {
    if (!unicode) return nullptr;
    SkiaRsHbBuffer* buf = skia_rs_shaper_hb_buffer_create();
    return buf ? std::make_unique<ShaperHarfBuzz>(std::move(unicode), buf, std::move(fallback), mode)
               : nullptr;
}

}  // namespace

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
std::unique_ptr<SkShaper::ScriptRunIterator> SkShaper::MakeHbIcuScriptRunIterator(const char* u, size_t n) {
    return SkShapers::HB::ScriptRunIterator(u, n);
}
std::unique_ptr<SkShaper::ScriptRunIterator> SkShaper::MakeSkUnicodeHbScriptRunIterator(const char* u, size_t n) {
    return SkShapers::HB::ScriptRunIterator(u, n);
}
std::unique_ptr<SkShaper::ScriptRunIterator> SkShaper::MakeSkUnicodeHbScriptRunIterator(const char* u, size_t n, SkFourByteTag s) {
    return SkShapers::HB::ScriptRunIterator(u, n, s);
}
std::unique_ptr<SkShaper> SkShaper::MakeShaperDrivenWrapper(sk_sp<SkFontMgr> fm) {
    return SkShapers::HB::ShaperDrivenWrapper(skshaper_get_unicode(), std::move(fm));
}
std::unique_ptr<SkShaper> SkShaper::MakeShapeThenWrap(sk_sp<SkFontMgr> fm) {
    return SkShapers::HB::ShapeThenWrap(skshaper_get_unicode(), std::move(fm));
}
void SkShaper::PurgeHarfBuzzCache() { SkShapers::HB::PurgeCaches(); }
#endif

namespace SkShapers::HB {
std::unique_ptr<SkShaper> ShaperDrivenWrapper(sk_sp<SkUnicode> u, sk_sp<SkFontMgr> fb) {
    return make_hb_shaper(std::move(u), std::move(fb), ShaperHarfBuzz::Mode::kShaperDrivenWrapper);
}
std::unique_ptr<SkShaper> ShapeThenWrap(sk_sp<SkUnicode> u, sk_sp<SkFontMgr> fb) {
    return make_hb_shaper(std::move(u), std::move(fb), ShaperHarfBuzz::Mode::kShapeThenWrap);
}
std::unique_ptr<SkShaper> ShapeDontWrapOrReorder(sk_sp<SkUnicode> u, sk_sp<SkFontMgr> fb) {
    return make_hb_shaper(std::move(u), std::move(fb), ShaperHarfBuzz::Mode::kShapeDontWrapOrReorder);
}
std::unique_ptr<SkShaper::ScriptRunIterator> ScriptRunIterator(const char* u, size_t n) {
    return std::make_unique<RustUnicodeHbScriptRunIterator>(u, n, true, 0);
}
std::unique_ptr<SkShaper::ScriptRunIterator> ScriptRunIterator(const char* u, size_t n, SkFourByteTag s) {
    return std::make_unique<RustUnicodeHbScriptRunIterator>(u, n, false, s);
}
void PurgeCaches() { skia_rs_shaper_hb_purge_caches(); }
}  // namespace SkShapers::HB

#endif  // SK_SHAPER_HARFBUZZ_AVAILABLE && SK_SHAPER_UNICODE_AVAILABLE
