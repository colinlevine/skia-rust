//! Safe Rust port of `src/gpu/graphite/GpuWorkSubmission.cpp`.

/// Mirror of `skgpu::GpuStats`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuStats {
    pub elapsed_time: u64,
    pub num_occlusion_pass_samples: u64,
}

/// Exact port of `GpuWorkSubmission::gpuStats() const`.
#[inline]
pub fn merge_gpu_stats(
    unprotected: Option<GpuStats>,
    protected: Option<GpuStats>,
) -> Option<GpuStats> {
    match (unprotected, protected) {
        (Some(u), Some(p)) => Some(GpuStats {
            elapsed_time: u.elapsed_time.wrapping_add(p.elapsed_time),
            num_occlusion_pass_samples: u
                .num_occlusion_pass_samples
                .wrapping_add(p.num_occlusion_pass_samples),
        }),
        (Some(u), None) => Some(u),
        (None, p) => p,
    }
}

/// Exact port of `GpuWorkSubmission::isFinished`.
#[inline]
pub const fn is_submission_finished(
    backend_is_finished: bool,
    has_async_map_counter: bool,
    async_map_counter_unique: bool,
) -> bool {
    backend_is_finished && (!has_async_map_counter || async_map_counter_unique)
}

/// Disposition for invoking finished procs in `GpuWorkSubmission::callFinishedProcs`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FinishedProcAction {
    MarkFailed = 0,
    AttachStats = 1,
    InvokeSuccess = 2,
}

/// Determines how `callFinishedProcs` should handle the pending callbacks.
#[inline]
pub const fn decide_finished_proc_action(success: bool, has_stats: bool) -> FinishedProcAction {
    if !success {
        FinishedProcAction::MarkFailed
    } else if has_stats {
        FinishedProcAction::AttachStats
    } else {
        FinishedProcAction::InvokeSuccess
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_stats_merging() {
        let a = GpuStats {
            elapsed_time: 100,
            num_occlusion_pass_samples: 5,
        };
        let b = GpuStats {
            elapsed_time: 250,
            num_occlusion_pass_samples: 12,
        };
        assert_eq!(merge_gpu_stats(None, None), None);
        assert_eq!(merge_gpu_stats(Some(a), None), Some(a));
        assert_eq!(merge_gpu_stats(None, Some(b)), Some(b));
        assert_eq!(
            merge_gpu_stats(Some(a), Some(b)),
            Some(GpuStats {
                elapsed_time: 350,
                num_occlusion_pass_samples: 17,
            })
        );
    }

    #[test]
    fn finished_and_proc_disposition() {
        assert!(is_submission_finished(true, false, false));
        assert!(!is_submission_finished(false, false, false));
        assert!(!is_submission_finished(true, true, false));
        assert!(is_submission_finished(true, true, true));

        assert_eq!(
            decide_finished_proc_action(false, true),
            FinishedProcAction::MarkFailed
        );
        assert_eq!(
            decide_finished_proc_action(true, true),
            FinishedProcAction::AttachStats
        );
        assert_eq!(
            decide_finished_proc_action(true, false),
            FinishedProcAction::InvokeSuccess
        );
    }
}
