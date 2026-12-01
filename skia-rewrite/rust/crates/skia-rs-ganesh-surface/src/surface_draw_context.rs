#![forbid(unsafe_code)]

//! Algorithmic logic ported from `SurfaceDrawContext.cpp`.

use crate::{irect_contains, irect_make_outset, is_pixel_aligned, rect_make_outset};
use skia_rs_geometry::{IPoint, IRect, ISize, Matrix, Point, Rect, SK_SCALAR_NEARLY_ZERO};

/// Matches `GrAAType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AaType {
    None = 0,
    Coverage = 1,
    Msaa = 2,
}

/// Large draw threshold used by `SurfaceDrawContext::attemptQuadOptimization`.
pub const LARGE_DRAW_LIMIT: f32 = 15000.0;

/// Minimum dimensions for converting a pixel-aligned quad draw into a scissored native clear.
pub const SCISSOR_CLEAR_MIN_DIM: f32 = 256.0;

/// Matches `SurfaceDrawContext.cpp` `op_bounds`.
pub fn compute_op_bounds(bounds: Rect, has_zero_area: bool, has_aa_bloat: bool) -> Rect {
    let mut out = bounds;
    if has_zero_area {
        if has_aa_bloat {
            out = rect_make_outset(out, 0.5, 0.5);
        } else {
            let before = out;
            let rounded = out.round_out();
            out = Rect {
                left: rounded.left as f32,
                top: rounded.top as f32,
                right: rounded.right as f32,
                bottom: rounded.bottom as f32,
            };
            if out.left == before.left {
                out.left -= 1.0;
            }
            if out.top == before.top {
                out.top -= 1.0;
            }
            if out.right == before.right {
                out.right += 1.0;
            }
            if out.bottom == before.bottom {
                out.bottom += 1.0;
            }
        }
    }
    out
}

/// Returns `true` if `draw_bounds` exceeds `LARGE_DRAW_LIMIT` and should be conservatively cropped
/// to the render target rect for numerical stability.
#[inline]
pub fn quad_needs_conservative_crop(draw_bounds: Rect) -> bool {
    draw_bounds.width() > LARGE_DRAW_LIMIT || draw_bounds.height() > LARGE_DRAW_LIMIT
}

/// Decision for converting a cropped axis-aligned constant-color quad into a clear op.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum QuadClearDecision {
    None = 0,
    FullscreenClear = 1,
    ScissorClear = 2,
}

/// Evaluates the clear optimization in `attemptQuadOptimization` after `CropToRect` succeeds.
pub fn evaluate_quad_clear_optimization(
    simple_color: bool,
    is_axis_aligned: bool,
    draw_bounds: Rect,
    rt_rect: Rect,
) -> (QuadClearDecision, IRect) {
    if simple_color && is_axis_aligned {
        if draw_bounds.contains_rect(rt_rect) {
            return (QuadClearDecision::FullscreenClear, IRect::make_empty());
        } else if is_pixel_aligned(draw_bounds)
            && draw_bounds.width() > SCISSOR_CLEAR_MIN_DIM
            && draw_bounds.height() > SCISSOR_CLEAR_MIN_DIM
        {
            let scissor = draw_bounds.round();
            return (QuadClearDecision::ScissorClear, scissor);
        }
    }
    (QuadClearDecision::None, IRect::make_empty())
}

/// Checks if a clipped rect draw collapsed into a hairline (< 1px wide or tall).
#[inline]
pub fn clipped_quad_is_subpixel_hairline(draw_bounds: Rect) -> bool {
    draw_bounds.width() < 1.0 || draw_bounds.height() < 1.0
}

/// Matches `SurfaceDrawContext::drawFilledQuad` AA type selection.
#[inline]
pub fn choose_filled_quad_aa_type(
    has_stencil_settings: bool,
    can_use_dmsaa: bool,
    any_edge_aa: bool,
    default_aa_type: AaType,
) -> AaType {
    if has_stencil_settings {
        if any_edge_aa {
            AaType::Msaa
        } else {
            AaType::None
        }
    } else if can_use_dmsaa && !any_edge_aa {
        AaType::None
    } else {
        default_aa_type
    }
}

