#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia SFNT tables, font utilities, char-to-glyph cache,
//! custom typeface backing store, ordered font manager, and proxy typeface delegation.
//!
//! Ported from:
//! - `src/sfnt/SkOTTable_name.cpp`
//! - `src/sfnt/SkOTUtils.cpp`
//! - `src/utils/SkCharToGlyphCache.cpp`
//! - `src/utils/SkCustomTypeface.cpp`
//! - `src/utils/SkOrderedFontMgr.cpp`
//! - `src/ports/SkTypeface_proxy.cpp`

pub mod char_to_glyph;
pub mod custom_typeface;
pub mod name_table;
pub mod ordered_font_mgr;
pub mod ot_utils;
pub mod proxy_typeface;

#[cfg(test)]
mod tests {
    use super::*;
    use char_to_glyph::{CharToGlyphCache, SENTINEL_MAX, SENTINEL_MIN};
    use custom_typeface::{
        deserialize_custom_typeface, scale_font_metrics, CustomGlyphRec, CustomTypeface,
        CustomTypefaceBuilder, FontMetrics, Matrix3x3, Rect, SliceCustomReader, SparseGlyphInput,
        CUSTOM_TYPEFACE_HEADER, CUSTOM_TYPEFACE_UPEM, MASK_FORMAT_ARGB32,
    };
    use name_table::{
        bcp47_from_language_id, decode_mac_roman, decode_utf16be, encoding_id, name_id,
        platform_id, LocalizedNameTableIterator, LocalizedSingleName, NameTableIterator,
        BCP47_FROM_LANGUAGE_ID, FORMAT_0, FORMAT_1, NAME_TABLE_TAG, UNICODE_FROM_MAC_ROMAN,
    };
    use ordered_font_mgr::{
        count_total_families, find_first_matching_manager, resolve_family_index,
        FamilyIndexResolution, FontMgrBackend, OrderedFontMgr,
    };
    use ot_utils::{
        advanced_typeface_flags_from_fs_type, calc_table_checksum, calc_table_size, rename_font,
        RenameFontStream, SliceFontStream, FONT_FLAG_NOT_EMBEDDABLE, FONT_FLAG_NOT_SUBSETTABLE,
        HEAD_FONT_CHECKSUM, HEAD_TABLE_SIZE, HEAD_TABLE_TAG, SFNT_HEADER_SIZE,
        TABLE_DIRECTORY_ENTRY_SIZE,
    };
    use proxy_typeface::{
        ProxyScalerContext, ProxyTypeface, ScalerContextDelegate, TypefaceDelegate,
    };

    // =========================================================================
    // Helper builders for OpenType 'name' tables and SFNT fonts
    // =========================================================================

    fn utf16be_bytes(s: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for unit in s.encode_utf16() {
            out.extend_from_slice(&unit.to_be_bytes());
        }
        out
    }

    struct RawNameRec {
        platform: u16,
        encoding: u16,
        language: u16,
        name_id: u16,
        bytes: Vec<u8>,
    }

    fn build_format0_name_table(records: &[RawNameRec]) -> Vec<u8> {
        let header_and_recs = 6 + records.len() * 12;
        let mut out = Vec::new();
        out.extend_from_slice(&FORMAT_0.to_be_bytes());
        out.extend_from_slice(&(records.len() as u16).to_be_bytes());
        out.extend_from_slice(&(header_and_recs as u16).to_be_bytes());

        let mut string_storage = Vec::new();
        for rec in records {
            let offset = string_storage.len() as u16;
            let len = rec.bytes.len() as u16;
            string_storage.extend_from_slice(&rec.bytes);

            out.extend_from_slice(&rec.platform.to_be_bytes());
            out.extend_from_slice(&rec.encoding.to_be_bytes());
            out.extend_from_slice(&rec.language.to_be_bytes());
            out.extend_from_slice(&rec.name_id.to_be_bytes());
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(&offset.to_be_bytes());
        }
        out.extend_from_slice(&string_storage);
        out
    }

    fn build_format1_name_table(records: &[RawNameRec], lang_tags: &[&str]) -> Vec<u8> {
        let string_offset = 6 + records.len() * 12 + 2 + lang_tags.len() * 4;
        let mut out = Vec::new();
        out.extend_from_slice(&FORMAT_1.to_be_bytes());
        out.extend_from_slice(&(records.len() as u16).to_be_bytes());
        out.extend_from_slice(&(string_offset as u16).to_be_bytes());

        let mut string_storage = Vec::new();
        for rec in records {
            let offset = string_storage.len() as u16;
            let len = rec.bytes.len() as u16;
            string_storage.extend_from_slice(&rec.bytes);

            out.extend_from_slice(&rec.platform.to_be_bytes());
            out.extend_from_slice(&rec.encoding.to_be_bytes());
            out.extend_from_slice(&rec.language.to_be_bytes());
            out.extend_from_slice(&rec.name_id.to_be_bytes());
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(&offset.to_be_bytes());
        }

        out.extend_from_slice(&(lang_tags.len() as u16).to_be_bytes());
        for tag in lang_tags {
            let encoded = utf16be_bytes(tag);
            let offset = string_storage.len() as u16;
            let len = encoded.len() as u16;
            string_storage.extend_from_slice(&encoded);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(&offset.to_be_bytes());
        }
        out.extend_from_slice(&string_storage);
        out
    }

    fn make_sfnt(
        header_num_tables: u16,
        entries: &[([u8; 4], u32, u32)],
        total_size: usize,
    ) -> Vec<u8> {
        let mut bytes = vec![0u8; total_size];
        if total_size >= SFNT_HEADER_SIZE {
            bytes[0..4].copy_from_slice(&[0, 1, 0, 0]);
            bytes[4..6].copy_from_slice(&header_num_tables.to_be_bytes());
        }
        let mut pos = SFNT_HEADER_SIZE;
        for &(tag, offset, logical_len) in entries {
            if pos + TABLE_DIRECTORY_ENTRY_SIZE > total_size {
                break;
            }
            bytes[pos..pos + 4].copy_from_slice(&tag);
            bytes[pos + 8..pos + 12].copy_from_slice(&offset.to_be_bytes());
            bytes[pos + 12..pos + 16].copy_from_slice(&logical_len.to_be_bytes());
            pos += TABLE_DIRECTORY_ENTRY_SIZE;
        }
        bytes
    }

    // =========================================================================
    // 1. SkOTTable_name tests
    // =========================================================================

    #[test]
    fn test_utf16be_decoding_and_surrogates() {
        assert_eq!(decode_utf16be(&[]), "");
        assert_eq!(decode_utf16be(&utf16be_bytes("Test")), "Test");
        // Supplementary plane emoji (surrogate pair U+1F600 = D83D DE00).
        assert_eq!(decode_utf16be(&utf16be_bytes("A😀B")), "A😀B");
        // Odd trailing byte -> U+FFFD.
        assert_eq!(decode_utf16be(&[0x00, b'X', 0x00]), "X\u{FFFD}");
        // Lone trailing surrogate -> U+FFFD followed by 'A'.
        assert_eq!(decode_utf16be(&[0xDC, 0x00, 0x00, b'A']), "\u{FFFD}A");
        // Leading surrogate followed by non-trailing 'A' -> U+FFFD AND 'A' is preserved!
        assert_eq!(decode_utf16be(&[0xD8, 0x00, 0x00, b'A']), "\u{FFFD}A");
        // Leading surrogate at end of stream -> U+FFFD.
        assert_eq!(decode_utf16be(&[0xD8, 0x00]), "\u{FFFD}");
        // Leading surrogate followed by single trailing byte -> U+FFFD.
        assert_eq!(decode_utf16be(&[0xD8, 0x00, 0xDC]), "\u{FFFD}");
    }

