//! Safe Rust port of Ganesh GPU resource lifecycle, key computation, sizing, validation, and
//! provider helpers:
//! - `src/gpu/ganesh/GrAttachment.cpp`
//! - `src/gpu/ganesh/GrGpu.cpp`
//! - `src/gpu/ganesh/GrGpuBuffer.cpp`
//! - `src/gpu/ganesh/GrGpuResource.cpp`
//! - `src/gpu/ganesh/GrManagedResource.cpp`
//! - `src/gpu/ganesh/GrRenderTarget.cpp`
//! - `src/gpu/ganesh/GrResourceProvider.cpp`
//! - `src/gpu/ganesh/GrSurface.cpp`
//! - `src/gpu/ganesh/GrTexture.cpp`

use crate::resource_cache::BudgetedType;
use skia_rs_bitmap::mipmap::compute_level_count;
use skia_rs_geometry::{IRect, ISize};
use skia_rs_gpu_shared::backing_fit::get_approx_size;
use skia_rs_gpu_shared::data_utils::{
    num_compressed_blocks, total_compressed_data_size, TextureCompressionType,
};
use std::sync::atomic::{AtomicU32, Ordering};

// ============================================================================
// GrGpuResource (`src/gpu/ganesh/GrGpuResource.cpp`)
// ============================================================================

/// Thread-safe unique ID generator mirroring `GrGpuResource::CreateUniqueID()`.
/// Never returns `0` (`SK_InvalidUniqueID`).
pub fn create_gpu_resource_unique_id() -> u32 {
    static NEXT_ID: AtomicU32 = AtomicU32::new(1);
    loop {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

/// Thread-safe debug trace key counter mirroring `GrManagedResource::fKeyCounter`.
pub fn next_managed_resource_trace_key() -> u32 {
    static NEXT_KEY: AtomicU32 = AtomicU32::new(0);
    NEXT_KEY.fetch_add(1, Ordering::Relaxed)
}

/// Exact port of `GrGpuResource::isPurgeable()`.
#[inline]
pub const fn gpu_resource_is_purgeable(
    has_ref: bool,
    has_no_command_buffer_usages: bool,
    budgeted_type: BudgetedType,
    has_unique_key: bool,
) -> bool {
    !has_ref
        && has_no_command_buffer_usages
        && !(matches!(budgeted_type, BudgetedType::UnbudgetedCacheable) && has_unique_key)
}

/// Exact port of `GrGpuResource::setUniqueKey` eligibility check.
#[inline]
pub const fn gpu_resource_can_set_unique_key(
    budgeted_type: BudgetedType,
    refs_wrapped_objects: bool,
    was_destroyed: bool,
) -> bool {
    if !matches!(budgeted_type, BudgetedType::Budgeted) && !refs_wrapped_objects {
        return false;
    }
    !was_destroyed
}

/// Exact port of `GrGpuResource::makeBudgeted` eligibility check.
#[inline]
pub const fn gpu_resource_can_make_budgeted(
    was_destroyed: bool,
    budgeted_type: BudgetedType,
) -> bool {
    !was_destroyed && matches!(budgeted_type, BudgetedType::UnbudgetedUncacheable)
}

/// Exact port of `GrGpuResource::makeUnbudgeted` eligibility check.
#[inline]
pub const fn gpu_resource_can_make_unbudgeted(
    was_destroyed: bool,
    budgeted_type: BudgetedType,
    has_unique_key: bool,
) -> bool {
    !was_destroyed && matches!(budgeted_type, BudgetedType::Budgeted) && !has_unique_key
}

/// Exact port of `GrGpuResource::getResourceName()`.
pub fn format_gpu_resource_name(unique_id: u32) -> String {
    format!("skia/gpu_resources/resource_{}", unique_id)
}

/// Exact port of `GrGpuResource::dumpMemoryStatisticsPriv` category tag selection.
#[inline]
pub fn memory_dump_category<'a>(has_unique_key: bool, unique_key_tag: Option<&'a str>) -> &'a str {
    if has_unique_key {
        unique_key_tag.unwrap_or("Other")
    } else {
        "Scratch"
    }
}

// ============================================================================
// GrAttachment (`src/gpu/ganesh/GrAttachment.cpp`)
// ============================================================================

