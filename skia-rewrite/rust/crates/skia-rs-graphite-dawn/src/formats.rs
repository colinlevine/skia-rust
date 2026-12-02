//! Safe Rust port of Dawn format mappings, capability table, and WGSL shader compilation
//! error checking from `src/gpu/graphite/dawn/DawnGraphiteUtils.cpp`.

use skia_rs_graphite_core::texture_format::TextureFormat;

use crate::wgpu_constants::{
    dawn_feature_bits as feat, dawn_format_flag as flag, wgpu_compilation_message_type,
    wgpu_texture_format as wf,
};

/// Exact port of `DawnFormatToTextureFormat(wgpu::TextureFormat)`.
pub const fn dawn_format_to_texture_format(format: u32) -> TextureFormat {
    match format {
        wf::R8_UNORM => TextureFormat::R8,
        wf::R16_UNORM => TextureFormat::R16,
        wf::R16_FLOAT => TextureFormat::R16F,
        wf::R32_FLOAT => TextureFormat::R32F,
        wf::RG8_UNORM => TextureFormat::RG8,
        wf::RG16_UNORM => TextureFormat::RG16,
        wf::RG16_FLOAT => TextureFormat::RG16F,
        wf::RG32_FLOAT => TextureFormat::RG32F,
        wf::RGBA8_UNORM => TextureFormat::RGBA8,
        wf::RGBA16_UNORM => TextureFormat::RGBA16,
        wf::RGBA16_FLOAT => TextureFormat::RGBA16F,
        wf::RGBA32_FLOAT => TextureFormat::RGBA32F,
        wf::RGB10A2_UNORM => TextureFormat::RGB10A2,
        wf::RGBA8_UNORM_SRGB => TextureFormat::RGBA8sRGB,
        wf::BGRA8_UNORM => TextureFormat::BGRA8,
        wf::BGRA8_UNORM_SRGB => TextureFormat::BGRA8sRGB,
        wf::ETC2_RGB8_UNORM => TextureFormat::RGB8ETC2,
        wf::ETC2_RGB8_UNORM_SRGB => TextureFormat::RGB8ETC2sRGB,
        wf::BC1_RGBA_UNORM => TextureFormat::RGBA8BC1,
        wf::BC1_RGBA_UNORM_SRGB => TextureFormat::RGBA8BC1sRGB,
        wf::STENCIL8 => TextureFormat::S8,
        wf::DEPTH16_UNORM => TextureFormat::D16,
        wf::DEPTH32_FLOAT => TextureFormat::D32F,
        wf::DEPTH24_PLUS_STENCIL8 => TextureFormat::D24S8,
        wf::DEPTH32_FLOAT_STENCIL8 => TextureFormat::D32FS8,
        // Native-only formats
        wf::R8_BG8_BIPLANAR_420_UNORM => TextureFormat::YUV8P2_420,
        wf::R10X6_BG10X6_BIPLANAR_420_UNORM => TextureFormat::YUV10x6P2_420,
        wf::R8_BG8_BIPLANAR_422_UNORM => TextureFormat::YUV8P2_422,
        wf::R10X6_BG10X6_BIPLANAR_422_UNORM => TextureFormat::YUV10x6P2_422,
        wf::R8_BG8_BIPLANAR_444_UNORM => TextureFormat::YUV8P2_444,
        wf::R10X6_BG10X6_BIPLANAR_444_UNORM => TextureFormat::YUV10x6P2_444,
        wf::OPAQUE_YCBCR_ANDROID => TextureFormat::External,
        _ => TextureFormat::Unsupported,
    }
}

