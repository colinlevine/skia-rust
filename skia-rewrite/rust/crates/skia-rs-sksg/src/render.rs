//! Safe Rust implementation of `sksg::RenderNode`, `RenderContext`,
//! `ScopedRenderContext`, `Draw`, `Group`, and `CustomRenderNode` logic.

use crate::math::{scale_alpha, Matrix3, Point, Rect};

/// `RenderNode` private flag bit stored in `Node::fNodeFlags`.
pub const INVISIBLE_FLAG: u8 = 1 << 0;

/// Returns `true` if `node_flags` represents a visible `RenderNode`.
#[inline]
pub const fn is_visible(node_flags: u8) -> bool {
    (node_flags & INVISIBLE_FLAG) == 0
}

/// Computes the updated `fNodeFlags` and whether invalidation is required
/// for `RenderNode::setVisible(v)`.
#[inline]
pub const fn set_visible_flags(node_flags: u8, visible: bool) -> (u8, bool) {
    if visible == is_visible(node_flags) {
        return (node_flags, false);
    }
    let next = if visible {
        node_flags & !INVISIBLE_FLAG
    } else {
        node_flags | INVISIBLE_FLAG
    };
    (next, true)
}

/// Returns `true` if `RenderNode::render` should invoke `onRender`.
#[inline]
pub fn should_render(node_flags: u8, bounds: Rect) -> bool {
    is_visible(node_flags) && !bounds.is_empty()
}

/// Returns `true` if `RenderNode::nodeAt` should invoke `onNodeAt`.
#[inline]
pub fn should_hit_test(bounds: Rect, p: Point) -> bool {
    bounds.contains(p.x, p.y)
}

/// Matches `RenderNode::RenderContext::requiresIsolation()`.
///
/// Note: `fShader` is never applied on isolation layers.
#[inline]
pub fn requires_isolation(
    opacity: f32,
    has_color_filter: bool,
    has_mask_shader: bool,
    has_blender: bool,
) -> bool {
    scale_alpha(255, opacity) != 255 || has_color_filter || has_mask_shader || has_blender
}

/// Computes the local matrix `lm` used by `LocalShader(shader, base, ctm)`:
///
/// ```text
/// baseCTM * T = ctm  =>  Inv(T) = Inv(ctm) * baseCTM
/// ```
///
/// Matches `SkSGRenderNode.cpp` lines 65–92 bit-for-bit.
pub fn local_shader_matrix(base: Matrix3, ctm: Matrix3) -> Matrix3 {
    if base != ctm {
        if let Some(mut lm) = ctm.invert() {
            lm.pre_concat(base);
            return lm;
        }
    }
    Matrix3::IDENTITY
}

/// Computes the relative transform used by `ScopedRenderContext::modulateMaskShader`:
///
/// ```text
/// maskCTM * T = ctm  =>  T = Inv(maskCTM) * ctm
/// ```
///
/// Returns `None` if `mask_ctm` is not invertible.
pub fn mask_shader_relative_matrix(mask_ctm: Matrix3, ctm: Matrix3) -> Option<Matrix3> {
    mask_ctm
        .invert()
        .map(|inv_mask| Matrix3::concat(inv_mask, ctm))
}

/// Modulates cumulative opacity for `ScopedRenderContext::modulateOpacity`.
#[inline]
pub fn modulate_opacity(current_opacity: f32, opacity: f32) -> f32 {
    current_opacity * opacity
}

/// Plan returned by [`plan_paint_modulation`] for `RenderContext::modulatePaint`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaintModulationPlan {
    pub new_alpha: u8,
    pub apply_shader: bool,
    pub shader_local_matrix: Matrix3,
    pub apply_mask_shader_blend: bool,
    pub mask_local_matrix: Matrix3,
}

