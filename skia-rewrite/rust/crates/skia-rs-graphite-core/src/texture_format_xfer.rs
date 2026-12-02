//! Safe Rust port of `src/gpu/graphite/TextureFormatXferFn.cpp` and
//! `src/gpu/graphite/TextureFormatXferFn.h`.

use skia_rs_color::image_info::{
    color_type_bytes_per_pixel, color_type_channel_flags, color_type_is_always_opaque, ColorType,
    COLOR_CHANNEL_FLAGS_RGB, COLOR_CHANNEL_FLAG_ALPHA, COLOR_CHANNEL_FLAG_BLUE,
    COLOR_CHANNEL_FLAG_GREEN, COLOR_CHANNEL_FLAG_RED,
};
use skia_rs_gpu_shared::data_utils::TextureCompressionType;
use skia_rs_gpu_shared::swizzle::Swizzle;

use crate::texture_format::{
    color_type_is_alpha_only, format_xfer_op, preferred_texture_formats,
    texture_format_bytes_per_block, texture_format_color_type_info,
    texture_format_compression_type, TextureFormat,
};

/// Extended bit manipulation operations matching `ExtendedFormatXferOp` in `TextureFormatXferFn.cpp`.
pub mod extended_xfer_op {
    pub const NONE: u8 = 0x0;
    pub const DROP_ALPHA: u8 = 0x1;
    pub const PAD_ALPHA: u8 = 0x2;
    pub const SWAP_RB: u8 = 0x4;
    pub const FORCE_OPAQUE: u8 = 0x8;
    pub const IGNORE_SRC: u8 = 0x10;
}

/// Matches `SkColorSpaceXformSteps::Flags`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ColorSpaceXformFlags {
    pub unpremul: bool,
    pub linearize: bool,
    pub src_ootf: bool,
    pub gamut_transform: bool,
    pub dst_ootf: bool,
    pub encode: bool,
    pub premul: bool,
}

impl ColorSpaceXformFlags {
    #[inline]
    pub const fn mask(self) -> u32 {
        (if self.unpremul { 1 } else { 0 })
            | (if self.linearize { 2 } else { 0 })
            | (if self.src_ootf { 32 } else { 0 })
            | (if self.gamut_transform { 4 } else { 0 })
            | (if self.dst_ootf { 64 } else { 0 })
            | (if self.encode { 8 } else { 0 })
            | (if self.premul { 16 } else { 0 })
    }

    #[inline]
    pub const fn is_any(self) -> bool {
        self.mask() != 0
    }

    #[inline]
    pub const fn is_only_premul(self) -> bool {
        self.premul && !(self.unpremul || self.linearize || self.gamut_transform || self.encode)
    }

    #[inline]
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// Selected middle-stage execution mode for `TextureFormatXferFn::RPOps`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum RpMode {
    #[default]
    None = 0,
    SwizzlerRgbaToRgbA = 1,
    SwizzlerRgbaToBgrA = 2,
    RasterPipeline = 3,
}

/// Complete transfer plan produced by `plan_cpu_to_gpu`, `plan_gpu_to_cpu`, or `plan_identity`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct XferPlan {
    pub format: TextureFormat,
    pub pre_ops: u8,
    pub post_ops: u8,
    pub is_cpu_to_gpu: bool,
    pub rp_mode: RpMode,
    pub rp_src_ct: ColorType,
    pub rp_dst_ct: ColorType,
    pub rp_src_bpp: i32,
    pub rp_dst_bpp: i32,
    pub rp_swizzle: Swizzle,
    pub rp_luminance: bool,
    pub cs_flags: ColorSpaceXformFlags,
}

/// Row invocation plan computed by `compute_row_invoke_plan`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RowInvokePlan {
    pub row_invoke_count: i32,
    pub adjusted_width: i32,
    pub adjusted_height: i32,
    pub src_stride_px: i32,
    pub dst_stride_px: i32,
}

const FLOAT_BITS_1: u32 = 0x3f80_0000;
const HALF_BITS_1: u16 = 0x3c00;
const XR_ONE: u32 = 0x37e;
const XR_ZERO: u32 = 0x180;

#[inline]
fn account_for_luminance(
    src_ct: ColorType,
    has_cs_transform: bool,
    dst_ct: &mut ColorType,
) -> bool {
    if *dst_ct == ColorType::Gray8 {
        if src_ct != ColorType::Gray8 || has_cs_transform {
            *dst_ct = ColorType::Alpha8;
            return true;
        }
    } else if src_ct == ColorType::Gray8 && *dst_ct == ColorType::R8Unorm && !has_cs_transform {
        *dst_ct = ColorType::Gray8;
        return false;
    }
    false
}

#[inline]
fn rgbx_to_rgba(ct: &mut ColorType) -> bool {
    match *ct {
        ColorType::Rgb888x => {
            *ct = ColorType::Rgba8888;
            true
        }
        ColorType::Bgr888x => {
            *ct = ColorType::Bgra8888;
            true
        }
        ColorType::Rgb101010x => {
            *ct = ColorType::Rgba1010102;
            true
        }
        ColorType::RgbF16F16F16x => {
            *ct = ColorType::RgbaF16;
            true
        }
        ColorType::Bgr101010x => {
            *ct = ColorType::Bgra1010102;
            true
        }
        _ => false,
    }
}