/// Exact port of `TextureFormatToDawnFormat(TextureFormat)`.
pub const fn texture_format_to_dawn_format(format: TextureFormat) -> u32 {
    match format {
        TextureFormat::R8 => wf::R8_UNORM,
        TextureFormat::R16 => wf::R16_UNORM,
        TextureFormat::R16F => wf::R16_FLOAT,
        TextureFormat::R32F => wf::R32_FLOAT,
        TextureFormat::RG8 => wf::RG8_UNORM,
        TextureFormat::RG16 => wf::RG16_UNORM,
        TextureFormat::RG16F => wf::RG16_FLOAT,
        TextureFormat::RG32F => wf::RG32_FLOAT,
        TextureFormat::RGBA8 => wf::RGBA8_UNORM,
        TextureFormat::RGBA16 => wf::RGBA16_UNORM,
        TextureFormat::RGBA16F => wf::RGBA16_FLOAT,
        TextureFormat::RGBA32F => wf::RGBA32_FLOAT,
        TextureFormat::RGB10A2 => wf::RGB10A2_UNORM,
        TextureFormat::RGBA8sRGB => wf::RGBA8_UNORM_SRGB,
        TextureFormat::BGRA8 => wf::BGRA8_UNORM,
        TextureFormat::BGRA8sRGB => wf::BGRA8_UNORM_SRGB,
        TextureFormat::RGB8ETC2 => wf::ETC2_RGB8_UNORM,
        TextureFormat::RGB8ETC2sRGB => wf::ETC2_RGB8_UNORM_SRGB,
        TextureFormat::RGBA8BC1 => wf::BC1_RGBA_UNORM,
        TextureFormat::RGBA8BC1sRGB => wf::BC1_RGBA_UNORM_SRGB,
        TextureFormat::S8 => wf::STENCIL8,
        TextureFormat::D16 => wf::DEPTH16_UNORM,
        TextureFormat::D32F => wf::DEPTH32_FLOAT,
        TextureFormat::D24S8 => wf::DEPTH24_PLUS_STENCIL8,
        TextureFormat::D32FS8 => wf::DEPTH32_FLOAT_STENCIL8,
        // Native-only formats
        TextureFormat::YUV8P2_420 => wf::R8_BG8_BIPLANAR_420_UNORM,
        TextureFormat::YUV10x6P2_420 => wf::R10X6_BG10X6_BIPLANAR_420_UNORM,
        TextureFormat::YUV8P2_422 => wf::R8_BG8_BIPLANAR_422_UNORM,
        TextureFormat::YUV10x6P2_422 => wf::R10X6_BG10X6_BIPLANAR_422_UNORM,
        TextureFormat::YUV8P2_444 => wf::R8_BG8_BIPLANAR_444_UNORM,
        TextureFormat::YUV10x6P2_444 => wf::R10X6_BG10X6_BIPLANAR_444_UNORM,
        TextureFormat::External => wf::OPAQUE_YCBCR_ANDROID,
        _ => wf::UNDEFINED,
    }
}

