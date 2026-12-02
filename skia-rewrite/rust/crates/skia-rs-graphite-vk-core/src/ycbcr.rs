//! Safe Rust port of `src/gpu/graphite/vk/VulkanYcbcrConversion.cpp`:
//! - Bit-packing between `VulkanYcbcrConversionInfo` and `ImmutableSamplerInfo`
//! - `VulkanYcbcrConversion::InfoToString`

use crate::vk_constants::*;

const USES_EXTERNAL_FORMAT_BITS: u32 = 1;
const YCBCR_MODEL_BITS: u32 = 3;
const YCBCR_RANGE_BITS: u32 = 1;
const X_CHROMA_OFFSET_BITS: u32 = 1;
const Y_CHROMA_OFFSET_BITS: u32 = 1;
const CHROMA_FILTER_BITS: u32 = 1;
const FORCE_EXPLICIT_RECON_BITS: u32 = 1;
const COMPONENT_BITS: u32 = 3;
const MATCH_CHROMA_FILTER_BITS: u32 = 1;
const SUPPORTS_LINEAR_FILTER_BITS: u32 = 1;

const USES_EXTERNAL_FORMAT_SHIFT: u32 = 0;
const YCBCR_MODEL_SHIFT: u32 = USES_EXTERNAL_FORMAT_SHIFT + USES_EXTERNAL_FORMAT_BITS;
const YCBCR_RANGE_SHIFT: u32 = YCBCR_MODEL_SHIFT + YCBCR_MODEL_BITS;
const X_CHROMA_OFFSET_SHIFT: u32 = YCBCR_RANGE_SHIFT + YCBCR_RANGE_BITS;
const Y_CHROMA_OFFSET_SHIFT: u32 = X_CHROMA_OFFSET_SHIFT + X_CHROMA_OFFSET_BITS;
const CHROMA_FILTER_SHIFT: u32 = Y_CHROMA_OFFSET_SHIFT + Y_CHROMA_OFFSET_BITS;
const FORCE_EXPLICIT_RECON_SHIFT: u32 = CHROMA_FILTER_SHIFT + CHROMA_FILTER_BITS;
const COMPONENT_R_SHIFT: u32 = FORCE_EXPLICIT_RECON_SHIFT + FORCE_EXPLICIT_RECON_BITS;
const COMPONENT_G_SHIFT: u32 = COMPONENT_R_SHIFT + COMPONENT_BITS;
const COMPONENT_B_SHIFT: u32 = COMPONENT_G_SHIFT + COMPONENT_BITS;
const COMPONENT_A_SHIFT: u32 = COMPONENT_B_SHIFT + COMPONENT_BITS;
const MATCH_CHROMA_FILTER_SHIFT: u32 = COMPONENT_A_SHIFT + COMPONENT_BITS;
const SUPPORTS_LINEAR_FILTER_SHIFT: u32 = MATCH_CHROMA_FILTER_SHIFT + MATCH_CHROMA_FILTER_BITS;

const USE_EXTERNAL_FORMAT_MASK: u32 =
    ((1u32 << USES_EXTERNAL_FORMAT_BITS) - 1) << USES_EXTERNAL_FORMAT_SHIFT;
const YCBCR_MODEL_MASK: u32 = ((1u32 << YCBCR_MODEL_BITS) - 1) << YCBCR_MODEL_SHIFT;
const YCBCR_RANGE_MASK: u32 = ((1u32 << YCBCR_RANGE_BITS) - 1) << YCBCR_RANGE_SHIFT;
const X_CHROMA_OFFSET_MASK: u32 = ((1u32 << X_CHROMA_OFFSET_BITS) - 1) << X_CHROMA_OFFSET_SHIFT;
const Y_CHROMA_OFFSET_MASK: u32 = ((1u32 << Y_CHROMA_OFFSET_BITS) - 1) << Y_CHROMA_OFFSET_SHIFT;
const CHROMA_FILTER_MASK: u32 = ((1u32 << CHROMA_FILTER_BITS) - 1) << CHROMA_FILTER_SHIFT;
const FORCE_EXPLICIT_RECON_MASK: u32 =
    ((1u32 << FORCE_EXPLICIT_RECON_BITS) - 1) << FORCE_EXPLICIT_RECON_SHIFT;
