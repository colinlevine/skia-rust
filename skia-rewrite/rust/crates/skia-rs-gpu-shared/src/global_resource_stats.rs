//! Safe Rust port of `src/gpu/GlobalResourceStats.cpp` and `src/gpu/GlobalResourceStats.h`.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// Snapshot produced for `TRACE_COUNTER` reporting.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceStatsSnapshot {
    pub has_been_used: bool,
    pub total: usize,
    pub purgeable: usize,
    pub budgeted: usize,
    pub unbudgeted: usize,
    pub backend_tex: usize,
}

/// Thread-safe atomic GPU resource statistics tracker.
pub struct ResourceStatsTracker {
    has_been_used: AtomicBool,
    budgeted_bytes: AtomicUsize,
    purgeable_bytes: AtomicUsize,
    unbudgeted_bytes: AtomicUsize,
    backend_tex_bytes: AtomicUsize,
}

impl ResourceStatsTracker {
    pub const fn new() -> Self {
        Self {
            has_been_used: AtomicBool::new(false),
            budgeted_bytes: AtomicUsize::new(0),
            purgeable_bytes: AtomicUsize::new(0),
            unbudgeted_bytes: AtomicUsize::new(0),
            backend_tex_bytes: AtomicUsize::new(0),
        }
    }

    pub fn record_new_resource(&self, size: usize, budgeted: bool) {
        self.has_been_used.store(true, Ordering::SeqCst);
        if budgeted {
            self.budgeted_bytes.fetch_add(size, Ordering::SeqCst);
        } else {
            self.unbudgeted_bytes.fetch_add(size, Ordering::SeqCst);
        }
    }

    pub fn record_purge_resource(&self, size: usize) {
        self.has_been_used.store(true, Ordering::SeqCst);
        self.budgeted_bytes.fetch_sub(size, Ordering::SeqCst);
    }

    pub fn record_resource_budget_change(&self, size: usize, new_budget: bool) {
        self.has_been_used.store(true, Ordering::SeqCst);
        if new_budget {
            self.unbudgeted_bytes.fetch_sub(size, Ordering::SeqCst);
            self.budgeted_bytes.fetch_add(size, Ordering::SeqCst);
        } else {
            self.budgeted_bytes.fetch_sub(size, Ordering::SeqCst);
            self.unbudgeted_bytes.fetch_add(size, Ordering::SeqCst);
        }
    }

    pub fn record_resource_updated_size(&self, new_size: usize, old_size: usize, budgeted: bool) {
        self.has_been_used.store(true, Ordering::SeqCst);
        let counter = if budgeted {
            &self.budgeted_bytes
        } else {
            &self.unbudgeted_bytes
        };
        if old_size > new_size {
            counter.fetch_sub(old_size - new_size, Ordering::SeqCst);
        } else {
            counter.fetch_add(new_size - old_size, Ordering::SeqCst);
        }
    }

    pub fn record_resource_purgeable(&self, size: usize) {
        self.has_been_used.store(true, Ordering::SeqCst);
        self.purgeable_bytes.fetch_add(size, Ordering::SeqCst);
    }

    pub fn record_resource_nonpurgeable(&self, size: usize) {
        self.has_been_used.store(true, Ordering::SeqCst);
        self.purgeable_bytes.fetch_sub(size, Ordering::SeqCst);
    }

    pub fn record_create_backend_texture(&self, size: usize) {
        self.has_been_used.store(true, Ordering::SeqCst);
        self.backend_tex_bytes.fetch_add(size, Ordering::SeqCst);
    }

    pub fn record_delete_backend_texture(&self, size: usize) {
        self.has_been_used.store(true, Ordering::SeqCst);
        self.backend_tex_bytes.fetch_sub(size, Ordering::SeqCst);
    }

    pub fn snapshot(&self) -> ResourceStatsSnapshot {
        if !self.has_been_used.load(Ordering::SeqCst) {
            return ResourceStatsSnapshot::default();
        }
        let mut budgeted = self.budgeted_bytes.load(Ordering::SeqCst);
        let unbudgeted = self.unbudgeted_bytes.load(Ordering::SeqCst);
        let purgeable = self.purgeable_bytes.load(Ordering::SeqCst);
        let backend_tex = self.backend_tex_bytes.load(Ordering::SeqCst);

        if budgeted > purgeable {
            budgeted -= purgeable;
        } else {
            budgeted = 0;
        }
        let total = backend_tex
            .wrapping_add(unbudgeted)
            .wrapping_add(budgeted)
            .wrapping_add(purgeable);

        ResourceStatsSnapshot {
            has_been_used: true,
            total,
            purgeable,
            budgeted,
            unbudgeted,
            backend_tex,
        }
    }
}

static UNPROTECTED_STATS: ResourceStatsTracker = ResourceStatsTracker::new();
static PROTECTED_STATS: ResourceStatsTracker = ResourceStatsTracker::new();

#[inline]
pub fn singleton(is_protected: bool) -> &'static ResourceStatsTracker {
    if is_protected {
        &PROTECTED_STATS
    } else {
        &UNPROTECTED_STATS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_lifecycle() {
        let t = ResourceStatsTracker::new();
        assert!(!t.snapshot().has_been_used);

        t.record_new_resource(1000, true);
        t.record_new_resource(500, false);
        t.record_resource_purgeable(400);
        t.record_create_backend_texture(200);

        let s = t.snapshot();
        assert!(s.has_been_used);
        assert_eq!(s.budgeted, 600);
        assert_eq!(s.purgeable, 400);
        assert_eq!(s.unbudgeted, 500);
        assert_eq!(s.backend_tex, 200);
        assert_eq!(s.total, 1700);

        t.record_resource_nonpurgeable(400);
        t.record_resource_budget_change(500, true);
        t.record_resource_updated_size(1200, 1500, true);
        t.record_purge_resource(200);
        t.record_delete_backend_texture(200);

        let s2 = t.snapshot();
        assert_eq!(s2.budgeted, 1000);
        assert_eq!(s2.unbudgeted, 0);
        assert_eq!(s2.purgeable, 0);
        assert_eq!(s2.backend_tex, 0);
        assert_eq!(s2.total, 1000);
    }
}
