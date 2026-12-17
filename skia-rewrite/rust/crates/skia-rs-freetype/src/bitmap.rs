#![forbid(unsafe_code)]

//! Glyph bitmap unpacking, LCD16 RGB/BGR packing, MONO/GRAY/LCD/LCD_V/BGRA
//! conversion, A8->A1 downsampling, and A8 gamma preblend application matching
//! `src/ports/SkFontHost_FreeType_common.cpp` bit-for-bit.

use crate::flags::{
    FT_PIXEL_MODE_BGRA, FT_PIXEL_MODE_GRAY, FT_PIXEL_MODE_LCD, FT_PIXEL_MODE_LCD_V,
    FT_PIXEL_MODE_MONO, SK_MASK_FORMAT_A8, SK_MASK_FORMAT_ARGB32, SK_MASK_FORMAT_BW,
    SK_MASK_FORMAT_LCD16,
};

/// Matches `compute_pixel_mode(SkMask::Format)`.
#[inline]
pub fn compute_ft_pixel_mode(mask_format: u8) -> u8 {
    match mask_format {
        SK_MASK_FORMAT_BW => FT_PIXEL_MODE_MONO,
        _ => FT_PIXEL_MODE_GRAY,
    }
}

/// Matches `SkPack888ToRGB16(r, g, b)` (5-6-5: R in bits 15..11, G in 10..5, B in 4..0).
#[inline]
pub fn pack_888_to_rgb16(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((b as u16) >> 3)
}

/// Matches `grayToRGB16(U8CPU gray)`.
#[inline]
pub fn gray_to_rgb16(gray: u8) -> u16 {
    pack_888_to_rgb16(gray, gray, gray)
}

/// Matches `bittst(const uint8_t data[], int bitOffset)`.
#[inline]
pub fn bittst(data: &[u8], bit_offset: usize) -> u8 {
    let shift = (!bit_offset) & 7;
    (data[bit_offset >> 3] >> shift) & 1
}

/// Matches `SkPackARGB32(a, r, g, b)` respecting platform `SK_R32_SHIFT`
/// (`pm_is_bgra = true` on Linux where `SK_R32_SHIFT == 16`, false on RGBA platforms).
#[inline]
pub fn pack_pm_color(a: u8, r: u8, g: u8, b: u8, pm_is_bgra: bool) -> u32 {
    skia_rs_color::color::pmcolor_set_argb(a as u32, r as u32, g as u32, b as u32, pm_is_bgra)
}

#[inline]
fn apply_lut_opt(v: u8, lut: Option<&[u8; 256]>) -> u8 {
    match lut {
        Some(t) => t[v as usize],
        None => v,
    }
}

/// Computes the byte range of row `row_idx` inside a flat buffer slice where `base_offset`
/// is the byte offset of row 0 and `pitch` may be positive or negative.
#[inline]
fn row_slice(buf: &[u8], base_offset: isize, pitch: i32, row_idx: usize, row_len: usize) -> &[u8] {
    let start = (base_offset + (row_idx as isize) * (pitch as isize)) as usize;
    &buf[start..start + row_len]
}

