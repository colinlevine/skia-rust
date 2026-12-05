//! Core SVG types and math primitives matching `modules/svg/include/SkSVGTypes.h`,
//! `SkSVGAttribute.h`, and `SkSVGNode.h`.

pub const SK_FLOAT_PI: f32 = 3.14159265;
pub const SK_FLOAT_SQRT2: f32 = 1.41421356;
pub const SCALAR_SIN_COS_NEARLY_ZERO: f32 = 1.0 / (1 << 16) as f32;

pub const SK_COLOR_BLACK: u32 = 0xFF00_0000;
pub const SK_COLOR_WHITE: u32 = 0xFFFF_FFFF;

#[inline]
pub fn degrees_to_radians(degrees: f32) -> f32 {
    degrees * (SK_FLOAT_PI / 180.0)
}

#[inline]
pub fn sin_snap_to_zero(radians: f32) -> f32 {
    let v = radians.sin();
    if v.abs() <= SCALAR_SIN_COS_NEARLY_ZERO {
        0.0
    } else {
        v
    }
}

#[inline]
pub fn cos_snap_to_zero(radians: f32) -> f32 {
    let v = radians.cos();
    if v.abs() <= SCALAR_SIN_COS_NEARLY_ZERO {
        0.0
    } else {
        v
    }
}

#[inline]
pub fn scalar_round_to_int(x: f32) -> i32 {
    // Matches Skia's sk_float_round2int: floor(x + 0.5) saturated to i32.
    let v = (x + 0.5_f32).floor();
    if v >= i32::MAX as f32 {
        i32::MAX
    } else if v <= i32::MIN as f32 {
        i32::MIN
    } else if v.is_nan() {
        0
    } else {
        v as i32
    }
}

#[inline]
pub fn color_set_argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

#[inline]
pub fn color_set_rgb(r: u8, g: u8, b: u8) -> u32 {
    color_set_argb(0xFF, r, g, b)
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
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    #[inline]
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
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
    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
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
    pub fn x(&self) -> f32 {
        self.left
    }

    #[inline]
    pub fn y(&self) -> f32 {
        self.top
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
    pub fn is_empty(&self) -> bool {
        !(self.left < self.right && self.top < self.bottom)
    }

    #[inline]
    pub fn make_offset(&self, dx: f32, dy: f32) -> Self {
        Self {
            left: self.left + dx,
            top: self.top + dy,
            right: self.right + dx,
            bottom: self.bottom + dy,
        }
    }
}

/// 3x3 row-major matrix matching `SkMatrix` element ordering:
/// `[scaleX, skewX, transX, skewY, scaleY, transY, persp0, persp1, persp2]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix3 {
    pub m: [f32; 9],
}

impl Default for Matrix3 {
    fn default() -> Self {
        Self::identity()
    }
}

impl Matrix3 {
    #[inline]
    pub const fn identity() -> Self {
        Self {
            m: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        }
    }

    #[inline]
    pub const fn all(
        scale_x: f32,
        skew_x: f32,
        trans_x: f32,
        skew_y: f32,
        scale_y: f32,
        trans_y: f32,
        persp0: f32,
        persp1: f32,
        persp2: f32,
    ) -> Self {
        Self {
            m: [
                scale_x, skew_x, trans_x, skew_y, scale_y, trans_y, persp0, persp1, persp2,
            ],
        }
    }

    #[inline]
    pub const fn translate(tx: f32, ty: f32) -> Self {
        Self::all(1.0, 0.0, tx, 0.0, 1.0, ty, 0.0, 0.0, 1.0)
    }

    #[inline]
    pub const fn scale(sx: f32, sy: f32) -> Self {
        Self::all(sx, 0.0, 0.0, 0.0, sy, 0.0, 0.0, 0.0, 1.0)
    }

    #[inline]
    pub fn rotate(degrees: f32, cx: f32, cy: f32) -> Self {
        let rad = degrees_to_radians(degrees);
        let sin_v = sin_snap_to_zero(rad);
        let cos_v = cos_snap_to_zero(rad);
        let one_minus_cos = 1.0 - cos_v;
        let tx = sin_v * cy + one_minus_cos * cx;
        let ty = -sin_v * cx + one_minus_cos * cy;
        Self::all(cos_v, -sin_v, tx, sin_v, cos_v, ty, 0.0, 0.0, 1.0)
    }

