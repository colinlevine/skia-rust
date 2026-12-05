//! Color matrix, LUT, transfer-table, and gradient color filter effect computations.
//!
//! Covers:
//! - `BlackAndWhiteEffect.cpp`
//! - `BrightnessContrastEffect.cpp`
//! - `CCTonerEffect.cpp`
//! - `ColorOverlayStyles.cpp`
//! - `FillEffect.cpp`
//! - `HueSaturationEffect.cpp`
//! - `InvertEffect.cpp`
//! - `LevelsEffect.cpp`
//! - `ShiftChannelsEffect.cpp`
//! - `ThresholdEffect.cpp`
//! - `TintEffect.cpp`
//! - `TritoneEffect.cpp`

use crate::math::{
    color4f_to_sk_color, color_matrix_concat, lerp_color_l32, sk_scalar_nearly_equal,
    sk_scalar_nearly_zero, sk_scalar_round_to_int, sk_scalar_trunc_to_int, sk_tpin,
    SK_LUM_COEFF_B, SK_LUM_COEFF_G, SK_LUM_COEFF_R, SK_SCALAR_NEARLY_ZERO, SK_SCALAR_PI,
};

// ============================================================================
// 1. BlackAndWhiteEffect.cpp
// ============================================================================

pub const BLACK_AND_WHITE_SKSL: &str = concat!(
    "uniform half kR, kY, kG, kC, kB, kM;",
    "half4 main(half4 c) {",
    "half m = min(min(c.r, c.g), c.b),",
    "dr = c.r - m,",
    "dg = c.g - m,",
    "db = c.b - m,",
    "wy = min(dr,dg),",
    "wc = min(dg,db),",
    "wm = min(db,dr),",
    "wr = dr - wy - wm,",
    "wg = dg - wy - wc,",
    "wb = db - wc - wm,",
    "l = m + kR*wr + kY*wy + kG*wg + kC*wc + kB*wb + kM*wm;",
    "return half4(l, l, l, c.a);",
    "}",
);

#[inline]
pub fn black_and_white_coeffs(coeffs: [f32; 6]) -> [f32; 6] {
    [
        coeffs[0] / 100.0,
        coeffs[1] / 100.0,
        coeffs[2] / 100.0,
        coeffs[3] / 100.0,
        coeffs[4] / 100.0,
        coeffs[5] / 100.0,
    ]
}

// ============================================================================
// 2. BrightnessContrastEffect.cpp
// ============================================================================

pub const CONTRAST_EFFECT_SKSL: &str = concat!(
    "uniform half a;",
    "uniform half b;",
    "uniform half c;",
    "half4 main(half4 color) {",
    "color.rgb = ((a*color.rgb + b)*color.rgb + c)*color.rgb;",
    "return color;",
    "}",
);

pub const BRIGHTNESS_EFFECT_SKSL: &str = concat!(
    "uniform half a;",
    "half4 main(half4 color) {",
    "color.rgb = 1 - pow(1 - color.rgb, half3(a));",
    "return color;",
    "}",
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrightnessContrastParams {
    pub is_legacy: bool,
    pub legacy_matrix: [f32; 20],
    pub has_brightness: bool,
    pub brightness_coeff: f32,
    pub has_contrast: bool,
    pub contrast_coeffs: [f32; 3],
}

pub fn compute_brightness_contrast(
    raw_brightness: f32,
    raw_contrast: f32,
    use_legacy: f32,
) -> BrightnessContrastParams {
    if sk_scalar_round_to_int(use_legacy) != 0 {
        let brightness = sk_tpin(raw_brightness, -100.0, 100.0) / 255.0;
        let contrast = sk_tpin(raw_contrast, -100.0, 100.0) / 100.0;

        let s = if contrast > 0.0 {
            1.0 / (1.0 - contrast).max(SK_SCALAR_NEARLY_ZERO)
        } else {
            1.0 + contrast
        };

        let b = 0.5f32 * (1.0 - s) + brightness * s.max(1.0);

        let cm = [
            s, 0.0, 0.0, 0.0, b,
            0.0, s, 0.0, 0.0, b,
            0.0, 0.0, s, 0.0, b,
            0.0, 0.0, 0.0, 1.0, 0.0,
        ];

        BrightnessContrastParams {
            is_legacy: true,
            legacy_matrix: cm,
            has_brightness: false,
            brightness_coeff: 1.0,
            has_contrast: false,
            contrast_coeffs: [0.0; 3],
        }
    } else {
        let brightness = sk_tpin(raw_brightness, -150.0, 150.0) / 150.0;
        let contrast = sk_tpin(raw_contrast, -50.0, 100.0) / 100.0;

        let has_brightness = !sk_scalar_nearly_zero(brightness);
        let brightness_coeff = if has_brightness {
            2.0f32.powf(brightness * 1.8f32)
        } else {
            1.0
        };

        // Matches C++ BrightnessContrastEffect.cpp:233 (`SkScalarNearlyZero(fContrast)`).
        let has_contrast = !sk_scalar_nearly_zero(raw_contrast);
        let contrast_coeffs = if has_contrast {
            let b = SK_SCALAR_PI * contrast;
            let a = -2.0 * b / 3.0;
            let c = 1.0 - b / 3.0;
            [a, b, c]
        } else {
            [0.0; 3]
        };

        BrightnessContrastParams {
            is_legacy: false,
            legacy_matrix: [0.0; 20],
            has_brightness,
            brightness_coeff,
            has_contrast,
            contrast_coeffs,
        }
    }
}

// ============================================================================
// 3. CCTonerEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CCTonerParams {
    pub colors: [u32; 5],
    pub weight: f32,
}

