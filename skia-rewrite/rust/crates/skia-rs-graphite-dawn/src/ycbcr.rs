//! Safe Rust port of Dawn YCbCr descriptor utilities in
//! `src/gpu/graphite/dawn/DawnGraphiteUtils.cpp` and `DawnCaps::toString`.

use crate::wgpu_constants::wgpu_filter_mode;

const USES_EXTERNAL_FORMAT_BITS: u32 = 1;
const YCBCR_MODEL_BITS: u32 = 3;
const YCBCR_RANGE_BITS: u32 = 1;
const X_CHROMA_OFFSET_BITS: u32 = 1;
const Y_CHROMA_OFFSET_BITS: u32 = 1;
const CHROMA_FILTER_BITS: u32 = 2;
const FORCE_EXPLICIT_RECON_BITS: u32 = 1;
const COMPONENT_BITS: u32 = 3;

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

/// Plain-data equivalent of `wgpu::YCbCrVkDescriptor` (excluding sType / nextInChain).
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct YcbcrVkDescriptor {
    pub vk_format: u32,
    pub vk_ycbcr_model: u32,
    pub vk_ycbcr_range: u32,
    pub vk_component_swizzle_red: u32,
    pub vk_component_swizzle_green: u32,
    pub vk_component_swizzle_blue: u32,
    pub vk_component_swizzle_alpha: u32,
    pub vk_x_chroma_offset: u32,
    pub vk_y_chroma_offset: u32,
    pub vk_chroma_filter: u32,
    pub force_explicit_reconstruction: u32,
    pub external_format: u64,
}

/// Plain-data equivalent of `skgpu::graphite::ImmutableSamplerInfo`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ImmutableSamplerInfoData {
    pub non_format_ycbcr_conversion_info: u32,
    pub format: u64,
}

/// Exact port of `DawnDescriptorsAreEquivalent`.
#[inline]
pub const fn descriptors_are_equivalent(a: &YcbcrVkDescriptor, b: &YcbcrVkDescriptor) -> bool {
    a.vk_format == b.vk_format
        && a.vk_ycbcr_model == b.vk_ycbcr_model
        && a.vk_ycbcr_range == b.vk_ycbcr_range
        && a.vk_component_swizzle_red == b.vk_component_swizzle_red
        && a.vk_component_swizzle_green == b.vk_component_swizzle_green
        && a.vk_component_swizzle_blue == b.vk_component_swizzle_blue
        && a.vk_component_swizzle_alpha == b.vk_component_swizzle_alpha
        && a.vk_x_chroma_offset == b.vk_x_chroma_offset
        && a.vk_y_chroma_offset == b.vk_y_chroma_offset
        && a.vk_chroma_filter == b.vk_chroma_filter
        && a.force_explicit_reconstruction == b.force_explicit_reconstruction
        && a.external_format == b.external_format
}

/// Exact port of `DawnDescriptorIsValid`.
#[inline]
pub const fn descriptor_is_valid(desc: &YcbcrVkDescriptor) -> bool {
    let default_desc = YcbcrVkDescriptor {
        vk_format: 0,
        vk_ycbcr_model: 0,
        vk_ycbcr_range: 0,
        vk_component_swizzle_red: 0,
        vk_component_swizzle_green: 0,
        vk_component_swizzle_blue: 0,
        vk_component_swizzle_alpha: 0,
        vk_x_chroma_offset: 0,
        vk_y_chroma_offset: 0,
        vk_chroma_filter: 0,
        force_explicit_reconstruction: 0,
        external_format: 0,
    };
    !descriptors_are_equivalent(desc, &default_desc)
}

/// Exact port of `DawnDescriptorUsesExternalFormat`.
#[inline]
pub const fn descriptor_uses_external_format(desc: &YcbcrVkDescriptor) -> bool {
    desc.external_format != 0
}

