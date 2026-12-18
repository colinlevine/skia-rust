/*
 * Safe Rust thin bridge for `modules/skunicode/src/SkUnicode_apple.cpp`
 * (Phase 6B.9 `skia-rs-apple-ports`).
 */

#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTo.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "modules/skunicode/include/SkUnicode_apple.h"
#include "modules/skunicode/src/SkBidiFactory_icu_subset.h"
#include "modules/skunicode/src/SkUnicode_hardcoded.h"
#include "modules/skunicode/src/SkUnicode_icu_bidi.h"
#include "src/core/SkBitmaskEnum.h"
#include "src/rust_bridge/gen/skia_rs_apple_ports.h"
#include "src/utils/mac/SkUniqueCFRef.h"

#include <CoreFoundation/CoreFoundation.h>

#include <algorithm>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <string>
#include <utility>
#include <vector>

using namespace skia_private;

namespace {

SkUniqueCFRef<CFStringRef> MakeCFStringNoCopy(const char utf8[], int utf8Units) {
    return SkUniqueCFRef<CFStringRef>(CFStringCreateWithBytesNoCopy(
            kCFAllocatorDefault,
            reinterpret_cast<const UInt8*>(utf8),
            utf8Units,
            kCFStringEncodingUTF8,
            false,
            kCFAllocatorNull));
}

SkUniqueCFRef<CFStringRef> MakeCFStringNoCopy(const char16_t utf16[], int utf16Units) {
    return SkUniqueCFRef<CFStringRef>(CFStringCreateWithCharactersNoCopy(
            kCFAllocatorDefault,
            reinterpret_cast<const UniChar*>(utf16),
            utf16Units,
            kCFAllocatorNull));
}

SkUniqueCFRef<CFLocaleRef> MakeCFLocale(const char* locale) {
    if (locale == nullptr || locale[0] == '\0') {
        return nullptr;
    }
    SkUniqueCFRef<CFStringRef> locStr(
            CFStringCreateWithCString(kCFAllocatorDefault, locale, kCFStringEncodingUTF8));
    if (!locStr) {
        return nullptr;
    }
    return SkUniqueCFRef<CFLocaleRef>(CFLocaleCreate(kCFAllocatorDefault, locStr.get()));
}

struct ClampedMapperDeleter {
    void operator()(ApplePortsClampedUtf16Mapper* m) const {
        skia_rs_apple_ports_clamped_utf16_mapper_destroy(m);
    }
};

struct Utf16ToUtf8Mapper {
    std::unique_ptr<ApplePortsClampedUtf16Mapper, ClampedMapperDeleter> fMapper;

    Utf16ToUtf8Mapper(const char utf8[], int utf8Units)
            : fMapper(skia_rs_apple_ports_clamped_utf16_mapper_create(
                      reinterpret_cast<const uint8_t*>(utf8),
                      utf8Units > 0 ? static_cast<size_t>(utf8Units) : 0)) {}

