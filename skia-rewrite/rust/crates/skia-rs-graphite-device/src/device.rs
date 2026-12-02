//! Safe Rust port of algorithmic logic from `src/gpu/graphite/Device.cpp`.

use std::collections::HashMap;

use skia_rs_geometry::matrix::ScaleToFit;
use skia_rs_geometry::{Matrix, Rect, V2};
use skia_rs_graphite_geom::intersection_tree::IntersectionTree;
use skia_rs_graphite_geom::rect::GraphiteRect;
use skia_rs_graphite_geom::transform::{Transform, TransformType};

use crate::clip_stack::{
    is_relatively_circular, sk_rect_subtract, DEFAULT_PIXEL_TOLERANCE, EDGE_AA_NONE,
};
use crate::context_utils::DstReadStrategy;
use crate::{grect_area, grect_round, grect_size};

/// Default HybridBoundsManager tuning constants (`Device.cpp`).
pub const DEVICE_GRID_CELL_SIZE: i32 = 16;
pub const DEVICE_MAX_BRUTE_FORCE_N: i32 = 64;
pub const DEVICE_MAX_GRID_SIZE: i32 = 32;

/// Minimum device-space area to warrant a separate non-AA inner fill draw (`64 * 64`).
pub const INNER_FILL_AREA: f32 = (64 * 64) as f32;

/// Small-path atlas count cap per flush (`Device.cpp::kMaxSmallPathAtlasCount`).
pub const MAX_SMALL_PATH_ATLAS_COUNT: i32 = 256;

/// Matches `Renderer::kMaxRenderSteps` (`src/gpu/graphite/Renderer.h`).
pub const RENDERER_MAX_RENDER_STEPS: i32 = 4;

/// Matches `DrawListBase::kMaxRenderSteps` (`src/gpu/graphite/draw/DrawListBase.h`).
pub const DRAW_LIST_MAX_RENDER_STEPS: i32 = 4096;

/// Matches `SkStrokeRec::Style`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StrokeStyleKind {
    Hairline = 0,
    Fill = 1,
    Stroke = 2,
    StrokeAndFill = 3,
}

impl StrokeStyleKind {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Hairline),
            1 => Some(Self::Fill),
            2 => Some(Self::Stroke),
            3 => Some(Self::StrokeAndFill),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::PathRendererStrategy` (`src/gpu/graphite/ContextOptionsPriv.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PathRendererStrategy {
    ComputeAnalyticAA = 0,
    ComputeMSAA16 = 1,
    ComputeMSAA8 = 2,
    RasterAtlas = 3,
    TessellationAndSmallAtlas = 4,
    Tessellation = 5,
    CpuSparseStripsMSAA8 = 6,
}

impl PathRendererStrategy {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::ComputeAnalyticAA),
            1 => Some(Self::ComputeMSAA16),
            2 => Some(Self::ComputeMSAA8),
            3 => Some(Self::RasterAtlas),
            4 => Some(Self::TessellationAndSmallAtlas),
            5 => Some(Self::Tessellation),
            6 => Some(Self::CpuSparseStripsMSAA8),
            _ => None,
        }
    }

    /// Returns true if `Device::Make` requires MSAA sample count > 1 for this strategy.
    #[inline]
    pub const fn requires_msaa_target(self) -> bool {
        matches!(self, Self::TessellationAndSmallAtlas | Self::Tessellation)
    }
}

/// Matches `SkPaint::Join` (`kMiter=0, kRound=1, kBevel=2`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StrokeJoin {
    Miter = 0,
    Round = 1,
    Bevel = 2,
}

/// Matches `SkPaint::Cap` (`kButt=0, kRound=1, kSquare=2`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StrokeCap {
    Butt = 0,
    Round = 1,
    Square = 2,
}

/// Matches `Rect::nearlyEquals` (`skvx::all(abs(vals - other.vals) <= tol)`).
#[inline]
pub fn rect_nearly_equals(a: GraphiteRect, b: GraphiteRect, tol: f32) -> bool {
    (a.vals[0] - b.vals[0]).abs() <= tol
        && (a.vals[1] - b.vals[1]).abs() <= tol
        && (a.vals[2] - b.vals[2]).abs() <= tol
        && (a.vals[3] - b.vals[3]).abs() <= tol
}

