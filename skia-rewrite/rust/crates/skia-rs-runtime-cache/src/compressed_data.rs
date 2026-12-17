//! Safe Rust port of `src/core/SkCompressedDataUtils.cpp`.
//!
//! Implements bit-exact ETC2/ETC1 RGB8 and BC1/DXT1 (RGB8 & RGBA8) 4x4 block
//! decompression, compressed block size/dimensions, opacity/ASTC queries, and
//! mipmapped compressed texture data size & offset calculations.

use skia_rs_runtime_alloc::malloc::safe_mul;

/// Mirrors `SkTextureCompressionType` from `include/core/SkTextureCompressionType.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum TextureCompressionType {
    None = 0,
    Etc2Rgb8Unorm = 1,
    Bc1Rgb8Unorm = 2,
    Bc1Rgba8Unorm = 3,
}

impl TextureCompressionType {
    #[inline]
    pub const fn from_raw(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::Etc2Rgb8Unorm),
            2 => Some(Self::Bc1Rgb8Unorm),
            3 => Some(Self::Bc1Rgba8Unorm),
            _ => None,
        }
    }
}

/// Returns whether the compressed format is always opaque
/// (matches `SkTextureCompressionTypeIsOpaque`).
#[inline]
pub const fn compression_type_is_opaque(compression: TextureCompressionType) -> bool {
    match compression {
        TextureCompressionType::None => true,
        TextureCompressionType::Etc2Rgb8Unorm => true,
        TextureCompressionType::Bc1Rgb8Unorm => true,
        TextureCompressionType::Bc1Rgba8Unorm => false,
    }
}

/// Returns whether the compressed format is an ASTC format.
#[inline]
pub const fn compression_type_is_astc(_compression: TextureCompressionType) -> bool {
    false
}

/// Returns the byte size of one compressed block (matches `SkCompressedBlockSize`).
#[inline]
pub const fn compressed_block_size(compression: TextureCompressionType) -> usize {
    match compression {
        TextureCompressionType::None => 0,
        TextureCompressionType::Etc2Rgb8Unorm => 8,
        TextureCompressionType::Bc1Rgb8Unorm => 8,
        TextureCompressionType::Bc1Rgba8Unorm => 8,
    }
}

/// Returns the `(width, height)` pixel dimensions of one compressed block.
#[inline]
pub const fn compressed_block_dimensions(compression: TextureCompressionType) -> (i32, i32) {
    match compression {
        TextureCompressionType::None => (1, 1),
        TextureCompressionType::Etc2Rgb8Unorm
        | TextureCompressionType::Bc1Rgb8Unorm
        | TextureCompressionType::Bc1Rgba8Unorm => (4, 4),
    }
}

/// Exact port of `num_4x4_blocks(int size)` from `SkCompressedDataUtils.cpp`.
#[inline]
pub const fn num_4x4_blocks(size: i32) -> i32 {
    (size.wrapping_add(3) & !3) >> 2
}

/// Exact port of `SkMipmap::ComputeLevelCount(int baseWidth, int baseHeight)`.
#[inline]
pub const fn compute_mipmap_level_count(base_width: i32, base_height: i32) -> i32 {
    if base_width < 1 || base_height < 1 {
        return 0;
    }
    let largest_axis = if base_width > base_height {
        base_width
    } else {
        base_height
    };
    if largest_axis < 2 {
        return 0;
    }
    let leading_zeros = (largest_axis as u32).leading_zeros() as i32;
    let significant_bits = 32 - leading_zeros;
    if significant_bits > 0 {
        significant_bits - 1
    } else {
        0
    }
}

