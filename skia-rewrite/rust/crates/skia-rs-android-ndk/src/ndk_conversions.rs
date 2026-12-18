//! Safe Rust logic for `src/ports/SkNDKConversions.cpp`.
//!
//! Implements `SkColorType` <-> `AndroidBitmapFormat`, `SkAlphaType` -> Android
//! bitmap alpha flags, and `SkColorSpace` (numerical transfer function + XYZD50
//! gamut matrix) <-> `ADataSpace` conversions with exact Skia constants and
//! `< 0.002f` tolerance matching.

/// Matches `enum SkColorType : int` in `include/core/SkColorType.h`.
pub const SK_COLOR_TYPE_UNKNOWN: i32 = 0;
pub const SK_COLOR_TYPE_ALPHA_8: i32 = 1;
pub const SK_COLOR_TYPE_RGB_565: i32 = 2;
pub const SK_COLOR_TYPE_ARGB_4444: i32 = 3;
pub const SK_COLOR_TYPE_RGBA_8888: i32 = 4;
pub const SK_COLOR_TYPE_RGB_888X: i32 = 5;
pub const SK_COLOR_TYPE_BGRA_8888: i32 = 6;
pub const SK_COLOR_TYPE_RGBA_1010102: i32 = 7;
pub const SK_COLOR_TYPE_RGBA_10X6: i32 = 13;
pub const SK_COLOR_TYPE_GRAY_8: i32 = 14;
pub const SK_COLOR_TYPE_RGBA_F16: i32 = 16;

/// Matches `enum SkAlphaType : int` in `include/core/SkAlphaType.h`.
pub const SK_ALPHA_TYPE_UNKNOWN: i32 = 0;
pub const SK_ALPHA_TYPE_OPAQUE: i32 = 1;
pub const SK_ALPHA_TYPE_PREMUL: i32 = 2;
pub const SK_ALPHA_TYPE_UNPREMUL: i32 = 3;

/// Matches `<android/bitmap.h>` `AndroidBitmapFormat` enum values.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum NdkBitmapFormat {
    None = 0,
    Rgba8888 = 1,
    Rgb565 = 4,
    Rgba4444 = 7,
    A8 = 8,
    RgbaF16 = 9,
}

impl NdkBitmapFormat {
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            1 => Self::Rgba8888,
            4 => Self::Rgb565,
            7 => Self::Rgba4444,
            8 => Self::A8,
            9 => Self::RgbaF16,
            _ => Self::None,
        }
    }
}

/// Matches `<android/bitmap.h>` `ANDROID_BITMAP_FLAGS_ALPHA_*` constants.
pub const ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE: u32 = 0;
pub const ANDROID_BITMAP_FLAGS_ALPHA_PREMUL: u32 = 1;
pub const ANDROID_BITMAP_FLAGS_ALPHA_UNPREMUL: u32 = 2;

/// Canonical Android `ADataSpace` identifier used across the Rust/C++ boundary.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum NdkDataSpace {
    Unknown = 0,
    Srgb = 1,
    Scrgb = 2,
    ScrgbLinear = 3,
    SrgbLinear = 4,
    AdobeRgb = 5,
    DisplayP3 = 6,
    Bt2020 = 7,
    Bt709 = 8,
    DciP3 = 9,
}

impl NdkDataSpace {
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            1 => Self::Srgb,
            2 => Self::Scrgb,
            3 => Self::ScrgbLinear,
            4 => Self::SrgbLinear,
            5 => Self::AdobeRgb,
            6 => Self::DisplayP3,
            7 => Self::Bt2020,
            8 => Self::Bt709,
            9 => Self::DciP3,
            _ => Self::Unknown,
        }
    }
}

/// Mirrors `skcms_TransferFunction`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct TransferFunction {
    pub g: f32,
    pub a: f32,
    pub b: f32,
    pub c: f32,
    pub d: f32,
    pub e: f32,
    pub f: f32,
}

/// Mirrors `skcms_Matrix3x3`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Matrix3x3 {
    pub vals: [[f32; 3]; 3],
}

/// Exact `SkFixedToFloat(x)` helper matching `include/private/SkFixed.h`.
#[inline]
const fn sk_fixed_to_float(x: i32) -> f32 {
    (x as f32) * (1.0 / 65536.0)
}

/// Exact transfer functions matching `SkNamedTransferFn` and `SkNDKConversions.cpp`.
pub const TF_SRGB: TransferFunction = TransferFunction {
    g: 2.4f32,
    a: (1.0_f64 / 1.055_f64) as f32,
    b: (0.055_f64 / 1.055_f64) as f32,
    c: (1.0_f64 / 12.92_f64) as f32,
    d: 0.04045f32,
    e: 0.0f32,
    f: 0.0f32,
};

