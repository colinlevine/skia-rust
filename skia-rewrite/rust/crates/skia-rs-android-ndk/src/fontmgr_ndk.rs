//! Safe Rust logic for `src/ports/SkFontMgr_android_ndk.cpp`.
//!
//! Implements:
//! - Android NDK Font API version gating (API >= 30 required for working `AFont_getLocale`)
//! - Variation coordinate normalization, sorting, equality, `AutoAxis`, and style adjustment
//! - BCP 47 `ALanguage` subtag parsing, `less_specific` fallback, `starts_with` matching,
//!   and comma-separated locale list parsing
//! - Android font compatibility hacks (`NotoSansSymbols-Regular-Subsetted`, `RobotoStatic-Regular`)
//! - Case folding fallback when ICU is unavailable
//! - `NdkFontRegistry` (name-to-family map, fallback style sets, Xiaomi HyperOS
//!   `sans-serif -> Roboto` alias fallback, default style set resolution, CSS3 style matching,
//!   and character/locale fallback candidate ordering)
//! - 64-entry LRU caches (`Request` and `Match`) for cloned variable-font typefaces

use std::collections::VecDeque;

/// Android API level constants matching `<android/api-level.h>`.
pub const ANDROID_API_Q: i32 = 29;
pub const ANDROID_API_R: i32 = 30;
pub const ANDROID_API_S: i32 = 31;

pub const SK_ANDROID_NDK_FONT_API_EXISTS: i32 = ANDROID_API_Q;
pub const SK_ANDROID_NDK_FONT_API_LOCALE_WORKS: i32 = ANDROID_API_R;

/// Returns true iff the device API level supports `SkFontMgr_AndroidNDK`
/// (requires Android 11 / R / API 30 due to broken `AFont_getLocale` in API 29).
pub fn is_ndk_font_api_supported(device_api_level: i32) -> bool {
    device_api_level >= SK_ANDROID_NDK_FONT_API_LOCALE_WORKS
}

// ============================================================================
// Variation axes & SkFontStyle helpers
// ============================================================================

#[inline]
pub const fn four_byte_tag(a: u8, b: u8, c: u8, d: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}

pub const TAG_WGHT: u32 = four_byte_tag(b'w', b'g', b'h', b't');
pub const TAG_WDTH: u32 = four_byte_tag(b'w', b'd', b't', b'h');
pub const TAG_SLNT: u32 = four_byte_tag(b's', b'l', b'n', b't');
pub const TAG_ITAL: u32 = four_byte_tag(b'i', b't', b'a', b'l');

/// Exact `SkFontStyle::Slant` discriminants.
pub const SLANT_UPRIGHT: u8 = 0;
pub const SLANT_ITALIC: u8 = 1;
pub const SLANT_OBLIQUE: u8 = 2;

/// Exact width axis percentages indexed by `usWidth` (0..15), matching `SkFontDescriptor`.
const WIDTH_FOR_US_WIDTH: [f32; 16] = [
    50.0, 50.0, 62.5, 75.0, 87.5, 100.0, 112.5, 125.0, 150.0, 200.0, 200.0, 200.0, 200.0, 200.0,
    200.0, 200.0,
];
const US_WIDTHS: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];

/// Mirrors `SkFontDescriptor::SkFontWidthAxisValueForStyleWidth`.
#[inline]
pub fn font_width_axis_value_for_style_width(width: i32) -> f32 {
    WIDTH_FOR_US_WIDTH[(width & 0xF) as usize]
}

/// Mirrors `SkFontDescriptor::SkFontStyleWidthForWidthAxisValue`.
pub fn font_style_width_for_width_axis_value(width: f32) -> i32 {
    let xs = &WIDTH_FOR_US_WIDTH[1..10];
    let ys = &US_WIDTHS;
    let interpolated = if width <= xs[0] {
        ys[0]
    } else if width >= xs[xs.len() - 1] {
        ys[ys.len() - 1]
    } else {
        let mut out = ys[0];
        for i in 0..(xs.len() - 1) {
            if width <= xs[i + 1] {
                let t = (width - xs[i]) / (xs[i + 1] - xs[i]);
                out = ys[i] + t * (ys[i + 1] - ys[i]);
                break;
            }
        }
        out
    };
    (interpolated + 0.5).floor() as i32
}

/// Mirrors `SkFontStyle`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct NdkFontStyle {
    pub weight: i32,
    pub width: i32,
    pub slant: u8,
}

impl NdkFontStyle {
    pub const fn new(weight: i32, width: i32, slant: u8) -> Self {
        let w = if weight < 0 {
            0
        } else if weight > 1000 {
            1000
        } else {
            weight
        };
        let wd = if width < 1 {
            1
        } else if width > 9 {
            9
        } else {
            width
        };
        let s = if slant > SLANT_OBLIQUE {
            SLANT_OBLIQUE
        } else {
            slant
        };
        Self {
            weight: w,
            width: wd,
            slant: s,
        }
    }

    pub const fn normal() -> Self {
        Self::new(400, 5, SLANT_UPRIGHT)
    }
}

