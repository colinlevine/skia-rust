//! Safe Rust port of `src/gpu/Blend.cpp` and `src/gpu/Blend.h`.

/// Equations for alpha-blending, matching `skgpu::BlendEquation` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlendEquation {
    Add = 0,
    Subtract = 1,
    ReverseSubtract = 2,
    Screen = 3,
    Overlay = 4,
    Darken = 5,
    Lighten = 6,
    ColorDodge = 7,
    ColorBurn = 8,
    HardLight = 9,
    SoftLight = 10,
    Difference = 11,
    Exclusion = 12,
    Multiply = 13,
    HSLHue = 14,
    HSLSaturation = 15,
    HSLColor = 16,
    HSLLuminosity = 17,
    Illegal = 18,
}

impl BlendEquation {
    pub const FIRST_ADVANCED: Self = Self::Screen;
    pub const LAST: Self = Self::Illegal;
    pub const COUNT: usize = Self::Illegal as usize + 1;

    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Add),
            1 => Some(Self::Subtract),
            2 => Some(Self::ReverseSubtract),
            3 => Some(Self::Screen),
            4 => Some(Self::Overlay),
            5 => Some(Self::Darken),
            6 => Some(Self::Lighten),
            7 => Some(Self::ColorDodge),
            8 => Some(Self::ColorBurn),
            9 => Some(Self::HardLight),
            10 => Some(Self::SoftLight),
            11 => Some(Self::Difference),
            12 => Some(Self::Exclusion),
            13 => Some(Self::Multiply),
            14 => Some(Self::HSLHue),
            15 => Some(Self::HSLSaturation),
            16 => Some(Self::HSLColor),
            17 => Some(Self::HSLLuminosity),
            18 => Some(Self::Illegal),
            _ => None,
        }
    }

    #[inline]
    pub const fn is_advanced(self) -> bool {
        (self as u8) >= (Self::FIRST_ADVANCED as u8) && (self as u8) != (Self::Illegal as u8)
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::ReverseSubtract => "reverse_subtract",
            Self::Screen => "screen",
            Self::Overlay => "overlay",
            Self::Darken => "darken",
            Self::Lighten => "lighten",
            Self::ColorDodge => "color_dodge",
            Self::ColorBurn => "color_burn",
            Self::HardLight => "hard_light",
            Self::SoftLight => "soft_light",
            Self::Difference => "difference",
            Self::Exclusion => "exclusion",
            Self::Multiply => "multiply",
            Self::HSLHue => "hsl_hue",
            Self::HSLSaturation => "hsl_saturation",
            Self::HSLColor => "hsl_color",
            Self::HSLLuminosity => "hsl_luminosity",
            Self::Illegal => "<illegal>",
        }
    }
}

/// Coefficients for alpha-blending, matching `skgpu::BlendCoeff` (`uint8_t`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlendCoeff {
    Zero = 0,
    One = 1,
    SC = 2,
    ISC = 3,
    DC = 4,
    IDC = 5,
    SA = 6,
    ISA = 7,
    DA = 8,
    IDA = 9,
    ConstC = 10,
    IConstC = 11,
    S2C = 12,
    IS2C = 13,
    S2A = 14,
    IS2A = 15,
    Illegal = 16,
}

