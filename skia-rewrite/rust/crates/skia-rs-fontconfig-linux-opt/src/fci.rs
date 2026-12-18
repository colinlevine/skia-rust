//! `SkFontConfigInterface`, `SkFontConfigInterfaceDirect`, and `SkFontMgr_FontConfigInterface`
//! logic in safe Rust:
//! - `FontIdentity` 4-byte-aligned serialization/deserialization
//! - Metric-compatible font equivalence classes (all 18 classes / 54 names including CJK UTF-8)
//! - Fallback family allowlist & substitute acceptability checks
//! - SFNT format filtering & family-length bounds
//! - Bounded LRU `FciRequestCache` (32 KiB default budget, matching `SkFontRequestCache`)

use std::collections::VecDeque;

use crate::fontconfig_style::{FontStyle, MAX_FONT_FAMILY_LENGTH};

/// Maximum number of `FC_FAMILY` values scanned on a matched pattern in `isAcceptableMatch`.
pub const FCI_MAX_POST_MATCH_FAMILIES: usize = 255;

/// Default maximum byte budget of `SkFontRequestCache` (`1 << 15 = 32768`).
pub const FCI_REQUEST_CACHE_MAX_SIZE: usize = 1 << 15;

/// Rust mirror of `SkFontConfigInterface::FontIdentity`.
#[derive(Debug, Clone)]
pub struct FontIdentity {
    pub id: u32,
    pub ttc_index: i32,
    pub style: FontStyle,
    pub path: String,
}

impl Default for FontIdentity {
    fn default() -> Self {
        Self {
            id: 0,
            ttc_index: 0,
            style: FontStyle::normal(),
            path: String::new(),
        }
    }
}

/// Matches `SkFontConfigInterface::FontIdentity::operator==` (compares `id`, `ttc_index`, `path`).
impl PartialEq for FontIdentity {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.ttc_index == other.ttc_index && self.path == other.path
    }
}

impl Eq for FontIdentity {}

#[inline]
const fn align4(n: usize) -> usize {
    (n + 3) & !3
}

impl FontIdentity {
    /// Fixed header size before the string payload:
    /// `fID (4) + fTTCIndex (4) + strLen (4) + weight (4) + width (4) + slant (1) = 21`.
    pub const HEADER_BYTES: usize = 4 + 4 + 4 + 4 + 4 + 1;

    /// Returns the exact number of bytes written by `write_to_memory` (padded to a multiple of 4).
    pub fn serialized_size(&self) -> usize {
        align4(Self::HEADER_BYTES + self.path.len())
    }

    /// Serializes this `FontIdentity` into `out` (which must have length >= `serialized_size()`),
    /// returning the number of bytes written.
    pub fn write_to_slice(&self, out: &mut [u8]) -> Option<usize> {
        let total = self.serialized_size();
        if out.len() < total {
            return None;
        }
        let path_bytes = self.path.as_bytes();
        let str_len = u32::try_from(path_bytes.len()).ok()?;

        out[0..4].copy_from_slice(&self.id.to_ne_bytes());
        out[4..8].copy_from_slice(&self.ttc_index.to_ne_bytes());
        out[8..12].copy_from_slice(&str_len.to_ne_bytes());
        out[12..16].copy_from_slice(&self.style.weight.to_ne_bytes());
        out[16..20].copy_from_slice(&self.style.width.to_ne_bytes());
        out[20] = self.style.slant;
        let end = Self::HEADER_BYTES + path_bytes.len();
        out[Self::HEADER_BYTES..end].copy_from_slice(path_bytes);
        for b in &mut out[end..total] {
            *b = 0;
        }
        Some(total)
    }

    /// Convenience helper returning a newly allocated serialized buffer.
    pub fn write_to_vec(&self) -> Vec<u8> {
        let mut buf = vec![0u8; self.serialized_size()];
        let written = self.write_to_slice(&mut buf).unwrap_or(0);
        buf.truncate(written);
        buf
    }