/// Mirrors `SkFontArguments::VariationPosition::Coordinate`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct VariationCoord {
    pub axis: u32,
    pub value: f32,
}

/// Normalizes `-0.0` and `NaN` to `+0.0` matching `variation::Normalize`.
pub fn normalize_variations(coords: &mut [VariationCoord]) {
    for coord in coords.iter_mut() {
        if coord.value == 0.0 || coord.value.is_nan() {
            coord.value = 0.0;
        }
    }
}

/// Sorts normalized variation coordinates by `(axis, value)` matching `variation::Sort`.
pub fn sort_variations(coords: &mut [VariationCoord]) {
    coords.sort_by(|a, b| {
        a.axis
            .cmp(&b.axis)
            .then_with(|| a.value.total_cmp(&b.value))
    });
}

/// Normalizes and sorts variation coordinates in place.
pub fn normalize_and_sort_variations(coords: &mut [VariationCoord]) {
    normalize_variations(coords);
    sort_variations(coords);
}

/// Compares two normalized & sorted variation coordinate slices for equality.
pub fn variations_equal(a: &[VariationCoord], b: &[VariationCoord]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b.iter())
            .all(|(x, y)| x.axis == y.axis && x.value == y.value)
}

/// Mirrors `SkTypeface_AndroidNDK::AutoAxis`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct AutoAxis(pub u8);

impl AutoAxis {
    pub const WEIGHT_BIT: u8 = 1 << 0;
    pub const WIDTH_BIT: u8 = 1 << 1;
    pub const SLANT_BIT: u8 = 1 << 2;
    pub const ITALIC_BIT: u8 = 1 << 3;

    pub fn from_coords(coords: &[VariationCoord]) -> Self {
        let mut flags = 0u8;
        for c in coords {
            match c.axis {
                TAG_WGHT => flags |= Self::WEIGHT_BIT,
                TAG_WDTH => flags |= Self::WIDTH_BIT,
                TAG_SLNT => flags |= Self::SLANT_BIT,
                TAG_ITAL => flags |= Self::ITALIC_BIT,
                _ => {}
            }
        }
        Self(flags)
    }

    pub fn remove(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    pub fn weight(self) -> bool {
        (self.0 & Self::WEIGHT_BIT) != 0
    }
    pub fn width(self) -> bool {
        (self.0 & Self::WIDTH_BIT) != 0
    }
    pub fn slant(self) -> bool {
        (self.0 & Self::SLANT_BIT) != 0
    }
    pub fn italic(self) -> bool {
        (self.0 & Self::ITALIC_BIT) != 0
    }
    pub fn none(self) -> bool {
        self.0 == 0
    }
}

/// Computes the variation coordinates needed by `adjustForStyle` (at most 4 coords).
pub fn compute_style_adjustment_coords(
    typeface_style: NdkFontStyle,
    requested_style: NdkFontStyle,
    auto_axis: AutoAxis,
) -> ([VariationCoord; 4], usize) {
    let mut coords = [VariationCoord {
        axis: 0,
        value: 0.0,
    }; 4];
    let mut count = 0usize;

    if typeface_style == requested_style || auto_axis.none() {
        return (coords, 0);
    }

    if typeface_style.weight != requested_style.weight && auto_axis.weight() {
        coords[count] = VariationCoord {
            axis: TAG_WGHT,
            value: requested_style.weight as f32,
        };
        count += 1;
    }
    if typeface_style.width != requested_style.width && auto_axis.width() {
        coords[count] = VariationCoord {
            axis: TAG_WDTH,
            value: font_width_axis_value_for_style_width(requested_style.width),
        };
        count += 1;
    }
    if typeface_style.slant != requested_style.slant {
        match requested_style.slant {
            SLANT_ITALIC => {
                if auto_axis.italic() {
                    coords[count] = VariationCoord {
                        axis: TAG_ITAL,
                        value: 1.0,
                    };
                    count += 1;
                }
            }
            SLANT_OBLIQUE => {
                if auto_axis.slant() {
                    coords[count] = VariationCoord {
                        axis: TAG_SLNT,
                        value: -7.0,
                    };
                    count += 1;
                }
            }
            SLANT_UPRIGHT => {
                if auto_axis.italic() {
                    coords[count] = VariationCoord {
                        axis: TAG_ITAL,
                        value: 0.0,
                    };
                    count += 1;
                }
                if auto_axis.slant() {
                    coords[count] = VariationCoord {
                        axis: TAG_SLNT,
                        value: 0.0,
                    };
                    count += 1;
                }
            }
            _ => {}
        }
    }

    (coords, count)
}

/// Computes the effective `SkFontStyle` for an `AFont` entry matching
/// `SkFontMgr_AndroidNDK::make`.
pub fn compute_ndk_font_style(
    proxy_style: NdkFontStyle,
    afont_weight: u16,
    afont_is_italic: bool,
    requested_coords: &[VariationCoord],
) -> NdkFontStyle {
    let mut requested_width: Option<i32> = None;
    for coord in requested_coords {
        if coord.axis == TAG_WDTH {
            requested_width = Some(font_style_width_for_width_axis_value(coord.value));
        }
    }
    let weight = afont_weight as i32;
    let slant = if afont_is_italic {
        SLANT_ITALIC
    } else {
        proxy_style.slant
    };
    let width = requested_width.unwrap_or(proxy_style.width);
    NdkFontStyle::new(weight, width, slant)
}

// ============================================================================
// BCP 47 `ALanguage` (`SkALanguage`)
// ============================================================================

/// Mirrors `SkALanguage` in `SkFontMgr_android_ndk.cpp`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ALanguage {
    pub language: String,
    pub script: String,
    pub region: String,
}

