//! Safe Rust implementation of `src/gpu/vk/VulkanUtilsPriv.cpp` and
//! `src/gpu/vk/VulkanUtilsPriv.h` format/driver/YCbCr/device-lost/version helpers.

use crate::vk_types::{
    vk_api_version_major, vk_api_version_minor, SK_COLOR_CHANNEL_FLAGS_RG,
    SK_COLOR_CHANNEL_FLAGS_RGB, SK_COLOR_CHANNEL_FLAGS_RGBA, SK_COLOR_CHANNEL_FLAG_RED,
    VK_API_VERSION_1_1, VK_CHROMA_LOCATION_COSITED_EVEN, VK_CHROMA_LOCATION_MIDPOINT,
    VK_COMPONENT_SWIZZLE_A, VK_COMPONENT_SWIZZLE_B, VK_COMPONENT_SWIZZLE_G,
    VK_COMPONENT_SWIZZLE_IDENTITY, VK_COMPONENT_SWIZZLE_ONE, VK_COMPONENT_SWIZZLE_R,
    VK_COMPONENT_SWIZZLE_ZERO, VK_DRIVER_ID_INTEL_PROPRIETARY_WINDOWS, VK_DRIVER_ID_MOLTENVK,
    VK_DRIVER_ID_NVIDIA_PROPRIETARY, VK_DRIVER_ID_QUALCOMM_PROPRIETARY,
    VK_FILTER_LINEAR, VK_FILTER_NEAREST, VK_FORMAT_A2B10G10R10_UNORM_PACK32,
    VK_FORMAT_A2R10G10B10_UNORM_PACK32, VK_FORMAT_B4G4R4A4_UNORM_PACK16,
    VK_FORMAT_B5G6R5_UNORM_PACK16, VK_FORMAT_B8G8R8A8_UNORM, VK_FORMAT_BC1_RGBA_UNORM_BLOCK,
    VK_FORMAT_BC1_RGB_UNORM_BLOCK, VK_FORMAT_D16_UNORM, VK_FORMAT_D24_UNORM_S8_UINT,
    VK_FORMAT_D32_SFLOAT, VK_FORMAT_D32_SFLOAT_S8_UINT, VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK,
    VK_FORMAT_FEATURE_COSITED_CHROMA_SAMPLES_BIT, VK_FORMAT_FEATURE_MIDPOINT_CHROMA_SAMPLES_BIT,
    VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT,
    VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_CHROMA_RECONSTRUCTION_EXPLICIT_FORCEABLE_BIT,
    VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER_BIT,
    VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_SEPARATE_RECONSTRUCTION_FILTER_BIT,
    VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16, VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
    VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM, VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16,
    VK_FORMAT_R16G16B16A16_SFLOAT, VK_FORMAT_R16G16B16A16_UNORM, VK_FORMAT_R16G16_SFLOAT,
    VK_FORMAT_R16G16_UNORM, VK_FORMAT_R16_SFLOAT, VK_FORMAT_R16_UNORM,
    VK_FORMAT_R32G32B32A32_SFLOAT, VK_FORMAT_R4G4B4A4_UNORM_PACK16,
    VK_FORMAT_R5G6B5_UNORM_PACK16, VK_FORMAT_R8G8B8A8_SRGB, VK_FORMAT_R8G8B8A8_UNORM,
    VK_FORMAT_R8G8B8_UNORM, VK_FORMAT_R8G8_UNORM, VK_FORMAT_R8_UNORM, VK_FORMAT_S8_UINT,
    VK_FORMAT_UNDEFINED, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT,
    VK_SAMPLER_YCBCR_MODEL_CONVERSION_RGB_IDENTITY,
    VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_2020, VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_601,
    VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709,
    VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_IDENTITY, VK_SAMPLER_YCBCR_RANGE_ITU_FULL,
    VK_SAMPLER_YCBCR_RANGE_ITU_NARROW,
};

// ============================================================================
// DriverVersion parsing (`ParseVulkanDriverVersion`)
// ============================================================================

/// GPU driver version, mirroring `skgpu::DriverVersion`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
#[repr(C)]
pub struct DriverVersion {
    pub major: u32,
    pub minor: u32,
}