    #[test]
    fn test_mac_roman_decoding() {
        assert_eq!(decode_mac_roman(b"Hello"), "Hello");
        // Verify boundaries of high table: 0x80 -> U+00C4 (Ä), 0xDB -> U+20AC (€), 0xFF -> U+02C7 (ˇ)
        assert_eq!(decode_mac_roman(&[0x80, 0xDB, 0xFF]), "\u{00C4}\u{20AC}\u{02C7}");
        // Every single byte 0..=255 decodes to exactly 1 char.
        let all: Vec<u8> = (0u8..=255).collect();
        let decoded = decode_mac_roman(&all);
        assert_eq!(decoded.chars().count(), 256);
        assert_eq!(UNICODE_FROM_MAC_ROMAN.len(), 128);
    }

    #[test]
    fn test_bcp47_table_sorted_and_lookup() {
        // Verify non-decreasing sort order required for binary search.
        for pair in BCP47_FROM_LANGUAGE_ID.windows(2) {
            assert!(
                pair[0].0 <= pair[1].0,
                "BCP47 table out of order: {:04x} > {:04x}",
                pair[0].0,
                pair[1].0
            );
        }
        // Mac language designators
        assert_eq!(bcp47_from_language_id(0), "en");
        assert_eq!(bcp47_from_language_id(11), "ja");
        assert_eq!(bcp47_from_language_id(19), "zh-Hant");
        assert_eq!(bcp47_from_language_id(33), "zh-Hans");
        assert_eq!(bcp47_from_language_id(151), "nn");
        // Windows LCIDs
        assert_eq!(bcp47_from_language_id(0x0409), "en-US");
        assert_eq!(bcp47_from_language_id(0x040a), "es-ES_tradnl");
        assert_eq!(bcp47_from_language_id(0x540a), "es-US");
        // Duplicate LCIDs must pick FIRST entry (matching SkTSearch lower-bound behavior)
        assert_eq!(bcp47_from_language_id(0x040d), "he-IL");
        assert_eq!(bcp47_from_language_id(0x040e), "hu-HU");
        assert_eq!(bcp47_from_language_id(0x0443), "uz-Latn-UZ");
        assert_eq!(bcp47_from_language_id(0x082e), "dsb-DE");
        assert_eq!(bcp47_from_language_id(0x141a), "bs-Latn-BA");
        assert_eq!(bcp47_from_language_id(0x143b), "smj-SE");
        assert_eq!(bcp47_from_language_id(0x1c3b), "sma-SE");
        assert_eq!(bcp47_from_language_id(0x201a), "bs-Cyrl-BA");
        assert_eq!(bcp47_from_language_id(0x203b), "sms-FI");
        // Unknown IDs -> "und"
        assert_eq!(bcp47_from_language_id(95), "und");
        assert_eq!(bcp47_from_language_id(0x00ff), "und");
        assert_eq!(bcp47_from_language_id(0xFFFF), "und");
    }

    #[test]
    fn test_name_table_format0_and_format1_parsing() {
        let f0 = build_format0_name_table(&[
            RawNameRec {
                platform: platform_id::WINDOWS,
                encoding: encoding_id::windows::UNICODE_BMP_UCS2,
                language: 0x0409,
                name_id: name_id::FONT_FAMILY_NAME,
                bytes: utf16be_bytes("Test"),
            },
            RawNameRec {
                platform: platform_id::MACINTOSH,
                encoding: encoding_id::macintosh::ROMAN,
                language: 1, // French
                name_id: name_id::FONT_SUBFAMILY_NAME,
                bytes: vec![b'C', b'a', b'f', 0x8E], // Café
            },
            RawNameRec {
                platform: platform_id::WINDOWS,
                encoding: 2, // ShiftJIS -> unsupported, yields empty string
                language: 0x0411,
                name_id: name_id::FONT_FAMILY_NAME,
                bytes: vec![0x82, 0xA0],
            },
            RawNameRec {
                platform: platform_id::UNICODE,
                encoding: 3,
                language: 0,
                name_id: name_id::PREFERRED_FAMILY,
                bytes: utf16be_bytes("Pref"),
            },
        ]);

        let mut iter = NameTableIterator::with_type(&f0, name_id::FONT_FAMILY_NAME);
        let r1 = iter.next_record().unwrap();
        assert_eq!(r1.name, "Test");
        assert_eq!(r1.language, "en-US");
        assert_eq!(r1.name_id, name_id::FONT_FAMILY_NAME);

        let r2 = iter.next_record().unwrap();
        assert_eq!(r2.name, "");
        assert_eq!(r2.language, "ja-JP");
        assert!(iter.next_record().is_none());

        // Reset to subfamily and verify MacRoman decoding.
        iter.reset(name_id::FONT_SUBFAMILY_NAME);
        let sub = iter.next_record().unwrap();
        assert_eq!(sub.name, "Caf\u{00E9}");
        assert_eq!(sub.language, "fr");

        // All-records iteration.
        let all: Vec<_> = NameTableIterator::new(&f0).collect();
        assert_eq!(all.len(), 4);

        // Format 1 language tag table.
        let f1 = build_format1_name_table(
            &[
                RawNameRec {
                    platform: platform_id::WINDOWS,
                    encoding: encoding_id::windows::UNICODE_BMP_UCS2,
                    language: 0x8000,
                    name_id: name_id::FONT_FAMILY_NAME,
                    bytes: utf16be_bytes("Test"),
                },
                RawNameRec {
                    platform: platform_id::WINDOWS,
                    encoding: encoding_id::windows::UNICODE_UCS4,
                    language: 0x8005, // Out-of-range langTagIndex -> falls back to "und"
                    name_id: name_id::FONT_FAMILY_NAME,
                    bytes: utf16be_bytes("Fallback"),
                },
            ],
            &["en-US"],
        );
        let mut f1_iter = NameTableIterator::with_type(&f1, name_id::FONT_FAMILY_NAME);
        let rec1 = f1_iter.next_record().unwrap();
        assert_eq!(rec1.name, "Test");
        assert_eq!(rec1.language, "en-US");
        let rec2 = f1_iter.next_record().unwrap();
        assert_eq!(rec2.name, "Fallback");
        assert_eq!(rec2.language, "und");
        assert!(f1_iter.next_record().is_none());

        // LocalizedNameTableIterator across familyNameTypes
        let mut loc = LocalizedNameTableIterator::for_family_names(f0);
        assert_eq!(loc.next_localized(), Some(("Test".into(), "en-US".into())));
        assert_eq!(loc.next_localized(), Some(("".into(), "ja-JP".into())));
        assert_eq!(loc.next_localized(), Some(("Pref".into(), "en".into())));
        assert_eq!(loc.next_localized(), None);

        // LocalizedSingleName
        let mut single = LocalizedSingleName::new("Solo".into(), "en-US".into());
        assert_eq!(single.next_localized(), Some(("Solo".into(), "en-US".into())));
        assert_eq!(single.next_localized(), None);
    }