/// Matches `SurfaceDrawContext::drawRect` AA type selection for `StrokeRectOp`.
/// `kMiter_Join = 0`, `SK_ScalarSqrt2 = 1.41421356f`.
#[inline]
pub fn choose_stroke_rect_aa_type(
    can_use_dmsaa: bool,
    is_miter_join: bool,
    miter_limit: f32,
    default_aa_type: AaType,
) -> AaType {
    const SQRT2: f32 = std::f32::consts::SQRT_2;
    if can_use_dmsaa && is_miter_join && miter_limit >= SQRT2 {
        AaType::Coverage
    } else {
        default_aa_type
    }
}

/// Matches `SurfaceDrawContext::drawVertices` / `drawMesh` / `drawShapeUsingPathRenderer` AA type.
#[inline]
pub fn choose_dmsaa_or_default_aa_type(can_use_dmsaa: bool, default_aa_type: AaType) -> AaType {
    if can_use_dmsaa {
        AaType::Msaa
    } else {
        default_aa_type
    }
}

/// Matches `SurfaceDrawContext::drawRegion` integer-translation AA dropping optimization.
#[inline]
pub fn can_drop_region_aa(view_matrix: &Matrix) -> bool {
    // Only translation (or identity) and integer tx, ty.
    const K_TRANSLATE_MASK: i32 = 0x01;
    let ty = view_matrix.get_type_cached();
    if (ty & !K_TRANSLATE_MASK) != 0 {
        return false;
    }
    let tx = view_matrix.mat[2];
    let t_y = view_matrix.mat[5];
    tx.is_finite() && t_y.is_finite() && tx == tx.trunc() && t_y == t_y.trunc()
}

/// Matches `SurfaceDrawContext::drawRRect` circular RRect op eligibility check.
#[inline]
pub fn can_use_circular_rrect_op(
    aa_type: AaType,
    can_use_dmsaa: bool,
    reduced_shader_mode: bool,
    is_simple: bool,
    rx: f32,
    ry: f32,
    view_matrix: &Matrix,
) -> bool {
    aa_type == AaType::Coverage
        && !can_use_dmsaa
        && !reduced_shader_mode
        && is_simple
        && rx == ry
        && view_matrix.rect_stays_rect()
        && view_matrix.is_similarity(SK_SCALAR_NEARLY_ZERO)
}

/// Matches `SurfaceDrawContext::drawOval` circle op eligibility check.
#[inline]
pub fn can_use_circle_op(
    aa_type: AaType,
    can_use_dmsaa: bool,
    reduced_shader_mode: bool,
    oval: Rect,
    view_matrix: &Matrix,
) -> bool {
    aa_type == AaType::Coverage
        && !can_use_dmsaa
        && !reduced_shader_mode
        && oval.width() > SK_SCALAR_NEARLY_ZERO
        && oval.width() == oval.height()
        && view_matrix.is_similarity(SK_SCALAR_NEARLY_ZERO)
}

/// Computed geometry for `SurfaceDrawContext::drawStrokedLine`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct StrokedLineGeom {
    pub valid: bool,
    pub use_fill_rrect: bool,
    pub local_matrix: [f32; 9],
    pub corners: [Point; 4],
}

/// Computes endpoints, ortho offset, optional FillRRect localMatrix, and quad corners
/// matching `SurfaceDrawContext::drawStrokedLine`.
pub fn compute_stroked_line_geometry(
    p0_in: Point,
    p1_in: Point,
    stroke_width: f32,
    is_square_cap: bool,
    draw_instanced_support: bool,
    always_antialias: bool,
    reduced_shader_mode: bool,
    aa: bool,
) -> StrokedLineGeom {
    let invalid = StrokedLineGeom {
        valid: false,
        use_fill_rrect: false,
        local_matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
        corners: [Point { x: 0.0, y: 0.0 }; 4],
    };

    let half_width = 0.5 * stroke_width;
    if half_width <= 0.0 {
        return invalid;
    }

    let mut parallel = Point {
        x: p1_in.x - p0_in.x,
        y: p1_in.y - p0_in.y,
    };
    if !parallel.normalize() {
        parallel.x = 1.0f32;
        parallel.y = 0.0f32;
    }
    let px = parallel.x * half_width;
    let py = parallel.y * half_width;

    let ortho_x = py;
    let ortho_y = -px;

    let mut p0 = p0_in;
    let mut p1 = p1_in;
    if is_square_cap {
        p0.x -= px;
        p0.y -= py;
        p1.x += px;
        p1.y += py;
    }

    let use_fill_rrect =
        draw_instanced_support && (always_antialias || (reduced_shader_mode && aa));

    let local_matrix = [
        p1.x - p0.x,
        ortho_x,
        p0.x,
        p1.y - p0.y,
        ortho_y,
        p0.y,
        0.0,
        0.0,
        1.0,
    ];

    let corners = [
        Point {
            x: p0.x - ortho_x,
            y: p0.y - ortho_y,
        },
        Point {
            x: p0.x + ortho_x,
            y: p0.y + ortho_y,
        },
        Point {
            x: p1.x + ortho_x,
            y: p1.y + ortho_y,
        },
        Point {
            x: p1.x - ortho_x,
            y: p1.y - ortho_y,
        },
    ];

    StrokedLineGeom {
        valid: true,
        use_fill_rrect,
        local_matrix,
        corners,
    }
}

