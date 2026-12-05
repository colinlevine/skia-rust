/*
 * Thin C++ bridge for:
 *   modules/skunicode/src/SkUnicode_icu.cpp
 *   modules/skunicode/src/SkUnicode_icu_bidi.cpp
 *   modules/skunicode/src/SkUnicode_icu_builtin.cpp
 *   modules/skunicode/src/SkBidiFactory_icu_full.cpp
 * (GN target: skunicode_icu).
 *
 * Passes the `SkICULib` C function-pointer table directly into `skia-rs-ffi`,
 * where Rust invokes ICU directly without C++ callback vtables or per-codepoint
 * roundtrips.
 */

#include "include/core/SkRefCnt.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "modules/skunicode/include/SkUnicode_icu.h"
#include "modules/skunicode/src/SkBidiFactory_icu_full.h"
#include "modules/skunicode/src/SkUnicode_icu_bidi.h"
#include "modules/skunicode/src/SkUnicode_icupriv.h"
#include "src/rust_bridge/gen/skia_rs_unicode.h"

#include <cstddef>
#include <cstdint>
#include <memory>
#include <type_traits>
#include <utility>
#include <vector>

#if defined(SK_USING_THIRD_PARTY_ICU) && defined(SK_BUILD_FOR_WIN)
#include "SkLoadICU.h"
#include "include/private/SkOnce.h"
#endif

static_assert(sizeof(SkICULib) == sizeof(RawSkICULib), "SkICULib layout mismatch with Rust");
static_assert(offsetof(SkICULib, f_ubrk_getLocaleByType) ==
              offsetof(RawSkICULib, f_ubrk_get_locale_by_type),
              "SkICULib tail offset mismatch with Rust");

using namespace skia_private;

namespace {

template <typename T, typename = void>
struct SkUbrkClone {
    static UBreakIterator* clone(T bi, UErrorCode* status) {
        return ubrk_safeClone(bi, nullptr, nullptr, status);
    }
};
template <typename T>
struct SkUbrkClone<T, std::void_t<decltype(ubrk_clone(std::declval<T>(), nullptr))>> {
    static UBreakIterator* clone(T bi, UErrorCode* status) { return ubrk_clone(bi, status); }
};

template <typename T, typename = void>
struct SkUbrkGetLocaleByType {
    static const char* getLocaleByType(T, ULocDataLocaleType, UErrorCode* status) {
        *status = U_UNSUPPORTED_ERROR;
        return nullptr;
    }
};
template <typename T>
struct SkUbrkGetLocaleByType<
        T,
        std::void_t<decltype(ubrk_getLocaleByType(
                std::declval<T>(), std::declval<ULocDataLocaleType>(), nullptr))>> {
    static const char* getLocaleByType(T bi, ULocDataLocaleType type, UErrorCode* status) {
        return ubrk_getLocaleByType(bi, type, status);
    }
};

void ubrk_close_wrapper(UBreakIterator* bi) { SkGetICULib()->f_ubrk_close(bi); }
using ICUBreakIterator = std::unique_ptr<UBreakIterator, SkFunctionObject<ubrk_close_wrapper>>;
using SkUnicodeBidi = std::unique_ptr<UBiDi, SkBidiFactory::BidiCloseCallback>;

int32_t breakTypeToFfi(SkUnicode::BreakType type) {
    switch (type) {
        case SkUnicode::BreakType::kWords: return 0;
        case SkUnicode::BreakType::kGraphemes: return 1;
        case SkUnicode::BreakType::kLines: return 2;
        case SkUnicode::BreakType::kSentences: return 3;
        default: return 1;
    }
}

class SkBidiIterator_icu final : public SkBidiIterator {
public:
    SkBidiIterator_icu(SkUnicodeBidi bidi, sk_sp<SkBidiFactory> fact)
            : fBidi(std::move(bidi)), fBidiFact(std::move(fact)) {}
    Position getLength() override { return fBidiFact->bidi_getLength(fBidi.get()); }
    Level getLevelAt(Position pos) override { return fBidiFact->bidi_getLevelAt(fBidi.get(), pos); }
private:
    SkUnicodeBidi fBidi;
    sk_sp<SkBidiFactory> fBidiFact;
};

class SkBreakIterator_icu final : public SkBreakIterator {
    ICUBreakIterator fIter;
    Position fLastResult = 0;

public:
    explicit SkBreakIterator_icu(ICUBreakIterator iter) : fIter(std::move(iter)) {}
    Position first() override { return fLastResult = SkGetICULib()->f_ubrk_first(fIter.get()); }
    Position current() override { return fLastResult = SkGetICULib()->f_ubrk_current(fIter.get()); }
    Position next() override { return fLastResult = SkGetICULib()->f_ubrk_next(fIter.get()); }
    Status status() override { return SkGetICULib()->f_ubrk_getRuleStatus(fIter.get()); }
    bool isDone() override { return fLastResult == UBRK_DONE; }

