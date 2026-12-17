//! Pure-Rust logic for:
//! - `src/utils/SkEventTracer.cpp`
//! - `src/core/SkATrace.cpp`

use std::sync::atomic::{AtomicUsize, Ordering};

// Trace event phase constants matching `include/utils/SkTraceEventPhase.h`.
pub const TRACE_EVENT_PHASE_BEGIN: u8 = b'B';
pub const TRACE_EVENT_PHASE_END: u8 = b'E';
pub const TRACE_EVENT_PHASE_COMPLETE: u8 = b'X';
pub const TRACE_EVENT_PHASE_INSTANT: u8 = b'I';
pub const TRACE_EVENT_PHASE_ASYNC_BEGIN: u8 = b'S';
pub const TRACE_EVENT_PHASE_ASYNC_END: u8 = b'F';
pub const TRACE_EVENT_PHASE_COUNTER: u8 = b'C';
pub const TRACE_EVENT_PHASE_CREATE_OBJECT: u8 = b'N';
pub const TRACE_EVENT_PHASE_SNAPSHOT_OBJECT: u8 = b'O';
pub const TRACE_EVENT_PHASE_DELETE_OBJECT: u8 = b'D';

// Category group enabled flags matching `SkEventTracer::CategoryGroupEnabledFlags`.
pub const CATEGORY_ENABLED_FOR_RECORDING: u8 = 1 << 0;
pub const CATEGORY_ENABLED_FOR_MONITORING: u8 = 1 << 1;
pub const CATEGORY_ENABLED_FOR_EVENT_CALLBACK: u8 = 1 << 2;

/// Static disabled category flag returned by `SkDefaultEventTracer::getCategoryGroupEnabled`.
pub static DEFAULT_CATEGORY_ENABLED_FLAG: u8 = 0;

/// Static NUL-terminated category group name returned by `SkDefaultEventTracer::getCategoryGroupName`.
pub static DEFAULT_CATEGORY_GROUP_NAME: &[u8] = b"stub\0";

/// Static enabled category flag returned by `SkATrace::getCategoryGroupEnabled`.
pub static ATRACE_CATEGORY_ENABLED_FLAG: u8 = CATEGORY_ENABLED_FOR_RECORDING;

/// Action bitmask returned by [`atrace_add_event_actions`].
pub const ATRACE_ACTION_NONE: u8 = 0;
pub const ATRACE_ACTION_BEGIN_SECTION: u8 = 1 << 0;
pub const ATRACE_ACTION_END_SECTION: u8 = 1 << 1;

/// Lock-free one-shot registry for the user-installed `SkEventTracer*`.
///
/// Mirrors `gUserTracer` in `src/utils/SkEventTracer.cpp`:
/// - `set_instance(token)` installs `token` via CAS from `0`.
/// - `get_instance()` returns the stored user token (`0` if unset, in which
///   case the C++ bridge falls back to `SkDefaultEventTracer`).
pub struct EventTracerRegistry {
    user_tracer: AtomicUsize,
}

impl Default for EventTracerRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl EventTracerRegistry {
    pub const fn new() -> Self {
        Self {
            user_tracer: AtomicUsize::new(0),
        }
    }

