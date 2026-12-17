#![forbid(unsafe_code)]

//! Variation axis coordinate clamping/conversion (`computeAxisValues`),
//! `scanInstance` style resolution, PostScript weight-name lookup table,
//! and CPAL palette override resolution matching `src/ports/SkFontHost_FreeType.cpp`.

use crate::fixed::{fixed_round_to_int, fixed_to_scalar, scalar_to_fixed};
use crate::flags::{FT_STYLE_FLAG_BOLD, FT_STYLE_FLAG_ITALIC};
use skia_rs_geometry::{pin_f32, scalar_round_to_int};
use skia_rs_math::scalar::float_interp_func;

pub const TAG_WGHT: u32 =
    ((b'w' as u32) << 24) | ((b'g' as u32) << 16) | ((b'h' as u32) << 8) | (b't' as u32);
pub const TAG_WDTH: u32 =
    ((b'w' as u32) << 24) | ((b'd' as u32) << 16) | ((b't' as u32) << 8) | (b'h' as u32);
pub const TAG_SLNT: u32 =
    ((b's' as u32) << 24) | ((b'l' as u32) << 16) | ((b'n' as u32) << 8) | (b't' as u32);
pub const TAG_ITAL: u32 =
    ((b'i' as u32) << 24) | ((b't' as u32) << 16) | ((b'a' as u32) << 8) | (b'l' as u32);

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

pub const WIDTH_ULTRA_CONDENSED: i32 = 1;
pub const WIDTH_NORMAL: i32 = 5;
pub const WIDTH_ULTRA_EXPANDED: i32 = 9;

pub const SLANT_UPRIGHT: u8 = 0;
pub const SLANT_ITALIC: u8 = 1;
pub const SLANT_OBLIQUE: u8 = 2;

const WIDTH_AXIS_PERCENTAGES: [f32; 9] = [50.0, 62.5, 75.0, 87.5, 100.0, 112.5, 125.0, 150.0, 200.0];
const WIDTH_STYLE_VALUES: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];

