//! Safe Rust logic for `src/ports/SkLog_android.cpp`.
//!
//! Maps `SkLogPriority` to Android NDK `android_LogPriority`, applies the
//! `SK_IN_RENDERENGINE` warning promotion rule, and determines stdout echo.

/// Matches `enum class SkLogPriority : int` in `include/private/SkLogPriority.h`.
pub const SK_LOG_PRIORITY_ERROR: i32 = 0;
pub const SK_LOG_PRIORITY_WARNING: i32 = 1;
pub const SK_LOG_PRIORITY_INFO: i32 = 2;
pub const SK_LOG_PRIORITY_DEBUG: i32 = 3;

/// Matches `<android/log.h>` `android_LogPriority` values.
pub const ANDROID_LOG_DEBUG: i32 = 3;
pub const ANDROID_LOG_INFO: i32 = 4;
pub const ANDROID_LOG_WARN: i32 = 5;
pub const ANDROID_LOG_ERROR: i32 = 6;

/// Default log tag used by `SkLog_android.cpp`.
pub const SKIA_ANDROID_LOG_TAG: &str = "skia";

/// Result of planning an Android log dispatch.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct LogDispatchPlan {
    pub echo_to_stdout: bool,
    pub android_priority: i32,
}

/// Maps `SkLogPriority` (as `i32`) to an Android log priority, honoring
/// `SK_IN_RENDERENGINE` when `in_render_engine` is true.
pub fn map_log_priority(mut priority: i32, in_render_engine: bool) -> i32 {
    // Forces all Info and Debug logs to show as warnings in Android's RenderEngine.
    if in_render_engine && priority > SK_LOG_PRIORITY_WARNING {
        priority = SK_LOG_PRIORITY_WARNING;
    }

    match priority {
        SK_LOG_PRIORITY_ERROR => ANDROID_LOG_ERROR,
        SK_LOG_PRIORITY_WARNING => ANDROID_LOG_WARN,
        SK_LOG_PRIORITY_INFO => ANDROID_LOG_INFO,
        SK_LOG_PRIORITY_DEBUG => ANDROID_LOG_DEBUG,
        _ => ANDROID_LOG_DEBUG,
    }
}

/// Plans the full Android log dispatch step.
pub fn plan_log_dispatch(
    priority: i32,
    debug_to_stdout: bool,
    in_render_engine: bool,
) -> LogDispatchPlan {
    LogDispatchPlan {
        echo_to_stdout: debug_to_stdout,
        android_priority: map_log_priority(priority, in_render_engine),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_standard_priorities() {
        assert_eq!(map_log_priority(SK_LOG_PRIORITY_ERROR, false), ANDROID_LOG_ERROR);
        assert_eq!(map_log_priority(SK_LOG_PRIORITY_WARNING, false), ANDROID_LOG_WARN);
        assert_eq!(map_log_priority(SK_LOG_PRIORITY_INFO, false), ANDROID_LOG_INFO);
        assert_eq!(map_log_priority(SK_LOG_PRIORITY_DEBUG, false), ANDROID_LOG_DEBUG);
        assert_eq!(map_log_priority(99, false), ANDROID_LOG_DEBUG);
        assert_eq!(map_log_priority(-1, false), ANDROID_LOG_DEBUG);
    }

    #[test]
    fn render_engine_promotes_info_and_debug_to_warn() {
        assert_eq!(map_log_priority(SK_LOG_PRIORITY_ERROR, true), ANDROID_LOG_ERROR);
        assert_eq!(map_log_priority(SK_LOG_PRIORITY_WARNING, true), ANDROID_LOG_WARN);
        assert_eq!(map_log_priority(SK_LOG_PRIORITY_INFO, true), ANDROID_LOG_WARN);
        assert_eq!(map_log_priority(SK_LOG_PRIORITY_DEBUG, true), ANDROID_LOG_WARN);
        assert_eq!(map_log_priority(42, true), ANDROID_LOG_WARN);
    }

    #[test]
    fn plan_preserves_stdout_flag() {
        let p = plan_log_dispatch(SK_LOG_PRIORITY_INFO, true, true);
        assert!(p.echo_to_stdout);
        assert_eq!(p.android_priority, ANDROID_LOG_WARN);

        let p2 = plan_log_dispatch(SK_LOG_PRIORITY_DEBUG, false, false);
        assert!(!p2.echo_to_stdout);
        assert_eq!(p2.android_priority, ANDROID_LOG_DEBUG);
    }
}