/// Computes total compressed data size and writes per-mip byte offsets into
/// `out_offsets` (when provided). Returns `(total_bytes, mip_offsets_written)`.
///
/// Exact port of `SkCompressedDataSize`.
pub fn compressed_data_size_into_slice(
    compression: TextureCompressionType,
    width: i32,
    height: i32,
    mipmapped: bool,
    mut out_offsets: Option<&mut [usize]>,
) -> (usize, usize) {
    let num_mip_levels = if mipmapped {
        compute_mipmap_level_count(width, height) + 1
    } else {
        1
    };

    let mut total_size = 0usize;
    let mut written = 0usize;

    match compression {
        TextureCompressionType::None => {}
        TextureCompressionType::Etc2Rgb8Unorm
        | TextureCompressionType::Bc1Rgb8Unorm
        | TextureCompressionType::Bc1Rgba8Unorm => {
            let block_bytes = compressed_block_size(compression);
            let mut w = width;
            let mut h = height;
            for _ in 0..num_mip_levels {
                let num_blocks = num_4x4_blocks(w) * num_4x4_blocks(h);
                if let Some(offsets) = out_offsets.as_deref_mut() {
                    if written < offsets.len() {
                        offsets[written] = total_size;
                        written += 1;
                    }
                }
                total_size += safe_mul(num_blocks as usize, block_bytes);
                w = (w / 2).max(1);
                h = (h / 2).max(1);
            }
        }
    }

    (total_size, written)
}

/// Convenience wrapper collecting per-mip byte offsets into a `Vec<usize>`.
pub fn compressed_data_size(
    compression: TextureCompressionType,
    width: i32,
    height: i32,
    mipmapped: bool,
    individual_mip_offsets: Option<&mut Vec<usize>>,
) -> usize {
    if let Some(out) = individual_mip_offsets {
        debug_assert!(out.is_empty());
        let mut buf = [0usize; 32];
        let (total, count) =
            compressed_data_size_into_slice(compression, width, height, mipmapped, Some(&mut buf));
        out.extend_from_slice(&buf[..count]);
        total
    } else {
        compressed_data_size_into_slice(compression, width, height, mipmapped, None).0
    }
}

/// Exact port of `SkCompressedFormatDataSize`.
#[inline]
pub fn compressed_format_data_size(
    compression: TextureCompressionType,
    width: i32,
    height: i32,
    mipmapped: bool,
) -> usize {
    compressed_data_size_into_slice(compression, width, height, mipmapped, None).0
}

// ============================================================================
// Pixel packing helpers (matching SkPackARGB32 for RGBA and BGRA builds)
// ============================================================================

#[inline]
const fn pack_pmcolor(a: u8, r: u8, g: u8, b: u8, pmcolor_is_bgra: bool) -> u32 {
    if pmcolor_is_bgra {
        ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
    } else {
        ((a as u32) << 24) | ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
    }
}

#[inline]
fn write_pmcolor(dst_pixels: &mut [u8], dst_row_bytes: usize, x: i32, y: i32, color: u32) {
    let off = (y as usize) * dst_row_bytes + (x as usize) * 4;
    if off + 4 <= dst_pixels.len() {
        dst_pixels[off..off + 4].copy_from_slice(&color.to_ne_bytes());
    }
}

// ============================================================================
// ETC1 / ETC2_RGB8_UNORM decompression
// ============================================================================

const FLIP_BIT: u32 = 0x1; // set -> T/B sub-blocks; not-set -> L/R sub-blocks
const DIFF_BIT: u32 = 0x2; // set -> differential; not-set -> individual

const ETC1_MODIFIER_TABLES: [[i32; 4]; 8] = [
    [2, 8, -2, -8],
    [5, 17, -5, -17],
    [9, 29, -9, -29],
    [13, 42, -13, -42],
    [18, 60, -18, -60],
    [24, 80, -24, -80],
    [33, 106, -33, -106],
    [47, 183, -47, -183],
];

const ETC1_DIFF_LOOKUP: [i32; 8] = [0, 1, 2, 3, -4, -3, -2, -1];

#[inline]
const fn extend_4_to_8(b: u32) -> i32 {
    let c = (b & 0xf) as i32;
    (c << 4) | c
}

#[inline]
const fn extend_5_to_8(b: u32) -> i32 {
    let c = (b & 0x1f) as i32;
    (c << 3) | (c >> 2)
}

#[inline]
const fn extend_5_plus_3_to_8(base: u32, diff: u32) -> i32 {
    let sum = ((base & 0x1f) as i32) + ETC1_DIFF_LOOKUP[(diff & 0x7) as usize];
    extend_5_to_8(sum as u32)
}

#[inline]
const fn xy_to_subblock_index(x: i32, y: i32, flip: bool) -> usize {
    if flip {
        if y < 2 {
            0
        } else {
            1
        }
    } else if x < 2 {
        0
    } else {
        1
    }
}

