//! Core SVG filter types, enums, geometry primitives, and bit-exact math helpers
//! matching Skia's `SkScalar`, `SkRect`, `SkColor`, `SkColorData`, and `SkSVGTypes`.

/// Matches `SK_FloatPI` in `include/private/SkFloatingPoint.h`.
pub const SK_FLOAT_PI: f32 = 3.14159265;

/// Matches `SK_FloatSqrt2` in `include/private/SkFloatingPoint.h`.
pub const SK_FLOAT_SQRT2: f32 = 1.41421356;

/// Matches `SK_LUM_COEFF_R` / `SK_ITU_BT709_LUM_COEFF_R` in `src/core/SkColorData.h`.
pub const SK_LUM_COEFF_R: f32 = 0.2126;

/// Matches `SK_LUM_COEFF_G` / `SK_ITU_BT709_LUM_COEFF_G` in `src/core/SkColorData.h`.
pub const SK_LUM_COEFF_G: f32 = 0.7152;

/// Matches `SK_LUM_COEFF_B` / `SK_ITU_BT709_LUM_COEFF_B` in `src/core/SkColorData.h`.
pub const SK_LUM_COEFF_B: f32 = 0.0722;

/// Matches `SK_ColorBLACK` in `include/core/SkColor.h`.
pub const SK_COLOR_BLACK: u32 = 0xFF00_0000;

/// Matches `SK_ColorWHITE` in `include/core/SkColor.h`.
pub const SK_COLOR_WHITE: u32 = 0xFFFF_FFFF;

/// Matches `SK_MaxS32FitsInFloat` in `include/private/SkFloatingPoint.h`.
const SK_MAX_S32_FITS_IN_FLOAT: f32 = 2_147_483_520.0;
const SK_MIN_S32_FITS_IN_FLOAT: f32 = -SK_MAX_S32_FITS_IN_FLOAT;

/// Bit-exact match for `sk_float_saturate2int`.
#[inline]
pub fn sk_float_saturate2int(mut x: f32) -> i32 {
    x = if x < SK_MAX_S32_FITS_IN_FLOAT {
        x
    } else {
        SK_MAX_S32_FITS_IN_FLOAT
    };
    x = if x > SK_MIN_S32_FITS_IN_FLOAT {
        x
    } else {
        SK_MIN_S32_FITS_IN_FLOAT
    };
    x as i32
}

/// Bit-exact match for `sk_float_round2int` / `SkScalarRoundToInt`.
#[inline]
pub fn sk_float_round2int(x: f32) -> i32 {
    let rounded = ((x as f64) + 0.5).floor() as f32;
    sk_float_saturate2int(rounded)
}

/// Bit-exact match for `SkTPin<float>(x, lo, hi)`: returns `lo` if `x` is NaN.
#[inline]
pub fn pin_f32(x: f32, lo: f32, hi: f32) -> f32 {
    let m = if hi < x { hi } else { x };
    if lo < m {
        m
    } else {
        lo
    }
}

/// Bit-exact match for `SkTPin<int>(x, lo, hi)`.
#[inline]
pub fn pin_i32(x: i32, lo: i32, hi: i32) -> i32 {
    x.min(hi).max(lo)
}

/// Matches `SkColorSetA(c, a)` in `include/core/SkColor.h`.
#[inline]
pub const fn color_set_a(c: u32, a: u32) -> u32 {
    (c & 0x00FF_FFFF) | (a << 24)
}

/// Matches `SkDegreesToRadians(degrees)`.
#[inline]
pub fn degrees_to_radians(degrees: f32) -> f32 {
    degrees * (SK_FLOAT_PI / 180.0)
}

/// Matches `SkRect`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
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
    pub const fn empty() -> Self {
        Self {
            left: 0.0,
            top: 0.0,
            right: 0.0,
            bottom: 0.0,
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

    /// Matches `SkRect::isEmpty()`: `!(fLeft < fRight && fTop < fBottom)`.
    #[inline]
    pub fn is_empty(&self) -> bool {
        !(self.left < self.right && self.top < self.bottom)
    }

    /// Matches `SkRect::join(const SkRect& r)`.
    pub fn join(&mut self, r: Rect) {
        if r.is_empty() {
            return;
        }
        if self.is_empty() {
            *self = r;
        } else {
            self.left = if r.left < self.left { r.left } else { self.left };
            self.top = if r.top < self.top { r.top } else { self.top };
            self.right = if self.right < r.right {
                r.right
            } else {
                self.right
            };
            self.bottom = if self.bottom < r.bottom {
                r.bottom
            } else {
                self.bottom
            };
        }
    }
}

/// Matches `SkPoint3`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Point3 {
    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
}

/// Matches `SkSVGLength::Unit`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LengthUnit {
    Unknown = 0,
    Number = 1,
    Percentage = 2,
    Ems = 3,
    Exs = 4,
    Px = 5,
    Cm = 6,
    Mm = 7,
    In = 8,
    Pt = 9,
    Pc = 10,
}

impl LengthUnit {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Number,
            2 => Self::Percentage,
            3 => Self::Ems,
            4 => Self::Exs,
            5 => Self::Px,
            6 => Self::Cm,
            7 => Self::Mm,
            8 => Self::In,
            9 => Self::Pt,
            10 => Self::Pc,
            _ => Self::Unknown,
        }
    }
}

/// Matches `SkSVGLength`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Length {
    pub value: f32,
    pub unit: LengthUnit,
}

impl Length {
    #[inline]
    pub const fn new(value: f32, unit: LengthUnit) -> Self {
        Self { value, unit }
    }

