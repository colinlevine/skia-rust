//! Safe Rust port of `ParagraphStyle.cpp`, `TextStyle.cpp`, and `TextShadow.cpp`.

use crate::font_args::FontArgs;

/// `SK_ScalarNearlyZero = 1.0 / (1 << 12)`
pub const SCALAR_NEARLY_ZERO: f32 = 1.0 / 4096.0;

/// Default font family used by `TextStyle` and `FontCollection`.
pub const DEFAULT_FONT_FAMILY: &str = "sans-serif";

/// Mirrors `skia::textlayout::nearlyZero`.
#[inline]
pub fn nearly_zero(x: f32, tolerance: f32) -> bool {
    if x.is_finite() {
        x.abs() <= tolerance
    } else {
        false
    }
}

/// Mirrors `skia::textlayout::nearlyEqual`:
/// finite values use tolerance; non-finite values compare equal iff identical or both NaN.
#[inline]
pub fn nearly_equal(x: f32, y: f32, tolerance: f32) -> bool {
    if x.is_finite() && y.is_finite() {
        (x - y).abs() <= tolerance
    } else {
        x == y || (x.is_nan() && y.is_nan())
    }
}

/// Mirrors `SkFontStyle` (weight, width, slant).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl FontStyle {
    pub const WEIGHT_INVISIBLE: i32 = 0;
    pub const WEIGHT_THIN: i32 = 100;
    pub const WEIGHT_EXTRA_LIGHT: i32 = 200;
    pub const WEIGHT_LIGHT: i32 = 300;
    pub const WEIGHT_NORMAL: i32 = 400;
    pub const WEIGHT_MEDIUM: i32 = 500;
    pub const WEIGHT_SEMI_BOLD: i32 = 600;
    pub const WEIGHT_BOLD: i32 = 700;
    pub const WEIGHT_EXTRA_BOLD: i32 = 800;
    pub const WEIGHT_BLACK: i32 = 900;
    pub const WEIGHT_EXTRA_BLACK: i32 = 1000;

    pub const WIDTH_NORMAL: i32 = 5;

    pub const SLANT_UPRIGHT: u8 = 0;
    pub const SLANT_ITALIC: u8 = 1;
    pub const SLANT_OBLIQUE: u8 = 2;

    #[inline]
    pub const fn normal() -> Self {
        Self {
            weight: Self::WEIGHT_NORMAL,
            width: Self::WIDTH_NORMAL,
            slant: Self::SLANT_UPRIGHT,
        }
    }

    #[inline]
    pub const fn new(weight: i32, width: i32, slant: u8) -> Self {
        Self {
            weight,
            width,
            slant,
        }
    }
}

impl Default for FontStyle {
    fn default() -> Self {
        Self::normal()
    }
}

/// Mirrors `skia::textlayout::TextAlign`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TextAlign {
    Left = 0,
    Right = 1,
    Center = 2,
    Justify = 3,
    Start = 4,
    End = 5,
}

impl TextAlign {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Left,
            1 => Self::Right,
            2 => Self::Center,
            3 => Self::Justify,
            4 => Self::Start,
            5 => Self::End,
            _ => Self::Start,
        }
    }
}

/// Mirrors `skia::textlayout::TextDirection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum TextDirection {
    Rtl = 0,
    Ltr = 1,
}

impl TextDirection {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Rtl,
            _ => Self::Ltr,
        }
    }
}

/// Mirrors `skia::textlayout::TextHeightBehavior`.
pub const TEXT_HEIGHT_BEHAVIOR_ALL: u32 = 0x0;

/// Mirrors `skia::textlayout::ParagraphStyle::effective_align()`.
#[inline]
pub fn effective_align(align: TextAlign, direction: TextDirection) -> TextAlign {
    match align {
        TextAlign::Start => match direction {
            TextDirection::Ltr => TextAlign::Left,
            TextDirection::Rtl => TextAlign::Right,
        },
        TextAlign::End => match direction {
            TextDirection::Ltr => TextAlign::Right,
            TextDirection::Rtl => TextAlign::Left,
        },
        other => other,
    }
}