    SkUnicode::Position operator()(CFIndex pos16) const {
        return SkTo<SkUnicode::Position>(
                skia_rs_apple_ports_clamped_utf16_mapper_map(
                        fMapper.get(), static_cast<ptrdiff_t>(pos16)));
    }
};

template <typename Callback>
bool Tokenize(CFStringRef str,
              CFIndex len16,
              CFOptionFlags unit,
              const char* locale,
              Callback&& callback) {
    if (len16 <= 0 || !str) {
        return true;
    }
    SkUniqueCFRef<CFLocaleRef> cfLoc = MakeCFLocale(locale);
    SkUniqueCFRef<CFStringTokenizerRef> tokenizer(CFStringTokenizerCreate(
            kCFAllocatorDefault, str, CFRangeMake(0, len16), unit, cfLoc.get()));
    if (!tokenizer) {
        return false;
    }

    CFStringTokenizerTokenType tokenType = CFStringTokenizerAdvanceToNextToken(tokenizer.get());
    CFIndex guard = 0;
    const CFIndex maxSteps = static_cast<CFIndex>(
            skia_rs_apple_ports_tokenizer_max_steps(static_cast<ptrdiff_t>(len16)));
    while (tokenType != kCFStringTokenizerTokenNone && ++guard <= maxSteps) {
        callback(CFStringTokenizerGetCurrentTokenRange(tokenizer.get()));
        tokenType = CFStringTokenizerAdvanceToNextToken(tokenizer.get());
    }
    return true;
}

template <typename Callback>
void ForEachGraphemeBoundary(CFStringRef str, CFIndex len16, Callback&& callback) {
    CFIndex idx = 0;
    while (idx < len16) {
        CFRange r = CFStringGetRangeOfComposedCharactersAtIndex(str, idx);
        callback(r.location);
        CFIndex candNext = std::max(idx + 1, r.location + std::max<CFIndex>(r.length, 1));
        uint16_t chAtIdx = static_cast<uint16_t>(CFStringGetCharacterAtIndex(str, idx));
        uint16_t chAtNext = candNext < len16
                                    ? static_cast<uint16_t>(CFStringGetCharacterAtIndex(str, candNext))
                                    : 0;
        idx = static_cast<CFIndex>(skia_rs_apple_ports_advance_grapheme_index(
                static_cast<ptrdiff_t>(idx),
                static_cast<ptrdiff_t>(r.location),
                static_cast<ptrdiff_t>(r.length),
                static_cast<ptrdiff_t>(len16),
                chAtIdx,
                chAtNext));
    }
    callback(len16);
}

struct BreakIterDeleter {
    void operator()(ApplePortsBreakIter* it) const {
        skia_rs_apple_ports_break_iter_destroy(it);
    }
};

class SkBreakIterator_apple : public SkBreakIterator {
public:
    SkBreakIterator_apple(SkUnicode* unicode, SkUnicode::BreakType type, const char* locale)
            : fUnicode(unicode)
            , fType(type)
            , fLocale(locale ? locale : "")
            , fState(skia_rs_apple_ports_break_iter_create()) {}

    ~SkBreakIterator_apple() override = default;

    Position first() override { return skia_rs_apple_ports_break_iter_first(fState.get()); }
    Position current() override { return skia_rs_apple_ports_break_iter_current(fState.get()); }
    Position next() override { return skia_rs_apple_ports_break_iter_next(fState.get()); }
    Status status() override { return skia_rs_apple_ports_break_iter_status(fState.get()); }
    bool isDone() override { return skia_rs_apple_ports_break_iter_is_done(fState.get()); }

    bool setText(const char utftext8[], int utf8Units) override {
        skia_rs_apple_ports_break_iter_reset(fState.get());
        if (utf8Units < 0 || (utf8Units > 0 && !utftext8)) {
            return false;
        }
        if (utf8Units == 0) {
            this->addBreak(0, fType == SkUnicode::BreakType::kLines
                                      ? SkUnicode::CodeUnitFlags::kSoftLineBreakBefore
                                      : 0);
            return true;
        }

        SkUniqueCFRef<CFStringRef> str = MakeCFStringNoCopy(utftext8, utf8Units);
        if (!str) {
            return false;
        }

        if (!this->populateBreaks(str.get(),
                                  CFStringGetLength(str.get()),
                                  utf8Units,
                                  Utf16ToUtf8Mapper(utftext8, utf8Units))) {
            return false;
        }

        if (fType == SkUnicode::BreakType::kLines) {
            fUnicode->forEachCodepoint(
                    utftext8, utf8Units, [&](SkUnichar unichar, int32_t, int32_t end, size_t) {
                        if (fUnicode->isHardBreak(unichar)) {
                            skia_rs_apple_ports_break_iter_add_hard_break(fState.get(), end);
                        }
                    });
        }
        return true;
    }

