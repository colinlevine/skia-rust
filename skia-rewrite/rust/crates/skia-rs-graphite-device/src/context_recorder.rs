//! Safe Rust port of algorithmic logic from `Context.cpp`, `Recorder.cpp`, and `Recording.cpp`.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use skia_rs_geometry::{IPoint, IRect, ISize};
use skia_rs_graphite_core::texture_format::{texture_format_bytes_per_block, TextureFormat};

use crate::{compute_mipmap_level_count, irect_contains};

/// Matches `SK_InvalidUniqueID` / `SK_InvalidGenID`.
pub const INVALID_ID: u32 = 0;

/// Global atomic counter matching `Context::ContextID::Next()`.
static NEXT_CONTEXT_ID: AtomicU32 = AtomicU32::new(1);

/// Global atomic counter matching `Recorder`'s `next_id()`.
static NEXT_RECORDER_ID: AtomicU32 = AtomicU32::new(1);

/// Testing flag matching `gDisableSmallSizeReadCPUFallback` in `Context.cpp`.
static DISABLE_SMALL_SIZE_READ_CPU_FALLBACK: AtomicBool = AtomicBool::new(false);

/// Generates the next non-zero Context ID (`Context::ContextID::Next()`).
pub fn next_context_id() -> u32 {
    loop {
        let id = NEXT_CONTEXT_ID.fetch_add(1, Ordering::Relaxed);
        if id != INVALID_ID {
            return id;
        }
    }
}

/// Generates the next non-zero Recorder ID (`Recorder.cpp::next_id()`).
pub fn next_recorder_id() -> u32 {
    loop {
        let id = NEXT_RECORDER_ID.fetch_add(1, Ordering::Relaxed);
        if id != INVALID_ID {
            return id;
        }
    }
}

/// Sets `gDisableSmallSizeReadCPUFallback` (testing helper).
pub fn set_disable_small_size_read_cpu_fallback(disable: bool) {
    DISABLE_SMALL_SIZE_READ_CPU_FALLBACK.store(disable, Ordering::Relaxed);
}

/// Gets `gDisableSmallSizeReadCPUFallback`.
pub fn disable_small_size_read_cpu_fallback() -> bool {
    DISABLE_SMALL_SIZE_READ_CPU_FALLBACK.load(Ordering::Relaxed)
}

/// Resolves `submitInfo.fSync` against `caps->allowCpuSync()` (`Context::submit`).
/// Returns `(effective_sync_to_cpu, unsupported_sync_warning)`.
#[inline]
pub const fn resolve_submit_sync(requested_sync: bool, allow_cpu_sync: bool) -> (bool, bool) {
    if requested_sync && !allow_cpu_sync {
        (false, true)
    } else {
        (requested_sync, false)
    }
}

/// Validates `Context::AsyncParams::validate()`.
#[inline]
pub fn validate_async_params(
    has_src: bool,
    is_protected: bool,
    src_dims: ISize,
    src_rect: IRect,
    dst_info_valid: bool,
) -> bool {
    if !has_src || is_protected {
        return false;
    }
    let src_bounds = IRect::from_wh(src_dims.width, src_dims.height);
    if !irect_contains(src_bounds, src_rect) {
        return false;
    }
    dst_info_valid
}

/// Small-read pixel area threshold (`64 * 64`) in `Context::asyncReadPixels`.
pub const SMALL_READ_AREA_THRESHOLD: i64 = 64 * 64;

/// Decision outcome for `Context::asyncReadPixels` GPU conversion planning.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AsyncReadConversionPlan {
    pub require_conversion: bool,
    pub try_gpu_conversion: bool,
    pub should_attempt_copy_as_draw: bool,
}

