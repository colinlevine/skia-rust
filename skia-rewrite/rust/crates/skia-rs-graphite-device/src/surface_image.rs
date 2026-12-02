//! Safe Rust port of algorithmic logic from `Surface_Graphite.cpp`,
//! `Image_Base_Graphite.cpp`, `Image_Graphite.cpp`, `Image_YUVA_Graphite.cpp`,
//! `ImageFactories.cpp`, `SpecialImage_Graphite.cpp`, and `TextureUtils.cpp`.

use skia_rs_color::image_info::{AlphaType, ColorType, COLOR_CHANNEL_FLAG_ALPHA};
use skia_rs_geometry::{IRect, ISize};
use skia_rs_gpu_shared::data_utils::{
    compressed_dimensions, compressed_row_bytes, TextureCompressionType,
};
use skia_rs_gpu_shared::swizzle::Swizzle;
use skia_rs_graphite_core::texture_format::{
    are_color_type_and_format_compatible, read_swizzle_for_color_type,
    texture_format_bytes_per_block, texture_format_channel_mask, texture_format_color_type_info,
    texture_format_compression_type, TextureFormat,
};

use crate::isize_new;

/// Exact port of `validate_backend_texture` in `Surface_Graphite.cpp` and `ImageFactories.cpp`.
#[inline]
pub const fn validate_backend_texture(
    tex_valid: bool,
    width: i32,
    height: i32,
    color_info_valid: bool,
    caps_allows_usage: bool,
    color_type: ColorType,
    view_format: TextureFormat,
) -> bool {
    if !tex_valid || width <= 0 || height <= 0 {
        return false;
    }
    if !color_info_valid || !caps_allows_usage {
        return false;
    }
    are_color_type_and_format_compatible(color_type, view_format)
}

/// Resolves single-channel red color types to their alpha equivalent for
/// `SkSurfaces::WrapBackendTexture` (without explicit color type).
#[inline]
pub const fn wrap_surface_default_color_type(view_format: TextureFormat) -> ColorType {
    let (ct, _) = texture_format_color_type_info(view_format);
    match ct {
        ColorType::R8Unorm => ColorType::Alpha8,
        ColorType::R16Unorm => ColorType::A16Unorm,
        _ => ct,
    }
}

/// Resolved `(ColorType, AlphaType, Swizzle)` for `SkImages::WrapTexture` (no explicit ColorType).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ResolvedWrapTextureFormat {
    pub color_type: ColorType,
    pub alpha_type: AlphaType,
    pub swizzle: Swizzle,
}

/// Exact port of color type / alpha type / swizzle resolution in `SkImages::WrapTexture`
/// (`ImageFactories.cpp`, lines 147-182).
pub const fn resolve_wrap_texture_format(
    format: TextureFormat,
    requested_at: AlphaType,
) -> ResolvedWrapTextureFormat {
    let (mut ct, _) = texture_format_color_type_info(format);
    let mut at = requested_at;

    if matches!(at, AlphaType::Premul | AlphaType::Unpremul) {
        ct = match ct {
            ColorType::R8Unorm => ColorType::Alpha8,
            ColorType::R16Unorm => ColorType::A16Unorm,
            ColorType::R16Float => ColorType::A16Float,
            _ => ct,
        };
    }

    let mut swizzle = read_swizzle_for_color_type(ct, format);
    if matches!(at, AlphaType::Unknown) {
        at = AlphaType::Opaque;
        if (texture_format_channel_mask(format) & COLOR_CHANNEL_FLAG_ALPHA) != 0
            && swizzle.channel_char(3) != b'1'
        {
            swizzle = Swizzle::concat(swizzle, Swizzle::RGB1());
            ct = match ct {
                ColorType::Rgba8888 => ColorType::Rgb888x,
                ColorType::Bgra8888 => ColorType::Bgr888x,
                ColorType::Rgba1010102 => ColorType::Rgb101010x,
                ColorType::Bgra1010102 => ColorType::Bgr101010x,
                ColorType::RgbaF16 => ColorType::RgbF16F16F16x,
                _ => ct,
            };
        }
    }

    ResolvedWrapTextureFormat {
        color_type: ct,
        alpha_type: at,
        swizzle,
    }
}

/// Exact port of `Image::WrapDevice` override validation (`Image_Graphite.cpp`, lines 56-73).
/// Returns `Some(new_read_swizzle)` if the override is valid, `None` otherwise.
pub const fn validate_wrap_device_override(
    override_ct: ColorType,
    override_at: AlphaType,
    device_at: AlphaType,
    format: TextureFormat,
) -> Option<Swizzle> {
    if !are_color_type_and_format_compatible(override_ct, format) {
        return None;
    }
    if (override_at as i32) != (device_at as i32)
        && (!matches!(device_at, AlphaType::Opaque)
            || !matches!(override_at, AlphaType::Premul | AlphaType::Unpremul))
    {
        return None;
    }
    Some(read_swizzle_for_color_type(override_ct, format))
}