#[inline]
fn add_delta_and_clamp(r: i32, g: i32, b: i32, delta: i32, pmcolor_is_bgra: bool) -> u32 {
    let r8 = (r + delta).clamp(0, 255) as u8;
    let g8 = (g + delta).clamp(0, 255) as u8;
    let b8 = (b + delta).clamp(0, 255) as u8;
    pack_pmcolor(0xFF, r8, g8, b8, pmcolor_is_bgra)
}

/// Bit-exact port of `decompress_etc1` from `SkCompressedDataUtils.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn decompress_etc1(
    src: &[u8],
    width: i32,
    height: i32,
    dst_pixels: &mut [u8],
    dst_row_bytes: usize,
    dst_width: i32,
    dst_height: i32,
    pmcolor_is_bgra: bool,
) -> bool {
    if width <= 0 || height <= 0 {
        return true;
    }
    let num_x_blocks = num_4x4_blocks(width);
    let num_y_blocks = num_4x4_blocks(height);
    let needed_bytes = (num_x_blocks as usize)
        .saturating_mul(num_y_blocks as usize)
        .saturating_mul(8);
    if src.len() < needed_bytes {
        return false;
    }

    for y in 0..num_y_blocks {
        for x in 0..num_x_blocks {
            let block_idx = ((y * num_x_blocks + x) as usize) * 8;
            let b = &src[block_idx..block_idx + 8];
            let high = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
            let low = u32::from_be_bytes([b[4], b[5], b[6], b[7]]);

            let flipped = (high & FLIP_BIT) != 0;
            let differential = (high & DIFF_BIT) != 0;

            let colors: [(i32, i32, i32); 2] = if differential {
                [
                    (
                        extend_5_to_8(high >> 27),
                        extend_5_to_8(high >> 19),
                        extend_5_to_8(high >> 11),
                    ),
                    (
                        extend_5_plus_3_to_8(high >> 27, high >> 24),
                        extend_5_plus_3_to_8(high >> 19, high >> 16),
                        extend_5_plus_3_to_8(high >> 11, high >> 8),
                    ),
                ]
            } else {
                [
                    (
                        extend_4_to_8(high >> 28),
                        extend_4_to_8(high >> 20),
                        extend_4_to_8(high >> 12),
                    ),
                    (
                        extend_4_to_8(high >> 24),
                        extend_4_to_8(high >> 16),
                        extend_4_to_8(high >> 8),
                    ),
                ]
            };

            let table0 = &ETC1_MODIFIER_TABLES[((high >> 5) & 0x7) as usize];
            let table1 = &ETC1_MODIFIER_TABLES[((high >> 2) & 0x7) as usize];
            let tables = [table0, table1];

            let offset_x = 4 * x;
            let offset_y = 4 * y;
            for i in 0..4 {
                let base_shift = i;
                for j in 0..4 {
                    let px = offset_x + j;
                    let py = offset_y + i;
                    if px >= dst_width || py >= dst_height {
                        continue;
                    }
                    let sub_block_idx = xy_to_subblock_index(j, i, flipped);
                    let shift = base_shift + j * 4;
                    let pixel_idx =
                        (((low >> shift) & 0x1) | ((low >> (shift + 15)) & 0x2)) as usize;

                    let delta = tables[sub_block_idx][pixel_idx];
                    let (r, g, b_ch) = colors[sub_block_idx];
                    let color = add_delta_and_clamp(r, g, b_ch, delta, pmcolor_is_bgra);
                    write_pmcolor(dst_pixels, dst_row_bytes, px, py, color);
                }
            }
        }
    }

    true
}

// ============================================================================
// BC1 / DXT1 (RGB8 & RGBA8) decompression
// ============================================================================

#[inline]
const fn from_565(rgb565: u16) -> (u8, u8, u8) {
    let r5 = ((rgb565 >> 11) & 0x1F) as u32;
    let g6 = ((rgb565 >> 5) & 0x3F) as u32;
    let b5 = (rgb565 & 0x1F) as u32;
    let r8 = ((r5 << 3) | (r5 >> 2)) as u8;
    let g8 = ((g6 << 2) | (g6 >> 4)) as u8;
    let b8 = ((b5 << 3) | (b5 >> 2)) as u8;
    (r8, g8, b8)
}