impl DriverVersion {
    #[inline]
    pub const fn new(major: u32, minor: u32) -> Self {
        Self { major, minor }
    }
}

/// Parses `VkPhysicalDeviceProperties::driverVersion` according to `VkDriverId`,
/// matching `skgpu::ParseVulkanDriverVersion`.
#[inline]
pub const fn parse_vulkan_driver_version(driver_id: u32, driver_version: u32) -> DriverVersion {
    match driver_id {
        VK_DRIVER_ID_INTEL_PROPRIETARY_WINDOWS => {
            // Major (18 bits) | Minor (14 bits)
            DriverVersion::new(driver_version >> 14, driver_version & 0x3FFF)
        }
        VK_DRIVER_ID_NVIDIA_PROPRIETARY => {
            // Major (10 bits) | Minor (8 bits) | SubMinor (8 bits) | Patch (6 bits)
            DriverVersion::new(driver_version >> 22, (driver_version >> 14) & 0xFF)
        }
        VK_DRIVER_ID_QUALCOMM_PROPRIETARY => {
            if (driver_version & 0x8000_0000) != 0 {
                DriverVersion::new(
                    vk_api_version_major(driver_version) | 512,
                    vk_api_version_minor(driver_version),
                )
            } else {
                DriverVersion::new(0, driver_version)
            }
        }
        VK_DRIVER_ID_MOLTENVK => {
            // Major * 10000 + Minor * 100 + patch
            DriverVersion::new(driver_version / 10000, (driver_version / 100) % 100)
        }
        _ => DriverVersion::new(
            vk_api_version_major(driver_version),
            vk_api_version_minor(driver_version),
        ),
    }
}

// ============================================================================
// MakeInterface API version clamping & validation
// ============================================================================

/// Result of resolving Vulkan instance & physical device versions in `MakeInterface`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ResolvedApiVersions {
    pub instance_version: u32,
    pub phys_dev_version: u32,
    pub valid: bool,
}

/// Computes clamped `(instance_version, phys_dev_version)` and checks the
/// Vulkan 1.1 minimum requirement, matching `skgpu::MakeInterface`.
#[inline]
pub const fn resolve_make_interface_versions(
    raw_instance_version: u32,
    raw_phys_dev_version: u32,
    max_api_version: u32,
) -> ResolvedApiVersions {
    let api_version = if max_api_version != 0 {
        max_api_version
    } else {
        raw_instance_version
    };
    let instance_version = if raw_instance_version < api_version {
        raw_instance_version
    } else {
        api_version
    };
    let phys_dev_version = if raw_phys_dev_version < api_version {
        raw_phys_dev_version
    } else {
        api_version
    };
    let valid = instance_version >= VK_API_VERSION_1_1 && phys_dev_version >= VK_API_VERSION_1_1;
    ResolvedApiVersions {
        instance_version,
        phys_dev_version,
        valid,
    }
}

// ============================================================================
// YCbCr conversion resolution (`VulkanYcbcrConversionInfo`)
// ============================================================================

/// Result of resolving `VulkanYcbcrConversionInfo` filter/feature constraints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub struct ResolvedYcbcrFlags {
    pub chroma_filter: u32,
    pub sampler_filter_must_match_chroma_filter: bool,
    pub supports_linear_filter: bool,
    pub debug_features_valid: bool,
}

