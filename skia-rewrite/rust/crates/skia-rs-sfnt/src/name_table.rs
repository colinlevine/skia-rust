//! OpenType `'name'` table parser, UTF-16BE / MacRoman decoders, and BCP-47 language tables.
//!
//! Direct safe Rust port of `src/sfnt/SkOTTable_name.cpp`.

/// OpenType `'name'` table tag (`'name'`).
pub const NAME_TABLE_TAG: [u8; 4] = *b"name";

/// OpenType `'name'` table formats.
pub const FORMAT_0: u16 = 0;
pub const FORMAT_1: u16 = 1;

/// Platform IDs in OpenType `'name'` records.
pub mod platform_id {
    pub const UNICODE: u16 = 0;
    pub const MACINTOSH: u16 = 1;
    pub const ISO: u16 = 2;
    pub const WINDOWS: u16 = 3;
    pub const CUSTOM: u16 = 4;
}

/// Encoding IDs in OpenType `'name'` records.
pub mod encoding_id {
    pub mod macintosh {
        pub const ROMAN: u16 = 0;
    }

    pub mod windows {
        pub const SYMBOL: u16 = 0;
        pub const UNICODE_BMP_UCS2: u16 = 1;
        pub const UNICODE_UCS4: u16 = 10;
    }
}

/// Predefined Name IDs in OpenType `'name'` records.
pub mod name_id {
    pub const COPYRIGHT_NOTICE: u16 = 0;
    pub const FONT_FAMILY_NAME: u16 = 1;
    pub const FONT_SUBFAMILY_NAME: u16 = 2;
    pub const UNIQUE_FONT_IDENTIFIER: u16 = 3;
    pub const FULL_FONT_NAME: u16 = 4;
    pub const VERSION_STRING: u16 = 5;
    pub const POSTSCRIPT_NAME: u16 = 6;
    pub const TRADEMARK: u16 = 7;
    pub const MANUFACTURER_NAME: u16 = 8;
    pub const DESIGNER: u16 = 9;
    pub const DESCRIPTION: u16 = 10;
    pub const URL_VENDOR: u16 = 11;
    pub const URL_DESIGNER: u16 = 12;
    pub const LICENSE_DESCRIPTION: u16 = 13;
    pub const LICENSE_INFO_URL: u16 = 14;
    pub const PREFERRED_FAMILY: u16 = 16;
    pub const PREFERRED_SUBFAMILY: u16 = 17;
    pub const COMPATIBLE_FULL_NAME: u16 = 18;
    pub const SAMPLE_TEXT: u16 = 19;
    pub const POSTSCRIPT_CID_FINDFONT_NAME: u16 = 20;
    pub const WWS_FAMILY_NAME: u16 = 21;
    pub const WWS_SUBFAMILY_NAME: u16 = 22;
}

/// Family name types queried by `SkOTUtils::LocalizedStrings_NameTable::MakeForFamilyNames`.
pub const FAMILY_NAME_TYPES: [u16; 3] = [
    name_id::FONT_FAMILY_NAME,
    name_id::PREFERRED_FAMILY,
    name_id::WWS_FAMILY_NAME,
];

#[inline]
fn is_leading_surrogate_utf16(c: u16) -> bool {
    (c & 0xFC00) == 0xD800
}

#[inline]
fn is_trailing_surrogate_utf16(c: u16) -> bool {
    (c & 0xFC00) == 0xDC00
}

/// Decode one Unicode scalar value from a UTF-16BE byte slice, advancing `pos`.
///
/// Mirrors `next_unichar_UTF16BE` in `src/sfnt/SkOTTable_name.cpp` exactly:
/// - Odd trailing byte returns `U+FFFD` and consumes the remainder.
/// - Isolated trailing surrogate returns `U+FFFD`.
/// - Leading surrogate followed by `< 2` bytes returns `U+FFFD` and consumes the remainder.
/// - Leading surrogate followed by a non-trailing code unit returns `U+FFFD` WITHOUT consuming
///   the following code unit.
/// - Valid surrogate pair is combined into its supplementary code point.
pub fn next_unichar_utf16be(bytes: &[u8], pos: &mut usize) -> char {
    let remaining = bytes.len().saturating_sub(*pos);
    if remaining < 2 {
        *pos = bytes.len();
        return '\u{FFFD}';
    }
    let leading = u16::from_be_bytes([bytes[*pos], bytes[*pos + 1]]);
    *pos += 2;

    if is_trailing_surrogate_utf16(leading) {
        return '\u{FFFD}';
    }
    if is_leading_surrogate_utf16(leading) {
        if bytes.len().saturating_sub(*pos) < 2 {
            *pos = bytes.len();
            return '\u{FFFD}';
        }
        let trailing = u16::from_be_bytes([bytes[*pos], bytes[*pos + 1]]);
        if !is_trailing_surrogate_utf16(trailing) {
            return '\u{FFFD}';
        }
        *pos += 2;
        let cp = ((leading as u32) << 10)
            .wrapping_add(trailing as u32)
            .wrapping_add(0x10000u32.wrapping_sub((0xD800u32 << 10) + 0xDC00u32));
        return char::from_u32(cp).unwrap_or('\u{FFFD}');
    }
    char::from_u32(leading as u32).unwrap_or('\u{FFFD}')
}

