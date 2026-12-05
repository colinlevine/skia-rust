/*
 * Safe Rust bridge for:
 *   modules/skunicode/src/SkUnicode_icu.cpp
 *   modules/skunicode/src/SkUnicode_icu_bidi.cpp
 *   modules/skunicode/src/SkUnicode_icu_builtin.cpp
 *   modules/skunicode/src/SkBidiFactory_icu_full.cpp
 * (Phase 5.6 skia-rs-unicode, GN target: skunicode_icu).
 *
 * All low-level ICU C API calls (`ubidi_*`, `ubrk_*`, `u_*`, `uloc_*`,
 * `uscript_*`, `utext_*`) continue to invoke `third_party/icu` directly across
 * this bridge, while UTF-8/UTF-16 mapping, bidi region extraction, break
 * iterator cache management, hard-break scanning, and `computeCodeUnitFlags`
 * processing live in safe Rust (`skia-rs-unicode`).
 */

#include "include/core/SkRefCnt.h"
#include "include/core/SkSpan.h"
#include "include/core/SkString.h"
#include "include/core/SkTypes.h"
#include "include/private/SkAssert.h"
#include "include/private/SkDebug.h"
#include "include/private/SkFeatures.h"  // IWYU pragma: keep
#include "include/private/SkMutex.h"
#include "include/private/SkTArray.h"
#include "include/private/SkTFitsIn.h"
#include "include/private/SkTemplates.h"
#include "include/private/SkTo.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "modules/skunicode/include/SkUnicode_icu.h"
#include "modules/skunicode/src/SkBidiFactory_icu_full.h"
#include "modules/skunicode/src/SkUnicode_icu_bidi.h"
#include "modules/skunicode/src/SkUnicode_icupriv.h"

#include <unicode/ubidi.h>
#include <unicode/ubrk.h>
#include <unicode/uchar.h>
#include <unicode/uloc.h>
#include <unicode/umachine.h>
#include <unicode/utext.h>
#include <unicode/utypes.h>

#include <array>
#include <cstddef>
#include <cstdint>
#include <cstring>
#include <functional>
#include <memory>
#include <string>
#include <type_traits>
#include <utility>
#include <vector>

#if defined(SK_USING_THIRD_PARTY_ICU) && defined(SK_BUILD_FOR_WIN)
#include "SkLoadICU.h"
#include "include/private/SkOnce.h"
#endif

using namespace skia_private;

struct SkiaRsBreakIteratorCache;

