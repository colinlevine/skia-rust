//! Safe Rust port of `src/gpu/ganesh/GrDataUtils.cpp`.

use crate::color_info::AlphaType;
use crate::types::GrColorType;
use skia_rs_gpu_shared::swizzle::Swizzle;

/// Matches `LumMode` in `src/gpu/ganesh/GrDataUtils.cpp`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LumMode {
    None = 0,
    ToRgb = 1,
    ToAlpha = 2,
}

/// Identifies the `SkRasterPipelineOp` load stage selected by `get_load_and_src_swizzle`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum LoadOp {
    LoadA8 = 0,
    LoadA16 = 1,
    Load565 = 2,
    Load4444 = 3,
    Load8888 = 4,
    LoadRg88 = 5,
    Load1010102 = 6,
    Load10x6 = 7,
    LoadAf16 = 8,
    LoadF16 = 9,
    LoadRg1616 = 10,
    Load16161616 = 11,
    LoadRf16 = 12,
    LoadRgf16 = 13,
    LoadF32 = 14,
    LoadR16 = 15,
}

/// Identifies the `SkRasterPipelineOp` store stage selected by `get_dst_swizzle_and_store`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum StoreOp {
    StoreA8 = 0,
    StoreA16 = 1,
    Store565 = 2,
    Store4444 = 3,
    Store8888 = 4,
    StoreRg88 = 5,
    Store1010102 = 6,
    Store10x6 = 7,
    StoreF16 = 8,
    StoreRg1616 = 9,
    Store16161616 = 10,
    StoreRf16 = 11,
    StoreRgf16 = 12,
    StoreAf16 = 13,
    StoreF32 = 14,
    StoreR16 = 15,
}

/// Load plan returned by `get_load_and_src_swizzle`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LoadPlan {
    pub op: LoadOp,
    pub swizzle: Swizzle,
    pub is_normalized: bool,
    pub is_srgb: bool,
}

/// Store plan returned by `get_dst_swizzle_and_store`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StorePlan {
    pub op: StoreOp,
    pub swizzle: Swizzle,
    pub lum_mode: LumMode,
    pub is_normalized: bool,
    pub is_srgb: bool,
}

/// Checked `SkSafeMath::alignUpNonPow2(x, alignment)`.
#[inline]
fn checked_align_up_non_pow2(x: usize, alignment: usize) -> Option<usize> {
    if alignment == 0 {
        return None;
    }
    let rem = x % alignment;
    if rem == 0 {
        Some(x)
    } else {
        x.checked_add(alignment - rem)
    }
}

/// Exact port of `GrComputeCombinedBufferSize` in `src/gpu/ganesh/GrDataUtils.cpp`.
/// Returns `Some((total_size, mip_offsets))` on success, or `None` on overflow/invalid args.
pub fn compute_combined_buffer_size(
    bytes_per_pixel: usize,
    base_width: i32,
    base_height: i32,
    mip_level_count: i32,
    row_alignment: usize,
) -> Option<(usize, Vec<usize>)> {
    if mip_level_count < 1 || bytes_per_pixel == 0 || row_alignment == 0 {
        return None;
    }
    if row_alignment % bytes_per_pixel != 0 {
        return None;
    }
    if base_width < 0 || base_height < 0 {
        return None;
    }

    let mut offsets = Vec::with_capacity(mip_level_count as usize);
    let mut combined: usize = 0;
    let mut w = base_width;
    let mut h = base_height;

    for _ in 0..mip_level_count {
        offsets.push(combined);
        let trim_rb = (w as usize).checked_mul(bytes_per_pixel)?;
        let aligned_rb = checked_align_up_non_pow2(trim_rb, row_alignment)?;
        let level_bytes = aligned_rb.checked_mul(h as usize)?;
        combined = combined.checked_add(level_bytes)?;

        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }

    Some((combined, offsets))
}

