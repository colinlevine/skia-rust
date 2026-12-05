#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's SkParagraph layout engine (Phase 5.11):
//! `Decorations`, `ParagraphBuilderImpl`, `ParagraphImpl`,
//! `ParagraphPainterImpl`, `Run`/`Cluster`, `TextLine`, and `TextWrapper`.

pub mod builder;
pub mod decorations;
pub mod painter;
pub mod paragraph;
pub mod run;
pub mod state;
pub mod text_line;
pub mod text_wrapper;

/// Sentinel index matching Skia's `EMPTY_INDEX = std::numeric_limits<size_t>::max()`.
pub const EMPTY_INDEX: usize = usize::MAX;

/// Matches `SK_ScalarNearlyZero = 1.0f / (1 << 12)`.
pub const SCALAR_NEARLY_ZERO: f32 = 1.0_f32 / 4096.0_f32;

/// Matches `SK_ScalarMax = 3.402823466e+38f`.
pub const SCALAR_MAX: f32 = 3.402823466e+38_f32;

/// Matches `SK_ScalarMin = -SK_ScalarMax`.
pub const SCALAR_MIN: f32 = -SCALAR_MAX;

/// Matches `SK_MaxS32FitsInFloat = 2147483520`.
pub const MAX_S32_FITS_IN_FLOAT: i32 = 2_147_483_520;
pub const MIN_S32_FITS_IN_FLOAT: i32 = -MAX_S32_FITS_IN_FLOAT;

/// Matches `SkUnicode::CodeUnitFlags` bit values.
pub mod code_unit_flags {
    pub const NO_CODE_UNIT_FLAG: u32 = 0x00;
    pub const PART_OF_WHITE_SPACE_BREAK: u32 = 0x01;
    pub const GRAPHEME_START: u32 = 0x02;
    pub const SOFT_LINE_BREAK_BEFORE: u32 = 0x04;
    pub const HARD_LINE_BREAK_BEFORE: u32 = 0x08;
    pub const PART_OF_INTRA_WORD_BREAK: u32 = 0x10;
    pub const CONTROL: u32 = 0x20;
    pub const TABULATION: u32 = 0x40;
    pub const GLYPH_CLUSTER_START: u32 = 0x80;
    pub const IDEOGRAPHIC: u32 = 0x100;
    pub const EMOJI: u32 = 0x200;
    pub const WORD_BREAK: u32 = 0x400;
    pub const SENTENCE_BREAK: u32 = 0x800;
    pub const DEFAULT_IGNORABLE: u32 = 0x1000;
}

/// Matches `SkFontMetrics::FontMetricsFlags`.
pub mod font_metrics_flags {
    pub const UNDERLINE_THICKNESS_VALID: u32 = 1 << 0;
    pub const UNDERLINE_POSITION_VALID: u32 = 1 << 1;
    pub const STRIKEOUT_THICKNESS_VALID: u32 = 1 << 2;
    pub const STRIKEOUT_POSITION_VALID: u32 = 1 << 3;
    pub const BOUNDS_INVALID: u32 = 1 << 4;
}

/// Matches `TextDecoration` bitmask enum.
pub mod text_decoration {
    pub const NO_DECORATION: u32 = 0x0;
    pub const UNDERLINE: u32 = 0x1;
    pub const OVERLINE: u32 = 0x2;
    pub const LINE_THROUGH: u32 = 0x4;
    pub const ALL: [u32; 4] = [NO_DECORATION, UNDERLINE, OVERLINE, LINE_THROUGH];
}

/// Matches `TextDecorationStyle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TextDecorationStyle {
    Solid = 0,
    Double = 1,
    Dotted = 2,
    Dashed = 3,
    Wavy = 4,
}

impl TextDecorationStyle {
    #[inline]
    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Solid),
            1 => Some(Self::Double),
            2 => Some(Self::Dotted),
            3 => Some(Self::Dashed),
            4 => Some(Self::Wavy),
            _ => None,
        }
    }
}

/// Matches `TextDecorationMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TextDecorationMode {
    Gaps = 0,
    Through = 1,
}

impl TextDecorationMode {
    #[inline]
    pub fn from_u32(v: u32) -> Self {
        if v == 0 {
            Self::Gaps
        } else {
            Self::Through
        }
    }
}

/// Matches `TextAlign`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
            _ => Self::Left,
        }
    }
}

/// Matches `TextDirection`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TextDirection {
    Rtl = 0,
    Ltr = 1,
}

impl TextDirection {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        if v == 0 {
            Self::Rtl
        } else {
            Self::Ltr
        }
    }
}

