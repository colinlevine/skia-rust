/*
 * Thin C++ bridge delegating SkUnicode_client break/flag logic to safe Rust
 * (`skia-rs-opt-backends`).
 *
 * Replaces:
 * - modules/skunicode/src/SkUnicode_client.cpp
 */

#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "modules/skunicode/include/SkUnicode_client.h"
#include "modules/skunicode/src/SkBidiFactory_icu_subset.h"
#include "modules/skunicode/src/SkUnicode_hardcoded.h"
#include "modules/skunicode/src/SkUnicode_icu_bidi.h"
#include "src/core/SkBitmaskEnum.h"
#include "src/rust_bridge/gen/skia_rs_opt_backends.h"

#include <cstdint>
#include <memory>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

std::vector<OptBackendsClientLineBreak> to_ffi_line_breaks(
        const std::vector<SkUnicode::LineBreakBefore>& lbs) {
    std::vector<OptBackendsClientLineBreak> out;
    out.reserve(lbs.size());
    for (const auto& lb : lbs) {
        out.push_back({lb.pos, lb.breakType == SkUnicode::LineBreakType::kHardLineBreak});
    }
    return out;
}

}  // namespace

class SkUnicode_client : public SkUnicodeHardCodedCharProperties {
public:
    struct Data {
        SkSpan<const char> fText8;
        SkSpan<const char16_t> fText16;
        std::vector<Position> fWords;
        std::vector<SkUnicode::Position> fGraphemeBreaks;
        std::vector<SkUnicode::LineBreakBefore> fLineBreaks;
        Data(SkSpan<char> text,
             std::vector<SkUnicode::Position> words,
             std::vector<SkUnicode::Position> graphemeBreaks,
             std::vector<SkUnicode::LineBreakBefore> lineBreaks)
                : fText8(text)
                , fText16(SkSpan<const char16_t>(nullptr, 0))
                , fWords(std::move(words))
                , fGraphemeBreaks(std::move(graphemeBreaks))
                , fLineBreaks(std::move(lineBreaks)) {}

        void reset() {
            fText8 = SkSpan<const char>(nullptr, 0);
            fText16 = SkSpan<const char16_t>(nullptr, 0);
            fGraphemeBreaks.clear();
            fLineBreaks.clear();
        }
    };

    SkUnicode_client() = delete;
    SkUnicode_client(SkSpan<char> text,
                     std::vector<SkUnicode::Position> words,
                     std::vector<SkUnicode::Position> graphemeBreaks,
                     std::vector<SkUnicode::LineBreakBefore> lineBreaks)
            : fData(std::make_shared<Data>(text,
                                           std::move(words),
                                           std::move(graphemeBreaks),
                                           std::move(lineBreaks))) {}

    ~SkUnicode_client() override = default;

    void reset() { fData->reset(); }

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

    bool getUtf8Words(const char /*utf8*/[],
                      int /*utf8Units*/,
                      const char* /*locale*/,
                      std::vector<Position>* /*results*/) override {
        SkDEBUGF("Method 'getUtf8Words' is not implemented\n");
        return false;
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
                              TArray<SkUnicode::CodeUnitFlags, true>* results) override {
        results->clear();
        results->push_back_n(utf8Units + 1, CodeUnitFlags::kNoCodeUnitFlag);
        auto lbs = to_ffi_line_breaks(fData->fLineBreaks);
        static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t));
        skia_rs_opt_unicode_compute_utf8_flags_client(
                reinterpret_cast<uint8_t*>(utf8),
                static_cast<size_t>(utf8Units),
                replaceTabs,
                lbs.data(), lbs.size(),
                fData->fGraphemeBreaks.data(), fData->fGraphemeBreaks.size(),
                reinterpret_cast<uint32_t*>(results->data()));
        return true;
    }

    bool computeCodeUnitFlags(char16_t utf16[],
                              int utf16Units,
                              bool /*replaceTabs*/,
                              TArray<SkUnicode::CodeUnitFlags, true>* results) override {
        results->clear();
        results->push_back_n(utf16Units + 1, CodeUnitFlags::kNoCodeUnitFlag);
        auto lbs = to_ffi_line_breaks(fData->fLineBreaks);
        static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t));
        skia_rs_opt_unicode_compute_utf16_flags_client(
                reinterpret_cast<const uint16_t*>(utf16),
                static_cast<size_t>(utf16Units),
                lbs.data(), lbs.size(),
                fData->fGraphemeBreaks.data(), fData->fGraphemeBreaks.size(),
                reinterpret_cast<uint32_t*>(results->data()));
        return true;
    }

    bool getWords(const char /*utf8*/[],
                  int /*utf8Units*/,
                  const char* /*locale*/,
                  std::vector<Position>* results) override {
        *results = fData->fWords;
        return true;
    }

    SkString toUpper(const SkString& str) override { return this->toUpper(str, nullptr); }

    SkString toUpper(const SkString& /*str*/, const char* /*locale*/) override {
        return SkString(fData->fText8.data(), fData->fText8.size());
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
    friend class SkBreakIterator_client;

    std::shared_ptr<Data> fData;
    sk_sp<SkBidiFactory> fBidiFact = sk_make_sp<SkBidiSubsetFactory>();
};