const COMPONENT_R_MASK: u32 = ((1u32 << COMPONENT_BITS) - 1) << COMPONENT_R_SHIFT;
const COMPONENT_G_MASK: u32 = ((1u32 << COMPONENT_BITS) - 1) << COMPONENT_G_SHIFT;
const COMPONENT_B_MASK: u32 = ((1u32 << COMPONENT_BITS) - 1) << COMPONENT_B_SHIFT;
const COMPONENT_A_MASK: u32 = ((1u32 << COMPONENT_BITS) - 1) << COMPONENT_A_SHIFT;
const MATCH_CHROMA_FILTER_MASK: u32 =
    ((1u32 << MATCH_CHROMA_FILTER_BITS) - 1) << MATCH_CHROMA_FILTER_SHIFT;
const SUPPORTS_LINEAR_FILTER_MASK: u32 =
    ((1u32 << SUPPORTS_LINEAR_FILTER_BITS) - 1) << SUPPORTS_LINEAR_FILTER_SHIFT;

const _: () = assert!(SUPPORTS_LINEAR_FILTER_SHIFT + SUPPORTS_LINEAR_FILTER_BITS <= 32);

/// Plain-data mirror of `skgpu::VulkanYcbcrConversionInfo`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct YcbcrConversionInfo {
    pub format: u32,
    pub external_format: u64,
    pub model: u32,
    pub range: u32,
    pub x_chroma_offset: u32,
    pub y_chroma_offset: u32,
    pub chroma_filter: u32,
    pub force_explicit_reconstruction: u32,
    pub component_r: u32,
    pub component_g: u32,
    pub component_b: u32,
    pub component_a: u32,
    pub sampler_filter_must_match_chroma_filter: bool,
    pub supports_linear_filter: bool,
}

impl YcbcrConversionInfo {
    #[inline]
    pub const fn is_valid(&self) -> bool {
        self.model != VK_SAMPLER_YCBCR_MODEL_CONVERSION_RGB_IDENTITY || self.has_external_format()
    }

    #[inline]
    pub const fn has_external_format(&self) -> bool {
        self.external_format != 0
    }
}

/// Plain-data mirror of `skgpu::graphite::ImmutableSamplerInfo`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
#[repr(C)]
pub struct ImmutableSamplerInfoData {
    pub non_format_ycbcr_conversion_info: u32,
    pub format: u64,
}

/// Exact port of `VulkanYcbcrConversion::ToImmutableSamplerInfo`.
#[inline]
pub const fn to_immutable_sampler_info(info: &YcbcrConversionInfo) -> ImmutableSamplerInfoData {
    let uses_external_format = info.has_external_format();
    let non_format = ((uses_external_format as u32) << USES_EXTERNAL_FORMAT_SHIFT)
        | (info.model << YCBCR_MODEL_SHIFT)
        | (info.range << YCBCR_RANGE_SHIFT)
        | (info.x_chroma_offset << X_CHROMA_OFFSET_SHIFT)
        | (info.y_chroma_offset << Y_CHROMA_OFFSET_SHIFT)
        | (info.chroma_filter << CHROMA_FILTER_SHIFT)
        | (info.force_explicit_reconstruction << FORCE_EXPLICIT_RECON_SHIFT)
        | (info.component_r << COMPONENT_R_SHIFT)
        | (info.component_g << COMPONENT_G_SHIFT)
        | (info.component_b << COMPONENT_B_SHIFT)
        | (info.component_a << COMPONENT_A_SHIFT)
        | ((info.sampler_filter_must_match_chroma_filter as u32) << MATCH_CHROMA_FILTER_SHIFT)
        | ((info.supports_linear_filter as u32) << SUPPORTS_LINEAR_FILTER_SHIFT);

    let format = if uses_external_format {
        info.external_format
    } else {
        info.format as u64
    };

    ImmutableSamplerInfoData {
        non_format_ycbcr_conversion_info: non_format,
        format,
    }
}

