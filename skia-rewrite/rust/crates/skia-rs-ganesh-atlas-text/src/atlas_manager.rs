//! Safe Rust port of `src/gpu/ganesh/text/GrAtlasManager.cpp` and `src/gpu/ganesh/text/GrAtlasManager.h`.

use crate::atlas_text_op::DISTANCE_FIELD_INSET;
use skia_rs_color::masks::{MaskInfo, Masks};
use skia_rs_gpu_text::{format_from_sk_glyph, GpuMaskFormat};
use skia_rs_text::MaskFormat as SkMaskFormat;

/// Mirrors `GrAtlasManager::resolveMaskFormat`.
#[inline]
pub const fn resolve_mask_format(format: GpuMaskFormat, supports_bgr565: bool) -> GpuMaskFormat {
    if matches!(format, GpuMaskFormat::A565) && !supports_bgr565 {
        GpuMaskFormat::Argb
    } else {
        format
    }
}

/// Mirrors `GrAtlasManager::resolveFormatAndPadding`.
#[inline]
pub const fn resolve_format_and_padding(
    format: GpuMaskFormat,
    src_padding: i32,
    supports_bgr565: bool,
    support_bilerp_atlas: bool,
) -> (GpuMaskFormat, i32) {
    let padding = if src_padding == 0 && support_bilerp_atlas {
        1
    } else {
        src_padding
    };
    (resolve_mask_format(format, supports_bgr565), padding)
}

/// Layout plan for packing a glyph into a temporary normalized buffer in
/// `GrAtlasManager::addGlyphToAtlas`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GlyphPackPlan {
    pub valid: bool,
    pub padding: i32,
    pub width: i32,
    pub height: i32,
    pub bpp: i32,
    pub row_bytes: i32,
    pub total_bytes: usize,
    pub dst_offset: usize,
}

/// Validates `src_padding` and computes padded glyph buffer dimensions.
/// Mirrors `GrAtlasManager::addGlyphToAtlas` validation & sizing.
pub const fn plan_glyph_pack(
    glyph_width: i32,
    glyph_height: i32,
    src_padding: i32,
    is_sdf: bool,
    expected_mask_format: GpuMaskFormat,
) -> GlyphPackPlan {
    let padding = match src_padding {
        0 => 0,
        1 => 1,
        DISTANCE_FIELD_INSET => {
            debug_assert!(is_sdf);
            0
        }
        _ => {
            return GlyphPackPlan {
                valid: false,
                padding: 0,
                width: 0,
                height: 0,
                bpp: 0,
                row_bytes: 0,
                total_bytes: 0,
                dst_offset: 0,
            };
        }
    };

    let width = glyph_width + 2 * padding;
    let height = glyph_height + 2 * padding;
    if width <= 2 * src_padding || height <= 2 * src_padding {
        return GlyphPackPlan {
            valid: false,
            padding,
            width,
            height,
            bpp: 0,
            row_bytes: 0,
            total_bytes: 0,
            dst_offset: 0,
        };
    }

    let bpp = expected_mask_format.bytes_per_pixel() as i32;
    let row_bytes = width * bpp;
    let total_bytes = (height as usize) * (row_bytes as usize);
    let dst_offset = if padding > 0 {
        (row_bytes + bpp) as usize
    } else {
        0
    };

    GlyphPackPlan {
        valid: true,
        padding,
        width,
        height,
        bpp,
        row_bytes,
        total_bytes,
        dst_offset,
    }
}

/// Expands 1-bit-per-pixel MSB-first bitmap rows into 8-bit (`0x00` or `0xFF`) rows.
/// Mirrors `expand_bits<uint8_t>` in `GrAtlasManager.cpp`.
pub fn expand_bits_u8(
    dst: &mut [u8],
    src: &[u8],
    width: i32,
    height: i32,
    dst_row_bytes: usize,
    src_row_bytes: usize,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let w = width as usize;
    let h = height as usize;
    for y in 0..h {
        let mut row_writes_left = w;
        let mut s_idx = y * src_row_bytes;
        let mut d_idx = y * dst_row_bytes;
        while row_writes_left > 0 {
            let mask = src[s_idx];
            s_idx += 1;
            for bit in (0..8).rev() {
                if row_writes_left == 0 {
                    break;
                }
                dst[d_idx] = if (mask & (1u8 << bit)) != 0 { 0xFF } else { 0x00 };
                d_idx += 1;
                row_writes_left -= 1;
            }
        }
    }
}