/// Exact port of `Device.cpp::snap_rect_to_pixels`.
/// Returns `(snapped_local_rect, adjusted_stroke_width)`.
pub fn snap_rect_to_pixels(
    local_to_device: &Transform,
    rect: GraphiteRect,
    stroke_width: Option<f32>,
) -> (GraphiteRect, Option<f32>) {
    if (local_to_device.typ as u8) > (TransformType::RectStaysRect as u8) {
        return (rect, stroke_width);
    }

    let mut out_stroke_width = stroke_width;
    let snapped_device_rect = match out_stroke_width {
        None => grect_round(local_to_device.map_rect(rect)),
        Some(sw) if sw == 0.0 => {
            let r = local_to_device.map_rect(rect);
            grect_round(r.make_outset(0.5, 0.5)).make_inset(0.5, 0.5)
        }
        Some(sw) => {
            let mut r = grect_round(
                local_to_device.map_rect(rect.make_outset(0.5 * sw, 0.5 * sw)),
            );
            let m = &local_to_device.m;
            let dev_scale_x = m.rc(0, 0).abs().max(m.rc(0, 1).abs());
            let dev_scale_y = m.rc(1, 0).abs().max(m.rc(1, 1).abs());
            let dev_sw_x = (sw * dev_scale_x).round().max(1.0);
            let dev_sw_y = (sw * dev_scale_y).round().max(1.0);

            let new_sw = if dev_sw_x > dev_sw_y {
                dev_sw_x / dev_scale_x
            } else {
                dev_sw_y / dev_scale_y
            };
            out_stroke_width = Some(new_sw);
            r = r.make_inset(0.5 * dev_scale_x * new_sw, 0.5 * dev_scale_y * new_sw);
            r
        }
    };

    let snapped_local = local_to_device.inverse_map_rect(snapped_device_rect);
    let remapped = local_to_device.map_rect(snapped_local);
    // Rect::nearlyEquals default tolerance in Skia is SK_ScalarNearlyZero = 1.0 / (1 << 12)
    const NEARLY_ZERO: f32 = 1.0f32 / 4096.0f32;
    if rect_nearly_equals(snapped_device_rect, remapped, NEARLY_ZERO) {
        (snapped_local, out_stroke_width)
    } else {
        (rect, out_stroke_width)
    }
}

/// Exact port of `Device.cpp::snap_src_and_dst_rect_to_pixels`.
pub fn snap_src_and_dst_rect_to_pixels(
    local_to_device: &Transform,
    src_rect: Rect,
    dst_rect: Rect,
) -> (Rect, Rect) {
    if (local_to_device.typ as u8) > (TransformType::RectStaysRect as u8) {
        return (src_rect, dst_rect);
    }
    let dst_to_src =
        Matrix::rect_to_rect(dst_rect, src_rect, ScaleToFit::Fill).unwrap_or_else(Matrix::identity);
    let (snapped_dst, _) =
        snap_rect_to_pixels(local_to_device, GraphiteRect::from_sk_rect(dst_rect), None);
    let new_dst = snapped_dst.as_sk_rect();
    let new_src = dst_to_src.map_rect_scale_translate(new_dst);
    (new_src, new_dst)
}

/// Exact port of `Device.cpp::get_inner_bounds` for a candidate inner rect (EdgeAAQuad rect,
/// Shape rect, or `SkRRectPriv::InnerBounds(shape.rrect())`).
pub fn compute_inner_fill_bounds(
    candidate_rect: GraphiteRect,
    local_to_device: &Transform,
) -> GraphiteRect {
    let aa_inset = local_to_device.local_aa_radius(candidate_rect);
    let rect = candidate_rect.make_inset(aa_inset, aa_inset);
    let scale_factor = 1.0f32 / aa_inset;
    if scale_factor * grect_area(rect) >= INNER_FILL_AREA {
        rect
    } else {
        GraphiteRect::infinite_inverted()
    }
}