/// Computes all numeric/matrix decisions for `RenderContext::modulatePaint`.
pub fn plan_paint_modulation(
    paint_alpha: u8,
    opacity: f32,
    has_shader: bool,
    shader_ctm: Matrix3,
    has_mask_shader: bool,
    mask_ctm: Matrix3,
    ctm: Matrix3,
    is_layer_paint: bool,
) -> PaintModulationPlan {
    let new_alpha = scale_alpha(paint_alpha, opacity);
    let shader_local_matrix = if has_shader {
        local_shader_matrix(shader_ctm, ctm)
    } else {
        Matrix3::IDENTITY
    };
    let apply_mask_shader_blend = !is_layer_paint && has_mask_shader;
    let mask_local_matrix = if apply_mask_shader_blend {
        local_shader_matrix(mask_ctm, ctm)
    } else {
        Matrix3::IDENTITY
    };
    PaintModulationPlan {
        new_alpha,
        apply_shader: has_shader,
        shader_local_matrix,
        apply_mask_shader_blend,
        mask_local_matrix,
    }
}

/// Plan returned by [`plan_set_isolation`] for `ScopedRenderContext::setIsolation`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IsolationPlan {
    pub do_save_layer: bool,
    pub capture_mask_shader: bool,
    pub mask_local_matrix: Matrix3,
}

/// Computes whether `ScopedRenderContext::setIsolation` creates an isolation layer
/// and how to transform any deferred mask shader.
pub fn plan_set_isolation(
    isolation: bool,
    opacity: f32,
    has_color_filter: bool,
    has_mask_shader: bool,
    has_blender: bool,
    mask_ctm: Matrix3,
    ctm: Matrix3,
) -> IsolationPlan {
    let do_save_layer =
        isolation && requires_isolation(opacity, has_color_filter, has_mask_shader, has_blender);
    if !do_save_layer {
        return IsolationPlan {
            do_save_layer: false,
            capture_mask_shader: false,
            mask_local_matrix: Matrix3::IDENTITY,
        };
    }
    let mask_local_matrix = if has_mask_shader {
        local_shader_matrix(mask_ctm, ctm)
    } else {
        Matrix3::IDENTITY
    };
    IsolationPlan {
        do_save_layer: true,
        capture_mask_shader: has_mask_shader,
        mask_local_matrix,
    }
}

/// Decision for `Draw::onRender` skip-draw check.
///
/// Matches `SkSGDraw.cpp` lines 42–43:
/// `paint.nothingToDraw() || (paint.getStyle() == SkPaint::kStroke_Style && paint.getStrokeWidth() <= 0)`.
#[inline]
pub fn draw_should_skip(nothing_to_draw: bool, is_stroke_style: bool, stroke_width: f32) -> bool {
    nothing_to_draw || (is_stroke_style && stroke_width <= 0.0)
}

/// Group bounds & isolation accumulator matching `Group::onRevalidate`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroupRevalidateState {
    pub bounds: Rect,
    pub requires_isolation: bool,
    pub count: usize,
}

impl Default for GroupRevalidateState {
    fn default() -> Self {
        Self::new()
    }
}

impl GroupRevalidateState {
    #[inline]
    pub const fn new() -> Self {
        Self {
            bounds: Rect::EMPTY,
            requires_isolation: false,
            count: 0,
        }
    }

    /// Accumulates one child's revalidated bounds (exact `SkSGGroup.cpp` lines 94–114).
    pub fn add_child_bounds(&mut self, child_bounds: Rect) {
        if !self.requires_isolation && self.count > 0 && child_bounds.intersects(self.bounds) {
            self.requires_isolation = true;
        }
        self.bounds.join(child_bounds);
        self.count += 1;
    }
}

/// Convenience function computing `Group::onRevalidate` bounds & isolation flag from child bounds.
pub fn revalidate_group_bounds(child_bounds: &[Rect]) -> (Rect, bool) {
    let mut state = GroupRevalidateState::new();
    for &b in child_bounds {
        state.add_child_bounds(b);
    }
    (state.bounds, state.requires_isolation)
}
