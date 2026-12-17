#![forbid(unsafe_code)]

//! Safe Rust port of `src/utils/SkParseColor.cpp`.

use crate::parse::find_hex;
use skia_rs_color::color::{color_get_a, color_set_argb, Color};

#[inline]
const fn sk_color_set_argb(a: u32, r: u32, g: u32, b: u32) -> Color {
    color_set_argb(a, r, g, b)
}

#[inline]
const fn sk_color_set_rgb(r: u32, g: u32, b: u32) -> u32 {
    sk_color_set_argb(0xFF, r, g, b)
}

#[inline]
const fn nib2byte(n: u32) -> u32 {
    (n << 4) | n
}

/// Exact sorted table of 140 CSS/SVG named colors matching `SkParseColor.cpp`.
const NAMED_COLORS: [(&[u8], u32); 140] = [
    (b"aliceblue", sk_color_set_rgb(0xf0, 0xf8, 0xff)),
    (b"antiquewhite", sk_color_set_rgb(0xfa, 0xeb, 0xd7)),
    (b"aqua", sk_color_set_rgb(0x00, 0xff, 0xff)),
    (b"aquamarine", sk_color_set_rgb(0x7f, 0xff, 0xd4)),
    (b"azure", sk_color_set_rgb(0xf0, 0xff, 0xff)),
    (b"beige", sk_color_set_rgb(0xf5, 0xf5, 0xdc)),
    (b"bisque", sk_color_set_rgb(0xff, 0xe4, 0xc4)),
    (b"black", sk_color_set_rgb(0x00, 0x00, 0x00)),
    (b"blanchedalmond", sk_color_set_rgb(0xff, 0xeb, 0xcd)),
    (b"blue", sk_color_set_rgb(0x00, 0x00, 0xff)),
    (b"blueviolet", sk_color_set_rgb(0x8a, 0x2b, 0xe2)),
    (b"brown", sk_color_set_rgb(0xa5, 0x2a, 0x2a)),
    (b"burlywood", sk_color_set_rgb(0xde, 0xb8, 0x87)),
    (b"cadetblue", sk_color_set_rgb(0x5f, 0x9e, 0xa0)),
    (b"chartreuse", sk_color_set_rgb(0x7f, 0xff, 0x00)),
    (b"chocolate", sk_color_set_rgb(0xd2, 0x69, 0x1e)),
    (b"coral", sk_color_set_rgb(0xff, 0x7f, 0x50)),
    (b"cornflowerblue", sk_color_set_rgb(0x64, 0x95, 0xed)),
    (b"cornsilk", sk_color_set_rgb(0xff, 0xf8, 0xdc)),
    (b"crimson", sk_color_set_rgb(0xdc, 0x14, 0x3c)),
    (b"cyan", sk_color_set_rgb(0x00, 0xff, 0xff)),
    (b"darkblue", sk_color_set_rgb(0x00, 0x00, 0x8b)),
    (b"darkcyan", sk_color_set_rgb(0x00, 0x8b, 0x8b)),
    (b"darkgoldenrod", sk_color_set_rgb(0xb8, 0x86, 0x0b)),
    (b"darkgray", sk_color_set_rgb(0xa9, 0xa9, 0xa9)),
    (b"darkgreen", sk_color_set_rgb(0x00, 0x64, 0x00)),
    (b"darkkhaki", sk_color_set_rgb(0xbd, 0xb7, 0x6b)),
    (b"darkmagenta", sk_color_set_rgb(0x8b, 0x00, 0x8b)),
    (b"darkolivegreen", sk_color_set_rgb(0x55, 0x6b, 0x2f)),
    (b"darkorange", sk_color_set_rgb(0xff, 0x8c, 0x00)),
    (b"darkorchid", sk_color_set_rgb(0x99, 0x32, 0xcc)),
    (b"darkred", sk_color_set_rgb(0x8b, 0x00, 0x00)),
    (b"darksalmon", sk_color_set_rgb(0xe9, 0x96, 0x7a)),
    (b"darkseagreen", sk_color_set_rgb(0x8f, 0xbc, 0x8f)),
    (b"darkslateblue", sk_color_set_rgb(0x48, 0x3d, 0x8b)),
    (b"darkslategray", sk_color_set_rgb(0x2f, 0x4f, 0x4f)),
    (b"darkturquoise", sk_color_set_rgb(0x00, 0xce, 0xd1)),
    (b"darkviolet", sk_color_set_rgb(0x94, 0x00, 0xd3)),
    (b"deeppink", sk_color_set_rgb(0xff, 0x14, 0x93)),
    (b"deepskyblue", sk_color_set_rgb(0x00, 0xbf, 0xff)),
    (b"dimgray", sk_color_set_rgb(0x69, 0x69, 0x69)),
    (b"dodgerblue", sk_color_set_rgb(0x1e, 0x90, 0xff)),
    (b"firebrick", sk_color_set_rgb(0xb2, 0x22, 0x22)),
    (b"floralwhite", sk_color_set_rgb(0xff, 0xfa, 0xf0)),
    (b"forestgreen", sk_color_set_rgb(0x22, 0x8b, 0x22)),
    (b"fuchsia", sk_color_set_rgb(0xff, 0x00, 0xff)),
    (b"gainsboro", sk_color_set_rgb(0xdc, 0xdc, 0xdc)),
    (b"ghostwhite", sk_color_set_rgb(0xf8, 0xf8, 0xff)),
    (b"gold", sk_color_set_rgb(0xff, 0xd7, 0x00)),
    (b"goldenrod", sk_color_set_rgb(0xda, 0xa5, 0x20)),
    (b"gray", sk_color_set_rgb(0x80, 0x80, 0x80)),
    (b"green", sk_color_set_rgb(0x00, 0x80, 0x00)),
    (b"greenyellow", sk_color_set_rgb(0xad, 0xff, 0x2f)),
    (b"honeydew", sk_color_set_rgb(0xf0, 0xff, 0xf0)),
    (b"hotpink", sk_color_set_rgb(0xff, 0x69, 0xb4)),
    (b"indianred", sk_color_set_rgb(0xcd, 0x5c, 0x5c)),
    (b"indigo", sk_color_set_rgb(0x4b, 0x00, 0x82)),
    (b"ivory", sk_color_set_rgb(0xff, 0xff, 0xf0)),
    (b"khaki", sk_color_set_rgb(0xf0, 0xe6, 0x8c)),
    (b"lavender", sk_color_set_rgb(0xe6, 0xe6, 0xfa)),
    (b"lavenderblush", sk_color_set_rgb(0xff, 0xf0, 0xf5)),
    (b"lawngreen", sk_color_set_rgb(0x7c, 0xfc, 0x00)),
    (b"lemonchiffon", sk_color_set_rgb(0xff, 0xfa, 0xcd)),
    (b"lightblue", sk_color_set_rgb(0xad, 0xd8, 0xe6)),
    (b"lightcoral", sk_color_set_rgb(0xf0, 0x80, 0x80)),
    (b"lightcyan", sk_color_set_rgb(0xe0, 0xff, 0xff)),
    (b"lightgoldenrodyellow", sk_color_set_rgb(0xfa, 0xfa, 0xd2)),
    (b"lightgreen", sk_color_set_rgb(0x90, 0xee, 0x90)),
    (b"lightgrey", sk_color_set_rgb(0xd3, 0xd3, 0xd3)),
    (b"lightpink", sk_color_set_rgb(0xff, 0xb6, 0xc1)),
    (b"lightsalmon", sk_color_set_rgb(0xff, 0xa0, 0x7a)),
    (b"lightseagreen", sk_color_set_rgb(0x20, 0xb2, 0xaa)),
    (b"lightskyblue", sk_color_set_rgb(0x87, 0xce, 0xfa)),
    (b"lightslategray", sk_color_set_rgb(0x77, 0x88, 0x99)),
    (b"lightsteelblue", sk_color_set_rgb(0xb0, 0xc4, 0xde)),
    (b"lightyellow", sk_color_set_rgb(0xff, 0xff, 0xe0)),
    (b"lime", sk_color_set_rgb(0x00, 0xff, 0x00)),
    (b"limegreen", sk_color_set_rgb(0x32, 0xcd, 0x32)),
    (b"linen", sk_color_set_rgb(0xfa, 0xf0, 0xe6)),
    (b"magenta", sk_color_set_rgb(0xff, 0x00, 0xff)),
    (b"maroon", sk_color_set_rgb(0x80, 0x00, 0x00)),
    (b"mediumaquamarine", sk_color_set_rgb(0x66, 0xcd, 0xaa)),
    (b"mediumblue", sk_color_set_rgb(0x00, 0x00, 0xcd)),
    (b"mediumorchid", sk_color_set_rgb(0xba, 0x55, 0xd3)),
    (b"mediumpurple", sk_color_set_rgb(0x93, 0x70, 0xdb)),
    (b"mediumseagreen", sk_color_set_rgb(0x3c, 0xb3, 0x71)),
    (b"mediumslateblue", sk_color_set_rgb(0x7b, 0x68, 0xee)),
    (b"mediumspringgreen", sk_color_set_rgb(0x00, 0xfa, 0x9a)),
    (b"mediumturquoise", sk_color_set_rgb(0x48, 0xd1, 0xcc)),
    (b"mediumvioletred", sk_color_set_rgb(0xc7, 0x15, 0x85)),
    (b"midnightblue", sk_color_set_rgb(0x19, 0x19, 0x70)),
    (b"mintcream", sk_color_set_rgb(0xf5, 0xff, 0xfa)),
    (b"mistyrose", sk_color_set_rgb(0xff, 0xe4, 0xe1)),
    (b"moccasin", sk_color_set_rgb(0xff, 0xe4, 0xb5)),
    (b"navajowhite", sk_color_set_rgb(0xff, 0xde, 0xad)),
    (b"navy", sk_color_set_rgb(0x00, 0x00, 0x80)),
    (b"oldlace", sk_color_set_rgb(0xfd, 0xf5, 0xe6)),
    (b"olive", sk_color_set_rgb(0x80, 0x80, 0x00)),
    (b"olivedrab", sk_color_set_rgb(0x6b, 0x8e, 0x23)),
    (b"orange", sk_color_set_rgb(0xff, 0xa5, 0x00)),
    (b"orangered", sk_color_set_rgb(0xff, 0x45, 0x00)),
    (b"orchid", sk_color_set_rgb(0xda, 0x70, 0xd6)),
    (b"palegoldenrod", sk_color_set_rgb(0xee, 0xe8, 0xaa)),
    (b"palegreen", sk_color_set_rgb(0x98, 0xfb, 0x98)),
    (b"paleturquoise", sk_color_set_rgb(0xaf, 0xee, 0xee)),
    (b"palevioletred", sk_color_set_rgb(0xdb, 0x70, 0x93)),
    (b"papayawhip", sk_color_set_rgb(0xff, 0xef, 0xd5)),
    (b"peachpuff", sk_color_set_rgb(0xff, 0xda, 0xb9)),
    (b"peru", sk_color_set_rgb(0xcd, 0x85, 0x3f)),
    (b"pink", sk_color_set_rgb(0xff, 0xc0, 0xcb)),
    (b"plum", sk_color_set_rgb(0xdd, 0xa0, 0xdd)),
    (b"powderblue", sk_color_set_rgb(0xb0, 0xe0, 0xe6)),
    (b"purple", sk_color_set_rgb(0x80, 0x00, 0x80)),
    (b"red", sk_color_set_rgb(0xff, 0x00, 0x00)),
    (b"rosybrown", sk_color_set_rgb(0xbc, 0x8f, 0x8f)),
    (b"royalblue", sk_color_set_rgb(0x41, 0x69, 0xe1)),
    (b"saddlebrown", sk_color_set_rgb(0x8b, 0x45, 0x13)),
    (b"salmon", sk_color_set_rgb(0xfa, 0x80, 0x72)),
    (b"sandybrown", sk_color_set_rgb(0xf4, 0xa4, 0x60)),
    (b"seagreen", sk_color_set_rgb(0x2e, 0x8b, 0x57)),
    (b"seashell", sk_color_set_rgb(0xff, 0xf5, 0xee)),
    (b"sienna", sk_color_set_rgb(0xa0, 0x52, 0x2d)),
    (b"silver", sk_color_set_rgb(0xc0, 0xc0, 0xc0)),
    (b"skyblue", sk_color_set_rgb(0x87, 0xce, 0xeb)),
    (b"slateblue", sk_color_set_rgb(0x6a, 0x5a, 0xcd)),
    (b"slategray", sk_color_set_rgb(0x70, 0x80, 0x90)),
    (b"snow", sk_color_set_rgb(0xff, 0xfa, 0xfa)),
    (b"springgreen", sk_color_set_rgb(0x00, 0xff, 0x7f)),
    (b"steelblue", sk_color_set_rgb(0x46, 0x82, 0xb4)),
    (b"tan", sk_color_set_rgb(0xd2, 0xb4, 0x8c)),
    (b"teal", sk_color_set_rgb(0x00, 0x80, 0x80)),
    (b"thistle", sk_color_set_rgb(0xd8, 0xbf, 0xd8)),
    (b"tomato", sk_color_set_rgb(0xff, 0x63, 0x47)),
    (b"turquoise", sk_color_set_rgb(0x40, 0xe0, 0xd0)),
    (b"violet", sk_color_set_rgb(0xee, 0x82, 0xee)),
    (b"wheat", sk_color_set_rgb(0xf5, 0xde, 0xb3)),
    (b"white", sk_color_set_rgb(0xff, 0xff, 0xff)),
    (b"whitesmoke", sk_color_set_rgb(0xf5, 0xf5, 0xf5)),
    (b"yellow", sk_color_set_rgb(0xff, 0xff, 0x00)),
    (b"yellowgreen", sk_color_set_rgb(0x9a, 0xcd, 0x32)),
];

