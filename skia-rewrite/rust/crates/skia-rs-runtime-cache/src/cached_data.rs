//! Safe Rust port of `src/core/SkCachedData.cpp` state machine.
//!
//! Models the reference-count, cache-attachment, and lock/unlock transition
//! rules for `SkCachedData` (both malloc-backed and discardable-memory-backed),
//! plus debug invariant verification matching `SkCachedData::validate()`.

/// Core synchronization-protected state of an `SkCachedData` instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachedDataState {
    pub ref_cnt: i32,
    pub in_cache: bool,
    pub is_locked: bool,
}

/// Outcome of `CachedDataState::step_ref`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachedDataRefResult {
    /// True when `(old_ref_cnt == 1) && in_cache`: the caller must transition
    /// from unlocked to locked (`inMutexLock`) before exposing data.
    pub should_lock: bool,
    /// Diagnostic flag set if `from_cache` was true when already `in_cache`.
    pub already_in_cache: bool,
}

/// Outcome of `CachedDataState::step_unref`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachedDataUnrefResult {
    /// True when the backing storage must be unlocked (`inMutexUnlock`).
    pub should_unlock: bool,
    /// True when `ref_cnt` reached 0 and the `SkCachedData` must be deleted.
    pub should_delete: bool,
    /// Diagnostic flag set if `from_cache` was true when not `in_cache`.
    pub not_in_cache: bool,
}

/// Outcome of `CachedDataState::step_unlock`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CachedDataUnlockResult {
    /// True if the object was locked prior to this call (debug assertion check).
    pub was_locked: bool,
    /// True if a discardable-memory backing must have `unlock()` invoked
    /// (i.e. previous lock succeeded and `fData != nullptr`).
    pub should_unlock_discardable: bool,
}

impl Default for CachedDataState {
    fn default() -> Self {
        Self::new()
    }
}

impl CachedDataState {
    /// Initial state of a newly constructed `SkCachedData`:
    /// `fRefCnt = 1`, `fInCache = false`, `fIsLocked = true`.
    #[inline]
    pub const fn new() -> Self {
        Self {
            ref_cnt: 1,
            in_cache: false,
            is_locked: true,
        }
    }

    /// Computes the state transition for `SkCachedData::inMutexRef(bool fromCache)`.
    ///
    /// Note: does NOT mutate `is_locked` when `should_lock` is true — the
    /// caller invokes `step_lock()` (via `inMutexLock()`) so `inMutexLock()`
    /// sees `!is_locked` identically to upstream Skia.
    #[inline]
    pub fn step_ref(&mut self, from_cache: bool) -> CachedDataRefResult {
        let should_lock = (self.ref_cnt == 1) && self.in_cache;
        self.ref_cnt += 1;
        let mut already_in_cache = false;
        if from_cache {
            if self.in_cache {
                already_in_cache = true;
            }
            self.in_cache = true;
        }
        CachedDataRefResult {
            should_lock,
            already_in_cache,
        }
    }

    /// Computes the state transition for `SkCachedData::inMutexUnref(bool fromCache)`.
    ///
    /// Note: does NOT mutate `is_locked` when `should_unlock` is true — the
    /// caller invokes `step_unlock()` (via `inMutexUnlock()`) so `inMutexUnlock()`
    /// sees `is_locked == true` identically to upstream Skia.
    #[inline]
    pub fn step_unref(&mut self, from_cache: bool) -> CachedDataUnrefResult {
        self.ref_cnt -= 1;
        let should_unlock = match self.ref_cnt {
            0 => self.is_locked,
            1 => self.in_cache && !from_cache,
            _ => false,
        };
        let mut not_in_cache = false;
        if from_cache {
            if !self.in_cache {
                not_in_cache = true;
            }
            self.in_cache = false;
        }
        let should_delete = self.ref_cnt == 0;
        CachedDataUnrefResult {
            should_unlock,
            should_delete,
            not_in_cache,
        }
    }

    /// Transitions `is_locked` from `false` to `true` (matching `inMutexLock`).
    /// Returns `true` if the precondition `!is_locked` held.
    #[inline]
    pub fn step_lock(&mut self) -> bool {
        let valid = !self.is_locked;
        self.is_locked = true;
        valid
    }

    /// Transitions `is_locked` from `true` to `false` (matching `inMutexUnlock`).
    #[inline]
    pub fn step_unlock(&mut self, had_data: bool) -> CachedDataUnlockResult {
        let was_locked = self.is_locked;
        self.is_locked = false;
        CachedDataUnlockResult {
            was_locked,
            should_unlock_discardable: had_data,
        }
    }

