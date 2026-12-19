//! Safe Rust port of `src/gpu/graphite/ProxyCache.cpp` and `src/gpu/graphite/ProxyCache.h`.

use std::collections::HashMap;

use crate::resource_cache::{FxBuildHasher, KeyWords};

/// Exact port of `make_bitmap_key` payload construction in `ProxyCache.cpp`.
/// Computes `[gen_id, left, top, right, bottom]` where `subset = MakePtSize(origin, dims)`.
#[inline]
pub const fn make_bitmap_key_words(
    gen_id: u32,
    origin_x: i32,
    origin_y: i32,
    width: i32,
    height: i32,
) -> [u32; 5] {
    let left = origin_x;
    let top = origin_y;
    let right = origin_x.wrapping_add(width);
    let bottom = origin_y.wrapping_add(height);
    [gen_id, left as u32, top as u32, right as u32, bottom as u32]
}

/// Exact port of `label.empty() ? key.tag() : label` in `ProxyCache::findOrCreateCacheEntry`.
#[inline]
pub fn select_proxy_label<'a>(label: &'a str, key_tag: &'a str) -> &'a str {
    if label.is_empty() {
        key_tag
    } else {
        label
    }
}

/// Exact port of `const bool addListener = !bitmap.pixelRef()->unique();`.
#[inline]
pub const fn should_add_bitmap_listener(pixel_ref_unique: bool) -> bool {
    !pixel_ref_unique
}

/// Exact port of `ProxyCache::purgeProxiesNotUsedSince` predicate.
#[inline]
pub const fn should_purge_proxy_resource(
    has_resource: bool,
    last_access_ns: u64,
    has_purge_time: bool,
    purge_time_ns: u64,
) -> bool {
    has_resource && (!has_purge_time || last_access_ns < purge_time_ns)
}

/// Pure safe Rust model of `ProxyCache` entry table for unit testing & bookkeeping.
#[derive(Default, Debug)]
pub struct ProxyCacheTable {
    entries: HashMap<KeyWords, (usize, bool), FxBuildHasher>, // key -> (proxy_handle, has_listener)
}

impl ProxyCacheTable {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn count(&self) -> usize {
        self.entries.len()
    }

    pub fn find(&self, key: &KeyWords) -> Option<usize> {
        self.entries.get(key).map(|&(h, _)| h)
    }

    pub fn insert(&mut self, key: KeyWords, proxy_handle: usize, has_listener: bool) {
        self.entries.insert(key, (proxy_handle, has_listener));
    }

    pub fn remove(&mut self, key: &KeyWords) -> Option<(usize, bool)> {
        self.entries.remove(key)
    }

    pub fn purge_all(&mut self) -> Vec<(usize, bool)> {
        self.entries.drain().map(|(_, v)| v).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_key_and_predicates() {
        let words = make_bitmap_key_words(42, 10, 20, 64, 32);
        assert_eq!(words, [42, 10, 20, 74, 52]);
        assert_eq!(select_proxy_label("", "ProxyCache"), "ProxyCache");
        assert_eq!(select_proxy_label("CustomLabel", "ProxyCache"), "CustomLabel");
        assert!(should_add_bitmap_listener(false));
        assert!(!should_add_bitmap_listener(true));
        assert!(should_purge_proxy_resource(true, 100, true, 200));
        assert!(!should_purge_proxy_resource(true, 200, true, 200));
        assert!(should_purge_proxy_resource(true, 200, false, 0));
        assert!(!should_purge_proxy_resource(false, 100, false, 0));
    }

    #[test]
    fn proxy_cache_table_ops() {
        let mut table = ProxyCacheTable::new();
        let k = KeyWords::from_raw(&[1, 2, 3]);
        assert_eq!(table.count(), 0);
        table.insert(k.clone(), 0x1000, true);
        assert_eq!(table.count(), 1);
        assert_eq!(table.find(&k), Some(0x1000));
        assert_eq!(table.remove(&k), Some((0x1000, true)));
        assert_eq!(table.count(), 0);
    }
}
