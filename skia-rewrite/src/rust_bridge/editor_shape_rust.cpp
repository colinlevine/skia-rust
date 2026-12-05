/*
 * Copyright 2026 Google LLC
 *
 * Use of this source code is governed by a BSD-style license that can be
 * found in the LICENSE file.
 */

// Thin C++ bridge for P5.12 (`//modules/skplaintexteditor:shape`) delegating all
// `RunHandler` state transitions, line-break offset accumulation, glyph selection-box
// geometry, and per-character cursor-box computation to safe Rust (`skia-rs-editor`
// via `skia-rs-ffi/src/editor.rs`).

#include "modules/skplaintexteditor/src/shape.h"

#include "include/core/SkFont.h"
#include "include/core/SkFontMetrics.h"
#include "include/core/SkFontMgr.h"
#include "include/core/SkPoint.h"
#include "include/core/SkRect.h"
#include "include/core/SkRefCnt.h"
#include "include/core/SkScalar.h"
#include "include/core/SkString.h"
#include "include/core/SkTextBlob.h"
#include "include/core/SkTypes.h"
#include "modules/skplaintexteditor/src/word_boundaries.h"
#include "modules/skshaper/include/SkShaper.h"

#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
#include "modules/skshaper/include/SkShaper_harfbuzz.h"
#include "modules/skshaper/include/SkShaper_skunicode.h"
#include "modules/skunicode/include/SkUnicode.h"
#else
class SkUnicode;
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

#include <cstddef>
#include <cstdint>
#include <cstring>
#include <memory>
#include <vector>

using namespace SkPlainTextEditor;

extern "C" {

struct SkiaRsEditorRunHandlerState;

struct SkiaRsEditorPoint {
    float x;
    float y;
};

struct SkiaRsEditorRect {
    float left;
    float top;
    float right;
    float bottom;
};

struct SkiaRsEditorFontMetrics {
    float ascent;
    float descent;
    float leading;
};

struct SkiaRsEditorRunBufferPrep {
    int32_t glyph_count;
    int32_t utf8_range_size;
    SkiaRsEditorPoint position;
};

struct SkiaRsEditorSizes {
    size_t* ptr;
    size_t len;
    size_t cap;
};

bool skia_rs_editor_shape_validate_utf8(const uint8_t* utf8_ptr, size_t utf8_len);

SkiaRsEditorRunHandlerState* skia_rs_editor_shape_run_handler_new();
void skia_rs_editor_shape_run_handler_free(SkiaRsEditorRunHandlerState* ptr);
void skia_rs_editor_shape_run_handler_begin_line(SkiaRsEditorRunHandlerState* ptr);
void skia_rs_editor_shape_run_handler_run_info(SkiaRsEditorRunHandlerState* ptr,
                                               SkiaRsEditorFontMetrics metrics);
void skia_rs_editor_shape_run_handler_commit_run_info(SkiaRsEditorRunHandlerState* ptr);
SkiaRsEditorRunBufferPrep skia_rs_editor_shape_run_handler_prepare_run_buffer(
        SkiaRsEditorRunHandlerState* ptr,
        size_t glyph_count,
        size_t utf8_range_begin,
        size_t utf8_range_size);
void skia_rs_editor_shape_run_handler_commit_run_buffer(SkiaRsEditorRunHandlerState* ptr,
                                                        size_t utf8_range_end,
                                                        SkiaRsEditorPoint advance,
                                                        uint32_t* clusters_ptr,
                                                        size_t clusters_len);
void skia_rs_editor_shape_run_handler_commit_line(SkiaRsEditorRunHandlerState* ptr);
SkiaRsEditorPoint skia_rs_editor_shape_run_handler_end_point(
        const SkiaRsEditorRunHandlerState* ptr);
SkiaRsEditorRect skia_rs_editor_shape_run_handler_final_rect(
        const SkiaRsEditorRunHandlerState* ptr,
        float font_size,
        SkiaRsEditorFontMetrics fallback_metrics);
SkiaRsEditorSizes skia_rs_editor_shape_run_handler_finish_line_breaks(
        const SkiaRsEditorRunHandlerState* ptr);
int32_t skia_rs_editor_shape_run_handler_vertical_advance(
        const SkiaRsEditorRunHandlerState* ptr,
        float font_spacing,
        bool has_text);
void skia_rs_editor_free_sizes(SkiaRsEditorSizes buf);

void skia_rs_editor_shape_init_unset_bounds(SkiaRsEditorRect* out_rects, size_t len);
void skia_rs_editor_shape_set_character_bounds(const uint8_t* utf8_ptr,
                                               size_t utf8_len,
                                               size_t utf8_text_bytes,
                                               const SkiaRsEditorPoint* positions_ptr,
                                               const float* advances_ptr,
                                               const uint32_t* clusters_ptr,
                                               size_t glyph_count,
                                               float ascent,
                                               float descent,
                                               SkiaRsEditorRect* cursors_ptr,
                                               size_t cursors_len);

}  // extern "C"