/// Exact port of `Device.cpp::is_pixel_aligned`.
#[inline]
pub fn is_pixel_aligned(r: GraphiteRect, t: &Transform) -> bool {
    if (t.typ as u8) <= (TransformType::RectStaysRect as u8) {
        let dev_rect = t.map_rect(r);
        rect_nearly_equals(dev_rect, grect_round(dev_rect), DEFAULT_PIXEL_TOLERANCE)
    } else {
        false
    }
}

/// Exact port of `Device.cpp::is_simple_shape`.
#[inline]
pub const fn is_simple_shape(
    is_flood_fill: bool,
    is_inverted: bool,
    is_rect: bool,
    is_rrect: bool,
    is_line: bool,
    rrect_all_corners_circular: bool,
    style: StrokeStyleKind,
) -> bool {
    if is_flood_fill {
        true
    } else if !is_inverted && !matches!(style, StrokeStyleKind::StrokeAndFill) {
        if is_rrect && matches!(style, StrokeStyleKind::Stroke) {
            rrect_all_corners_circular
        } else {
            is_rrect || is_rect || is_line
        }
    } else {
        false
    }
}

/// Exact port of the `drawArc` oval fast-path condition (`Device::drawArc`).
#[inline]
pub fn is_arc_oval_fast_path(
    has_path_effect: bool,
    sweep_angle: f32,
    is_fill_style: bool,
    is_stroke_style: bool,
    cap: StrokeCap,
    is_wedge: bool,
) -> bool {
    !has_path_effect
        && sweep_angle.abs() >= 360.0f32
        && (is_fill_style || (is_stroke_style && cap != StrokeCap::Square && !is_wedge))
}

/// Result of `Device::drawDRRect` simplification analysis.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum DRRectDecision {
    /// Draw a single filled rect (`outer - inner` was an exact rect subtraction).
    FillRect(Rect),
    /// Draw a stroked rect (`stroke_rect`, `stroke_width`, `join`).
    StrokeRect {
        rect: Rect,
        stroke_width: f32,
        join: StrokeJoin,
    },
    /// Draw a stroked rrect (`stroke_rect`, `corner_radii`, `stroke_width`, `join`).
    StrokeRRect {
        rect: Rect,
        radii: [[f32; 2]; 4],
        stroke_width: f32,
        join: StrokeJoin,
    },
    /// Fall back to `clipRRect(inner, kDifference)` + `draw[R]Rect(outer)`.
    ClipAndDraw,
}

