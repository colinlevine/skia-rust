//! Safe Rust port of `src/gpu/graphite/CommandBuffer.cpp`.

use skia_rs_geometry::{IPoint, IRect, ISize};

use crate::types::{
    irect_intersect, irect_is_empty, irect_join, irect_make_empty, irect_make_xywh, irect_offset,
    LoadOp,
};

/// Result of `CommandBuffer::setReplayTranslationAndClip`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ReplayClipResult {
    pub has_intersection: bool,
    pub replay_translation: IPoint,
    pub render_target_bounds: IRect,
}

/// Exact port of `CommandBuffer::setReplayTranslationAndClip`.
pub fn compute_replay_translation_and_clip(
    translation: IPoint,
    clip: IRect,
    render_target_bounds: IRect,
) -> ReplayClipResult {
    let mut rt_bounds = render_target_bounds;
    if !irect_is_empty(clip) {
        let offset_clip = irect_offset(clip, translation.x, translation.y);
        match irect_intersect(rt_bounds, offset_clip) {
            Some(inter) => {
                rt_bounds = inter;
            }
            None => {
                return ReplayClipResult {
                    has_intersection: false,
                    replay_translation: translation,
                    render_target_bounds: rt_bounds,
                };
            }
        }
    }
    ReplayClipResult {
        has_intersection: true,
        replay_translation: translation,
        render_target_bounds: rt_bounds,
    }
}

/// Result of planning render pass area, dst read bounds, and viewport in
/// `CommandBuffer::addRenderPass`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct RenderPassPlan {
    pub skip_pass: bool,
    pub render_area_bounds: IRect,
    pub dst_read_bounds: IRect,
    pub viewport: IRect,
    pub total_commands: i32,
}

/// Exact port of the geometry/command planning in `CommandBuffer::addRenderPass`.
pub fn plan_render_pass(
    draw_pass_bounds: &[IRect],
    draw_pass_command_counts: &[i32],
    color_load_op: LoadOp,
    render_target_bounds: IRect,
    replay_translation: IPoint,
    dst_read_bounds_in: IRect,
    dst_copy_dims: Option<ISize>,
    viewport_dims: ISize,
) -> RenderPassPlan {
    plan_render_pass_iter(
        draw_pass_bounds
            .iter()
            .copied()
            .zip(draw_pass_command_counts.iter().copied()),
        color_load_op,
        render_target_bounds,
        replay_translation,
        dst_read_bounds_in,
        dst_copy_dims,
        viewport_dims,
    )
}

/// Zero-allocation iterator version of [`plan_render_pass`] for FFI callers converting directly
/// from C `FfiIRect` slices without intermediate `Vec` copies.
pub fn plan_render_pass_iter<I>(
    draw_passes: I,
    color_load_op: LoadOp,
    render_target_bounds: IRect,
    replay_translation: IPoint,
    dst_read_bounds_in: IRect,
    dst_copy_dims: Option<ISize>,
    viewport_dims: ISize,
) -> RenderPassPlan
where
    I: IntoIterator<Item = (IRect, i32)>,
{
    let mut render_area_bounds = irect_make_empty();
    let mut total_commands: i32 = 0;

    for (bounds, cmd_count) in draw_passes {
        render_area_bounds = irect_join(render_area_bounds, bounds);
        total_commands = total_commands.wrapping_add(cmd_count);
    }

    if color_load_op == LoadOp::Clear {
        render_area_bounds = irect_join(render_area_bounds, render_target_bounds);
    }

    render_area_bounds = irect_offset(
        render_area_bounds,
        replay_translation.x,
        replay_translation.y,
    );

    match irect_intersect(render_area_bounds, render_target_bounds) {
        Some(inter) => render_area_bounds = inter,
        None => {
            return RenderPassPlan {
                skip_pass: true,
                render_area_bounds,
                dst_read_bounds: irect_make_empty(),
                viewport: irect_make_empty(),
                total_commands,
            };
        }
    }

    let offset_dst = irect_offset(
        dst_read_bounds_in,
        replay_translation.x,
        replay_translation.y,
    );
    let clipped_dst = irect_intersect(offset_dst, render_target_bounds).unwrap_or_else(irect_make_empty);

    let final_dst_read_bounds = match dst_copy_dims {
        Some(dims) => irect_make_xywh(clipped_dst.left, clipped_dst.top, dims.width, dims.height),
        None => irect_make_empty(),
    };

    let viewport = irect_make_xywh(
        replay_translation.x,
        replay_translation.y,
        viewport_dims.width,
        viewport_dims.height,
    );

    RenderPassPlan {
        skip_pass: false,
        render_area_bounds,
        dst_read_bounds: final_dst_read_bounds,
        viewport,
        total_commands,
    }
}

