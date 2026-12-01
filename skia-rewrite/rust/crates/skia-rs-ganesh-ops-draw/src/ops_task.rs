//! Safe Rust port of `src/gpu/ganesh/ops/OpsTask.cpp`.
//!
//! Covers:
//! - OpChain reordering, overlap checks, compatibility predicates, and `DoConcat` backward/forward
//!   merging algorithm
//! - `OpsTask::recordOp` lookback search & `OpsTask::forwardCombine` lookahead scheduling
//! - Render-pass stencil load/store op & native cleared-area expansion state machine
//! - `OpsTask::onMakeClosed` clipped content bounds & native dirty rect computation
//! - `OpsTask::mergeFrom` stencil propagation & task merging rules.

use crate::ops_base::CombineResult;
use crate::{
    native_irect_relative_to, rect_join_possibly_empty, rect_largest_inverted, rects_overlap,
    rects_touch_or_overlap,
};
use skia_rs_geometry::{IRect, Rect};

/// Matches `kMaxOpMergeDistance` and `kMaxOpChainDistance` in `OpsTask.cpp`.
pub const MAX_OP_MERGE_DISTANCE: usize = 10;
pub const MAX_OP_CHAIN_DISTANCE: usize = 10;

/// Matches `GrLoadOp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum LoadOp {
    Load = 0,
    Clear = 1,
    Discard = 2,
}

impl LoadOp {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::Load,
            1 => Self::Clear,
            _ => Self::Discard,
        }
    }
}

/// Matches `GrStoreOp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum StoreOp {
    Store = 0,
    Discard = 1,
}

/// Matches `OpsTask::StencilContent`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum StencilContent {
    DontCare = 0,
    UserBitsCleared = 1,
    Preserved = 2,
}

impl StencilContent {
    pub fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::DontCare,
            1 => Self::UserBitsCleared,
            _ => Self::Preserved,
        }
    }
}

/// Matches `can_reorder(a, b)` in `OpsTask.cpp`.
#[inline]
pub fn can_reorder(a: Rect, b: Rect) -> bool {
    !rects_overlap(a, b)
}

/// Matches the upfront compatibility check in `OpsTask::OpChain::tryConcat`.
#[allow(clippy::too_many_arguments)]
pub fn op_chain_pre_concat_compatible(
    class_id_a: u32,
    class_id_b: u32,
    has_clip_a: bool,
    has_clip_b: bool,
    clips_equal: bool,
    req_non_overlapping_a: bool,
    req_non_overlapping_b: bool,
    bounds_a: Rect,
    bounds_b: Rect,
    req_dst_tex_a: bool,
    req_dst_tex_b: bool,
    dst_proxy_equal: bool,
) -> bool {
    if class_id_a != class_id_b {
        return false;
    }
    if has_clip_a != has_clip_b {
        return false;
    }
    if has_clip_a && !clips_equal {
        return false;
    }
    if req_non_overlapping_a != req_non_overlapping_b {
        return false;
    }
    if req_non_overlapping_a && rects_touch_or_overlap(bounds_a, bounds_b) {
        return false;
    }
    if req_dst_tex_a != req_dst_tex_b {
        return false;
    }
    if req_dst_tex_a && !dst_proxy_equal {
        return false;
    }
    true
}

/// Node handle used by [`op_chain_do_concat`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OpNode {
    pub id: usize,
    pub bounds: Rect,
}

/// Live mutation event emitted by [`op_chain_do_concat_live`] so a C++ intrusive chain
/// (`GrOp::prevInChain`/`nextInChain`) stays 100% synchronized during `combineIfPossible` calls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum DoConcatAction {
    /// Backward merge succeeded: pop & drop `chainB.head()`.
    PopBHead = 0,
    /// Forward merge succeeded: detach `a_id` from `chainA`, pop & drop `chainB.head()`,
    /// and push `a_id` onto `chainB.head()`.
    MoveAToBHead = 1,
    /// No merge for current `chainB.head()`: pop `chainB.head()` and push onto `chainA.tail()`.
    PushBHeadToATail = 2,
}

#[inline]
fn rect_join_non_empty_arg(dst: &mut Rect, r: Rect) {
    if dst.left >= dst.right || dst.top >= dst.bottom {
        *dst = r;
    } else {
        rect_join_possibly_empty(dst, r);
    }
}