#[inline]
fn bgra_to_rgba(ct: &mut ColorType) -> bool {
    match *ct {
        ColorType::Bgra8888 => {
            *ct = ColorType::Rgba8888;
            true
        }
        ColorType::Bgr888x => {
            *ct = ColorType::Rgb888x;
            true
        }
        ColorType::Bgra1010102 => {
            *ct = ColorType::Rgba1010102;
            true
        }
        ColorType::Bgr101010x => {
            *ct = ColorType::Rgb101010x;
            true
        }
        ColorType::Bgra10101010Xr | ColorType::Bgr101010xXr => false,
        _ => false,
    }
}

#[inline]
const fn gray_adjusted_channels(ct: ColorType) -> u32 {
    if matches!(ct, ColorType::Gray8) {
        COLOR_CHANNEL_FLAGS_RGB
    } else {
        color_type_channel_flags(ct)
    }
}

#[inline]
const fn swizzle_adjusted_channels(mut channels: u32, swizzle: Swizzle) -> u32 {
    let c0 = swizzle.channel_char(0);
    if c0 == b'0' || c0 == b'1' {
        channels &= !COLOR_CHANNEL_FLAG_RED;
    }
    let c1 = swizzle.channel_char(1);
    if c1 == b'0' || c1 == b'1' {
        channels &= !COLOR_CHANNEL_FLAG_GREEN;
    }
    let c2 = swizzle.channel_char(2);
    if c2 == b'0' || c2 == b'1' {
        channels &= !COLOR_CHANNEL_FLAG_BLUE;
    }
    let c3 = swizzle.channel_char(3);
    if c3 == b'0' || c3 == b'1' {
        channels &= !COLOR_CHANNEL_FLAG_ALPHA;
    }
    channels
}

