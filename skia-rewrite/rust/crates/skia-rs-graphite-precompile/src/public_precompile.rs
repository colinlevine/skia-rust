//! Safe Rust port of `src/gpu/graphite/PublicPrecompile.cpp`.

use crate::types::{depth_stencil_flags, draw_type_flags, Coverage, LoadOp};

/// Properties of a candidate `Renderer` evaluated by `compile(...)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RendererMatchProps {
    pub draw_types: u16,
    pub emits_primitive_color: bool,
    pub coverage: Coverage,
    pub requires_depth: bool,
    pub uses_stencil: bool,
    pub requires_msaa: bool,
}

/// Target pass properties evaluated by `compile(...)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PassMatchProps {
    pub draw_types: u16,
    pub with_primitive_blender: bool,
    pub coverage: Coverage,
    pub ds_has_depth: bool,
    pub ds_has_stencil: bool,
    pub is_single_sampled: bool,
}

/// Exact port of the renderer compatibility predicate inside `PublicPrecompile.cpp::compile`.
#[inline]
pub const fn renderer_matches_pass(r: &RendererMatchProps, p: &PassMatchProps) -> bool {
    if (r.draw_types & p.draw_types) == 0 {
        return false;
    }
    if r.emits_primitive_color != p.with_primitive_blender {
        return false;
    }
    if r.coverage as i32 != p.coverage as i32 {
        return false;
    }
    if r.requires_depth && !p.ds_has_depth {
        return false;
    }
    if r.uses_stencil && !p.ds_has_stencil {
        return false;
    }
    if r.requires_msaa && p.is_single_sampled {
        return false;
    }
    true
}

/// Determine the `UniquePaintParamsID` value used for a `RenderStep` during `compile(...)`.
///
/// Mirrors `s->performsShading() ? uniqueID : UniquePaintParamsID::Invalid()`.
#[inline]
pub const fn step_paint_params_id(
    performs_shading: bool,
    unique_id: u32,
    invalid_id: u32,
) -> u32 {
    if performs_shading {
        unique_id
    } else {
        invalid_id
    }
}

/// Determine how many `LoadOp` variants (`[kClear]` vs `[kClear, kLoad]`) must be precompiled
/// for a given `RenderPassProperties` and `Caps`.
#[inline]
pub const fn compute_load_ops(
    requires_msaa: bool,
    msaa_render_to_single_sampled_support: bool,
    load_op_affects_msaa_pipelines: bool,
) -> ([LoadOp; 2], usize) {
    let ops = [LoadOp::Clear, LoadOp::Load];
    let count = if requires_msaa
        && !msaa_render_to_single_sampled_support
        && load_op_affects_msaa_pipelines
    {
        2
    } else {
        1
    };
    (ops, count)
}

/// High-level precompile sub-pass kinds generated for each `(RenderPassProperties, LoadOp)`
/// in `PublicPrecompile.cpp::Precompile`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PrecompilePassKind {
    /// Standard pass using the caller's `PaintOptions`.
    Standard = 0,
    /// Special case `CoverBoundsRenderStep[InverseCover]` with invalid paint ID.
    InverseCover = 1,
    /// `kBitmapText_Color`: clears shaders, sets primitiveBlendMode = kDstIn.
    BitmapTextColor = 2,
    /// `kBitmapText_LCD | kSDFText_LCD`: Coverage::kLCD.
    LcdText = 3,
    /// `kDrawVertices`: runs with `with_primitive_blender` = true and false.
    DrawVertices = 4,
    /// `kDropShadows` analytic: fresh PaintOptions with `[kSrcOver]`.
    DropShadowsAnalytic = 5,
    /// `kDropShadows` geometric: fresh PaintOptions with `[kSrcOver]`,
    /// `Compose(Blend(kModulate), Gaussian())`, `primitiveBlendMode = kDst`, `skipColorXform = true`.
    DropShadowsGeometric = 6,
}

/// One planned sub-pass inside the `(RenderPassProperties, LoadOp)` loop of `Precompile(...)`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PrecompilePassStep {
    pub kind: PrecompilePassKind,
    pub draw_types: u16,
    pub with_primitive_blender: bool,
    pub coverage: Coverage,
}