/// Copies a FreeType bitmap into an LCD16 (`uint16_t` 565) destination mask buffer.
///
/// Exact match for `copyFT2LCD16<APPLY_PREBLEND>` in `SkFontHost_FreeType_common.cpp`.
/// `src_buf` contains all bitmap bytes referenced by `src_base_offset + y * src_pitch`.
/// `dst` is a byte slice containing `height` rows of `dst_row_bytes` (little-endian `u16` pixels).
#[allow(clippy::too_many_arguments)]
pub fn copy_ft_to_lcd16(
    src_buf: &[u8],
    src_base_offset: isize,
    src_pitch: i32,
    src_pixel_mode: u8,
    width: usize,
    height: usize,
    lcd_is_bgr: bool,
    table_r: Option<&[u8; 256]>,
    table_g: Option<&[u8; 256]>,
    table_b: Option<&[u8; 256]>,
    dst: &mut [u8],
    dst_row_bytes: usize,
) -> bool {
    if width == 0 || height == 0 {
        return true;
    }
    match src_pixel_mode {
        FT_PIXEL_MODE_MONO => {
            let src_row_len = width.div_ceil(8);
            for y in 0..height {
                let srow = row_slice(src_buf, src_base_offset, src_pitch, y, src_row_len);
                let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + width * 2];
                for x in 0..width {
                    let val: u16 = if bittst(srow, x) != 0 { 0xFFFF } else { 0x0000 };
                    let bytes = val.to_ne_bytes();
                    drow[x * 2] = bytes[0];
                    drow[x * 2 + 1] = bytes[1];
                }
            }
            true
        }
        FT_PIXEL_MODE_GRAY => {
            for y in 0..height {
                let srow = row_slice(src_buf, src_base_offset, src_pitch, y, width);
                let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + width * 2];
                for x in 0..width {
                    let val = gray_to_rgb16(srow[x]);
                    let bytes = val.to_ne_bytes();
                    drow[x * 2] = bytes[0];
                    drow[x * 2 + 1] = bytes[1];
                }
            }
            true
        }
        FT_PIXEL_MODE_LCD => {
            let triple_bytes = width * 3;
            for y in 0..height {
                let srow = row_slice(src_buf, src_base_offset, src_pitch, y, triple_bytes);
                let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + width * 2];
                if lcd_is_bgr {
                    for x in 0..width {
                        let base = x * 3;
                        let r = apply_lut_opt(srow[base + 2], table_r);
                        let g = apply_lut_opt(srow[base + 1], table_g);
                        let b = apply_lut_opt(srow[base], table_b);
                        let val = pack_888_to_rgb16(r, g, b);
                        let bytes = val.to_ne_bytes();
                        drow[x * 2] = bytes[0];
                        drow[x * 2 + 1] = bytes[1];
                    }
                } else {
                    for x in 0..width {
                        let base = x * 3;
                        let r = apply_lut_opt(srow[base], table_r);
                        let g = apply_lut_opt(srow[base + 1], table_g);
                        let b = apply_lut_opt(srow[base + 2], table_b);
                        let val = pack_888_to_rgb16(r, g, b);
                        let bytes = val.to_ne_bytes();
                        drow[x * 2] = bytes[0];
                        drow[x * 2 + 1] = bytes[1];
                    }
                }
            }
            true
        }
        FT_PIXEL_MODE_LCD_V => {
            for y in 0..height {
                let r_row_idx = y * 3;
                let row0 = row_slice(src_buf, src_base_offset, src_pitch, r_row_idx, width);
                let row1 = row_slice(src_buf, src_base_offset, src_pitch, r_row_idx + 1, width);
                let row2 = row_slice(src_buf, src_base_offset, src_pitch, r_row_idx + 2, width);
                let (src_r, src_g, src_b) = if lcd_is_bgr {
                    (row2, row1, row0)
                } else {
                    (row0, row1, row2)
                };
                let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + width * 2];
                for x in 0..width {
                    let r = apply_lut_opt(src_r[x], table_r);
                    let g = apply_lut_opt(src_g[x], table_g);
                    let b = apply_lut_opt(src_b[x], table_b);
                    let val = pack_888_to_rgb16(r, g, b);
                    let bytes = val.to_ne_bytes();
                    drow[x * 2] = bytes[0];
                    drow[x * 2 + 1] = bytes[1];
                }
            }
            true
        }
        _ => false,
    }
}