    /// Deserializes a `FontIdentity` from `bytes`, returning `(identity, bytes_read)`.
    pub fn read_from_slice(bytes: &[u8]) -> Option<(Self, usize)> {
        if bytes.len() < Self::HEADER_BYTES {
            return None;
        }
        let id = u32::from_ne_bytes(bytes[0..4].try_into().ok()?);
        let ttc_index = i32::from_ne_bytes(bytes[4..8].try_into().ok()?);
        let str_len = u32::from_ne_bytes(bytes[8..12].try_into().ok()?) as usize;
        let weight = u32::from_ne_bytes(bytes[12..16].try_into().ok()?) as i32;
        let width = u32::from_ne_bytes(bytes[16..20].try_into().ok()?) as i32;
        let slant = bytes[20];

        let str_end = Self::HEADER_BYTES.checked_add(str_len)?;
        if str_end > bytes.len() {
            return None;
        }
        let path = String::from_utf8_lossy(&bytes[Self::HEADER_BYTES..str_end]).into_owned();
        let aligned_end = align4(str_end).min(bytes.len());

        Some((
            Self {
                id,
                ttc_index,
                style: FontStyle::new(weight, width, slant),
                path,
            },
            aligned_end,
        ))
    }
}

/// Metric-compatible font equivalence classes matching `SkFontConfigInterface_direct.cpp`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[repr(u32)]
pub enum FontEquivClass {
    Other = 0,
    Sans = 1,
    Serif = 2,
    Mono = 3,
    Symbol = 4,
    PGothic = 5,
    Gothic = 6,
    PMincho = 7,
    Mincho = 8,
    SimSun = 9,
    NSimSun = 10,
    SimHei = 11,
    PMingLiU = 12,
    MingLiU = 13,
    PMingLiUHK = 14,
    MingLiUHK = 15,
    Cambria = 16,
    Calibri = 17,
}