impl BlendCoeff {
    pub const LAST: Self = Self::Illegal;
    pub const COUNT: usize = Self::Illegal as usize + 1;

    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Zero),
            1 => Some(Self::One),
            2 => Some(Self::SC),
            3 => Some(Self::ISC),
            4 => Some(Self::DC),
            5 => Some(Self::IDC),
            6 => Some(Self::SA),
            7 => Some(Self::ISA),
            8 => Some(Self::DA),
            9 => Some(Self::IDA),
            10 => Some(Self::ConstC),
            11 => Some(Self::IConstC),
            12 => Some(Self::S2C),
            13 => Some(Self::IS2C),
            14 => Some(Self::S2A),
            15 => Some(Self::IS2A),
            16 => Some(Self::Illegal),
            _ => None,
        }
    }

    #[inline]
    pub const fn refs_src(self) -> bool {
        matches!(self, Self::SC | Self::ISC | Self::SA | Self::ISA)
    }

    #[inline]
    pub const fn refs_dst(self) -> bool {
        matches!(self, Self::DC | Self::IDC | Self::DA | Self::IDA)
    }

    #[inline]
    pub const fn refs_src2(self) -> bool {
        matches!(self, Self::S2C | Self::IS2C | Self::S2A | Self::IS2A)
    }

    #[inline]
    pub const fn refs_constant(self) -> bool {
        matches!(self, Self::ConstC | Self::IConstC)
    }

    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zero => "zero",
            Self::One => "one",
            Self::SC => "src_color",
            Self::ISC => "inv_src_color",
            Self::DC => "dst_color",
            Self::IDC => "inv_dst_color",
            Self::SA => "src_alpha",
            Self::ISA => "inv_src_alpha",
            Self::DA => "dst_alpha",
            Self::IDA => "inv_dst_alpha",
            Self::ConstC => "const_color",
            Self::IConstC => "inv_const_color",
            Self::S2C => "src2_color",
            Self::IS2C => "inv_src2_color",
            Self::S2A => "src2_alpha",
            Self::IS2A => "inv_src2_alpha",
            Self::Illegal => "<illegal>",
        }
    }
}

#[inline]
pub const fn blend_coeffs_use_src_color(src_coeff: BlendCoeff, dst_coeff: BlendCoeff) -> bool {
    (src_coeff as u8) != (BlendCoeff::Zero as u8) || dst_coeff.refs_src()
}

#[inline]
pub const fn blend_coeffs_use_dst_color(
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
    src_color_is_opaque: bool,
) -> bool {
    src_coeff.refs_dst()
        || ((dst_coeff as u8) != (BlendCoeff::Zero as u8)
            && !((dst_coeff as u8) == (BlendCoeff::ISA as u8) && src_color_is_opaque))
}

#[inline]
pub const fn blend_modifies_dst(
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
) -> bool {
    ((equation as u8) != (BlendEquation::Add as u8)
        && (equation as u8) != (BlendEquation::ReverseSubtract as u8))
        || (src_coeff as u8) != (BlendCoeff::Zero as u8)
        || (dst_coeff as u8) != (BlendCoeff::One as u8)
}

#[inline]
pub const fn blend_should_disable(
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
) -> bool {
    ((equation as u8) == (BlendEquation::Add as u8)
        || (equation as u8) == (BlendEquation::Subtract as u8))
        && (src_coeff as u8) == (BlendCoeff::One as u8)
        && (dst_coeff as u8) == (BlendCoeff::Zero as u8)
}

#[inline]
pub const fn blend_allows_coverage_as_alpha(
    equation: BlendEquation,
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
) -> bool {
    equation.is_advanced()
        || !blend_modifies_dst(equation, src_coeff, dst_coeff)
        || (((equation as u8) == (BlendEquation::Add as u8)
            || (equation as u8) == (BlendEquation::ReverseSubtract as u8))
            && !src_coeff.refs_src()
            && matches!(dst_coeff, BlendCoeff::One | BlendCoeff::ISC | BlendCoeff::ISA))
}

/// Mirror of `SkBlendMode` discriminants (0..=28).
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BlendMode {
    Clear = 0,
    Src = 1,
    Dst = 2,
    SrcOver = 3,
    DstOver = 4,
    SrcIn = 5,
    DstIn = 6,
    SrcOut = 7,
    DstOut = 8,
    SrcATop = 9,
    DstATop = 10,
    Xor = 11,
    Plus = 12,
    Modulate = 13,
    Screen = 14,
    Overlay = 15,
    Darken = 16,
    Lighten = 17,
    ColorDodge = 18,
    ColorBurn = 19,
    HardLight = 20,
    SoftLight = 21,
    Difference = 22,
    Exclusion = 23,
    Multiply = 24,
    Hue = 25,
    Saturation = 26,
    Color = 27,
    Luminosity = 28,
}