namespace {

struct SkiaRsUnicodeU16s {
    uint16_t* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsUnicodePositions {
    size_t* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsUnicodeBidiRegion {
    size_t start;
    size_t end;
    uint8_t level;
};

struct SkiaRsUnicodeBidiRegions {
    SkiaRsUnicodeBidiRegion* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsUnicodeHandles {
    size_t* ptr;
    size_t len;
    size_t cap;
};

extern "C" {

void skia_rs_unicode_free_u16s(SkiaRsUnicodeU16s buf);
void skia_rs_unicode_free_positions(SkiaRsUnicodePositions buf);
void skia_rs_unicode_free_bidi_regions(SkiaRsUnicodeBidiRegions buf);
void skia_rs_unicode_free_handles(SkiaRsUnicodeHandles buf);

bool skia_rs_unicode_utf8_to_utf16(const uint8_t* src, size_t len, SkiaRsUnicodeU16s* out);

void skia_rs_unicode_map_utf16_positions_to_utf8(const uint8_t* utf8,
                                                 size_t utf8_len,
                                                 const size_t* utf16_positions,
                                                 size_t utf16_pos_len,
                                                 SkiaRsUnicodePositions* out);

uint8_t skia_rs_unicode_direction_to_para_level(int32_t dir);

void skia_rs_unicode_extract_bidi_regions(const uint8_t* utf8,
                                          size_t utf8_len,
                                          size_t utf16_len,
                                          bool is_mixed,
                                          uint8_t (*get_level_cb)(const void*, size_t),
                                          const void* ctx,
                                          SkiaRsUnicodeBidiRegions* out);

uint32_t skia_rs_unicode_code_point_flags(bool is_space,
                                          bool is_whitespace,
                                          bool is_control,
                                          bool is_ideographic,
                                          bool is_default_ignorable,
                                          bool include_ideographic);

bool skia_rs_unicode_is_hard_line_break_property(int32_t lb_prop,
                                                 int32_t lb_line_feed,
                                                 int32_t lb_mandatory_break);

void skia_rs_unicode_scan_utf8_hard_line_breaks(const uint8_t* utf8,
                                                size_t utf8_len,
                                                bool (*is_hard_break_cb)(const void*, int32_t),
                                                const void* ctx,
                                                SkiaRsUnicodePositions* out);

void skia_rs_unicode_compute_flags_utf8(uint8_t* utf8,
                                        size_t utf8_len,
                                        bool replace_tabs,
                                        const size_t* line_breaks,
                                        size_t line_breaks_len,
                                        const size_t* graphemes,
                                        size_t graphemes_len,
                                        const uint32_t* ascii_flags,
                                        bool (*is_hard_break_cb)(const void*, int32_t),
                                        uint32_t (*query_cp_flags_cb)(const void*, int32_t),
                                        const void* ctx,
                                        uint32_t* out_flags,
                                        size_t out_flags_len);

void skia_rs_unicode_compute_flags_utf16(uint16_t* utf16,
                                         size_t utf16_len,
                                         bool replace_tabs,
                                         const size_t* graphemes,
                                         size_t graphemes_len,
                                         const size_t* line_break_positions,
                                         const int32_t* line_break_statuses,
                                         size_t line_breaks_len,
                                         uint32_t (*query_cp_flags_cb)(const void*, int32_t),
                                         const void* ctx,
                                         uint32_t* out_flags,
                                         size_t out_flags_len);

SkiaRsBreakIteratorCache* skia_rs_unicode_break_cache_new();
void skia_rs_unicode_break_cache_destroy(SkiaRsBreakIteratorCache* cache,
                                         SkiaRsUnicodeHandles* out_to_close);
int32_t skia_rs_unicode_break_cache_lookup(const SkiaRsBreakIteratorCache* cache,
                                           int32_t break_type,
                                           const uint8_t* locale,
                                           size_t locale_len,
                                           size_t* out_handle,
                                           uint64_t* out_entry_id);
void skia_rs_unicode_break_cache_set_handle(SkiaRsBreakIteratorCache* cache,
                                            uint64_t entry_id,
                                            size_t handle);
size_t skia_rs_unicode_break_cache_insert(SkiaRsBreakIteratorCache* cache,
                                          int32_t break_type,
                                          const uint8_t* req_locale,
                                          size_t req_locale_len,
                                          bool has_actual_locale,
                                          const uint8_t* actual_locale,
                                          size_t actual_locale_len,
                                          size_t new_handle,
                                          SkiaRsUnicodeHandles* out_to_close);

}  // extern "C"

// ============================================================================
// Builtin ICU loader helpers (`SkUnicode_icu_builtin.cpp`)
// ============================================================================

template <typename T, typename = void>
struct SkUbrkClone {
    static UBreakIterator* clone(T bi, UErrorCode* status) {
        return ubrk_safeClone(bi, nullptr, nullptr, status);
    }
};
template <typename T>
struct SkUbrkClone<T, std::void_t<decltype(ubrk_clone(std::declval<T>(), nullptr))>> {
    static UBreakIterator* clone(T bi, UErrorCode* status) {
        return ubrk_clone(bi, status);
    }
};

template <typename T, typename = void>
struct SkUbrkGetLocaleByType {
    static const char* getLocaleByType(T bi, ULocDataLocaleType type, UErrorCode* status) {
        *status = U_UNSUPPORTED_ERROR;
        return nullptr;
    }
};
template <typename T>
struct SkUbrkGetLocaleByType<
        T,
        std::void_t<decltype(ubrk_getLocaleByType(std::declval<T>(),
                                                  std::declval<ULocDataLocaleType>(),
                                                  nullptr))>> {
    static const char* getLocaleByType(T bi, ULocDataLocaleType type, UErrorCode* status) {
        return ubrk_getLocaleByType(bi, type, status);
    }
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

// ============================================================================
// SkBidiICUFactory (`SkBidiFactory_icu_full.cpp`)
// ============================================================================

const char* SkBidiICUFactory::errorName(UErrorCode status) const {
    return SkGetICULib()->f_u_errorName(status);
}

SkBidiFactory::BidiCloseCallback SkBidiICUFactory::bidi_close_callback() const {
    return SkGetICULib()->f_ubidi_close;
}

UBiDiDirection SkBidiICUFactory::bidi_getDirection(const UBiDi* bidi) const {
    return SkGetICULib()->f_ubidi_getDirection(bidi);
}

SkBidiIterator::Position SkBidiICUFactory::bidi_getLength(const UBiDi* bidi) const {
    return SkGetICULib()->f_ubidi_getLength(bidi);
}

SkBidiIterator::Level SkBidiICUFactory::bidi_getLevelAt(const UBiDi* bidi, int pos) const {
    return SkGetICULib()->f_ubidi_getLevelAt(bidi, pos);
}

UBiDi* SkBidiICUFactory::bidi_openSized(int32_t maxLength,
                                        int32_t maxRunCount,
                                        UErrorCode* pErrorCode) const {
    return SkGetICULib()->f_ubidi_openSized(maxLength, maxRunCount, pErrorCode);
}

void SkBidiICUFactory::bidi_setPara(UBiDi* bidi,
                                    const UChar* text,
                                    int32_t length,
                                    UBiDiLevel paraLevel,
                                    UBiDiLevel* embeddingLevels,
                                    UErrorCode* status) const {
    return SkGetICULib()->f_ubidi_setPara(bidi, text, length, paraLevel, embeddingLevels, status);
}

void SkBidiICUFactory::bidi_reorderVisual(const SkUnicode::BidiLevel runLevels[],
                                          int levelsCount,
                                          int32_t logicalFromVisual[]) const {
    if (levelsCount <= 0) {
        // To avoid an assert in ICU
        return;
    }
    SkASSERT(runLevels != nullptr);
    SkGetICULib()->f_ubidi_reorderVisual(runLevels, levelsCount, logicalFromVisual);
}

// ============================================================================
// SkBidiFactory (`SkUnicode_icu_bidi.cpp`)
// ============================================================================

namespace {

using SkUnicodeBidi = std::unique_ptr<UBiDi, SkBidiFactory::BidiCloseCallback>;

class SkBidiIterator_icu : public SkBidiIterator {
public:
    SkBidiIterator_icu(SkUnicodeBidi bidi, sk_sp<SkBidiFactory> fact)
            : fBidi(std::move(bidi)), fBidiFact(std::move(fact)) {}

    Position getLength() override { return fBidiFact->bidi_getLength(fBidi.get()); }

    Level getLevelAt(Position pos) override { return fBidiFact->bidi_getLevelAt(fBidi.get(), pos); }

private:
    SkUnicodeBidi fBidi;
    sk_sp<SkBidiFactory> fBidiFact;
};

struct BidiLevelCallbackCtx {
    const SkBidiFactory* factory;
    const UBiDi* bidi;
};

extern "C" {
static uint8_t sk_unicode_bidi_level_cb(const void* rawCtx, size_t pos16) {
    const auto* ctx = static_cast<const BidiLevelCallbackCtx*>(rawCtx);
    return ctx->factory->bidi_getLevelAt(ctx->bidi, SkToInt(pos16));
}
}  // extern "C"

}  // namespace

std::unique_ptr<SkBidiIterator> SkBidiFactory::MakeIterator(const uint16_t utf16[],
                                                            int utf16Units,
                                                            SkBidiIterator::Direction dir) const {
    UErrorCode status = U_ZERO_ERROR;
    SkUnicodeBidi bidi(this->bidi_openSized(utf16Units, 0, &status), this->bidi_close_callback());
    if (U_FAILURE(status)) {
        SkDEBUGF("Bidi error: %s", this->errorName(status));
        return nullptr;
    }
    SkASSERT(bidi);
    uint8_t bidiLevel =
            skia_rs_unicode_direction_to_para_level(dir == SkBidiIterator::kLTR ? 0 : 1);
    this->bidi_setPara(
            bidi.get(), reinterpret_cast<const UChar*>(utf16), utf16Units, bidiLevel, nullptr,
            &status);
    if (U_FAILURE(status)) {
        SkDEBUGF("Bidi error: %s", this->errorName(status));
        return nullptr;
    }
    return std::unique_ptr<SkBidiIterator>(
            new SkBidiIterator_icu(std::move(bidi), sk_ref_sp(this)));
}

std::unique_ptr<SkBidiIterator> SkBidiFactory::MakeIterator(const char utf8[],
                                                            int utf8Units,
                                                            SkBidiIterator::Direction dir) const {
    if (!SkTFitsIn<int32_t>(utf8Units) || utf8Units < 0) {
        SkDEBUGF("Bidi error: text too long");
        return nullptr;
    }
    SkiaRsUnicodeU16s utf16{};
    if (utf8Units > 0) {
        if (!utf8 ||
            !skia_rs_unicode_utf8_to_utf16(
                    reinterpret_cast<const uint8_t*>(utf8), static_cast<size_t>(utf8Units),
                    &utf16)) {
            SkDEBUGF("Bidi error: Invalid utf8 input");
            skia_rs_unicode_free_u16s(utf16);
            return nullptr;
        }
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
    SkUnicodeBidi bidi(
            this->bidi_openSized(static_cast<int32_t>(utf16.size()), 0, &status),
            this->bidi_close_callback());
    if (U_FAILURE(status)) {
        SkDEBUGF("Bidi error: %s", this->errorName(status));
        return false;
    }
    SkASSERT(bidi);
    uint8_t bidiLevel =
            skia_rs_unicode_direction_to_para_level(dir == SkUnicode::TextDirection::kLTR ? 0 : 1);
    this->bidi_setPara(
            bidi.get(), reinterpret_cast<const UChar*>(utf16.c_str()),
            static_cast<int32_t>(utf16.size()), bidiLevel, nullptr, &status);
    if (U_FAILURE(status)) {
        SkDEBUGF("Bidi error: %s", this->errorName(status));
        return false;
    }

    const auto end16 = this->bidi_getLength(bidi.get());
    if (end16 <= 0) {
        return true;
    }
    const bool isMixed = (this->bidi_getDirection(bidi.get()) == UBIDI_MIXED);

    BidiLevelCallbackCtx ctx{this, bidi.get()};
    SkiaRsUnicodeBidiRegions regions{};
    skia_rs_unicode_extract_bidi_regions(
            reinterpret_cast<const uint8_t*>(utf8),
            utf8Units > 0 ? static_cast<size_t>(utf8Units) : 0,
            static_cast<size_t>(end16),
            isMixed,
            &sk_unicode_bidi_level_cb,
            &ctx,
            &regions);
    for (size_t i = 0; i < regions.len; ++i) {
        bidiRegions->emplace_back(regions.ptr[i].start, regions.ptr[i].end, regions.ptr[i].level);
    }
    skia_rs_unicode_free_bidi_regions(regions);
    return true;
}

// ============================================================================
// SkUnicode_icu (`SkUnicode_icu.cpp`)
// ============================================================================

namespace {

#define SKICU_FUNC(funcname)                                                                \
    template <typename... Args>                                                             \
    auto sk_##funcname(Args&&... args) -> decltype(funcname(std::forward<Args>(args)...)) { \
        return SkGetICULib()->f_##funcname(std::forward<Args>(args)...);                    \
    }

SKICU_EMIT_FUNCS
#undef SKICU_FUNC

inline UBreakIterator* sk_ubrk_clone(const UBreakIterator* bi, UErrorCode* status) {
    const auto* icu = SkGetICULib();
    SkASSERT(icu->f_ubrk_clone_ || icu->f_ubrk_safeClone_);
    return icu->f_ubrk_clone_ ? icu->f_ubrk_clone_(bi, status)
                              : icu->f_ubrk_safeClone_(bi, nullptr, nullptr, status);
}

UText* utext_close_wrapper(UText* ut) {
    return sk_utext_close(ut);
}
void ubrk_close_wrapper(UBreakIterator* bi) {
    sk_ubrk_close(bi);
}

using ICUUText = std::unique_ptr<UText, SkFunctionObject<utext_close_wrapper>>;
using ICUBreakIterator = std::unique_ptr<UBreakIterator, SkFunctionObject<ubrk_close_wrapper>>;

UBreakIteratorType convertType(SkUnicode::BreakType type) {
    switch (type) {
        case SkUnicode::BreakType::kLines: return UBRK_LINE;
        case SkUnicode::BreakType::kGraphemes: return UBRK_CHARACTER;
        case SkUnicode::BreakType::kWords: return UBRK_WORD;
        case SkUnicode::BreakType::kSentences: return UBRK_SENTENCE;
        default: return UBRK_CHARACTER;
    }
}

int32_t breakTypeToFfi(SkUnicode::BreakType type) {
    switch (type) {
        case SkUnicode::BreakType::kWords: return 0;
        case SkUnicode::BreakType::kGraphemes: return 1;
        case SkUnicode::BreakType::kLines: return 2;
        case SkUnicode::BreakType::kSentences: return 3;
        default: return 1;
    }
}

class SkBreakIterator_icu : public SkBreakIterator {
    ICUBreakIterator fBreakIterator;
    Position fLastResult;

public:
    explicit SkBreakIterator_icu(ICUBreakIterator iter)
            : fBreakIterator(std::move(iter)), fLastResult(0) {}
    Position first() override { return fLastResult = sk_ubrk_first(fBreakIterator.get()); }
    Position current() override { return fLastResult = sk_ubrk_current(fBreakIterator.get()); }
    Position next() override { return fLastResult = sk_ubrk_next(fBreakIterator.get()); }
    Status status() override { return sk_ubrk_getRuleStatus(fBreakIterator.get()); }
    bool isDone() override { return fLastResult == UBRK_DONE; }

    bool setText(const char utftext8[], int utf8Units) override {
        UErrorCode status = U_ZERO_ERROR;
        const char* textPtr = (utf8Units > 0 && utftext8) ? utftext8 : "";
        ICUUText text(sk_utext_openUTF8(nullptr, textPtr, utf8Units, &status));
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }
        SkASSERT(text);
        sk_ubrk_setUText(fBreakIterator.get(), text.get(), &status);
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }
        fLastResult = 0;
        return true;
    }

    bool setText(const char16_t utftext16[], int utf16Units) override {
        static constexpr UChar kEmptyUChar[1] = {0};
        UErrorCode status = U_ZERO_ERROR;
        const UChar* textPtr = (utf16Units > 0 && utftext16)
                                       ? reinterpret_cast<const UChar*>(utftext16)
                                       : kEmptyUChar;
        ICUUText text(sk_utext_openUChars(nullptr, textPtr, utf16Units, &status));
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }
        SkASSERT(text);
        sk_ubrk_setUText(fBreakIterator.get(), text.get(), &status);
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }
        fLastResult = 0;
        return true;
    }
};

class SkIcuBreakIteratorCache final {
    SkiaRsBreakIteratorCache* fCache;
    SkMutex fCacheMutex;

