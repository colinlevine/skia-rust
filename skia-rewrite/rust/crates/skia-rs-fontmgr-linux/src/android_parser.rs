//! Android XML font configuration parser state machine and config orchestration.
//!
//! Direct `#![forbid(unsafe_code)]` port of `src/ports/SkFontMgr_android_parser.cpp`:
//! - LMP+ (`version >= 21` and `<fonts-modification>`) schema:
//!   `<familyset>`, `<fonts-modification>`, `<family>`, `<family-list>`, `<font>`, `<axis>`, `<alias>`
//! - Legacy JB (`version < 21`) schema:
//!   `<familyset>`, `<family>`, `<nameset>`, `<name>`, `<fileset>`, `<file>`
//! - System / vendor / product customization & locale-specific fallback file orchestration.

use std::fs;
use std::path::{Path, PathBuf};

use crate::language::{parse_space_separated_languages, Language};
use crate::numbers::{
    ascii_to_lowercase, fixed_to_scalar, four_byte_tag, parse_fixed,
    parse_non_negative_integer_i32, trim_xml_whitespace,
};

/// Font variant bitflags matching `FontVariants` in `SkFontMgr_android_parser.h`.
pub const FONT_VARIANT_DEFAULT: u32 = 0x01;
pub const FONT_VARIANT_COMPACT: u32 = 0x02;
pub const FONT_VARIANT_ELEGANT: u32 = 0x04;

/// Standard Android font configuration paths.
pub const LMP_SYSTEM_FONTS_FILE: &str = "/system/etc/fonts.xml";
pub const OLD_SYSTEM_FONTS_FILE: &str = "/system/etc/system_fonts.xml";
pub const FALLBACK_FONTS_FILE: &str = "/system/etc/fallback_fonts.xml";
pub const VENDOR_FONTS_FILE: &str = "/vendor/etc/fallback_fonts.xml";
pub const PRODUCT_CUSTOMIZATION_FILE: &str = "/product/etc/fonts_customization.xml";

pub const LOCALE_FALLBACK_FONTS_SYSTEM_DIR: &str = "/system/etc";
pub const LOCALE_FALLBACK_FONTS_VENDOR_DIR: &str = "/vendor/etc";
pub const LOCALE_FALLBACK_FONTS_PREFIX: &str = "fallback_fonts-";
pub const LOCALE_FALLBACK_FONTS_SUFFIX: &str = ".xml";

/// Style override enum matching `FontFileInfo::Style`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum FontFileStyle {
    #[default]
    Auto = 0,
    Normal = 1,
    Italic = 2,
}

impl FontFileStyle {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Normal,
            2 => Self::Italic,
            _ => Self::Auto,
        }
    }
}

/// Variation axis design coordinate (`SkFontArguments::VariationPosition::Coordinate`).
#[derive(Debug, Copy, Clone, PartialEq)]
pub struct VariationCoord {
    pub axis: u32,
    pub value: f32,
}

/// Parsed `<font>` or `<file>` entry (`FontFileInfo` in `SkFontMgr_android_parser.h`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FontFileInfo {
    pub file_name: String,
    pub index: i32,
    pub weight: i32,
    pub style: FontFileStyle,
    pub variation_design_position: Vec<VariationCoord>,
}

/// Parsed `<family>` entry (`FontFamily` in `SkFontMgr_android_parser.h`).
#[derive(Debug, Clone, PartialEq)]
pub struct FontFamily {
    pub names: Vec<String>,
    pub fonts: Vec<FontFileInfo>,
    pub languages: Vec<Language>,
    /// Keyed by `fallbackFor` family name (preserving insertion order, deduplicated by key).
    pub fallback_families: Vec<(String, FontFamily)>,
    pub variant: u32,
    pub order: i32,
    pub is_fallback_font: bool,
    pub fallback_for: String,
    pub base_path: String,
}