fn consume_subtag<'a>(tag: &mut &'a str) -> String {
    if tag.is_empty() {
        return String::new();
    }
    if let Some(pos) = tag.find('-') {
        let sub = &tag[..pos];
        *tag = &tag[pos + 1..];
        sub.to_ascii_lowercase()
    } else {
        let ret = (*tag).to_string();
        *tag = "";
        ret
    }
}

impl ALanguage {
    pub fn parse(mut tag: &str) -> Self {
        let mut language = consume_subtag(&mut tag);
        if language == "und" {
            language.clear();
        }
        let script = consume_subtag(&mut tag);
        let region = consume_subtag(&mut tag);
        Self {
            language,
            script,
            region,
        }
    }

    pub fn less_specific(&self) -> Self {
        let mut less = self.clone();
        if !less.region.is_empty() {
            less.region.clear();
            return less;
        }
        if !less.script.is_empty() {
            less.script.clear();
            return less;
        }
        if !less.language.is_empty() {
            less.language.clear();
            return less;
        }
        less
    }

    pub fn is_empty(&self) -> bool {
        self.language.is_empty() && self.script.is_empty() && self.region.is_empty()
    }

    pub fn starts_with(&self, that: &Self) -> bool {
        (that.language.is_empty() || self.language == that.language)
            && (that.script.is_empty() || self.script == that.script)
            && (that.region.is_empty() || self.region == that.region)
    }
}

/// Parses comma-separated `AFont_getLocale()` list into `ALanguage` entries.
pub fn parse_locale_list(a_langs: &str) -> Vec<ALanguage> {
    a_langs
        .split(',')
        .filter(|s| !s.is_empty())
        .map(ALanguage::parse)
        .collect()
}

// ============================================================================
// PostScript compatibility hacks & simple case folding
// ============================================================================

pub const SNOWMAN_UNICHAR: i32 = 0x2603;

/// Result of applying Android compatibility hacks in `SkFontMgr_AndroidNDK::make`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct AndroidFontCompatHack {
    pub inject_und_zsym_locale: bool,
    pub inject_roboto_family_alias: bool,
}

pub fn evaluate_android_font_compat_hacks(
    postscript_name: &str,
    a_langs_empty: bool,
    has_snowman_glyph: bool,
    already_has_roboto_extra: bool,
) -> AndroidFontCompatHack {
    let inject_und_zsym_locale = postscript_name == "NotoSansSymbols-Regular-Subsetted"
        && a_langs_empty
        && has_snowman_glyph;
    let inject_roboto_family_alias =
        postscript_name == "RobotoStatic-Regular" && !already_has_roboto_extra;
    AndroidFontCompatHack {
        inject_und_zsym_locale,
        inject_roboto_family_alias,
    }
}

/// Safe UTF-8 simple case folding fallback when `libicu.so` is unavailable.
pub fn simple_case_fold_utf8(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        for lower in ch.to_lowercase() {
            out.push(lower);
        }
    }
    out
}

// ============================================================================
// CSS3 Font Style Matching (mirrors `SkFontStyleSet::matchStyleCSS3`)
// ============================================================================

fn slant_distance(requested: u8, candidate: u8) -> i32 {
    if requested == candidate {
        return 0;
    }
    match requested {
        SLANT_UPRIGHT => {
            if candidate == SLANT_OBLIQUE {
                1
            } else {
                2
            }
        }
        SLANT_OBLIQUE => {
            if candidate == SLANT_ITALIC {
                1
            } else {
                2
            }
        }
        SLANT_ITALIC => {
            if candidate == SLANT_OBLIQUE {
                1
            } else {
                2
            }
        }
        _ => 2,
    }
}

fn width_rank(requested: i32, candidate: i32) -> (i32, i32) {
    if requested <= 5 {
        if candidate <= requested {
            (0, requested - candidate)
        } else {
            (1, candidate - requested)
        }
    } else if candidate >= requested {
        (0, candidate - requested)
    } else {
        (1, requested - candidate)
    }
}

fn weight_rank(requested: i32, candidate: i32) -> (i32, i32) {
    if (400..=500).contains(&requested) {
        if candidate >= requested && candidate <= 500 {
            (0, candidate - requested)
        } else if candidate < requested {
            (1, requested - candidate)
        } else {
            (2, candidate - 500)
        }
    } else if requested < 400 {
        if candidate <= requested {
            (0, requested - candidate)
        } else {
            (1, candidate - requested)
        }
    } else if candidate >= requested {
        (0, candidate - requested)
    } else {
        (1, requested - candidate)
    }
}

