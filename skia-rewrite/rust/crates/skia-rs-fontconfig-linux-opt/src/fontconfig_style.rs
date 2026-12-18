//! FontConfig ↔ `SkFontStyle` mapping, FontConfig ABI constants, matrix filtering,
//! clone-style computation, sysroot path resolution, and stream-size validation.

/// FontConfig became thread-safe starting at version 2.13.93 (`21393`).
pub const FONTCONFIG_THREAD_SAFE_VERSION: i32 = 21393;

/// Maximum family name length accepted by `SkFontConfigInterfaceDirect::matchFamilyName`.
pub const MAX_FONT_FAMILY_LENGTH: usize = 2048;

/// Maximum font stream length (1 GiB).
pub const MAX_FONT_STREAM_LENGTH: usize = 1usize << 30;

/// Number of `u32` words in an `FcCharSet` 256-codepoint page bitmap (`256 / 32`).
pub const FC_CHARSET_MAP_SIZE: usize = 8;

// FontConfig weight constants (`<fontconfig/fontconfig.h>`).
pub const FC_WEIGHT_THIN: i32 = 0;
pub const FC_WEIGHT_EXTRALIGHT: i32 = 40;
pub const FC_WEIGHT_LIGHT: i32 = 50;
pub const FC_WEIGHT_DEMILIGHT: i32 = 65;
pub const FC_WEIGHT_BOOK: i32 = 75;
pub const FC_WEIGHT_REGULAR: i32 = 80;
pub const FC_WEIGHT_MEDIUM: i32 = 100;
pub const FC_WEIGHT_DEMIBOLD: i32 = 180;
pub const FC_WEIGHT_BOLD: i32 = 200;
pub const FC_WEIGHT_EXTRABOLD: i32 = 205;
pub const FC_WEIGHT_BLACK: i32 = 210;
pub const FC_WEIGHT_EXTRABLACK: i32 = 215;

// FontConfig width constants (`<fontconfig/fontconfig.h>`).
pub const FC_WIDTH_ULTRACONDENSED: i32 = 50;
pub const FC_WIDTH_EXTRACONDENSED: i32 = 63;
pub const FC_WIDTH_CONDENSED: i32 = 75;
pub const FC_WIDTH_SEMICONDENSED: i32 = 87;
pub const FC_WIDTH_NORMAL: i32 = 100;
pub const FC_WIDTH_SEMIEXPANDED: i32 = 113;
pub const FC_WIDTH_EXPANDED: i32 = 125;
pub const FC_WIDTH_EXTRAEXPANDED: i32 = 150;
pub const FC_WIDTH_ULTRAEXPANDED: i32 = 200;

// FontConfig slant constants (`<fontconfig/fontconfig.h>`).
pub const FC_SLANT_ROMAN: i32 = 0;
pub const FC_SLANT_ITALIC: i32 = 100;
pub const FC_SLANT_OBLIQUE: i32 = 110;

// FontConfig spacing constant (`<fontconfig/fontconfig.h>`).
pub const FC_PROPORTIONAL: i32 = 0;

// SkFontStyle weight constants (`include/core/SkFontStyle.h`).
pub const SK_WEIGHT_INVISIBLE: i32 = 0;
pub const SK_WEIGHT_THIN: i32 = 100;
pub const SK_WEIGHT_EXTRA_LIGHT: i32 = 200;
pub const SK_WEIGHT_LIGHT: i32 = 300;
pub const SK_WEIGHT_NORMAL: i32 = 400;
pub const SK_WEIGHT_MEDIUM: i32 = 500;
pub const SK_WEIGHT_SEMI_BOLD: i32 = 600;
pub const SK_WEIGHT_BOLD: i32 = 700;
pub const SK_WEIGHT_EXTRA_BOLD: i32 = 800;
pub const SK_WEIGHT_BLACK: i32 = 900;
pub const SK_WEIGHT_EXTRA_BLACK: i32 = 1000;