pub fn compute_cc_toner(
    tone: f32,
    shadows: u32,
    darktones: u32,
    midtones: u32,
    brights: u32,
    highlights: u32,
    blend: f32,
) -> CCTonerParams {
    let colors = match sk_scalar_round_to_int(tone) {
        // duotone
        1 => [
            shadows,
            lerp_color_l32(shadows, highlights, 0.25),
            lerp_color_l32(shadows, highlights, 0.5),
            lerp_color_l32(shadows, highlights, 0.75),
            highlights,
        ],
        // tritone
        2 => [
            shadows,
            lerp_color_l32(shadows, midtones, 0.5),
            midtones,
            lerp_color_l32(midtones, highlights, 0.5),
            highlights,
        ],
        // pentone
        3 => [shadows, darktones, midtones, brights, highlights],
        // solid
        _ => [midtones, midtones, midtones, midtones, midtones],
    };

    CCTonerParams {
        colors,
        weight: (100.0 - blend) / 100.0,
    }
}

// ============================================================================
// 4. ColorOverlayStyles.cpp
// ============================================================================

pub fn compute_color_overlay_matrix(color: [f32; 4], opacity_pct: f32) -> [f32; 20] {
    let opacity = sk_tpin(opacity_pct / 100.0, 0.0, 1.0);
    let inv = 1.0 - opacity;
    [
        inv, 0.0, 0.0, 0.0, color[0] * opacity,
        0.0, inv, 0.0, 0.0, color[1] * opacity,
        0.0, 0.0, inv, 0.0, color[2] * opacity,
        0.0, 0.0, 0.0, color[3], 0.0,
    ]
}

// ============================================================================
// 5. FillEffect.cpp
// ============================================================================

#[inline]
pub fn compute_fill_color(color: [f32; 4], opacity: f32) -> u32 {
    let c = [color[0], color[1], color[2], sk_tpin(opacity, 0.0, 1.0)];
    color4f_to_sk_color(c)
}

// ============================================================================
// 6. HueSaturationEffect.cpp
// ============================================================================

pub const SATURATE_SKSL: &str = concat!(
    "uniform half u_scale;",
    "half4 main(half4 c) {",
    "half2 rg_srt = (c.r < c.g) ? c.rg : c.gr;",
    "half c_min = min(rg_srt.x, c.b),",
    "c_max = max(rg_srt.y, c.b),",
    "ch     = max(c_max - c_min, 0.0001),",
    "ch_mid = (c_min + c_max)*0.5,",
    "scale_max = min(ch_mid, c.a - ch_mid)/ch*2,",
    "scale = min(u_scale, scale_max);",
    "c.rgb = ch_mid + (c.rgb - ch_mid)*scale;",
    "return c;",
    "}",
);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HueSaturationParams {
    pub active: bool,
    pub has_hue: bool,
    pub hue_matrix: [f32; 20],
    pub has_sat: bool,
    pub chroma_scale: f32,
    pub has_light: bool,
    pub light_matrix: [f32; 20],
}