    bool setText(const char16_t utftext16[], int utf16Units) override {
        skia_rs_apple_ports_break_iter_reset(fState.get());
        if (utf16Units < 0 || (utf16Units > 0 && !utftext16)) {
            return false;
        }
        if (utf16Units == 0) {
            this->addBreak(0, fType == SkUnicode::BreakType::kLines
                                      ? SkUnicode::CodeUnitFlags::kSoftLineBreakBefore
                                      : 0);
            return true;
        }

        SkUniqueCFRef<CFStringRef> str = MakeCFStringNoCopy(utftext16, utf16Units);
        if (!str) {
            return false;
        }

        if (!this->populateBreaks(str.get(),
                                  utf16Units,
                                  utf16Units,
                                  [](CFIndex pos16) { return SkTo<Position>(pos16); })) {
            return false;
        }

        if (fType == SkUnicode::BreakType::kLines) {
            fUnicode->forEachCodepoint(
                    utftext16, utf16Units, [&](SkUnichar unichar, int32_t, int32_t end) {
                        if (fUnicode->isHardBreak(unichar)) {
                            skia_rs_apple_ports_break_iter_add_hard_break(fState.get(), end);
                        }
                    });
        }
        return true;
    }

private:
    void addBreak(Position pos, Status status) {
        skia_rs_apple_ports_break_iter_add_break(fState.get(), pos, status);
    }

    template <typename MapFn>
    bool populateBreaks(CFStringRef str, CFIndex len16, Position totalUnits, MapFn&& map16) {
        const char* loc = fLocale.empty() ? nullptr : fLocale.c_str();
        if (fType == SkUnicode::BreakType::kLines) {
            this->addBreak(0, SkUnicode::CodeUnitFlags::kSoftLineBreakBefore);
            if (!Tokenize(str, len16, kCFStringTokenizerUnitLineBreak, loc, [&](CFRange r) {
                    this->addBreak(SkTo<Position>(map16(r.location + r.length)),
                                   SkUnicode::CodeUnitFlags::kSoftLineBreakBefore);
                })) {
                return false;
            }
            this->addBreak(totalUnits, SkUnicode::CodeUnitFlags::kSoftLineBreakBefore);
        } else if (fType == SkUnicode::BreakType::kGraphemes) {
            ForEachGraphemeBoundary(str, len16, [&](CFIndex pos16) {
                this->addBreak(SkTo<Position>(map16(pos16)), 0);
            });
            this->addBreak(totalUnits, 0);
        } else {
            CFOptionFlags unit = (fType == SkUnicode::BreakType::kWords)
                                         ? kCFStringTokenizerUnitWordBoundary
                                         : kCFStringTokenizerUnitSentence;
            this->addBreak(0, 0);
            if (!Tokenize(str, len16, unit, loc, [&](CFRange r) {
                    this->addBreak(SkTo<Position>(map16(r.location)), 0);
                })) {
                return false;
            }
            this->addBreak(totalUnits, 0);
        }
        return true;
    }

    SkUnicode* fUnicode;
    SkUnicode::BreakType fType;
    std::string fLocale;
    std::unique_ptr<ApplePortsBreakIter, BreakIterDeleter> fState;
};

}  // namespace

class SkUnicode_apple : public SkUnicodeHardCodedCharProperties {
public:
    SkUnicode_apple() = default;
    ~SkUnicode_apple() override = default;

    std::unique_ptr<SkBidiIterator> makeBidiIterator(const uint16_t text[],
                                                     int count,
                                                     SkBidiIterator::Direction dir) override {
        return fBidiFact->MakeIterator(text, count, dir);
    }

    std::unique_ptr<SkBidiIterator> makeBidiIterator(const char text[],
                                                     int count,
                                                     SkBidiIterator::Direction dir) override {
        return fBidiFact->MakeIterator(text, count, dir);
    }

    std::unique_ptr<SkBreakIterator> makeBreakIterator(const char locale[],
                                                       BreakType breakType) override {
        return std::make_unique<SkBreakIterator_apple>(this, breakType, locale);
    }

    std::unique_ptr<SkBreakIterator> makeBreakIterator(BreakType breakType) override {
        return this->makeBreakIterator(nullptr, breakType);
    }

    SkString toUpper(const SkString& str) override { return this->toUpper(str, nullptr); }