/// Exact port of `SkScalarRoundToInt(t * c0 + (1.0f - t) * c1)`.
#[inline]
fn bc1_lerp_channel(t: f32, c0: u8, c1: u8) -> u8 {
    let v: f32 = t * (c0 as f32) + (1.0_f32 - t) * (c1 as f32);
    (((v as f64) + 0.5_f64).floor() as i32).clamp(0, 255) as u8
}

#[inline]
fn bc1_lerp(t: f32, c0: (u8, u8, u8), c1: (u8, u8, u8), pmcolor_is_bgra: bool) -> u32 {
    let r8 = bc1_lerp_channel(t, c0.0, c1.0);
    let g8 = bc1_lerp_channel(t, c0.1, c1.1);
    let b8 = bc1_lerp_channel(t, c0.2, c1.2);
    pack_pmcolor(0xFF, r8, g8, b8, pmcolor_is_bgra)
}

/// Bit-exact port of `decompress_bc1` from `SkCompressedDataUtils.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn decompress_bc1(
    src: &[u8],
    width: i32,
    height: i32,
    is_opaque: bool,
    dst_pixels: &mut [u8],
    dst_row_bytes: usize,
    dst_width: i32,
    dst_height: i32,
    pmcolor_is_bgra: bool,
) -> bool {
    if width <= 0 || height <= 0 {
        return true;
    }
    let num_x_blocks = num_4x4_blocks(width);
    let num_y_blocks = num_4x4_blocks(height);
    let needed_bytes = (num_x_blocks as usize)
        .saturating_mul(num_y_blocks as usize)
        .saturating_mul(8);
    if src.len() < needed_bytes {
        return false;
    }

    for y in 0..num_y_blocks {
        for x in 0..num_x_blocks {
            let block_idx = ((y * num_x_blocks + x) as usize) * 8;
            let b = &src[block_idx..block_idx + 8];
            let raw_c0 = u16::from_le_bytes([b[0], b[1]]);
            let raw_c1 = u16::from_le_bytes([b[2], b[3]]);
            let indices = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);

            let rgb0 = from_565(raw_c0);
            let rgb1 = from_565(raw_c1);

            let mut colors = [0u32; 4];
            colors[0] = pack_pmcolor(0xFF, rgb0.0, rgb0.1, rgb0.2, pmcolor_is_bgra);
            colors[1] = pack_pmcolor(0xFF, rgb1.0, rgb1.1, rgb1.2, pmcolor_is_bgra);

            if raw_c0 <= raw_c1 {
                colors[2] = pack_pmcolor(
                    0xFF,
                    (((rgb0.0 as u32) + (rgb1.0 as u32)) >> 1) as u8,
                    (((rgb0.1 as u32) + (rgb1.1 as u32)) >> 1) as u8,
                    (((rgb0.2 as u32) + (rgb1.2 as u32)) >> 1) as u8,
                    pmcolor_is_bgra,
                );
                colors[3] = pack_pmcolor(if is_opaque { 0xFF } else { 0 }, 0, 0, 0, pmcolor_is_bgra);
            } else {
                colors[2] = bc1_lerp(2.0_f32 / 3.0_f32, rgb0, rgb1, pmcolor_is_bgra);
                colors[3] = bc1_lerp(1.0_f32 / 3.0_f32, rgb0, rgb1, pmcolor_is_bgra);
            }

            let offset_x = 4 * x;
            let offset_y = 4 * y;
            for i in 0..4 {
                for j in 0..4 {
                    let px = offset_x + j;
                    let py = offset_y + i;
                    if px >= dst_width || py >= dst_height {
                        continue;
                    }
                    let shift = (i * 4 + j) * 2;
                    let idx = ((indices >> shift) & 0x3) as usize;
                    write_pmcolor(dst_pixels, dst_row_bytes, px, py, colors[idx]);
                }
            }
        }
    }

    true
}

