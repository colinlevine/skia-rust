//! Safe Rust port of `src/gpu/graphite/draw/DrawContext.cpp`.

use skia_rs_geometry::IRect;

use crate::types::{
    depth_stencil_flags, dst_usage, irect_is_empty, irect_make_empty, BarrierType, DstReadStrategy,
};

/// Mirror of `SkAlphaType` discriminants used by `DrawContext::Make`.
pub const ALPHA_TYPE_UNKNOWN: i32 = 0;
pub const ALPHA_TYPE_OPAQUE: i32 = 1;
pub const ALPHA_TYPE_PREMUL: i32 = 2;
pub const ALPHA_TYPE_UNPREMUL: i32 = 3;

/// Exact port of `DrawContext::Make` validation logic.
#[inline]
pub const fn validate_draw_context_make(
    has_target: bool,
    alpha_type: i32,
    allow_unpremul: bool,
    is_renderable: bool,
    color_type_format_compatible: bool,
) -> bool {
    if !has_target {
        return false;
    }
    if alpha_type == ALPHA_TYPE_UNKNOWN || (alpha_type == ALPHA_TYPE_UNPREMUL && !allow_unpremul) {
        return false;
    }
    if !is_renderable {
        return false;
    }
    color_type_format_compatible
}

/// Exact port of barrier selection in `DrawContext::recordDraw`.
#[inline]
pub const fn compute_barrier_before_draws(
    dst_read_strategy: DstReadStrategy,
    usage: u8,
    supports_hw_advanced_blend: bool,
    advanced_blends_require_barrier: bool,
) -> BarrierType {
    let mut barrier = BarrierType::None;
    if matches!(dst_read_strategy, DstReadStrategy::ReadFromInput)
        && (usage & dst_usage::DST_READ_REQUIRED) != 0
    {
        barrier = BarrierType::ReadDstFromInput;
    }
    if (usage & dst_usage::ADVANCED_BLEND) != 0
        && supports_hw_advanced_blend
        && advanced_blends_require_barrier
    {
        debug_assert!((usage & dst_usage::DST_READ_REQUIRED) == 0);
        barrier = BarrierType::AdvancedNoncoherentBlend;
    }
    barrier
}

/// Planned parameters for `DrawContext::flush` after uploads and compute dispatches.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DrawContextFlushPlan {
    pub should_snap_pass: bool,
    pub ds_flags: u32,
    pub draw_pass_dst_read_strategy: DstReadStrategy,
    pub dst_copy_bounds: IRect,
    pub needs_dst_copy: bool,
}

/// Exact port of `DrawContext::flush` render-pass planning logic.
/// `dst_read_bounds_round_out` is `fPendingDraws->dstReadBounds().makeRoundOut().asSkIRect()`.
pub const fn plan_draw_context_flush(
    modifies_target: bool,
    render_step_count: i32,
    avoid_depth: bool,
    initial_ds_flags: u32,
    draws_read_dst: bool,
    ctx_dst_read_strategy: DstReadStrategy,
    dst_read_bounds_round_out: IRect,
) -> DrawContextFlushPlan {
    if !modifies_target {
        return DrawContextFlushPlan {
            should_snap_pass: false,
            ds_flags: initial_ds_flags,
            draw_pass_dst_read_strategy: DstReadStrategy::NoneRequired,
            dst_copy_bounds: irect_make_empty(),
            needs_dst_copy: false,
        };
    }

    let mut ds_flags = initial_ds_flags;
    if render_step_count > 0 && !avoid_depth {
        ds_flags |= depth_stencil_flags::DEPTH;
    }

    let draw_pass_dst_read_strategy = if draws_read_dst {
        ctx_dst_read_strategy
    } else {
        DstReadStrategy::NoneRequired
    };

    let dst_copy_bounds = if matches!(draw_pass_dst_read_strategy, DstReadStrategy::TextureCopy) {
        dst_read_bounds_round_out
    } else {
        irect_make_empty()
    };

    DrawContextFlushPlan {
        should_snap_pass: true,
        ds_flags,
        draw_pass_dst_read_strategy,
        dst_copy_bounds,
        needs_dst_copy: !irect_is_empty(dst_copy_bounds),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::irect_make_xywh;

    #[test]
    fn draw_context_make_validation() {
        assert!(validate_draw_context_make(
            true,
            ALPHA_TYPE_PREMUL,
            false,
            true,
            true
        ));
        assert!(!validate_draw_context_make(
            false,
            ALPHA_TYPE_PREMUL,
            false,
            true,
            true
        ));
        assert!(!validate_draw_context_make(
            true,
            ALPHA_TYPE_UNKNOWN,
            true,
            true,
            true
        ));
        assert!(!validate_draw_context_make(
            true,
            ALPHA_TYPE_UNPREMUL,
            false,
            true,
            true
        ));
        assert!(validate_draw_context_make(
            true,
            ALPHA_TYPE_UNPREMUL,
            true,
            true,
            true
        ));
        assert!(!validate_draw_context_make(
            true,
            ALPHA_TYPE_OPAQUE,
            false,
            false,
            true
        ));
        assert!(!validate_draw_context_make(
            true,
            ALPHA_TYPE_OPAQUE,
            false,
            true,
            false
        ));
    }

    #[test]
    fn barrier_selection() {
        assert_eq!(
            compute_barrier_before_draws(
                DstReadStrategy::ReadFromInput,
                dst_usage::DST_READ_REQUIRED,
                false,
                false
            ),
            BarrierType::ReadDstFromInput
        );
        assert_eq!(
            compute_barrier_before_draws(
                DstReadStrategy::TextureCopy,
                dst_usage::DST_READ_REQUIRED,
                false,
                false
            ),
            BarrierType::None
        );
        assert_eq!(
            compute_barrier_before_draws(
                DstReadStrategy::TextureCopy,
                dst_usage::ADVANCED_BLEND,
                true,
                true
            ),
            BarrierType::AdvancedNoncoherentBlend
        );
        assert_eq!(
            compute_barrier_before_draws(
                DstReadStrategy::TextureCopy,
                dst_usage::ADVANCED_BLEND,
                true,
                false
            ),
            BarrierType::None
        );
    }

    #[test]
    fn flush_planning() {
        let noop = plan_draw_context_flush(
            false,
            0,
            false,
            0,
            false,
            DstReadStrategy::TextureCopy,
            irect_make_empty(),
        );
        assert!(!noop.should_snap_pass);

        let clear_only = plan_draw_context_flush(
            true,
            0,
            false,
            0,
            false,
            DstReadStrategy::TextureCopy,
            irect_make_empty(),
        );
        assert!(clear_only.should_snap_pass);
        // Clear-only doesn't force depth attachment
        assert_eq!(clear_only.ds_flags, 0);

        let with_copy = plan_draw_context_flush(
            true,
            3,
            false,
            depth_stencil_flags::STENCIL,
            true,
            DstReadStrategy::TextureCopy,
            irect_make_xywh(10, 20, 30, 40),
        );
        assert!(with_copy.should_snap_pass);
        assert_eq!(with_copy.ds_flags, depth_stencil_flags::DEPTH_STENCIL);
        assert_eq!(
            with_copy.draw_pass_dst_read_strategy,
            DstReadStrategy::TextureCopy
        );
        assert!(with_copy.needs_dst_copy);
        assert_eq!(with_copy.dst_copy_bounds, irect_make_xywh(10, 20, 30, 40));
    }
}
