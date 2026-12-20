//! Safe Rust port of `modules/skparagraph/src/ParagraphCache.cpp` and a reusable O(1) LRU cache.

use std::hash::{Hash, Hasher};

use crate::font_args::{FontArgs, PaletteOverride, VariationCoordinate};
use crate::fx_hash::{FxHashMap, FxHasher};
use crate::styles::{
    nearly_equal, shape_with_same_font, FontFeature, FontStyle, PlaceholderStyle, StrutStyle,
    TextStyleFontFields, SCALAR_NEARLY_ZERO,
};

/// Trait for cache keys providing a precomputed or fast hash value.
pub trait CacheKey: Eq {
    fn cache_hash(&self) -> u64;
}

struct LruNode<K, V> {
    key: K,
    value: V,
    hash: u64,
    prev: Option<usize>,
    next: Option<usize>,
    bucket_next: Option<usize>,
}

/// Safe O(1) LRU cache backed by a slot arena + doubly-linked index list + intrusive hash buckets.
///
/// Eviction removes the tail slot directly by arena index and stored hash, so it never relies
/// on re-hashing or re-comparing an evicted key. Intrusive bucket chaining eliminates per-bucket
/// `Vec<usize>` heap allocations, and `FxHashMap` avoids SipHash overhead.
pub struct LruCache<K, V> {
    max_entries: usize,
    nodes: Vec<Option<LruNode<K, V>>>,
    free_list: Vec<usize>,
    buckets: FxHashMap<u64, usize>,
    head: Option<usize>,
    tail: Option<usize>,
    len: usize,
}

