//! Safe Rust port of Ganesh proxy hierarchy, proxy provider, proxy views, and YUVA proxies:
//! - `src/gpu/ganesh/GrSurfaceProxy.cpp`
//! - `src/gpu/ganesh/GrTextureProxy.cpp`
//! - `src/gpu/ganesh/GrTextureProxyCacheAccess.cpp`
//! - `src/gpu/ganesh/GrRenderTargetProxy.cpp`
//! - `src/gpu/ganesh/GrTextureRenderTargetProxy.cpp`
//! - `src/gpu/ganesh/GrSurfaceProxyView.cpp`
//! - `src/gpu/ganesh/GrYUVATextureProxies.cpp`
//! - `src/gpu/ganesh/GrProxyProvider.cpp`

use crate::gpu_resources::MipmapStatus;
use skia_rs_bitmap::mipmap::compute_level_count;
use skia_rs_geometry::{IPoint, IRect, ISize};
use skia_rs_gpu_shared::backing_fit::{get_approx_size, BackingFit};
use skia_rs_gpu_shared::swizzle::Swizzle;

// ============================================================================
// GrSurfaceProxy (`src/gpu/ganesh/GrSurfaceProxy.cpp`)
// ============================================================================

/// Exact port of `is_valid_lazy` in `GrSurfaceProxy.cpp`.
#[inline]
pub const fn is_valid_lazy_proxy_dims(dimensions: ISize, fit: BackingFit) -> bool {
    (dimensions.width < 0 && dimensions.height < 0 && matches!(fit, BackingFit::Approx))
        || (dimensions.width > 0 && dimensions.height > 0)
}

/// Exact port of `is_valid_non_lazy` in `GrSurfaceProxy.cpp`.
#[inline]
pub const fn is_valid_non_lazy_proxy_dims(dimensions: ISize) -> bool {
    dimensions.width > 0 && dimensions.height > 0
}

/// Exact port of `GrSurfaceProxy::backingStoreDimensions()`.
#[inline]
pub const fn proxy_backing_store_dimensions(
    dimensions: ISize,
    fit: BackingFit,
    instantiated_dims: Option<ISize>,
) -> ISize {
    if let Some(d) = instantiated_dims {
        return d;
    }
    match fit {
        BackingFit::Exact => dimensions,
        BackingFit::Approx => get_approx_size(dimensions),
    }
}

/// Exact port of `GrSurfaceProxy::isFunctionallyExact()`.
#[inline]
pub const fn proxy_is_functionally_exact(dimensions: ISize, fit: BackingFit) -> bool {
    if matches!(fit, BackingFit::Exact) {
        return true;
    }
    let approx = get_approx_size(dimensions);
    dimensions.width == approx.width && dimensions.height == approx.height
}

/// Exact port of `GrSurfaceProxy::canSkipResourceAllocator()`.
#[inline]
pub const fn proxy_can_skip_resource_allocator(
    use_allocator: bool,
    is_instantiated: bool,
    target_has_valid_scratch_key: bool,
) -> bool {
    if !use_allocator {
        return true;
    }
    if !is_instantiated {
        return false;
    }
    !target_has_valid_scratch_key
}

/// Copy geometry computed by `GrSurfaceProxy::Copy`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ProxyCopyGeometry {
    pub dst_width: i32,
    pub dst_height: i32,
    pub dst_point: IPoint,
    pub clipped_src_rect: IRect,
}

/// Exact port of `GrSurfaceProxy::Copy` rect clipping & destination point calculation.
#[inline]
pub fn compute_proxy_copy_geometry(
    src_dims: ISize,
    src_rect: IRect,
    rects_must_match: bool,
) -> Option<ProxyCopyGeometry> {
    let (dst_width, dst_height, dst_point) = if rects_must_match {
        (
            src_dims.width,
            src_dims.height,
            IPoint {
                x: src_rect.left,
                y: src_rect.top,
            },
        )
    } else {
        (
            src_rect.width(),
            src_rect.height(),
            IPoint { x: 0, y: 0 },
        )
    };
    let bounds = IRect::from_wh(src_dims.width, src_dims.height);
    let mut clipped = IRect::make_empty();
    if !clipped.intersect_pair(src_rect, bounds) {
        return None;
    }
    Some(ProxyCopyGeometry {
        dst_width,
        dst_height,
        dst_point,
        clipped_src_rect: clipped,
    })
}