/// Strict UTF-16 to UTF-8 conversion matching `SkUnicode::convertUtf16ToUtf8`.
/// Returns `None` on invalid surrogate sequences (which `SkUnicode::convertUtf16ToUtf8`
/// maps to an empty string).
pub fn utf16_to_utf8_strict(units: &[u16]) -> Option<String> {
    let mut out = String::with_capacity(units.len());
    let mut i = 0;
    while i < units.len() {
        let c = units[i];
        i += 1;
        if (c & 0xFC00) == 0xDC00 {
            return None;
        }
        let cp = if (c & 0xFC00) == 0xD800 {
            if i >= units.len() {
                return None;
            }
            let low = units[i];
            i += 1;
            if (low & 0xFC00) != 0xDC00 {
                return None;
            }
            (((c as u32) - 0xD800) << 10) + ((low as u32) - 0xDC00) + 0x10000
        } else {
            c as u32
        };
        let ch = char::from_u32(cp)?;
        out.push(ch);
    }
    Some(out)
}

/// Mirrors `skia::textlayout::StrutStyle`.
#[derive(Debug, Clone)]
pub struct StrutStyle {
    pub font_families: Vec<Vec<u8>>,
    pub font_style: FontStyle,
    pub font_size: f32,
    pub height: f32,
    pub leading: f32,
    pub force_height: bool,
    pub enabled: bool,
    pub height_override: bool,
    pub half_leading: bool,
}

impl Default for StrutStyle {
    fn default() -> Self {
        Self {
            font_families: Vec::new(),
            font_style: FontStyle::normal(),
            font_size: 14.0,
            height: 1.0,
            leading: -1.0,
            force_height: false,
            enabled: false,
            height_override: false,
            half_leading: false,
        }
    }
}

impl PartialEq for StrutStyle {
    fn eq(&self, rhs: &Self) -> bool {
        self.enabled == rhs.enabled
            && self.height_override == rhs.height_override
            && self.force_height == rhs.force_height
            && self.half_leading == rhs.half_leading
            && nearly_equal(self.leading, rhs.leading, SCALAR_NEARLY_ZERO)
            && nearly_equal(self.height, rhs.height, SCALAR_NEARLY_ZERO)
            && nearly_equal(self.font_size, rhs.font_size, SCALAR_NEARLY_ZERO)
            && self.font_style == rhs.font_style
            && self.font_families == rhs.font_families
    }
}

impl Eq for StrutStyle {}

/// Default values for `ParagraphStyle::ParagraphStyle()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParagraphStyleDefaults {
    pub text_align: TextAlign,
    pub text_direction: TextDirection,
    pub lines_limit: usize,
    pub height: f32,
    pub text_height_behavior: u32,
    pub hinting_is_on: bool,
    pub replace_tab_characters: bool,
    pub fake_missing_font_styles: bool,
}

impl Default for ParagraphStyleDefaults {
    fn default() -> Self {
        Self {
            text_align: TextAlign::Start,
            text_direction: TextDirection::Ltr,
            lines_limit: usize::MAX,
            height: 1.0,
            text_height_behavior: TEXT_HEIGHT_BEHAVIOR_ALL,
            hinting_is_on: true,
            replace_tab_characters: false,
            fake_missing_font_styles: true,
        }
    }
}

/// Mirrors `skia::textlayout::TextShadow`.
#[derive(Debug, Clone, Copy)]
pub struct TextShadow {
    pub color: u32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub blur_sigma: f64,
}

impl Default for TextShadow {
    fn default() -> Self {
        Self {
            color: 0xFF00_0000, // SK_ColorBLACK
            offset_x: 0.0,
            offset_y: 0.0,
            blur_sigma: 0.0,
        }
    }
}

impl TextShadow {
    #[inline]
    pub const fn new(color: u32, offset_x: f32, offset_y: f32, blur_sigma: f64) -> Self {
        Self {
            color,
            offset_x,
            offset_y,
            blur_sigma,
        }
    }

    #[inline]
    pub fn has_shadow(&self) -> bool {
        (self.offset_x != 0.0 || self.offset_y != 0.0) || self.blur_sigma != 0.0
    }
}

impl PartialEq for TextShadow {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.color == other.color
            && self.offset_x == other.offset_x
            && self.offset_y == other.offset_y
            && self.blur_sigma == other.blur_sigma
    }
}