pub fn compute_hue_saturation(
    chan_ctrl: f32,
    master_hue: f32,
    master_sat: f32,
    master_light: f32,
) -> HueSaturationParams {
    const K_MASTER_CHAN: i32 = 0x01;
    const K_MAX_SCALE: f32 = 126.0;

    if (chan_ctrl as i32) != K_MASTER_CHAN {
        return HueSaturationParams {
            active: false,
            has_hue: false,
            hue_matrix: [0.0; 20],
            has_sat: false,
            chroma_scale: 1.0,
            has_light: false,
            light_matrix: [0.0; 20],
        };
    }

    let has_hue = !sk_scalar_nearly_zero(master_hue);
    let hue_matrix = if has_hue {
        let h = master_hue / 360.0;
        [
            1.0, 0.0, 0.0, 0.0, h,
            0.0, 1.0, 0.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0, 0.0,
        ]
    } else {
        [0.0; 20]
    };

    let has_sat = !sk_scalar_nearly_zero(master_sat);
    let chroma_scale = if has_sat {
        let s = sk_tpin(master_sat / 100.0, -1.0, 1.0);
        if s < 0.0 {
            s + 1.0
        } else {
            (1.0 / (1.0 - s)).min(K_MAX_SCALE)
        }
    } else {
        1.0
    };

    let has_light = !sk_scalar_nearly_zero(master_light);
    let light_matrix = if has_light {
        let l = sk_tpin(master_light / 100.0, -1.0, 1.0);
        let ls = 1.0 - l.abs();
        let lo = if l < 0.0 { 0.0 } else { 1.0 - ls };
        [
            ls, 0.0, 0.0, 0.0, lo,
            0.0, ls, 0.0, 0.0, lo,
            0.0, 0.0, ls, 0.0, lo,
            0.0, 0.0, 0.0, 1.0, 0.0,
        ]
    } else {
        [0.0; 20]
    };

    HueSaturationParams {
        active: true,
        has_hue,
        hue_matrix,
        has_sat,
        chroma_scale,
        has_light,
        light_matrix,
    }
}

// ============================================================================
// 7. InvertEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InvertParams {
    pub matrix: [f32; 20],
    pub is_hsl: bool,
}