/// Exact port of `DawnDescriptorToImmutableSamplerInfo`.
pub const fn descriptor_to_immutable_sampler_info(
    desc: &YcbcrVkDescriptor,
) -> ImmutableSamplerInfoData {
    let uses_external = descriptor_uses_external_format(desc);
    let non_format = ((uses_external as u32) << USES_EXTERNAL_FORMAT_SHIFT)
        | (desc.vk_ycbcr_model << YCBCR_MODEL_SHIFT)
        | (desc.vk_ycbcr_range << YCBCR_RANGE_SHIFT)
        | (desc.vk_x_chroma_offset << X_CHROMA_OFFSET_SHIFT)
        | (desc.vk_y_chroma_offset << Y_CHROMA_OFFSET_SHIFT)
        | (desc.vk_chroma_filter << CHROMA_FILTER_SHIFT)
        | (desc.force_explicit_reconstruction << FORCE_EXPLICIT_RECON_SHIFT)
        | (desc.vk_component_swizzle_red << COMPONENT_R_SHIFT)
        | (desc.vk_component_swizzle_green << COMPONENT_G_SHIFT)
        | (desc.vk_component_swizzle_blue << COMPONENT_B_SHIFT)
        | (desc.vk_component_swizzle_alpha << COMPONENT_A_SHIFT);
    let format = if uses_external {
        desc.external_format
    } else {
        desc.vk_format as u64
    };
    ImmutableSamplerInfoData {
        non_format_ycbcr_conversion_info: non_format,
        format,
    }
}

/// Exact port of `DawnDescriptorFromImmutableSamplerInfo`.
pub const fn descriptor_from_immutable_sampler_info(
    info: ImmutableSamplerInfoData,
) -> YcbcrVkDescriptor {
    let non_format = info.non_format_ycbcr_conversion_info;
    let uses_external = ((non_format >> USES_EXTERNAL_FORMAT_SHIFT) & USE_EXTERNAL_FORMAT_MASK) != 0;
    let (vk_format, external_format) = if uses_external {
        (0u32, info.format)
    } else {
        (info.format as u32, 0u64)
    };
    YcbcrVkDescriptor {
        vk_format,
        vk_ycbcr_model: (non_format & YCBCR_MODEL_MASK) >> YCBCR_MODEL_SHIFT,
        vk_ycbcr_range: (non_format & YCBCR_RANGE_MASK) >> YCBCR_RANGE_SHIFT,
        vk_component_swizzle_red: (non_format & COMPONENT_R_MASK) >> COMPONENT_R_SHIFT,
        vk_component_swizzle_green: (non_format & COMPONENT_G_MASK) >> COMPONENT_G_SHIFT,
        vk_component_swizzle_blue: (non_format & COMPONENT_B_MASK) >> COMPONENT_B_SHIFT,
        vk_component_swizzle_alpha: (non_format & COMPONENT_A_MASK) >> COMPONENT_A_SHIFT,
        vk_x_chroma_offset: (non_format & X_CHROMA_OFFSET_MASK) >> X_CHROMA_OFFSET_SHIFT,
        vk_y_chroma_offset: (non_format & Y_CHROMA_OFFSET_MASK) >> Y_CHROMA_OFFSET_SHIFT,
        vk_chroma_filter: (non_format & CHROMA_FILTER_MASK) >> CHROMA_FILTER_SHIFT,
        force_explicit_reconstruction: (non_format & FORCE_EXPLICIT_RECON_MASK)
            >> FORCE_EXPLICIT_RECON_SHIFT,
        external_format,
    }
}

fn filter_mode_to_str(mode: u32) -> &'static str {
    match mode {
        wgpu_filter_mode::UNDEFINED => "undefined",
        wgpu_filter_mode::NEAREST => "nearest",
        wgpu_filter_mode::LINEAR => "linear",
        _ => "undefined",
    }
}

fn model_to_str(c: u32) -> &'static str {
    match c {
        0 => "RGB-I",
        1 => "YCbCr-I",
        2 => "709",
        3 => "601",
        4 => "2020",
        _ => "unknown",
    }
}

fn range_to_str(r: u32) -> &'static str {
    match r {
        0 => "full",
        1 => "narrow",
        _ => "unknown",
    }
}

fn swizzle_to_char(c: u32, identity_answer: char) -> char {
    match c {
        0 => identity_answer,
        1 => '0',
        2 => '1',
        3 => 'r',
        4 => 'g',
        5 => 'b',
        6 => 'a',
        _ => '?',
    }
}