const FONT_EQUIV_MAP: &[(FontEquivClass, &str)] = &[
    (FontEquivClass::Sans, "Arial"),
    (FontEquivClass::Sans, "Arimo"),
    (FontEquivClass::Sans, "Liberation Sans"),
    (FontEquivClass::Serif, "Times New Roman"),
    (FontEquivClass::Serif, "Tinos"),
    (FontEquivClass::Serif, "Liberation Serif"),
    (FontEquivClass::Mono, "Courier New"),
    (FontEquivClass::Mono, "Cousine"),
    (FontEquivClass::Mono, "Liberation Mono"),
    (FontEquivClass::Symbol, "Symbol"),
    (FontEquivClass::Symbol, "Symbol Neu"),
    // ＭＳ Ｐゴシック
    (FontEquivClass::PGothic, "MS PGothic"),
    (FontEquivClass::PGothic, "\u{ff2d}\u{ff33} \u{ff30}\u{30b4}\u{30b7}\u{30c3}\u{30af}"),
    (FontEquivClass::PGothic, "Noto Sans CJK JP"),
    (FontEquivClass::PGothic, "IPAPGothic"),
    (FontEquivClass::PGothic, "MotoyaG04Gothic"),
    // ＭＳ ゴシック
    (FontEquivClass::Gothic, "MS Gothic"),
    (FontEquivClass::Gothic, "\u{ff2d}\u{ff33} \u{30b4}\u{30b7}\u{30c3}\u{30af}"),
    (FontEquivClass::Gothic, "Noto Sans Mono CJK JP"),
    (FontEquivClass::Gothic, "IPAGothic"),
    (FontEquivClass::Gothic, "MotoyaG04GothicMono"),
    // ＭＳ Ｐ明朝
    (FontEquivClass::PMincho, "MS PMincho"),
    (FontEquivClass::PMincho, "\u{ff2d}\u{ff33} \u{ff30}\u{660e}\u{671d}"),
    (FontEquivClass::PMincho, "Noto Serif CJK JP"),
    (FontEquivClass::PMincho, "IPAPMincho"),
    (FontEquivClass::PMincho, "MotoyaG04Mincho"),
    // ＭＳ 明朝
    (FontEquivClass::Mincho, "MS Mincho"),
    (FontEquivClass::Mincho, "\u{ff2d}\u{ff33} \u{660e}\u{671d}"),
    (FontEquivClass::Mincho, "Noto Serif CJK JP"),
    (FontEquivClass::Mincho, "IPAMincho"),
    (FontEquivClass::Mincho, "MotoyaG04MinchoMono"),
    // 宋体
    (FontEquivClass::SimSun, "Simsun"),
    (FontEquivClass::SimSun, "\u{5b8b}\u{4f53}"),
    (FontEquivClass::SimSun, "Noto Serif CJK SC"),
    (FontEquivClass::SimSun, "MSung GB18030"),
    (FontEquivClass::SimSun, "Song ASC"),
    // 新宋体
    (FontEquivClass::NSimSun, "NSimsun"),
    (FontEquivClass::NSimSun, "\u{65b0}\u{5b8b}\u{4f53}"),
    (FontEquivClass::NSimSun, "Noto Serif CJK SC"),
    (FontEquivClass::NSimSun, "MSung GB18030"),
    (FontEquivClass::NSimSun, "N Song ASC"),
    // 黑体
    (FontEquivClass::SimHei, "Simhei"),
    (FontEquivClass::SimHei, "\u{9ed1}\u{4f53}"),
    (FontEquivClass::SimHei, "Noto Sans CJK SC"),
    (FontEquivClass::SimHei, "MYingHeiGB18030"),
    (FontEquivClass::SimHei, "MYingHeiB5HK"),
    // 新細明體
    (FontEquivClass::PMingLiU, "PMingLiU"),
    (FontEquivClass::PMingLiU, "\u{65b0}\u{7d30}\u{660e}\u{9ad4}"),
    (FontEquivClass::PMingLiU, "Noto Serif CJK TC"),
    (FontEquivClass::PMingLiU, "MSung B5HK"),
    // 細明體
    (FontEquivClass::MingLiU, "MingLiU"),
    (FontEquivClass::MingLiU, "\u{7d30}\u{660e}\u{9ad4}"),
    (FontEquivClass::MingLiU, "Noto Serif CJK TC"),
    (FontEquivClass::MingLiU, "MSung B5HK"),
    // 新細明體_HKSCS
    (FontEquivClass::PMingLiUHK, "PMingLiU_HKSCS"),
    (FontEquivClass::PMingLiUHK, "\u{65b0}\u{7d30}\u{660e}\u{9ad4}_HKSCS"),
    (FontEquivClass::PMingLiUHK, "Noto Serif CJK TC"),
    (FontEquivClass::PMingLiUHK, "MSung B5HK"),
    // 細明體_HKSCS
    (FontEquivClass::MingLiUHK, "MingLiU_HKSCS"),
    (FontEquivClass::MingLiUHK, "\u{7d30}\u{660e}\u{9ad4}_HKSCS"),
    (FontEquivClass::MingLiUHK, "Noto Serif CJK TC"),
    (FontEquivClass::MingLiUHK, "MSung B5HK"),
    // Cambria
    (FontEquivClass::Cambria, "Cambria"),
    (FontEquivClass::Cambria, "Caladea"),
    // Calibri
    (FontEquivClass::Calibri, "Calibri"),
    (FontEquivClass::Calibri, "Carlito"),
];

/// Returns the equivalence class for `fontname` (ASCII case-insensitive, matching `strcasecmp`).
pub fn get_font_equiv_class(fontname: &str) -> FontEquivClass {
    for &(clazz, name) in FONT_EQUIV_MAP {
        if name.eq_ignore_ascii_case(fontname) {
            return clazz;
        }
    }
    FontEquivClass::Other
}

