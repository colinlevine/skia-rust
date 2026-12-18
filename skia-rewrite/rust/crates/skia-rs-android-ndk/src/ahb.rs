//! Safe Rust logic for `src/gpu/android/AHardwareBufferUtils.cpp`,
//! `src/gpu/android/AndroidVulkanMemoryAllocator.cpp`, and
//! `src/gpu/graphite/surface/Surface_AndroidFactories.cpp`.

use crate::ndk_conversions::{
    SK_COLOR_TYPE_ALPHA_8, SK_COLOR_TYPE_BGRA_8888, SK_COLOR_TYPE_RGBA_1010102,
    SK_COLOR_TYPE_RGBA_10X6, SK_COLOR_TYPE_RGBA_8888, SK_COLOR_TYPE_RGBA_F16,
    SK_COLOR_TYPE_RGB_565, SK_COLOR_TYPE_RGB_888X,
};

/// `AHardwareBufferUtils::kExternalFormatColorType` (`kRGBA_8888_SkColorType`).
pub const AHB_EXTERNAL_FORMAT_COLOR_TYPE: i32 = SK_COLOR_TYPE_RGBA_8888;

/// Canonical Android `AHardwareBuffer_Format` categories.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum AhbFormat {
    Unknown = 0,
    R8G8B8A8Unorm = 1,
    R8G8B8X8Unorm = 2,
    R8G8B8Unorm = 3,
    R5G6B5Unorm = 4,
    B8G8R8A8Unorm = 5,
    R16G16B16A16Float = 6,
    R10G10B10A2Unorm = 7,
    R8Unorm = 8,
    R10G10B10A10Unorm = 9,
}

impl AhbFormat {
    pub fn from_canonical(raw: i32) -> Self {
        match raw {
            1 => Self::R8G8B8A8Unorm,
            2 => Self::R8G8B8X8Unorm,
            3 => Self::R8G8B8Unorm,
            4 => Self::R5G6B5Unorm,
            5 => Self::B8G8R8A8Unorm,
            6 => Self::R16G16B16A16Float,
            7 => Self::R10G10B10A2Unorm,
            8 => Self::R8Unorm,
            9 => Self::R10G10B10A10Unorm,
            _ => Self::Unknown,
        }
    }

    /// Parses standard AOSP NDK `AHardwareBuffer_Format` numeric constants.
    pub fn from_ndk_raw(raw: u32) -> Self {
        match raw {
            1 => Self::R8G8B8A8Unorm,
            2 => Self::R8G8B8X8Unorm,
            3 => Self::R8G8B8Unorm,
            4 => Self::R5G6B5Unorm,
            5 => Self::B8G8R8A8Unorm,
            0x16 => Self::R16G16B16A16Float,
            0x2b => Self::R10G10B10A2Unorm,
            0x38 => Self::R8Unorm,
            0x3b => Self::R10G10B10A10Unorm,
            _ => Self::Unknown,
        }
    }
}

/// Standard Android `<android/hardware_buffer.h>` usage bitmasks.
pub const AHB_USAGE_GPU_SAMPLED_IMAGE: u64 = 1u64 << 8;
pub const AHB_USAGE_GPU_FRAMEBUFFER: u64 = 1u64 << 9;
pub const AHB_USAGE_GPU_COLOR_OUTPUT: u64 = AHB_USAGE_GPU_FRAMEBUFFER;
pub const AHB_USAGE_PROTECTED_CONTENT: u64 = 1u64 << 14;

/// Mirrors `AHardwareBufferUtils::GetSkColorTypeFromBufferFormat(uint32_t)`.
pub fn ahb_format_to_sk_color_type(format: AhbFormat, api_level: u32, has_bgra8: bool) -> i32 {
    match format {
        AhbFormat::R8G8B8A8Unorm => SK_COLOR_TYPE_RGBA_8888,
        AhbFormat::R8G8B8X8Unorm => SK_COLOR_TYPE_RGB_888X,
        AhbFormat::R10G10B10A10Unorm if api_level >= 34 => SK_COLOR_TYPE_RGBA_10X6,
        AhbFormat::R16G16B16A16Float => SK_COLOR_TYPE_RGBA_F16,
        AhbFormat::R5G6B5Unorm => SK_COLOR_TYPE_RGB_565,
        AhbFormat::R8G8B8Unorm => SK_COLOR_TYPE_RGB_888X,
        AhbFormat::R10G10B10A2Unorm => SK_COLOR_TYPE_RGBA_1010102,
        AhbFormat::R8Unorm if api_level >= 33 => SK_COLOR_TYPE_ALPHA_8,
        AhbFormat::B8G8R8A8Unorm if has_bgra8 => SK_COLOR_TYPE_BGRA_8888,
        _ => AHB_EXTERNAL_FORMAT_COLOR_TYPE,
    }
}

/// Mirrors `SkiaVMA::Make` `ThreadSafe` resolution in
/// `src/gpu/android/AndroidVulkanMemoryAllocator.cpp`.
pub fn vma_resolve_thread_safe(opt_thread_safe: bool) -> bool {
    opt_thread_safe
}

/// Validation & parameter plan for Graphite `SkSurfaces::WrapAndroidHardwareBuffer`
/// (`src/gpu/graphite/surface/Surface_AndroidFactories.cpp`).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GraphiteAhbSurfacePlan {
    pub valid: bool,
    pub invoke_release_on_early_fail: bool,
    pub is_protected: bool,
    pub effective_from_window: bool,
}

