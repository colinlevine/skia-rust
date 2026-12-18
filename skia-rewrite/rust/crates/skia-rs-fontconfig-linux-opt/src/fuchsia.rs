//! `SkFontMgr_fuchsia` logic in safe Rust:
//! - `SkFontStyle` ↔ Fuchsia FIDL `Slant` / `Width` / `Style2` conversion & validation
//! - Generic font family lookup table (all 11 CSS/Fuchsia names)
//! - `TypefaceQuery` / `TypefaceRequestFlags` query planning
//! - `TypefaceId` equality & sentinel
//! - `FuchsiaBufferRegistry` for sharing mapped `SkData*` instances by `bufferId`

use std::collections::HashMap;

use crate::fontconfig_style::{
    FontStyle, SK_SLANT_ITALIC, SK_SLANT_OBLIQUE, SK_SLANT_UPRIGHT, SK_WIDTH_CONDENSED,
    SK_WIDTH_EXPANDED, SK_WIDTH_EXTRA_CONDENSED, SK_WIDTH_EXTRA_EXPANDED, SK_WIDTH_NORMAL,
    SK_WIDTH_SEMI_CONDENSED, SK_WIDTH_SEMI_EXPANDED, SK_WIDTH_ULTRA_CONDENSED,
    SK_WIDTH_ULTRA_EXPANDED,
};

/// Neutral FFI discriminant for `fuchsia::fonts::Slant`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum FuchsiaSlant {
    Upright = 0,
    Italic = 1,
    Oblique = 2,
}

/// Neutral FFI discriminant for `fuchsia::fonts::Width`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum FuchsiaWidth {
    UltraCondensed = 1,
    ExtraCondensed = 2,
    Condensed = 3,
    SemiCondensed = 4,
    Normal = 5,
    SemiExpanded = 6,
    Expanded = 7,
    ExtraExpanded = 8,
    UltraExpanded = 9,
}

/// Neutral FFI discriminant for `fuchsia::fonts::GenericFontFamily`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum FuchsiaGenericFamily {
    Serif = 0,
    SansSerif = 1,
    Monospace = 2,
    Cursive = 3,
    Fantasy = 4,
    SystemUi = 5,
    Emoji = 6,
    Math = 7,
    Fangsong = 8,
}

/// Mirrors `kNullTypefaceId = {0xFFFFFFFF, 0xFFFFFFFF}`.
pub const FUCHSIA_NULL_BUFFER_ID: u32 = 0xFFFF_FFFF;
pub const FUCHSIA_NULL_TTC_INDEX: u32 = 0xFFFF_FFFF;

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub struct FuchsiaTypefaceId {
    pub buffer_id: u32,
    pub ttc_index: u32,
}

impl FuchsiaTypefaceId {
    pub const NULL: Self = Self {
        buffer_id: FUCHSIA_NULL_BUFFER_ID,
        ttc_index: FUCHSIA_NULL_TTC_INDEX,
    };
}

/// Converts `SkFontStyle::Slant` to `FuchsiaSlant`.
pub const fn sk_to_fuchsia_slant(sk_slant: u8) -> FuchsiaSlant {
    match sk_slant {
        SK_SLANT_OBLIQUE => FuchsiaSlant::Oblique,
        SK_SLANT_ITALIC => FuchsiaSlant::Italic,
        _ => FuchsiaSlant::Upright,
    }
}

/// Converts `FuchsiaSlant` to `SkFontStyle::Slant`.
pub const fn fuchsia_to_sk_slant(slant: FuchsiaSlant) -> u8 {
    match slant {
        FuchsiaSlant::Oblique => SK_SLANT_OBLIQUE,
        FuchsiaSlant::Italic => SK_SLANT_ITALIC,
        FuchsiaSlant::Upright => SK_SLANT_UPRIGHT,
    }
}

/// Tries to convert an integer `SkFontStyle::Width` (`1..=9`) to `FuchsiaWidth`.
pub const fn sk_to_fuchsia_width(sk_width: i32) -> Option<FuchsiaWidth> {
    match sk_width {
        SK_WIDTH_ULTRA_CONDENSED => Some(FuchsiaWidth::UltraCondensed),
        SK_WIDTH_EXTRA_CONDENSED => Some(FuchsiaWidth::ExtraCondensed),
        SK_WIDTH_CONDENSED => Some(FuchsiaWidth::Condensed),
        SK_WIDTH_SEMI_CONDENSED => Some(FuchsiaWidth::SemiCondensed),
        SK_WIDTH_NORMAL => Some(FuchsiaWidth::Normal),
        SK_WIDTH_SEMI_EXPANDED => Some(FuchsiaWidth::SemiExpanded),
        SK_WIDTH_EXPANDED => Some(FuchsiaWidth::Expanded),
        SK_WIDTH_EXTRA_EXPANDED => Some(FuchsiaWidth::ExtraExpanded),
        SK_WIDTH_ULTRA_EXPANDED => Some(FuchsiaWidth::UltraExpanded),
        _ => None,
    }
}