/// Returns `true` if `font_a` and `font_b` belong to the same non-`Other` equivalence class.
pub fn is_metric_compatible_replacement(font_a: &str, font_b: &str) -> bool {
    let class_a = get_font_equiv_class(font_a);
    let class_b = get_font_equiv_class(font_b);
    class_a != FontEquivClass::Other && class_a == class_b
}

/// Returns `true` if a request for `family` allows arbitrary FontConfig fallback.
pub fn is_fallback_font_allowed(family: &str) -> bool {
    family.is_empty()
        || family.eq_ignore_ascii_case("sans")
        || family.eq_ignore_ascii_case("serif")
        || family.eq_ignore_ascii_case("monospace")
}

/// Returns `true` if `font_format` is an SFNT format (`"TrueType"` or `"CFF"`).
pub fn is_sfnt_font_format(font_format: Option<&str>) -> bool {
    matches!(font_format, Some("TrueType" | "CFF"))
}

/// Returns `true` if `family` exceeds `kMaxFontFamilyLength` (`2048` bytes).
#[inline]
pub fn is_family_name_too_long(family: &str) -> bool {
    family.len() > MAX_FONT_FAMILY_LENGTH
}

/// Evaluates whether a single `post_match_family` entry from a matched `FcPattern` satisfies
/// `SkFontConfigInterfaceDirect::isAcceptableMatch`.
pub fn is_single_post_match_acceptable(
    requested_family: &str,
    post_config_family: &str,
    post_match_family: &str,
) -> bool {
    post_config_family.eq_ignore_ascii_case(post_match_family)
        || requested_family.eq_ignore_ascii_case(post_match_family)
        || is_metric_compatible_replacement(requested_family, post_match_family)
}

/// Evaluates `SkFontConfigInterfaceDirect::isAcceptableMatch` over up to 255 `FC_FAMILY` values.
pub fn is_acceptable_match(
    requested_family: &str,
    post_config_family: &str,
    post_match_families: &[&str],
) -> bool {
    if is_fallback_font_allowed(requested_family) {
        return true;
    }
    post_match_families
        .iter()
        .take(FCI_MAX_POST_MATCH_FAMILIES)
        .any(|pm| is_single_post_match_acceptable(requested_family, post_config_family, pm))
}

/// Bounded LRU request cache mirroring `SkFontRequestCache` (`kMaxSize = 1 << 15`).
///
/// Stores opaque pointer-sized handles (`usize`, representing retained `SkTypeface*` or `0`
/// for cached null results) keyed by `(family_name, FontStyle)`.
#[derive(Debug)]
pub struct FciRequestCache {
    max_bytes: usize,
    total_bytes: usize,
    entries: VecDeque<FciCacheEntry>,
}

#[derive(Debug, Clone)]
struct FciCacheEntry {
    name: String,
    style: FontStyle,
    handle: usize,
    bytes: usize,
}

impl FciRequestCache {
    pub fn new(max_bytes: usize) -> Self {
        Self {
            max_bytes,
            total_bytes: 0,
            entries: VecDeque::new(),
        }
    }

    #[inline]
    fn entry_bytes(name_len: usize) -> usize {
        // Matches SkFontRequestCache::Result::bytesUsed():
        // sizeof(SkResourceCache::Key)(~32) + sizeof(SkFontStyle)(4) + SkAlign4(nameLen) + sizeof(sk_sp)(8)
        32 + 4 + align4(name_len) + std::mem::size_of::<usize>()
    }

    /// Looks up `(name, style)` and promotes it to MRU. Returns `Some(handle)` on hit.
    pub fn find(&mut self, name: &str, style: FontStyle) -> Option<usize> {
        let pos = self
            .entries
            .iter()
            .position(|e| e.style == style && e.name == name)?;
        let entry = self.entries.remove(pos)?;
        let handle = entry.handle;
        self.entries.push_front(entry);
        Some(handle)
    }