fn optimize_transfer(
    texture_is_dst: bool,
    cpu_ct: &mut ColorType,
    tex_base_ct: &mut ColorType,
    tex_read_swizzle: &mut Swizzle,
    cs_flags: &mut ColorSpaceXformFlags,
    xfer_ops: u8,
) -> (u8, bool) {
    let mut final_ops: u8 = 0;

    // 1. Adjust tex_base_ct to match colortype semantics inferred from swizzle.
    {
        let mut adjusted_base = *tex_base_ct;
        if *tex_read_swizzle == Swizzle::from_bytes(*b"000r")
            || *tex_read_swizzle == Swizzle::from_bytes(*b"0001")
        {
            adjusted_base = match adjusted_base {
                ColorType::R8Unorm => ColorType::Alpha8,
                ColorType::R16Unorm => ColorType::A16Unorm,
                ColorType::R16Float => ColorType::A16Float,
                other => other,
            };
        } else if (*tex_read_swizzle == Swizzle::from_bytes(*b"rrra")
            || *tex_read_swizzle == Swizzle::from_bytes(*b"rrr1"))
            && adjusted_base == ColorType::R8Unorm
        {
            adjusted_base = ColorType::Gray8;
        }

        if adjusted_base != *tex_base_ct {
            *tex_base_ct = adjusted_base;
            if (color_type_channel_flags(adjusted_base) & COLOR_CHANNEL_FLAG_ALPHA) != 0
                && tex_read_swizzle.channel_char(3) == b'1'
            {
                *tex_read_swizzle = Swizzle::RGB1();
            } else {
                *tex_read_swizzle = Swizzle::RGBA();
            }
        }
    }

    // 2. Remove normalized floating point semantics.
    if *cpu_ct == ColorType::RgbaF16Norm {
        *cpu_ct = ColorType::RgbaF16;
    }
    if *tex_base_ct == ColorType::RgbaF16Norm {
        *tex_base_ct = ColorType::RgbaF16;
    }

    // 3. Discard colorspace conversions if there is no RGB data that would be adjusted.
    if cs_flags.is_any()
        && (color_type_is_alpha_only(*cpu_ct) || color_type_is_alpha_only(*tex_base_ct))
    {
        cs_flags.clear();
    }

    // 4. Switch swizzle components back to default if the format does not have them.
    {
        let tex_channels = color_type_channel_flags(*tex_base_ct);
        let c = [
            tex_read_swizzle.channel_char(0),
            tex_read_swizzle.channel_char(1),
            tex_read_swizzle.channel_char(2),
            tex_read_swizzle.channel_char(3),
        ];
        *tex_read_swizzle = Swizzle::from_chars(
            if (tex_channels & COLOR_CHANNEL_FLAG_RED) != 0 {
                c[0]
            } else {
                b'r'
            },
            if (tex_channels & COLOR_CHANNEL_FLAG_GREEN) != 0 {
                c[1]
            } else {
                b'g'
            },
            if (tex_channels & COLOR_CHANNEL_FLAG_BLUE) != 0 {
                c[2]
            } else {
                b'b'
            },
            if (tex_channels & COLOR_CHANNEL_FLAG_ALPHA) != 0 {
                c[3]
            } else {
                b'a'
            },
        );
    }

    // 5. If channels are disjoint between src and dst, ignore src.
    {
        let cpu_channels = gray_adjusted_channels(*cpu_ct);
        let gpu_channels =
            swizzle_adjusted_channels(gray_adjusted_channels(*tex_base_ct), *tex_read_swizzle);

        if (gpu_channels & cpu_channels) == 0 {
            final_ops |= extended_xfer_op::IGNORE_SRC;
            if (xfer_ops & format_xfer_op::DROP_ALPHA) != 0 {
                if texture_is_dst {
                    final_ops |= extended_xfer_op::DROP_ALPHA;
                } else {
                    final_ops |= extended_xfer_op::FORCE_OPAQUE;
                }
            } else {
                let dst_ct_ref = if texture_is_dst {
                    &mut *tex_base_ct
                } else {
                    &mut *cpu_ct
                };
                if !color_type_is_always_opaque(*dst_ct_ref)
                    || (!texture_is_dst && rgbx_to_rgba(dst_ct_ref))
                {
                    final_ops |= extended_xfer_op::FORCE_OPAQUE;
                }
            }

            *tex_read_swizzle = Swizzle::RGBA();
            if texture_is_dst {
                *cpu_ct = *tex_base_ct;
            } else {
                *tex_base_ct = *cpu_ct;
            }
            cs_flags.clear();
            return (final_ops, false);
        }
    }

    // 6. Mask unknown alpha bits if dst doesn't already mask them.
    {
        let cpu_masks_alpha = rgbx_to_rgba(cpu_ct);
        let gpu_masks_alpha =
            rgbx_to_rgba(tex_base_ct) || tex_read_swizzle.channel_char(3) == b'1';
        let src_has_junk_alpha = if texture_is_dst {
            cpu_masks_alpha
        } else {
            gpu_masks_alpha
        };
        let dst_ct_val = if texture_is_dst {
            *tex_base_ct
        } else {
            *cpu_ct
        };
        let dst_stores_alpha = ((color_type_channel_flags(dst_ct_val) & COLOR_CHANNEL_FLAG_ALPHA)
            != 0)
            && !(if texture_is_dst {
                gpu_masks_alpha
            } else {
                cpu_masks_alpha
            });

        if src_has_junk_alpha {
            cs_flags.premul = false;
            cs_flags.unpremul = false;
        }
        if dst_stores_alpha && src_has_junk_alpha {
            final_ops |= extended_xfer_op::FORCE_OPAQUE;
        }

        if tex_read_swizzle.channel_char(3) == b'1' {
            *tex_read_swizzle = Swizzle::from_chars(
                tex_read_swizzle.channel_char(0),
                tex_read_swizzle.channel_char(1),
                tex_read_swizzle.channel_char(2),
                b'a',
            );
        }
    }

    // 7. Lift gray/luminance calculation out of colortype.
    let compute_luminance = if texture_is_dst {
        account_for_luminance(*cpu_ct, cs_flags.is_any(), tex_base_ct)
    } else {
        account_for_luminance(*tex_base_ct, cs_flags.is_any(), cpu_ct)
    };

    // 8. Consolidate red/blue swaps.
    {
        let mut num_rb_swaps: i32 = 0;
        if tex_read_swizzle.channel_char(0) == b'b' && tex_read_swizzle.channel_char(2) == b'r' {
            *tex_read_swizzle = Swizzle::concat(*tex_read_swizzle, Swizzle::BGRA());
            num_rb_swaps += 1;
        }
        if bgra_to_rgba(tex_base_ct) {
            num_rb_swaps += 1;
        }
        if (xfer_ops & format_xfer_op::SWAP_RB) != 0 {
            num_rb_swaps += 1;
        }

        if !compute_luminance
            && !(cs_flags.gamut_transform || cs_flags.src_ootf || cs_flags.dst_ootf)
        {
            let mut swapped_ct = *cpu_ct;
            if bgra_to_rgba(&mut swapped_ct) && swapped_ct == *tex_base_ct {
                num_rb_swaps += 1;
                *cpu_ct = swapped_ct;
            }
        }

        let (src_ct_val, dst_ct_val) = if texture_is_dst {
            (*cpu_ct, *tex_base_ct)
        } else {
            (*tex_base_ct, *cpu_ct)
        };
        let src_has_rb_data =
            src_ct_val != ColorType::Gray8 && !color_type_is_alpha_only(src_ct_val);
        let dst_keeps_rb_data = !color_type_is_alpha_only(dst_ct_val) || compute_luminance;
        if (num_rb_swaps & 1) != 0 && src_has_rb_data && dst_keeps_rb_data {
            final_ops |= extended_xfer_op::SWAP_RB;
        }
    }

    // 9. Handle drop/pad alpha.
    if (xfer_ops & format_xfer_op::DROP_ALPHA) != 0 {
        if texture_is_dst {
            final_ops |= extended_xfer_op::DROP_ALPHA;
        } else {
            final_ops |= extended_xfer_op::PAD_ALPHA;
        }
        final_ops &= !extended_xfer_op::FORCE_OPAQUE;
    }

    (final_ops, compute_luminance)
}