static_assert(sizeof(SkPoint) == sizeof(SkiaRsEditorPoint) &&
                      offsetof(SkPoint, fX) == offsetof(SkiaRsEditorPoint, x) &&
                      offsetof(SkPoint, fY) == offsetof(SkiaRsEditorPoint, y),
              "SkPoint and SkiaRsEditorPoint layouts must match");
static_assert(sizeof(SkRect) == sizeof(SkiaRsEditorRect) &&
                      offsetof(SkRect, fLeft) == offsetof(SkiaRsEditorRect, left) &&
                      offsetof(SkRect, fTop) == offsetof(SkiaRsEditorRect, top) &&
                      offsetof(SkRect, fRight) == offsetof(SkiaRsEditorRect, right) &&
                      offsetof(SkRect, fBottom) == offsetof(SkiaRsEditorRect, bottom),
              "SkRect and SkiaRsEditorRect layouts must match");

namespace {

#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
sk_sp<SkUnicode> get_unicode() {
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
#endif

class RunHandler final : public SkShaper::RunHandler {
public:
    RunHandler(const char* utf8Text, size_t utf8Len)
            : fState(skia_rs_editor_shape_run_handler_new())
            , fUtf8Text(utf8Text)
            , fUtf8TotalLen(utf8Len) {}

    ~RunHandler() override {
        skia_rs_editor_shape_run_handler_free(fState);
    }

    void setGlyphBoundsTarget(SkRect* bounds, size_t len) {
        fGlyphBounds = bounds;
        fGlyphBoundsLen = len;
    }

    sk_sp<SkTextBlob> makeBlob() { return fBuilder.make(); }

    void beginLine() override {
        skia_rs_editor_shape_run_handler_begin_line(fState);
    }

    void runInfo(const RunInfo& info) override {
        SkFontMetrics metrics;
        info.fFont.getMetrics(&metrics);
        skia_rs_editor_shape_run_handler_run_info(
                fState, {metrics.fAscent, metrics.fDescent, metrics.fLeading});
    }

    void commitRunInfo() override {
        skia_rs_editor_shape_run_handler_commit_run_info(fState);
    }

    SkShaper::RunHandler::Buffer runBuffer(const RunInfo& info) override {
        SkiaRsEditorRunBufferPrep prep = skia_rs_editor_shape_run_handler_prepare_run_buffer(
                fState, info.glyphCount, info.utf8Range.begin(), info.utf8Range.size());

        const auto& runBuffer =
                fBuilder.allocRunTextPos(info.fFont, prep.glyph_count, prep.utf8_range_size);
        fCurrentGlyphs = runBuffer.glyphs;
        fCurrentPoints = runBuffer.points();

        if (runBuffer.utf8text && fUtf8Text) {
            std::memcpy(runBuffer.utf8text,
                        fUtf8Text + info.utf8Range.begin(),
                        static_cast<size_t>(prep.utf8_range_size));
        }
        fClusters = runBuffer.clusters;
        fGlyphCount = prep.glyph_count;

        return {runBuffer.glyphs,
                runBuffer.points(),
                nullptr,
                runBuffer.clusters,
                SkPoint{prep.position.x, prep.position.y}};
    }

    void commitRunBuffer(const RunInfo& info) override {
        if (fGlyphBounds && info.glyphCount > 0) {
            SkFontMetrics metrics;
            info.fFont.getMetrics(&metrics);
            std::vector<float> advances(info.glyphCount);
            info.fFont.getWidths({fCurrentGlyphs, info.glyphCount},
                                 {advances.data(), info.glyphCount});
            skia_rs_editor_shape_set_character_bounds(
                    reinterpret_cast<const uint8_t*>(fUtf8Text),
                    fUtf8TotalLen,
                    info.utf8Range.end(),
                    reinterpret_cast<const SkiaRsEditorPoint*>(fCurrentPoints),
                    advances.data(),
                    fClusters,
                    info.glyphCount,
                    metrics.fAscent,
                    metrics.fDescent,
                    reinterpret_cast<SkiaRsEditorRect*>(fGlyphBounds),
                    fGlyphBoundsLen);
        }
        skia_rs_editor_shape_run_handler_commit_run_buffer(
                fState,
                info.utf8Range.end(),
                {info.fAdvance.fX, info.fAdvance.fY},
                fClusters,
                fGlyphCount > 0 ? static_cast<size_t>(fGlyphCount) : 0);
    }

    void commitLine() override {
        skia_rs_editor_shape_run_handler_commit_line(fState);
    }

    std::vector<size_t> finishLineBreakOffsets() const {
        SkiaRsEditorSizes raw = skia_rs_editor_shape_run_handler_finish_line_breaks(fState);
        std::vector<size_t> out;
        if (raw.ptr && raw.len > 0) {
            out.assign(raw.ptr, raw.ptr + raw.len);
        }
        skia_rs_editor_free_sizes(raw);
        return out;
    }

    SkRect finalRect(const SkFont& font) const {
        SkFontMetrics metrics;
        font.getMetrics(&metrics);
        SkiaRsEditorRect r = skia_rs_editor_shape_run_handler_final_rect(
                fState, font.getSize(), {metrics.fAscent, metrics.fDescent, metrics.fLeading});
        return SkRect{r.left, r.top, r.right, r.bottom};
    }

    int verticalAdvance(float fontSpacing, bool hasText) const {
        return skia_rs_editor_shape_run_handler_vertical_advance(fState, fontSpacing, hasText);
    }

private:
    SkiaRsEditorRunHandlerState* fState = nullptr;
    SkTextBlobBuilder fBuilder;
    const SkGlyphID* fCurrentGlyphs = nullptr;
    const SkPoint* fCurrentPoints = nullptr;
    SkRect* fGlyphBounds = nullptr;
    size_t fGlyphBoundsLen = 0;
    const char* const fUtf8Text;
    const size_t fUtf8TotalLen;
    uint32_t* fClusters = nullptr;
    int32_t fGlyphCount = 0;
};

}  // namespace

ShapeResult SkPlainTextEditor::Shape(const char* utf8Text,
                                     size_t textByteLen,
                                     const SkFont& font,
                                     sk_sp<SkFontMgr> fontMgr,
                                     const char* locale,
                                     float width) {
    ShapeResult result;
    if (!skia_rs_editor_shape_validate_utf8(
                reinterpret_cast<const uint8_t*>(utf8Text), textByteLen)) {
        utf8Text = nullptr;
        textByteLen = 0;
    }

    std::unique_ptr<SkShaper> shaper = nullptr;
#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
    auto unicode = get_unicode();
    shaper = SkShapers::HB::ShaperDrivenWrapper(unicode, fontMgr);
#else
    shaper = SkShapers::Primitive::PrimitiveText();
#endif
    SkASSERT(shaper);

    float spacing = font.getSpacing();
    RunHandler runHandler(utf8Text, textByteLen);
    if (textByteLen) {
        result.glyphBounds.resize(textByteLen);
        skia_rs_editor_shape_init_unset_bounds(
                reinterpret_cast<SkiaRsEditorRect*>(result.glyphBounds.data()),
                result.glyphBounds.size());
        runHandler.setGlyphBoundsTarget(result.glyphBounds.data(), result.glyphBounds.size());

        static constexpr uint8_t kBidiLevelLTR = 0;
        std::unique_ptr<SkShaper::BiDiRunIterator> bidi = nullptr;
#if defined(SK_SHAPER_HARFBUZZ_AVAILABLE) && defined(SK_SHAPER_UNICODE_AVAILABLE)
        bidi = SkShapers::unicode::BidiRunIterator(unicode, utf8Text, textByteLen, kBidiLevelLTR);
#endif
        if (!bidi) {
            bidi = std::make_unique<SkShaper::TrivialBiDiRunIterator>(kBidiLevelLTR, textByteLen);
        }
        SkASSERT(bidi);

        std::unique_ptr<SkShaper::LanguageRunIterator> language =
                SkShaper::MakeStdLanguageRunIterator(utf8Text, textByteLen);
        SkASSERT(language);

        std::unique_ptr<SkShaper::ScriptRunIterator> script =
                SkShaper::MakeScriptRunIterator(
                        utf8Text, textByteLen, SkSetFourByteTag('Z', 'z', 'z', 'z'));
        SkASSERT(script);

        std::unique_ptr<SkShaper::FontRunIterator> fontRuns =
                SkShaper::MakeFontMgrRunIterator(utf8Text, textByteLen, font, fontMgr);
        SkASSERT(fontRuns);

        shaper->shape(utf8Text,
                      textByteLen,
                      *fontRuns,
                      *bidi,
                      *script,
                      *language,
                      nullptr,
                      0,
                      width,
                      &runHandler);

        result.lineBreakOffsets = runHandler.finishLineBreakOffsets();
        result.blob = runHandler.makeBlob();
    }

    result.glyphBounds.push_back(runHandler.finalRect(font));
    result.verticalAdvance = runHandler.verticalAdvance(spacing, textByteLen != 0);
    result.wordBreaks = GetUtf8WordBoundaries(utf8Text, textByteLen, locale);
    return result;
}
