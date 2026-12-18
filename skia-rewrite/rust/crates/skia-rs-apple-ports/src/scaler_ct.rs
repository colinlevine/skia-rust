//! CoreText scaler context math, offscreen configuration, gamma linearization,
//! pixel-to-mask conversion, CGPath geometry sink, and OS/2 font metrics parsing
//! (`src/ports/SkScalerContext_mac_ct.cpp`).

use crate::ct_font::SmoothBehavior;
use crate::font_style::{MASK_FORMAT_A8, MASK_FORMAT_ARGB32, MASK_FORMAT_BW, MASK_FORMAT_LCD16};

/// Invert CoreGraphics's implicit gamma 2.0 LCD subpixel coverage back to linear `[0, 255]`.
pub const LINEAR_COVERAGE_FROM_CG_LCD: [u8; 256] = {
    let mut table = [0u8; 256];
    let mut i = 0usize;
    while i < 256 {
        table[i] = ((i * i + 128) / 255) as u8;
        i += 1;
    }
    table
};

/// Scale factor used to disable hinting along subpixel-positioned axes in `generatePath`.
pub const SCALE_FOR_SUBPIXEL_POSITION_HINTING: f32 = 4.0;

/// `SkAxisAlignment` enum values (matches `include/core/SkMatrix.h`).
pub const AXIS_ALIGNMENT_NONE: u8 = 0;
pub const AXIS_ALIGNMENT_X: u8 = 1;
pub const AXIS_ALIGNMENT_Y: u8 = 2;

/// Convert a 3x3 row-major `SkMatrix` (`[scaleX, skewX, transX, skewY, scaleY, transY, ...]`)
/// to CoreGraphics `CGAffineTransform` `[a, b, c, d, tx, ty]`.
pub fn matrix_to_cg_affine(m: &[f32; 9]) -> [f64; 6] {
    [
        m[0] as f64,
        -(m[3] as f64),
        -(m[1] as f64),
        m[4] as f64,
        m[2] as f64,
        m[5] as f64,
    ]
}

/// Round offscreen dimension up to next power of 2 (exact match for `SkNextPow2`).
pub fn round_offscreen_size(dimension: i32) -> i32 {
    if dimension <= 0 {
        return 1;
    }
    (dimension as u32).next_power_of_two() as i32
}

/// Convert `SkColor` (ARGB32) into CoreGraphics RGBA `[0.0, 1.0]` components with alpha forced to `1.0`.
pub fn cg_color_components_from_skcolor(argb: u32) -> [f64; 4] {
    let r = ((argb >> 16) & 0xFF) as f32 * (1.0f32 / 255.0f32);
    let g = ((argb >> 8) & 0xFF) as f32 * (1.0f32 / 255.0f32);
    let b = (argb & 0xFF) as f32 * (1.0f32 / 255.0f32);
    [r as f64, g as f64, b as f64, 1.0]
}

/// Determine CoreGraphics `(do_aa, do_lcd)` settings for `Offscreen::getCG`.
pub fn decide_offscreen_aa_lcd(mask_format: u8, generate_a8_from_lcd: bool) -> (bool, bool) {
    let mut do_aa = false;
    let mut do_lcd = false;

    if mask_format != MASK_FORMAT_BW {
        do_lcd = true;
        do_aa = true;
    }
    if !generate_a8_from_lcd && mask_format == MASK_FORMAT_A8 {
        do_lcd = false;
        do_aa = true;
    }
    if mask_format == MASK_FORMAT_ARGB32 {
        do_lcd = false;
    }
    (do_aa, do_lcd)
}

/// Compute the text-space draw origin `CGPointApplyAffineTransform(point, inv_xform)`
/// for `CTFontDrawGlyphs`.
pub fn compute_glyph_draw_point(
    glyph_left: i32,
    glyph_top: i32,
    glyph_height: i32,
    do_sub_pos: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
    inv_xform: &[f64; 6],
) -> (f64, f64) {
    let (sub_x, sub_y) = if do_sub_pos {
        (sub_x_fixed as f32 / 65536.0, sub_y_fixed as f32 / 65536.0)
    } else {
        (0.0f32, 0.0f32)
    };
    let px = (-(glyph_left as f32) + sub_x) as f64;
    let py = ((glyph_top + glyph_height) as f32 - sub_y) as f64;
    let tx = inv_xform[0] * px + inv_xform[2] * py + inv_xform[4];
    let ty = inv_xform[1] * px + inv_xform[3] * py + inv_xform[5];
    (tx, ty)
}