pub const ATTACHMENT_USAGE_STENCIL: u8 = 0x1;
pub const ATTACHMENT_USAGE_COLOR: u8 = 0x2;
pub const ATTACHMENT_USAGE_TEXTURE: u8 = 0x4;

/// Exact port of `GrAttachment::onGpuMemorySize()`.
pub fn attachment_gpu_memory_size(
    supported_usages: u8,
    is_memoryless: bool,
    compression: TextureCompressionType,
    dimensions: ISize,
    bytes_per_block: usize,
    sample_cnt: i32,
) -> usize {
    if (supported_usages & ATTACHMENT_USAGE_TEXTURE) == 0 && !is_memoryless {
        let mut size = num_compressed_blocks(compression, dimensions) as u64;
        size = size.saturating_mul(bytes_per_block as u64);
        size = size.saturating_mul(sample_cnt.max(0) as u64);
        size as usize
    } else {
        0
    }
}

/// Exact port of `build_key` in `GrAttachment.cpp` (5 `u32` words).
#[inline]
pub const fn build_attachment_key_words(
    dimensions: ISize,
    format_key: u64,
    required_usage: u8,
    sample_cnt: i32,
    is_protected: bool,
    is_memoryless: bool,
) -> [u32; 5] {
    let w0 = dimensions.width as u32;
    let w1 = dimensions.height as u32;
    let w2 = (format_key & 0xFFFF_FFFF) as u32;
    let w3 = ((format_key >> 32) & 0xFFFF_FFFF) as u32;
    let w4 = ((is_protected as u32) << 0)
        | ((is_memoryless as u32) << 1)
        | ((required_usage as u32) << 2)
        | ((sample_cnt as u32) << 10);
    [w0, w1, w2, w3, w4]
}

/// Exact port of `GrAttachment::computeScratchKey` eligibility check.
#[inline]
pub const fn attachment_should_compute_scratch_key(supported_usages: u8) -> bool {
    (supported_usages & ATTACHMENT_USAGE_STENCIL) == 0
        && (supported_usages & ATTACHMENT_USAGE_TEXTURE) == 0
}

// ============================================================================
// GrSurface (`src/gpu/ganesh/GrSurface.cpp`)
// ============================================================================

/// Exact port of `GrSurface::ComputeSize`.
pub fn compute_surface_size(
    is_external_texture: bool,
    compression: TextureCompressionType,
    bytes_per_pixel: usize,
    mut dimensions: ISize,
    color_samples_per_pixel: i32,
    mipmapped: bool,
    bin_size: bool,
) -> usize {
    if is_external_texture {
        return 0;
    }
    if bin_size {
        dimensions = get_approx_size(dimensions);
    }
    let color_size = if !matches!(compression, TextureCompressionType::None) {
        total_compressed_data_size(compression, dimensions, mipmapped)
    } else {
        (dimensions.width.max(0) as usize)
            .saturating_mul(dimensions.height.max(0) as usize)
            .saturating_mul(bytes_per_pixel)
    };
    let mut final_size = (color_samples_per_pixel.max(0) as usize).saturating_mul(color_size);
    if mipmapped {
        final_size = final_size.saturating_add(color_size / 3);
    }
    final_size
}

// ============================================================================
// GrTexture (`src/gpu/ganesh/GrTexture.cpp`)
// ============================================================================

/// Mirror of `GrMipmapStatus`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum MipmapStatus {
    NotAllocated = 0,
    Dirty = 1,
    Valid = 2,
}

impl MipmapStatus {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Dirty,
            2 => Self::Valid,
            _ => Self::NotAllocated,
        }
    }

    #[inline]
    pub const fn mark_dirty(self) -> Self {
        match self {
            Self::Valid => Self::Dirty,
            other => other,
        }
    }

    #[inline]
    pub const fn mark_clean(self) -> Self {
        Self::Valid
    }
}

/// Computes `GrTexture::fMaxMipmapLevel` in constructor.
#[inline]
pub fn texture_max_mipmap_level(status: MipmapStatus, width: i32, height: i32) -> i32 {
    if matches!(status, MipmapStatus::NotAllocated) {
        0
    } else {
        compute_level_count(width, height) as i32
    }
}