    bool setText(const char utftext8[], int utf8Units) override {
        if (!skia_rs_unicode_icu_break_set_utf8(
                    SkGetICULib(), fIter.get(), reinterpret_cast<const uint8_t*>(utftext8),
                    utf8Units)) {
            return false;
        }
        fLastResult = 0;
        return true;
    }

    bool setText(const char16_t utftext16[], int utf16Units) override {
        if (!skia_rs_unicode_icu_break_set_utf16(
                    SkGetICULib(), fIter.get(), reinterpret_cast<const uint16_t*>(utftext16),
                    utf16Units)) {
            return false;
        }
        fLastResult = 0;
        return true;
    }
};

class SkUnicode_icu final : public SkUnicode {
    bool isControl(SkUnichar u) override { return SkGetICULib()->f_u_iscntrl(u); }
    bool isWhitespace(SkUnichar u) override { return SkGetICULib()->f_u_isWhitespace(u); }
    bool isSpace(SkUnichar u) override { return SkGetICULib()->f_u_isspace(u); }
    bool isTabulation(SkUnichar u) override { return u == '\t'; }
    bool isHardBreak(SkUnichar u) override {
        return skia_rs_unicode_icu_is_hard_break(SkGetICULib(), u);
    }
    bool isDefaultIgnorable(SkUnichar u) override {
        return SkGetICULib()->f_u_hasBinaryProperty(u, UCHAR_DEFAULT_IGNORABLE_CODE_POINT);
    }
    bool isEmoji(SkUnichar u) override {
        return SkGetICULib()->f_u_hasBinaryProperty(u, UCHAR_EMOJI);
    }
    bool isEmojiComponent(SkUnichar u) override {
        return SkGetICULib()->f_u_hasBinaryProperty(u, UCHAR_EMOJI_COMPONENT);
    }
    bool isEmojiModifierBase(SkUnichar u) override {
        return SkGetICULib()->f_u_hasBinaryProperty(u, UCHAR_EMOJI_MODIFIER_BASE);
    }
    bool isEmojiModifier(SkUnichar u) override {
        return SkGetICULib()->f_u_hasBinaryProperty(u, UCHAR_EMOJI_MODIFIER);
    }
    bool isRegionalIndicator(SkUnichar u) override {
        return SkGetICULib()->f_u_hasBinaryProperty(u, UCHAR_REGIONAL_INDICATOR);
    }
    bool isIdeographic(SkUnichar u) override {
        return SkGetICULib()->f_u_hasBinaryProperty(u, UCHAR_IDEOGRAPHIC);
    }

public:
    ~SkUnicode_icu() override = default;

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
                                                       BreakType type) override {
        ICUBreakIterator iter(static_cast<UBreakIterator*>(
                skia_rs_unicode_icu_make_break_iter(SkGetICULib(), breakTypeToFfi(type), locale)));
        return iter ? std::make_unique<SkBreakIterator_icu>(std::move(iter)) : nullptr;
    }

    std::unique_ptr<SkBreakIterator> makeBreakIterator(BreakType type) override {
        return makeBreakIterator(SkGetICULib()->f_uloc_getDefault(), type);
    }