/// Matches `Affinity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Affinity {
    Upstream = 0,
    Downstream = 1,
}

/// Matches `RectHeightStyle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RectHeightStyle {
    Tight = 0,
    Max = 1,
    IncludeLineSpacingMiddle = 2,
    IncludeLineSpacingTop = 3,
    IncludeLineSpacingBottom = 4,
    Strut = 5,
}

impl RectHeightStyle {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Tight,
            1 => Self::Max,
            2 => Self::IncludeLineSpacingMiddle,
            3 => Self::IncludeLineSpacingTop,
            4 => Self::IncludeLineSpacingBottom,
            5 => Self::Strut,
            _ => Self::Tight,
        }
    }
}

/// Matches `RectWidthStyle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum RectWidthStyle {
    Tight = 0,
    Max = 1,
}

impl RectWidthStyle {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        if v == 1 {
            Self::Max
        } else {
            Self::Tight
        }
    }
}

/// Matches `TextBaseline`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TextBaseline {
    Alphabetic = 0,
    Ideographic = 1,
}

impl TextBaseline {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        if v == 1 {
            Self::Ideographic
        } else {
            Self::Alphabetic
        }
    }
}

/// Matches `PlaceholderAlignment`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PlaceholderAlignment {
    Baseline = 0,
    AboveBaseline = 1,
    BelowBaseline = 2,
    Top = 3,
    Bottom = 4,
    Middle = 5,
}

impl PlaceholderAlignment {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Baseline,
            1 => Self::AboveBaseline,
            2 => Self::BelowBaseline,
            3 => Self::Top,
            4 => Self::Bottom,
            5 => Self::Middle,
            _ => Self::Baseline,
        }
    }
}

/// Matches `LineMetricStyle`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LineMetricStyle {
    Typographic = 0,
    Css = 1,
}

impl LineMetricStyle {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        if v == 0 {
            Self::Typographic
        } else {
            Self::Css
        }
    }
}

/// Matches `TextHeightBehavior`.
pub mod text_height_behavior {
    pub const ALL: u32 = 0x0;
    pub const DISABLE_FIRST_ASCENT: u32 = 0x1;
    pub const DISABLE_LAST_DESCENT: u32 = 0x2;
}

/// Matches `TextLine::TextAdjustment`.
pub mod text_adjustment {
    pub const GLYPH_CLUSTER: u32 = 0x01;
    pub const GLYPHEME_CLUSTER: u32 = 0x02;
    pub const GRAPHEME: u32 = 0x04;
    pub const GRAPHEME_GLUSTER: u32 = 0x05;
}

/// Matches `StyleType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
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
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::None,
            1 => Self::AllAttributes,
            2 => Self::Font,
            3 => Self::Foreground,
            4 => Self::Background,
            5 => Self::Shadow,
            6 => Self::Decorations,
            7 => Self::LetterSpacing,
            8 => Self::WordSpacing,
            _ => Self::None,
        }
    }
}

/// Matches `InternalState` in `ParagraphImpl.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u32)]
pub enum InternalState {
    Unknown = 0,
    Indexed = 1,
    Shaped = 2,
    LineBroken = 5,
    Formatted = 6,
    Drawn = 7,
}

impl InternalState {
    #[inline]
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Unknown,
            1 => Self::Indexed,
            2 => Self::Shaped,
            5 => Self::LineBroken,
            6 => Self::Formatted,
            7 => Self::Drawn,
            _ => Self::Unknown,
        }
    }
}

/// Range `[start, end)` matching `SkRange<size_t>` / `TextRange` / `ClusterRange` / `BlockRange`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IndexRange {
    pub start: usize,
    pub end: usize,
}

pub const EMPTY_RANGE: IndexRange = IndexRange {
    start: EMPTY_INDEX,
    end: EMPTY_INDEX,
};

pub const EMPTY_TEXT: IndexRange = EMPTY_RANGE;

impl IndexRange {
    #[inline]
    pub const fn new(start: usize, end: usize) -> Self {
        Self { start, end }
    }

    #[inline]
    pub const fn width(&self) -> usize {
        self.end.wrapping_sub(self.start)
    }

    #[inline]
    pub const fn empty(&self) -> bool {
        self.start == EMPTY_INDEX && self.end == EMPTY_INDEX
    }

    #[inline]
    pub fn intersection(self, other: Self) -> Self {
        Self {
            start: self.start.max(other.start),
            end: self.end.min(other.end),
        }
    }

