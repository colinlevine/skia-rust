//! Monotonic high-resolution clock matching `src/core/SkTime.cpp`.

use std::sync::OnceLock;
use std::time::Instant;

/// Base offset (1 second in nanoseconds) so `get_nsecs()` is always strictly positive.
const BASE_OFFSET_NSECS: f64 = 1e9;

static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();

/// Returns a monotonic timestamp in nanoseconds as `f64`, matching `SkTime::GetNSecs()`.
#[inline]
pub fn get_nsecs() -> f64 {
    let epoch = MONOTONIC_EPOCH.get_or_init(Instant::now);
    let elapsed = Instant::now().saturating_duration_since(*epoch);
    (elapsed.as_secs() as f64) * 1e9 + (elapsed.subsec_nanos() as f64) + BASE_OFFSET_NSECS
}

/// Returns a monotonic timestamp in milliseconds, matching `SkTime::GetMSecs()`.
#[inline]
pub fn get_msecs() -> f64 {
    get_nsecs() * 1e-6
}

/// Returns a monotonic timestamp in seconds, matching `SkTime::GetSecs()`.
#[inline]
pub fn get_secs() -> f64 {
    get_nsecs() * 1e-9
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn monotonic_and_positive() {
        let t0 = get_nsecs();
        assert!(t0 > 0.0);
        let t1 = get_nsecs();
        assert!(t1 >= t0);
        thread::sleep(Duration::from_millis(5));
        let t2 = get_nsecs();
        assert!(t2 > t1);
        let delta_ms = (t2 - t1) * 1e-6;
        assert!(delta_ms >= 3.0, "expected >=3ms sleep delta, got {delta_ms}ms");
    }

    #[test]
    fn secs_and_msecs_scaling() {
        let ns = get_nsecs();
        let ms = get_msecs();
        let s = get_secs();
        assert!(ms >= ns * 1e-6);
        assert!(s >= ms * 1e-3);
    }
}
