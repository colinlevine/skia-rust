//! Safe Rust implementation for `src/android/SkAndroidFrameworkTraceUtils.cpp`.
//!
//! Tracks Android framework tracing flags with `Acquire`/`Release` atomic semantics
//! and Perfetto one-time initialization gating.

use std::sync::atomic::{AtomicBool, Ordering};

/// Default value for `SkAndroidFrameworkTraceUtils::gEnableDetailedTracing`.
pub const DEFAULT_ENABLE_DETAILED_TRACING: bool = false;
/// Default value for `SkAndroidFrameworkTraceUtils::gUsePerfettoTrackEvents`.
pub const DEFAULT_USE_PERFETTO_TRACK_EVENTS: bool = false;

/// Atomic state mirror for `SkAndroidFrameworkTraceUtils`.
#[derive(Debug)]
pub struct AndroidTraceState {
    enable_detailed_tracing: AtomicBool,
    use_perfetto_track_events: AtomicBool,
}

impl Default for AndroidTraceState {
    fn default() -> Self {
        Self::new()
    }
}

impl AndroidTraceState {
    pub const fn new() -> Self {
        Self {
            enable_detailed_tracing: AtomicBool::new(DEFAULT_ENABLE_DETAILED_TRACING),
            use_perfetto_track_events: AtomicBool::new(DEFAULT_USE_PERFETTO_TRACK_EVENTS),
        }
    }

    pub fn set_enable_detailed_tracing(&self, enable: bool) {
        self.enable_detailed_tracing
            .store(enable, Ordering::Release);
    }

    pub fn get_enable_detailed_tracing(&self) -> bool {
        self.enable_detailed_tracing.load(Ordering::Acquire)
    }

    /// Evaluates whether `InitPerfetto()` should be invoked before storing the new flag.
    ///
    /// Returns `(supported, should_init_perfetto)` matching
    /// `SkAndroidFrameworkTraceUtils::SetUsePerfettoTrackEvents`.
    pub fn set_use_perfetto_track_events(
        &self,
        use_perfetto: bool,
        built_with_perfetto: bool,
    ) -> (bool, bool) {
        if !built_with_perfetto {
            return (false, false);
        }
        let prev = self.use_perfetto_track_events.load(Ordering::Acquire);
        let should_init = use_perfetto && !prev;
        self.use_perfetto_track_events
            .store(use_perfetto, Ordering::Release);
        (true, should_init)
    }

    pub fn get_use_perfetto_track_events(&self) -> bool {
        self.use_perfetto_track_events.load(Ordering::Acquire)
    }
}

/// Pure decision helper for whether `InitPerfetto()` is needed on a state transition.
pub const fn should_init_perfetto(
    desired_use_perfetto: bool,
    previous_use_perfetto: bool,
    built_with_perfetto: bool,
) -> bool {
    built_with_perfetto && desired_use_perfetto && !previous_use_perfetto
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_detailed_tracing() {
        let state = AndroidTraceState::new();
        assert!(!state.get_enable_detailed_tracing());
        assert!(!state.get_use_perfetto_track_events());

        state.set_enable_detailed_tracing(true);
        assert!(state.get_enable_detailed_tracing());
        state.set_enable_detailed_tracing(false);
        assert!(!state.get_enable_detailed_tracing());
    }

    #[test]
    fn perfetto_toggle_and_init_gating() {
        let state = AndroidTraceState::new();
        assert_eq!(state.set_use_perfetto_track_events(true, false), (false, false));
        assert!(!state.get_use_perfetto_track_events());

        // First enable triggers init.
        assert_eq!(state.set_use_perfetto_track_events(true, true), (true, true));
        assert!(state.get_use_perfetto_track_events());

        // Repeated enable does not re-trigger init.
        assert_eq!(state.set_use_perfetto_track_events(true, true), (true, false));

        // Disable does not trigger init.
        assert_eq!(state.set_use_perfetto_track_events(false, true), (true, false));
        assert!(!state.get_use_perfetto_track_events());

        // Re-enable triggers init again (matching C++ check `!gUsePerfettoTrackEvents.load()`).
        assert_eq!(state.set_use_perfetto_track_events(true, true), (true, true));
        assert!(should_init_perfetto(true, false, true));
        assert!(!should_init_perfetto(true, true, true));
        assert!(!should_init_perfetto(false, false, true));
        assert!(!should_init_perfetto(true, false, false));
    }
}