/// Compute integer glyph bounds `[left, top, right, bottom]` from CoreGraphics transformed
/// `CGRect` `[origin_x, origin_y, width, height]`, returning `None` if empty.
pub fn compute_glyph_metrics_bounds(
    cg_origin_x: f64,
    cg_origin_y: f64,
    cg_width: f64,
    cg_height: f64,
    do_sub_pos: bool,
    sub_x_fixed: i32,
    sub_y_fixed: i32,
) -> Option<[i32; 4]> {
    if cg_width <= 0.0 || cg_height <= 0.0 {
        return None;
    }
    let left = cg_origin_x as f32;
    let top = (-cg_origin_y - cg_height) as f32;
    let mut right = left + (cg_width as f32);
    let mut bottom = top + (cg_height as f32);

    if do_sub_pos {
        right += sub_x_fixed as f32 / 65536.0;
        bottom += sub_y_fixed as f32 / 65536.0;
    }

    // SkRect::roundOut + outset(1, 1)
    let ileft = (left.floor() as i32) - 1;
    let itop = (top.floor() as i32) - 1;
    let iright = (right.ceil() as i32) + 1;
    let ibottom = (bottom.ceil() as i32) + 1;
    Some([ileft, itop, iright, ibottom])
}

/// Returns `true` if `generateImage` must apply `LINEAR_COVERAGE_FROM_CG_LCD` to offscreen pixels.
pub fn should_linearize_cg_pixels(
    mask_format: u8,
    request_smooth: bool,
    smooth_behavior: SmoothBehavior,
) -> bool {
    mask_format == MASK_FORMAT_LCD16
        || (mask_format == MASK_FORMAT_A8
            && request_smooth
            && smooth_behavior != SmoothBehavior::None)
}

/// Apply CoreGraphics gamma 2.0 linearization LUT in-place across a 2D `CGRGBPixel` buffer.
pub fn linearize_cg_pixels(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    row_stride_u32: usize,
) {
    for y in 0..height {
        let row_start = y * row_stride_u32;
        if row_start + width > pixels.len() {
            break;
        }
        let row = &mut pixels[row_start..row_start + width];
        for px in row.iter_mut() {
            let r = ((*px >> 16) & 0xFF) as usize;
            let g = ((*px >> 8) & 0xFF) as usize;
            let b = (*px & 0xFF) as usize;
            *px = ((LINEAR_COVERAGE_FROM_CG_LCD[r] as u32) << 16)
                | ((LINEAR_COVERAGE_FROM_CG_LCD[g] as u32) << 8)
                | (LINEAR_COVERAGE_FROM_CG_LCD[b] as u32);
        }
    }
}

#[inline]
fn compute_luminance(r: u32, g: u32, b: u32) -> u8 {
    ((r * 54 + g * 183 + b * 19) >> 8) as u8
}

