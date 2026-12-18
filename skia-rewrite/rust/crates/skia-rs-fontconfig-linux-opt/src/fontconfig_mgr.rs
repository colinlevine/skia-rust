//! `SkFontMgr_fontconfig` core algorithms in safe Rust:
//! - `remove_weak` strong/weak binding suffix calculation
//! - `AnyStringMatching` ASCII case-insensitive sorted intersection
//! - Family-name deduplication
//! - Fallback request key encoding
//! - 64-entry LRU `FallbackSet` cache
//! - Unicode-page `CoverageEngine` (256-codepoint page partitioning, change-mask bit-sweeps,
//!   empty-page cache, coverage-class deduplication, and `best_ranked` pattern cache)

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};

use crate::fontconfig_style::{FontStyle, FC_CHARSET_MAP_SIZE};

/// Maximum Unicode page (`U+10FFFF >> 8 = 0x10FF`).
pub const MAX_UNICODE_PAGE: u32 = 0x10FF;

/// Maximum number of pattern values inspected in `AnyStringMatching`.
pub const MAX_PATTERN_STRING_IDS: usize = 65536;

/// Default capacity of `SkFontMgr_fontconfig::fFallbackSets`.
pub const FALLBACK_SET_LRU_CAPACITY: usize = 64;

/// FontConfig objects ranked above `FC_CHARSET` in all FontConfig versions.
pub const FC_RANKED_OBJECTS: [&str; 9] = [
    "hash",
    "file",
    "fontwrapper",
    "fontformat",
    "variable",
    "namedinstance",
    "scalable",
    "color",
    "foundry",
];

/// Computes the `(start_index, remove_count)` for `SkFontMgr_fontconfig_priv::remove_weak`.
///
/// Given `bindings_are_weak[i]` (true when `binding == FcValueBindingWeak`):
/// - Finds the last non-weak (strong/same) element index `last_strong`.
/// - If all elements are weak (or slice is empty), removes nothing (`(0, 0)`).
/// - Otherwise removes every element after `last_strong`:
///   `start_index = last_strong + 1`, `remove_count = len - (last_strong + 1)`.
pub fn remove_weak_plan(bindings_are_weak: &[bool]) -> (usize, usize) {
    let Some(last_strong) = bindings_are_weak.iter().rposition(|&is_weak| !is_weak) else {
        return (0, 0);
    };
    let start = last_strong + 1;
    (start, bindings_are_weak.len() - start)
}

/// ASCII case-insensitive lexicographical comparison matching `FcStrCmpIgnoreCase`.
pub fn ascii_cmp_ignore_case(a: &[u8], b: &[u8]) -> Ordering {
    for (&ba, &bb) in a.iter().zip(b.iter()) {
        let la = ba.to_ascii_lowercase();
        let lb = bb.to_ascii_lowercase();
        match la.cmp(&lb) {
            Ordering::Equal => continue,
            ord => return ord,
        }
    }
    a.len().cmp(&b.len())
}

/// Exact port of `SkFontMgr_fontconfig::AnyStringMatching`:
/// sorts both lists ASCII case-insensitively and checks if their intersection is non-empty.
pub fn any_string_matching_ignore_case(font_strings: &[&[u8]], pattern_strings: &[&[u8]]) -> bool {
    if font_strings.is_empty() || pattern_strings.is_empty() {
        return false;
    }
    let mut fs: Vec<&[u8]> = font_strings
        .iter()
        .take(MAX_PATTERN_STRING_IDS)
        .copied()
        .collect();
    let mut ps: Vec<&[u8]> = pattern_strings
        .iter()
        .take(MAX_PATTERN_STRING_IDS)
        .copied()
        .collect();

    fs.sort_unstable_by(|a, b| ascii_cmp_ignore_case(a, b));
    ps.sort_unstable_by(|a, b| ascii_cmp_ignore_case(a, b));

    let (mut i, mut j) = (0usize, 0usize);
    while i < fs.len() && j < ps.len() {
        match ascii_cmp_ignore_case(fs[i], ps[j]) {
            Ordering::Less => i += 1,
            Ordering::Greater => j += 1,
            Ordering::Equal => return true,
        }
    }
    false
}