/// Safe Rust implementation of `OpsTask::OpChain::DoConcat` with live chain-mutation callbacks.
///
/// `chain_a` and `chain_b` are ordered head-to-tail vectors of op nodes.
/// `try_combine(a_id, b_id)` attempts to merge `b_id` into `a_id` and returns:
/// - `Some(new_a_bounds)` if merged (`a_id` absorbed `b_id`),
/// - `None` if `kMayChain` (not merged).
/// `on_action(action, a_id)` is invoked immediately for each linked-list mutation so the caller's
/// intrusive `GrOp` chains always match the exact Skia `DoConcat` topology.
///
/// Returns `(result_chain, returned_chain_b)` where `returned_chain_b` is `true` iff `chain_a`
/// became empty and `chain_b` is returned directly.
pub fn op_chain_do_concat_live<F, H>(
    mut chain_a: Vec<OpNode>,
    mut chain_b: Vec<OpNode>,
    mut try_combine: F,
    mut on_action: H,
) -> (Vec<OpNode>, bool)
where
    F: FnMut(usize, usize) -> Option<Rect>,
    H: FnMut(DoConcatAction, usize),
{
    if chain_a.is_empty() {
        return (chain_b, true);
    }
    if chain_b.is_empty() {
        return (chain_a, false);
    }

    let mut orig_a_tail_idx: Option<usize> = Some(chain_a.len() - 1);
    let mut skip_bounds = rect_largest_inverted();
    let mut b_head_idx: usize = 0;

    while b_head_idx < chain_b.len() {
        let mut num_merge_checks = 0usize;
        let mut merged = false;
        let no_skip = orig_a_tail_idx == Some(chain_a.len() - 1);
        let mut can_backward_merge =
            no_skip || can_reorder(chain_b[b_head_idx].bounds, skip_bounds);
        let mut forward_merge_bounds = skip_bounds;

        let mut cur_a_opt = orig_a_tail_idx;
        while let Some(a_idx) = cur_a_opt {
            let can_forward_merge = a_idx == chain_a.len() - 1
                || can_reorder(chain_a[a_idx].bounds, forward_merge_bounds);

            if can_forward_merge || can_backward_merge {
                if let Some(new_bounds) = try_combine(chain_a[a_idx].id, chain_b[b_head_idx].id) {
                    chain_a[a_idx].bounds = new_bounds;
                    merged = true;
                }
            }

            if merged {
                if can_backward_merge {
                    // Drop b's head.
                    on_action(DoConcatAction::PopBHead, 0);
                    b_head_idx += 1;
                } else {
                    // Replace b's head with detached a.
                    let a_id = chain_a[a_idx].id;
                    on_action(DoConcatAction::MoveAToBHead, a_id);
                    if orig_a_tail_idx == Some(a_idx) {
                        orig_a_tail_idx = a_idx.checked_sub(1);
                    } else if let Some(t) = orig_a_tail_idx {
                        if a_idx < t {
                            orig_a_tail_idx = Some(t - 1);
                        }
                    }
                    let detached_a = chain_a.remove(a_idx);
                    chain_b[b_head_idx] = detached_a;
                    if chain_a.is_empty() {
                        return (chain_b[b_head_idx..].to_vec(), true);
                    }
                }
                break;
            } else {
                num_merge_checks += 1;
                if num_merge_checks == MAX_OP_MERGE_DISTANCE {
                    break;
                }
                rect_join_non_empty_arg(&mut forward_merge_bounds, chain_a[a_idx].bounds);
                can_backward_merge = can_backward_merge
                    && can_reorder(chain_b[b_head_idx].bounds, chain_a[a_idx].bounds);
                cur_a_opt = a_idx.checked_sub(1);
            }
        }

        if !merged {
            let node = chain_b[b_head_idx];
            on_action(DoConcatAction::PushBHeadToATail, 0);
            b_head_idx += 1;
            chain_a.push(node);
            rect_join_non_empty_arg(&mut skip_bounds, node.bounds);
        }
    }

    (chain_a, false)
}

/// Safe Rust implementation of `OpsTask::OpChain::DoConcat`.
pub fn op_chain_do_concat<F>(
    chain_a: Vec<OpNode>,
    chain_b: Vec<OpNode>,
    try_combine: F,
) -> Vec<OpNode>
where
    F: FnMut(usize, usize) -> Option<Rect>,
{
    op_chain_do_concat_live(chain_a, chain_b, try_combine, |_, _| {}).0
}

/// Evaluates `OpsTask::recordOp` lookback loop.
/// Returns `Some(chain_index)` if merged into an existing chain, or `None` if a new chain must
/// be appended.
pub fn ops_task_record_op_search<F>(
    chain_bounds: &[Rect],
    op_bounds: Rect,
    mut try_append_to_chain: F,
) -> Option<usize>
where
    F: FnMut(usize) -> bool,
{
    let n = chain_bounds.len();
    let max_candidates = MAX_OP_CHAIN_DISTANCE.min(n);
    for i in 0..max_candidates {
        let idx = n - 1 - i;
        if try_append_to_chain(idx) {
            return Some(idx);
        }
        if !can_reorder(chain_bounds[idx], op_bounds) {
            break;
        }
    }
    None
}