/// Decode an unaligned UTF-16BE byte sequence into UTF-8.
///
/// Mirrors `SkString_from_UTF16BE` in `src/sfnt/SkOTTable_name.cpp`.
pub fn decode_utf16be(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() / 2);
    let mut pos = 0;
    while pos < bytes.len() {
        out.push(next_unichar_utf16be(bytes, &mut pos));
    }
    out
}

/// `UNICODE_FROM_MAC_ROMAN[mac_roman_byte - 0x80]` -> Unicode code point.
///
/// Derived from `http://www.unicode.org/Public/MAPPINGS/VENDORS/APPLE/ROMAN.TXT`.
pub const UNICODE_FROM_MAC_ROMAN: [u16; 0x80] = [
    0x00C4, 0x00C5, 0x00C7, 0x00C9, 0x00D1, 0x00D6, 0x00DC, 0x00E1,
    0x00E0, 0x00E2, 0x00E4, 0x00E3, 0x00E5, 0x00E7, 0x00E9, 0x00E8,
    0x00EA, 0x00EB, 0x00ED, 0x00EC, 0x00EE, 0x00EF, 0x00F1, 0x00F3,
    0x00F2, 0x00F4, 0x00F6, 0x00F5, 0x00FA, 0x00F9, 0x00FB, 0x00FC,
    0x2020, 0x00B0, 0x00A2, 0x00A3, 0x00A7, 0x2022, 0x00B6, 0x00DF,
    0x00AE, 0x00A9, 0x2122, 0x00B4, 0x00A8, 0x2260, 0x00C6, 0x00D8,
    0x221E, 0x00B1, 0x2264, 0x2265, 0x00A5, 0x00B5, 0x2202, 0x2211,
    0x220F, 0x03C0, 0x222B, 0x00AA, 0x00BA, 0x03A9, 0x00E6, 0x00F8,
    0x00BF, 0x00A1, 0x00AC, 0x221A, 0x0192, 0x2248, 0x2206, 0x00AB,
    0x00BB, 0x2026, 0x00A0, 0x00C0, 0x00C3, 0x00D5, 0x0152, 0x0153,
    0x2013, 0x2014, 0x201C, 0x201D, 0x2018, 0x2019, 0x00F7, 0x25CA,
    0x00FF, 0x0178, 0x2044, 0x20AC, 0x2039, 0x203A, 0xFB01, 0xFB02,
    0x2021, 0x00B7, 0x201A, 0x201E, 0x2030, 0x00C2, 0x00CA, 0x00C1,
    0x00CB, 0x00C8, 0x00CD, 0x00CE, 0x00CF, 0x00CC, 0x00D3, 0x00D4,
    0xF8FF, 0x00D2, 0x00DA, 0x00DB, 0x00D9, 0x0131, 0x02C6, 0x02DC,
    0x00AF, 0x02D8, 0x02D9, 0x02DA, 0x00B8, 0x02DD, 0x02DB, 0x02C7,
];

/// Decode a MacRoman byte sequence into UTF-8.
///
/// Mirrors `SkStringFromMacRoman` in `src/sfnt/SkOTTable_name.cpp`.
pub fn decode_mac_roman(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        let cp = if b < 0x80 {
            b as u32
        } else {
            UNICODE_FROM_MAC_ROMAN[(b - 0x80) as usize] as u32
        };
        if let Some(ch) = char::from_u32(cp) {
            out.push(ch);
        }
    }
    out
}