/// Exact port of `get_load_and_src_swizzle` in `src/gpu/ganesh/GrDataUtils.cpp`.
pub const fn get_load_and_src_swizzle(ct: GrColorType) -> Option<LoadPlan> {
    let rgba = Swizzle::RGBA();
    let (op, swizzle, is_normalized, is_srgb) = match ct {
        GrColorType::Alpha8 => (LoadOp::LoadA8, rgba, true, false),
        GrColorType::Alpha16 => (LoadOp::LoadA16, rgba, true, false),
        GrColorType::Bgr565 => (LoadOp::Load565, rgba, true, false),
        GrColorType::Rgb565 => (LoadOp::Load565, Swizzle::from_bytes(*b"bgr1"), true, false),
        GrColorType::Abgr4444 => (LoadOp::Load4444, rgba, true, false),
        GrColorType::Argb4444 => (LoadOp::Load4444, Swizzle::from_bytes(*b"bgra"), true, false),
        GrColorType::Bgra4444 => (LoadOp::Load4444, Swizzle::from_bytes(*b"gbar"), true, false),
        GrColorType::Rgba8888 => (LoadOp::Load8888, rgba, true, false),
        GrColorType::Rg88 => (LoadOp::LoadRg88, rgba, true, false),
        GrColorType::Rgba1010102 => (LoadOp::Load1010102, rgba, true, false),
        GrColorType::Bgra1010102 => (LoadOp::Load1010102, Swizzle::from_bytes(*b"bgra"), true, false),
        GrColorType::Rgb101010x => (LoadOp::Load1010102, Swizzle::from_bytes(*b"rgb1"), true, false),
        GrColorType::Rgba10x6 => (LoadOp::Load10x6, rgba, true, false),
        GrColorType::AlphaF16 => (LoadOp::LoadAf16, rgba, true, false),
        GrColorType::RgbaF16Clamped => (LoadOp::LoadF16, rgba, true, false),
        GrColorType::Rg1616 => (LoadOp::LoadRg1616, rgba, true, false),
        GrColorType::Rgba16161616 => (LoadOp::Load16161616, rgba, true, false),
        GrColorType::Rgba8888Srgb => (LoadOp::Load8888, rgba, true, true),
        GrColorType::RF16 => (LoadOp::LoadRf16, rgba, false, false),
        GrColorType::RgF16 => (LoadOp::LoadRgf16, rgba, false, false),
        GrColorType::RgbaF16 => (LoadOp::LoadF16, rgba, false, false),
        GrColorType::RgbF16F16F16x => (LoadOp::LoadF16, Swizzle::from_bytes(*b"rgb1"), false, false),
        GrColorType::RgbaF32 => (LoadOp::LoadF32, rgba, false, false),
        GrColorType::Alpha8xxx => (LoadOp::Load8888, Swizzle::from_bytes(*b"000r"), true, false),
        GrColorType::AlphaF32xxx => (LoadOp::LoadF32, Swizzle::from_bytes(*b"000r"), true, false),
        GrColorType::Gray8xxx => (LoadOp::Load8888, Swizzle::from_bytes(*b"rrr1"), true, false),
        GrColorType::Gray8 => (LoadOp::LoadA8, Swizzle::from_bytes(*b"aaa1"), true, false),
        GrColorType::R8xxx => (LoadOp::Load8888, Swizzle::from_bytes(*b"r001"), true, false),
        GrColorType::R8 => (LoadOp::LoadA8, Swizzle::from_bytes(*b"a001"), true, false),
        GrColorType::GrayAlpha88 => (LoadOp::LoadRg88, Swizzle::from_bytes(*b"rrrg"), true, false),
        GrColorType::Bgra8888 => (LoadOp::Load8888, Swizzle::from_bytes(*b"bgra"), true, false),
        GrColorType::Rgb888x => (LoadOp::Load8888, Swizzle::from_bytes(*b"rgb1"), true, false),
        GrColorType::Bgr888x => (LoadOp::Load8888, Swizzle::from_bytes(*b"bgr1"), true, false),
        GrColorType::R16 => (LoadOp::LoadR16, Swizzle::from_bytes(*b"r001"), true, false),
        GrColorType::Rgb888 | GrColorType::GrayF16 | GrColorType::Unknown => return None,
    };
    Some(LoadPlan { op, swizzle, is_normalized, is_srgb })
}