/// Exact port of `GrTexture::ComputeScratchKey` (5 `u32` words).
#[inline]
pub const fn build_texture_scratch_key_words(
    dimensions: ISize,
    format_key: u64,
    renderable: bool,
    sample_cnt: i32,
    mipmapped: bool,
    is_protected: bool,
) -> [u32; 5] {
    let w0 = dimensions.width as u32;
    let w1 = dimensions.height as u32;
    let w2 = (format_key & 0xFFFF_FFFF) as u32;
    let w3 = ((format_key >> 32) & 0xFFFF_FFFF) as u32;
    let w4 = ((mipmapped as u32) << 0)
        | ((is_protected as u32) << 1)
        | ((renderable as u32) << 2)
        | ((sample_cnt as u32) << 3);
    [w0, w1, w2, w3, w4]
}

// ============================================================================
// GrGpuBuffer (`src/gpu/ganesh/GrGpuBuffer.cpp`)
// ============================================================================

/// Exact port of `GrGpuBuffer::ComputeScratchKeyForDynamicBuffer` payload words.
/// Returns `(word_count, [w0, w1, w2])` where `word_count == 1 + (sizeof(usize) + 3) / 4`.
#[inline]
pub const fn build_dynamic_buffer_scratch_key_words(
    size: usize,
    intended_type: u32,
) -> (usize, [u32; 3]) {
    let count = 1 + (core::mem::size_of::<usize>() + 3) / 4;
    let w0 = intended_type;
    let w1 = (size as u64 & 0xFFFF_FFFF) as u32;
    let w2 = ((size as u64) >> 32) as u32;
    (count, [w0, w1, w2])
}

/// Exact port of `GrGpuBuffer::clearToZero` precondition validation.
#[inline]
pub const fn gpu_buffer_can_clear_to_zero(was_destroyed: bool, is_xfer_gpu_to_cpu: bool) -> bool {
    !was_destroyed && !is_xfer_gpu_to_cpu
}

/// Exact port of `GrGpuBuffer::updateData` precondition & alignment validation.
#[inline]
pub const fn gpu_buffer_can_update_data(
    was_destroyed: bool,
    is_xfer_gpu_to_cpu: bool,
    preserve: bool,
    offset: usize,
    size: usize,
    preserve_alignment: usize,
) -> bool {
    if was_destroyed {
        return false;
    }
    if preserve && preserve_alignment > 1 {
        if (offset % preserve_alignment) != 0 || (size % preserve_alignment) != 0 {
            return false;
        }
    }
    if is_xfer_gpu_to_cpu {
        return false;
    }
    true
}

// ============================================================================
// GrRenderTarget (`src/gpu/ganesh/GrRenderTarget.cpp`)
// ============================================================================

/// Determines whether `GrRenderTarget::attachStencilAttachment` has work to do.
#[inline]
pub const fn render_target_should_attach_stencil(has_new: bool, has_existing: bool) -> bool {
    has_new || has_existing
}

// ============================================================================
// GrGpu (`src/gpu/ganesh/GrGpu.cpp`)
// ============================================================================