/// Maximum number of sub-passes emitted for a single `(RenderPassProperties, LoadOp)`:
/// 2 (Standard kNone + kSingleChannel)
/// + 1 (InverseCover)
/// + 1 (BitmapTextColor)
/// + 1 (LcdText)
/// + 2 (DrawVertices true + false)
/// + 2 (DropShadows analytic + geometric)
/// = 9.
pub const MAX_PRECOMPILE_PASS_STEPS: usize = 9;

/// Build the exact sequence of sub-passes executed inside `Precompile(...)` for a single
/// `(RenderPassProperties, LoadOp)` iteration.
pub fn build_precompile_pass_plan(
    draw_types: u16,
    ds_flags: i32,
) -> ([PrecompilePassStep; MAX_PRECOMPILE_PASS_STEPS], usize) {
    let dummy = PrecompilePassStep {
        kind: PrecompilePassKind::Standard,
        draw_types: 0,
        with_primitive_blender: false,
        coverage: Coverage::None,
    };
    let mut out = [dummy; MAX_PRECOMPILE_PASS_STEPS];
    let mut len = 0usize;

    let standard_mask = !(draw_type_flags::BITMAP_TEXT_COLOR
        | draw_type_flags::BITMAP_TEXT_LCD
        | draw_type_flags::SDF_TEXT_LCD
        | draw_type_flags::DRAW_VERTICES
        | draw_type_flags::DROP_SHADOWS);
    let standard_draw_types = draw_types & standard_mask;

    for cov in [Coverage::None, Coverage::SingleChannel] {
        if standard_draw_types != draw_type_flags::NONE {
            out[len] = PrecompilePassStep {
                kind: PrecompilePassKind::Standard,
                draw_types: standard_draw_types,
                with_primitive_blender: false,
                coverage: cov,
            };
            len += 1;
        }
    }

    if (draw_types & draw_type_flags::NON_SIMPLE_SHAPE) != 0
        && (ds_flags & depth_stencil_flags::STENCIL) != 0
    {
        out[len] = PrecompilePassStep {
            kind: PrecompilePassKind::InverseCover,
            draw_types: draw_type_flags::NON_SIMPLE_SHAPE,
            with_primitive_blender: false,
            coverage: Coverage::None,
        };
        len += 1;
    }

    if (draw_types & draw_type_flags::BITMAP_TEXT_COLOR) != 0 {
        let reduced = draw_types
            & (draw_type_flags::BITMAP_TEXT_COLOR | draw_type_flags::ANALYTIC_CLIP);
        out[len] = PrecompilePassStep {
            kind: PrecompilePassKind::BitmapTextColor,
            draw_types: reduced,
            with_primitive_blender: true,
            coverage: Coverage::None,
        };
        len += 1;
    }

    if (draw_types & (draw_type_flags::BITMAP_TEXT_LCD | draw_type_flags::SDF_TEXT_LCD)) != 0 {
        let reduced = draw_types
            & (draw_type_flags::BITMAP_TEXT_LCD
                | draw_type_flags::SDF_TEXT_LCD
                | draw_type_flags::ANALYTIC_CLIP);
        out[len] = PrecompilePassStep {
            kind: PrecompilePassKind::LcdText,
            draw_types: reduced,
            with_primitive_blender: false,
            coverage: Coverage::Lcd,
        };
        len += 1;
    }

    if (draw_types & draw_type_flags::DRAW_VERTICES) != 0 {
        let reduced =
            draw_types & (draw_type_flags::DRAW_VERTICES | draw_type_flags::ANALYTIC_CLIP);
        for with_prim in [true, false] {
            out[len] = PrecompilePassStep {
                kind: PrecompilePassKind::DrawVertices,
                draw_types: reduced,
                with_primitive_blender: with_prim,
                coverage: Coverage::None,
            };
            len += 1;
        }
    }

    if (draw_types & draw_type_flags::DROP_SHADOWS) != 0 {
        let reduced =
            draw_types & (draw_type_flags::DROP_SHADOWS | draw_type_flags::ANALYTIC_CLIP);
        out[len] = PrecompilePassStep {
            kind: PrecompilePassKind::DropShadowsAnalytic,
            draw_types: reduced,
            with_primitive_blender: false,
            coverage: Coverage::SingleChannel,
        };
        len += 1;
        out[len] = PrecompilePassStep {
            kind: PrecompilePassKind::DropShadowsGeometric,
            draw_types: reduced,
            with_primitive_blender: true,
            coverage: Coverage::None,
        };
        len += 1;
    }

    (out, len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_op_selection() {
        assert_eq!(compute_load_ops(false, false, true).1, 1);
        assert_eq!(compute_load_ops(true, true, true).1, 1);
        assert_eq!(compute_load_ops(true, false, false).1, 1);
        let (ops, count) = compute_load_ops(true, false, true);
        assert_eq!(count, 2);
        assert_eq!(ops, [LoadOp::Clear, LoadOp::Load]);
    }

    #[test]
    fn renderer_matching_checks_all_constraints() {
        let base_r = RendererMatchProps {
            draw_types: draw_type_flags::SIMPLE_SHAPE,
            emits_primitive_color: false,
            coverage: Coverage::SingleChannel,
            requires_depth: true,
            uses_stencil: false,
            requires_msaa: false,
        };
        let base_p = PassMatchProps {
            draw_types: draw_type_flags::ANALYTIC_RRECT,
            with_primitive_blender: false,
            coverage: Coverage::SingleChannel,
            ds_has_depth: true,
            ds_has_stencil: false,
            is_single_sampled: true,
        };
        assert!(renderer_matches_pass(&base_r, &base_p));

        let mut p = base_p;
        p.ds_has_depth = false;
        assert!(!renderer_matches_pass(&base_r, &p));

        let mut r = base_r;
        r.requires_msaa = true;
        assert!(!renderer_matches_pass(&r, &base_p));
        let mut p_msaa = base_p;
        p_msaa.is_single_sampled = false;
        assert!(renderer_matches_pass(&r, &p_msaa));

        let mut r_stencil = base_r;
        r_stencil.uses_stencil = true;
        assert!(!renderer_matches_pass(&r_stencil, &base_p));
    }

    #[test]
    fn pass_plan_emits_all_nine_steps_when_all_flags_set() {
        let all_dt = draw_type_flags::SIMPLE_SHAPE
            | draw_type_flags::NON_SIMPLE_SHAPE
            | draw_type_flags::BITMAP_TEXT_COLOR
            | draw_type_flags::BITMAP_TEXT_LCD
            | draw_type_flags::DRAW_VERTICES
            | draw_type_flags::DROP_SHADOWS
            | draw_type_flags::ANALYTIC_CLIP;
        let (steps, len) = build_precompile_pass_plan(all_dt, depth_stencil_flags::DEPTH_STENCIL);
        assert_eq!(len, 9);
        assert_eq!(steps[0].kind, PrecompilePassKind::Standard);
        assert_eq!(steps[0].coverage, Coverage::None);
        assert_eq!(steps[1].kind, PrecompilePassKind::Standard);
        assert_eq!(steps[1].coverage, Coverage::SingleChannel);
        assert_eq!(steps[2].kind, PrecompilePassKind::InverseCover);
        assert_eq!(steps[3].kind, PrecompilePassKind::BitmapTextColor);
        assert!(steps[3].with_primitive_blender);
        assert_eq!(steps[4].kind, PrecompilePassKind::LcdText);
        assert_eq!(steps[4].coverage, Coverage::Lcd);
        assert_eq!(steps[5].kind, PrecompilePassKind::DrawVertices);
        assert!(steps[5].with_primitive_blender);
        assert_eq!(steps[6].kind, PrecompilePassKind::DrawVertices);
        assert!(!steps[6].with_primitive_blender);
        assert_eq!(steps[7].kind, PrecompilePassKind::DropShadowsAnalytic);
        assert_eq!(steps[8].kind, PrecompilePassKind::DropShadowsGeometric);
    }

    #[test]
    fn pass_plan_omits_standard_when_only_special_draw_type() {
        let (steps, len) =
            build_precompile_pass_plan(draw_type_flags::BITMAP_TEXT_COLOR, depth_stencil_flags::NONE);
        assert_eq!(len, 1);
        assert_eq!(steps[0].kind, PrecompilePassKind::BitmapTextColor);
        assert_eq!(steps[0].draw_types, draw_type_flags::BITMAP_TEXT_COLOR);
    }
}