impl BlendMode {
    pub const LAST_COEFF_MODE: i32 = Self::Screen as i32;
    pub const LAST_SEPARABLE_MODE: i32 = Self::Multiply as i32;
    pub const LAST_MODE: i32 = Self::Luminosity as i32;
    pub const COUNT: usize = (Self::Luminosity as usize) + 1;

    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Clear),
            1 => Some(Self::Src),
            2 => Some(Self::Dst),
            3 => Some(Self::SrcOver),
            4 => Some(Self::DstOver),
            5 => Some(Self::SrcIn),
            6 => Some(Self::DstIn),
            7 => Some(Self::SrcOut),
            8 => Some(Self::DstOut),
            9 => Some(Self::SrcATop),
            10 => Some(Self::DstATop),
            11 => Some(Self::Xor),
            12 => Some(Self::Plus),
            13 => Some(Self::Modulate),
            14 => Some(Self::Screen),
            15 => Some(Self::Overlay),
            16 => Some(Self::Darken),
            17 => Some(Self::Lighten),
            18 => Some(Self::ColorDodge),
            19 => Some(Self::ColorBurn),
            20 => Some(Self::HardLight),
            21 => Some(Self::SoftLight),
            22 => Some(Self::Difference),
            23 => Some(Self::Exclusion),
            24 => Some(Self::Multiply),
            25 => Some(Self::Hue),
            26 => Some(Self::Saturation),
            27 => Some(Self::Color),
            28 => Some(Self::Luminosity),
            _ => None,
        }
    }
}

/// Returns the NUL-terminated SkSL built-in blend function name for `mode`.
pub const fn blend_func_name_cstr(mode: BlendMode) -> &'static [u8] {
    match mode {
        BlendMode::Clear => b"blend_clear\0",
        BlendMode::Src => b"blend_src\0",
        BlendMode::Dst => b"blend_dst\0",
        BlendMode::SrcOver => b"blend_src_over\0",
        BlendMode::DstOver => b"blend_dst_over\0",
        BlendMode::SrcIn => b"blend_src_in\0",
        BlendMode::DstIn => b"blend_dst_in\0",
        BlendMode::SrcOut => b"blend_src_out\0",
        BlendMode::DstOut => b"blend_dst_out\0",
        BlendMode::SrcATop => b"blend_src_atop\0",
        BlendMode::DstATop => b"blend_dst_atop\0",
        BlendMode::Xor => b"blend_xor\0",
        BlendMode::Plus => b"blend_plus\0",
        BlendMode::Modulate => b"blend_modulate\0",
        BlendMode::Screen => b"blend_screen\0",
        BlendMode::Overlay => b"blend_overlay\0",
        BlendMode::Darken => b"blend_darken\0",
        BlendMode::Lighten => b"blend_lighten\0",
        BlendMode::ColorDodge => b"blend_color_dodge\0",
        BlendMode::ColorBurn => b"blend_color_burn\0",
        BlendMode::HardLight => b"blend_hard_light\0",
        BlendMode::SoftLight => b"blend_soft_light\0",
        BlendMode::Difference => b"blend_difference\0",
        BlendMode::Exclusion => b"blend_exclusion\0",
        BlendMode::Multiply => b"blend_multiply\0",
        BlendMode::Hue => b"blend_hue\0",
        BlendMode::Saturation => b"blend_saturation\0",
        BlendMode::Color => b"blend_color\0",
        BlendMode::Luminosity => b"blend_luminosity\0",
    }
}

pub fn blend_func_name(mode: BlendMode) -> &'static str {
    let bytes = blend_func_name_cstr(mode);
    core::str::from_utf8(&bytes[..bytes.len() - 1]).unwrap_or("")
}