impl<K: CacheKey, V> LruCache<K, V> {
    pub fn new(max_entries: usize) -> Self {
        Self {
            max_entries,
            nodes: Vec::new(),
            free_list: Vec::new(),
            buckets: FxHashMap::default(),
            head: None,
            tail: None,
            len: 0,
        }
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    fn find_slot_by(&self, hash: u64, eq: impl Fn(&K) -> bool) -> Option<usize> {
        let mut cur = self.buckets.get(&hash).copied();
        while let Some(slot) = cur {
            let node = self.nodes[slot].as_ref()?;
            if eq(&node.key) {
                return Some(slot);
            }
            cur = node.bucket_next;
        }
        None
    }

    #[inline]
    fn find_slot(&self, key: &K, hash: u64) -> Option<usize> {
        self.find_slot_by(hash, |k| k == key)
    }

    fn unlink(&mut self, slot: usize) {
        let (prev, next) = match &self.nodes[slot] {
            Some(n) => (n.prev, n.next),
            None => return,
        };
        if let Some(p) = prev {
            if let Some(pn) = &mut self.nodes[p] {
                pn.next = next;
            }
        } else {
            self.head = next;
        }
        if let Some(n) = next {
            if let Some(nn) = &mut self.nodes[n] {
                nn.prev = prev;
            }
        } else {
            self.tail = prev;
        }
        if let Some(node) = &mut self.nodes[slot] {
            node.prev = None;
            node.next = None;
        }
    }

    fn push_front(&mut self, slot: usize) {
        let old_head = self.head;
        if let Some(node) = &mut self.nodes[slot] {
            node.prev = None;
            node.next = old_head;
        }
        if let Some(h) = old_head {
            if let Some(hn) = &mut self.nodes[h] {
                hn.prev = Some(slot);
            }
        } else {
            self.tail = Some(slot);
        }
        self.head = Some(slot);
    }

    fn move_to_front(&mut self, slot: usize) {
        if self.head == Some(slot) {
            return;
        }
        self.unlink(slot);
        self.push_front(slot);
    }

    /// Zero-allocation borrowed lookup using a precomputed `hash` and key comparator.
    /// Promotes the matched entry to MRU position on hit.
    #[inline]
    pub fn find_by(&mut self, hash: u64, eq: impl Fn(&K) -> bool) -> Option<&V> {
        let slot = self.find_slot_by(hash, eq)?;
        self.move_to_front(slot);
        self.nodes[slot].as_ref().map(|n| &n.value)
    }

    /// Looks up `key`, moving the matched entry to MRU position on hit.
    pub fn find(&mut self, key: &K) -> Option<&V> {
        let hash = key.cache_hash();
        let slot = self.find_slot(key, hash)?;
        self.move_to_front(slot);
        self.nodes[slot].as_ref().map(|n| &n.value)
    }

    /// Inserts `(key, value)` if absent; if `key` already exists, moves it to MRU and returns
    /// `(existing_value_ref, None, false)`. If inserted, returns `(new_value_ref, evicted_value, true)`.
    pub fn insert_if_absent(&mut self, key: K, value: V) -> (&V, Option<V>, bool) {
        let hash = key.cache_hash();
        if let Some(slot) = self.find_slot(&key, hash) {
            self.move_to_front(slot);
            let val_ref = &self.nodes[slot].as_ref().unwrap().value;
            return (val_ref, None, false);
        }

        let mut evicted = None;
        if self.max_entries > 0 && self.len >= self.max_entries {
            if let Some(tail_slot) = self.tail {
                self.unlink(tail_slot);
                if let Some(old_node) = self.nodes[tail_slot].take() {
                    let old_hash = old_node.hash;
                    let old_next = old_node.bucket_next;
                    if let Some(&head_slot) = self.buckets.get(&old_hash) {
                        if head_slot == tail_slot {
                            if let Some(nxt) = old_next {
                                self.buckets.insert(old_hash, nxt);
                            } else {
                                self.buckets.remove(&old_hash);
                            }
                        } else {
                            let mut prev = head_slot;
                            while let Some(nxt) =
                                self.nodes[prev].as_ref().and_then(|n| n.bucket_next)
                            {
                                if nxt == tail_slot {
                                    if let Some(pn) = &mut self.nodes[prev] {
                                        pn.bucket_next = old_next;
                                    }
                                    break;
                                }
                                prev = nxt;
                            }
                        }
                    }
                    evicted = Some(old_node.value);
                }
                self.free_list.push(tail_slot);
                self.len -= 1;
            }
        }

        let old_bucket_head = self.buckets.get(&hash).copied();
        let slot = if let Some(reused) = self.free_list.pop() {
            self.nodes[reused] = Some(LruNode {
                key,
                value,
                hash,
                prev: None,
                next: None,
                bucket_next: old_bucket_head,
            });
            reused
        } else {
            let idx = self.nodes.len();
            self.nodes.push(Some(LruNode {
                key,
                value,
                hash,
                prev: None,
                next: None,
                bucket_next: old_bucket_head,
            }));
            idx
        };

        self.buckets.insert(hash, slot);
        self.push_front(slot);
        self.len += 1;

        let val_ref = &self.nodes[slot].as_ref().unwrap().value;
        (val_ref, evicted, true)
    }

    /// Clears all entries and returns their stored values so callers can release resources.
    pub fn reset(&mut self) -> Vec<V> {
        let mut drained = Vec::with_capacity(self.len);
        for slot in self.nodes.drain(..) {
            if let Some(node) = slot {
                drained.push(node.value);
            }
        }
        self.free_list.clear();
        self.buckets.clear();
        self.head = None;
        self.tail = None;
        self.len = 0;
        drained
    }
}

/// Exact port of `relax(SkScalar a)` from `ParagraphCache.cpp`.
/// Finite values are rounded to 1/4096 increments (matching `SK_ScalarNearlyZero`),
/// and every NaN maps to the canonical NaN bit pattern.
#[inline]
pub fn relax(a: f32) -> i32 {
    if a.is_finite() {
        let threshold = (1u32 << 12) as f32;
        let rounded = (a * threshold + 0.5).floor() / threshold;
        let normalized = if rounded == 0.0 { 0.0f32 } else { rounded };
        normalized.to_bits() as i32
    } else if a.is_nan() {
        f32::NAN.to_bits() as i32
    } else {
        a.to_bits() as i32
    }
}

/// Exact port of `ParagraphCacheKey::mix(uint32_t hash, uint32_t data)`.
#[inline]
pub fn mix_hash(mut hash: u32, data: u32) -> u32 {
    hash = hash.wrapping_add(data);
    hash = hash.wrapping_add(hash << 10);
    hash ^= hash >> 6;
    hash
}

#[inline]
pub fn good_hash_u32(v: u32) -> u32 {
    let mut x = v;
    x = x.wrapping_mul(0xcc9e_2d51);
    x = x.rotate_left(15);
    x = x.wrapping_mul(0x1b87_3593);
    x
}

#[inline]
pub fn good_hash_bytes(bytes: &[u8]) -> u32 {
    let mut h: u32 = 2166136261;
    for &b in bytes {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    h
}

#[inline]
pub fn good_hash_range(start: usize, end: usize) -> u32 {
    let mut h = good_hash_u32(start as u32);
    h = mix_hash(h, good_hash_u32(((start as u64) >> 32) as u32));
    h = mix_hash(h, good_hash_u32(end as u32));
    mix_hash(h, good_hash_u32(((end as u64) >> 32) as u32))
}

#[inline]
pub fn good_hash_font_style(fs: FontStyle) -> u32 {
    let mut h = good_hash_u32(fs.weight as u32);
    h = mix_hash(h, good_hash_u32(fs.width as u32));
    mix_hash(h, good_hash_u32(fs.slant as u32))
}

#[inline]
pub fn hash_font_args_u32(
    collection_index: i32,
    coords: &[VariationCoordinate],
    palette_index: i32,
    overrides: &[PaletteOverride],
) -> u32 {
    let mut hasher = FxHasher::new();
    collection_index.hash(&mut hasher);
    coords.hash(&mut hasher);
    palette_index.hash(&mut hasher);
    overrides.hash(&mut hasher);
    let v = hasher.finish();
    (v as u32) ^ ((v >> 32) as u32)
}

#[inline]
fn hash_opt_font_args(args: &Option<FontArgs>) -> u32 {
    match args {
        None => 0,
        Some(a) => hash_font_args_u32(
            a.collection_index,
            &a.coordinates,
            a.palette_index,
            &a.palette_overrides,
        ),
    }
}

/// Subset of `TextStyle` relevant to `ParagraphCacheKey` (`equalsByFonts` + `mixTextStyle`).
#[derive(Debug, Clone)]
pub struct CacheTextStyleKey {
    pub is_placeholder: bool,
    pub font_fields: TextStyleFontFields,
    pub font_features: Vec<FontFeature>,
    pub letter_spacing: f32,
    pub word_spacing: f32,
}

impl CacheTextStyleKey {
    pub fn equals_by_fonts(&self, other: &Self) -> bool {
        !self.is_placeholder
            && !other.is_placeholder
            && shape_with_same_font(&self.font_fields, &other.font_fields)
            && self.font_features == other.font_features
            && nearly_equal(self.letter_spacing, other.letter_spacing, SCALAR_NEARLY_ZERO)
            && nearly_equal(self.word_spacing, other.word_spacing, SCALAR_NEARLY_ZERO)
    }

    pub fn mix_into(&self, mut hash: u32) -> u32 {
        hash = mix_hash(hash, good_hash_u32(relax(self.letter_spacing) as u32));
        hash = mix_hash(hash, good_hash_u32(relax(self.word_spacing) as u32));
        hash = mix_hash(hash, good_hash_bytes(&self.font_fields.locale));
        hash = mix_hash(
            hash,
            good_hash_u32(relax(self.font_fields.effective_height) as u32),
        );
        hash = mix_hash(hash, good_hash_u32(self.font_fields.half_leading as u32));
        hash = mix_hash(
            hash,
            good_hash_u32(relax(self.font_fields.baseline_shift) as u32),
        );
        for ff in &self.font_fields.font_families {
            hash = mix_hash(hash, good_hash_bytes(ff));
        }
        for feat in &self.font_features {
            hash = mix_hash(hash, good_hash_u32(feat.value as u32));
            hash = mix_hash(hash, good_hash_bytes(&feat.name));
        }
        hash = mix_hash(hash, hash_opt_font_args(&self.font_fields.font_arguments));
        hash = mix_hash(hash, good_hash_font_style(self.font_fields.font_style));
        hash = mix_hash(
            hash,
            good_hash_u32(relax(self.font_fields.font_size) as u32),
        );
        hash = mix_hash(hash, good_hash_u32(self.font_fields.edging as u32));
        hash = mix_hash(hash, good_hash_u32(self.font_fields.hinting as u32));
        hash = mix_hash(hash, good_hash_u32(self.font_fields.subpixel as u32));
        hash
    }
}

/// Placeholder entry inside `ParagraphCacheKey`.
#[derive(Debug, Clone)]
pub struct CachePlaceholderKey {
    pub range_start: usize,
    pub range_end: usize,
    pub style: PlaceholderStyle,
    pub text_style: CacheTextStyleKey,
}

/// Styled text block entry inside `ParagraphCacheKey`.
#[derive(Debug, Clone)]
pub struct CacheBlockKey {
    pub range_start: usize,
    pub range_end: usize,
    pub style: CacheTextStyleKey,
}

/// Exact port of `ParagraphCacheKey` from `ParagraphCache.cpp`.
#[derive(Debug, Clone)]
pub struct ParagraphCacheKey {
    pub text: Vec<u8>,
    pub placeholders: Vec<CachePlaceholderKey>,
    pub text_styles: Vec<CacheBlockKey>,
    pub text_direction: u8,
    pub replace_tab_characters: bool,
    pub fake_missing_font_styles: bool,
    pub letter_spacing_by_css_spec: bool,
    pub strut_style: StrutStyle,
    pub hash: u32,
}

impl ParagraphCacheKey {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        text: Vec<u8>,
        placeholders: Vec<CachePlaceholderKey>,
        text_styles: Vec<CacheBlockKey>,
        text_direction: u8,
        replace_tab_characters: bool,
        fake_missing_font_styles: bool,
        letter_spacing_by_css_spec: bool,
        strut_style: StrutStyle,
    ) -> Self {
        let mut key = Self {
            text,
            placeholders,
            text_styles,
            text_direction,
            replace_tab_characters,
            fake_missing_font_styles,
            letter_spacing_by_css_spec,
            strut_style,
            hash: 0,
        };
        key.hash = key.compute_hash();
        key
    }

    pub fn compute_hash(&self) -> u32 {
        let mut hash: u32 = 0;
        for ph in &self.placeholders {
            if ph.range_end.saturating_sub(ph.range_start) == 0 {
                continue;
            }
            hash = mix_hash(hash, good_hash_range(ph.range_start, ph.range_end));
            hash = ph.text_style.mix_into(hash);
            hash = mix_hash(hash, good_hash_u32(relax(ph.style.height) as u32));
            hash = mix_hash(hash, good_hash_u32(relax(ph.style.width) as u32));
            hash = mix_hash(hash, good_hash_u32(ph.style.alignment as u32));
            hash = mix_hash(hash, good_hash_u32(ph.style.baseline as u32));
            if ph.style.alignment == crate::styles::PLACEHOLDER_ALIGNMENT_BASELINE {
                hash = mix_hash(hash, good_hash_u32(relax(ph.style.baseline_offset) as u32));
            }
        }

        for ts in &self.text_styles {
            if ts.style.is_placeholder {
                continue;
            }
            hash = ts.style.mix_into(hash);
            hash = mix_hash(hash, good_hash_range(ts.range_start, ts.range_end));
        }

        hash = mix_hash(hash, good_hash_u32(self.text_direction as u32));
        hash = mix_hash(
            hash,
            good_hash_u32(if self.replace_tab_characters { 1 } else { 0 }),
        );
        hash = mix_hash(
            hash,
            good_hash_u32(if self.fake_missing_font_styles { 1 } else { 0 }),
        );
        hash = mix_hash(
            hash,
            good_hash_u32(if self.letter_spacing_by_css_spec { 1 } else { 0 }),
        );

        if self.strut_style.enabled {
            hash = mix_hash(hash, good_hash_u32(relax(self.strut_style.height) as u32));
            hash = mix_hash(hash, good_hash_u32(relax(self.strut_style.leading) as u32));
            hash = mix_hash(
                hash,
                good_hash_u32(relax(self.strut_style.font_size) as u32),
            );
            hash = mix_hash(hash, good_hash_u32(self.strut_style.height_override as u32));
            hash = mix_hash(hash, good_hash_font_style(self.strut_style.font_style));
            hash = mix_hash(hash, good_hash_u32(self.strut_style.force_height as u32));
            hash = mix_hash(hash, good_hash_u32(self.strut_style.half_leading as u32));
            for ff in &self.strut_style.font_families {
                hash = mix_hash(hash, good_hash_bytes(ff));
            }
        }

        hash = mix_hash(hash, good_hash_bytes(&self.text));
        hash
    }
}

impl PartialEq for ParagraphCacheKey {
    fn eq(&self, other: &Self) -> bool {
        if self.text.len() != other.text.len() {
            return false;
        }
        if self.placeholders.len() != other.placeholders.len() {
            return false;
        }
        if self.text != other.text {
            return false;
        }
        if self.text_styles.len() != other.text_styles.len() {
            return false;
        }
        if self.text_direction != other.text_direction {
            return false;
        }
        if self.strut_style != other.strut_style {
            return false;
        }
        if self.replace_tab_characters != other.replace_tab_characters {
            return false;
        }
        if self.fake_missing_font_styles != other.fake_missing_font_styles {
            return false;
        }
        if self.letter_spacing_by_css_spec != other.letter_spacing_by_css_spec {
            return false;
        }

        for (tsa, tsb) in self.text_styles.iter().zip(other.text_styles.iter()) {
            if tsa.style.is_placeholder {
                continue;
            }
            if !tsa.style.equals_by_fonts(&tsb.style) {
                return false;
            }
            if tsa.range_end.wrapping_sub(tsa.range_start)
                != tsb.range_end.wrapping_sub(tsb.range_start)
            {
                return false;
            }
            if tsa.range_start != tsb.range_start {
                return false;
            }
        }

        for (tsa, tsb) in self.placeholders.iter().zip(other.placeholders.iter()) {
            let wa = tsa.range_end.wrapping_sub(tsa.range_start);
            let wb = tsb.range_end.wrapping_sub(tsb.range_start);
            if wa == 0 && wb == 0 {
                continue;
            }
            if !tsa.style.equals(&tsb.style) {
                return false;
            }
            if !tsa.text_style.equals_by_fonts(&tsb.text_style) {
                return false;
            }
            if wa != wb {
                return false;
            }
            if tsa.range_start != tsb.range_start {
                return false;
            }
        }

        true
    }
}

impl Eq for ParagraphCacheKey {}

impl CacheKey for ParagraphCacheKey {
    #[inline]
    fn cache_hash(&self) -> u64 {
        self.hash as u64
    }
}

/// Default LRU capacity of `ParagraphCache` (`ParagraphCache::Cache::kMaxEntries`).
pub const PARAGRAPH_CACHE_MAX_ENTRIES: usize = 128;

/// Prefix/suffix match length for text editing detection (`NOCACHE_PREFIX_LENGTH`).
pub const NOCACHE_PREFIX_LENGTH: usize = 40;

/// Statistics snapshot for `ParagraphCache::printStatistics()`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ParagraphCacheStats {
    pub total_requests: i32,
    pub cache_misses: i32,
    pub hash_misses: i32,
}

