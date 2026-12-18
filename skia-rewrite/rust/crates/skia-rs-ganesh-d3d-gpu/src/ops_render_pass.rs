//! OpsRenderPass state machine, scissor/viewport/clear rect math, blend factor
//! swizzling, stencil ref/clear math, and primitive topology mapping (`GrD3DOpsRenderPass.cpp`).

use crate::d3d_constants::{
    BlendCoeff, GrLoadOp, GrPrimitiveType, GrSurfaceOrigin, D3D_PRIMITIVE_TOPOLOGY_LINELIST,
    D3D_PRIMITIVE_TOPOLOGY_LINESTRIP, D3D_PRIMITIVE_TOPOLOGY_POINTLIST,
    D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    D3D_PRIMITIVE_TOPOLOGY_UNDEFINED,
};

/// Integer rectangle mirroring `SkIRect` (`left, top, right, bottom`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl IRect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn empty() -> Self {
        Self {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        }
    }

    pub const fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    pub const fn width(&self) -> i32 {
        self.right.saturating_sub(self.left)
    }

    pub const fn height(&self) -> i32 {
        self.bottom.saturating_sub(self.top)
    }

    pub const fn intersect(a: Self, b: Self) -> Option<Self> {
        let l = if a.left > b.left { a.left } else { b.left };
        let t = if a.top > b.top { a.top } else { b.top };
        let r = if a.right < b.right { a.right } else { b.right };
        let bt = if a.bottom < b.bottom {
            a.bottom
        } else {
            b.bottom
        };
        if l < r && t < bt {
            Some(Self::new(l, t, r, bt))
        } else {
            None
        }
    }
}

/// Floating-point rectangle mirroring `SkRect`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

/// Mirrors `D3D12_RECT` (LONG left, top, right, bottom).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct D3dRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

/// Mirrors `D3D12_VIEWPORT`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct D3dViewport {
    pub top_left_x: f32,
    pub top_left_y: f32,
    pub width: f32,
    pub height: f32,
    pub min_depth: f32,
    pub max_depth: f32,
}

/// Actions planned by `GrD3DOpsRenderPass::onBegin`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpsBeginPlan {
    pub use_msaa_resource: bool,
    pub clear_color_rtv: bool,
    pub clear_color: [f32; 4],
    pub transition_stencil_depth_write: bool,
    pub clear_stencil_dsv: bool,
}

/// Maps `GrPrimitiveType` to `D3D12_PRIMITIVE_TOPOLOGY` (`set_primitive_topology`).
pub const fn primitive_type_to_d3d_topology(primitive_type: GrPrimitiveType) -> u32 {
    match primitive_type {
        GrPrimitiveType::Triangles => D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST,
        GrPrimitiveType::TriangleStrip => D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
        GrPrimitiveType::Points => D3D_PRIMITIVE_TOPOLOGY_POINTLIST,
        GrPrimitiveType::Lines => D3D_PRIMITIVE_TOPOLOGY_LINELIST,
        GrPrimitiveType::LineStrip => D3D_PRIMITIVE_TOPOLOGY_LINESTRIP,
    }
}

/// Maps raw `GrPrimitiveType` byte to `D3D12_PRIMITIVE_TOPOLOGY`.
pub const fn raw_primitive_type_to_d3d_topology(raw: u8) -> u32 {
    match GrPrimitiveType::from_u8(raw) {
        Some(p) => primitive_type_to_d3d_topology(p),
        None => D3D_PRIMITIVE_TOPOLOGY_UNDEFINED,
    }
}

/// Applies a Skia 16-bit swizzle key (`skgpu::Swizzle::asKey()`) to an RGBA float color.
///
/// Matches `skgpu::Swizzle::applyTo(SkPMColor4f)` where each 4-bit nibble selects:
/// 0='r', 1='g', 2='b', 3='a', 4='0', 5='1'.
pub const fn apply_swizzle_key(swizzle_key: u16, color: [f32; 4]) -> [f32; 4] {
    const fn pick(nibble: u16, c: [f32; 4]) -> f32 {
        match nibble & 0xF {
            0 => c[0],
            1 => c[1],
            2 => c[2],
            3 => c[3],
            4 => 0.0,
            5 => 1.0,
            _ => 0.0,
        }
    }
    [
        pick(swizzle_key, color),
        pick(swizzle_key >> 4, color),
        pick(swizzle_key >> 8, color),
        pick(swizzle_key >> 12, color),
    ]
}

/// Computes the 4-float blend factor passed to `OMSetBlendFactor` (`set_blend_factor`).
pub const fn compute_blend_factor(
    src_coeff: BlendCoeff,
    dst_coeff: BlendCoeff,
    blend_constant: [f32; 4],
    write_swizzle_key: u16,
) -> [f32; 4] {
    if src_coeff.refs_constant() || dst_coeff.refs_constant() {
        apply_swizzle_key(write_swizzle_key, blend_constant)
    } else {
        [0.0, 0.0, 0.0, 0.0]
    }
}

/// Computes the stencil ref to pass to `OMSetStencilRef`, or `None` if stencil is disabled.
pub const fn compute_stencil_ref(
    stencil_disabled: bool,
    two_sided: bool,
    single_sided_ref: u32,
    ccw_face_ref: u32,
) -> Option<u32> {
    if stencil_disabled {
        None
    } else if two_sided {
        Some(ccw_face_ref)
    } else {
        Some(single_sided_ref)
    }
}