/// Converts `FuchsiaWidth` to `SkFontStyle::Width`.
pub const fn fuchsia_to_sk_width(width: FuchsiaWidth) -> i32 {
    match width {
        FuchsiaWidth::UltraCondensed => SK_WIDTH_ULTRA_CONDENSED,
        FuchsiaWidth::ExtraCondensed => SK_WIDTH_EXTRA_CONDENSED,
        FuchsiaWidth::Condensed => SK_WIDTH_CONDENSED,
        FuchsiaWidth::SemiCondensed => SK_WIDTH_SEMI_CONDENSED,
        FuchsiaWidth::Normal => SK_WIDTH_NORMAL,
        FuchsiaWidth::SemiExpanded => SK_WIDTH_SEMI_EXPANDED,
        FuchsiaWidth::Expanded => SK_WIDTH_EXPANDED,
        FuchsiaWidth::ExtraExpanded => SK_WIDTH_EXTRA_EXPANDED,
        FuchsiaWidth::UltraExpanded => SK_WIDTH_ULTRA_EXPANDED,
    }
}

const GENERIC_FAMILIES_BY_NAME: &[(&str, FuchsiaGenericFamily)] = &[
    ("serif", FuchsiaGenericFamily::Serif),
    ("sans", FuchsiaGenericFamily::SansSerif),
    ("sans-serif", FuchsiaGenericFamily::SansSerif),
    ("mono", FuchsiaGenericFamily::Monospace),
    ("monospace", FuchsiaGenericFamily::Monospace),
    ("cursive", FuchsiaGenericFamily::Cursive),
    ("fantasy", FuchsiaGenericFamily::Fantasy),
    ("system-ui", FuchsiaGenericFamily::SystemUi),
    ("emoji", FuchsiaGenericFamily::Emoji),
    ("math", FuchsiaGenericFamily::Math),
    ("fangsong", FuchsiaGenericFamily::Fangsong),
];

/// Case-insensitive lookup for Fuchsia generic font family names.
pub fn get_generic_font_family_by_name(name: Option<&str>) -> Option<FuchsiaGenericFamily> {
    let name = name?;
    for &(entry_name, family) in GENERIC_FAMILIES_BY_NAME {
        if entry_name.eq_ignore_ascii_case(name) {
            return Some(family);
        }
    }
    None
}

/// Planned family dispatch mode for `fuchsia::fonts::TypefaceQuery`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u8)]
pub enum FuchsiaFamilyMode {
    /// Empty or null family name: omit `family` and `fallback_family`, enable fallback.
    EmptyFallback = 0,
    /// Generic family name (e.g. `"sans-serif"`): set `fallback_family`, enable fallback.
    GenericFallback = 1,
    /// Concrete family name: set `family` directly.
    NamedFamily = 2,
}

/// Complete planned FIDL request parameters produced from `FetchTypeface` arguments.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct FuchsiaQueryPlan {
    pub slant: FuchsiaSlant,
    pub weight: u16,
    pub has_width: bool,
    pub width: FuchsiaWidth,
    pub family_mode: FuchsiaFamilyMode,
    pub generic_family: FuchsiaGenericFamily,
    pub exact_family: bool,
    pub exact_style: bool,
    pub has_codepoint: bool,
    pub codepoint: u32,
}

/// Computes all FIDL `TypefaceQuery` + `TypefaceRequestFlags` fields from `FetchTypeface` args.
pub fn plan_fuchsia_query(
    family_name: Option<&str>,
    style: FontStyle,
    character: i32,
    mut allow_fallback: bool,
    exact_style_match: bool,
) -> FuchsiaQueryPlan {
    let slant = sk_to_fuchsia_slant(style.slant);
    let weight = style.weight.clamp(0, u16::MAX as i32) as u16;
    let (has_width, width) = match sk_to_fuchsia_width(style.width) {
        Some(w) => (true, w),
        None => (false, FuchsiaWidth::Normal),
    };

    let (family_mode, generic_family) = match family_name {
        None | Some("") => {
            allow_fallback = true;
            (
                FuchsiaFamilyMode::EmptyFallback,
                FuchsiaGenericFamily::SansSerif,
            )
        }
        Some(name) => {
            if let Some(generic) = get_generic_font_family_by_name(Some(name)) {
                allow_fallback = true;
                (FuchsiaFamilyMode::GenericFallback, generic)
            } else {
                (
                    FuchsiaFamilyMode::NamedFamily,
                    FuchsiaGenericFamily::SansSerif,
                )
            }
        }
    };

    FuchsiaQueryPlan {
        slant,
        weight,
        has_width,
        width,
        family_mode,
        generic_family,
        exact_family: !allow_fallback,
        exact_style: exact_style_match,
        has_codepoint: character != 0,
        codepoint: character as u32,
    }
}

