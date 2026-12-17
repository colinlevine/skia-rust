//! Pure-Rust logic for:
//! - `src/core/SkDebug.cpp`
//! - `src/core/SkLog.cpp`
//! - `src/ports/SkLog_stdio.cpp`
//! - `src/utils/SkLogHandler.cpp`

use std::io::{self, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Log severity levels matching `SkLogPriority` in `include/private/SkLogPriority.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(i32)]
pub enum LogPriority {
    Error = 0,
    Warning = 1,
    Info = 2,
    Debug = 3,
}

impl LogPriority {
    /// Converts a raw C++ `SkLogPriority` integer into `LogPriority`,
    /// defaulting unknown values to `Debug`.
    #[inline]
    pub const fn from_i32(value: i32) -> Self {
        match value {
            0 => Self::Error,
            1 => Self::Warning,
            2 => Self::Info,
            3 => Self::Debug,
            _ => Self::Debug,
        }
    }
}

/// Lock-free one-shot registry for `SkLogHandler` opaque pointer tokens.
///
/// Mirrors `SkLogHandler::SetInstance` / `GetInstance` in
/// `src/utils/SkLogHandler.cpp`:
/// - Slot starts at `0` (null).
/// - `set_instance(token)` uses `compare_exchange(0, token, AcqRel, Acquire)`.
///   - If slot is `0` and `token == 0`, CAS succeeds (slot remains `0`, returns
///     `true`), matching C++ `compare_exchange_strong(expected=nullptr, nullptr)`.
///   - Once a non-zero token is installed, all subsequent `set_instance` calls
///     fail and return `false`.
/// - `get_instance()` loads with `Acquire` ordering.
pub struct LogHandlerRegistry {
    slot: AtomicUsize,
}

impl Default for LogHandlerRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl LogHandlerRegistry {
    pub const fn new() -> Self {
        Self {
            slot: AtomicUsize::new(0),
        }
    }

    #[inline]
    pub fn set_instance(&self, token: usize) -> bool {
        self.slot
            .compare_exchange(0, token, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
    }

    #[inline]
    pub fn get_instance(&self) -> usize {
        self.slot.load(Ordering::Acquire)
    }
}

/// Process-global `SkLogHandler` registry.
pub static GLOBAL_LOG_HANDLER: LogHandlerRegistry = LogHandlerRegistry::new();

/// Writes a pre-formatted log payload to `writer` (exact bytes, no prefix or
/// trailing newline added, matching `vfprintf(stderr, format, args)` in
/// `src/ports/SkLog_stdio.cpp`).
pub fn write_log_to<W: Write>(_priority: LogPriority, message: &[u8], writer: &mut W) {
    if !message.is_empty() {
        let _ = writer.write_all(message);
    }
}

/// Writes a pre-formatted log payload directly to `stderr`.
pub fn write_log_stderr(priority: LogPriority, message: &[u8]) {
    let mut stderr = io::stderr();
    write_log_to(priority, message, &mut stderr);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_conversion_and_ordering() {
        assert_eq!(LogPriority::from_i32(0), LogPriority::Error);
        assert_eq!(LogPriority::from_i32(1), LogPriority::Warning);
        assert_eq!(LogPriority::from_i32(2), LogPriority::Info);
        assert_eq!(LogPriority::from_i32(3), LogPriority::Debug);
        assert_eq!(LogPriority::from_i32(99), LogPriority::Debug);

        assert!(LogPriority::Error < LogPriority::Warning);
        assert!(LogPriority::Warning < LogPriority::Info);
        assert!(LogPriority::Info < LogPriority::Debug);
    }

    #[test]
    fn log_handler_registry_set_once_semantics() {
        let reg = LogHandlerRegistry::new();
        assert_eq!(reg.get_instance(), 0);

        // Setting null while unset succeeds and leaves slot null (exact C++ CAS behavior).
        assert!(reg.set_instance(0));
        assert_eq!(reg.get_instance(), 0);

        // First non-null install succeeds.
        assert!(reg.set_instance(0x1234));
        assert_eq!(reg.get_instance(), 0x1234);

        // Second install (non-null or null) fails and leaves original handler intact.
        assert!(!reg.set_instance(0x5678));
        assert!(!reg.set_instance(0));
        assert_eq!(reg.get_instance(), 0x1234);
    }

    #[test]
    fn write_log_to_writes_exact_bytes() {
        let mut buf = Vec::new();
        write_log_to(LogPriority::Info, b"[skia] hello 42\n", &mut buf);
        write_log_to(LogPriority::Debug, b"", &mut buf);
        write_log_to(LogPriority::Error, b"raw-no-newline", &mut buf);
        assert_eq!(buf, b"[skia] hello 42\nraw-no-newline");
    }

    #[test]
    fn log_handler_registry_concurrent_set_instance() {
        use std::sync::Arc;
        use std::thread;

        let reg = Arc::new(LogHandlerRegistry::new());
        let mut handles = Vec::new();
        for id in 1usize..=8 {
            let r = Arc::clone(&reg);
            handles.push(thread::spawn(move || (id, r.set_instance(id * 0x100))));
        }

        let mut winners = Vec::new();
        for h in handles {
            let (id, won) = h.join().unwrap();
            if won {
                winners.push(id * 0x100);
            }
        }
        assert_eq!(winners.len(), 1);
        assert_eq!(reg.get_instance(), winners[0]);
    }
}