/// Exact port of `renderable_colortype` in `TextureUtils.cpp`.
#[inline]
pub const fn renderable_colortype(src_ct: ColorType, dst_ct: ColorType) -> ColorType {
    match dst_ct {
        ColorType::Rgb101010x => ColorType::Rgba1010102,
        ColorType::Bgr101010x => ColorType::Bgra1010102,
        ColorType::RgbF16F16F16x | ColorType::RgbaF16Norm => ColorType::RgbaF16,
        ColorType::Rgb888x => ColorType::Rgba8888,
        ColorType::Bgr888x => ColorType::Bgra8888,
        ColorType::Gray8 => {
            if matches!(src_ct, ColorType::Gray8) {
                ColorType::R8Unorm
            } else {
                ColorType::Unknown
            }
        }
        _ => dst_ct,
    }
}

/// Exact port of `renderable_alphatype` in `TextureUtils.cpp`.
#[inline]
pub const fn renderable_alphatype(src_at: AlphaType, dst_at: AlphaType) -> AlphaType {
    match src_at {
        AlphaType::Unknown | AlphaType::Opaque => AlphaType::Opaque,
        AlphaType::Premul => {
            if matches!(dst_at, AlphaType::Unpremul) {
                AlphaType::Unpremul
            } else {
                AlphaType::Premul
            }
        }
        AlphaType::Unpremul => {
            if matches!(dst_at, AlphaType::Premul) {
                AlphaType::Premul
            } else {
                AlphaType::Opaque
            }
        }
    }
}

/// Exact port of `final_alphatype` in `TextureUtils.cpp`.
#[inline]
pub const fn final_alphatype(src_at: AlphaType, rendered_at: AlphaType) -> AlphaType {
    if matches!(src_at, AlphaType::Unpremul) && matches!(rendered_at, AlphaType::Opaque) {
        AlphaType::Unpremul
    } else {
        rendered_at
    }
}

/// Exact port of `valid_client_provided_image` in `TextureUtils.cpp`.
#[inline]
pub const fn valid_client_provided_image(
    has_client_image: bool,
    is_graphite_backed: bool,
    dims_match: bool,
    alpha_type_matches: bool,
    orig_channels: u32,
    client_channels: u32,
    is_top_left: bool,
) -> bool {
    if !has_client_image || !is_graphite_backed || !dims_match || !alpha_type_matches {
        return false;
    }
    if (orig_channels & client_channels) != orig_channels {
        return false;
    }
    is_top_left
}

/// Exact port of `SkCompressedFormatDataSize` (used by `ComputeSize` in `TextureUtils.cpp`).
pub fn compressed_format_data_size(
    compression: TextureCompressionType,
    dimensions: ISize,
    mipmapped: bool,
) -> usize {
    let mut total = 0usize;
    let mut w = dimensions.width;
    let mut h = dimensions.height;
    loop {
        let block_dims = compressed_dimensions(compression, isize_new(w, h));
        let row_bytes = compressed_row_bytes(compression, w);
        // compressed_dimensions returns rounded-up texel dimensions; compute num block rows
        let block_h = match compression {
            TextureCompressionType::None => 1,
            TextureCompressionType::ETC2RGB8Unorm
            | TextureCompressionType::BC1RGB8Unorm
            | TextureCompressionType::BC1RGBA8Unorm => 4,
        };
        let num_block_rows = (block_dims.height as usize) / block_h;
        total += row_bytes * num_block_rows;
        if !mipmapped || (w == 1 && h == 1) {
            break;
        }
        w = (w >> 1).max(1);
        h = (h >> 1).max(1);
    }
    total
}

/// Exact port of `ComputeSize(SkISize dimensions, const TextureInfo& info)` in `TextureUtils.cpp`.
pub fn compute_texture_size(
    dimensions: ISize,
    format: TextureFormat,
    sample_count: u8,
    mipmapped: bool,
) -> usize {
    let compression = texture_format_compression_type(format);
    let color_size = if compression != TextureCompressionType::None {
        compressed_format_data_size(compression, dimensions, mipmapped)
    } else {
        let bpp = texture_format_bytes_per_block(format) as usize;
        (dimensions.width as usize) * (dimensions.height as usize) * bpp
    };

    let mut final_size = color_size * (sample_count as usize);
    if mipmapped {
        final_size += color_size / 3;
    }
    final_size
}

/// Exact port of `ComputeShaderCoverageMaskTargetFormat` in `TextureUtils.cpp`.
#[inline]
pub const fn compute_shader_coverage_mask_target_format(alpha8_is_storage: bool) -> ColorType {
    if alpha8_is_storage {
        ColorType::Alpha8
    } else {
        ColorType::Rgba8888
    }
}

