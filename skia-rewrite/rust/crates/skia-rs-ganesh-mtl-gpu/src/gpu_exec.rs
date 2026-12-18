//! Safe Rust Ganesh Metal GPU execution planning (`GrMtlGpu.mm`, `GrMtlDirectContext.mm`,
//! `GrMtlTrampoline.mm`).

use skia_rs_mtl_shared::types::{
    mtl_pixel_format as pf, mtl_texture_usage, GrColorType, MtlStorageMode, MtlTextureType,
};

/// Metal GPU execution constants matching `GrMtlGpu.mm`.
pub const MAX_BLIT_WIDTH: i32 = 32767;
pub const UNIFORMS_RING_BUFFER_SIZE: usize = 128 * 1024;
pub const UNIFORMS_RING_BUFFER_ALIGNMENT: usize = 256;
pub const DEFAULT_OUTSTANDING_ALLOC_CNT: usize = 8;
pub const LOAD_MSAA_UNIFORM_SIZE: usize = 32;

/// Validates blit width limit (`check_max_blit_width` in `GrMtlGpu.mm`).
pub const fn check_max_blit_width(width_in_pixels: i32) -> bool {
    width_in_pixels <= MAX_BLIT_WIDTH
}

/// Validates Metal backend context creation (`GrMtlGpu::Make`).
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GpuMakeValidation {
    Ok = 0,
    MissingDeviceOrQueue = 1,
    UnsupportedOsVersion = 2,
}

pub const fn validate_gpu_make(
    has_device: bool,
    has_queue: bool,
    os_supported: bool,
) -> GpuMakeValidation {
    if !has_device || !has_queue {
        GpuMakeValidation::MissingDeviceOrQueue
    } else if !os_supported {
        GpuMakeValidation::UnsupportedOsVersion
    } else {
        GpuMakeValidation::Ok
    }
}

/// Maps `MTLPixelFormat` to the `GrColorType` used to clear a backend texture.
/// Mirrors `mtl_format_to_backend_tex_clear_colortype` in `GrMtlGpu.mm`.
pub const fn mtl_format_to_backend_tex_clear_colortype(format: u32) -> GrColorType {
    match format {
        pf::A8_UNORM => GrColorType::Alpha8,
        pf::R8_UNORM => GrColorType::R8,
        pf::B5G6R5_UNORM => GrColorType::Bgr565,
        pf::ABGR4_UNORM => GrColorType::Abgr4444,
        pf::RGBA8_UNORM => GrColorType::Rgba8888,
        pf::RGBA8_UNORM_SRGB => GrColorType::Rgba8888Srgb,
        pf::RG8_UNORM => GrColorType::Rg88,
        pf::BGRA8_UNORM => GrColorType::Bgra8888,
        pf::RGB10A2_UNORM => GrColorType::Rgba1010102,
        pf::BGR10A2_UNORM => GrColorType::Bgra1010102,
        pf::R16_FLOAT => GrColorType::RF16,
        pf::RGBA16_FLOAT => GrColorType::RgbaF16,
        pf::R16_UNORM => GrColorType::R16,
        pf::RG16_UNORM => GrColorType::Rg1616,
        pf::RGBA16_UNORM => GrColorType::Rgba16161616,
        pf::RG16_FLOAT => GrColorType::RgF16,
        _ => GrColorType::Unknown,
    }
}

/// Non-power-of-two round-up alignment matching `SkAlignNonPow2`.
pub const fn align_non_pow2(x: usize, alignment: usize) -> usize {
    if alignment <= 1 {
        return x;
    }
    let rem = x % alignment;
    if rem == 0 {
        x
    } else {
        x + (alignment - rem)
    }
}

/// Mirrors `SkPrevLog2(x)` for positive integers (floor(log2(x))).
pub const fn prev_log2(x: u32) -> u32 {
    if x == 0 {
        0
    } else {
        31 - x.leading_zeros()
    }
}

/// Computes `desiredAlignment` for `GrMtlGpu::uploadToTexture`.
pub const fn upload_desired_alignment(bpp: usize) -> usize {
    if bpp == 3 {
        12
    } else if bpp > 4 {
        bpp
    } else {
        4
    }
}

