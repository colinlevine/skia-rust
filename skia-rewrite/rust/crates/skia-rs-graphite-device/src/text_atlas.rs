//! Safe Rust port of `text/GlyphData.cpp`, `text/TextAtlasManager.cpp`, and `text/TextStrike.cpp`.

use std::collections::HashMap;

use skia_rs_color::masks::{MaskInfo, Masks};
use skia_rs_geometry::ISize;
use skia_rs_gpu_text::{format_from_sk_glyph, GpuMaskFormat, PackedGpuGlyphId};

use crate::{isize_new, prev_log2_usize};

/// Matches `SkMask::Format::kBW_Format` (`src/core/SkMask.h`).
pub const SK_MASK_FORMAT_BW: u8 = 0;
/// Matches `SkMask::Format::kLCD16_Format` (`src/core/SkMask.h`).
pub const SK_MASK_FORMAT_LCD16: u8 = 4;

/// Maximum atlas texture dimension (`TextAtlasManager::AtlasConfig::kMaxAtlasDim`).
pub const MAX_TEXT_ATLAS_DIM: i32 = 2048;

/// Matches `SK_DistanceFieldInset` (`src/core/SkDistanceFieldGen.h`).
pub const DISTANCE_FIELD_INSET: i32 = 2;

/// Exact port of `TextAtlasManager::AtlasConfig` (`text/TextAtlasManager.cpp`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TextAtlasConfig {
    pub argb_dimensions: ISize,
    pub max_texture_size: i32,
}

impl TextAtlasConfig {
    /// Exact port of `AtlasConfig::AtlasConfig(int maxTextureSize, size_t maxBytes)`.
    pub fn new(max_texture_size: i32, mut max_bytes: usize) -> Self {
        const ARGB_DIMENSIONS: [ISize; 6] = [
            ISize { width: 256, height: 256 },   // maxBytes < 2^19
            ISize { width: 512, height: 256 },   // 2^19 <= maxBytes < 2^20
            ISize { width: 512, height: 512 },   // 2^20 <= maxBytes < 2^21
            ISize { width: 1024, height: 512 },  // 2^21 <= maxBytes < 2^22
            ISize { width: 1024, height: 1024 }, // 2^22 <= maxBytes < 2^23
            ISize { width: 2048, height: 1024 }, // 2^23 <= maxBytes
        ];

        max_bytes >>= 18;
        let index = if max_bytes > 0 {
            prev_log2_usize(max_bytes).clamp(0, (ARGB_DIMENSIONS.len() - 1) as i32) as usize
        } else {
            0
        };

        let dim = ARGB_DIMENSIONS[index];
        Self {
            argb_dimensions: isize_new(
                dim.width.min(max_texture_size),
                dim.height.min(max_texture_size),
            ),
            max_texture_size: max_texture_size.min(MAX_TEXT_ATLAS_DIM),
        }
    }

    /// Exact port of `AtlasConfig::atlasDimensions(MaskFormat)`.
    pub fn atlas_dimensions(&self, mask_format: GpuMaskFormat) -> ISize {
        if mask_format == GpuMaskFormat::A8 {
            isize_new(
                (2 * self.argb_dimensions.width).min(self.max_texture_size),
                (2 * self.argb_dimensions.height).min(self.max_texture_size),
            )
        } else {
            self.argb_dimensions
        }
    }

    /// Exact port of `AtlasConfig::plotDimensions(MaskFormat)`.
    pub fn plot_dimensions(&self, mask_format: GpuMaskFormat) -> ISize {
        if mask_format == GpuMaskFormat::A8 {
            let atlas_dims = self.atlas_dimensions(mask_format);
            let plot_width = if atlas_dims.width >= 2048 { 512 } else { 256 };
            let plot_height = if atlas_dims.height >= 2048 { 512 } else { 256 };
            isize_new(plot_width, plot_height)
        } else {
            isize_new(256, 256)
        }
    }
}