fn build_rp_plan(
    src_ct: ColorType,
    dst_ct: ColorType,
    xfer_ops: &mut u8,
    cs_flags: ColorSpaceXformFlags,
    luminance: bool,
    mut rp_swizzle: Swizzle,
) -> (RpMode, Swizzle, i32, i32) {
    if src_ct == dst_ct && !cs_flags.is_any() && !luminance && !rp_swizzle.is_non_identity() {
        return (RpMode::None, rp_swizzle, 0, 0);
    }

    debug_assert!(dst_ct != ColorType::Gray8);
    let src_bpp = color_type_bytes_per_pixel(src_ct);
    let dst_bpp = color_type_bytes_per_pixel(dst_ct);

    if matches!(src_ct, ColorType::Rgba8888 | ColorType::Bgra8888)
        && matches!(dst_ct, ColorType::Rgba8888 | ColorType::Bgra8888)
        && cs_flags.is_only_premul()
        && !luminance
        && !rp_swizzle.is_non_identity()
    {
        debug_assert!(src_ct == dst_ct && (*xfer_ops & extended_xfer_op::FORCE_OPAQUE) == 0);
        if (*xfer_ops & extended_xfer_op::SWAP_RB) != 0 {
            *xfer_ops &= !extended_xfer_op::SWAP_RB;
            return (RpMode::SwizzlerRgbaToBgrA, rp_swizzle, src_bpp, dst_bpp);
        } else {
            return (RpMode::SwizzlerRgbaToRgbA, rp_swizzle, src_bpp, dst_bpp);
        }
    }

    if (*xfer_ops & extended_xfer_op::SWAP_RB) != 0 {
        rp_swizzle = Swizzle::concat(rp_swizzle, Swizzle::BGRA());
        *xfer_ops &= !extended_xfer_op::SWAP_RB;
    }
    if (*xfer_ops & extended_xfer_op::FORCE_OPAQUE) != 0 {
        rp_swizzle = Swizzle::concat(rp_swizzle, Swizzle::RGB1());
        *xfer_ops &= !extended_xfer_op::FORCE_OPAQUE;
    }

    (RpMode::RasterPipeline, rp_swizzle, src_bpp, dst_bpp)
}

/// Exact port of `TextureFormatXferFn::MakeCpuToGpu`.
pub fn plan_cpu_to_gpu(
    mut src_ct: ColorType,
    mut cs_flags: ColorSpaceXformFlags,
    dst_format: TextureFormat,
    mut dst_read_swizzle: Swizzle,
) -> Option<XferPlan> {
    let (mut base_ct, xfer_ops) = texture_format_color_type_info(dst_format);
    if (xfer_ops & format_xfer_op::DISABLED) != 0 {
        return None;
    }

    let (mut post_ops, luminance) = optimize_transfer(
        true,
        &mut src_ct,
        &mut base_ct,
        &mut dst_read_swizzle,
        &mut cs_flags,
        xfer_ops,
    );

    let (rp_mode, rp_swizzle, rp_src_bpp, rp_dst_bpp) = build_rp_plan(
        src_ct,
        base_ct,
        &mut post_ops,
        cs_flags,
        luminance,
        dst_read_swizzle.invert(),
    );

    Some(XferPlan {
        format: dst_format,
        pre_ops: 0,
        post_ops,
        is_cpu_to_gpu: true,
        rp_mode,
        rp_src_ct: src_ct,
        rp_dst_ct: base_ct,
        rp_src_bpp,
        rp_dst_bpp,
        rp_swizzle,
        rp_luminance: luminance,
        cs_flags,
    })
}

/// Exact port of `TextureFormatXferFn::MakeGpuToCpu`.
pub fn plan_gpu_to_cpu(
    mut src_format: TextureFormat,
    mut src_read_swizzle: Swizzle,
    mut cs_flags: ColorSpaceXformFlags,
    mut dst_ct: ColorType,
) -> Option<XferPlan> {
    let (mut base_ct, xfer_ops) = texture_format_color_type_info(src_format);
    if (xfer_ops & format_xfer_op::DISABLED) != 0 {
        return None;
    }

    let (mut pre_ops, luminance) = optimize_transfer(
        false,
        &mut dst_ct,
        &mut base_ct,
        &mut src_read_swizzle,
        &mut cs_flags,
        xfer_ops,
    );

    if (pre_ops & extended_xfer_op::IGNORE_SRC) != 0 {
        src_format = preferred_texture_formats(dst_ct)[0];
    }

    let (rp_mode, rp_swizzle, rp_src_bpp, rp_dst_bpp) = build_rp_plan(
        base_ct,
        dst_ct,
        &mut pre_ops,
        cs_flags,
        luminance,
        src_read_swizzle,
    );

    Some(XferPlan {
        format: src_format,
        pre_ops,
        post_ops: 0,
        is_cpu_to_gpu: false,
        rp_mode,
        rp_src_ct: base_ct,
        rp_dst_ct: dst_ct,
        rp_src_bpp,
        rp_dst_bpp,
        rp_swizzle,
        rp_luminance: luminance,
        cs_flags,
    })
}

/// Exact port of `TextureFormatXferFn::MakeIdentity`.
pub fn plan_identity(format: TextureFormat) -> Option<XferPlan> {
    let (_, xfer_ops) = texture_format_color_type_info(format);
    if (xfer_ops & format_xfer_op::DISABLED) != 0
        && matches!(
            texture_format_compression_type(format),
            TextureCompressionType::None
        )
    {
        return None;
    }

    Some(XferPlan {
        format,
        pre_ops: 0,
        post_ops: 0,
        is_cpu_to_gpu: true,
        rp_mode: RpMode::None,
        rp_src_ct: ColorType::Unknown,
        rp_dst_ct: ColorType::Unknown,
        rp_src_bpp: 0,
        rp_dst_bpp: 0,
        rp_swizzle: Swizzle::RGBA(),
        rp_luminance: false,
        cs_flags: ColorSpaceXformFlags::default(),
    })
}