/// Outcome of `ParagraphCacheCore::prepare_update`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheUpdateDecision {
    /// Cache is turned off.
    Disabled,
    /// Key is already in the cache.
    AlreadyCached,
    /// Paragraph looks like live text editing of the last cached entry.
    PossiblyTextEditing,
    /// Caller should create the cached value and insert it with `insert_prepared`.
    ShouldInsert,
}

/// Pure-Rust core state of `skia::textlayout::ParagraphCache`.
///
/// Stores opaque entry handles (`u64`) representing cached `ParagraphCache::Entry*` objects
/// managed by the C++ bridge, and returns evicted/drained handles so C++ can free them safely.
pub struct ParagraphCacheCore {
    lru: LruCache<ParagraphCacheKey, u64>,
    cache_is_on: bool,
    last_cached_text: Option<Vec<u8>>,
    stats: ParagraphCacheStats,
}

impl Default for ParagraphCacheCore {
    fn default() -> Self {
        Self::new()
    }
}

impl ParagraphCacheCore {
    pub fn new() -> Self {
        Self::with_capacity(PARAGRAPH_CACHE_MAX_ENTRIES)
    }

    pub fn with_capacity(max_entries: usize) -> Self {
        Self {
            lru: LruCache::new(max_entries),
            cache_is_on: true,
            last_cached_text: None,
            stats: ParagraphCacheStats::default(),
        }
    }