pub fn compute_invert(channel: f32) -> InvertParams {
    const K_RGB_CHANNEL: u8 = 1;
    const K_R_CHANNEL: u8 = 2;
    const K_G_CHANNEL: u8 = 3;
    const K_B_CHANNEL: u8 = 4;
    const K_HLS_CHANNEL: u8 = 6;
    const K_H_CHANNEL: u8 = 7;
    const K_L_CHANNEL: u8 = 8;
    const K_S_CHANNEL: u8 = 9;
    const K_YIQ_CHANNEL: u8 = 11;
    const K_Y_CHANNEL: u8 = 12;
    const K_I_CHANNEL: u8 = 13;
    const K_Q_CHANNEL: u8 = 14;
    const K_A_CHANNEL: u8 = 16;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Cs {
        Rgb,
        Hsl,
        Yiq,
    }

    let (scale, trans, cs) = match channel as u8 {
        K_R_CHANNEL => ([-1.0, 1.0, 1.0, 1.0], [1.0, 0.0, 0.0, 0.0], Cs::Rgb),
        K_G_CHANNEL => ([1.0, -1.0, 1.0, 1.0], [0.0, 1.0, 0.0, 0.0], Cs::Rgb),
        K_B_CHANNEL => ([1.0, 1.0, -1.0, 1.0], [0.0, 0.0, 1.0, 0.0], Cs::Rgb),
        K_A_CHANNEL => ([1.0, 1.0, 1.0, -1.0], [0.0, 0.0, 0.0, 1.0], Cs::Rgb),
        K_RGB_CHANNEL => ([-1.0, -1.0, -1.0, 1.0], [1.0, 1.0, 1.0, 0.0], Cs::Rgb),

        K_H_CHANNEL => ([-1.0, 1.0, 1.0, 1.0], [0.5, 0.0, 0.0, 0.0], Cs::Hsl),
        K_S_CHANNEL => ([1.0, -1.0, 1.0, 1.0], [0.0, 1.0, 0.0, 0.0], Cs::Hsl),
        K_L_CHANNEL => ([1.0, 1.0, -1.0, 1.0], [0.0, 0.0, 1.0, 0.0], Cs::Hsl),
        K_HLS_CHANNEL => ([-1.0, -1.0, -1.0, 1.0], [0.5, 1.0, 1.0, 0.0], Cs::Hsl),

        K_Y_CHANNEL => ([-1.0, 1.0, 1.0, 1.0], [1.0, 0.0, 0.0, 0.0], Cs::Yiq),
        K_I_CHANNEL => ([1.0, -1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0], Cs::Yiq),
        K_Q_CHANNEL => ([1.0, 1.0, -1.0, 1.0], [0.0, 0.0, 0.0, 0.0], Cs::Yiq),
        K_YIQ_CHANNEL => ([-1.0, -1.0, -1.0, 1.0], [1.0, 0.0, 0.0, 0.0], Cs::Yiq),

        _ => ([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, 0.0], Cs::Rgb),
    };

    let mut m = [
        scale[0], 0.0, 0.0, 0.0, trans[0],
        0.0, scale[1], 0.0, 0.0, trans[1],
        0.0, 0.0, scale[2], 0.0, trans[2],
        0.0, 0.0, 0.0, scale[3], trans[3],
    ];

    if cs == Cs::Yiq {
        const RGB2YIQ: [f32; 20] = [
            0.2990, 0.5870, 0.1140, 0.0, 0.0,
            0.5959, -0.2746, -0.3213, 0.0, 0.0,
            0.2115, -0.5227, 0.3112, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0, 0.0,
        ];
        const YIQ2RGB: [f32; 20] = [
            1.0, 0.9560, 0.6190, 0.0, 0.0,
            1.0, -0.2720, -0.6470, 0.0, 0.0,
            1.0, -1.1060, 1.7030, 0.0, 0.0,
            0.0, 0.0, 0.0, 1.0, 0.0,
        ];
        // m.preConcat(RGB2YIQ); m.postConcat(YIQ2RGB);
        m = color_matrix_concat(&m, &RGB2YIQ);
        m = color_matrix_concat(&YIQ2RGB, &m);
    }

    InvertParams {
        matrix: m,
        is_hsl: cs == Cs::Hsl,
    }
}

// ============================================================================
// 8. LevelsEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelsChannelMapper {
    pub in_black: f32,
    pub in_white: f32,
    pub out_black: f32,
    pub out_white: f32,
    pub gamma: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LevelsClipInfo {
    pub clip_black: f32,
    pub clip_white: f32,
}

/// Builds a 256-entry transfer LUT matching `ChannelMapper::build_lut` in `LevelsEffect.cpp`.
/// Returns `false` if the channel mapping is a no-op.
pub fn build_levels_lut(
    mapper: &LevelsChannelMapper,
    clip_info: &LevelsClipInfo,
    out_lut: &mut [u8; 256],
) -> bool {
    let mut in_0 = mapper.in_black;
    let in_1 = mapper.in_white;
    let out_0 = mapper.out_black;
    let out_1 = mapper.out_white;
    let g = 1.0f32 / mapper.gamma.max(0.0f32);

    let mut clip = [0.0f32, 1.0f32];
    const K_LOTTIE_DO_CLIP: i32 = 1;
    if sk_scalar_trunc_to_int(clip_info.clip_black) == K_LOTTIE_DO_CLIP {
        let idx = if mapper.out_black <= mapper.out_white { 0 } else { 1 };
        clip[idx] = sk_tpin(out_0, 0.0, 1.0);
    }
    if sk_scalar_trunc_to_int(clip_info.clip_white) == K_LOTTIE_DO_CLIP {
        let idx = if mapper.out_black <= mapper.out_white { 1 } else { 0 };
        clip[idx] = sk_tpin(out_1, 0.0, 1.0);
    }

    if sk_scalar_nearly_equal(in_0, out_0)
        && sk_scalar_nearly_equal(in_1, out_1)
        && sk_scalar_nearly_equal(g, 1.0)
    {
        return false;
    }

    let mut d_in = in_1 - in_0;
    let d_out = out_1 - out_0;

    if sk_scalar_nearly_zero(d_in) {
        let k_epsilon = 2.0f32 * SK_SCALAR_NEARLY_ZERO;
        d_in += k_epsilon.copysign(d_in);
        in_0 += k_epsilon.copysign(0.5f32 - in_0);
    }

    let mut t = -in_0 / d_in;
    let d_t = (1.0f32 / 255.0f32) / d_in;

    for slot in out_lut.iter_mut() {
        let out = out_0 + d_out * t.max(0.0f32).powf(g);
        *slot = (sk_tpin(out, clip[0], clip[1]) * 255.0f32).round() as u8;
        t += d_t;
    }

    true
}