/// Computes staging buffer slice alignment (`std::max(bpp, min_buffer_alignment)`).
pub const fn staging_buffer_alignment(unit_bytes: usize, min_buffer_alignment: usize) -> usize {
    if unit_bytes > min_buffer_alignment {
        unit_bytes
    } else {
        min_buffer_alignment
    }
}

/// Per-mip upload parameters computed by `plan_upload_to_texture`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct UploadMipPlan {
    pub level: i32,
    pub width: i32,
    pub height: i32,
    pub trim_row_bytes: usize,
    pub aligned_row_bytes: usize,
    pub bytes_per_image: usize,
    pub offset: usize,
}

/// Complete staging + blit plan for `GrMtlGpu::uploadToTexture`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadTexturePlan {
    pub valid: bool,
    pub no_op: bool,
    pub desired_alignment: usize,
    pub staging_alignment: usize,
    pub combined_buffer_size: usize,
    pub mark_mipmaps_dirty: bool,
    pub mips: Vec<UploadMipPlan>,
}

/// Plans `GrMtlGpu::uploadToTexture` (validation, mip layout, alignment, dirty flag).
pub fn plan_upload_to_texture(
    rect_width: i32,
    rect_height: i32,
    bpp: usize,
    min_buffer_alignment: usize,
    texture_mip_level_count: i32,
    has_pixels_per_level: &[bool],
) -> UploadTexturePlan {
    let mip_level_count = has_pixels_per_level.len() as i32;
    let empty_invalid = UploadTexturePlan {
        valid: false,
        no_op: false,
        desired_alignment: 0,
        staging_alignment: 0,
        combined_buffer_size: 0,
        mark_mipmaps_dirty: false,
        mips: Vec::new(),
    };

    if !check_max_blit_width(rect_width)
        || rect_width <= 0
        || rect_height <= 0
        || mip_level_count <= 0
        || bpp == 0
    {
        return empty_invalid;
    }

    if mip_level_count == 1 && !has_pixels_per_level[0] {
        return UploadTexturePlan {
            valid: true,
            no_op: true,
            desired_alignment: 0,
            staging_alignment: 0,
            combined_buffer_size: 0,
            mark_mipmaps_dirty: false,
            mips: Vec::new(),
        };
    }

    // No gaps allowed in mip data
    for &has_px in has_pixels_per_level {
        if !has_px {
            return empty_invalid;
        }
    }

    let desired_alignment = upload_desired_alignment(bpp);
    let staging_alignment = staging_buffer_alignment(bpp, min_buffer_alignment);

    // Matches GrComputeCombinedBufferSize(bpp, rect.size(), &offsets, mipLevelCount, desiredAlignment)
    let mut combined_buffer_size = 0usize;
    let mut current_width = rect_width;
    let mut current_height = rect_height;
    let mut mips = Vec::with_capacity(has_pixels_per_level.len());

    for level in 0..mip_level_count {
        let Some(trim_row_bytes) = (current_width as usize).checked_mul(bpp) else {
            return empty_invalid;
        };
        let aligned_row_bytes = align_non_pow2(trim_row_bytes, desired_alignment);
        if aligned_row_bytes < trim_row_bytes {
            return empty_invalid;
        }
        let Some(bytes_per_image) = aligned_row_bytes.checked_mul(current_height as usize) else {
            return empty_invalid;
        };
        let offset = combined_buffer_size;
        let Some(next_combined) = combined_buffer_size.checked_add(bytes_per_image) else {
            return empty_invalid;
        };
        combined_buffer_size = next_combined;

        mips.push(UploadMipPlan {
            level,
            width: current_width,
            height: current_height,
            trim_row_bytes,
            aligned_row_bytes,
            bytes_per_image,
            offset,
        });

        current_width = (current_width / 2).max(1);
        current_height = (current_height / 2).max(1);
    }

    if combined_buffer_size == 0 {
        return empty_invalid;
    }

    UploadTexturePlan {
        valid: true,
        no_op: false,
        desired_alignment,
        staging_alignment,
        combined_buffer_size,
        mark_mipmaps_dirty: mip_level_count < texture_mip_level_count,
        mips,
    }
}