    #[test]
    fn test_name_table_truncated_and_malformed() {
        assert!(NameTableIterator::new(&[]).next_record().is_none());
        assert!(NameTableIterator::new(&[0; 5]).next_record().is_none());
        // stringOffset past end of table
        let bad_off = [0, 0, 0, 1, 0xFF, 0xFF];
        assert!(NameTableIterator::new(&bad_off).next_record().is_none());

        // Record whose string offset + length exceeds string table
        let mut oob_str = build_format0_name_table(&[RawNameRec {
            platform: platform_id::WINDOWS,
            encoding: encoding_id::windows::UNICODE_BMP_UCS2,
            language: 0x0409,
            name_id: name_id::FONT_FAMILY_NAME,
            bytes: utf16be_bytes("Hi"),
        }]);
        oob_str.truncate(oob_str.len() - 2);
        assert!(NameTableIterator::new(&oob_str).next_record().is_none());

        // Format 1 with truncated Format1Ext (missing langTagCount)
        let mut f1_trunc = build_format0_name_table(&[RawNameRec {
            platform: platform_id::WINDOWS,
            encoding: encoding_id::windows::SYMBOL,
            language: 0x8000,
            name_id: name_id::FONT_FAMILY_NAME,
            bytes: utf16be_bytes("Sym"),
        }]);
        f1_trunc[0..2].copy_from_slice(&FORMAT_1.to_be_bytes());
        // Truncate right before string table so format1ext has 0 bytes
        f1_trunc.truncate(6 + 12);
        f1_trunc[4..6].copy_from_slice(&(18u16).to_be_bytes());
        // Set length/offset to 0 so string check passes and format1ext check runs
        f1_trunc[6 + 8..6 + 12].copy_from_slice(&[0, 0, 0, 0]);
        assert!(NameTableIterator::new(&f1_trunc).next_record().is_none());

        // Platform coverage: ISO, Windows Symbol, Mac non-Roman, Custom
        let multi = build_format0_name_table(&[
            RawNameRec {
                platform: platform_id::ISO,
                encoding: 1,
                language: 0,
                name_id: name_id::FONT_FAMILY_NAME,
                bytes: utf16be_bytes("ISO"),
            },
            RawNameRec {
                platform: platform_id::WINDOWS,
                encoding: encoding_id::windows::SYMBOL,
                language: 0x0409,
                name_id: name_id::FONT_FAMILY_NAME,
                bytes: utf16be_bytes("Symbol"),
            },
            RawNameRec {
                platform: platform_id::MACINTOSH,
                encoding: 1, // Japanese (unsupported in Skia) -> empty name
                language: 11,
                name_id: name_id::FONT_FAMILY_NAME,
                bytes: vec![0x41, 0x42],
            },
            RawNameRec {
                platform: platform_id::CUSTOM,
                encoding: 0,
                language: 0,
                name_id: name_id::FONT_FAMILY_NAME,
                bytes: vec![0x41],
            },
        ]);
        let recs: Vec<_> = NameTableIterator::new(&multi).collect();
        assert_eq!(recs.len(), 4);
        assert_eq!(recs[0].name, "ISO");
        assert_eq!(recs[1].name, "Symbol");
        assert_eq!(recs[2].name, "");
        assert_eq!(recs[2].language, "ja");
        assert_eq!(recs[3].name, "");
    }

    #[test]
    fn test_rename_font_bad_head_offsets_and_missing_name() {
        // Missing 'name' table returns None
        let no_name = make_sfnt(1, &[(HEAD_TABLE_TAG, 28, HEAD_TABLE_SIZE as u32)], 128);
        assert!(rename_font(&mut SliceFontStream::new(&no_name), b"A").is_none());
        // Truncated header returns None
        assert!(rename_font(&mut SliceFontStream::new(&[0u8; 8]), b"A").is_none());

        // Bad 'head' offsets (pointing into header/dir or truncated past originalDataSize)
        // must still succeed without OOB writes (matching FontNamesTest.cpp lines 454-466)
        let dir_end = (SFNT_HEADER_SIZE + 2 * TABLE_DIRECTORY_ENTRY_SIZE) as u32;
        let old_name_len = 26u32;
        let old_name_padded = (old_name_len + 3) & !3;
        let head_off = dir_end + old_name_padded;
        let total = (head_off as usize) + HEAD_TABLE_SIZE;
        for &bad_head_off in &[12u32, dir_end, head_off + 4] {
            let bad_head = make_sfnt(
                2,
                &[
                    (NAME_TABLE_TAG, dir_end, old_name_len),
                    (HEAD_TABLE_TAG, bad_head_off, HEAD_TABLE_SIZE as u32),
                ],
                total,
            );
            assert!(rename_font(&mut SliceFontStream::new(&bad_head), b"A").is_some());
        }
    }

    #[test]
    fn test_custom_typeface_deserialize_error_cases() {
        let mut builder = CustomTypefaceBuilder::new();
        builder.set_glyph_path(0, 5.0, Rect::new(0.0, 0.0, 1.0, 1.0), vec![0, 0, 0, 0]);
        let tf = builder.detach().unwrap();
        let valid = tf.serialize();

        // Negative glyphCount -> None
        let mut neg_count = valid.clone();
        let count_off = 16 + FontMetrics::SERIALIZED_SIZE + 4;
        neg_count[count_off..count_off + 4].copy_from_slice(&(-1i32).to_ne_bytes());
        assert!(deserialize_custom_typeface(&mut SliceCustomReader::new(&neg_count)).is_none());

        // Huge glyphCount > 65536 -> None
        let mut huge_count = valid.clone();
        huge_count[count_off..count_off + 4].copy_from_slice(&(65_537i32).to_ne_bytes());
        assert!(deserialize_custom_typeface(&mut SliceCustomReader::new(&huge_count)).is_none());

        // Invalid glyph type (kDrawable = 1) -> None
        let mut bad_gtype = valid.clone();
        let gtype_off = count_off + 4;
        bad_gtype[gtype_off..gtype_off + 4].copy_from_slice(&1u32.to_ne_bytes());
        assert!(deserialize_custom_typeface(&mut SliceCustomReader::new(&bad_gtype)).is_none());

        // Non-finite bounds (NaN) -> None
        let mut nan_bounds = valid.clone();
        let bounds_off = gtype_off + 8;
        nan_bounds[bounds_off..bounds_off + 4].copy_from_slice(&f32::NAN.to_ne_bytes());
        assert!(deserialize_custom_typeface(&mut SliceCustomReader::new(&nan_bounds)).is_none());

        // Oversized path length -> remaining_length_is_below rejects before allocation
        let mut huge_sz = valid.clone();
        let sz_off = bounds_off + 16;
        huge_sz[sz_off..sz_off + core::mem::size_of::<usize>()]
            .copy_from_slice(&(usize::MAX / 2).to_ne_bytes());
        assert!(deserialize_custom_typeface(&mut SliceCustomReader::new(&huge_sz)).is_none());

        // Truncated at every prefix length < valid.len() -> None
        for trunc_len in [0, 10, 40, 80, count_off + 2, valid.len() - 1] {
            assert!(
                deserialize_custom_typeface(&mut SliceCustomReader::new(&valid[..trunc_len]))
                    .is_none()
            );
        }
    }