/// Exact port of `TextureFormatXferFn::getRowInvokeCount`.
pub fn compute_row_invoke_plan(
    format: TextureFormat,
    pre_ops: u8,
    post_ops: u8,
    has_rp: bool,
    has_swizzler: bool,
    rp_is_empty: bool,
    rp_src_bpp: i32,
    rp_dst_bpp: i32,
    mut width: i32,
    mut height: i32,
    src_row_bytes: usize,
    dst_row_bytes: usize,
) -> RowInvokePlan {
    let width_sz = width as usize;
    let mut src_stride_px: i32 = 0;
    let mut dst_stride_px: i32 = 0;
    let dense_transfer: bool;

    if has_rp {
        let src_bpp = rp_src_bpp as usize;
        let dst_bpp = rp_dst_bpp as usize;
        if ((pre_ops | post_ops) != 0)
            || (has_swizzler && (width_sz * src_bpp != src_row_bytes || width_sz * dst_bpp != dst_row_bytes))
            || (!has_swizzler && (src_row_bytes % src_bpp != 0 || dst_row_bytes % dst_bpp != 0))
        {
            src_stride_px = 0;
            dst_stride_px = 0;
            dense_transfer = false;
        } else {
            src_stride_px = (src_row_bytes / src_bpp) as i32;
            dst_stride_px = (dst_row_bytes / dst_bpp) as i32;
            dense_transfer = true;
        }
    } else {
        let bpp = texture_format_bytes_per_block(format) as usize;
        if (pre_ops & extended_xfer_op::PAD_ALPHA) != 0 {
            let src_stride = width_sz * bpp;
            let dst_stride = width_sz * (bpp + bpp / 3);
            dense_transfer = src_stride == src_row_bytes && dst_stride == dst_row_bytes;
        } else if (post_ops & extended_xfer_op::DROP_ALPHA) != 0 {
            let src_stride = width_sz * (bpp + bpp / 3);
            let dst_stride = width_sz * bpp;
            dense_transfer = src_stride == src_row_bytes && dst_stride == dst_row_bytes;
        } else {
            let stride = width_sz * bpp;
            dense_transfer = stride == src_row_bytes && stride == dst_row_bytes;
        }
    }

    if dense_transfer {
        if has_rp && !rp_is_empty {
            return RowInvokePlan {
                row_invoke_count: 1,
                adjusted_width: width,
                adjusted_height: height,
                src_stride_px,
                dst_stride_px,
            };
        } else if height > 0 && i32::MAX / height > width {
            width *= height;
            height = 1;
            return RowInvokePlan {
                row_invoke_count: 1,
                adjusted_width: width,
                adjusted_height: height,
                src_stride_px,
                dst_stride_px,
            };
        }
    }

    let row_invoke_count = height;
    height = 1;
    RowInvokePlan {
        row_invoke_count,
        adjusted_width: width,
        adjusted_height: height,
        src_stride_px,
        dst_stride_px,
    }
}

#[inline]
pub const fn is_ignore_src_force_opaque(pre_ops: u8, post_ops: u8) -> bool {
    let ops = pre_ops | post_ops;
    ops == (extended_xfer_op::IGNORE_SRC | extended_xfer_op::FORCE_OPAQUE)
}

#[inline]
pub const fn is_drop_or_pad_alpha(pre_ops: u8, post_ops: u8) -> bool {
    let ops = pre_ops | post_ops;
    ops == extended_xfer_op::PAD_ALPHA || ops == extended_xfer_op::DROP_ALPHA
}

/// Computes the exact `(src_bpp, dst_bpp)` in bytes per pixel for a given `format` and `ops`.
/// When `ops & IGNORE_SRC != 0`, `src_bpp` is 0 (source slice is not read).
pub const fn xfer_row_bpps(format: TextureFormat, ops: u8) -> (usize, usize) {
    let ignore_src = (ops & extended_xfer_op::IGNORE_SRC) != 0;
    let bpp = texture_format_bytes_per_block(format) as usize;
    let (mut src_bpp, mut dst_bpp) = (bpp, bpp);
    if (ops & extended_xfer_op::DROP_ALPHA) != 0 {
        src_bpp = bpp + bpp / 3;
    } else if (ops & extended_xfer_op::PAD_ALPHA) != 0 {
        dst_bpp = bpp + bpp / 3;
    }
    if ignore_src {
        src_bpp = 0;
    }
    (src_bpp, dst_bpp)
}

fn run_packed_u16(
    ops: u8,
    r_shift: u32,
    b_shift: u32,
    rb_bits: u32,
    opaque_alpha: u16,
    zero_value: u16,
    src: &[u8],
    dst: &mut [u8],
    width: usize,
) {
    let ignore_src = (ops & extended_xfer_op::IGNORE_SRC) != 0;
    let swap_rb = (ops & extended_xfer_op::SWAP_RB) != 0;
    let force_opaque = (ops & extended_xfer_op::FORCE_OPAQUE) != 0;
    let channel_mask: u16 = ((1u32 << rb_bits) - 1) as u16;
    let r_mask: u16 = channel_mask << r_shift;
    let b_mask: u16 = channel_mask << b_shift;
    let delta = b_shift - r_shift;

    for i in 0..width {
        let mut px = if ignore_src {
            zero_value
        } else {
            u16::from_ne_bytes([src[2 * i], src[2 * i + 1]])
        };
        if swap_rb {
            px = (px & !(r_mask | b_mask))
                | ((px & r_mask) << delta)
                | ((px & b_mask) >> delta);
        }
        if force_opaque {
            px |= opaque_alpha;
        }
        let bytes = px.to_ne_bytes();
        dst[2 * i] = bytes[0];
        dst[2 * i + 1] = bytes[1];
    }
}