/// Expands 1-bit-per-pixel MSB-first bitmap rows into 16-bit (`0x0000` or `0xFFFF`) rows.
/// Mirrors `expand_bits<uint16_t>` in `GrAtlasManager.cpp`.
pub fn expand_bits_u16(
    dst: &mut [u8],
    src: &[u8],
    width: i32,
    height: i32,
    dst_row_bytes: usize,
    src_row_bytes: usize,
) {
    if width <= 0 || height <= 0 {
        return;
    }
    let w = width as usize;
    let h = height as usize;
    for y in 0..h {
        let mut row_writes_left = w;
        let mut s_idx = y * src_row_bytes;
        let mut d_idx = y * dst_row_bytes;
        while row_writes_left > 0 {
            let mask = src[s_idx];
            s_idx += 1;
            for bit in (0..8).rev() {
                if row_writes_left == 0 {
                    break;
                }
                let val: u16 = if (mask & (1u8 << bit)) != 0 { 0xFFFF } else { 0x0000 };
                dst[d_idx..d_idx + 2].copy_from_slice(&val.to_ne_bytes());
                d_idx += 2;
                row_writes_left -= 1;
            }
        }
    }
}

/// Packs a 4-component RGBA color into a `GrColor` (`uint32_t`).
#[inline]
const fn gr_color_pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    #[cfg(target_endian = "big")]
    {
        ((r as u32) << 24) | ((g as u32) << 16) | ((b as u32) << 8) | (a as u32)
    }
    #[cfg(not(target_endian = "big"))]
    {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16) | ((a as u32) << 24)
    }
}

/// Mirrors `get_packed_glyph_image` in `GrAtlasManager.cpp`.
pub fn pack_glyph_image(
    src: &[u8],
    width: i32,
    height: i32,
    src_row_bytes: usize,
    src_sk_mask_format: u8,
    expected_mask_format: GpuMaskFormat,
    dst: &mut [u8],
    dst_row_bytes: usize,
    bgra_is_native: bool,
) -> bool {
    if width <= 0 || height <= 0 {
        return true;
    }
    let w = width as usize;
    let h = height as usize;
    let mask_format = format_from_sk_glyph(src_sk_mask_format);

    if mask_format == expected_mask_format {
        if src_sk_mask_format != SkMaskFormat::BW as u8 {
            if src_row_bytes != dst_row_bytes {
                let bpp = expected_mask_format.bytes_per_pixel();
                let copy_len = w * bpp;
                for y in 0..h {
                    let s0 = y * src_row_bytes;
                    let d0 = y * dst_row_bytes;
                    dst[d0..d0 + copy_len].copy_from_slice(&src[s0..s0 + copy_len]);
                }
            } else {
                let total = dst_row_bytes * h;
                dst[..total].copy_from_slice(&src[..total]);
            }
            true
        } else {
            match expected_mask_format {
                GpuMaskFormat::A8 => {
                    expand_bits_u8(dst, src, width, height, dst_row_bytes, src_row_bytes);
                    true
                }
                GpuMaskFormat::A565 => {
                    expand_bits_u16(dst, src, width, height, dst_row_bytes, src_row_bytes);
                    true
                }
                GpuMaskFormat::Argb => false,
            }
        }
    } else if mask_format == GpuMaskFormat::A565 && expected_mask_format == GpuMaskFormat::Argb {
        // RGB565 -> RGBA8888 (or BGRA-swizzled when kN32 == kBGRA_8888)
        let masks = Masks {
            red: MaskInfo {
                mask: 0b1111_1000_0000_0000,
                shift: 11,
                size: 5,
            },
            green: MaskInfo {
                mask: 0b0000_0111_1110_0000,
                shift: 5,
                size: 6,
            },
            blue: MaskInfo {
                mask: 0b0000_0000_0001_1111,
                shift: 0,
                size: 5,
            },
            alpha: MaskInfo {
                mask: 0,
                shift: 0,
                size: 0,
            },
        };
        let mut s_off = 0usize;
        for y in 0..h {
            let mut d_off = y * dst_row_bytes;
            for _ in 0..w {
                let color565 = u16::from_ne_bytes([src[s_off], src[s_off + 1]]) as u32;
                let r = masks.get_red(color565);
                let g = masks.get_green(color565);
                let b = masks.get_blue(color565);
                let color8888 = if bgra_is_native {
                    gr_color_pack_rgba(b, g, r, 0xFF)
                } else {
                    gr_color_pack_rgba(r, g, b, 0xFF)
                };
                dst[d_off..d_off + 4].copy_from_slice(&color8888.to_ne_bytes());
                s_off += 2;
                d_off += 4;
            }
        }
        true
    } else {
        false
    }
}