/// Matches the best index in `styles` using CSS3 font matching rules
/// (width -> slant -> weight). Returns `None` if `styles` is empty.
pub fn match_style_css3(styles: &[NdkFontStyle], pattern: NdkFontStyle) -> Option<usize> {
    if styles.is_empty() {
        return None;
    }
    let mut best_idx = 0usize;
    let mut best_key = (
        width_rank(pattern.width, styles[0].width),
        slant_distance(pattern.slant, styles[0].slant),
        weight_rank(pattern.weight, styles[0].weight),
    );
    for (idx, style) in styles.iter().enumerate().skip(1) {
        let key = (
            width_rank(pattern.width, style.width),
            slant_distance(pattern.slant, style.slant),
            weight_rank(pattern.weight, style.weight),
        );
        if key < best_key {
            best_key = key;
            best_idx = idx;
        }
    }
    Some(best_idx)
}

// ============================================================================
// `NdkFontRegistry` (families, aliases, fallback ordering, locale matching)
// ============================================================================

#[derive(Clone, Debug)]
pub struct RegisteredFaceMeta {
    pub face_id: u32,
    pub style: NdkFontStyle,
    pub auto_axis: AutoAxis,
    pub langs: Vec<ALanguage>,
}

#[derive(Clone, Debug, Default)]
pub struct StyleSetRecord {
    pub faces: Vec<u32>,
}

#[derive(Clone, Debug)]
struct NameToFamilyRecord {
    name: String,
    normalized_name: String,
    style_set_index: usize,
}

/// Pure safe Rust registry driving `SkFontMgr_AndroidNDK`.
#[derive(Clone, Debug, Default)]
pub struct NdkFontRegistry {
    faces: Vec<RegisteredFaceMeta>,
    style_sets: Vec<StyleSetRecord>,
    fallback_slots: Vec<Option<usize>>,
    fallback_style_sets: Vec<usize>,
    name_to_family: Vec<NameToFamilyRecord>,
    default_style_set: Option<usize>,
}