    #[inline]
    pub fn turn_on(&mut self, value: bool) {
        self.cache_is_on = value;
    }

    #[inline]
    pub fn is_on(&self) -> bool {
        self.cache_is_on
    }

    #[inline]
    pub fn count(&self) -> usize {
        self.lru.len()
    }

    #[inline]
    pub fn stats(&self) -> ParagraphCacheStats {
        self.stats
    }

    /// Resets stats, editing baseline, and LRU entries, returning all removed handles for cleanup.
    pub fn reset(&mut self) -> Vec<u64> {
        self.stats = ParagraphCacheStats::default();
        self.last_cached_text = None;
        self.lru.reset()
    }

    /// Exact port of `ParagraphCache::isPossiblyTextEditing`.
    pub fn is_possibly_text_editing(&self, text: &[u8]) -> bool {
        let Some(last) = &self.last_cached_text else {
            return false;
        };
        if last.len() < NOCACHE_PREFIX_LENGTH || text.len() < NOCACHE_PREFIX_LENGTH {
            return false;
        }
        if last[..NOCACHE_PREFIX_LENGTH] == text[..NOCACHE_PREFIX_LENGTH] {
            return true;
        }
        if last[last.len() - NOCACHE_PREFIX_LENGTH..] == text[text.len() - NOCACHE_PREFIX_LENGTH..]
        {
            return true;
        }
        false
    }