/// Exact port of the `Device::drawDRRect` analysis (`Device.cpp`, lines 1215-1318).
pub fn analyze_drrect(
    outer_rect: Rect,
    outer_is_rect: bool,
    outer_radii: [[f32; 2]; 4],
    inner_rect: Rect,
    inner_is_rect: bool,
    inner_radii: [[f32; 2]; 4],
    local_to_device: &Transform,
) -> DRRectDecision {
    let mut stroke_rect = GraphiteRect::from_sk_rect(outer_rect);
    let inner_grect = GraphiteRect::from_sk_rect(inner_rect);
    let gap = [
        inner_grect.vals[0] - stroke_rect.vals[0],
        inner_grect.vals[1] - stroke_rect.vals[1],
        inner_grect.vals[2] - stroke_rect.vals[2],
        inner_grect.vals[3] - stroke_rect.vals[3],
    ];
    let tolerance = DEFAULT_PIXEL_TOLERANCE * local_to_device.local_aa_radius(stroke_rect);
    let stroke_width = gap[0];

    let uniform_inset = gap
        .iter()
        .all(|&g| g > tolerance && (g - stroke_width).abs() <= tolerance);

    if !uniform_inset {
        if outer_is_rect && inner_is_rect {
            let (exact, diff) = sk_rect_subtract(outer_rect, inner_rect);
            if exact {
                return DRRectDecision::FillRect(diff);
            }
        }
        return DRRectDecision::ClipAndDraw;
    }

    let stroke_radius = 0.5f32 * stroke_width;
    stroke_rect = stroke_rect.make_inset(stroke_radius, stroke_radius);

    let mut valid_corners = 0;
    let mut rect_corners = 0;
    let mut stroke_corners = [[0.0f32; 2]; 4];
    let mut required_join: Option<StrokeJoin> = None;

    for i in 0..4 {
        let orx = outer_radii[i][0];
        let ory = outer_radii[i][1];
        let irx = inner_radii[i][0];
        let iry = inner_radii[i][1];

        let stroke_corner;
        if !is_relatively_circular(orx, ory, tolerance) {
            break;
        } else if orx.abs() <= tolerance {
            if let Some(j) = required_join {
                if j != StrokeJoin::Miter {
                    break;
                }
            }
            required_join = Some(StrokeJoin::Miter);
            stroke_corner = 0.0f32;
            rect_corners += 1;
        } else {
            let sc = orx - stroke_radius;
            if sc < -tolerance {
                break;
            } else if sc <= tolerance {
                if let Some(j) = required_join {
                    if j != StrokeJoin::Round {
                        break;
                    }
                }
                required_join = Some(StrokeJoin::Round);
                stroke_corner = 0.0f32;
                rect_corners += 1;
            } else {
                stroke_corner = sc;
            }
        }

        let expected_inner_radius = (stroke_corner - stroke_radius).max(0.0f32);
        if !is_relatively_circular(irx, expected_inner_radius, tolerance)
            || !is_relatively_circular(iry, expected_inner_radius, tolerance)
        {
            break;
        }

        stroke_corners[i] = [stroke_corner, stroke_corner];
        valid_corners += 1;
    }

    if valid_corners == 4 {
        let join = required_join.unwrap_or(StrokeJoin::Round);
        if rect_corners == 4 {
            DRRectDecision::StrokeRect {
                rect: stroke_rect.as_sk_rect(),
                stroke_width,
                join,
            }
        } else {
            DRRectDecision::StrokeRRect {
                rect: stroke_rect.as_sk_rect(),
                radii: stroke_corners,
                stroke_width,
                join,
            }
        }
    } else {
        DRRectDecision::ClipAndDraw
    }
}

/// Renderer selection outcome matching `Device::chooseRenderer` and `Device::chooseMSAARenderer`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RendererChoice {
    None = 0,
    BitmapText = 1,
    SdfText = 2,
    Vertices = 3,
    Mesh = 4,
    CoverageMask = 5,
    NonAABounds = 6,
    PerEdgeAAQuad = 7,
    AnalyticBlur = 8,
    AnalyticRRectBlur = 9,
    AnalyticRRect = 10,
    CircularArc = 11,
    ComputePathAtlas = 12,
    RasterPathAtlas = 13,
    SparseStripsEndCap = 14,
    TessellatedStrokes = 15,
    ConvexTessellatedWedges = 16,
    StencilTessellatedWedges = 17,
    StrokeAndFillTessellatedWedges = 18,
    StencilTessellatedCurvesAndTris = 19,
    StrokeAndFillTessellatedCurvesAndTris = 20,
}

/// Exact port of `Device::chooseMSAARenderer` (`Device.cpp`, lines 2374-2408).
pub fn choose_msaa_renderer(
    style: StrokeStyleKind,
    is_convex: bool,
    is_inverted: bool,
    is_path: bool,
    path_verb_count: i32,
    draw_bounds: GraphiteRect,
) -> RendererChoice {
    if matches!(style, StrokeStyleKind::Stroke | StrokeStyleKind::Hairline) {
        return RendererChoice::TessellatedStrokes;
    }
    if matches!(style, StrokeStyleKind::Fill) && is_convex && !is_inverted {
        return RendererChoice::ConvexTessellatedWedges;
    }
    let prefer_wedges =
        (is_path && path_verb_count < 50) || grect_area(draw_bounds) <= (256.0f32 * 256.0f32);
    let stroke_and_fill = matches!(style, StrokeStyleKind::StrokeAndFill);
    if prefer_wedges {
        if stroke_and_fill {
            RendererChoice::StrokeAndFillTessellatedWedges
        } else {
            RendererChoice::StencilTessellatedWedges
        }
    } else if stroke_and_fill {
        RendererChoice::StrokeAndFillTessellatedCurvesAndTris
    } else {
        RendererChoice::StencilTessellatedCurvesAndTris
    }
}