/// Exact port of `DawnCaps::toString(const ImmutableSamplerInfo&)`.
pub fn format_immutable_sampler_info(info: ImmutableSamplerInfoData) -> String {
    let desc = descriptor_from_immutable_sampler_info(info);
    if !descriptor_is_valid(&desc) {
        return String::new();
    }

    let mut result = String::new();
    if desc.vk_format == 0 {
        result.push('x');
        result.push_str(&desc.external_format.to_string());
    } else {
        result.push_str(&desc.vk_format.to_string());
    }

    result.push(' ');
    result.push_str(model_to_str(desc.vk_ycbcr_model));
    result.push('+');
    result.push_str(range_to_str(desc.vk_ycbcr_range));
    result.push_str(if desc.vk_x_chroma_offset != 0 {
        " mid"
    } else {
        " cos"
    });
    result.push_str(if desc.vk_y_chroma_offset != 0 {
        " mid "
    } else {
        " cos "
    });
    result.push_str(filter_mode_to_str(desc.vk_chroma_filter));
    result.push_str(if desc.force_explicit_reconstruction != 0 {
        " T "
    } else {
        " F "
    });
    result.push(swizzle_to_char(desc.vk_component_swizzle_red, 'r'));
    result.push(swizzle_to_char(desc.vk_component_swizzle_green, 'g'));
    result.push(swizzle_to_char(desc.vk_component_swizzle_blue, 'b'));
    result.push(swizzle_to_char(desc.vk_component_swizzle_alpha, 'a'));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bit_layout_fits_in_u32() {
        assert!(COMPONENT_A_SHIFT + COMPONENT_BITS <= 32);
    }

    #[test]
    fn default_descriptor_is_invalid() {
        let d = YcbcrVkDescriptor::default();
        assert!(!descriptor_is_valid(&d));
        assert!(descriptors_are_equivalent(&d, &YcbcrVkDescriptor::default()));
        assert_eq!(
            format_immutable_sampler_info(ImmutableSamplerInfoData::default()),
            ""
        );
    }

    #[test]
    fn roundtrip_known_format_and_string() {
        let desc = YcbcrVkDescriptor {
            vk_format: 1000156003,
            vk_ycbcr_model: 2, // 709
            vk_ycbcr_range: 1, // narrow
            vk_component_swizzle_red: 0,
            vk_component_swizzle_green: 4,
            vk_component_swizzle_blue: 5,
            vk_component_swizzle_alpha: 2, // '1'
            vk_x_chroma_offset: 1,         // mid
            vk_y_chroma_offset: 0,         // cos
            vk_chroma_filter: wgpu_filter_mode::LINEAR,
            force_explicit_reconstruction: 1,
            external_format: 0,
        };
        assert!(descriptor_is_valid(&desc));
        assert!(!descriptor_uses_external_format(&desc));
        let packed = descriptor_to_immutable_sampler_info(&desc);
        let unpacked = descriptor_from_immutable_sampler_info(packed);
        assert_eq!(desc, unpacked);
        assert_eq!(
            format_immutable_sampler_info(packed),
            "1000156003 709+narrow mid cos linear T rgb1"
        );
    }

    #[test]
    fn roundtrip_external_format_and_string() {
        let desc = YcbcrVkDescriptor {
            vk_format: 0,
            vk_ycbcr_model: 3, // 601
            vk_ycbcr_range: 0, // full
            vk_component_swizzle_red: 3,
            vk_component_swizzle_green: 4,
            vk_component_swizzle_blue: 5,
            vk_component_swizzle_alpha: 6,
            vk_x_chroma_offset: 0,
            vk_y_chroma_offset: 1,
            vk_chroma_filter: wgpu_filter_mode::NEAREST,
            force_explicit_reconstruction: 0,
            external_format: 0x1234_5678_9ABC_DEF0,
        };
        assert!(descriptor_uses_external_format(&desc));
        let packed = descriptor_to_immutable_sampler_info(&desc);
        let unpacked = descriptor_from_immutable_sampler_info(packed);
        assert_eq!(desc, unpacked);
        assert_eq!(
            format_immutable_sampler_info(packed),
            format!("x{} 601+full cos mid nearest F rgba", 0x1234_5678_9ABC_DEF0u64)
        );
    }
}