/// Exact port of `validate_texel_levels` in `GrGpu.cpp`.
/// `levels`: slice of `(has_pixels, row_bytes)` for each mip level `0..mip_level_count`.
pub fn validate_texel_levels(
    dimensions: ISize,
    bpp: usize,
    levels: &[(bool, usize)],
    write_pixels_row_bytes_support: bool,
) -> bool {
    let mip_level_count = levels.len();
    if mip_level_count == 0 {
        return false;
    }
    let has_base_pixels = levels[0].0;
    let mut levels_with_pixels_cnt = 0usize;
    let mut w = dimensions.width;
    let mut h = dimensions.height;

    for (current_mip_level, &(has_pixels, row_bytes)) in levels.iter().enumerate() {
        if has_pixels {
            let min_row_bytes = (w as usize).saturating_mul(bpp);
            if write_pixels_row_bytes_support {
                if row_bytes < min_row_bytes {
                    return false;
                }
                if bpp > 0 && (row_bytes % bpp) != 0 {
                    return false;
                }
            } else if row_bytes != min_row_bytes {
                return false;
            }
            levels_with_pixels_cnt += 1;
        }
        if w == 1 && h == 1 {
            if current_mip_level != mip_level_count - 1 {
                return false;
            }
        } else {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
    }
    // Either just a base layer or a full stack is required.
    if mip_level_count != 1 && (w != 1 || h != 1) {
        return false;
    }
    // Can specify just the base, all levels, or no levels.
    if !has_base_pixels {
        return levels_with_pixels_cnt == 0;
    }
    levels_with_pixels_cnt == 1 || levels_with_pixels_cnt == mip_level_count
}

/// Exact port of `GrGpu::createTexture(mipmapped)` mip level count: `32 - SkCLZ(max(w, h))`.
#[inline]
pub const fn compute_mip_level_count_from_dims(dimensions: ISize, mipmapped: bool) -> i32 {
    if !mipmapped {
        return 1;
    }
    let max_dim = if dimensions.width > dimensions.height {
        dimensions.width
    } else {
        dimensions.height
    };
    if max_dim <= 0 {
        return 1;
    }
    (32 - (max_dim as u32).leading_zeros()) as i32
}

/// Exact port of `GrGpu::createTexture(texels)` `levelClearMask` calculation (lines 215-227).
/// Note: Matches Skia's exact loop `if (!texels->fPixels) levelClearMask |= (1 << i)` for
/// bit-for-bit parity.
#[inline]
pub const fn compute_texel_level_clear_mask(
    should_initialize_textures: bool,
    texel_level_count: i32,
    base_has_pixels: bool,
) -> u32 {
    if !should_initialize_textures {
        return 0;
    }
    let mip_level_count = if texel_level_count > 1 {
        texel_level_count
    } else {
        1
    };
    if texel_level_count != 0 {
        if !base_has_pixels {
            let mut mask = 0u32;
            let mut i = 0;
            while i < mip_level_count {
                mask |= 1u32.wrapping_shl(i as u32);
                i += 1;
            }
            mask
        } else {
            0
        }
    } else {
        1u32.wrapping_shl(mip_level_count as u32).wrapping_sub(1)
    }
}

/// Exact port of `GrGpu::createBuffer` static transfer rejection.
#[inline]
pub const fn gpu_can_create_buffer(is_xfer_buffer: bool, is_static: bool) -> bool {
    !(is_xfer_buffer && is_static)
}

/// Exact port of `SkIRect::contains(const SkIRect& r)`.
#[inline]
pub fn irect_contains(outer: IRect, inner: IRect) -> bool {
    !inner.is_empty()
        && !outer.is_empty()
        && outer.left <= inner.left
        && outer.top <= inner.top
        && outer.right >= inner.right
        && outer.bottom >= inner.bottom
}

/// Exact port of `GrGpu::readPixels` bounds & rowBytes validation.
#[inline]
pub fn gpu_validate_read_pixels(
    surface_dims: ISize,
    rect: IRect,
    dst_bpp: usize,
    row_bytes: usize,
    read_pixels_row_bytes_support: bool,
) -> bool {
    let bounds = IRect::from_wh(surface_dims.width, surface_dims.height);
    if !irect_contains(bounds, rect) {
        return false;
    }
    let min_row_bytes = (rect.width() as usize).saturating_mul(dst_bpp);
    if !read_pixels_row_bytes_support {
        row_bytes == min_row_bytes
    } else {
        row_bytes >= min_row_bytes && (dst_bpp == 0 || (row_bytes % dst_bpp) == 0)
    }
}

/// Exact port of `GrGpu::writePixels` rect & mip count validation (prior to `validate_texel_levels`).
#[inline]
pub fn gpu_validate_write_pixels_rect(
    read_only: bool,
    surface_dims: ISize,
    rect: IRect,
    mip_level_count: i32,
) -> bool {
    if read_only || mip_level_count == 0 {
        return false;
    }
    let bounds = IRect::from_wh(surface_dims.width, surface_dims.height);
    if mip_level_count == 1 {
        irect_contains(bounds, rect)
    } else {
        rect == bounds
    }
}

/// Exact port of `GrGpu::transferPixelsTo` validation.
#[inline]
pub fn gpu_validate_transfer_pixels_to(
    read_only: bool,
    texture_dims: ISize,
    rect: IRect,
    buffer_bpp: usize,
    row_bytes: usize,
    write_pixels_row_bytes_support: bool,
) -> bool {
    if read_only {
        return false;
    }
    let bounds = IRect::from_wh(texture_dims.width, texture_dims.height);
    if !irect_contains(bounds, rect) {
        return false;
    }
    let min_row_bytes = (rect.width() as usize).saturating_mul(buffer_bpp);
    if write_pixels_row_bytes_support {
        row_bytes >= min_row_bytes && (buffer_bpp == 0 || (row_bytes % buffer_bpp) == 0)
    } else {
        row_bytes == min_row_bytes
    }
}

/// Exact port of `GrGpu::transferPixelsFrom` rect validation.
#[inline]
pub fn gpu_validate_transfer_pixels_from(surface_dims: ISize, rect: IRect) -> bool {
    irect_contains(IRect::from_wh(surface_dims.width, surface_dims.height), rect)
}

/// Exact port of `GrGpu::CompressedDataIsCorrect`.
#[inline]
pub fn compressed_data_is_correct(
    dimensions: ISize,
    compression: TextureCompressionType,
    mipmapped: bool,
    length: usize,
) -> bool {
    total_compressed_data_size(compression, dimensions, mipmapped) == length
}

/// Exact port of `GrGpu::createCompressedTexture` validation.
pub fn gpu_validate_create_compressed_texture(
    dimensions: ISize,
    max_texture_size: i32,
    has_data: bool,
    compression: TextureCompressionType,
    is_texturable_2d: bool,
    mipmapped: bool,
    data_size: usize,
) -> bool {
    if dimensions.width < 1
        || dimensions.width > max_texture_size
        || dimensions.height < 1
        || dimensions.height > max_texture_size
    {
        return false;
    }
    if !has_data || matches!(compression, TextureCompressionType::None) || !is_texturable_2d {
        return false;
    }
    data_size >= total_compressed_data_size(compression, dimensions, mipmapped)
}

/// Exact port of `GrGpu::createBackendTexture` validation.
#[inline]
pub const fn gpu_validate_create_backend_texture(
    format_valid: bool,
    is_compressed: bool,
    dimensions: ISize,
    max_texture_size: i32,
    mipmapped: bool,
    mipmap_support: bool,
) -> bool {
    if !format_valid || is_compressed {
        return false;
    }
    if dimensions.width <= 0
        || dimensions.height <= 0
        || dimensions.width > max_texture_size
        || dimensions.height > max_texture_size
    {
        return false;
    }
    if mipmapped && !mipmap_support {
        return false;
    }
    true
}

/// Exact port of `GrGpu::createCompressedBackendTexture` validation.
#[inline]
pub const fn gpu_validate_create_compressed_backend_texture(
    format_valid: bool,
    compression: TextureCompressionType,
    dimensions: ISize,
    max_texture_size: i32,
    mipmapped: bool,
    mipmap_support: bool,
) -> bool {
    if !format_valid || matches!(compression, TextureCompressionType::None) {
        return false;
    }
    if dimensions.width <= 0
        || dimensions.height <= 0
        || dimensions.width > max_texture_size
        || dimensions.height > max_texture_size
    {
        return false;
    }
    if mipmapped && !mipmap_support {
        return false;
    }
    true
}

/// Snapshot of `GrGpu::Stats` for formatting (`GrGpu::Stats::dump`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuStatsSnapshot {
    pub texture_creates: i32,
    pub texture_uploads: i32,
    pub transfers_to_texture: i32,
    pub transfers_from_surface: i32,
    pub stencil_attachment_creates: i32,
    pub msaa_attachment_creates: i32,
    pub num_draws: i32,
    pub num_scratch_textures_reused: i32,
    pub num_scratch_msaa_attachments_reused: i32,
    pub render_passes: i32,
    pub num_reordered_dags_over_budget: i32,
}