fn run_packed_u32(
    ops: u8,
    r_shift: u32,
    b_shift: u32,
    rb_bits: u32,
    opaque_alpha: u32,
    zero_value: u32,
    src: &[u8],
    dst: &mut [u8],
    width: usize,
) {
    let ignore_src = (ops & extended_xfer_op::IGNORE_SRC) != 0;
    let swap_rb = (ops & extended_xfer_op::SWAP_RB) != 0;
    let force_opaque = (ops & extended_xfer_op::FORCE_OPAQUE) != 0;
    let channel_mask: u32 = (1u32 << rb_bits) - 1;
    let r_mask: u32 = channel_mask << r_shift;
    let b_mask: u32 = channel_mask << b_shift;
    let delta = b_shift - r_shift;

    for i in 0..width {
        let mut px = if ignore_src {
            zero_value
        } else {
            let off = 4 * i;
            u32::from_ne_bytes([src[off], src[off + 1], src[off + 2], src[off + 3]])
        };
        if swap_rb {
            px = (px & !(r_mask | b_mask))
                | ((px & r_mask) << delta)
                | ((px & b_mask) >> delta);
        }
        if force_opaque {
            px |= opaque_alpha;
        }
        let bytes = px.to_ne_bytes();
        let off = 4 * i;
        dst[off..off + 4].copy_from_slice(&bytes);
    }
}

fn run_channels_u8(
    c: usize,
    ops: u8,
    opaque_alpha: u8,
    zero_value: u8,
    src: &[u8],
    dst: &mut [u8],
    width: usize,
) {
    let ignore_src = (ops & extended_xfer_op::IGNORE_SRC) != 0;
    let pad_alpha = (ops & extended_xfer_op::PAD_ALPHA) != 0;
    let drop_alpha = (ops & extended_xfer_op::DROP_ALPHA) != 0;
    let swap_rb = (ops & extended_xfer_op::SWAP_RB) != 0;
    let force_opaque = (ops & extended_xfer_op::FORCE_OPAQUE) != 0;
    let c_pow2 = if c == 3 { 4 } else { c };
    let src_ch = if drop_alpha { 4 } else { c };
    let dst_ch = if pad_alpha { 4 } else { c };

    for i in 0..width {
        let mut px = [zero_value; 4];
        if !ignore_src {
            let off = i * src_ch;
            px[..src_ch].copy_from_slice(&src[off..off + src_ch]);
        }
        if pad_alpha && c_pow2 == 4 {
            px[3] = opaque_alpha;
        }
        if swap_rb && c_pow2 == 4 {
            px.swap(0, 2);
        }
        if force_opaque && c_pow2 != 2 {
            if c_pow2 == 1 {
                px[0] = opaque_alpha;
            } else {
                px[3] = opaque_alpha;
            }
        }
        let off = i * dst_ch;
        dst[off..off + dst_ch].copy_from_slice(&px[..dst_ch]);
    }
}

fn run_channels_u16(
    c: usize,
    ops: u8,
    opaque_alpha: u16,
    zero_value: u16,
    src: &[u8],
    dst: &mut [u8],
    width: usize,
) {
    let ignore_src = (ops & extended_xfer_op::IGNORE_SRC) != 0;
    let pad_alpha = (ops & extended_xfer_op::PAD_ALPHA) != 0;
    let drop_alpha = (ops & extended_xfer_op::DROP_ALPHA) != 0;
    let swap_rb = (ops & extended_xfer_op::SWAP_RB) != 0;
    let force_opaque = (ops & extended_xfer_op::FORCE_OPAQUE) != 0;
    let c_pow2 = if c == 3 { 4 } else { c };
    let src_ch = if drop_alpha { 4 } else { c };
    let dst_ch = if pad_alpha { 4 } else { c };

    for i in 0..width {
        let mut px = [zero_value; 4];
        if !ignore_src {
            let base = i * src_ch * 2;
            for ch in 0..src_ch {
                let off = base + ch * 2;
                px[ch] = u16::from_ne_bytes([src[off], src[off + 1]]);
            }
        }
        if pad_alpha && c_pow2 == 4 {
            px[3] = opaque_alpha;
        }
        if swap_rb && c_pow2 == 4 {
            px.swap(0, 2);
        }
        if force_opaque && c_pow2 != 2 {
            if c_pow2 == 1 {
                px[0] = opaque_alpha;
            } else {
                px[3] = opaque_alpha;
            }
        }
        let base = i * dst_ch * 2;
        for ch in 0..dst_ch {
            let off = base + ch * 2;
            let bytes = px[ch].to_ne_bytes();
            dst[off] = bytes[0];
            dst[off + 1] = bytes[1];
        }
    }
}

