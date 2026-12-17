//! Android font manager indexing, lookup, and 5-tier fallback character matching
//! (`src/ports/SkFontMgr_android.cpp`).

use crate::android_parser::{
    FontFileStyle, FONT_VARIANT_COMPACT, FONT_VARIANT_DEFAULT, FONT_VARIANT_ELEGANT,
};
use crate::language::Language;
use crate::numbers::ascii_to_lowercase;
use crate::style::{match_style_css3, FontStyle, SLANT_ITALIC, SLANT_UPRIGHT};

/// Mirrors `SkFontMgr_Android_CustomFonts::SystemFontUse`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(i32)]
pub enum AndroidSystemFontUse {
    OnlyCustom = 0,
    PreferCustom = 1,
    PreferSystem = 2,
}

impl AndroidSystemFontUse {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::OnlyCustom),
            1 => Some(Self::PreferCustom),
            2 => Some(Self::PreferSystem),
            _ => None,
        }
    }
}

/// Returns `(load_custom_before, load_system, load_custom_after)` matching `SkFontMgr_Android` ctor.
#[inline]
pub const fn system_font_use_order(
    custom_use: Option<AndroidSystemFontUse>,
) -> (bool, bool, bool) {
    match custom_use {
        None => (false, true, false),
        Some(AndroidSystemFontUse::OnlyCustom) => (true, false, false),
        Some(AndroidSystemFontUse::PreferCustom) => (true, true, false),
        Some(AndroidSystemFontUse::PreferSystem) => (false, true, true),
    }
}

/// Resolves an Android font's effective style from its scanned proxy style and XML overrides.
/// Matches `SkFontStyleSet_Android` constructor (`SkFontMgr_android.cpp:174-183`).
#[inline]
pub const fn resolve_android_face_style(
    proxy_style: FontStyle,
    file_weight: i32,
    file_style: FontFileStyle,
) -> FontStyle {
    let weight = if file_weight != 0 {
        file_weight
    } else {
        proxy_style.weight
    };
    let slant = match file_style {
        FontFileStyle::Auto => proxy_style.slant,
        FontFileStyle::Normal => SLANT_UPRIGHT,
        FontFileStyle::Italic => SLANT_ITALIC,
    };
    FontStyle::new(weight, proxy_style.width, slant)
}

/// Expands `FONT_VARIANT_DEFAULT` to `FONT_VARIANT_COMPACT | FONT_VARIANT_ELEGANT`.
/// Matches `SkFontMgr_android.cpp:160-163`.
#[inline]
pub const fn resolve_android_variant(variant: u32) -> u32 {
    if variant == FONT_VARIANT_DEFAULT {
        FONT_VARIANT_COMPACT | FONT_VARIANT_ELEGANT
    } else {
        variant
    }
}

/// Formats synthetic name for unnamed fallback families (`"%.2x##fallback"`).
pub fn format_fallback_name(family_index: i32) -> String {
    format!("{:02x}##fallback", family_index as u32)
}

/// Metadata for a single typeface inside an `SkFontStyleSet_Android`.
#[derive(Debug, Clone)]
pub struct AndroidFaceMeta {
    pub face_id: u32,
    pub style: FontStyle,
    pub languages: Vec<Language>,
    pub variant: u32,
}

/// Metadata for an `SkFontStyleSet_Android`.
#[derive(Debug, Clone)]
pub struct AndroidStyleSetMeta {
    pub fallback_for: String,
    pub faces: Vec<AndroidFaceMeta>,
}

impl AndroidStyleSetMeta {
    pub fn match_style(&self, pattern: FontStyle) -> Option<&AndroidFaceMeta> {
        let styles: Vec<FontStyle> = self.faces.iter().map(|f| f.style).collect();
        let best_idx = match_style_css3(pattern, &styles)?;
        self.faces.get(best_idx)
    }
}

#[derive(Debug, Clone)]
struct NameToFamilyEntry {
    name: String,
    style_set_idx: usize,
}

/// Pure-Rust family/fallback/locale index for `SkFontMgr_Android`.
#[derive(Debug, Default, Clone)]
pub struct AndroidFontIndex {
    style_sets: Vec<AndroidStyleSetMeta>,
    name_to_family: Vec<NameToFamilyEntry>,
    fallback_name_to_family: Vec<NameToFamilyEntry>,
    default_style_set: Option<usize>,
}