/// Exact port of `GrSurfaceProxy::dump()`.
pub fn format_surface_proxy_dump(proxy_id: u32, surface_id: Option<u32>) -> String {
    let surf_val = surface_id.unwrap_or(u32::MAX);
    format!("proxyID: {} - surfaceID: {}", proxy_id, surf_val)
}

/// Exact port of `GrTextureProxy::callbackDesc` / `GrTextureRenderTargetProxy::callbackDesc`
/// dimension & fit calculation.
#[inline]
pub const fn proxy_callback_desc_dims_and_fit(
    is_fully_lazy: bool,
    is_functionally_exact: bool,
    dimensions: ISize,
) -> (ISize, BackingFit) {
    if is_fully_lazy {
        (ISize { width: -1, height: -1 }, BackingFit::Approx)
    } else if is_functionally_exact {
        (dimensions, BackingFit::Exact)
    } else {
        (dimensions, BackingFit::Approx)
    }
}

// ============================================================================
// GrRenderTargetProxy & GrTextureRenderTargetProxy
// ============================================================================

/// Exact port of `GrRenderTargetProxy::maxWindowRectangles`.
#[inline]
pub const fn rt_proxy_max_window_rectangles(gl_rt_fboid_is_0: bool, caps_max: i32) -> i32 {
    if gl_rt_fboid_is_0 {
        0
    } else {
        caps_max
    }
}

/// Exact port of `GrRenderTargetProxy::canUseStencil`.
#[inline]
pub const fn rt_proxy_can_use_stencil(
    avoid_stencil_buffers: bool,
    wraps_vk_secondary_cb: bool,
    is_instantiated: bool,
    is_lazy: bool,
    is_opengl_backend: bool,
    is_texture_proxy: bool,
    target_has_or_can_attempt_stencil: bool,
) -> bool {
    if avoid_stencil_buffers || wraps_vk_secondary_cb {
        return false;
    }
    if !is_instantiated {
        if is_lazy && is_opengl_backend {
            return is_texture_proxy;
        }
        return true;
    }
    target_has_or_can_attempt_stencil
}

/// Exact port of `GrRenderTargetProxy::onUninstantiatedGpuMemorySize` &
/// `GrTextureRenderTargetProxy::onUninstantiatedGpuMemorySize` color samples calculation.
/// Adds +1 sample for the resolve buffer when `num_samples > 1`.
#[inline]
pub const fn rt_proxy_uninstantiated_color_samples(num_samples: i32) -> i32 {
    if num_samples > 1 {
        num_samples + 1
    } else {
        num_samples
    }
}

/// Exact port of `GrTextureRenderTargetProxy::initSurfaceFlags` manual MSAA resolve flag check.
#[inline]
pub const fn trt_proxy_requires_manual_msaa_resolve(
    num_samples: i32,
    msaa_resolves_automatically: bool,
) -> bool {
    num_samples > 1 && !msaa_resolves_automatically
}

// ============================================================================
// GrSurfaceProxyView (`src/gpu/ganesh/GrSurfaceProxyView.cpp`)
// ============================================================================

/// Exact port of `GrSurfaceProxyView::operator==`.
#[inline]
pub const fn proxy_views_equal(
    id1: u32,
    origin1: i32,
    swizzle1: u16,
    id2: u32,
    origin2: i32,
    swizzle2: u16,
) -> bool {
    id1 == id2 && origin1 == origin2 && swizzle1 == swizzle2
}

