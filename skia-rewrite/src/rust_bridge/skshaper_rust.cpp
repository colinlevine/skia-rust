/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for P5.7 (`modules/skshaper/`) delegating all Skia shaping logic
// to safe Rust (`skia-rs-shaper` via `skia-rs-ffi/src/shaper.rs`) while keeping all
// HarfBuzz C API calls strictly in `third_party/harfbuzz`.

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
#include "include/private/SkMalloc.h"
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "modules/skshaper/include/SkShaper.h"
#include "modules/skshaper/include/SkShaper_factory.h"

#if defined(SK_SHAPER_UNICODE_AVAILABLE)
#include "modules/skshaper/include/SkShaper_skunicode.h"
#include "modules/skunicode/include/SkUnicode.h"
#endif

#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE)
#include "modules/skshaper/include/SkShaper_harfbuzz.h"
#endif

#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
#include <hb-ot.h>
#include <hb.h>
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
#endif  // !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <locale>
#include <memory>
#include <utility>
#include <vector>

using namespace skia_private;

// ============================================================================
// Rust FFI declarations (`skia-rs-ffi/src/shaper.rs`)
// ============================================================================

extern "C" {

struct SkiaRsShaperU16s {
    uint16_t* ptr;
    size_t len;
    size_t cap;
};

bool skia_rs_shaper_utf8_to_utf16(const uint8_t* utf8_ptr,
                                  size_t utf8_len,
                                  SkiaRsShaperU16s* out_buf);
void skia_rs_shaper_free_u16s(SkiaRsShaperU16s buf);

struct SkiaRsBlobHandlerState {
    int32_t cluster_offset;
    int32_t glyph_count;
    float max_run_ascent;
    float max_run_descent;
    float max_run_leading;
    float current_x;
    float current_y;
    float offset_x;
    float offset_y;
};

void skia_rs_shaper_blob_begin_line(SkiaRsBlobHandlerState* state);
void skia_rs_shaper_blob_run_info(SkiaRsBlobHandlerState* state,
                                  float ascent,
                                  float descent,
                                  float leading);
void skia_rs_shaper_blob_commit_run_info(SkiaRsBlobHandlerState* state);
void skia_rs_shaper_blob_prepare_run_buffer(SkiaRsBlobHandlerState* state,
                                            size_t glyph_count,
                                            size_t utf8_begin,
                                            size_t utf8_size,
                                            int32_t* out_glyph_count,
                                            int32_t* out_utf8_size,
                                            float* out_pos_x,
                                            float* out_pos_y);
void skia_rs_shaper_blob_commit_run_buffer(SkiaRsBlobHandlerState* state,
                                           uint32_t* clusters,
                                           float advance_x,
                                           float advance_y);
void skia_rs_shaper_blob_commit_line(SkiaRsBlobHandlerState* state);

struct SkiaRsFontFallbackCallbacks {
    void* ctx;
    bool (*primary_has_glyph)(void*, int32_t);
    bool (*fallback_has_glyph)(void*, int32_t);
    bool (*install_fallback_for_char)(void*, int32_t);
    bool (*probe_fallback_for_char)(void*, int32_t);
    bool (*current_is_primary_typeface)(void*, bool);
    bool (*current_has_glyph)(void*, bool, int32_t);
};

void* skia_rs_shaper_font_mgr_create(size_t utf8_len);
void skia_rs_shaper_font_mgr_destroy(void* handle);
void skia_rs_shaper_font_mgr_consume(void* handle,
                                     const uint8_t* utf8_ptr,
                                     size_t utf8_len,
                                     const SkiaRsFontFallbackCallbacks* cbs);
size_t skia_rs_shaper_font_mgr_end_of_current_run(const void* handle);
bool skia_rs_shaper_font_mgr_at_end(const void* handle);
bool skia_rs_shaper_font_mgr_using_fallback(const void* handle);

void* skia_rs_shaper_bidi_create(int32_t utf16_len);
void skia_rs_shaper_bidi_destroy(void* handle);
void skia_rs_shaper_bidi_consume(void* handle,
                                 const uint8_t* utf8_ptr,
                                 size_t utf8_len,
                                 void* ctx,
                                 uint8_t (*level_at_fn)(void*, int32_t));
size_t skia_rs_shaper_bidi_end_of_current_run(const void* handle);
bool skia_rs_shaper_bidi_at_end(const void* handle);
uint8_t skia_rs_shaper_bidi_current_level(const void* handle);

void* skia_rs_shaper_script_create(size_t utf8_len, uint32_t default_script);
void skia_rs_shaper_script_destroy(void* handle);
void skia_rs_shaper_script_consume(void* handle,
                                   const uint8_t* utf8_ptr,
                                   size_t utf8_len,
                                   void* ctx,
                                   uint32_t (*script_for_unichar_fn)(void*, int32_t));
size_t skia_rs_shaper_script_end_of_current_run(const void* handle);
bool skia_rs_shaper_script_at_end(const void* handle);
uint32_t skia_rs_shaper_script_current_script(const void* handle);

struct SkiaRsPrimitiveLine {
    size_t utf8_begin;
    size_t utf8_size;
    size_t glyph_offset;
    size_t num_glyphs;
    float advance_x;
};

void skia_rs_shaper_primitive_shape(const uint8_t* utf8_ptr,
                                    size_t utf8_len,
                                    float* advances_ptr,
                                    size_t glyph_count,
                                    float font_size,
                                    float font_scale_x,
                                    float width,
                                    float tracking,
                                    void* ctx,
                                    float (*measure_fn)(void*, size_t, size_t),
                                    void (*emit_line_fn)(void*, const SkiaRsPrimitiveLine*));

void skia_rs_shaper_primitive_fill_buffer(const uint8_t* utf8_ptr,
                                          size_t utf8_len,
                                          const SkiaRsPrimitiveLine* line,
                                          const uint16_t* all_glyphs_ptr,
                                          const float* all_advances_ptr,
                                          size_t glyph_total,
                                          float point_x,
                                          float point_y,
                                          uint16_t* out_glyphs_ptr,
                                          float* out_positions_xy_ptr,
                                          uint32_t* out_clusters_ptr);

int32_t skia_rs_shaper_hb_position(float value);
int32_t skia_rs_shaper_hb_advance(float advance, bool is_subpixel);
void skia_rs_shaper_hb_advances(const float* advances,
                                size_t count,
                                bool is_subpixel,
                                int32_t* out);
void skia_rs_shaper_hb_bounds_to_extents(float left,
                                         float top,
                                         float right,
                                         float bottom,
                                         bool is_subpixel,
                                         int32_t* out_x_bearing,
                                         int32_t* out_y_bearing,
                                         int32_t* out_width,
                                         int32_t* out_height);

struct SkiaRsFeature {
    uint32_t tag;
    uint32_t value;
    size_t start;
    size_t end;
};

struct SkiaRsHbFeature {
    uint32_t tag;
    uint32_t value;
    uint32_t start;
    uint32_t end;
};

void skia_rs_shaper_hb_filter_features(const SkiaRsFeature* features_ptr,
                                       size_t features_len,
                                       size_t run_start,
                                       size_t run_end,
                                       void* ctx,
                                       void (*push_fn)(void*, SkiaRsHbFeature));

void skia_rs_shaper_hb_decode_clusters(const uint8_t* utf8_ptr,
                                       size_t utf8_len,
                                       size_t run_start,
                                       size_t run_end,
                                       void* ctx,
                                       void (*add_fn)(void*, uint32_t, uint32_t));

void* skia_rs_shaper_hb_cache_create(size_t capacity);
bool skia_rs_shaper_hb_cache_find(void* cache, uint32_t key, size_t* out_handle);
bool skia_rs_shaper_hb_cache_insert(void* cache,
                                    uint32_t key,
                                    size_t handle,
                                    size_t* out_evicted);
void skia_rs_shaper_hb_cache_reset(void* cache,
                                   void* ctx,
                                   void (*destroy_fn)(void*, size_t));
void skia_rs_shaper_hb_cache_destroy(void* cache);

struct SkiaRsRawHbGlyph {
    uint32_t codepoint;
    uint32_t cluster;
    uint32_t mask;
    int32_t x_offset;
    int32_t y_offset;
    int32_t x_advance;
    int32_t y_advance;
    bool has_visual;
};

struct SkiaRsHbWrapCallbacks {
    void* ctx;
    void (*iter_state)(void*, size_t, size_t*, bool*);
    void (*iter_consume)(void*, size_t, size_t*, bool*);
    void (*current_language)(void*, const uint8_t**, size_t*, size_t*);
    void (*shape_segment)(void*,
                          size_t,
                          size_t,
                          size_t*,
                          uint8_t*,
                          uint32_t*,
                          float*,
                          float*,
                          const SkiaRsRawHbGlyph**,
                          size_t*);
    bool (*fetch_line_breaks)(void*,
                              const uint8_t*,
                              size_t,
                              size_t,
                              size_t,
                              const int32_t**,
                              size_t*);
    bool (*fetch_line_and_grapheme_breaks)(void*,
                                           const uint8_t*,
                                           size_t,
                                           size_t,
                                           size_t,
                                           const int32_t**,
                                           size_t*,
                                           const int32_t**,
                                           size_t*);
    void (*reorder_visual)(void*, const uint8_t*, size_t, int32_t*);
    void (*begin_line)(void*);
    void (*run_info)(void*, size_t, uint8_t, uint32_t, float, float, size_t, size_t, size_t);
    void (*commit_run_info)(void*);
    void (*run_buffer)(void*,
                       size_t,
                       uint8_t,
                       uint32_t,
                       float,
                       float,
                       size_t,
                       size_t,
                       size_t,
                       uint16_t**,
                       float**,
                       float**,
                       uint32_t**,
                       float*,
                       float*);
    void (*commit_run_buffer)(void*,
                              size_t,
                              uint8_t,
                              uint32_t,
                              float,
                              float,
                              size_t,
                              size_t,
                              size_t);
    void (*commit_line)(void*);
};

void skia_rs_shaper_hb_wrap(uint32_t mode,
                            float width,
                            float text_tracking,
                            const SkiaRsHbWrapCallbacks* cbs);

}  // extern "C"