/// Matches `SkImage::RescaleMode`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RescaleMode {
    Nearest = 0,
    Linear = 1,
    RepeatedLinear = 2,
    RepeatedCubic = 3,
}

impl RescaleMode {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Nearest),
            1 => Some(Self::Linear),
            2 => Some(Self::RepeatedLinear),
            3 => Some(Self::RepeatedCubic),
            _ => None,
        }
    }
}

/// Computes the next intermediate dimensions in `RescaleImage` (`TextureUtils.cpp`, lines 508-521).
#[inline]
pub fn compute_next_rescale_step(
    cur_width: f32,
    cur_height: f32,
    final_size: ISize,
    mode: RescaleMode,
) -> ISize {
    let mut next = final_size;
    if mode != RescaleMode::Nearest && mode != RescaleMode::Linear {
        let fw = final_size.width as f32;
        let fh = final_size.height as f32;
        if cur_width > fw {
            next.width = ((cur_width + 1.0f32) / 2.0f32).max(fw) as i32;
        } else if cur_width < fw {
            next.width = (cur_width * 2.0f32).min(fw) as i32;
        }
        if cur_height > fh {
            next.height = ((cur_height + 1.0f32) / 2.0f32).max(fh) as i32;
        } else if cur_height < fh {
            next.height = (cur_height * 2.0f32).min(fh) as i32;
        }
    }
    next
}

/// Computes the sequence of mipmap destination dimensions `(mip_level, src_size, dst_size)` for
/// `GenerateMipmaps` (`TextureUtils.cpp`, lines 611-647).
pub fn compute_mipmap_level_sizes(base_size: ISize) -> Vec<(i32, ISize, ISize)> {
    let mut levels = Vec::new();
    let mut src_size = base_size;
    let mut mip_level = 1i32;
    while src_size.width > 1 || src_size.height > 1 {
        let dst_size = isize_new((src_size.width >> 1).max(1), (src_size.height >> 1).max(1));
        levels.push((mip_level, src_size, dst_size));
        src_size = dst_size;
        mip_level += 1;
    }
    levels
}

/// Computes resized YUVA dimensions for `SkImages::TextureFromYUVAPixmaps` (`ImageFactories.cpp`).
/// Returns `Ok(None)` if no resize needed, `Ok(Some(new_dims))` if resized, `Err(())` if too large
/// and `limit_to_max_texture_size == false`.
pub fn compute_yuva_scale_dimensions(
    width: i32,
    height: i32,
    max_texture_size: i32,
    limit_to_max_texture_size: bool,
) -> Result<Option<ISize>, ()> {
    let max_dim = width.max(height);
    if max_dim <= max_texture_size {
        return Ok(None);
    }
    if !limit_to_max_texture_size {
        return Err(());
    }
    let scale = (max_texture_size as f32) / (max_dim as f32);
    let new_w = (((width as f32) * scale) as i32).min(max_texture_size);
    let new_h = (((height as f32) * scale) as i32).min(max_texture_size);
    Ok(Some(isize_new(new_w, new_h)))
}

/// Exact port of YUVA channel swizzle adjustment in `Image_YUVA::Make` (`Image_YUVA_Graphite.cpp`).
#[inline]
pub const fn yuva_channel_swizzle(
    plane_swizzle: Swizzle,
    plane_format: TextureFormat,
    channel: usize,
) -> Swizzle {
    let swiz_000r = Swizzle::from_bytes(*b"000r");
    let effective_channel =
        if plane_swizzle.as_key() == swiz_000r.as_key() || matches!(plane_format, TextureFormat::A8)
        {
            3 // SkColorChannel::kA
        } else {
            channel
        };
    plane_swizzle.select_channel_in_r(effective_channel)
}

/// Exact port of `get_chained_label` in `Image_Base_Graphite.cpp`.
pub fn chained_label(base: &str, for_empty: &str, for_concat: &str) -> String {
    if base.is_empty() {
        for_empty.to_string()
    } else {
        let mut s = String::with_capacity(base.len() + for_concat.len());
        s.push_str(base);
        s.push_str(for_concat);
        s
    }
}

/// Sampling downgrade decision matching `GetGraphiteBacked` (`TextureUtils.cpp`, lines 655-698).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SamplingOverride {
    Keep = 0,
    ForceNearest = 1,
    ForceLinear = 2,
    AnisoFallbackWithMips = 3,
    AnisoFallbackNoMips = 4,
}