/// Checks if a circular arc shape can use the `CircularArc` renderer (`Device::chooseRenderer`).
pub fn can_use_circular_arc_renderer(
    sweep_angle: f32,
    oval_w: f32,
    oval_h: f32,
    is_wedge: bool,
    local_to_device: &Transform,
    draw_bounds: GraphiteRect,
    style: StrokeStyleKind,
    cap: StrokeCap,
) -> bool {
    if sweep_angle.abs() >= 360.0f32
        || (local_to_device.typ as u8) > (TransformType::Affine as u8)
    {
        return false;
    }
    let tol = DEFAULT_PIXEL_TOLERANCE * local_to_device.local_aa_radius(draw_bounds);
    if !is_relatively_circular(oval_w, oval_h, tol) {
        return false;
    }
    let (min_scale, max_scale) = local_to_device.scale_factors(V2 { x: 0.0, y: 0.0 });
    const NEARLY_ZERO: f32 = 1.0f32 / 4096.0f32;
    if (max_scale - min_scale).abs() > NEARLY_ZERO {
        return false;
    }
    match style {
        StrokeStyleKind::StrokeAndFill => false,
        StrokeStyleKind::Fill => true,
        StrokeStyleKind::Stroke | StrokeStyleKind::Hairline => {
            !is_wedge && cap != StrokeCap::Square
        }
    }
}

/// Selects between EdgeAAQuad's two renderers (`NonAABounds` vs `PerEdgeAAQuad`).
#[inline]
pub fn choose_edge_aa_quad_renderer(
    is_rect: bool,
    edge_flags: u8,
    quad_bounds: GraphiteRect,
    local_to_device: &Transform,
) -> RendererChoice {
    if is_rect && (edge_flags == EDGE_AA_NONE || is_pixel_aligned(quad_bounds, local_to_device)) {
        RendererChoice::NonAABounds
    } else {
        RendererChoice::PerEdgeAAQuad
    }
}

/// Selects path strategy renderer vs atlas (`Device::chooseRenderer` strategy switch).
pub fn choose_path_strategy_renderer(
    strategy: PathRendererStrategy,
    compute_atlas_suitable: bool,
    atlased_path_count: i32,
    min_path_size_for_msaa: f32,
    draw_bounds: GraphiteRect,
    sparse_strips_enabled: bool,
    style: StrokeStyleKind,
    is_convex: bool,
    is_inverted: bool,
    is_path: bool,
    path_verb_count: i32,
) -> RendererChoice {
    match strategy {
        PathRendererStrategy::ComputeAnalyticAA
        | PathRendererStrategy::ComputeMSAA16
        | PathRendererStrategy::ComputeMSAA8 => {
            if compute_atlas_suitable {
                return RendererChoice::ComputePathAtlas;
            }
        }
        PathRendererStrategy::TessellationAndSmallAtlas => {
            let sz = grect_size(draw_bounds);
            if atlased_path_count < MAX_SMALL_PATH_ATLAS_COUNT
                && sz[0] <= min_path_size_for_msaa
                && sz[1] <= min_path_size_for_msaa
            {
                return RendererChoice::RasterPathAtlas;
            }
        }
        PathRendererStrategy::RasterAtlas => {
            return RendererChoice::RasterPathAtlas;
        }
        PathRendererStrategy::Tessellation => {}
        PathRendererStrategy::CpuSparseStripsMSAA8 => {
            if sparse_strips_enabled && matches!(style, StrokeStyleKind::Fill) {
                return RendererChoice::SparseStripsEndCap;
            }
        }
    }

    choose_msaa_renderer(
        style,
        is_convex,
        is_inverted,
        is_path,
        path_verb_count,
        draw_bounds,
    )
}

