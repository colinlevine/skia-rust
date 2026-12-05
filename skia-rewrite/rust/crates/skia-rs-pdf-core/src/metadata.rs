//! Safe Rust port of `src/pdf/SkPDFMetadata.cpp`.
//!
//! Handles PDF date formatting, ISO-8601 formatting, XML escaping, UUID v3
//! generation (MD5), UUID string formatting, and XMP packet generation.

use std::fmt::Write as _;

use crate::types::HEX_LOWER;

/// Date/time matching `SkPDF::DateTime`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(C)]
pub struct DateTime {
    pub time_zone_minutes: i16,
    pub year: u16,
    pub month: u8,
    pub day_of_week: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl DateTime {
    pub const ZERO: Self = Self {
        time_zone_minutes: 0,
        year: 0,
        month: 0,
        day_of_week: 0,
        day: 0,
        hour: 0,
        minute: 0,
        second: 0,
    };

    pub fn is_zero(&self) -> bool {
        *self == Self::ZERO
    }

    /// Formats as PDF date string: `D:YYYYMMDDHHmmSS+HH'mm'`.
    pub fn to_pdf_date(&self) -> String {
        let tz = self.time_zone_minutes as i32;
        let sign = if tz >= 0 { '+' } else { '-' };
        let abs_tz = tz.abs();
        let hours = abs_tz / 60;
        let mins = abs_tz % 60;
        let mut s = String::with_capacity(24);
        let _ = write!(
            &mut s,
            "D:{:04}{:02}{:02}{:02}{:02}{:02}{}{:02}'{:02}'",
            self.year as u32,
            self.month as u32,
            self.day as u32,
            self.hour as u32,
            self.minute as u32,
            self.second as u32,
            sign,
            hours,
            mins
        );
        s
    }

    /// Formats as ISO-8601 string: `YYYY-MM-DDTHH:mm:SS+HH:mm`.
    pub fn to_iso8601(&self) -> String {
        let tz = self.time_zone_minutes as i32;
        let sign = if tz >= 0 { '+' } else { '-' };
        let abs_tz = tz.abs();
        let hours = abs_tz / 60;
        let mins = abs_tz % 60;
        let mut s = String::with_capacity(25);
        let _ = write!(
            &mut s,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}{}{:02}:{:02}",
            self.year as u32,
            self.month as u32,
            self.day as u32,
            self.hour as u32,
            self.minute as u32,
            self.second as u32,
            sign,
            hours,
            mins
        );
        s
    }

    /// Serializes the raw little-endian bytes matching C++ `sizeof(SkPDF::DateTime)` (10 bytes).
    fn to_raw_bytes(&self) -> [u8; 10] {
        let tz = self.time_zone_minutes.to_ne_bytes();
        let yr = self.year.to_ne_bytes();
        [
            tz[0],
            tz[1],
            yr[0],
            yr[1],
            self.month,
            self.day_of_week,
            self.day,
            self.hour,
            self.minute,
            self.second,
        ]
    }
}

/// Metadata fields needed for Document Info Dict, UUID, and XMP generation.
#[derive(Debug, Clone, Default)]
pub struct MetadataFields<'a> {
    pub title: &'a str,
    pub author: &'a str,
    pub subject: &'a str,
    pub keywords: &'a str,
    pub creator: &'a str,
    pub producer: &'a str,
    pub creation: DateTime,
    pub modified: DateTime,
}

/// Escapes `&` -> `&amp;` and `<` -> `&lt;`, wrapping non-empty input with `before` and `after`.
/// Returns an empty string if `input` is empty.
/// Matches `escape_xml` in `src/pdf/SkPDFMetadata.cpp` identically.
pub fn escape_xml(input: &str, before: Option<&str>, after: Option<&str>) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut extra = 0usize;
    for &b in input.as_bytes() {
        if b == b'&' {
            extra += 4;
        } else if b == b'<' {
            extra += 3;
        }
    }
    let before_str = before.unwrap_or("");
    let after_str = after.unwrap_or("");
    let mut out = String::with_capacity(before_str.len() + input.len() + extra + after_str.len());
    out.push_str(before_str);
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            _ => out.push(ch),
        }
    }
    out.push_str(after_str);
    out
}