    SkString toUpper(const SkString& str) override { return this->toUpper(str, nullptr); }

    SkString toUpper(const SkString& str, const char* locale) override {
        SkiaRsUnicodeBytes out{};
        skia_rs_unicode_icu_to_upper(
                SkGetICULib(), reinterpret_cast<const uint8_t*>(str.c_str()), str.size(), locale,
                &out);
        SkString res(reinterpret_cast<const char*>(out.ptr), out.len);
        skia_rs_unicode_free_bytes(out);
        return res;
    }

    bool getBidiRegions(const char utf8[],
                        int utf8Units,
                        TextDirection dir,
                        std::vector<BidiRegion>* results) override {
        SkiaRsUnicodeBidiRegions out{};
        if (!skia_rs_unicode_icu_extract_bidi(
                    SkGetICULib(),
                    reinterpret_cast<const uint8_t*>(utf8),
                    utf8Units > 0 ? static_cast<size_t>(utf8Units) : 0,
                    dir == TextDirection::kLTR ? 0 : 1,
                    &out)) {
            return false;
        }
        results->reserve(results->size() + out.len);
        for (size_t i = 0; i < out.len; ++i) {
            results->emplace_back(out.ptr[i].start, out.ptr[i].end, out.ptr[i].level);
        }
        skia_rs_unicode_free_bidi_regions(out);
        return true;
    }

    bool getWords(const char utf8[],
                  int utf8Units,
                  const char* locale,
                  std::vector<Position>* results) override {
        return getWordsImpl(utf8, utf8Units, locale, false, results);
    }

    bool getUtf8Words(const char utf8[],
                      int utf8Units,
                      const char* locale,
                      std::vector<Position>* results) override {
        return getWordsImpl(utf8, utf8Units, locale, true, results);
    }

    bool getSentences(const char utf8[],
                      int utf8Units,
                      const char* /*locale*/,
                      std::vector<Position>* results) override {
        SkiaRsUnicodePositions out{};
        if (!skia_rs_unicode_icu_get_sentences(
                    SkGetICULib(),
                    reinterpret_cast<const uint8_t*>(utf8),
                    utf8Units > 0 ? static_cast<size_t>(utf8Units) : 0,
                    &out)) {
            return false;
        }
        results->reserve(results->size() + out.len);
        for (size_t i = 0; i < out.len; ++i) {
            results->emplace_back(out.ptr[i]);
        }
        skia_rs_unicode_free_positions(out);
        return true;
    }

    bool computeCodeUnitFlags(char utf8[],
                              int utf8Units,
                              bool replaceTabs,
                              TArray<CodeUnitFlags, true>* results) override {
        static_assert(sizeof(CodeUnitFlags) == sizeof(uint32_t));
        if (utf8Units < 0) {
            return false;
        }
        results->clear();
        results->push_back_n(utf8Units + 1, CodeUnitFlags::kNoCodeUnitFlag);
        return skia_rs_unicode_icu_compute_flags_utf8(
                SkGetICULib(),
                reinterpret_cast<uint8_t*>(utf8),
                static_cast<size_t>(utf8Units),
                replaceTabs,
                reinterpret_cast<uint32_t*>(results->data()),
                static_cast<size_t>(results->size()));
    }

    bool computeCodeUnitFlags(char16_t utf16[],
                              int utf16Units,
                              bool replaceTabs,
                              TArray<CodeUnitFlags, true>* results) override {
        static_assert(sizeof(CodeUnitFlags) == sizeof(uint32_t));
        if (utf16Units < 0) {
            return false;
        }
        results->clear();
        results->push_back_n(utf16Units + 1, CodeUnitFlags::kNoCodeUnitFlag);
        return skia_rs_unicode_icu_compute_flags_utf16(
                SkGetICULib(),
                reinterpret_cast<uint16_t*>(utf16),
                static_cast<size_t>(utf16Units),
                replaceTabs,
                reinterpret_cast<uint32_t*>(results->data()),
                static_cast<size_t>(results->size()));
    }