// SkFontStyle width constants (`include/core/SkFontStyle.h`).
pub const SK_WIDTH_ULTRA_CONDENSED: i32 = 1;
pub const SK_WIDTH_EXTRA_CONDENSED: i32 = 2;
pub const SK_WIDTH_CONDENSED: i32 = 3;
pub const SK_WIDTH_SEMI_CONDENSED: i32 = 4;
pub const SK_WIDTH_NORMAL: i32 = 5;
pub const SK_WIDTH_SEMI_EXPANDED: i32 = 6;
pub const SK_WIDTH_EXPANDED: i32 = 7;
pub const SK_WIDTH_EXTRA_EXPANDED: i32 = 8;
pub const SK_WIDTH_ULTRA_EXPANDED: i32 = 9;

// SkFontStyle slant constants (`include/core/SkFontStyle.h`).
pub const SK_SLANT_UPRIGHT: u8 = 0;
pub const SK_SLANT_ITALIC: u8 = 1;
pub const SK_SLANT_OBLIQUE: u8 = 2;

/// Pure-Rust representation of `SkFontStyle` matching `SkFontStyle`'s clamping rules.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct FontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl FontStyle {
    /// Creates a clamped `FontStyle`, matching `SkFontStyle::SkFontStyle(int, int, Slant)`.
    pub const fn new(weight: i32, width: i32, slant: u8) -> Self {
        let w = if weight < SK_WEIGHT_INVISIBLE {
            SK_WEIGHT_INVISIBLE
        } else if weight > SK_WEIGHT_EXTRA_BLACK {
            SK_WEIGHT_EXTRA_BLACK
        } else {
            weight
        };
        let wd = if width < SK_WIDTH_ULTRA_CONDENSED {
            SK_WIDTH_ULTRA_CONDENSED
        } else if width > SK_WIDTH_ULTRA_EXPANDED {
            SK_WIDTH_ULTRA_EXPANDED
        } else {
            width
        };
        let sl = if slant > SK_SLANT_OBLIQUE {
            SK_SLANT_OBLIQUE
        } else {
            slant
        };
        Self {
            weight: w,
            width: wd,
            slant: sl,
        }
    }

    pub const fn normal() -> Self {
        Self::new(SK_WEIGHT_NORMAL, SK_WIDTH_NORMAL, SK_SLANT_UPRIGHT)
    }
}

impl Default for FontStyle {
    fn default() -> Self {
        Self::normal()
    }
}

/// Raw FontConfig integer properties for weight, width, and slant.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct FcStyleValues {
    pub weight: i32,
    pub width: i32,
    pub slant: i32,
}

#[derive(Copy, Clone)]
struct MapRangePoint {
    old_val: f32,
    new_val: f32,
}

const FC_TO_SK_WEIGHT_RANGES: [MapRangePoint; 12] = [
    MapRangePoint { old_val: FC_WEIGHT_THIN as f32, new_val: SK_WEIGHT_THIN as f32 },
    MapRangePoint { old_val: FC_WEIGHT_EXTRALIGHT as f32, new_val: SK_WEIGHT_EXTRA_LIGHT as f32 },
    MapRangePoint { old_val: FC_WEIGHT_LIGHT as f32, new_val: SK_WEIGHT_LIGHT as f32 },
    MapRangePoint { old_val: FC_WEIGHT_DEMILIGHT as f32, new_val: 350.0 },
    MapRangePoint { old_val: FC_WEIGHT_BOOK as f32, new_val: 380.0 },
    MapRangePoint { old_val: FC_WEIGHT_REGULAR as f32, new_val: SK_WEIGHT_NORMAL as f32 },
    MapRangePoint { old_val: FC_WEIGHT_MEDIUM as f32, new_val: SK_WEIGHT_MEDIUM as f32 },
    MapRangePoint { old_val: FC_WEIGHT_DEMIBOLD as f32, new_val: SK_WEIGHT_SEMI_BOLD as f32 },
    MapRangePoint { old_val: FC_WEIGHT_BOLD as f32, new_val: SK_WEIGHT_BOLD as f32 },
    MapRangePoint { old_val: FC_WEIGHT_EXTRABOLD as f32, new_val: SK_WEIGHT_EXTRA_BOLD as f32 },
    MapRangePoint { old_val: FC_WEIGHT_BLACK as f32, new_val: SK_WEIGHT_BLACK as f32 },
    MapRangePoint { old_val: FC_WEIGHT_EXTRABLACK as f32, new_val: SK_WEIGHT_EXTRA_BLACK as f32 },
];

