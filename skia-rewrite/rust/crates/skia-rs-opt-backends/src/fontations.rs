//! Fontations typeface, scaler context, font scanner, variation, metrics, and COLR v1 paint math.
//!
//! Replaces logic from:
//! - `src/ports/SkTypeface_fontations.cpp`
//! - `src/ports/SkFontScanner_fontations.cpp`
//! - `src/ports/SkFontMgr_fontations_empty.cpp`

/// OpenType palette index denoting foreground text color (`0xFFFF`).
pub const FOREGROUND_COLOR_PALETTE_INDEX: u16 = 0xFFFF;

/// `SkMask::Format` integer values matching `src/core/SkMask.h`.
pub mod mask_format {
    pub const BW: u8 = 0;
    pub const A8: u8 = 1;
    pub const THREE_D: u8 = 2;
    pub const ARGB32: u8 = 3;
    pub const LCD16: u8 = 4;
}

/// `SkFontHinting` integer values matching `include/core/SkFontTypes.h`.
pub mod font_hinting {
    pub const NONE: u8 = 0;
    pub const SLIGHT: u8 = 1;
    pub const NORMAL: u8 = 2;
    pub const FULL: u8 = 3;
}

/// `SkScalerContext::Flags` bit constants used by Fontations.
pub mod scaler_flags {
    pub const EMBEDDED_BITMAP_TEXT: u16 = 1 << 7;
    pub const FORCE_AUTOHINTING: u16 = 1 << 10;
    pub const LCD_VERTICAL: u16 = 1 << 6;
    pub const GEN_A8_FROM_LCD: u16 = 1 << 11;
}

/// `SkFontMetrics::FontMetricsFlags` bit constants.
pub mod metrics_flags {
    pub const UNDERLINE_THICKNESS_VALID: u32 = 1 << 0;
    pub const UNDERLINE_POSITION_VALID: u32 = 1 << 1;
    pub const STRIKEOUT_THICKNESS_VALID: u32 = 1 << 2;
    pub const STRIKEOUT_POSITION_VALID: u32 = 1 << 3;
    pub const BOUNDS_INVALID: u32 = 1 << 4;
}

/// Converts a Fontations `Transform` (`xx, xy, yx, yy, dx, dy`) into a row-major `SkMatrix`
/// (`[f32; 9]`) with Skia's Y-down inversion.
pub const fn fontations_transform_to_skmatrix(
    xx: f32,
    xy: f32,
    yx: f32,
    yy: f32,
    dx: f32,
    dy: f32,
) -> [f32; 9] {
    [xx, -xy, dx, -yx, yy, -dy, 0.0, 0.0, 1.0]
}

/// Mirrors FreeType's `FT_Match_Size`: use a monochrome bitmap strike only at its native
/// (rounded) ppem, otherwise prefer the outline.
pub fn embedded_bitmap_strike_close_enough(strike_ppem: f32, requested_ppem: f32) -> bool {
    if strike_ppem <= 0.0 || requested_ppem <= 0.0 {
        return true;
    }
    strike_ppem.round() == requested_ppem.round()
}

/// Determines whether an embedded bitmap glyph should be used over an outline.
pub fn should_use_bitmap_glyph(
    has_outline_glyph: bool,
    has_alpha_mask: bool,
    has_png: bool,
    embedded_bitmap_enabled: bool,
    strike_ppem_y: f32,
    requested_scale_y: f32,
) -> bool {
    if has_outline_glyph && has_alpha_mask && !embedded_bitmap_enabled {
        return false;
    }
    if has_outline_glyph && !has_alpha_mask && !has_png {
        return false;
    }
    if has_outline_glyph
        && has_alpha_mask
        && !embedded_bitmap_strike_close_enough(strike_ppem_y, requested_scale_y)
    {
        return false;
    }
    true
}

