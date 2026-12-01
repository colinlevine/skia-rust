#![forbid(unsafe_code)]

//! Port of `src/text/gpu/TextBlobRedrawCoordinator.cpp`.
//!
//! Three-tier GPU text blob cache (blob uniqueID -> `TextBlob::Key` linear list
//! -> LRU eviction + budget tracking + stale blob message purging).

use crate::text_blob::TextBlobKey;
use skia_rs_geometry::{Matrix, Point};
use std::collections::HashMap;

/// Default memory budget matching `TextBlobRedrawCoordinator::kDefaultBudget` (4 MiB).
pub const DEFAULT_BUDGET: usize = 1 << 22;

/// Matches `SkShouldPostMessageToBus` for `PurgeBlobMessage`.
#[inline]
pub const fn should_post_purge_message(msg_context_id: u32, bus_unique_id: u32) -> bool {
    msg_context_id == bus_unique_id
}

/// Computes `positionMatrix = viewMatrix.preTranslate(origin.x, origin.y)`.
#[inline]
pub fn compute_position_matrix(view_matrix: &Matrix, origin: Point) -> Matrix {
    let mut m = *view_matrix;
    m.pre_translate(origin.x, origin.y);
    m
}

/// Returns true if the cache is currently over budget (`current_size > size_budget`).
#[inline]
pub const fn is_over_budget(current_size: usize, size_budget: usize) -> bool {
    current_size > size_budget
}

/// Returns true if an LRU eviction loop should remove `lru_blob_token`
/// (stops if budget satisfied or `lru_blob_token == protected_blob_token`).
#[inline]
pub const fn should_evict_lru_blob(
    current_size: usize,
    size_budget: usize,
    lru_blob_token: usize,
    protected_blob_token: usize,
) -> bool {
    current_size > size_budget && lru_blob_token != 0 && lru_blob_token != protected_blob_token
}

/// Stale-blob purge message matching `TextBlobRedrawCoordinator::PurgeBlobMessage`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct PurgeBlobMessage {
    pub blob_id: u32,
    pub context_id: u32,
}

#[derive(Debug)]
struct CachedBlobNode<V> {
    key: TextBlobKey,
    value: V,
    size: usize,
    prev: Option<usize>,
    next: Option<usize>,
}

/// Pure safe Rust model of `sktext::gpu::TextBlobRedrawCoordinator`'s cache
/// (ID map -> per-ID entry list + doubly-linked LRU + budget & stale-message eviction).
#[derive(Debug)]
pub struct TextBlobCache<V> {
    nodes: Vec<Option<CachedBlobNode<V>>>,
    free_list: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
    by_id: HashMap<u32, Vec<usize>>,
    size_budget: usize,
    current_size: usize,
    message_bus_id: u32,
}

impl<V> TextBlobCache<V> {
    pub fn new(message_bus_id: u32) -> Self {
        Self::with_budget(message_bus_id, DEFAULT_BUDGET)
    }

    pub fn with_budget(message_bus_id: u32, size_budget: usize) -> Self {
        Self {
            nodes: Vec::new(),
            free_list: Vec::new(),
            head: None,
            tail: None,
            by_id: HashMap::new(),
            size_budget,
            current_size: 0,
            message_bus_id,
        }
    }

    #[inline]
    pub fn message_bus_id(&self) -> u32 {
        self.message_bus_id
    }

    #[inline]
    pub fn used_bytes(&self) -> usize {
        self.current_size
    }

    #[inline]
    pub fn is_over_budget(&self) -> bool {
        is_over_budget(self.current_size, self.size_budget)
    }

    pub fn set_budget(&mut self, budget: usize) {
        self.size_budget = budget;
        self.check_purge(None, &[]);
    }

    pub fn free_all(&mut self) {
        self.nodes.clear();
        self.free_list.clear();
        self.head = None;
        self.tail = None;
        self.by_id.clear();
        self.current_size = 0;
    }

    fn unlink(&mut self, slot: usize) {
        let (prev, next) = match self.nodes[slot].as_ref() {
            Some(n) => (n.prev, n.next),
            None => return,
        };
        if let Some(p) = prev {
            if let Some(pn) = self.nodes[p].as_mut() {
                pn.next = next;
            }
        } else {
            self.head = next;
        }
        if let Some(n) = next {
            if let Some(nn) = self.nodes[n].as_mut() {
                nn.prev = prev;
            }
        } else {
            self.tail = prev;
        }
        if let Some(cur) = self.nodes[slot].as_mut() {
            cur.prev = None;
            cur.next = None;
        }
    }

    fn push_head(&mut self, slot: usize) {
        let old_head = self.head;
        if let Some(cur) = self.nodes[slot].as_mut() {
            cur.prev = None;
            cur.next = old_head;
        }
        if let Some(h) = old_head {
            if let Some(hn) = self.nodes[h].as_mut() {
                hn.prev = Some(slot);
            }
        }
        if self.tail.is_none() {
            self.tail = Some(slot);
        }
        self.head = Some(slot);
    }

    /// Mirrors `TextBlobRedrawCoordinator::find(const TextBlob::Key&)`.
    /// Moves a matching entry to the head of the LRU list.
    pub fn find(&mut self, key: &TextBlobKey) -> Option<&V> {
        let slot = self.find_slot(key)?;
        if self.head != Some(slot) {
            self.unlink(slot);
            self.push_head(slot);
        }
        self.nodes[slot].as_ref().map(|n| &n.value)
    }