const FC_TO_SK_WIDTH_RANGES: [MapRangePoint; 9] = [
    MapRangePoint { old_val: FC_WIDTH_ULTRACONDENSED as f32, new_val: SK_WIDTH_ULTRA_CONDENSED as f32 },
    MapRangePoint { old_val: FC_WIDTH_EXTRACONDENSED as f32, new_val: SK_WIDTH_EXTRA_CONDENSED as f32 },
    MapRangePoint { old_val: FC_WIDTH_CONDENSED as f32, new_val: SK_WIDTH_CONDENSED as f32 },
    MapRangePoint { old_val: FC_WIDTH_SEMICONDENSED as f32, new_val: SK_WIDTH_SEMI_CONDENSED as f32 },
    MapRangePoint { old_val: FC_WIDTH_NORMAL as f32, new_val: SK_WIDTH_NORMAL as f32 },
    MapRangePoint { old_val: FC_WIDTH_SEMIEXPANDED as f32, new_val: SK_WIDTH_SEMI_EXPANDED as f32 },
    MapRangePoint { old_val: FC_WIDTH_EXPANDED as f32, new_val: SK_WIDTH_EXPANDED as f32 },
    MapRangePoint { old_val: FC_WIDTH_EXTRAEXPANDED as f32, new_val: SK_WIDTH_EXTRA_EXPANDED as f32 },
    MapRangePoint { old_val: FC_WIDTH_ULTRAEXPANDED as f32, new_val: SK_WIDTH_ULTRA_EXPANDED as f32 },
];

const SK_TO_FC_WEIGHT_RANGES: [MapRangePoint; 12] = [
    MapRangePoint { old_val: SK_WEIGHT_THIN as f32, new_val: FC_WEIGHT_THIN as f32 },
    MapRangePoint { old_val: SK_WEIGHT_EXTRA_LIGHT as f32, new_val: FC_WEIGHT_EXTRALIGHT as f32 },
    MapRangePoint { old_val: SK_WEIGHT_LIGHT as f32, new_val: FC_WEIGHT_LIGHT as f32 },
    MapRangePoint { old_val: 350.0, new_val: FC_WEIGHT_DEMILIGHT as f32 },
    MapRangePoint { old_val: 380.0, new_val: FC_WEIGHT_BOOK as f32 },
    MapRangePoint { old_val: SK_WEIGHT_NORMAL as f32, new_val: FC_WEIGHT_REGULAR as f32 },
    MapRangePoint { old_val: SK_WEIGHT_MEDIUM as f32, new_val: FC_WEIGHT_MEDIUM as f32 },
    MapRangePoint { old_val: SK_WEIGHT_SEMI_BOLD as f32, new_val: FC_WEIGHT_DEMIBOLD as f32 },
    MapRangePoint { old_val: SK_WEIGHT_BOLD as f32, new_val: FC_WEIGHT_BOLD as f32 },
    MapRangePoint { old_val: SK_WEIGHT_EXTRA_BOLD as f32, new_val: FC_WEIGHT_EXTRABOLD as f32 },
    MapRangePoint { old_val: SK_WEIGHT_BLACK as f32, new_val: FC_WEIGHT_BLACK as f32 },
    MapRangePoint { old_val: SK_WEIGHT_EXTRA_BLACK as f32, new_val: FC_WEIGHT_EXTRABLACK as f32 },
];