    #[inline]
    pub fn set_instance(&self, token: usize) -> bool {
        self.user_tracer
            .compare_exchange(0, token, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    #[inline]
    pub fn get_instance(&self) -> usize {
        self.user_tracer.load(Ordering::Acquire)
    }
}

/// Process-global `SkEventTracer` user-instance registry.
pub static GLOBAL_EVENT_TRACER: EventTracerRegistry = EventTracerRegistry::new();

/// Computes the ATrace section actions for `SkATrace::addTraceEvent`, matching
/// `src/core/SkATrace.cpp` lines 48-58:
///
/// - If `!is_enabled` -> `ATRACE_ACTION_NONE`.
/// - `TRACE_EVENT_PHASE_COMPLETE` (`'X'`) -> `ATRACE_ACTION_BEGIN_SECTION`.
/// - `TRACE_EVENT_PHASE_INSTANT` (`'I'`) -> `ATRACE_ACTION_BEGIN_SECTION | ATRACE_ACTION_END_SECTION`.
/// - Any other phase -> `ATRACE_ACTION_NONE`.
#[inline]
pub const fn atrace_add_event_actions(is_enabled: bool, phase: u8) -> u8 {
    if !is_enabled {
        return ATRACE_ACTION_NONE;
    }
    let mut actions = ATRACE_ACTION_NONE;
    if phase == TRACE_EVENT_PHASE_COMPLETE || phase == TRACE_EVENT_PHASE_INSTANT {
        actions |= ATRACE_ACTION_BEGIN_SECTION;
    }
    if phase == TRACE_EVENT_PHASE_INSTANT {
        actions |= ATRACE_ACTION_END_SECTION;
    }
    actions
}

/// Returns whether `SkATrace::updateTraceEventDuration` should call
/// `fEndSection()`, matching `src/core/SkATrace.cpp` lines 65-67.
#[inline]
pub const fn atrace_should_end_section(is_enabled: bool) -> bool {
    is_enabled
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_tracer_registry_set_once() {
        let reg = EventTracerRegistry::new();
        assert_eq!(reg.get_instance(), 0);
        assert!(reg.set_instance(0));
        assert!(reg.set_instance(0xDEAD_BEEF));
        assert_eq!(reg.get_instance(), 0xDEAD_BEEF);
        assert!(!reg.set_instance(0xCAFE_BABE));
        assert!(!reg.set_instance(0));
        assert_eq!(reg.get_instance(), 0xDEAD_BEEF);
    }

    #[test]
    fn atrace_phase_dispatch_matches_cpp() {
        // Disabled -> always none
        assert_eq!(
            atrace_add_event_actions(false, TRACE_EVENT_PHASE_COMPLETE),
            ATRACE_ACTION_NONE
        );
        assert_eq!(
            atrace_add_event_actions(false, TRACE_EVENT_PHASE_INSTANT),
            ATRACE_ACTION_NONE
        );
        assert!(!atrace_should_end_section(false));

        // Enabled
        assert_eq!(
            atrace_add_event_actions(true, TRACE_EVENT_PHASE_COMPLETE),
            ATRACE_ACTION_BEGIN_SECTION
        );
        assert_eq!(
            atrace_add_event_actions(true, TRACE_EVENT_PHASE_INSTANT),
            ATRACE_ACTION_BEGIN_SECTION | ATRACE_ACTION_END_SECTION
        );
        for other in [
            TRACE_EVENT_PHASE_BEGIN,
            TRACE_EVENT_PHASE_END,
            TRACE_EVENT_PHASE_ASYNC_BEGIN,
            TRACE_EVENT_PHASE_ASYNC_END,
            TRACE_EVENT_PHASE_COUNTER,
            TRACE_EVENT_PHASE_CREATE_OBJECT,
            TRACE_EVENT_PHASE_SNAPSHOT_OBJECT,
            TRACE_EVENT_PHASE_DELETE_OBJECT,
        ] {
            assert_eq!(atrace_add_event_actions(true, other), ATRACE_ACTION_NONE);
        }
        assert!(atrace_should_end_section(true));
    }

    #[test]
    fn static_category_flags_and_names() {
        assert_eq!(DEFAULT_CATEGORY_ENABLED_FLAG, 0);
        assert_eq!(DEFAULT_CATEGORY_GROUP_NAME, b"stub\0");
        assert_eq!(ATRACE_CATEGORY_ENABLED_FLAG, CATEGORY_ENABLED_FOR_RECORDING);
        assert_eq!(ATRACE_CATEGORY_ENABLED_FLAG, 1);
    }
}