/// Plans validation and parameters for Graphite `WrapAndroidHardwareBuffer`.
pub fn plan_graphite_ahb_surface(
    has_recorder: bool,
    has_buffer: bool,
    has_color_output: bool,
    has_sampled_image: bool,
    is_protected: bool,
    format: AhbFormat,
    from_window: bool,
    is_android_framework: bool,
) -> GraphiteAhbSurfacePlan {
    if !has_recorder || !has_buffer {
        return GraphiteAhbSurfacePlan {
            valid: false,
            invoke_release_on_early_fail: false,
            is_protected: false,
            effective_from_window: false,
        };
    }

    // AHB formats that mask out the alpha channel (R8G8B8X8_UNORM) cannot be rendered into.
    // Buffers must also have both GPU_COLOR_OUTPUT and GPU_SAMPLED_IMAGE usage bits.
    if !has_color_output || !has_sampled_image || format == AhbFormat::R8G8B8X8Unorm {
        return GraphiteAhbSurfacePlan {
            valid: false,
            invoke_release_on_early_fail: true,
            is_protected,
            effective_from_window: false,
        };
    }

    GraphiteAhbSurfacePlan {
        valid: true,
        invoke_release_on_early_fail: false,
        is_protected,
        effective_from_window: if is_android_framework {
            from_window
        } else {
            false
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ahb_color_type_mappings_respect_api_level_and_bgra() {
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R8G8B8A8Unorm, 26, false),
            SK_COLOR_TYPE_RGBA_8888
        );
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R8G8B8X8Unorm, 26, false),
            SK_COLOR_TYPE_RGB_888X
        );
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R8G8B8Unorm, 26, false),
            SK_COLOR_TYPE_RGB_888X
        );
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R5G6B5Unorm, 26, false),
            SK_COLOR_TYPE_RGB_565
        );
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R16G16B16A16Float, 26, false),
            SK_COLOR_TYPE_RGBA_F16
        );
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R10G10B10A2Unorm, 26, false),
            SK_COLOR_TYPE_RGBA_1010102
        );

        // API 33 gate for R8_UNORM
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R8Unorm, 32, false),
            AHB_EXTERNAL_FORMAT_COLOR_TYPE
        );
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R8Unorm, 33, false),
            SK_COLOR_TYPE_ALPHA_8
        );

        // API 34 gate for R10G10B10A10_UNORM
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R10G10B10A10Unorm, 33, false),
            AHB_EXTERNAL_FORMAT_COLOR_TYPE
        );
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::R10G10B10A10Unorm, 34, false),
            SK_COLOR_TYPE_RGBA_10X6
        );

        // VNDK BGRA8 gate
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::B8G8R8A8Unorm, 34, false),
            AHB_EXTERNAL_FORMAT_COLOR_TYPE
        );
        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::B8G8R8A8Unorm, 34, true),
            SK_COLOR_TYPE_BGRA_8888
        );

        assert_eq!(
            ahb_format_to_sk_color_type(AhbFormat::Unknown, 34, true),
            AHB_EXTERNAL_FORMAT_COLOR_TYPE
        );
    }

    #[test]
    fn ndk_raw_format_parser() {
        assert_eq!(AhbFormat::from_ndk_raw(1), AhbFormat::R8G8B8A8Unorm);
        assert_eq!(AhbFormat::from_ndk_raw(0x16), AhbFormat::R16G16B16A16Float);
        assert_eq!(AhbFormat::from_ndk_raw(0x2b), AhbFormat::R10G10B10A2Unorm);
        assert_eq!(AhbFormat::from_ndk_raw(0x38), AhbFormat::R8Unorm);
        assert_eq!(AhbFormat::from_ndk_raw(0x3b), AhbFormat::R10G10B10A10Unorm);
        assert_eq!(AhbFormat::from_ndk_raw(0x9999), AhbFormat::Unknown);
    }

    #[test]
    fn graphite_surface_validation_rules() {
        // Missing recorder or buffer: invalid, do NOT invoke release proc
        let p = plan_graphite_ahb_surface(
            false,
            true,
            true,
            true,
            false,
            AhbFormat::R8G8B8A8Unorm,
            true,
            true,
        );
        assert!(!p.valid);
        assert!(!p.invoke_release_on_early_fail);

        // Missing color output or R8G8B8X8: invalid, DO invoke release proc
        let p = plan_graphite_ahb_surface(
            true,
            true,
            true,
            true,
            false,
            AhbFormat::R8G8B8X8Unorm,
            true,
            true,
        );
        assert!(!p.valid);
        assert!(p.invoke_release_on_early_fail);

        let p = plan_graphite_ahb_surface(
            true,
            true,
            false,
            true,
            false,
            AhbFormat::R8G8B8A8Unorm,
            true,
            true,
        );
        assert!(!p.valid);
        assert!(p.invoke_release_on_early_fail);

        // Non-framework zeroes from_window
        let p = plan_graphite_ahb_surface(
            true,
            true,
            true,
            true,
            true,
            AhbFormat::R8G8B8A8Unorm,
            true,
            false,
        );
        assert!(p.valid);
        assert!(p.is_protected);
        assert!(!p.effective_from_window);

        // Framework preserves from_window
        let p = plan_graphite_ahb_surface(
            true,
            true,
            true,
            true,
            false,
            AhbFormat::R8G8B8A8Unorm,
            true,
            true,
        );
        assert!(p.valid);
        assert!(!p.is_protected);
        assert!(p.effective_from_window);
    }

    #[test]
    fn vma_thread_safe_passthrough() {
        assert!(vma_resolve_thread_safe(true));
        assert!(!vma_resolve_thread_safe(false));
    }
}