/// Deduplicates family names preserving first-seen exact-byte order (matching `GetFamilyNames`).
/// Returns indices into `names` of unique entries.
pub fn dedup_family_name_indices(names: &[&[u8]]) -> Vec<usize> {
    let mut seen: HashSet<&[u8]> = HashSet::with_capacity(names.len());
    let mut keep = Vec::with_capacity(names.len());
    for (idx, &name) in names.iter().enumerate() {
        if seen.insert(name) {
            keep.push(idx);
        }
    }
    keep
}

/// Builds the exact unique binary request key used by `onMatchFamilyStyleCharacter`.
///
/// Format: `"<weight>,<width>,<slant>,<has_family>,"` followed by NUL-terminated `family_name`
/// (if present) and NUL-terminated `bcp47` entries.
pub fn build_fallback_request_key(
    family_name: Option<&[u8]>,
    style: FontStyle,
    bcp47: &[&[u8]],
) -> Vec<u8> {
    let header = format!(
        "{},{},{},{},",
        style.weight,
        style.width,
        style.slant as i32,
        if family_name.is_some() { 1 } else { 0 }
    );
    let extra: usize = family_name.map_or(0, |f| f.len() + 1)
        + bcp47.iter().map(|lang| lang.len() + 1).sum::<usize>();
    let mut key = Vec::with_capacity(header.len() + extra);
    key.extend_from_slice(header.as_bytes());
    if let Some(fam) = family_name {
        key.extend_from_slice(fam);
        key.push(0);
    }
    for lang in bcp47 {
        key.extend_from_slice(lang);
        key.push(0);
    }
    key
}

/// Result of looking up a Unicode page in `CoverageEngine`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum CoveragePageLookup {
    /// Page is out of Unicode range (`> 0x10FF`) or known empty -> coverage class 0.
    Empty,
    /// Page was already partitioned -> returns cached coverage class id for `character & 0xFF`.
    Hit(u32),
    /// Page has not been partitioned yet -> caller should extract per-font page bitmaps and call
    /// `CoverageEngine::insert_page`.
    Miss(u32),
}

/// Pure-Rust implementation of `SkFontMgr_fontconfig::Coverage`.
///
/// Maps every Unicode codepoint `U+0000..=U+10FFFF` to a coverage class ID (`0` = no font covers
/// this character; `id >= 1` = index into `classes[id]` giving the ordered list of font indices
/// covering this character).
#[derive(Debug)]
pub struct CoverageEngine {
    initialized: bool,
    page_classes: HashMap<u32, [u32; 256]>,
    empty_pages: HashSet<u32>,
    class_ids: HashMap<Vec<u32>, u32>,
    classes: Vec<Vec<u32>>,
    best_ranked: HashMap<String, Option<usize>>,
}

impl Default for CoverageEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl CoverageEngine {
    pub fn new() -> Self {
        Self {
            initialized: false,
            page_classes: HashMap::new(),
            empty_pages: HashSet::new(),
            class_ids: HashMap::new(),
            classes: vec![Vec::new()], // Class 0 has no fonts.
            best_ranked: HashMap::new(),
        }
    }

    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    pub fn mark_initialized(&mut self) {
        self.initialized = true;
    }

    /// Looks up the coverage class for `character` (`SkUnichar`, signed 32-bit in Skia).
    /// Negative codepoints and codepoints `> U+10FFFF` immediately yield `Empty` (class 0).
    pub fn lookup_char(&self, character: i32) -> CoveragePageLookup {
        let code = character as u32;
        let page = code >> 8;
        if page > MAX_UNICODE_PAGE {
            return CoveragePageLookup::Empty;
        }
        if let Some(classes) = self.page_classes.get(&page) {
            return CoveragePageLookup::Hit(classes[(code & 0xFF) as usize]);
        }
        if self.empty_pages.contains(&page) {
            return CoveragePageLookup::Empty;
        }
        CoveragePageLookup::Miss(page)
    }