    #[test]
    fn test_char_to_glyph_slope_boundaries() {
        let mut cache = CharToGlyphCache::new();
        // Insert 20 evenly spaced keys to exceed SMALL_COUNT_LIMIT (16)
        for i in 1..=20 {
            cache.add_char_and_glyph(i * 100, (i * 7) as u16);
        }
        assert_eq!(cache.count(), 22);
        // Below first real key
        assert_eq!(cache.find_glyph_index(50), !1);
        // Exact first real key
        assert_eq!(cache.find_glyph_index(100), 7);
        // Exact last real key
        assert_eq!(cache.find_glyph_index(2000), 140);
        // Above last real key
        assert_eq!(cache.find_glyph_index(2500), !21);
        // Misses between real keys (exercises both forward and backward slope walks)
        for i in 1..20 {
            let miss = i * 100 + 50;
            let res = cache.find_glyph_index(miss);
            assert_eq!(res, !((i + 1) as i32));
        }
    }

    #[test]
    fn test_ordered_font_mgr_empty_and_edge_cases() {
        let mgr: OrderedFontMgr<MockFontMgr> = OrderedFontMgr::new();
        assert!(mgr.is_empty());
        assert_eq!(mgr.count_families(), 0);
        assert_eq!(mgr.get_family_name(0), None);
        assert_eq!(mgr.create_style_set(0), None);
        assert_eq!(mgr.match_family(Some("Sans")), None);
        assert_eq!(mgr.match_family_style(Some("Sans"), 400), None);
        assert_eq!(mgr.legacy_make_typeface(Some("Sans"), 400), None);

        // First manager has 0 families, second has 2
        let mut mgr2 = OrderedFontMgr::new();
        mgr2.append(MockFontMgr {
            families: vec![],
            legacy_tag: "empty",
        });
        mgr2.append(MockFontMgr {
            families: vec!["A", "B"],
            legacy_tag: "second",
        });
        assert_eq!(mgr2.count_families(), 2);
        assert_eq!(mgr2.get_family_name(0).as_deref(), Some("A"));
        assert_eq!(mgr2.get_family_name(1).as_deref(), Some("B"));
        assert_eq!(mgr2.match_family(Some("B")).as_deref(), Some("matched:B"));
    }

    // =========================================================================
    // 2. SkOTUtils tests
    // =========================================================================

    #[test]
    fn test_calc_table_checksum_and_size() {
        assert_eq!(calc_table_size(0), Some(0));
        assert_eq!(calc_table_size(1), Some(4));
        assert_eq!(calc_table_size(4), Some(4));
        assert_eq!(calc_table_size(5), Some(8));
        assert_eq!(calc_table_size(usize::MAX), None);

        assert_eq!(calc_table_checksum(&[]), 0);
        assert_eq!(calc_table_checksum(&[0x01, 0x02, 0x03, 0x04]), 0x0102_0304);
        assert_eq!(
            calc_table_checksum(&[0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00, 0x02]),
            1
        );
        // Unaligned trailing bytes zero-padded on the right
        assert_eq!(calc_table_checksum(&[0x12, 0x34]), 0x1234_0000);
    }

    #[test]
    fn test_rename_font_roundtrip_and_alignments() {
        let old_name = build_format0_name_table(&[RawNameRec {
            platform: platform_id::WINDOWS,
            encoding: encoding_id::windows::UNICODE_BMP_UCS2,
            language: 0x0409,
            name_id: name_id::FONT_FAMILY_NAME,
            bytes: utf16be_bytes("Orig"),
        }]);
        let dir_end = (SFNT_HEADER_SIZE + 2 * TABLE_DIRECTORY_ENTRY_SIZE) as u32;
        let old_name_len = old_name.len() as u32;
        let old_name_padded = (old_name_len + 3) & !3;
        let head_offset = dir_end + old_name_padded;
        let total = (head_offset as usize) + HEAD_TABLE_SIZE;

        let mut font = make_sfnt(
            2,
            &[
                (NAME_TABLE_TAG, dir_end, old_name_len),
                (HEAD_TABLE_TAG, head_offset, HEAD_TABLE_SIZE as u32),
            ],
            total,
        );
        font[dir_end as usize..dir_end as usize + old_name.len()].copy_from_slice(&old_name);

        let mut stream = SliceFontStream::new(&font);
        let renamed = rename_font(&mut stream, b"Renamed").expect("rename succeeded");
        assert_eq!(renamed.len() & 3, 0);
        assert_eq!(calc_table_checksum(&renamed), HEAD_FONT_CHECKSUM);

        // Verify directory offsets & new name table records.
        let new_name_off = u32::from_be_bytes(renamed[20..24].try_into().unwrap()) as usize;
        let new_name_len = u32::from_be_bytes(renamed[24..28].try_into().unwrap()) as usize;
        let new_head_off = u32::from_be_bytes(renamed[36..40].try_into().unwrap());
        assert_eq!(new_name_off & 3, 0);
        assert_eq!(new_head_off, dir_end);

        let mut iter = NameTableIterator::with_type(
            &renamed[new_name_off..new_name_off + new_name_len],
            name_id::FONT_FAMILY_NAME,
        );
        let r1 = iter.next_record().unwrap();
        let r2 = iter.next_record().unwrap();
        assert_eq!(r1.name, "Renamed");
        assert_eq!(r1.language, "en-US");
        assert_eq!(r2.name, "Renamed");
        assert!(iter.next_record().is_none());

        // Second pass rename (now 'name' is at end of stream)
        let mut s2 = SliceFontStream::new(&renamed);
        let renamed2 = rename_font(&mut s2, b"SecondPassLongerName").unwrap();
        assert_eq!(renamed2.len() & 3, 0);
        assert_eq!(calc_table_checksum(&renamed2), HEAD_FONT_CHECKSUM);

        // Exercise all mod-4 alignments and edge name lengths (0, 1, 2, 3, 32767)
        let max_name = vec![b'N'; 32768];
        assert!(rename_font(&mut SliceFontStream::new(&font), &max_name).is_none());
        for extra in 0..4usize {
            let mut mod_font = font.clone();
            mod_font.extend(std::iter::repeat_n(0x5Au8, extra));
            for &nlen in &[0usize, 1, 2, 3, 32767] {
                let r = rename_font(&mut SliceFontStream::new(&mod_font), &max_name[..nlen])
                    .expect("valid rename");
                assert_eq!(r.len() & 3, 0);
                assert_eq!(calc_table_checksum(&r), HEAD_FONT_CHECKSUM);
            }
        }
    }