    #[inline]
    pub const fn percentage(value: f32) -> Self {
        Self {
            value,
            unit: LengthUnit::Percentage,
        }
    }
}

/// Matches `SkSVGColorspace`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colorspace {
    Auto = 0,
    SRgb = 1,
    LinearRgb = 2,
}

impl Colorspace {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::SRgb,
            2 => Self::LinearRgb,
            _ => Self::Auto,
        }
    }
}

/// Matches `SkSVGObjectBoundingBoxUnits::Type`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObjectBoundingBoxUnits {
    UserSpaceOnUse = 0,
    ObjectBoundingBox = 1,
}

impl ObjectBoundingBoxUnits {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ObjectBoundingBox,
            _ => Self::UserSpaceOnUse,
        }
    }
}

/// Matches `SkSVGFeInputType::Type`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeInputTypeKind {
    SourceGraphic = 0,
    SourceAlpha = 1,
    BackgroundImage = 2,
    BackgroundAlpha = 3,
    FillPaint = 4,
    StrokePaint = 5,
    FilterPrimitiveReference = 6,
    Unspecified = 7,
}

impl FeInputTypeKind {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::SourceGraphic,
            1 => Self::SourceAlpha,
            2 => Self::BackgroundImage,
            3 => Self::BackgroundAlpha,
            4 => Self::FillPaint,
            5 => Self::StrokePaint,
            6 => Self::FilterPrimitiveReference,
            _ => Self::Unspecified,
        }
    }
}

/// Matches `SkSVGFeBlend::Mode`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeBlendMode {
    Normal = 0,
    Multiply = 1,
    Screen = 2,
    Darken = 3,
    Lighten = 4,
}

impl FeBlendMode {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Multiply,
            2 => Self::Screen,
            3 => Self::Darken,
            4 => Self::Lighten,
            _ => Self::Normal,
        }
    }
}

/// Matches `SkSVGFeColorMatrixType`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeColorMatrixType {
    Matrix = 0,
    Saturate = 1,
    HueRotate = 2,
    LuminanceToAlpha = 3,
}

impl FeColorMatrixType {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Saturate,
            2 => Self::HueRotate,
            3 => Self::LuminanceToAlpha,
            _ => Self::Matrix,
        }
    }
}

/// Matches `SkSVGFeFuncType`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeFuncType {
    Identity = 0,
    Table = 1,
    Discrete = 2,
    Linear = 3,
    Gamma = 4,
}

impl FeFuncType {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Table,
            2 => Self::Discrete,
            3 => Self::Linear,
            4 => Self::Gamma,
            _ => Self::Identity,
        }
    }
}

/// Matches `SkSVGFeCompositeOperator`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeCompositeOperator {
    Over = 0,
    In = 1,
    Out = 2,
    Atop = 3,
    Xor = 4,
    Arithmetic = 5,
}

impl FeCompositeOperator {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::In,
            2 => Self::Out,
            3 => Self::Atop,
            4 => Self::Xor,
            5 => Self::Arithmetic,
            _ => Self::Over,
        }
    }
}

/// Matches `SkColorChannel` (`SkSVGFeDisplacementMap::ChannelSelector`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorChannel {
    R = 0,
    G = 1,
    B = 2,
    A = 3,
}

impl ColorChannel {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::R,
            1 => Self::G,
            2 => Self::B,
            _ => Self::A,
        }
    }
}

/// Matches `SkSVGFeMorphology::Operator`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeMorphologyOperator {
    Erode = 0,
    Dilate = 1,
}

impl FeMorphologyOperator {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Dilate,
            _ => Self::Erode,
        }
    }
}

/// Matches `SkSVGFeTurbulenceType::Type`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeTurbulenceType {
    FractalNoise = 0,
    Turbulence = 1,
}

impl FeTurbulenceType {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::FractalNoise,
            _ => Self::Turbulence,
        }
    }
}

/// Blend mode target enum decoupled from Skia's internal enum values.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterBlendMode {
    SrcOver = 0,
    SrcIn = 1,
    SrcOut = 2,
    SrcATop = 3,
    Xor = 4,
    Multiply = 5,
    Screen = 6,
    Darken = 7,
    Lighten = 8,
}

/// Colorspace conversion action between filter nodes.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorspaceConversion {
    None = 0,
    SRgbToLinear = 1,
    LinearToSRgb = 2,
}

/// Subregion lookup strategy for `SkSVGFilterContext::filterPrimitiveSubregion`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubregionLookup {
    ById = 0,
    PreviousResult = 1,
    FilterEffectsRegion = 2,
}

/// Action for `SkSVGFilterContext::getInput`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputAction {
    SourceGraphic = 0,
    SourceAlpha = 1,
    FillPaint = 2,
    StrokePaint = 3,
    ReferenceById = 4,
    PreviousResult = 5,
    Unhandled = 6,
}

/// Paint-to-shader action for `paint_as_shader` in `SkSVGFilterContext`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaintShaderBase {
    UseExistingShader = 0,
    UseExistingShaderWithAlphaBlend = 1,
    UseSolidColorShader = 2,
}

/// Light source kind for `SkSVGFeLighting::onMakeImageFilter`.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightSourceKind {
    None = 0,
    Distant = 1,
    Point = 2,
    Spot = 3,
}

/// 4x5 row-major color matrix matching `SkColorMatrix`.
pub type ColorMatrix = [f32; 20];

/// Identity 4x5 color matrix.
pub const IDENTITY_COLOR_MATRIX: ColorMatrix = [
    1.0, 0.0, 0.0, 0.0, 0.0, //
    0.0, 1.0, 0.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, 0.0, //
    0.0, 0.0, 0.0, 1.0, 0.0,
];