    fn find_slot(&self, key: &TextBlobKey) -> Option<usize> {
        let slots = self.by_id.get(&key.unique_id)?;
        for &slot in slots {
            if let Some(node) = self.nodes[slot].as_ref() {
                if node.key == *key {
                    return Some(slot);
                }
            }
        }
        None
    }

    /// Mirrors `TextBlobRedrawCoordinator::internalAdd` + `internalCheckPurge`.
    /// Returns the slot handle of either the existing or newly added entry.
    pub fn add_or_return_existing(
        &mut self,
        key: TextBlobKey,
        value: V,
        size: usize,
        pending_purges: &[PurgeBlobMessage],
    ) -> usize {
        let slot = if let Some(existing) = self.find_slot(&key) {
            existing
        } else {
            let slot = if let Some(reuse) = self.free_list.pop() {
                reuse
            } else {
                self.nodes.push(None);
                self.nodes.len() - 1
            };
            self.nodes[slot] = Some(CachedBlobNode {
                key,
                value,
                size,
                prev: None,
                next: None,
            });
            self.push_head(slot);
            self.current_size += size;
            self.by_id.entry(key.unique_id).or_default().push(slot);
            slot
        };

        self.check_purge(Some(slot), pending_purges);
        slot
    }

    pub fn remove_slot(&mut self, slot: usize) -> Option<V> {
        let key_id = self.nodes.get(slot)?.as_ref()?.key.unique_id;
        self.unlink(slot);
        let node = self.nodes[slot].take()?;
        self.current_size -= node.size;
        if let Some(list) = self.by_id.get_mut(&key_id) {
            if let Some(pos) = list.iter().position(|&s| s == slot) {
                list.swap_remove(pos);
            }
            if list.is_empty() {
                self.by_id.remove(&key_id);
            }
        }
        self.free_list.push(slot);
        Some(node.value)
    }

    /// Mirrors `TextBlobRedrawCoordinator::internalPurgeStaleBlobs`.
    pub fn purge_stale_blobs(&mut self, msgs: &[PurgeBlobMessage]) {
        for msg in msgs {
            if !should_post_purge_message(msg.context_id, self.message_bus_id) {
                continue;
            }
            if let Some(slots) = self.by_id.remove(&msg.blob_id) {
                for slot in slots {
                    self.unlink(slot);
                    if let Some(node) = self.nodes[slot].take() {
                        self.current_size -= node.size;
                    }
                    self.free_list.push(slot);
                }
            }
        }
    }

    /// Mirrors `TextBlobRedrawCoordinator::internalCheckPurge(TextBlob* blob)`.
    pub fn check_purge(&mut self, protected_slot: Option<usize>, msgs: &[PurgeBlobMessage]) {
        self.purge_stale_blobs(msgs);

        if self.current_size > self.size_budget {
            let mut cursor = self.tail;
            while self.current_size > self.size_budget {
                let Some(slot) = cursor else {
                    break;
                };
                if Some(slot) == protected_slot {
                    break;
                }
                let prev = self.nodes[slot].as_ref().and_then(|n| n.prev);
                self.remove_slot(slot);
                cursor = prev;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_for(id: u32) -> TextBlobKey {
        TextBlobKey {
            unique_id: id,
            canonical_color: 0xFF00_0000,
            frame_width: 0.0,
            miter_limit: 4.0,
            pixel_geometry: 0,
            blur_sigma: 0.0,
            blur_style: 0,
            scaler_context_flags: 0,
            position_matrix: Matrix::identity(),
            has_some_direct_subruns: false,
            has_blur: false,
            style: 0,
            join: 0,
        }
    }

    #[test]
    fn budget_eviction_and_lru_touch() {
        let mut cache = TextBlobCache::with_budget(7, 250);
        let k1 = key_for(1);
        let k2 = key_for(2);
        let k3 = key_for(3);

        cache.add_or_return_existing(k1, "blob1", 100, &[]);
        cache.add_or_return_existing(k2, "blob2", 100, &[]);
        // Touch k1 so k2 becomes LRU tail
        assert_eq!(cache.find(&k1), Some(&"blob1"));
        // Adding k3 (100) puts total at 300 > 250 -> evicts k2 (tail)
        cache.add_or_return_existing(k3, "blob3", 100, &[]);

        assert_eq!(cache.used_bytes(), 200);
        assert_eq!(cache.find(&k2), None);
        assert_eq!(cache.find(&k1), Some(&"blob1"));
        assert_eq!(cache.find(&k3), Some(&"blob3"));
    }

    #[test]
    fn stale_blob_messages_purged_by_context() {
        let mut cache = TextBlobCache::with_budget(99, 1024);
        cache.add_or_return_existing(key_for(10), "ten", 128, &[]);
        cache.add_or_return_existing(key_for(20), "twenty", 256, &[]);

        // Wrong context ID is ignored; matching context ID purges blob 10.
        cache.purge_stale_blobs(&[
            PurgeBlobMessage {
                blob_id: 20,
                context_id: 1,
            },
            PurgeBlobMessage {
                blob_id: 10,
                context_id: 99,
            },
        ]);
        assert_eq!(cache.find(&key_for(10)), None);
        assert_eq!(cache.find(&key_for(20)), Some(&"twenty"));
        assert_eq!(cache.used_bytes(), 256);
    }

    #[test]
    fn protected_blob_larger_than_budget_not_evicted() {
        let mut cache = TextBlobCache::with_budget(1, 50);
        cache.add_or_return_existing(key_for(1), "huge", 100, &[]);
        assert!(cache.is_over_budget());
        assert_eq!(cache.find(&key_for(1)), Some(&"huge"));
    }
}
