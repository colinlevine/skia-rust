//! Safe Rust surface wrapping validation and proxy descriptor planning
//! for `SkSurface_GaneshMtl.mm` (`WrapCAMetalLayer`, `WrapMTKView`).

/// Plan for `SkSurfaces::WrapCAMetalLayer` and `SkSurfaces::WrapMTKView`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MetalSurfaceWrapPlan {
    pub width: i32,
    pub height: i32,
    pub sample_cnt: i32,
    pub requires_manual_msaa_resolve: bool,
    pub wrap_as_render_target_only: bool,
    pub pass_texture_info: bool,
}

/// Computes lazy render target proxy configuration for a `CAMetalLayer` or `MTKView`.
/// Mirrors `SkSurfaces::WrapCAMetalLayer` and `SkSurfaces::WrapMTKView`.
pub const fn plan_wrap_metal_surface(
    drawable_width: f64,
    drawable_height: f64,
    sample_cnt: i32,
    framebuffer_only: bool,
) -> MetalSurfaceWrapPlan {
    MetalSurfaceWrapPlan {
        width: drawable_width as i32,
        height: drawable_height as i32,
        sample_cnt,
        requires_manual_msaa_resolve: sample_cnt > 1,
        wrap_as_render_target_only: framebuffer_only,
        pass_texture_info: !framebuffer_only,
    }
}
