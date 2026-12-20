/*
 * Safe Rust bridge for:
 *   modules/skunicode/src/SkUnicode.cpp
 *   modules/skunicode/src/SkUnicode_hardcoded.cpp
 * (GN target: skunicode_core).
 */

#include "include/core/SkString.h"
#include "include/private/SkDebug.h"
#include "include/private/SkTemplates.h"
#include "modules/skunicode/include/SkUnicode.h"
#include "modules/skunicode/src/SkUnicode_hardcoded.h"
#include "src/rust_bridge/gen/skia_rs_unicode.h"

#include <string>

SkString SkUnicode::convertUtf16ToUtf8(const char16_t* utf16Char, int utf16Units) {
    if (utf16Units <= 0 || !utf16Char) {
        return SkString();
    }
    const size_t n = static_cast<size_t>(utf16Units);
    const size_t maxBytes = n * 3;
    skia_private::AutoSTMalloc<768, uint8_t> buf(maxBytes);
    size_t outLen = 0;
    if (!skia_rs_unicode_utf16_to_utf8_into(
                reinterpret_cast<const uint16_t*>(utf16Char), n, buf.get(), maxBytes, &outLen)) {
        SkDEBUGF("Convert error: Invalid utf16 input");
        return SkString();
    }
    return SkString(reinterpret_cast<const char*>(buf.get()), outLen);
}

SkString SkUnicode::convertUtf16ToUtf8(const std::u16string& utf16) {
    return convertUtf16ToUtf8(utf16.c_str(), static_cast<int>(utf16.size()));
}

std::u16string SkUnicode::convertUtf8ToUtf16(const char* utf8, int utf8Units) {
    if (utf8Units <= 0 || !utf8) {
        return std::u16string();
    }
    const size_t n = static_cast<size_t>(utf8Units);
    std::u16string utf16Char;
    utf16Char.resize(n);
    size_t outLen = 0;
    if (!skia_rs_unicode_utf8_to_utf16_into(
                reinterpret_cast<const uint8_t*>(utf8), n,
                reinterpret_cast<uint16_t*>(utf16Char.data()), n, &outLen)) {
        SkDEBUGF("Convert error: Invalid utf8 input");
        return std::u16string();
    }
    utf16Char.resize(outLen);
    return utf16Char;
}

std::u16string SkUnicode::convertUtf8ToUtf16(const SkString& utf8) {
    return convertUtf8ToUtf16(utf8.c_str(), static_cast<int>(utf8.size()));
}

bool SkUnicode::hasTabulationFlag(CodeUnitFlags f) { return skia_rs_unicode_has_tabulation_flag(f); }
bool SkUnicode::hasHardLineBreakFlag(CodeUnitFlags f) { return skia_rs_unicode_has_hard_line_break_flag(f); }
bool SkUnicode::hasSoftLineBreakFlag(CodeUnitFlags f) { return skia_rs_unicode_has_soft_line_break_flag(f); }
bool SkUnicode::hasGraphemeStartFlag(CodeUnitFlags f) { return skia_rs_unicode_has_grapheme_start_flag(f); }
bool SkUnicode::hasControlFlag(CodeUnitFlags f) { return skia_rs_unicode_has_control_flag(f); }
bool SkUnicode::hasPartOfWhiteSpaceBreakFlag(CodeUnitFlags f) { return skia_rs_unicode_has_part_of_white_space_break_flag(f); }

bool SkUnicodeHardCodedCharProperties::isControl(SkUnichar u) { return IsControl(u); }
bool SkUnicodeHardCodedCharProperties::IsControl(SkUnichar u) { return skia_rs_unicode_is_control(u); }
bool SkUnicodeHardCodedCharProperties::isWhitespace(SkUnichar u) { return IsWhitespace(u); }
bool SkUnicodeHardCodedCharProperties::IsWhitespace(SkUnichar u) { return skia_rs_unicode_is_whitespace(u); }
bool SkUnicodeHardCodedCharProperties::isSpace(SkUnichar u) { return IsSpace(u); }
bool SkUnicodeHardCodedCharProperties::IsSpace(SkUnichar u) { return skia_rs_unicode_is_space(u); }
bool SkUnicodeHardCodedCharProperties::isTabulation(SkUnichar u) { return skia_rs_unicode_is_tabulation(u); }
bool SkUnicodeHardCodedCharProperties::isHardBreak(SkUnichar u) { return skia_rs_unicode_is_hard_break(u); }
bool SkUnicodeHardCodedCharProperties::IsDefaultIgnorable(SkUnichar u) { return skia_rs_unicode_is_default_ignorable(u); }
bool SkUnicodeHardCodedCharProperties::isDefaultIgnorable(SkUnichar u) { return IsDefaultIgnorable(u); }
bool SkUnicodeHardCodedCharProperties::isEmoji(SkUnichar u) { return skia_rs_unicode_is_emoji(u); }
bool SkUnicodeHardCodedCharProperties::isEmojiComponent(SkUnichar u) { return skia_rs_unicode_is_emoji_component(u); }
bool SkUnicodeHardCodedCharProperties::isEmojiModifier(SkUnichar u) { return skia_rs_unicode_is_emoji_modifier(u); }
bool SkUnicodeHardCodedCharProperties::isEmojiModifierBase(SkUnichar u) { return skia_rs_unicode_is_emoji_modifier_base(u); }
bool SkUnicodeHardCodedCharProperties::isRegionalIndicator(SkUnichar u) { return skia_rs_unicode_is_regional_indicator(u); }
bool SkUnicodeHardCodedCharProperties::isIdeographic(SkUnichar u) { return IsIdeographic(u); }
bool SkUnicodeHardCodedCharProperties::IsIdeographic(SkUnichar u) { return skia_rs_unicode_is_ideographic(u); }
