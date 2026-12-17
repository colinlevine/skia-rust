#![forbid(unsafe_code)]

//! FreeType load-flag selection, `SkScalerContextRec` filtering, bitmap strike
//! selection, matrix conversion, embolden strength, subpixel/LCD bounds updates,
//! and outline/LCD clipping plans matching `SkFontHost_FreeType.cpp` and
//! `SkFontHost_FreeType_common.cpp`.

use crate::fixed::{
    fdot6_to_scalar, fits_in_i32, ft_fixed_to_scalar, ft_mul_fix, ft_pos_fdot6_to_scalar,
    scalar_to_fdot6, scalar_to_fixed, SK_FDOT6_ONE, SK_FIXED_1,
};
use skia_rs_geometry::{IRect, Matrix, Rect};

// ============================================================================
// Skia enum / flag constants (matching SkMask.h, SkFontTypes.h, SkScalerContext.h)
// ============================================================================

pub const SK_MASK_FORMAT_BW: u8 = 0;
pub const SK_MASK_FORMAT_A8: u8 = 1;
pub const SK_MASK_FORMAT_3D: u8 = 2;
pub const SK_MASK_FORMAT_ARGB32: u8 = 3;
pub const SK_MASK_FORMAT_LCD16: u8 = 4;
pub const SK_MASK_FORMAT_SDF: u8 = 5;

pub const SK_FONT_HINTING_NONE: u8 = 0;
pub const SK_FONT_HINTING_SLIGHT: u8 = 1;
pub const SK_FONT_HINTING_NORMAL: u8 = 2;
pub const SK_FONT_HINTING_FULL: u8 = 3;

pub const SK_SCALER_FLAG_FRAME_AND_FILL: u16 = 0x0001;
pub const SK_SCALER_FLAG_EMBEDDED_BITMAP_TEXT: u16 = 0x0004;
pub const SK_SCALER_FLAG_EMBOLDEN: u16 = 0x0008;
pub const SK_SCALER_FLAG_SUBPIXEL_POSITIONING: u16 = 0x0010;
pub const SK_SCALER_FLAG_FORCE_AUTOHINTING: u16 = 0x0020;
pub const SK_SCALER_FLAG_LCD_VERTICAL: u16 = 0x0200;
pub const SK_SCALER_FLAG_LCD_BGR_ORDER: u16 = 0x0400;
pub const SK_SCALER_FLAG_LINEAR_METRICS: u16 = 0x1000;

pub const SCALER_CONTEXT_BITS_COLR_V0: u16 = 1;
pub const SCALER_CONTEXT_BITS_COLR_V1: u16 = 2;
pub const SCALER_CONTEXT_BITS_SVG: u16 = 3;

// ============================================================================
// FreeType constants (matching freetype.h, ftimage.h)
// ============================================================================

pub const FT_RENDER_MODE_NORMAL: u32 = 0;
pub const FT_RENDER_MODE_LIGHT: u32 = 1;
pub const FT_RENDER_MODE_MONO: u32 = 2;
pub const FT_RENDER_MODE_LCD: u32 = 3;
pub const FT_RENDER_MODE_LCD_V: u32 = 4;

pub const FT_LOAD_DEFAULT: u32 = 0x0;
pub const FT_LOAD_NO_SCALE: u32 = 1 << 0;
pub const FT_LOAD_NO_HINTING: u32 = 1 << 1;
pub const FT_LOAD_RENDER: u32 = 1 << 2;
pub const FT_LOAD_NO_BITMAP: u32 = 1 << 3;
pub const FT_LOAD_VERTICAL_LAYOUT: u32 = 1 << 4;
pub const FT_LOAD_FORCE_AUTOHINT: u32 = 1 << 5;
pub const FT_LOAD_IGNORE_GLOBAL_ADVANCE_WIDTH: u32 = 1 << 9;
pub const FT_LOAD_IGNORE_TRANSFORM: u32 = 1 << 11;
pub const FT_LOAD_NO_AUTOHINT: u32 = 1 << 15;
pub const FT_LOAD_COLOR: u32 = 1 << 20;
pub const FT_LOAD_BITMAP_METRICS_ONLY: u32 = 1 << 22;