    /// Matches `TextLine.cpp`'s `intersected(a, b)`: returns `EMPTY_TEXT` if `end < begin`.
    #[inline]
    pub fn intersected(self, other: Self) -> Self {
        if self.start == other.start && self.end == other.end {
            return self;
        }
        let begin = self.start.max(other.start);
        let end = self.end.min(other.end);
        if end >= begin {
            Self { start: begin, end }
        } else {
            EMPTY_TEXT
        }
    }

    /// Matches `operator*(const TextRange& a, const TextRange& b)`: returns `EMPTY_TEXT` if `end <= begin`.
    #[inline]
    pub fn mul_intersect(self, other: Self) -> Self {
        if self.start == other.start && self.end == other.end {
            return self;
        }
        let begin = self.start.max(other.start);
        let end = self.end.min(other.end);
        if end > begin {
            Self { start: begin, end }
        } else {
            EMPTY_TEXT
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    #[inline]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    #[inline]
    pub const fn empty() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
        }
    }

    #[inline]
    pub const fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    #[inline]
    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        }
    }

    #[inline]
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    #[inline]
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    #[inline]
    pub fn offset(&mut self, dx: f32, dy: f32) {
        self.left += dx;
        self.right += dx;
        self.top += dy;
        self.bottom += dy;
    }

    #[inline]
    pub fn make_offset(mut self, dx: f32, dy: f32) -> Self {
        self.offset(dx, dy);
        self
    }
}

/// Matches `InternalLineMetrics` in `Run.h`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetricsInternal {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub raw_ascent: f32,
    pub raw_descent: f32,
    pub raw_leading: f32,
    pub force_strut: bool,
}

impl Default for LineMetricsInternal {
    fn default() -> Self {
        Self::new_clean(false)
    }
}

impl LineMetricsInternal {
    #[inline]
    pub const fn new_clean(force_strut: bool) -> Self {
        Self {
            ascent: SCALAR_MAX,
            descent: SCALAR_MIN,
            leading: 0.0,
            raw_ascent: SCALAR_MAX,
            raw_descent: SCALAR_MIN,
            raw_leading: 0.0,
            force_strut,
        }
    }

    #[inline]
    pub const fn from_adl(a: f32, d: f32, l: f32) -> Self {
        Self {
            ascent: a,
            descent: d,
            leading: l,
            raw_ascent: a,
            raw_descent: d,
            raw_leading: l,
            force_strut: false,
        }
    }

    #[inline]
    pub const fn from_all(a: f32, d: f32, l: f32, ra: f32, rd: f32, rl: f32) -> Self {
        Self {
            ascent: a,
            descent: d,
            leading: l,
            raw_ascent: ra,
            raw_descent: rd,
            raw_leading: rl,
            force_strut: false,
        }
    }

    #[inline]
    pub fn clean(&mut self) {
        self.ascent = SCALAR_MAX;
        self.descent = SCALAR_MIN;
        self.leading = 0.0;
        self.raw_ascent = SCALAR_MAX;
        self.raw_descent = SCALAR_MIN;
        self.raw_leading = 0.0;
    }

    #[inline]
    pub fn is_clean(&self) -> bool {
        self.ascent == SCALAR_MAX
            && self.descent == SCALAR_MIN
            && self.leading == 0.0
            && self.raw_ascent == SCALAR_MAX
            && self.raw_descent == SCALAR_MIN
            && self.raw_leading == 0.0
    }

    #[inline]
    pub fn add_run_values(
        &mut self,
        correct_ascent: f32,
        correct_descent: f32,
        correct_leading: f32,
        raw_ascent: f32,
        raw_descent: f32,
        raw_leading: f32,
    ) {
        if self.force_strut {
            return;
        }
        self.ascent = cpp_min_f32(self.ascent, correct_ascent);
        self.descent = cpp_max_f32(self.descent, correct_descent);
        self.leading = cpp_max_f32(self.leading, correct_leading);
        self.raw_ascent = cpp_min_f32(self.raw_ascent, raw_ascent);
        self.raw_descent = cpp_max_f32(self.raw_descent, raw_descent);
        self.raw_leading = cpp_max_f32(self.raw_leading, raw_leading);
    }

    #[inline]
    pub fn add_other(&mut self, other: Self) {
        self.ascent = cpp_min_f32(self.ascent, other.ascent);
        self.descent = cpp_max_f32(self.descent, other.descent);
        self.leading = cpp_max_f32(self.leading, other.leading);
        self.raw_ascent = cpp_min_f32(self.raw_ascent, other.raw_ascent);
        self.raw_descent = cpp_max_f32(self.raw_descent, other.raw_descent);
        self.raw_leading = cpp_max_f32(self.raw_leading, other.raw_leading);
    }