#[inline]
fn pack_888_to_rgb16(r: u32, g: u32, b: u32) -> u16 {
    (((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3)) as u16
}

/// Convert a row-strided `CGRGBPixel` buffer into a `kA8_Format` glyph mask.
pub fn convert_cg_rgb_to_a8(
    src: &[u32],
    src_row_stride_u32: usize,
    dst: &mut [u8],
    dst_row_bytes: usize,
    width: usize,
    height: usize,
    preblend_g: Option<&[u8; 256]>,
) {
    for y in 0..height {
        let s_off = y * src_row_stride_u32;
        let d_off = y * dst_row_bytes;
        if s_off + width > src.len() || d_off + width > dst.len() {
            break;
        }
        for x in 0..width {
            let rgb = src[s_off + x];
            let r = 0xFF - ((rgb >> 16) & 0xFF);
            let g = 0xFF - ((rgb >> 8) & 0xFF);
            let b = 0xFF - (rgb & 0xFF);
            let lum = compute_luminance(r, g, b);
            dst[d_off + x] = match preblend_g {
                Some(lut) => lut[lum as usize],
                None => lum,
            };
        }
    }
}

/// Convert a row-strided `CGRGBPixel` buffer into a `kLCD16_Format` glyph mask.
pub fn convert_cg_rgb_to_lcd16(
    src: &[u32],
    src_row_stride_u32: usize,
    dst: &mut [u16],
    dst_row_stride_u16: usize,
    width: usize,
    height: usize,
    preblend_rgb: Option<(&[u8; 256], &[u8; 256], &[u8; 256])>,
) {
    for y in 0..height {
        let s_off = y * src_row_stride_u32;
        let d_off = y * dst_row_stride_u16;
        if s_off + width > src.len() || d_off + width > dst.len() {
            break;
        }
        for x in 0..width {
            let rgb = src[s_off + x];
            let r0 = 0xFF - ((rgb >> 16) & 0xFF);
            let g0 = 0xFF - ((rgb >> 8) & 0xFF);
            let b0 = 0xFF - (rgb & 0xFF);
            let (r, g, b) = match preblend_rgb {
                Some((tr, tg, tb)) => (
                    tr[r0 as usize] as u32,
                    tg[g0 as usize] as u32,
                    tb[b0 as usize] as u32,
                ),
                None => (r0, g0, b0),
            };
            dst[d_off + x] = pack_888_to_rgb16(r, g, b);
        }
    }
}

/// Convert a row-strided `CGRGBPixel` buffer into a 1-bit MSB-first `kBW_Format` glyph mask.
pub fn convert_cg_rgb_to_bw(
    src: &[u32],
    src_row_stride_u32: usize,
    dst: &mut [u8],
    dst_row_bytes: usize,
    width: usize,
    height: usize,
) {
    let row_bytes_needed = (width + 7) / 8;
    for y in 0..height {
        let s_off = y * src_row_stride_u32;
        let d_off = y * dst_row_bytes;
        if s_off + width > src.len() || d_off + row_bytes_needed > dst.len() {
            break;
        }
        let mut x = 0usize;
        let mut byte_idx = 0usize;
        while x < width {
            let mut mask = 0u8;
            let mut bit = 7i32;
            while bit >= 0 && x < width {
                let alpha = (src[s_off + x] & 0xFF) as u8;
                mask |= ((alpha >> 7) ^ 0x1) << (bit as u32);
                x += 1;
                bit -= 1;
            }
            dst[d_off + byte_idx] = mask;
            byte_idx += 1;
        }
    }
}

/// Convert a row-strided `CGRGBPixel` buffer into a `kARGB32_Format` `SkPMColor` mask,
/// respecting platform `SK_A32_SHIFT / SK_R32_SHIFT / SK_G32_SHIFT / SK_B32_SHIFT`.
pub fn convert_cg_rgb_to_argb32(
    src: &[u32],
    src_row_stride_u32: usize,
    dst: &mut [u32],
    dst_row_stride_u32: usize,
    width: usize,
    height: usize,
    shifts: [u8; 4], // [a_shift, r_shift, g_shift, b_shift]
) {
    let [a_sh, r_sh, g_sh, b_sh] = shifts;
    for y in 0..height {
        let s_off = y * src_row_stride_u32;
        let d_off = y * dst_row_stride_u32;
        if s_off + width > src.len() || d_off + width > dst.len() {
            break;
        }
        for x in 0..width {
            let rgb = src[s_off + x];
            let a = (rgb >> 24) & 0xFF;
            let r = (rgb >> 16) & 0xFF;
            let g = (rgb >> 8) & 0xFF;
            let b = rgb & 0xFF;
            dst[d_off + x] = (a << a_sh) | (r << r_sh) | (g << g_sh) | (b << b_sh);
        }
    }
}

/// Compute subpixel path unhinting scale `(scaleX, scaleY)` for `SkScalerContext_Mac::generatePath`.
pub fn compute_path_subpixel_scale(do_sub_pos: bool, axis_alignment: u8) -> (f32, f32) {
    if !do_sub_pos {
        return (1.0, 1.0);
    }
    let mut sx = SCALE_FOR_SUBPIXEL_POSITION_HINTING;
    let mut sy = SCALE_FOR_SUBPIXEL_POSITION_HINTING;
    match axis_alignment {
        AXIS_ALIGNMENT_X => sy = 1.0,
        AXIS_ALIGNMENT_Y => sx = 1.0,
        _ => {}
    }
    (sx, sy)
}

/// CoreGraphics `CGPathElementType` values.
pub const CG_PATH_MOVE_TO: u32 = 0;
pub const CG_PATH_ADD_LINE_TO: u32 = 1;
pub const CG_PATH_ADD_QUAD_CURVE_TO: u32 = 2;
pub const CG_PATH_ADD_CURVE_TO: u32 = 3;
pub const CG_PATH_CLOSE_SUBPATH: u32 = 4;

/// Output verb emitted by `PathGeometrySink`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum PathSinkVerb {
    MoveTo(f32, f32),
    LineTo(f32, f32),
    QuadTo(f32, f32, f32, f32),
    CubicTo(f32, f32, f32, f32, f32, f32),
    Close,
}