static PD_CLEAR: [f32; 4] = [0.0, 0.0, 0.0, 0.0];
static PD_SRC: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
static PD_DST: [f32; 4] = [0.0, 1.0, 0.0, 0.0];
static PD_SRC_OVER: [f32; 4] = [1.0, 1.0, 0.0, -1.0];
static PD_DST_OVER: [f32; 4] = [1.0, 1.0, -1.0, 0.0];
static PD_SRC_IN: [f32; 4] = [0.0, 0.0, 1.0, 0.0];
static PD_DST_IN: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
static PD_SRC_OUT: [f32; 4] = [1.0, 0.0, -1.0, 0.0];
static PD_DST_OUT: [f32; 4] = [0.0, 1.0, 0.0, -1.0];
static PD_SRC_ATOP: [f32; 4] = [0.0, 1.0, 1.0, -1.0];
static PD_DST_ATOP: [f32; 4] = [1.0, 0.0, -1.0, 1.0];
static PD_XOR: [f32; 4] = [1.0, 1.0, -1.0, -1.0];

/// Exact port of `skgpu::GetPorterDuffBlendConstants`.
pub fn get_porter_duff_blend_constants(mode: BlendMode) -> &'static [f32] {
    match mode {
        BlendMode::Clear => &PD_CLEAR,
        BlendMode::Src => &PD_SRC,
        BlendMode::Dst => &PD_DST,
        BlendMode::SrcOver => &PD_SRC_OVER,
        BlendMode::DstOver => &PD_DST_OVER,
        BlendMode::SrcIn => &PD_SRC_IN,
        BlendMode::DstIn => &PD_DST_IN,
        BlendMode::SrcOut => &PD_SRC_OUT,
        BlendMode::DstOut => &PD_DST_OUT,
        BlendMode::SrcATop => &PD_SRC_ATOP,
        BlendMode::DstATop => &PD_DST_ATOP,
        BlendMode::Xor => &PD_XOR,
        _ => &[],
    }
}

static REDUCED_HUE: [f32; 2] = [0.0, 1.0];
static REDUCED_SATURATION: [f32; 2] = [1.0, 1.0];
static REDUCED_COLOR: [f32; 2] = [0.0, 0.0];
static REDUCED_LUMINOSITY: [f32; 2] = [1.0, 0.0];
static REDUCED_OVERLAY: [f32; 1] = [0.0];
static REDUCED_HARD_LIGHT: [f32; 1] = [1.0];
static REDUCED_DARKEN: [f32; 1] = [1.0];
static REDUCED_LIGHTEN: [f32; 1] = [-1.0];

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ReducedBlendModeInfo {
    pub function_cstr: &'static [u8],
    pub uniform_data: &'static [f32],
}

/// Exact port of `skgpu::GetReducedBlendModeInfo`.
pub fn get_reduced_blend_mode_info(mode: BlendMode) -> ReducedBlendModeInfo {
    match mode {
        BlendMode::SrcOver
        | BlendMode::DstOver
        | BlendMode::SrcIn
        | BlendMode::DstIn
        | BlendMode::SrcOut
        | BlendMode::DstOut
        | BlendMode::SrcATop
        | BlendMode::DstATop
        | BlendMode::Xor => ReducedBlendModeInfo {
            function_cstr: b"blend_porter_duff\0",
            uniform_data: get_porter_duff_blend_constants(mode),
        },
        BlendMode::Hue => ReducedBlendModeInfo {
            function_cstr: b"blend_hslc\0",
            uniform_data: &REDUCED_HUE,
        },
        BlendMode::Saturation => ReducedBlendModeInfo {
            function_cstr: b"blend_hslc\0",
            uniform_data: &REDUCED_SATURATION,
        },
        BlendMode::Color => ReducedBlendModeInfo {
            function_cstr: b"blend_hslc\0",
            uniform_data: &REDUCED_COLOR,
        },
        BlendMode::Luminosity => ReducedBlendModeInfo {
            function_cstr: b"blend_hslc\0",
            uniform_data: &REDUCED_LUMINOSITY,
        },
        BlendMode::Overlay => ReducedBlendModeInfo {
            function_cstr: b"blend_overlay\0",
            uniform_data: &REDUCED_OVERLAY,
        },
        BlendMode::HardLight => ReducedBlendModeInfo {
            function_cstr: b"blend_overlay\0",
            uniform_data: &REDUCED_HARD_LIGHT,
        },
        BlendMode::Darken => ReducedBlendModeInfo {
            function_cstr: b"blend_darken\0",
            uniform_data: &REDUCED_DARKEN,
        },
        BlendMode::Lighten => ReducedBlendModeInfo {
            function_cstr: b"blend_darken\0",
            uniform_data: &REDUCED_LIGHTEN,
        },
        _ => ReducedBlendModeInfo {
            function_cstr: blend_func_name_cstr(mode),
            uniform_data: &[],
        },
    }
}