impl NdkFontRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a typeface metadata record and returns its `face_id` (0-based).
    pub fn register_face(
        &mut self,
        style: NdkFontStyle,
        auto_axis: AutoAxis,
        langs: Vec<ALanguage>,
    ) -> u32 {
        let face_id = self.faces.len() as u32;
        self.faces.push(RegisteredFaceMeta {
            face_id,
            style,
            auto_axis,
            langs,
        });
        face_id
    }

    pub fn face(&self, face_id: u32) -> Option<&RegisteredFaceMeta> {
        self.faces.get(face_id as usize)
    }

    /// Mirrors `SkFontMgr_AndroidNDK::addSystemTypeface`.
    pub fn add_system_typeface(
        &mut self,
        face_id: u32,
        name: &str,
        normalized_name: &str,
        is_fallback: bool,
    ) {
        let mut found_entry: Option<(usize, usize)> = None;
        for (idx, current) in self.name_to_family.iter().enumerate() {
            if current.normalized_name == normalized_name {
                found_entry = Some((idx, current.style_set_index));
                break;
            }
        }

        let (map_index, style_set_index) = match found_entry {
            Some(pair) => pair,
            None => {
                let sset_idx = self.style_sets.len();
                self.style_sets.push(StyleSetRecord::default());
                let m_idx = self.name_to_family.len();
                self.name_to_family.push(NameToFamilyRecord {
                    name: name.to_string(),
                    normalized_name: normalized_name.to_string(),
                    style_set_index: sset_idx,
                });
                self.fallback_slots.push(None);
                (m_idx, sset_idx)
            }
        };

        if is_fallback && map_index < self.fallback_slots.len() {
            self.fallback_slots[map_index] = Some(style_set_index);
        }
        self.style_sets[style_set_index].faces.push(face_id);
    }

    /// Mirrors the Xiaomi HyperOS fallback: if `normalized_sans_serif` is not in the
    /// map, and `normalized_roboto` is found, adds aliases for each `(name, normalized)`
    /// pair pointing to Roboto's style set.
    pub fn apply_sans_serif_roboto_alias(
        &mut self,
        normalized_sans_serif: &str,
        normalized_roboto: &str,
        xml_sans_serif_names: &[(String, String)],
    ) -> bool {
        if self.match_family_index(normalized_sans_serif).is_some() {
            return false;
        }
        let Some(roboto_sset) = self.match_family_index(normalized_roboto) else {
            return false;
        };
        for (name, normalized) in xml_sans_serif_names {
            self.name_to_family.push(NameToFamilyRecord {
                name: name.clone(),
                normalized_name: normalized.clone(),
                style_set_index: roboto_sset,
            });
        }
        true
    }

    /// Compacts `fallback_style_sets` (preserving order, dropping `None`) and
    /// computes `default_style_set` (`sans-serif` -> `Roboto` -> `0`).
    pub fn finalize(&mut self, normalized_sans_serif: &str, normalized_roboto: &str) {
        self.fallback_style_sets = self.fallback_slots.iter().copied().flatten().collect();
        if self.style_sets.is_empty() {
            self.default_style_set = None;
            return;
        }
        self.default_style_set = self
            .match_family_index(normalized_sans_serif)
            .or_else(|| self.match_family_index(normalized_roboto))
            .or(Some(0));
    }

    pub fn count_families(&self) -> usize {
        self.name_to_family.len()
    }

    pub fn family_name(&self, index: usize) -> Option<&str> {
        self.name_to_family.get(index).map(|e| e.name.as_str())
    }

    pub fn style_set_index_for_family(&self, index: usize) -> Option<usize> {
        self.name_to_family.get(index).map(|e| e.style_set_index)
    }

    pub fn match_family_index(&self, normalized_name: &str) -> Option<usize> {
        self.name_to_family
            .iter()
            .find(|e| e.normalized_name == normalized_name)
            .map(|e| e.style_set_index)
    }

    pub fn default_style_set(&self) -> Option<usize> {
        self.default_style_set
    }

    pub fn style_set_count(&self) -> usize {
        self.style_sets.len()
    }

    pub fn style_set_face_count(&self, style_set_index: usize) -> usize {
        self.style_sets
            .get(style_set_index)
            .map_or(0, |s| s.faces.len())
    }

    pub fn style_set_face(&self, style_set_index: usize, face_pos: usize) -> Option<u32> {
        self.style_sets
            .get(style_set_index)
            .and_then(|s| s.faces.get(face_pos).copied())
    }

    pub fn fallback_style_sets(&self) -> &[usize] {
        &self.fallback_style_sets
    }

    /// Matches the best face inside `style_set_index` using CSS3 matching.
    pub fn match_style_in_set(&self, style_set_index: usize, pattern: NdkFontStyle) -> Option<u32> {
        let sset = self.style_sets.get(style_set_index)?;
        let styles: Vec<NdkFontStyle> = sset
            .faces
            .iter()
            .filter_map(|&fid| self.faces.get(fid as usize).map(|f| f.style))
            .collect();
        let best_pos = match_style_css3(&styles, pattern)?;
        sset.faces.get(best_pos).copied()
    }

    /// Checks whether a face's locale tags match `lang_tag`.
    pub fn face_matches_lang(&self, face_id: u32, lang_tag: &ALanguage) -> bool {
        if lang_tag.is_empty() {
            return true;
        }
        let Some(face) = self.faces.get(face_id as usize) else {
            return false;
        };
        face.langs.iter().any(|l| l.starts_with(lang_tag))
    }

    /// Runs the full `onMatchFamilyStyleCharacter` search algorithm using a caller-provided
    /// predicate `has_glyph(face_id) -> bool`.
    /// Returns `(face_id, matched_family_face)` where `matched_family_face == true` means
    /// it matched `family_face` directly (and should NOT be passed to `adjustForStyle`).
    pub fn find_character_match<F>(
        &self,
        family_face_id: Option<u32>,
        style: NdkFontStyle,
        bcp47_tags: &[&str],
        mut has_glyph: F,
    ) -> Option<(u32, bool)>
    where
        F: FnMut(u32) -> bool,
    {
        let mut try_lang = |lang_tag: &ALanguage| -> Option<(u32, bool)> {
            // 1. First look at family_face.
            if let Some(ff) = family_face_id {
                if self.face_matches_lang(ff, lang_tag) && has_glyph(ff) {
                    return Some((ff, true));
                }
            }
            // 2. Look through the best-matching style in each fallback family.
            for &sset_idx in &self.fallback_style_sets {
                if let Some(face_id) = self.match_style_in_set(sset_idx, style) {
                    if self.face_matches_lang(face_id, lang_tag) && has_glyph(face_id) {
                        return Some((face_id, false));
                    }
                }
            }
            // 3. Look through every face in every fallback family.
            for &sset_idx in &self.fallback_style_sets {
                if let Some(sset) = self.style_sets.get(sset_idx) {
                    for &face_id in &sset.faces {
                        if self.face_matches_lang(face_id, lang_tag) && has_glyph(face_id) {
                            return Some((face_id, false));
                        }
                    }
                }
            }
            None
        };

        // Iterate BCP 47 tags in reverse, walking progressively less specific subtags.
        for &raw_tag in bcp47_tags.iter().rev() {
            let mut lang = ALanguage::parse(raw_tag);
            while !lang.is_empty() {
                if let Some(found) = try_lang(&lang) {
                    return Some(found);
                }
                lang = lang.less_specific();
            }
        }

        // Finally try with empty language tag.
        try_lang(&ALanguage::default())
    }
}

