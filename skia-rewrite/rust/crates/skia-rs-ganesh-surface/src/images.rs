#![forbid(unsafe_code)]

//! Algorithmic logic ported from `GrBackendTextureImageGenerator.cpp`, `GrPromiseImageTexture.cpp`,
//! and all 10 `src/gpu/ganesh/image/*.cpp` files.

use crate::irect_contains;
use skia_rs_geometry::{IRect, ISize};

/// Matches `GrImageTexGenPolicy`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ImageTexGenPolicy {
    Draw = 0,
    NewUncachedBudgeted = 1,
    NewUncachedUnbudgeted = 2,
}

/// Borrowing check result for `GrBackendTextureImageGenerator::onGenerateTexture`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BorrowContextResult {
    /// Already borrowed by a different DirectContext — fail with warning.
    ConflictDifferentContext = 0,
    /// Already borrowed by the same DirectContext — reuse existing release callback.
    ReuseSameContext = 1,
    /// Not yet borrowed — create new release callback and ref helper.
    NewBorrow = 2,
}

#[inline]
pub const fn check_backend_texture_borrow(
    borrowing_id_valid: bool,
    borrowing_id_matches: bool,
) -> BorrowContextResult {
    if borrowing_id_valid {
        if !borrowing_id_matches {
            BorrowContextResult::ConflictDifferentContext
        } else {
            BorrowContextResult::ReuseSameContext
        }
    } else {
        BorrowContextResult::NewBorrow
    }
}

/// Returns `true` if `GrBackendTextureImageGenerator::onGenerateTexture` can return the lazy proxy
/// directly without copying.
#[inline]
pub const fn backend_tex_gen_can_return_direct(
    policy: ImageTexGenPolicy,
    want_mipmapped: bool,
    proxy_mipmapped: bool,
) -> bool {
    (policy as u8 == ImageTexGenPolicy::Draw as u8) && (!want_mipmapped || proxy_mipmapped)
}

/// Matches `skgpu::ganesh::CopyView` budgeted mapping.
#[inline]
pub const fn copy_view_is_budgeted(policy: ImageTexGenPolicy) -> bool {
    policy as u8 == ImageTexGenPolicy::NewUncachedBudgeted as u8
}

/// Matches `GrImageUtils.cpp` `RasterAsView` policy & mipmap upgrade.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RasterAsViewPlan {
    pub use_cached: bool,
    pub mipmapped: bool,
    pub budgeted: bool,
}

#[inline]
pub const fn plan_raster_as_view(
    policy: ImageTexGenPolicy,
    want_mipmapped: bool,
    raster_has_mipmaps: bool,
) -> RasterAsViewPlan {
    if policy as u8 == ImageTexGenPolicy::Draw as u8 {
        RasterAsViewPlan {
            use_cached: true,
            mipmapped: want_mipmapped || raster_has_mipmaps,
            budgeted: true,
        }
    } else {
        RasterAsViewPlan {
            use_cached: false,
            mipmapped: want_mipmapped,
            budgeted: policy as u8 != ImageTexGenPolicy::NewUncachedUnbudgeted as u8,
        }
    }
}

/// Matches `GrImageUtils.cpp` `AsView` and `TextureFromImage` mipmap eligibility.
#[inline]
pub const fn effective_mipmapped(
    want_mipmapped: bool,
    caps_mipmap_support: bool,
    dims: ISize,
) -> bool {
    if !want_mipmapped || !caps_mipmap_support {
        return false;
    }
    let area = (dims.width as i64) * (dims.height as i64);
    area > 1
}

/// Matches `GrImageUtils.cpp` `texture_proxy_view_from_planes`: exact fit when plane dims differ
/// from image dims, approx fit when equal.
#[inline]
pub const fn yuva_plane_use_approx_fit(plane_dims: ISize, image_dims: ISize) -> bool {
    plane_dims.width == image_dims.width && plane_dims.height == image_dims.height
}

/// Matches `GrImageUtils.cpp` `LockTextureProxyView` step-3 GPU YUV conversion eligibility.
#[inline]
pub const fn should_try_gpu_yuv_planes(
    want_mipmapped: bool,
    disable_gpu_yuv_conversion: bool,
) -> bool {
    !want_mipmapped && !disable_gpu_yuv_conversion
}