/// Exact match for `SkFontDescriptor::SkFontStyleWidthForWidthAxisValue`.
#[inline]
pub fn font_style_width_for_width_axis_value(width: f32) -> i32 {
    scalar_round_to_int(float_interp_func(
        width,
        &WIDTH_AXIS_PERCENTAGES,
        &WIDTH_STYLE_VALUES,
    ))
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FontStyleValue {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl Default for FontStyleValue {
    fn default() -> Self {
        Self {
            weight: WEIGHT_NORMAL,
            width: WIDTH_NORMAL,
            slant: SLANT_UPRIGHT,
        }
    }
}

impl FontStyleValue {
    /// Clamps fields to valid `SkFontStyle` ranges.
    #[inline]
    pub fn clamped(self) -> Self {
        Self {
            weight: self.weight.clamp(WEIGHT_INVISIBLE, WEIGHT_EXTRA_BLACK),
            width: self
                .width
                .clamp(WIDTH_ULTRA_CONDENSED, WIDTH_ULTRA_EXPANDED),
            slant: self.slant.min(SLANT_OBLIQUE),
        }
    }
}

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AxisDef {
    pub tag: u32,
    pub min: f32,
    pub def: f32,
    pub max: f32,
}

#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct AxisCoord {
    pub axis: u32,
    pub value: f32,
}

/// Exact sorted 25-entry PostScript weight lookup table from `SkFontScanner_FreeType::scanInstance`.
const COMMON_PS_WEIGHTS: [(&str, i32); 25] = [
    ("all", WEIGHT_NORMAL),
    ("black", WEIGHT_BLACK),
    ("bold", WEIGHT_BOLD),
    ("book", (WEIGHT_NORMAL + WEIGHT_LIGHT) / 2),
    ("demi", WEIGHT_SEMI_BOLD),
    ("demibold", WEIGHT_SEMI_BOLD),
    ("extra", WEIGHT_EXTRA_BOLD),
    ("extrabold", WEIGHT_EXTRA_BOLD),
    ("extralight", WEIGHT_EXTRA_LIGHT),
    ("hairline", WEIGHT_THIN),
    ("heavy", WEIGHT_BLACK),
    ("light", WEIGHT_LIGHT),
    ("medium", WEIGHT_MEDIUM),
    ("normal", WEIGHT_NORMAL),
    ("plain", WEIGHT_NORMAL),
    ("regular", WEIGHT_NORMAL),
    ("roman", WEIGHT_NORMAL),
    ("semibold", WEIGHT_SEMI_BOLD),
    ("standard", WEIGHT_NORMAL),
    ("thin", WEIGHT_THIN),
    ("ultra", WEIGHT_EXTRA_BOLD),
    ("ultrablack", WEIGHT_EXTRA_BLACK),
    ("ultrabold", WEIGHT_EXTRA_BOLD),
    ("ultraheavy", WEIGHT_EXTRA_BLACK),
    ("ultralight", WEIGHT_EXTRA_LIGHT),
];

/// Case-insensitive ASCII lookup matching `SkStrLCSearch` over `commonWeights`.
pub fn lookup_ps_weight_name(weight_name: &str) -> Option<i32> {
    let lower = weight_name.to_ascii_lowercase();
    COMMON_PS_WEIGHTS
        .binary_search_by_key(&lower.as_str(), |&(name, _)| name)
        .ok()
        .map(|idx| COMMON_PS_WEIGHTS[idx].1)
}

/// Exact port of `SkFontScanner_FreeType::computeAxisValues` (lines 2433-2556).
pub fn compute_axis_values(
    axis_definitions: &[AxisDef],
    current: &[AxisCoord],
    requested: &[AxisCoord],
    initial_style: Option<FontStyleValue>,
) -> (Vec<i32>, Option<FontStyleValue>) {
    let mut weight = WEIGHT_NORMAL;
    let mut width = WIDTH_NORMAL;
    let mut slant = SLANT_UPRIGHT;
    if let Some(st) = initial_style {
        weight = st.weight;
        width = st.width;
        slant = st.slant;
    }

    let mut slnt_value: Option<i32> = None;
    let mut ital_value: Option<i32> = None;
    let mut axis_values = Vec::with_capacity(axis_definitions.len());

    for def in axis_definitions {
        let mut val_fixed = scalar_to_fixed(def.def);

        // Current position (last matching coordinate wins).
        for coord in current.iter().rev() {
            if def.tag == coord.axis {
                let pinned = pin_f32(coord.value, def.min, def.max);
                val_fixed = scalar_to_fixed(pinned);
                break;
            }
        }

        // Requested position (last matching coordinate wins, per css-fonts-4).
        for coord in requested.iter().rev() {
            if def.tag == coord.axis {
                let pinned = pin_f32(coord.value, def.min, def.max);
                val_fixed = scalar_to_fixed(pinned);
                break;
            }
        }

        axis_values.push(val_fixed);

        if initial_style.is_some() {
            if def.tag == TAG_WGHT {
                let wght_range = def.max - def.min;
                if wght_range > 5.0 && wght_range <= 1000.0 && def.max <= 1000.0 {
                    weight = fixed_round_to_int(val_fixed);
                }
            }
            if def.tag == TAG_WDTH {
                let wdth_range = def.max - def.min;
                if wdth_range > 0.0 && wdth_range <= 500.0 && def.max <= 500.0 {
                    let wdth_val = fixed_to_scalar(val_fixed);
                    width = font_style_width_for_width_axis_value(wdth_val);
                }
            }
            if def.tag == TAG_SLNT {
                slnt_value = Some(val_fixed);
            }
            if def.tag == TAG_ITAL {
                ital_value = Some(val_fixed);
            }
        }
    }

    if let Some(iv) = ital_value.filter(|&v| v != 0) {
        let _ = iv;
        slant = SLANT_ITALIC;
    } else if let Some(sv) = slnt_value.filter(|&v| v != 0) {
        let _ = sv;
        slant = SLANT_OBLIQUE;
    } else if ital_value == Some(0) && slnt_value == Some(0) {
        slant = SLANT_UPRIGHT;
    } else if ital_value == Some(0) && slnt_value.is_none() {
        if slant == SLANT_ITALIC {
            slant = SLANT_UPRIGHT;
        }
    } else if ital_value.is_none() && slnt_value == Some(0) && slant == SLANT_OBLIQUE {
        slant = SLANT_UPRIGHT;
    }

    let out_style = initial_style.map(|_| {
        FontStyleValue {
            weight,
            width,
            slant,
        }
        .clamped()
    });

    (axis_values, out_style)
}

#[derive(Copy, Clone, Debug, Default)]
pub struct ScanOs2Style {
    pub weight_class: u16,
    pub width_class: u16,
    pub fs_selection: u16,
}

/// Exact port of style resolution in `SkFontScanner_FreeType::scanInstance` (lines 2269-2412).
pub fn resolve_scan_instance_style(
    style_flags: i64,
    os2: Option<ScanOs2Style>,
    has_axes: bool,
    axes: &[AxisDef],
    var_coords_fixed: Option<&[i64]>,
    ps_weight_name: Option<&str>,
) -> FontStyleValue {
    let mut weight = WEIGHT_NORMAL;
    let mut width = WIDTH_NORMAL;
    let mut slant = SLANT_UPRIGHT;

    if (style_flags & FT_STYLE_FLAG_BOLD) != 0 {
        weight = WEIGHT_BOLD;
    }
    if (style_flags & FT_STYLE_FLAG_ITALIC) != 0 {
        slant = SLANT_ITALIC;
    }

    if let Some(os2_info) = os2 {
        weight = os2_info.weight_class as i32;
        width = os2_info.width_class as i32;
        // OS/2::fsSelection bit 9 indicates oblique.
        if (os2_info.fs_selection & (1u16 << 9)) != 0 {
            slant = SLANT_OBLIQUE;
        }
    }

    if has_axes {
        let mut wght_index = None;
        let mut wdth_index = None;
        let mut slnt_index = None;
        for (i, def) in axes.iter().enumerate() {
            if def.tag == TAG_WGHT {
                let range = def.max - def.min;
                if range > 5.0 && range <= 1000.0 && def.max <= 1000.0 {
                    wght_index = Some(i);
                }
            }
            if def.tag == TAG_WDTH {
                let range = def.max - def.min;
                if range > 0.0 && range <= 500.0 && def.max <= 500.0 {
                    wdth_index = Some(i);
                }
            }
            if def.tag == TAG_SLNT {
                slnt_index = Some(i);
            }
        }
        if let Some(coords) = var_coords_fixed {
            if let Some(idx) = wght_index {
                if idx < coords.len() {
                    weight = fixed_round_to_int(coords[idx] as i32);
                }
            }
            if let Some(idx) = wdth_index {
                if idx < coords.len() {
                    let wdth_val = fixed_to_scalar(coords[idx] as i32);
                    width = font_style_width_for_width_axis_value(wdth_val);
                }
            }
            if let Some(idx) = slnt_index {
                if idx < coords.len() && fixed_to_scalar(coords[idx] as i32) < 0.0 {
                    slant = SLANT_OBLIQUE;
                }
            }
        }
    }

    if os2.is_none() && !has_axes {
        if let Some(name) = ps_weight_name {
            if let Some(w) = lookup_ps_weight_name(name) {
                weight = w;
            }
        }
    }

    FontStyleValue {
        weight,
        width,
        slant,
    }
    .clamped()
}

/// Resolves the base palette index matching `SkTypeface_FreeType::FaceRec::setupPalette`.
/// Out-of-range values fall back to 0.
#[inline]
pub fn resolve_base_palette_index(requested: i32, num_palettes: u16) -> u16 {
    if requested >= 0 && requested <= (u16::MAX as i32) && (requested as u16) < num_palettes {
        requested as u16
    } else {
        0
    }
}

/// Applies `SkFontArguments::Palette::Override` entries onto a FreeType BGRA palette
/// and produces the corresponding `SkColor` (`0xAARRGGBB`) palette entries.
pub fn apply_palette_overrides(
    ft_bgra_palette: &mut [[u8; 4]],
    overrides: &[(u16, u32)],
) -> Vec<u32> {
    let count = ft_bgra_palette.len();
    for &(index, sk_color) in overrides {
        if (index as usize) < count {
            let a = ((sk_color >> 24) & 0xFF) as u8;
            let r = ((sk_color >> 16) & 0xFF) as u8;
            let g = ((sk_color >> 8) & 0xFF) as u8;
            let b = (sk_color & 0xFF) as u8;
            ft_bgra_palette[index as usize] = [b, g, r, a];
        }
    }
    ft_bgra_palette
        .iter()
        .map(|&[b, g, r, a]| {
            ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn axis_values_clamping_and_css_last_wins() {
        let defs = [
            AxisDef {
                tag: TAG_WGHT,
                min: 100.0,
                def: 400.0,
                max: 900.0,
            },
            AxisDef {
                tag: TAG_WDTH,
                min: 50.0,
                def: 100.0,
                max: 200.0,
            },
            AxisDef {
                tag: TAG_SLNT,
                min: -15.0,
                def: 0.0,
                max: 0.0,
            },
            AxisDef {
                tag: TAG_ITAL,
                min: 0.0,
                def: 0.0,
                max: 1.0,
            },
        ];
        let requested = [
            AxisCoord {
                axis: TAG_WGHT,
                value: 300.0,
            },
            AxisCoord {
                axis: TAG_WGHT,
                value: 1500.0, // pinned to 900, and last wins
            },
            AxisCoord {
                axis: TAG_WDTH,
                value: 75.0,
            },
            AxisCoord {
                axis: TAG_SLNT,
                value: -10.0,
            },
        ];
        let (vals, style) = compute_axis_values(&defs, &[], &requested, Some(FontStyleValue::default()));
        assert_eq!(vals[0], scalar_to_fixed(900.0));
        assert_eq!(vals[1], scalar_to_fixed(75.0));
        assert_eq!(vals[2], scalar_to_fixed(-10.0));
        assert_eq!(vals[3], 0);
        let st = style.unwrap();
        assert_eq!(st.weight, 900);
        assert_eq!(st.width, 3); // Condensed = 75%
        assert_eq!(st.slant, SLANT_OBLIQUE);
    }

    #[test]
    fn ps_weight_lookup_case_insensitive() {
        assert_eq!(lookup_ps_weight_name("Bold"), Some(WEIGHT_BOLD));
        assert_eq!(lookup_ps_weight_name("BOOK"), Some(350));
        assert_eq!(lookup_ps_weight_name("UltraBlack"), Some(WEIGHT_EXTRA_BLACK));
        assert_eq!(lookup_ps_weight_name("unknown"), None);
    }

    #[test]
    fn palette_overrides_out_of_bounds_ignored() {
        assert_eq!(resolve_base_palette_index(5, 3), 0);
        assert_eq!(resolve_base_palette_index(-1, 3), 0);
        assert_eq!(resolve_base_palette_index(2, 3), 2);

        let mut pal = [[0x00, 0x00, 0xFF, 0xFF], [0xFF, 0x00, 0x00, 0xFF]];
        let sk_pal = apply_palette_overrides(&mut pal, &[(1, 0x8011_2233), (5, 0xFFFF_FFFF)]);
        assert_eq!(sk_pal[0], 0xFFFF_0000);
        assert_eq!(sk_pal[1], 0x8011_2233);
        assert_eq!(pal[1], [0x33, 0x22, 0x11, 0x80]);
    }

    #[test]
    fn scan_instance_style_precedence_and_slant_table() {
        // OS/2 oblique bit 9 overrides italic
        let st = resolve_scan_instance_style(
            FT_STYLE_FLAG_BOLD | FT_STYLE_FLAG_ITALIC,
            Some(ScanOs2Style {
                weight_class: 600,
                width_class: 7,
                fs_selection: 1 << 9,
            }),
            false,
            &[],
            None,
            None,
        );
        assert_eq!(
            st,
            FontStyleValue {
                weight: 600,
                width: 7,
                slant: SLANT_OBLIQUE,
            }
        );

        // PS weight fallback when no OS/2 and no axes
        let st_ps = resolve_scan_instance_style(0, None, false, &[], None, Some("SemiBold"));
        assert_eq!(st_ps.weight, WEIGHT_SEMI_BOLD);

        // ital=0 resets initial Italic to Upright
        let defs = [AxisDef {
            tag: TAG_ITAL,
            min: 0.0,
            def: 0.0,
            max: 1.0,
        }];
        let (_, cleared) = compute_axis_values(
            &defs,
            &[],
            &[],
            Some(FontStyleValue {
                weight: WEIGHT_NORMAL,
                width: WIDTH_NORMAL,
                slant: SLANT_ITALIC,
            }),
        );
        assert_eq!(cleared.unwrap().slant, SLANT_UPRIGHT);
    }
}