/// Validates and resolves `VulkanYcbcrConversionInfo` constructor fields against
/// `VkFormatFeatureFlags`, matching `VulkanYcbcrConversionInfo::VulkanYcbcrConversionInfo`.
#[inline]
pub const fn resolve_ycbcr_conversion_flags(
    format: u32,
    x_chroma_offset: u32,
    y_chroma_offset: u32,
    mut chroma_filter: u32,
    force_explicit_reconstruction: u32,
    format_features: u32,
) -> ResolvedYcbcrFlags {
    const IGNORED_FLAGS: u32 =
        VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_SEPARATE_RECONSTRUCTION_FILTER_BIT
            | VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT;

    let mut debug_features_valid = true;
    if format == VK_FORMAT_UNDEFINED && (format_features & !IGNORED_FLAGS) != 0 {
        if (x_chroma_offset == VK_CHROMA_LOCATION_MIDPOINT
            || y_chroma_offset == VK_CHROMA_LOCATION_MIDPOINT)
            && (format_features & VK_FORMAT_FEATURE_MIDPOINT_CHROMA_SAMPLES_BIT) == 0
        {
            debug_features_valid = false;
        }
        if (x_chroma_offset == VK_CHROMA_LOCATION_COSITED_EVEN
            || y_chroma_offset == VK_CHROMA_LOCATION_COSITED_EVEN)
            && (format_features & VK_FORMAT_FEATURE_COSITED_CHROMA_SAMPLES_BIT) == 0
        {
            debug_features_valid = false;
        }
        if chroma_filter == VK_FILTER_LINEAR
            && (format_features
                & VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER_BIT)
                == 0
        {
            debug_features_valid = false;
        }
        if force_explicit_reconstruction != 0
            && (format_features
                & VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_CHROMA_RECONSTRUCTION_EXPLICIT_FORCEABLE_BIT)
                == 0
        {
            debug_features_valid = false;
        }
    }

    let sampler_filter_must_match_chroma_filter = (format_features
        & VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_SEPARATE_RECONSTRUCTION_FILTER_BIT)
        == 0;
    let supports_linear_filter =
        (format_features & VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT) != 0;

    if sampler_filter_must_match_chroma_filter && !supports_linear_filter {
        chroma_filter = VK_FILTER_NEAREST;
    }

    ResolvedYcbcrFlags {
        chroma_filter,
        sampler_filter_must_match_chroma_filter,
        supports_linear_filter,
        debug_features_valid,
    }
}

/// Computes the `requiredSamplerFilter` optional output of
/// `VulkanYcbcrConversionInfo::toVkSamplerYcbcrConversionCreateInfo`.
#[inline]
pub const fn ycbcr_required_sampler_filter(
    chroma_filter: u32,
    sampler_filter_must_match_chroma_filter: bool,
    supports_linear_filter: bool,
) -> Option<u32> {
    if sampler_filter_must_match_chroma_filter {
        Some(chroma_filter)
    } else if !supports_linear_filter {
        Some(VK_FILTER_NEAREST)
    } else {
        None
    }
}

/// Computes `chromaFilter` from Android AHB format features, matching
/// `GetYcbcrConversionInfoFromFormatProps`.
#[inline]
pub const fn ahb_ycbcr_chroma_filter(format_features: u32) -> u32 {
    if (format_features & VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER_BIT) != 0 {
        VK_FILTER_LINEAR
    } else {
        VK_FILTER_NEAREST
    }
}

/// Selects a compatible memory type index for AHB import, matching
/// `AllocateAndBindImageMemory`: prefers a `DEVICE_LOCAL` heap in `memory_type_bits`,
/// falling back to the lowest set bit (`ffs(memory_type_bits) - 1`).
#[inline]
pub fn select_ahb_memory_type_index(
    memory_type_bits: u32,
    memory_type_property_flags: &[u32],
) -> Option<u32> {
    for (i, &prop_flags) in memory_type_property_flags.iter().enumerate() {
        if i < 32
            && (memory_type_bits & (1u32 << i)) != 0
            && (prop_flags & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT)
                == VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT
        {
            return Some(i as u32);
        }
    }
    if memory_type_bits != 0 {
        Some(memory_type_bits.trailing_zeros())
    } else {
        None
    }
}

// ============================================================================
// Device lost message formatting (`InvokeDeviceLostCallback`)
// ============================================================================

/// Exact diagnostic message for `InvokeDeviceLostCallback` when `isUnknownError` is true.
pub const DEVICE_LOST_UNKNOWN_ERROR_MSG: &str = "No details: A VK_UNKNOWN_ERROR has occured.";
/// Exact diagnostic message when `VK_EXT_device_fault` is unavailable/disabled.
pub const DEVICE_LOST_NO_EXT_MSG: &str =
    "No details: VK_EXT_device_fault not available/enabled.";

/// Formats the diagnostic message when `vkGetDeviceFaultInfoEXT` fails on count query.
pub fn format_device_fault_count_error(vk_result: i32) -> String {
    format!("No details: VK_EXT_device_fault error counting failed: {vk_result}")
}

