//! Safe Rust port of `PathInnerTriangulateOp.cpp`, `PathStencilCoverOp.cpp`,
//! `PathTessellateOp.cpp`, `StrokeTessellateOp.cpp`, and `TessellationPathRenderer.cpp`.

use crate::types::{
    AaType, CanDrawPath, PaintCap, PaintJoin, PathFillType, StencilSupport, StrokeStyle,
    FILL_PATH_FLAG_STENCIL_ONLY, FILL_PATH_FLAG_WIREFRAME, SEGMENT_MASK_LINE,
};
use crate::{matrix_equal, matrix_map_rect, next_log2};
use skia_rs_ganesh_geom::tessellate::{
    CONIC_CURVE_TYPE, CUBIC_CURVE_TYPE, PATCH_ATTRIB_COLOR, PATCH_ATTRIB_NONE,
    PATCH_ATTRIB_STROKE_PARAMS,
};
use skia_rs_geometry::{IRect, Matrix, Rect};
use skia_rs_gpu_shared::tessellation::{
    wangs_formula, MAX_SEGMENTS_PER_CURVE, MAX_SEGMENTS_PER_CURVE_P4, PRECISION,
};
use skia_rs_path::stroke::StrokeRec;

/// Matches `StrokeTessellateOp::shouldUseDynamicStates` constant.
pub const MAX_VERBS_TO_ENABLE_DYNAMIC_STATE: i32 = 50;

/// Matches `TessellationPathRenderer::IsSupported`.
#[inline]
pub const fn tessellation_is_supported(
    avoid_stencil_buffers: bool,
    draw_instanced_support: bool,
    disable_tessellation_path_renderer: bool,
) -> bool {
    !avoid_stencil_buffers && draw_instanced_support && !disable_tessellation_path_renderer
}

/// Matches `TessellationPathRenderer::onGetStencilSupport`.
#[inline]
pub const fn tessellation_stencil_support(
    is_simple_fill: bool,
    inverse_filled: bool,
    known_to_be_convex: bool,
) -> StencilSupport {
    if !is_simple_fill || inverse_filled {
        return StencilSupport::NoSupport;
    }
    if known_to_be_convex {
        StencilSupport::NoRestriction
    } else {
        StencilSupport::StencilOnly
    }
}

/// Result of `ChopPathIfNecessary` in `TessellationPathRenderer.cpp`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum ChopPathAction {
    /// Path does not exceed `kMaxSegmentsPerCurve_p4` (or is lines-only); no chop needed.
    AllowedNoChop = 0,
    /// Path exceeds threshold and viewport is tractable; pre-chop against `viewport`.
    AllowedPreChop = 1,
    /// Viewport itself exceeds `kMaxSegmentsPerCurve`; path cannot be drawn by tessellator.
    Disallowed = 2,
}

/// Full result of `check_chop_path_if_necessary`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ChopPathCheckResult {
    pub action: ChopPathAction,
    pub viewport: Rect,
}

/// Matches `ChopPathIfNecessary` decision and viewport outset in `TessellationPathRenderer.cpp`.
#[allow(clippy::too_many_arguments)]
pub fn check_chop_path_if_necessary(
    view_matrix: &Matrix,
    shape_bounds: Rect,
    is_simple_fill: bool,
    segment_mask: u32,
    clip_conservative_bounds: IRect,
    stroke_is_hairline: bool,
    stroke_join: PaintJoin,
    stroke_miter: f32,
    stroke_cap: PaintCap,
    stroke_inflation_radius: f32,
) -> ChopPathCheckResult {
    let path_dev_bounds = matrix_map_rect(view_matrix, shape_bounds);
    let n4 = wangs_formula::worst_case_cubic_p4(
        PRECISION,
        path_dev_bounds.width(),
        path_dev_bounds.height(),
    );
    if n4 > MAX_SEGMENTS_PER_CURVE_P4 && segment_mask != SEGMENT_MASK_LINE {
        let mut viewport = Rect::from_ltrb(
            clip_conservative_bounds.left as f32,
            clip_conservative_bounds.top as f32,
            clip_conservative_bounds.right as f32,
            clip_conservative_bounds.bottom as f32,
        );
        if !is_simple_fill {
            let inflation_radius = if stroke_is_hairline {
                StrokeRec::compute_inflation_radius(
                    stroke_join.to_path_join(),
                    stroke_miter,
                    stroke_cap.to_path_cap(),
                    1.0_f32,
                )
            } else {
                stroke_inflation_radius * view_matrix.get_max_scale()
            };
            viewport = viewport.make_inset(-inflation_radius, -inflation_radius);
        }
        if wangs_formula::worst_case_cubic(PRECISION, viewport.width(), viewport.height())
            > MAX_SEGMENTS_PER_CURVE
        {
            return ChopPathCheckResult {
                action: ChopPathAction::Disallowed,
                viewport,
            };
        }
        return ChopPathCheckResult {
            action: ChopPathAction::AllowedPreChop,
            viewport,
        };
    }
    ChopPathCheckResult {
        action: ChopPathAction::AllowedNoChop,
        viewport: Rect::EMPTY,
    }
}