    #[test]
    fn test_rename_font_malformed_and_lying_stream() {
        // Malformed SFNTs from FontNamesTest.cpp
        let malformed = [
            make_sfnt(1, &[(NAME_TABLE_TAG, 800, 900)], 1024),
            make_sfnt(1, &[(NAME_TABLE_TAG, 28, u32::MAX)], 128),
            make_sfnt(100, &[(NAME_TABLE_TAG, 28, 32)], 128),
            make_sfnt(
                2,
                &[
                    (NAME_TABLE_TAG, 44, 40),
                    (HEAD_TABLE_TAG, 60, HEAD_TABLE_SIZE as u32),
                ],
                128,
            ),
        ];
        for bad in &malformed {
            assert!(rename_font(&mut SliceFontStream::new(bad), b"A").is_none());
        }

        // LyingStream tests
        struct LyingStream<'a> {
            data: &'a [u8],
            claimed_len: usize,
            avail: usize,
            avail_after_rewind: usize,
            pos: usize,
            allow_rewind: bool,
        }
        impl RenameFontStream for LyingStream<'_> {
            fn read(&mut self, buf: &mut [u8]) -> usize {
                let n = buf.len().min(self.avail.saturating_sub(self.pos));
                buf[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
                self.pos += n;
                n
            }
            fn skip(&mut self, len: usize) -> usize {
                let n = len.min(self.avail.saturating_sub(self.pos));
                self.pos += n;
                n
            }
            fn rewind(&mut self) -> bool {
                if !self.allow_rewind {
                    return false;
                }
                self.pos = 0;
                self.avail = self.avail_after_rewind;
                true
            }
            fn get_length(&self) -> usize {
                self.claimed_len
            }
        }

        let dir_end = SFNT_HEADER_SIZE + 2 * TABLE_DIRECTORY_ENTRY_SIZE;
        let old_name_padded = 28usize;
        let head_off = dir_end + old_name_padded;
        let valid = make_sfnt(
            2,
            &[
                (NAME_TABLE_TAG, dir_end as u32, 26),
                (HEAD_TABLE_TAG, head_off as u32, HEAD_TABLE_SIZE as u32),
            ],
            head_off + HEAD_TABLE_SIZE,
        );

        let mut no_rewind = LyingStream {
            data: &valid,
            claimed_len: valid.len(),
            avail: valid.len(),
            avail_after_rewind: valid.len(),
            pos: 0,
            allow_rewind: false,
        };
        assert!(rename_font(&mut no_rewind, b"A").is_none());

        let mut short_prefix = LyingStream {
            data: &valid,
            claimed_len: valid.len(),
            avail: valid.len(),
            avail_after_rewind: dir_end - 1,
            pos: 0,
            allow_rewind: true,
        };
        assert!(rename_font(&mut short_prefix, b"A").is_none());

        let mut short_skip = LyingStream {
            data: &valid,
            claimed_len: valid.len(),
            avail: valid.len(),
            avail_after_rewind: dir_end + old_name_padded - 1,
            pos: 0,
            allow_rewind: true,
        };
        assert!(rename_font(&mut short_skip, b"A").is_none());