/// Exact port of `DawnFormatCapabilityMap::getFormatFlags` / `DawnTextureFormatSupport`.
///
/// `features` is a bitmask of `dawn_feature_bits::*`.
pub fn dawn_texture_format_support(features: u32, wgpu_format: u32) -> u32 {
    let has = |bit: u32| (features & bit) != 0;
    let tf = dawn_format_to_texture_format(wgpu_format);
    let mut supported = flag::NONE;

    match tf {
        TextureFormat::R8 => {
            supported |= flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
            if has(feat::TEXTURE_FORMATS_TIER1) {
                supported |= flag::WRITE_ONLY | flag::READ_ONLY;
            }
            if has(feat::TEXTURE_FORMATS_TIER2) {
                supported |= flag::READ_WRITE;
            }
        }
        TextureFormat::RG8 => {
            supported |= flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
            if has(feat::TEXTURE_FORMATS_TIER1) {
                supported |= flag::WRITE_ONLY | flag::READ_ONLY;
            }
        }
        TextureFormat::RGBA8 => {
            supported |= flag::FILTER
                | flag::RENDER
                | flag::BLEND
                | flag::MSAA
                | flag::RESOLVE
                | flag::WRITE_ONLY
                | flag::READ_ONLY;
            if has(feat::TEXTURE_FORMATS_TIER2) {
                supported |= flag::READ_WRITE;
            }
        }
        TextureFormat::RGBA8sRGB => {
            supported |= flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
        }
        TextureFormat::BGRA8 => {
            supported |= flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
            if has(feat::BGRA8_UNORM_STORAGE) {
                supported |= flag::WRITE_ONLY;
            }
        }
        TextureFormat::BGRA8sRGB => {
            if has(feat::CORE_FEATURES_AND_LIMITS) {
                supported |=
                    flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
            }
        }
        TextureFormat::R16 | TextureFormat::RG16 | TextureFormat::RGBA16 => {
            if has(feat::TEXTURE_FORMATS_TIER1) {
                supported |=
                    flag::RENDER | flag::BLEND | flag::MSAA | flag::WRITE_ONLY | flag::READ_ONLY;
            }
            if has(feat::UNORM16_TEXTURE_FORMATS) {
                supported |=
                    flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
            }
        }
        TextureFormat::R16F => {
            supported |= flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
            if has(feat::TEXTURE_FORMATS_TIER1) {
                supported |= flag::WRITE_ONLY | flag::READ_ONLY;
            }
            if has(feat::TEXTURE_FORMATS_TIER2) {
                supported |= flag::READ_WRITE;
            }
        }
        TextureFormat::RG16F => {
            supported |= flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
            if has(feat::TEXTURE_FORMATS_TIER1) {
                supported |= flag::WRITE_ONLY | flag::READ_ONLY;
            }
        }
        TextureFormat::RGBA16F => {
            supported |=
                flag::FILTER | flag::RENDER | flag::BLEND | flag::WRITE_ONLY | flag::READ_ONLY;
            if has(feat::CORE_FEATURES_AND_LIMITS) {
                supported |= flag::MSAA | flag::RESOLVE;
            }
            if has(feat::TEXTURE_FORMATS_TIER2) {
                supported |= flag::READ_WRITE;
            }
        }
        TextureFormat::R32F => {
            supported |= flag::RENDER | flag::WRITE_ONLY | flag::READ_ONLY | flag::READ_WRITE;
            if has(feat::CORE_FEATURES_AND_LIMITS) {
                supported |= flag::MSAA;
            }
            if has(feat::FLOAT32_FILTERABLE) {
                supported |= flag::FILTER;
            }
            if has(feat::FLOAT32_BLENDABLE) {
                supported |= flag::BLEND;
            }
        }
        TextureFormat::RG32F => {
            supported |= flag::RENDER;
            if has(feat::CORE_FEATURES_AND_LIMITS) {
                supported |= flag::WRITE_ONLY | flag::READ_ONLY;
            }
            if has(feat::FLOAT32_FILTERABLE) {
                supported |= flag::FILTER;
            }
            if has(feat::FLOAT32_BLENDABLE) {
                supported |= flag::BLEND;
            }
        }
        TextureFormat::RGBA32F => {
            supported |= flag::RENDER | flag::WRITE_ONLY | flag::READ_ONLY;
            if has(feat::TEXTURE_FORMATS_TIER2) {
                supported |= flag::READ_WRITE;
            }
            if has(feat::FLOAT32_FILTERABLE) {
                supported |= flag::FILTER;
            }
            if has(feat::FLOAT32_BLENDABLE) {
                supported |= flag::BLEND;
            }
        }
        TextureFormat::RGB10A2 => {
            supported |= flag::FILTER | flag::RENDER | flag::BLEND | flag::MSAA | flag::RESOLVE;
            if has(feat::TEXTURE_FORMATS_TIER1) {
                supported |= flag::WRITE_ONLY | flag::READ_ONLY;
            }
        }
        TextureFormat::S8
        | TextureFormat::D16
        | TextureFormat::D24S8
        | TextureFormat::D32F
        | TextureFormat::D32FS8 => {
            supported |= flag::RENDER | flag::MSAA;
        }
        TextureFormat::RGBA8BC1 | TextureFormat::RGBA8BC1sRGB => {
            if has(feat::TEXTURE_COMPRESSION_BC) {
                supported |= flag::FILTER;
            }
        }
        TextureFormat::RGB8ETC2 | TextureFormat::RGB8ETC2sRGB => {
            if has(feat::TEXTURE_COMPRESSION_ETC2) {
                supported |= flag::FILTER;
            }
        }
        TextureFormat::External => {
            if has(feat::YCBCR_VULKAN_SAMPLERS) {
                supported |= flag::FILTER;
            }
        }
        // Multiplanar formats (YUV8P2_*, YUV10x6P2_*) and unsupported formats yield None.
        _ => {}
    }

    supported
}

/// A single shader compilation diagnostic message from `WGPUCompilationMessage`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderCompilationMessage<'a> {
    pub msg_type: u32,
    pub line_num: u64,
    pub line_pos: u64,
    pub message: &'a str,
}