impl AndroidFontIndex {
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a new style set slot and returns its index.
    pub fn begin_style_set(&mut self, fallback_for: impl Into<String>) -> usize {
        let idx = self.style_sets.len();
        self.style_sets.push(AndroidStyleSetMeta {
            fallback_for: fallback_for.into(),
            faces: Vec::new(),
        });
        idx
    }

    /// Appends a face to an existing style set.
    pub fn add_face(&mut self, style_set_idx: usize, face: AndroidFaceMeta) {
        if let Some(set) = self.style_sets.get_mut(style_set_idx) {
            set.faces.push(face);
        }
    }

    /// Registers all names for `style_set_idx` into the named or fallback map.
    /// If `is_fallback` and `names` is empty, synthesizes `"%.2x##fallback"`.
    /// Empty style sets (0 faces) are ignored (matching `SkFontMgr_Android::addFamily`).
    pub fn register_family(
        &mut self,
        style_set_idx: usize,
        names: &[String],
        is_fallback: bool,
        family_index: i32,
    ) {
        let Some(set) = self.style_sets.get(style_set_idx) else {
            return;
        };
        if set.faces.is_empty() {
            return;
        }
        if is_fallback {
            if names.is_empty() {
                self.fallback_name_to_family.push(NameToFamilyEntry {
                    name: format_fallback_name(family_index),
                    style_set_idx,
                });
            } else {
                for name in names {
                    self.fallback_name_to_family.push(NameToFamilyEntry {
                        name: name.clone(),
                        style_set_idx,
                    });
                }
            }
        } else {
            for name in names {
                self.name_to_family.push(NameToFamilyEntry {
                    name: name.clone(),
                    style_set_idx,
                });
            }
        }
    }

    /// Selects the default style set (`"sans-serif"`, else first non-empty style set).
    /// Matches `SkFontMgr_Android::findDefaultStyleSet`.
    pub fn finalize_default_style_set(&mut self) {
        self.default_style_set = self.match_family("sans-serif");
        if self.default_style_set.is_none() {
            // Match upstream: `fStyleSets` only contains non-empty style sets, so pick the
            // first style set that has at least one face.
            self.default_style_set = self
                .style_sets
                .iter()
                .position(|s| !s.faces.is_empty());
        }
    }

    #[inline]
    pub fn count_families(&self) -> usize {
        self.name_to_family.len()
    }

    #[inline]
    pub fn family_name(&self, index: usize) -> Option<&str> {
        self.name_to_family.get(index).map(|e| e.name.as_str())
    }

    #[inline]
    pub fn style_set_index(&self, index: usize) -> Option<usize> {
        self.name_to_family.get(index).map(|e| e.style_set_idx)
    }

    #[inline]
    pub fn default_style_set(&self) -> Option<usize> {
        self.default_style_set
    }

    /// Matches a family by ASCII-lowercased name: named families first, then fallback families.
    /// Matches `SkFontMgr_Android::onMatchFamily`.
    pub fn match_family(&self, family_name: &str) -> Option<usize> {
        let lower = ascii_to_lowercase(family_name);
        if let Some(entry) = self.name_to_family.iter().find(|e| e.name == lower) {
            return Some(entry.style_set_idx);
        }
        if let Some(entry) = self.fallback_name_to_family.iter().find(|e| e.name == lower) {
            return Some(entry.style_set_idx);
        }
        None
    }

    /// Matches the best face (`face_id`) within a style set via CSS3 rules.
    pub fn match_style(&self, style_set_idx: usize, pattern: FontStyle) -> Option<u32> {
        self.style_sets
            .get(style_set_idx)
            .and_then(|s| s.match_style(pattern))
            .map(|f| f.face_id)
    }

    /// Matches a family + style, returning its `face_id`.
    pub fn match_family_style(&self, family_name: &str, pattern: FontStyle) -> Option<u32> {
        let set_idx = self.match_family(family_name)?;
        self.match_style(set_idx, pattern)
    }

    /// Matches `pattern` against the default style set.
    pub fn match_default_style(&self, pattern: FontStyle) -> Option<u32> {
        let set_idx = self.default_style_set?;
        self.match_style(set_idx, pattern)
    }