/// Computes whether `Context::asyncReadPixels` should attempt a GPU `CopyAsDraw` conversion.
pub fn plan_async_read_conversion(
    has_view: bool,
    is_copyable_src: bool,
    src_rect_dims: ISize,
    is_bottom_left: bool,
    has_xfer_fn: bool,
    xfer_is_identity: bool,
) -> AsyncReadConversionPlan {
    let require_conversion = !has_view || !is_copyable_src;
    let area = (src_rect_dims.width as i64) * (src_rect_dims.height as i64);
    let small_read = !disable_small_size_read_cpu_fallback() && area < SMALL_READ_AREA_THRESHOLD;
    let try_gpu_conversion =
        !small_read && has_view && (is_bottom_left || (has_xfer_fn && !xfer_is_identity));
    AsyncReadConversionPlan {
        require_conversion,
        try_gpu_conversion,
        should_attempt_copy_as_draw: require_conversion || try_gpu_conversion,
    }
}

/// Transfer buffer & copy geometry plan matching `Context::transferPixels`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PixelTransferPlan {
    pub row_bytes: usize,
    pub buffer_size: usize,
    pub copy_rect: IRect,
    pub flip_y: bool,
}

/// Safely aligns `val` up to a power-of-two `alignment`, returning `None` on overflow.
#[inline]
pub fn safe_align_up(val: usize, alignment: usize) -> Option<usize> {
    if alignment == 0 || !alignment.is_power_of_two() {
        return None;
    }
    let mask = alignment - 1;
    val.checked_add(mask).map(|v| v & !mask)
}

/// Computes aligned row bytes matching `Caps::getAlignedTextureDataRowBytes`.
#[inline]
pub fn align_texture_data_row_bytes(
    unaligned_row_bytes: usize,
    transfer_row_alignment: usize,
    bytes_per_block: usize,
) -> Option<usize> {
    if bytes_per_block == 0 {
        return None;
    }
    let alignment = transfer_row_alignment.max(bytes_per_block);
    // Align to multiple of alignment (supports non-pow2 like 3/6/12 if needed)
    let rem = unaligned_row_bytes % alignment;
    if rem == 0 {
        Some(unaligned_row_bytes)
    } else {
        unaligned_row_bytes.checked_add(alignment - rem)
    }
}

/// Computes `PixelTransferPlan` for `Context::transferPixels`.
pub fn plan_pixel_transfer(
    format: TextureFormat,
    src_dims: ISize,
    src_rect: IRect,
    is_bottom_left: bool,
    aligned_row_bytes: usize,
    transfer_buffer_alignment: usize,
) -> Option<PixelTransferPlan> {
    let bpp = texture_format_bytes_per_block(format);
    if bpp <= 0 || src_rect.width() <= 0 || src_rect.height() <= 0 {
        return None;
    }
    let _unaligned = (bpp as usize).checked_mul(src_rect.width() as usize)?;
    if aligned_row_bytes == 0 {
        return None;
    }
    let raw_size = aligned_row_bytes.checked_mul(src_rect.height() as usize)?;
    let buffer_size = safe_align_up(raw_size, transfer_buffer_alignment)?;
    if buffer_size == 0 {
        return None;
    }

    let flip_y = is_bottom_left;
    let copy_rect = if flip_y {
        let h = src_dims.height;
        IRect::from_ltrb(
            src_rect.left,
            h - src_rect.bottom,
            src_rect.right,
            h - src_rect.top,
        )
    } else {
        src_rect
    };

    Some(PixelTransferPlan {
        row_bytes: aligned_row_bytes,
        buffer_size,
        copy_rect,
        flip_y,
    })
}

/// Builds the 3 plane 4x5 color matrices `(y_m, u_m, v_m)` from `base_m` (`SkColorMatrix_RGB2YUV`)
/// matching `Context::asyncReadPixelsYUV420`, placing Y/U/V into the alpha row (indices 15..20).
pub fn build_yuv420_plane_matrices(base_m: &[f32; 20]) -> ([f32; 20], [f32; 20], [f32; 20]) {
    let mut y_m = [0.0f32; 20];
    let mut u_m = [0.0f32; 20];
    let mut v_m = [0.0f32; 20];
    y_m[15..20].copy_from_slice(&base_m[0..5]);
    u_m[15..20].copy_from_slice(&base_m[5..10]);
    v_m[15..20].copy_from_slice(&base_m[10..15]);
    (y_m, u_m, v_m)
}

