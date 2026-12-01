//! Safe Rust port of `src/gpu/ganesh/gl/GrGLBackendSurface.cpp`.

use skia_rs_ganesh_core::types::{GrTextureType, TextureCompressionType};

use crate::gl_constants::{
    GrGLFormat, GR_GL_RGBA8, GR_GL_TEXTURE_2D, GR_GL_TEXTURE_EXTERNAL, GR_GL_TEXTURE_NONE,
    GR_GL_TEXTURE_RECTANGLE,
};
use crate::util::gl_format_from_enum;

/// Maps a GL texture target enum to `GrTextureType`, matching `gl_target_to_gr_target`.
#[inline]
pub const fn gl_target_to_gr_target(target: u32) -> Option<GrTextureType> {
    match target {
        GR_GL_TEXTURE_NONE => Some(GrTextureType::None),
        GR_GL_TEXTURE_2D => Some(GrTextureType::Texture2D),
        GR_GL_TEXTURE_RECTANGLE => Some(GrTextureType::Rectangle),
        GR_GL_TEXTURE_EXTERNAL => Some(GrTextureType::External),
        _ => None,
    }
}

/// Maps a sized GL internal format enum to `SkTextureCompressionType`, matching
/// `GrGLBackendFormatData::compressionType`.
#[inline]
pub const fn gl_format_enum_to_compression_type(gl_format: u32) -> TextureCompressionType {
    match gl_format_from_enum(gl_format) {
        GrGLFormat::CompressedEtc1Rgb8 | GrGLFormat::CompressedRgb8Etc2 => {
            TextureCompressionType::Etc2Rgb8Unorm
        }
        GrGLFormat::CompressedRgb8Bc1 => TextureCompressionType::Bc1Rgb8Unorm,
        GrGLFormat::CompressedRgba8Bc1 => TextureCompressionType::Bc1Rgba8Unorm,
        _ => TextureCompressionType::None,
    }
}

/// Returns the GL format enum used for `GrBackendFormats::MakeGLExternal()`.
#[inline]
pub const fn gl_external_backend_format_enum() -> u32 {
    GR_GL_RGBA8
}

/// Clamps render target sample count for `GrBackendRenderTargets::MakeGL`.
#[inline]
pub const fn gl_backend_rt_sample_count(sample_cnt: i32) -> i32 {
    if sample_cnt < 1 {
        1
    } else {
        sample_cnt
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl_constants::{
        GR_GL_COMPRESSED_ETC1_RGB8, GR_GL_COMPRESSED_RGB8_ETC2,
        GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT, GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT,
    };

    #[test]
    fn test_gl_target_to_gr_target() {
        assert_eq!(gl_target_to_gr_target(GR_GL_TEXTURE_NONE), Some(GrTextureType::None));
        assert_eq!(gl_target_to_gr_target(GR_GL_TEXTURE_2D), Some(GrTextureType::Texture2D));
        assert_eq!(
            gl_target_to_gr_target(GR_GL_TEXTURE_RECTANGLE),
            Some(GrTextureType::Rectangle)
        );
        assert_eq!(
            gl_target_to_gr_target(GR_GL_TEXTURE_EXTERNAL),
            Some(GrTextureType::External)
        );
        assert_eq!(gl_target_to_gr_target(0xFFFF), None);
    }

    #[test]
    fn test_gl_format_compression_type() {
        assert_eq!(
            gl_format_enum_to_compression_type(GR_GL_COMPRESSED_ETC1_RGB8),
            TextureCompressionType::Etc2Rgb8Unorm
        );
        assert_eq!(
            gl_format_enum_to_compression_type(GR_GL_COMPRESSED_RGB8_ETC2),
            TextureCompressionType::Etc2Rgb8Unorm
        );
        assert_eq!(
            gl_format_enum_to_compression_type(GR_GL_COMPRESSED_RGB_S3TC_DXT1_EXT),
            TextureCompressionType::Bc1Rgb8Unorm
        );
        assert_eq!(
            gl_format_enum_to_compression_type(GR_GL_COMPRESSED_RGBA_S3TC_DXT1_EXT),
            TextureCompressionType::Bc1Rgba8Unorm
        );
        assert_eq!(
            gl_format_enum_to_compression_type(GR_GL_RGBA8),
            TextureCompressionType::None
        );
    }

    #[test]
    fn test_backend_rt_sample_count() {
        assert_eq!(gl_backend_rt_sample_count(0), 1);
        assert_eq!(gl_backend_rt_sample_count(-4), 1);
        assert_eq!(gl_backend_rt_sample_count(1), 1);
        assert_eq!(gl_backend_rt_sample_count(4), 4);
    }
}