    SkString toUpper(const SkString& str, const char* locale) override {
        if (str.isEmpty()) {
            return SkString();
        }
        SkUniqueCFRef<CFStringRef> cfStr = MakeCFStringNoCopy(str.c_str(), SkToInt(str.size()));
        if (!cfStr) {
            return str;
        }
        SkUniqueCFRef<CFMutableStringRef> mutStr(
                CFStringCreateMutableCopy(kCFAllocatorDefault, 0, cfStr.get()));
        if (!mutStr) {
            return str;
        }
        SkUniqueCFRef<CFLocaleRef> cfLoc = MakeCFLocale(locale);
        CFStringUppercase(mutStr.get(), cfLoc.get());
        CFIndex len = CFStringGetLength(mutStr.get());
        CFIndex maxBytes = CFStringGetMaximumSizeForEncoding(len, kCFStringEncodingUTF8);
        SkString result;
        result.resize(maxBytes);
        CFIndex usedBytes = 0;
        CFStringGetBytes(mutStr.get(),
                         CFRangeMake(0, len),
                         kCFStringEncodingUTF8,
                         0,
                         false,
                         reinterpret_cast<UInt8*>(result.data()),
                         maxBytes,
                         &usedBytes);
        result.resize(usedBytes);
        return result;
    }

    void reorderVisual(const BidiLevel runLevels[],
                       int levelsCount,
                       int32_t logicalFromVisual[]) override {
        if (levelsCount <= 0) {
            return;
        }
        SkASSERT(runLevels != nullptr);
        SkASSERT(logicalFromVisual != nullptr);
        fBidiFact->bidi_reorderVisual(runLevels, levelsCount, logicalFromVisual);
    }

    bool getBidiRegions(const char utf8[],
                        int utf8Units,
                        TextDirection dir,
                        std::vector<BidiRegion>* results) override {
        return fBidiFact->ExtractBidi(utf8, utf8Units, dir, results);
    }

    bool getWords(const char utf8[],
                  int utf8Units,
                  const char* locale,
                  std::vector<Position>* results) override {
        results->clear();
        if (utf8Units < 0 || (utf8Units > 0 && !utf8)) {
            return false;
        }
        if (utf8Units == 0) {
            return true;
        }

        SkUniqueCFRef<CFStringRef> str = MakeCFStringNoCopy(utf8, utf8Units);
        if (!str) {
            return false;
        }

        CFIndex len16 = CFStringGetLength(str.get());
        bool ok = Tokenize(str.get(), len16, kCFStringTokenizerUnitWordBoundary, locale,
                           [&](CFRange r) { results->push_back(r.location); });
        if (!results->empty()) {
            results->push_back(len16);
        }
        return ok;
    }

    bool getUtf8Words(const char utf8[],
                      int utf8Units,
                      const char* locale,
                      std::vector<Position>* results) override {
        if (!this->getWords(utf8, utf8Units, locale, results)) {
            return false;
        }
        if (results->empty()) {
            return true;
        }

        Utf16ToUtf8Mapper map16(utf8, utf8Units);
        for (Position& pos : *results) {
            pos = map16(pos);
        }
        return true;
    }

    bool getSentences(const char utf8[],
                      int utf8Units,
                      const char* locale,
                      std::vector<Position>* results) override {
        results->clear();
        if (utf8Units < 0 || (utf8Units > 0 && !utf8)) {
            return false;
        }
        if (utf8Units == 0) {
            return true;
        }

        SkUniqueCFRef<CFStringRef> str = MakeCFStringNoCopy(utf8, utf8Units);
        if (!str) {
            return false;
        }

        CFIndex len16 = CFStringGetLength(str.get());
        Utf16ToUtf8Mapper map16(utf8, utf8Units);

        bool ok = Tokenize(str.get(), len16, kCFStringTokenizerUnitSentence, locale,
                           [&](CFRange r) { results->push_back(map16(r.location)); });
        if (!results->empty()) {
            results->push_back(utf8Units);
        }
        return ok;
    }