fn run_channels_u32(
    c: usize,
    ops: u8,
    opaque_alpha: u32,
    zero_value: u32,
    src: &[u8],
    dst: &mut [u8],
    width: usize,
) {
    let ignore_src = (ops & extended_xfer_op::IGNORE_SRC) != 0;
    let pad_alpha = (ops & extended_xfer_op::PAD_ALPHA) != 0;
    let drop_alpha = (ops & extended_xfer_op::DROP_ALPHA) != 0;
    let swap_rb = (ops & extended_xfer_op::SWAP_RB) != 0;
    let force_opaque = (ops & extended_xfer_op::FORCE_OPAQUE) != 0;
    let c_pow2 = if c == 3 { 4 } else { c };
    let src_ch = if drop_alpha { 4 } else { c };
    let dst_ch = if pad_alpha { 4 } else { c };

    for i in 0..width {
        let mut px = [zero_value; 4];
        if !ignore_src {
            let base = i * src_ch * 4;
            for ch in 0..src_ch {
                let off = base + ch * 4;
                px[ch] = u32::from_ne_bytes([src[off], src[off + 1], src[off + 2], src[off + 3]]);
            }
        }
        if pad_alpha && c_pow2 == 4 {
            px[3] = opaque_alpha;
        }
        if swap_rb && c_pow2 == 4 {
            px.swap(0, 2);
        }
        if force_opaque && c_pow2 != 2 {
            if c_pow2 == 1 {
                px[0] = opaque_alpha;
            } else {
                px[3] = opaque_alpha;
            }
        }
        let base = i * dst_ch * 4;
        for ch in 0..dst_ch {
            let off = base + ch * 4;
            let bytes = px[ch].to_ne_bytes();
            dst[off..off + 4].copy_from_slice(&bytes);
        }
    }
}