    #[inline]
    pub fn rotate_rad(radians: f32) -> Self {
        let sin_v = sin_snap_to_zero(radians);
        let cos_v = cos_snap_to_zero(radians);
        Self::all(cos_v, -sin_v, 0.0, sin_v, cos_v, 0.0, 0.0, 0.0, 1.0)
    }

    #[inline]
    pub fn skew_x(degrees: f32) -> Self {
        Self::all(
            1.0,
            degrees_to_radians(degrees).tan(),
            0.0,
            0.0,
            1.0,
            0.0,
            0.0,
            0.0,
            1.0,
        )
    }

    #[inline]
    pub fn skew_y(degrees: f32) -> Self {
        Self::all(
            1.0,
            0.0,
            0.0,
            degrees_to_radians(degrees).tan(),
            1.0,
            0.0,
            0.0,
            0.0,
            1.0,
        )
    }

    #[inline]
    pub fn is_identity(&self) -> bool {
        self.m == Self::identity().m
    }

    /// Computes `self * rhs` (equivalent to `SkMatrix::preConcat` / `operator*`).
    #[inline]
    pub fn concat(&self, rhs: &Self) -> Self {
        let a = &self.m;
        let b = &rhs.m;
        let mut out = [0.0_f32; 9];
        for row in 0..3 {
            let r = row * 3;
            for col in 0..3 {
                out[r + col] = a[r] * b[col] + a[r + 1] * b[3 + col] + a[r + 2] * b[6 + col];
            }
        }
        Self { m: out }
    }

    #[inline]
    pub fn map_rect_scale_translate(&self, r: Rect) -> Rect {
        let x0 = r.left * self.m[0] + self.m[2];
        let y0 = r.top * self.m[4] + self.m[5];
        let x1 = r.right * self.m[0] + self.m[2];
        let y1 = r.bottom * self.m[4] + self.m[5];
        Rect::from_ltrb(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
    }
}

/// Rotation-Scale-Translation transform matching `SkRSXform`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RSXform {
    pub scos: f32,
    pub ssin: f32,
    pub tx: f32,
    pub ty: f32,
}

impl RSXform {
    #[inline]
    pub const fn new(scos: f32, ssin: f32, tx: f32, ty: f32) -> Self {
        Self { scos, ssin, tx, ty }
    }