/// Matches `TessellationPathRenderer::onCanDrawPath`.
#[allow(clippy::too_many_arguments)]
pub fn tessellation_can_draw_path(
    aa_type: AaType,
    has_path_effect: bool,
    view_matrix: &Matrix,
    stroke_style: StrokeStyle,
    stroke_width: f32,
    stroke_is_hairline: bool,
    stroke_join: PaintJoin,
    stroke_miter: f32,
    stroke_cap: PaintCap,
    stroke_inflation_radius: f32,
    can_use_stencil: bool,
    is_simple_fill: bool,
    inverse_filled: bool,
    known_to_be_convex: bool,
    has_user_stencil_settings: bool,
    shape_bounds: Rect,
    segment_mask: u32,
    clip_conservative_bounds: IRect,
) -> CanDrawPath {
    if matches!(aa_type, AaType::Coverage)
        || has_path_effect
        || view_matrix.has_perspective()
        || matches!(stroke_style, StrokeStyle::StrokeAndFill)
        || !can_use_stencil
    {
        return CanDrawPath::No;
    }
    if !is_simple_fill {
        if inverse_filled {
            return CanDrawPath::No;
        }
        if stroke_width * view_matrix.get_max_scale() > 10000.0_f32 {
            return CanDrawPath::No;
        }
    }
    if has_user_stencil_settings && (!is_simple_fill || !known_to_be_convex || inverse_filled) {
        return CanDrawPath::No;
    }
    let chop = check_chop_path_if_necessary(
        view_matrix,
        shape_bounds,
        is_simple_fill,
        segment_mask,
        clip_conservative_bounds,
        stroke_is_hairline,
        stroke_join,
        stroke_miter,
        stroke_cap,
        stroke_inflation_radius,
    );
    if matches!(chop.action, ChopPathAction::Disallowed) {
        return CanDrawPath::No;
    }
    CanDrawPath::Yes
}

/// Matches `make_non_convex_fill_op` heuristic in `TessellationPathRenderer.cpp`.
/// Returns `true` if `PathInnerTriangulateOp` should be used instead of `PathStencilCoverOp`.
pub fn should_use_inner_triangulate(
    num_verbs: i32,
    is_inverse_fill: bool,
    draw_bounds: Rect,
    clip_bounds: IRect,
) -> bool {
    if num_verbs <= 0 || is_inverse_fill {
        return false;
    }
    let mut clipped_draw_bounds = Rect::from_ltrb(
        clip_bounds.left as f32,
        clip_bounds.top as f32,
        clip_bounds.right as f32,
        clip_bounds.bottom as f32,
    );
    if !clipped_draw_bounds.intersect(draw_bounds) {
        return false;
    }
    let gpu_fragment_work = clipped_draw_bounds.height() * clipped_draw_bounds.width();
    let cpu_tess_work = (num_verbs * next_log2(num_verbs as u32)) as f32;
    const CPU_WEIGHT: f32 = 512.0;
    const MIN_NUM_PIXELS_TO_TRIANGULATE: f32 = 256.0 * 256.0;
    cpu_tess_work * CPU_WEIGHT + MIN_NUM_PIXELS_TO_TRIANGULATE < gpu_fragment_work
}

/// Matches `TessellationPathRenderer::onStencilPath` pre-chop condition.
pub fn stencil_path_needs_prechop(path_dev_bounds: Rect) -> bool {
    let n4 = wangs_formula::worst_case_cubic_p4(
        PRECISION,
        path_dev_bounds.width(),
        path_dev_bounds.height(),
    );
    n4 > MAX_SEGMENTS_PER_CURVE_P4
}

// ============================================================================
// PathInnerTriangulateOp
// ============================================================================