/// Evaluates `OpsTask::forwardCombine` lookahead loop over `chain_bounds`.
/// `try_prepend(i, j)` attempts `candidate[j].prependChain(&chain[i])` and returns `true` on success.
pub fn ops_task_forward_combine<F>(
    chain_bounds: &mut [Rect],
    mut try_prepend: F,
) where
    F: FnMut(usize, usize) -> bool,
{
    if chain_bounds.len() < 2 {
        return;
    }
    let last = chain_bounds.len() - 1;
    for i in 0..last {
        let max_candidate_idx = (i + MAX_OP_CHAIN_DISTANCE).min(last);
        for j in (i + 1)..=max_candidate_idx {
            if try_prepend(i, j) {
                let b_i = chain_bounds[i];
                rect_join_possibly_empty(&mut chain_bounds[j], b_i);
                break;
            }
            if !can_reorder(chain_bounds[i], chain_bounds[j]) {
                break;
            }
        }
    }
}

/// Inputs to the `OpsTask::onExecute` stencil load/store op decision state machine.
#[derive(Clone, Copy, Debug)]
pub struct StencilPassInput {
    pub initial_stencil_content: StencilContent,
    pub has_stencil: bool,
    pub perform_stencil_clears_as_draws: bool,
    pub clears_are_faster_than_loads: bool,
    pub discard_stencil_values_after_render_pass: bool,
    pub must_preserve_stencil: bool,
    pub bottom_left_origin: bool,
    pub rt_width: i32,
    pub rt_height: i32,
    pub clipped_content_bounds: IRect,
    pub stencil_cleared_area: IRect,
    pub stencil_has_area_cleared: bool,
}

/// Output of the `OpsTask::onExecute` stencil load/store op decision state machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StencilPassDecision {
    pub stencil_load_op: LoadOp,
    pub stencil_store_op: StoreOp,
    pub bounds_required_by_stencil: IRect,
    pub native_bounds_required_by_stencil: IRect,
    pub update_cleared_stencil_area: bool,
}

/// Exact port of the stencil load/store & native cleared-area expansion state machine
/// in `OpsTask::onExecute`.
pub fn ops_task_plan_stencil_pass(inp: &StencilPassInput) -> StencilPassDecision {
    let mut bounds_required = inp.clipped_content_bounds;
    let mut native_bounds =
        native_irect_relative_to(inp.bottom_left_origin, inp.rt_height, bounds_required);
    let mut update_cleared = false;

    let stencil_load_op = match inp.initial_stencil_content {
        StencilContent::DontCare
            if !inp.has_stencil || inp.perform_stencil_clears_as_draws =>
        {
            LoadOp::Discard
        }
        StencilContent::DontCare | StencilContent::UserBitsCleared
            if inp.clears_are_faster_than_loads
                || inp.discard_stencil_values_after_render_pass =>
        {
            LoadOp::Clear
        }
        StencilContent::DontCare
        | StencilContent::UserBitsCleared
        | StencilContent::Preserved => {
            if !inp.perform_stencil_clears_as_draws && !inp.stencil_has_area_cleared {
                if !inp.stencil_cleared_area.is_empty() {
                    // Join in native space and intersect with RT dimensions.
                    native_bounds.join(inp.stencil_cleared_area);
                    let rt_bounds = IRect::from_wh(inp.rt_width, inp.rt_height);
                    let cur = native_bounds;
                    native_bounds.intersect_pair(cur, rt_bounds);
                    bounds_required = native_irect_relative_to(
                        inp.bottom_left_origin,
                        inp.rt_height,
                        native_bounds,
                    );
                }
                update_cleared = true;
                LoadOp::Clear
            } else {
                LoadOp::Load
            }
        }
    };

    let stencil_store_op =
        if inp.discard_stencil_values_after_render_pass && !inp.must_preserve_stencil {
            StoreOp::Discard
        } else {
            StoreOp::Store
        };

    StencilPassDecision {
        stencil_load_op,
        stencil_store_op,
        bounds_required_by_stencil: bounds_required,
        native_bounds_required_by_stencil: native_bounds,
        update_cleared_stencil_area: update_cleared,
    }
}