/// Exact port of `SkCTPathGeometrySink` (lazy moveTo emission, degenerate segment
/// filtering, and CG y-up -> Skia y-down coordinate flip).
#[derive(Default, Debug)]
pub struct PathGeometrySink {
    started: bool,
    current: (f64, f64),
    verbs: Vec<PathSinkVerb>,
}

impl PathGeometrySink {
    pub fn new() -> Self {
        Self::default()
    }

    fn going_to(&mut self, pt: (f64, f64)) {
        if !self.started {
            self.started = true;
            self.verbs
                .push(PathSinkVerb::MoveTo(self.current.0 as f32, (-self.current.1) as f32));
        }
        self.current = pt;
    }

    fn current_is_not(&self, pt: (f64, f64)) -> bool {
        self.current.0 != pt.0 || self.current.1 != pt.1
    }

    pub fn apply_element(&mut self, elem_type: u32, pts: [(f64, f64); 3]) {
        match elem_type {
            CG_PATH_MOVE_TO => {
                self.started = false;
                self.current = pts[0];
            }
            CG_PATH_ADD_LINE_TO => {
                if self.current_is_not(pts[0]) {
                    self.going_to(pts[0]);
                    self.verbs
                        .push(PathSinkVerb::LineTo(pts[0].0 as f32, (-pts[0].1) as f32));
                }
            }
            CG_PATH_ADD_QUAD_CURVE_TO => {
                if self.current_is_not(pts[0]) || self.current_is_not(pts[1]) {
                    self.going_to(pts[1]);
                    self.verbs.push(PathSinkVerb::QuadTo(
                        pts[0].0 as f32,
                        (-pts[0].1) as f32,
                        pts[1].0 as f32,
                        (-pts[1].1) as f32,
                    ));
                }
            }
            CG_PATH_ADD_CURVE_TO => {
                if self.current_is_not(pts[0])
                    || self.current_is_not(pts[1])
                    || self.current_is_not(pts[2])
                {
                    self.going_to(pts[2]);
                    self.verbs.push(PathSinkVerb::CubicTo(
                        pts[0].0 as f32,
                        (-pts[0].1) as f32,
                        pts[1].0 as f32,
                        (-pts[1].1) as f32,
                        pts[2].0 as f32,
                        (-pts[2].1) as f32,
                    ));
                }
            }
            CG_PATH_CLOSE_SUBPATH => {
                if self.started {
                    self.verbs.push(PathSinkVerb::Close);
                }
            }
            _ => {}
        }
    }

    pub fn verbs(&self) -> &[PathSinkVerb] {
        &self.verbs
    }
}

/// Parsed OS/2 table metric overrides for `SkScalerContext_Mac::generateFontMetrics`.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Os2FontMetricsPatch {
    pub has_x_height: bool,
    pub x_height: f32,
    pub has_cap_height: bool,
    pub cap_height: f32,
    pub has_strikeout_thickness: bool,
    pub strikeout_thickness: f32,
    pub has_strikeout_position: bool,
    pub strikeout_position: f32,
}

/// Minimum sizes of `SkOTTableOS2_V0` (78 bytes) and `SkOTTableOS2_V2` (96 bytes).
const OS2_V0_SIZE: usize = 78;
const OS2_V2_SIZE: usize = 96;
/// Byte offsets within OpenType OS/2 table:
/// - `yStrikeoutSize`: offset 26
/// - `yStrikeoutPosition`: offset 28
/// - `sxHeight`: offset 86
/// - `sCapHeight`: offset 88
const OS2_OFF_STRIKEOUT_SIZE: usize = 26;
const OS2_OFF_STRIKEOUT_POS: usize = 28;
const OS2_OFF_X_HEIGHT: usize = 86;
const OS2_OFF_CAP_HEIGHT: usize = 88;