    SkIcuBreakIteratorCache() : fCache(skia_rs_unicode_break_cache_new()) {}
    ~SkIcuBreakIteratorCache() {
        SkiaRsUnicodeHandles toClose{};
        skia_rs_unicode_break_cache_destroy(fCache, &toClose);
        if (SkGetICULib()) {
            for (size_t i = 0; i < toClose.len; ++i) {
                if (toClose.ptr[i] != 0) {
                    sk_ubrk_close(reinterpret_cast<UBreakIterator*>(toClose.ptr[i]));
                }
            }
        }
        skia_rs_unicode_free_handles(toClose);
    }

    static UBreakIterator* openNew(SkUnicode::BreakType type, const char* icuLocale) {
        UErrorCode status = U_ZERO_ERROR;
        UBreakIterator* bi = sk_ubrk_open(convertType(type), icuLocale, nullptr, 0, &status);
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return nullptr;
        }
        return bi;
    }

    static ICUBreakIterator cloneExisting(const UBreakIterator* existing) {
        if (!existing) {
            return nullptr;
        }
        UErrorCode status = U_ZERO_ERROR;
        ICUBreakIterator cloned(sk_ubrk_clone(existing, &status));
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
        }
        return cloned;
    }

public:
    static SkIcuBreakIteratorCache& get() {
        static SkIcuBreakIteratorCache instance;
        return instance;
    }