/// Mirrors `skia::textlayout::Decoration`.
#[derive(Debug, Clone, Copy)]
pub struct Decoration {
    pub dec_type: u32,
    pub mode: u32,
    pub color: u32,
    pub style: u32,
    pub thickness_multiplier: f32,
}

impl Default for Decoration {
    fn default() -> Self {
        Self {
            dec_type: 0, // kNoDecoration
            mode: 1,     // kThrough
            color: 0,    // SK_ColorTRANSPARENT
            style: 0,    // kSolid
            thickness_multiplier: 1.0,
        }
    }
}

impl PartialEq for Decoration {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.dec_type == other.dec_type
            && self.mode == other.mode
            && self.color == other.color
            && self.style == other.style
            && self.thickness_multiplier == other.thickness_multiplier
    }
}

/// Mirrors `skia::textlayout::FontFeature`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FontFeature {
    pub name: Vec<u8>,
    pub value: i32,
}

/// Mirrors `skia::textlayout::PlaceholderAlignment`.
pub const PLACEHOLDER_ALIGNMENT_BASELINE: u8 = 0;

/// Mirrors `skia::textlayout::PlaceholderStyle`.
#[derive(Debug, Clone, Copy)]
pub struct PlaceholderStyle {
    pub width: f32,
    pub height: f32,
    pub alignment: u8,
    pub baseline: u8,
    pub baseline_offset: f32,
}

impl Default for PlaceholderStyle {
    fn default() -> Self {
        Self {
            width: 0.0,
            height: 0.0,
            alignment: PLACEHOLDER_ALIGNMENT_BASELINE,
            baseline: 0, // kAlphabetic
            baseline_offset: 0.0,
        }
    }
}

impl PlaceholderStyle {
    /// Mirrors `PlaceholderStyle::equals`.
    #[inline]
    pub fn equals(&self, other: &Self) -> bool {
        nearly_equal(self.width, other.width, SCALAR_NEARLY_ZERO)
            && nearly_equal(self.height, other.height, SCALAR_NEARLY_ZERO)
            && self.alignment == other.alignment
            && self.baseline == other.baseline
            && (self.alignment != PLACEHOLDER_ALIGNMENT_BASELINE
                || nearly_equal(
                    self.baseline_offset,
                    other.baseline_offset,
                    SCALAR_NEARLY_ZERO,
                ))
    }
}

impl PartialEq for PlaceholderStyle {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.equals(other)
    }
}

impl Eq for PlaceholderStyle {}

/// Mirrors `skia::textlayout::StyleType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StyleType {
    None = 0,
    AllAttributes = 1,
    Font = 2,
    Foreground = 3,
    Background = 4,
    Shadow = 5,
    Decorations = 6,
    LetterSpacing = 7,
    WordSpacing = 8,
}

impl StyleType {
    #[inline]
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::AllAttributes),
            2 => Some(Self::Font),
            3 => Some(Self::Foreground),
            4 => Some(Self::Background),
            5 => Some(Self::Shadow),
            6 => Some(Self::Decorations),
            7 => Some(Self::LetterSpacing),
            8 => Some(Self::WordSpacing),
            _ => None,
        }
    }
}

/// Core shaping/font fields of `TextStyle` used by `shapeWithSameFont` and `ParagraphCacheKey`.
#[derive(Debug, Clone)]
pub struct TextStyleFontFields {
    pub font_style: FontStyle,
    pub font_families: Vec<Vec<u8>>,
    pub font_arguments: Option<FontArgs>,
    pub font_size: f32,
    /// Effective height (`if height_override { height } else { 0.0 }`).
    pub effective_height: f32,
    pub half_leading: bool,
    pub baseline_shift: f32,
    pub edging: u8,
    pub hinting: u8,
    pub subpixel: bool,
    pub locale: Vec<u8>,
}

impl Default for TextStyleFontFields {
    fn default() -> Self {
        Self {
            font_style: FontStyle::normal(),
            font_families: vec![DEFAULT_FONT_FAMILY.as_bytes().to_vec()],
            font_arguments: None,
            font_size: 14.0,
            effective_height: 0.0,
            half_leading: false,
            baseline_shift: 0.0,
            edging: 1, // kAntiAlias
            hinting: 1, // kSlight
            subpixel: true,
            locale: Vec::new(),
        }
    }
}