/// Computes `OpsTask::onMakeClosed` clipped content bounds and native dirty rect.
/// Returns `Some((clipped_content_bounds, target_update_bounds))` if dirty, or `None` if unchanged.
pub fn ops_task_compute_closed_bounds(
    is_color_noop: bool,
    backing_store_bounds: Rect,
    total_bounds: Rect,
    bottom_left_origin: bool,
    backing_store_height: i32,
) -> Option<(IRect, IRect)> {
    if is_color_noop {
        return None;
    }
    let mut clipped = backing_store_bounds;
    if !clipped.intersect(total_bounds) {
        return None;
    }
    let clipped_i = clipped.round_out();
    let target_update =
        native_irect_relative_to(bottom_left_origin, backing_store_height, clipped_i);
    Some((clipped_i, target_update))
}

/// Matches `OpsTask::mergeFrom` initial stencil propagation rule.
#[inline]
pub fn ops_task_merge_stencil_content(
    current: StencilContent,
    incoming: StencilContent,
) -> StencilContent {
    if current == StencilContent::DontCare {
        incoming
    } else {
        current
    }
}

/// Matches `CombineResult` propagation when chaining vs merging in `tryConcat`.
#[inline]
pub fn ops_task_can_continue_concat(res: CombineResult) -> bool {
    !matches!(res, CombineResult::CannotCombine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_op_chain_do_concat_backward_and_forward_merge() {
        let a = vec![
            OpNode { id: 0, bounds: Rect::from_ltrb(0.0, 0.0, 10.0, 10.0) },
            OpNode { id: 1, bounds: Rect::from_ltrb(20.0, 0.0, 30.0, 10.0) },
        ];
        let b = vec![
            OpNode { id: 2, bounds: Rect::from_ltrb(40.0, 0.0, 50.0, 10.0) },
        ];
        // Allow merging 0 with 2 (disjoint from 1)
        let res = op_chain_do_concat(a, b, |aid, bid| {
            if aid == 0 && bid == 2 {
                Some(Rect::from_ltrb(0.0, 0.0, 50.0, 10.0))
            } else {
                None
            }
        });
        assert_eq!(res.len(), 2);
        assert_eq!(res[0].id, 0);
        assert_eq!(res[0].bounds, Rect::from_ltrb(0.0, 0.0, 50.0, 10.0));
        assert_eq!(res[1].id, 1);
    }

    #[test]
    fn test_ops_task_record_op_respects_painters_order() {
        let bounds = [
            Rect::from_ltrb(0.0, 0.0, 10.0, 10.0),
            Rect::from_ltrb(5.0, 5.0, 15.0, 15.0), // overlaps incoming op
        ];
        let mut checked = Vec::new();
        let found = ops_task_record_op_search(
            &bounds,
            Rect::from_ltrb(8.0, 8.0, 20.0, 20.0),
            |idx| {
                checked.push(idx);
                false
            },
        );
        assert_eq!(found, None);
        // Should stop at idx=1 because idx=1 overlaps the incoming op
        assert_eq!(checked, vec![1]);
    }

    #[test]
    fn test_stencil_pass_native_flip_and_join() {
        let decision = ops_task_plan_stencil_pass(&StencilPassInput {
            initial_stencil_content: StencilContent::Preserved,
            has_stencil: true,
            perform_stencil_clears_as_draws: false,
            clears_are_faster_than_loads: false,
            discard_stencil_values_after_render_pass: false,
            must_preserve_stencil: false,
            bottom_left_origin: true,
            rt_width: 100,
            rt_height: 100,
            clipped_content_bounds: IRect::from_ltrb(0, 0, 50, 50), // native: (0, 50, 50, 100)
            stencil_cleared_area: IRect::from_ltrb(0, 0, 50, 50),   // native: (0, 0, 50, 50)
            stencil_has_area_cleared: false,
        });
        assert_eq!(decision.stencil_load_op, LoadOp::Clear);
        assert_eq!(decision.stencil_store_op, StoreOp::Store);
        assert!(decision.update_cleared_stencil_area);
        assert_eq!(decision.native_bounds_required_by_stencil, IRect::from_ltrb(0, 0, 50, 100));
        assert_eq!(decision.bounds_required_by_stencil, IRect::from_ltrb(0, 0, 50, 100));
    }

    #[test]
    fn test_closed_bounds_bottom_left() {
        let (clipped, native) = ops_task_compute_closed_bounds(
            false,
            Rect::from_ltrb(0.0, 0.0, 100.0, 100.0),
            Rect::from_ltrb(10.2, 20.5, 40.8, 60.1),
            true,
            100,
        )
        .unwrap();
        assert_eq!(clipped, IRect::from_ltrb(10, 20, 41, 61));
        assert_eq!(native, IRect::from_ltrb(10, 39, 41, 80));
    }
}