/// Safe Rust implementation of all bit-manipulation row transfer kernels from `get_xfer_row_fn`.
pub fn run_xfer_row(
    format: TextureFormat,
    ops: u8,
    src: &[u8],
    dst: &mut [u8],
    width: usize,
) {
    use TextureFormat as TF;
    debug_assert!(ops != 0);

    match format {
        TF::B5G6R5 | TF::R5G6B5 => run_packed_u16(ops, 0, 11, 5, 0, 0, src, dst, width),
        TF::ABGR4 | TF::ARGB4 => run_packed_u16(ops, 4, 12, 4, 0xF, 0, src, dst, width),
        TF::RGB10A2 | TF::BGR10A2 => {
            run_packed_u32(ops, 0, 20, 10, 0b11 << 30, 0, src, dst, width)
        }
        TF::BGR10XR => run_packed_u32(
            ops,
            0,
            20,
            10,
            0b11 << 30,
            (XR_ZERO << 20) | (XR_ZERO << 10) | XR_ZERO,
            src,
            dst,
            width,
        ),

        TF::R8 | TF::A8 => run_channels_u8(1, ops, 0xFF, 0, src, dst, width),
        TF::R16 => run_channels_u16(1, ops, 0xFFFF, 0, src, dst, width),
        TF::R16F => run_channels_u16(1, ops, HALF_BITS_1, 0, src, dst, width),
        TF::RG8 => run_channels_u8(2, ops, 0xFF, 0, src, dst, width),
        TF::RG16 => run_channels_u16(2, ops, 0xFF, 0, src, dst, width),
        TF::RG16F => run_channels_u16(2, ops, HALF_BITS_1, 0, src, dst, width),
        TF::RG32F => run_channels_u32(2, ops, FLOAT_BITS_1, 0, src, dst, width),
        TF::RGB8sRGB | TF::RGB8 | TF::BGR8 => run_channels_u8(3, ops, 0xFF, 0, src, dst, width),
        TF::RGB16 => run_channels_u16(3, ops, 0xFFFF, 0, src, dst, width),
        TF::RGB16F => run_channels_u16(3, ops, HALF_BITS_1, 0, src, dst, width),
        TF::RGB32F => run_channels_u32(3, ops, FLOAT_BITS_1, 0, src, dst, width),
        TF::RGBA8 | TF::RGBA8sRGB | TF::BGRA8 | TF::BGRA8sRGB => {
            run_channels_u8(4, ops, 0xFF, 0, src, dst, width)
        }
        TF::RGBA10x6 => run_channels_u16(4, ops, 0xFFC0, 0, src, dst, width),
        TF::BGRA10x6XR => {
            run_channels_u16(4, ops, (XR_ONE as u16) << 6, (XR_ZERO as u16) << 6, src, dst, width)
        }
        TF::RGBA16 => run_channels_u16(4, ops, 0xFFFF, 0, src, dst, width),
        TF::RGBA16F => run_channels_u16(4, ops, HALF_BITS_1, 0, src, dst, width),
        TF::RGBA32F => run_channels_u32(4, ops, FLOAT_BITS_1, 0, src, dst, width),
        _ => {
            debug_assert!(
                (texture_format_color_type_info(format).1 & format_xfer_op::DISABLED) != 0
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_swap_rb_plans() {
        let cs = ColorSpaceXformFlags::default();
        let p = plan_cpu_to_gpu(ColorType::Rgba8888, cs, TextureFormat::RGBA8, Swizzle::RGBA())
            .unwrap();
        assert_eq!(p.pre_ops, 0);
        assert_eq!(p.post_ops, 0);
        assert_eq!(p.rp_mode, RpMode::None);

        let p2 = plan_cpu_to_gpu(ColorType::Bgra8888, cs, TextureFormat::RGBA8, Swizzle::RGBA())
            .unwrap();
        assert_eq!(p2.post_ops, extended_xfer_op::SWAP_RB);
        assert_eq!(p2.rp_mode, RpMode::None);

        let p3 = plan_cpu_to_gpu(ColorType::Rgb888x, cs, TextureFormat::RGB8, Swizzle::RGBA())
            .unwrap();
        assert_eq!(p3.post_ops, extended_xfer_op::DROP_ALPHA);
        assert_eq!(p3.rp_mode, RpMode::None);

        let p4 = plan_gpu_to_cpu(TextureFormat::RGB8, Swizzle::RGBA(), cs, ColorType::Rgb888x)
            .unwrap();
        assert_eq!(p4.pre_ops, extended_xfer_op::PAD_ALPHA);
        assert_eq!(p4.rp_mode, RpMode::None);

        assert!(plan_cpu_to_gpu(ColorType::Rgba8888, cs, TextureFormat::D24S8, Swizzle::RGBA())
            .is_none());
        assert!(plan_identity(TextureFormat::RGB8ETC2).is_some());
        assert!(plan_identity(TextureFormat::D24S8).is_none());
    }

    #[test]
    fn premul_fast_path_swizzler() {
        let cs = ColorSpaceXformFlags {
            premul: true,
            ..Default::default()
        };
        let p = plan_cpu_to_gpu(ColorType::Rgba8888, cs, TextureFormat::RGBA8, Swizzle::RGBA())
            .unwrap();
        assert_eq!(p.rp_mode, RpMode::SwizzlerRgbaToRgbA);
        assert_eq!(p.post_ops, 0);

        let p2 = plan_cpu_to_gpu(ColorType::Bgra8888, cs, TextureFormat::RGBA8, Swizzle::RGBA())
            .unwrap();
        assert_eq!(p2.rp_mode, RpMode::SwizzlerRgbaToBgrA);
        assert_eq!(p2.post_ops, 0);
    }

    #[test]
    fn disjoint_channels_ignore_src() {
        let cs = ColorSpaceXformFlags::default();
        // Uploading Alpha8 into RGB8 (no alpha channel) -> disjoint -> IGNORE_SRC | DROP_ALPHA
        let p = plan_cpu_to_gpu(ColorType::Alpha8, cs, TextureFormat::RGB8, Swizzle::RGBA())
            .unwrap();
        assert_eq!(
            p.post_ops,
            extended_xfer_op::IGNORE_SRC | extended_xfer_op::DROP_ALPHA
        );
        assert_eq!(p.rp_mode, RpMode::None);

        // Reading R8 (with default RGBA swizzle -> red only) into Alpha8 -> IGNORE_SRC | FORCE_OPAQUE
        let p2 = plan_gpu_to_cpu(TextureFormat::R8, Swizzle::RGBA(), cs, ColorType::Alpha8)
            .unwrap();
        assert!(is_ignore_src_force_opaque(p2.pre_ops, p2.post_ops));
        assert_eq!(p2.rp_mode, RpMode::None);
    }

    #[test]
    fn row_kernels_packed_and_channels() {
        // RGBA8 swap RB + force opaque
        let src = [10u8, 20, 30, 40, 1, 2, 3, 4];
        let mut dst = [0u8; 8];
        run_xfer_row(
            TextureFormat::RGBA8,
            extended_xfer_op::SWAP_RB | extended_xfer_op::FORCE_OPAQUE,
            &src,
            &mut dst,
            2,
        );
        assert_eq!(dst, [30, 20, 10, 255, 3, 2, 1, 255]);

        // RGB8 drop alpha (4ch -> 3ch)
        let mut dst3 = [0u8; 6];
        run_xfer_row(
            TextureFormat::RGB8,
            extended_xfer_op::DROP_ALPHA | extended_xfer_op::SWAP_RB,
            &src,
            &mut dst3,
            2,
        );
        assert_eq!(dst3, [30, 20, 10, 3, 2, 1]);

        // RGB8 pad alpha (3ch -> 4ch)
        let mut dst4 = [0u8; 8];
        run_xfer_row(
            TextureFormat::RGB8,
            extended_xfer_op::PAD_ALPHA,
            &dst3,
            &mut dst4,
            2,
        );
        assert_eq!(dst4, [30, 20, 10, 255, 3, 2, 1, 255]);

        // RGB565 swap RB
        let px565: u16 = (0x1F << 0) | (0x2A << 5) | (0x05 << 11);
        let src565 = px565.to_ne_bytes();
        let mut dst565 = [0u8; 2];
        run_xfer_row(
            TextureFormat::B5G6R5,
            extended_xfer_op::SWAP_RB,
            &src565,
            &mut dst565,
            1,
        );
        let expected565: u16 = (0x05 << 0) | (0x2A << 5) | (0x1F << 11);
        assert_eq!(u16::from_ne_bytes(dst565), expected565);

        // BGR10_XR ignore src + force opaque
        let mut dst_xr = [0u8; 4];
        run_xfer_row(
            TextureFormat::BGR10XR,
            extended_xfer_op::IGNORE_SRC | extended_xfer_op::FORCE_OPAQUE,
            &[],
            &mut dst_xr,
            1,
        );
        let expected_xr = (0b11u32 << 30) | (XR_ZERO << 20) | (XR_ZERO << 10) | XR_ZERO;
        assert_eq!(u32::from_ne_bytes(dst_xr), expected_xr);
    }
}