/// Exact port of `GrGpu::Stats::dump(SkString*)`.
pub fn format_gpu_stats(s: &GpuStatsSnapshot) -> String {
    format!(
        "Textures Created: {}\n\
         Texture Uploads: {}\n\
         Transfers to Texture: {}\n\
         Transfers from Surface: {}\n\
         Stencil Buffer Creates: {}\n\
         MSAA Attachment Creates: {}\n\
         Number of draws: {}\n\
         Number of Scratch Textures reused {}\n\
         Number of Scratch MSAA Attachments reused {}\n\
         Number of Render Passes: {}\n\
         Reordered DAGs Over Budget: {}\n",
        s.texture_creates,
        s.texture_uploads,
        s.transfers_to_texture,
        s.transfers_from_surface,
        s.stencil_attachment_creates,
        s.msaa_attachment_creates,
        s.num_draws,
        s.num_scratch_textures_reused,
        s.num_scratch_msaa_attachments_reused,
        s.render_passes,
        s.num_reordered_dags_over_budget,
    )
}

// ============================================================================
// GrResourceProvider (`src/gpu/ganesh/GrResourceProvider.cpp`)
// ============================================================================

pub const MAX_NUM_NON_AA_QUADS: i32 = 1 << 12;
pub const VERTS_PER_NON_AA_QUAD: i32 = 4;
pub const INDICES_PER_NON_AA_QUAD: i32 = 6;
pub const NON_AA_QUAD_INDEX_PATTERN: [u16; 6] = [0, 1, 2, 2, 1, 3];

