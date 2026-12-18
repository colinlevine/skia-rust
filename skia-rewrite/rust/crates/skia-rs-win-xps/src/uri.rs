//! GUID formatting, OPC part URI generation, and XPS resource dictionary key deduplication.

use std::collections::HashMap;
use skia_rs_win_ports::utf::utf8_to_utf16_nul;

/// Expected length of a formatted GUID string including NUL terminator (`36 + 1 = 37`).
pub const GUID_ID_LEN: usize = 37;

/// Language tag for unknown language per XPS Spec 2.3.5.1.
pub const XPS_LANGUAGE_UNDETERMINED: &str = "und";

/// Well-known OPC part URIs for XPS packages.
pub const FIXED_DOCUMENT_SEQUENCE_URI: &str = "/FixedDocumentSequence.fdseq";
pub const FIXED_DOCUMENT_URI: &str = "/Documents/1/FixedDocument.fdoc";

/// Platform-neutral representation of a Windows `GUID`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct XpsGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

impl XpsGuid {
    /// Constructs a deterministic RFC 4122 Type 4 UUID matching `#ifdef SK_XPS_USE_DETERMINISTIC_IDS`.
    pub const fn deterministic(next_id: u32) -> Self {
        Self {
            data1: next_id,
            data2: 0,
            data3: 0x4000,
            data4: [0x80, 0, 0, 0, 0, 0, 0, 0],
        }
    }
}

/// Formats a GUID into uppercase hexadecimal with the specified separator character:
/// `XXXXXXXX{sep}XXXX{sep}XXXX{sep}XXXX{sep}XXXXXXXXXXXX` (36 chars).
///
/// Exact match to `format_guid` in `SkXPSDevice.cpp`.
pub fn format_guid(guid: XpsGuid, sep: char) -> String {
    format!(
        "{:08X}{}{:04X}{}{:04X}{}{:02X}{:02X}{}{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        guid.data1,
        sep,
        guid.data2,
        sep,
        guid.data3,
        sep,
        guid.data4[0],
        guid.data4[1],
        sep,
        guid.data4[2],
        guid.data4[3],
        guid.data4[4],
        guid.data4[5],
        guid.data4[6],
        guid.data4[7],
    )
}

/// Formats a GUID as a NUL-terminated UTF-16 buffer (37 code units for BMP `sep`).
pub fn format_guid_utf16(guid: XpsGuid, sep: char) -> Vec<u16> {
    utf8_to_utf16_nul(format_guid(guid, sep).as_bytes())
}

/// Returns the OPC part URI for `/FixedDocumentSequence.fdseq` as NUL-terminated UTF-16.
pub fn fixed_document_sequence_uri_utf16() -> Vec<u16> {
    utf8_to_utf16_nul(FIXED_DOCUMENT_SEQUENCE_URI.as_bytes())
}

/// Returns the OPC part URI for `/Documents/1/FixedDocument.fdoc` as NUL-terminated UTF-16.
pub fn fixed_document_uri_utf16() -> Vec<u16> {
    utf8_to_utf16_nul(FIXED_DOCUMENT_URI.as_bytes())
}

/// Returns the OPC part URI for a fixed page (`/Documents/1/Pages/{page_num}.fpage`).
pub fn page_part_uri(page_num: u32) -> String {
    format!("/Documents/1/Pages/{}.fpage", page_num)
}

/// Returns the NUL-terminated UTF-16 OPC part URI for a fixed page.
pub fn page_part_uri_utf16(page_num: u32) -> Vec<u16> {
    utf8_to_utf16_nul(page_part_uri(page_num).as_bytes())
}

/// Returns the OPC part URI for a thumbnail image:
/// - `page_num > 0`: `/Documents/1/Metadata/{page_num}.png`
/// - `page_num == 0`: `/Metadata/{guid}.png`
pub fn thumbnail_part_uri(page_num: u32, guid: XpsGuid) -> String {
    if page_num > 0 {
        format!("/Documents/1/Metadata/{}.png", page_num)
    } else {
        format!("/Metadata/{}.png", format_guid(guid, '-'))
    }
}

/// Returns the NUL-terminated UTF-16 OPC part URI for a thumbnail image.
pub fn thumbnail_part_uri_utf16(page_num: u32, guid: XpsGuid) -> Vec<u16> {
    utf8_to_utf16_nul(thumbnail_part_uri(page_num, guid).as_bytes())
}

/// Returns the OPC part URI for an embedded image resource
/// (`/Documents/1/Resources/Images/{guid}.png`).
pub fn image_part_uri(guid: XpsGuid) -> String {
    format!("/Documents/1/Resources/Images/{}.png", format_guid(guid, '-'))
}

/// Returns the NUL-terminated UTF-16 OPC part URI for an embedded image resource.
pub fn image_part_uri_utf16(guid: XpsGuid) -> Vec<u16> {
    utf8_to_utf16_nul(image_part_uri(guid).as_bytes())
}

/// Returns the OPC part URI for an embedded obfuscated OpenType font resource
/// (`/Resources/Fonts/{guid}.odttf`).
pub fn font_part_uri(guid: XpsGuid) -> String {
    format!("/Resources/Fonts/{}.odttf", format_guid(guid, '-'))
}

/// Returns the NUL-terminated UTF-16 OPC part URI for an embedded font resource.
pub fn font_part_uri_utf16(guid: XpsGuid) -> Vec<u16> {
    utf8_to_utf16_nul(font_part_uri(guid).as_bytes())
}

