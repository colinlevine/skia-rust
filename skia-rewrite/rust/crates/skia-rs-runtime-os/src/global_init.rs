//! Pure-Rust once-guard and registration group tracker for
//! `src/ports/SkGlobalInitialization_default.cpp`.
//!
//! Coordinates one-time execution of `InitEffects()` and `InitImageFilters()`
//! across threads and records which flattenable registration groups have
//! completed.

use std::sync::{Condvar, Mutex};

/// Initialization phase corresponding to `SkFlattenable::PrivateInitializer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum InitPhase {
    Effects = 0,
    ImageFilters = 1,
}

impl InitPhase {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Effects),
            1 => Some(Self::ImageFilters),
            _ => None,
        }
    }
}

/// Registration groups within `InitEffects()` and `InitImageFilters()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum RegistrationGroup {
    Shaders = 0,
    ColorFilters = 1,
    Blenders = 2,
    RuntimeEffects = 3,
    MaskFilters = 4,
    PathEffects = 5,
    Misc = 6,
    ImageFilters = 7,
}

impl RegistrationGroup {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Shaders),
            1 => Some(Self::ColorFilters),
            2 => Some(Self::Blenders),
            3 => Some(Self::RuntimeEffects),
            4 => Some(Self::MaskFilters),
            5 => Some(Self::PathEffects),
            6 => Some(Self::Misc),
            7 => Some(Self::ImageFilters),
            _ => None,
        }
    }

    #[inline]
    pub const fn bit(self) -> u32 {
        1u32 << (self as u32)
    }
}

/// Mask of all 7 groups registered by `InitEffects()`.
pub const ALL_EFFECT_GROUPS_MASK: u32 = RegistrationGroup::Shaders.bit()
    | RegistrationGroup::ColorFilters.bit()
    | RegistrationGroup::Blenders.bit()
    | RegistrationGroup::RuntimeEffects.bit()
    | RegistrationGroup::MaskFilters.bit()
    | RegistrationGroup::PathEffects.bit()
    | RegistrationGroup::Misc.bit();

/// Mask of all groups registered by `InitImageFilters()`.
pub const ALL_IMAGE_FILTER_GROUPS_MASK: u32 = RegistrationGroup::ImageFilters.bit();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PhaseStatus {
    NotStarted,
    InProgress,
    Done,
}

struct TrackerInner {
    phases: [PhaseStatus; 2],
    completed_groups: u32,
}

/// Thread-safe once-guard and registration tracker for global flattenable
/// initialization.
pub struct GlobalInitTracker {
    state: Mutex<TrackerInner>,
    cond: Condvar,
}

impl Default for GlobalInitTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl GlobalInitTracker {
    pub const fn new() -> Self {
        Self {
            state: Mutex::new(TrackerInner {
                phases: [PhaseStatus::NotStarted; 2],
                completed_groups: 0,
            }),
            cond: Condvar::new(),
        }
    }

    /// Attempts to begin `phase`.
    ///
    /// - Returns `true` for the single thread that transitions `phase` from
    ///   `NotStarted` to `InProgress`. That thread MUST subsequently call
    ///   [`finish_phase`].
    /// - If another thread is currently executing `phase`, blocks until it
    ///   completes and then returns `false`.
    /// - If `phase` is already `Done`, returns `false` immediately.
    pub fn begin_phase(&self, phase: InitPhase) -> bool {
        let idx = phase as usize;
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match guard.phases[idx] {
                PhaseStatus::NotStarted => {
                    guard.phases[idx] = PhaseStatus::InProgress;
                    return true;
                }
                PhaseStatus::InProgress => {
                    guard = self.cond.wait(guard).unwrap_or_else(|e| e.into_inner());
                }
                PhaseStatus::Done => return false,
            }
        }
    }

    /// Records completion of a flattenable registration group.
    pub fn record_group(&self, group: RegistrationGroup) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.completed_groups |= group.bit();
    }

    /// Marks `phase` as completed and wakes any waiting threads.
    pub fn finish_phase(&self, phase: InitPhase) {
        let idx = phase as usize;
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.phases[idx] = PhaseStatus::Done;
        self.cond.notify_all();
    }

    /// Returns whether `phase` has finished initializing.
    pub fn is_phase_done(&self, phase: InitPhase) -> bool {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.phases[phase as usize] == PhaseStatus::Done
    }

    /// Returns the bitmask of completed [`RegistrationGroup`] values.
    pub fn completed_groups_mask(&self) -> u32 {
        let guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        guard.completed_groups
    }
}

/// Process-global flattenable initialization tracker.
pub static GLOBAL_INIT_TRACKER: GlobalInitTracker = GlobalInitTracker::new();

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::thread;

    #[test]
    fn phase_and_group_once_semantics() {
        let tracker = GlobalInitTracker::new();
        assert!(!tracker.is_phase_done(InitPhase::Effects));
        assert!(!tracker.is_phase_done(InitPhase::ImageFilters));
        assert_eq!(tracker.completed_groups_mask(), 0);

        assert!(tracker.begin_phase(InitPhase::Effects));
        for g in [
            RegistrationGroup::Shaders,
            RegistrationGroup::ColorFilters,
            RegistrationGroup::Blenders,
            RegistrationGroup::RuntimeEffects,
            RegistrationGroup::MaskFilters,
            RegistrationGroup::PathEffects,
            RegistrationGroup::Misc,
        ] {
            tracker.record_group(g);
        }
        tracker.finish_phase(InitPhase::Effects);

        assert!(tracker.is_phase_done(InitPhase::Effects));
        assert!(!tracker.is_phase_done(InitPhase::ImageFilters));
        assert_eq!(tracker.completed_groups_mask(), ALL_EFFECT_GROUPS_MASK);

        // Second call returns false immediately.
        assert!(!tracker.begin_phase(InitPhase::Effects));

        // ImageFilters phase is independent.
        assert!(tracker.begin_phase(InitPhase::ImageFilters));
        tracker.record_group(RegistrationGroup::ImageFilters);
        tracker.finish_phase(InitPhase::ImageFilters);

        assert!(tracker.is_phase_done(InitPhase::ImageFilters));
        assert_eq!(
            tracker.completed_groups_mask(),
            ALL_EFFECT_GROUPS_MASK | ALL_IMAGE_FILTER_GROUPS_MASK
        );
        assert!(!tracker.begin_phase(InitPhase::ImageFilters));
    }

    #[test]
    fn concurrent_threads_wait_until_winner_finishes() {
        let tracker = Arc::new(GlobalInitTracker::new());
        let run_count = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();

        for _ in 0..8 {
            let t = Arc::clone(&tracker);
            let c = Arc::clone(&run_count);
            handles.push(thread::spawn(move || {
                if t.begin_phase(InitPhase::Effects) {
                    c.fetch_add(1, Ordering::SeqCst);
                    t.record_group(RegistrationGroup::Shaders);
                    t.finish_phase(InitPhase::Effects);
                }
                // After begin_phase returns, the phase MUST be Done.
                assert!(t.is_phase_done(InitPhase::Effects));
                assert_ne!(t.completed_groups_mask() & RegistrationGroup::Shaders.bit(), 0);
            }));
        }

        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(run_count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn enum_roundtrip() {
        assert_eq!(InitPhase::from_u8(0), Some(InitPhase::Effects));
        assert_eq!(InitPhase::from_u8(1), Some(InitPhase::ImageFilters));
        assert_eq!(InitPhase::from_u8(2), None);

        for i in 0..=7u8 {
            assert!(RegistrationGroup::from_u8(i).is_some());
        }
        assert_eq!(RegistrationGroup::from_u8(8), None);
    }
}