    ICUBreakIterator makeBreakIterator(SkUnicode::BreakType type, const char* bcp47) {
        SkAutoMutexExclusive lock(fCacheMutex);
        UErrorCode status = U_ZERO_ERROR;

        char localeIDStorage[ULOC_FULLNAME_CAPACITY];
        const char* localeID = nullptr;
        if (bcp47) {
            sk_uloc_forLanguageTag(bcp47, localeIDStorage, ULOC_FULLNAME_CAPACITY, nullptr,
                                   &status);
            if (U_FAILURE(status)) {
                SkDEBUGF("Break error could not get language tag: %s", sk_u_errorName(status));
            } else if (localeIDStorage[0]) {
                localeID = localeIDStorage;
            }
        }
        if (!localeID) {
            localeID = sk_uloc_getDefault();
        }
        if (!localeID) {
            localeID = "";
        }

        const int32_t ffiType = breakTypeToFfi(type);
        const size_t localeLen = std::strlen(localeID);

        size_t cachedHandle = 0;
        uint64_t entryId = 0;
        const int32_t lookupStatus = skia_rs_unicode_break_cache_lookup(
                fCache, ffiType, reinterpret_cast<const uint8_t*>(localeID), localeLen,
                &cachedHandle, &entryId);

        if (lookupStatus == 1) {
            return cloneExisting(reinterpret_cast<const UBreakIterator*>(cachedHandle));
        }
        if (lookupStatus == 2) {
            UBreakIterator* recreated = openNew(type, localeID);
            if (!recreated) {
                return nullptr;
            }
            skia_rs_unicode_break_cache_set_handle(
                    fCache, entryId, reinterpret_cast<size_t>(recreated));
            return cloneExisting(recreated);
        }

        UBreakIterator* created = openNew(type, localeID);
        if (!created) {
            return nullptr;
        }

        bool hasActualLocale = false;
        const char* actualLocale = "";
        if (SkGetICULib()->f_ubrk_getLocaleByType) {
            UErrorCode locStatus = U_ZERO_ERROR;
            const char* loc =
                    SkGetICULib()->f_ubrk_getLocaleByType(created, ULOC_ACTUAL_LOCALE, &locStatus);
            if (!U_FAILURE(locStatus)) {
                hasActualLocale = true;
                actualLocale = loc ? loc : "";
            }
        }

        SkiaRsUnicodeHandles toClose{};
        const size_t handleToClone = skia_rs_unicode_break_cache_insert(
                fCache,
                ffiType,
                reinterpret_cast<const uint8_t*>(localeID),
                localeLen,
                hasActualLocale,
                reinterpret_cast<const uint8_t*>(actualLocale),
                hasActualLocale ? std::strlen(actualLocale) : 0,
                reinterpret_cast<size_t>(created),
                &toClose);

        for (size_t i = 0; i < toClose.len; ++i) {
            if (toClose.ptr[i] != 0) {
                sk_ubrk_close(reinterpret_cast<UBreakIterator*>(toClose.ptr[i]));
            }
        }
        skia_rs_unicode_free_handles(toClose);

        return cloneExisting(reinterpret_cast<const UBreakIterator*>(handleToClone));
    }
};