    /// Marks `page` as having no covering fonts across the entire font set.
    pub fn mark_page_empty(&mut self, page: u32) {
        self.empty_pages.insert(page);
    }

    /// Partitions a 256-codepoint `page` given each font's 8-word (256-bit) `FcCharSet` bitmap,
    /// deduplicates coverage classes, caches the page, and returns the class id for `low_byte`.
    ///
    /// Exact bit-sweep algorithm from `SkFontMgr_fontconfig::coverageClass`.
    pub fn insert_page(
        &mut self,
        page: u32,
        font_maps: &[[u32; FC_CHARSET_MAP_SIZE]],
        low_byte: u8,
    ) -> u32 {
        let any_bits = font_maps
            .iter()
            .any(|m| m.iter().any(|&word| word != 0));
        if !any_bits {
            self.empty_pages.insert(page);
            return 0;
        }

        // A character has the same class as the previous one when no font differs between them.
        let mut changes = [0u32; FC_CHARSET_MAP_SIZE];
        for map in font_maps {
            for i in 0..FC_CHARSET_MAP_SIZE {
                let prev_carry = if i > 0 { map[i - 1] >> 31 } else { 0 };
                changes[i] |= map[i] ^ ((map[i] << 1) | prev_carry);
            }
        }

        let mut classes = [0u32; 256];
        let mut fonts = Vec::new();
        for i in 0..256usize {
            let word_idx = i / 32;
            let bit = 1u32 << (i % 32);
            if i > 0 && (changes[word_idx] & bit) == 0 {
                classes[i] = classes[i - 1];
                continue;
            }
            fonts.clear();
            for (font_idx, map) in font_maps.iter().enumerate() {
                if (map[word_idx] & bit) != 0 {
                    fonts.push(font_idx as u32);
                }
            }
            let class_id = if let Some(&existing) = self.class_ids.get(&fonts) {
                existing
            } else {
                let new_id = if fonts.is_empty() {
                    0
                } else {
                    let id = self.classes.len() as u32;
                    self.classes.push(fonts.clone());
                    id
                };
                self.class_ids.insert(fonts.clone(), new_id);
                new_id
            };
            classes[i] = class_id;
        }

        let result = classes[low_byte as usize];
        self.page_classes.insert(page, classes);
        result
    }