/// Result of inserting/looking up a resource in [`XpsResourceDictionary`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XpsResourceEntry {
    pub key: String,
    pub newly_inserted: bool,
}

/// Deduplicating XPS resource dictionary key allocator.
///
/// Guarantees every generated `x:Key` starts with an ASCII letter (never a bare digit,
/// per XPS/XAML identifier rules noted in `SkXPSDevice.h`), and deduplicates identical
/// resource signatures to the same key.
#[derive(Clone, Debug, Default)]
pub struct XpsResourceDictionary {
    prefix: String,
    next_index: u64,
    by_signature: HashMap<Vec<u8>, String>,
}

impl XpsResourceDictionary {
    /// Creates a new resource dictionary with the given key prefix (sanitized to start with
    /// an ASCII letter; defaults to `"R"` if empty or invalid).
    pub fn new(prefix: &str) -> Self {
        let mut clean: String = prefix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if clean
            .chars()
            .next()
            .map(|c| !c.is_ascii_alphabetic())
            .unwrap_or(true)
        {
            clean.insert(0, 'R');
        }
        Self {
            prefix: clean,
            next_index: 0,
            by_signature: HashMap::new(),
        }
    }

    /// Returns the existing `x:Key` for `signature` if already registered, or allocates a new
    /// unique `x:Key` and records it.
    pub fn intern(&mut self, signature: &[u8]) -> XpsResourceEntry {
        if let Some(existing) = self.by_signature.get(signature) {
            return XpsResourceEntry {
                key: existing.clone(),
                newly_inserted: false,
            };
        }
        let key = format!("{}_{}", self.prefix, self.next_index);
        self.next_index += 1;
        self.by_signature.insert(signature.to_vec(), key.clone());
        XpsResourceEntry {
            key,
            newly_inserted: true,
        }
    }

    pub fn len(&self) -> usize {
        self.by_signature.len()
    }

    pub fn is_empty(&self) -> bool {
        self.by_signature.is_empty()
    }
}

/// Deterministic GUID counter matching `SkXPSDevice::fNextId`.
#[derive(Clone, Debug, Default)]
pub struct DeterministicGuidGen {
    next_id: u32,
}

impl DeterministicGuidGen {
    pub const fn new(start: u32) -> Self {
        Self { next_id: start }
    }

    pub fn next_guid(&mut self) -> XpsGuid {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        XpsGuid::deterministic(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_win_ports::utf::utf16_nul_to_utf8;

    #[test]
    fn format_guid_matches_upstream_printf() {
        let g = XpsGuid {
            data1: 0x0123_4567,
            data2: 0x89AB,
            data3: 0x4CDE,
            data4: [0x80, 0x01, 0x23, 0x45, 0x67, 0x89, 0xAB, 0xCD],
        };
        assert_eq!(
            format_guid(g, '-'),
            "01234567-89AB-4CDE-8001-23456789ABCD"
        );
        assert_eq!(
            format_guid(g, '_'),
            "01234567_89AB_4CDE_8001_23456789ABCD"
        );
        let u16s = format_guid_utf16(g, '-');
        assert_eq!(u16s.len(), GUID_ID_LEN);
        assert_eq!(*u16s.last().unwrap(), 0);
    }

    #[test]
    fn deterministic_guid_sequence() {
        let mut gen = DeterministicGuidGen::new(0);
        let g0 = gen.next_guid();
        let g1 = gen.next_guid();
        assert_eq!(
            format_guid(g0, '-'),
            "00000000-0000-4000-8000-000000000000"
        );
        assert_eq!(
            format_guid(g1, '-'),
            "00000001-0000-4000-8000-000000000000"
        );
    }

    #[test]
    fn opc_part_uris_exact_format() {
        let g = XpsGuid::deterministic(42);
        assert_eq!(
            utf16_nul_to_utf8(&fixed_document_sequence_uri_utf16()),
            b"/FixedDocumentSequence.fdseq"
        );
        assert_eq!(
            utf16_nul_to_utf8(&fixed_document_uri_utf16()),
            b"/Documents/1/FixedDocument.fdoc"
        );
        assert_eq!(page_part_uri(3), "/Documents/1/Pages/3.fpage");
        assert_eq!(
            thumbnail_part_uri(2, g),
            "/Documents/1/Metadata/2.png"
        );
        assert_eq!(
            thumbnail_part_uri(0, g),
            "/Metadata/0000002A-0000-4000-8000-000000000000.png"
        );
        assert_eq!(
            image_part_uri(g),
            "/Documents/1/Resources/Images/0000002A-0000-4000-8000-000000000000.png"
        );
        assert_eq!(
            font_part_uri(g),
            "/Resources/Fonts/0000002A-0000-4000-8000-000000000000.odttf"
        );
    }

    #[test]
    fn resource_dictionary_deduplicates_and_sanitizes_keys() {
        let mut dict = XpsResourceDictionary::new("123brush");
        let e1 = dict.intern(b"solid:ff0000ff");
        assert!(e1.newly_inserted);
        assert!(e1.key.starts_with('R'));

        let e2 = dict.intern(b"solid:ff0000ff");
        assert!(!e2.newly_inserted);
        assert_eq!(e1.key, e2.key);

        let e3 = dict.intern(b"solid:00ff00ff");
        assert!(e3.newly_inserted);
        assert_ne!(e1.key, e3.key);
        assert_eq!(dict.len(), 2);
    }
}