/// Fan pass strategy selected in `PathInnerTriangulateOp::prePreparePrograms`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum InnerFanPassKind {
    None = 0,
    RedbookStencilOnly = 1,
    RedbookStencilAndFill = 2,
    LinearDirectFill = 3,
    NoClipFillOrIncrDecr = 4,
    NoClipFillOrInvert = 5,
    StencilClipFillThenIncrDecr = 6,
    StencilClipFillThenInvert = 7,
}

/// Complete program plan for `PathInnerTriangulateOp::prePreparePrograms`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct InnerTriangulatePlan {
    pub needs_stencil_pipeline: bool,
    pub wireframe_pipeline: bool,
    pub needs_fill_pipeline: bool,
    pub stencil_curves: bool,
    pub fan_pass: InnerFanPassKind,
    pub cover_hulls: bool,
}

/// Computes the exact pass plan for `PathInnerTriangulateOp::prePreparePrograms`.
pub fn plan_inner_triangulate(
    path_flags: u32,
    is_linear: bool,
    has_fan_polys: bool,
    has_stencil_clip: bool,
    fill_type: PathFillType,
) -> InnerTriangulatePlan {
    let force_redbook =
        (path_flags & (FILL_PATH_FLAG_STENCIL_ONLY | FILL_PATH_FLAG_WIREFRAME)) != 0;
    let do_fill = (path_flags & FILL_PATH_FLAG_STENCIL_ONLY) == 0;
    let wireframe_pipeline = (path_flags & FILL_PATH_FLAG_WIREFRAME) != 0;
    let needs_stencil_pipeline = force_redbook || !is_linear;
    let stencil_curves = !is_linear;

    let fan_pass = if !has_fan_polys {
        InnerFanPassKind::None
    } else if force_redbook {
        if do_fill {
            InnerFanPassKind::RedbookStencilAndFill
        } else {
            InnerFanPassKind::RedbookStencilOnly
        }
    } else if is_linear {
        InnerFanPassKind::LinearDirectFill
    } else if !has_stencil_clip {
        if matches!(fill_type, PathFillType::Winding) {
            InnerFanPassKind::NoClipFillOrIncrDecr
        } else {
            InnerFanPassKind::NoClipFillOrInvert
        }
    } else if matches!(fill_type, PathFillType::Winding) {
        InnerFanPassKind::StencilClipFillThenIncrDecr
    } else {
        InnerFanPassKind::StencilClipFillThenInvert
    };

    let cover_hulls = do_fill && !is_linear;

    InnerTriangulatePlan {
        needs_stencil_pipeline,
        wireframe_pipeline,
        needs_fill_pipeline: do_fill,
        stencil_curves,
        fan_pass,
        cover_hulls,
    }
}

/// Generated SkSL functions + vertex body for `HullShader::Impl::emitVertexCode`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HullShaderSksl {
    pub helper_functions: String,
    pub vertex_body: String,
}

/// Generates exact SkSL for `HullShader` in `PathInnerTriangulateOp.cpp`.
pub fn build_hull_shader_sksl(infinity_support: bool, vertex_id_support: bool) -> HullShaderSksl {
    let helper_functions = if infinity_support {
        "bool is_conic_curve() { return isinf(p23.w); }\
         bool is_non_triangular_conic_curve() {\
         return isinf(p23.z) == false;\
         }"
        .to_string()
    } else {
        format!(
            "bool is_conic_curve() {{ return curveType != {}; }}\
             bool is_non_triangular_conic_curve() {{return curveType == {};}}",
            CUBIC_CURVE_TYPE, CONIC_CURVE_TYPE
        )
    };

    let mut body = String::from(
        "float2 p0=p01.xy, p1=p01.zw, p2=p23.xy, p3=p23.zw;\
         if (is_conic_curve()) {\
         float w = p3.x;\
         p3 = p2;\
         if (is_non_triangular_conic_curve()) {\
         float2 p1w = p1 * w;\
         float T = .51;\
         float2 c1 = mix(p0, p1w, T);\
         float2 c2 = mix(p2, p1w, T);\
         float iw = 1 / mix(1, w, T);\
         p2 = c2 * iw;\
         p1 = c1 * iw;\
         }\
         }\
         float2 v1 = p1 - p0;\
         float2 v2 = p2 - p0;\
         float2 v3 = p3 - p0;\
         if (sign(cross_length_2d(v2, v1)) == sign(cross_length_2d(v2, v3))) {\
         float2 tmp = p2;\
         if (sign(cross_length_2d(v1, v2)) != sign(cross_length_2d(v1, v3))) {\
         p2 = p1;\
         p1 = tmp;\
         } else {\
         p2 = p3;\
         p3 = tmp;\
         }\
         }",
    );

    if vertex_id_support {
        body.push_str("int vertexidx = sk_VertexID;vertexidx ^= vertexidx >> 1;");
    }

    body.push_str(
        "float vertexdir = 0;\
         float netdir = 0;\
         float maxdir = 0;\
         float mindir = 0;\
         float2 prev, next;\
         float dir;\
         float2 localcoord;\
         float2 nextcoord;",
    );

    for i in 0..4 {
        let prev_i = (i + 3) % 4;
        let next_i = (i + 1) % 4;
        body.push_str(&format!(
            "prev = p{i} - p{prev_i};\
             next = p{next_i} - p{i};\
             dir = cross_length_2d(prev, next);\
             if (vertexidx == {i}) {{\
             vertexdir = dir;\
             localcoord = p{i};\
             nextcoord = p{next_i};\
             }}\
             netdir += dir;\
             maxdir = max(maxdir, dir);\
             mindir = min(mindir, dir);"
        ));
    }

    body.push_str(
        "if (vertexdir == (netdir > 0 ? mindir : maxdir) && vertexdir != 0) {\
         localcoord = nextcoord;\
         }\
         float2 vertexpos = AFFINE_MATRIX * localcoord + TRANSLATE;",
    );

    HullShaderSksl {
        helper_functions,
        vertex_body: body,
    }
}