/// Exact port of `Device::needsFlushBeforeDraw` (`Device.cpp`, lines 2499-2516).
#[inline]
pub const fn needs_flush_before_draw(
    pending_render_steps: i32,
    num_new_render_steps: i32,
    clip_elements_to_record: i32,
    dst_read_strategy: DstReadStrategy,
) -> bool {
    let total_new = num_new_render_steps + clip_elements_to_record * RENDERER_MAX_RENDER_STEPS;
    (DRAW_LIST_MAX_RENDER_STEPS - pending_render_steps) < total_new
        || matches!(dst_read_strategy, DstReadStrategy::TextureCopy)
}

/// Checks if a single draw + all its effective clips exceeds `DrawList::kMaxRenderSteps`.
#[inline]
pub const fn exceeds_single_pass_render_steps(
    num_new_render_steps: i32,
    effective_clip_count: i32,
) -> bool {
    num_new_render_steps + effective_clip_count * RENDERER_MAX_RENDER_STEPS
        > DRAW_LIST_MAX_RENDER_STEPS
}

/// Exact port of `drawEdgeAAImageSet` decal clamping (`Device.cpp`, lines 1460-1472).
/// Returns `(clamped_src, clamped_dst, local_matrix)` where `clamped_dst` is empty if disjoint.
pub fn clamp_image_set_src_dst(
    image_bounds: Rect,
    src_rect: Rect,
    dst_rect: Rect,
) -> (Rect, Rect, Matrix) {
    let mut dst_to_draw = dst_rect;
    let mut subset = src_rect;
    let local_matrix =
        Matrix::rect_to_rect(subset, dst_to_draw, ScaleToFit::Fill).unwrap_or_else(Matrix::identity);
    if !image_bounds.contains_rect(subset) {
        let inter = Rect::from_ltrb(
            subset.left.max(image_bounds.left),
            subset.top.max(image_bounds.top),
            subset.right.min(image_bounds.right),
            subset.bottom.min(image_bounds.bottom),
        );
        if !inter.is_empty() {
            subset = inter;
            dst_to_draw = local_matrix.map_rect_scale_translate(subset);
        } else {
            dst_to_draw = Rect::make_empty();
        }
    }
    (subset, dst_to_draw, local_matrix)
}

/// Pure-Rust port of `Device::IntersectionTreeSet` (`Device.cpp`, lines 377-420).
#[derive(Default)]
pub struct SafeIntersectionTreeSet {
    trees: HashMap<u16, Vec<IntersectionTree>>,
}