/// Per-mip clear parameters computed by `plan_clear_texture`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ClearMipPlan {
    pub level: i32,
    pub width: i32,
    pub height: i32,
    pub row_bytes: usize,
    pub bytes_per_image: usize,
    pub offset: usize,
}

/// Complete plan for `GrMtlGpu::clearTexture`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClearTexturePlan {
    pub valid: bool,
    pub no_op: bool,
    pub staging_alignment: usize,
    pub combined_buffer_size: usize,
    pub mips: Vec<ClearMipPlan>,
}

/// Plans `GrMtlGpu::clearTexture` buffer layout and per-level blit descriptors.
pub fn plan_clear_texture(
    width: i32,
    height: i32,
    mip_level_count: i32,
    bpp: usize,
    level_mask: u32,
    min_buffer_alignment: usize,
) -> ClearTexturePlan {
    if level_mask == 0 {
        return ClearTexturePlan {
            valid: true,
            no_op: true,
            staging_alignment: 0,
            combined_buffer_size: 0,
            mips: Vec::new(),
        };
    }
    if width <= 0 || height <= 0 || mip_level_count <= 0 || bpp == 0 || (bpp & (bpp - 1)) != 0 {
        return ClearTexturePlan {
            valid: false,
            no_op: false,
            staging_alignment: 0,
            combined_buffer_size: 0,
            mips: Vec::new(),
        };
    }

    let alignment_mask = 0x3usize | (bpp - 1);
    let mut combined_buffer_size = 0usize;
    let mut current_width = width;
    let mut current_height = height;
    let mut mips = Vec::new();

    for level in 0..mip_level_count {
        if level < 32 && (level_mask & (1u32 << (level as u32))) != 0 {
            let row_bytes = (current_width as usize).saturating_mul(bpp);
            let trimmed_size = row_bytes.saturating_mul(current_height as usize);
            let alignment_diff = combined_buffer_size & alignment_mask;
            if alignment_diff != 0 {
                combined_buffer_size += alignment_mask - alignment_diff + 1;
            }
            let offset = combined_buffer_size;
            combined_buffer_size += trimmed_size;
            mips.push(ClearMipPlan {
                level,
                width: current_width,
                height: current_height,
                row_bytes,
                bytes_per_image: trimmed_size,
                offset,
            });
        }
        current_width = (current_width / 2).max(1);
        current_height = (current_height / 2).max(1);
    }

    ClearTexturePlan {
        valid: combined_buffer_size > 0 && !mips.is_empty(),
        no_op: false,
        staging_alignment: staging_buffer_alignment(bpp, min_buffer_alignment),
        combined_buffer_size,
        mips,
    }
}

/// Descriptor parameters for `GrMtlGpu::createMtlTextureForBackendSurface`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct BackendTextureDescPlan {
    pub valid: bool,
    pub pixel_format: u32,
    pub width: u32,
    pub height: u32,
    pub mipmap_level_count: u32,
    pub sample_count: u32,
    pub storage_mode: u32,
    pub usage: u32,
    pub texture_type: u32,
}

/// Plans `MTLTextureDescriptor` fields for `createMtlTextureForBackendSurface`.
pub const fn plan_backend_texture_descriptor(
    mtl_format: u32,
    width: i32,
    height: i32,
    sample_cnt: i32,
    texturable: bool,
    renderable: bool,
    mipmapped: bool,
    format_is_texturable: bool,
    format_is_renderable: bool,
) -> BackendTextureDescPlan {
    let invalid = BackendTextureDescPlan {
        valid: false,
        pixel_format: 0,
        width: 0,
        height: 0,
        mipmap_level_count: 1,
        sample_count: 1,
        storage_mode: MtlStorageMode::Private as u32,
        usage: 0,
        texture_type: MtlTextureType::Type2D as u32,
    };

    if (!texturable && !renderable)
        || (texturable && !format_is_texturable)
        || (renderable && !format_is_renderable)
        || !check_max_blit_width(width)
        || width <= 0
        || height <= 0
        || sample_cnt <= 0
    {
        return invalid;
    }

    let max_dim = if width > height { width } else { height } as u32;
    let mipmap_level_count = if mipmapped {
        1 + prev_log2(max_dim)
    } else {
        1
    };

    let mut usage = 0u32;
    if texturable {
        usage |= mtl_texture_usage::SHADER_READ;
    }
    if renderable {
        usage |= mtl_texture_usage::RENDER_TARGET;
    }

    let texture_type = if sample_cnt != 1 {
        MtlTextureType::Type2DMultisample as u32
    } else {
        MtlTextureType::Type2D as u32
    };

    BackendTextureDescPlan {
        valid: true,
        pixel_format: mtl_format,
        width: width as u32,
        height: height as u32,
        mipmap_level_count,
        sample_count: sample_cnt as u32,
        storage_mode: MtlStorageMode::Private as u32,
        usage,
        texture_type,
    }
}