// ============================================================================
// PathStencilCoverOp
// ============================================================================

/// Generates exact vertex SkSL for `BoundingBoxShader` in `PathStencilCoverOp.cpp`.
pub fn build_bbox_shader_vertex_sksl(vertex_id_support: bool) -> String {
    let mut s = String::new();
    if vertex_id_support {
        s.push_str("float2 unitCoord = float2(sk_VertexID & 1, sk_VertexID >> 1);");
    }
    s.push_str(
        "float2x2 M_ = inverse(float2x2(matrix2d.xy, matrix2d.zw));\
         float2 bloat = float2(abs(M_[0]) + abs(M_[1])) * .25;\
         float2 localcoord = mix(pathBounds.xy - bloat, pathBounds.zw + bloat, unitCoord);\
         float2 vertexpos = float2x2(matrix2d.xy, matrix2d.zw) * localcoord + translate;",
    );
    s
}

/// Matches `PathStencilCoverOp::prePreparePrograms` decision between dedicated fan + CurveTessellator
/// vs WedgeTessellator.
#[inline]
pub fn stencil_cover_uses_dedicated_fan(total_combined_verb_cnt: i32, bounds: Rect) -> bool {
    total_combined_verb_cnt > 50 && (bounds.height() * bounds.width()) > (256.0 * 256.0)
}

/// Matches `PathStencilCoverOp::onPrepare` `maxTrianglesInFans` with overflow guard.
/// Returns `None` if `maxTrianglesInFans > (i32::MAX >> 2)`.
#[inline]
pub fn stencil_cover_max_fan_triangles(total_combined_verb_cnt: i32) -> Option<i32> {
    let max_tris = (total_combined_verb_cnt - 2).max(0);
    if (i32::MAX >> 2) < max_tris {
        None
    } else {
        Some(max_tris)
    }
}

/// Packs one `BoundingBoxShader` instance (10 floats: `matrix2d(4)`, `translate(2)`, `pathBounds(4)`).
pub fn pack_bbox_instance(
    path_matrix: &Matrix,
    path_bounds: Rect,
    is_inverse_fill: bool,
    rt_bounds: Rect,
) -> [f32; 10] {
    let mat = path_matrix.mat;
    let bounds = if is_inverse_fill {
        if let Some(inv) = path_matrix.invert() {
            matrix_map_rect(&inv, rt_bounds)
        } else {
            path_bounds
        }
    } else {
        path_bounds
    };
    [
        mat[0], // scaleX
        mat[3], // skewY
        mat[1], // skewX
        mat[4], // scaleY
        mat[2], // transX
        mat[5], // transY
        bounds.left,
        bounds.top,
        bounds.right,
        bounds.bottom,
    ]
}

// ============================================================================
// PathTessellateOp
// ============================================================================