/// Returns true if a scaler rec matrix is axis-aligned (no pre-skew, diagonal or anti-diagonal).
pub fn is_axis_aligned(pre_skew_x: f32, post2x2: [[f32; 2]; 2]) -> bool {
    pre_skew_x == 0.0
        && ((post2x2[0][1] == 0.0 && post2x2[1][0] == 0.0)
            || (post2x2[0][0] == 0.0 && post2x2[1][1] == 0.0))
}

/// Applies `SkTypeface_Fontations::onFilterRec` policy:
/// returns `(filtered_hinting, should_clear_gen_a8_from_lcd)`.
pub fn filter_scaler_rec_hinting(
    hinting: u8,
    mask_format: u8,
    pre_skew_x: f32,
    post2x2: [[f32; 2]; 2],
) -> u8 {
    let mut h = hinting;
    if h == font_hinting::FULL && mask_format != mask_format::LCD16 {
        h = font_hinting::NORMAL;
    }
    if !is_axis_aligned(pre_skew_x, post2x2) {
        h = font_hinting::NONE;
    }
    h
}

/// Outline format matching `fontations_ffi::OutlineFormat`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum OutlineFormatKind {
    NoOutlines = 0,
    Glyf = 1,
    Cff = 2,
    Cff2 = 3,
}

/// AutoHinting control matching `fontations_ffi::AutoHintingControl`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum AutoHintingControlKind {
    ForceOff = 0,
    Fallback = 1,
    ForceForGlyf = 2,
    ForceForGlyfAndCff = 3,
}

/// Hinting instance kind to instantiate in `SkFontationsScalerContext`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum HintingInstanceKind {
    None = 0,
    Mono = 1,
    Full = 2,
}

/// Complete resolved hinting & linear-metrics configuration for `SkFontationsScalerContext`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HintingPlan {
    pub instance_kind: HintingInstanceKind,
    pub do_light_hinting: bool,
    pub do_lcd_antialiasing: bool,
    pub lcd_orientation_vertical: bool,
    pub auto_hinting_control: AutoHintingControlKind,
    pub do_linear_metrics: bool,
}

/// Computes the hinting configuration for `SkFontationsScalerContext`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_hinting_plan(
    initial_linear_metrics: bool,
    force_autohinting: bool,
    is_android_framework: bool,
    outline_format: OutlineFormatKind,
    hinting_reliant: bool,
    mask_format: u8,
    hinting: u8,
    lcd_vertical: bool,
) -> HintingPlan {
    let mut do_linear_metrics = initial_linear_metrics;
    let mut auto_hinting_control = if force_autohinting {
        AutoHintingControlKind::ForceForGlyfAndCff
    } else {
        AutoHintingControlKind::Fallback
    };

    if !do_linear_metrics && !force_autohinting {
        do_linear_metrics = matches!(
            outline_format,
            OutlineFormatKind::Cff | OutlineFormatKind::Cff2
        );
    }

    if is_android_framework && !force_autohinting {
        auto_hinting_control = AutoHintingControlKind::ForceOff;
    }

    if hinting_reliant {
        return HintingPlan {
            instance_kind: HintingInstanceKind::Mono,
            do_light_hinting: false,
            do_lcd_antialiasing: false,
            lcd_orientation_vertical: false,
            auto_hinting_control,
            do_linear_metrics: false,
        };
    }

    if mask_format == mask_format::BW {
        return if hinting == font_hinting::NONE {
            HintingPlan {
                instance_kind: HintingInstanceKind::None,
                do_light_hinting: false,
                do_lcd_antialiasing: false,
                lcd_orientation_vertical: false,
                auto_hinting_control,
                do_linear_metrics: true,
            }
        } else {
            HintingPlan {
                instance_kind: HintingInstanceKind::Mono,
                do_light_hinting: false,
                do_lcd_antialiasing: false,
                lcd_orientation_vertical: false,
                auto_hinting_control,
                do_linear_metrics: false,
            }
        };
    }

    match hinting {
        font_hinting::NONE => HintingPlan {
            instance_kind: HintingInstanceKind::None,
            do_light_hinting: false,
            do_lcd_antialiasing: false,
            lcd_orientation_vertical: false,
            auto_hinting_control,
            do_linear_metrics: true,
        },
        font_hinting::SLIGHT => {
            if !matches!(
                auto_hinting_control,
                AutoHintingControlKind::ForceForGlyfAndCff | AutoHintingControlKind::ForceOff
            ) {
                auto_hinting_control = AutoHintingControlKind::ForceForGlyf;
            }
            HintingPlan {
                instance_kind: HintingInstanceKind::Full,
                do_light_hinting: true,
                do_lcd_antialiasing: false,
                lcd_orientation_vertical: false,
                auto_hinting_control,
                do_linear_metrics: true,
            }
        }
        font_hinting::NORMAL => HintingPlan {
            instance_kind: HintingInstanceKind::Full,
            do_light_hinting: false,
            do_lcd_antialiasing: false,
            lcd_orientation_vertical: false,
            auto_hinting_control,
            do_linear_metrics,
        },
        _ => HintingPlan {
            instance_kind: HintingInstanceKind::Full,
            do_light_hinting: false,
            do_lcd_antialiasing: mask_format == mask_format::LCD16,
            lcd_orientation_vertical: lcd_vertical,
            auto_hinting_control,
            do_linear_metrics,
        },
    }
}

