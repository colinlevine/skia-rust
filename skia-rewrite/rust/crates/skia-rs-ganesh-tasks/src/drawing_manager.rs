//! Safe Rust port of `GrDrawingManager.cpp` DAG partitioning, flush short-circuiting,
//! mid-flush submission thresholds, reorder/blocker tracking, resolve/mipmap scheduling,
//! wait-task insertion, DDL replay target dirtying, and DAG validation.

use skia_rs_geometry::IRect;

use crate::render_task::make_native_irect;

/// Maximum render tasks executed before mid-flush `submitToGpu()`.
pub const MAX_RENDER_TASKS_BEFORE_FLUSH: i32 = 100;
/// Maximum render passes accumulated before mid-flush `submitToGpu()`.
pub const MAX_RENDER_PASSES_BEFORE_FLUSH: i32 = 100;

/// Half-open partition `[start, end)` of `fDAG` between reorder-blocker tasks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DagPartition {
    pub start: usize,
    pub end: usize,
    /// If `Some(idx)`, `fDAG[idx]` is the reorder-blocker immediately following this partition.
    pub trailing_blocker: Option<usize>,
}

/// Computes the exact sequence of DAG partitions around `fReorderBlockerTaskIndices`,
/// matching the loop in both `GrDrawingManager::sortTasks()` and `reorderTasks()`.
pub fn compute_dag_partitions(dag_len: usize, blocker_indices: &[i32]) -> Vec<DagPartition> {
    let mut partitions = Vec::new();
    let mut i = 0usize;
    let mut start = 0usize;
    while start < dag_len {
        let (end, trailing_blocker) = if i == blocker_indices.len() {
            (dag_len, None)
        } else {
            let b = blocker_indices[i].max(0) as usize;
            (b, Some(b))
        };
        partitions.push(DagPartition {
            start,
            end,
            trailing_blocker,
        });
        i += 1;
        start = end + 1;
    }
    partitions
}

/// Evaluates whether `GrDrawingManager::flush()` can take the early-out no-op path.
pub const fn can_short_circuit_flush(
    proxies_empty: bool,
    num_semaphores: usize,
    has_finished_proc: bool,
    has_finished_with_stats_proc: bool,
    access_is_no_access: bool,
    has_new_state: bool,
) -> bool {
    !proxies_empty
        && num_semaphores == 0
        && !has_finished_proc
        && !has_finished_with_stats_proc
        && access_is_no_access
        && !has_new_state
}

/// Returns `maxCachedBuffers` for `GrBufferAllocPool::CpuBufferCache::Make`.
pub const fn cpu_buffer_cache_max_buffers(prefer_client_side_dynamic_buffers: bool) -> i32 {
    if prefer_client_side_dynamic_buffers {
        2
    } else {
        6
    }
}

/// Returns whether a failed flush must abandon the context (non-legacy failure path).
pub const fn should_abandon_on_flush_failure(
    all_tasks_successful: bool,
    only_promise_instantiation_failed: bool,
) -> bool {
    !all_tasks_successful && !only_promise_instantiation_failed
}

/// Returns whether `executeRenderTasks` should call `gpu->submitToGpu()` mid-flush to relieve
/// command-buffer memory pressure.
pub const fn should_submit_mid_flush(
    num_render_tasks_executed: i32,
    current_submit_render_pass_count: i32,
) -> bool {
    num_render_tasks_executed >= MAX_RENDER_TASKS_BEFORE_FLUSH
        || current_submit_render_pass_count >= MAX_RENDER_PASSES_BEFORE_FLUSH
}

/// Updates `fReorderBlockerTaskIndices` when inserting a task before the last element of `fDAG`
/// (matching `GrDrawingManager::insertTaskBeforeLast()`).
///
/// Returns `true` if the last blocker index was incremented.
pub fn adjust_blockers_on_insert_before_last(
    dag_len_before: usize,
    blocker_indices: &mut [i32],
) -> bool {
    if let Some(last) = blocker_indices.last_mut() {
        if *last as usize == dag_len_before {
            *last += 1;
            return true;
        }
    }
    false
}

