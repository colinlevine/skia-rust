//! Safe Rust port of `src/pdf/SkPDFMakeToUnicodeCmap.cpp`.
//!
//! Generates PDF ToUnicode CMap streams (`bfchar` and `bfrange` sections,
//! including multi-codepoint ligature mappings from `glyphToUnicodeEx`).

use crate::fxhash::FxHashSet;
use crate::types::{next_utf8, write_uint16_be_hex, write_uint8_hex, write_usize, write_utf16be_hex};

/// Appends the standard ToUnicode CMap header.
pub fn append_tounicode_header(out: &mut Vec<u8>, multibyte: bool) {
    out.extend_from_slice(
        b"/CIDInit /ProcSet findresource begin\n\
          12 dict begin\n\
          begincmap\n\
          /CIDSystemInfo\n\
          <<  /Registry (Adobe)\n\
          /Ordering (UCS)\n\
          /Supplement 0\n\
          >> def\n\
          /CMapName /Adobe-Identity-UCS def\n\
          /CMapType 2 def\n\
          1 begincodespacerange\n",
    );
    if multibyte {
        out.extend_from_slice(b"<0000> <FFFF>\n");
    } else {
        out.extend_from_slice(b"<00> <FF>\n");
    }
    out.extend_from_slice(b"endcodespacerange\n");
}

/// Appends the standard ToUnicode CMap footer.
pub fn append_cmap_footer(out: &mut Vec<u8>) {
    out.extend_from_slice(
        b"endcmap\n\
          CMapName currentdict /CMap defineresource pop\n\
          end\n\
          end",
    );
}

#[derive(Debug, Clone, Copy)]
struct BfChar {
    glyph_id: u16,
    unicode: i32,
}

#[derive(Debug, Clone, Copy)]
struct BfRange {
    start: u16,
    end: u16,
    unicode: i32,
}

#[inline]
fn write_glyph(out: &mut Vec<u8>, multi_byte: bool, gid: u16) {
    if multi_byte {
        write_uint16_be_hex(out, gid);
    } else {
        write_uint8_hex(out, gid as u8);
    }
}

#[inline]
fn write_usize_dec(out: &mut Vec<u8>, n: usize) {
    write_usize(out, n);
}

fn append_bfchar_section(entries: &[BfChar], multi_byte: bool, out: &mut Vec<u8>) {
    let mut i = 0usize;
    while i < entries.len() {
        let count = (entries.len() - i).min(100);
        write_usize_dec(out, count);
        out.extend_from_slice(b" beginbfchar\n");
        for entry in &entries[i..i + count] {
            out.push(b'<');
            write_glyph(out, multi_byte, entry.glyph_id);
            out.extend_from_slice(b"> <");
            write_utf16be_hex(out, entry.unicode);
            out.extend_from_slice(b">\n");
        }
        out.extend_from_slice(b"endbfchar\n");
        i += 100;
    }
}

fn append_bfchar_section_ex(
    ex_entries: &[(u16, &[u8])],
    multi_byte: bool,
    first_glyph_id: u16,
    last_glyph_id: u16,
    out: &mut Vec<u8>,
) {
    let filtered_count = ex_entries
        .iter()
        .filter(|&&(gid, _)| gid >= first_glyph_id && gid <= last_glyph_id)
        .count();
    if filtered_count == 0 {
        return;
    }

    let glyph_offset: i32 = if !multi_byte {
        (first_glyph_id as i32) - 1
    } else {
        0
    };

    let mut i = 0usize;
    for &(gid, utf8_bytes) in ex_entries {
        if gid < first_glyph_id || gid > last_glyph_id {
            continue;
        }
        if i % 100 == 0 {
            let count = (filtered_count - i).min(100);
            write_usize_dec(out, count);
            out.extend_from_slice(b" beginbfchar\n");
        }
        out.push(b'<');
        write_glyph(out, multi_byte, ((gid as i32) - glyph_offset) as u16);
        out.extend_from_slice(b"> <");
        let mut pos = 0usize;
        while pos < utf8_bytes.len() {
            let unichar = next_utf8(utf8_bytes, &mut pos);
            write_utf16be_hex(out, unichar);
        }
        out.extend_from_slice(b">\n");
        if i % 100 == 99 || i == filtered_count - 1 {
            out.extend_from_slice(b"endbfchar\n");
        }
        i += 1;
    }
}