pub const MAX_NUM_AA_QUADS: i32 = 1 << 9;
pub const VERTS_PER_AA_QUAD: i32 = 8;
pub const INDICES_PER_AA_QUAD: i32 = 30;
#[rustfmt::skip]
pub const AA_QUAD_INDEX_PATTERN: [u16; 30] = [
    0, 1, 2, 1, 3, 2,
    0, 4, 1, 4, 5, 1,
    0, 6, 4, 0, 2, 6,
    2, 3, 6, 3, 7, 6,
    1, 5, 3, 3, 5, 7,
];

/// Exact port of `SkNextSizePow2(size_t)`.
#[inline]
pub const fn next_size_pow2(n: usize) -> usize {
    const HIGH_BIT: usize = 1usize << (usize::BITS - 1);
    if n == 0 {
        return 1;
    }
    if n >= HIGH_BIT {
        return n;
    }
    n.next_power_of_two()
}

/// Exact port of `GrResourceProvider::createBuffer` dynamic buffer pow2+midpoint binning.
#[inline]
pub const fn compute_dynamic_buffer_alloc_size(size: usize, is_uniform: bool) -> usize {
    const MIN_SIZE: usize = 1 << 12;
    const MIN_UNIFORM_SIZE: usize = 1 << 7;
    let min_sz = if is_uniform { MIN_UNIFORM_SIZE } else { MIN_SIZE };
    let alloc_size = if size > min_sz { size } else { min_sz };
    let ceil_pow2 = next_size_pow2(alloc_size);
    let floor_pow2 = ceil_pow2 >> 1;
    let mid = floor_pow2 + (floor_pow2 >> 1);
    if alloc_size <= mid {
        mid
    } else {
        ceil_pow2
    }
}

/// Exact port of `GrResourceProvider::createPatternedIndexBuffer` index table generation.
pub fn fill_patterned_indices(pattern: &[u16], reps: usize, vert_count: usize, out: &mut [u16]) {
    let pattern_size = pattern.len();
    debug_assert!(out.len() >= pattern_size * reps);
    for i in 0..reps {
        let base_idx = i * pattern_size;
        let base_vert = (i * vert_count) as u16;
        for j in 0..pattern_size {
            out[base_idx + j] = base_vert.wrapping_add(pattern[j]);
        }
    }
}

/// Action returned by `plan_prepare_level` mirroring `prepare_level` in `GrResourceProvider.cpp`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrepareLevelPlan {
    Empty,
    InvalidRowBytes,
    UseInPlace { actual_row_bytes: usize },
    ConvertToTemp { actual_row_bytes: usize, temp_row_bytes: usize, temp_bytes: usize },
}

/// Exact port of `prepare_level` in `GrResourceProvider.cpp`.
#[inline]
pub fn plan_prepare_level(
    has_pixels: bool,
    dimensions: ISize,
    row_bytes_support: bool,
    orig_color_type: i32,
    orig_bpp: usize,
    allowed_color_type: i32,
    allowed_bpp: usize,
    in_row_bytes: usize,
) -> PrepareLevelPlan {
    if !has_pixels {
        return PrepareLevelPlan::Empty;
    }
    let min_rb = (dimensions.width as usize).saturating_mul(orig_bpp);
    let actual_rb = if in_row_bytes != 0 {
        in_row_bytes
    } else {
        min_rb
    };
    if actual_rb < min_rb {
        return PrepareLevelPlan::InvalidRowBytes;
    }
    if orig_color_type == allowed_color_type && (actual_rb == min_rb || row_bytes_support) {
        return PrepareLevelPlan::UseInPlace {
            actual_row_bytes: actual_rb,
        };
    }
    let temp_rb = (dimensions.width as usize).saturating_mul(allowed_bpp);
    let temp_bytes = temp_rb.saturating_mul(dimensions.height.max(0) as usize);
    PrepareLevelPlan::ConvertToTemp {
        actual_row_bytes: actual_rb,
        temp_row_bytes: temp_rb,
        temp_bytes,
    }
}