/// Exact port of `TextAtlasManager` multitexturing capability check.
#[inline]
pub const fn allow_text_multitexturing(
    allow_multiple_atlas_textures: bool,
    float_is_32_bits: bool,
    integer_support: bool,
) -> bool {
    allow_multiple_atlas_textures && (float_is_32_bits || integer_support)
}

/// Exact port of `TextAtlasManager::resolveMaskFormat`.
#[inline]
pub const fn resolve_mask_format(format: GpuMaskFormat, rgb565_supported: bool) -> GpuMaskFormat {
    if matches!(format, GpuMaskFormat::A565) && !rgb565_supported {
        GpuMaskFormat::Argb
    } else {
        format
    }
}

/// Exact port of glyph padding & padded dimension calculation in `TextAtlasManager::addGlyphToAtlas`.
/// Returns `Some((padding, padded_width, padded_height))` or `None` if invalid.
#[inline]
pub fn compute_glyph_atlas_padding_and_size(
    src_padding: i32,
    is_sdf: bool,
    glyph_width: i32,
    glyph_height: i32,
) -> Option<(i32, i32, i32)> {
    let padding = match src_padding {
        0 => 0,
        1 => 1,
        DISTANCE_FIELD_INSET if is_sdf => 0,
        _ => return None,
    };
    let width = glyph_width + 2 * padding;
    let height = glyph_height + 2 * padding;
    if width <= 2 * src_padding || height <= 2 * src_padding {
        return None;
    }
    Some((padding, width, height))
}

/// Exact port of `expand_bits<uint8_t>` in `TextAtlasManager.cpp`.
pub fn expand_bits_u8(
    dst: &mut [u8],
    src: &[u8],
    width: usize,
    height: usize,
    dst_row_bytes: usize,
    src_row_bytes: usize,
) {
    for y in 0..height {
        let mut row_writes_left = width;
        let s_row = &src[y * src_row_bytes..];
        let d_row = &mut dst[y * dst_row_bytes..];
        let mut s_idx = 0usize;
        let mut d_idx = 0usize;
        while row_writes_left > 0 {
            let mask = s_row[s_idx];
            s_idx += 1;
            let mut bit = 7i32;
            while bit >= 0 && row_writes_left > 0 {
                d_row[d_idx] = if (mask & (1u8 << bit)) != 0 { 0xFF } else { 0 };
                d_idx += 1;
                bit -= 1;
                row_writes_left -= 1;
            }
        }
    }
}

/// Exact port of `expand_bits<uint16_t>` in `TextAtlasManager.cpp`.
pub fn expand_bits_u16(
    dst: &mut [u8],
    src: &[u8],
    width: usize,
    height: usize,
    dst_row_bytes: usize,
    src_row_bytes: usize,
) {
    for y in 0..height {
        let mut row_writes_left = width;
        let s_row = &src[y * src_row_bytes..];
        let d_row = &mut dst[y * dst_row_bytes..];
        let mut s_idx = 0usize;
        let mut d_off = 0usize;
        while row_writes_left > 0 {
            let mask = s_row[s_idx];
            s_idx += 1;
            let mut bit = 7i32;
            while bit >= 0 && row_writes_left > 0 {
                let val: u16 = if (mask & (1u8 << bit)) != 0 { 0xFFFF } else { 0 };
                let bytes = val.to_ne_bytes();
                d_row[d_off] = bytes[0];
                d_row[d_off + 1] = bytes[1];
                d_off += 2;
                bit -= 1;
                row_writes_left -= 1;
            }
        }
    }
}