static_assert(sizeof(SkPoint) == 2 * sizeof(float), "SkPoint layout mismatch");

// ============================================================================
// Part 1: SkShaper core, FontMgrRunIterator, SkTextBlobBuilderRunHandler
//         (replaces SkShaper.cpp)
// ============================================================================

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)

#if defined(SK_SHAPER_UNICODE_AVAILABLE)
static sk_sp<SkUnicode> skshaper_get_unicode() {
#if defined(SK_UNICODE_ICU_IMPLEMENTATION)
    if (auto unicode = SkUnicodes::ICU::Make()) {
        return unicode;
    }
#endif
#if defined(SK_UNICODE_LIBGRAPHEME_IMPLEMENTATION)
    if (auto unicode = SkUnicodes::Libgrapheme::Make()) {
        return unicode;
    }
#endif
#if defined(SK_UNICODE_ICU4X_IMPLEMENTATION)
    if (auto unicode = SkUnicodes::ICU4X::Make()) {
        return unicode;
    }
#endif
    return nullptr;
}
#endif  // defined(SK_SHAPER_UNICODE_AVAILABLE)

std::unique_ptr<SkShaper> SkShaper::Make(sk_sp<SkFontMgr> fallback) {
#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
    std::unique_ptr<SkShaper> shaper = MakeShapeThenWrap(std::move(fallback));
    if (shaper) {
        return shaper;
    }
#elif defined(SK_SHAPER_CORETEXT_AVAILABLE)
    if (auto shaper = SkShapers::CT::CoreText()) {
        return shaper;
    }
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
    std::unique_ptr<SkShaper::BiDiRunIterator> bidi =
            MakeIcuBiDiRunIterator(utf8, utf8Bytes, bidiLevel);
    if (bidi) {
        return bidi;
    }
#endif
    return std::make_unique<SkShaper::TrivialBiDiRunIterator>(bidiLevel, utf8Bytes);
}

std::unique_ptr<SkShaper::ScriptRunIterator>
SkShaper::MakeScriptRunIterator(const char* utf8, size_t utf8Bytes, SkFourByteTag scriptTag) {
#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
    std::unique_ptr<SkShaper::ScriptRunIterator> script =
            SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes, scriptTag);
    if (script) {
        return script;
    }
#endif
    return std::make_unique<SkShaper::TrivialScriptRunIterator>(scriptTag, utf8Bytes);
}
#endif  // !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)

SkShaper::SkShaper() {}
SkShaper::~SkShaper() {}

namespace {

class RustFontMgrRunIterator final : public SkShaper::FontRunIterator {
public:
    RustFontMgrRunIterator(const char* utf8,
                           size_t utf8Bytes,
                           const SkFont& font,
                           sk_sp<SkFontMgr> fallbackMgr,
                           const char* requestName,
                           SkFontStyle requestStyle,
                           const SkShaper::LanguageRunIterator* lang)
        : fBegin(utf8)
        , fUtf8Bytes(utf8Bytes)
        , fFallbackMgr(std::move(fallbackMgr))
        , fFont(font)
        , fFallbackFont(fFont)
        , fRequestName(requestName)
        , fRequestStyle(requestStyle)
        , fLanguage(lang)
        , fRustState(skia_rs_shaper_font_mgr_create(utf8Bytes)) {
        fFont.setTypeface(font.refTypeface());
        fFallbackFont.setTypeface(nullptr);
    }

    RustFontMgrRunIterator(const char* utf8,
                           size_t utf8Bytes,
                           const SkFont& font,
                           sk_sp<SkFontMgr> fallbackMgr)
        : RustFontMgrRunIterator(utf8,
                                 utf8Bytes,
                                 font,
                                 std::move(fallbackMgr),
                                 nullptr,
                                 font.getTypeface() ? font.getTypeface()->fontStyle()
                                                    : SkFontStyle(),
                                 nullptr) {}

    ~RustFontMgrRunIterator() override { skia_rs_shaper_font_mgr_destroy(fRustState); }

    void consume() override {
        SkASSERT(!fLanguage || this->endOfCurrentRun() <= fLanguage->endOfCurrentRun());
        SkiaRsFontFallbackCallbacks cbs{
                this,
                &PrimaryHasGlyph,
                &FallbackHasGlyph,
                &InstallFallback,
                &ProbeFallback,
                &CurrentIsPrimaryTypeface,
                &CurrentHasGlyph,
        };
        skia_rs_shaper_font_mgr_consume(
                fRustState, reinterpret_cast<const uint8_t*>(fBegin), fUtf8Bytes, &cbs);
    }

    size_t endOfCurrentRun() const override {
        return skia_rs_shaper_font_mgr_end_of_current_run(fRustState);
    }

    bool atEnd() const override { return skia_rs_shaper_font_mgr_at_end(fRustState); }

    const SkFont& currentFont() const override {
        return skia_rs_shaper_font_mgr_using_fallback(fRustState) ? fFallbackFont : fFont;
    }

private:
    static bool PrimaryHasGlyph(void* ctx, int32_t u) {
        auto* self = static_cast<RustFontMgrRunIterator*>(ctx);
        return self->fFont.unicharToGlyph(u) != 0;
    }

    static bool FallbackHasGlyph(void* ctx, int32_t u) {
        auto* self = static_cast<RustFontMgrRunIterator*>(ctx);
        return self->fFallbackFont.getTypeface() && self->fFallbackFont.unicharToGlyph(u) != 0;
    }

    static bool InstallFallback(void* ctx, int32_t u) {
        auto* self = static_cast<RustFontMgrRunIterator*>(ctx);
        if (!self->fFallbackMgr) {
            return false;
        }
        const char* language = self->fLanguage ? self->fLanguage->currentLanguage() : nullptr;
        int languageCount = self->fLanguage ? 1 : 0;
        sk_sp<SkTypeface> candidate(self->fFallbackMgr->matchFamilyStyleCharacter(
                self->fRequestName, self->fRequestStyle, &language, languageCount, u));
        if (candidate) {
            self->fFallbackFont.setTypeface(std::move(candidate));
            return true;
        }
        return false;
    }

    static bool ProbeFallback(void* ctx, int32_t u) {
        auto* self = static_cast<RustFontMgrRunIterator*>(ctx);
        if (!self->fFallbackMgr) {
            return false;
        }
        const char* language = self->fLanguage ? self->fLanguage->currentLanguage() : nullptr;
        int languageCount = self->fLanguage ? 1 : 0;
        sk_sp<SkTypeface> candidate(self->fFallbackMgr->matchFamilyStyleCharacter(
                self->fRequestName, self->fRequestStyle, &language, languageCount, u));
        return candidate != nullptr;
    }

    static bool CurrentIsPrimaryTypeface(void* ctx, bool usingFallback) {
        auto* self = static_cast<RustFontMgrRunIterator*>(ctx);
        const SkFont& cur = usingFallback ? self->fFallbackFont : self->fFont;
        return cur.getTypeface() == self->fFont.getTypeface();
    }

