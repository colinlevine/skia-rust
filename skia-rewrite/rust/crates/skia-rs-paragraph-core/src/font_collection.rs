//! Safe Rust port of `FontCollection.cpp`, `TypefaceFontProvider.cpp`, and `TestFontCollection.cpp` logic.

use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::cache::{CacheKey, LruCache};
use crate::font_args::FontArgs;
use crate::styles::FontStyle;

/// Maximum entries in `FontCollection::FallbackCache`.
pub const FALLBACK_CACHE_MAX_ENTRIES: usize = 4096;

/// Locale tag used on non-Apple platforms to request color emoji fonts.
pub const COLOR_EMOJI_LOCALE: &str = "und-Zsye";

/// Family name used on Apple platforms to request color emoji fonts.
pub const COLOR_EMOJI_FONT_MAC: &str = "Apple Color Emoji";

/// Slot identifier for the 4 font manager tiers in `FontCollection`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum FontManagerSlot {
    Dynamic = 0,
    Asset = 1,
    Test = 2,
    Default = 3,
}

/// Returns the ordered list of active font manager slots to query.
/// Matches `FontCollection::getFontManagerOrder()`.
pub fn font_manager_order(
    has_dynamic: bool,
    has_asset: bool,
    has_test: bool,
    has_default: bool,
    enable_font_fallback: bool,
) -> Vec<FontManagerSlot> {
    let mut order = Vec::with_capacity(4);
    if has_dynamic {
        order.push(FontManagerSlot::Dynamic);
    }
    if has_asset {
        order.push(FontManagerSlot::Asset);
    }
    if has_test {
        order.push(FontManagerSlot::Test);
    }
    if has_default && enable_font_fallback {
        order.push(FontManagerSlot::Default);
    }
    order
}

/// Key for `FontCollection::FaceCache`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FaceCacheKey {
    pub family_names: Vec<Vec<u8>>,
    pub font_style: FontStyle,
    pub font_arguments: Option<FontArgs>,
}

/// Safe Rust implementation of `FontCollection::FaceCache`.
///
/// Maps `FaceCacheKey` to a vector of opaque typeface handles (`u64`).
/// Callers hold the cache mutex across lookup/insert + refcount retain/release.
#[derive(Default)]
pub struct FaceCacheCore {
    map: HashMap<FaceCacheKey, Vec<u64>>,
}

impl FaceCacheCore {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    pub fn find(&self, key: &FaceCacheKey) -> Option<&[u64]> {
        self.map.get(key).map(|v| v.as_slice())
    }

    /// Inserts `handles` if `key` is absent.
    /// Returns `(stored_handles_slice, inserted)`.
    /// If another thread inserted `key` first, returns the existing slice with `inserted == false`.
    pub fn insert_if_absent(&mut self, key: FaceCacheKey, handles: Vec<u64>) -> (&[u64], bool) {
        if self.map.contains_key(&key) {
            return (self.map.get(&key).unwrap().as_slice(), false);
        }
        let entry = self.map.entry(key).or_insert(handles);
        (entry.as_slice(), true)
    }