pub const TF_LINEAR: TransferFunction = TransferFunction {
    g: 1.0f32,
    a: 1.0f32,
    b: 0.0f32,
    c: 0.0f32,
    d: 0.0f32,
    e: 0.0f32,
    f: 0.0f32,
};

pub const TF_2DOT2: TransferFunction = TransferFunction {
    g: 2.2f32,
    a: 1.0f32,
    b: 0.0f32,
    c: 0.0f32,
    d: 0.0f32,
    e: 0.0f32,
    f: 0.0f32,
};

pub const TF_REC2020: TransferFunction = TransferFunction {
    g: 2.22222f32,
    a: 0.909672f32,
    b: 0.0903276f32,
    c: 0.222222f32,
    d: 0.0812429f32,
    e: 0.0f32,
    f: 0.0f32,
};

pub const TF_2DOT6: TransferFunction = TransferFunction {
    g: 2.6f32,
    a: 1.0f32,
    b: 0.0f32,
    c: 0.0f32,
    d: 0.0f32,
    e: 0.0f32,
    f: 0.0f32,
};

/// Exact gamuts matching `SkNamedGamut` and `SkNDKConversions.cpp`.
pub const GAMUT_SRGB: Matrix3x3 = Matrix3x3 {
    vals: [
        [
            sk_fixed_to_float(0x6FA2),
            sk_fixed_to_float(0x6299),
            sk_fixed_to_float(0x24A0),
        ],
        [
            sk_fixed_to_float(0x38F5),
            sk_fixed_to_float(0xB785),
            sk_fixed_to_float(0x0F84),
        ],
        [
            sk_fixed_to_float(0x0390),
            sk_fixed_to_float(0x18DA),
            sk_fixed_to_float(0xB6CF),
        ],
    ],
};

pub const GAMUT_ADOBE_RGB: Matrix3x3 = Matrix3x3 {
    vals: [
        [
            sk_fixed_to_float(0x9C18),
            sk_fixed_to_float(0x348D),
            sk_fixed_to_float(0x2631),
        ],
        [
            sk_fixed_to_float(0x4FA5),
            sk_fixed_to_float(0xA02C),
            sk_fixed_to_float(0x102F),
        ],
        [
            sk_fixed_to_float(0x04FC),
            sk_fixed_to_float(0x0F95),
            sk_fixed_to_float(0xBE9C),
        ],
    ],
};

pub const GAMUT_DISPLAY_P3: Matrix3x3 = Matrix3x3 {
    vals: [
        [0.515102f32, 0.291965f32, 0.157153f32],
        [0.241182f32, 0.692236f32, 0.0665819f32],
        [-0.00104941f32, 0.0418818f32, 0.784378f32],
    ],
};

pub const GAMUT_REC2020: Matrix3x3 = Matrix3x3 {
    vals: [
        [0.673459f32, 0.165661f32, 0.125100f32],
        [0.279033f32, 0.675338f32, 0.0456288f32],
        [-0.00193139f32, 0.0299794f32, 0.797162f32],
    ],
};

pub const GAMUT_DCI_P3: Matrix3x3 = Matrix3x3 {
    vals: [
        [0.486143f32, 0.323835f32, 0.154234f32],
        [0.226676f32, 0.710327f32, 0.0629966f32],
        [0.000800549f32, 0.0432385f32, 0.78275f32],
    ],
};

struct ColorSpaceEntry {
    data_space: NdkDataSpace,
    transfer_fn: TransferFunction,
    gamut: Matrix3x3,
}

/// Exact table order from `SkNDKConversions.cpp` `gColorSpaceTable`.
const COLOR_SPACE_TABLE: &[ColorSpaceEntry] = &[
    ColorSpaceEntry {
        data_space: NdkDataSpace::Srgb,
        transfer_fn: TF_SRGB,
        gamut: GAMUT_SRGB,
    },
    ColorSpaceEntry {
        data_space: NdkDataSpace::Scrgb,
        transfer_fn: TF_SRGB,
        gamut: GAMUT_SRGB,
    },
    ColorSpaceEntry {
        data_space: NdkDataSpace::ScrgbLinear,
        transfer_fn: TF_LINEAR,
        gamut: GAMUT_SRGB,
    },
    ColorSpaceEntry {
        data_space: NdkDataSpace::SrgbLinear,
        transfer_fn: TF_LINEAR,
        gamut: GAMUT_SRGB,
    },
    ColorSpaceEntry {
        data_space: NdkDataSpace::AdobeRgb,
        transfer_fn: TF_2DOT2,
        gamut: GAMUT_ADOBE_RGB,
    },
    ColorSpaceEntry {
        data_space: NdkDataSpace::DisplayP3,
        transfer_fn: TF_SRGB,
        gamut: GAMUT_DISPLAY_P3,
    },
    ColorSpaceEntry {
        data_space: NdkDataSpace::Bt2020,
        transfer_fn: TF_REC2020,
        gamut: GAMUT_REC2020,
    },
    ColorSpaceEntry {
        data_space: NdkDataSpace::Bt709,
        transfer_fn: TF_REC2020,
        gamut: GAMUT_SRGB,
    },
    ColorSpaceEntry {
        data_space: NdkDataSpace::DciP3,
        transfer_fn: TF_2DOT6,
        gamut: GAMUT_DCI_P3,
    },
];