/// Sorted mapping from Mac Language Designators (`0..=151`) and Windows LCIDs (`0x0401..=0x540a`)
/// to BCP 47 language tags, verbatim from `src/sfnt/SkOTTable_name.cpp`.
pub const BCP47_FROM_LANGUAGE_ID: &[(u16, &str)] = &[
    // Mac Language Designators
    (0, "en"),             // English
    (1, "fr"),             // French
    (2, "de"),             // German
    (3, "it"),             // Italian
    (4, "nl"),             // Dutch
    (5, "sv"),             // Swedish
    (6, "es"),             // Spanish
    (7, "da"),             // Danish
    (8, "pt"),             // Portuguese
    (9, "nb"),             // Norwegian
    (10, "he"),            // Hebrew
    (11, "ja"),            // Japanese
    (12, "ar"),            // Arabic
    (13, "fi"),            // Finnish
    (14, "el"),            // Greek
    (15, "is"),            // Icelandic
    (16, "mt"),            // Maltese
    (17, "tr"),            // Turkish
    (18, "hr"),            // Croatian
    (19, "zh-Hant"),       // Chinese (Traditional)
    (20, "ur"),            // Urdu
    (21, "hi"),            // Hindi
    (22, "th"),            // Thai
    (23, "ko"),            // Korean
    (24, "lt"),            // Lithuanian
    (25, "pl"),            // Polish
    (26, "hu"),            // Hungarian
    (27, "et"),            // Estonian
    (28, "lv"),            // Latvian
    (29, "se"),            // Sami
    (30, "fo"),            // Faroese
    (31, "fa"),            // Farsi (Persian)
    (32, "ru"),            // Russian
    (33, "zh-Hans"),       // Chinese (Simplified)
    (34, "nl"),            // Dutch
    (35, "ga"),            // Irish(Gaelic)
    (36, "sq"),            // Albanian
    (37, "ro"),            // Romanian
    (38, "cs"),            // Czech
    (39, "sk"),            // Slovak
    (40, "sl"),            // Slovenian
    (41, "yi"),            // Yiddish
    (42, "sr"),            // Serbian
    (43, "mk"),            // Macedonian
    (44, "bg"),            // Bulgarian
    (45, "uk"),            // Ukrainian
    (46, "be"),            // Byelorussian
    (47, "uz"),            // Uzbek
    (48, "kk"),            // Kazakh
    (49, "az-Cyrl"),       // Azerbaijani (Cyrillic)
    (50, "az-Arab"),       // Azerbaijani (Arabic)
    (51, "hy"),            // Armenian
    (52, "ka"),            // Georgian
    (53, "mo"),            // Moldavian
    (54, "ky"),            // Kirghiz
    (55, "tg"),            // Tajiki
    (56, "tk"),            // Turkmen
    (57, "mn-Mong"),       // Mongolian (Traditional)
    (58, "mn-Cyrl"),       // Mongolian (Cyrillic)
    (59, "ps"),            // Pashto
    (60, "ku"),            // Kurdish
    (61, "ks"),            // Kashmiri
    (62, "sd"),            // Sindhi
    (63, "bo"),            // Tibetan
    (64, "ne"),            // Nepali
    (65, "sa"),            // Sanskrit
    (66, "mr"),            // Marathi
    (67, "bn"),            // Bengali
    (68, "as"),            // Assamese
    (69, "gu"),            // Gujarati
    (70, "pa"),            // Punjabi
    (71, "or"),            // Oriya
    (72, "ml"),            // Malayalam
    (73, "kn"),            // Kannada
    (74, "ta"),            // Tamil
    (75, "te"),            // Telugu
    (76, "si"),            // Sinhalese
    (77, "my"),            // Burmese
    (78, "km"),            // Khmer
    (79, "lo"),            // Lao
    (80, "vi"),            // Vietnamese
    (81, "id"),            // Indonesian
    (82, "tl"),            // Tagalog
    (83, "ms-Latn"),       // Malay (Roman)
    (84, "ms-Arab"),       // Malay (Arabic)
    (85, "am"),            // Amharic
    (86, "ti"),            // Tigrinya
    (87, "om"),            // Oromo
    (88, "so"),            // Somali
    (89, "sw"),            // Swahili
    (90, "rw"),            // Kinyarwanda/Ruanda
    (91, "rn"),            // Rundi
    (92, "ny"),            // Nyanja/Chewa
    (93, "mg"),            // Malagasy
    (94, "eo"),            // Esperanto
    (128, "cy"),           // Welsh
    (129, "eu"),           // Basque
    (130, "ca"),           // Catalan
    (131, "la"),           // Latin
    (132, "qu"),           // Quechua
    (133, "gn"),           // Guarani
    (134, "ay"),           // Aymara
    (135, "tt"),           // Tatar
    (136, "ug"),           // Uighur
    (137, "dz"),           // Dzongkha
    (138, "jv-Latn"),      // Javanese (Roman)
    (139, "su-Latn"),      // Sundanese (Roman)
    (140, "gl"),           // Galician
    (141, "af"),           // Afrikaans
    (142, "br"),           // Breton
    (143, "iu"),           // Inuktitut
    (144, "gd"),           // Scottish (Gaelic)
    (145, "gv"),           // Manx (Gaelic)
    (146, "ga"),           // Irish (Gaelic with Lenition)
    (147, "to"),           // Tongan
    (148, "el"),           // Greek (Polytonic)
    (149, "kl"),           // Greenlandic
    (150, "az-Latn"),      // Azerbaijani (Roman)
    (151, "nn"),           // Nynorsk
    // Windows LCIDs
    (0x0401, "ar-SA"),        // Arabic
    (0x0402, "bg-BG"),        // Bulgarian
    (0x0403, "ca-ES"),        // Catalan
    (0x0404, "zh-TW"),        // Chinese (Traditional)
    (0x0405, "cs-CZ"),        // Czech
    (0x0406, "da-DK"),        // Danish
    (0x0407, "de-DE"),        // German
    (0x0408, "el-GR"),        // Greek
    (0x0409, "en-US"),        // English
    (0x040a, "es-ES_tradnl"), // Spanish
    (0x040b, "fi-FI"),        // Finnish
    (0x040c, "fr-FR"),        // French
    (0x040d, "he-IL"),        // Hebrew
    (0x040d, "he"),           // Hebrew
    (0x040e, "hu-HU"),        // Hungarian
    (0x040e, "hu"),           // Hungarian
    (0x040f, "is-IS"),        // Icelandic
    (0x0410, "it-IT"),        // Italian
    (0x0411, "ja-JP"),        // Japanese
    (0x0412, "ko-KR"),        // Korean
    (0x0413, "nl-NL"),        // Dutch
    (0x0414, "nb-NO"),        // Norwegian (Bokmål)
    (0x0415, "pl-PL"),        // Polish
    (0x0416, "pt-BR"),        // Portuguese
    (0x0417, "rm-CH"),        // Romansh
    (0x0418, "ro-RO"),        // Romanian
    (0x0419, "ru-RU"),        // Russian
    (0x041a, "hr-HR"),        // Croatian
    (0x041b, "sk-SK"),        // Slovak
    (0x041c, "sq-AL"),        // Albanian
    (0x041d, "sv-SE"),        // Swedish
    (0x041e, "th-TH"),        // Thai
    (0x041f, "tr-TR"),        // Turkish
    (0x0420, "ur-PK"),        // Urdu
    (0x0421, "id-ID"),        // Indonesian
    (0x0422, "uk-UA"),        // Ukrainian
    (0x0423, "be-BY"),        // Belarusian
    (0x0424, "sl-SI"),        // Slovenian
    (0x0425, "et-EE"),        // Estonian
    (0x0426, "lv-LV"),        // Latvian
    (0x0427, "lt-LT"),        // Lithuanian
    (0x0428, "tg-Cyrl-TJ"),   // Tajik (Cyrillic)
    (0x0429, "fa-IR"),        // Persian
    (0x042a, "vi-VN"),        // Vietnamese
    (0x042b, "hy-AM"),        // Armenian
    (0x042c, "az-Latn-AZ"),   // Azeri (Latin)
    (0x042d, "eu-ES"),        // Basque
    (0x042e, "hsb-DE"),       // Upper Sorbian
    (0x042f, "mk-MK"),        // Macedonian (FYROM)
    (0x0432, "tn-ZA"),        // Setswana
    (0x0434, "xh-ZA"),        // isiXhosa
    (0x0435, "zu-ZA"),        // isiZulu
    (0x0436, "af-ZA"),        // Afrikaans
    (0x0437, "ka-GE"),        // Georgian
    (0x0438, "fo-FO"),        // Faroese
    (0x0439, "hi-IN"),        // Hindi
    (0x043a, "mt-MT"),        // Maltese
    (0x043b, "se-NO"),        // Sami (Northern)
    (0x043e, "ms-MY"),        // Malay
    (0x043f, "kk-KZ"),        // Kazakh
    (0x0440, "ky-KG"),        // Kyrgyz
    (0x0441, "sw-KE"),        // Kiswahili
    (0x0442, "tk-TM"),        // Turkmen
    (0x0443, "uz-Latn-UZ"),   // Uzbek (Latin)
    (0x0443, "uz"),           // Uzbek
    (0x0444, "tt-RU"),        // Tatar
    (0x0445, "bn-IN"),        // Bengali
    (0x0446, "pa-IN"),        // Punjabi
    (0x0447, "gu-IN"),        // Gujarati
    (0x0448, "or-IN"),        // Oriya
    (0x0449, "ta-IN"),        // Tamil
    (0x044a, "te-IN"),        // Telugu
    (0x044b, "kn-IN"),        // Kannada
    (0x044c, "ml-IN"),        // Malayalam
    (0x044d, "as-IN"),        // Assamese
    (0x044e, "mr-IN"),        // Marathi
    (0x044f, "sa-IN"),        // Sanskrit
    (0x0450, "mn-Cyrl"),      // Mongolian (Cyrillic)
    (0x0451, "bo-CN"),        // Tibetan
    (0x0452, "cy-GB"),        // Welsh
    (0x0453, "km-KH"),        // Khmer
    (0x0454, "lo-LA"),        // Lao
    (0x0456, "gl-ES"),        // Galician
    (0x0457, "kok-IN"),       // Konkani
    (0x045a, "syr-SY"),       // Syriac
    (0x045b, "si-LK"),        // Sinhala
    (0x045d, "iu-Cans-CA"),   // Inuktitut (Syllabics)
    (0x045e, "am-ET"),        // Amharic
    (0x0461, "ne-NP"),        // Nepali
    (0x0462, "fy-NL"),        // Frisian
    (0x0463, "ps-AF"),        // Pashto
    (0x0464, "fil-PH"),       // Filipino
    (0x0465, "dv-MV"),        // Divehi
    (0x0468, "ha-Latn-NG"),   // Hausa (Latin)
    (0x046a, "yo-NG"),        // Yoruba
    (0x046b, "quz-BO"),       // Quechua
    (0x046c, "nso-ZA"),       // Sesotho sa Leboa
    (0x046d, "ba-RU"),        // Bashkir
    (0x046e, "lb-LU"),        // Luxembourgish
    (0x046f, "kl-GL"),        // Greenlandic
    (0x0470, "ig-NG"),        // Igbo
    (0x0478, "ii-CN"),        // Yi
    (0x047a, "arn-CL"),       // Mapudungun
    (0x047c, "moh-CA"),       // Mohawk
    (0x047e, "br-FR"),        // Breton
    (0x0480, "ug-CN"),        // Uyghur
    (0x0481, "mi-NZ"),        // Maori
    (0x0482, "oc-FR"),        // Occitan
    (0x0483, "co-FR"),        // Corsican
    (0x0484, "gsw-FR"),       // Alsatian
    (0x0485, "sah-RU"),       // Yakut
    (0x0486, "qut-GT"),       // K'iche
    (0x0487, "rw-RW"),        // Kinyarwanda
    (0x0488, "wo-SN"),        // Wolof
    (0x048c, "prs-AF"),       // Dari
    (0x0491, "gd-GB"),        // Scottish Gaelic
    (0x0801, "ar-IQ"),        // Arabic
    (0x0804, "zh-Hans"),      // Chinese (Simplified)
    (0x0807, "de-CH"),        // German
    (0x0809, "en-GB"),        // English
    (0x080a, "es-MX"),        // Spanish
    (0x080c, "fr-BE"),        // French
    (0x0810, "it-CH"),        // Italian
    (0x0813, "nl-BE"),        // Dutch
    (0x0814, "nn-NO"),        // Norwegian (Nynorsk)
    (0x0816, "pt-PT"),        // Portuguese
    (0x081a, "sr-Latn-CS"),   // Serbian (Latin)
    (0x081d, "sv-FI"),        // Swedish
    (0x082c, "az-Cyrl-AZ"),   // Azeri (Cyrillic)
    (0x082e, "dsb-DE"),       // Lower Sorbian
    (0x082e, "dsb"),          // Lower Sorbian
    (0x083b, "se-SE"),        // Sami (Northern)
    (0x083c, "ga-IE"),        // Irish
    (0x083e, "ms-BN"),        // Malay
    (0x0843, "uz-Cyrl-UZ"),   // Uzbek (Cyrillic)
    (0x0845, "bn-BD"),        // Bengali
    (0x0850, "mn-Mong-CN"),   // Mongolian (Traditional Mongolian)
    (0x085d, "iu-Latn-CA"),   // Inuktitut (Latin)
    (0x085f, "tzm-Latn-DZ"),  // Tamazight (Latin)
    (0x086b, "quz-EC"),       // Quechua
    (0x0c01, "ar-EG"),        // Arabic
    (0x0c04, "zh-Hant"),      // Chinese (Traditional)
    (0x0c07, "de-AT"),        // German
    (0x0c09, "en-AU"),        // English
    (0x0c0a, "es-ES"),        // Spanish
    (0x0c0c, "fr-CA"),        // French
    (0x0c1a, "sr-Cyrl-CS"),   // Serbian (Cyrillic)
    (0x0c3b, "se-FI"),        // Sami (Northern)
    (0x0c6b, "quz-PE"),       // Quechua
    (0x1001, "ar-LY"),        // Arabic
    (0x1004, "zh-SG"),        // Chinese (Simplified)
    (0x1007, "de-LU"),        // German
    (0x1009, "en-CA"),        // English
    (0x100a, "es-GT"),        // Spanish
    (0x100c, "fr-CH"),        // French
    (0x101a, "hr-BA"),        // Croatian (Latin)
    (0x103b, "smj-NO"),       // Sami (Lule)
    (0x1401, "ar-DZ"),        // Arabic
    (0x1404, "zh-MO"),        // Chinese (Traditional)
    (0x1407, "de-LI"),        // German
    (0x1409, "en-NZ"),        // English
    (0x140a, "es-CR"),        // Spanish
    (0x140c, "fr-LU"),        // French
    (0x141a, "bs-Latn-BA"),   // Bosnian (Latin)
    (0x141a, "bs"),           // Bosnian
    (0x143b, "smj-SE"),       // Sami (Lule)
    (0x143b, "smj"),          // Sami (Lule)
    (0x1801, "ar-MA"),        // Arabic
    (0x1809, "en-IE"),        // English
    (0x180a, "es-PA"),        // Spanish
    (0x180c, "fr-MC"),        // French
    (0x181a, "sr-Latn-BA"),   // Serbian (Latin)
    (0x183b, "sma-NO"),       // Sami (Southern)
    (0x1c01, "ar-TN"),        // Arabic
    (0x1c09, "en-ZA"),        // English
    (0x1c0a, "es-DO"),        // Spanish
    (0x1c1a, "sr-Cyrl-BA"),   // Serbian (Cyrillic)
    (0x1c3b, "sma-SE"),       // Sami (Southern)
    (0x1c3b, "sma"),          // Sami (Southern)
    (0x2001, "ar-OM"),        // Arabic
    (0x2009, "en-JM"),        // English
    (0x200a, "es-VE"),        // Spanish
    (0x201a, "bs-Cyrl-BA"),   // Bosnian (Cyrillic)
    (0x201a, "bs-Cyrl"),      // Bosnian (Cyrillic)
    (0x203b, "sms-FI"),       // Sami (Skolt)
    (0x203b, "sms"),          // Sami (Skolt)
    (0x2401, "ar-YE"),        // Arabic
    (0x2409, "en-029"),       // English
    (0x240a, "es-CO"),        // Spanish
    (0x241a, "sr-Latn-RS"),   // Serbian (Latin)
    (0x243b, "smn-FI"),       // Sami (Inari)
    (0x2801, "ar-SY"),        // Arabic
    (0x2809, "en-BZ"),        // English
    (0x280a, "es-PE"),        // Spanish
    (0x281a, "sr-Cyrl-RS"),   // Serbian (Cyrillic)
    (0x2c01, "ar-JO"),        // Arabic
    (0x2c09, "en-TT"),        // English
    (0x2c0a, "es-AR"),        // Spanish
    (0x2c1a, "sr-Latn-ME"),   // Serbian (Latin)
    (0x3001, "ar-LB"),        // Arabic
    (0x3009, "en-ZW"),        // English
    (0x300a, "es-EC"),        // Spanish
    (0x301a, "sr-Cyrl-ME"),   // Serbian (Cyrillic)
    (0x3401, "ar-KW"),        // Arabic
    (0x3409, "en-PH"),        // English
    (0x340a, "es-CL"),        // Spanish
    (0x3801, "ar-AE"),        // Arabic
    (0x380a, "es-UY"),        // Spanish
    (0x3c01, "ar-BH"),        // Arabic
    (0x3c0a, "es-PY"),        // Spanish
    (0x4001, "ar-QA"),        // Arabic
    (0x4009, "en-IN"),        // English
    (0x400a, "es-BO"),        // Spanish
    (0x4409, "en-MY"),        // English
    (0x440a, "es-SV"),        // Spanish
    (0x4809, "en-SG"),        // English
    (0x480a, "es-HN"),        // Spanish
    (0x4c0a, "es-NI"),        // Spanish
    (0x500a, "es-PR"),        // Spanish
    (0x540a, "es-US"),        // Spanish
];