/// Computes `devToSrcScale` for `SurfaceDrawContext::drawFastShadow`.
#[inline]
pub fn compute_fast_shadow_dev_to_src_scale(view_matrix: &Matrix) -> f32 {
    if view_matrix.is_scale_translate() {
        1.0 / view_matrix.mat[0].abs()
    } else {
        let sx = view_matrix.mat[0];
        let kx = view_matrix.mat[1];
        1.0 / (sx * sx + kx * kx).sqrt()
    }
}

/// Computed ambient shadow parameters for `SurfaceDrawContext::drawFastShadow`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FastShadowAmbientParams {
    pub outset_rect: Rect,
    pub outset_rad: f32,
    pub dev_space_ambient_blur: f32,
    pub dev_space_inset_width: f32,
}

/// Computes ambient shadow geometry matching `SurfaceDrawContext::drawFastShadow`.
pub fn compute_fast_shadow_ambient(
    rrect_rect: Rect,
    simple_radius: f32,
    dev_to_src_scale: f32,
    dev_space_inset_width_in: f32,
    umbra_recip_alpha: f32,
    transparent: bool,
) -> FastShadowAmbientParams {
    let dev_space_ambient_blur = dev_space_inset_width_in * umbra_recip_alpha;
    let ambient_path_outset = dev_space_inset_width_in * dev_to_src_scale;
    let outset_rect = rect_make_outset(rrect_rect, ambient_path_outset, ambient_path_outset);
    let outset_rad = simple_radius + ambient_path_outset;
    let dev_space_inset_width = if transparent {
        outset_rect.width()
    } else {
        dev_space_inset_width_in
    };
    FastShadowAmbientParams {
        outset_rect,
        outset_rad,
        dev_space_ambient_blur,
        dev_space_inset_width,
    }
}

/// Computed spot shadow inset and outset parameters for `SurfaceDrawContext::drawFastShadow`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FastShadowSpotParams {
    pub inset_width: f32,
    pub outset_rect: Rect,
    pub outset_rad: f32,
    pub blur_radius_for_op: f32,
}

/// Computes spot shadow inset width and penumbra outset matching `SurfaceDrawContext::drawFastShadow`.
pub fn compute_fast_shadow_spot(
    orig_rect: Rect,
    orig_simple_radius: f32,
    is_rect: bool,
    spot_shadow_rect: Rect,
    spot_radius: f32,
    dev_space_spot_blur: f32,
    dev_to_src_scale: f32,
    transparent: bool,
) -> FastShadowSpotParams {
    let blur_outset = dev_space_spot_blur * dev_to_src_scale;
    let mut inset_width = blur_outset;
    if transparent {
        inset_width += spot_shadow_rect.width();
    } else {
        let max_offset = if is_rect {
            let dl = (spot_shadow_rect.left - orig_rect.left).abs();
            let dt = (spot_shadow_rect.top - orig_rect.top).abs();
            let dr = (spot_shadow_rect.right - orig_rect.right).abs();
            let db = (spot_shadow_rect.bottom - orig_rect.bottom).abs();
            dl.max(dt).max(dr.max(db))
        } else {
            let dr = spot_radius - orig_simple_radius;
            let ulx = spot_shadow_rect.left - orig_rect.left + dr;
            let uly = spot_shadow_rect.top - orig_rect.top + dr;
            let lrx = spot_shadow_rect.right - orig_rect.right - dr;
            let lry = spot_shadow_rect.bottom - orig_rect.bottom - dr;
            let ul_sq = ulx * ulx + uly * uly;
            let lr_sq = lrx * lrx + lry * lry;
            ul_sq.max(lr_sq).sqrt() + dr
        };
        inset_width += blur_outset.max(max_offset);
    }

    let outset_rect = rect_make_outset(spot_shadow_rect, blur_outset, blur_outset);
    let outset_rad = spot_radius + blur_outset;
    FastShadowSpotParams {
        inset_width,
        outset_rect,
        outset_rad,
        blur_radius_for_op: 2.0 * dev_space_spot_blur,
    }
}