const SK_TO_FC_WIDTH_RANGES: [MapRangePoint; 9] = [
    MapRangePoint { old_val: SK_WIDTH_ULTRA_CONDENSED as f32, new_val: FC_WIDTH_ULTRACONDENSED as f32 },
    MapRangePoint { old_val: SK_WIDTH_EXTRA_CONDENSED as f32, new_val: FC_WIDTH_EXTRACONDENSED as f32 },
    MapRangePoint { old_val: SK_WIDTH_CONDENSED as f32, new_val: FC_WIDTH_CONDENSED as f32 },
    MapRangePoint { old_val: SK_WIDTH_SEMI_CONDENSED as f32, new_val: FC_WIDTH_SEMICONDENSED as f32 },
    MapRangePoint { old_val: SK_WIDTH_NORMAL as f32, new_val: FC_WIDTH_NORMAL as f32 },
    MapRangePoint { old_val: SK_WIDTH_SEMI_EXPANDED as f32, new_val: FC_WIDTH_SEMIEXPANDED as f32 },
    MapRangePoint { old_val: SK_WIDTH_EXPANDED as f32, new_val: FC_WIDTH_EXPANDED as f32 },
    MapRangePoint { old_val: SK_WIDTH_EXTRA_EXPANDED as f32, new_val: FC_WIDTH_EXTRAEXPANDED as f32 },
    MapRangePoint { old_val: SK_WIDTH_ULTRA_EXPANDED as f32, new_val: FC_WIDTH_ULTRAEXPANDED as f32 },
];

/// Exact port of Skia's `map_range`: linear interpolation truncated to `i32`.
#[inline]
fn map_range(value: f32, old_min: f32, old_max: f32, new_min: f32, new_max: f32) -> i32 {
    debug_assert!(old_min < old_max);
    debug_assert!(new_min <= new_max);
    (new_min + ((value - old_min) * (new_max - new_min) / (old_max - old_min))) as i32
}

/// Exact port of Skia's `map_ranges`.
fn map_ranges(val: f32, ranges: &[MapRangePoint]) -> f32 {
    if val < ranges[0].old_val {
        return ranges[0].new_val;
    }
    for i in 0..ranges.len() - 1 {
        if val < ranges[i + 1].old_val {
            return map_range(
                val,
                ranges[i].old_val,
                ranges[i + 1].old_val,
                ranges[i].new_val,
                ranges[i + 1].new_val,
            ) as f32;
        }
    }
    ranges[ranges.len() - 1].new_val
}

/// Exact port of `SkScalarRoundToInt` (`floor(x + 0.5)`).
#[inline]
fn scalar_round_to_int(x: f32) -> i32 {
    (x + 0.5).floor() as i32
}

/// Converts FontConfig `(FC_WEIGHT, FC_WIDTH, FC_SLANT)` values into an `SkFontStyle`.
pub fn skfontstyle_from_fc(fc_weight: i32, fc_width: i32, fc_slant: i32) -> FontStyle {
    let weight = map_ranges(fc_weight as f32, &FC_TO_SK_WEIGHT_RANGES);
    let width = map_ranges(fc_width as f32, &FC_TO_SK_WIDTH_RANGES);
    let slant = match fc_slant {
        FC_SLANT_ROMAN => SK_SLANT_UPRIGHT,
        FC_SLANT_ITALIC => SK_SLANT_ITALIC,
        FC_SLANT_OBLIQUE => SK_SLANT_OBLIQUE,
        _ => SK_SLANT_UPRIGHT,
    };
    FontStyle::new(
        scalar_round_to_int(weight),
        scalar_round_to_int(width),
        slant,
    )
}

/// Converts an `SkFontStyle` into FontConfig `(FC_WEIGHT, FC_WIDTH, FC_SLANT)` integers.
pub fn fc_from_skfontstyle(style: FontStyle) -> FcStyleValues {
    let weight = map_ranges(style.weight as f32, &SK_TO_FC_WEIGHT_RANGES) as i32;
    let width = map_ranges(style.width as f32, &SK_TO_FC_WIDTH_RANGES) as i32;
    let slant = match style.slant {
        SK_SLANT_UPRIGHT => FC_SLANT_ROMAN,
        SK_SLANT_ITALIC => FC_SLANT_ITALIC,
        SK_SLANT_OBLIQUE => FC_SLANT_OBLIQUE,
        _ => FC_SLANT_ROMAN,
    };
    FcStyleValues {
        weight,
        width,
        slant,
    }
}