/// Translate a Mac Language Designator or Windows LCID to a BCP-47 string.
///
/// Uses lower-bound binary search (`partition_point`), matching `SkTSearch`
/// bit-for-bit (including selecting the first entry for duplicate LCIDs).
/// Returns `"und"` if unknown.
pub fn bcp47_from_language_id(language_id: u16) -> &'static str {
    let idx = BCP47_FROM_LANGUAGE_ID.partition_point(|&(id, _)| id < language_id);
    if idx < BCP47_FROM_LANGUAGE_ID.len() && BCP47_FROM_LANGUAGE_ID[idx].0 == language_id {
        BCP47_FROM_LANGUAGE_ID[idx].1
    } else {
        "und"
    }
}

/// Decoded `'name'` table record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameTableRecord {
    pub name: String,
    pub language: String,
    /// Host-endian OpenType NameID.
    pub name_id: u16,
}

/// Size in bytes of the OpenType `'name'` table header.
pub const NAME_TABLE_HEADER_SIZE: usize = 6;
/// Size in bytes of one OpenType `'name'` record.
pub const NAME_RECORD_SIZE: usize = 12;
/// Size in bytes of the Format 1 `langTagCount` field.
pub const FORMAT1_EXT_HEADER_SIZE: usize = 2;
/// Size in bytes of one Format 1 `LangTagRecord`.
pub const LANG_TAG_RECORD_SIZE: usize = 4;