impl FontFamily {
    pub fn new(base_path: impl Into<String>, is_fallback_font: bool) -> Self {
        Self {
            names: Vec::new(),
            fonts: Vec::new(),
            languages: Vec::new(),
            fallback_families: Vec::new(),
            variant: FONT_VARIANT_DEFAULT,
            order: -1,
            is_fallback_font,
            fallback_for: String::new(),
            base_path: base_path.into(),
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum HandlerKind {
    TopLevel,
    // LMP+ (version >= 21)
    LmpFamilySet,
    LmpFamilyList,
    LmpFamily,
    LmpFont,
    LmpAxis,
    LmpAlias,
    // Legacy JB (version < 21)
    JbFamilySet,
    JbFamily,
    JbNameSet,
    JbName,
    JbFileSet,
    JbFile,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum ActiveFontTarget {
    Main(usize),
    Fallback { fb_idx: usize, font_idx: usize },
}

/// Event-driven XML state machine matching `FamilyData` + `lmpParser` + `jbParser` + `topLevelHandler`.
pub struct AndroidXmlParserState<'a> {
    families: &'a mut Vec<FontFamily>,
    current_family: Option<FontFamily>,
    current_font: Option<ActiveFontTarget>,
    version: i32,
    base_path: String,
    is_fallback: bool,
    current_family_list: String,
    depth: i32,
    skip: i32,
    handlers: Vec<HandlerKind>,
}

impl<'a> AndroidXmlParserState<'a> {
    pub fn new(
        families: &'a mut Vec<FontFamily>,
        base_path: impl Into<String>,
        is_fallback: bool,
    ) -> Self {
        Self {
            families,
            current_family: None,
            current_font: None,
            version: 0,
            base_path: base_path.into(),
            is_fallback,
            current_family_list: String::new(),
            depth: 1,
            skip: 0,
            handlers: vec![HandlerKind::TopLevel],
        }
    }

    #[inline]
    pub fn version(&self) -> i32 {
        self.version
    }

    /// Handles an XML start-element event (`start_element_handler`).
    pub fn start_element(&mut self, tag: &str, attrs: &[(&str, &str)]) {
        if self.skip == 0 {
            let parent = *self.handlers.last().unwrap_or(&HandlerKind::TopLevel);
            if let Some(child) = self.dispatch_child_handler(parent, tag, attrs) {
                self.on_start(child, attrs);
                self.handlers.push(child);
            } else {
                self.skip = self.depth;
            }
        }
        self.depth += 1;
    }

    /// Handles an XML end-element event (`end_element_handler`).
    pub fn end_element(&mut self, _tag: &str) {
        self.depth -= 1;
        if self.skip == 0 {
            if let Some(child) = self.handlers.pop() {
                self.on_end(child);
            }
        }
        if self.skip == self.depth {
            self.skip = 0;
        }
    }

    /// Handles XML character data (`XML_CharacterDataHandler`).
    pub fn characters(&mut self, text: &str) {
        if self.skip != 0 || text.is_empty() {
            return;
        }
        match self.handlers.last().copied() {
            Some(HandlerKind::LmpFont) | Some(HandlerKind::JbFile) => {
                if let Some(font) = self.current_font_mut() {
                    font.file_name.push_str(text);
                }
            }
            Some(HandlerKind::JbName) => {
                if let Some(fam) = self.current_family.as_mut() {
                    if let Some(last_name) = fam.names.last_mut() {
                        last_name.push_str(&ascii_to_lowercase(text));
                    }
                }
            }
            _ => {}
        }
    }

    fn current_font_mut(&mut self) -> Option<&mut FontFileInfo> {
        let fam = self.current_family.as_mut()?;
        match self.current_font? {
            ActiveFontTarget::Main(idx) => fam.fonts.get_mut(idx),
            ActiveFontTarget::Fallback { fb_idx, font_idx } => fam
                .fallback_families
                .get_mut(fb_idx)
                .and_then(|(_, fb)| fb.fonts.get_mut(font_idx)),
        }
    }

    fn dispatch_child_handler(
        &mut self,
        parent: HandlerKind,
        tag: &str,
        attrs: &[(&str, &str)],
    ) -> Option<HandlerKind> {
        match parent {
            HandlerKind::TopLevel => {
                if tag == "familyset" {
                    for &(name, value) in attrs {
                        if name == "version" {
                            if let Some(v) = parse_non_negative_integer_i32(value) {
                                self.version = v;
                                if self.version >= 21 {
                                    return Some(HandlerKind::LmpFamilySet);
                                }
                            }
                        }
                    }
                    Some(HandlerKind::JbFamilySet)
                } else if tag == "fonts-modification" {
                    self.version = 21;
                    Some(HandlerKind::LmpFamilySet)
                } else {
                    None
                }
            }
            HandlerKind::LmpFamilySet => match tag {
                "family" => Some(HandlerKind::LmpFamily),
                "family-list" => Some(HandlerKind::LmpFamilyList),
                "alias" => Some(HandlerKind::LmpAlias),
                _ => None,
            },
            HandlerKind::LmpFamilyList => {
                if tag == "family" {
                    Some(HandlerKind::LmpFamily)
                } else {
                    None
                }
            }
            HandlerKind::LmpFamily => {
                if tag == "font" {
                    Some(HandlerKind::LmpFont)
                } else {
                    None
                }
            }
            HandlerKind::LmpFont => {
                if tag == "axis" {
                    Some(HandlerKind::LmpAxis)
                } else {
                    None
                }
            }
            HandlerKind::LmpAxis | HandlerKind::LmpAlias => None,
            HandlerKind::JbFamilySet => {
                if tag == "family" {
                    Some(HandlerKind::JbFamily)
                } else {
                    None
                }
            }
            HandlerKind::JbFamily => match tag {
                "nameset" => Some(HandlerKind::JbNameSet),
                "fileset" => Some(HandlerKind::JbFileSet),
                _ => None,
            },
            HandlerKind::JbNameSet => {
                if tag == "name" {
                    Some(HandlerKind::JbName)
                } else {
                    None
                }
            }
            HandlerKind::JbFileSet => {
                if tag == "file" {
                    Some(HandlerKind::JbFile)
                } else {
                    None
                }
            }
            HandlerKind::JbName | HandlerKind::JbFile => None,
        }
    }

    fn on_start(&mut self, handler: HandlerKind, attrs: &[(&str, &str)]) {
        match handler {
            HandlerKind::LmpFamilyList => {
                for &(name, value) in attrs {
                    if name == "name" {
                        self.current_family_list = ascii_to_lowercase(value);
                    }
                }
            }
            HandlerKind::LmpFamily => {
                let mut family = FontFamily::new(self.base_path.clone(), true);
                if !self.current_family_list.is_empty() {
                    family.names.push(self.current_family_list.clone());
                    family.is_fallback_font = false;
                }
                for &(name, value) in attrs {
                    match name {
                        "name" => {
                            family.names.push(ascii_to_lowercase(value));
                            family.is_fallback_font = false;
                        }
                        "lang" => {
                            family
                                .languages
                                .extend(parse_space_separated_languages(value));
                        }
                        "variant" => match value {
                            "elegant" => family.variant = FONT_VARIANT_ELEGANT,
                            "compact" => family.variant = FONT_VARIANT_COMPACT,
                            _ => {}
                        },
                        _ => {}
                    }
                }
                self.current_family = Some(family);
                self.current_font = None;
            }
            HandlerKind::LmpFont => {
                let mut file = FontFileInfo::default();
                let mut fallback_for = String::new();
                for &(name, value) in attrs {
                    match name {
                        "weight" => {
                            if let Some(w) = parse_non_negative_integer_i32(value) {
                                file.weight = w;
                            }
                        }
                        "style" => match value {
                            "normal" => file.style = FontFileStyle::Normal,
                            "italic" => file.style = FontFileStyle::Italic,
                            _ => {}
                        },
                        "index" => {
                            if let Some(idx) = parse_non_negative_integer_i32(value) {
                                file.index = idx;
                            }
                        }
                        "fallbackFor" => {
                            fallback_for.clear();
                            fallback_for.push_str(value);
                        }
                        _ => {}
                    }
                }
                if let Some(family) = self.current_family.as_mut() {
                    if fallback_for.is_empty() {
                        let font_idx = family.fonts.len();
                        family.fonts.push(file);
                        self.current_font = Some(ActiveFontTarget::Main(font_idx));
                    } else {
                        let fb_idx = if let Some(pos) = family
                            .fallback_families
                            .iter()
                            .position(|(k, _)| k == &fallback_for)
                        {
                            pos
                        } else {
                            let mut new_fb = FontFamily::new(family.base_path.clone(), true);
                            new_fb.languages = family.languages.clone();
                            new_fb.variant = family.variant;
                            new_fb.order = family.order;
                            new_fb.fallback_for = fallback_for.clone();
                            family.fallback_families.push((fallback_for, new_fb));
                            family.fallback_families.len() - 1
                        };
                        let fb_fonts = &mut family.fallback_families[fb_idx].1.fonts;
                        let font_idx = fb_fonts.len();
                        fb_fonts.push(file);
                        self.current_font = Some(ActiveFontTarget::Fallback { fb_idx, font_idx });
                    }
                }
            }
            HandlerKind::LmpAxis => {
                let mut axis_tag: u32 = 0;
                let mut axis_style_value: i32 = 0;
                let mut tag_valid = false;
                let mut value_valid = false;

                let existing_axes: Vec<u32> = self
                    .current_font_mut()
                    .map(|f| f.variation_design_position.iter().map(|c| c.axis).collect())
                    .unwrap_or_default();

                for &(name, value) in attrs {
                    match name {
                        "tag" => {
                            let bytes = value.as_bytes();
                            if bytes.len() == 4 {
                                axis_tag = four_byte_tag(bytes[0], bytes[1], bytes[2], bytes[3]);
                                tag_valid = !existing_axes.contains(&axis_tag);
                            }
                        }
                        "stylevalue" => {
                            if let Some(fixed) = parse_fixed::<16>(value) {
                                axis_style_value = fixed;
                                value_valid = true;
                            }
                        }
                        _ => {}
                    }
                }

                if tag_valid && value_valid {
                    if let Some(font) = self.current_font_mut() {
                        font.variation_design_position.push(VariationCoord {
                            axis: axis_tag,
                            value: fixed_to_scalar(axis_style_value),
                        });
                    }
                }
            }
            HandlerKind::LmpAlias => {
                let mut alias_name = String::new();
                let mut to = String::new();
                let mut weight: i32 = 0;
                for &(name, value) in attrs {
                    match name {
                        "name" => alias_name = ascii_to_lowercase(value),
                        "to" => to = ascii_to_lowercase(value),
                        "weight" => {
                            if let Some(w) = parse_non_negative_integer_i32(value) {
                                weight = w;
                            }
                        }
                        _ => {}
                    }
                }

                let target_idx = self
                    .families
                    .iter()
                    .position(|fam| fam.names.iter().any(|n| n == &to));

                let Some(idx) = target_idx else {
                    return;
                };

                if weight != 0 {
                    let base_path = self.families[idx].base_path.clone();
                    let matching_fonts: Vec<FontFileInfo> = self.families[idx]
                        .fonts
                        .iter()
                        .filter(|f| f.weight == weight)
                        .cloned()
                        .collect();
                    let mut new_family = FontFamily::new(base_path, self.is_fallback);
                    new_family.names.push(alias_name);
                    new_family.fonts = matching_fonts;
                    self.families.push(new_family);
                } else {
                    self.families[idx].names.push(alias_name);
                }
            }
            HandlerKind::JbFamily => {
                let mut family = FontFamily::new(self.base_path.clone(), self.is_fallback);
                for &(_name, value) in attrs {
                    if let Some(order) = parse_non_negative_integer_i32(value) {
                        family.order = order;
                    }
                }
                self.current_family = Some(family);
                self.current_font = None;
            }
            HandlerKind::JbName => {
                if let Some(family) = self.current_family.as_mut() {
                    family.names.push(String::new());
                }
            }
            HandlerKind::JbFile => {
                if let Some(family) = self.current_family.as_mut() {
                    let mut new_file = FontFileInfo::default();
                    for &(name, value) in attrs {
                        match name {
                            "variant" => match value {
                                "elegant" => family.variant = FONT_VARIANT_ELEGANT,
                                "compact" => family.variant = FONT_VARIANT_COMPACT,
                                _ => {}
                            },
                            "lang" => {
                                let lang = Language::new(value);
                                if family.languages.is_empty() {
                                    family.languages.push(lang);
                                } else if family.languages[0] != lang {
                                    family.languages[0] = lang;
                                }
                            }
                            "index" => {
                                if let Some(idx) = parse_non_negative_integer_i32(value) {
                                    new_file.index = idx;
                                }
                            }
                            _ => {}
                        }
                    }
                    let font_idx = family.fonts.len();
                    family.fonts.push(new_file);
                    self.current_font = Some(ActiveFontTarget::Main(font_idx));
                }
            }
            HandlerKind::TopLevel
            | HandlerKind::LmpFamilySet
            | HandlerKind::JbFamilySet
            | HandlerKind::JbNameSet
            | HandlerKind::JbFileSet => {}
        }
    }

    fn on_end(&mut self, handler: HandlerKind) {
        match handler {
            HandlerKind::LmpFont => {
                if let Some(font) = self.current_font_mut() {
                    let trimmed = trim_xml_whitespace(&font.file_name).to_string();
                    font.file_name = trimmed;
                }
            }
            HandlerKind::LmpFamily | HandlerKind::JbFamily => {
                if let Some(family) = self.current_family.take() {
                    self.families.push(family);
                }
                self.current_font = None;
            }
            HandlerKind::LmpFamilyList => {
                self.current_family_list.clear();
            }
            _ => {}
        }
    }
}

/// Computes the Android system font base path (`"${ANDROID_ROOT}/fonts/"`).
pub fn system_base_path(android_root: Option<&str>) -> String {
    let mut s = String::from(android_root.unwrap_or(""));
    s.push_str("/fonts/");
    s
}

/// Scans `dir` (non-recursively, regular files only) for legacy locale fallback XML files
/// named `fallback_fonts-<locale>.xml` where `<locale>` has length >= 2.
pub fn collect_locale_fallback_files(dir: &Path) -> Vec<(String, PathBuf)> {
    let fixed_len = LOCALE_FALLBACK_FONTS_PREFIX.len() + LOCALE_FALLBACK_FONTS_SUFFIX.len();
    let min_size = fixed_len + 2;

    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut result = Vec::new();
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            continue;
        }
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if name.len() < min_size
            || !name.starts_with(LOCALE_FALLBACK_FONTS_PREFIX)
            || !name.ends_with(LOCALE_FALLBACK_FONTS_SUFFIX)
        {
            continue;
        }
        let locale =
            name[LOCALE_FALLBACK_FONTS_PREFIX.len()..name.len() - LOCALE_FALLBACK_FONTS_SUFFIX.len()]
                .to_string();
        result.push((locale, entry.path()));
    }
    result
}

/// Inserts vendor fallback font families into `fallback_fonts` respecting `FontFamily::order`.
/// Matches `mixin_vendor_fallback_font_families` in `SkFontMgr_android_parser.cpp`.
pub fn mixin_vendor_fallback_families(
    fallback_fonts: &mut Vec<FontFamily>,
    vendor_fonts: Vec<FontFamily>,
) {
    let mut current_order: i32 = -1;
    for family in vendor_fonts {
        let order = family.order;
        if order < 0 {
            if current_order < 0 {
                fallback_fonts.push(family);
            } else {
                let idx = (current_order as usize).min(fallback_fonts.len());
                fallback_fonts.insert(idx, family);
                current_order += 1;
            }
        } else {
            let idx = (order as usize).min(fallback_fonts.len());
            fallback_fonts.insert(idx, family);
            current_order = order + 1;
        }
    }
}

/// Orchestrates `SkFontMgr_Android_Parser::GetCustomFontFamilies` using the supplied XML parser callback.
///
/// `parse_file(filename, base_path, is_fallback, out_families) -> version` (negative on error).
pub fn get_custom_font_families_with<F>(
    font_families: &mut Vec<FontFamily>,
    base_path: &str,
    fonts_xml: Option<&str>,
    fallback_fonts_xml: Option<&str>,
    lang_fallback_fonts_dir: Option<&str>,
    parse_file: &mut F,
) where
    F: FnMut(&str, &str, bool, &mut Vec<FontFamily>) -> i32,
{
    if let Some(xml) = fonts_xml {
        parse_file(xml, base_path, false, font_families);
    }
    if let Some(fallback_xml) = fallback_fonts_xml {
        parse_file(fallback_xml, base_path, true, font_families);
    }
    if let Some(dir) = lang_fallback_fonts_dir {
        append_locale_fallback_families_with(font_families, Path::new(dir), base_path, parse_file);
    }
}

/// Helper matching `append_fallback_font_families_for_locale`.
pub fn append_locale_fallback_families_with<F>(
    fallback_fonts: &mut Vec<FontFamily>,
    dir: &Path,
    base_path: &str,
    parse_file: &mut F,
) where
    F: FnMut(&str, &str, bool, &mut Vec<FontFamily>) -> i32,
{
    for (locale, path) in collect_locale_fallback_files(dir) {
        let Some(path_str) = path.to_str() else {
            continue;
        };
        let mut lang_fonts = Vec::new();
        parse_file(path_str, base_path, true, &mut lang_fonts);
        for mut family in lang_fonts {
            family.languages.push(Language::new(locale.clone()));
            fallback_fonts.push(family);
        }
    }
}

/// Orchestrates `SkFontMgr_Android_Parser::GetSystemFontFamilies` using the supplied XML parser callback.
pub fn get_system_font_families_with<F>(
    font_families: &mut Vec<FontFamily>,
    android_root: Option<&str>,
    parse_file: &mut F,
) where
    F: FnMut(&str, &str, bool, &mut Vec<FontFamily>) -> i32,
{
    let base_path = system_base_path(android_root);
    let initial_count = font_families.len();
    let mut version = parse_file(LMP_SYSTEM_FONTS_FILE, &base_path, false, font_families);
    if version < 0 || font_families.len() == initial_count {
        version = parse_file(OLD_SYSTEM_FONTS_FILE, &base_path, false, font_families);
    }

    if version >= 21 {
        get_custom_font_families_with(
            font_families,
            &base_path,
            Some(PRODUCT_CUSTOMIZATION_FILE),
            None,
            None,
            parse_file,
        );
        return;
    }

    let mut fallback_fonts = Vec::new();
    parse_file(FALLBACK_FONTS_FILE, &base_path, true, &mut fallback_fonts);
    append_locale_fallback_families_with(
        &mut fallback_fonts,
        Path::new(LOCALE_FALLBACK_FONTS_SYSTEM_DIR),
        &base_path,
        parse_file,
    );

    let mut vendor_fonts = Vec::new();
    parse_file(VENDOR_FONTS_FILE, &base_path, true, &mut vendor_fonts);
    append_locale_fallback_families_with(
        &mut vendor_fonts,
        Path::new(LOCALE_FALLBACK_FONTS_VENDOR_DIR),
        &base_path,
        parse_file,
    );

    mixin_vendor_fallback_families(&mut fallback_fonts, vendor_fonts);
    font_families.extend(fallback_fonts);
}