pub const FT_LOAD_TARGET_NORMAL: u32 = (FT_RENDER_MODE_NORMAL & 15) << 16;
pub const FT_LOAD_TARGET_LIGHT: u32 = (FT_RENDER_MODE_LIGHT & 15) << 16;
pub const FT_LOAD_TARGET_MONO: u32 = (FT_RENDER_MODE_MONO & 15) << 16;
pub const FT_LOAD_TARGET_LCD: u32 = (FT_RENDER_MODE_LCD & 15) << 16;
pub const FT_LOAD_TARGET_LCD_V: u32 = (FT_RENDER_MODE_LCD_V & 15) << 16;

pub const FT_FACE_FLAG_SCALABLE: i64 = 1 << 0;
pub const FT_FACE_FLAG_FIXED_SIZES: i64 = 1 << 1;
pub const FT_FACE_FLAG_FIXED_WIDTH: i64 = 1 << 2;
pub const FT_FACE_FLAG_KERNING: i64 = 1 << 6;
pub const FT_FACE_FLAG_MULTIPLE_MASTERS: i64 = 1 << 8;
pub const FT_FACE_FLAG_GLYPH_NAMES: i64 = 1 << 9;
pub const FT_FACE_FLAG_SVG: i64 = 1 << 16;

pub const FT_STYLE_FLAG_ITALIC: i64 = 1 << 0;
pub const FT_STYLE_FLAG_BOLD: i64 = 1 << 1;

pub const FT_OUTLINE_HIGH_PRECISION: i32 = 0x100;

pub const FT_PIXEL_MODE_NONE: u8 = 0;
pub const FT_PIXEL_MODE_MONO: u8 = 1;
pub const FT_PIXEL_MODE_GRAY: u8 = 2;
pub const FT_PIXEL_MODE_GRAY2: u8 = 3;
pub const FT_PIXEL_MODE_GRAY4: u8 = 4;
pub const FT_PIXEL_MODE_LCD: u8 = 5;
pub const FT_PIXEL_MODE_LCD_V: u8 = 6;
pub const FT_PIXEL_MODE_BGRA: u8 = 7;

pub const FT_GLYPH_FORMAT_BITMAP: u32 =
    ((b'b' as u32) << 24) | ((b'i' as u32) << 16) | ((b't' as u32) << 8) | (b's' as u32);
pub const FT_GLYPH_FORMAT_OUTLINE: u32 =
    ((b'o' as u32) << 24) | ((b'u' as u32) << 16) | ((b't' as u32) << 8) | (b'l' as u32);
pub const FT_GLYPH_FORMAT_SVG: u32 =
    ((b'S' as u32) << 24) | ((b'V' as u32) << 16) | ((b'G' as u32) << 8) | (b' ' as u32);

pub const FT_BITMAP_EMBOLDEN_STRENGTH: i64 = 1 << 6;

/// Maximum text size cap from `SkTypeface_FreeType::onFilterRec` (`SkIntToScalar(1 << 14)`).
pub const MAX_TEXT_SIZE_CAP: f32 = (1 << 14) as f32;

/// Maximum outline coordinate in 26.6 fixed point for monochrome high-precision rasterization
/// (`(1 << 22) - SK_FDot6One` = 4,194,240 = 65,535 px).
pub const MAX_OUTLINE_COORD_FDOT6: i64 = (1_i64 << 22) - (SK_FDOT6_ONE as i64);