    /// Verifies `SkCachedData::validate()` invariants.
    #[inline]
    pub fn validate(&self, is_malloc: bool, data_matches_malloc: bool, data_is_null: bool) -> bool {
        if self.is_locked {
            if !((self.in_cache && self.ref_cnt > 1) || !self.in_cache) {
                return false;
            }
            if is_malloc && !data_matches_malloc {
                return false;
            }
            true
        } else {
            ((self.in_cache && self.ref_cnt == 1) || (self.ref_cnt == 0)) && data_is_null
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sim_ref(state: &mut CachedDataState, from_cache: bool, has_data: &mut bool, lock_ok: bool) {
        let res = state.step_ref(from_cache);
        assert!(!res.already_in_cache);
        if res.should_lock {
            assert!(state.step_lock());
            *has_data = lock_ok;
        }
    }

    fn sim_unref(
        state: &mut CachedDataState,
        from_cache: bool,
        has_data: &mut bool,
        unlocked_dm: &mut usize,
    ) -> bool {
        let res = state.step_unref(from_cache);
        assert!(!res.not_in_cache);
        if res.should_unlock {
            let u = state.step_unlock(*has_data);
            assert!(u.was_locked);
            *has_data = false;
            if u.should_unlock_discardable {
                *unlocked_dm += 1;
            }
        }
        res.should_delete
    }

    #[test]
    fn client_as_last_owner_lifecycle() {
        // Mirrors Skia's DEF_TEST(CachedData) client-as-last-owner path.
        let mut s = CachedDataState::new();
        let mut has_data = true;
        let mut dm_unlocks = 0;

        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (1, false, true));
        assert!(s.validate(false, false, !has_data));

        sim_ref(&mut s, false, &mut has_data, true);
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (2, false, true));
        assert!(!sim_unref(&mut s, false, &mut has_data, &mut dm_unlocks));
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (1, false, true));

        // attachToCacheAndRef
        sim_ref(&mut s, true, &mut has_data, true);
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (2, true, true));

        // client unrefs -> only cache owns -> unlocks
        assert!(!sim_unref(&mut s, false, &mut has_data, &mut dm_unlocks));
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (1, true, false));
        assert_eq!(dm_unlocks, 1);
        assert!(s.validate(false, false, !has_data));

        // client refs again -> re-locks
        sim_ref(&mut s, false, &mut has_data, true);
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (2, true, true));
        assert!(has_data);

        // detachFromCacheAndUnref -> client is last owner, stays locked!
        assert!(!sim_unref(&mut s, true, &mut has_data, &mut dm_unlocks));
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (1, false, true));
        assert_eq!(dm_unlocks, 1);

        // client final unref -> unlocks and deletes
        assert!(sim_unref(&mut s, false, &mut has_data, &mut dm_unlocks));
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (0, false, false));
        assert_eq!(dm_unlocks, 2);
        assert!(s.validate(false, false, !has_data));
    }

    #[test]
    fn cache_as_last_owner_lifecycle() {
        // Mirrors Skia's DEF_TEST(CachedData) cache-as-last-owner path.
        let mut s = CachedDataState::new();
        let mut has_data = true;
        let mut dm_unlocks = 0;

        sim_ref(&mut s, true, &mut has_data, true);
        assert!(!sim_unref(&mut s, false, &mut has_data, &mut dm_unlocks));
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (1, true, false));
        assert_eq!(dm_unlocks, 1);

        // detachFromCacheAndUnref -> already unlocked, deletes without double-unlock!
        assert!(sim_unref(&mut s, true, &mut has_data, &mut dm_unlocks));
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (0, false, false));
        assert_eq!(dm_unlocks, 1);
        assert!(s.validate(false, false, !has_data));
    }

    #[test]
    fn purged_discardable_lock_failure_does_not_unlock_dm() {
        let mut s = CachedDataState::new();
        let mut has_data = true;
        let mut dm_unlocks = 0;

        sim_ref(&mut s, true, &mut has_data, true);
        assert!(!sim_unref(&mut s, false, &mut has_data, &mut dm_unlocks));
        assert_eq!(dm_unlocks, 1);

        // Re-lock fails (purged): is_locked becomes true, has_data stays false.
        sim_ref(&mut s, false, &mut has_data, false);
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (2, true, true));
        assert!(!has_data);
        assert!(s.validate(false, false, !has_data));

        // Client unrefs after seeing nullptr: unlocks state, but does NOT call dm->unlock()
        // because previous lock failed (`had_data == false`).
        assert!(!sim_unref(&mut s, false, &mut has_data, &mut dm_unlocks));
        assert_eq!((s.ref_cnt, s.in_cache, s.is_locked), (1, true, false));
        assert_eq!(dm_unlocks, 1);
    }

    #[test]
    fn malloc_validation_checks_pointer_match() {
        let s = CachedDataState::new();
        assert!(s.validate(true, true, false));
        assert!(!s.validate(true, false, false));
    }
}
