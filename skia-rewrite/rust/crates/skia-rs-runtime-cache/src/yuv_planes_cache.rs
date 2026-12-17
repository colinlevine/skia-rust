//! Safe Rust port of `src/core/SkYUVPlanesCache.cpp` helpers and model.
//!
//! Provides key construction, category & byte accounting helpers, and a pure-Rust
//! `YuvPlanesCache` model layered over `ResourceCache` and `CachedDataState` so
//! YUV plane lookup, insertion, stale discardable eviction, and bitmap sharedID
//! purging are verified directly in unit tests.

use crate::resource_cache::{ResourceCache, ResourceKey};

/// Diagnostic category string matching `YUVPlanesRec::getCategory()`.
pub const YUV_PLANES_CATEGORY: &str = "yuv-planes";

/// Namespace identifier used by pure-Rust `YuvPlanesCache` keys.
const YUV_PLANES_NAMESPACE: u64 = 0x5955_5650_4C41_4E45; // "YUVPLANE"

/// Computes the reported `bytesUsed()` for a `YUVPlanesRec`:
/// `sizeof(YUVPlanesRec) + data->size()`.
#[inline]
pub const fn yuv_planes_rec_bytes_used(rec_struct_size: usize, cached_data_size: usize) -> usize {
    rec_struct_size.saturating_add(cached_data_size)
}

/// Computes the `SkResourceCache::Key` word representation for a YUV planes entry.
#[inline]
pub fn make_yuv_planes_key(gen_id: u32, shared_id: u64) -> ResourceKey {
    ResourceKey::build(YUV_PLANES_NAMESPACE, shared_id, &[gen_id])
}

/// Pure-Rust typed YUV planes cache record for standalone verification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YuvPlanesEntry<P> {
    pub gen_id: u32,
    pub data_size: usize,
    pub pixmaps: P,
    pub data_alive: bool,
}

/// Pure-Rust `SkYUVPlanesCache` model backed by `ResourceCache`.
pub struct YuvPlanesCacheModel<P: Clone> {
    cache: ResourceCache,
    entries: Vec<Option<YuvPlanesEntry<P>>>,
}

impl<P: Clone> YuvPlanesCacheModel<P> {
    pub fn new(byte_limit: usize) -> Self {
        Self {
            cache: ResourceCache::new_byte_limit(byte_limit),
            entries: Vec::new(),
        }
    }

    pub fn add(&mut self, gen_id: u32, shared_id: u64, data_size: usize, pixmaps: P) -> usize {
        let key = make_yuv_planes_key(gen_id, shared_id);
        let id = self.entries.len();
        self.entries.push(Some(YuvPlanesEntry {
            gen_id,
            data_size,
            pixmaps,
            data_alive: true,
        }));
        let bytes = yuv_planes_rec_bytes_used(std::mem::size_of::<YuvPlanesEntry<P>>(), data_size);
        let entries_ptr = &mut self.entries;
        self.cache.add(
            key.as_words(),
            shared_id,
            bytes,
            id,
            |_| true,
            |_| {},
            |del_id| {
                entries_ptr[del_id] = None;
            },
        );
        id
    }

    /// Marks an entry's backing discardable data as purged (simulating
    /// `tmpData->data() == nullptr` in `YUVPlanesRec::Visitor`).
    pub fn mark_purged(&mut self, entry_id: usize) {
        if let Some(Some(entry)) = self.entries.get_mut(entry_id) {
            entry.data_alive = false;
        }
    }

    pub fn find(&mut self, gen_id: u32, shared_id: u64) -> Option<P> {
        let key = make_yuv_planes_key(gen_id, shared_id);
        let mut out: Option<P> = None;
        let mut deleted_id: Option<usize> = None;
        let entries = &self.entries;
        let ok = self.cache.find(
            key.as_words(),
            |id| {
                if let Some(entry) = &entries[id] {
                    if entry.data_alive {
                        out = Some(entry.pixmaps.clone());
                        return true;
                    }
                }
                false
            },
            |_| true,
            |del_id| {
                deleted_id = Some(del_id);
            },
        );
        if let Some(del_id) = deleted_id {
            self.entries[del_id] = None;
        }
        if ok {
            out
        } else {
            None
        }
    }

    pub fn purge_shared_id(&mut self, shared_id: u64) {
        let entries = &mut self.entries;
        self.cache.purge_shared_id(
            shared_id,
            |_| true,
            |del_id| {
                entries[del_id] = None;
            },
        );
    }

    pub fn purge_all(&mut self) {
        let entries = &mut self.entries;
        self.cache.purge_as_needed(
            true,
            |_| true,
            |del_id| {
                entries[del_id] = None;
            },
        );
    }

    pub fn count(&self) -> i32 {
        self.cache.count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yuv_planes_add_find_stale_evict_and_purge() {
        let mut yuv = YuvPlanesCacheModel::<[u32; 3]>::new(4096);
        let gen_id = 1234_5678u32;
        let shared_id = 0x0001_0000_0000_0000u64 | (gen_id as u64);

        assert!(yuv.find(gen_id, shared_id).is_none());

        let id = yuv.add(gen_id, shared_id, 256, [25, 9, 9]);
        assert_eq!(yuv.count(), 1);
        assert_eq!(yuv.find(gen_id, shared_id), Some([25, 9, 9]));

        // Simulate discardable memory purge -> visitor returns false -> stale record removed.
        yuv.mark_purged(id);
        assert!(yuv.find(gen_id, shared_id).is_none());
        assert_eq!(yuv.count(), 0);

        // Re-add and purge by sharedID.
        yuv.add(gen_id, shared_id, 256, [25, 9, 9]);
        assert_eq!(yuv.count(), 1);
        yuv.purge_shared_id(shared_id);
        assert_eq!(yuv.count(), 0);

        // Re-add and purge_all.
        yuv.add(gen_id, shared_id, 256, [25, 9, 9]);
        yuv.purge_all();
        assert_eq!(yuv.count(), 0);
    }
}