    #[inline]
    pub fn update_line_metrics(&self, metrics: &mut Self) {
        if metrics.force_strut {
            metrics.ascent = self.ascent;
            metrics.descent = self.descent;
            metrics.leading = self.leading;
            metrics.raw_ascent = self.raw_ascent;
            metrics.raw_descent = self.raw_descent;
            metrics.raw_leading = self.raw_leading;
        } else {
            metrics.ascent = cpp_min_f32(metrics.ascent, self.ascent - self.leading / 2.0_f32);
            metrics.descent = cpp_max_f32(metrics.descent, self.descent + self.leading / 2.0_f32);
            metrics.raw_ascent =
                cpp_min_f32(metrics.raw_ascent, self.raw_ascent - self.raw_leading / 2.0_f32);
            metrics.raw_descent =
                cpp_max_f32(metrics.raw_descent, self.raw_descent + self.raw_leading / 2.0_f32);
        }
    }

    #[inline]
    pub fn height(&self) -> f32 {
        (((self.descent as f64) - (self.ascent as f64) + (self.leading as f64)).round()) as f32
    }

    #[inline]
    pub fn alphabetic_baseline(&self) -> f32 {
        self.leading / 2.0_f32 - self.ascent
    }

    #[inline]
    pub fn ideographic_baseline(&self) -> f32 {
        self.descent - self.ascent + self.leading
    }

    #[inline]
    pub fn delta(&self) -> f32 {
        self.height() - self.ideographic_baseline()
    }

    #[inline]
    pub fn delta_baselines(&self) -> f32 {
        self.leading / 2.0_f32 + self.descent
    }

    #[inline]
    pub fn baseline(&self) -> f32 {
        self.leading / 2.0_f32 - self.ascent
    }

    #[inline]
    pub fn run_top(&self, run_ascent: f32, run_correct_ascent: f32, style: LineMetricStyle) -> f32 {
        let a = if style == LineMetricStyle::Typographic {
            run_ascent
        } else {
            run_correct_ascent
        };
        self.leading / 2.0_f32 - self.ascent + a + self.delta()
    }

    #[inline]
    pub fn update(&mut self, a: f32, d: f32, l: f32) {
        self.ascent = a;
        self.descent = d;
        self.leading = l;
    }
}

/// C++ `std::min(a, b)` semantics: `(b < a) ? b : a`.
#[inline]
pub fn cpp_min_f32(a: f32, b: f32) -> f32 {
    if b < a {
        b
    } else {
        a
    }
}

/// C++ `std::max(a, b)` semantics: `(a < b) ? b : a`.
#[inline]
pub fn cpp_max_f32(a: f32, b: f32) -> f32 {
    if a < b {
        b
    } else {
        a
    }
}

/// Matches `SkScalarRoundToScalar(x)` = `(float)floor((double)x + 0.5)`.
#[inline]
pub fn sk_scalar_round_to_scalar(x: f32) -> f32 {
    ((x as f64) + 0.5_f64).floor() as f32
}

/// Matches `SkScalarRoundToScalar(double_x)` = `(float)floor(double_x + 0.5)`.
#[inline]
pub fn sk_double_round_to_scalar(x: f64) -> f32 {
    (x + 0.5_f64).floor() as f32
}

/// Matches `sk_float_saturate2int(x)`.
#[inline]
pub fn sk_float_saturate2int(mut x: f32) -> i32 {
    let max_f = MAX_S32_FITS_IN_FLOAT as f32;
    let min_f = MIN_S32_FITS_IN_FLOAT as f32;
    x = if x < max_f { x } else { max_f };
    x = if x > min_f { x } else { min_f };
    x as i32
}

/// Matches `SkScalarFloorToInt(x)`.
#[inline]
pub fn sk_scalar_floor_to_int(x: f32) -> i32 {
    sk_float_saturate2int(x.floor())
}

/// Matches `sk_double_saturate2int(x)`.
#[inline]
pub fn sk_double_saturate2int(mut x: f64) -> i32 {
    let max_d = i32::MAX as f64;
    let min_d = i32::MIN as f64;
    x = if x < max_d { x } else { max_d };
    x = if x > min_d { x } else { min_d };
    x as i32
}

/// Matches `sk_double_floor2int(x)`.
#[inline]
pub fn sk_double_floor2int(x: f64) -> i32 {
    sk_double_saturate2int(x.floor())
}