/// Stateful iterator over an OpenType `'name'` table.
///
/// Mirrors `SkOTTableName::Iterator`.
#[derive(Debug, Clone)]
pub struct NameTableIterator<'a> {
    data: &'a [u8],
    index: usize,
    filter_type: Option<u16>,
}

impl<'a> NameTableIterator<'a> {
    /// Iterate over all records regardless of NameID (`fType == -1`).
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            index: 0,
            filter_type: None,
        }
    }

    /// Iterate over records matching a specific host-endian NameID.
    pub fn with_type(data: &'a [u8], filter_type: u16) -> Self {
        Self {
            data,
            index: 0,
            filter_type: Some(filter_type),
        }
    }

    /// Construct with explicit starting index and optional filter type (used by FFI bridge).
    pub fn with_state(data: &'a [u8], index: usize, filter_type: Option<u16>) -> Self {
        Self {
            data,
            index,
            filter_type,
        }
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn reset(&mut self, filter_type: u16) {
        self.index = 0;
        self.filter_type = Some(filter_type);
    }

    /// Advance to the next matching record, mirroring `SkOTTableName::Iterator::next`.
    pub fn next_record(&mut self) -> Option<NameTableRecord> {
        if self.data.len() < NAME_TABLE_HEADER_SIZE {
            return None;
        }

        let format = u16::from_be_bytes([self.data[0], self.data[1]]);
        let count = u16::from_be_bytes([self.data[2], self.data[3]]) as usize;
        let string_table_offset = u16::from_be_bytes([self.data[4], self.data[5]]) as usize;

        if self.data.len() < string_table_offset {
            return None;
        }

        let name_records = &self.data[NAME_TABLE_HEADER_SIZE..];
        let name_records_size = name_records.len();
        let string_table = &self.data[string_table_offset..];
        let string_table_size = string_table.len();

        let name_records_max = count.min(name_records_size / NAME_RECORD_SIZE);

        let (rec_platform_id, rec_encoding_id, rec_language_id, rec_name_id, rec_length, rec_offset) = loop {
            if self.index >= name_records_max {
                return None;
            }
            let off = self.index * NAME_RECORD_SIZE;
            self.index += 1;

            let rec = &name_records[off..off + NAME_RECORD_SIZE];
            let platform = u16::from_be_bytes([rec[0], rec[1]]);
            let encoding = u16::from_be_bytes([rec[2], rec[3]]);
            let language = u16::from_be_bytes([rec[4], rec[5]]);
            let nid = u16::from_be_bytes([rec[6], rec[7]]);
            let length = u16::from_be_bytes([rec[8], rec[9]]) as usize;
            let offset = u16::from_be_bytes([rec[10], rec[11]]) as usize;

            if let Some(wanted) = self.filter_type {
                if nid != wanted {
                    continue;
                }
            }
            break (platform, encoding, language, nid, length, offset);
        };

        if string_table_size < rec_offset + rec_length {
            return None;
        }
        let name_bytes = &string_table[rec_offset..rec_offset + rec_length];

        let decoded_name = match rec_platform_id {
            platform_id::WINDOWS => {
                if rec_encoding_id != encoding_id::windows::UNICODE_BMP_UCS2
                    && rec_encoding_id != encoding_id::windows::UNICODE_UCS4
                    && rec_encoding_id != encoding_id::windows::SYMBOL
                {
                    String::new()
                } else {
                    decode_utf16be(name_bytes)
                }
            }
            platform_id::UNICODE | platform_id::ISO => decode_utf16be(name_bytes),
            platform_id::MACINTOSH => {
                if rec_encoding_id != encoding_id::macintosh::ROMAN {
                    String::new()
                } else {
                    decode_mac_roman(name_bytes)
                }
            }
            platform_id::CUSTOM | _ => String::new(),
        };

        // Handle format 1 languages.
        if format == FORMAT_1 && rec_language_id >= 0x8000 {
            let lang_tag_index = (rec_language_id - 0x8000) as usize;
            let all_records_bytes = count * NAME_RECORD_SIZE;
            if name_records_size < all_records_bytes {
                return None;
            }
            let format1_ext = &name_records[all_records_bytes..];
            if format1_ext.len() < FORMAT1_EXT_HEADER_SIZE {
                return None;
            }
            let lang_tag_count = u16::from_be_bytes([format1_ext[0], format1_ext[1]]) as usize;
            let lang_tag_records = &format1_ext[FORMAT1_EXT_HEADER_SIZE..];
            if lang_tag_index < lang_tag_count {
                let needed = (lang_tag_index + 1) * LANG_TAG_RECORD_SIZE;
                if lang_tag_records.len() < needed {
                    return None;
                }
                let tag_off = lang_tag_index * LANG_TAG_RECORD_SIZE;
                let lang_len =
                    u16::from_be_bytes([lang_tag_records[tag_off], lang_tag_records[tag_off + 1]])
                        as usize;
                let lang_offset = u16::from_be_bytes([
                    lang_tag_records[tag_off + 2],
                    lang_tag_records[tag_off + 3],
                ]) as usize;

                if self.data.len() < string_table_offset + lang_offset + lang_len {
                    return None;
                }
                let lang_bytes = &string_table[lang_offset..lang_offset + lang_len];
                return Some(NameTableRecord {
                    name: decoded_name,
                    language: decode_utf16be(lang_bytes),
                    name_id: rec_name_id,
                });
            }
        }

        // Format 0 languages (or format 1 out-of-range lang_tag_index fallback).
        let language = bcp47_from_language_id(rec_language_id).to_string();
        Some(NameTableRecord {
            name: decoded_name,
            language,
            name_id: rec_name_id,
        })
    }
}