/// Registry backing `SkFuchsiaFontDataCache`: tracks `bufferId -> mapped SkData*` handles.
#[derive(Debug, Default)]
pub struct FuchsiaBufferRegistry {
    buffers: HashMap<i32, usize>,
}

impl FuchsiaBufferRegistry {
    pub fn new() -> Self {
        Self {
            buffers: HashMap::new(),
        }
    }

    pub fn get(&self, buffer_id: i32) -> Option<usize> {
        self.buffers.get(&buffer_id).copied()
    }

    pub fn insert(&mut self, buffer_id: i32, data_handle: usize) {
        self.buffers.insert(buffer_id, data_handle);
    }

    pub fn remove(&mut self, buffer_id: i32) -> Option<usize> {
        self.buffers.remove(&buffer_id)
    }

    pub fn is_empty(&self) -> bool {
        self.buffers.is_empty()
    }

    pub fn len(&self) -> usize {
        self.buffers.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slant_and_width_roundtrip() {
        for (sk, fu) in [
            (SK_SLANT_UPRIGHT, FuchsiaSlant::Upright),
            (SK_SLANT_ITALIC, FuchsiaSlant::Italic),
            (SK_SLANT_OBLIQUE, FuchsiaSlant::Oblique),
        ] {
            assert_eq!(sk_to_fuchsia_slant(sk), fu);
            assert_eq!(fuchsia_to_sk_slant(fu), sk);
        }

        for w in 1..=9 {
            let fw = sk_to_fuchsia_width(w).expect("valid width");
            assert_eq!(fuchsia_to_sk_width(fw), w);
        }
        assert!(sk_to_fuchsia_width(0).is_none());
        assert!(sk_to_fuchsia_width(10).is_none());
    }

    #[test]
    fn generic_family_lookup_matches_all_11_names() {
        assert_eq!(
            get_generic_font_family_by_name(Some("SERIF")),
            Some(FuchsiaGenericFamily::Serif)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("sans")),
            Some(FuchsiaGenericFamily::SansSerif)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("Sans-Serif")),
            Some(FuchsiaGenericFamily::SansSerif)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("mono")),
            Some(FuchsiaGenericFamily::Monospace)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("monospace")),
            Some(FuchsiaGenericFamily::Monospace)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("cursive")),
            Some(FuchsiaGenericFamily::Cursive)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("fantasy")),
            Some(FuchsiaGenericFamily::Fantasy)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("system-ui")),
            Some(FuchsiaGenericFamily::SystemUi)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("emoji")),
            Some(FuchsiaGenericFamily::Emoji)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("math")),
            Some(FuchsiaGenericFamily::Math)
        );
        assert_eq!(
            get_generic_font_family_by_name(Some("fangsong")),
            Some(FuchsiaGenericFamily::Fangsong)
        );
        assert_eq!(get_generic_font_family_by_name(Some("Roboto")), None);
        assert_eq!(get_generic_font_family_by_name(None), None);
    }

    #[test]
    fn query_planner_flags_and_family_modes() {
        let style = FontStyle::new(700, SK_WIDTH_CONDENSED, SK_SLANT_ITALIC);

        // Named family with allow_fallback=false -> EXACT_FAMILY set
        let p_named = plan_fuchsia_query(Some("Roboto"), style, 0, false, false);
        assert_eq!(p_named.family_mode, FuchsiaFamilyMode::NamedFamily);
        assert!(p_named.exact_family);
        assert!(!p_named.exact_style);
        assert!(!p_named.has_codepoint);
        assert_eq!(p_named.weight, 700);
        assert_eq!(p_named.width, FuchsiaWidth::Condensed);
        assert_eq!(p_named.slant, FuchsiaSlant::Italic);

        // Generic family forces allow_fallback=true even when caller passed false
        let p_generic = plan_fuchsia_query(Some("serif"), style, 0, false, true);
        assert_eq!(p_generic.family_mode, FuchsiaFamilyMode::GenericFallback);
        assert_eq!(p_generic.generic_family, FuchsiaGenericFamily::Serif);
        assert!(!p_generic.exact_family);
        assert!(p_generic.exact_style);

        // Null/empty family forces allow_fallback=true
        let p_empty = plan_fuchsia_query(None, style, 'A' as i32, false, false);
        assert_eq!(p_empty.family_mode, FuchsiaFamilyMode::EmptyFallback);
        assert!(!p_empty.exact_family);
        assert!(p_empty.has_codepoint);
        assert_eq!(p_empty.codepoint, 'A' as u32);
    }

    #[test]
    fn buffer_registry_tracks_lifecycle() {
        let mut reg = FuchsiaBufferRegistry::new();
        assert!(reg.is_empty());
        reg.insert(42, 0xDEAD_BEEF);
        assert_eq!(reg.get(42), Some(0xDEAD_BEEF));
        assert_eq!(reg.len(), 1);
        assert_eq!(reg.remove(42), Some(0xDEAD_BEEF));
        assert!(reg.is_empty());
    }
}
