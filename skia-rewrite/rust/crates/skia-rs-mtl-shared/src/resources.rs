//! Planning logic for Ganesh Metal resources:
//! - `GrMtlAttachment` (`MakeStencil`, `MakeMSAA`, `MakeTexture`, `Make` descriptor & debug label)
//! - `GrMtlBuffer` (storage mode, size alignment, dynamic vs staging update alignment, unmap)
//! - `GrMtlTexture` & `GrMtlTextureRenderTarget` (mipmap status, MSAA attachment creation)
//! - `GrMtlUtil` (shader compile options, timeout error formatting, label formatting)

use crate::types::{
    mtl_language_version, mtl_resource_options, mtl_texture_usage, MtlErrorCode, MtlStorageMode,
    MtlTextureType,
};

/// `GrAttachment::UsageFlags` bitmask matching `src/gpu/ganesh/GrAttachment.h`.
pub mod attachment_usage_flags {
    pub const STENCIL_ATTACHMENT: u32 = 0x1;
    pub const COLOR_ATTACHMENT: u32 = 0x2;
    pub const TEXTURE: u32 = 0x4;
}

/// `GrGpuBufferType` matching `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrGpuBufferType {
    Vertex = 0,
    Index = 1,
    DrawIndirect = 2,
    XferCpuToGpu = 3,
    XferGpuToCpu = 4,
    Uniform = 5,
}

impl GrGpuBufferType {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Vertex),
            1 => Some(Self::Index),
            2 => Some(Self::DrawIndirect),
            3 => Some(Self::XferCpuToGpu),
            4 => Some(Self::XferGpuToCpu),
            5 => Some(Self::Uniform),
            _ => None,
        }
    }

    /// Mirrors `kBufferTypeNames` in `GrMtlBuffer.mm` (NUL-terminated C string bytes).
    pub const fn debug_label_cstr_bytes(self) -> &'static [u8] {
        match self {
            Self::Vertex => b"Vertex\0",
            Self::Index => b"Index\0",
            Self::DrawIndirect => b"Indirect\0",
            Self::XferCpuToGpu => b"Xfer CPU to GPU\0",
            Self::XferGpuToCpu => b"Xfer GPU to CPU\0",
            Self::Uniform => b"Uniform\0",
        }
    }
}

/// `GrAccessPattern` matching `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrAccessPattern {
    Dynamic = 0,
    Static = 1,
    Stream = 2,
}

impl GrAccessPattern {
    pub const fn is_dynamic(self) -> bool {
        !matches!(self, Self::Static)
    }
}

/// `GrMipmapStatus` matching `include/private/gpu/ganesh/GrTypesPriv.h`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrMipmapStatus {
    NotAllocated = 0,
    Dirty = 1,
    Valid = 2,
}

/// Attachment creation plan for `GrMtlAttachment::MakeStencil` / `MakeMSAA` / `MakeTexture`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlAttachmentUsagePlan {
    pub attachment_usages: u32,
    pub mtl_texture_usage: u32,
    pub mtl_storage_mode: u32,
}

/// Mirrors `GrMtlAttachment::MakeStencil`.
pub const fn plan_stencil_attachment(avail_macos_10_11_ios_9: bool) -> MtlAttachmentUsagePlan {
    MtlAttachmentUsagePlan {
        attachment_usages: attachment_usage_flags::STENCIL_ATTACHMENT,
        mtl_texture_usage: if avail_macos_10_11_ios_9 {
            mtl_texture_usage::RENDER_TARGET
        } else {
            0
        },
        mtl_storage_mode: if avail_macos_10_11_ios_9 {
            MtlStorageMode::Private as u32
        } else {
            0
        },
    }
}

/// Mirrors `GrMtlAttachment::MakeMSAA`.
pub const fn plan_msaa_attachment(avail_macos_10_11_ios_9: bool) -> MtlAttachmentUsagePlan {
    MtlAttachmentUsagePlan {
        attachment_usages: attachment_usage_flags::COLOR_ATTACHMENT,
        mtl_texture_usage: if avail_macos_10_11_ios_9 {
            mtl_texture_usage::SHADER_READ | mtl_texture_usage::RENDER_TARGET
        } else {
            0
        },
        mtl_storage_mode: if avail_macos_10_11_ios_9 {
            MtlStorageMode::Private as u32
        } else {
            0
        },
    }
}