/// Decision for `resolve_and_mipmap()` after a successful `flushSurfaces`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolveAndMipmapPlan {
    pub resolve_msaa: bool,
    pub regenerate_mipmaps: bool,
}

/// Plans `resolve_and_mipmap(GrGpu*, GrSurfaceProxy*)`.
pub const fn plan_resolve_and_mipmap(
    is_instantiated: bool,
    requires_manual_msaa_resolve: bool,
    is_msaa_dirty: bool,
    is_texture_proxy: bool,
    mipmaps_are_dirty: bool,
) -> ResolveAndMipmapPlan {
    if !is_instantiated {
        return ResolveAndMipmapPlan {
            resolve_msaa: false,
            regenerate_mipmaps: false,
        };
    }
    ResolveAndMipmapPlan {
        resolve_msaa: requires_manual_msaa_resolve && is_msaa_dirty,
        regenerate_mipmaps: is_texture_proxy && mipmaps_are_dirty,
    }
}

/// Returns whether `GrDrawingManager::newTextureResolveRenderTask` should proceed
/// (versus returning early as a no-op).
pub const fn should_create_texture_resolve_task(
    requires_manual_msaa_resolve: bool,
    is_msaa_dirty: bool,
    has_last_task: bool,
    last_task_is_closed: bool,
) -> bool {
    if !requires_manual_msaa_resolve {
        return false;
    }
    if !is_msaa_dirty && (!has_last_task || last_task_is_closed) {
        return false;
    }
    true
}

/// Placement strategy for `GrDrawingManager::newWaitRenderTask`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum WaitTaskPlacement {
    /// Insert before the active `OpsTask` targeting the same proxy, preserving it open.
    InsertBeforeActiveOpsTask = 0,
    /// Depend on `lastTask` (if any), set as last task, close active ops task, and append.
    AppendAndCloseActive = 1,
}

/// Chooses the wait-task placement for `GrDrawingManager::newWaitRenderTask`.
pub const fn plan_wait_task_placement(
    has_active_ops_task: bool,
    active_ops_task_target_matches_proxy: bool,
) -> WaitTaskPlacement {
    if has_active_ops_task && active_ops_task_target_matches_proxy {
        WaitTaskPlacement::InsertBeforeActiveOpsTask
    } else {
        WaitTaskPlacement::AppendAndCloseActive
    }
}

/// Propagated target dirty state when replaying a DDL (`GrDrawingManager::createDDLTask`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DdlReplayTargetDirtyPlan {
    pub mark_msaa_dirty: bool,
    pub native_msaa_dirty_rect: IRect,
    pub mark_mipmaps_dirty: bool,
}

/// Plans target dirty propagation for `GrDrawingManager::createDDLTask`.
pub fn plan_ddl_replay_target_dirty(
    ddl_target_msaa_dirty: bool,
    ddl_origin_bottom_left: bool,
    ddl_backing_store_height: i32,
    ddl_msaa_dirty_rect: IRect,
    new_dest_is_mipmapped_texture: bool,
) -> DdlReplayTargetDirtyPlan {
    let native_rect = if ddl_target_msaa_dirty {
        make_native_irect(
            ddl_origin_bottom_left,
            ddl_backing_store_height,
            ddl_msaa_dirty_rect,
        )
    } else {
        IRect::make_empty()
    };
    DdlReplayTargetDirtyPlan {
        mark_msaa_dirty: ddl_target_msaa_dirty,
        native_msaa_dirty_rect: native_rect,
        mark_mipmaps_dirty: new_dest_is_mipmapped_texture,
    }
}

/// Entry summary for `GrDrawingManager::validate()` (`SK_DEBUG`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DagTaskValidateInfo {
    pub is_active_ops_task: bool,
    pub is_closed: bool,
    pub is_active_resolve_task: bool,
    pub is_atlas: bool,
}