/// Exact port of the protected-memory validation in `CommandBuffer::copyTextureToTexture`.
/// Returns `true` if the copy is allowed, `false` if copying from protected to non-protected.
#[inline]
pub const fn validate_copy_texture_to_texture(src_protected: bool, dst_protected: bool) -> bool {
    !(src_protected && !dst_protected)
}

/// Pure-Rust tracker for `CommandBuffer` pending command/pass counts.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct CommandBufferCounters {
    pub num_pending_commands: i32,
    pub num_pending_passes: i32,
    pub has_work: bool,
}

impl CommandBufferCounters {
    #[inline]
    pub fn reset(&mut self) {
        self.num_pending_commands = 0;
        self.num_pending_passes = 0;
        // Note: upstream CommandBuffer::resetCommandBuffer() leaves fHasWork unchanged unless
        // set by backend; we keep `has_work` explicitly resettable if needed.
    }

    #[inline]
    pub fn record_render_pass(&mut self, total_commands: i32) {
        self.has_work = true;
        self.num_pending_commands = self.num_pending_commands.wrapping_add(total_commands);
        self.num_pending_passes = self.num_pending_passes.wrapping_add(1);
    }

    #[inline]
    pub fn record_compute_pass(&mut self, total_dispatches: usize) {
        self.has_work = true;
        self.num_pending_commands = self
            .num_pending_commands
            .wrapping_add(total_dispatches as i32);
        self.num_pending_passes = self.num_pending_passes.wrapping_add(1);
    }

    #[inline]
    pub fn record_single_command(&mut self) {
        self.has_work = true;
        self.num_pending_commands = self.num_pending_commands.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_clip_empty_and_intersecting() {
        let rt = irect_make_xywh(0, 0, 100, 100);
        let res = compute_replay_translation_and_clip(
            IPoint { x: 10, y: 20 },
            irect_make_empty(),
            rt,
        );
        assert!(res.has_intersection);
        assert_eq!(res.render_target_bounds, rt);

        let clip = irect_make_xywh(5, 5, 50, 50);
        let res2 = compute_replay_translation_and_clip(IPoint { x: 10, y: 20 }, clip, rt);
        assert!(res2.has_intersection);
        assert_eq!(res2.render_target_bounds, irect_make_xywh(15, 25, 50, 50));

        let offscreen = compute_replay_translation_and_clip(
            IPoint { x: 200, y: 200 },
            clip,
            rt,
        );
        assert!(!offscreen.has_intersection);
    }

    #[test]
    fn render_pass_plan_offscreen_and_dst_copy() {
        let rt = irect_make_xywh(0, 0, 100, 100);
        let off = plan_render_pass(
            &[irect_make_xywh(0, 0, 20, 20)],
            &[5],
            LoadOp::Load,
            rt,
            IPoint { x: 150, y: 0 },
            irect_make_empty(),
            None,
            ISize {
                width: 100,
                height: 100,
            },
        );
        assert!(off.skip_pass);

        // Clear still covers render target even if draw pass is offscreen (joined before offset)
        let on = plan_render_pass(
            &[irect_make_xywh(10, 10, 20, 20)],
            &[7],
            LoadOp::Load,
            rt,
            IPoint { x: 5, y: -5 },
            irect_make_xywh(10, 10, 10, 10),
            Some(ISize {
                width: 32,
                height: 32,
            }),
            ISize {
                width: 100,
                height: 100,
            },
        );
        assert!(!on.skip_pass);
        assert_eq!(on.render_area_bounds, irect_make_xywh(15, 5, 20, 20));
        assert_eq!(on.dst_read_bounds, irect_make_xywh(15, 5, 32, 32));
        assert_eq!(on.viewport, irect_make_xywh(5, -5, 100, 100));
        assert_eq!(on.total_commands, 7);
    }

    #[test]
    fn protected_copy_validation() {
        assert!(validate_copy_texture_to_texture(false, false));
        assert!(validate_copy_texture_to_texture(false, true));
        assert!(validate_copy_texture_to_texture(true, true));
        assert!(!validate_copy_texture_to_texture(true, false));
    }
}