    static bool CurrentHasGlyph(void* ctx, bool usingFallback, int32_t u) {
        auto* self = static_cast<RustFontMgrRunIterator*>(ctx);
        const SkFont& cur = usingFallback ? self->fFallbackFont : self->fFont;
        return cur.unicharToGlyph(u) != 0;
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
SkShaper::MakeFontMgrRunIterator(const char* utf8,
                                 size_t utf8Bytes,
                                 const SkFont& font,
                                 sk_sp<SkFontMgr> fallback) {
    return std::make_unique<RustFontMgrRunIterator>(utf8, utf8Bytes, font, std::move(fallback));
}

std::unique_ptr<SkShaper::FontRunIterator>
SkShaper::MakeFontMgrRunIterator(const char* utf8,
                                 size_t utf8Bytes,
                                 const SkFont& font,
                                 sk_sp<SkFontMgr> fallback,
                                 const char* requestName,
                                 SkFontStyle requestStyle,
                                 const SkShaper::LanguageRunIterator* language) {
    return std::make_unique<RustFontMgrRunIterator>(
            utf8, utf8Bytes, font, std::move(fallback), requestName, requestStyle, language);
}

std::unique_ptr<SkShaper::LanguageRunIterator>
SkShaper::MakeStdLanguageRunIterator(const char* /*utf8*/, size_t utf8Bytes) {
    return std::make_unique<TrivialLanguageRunIterator>(std::locale().name().c_str(), utf8Bytes);
}

// SkTextBlobBuilderRunHandler methods delegating layout/cluster math to Rust.

static SkiaRsBlobHandlerState pack_blob_state(int clusterOffset,
                                              int glyphCount,
                                              SkScalar maxAscent,
                                              SkScalar maxDescent,
                                              SkScalar maxLeading,
                                              SkPoint currentPos,
                                              SkPoint offset) {
    return SkiaRsBlobHandlerState{
            clusterOffset,
            glyphCount,
            maxAscent,
            maxDescent,
            maxLeading,
            currentPos.fX,
            currentPos.fY,
            offset.fX,
            offset.fY,
    };
}

void SkTextBlobBuilderRunHandler::beginLine() {
    auto state = pack_blob_state(fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                                 fMaxRunLeading, fCurrentPosition, fOffset);
    skia_rs_shaper_blob_begin_line(&state);
    fMaxRunAscent = state.max_run_ascent;
    fMaxRunDescent = state.max_run_descent;
    fMaxRunLeading = state.max_run_leading;
    fCurrentPosition = {state.current_x, state.current_y};
}

void SkTextBlobBuilderRunHandler::runInfo(const RunInfo& info) {
    SkFontMetrics metrics;
    info.fFont.getMetrics(&metrics);
    auto state = pack_blob_state(fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                                 fMaxRunLeading, fCurrentPosition, fOffset);
    skia_rs_shaper_blob_run_info(&state, metrics.fAscent, metrics.fDescent, metrics.fLeading);
    fMaxRunAscent = state.max_run_ascent;
    fMaxRunDescent = state.max_run_descent;
    fMaxRunLeading = state.max_run_leading;
}

void SkTextBlobBuilderRunHandler::commitRunInfo() {
    auto state = pack_blob_state(fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                                 fMaxRunLeading, fCurrentPosition, fOffset);
    skia_rs_shaper_blob_commit_run_info(&state);
    fCurrentPosition = {state.current_x, state.current_y};
}

SkShaper::RunHandler::Buffer SkTextBlobBuilderRunHandler::runBuffer(const RunInfo& info) {
    auto state = pack_blob_state(fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                                 fMaxRunLeading, fCurrentPosition, fOffset);
    int32_t glyphCount = 0;
    int32_t utf8RangeSize = 0;
    float posX = 0.0f;
    float posY = 0.0f;
    skia_rs_shaper_blob_prepare_run_buffer(&state,
                                           info.glyphCount,
                                           info.utf8Range.begin(),
                                           info.utf8Range.size(),
                                           &glyphCount,
                                           &utf8RangeSize,
                                           &posX,
                                           &posY);
    fGlyphCount = state.glyph_count;
    fClusterOffset = state.cluster_offset;

    const auto& runBuffer = fBuilder.allocRunTextPos(info.fFont, glyphCount, utf8RangeSize);
    if (runBuffer.utf8text && fUtf8Text) {
        memcpy(runBuffer.utf8text, fUtf8Text + info.utf8Range.begin(), utf8RangeSize);
    }
    fClusters = runBuffer.clusters;

    return {runBuffer.glyphs, runBuffer.points(), nullptr, runBuffer.clusters, {posX, posY}};
}

void SkTextBlobBuilderRunHandler::commitRunBuffer(const RunInfo& info) {
    auto state = pack_blob_state(fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                                 fMaxRunLeading, fCurrentPosition, fOffset);
    skia_rs_shaper_blob_commit_run_buffer(&state, fClusters, info.fAdvance.fX, info.fAdvance.fY);
    fCurrentPosition = {state.current_x, state.current_y};
}

void SkTextBlobBuilderRunHandler::commitLine() {
    auto state = pack_blob_state(fClusterOffset, fGlyphCount, fMaxRunAscent, fMaxRunDescent,
                                 fMaxRunLeading, fCurrentPosition, fOffset);
    skia_rs_shaper_blob_commit_line(&state);
    fOffset = {state.offset_x, state.offset_y};
}

sk_sp<SkTextBlob> SkTextBlobBuilderRunHandler::makeBlob() {
    return fBuilder.make();
}

// ============================================================================
// Part 2: Primitive Factory (replaces SkShaper_factory.cpp)
// ============================================================================

namespace {
class PrimitiveFactory final : public SkShapers::Factory {
    std::unique_ptr<SkShaper> makeShaper(sk_sp<SkFontMgr>) override {
        return SkShapers::Primitive::PrimitiveText();
    }
    std::unique_ptr<SkShaper::BiDiRunIterator> makeBidiRunIterator(const char*,
                                                                   size_t,
                                                                   uint8_t) override {
        return std::make_unique<SkShaper::TrivialBiDiRunIterator>(0, 0);
    }
    std::unique_ptr<SkShaper::ScriptRunIterator> makeScriptRunIterator(const char*,
                                                                       size_t,
                                                                       SkFourByteTag) override {
        return std::make_unique<SkShaper::TrivialScriptRunIterator>(0, 0);
    }
    SkUnicode* getUnicode() override { return nullptr; }
};
}  // namespace

namespace SkShapers::Primitive {
sk_sp<SkShapers::Factory> Factory() {
    return sk_make_sp<PrimitiveFactory>();
}
}  // namespace SkShapers::Primitive

// ============================================================================
// Part 3: SkShaperPrimitive (replaces SkShaper_primitive.cpp)
// ============================================================================

namespace {

class SkShaperPrimitive final : public SkShaper {
public:
    SkShaperPrimitive() = default;

private:
#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
    void shape(const char* utf8,
               size_t utf8Bytes,
               const SkFont& srcFont,
               bool leftToRight,
               SkScalar width,
               RunHandler* handler) const override {
        std::unique_ptr<FontRunIterator> fontRuns(
                MakeFontMgrRunIterator(utf8, utf8Bytes, srcFont, nullptr));
        if (!fontRuns) {
            return;
        }
        TrivialBiDiRunIterator bidi{0, 0};
        TrivialScriptRunIterator script{0, 0};
        TrivialLanguageRunIterator lang{nullptr, 0};
        this->shape(utf8, utf8Bytes, *fontRuns, bidi, script, lang, nullptr, 0, width, handler);
    }

    void shape(const char* utf8,
               size_t utf8Bytes,
               FontRunIterator& font,
               BiDiRunIterator& bidi,
               ScriptRunIterator& script,
               LanguageRunIterator& lang,
               SkScalar width,
               RunHandler* handler) const override {
        this->shape(utf8, utf8Bytes, font, bidi, script, lang, nullptr, 0, width, handler);
    }
#endif  // !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)

    void shape(const char* utf8,
               size_t utf8Bytes,
               FontRunIterator& fontRuns,
               BiDiRunIterator& bidi,
               ScriptRunIterator& script,
               LanguageRunIterator& lang,
               const Feature* features,
               size_t featuresSize,
               SkScalar width,
               RunHandler* handler) const override {
        this->shape({utf8, utf8Bytes},
                    fontRuns,
                    bidi,
                    script,
                    lang,
                    {features, featuresSize},
                    {.width = width},
                    handler);
    }

    void shape(SkSpan<const char> utf8,
               FontRunIterator& fontRuns,
               BiDiRunIterator&,
               ScriptRunIterator&,
               LanguageRunIterator&,
               SkSpan<const Feature>,
               const Options& opts,
               RunHandler* handler) const override {
        SkFont font;
        if (!fontRuns.atEnd()) {
            fontRuns.consume();
            font = fontRuns.currentFont();
        }
        SkASSERT(font.getTypeface());

        int glyphCount = font.countText(utf8.data(), utf8.size(), SkTextEncoding::kUTF8);
        if (glyphCount < 0) {
            return;
        }

        std::unique_ptr<SkGlyphID[]> glyphs(new SkGlyphID[glyphCount]);
        font.textToGlyphs(utf8.data(),
                          utf8.size(),
                          SkTextEncoding::kUTF8,
                          {glyphs.get(), static_cast<size_t>(glyphCount)});

        std::unique_ptr<SkScalar[]> advances(new SkScalar[glyphCount]);
        font.getWidths({glyphs.get(), static_cast<size_t>(glyphCount)},
                       {advances.get(), static_cast<size_t>(glyphCount)});

        struct PrimitiveCtx {
            const char* utf8;
            size_t utf8Len;
            const SkFont* font;
            const SkGlyphID* glyphs;
            const SkScalar* advances;
            size_t glyphCount;
            RunHandler* handler;
        };

        PrimitiveCtx ctx{
                utf8.data(),
                utf8.size(),
                &font,
                glyphs.get(),
                advances.get(),
                static_cast<size_t>(glyphCount),
                handler,
        };

        auto measureFn = [](void* c, size_t utf8Off, size_t bytesVisible) -> float {
            auto* p = static_cast<PrimitiveCtx*>(c);
            return p->font->measureText(
                    p->utf8 + utf8Off, bytesVisible, SkTextEncoding::kUTF8);
        };

        auto emitLineFn = [](void* c, const SkiaRsPrimitiveLine* line) {
            auto* p = static_cast<PrimitiveCtx*>(c);
            const RunHandler::RunInfo info = {
                    *p->font,
                    0,
                    0,
                    "",
                    {line->advance_x, 0},
                    line->num_glyphs,
                    RunHandler::Range(line->utf8_begin, line->utf8_size),
            };
            p->handler->beginLine();
            if (info.glyphCount) {
                p->handler->runInfo(info);
            }
            p->handler->commitRunInfo();
            if (info.glyphCount) {
                const auto buffer = p->handler->runBuffer(info);
                skia_rs_shaper_primitive_fill_buffer(
                        reinterpret_cast<const uint8_t*>(p->utf8),
                        p->utf8Len,
                        line,
                        p->glyphs,
                        p->advances,
                        p->glyphCount,
                        buffer.point.fX,
                        buffer.point.fY,
                        buffer.glyphs,
                        reinterpret_cast<float*>(buffer.positions),
                        buffer.clusters);
                p->handler->commitRunBuffer(info);
            }
            p->handler->commitLine();
        };

        skia_rs_shaper_primitive_shape(reinterpret_cast<const uint8_t*>(utf8.data()),
                                       utf8.size(),
                                       advances.get(),
                                       static_cast<size_t>(glyphCount),
                                       font.getSize(),
                                       font.getScaleX(),
                                       opts.width,
                                       opts.tracking,
                                       &ctx,
                                       measureFn,
                                       emitLineFn);
    }
};

}  // namespace

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
std::unique_ptr<SkShaper> SkShaper::MakePrimitive() {
    return SkShapers::Primitive::PrimitiveText();
}
#endif

namespace SkShapers::Primitive {
std::unique_ptr<SkShaper> PrimitiveText() {
    return std::make_unique<SkShaperPrimitive>();
}
}  // namespace SkShapers::Primitive

// ============================================================================
// Part 4: SkUnicode BiDi run iterator (replaces SkShaper_skunicode.cpp)
// ============================================================================

#if defined(SK_SHAPER_UNICODE_AVAILABLE)

namespace {

using SkUnicodeBidi = std::unique_ptr<SkBidiIterator>;

class RustUnicodeBidiRunIterator final : public SkShaper::BiDiRunIterator {
public:
    RustUnicodeBidiRunIterator(const char* utf8, size_t utf8Bytes, SkUnicodeBidi bidi)
        : fBidi(std::move(bidi))
        , fUtf8(utf8)
        , fUtf8Bytes(utf8Bytes)
        , fRustState(skia_rs_shaper_bidi_create(fBidi->getLength())) {}

    ~RustUnicodeBidiRunIterator() override { skia_rs_shaper_bidi_destroy(fRustState); }

    void consume() override {
        auto levelAt = [](void* ctx, int32_t pos) -> uint8_t {
            return static_cast<SkBidiIterator*>(ctx)->getLevelAt(pos);
        };
        skia_rs_shaper_bidi_consume(fRustState,
                                    reinterpret_cast<const uint8_t*>(fUtf8),
                                    fUtf8Bytes,
                                    fBidi.get(),
                                    levelAt);
    }

    size_t endOfCurrentRun() const override {
        return skia_rs_shaper_bidi_end_of_current_run(fRustState);
    }

    bool atEnd() const override { return skia_rs_shaper_bidi_at_end(fRustState); }

    SkBidiIterator::Level currentLevel() const override {
        return skia_rs_shaper_bidi_current_level(fRustState);
    }

private:
    SkUnicodeBidi fBidi;
    const char* const fUtf8;
    const size_t fUtf8Bytes;
    void* fRustState;
};

}  // namespace

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
std::unique_ptr<SkShaper::BiDiRunIterator>
SkShaper::MakeIcuBiDiRunIterator(const char* utf8, size_t utf8Bytes, uint8_t bidiLevel) {
    static auto unicode = skshaper_get_unicode();
    if (!unicode) {
        return nullptr;
    }
    return SkShapers::unicode::BidiRunIterator(unicode, utf8, utf8Bytes, bidiLevel);
}
#endif  // !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)

namespace SkShapers::unicode {
std::unique_ptr<SkShaper::BiDiRunIterator> BidiRunIterator(sk_sp<SkUnicode> unicode,
                                                           const char* utf8,
                                                           size_t utf8Bytes,
                                                           uint8_t bidiLevel) {
    if (!unicode) {
        return nullptr;
    }
    if (!SkTFitsIn<int32_t>(utf8Bytes)) {
        SkDEBUGF("Bidi error: text too long");
        return nullptr;
    }

    SkiaRsShaperU16s utf16Buf{nullptr, 0, 0};
    if (!skia_rs_shaper_utf8_to_utf16(
                reinterpret_cast<const uint8_t*>(utf8), utf8Bytes, &utf16Buf)) {
        SkDEBUGF("Invalid utf8 input\n");
        return nullptr;
    }
    struct AutoFreeU16 {
        SkiaRsShaperU16s buf;
        ~AutoFreeU16() { skia_rs_shaper_free_u16s(buf); }
    } autoFree{utf16Buf};

    if (!SkTFitsIn<int32_t>(utf16Buf.len)) {
        SkDEBUGF("Bidi error: utf16 text too long");
        return nullptr;
    }
    int32_t utf16Units = static_cast<int32_t>(utf16Buf.len);
    static uint16_t kEmptyU16 = 0;
    const uint16_t* u16Ptr = utf16Units > 0 ? utf16Buf.ptr : &kEmptyU16;

    auto bidiDir = (bidiLevel % 2 == 0) ? SkBidiIterator::kLTR : SkBidiIterator::kRTL;
    SkUnicodeBidi bidi = unicode->makeBidiIterator(u16Ptr, utf16Units, bidiDir);
    if (!bidi) {
        SkDEBUGF("Bidi error\n");
        return nullptr;
    }

    return std::make_unique<RustUnicodeBidiRunIterator>(utf8, utf8Bytes, std::move(bidi));
}
}  // namespace SkShapers::unicode

#endif  // defined(SK_SHAPER_UNICODE_AVAILABLE)

// ============================================================================
// Part 5: HarfBuzz shaper & script run iterator (replaces SkShaper_harfbuzz.cpp)
// ============================================================================

#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)

namespace {

using HBBlob = std::unique_ptr<hb_blob_t, SkFunctionObject<hb_blob_destroy>>;
using HBFace = std::unique_ptr<hb_face_t, SkFunctionObject<hb_face_destroy>>;
using HBFont = std::unique_ptr<hb_font_t, SkFunctionObject<hb_font_destroy>>;
using HBBuffer = std::unique_ptr<hb_buffer_t, SkFunctionObject<hb_buffer_destroy>>;
using SkUnicodeBreak = std::unique_ptr<SkBreakIterator>;

#define SK_HB_VERSION_CHECK(x, y, z)                                       \
    (HB_VERSION_MAJOR > (x)) ||                                            \
            (HB_VERSION_MAJOR == (x) && HB_VERSION_MINOR > (y)) ||         \
            (HB_VERSION_MAJOR == (x) && HB_VERSION_MINOR == (y) && HB_VERSION_MICRO >= (z))

hb_bool_t skhb_nominal_glyph(hb_font_t*,
                             void* font_data,
                             hb_codepoint_t unicode,
                             hb_codepoint_t* glyph,
                             void*) {
    SkFont& font = *reinterpret_cast<SkFont*>(font_data);
    *glyph = font.unicharToGlyph(unicode);
    return *glyph != 0;
}

unsigned skhb_nominal_glyphs(hb_font_t*,
                             void* font_data,
                             unsigned int count,
                             const hb_codepoint_t* unicodes,
                             unsigned int unicode_stride,
                             hb_codepoint_t* glyphs,
                             unsigned int glyph_stride,
                             void*) {
    SkFont& font = *reinterpret_cast<SkFont*>(font_data);

    AutoSTMalloc<256, SkUnichar> unicode(count);
    for (unsigned i = 0; i < count; i++) {
        unicode[i] = *unicodes;
        unicodes = SkTAddOffset<const hb_codepoint_t>(unicodes, unicode_stride);
    }
    AutoSTMalloc<256, SkGlyphID> glyph(count);
    font.textToGlyphs(
            unicode.get(), count * sizeof(SkUnichar), SkTextEncoding::kUTF32, {glyph.get(), count});

    unsigned int done;
    for (done = 0; done < count && glyph[done] != 0; done++) {
        *glyphs = glyph[done];
        glyphs = SkTAddOffset<hb_codepoint_t>(glyphs, glyph_stride);
    }
    return done;
}

hb_position_t skhb_glyph_h_advance(hb_font_t*,
                                   void* font_data,
                                   hb_codepoint_t hbGlyph,
                                   void*) {
    SkFont& font = *reinterpret_cast<SkFont*>(font_data);
    SkScalar advance = font.getWidth(SkTo<SkGlyphID>(hbGlyph));
    return skia_rs_shaper_hb_advance(advance, font.isSubpixel());
}

void skhb_glyph_h_advances(hb_font_t*,
                           void* font_data,
                           unsigned count,
                           const hb_codepoint_t* glyphs,
                           unsigned int glyph_stride,
                           hb_position_t* advances,
                           unsigned int advance_stride,
                           void*) {
    SkFont& font = *reinterpret_cast<SkFont*>(font_data);

    AutoSTMalloc<256, SkGlyphID> glyph(count);
    for (unsigned i = 0; i < count; i++) {
        glyph[i] = *glyphs;
        glyphs = SkTAddOffset<const hb_codepoint_t>(glyphs, glyph_stride);
    }
    AutoSTMalloc<256, SkScalar> advance(count);
    font.getWidths({glyph.data(), count}, {advance.data(), count});

    AutoSTMalloc<256, int32_t> hbAdv(count);
    skia_rs_shaper_hb_advances(advance.data(), count, font.isSubpixel(), hbAdv.data());

    for (unsigned i = 0; i < count; i++) {
        *advances = hbAdv[i];
        advances = SkTAddOffset<hb_position_t>(advances, advance_stride);
    }
}

hb_bool_t skhb_glyph_extents(hb_font_t*,
                             void* font_data,
                             hb_codepoint_t hbGlyph,
                             hb_glyph_extents_t* extents,
                             void*) {
    SkFont& font = *reinterpret_cast<SkFont*>(font_data);
    SkASSERT(extents);

    SkRect sk_bounds;
    SkGlyphID skGlyph = SkTo<SkGlyphID>(hbGlyph);
    font.getBounds({&skGlyph, 1}, {&sk_bounds, 1}, nullptr);

    skia_rs_shaper_hb_bounds_to_extents(sk_bounds.fLeft,
                                        sk_bounds.fTop,
                                        sk_bounds.fRight,
                                        sk_bounds.fBottom,
                                        font.isSubpixel(),
                                        &extents->x_bearing,
                                        &extents->y_bearing,
                                        &extents->width,
                                        &extents->height);
    return true;
}

hb_font_funcs_t* skhb_get_font_funcs() {
    static hb_font_funcs_t* const funcs = [] {
        hb_font_funcs_t* const f = hb_font_funcs_create();
        hb_font_funcs_set_nominal_glyph_func(f, skhb_nominal_glyph, nullptr, nullptr);
#if SK_HB_VERSION_CHECK(2, 0, 0)
        hb_font_funcs_set_nominal_glyphs_func(f, skhb_nominal_glyphs, nullptr, nullptr);
#else
        sk_ignore_unused_variable(skhb_nominal_glyphs);
#endif
        hb_font_funcs_set_glyph_h_advance_func(f, skhb_glyph_h_advance, nullptr, nullptr);
#if SK_HB_VERSION_CHECK(1, 8, 6)
        hb_font_funcs_set_glyph_h_advances_func(f, skhb_glyph_h_advances, nullptr, nullptr);
#else
        sk_ignore_unused_variable(skhb_glyph_h_advances);
#endif
        hb_font_funcs_set_glyph_extents_func(f, skhb_glyph_extents, nullptr, nullptr);
        hb_font_funcs_make_immutable(f);
        return f;
    }();
    SkASSERT(funcs);
    return funcs;
}

hb_blob_t* skhb_get_table(hb_face_t*, hb_tag_t tag, void* user_data) {
    SkTypeface& typeface = *reinterpret_cast<SkTypeface*>(user_data);

    auto data = typeface.copyTableData(tag);
    if (!data) {
        return nullptr;
    }
    SkData* rawData = data.release();
    return hb_blob_create(reinterpret_cast<char*>(rawData->writable_data()),
                          rawData->size(),
                          HB_MEMORY_MODE_READONLY,
                          rawData,
                          [](void* ctx) { SkSafeUnref(static_cast<SkData*>(ctx)); });
}

HBBlob stream_to_blob(std::unique_ptr<SkStreamAsset> asset) {
    size_t size = asset->getLength();
    HBBlob blob;
    if (const void* base = asset->getMemoryBase()) {
        blob.reset(hb_blob_create(static_cast<const char*>(base),
                                  SkToUInt(size),
                                  HB_MEMORY_MODE_READONLY,
                                  asset.release(),
                                  [](void* p) { delete static_cast<SkStreamAsset*>(p); }));
    } else {
        void* ptr = size ? sk_malloc_throw(size) : nullptr;
        asset->read(ptr, size);
        blob.reset(hb_blob_create(static_cast<char*>(ptr),
                                  SkToUInt(size),
                                  HB_MEMORY_MODE_READONLY,
                                  ptr,
                                  sk_free));
    }
    SkASSERT(blob);
    hb_blob_make_immutable(blob.get());
    return blob;
}

SkDEBUGCODE(static hb_user_data_key_t gDataIdKey;)

HBFace create_hb_face(const SkTypeface& typeface) {
    int index = 0;
    std::unique_ptr<SkStreamAsset> typefaceAsset = typeface.openExistingStream(&index);
    HBFace face;
    if (typefaceAsset && typefaceAsset->getMemoryBase()) {
        HBBlob blob(stream_to_blob(std::move(typefaceAsset)));
        unsigned int num_hb_faces = hb_face_count(blob.get());
        if (0 < num_hb_faces && static_cast<unsigned>(index) < num_hb_faces) {
            face.reset(hb_face_create(blob.get(), static_cast<unsigned>(index)));
            if (face && hb_face_get_glyph_count(face.get()) == 0) {
                face.reset();
            }
        }
    }
    if (!face) {
        face.reset(hb_face_create_for_tables(
                skhb_get_table,
                const_cast<SkTypeface*>(SkRef(&typeface)),
                [](void* user_data) { SkSafeUnref(reinterpret_cast<SkTypeface*>(user_data)); }));
        hb_face_set_index(face.get(), static_cast<unsigned>(index));
    }
    SkASSERT(face);
    if (!face) {
        return nullptr;
    }
    hb_face_set_upem(face.get(), typeface.getUnitsPerEm());

    SkDEBUGCODE(hb_face_set_user_data(
            face.get(), &gDataIdKey, const_cast<SkTypeface*>(&typeface), nullptr, false);)

    return face;
}

HBFont create_typeface_hb_font(const SkTypeface& typeface) {
    HBFace face(create_hb_face(typeface));
    if (!face) {
        return nullptr;
    }

    HBFont otFont(hb_font_create(face.get()));
    SkASSERT(otFont);
    if (!otFont) {
        return nullptr;
    }
    hb_ot_font_set_funcs(otFont.get());
    int axis_count = typeface.getVariationDesignPosition({});
    if (axis_count > 0) {
        AutoSTMalloc<4, SkFontArguments::VariationPosition::Coordinate> axis_values(axis_count);
        if (typeface.getVariationDesignPosition(
                    {axis_values.get(), static_cast<size_t>(axis_count)}) == axis_count) {
            hb_font_set_variations(otFont.get(),
                                   reinterpret_cast<hb_variation_t*>(axis_values.get()),
                                   axis_count);
        }
    }

    return otFont;
}

HBFont create_sub_hb_font(const SkFont& font, hb_font_t* typefaceFont) {
    if (!typefaceFont) {
        return nullptr;
    }
    SkDEBUGCODE(hb_face_t* face = hb_font_get_face(typefaceFont);
                void* dataId = hb_face_get_user_data(face, &gDataIdKey);
                SkASSERT(dataId == font.getTypeface());)

    HBFont skFont(hb_font_create_sub_font(typefaceFont));
    hb_font_set_funcs(skFont.get(),
                      skhb_get_font_funcs(),
                      reinterpret_cast<void*>(new SkFont(font)),
                      [](void* user_data) { delete reinterpret_cast<SkFont*>(user_data); });
    int scale = skia_rs_shaper_hb_position(font.getSize());
    hb_font_set_scale(skFont.get(), scale, scale);

    return skFont;
}

class RustHbFaceCache {
public:
    RustHbFaceCache() : fRustCache(skia_rs_shaper_hb_cache_create(100)) {}
    ~RustHbFaceCache() {
        this->resetUnlocked();
        skia_rs_shaper_hb_cache_destroy(fRustCache);
    }

    HBFont getOrCreateSubFont(const SkFont& font) {
        SkAutoMutexExclusive lock(fMutex);
        SkTypeface* typeface = font.getTypeface();
        if (!typeface) {
            return nullptr;
        }
        SkTypefaceID dataId = typeface->uniqueID();
        size_t cachedHandle = 0;
        hb_font_t* parentFont = nullptr;
        if (skia_rs_shaper_hb_cache_find(fRustCache, dataId, &cachedHandle)) {
            parentFont = reinterpret_cast<hb_font_t*>(cachedHandle);
        } else {
            HBFont created(create_typeface_hb_font(*typeface));
            parentFont = created.release();
            size_t evictedHandle = 0;
            if (skia_rs_shaper_hb_cache_insert(
                        fRustCache, dataId, reinterpret_cast<size_t>(parentFont), &evictedHandle)) {
                if (auto* evicted = reinterpret_cast<hb_font_t*>(evictedHandle)) {
                    hb_font_destroy(evicted);
                }
            }
        }
        return create_sub_hb_font(font, parentFont);
    }

    void reset() {
        SkAutoMutexExclusive lock(fMutex);
        this->resetUnlocked();
    }

private:
    void resetUnlocked() {
        auto destroyFn = [](void*, size_t handle) {
            if (auto* font = reinterpret_cast<hb_font_t*>(handle)) {
                hb_font_destroy(font);
            }
        };
        skia_rs_shaper_hb_cache_reset(fRustCache, nullptr, destroyFn);
    }

    SkMutex fMutex;
    void* fRustCache;
};

static RustHbFaceCache& get_hb_face_cache() {
    static RustHbFaceCache* gCache = new RustHbFaceCache();
    return *gCache;
}

class RustUnicodeHbScriptRunIterator final : public SkShaper::ScriptRunIterator {
public:
    RustUnicodeHbScriptRunIterator(const char* utf8, size_t utf8Bytes, hb_script_t defaultScript)
        : fUtf8(utf8)
        , fUtf8Bytes(utf8Bytes)
        , fRustState(skia_rs_shaper_script_create(
                  utf8Bytes, SkSetFourByteTag(HB_UNTAG(defaultScript)))) {}

    ~RustUnicodeHbScriptRunIterator() override { skia_rs_shaper_script_destroy(fRustState); }

    void consume() override {
        auto scriptFn = [](void*, int32_t u) -> uint32_t {
            hb_script_t s =
                    hb_unicode_script(hb_unicode_funcs_get_default(), static_cast<hb_codepoint_t>(u));
            return SkSetFourByteTag(HB_UNTAG(s));
        };
        skia_rs_shaper_script_consume(fRustState,
                                      reinterpret_cast<const uint8_t*>(fUtf8),
                                      fUtf8Bytes,
                                      nullptr,
                                      scriptFn);
    }

    size_t endOfCurrentRun() const override {
        return skia_rs_shaper_script_end_of_current_run(fRustState);
    }

    bool atEnd() const override { return skia_rs_shaper_script_at_end(fRustState); }

    SkFourByteTag currentScript() const override {
        return skia_rs_shaper_script_current_script(fRustState);
    }

private:
    const char* const fUtf8;
    const size_t fUtf8Bytes;
    void* fRustState;
};

class ShaperHarfBuzz final : public SkShaper {
public:
    enum class Mode : uint32_t {
        kShaperDrivenWrapper = 0,
        kShapeThenWrap = 1,
        kShapeDontWrapOrReorder = 2,
    };

    ShaperHarfBuzz(sk_sp<SkUnicode> unicode,
                   HBBuffer buffer,
                   sk_sp<SkFontMgr> fallback,
                   Mode mode)
        : fUnicode(std::move(unicode))
        , fFontMgr(fallback ? std::move(fallback) : SkFontMgr::RefEmpty())
        , fBuffer(std::move(buffer))
        , fUndefinedLanguage(hb_language_from_string("und", -1))
        , fMode(mode) {
#if defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
        SkASSERT(fUnicode);
#endif
    }

private:
#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)
    void shape(const char* utf8,
               size_t utf8Bytes,
               const SkFont& srcFont,
               bool leftToRight,
               SkScalar width,
               RunHandler* handler) const override {
        SkBidiIterator::Level defaultLevel =
                leftToRight ? SkBidiIterator::kLTR : SkBidiIterator::kRTL;
        std::unique_ptr<BiDiRunIterator> bidi(
                SkShapers::unicode::BidiRunIterator(fUnicode, utf8, utf8Bytes, defaultLevel));
        if (!bidi) {
            return;
        }
        std::unique_ptr<LanguageRunIterator> language(
                MakeStdLanguageRunIterator(utf8, utf8Bytes));
        if (!language) {
            return;
        }
        std::unique_ptr<ScriptRunIterator> script(
                SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes));
        if (!script) {
            return;
        }
        std::unique_ptr<FontRunIterator> font(
                MakeFontMgrRunIterator(utf8, utf8Bytes, srcFont, fFontMgr));
        if (!font) {
            return;
        }
        this->shape(utf8, utf8Bytes, *font, *bidi, *script, *language, width, handler);
    }

    void shape(const char* utf8,
               size_t utf8Bytes,
               FontRunIterator& font,
               BiDiRunIterator& bidi,
               ScriptRunIterator& script,
               LanguageRunIterator& language,
               SkScalar width,
               RunHandler* handler) const override {
        this->shape(utf8, utf8Bytes, font, bidi, script, language, nullptr, 0, width, handler);
    }
#endif  // !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)

    void shape(const char* utf8,
               size_t utf8Bytes,
               FontRunIterator& font,
               BiDiRunIterator& bidi,
               ScriptRunIterator& script,
               LanguageRunIterator& language,
               const Feature* features,
               size_t featuresSize,
               SkScalar width,
               RunHandler* handler) const override {
        this->shape({utf8, utf8Bytes},
                    font,
                    bidi,
                    script,
                    language,
                    {features, featuresSize},
                    {.width = width},
                    handler);
    }

    void shape(SkSpan<const char> utf8,
               FontRunIterator& font,
               BiDiRunIterator& bidi,
               ScriptRunIterator& script,
               LanguageRunIterator& language,
               SkSpan<const Feature> features,
               const Options& opts,
               RunHandler* handler) const override {
        SkASSERT(handler);

        struct RunMeta {
            SkFont font;
            const char* language;
        };

        struct WrapContext {
            const ShaperHarfBuzz* shaper;
            const char* utf8;
            size_t utf8Bytes;
            FontRunIterator* font;
            BiDiRunIterator* bidi;
            ScriptRunIterator* script;
            LanguageRunIterator* language;
            std::vector<SkiaRsFeature> rustFeatures;
            RunHandler* handler;

            std::vector<RunMeta> metas;
            std::vector<SkiaRsRawHbGlyph> rawGlyphs;
            std::vector<int32_t> lineBreaks;
            std::vector<int32_t> graphemeBreaks;

            // Cached iterators for ShapeThenWrap
            bool needBreakIterInit = true;
            SkString cachedLang;
            SkUnicodeBreak cachedLB;
            SkUnicodeBreak cachedGB;

            RunIterator* iterById(size_t id) {
                switch (id) {
                    case 0: return language;
                    case 1: return script;
                    case 2: return bidi;
                    case 3: return font;
                    default: return nullptr;
                }
            }
        };

        WrapContext ctx;
        ctx.shaper = this;
        ctx.utf8 = utf8.data();
        ctx.utf8Bytes = utf8.size();
        ctx.font = &font;
        ctx.bidi = &bidi;
        ctx.script = &script;
        ctx.language = &language;
        ctx.handler = handler;
        ctx.rustFeatures.reserve(features.size());
        for (const auto& f : features) {
            ctx.rustFeatures.push_back(SkiaRsFeature{f.tag, f.value, f.start, f.end});
        }

        SkiaRsHbWrapCallbacks cbs{};
        cbs.ctx = &ctx;

        cbs.iter_state = [](void* c, size_t id, size_t* outEnd, bool* outAtEnd) {
            auto* w = static_cast<WrapContext*>(c);
            RunIterator* it = w->iterById(id);
            *outEnd = it->endOfCurrentRun();
            *outAtEnd = it->atEnd();
        };

        cbs.iter_consume = [](void* c, size_t id, size_t* outEnd, bool* outAtEnd) {
            auto* w = static_cast<WrapContext*>(c);
            RunIterator* it = w->iterById(id);
            it->consume();
            *outEnd = it->endOfCurrentRun();
            *outAtEnd = it->atEnd();
        };

        cbs.current_language = [](void* c,
                                  const uint8_t** outPtr,
                                  size_t* outLen,
                                  size_t* outEnd) {
            auto* w = static_cast<WrapContext*>(c);
            const char* lang = w->language->currentLanguage();
            *outPtr = reinterpret_cast<const uint8_t*>(lang);
            *outLen = lang ? strlen(lang) : 0;
            *outEnd = w->language->endOfCurrentRun();
        };

        cbs.shape_segment = [](void* c,
                               size_t utf8Start,
                               size_t utf8End,
                               size_t* outMetaId,
                               uint8_t* outLevel,
                               uint32_t* outScript,
                               float* outFontSize,
                               float* outFontScaleX,
                               const SkiaRsRawHbGlyph** outGlyphs,
                               size_t* outGlyphCount) {
            auto* w = static_cast<WrapContext*>(c);
            const SkFont& curFont = w->font->currentFont();
            const uint8_t curLevel = w->bidi->currentLevel();
            const SkFourByteTag curScript = w->script->currentScript();
            const char* curLang = w->language->currentLanguage();

            size_t metaId = w->metas.size();
            w->metas.push_back(RunMeta{curFont, curLang});

            *outMetaId = metaId;
            *outLevel = curLevel;
            *outScript = curScript;
            *outFontSize = curFont.getSize();
            *outFontScaleX = curFont.getScaleX();
            w->rawGlyphs.clear();
            *outGlyphs = nullptr;
            *outGlyphCount = 0;

            hb_buffer_t* buffer = w->shaper->fBuffer.get();
            SkAutoTCallVProc<hb_buffer_t, hb_buffer_clear_contents> autoClearBuffer(buffer);
            hb_buffer_set_content_type(buffer, HB_BUFFER_CONTENT_TYPE_UNICODE);
            hb_buffer_set_cluster_level(buffer, HB_BUFFER_CLUSTER_LEVEL_MONOTONE_CHARACTERS);

            // Add precontext.
            hb_buffer_add_utf8(buffer, w->utf8, utf8Start, utf8Start, 0);

            // Populate hb_buffer with UTF-8 codepoints & cluster indices via Rust.
            skia_rs_shaper_hb_decode_clusters(
                    reinterpret_cast<const uint8_t*>(w->utf8),
                    w->utf8Bytes,
                    utf8Start,
                    utf8End,
                    buffer,
                    [](void* buf, uint32_t cp, uint32_t cluster) {
                        hb_buffer_add(static_cast<hb_buffer_t*>(buf), cp, cluster);
                    });

            // Add postcontext.
            hb_buffer_add_utf8(
                    buffer, w->utf8 + utf8End, w->utf8Bytes - utf8End, 0, 0);

            hb_direction_t direction =
                    ((curLevel & 1) == 0) ? HB_DIRECTION_LTR : HB_DIRECTION_RTL;
            hb_buffer_set_direction(buffer, direction);
            hb_buffer_set_script(buffer, hb_script_from_iso15924_tag(static_cast<hb_tag_t>(curScript)));

            hb_language_t hbLanguage = hb_language_from_string(curLang, -1);
            if (hbLanguage == HB_LANGUAGE_INVALID) {
                hbLanguage = w->shaper->fUndefinedLanguage;
            }
            hb_buffer_set_language(buffer, hbLanguage);
            hb_buffer_guess_segment_properties(buffer);

            HBFont hbFont = get_hb_face_cache().getOrCreateSubFont(curFont);
            if (!hbFont) {
                return;
            }

            STArray<32, hb_feature_t> hbFeatures;
            if (!w->rustFeatures.empty()) {
                skia_rs_shaper_hb_filter_features(
                        w->rustFeatures.data(),
                        w->rustFeatures.size(),
                        utf8Start,
                        utf8End,
                        &hbFeatures,
                        [](void* arr, SkiaRsHbFeature f) {
                            static_cast<STArray<32, hb_feature_t>*>(arr)->push_back(
                                    hb_feature_t{static_cast<hb_tag_t>(f.tag),
                                                 f.value,
                                                 f.start,
                                                 f.end});
                        });
            }

            hb_shape(hbFont.get(), buffer, hbFeatures.data(), hbFeatures.size());
            unsigned len = hb_buffer_get_length(buffer);
            if (len == 0) {
                return;
            }

            if (direction == HB_DIRECTION_RTL) {
                hb_buffer_reverse(buffer);
            }

            hb_glyph_info_t* info = hb_buffer_get_glyph_infos(buffer, nullptr);
            hb_glyph_position_t* pos = hb_buffer_get_glyph_positions(buffer, nullptr);

            AutoSTArray<32, SkGlyphID> glyphIDs(len);
            for (unsigned i = 0; i < len; i++) {
                glyphIDs[i] = static_cast<SkGlyphID>(info[i].codepoint);
            }
            AutoSTArray<32, SkRect> glyphBounds(len);
            SkPaint paint;
            curFont.getBounds(glyphIDs, glyphBounds, &paint);

            w->rawGlyphs.resize(len);
            for (unsigned i = 0; i < len; i++) {
                uint32_t mask = 0;
#if SK_HB_VERSION_CHECK(1, 5, 0)
                mask = info[i].mask;
#endif
                w->rawGlyphs[i] = SkiaRsRawHbGlyph{
                        info[i].codepoint,
                        info[i].cluster,
                        mask,
                        pos[i].x_offset,
                        pos[i].y_offset,
                        pos[i].x_advance,
                        pos[i].y_advance,
                        !glyphBounds[i].isEmpty(),
                };
            }
            *outGlyphs = w->rawGlyphs.data();
            *outGlyphCount = len;
        };

        cbs.fetch_line_breaks = [](void* c,
                                   const uint8_t* langPtr,
                                   size_t langLen,
                                   size_t utf8Offset,
                                   size_t len,
                                   const int32_t** outPtr,
                                   size_t* outCount) -> bool {
            auto* w = static_cast<WrapContext*>(c);
            SkString lang(reinterpret_cast<const char*>(langPtr), langLen);
            SkUnicodeBreak lbIter = w->shaper->fUnicode->makeBreakIterator(
                    lang.c_str(), SkUnicode::BreakType::kLines);
            if (!lbIter || !lbIter->setText(w->utf8 + utf8Offset, len)) {
                return false;
            }
            w->lineBreaks.clear();
            for (auto pos = lbIter->next(); !lbIter->isDone(); pos = lbIter->next()) {
                w->lineBreaks.push_back(pos);
            }
            *outPtr = w->lineBreaks.data();
            *outCount = w->lineBreaks.size();
            return true;
        };

        cbs.fetch_line_and_grapheme_breaks = [](void* c,
                                                const uint8_t* langPtr,
                                                size_t langLen,
                                                size_t utf8Offset,
                                                size_t len,
                                                const int32_t** outLbPtr,
                                                size_t* outLbCount,
                                                const int32_t** outGbPtr,
                                                size_t* outGbCount) -> bool {
            auto* w = static_cast<WrapContext*>(c);
            SkString lang(reinterpret_cast<const char*>(langPtr), langLen);
            if (w->needBreakIterInit || !w->cachedLang.equals(lang)) {
                w->cachedLang = lang;
                w->cachedLB = w->shaper->fUnicode->makeBreakIterator(
                        w->cachedLang.c_str(), SkUnicode::BreakType::kLines);
                if (!w->cachedLB) {
                    return false;
                }
                w->cachedGB = w->shaper->fUnicode->makeBreakIterator(
                        w->cachedLang.c_str(), SkUnicode::BreakType::kGraphemes);
                if (!w->cachedGB) {
                    return false;
                }
                w->needBreakIterInit = false;
            }
            if (!w->cachedLB->setText(w->utf8 + utf8Offset, len)) {
                return false;
            }
            if (!w->cachedGB->setText(w->utf8 + utf8Offset, len)) {
                return false;
            }

            w->lineBreaks.clear();
            if (!w->cachedLB->isDone()) {
                w->lineBreaks.push_back(w->cachedLB->current());
                for (auto pos = w->cachedLB->next(); !w->cachedLB->isDone();
                     pos = w->cachedLB->next()) {
                    w->lineBreaks.push_back(pos);
                }
            }
            w->graphemeBreaks.clear();
            if (!w->cachedGB->isDone()) {
                w->graphemeBreaks.push_back(w->cachedGB->current());
                for (auto pos = w->cachedGB->next(); !w->cachedGB->isDone();
                     pos = w->cachedGB->next()) {
                    w->graphemeBreaks.push_back(pos);
                }
            }

            *outLbPtr = w->lineBreaks.data();
            *outLbCount = w->lineBreaks.size();
            *outGbPtr = w->graphemeBreaks.data();
            *outGbCount = w->graphemeBreaks.size();
            return true;
        };

        cbs.reorder_visual =
                [](void* c, const uint8_t* levels, size_t count, int32_t* outLogicalFromVisual) {
                    auto* w = static_cast<WrapContext*>(c);
                    w->shaper->fUnicode->reorderVisual(
                            levels, static_cast<int>(count), outLogicalFromVisual);
                };

        cbs.begin_line = [](void* c) { static_cast<WrapContext*>(c)->handler->beginLine(); };

        cbs.run_info = [](void* c,
                          size_t metaId,
                          uint8_t level,
                          uint32_t sc,
                          float advX,
                          float advY,
                          size_t glyphCount,
                          size_t utf8Begin,
                          size_t utf8Size) {
            auto* w = static_cast<WrapContext*>(c);
            const auto& meta = w->metas[metaId];
            const RunHandler::RunInfo info = {
                    meta.font,
                    level,
                    sc,
                    meta.language,
                    {advX, advY},
                    glyphCount,
                    RunHandler::Range(utf8Begin, utf8Size),
            };
            w->handler->runInfo(info);
        };

        cbs.commit_run_info = [](void* c) {
            static_cast<WrapContext*>(c)->handler->commitRunInfo();
        };

        cbs.run_buffer = [](void* c,
                            size_t metaId,
                            uint8_t level,
                            uint32_t sc,
                            float advX,
                            float advY,
                            size_t glyphCount,
                            size_t utf8Begin,
                            size_t utf8Size,
                            uint16_t** outGlyphs,
                            float** outPositions,
                            float** outOffsets,
                            uint32_t** outClusters,
                            float* outPointX,
                            float* outPointY) {
            auto* w = static_cast<WrapContext*>(c);
            const auto& meta = w->metas[metaId];
            const RunHandler::RunInfo info = {
                    meta.font,
                    level,
                    sc,
                    meta.language,
                    {advX, advY},
                    glyphCount,
                    RunHandler::Range(utf8Begin, utf8Size),
            };
            const auto buf = w->handler->runBuffer(info);
            SkASSERT(glyphCount == 0 || buf.glyphs);
            SkASSERT(glyphCount == 0 || buf.positions);
            *outGlyphs = buf.glyphs;
            *outPositions = reinterpret_cast<float*>(buf.positions);
            *outOffsets = reinterpret_cast<float*>(buf.offsets);
            *outClusters = buf.clusters;
            *outPointX = buf.point.fX;
            *outPointY = buf.point.fY;
        };

        cbs.commit_run_buffer = [](void* c,
                                   size_t metaId,
                                   uint8_t level,
                                   uint32_t sc,
                                   float advX,
                                   float advY,
                                   size_t glyphCount,
                                   size_t utf8Begin,
                                   size_t utf8Size) {
            auto* w = static_cast<WrapContext*>(c);
            const auto& meta = w->metas[metaId];
            const RunHandler::RunInfo info = {
                    meta.font,
                    level,
                    sc,
                    meta.language,
                    {advX, advY},
                    glyphCount,
                    RunHandler::Range(utf8Begin, utf8Size),
            };
            w->handler->commitRunBuffer(info);
        };

        cbs.commit_line = [](void* c) { static_cast<WrapContext*>(c)->handler->commitLine(); };

        skia_rs_shaper_hb_wrap(
                static_cast<uint32_t>(fMode), opts.width, opts.tracking, &cbs);
    }

    sk_sp<SkUnicode> fUnicode;
    const sk_sp<SkFontMgr> fFontMgr;
    HBBuffer fBuffer;
    hb_language_t fUndefinedLanguage;
    Mode fMode;
};

}  // namespace

#if !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)

std::unique_ptr<SkShaper::ScriptRunIterator>
SkShaper::MakeHbIcuScriptRunIterator(const char* utf8, size_t utf8Bytes) {
    return SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes);
}

std::unique_ptr<SkShaper::ScriptRunIterator>
SkShaper::MakeSkUnicodeHbScriptRunIterator(const char* utf8, size_t utf8Bytes) {
    return SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes);
}

