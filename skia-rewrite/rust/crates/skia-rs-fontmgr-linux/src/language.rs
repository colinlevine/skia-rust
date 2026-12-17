//! BCP-47 language tag representation and fallback helpers (`SkLanguage`).

use crate::numbers::is_xml_whitespace;

/// Represents a BCP-47 language tag (`SkLanguage` in `SkFontMgr_android_parser.h/cpp`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Language {
    tag: String,
}

impl Language {
    #[inline]
    pub fn new(tag: impl Into<String>) -> Self {
        Self { tag: tag.into() }
    }

    #[inline]
    pub fn tag(&self) -> &str {
        &self.tag
    }

    #[inline]
    pub fn is_empty(&self) -> bool {
        self.tag.is_empty()
    }

    /// Performs BCP-47 parent fallback by stripping the rightmost `"-.*"`.
    /// Matches `SkLanguage::getParent()`.
    pub fn get_parent(&self) -> Self {
        Self {
            tag: Self::parent_tag(&self.tag).to_string(),
        }
    }

    /// Zero-allocation slice version of `SkLanguage::getParent()`.
    pub fn parent_tag(tag: &str) -> &str {
        match tag.rfind('-') {
            Some(pos) => &tag[..pos],
            None => "",
        }
    }

    /// Prefix match matching `lang.getTag().startsWith(langTag.c_str())` in `SkFontMgr_android.cpp`.
    #[inline]
    pub fn matches_prefix(&self, prefix: &str) -> bool {
        self.tag.starts_with(prefix)
    }
}

/// Parses XML-whitespace-separated BCP-47 language tags, matching
/// `parse_space_separated_languages` in `SkFontMgr_android_parser.cpp`.
pub fn parse_space_separated_languages(value: &str) -> Vec<Language> {
    let bytes = value.as_bytes();
    let len = bytes.len();
    let mut out = Vec::new();
    let mut i = 0usize;
    loop {
        while i < len && is_xml_whitespace(bytes[i]) {
            i += 1;
        }
        if i == len {
            break;
        }
        let mut j = i + 1;
        while j < len && !is_xml_whitespace(bytes[j]) {
            j += 1;
        }
        out.push(Language::new(&value[i..j]));
        i = j;
        if i == len {
            break;
        }
    }
    out
}
