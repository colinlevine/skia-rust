//! Safe Rust logic for Android Ganesh AHardwareBuffer & EGL/Vulkan bridges:
//! - `src/gpu/ganesh/GrAHardwareBufferImageGenerator.cpp`
//! - `src/gpu/ganesh/GrAHardwareBufferUtils.cpp`
//! - `src/gpu/ganesh/gl/AHardwareBufferGL.cpp`
//! - `src/gpu/ganesh/vk/AHardwareBufferVk.cpp`
//! - `src/gpu/ganesh/gl/android/GrGLMakeNativeInterface_android.cpp`
//! - `src/gpu/ganesh/image/SkImage_GaneshFactories_Android.cpp`
//! - `src/gpu/ganesh/surface/SkSurface_AndroidFactories.cpp`

use crate::ahb::AhbFormat;

// ============================================================================
// Exact OpenGL / EGL constants (matching GrGLDefines.h and <EGL/egl*.h>)
// ============================================================================

pub const GR_GL_TEXTURE_2D: u32 = 0x0DE1;
pub const GR_GL_TEXTURE_EXTERNAL: u32 = 0x8D65;

pub const GR_GL_R8: u32 = 0x8229;
pub const GR_GL_RGB565: u32 = 0x8D62;
pub const GR_GL_RGB8: u32 = 0x8051;
pub const GR_GL_RGBA8: u32 = 0x8058;
pub const GR_GL_RGB10_A2: u32 = 0x8059;
pub const GR_GL_RGBA16F: u32 = 0x881A;
pub const GR_GL_BGRA8: u32 = 0x93A1;

pub const EGL_NONE: i32 = 0x3038;
pub const EGL_TRUE: i32 = 1;
pub const EGL_IMAGE_PRESERVED_KHR: i32 = 0x30D2;
pub const EGL_PROTECTED_CONTENT_EXT: i32 = 0x32C0;

pub const EGL_PROTECTED_CONTENT_EXT_NAME: &str = "EGL_EXT_protected_content";

// ============================================================================
// Exact Vulkan constants (matching vulkan_core.h)
// ============================================================================

pub const VK_FORMAT_UNDEFINED: u32 = 0;
pub const VK_FORMAT_R5G6B5_UNORM_PACK16: u32 = 4;
pub const VK_FORMAT_R8_UNORM: u32 = 9;
pub const VK_FORMAT_R8G8B8_UNORM: u32 = 23;
pub const VK_FORMAT_R8G8B8A8_UNORM: u32 = 37;
pub const VK_FORMAT_A2B10G10R10_UNORM_PACK32: u32 = 64;
pub const VK_FORMAT_R16G16B16A16_SFLOAT: u32 = 97;
pub const VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16: u32 = 1000156009;

pub const VK_IMAGE_USAGE_TRANSFER_SRC_BIT: u32 = 0x0000_0001;
pub const VK_IMAGE_USAGE_TRANSFER_DST_BIT: u32 = 0x0000_0002;
pub const VK_IMAGE_USAGE_SAMPLED_BIT: u32 = 0x0000_0004;
pub const VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT: u32 = 0x0000_0010;
pub const VK_IMAGE_CREATE_PROTECTED_BIT: u32 = 0x0000_0800;
pub const VK_EXTERNAL_MEMORY_HANDLE_TYPE_ANDROID_HARDWARE_BUFFER_BIT_ANDROID: u32 = 0x0000_0400;

// ============================================================================
// 1. Ganesh backend dispatch (`GrAHardwareBufferUtils` / `ImageGenerator`)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum GaneshBackendKind {
    OpenGL = 0,
    Vulkan = 1,
    Other = 2,
}

impl GaneshBackendKind {
    pub fn from_raw(raw: i32) -> Self {
        match raw {
            0 => Self::OpenGL,
            1 => Self::Vulkan,
            _ => Self::Other,
        }
    }
}

/// Mirrors `GrAHardwareBufferImageGenerator::onIsValid`.
pub fn is_ahb_generator_valid(is_ganesh_recorder: bool, backend: GaneshBackendKind) -> bool {
    is_ganesh_recorder && matches!(backend, GaneshBackendKind::OpenGL | GaneshBackendKind::Vulkan)
}

/// Mirrors `GrAHardwareBufferImageGenerator::onGenerateTexture` copy decision.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AhbGenerateTexturePlan {
    pub return_direct_view: bool,
    pub copy_budgeted: bool,
}