/// Exact port of `num_stencil_samples` in `GrResourceProvider.cpp`.
#[inline]
pub const fn num_stencil_samples(
    rt_num_samples: i32,
    use_msaa_surface: bool,
    internal_msaa_count: i32,
) -> i32 {
    if rt_num_samples == 1 && use_msaa_surface {
        internal_msaa_count
    } else {
        rt_num_samples
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_and_attachment_sizes() {
        // 64x64 RGBA8 (4 bpp), 1 sample, no mips -> 16384
        assert_eq!(
            compute_surface_size(
                false,
                TextureCompressionType::None,
                4,
                ISize { width: 64, height: 64 },
                1,
                false,
                false
            ),
            16384
        );
        // Same with mipmaps -> 16384 + 16384/3 = 21845
        assert_eq!(
            compute_surface_size(
                false,
                TextureCompressionType::None,
                4,
                ISize { width: 64, height: 64 },
                1,
                true,
                false
            ),
            16384 + 16384 / 3
        );
        // External texture -> 0
        assert_eq!(
            compute_surface_size(
                true,
                TextureCompressionType::None,
                4,
                ISize { width: 64, height: 64 },
                1,
                false,
                false
            ),
            0
        );
        // Attachment with kTexture or memoryless -> 0
        assert_eq!(
            attachment_gpu_memory_size(
                ATTACHMENT_USAGE_TEXTURE,
                false,
                TextureCompressionType::None,
                ISize { width: 64, height: 64 },
                4,
                1
            ),
            0
        );
        assert_eq!(
            attachment_gpu_memory_size(
                ATTACHMENT_USAGE_COLOR,
                true,
                TextureCompressionType::None,
                ISize { width: 64, height: 64 },
                4,
                4
            ),
            0
        );
        // MSAA color attachment -> 64*64*4*4 = 65536
        assert_eq!(
            attachment_gpu_memory_size(
                ATTACHMENT_USAGE_COLOR,
                false,
                TextureCompressionType::None,
                ISize { width: 64, height: 64 },
                4,
                4
            ),
            65536
        );
    }

    #[test]
    fn key_word_packing() {
        let fmt: u64 = 0x1122_3344_5566_7788;
        let aw = build_attachment_key_words(
            ISize { width: 320, height: 240 },
            fmt,
            ATTACHMENT_USAGE_STENCIL,
            4,
            true,
            false,
        );
        assert_eq!(aw[0], 320);
        assert_eq!(aw[1], 240);
        assert_eq!(aw[2], 0x5566_7788);
        assert_eq!(aw[3], 0x1122_3344);
        assert_eq!(aw[4], 1 | (1 << 2) | (4 << 10));

        let tw = build_texture_scratch_key_words(
            ISize { width: 128, height: 64 },
            fmt,
            true,
            4,
            true,
            false,
        );
        assert_eq!(tw[4], 1 | (1 << 2) | (4 << 3));
    }

    #[test]
    fn dynamic_buffer_binning_and_patterned_indices() {
        assert_eq!(compute_dynamic_buffer_alloc_size(10, false), 4096);
        assert_eq!(compute_dynamic_buffer_alloc_size(10, true), 128);
        assert_eq!(compute_dynamic_buffer_alloc_size(4096, false), 4096);
        assert_eq!(compute_dynamic_buffer_alloc_size(4097, false), 6144);
        assert_eq!(compute_dynamic_buffer_alloc_size(6144, false), 6144);
        assert_eq!(compute_dynamic_buffer_alloc_size(6145, false), 8192);

        let mut out = vec![0u16; 12];
        fill_patterned_indices(&NON_AA_QUAD_INDEX_PATTERN, 2, 4, &mut out);
        assert_eq!(out, vec![0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7]);
    }

    #[test]
    fn validate_texel_levels_cases() {
        // 4x4 with 3 levels (4x4, 2x2, 1x1), 4 bpp
        let valid = [(true, 16), (true, 8), (true, 4)];
        assert!(validate_texel_levels(ISize { width: 4, height: 4 }, 4, &valid, false));
        // Base only in 3-level chain
        let base_only = [(true, 16), (false, 0), (false, 0)];
        assert!(validate_texel_levels(ISize { width: 4, height: 4 }, 4, &base_only, false));
        // Missing base with non-base pixels -> invalid
        let bad = [(false, 0), (true, 8), (false, 0)];
        assert!(!validate_texel_levels(ISize { width: 4, height: 4 }, 4, &bad, false));
        // Padded row bytes allowed only when rowBytesSupport == true
        let padded = [(true, 20)];
        assert!(!validate_texel_levels(ISize { width: 4, height: 4 }, 4, &padded, false));
        assert!(validate_texel_levels(ISize { width: 4, height: 4 }, 4, &padded, true));
        // Unaligned row bytes rejected even when rowBytesSupport == true
        let unaligned = [(true, 18)];
        assert!(!validate_texel_levels(ISize { width: 4, height: 4 }, 4, &unaligned, true));
    }

    #[test]
    fn gpu_stats_dump_exact() {
        let s = GpuStatsSnapshot {
            texture_creates: 1,
            texture_uploads: 2,
            transfers_to_texture: 3,
            transfers_from_surface: 4,
            stencil_attachment_creates: 5,
            msaa_attachment_creates: 6,
            num_draws: 7,
            num_scratch_textures_reused: 8,
            num_scratch_msaa_attachments_reused: 9,
            render_passes: 10,
            num_reordered_dags_over_budget: 11,
        };
        let out = format_gpu_stats(&s);
        assert!(out.contains("Textures Created: 1\n"));
        assert!(out.contains("Number of Scratch Textures reused 8\n"));
        assert!(out.contains("Reordered DAGs Over Budget: 11\n"));
    }

    #[test]
    fn gpu_validations_and_prepare_level() {
        let dims = ISize { width: 64, height: 64 };
        let sub = IRect::make_ltrb(8, 8, 24, 24);
        assert!(gpu_validate_read_pixels(dims, sub, 4, 64, false));
        assert!(!gpu_validate_read_pixels(dims, sub, 4, 80, false));
        assert!(gpu_validate_read_pixels(dims, sub, 4, 80, true));
        assert!(!gpu_validate_read_pixels(dims, sub, 4, 78, true));

        // Write pixels: mipped write requires full surface rect
        assert!(gpu_validate_write_pixels_rect(false, dims, sub, 1));
        assert!(!gpu_validate_write_pixels_rect(false, dims, sub, 3));
        assert!(gpu_validate_write_pixels_rect(
            false,
            dims,
            IRect::from_wh(64, 64),
            3
        ));
        assert!(!gpu_validate_write_pixels_rect(true, dims, sub, 1));

        // Resource lifecycle predicates
        assert!(gpu_resource_is_purgeable(
            false,
            true,
            BudgetedType::Budgeted,
            true
        ));
        assert!(!gpu_resource_is_purgeable(
            false,
            true,
            BudgetedType::UnbudgetedCacheable,
            true
        ));
        assert!(gpu_resource_is_purgeable(
            false,
            true,
            BudgetedType::UnbudgetedCacheable,
            false
        ));
        assert_eq!(
            format_gpu_resource_name(123),
            "skia/gpu_resources/resource_123"
        );

        // Prepare level planning
        assert_eq!(
            plan_prepare_level(false, dims, false, 1, 4, 1, 4, 0),
            PrepareLevelPlan::Empty
        );
        assert_eq!(
            plan_prepare_level(true, dims, false, 1, 4, 1, 4, 100),
            PrepareLevelPlan::InvalidRowBytes
        );
        assert_eq!(
            plan_prepare_level(true, dims, false, 1, 4, 1, 4, 0),
            PrepareLevelPlan::UseInPlace {
                actual_row_bytes: 256
            }
        );
        assert_eq!(
            plan_prepare_level(true, dims, false, 1, 4, 2, 2, 256),
            PrepareLevelPlan::ConvertToTemp {
                actual_row_bytes: 256,
                temp_row_bytes: 128,
                temp_bytes: 8192,
            }
        );

        // AA quad index pattern check
        let mut aa_out = vec![0u16; 60];
        fill_patterned_indices(&AA_QUAD_INDEX_PATTERN, 2, VERTS_PER_AA_QUAD as usize, &mut aa_out);
        assert_eq!(aa_out[0], 0);
        assert_eq!(aa_out[29], 7);
        assert_eq!(aa_out[30], 8);
        assert_eq!(aa_out[59], 15);
    }
}