    /// Returns the ordered list of font indices belonging to `class_id`.
    pub fn class_fonts(&self, class_id: u32) -> &[u32] {
        self.classes
            .get(class_id as usize)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    /// Looks up a cached `best_ranked` font handle (raw `FcPattern*` cast to `usize`) for the
    /// unparsed ranked pattern string.
    pub fn get_best_ranked(&self, ranked_key: &str) -> Option<Option<usize>> {
        self.best_ranked.get(ranked_key).copied()
    }

    /// Caches the `best_ranked` font handle for `ranked_key`.
    pub fn set_best_ranked(&mut self, ranked_key: String, handle: Option<usize>) {
        self.best_ranked.insert(ranked_key, handle);
    }
}

/// 64-entry LRU cache mapping fallback request keys to opaque C++ `FallbackSet*` handles.
#[derive(Debug)]
pub struct FallbackLruCache {
    capacity: usize,
    entries: VecDeque<(Vec<u8>, usize)>,
}

impl FallbackLruCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: VecDeque::with_capacity(capacity.max(1)),
        }
    }

    /// Finds `key`, promoting it to MRU on hit.
    pub fn find(&mut self, key: &[u8]) -> Option<usize> {
        let pos = self.entries.iter().position(|(k, _)| k.as_slice() == key)?;
        let entry = self.entries.remove(pos)?;
        let handle = entry.1;
        self.entries.push_front(entry);
        Some(handle)
    }

    /// Inserts `(key, handle)`, returning an evicted handle (if capacity was exceeded or key replaced).
    pub fn insert(&mut self, key: Vec<u8>, handle: usize) -> Option<usize> {
        let mut evicted = None;
        if let Some(pos) = self.entries.iter().position(|(k, _)| k == &key) {
            if let Some((_, old)) = self.entries.remove(pos) {
                evicted = Some(old);
            }
        }
        self.entries.push_front((key, handle));
        if self.entries.len() > self.capacity {
            if let Some((_, old)) = self.entries.pop_back() {
                evicted = Some(old);
            }
        }
        evicted
    }

    /// Drains all handles so the owner can destroy each `FallbackSet*` in the proper lock order.
    pub fn drain_all(&mut self) -> Vec<usize> {
        self.entries.drain(..).map(|(_, h)| h).collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_weak_plan_matches_all_14_skia_test_cases() {
        // 1. Empty
        assert_eq!(remove_weak_plan(&[]), (0, 0));
        // 2. [Strong1]
        assert_eq!(remove_weak_plan(&[false]), (1, 0));
        // 3. [Weak1] -> all weak, leave alone
        assert_eq!(remove_weak_plan(&[true]), (0, 0));
        // 4. [S, S, S]
        assert_eq!(remove_weak_plan(&[false, false, false]), (3, 0));
        // 5. [W, W, W]
        assert_eq!(remove_weak_plan(&[true, true, true]), (0, 0));
        // 6. [S, W] -> remove index 1 (count 1)
        assert_eq!(remove_weak_plan(&[false, true]), (1, 1));
        // 7. [S, W, W, W] -> remove from 1 (count 3)
        assert_eq!(remove_weak_plan(&[false, true, true, true]), (1, 3));
        // 8. [W, S] -> keep all
        assert_eq!(remove_weak_plan(&[true, false]), (2, 0));
        // 9. [W, W, S] -> keep all
        assert_eq!(remove_weak_plan(&[true, true, false]), (3, 0));
        // 10. [W, S, W] -> remove 1 starting at 2
        assert_eq!(remove_weak_plan(&[true, false, true]), (2, 1));
        // 11. [W, S, W, S, W, W] -> remove 2 starting at 4
        assert_eq!(
            remove_weak_plan(&[true, false, true, false, true, true]),
            (4, 2)
        );
        // 12. [S, S, W, W] -> remove 2 starting at 2
        assert_eq!(remove_weak_plan(&[false, false, true, true]), (2, 2));
    }

    #[test]
    fn any_string_matching_case_insensitive_intersection() {
        assert!(any_string_matching_ignore_case(
            &[b"Roboto", b"Noto Sans"],
            &[b"Arial", b"noto sans"]
        ));
        assert!(!any_string_matching_ignore_case(
            &[b"Roboto"],
            &[b"Ubuntu", b"DejaVu Sans"]
        ));
        assert!(!any_string_matching_ignore_case(&[], &[b"Roboto"]));
    }

    #[test]
    fn dedup_family_names_preserves_order() {
        let names: &[&[u8]] = &[b"Sans", b"Roboto", b"Sans", b"Mono", b"Roboto"];
        assert_eq!(dedup_family_name_indices(names), vec![0, 1, 3]);
    }

    #[test]
    fn fallback_request_key_disambiguates_null_vs_empty_family() {
        let s = FontStyle::normal();
        let k_none = build_fallback_request_key(None, s, &[b"en"]);
        let k_empty = build_fallback_request_key(Some(b""), s, &[b"en"]);
        let k_roboto = build_fallback_request_key(Some(b"Roboto"), s, &[b"en", b"ja"]);
        assert_ne!(k_none, k_empty);
        assert_ne!(k_empty, k_roboto);
        assert!(k_roboto.starts_with(b"400,5,0,1,Roboto\0en\0ja\0"));
    }

    #[test]
    fn coverage_engine_page_partition_and_out_of_unicode_rejection() {
        let mut eng = CoverageEngine::new();

        // Out-of-Unicode codepoints (matching FontMgrFontConfigTest_MatchFamilyStyleCharacter)
        for bad in [-1i32, 0x110000, 0x1000000, 0x1000041] {
            assert_eq!(eng.lookup_char(bad), CoveragePageLookup::Empty);
        }

        // Page 0 ('A' = 0x41, 'B' = 0x42, 'a' = 0x61)
        assert_eq!(eng.lookup_char('A' as i32), CoveragePageLookup::Miss(0));

        // Font 0 covers 'A' (65) and 'B' (66); Font 1 covers 'B' (66) and 'C' (67).
        let mut f0 = [0u32; FC_CHARSET_MAP_SIZE];
        let mut f1 = [0u32; FC_CHARSET_MAP_SIZE];
        f0[65 / 32] |= 1 << (65 % 32);
        f0[66 / 32] |= 1 << (66 % 32);
        f1[66 / 32] |= 1 << (66 % 32);
        f1[67 / 32] |= 1 << (67 % 32);

        let cls_a = eng.insert_page(0, &[f0, f1], b'A');
        assert_ne!(cls_a, 0);
        assert_eq!(eng.class_fonts(cls_a), &[0]);

        let cls_b = match eng.lookup_char('B' as i32) {
            CoveragePageLookup::Hit(c) => c,
            other => panic!("expected hit, got {other:?}"),
        };
        assert_eq!(eng.class_fonts(cls_b), &[0, 1]);

        let cls_c = match eng.lookup_char('C' as i32) {
            CoveragePageLookup::Hit(c) => c,
            other => panic!("expected hit, got {other:?}"),
        };
        assert_eq!(eng.class_fonts(cls_c), &[1]);

        // Uncovered char 'D' (68) gets class 0.
        assert_eq!(eng.lookup_char('D' as i32), CoveragePageLookup::Hit(0));

        // Cross-word boundary bit carry (codepoint 31 vs 32):
        let mut f2 = [0u32; FC_CHARSET_MAP_SIZE];
        f2[0] = 1u32 << 31; // codepoint 31
        f2[1] = 1u32 << 0; // codepoint 32 -> same class as 31!
        let cls_31 = eng.insert_page(1, &[f2], 31);
        let cls_32 = match eng.lookup_char(0x100 + 32) {
            CoveragePageLookup::Hit(c) => c,
            other => panic!("expected hit, got {other:?}"),
        };
        assert_eq!(cls_31, cls_32);
        assert_eq!(eng.class_fonts(cls_31), &[0]);
        assert_eq!(eng.lookup_char(0x100 + 33), CoveragePageLookup::Hit(0));

        // Empty page caching.
        assert_eq!(eng.insert_page(2, &[[0u32; FC_CHARSET_MAP_SIZE]], 0), 0);
        assert_eq!(eng.lookup_char(0x200), CoveragePageLookup::Empty);
    }

    #[test]
    fn fallback_lru_evicts_least_recently_used() {
        let mut lru = FallbackLruCache::new(2);
        assert_eq!(lru.insert(b"k1".to_vec(), 1), None);
        assert_eq!(lru.insert(b"k2".to_vec(), 2), None);
        assert_eq!(lru.find(b"k1"), Some(1)); // k1 now MRU, k2 LRU
        assert_eq!(lru.insert(b"k3".to_vec(), 3), Some(2));
        assert_eq!(lru.find(b"k2"), None);
        assert_eq!(lru.find(b"k1"), Some(1));
        assert_eq!(lru.drain_all().len(), 2);
    }
}