/// Mirrors `GrMtlAttachment::MakeTexture`.
pub const fn plan_texture_attachment(
    renderable: bool,
    avail_macos_10_11_ios_9: bool,
) -> MtlAttachmentUsagePlan {
    let mut attachment_usages = attachment_usage_flags::TEXTURE;
    let mut mtl_texture_usage = if avail_macos_10_11_ios_9 {
        mtl_texture_usage::SHADER_READ
    } else {
        0
    };
    let mtl_storage_mode = if avail_macos_10_11_ios_9 {
        MtlStorageMode::Private as u32
    } else {
        0
    };
    if renderable {
        attachment_usages |= attachment_usage_flags::COLOR_ATTACHMENT;
        if avail_macos_10_11_ios_9 {
            mtl_texture_usage |= mtl_texture_usage::RENDER_TARGET;
        }
    }
    MtlAttachmentUsagePlan {
        attachment_usages,
        mtl_texture_usage,
        mtl_storage_mode,
    }
}

/// Complete `MTLTextureDescriptor` + debug label plan for `GrMtlAttachment::Make`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlAttachmentDescriptorPlan {
    pub texture_type: MtlTextureType,
    pub pixel_format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub array_length: u32,
    pub usage: u32,
    pub storage_mode: u32,
}

#[allow(clippy::too_many_arguments)]
pub const fn plan_attachment_descriptor(
    width: i32,
    height: i32,
    sample_cnt: i32,
    pixel_format: u32,
    mip_levels: u32,
    mtl_texture_usage: u32,
    mtl_storage_mode: u32,
) -> MtlAttachmentDescriptorPlan {
    MtlAttachmentDescriptorPlan {
        texture_type: if sample_cnt > 1 {
            MtlTextureType::Type2DMultisample
        } else {
            MtlTextureType::Type2D
        },
        pixel_format,
        width: if width > 0 { width as u32 } else { 0 },
        height: if height > 0 { height as u32 } else { 0 },
        depth: 1,
        mip_level_count: mip_levels,
        sample_count: if sample_cnt > 0 { sample_cnt as u32 } else { 1 },
        array_length: 1,
        usage: mtl_texture_usage,
        storage_mode: mtl_storage_mode,
    }
}

/// Mirrors `SK_ENABLE_MTL_DEBUG_INFO` label selection in `GrMtlAttachment::Make`.
pub const fn attachment_debug_label_cstr_bytes(
    attachment_usages: u32,
    sample_cnt: i32,
) -> &'static [u8] {
    if attachment_usages == attachment_usage_flags::STENCIL_ATTACHMENT {
        b"Stencil\0"
    } else if (attachment_usages & attachment_usage_flags::COLOR_ATTACHMENT) != 0 {
        let is_tex = (attachment_usages & attachment_usage_flags::TEXTURE) != 0;
        if sample_cnt > 1 {
            if is_tex {
                b"MSAA TextureRenderTarget\0"
            } else {
                b"MSAA RenderTarget\0"
            }
        } else if is_tex {
            b"TextureRenderTarget\0"
        } else {
            b"RenderTarget\0"
        }
    } else {
        b"Texture\0"
    }
}

/// Aligns `size` up to a multiple of `alignment` (matching `SkAlignTo`).
pub const fn align_to(size: usize, alignment: usize) -> usize {
    if alignment <= 1 {
        return size;
    }
    let rem = size % alignment;
    if rem == 0 {
        size
    } else {
        size.saturating_add(alignment - rem)
    }
}

/// Buffer allocation plan mirroring `GrMtlBuffer::GrMtlBuffer`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlBufferAllocPlan {
    pub is_dynamic: bool,
    pub resource_options: u32,
    pub aligned_size: usize,
    pub should_allocate: bool,
}