/// Copies a FreeType bitmap into an `SkMask` destination buffer with matching dimensions.
///
/// Exact match for `copyFTBitmap` in `SkFontHost_FreeType_common.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn copy_ft_bitmap(
    src_buf: &[u8],
    src_base_offset: isize,
    src_pitch: i32,
    src_pixel_mode: u8,
    width: usize,
    height: usize,
    dst_format: u8,
    dst: &mut [u8],
    dst_row_bytes: usize,
    pm_is_bgra: bool,
) -> bool {
    if width == 0 || height == 0 {
        return true;
    }
    if dst_format == SK_MASK_FORMAT_LCD16 {
        return copy_ft_to_lcd16(
            src_buf,
            src_base_offset,
            src_pitch,
            src_pixel_mode,
            width,
            height,
            false,
            None,
            None,
            None,
            dst,
            dst_row_bytes,
        );
    }

    let src_row_bytes = src_pitch.unsigned_abs() as usize;

    if (src_pixel_mode == FT_PIXEL_MODE_MONO && dst_format == SK_MASK_FORMAT_BW)
        || (src_pixel_mode == FT_PIXEL_MODE_GRAY && dst_format == SK_MASK_FORMAT_A8)
    {
        let common_rb = src_row_bytes.min(dst_row_bytes);
        for y in 0..height {
            let srow = row_slice(src_buf, src_base_offset, src_pitch, y, common_rb);
            let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + common_rb];
            drow.copy_from_slice(srow);
        }
        true
    } else if src_pixel_mode == FT_PIXEL_MODE_MONO && dst_format == SK_MASK_FORMAT_A8 {
        let src_bytes_per_row = width.div_ceil(8);
        for y in 0..height {
            let srow = row_slice(src_buf, src_base_offset, src_pitch, y, src_bytes_per_row);
            let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + width];
            let mut byte = 0u8;
            let mut bits = 0u8;
            let mut si = 0usize;
            for dst_px in drow.iter_mut() {
                if bits == 0 {
                    byte = srow[si];
                    si += 1;
                    bits = 8;
                }
                *dst_px = if (byte & 0x80) != 0 { 0xFF } else { 0x00 };
                bits -= 1;
                byte <<= 1;
            }
        }
        true
    } else if src_pixel_mode == FT_PIXEL_MODE_BGRA && dst_format == SK_MASK_FORMAT_ARGB32 {
        for y in 0..height {
            let srow = row_slice(src_buf, src_base_offset, src_pitch, y, width * 4);
            let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + width * 4];
            for x in 0..width {
                let b = srow[x * 4];
                let g = srow[x * 4 + 1];
                let r = srow[x * 4 + 2];
                let a = srow[x * 4 + 3];
                let pm = pack_pm_color(a, r, g, b, pm_is_bgra);
                let bytes = pm.to_ne_bytes();
                drow[x * 4..x * 4 + 4].copy_from_slice(&bytes);
            }
        }
        true
    } else {
        false
    }
}

/// Exact match for `convert_8_to_1` (cutoff at 1/4: `(byte >> 6) != 0`).
#[inline]
pub fn convert_8_to_1(byte: u8) -> u8 {
    u8::from((byte >> 6) != 0)
}

/// Exact match for `pack_8_to_1`.
#[inline]
pub fn pack_8_to_1(alpha: &[u8; 8]) -> u8 {
    let mut bits = 0u8;
    for &a in alpha {
        bits = (bits << 1) | convert_8_to_1(a);
    }
    bits
}

/// Exact match for `packA8ToA1` in `SkFontHost_FreeType_common.cpp`.
pub fn pack_a8_to_a1(
    src: &[u8],
    src_row_bytes: usize,
    width: usize,
    height: usize,
    dst: &mut [u8],
    dst_row_bytes: usize,
) {
    let octs = width >> 3;
    let leftover = width & 7;

    for y in 0..height {
        let srow = &src[y * src_row_bytes..y * src_row_bytes + width];
        let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + dst_row_bytes];
        for i in 0..octs {
            let chunk = [
                srow[i * 8],
                srow[i * 8 + 1],
                srow[i * 8 + 2],
                srow[i * 8 + 3],
                srow[i * 8 + 4],
                srow[i * 8 + 5],
                srow[i * 8 + 6],
                srow[i * 8 + 7],
            ];
            drow[i] = pack_8_to_1(&chunk);
        }
        if leftover > 0 {
            let mut bits = 0u8;
            let mut shift = 7u8;
            for i in 0..leftover {
                bits |= convert_8_to_1(srow[octs * 8 + i]) << shift;
                shift = shift.wrapping_sub(1);
            }
            drow[octs] = bits;
        }
    }
}

/// Converts an A8 bitmap to LCD16 (`grayToRGB16` per pixel), matching lines 1901-1912.
pub fn copy_a8_to_lcd16(
    src: &[u8],
    src_row_bytes: usize,
    width: usize,
    height: usize,
    dst: &mut [u8],
    dst_row_bytes: usize,
) {
    for y in 0..height {
        let srow = &src[y * src_row_bytes..y * src_row_bytes + width];
        let drow = &mut dst[y * dst_row_bytes..y * dst_row_bytes + width * 2];
        for x in 0..width {
            let val = gray_to_rgb16(srow[x]);
            let bytes = val.to_ne_bytes();
            drow[x * 2] = bytes[0];
            drow[x * 2 + 1] = bytes[1];
        }
    }
}