/// Applies the FreeType-matching hinted advance rounding and space-glyph workaround.
pub fn resolve_glyph_advance(
    unhinted_advance: f32,
    has_adjusted_advance: bool,
    adjusted_advance: f32,
) -> f32 {
    if has_adjusted_advance {
        let hinted_advance = adjusted_advance.round();
        if hinted_advance != unhinted_advance && hinted_advance != 0.0 {
            return hinted_advance;
        }
    }
    unhinted_advance
}

/// Row-major 3x3 matrix multiplication `a * b`.
fn mat3_mul(a: [f32; 9], b: [f32; 9]) -> [f32; 9] {
    let mut out = [0.0f32; 9];
    for r in 0..3 {
        for c in 0..3 {
            out[r * 3 + c] =
                a[r * 3] * b[c] + a[r * 3 + 1] * b[3 + c] + a[r * 3 + 2] * b[6 + c];
        }
    }
    out
}

/// Computes the exact bitmap glyph placement matrix matching `generateMetrics` in
/// `SkTypeface_fontations.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn compute_bitmap_glyph_matrix(
    remaining_matrix: [f32; 9],
    scale_y: f32,
    upem: u16,
    ppem_y: f32,
    bearing_x: f32,
    bearing_y: f32,
    inner_bearing_x: f32,
    inner_bearing_y: f32,
    placement_origin_bottom_left: bool,
    bounds_height: f32,
    is_subpixel: bool,
    sub_x: f32,
    sub_y: f32,
) -> [f32; 9] {
    let image_to_size = scale_y / ppem_y;
    let font_units_to_size = scale_y / (upem as f32);
    let height_adj = if placement_origin_bottom_left {
        bounds_height
    } else {
        0.0
    };

    let t1 = [
        1.0,
        0.0,
        bearing_x * font_units_to_size,
        0.0,
        1.0,
        -bearing_y * font_units_to_size,
        0.0,
        0.0,
        1.0,
    ];
    let s = [image_to_size, 0.0, 0.0, 0.0, image_to_size, 0.0, 0.0, 0.0, 1.0];
    let t2 = [
        1.0,
        0.0,
        inner_bearing_x,
        0.0,
        1.0,
        -inner_bearing_y - height_adj,
        0.0,
        0.0,
        1.0,
    ];

    let mut m = mat3_mul(remaining_matrix, t1);
    m = mat3_mul(m, s);
    m = mat3_mul(m, t2);
    if is_subpixel {
        let post = [1.0, 0.0, sub_x, 0.0, 1.0, sub_y, 0.0, 0.0, 1.0];
        m = mat3_mul(post, m);
    }
    m
}