fn append_bfrange_section(entries: &[BfRange], multi_byte: bool, out: &mut Vec<u8>) {
    let mut i = 0usize;
    while i < entries.len() {
        let count = (entries.len() - i).min(100);
        write_usize_dec(out, count);
        out.extend_from_slice(b" beginbfrange\n");
        for entry in &entries[i..i + count] {
            out.push(b'<');
            write_glyph(out, multi_byte, entry.start);
            out.extend_from_slice(b"> <");
            write_glyph(out, multi_byte, entry.end);
            out.extend_from_slice(b"> <");
            write_utf16be_hex(out, entry.unicode);
            out.extend_from_slice(b">\n");
        }
        out.extend_from_slice(b"endbfrange\n");
        i += 100;
    }
}

/// Exact port of `SkPDFAppendCmapSections`.
///
/// - `glyph_to_unicode`: slice indexed by `gid` (`0..=last_glyph_id`)
/// - `ex_entries`: `(gid, utf8_bytes)` in caller iteration order (order preserved!)
/// - `subset_has`: predicate returning whether `gid` is in the glyph subset (`None` means all)
pub fn append_cmap_sections<F>(
    glyph_to_unicode: &[i32],
    ex_entries: &[(u16, &[u8])],
    mut subset_has: Option<F>,
    multi_byte_glyphs: bool,
    first_glyph_id: u16,
    last_glyph_id: u16,
    out: &mut Vec<u8>,
) where
    F: FnMut(u16) -> bool,
{
    let glyph_offset: i32 = if !multi_byte_glyphs {
        (first_glyph_id as i32) - 1
    } else {
        0
    };

    let ex_set: Option<FxHashSet<u16>> = if ex_entries.is_empty() {
        None
    } else {
        Some(ex_entries.iter().map(|&(gid, _)| gid).collect())
    };

    let mut bfchar_entries: Vec<BfChar> = Vec::new();
    let mut bfrange_entries: Vec<BfRange> = Vec::new();

    let mut current_range = BfRange {
        start: 0,
        end: 0,
        unicode: 0,
    };
    let mut range_empty = true;
    let limit = (last_glyph_id as i32) + 1 - glyph_offset;

    for i in ((first_glyph_id as i32) - glyph_offset)..=(limit) {
        let gid = (i + glyph_offset) as u16;
        let in_subset = i < limit
            && match subset_has.as_mut() {
                Some(f) => f(gid),
                None => true,
            }
            && !ex_set.as_ref().is_some_and(|s| s.contains(&gid));

        if !range_empty {
            let in_range = i == (current_range.end as i32) + 1
                && (i >> 8) == ((current_range.start as i32) >> 8)
                && i < limit
                && glyph_to_unicode[gid as usize]
                    == current_range
                        .unicode
                        .wrapping_add(i - (current_range.start as i32));
            if !in_subset || !in_range {
                if current_range.end > current_range.start {
                    bfrange_entries.push(current_range);
                } else {
                    bfchar_entries.push(BfChar {
                        glyph_id: current_range.start,
                        unicode: current_range.unicode,
                    });
                }
                range_empty = true;
            }
        }
        if in_subset {
            current_range.end = i as u16;
            if range_empty {
                current_range.start = i as u16;
                current_range.unicode = glyph_to_unicode[gid as usize];
                range_empty = false;
            }
        }
    }

    append_bfchar_section(&bfchar_entries, multi_byte_glyphs, out);
    append_bfchar_section_ex(
        ex_entries,
        multi_byte_glyphs,
        first_glyph_id,
        last_glyph_id,
        out,
    );
    append_bfrange_section(&bfrange_entries, multi_byte_glyphs, out);
}