/// Matches `GrImageUtils.cpp` `MakeFragmentProcessorFromView` sampling resolution.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ImageFpSamplingPlan {
    pub use_aniso_sampler: bool,
    /// If `use_aniso_sampler == false`, effective filter (0=Nearest, 1=Linear) and
    /// mipmap mode (0=None, 1=Nearest, 2=Linear).
    pub filter: u8,
    pub mipmap_mode: u8,
}

pub const fn resolve_image_fp_sampling(
    is_aniso: bool,
    caps_aniso_support: bool,
    view_mipmapped: bool,
    filter: u8,
    mipmap_mode: u8,
) -> ImageFpSamplingPlan {
    if is_aniso {
        if caps_aniso_support {
            ImageFpSamplingPlan {
                use_aniso_sampler: true,
                filter,
                mipmap_mode,
            }
        } else {
            // SkSamplingPriv::AnisoFallback(view_mipmapped) -> Linear filter + (Linear if mipped else None)
            ImageFpSamplingPlan {
                use_aniso_sampler: false,
                filter: 1,
                mipmap_mode: if view_mipmapped { 2 } else { 0 },
            }
        }
    } else if !view_mipmapped {
        ImageFpSamplingPlan {
            use_aniso_sampler: false,
            filter,
            mipmap_mode: 0,
        }
    } else {
        ImageFpSamplingPlan {
            use_aniso_sampler: false,
            filter,
            mipmap_mode,
        }
    }
}

/// Decision for `SkImage_Ganesh::ProxyChooser::chooseProxy`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ProxyChooserDecision {
    UseStable = 0,
    UseVolatile = 1,
    DiscardVolatileAndUseStable = 2,
}

/// Matches `SkImage_Ganesh::ProxyChooser::chooseProxy`.
#[inline]
pub const fn choose_ganesh_image_proxy(
    has_volatile: bool,
    is_direct_context: bool,
    volatile_target_count: i32,
    current_task_target_count: i32,
    has_target_proxy: bool,
    target_unique_id: u32,
    volatile_unique_id: u32,
) -> ProxyChooserDecision {
    if !has_volatile {
        return ProxyChooserDecision::UseStable;
    }
    if is_direct_context && volatile_target_count == current_task_target_count {
        if !has_target_proxy || target_unique_id != volatile_unique_id {
            return ProxyChooserDecision::UseVolatile;
        }
    }
    ProxyChooserDecision::DiscardVolatileAndUseStable
}

/// Matches `SkImage_GaneshBase::ValidateCompressedBackendTexture`.
#[inline]
pub const fn validate_compressed_backend_texture(
    tex_valid: bool,
    width: i32,
    height: i32,
    max_texture_size: i32,
    alpha_type: i32,
    format_valid: bool,
    format_is_compressed: bool,
) -> bool {
    tex_valid
        && width > 0
        && height > 0
        && width <= max_texture_size
        && height <= max_texture_size
        && alpha_type != crate::surface_context::ALPHA_TYPE_UNKNOWN
        && format_valid
        && format_is_compressed
}

/// Matches `SkImage_GaneshBase::makeColorTypeAndColorSpace` short-circuit check.
#[inline]
pub const fn can_short_circuit_color_conversion(
    cur_color_type: i32,
    target_color_type: i32,
    color_spaces_equal: bool,
    is_alpha_only: bool,
) -> bool {
    cur_color_type == target_color_type && (color_spaces_equal || is_alpha_only)
}

/// Matches `SkImage_GaneshBase::MakePromiseImageLazyProxy` parameter validation.
#[inline]
pub const fn validate_promise_lazy_proxy_params(
    has_fulfill_proc: bool,
    mipmapped: bool,
    texture_has_restricted_sampling: bool,
) -> bool {
    has_fulfill_proc && !(mipmapped && texture_has_restricted_sampling)
}

/// Computes downscaled dimensions when `limitToMaxTextureSize` is true and `max(w, h) > max_tex_size`.
/// Matches `SkImages::CrossContextTextureFromPixmap` and `SkImages::TextureFromYUVAPixmaps`.
/// Returns `None` if no resize is needed.
pub fn compute_clamped_texture_dimensions(dims: ISize, max_texture_size: i32) -> Option<ISize> {
    let max_dim = dims.width.max(dims.height);
    if max_dim > max_texture_size && max_texture_size > 0 {
        let scale = (max_texture_size as f32) / (max_dim as f32);
        let new_w = (((dims.width as f32) * scale) as i32).min(max_texture_size);
        let new_h = (((dims.height as f32) * scale) as i32).min(max_texture_size);
        Some(ISize {
            width: new_w,
            height: new_h,
        })
    } else {
        None
    }
}