impl SafeIntersectionTreeSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds `rect` under `draw_order` and returns the smallest 0-based `DisjointStencilIndex`.
    pub fn add(&mut self, draw_order: u16, rect: GraphiteRect) -> u16 {
        let list = self.trees.entry(draw_order).or_default();
        let mut stencil: u16 = 0; // DisjointStencilIndex::First() == 0
        for tree in list.iter_mut() {
            if tree.add(rect) {
                return stencil;
            }
            stencil = stencil.wrapping_add(1);
        }
        let mut new_tree = IntersectionTree::new();
        let added = new_tree.add(rect);
        debug_assert!(added);
        list.push(new_tree);
        stencil
    }

    pub fn reset(&mut self) {
        self.trees.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_geometry::M44;

    #[test]
    fn snap_rect_fill_hairline_and_stroke() {
        let id = Transform::identity();
        let (fill, sw) = snap_rect_to_pixels(&id, GraphiteRect::new(10.3, 20.7, 50.2, 60.8), None);
        assert_eq!(sw, None);
        assert_eq!(fill.ltrb(), [10.0, 21.0, 50.0, 61.0]);

        // Hairline snaps outset(0.5)->round->inset(0.5)
        let (hair, hsw) =
            snap_rect_to_pixels(&id, GraphiteRect::new(10.2, 20.2, 50.2, 60.2), Some(0.0));
        assert_eq!(hsw, Some(0.0));
        assert_eq!(hair.ltrb(), [10.5, 20.5, 50.5, 60.5]);

        // Non-uniform scale stroke width
        let mut m = M44::identity();
        m.pre_scale_xy(2.0, 1.0);
        let scaled = Transform::from_m44(m);
        let (_, new_sw) =
            snap_rect_to_pixels(&scaled, GraphiteRect::new(0.0, 0.0, 10.0, 10.0), Some(1.2));
        assert_eq!(new_sw, Some(1.0)); // round(1.2*2)=2, 2/2 = 1.0
    }

    #[test]
    fn drrect_analysis_cases() {
        let id = Transform::identity();
        // Uniform stroke rect: outer [0,0,100,100], inner [10,10,90,90] -> stroke width 10, miter
        let dec = analyze_drrect(
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            true,
            [[0.0; 2]; 4],
            Rect::from_ltrb(10.0, 10.0, 90.0, 90.0),
            true,
            [[0.0; 2]; 4],
            &id,
        );
        assert_eq!(
            dec,
            DRRectDecision::StrokeRect {
                rect: Rect::from_ltrb(5.0, 5.0, 95.0, 95.0),
                stroke_width: 10.0,
                join: StrokeJoin::Miter,
            }
        );

        // Non-uniform rect subtraction: outer [0,0,100,100], inner [0,0,40,100] -> FillRect [40,0,100,100]
        let sub = analyze_drrect(
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            true,
            [[0.0; 2]; 4],
            Rect::from_ltrb(0.0, 0.0, 40.0, 100.0),
            true,
            [[0.0; 2]; 4],
            &id,
        );
        assert_eq!(sub, DRRectDecision::FillRect(Rect::from_ltrb(40.0, 0.0, 100.0, 100.0)));
    }

    #[test]
    fn renderer_and_flush_decisions() {
        let id = Transform::identity();
        assert_eq!(
            choose_edge_aa_quad_renderer(true, 15, GraphiteRect::new(0.0, 0.0, 10.0, 10.0), &id),
            RendererChoice::NonAABounds
        );
        assert_eq!(
            choose_edge_aa_quad_renderer(true, 15, GraphiteRect::new(0.5, 0.0, 10.0, 10.0), &id),
            RendererChoice::PerEdgeAAQuad
        );

        assert_eq!(
            choose_msaa_renderer(
                StrokeStyleKind::Fill,
                true,
                false,
                true,
                10,
                GraphiteRect::wh(500.0, 500.0)
            ),
            RendererChoice::ConvexTessellatedWedges
        );
        assert_eq!(
            choose_msaa_renderer(
                StrokeStyleKind::Fill,
                false,
                false,
                true,
                100,
                GraphiteRect::wh(500.0, 500.0)
            ),
            RendererChoice::StencilTessellatedCurvesAndTris
        );

        assert!(needs_flush_before_draw(0, 1, 0, DstReadStrategy::TextureCopy));
        assert!(!needs_flush_before_draw(0, 1, 0, DstReadStrategy::NoneRequired));
        assert!(needs_flush_before_draw(
            DRAW_LIST_MAX_RENDER_STEPS - 2,
            3,
            0,
            DstReadStrategy::NoneRequired
        ));
    }

    #[test]
    fn intersection_tree_set_disjoint_and_overlapping() {
        let mut set = SafeIntersectionTreeSet::new();
        let a = set.add(1, GraphiteRect::new(0.0, 0.0, 10.0, 10.0));
        let b = set.add(1, GraphiteRect::new(20.0, 0.0, 30.0, 10.0));
        let c = set.add(1, GraphiteRect::new(5.0, 5.0, 15.0, 15.0));
        assert_eq!(a, 0);
        assert_eq!(b, 0); // disjoint from a -> same stencil set
        assert_eq!(c, 1); // overlaps a -> next stencil set
        set.reset();
        assert_eq!(set.add(1, GraphiteRect::new(5.0, 5.0, 15.0, 15.0)), 0);
    }
}