std::unique_ptr<SkShaper::ScriptRunIterator>
SkShaper::MakeSkUnicodeHbScriptRunIterator(const char* utf8,
                                           size_t utf8Bytes,
                                           SkFourByteTag script) {
    return SkShapers::HB::ScriptRunIterator(utf8, utf8Bytes, script);
}

std::unique_ptr<SkShaper> SkShaper::MakeShaperDrivenWrapper(sk_sp<SkFontMgr> fontmgr) {
    return SkShapers::HB::ShaperDrivenWrapper(skshaper_get_unicode(), std::move(fontmgr));
}

std::unique_ptr<SkShaper> SkShaper::MakeShapeThenWrap(sk_sp<SkFontMgr> fontmgr) {
    return SkShapers::HB::ShapeThenWrap(skshaper_get_unicode(), std::move(fontmgr));
}

void SkShaper::PurgeHarfBuzzCache() {
    SkShapers::HB::PurgeCaches();
}

#endif  // !defined(SK_DISABLE_LEGACY_SKSHAPER_FUNCTIONS)

namespace SkShapers::HB {

std::unique_ptr<SkShaper> ShaperDrivenWrapper(sk_sp<SkUnicode> unicode,
                                              sk_sp<SkFontMgr> fallback) {
    if (!unicode) {
        return nullptr;
    }
    HBBuffer buffer(hb_buffer_create());
    if (!buffer) {
        SkDEBUGF("Could not create hb_buffer");
        return nullptr;
    }
    return std::make_unique<::ShaperHarfBuzz>(std::move(unicode),
                                              std::move(buffer),
                                              std::move(fallback),
                                              ::ShaperHarfBuzz::Mode::kShaperDrivenWrapper);
}

std::unique_ptr<SkShaper> ShapeThenWrap(sk_sp<SkUnicode> unicode, sk_sp<SkFontMgr> fallback) {
    if (!unicode) {
        return nullptr;
    }
    HBBuffer buffer(hb_buffer_create());
    if (!buffer) {
        SkDEBUGF("Could not create hb_buffer");
        return nullptr;
    }
    return std::make_unique<::ShaperHarfBuzz>(std::move(unicode),
                                              std::move(buffer),
                                              std::move(fallback),
                                              ::ShaperHarfBuzz::Mode::kShapeThenWrap);
}

std::unique_ptr<SkShaper> ShapeDontWrapOrReorder(sk_sp<SkUnicode> unicode,
                                                 sk_sp<SkFontMgr> fallback) {
    if (!unicode) {
        return nullptr;
    }
    HBBuffer buffer(hb_buffer_create());
    if (!buffer) {
        SkDEBUGF("Could not create hb_buffer");
        return nullptr;
    }
    return std::make_unique<::ShaperHarfBuzz>(std::move(unicode),
                                              std::move(buffer),
                                              std::move(fallback),
                                              ::ShaperHarfBuzz::Mode::kShapeDontWrapOrReorder);
}

std::unique_ptr<SkShaper::ScriptRunIterator> ScriptRunIterator(const char* utf8,
                                                               size_t utf8Bytes) {
    return std::make_unique<RustUnicodeHbScriptRunIterator>(utf8, utf8Bytes, HB_SCRIPT_UNKNOWN);
}

std::unique_ptr<SkShaper::ScriptRunIterator> ScriptRunIterator(const char* utf8,
                                                               size_t utf8Bytes,
                                                               SkFourByteTag script) {
    return std::make_unique<RustUnicodeHbScriptRunIterator>(
            utf8, utf8Bytes, hb_script_from_iso15924_tag(static_cast<hb_tag_t>(script)));
}

void PurgeCaches() {
    get_hb_face_cache().reset();
}

}  // namespace SkShapers::HB

#endif  // defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