    /// Zero-allocation borrowed lookup using precomputed `hash` and key comparator.
    pub fn find_by(&mut self, hash: u32, eq: impl Fn(&ParagraphCacheKey) -> bool) -> Option<u64> {
        if !self.cache_is_on {
            return None;
        }
        self.stats.total_requests += 1;
        match self.lru.find_by(hash as u64, eq).copied() {
            Some(handle) => Some(handle),
            None => {
                self.stats.cache_misses += 1;
                None
            }
        }
    }

    /// Zero-allocation borrowed update decision using precomputed `hash`, `text`, and comparator.
    pub fn prepare_update_by(
        &mut self,
        hash: u32,
        text: &[u8],
        eq: impl Fn(&ParagraphCacheKey) -> bool,
    ) -> CacheUpdateDecision {
        if !self.cache_is_on {
            return CacheUpdateDecision::Disabled;
        }
        self.stats.total_requests += 1;
        if self.lru.find_by(hash as u64, eq).is_some() {
            return CacheUpdateDecision::AlreadyCached;
        }
        if self.is_possibly_text_editing(text) {
            return CacheUpdateDecision::PossiblyTextEditing;
        }
        CacheUpdateDecision::ShouldInsert
    }

    /// Looks up a cached paragraph handle, updating request/miss statistics.
    pub fn find(&mut self, key: &ParagraphCacheKey) -> Option<u64> {
        if !self.cache_is_on {
            return None;
        }
        self.stats.total_requests += 1;
        match self.lru.find(key).copied() {
            Some(handle) => Some(handle),
            None => {
                self.stats.cache_misses += 1;
                None
            }
        }
    }