    /// Inserts or replaces `(name, style) -> handle` and returns any evicted handles so the
    /// caller can release their refcounts.
    pub fn insert(&mut self, name: &str, style: FontStyle, handle: usize) -> Vec<usize> {
        let mut evicted = Vec::new();
        if let Some(pos) = self
            .entries
            .iter()
            .position(|e| e.style == style && e.name == name)
        {
            if let Some(old) = self.entries.remove(pos) {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
                if old.handle != 0 {
                    evicted.push(old.handle);
                }
            }
        }

        let bytes = Self::entry_bytes(name.len());
        self.entries.push_front(FciCacheEntry {
            name: name.to_string(),
            style,
            handle,
            bytes,
        });
        self.total_bytes = self.total_bytes.saturating_add(bytes);

        while self.total_bytes > self.max_bytes && self.entries.len() > 1 {
            if let Some(old) = self.entries.pop_back() {
                self.total_bytes = self.total_bytes.saturating_sub(old.bytes);
                if old.handle != 0 {
                    evicted.push(old.handle);
                }
            }
        }
        evicted
    }

    /// Drains all entries and returns all non-zero stored handles for cleanup.
    pub fn clear(&mut self) -> Vec<usize> {
        self.total_bytes = 0;
        self.entries
            .drain(..)
            .filter_map(|e| (e.handle != 0).then_some(e.handle))
            .collect()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fontconfig_style::{SK_SLANT_ITALIC, SK_SLANT_UPRIGHT};

    #[test]
    fn font_identity_serialization_roundtrip_and_alignment() {
        // Matches SkFontConfigInterface_direct.cpp's debug unittest: "Hello world" (len 11 -> 32 bytes)
        let iden0 = FontIdentity {
            id: 10,
            ttc_index: 2,
            style: FontStyle::new(300, 6, SK_SLANT_ITALIC),
            path: "Hello world".to_string(),
        };
        assert_eq!(iden0.serialized_size(), 32);
        let bytes = iden0.write_to_vec();
        assert_eq!(bytes.len(), 32);

        let (iden1, read_bytes) = FontIdentity::read_from_slice(&bytes).expect("valid decode");
        assert_eq!(read_bytes, 32);
        assert_eq!(iden0, iden1);
        assert_eq!(iden0.style, iden1.style);

        // Non-aligned string lengths (0, 1, 2, 3, 4, 17) must all roundtrip cleanly & align4.
        for len in [0usize, 1, 2, 3, 4, 17] {
            let path = "a".repeat(len);
            let id = FontIdentity {
                id: len as u32,
                ttc_index: -(len as i32),
                style: FontStyle::new(400, 5, SK_SLANT_UPRIGHT),
                path,
            };
            let buf = id.write_to_vec();
            assert_eq!(buf.len() % 4, 0);
            assert_eq!(buf.len(), id.serialized_size());
            let (decoded, consumed) = FontIdentity::read_from_slice(&buf).expect("decode");
            assert_eq!(consumed, buf.len());
            assert_eq!(decoded, id);
            assert_eq!(decoded.style, id.style);
        }
    }

    #[test]
    fn font_identity_rejects_truncated_buffer() {
        assert!(FontIdentity::read_from_slice(&[0u8; 10]).is_none());
        let id = FontIdentity {
            id: 1,
            ttc_index: 0,
            style: FontStyle::normal(),
            path: "/usr/share/fonts/test.ttf".to_string(),
        };
        let buf = id.write_to_vec();
        assert!(FontIdentity::read_from_slice(&buf[..FontIdentity::HEADER_BYTES + 2]).is_none());
    }

    #[test]
    fn metric_compatible_equivalence_classes() {
        assert!(is_metric_compatible_replacement("Arial", "Arimo"));
        assert!(is_metric_compatible_replacement("arial", "LIBERATION SANS"));
        assert!(is_metric_compatible_replacement("Times New Roman", "Tinos"));
        assert!(is_metric_compatible_replacement("Courier New", "Cousine"));
        assert!(is_metric_compatible_replacement("Cambria", "Caladea"));
        assert!(is_metric_compatible_replacement("Calibri", "Carlito"));
        assert!(is_metric_compatible_replacement("Simhei", "Noto Sans CJK SC"));
        assert!(is_metric_compatible_replacement("\u{9ed1}\u{4f53}", "Simhei"));
        assert!(is_metric_compatible_replacement("MS PGothic", "IPAPGothic"));
        assert!(is_metric_compatible_replacement(
            "\u{ff2d}\u{ff33} \u{ff30}\u{30b4}\u{30b7}\u{30c3}\u{30af}",
            "Noto Sans CJK JP"
        ));

        // Different classes or unknown fonts are NOT compatible.
        assert!(!is_metric_compatible_replacement("Arial", "Times New Roman"));
        assert!(!is_metric_compatible_replacement("UnknownA", "UnknownB"));
        assert!(!is_metric_compatible_replacement("Simhei", "Noto Sans CJK JP"));
    }

    #[test]
    fn fallback_and_acceptable_match_rules() {
        assert!(is_fallback_font_allowed(""));
        assert!(is_fallback_font_allowed("sans"));
        assert!(is_fallback_font_allowed("SERIF"));
        assert!(is_fallback_font_allowed("Monospace"));
        assert!(!is_fallback_font_allowed("sans-serif"));
        assert!(!is_fallback_font_allowed("Arial"));

        // Generic fallback always acceptable.
        assert!(is_acceptable_match("sans", "DejaVu Sans", &["Noto Sans"]));
        // Post-config substitution accepted (e.g. Arial -> Helvetica).
        assert!(is_acceptable_match("Arial", "Helvetica", &["Helvetica"]));
        // Requested family match accepted.
        assert!(is_acceptable_match(
            "Bitstream Vera Sans",
            "Arial",
            &["Bitstream Vera Sans"]
        ));
        // Metric-compatible replacement accepted.
        assert!(is_acceptable_match("Arial", "Arial", &["Liberation Sans"]));
        // Missing font rejected when top match is unrelated.
        assert!(!is_acceptable_match(
            "Monaco",
            "Monaco",
            &["Times New Roman"]
        ));
        // Simhei vs Noto Sans CJK JP rejected (matches FCITest_OnlyCheckFirstValidCandidate).
        assert!(!is_acceptable_match(
            "Simhei",
            "Simhei",
            &["Noto Sans CJK JP"]
        ));
    }

    #[test]
    fn sfnt_format_and_family_length_checks() {
        assert!(is_sfnt_font_format(Some("TrueType")));
        assert!(is_sfnt_font_format(Some("CFF")));
        assert!(!is_sfnt_font_format(Some("PCF")));
        assert!(!is_sfnt_font_format(None));

        assert!(!is_family_name_too_long(&"a".repeat(2048)));
        assert!(is_family_name_too_long(&"a".repeat(2049)));
    }

    #[test]
    fn request_cache_hits_lru_and_eviction() {
        let mut cache = FciRequestCache::new(128);
        let s = FontStyle::normal();
        assert!(cache.find("Roboto", s).is_none());

        assert!(cache.insert("Roboto", s, 0x1001).is_empty());
        assert_eq!(cache.find("Roboto", s), Some(0x1001));

        assert!(cache.insert("Ubuntu", s, 0x1002).is_empty());
        // Touch Roboto so Ubuntu becomes LRU.
        assert_eq!(cache.find("Roboto", s), Some(0x1001));

        // Insert a third entry exceeding 128 bytes -> Ubuntu should be evicted.
        let evicted = cache.insert("DejaVu Sans", s, 0x1003);
        assert_eq!(evicted, vec![0x1002]);
        assert!(cache.find("Ubuntu", s).is_none());
        assert_eq!(cache.find("Roboto", s), Some(0x1001));

        // Cached null (0) is preserved as Some(0) and not emitted as a handle to unref on clear.
        let _ = cache.insert("Missing", s, 0);
        assert_eq!(cache.find("Missing", s), Some(0));

        let remaining = cache.clear();
        assert!(!remaining.contains(&0));
        assert!(cache.is_empty());
    }
}