/// Matches `isAxisAligned(const SkScalerContextRec& rec)`.
#[inline]
pub fn is_axis_aligned(pre_skew_x: f32, post_2x2: [[f32; 2]; 2]) -> bool {
    pre_skew_x == 0.0
        && ((post_2x2[0][1] == 0.0 && post_2x2[1][0] == 0.0)
            || (post_2x2[0][0] == 0.0 && post_2x2[1][1] == 0.0))
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FilteredRecResult {
    pub text_size: f32,
    pub hinting: u8,
    pub use_stroke_for_fake_bold: bool,
    pub ignore_pre_blend: bool,
}

/// Exact match for `SkTypeface_FreeType::onFilterRec`.
pub fn filter_scaler_rec(
    text_size: f32,
    pre_skew_x: f32,
    post_2x2: [[f32; 2]; 2],
    mask_format: u8,
    hinting: u8,
    apply_gamma_to_a8: bool,
    use_freetype_embolden: bool,
) -> FilteredRecResult {
    let is_lcd = mask_format == SK_MASK_FORMAT_LCD16;
    let clamped_size = if text_size > MAX_TEXT_SIZE_CAP {
        MAX_TEXT_SIZE_CAP
    } else {
        text_size
    };

    let mut h = hinting;
    if h == SK_FONT_HINTING_FULL && !is_lcd {
        h = SK_FONT_HINTING_NORMAL;
    }
    if !is_axis_aligned(pre_skew_x, post_2x2) {
        h = SK_FONT_HINTING_NONE;
    }

    let ignore_pre_blend = !apply_gamma_to_a8 && !is_lcd;

    FilteredRecResult {
        text_size: clamped_size,
        hinting: h,
        use_stroke_for_fake_bold: !use_freetype_embolden,
        ignore_pre_blend,
    }
}

/// Exact match for load-flag selection in `SkScalerContext_FreeType::SkScalerContext_FreeType`.
/// Returns `(load_flags, linear_metrics)`.
pub fn compute_load_glyph_flags(
    mask_format: u8,
    hinting: u8,
    flags: u16,
    is_vertical: bool,
    is_android_framework: bool,
) -> (u32, bool) {
    let lcd_is_vert = (flags & SK_SCALER_FLAG_LCD_VERTICAL) != 0;
    let mut linear_metrics = (flags & SK_SCALER_FLAG_LINEAR_METRICS) != 0;
    let mut load_flags = FT_LOAD_DEFAULT;

    if mask_format == SK_MASK_FORMAT_BW {
        load_flags = FT_LOAD_TARGET_MONO;
        if hinting == SK_FONT_HINTING_NONE {
            load_flags |= FT_LOAD_NO_HINTING;
            linear_metrics = true;
        }
    } else {
        match hinting {
            SK_FONT_HINTING_NONE => {
                load_flags = FT_LOAD_NO_HINTING;
                linear_metrics = true;
            }
            SK_FONT_HINTING_SLIGHT => {
                load_flags = FT_LOAD_TARGET_LIGHT;
                linear_metrics = true;
            }
            SK_FONT_HINTING_NORMAL => {
                load_flags = FT_LOAD_TARGET_NORMAL;
            }
            SK_FONT_HINTING_FULL => {
                load_flags = FT_LOAD_TARGET_NORMAL;
                if mask_format == SK_MASK_FORMAT_LCD16 {
                    if lcd_is_vert {
                        load_flags = FT_LOAD_TARGET_LCD_V;
                    } else {
                        load_flags = FT_LOAD_TARGET_LCD;
                    }
                }
            }
            _ => {}
        }
    }

    if (flags & SK_SCALER_FLAG_FORCE_AUTOHINTING) != 0 {
        load_flags |= FT_LOAD_FORCE_AUTOHINT;
    } else if is_android_framework {
        load_flags |= FT_LOAD_NO_AUTOHINT;
    }

    if (flags & SK_SCALER_FLAG_EMBEDDED_BITMAP_TEXT) == 0 {
        load_flags |= FT_LOAD_NO_BITMAP;
    }

    load_flags |= FT_LOAD_IGNORE_GLOBAL_ADVANCE_WIDTH;

    if is_vertical {
        load_flags |= FT_LOAD_VERTICAL_LAYOUT;
    }

    (load_flags, linear_metrics)
}

/// Exact match for `SkScalerContext_FreeType` char-size clamping (lines 1053-1062).
#[inline]
pub fn clamp_char_size_fdot6(scale_x: f32, scale_y: f32) -> (i32, i32) {
    let mut sx = scalar_to_fdot6(scale_x);
    let mut sy = scalar_to_fdot6(scale_y);
    if sx == 0 && scale_x > 0.0 {
        sx = 1;
    }
    if sy == 0 && scale_y > 0.0 {
        sy = 1;
    }
    (sx, sy)
}

/// Exact match for `chooseBitmapStrike(FT_Face, FT_F26Dot6 scaleY)`.
pub fn choose_bitmap_strike(available_y_ppems: &[i64], scale_y: i64) -> i32 {
    let requested_ppem = scale_y;
    let mut chosen_strike_index: i32 = -1;
    let mut chosen_ppem: i64 = 0;

    for (idx, &strike_ppem) in available_y_ppems.iter().enumerate() {
        if strike_ppem == requested_ppem {
            return idx as i32;
        } else if chosen_ppem < requested_ppem {
            if chosen_ppem < strike_ppem {
                chosen_ppem = strike_ppem;
                chosen_strike_index = idx as i32;
            }
        } else if requested_ppem < strike_ppem && strike_ppem < chosen_ppem {
            chosen_ppem = strike_ppem;
            chosen_strike_index = idx as i32;
        }
    }
    chosen_strike_index
}

/// 2x2 FreeType fixed-point matrix (`16.16`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct FtMatrix22 {
    pub xx: i32,
    pub xy: i32,
    pub yx: i32,
    pub yy: i32,
}