/// Port of `SkParse::FindNamedColor(const char* name, size_t len, SkColor* color)`.
pub fn find_named_color(name: &[u8]) -> Option<u32> {
    let idx = NAMED_COLORS.binary_search_by_key(&name, |&(k, _)| k).ok()?;
    Some(NAMED_COLORS[idx].1)
}

/// Port of `SkParse::FindColor(const char* value, SkColor* colorPtr)`.
/// `old_color` provides the preserved alpha for 3- and 6-digit hex forms.
/// Returns `(color, consumed_offset)`.
pub fn find_color(value: &[u8], old_color: u32) -> Option<(u32, usize)> {
    let value = match value.iter().position(|&b| b == 0) {
        Some(pos) => &value[..pos],
        None => value,
    };
    let old_alpha = color_get_a(old_color);
    if value.first() == Some(&b'#') {
        let (hex, len) = find_hex(&value[1..])?;
        if len == 3 || len == 4 {
            let a = if len == 4 {
                nib2byte(hex >> 12)
            } else {
                old_alpha
            };
            let r = nib2byte((hex >> 8) & 0xF);
            let g = nib2byte((hex >> 4) & 0xF);
            let b = nib2byte(hex & 0xF);
            Some((sk_color_set_argb(a, r, g, b), 1 + len))
        } else if len == 6 || len == 8 {
            let color = if len == 6 {
                hex | (old_alpha << 24)
            } else {
                hex
            };
            Some((color, 1 + len))
        } else {
            None
        }
    } else {
        let color = find_named_color(value)?;
        Some((color, value.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_named_colors_sorted_and_complete() {
        for pair in NAMED_COLORS.windows(2) {
            assert!(
                pair[0].0 < pair[1].0,
                "table not strictly sorted at {:?}",
                std::str::from_utf8(pair[0].0)
            );
        }
        assert_eq!(NAMED_COLORS.len(), 140);
    }

    #[test]
    fn test_parse_named_color_all_prefixes_and_suffixes() {
        for &(name, expected) in &NAMED_COLORS {
            assert_eq!(find_named_color(name), Some(expected));

            // Check partial prefixes (matching tests/ParseColorTest.cpp)
            for l in (0..name.len()).rev() {
                let prefix = &name[..l];
                let is_valid = NAMED_COLORS.iter().any(|&(k, _)| k == prefix);
                if is_valid {
                    assert!(find_named_color(prefix).is_some());
                } else {
                    assert_eq!(find_named_color(prefix), None);
                }
            }

            // Check suffix
            let mut suffixed = name.to_vec();
            suffixed.push(b'A');
            assert_eq!(find_named_color(&suffixed), None);
        }

        assert_eq!(find_named_color(b""), None);
        assert_eq!(find_named_color(b"aaa"), None);
        assert_eq!(find_named_color(b"zzz"), None);
        assert_eq!(find_named_color(b"aaaaaaaaaaaa"), None);
        assert_eq!(find_named_color(b"zzzzzzzzzzzz"), None);
    }

    #[test]
    fn test_find_color_hex_and_named() {
        assert_eq!(find_color(b"#123", 0x8000_0000), Some((0x8011_2233, 4)));
        assert_eq!(find_color(b"#4123", 0x8000_0000), Some((0x4411_2233, 5)));
        assert_eq!(find_color(b"#112233", 0xAB00_0000), Some((0xAB11_2233, 7)));
        assert_eq!(
            find_color(b"#CC112233", 0xAB00_0000),
            Some((0xCC11_2233, 9))
        );
        assert_eq!(find_color(b"#12", 0xFF00_0000), None);
        assert_eq!(find_color(b"#12345", 0xFF00_0000), None);
        assert_eq!(find_color(b"rebeccapurple", 0xFF00_0000), None);
        assert_eq!(
            find_color(b"cornflowerblue", 0x0000_0000),
            Some((0xFF64_95ED, 14))
        );
    }
}
