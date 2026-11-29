//! Safe Rust port of `src/gpu/DataUtils.cpp` and `src/gpu/DataUtils.h`.

use skia_rs_bitmap::mipmap::compute_level_count;
use skia_rs_color::color::{
    color_get_b, color_get_g, color_get_r, mul_div_255_round, Color, Color4f,
};
use skia_rs_geometry::ISize;

/// Mirror of `SkTextureCompressionType`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextureCompressionType {
    None = 0,
    ETC2RGB8Unorm = 1,
    BC1RGB8Unorm = 2,
    BC1RGBA8Unorm = 3,
}

impl TextureCompressionType {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::ETC2RGB8Unorm),
            2 => Some(Self::BC1RGB8Unorm),
            3 => Some(Self::BC1RGBA8Unorm),
            _ => None,
        }
    }
}

const ETC1_BLOCK_SIZE: usize = 8;
const DIFF_BIT: u32 = 0x2;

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

#[inline]
const fn extend_5_to_8_bits(b: i32) -> i32 {
    let c = b & 0x1f;
    (c << 3) | (c >> 2)
}

#[inline]
fn test_table_entry(
    r_orig: i32,
    g_orig: i32,
    b_orig: i32,
    r8: i32,
    g8: i32,
    b8: i32,
    table: usize,
    offset: usize,
) -> i32 {
    let m = ETC1_MODIFIER_TABLES[table][offset];
    let r = (r8 + m).clamp(0, 255);
    let g = (g8 + m).clamp(0, 255);
    let b = (b8 + m).clamp(0, 255);
    (r_orig - r).abs() + (g_orig - g).abs() + (b_orig - b).abs()
}

/// Encodes a solid-color ETC1 block as 8 bytes matching `create_etc1_block`.
pub fn create_etc1_block(col: Color) -> [u8; 8] {
    let r_orig = color_get_r(col) as i32;
    let g_orig = color_get_g(col) as i32;
    let b_orig = color_get_b(col) as i32;

    let r5 = mul_div_255_round(31, r_orig as u32) as i32;
    let g5 = mul_div_255_round(31, g_orig as u32) as i32;
    let b5 = mul_div_255_round(31, b_orig as u32) as i32;

    let r8 = extend_5_to_8_bits(r5);
    let g8 = extend_5_to_8_bits(g5);
    let b8 = extend_5_to_8_bits(b5);

    let mut high: u32 = ((r5 as u32) << 27) | ((g5 as u32) << 19) | ((b5 as u32) << 11) | DIFF_BIT;
    let mut low: u32 = 0;

    let mut best_table_index = 0usize;
    let mut best_pixel_index = 0usize;
    let mut best_so_far = 1024i32;

    for table_index in 0..8 {
        for pixel_index in 0..4 {
            let score = test_table_entry(
                r_orig,
                g_orig,
                b_orig,
                r8,
                g8,
                b8,
                table_index,
                pixel_index,
            );
            if best_so_far > score {
                best_so_far = score;
                best_table_index = table_index;
                best_pixel_index = pixel_index;
            }
        }
    }

    high |= ((best_table_index as u32) << 5) | ((best_table_index as u32) << 2);

    if (best_pixel_index & 0x1) != 0 {
        low |= 0xFFFF;
    }
    if (best_pixel_index & 0x2) != 0 {
        low |= 0xFFFF_0000;
    }

    let h = high.swap_bytes().to_ne_bytes();
    let l = low.swap_bytes().to_ne_bytes();
    [h[0], h[1], h[2], h[3], l[0], l[1], l[2], l[3]]
}

#[inline]
const fn num_4x4_blocks(size: i32) -> i32 {
    ((size + 3) & !3) >> 2
}

#[inline]
const fn to_565(col: Color) -> u16 {
    let r5 = mul_div_255_round(31, color_get_r(col));
    let g6 = mul_div_255_round(63, color_get_g(col));
    let b5 = mul_div_255_round(31, color_get_b(col));
    ((r5 << 11) | (g6 << 5) | b5) as u16
}

/// Encodes a solid-color BC1 block as 8 bytes matching `create_BC1_block`.
pub fn create_bc1_block(col0: Color, col1: Color) -> [u8; 8] {
    let c0 = to_565(col0);
    let c1 = to_565(col1);
    debug_assert!(c0 <= c1);
    let indices: u32 = if col0 == 0 { 0xFFFF_FFFF } else { 0 };
    let b0 = c0.to_ne_bytes();
    let b1 = c1.to_ne_bytes();
    let bi = indices.to_ne_bytes();
    [b0[0], b0[1], b1[0], b1[1], bi[0], bi[1], bi[2], bi[3]]
}

/// Exact port of `skgpu::NumCompressedBlocks`.
pub const fn num_compressed_blocks(
    compression: TextureCompressionType,
    base_dimensions: ISize,
) -> usize {
    match compression {
        TextureCompressionType::None => {
            (base_dimensions.width as isize * base_dimensions.height as isize) as usize
        }
        TextureCompressionType::ETC2RGB8Unorm
        | TextureCompressionType::BC1RGB8Unorm
        | TextureCompressionType::BC1RGBA8Unorm => {
            let bw = num_4x4_blocks(base_dimensions.width);
            let bh = num_4x4_blocks(base_dimensions.height);
            (bw * bh) as usize
        }
    }
}

/// Exact port of `skgpu::CompressedRowBytes`.
pub const fn compressed_row_bytes(compression: TextureCompressionType, width: i32) -> usize {
    match compression {
        TextureCompressionType::None => 0,
        TextureCompressionType::ETC2RGB8Unorm
        | TextureCompressionType::BC1RGB8Unorm
        | TextureCompressionType::BC1RGBA8Unorm => {
            (num_4x4_blocks(width) as usize) * ETC1_BLOCK_SIZE
        }
    }
}