/// Parse x-height, cap-height, and strikeout metrics from an `'OS/2'` table,
/// scaling by `font_size / upem` and guarding with `maxSaneHeight = upem * 2`.
pub fn parse_os2_font_metrics(os2_bytes: &[u8], font_size: f64, upem: u32) -> Os2FontMetricsPatch {
    let mut patch = Os2FontMetricsPatch::default();
    if upem == 0 {
        return patch;
    }
    let max_sane = upem.saturating_mul(2);
    let upem_f = upem as f64;

    if os2_bytes.len() >= OS2_V2_SIZE {
        let xh = u16::from_be_bytes([
            os2_bytes[OS2_OFF_X_HEIGHT],
            os2_bytes[OS2_OFF_X_HEIGHT + 1],
        ]) as u32;
        if xh != 0 && xh < max_sane {
            patch.has_x_height = true;
            patch.x_height = (xh as f64 * font_size / upem_f) as f32;
        }
        let ch = u16::from_be_bytes([
            os2_bytes[OS2_OFF_CAP_HEIGHT],
            os2_bytes[OS2_OFF_CAP_HEIGHT + 1],
        ]) as u32;
        if ch != 0 && ch < max_sane {
            patch.has_cap_height = true;
            patch.cap_height = (ch as f64 * font_size / upem_f) as f32;
        }
    }

    if os2_bytes.len() >= OS2_V0_SIZE {
        let strike_size = u16::from_be_bytes([
            os2_bytes[OS2_OFF_STRIKEOUT_SIZE],
            os2_bytes[OS2_OFF_STRIKEOUT_SIZE + 1],
        ]) as u32;
        if strike_size != 0 && strike_size < max_sane {
            patch.has_strikeout_thickness = true;
            patch.strikeout_thickness = (strike_size as f64 * font_size / upem_f) as f32;
        }
        let strike_pos = u16::from_be_bytes([
            os2_bytes[OS2_OFF_STRIKEOUT_POS],
            os2_bytes[OS2_OFF_STRIKEOUT_POS + 1],
        ]) as u32;
        if strike_pos != 0 && strike_pos < max_sane {
            patch.has_strikeout_position = true;
            patch.strikeout_position = -((strike_pos as f64 * font_size / upem_f) as f32);
        }
    }

    patch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linear_coverage_table_endpoints_and_midpoint() {
        assert_eq!(LINEAR_COVERAGE_FROM_CG_LCD[0], 0);
        assert_eq!(LINEAR_COVERAGE_FROM_CG_LCD[255], 255);
        assert_eq!(LINEAR_COVERAGE_FROM_CG_LCD[128], ((128 * 128 + 128) / 255) as u8);
    }

    #[test]
    fn decide_offscreen_aa_lcd_all_formats() {
        assert_eq!(decide_offscreen_aa_lcd(MASK_FORMAT_BW, true), (false, false));
        assert_eq!(decide_offscreen_aa_lcd(MASK_FORMAT_A8, false), (true, false));
        assert_eq!(decide_offscreen_aa_lcd(MASK_FORMAT_A8, true), (true, true));
        assert_eq!(decide_offscreen_aa_lcd(MASK_FORMAT_LCD16, false), (true, true));
        assert_eq!(decide_offscreen_aa_lcd(MASK_FORMAT_ARGB32, true), (true, false));
    }

    #[test]
    fn glyph_bounds_and_subpixel_expansion() {
        let bounds = compute_glyph_metrics_bounds(1.2, -3.5, 10.1, 12.2, false, 0, 0).unwrap();
        // left=1.2 -> floor 1 - 1 = 0
        // top = -(-3.5) - 12.2 = -8.7 -> floor -9 - 1 = -10
        // right = 11.3 -> ceil 12 + 1 = 13
        // bottom = 3.5 -> ceil 4 + 1 = 5
        assert_eq!(bounds, [0, -10, 13, 5]);
        assert_eq!(compute_glyph_metrics_bounds(0.0, 0.0, 0.0, 10.0, false, 0, 0), None);
    }

    #[test]
    fn pixel_converters_produce_expected_masks() {
        // Black pixel on white background in CG (0x00000000) -> inverted to full coverage 0xFF.
        let src = [0x0000_0000u32, 0x00FF_FFFFu32];
        let mut a8 = [0u8; 2];
        convert_cg_rgb_to_a8(&src, 2, &mut a8, 2, 2, 1, None);
        assert_eq!(a8, [255, 0]);

        let mut lcd16 = [0u16; 2];
        convert_cg_rgb_to_lcd16(&src, 2, &mut lcd16, 2, 2, 1, None);
        assert_eq!(lcd16, [0xFFFF, 0x0000]);

        let mut bw = [0u8; 1];
        convert_cg_rgb_to_bw(&src, 2, &mut bw, 1, 2, 1);
        // Pixel 0 alpha=0 -> bit 7 = 1; pixel 1 alpha=0xFF -> bit 6 = 0 => 0x80.
        assert_eq!(bw, [0x80]);

        let color_src = [0x8011_2233u32];
        let mut argb = [0u32; 1];
        // RGBA shifts: [a=24, r=0, g=8, b=16]
        convert_cg_rgb_to_argb32(&color_src, 1, &mut argb, 1, 1, 1, [24, 0, 8, 16]);
        assert_eq!(argb[0], 0x8033_2211);
    }

    #[test]
    fn path_geometry_sink_deduplicates_and_flips_y() {
        let mut sink = PathGeometrySink::new();
        sink.apply_element(CG_PATH_MOVE_TO, [(1.0, 2.0), (0.0, 0.0), (0.0, 0.0)]);
        // Degenerate line to current point is ignored.
        sink.apply_element(CG_PATH_ADD_LINE_TO, [(1.0, 2.0), (0.0, 0.0), (0.0, 0.0)]);
        assert!(sink.verbs().is_empty());

        sink.apply_element(CG_PATH_ADD_LINE_TO, [(5.0, 6.0), (0.0, 0.0), (0.0, 0.0)]);
        sink.apply_element(CG_PATH_CLOSE_SUBPATH, [(0.0, 0.0); 3]);
        assert_eq!(
            sink.verbs(),
            &[
                PathSinkVerb::MoveTo(1.0, -2.0),
                PathSinkVerb::LineTo(5.0, -6.0),
                PathSinkVerb::Close,
            ]
        );
    }

    #[test]
    fn os2_metrics_patch_parses_v2_and_strikeout() {
        let mut os2 = [0u8; OS2_V2_SIZE];
        os2[OS2_OFF_STRIKEOUT_SIZE..OS2_OFF_STRIKEOUT_SIZE + 2].copy_from_slice(&100u16.to_be_bytes());
        os2[OS2_OFF_STRIKEOUT_POS..OS2_OFF_STRIKEOUT_POS + 2].copy_from_slice(&500u16.to_be_bytes());
        os2[OS2_OFF_X_HEIGHT..OS2_OFF_X_HEIGHT + 2].copy_from_slice(&1000u16.to_be_bytes());
        os2[OS2_OFF_CAP_HEIGHT..OS2_OFF_CAP_HEIGHT + 2].copy_from_slice(&1400u16.to_be_bytes());
        let patch = parse_os2_font_metrics(&os2, 20.0, 2000);
        assert!(patch.has_x_height);
        assert!((patch.x_height - 10.0).abs() < 1e-6);
        assert!(patch.has_cap_height);
        assert!((patch.cap_height - 14.0).abs() < 1e-6);
        assert!(patch.has_strikeout_thickness);
        assert!((patch.strikeout_thickness - 1.0).abs() < 1e-6);
        assert!(patch.has_strikeout_position);
        assert!((patch.strikeout_position - (-5.0)).abs() < 1e-6);
    }

    #[test]
    fn matrix_draw_point_linearize_and_subpixel_scale() {
        let m = [2.0f32, 0.5, 10.0, -0.25, 3.0, 20.0, 0.0, 0.0, 1.0];
        let cg = matrix_to_cg_affine(&m);
        assert_eq!(cg, [2.0, 0.25, -0.5, 3.0, 10.0, 20.0]);

        let inv_id = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let (dx, dy) = compute_glyph_draw_point(2, -10, 14, true, 0x8000, 0x4000, &inv_id);
        assert!((dx - (-1.5)).abs() < 1e-6);
        assert!((dy - 3.75).abs() < 1e-6);

        let mut pix = [0x0080_8080u32];
        linearize_cg_pixels(&mut pix, 1, 1, 1);
        let lin = LINEAR_COVERAGE_FROM_CG_LCD[0x80] as u32;
        assert_eq!(pix[0], (lin << 16) | (lin << 8) | lin);

        assert_eq!(compute_path_subpixel_scale(false, AXIS_ALIGNMENT_X), (1.0, 1.0));
        assert_eq!(compute_path_subpixel_scale(true, AXIS_ALIGNMENT_NONE), (4.0, 4.0));
        assert_eq!(compute_path_subpixel_scale(true, AXIS_ALIGNMENT_X), (4.0, 1.0));
        assert_eq!(compute_path_subpixel_scale(true, AXIS_ALIGNMENT_Y), (1.0, 4.0));
        assert_eq!(round_offscreen_size(1), 1);
        assert_eq!(round_offscreen_size(17), 32);
    }
}