/// Exact port of `skgpu::BlendInfo::dump()`.
pub fn dump_blend_info(
    writes_color: bool,
    equation: BlendEquation,
    src_blend: BlendCoeff,
    dst_blend: BlendCoeff,
    const_rgba: u32,
) -> String {
    format!(
        "writes_color({}) equation({}) src_coeff({}) dst_coeff:({}) const(0x{:08x})",
        writes_color as i32,
        equation.as_str(),
        src_blend.as_str(),
        dst_blend.as_str(),
        const_rgba
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_blend_mode_names_and_constants() {
        for i in 0..BlendMode::COUNT as i32 {
            let mode = BlendMode::from_i32(i).unwrap();
            let name = blend_func_name(mode);
            assert!(name.starts_with("blend_"));
            let pd = get_porter_duff_blend_constants(mode);
            if i <= BlendMode::Xor as i32 {
                assert_eq!(pd.len(), 4);
            } else {
                assert!(pd.is_empty());
            }
        }
        assert_eq!(get_porter_duff_blend_constants(BlendMode::SrcOver), &[1.0, 1.0, 0.0, -1.0]);
        assert_eq!(get_porter_duff_blend_constants(BlendMode::Xor), &[1.0, 1.0, -1.0, -1.0]);
    }

    #[test]
    fn reduced_blend_mode_info_matches_skia() {
        let info = get_reduced_blend_mode_info(BlendMode::SrcOver);
        assert_eq!(info.function_cstr, b"blend_porter_duff\0");
        assert_eq!(info.uniform_data, &[1.0, 1.0, 0.0, -1.0]);

        // Clear/Src/Dst intentionally NOT reduced to blend_porter_duff
        let clear = get_reduced_blend_mode_info(BlendMode::Clear);
        assert_eq!(clear.function_cstr, b"blend_clear\0");
        assert!(clear.uniform_data.is_empty());

        let hue = get_reduced_blend_mode_info(BlendMode::Hue);
        assert_eq!(hue.function_cstr, b"blend_hslc\0");
        assert_eq!(hue.uniform_data, &[0.0, 1.0]);

        let lighten = get_reduced_blend_mode_info(BlendMode::Lighten);
        assert_eq!(lighten.function_cstr, b"blend_darken\0");
        assert_eq!(lighten.uniform_data, &[-1.0]);
    }

    #[test]
    fn dump_format_exact() {
        let s = dump_blend_info(
            true,
            BlendEquation::Add,
            BlendCoeff::One,
            BlendCoeff::ISA,
            0x1234abcd,
        );
        assert_eq!(
            s,
            "writes_color(1) equation(add) src_coeff(one) dst_coeff:(inv_src_alpha) const(0x1234abcd)"
        );
    }

    #[test]
    fn blend_predicates() {
        assert!(blend_should_disable(BlendEquation::Add, BlendCoeff::One, BlendCoeff::Zero));
        assert!(!blend_should_disable(BlendEquation::Add, BlendCoeff::One, BlendCoeff::ISA));
        assert!(!blend_modifies_dst(BlendEquation::Add, BlendCoeff::Zero, BlendCoeff::One));
        assert!(blend_allows_coverage_as_alpha(BlendEquation::Add, BlendCoeff::One, BlendCoeff::ISA));
        assert!(blend_allows_coverage_as_alpha(BlendEquation::Multiply, BlendCoeff::One, BlendCoeff::Zero));
    }
}
