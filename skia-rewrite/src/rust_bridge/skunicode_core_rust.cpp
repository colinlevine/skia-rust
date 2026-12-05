/*
 * Safe Rust bridge for:
 *   modules/skunicode/src/SkUnicode.cpp
 *   modules/skunicode/src/SkUnicode_hardcoded.cpp
 * (Phase 5.6 skia-rs-unicode, GN target: skunicode_core).
 *
 * All UTF-8 <-> UTF-16 conversions, CodeUnitFlags query helpers, and hardcoded
 * Unicode character property tables live in safe Rust (`skia-rs-unicode`).
 */

#include "include/core/SkString.h"
#include "include/private/SkDebug.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "modules/skunicode/src/SkUnicode_hardcoded.h"

#include <cstddef>
#include <cstdint>
#include <string>

namespace {

struct SkiaRsUnicodeBytes {
    uint8_t* ptr;
    size_t len;
    size_t cap;
};

struct SkiaRsUnicodeU16s {
    uint16_t* ptr;
    size_t len;
    size_t cap;
};

extern "C" {

void skia_rs_unicode_free_bytes(SkiaRsUnicodeBytes buf);
void skia_rs_unicode_free_u16s(SkiaRsUnicodeU16s buf);

bool skia_rs_unicode_utf16_to_utf8(const uint16_t* src, size_t len, SkiaRsUnicodeBytes* out);
bool skia_rs_unicode_utf8_to_utf16(const uint8_t* src, size_t len, SkiaRsUnicodeU16s* out);

bool skia_rs_unicode_has_tabulation_flag(uint32_t flags);
bool skia_rs_unicode_has_hard_line_break_flag(uint32_t flags);
bool skia_rs_unicode_has_soft_line_break_flag(uint32_t flags);
bool skia_rs_unicode_has_grapheme_start_flag(uint32_t flags);
bool skia_rs_unicode_has_control_flag(uint32_t flags);
bool skia_rs_unicode_has_part_of_white_space_break_flag(uint32_t flags);

bool skia_rs_unicode_is_control(int32_t ch);
bool skia_rs_unicode_is_whitespace(int32_t ch);
bool skia_rs_unicode_is_space(int32_t ch);
bool skia_rs_unicode_is_tabulation(int32_t ch);
bool skia_rs_unicode_is_hard_break(int32_t ch);
bool skia_rs_unicode_is_default_ignorable(int32_t ch);
bool skia_rs_unicode_is_emoji(int32_t ch);
bool skia_rs_unicode_is_emoji_component(int32_t ch);
bool skia_rs_unicode_is_emoji_modifier(int32_t ch);
bool skia_rs_unicode_is_emoji_modifier_base(int32_t ch);
bool skia_rs_unicode_is_regional_indicator(int32_t ch);
bool skia_rs_unicode_is_ideographic(int32_t ch);

}  // extern "C"

}  // namespace

// ============================================================================
// SkUnicode core (`SkUnicode.cpp`)
// ============================================================================

SkString SkUnicode::convertUtf16ToUtf8(const char16_t* utf16Char, int utf16Units) {
    if (utf16Units <= 0 || !utf16Char) {
        return SkString();
    }
    SkiaRsUnicodeBytes out{};
    const uint16_t* utf16 = reinterpret_cast<const uint16_t*>(utf16Char);
    if (!skia_rs_unicode_utf16_to_utf8(utf16, static_cast<size_t>(utf16Units), &out)) {
        SkDEBUGF("Convert error: Invalid utf16 input");
        skia_rs_unicode_free_bytes(out);
        return SkString();
    }
    SkString s(reinterpret_cast<const char*>(out.ptr), out.len);
    skia_rs_unicode_free_bytes(out);
    return s;
}

SkString SkUnicode::convertUtf16ToUtf8(const std::u16string& utf16) {
    return convertUtf16ToUtf8(utf16.c_str(), static_cast<int>(utf16.size()));
}

std::u16string SkUnicode::convertUtf8ToUtf16(const char* utf8, int utf8Units) {
    if (utf8Units <= 0 || !utf8) {
        return std::u16string();
    }
    SkiaRsUnicodeU16s out{};
    if (!skia_rs_unicode_utf8_to_utf16(
                reinterpret_cast<const uint8_t*>(utf8), static_cast<size_t>(utf8Units), &out)) {
        SkDEBUGF("Convert error: Invalid utf8 input");
        skia_rs_unicode_free_u16s(out);
        return std::u16string();
    }
    std::u16string utf16Char(reinterpret_cast<const char16_t*>(out.ptr), out.len);
    skia_rs_unicode_free_u16s(out);
    return utf16Char;
}