/// Result of `PathTessellateOp::onCombineIfPossible` evaluation.
#[repr(C)]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub struct TessCombineResult {
    pub can_merge: bool,
    pub merged_verb_cnt: i32,
    pub merged_patch_attribs: u32,
}

/// Matches `PathTessellateOp::onCombineIfPossible`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_path_tessellate_combine(
    aa_a: AaType,
    aa_b: AaType,
    stencil_eq: bool,
    processors_eq: bool,
    shader_mat_a: &Matrix,
    shader_mat_b: &Matrix,
    verb_cnt_a: i32,
    verb_cnt_b: i32,
    patch_attribs_a: u32,
    patch_attribs_b: u32,
    color_a: [f32; 4],
    color_b: [f32; 4],
) -> TessCombineResult {
    let verb_overflow = (i32::MAX - verb_cnt_a) < verb_cnt_b;
    let can_merge = aa_a == aa_b
        && stencil_eq
        && processors_eq
        && matrix_equal(shader_mat_a, shader_mat_b)
        && !verb_overflow;
    if !can_merge {
        return TessCombineResult {
            can_merge: false,
            merged_verb_cnt: verb_cnt_a,
            merged_patch_attribs: patch_attribs_a,
        };
    }
    let mut merged_attribs = patch_attribs_a | patch_attribs_b;
    if (merged_attribs & PATCH_ATTRIB_COLOR) == 0 && color_a != color_b {
        merged_attribs |= PATCH_ATTRIB_COLOR;
    }
    TessCombineResult {
        can_merge: true,
        merged_verb_cnt: verb_cnt_a + verb_cnt_b,
        merged_patch_attribs: merged_attribs,
    }
}

// ============================================================================
// StrokeTessellateOp
// ============================================================================

/// Computes `StrokeTessellateOp` constructor device bounds.
pub fn compute_stroke_op_bounds(
    path_bounds: Rect,
    view_matrix: &Matrix,
    is_hairline: bool,
    join: PaintJoin,
    miter: f32,
    cap: PaintCap,
    inflation_radius: f32,
) -> Rect {
    let mut dev_bounds = path_bounds;
    if !is_hairline {
        dev_bounds = dev_bounds.make_inset(-inflation_radius, -inflation_radius);
    }
    dev_bounds = matrix_map_rect(view_matrix, dev_bounds);
    if is_hairline {
        let r = StrokeRec::compute_inflation_radius(
            join.to_path_join(),
            miter,
            cap.to_path_cap(),
            1.0_f32,
        );
        dev_bounds = dev_bounds.make_inset(-r, -r);
    }
    dev_bounds
}

/// Matches `StrokeTessellateOp::shouldUseDynamicStates`.
#[inline]
pub const fn should_use_dynamic_states(
    patch_attribs: u32,
    total_combined_verb_cnt: i32,
    needed_dynamic_states: u32,
) -> bool {
    let any_disabled = (!patch_attribs & needed_dynamic_states) != 0;
    !any_disabled || total_combined_verb_cnt <= MAX_VERBS_TO_ENABLE_DYNAMIC_STATE
}