/// Computes `D3D12_RECT` from a Skia scissor rect and surface origin (`set_scissor_rects`).
pub const fn compute_d3d_scissor_rect(
    rt_height: i32,
    origin: GrSurfaceOrigin,
    scissor: IRect,
) -> D3dRect {
    let top = match origin {
        GrSurfaceOrigin::TopLeft => scissor.top,
        GrSurfaceOrigin::BottomLeft => rt_height - scissor.bottom,
    };
    let bottom = top + scissor.height();
    D3dRect {
        left: scissor.left,
        top,
        right: scissor.right,
        bottom,
    }
}

/// Computes `D3D12_RECT` for `onSetScissorRect` by intersecting `pipeline_bounds` with `scissor`.
pub const fn compute_combined_scissor_rect(
    rt_height: i32,
    origin: GrSurfaceOrigin,
    pipeline_bounds: IRect,
    scissor: IRect,
) -> D3dRect {
    let combined = match IRect::intersect(pipeline_bounds, scissor) {
        Some(r) => r,
        None => IRect::empty(),
    };
    compute_d3d_scissor_rect(rt_height, origin, combined)
}

/// Computes `D3D12_VIEWPORT` for a render target (`set_viewport`).
pub const fn compute_d3d_viewport(rt_width: i32, rt_height: i32) -> D3dViewport {
    D3dViewport {
        top_left_x: 0.0,
        top_left_y: 0.0,
        width: rt_width as f32,
        height: rt_height as f32,
        min_depth: 0.0,
        max_depth: 1.0,
    }
}

/// Computes `D3D12_RECT` for `onClear` / `onClearStencilClip` (`scissor_to_d3d_clear_rect`).
pub const fn compute_d3d_clear_rect(
    scissor_enabled: bool,
    scissor_rect: IRect,
    surface_width: i32,
    surface_height: i32,
    origin: GrSurfaceOrigin,
) -> D3dRect {
    if !scissor_enabled {
        D3dRect {
            left: 0,
            top: 0,
            right: surface_width,
            bottom: surface_height,
        }
    } else {
        match origin {
            GrSurfaceOrigin::TopLeft => D3dRect {
                left: scissor_rect.left,
                top: scissor_rect.top,
                right: scissor_rect.right,
                bottom: scissor_rect.bottom,
            },
            GrSurfaceOrigin::BottomLeft => D3dRect {
                left: scissor_rect.left,
                top: surface_height - scissor_rect.bottom,
                right: scissor_rect.right,
                bottom: surface_height - scissor_rect.top,
            },
        }
    }
}

/// Computes the 8-bit stencil clear value for `onClearStencilClip`.
pub const fn compute_stencil_clip_clear_value(
    stencil_bit_count: i32,
    inside_stencil_mask: bool,
) -> u8 {
    if inside_stencil_mask && stencil_bit_count > 0 && stencil_bit_count <= 8 {
        1u8 << (stencil_bit_count - 1)
    } else {
        0
    }
}

/// Computes `fCurrentPipelineBounds` in `GrD3DOpsRenderPass::onBindPipeline`.
///
/// Matches:
/// ```cpp
/// SkRect rtRect = SkRect::Make(fBounds);
/// if (rtRect.intersect(drawBounds)) {
///     rtRect.roundOut(&fCurrentPipelineBounds);
/// } else {
///     fCurrentPipelineBounds.setEmpty();
/// }
/// if (!fCurrentPipelineBounds.intersect(dstReadBounds)) {
///     fCurrentPipelineBounds.setEmpty();
/// }
/// ```
pub fn compute_pipeline_bounds(
    pass_bounds: IRect,
    draw_bounds: FRect,
    dst_read_bounds: IRect,
) -> IRect {
    let rt_left = pass_bounds.left as f32;
    let rt_top = pass_bounds.top as f32;
    let rt_right = pass_bounds.right as f32;
    let rt_bottom = pass_bounds.bottom as f32;

    let il = rt_left.max(draw_bounds.left);
    let it = rt_top.max(draw_bounds.top);
    let ir = rt_right.min(draw_bounds.right);
    let ib = rt_bottom.min(draw_bounds.bottom);

    let rounded = if il < ir && it < ib {
        IRect::new(
            il.floor() as i32,
            it.floor() as i32,
            ir.ceil() as i32,
            ib.ceil() as i32,
        )
    } else {
        IRect::empty()
    };

    IRect::intersect(rounded, dst_read_bounds).unwrap_or_else(IRect::empty)
}

/// Plans `GrD3DOpsRenderPass::onBegin`.
pub const fn plan_ops_render_pass_begin(
    rt_num_samples: i32,
    has_stencil_attachment: bool,
    color_load_op: GrLoadOp,
    clear_color: [f32; 4],
    stencil_load_op: GrLoadOp,
) -> OpsBeginPlan {
    OpsBeginPlan {
        use_msaa_resource: rt_num_samples > 1,
        clear_color_rtv: matches!(color_load_op, GrLoadOp::Clear),
        clear_color,
        transition_stencil_depth_write: has_stencil_attachment,
        clear_stencil_dsv: has_stencil_attachment && matches!(stencil_load_op, GrLoadOp::Clear),
    }
}