    void reorderVisual(const BidiLevel runLevels[],
                       int levelsCount,
                       int32_t logicalFromVisual[]) override {
        if (levelsCount > 0) {
            SkASSERT(runLevels != nullptr);
            SkGetICULib()->f_ubidi_reorderVisual(runLevels, levelsCount, logicalFromVisual);
        }
    }

private:
    static bool getWordsImpl(const char utf8[],
                             int utf8Units,
                             const char* locale,
                             bool asUtf8,
                             std::vector<Position>* results) {
        SkiaRsUnicodePositions out{};
        if (!skia_rs_unicode_icu_get_words(
                    SkGetICULib(),
                    reinterpret_cast<const uint8_t*>(utf8),
                    utf8Units > 0 ? static_cast<size_t>(utf8Units) : 0,
                    locale,
                    asUtf8,
                    &out)) {
            return false;
        }
        results->reserve(results->size() + out.len);
        for (size_t i = 0; i < out.len; ++i) {
            results->emplace_back(out.ptr[i]);
        }
        skia_rs_unicode_free_positions(out);
        return true;
    }

    sk_sp<SkBidiFactory> fBidiFact = sk_make_sp<SkBidiICUFactory>();
};

}  // namespace

#define SKICU_FUNC(funcname) funcname,
std::unique_ptr<SkICULib> SkLoadICULib() {
    return std::make_unique<SkICULib>(SkICULib{
            SKICU_EMIT_FUNCS
            &SkUbrkClone<const UBreakIterator*>::clone,
            nullptr,
            &SkUbrkGetLocaleByType<const UBreakIterator*>::getLocaleByType,
    });
}
#undef SKICU_FUNC

const SkICULib* SkGetICULib() {
    static const auto gICU = SkLoadICULib();
    return gICU.get();
}

const char* SkBidiICUFactory::errorName(UErrorCode s) const { return SkGetICULib()->f_u_errorName(s); }
SkBidiFactory::BidiCloseCallback SkBidiICUFactory::bidi_close_callback() const { return SkGetICULib()->f_ubidi_close; }
UBiDiDirection SkBidiICUFactory::bidi_getDirection(const UBiDi* b) const { return SkGetICULib()->f_ubidi_getDirection(b); }
SkBidiIterator::Position SkBidiICUFactory::bidi_getLength(const UBiDi* b) const { return SkGetICULib()->f_ubidi_getLength(b); }
SkBidiIterator::Level SkBidiICUFactory::bidi_getLevelAt(const UBiDi* b, int p) const { return SkGetICULib()->f_ubidi_getLevelAt(b, p); }
UBiDi* SkBidiICUFactory::bidi_openSized(int32_t m, int32_t r, UErrorCode* e) const { return SkGetICULib()->f_ubidi_openSized(m, r, e); }
void SkBidiICUFactory::bidi_setPara(UBiDi* b, const UChar* t, int32_t l, UBiDiLevel pl, UBiDiLevel* el, UErrorCode* s) const {
    return SkGetICULib()->f_ubidi_setPara(b, t, l, pl, el, s);
}
void SkBidiICUFactory::bidi_reorderVisual(const SkUnicode::BidiLevel rl[], int n, int32_t out[]) const {
    if (n > 0) {
        SkASSERT(rl != nullptr);
        SkGetICULib()->f_ubidi_reorderVisual(rl, n, out);
    }
}

std::unique_ptr<SkBidiIterator> SkBidiFactory::MakeIterator(const uint16_t utf16[],
                                                            int utf16Units,
                                                            SkBidiIterator::Direction dir) const {
    UErrorCode status = U_ZERO_ERROR;
    SkUnicodeBidi bidi(this->bidi_openSized(utf16Units, 0, &status), this->bidi_close_callback());
    if (U_FAILURE(status)) {
        SkDEBUGF("Bidi error: %s", this->errorName(status));
        return nullptr;
    }
    uint8_t lvl = skia_rs_unicode_direction_to_para_level(dir == SkBidiIterator::kLTR ? 0 : 1);
    this->bidi_setPara(bidi.get(), reinterpret_cast<const UChar*>(utf16), utf16Units, lvl, nullptr, &status);
    if (U_FAILURE(status)) {
        SkDEBUGF("Bidi error: %s", this->errorName(status));
        return nullptr;
    }
    return std::make_unique<SkBidiIterator_icu>(std::move(bidi), sk_ref_sp(this));
}