/// Exact port of `GrSurfaceProxyView::concatSwizzle` / `makeSwizzle`.
#[inline]
pub const fn proxy_view_concat_swizzle(a_key: u16, b_key: u16) -> u16 {
    Swizzle::concat(Swizzle::from_key(a_key), Swizzle::from_key(b_key)).as_key()
}

// ============================================================================
// GrYUVATextureProxies (`src/gpu/ganesh/GrYUVATextureProxies.cpp`)
// ============================================================================

pub const YUVA_MAX_PLANES: usize = 4;
pub const YUVA_CHANNEL_COUNT: usize = 4;

/// Mirror of `SkColorChannel`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ColorChannel {
    R = 0,
    G = 1,
    B = 2,
    A = 3,
}

/// Mirror of `SkYUVAInfo::YUVALocation`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct YuvaLocation {
    pub plane: i32,
    pub channel: i32, // SkColorChannel discriminant
}

/// Exact port of `GrYUVATextureProxies` swizzle remapping loop (lines 117-134 of
/// `GrYUVATextureProxies.cpp`): maps each CPU pixmap YUVA channel through the corresponding
/// plane view's swizzle to obtain the actual GPU texture format channel.
///
/// Returns `true` on success, `false` if any referenced swizzle character is not in `{r, g, b, a}`
/// (e.g. `'0'` or `'1'`).
pub fn remap_yuva_locations_through_swizzles(
    locations: &mut [YuvaLocation; YUVA_CHANNEL_COUNT],
    plane_swizzle_keys: &[u16; YUVA_MAX_PLANES],
) -> bool {
    for loc in locations.iter_mut() {
        if loc.plane >= 0 {
            let plane = loc.plane as usize;
            let chan_idx = loc.channel as usize;
            if plane >= YUVA_MAX_PLANES || chan_idx >= 4 {
                return false;
            }
            let swiz = Swizzle::from_key(plane_swizzle_keys[plane]);
            match swiz.channel_char(chan_idx) {
                b'r' => loc.channel = ColorChannel::R as i32,
                b'g' => loc.channel = ColorChannel::G as i32,
                b'b' => loc.channel = ColorChannel::B as i32,
                b'a' => loc.channel = ColorChannel::A as i32,
                _ => return false,
            }
        }
    }
    true
}

/// Validates YUVA plane views (origin consistency & non-null) and computes aggregate mipmapped flag.
/// Returns `Some(all_mipmapped)` if valid, `None` if invalid.
pub fn validate_yuva_views(
    num_planes: usize,
    present: &[bool; YUVA_MAX_PLANES],
    origins: &[i32; YUVA_MAX_PLANES],
    mipmapped: &[bool; YUVA_MAX_PLANES],
) -> Option<bool> {
    if num_planes == 0 || num_planes > YUVA_MAX_PLANES {
        return None;
    }
    let mut all_mipmapped = true;
    for i in 0..num_planes {
        if !present[i] || origins[i] != origins[0] {
            return None;
        }
        if !mipmapped[i] {
            all_mipmapped = false;
        }
    }
    Some(all_mipmapped)
}

/// Validates YUVA plane proxies (non-null) and computes aggregate mipmapped flag.
pub fn validate_yuva_proxies_mipmapped(
    num_planes: usize,
    present: &[bool; YUVA_MAX_PLANES],
    mipmapped: &[bool; YUVA_MAX_PLANES],
) -> Option<bool> {
    if num_planes == 0 || num_planes > YUVA_MAX_PLANES {
        return None;
    }
    let mut all_mipmapped = true;
    for i in 0..num_planes {
        if !present[i] {
            return None;
        }
        if !mipmapped[i] {
            all_mipmapped = false;
        }
    }
    Some(all_mipmapped)
}

// ============================================================================
// GrProxyProvider (`src/gpu/ganesh/GrProxyProvider.cpp`)
// ============================================================================