/// Formats a 16-byte UUID as lowercase `8-4-4-4-12` hex string (36 bytes).
pub fn uuid_to_string(uuid: &[u8; 16]) -> String {
    let mut out = Vec::with_capacity(36);
    let groups: [(usize, usize); 5] = [(0, 4), (4, 2), (6, 2), (8, 2), (10, 6)];
    for (g_idx, (start, count)) in groups.iter().enumerate() {
        if g_idx > 0 {
            out.push(b'-');
        }
        for &b in &uuid[*start..*start + *count] {
            out.push(HEX_LOWER[(b >> 4) as usize]);
            out.push(HEX_LOWER[(b & 0xF) as usize]);
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

// ============================================================================
// Pure safe-Rust MD5 (RFC 1321) for SkPDFMetadata::CreateUUID
// ============================================================================

struct Md5 {
    state: [u32; 4],
    byte_count: u64,
    buffer: [u8; 64],
    buf_len: usize,
}

impl Md5 {
    fn new() -> Self {
        Self {
            state: [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476],
            byte_count: 0,
            buffer: [0u8; 64],
            buf_len: 0,
        }
    }

    fn transform(state: &mut [u32; 4], block: &[u8; 64]) {
        const S: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22,
            5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
            4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23,
            6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        const K: [u32; 64] = [
            0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee,
            0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501,
            0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be,
            0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821,
            0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa,
            0xd62f105d, 0x02441453, 0xd8a1e681, 0xe7d3fbc8,
            0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
            0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a,
            0xfffa3942, 0x8771f681, 0x6d9d6122, 0xfde5380c,
            0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70,
            0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
            0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665,
            0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039,
            0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
            0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1,
            0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391,
        ];

        let mut m = [0u32; 16];
        for i in 0..16 {
            let j = i * 4;
            m[i] = u32::from_le_bytes([block[j], block[j + 1], block[j + 2], block[j + 3]]);
        }

        let [mut a, mut b, mut c, mut d] = *state;
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | ((!b) & d), i),
                16..=31 => ((d & b) | ((!d) & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | (!d)), (7 * i) % 16),
            };
            let temp = d;
            d = c;
            c = b;
            let sum = a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]);
            b = b.wrapping_add(sum.rotate_left(S[i]));
            a = temp;
        }
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
    }

    fn update(&mut self, mut data: &[u8]) {
        self.byte_count += data.len() as u64;
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buffer[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let blk = self.buffer;
                Self::transform(&mut self.state, &blk);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[..64]);
            Self::transform(&mut self.state, &blk);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finish(mut self) -> [u8; 16] {
        let bit_len = self.byte_count.wrapping_mul(8);
        self.update(&[0x80]);
        if self.buf_len > 56 {
            let pad = [0u8; 64];
            self.update(&pad[..64 - self.buf_len]);
        }
        if self.buf_len < 56 {
            let pad = [0u8; 56];
            self.update(&pad[..56 - self.buf_len]);
        }
        self.update(&bit_len.to_le_bytes());
        let mut digest = [0u8; 16];
        for (i, &w) in self.state.iter().enumerate() {
            digest[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
        digest
    }
}

/// Creates a PDF document/instance UUID matching `SkPDFMetadata::CreateUUID`.
pub fn create_uuid(metadata: &MetadataFields<'_>, msec: f64, now: DateTime) -> [u8; 16] {
    let mut md5 = Md5::new();
    md5.update(b"org.skia.pdf\n");
    md5.update(&msec.to_ne_bytes());
    md5.update(&now.to_raw_bytes());
    md5.update(&metadata.creation.to_raw_bytes());
    md5.update(&metadata.modified.to_raw_bytes());

    let keys_and_vals: [(&[u8], &[u8]); 6] = [
        (b"Title", metadata.title.as_bytes()),
        (b"Author", metadata.author.as_bytes()),
        (b"Subject", metadata.subject.as_bytes()),
        (b"Keywords", metadata.keywords.as_bytes()),
        (b"Creator", metadata.creator.as_bytes()),
        (b"Producer", metadata.producer.as_bytes()),
    ];
    for (k, v) in keys_and_vals {
        md5.update(k);
        md5.update(b"\x1F");
        md5.update(v);
        md5.update(b"\x1E");
    }

    let mut digest = md5.finish();
    // Matches RFC 4122 bit setting in SkPDFMetadata.cpp (lines 109-110).
    digest[6] = (digest[6] & 0x0F) | 0x30;
    digest[8] = (digest[6] & 0x3F) | 0x80;
    digest
}

/// Builds the exact XMP XML packet produced by `SkPDFMetadata::MakeXMPObject`.
pub fn make_xmp_xml(
    metadata: &MetadataFields<'_>,
    doc_uuid: &[u8; 16],
    instance_uuid: &[u8; 16],
) -> String {
    let creation_date = if !metadata.creation.is_zero() {
        format!("<xmp:CreateDate>{}</xmp:CreateDate>\n", metadata.creation.to_iso8601())
    } else {
        String::new()
    };
    let modification_date = if !metadata.modified.is_zero() {
        format!("<xmp:ModifyDate>{}</xmp:ModifyDate>\n", metadata.modified.to_iso8601())
    } else {
        String::new()
    };
    let title = escape_xml(
        metadata.title,
        Some("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">"),
        Some("</rdf:li></rdf:Alt></dc:title>\n"),
    );
    let author = escape_xml(
        metadata.author,
        Some("<dc:creator><rdf:Seq><rdf:li>"),
        Some("</rdf:li></rdf:Seq></dc:creator>\n"),
    );
    let subject = escape_xml(
        metadata.subject,
        Some("<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">"),
        Some("</rdf:li></rdf:Alt></dc:description>\n"),
    );
    let keywords1 = escape_xml(
        metadata.keywords,
        Some("<dc:subject><rdf:Bag><rdf:li>"),
        Some("</rdf:li></rdf:Bag></dc:subject>\n"),
    );
    let keywords2 = escape_xml(
        metadata.keywords,
        Some("<pdf:Keywords>"),
        Some("</pdf:Keywords>\n"),
    );
    let producer = escape_xml(
        metadata.producer,
        Some("<pdf:Producer>"),
        Some("</pdf:Producer>\n"),
    );
    let creator = escape_xml(
        metadata.creator,
        Some("<xmp:CreatorTool>"),
        Some("</xmp:CreatorTool>\n"),
    );
    let doc_id = uuid_to_string(doc_uuid);
    let inst_id = uuid_to_string(instance_uuid);

    format!(
        "<?xpacket begin=\"\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\"\n\
          x:xmptk=\"Adobe XMP Core 5.4-c005 78.147326, 2012/08/23-13:03:03\">\n\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <rdf:Description rdf:about=\"\"\n\
          xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\"\n\
          xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n\
          xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\"\n\
          xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\"\n\
          xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n\
         <pdfaid:part>2</pdfaid:part>\n\
         <pdfaid:conformance>B</pdfaid:conformance>\n\
         {modification_date}\
         {creation_date}\
         {creator}\
         <dc:format>application/pdf</dc:format>\n\
         {title}\
         {subject}\
         {author}\
         {keywords1}\
         <xmpMM:DocumentID>uuid:{doc_id}</xmpMM:DocumentID>\n\
         <xmpMM:InstanceID>uuid:{inst_id}</xmpMM:InstanceID>\n\
         {producer}\
         {keywords2}\
         </rdf:Description>\n\
         </rdf:RDF>\n\
         </x:xmpmeta>\n\
         <?xpacket end=\"w\"?>\n"
    )
}

/// Serializes the PDF Document Information dictionary matching
/// `SkPDFMetadata::MakeDocumentInformationDict`.
pub fn make_document_information_dict_bytes(metadata: &MetadataFields<'_>) -> Vec<u8> {
    use crate::pdf_obj::PdfDict;
    let mut dict = PdfDict::new();
    let fields: [(&'static str, &str); 6] = [
        ("Title", metadata.title),
        ("Author", metadata.author),
        ("Subject", metadata.subject),
        ("Keywords", metadata.keywords),
        ("Creator", metadata.creator),
        ("Producer", metadata.producer),
    ];
    for (k, v) in fields {
        if !v.is_empty() {
            dict.insert_text_string(k, v.as_bytes());
        }
    }
    if !metadata.creation.is_zero() {
        dict.insert_text_string("CreationDate", metadata.creation.to_pdf_date().as_bytes());
    }
    if !metadata.modified.is_zero() {
        dict.insert_text_string("ModDate", metadata.modified.to_pdf_date().as_bytes());
    }
    dict.to_bytes()
}

/// Serializes the PDF `/ID` 2-element byte-string array matching `SkPDFMetadata::MakePdfId`.
pub fn make_pdf_id_bytes(doc: &[u8; 16], instance: &[u8; 16]) -> Vec<u8> {
    use crate::pdf_obj::PdfArray;
    let mut arr = PdfArray::with_capacity(2);
    arr.push_byte_string(doc);
    arr.push_byte_string(instance);
    arr.to_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pdf_date_and_iso8601() {
        let dt = DateTime {
            time_zone_minutes: -330,
            year: 2026,
            month: 12,
            day_of_week: 6,
            day: 5,
            hour: 9,
            minute: 30,
            second: 45,
        };
        assert_eq!(dt.to_pdf_date(), "D:20261205093045-05'30'");
        assert_eq!(dt.to_iso8601(), "2026-12-05T09:30:45-05:30");

        let utc = DateTime {
            time_zone_minutes: 0,
            year: 2005,
            month: 1,
            day_of_week: 0,
            day: 2,
            hour: 3,
            minute: 4,
            second: 5,
        };
        assert_eq!(utc.to_pdf_date(), "D:20050102030405+00'00'");
        assert_eq!(utc.to_iso8601(), "2005-01-02T03:04:05+00:00");
    }

    #[test]
    fn test_escape_xml() {
        assert_eq!(escape_xml("", Some("<a>"), Some("</a>")), "");
        assert_eq!(
            escape_xml("A & B < C", Some("<t>"), Some("</t>")),
            "<t>A &amp; B &lt; C</t>"
        );
        assert_eq!(escape_xml("plain", None, None), "plain");
    }

    #[test]
    fn test_uuid_to_string_and_md5() {
        let mut md5 = Md5::new();
        md5.update(b"abc");
        let digest = md5.finish();
        // RFC 1321 test vector: MD5("abc") = 900150983cd24fb0d6963f7d28e17f72
        assert_eq!(
            uuid_to_string(&digest),
            "90015098-3cd2-4fb0-d696-3f7d28e17f72"
        );
    }

    #[test]
    fn test_make_xmp_xml() {
        let meta = MetadataFields {
            title: "Hello & <World>",
            author: "Alice",
            subject: "",
            keywords: "pdf,rust",
            creator: "Skia",
            producer: "Skia/PDF m130",
            creation: DateTime {
                time_zone_minutes: 0,
                year: 2024,
                month: 5,
                day_of_week: 3,
                day: 1,
                hour: 12,
                minute: 0,
                second: 0,
            },
            modified: DateTime::ZERO,
        };
        let u = [0x01u8; 16];
        let xml = make_xmp_xml(&meta, &u, &u);
        assert!(xml.contains("<xmp:CreateDate>2024-05-01T12:00:00+00:00</xmp:CreateDate>\n"));
        assert!(!xml.contains("<xmp:ModifyDate>"));
        assert!(xml.contains("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">Hello &amp; &lt;World></rdf:li></rdf:Alt></dc:title>\n"));
        assert!(xml.contains("<xmpMM:DocumentID>uuid:01010101-0101-0101-0101-010101010101</xmpMM:DocumentID>\n"));
        assert!(xml.ends_with("<?xpacket end=\"w\"?>\n"));
    }
}