/// Formats the diagnostic message when `vkGetDeviceFaultInfoEXT` fails on info query.
pub fn format_device_fault_info_error(vk_result: i32) -> String {
    format!("No details: VK_EXT_device_fault info dumping failed: {vk_result}")
}

// ============================================================================
// VkFormat metadata tables (matching `VulkanUtilsPriv.h`)
// ============================================================================

#[inline]
pub const fn vk_format_channels(vk_format: u32) -> u32 {
    match vk_format {
        VK_FORMAT_R8G8B8A8_UNORM
        | VK_FORMAT_B8G8R8A8_UNORM
        | VK_FORMAT_R16G16B16A16_SFLOAT
        | VK_FORMAT_A2B10G10R10_UNORM_PACK32
        | VK_FORMAT_A2R10G10B10_UNORM_PACK32
        | VK_FORMAT_B4G4R4A4_UNORM_PACK16
        | VK_FORMAT_R4G4B4A4_UNORM_PACK16
        | VK_FORMAT_R8G8B8A8_SRGB
        | VK_FORMAT_BC1_RGBA_UNORM_BLOCK
        | VK_FORMAT_R16G16B16A16_UNORM => SK_COLOR_CHANNEL_FLAGS_RGBA,

        VK_FORMAT_R5G6B5_UNORM_PACK16
        | VK_FORMAT_B5G6R5_UNORM_PACK16
        | VK_FORMAT_R8G8B8_UNORM
        | VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK
        | VK_FORMAT_BC1_RGB_UNORM_BLOCK => SK_COLOR_CHANNEL_FLAGS_RGB,

        VK_FORMAT_R8G8_UNORM | VK_FORMAT_R16G16_UNORM | VK_FORMAT_R16G16_SFLOAT => {
            SK_COLOR_CHANNEL_FLAGS_RG
        }

        VK_FORMAT_R8_UNORM | VK_FORMAT_R16_SFLOAT | VK_FORMAT_R16_UNORM => {
            SK_COLOR_CHANNEL_FLAG_RED
        }

        _ => 0,
    }
}

#[inline]
pub const fn vk_format_bytes_per_block(vk_format: u32) -> usize {
    match vk_format {
        VK_FORMAT_R8_UNORM | VK_FORMAT_S8_UINT => 1,
        VK_FORMAT_R5G6B5_UNORM_PACK16
        | VK_FORMAT_B5G6R5_UNORM_PACK16
        | VK_FORMAT_R16_SFLOAT
        | VK_FORMAT_R8G8_UNORM
        | VK_FORMAT_B4G4R4A4_UNORM_PACK16
        | VK_FORMAT_R4G4B4A4_UNORM_PACK16
        | VK_FORMAT_R16_UNORM
        | VK_FORMAT_D16_UNORM => 2,
        VK_FORMAT_R8G8B8_UNORM
        | VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM
        | VK_FORMAT_G8_B8R8_2PLANE_420_UNORM => 3,
        VK_FORMAT_R8G8B8A8_UNORM
        | VK_FORMAT_B8G8R8A8_UNORM
        | VK_FORMAT_A2B10G10R10_UNORM_PACK32
        | VK_FORMAT_A2R10G10B10_UNORM_PACK32
        | VK_FORMAT_R8G8B8A8_SRGB
        | VK_FORMAT_R16G16_UNORM
        | VK_FORMAT_R16G16_SFLOAT
        | VK_FORMAT_D32_SFLOAT
        | VK_FORMAT_D24_UNORM_S8_UINT => 4,
        VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16 => 6,
        VK_FORMAT_R16G16B16A16_SFLOAT
        | VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK
        | VK_FORMAT_BC1_RGB_UNORM_BLOCK
        | VK_FORMAT_BC1_RGBA_UNORM_BLOCK
        | VK_FORMAT_R16G16B16A16_UNORM
        | VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16
        | VK_FORMAT_D32_SFLOAT_S8_UINT => 8,
        _ => 0,
    }
}

#[inline]
pub const fn vk_format_stencil_bits(vk_format: u32) -> i32 {
    match vk_format {
        VK_FORMAT_S8_UINT | VK_FORMAT_D24_UNORM_S8_UINT | VK_FORMAT_D32_SFLOAT_S8_UINT => 8,
        _ => 0,
    }
}