std::unique_ptr<SkBidiIterator> SkBidiFactory::MakeIterator(const char utf8[],
                                                            int utf8Units,
                                                            SkBidiIterator::Direction dir) const {
    if (!SkTFitsIn<int32_t>(utf8Units) || utf8Units < 0) {
        return nullptr;
    }
    SkiaRsUnicodeU16s utf16{};
    if (utf8Units > 0 && (!utf8 || !skia_rs_unicode_utf8_to_utf16(
                                           reinterpret_cast<const uint8_t*>(utf8),
                                           static_cast<size_t>(utf8Units), &utf16))) {
        skia_rs_unicode_free_u16s(utf16);
        return nullptr;
    }
    auto iter = MakeIterator(utf16.ptr, static_cast<int>(utf16.len), dir);
    skia_rs_unicode_free_u16s(utf16);
    return iter;
}

bool SkBidiFactory::ExtractBidi(const char utf8[],
                                int utf8Units,
                                SkUnicode::TextDirection dir,
                                std::vector<SkUnicode::BidiRegion>* bidiRegions) const {
    auto utf16 = SkUnicode::convertUtf8ToUtf16(utf8, utf8Units);
    UErrorCode status = U_ZERO_ERROR;
    SkUnicodeBidi bidi(this->bidi_openSized(static_cast<int32_t>(utf16.size()), 0, &status),
                       this->bidi_close_callback());
    if (U_FAILURE(status)) {
        return false;
    }
    uint8_t lvl = skia_rs_unicode_direction_to_para_level(
            dir == SkUnicode::TextDirection::kLTR ? 0 : 1);
    this->bidi_setPara(bidi.get(), reinterpret_cast<const UChar*>(utf16.c_str()),
                       static_cast<int32_t>(utf16.size()), lvl, nullptr, &status);
    if (U_FAILURE(status)) {
        return false;
    }
    const auto end16 = this->bidi_getLength(bidi.get());
    if (end16 <= 0) {
        return true;
    }
    struct Ctx { const SkBidiFactory* f; const UBiDi* b; } ctx{this, bidi.get()};
    SkiaRsUnicodeBidiRegions regions{};
    skia_rs_unicode_extract_bidi_regions(
            reinterpret_cast<const uint8_t*>(utf8),
            utf8Units > 0 ? static_cast<size_t>(utf8Units) : 0,
            static_cast<size_t>(end16),
            this->bidi_getDirection(bidi.get()) == UBIDI_MIXED,
            [](const void* raw, size_t pos16) -> uint8_t {
                const auto* c = static_cast<const Ctx*>(raw);
                return c->f->bidi_getLevelAt(c->b, SkToInt(pos16));
            },
            &ctx,
            &regions);
    for (size_t i = 0; i < regions.len; ++i) {
        bidiRegions->emplace_back(regions.ptr[i].start, regions.ptr[i].end, regions.ptr[i].level);
    }
    skia_rs_unicode_free_bidi_regions(regions);
    return true;
}

namespace SkUnicodes::ICU {
sk_sp<SkUnicode> Make() {
#if defined(SK_USING_THIRD_PARTY_ICU) && defined(SK_BUILD_FOR_WIN)
    if (!SkLoadICU()) {
        static SkOnce once;
        once([] { SkDEBUGF("SkLoadICU() failed!\n"); });
        return nullptr;
    }
#endif
    return SkGetICULib() ? sk_make_sp<SkUnicode_icu>() : nullptr;
}
}  // namespace SkUnicodes::ICU
