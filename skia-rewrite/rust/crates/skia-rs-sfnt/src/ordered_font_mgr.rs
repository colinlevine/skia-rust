//! Ordered font manager dispatch and family-index resolution.
//!
//! Direct safe Rust port of `src/utils/SkOrderedFontMgr.cpp`.

/// Result of resolving a global family index into `(font_mgr_index, local_family_index)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FamilyIndexResolution {
    pub fm_index: usize,
    pub local_index: i32,
}

/// Sum total families across `count` child font managers using a per-index query function.
pub fn count_total_families<F>(mgr_count: usize, mut family_count_at: F) -> i32
where
    F: FnMut(usize) -> i32,
{
    let mut total: i32 = 0;
    for i in 0..mgr_count {
        total = total.wrapping_add(family_count_at(i));
    }
    total
}

/// Lazily resolve a global family `index` across `mgr_count` child font managers.
///
/// Mirrors `SkOrderedFontMgr::onGetFamilyName` and `SkOrderedFontMgr::onCreateStyleSet`:
/// stops at the first manager where `remaining_index < count`, without querying subsequent
/// managers.
pub fn resolve_family_index<F>(
    mgr_count: usize,
    mut index: i32,
    mut family_count_at: F,
) -> Option<FamilyIndexResolution>
where
    F: FnMut(usize) -> i32,
{
    for i in 0..mgr_count {
        let count = family_count_at(i);
        if index < count {
            return Some(FamilyIndexResolution {
                fm_index: i,
                local_index: index,
            });
        }
        index -= count;
    }
    None
}

/// Return the index of the first child font manager for which `predicate(i)` succeeds.
pub fn find_first_matching_manager<F>(mgr_count: usize, mut predicate: F) -> Option<usize>
where
    F: FnMut(usize) -> bool,
{
    for i in 0..mgr_count {
        if predicate(i) {
            return Some(i);
        }
    }
    None
}

/// Trait representing a single font manager backend for pure-Rust [`OrderedFontMgr`].
pub trait FontMgrBackend {
    type StyleSet;
    type Typeface;

    fn count_families(&self) -> i32;
    fn get_family_name(&self, index: i32) -> Option<String>;
    fn create_style_set(&self, index: i32) -> Option<Self::StyleSet>;
    fn match_family(&self, family_name: Option<&str>) -> Option<(Self::StyleSet, usize)>;
    fn match_family_style(&self, family_name: Option<&str>, style: i32) -> Option<Self::Typeface>;
    fn match_family_style_character(
        &self,
        family_name: Option<&str>,
        style: i32,
        bcp47: &[&str],
        character: i32,
    ) -> Option<Self::Typeface>;
    fn legacy_make_typeface(&self, family_name: Option<&str>, style: i32)
        -> Option<Self::Typeface>;
}

/// Pure-Rust ordered font manager delegating to a list of backends in append order.
#[derive(Debug, Default)]
pub struct OrderedFontMgr<B> {
    list: Vec<B>,
}

impl<B> OrderedFontMgr<B> {
    pub fn new() -> Self {
        Self { list: Vec::new() }
    }

    pub fn append(&mut self, fm: B) {
        self.list.push(fm);
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }
}

impl<B: FontMgrBackend> OrderedFontMgr<B> {
    pub fn count_families(&self) -> i32 {
        count_total_families(self.list.len(), |i| self.list[i].count_families())
    }

    pub fn get_family_name(&self, index: i32) -> Option<String> {
        let res = resolve_family_index(self.list.len(), index, |i| self.list[i].count_families())?;
        self.list[res.fm_index].get_family_name(res.local_index)
    }

    pub fn create_style_set(&self, index: i32) -> Option<B::StyleSet> {
        let res = resolve_family_index(self.list.len(), index, |i| self.list[i].count_families())?;
        self.list[res.fm_index].create_style_set(res.local_index)
    }

    pub fn match_family(&self, family_name: Option<&str>) -> Option<B::StyleSet> {
        for fm in &self.list {
            if let Some((set, count)) = fm.match_family(family_name) {
                if count > 0 {
                    return Some(set);
                }
            }
        }
        None
    }

    pub fn match_family_style(&self, family: Option<&str>, style: i32) -> Option<B::Typeface> {
        for fm in &self.list {
            if let Some(tf) = fm.match_family_style(family, style) {
                return Some(tf);
            }
        }
        None
    }

    pub fn match_family_style_character(
        &self,
        family: Option<&str>,
        style: i32,
        bcp47: &[&str],
        character: i32,
    ) -> Option<B::Typeface> {
        for fm in &self.list {
            if let Some(tf) = fm.match_family_style_character(family, style, bcp47, character) {
                return Some(tf);
            }
        }
        None
    }

    /// Mirrors `SkOrderedFontMgr::onLegacyMakeTypeface`: checks `match_family_style` first,
    /// then delegates to `legacy_make_typeface` on the matching backend.
    pub fn legacy_make_typeface(&self, family: Option<&str>, style: i32) -> Option<B::Typeface> {
        for fm in &self.list {
            if fm.match_family_style(family, style).is_some() {
                return fm.legacy_make_typeface(family, style);
            }
        }
        None
    }

    // All MakeFrom* methods explicitly fail by returning None (matching SkOrderedFontMgr).
    pub fn make_from_data(&self, _data: &[u8], _ttc_index: i32) -> Option<B::Typeface> {
        None
    }

    pub fn make_from_file(&self, _path: &str, _ttc_index: i32) -> Option<B::Typeface> {
        None
    }
}