pub fn plan_ahb_generate_texture(
    policy_is_draw: bool,
    is_mipmapped: bool,
    policy_is_new_uncached_unbudgeted: bool,
) -> AhbGenerateTexturePlan {
    if policy_is_draw && !is_mipmapped {
        AhbGenerateTexturePlan {
            return_direct_view: true,
            copy_budgeted: false,
        }
    } else {
        AhbGenerateTexturePlan {
            return_direct_view: false,
            copy_budgeted: !policy_is_new_uncached_unbudgeted,
        }
    }
}

/// Mirrors `SkSurfaces::WrapAndroidHardwareBuffer` usage checks.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum GaneshAhbSurfaceUsageStatus {
    Ok = 0,
    MissingColorOutput = 1,
    MissingSampledImage = 2,
}

pub fn validate_ganesh_ahb_surface_usage(
    has_color_output: bool,
    has_sampled_image: bool,
) -> GaneshAhbSurfaceUsageStatus {
    if !has_color_output {
        return GaneshAhbSurfaceUsageStatus::MissingColorOutput;
    }
    if !has_sampled_image {
        return GaneshAhbSurfaceUsageStatus::MissingSampledImage;
    }
    GaneshAhbSurfaceUsageStatus::Ok
}

/// Mirrors `fromWindow` gating by `SK_BUILD_FOR_ANDROID_FRAMEWORK`.
pub fn effective_from_window(from_window: bool, is_android_framework: bool) -> bool {
    if is_android_framework {
        from_window
    } else {
        false
    }
}

// ============================================================================
// 2. OpenGL / EGL AHardwareBuffer (`AHardwareBufferGL.cpp`)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum GlBackendFormatKind {
    Invalid = 0,
    Texture2D = 1,
    External = 2,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GlBackendFormatPlan {
    pub kind: GlBackendFormatKind,
    pub gl_format_enum: u32,
}

/// Mirrors `GrAHardwareBufferUtils::GetGLBackendFormat`.
pub fn ahb_format_to_gl_backend_format(
    format: AhbFormat,
    api_level: u32,
    has_bgra8: bool,
    require_known_format: bool,
) -> GlBackendFormatPlan {
    match format {
        AhbFormat::R8G8B8A8Unorm => GlBackendFormatPlan {
            kind: GlBackendFormatKind::Texture2D,
            gl_format_enum: GR_GL_RGBA8,
        },
        AhbFormat::R8G8B8X8Unorm => GlBackendFormatPlan {
            kind: GlBackendFormatKind::External,
            gl_format_enum: 0,
        },
        AhbFormat::R16G16B16A16Float => GlBackendFormatPlan {
            kind: GlBackendFormatKind::Texture2D,
            gl_format_enum: GR_GL_RGBA16F,
        },
        AhbFormat::R5G6B5Unorm => GlBackendFormatPlan {
            kind: GlBackendFormatKind::Texture2D,
            gl_format_enum: GR_GL_RGB565,
        },
        AhbFormat::R10G10B10A2Unorm => GlBackendFormatPlan {
            kind: GlBackendFormatKind::Texture2D,
            gl_format_enum: GR_GL_RGB10_A2,
        },
        AhbFormat::R8G8B8Unorm => GlBackendFormatPlan {
            kind: GlBackendFormatKind::Texture2D,
            gl_format_enum: GR_GL_RGB8,
        },
        AhbFormat::R8Unorm if api_level >= 33 => GlBackendFormatPlan {
            kind: GlBackendFormatKind::Texture2D,
            gl_format_enum: GR_GL_R8,
        },
        AhbFormat::R10G10B10A10Unorm if api_level >= 34 => GlBackendFormatPlan {
            kind: GlBackendFormatKind::External,
            gl_format_enum: 0,
        },
        AhbFormat::B8G8R8A8Unorm if has_bgra8 => GlBackendFormatPlan {
            kind: GlBackendFormatKind::Texture2D,
            gl_format_enum: GR_GL_BGRA8,
        },
        _ => {
            if require_known_format {
                GlBackendFormatPlan {
                    kind: GlBackendFormatKind::Invalid,
                    gl_format_enum: 0,
                }
            } else {
                GlBackendFormatPlan {
                    kind: GlBackendFormatKind::External,
                    gl_format_enum: 0,
                }
            }
        }
    }
}