/// Computes UV plane dimensions for 4:2:0 readback (`ya.w / 2, ya.h / 2`).
#[inline]
pub const fn yuv420_uv_dimensions(ya_dims: ISize) -> ISize {
    ISize {
        width: ya_dims.width / 2,
        height: ya_dims.height / 2,
    }
}

/// Validation result for `RecordingPriv::setupDeferredTarget`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DeferredTargetError {
    Ok = 0,
    MipmapMismatch = 1,
    DimensionsMismatch = 2,
    TranslationNotAllowed = 3,
    ClipNotAllowed = 4,
}

/// Validates deferred replay target parameters matching `RecordingPriv::setupDeferredTarget`.
pub fn validate_deferred_target(
    surface_mipmapped: bool,
    target_mipmapped: bool,
    target_is_fully_lazy: bool,
    target_dims: ISize,
    surface_dims: ISize,
    target_translation: IPoint,
    target_clip: IRect,
) -> DeferredTargetError {
    if surface_mipmapped != target_mipmapped {
        return DeferredTargetError::MipmapMismatch;
    }
    if !target_is_fully_lazy {
        if target_dims != surface_dims {
            return DeferredTargetError::DimensionsMismatch;
        }
        if target_translation.x != 0 || target_translation.y != 0 {
            return DeferredTargetError::TranslationNotAllowed;
        }
        if !target_clip.is_empty() {
            return DeferredTargetError::ClipNotAllowed;
        }
    }
    DeferredTargetError::Ok
}

/// Computes expected mip level count for `Recorder::updateBackendTexture`.
#[inline]
pub const fn expected_backend_texture_mip_levels(dims: ISize, mipmapped: bool) -> i32 {
    if mipmapped {
        compute_mipmap_level_count(dims.width, dims.height) + 1
    } else {
        1
    }
}

/// Validates `Recorder::updateBackendTexture` parameters.
#[inline]
pub const fn validate_update_backend_texture(
    tex_valid: bool,
    backend_matches: bool,
    has_src_data: bool,
    num_levels: i32,
    dims: ISize,
    mipmapped: bool,
) -> bool {
    if !tex_valid || !backend_matches || !has_src_data || num_levels <= 0 {
        return false;
    }
    num_levels == expected_backend_texture_mip_levels(dims, mipmapped)
}

/// Computes the recording's `recorderID` field when snapping a `Recording`:
/// `require_ordered_recordings ? recorder_unique_id : SK_InvalidGenID`.
#[inline]
pub const fn recording_order_id(require_ordered_recordings: bool, recorder_unique_id: u32) -> u32 {
    if require_ordered_recordings {
        recorder_unique_id
    } else {
        INVALID_ID
    }
}