/// Exact port of `GrProxyProvider::createProxy` mipmap resolution:
/// If `requested_mipmapped` is true and `SkMipmap::ComputeLevelCount(dims) + 1 == 1`, downgrades
/// to non-mipmapped; otherwise returns `(kYes, kDirty)` or `(kNo, kNotAllocated)`.
#[inline]
pub fn resolve_create_proxy_mipmap(
    dimensions: ISize,
    requested_mipmapped: bool,
) -> (bool, MipmapStatus) {
    let mut mipmapped = requested_mipmapped;
    if mipmapped {
        let mip_count = compute_level_count(dimensions.width, dimensions.height) + 1;
        if mip_count == 1 {
            mipmapped = false;
        }
    }
    let status = if mipmapped {
        MipmapStatus::Dirty
    } else {
        MipmapStatus::NotAllocated
    };
    (mipmapped, status)
}

/// Exact port of `GrProxyProvider::createProxyFromBitmap` mipmapped vs non-mipped decision.
#[inline]
pub fn should_create_mipped_proxy_from_bitmap(dimensions: ISize, requested_mipmapped: bool) -> bool {
    requested_mipmapped && compute_level_count(dimensions.width, dimensions.height) > 0
}

/// Exact port of `GrProxyProvider::CreatePromiseProxy` parameter validation & mipmap status.
#[inline]
pub const fn validate_promise_proxy_params(
    abandoned: bool,
    dimensions: ISize,
    max_texture_size: i32,
    is_texturable: bool,
    mipmapped: bool,
) -> Option<MipmapStatus> {
    if abandoned {
        return None;
    }
    if dimensions.width > max_texture_size || dimensions.height > max_texture_size {
        return None;
    }
    if !is_texturable {
        return None;
    }
    Some(if mipmapped {
        MipmapStatus::Valid
    } else {
        MipmapStatus::NotAllocated
    })
}

/// Exact port of `GrProxyProvider::createLazyProxy` validation.
#[inline]
pub const fn validate_create_lazy_proxy(
    abandoned: bool,
    format_valid: bool,
    backend_matches: bool,
    dimensions: ISize,
    max_texture_size: i32,
) -> bool {
    if abandoned || !format_valid || !backend_matches {
        return false;
    }
    dimensions.width <= max_texture_size && dimensions.height <= max_texture_size
}