/// Converts an `SkColorType` to `AndroidBitmapFormat`.
pub fn to_android_bitmap_format(sk_color_type: i32) -> NdkBitmapFormat {
    match sk_color_type {
        SK_COLOR_TYPE_RGBA_8888 => NdkBitmapFormat::Rgba8888,
        SK_COLOR_TYPE_RGBA_F16 => NdkBitmapFormat::RgbaF16,
        SK_COLOR_TYPE_RGB_565 => NdkBitmapFormat::Rgb565,
        // Android allows using its alpha 8 format to get 8 bit gray pixels.
        SK_COLOR_TYPE_GRAY_8 => NdkBitmapFormat::A8,
        _ => NdkBitmapFormat::None,
    }
}

/// Converts an `AndroidBitmapFormat` to `SkColorType`.
pub fn to_sk_color_type(format: NdkBitmapFormat) -> i32 {
    match format {
        NdkBitmapFormat::Rgba8888 => SK_COLOR_TYPE_RGBA_8888,
        NdkBitmapFormat::RgbaF16 => SK_COLOR_TYPE_RGBA_F16,
        NdkBitmapFormat::Rgb565 => SK_COLOR_TYPE_RGB_565,
        NdkBitmapFormat::A8 => SK_COLOR_TYPE_GRAY_8,
        NdkBitmapFormat::Rgba4444 | NdkBitmapFormat::None => SK_COLOR_TYPE_UNKNOWN,
    }
}

/// Converts an `SkAlphaType` to Android bitmap alpha flags.
/// Returns `(flags, is_valid)`. When `is_valid` is false, upstream triggers
/// `SkDEBUGFAIL("unspecified alphaType")` and returns `ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE`.
pub fn to_android_bitmap_alpha_flags(sk_alpha_type: i32) -> (u32, bool) {
    match sk_alpha_type {
        SK_ALPHA_TYPE_PREMUL => (ANDROID_BITMAP_FLAGS_ALPHA_PREMUL, true),
        SK_ALPHA_TYPE_OPAQUE => (ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE, true),
        SK_ALPHA_TYPE_UNPREMUL => (ANDROID_BITMAP_FLAGS_ALPHA_UNPREMUL, true),
        _ => (ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE, false),
    }
}

#[inline]
fn nearly_equal_f32(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.002f32
}

fn nearly_equal_tf(x: &TransferFunction, y: &TransferFunction) -> bool {
    nearly_equal_f32(x.g, y.g)
        && nearly_equal_f32(x.a, y.a)
        && nearly_equal_f32(x.b, y.b)
        && nearly_equal_f32(x.c, y.c)
        && nearly_equal_f32(x.d, y.d)
        && nearly_equal_f32(x.e, y.e)
        && nearly_equal_f32(x.f, y.f)
}

fn nearly_equal_matrix(a: &Matrix3x3, b: &Matrix3x3) -> bool {
    for i in 0..3 {
        for j in 0..3 {
            if !nearly_equal_f32(a.vals[i][j], b.vals[i][j]) {
                return false;
            }
        }
    }
    true
}

/// Mirrors `SkNDKConversions::toDataSpace(SkColorSpace*)`.
///
/// - `is_null`: true if the `SkColorSpace*` pointer was null (returns `Srgb`).
/// - `has_numerical_and_xyz`: true if both `isNumericalTransferFn` and `toXYZD50` succeeded.
pub fn to_data_space(
    is_null: bool,
    has_numerical_and_xyz: bool,
    tf: &TransferFunction,
    gamut: &Matrix3x3,
) -> NdkDataSpace {
    if is_null {
        return NdkDataSpace::Srgb;
    }
    if has_numerical_and_xyz {
        for entry in COLOR_SPACE_TABLE {
            if nearly_equal_matrix(gamut, &entry.gamut)
                && nearly_equal_tf(tf, &entry.transfer_fn)
            {
                return entry.data_space;
            }
        }
    }
    NdkDataSpace::Unknown
}