/// Bitmask for `EasyLevelsEffectAdapter::onSync()`: bit 0 = A, bit 1 = R, bit 2 = G, bit 3 = B.
/// Returns 0 if channel is out of `[1..=5]`.
pub fn easy_levels_channel_mask(channel: f32) -> u8 {
    match sk_scalar_trunc_to_int(channel) {
        1 => 0b1110, // RGB
        2 => 0b0010, // R
        3 => 0b0100, // G
        4 => 0b1000, // B
        5 => 0b0001, // A
        _ => 0,
    }
}

// ============================================================================
// 9. ShiftChannelsEffect.cpp
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShiftChannelsParams {
    pub matrix: [f32; 20],
    pub expand_to_bbox: bool,
}

pub fn compute_shift_channels(r: f32, g: f32, b: f32, a: f32) -> ShiftChannelsParams {
    const K_FULL_ON: f32 = 9.0;
    const K_MAX: f32 = 10.0;

    const SOURCE_COEFFS: [[f32; 5]; 10] = [
        [0.0, 0.0, 0.0, 1.0, 0.0],                         // kAlpha (1)
        [1.0, 0.0, 0.0, 0.0, 0.0],                         // kRed (2)
        [0.0, 1.0, 0.0, 0.0, 0.0],                         // kGreen (3)
        [0.0, 0.0, 1.0, 0.0, 0.0],                         // kBlue (4)
        [SK_LUM_COEFF_R, SK_LUM_COEFF_G, SK_LUM_COEFF_B, 0.0, 0.0], // kLuminance (5)
        [0.0, 0.0, 0.0, 0.0, 0.0],                         // kHue (6, TODO)
        [0.0, 0.0, 0.0, 0.0, 0.0],                         // kLightness (7, TODO)
        [0.0, 0.0, 0.0, 0.0, 0.0],                         // kSaturation (8, TODO)
        [0.0, 0.0, 0.0, 0.0, 1.0],                         // kFullOn (9)
        [0.0, 0.0, 0.0, 0.0, 0.0],                         // kFullOff (10)
    ];

    let coeffs = |src: f32| -> &[f32; 5] {
        let pinned = sk_tpin(src, 1.0, K_MAX);
        &SOURCE_COEFFS[(pinned as usize) - 1]
    };

    let rc = coeffs(r);
    let gc = coeffs(g);
    let bc = coeffs(b);
    let ac = coeffs(a);

    let matrix = [
        rc[0], rc[1], rc[2], rc[3], rc[4],
        gc[0], gc[1], gc[2], gc[3], gc[4],
        bc[0], bc[1], bc[2], bc[3], bc[4],
        ac[0], ac[1], ac[2], ac[3], ac[4],
    ];

    ShiftChannelsParams {
        matrix,
        expand_to_bbox: a == K_FULL_ON,
    }
}

// ============================================================================
// 10. ThresholdEffect.cpp
// ============================================================================

pub const THRESHOLD_SKSL: &str = concat!(
    "uniform half t;",
    "half4 main(half4 color) {",
    "half4 c = unpremul(color);",
    "half lum = dot(c.rgb, half3(0.2126, 0.7152, 0.0722)),",
    "bw = step(t, lum);",
    "return bw.xxx1 * c.a;",
    "}",
);

// ============================================================================
// 11. TintEffect.cpp
// ============================================================================

#[inline]
pub fn compute_tint_weight(amount: f32) -> f32 {
    amount / 100.0
}

// ============================================================================
// 12. TritoneEffect.cpp
// ============================================================================

#[inline]
pub fn compute_tritone_weight(blend_amount: f32) -> f32 {
    (100.0 - blend_amount) / 100.0
}