/// Full padded glyph packing helper: zeroes padding border if `padding > 0` and packs the glyph
/// at `plan.dst_offset`.
pub fn pack_padded_glyph_image(
    src: &[u8],
    glyph_width: i32,
    glyph_height: i32,
    src_row_bytes: usize,
    src_sk_mask_format: u8,
    expected_mask_format: GpuMaskFormat,
    plan: &GlyphPackPlan,
    dst_full: &mut [u8],
    bgra_is_native: bool,
) -> bool {
    if !plan.valid || dst_full.len() < plan.total_bytes {
        return false;
    }
    if plan.padding > 0 {
        dst_full[..plan.total_bytes].fill(0);
    }
    pack_glyph_image(
        src,
        glyph_width,
        glyph_height,
        src_row_bytes,
        src_sk_mask_format,
        expected_mask_format,
        &mut dst_full[plan.dst_offset..plan.total_bytes],
        plan.row_bytes as usize,
        bgra_is_native,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_format_and_padding_rules() {
        assert_eq!(
            resolve_format_and_padding(GpuMaskFormat::A565, 0, false, true),
            (GpuMaskFormat::Argb, 1)
        );
        assert_eq!(
            resolve_format_and_padding(GpuMaskFormat::A565, 0, true, false),
            (GpuMaskFormat::A565, 0)
        );
        assert_eq!(
            resolve_format_and_padding(GpuMaskFormat::A8, 2, true, true),
            (GpuMaskFormat::A8, 2)
        );
    }

    #[test]
    fn pack_bw_to_a8_and_a565() {
        // 10-pixel wide BW row: 0b1010_0101, 0b1100_0000
        let src = [0b1010_0101u8, 0b1100_0000u8];
        let mut dst_a8 = [0u8; 10];
        assert!(pack_glyph_image(
            &src,
            10,
            1,
            2,
            SkMaskFormat::BW as u8,
            GpuMaskFormat::A8,
            &mut dst_a8,
            10,
            false
        ));
        assert_eq!(
            dst_a8,
            [0xFF, 0, 0xFF, 0, 0, 0xFF, 0, 0xFF, 0xFF, 0xFF]
        );

        let mut dst_565 = [0u8; 20];
        // FormatFromSkGlyph(BW) == A8, so pack_glyph_image(BW, A565) returns false (unreachable in Skia)
        assert!(!pack_glyph_image(
            &src,
            10,
            1,
            2,
            SkMaskFormat::BW as u8,
            GpuMaskFormat::A565,
            &mut dst_565,
            20,
            false
        ));
        // Direct expand_bits_u16 helper expands MSB-first bits to 0xFFFF / 0x0000
        expand_bits_u16(&mut dst_565, &src, 10, 1, 20, 2);
        assert_eq!(u16::from_ne_bytes([dst_565[0], dst_565[1]]), 0xFFFF);
        assert_eq!(u16::from_ne_bytes([dst_565[2], dst_565[3]]), 0x0000);
        assert_eq!(u16::from_ne_bytes([dst_565[18], dst_565[19]]), 0xFFFF);
    }

    #[test]
    fn pack_565_to_argb_with_and_without_bgra() {
        // Pure red in RGB565: 0xF800
        let src = 0xF800u16.to_ne_bytes();
        let mut dst_rgba = [0u8; 4];
        assert!(pack_glyph_image(
            &src,
            1,
            1,
            2,
            SkMaskFormat::LCD16 as u8,
            GpuMaskFormat::Argb,
            &mut dst_rgba,
            4,
            false
        ));
        assert_eq!(u32::from_ne_bytes(dst_rgba), gr_color_pack_rgba(255, 0, 0, 255));

        let mut dst_bgra = [0u8; 4];
        assert!(pack_glyph_image(
            &src,
            1,
            1,
            2,
            SkMaskFormat::LCD16 as u8,
            GpuMaskFormat::Argb,
            &mut dst_bgra,
            4,
            true
        ));
        // Swizzled red into blue channel
        assert_eq!(u32::from_ne_bytes(dst_bgra), gr_color_pack_rgba(0, 0, 255, 255));
    }

    #[test]
    fn padded_pack_zeroes_border() {
        let plan = plan_glyph_pack(2, 2, 1, false, GpuMaskFormat::A8);
        assert!(plan.valid);
        assert_eq!((plan.width, plan.height, plan.row_bytes, plan.total_bytes, plan.dst_offset), (4, 4, 4, 16, 5));
        let src = [1u8, 2, 3, 4];
        let mut dst = [0xEEu8; 16];
        assert!(pack_padded_glyph_image(
            &src,
            2,
            2,
            2,
            SkMaskFormat::A8 as u8,
            GpuMaskFormat::A8,
            &plan,
            &mut dst,
            false
        ));
        assert_eq!(
            dst,
            [
                0, 0, 0, 0,
                0, 1, 2, 0,
                0, 3, 4, 0,
                0, 0, 0, 0,
            ]
        );
    }
}