    /// Evaluates whether `key` should be inserted into the cache, matching `updateParagraph`.
    pub fn prepare_update(&mut self, key: &ParagraphCacheKey) -> CacheUpdateDecision {
        if !self.cache_is_on {
            return CacheUpdateDecision::Disabled;
        }
        self.stats.total_requests += 1;
        if self.lru.find(key).is_some() {
            return CacheUpdateDecision::AlreadyCached;
        }
        if self.is_possibly_text_editing(&key.text) {
            return CacheUpdateDecision::PossiblyTextEditing;
        }
        CacheUpdateDecision::ShouldInsert
    }

    /// Inserts a newly constructed entry handle, returning any evicted handle for cleanup.
    pub fn insert(&mut self, key: ParagraphCacheKey, handle: u64) -> Option<u64> {
        let text_copy = key.text.clone();
        let (_, evicted, inserted) = self.lru.insert_if_absent(key, handle);
        if inserted {
            self.last_cached_text = Some(text_copy);
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font_args::VariationCoordinate;

    fn make_key(text: &str) -> ParagraphCacheKey {
        let style = CacheTextStyleKey {
            is_placeholder: false,
            font_fields: TextStyleFontFields::default(),
            font_features: vec![],
            letter_spacing: 0.0,
            word_spacing: 0.0,
        };
        ParagraphCacheKey::new(
            text.as_bytes().to_vec(),
            vec![],
            vec![CacheBlockKey {
                range_start: 0,
                range_end: text.len(),
                style,
            }],
            1, // LTR
            false,
            true,
            false,
            StrutStyle::default(),
        )
    }

    #[test]
    fn cache_hit_miss_and_lru_eviction() {
        let mut cache = ParagraphCacheCore::with_capacity(3);
        let k1 = make_key("one");
        let k2 = make_key("two");
        let k3 = make_key("three");
        let k4 = make_key("four");

        assert_eq!(cache.find(&k1), None);
        assert_eq!(cache.stats().total_requests, 1);
        assert_eq!(cache.stats().cache_misses, 1);

        assert_eq!(cache.prepare_update(&k1), CacheUpdateDecision::ShouldInsert);
        assert_eq!(cache.insert(k1.clone(), 101), None);
        assert_eq!(cache.prepare_update(&k2), CacheUpdateDecision::ShouldInsert);
        assert_eq!(cache.insert(k2.clone(), 102), None);
        assert_eq!(cache.prepare_update(&k3), CacheUpdateDecision::ShouldInsert);
        assert_eq!(cache.insert(k3.clone(), 103), None);
        assert_eq!(cache.count(), 3);

        // Touch k1 so k2 becomes the LRU entry
        assert_eq!(cache.find(&k1), Some(101));

        // Inserting k4 must evict k2 (handle 102)
        assert_eq!(cache.prepare_update(&k4), CacheUpdateDecision::ShouldInsert);
        assert_eq!(cache.insert(k4.clone(), 104), Some(102));
        assert_eq!(cache.count(), 3);
        assert_eq!(cache.find(&k2), None);
        assert_eq!(cache.find(&k1), Some(101));
        assert_eq!(cache.find(&k3), Some(103));
        assert_eq!(cache.find(&k4), Some(104));

        // Reset drains remaining handles
        let mut drained = cache.reset();
        drained.sort_unstable();
        assert_eq!(drained, vec![101, 103, 104]);
        assert_eq!(cache.count(), 0);
    }

    #[test]
    fn cache_nan_key_equality_and_eviction() {
        let pos_nan = f32::NAN;
        let neg_nan = f32::from_bits(f32::NAN.to_bits() | 0x8000_0000);

        let make_nan_key = |nan_val: f32| {
            let mut fields = TextStyleFontFields::default();
            fields.font_size = nan_val;
            fields.font_arguments = Some(FontArgs::new(
                0,
                vec![VariationCoordinate {
                    axis: u32::from_be_bytes(*b"wght"),
                    value: nan_val,
                }],
                0,
                vec![],
            ));
            let mut strut = StrutStyle::default();
            strut.leading = nan_val;
            ParagraphCacheKey::new(
                b"text".to_vec(),
                vec![],
                vec![CacheBlockKey {
                    range_start: 0,
                    range_end: 4,
                    style: CacheTextStyleKey {
                        is_placeholder: false,
                        font_fields: fields,
                        font_features: vec![],
                        letter_spacing: nan_val,
                        word_spacing: 0.0,
                    },
                }],
                1,
                false,
                true,
                false,
                strut,
            )
        };

        let k_pos = make_nan_key(pos_nan);
        let k_neg = make_nan_key(neg_nan);
        assert_eq!(k_pos, k_neg);
        assert_eq!(k_pos.hash, k_neg.hash);

        let mut cache = ParagraphCacheCore::with_capacity(4);
        assert_eq!(cache.insert(k_pos, 1), None);
        assert_eq!(cache.find(&k_neg), Some(1));
        assert_eq!(
            cache.prepare_update(&k_neg),
            CacheUpdateDecision::AlreadyCached
        );

        // Evict the NaN key cleanly
        for i in 0..4u64 {
            let k = make_key(&format!("filler {i}"));
            let evicted = cache.insert(k, 10 + i);
            if i == 3 {
                assert_eq!(evicted, Some(1));
            }
        }
        assert_eq!(cache.count(), 4);
    }

    #[test]
    fn cache_text_editing_detection() {
        let mut cache = ParagraphCacheCore::new();
        let base = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
        let k_base = make_key(base);
        assert!(!cache.is_possibly_text_editing(base.as_bytes()));
        assert_eq!(cache.insert(k_base, 1), None);

        // Same 40-byte prefix -> detected as editing
        let appended = format!("{base}!!");
        assert!(cache.is_possibly_text_editing(appended.as_bytes()));
        let k_appended = make_key(&appended);
        assert_eq!(
            cache.prepare_update(&k_appended),
            CacheUpdateDecision::PossiblyTextEditing
        );

        // Same 40-byte suffix -> detected as editing
        let prepended = format!("!!{base}");
        assert!(cache.is_possibly_text_editing(prepended.as_bytes()));

        // Completely different long string -> NOT editing
        let other = "================================================================";
        assert!(!cache.is_possibly_text_editing(other.as_bytes()));

        // Short string -> NOT editing
        assert!(!cache.is_possibly_text_editing(b"short"));
    }

    #[test]
    fn cache_turn_off_disables_lookup_and_insert() {
        let mut cache = ParagraphCacheCore::new();
        let k = make_key("hello");
        cache.turn_on(false);
        assert_eq!(cache.find(&k), None);
        assert_eq!(cache.prepare_update(&k), CacheUpdateDecision::Disabled);
        assert_eq!(cache.stats().total_requests, 0);
    }
}