#[inline]
pub const fn vk_format_needs_ycbcr_sampler(vk_format: u32) -> bool {
    matches!(
        vk_format,
        VK_FORMAT_G8_B8R8_2PLANE_420_UNORM
            | VK_FORMAT_G8_B8_R8_3PLANE_420_UNORM
            | VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16
    )
}

#[inline]
pub const fn vk_format_is_compressed(vk_format: u32) -> bool {
    matches!(
        vk_format,
        VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK
            | VK_FORMAT_BC1_RGB_UNORM_BLOCK
            | VK_FORMAT_BC1_RGBA_UNORM_BLOCK
    )
}

#[inline]
pub const fn sample_count_to_vk_sample_count(samples: u32) -> Option<u32> {
    if samples >= 1 && samples.is_power_of_two() && samples <= 16 {
        Some(samples)
    } else {
        None
    }
}

#[inline]
pub const fn vk_format_to_str(vk_format: u32) -> &'static str {
    match vk_format {
        VK_FORMAT_R8G8B8A8_UNORM => "R8G8B8A8_UNORM",
        VK_FORMAT_R8_UNORM => "R8_UNORM",
        VK_FORMAT_B8G8R8A8_UNORM => "B8G8R8A8_UNORM",
        VK_FORMAT_R5G6B5_UNORM_PACK16 => "R5G6B5_UNORM_PACK16",
        VK_FORMAT_B5G6R5_UNORM_PACK16 => "B5G6R5_UNORM_PACK16",
        VK_FORMAT_R16G16B16A16_SFLOAT => "R16G16B16A16_SFLOAT",
        VK_FORMAT_R16_SFLOAT => "R16_SFLOAT",
        VK_FORMAT_R8G8B8_UNORM => "R8G8B8_UNORM",
        VK_FORMAT_R8G8_UNORM => "R8G8_UNORM",
        VK_FORMAT_A2B10G10R10_UNORM_PACK32 => "A2B10G10R10_UNORM_PACK32",
        VK_FORMAT_A2R10G10B10_UNORM_PACK32 => "A2R10G10B10_UNORM_PACK32",
        VK_FORMAT_B4G4R4A4_UNORM_PACK16 => "B4G4R4A4_UNORM_PACK16",
        VK_FORMAT_R4G4B4A4_UNORM_PACK16 => "R4G4B4A4_UNORM_PACK16",
        VK_FORMAT_R32G32B32A32_SFLOAT => "R32G32B32A32_SFLOAT",
        VK_FORMAT_R8G8B8A8_SRGB => "R8G8B8A8_SRGB",
        VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK => "ETC2_R8G8B8_UNORM_BLOCK",
        VK_FORMAT_BC1_RGB_UNORM_BLOCK => "BC1_RGB_UNORM_BLOCK",
        VK_FORMAT_BC1_RGBA_UNORM_BLOCK => "BC1_RGBA_UNORM_BLOCK",
        VK_FORMAT_R16_UNORM => "R16_UNORM",
        VK_FORMAT_R16G16_UNORM => "R16G16_UNORM",
        VK_FORMAT_R16G16B16A16_UNORM => "R16G16B16A16_UNORM",
        VK_FORMAT_R16G16_SFLOAT => "R16G16_SFLOAT",
        VK_FORMAT_S8_UINT => "S8_UINT",
        VK_FORMAT_D16_UNORM => "D16_UNORM",
        VK_FORMAT_D32_SFLOAT => "D32_SFLOAT",
        VK_FORMAT_D24_UNORM_S8_UINT => "D24_UNORM_S8_UINT",
        VK_FORMAT_D32_SFLOAT_S8_UINT => "D32_SFLOAT_S8_UINT",
        _ => "Unknown",
    }
}

#[inline]
pub const fn vk_model_to_str(model: u32) -> &'static str {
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
pub const fn vk_range_to_str(range: u32) -> &'static str {
    match range {
        VK_SAMPLER_YCBCR_RANGE_ITU_FULL => "full",
        VK_SAMPLER_YCBCR_RANGE_ITU_NARROW => "narrow",
        _ => "unknown",
    }
}