/// Exact port of `VulkanYcbcrConversion::FromImmutableSamplerInfo`.
#[inline]
pub const fn from_immutable_sampler_info(info: ImmutableSamplerInfoData) -> YcbcrConversionInfo {
    let non_format = info.non_format_ycbcr_conversion_info;

    let uses_external_format =
        ((non_format >> USES_EXTERNAL_FORMAT_SHIFT) & USE_EXTERNAL_FORMAT_MASK) != 0;
    let (format, external_format) = if uses_external_format {
        (VK_FORMAT_UNDEFINED, info.format)
    } else {
        (info.format as u32, 0u64)
    };

    YcbcrConversionInfo {
        format,
        external_format,
        model: (non_format & YCBCR_MODEL_MASK) >> YCBCR_MODEL_SHIFT,
        range: (non_format & YCBCR_RANGE_MASK) >> YCBCR_RANGE_SHIFT,
        x_chroma_offset: (non_format & X_CHROMA_OFFSET_MASK) >> X_CHROMA_OFFSET_SHIFT,
        y_chroma_offset: (non_format & Y_CHROMA_OFFSET_MASK) >> Y_CHROMA_OFFSET_SHIFT,
        chroma_filter: (non_format & CHROMA_FILTER_MASK) >> CHROMA_FILTER_SHIFT,
        force_explicit_reconstruction: (non_format & FORCE_EXPLICIT_RECON_MASK)
            >> FORCE_EXPLICIT_RECON_SHIFT,
        component_r: (non_format & COMPONENT_R_MASK) >> COMPONENT_R_SHIFT,
        component_g: (non_format & COMPONENT_G_MASK) >> COMPONENT_G_SHIFT,
        component_b: (non_format & COMPONENT_B_MASK) >> COMPONENT_B_SHIFT,
        component_a: (non_format & COMPONENT_A_MASK) >> COMPONENT_A_SHIFT,
        sampler_filter_must_match_chroma_filter: ((non_format & MATCH_CHROMA_FILTER_MASK)
            >> MATCH_CHROMA_FILTER_SHIFT)
            != 0,
        supports_linear_filter: ((non_format & SUPPORTS_LINEAR_FILTER_MASK)
            >> SUPPORTS_LINEAR_FILTER_SHIFT)
            != 0,
    }
}

#[inline]
const fn vk_model_to_str(model: u32) -> &'static str {
    match model {
        VK_SAMPLER_YCBCR_MODEL_CONVERSION_RGB_IDENTITY => "RGB-I",
        VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_IDENTITY => "YCbCr-I",
        VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709 => "709",
        VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_601 => "601",
        VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_2020 => "2020",
        _ => "unknown",
    }
}

#[inline]
const fn vk_range_to_str(range: u32) -> &'static str {
    match range {
        VK_SAMPLER_YCBCR_RANGE_ITU_FULL => "full",
        VK_SAMPLER_YCBCR_RANGE_ITU_NARROW => "narrow",
        _ => "unknown",
    }
}

#[inline]
const fn vk_chroma_filter_to_str(filter: u32) -> &'static str {
    match filter {
        VK_FILTER_NEAREST => "nearest",
        VK_FILTER_LINEAR => "linear",
        VK_FILTER_CUBIC_EXT => "cubic",
        _ => "unknown",
    }
}

#[inline]
const fn vk_swizzle_to_char(swizzle: u32, identity_answer: char) -> char {
    match swizzle {
        VK_COMPONENT_SWIZZLE_IDENTITY => identity_answer,
        VK_COMPONENT_SWIZZLE_ZERO => '0',
        VK_COMPONENT_SWIZZLE_ONE => '1',
        VK_COMPONENT_SWIZZLE_R => 'r',
        VK_COMPONENT_SWIZZLE_G => 'g',
        VK_COMPONENT_SWIZZLE_B => 'b',
        VK_COMPONENT_SWIZZLE_A => 'a',
        _ => '?',
    }
}