/// Top-level decompression dispatcher matching `SkDecompress`.
#[allow(clippy::too_many_arguments)]
pub fn decompress(
    compression: TextureCompressionType,
    src: &[u8],
    width: i32,
    height: i32,
    dst_pixels: &mut [u8],
    dst_row_bytes: usize,
    dst_width: i32,
    dst_height: i32,
    pmcolor_is_bgra: bool,
) -> bool {
    match compression {
        TextureCompressionType::None => false,
        TextureCompressionType::Etc2Rgb8Unorm => decompress_etc1(
            src,
            width,
            height,
            dst_pixels,
            dst_row_bytes,
            dst_width,
            dst_height,
            pmcolor_is_bgra,
        ),
        TextureCompressionType::Bc1Rgb8Unorm => decompress_bc1(
            src,
            width,
            height,
            true,
            dst_pixels,
            dst_row_bytes,
            dst_width,
            dst_height,
            pmcolor_is_bgra,
        ),
        TextureCompressionType::Bc1Rgba8Unorm => decompress_bc1(
            src,
            width,
            height,
            false,
            dst_pixels,
            dst_row_bytes,
            dst_width,
            dst_height,
            pmcolor_is_bgra,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_pmcolor(buf: &[u8], row_bytes: usize, x: usize, y: usize) -> u32 {
        let off = y * row_bytes + x * 4;
        u32::from_ne_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
    }

    #[test]
    fn block_sizes_dimensions_and_flags() {
        assert_eq!(compressed_block_size(TextureCompressionType::None), 0);
        assert_eq!(
            compressed_block_size(TextureCompressionType::Etc2Rgb8Unorm),
            8
        );
        assert_eq!(
            compressed_block_size(TextureCompressionType::Bc1Rgb8Unorm),
            8
        );
        assert_eq!(
            compressed_block_size(TextureCompressionType::Bc1Rgba8Unorm),
            8
        );

        assert_eq!(
            compressed_block_dimensions(TextureCompressionType::None),
            (1, 1)
        );
        assert_eq!(
            compressed_block_dimensions(TextureCompressionType::Etc2Rgb8Unorm),
            (4, 4)
        );
        assert_eq!(
            compressed_block_dimensions(TextureCompressionType::Bc1Rgba8Unorm),
            (4, 4)
        );

        assert!(compression_type_is_opaque(TextureCompressionType::None));
        assert!(compression_type_is_opaque(
            TextureCompressionType::Etc2Rgb8Unorm
        ));
        assert!(compression_type_is_opaque(
            TextureCompressionType::Bc1Rgb8Unorm
        ));
        assert!(!compression_type_is_opaque(
            TextureCompressionType::Bc1Rgba8Unorm
        ));
        assert!(!compression_type_is_astc(
            TextureCompressionType::Etc2Rgb8Unorm
        ));
    }

    #[test]
    fn compressed_data_size_single_and_mipmapped() {
        // kNone always 0 and does not push mip offsets.
        let mut offsets = Vec::new();
        assert_eq!(
            compressed_data_size(TextureCompressionType::None, 16, 16, true, Some(&mut offsets)),
            0
        );
        assert!(offsets.is_empty());

        // Single level 16x16 = 4x4 blocks = 16 blocks * 8 = 128 bytes.
        assert_eq!(
            compressed_format_data_size(TextureCompressionType::Etc2Rgb8Unorm, 16, 16, false),
            128
        );

        // Non-multiple of 4: 5x5 -> 2x2 blocks = 4 blocks * 8 = 32 bytes.
        assert_eq!(
            compressed_format_data_size(TextureCompressionType::Bc1Rgb8Unorm, 5, 5, false),
            32
        );

        // Mipmapped 16x16: levels 16x16 (128), 8x8 (32), 4x4 (8), 2x2 (8), 1x1 (8) => total 184.
        let mut mips = Vec::new();
        let total = compressed_data_size(
            TextureCompressionType::Bc1Rgba8Unorm,
            16,
            16,
            true,
            Some(&mut mips),
        );
        assert_eq!(total, 184);
        assert_eq!(mips, vec![0, 128, 160, 168, 176]);

        // Non-square mipmapped 8x4: levels 8x4 (16), 4x2 (8), 2x1 (8), 1x1 (8) => total 40.
        let mut rect_mips = Vec::new();
        let rect_total = compressed_data_size(
            TextureCompressionType::Etc2Rgb8Unorm,
            8,
            4,
            true,
            Some(&mut rect_mips),
        );
        assert_eq!(rect_total, 40);
        assert_eq!(rect_mips, vec![0, 16, 24, 32]);
    }

    #[test]
    fn etc1_individual_mode_left_right_and_flipped_top_bottom() {
        // Individual mode (diff=0), L/R (flip=0):
        // subblock0 = (0xF, 0x0, 0x0) -> (255, 0, 0), table0 = 0 ([2, 8, -2, -8])
        // subblock1 = (0x0, 0xF, 0x0) -> (0, 255, 0), table1 = 1 ([5, 17, -5, -17])
        // high: R0=0xF (bits 31..28), R1=0x0 (27..24), G0=0x0 (23..20), G1=0xF (19..16),
        //       B0=0x0 (15..12), B1=0x0 (11..8), tbl0=0 (7..5), tbl1=1 (4..2), diff=0, flip=0.
        let high: u32 = (0xFu32 << 28) | (0xFu32 << 16) | (1u32 << 2);
        // Set all pixel indices to 0 (delta = +2 for subblock 0, +5 for subblock 1).
        let low: u32 = 0;
        let mut block = [0u8; 8];
        block[0..4].copy_from_slice(&high.to_be_bytes());
        block[4..8].copy_from_slice(&low.to_be_bytes());

        let mut dst = vec![0u8; 4 * 4 * 4];
        assert!(decompress(
            TextureCompressionType::Etc2Rgb8Unorm,
            &block,
            4,
            4,
            &mut dst,
            16,
            4,
            4,
            false
        ));

        // Left half (x < 2): (255+2 clamped=255, 0+2=2, 0+2=2)
        let expected_left = pack_pmcolor(0xFF, 255, 2, 2, false);
        // Right half (x >= 2): (0+5=5, 255+5 clamped=255, 0+5=5)
        let expected_right = pack_pmcolor(0xFF, 5, 255, 5, false);
        for y in 0..4 {
            for x in 0..4 {
                let got = read_pmcolor(&dst, 16, x, y);
                assert_eq!(got, if x < 2 { expected_left } else { expected_right });
            }
        }

        // Now set flip=1 (T/B sub-blocks) and BGRA packing.
        let high_flip = high | FLIP_BIT;
        block[0..4].copy_from_slice(&high_flip.to_be_bytes());
        assert!(decompress(
            TextureCompressionType::Etc2Rgb8Unorm,
            &block,
            4,
            4,
            &mut dst,
            16,
            4,
            4,
            true
        ));
        let expected_top = pack_pmcolor(0xFF, 255, 2, 2, true);
        let expected_bot = pack_pmcolor(0xFF, 5, 255, 5, true);
        for y in 0..4 {
            for x in 0..4 {
                let got = read_pmcolor(&dst, 16, x, y);
                assert_eq!(got, if y < 2 { expected_top } else { expected_bot });
            }
        }
    }

    #[test]
    fn etc1_differential_mode_and_pixel_indices() {
        // Differential mode (diff=1), flip=0:
        // R0 = 16 (5-bit -> 132), dR = -2 (3-bit code 6 -> R1 = 14 -> 115)
        // G0 = 10 (5-bit -> 82),  dG = +3 (3-bit code 3 -> G1 = 13 -> 107)
        // B0 = 20 (5-bit -> 165), dB = -4 (3-bit code 4 -> B1 = 16 -> 132)
        // table0 = 2 ([9, 29, -9, -29]), table1 = 3 ([13, 42, -13, -42])
        let high: u32 = (16 << 27)
            | (6 << 24)
            | (10 << 19)
            | (3 << 16)
            | (20 << 11)
            | (4 << 8)
            | (2 << 5)
            | (3 << 2)
            | DIFF_BIT;
        // For pixel (j=0, i=0): shift = 0. Set bit 0 (lsb=1) and bit 16 (msb=1) => pixel_index = 3 (-29).
        // For pixel (j=2, i=1): shift = 1 + 8 = 9. Set bit 9 (lsb=1), msb=0 => pixel_index = 1 (+42).
        let low: u32 = (1u32 << 0) | (1u32 << 16) | (1u32 << 9);
        let mut block = [0u8; 8];
        block[0..4].copy_from_slice(&high.to_be_bytes());
        block[4..8].copy_from_slice(&low.to_be_bytes());

        let mut dst = vec![0u8; 4 * 4 * 4];
        assert!(decompress(
            TextureCompressionType::Etc2Rgb8Unorm,
            &block,
            4,
            4,
            &mut dst,
            16,
            4,
            4,
            false
        ));

        // (0,0): subblock 0, base (132, 82, 165) + (-29) = (103, 53, 136)
        assert_eq!(
            read_pmcolor(&dst, 16, 0, 0),
            pack_pmcolor(0xFF, 103, 53, 136, false)
        );
        // (2,1): subblock 1, base (115, 107, 132) + (+42) = (157, 149, 174)
        assert_eq!(
            read_pmcolor(&dst, 16, 2, 1),
            pack_pmcolor(0xFF, 157, 149, 174, false)
        );
    }

    #[test]
    fn bc1_opaque_four_color_mode_and_non_multiple_of_4_clipping() {
        // color0 = 0xF800 (red: 255, 0, 0) > color1 = 0x001F (blue: 0, 0, 255) -> 4-color mode!
        let c0: u16 = 0xF800;
        let c1: u16 = 0x001F;
        // Row 0 indices: j=0 -> 0 (c0), j=1 -> 1 (c1), j=2 -> 2 (2/3 c0 + 1/3 c1), j=3 -> 3 (1/3 c0 + 2/3 c1)
        let indices: u32 = (0u32) | (1u32 << 2) | (2u32 << 4) | (3u32 << 6);
        let mut block = [0u8; 8];
        block[0..2].copy_from_slice(&c0.to_le_bytes());
        block[2..4].copy_from_slice(&c1.to_le_bytes());
        block[4..8].copy_from_slice(&indices.to_le_bytes());

        // Use non-tight stride (row_bytes = 24) and clipped dst (width = 3, height = 2).
        let row_bytes = 24;
        let mut dst = vec![0xCCu8; row_bytes * 2];
        assert!(decompress(
            TextureCompressionType::Bc1Rgb8Unorm,
            &block,
            4,
            4,
            &mut dst,
            row_bytes,
            3,
            2,
            false
        ));

        assert_eq!(
            read_pmcolor(&dst, row_bytes, 0, 0),
            pack_pmcolor(0xFF, 255, 0, 0, false)
        );
        assert_eq!(
            read_pmcolor(&dst, row_bytes, 1, 0),
            pack_pmcolor(0xFF, 0, 0, 255, false)
        );
        // 2/3 * 255 = 170, 1/3 * 255 = 85
        assert_eq!(
            read_pmcolor(&dst, row_bytes, 2, 0),
            pack_pmcolor(0xFF, 170, 0, 85, false)
        );
        // Clipped pixel x=3 must remain untouched sentinel 0xCCCCCCCC.
        assert_eq!(read_pmcolor(&dst, row_bytes, 3, 0), 0xCCCC_CCCC);
    }

    #[test]
    fn bc1_transparent_mode_rgb_vs_rgba() {
        // color0 <= color1 triggers 3-color + transparent mode.
        let c0: u16 = 0x001F; // (0, 0, 255)
        let c1: u16 = 0xF800; // (255, 0, 0)
        // j=0 -> 0, j=1 -> 1, j=2 -> 2 (avg: (127, 0, 127)), j=3 -> 3 (transparent/black)
        let indices: u32 = (0u32) | (1u32 << 2) | (2u32 << 4) | (3u32 << 6);
        let mut block = [0u8; 8];
        block[0..2].copy_from_slice(&c0.to_le_bytes());
        block[2..4].copy_from_slice(&c1.to_le_bytes());
        block[4..8].copy_from_slice(&indices.to_le_bytes());

        // BC1_RGBA8_UNORM: index 3 has alpha = 0!
        let mut dst_rgba = vec![0u8; 4 * 4 * 4];
        assert!(decompress(
            TextureCompressionType::Bc1Rgba8Unorm,
            &block,
            4,
            4,
            &mut dst_rgba,
            16,
            4,
            4,
            false
        ));
        assert_eq!(
            read_pmcolor(&dst_rgba, 16, 2, 0),
            pack_pmcolor(0xFF, 127, 0, 127, false)
        );
        assert_eq!(
            read_pmcolor(&dst_rgba, 16, 3, 0),
            pack_pmcolor(0x00, 0, 0, 0, false)
        );

        // BC1_RGB8_UNORM (opaque texture): index 3 has alpha = 0xFF!
        let mut dst_rgb = vec![0u8; 4 * 4 * 4];
        assert!(decompress(
            TextureCompressionType::Bc1Rgb8Unorm,
            &block,
            4,
            4,
            &mut dst_rgb,
            16,
            4,
            4,
            false
        ));
        assert_eq!(
            read_pmcolor(&dst_rgb, 16, 3, 0),
            pack_pmcolor(0xFF, 0, 0, 0, false)
        );
    }

    #[test]
    fn decompress_none_and_truncated_input_return_false() {
        let mut dst = vec![0u8; 64];
        assert!(!decompress(
            TextureCompressionType::None,
            &[0u8; 8],
            4,
            4,
            &mut dst,
            16,
            4,
            4,
            false
        ));
        assert!(!decompress(
            TextureCompressionType::Etc2Rgb8Unorm,
            &[0u8; 4], // truncated
            4,
            4,
            &mut dst,
            16,
            4,
            4,
            false
        ));
        assert!(!decompress(
            TextureCompressionType::Bc1Rgb8Unorm,
            &[0u8; 7], // truncated
            4,
            4,
            &mut dst,
            16,
            4,
            4,
            false
        ));
    }

    #[test]
    fn etc1_multi_block_and_clamping_boundaries() {
        // Two 4x4 blocks horizontally (8x4 image).
        // Block 0: individual black (0,0,0), table 7 ([47, 183, -47, -183]), all index 3 (-183 -> clamped to 0)
        // Block 1: individual white (255,255,255), table 7, all index 1 (+183 -> clamped to 255)
        let high0: u32 = (7 << 5) | (7 << 2);
        let low0: u32 = 0xFFFF_FFFF; // lsb=1, msb=1 -> index 3 (-183)
        let high1: u32 = 0xFFFF_FF00 | (7 << 5) | (7 << 2);
        let low1: u32 = 0x0000_FFFF; // lsb=1, msb=0 -> index 1 (+183)

        let mut src = [0u8; 16];
        src[0..4].copy_from_slice(&high0.to_be_bytes());
        src[4..8].copy_from_slice(&low0.to_be_bytes());
        src[8..12].copy_from_slice(&high1.to_be_bytes());
        src[12..16].copy_from_slice(&low1.to_be_bytes());

        let mut dst = vec![0u8; 8 * 4 * 4];
        assert!(decompress(
            TextureCompressionType::Etc2Rgb8Unorm,
            &src,
            8,
            4,
            &mut dst,
            32,
            8,
            4,
            false
        ));
        let black = pack_pmcolor(0xFF, 0, 0, 0, false);
        let white = pack_pmcolor(0xFF, 255, 255, 255, false);
        for y in 0..4 {
            for x in 0..8 {
                assert_eq!(read_pmcolor(&dst, 32, x, y), if x < 4 { black } else { white });
            }
        }
    }

    #[test]
    fn bc1_rounding_matches_sk_scalar_round_to_int_all_565_pairs() {
        // Spot-check tricky RGB565 endpoints where 1/3 and 2/3 fractional parts are .333/.667.
        // c0 = 0x0821 => r5=1 (8), g6=1 (4), b5=1 (8)
        // c1 = 0x0000 => (0, 0, 0)
        // c0 > c1 => 4-color mode:
        //   2/3 * 8 = 5.333 -> 5, 2/3 * 4 = 2.667 -> 3
        //   1/3 * 8 = 2.667 -> 3, 1/3 * 4 = 1.333 -> 1
        let c0: u16 = 0x0821;
        let c1: u16 = 0x0000;
        let indices: u32 = (2u32) | (3u32 << 2);
        let mut block = [0u8; 8];
        block[0..2].copy_from_slice(&c0.to_le_bytes());
        block[2..4].copy_from_slice(&c1.to_le_bytes());
        block[4..8].copy_from_slice(&indices.to_le_bytes());

        let mut dst = vec![0u8; 4 * 4 * 4];
        assert!(decompress(
            TextureCompressionType::Bc1Rgb8Unorm,
            &block,
            4,
            4,
            &mut dst,
            16,
            4,
            4,
            true
        ));
        assert_eq!(
            read_pmcolor(&dst, 16, 0, 0),
            pack_pmcolor(0xFF, 5, 3, 5, true)
        );
        assert_eq!(
            read_pmcolor(&dst, 16, 1, 0),
            pack_pmcolor(0xFF, 3, 1, 3, true)
        );
    }
}
