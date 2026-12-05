//! Safe Rust port of `src/pdf/SkPDFType1Font.cpp`.
//!
//! Parses PFB (binary) and PFA (ASCII hex) Adobe Type 1 font programs and
//! converts them to the 3-segment binary format required by PDF `/FontFile` streams.

use crate::cid_widths::from_font_units;

const PFB_SECTION_HEADER_LENGTH: usize = 6;

fn parse_pfb_section(src: &[u8], pos: &mut usize, section_type: u8) -> Option<usize> {
    let remaining = src.len().saturating_sub(*pos);
    if remaining < 2 || src[*pos] != 0x80 || src[*pos + 1] != section_type {
        return None;
    }
    if src[*pos + 1] == 3 {
        return Some(0);
    }
    if remaining < PFB_SECTION_HEADER_LENGTH {
        return None;
    }
    let size = (src[*pos + 2] as usize)
        | ((src[*pos + 3] as usize) << 8)
        | ((src[*pos + 4] as usize) << 16)
        | ((src[*pos + 5] as usize) << 24);
    let consumed = size.checked_add(PFB_SECTION_HEADER_LENGTH)?;
    if consumed > remaining {
        return None;
    }
    *pos += consumed;
    Some(size)
}

/// Parses a PFB stream header/data/trailer section sizes.
pub fn parse_pfb(src: &[u8]) -> Option<(usize, usize, usize)> {
    let mut pos = 0usize;
    let header_len = parse_pfb_section(src, &mut pos, 1)?;
    let data_len = parse_pfb_section(src, &mut pos, 2)?;
    let trailer_len = parse_pfb_section(src, &mut pos, 1)?;
    let _eof = parse_pfb_section(src, &mut pos, 3)?;
    Some((header_len, data_len, trailer_len))
}

#[inline]
fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c)
}

#[inline]
fn hex_to_bin(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'A'..=b'F' => Some(c - b'A' + 10),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    }
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Parses a PFA stream, matching `parsePFA` in `SkPDFType1Font.cpp` identically.
/// Returns `(header_len, hex_data_len, binary_data_len, trailer_len)`.
pub fn parse_pfa(src: &[u8]) -> Option<(usize, usize, usize, usize)> {
    // C++ uses strstr on a NUL-terminated buffer, so search up to the first NUL if any.
    let cstr_len = src.iter().position(|&b| b == 0).unwrap_or(src.len());
    let searchable = &src[..cstr_len];

    let eexec_pos = find_subslice(searchable, b"eexec")?;
    let mut data_pos = eexec_pos + b"eexec".len();
    while data_pos < src.len()
        && (src[data_pos] == b'\n' || src[data_pos] == b'\r' || src[data_pos] == b' ')
    {
        data_pos += 1;
    }
    let header_len = data_pos;

    let clear_rel = find_subslice(&searchable[data_pos.min(cstr_len)..], b"cleartomark")?;
    let mut trailer_pos = data_pos + clear_rel;
    if trailer_pos == 0 {
        return None;
    }
    let mut zero_count = 0usize;
    trailer_pos -= 1;
    while trailer_pos > data_pos && zero_count < 512 {
        match src[trailer_pos] {
            b'\n' | b'\r' | b' ' => {}
            b'0' => zero_count += 1,
            _ => return None,
        }
        trailer_pos -= 1;
    }
    if zero_count != 512 {
        return None;
    }

    let hex_data_len = trailer_pos.checked_sub(header_len)?;
    let trailer_len = src.len().checked_sub(header_len + hex_data_len)?;

    // Verify that the data section is hex encoded and count nibbles.
    let mut nibbles = 0usize;
    for &b in &src[data_pos..trailer_pos] {
        if is_c_space(b) {
            continue;
        }
        if hex_to_bin(b).is_none() {
            return None;
        }
        nibbles += 1;
    }
    let data_len = (nibbles + 1) / 2;
    Some((header_len, hex_data_len, data_len, trailer_len))
}

/// Converted Type 1 font binary stream and segment lengths (`Length1`, `Length2`, `Length3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConvertedType1Font {
    pub data: Vec<u8>,
    pub header_len: usize,
    pub data_len: usize,
    pub trailer_len: usize,
}