/// Matches `StrokeTessellateOp::onCombineIfPossible`.
#[allow(clippy::too_many_arguments)]
pub fn evaluate_stroke_tessellate_combine(
    needs_stencil_a: bool,
    needs_stencil_b: bool,
    view_mat_a: &Matrix,
    view_mat_b: &Matrix,
    aa_a: AaType,
    aa_b: AaType,
    processors_eq: bool,
    is_hairline_a: bool,
    is_hairline_b: bool,
    strokes_equal: bool,
    verb_cnt_a: i32,
    verb_cnt_b: i32,
    patch_attribs_a: u32,
    patch_attribs_b: u32,
    color_a: [f32; 4],
    color_b: [f32; 4],
) -> TessCombineResult {
    let fail = TessCombineResult {
        can_merge: false,
        merged_verb_cnt: verb_cnt_a,
        merged_patch_attribs: patch_attribs_a,
    };
    let Some(combined_verb_cnt) = verb_cnt_a.checked_add(verb_cnt_b) else {
        return fail;
    };
    if needs_stencil_a
        || needs_stencil_b
        || !matrix_equal(view_mat_a, view_mat_b)
        || aa_a != aa_b
        || !processors_eq
        || is_hairline_a != is_hairline_b
    {
        return fail;
    }

    let mut combined_attribs = patch_attribs_a | patch_attribs_b;
    if (combined_attribs & PATCH_ATTRIB_STROKE_PARAMS) == 0 && !strokes_equal {
        if is_hairline_a {
            return fail;
        }
        combined_attribs |= PATCH_ATTRIB_STROKE_PARAMS;
    }
    if (combined_attribs & PATCH_ATTRIB_COLOR) == 0 && color_a != color_b {
        combined_attribs |= PATCH_ATTRIB_COLOR;
    }

    let dynamic_mask = PATCH_ATTRIB_STROKE_PARAMS | PATCH_ATTRIB_COLOR;
    let needed_dynamic = combined_attribs & dynamic_mask;
    if needed_dynamic != PATCH_ATTRIB_NONE
        && (!should_use_dynamic_states(patch_attribs_a, verb_cnt_a, needed_dynamic)
            || !should_use_dynamic_states(patch_attribs_b, verb_cnt_b, needed_dynamic))
    {
        return fail;
    }

    TessCombineResult {
        can_merge: true,
        merged_verb_cnt: combined_verb_cnt,
        merged_patch_attribs: combined_attribs,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tessellation_support_and_heuristic() {
        assert!(tessellation_is_supported(false, true, false));
        assert!(!tessellation_is_supported(true, true, false));
        assert!(!tessellation_is_supported(false, false, false));

        // Large simple concave path -> inner triangulate
        assert!(should_use_inner_triangulate(
            20,
            false,
            Rect::from_ltrb(0.0, 0.0, 1000.0, 1000.0),
            IRect::from_ltrb(0, 0, 1000, 1000)
        ));
        // Small path -> PathStencilCoverOp
        assert!(!should_use_inner_triangulate(
            20,
            false,
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            IRect::from_ltrb(0, 0, 1000, 1000)
        ));
        // Inverse fill -> PathStencilCoverOp
        assert!(!should_use_inner_triangulate(
            20,
            true,
            Rect::from_ltrb(0.0, 0.0, 1000.0, 1000.0),
            IRect::from_ltrb(0, 0, 1000, 1000)
        ));
    }

    #[test]
    fn test_inner_triangulate_plans() {
        let lin = plan_inner_triangulate(0, true, true, false, PathFillType::Winding);
        assert!(!lin.needs_stencil_pipeline);
        assert_eq!(lin.fan_pass, InnerFanPassKind::LinearDirectFill);
        assert!(!lin.cover_hulls);

        let curved_clip = plan_inner_triangulate(0, false, true, true, PathFillType::EvenOdd);
        assert!(curved_clip.needs_stencil_pipeline);
        assert!(curved_clip.stencil_curves);
        assert_eq!(curved_clip.fan_pass, InnerFanPassKind::StencilClipFillThenInvert);
        assert!(curved_clip.cover_hulls);
    }

    #[test]
    fn test_hull_and_bbox_sksl() {
        let hull = build_hull_shader_sksl(true, true);
        assert!(hull.helper_functions.contains("isinf(p23.w)"));
        assert!(hull.vertex_body.contains("vertexidx ^= vertexidx >> 1;"));
        let bbox = build_bbox_shader_vertex_sksl(false);
        assert!(!bbox.contains("sk_VertexID"));
        assert!(bbox.contains("float2 bloat = float2(abs(M_[0]) + abs(M_[1])) * .25;"));
    }

    #[test]
    fn test_stroke_combine_dynamic_state_threshold() {
        let ok = evaluate_stroke_tessellate_combine(
            false,
            false,
            &Matrix::identity(),
            &Matrix::identity(),
            AaType::Msaa,
            AaType::Msaa,
            true,
            false,
            false,
            false,
            10,
            15,
            PATCH_ATTRIB_NONE,
            PATCH_ATTRIB_NONE,
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
        );
        assert!(ok.can_merge);
        assert_eq!(ok.merged_verb_cnt, 25);
        assert_eq!(
            ok.merged_patch_attribs,
            PATCH_ATTRIB_STROKE_PARAMS | PATCH_ATTRIB_COLOR
        );

        // > 50 verbs prevents enabling new dynamic state
        let too_big = evaluate_stroke_tessellate_combine(
            false,
            false,
            &Matrix::identity(),
            &Matrix::identity(),
            AaType::Msaa,
            AaType::Msaa,
            true,
            false,
            false,
            false,
            51,
            10,
            PATCH_ATTRIB_NONE,
            PATCH_ATTRIB_NONE,
            [1.0; 4],
            [1.0; 4],
        );
        assert!(!too_big.can_merge);
    }
}