/// Exact port of `get_dst_swizzle_and_store` in `src/gpu/ganesh/GrDataUtils.cpp`.
pub const fn get_dst_swizzle_and_store(ct: GrColorType) -> Option<StorePlan> {
    let rgba = Swizzle::RGBA();
    let (op, swizzle, lum_mode, is_normalized, is_srgb) = match ct {
        GrColorType::Alpha8 => (StoreOp::StoreA8, rgba, LumMode::None, true, false),
        GrColorType::Alpha16 => (StoreOp::StoreA16, rgba, LumMode::None, true, false),
        GrColorType::Bgr565 => (StoreOp::Store565, rgba, LumMode::None, true, false),
        GrColorType::Rgb565 => {
            (StoreOp::Store565, Swizzle::from_bytes(*b"bgr1"), LumMode::None, true, false)
        }
        GrColorType::Abgr4444 => (StoreOp::Store4444, rgba, LumMode::None, true, false),
        GrColorType::Argb4444 => {
            (StoreOp::Store4444, Swizzle::from_bytes(*b"bgra"), LumMode::None, true, false)
        }
        GrColorType::Bgra4444 => {
            (StoreOp::Store4444, Swizzle::from_bytes(*b"argb"), LumMode::None, true, false)
        }
        GrColorType::Rgba8888 => (StoreOp::Store8888, rgba, LumMode::None, true, false),
        GrColorType::Rg88 => (StoreOp::StoreRg88, rgba, LumMode::None, true, false),
        GrColorType::Rgba1010102 => (StoreOp::Store1010102, rgba, LumMode::None, true, false),
        GrColorType::Bgra1010102 => {
            (StoreOp::Store1010102, Swizzle::from_bytes(*b"bgra"), LumMode::None, true, false)
        }
        GrColorType::Rgb101010x => {
            (StoreOp::Store1010102, Swizzle::from_bytes(*b"rgb1"), LumMode::None, true, false)
        }
        GrColorType::Rgba10x6 => (StoreOp::Store10x6, rgba, LumMode::None, true, false),
        GrColorType::RgbaF16Clamped => (StoreOp::StoreF16, rgba, LumMode::None, true, false),
        GrColorType::Rg1616 => (StoreOp::StoreRg1616, rgba, LumMode::None, true, false),
        GrColorType::Rgba16161616 => (StoreOp::Store16161616, rgba, LumMode::None, true, false),
        GrColorType::Rgba8888Srgb => (StoreOp::Store8888, rgba, LumMode::None, true, true),
        GrColorType::RF16 => (StoreOp::StoreRf16, rgba, LumMode::None, false, false),
        GrColorType::RgF16 => (StoreOp::StoreRgf16, rgba, LumMode::None, false, false),
        GrColorType::AlphaF16 => (StoreOp::StoreAf16, rgba, LumMode::None, false, false),
        GrColorType::RgbaF16 => (StoreOp::StoreF16, rgba, LumMode::None, false, false),
        GrColorType::RgbF16F16F16x => {
            (StoreOp::StoreF16, Swizzle::from_bytes(*b"rgb1"), LumMode::None, false, false)
        }
        GrColorType::RgbaF32 => (StoreOp::StoreF32, rgba, LumMode::None, false, false),
        GrColorType::Alpha8xxx => {
            (StoreOp::Store8888, Swizzle::from_bytes(*b"a000"), LumMode::None, true, false)
        }
        GrColorType::AlphaF32xxx => {
            (StoreOp::StoreF32, Swizzle::from_bytes(*b"a000"), LumMode::None, true, false)
        }
        GrColorType::Bgra8888 => {
            (StoreOp::Store8888, Swizzle::from_bytes(*b"bgra"), LumMode::None, true, false)
        }
        GrColorType::Rgb888x => {
            (StoreOp::Store8888, Swizzle::from_bytes(*b"rgb1"), LumMode::None, true, false)
        }
        GrColorType::Bgr888x => {
            (StoreOp::Store8888, Swizzle::from_bytes(*b"bgr1"), LumMode::None, true, false)
        }
        GrColorType::R8xxx => {
            (StoreOp::Store8888, Swizzle::from_bytes(*b"r001"), LumMode::None, true, false)
        }
        GrColorType::R8 => {
            (StoreOp::StoreA8, Swizzle::from_bytes(*b"agbr"), LumMode::None, true, false)
        }
        GrColorType::R16 => {
            (StoreOp::StoreR16, Swizzle::from_bytes(*b"r001"), LumMode::None, true, false)
        }
        GrColorType::GrayF16 => (StoreOp::StoreAf16, rgba, LumMode::ToAlpha, true, false),
        GrColorType::Gray8 => (StoreOp::StoreA8, rgba, LumMode::ToAlpha, true, false),
        GrColorType::GrayAlpha88 => {
            (StoreOp::StoreRg88, Swizzle::from_bytes(*b"ragb"), LumMode::ToRgb, true, false)
        }
        GrColorType::Gray8xxx => {
            (StoreOp::Store8888, Swizzle::from_bytes(*b"r000"), LumMode::ToRgb, true, false)
        }
        GrColorType::Rgb888 | GrColorType::Unknown => return None,
    };
    Some(StorePlan { op, swizzle, lum_mode, is_normalized, is_srgb })
}