/// Converts a PFB or PFA Type 1 font stream into the binary format expected by PDF `/FontFile`.
/// Exact port of `convert_type1_font_stream` in `SkPDFType1Font.cpp`.
pub fn convert_type1_font_stream(src: &[u8]) -> Option<ConvertedType1Font> {
    if src.is_empty() {
        return None;
    }

    if let Some((header_len, data_len, trailer_len)) = parse_pfb(src) {
        let length = header_len.checked_add(data_len)?.checked_add(trailer_len)?;
        if length == 0 {
            return None;
        }
        let required = length.checked_add(2 * PFB_SECTION_HEADER_LENGTH)?;
        if src.len() < required {
            return None;
        }

        // Exact layout from SkPDFType1Font.cpp lines 184-197:
        // There is a 6-byte section header before header and data (not skipped before trailer).
        let src_header_start = PFB_SECTION_HEADER_LENGTH;
        let src_data_start = src_header_start + header_len + PFB_SECTION_HEADER_LENGTH;
        let src_trailer_start = src_data_start + data_len;

        let mut out = Vec::with_capacity(length);
        out.extend_from_slice(&src[src_header_start..src_header_start + header_len]);
        out.extend_from_slice(&src[src_data_start..src_data_start + data_len]);
        out.extend_from_slice(&src[src_trailer_start..src_trailer_start + trailer_len]);
        return Some(ConvertedType1Font {
            data: out,
            header_len,
            data_len,
            trailer_len,
        });
    }

    let (header_len, hex_data_len, data_len, trailer_len) = parse_pfa(src)?;
    let length = header_len.checked_add(data_len)?.checked_add(trailer_len)?;
    if length == 0 {
        return None;
    }

    let mut out = Vec::with_capacity(length);
    out.extend_from_slice(&src[..header_len]);

    let hex_slice = &src[header_len..header_len + hex_data_len];
    let mut data_byte = 0u8;
    let mut high_nibble = true;
    for &b in hex_slice {
        if let Some(cur) = hex_to_bin(b) {
            if high_nibble {
                data_byte = cur << 4;
                high_nibble = false;
            } else {
                data_byte |= cur;
                high_nibble = true;
                out.push(data_byte);
            }
        }
    }
    if !high_nibble {
        out.push(data_byte);
    }
    out.extend_from_slice(&src[header_len + hex_data_len..header_len + hex_data_len + trailer_len]);

    Some(ConvertedType1Font {
        data: out,
        header_len,
        data_len,
        trailer_len,
    })
}

/// Scales Type 1 raw glyph advances from font units to 1000-unit PDF space.
pub fn scale_type1_widths(raw_advances: &[f32], em_size: u16) -> Vec<f32> {
    raw_advances
        .iter()
        .map(|&a| from_font_units(a, em_size))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_convert_pfb() {
        let header = b"%!PS-AdobeFont-1.0\n";
        let body = b"\x01\x02\x03\x04\x05";
        let trailer = b"000000cleartomark\n";

        let mut pfb = Vec::new();
        // Section 1 (ASCII header)
        pfb.extend_from_slice(&[0x80, 1]);
        pfb.extend_from_slice(&(header.len() as u32).to_le_bytes());
        pfb.extend_from_slice(header);
        // Section 2 (binary data)
        pfb.extend_from_slice(&[0x80, 2]);
        pfb.extend_from_slice(&(body.len() as u32).to_le_bytes());
        pfb.extend_from_slice(body);
        // Section 1 (ASCII trailer)
        pfb.extend_from_slice(&[0x80, 1]);
        pfb.extend_from_slice(&(trailer.len() as u32).to_le_bytes());
        pfb.extend_from_slice(trailer);
        // Section 3 (EOF)
        pfb.extend_from_slice(&[0x80, 3]);

        let converted = convert_type1_font_stream(&pfb).expect("valid PFB");
        assert_eq!(converted.header_len, header.len());
        assert_eq!(converted.data_len, body.len());
        assert_eq!(converted.trailer_len, trailer.len());
        assert_eq!(converted.data.len(), header.len() + body.len() + trailer.len());
        assert_eq!(&converted.data[..header.len()], header);
        assert_eq!(&converted.data[header.len()..header.len() + body.len()], body);
    }

    #[test]
    fn test_convert_pfa() {
        let mut pfa = Vec::new();
        pfa.extend_from_slice(b"%!PS-AdobeFont-1.0\ncurrentfile eexec\n");
        pfa.extend_from_slice(b"DEADBEEF\nCAFE\n");
        for _ in 0..8 {
            pfa.extend_from_slice(&[b'0'; 64]);
            pfa.push(b'\n');
        }
        pfa.extend_from_slice(b"cleartomark\n");

        let converted = convert_type1_font_stream(&pfa).expect("valid PFA");
        assert_eq!(converted.header_len, b"%!PS-AdobeFont-1.0\ncurrentfile eexec\n".len());
        assert_eq!(converted.data_len, 6);
        assert_eq!(
            &converted.data[converted.header_len..converted.header_len + 6],
            &[0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE]
        );
    }

    #[test]
    fn test_convert_invalid_returns_none() {
        assert!(convert_type1_font_stream(b"").is_none());
        assert!(convert_type1_font_stream(b"not a type1 font").is_none());
    }
}