/// Applies A8 gamma preblend LUT in-place, matching lines 1923-1935.
pub fn apply_preblend_a8(
    buf: &mut [u8],
    row_bytes: usize,
    width: usize,
    height: usize,
    table_g: &[u8; 256],
) {
    for y in 0..height {
        let row = &mut buf[y * row_bytes..y * row_bytes + width];
        for px in row.iter_mut() {
            *px = table_g[*px as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_rgb16_exact() {
        assert_eq!(pack_888_to_rgb16(0xFF, 0xFF, 0xFF), 0xFFFF);
        assert_eq!(pack_888_to_rgb16(0x00, 0x00, 0x00), 0x0000);
        assert_eq!(pack_888_to_rgb16(0xFF, 0x00, 0x00), 0xF800);
        assert_eq!(pack_888_to_rgb16(0x00, 0xFF, 0x00), 0x07E0);
        assert_eq!(pack_888_to_rgb16(0x00, 0x00, 0xFF), 0x001F);
        assert_eq!(gray_to_rgb16(0x80), (16 << 11) | (32 << 5) | 16);
    }

    #[test]
    fn copy_mono_to_a8_and_bw() {
        let src = [0b1011_0100u8, 0b0100_0000u8];
        let mut a8 = [0u8; 10];
        assert!(copy_ft_bitmap(
            &src,
            0,
            2,
            FT_PIXEL_MODE_MONO,
            10,
            1,
            SK_MASK_FORMAT_A8,
            &mut a8,
            10,
            true
        ));
        assert_eq!(a8, [255, 0, 255, 255, 0, 255, 0, 0, 0, 255]);

        let mut bw = [0u8; 2];
        assert!(copy_ft_bitmap(
            &src,
            0,
            2,
            FT_PIXEL_MODE_MONO,
            10,
            1,
            SK_MASK_FORMAT_BW,
            &mut bw,
            2,
            true
        ));
        assert_eq!(bw, src);
    }

    #[test]
    fn copy_lcd_rgb_bgr_and_preblend() {
        let src = [0xF8u8, 0x00, 0x00, 0x00, 0xFC, 0x00];
        let mut dst = [0u8; 4];
        assert!(copy_ft_to_lcd16(
            &src,
            0,
            6,
            FT_PIXEL_MODE_LCD,
            2,
            1,
            false,
            None,
            None,
            None,
            &mut dst,
            4
        ));
        let p0 = u16::from_ne_bytes([dst[0], dst[1]]);
        let p1 = u16::from_ne_bytes([dst[2], dst[3]]);
        assert_eq!(p0, 0xF800);
        assert_eq!(p1, 0x07E0);

        // BGR reverses R and B
        assert!(copy_ft_to_lcd16(
            &src,
            0,
            6,
            FT_PIXEL_MODE_LCD,
            2,
            1,
            true,
            None,
            None,
            None,
            &mut dst,
            4
        ));
        let p0_bgr = u16::from_ne_bytes([dst[0], dst[1]]);
        assert_eq!(p0_bgr, 0x001F);

        // With LUT inversion
        let mut inv = [0u8; 256];
        for (i, slot) in inv.iter_mut().enumerate() {
            *slot = 255 - (i as u8);
        }
        assert!(copy_ft_to_lcd16(
            &src,
            0,
            6,
            FT_PIXEL_MODE_LCD,
            1,
            1,
            false,
            Some(&inv),
            Some(&inv),
            Some(&inv),
            &mut dst,
            4
        ));
        let p0_inv = u16::from_ne_bytes([dst[0], dst[1]]);
        assert_eq!(p0_inv, pack_888_to_rgb16(7, 255, 255));
    }

    #[test]
    fn copy_lcd_v_and_negative_pitch() {
        // 1 pixel wide, 1 pixel tall => 3 rows in LCD_V
        // Row 0 = R (0xF8), Row 1 = G (0x00), Row 2 = B (0xFF)
        let src = [0xF8u8, 0x00, 0xFF];
        let mut dst = [0u8; 2];
        assert!(copy_ft_to_lcd16(
            &src,
            0,
            1,
            FT_PIXEL_MODE_LCD_V,
            1,
            1,
            false,
            None,
            None,
            None,
            &mut dst,
            2
        ));
        assert_eq!(u16::from_ne_bytes(dst), 0xF81F);

        // Negative pitch: row 0 starts at index 2, pitch = -1 => R=0xFF, G=0x00, B=0xF8
        assert!(copy_ft_to_lcd16(
            &src,
            2,
            -1,
            FT_PIXEL_MODE_LCD_V,
            1,
            1,
            true,
            None,
            None,
            None,
            &mut dst,
            2
        ));
        assert_eq!(u16::from_ne_bytes(dst), pack_888_to_rgb16(0xF8, 0x00, 0xFF));
    }

    #[test]
    fn copy_bgra_to_argb32_both_orders() {
        let src = [0x11u8, 0x22, 0x33, 0xFF]; // B=11, G=22, R=33, A=FF
        let mut dst_bgra = [0u8; 4];
        assert!(copy_ft_bitmap(
            &src,
            0,
            4,
            FT_PIXEL_MODE_BGRA,
            1,
            1,
            SK_MASK_FORMAT_ARGB32,
            &mut dst_bgra,
            4,
            true
        ));
        assert_eq!(u32::from_ne_bytes(dst_bgra), 0xFF33_2211);

        let mut dst_rgba = [0u8; 4];
        assert!(copy_ft_bitmap(
            &src,
            0,
            4,
            FT_PIXEL_MODE_BGRA,
            1,
            1,
            SK_MASK_FORMAT_ARGB32,
            &mut dst_rgba,
            4,
            false
        ));
        assert_eq!(u32::from_ne_bytes(dst_rgba), 0xFF11_2233);
    }

    #[test]
    fn pack_a8_to_a1_cutoff_at_64() {
        let src = [0u8, 63, 64, 255, 0, 128, 63, 64, 255, 0];
        let mut dst = [0u8; 2];
        pack_a8_to_a1(&src, 10, 10, 1, &mut dst, 2);
        // Bits: 0, 0, 1, 1, 0, 1, 0, 1 = 0b0011_0101; leftover: 1, 0 => 0b1000_0000
        assert_eq!(dst, [0b0011_0101, 0b1000_0000]);
    }

    #[test]
    fn copy_gray_mono_to_lcd16_and_preblend_a8() {
        let mono = [0b1010_0000u8];
        let mut lcd = [0u8; 8];
        assert!(copy_ft_bitmap(
            &mono,
            0,
            1,
            FT_PIXEL_MODE_MONO,
            4,
            1,
            SK_MASK_FORMAT_LCD16,
            &mut lcd,
            8,
            true
        ));
        assert_eq!(u16::from_ne_bytes([lcd[0], lcd[1]]), 0xFFFF);
        assert_eq!(u16::from_ne_bytes([lcd[2], lcd[3]]), 0x0000);
        assert_eq!(u16::from_ne_bytes([lcd[4], lcd[5]]), 0xFFFF);
        assert_eq!(u16::from_ne_bytes([lcd[6], lcd[7]]), 0x0000);

        let gray = [0x00u8, 0xFF, 0x80];
        let mut lcd2 = [0u8; 6];
        copy_a8_to_lcd16(&gray, 3, 3, 1, &mut lcd2, 6);
        assert_eq!(u16::from_ne_bytes([lcd2[0], lcd2[1]]), 0x0000);
        assert_eq!(u16::from_ne_bytes([lcd2[2], lcd2[3]]), 0xFFFF);
        assert_eq!(u16::from_ne_bytes([lcd2[4], lcd2[5]]), gray_to_rgb16(0x80));

        let mut a8 = [10u8, 20, 30, 0, 40, 50, 60, 0];
        let mut lut = [0u8; 256];
        for (i, slot) in lut.iter_mut().enumerate() {
            *slot = (i as u8).saturating_add(5);
        }
        apply_preblend_a8(&mut a8, 4, 3, 2, &lut);
        assert_eq!(a8, [15, 25, 35, 0, 45, 55, 65, 0]);
    }
}