/// Matches `SkImage_GaneshYUVA::setupMipmapsForPlanes` per-plane mipmap copy check.
#[inline]
pub const fn yuva_plane_needs_mip_copy(plane_mipmapped: bool, width: i32, height: i32) -> bool {
    !plane_mipmapped && (width > 1 || height > 1)
}

/// Matches `SkImage_GaneshYUVA::flattenToView` filter selection (`subset ? Linear : Nearest`).
#[inline]
pub const fn yuva_flatten_use_linear_filter(has_subset: bool) -> bool {
    has_subset
}

/// Matches `SkSpecialImages::MakeFromTextureImage` YUVA subset flatten check.
#[inline]
pub fn special_image_should_flatten_yuva(
    is_ganesh_yuva: bool,
    subset: IRect,
    image_bounds: IRect,
) -> bool {
    is_ganesh_yuva && !irect_contains(subset, image_bounds)
}

/// Matches `SkImages::PinnableRasterFromBitmap` validation.
#[inline]
pub const fn validate_pinnable_bitmap(
    info_valid: bool,
    row_bytes: usize,
    min_row_bytes: usize,
) -> bool {
    info_valid && row_bytes >= min_row_bytes
}

/// Matches `SkImages::MakeBackendTextureFromImage` uniqueness / copy requirement check.
#[inline]
pub const fn image_needs_copy_to_steal_backend_texture(
    image_unique: bool,
    texture_unique: bool,
    refs_wrapped_objects: bool,
) -> bool {
    !image_unique || !texture_unique || refs_wrapped_objects
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_borrow_and_proxy_chooser() {
        assert_eq!(
            check_backend_texture_borrow(false, false),
            BorrowContextResult::NewBorrow
        );
        assert_eq!(
            check_backend_texture_borrow(true, true),
            BorrowContextResult::ReuseSameContext
        );
        assert_eq!(
            check_backend_texture_borrow(true, false),
            BorrowContextResult::ConflictDifferentContext
        );

        assert_eq!(
            choose_ganesh_image_proxy(true, true, 5, 5, true, 10, 20),
            ProxyChooserDecision::UseVolatile
        );
        // Drawing volatile proxy into itself -> must discard volatile and use stable!
        assert_eq!(
            choose_ganesh_image_proxy(true, true, 5, 5, true, 20, 20),
            ProxyChooserDecision::DiscardVolatileAndUseStable
        );
        // Recording-only context -> must discard volatile
        assert_eq!(
            choose_ganesh_image_proxy(true, false, 5, 5, false, 0, 20),
            ProxyChooserDecision::DiscardVolatileAndUseStable
        );
    }

    #[test]
    fn test_clamped_texture_dims() {
        assert_eq!(
            compute_clamped_texture_dimensions(ISize { width: 512, height: 256 }, 1024),
            None
        );
        assert_eq!(
            compute_clamped_texture_dimensions(ISize { width: 4096, height: 2048 }, 1024),
            Some(ISize { width: 1024, height: 512 })
        );
    }

    #[test]
    fn test_sampling_resolution() {
        let aniso_fallback = resolve_image_fp_sampling(true, false, true, 0, 0);
        assert!(!aniso_fallback.use_aniso_sampler);
        assert_eq!(aniso_fallback.filter, 1);
        assert_eq!(aniso_fallback.mipmap_mode, 2);

        let no_mips = resolve_image_fp_sampling(false, true, false, 1, 2);
        assert_eq!(no_mips.mipmap_mode, 0);
    }

    #[test]
    fn test_validate_compressed_backend_tex() {
        assert!(validate_compressed_backend_texture(true, 64, 64, 4096, 1, true, true));
        assert!(!validate_compressed_backend_texture(true, 64, 64, 4096, 0, true, true));
        assert!(!validate_compressed_backend_texture(true, 8192, 64, 4096, 1, true, true));
        assert!(!validate_compressed_backend_texture(true, 64, 64, 4096, 1, true, false));
    }
}