/// Computes effective mipmap request and sampling override for `GetGraphiteBacked`.
#[inline]
pub const fn resolve_graphite_backed_sampling(
    area: i64,
    requested_mipmapped: bool,
    is_graphite_backed: bool,
    is_texturable: bool,
    result_has_mipmaps: bool,
    is_aniso: bool,
) -> (bool, SamplingOverride) {
    let mut mipmapped = requested_mipmapped;
    let mut override_mode = SamplingOverride::Keep;

    if area <= 1 && mipmapped {
        mipmapped = false;
        override_mode = SamplingOverride::ForceLinear;
    }

    if is_graphite_backed {
        if !is_texturable {
            override_mode = SamplingOverride::ForceNearest;
        } else if mipmapped && !result_has_mipmaps {
            override_mode = SamplingOverride::ForceLinear;
        }
    }

    if is_aniso && matches!(override_mode, SamplingOverride::Keep) {
        override_mode = if result_has_mipmaps {
            SamplingOverride::AnisoFallbackWithMips
        } else {
            SamplingOverride::AnisoFallbackNoMips
        };
    }

    (mipmapped, override_mode)
}

/// Helper for `Image_Base::onMakeSubset` fast-path self-return check.
#[inline]
pub const fn can_return_self_for_subset(
    image_bounds: IRect,
    subset: IRect,
    require_mipmapped: bool,
    has_mipmaps: bool,
    is_dynamic: bool,
) -> bool {
    image_bounds.left == subset.left
        && image_bounds.top == subset.top
        && image_bounds.right == subset.right
        && image_bounds.bottom == subset.bottom
        && (!require_mipmapped || has_mipmaps)
        && !is_dynamic
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_texture_format_resolution() {
        let r = resolve_wrap_texture_format(TextureFormat::R8, AlphaType::Premul);
        assert_eq!(r.color_type, ColorType::Alpha8);
        assert_eq!(r.alpha_type, AlphaType::Premul);

        let unk = resolve_wrap_texture_format(TextureFormat::RGBA8, AlphaType::Unknown);
        assert_eq!(unk.color_type, ColorType::Rgb888x);
        assert_eq!(unk.alpha_type, AlphaType::Opaque);
        assert_eq!(unk.swizzle.channel_char(3), b'1');

        assert_eq!(
            wrap_surface_default_color_type(TextureFormat::R8),
            ColorType::Alpha8
        );
        assert_eq!(
            wrap_surface_default_color_type(TextureFormat::R16),
            ColorType::A16Unorm
        );
    }

    #[test]
    fn renderable_color_and_alpha_type_rules() {
        assert_eq!(
            renderable_colortype(ColorType::Rgba8888, ColorType::Rgb888x),
            ColorType::Rgba8888
        );
        assert_eq!(
            renderable_colortype(ColorType::Gray8, ColorType::Gray8),
            ColorType::R8Unorm
        );
        assert_eq!(
            renderable_colortype(ColorType::Rgba8888, ColorType::Gray8),
            ColorType::Unknown
        );

        let rendered_at = renderable_alphatype(AlphaType::Unpremul, AlphaType::Unpremul);
        assert_eq!(rendered_at, AlphaType::Opaque);
        assert_eq!(
            final_alphatype(AlphaType::Unpremul, rendered_at),
            AlphaType::Unpremul
        );
    }

    #[test]
    fn texture_size_and_rescale_and_mipmaps() {
        // 64x64 RGBA8, 1 sample, no mips = 16384
        assert_eq!(
            compute_texture_size(isize_new(64, 64), TextureFormat::RGBA8, 1, false),
            16384
        );
        // With mips adds colorSize / 3
        assert_eq!(
            compute_texture_size(isize_new(64, 64), TextureFormat::RGBA8, 1, true),
            16384 + 16384 / 3
        );
        // 4x MSAA multiplies colorSize by 4
        assert_eq!(
            compute_texture_size(isize_new(64, 64), TextureFormat::RGBA8, 4, false),
            16384 * 4
        );

        let next = compute_next_rescale_step(100.0, 20.0, isize_new(25, 80), RescaleMode::RepeatedLinear);
        assert_eq!(next, isize_new(50, 40));

        let mips = compute_mipmap_level_sizes(isize_new(8, 4));
        assert_eq!(mips.len(), 3);
        assert_eq!(mips[0], (1, isize_new(8, 4), isize_new(4, 2)));
        assert_eq!(mips[1], (2, isize_new(4, 2), isize_new(2, 1)));
        assert_eq!(mips[2], (3, isize_new(2, 1), isize_new(1, 1)));
    }

    #[test]
    fn yuva_swizzle_and_scale() {
        let s = yuva_channel_swizzle(Swizzle::from_bytes(*b"000r"), TextureFormat::R8, 0);
        assert_eq!(s.as_string(), "r000");

        assert_eq!(compute_yuva_scale_dimensions(4096, 2048, 2048, false), Err(()));
        assert_eq!(
            compute_yuva_scale_dimensions(4096, 2048, 2048, true),
            Ok(Some(isize_new(2048, 1024)))
        );
    }
}
