//! Custom Linux font manager logic (`SkFontMgr_custom`, `_directory`, `_embedded`, `_empty`).

use std::fs;
use std::path::{Path, PathBuf};

use crate::style::{match_style_css3, FontStyle};

/// Default family probe order matching `SkFontMgr_Custom::SkFontMgr_Custom`.
/// `None` corresponds to C++ `nullptr`, which matches an empty family name `""`.
pub const DEFAULT_CUSTOM_FAMILY_NAMES: &[Option<&str>] = &[
    Some("Arial"),
    Some("Verdana"),
    Some("Times New Roman"),
    Some("Droid Sans"),
    Some("DejaVu Serif"),
    None,
];

/// File extensions scanned by `DirectorySystemFontLoader` in exact order.
pub const DIRECTORY_FONT_SUFFIXES: &[&str] = &[".ttf", ".ttc", ".otf", ".pfb"];

/// Packs `(face_index, instance_index)` identically to `(instanceIndex << 16) + faceIndex`.
#[inline]
pub const fn pack_face_instance_index(face_index: i32, instance_index: i32) -> i32 {
    instance_index.wrapping_shl(16).wrapping_add(face_index)
}

/// Recursively scans `base_dir` for font files matching `.ttf`, `.ttc`, `.otf`, `.pfb` in that
/// exact pass order, skipping dot-prefixed subdirectories (matching `DirectorySystemFontLoader`).
pub fn scan_directory_fonts(base_dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for &suffix in DIRECTORY_FONT_SUFFIXES {
        scan_directory_with_suffix(base_dir, suffix, &mut out);
    }
    out
}

fn scan_directory_with_suffix(dir: &Path, suffix: &str, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };

    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let name_os = entry.file_name();
        let Some(name) = name_os.to_str() else {
            continue;
        };
        if ft.is_dir() {
            if !name.starts_with('.') {
                subdirs.push(entry.path());
            }
        } else if name.ends_with(suffix) {
            out.push(entry.path());
        }
    }

    for subdir in subdirs {
        scan_directory_with_suffix(&subdir, suffix, out);
    }
}

/// Exact family name match matching `SkString::equals(const char*)`.
/// `query = None` (C++ `nullptr`) matches only the empty string `""`.
#[inline]
pub fn custom_family_name_equals(family_name: &str, query: Option<&str>) -> bool {
    match query {
        Some(q) => family_name == q,
        None => family_name.is_empty(),
    }
}

/// Finds the first index in `family_names` equal to `query` (exact match; `None` matches `""`).
pub fn find_custom_family_index(family_names: &[&str], query: Option<&str>) -> Option<usize> {
    family_names
        .iter()
        .position(|&name| custom_family_name_equals(name, query))
}

/// Selects the default family index matching `SkFontMgr_Custom`'s constructor:
/// tries `DEFAULT_CUSTOM_FAMILY_NAMES` in order (requiring `style_counts[idx] > 0`),
/// falling back to index `0` if families is non-empty.
pub fn pick_custom_default_family(family_names: &[&str], style_counts: &[usize]) -> Option<usize> {
    if family_names.is_empty() {
        return None;
    }
    for &default_name in DEFAULT_CUSTOM_FAMILY_NAMES {
        if let Some(idx) = find_custom_family_index(family_names, default_name) {
            if style_counts.get(idx).copied().unwrap_or(0) > 0 {
                return Some(idx);
            }
        }
    }
    Some(0)
}

/// Pure-Rust family/style catalog for `SkFontMgr_Custom`.
#[derive(Debug, Default, Clone)]
pub struct CustomFontCatalog {
    families: Vec<CustomFamilyEntry>,
    default_family: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct CustomFamilyEntry {
    pub name: String,
    pub styles: Vec<FontStyle>,
}

impl CustomFontCatalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Finds an existing family with exact name `name`, or appends a new empty family.
    pub fn find_or_create_family(&mut self, name: &str) -> usize {
        if let Some(idx) = self.families.iter().position(|f| f.name == name) {
            return idx;
        }
        let idx = self.families.len();
        self.families.push(CustomFamilyEntry {
            name: name.to_string(),
            styles: Vec::new(),
        });
        idx
    }

    /// Appends a typeface style to family `family_idx` and returns its style index within the family.
    pub fn append_style(&mut self, family_idx: usize, style: FontStyle) -> Option<usize> {
        let fam = self.families.get_mut(family_idx)?;
        let style_idx = fam.styles.len();
        fam.styles.push(style);
        Some(style_idx)
    }

    /// Finalizes `default_family` using `DEFAULT_CUSTOM_FAMILY_NAMES`.
    pub fn finalize_default_family(&mut self) {
        let names: Vec<&str> = self.families.iter().map(|f| f.name.as_str()).collect();
        let counts: Vec<usize> = self.families.iter().map(|f| f.styles.len()).collect();
        self.default_family = pick_custom_default_family(&names, &counts);
    }

    #[inline]
    pub fn count_families(&self) -> usize {
        self.families.len()
    }

    #[inline]
    pub fn family_name(&self, index: usize) -> Option<&str> {
        self.families.get(index).map(|f| f.name.as_str())
    }

    #[inline]
    pub fn default_family(&self) -> Option<usize> {
        self.default_family
    }

    /// Matches a family by exact name (`None` matches `""`, mirroring `SkString::equals(nullptr)`).
    pub fn match_family(&self, family_name: Option<&str>) -> Option<usize> {
        self.families
            .iter()
            .position(|f| custom_family_name_equals(&f.name, family_name))
    }

    /// Matches the best style within `family_idx` via CSS3 rules.
    pub fn match_style(&self, family_idx: usize, pattern: FontStyle) -> Option<usize> {
        let fam = self.families.get(family_idx)?;
        match_style_css3(pattern, &fam.styles)
    }

    /// Matches `(family_idx, style_idx)` for `onLegacyMakeTypeface`:
    /// tries `family_name` first if `Some`, falling back to `default_family`.
    pub fn legacy_match_family_style(
        &self,
        family_name: Option<&str>,
        style: FontStyle,
    ) -> Option<(usize, usize)> {
        if let Some(name) = family_name {
            if let Some(fam_idx) = self.match_family(Some(name)) {
                if let Some(style_idx) = self.match_style(fam_idx, style) {
                    return Some((fam_idx, style_idx));
                }
            }
        }
        let def_idx = self.default_family?;
        let style_idx = self.match_style(def_idx, style)?;
        Some((def_idx, style_idx))
    }
}