/// Matches `Recorder::kMaxKeyAndDataBuilders`.
pub const MAX_KEY_AND_DATA_BUILDERS: usize = 4;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ipoint, isize_new};

    #[test]
    fn unique_ids_are_nonzero_and_monotonic() {
        let a = next_context_id();
        let b = next_context_id();
        assert_ne!(a, 0);
        assert_ne!(b, 0);
        assert_ne!(a, b);

        let r1 = next_recorder_id();
        let r2 = next_recorder_id();
        assert_ne!(r1, 0);
        assert_ne!(r2, 0);
        assert_ne!(r1, r2);
    }

    #[test]
    fn submit_sync_resolution() {
        assert_eq!(resolve_submit_sync(true, true), (true, false));
        assert_eq!(resolve_submit_sync(true, false), (false, true));
        assert_eq!(resolve_submit_sync(false, false), (false, false));
        assert_eq!(resolve_submit_sync(false, true), (false, false));
    }

    #[test]
    fn async_read_validation_and_plan() {
        assert!(validate_async_params(
            true,
            false,
            isize_new(100, 100),
            IRect::from_ltrb(10, 10, 50, 50),
            true,
        ));
        assert!(!validate_async_params(
            true,
            true,
            isize_new(100, 100),
            IRect::from_ltrb(10, 10, 50, 50),
            true,
        ));
        assert!(!validate_async_params(
            true,
            false,
            isize_new(100, 100),
            IRect::from_ltrb(10, 10, 101, 50),
            true,
        ));

        // Small read skips optional GPU conversion
        let small = plan_async_read_conversion(true, true, isize_new(32, 32), true, true, false);
        assert!(!small.require_conversion);
        assert!(!small.try_gpu_conversion);

        // Large read with bottom-left origin tries GPU conversion
        let large = plan_async_read_conversion(true, true, isize_new(128, 128), true, true, true);
        assert!(!large.require_conversion);
        assert!(large.try_gpu_conversion);
        assert!(large.should_attempt_copy_as_draw);
    }

    #[test]
    fn pixel_transfer_plan_flip_y() {
        let plan = plan_pixel_transfer(
            TextureFormat::RGBA8,
            isize_new(100, 80),
            IRect::from_ltrb(10, 5, 30, 25),
            true,
            256,
            256,
        )
        .unwrap();
        assert_eq!(plan.row_bytes, 256);
        assert_eq!(plan.buffer_size, 256 * 20);
        assert_eq!(plan.copy_rect, IRect::from_ltrb(10, 55, 30, 75));
        assert!(plan.flip_y);
    }

    #[test]
    fn yuv420_plane_matrices_layout() {
        let mut base = [0.0f32; 20];
        for (i, slot) in base.iter_mut().enumerate() {
            *slot = (i + 1) as f32;
        }
        let (ym, um, vm) = build_yuv420_plane_matrices(&base);
        assert_eq!(&ym[0..15], &[0.0; 15]);
        assert_eq!(&ym[15..20], &[1.0, 2.0, 3.0, 4.0, 5.0]);
        assert_eq!(&um[15..20], &[6.0, 7.0, 8.0, 9.0, 10.0]);
        assert_eq!(&vm[15..20], &[11.0, 12.0, 13.0, 14.0, 15.0]);
        assert_eq!(yuv420_uv_dimensions(isize_new(64, 48)), isize_new(32, 24));
    }

    #[test]
    fn deferred_target_validation() {
        assert_eq!(
            validate_deferred_target(
                true,
                false,
                true,
                isize_new(64, 64),
                isize_new(64, 64),
                ipoint(0, 0),
                IRect::make_empty(),
            ),
            DeferredTargetError::MipmapMismatch
        );
        assert_eq!(
            validate_deferred_target(
                true,
                true,
                false,
                isize_new(64, 64),
                isize_new(32, 32),
                ipoint(0, 0),
                IRect::make_empty(),
            ),
            DeferredTargetError::DimensionsMismatch
        );
        assert_eq!(
            validate_deferred_target(
                true,
                true,
                false,
                isize_new(64, 64),
                isize_new(64, 64),
                ipoint(1, 0),
                IRect::make_empty(),
            ),
            DeferredTargetError::TranslationNotAllowed
        );
        assert_eq!(
            validate_deferred_target(
                true,
                true,
                false,
                isize_new(64, 64),
                isize_new(64, 64),
                ipoint(0, 0),
                IRect::from_ltrb(0, 0, 10, 10),
            ),
            DeferredTargetError::ClipNotAllowed
        );
        assert_eq!(
            validate_deferred_target(
                false,
                false,
                true,
                isize_new(64, 64),
                isize_new(128, 128),
                ipoint(5, 5),
                IRect::from_ltrb(0, 0, 10, 10),
            ),
            DeferredTargetError::Ok
        );
    }

    #[test]
    fn update_backend_texture_mip_levels() {
        assert_eq!(expected_backend_texture_mip_levels(isize_new(64, 32), true), 7);
        assert_eq!(expected_backend_texture_mip_levels(isize_new(64, 32), false), 1);
        assert!(validate_update_backend_texture(
            true,
            true,
            true,
            7,
            isize_new(64, 32),
            true,
        ));
        assert!(!validate_update_backend_texture(
            true,
            true,
            true,
            6,
            isize_new(64, 32),
            true,
        ));
    }
}