pub const fn plan_buffer_alloc(
    size: usize,
    access_pattern: GrAccessPattern,
    is_mac_build: bool,
    is_mac_gpu: bool,
    min_buffer_alignment: usize,
    avail_macos_10_11_ios_9: bool,
) -> MtlBufferAllocPlan {
    let is_dynamic = access_pattern.is_dynamic();
    let resource_options = if avail_macos_10_11_ios_9 {
        if is_dynamic {
            if is_mac_build && is_mac_gpu {
                mtl_resource_options::STORAGE_MODE_MANAGED
            } else {
                mtl_resource_options::STORAGE_MODE_SHARED
            }
        } else {
            mtl_resource_options::STORAGE_MODE_PRIVATE
        }
    } else {
        0
    };
    let aligned_size = align_to(size, min_buffer_alignment);
    MtlBufferAllocPlan {
        is_dynamic,
        resource_options,
        aligned_size,
        should_allocate: aligned_size != 0,
    }
}

/// Staging transfer plan for `GrMtlBuffer::onUpdateData` on static (private) buffers.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlBufferTransferPlan {
    pub prefix_remainder: usize,
    pub aligned_dst_offset: usize,
    pub transfer_size: usize,
}

pub const fn plan_static_buffer_update(
    offset: usize,
    size: usize,
    transfer_alignment: usize,
) -> MtlBufferTransferPlan {
    let align = if transfer_alignment == 0 {
        1
    } else {
        transfer_alignment
    };
    let r = offset % align;
    let aligned_dst_offset = offset - r;
    let transfer_size = align_to(size + r, align);
    MtlBufferTransferPlan {
        prefix_remainder: r,
        aligned_dst_offset,
        transfer_size,
    }
}

/// Returns whether `[fMtlBuffer didModifyRange:]` must be called on unmap.
pub const fn should_notify_buffer_modified(
    is_dynamic: bool,
    is_mac_build: bool,
    is_mac_gpu: bool,
    written_size: usize,
) -> bool {
    is_dynamic && is_mac_build && is_mac_gpu && written_size > 0
}

/// Computes `GrMipmapStatus` for wrapped textures (`GrMtlTexture::MakeWrappedTexture`).
pub const fn wrapped_texture_mipmap_status(mip_level_count: u32) -> GrMipmapStatus {
    if mip_level_count > 1 {
        GrMipmapStatus::Valid
    } else {
        GrMipmapStatus::NotAllocated
    }
}

/// Computes `GrMipmapStatus` for wrapped texture render targets
/// (`GrMtlTextureRenderTarget::MakeWrappedTextureRenderTarget`).
pub const fn wrapped_texture_rt_mipmap_status(mip_level_count: u32) -> GrMipmapStatus {
    if mip_level_count > 1 {
        GrMipmapStatus::Dirty
    } else {
        GrMipmapStatus::NotAllocated
    }
}

/// Shader compile options plan for `GrCompileMtlShaderLibrary` & `GrMtlNewLibraryWithSource`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MtlShaderCompilePlan {
    pub language_version: u32,
    pub fast_math_enabled: bool,
    pub timeout_ns: u64,
    pub timeout_ms: u64,
    pub timeout_error_code: MtlErrorCode,
}

pub const fn plan_shader_compile() -> MtlShaderCompilePlan {
    const TIMEOUT_NS: u64 = 1_000_000_000;
    MtlShaderCompilePlan {
        language_version: mtl_language_version::V2_0,
        fast_math_enabled: true,
        timeout_ns: TIMEOUT_NS,
        timeout_ms: TIMEOUT_NS / 1_000_000,
        timeout_error_code: MtlErrorCode::Timeout,
    }
}

/// Error domain string matching `GrCreateMtlError` (NUL-terminated).
pub const MTL_ERROR_DOMAIN_CSTR: &[u8] = b"org.skia.ganesh\0";

/// Formats a Skia Metal debug label (`"_Skia_" + label`).
pub fn format_skia_mtl_label(label: &str) -> String {
    let mut out = String::with_capacity("_Skia_".len() + label.len());
    out.push_str("_Skia_");
    out.push_str(label);
    out
}