/// Validation + layout plan for `onTransferPixelsTo` / `onTransferPixelsFrom` / `onReadPixels`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct TransferPixelsPlan {
    pub valid: bool,
    pub row_bytes: usize,
    pub image_bytes: usize,
}

/// Plans `onTransferPixelsFrom` and `onReadPixels`.
pub const fn plan_read_or_transfer_from(
    rect_width: i32,
    rect_height: i32,
    surface_color_type: u32,
    buffer_color_type: u32,
    bpp: usize,
    format_bpp: usize,
    check_format_bpp: bool,
    offset: usize,
) -> TransferPixelsPlan {
    let invalid = TransferPixelsPlan {
        valid: false,
        row_bytes: 0,
        image_bytes: 0,
    };
    if surface_color_type != buffer_color_type
        || bpp == 0
        || rect_width <= 0
        || rect_height <= 0
        || !check_max_blit_width(rect_width)
    {
        return invalid;
    }
    if check_format_bpp {
        if offset % bpp != 0 || format_bpp != bpp {
            return invalid;
        }
    }
    let row_bytes = (rect_width as usize).saturating_mul(bpp);
    let image_bytes = row_bytes.saturating_mul(rect_height as usize);
    TransferPixelsPlan {
        valid: true,
        row_bytes,
        image_bytes,
    }
}

/// Plans `onTransferPixelsTo`.
pub const fn plan_transfer_pixels_to(
    rect_width: i32,
    rect_height: i32,
    texture_color_type: u32,
    buffer_color_type: u32,
    bpp: usize,
    format_bpp: usize,
    offset: usize,
    row_bytes: usize,
) -> TransferPixelsPlan {
    if texture_color_type != buffer_color_type
        || bpp == 0
        || offset % bpp != 0
        || format_bpp != bpp
        || rect_width <= 0
        || rect_height <= 0
    {
        return TransferPixelsPlan {
            valid: false,
            row_bytes: 0,
            image_bytes: 0,
        };
    }
    TransferPixelsPlan {
        valid: true,
        row_bytes,
        image_bytes: row_bytes.saturating_mul(rect_height as usize),
    }
}

/// Strategy selected by `GrMtlGpu::onCopySurface`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CopySurfaceStrategy {
    Unsupported = 0,
    Resolve = 1,
    Blit = 2,
}

/// Selects copy surface execution strategy matching `GrMtlGpu::onCopySurface`.
pub const fn select_copy_surface_strategy(
    src_width: i32,
    src_height: i32,
    dst_width: i32,
    dst_height: i32,
    can_resolve: bool,
    src_framebuffer_only: bool,
    dst_framebuffer_only: bool,
    can_blit: bool,
) -> CopySurfaceStrategy {
    if src_width != dst_width || src_height != dst_height {
        return CopySurfaceStrategy::Unsupported;
    }
    if can_resolve {
        return CopySurfaceStrategy::Resolve;
    }
    if src_framebuffer_only || dst_framebuffer_only {
        return CopySurfaceStrategy::Unsupported;
    }
    if can_blit {
        return CopySurfaceStrategy::Blit;
    }
    CopySurfaceStrategy::Unsupported
}

/// Uniform payload for `GrMtlGpu::loadMSAAFromResolve` (exact 32-byte layout).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct LoadMsaaResolveUniforms {
    pub pos_xform: [f32; 4],
    pub texture_size: [i32; 2],
    pub pad: [i32; 2],
}