/// Mirrors `shapeWithSameFont(a, b)` in `TextStyle.cpp`.
pub fn shape_with_same_font(a: &TextStyleFontFields, b: &TextStyleFontFields) -> bool {
    a.font_style == b.font_style
        && a.font_families == b.font_families
        && a.font_arguments == b.font_arguments
        && nearly_equal(a.font_size, b.font_size, SCALAR_NEARLY_ZERO)
        && nearly_equal(a.effective_height, b.effective_height, SCALAR_NEARLY_ZERO)
        && a.half_leading == b.half_leading
        && nearly_equal(a.baseline_shift, b.baseline_shift, SCALAR_NEARLY_ZERO)
        && a.edging == b.edging
        && a.hinting == b.hinting
        && a.subpixel == b.subpixel
        && a.locale == b.locale
}

/// Full comparable fields of `TextStyle` (with opaque paint equality provided by caller).
#[derive(Debug, Clone)]
pub struct TextStyleData {
    pub is_placeholder: bool,
    pub color: u32,
    pub decoration: Decoration,
    pub font_style: FontStyle,
    pub font_families: Vec<Vec<u8>>,
    pub letter_spacing: f32,
    pub word_spacing: f32,
    pub height: f32,
    pub height_override: bool,
    pub half_leading: bool,
    pub baseline_shift: f32,
    pub font_size: f32,
    pub edging: u8,
    pub hinting: u8,
    pub subpixel: bool,
    pub locale: Vec<u8>,
    pub has_foreground: bool,
    pub has_background: bool,
    pub shadows: Vec<TextShadow>,
    pub font_features: Vec<FontFeature>,
    pub font_arguments: Option<FontArgs>,
}

impl TextStyleData {
    #[inline]
    pub fn effective_height(&self) -> f32 {
        if self.height_override {
            self.height
        } else {
            0.0
        }
    }

    pub fn font_fields(&self) -> TextStyleFontFields {
        TextStyleFontFields {
            font_style: self.font_style,
            font_families: self.font_families.clone(),
            font_arguments: self.font_arguments.clone(),
            font_size: self.font_size,
            effective_height: self.effective_height(),
            half_leading: self.half_leading,
            baseline_shift: self.baseline_shift,
            edging: self.edging,
            hinting: self.hinting,
            subpixel: self.subpixel,
            locale: self.locale.clone(),
        }
    }

    /// Mirrors `TextStyle::equals` (taking closures for `fForeground == other.fForeground`
    /// and `fBackground == other.fBackground` because `SkPaintOrID` holds an `SkPaint`).
    pub fn equals(&self, other: &Self, fg_eq: bool, bg_eq: bool) -> bool {
        if self.is_placeholder || other.is_placeholder {
            return false;
        }
        if self.color != other.color {
            return false;
        }
        if self.decoration != other.decoration {
            return false;
        }
        if self.font_style != other.font_style {
            return false;
        }
        if self.font_families != other.font_families {
            return false;
        }
        if self.letter_spacing != other.letter_spacing {
            return false;
        }
        if self.word_spacing != other.word_spacing {
            return false;
        }
        if self.height != other.height {
            return false;
        }
        if self.height_override != other.height_override {
            return false;
        }
        if self.half_leading != other.half_leading {
            return false;
        }
        if self.baseline_shift != other.baseline_shift {
            return false;
        }
        if self.font_size != other.font_size {
            return false;
        }
        if self.locale != other.locale {
            return false;
        }
        if self.has_foreground != other.has_foreground || !fg_eq {
            return false;
        }
        if self.has_background != other.has_background || !bg_eq {
            return false;
        }
        if self.shadows != other.shadows {
            return false;
        }
        if self.font_features != other.font_features {
            return false;
        }
        if self.font_arguments != other.font_arguments {
            return false;
        }
        true
    }

    /// Mirrors `TextStyle::equalsByFonts`.
    pub fn equals_by_fonts(&self, that: &Self) -> bool {
        !self.is_placeholder
            && !that.is_placeholder
            && shape_with_same_font(&self.font_fields(), &that.font_fields())
            && self.font_features == that.font_features
            && nearly_equal(self.letter_spacing, that.letter_spacing, SCALAR_NEARLY_ZERO)
            && nearly_equal(self.word_spacing, that.word_spacing, SCALAR_NEARLY_ZERO)
    }