/// Raw Fontations font metrics prior to Skia sign-flipping and flag synthesis.
#[derive(Debug, Clone, Copy, Default)]
pub struct RawFontationsMetrics {
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
    pub avg_char_width: f32,
    pub max_char_width: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub x_height: f32,
    pub cap_height: f32,
    pub underline_position: f32,
    pub underline_thickness: f32,
    pub strikeout_position: f32,
    pub strikeout_thickness: f32,
}

/// Converted Skia `SkFontMetrics` fields.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ConvertedFontMetrics {
    pub flags: u32,
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
    pub avg_char_width: f32,
    pub max_char_width: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub x_height: f32,
    pub cap_height: f32,
    pub underline_thickness: f32,
    pub underline_position: f32,
    pub strikeout_thickness: f32,
    pub strikeout_position: f32,
}

/// Converts raw Fontations metrics to `SkFontMetrics` including Y-flip, cap/x-height synthesis,
/// `fvar` bounds invalidation, and NaN -> 0 + validity bit handling.
pub fn convert_font_metrics(
    m: &RawFontationsMetrics,
    has_fvar: bool,
    h_contour_height: Option<f32>,
    x_contour_height: Option<f32>,
) -> ConvertedFontMetrics {
    let mut out = ConvertedFontMetrics {
        flags: if has_fvar {
            metrics_flags::BOUNDS_INVALID
        } else {
            0
        },
        top: -m.top,
        ascent: -m.ascent,
        descent: -m.descent,
        bottom: -m.bottom,
        leading: m.leading,
        avg_char_width: m.avg_char_width,
        max_char_width: m.max_char_width,
        x_min: m.x_min,
        x_max: m.x_max,
        x_height: -m.x_height,
        cap_height: -m.cap_height,
        underline_thickness: 0.0,
        underline_position: 0.0,
        strikeout_thickness: 0.0,
        strikeout_position: 0.0,
    };

    if out.cap_height == 0.0 {
        out.cap_height = h_contour_height.unwrap_or(m.ascent);
    }
    if out.x_height == 0.0 {
        out.x_height = x_contour_height.unwrap_or(m.ascent);
    }

    let mut set_metric = |dst: &mut f32, src: f32, flag: u32| {
        if src.is_nan() {
            *dst = 0.0;
        } else {
            *dst = src;
            out.flags |= flag;
        }
    };

    set_metric(
        &mut out.underline_position,
        -m.underline_position,
        metrics_flags::UNDERLINE_POSITION_VALID,
    );
    set_metric(
        &mut out.underline_thickness,
        m.underline_thickness,
        metrics_flags::UNDERLINE_THICKNESS_VALID,
    );
    set_metric(
        &mut out.strikeout_position,
        -m.strikeout_position,
        metrics_flags::STRIKEOUT_POSITION_VALID,
    );
    set_metric(
        &mut out.strikeout_thickness,
        m.strikeout_thickness,
        metrics_flags::STRIKEOUT_THICKNESS_VALID,
    );

    out
}

/// Computes `SkAdvancedTypefaceMetrics` flags, font type, and style bits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdvancedMetricsBits {
    pub flags: u8,
    /// `0=Type1, 1=Type1CID, 2=CFF, 3=TrueType, 4=Other`.
    pub font_type: u8,
    pub style: u8,
}

#[allow(clippy::too_many_arguments)]
pub const fn compute_advanced_metrics_bits(
    is_embeddable: bool,
    is_subsettable: bool,
    has_fvar: bool,
    outline_format: OutlineFormatKind,
    is_fixed_pitch: bool,
    is_italic: bool,
    is_serif: bool,
    is_script: bool,
) -> AdvancedMetricsBits {
    // SkAdvancedTypefaceMetrics::FontFlags
    let mut flags = 0u8;
    if has_fvar {
        flags |= 1 << 0; // kVariable_FontFlag
    }
    if !is_embeddable {
        flags |= 1 << 1; // kNotEmbeddable_FontFlag
    }
    if !is_subsettable {
        flags |= 1 << 2; // kNotSubsettable_FontFlag
    }

    let font_type = match outline_format {
        OutlineFormatKind::Glyf => 3, // kTrueType_Font
        OutlineFormatKind::Cff => 2,  // kCFF_Font
        _ => 4,                       // kOther_Font
    };

    // SkAdvancedTypefaceMetrics::StyleFlags
    let mut style = 0u8;
    if is_fixed_pitch {
        style |= 1 << 0; // kFixedPitch_Style
    }
    if is_serif {
        style |= 1 << 1; // kSerif_Style
    } else if is_script {
        style |= 1 << 3; // kScript_Style
    }
    if is_italic {
        style |= 1 << 6; // kItalic_Style
    }

    AdvancedMetricsBits {
        flags,
        font_type,
        style,
    }
}