    /// Implements the full Android fallback character matcher (`SkFontMgr_Android::onMatchFamilyStyleCharacter`).
    ///
    /// Order of loops (outer -> inner):
    /// 1. `current_family_name` in `[family_name, ""]` (or `[""]` if `family_name` is `None`/empty)
    /// 2. `elegant` in `[true, false]`
    /// 3. `bcp47` tags in reverse order (`bcp47.len()-1 ..= 0`), walking BCP-47 parents until empty,
    ///    then `""` (any language)
    /// 4. 5-tier family scan:
    ///    - Tier 1 (if `current_family_name` non-empty): named family matching `current_family_name`
    ///    - Tier 2 (if `current_family_name` non-empty): fallback family with `fallback_for == current_family_name`
    ///    - Tier 3: fallback family with `fallback_for.is_empty()`
    ///    - Tier 4: named family with `name != current_family_name`
    ///    - Tier 5: fallback family with `fallback_for != current_family_name && !fallback_for.is_empty()`
    pub fn match_family_style_character<F>(
        &self,
        family_name: Option<&str>,
        style: FontStyle,
        bcp47: &[&str],
        character: u32,
        mut has_glyph: F,
    ) -> Option<u32>
    where
        F: FnMut(u32, u32) -> bool,
    {
        let primary = family_name.unwrap_or("");
        let family_names: [&str; 2] = [primary, ""];
        let family_names_slice = if primary.is_empty() {
            &family_names[1..2]
        } else {
            &family_names[0..2]
        };

        for &current_family_name in family_names_slice {
            for elegant in [true, false] {
                for &raw_tag in bcp47.iter().rev() {
                    let mut tag = raw_tag;
                    while !tag.is_empty() {
                        if let Some(face_id) = self.find_five_tier(
                            current_family_name,
                            style,
                            elegant,
                            tag,
                            character,
                            &mut has_glyph,
                        ) {
                            return Some(face_id);
                        }
                        tag = Language::parent_tag(tag);
                    }
                }
                if let Some(face_id) = self.find_five_tier(
                    current_family_name,
                    style,
                    elegant,
                    "",
                    character,
                    &mut has_glyph,
                ) {
                    return Some(face_id);
                }
            }
        }
        None
    }

    fn find_five_tier<F>(
        &self,
        family_name: &str,
        style: FontStyle,
        elegant: bool,
        lang_tag: &str,
        character: u32,
        has_glyph: &mut F,
    ) -> Option<u32>
    where
        F: FnMut(u32, u32) -> bool,
    {
        if !family_name.is_empty() {
            // Tier 1: named font matching family_name.
            if let Some(id) = self.scan_map(
                &self.name_to_family,
                style,
                elegant,
                lang_tag,
                character,
                |entry, _| entry.name == family_name,
                has_glyph,
            ) {
                return Some(id);
            }
            // Tier 2: fallback font with fallback_for matching family_name.
            if let Some(id) = self.scan_map(
                &self.fallback_name_to_family,
                style,
                elegant,
                lang_tag,
                character,
                |_, set| set.fallback_for == family_name,
                has_glyph,
            ) {
                return Some(id);
            }
        }

        // Tier 3: fallback font with empty fallback_for.
        if let Some(id) = self.scan_map(
            &self.fallback_name_to_family,
            style,
            elegant,
            lang_tag,
            character,
            |_, set| set.fallback_for.is_empty(),
            has_glyph,
        ) {
            return Some(id);
        }

        // Tier 4: named font not matching family_name.
        if let Some(id) = self.scan_map(
            &self.name_to_family,
            style,
            elegant,
            lang_tag,
            character,
            |entry, _| entry.name != family_name,
            has_glyph,
        ) {
            return Some(id);
        }

        // Tier 5: fallback font with non-empty fallback_for not matching family_name.
        self.scan_map(
            &self.fallback_name_to_family,
            style,
            elegant,
            lang_tag,
            character,
            |_, set| !set.fallback_for.is_empty() && set.fallback_for != family_name,
            has_glyph,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn scan_map<P, F>(
        &self,
        map: &[NameToFamilyEntry],
        style: FontStyle,
        elegant: bool,
        lang_tag: &str,
        character: u32,
        mut predicate: P,
        has_glyph: &mut F,
    ) -> Option<u32>
    where
        P: FnMut(&NameToFamilyEntry, &AndroidStyleSetMeta) -> bool,
        F: FnMut(u32, u32) -> bool,
    {
        for entry in map {
            let Some(set) = self.style_sets.get(entry.style_set_idx) else {
                continue;
            };
            if !predicate(entry, set) {
                continue;
            }
            let Some(face) = set.match_style(style) else {
                continue;
            };
            if !lang_tag.is_empty() && !face.languages.iter().any(|l| l.matches_prefix(lang_tag)) {
                continue;
            }
            if ((face.variant & FONT_VARIANT_ELEGANT) != 0) != elegant {
                continue;
            }
            if has_glyph(face.face_id, character) {
                return Some(face.face_id);
            }
        }
        None
    }
}
