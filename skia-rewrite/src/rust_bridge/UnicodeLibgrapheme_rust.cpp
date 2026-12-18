/*
 * Thin C++ bridge delegating SkUnicode_libgrapheme hard-break classification,
 * character flag marking, UTF-8->UTF-16 word mapping, word-break state machine,
 * and break iterator state to safe Rust (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - modules/skunicode/src/SkUnicode_libgrapheme.cpp
 */

#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTArray.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "modules/skunicode/include/SkUnicode_libgrapheme.h"
#include "modules/skunicode/src/SkBidiFactory_icu_subset.h"
#include "modules/skunicode/src/SkUnicode_hardcoded.h"
#include "modules/skunicode/src/SkUnicode_icu_bidi.h"
#include "src/core/SkBitmaskEnum.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"

extern "C" {
#include <grapheme.h>
}

#include <memory>
#include <vector>

using namespace skia_private;

class SkUnicode_libgrapheme : public SkUnicodeHardCodedCharProperties {
public:
    SkUnicode_libgrapheme() {}
    ~SkUnicode_libgrapheme() override = default;

    std::unique_ptr<SkBidiIterator> makeBidiIterator(const uint16_t text[],
                                                     int count,
                                                     SkBidiIterator::Direction dir) override;
    std::unique_ptr<SkBidiIterator> makeBidiIterator(const char text[],
                                                     int count,
                                                     SkBidiIterator::Direction dir) override;
    std::unique_ptr<SkBreakIterator> makeBreakIterator(const char locale[],
                                                       BreakType breakType) override;
    std::unique_ptr<SkBreakIterator> makeBreakIterator(BreakType breakType) override;

    bool getBidiRegions(const char utf8[],
                        int utf8Units,
                        TextDirection dir,
                        std::vector<BidiRegion>* results) override {
        return fBidiFact->ExtractBidi(utf8, utf8Units, dir, results);
    }

    bool getSentences(const char /*utf8*/[],
                      int /*utf8Units*/,
                      const char* /*locale*/,
                      std::vector<SkUnicode::Position>* /*results*/) override {
        SkDEBUGF("Method 'getSentences' is not implemented\n");
        return false;
    }

    bool computeCodeUnitFlags(char utf8[],
                              int utf8Units,
                              bool replaceTabs,
                              skia_private::TArray<SkUnicode::CodeUnitFlags, true>* results) override {
        results->clear();
        results->push_back_n(utf8Units + 1, CodeUnitFlags::kNoCodeUnitFlag);

        size_t lineBreak = 0;
        (*results)[lineBreak] |= CodeUnitFlags::kSoftLineBreakBefore;
        while (lineBreak < SkToSizeT(utf8Units)) {
            const size_t segmentStart = lineBreak;
            lineBreak += grapheme_next_line_break_utf8(utf8 + lineBreak, utf8Units - lineBreak);
            bool isHard = skia_rs_opt_unicode_libgrapheme_ends_hard_break(
                    reinterpret_cast<const uint8_t*>(utf8),
                    static_cast<size_t>(utf8Units),
                    segmentStart,
                    lineBreak);
            (*results)[lineBreak] |= isHard ? CodeUnitFlags::kHardLineBreakBefore
                                            : CodeUnitFlags::kSoftLineBreakBefore;
        }
        (*results)[utf8Units] |= CodeUnitFlags::kSoftLineBreakBefore;

        size_t graphemeBreak = 0;
        (*results)[graphemeBreak] |= CodeUnitFlags::kGraphemeStart;
        while (graphemeBreak < SkToSizeT(utf8Units)) {
            graphemeBreak += grapheme_next_character_break_utf8(
                    utf8 + graphemeBreak, utf8Units - graphemeBreak);
            (*results)[graphemeBreak] |= CodeUnitFlags::kGraphemeStart;
        }

        static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t));
        skia_rs_opt_unicode_libgrapheme_mark_characters(
                reinterpret_cast<uint8_t*>(utf8),
                static_cast<size_t>(utf8Units),
                replaceTabs,
                reinterpret_cast<uint32_t*>(results->data()));
        return true;
    }

    bool computeCodeUnitFlags(char16_t /*utf16*/[],
                              int /*utf16Units*/,
                              bool /*replaceTabs*/,
                              skia_private::TArray<SkUnicode::CodeUnitFlags, true>* /*results*/) override {
        SkASSERT(false);
        return false;
    }

    bool getWords(const char utf8[],
                  int utf8Units,
                  const char* /*locale*/,
                  std::vector<Position>* results) override {
        std::vector<size_t> utf8Breaks;
        size_t wordBreak = 0;
        while (wordBreak < SkToSizeT(utf8Units)) {
            wordBreak += grapheme_next_word_break_utf8(utf8 + wordBreak, utf8Units - wordBreak);
            utf8Breaks.push_back(wordBreak);
        }
        std::vector<size_t> utf16Breaks(utf8Breaks.size());
        if (!skia_rs_opt_unicode_libgrapheme_map_words_to_utf16(
                    reinterpret_cast<const uint8_t*>(utf8),
                    static_cast<size_t>(utf8Units),
                    utf8Breaks.data(),
                    utf8Breaks.size(),
                    utf16Breaks.data())) {
            return false;
        }
        for (size_t pos : utf16Breaks) {
            results->emplace_back(pos);
        }
        return true;
    }

    bool getUtf8Words(const char utf8[],
                      int utf8Units,
                      const char* /*locale*/,
                      std::vector<Position>* results) override {
        std::vector<size_t> lineBreaks;
        size_t lineBreak = 0;
        while (lineBreak < SkToSizeT(utf8Units)) {
            lineBreak += grapheme_next_line_break_utf8(utf8 + lineBreak, utf8Units - lineBreak);
            lineBreaks.push_back(lineBreak);
        }
        OptBackendsUsizeVec words = skia_rs_opt_unicode_libgrapheme_compute_utf8_words(
                reinterpret_cast<const uint8_t*>(utf8),
                static_cast<size_t>(utf8Units),
                lineBreaks.data(),
                lineBreaks.size());
        for (size_t i = 0; i < words.len; ++i) {
            results->emplace_back(words.ptr[i]);
        }
        skia_rs_opt_free_usizes(words);
        return true;
    }

    SkString toUpper(const SkString& str) override { return this->toUpper(str, nullptr); }

    SkString toUpper(const SkString& str, const char* /*locale*/) override {
        SkString res(" ", str.size());
        grapheme_to_uppercase_utf8(str.data(), str.size(), res.data(), res.size());
        return res;
    }

    void reorderVisual(const BidiLevel runLevels[],
                       int levelsCount,
                       int32_t logicalFromVisual[]) override {
        if (!skia_rs_opt_unicode_bidi_subset_should_reorder(levelsCount, runLevels != nullptr)) {
            return;
        }
        fBidiFact->bidi_reorderVisual(runLevels, levelsCount, logicalFromVisual);
    }