    #[inline]
    pub fn make_from_radians(scale: f32, radians: f32, tx: f32, ty: f32, ax: f32, ay: f32) -> Self {
        let s = radians.sin() * scale;
        let c = radians.cos() * scale;
        Self {
            scos: c,
            ssin: s,
            tx: tx + -c * ax + s * ay,
            ty: ty + -s * ax - c * ay,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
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
    pub fn from_u8(v: u8) -> Self {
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Length {
    pub value: f32,
    pub unit: LengthUnit,
}

impl Default for Length {
    fn default() -> Self {
        Self {
            value: 0.0,
            unit: LengthUnit::Unknown,
        }
    }
}

impl Length {
    #[inline]
    pub const fn new(value: f32, unit: LengthUnit) -> Self {
        Self { value, unit }
    }

    #[inline]
    pub const fn number(value: f32) -> Self {
        Self {
            value,
            unit: LengthUnit::Number,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LengthType {
    Horizontal = 0,
    Vertical = 1,
    Other = 2,
}

impl LengthType {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Horizontal,
            1 => Self::Vertical,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum IriType {
    Local = 0,
    Nonlocal = 1,
    DataUri = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvgIri {
    pub kind: IriType,
    pub iri: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ColorType {
    CurrentColor = 0,
    Color = 1,
    IccColor = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvgColor {
    pub kind: ColorType,
    pub color: u32,
    pub vars: Vec<String>,
}

impl Default for SvgColor {
    fn default() -> Self {
        Self {
            kind: ColorType::Color,
            color: SK_COLOR_BLACK,
            vars: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PaintType {
    None = 0,
    Color = 1,
    Iri = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvgPaint {
    pub kind: PaintType,
    pub color: SvgColor,
    pub iri: Option<SvgIri>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FuncIriType {
    None = 0,
    Iri = 1,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SvgFuncIri {
    pub kind: FuncIriType,
    pub iri: Option<SvgIri>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LineCap {
    Butt = 0,
    Round = 1,
    Square = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum LineJoin {
    Miter = 0,
    Round = 1,
    Bevel = 2,
    Inherit = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SpreadMethod {
    Pad = 0,
    Repeat = 1,
    Reflect = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FillRule {
    NonZero = 0,
    EvenOdd = 1,
    Inherit = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Visibility {
    Visible = 0,
    Hidden = 1,
    Collapse = 2,
    Inherit = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DashArrayType {
    None = 0,
    DashArray = 1,
    Inherit = 2,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DashArray {
    pub kind: DashArrayType,
    pub dashes: Vec<Length>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ObjectBoundingBoxUnits {
    UserSpaceOnUse = 0,
    ObjectBoundingBox = 1,
}

impl ObjectBoundingBoxUnits {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::ObjectBoundingBox,
            _ => Self::UserSpaceOnUse,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FontFamilyType {
    Family = 0,
    Inherit = 1,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFamily {
    pub kind: FontFamilyType,
    pub family: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FontStyle {
    Normal = 0,
    Italic = 1,
    Oblique = 2,
    Inherit = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FontSizeType {
    Length = 0,
    Inherit = 1,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontSize {
    pub kind: FontSizeType,
    pub size: Length,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum FontWeight {
    W100 = 0,
    W200 = 1,
    W300 = 2,
    W400 = 3,
    W500 = 4,
    W600 = 5,
    W700 = 6,
    W800 = 7,
    W900 = 8,
    Normal = 9,
    Bold = 10,
    Bolder = 11,
    Lighter = 12,
    Inherit = 13,
}

/// Bit-compatible with `SkSVGPreserveAspectRatio::Align`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PreserveAspectRatioAlign {
    XMinYMin = 0x00,
    XMidYMin = 0x01,
    XMaxYMin = 0x02,
    XMinYMid = 0x04,
    XMidYMid = 0x05,
    XMaxYMid = 0x06,
    XMinYMax = 0x08,
    XMidYMax = 0x09,
    XMaxYMax = 0x0a,
    None = 0x10,
}

impl PreserveAspectRatioAlign {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            0x00 => Self::XMinYMin,
            0x01 => Self::XMidYMin,
            0x02 => Self::XMaxYMin,
            0x04 => Self::XMinYMid,
            0x05 => Self::XMidYMid,
            0x06 => Self::XMaxYMid,
            0x08 => Self::XMinYMax,
            0x09 => Self::XMidYMax,
            0x0a => Self::XMaxYMax,
            0x10 => Self::None,
            _ => Self::XMidYMid,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PreserveAspectRatioScale {
    Meet = 0,
    Slice = 1,
}

impl PreserveAspectRatioScale {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Slice,
            _ => Self::Meet,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreserveAspectRatio {
    pub align: PreserveAspectRatioAlign,
    pub scale: PreserveAspectRatioScale,
}

impl Default for PreserveAspectRatio {
    fn default() -> Self {
        Self {
            align: PreserveAspectRatioAlign::XMidYMid,
            scale: PreserveAspectRatioScale::Meet,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TextAnchor {
    Start = 0,
    Middle = 1,
    End = 2,
    Inherit = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum XmlSpace {
    Default = 0,
    Preserve = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Colorspace {
    Auto = 0,
    SRgb = 1,
    LinearRgb = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Display {
    Inline = 0,
    None = 1,
}

/// Tag IDs matching `SkSVGTag` in `modules/svg/include/SkSVGNode.h`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Tag {
    Circle = 0,
    ClipPath = 1,
    Defs = 2,
    Ellipse = 3,
    FeBlend = 4,
    FeColorMatrix = 5,
    FeComponentTransfer = 6,
    FeComposite = 7,
    FeDiffuseLighting = 8,
    FeDisplacementMap = 9,
    FeDistantLight = 10,
    FeFlood = 11,
    FeFuncA = 12,
    FeFuncR = 13,
    FeFuncG = 14,
    FeFuncB = 15,
    FeGaussianBlur = 16,
    FeImage = 17,
    FeMerge = 18,
    FeMergeNode = 19,
    FeMorphology = 20,
    FeOffset = 21,
    FePointLight = 22,
    FeSpecularLighting = 23,
    FeSpotLight = 24,
    FeTurbulence = 25,
    Filter = 26,
    G = 27,
    Image = 28,
    Line = 29,
    LinearGradient = 30,
    Mask = 31,
    Path = 32,
    Pattern = 33,
    Polygon = 34,
    Polyline = 35,
    RadialGradient = 36,
    Rect = 37,
    Stop = 38,
    Svg = 39,
    Text = 40,
    TextLiteral = 41,
    TextPath = 42,
    TSpan = 43,
    Use = 44,
}
