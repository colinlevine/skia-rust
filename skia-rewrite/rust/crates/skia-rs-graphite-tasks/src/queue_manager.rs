//! Safe Rust port of `src/gpu/graphite/QueueManager.cpp`.

use std::collections::HashMap;

use crate::types::{InsertStatusCode, INVALID_GEN_ID};

/// Result of filtering requested `GpuStatsFlags` against context-supported flags.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FilteredGpuStatsFlags {
    pub active: u32,
    pub unsupported: u32,
}

/// Exact port of `QueueManager::addRecording` stats flag filtering.
#[inline]
pub const fn filter_gpu_stats_flags(requested: u32, supported: u32) -> FilteredGpuStatsFlags {
    if requested == 0 {
        return FilteredGpuStatsFlags {
            active: 0,
            unsupported: 0,
        };
    }
    let unsupported = requested & !supported;
    let active = requested & !unsupported;
    FilteredGpuStatsFlags {
        active,
        unsupported,
    }
}

/// Tracks the last added recording uniqueID per ordered Recorder ID.
#[derive(Clone, Debug, Default)]
pub struct RecordingOrderTracker {
    last_added: HashMap<u32, u32>,
}

impl RecordingOrderTracker {
    pub fn new() -> Self {
        Self {
            last_added: HashMap::new(),
        }
    }

    /// Validates that `unique_id` is strictly `last + 1` (if a prior recording from `recorder_id`
    /// was already added) and updates the map on success.
    /// If `recorder_id == INVALID_GEN_ID`, ordering is not enforced and returns `true`.
    pub fn check_and_record(&mut self, recorder_id: u32, unique_id: u32) -> bool {
        if recorder_id == INVALID_GEN_ID {
            return true;
        }
        if let Some(&prev) = self.last_added.get(&recorder_id) {
            if unique_id != prev.wrapping_add(1) {
                return false;
            }
        }
        self.last_added.insert(recorder_id, unique_id);
        true
    }

    #[inline]
    pub fn last_id(&self, recorder_id: u32) -> Option<u32> {
        self.last_added.get(&recorder_id).copied()
    }
}

/// Validation of recording order, target surface, and simulated status prior to CB setup.
pub fn validate_recording_precheck(
    has_recording: bool,
    recorder_id: u32,
    recording_unique_id: u32,
    has_target_surface: bool,
    target_surface_is_graphite: bool,
    simulated_status: InsertStatusCode,
    tracker: &mut RecordingOrderTracker,
) -> InsertStatusCode {
    if !has_recording {
        return InsertStatusCode::InvalidRecording;
    }
    if !tracker.check_and_record(recorder_id, recording_unique_id) {
        return InsertStatusCode::OutOfOrderRecording;
    }
    if has_target_surface && !target_surface_is_graphite {
        return InsertStatusCode::InvalidRecording;
    }
    if simulated_status == InsertStatusCode::InvalidRecording {
        return InsertStatusCode::InvalidRecording;
    }
    InsertStatusCode::Success
}

/// Decision for `QueueManager::submitToGpu` when checking active command buffers.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SubmitDisposition {
    /// No active command buffer and no callback: log debug & return true (no-op).
    NoOp = 0,
    /// No active command buffer, callback present, outstanding submissions non-empty:
    /// attach callback to the most recent outstanding submission and return true.
    AttachCallbackToLastOutstanding = 1,
    /// No active command buffer, callback present, GPU idle: let callback fire immediately on drop
    /// and return true.
    FireCallbackImmediately = 2,
    /// Active command buffer(s) present: append callback (if any) and call `onSubmitToGpu`.
    SubmitActive = 3,
}

/// Exact port of the branching decision in `QueueManager::submitToGpu`.
#[inline]
pub const fn decide_submit_disposition(
    has_unprotected_cb: bool,
    has_protected_cb: bool,
    has_callback: bool,
    has_outstanding_submissions: bool,
) -> SubmitDisposition {
    if !has_unprotected_cb && !has_protected_cb {
        if has_callback {
            if has_outstanding_submissions {
                SubmitDisposition::AttachCallbackToLastOutstanding
            } else {
                SubmitDisposition::FireCallbackImmediately
            }
        } else {
            SubmitDisposition::NoOp
        }
    } else {
        SubmitDisposition::SubmitActive
    }
}

#[inline]
pub const fn has_pending_gpu_work(has_unprotected_cb: bool, has_protected_cb: bool) -> bool {
    has_unprotected_cb || has_protected_cb
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_stats_flag_filtering() {
        let f = filter_gpu_stats_flags(0b111, 0b010);
        assert_eq!(f.active, 0b010);
        assert_eq!(f.unsupported, 0b101);

        let none = filter_gpu_stats_flags(0, 0b111);
        assert_eq!(none.active, 0);
        assert_eq!(none.unsupported, 0);
    }

    #[test]
    fn recording_order_validation() {
        let mut tracker = RecordingOrderTracker::new();
        assert!(tracker.check_and_record(INVALID_GEN_ID, 42));
        assert!(tracker.check_and_record(INVALID_GEN_ID, 1));
        assert!(tracker.check_and_record(7, 10));
        assert!(tracker.check_and_record(7, 11));
        assert!(!tracker.check_and_record(7, 13));
        assert!(!tracker.check_and_record(7, 11));
        assert!(tracker.check_and_record(7, 12));
    }

    #[test]
    fn submit_dispositions() {
        assert_eq!(
            decide_submit_disposition(false, false, false, false),
            SubmitDisposition::NoOp
        );
        assert_eq!(
            decide_submit_disposition(false, false, true, false),
            SubmitDisposition::FireCallbackImmediately
        );
        assert_eq!(
            decide_submit_disposition(false, false, true, true),
            SubmitDisposition::AttachCallbackToLastOutstanding
        );
        assert_eq!(
            decide_submit_disposition(true, false, false, false),
            SubmitDisposition::SubmitActive
        );
        assert_eq!(
            decide_submit_disposition(false, true, true, true),
            SubmitDisposition::SubmitActive
        );
    }
}