/// Safe whitespace-delimited EGL extension check replacing
/// `can_import_protected_content_eglimpl` in `AHardwareBufferGL.cpp`.
pub fn egl_extensions_has_protected_content(extensions: &str) -> bool {
    extensions
        .split(' ')
        .any(|token| token == EGL_PROTECTED_CONTENT_EXT_NAME)
}

/// Builds the 5-element EGL attribute array passed to `eglCreateImageKHR`.
pub fn build_egl_image_attribs(is_protected_content: bool) -> [i32; 5] {
    [
        EGL_IMAGE_PRESERVED_KHR,
        EGL_TRUE,
        if is_protected_content {
            EGL_PROTECTED_CONTENT_EXT
        } else {
            EGL_NONE
        },
        if is_protected_content {
            EGL_TRUE
        } else {
            EGL_NONE
        },
        EGL_NONE,
    ]
}

/// Target and fallback plan for `make_gl_backend_texture` / `MakeGLBackendTexture`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GlTextureTargetPlan {
    pub supported_texture_type: bool,
    pub gl_target: u32,
    pub allow_external_fallback_retry: bool,
}

pub fn plan_gl_texture_target(
    is_2d: bool,
    is_external: bool,
    external_texture_support: bool,
    is_renderable: bool,
) -> GlTextureTargetPlan {
    if !is_2d && !is_external {
        return GlTextureTargetPlan {
            supported_texture_type: false,
            gl_target: 0,
            allow_external_fallback_retry: false,
        };
    }

    // Mirrors RenderDoc workaround: if external texture support is absent, fall back
    // to GL_TEXTURE_2D even when textureType is kExternal.
    let gl_target = if is_external && external_texture_support {
        GR_GL_TEXTURE_EXTERNAL
    } else {
        GR_GL_TEXTURE_2D
    };

    GlTextureTargetPlan {
        supported_texture_type: true,
        gl_target,
        allow_external_fallback_retry: !is_renderable && !is_external,
    }
}

// ============================================================================
// 3. Vulkan AHardwareBuffer (`AHardwareBufferVk.cpp`)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum VkFormatPlanKind {
    Invalid = 0,
    KnownVkFormat = 1,
    ExternalYcbcr = 2,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VkInitialFormatPlan {
    pub kind: VkFormatPlanKind,
    pub vk_format: u32,
}

/// Step 1 of `GrAHardwareBufferUtils::GetVulkanBackendFormat`: map AHB format to VkFormat.
pub fn ahb_format_to_vk_format(
    format: AhbFormat,
    api_level: u32,
    require_known_format: bool,
) -> VkInitialFormatPlan {
    let vk_format = match format {
        AhbFormat::R8G8B8A8Unorm => VK_FORMAT_R8G8B8A8_UNORM,
        AhbFormat::R10G10B10A10Unorm if api_level >= 34 => {
            VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16
        }
        AhbFormat::R16G16B16A16Float => VK_FORMAT_R16G16B16A16_SFLOAT,
        AhbFormat::R5G6B5Unorm => VK_FORMAT_R5G6B5_UNORM_PACK16,
        AhbFormat::R10G10B10A2Unorm => VK_FORMAT_A2B10G10R10_UNORM_PACK32,
        AhbFormat::R8G8B8X8Unorm => VK_FORMAT_R8G8B8A8_UNORM,
        AhbFormat::R8G8B8Unorm => VK_FORMAT_R8G8B8_UNORM,
        AhbFormat::R8Unorm if api_level >= 33 => VK_FORMAT_R8_UNORM,
        _ => {
            return if require_known_format {
                VkInitialFormatPlan {
                    kind: VkFormatPlanKind::Invalid,
                    vk_format: VK_FORMAT_UNDEFINED,
                }
            } else {
                VkInitialFormatPlan {
                    kind: VkFormatPlanKind::ExternalYcbcr,
                    vk_format: VK_FORMAT_UNDEFINED,
                }
            };
        }
    };

    VkInitialFormatPlan {
        kind: VkFormatPlanKind::KnownVkFormat,
        vk_format,
    }
}