/// Variation design coordinate `(axis_tag, value)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DesignCoordinate {
    pub axis: u32,
    pub value: f32,
}

/// Overrides coordinates in `base` with matching axes from `overrides` (used by `onMakeClone`).
pub fn fuse_variation_coordinates(
    base: &mut [DesignCoordinate],
    overrides: &[DesignCoordinate],
) {
    for b in base.iter_mut() {
        for o in overrides {
            if b.axis == o.axis {
                b.value = o.value;
            }
        }
    }
}

/// Scanner helper: normalizes `num_fonts` (`0 -> 1`).
pub const fn scanner_num_faces(raw_num_fonts: u32) -> i32 {
    if raw_num_fonts == 0 {
        1
    } else {
        raw_num_fonts as i32
    }
}

/// Scanner helper: combines `face_index` and `instance_index` into Fontations TTC index.
pub const fn scanner_shifted_index(face_index: i32, instance_index: i32) -> u32 {
    (face_index as u32).wrapping_add((instance_index as u32) << 16)
}

// ============================================================================
// COLR v1 color & gradient math
// ============================================================================

/// Maps OpenType COLR v1 composite mode (`0..=27`) to `SkBlendMode` (`0..=27`, default `kDst=2`).
pub const fn colr_to_sk_blend_mode(composite_mode: u16) -> u8 {
    if composite_mode <= 27 {
        composite_mode as u8
    } else {
        2 // SkBlendMode::kDst
    }
}

/// Maps COLR extend mode (`1=Repeat, 2=Mirror, _=Clamp`) to `SkTileMode` (`0=Clamp, 1=Repeat, 2=Mirror`).
pub const fn colr_to_sk_tile_mode(extend_mode: u8) -> u8 {
    match extend_mode {
        1 => 1, // kRepeat
        2 => 2, // kMirror
        _ => 0, // kClamp
    }
}

/// Resolves a COLR palette index and alpha multiplier into an `SkColor4f` (`[r, g, b, a]`).
/// `palette` entries are `SkColor` (`0xAARRGGBB`).
pub fn resolve_palette_color(
    palette: &[u32],
    foreground_color: u32,
    palette_index: u16,
    alpha: f32,
) -> [f32; 4] {
    let argb = if palette_index == FOREGROUND_COLOR_PALETTE_INDEX {
        foreground_color
    } else if (palette_index as usize) >= palette.len() {
        0xFFFF_00FF // SK_ColorMAGENTA
    } else {
        palette[palette_index as usize]
    };
    let a = (((argb >> 24) & 0xFF) as f32 / 255.0) * alpha;
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}

/// Linearly interpolates two `SkColor4f` values with clamping for `t < 0` or `t > 1`.
pub fn lerp_color4f(c0: [f32; 4], c1: [f32; 4], t: f32) -> [f32; 4] {
    if t < 0.0 {
        return c0;
    }
    if t > 1.0 {
        return c1;
    }
    [
        c0[0] + (c1[0] - c0[0]) * t,
        c0[1] + (c1[1] - c0[1]) * t,
        c0[2] + (c1[2] - c0[2]) * t,
        c0[3] + (c1[3] - c0[3]) * t,
    ]
}