/// Computes NDC quad transform uniforms for `GrMtlGpu::loadMSAAFromResolve`.
pub fn compute_load_msaa_from_resolve_uniforms(
    src_left: i32,
    src_top: i32,
    src_width: i32,
    src_height: i32,
    dst_width: i32,
    dst_height: i32,
) -> LoadMsaaResolveUniforms {
    let dw = dst_width as f32;
    let dh = dst_height as f32;
    let dx0 = 2.0f32 * (src_left as f32) / dw - 1.0f32;
    let dx1 = 2.0f32 * ((src_left + src_width) as f32) / dw - 1.0f32;
    let dy0 = 2.0f32 * (src_top as f32) / dh - 1.0f32;
    let dy1 = 2.0f32 * ((src_top + src_height) as f32) / dh - 1.0f32;
    LoadMsaaResolveUniforms {
        pos_xform: [dx1 - dx0, dy1 - dy0, dx0, dy0],
        texture_size: [dst_width, dst_height],
        pad: [0, 0],
    }
}

/// Action plan for `GrMtlGpu::submitCommandBuffer`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct GpuSubmitPlan {
    pub commit_current: bool,
    pub wait_for_outstanding_on_idle: bool,
    pub check_finished_on_idle: bool,
    pub call_current_finished_callbacks_on_idle: bool,
    pub wait_until_completed: bool,
}

/// Plans `GrMtlGpu::submitCommandBuffer(SyncQueue)`.
pub const fn plan_submit_command_buffer(
    has_current_cmd_buffer: bool,
    current_has_work: bool,
    force_sync: bool,
) -> GpuSubmitPlan {
    if !has_current_cmd_buffer || !current_has_work {
        GpuSubmitPlan {
            commit_current: false,
            wait_for_outstanding_on_idle: force_sync,
            check_finished_on_idle: force_sync,
            call_current_finished_callbacks_on_idle: has_current_cmd_buffer,
            wait_until_completed: false,
        }
    } else {
        GpuSubmitPlan {
            commit_current: true,
            wait_for_outstanding_on_idle: false,
            check_finished_on_idle: false,
            call_current_finished_callbacks_on_idle: false,
            wait_until_completed: force_sync,
        }
    }
}

/// Whether `GrMtlGpu::onRegenerateMipMapLevels` supports the texture's format.
pub const fn can_regenerate_mipmaps(format_is_renderable_1x: bool, mtl_pixel_format: u32) -> bool {
    format_is_renderable_1x || mtl_pixel_format == pf::RGBA8_UNORM
}

/// Maps `MTLDeviceLocation` enum values to JSON strings for `GrMtlGpu::onDumpJSON`.
pub const fn device_location_to_cstr_bytes(location: u32) -> &'static [u8] {
    match location {
        0 => b"builtIn\0",     // MTLDeviceLocationBuiltIn
        1 => b"slot\0",        // MTLDeviceLocationSlot
        2 => b"external\0",    // MTLDeviceLocationExternal
        u32::MAX => b"unspecified\0", // MTLDeviceLocationUnspecified (NSUIntegerMax)
        _ => b"unknown\0",
    }
}

/// Maps `MTLReadWriteTextureTier` to JSON strings for `GrMtlGpu::onDumpJSON`.
pub const fn read_write_texture_tier_to_cstr_bytes(tier: u32) -> &'static [u8] {
    match tier {
        0 => b"tierNone\0", // MTLReadWriteTextureTierNone
        1 => b"tier1\0",    // MTLReadWriteTextureTier1
        2 => b"tier2\0",    // MTLReadWriteTextureTier2
        _ => b"unknown\0",
    }
}

/// Maps `MTLArgumentBuffersTier` to JSON strings for `GrMtlGpu::onDumpJSON`.
pub const fn argument_buffers_tier_to_cstr_bytes(tier: u32) -> &'static [u8] {
    match tier {
        0 => b"tier1\0", // MTLArgumentBuffersTier1
        1 => b"tier2\0", // MTLArgumentBuffersTier2
        _ => b"unknown\0",
    }
}