/// Verifies every `SK_DEBUG` invariant in `GrDrawingManager::validate()`.
pub fn validate_dag_state(has_active_ops_task: bool, tasks: &[DagTaskValidateInfo]) -> bool {
    if has_active_ops_task {
        let Some(back) = tasks.last() else {
            return false;
        };
        if back.is_closed || !back.is_active_ops_task {
            return false;
        }
    }

    for task in tasks {
        if !task.is_active_ops_task {
            if !(task.is_active_resolve_task || task.is_atlas || task.is_closed) {
                return false;
            }
        }
    }

    if let Some(back) = tasks.last() {
        if back.is_atlas {
            if has_active_ops_task || back.is_closed {
                return false;
            }
        } else if back.is_closed {
            if has_active_ops_task {
                return false;
            }
        } else if !back.is_active_ops_task {
            return false;
        }
    } else if has_active_ops_task {
        return false;
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dag_partitions_around_blockers() {
        // DAG len 7, blockers at 2 and 5 -> partitions [0,2) + blocker 2, [3,5) + blocker 5, [6,7)
        let p = compute_dag_partitions(7, &[2, 5]);
        assert_eq!(
            p,
            vec![
                DagPartition {
                    start: 0,
                    end: 2,
                    trailing_blocker: Some(2),
                },
                DagPartition {
                    start: 3,
                    end: 5,
                    trailing_blocker: Some(5),
                },
                DagPartition {
                    start: 6,
                    end: 7,
                    trailing_blocker: None,
                },
            ]
        );

        // Blocker at index 0 and at last index 2 (len 3) -> [0,0)+b0, [1,2)+b2
        let p2 = compute_dag_partitions(3, &[0, 2]);
        assert_eq!(
            p2,
            vec![
                DagPartition {
                    start: 0,
                    end: 0,
                    trailing_blocker: Some(0),
                },
                DagPartition {
                    start: 1,
                    end: 2,
                    trailing_blocker: Some(2),
                },
            ]
        );
    }

    #[test]
    fn flush_short_circuit_and_thresholds() {
        assert!(can_short_circuit_flush(false, 0, false, false, true, false));
        assert!(!can_short_circuit_flush(true, 0, false, false, true, false));
        assert!(!can_short_circuit_flush(false, 1, false, false, true, false));
        assert!(!can_short_circuit_flush(false, 0, true, false, true, false));
        assert!(!can_short_circuit_flush(false, 0, false, false, false, false));

        assert_eq!(cpu_buffer_cache_max_buffers(true), 2);
        assert_eq!(cpu_buffer_cache_max_buffers(false), 6);

        assert!(should_abandon_on_flush_failure(false, false));
        assert!(!should_abandon_on_flush_failure(false, true));
        assert!(!should_abandon_on_flush_failure(true, false));

        assert!(!should_submit_mid_flush(99, 99));
        assert!(should_submit_mid_flush(100, 0));
        assert!(should_submit_mid_flush(1, 100));
    }

    #[test]
    fn dag_validation_invariants() {
        assert!(validate_dag_state(false, &[]));
        assert!(!validate_dag_state(true, &[]));

        let valid_active = [
            DagTaskValidateInfo {
                is_active_ops_task: false,
                is_closed: true,
                is_active_resolve_task: false,
                is_atlas: false,
            },
            DagTaskValidateInfo {
                is_active_ops_task: false,
                is_closed: false,
                is_active_resolve_task: true,
                is_atlas: false,
            },
            DagTaskValidateInfo {
                is_active_ops_task: true,
                is_closed: false,
                is_active_resolve_task: false,
                is_atlas: false,
            },
        ];
        assert!(validate_dag_state(true, &valid_active));

        let invalid_open_middle = [
            DagTaskValidateInfo {
                is_active_ops_task: false,
                is_closed: false,
                is_active_resolve_task: false,
                is_atlas: false,
            },
            DagTaskValidateInfo {
                is_active_ops_task: true,
                is_closed: false,
                is_active_resolve_task: false,
                is_atlas: false,
            },
        ];
        assert!(!validate_dag_state(true, &invalid_open_middle));
    }

    #[test]
    fn ddl_replay_dirty_propagation_flips_bottom_left() {
        let plan = plan_ddl_replay_target_dirty(
            true,
            true,
            128,
            IRect::make_ltrb(4, 10, 24, 40),
            true,
        );
        assert!(plan.mark_msaa_dirty);
        assert!(plan.mark_mipmaps_dirty);
        assert_eq!(plan.native_msaa_dirty_rect, IRect::make_ltrb(4, 88, 24, 118));
    }
}
