//! Pure safe Rust port of `src/gpu/graphite/vk/VulkanQueueManager.cpp`.

/// Plan describing which command buffers to submit and which should include a Vulkan fence.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct QueueSubmissionPlan {
    pub submit_unprotected: bool,
    pub unprotected_include_fence: bool,
    pub submit_protected: bool,
    pub protected_include_fence: bool,
}

/// Exact port of `VulkanQueueManager::onSubmitToGpu` submission decision logic.
///
/// - If neither unprotected nor protected command buffer exists, returns `None`.
/// - If both exist, unprotected submits WITHOUT fence (`includeFence = false`) and protected
///   submits WITH fence (`includeFence = true`).
/// - If only one exists, it submits WITH fence (`includeFence = true`).
#[inline]
pub const fn plan_queue_submission(
    has_unprotected: bool,
    has_protected: bool,
) -> Option<QueueSubmissionPlan> {
    if !has_unprotected && !has_protected {
        return None;
    }
    Some(QueueSubmissionPlan {
        submit_unprotected: has_unprotected,
        unprotected_include_fence: has_unprotected && !has_protected,
        submit_protected: has_protected,
        protected_include_fence: has_protected,
    })
}

/// Exact port of `VulkanWorkSubmission::onIsFinished`.
#[inline]
pub const fn work_submission_is_finished(
    has_unprotected: bool,
    unprotected_finished: bool,
    has_protected: bool,
    protected_finished: bool,
) -> bool {
    if has_unprotected && !unprotected_finished {
        return false;
    }
    if has_protected && !protected_finished {
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plan_queue_submission() {
        assert_eq!(plan_queue_submission(false, false), None);

        assert_eq!(
            plan_queue_submission(true, false),
            Some(QueueSubmissionPlan {
                submit_unprotected: true,
                unprotected_include_fence: true,
                submit_protected: false,
                protected_include_fence: false,
            })
        );

        assert_eq!(
            plan_queue_submission(false, true),
            Some(QueueSubmissionPlan {
                submit_unprotected: false,
                unprotected_include_fence: false,
                submit_protected: true,
                protected_include_fence: true,
            })
        );

        assert_eq!(
            plan_queue_submission(true, true),
            Some(QueueSubmissionPlan {
                submit_unprotected: true,
                unprotected_include_fence: false,
                submit_protected: true,
                protected_include_fence: true,
            })
        );
    }

    #[test]
    fn test_work_submission_is_finished() {
        assert!(work_submission_is_finished(true, true, false, false));
        assert!(!work_submission_is_finished(true, false, false, false));
        assert!(!work_submission_is_finished(true, true, true, false));
        assert!(work_submission_is_finished(true, true, true, true));
    }
}