extern "C" {
static bool sk_unicode_icu_is_hard_line_break_cb(const void*, int32_t unichar) {
    const auto prop = sk_u_getIntPropertyValue(unichar, UCHAR_LINE_BREAK);
    return skia_rs_unicode_is_hard_line_break_property(prop, U_LB_LINE_FEED, U_LB_MANDATORY_BREAK);
}

static uint32_t sk_unicode_icu_code_point_flags_utf8_cb(const void*, int32_t unichar) {
    return skia_rs_unicode_code_point_flags(
            sk_u_isspace(unichar),
            sk_u_isWhitespace(unichar),
            sk_u_iscntrl(unichar),
            sk_u_hasBinaryProperty(unichar, UCHAR_IDEOGRAPHIC),
            sk_u_hasBinaryProperty(unichar, UCHAR_DEFAULT_IGNORABLE_CODE_POINT),
            /*include_ideographic=*/true);
}

static uint32_t sk_unicode_icu_code_point_flags_utf16_cb(const void*, int32_t unichar) {
    return skia_rs_unicode_code_point_flags(
            sk_u_isspace(unichar),
            sk_u_isWhitespace(unichar),
            sk_u_iscntrl(unichar),
            false,
            sk_u_hasBinaryProperty(unichar, UCHAR_DEFAULT_IGNORABLE_CODE_POINT),
            /*include_ideographic=*/false);
}
}  // extern "C"

