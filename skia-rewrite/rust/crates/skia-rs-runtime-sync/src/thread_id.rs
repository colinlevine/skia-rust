//! Unique per-thread identifier matching `src/core/SkThreadID.cpp`.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicI64, Ordering};

/// Sentinel invalid thread ID matching `kIllegalThreadID` in `SkThreadID.h`.
pub const ILLEGAL_THREAD_ID: i64 = 0;

static NEXT_THREAD_ID: AtomicI64 = AtomicI64::new(1);

thread_local! {
    static CURRENT_THREAD_ID: i64 = {
        loop {
            let id = NEXT_THREAD_ID.fetch_add(1, Ordering::Relaxed);
            if id != ILLEGAL_THREAD_ID {
                break id;
            }
        }
    };
}

/// Returns a stable, unique, non-zero `i64` identifier for the calling thread.
///
/// Safe during TLS destruction via fallback to hashing `std::thread::current().id()`.
#[inline]
pub fn current_thread_id() -> i64 {
    CURRENT_THREAD_ID.try_with(|&id| id).unwrap_or_else(|_| {
        let mut hasher = DefaultHasher::new();
        std::thread::current().id().hash(&mut hasher);
        let raw = hasher.finish() as i64;
        if raw == ILLEGAL_THREAD_ID {
            1
        } else {
            raw
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use std::thread;

    #[test]
    fn thread_id_is_nonzero_and_stable() {
        let a = current_thread_id();
        let b = current_thread_id();
        assert_ne!(a, ILLEGAL_THREAD_ID);
        assert_eq!(a, b);
    }

    #[test]
    fn distinct_threads_get_distinct_ids() {
        let main_id = current_thread_id();
        let handles: Vec<_> = (0..16)
            .map(|_| {
                thread::spawn(|| {
                    let id1 = current_thread_id();
                    let id2 = current_thread_id();
                    assert_eq!(id1, id2);
                    assert_ne!(id1, ILLEGAL_THREAD_ID);
                    id1
                })
            })
            .collect();

        let mut seen = HashSet::new();
        seen.insert(main_id);
        for h in handles {
            let id = h.join().unwrap();
            assert!(seen.insert(id), "duplicate thread ID {id}");
        }
        assert_eq!(seen.len(), 17);
    }
}