/// Exact port of `get_packed_glyph_image` in `TextAtlasManager.cpp`.
pub fn pack_glyph_image(
    src: &[u8],
    glyph_width: usize,
    glyph_height: usize,
    src_row_bytes: usize,
    glyph_mask_format: u8,
    expected_mask_format: GpuMaskFormat,
    dst: &mut [u8],
    dst_row_bytes: usize,
    bgra_is_native: bool,
) -> bool {
    let mask_format = format_from_sk_glyph(glyph_mask_format);
    if mask_format == expected_mask_format {
        if glyph_mask_format != SK_MASK_FORMAT_BW {
            if src_row_bytes != dst_row_bytes {
                let bpp = expected_mask_format.bytes_per_pixel();
                let copy_bytes = glyph_width * bpp;
                for y in 0..glyph_height {
                    dst[y * dst_row_bytes..y * dst_row_bytes + copy_bytes]
                        .copy_from_slice(&src[y * src_row_bytes..y * src_row_bytes + copy_bytes]);
                }
            } else {
                let total = dst_row_bytes * glyph_height;
                dst[..total].copy_from_slice(&src[..total]);
            }
            true
        } else {
            match expected_mask_format {
                GpuMaskFormat::A8 => {
                    expand_bits_u8(dst, src, glyph_width, glyph_height, dst_row_bytes, src_row_bytes);
                    true
                }
                GpuMaskFormat::A565 => {
                    expand_bits_u16(dst, src, glyph_width, glyph_height, dst_row_bytes, src_row_bytes);
                    true
                }
                GpuMaskFormat::Argb => false,
            }
        }
    } else if mask_format == GpuMaskFormat::A565 && expected_mask_format == GpuMaskFormat::Argb {
        const MASKS: Masks = Masks {
            red: MaskInfo { mask: 0b1111_1000_0000_0000, shift: 11, size: 5 },
            green: MaskInfo { mask: 0b0000_0111_1110_0000, shift: 5, size: 6 },
            blue: MaskInfo { mask: 0b0000_0000_0001_1111, shift: 0, size: 5 },
            alpha: MaskInfo { mask: 0, shift: 0, size: 0 },
        };
        let mut s_off = 0usize;
        for y in 0..glyph_height {
            let mut d_off = y * dst_row_bytes;
            for _x in 0..glyph_width {
                let color565 = u16::from_ne_bytes([src[s_off], src[s_off + 1]]) as u32;
                let r = MASKS.get_red(color565) as u32;
                let g = MASKS.get_green(color565) as u32;
                let b = MASKS.get_blue(color565) as u32;
                let color8888 = if bgra_is_native {
                    b | (g << 8) | (r << 16) | (0xFF << 24)
                } else {
                    r | (g << 8) | (b << 16) | (0xFF << 24)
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

/// Packed instance record matching `GlyphData::fillInstanceData` (`text/GlyphData.cpp`).
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GlyphInstanceData {
    pub size_u: u16,
    pub size_v: u16,
    pub uv_u: u16,
    pub uv_v: u16,
    pub left: f32,
    pub top: f32,
    pub page_index: u16,
    pub flags: u16,
    pub strike_to_source_scale: f32,
    pub depth: f32,
    pub ssbo_index: u32,
}

/// Computes `GlyphInstanceData` from atlas UVs `[al, at, ar, ab]` and position `[left, top]`.
#[inline]
pub const fn pack_glyph_instance(
    uvs: [u16; 4],
    left_top: [f32; 2],
    flags: u16,
    ssbo_index: u32,
    depth: f32,
) -> GlyphInstanceData {
    let [al, at, ar, ab] = uvs;
    GlyphInstanceData {
        size_u: ar.wrapping_sub(al),
        size_v: ab.wrapping_sub(at),
        uv_u: al & 0x1FFF,
        uv_v: at,
        left: left_top[0],
        top: left_top[1],
        page_index: al >> 13,
        flags,
        strike_to_source_scale: 1.0,
        depth,
        ssbo_index,
    }
}

/// Pure-Rust glyph strike table matching `TextStrike` (`text/TextStrike.cpp`).
#[derive(Default, Debug)]
pub struct SafeTextStrike {
    entries: HashMap<PackedGpuGlyphId, usize>,
    memory_used: usize,
}

impl SafeTextStrike {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns existing entry index or allocates a new entry index and accounts `entry_byte_size`.
    pub fn get_or_insert(&mut self, id: PackedGpuGlyphId, entry_byte_size: usize) -> (usize, bool) {
        if let Some(&idx) = self.entries.get(&id) {
            return (idx, false);
        }
        let idx = self.entries.len();
        self.entries.insert(id, idx);
        self.memory_used += entry_byte_size;
        (idx, true)
    }

    #[inline]
    pub fn memory_used(&self) -> usize {
        self.memory_used
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_atlas_config_dimensions() {
        let cfg_small = TextAtlasConfig::new(2048, 0);
        assert_eq!(cfg_small.atlas_dimensions(GpuMaskFormat::Argb), isize_new(256, 256));
        assert_eq!(cfg_small.atlas_dimensions(GpuMaskFormat::A8), isize_new(512, 512));
        assert_eq!(cfg_small.plot_dimensions(GpuMaskFormat::A8), isize_new(256, 256));

        let cfg_large = TextAtlasConfig::new(4096, 8 * 1024 * 1024);
        assert_eq!(cfg_large.atlas_dimensions(GpuMaskFormat::Argb), isize_new(2048, 1024));
        assert_eq!(cfg_large.atlas_dimensions(GpuMaskFormat::A8), isize_new(2048, 2048));
        assert_eq!(cfg_large.plot_dimensions(GpuMaskFormat::A8), isize_new(512, 512));
        assert_eq!(cfg_large.plot_dimensions(GpuMaskFormat::Argb), isize_new(256, 256));
    }

    #[test]
    fn mask_format_resolution_and_padding() {
        assert_eq!(resolve_mask_format(GpuMaskFormat::A565, false), GpuMaskFormat::Argb);
        assert_eq!(resolve_mask_format(GpuMaskFormat::A565, true), GpuMaskFormat::A565);
        assert_eq!(compute_glyph_atlas_padding_and_size(0, false, 10, 12), Some((0, 10, 12)));
        assert_eq!(compute_glyph_atlas_padding_and_size(1, false, 10, 12), Some((1, 12, 14)));
        assert_eq!(compute_glyph_atlas_padding_and_size(2, true, 16, 16), Some((0, 16, 16)));
        assert_eq!(compute_glyph_atlas_padding_and_size(2, false, 16, 16), None);
        assert_eq!(compute_glyph_atlas_padding_and_size(4, true, 16, 16), None);
    }

    #[test]
    fn bw_expansion_and_565_to_argb() {
        // 1-bit BW 0b1010_0000 for 4x1 -> [0xFF, 0x00, 0xFF, 0x00]
        let bw = [0b1010_0000u8];
        let mut out_a8 = [0u8; 4];
        assert!(pack_glyph_image(
            &bw,
            4,
            1,
            1,
            SK_MASK_FORMAT_BW,
            GpuMaskFormat::A8,
            &mut out_a8,
            4,
            false
        ));
        assert_eq!(out_a8, [0xFF, 0x00, 0xFF, 0x00]);

        // RGB565 pure red (0xF800) -> RGBA (255, 0, 0, 255)
        let red565 = 0xF800u16.to_ne_bytes();
        let mut out_rgba = [0u8; 4];
        assert!(pack_glyph_image(
            &red565,
            1,
            1,
            2,
            SK_MASK_FORMAT_LCD16,
            GpuMaskFormat::Argb,
            &mut out_rgba,
            4,
            false
        ));
        let packed = u32::from_ne_bytes(out_rgba);
        assert_eq!(packed, 0xFF00_00FF);
    }

    #[test]
    fn glyph_instance_and_strike() {
        let inst = pack_glyph_instance([(2 << 13) | 100, 200, (2 << 13) | 120, 230], [5.0, 6.0], 3, 7, 0.5);
        assert_eq!(inst.size_u, 20);
        assert_eq!(inst.size_v, 30);
        assert_eq!(inst.uv_u, 100);
        assert_eq!(inst.uv_v, 200);
        assert_eq!(inst.page_index, 2);

        let mut strike = SafeTextStrike::new();
        let id = PackedGpuGlyphId::new(42, GpuMaskFormat::A8, 1, false);
        assert_eq!(strike.get_or_insert(id, 32), (0, true));
        assert_eq!(strike.get_or_insert(id, 32), (0, false));
        assert_eq!(strike.memory_used(), 32);
    }
}