    /// Mirrors `TextStyle::matchOneAttribute`.
    pub fn match_one_attribute(
        &self,
        style_type: StyleType,
        other: &Self,
        fg_eq: bool,
        bg_eq: bool,
    ) -> bool {
        match style_type {
            StyleType::Foreground => {
                (!self.has_foreground && !other.has_foreground && self.color == other.color)
                    || (self.has_foreground && other.has_foreground && fg_eq)
            }
            StyleType::Background => {
                (!self.has_background && !other.has_background)
                    || (self.has_background && other.has_background && bg_eq)
            }
            StyleType::Shadow => self.shadows == other.shadows,
            StyleType::Decorations => self.decoration == other.decoration,
            StyleType::LetterSpacing => self.letter_spacing == other.letter_spacing,
            StyleType::WordSpacing => self.word_spacing == other.word_spacing,
            StyleType::AllAttributes => self.equals(other, fg_eq, bg_eq),
            StyleType::Font => shape_with_same_font(&self.font_fields(), &other.font_fields()),
            StyleType::None => false,
        }
    }
}

/// Adjusts raw `SkFontMetrics` ascent/descent for leading, height override, half-leading,
/// and baseline shift — exact port of `TextStyle::getFontMetrics`.
#[allow(clippy::too_many_arguments)]
pub fn adjust_font_metrics(
    ascent: f32,
    descent: f32,
    leading: f32,
    font_size: f32,
    height: f32,
    height_override: bool,
    half_leading: bool,
    baseline_shift: f32,
) -> (f32, f32) {
    let mut a = ascent - leading / 2.0;
    let mut d = descent + leading / 2.0;
    if height_override {
        let line_height = height * font_size;
        let intrinsic_height = d - a;
        if half_leading {
            let extra_leading = (line_height - intrinsic_height) / 2.0;
            a -= extra_leading;
            d += extra_leading;
        } else {
            let multiplier = line_height / intrinsic_height;
            a *= multiplier;
            d *= multiplier;
        }
    }
    a += baseline_shift;
    d += baseline_shift;
    (a, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strut_and_paragraph_style_defaults() {
        let strut = StrutStyle::default();
        assert_eq!(strut.font_size, 14.0);
        assert_eq!(strut.height, 1.0);
        assert_eq!(strut.leading, -1.0);
        assert!(!strut.enabled);
        assert!(!strut.force_height);
        assert!(!strut.height_override);
        assert!(!strut.half_leading);

        let mut strut_nan_a = StrutStyle::default();
        strut_nan_a.leading = f32::NAN;
        let mut strut_nan_b = StrutStyle::default();
        strut_nan_b.leading = f32::from_bits(f32::NAN.to_bits() | 0x8000_0000);
        assert_eq!(strut_nan_a, strut_nan_b);

        let para = ParagraphStyleDefaults::default();
        assert_eq!(para.text_align, TextAlign::Start);
        assert_eq!(para.text_direction, TextDirection::Ltr);
        assert_eq!(para.lines_limit, usize::MAX);
        assert!(para.hinting_is_on);
        assert!(para.fake_missing_font_styles);
        assert!(!para.replace_tab_characters);
    }

    #[test]
    fn effective_align_resolution() {
        assert_eq!(
            effective_align(TextAlign::Start, TextDirection::Ltr),
            TextAlign::Left
        );
        assert_eq!(
            effective_align(TextAlign::Start, TextDirection::Rtl),
            TextAlign::Right
        );
        assert_eq!(
            effective_align(TextAlign::End, TextDirection::Ltr),
            TextAlign::Right
        );
        assert_eq!(
            effective_align(TextAlign::End, TextDirection::Rtl),
            TextAlign::Left
        );
        assert_eq!(
            effective_align(TextAlign::Center, TextDirection::Rtl),
            TextAlign::Center
        );
        assert_eq!(
            effective_align(TextAlign::Justify, TextDirection::Ltr),
            TextAlign::Justify
        );
    }

    #[test]
    fn utf16_to_utf8_conversion() {
        assert_eq!(utf16_to_utf8_strict(&[b'-' as u16]), Some("-".to_string()));
        // Surrogate pair for U+1F600 (😀): 0xD83D 0xDE00
        assert_eq!(
            utf16_to_utf8_strict(&[0xD83D, 0xDE00]),
            Some("\u{1F600}".to_string())
        );
        // Unpaired high surrogate fails strictly
        assert_eq!(utf16_to_utf8_strict(&[0xD83D]), None);
        // Unpaired low surrogate fails strictly
        assert_eq!(utf16_to_utf8_strict(&[0xDE00]), None);
    }

    #[test]
    fn text_shadow_semantics() {
        let def = TextShadow::default();
        assert_eq!(def.color, 0xFF00_0000);
        assert!(!def.has_shadow());

        let with_offset = TextShadow::new(0xFFFF_0000, 1.0, 0.0, 0.0);
        assert!(with_offset.has_shadow());
        assert_ne!(def, with_offset);

        let with_blur = TextShadow::new(0xFF00_0000, 0.0, 0.0, 2.5);
        assert!(with_blur.has_shadow());
        assert_eq!(with_blur, TextShadow::new(0xFF00_0000, 0.0, 0.0, 2.5));
    }

    #[test]
    fn placeholder_style_equality() {
        let a = PlaceholderStyle {
            width: 20.0,
            height: 10.0,
            alignment: 3, // kTop (non-baseline)
            baseline: 0,
            baseline_offset: 1.0,
        };
        let b = PlaceholderStyle {
            baseline_offset: 99.0,
            ..a
        };
        // Non-baseline alignment ignores baseline_offset
        assert!(a.equals(&b));

        let c = PlaceholderStyle {
            alignment: PLACEHOLDER_ALIGNMENT_BASELINE,
            baseline_offset: 1.0,
            ..a
        };
        let d = PlaceholderStyle {
            alignment: PLACEHOLDER_ALIGNMENT_BASELINE,
            baseline_offset: 5.0,
            ..a
        };
        assert!(!c.equals(&d));
    }

    #[test]
    fn font_metrics_adjustment() {
        // Basic leading split without height override
        let (a, d) = adjust_font_metrics(-10.0, 4.0, 2.0, 14.0, 1.0, false, false, 0.0);
        assert!((a - (-11.0)).abs() < 1e-6);
        assert!((d - 5.0).abs() < 1e-6);

        // Height override with scaling (intrinsic = 16, line_height = 2 * 16 = 32 -> 2x)
        let (a, d) = adjust_font_metrics(-10.0, 4.0, 2.0, 16.0, 2.0, true, false, 3.0);
        assert!((a - (-19.0)).abs() < 1e-6); // -11 * 2 + 3
        assert!((d - 13.0).abs() < 1e-6); // 5 * 2 + 3

        // Height override with half-leading (extra = (32 - 16)/2 = 8)
        let (a, d) = adjust_font_metrics(-10.0, 4.0, 2.0, 16.0, 2.0, true, true, 0.0);
        assert!((a - (-19.0)).abs() < 1e-6); // -11 - 8
        assert!((d - 13.0).abs() < 1e-6); // 5 + 8
    }

    #[test]
    fn text_style_equality_and_match_one_attribute() {
        let base = TextStyleData {
            is_placeholder: false,
            color: 0xFFFF_FFFF,
            decoration: Decoration::default(),
            font_style: FontStyle::normal(),
            font_families: vec![b"Roboto".to_vec()],
            letter_spacing: 0.0,
            word_spacing: 0.0,
            height: 1.0,
            height_override: false,
            half_leading: false,
            baseline_shift: 0.0,
            font_size: 14.0,
            edging: 1,
            hinting: 1,
            subpixel: true,
            locale: b"en".to_vec(),
            has_foreground: false,
            has_background: false,
            shadows: vec![],
            font_features: vec![],
            font_arguments: None,
        };
        assert!(base.equals(&base, true, true));
        assert!(base.equals_by_fonts(&base));

        // Ignored height when height_override == false does not break equals_by_fonts
        let mut alt_height = base.clone();
        alt_height.height = 3.0;
        assert!(base.equals_by_fonts(&alt_height));
        assert!(base.match_one_attribute(StyleType::Font, &alt_height, true, true));
        // But TextStyle::equals compares fHeight directly
        assert!(!base.equals(&alt_height, true, true));

        // Placeholder never equals anything
        let mut ph = base.clone();
        ph.is_placeholder = true;
        assert!(!ph.equals(&base, true, true));
        assert!(!ph.equals_by_fonts(&base));
    }
}