/// Matches `SkScalarNearlyZero(x, tolerance)`.
#[inline]
pub fn sk_scalar_nearly_zero(x: f32, tolerance: f32) -> bool {
    x.abs() <= tolerance
}

/// Matches `SkScalarNearlyEqual(x, y, tolerance)`.
#[inline]
pub fn sk_scalar_nearly_equal(x: f32, y: f32, tolerance: f32) -> bool {
    (x - y).abs() <= tolerance
}

/// Matches `skia::textlayout::nearlyZero(x, tolerance)`.
#[inline]
pub fn nearly_zero(x: f32) -> bool {
    x.is_finite() && sk_scalar_nearly_zero(x, SCALAR_NEARLY_ZERO)
}

/// Matches `skia::textlayout::nearlyEqual(x, y, tolerance)`.
#[inline]
pub fn nearly_equal(x: f32, y: f32) -> bool {
    if x.is_finite() && y.is_finite() {
        return sk_scalar_nearly_equal(x, y, SCALAR_NEARLY_ZERO);
    }
    x == y || (x.is_nan() && y.is_nan())
}

/// Matches `ParagraphImpl.cpp`'s `littleRound(a)`.
#[inline]
pub fn little_round_paragraph(a: f32) -> f32 {
    let val = a.abs();
    if val < 10000.0_f32 {
        (sk_double_round_to_scalar((a as f64) * 100.0_f64) as f64 / 100.0_f64) as f32
    } else if val < 100000.0_f32 {
        (sk_double_round_to_scalar((a as f64) * 10.0_f64) as f64 / 10.0_f64) as f32
    } else {
        a.floor()
    }
}

/// Matches `TextLine.cpp`'s `littleRound(a)`.
#[inline]
pub fn little_round_line(a: f32) -> f32 {
    (sk_double_round_to_scalar((a as f64) * 100.0_f64) as f64 / 100.0_f64) as f32
}

/// Matches `TextLine.cpp`'s `compareRound(a, b, applyRoundingHack)`.
#[inline]
pub fn compare_round(a: f32, b: f32, apply_rounding_hack: bool) -> i32 {
    let base = cpp_max_f32(a.abs(), b.abs());
    let diff = (a - b).abs();
    if nearly_zero(base) || diff / base < 0.001_f32 {
        return 0;
    }
    let (ra, rb) = if apply_rounding_hack {
        (little_round_line(a), little_round_line(b))
    } else {
        (a, b)
    };
    if ra < rb {
        -1
    } else {
        1
    }
}

/// Decodes one UTF-8 scalar value from `bytes[pos..]`, advancing `pos`.
/// Matches `SkUTF::NextUTF8` behavior: returns `-1` on invalid UTF-8 or end of slice.
pub fn next_utf8(bytes: &[u8], pos: &mut usize) -> i32 {
    if *pos >= bytes.len() {
        return -1;
    }
    let b0 = bytes[*pos];
    if b0 < 0x80 {
        *pos += 1;
        return b0 as i32;
    }
    // Determine expected length
    let (len, mut cp, min_cp) = if (b0 & 0xE0) == 0xC0 {
        (2usize, (b0 & 0x1F) as u32, 0x80u32)
    } else if (b0 & 0xF0) == 0xE0 {
        (3usize, (b0 & 0x0F) as u32, 0x800u32)
    } else if (b0 & 0xF8) == 0xF0 {
        (4usize, (b0 & 0x07) as u32, 0x10000u32)
    } else {
        *pos += 1;
        return -1;
    };
    if *pos + len > bytes.len() {
        *pos = bytes.len();
        return -1;
    }
    for i in 1..len {
        let b = bytes[*pos + i];
        if (b & 0xC0) != 0x80 {
            *pos += i;
            return -1;
        }
        cp = (cp << 6) | ((b & 0x3F) as u32);
    }
    *pos += len;
    if cp < min_cp || cp > 0x10FFFF || (0xD800..=0xDFFF).contains(&cp) {
        return -1;
    }
    cp as i32
}

/// Matches `SkUTF::CountUTF8(bytes)`: returns `-1` if any invalid UTF-8 sequence is encountered,
/// otherwise the count of Unicode codepoints.
pub fn count_utf8(bytes: &[u8]) -> isize {
    let mut pos = 0usize;
    let mut count = 0isize;
    while pos < bytes.len() {
        if next_utf8(bytes, &mut pos) < 0 {
            return -1;
        }
        count += 1;
    }
    count
}