impl FtMatrix22 {
    pub const IDENTITY: Self = Self {
        xx: SK_FIXED_1,
        xy: 0,
        yx: 0,
        yy: SK_FIXED_1,
    };

    #[inline]
    pub fn is_identity(self) -> bool {
        self.xx == SK_FIXED_1 && self.xy == 0 && self.yx == 0 && self.yy == SK_FIXED_1
    }

    #[inline]
    pub fn det(self) -> i64 {
        (self.xx as i64) * (self.yy as i64) - (self.xy as i64) * (self.yx as i64)
    }
}

/// Exact match for `fMatrix22` construction & degeneracy check (lines 1129-1137).
pub fn matrix22_from_sk_matrix(
    scale_x: f32,
    skew_x: f32,
    skew_y: f32,
    scale_y: f32,
    compute_succeeded: bool,
) -> (FtMatrix22, bool) {
    let m = FtMatrix22 {
        xx: scalar_to_fixed(scale_x),
        xy: scalar_to_fixed(-skew_x),
        yx: scalar_to_fixed(-skew_y),
        yy: scalar_to_fixed(scale_y),
    };
    let degenerate = !compute_succeeded || m.det() == 0;
    (m, degenerate)
}

/// Adjusts `matrix22_scalar` for scalable fonts with `scale.x < 1 || scale.y < 1`.
pub fn adjust_small_scalable_matrix(
    matrix: &mut Matrix,
    scale_x: f32,
    scale_y: f32,
    units_per_em: u16,
    ft_x_scale: i64,
    ft_y_scale: i64,
) {
    if scale_x < 1.0 || scale_y < 1.0 {
        let upem = units_per_em as f32;
        let x_ppem = upem * ft_fixed_to_scalar(ft_x_scale) / 64.0_f32;
        let y_ppem = upem * ft_fixed_to_scalar(ft_y_scale) / 64.0_f32;
        matrix.pre_scale(scale_x / x_ppem, scale_y / y_ppem);
    }
}

/// Exact match for `SkScalerContext_FreeType::shouldSubpixelBitmap`.
#[inline]
pub fn should_subpixel_bitmap(
    is_bitmap_format: bool,
    is_subpixel: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    is_scalable: bool,
    matrix_is_identity: bool,
) -> bool {
    let mechanism = is_bitmap_format && is_subpixel && (sub_x_fixed != 0 || sub_y_fixed != 0);
    let policy = !is_scalable || !matrix_is_identity;
    mechanism && policy
}

/// Exact match for `SkScalerContext_FreeType::emboldenIfNeeded` outline strength.
#[inline]
pub fn compute_outline_embolden_strength(units_per_em: u16, y_scale: i64, divisor: i64) -> i64 {
    ft_mul_fix(units_per_em as i64, y_scale) / divisor
}

/// Exact match for `SkScalerContext_FreeType::getBoundsOfCurrentOutlineGlyph`.
pub fn compute_outline_glyph_bounds(x_min: i64, y_min: i64, x_max: i64, y_max: i64) -> Option<Rect> {
    if !fits_in_i32(x_min) || !fits_in_i32(x_max) || !fits_in_i32(y_min) || !fits_in_i32(y_max) {
        return None;
    }
    if x_min >= x_max || y_min >= y_max {
        return None;
    }
    Some(Rect {
        left: fdot6_to_scalar(x_min as i32),
        top: -fdot6_to_scalar(y_max as i32),
        right: fdot6_to_scalar(x_max as i32),
        bottom: -fdot6_to_scalar(y_min as i32),
    })
}