// ============================================================================
// 64-entry LRU caches (`TypefaceCache::Request` & `TypefaceCache::Match`)
// ============================================================================

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct RequestKey {
    typeface_id: u32,
    style: NdkFontStyle,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MatchKey {
    typeface_id: u32,
    /// Normalized & sorted `(axis, value.to_bits())` pairs.
    coords: Vec<(u32, u32)>,
}

impl MatchKey {
    fn from_coords(typeface_id: u32, coords: &[VariationCoord]) -> Self {
        let mut norm = coords.to_vec();
        normalize_and_sort_variations(&mut norm);
        Self {
            typeface_id,
            coords: norm
                .into_iter()
                .map(|c| (c.axis, c.value.to_bits()))
                .collect(),
        }
    }
}

/// Generic bounded LRU storing opaque `u64` handle tokens.
/// Returns any evicted or overwritten `u64` token so the C++ bridge can `unref` it.
#[derive(Clone, Debug)]
struct BoundedLru<K: PartialEq> {
    cap: usize,
    entries: VecDeque<(K, u64)>,
}

impl<K: PartialEq> BoundedLru<K> {
    fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            entries: VecDeque::with_capacity(cap.max(1)),
        }
    }

    fn find(&mut self, key: &K) -> Option<u64> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        let entry = self.entries.remove(pos)?;
        let val = entry.1;
        self.entries.push_front(entry);
        Some(val)
    }

    fn insert_or_update(&mut self, key: K, value: u64) -> Option<u64> {
        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            let (_, old_val) = self.entries.remove(pos).unwrap();
            self.entries.push_front((key, value));
            return Some(old_val);
        }
        let evicted = if self.entries.len() >= self.cap {
            self.entries.pop_back().map(|(_, v)| v)
        } else {
            None
        };
        self.entries.push_front((key, value));
        evicted
    }

    fn drain_values(&mut self) -> Vec<u64> {
        self.entries.drain(..).map(|(_, v)| v).collect()
    }
}

/// Mirrors `TypefaceCache` (64-entry Request LRU + 64-entry Match LRU).
#[derive(Clone, Debug)]
pub struct TypefaceLruCache {
    requests: BoundedLru<RequestKey>,
    matches: BoundedLru<MatchKey>,
}

impl Default for TypefaceLruCache {
    fn default() -> Self {
        Self::new(64)
    }
}