/// Exact port of `skgpu::CompressedDimensionsInBlocks`.
pub const fn compressed_dimensions_in_blocks(
    compression: TextureCompressionType,
    base_dimensions: ISize,
) -> ISize {
    match compression {
        TextureCompressionType::None => base_dimensions,
        TextureCompressionType::ETC2RGB8Unorm
        | TextureCompressionType::BC1RGB8Unorm
        | TextureCompressionType::BC1RGBA8Unorm => ISize {
            width: num_4x4_blocks(base_dimensions.width),
            height: num_4x4_blocks(base_dimensions.height),
        },
    }
}

/// Exact port of `skgpu::CompressedDimensions`.
pub const fn compressed_dimensions(
    compression: TextureCompressionType,
    base_dimensions: ISize,
) -> ISize {
    match compression {
        TextureCompressionType::None => base_dimensions,
        TextureCompressionType::ETC2RGB8Unorm
        | TextureCompressionType::BC1RGB8Unorm
        | TextureCompressionType::BC1RGBA8Unorm => {
            let b = compressed_dimensions_in_blocks(compression, base_dimensions);
            ISize {
                width: 4 * b.width,
                height: 4 * b.height,
            }
        }
    }
}

/// Computes the exact total compressed byte size across mip levels (matching `SkCompressedDataSize`).
pub fn total_compressed_data_size(
    compression: TextureCompressionType,
    mut dimensions: ISize,
    mipmapped: bool,
) -> usize {
    if matches!(compression, TextureCompressionType::None) {
        return 0;
    }
    let num_mip_levels = if mipmapped {
        compute_level_count(dimensions.width, dimensions.height) + 1
    } else {
        1
    };
    let mut total = 0usize;
    for _ in 0..num_mip_levels {
        let blocks = num_compressed_blocks(compression, dimensions);
        total += blocks * ETC1_BLOCK_SIZE;
        dimensions = ISize {
            width: (dimensions.width / 2).max(1),
            height: (dimensions.height / 2).max(1),
        };
    }
    total
}

/// Exact port of `skgpu::FillInCompressedData`.
pub fn fill_in_compressed_data(
    compression: TextureCompressionType,
    mut dimensions: ISize,
    mipmapped: bool,
    dst: &mut [u8],
    color4f: Color4f,
) {
    let num_mip_levels = if mipmapped {
        compute_level_count(dimensions.width, dimensions.height) + 1
    } else {
        1
    };

    let col = color4f.to_sk_color();
    let block = match compression {
        TextureCompressionType::ETC2RGB8Unorm => create_etc1_block(col),
        TextureCompressionType::BC1RGB8Unorm | TextureCompressionType::BC1RGBA8Unorm => {
            create_bc1_block(col, col)
        }
        TextureCompressionType::None => return,
    };

    let mut offset = 0usize;
    for _ in 0..num_mip_levels {
        let num_blocks = num_compressed_blocks(compression, dimensions);
        let level_size = num_blocks * ETC1_BLOCK_SIZE;
        for chunk in dst[offset..offset + level_size].chunks_exact_mut(ETC1_BLOCK_SIZE) {
            chunk.copy_from_slice(&block);
        }
        offset += level_size;
        dimensions = ISize {
            width: (dimensions.width / 2).max(1),
            height: (dimensions.height / 2).max(1),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compressed_sizing_and_blocks() {
        let sz = |width, height| ISize { width, height };
        assert_eq!(
            compressed_dimensions(TextureCompressionType::ETC2RGB8Unorm, sz(1, 1)),
            sz(4, 4)
        );
        assert_eq!(
            compressed_dimensions(TextureCompressionType::ETC2RGB8Unorm, sz(5, 8)),
            sz(8, 8)
        );
        assert_eq!(
            num_compressed_blocks(TextureCompressionType::BC1RGB8Unorm, sz(5, 8)),
            4
        );
        assert_eq!(
            compressed_row_bytes(TextureCompressionType::BC1RGBA8Unorm, 5),
            16
        );
        assert_eq!(
            compressed_row_bytes(TextureCompressionType::None, 5),
            0
        );
    }

    #[test]
    fn fill_compressed_mipmapped_etc2_and_bc1() {
        let dims = ISize { width: 8, height: 8 };
        // 8x8 -> 4 blocks, 4x4 -> 1 block, 2x2 -> 1 block, 1x1 -> 1 block = 7 blocks = 56 bytes
        let sz = total_compressed_data_size(TextureCompressionType::ETC2RGB8Unorm, dims, true);
        assert_eq!(sz, 56);
        let mut buf = vec![0u8; sz];
        fill_in_compressed_data(
            TextureCompressionType::ETC2RGB8Unorm,
            dims,
            true,
            &mut buf,
            Color4f::new(1.0, 0.0, 0.0, 1.0),
        );
        // All 7 blocks should be identical
        for i in 1..7 {
            assert_eq!(&buf[0..8], &buf[i * 8..(i + 1) * 8]);
        }

        // BC1 transparent block has all indices 0xFFFFFFFF
        let mut bc1 = vec![0u8; 8];
        fill_in_compressed_data(
            TextureCompressionType::BC1RGBA8Unorm,
            ISize { width: 4, height: 4 },
            false,
            &mut bc1,
            Color4f::new(0.0, 0.0, 0.0, 0.0),
        );
        assert_eq!(&bc1[4..8], &[0xFF, 0xFF, 0xFF, 0xFF]);
    }
}