fn truncate_to_stop_interpolating(
    zero_radius_stop: f32,
    colors: &mut Vec<[f32; 4]>,
    stops: &mut Vec<f32>,
    truncate_start: bool,
) {
    if stops.len() <= 1
        || zero_radius_stop < stops[0]
        || stops[stops.len() - 1] < zero_radius_stop
    {
        return;
    }
    let after_index = if truncate_start {
        stops.partition_point(|&s| s < zero_radius_stop)
    } else {
        stops.partition_point(|&s| s <= zero_radius_stop)
    };
    if after_index == 0 || after_index >= stops.len() {
        return;
    }
    let t = (zero_radius_stop - stops[after_index - 1])
        / (stops[after_index] - stops[after_index - 1]);
    let lerp_color = lerp_color4f(colors[after_index - 1], colors[after_index], t);
    if truncate_start {
        stops.drain(..after_index);
        colors.drain(..after_index);
        stops.insert(0, 0.0);
        colors.insert(0, lerp_color);
    } else {
        stops.truncate(after_index);
        colors.truncate(after_index);
        stops.push(1.0);
        colors.push(lerp_color);
    }
}

/// Result of preparing a COLR v1 radial gradient (handles negative radii per colr-gradients-spec #367).
#[derive(Debug, Clone, PartialEq)]
pub struct PreparedRadialGradient {
    /// If true, draw transparent and skip shader creation.
    pub transparent_noop: bool,
    pub start: [f32; 2],
    pub start_radius: f32,
    pub end: [f32; 2],
    pub end_radius: f32,
    pub stops: Vec<f32>,
    pub colors: Vec<[f32; 4]>,
}