private:
    friend class SkBreakIterator_libgrapheme;
    sk_sp<SkBidiFactory> fBidiFact = sk_make_sp<SkBidiSubsetFactory>();
};

class SkBreakIterator_libgrapheme : public SkBreakIterator {
    SkUnicode_libgrapheme* fUnicode;
    OptBackendsLibgraphemeBreakIter* fRustIter = nullptr;

public:
    explicit SkBreakIterator_libgrapheme(SkUnicode_libgrapheme* unicode)
            : fUnicode(unicode), fRustIter(skia_rs_opt_unicode_libgrapheme_break_create()) {}
    ~SkBreakIterator_libgrapheme() override {
        skia_rs_opt_unicode_libgrapheme_break_destroy(fRustIter);
    }
    Position first() override { return skia_rs_opt_unicode_libgrapheme_break_first(fRustIter); }
    Position current() override { return skia_rs_opt_unicode_libgrapheme_break_current(fRustIter); }
    Position next() override { return skia_rs_opt_unicode_libgrapheme_break_next(fRustIter); }
    Status status() override { return skia_rs_opt_unicode_libgrapheme_break_status(fRustIter); }
    bool isDone() override { return skia_rs_opt_unicode_libgrapheme_break_is_done(fRustIter); }
    bool setText(const char utftext8[], int utf8Units) override {
        std::vector<OptBackendsClientLineBreak> lbs;
        for (size_t pos = 0; pos < SkToSizeT(utf8Units);) {
            pos += grapheme_next_line_break_utf8(utftext8 + pos, utf8Units - pos);
            auto codePoint = utftext8[pos];
            lbs.push_back({pos, fUnicode->isHardBreak(codePoint)});
        }
        skia_rs_opt_unicode_libgrapheme_break_reset(fRustIter, lbs.data(), lbs.size());
        return true;
    }
    bool setText(const char16_t /*utftext16*/[], int /*utf16Units*/) override {
        SkASSERT(false);
        return false;
    }
};

std::unique_ptr<SkBidiIterator> SkUnicode_libgrapheme::makeBidiIterator(
        const uint16_t text[], int count, SkBidiIterator::Direction dir) {
    return fBidiFact->MakeIterator(text, count, dir);
}
std::unique_ptr<SkBidiIterator> SkUnicode_libgrapheme::makeBidiIterator(
        const char text[], int count, SkBidiIterator::Direction dir) {
    return fBidiFact->MakeIterator(text, count, dir);
}
std::unique_ptr<SkBreakIterator> SkUnicode_libgrapheme::makeBreakIterator(
        const char /*locale*/[], BreakType /*breakType*/) {
    return std::make_unique<SkBreakIterator_libgrapheme>(this);
}
std::unique_ptr<SkBreakIterator> SkUnicode_libgrapheme::makeBreakIterator(BreakType /*breakType*/) {
    return std::make_unique<SkBreakIterator_libgrapheme>(this);
}

namespace SkUnicodes::Libgrapheme {
sk_sp<SkUnicode> Make() { return sk_make_sp<SkUnicode_libgrapheme>(); }
}  // namespace SkUnicodes::Libgrapheme