/// Step 2 of `GetVulkanBackendFormat`: check texturability & external memory caps.
pub fn resolve_vk_backend_format_step(
    initial_vk_format: u32,
    is_texturable: bool,
    supports_android_hwb_external_memory: bool,
) -> VkFormatPlanKind {
    if initial_vk_format != VK_FORMAT_UNDEFINED && is_texturable {
        return VkFormatPlanKind::KnownVkFormat;
    }
    if supports_android_hwb_external_memory {
        VkFormatPlanKind::ExternalYcbcr
    } else {
        VkFormatPlanKind::Invalid
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum VkAhbImagePlanError {
    Ok = 0,
    NoExternalMemorySupport = 1,
    FormatMismatch = 2,
    NotRenderable = 3,
    InvalidYcbcrForExternal = 4,
}

/// Complete Vulkan external-memory `VkImageCreateInfo` plan for `make_vk_backend_texture`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VkAhbImageCreatePlan {
    pub error: VkAhbImagePlanError,
    pub import_as_external_format: bool,
    pub external_format: u64,
    pub usage_flags: u32,
    pub create_flags: u32,
    pub handle_types: u32,
}

/// Plans validation, `VkExternalFormatANDROID`, `VkImageUsageFlags`, and
/// `VkImageCreateFlags` for `make_vk_backend_texture`.
#[allow(clippy::too_many_arguments)]
pub fn plan_vk_ahb_image_create(
    supports_android_hwb_external_memory: bool,
    gr_backend_vk_format: u32,
    hwb_vk_format: u32,
    hwb_external_format: u64,
    ycbcr_is_valid: bool,
    is_renderable: bool,
    is_format_renderable: bool,
    is_protected_content: bool,
) -> VkAhbImageCreatePlan {
    let err_plan = |error: VkAhbImagePlanError| VkAhbImageCreatePlan {
        error,
        import_as_external_format: false,
        external_format: 0,
        usage_flags: 0,
        create_flags: 0,
        handle_types: VK_EXTERNAL_MEMORY_HANDLE_TYPE_ANDROID_HARDWARE_BUFFER_BIT_ANDROID,
    };

    if !supports_android_hwb_external_memory {
        return err_plan(VkAhbImagePlanError::NoExternalMemorySupport);
    }

    let import_as_external_format = gr_backend_vk_format == VK_FORMAT_UNDEFINED;

    if !import_as_external_format && hwb_vk_format != gr_backend_vk_format {
        return err_plan(VkAhbImagePlanError::FormatMismatch);
    }

    if is_renderable && (import_as_external_format || !is_format_renderable) {
        return err_plan(VkAhbImagePlanError::NotRenderable);
    }

    let external_format = if import_as_external_format {
        if !ycbcr_is_valid {
            return err_plan(VkAhbImagePlanError::InvalidYcbcrForExternal);
        }
        hwb_external_format
    } else {
        0
    };

    let mut usage_flags = VK_IMAGE_USAGE_SAMPLED_BIT;
    if !import_as_external_format {
        usage_flags |= VK_IMAGE_USAGE_TRANSFER_SRC_BIT | VK_IMAGE_USAGE_TRANSFER_DST_BIT;
        if is_renderable {
            usage_flags |= VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT;
        }
    }

    let create_flags = if is_protected_content {
        VK_IMAGE_CREATE_PROTECTED_BIT
    } else {
        0
    };

    VkAhbImageCreatePlan {
        error: VkAhbImagePlanError::Ok,
        import_as_external_format,
        external_format,
        usage_flags,
        create_flags,
        handle_types: VK_EXTERNAL_MEMORY_HANDLE_TYPE_ANDROID_HARDWARE_BUFFER_BIT_ANDROID,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gl_format_mapping_covers_all_cases() {
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R8G8B8A8Unorm, 26, false, true),
            GlBackendFormatPlan {
                kind: GlBackendFormatKind::Texture2D,
                gl_format_enum: GR_GL_RGBA8
            }
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R8G8B8X8Unorm, 26, false, true),
            GlBackendFormatPlan {
                kind: GlBackendFormatKind::External,
                gl_format_enum: 0
            }
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R16G16B16A16Float, 26, false, true).gl_format_enum,
            GR_GL_RGBA16F
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R5G6B5Unorm, 26, false, true).gl_format_enum,
            GR_GL_RGB565
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R10G10B10A2Unorm, 26, false, true).gl_format_enum,
            GR_GL_RGB10_A2
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R8G8B8Unorm, 26, false, true).gl_format_enum,
            GR_GL_RGB8
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R8Unorm, 33, false, true).gl_format_enum,
            GR_GL_R8
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R8Unorm, 32, false, true).kind,
            GlBackendFormatKind::Invalid
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::R10G10B10A10Unorm, 34, false, true).kind,
            GlBackendFormatKind::External
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::B8G8R8A8Unorm, 34, true, true).gl_format_enum,
            GR_GL_BGRA8
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::Unknown, 34, false, true).kind,
            GlBackendFormatKind::Invalid
        );
        assert_eq!(
            ahb_format_to_gl_backend_format(AhbFormat::Unknown, 34, false, false).kind,
            GlBackendFormatKind::External
        );
    }

    #[test]
    fn egl_protected_content_extension_token_matching() {
        assert!(egl_extensions_has_protected_content("EGL_EXT_protected_content"));
        assert!(egl_extensions_has_protected_content(
            "EGL_EXT_protected_content EGL_KHR_image"
        ));
        assert!(egl_extensions_has_protected_content(
            "EGL_KHR_image EGL_EXT_protected_content"
        ));
        assert!(egl_extensions_has_protected_content(
            "EGL_KHR_image EGL_EXT_protected_content EGL_ANDROID_native_fence_sync"
        ));
        assert!(!egl_extensions_has_protected_content(
            "EGL_EXT_protected_content_extra"
        ));
        assert!(!egl_extensions_has_protected_content(
            "FOO_EGL_EXT_protected_content"
        ));
        assert!(!egl_extensions_has_protected_content(""));
    }

    #[test]
    fn egl_attribs_and_gl_target_plan() {
        assert_eq!(
            build_egl_image_attribs(false),
            [EGL_IMAGE_PRESERVED_KHR, EGL_TRUE, EGL_NONE, EGL_NONE, EGL_NONE]
        );
        assert_eq!(
            build_egl_image_attribs(true),
            [
                EGL_IMAGE_PRESERVED_KHR,
                EGL_TRUE,
                EGL_PROTECTED_CONTENT_EXT,
                EGL_TRUE,
                EGL_NONE
            ]
        );

        let p2d = plan_gl_texture_target(true, false, true, false);
        assert!(p2d.supported_texture_type);
        assert_eq!(p2d.gl_target, GR_GL_TEXTURE_2D);
        assert!(p2d.allow_external_fallback_retry);

        let p2d_rt = plan_gl_texture_target(true, false, true, true);
        assert!(!p2d_rt.allow_external_fallback_retry);

        let pext = plan_gl_texture_target(false, true, true, false);
        assert_eq!(pext.gl_target, GR_GL_TEXTURE_EXTERNAL);
        assert!(!pext.allow_external_fallback_retry);

        // RenderDoc fallback: external texture without shader external support -> GL_TEXTURE_2D
        let pext_no_cap = plan_gl_texture_target(false, true, false, false);
        assert_eq!(pext_no_cap.gl_target, GR_GL_TEXTURE_2D);

        let pinvalid = plan_gl_texture_target(false, false, true, false);
        assert!(!pinvalid.supported_texture_type);
    }

    #[test]
    fn vk_format_and_image_create_planning() {
        assert_eq!(
            ahb_format_to_vk_format(AhbFormat::R8G8B8A8Unorm, 26, true),
            VkInitialFormatPlan {
                kind: VkFormatPlanKind::KnownVkFormat,
                vk_format: VK_FORMAT_R8G8B8A8_UNORM
            }
        );
        assert_eq!(
            ahb_format_to_vk_format(AhbFormat::R10G10B10A10Unorm, 34, true).vk_format,
            VK_FORMAT_R10X6G10X6B10X6A10X6_UNORM_4PACK16
        );
        assert_eq!(
            ahb_format_to_vk_format(AhbFormat::R8Unorm, 33, true).vk_format,
            VK_FORMAT_R8_UNORM
        );
        assert_eq!(
            ahb_format_to_vk_format(AhbFormat::Unknown, 34, true).kind,
            VkFormatPlanKind::Invalid
        );
        assert_eq!(
            ahb_format_to_vk_format(AhbFormat::Unknown, 34, false).kind,
            VkFormatPlanKind::ExternalYcbcr
        );

        assert_eq!(
            resolve_vk_backend_format_step(VK_FORMAT_R8G8B8A8_UNORM, true, false),
            VkFormatPlanKind::KnownVkFormat
        );
        assert_eq!(
            resolve_vk_backend_format_step(VK_FORMAT_R8G8B8A8_UNORM, false, true),
            VkFormatPlanKind::ExternalYcbcr
        );
        assert_eq!(
            resolve_vk_backend_format_step(VK_FORMAT_R8G8B8A8_UNORM, false, false),
            VkFormatPlanKind::Invalid
        );

        // Known renderable protected image
        let plan = plan_vk_ahb_image_create(
            true,
            VK_FORMAT_R8G8B8A8_UNORM,
            VK_FORMAT_R8G8B8A8_UNORM,
            0,
            false,
            true,
            true,
            true,
        );
        assert_eq!(plan.error, VkAhbImagePlanError::Ok);
        assert!(!plan.import_as_external_format);
        assert_eq!(plan.external_format, 0);
        assert_eq!(
            plan.usage_flags,
            VK_IMAGE_USAGE_SAMPLED_BIT
                | VK_IMAGE_USAGE_TRANSFER_SRC_BIT
                | VK_IMAGE_USAGE_TRANSFER_DST_BIT
                | VK_IMAGE_USAGE_COLOR_ATTACHMENT_BIT
        );
        assert_eq!(plan.create_flags, VK_IMAGE_CREATE_PROTECTED_BIT);

        // External YCbCr image
        let ext = plan_vk_ahb_image_create(
            true,
            VK_FORMAT_UNDEFINED,
            VK_FORMAT_UNDEFINED,
            0x1234_5678,
            true,
            false,
            false,
            false,
        );
        assert_eq!(ext.error, VkAhbImagePlanError::Ok);
        assert!(ext.import_as_external_format);
        assert_eq!(ext.external_format, 0x1234_5678);
        assert_eq!(ext.usage_flags, VK_IMAGE_USAGE_SAMPLED_BIT);
        assert_eq!(ext.create_flags, 0);

        // Error cases
        assert_eq!(
            plan_vk_ahb_image_create(
                true,
                VK_FORMAT_R8G8B8A8_UNORM,
                VK_FORMAT_R5G6B5_UNORM_PACK16,
                0,
                false,
                false,
                false,
                false
            )
            .error,
            VkAhbImagePlanError::FormatMismatch
        );
        assert_eq!(
            plan_vk_ahb_image_create(
                true,
                VK_FORMAT_UNDEFINED,
                VK_FORMAT_UNDEFINED,
                42,
                true,
                true,
                true,
                false
            )
            .error,
            VkAhbImagePlanError::NotRenderable
        );
        assert_eq!(
            plan_vk_ahb_image_create(
                true,
                VK_FORMAT_UNDEFINED,
                VK_FORMAT_UNDEFINED,
                42,
                false,
                false,
                false,
                false
            )
            .error,
            VkAhbImagePlanError::InvalidYcbcrForExternal
        );
        assert_eq!(
            plan_vk_ahb_image_create(
                false,
                VK_FORMAT_R8G8B8A8_UNORM,
                VK_FORMAT_R8G8B8A8_UNORM,
                0,
                false,
                false,
                false,
                false
            )
            .error,
            VkAhbImagePlanError::NoExternalMemorySupport
        );
    }

    #[test]
    fn generator_and_surface_helpers() {
        assert!(is_ahb_generator_valid(true, GaneshBackendKind::OpenGL));
        assert!(is_ahb_generator_valid(true, GaneshBackendKind::Vulkan));
        assert!(!is_ahb_generator_valid(true, GaneshBackendKind::Other));
        assert!(!is_ahb_generator_valid(false, GaneshBackendKind::Vulkan));

        let direct = plan_ahb_generate_texture(true, false, false);
        assert!(direct.return_direct_view);
        let mip = plan_ahb_generate_texture(true, true, false);
        assert!(!mip.return_direct_view);
        assert!(mip.copy_budgeted);
        let unbudgeted = plan_ahb_generate_texture(false, false, true);
        assert!(!unbudgeted.return_direct_view);
        assert!(!unbudgeted.copy_budgeted);

        assert_eq!(
            validate_ganesh_ahb_surface_usage(false, true),
            GaneshAhbSurfaceUsageStatus::MissingColorOutput
        );
        assert_eq!(
            validate_ganesh_ahb_surface_usage(true, false),
            GaneshAhbSurfaceUsageStatus::MissingSampledImage
        );
        assert_eq!(
            validate_ganesh_ahb_surface_usage(true, true),
            GaneshAhbSurfaceUsageStatus::Ok
        );
        assert!(effective_from_window(true, true));
        assert!(!effective_from_window(true, false));
    }
}