#[inline]
pub const fn vk_swizzle_to_char(swizzle: u32, identity_answer: char) -> char {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vk_types::{vk_make_api_version, VK_API_VERSION_1_0, VK_API_VERSION_1_2, VK_API_VERSION_1_3};

    #[test]
    fn parse_driver_versions_all_vendors() {
        // Intel Windows: major (18 bits) | minor (14 bits)
        assert_eq!(
            parse_vulkan_driver_version(VK_DRIVER_ID_INTEL_PROPRIETARY_WINDOWS, (100 << 14) | 1234),
            DriverVersion::new(100, 1234)
        );
        // Nvidia: major (10 bits) | minor (8 bits) | subminor (8 bits) | patch (6 bits)
        let nv = (535 << 22) | (104 << 14) | (5 << 6) | 3;
        assert_eq!(
            parse_vulkan_driver_version(VK_DRIVER_ID_NVIDIA_PROPRIETARY, nv),
            DriverVersion::new(535, 104)
        );
        // Qualcomm new format (top bit set)
        let qcom_new = 0x8000_0000 | vk_make_api_version(0, 0, 615, 0);
        assert_eq!(
            parse_vulkan_driver_version(VK_DRIVER_ID_QUALCOMM_PROPRIETARY, qcom_new),
            DriverVersion::new(512, 615)
        );
        // Qualcomm old format (top bit clear)
        assert_eq!(
            parse_vulkan_driver_version(VK_DRIVER_ID_QUALCOMM_PROPRIETARY, 419),
            DriverVersion::new(0, 419)
        );
        // MoltenVK
        assert_eq!(
            parse_vulkan_driver_version(VK_DRIVER_ID_MOLTENVK, 10207),
            DriverVersion::new(1, 2)
        );
        // Default (Mesa / ARM / AMD / etc.)
        let mesa = vk_make_api_version(0, 24, 1, 3);
        assert_eq!(
            parse_vulkan_driver_version(999, mesa),
            DriverVersion::new(24, 1)
        );
    }

    #[test]
    fn resolve_api_versions_clamping() {
        let r = resolve_make_interface_versions(VK_API_VERSION_1_3, VK_API_VERSION_1_2, 0);
        assert!(r.valid);
        assert_eq!(r.instance_version, VK_API_VERSION_1_3);
        assert_eq!(r.phys_dev_version, VK_API_VERSION_1_2);

        let clamped = resolve_make_interface_versions(
            VK_API_VERSION_1_3,
            VK_API_VERSION_1_3,
            VK_API_VERSION_1_2,
        );
        assert!(clamped.valid);
        assert_eq!(clamped.instance_version, VK_API_VERSION_1_2);
        assert_eq!(clamped.phys_dev_version, VK_API_VERSION_1_2);

        let invalid = resolve_make_interface_versions(VK_API_VERSION_1_0, VK_API_VERSION_1_2, 0);
        assert!(!invalid.valid);
    }

    #[test]
    fn ycbcr_conversion_flag_resolution() {
        // Without separate reconstruction filter AND without linear filter -> forces chroma NEAREST
        let r = resolve_ycbcr_conversion_flags(
            VK_FORMAT_UNDEFINED,
            VK_CHROMA_LOCATION_COSITED_EVEN,
            VK_CHROMA_LOCATION_COSITED_EVEN,
            VK_FILTER_LINEAR,
            0,
            VK_FORMAT_FEATURE_COSITED_CHROMA_SAMPLES_BIT
                | VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER_BIT,
        );
        assert!(r.debug_features_valid);
        assert!(r.sampler_filter_must_match_chroma_filter);
        assert!(!r.supports_linear_filter);
        assert_eq!(r.chroma_filter, VK_FILTER_NEAREST);
        assert_eq!(
            ycbcr_required_sampler_filter(
                r.chroma_filter,
                r.sampler_filter_must_match_chroma_filter,
                r.supports_linear_filter
            ),
            Some(VK_FILTER_NEAREST)
        );

        // With separate reconstruction filter and linear filter -> no required sampler filter
        let r2 = resolve_ycbcr_conversion_flags(
            VK_FORMAT_G8_B8R8_2PLANE_420_UNORM,
            VK_CHROMA_LOCATION_MIDPOINT,
            VK_CHROMA_LOCATION_MIDPOINT,
            VK_FILTER_LINEAR,
            0,
            VK_FORMAT_FEATURE_SAMPLED_IMAGE_YCBCR_CONVERSION_SEPARATE_RECONSTRUCTION_FILTER_BIT
                | VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT,
        );
        assert!(!r2.sampler_filter_must_match_chroma_filter);
        assert!(r2.supports_linear_filter);
        assert_eq!(r2.chroma_filter, VK_FILTER_LINEAR);
        assert_eq!(
            ycbcr_required_sampler_filter(
                r2.chroma_filter,
                r2.sampler_filter_must_match_chroma_filter,
                r2.supports_linear_filter
            ),
            None
        );
    }

    #[test]
    fn ahb_memory_type_selection_prefers_device_local_then_fallback() {
        let props = [0u32, VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT, 0];
        assert_eq!(select_ahb_memory_type_index(0b111, &props), Some(1));
        assert_eq!(select_ahb_memory_type_index(0b101, &props), Some(0));
        assert_eq!(select_ahb_memory_type_index(0b100, &props), Some(2));
        assert_eq!(select_ahb_memory_type_index(0, &props), None);
    }

    #[test]
    fn format_tables_match_skia() {
        assert_eq!(vk_format_channels(VK_FORMAT_R8G8B8A8_UNORM), SK_COLOR_CHANNEL_FLAGS_RGBA);
        assert_eq!(vk_format_channels(VK_FORMAT_R8_UNORM), SK_COLOR_CHANNEL_FLAG_RED);
        assert_eq!(vk_format_channels(VK_FORMAT_D24_UNORM_S8_UINT), 0);
        assert_eq!(vk_format_bytes_per_block(VK_FORMAT_R8G8B8A8_UNORM), 4);
        assert_eq!(vk_format_bytes_per_block(VK_FORMAT_ETC2_R8G8B8_UNORM_BLOCK), 8);
        assert_eq!(
            vk_format_bytes_per_block(VK_FORMAT_G10X6_B10X6R10X6_2PLANE_420_UNORM_3PACK16),
            6
        );
        assert_eq!(vk_format_stencil_bits(VK_FORMAT_D24_UNORM_S8_UINT), 8);
        assert_eq!(vk_format_stencil_bits(VK_FORMAT_D32_SFLOAT), 0);
        assert!(vk_format_needs_ycbcr_sampler(VK_FORMAT_G8_B8R8_2PLANE_420_UNORM));
        assert!(!vk_format_needs_ycbcr_sampler(VK_FORMAT_R8G8B8A8_UNORM));
        assert!(vk_format_is_compressed(VK_FORMAT_BC1_RGB_UNORM_BLOCK));
        assert!(!vk_format_is_compressed(VK_FORMAT_R8G8B8A8_UNORM));
        assert_eq!(sample_count_to_vk_sample_count(4), Some(4));
        assert_eq!(sample_count_to_vk_sample_count(3), None);
        assert_eq!(sample_count_to_vk_sample_count(32), None);
        assert_eq!(vk_format_to_str(VK_FORMAT_R8G8B8A8_SRGB), "R8G8B8A8_SRGB");
        assert_eq!(vk_format_to_str(VK_FORMAT_UNDEFINED), "Unknown");
        assert_eq!(vk_model_to_str(VK_SAMPLER_YCBCR_MODEL_CONVERSION_YCBCR_709), "709");
        assert_eq!(vk_range_to_str(VK_SAMPLER_YCBCR_RANGE_ITU_NARROW), "narrow");
        assert_eq!(vk_swizzle_to_char(VK_COMPONENT_SWIZZLE_IDENTITY, 'r'), 'r');
        assert_eq!(vk_swizzle_to_char(VK_COMPONENT_SWIZZLE_ONE, 'r'), '1');
    }

    #[test]
    fn device_lost_messages_match_skia() {
        assert_eq!(
            DEVICE_LOST_UNKNOWN_ERROR_MSG,
            "No details: A VK_UNKNOWN_ERROR has occured."
        );
        assert_eq!(
            format_device_fault_count_error(-4),
            "No details: VK_EXT_device_fault error counting failed: -4"
        );
        assert_eq!(
            format_device_fault_info_error(-1),
            "No details: VK_EXT_device_fault info dumping failed: -1"
        );
    }
}