/// Exact match for `SkScalerContext_FreeType::updateGlyphBoundsIfSubpixel`.
#[inline]
pub fn update_bounds_for_subpixel(
    bounds: &mut Rect,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    subpixel: bool,
) {
    if subpixel && !bounds.is_empty() {
        let dx = crate::fixed::fixed_to_scalar(sub_x_fixed);
        let dy = crate::fixed::fixed_to_scalar(sub_y_fixed);
        bounds.left += dx;
        bounds.right += dx;
        bounds.top += dy;
        bounds.bottom += dy;
    }
}

/// Exact match for `SkScalerContext_FreeType::updateGlyphBoundsIfLCD`.
#[inline]
pub fn update_bounds_for_lcd(bounds: &mut Rect, mask_format: u8, lcd_is_vert: bool) {
    if mask_format == SK_MASK_FORMAT_LCD16 && !bounds.is_empty() {
        let rounded = bounds.round_out();
        bounds.left = rounded.left as f32;
        bounds.top = rounded.top as f32;
        bounds.right = rounded.right as f32;
        bounds.bottom = rounded.bottom as f32;
        if lcd_is_vert {
            bounds.bottom += 1.0;
            bounds.top -= 1.0;
        } else {
            bounds.right += 1.0;
            bounds.left -= 1.0;
        }
    }
}

/// Exact match for glyph advance calculation in `SkScalerContext_FreeType::generateMetrics`.
#[allow(clippy::too_many_arguments)]
pub fn compute_glyph_advance(
    is_vertical: bool,
    do_linear_metrics: bool,
    linear_hori_advance: i64,
    linear_vert_advance: i64,
    advance_x: i64,
    advance_y: i64,
    mat_scale_x: f32,
    mat_skew_x: f32,
    mat_skew_y: f32,
    mat_scale_y: f32,
) -> [f32; 2] {
    if is_vertical {
        if do_linear_metrics {
            let adv = ft_fixed_to_scalar(linear_vert_advance);
            [mat_skew_x * adv, mat_scale_y * adv]
        } else {
            [
                -ft_pos_fdot6_to_scalar(advance_x),
                ft_pos_fdot6_to_scalar(advance_y),
            ]
        }
    } else if do_linear_metrics {
        let adv = ft_fixed_to_scalar(linear_hori_advance);
        [mat_scale_x * adv, mat_skew_y * adv]
    } else {
        [
            ft_pos_fdot6_to_scalar(advance_x),
            -ft_pos_fdot6_to_scalar(advance_y),
        ]
    }
}