/// Returns `true` when the runtime FontConfig library requires a global mutex around calls.
#[inline]
pub const fn fc_needs_global_lock(fc_version: i32) -> bool {
    fc_version < FONTCONFIG_THREAD_SAFE_VERSION
}

/// Returns `true` when `FC_SPACING` indicates a fixed-pitch font (`!= FC_PROPORTIONAL`).
#[inline]
pub const fn fc_is_fixed_pitch(fc_spacing: i32) -> bool {
    fc_spacing != FC_PROPORTIONAL
}

/// Computes the proxy `FontStyle` when cloning an `SkTypeface_fontconfig`.
///
/// Preserves the weight and width offset between the original proxy style and original real
/// style, and treats the original proxy slant as an override when the real slant is unchanged.
pub const fn fc_compute_clone_style(
    original_proxy: FontStyle,
    original_real: FontStyle,
    new_real: FontStyle,
) -> FontStyle {
    let weight = original_proxy
        .weight
        .saturating_add(new_real.weight - original_real.weight);
    let width = original_proxy
        .width
        .saturating_add(new_real.width - original_real.width);
    let slant = if new_real.slant == original_real.slant {
        original_proxy.slant
    } else {
        new_real.slant
    };
    FontStyle::new(weight, width, slant)
}

/// Applies FontConfig's right-handed `FcMatrix` (`[xx, xy, yx, yy]`) to Skia's left-handed
/// 2x2 post-matrix (`post2x2 = [m00, m01, m10, m11]` where `m00=scaleX, m01=skewX, m10=skewY, m11=scaleY`).
///
/// Matches `SkTypeface_fontconfig::onFilterRec`:
/// ```text
/// fm = [  xx, -xy ]
///      [ -yx,  yy ]
/// sm = sm * fm  (preConcat)
/// ```
/// Only applied when `is_outline` is `true`.
pub fn fc_filter_rec_matrix(
    post2x2: [f32; 4],
    fc_matrix: [f64; 4],
    is_outline: bool,
) -> [f32; 4] {
    if !is_outline {
        return post2x2;
    }
    let fm00 = fc_matrix[0] as f32;
    let fm01 = -(fc_matrix[1] as f32);
    let fm10 = -(fc_matrix[2] as f32);
    let fm11 = fc_matrix[3] as f32;

    let sm00 = post2x2[0];
    let sm01 = post2x2[1];
    let sm10 = post2x2[2];
    let sm11 = post2x2[3];

    // Row-major 2x2 product `sm * fm` (equivalent to SkMatrix::preConcat).
    [
        sm00 * fm00 + sm01 * fm10,
        sm00 * fm01 + sm01 * fm11,
        sm10 * fm00 + sm11 * fm10,
        sm10 * fm01 + sm11 * fm11,
    ]
}

/// Returns `true` when `SkAdvancedTypefaceMetrics::fType` should be forced to `kOther_Font`
/// because FontConfig is simulating oblique/transform (`FC_MATRIX`) or embolden (`FC_EMBOLDEN`).
#[inline]
pub const fn fc_should_mark_other_font(has_matrix: bool, embolden: bool) -> bool {
    has_matrix || embolden
}

/// Concatenates an optional FontConfig sysroot prefix with a font filename.
pub fn fc_resolve_sysroot_path(sysroot: Option<&str>, filename: &str) -> String {
    match sysroot {
        Some(root) if !root.is_empty() => {
            let mut out = String::with_capacity(root.len() + filename.len());
            out.push_str(root);
            out.push_str(filename);
            out
        }
        _ => filename.to_string(),
    }
}