/// Checks shader compilation messages for hard errors and formats the diagnostic log string
/// identically to `check_shader_module` in `DawnGraphiteUtils.cpp`.
///
/// Returns `Ok(())` if no message has `WGPUCompilationMessageType_Error`, or `Err(formatted_errors)`.
pub fn check_shader_compilation_messages(
    messages: &[ShaderCompilationMessage<'_>],
) -> Result<(), String> {
    let has_error = messages
        .iter()
        .any(|m| m.msg_type == wgpu_compilation_message_type::ERROR);
    if !has_error {
        return Ok(());
    }
    let mut errors = String::new();
    for entry in messages {
        errors.push_str("line ");
        errors.push_str(&entry.line_num.to_string());
        errors.push(':');
        errors.push_str(&entry.line_pos.to_string());
        errors.push(' ');
        errors.push_str(entry.message);
        errors.push('\n');
    }
    Err(errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_graphite_core::texture_format::TEXTURE_FORMAT_COUNT;

    #[test]
    fn format_roundtrip_all_supported() {
        for i in 0..TEXTURE_FORMAT_COUNT {
            let tf = TextureFormat::from_u8(i as u8).unwrap();
            let wf_val = texture_format_to_dawn_format(tf);
            if wf_val != wf::UNDEFINED {
                assert_eq!(dawn_format_to_texture_format(wf_val), tf);
            }
        }
        assert_eq!(
            dawn_format_to_texture_format(wf::UNDEFINED),
            TextureFormat::Unsupported
        );
        assert_eq!(
            texture_format_to_dawn_format(TextureFormat::A8),
            wf::UNDEFINED
        );
    }

    #[test]
    fn capability_table_baseline_and_extensions() {
        // RGBA8 baseline vs Tier2
        let base_rgba8 = dawn_texture_format_support(0, wf::RGBA8_UNORM);
        assert_eq!(
            base_rgba8,
            flag::FILTER
                | flag::RENDER
                | flag::BLEND
                | flag::MSAA
                | flag::RESOLVE
                | flag::WRITE_ONLY
                | flag::READ_ONLY
        );
        let tier2_rgba8 =
            dawn_texture_format_support(feat::TEXTURE_FORMATS_TIER2, wf::RGBA8_UNORM);
        assert_eq!(tier2_rgba8, base_rgba8 | flag::READ_WRITE);

        // BGRA8sRGB requires CoreFeaturesAndLimits
        assert_eq!(dawn_texture_format_support(0, wf::BGRA8_UNORM_SRGB), 0);
        assert_ne!(
            dawn_texture_format_support(feat::CORE_FEATURES_AND_LIMITS, wf::BGRA8_UNORM_SRGB),
            0
        );

        // R16Unorm merges Tier1 and Unorm16TextureFormats
        assert_eq!(dawn_texture_format_support(0, wf::R16_UNORM), 0);
        let r16_t1 = dawn_texture_format_support(feat::TEXTURE_FORMATS_TIER1, wf::R16_UNORM);
        assert_eq!(r16_t1 & flag::FILTER, 0);
        assert_ne!(r16_t1 & flag::WRITE_ONLY, 0);
        let r16_both = dawn_texture_format_support(
            feat::TEXTURE_FORMATS_TIER1 | feat::UNORM16_TEXTURE_FORMATS,
            wf::R16_UNORM,
        );
        assert_ne!(r16_both & flag::FILTER, 0);
        assert_ne!(r16_both & flag::RESOLVE, 0);
        assert_ne!(r16_both & flag::WRITE_ONLY, 0);

        // Multiplanar returns None even with Core
        assert_eq!(
            dawn_texture_format_support(feat::CORE_FEATURES_AND_LIMITS, wf::R8_BG8_BIPLANAR_420_UNORM),
            0
        );

        // External requires YCbCrVulkanSamplers
        assert_eq!(dawn_texture_format_support(0, wf::OPAQUE_YCBCR_ANDROID), 0);
        assert_eq!(
            dawn_texture_format_support(feat::YCBCR_VULKAN_SAMPLERS, wf::OPAQUE_YCBCR_ANDROID),
            flag::FILTER
        );
    }

    #[test]
    fn shader_compilation_message_formatting() {
        let ok_msgs = [ShaderCompilationMessage {
            msg_type: wgpu_compilation_message_type::WARNING,
            line_num: 3,
            line_pos: 5,
            message: "unused var",
        }];
        assert!(check_shader_compilation_messages(&ok_msgs).is_ok());

        let err_msgs = [
            ShaderCompilationMessage {
                msg_type: wgpu_compilation_message_type::WARNING,
                line_num: 1,
                line_pos: 2,
                message: "warn",
            },
            ShaderCompilationMessage {
                msg_type: wgpu_compilation_message_type::ERROR,
                line_num: 10,
                line_pos: 4,
                message: "syntax error",
            },
        ];
        let err = check_shader_compilation_messages(&err_msgs).unwrap_err();
        assert_eq!(err, "line 1:2 warn\nline 10:4 syntax error\n");
    }
}