class SkUnicode_icu : public SkUnicode {
    static bool extractWords(uint16_t utf16[],
                             int utf16Units,
                             const char* locale,
                             std::vector<Position>* words) {
        UErrorCode status = U_ZERO_ERROR;
        ICUBreakIterator iterator =
                SkIcuBreakIteratorCache::get().makeBreakIterator(BreakType::kWords, locale);
        if (!iterator) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }
        SkASSERT(iterator);

        static constexpr UChar kEmptyUChar[1] = {0};
        const UChar* textPtr =
                (utf16Units > 0 && utf16) ? reinterpret_cast<const UChar*>(utf16) : kEmptyUChar;
        ICUUText utf16UText(sk_utext_openUChars(nullptr, textPtr, utf16Units, &status));
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }

        sk_ubrk_setUText(iterator.get(), utf16UText.get(), &status);
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }

        int32_t pos = sk_ubrk_first(iterator.get());
        while (pos != UBRK_DONE) {
            words->emplace_back(pos);
            pos = sk_ubrk_next(iterator.get());
        }
        return true;
    }

    static bool extractPositions(const char utf8[],
                                 int utf8Units,
                                 BreakType type,
                                 const char* locale,
                                 std::vector<size_t>* positions) {
        UErrorCode status = U_ZERO_ERROR;
        const char* textPtr = (utf8Units > 0 && utf8) ? utf8 : "";
        ICUUText text(sk_utext_openUTF8(nullptr, textPtr, utf8Units, &status));
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }
        SkASSERT(text);

        ICUBreakIterator iterator =
                SkIcuBreakIteratorCache::get().makeBreakIterator(type, locale);
        if (!iterator) {
            return false;
        }

        sk_ubrk_setUText(iterator.get(), text.get(), &status);
        if (U_FAILURE(status)) {
            SkDEBUGF("Break error: %s", sk_u_errorName(status));
            return false;
        }

        auto* iter = iterator.get();
        int32_t pos = sk_ubrk_first(iter);
        while (pos != UBRK_DONE) {
            if (pos >= 0) {
                positions->push_back(static_cast<size_t>(pos));
            }
            pos = sk_ubrk_next(iter);
        }
        return true;
    }

    bool isControl(SkUnichar utf8) override { return sk_u_iscntrl(utf8); }
    bool isWhitespace(SkUnichar utf8) override { return sk_u_isWhitespace(utf8); }
    bool isSpace(SkUnichar utf8) override { return sk_u_isspace(utf8); }
    bool isTabulation(SkUnichar utf8) override { return utf8 == '\t'; }
    bool isHardBreak(SkUnichar utf8) override {
        return sk_unicode_icu_is_hard_line_break_cb(nullptr, utf8);
    }
    bool isDefaultIgnorable(SkUnichar unichar) override {
        return sk_u_hasBinaryProperty(unichar, UCHAR_DEFAULT_IGNORABLE_CODE_POINT);
    }
    bool isEmoji(SkUnichar unichar) override {
        return sk_u_hasBinaryProperty(unichar, UCHAR_EMOJI);
    }
    bool isEmojiComponent(SkUnichar unichar) override {
        return sk_u_hasBinaryProperty(unichar, UCHAR_EMOJI_COMPONENT);
    }
    bool isEmojiModifierBase(SkUnichar unichar) override {
        return sk_u_hasBinaryProperty(unichar, UCHAR_EMOJI_MODIFIER_BASE);
    }
    bool isEmojiModifier(SkUnichar unichar) override {
        return sk_u_hasBinaryProperty(unichar, UCHAR_EMOJI_MODIFIER);
    }
    bool isRegionalIndicator(SkUnichar unichar) override {
        return sk_u_hasBinaryProperty(unichar, UCHAR_REGIONAL_INDICATOR);
    }
    bool isIdeographic(SkUnichar unichar) override {
        return sk_u_hasBinaryProperty(unichar, UCHAR_IDEOGRAPHIC);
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
        ICUBreakIterator iterator =
                SkIcuBreakIteratorCache::get().makeBreakIterator(type, locale);
        if (!iterator) {
            return nullptr;
        }
        return std::unique_ptr<SkBreakIterator>(new SkBreakIterator_icu(std::move(iterator)));
    }

    std::unique_ptr<SkBreakIterator> makeBreakIterator(BreakType type) override {
        return makeBreakIterator(sk_uloc_getDefault(), type);
    }

    SkString toUpper(const SkString& str) override { return this->toUpper(str, nullptr); }

    SkString toUpper(const SkString& str, const char* locale) override {
        auto str16 = SkUnicode::convertUtf8ToUtf16(str.c_str(), static_cast<int>(str.size()));

        UErrorCode icu_err = U_ZERO_ERROR;
        const auto upper16len = sk_u_strToUpper(
                nullptr, 0, reinterpret_cast<const UChar*>(str16.c_str()),
                static_cast<int32_t>(str16.size()), locale, &icu_err);
        if (icu_err != U_BUFFER_OVERFLOW_ERROR || upper16len <= 0) {
            return SkString();
        }

        AutoSTArray<128, uint16_t> upper16(upper16len);
        icu_err = U_ZERO_ERROR;
        sk_u_strToUpper(reinterpret_cast<UChar*>(upper16.get()), SkToS32(upper16.size()),
                        reinterpret_cast<const UChar*>(str16.c_str()),
                        static_cast<int32_t>(str16.size()), locale, &icu_err);
        SkASSERT(!U_FAILURE(icu_err));

        return convertUtf16ToUtf8(reinterpret_cast<const char16_t*>(upper16.get()),
                                  static_cast<int>(upper16.size()));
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
        auto utf16 = convertUtf8ToUtf16(utf8, utf8Units);
        return SkUnicode_icu::extractWords(reinterpret_cast<uint16_t*>(utf16.data()),
                                           static_cast<int>(utf16.size()), locale, results);
    }

    bool getUtf8Words(const char utf8[],
                      int utf8Units,
                      const char* locale,
                      std::vector<Position>* results) override {
        auto utf16 = convertUtf8ToUtf16(utf8, utf8Units);
        std::vector<Position> utf16Results;
        if (!SkUnicode_icu::extractWords(reinterpret_cast<uint16_t*>(utf16.data()),
                                         static_cast<int>(utf16.size()), locale, &utf16Results)) {
            return false;
        }

        SkiaRsUnicodePositions mapped{};
        skia_rs_unicode_map_utf16_positions_to_utf8(
                reinterpret_cast<const uint8_t*>(utf8),
                utf8Units > 0 ? static_cast<size_t>(utf8Units) : 0,
                utf16Results.data(),
                utf16Results.size(),
                &mapped);
        for (size_t i = 0; i < mapped.len; ++i) {
            results->emplace_back(mapped.ptr[i]);
        }
        skia_rs_unicode_free_positions(mapped);
        return true;
    }

    bool getSentences(const char utf8[],
                      int utf8Units,
                      const char* locale,
                      std::vector<SkUnicode::Position>* results) override {
        (void)locale;
        std::vector<size_t> positions;
        SkUnicode_icu::extractPositions(utf8, utf8Units, BreakType::kSentences, nullptr,
                                        &positions);
        for (size_t pos : positions) {
            results->emplace_back(pos);
        }
        return true;
    }

    bool computeCodeUnitFlags(char utf8[],
                              int utf8Units,
                              bool replaceTabs,
                              TArray<SkUnicode::CodeUnitFlags, true>* results) override {
        static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t));
        if (utf8Units < 0) {
            return false;
        }
        results->clear();
        results->push_back_n(utf8Units + 1, CodeUnitFlags::kNoCodeUnitFlag);

        std::vector<size_t> lineBreaks;
        SkUnicode_icu::extractPositions(utf8, utf8Units, BreakType::kLines, nullptr, &lineBreaks);

        std::vector<size_t> graphemes;
        SkUnicode_icu::extractPositions(utf8, utf8Units, BreakType::kGraphemes, nullptr,
                                        &graphemes);

        static const auto kAsciiFlags = [] {
            std::array<uint32_t, 128> flags{};
            for (SkUnichar c = 0; c < 128; ++c) {
                flags[c] = sk_unicode_icu_code_point_flags_utf8_cb(nullptr, c);
            }
            return flags;
        }();

        skia_rs_unicode_compute_flags_utf8(
                reinterpret_cast<uint8_t*>(utf8),
                static_cast<size_t>(utf8Units),
                replaceTabs,
                lineBreaks.data(),
                lineBreaks.size(),
                graphemes.data(),
                graphemes.size(),
                kAsciiFlags.data(),
                &sk_unicode_icu_is_hard_line_break_cb,
                &sk_unicode_icu_code_point_flags_utf8_cb,
                nullptr,
                reinterpret_cast<uint32_t*>(results->data()),
                static_cast<size_t>(results->size()));

        return true;
    }

    bool computeCodeUnitFlags(char16_t utf16[],
                              int utf16Units,
                              bool replaceTabs,
                              TArray<SkUnicode::CodeUnitFlags, true>* results) override {
        static_assert(sizeof(SkUnicode::CodeUnitFlags) == sizeof(uint32_t));
        if (utf16Units < 0) {
            return false;
        }
        results->clear();
        results->push_back_n(utf16Units + 1, CodeUnitFlags::kNoCodeUnitFlag);

        std::vector<size_t> graphemes;
        this->forEachBreak(
                utf16,
                utf16Units,
                SkUnicode::BreakType::kGraphemes,
                [&](SkBreakIterator::Position pos, SkBreakIterator::Status) {
                    if (pos >= 0) {
                        graphemes.push_back(static_cast<size_t>(pos));
                    }
                });

        std::vector<size_t> linePositions;
        std::vector<int32_t> lineStatuses;
        this->forEachBreak(
                utf16,
                utf16Units,
                SkUnicode::BreakType::kLines,
                [&](SkBreakIterator::Position pos, SkBreakIterator::Status status) {
                    if (pos >= 0) {
                        linePositions.push_back(static_cast<size_t>(pos));
                        lineStatuses.push_back(status);
                    }
                });

        skia_rs_unicode_compute_flags_utf16(
                reinterpret_cast<uint16_t*>(utf16),
                static_cast<size_t>(utf16Units),
                replaceTabs,
                graphemes.data(),
                graphemes.size(),
                linePositions.data(),
                lineStatuses.data(),
                linePositions.size(),
                &sk_unicode_icu_code_point_flags_utf16_cb,
                nullptr,
                reinterpret_cast<uint32_t*>(results->data()),
                static_cast<size_t>(results->size()));

        return true;
    }

    void reorderVisual(const BidiLevel runLevels[],
                       int levelsCount,
                       int32_t logicalFromVisual[]) override {
        if (levelsCount <= 0) {
            return;
        }
        SkASSERT(runLevels != nullptr);
        fBidiFact->bidi_reorderVisual(runLevels, levelsCount, logicalFromVisual);
    }

private:
    sk_sp<SkBidiFactory> fBidiFact = sk_make_sp<SkBidiICUFactory>();
};

}  // namespace

namespace SkUnicodes::ICU {
sk_sp<SkUnicode> Make() {
#if defined(SK_USING_THIRD_PARTY_ICU) && defined(SK_BUILD_FOR_WIN)
    if (!SkLoadICU()) {
        static SkOnce once;
        once([] { SkDEBUGF("SkLoadICU() failed!\n"); });
        return nullptr;
    }
#endif
    if (SkGetICULib()) {
        return sk_make_sp<SkUnicode_icu>();
    }
    return nullptr;
}
}  // namespace SkUnicodes::ICU