std::u16string SkUnicode::convertUtf8ToUtf16(const SkString& utf8) {
    return convertUtf8ToUtf16(utf8.c_str(), static_cast<int>(utf8.size()));
}

bool SkUnicode::hasTabulationFlag(SkUnicode::CodeUnitFlags flags) {
    return skia_rs_unicode_has_tabulation_flag(static_cast<uint32_t>(flags));
}

bool SkUnicode::hasHardLineBreakFlag(SkUnicode::CodeUnitFlags flags) {
    return skia_rs_unicode_has_hard_line_break_flag(static_cast<uint32_t>(flags));
}

bool SkUnicode::hasSoftLineBreakFlag(SkUnicode::CodeUnitFlags flags) {
    return skia_rs_unicode_has_soft_line_break_flag(static_cast<uint32_t>(flags));
}

bool SkUnicode::hasGraphemeStartFlag(SkUnicode::CodeUnitFlags flags) {
    return skia_rs_unicode_has_grapheme_start_flag(static_cast<uint32_t>(flags));
}

bool SkUnicode::hasControlFlag(SkUnicode::CodeUnitFlags flags) {
    return skia_rs_unicode_has_control_flag(static_cast<uint32_t>(flags));
}

bool SkUnicode::hasPartOfWhiteSpaceBreakFlag(SkUnicode::CodeUnitFlags flags) {
    return skia_rs_unicode_has_part_of_white_space_break_flag(static_cast<uint32_t>(flags));
}

// ============================================================================
// SkUnicodeHardCodedCharProperties (`SkUnicode_hardcoded.cpp`)
// ============================================================================

bool SkUnicodeHardCodedCharProperties::isControl(SkUnichar utf8) {
    return IsControl(utf8);
}

bool SkUnicodeHardCodedCharProperties::IsControl(SkUnichar utf8) {
    return skia_rs_unicode_is_control(utf8);
}

bool SkUnicodeHardCodedCharProperties::isWhitespace(SkUnichar unichar) {
    return IsWhitespace(unichar);
}

bool SkUnicodeHardCodedCharProperties::IsWhitespace(SkUnichar unichar) {
    return skia_rs_unicode_is_whitespace(unichar);
}

bool SkUnicodeHardCodedCharProperties::isSpace(SkUnichar unichar) {
    return IsSpace(unichar);
}

bool SkUnicodeHardCodedCharProperties::IsSpace(SkUnichar unichar) {
    return skia_rs_unicode_is_space(unichar);
}

bool SkUnicodeHardCodedCharProperties::isTabulation(SkUnichar utf8) {
    return skia_rs_unicode_is_tabulation(utf8);
}

bool SkUnicodeHardCodedCharProperties::isHardBreak(SkUnichar utf8) {
    return skia_rs_unicode_is_hard_break(utf8);
}

bool SkUnicodeHardCodedCharProperties::IsDefaultIgnorable(SkUnichar utf8) {
    return skia_rs_unicode_is_default_ignorable(utf8);
}

bool SkUnicodeHardCodedCharProperties::isDefaultIgnorable(SkUnichar utf8) {
    return IsDefaultIgnorable(utf8);
}

bool SkUnicodeHardCodedCharProperties::isEmoji(SkUnichar unichar) {
    return skia_rs_unicode_is_emoji(unichar);
}

bool SkUnicodeHardCodedCharProperties::isEmojiComponent(SkUnichar unichar) {
    return skia_rs_unicode_is_emoji_component(unichar);
}

bool SkUnicodeHardCodedCharProperties::isEmojiModifier(SkUnichar unichar) {
    return skia_rs_unicode_is_emoji_modifier(unichar);
}

bool SkUnicodeHardCodedCharProperties::isEmojiModifierBase(SkUnichar unichar) {
    return skia_rs_unicode_is_emoji_modifier_base(unichar);
}

bool SkUnicodeHardCodedCharProperties::isRegionalIndicator(SkUnichar unichar) {
    return skia_rs_unicode_is_regional_indicator(unichar);
}

bool SkUnicodeHardCodedCharProperties::isIdeographic(SkUnichar unichar) {
    return IsIdeographic(unichar);
}

bool SkUnicodeHardCodedCharProperties::IsIdeographic(SkUnichar unichar) {
    return skia_rs_unicode_is_ideographic(unichar);
}