/// Validates font stream length against Skia's 1 GiB safety limit.
///
/// - `SkFontMgr_FCI`: rejects `len == 0 || len >= (1 << 30)` (`allow_equal_1gb = false`).
/// - `SkFontMgr_fontconfig`: rejects `len == 0 || len > (1 << 30)` (`allow_equal_1gb = true`).
#[inline]
pub const fn fc_validate_stream_length(len: usize, allow_equal_1gb: bool) -> bool {
    if len == 0 {
        return false;
    }
    if allow_equal_1gb {
        len <= MAX_FONT_STREAM_LENGTH
    } else {
        len < MAX_FONT_STREAM_LENGTH
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_standard_weights_widths_slants() {
        let weights = [
            (FC_WEIGHT_THIN, SK_WEIGHT_THIN),
            (FC_WEIGHT_EXTRALIGHT, SK_WEIGHT_EXTRA_LIGHT),
            (FC_WEIGHT_LIGHT, SK_WEIGHT_LIGHT),
            (FC_WEIGHT_DEMILIGHT, 350),
            (FC_WEIGHT_BOOK, 380),
            (FC_WEIGHT_REGULAR, SK_WEIGHT_NORMAL),
            (FC_WEIGHT_MEDIUM, SK_WEIGHT_MEDIUM),
            (FC_WEIGHT_DEMIBOLD, SK_WEIGHT_SEMI_BOLD),
            (FC_WEIGHT_BOLD, SK_WEIGHT_BOLD),
            (FC_WEIGHT_EXTRABOLD, SK_WEIGHT_EXTRA_BOLD),
            (FC_WEIGHT_BLACK, SK_WEIGHT_BLACK),
            (FC_WEIGHT_EXTRABLACK, SK_WEIGHT_EXTRA_BLACK),
        ];
        for (fc_w, sk_w) in weights {
            let sk = skfontstyle_from_fc(fc_w, FC_WIDTH_NORMAL, FC_SLANT_ROMAN);
            assert_eq!(sk.weight, sk_w, "fc_weight {fc_w}");
            let fc = fc_from_skfontstyle(sk);
            assert_eq!(fc.weight, fc_w, "sk_weight {sk_w}");
        }

        let widths = [
            (FC_WIDTH_ULTRACONDENSED, SK_WIDTH_ULTRA_CONDENSED),
            (FC_WIDTH_EXTRACONDENSED, SK_WIDTH_EXTRA_CONDENSED),
            (FC_WIDTH_CONDENSED, SK_WIDTH_CONDENSED),
            (FC_WIDTH_SEMICONDENSED, SK_WIDTH_SEMI_CONDENSED),
            (FC_WIDTH_NORMAL, SK_WIDTH_NORMAL),
            (FC_WIDTH_SEMIEXPANDED, SK_WIDTH_SEMI_EXPANDED),
            (FC_WIDTH_EXPANDED, SK_WIDTH_EXPANDED),
            (FC_WIDTH_EXTRAEXPANDED, SK_WIDTH_EXTRA_EXPANDED),
            (FC_WIDTH_ULTRAEXPANDED, SK_WIDTH_ULTRA_EXPANDED),
        ];
        for (fc_wd, sk_wd) in widths {
            let sk = skfontstyle_from_fc(FC_WEIGHT_REGULAR, fc_wd, FC_SLANT_ROMAN);
            assert_eq!(sk.width, sk_wd);
            let fc = fc_from_skfontstyle(sk);
            assert_eq!(fc.width, fc_wd);
        }

        for (fc_sl, sk_sl) in [
            (FC_SLANT_ROMAN, SK_SLANT_UPRIGHT),
            (FC_SLANT_ITALIC, SK_SLANT_ITALIC),
            (FC_SLANT_OBLIQUE, SK_SLANT_OBLIQUE),
        ] {
            let sk = skfontstyle_from_fc(FC_WEIGHT_REGULAR, FC_WIDTH_NORMAL, fc_sl);
            assert_eq!(sk.slant, sk_sl);
            let fc = fc_from_skfontstyle(sk);
            assert_eq!(fc.slant, fc_sl);
        }
    }

    #[test]
    fn weight_interpolation_and_clamping() {
        // Below minimum clamps to THIN (100) / FC_WEIGHT_THIN (0).
        let below = skfontstyle_from_fc(-50, 10, FC_SLANT_ROMAN);
        assert_eq!(below.weight, SK_WEIGHT_THIN);
        assert_eq!(below.width, SK_WIDTH_ULTRA_CONDENSED);

        // Above maximum clamps to EXTRABLACK (1000) / ULTRA_EXPANDED (9).
        let above = skfontstyle_from_fc(500, 300, FC_SLANT_ROMAN);
        assert_eq!(above.weight, SK_WEIGHT_EXTRA_BLACK);
        assert_eq!(above.width, SK_WIDTH_ULTRA_EXPANDED);

        // Midpoint between FC_WEIGHT_MEDIUM(100)->500 and FC_WEIGHT_DEMIBOLD(180)->600:
        // fc_weight = 140 => 550
        let mid = skfontstyle_from_fc(140, FC_WIDTH_NORMAL, FC_SLANT_ROMAN);
        assert_eq!(mid.weight, 550);

        // SkWeight 0 (invisible) clamps to FC_WEIGHT_THIN (0).
        let inv = fc_from_skfontstyle(FontStyle::new(0, SK_WIDTH_NORMAL, SK_SLANT_UPRIGHT));
        assert_eq!(inv.weight, FC_WEIGHT_THIN);
    }

    #[test]
    fn thread_safety_version_threshold() {
        assert!(fc_needs_global_lock(21392));
        assert!(!fc_needs_global_lock(21393));
        assert!(!fc_needs_global_lock(21500));
    }

    #[test]
    fn clone_style_offsets_and_slant_override() {
        let orig_proxy = FontStyle::new(700, 5, SK_SLANT_OBLIQUE);
        let orig_real = FontStyle::new(400, 5, SK_SLANT_UPRIGHT);

        // Same real slant -> keep proxy slant override, shift weight by +100 -> 800.
        let cloned = fc_compute_clone_style(
            orig_proxy,
            orig_real,
            FontStyle::new(500, 6, SK_SLANT_UPRIGHT),
        );
        assert_eq!(cloned, FontStyle::new(800, 6, SK_SLANT_OBLIQUE));

        // Different real slant -> use new real slant, clamp weight at 1000.
        let cloned2 = fc_compute_clone_style(
            orig_proxy,
            orig_real,
            FontStyle::new(900, 5, SK_SLANT_ITALIC),
        );
        assert_eq!(cloned2, FontStyle::new(1000, 5, SK_SLANT_ITALIC));
    }

    #[test]
    fn filter_rec_matrix_preconcat_and_bitmap_skip() {
        // Identity post2x2 with oblique FcMatrix (xx=1, xy=0.2, yx=0, yy=1)
        let out = fc_filter_rec_matrix([1.0, 0.0, 0.0, 1.0], [1.0, 0.2, 0.0, 1.0], true);
        assert!((out[0] - 1.0).abs() < 1e-6);
        assert!((out[1] + 0.2).abs() < 1e-6);
        assert!((out[2] - 0.0).abs() < 1e-6);
        assert!((out[3] - 1.0).abs() < 1e-6);

        // Non-outline (bitmap) font ignores FcMatrix.
        let orig = [2.0, 0.5, 0.0, 2.0];
        assert_eq!(fc_filter_rec_matrix(orig, [1.0, 0.2, 0.0, 1.0], false), orig);
    }

    #[test]
    fn stream_length_and_sysroot_helpers() {
        assert!(!fc_validate_stream_length(0, false));
        assert!(!fc_validate_stream_length(0, true));
        assert!(fc_validate_stream_length(1024, false));
        assert!(!fc_validate_stream_length(MAX_FONT_STREAM_LENGTH, false));
        assert!(fc_validate_stream_length(MAX_FONT_STREAM_LENGTH, true));
        assert!(!fc_validate_stream_length(MAX_FONT_STREAM_LENGTH + 1, true));

        assert_eq!(
            fc_resolve_sysroot_path(Some("/sysroot"), "/fonts/a.ttf"),
            "/sysroot/fonts/a.ttf"
        );
        assert_eq!(fc_resolve_sysroot_path(None, "/fonts/a.ttf"), "/fonts/a.ttf");
        assert_eq!(
            fc_resolve_sysroot_path(Some(""), "/fonts/a.ttf"),
            "/fonts/a.ttf"
        );
    }
}