/// Matches `SurfaceDrawContext::mustRenderClip`.
#[inline]
pub fn must_render_clip(
    last_gen_id: u32,
    last_dev_clip_bounds: IRect,
    last_num_analytic: i32,
    clip_gen_id: u32,
    dev_clip_bounds: IRect,
    num_analytic: i32,
) -> bool {
    last_gen_id != clip_gen_id
        || !irect_contains(last_dev_clip_bounds, dev_clip_bounds)
        || last_num_analytic != num_analytic
}

/// Matches `SurfaceDrawContext::canDiscardPreviousOpsOnFullClear`.
#[inline]
pub const fn can_discard_previous_ops_on_full_clear(
    needs_stencil: bool,
    preserve_ops_testing_only: bool,
) -> bool {
    !preserve_ops_testing_only && !needs_stencil
}

/// Matches `SurfaceDrawContext::addDrawOp` DMSAA promotion & split detection.
#[inline]
pub const fn op_triggers_dmsaa_attachment(
    can_use_dmsaa: bool,
    msaa_resolves_automatically: bool,
    has_texture_proxy: bool,
    op_uses_msaa: bool,
    op_uses_stencil: bool,
    ops_task_uses_msaa: bool,
) -> (bool, bool) {
    let draw_needs_msaa = op_uses_msaa || (can_use_dmsaa && op_uses_stencil);
    let uses_attachment_if_dmsaa =
        can_use_dmsaa && (!msaa_resolves_automatically || !has_texture_proxy);
    let op_triggers = uses_attachment_if_dmsaa && draw_needs_msaa && !ops_task_uses_msaa;
    (draw_needs_msaa, op_triggers)
}

/// Strategy returned for `SurfaceDrawContext::setupDstProxyView`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DstProxyStrategy {
    Fail = 0,
    UseSelfWithBarrier = 1,
    ReplaceTaskAndUseSelfWithBarrier = 2,
    UseSelfAfterDmsaSplit = 3,
    Copy = 4,
}

/// Planned copy parameters for `SurfaceDrawContext::setupDstProxyView`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DstProxyCopyPlan {
    pub copy_rect: IRect,
    pub set_valid_bounds: bool,
    pub dst_offset: IPoint,
    pub exact_fit: bool,
}

/// Decides strategy for `SurfaceDrawContext::setupDstProxyView`.
pub fn decide_dst_proxy_strategy(
    wraps_vk_secondary_cb: bool,
    has_barrier_current: bool,
    can_use_dmsaa: bool,
    ops_task_uses_msaa: bool,
    op_requires_msaa: bool,
    has_barrier_without_msaa: bool,
    has_texture_proxy: bool,
    msaa_resolves_automatically: bool,
    dmsaa_resolve_usable_in_same_rp: bool,
) -> DstProxyStrategy {
    if wraps_vk_secondary_cb {
        return DstProxyStrategy::Fail;
    }
    if has_barrier_current {
        return DstProxyStrategy::UseSelfWithBarrier;
    }
    if can_use_dmsaa && ops_task_uses_msaa && !op_requires_msaa && has_barrier_without_msaa {
        return DstProxyStrategy::ReplaceTaskAndUseSelfWithBarrier;
    }
    if can_use_dmsaa
        && op_requires_msaa
        && has_texture_proxy
        && !msaa_resolves_automatically
        && dmsaa_resolve_usable_in_same_rp
    {
        return DstProxyStrategy::UseSelfAfterDmsaSplit;
    }
    DstProxyStrategy::Copy
}