/// Exact port of `VulkanYcbcrConversion::InfoToString`.
pub fn info_to_string(info: &YcbcrConversionInfo) -> String {
    if !info.is_valid() {
        return String::new();
    }

    let mut result = String::with_capacity(64);
    if info.has_external_format() {
        result.push('x');
        result.push_str(&info.external_format.to_string());
    } else {
        result.push_str(&(info.format as i32).to_string());
    }

    result.push(' ');
    result.push_str(vk_model_to_str(info.model));
    result.push('+');
    result.push_str(vk_range_to_str(info.range));
    result.push_str(if info.x_chroma_offset != 0 {
        " mid"
    } else {
        " cos"
    });
    result.push_str(if info.y_chroma_offset != 0 {
        " mid "
    } else {
        " cos "
    });
    result.push_str(vk_chroma_filter_to_str(info.chroma_filter));
    result.push_str(if info.force_explicit_reconstruction != 0 {
        " T "
    } else {
        " F "
    });
    result.push(vk_swizzle_to_char(info.component_r, 'r'));
    result.push(vk_swizzle_to_char(info.component_g, 'g'));
    result.push(vk_swizzle_to_char(info.component_b, 'b'));
    result.push(vk_swizzle_to_char(info.component_a, 'a'));
    result.push_str(" cf");
    result.push(if info.sampler_filter_must_match_chroma_filter {
        '1'
    } else {
        '0'
    });
    result.push_str("lf");
    result.push(if info.supports_linear_filter { '1' } else { '0' });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ycbcr_roundtrip_regular_format() {
        let info = YcbcrConversionInfo {
            format: VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
            external_format: 0,
            model: VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709,
            range: VK_SAMPLER_YCBCR_RANGE_ITU_NARROW,
            x_chroma_offset: VK_CHROMA_LOCATION_MIDPOINT,
            y_chroma_offset: VK_CHROMA_LOCATION_COSITED_EVEN,
            chroma_filter: VK_FILTER_LINEAR,
            force_explicit_reconstruction: 1,
            component_r: VK_COMPONENT_SWIZZLE_IDENTITY,
            component_g: VK_COMPONENT_SWIZZLE_G,
            component_b: VK_COMPONENT_SWIZZLE_ZERO,
            component_a: VK_COMPONENT_SWIZZLE_ONE,
            sampler_filter_must_match_chroma_filter: true,
            supports_linear_filter: true,
        };
        assert!(info.is_valid());
        let packed = to_immutable_sampler_info(&info);
        let unpacked = from_immutable_sampler_info(packed);
        assert_eq!(info, unpacked);
        assert_eq!(
            info_to_string(&info),
            "1000156003 709+narrow mid cos linear T rg01 cf1lf1"
        );
    }

    #[test]
    fn test_ycbcr_roundtrip_external_format() {
        let info = YcbcrConversionInfo {
            format: VK_FORMAT_UNDEFINED,
            external_format: 0x1234_5678_9ABC,
            model: VK_SAMPLER_YCBCR_MODEL_CONVERSION_RGB_IDENTITY,
            range: VK_SAMPLER_YCBCR_RANGE_ITU_FULL,
            x_chroma_offset: VK_CHROMA_LOCATION_COSITED_EVEN,
            y_chroma_offset: VK_CHROMA_LOCATION_MIDPOINT,
            chroma_filter: VK_FILTER_NEAREST,
            force_explicit_reconstruction: 0,
            component_r: VK_COMPONENT_SWIZZLE_IDENTITY,
            component_g: VK_COMPONENT_SWIZZLE_IDENTITY,
            component_b: VK_COMPONENT_SWIZZLE_IDENTITY,
            component_a: VK_COMPONENT_SWIZZLE_IDENTITY,
            sampler_filter_must_match_chroma_filter: false,
            supports_linear_filter: false,
        };
        assert!(info.is_valid());
        let packed = to_immutable_sampler_info(&info);
        assert_eq!(packed.format, 0x1234_5678_9ABC);
        let unpacked = from_immutable_sampler_info(packed);
        assert_eq!(info, unpacked);
        assert_eq!(
            info_to_string(&info),
            "x20015998343868 RGB-I+full cos mid nearest F rgba cf0lf0"
        );
    }

    #[test]
    fn test_ycbcr_invalid_to_string() {
        let info = YcbcrConversionInfo::default();
        assert!(!info.is_valid());
        assert_eq!(info_to_string(&info), "");
    }
}