/// Adjusts radial gradient geometry and stops when either radius is negative,
/// matching `ColorPainter::configure_radial_paint`.
pub fn prepare_radial_gradient(
    mut start: [f32; 2],
    mut start_radius: f32,
    mut end: [f32; 2],
    mut end_radius: f32,
    tile_mode: u8,
    mut stops: Vec<f32>,
    mut colors: Vec<[f32; 4]>,
) -> PreparedRadialGradient {
    if start_radius < 0.0 || end_radius < 0.0 {
        if start_radius == end_radius && start_radius < 0.0 {
            return PreparedRadialGradient {
                transparent_noop: true,
                start,
                start_radius,
                end,
                end_radius,
                stops,
                colors,
            };
        }
        if tile_mode == 0 {
            // kClamp
            let start_to_end = [end[0] - start[0], end[1] - start[1]];
            let radius_diff = end_radius - start_radius;
            let mut zero_radius_stop = 0.0f32;
            let mut truncate_start = true;
            if start_radius < 0.0 {
                truncate_start = true;
                zero_radius_stop = -start_radius / (end_radius - start_radius);
                start_radius = 0.0;
                start = [
                    start[0] + (end[0] - start[0]) * zero_radius_stop,
                    start[1] + (end[1] - start[1]) * zero_radius_stop,
                ];
            }
            if end_radius < 0.0 {
                truncate_start = false;
                zero_radius_stop = -start_radius / (end_radius - start_radius);
                end_radius = 0.0;
                let s = 1.0 - zero_radius_stop;
                end = [
                    end[0] - (end[0] - start[0]) * s,
                    end[1] - (end[1] - start[1]) * s,
                ];
            }
            if !(start_radius == 0.0 && end_radius == 0.0) {
                truncate_to_stop_interpolating(
                    zero_radius_stop,
                    &mut colors,
                    &mut stops,
                    truncate_start,
                );
            } else if radius_diff > 0.0 {
                end = [start[0] + start_to_end[0], start[1] + start_to_end[1]];
                end_radius = radius_diff;
                if colors.len() > 1 {
                    let last_c = *colors.last().unwrap();
                    let last_s = *stops.last().unwrap();
                    colors = vec![last_c];
                    stops = vec![last_s];
                }
            } else {
                start = [start[0] - start_to_end[0], start[1] - start_to_end[1]];
                start_radius = -radius_diff;
                colors.truncate(1);
                stops.truncate(1);
            }
        } else {
            // kRepeat or kMirror
            let start_to_end = [end[0] - start[0], end[1] - start[1]];
            let radius_diff = end_radius - start_radius;
            let factor_zero = start_radius / (start_radius - end_radius);
            let in_range = (0.0..=1.0).contains(&factor_zero);
            let direction = if in_range && radius_diff < 0.0 {
                -1.0f32
            } else {
                1.0f32
            };
            let v = factor_zero * direction;
            let mut rounded = if v > 0.0 {
                v.ceil() as i32
            } else {
                (v.floor() as i32) - 1
            };
            if tile_mode == 2 && rounded % 2 != 0 {
                rounded += if rounded < 0 { -1 } else { 1 };
            }
            let proj = rounded as f32;
            start_radius += proj * radius_diff;
            end_radius += proj * radius_diff;
            start = [
                start[0] + start_to_end[0] * proj,
                start[1] + start_to_end[1] * proj,
            ];
            end = [
                end[0] + start_to_end[0] * proj,
                end[1] + start_to_end[1] * proj,
            ];
        }
    }

    PreparedRadialGradient {
        transparent_noop: false,
        start,
        start_radius,
        end,
        end_radius,
        stops,
        colors,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hinting_filter_and_plan() {
        // Full non-LCD downgrades to Normal
        assert_eq!(
            filter_scaler_rec_hinting(
                font_hinting::FULL,
                mask_format::A8,
                0.0,
                [[1.0, 0.0], [0.0, 1.0]]
            ),
            font_hinting::NORMAL
        );
        // Rotated disables hinting
        assert_eq!(
            filter_scaler_rec_hinting(
                font_hinting::NORMAL,
                mask_format::A8,
                0.0,
                [[0.7, -0.7], [0.7, 0.7]]
            ),
            font_hinting::NONE
        );

        let plan = resolve_hinting_plan(
            false,
            false,
            false,
            OutlineFormatKind::Cff,
            false,
            mask_format::A8,
            font_hinting::NORMAL,
            false,
        );
        assert!(plan.do_linear_metrics);
        assert_eq!(plan.instance_kind, HintingInstanceKind::Full);

        let reliant = resolve_hinting_plan(
            true,
            false,
            false,
            OutlineFormatKind::Glyf,
            true,
            mask_format::A8,
            font_hinting::NONE,
            false,
        );
        assert_eq!(reliant.instance_kind, HintingInstanceKind::Mono);
        assert!(!reliant.do_linear_metrics);
    }

    #[test]
    fn metrics_and_variation_fusion() {
        let raw = RawFontationsMetrics {
            top: 900.0,
            ascent: 800.0,
            descent: -200.0,
            bottom: -300.0,
            cap_height: 0.0,
            x_height: 0.0,
            underline_position: -100.0,
            underline_thickness: f32::NAN,
            strikeout_position: 300.0,
            strikeout_thickness: 50.0,
            ..Default::default()
        };
        let conv = convert_font_metrics(&raw, true, Some(700.0), None);
        assert_eq!(conv.ascent, -800.0);
        assert_eq!(conv.descent, 200.0);
        assert_eq!(conv.cap_height, 700.0);
        assert_eq!(conv.x_height, 800.0);
        assert_ne!(conv.flags & metrics_flags::BOUNDS_INVALID, 0);
        assert_ne!(conv.flags & metrics_flags::UNDERLINE_POSITION_VALID, 0);
        assert_eq!(conv.flags & metrics_flags::UNDERLINE_THICKNESS_VALID, 0);
        assert_eq!(conv.underline_thickness, 0.0);

        let mut base = [
            DesignCoordinate {
                axis: 0x7767_6874,
                value: 400.0,
            },
            DesignCoordinate {
                axis: 0x7764_7468,
                value: 100.0,
            },
        ];
        fuse_variation_coordinates(
            &mut base,
            &[DesignCoordinate {
                axis: 0x7767_6874,
                value: 700.0,
            }],
        );
        assert_eq!(base[0].value, 700.0);
        assert_eq!(base[1].value, 100.0);
    }

    #[test]
    fn colr_palette_and_negative_radial_gradient() {
        let pal = [0xFF11_2233u32];
        let fg = resolve_palette_color(&pal, 0xFF00_FF00, FOREGROUND_COLOR_PALETTE_INDEX, 0.5);
        assert!((fg[1] - 1.0).abs() < 1e-6 && (fg[3] - 0.5).abs() < 1e-6);
        let oob = resolve_palette_color(&pal, 0xFF00_0000, 9, 1.0);
        assert_eq!(oob, [1.0, 0.0, 1.0, 1.0]);

        let noop = prepare_radial_gradient(
            [0.0, 0.0],
            -5.0,
            [10.0, 0.0],
            -5.0,
            0,
            vec![0.0, 1.0],
            vec![[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]],
        );
        assert!(noop.transparent_noop);

        let clamped = prepare_radial_gradient(
            [0.0, 0.0],
            -10.0,
            [20.0, 0.0],
            10.0,
            0,
            vec![0.0, 1.0],
            vec![[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]],
        );
        assert!(!clamped.transparent_noop);
        assert_eq!(clamped.start_radius, 0.0);
        assert!((clamped.start[0] - 10.0).abs() < 1e-5);
        assert!((clamped.colors[0][0] - 0.5).abs() < 1e-5);
        assert!((clamped.colors[0][2] - 0.5).abs() < 1e-5);

        let repeated = prepare_radial_gradient(
            [0.0, 0.0],
            -10.0,
            [10.0, 0.0],
            10.0,
            1,
            vec![0.0, 1.0],
            vec![[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]],
        );
        assert!(repeated.start_radius >= 0.0 && repeated.end_radius >= 0.0);
    }

    #[test]
    fn embedded_bitmap_and_scanner_helpers() {
        assert!(embedded_bitmap_strike_close_enough(16.0, 16.4));
        assert!(!embedded_bitmap_strike_close_enough(16.0, 20.0));
        assert!(!should_use_bitmap_glyph(true, true, false, false, 16.0, 16.0));
        assert!(should_use_bitmap_glyph(false, true, false, false, 16.0, 24.0));
        assert_eq!(scanner_num_faces(0), 1);
        assert_eq!(scanner_num_faces(3), 3);
        assert_eq!(scanner_shifted_index(2, 5), (5 << 16) + 2);
        assert_eq!(colr_to_sk_blend_mode(3), 3);
        assert_eq!(colr_to_sk_blend_mode(99), 2);
        assert_eq!(colr_to_sk_tile_mode(0), 0);
        assert_eq!(colr_to_sk_tile_mode(1), 1);
        assert_eq!(colr_to_sk_tile_mode(2), 2);
    }

    #[test]
    fn bitmap_glyph_matrix_and_advanced_bits() {
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let m = compute_bitmap_glyph_matrix(
            id, 32.0, 1000, 16.0, 100.0, 200.0, 2.0, 3.0, true, 10.0, true, 0.25, 0.5,
        );
        // Scale factor is 32/16 = 2.0
        assert!((m[0] - 2.0).abs() < 1e-5);
        assert!((m[4] - 2.0).abs() < 1e-5);
        // X translation: 100*(32/1000) + 2*2 + 0.25 = 3.2 + 4.0 + 0.25 = 7.45
        assert!((m[2] - 7.45).abs() < 1e-4);

        let bits = compute_advanced_metrics_bits(
            false,
            false,
            true,
            OutlineFormatKind::Glyf,
            true,
            true,
            false,
            true,
        );
        assert_eq!(bits.flags, 0b111);
        assert_eq!(bits.font_type, 3);
        assert_eq!(bits.style, (1 << 0) | (1 << 3) | (1 << 6));

        // Space glyph workaround: hinted_advance == 0 falls back to unhinted_advance
        assert_eq!(resolve_glyph_advance(5.25, true, 0.0), 5.25);
        assert_eq!(resolve_glyph_advance(5.25, true, 5.8), 6.0);
    }
}