    bool computeCodeUnitFlags(char utf8[],
                              int utf8Units,
                              bool replaceTabs,
                              TArray<CodeUnitFlags, true>* results) override {
        results->clear();
        if (utf8Units < 0 || (utf8Units > 0 && !utf8)) {
            return false;
        }
        results->push_back_n(utf8Units + 1, CodeUnitFlags::kNoCodeUnitFlag);
        if (utf8Units == 0) {
            (*results)[0] = CodeUnitFlags::kSoftLineBreakBefore | CodeUnitFlags::kGraphemeStart;
            return true;
        }

        SkUniqueCFRef<CFStringRef> str = MakeCFStringNoCopy(utf8, utf8Units);
        if (!str) {
            return false;
        }

        this->computeBreakFlags(str.get(),
                                CFStringGetLength(str.get()),
                                utf8Units,
                                Utf16ToUtf8Mapper(utf8, utf8Units),
                                results);

        this->forEachCodepoint(
                utf8, utf8Units, [&](SkUnichar unichar, int32_t start, int32_t end, size_t) {
                    this->applyCodepointFlags(unichar, start, end, replaceTabs, utf8, results);
                });
        return true;
    }

    bool computeCodeUnitFlags(char16_t utf16[],
                              int utf16Units,
                              bool replaceTabs,
                              TArray<CodeUnitFlags, true>* results) override {
        results->clear();
        if (utf16Units < 0 || (utf16Units > 0 && !utf16)) {
            return false;
        }
        results->push_back_n(utf16Units + 1, CodeUnitFlags::kNoCodeUnitFlag);
        if (utf16Units == 0) {
            (*results)[0] = CodeUnitFlags::kSoftLineBreakBefore | CodeUnitFlags::kGraphemeStart;
            return true;
        }

        SkUniqueCFRef<CFStringRef> str = MakeCFStringNoCopy(utf16, utf16Units);
        if (!str) {
            return false;
        }

        this->computeBreakFlags(str.get(),
                                utf16Units,
                                utf16Units,
                                [](CFIndex pos16) { return SkTo<Position>(pos16); },
                                results);

        this->forEachCodepoint(
                utf16, utf16Units, [&](SkUnichar unichar, int32_t start, int32_t end) {
                    this->applyCodepointFlags(unichar, start, end, replaceTabs, utf16, results);
                });
        return true;
    }

private:
    template <typename MapFn>
    void computeBreakFlags(CFStringRef str,
                           CFIndex len16,
                           int units,
                           MapFn&& map16,
                           TArray<CodeUnitFlags, true>* results) {
        ForEachGraphemeBoundary(str, len16, [&](CFIndex pos16) {
            (*results)[map16(pos16)] |= CodeUnitFlags::kGraphemeStart;
        });
        (*results)[units] |= CodeUnitFlags::kGraphemeStart;

        (*results)[0] |= CodeUnitFlags::kSoftLineBreakBefore;
        Tokenize(str, len16, kCFStringTokenizerUnitLineBreak, nullptr, [&](CFRange r) {
            (*results)[map16(r.location + r.length)] |= CodeUnitFlags::kSoftLineBreakBefore;
        });
        (*results)[units] |= CodeUnitFlags::kSoftLineBreakBefore;
    }

    template <typename CharT>
    void applyCodepointFlags(SkUnichar unichar,
                             int32_t start,
                             int32_t end,
                             bool replaceTabs,
                             CharT text[],
                             TArray<CodeUnitFlags, true>* results) {
        if (this->isHardBreak(unichar)) {
            (*results)[end] |=
                    (CodeUnitFlags::kHardLineBreakBefore | CodeUnitFlags::kSoftLineBreakBefore);
        }
        if (replaceTabs && this->isTabulation(unichar)) {
            results->at(start) |= CodeUnitFlags::kTabulation;
            unichar = ' ';
            text[start] = ' ';
        }
        uint32_t rawFlags = skia_rs_apple_ports_combine_codepoint_flags(
                this->isSpace(unichar),
                this->isWhitespace(unichar),
                this->isControl(unichar),
                this->isIdeographic(unichar),
                this->isDefaultIgnorable(unichar));
        CodeUnitFlags flags = static_cast<CodeUnitFlags>(rawFlags);
        for (auto i = start; i < end; ++i) {
            results->at(i) |= flags;
        }
    }

    sk_sp<SkBidiFactory> fBidiFact = sk_make_sp<SkBidiSubsetFactory>();
};

namespace SkUnicodes::Apple {
sk_sp<SkUnicode> Make() { return sk_make_sp<SkUnicode_apple>(); }
}  // namespace SkUnicodes::Apple