class SkBreakIterator_client : public SkBreakIterator {
    std::shared_ptr<SkUnicode_client::Data> fData;
    OptBackendsClientBreakIter* fRustIter = nullptr;

public:
    explicit SkBreakIterator_client(std::shared_ptr<SkUnicode_client::Data> data)
            : fData(std::move(data)) {
        auto lbs = to_ffi_line_breaks(fData->fLineBreaks);
        fRustIter = skia_rs_opt_unicode_client_break_create(lbs.data(), lbs.size());
    }
    ~SkBreakIterator_client() override {
        skia_rs_opt_unicode_client_break_destroy(fRustIter);
    }
    Position first() override { return skia_rs_opt_unicode_client_break_first(fRustIter); }
    Position current() override { return skia_rs_opt_unicode_client_break_current(fRustIter); }
    Position next() override { return skia_rs_opt_unicode_client_break_next(fRustIter); }
    Status status() override { return skia_rs_opt_unicode_client_break_status(fRustIter); }
    bool isDone() override { return skia_rs_opt_unicode_client_break_is_done(fRustIter); }
    bool setText(const char utftext8[], int utf8Units) override {
        SkASSERT(utftext8 >= fData->fText8.data() &&
                 utf8Units <= SkToS16(fData->fText8.size()));
        size_t start = static_cast<size_t>(utftext8 - fData->fText8.data());
        skia_rs_opt_unicode_client_break_set_range(fRustIter, start, static_cast<size_t>(utf8Units));
        return true;
    }
    bool setText(const char16_t utftext16[], int utf16Units) override {
        SkASSERT(utftext16 >= fData->fText16.data() &&
                 utf16Units <= SkToS16(fData->fText16.size()));
        size_t start = static_cast<size_t>(utftext16 - fData->fText16.data());
        skia_rs_opt_unicode_client_break_set_range(fRustIter, start, static_cast<size_t>(utf16Units));
        return true;
    }
};

std::unique_ptr<SkBidiIterator> SkUnicode_client::makeBidiIterator(const uint16_t text[],
                                                                   int count,
                                                                   SkBidiIterator::Direction dir) {
    return fBidiFact->MakeIterator(text, count, dir);
}
std::unique_ptr<SkBidiIterator> SkUnicode_client::makeBidiIterator(const char text[],
                                                                   int count,
                                                                   SkBidiIterator::Direction dir) {
    return fBidiFact->MakeIterator(text, count, dir);
}
std::unique_ptr<SkBreakIterator> SkUnicode_client::makeBreakIterator(const char /*locale*/[],
                                                                     BreakType /*breakType*/) {
    return std::make_unique<SkBreakIterator_client>(fData);
}
std::unique_ptr<SkBreakIterator> SkUnicode_client::makeBreakIterator(BreakType /*breakType*/) {
    return std::make_unique<SkBreakIterator_client>(fData);
}

namespace SkUnicodes::Client {
sk_sp<SkUnicode> Make(SkSpan<char> text,
                      std::vector<SkUnicode::Position> words,
                      std::vector<SkUnicode::Position> graphemeBreaks,
                      std::vector<SkUnicode::LineBreakBefore> lineBreaks) {
    return sk_make_sp<SkUnicode_client>(
            text, std::move(words), std::move(graphemeBreaks), std::move(lineBreaks));
}
}  // namespace SkUnicodes::Client