/// Mirrors `SkNDKConversions::toColorSpace(ADataSpace)`.
pub fn to_color_space(data_space: NdkDataSpace) -> Option<(TransferFunction, Matrix3x3)> {
    for entry in COLOR_SPACE_TABLE {
        if entry.data_space == data_space {
            return Some((entry.transfer_fn, entry.gamut));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_type_round_trip() {
        let cases = [
            (SK_COLOR_TYPE_RGBA_8888, NdkBitmapFormat::Rgba8888),
            (SK_COLOR_TYPE_RGBA_F16, NdkBitmapFormat::RgbaF16),
            (SK_COLOR_TYPE_RGB_565, NdkBitmapFormat::Rgb565),
            (SK_COLOR_TYPE_GRAY_8, NdkBitmapFormat::A8),
        ];
        for (ct, fmt) in cases {
            assert_eq!(to_android_bitmap_format(ct), fmt);
            assert_eq!(to_sk_color_type(fmt), ct);
        }
        assert_eq!(to_android_bitmap_format(SK_COLOR_TYPE_BGRA_8888), NdkBitmapFormat::None);
        assert_eq!(to_sk_color_type(NdkBitmapFormat::None), SK_COLOR_TYPE_UNKNOWN);
        assert_eq!(to_sk_color_type(NdkBitmapFormat::Rgba4444), SK_COLOR_TYPE_UNKNOWN);
    }

    #[test]
    fn alpha_flags_mapping() {
        assert_eq!(
            to_android_bitmap_alpha_flags(SK_ALPHA_TYPE_PREMUL),
            (ANDROID_BITMAP_FLAGS_ALPHA_PREMUL, true)
        );
        assert_eq!(
            to_android_bitmap_alpha_flags(SK_ALPHA_TYPE_OPAQUE),
            (ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE, true)
        );
        assert_eq!(
            to_android_bitmap_alpha_flags(SK_ALPHA_TYPE_UNPREMUL),
            (ANDROID_BITMAP_FLAGS_ALPHA_UNPREMUL, true)
        );
        assert_eq!(
            to_android_bitmap_alpha_flags(SK_ALPHA_TYPE_UNKNOWN),
            (ANDROID_BITMAP_FLAGS_ALPHA_OPAQUE, false)
        );
    }

    #[test]
    fn data_space_conversions_and_tolerance() {
        // Null color space maps to sRGB.
        assert_eq!(
            to_data_space(true, false, &TF_LINEAR, &GAMUT_REC2020),
            NdkDataSpace::Srgb
        );

        // Non-numerical color space maps to Unknown.
        assert_eq!(
            to_data_space(false, false, &TF_SRGB, &GAMUT_SRGB),
            NdkDataSpace::Unknown
        );

        // Exact matches for each canonical color space.
        assert_eq!(
            to_data_space(false, true, &TF_SRGB, &GAMUT_SRGB),
            NdkDataSpace::Srgb
        );
        // Linear + sRGB matches ScrgbLinear first (matching upstream table order!).
        assert_eq!(
            to_data_space(false, true, &TF_LINEAR, &GAMUT_SRGB),
            NdkDataSpace::ScrgbLinear
        );
        assert_eq!(
            to_data_space(false, true, &TF_2DOT2, &GAMUT_ADOBE_RGB),
            NdkDataSpace::AdobeRgb
        );
        assert_eq!(
            to_data_space(false, true, &TF_SRGB, &GAMUT_DISPLAY_P3),
            NdkDataSpace::DisplayP3
        );
        assert_eq!(
            to_data_space(false, true, &TF_REC2020, &GAMUT_REC2020),
            NdkDataSpace::Bt2020
        );
        assert_eq!(
            to_data_space(false, true, &TF_REC2020, &GAMUT_SRGB),
            NdkDataSpace::Bt709
        );
        assert_eq!(
            to_data_space(false, true, &TF_2DOT6, &GAMUT_DCI_P3),
            NdkDataSpace::DciP3
        );

        // Within 0.002 tolerance still matches.
        let mut perturbed = TF_2DOT6;
        perturbed.g += 0.0015;
        assert_eq!(
            to_data_space(false, true, &perturbed, &GAMUT_DCI_P3),
            NdkDataSpace::DciP3
        );

        // Beyond 0.002 tolerance fails.
        perturbed.g = TF_2DOT6.g + 0.003;
        assert_eq!(
            to_data_space(false, true, &perturbed, &GAMUT_DCI_P3),
            NdkDataSpace::Unknown
        );

        // Reverse lookup.
        assert!(to_color_space(NdkDataSpace::Unknown).is_none());
        let (tf, gamut) = to_color_space(NdkDataSpace::DisplayP3).unwrap();
        assert_eq!(tf, TF_SRGB);
        assert_eq!(gamut, GAMUT_DISPLAY_P3);
        let (tf_lin, gamut_lin) = to_color_space(NdkDataSpace::SrgbLinear).unwrap();
        assert_eq!(tf_lin, TF_LINEAR);
        assert_eq!(gamut_lin, GAMUT_SRGB);
    }
}