impl Iterator for NameTableIterator<'_> {
    type Item = NameTableRecord;

    fn next(&mut self) -> Option<Self::Item> {
        self.next_record()
    }
}

/// Owned multi-type localized string iterator over an OpenType `'name'` table.
///
/// Mirrors `SkOTUtils::LocalizedStrings_NameTable`.
#[derive(Debug, Clone)]
pub struct LocalizedNameTableIterator {
    data: Vec<u8>,
    types: Vec<u16>,
    types_index: usize,
    record_index: usize,
}

impl LocalizedNameTableIterator {
    pub fn new(data: Vec<u8>, types: Vec<u16>) -> Self {
        Self {
            data,
            types,
            types_index: 0,
            record_index: 0,
        }
    }

    pub fn for_family_names(data: Vec<u8>) -> Self {
        Self::new(data, FAMILY_NAME_TYPES.to_vec())
    }

    pub fn next_localized(&mut self) -> Option<(String, String)> {
        if self.types.is_empty() || self.types_index >= self.types.len() {
            return None;
        }
        loop {
            let mut iter = NameTableIterator::with_state(
                &self.data,
                self.record_index,
                Some(self.types[self.types_index]),
            );
            if let Some(rec) = iter.next_record() {
                self.record_index = iter.index();
                return Some((rec.name, rec.language));
            }
            if self.types.len() == self.types_index + 1 {
                self.record_index = iter.index();
                return None;
            }
            self.types_index += 1;
            self.record_index = 0;
        }
    }
}

/// Single localized string iterator.
///
/// Mirrors `SkOTUtils::LocalizedStrings_SingleName`.
#[derive(Debug, Clone)]
pub struct LocalizedSingleName {
    name: String,
    language: String,
    has_next: bool,
}

impl LocalizedSingleName {
    pub fn new(name: String, language: String) -> Self {
        Self {
            name,
            language,
            has_next: true,
        }
    }

    pub fn next_localized(&mut self) -> Option<(String, String)> {
        if self.has_next {
            self.has_next = false;
            Some((self.name.clone(), self.language.clone()))
        } else {
            None
        }
    }
}