/// Computes copy rect, offset, and backing fit for the fallback copy path of `setupDstProxyView`.
pub fn plan_dst_proxy_copy(
    backing_dims: ISize,
    op_bounds: Rect,
    must_copy_whole_src: bool,
    rects_must_match: bool,
) -> DstProxyCopyPlan {
    let mut copy_rect = IRect::from_wh(backing_dims.width, backing_dims.height);
    let set_valid_bounds = !must_copy_whole_src;
    if !must_copy_whole_src {
        let conservative = irect_make_outset(op_bounds.round_out(), 1, 1);
        let mut inter = IRect::make_empty();
        if inter.intersect_pair(copy_rect, conservative) {
            copy_rect = inter;
        }
    }
    let (dst_offset, exact_fit) = if rects_must_match {
        (IPoint { x: 0, y: 0 }, true)
    } else {
        (
            IPoint {
                x: copy_rect.left,
                y: copy_rect.top,
            },
            false,
        )
    };
    DstProxyCopyPlan {
        copy_rect,
        set_valid_bounds,
        dst_offset,
        exact_fit,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_op_bounds() {
        let line = Rect {
            left: 10.0,
            top: 20.0,
            right: 10.0,
            bottom: 50.0,
        };
        let aa = compute_op_bounds(line, true, true);
        assert_eq!(aa.left, 9.5);
        assert_eq!(aa.right, 10.5);
        assert_eq!(aa.top, 19.5);
        assert_eq!(aa.bottom, 50.5);

        let non_aa = compute_op_bounds(line, true, false);
        assert_eq!(non_aa.left, 9.0);
        assert_eq!(non_aa.right, 11.0);
        assert_eq!(non_aa.top, 19.0);
        assert_eq!(non_aa.bottom, 51.0);
    }

    #[test]
    fn test_quad_clear_optimization() {
        let rt = Rect {
            left: 0.0,
            top: 0.0,
            right: 512.0,
            bottom: 512.0,
        };
        let (dec, _) = evaluate_quad_clear_optimization(true, true, rt, rt);
        assert_eq!(dec, QuadClearDecision::FullscreenClear);

        let sub = Rect {
            left: 10.0,
            top: 20.0,
            right: 300.0,
            bottom: 300.0,
        };
        let (dec2, scissor) = evaluate_quad_clear_optimization(true, true, sub, rt);
        assert_eq!(dec2, QuadClearDecision::ScissorClear);
        assert_eq!(scissor, IRect::make_ltrb(10, 20, 300, 300));

        let small = Rect {
            left: 10.0,
            top: 20.0,
            right: 100.0,
            bottom: 100.0,
        };
        let (dec3, _) = evaluate_quad_clear_optimization(true, true, small, rt);
        assert_eq!(dec3, QuadClearDecision::None);
    }

    #[test]
    fn test_stroked_line_geometry() {
        let g = compute_stroked_line_geometry(
            Point { x: 0.0, y: 0.0 },
            Point { x: 10.0, y: 0.0 },
            4.0,
            true,
            true,
            false,
            false,
            true,
        );
        assert!(g.valid);
        assert!(!g.use_fill_rrect);
        // Square cap extends [-2, 12], ortho = (0, -2)
        assert_eq!(g.corners[0], Point { x: -2.0, y: 2.0 });
        assert_eq!(g.corners[1], Point { x: -2.0, y: -2.0 });
        assert_eq!(g.corners[2], Point { x: 12.0, y: -2.0 });
        assert_eq!(g.corners[3], Point { x: 12.0, y: 2.0 });

        // Degenerate zero-length line uses (1, 0) fallback
        let deg = compute_stroked_line_geometry(
            Point { x: 5.0, y: 5.0 },
            Point { x: 5.0, y: 5.0 },
            2.0,
            false,
            false,
            false,
            false,
            false,
        );
        assert!(deg.valid);
        assert_eq!(deg.corners[0], Point { x: 5.0, y: 6.0 });
        assert_eq!(deg.corners[1], Point { x: 5.0, y: 4.0 });
    }

    #[test]
    fn test_dst_proxy_copy_plan() {
        let plan = plan_dst_proxy_copy(
            ISize { width: 100, height: 100 },
            Rect {
                left: 10.2,
                top: 20.3,
                right: 30.7,
                bottom: 40.9,
            },
            false,
            false,
        );
        assert!(plan.set_valid_bounds);
        assert!(!plan.exact_fit);
        assert_eq!(plan.copy_rect, IRect::make_ltrb(9, 19, 32, 42));
        assert_eq!(plan.dst_offset, IPoint { x: 9, y: 19 });
    }
}