/// Exact port of `GrProxyProvider::createLazyRenderTargetProxy` validation.
#[inline]
pub const fn validate_create_lazy_rt_proxy(
    abandoned: bool,
    dimensions: ISize,
    max_render_target_size: i32,
) -> bool {
    if abandoned {
        return false;
    }
    dimensions.width <= max_render_target_size && dimensions.height <= max_render_target_size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_dims_and_copy_geometry() {
        let dims = ISize { width: 100, height: 50 };
        assert_eq!(
            proxy_backing_store_dimensions(dims, BackingFit::Exact, None),
            dims
        );
        assert_eq!(
            proxy_backing_store_dimensions(dims, BackingFit::Approx, None),
            ISize { width: 128, height: 64 }
        );
        assert!(!proxy_is_functionally_exact(dims, BackingFit::Approx));
        assert!(proxy_is_functionally_exact(
            ISize { width: 64, height: 64 },
            BackingFit::Approx
        ));

        let g = compute_proxy_copy_geometry(
            ISize { width: 100, height: 100 },
            IRect { left: 10, top: 20, right: 50, bottom: 80 },
            false,
        )
        .unwrap();
        assert_eq!(g.dst_width, 40);
        assert_eq!(g.dst_height, 60);
        assert_eq!(g.dst_point, IPoint { x: 0, y: 0 });

        let g2 = compute_proxy_copy_geometry(
            ISize { width: 100, height: 100 },
            IRect { left: 10, top: 20, right: 50, bottom: 80 },
            true,
        )
        .unwrap();
        assert_eq!(g2.dst_width, 100);
        assert_eq!(g2.dst_height, 100);
        assert_eq!(g2.dst_point, IPoint { x: 10, y: 20 });
    }

    #[test]
    fn yuva_swizzle_remapping_and_validation() {
        let mut locs = [
            YuvaLocation { plane: 0, channel: ColorChannel::R as i32 },
            YuvaLocation { plane: 1, channel: ColorChannel::R as i32 },
            YuvaLocation { plane: 1, channel: ColorChannel::G as i32 },
            YuvaLocation { plane: -1, channel: 0 },
        ];
        let swizzles = [
            Swizzle::from_bytes(*b"aaaa").as_key(), // 'r' -> 'a'
            Swizzle::from_bytes(*b"bgra").as_key(), // 'r' -> 'b', 'g' -> 'g'
            Swizzle::RGBA().as_key(),
            Swizzle::RGBA().as_key(),
        ];
        assert!(remap_yuva_locations_through_swizzles(&mut locs, &swizzles));
        assert_eq!(locs[0].channel, ColorChannel::A as i32);
        assert_eq!(locs[1].channel, ColorChannel::B as i32);
        assert_eq!(locs[2].channel, ColorChannel::G as i32);

        // Swizzle to '1' must fail!
        let mut bad_locs = [
            YuvaLocation { plane: 0, channel: ColorChannel::A as i32 },
            YuvaLocation { plane: -1, channel: 0 },
            YuvaLocation { plane: -1, channel: 0 },
            YuvaLocation { plane: -1, channel: 0 },
        ];
        let bad_swiz = [Swizzle::RGB1().as_key(); 4];
        assert!(!remap_yuva_locations_through_swizzles(&mut bad_locs, &bad_swiz));

        // Mismatched origins rejected
        assert_eq!(
            validate_yuva_views(2, &[true, true, false, false], &[0, 1, 0, 0], &[true, true, false, false]),
            None
        );
        // Mixed mipmap -> false
        assert_eq!(
            validate_yuva_views(2, &[true, true, false, false], &[0, 0, 0, 0], &[true, false, false, false]),
            Some(false)
        );
    }

    #[test]
    fn proxy_provider_mipmap_and_rt_stencil() {
        // 1x1 texture downgrades mipmapped to false
        assert_eq!(
            resolve_create_proxy_mipmap(ISize { width: 1, height: 1 }, true),
            (false, MipmapStatus::NotAllocated)
        );
        // 16x16 mipmapped -> (true, Dirty)
        assert_eq!(
            resolve_create_proxy_mipmap(ISize { width: 16, height: 16 }, true),
            (true, MipmapStatus::Dirty)
        );
        // RT proxy MSAA sample count adds +1 for resolve buffer
        assert_eq!(rt_proxy_uninstantiated_color_samples(1), 1);
        assert_eq!(rt_proxy_uninstantiated_color_samples(4), 5);
        // Lazy GL non-texture RT proxy conservatively blocks stencil
        assert!(!rt_proxy_can_use_stencil(false, false, false, true, true, false, false));
        assert!(rt_proxy_can_use_stencil(false, false, false, true, true, true, false));
        assert!(rt_proxy_can_use_stencil(false, false, false, true, false, false, false));
    }

    #[test]
    fn proxy_dump_skip_and_view_swizzle() {
        assert_eq!(
            format_surface_proxy_dump(7, Some(42)),
            "proxyID: 7 - surfaceID: 42"
        );
        assert_eq!(
            format_surface_proxy_dump(7, None),
            format!("proxyID: 7 - surfaceID: {}", u32::MAX)
        );
        assert!(proxy_can_skip_resource_allocator(false, false, true));
        assert!(!proxy_can_skip_resource_allocator(true, false, false));
        assert!(proxy_can_skip_resource_allocator(true, true, false));
        assert!(!proxy_can_skip_resource_allocator(true, true, true));

        let bgra = Swizzle::BGRA().as_key();
        let rgba = Swizzle::RGBA().as_key();
        assert_eq!(proxy_view_concat_swizzle(bgra, bgra), rgba);
        assert!(proxy_views_equal(5, 0, bgra, 5, 0, bgra));
        assert!(!proxy_views_equal(5, 0, bgra, 5, 1, bgra));
    }
}