impl TypefaceLruCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            requests: BoundedLru::new(capacity),
            matches: BoundedLru::new(capacity),
        }
    }

    pub fn find_request(&mut self, typeface_id: u32, style: NdkFontStyle) -> Option<u64> {
        self.requests.find(&RequestKey { typeface_id, style })
    }

    pub fn add_request(
        &mut self,
        typeface_id: u32,
        style: NdkFontStyle,
        handle: u64,
    ) -> Option<u64> {
        self.requests
            .insert_or_update(RequestKey { typeface_id, style }, handle)
    }

    pub fn find_match(&mut self, typeface_id: u32, coords: &[VariationCoord]) -> Option<u64> {
        let key = MatchKey::from_coords(typeface_id, coords);
        self.matches.find(&key)
    }

    pub fn add_match(
        &mut self,
        typeface_id: u32,
        coords: &[VariationCoord],
        handle: u64,
    ) -> Option<u64> {
        let key = MatchKey::from_coords(typeface_id, coords);
        self.matches.insert_or_update(key, handle)
    }

    /// Drains all cached handle tokens (both request and match caches) for cleanup.
    pub fn drain_all_handles(&mut self) -> Vec<u64> {
        let mut all = self.requests.drain_values();
        all.extend(self.matches.drain_values());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_level_gating() {
        assert!(!is_ndk_font_api_supported(28));
        assert!(!is_ndk_font_api_supported(ANDROID_API_Q));
        assert!(is_ndk_font_api_supported(ANDROID_API_R));
        assert!(is_ndk_font_api_supported(ANDROID_API_S));
    }

    #[test]
    fn variation_normalize_sort_and_auto_axis() {
        let mut coords = [
            VariationCoord {
                axis: TAG_WGHT,
                value: -0.0,
            },
            VariationCoord {
                axis: TAG_ITAL,
                value: f32::NAN,
            },
            VariationCoord {
                axis: TAG_WDTH,
                value: 100.0,
            },
        ];
        normalize_and_sort_variations(&mut coords);
        assert_eq!(coords[0].axis, TAG_ITAL);
        assert_eq!(coords[0].value.to_bits(), 0.0f32.to_bits());
        assert_eq!(coords[1].axis, TAG_WDTH);
        assert_eq!(coords[2].axis, TAG_WGHT);
        assert_eq!(coords[2].value.to_bits(), 0.0f32.to_bits());

        let auto = AutoAxis::from_coords(&coords);
        assert!(auto.weight());
        assert!(auto.width());
        assert!(auto.italic());
        assert!(!auto.slant());

        let fixed = AutoAxis::from_coords(&[VariationCoord {
            axis: TAG_WDTH,
            value: 100.0,
        }]);
        let remaining = auto.remove(fixed);
        assert!(remaining.weight());
        assert!(!remaining.width());
        assert!(remaining.italic());
    }

    #[test]
    fn style_adjustment_and_width_axis() {
        assert_eq!(font_width_axis_value_for_style_width(5), 100.0);
        assert_eq!(font_width_axis_value_for_style_width(3), 75.0);
        assert_eq!(font_style_width_for_width_axis_value(75.0), 3);
        assert_eq!(font_style_width_for_width_axis_value(100.0), 5);
        assert_eq!(font_style_width_for_width_axis_value(200.0), 9);

        let base = NdkFontStyle::new(400, 5, SLANT_UPRIGHT);
        let req = NdkFontStyle::new(700, 3, SLANT_OBLIQUE);
        let auto = AutoAxis(AutoAxis::WEIGHT_BIT | AutoAxis::WIDTH_BIT | AutoAxis::SLANT_BIT);
        let (coords, n) = compute_style_adjustment_coords(base, req, auto);
        assert_eq!(n, 3);
        assert_eq!(coords[0], VariationCoord { axis: TAG_WGHT, value: 700.0 });
        assert_eq!(coords[1], VariationCoord { axis: TAG_WDTH, value: 75.0 });
        assert_eq!(coords[2], VariationCoord { axis: TAG_SLNT, value: -7.0 });

        // Upright clears both italic and slant when both are auto axes
        let italic_base = NdkFontStyle::new(400, 5, SLANT_ITALIC);
        let auto_both = AutoAxis(AutoAxis::ITALIC_BIT | AutoAxis::SLANT_BIT);
        let (coords2, n2) = compute_style_adjustment_coords(italic_base, base, auto_both);
        assert_eq!(n2, 2);
        assert_eq!(coords2[0], VariationCoord { axis: TAG_ITAL, value: 0.0 });
        assert_eq!(coords2[1], VariationCoord { axis: TAG_SLNT, value: 0.0 });

        // compute_ndk_font_style picks wdth axis and italic flag
        let computed = compute_ndk_font_style(
            NdkFontStyle::normal(),
            600,
            true,
            &[VariationCoord {
                axis: TAG_WDTH,
                value: 75.0,
            }],
        );
        assert_eq!(computed, NdkFontStyle::new(600, 3, SLANT_ITALIC));
    }

    #[test]
    fn bcp47_language_parsing_and_fallback() {
        let lang = ALanguage::parse("zh-Hant-TW");
        assert_eq!(lang.language, "zh");
        assert_eq!(lang.script, "hant");
        assert_eq!(lang.region, "TW");
        assert!(!lang.is_empty());

        let less1 = lang.less_specific();
        assert_eq!(less1.region, "");
        assert!(lang.starts_with(&less1));

        let less2 = less1.less_specific();
        assert_eq!(less2.script, "");
        assert!(lang.starts_with(&less2));

        let less3 = less2.less_specific();
        assert!(less3.is_empty());

        let und = ALanguage::parse("und-Zsym");
        assert_eq!(und.language, "");
        assert_eq!(und.script, "Zsym");
        assert!(und.starts_with(&ALanguage::parse("und-Zsym")));

        let list = parse_locale_list("en-US,,ja-JP,");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].language, "en");
        assert_eq!(list[1].language, "ja");
    }

    #[test]
    fn compat_hacks_and_case_folding() {
        let h1 = evaluate_android_font_compat_hacks(
            "NotoSansSymbols-Regular-Subsetted",
            true,
            true,
            false,
        );
        assert!(h1.inject_und_zsym_locale);
        assert!(!h1.inject_roboto_family_alias);

        let h2 = evaluate_android_font_compat_hacks("RobotoStatic-Regular", true, false, false);
        assert!(!h2.inject_und_zsym_locale);
        assert!(h2.inject_roboto_family_alias);

        let h3 = evaluate_android_font_compat_hacks("RobotoStatic-Regular", true, false, true);
        assert!(!h3.inject_roboto_family_alias);

        assert_eq!(simple_case_fold_utf8("Roboto-Bold"), "roboto-bold");
        assert_eq!(simple_case_fold_utf8("ÜBER"), "über");
    }

    #[test]
    fn registry_aliases_default_and_character_fallback() {
        let mut reg = NdkFontRegistry::new();
        let f_roboto_reg = reg.register_face(
            NdkFontStyle::new(400, 5, SLANT_UPRIGHT),
            AutoAxis::default(),
            vec![ALanguage::parse("en-Latn-US")],
        );
        let f_roboto_bold = reg.register_face(
            NdkFontStyle::new(700, 5, SLANT_UPRIGHT),
            AutoAxis::default(),
            vec![ALanguage::parse("en-Latn-US")],
        );
        let f_ja = reg.register_face(
            NdkFontStyle::new(400, 5, SLANT_UPRIGHT),
            AutoAxis::default(),
            vec![ALanguage::parse("ja-Jpan-JP")],
        );

        reg.add_system_typeface(f_roboto_reg, "Roboto", "roboto", true);
        reg.add_system_typeface(f_roboto_bold, "Roboto", "roboto", true);
        reg.add_system_typeface(f_ja, "Noto Sans CJK JP", "noto sans cjk jp", true);

        // Xiaomi HyperOS sans-serif alias to Roboto
        assert!(reg.apply_sans_serif_roboto_alias(
            "sans-serif",
            "roboto",
            &[
                ("sans-serif".to_string(), "sans-serif".to_string()),
                ("arial".to_string(), "arial".to_string()),
            ]
        ));
        reg.finalize("sans-serif", "roboto");

        assert_eq!(reg.count_families(), 4);
        assert_eq!(reg.match_family_index("sans-serif"), reg.match_family_index("roboto"));
        assert_eq!(reg.default_style_set(), reg.match_family_index("roboto"));

        // Match style in Roboto
        let roboto_sset = reg.match_family_index("roboto").unwrap();
        assert_eq!(
            reg.match_style_in_set(roboto_sset, NdkFontStyle::new(700, 5, SLANT_UPRIGHT)),
            Some(f_roboto_bold)
        );

        // Character fallback prefers locale-matched face (ja) over Roboto even if both have glyph
        let found = reg.find_character_match(
            Some(f_roboto_reg),
            NdkFontStyle::normal(),
            &["en-US", "ja-JP"],
            |fid| fid == f_roboto_reg || fid == f_ja,
        );
        assert_eq!(found, Some((f_ja, false)));

        // Direct family face match when locale matches
        let found_en = reg.find_character_match(
            Some(f_roboto_reg),
            NdkFontStyle::normal(),
            &["en-US"],
            |fid| fid == f_roboto_reg,
        );
        assert_eq!(found_en, Some((f_roboto_reg, true)));
    }

    #[test]
    fn typeface_lru_cache_eviction_and_dedup() {
        let mut cache = TypefaceLruCache::new(2);
        let s400 = NdkFontStyle::new(400, 5, SLANT_UPRIGHT);
        let s700 = NdkFontStyle::new(700, 5, SLANT_UPRIGHT);
        let s900 = NdkFontStyle::new(900, 5, SLANT_UPRIGHT);

        assert_eq!(cache.add_request(1, s400, 100), None);
        assert_eq!(cache.add_request(1, s700, 200), None);
        // Touch s400 so s700 is LRU
        assert_eq!(cache.find_request(1, s400), Some(100));
        // Inserting s900 evicts s700 (handle 200)
        assert_eq!(cache.add_request(1, s900, 300), Some(200));
        assert_eq!(cache.find_request(1, s700), None);
        assert_eq!(cache.find_request(1, s400), Some(100));

        // Match cache normalizes & sorts coords
        let c1 = [
            VariationCoord { axis: TAG_WGHT, value: 500.0 },
            VariationCoord { axis: TAG_ITAL, value: -0.0 },
        ];
        let c2 = [
            VariationCoord { axis: TAG_ITAL, value: f32::NAN },
            VariationCoord { axis: TAG_WGHT, value: 500.0 },
        ];
        assert_eq!(cache.add_match(1, &c1, 999), None);
        assert_eq!(cache.find_match(1, &c2), Some(999));

        let drained = cache.drain_all_handles();
        assert_eq!(drained.len(), 3);
    }

    #[test]
    fn css3_style_matching_width_slant_weight_priority() {
        let styles = [
            NdkFontStyle::new(300, 5, SLANT_UPRIGHT),
            NdkFontStyle::new(400, 5, SLANT_UPRIGHT),
            NdkFontStyle::new(500, 5, SLANT_UPRIGHT),
            NdkFontStyle::new(700, 5, SLANT_ITALIC),
            NdkFontStyle::new(400, 3, SLANT_UPRIGHT),
        ];
        // Width is checked first: condensed (3) wins over normal (5)
        assert_eq!(match_style_css3(&styles, NdkFontStyle::new(700, 3, SLANT_ITALIC)), Some(4));
        // Slant is checked second: italic wins over upright
        assert_eq!(match_style_css3(&styles, NdkFontStyle::new(400, 5, SLANT_ITALIC)), Some(3));
        // Weight 450 in [400..500] prefers 500 over 400
        assert_eq!(match_style_css3(&styles, NdkFontStyle::new(450, 5, SLANT_UPRIGHT)), Some(2));
        // Weight 350 < 400 prefers 300 over 400
        assert_eq!(match_style_css3(&styles, NdkFontStyle::new(350, 5, SLANT_UPRIGHT)), Some(0));
        // Empty slice returns None
        assert_eq!(match_style_css3(&[], NdkFontStyle::normal()), None);
    }

    #[test]
    fn variations_equal_checks_length_axis_and_value() {
        let a = [VariationCoord { axis: TAG_WGHT, value: 400.0 }];
        let b = [VariationCoord { axis: TAG_WGHT, value: 400.0 }];
        let c = [VariationCoord { axis: TAG_WGHT, value: 500.0 }];
        assert!(variations_equal(&a, &b));
        assert!(!variations_equal(&a, &c));
        assert!(!variations_equal(&a, &[]));
    }
}