/// Generates a complete ToUnicode CMap stream.
pub fn make_tounicode_cmap<F>(
    glyph_to_unicode: &[i32],
    ex_entries: &[(u16, &[u8])],
    subset_has: Option<F>,
    multi_byte_glyphs: bool,
    first_glyph_id: u16,
    last_glyph_id: u16,
) -> Vec<u8>
where
    F: FnMut(u16) -> bool,
{
    let mut out = Vec::new();
    append_tounicode_header(&mut out, multi_byte_glyphs);
    append_cmap_sections(
        glyph_to_unicode,
        ex_entries,
        subset_has,
        multi_byte_glyphs,
        first_glyph_id,
        last_glyph_id,
        &mut out,
    );
    append_cmap_footer(&mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_tounicode_sections_matching_skia_test() {
        // Mirrors DEF_TEST(SkPDF_ToUnicode) in tests/PDFGlyphsToUnicodeTest.cpp
        let mut g2u = vec![0i32; 0x102];
        g2u[3] = 0x20;
        g2u[4] = 0x25;
        g2u[5] = 0x27;
        g2u[6] = 0x28;
        g2u[7] = 0x29;
        g2u[8] = 0x2F;
        g2u[9] = 0x33;
        g2u[11] = 0x35;
        g2u[12] = 0x36;
        g2u[13] = 0x37;
        g2u[0xFE] = 0x1010;
        g2u[0xFF] = 0x1011;
        g2u[0x100] = 0x1012;
        g2u[0x101] = 0x1013;

        let subset_gids: HashSet<u16> = [
            3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 0xFC, 0xFE, 0xFF, 0x100, 0x101,
        ]
        .into_iter()
        .collect();
        let ex: Vec<(u16, &[u8])> = vec![(0xFC, b"st"), (14, b"ffi")];

        let mut out = Vec::new();
        append_cmap_sections(
            &g2u,
            &ex,
            Some(|g| subset_gids.contains(&g)),
            true,
            0,
            0x101,
            &mut out,
        );
        let expected = "\
4 beginbfchar\n\
<0003> <0020>\n\
<0004> <0025>\n\
<0008> <002F>\n\
<0009> <0033>\n\
endbfchar\n\
2 beginbfchar\n\
<00FC> <00730074>\n\
<000E> <006600660069>\n\
endbfchar\n\
4 beginbfrange\n\
<0005> <0007> <0027>\n\
<000B> <000D> <0035>\n\
<00FE> <00FF> <1010>\n\
<0100> <0101> <1012>\n\
endbfrange\n";
        assert_eq!(std::str::from_utf8(&out).unwrap(), expected);

        // Single-byte mode
        out.clear();
        append_cmap_sections(
            &g2u,
            &ex,
            Some(|g| subset_gids.contains(&g)),
            false,
            0xFC,
            0x101,
            &mut out,
        );
        let expected_sb = "\
1 beginbfchar\n\
<01> <00730074>\n\
endbfchar\n\
1 beginbfrange\n\
<03> <06> <1010>\n\
endbfrange\n";
        assert_eq!(std::str::from_utf8(&out).unwrap(), expected_sb);
    }

    #[test]
    fn test_full_cmap_header_footer() {
        let g2u = [0, 0x41];
        let cmap = make_tounicode_cmap(&g2u, &[], None::<fn(u16) -> bool>, true, 1, 1);
        let s = std::str::from_utf8(&cmap).unwrap();
        assert!(s.starts_with("/CIDInit /ProcSet findresource begin\n"));
        assert!(s.contains("<0000> <FFFF>\n"));
        assert!(s.contains("1 beginbfchar\n<0001> <0041>\nendbfchar\n"));
        assert!(s.ends_with("end\nend"));
    }
}