/// Complete pipeline execution plan for `GrConvertPixels`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ConvertPixelsPlan {
    Invalid,
    /// `dst` is `Rgb888`: convert to temp `Rgb888x`, then pack 3 bytes per pixel.
    DstRgb888Pack,
    /// `src` is `Rgb888`: unpack 3 bytes per pixel to temp `Rgb888x`, then recurse.
    SrcRgb888Unpack,
    /// Identical color type & no alpha/CS conversion: direct memcpy (optionally flipped vertically).
    DirectCopy {
        tight_row_bytes: usize,
        flip_y: bool,
    },
    /// Raster pipeline conversion with exact stage selection.
    Pipeline {
        load_op: LoadOp,
        store_op: StoreOp,
        load_swizzle: Swizzle,
        store_swizzle: Swizzle,
        combined_swizzle: Swizzle,
        src_is_srgb: bool,
        dst_is_srgb: bool,
        alpha_or_cs_conversion: bool,
        has_conversion: bool,
        lum_mode: LumMode,
    },
}

/// Plans `GrConvertPixels` matching all branches of `src/gpu/ganesh/GrDataUtils.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn plan_convert_pixels(
    src_w: i32,
    src_h: i32,
    dst_w: i32,
    dst_h: i32,
    src_ct: GrColorType,
    dst_ct: GrColorType,
    src_at: AlphaType,
    dst_at: AlphaType,
    color_spaces_equal: bool,
    has_src_pixels: bool,
    has_dst_pixels: bool,
    flip_y: bool,
) -> ConvertPixelsPlan {
    if src_w <= 0 || src_h <= 0 || dst_w <= 0 || dst_h <= 0 {
        return ConvertPixelsPlan::Invalid;
    }
    if src_ct == GrColorType::Unknown || dst_ct == GrColorType::Unknown {
        return ConvertPixelsPlan::Invalid;
    }
    if !has_src_pixels || !has_dst_pixels || dst_w != src_w || dst_h != src_h {
        return ConvertPixelsPlan::Invalid;
    }
    if dst_ct == GrColorType::Rgb888 {
        return ConvertPixelsPlan::DstRgb888Pack;
    }
    if src_ct == GrColorType::Rgb888 {
        return ConvertPixelsPlan::SrcRgb888Unpack;
    }

    let premul = src_at == AlphaType::Unpremul && dst_at == AlphaType::Premul;
    let unpremul = src_at == AlphaType::Premul && dst_at == AlphaType::Unpremul;
    let alpha_or_cs_conversion = premul || unpremul || !color_spaces_equal;

    if src_ct == dst_ct && !alpha_or_cs_conversion {
        let tight_row_bytes = dst_ct.bytes_per_pixel() * (dst_w as usize);
        return ConvertPixelsPlan::DirectCopy { tight_row_bytes, flip_y };
    }

    let load = match get_load_and_src_swizzle(src_ct) {
        Some(p) => p,
        None => return ConvertPixelsPlan::Invalid,
    };
    let store = match get_dst_swizzle_and_store(dst_ct) {
        Some(p) => p,
        None => return ConvertPixelsPlan::Invalid,
    };

    let combined_swizzle = if alpha_or_cs_conversion {
        Swizzle::RGBA()
    } else {
        Swizzle::concat(load.swizzle, store.swizzle)
    };

    let mut has_conversion = alpha_or_cs_conversion || store.lum_mode != LumMode::None;
    let mut src_is_srgb = load.is_srgb;
    let mut dst_is_srgb = store.is_srgb;
    if src_is_srgb && dst_is_srgb && !has_conversion {
        src_is_srgb = false;
        dst_is_srgb = false;
    }
    has_conversion = has_conversion || src_is_srgb || dst_is_srgb;

    ConvertPixelsPlan::Pipeline {
        load_op: load.op,
        store_op: store.op,
        load_swizzle: load.swizzle,
        store_swizzle: store.swizzle,
        combined_swizzle,
        src_is_srgb,
        dst_is_srgb,
        alpha_or_cs_conversion,
        has_conversion,
        lum_mode: store.lum_mode,
    }
}

/// Safe Rust kernel packing `RGB_888x` (4 B/px) into `RGB_888` (3 B/px).
pub fn pack_rgb888x_to_rgb888(
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_rb: usize,
    width: usize,
    height: usize,
) {
    for y in 0..height {
        let s_row = &src[y * src_rb..];
        let d_row = &mut dst[y * dst_rb..];
        for x in 0..width {
            let s = x * 4;
            let d = x * 3;
            d_row[d..d + 3].copy_from_slice(&s_row[s..s + 3]);
        }
    }
}