    /// Clears all entries and returns every stored handle so C++ can unref them.
    pub fn reset(&mut self) -> Vec<u64> {
        let mut drained = Vec::new();
        for (_, mut handles) in self.map.drain() {
            drained.append(&mut handles);
        }
        drained
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Key for `FontCollection::VariationCache`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VariationCacheKey {
    pub typeface_id: u32,
    pub font_arguments: FontArgs,
}

/// Safe Rust implementation of `FontCollection::VariationCache`.
///
/// Maps `(SkTypefaceID, FontArgs)` to an opaque typeface handle (`u64`, 0 means null).
#[derive(Default)]
pub struct VariationCacheCore {
    map: HashMap<VariationCacheKey, u64>,
}

impl VariationCacheCore {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    pub fn find(&self, key: &VariationCacheKey) -> Option<u64> {
        self.map.get(key).copied()
    }

    /// Inserts `handle` if `key` is absent.
    /// Returns `(canonical_handle, inserted)`.
    pub fn insert_if_absent(&mut self, key: VariationCacheKey, handle: u64) -> (u64, bool) {
        if let Some(&existing) = self.map.get(&key) {
            return (existing, false);
        }
        self.map.insert(key, handle);
        (handle, true)
    }

    /// Clears all entries and returns every non-zero stored handle so C++ can unref them.
    pub fn reset(&mut self) -> Vec<u64> {
        let mut drained = Vec::with_capacity(self.map.len());
        for (_, handle) in self.map.drain() {
            if handle != 0 {
                drained.push(handle);
            }
        }
        drained
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Key for `FontCollection::FallbackCache`.
/// Only the first family is stored as a hint, matching `FontCollection.cpp`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FallbackCacheKey {
    pub unicode: i32,
    pub emoji: bool,
    pub family: Option<Vec<u8>>,
    pub font_style: FontStyle,
    pub locale: Vec<u8>,
}

impl FallbackCacheKey {
    pub fn new(
        unicode: i32,
        emoji: bool,
        first_family: Option<Vec<u8>>,
        font_style: FontStyle,
        locale: Vec<u8>,
    ) -> Self {
        Self {
            unicode,
            emoji,
            family: first_family,
            font_style,
            locale,
        }
    }
}

impl CacheKey for FallbackCacheKey {
    fn cache_hash(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.hash(&mut h);
        h.finish()
    }
}

/// Safe Rust implementation of `FontCollection::FallbackCache` (bounded LRU of 4096 entries).
///
/// Stores opaque typeface handles (`u64`, where `0` represents a cached miss / `nullptr`).
pub struct FallbackCacheCore {
    lru: LruCache<FallbackCacheKey, u64>,
}

impl Default for FallbackCacheCore {
    fn default() -> Self {
        Self::new()
    }
}

impl FallbackCacheCore {
    pub fn new() -> Self {
        Self::with_capacity(FALLBACK_CACHE_MAX_ENTRIES)
    }

    pub fn with_capacity(max_entries: usize) -> Self {
        Self {
            lru: LruCache::new(max_entries),
        }
    }

    /// Looks up `key`, promoting it to MRU on hit.
    /// Returns `Some(handle)` on hit (`handle == 0` is a cached miss), or `None` if absent.
    pub fn find(&mut self, key: &FallbackCacheKey) -> Option<u64> {
        self.lru.find(key).copied()
    }

    /// Inserts `handle` if `key` is absent, keeping the first entry on races.
    /// Returns `(canonical_handle, evicted_handle, inserted)`.
    pub fn insert_if_absent(
        &mut self,
        key: FallbackCacheKey,
        handle: u64,
    ) -> (u64, Option<u64>, bool) {
        let (&canonical, evicted, inserted) = self.lru.insert_if_absent(key, handle);
        (canonical, evicted, inserted)
    }

    /// Clears all entries and returns every non-zero stored handle so C++ can unref them.
    pub fn reset(&mut self) -> Vec<u64> {
        self.lru
            .reset()
            .into_iter()
            .filter(|&h| h != 0)
            .collect()
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.lru.len()
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.lru.is_empty()
    }
}

// ============================================================================
// TypefaceFontProvider & CSS3 style matching (pure Rust model + helpers)
// ============================================================================

/// Computes the CSS Fonts Level 3 distance between `pattern` and `candidate`,
/// matching `SkFontStyleSet::matchStyleCSS3` / `SkFontStyleSet_matchStyleCSS3`.
/// Lower tuple compares better.
pub fn css3_style_distance(pattern: FontStyle, candidate: FontStyle) -> (i32, i32, i32) {
    // 1. Width (stretch) distance
    let width_dist = if pattern.width <= FontStyle::WIDTH_NORMAL {
        if candidate.width <= pattern.width {
            pattern.width - candidate.width
        } else {
            10 + (candidate.width - pattern.width)
        }
    } else if candidate.width >= pattern.width {
        candidate.width - pattern.width
    } else {
        10 + (pattern.width - candidate.width)
    };

    // 2. Slant distance
    let slant_dist = match (pattern.slant, candidate.slant) {
        (a, b) if a == b => 0,
        (FontStyle::SLANT_ITALIC, FontStyle::SLANT_OBLIQUE) => 1,
        (FontStyle::SLANT_ITALIC, FontStyle::SLANT_UPRIGHT) => 2,
        (FontStyle::SLANT_OBLIQUE, FontStyle::SLANT_ITALIC) => 1,
        (FontStyle::SLANT_OBLIQUE, FontStyle::SLANT_UPRIGHT) => 2,
        (FontStyle::SLANT_UPRIGHT, FontStyle::SLANT_OBLIQUE) => 1,
        (FontStyle::SLANT_UPRIGHT, FontStyle::SLANT_ITALIC) => 2,
        _ => 3,
    };

    // 3. Weight distance (CSS Fonts Level 3 §5.2)
    let pw = pattern.weight;
    let cw = candidate.weight;
    let weight_dist = if cw == pw {
        0
    } else if (400..=500).contains(&pw) {
        if cw > pw && cw <= 500 {
            cw - pw
        } else if cw < pw {
            1000 + (pw - cw)
        } else {
            2000 + (cw - pw)
        }
    } else if pw < 400 {
        if cw < pw {
            pw - cw
        } else {
            1000 + (cw - pw)
        }
    } else if cw > pw {
        cw - pw
    } else {
        1000 + (pw - cw)
    };

    (width_dist, slant_dist, weight_dist)
}

/// Selects the best-matching candidate index in `styles` for `pattern` under CSS3 rules.
pub fn match_style_css3_best_index(pattern: FontStyle, styles: &[FontStyle]) -> Option<usize> {
    if styles.is_empty() {
        return None;
    }
    let mut best_idx = 0usize;
    let mut best_dist = css3_style_distance(pattern, styles[0]);
    for (idx, &cand) in styles.iter().enumerate().skip(1) {
        let dist = css3_style_distance(pattern, cand);
        if dist < best_dist {
            best_dist = dist;
            best_idx = idx;
        }
    }
    Some(best_idx)
}

/// Pure-Rust model of `TypefaceFontStyleSet`.
#[derive(Debug, Clone)]
pub struct FontStyleSetEntry {
    pub family_name: Vec<u8>,
    pub styles: Vec<(FontStyle, u64)>,
}

impl FontStyleSetEntry {
    pub fn new(family_name: Vec<u8>) -> Self {
        Self {
            family_name,
            styles: Vec::new(),
        }
    }

    pub fn count(&self) -> usize {
        self.styles.len()
    }

    pub fn append(&mut self, style: FontStyle, handle: u64) {
        if handle != 0 {
            self.styles.push((style, handle));
        }
    }

    pub fn match_style(&self, pattern: FontStyle) -> Option<u64> {
        let style_list: Vec<FontStyle> = self.styles.iter().map(|(s, _)| *s).collect();
        let idx = match_style_css3_best_index(pattern, &style_list)?;
        Some(self.styles[idx].1)
    }
}

/// Pure-Rust model of `TypefaceFontProvider` family registration and lookup.
#[derive(Debug, Default)]
pub struct TypefaceRegistry {
    families: HashMap<Vec<u8>, FontStyleSetEntry>,
    family_names: Vec<Vec<u8>>,
}

impl TypefaceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn count_families(&self) -> usize {
        self.families.len()
    }

    pub fn family_name(&self, index: usize) -> Option<&[u8]> {
        self.family_names.get(index).map(|v| v.as_slice())
    }

    /// Registers a typeface handle under `family_name`.
    /// Returns `0` if `family_name` is empty, `1` otherwise (matching `TypefaceFontProvider::registerTypeface`).
    pub fn register(&mut self, family_name: &[u8], style: FontStyle, handle: u64) -> usize {
        if family_name.is_empty() {
            return 0;
        }
        if let Some(set) = self.families.get_mut(family_name) {
            set.append(style, handle);
        } else {
            let owned = family_name.to_vec();
            let mut set = FontStyleSetEntry::new(owned.clone());
            set.append(style, handle);
            self.families.insert(owned.clone(), set);
            self.family_names.push(owned);
        }
        1
    }

    pub fn match_family(&self, family_name: &[u8]) -> Option<&FontStyleSetEntry> {
        self.families.get(family_name)
    }

    pub fn create_style_set(&self, index: usize) -> Option<&FontStyleSetEntry> {
        let name = self.family_names.get(index)?;
        self.families.get(name)
    }

    pub fn match_family_style(&self, family_name: &[u8], pattern: FontStyle) -> Option<u64> {
        self.match_family(family_name)?.match_style(pattern)
    }

    pub fn legacy_make_typeface(
        &self,
        family_name: Option<&[u8]>,
        pattern: FontStyle,
    ) -> Option<u64> {
        if let Some(name) = family_name {
            if let Some(matched) = self.match_family_style(name, pattern) {
                return Some(matched);
            }
        }
        if self.count_families() == 0 {
            return None;
        }
        self.create_style_set(0)?.match_style(pattern)
    }
}

/// Joins `resource_dir` and `path` with `'/'` (matching `TestFontCollection::addFontFromFile`).
pub fn join_font_path(resource_dir: &[u8], path: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(resource_dir.len() + 1 + path.len());
    out.extend_from_slice(resource_dir);
    out.push(b'/');
    out.extend_from_slice(path);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::font_args::VariationCoordinate;

    #[test]
    fn font_manager_priority_order() {
        assert_eq!(
            font_manager_order(true, true, true, true, true),
            vec![
                FontManagerSlot::Dynamic,
                FontManagerSlot::Asset,
                FontManagerSlot::Test,
                FontManagerSlot::Default,
            ]
        );
        // Fallback disabled excludes Default font manager
        assert_eq!(
            font_manager_order(true, true, true, true, false),
            vec![
                FontManagerSlot::Dynamic,
                FontManagerSlot::Asset,
                FontManagerSlot::Test,
            ]
        );
        assert_eq!(
            font_manager_order(false, false, false, false, true),
            Vec::<FontManagerSlot>::new()
        );
    }

    #[test]
    fn face_and_variation_cache_nan_and_race_semantics() {
        let pos_nan = f32::NAN;
        let neg_nan = f32::from_bits(f32::NAN.to_bits() | 0x8000_0000);
        let args_a = FontArgs::new(
            0,
            vec![VariationCoordinate {
                axis: u32::from_be_bytes(*b"wght"),
                value: pos_nan,
            }],
            0,
            vec![],
        );
        let args_b = FontArgs::new(
            0,
            vec![VariationCoordinate {
                axis: u32::from_be_bytes(*b"wght"),
                value: neg_nan,
            }],
            0,
            vec![],
        );

        let mut face_cache = FaceCacheCore::new();
        let k1 = FaceCacheKey {
            family_names: vec![b"Roboto".to_vec()],
            font_style: FontStyle::normal(),
            font_arguments: Some(args_a.clone()),
        };
        let k2 = FaceCacheKey {
            family_names: vec![b"Roboto".to_vec()],
            font_style: FontStyle::normal(),
            font_arguments: Some(args_b.clone()),
        };

        let (slice, inserted) = face_cache.insert_if_absent(k1, vec![42]);
        assert!(inserted);
        assert_eq!(slice, &[42]);
        // Concurrent second insert keeps the first canonical entry
        let (slice2, inserted2) = face_cache.insert_if_absent(k2.clone(), vec![99]);
        assert!(!inserted2);
        assert_eq!(slice2, &[42]);
        assert_eq!(face_cache.find(&k2), Some(&[42][..]));
        assert_eq!(face_cache.reset(), vec![42]);

        let mut var_cache = VariationCacheCore::new();
        let vk1 = VariationCacheKey {
            typeface_id: 7,
            font_arguments: args_a,
        };
        let vk2 = VariationCacheKey {
            typeface_id: 7,
            font_arguments: args_b,
        };
        assert_eq!(var_cache.insert_if_absent(vk1, 1001), (1001, true));
        assert_eq!(var_cache.insert_if_absent(vk2.clone(), 2002), (1001, false));
        assert_eq!(var_cache.find(&vk2), Some(1001));
        assert_eq!(var_cache.reset(), vec![1001]);
    }

    #[test]
    fn fallback_cache_is_bounded_and_caches_misses() {
        let mut cache = FallbackCacheCore::with_capacity(4);
        for cp in 0..8i32 {
            let key = FallbackCacheKey::new(cp, false, None, FontStyle::normal(), vec![]);
            let (val, evicted, inserted) = cache.insert_if_absent(key, (cp + 1) as u64);
            assert!(inserted);
            assert_eq!(val, (cp + 1) as u64);
            if cp >= 4 {
                assert_eq!(evicted, Some((cp - 3) as u64));
            } else {
                assert_eq!(evicted, None);
            }
        }
        assert_eq!(cache.len(), 4);

        // Oldest entry (0) was evicted; newest (7) is still present
        let k0 = FallbackCacheKey::new(0, false, None, FontStyle::normal(), vec![]);
        let k7 = FallbackCacheKey::new(7, false, None, FontStyle::normal(), vec![]);
        assert_eq!(cache.find(&k0), None);
        assert_eq!(cache.find(&k7), Some(8));

        // Miss (handle 0) is cached as Some(0)
        let k_miss = FallbackCacheKey::new(999, false, None, FontStyle::normal(), vec![]);
        let (val, _, inserted) = cache.insert_if_absent(k_miss.clone(), 0);
        assert!(inserted);
        assert_eq!(val, 0);
        assert_eq!(cache.find(&k_miss), Some(0));
    }

    #[test]
    fn typeface_registry_registration_and_css3_matching() {
        let mut reg = TypefaceRegistry::new();
        assert_eq!(reg.register(b"", FontStyle::normal(), 1), 0);
        assert_eq!(reg.register(b"Roboto", FontStyle::normal(), 10), 1);
        assert_eq!(
            reg.register(
                b"Roboto",
                FontStyle::new(
                    FontStyle::WEIGHT_BOLD,
                    FontStyle::WIDTH_NORMAL,
                    FontStyle::SLANT_UPRIGHT
                ),
                20
            ),
            1
        );
        assert_eq!(
            reg.register(
                b"Roboto",
                FontStyle::new(
                    FontStyle::WEIGHT_NORMAL,
                    FontStyle::WIDTH_NORMAL,
                    FontStyle::SLANT_ITALIC
                ),
                30
            ),
            1
        );
        assert_eq!(reg.count_families(), 1);
        assert_eq!(reg.family_name(0), Some(&b"Roboto"[..]));

        assert_eq!(
            reg.match_family_style(b"Roboto", FontStyle::normal()),
            Some(10)
        );
        assert_eq!(
            reg.match_family_style(
                b"Roboto",
                FontStyle::new(
                    FontStyle::WEIGHT_BOLD,
                    FontStyle::WIDTH_NORMAL,
                    FontStyle::SLANT_UPRIGHT
                )
            ),
            Some(20)
        );
        assert_eq!(
            reg.match_family_style(
                b"Roboto",
                FontStyle::new(
                    FontStyle::WEIGHT_NORMAL,
                    FontStyle::WIDTH_NORMAL,
                    FontStyle::SLANT_ITALIC
                )
            ),
            Some(30)
        );
        // Legacy fallback to family 0 when requested family is missing
        assert_eq!(
            reg.legacy_make_typeface(Some(b"Unknown"), FontStyle::normal()),
            Some(10)
        );
        assert_eq!(reg.legacy_make_typeface(None, FontStyle::normal()), Some(10));
    }

    #[test]
    fn join_font_path_formats_correctly() {
        assert_eq!(
            join_font_path(b"/res/fonts", b"abc/abc.ttf"),
            b"/res/fonts/abc/abc.ttf"
        );
    }
}