/// Validates outline CBox + subpixel shift for `generateGlyphImage`.
/// Returns `true` if valid and non-degenerate.
pub fn validate_outline_cbox_for_image(
    x_min: i64,
    y_min: i64,
    x_max: i64,
    y_max: i64,
    dx: i32,
    dy: i32,
) -> bool {
    let shifted_x_min = x_min + (dx as i64);
    let shifted_x_max = x_max + (dx as i64);
    let shifted_y_min = y_min + (dy as i64);
    let shifted_y_max = y_max + (dy as i64);
    fits_in_i32(x_min)
        && fits_in_i32(x_max)
        && fits_in_i32(y_min)
        && fits_in_i32(y_max)
        && fits_in_i32(shifted_x_min)
        && fits_in_i32(shifted_x_max)
        && fits_in_i32(shifted_y_min)
        && fits_in_i32(shifted_y_max)
        && x_min < x_max
        && y_min < y_max
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LcdOverlapPlan {
    pub overlap: IRect,
    pub ft_buffer_byte_offset: isize,
    pub clipped_ft_width: u32,
    pub clipped_ft_rows: u32,
    pub mask_byte_offset: usize,
}

/// Exact match for `SkScalerContextFTUtils::generateGlyphImage` LCD overlap clipping
/// (lines 1694-1736 of `SkFontHost_FreeType_common.cpp`).
#[allow(clippy::too_many_arguments)]
pub fn compute_lcd_overlap(
    do_vert: bool,
    ft_pixel_mode: u8,
    ft_width_raw: u32,
    ft_rows_raw: u32,
    ft_pitch: i32,
    ft_bitmap_left: i32,
    ft_bitmap_top: i32,
    mask_bounds: IRect,
    mask_row_bytes: usize,
) -> Option<LcdOverlapPlan> {
    let ft_vert_scale: i64 = if do_vert { 3 } else { 1 };
    let ft_hori_scale: i64 = if do_vert { 1 } else { 3 };
    let expected_mode = if do_vert {
        FT_PIXEL_MODE_LCD_V
    } else {
        FT_PIXEL_MODE_LCD
    };
    if ft_pixel_mode != expected_mode
        || (ft_width_raw as i64) % ft_hori_scale != 0
        || (ft_rows_raw as i64) % ft_vert_scale != 0
    {
        return None;
    }

    let ft_left = ft_bitmap_left as i64;
    let ft_top = -(ft_bitmap_top as i64);
    let ft_width = (ft_width_raw as i64) / ft_hori_scale;
    let ft_height = (ft_rows_raw as i64) / ft_vert_scale;

    if !fits_in_i32(ft_left)
        || !fits_in_i32(ft_top)
        || !fits_in_i32(ft_width)
        || !fits_in_i32(ft_height)
        || !fits_in_i32(ft_left + ft_width)
        || !fits_in_i32(ft_top + ft_height)
    {
        return None;
    }

    let ft_bounds = IRect::make_ltrb(
        ft_left as i32,
        ft_top as i32,
        (ft_left + ft_width) as i32,
        (ft_top + ft_height) as i32,
    );
    let mut overlap = mask_bounds;
    if !overlap.intersect_pair(mask_bounds, ft_bounds) {
        return None;
    }

    let ft_skip_rows = ((overlap.top - ft_bounds.top) as i64) * ft_vert_scale;
    let ft_skip_cols = ((overlap.left - ft_bounds.left) as i64) * ft_hori_scale;
    let ft_buffer_byte_offset = ((ft_pitch as i64) * ft_skip_rows + ft_skip_cols) as isize;
    let clipped_ft_rows = ((overlap.height() as i64) * ft_vert_scale) as u32;
    let clipped_ft_width = ((overlap.width() as i64) * ft_hori_scale) as u32;

    let mask_skip_rows = (overlap.top - mask_bounds.top) as usize;
    let mask_skip_cols = (overlap.left - mask_bounds.left) as usize;
    let mask_byte_offset = mask_skip_rows * mask_row_bytes + mask_skip_cols * 2;

    Some(LcdOverlapPlan {
        overlap,
        ft_buffer_byte_offset,
        clipped_ft_width,
        clipped_ft_rows,
        mask_byte_offset,
    })
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct OutlineBitmapPlan {
    pub x_shift: i32,
    pub y_shift: i32,
    pub clear_high_precision: bool,
}

/// Exact match for `SkScalerContextFTUtils::generateGlyphImage` non-LCD outline shift
/// and b/576952569 coordinate bounds checks (lines 1748-1780).
#[allow(clippy::too_many_arguments)]
pub fn compute_outline_bitmap_plan(
    x_min: i64,
    y_min: i64,
    x_max: i64,
    y_max: i64,
    dx: i32,
    dy: i32,
    glyph_left: i32,
    glyph_top: i32,
    glyph_width: i32,
    glyph_height: i32,
) -> Option<OutlineBitmapPlan> {
    if glyph_width <= 0 || glyph_height <= 0 {
        return None;
    }
    let x_shift = (dx as i64) - (glyph_left as i64) * (SK_FDOT6_ONE as i64);
    let y_shift = (dy as i64) + ((glyph_top as i64) + (glyph_height as i64)) * (SK_FDOT6_ONE as i64);

    let translated_x_min = x_min + x_shift;
    let translated_x_max = x_max + x_shift;
    let translated_y_min = y_min + y_shift;
    let translated_y_max = y_max + y_shift;

    let target_width = (glyph_width as i64) * (SK_FDOT6_ONE as i64);
    let target_height = (glyph_height as i64) * (SK_FDOT6_ONE as i64);

    if translated_x_max <= 0
        || translated_x_min >= target_width
        || translated_y_max <= 0
        || translated_y_min >= target_height
    {
        return None;
    }

    if translated_x_min < -MAX_OUTLINE_COORD_FDOT6
        || translated_x_max > MAX_OUTLINE_COORD_FDOT6
        || translated_y_min < -MAX_OUTLINE_COORD_FDOT6
        || translated_y_max > MAX_OUTLINE_COORD_FDOT6
    {
        return None;
    }

    if !fits_in_i32(x_shift) || !fits_in_i32(y_shift) {
        return None;
    }

    let clear_high_precision = translated_x_min < 0
        || translated_y_min < 0
        || translated_x_max > target_width
        || translated_y_max > target_height;

    Some(OutlineBitmapPlan {
        x_shift: x_shift as i32,
        y_shift: y_shift as i32,
        clear_high_precision,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_rec_caps_size_and_collapses_hinting() {
        let id = [[1.0, 0.0], [0.0, 1.0]];
        let r = filter_scaler_rec(
            50000.0,
            0.0,
            id,
            SK_MASK_FORMAT_A8,
            SK_FONT_HINTING_FULL,
            true,
            false,
        );
        assert_eq!(r.text_size, MAX_TEXT_SIZE_CAP);
        assert_eq!(r.hinting, SK_FONT_HINTING_NORMAL);
        assert!(r.use_stroke_for_fake_bold);
        assert!(!r.ignore_pre_blend);

        // Full hinting kept for LCD16 when axis-aligned.
        let r_lcd = filter_scaler_rec(
            12.0,
            0.0,
            id,
            SK_MASK_FORMAT_LCD16,
            SK_FONT_HINTING_FULL,
            false,
            true,
        );
        assert_eq!(r_lcd.hinting, SK_FONT_HINTING_FULL);
        assert!(!r_lcd.ignore_pre_blend);
        assert!(!r_lcd.use_stroke_for_fake_bold);

        // Rotated disables hinting.
        let rot = [[0.7, -0.7], [0.7, 0.7]];
        let r_rot = filter_scaler_rec(
            12.0,
            0.0,
            rot,
            SK_MASK_FORMAT_LCD16,
            SK_FONT_HINTING_FULL,
            true,
            false,
        );
        assert_eq!(r_rot.hinting, SK_FONT_HINTING_NONE);

        // 90-degree rotation is axis-aligned.
        let rot90 = [[0.0, -1.0], [1.0, 0.0]];
        assert!(is_axis_aligned(0.0, rot90));
        assert!(!is_axis_aligned(0.25, id));
    }

    #[test]
    fn load_flags_all_combinations() {
        let (f, lin) =
            compute_load_glyph_flags(SK_MASK_FORMAT_BW, SK_FONT_HINTING_NONE, 0, false, false);
        assert_eq!(
            f,
            FT_LOAD_TARGET_MONO
                | FT_LOAD_NO_HINTING
                | FT_LOAD_NO_BITMAP
                | FT_LOAD_IGNORE_GLOBAL_ADVANCE_WIDTH
        );
        assert!(lin);

        let (f2, lin2) = compute_load_glyph_flags(
            SK_MASK_FORMAT_LCD16,
            SK_FONT_HINTING_FULL,
            SK_SCALER_FLAG_LCD_VERTICAL | SK_SCALER_FLAG_EMBEDDED_BITMAP_TEXT,
            false,
            false,
        );
        assert_eq!(f2, FT_LOAD_TARGET_LCD_V | FT_LOAD_IGNORE_GLOBAL_ADVANCE_WIDTH);
        assert!(!lin2);

        let (f3, lin3) = compute_load_glyph_flags(
            SK_MASK_FORMAT_A8,
            SK_FONT_HINTING_SLIGHT,
            SK_SCALER_FLAG_FORCE_AUTOHINTING,
            true,
            true,
        );
        assert_eq!(
            f3,
            FT_LOAD_TARGET_LIGHT
                | FT_LOAD_FORCE_AUTOHINT
                | FT_LOAD_NO_BITMAP
                | FT_LOAD_IGNORE_GLOBAL_ADVANCE_WIDTH
                | FT_LOAD_VERTICAL_LAYOUT
        );
        assert!(lin3);
    }

    #[test]
    fn choose_bitmap_strike_selects_exact_or_smallest_larger_or_largest_smaller() {
        let strikes = [8 * 64, 16 * 64, 32 * 64, 64 * 64];
        assert_eq!(choose_bitmap_strike(&strikes, 16 * 64), 1);
        assert_eq!(choose_bitmap_strike(&strikes, 20 * 64), 2);
        assert_eq!(choose_bitmap_strike(&strikes, 5 * 64), 0);
        assert_eq!(choose_bitmap_strike(&strikes, 100 * 64), 3);
        assert_eq!(choose_bitmap_strike(&[], 16 * 64), -1);
    }

    #[test]
    fn outline_bitmap_plan_respects_b576952569_limits() {
        // In-bounds 8x8 square inside 10x10 glyph [0, -10, 10, 0]
        let p = compute_outline_bitmap_plan(64, 64, 576, 576, 0, 0, 0, -10, 10, 10).unwrap();
        assert_eq!(p.x_shift, 0);
        assert_eq!(p.y_shift, 0);
        assert!(!p.clear_high_precision);

        // At exact MAX_OUTLINE_COORD_FDOT6 -> accepted, high precision cleared
        let p2 = compute_outline_bitmap_plan(
            64,
            64,
            576,
            MAX_OUTLINE_COORD_FDOT6,
            0,
            0,
            0,
            -10,
            10,
            10,
        )
        .unwrap();
        assert!(p2.clear_high_precision);

        // 1 unit past MAX_OUTLINE_COORD_FDOT6 -> rejected
        assert!(compute_outline_bitmap_plan(
            64,
            64,
            576,
            MAX_OUTLINE_COORD_FDOT6 + 1,
            0,
            0,
            0,
            -10,
            10,
            10
        )
        .is_none());

        // Disjoint -> rejected
        assert!(compute_outline_bitmap_plan(640, 0, 1280, 640, 0, 0, 0, -10, 10, 10).is_none());
    }

    #[test]
    fn lcd_overlap_subpixel_cropping() {
        let mask_bounds = IRect::make_ltrb(0, -10, 10, 0);
        // Shifted right by 4 px: FT bounds [4, -10, 14, 0], overlap [4, -10, 10, 0]
        let plan = compute_lcd_overlap(false, FT_PIXEL_MODE_LCD, 30, 10, 32, 4, 10, mask_bounds, 20)
            .unwrap();
        assert_eq!(plan.overlap, IRect::make_ltrb(4, -10, 10, 0));
        assert_eq!(plan.clipped_ft_width, 18);
        assert_eq!(plan.clipped_ft_rows, 10);
        assert_eq!(plan.ft_buffer_byte_offset, 0);
        assert_eq!(plan.mask_byte_offset, 8);

        // Disjoint shift by -15 px -> None
        assert!(
            compute_lcd_overlap(false, FT_PIXEL_MODE_LCD, 30, 10, 32, -15, 10, mask_bounds, 20)
                .is_none()
        );
    }

    #[test]
    fn clamp_char_size_avoids_zero_on_tiny_positive() {
        assert_eq!(clamp_char_size_fdot6(0.001, 12.0), (1, 768));
        assert_eq!(clamp_char_size_fdot6(0.0, 12.0), (0, 768));
    }

    #[test]
    fn matrix22_negates_skews_and_detects_singular() {
        let (m, deg) = matrix22_from_sk_matrix(1.0, 0.5, -0.25, 2.0, true);
        assert!(!deg);
        assert_eq!(m.xx, SK_FIXED_1);
        assert_eq!(m.xy, -SK_FIXED_1 / 2);
        assert_eq!(m.yx, SK_FIXED_1 / 4);
        assert_eq!(m.yy, SK_FIXED_1 * 2);

        let (_, deg_zero) = matrix22_from_sk_matrix(0.0, 0.0, 0.0, 1.0, true);
        assert!(deg_zero);
    }
}