        let mut short_suffix = LyingStream {
            data: &valid,
            claimed_len: valid.len(),
            avail: valid.len(),
            avail_after_rewind: valid.len() - 1,
            pos: 0,
            allow_rewind: true,
        };
        assert!(rename_font(&mut short_suffix, b"A").is_none());
    }

    #[test]
    fn test_advanced_typeface_flags() {
        assert_eq!(advanced_typeface_flags_from_fs_type(0u16.to_be()), 0);
        // Restricted (bit 1) -> NotEmbeddable
        assert_eq!(
            advanced_typeface_flags_from_fs_type((1u16 << 1).to_be()),
            FONT_FLAG_NOT_EMBEDDABLE
        );
        // Bitmap (bit 9) -> NotEmbeddable
        assert_eq!(
            advanced_typeface_flags_from_fs_type((1u16 << 9).to_be()),
            FONT_FLAG_NOT_EMBEDDABLE
        );
        // NoSubsetting (bit 8) -> NotSubsettable
        assert_eq!(
            advanced_typeface_flags_from_fs_type((1u16 << 8).to_be()),
            FONT_FLAG_NOT_SUBSETTABLE
        );
        // Both Restricted + NoSubsetting
        assert_eq!(
            advanced_typeface_flags_from_fs_type(((1u16 << 1) | (1u16 << 8)).to_be()),
            FONT_FLAG_NOT_EMBEDDABLE | FONT_FLAG_NOT_SUBSETTABLE
        );
        // PreviewPrint (bit 2) and Editable (bit 3) do not restrict embedding
        assert_eq!(
            advanced_typeface_flags_from_fs_type(((1u16 << 2) | (1u16 << 3)).to_be()),
            0
        );
    }

    // =========================================================================
    // 3. SkCharToGlyphCache tests
    // =========================================================================

    #[test]
    fn test_char_to_glyph_cache_skia_500_step() {
        // Exact port of `DEF_TEST(chartoglyph_cache)` from `tests/CharToGlyphCache.cpp`.
        let hash_to_glyph = |v: u32| -> u16 { (((v >> 16) ^ v) & 0xFFFF) as u16 };
        let mut cache = CharToGlyphCache::new();
        assert_eq!(cache.count(), 2); // sentinels only
        assert_eq!(SENTINEL_MIN, i32::MIN);
        assert_eq!(SENTINEL_MAX, i32::MAX);

        let step = 3;
        let mut u = 0i32;
        for i in 0..500 {
            u += step;
            let glyph = hash_to_glyph(u as u32);
            let idx = cache.find_glyph_index(u);
            assert!(idx < 0);
            cache.insert_char_and_glyph((!idx) as usize, u, glyph);

            let mut u2 = 0i32;
            for _ in 0..=i {
                u2 += step;
                let expected = hash_to_glyph(u2 as u32) as i32;
                assert_eq!(cache.find_glyph_index(u2), expected);
            }
        }
        assert_eq!(cache.count(), 502);

        // Reverse / non-uniform insertions exercising slope search in both directions.
        cache.reset();
        assert_eq!(cache.count(), 2);
        for &(ch, gid) in &[
            (0x10000, 100u16),
            (0x0041, 1),
            (0x005A, 26),
            (0x20AC, 99),
            (0x0042, 2),
            (0x0043, 3),
            (0x0044, 4),
            (0x0045, 5),
            (0x0046, 6),
            (0x0047, 7),
            (0x0048, 8),
            (0x0049, 9),
            (0x004A, 10),
            (0x004B, 11),
            (0x004C, 12),
            (0x004D, 13),
            (0x004E, 14),
            (0x004F, 15),
            (0x0050, 16),
            (0x0010, 50),
            (0x10FFFF, 500),
        ] {
            cache.add_char_and_glyph(ch, gid);
        }
        assert_eq!(cache.find_glyph_index(0x0010), 50);
        assert_eq!(cache.find_glyph_index(0x0041), 1);
        assert_eq!(cache.find_glyph_index(0x20AC), 99);
        assert_eq!(cache.find_glyph_index(0x10FFFF), 500);
        assert!(cache.find_glyph_index(0x0001) < 0);
        assert!(cache.find_glyph_index(0x0051) < 0);
        assert!(cache.find_glyph_index(0x110000) < 0);
    }

    // =========================================================================
    // 4. SkCustomTypeface tests
    // =========================================================================

    #[test]
    fn test_custom_typeface_builder_metrics_and_serialization() {
        // Empty builder returns None on detach.
        assert!(CustomTypefaceBuilder::new().detach().is_none());

        let mut builder = CustomTypefaceBuilder::new();
        let base_fm = FontMetrics {
            flags: 0x0F,
            top: -10.0,
            ascent: -8.0,
            descent: 2.0,
            bottom: 4.0,
            leading: 1.0,
            avg_char_width: 5.0,
            max_char_width: 10.0,
            x_min: -1.0,
            x_max: 9.0,
            x_height: -4.0,
            cap_height: -7.0,
            underline_thickness: 0.5,
            underline_position: 1.5,
            strikeout_thickness: 0.5,
            strikeout_position: -3.0,
        };
        builder.set_metrics(base_fm, 2.0);
        builder.set_font_style(700 + (5 << 16));
        builder.set_glyph_path(0, 10.0, Rect::new(1.0, -5.0, 8.0, 2.0), vec![1, 2, 3, 4]);
        builder.set_glyph_drawable(2, 15.0, Rect::new(-2.0, -10.0, 12.0, 3.0));

        let tf = builder.detach().expect("non-empty custom typeface");
        assert_eq!(tf.glyph_count(), 3);
        assert_eq!(tf.upem(), CUSTOM_TYPEFACE_UPEM);
        assert_eq!(tf.compute_bounds(), Rect::new(-2.0, -10.0, 12.0, 3.0));

        // CharsToGlyphs & GlyphToUnicodeMap
        let mut gids = [99u16; 4];
        tf.chars_to_glyphs(&[0, 1, 2, 5], &mut gids);
        assert_eq!(gids, [0, 1, 2, 0]);
        let mut unis = [-1i32; 3];
        tf.glyph_to_unicode_map(&mut unis);
        assert_eq!(unis, [0, 1, 2]);

        // Scaler metrics for path glyph, drawable glyph, and out-of-range glyph
        let scale2 = Matrix3x3([2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0]);
        let m_path = tf.generate_glyph_metrics(0, &scale2, 0, 0, 1);
        assert_eq!(m_path.advance_x, 20.0);
        assert!(m_path.compute_from_path);
        assert!(!m_path.never_request_path);

        let m_draw = tf.generate_glyph_metrics(2, &scale2, 32768, 0, 1);
        assert_eq!(m_draw.advance_x, 30.0);
        assert_eq!(m_draw.mask_format, MASK_FORMAT_ARGB32);
        assert!(m_draw.never_request_path);
        assert!(!m_draw.compute_from_path);
        // Rect(-2,-10,12,3) * 2 = (-4,-20,24,6), offset +0.5 X -> (-3.5,-20,24.5,6), roundOut -> (-4,-20,25,6)
        assert_eq!(m_draw.bounds.left, -4);
        assert_eq!(m_draw.bounds.top, -20);
        assert_eq!(m_draw.bounds.right, 25);
        assert_eq!(m_draw.bounds.bottom, 6);

        let m_oob = tf.generate_glyph_metrics(99, &scale2, 0, 0, 1);
        assert!(m_oob.never_request_path);
        assert!(!m_oob.compute_from_path);

        // Scaled font metrics
        let scaled_fm = tf.generate_font_metrics(&scale2);
        assert_eq!(scaled_fm, scale_font_metrics(tf.metrics(), 2.0, 2.0));

        // Binary stream serialize & deserialize round-trip
        let bytes = tf.serialize();
        assert_eq!(&bytes[0..16], CUSTOM_TYPEFACE_HEADER);
        let mut reader = SliceCustomReader::new(&bytes);
        let parsed = deserialize_custom_typeface(&mut reader).expect("deserialize succeeded");
        assert_eq!(parsed.style_value, tf.style_value());
        assert_eq!(parsed.metrics, tf.metrics());
        assert_eq!(parsed.glyphs.len(), 3);
        assert_eq!(parsed.glyphs[0].advance, 10.0);
        assert_eq!(parsed.glyphs[0].path_data, vec![1, 2, 3, 4]);
        assert_eq!(parsed.glyphs[2].advance, 15.0);

        // Reject corrupt header & invalid glyph count & non-finite bounds
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert!(deserialize_custom_typeface(&mut SliceCustomReader::new(&bad)).is_none());
    }

    #[test]
    fn test_custom_typeface_sparse_high_pua_memory_and_exactness() {
        // Mirrors Lottie `skottie-text-animatedglyphs-01..04.json`: 19 populated glyphs up to 0xE002
        // (logical glyph_count = 57_347).
        const MAX_PUA_GID: u16 = 0xE002;
        const LOGICAL_COUNT: usize = (MAX_PUA_GID as usize) + 1;
        let pua_gids: [u16; 19] = [
            0x0020, 0x0041, 0x0042, 0x0043, 0x0044, 0x0045, 0x0046, 0x0047, 0x0048, 0x0049,
            0x004A, 0x004B, 0x004C, 0x004D, 0x004E, 0xE000, 0xE001, 0xE002, 0x004F,
        ];

        // 1. Construct via CustomTypefaceBuilder (out-of-order insertion, mix of path + drawable).
        let mut builder = CustomTypefaceBuilder::new();
        builder.set_font_style(400 + (5 << 16));
        for (i, &gid) in pua_gids.iter().enumerate() {
            let adv = 10.0 + (i as f32) * 1.5;
            if gid == 0xE001 {
                builder.set_glyph_drawable(gid, adv, Rect::new(-1.0, -8.0, 9.0, 2.0));
            } else {
                let pb = Rect::new(0.0, -(i as f32 + 1.0), adv, 1.0);
                builder.set_glyph_path(gid, adv, pb, vec![gid as u8, (gid >> 8) as u8, 0, 0]);
            }
        }

        let tf = builder.detach().expect("sparse high-PUA typeface");
        assert_eq!(tf.glyph_count(), LOGICAL_COUNT);
        assert_eq!(tf.populated_glyph_count(), 19);
        // Must stay tiny (< 16 KB) instead of allocating 57,347 * 64 B = 3.58 MB!
        assert!(
            tf.approx_bytes_used() < 16 * 1024,
            "sparse CustomTypeface used {} bytes (expected < 16384)",
            tf.approx_bytes_used()
        );
        // Union bounds: x_min = -1.0 (from drawable), top = -19.0 (from i=18), x_max = 37.0 (i=18), bottom = 2.0 (drawable).
        assert_eq!(tf.compute_bounds(), Rect::new(-1.0, -19.0, 37.0, 2.0));

        // Verify chars_to_glyphs for low, unpopulated in-range, max PUA, and out-of-range.
        let mut gids_out = [99u16; 5];
        tf.chars_to_glyphs(&[0, 0x0041, 0xDFFF, 0xE002, 0xE003], &mut gids_out);
        assert_eq!(gids_out, [0, 0x0041, 0xDFFF, 0xE002, 0]);

        // Verify glyph_to_unicode_map on prefix.
        let mut uni_prefix = [-1i32; 5];
        tf.glyph_to_unicode_map(&mut uni_prefix);
        assert_eq!(uni_prefix, [0, 1, 2, 3, 4]);

        // Matrix with scale + translation to distinguish in-range unpopulated vs out-of-range!
        let mat = Matrix3x3([2.0, 0.0, 5.0, 0.0, 2.0, 3.0, 0.0, 0.0, 1.0]);

        // Populated high-PUA path glyph (0xE002, i = 17 -> adv = 35.5)
        let m_pua = tf.generate_glyph_metrics(0xE002, &mat, 0, 0, 1);
        assert_eq!(m_pua.advance_x, 35.5 * 2.0 + 5.0);
        assert_eq!(m_pua.advance_y, 3.0);
        assert!(m_pua.compute_from_path);
        assert!(!m_pua.never_request_path);

        // Populated high-PUA drawable glyph (0xE001, i = 16 -> adv = 34.0)
        let m_draw = tf.generate_glyph_metrics(0xE001, &mat, 0, 0, 1);
        assert_eq!(m_draw.advance_x, 34.0 * 2.0 + 5.0);
        assert_eq!(m_draw.advance_y, 3.0);
        assert_eq!(m_draw.mask_format, MASK_FORMAT_ARGB32);
        assert!(m_draw.never_request_path);
        assert!(!m_draw.compute_from_path);
        // Rect(-1, -8, 9, 2) * 2 + (5, 3) = (3, -13, 23, 7)
        assert_eq!(m_draw.bounds.left, 3);
        assert_eq!(m_draw.bounds.top, -13);
        assert_eq!(m_draw.bounds.right, 23);
        assert_eq!(m_draw.bounds.bottom, 7);

        // Unpopulated IN-RANGE glyphs (0, 0xDFFF): match default GlyphRec behavior.
        for &unpop in &[0u16, 1, 0x0050, 0xDFFF] {
            assert_eq!(tf.glyph(unpop), Some(CustomGlyphRec::default()));
            let m = tf.generate_glyph_metrics(unpop, &mat, 0, 0, 1);
            assert_eq!(m.advance_x, 5.0);
            assert_eq!(m.advance_y, 3.0);
            assert!(m.compute_from_path);
            assert!(!m.never_request_path);
        }

        // OUT-OF-RANGE glyphs (0xE003, 0xFFFF): advance is (0, 0), never_request_path = true.
        for &oob in &[0xE003u16, 0xFFFF] {
            assert_eq!(tf.glyph(oob), None);
            let m = tf.generate_glyph_metrics(oob, &mat, 0, 0, 1);
            assert_eq!(m.advance_x, 0.0);
            assert_eq!(m.advance_y, 0.0);
            assert!(!m.compute_from_path);
            assert!(m.never_request_path);
        }

        // 2. Verify FFI-style `from_sparse_parts` (no serialized_paths): even smaller footprint,
        //    and handles unsorted duplicates + zero-advance glyph with non-empty union_bounds +
        //    all-default non-empty typeface.
        let ffi_entries = vec![
            SparseGlyphInput {
                gid: 0xE002,
                rec: CustomGlyphRec {
                    advance: 12.0,
                    bounds: Rect::default(),
                    is_drawable: false,
                },
                union_bounds: Rect::new(0.0, -5.0, 10.0, 1.0),
            },
            // Overwrite gid 0xE002 (last entry wins)
            SparseGlyphInput {
                gid: 0xE002,
                rec: CustomGlyphRec {
                    advance: 20.0,
                    bounds: Rect::default(),
                    is_drawable: false,
                },
                union_bounds: Rect::new(0.0, -6.0, 18.0, 2.0),
            },
            // Zero-advance path glyph whose union_bounds still contributes to font bounds
            SparseGlyphInput {
                gid: 0x0041,
                rec: CustomGlyphRec::default(),
                union_bounds: Rect::new(-3.0, -10.0, 4.0, 5.0),
            },
        ];
        let ffi_tf = CustomTypeface::from_sparse_parts(
            400,
            FontMetrics::default(),
            LOGICAL_COUNT,
            ffi_entries,
        )
        .expect("ffi sparse typeface");
        assert_eq!(ffi_tf.glyph_count(), LOGICAL_COUNT);
        assert_eq!(ffi_tf.populated_glyph_count(), 1);
        assert!(ffi_tf.approx_bytes_used() < 1024);
        assert_eq!(ffi_tf.compute_bounds(), Rect::new(-3.0, -10.0, 18.0, 5.0));
        assert_eq!(
            ffi_tf.glyph(0xE002),
            Some(CustomGlyphRec {
                advance: 20.0,
                bounds: Rect::default(),
                is_drawable: false,
            })
        );
        assert_eq!(ffi_tf.glyph(0x0041), Some(CustomGlyphRec::default()));

        // All-default non-empty typeface (`glyph_count > 0`, 0 populated entries).
        let empty_tf = CustomTypeface::from_sparse_parts(400, FontMetrics::default(), 10, vec![])
            .expect("all-default typeface with glyph_count > 0");
        assert_eq!(empty_tf.glyph_count(), 10);
        assert_eq!(empty_tf.populated_glyph_count(), 0);
        assert_eq!(empty_tf.compute_bounds(), Rect::inverted_max());

        // 3. Verify sparse serialization round-trip matches dense layout byte-for-byte.
        let mut small_sparse = CustomTypefaceBuilder::new();
        small_sparse.set_glyph_path(0, 4.0, Rect::new(0.0, -2.0, 4.0, 0.0), vec![1, 2, 3, 4]);
        small_sparse.set_glyph_path(5, 8.0, Rect::new(0.0, -4.0, 8.0, 0.0), vec![5, 6, 7, 8]);
        let small_tf = small_sparse.detach().unwrap();
        assert_eq!(small_tf.glyph_count(), 6);
        assert_eq!(small_tf.populated_glyph_count(), 2);
        let serialized = small_tf.serialize();
        let parsed = deserialize_custom_typeface(&mut SliceCustomReader::new(&serialized))
            .expect("sparse serialize round-trip");
        assert_eq!(parsed.glyphs.len(), 6);
        assert_eq!(parsed.glyphs[0].advance, 4.0);
        assert_eq!(parsed.glyphs[0].path_data, vec![1, 2, 3, 4]);
        for unpop in 1..5 {
            assert_eq!(parsed.glyphs[unpop].advance, 0.0);
            assert!(parsed.glyphs[unpop].path_data.is_empty());
        }
        assert_eq!(parsed.glyphs[5].advance, 8.0);
        assert_eq!(parsed.glyphs[5].path_data, vec![5, 6, 7, 8]);
    }

    // =========================================================================
    // 5. SkOrderedFontMgr tests
    // =========================================================================

    struct MockFontMgr {
        families: Vec<&'static str>,
        legacy_tag: &'static str,
    }

    impl FontMgrBackend for MockFontMgr {
        type StyleSet = String;
        type Typeface = String;

        fn count_families(&self) -> i32 {
            self.families.len() as i32
        }
        fn get_family_name(&self, index: i32) -> Option<String> {
            self.families.get(index as usize).map(|s| (*s).to_string())
        }
        fn create_style_set(&self, index: i32) -> Option<String> {
            self.families.get(index as usize).map(|s| format!("set:{s}"))
        }
        fn match_family(&self, family_name: Option<&str>) -> Option<(String, usize)> {
            let name = family_name?;
            if self.families.contains(&name) {
                Some((format!("matched:{name}"), 1))
            } else {
                Some(("empty".to_string(), 0))
            }
        }
        fn match_family_style(&self, family_name: Option<&str>, style: i32) -> Option<String> {
            let name = family_name?;
            self.families
                .contains(&name)
                .then(|| format!("tf:{name}:{style}"))
        }
        fn match_family_style_character(
            &self,
            family_name: Option<&str>,
            _style: i32,
            _bcp47: &[&str],
            character: i32,
        ) -> Option<String> {
            let name = family_name?;
            self.families
                .contains(&name)
                .then(|| format!("char:{name}:{character}"))
        }
        fn legacy_make_typeface(&self, family_name: Option<&str>, style: i32) -> Option<String> {
            Some(format!(
                "legacy:{}:{}:{style}",
                self.legacy_tag,
                family_name.unwrap_or("")
            ))
        }
    }

    #[test]
    fn test_ordered_font_mgr_dispatch() {
        let mut mgr = OrderedFontMgr::new();
        mgr.append(MockFontMgr {
            families: vec!["Sans", "Serif"],
            legacy_tag: "m0",
        });
        mgr.append(MockFontMgr {
            families: vec!["Mono"],
            legacy_tag: "m1",
        });

        assert_eq!(mgr.count_families(), 3);
        assert_eq!(mgr.get_family_name(0).as_deref(), Some("Sans"));
        assert_eq!(mgr.get_family_name(1).as_deref(), Some("Serif"));
        assert_eq!(mgr.get_family_name(2).as_deref(), Some("Mono"));
        assert_eq!(mgr.get_family_name(3), None);

        assert_eq!(mgr.create_style_set(2).as_deref(), Some("set:Mono"));
        assert_eq!(mgr.match_family(Some("Mono")).as_deref(), Some("matched:Mono"));
        assert_eq!(mgr.match_family(Some("Missing")), None);
        assert_eq!(
            mgr.match_family_style(Some("Serif"), 400).as_deref(),
            Some("tf:Serif:400")
        );
        assert_eq!(
            mgr.match_family_style_character(Some("Mono"), 400, &["en"], 65)
                .as_deref(),
            Some("char:Mono:65")
        );
        assert_eq!(
            mgr.legacy_make_typeface(Some("Mono"), 700).as_deref(),
            Some("legacy:m1:Mono:700")
        );
        assert_eq!(mgr.legacy_make_typeface(Some("Missing"), 400), None);
        assert_eq!(mgr.make_from_data(&[1, 2, 3], 0), None);
        assert_eq!(mgr.make_from_file("/tmp/a.ttf", 0), None);

        // Verify lazy callback evaluation stops once resolved.
        let mut queries = 0usize;
        let res = resolve_family_index(3, 1, |i| {
            queries += 1;
            [2, 5, 10][i]
        });
        assert_eq!(
            res,
            Some(FamilyIndexResolution {
                fm_index: 0,
                local_index: 1
            })
        );
        assert_eq!(queries, 1);
        assert_eq!(count_total_families(3, |i| [2, 5, 10][i]), 17);
        assert_eq!(find_first_matching_manager(3, |i| i == 2), Some(2));
    }

    // =========================================================================
    // 6. SkTypeface_proxy tests
    // =========================================================================

    struct MockTypeface;
    impl TypefaceDelegate for MockTypeface {
        fn get_upem(&self) -> i32 {
            1000
        }
        fn glyph_mask_needs_current_color(&self) -> bool {
            true
        }
        fn get_font_style(&self) -> i32 {
            400
        }
        fn get_fixed_pitch(&self) -> bool {
            true
        }
        fn get_family_name(&self) -> String {
            "MockFamily".into()
        }
        fn get_postscript_name(&self) -> Option<String> {
            Some("Mock-PS".into())
        }
        fn get_resource_name(&self) -> (i32, Option<String>) {
            (1, Some("mock.ttf".into()))
        }
        fn count_glyphs(&self) -> i32 {
            128
        }
        fn chars_to_glyphs(&self, chars: &[i32], out: &mut [u16]) {
            for (c, o) in chars.iter().zip(out.iter_mut()) {
                *o = (*c as u16).wrapping_add(1);
            }
        }
        fn glyph_to_unicode_map(&self, out: &mut [i32]) {
            for (i, o) in out.iter_mut().enumerate() {
                *o = (i as i32) + 32;
            }
        }
        fn get_table_tags(&self, out: &mut [u32]) -> i32 {
            if let Some(first) = out.first_mut() {
                *first = u32::from_be_bytes(*b"name");
            }
            1
        }
        fn get_table_data(&self, _tag: u32, _offset: usize, out: &mut [u8]) -> usize {
            out.fill(0xAB);
            out.len()
        }
        fn get_kerning_pair_adjustments(&self, _glyphs: &[u16], out: &mut [i32]) -> bool {
            out.fill(-5);
            true
        }
    }

    struct MockScaler;
    impl ScalerContextDelegate for MockScaler {
        type Metrics = u16;
        type Path = Vec<u8>;
        type Drawable = u32;
        type FontMetrics = i32;

        fn generate_metrics(&mut self, gid: u16) -> u16 {
            gid * 2
        }
        fn generate_image(&mut self, gid: u16, buffer: &mut [u8]) {
            buffer.fill(gid as u8);
        }
        fn generate_path(&mut self, gid: u16) -> Option<Vec<u8>> {
            Some(vec![gid as u8])
        }
        fn generate_drawable(&mut self, gid: u16) -> Option<u32> {
            Some(gid as u32 + 10)
        }
        fn generate_font_metrics(&mut self) -> i32 {
            42
        }
    }

    #[test]
    fn test_proxy_typeface_and_scaler_delegation() {
        let proxy = ProxyTypeface::new(MockTypeface, 700, false);
        assert_eq!(proxy.proxy_style(), 700);
        assert!(!proxy.proxy_is_fixed_pitch());
        assert_eq!(proxy.get_upem(), 1000);
        assert!(proxy.glyph_mask_needs_current_color());
        assert_eq!(proxy.get_font_style(), 400);
        assert!(proxy.get_fixed_pitch());
        assert_eq!(proxy.get_family_name(), "MockFamily");
        assert_eq!(proxy.get_postscript_name().as_deref(), Some("Mock-PS"));
        assert_eq!(proxy.get_resource_name(), (1, Some("mock.ttf".into())));
        assert_eq!(proxy.count_glyphs(), 128);

        let mut gids = [0u16; 2];
        proxy.chars_to_glyphs(&[65, 66], &mut gids);
        assert_eq!(gids, [66, 67]);

        let mut map = [0i32; 2];
        proxy.glyph_to_unicode_map(&mut map);
        assert_eq!(map, [32, 33]);

        let mut tags = [0u32; 1];
        assert_eq!(proxy.get_table_tags(&mut tags), 1);
        let mut tbl = [0u8; 4];
        assert_eq!(proxy.get_table_data(tags[0], 0, &mut tbl), 4);
        assert_eq!(tbl, [0xAB; 4]);
        let mut kern = [0i32; 2];
        assert!(proxy.get_kerning_pair_adjustments(&gids, &mut kern));
        assert_eq!(kern, [-5, -5]);

        let mut sc = ProxyScalerContext::new(MockScaler);
        assert_eq!(sc.generate_metrics(7), 14);
        let mut img = [0u8; 3];
        sc.generate_image(9, &mut img);
        assert_eq!(img, [9, 9, 9]);
        assert_eq!(sc.generate_path(5), Some(vec![5]));
        assert_eq!(sc.generate_drawable(5), Some(15));
        assert_eq!(sc.generate_font_metrics(), 42);
    }
}