/// Safe Rust kernel unpacking `RGB_888` (3 B/px) into `RGB_888x` (4 B/px, alpha = 0xFF).
pub fn unpack_rgb888_to_rgb888x(
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_rb: usize,
    width: usize,
    height: usize,
) {
    for y in 0..height {
        let s_row = &src[y * src_rb..];
        let d_row = &mut dst[y * dst_rb..];
        for x in 0..width {
            let s = x * 3;
            let d = x * 4;
            d_row[d..d + 3].copy_from_slice(&s_row[s..s + 3]);
            d_row[d + 3] = 0xFF;
        }
    }
}

/// Safe Rust direct row copy (with optional vertical flip).
pub fn copy_pixels_rows(
    src: &[u8],
    src_rb: usize,
    dst: &mut [u8],
    dst_rb: usize,
    tight_rb: usize,
    height: usize,
    flip_y: bool,
) {
    for y in 0..height {
        let dst_y = if flip_y { height - 1 - y } else { y };
        let s_off = y * src_rb;
        let d_off = dst_y * dst_rb;
        dst[d_off..d_off + tight_rb].copy_from_slice(&src[s_off..s_off + tight_rb]);
    }
}

/// Exact `SkColor4f::toBytes_RGBA` conversion for `GrClearImage` on `RGB_888`.
#[inline]
fn float_to_u8_clamped(v: f32) -> u8 {
    let clamped = if v <= 0.0 {
        0.0
    } else if v >= 1.0 {
        1.0
    } else {
        v
    };
    (clamped * 255.0 + 0.5) as u8
}

/// Safe Rust kernel for `GrClearImage` on `GrColorType::Rgb888`.
pub fn clear_rgb888_image(
    dst: &mut [u8],
    dst_rb: usize,
    width: usize,
    height: usize,
    color: [f32; 4],
) {
    let rgb = [
        float_to_u8_clamped(color[0]),
        float_to_u8_clamped(color[1]),
        float_to_u8_clamped(color[2]),
    ];
    for y in 0..height {
        let row = &mut dst[y * dst_rb..];
        for x in 0..width {
            let off = x * 3;
            row[off..off + 3].copy_from_slice(&rgb);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combined_buffer_size_mips() {
        let (total, offsets) = compute_combined_buffer_size(4, 16, 16, 5, 16).unwrap();
        assert_eq!(offsets, vec![0, 1024, 1280, 1344, 1376]);
        assert_eq!(total, 1392);
        assert!(compute_combined_buffer_size(4, 16, 16, 0, 16).is_none());
        assert!(compute_combined_buffer_size(4, 16, 16, 1, 6).is_none());
    }

    #[test]
    fn load_store_tables_and_srgb_elision() {
        let plan = plan_convert_pixels(
            8,
            8,
            8,
            8,
            GrColorType::Rgba8888Srgb,
            GrColorType::Rgba8888Srgb,
            AlphaType::Premul,
            AlphaType::Premul,
            true,
            true,
            true,
            false,
        );
        assert_eq!(
            plan,
            ConvertPixelsPlan::DirectCopy { tight_row_bytes: 32, flip_y: false }
        );

        let plan2 = plan_convert_pixels(
            8,
            8,
            8,
            8,
            GrColorType::Rgba8888,
            GrColorType::Bgra8888,
            AlphaType::Premul,
            AlphaType::Premul,
            true,
            true,
            true,
            false,
        );
        match plan2 {
            ConvertPixelsPlan::Pipeline { has_conversion, combined_swizzle, .. } => {
                assert!(!has_conversion);
                assert_eq!(combined_swizzle, Swizzle::from_bytes(*b"bgra"));
            }
            _ => panic!("expected Pipeline"),
        }
    }

    #[test]
    fn rgb888_pack_unpack_and_clear() {
        let src = [10u8, 20, 30, 0x99, 40, 50, 60, 0x88];
        let mut packed = [0u8; 6];
        pack_rgb888x_to_rgb888(&src, 8, &mut packed, 6, 2, 1);
        assert_eq!(packed, [10, 20, 30, 40, 50, 60]);

        let mut unpacked = [0u8; 8];
        unpack_rgb888_to_rgb888x(&packed, 6, &mut unpacked, 8, 2, 1);
        assert_eq!(unpacked, [10, 20, 30, 0xFF, 40, 50, 60, 0xFF]);

        let mut cleared = [0u8; 6];
        clear_rgb888_image(&mut cleared, 6, 2, 1, [1.0, 0.5, 0.0, 1.0]);
        assert_eq!(cleared, [255, 128, 0, 255, 128, 0]);
    }
}
