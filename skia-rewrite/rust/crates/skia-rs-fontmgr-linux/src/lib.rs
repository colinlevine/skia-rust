#![forbid(unsafe_code)]

//! Safe pure-Rust Linux & Android font manager logic (`P6A.9`).
//!
//! Covers:
//! - `src/ports/SkFontMgr_custom.cpp`
//! - `src/ports/SkFontMgr_custom_directory.cpp`
//! - `src/ports/SkFontMgr_custom_embedded.cpp`
//! - `src/ports/SkFontMgr_custom_empty.cpp`
//! - `src/ports/SkFontMgr_android.cpp`
//! - `src/ports/SkFontMgr_android_parser.cpp`

pub mod android;
pub mod android_parser;
pub mod custom;
pub mod language;
pub mod numbers;
pub mod style;

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::android::{
        format_fallback_name, resolve_android_face_style, resolve_android_variant,
        system_font_use_order, AndroidFaceMeta, AndroidFontIndex, AndroidSystemFontUse,
    };
    use crate::android_parser::{
        collect_locale_fallback_files, get_custom_font_families_with,
        get_system_font_families_with, mixin_vendor_fallback_families, system_base_path,
        AndroidXmlParserState, FontFamily, FontFileStyle, FONT_VARIANT_COMPACT,
        FONT_VARIANT_DEFAULT, FONT_VARIANT_ELEGANT, LMP_SYSTEM_FONTS_FILE, OLD_SYSTEM_FONTS_FILE,
        PRODUCT_CUSTOMIZATION_FILE, VENDOR_FONTS_FILE, FALLBACK_FONTS_FILE,
    };
    use crate::custom::{
        find_custom_family_index, pack_face_instance_index, pick_custom_default_family,
        scan_directory_fonts, CustomFontCatalog,
    };
    use crate::language::{parse_space_separated_languages, Language};
    use crate::numbers::{
        ascii_to_lowercase, fixed_to_scalar, four_byte_tag, parse_fixed,
        parse_non_negative_integer_i32, trim_xml_whitespace,
    };
    use crate::style::{
        match_style_css3, FontStyle, SLANT_ITALIC, SLANT_OBLIQUE, SLANT_UPRIGHT, WEIGHT_BLACK,
        WEIGHT_BOLD, WEIGHT_LIGHT, WEIGHT_MEDIUM, WEIGHT_NORMAL, WEIGHT_THIN, WIDTH_CONDENSED,
        WIDTH_EXPANDED, WIDTH_NORMAL,
    };

    /// Minimal pure-Rust XML tokenizer used exclusively by unit tests to drive
    /// `AndroidXmlParserState` (mirrors Expat's start/end/chars callbacks, including chunked text).
    fn feed_xml(xml: &str, state: &mut AndroidXmlParserState<'_>) {
        let bytes = xml.as_bytes();
        let n = bytes.len();
        let mut i = 0usize;

        while i < n {
            if bytes[i] == b'<' {
                // Comment <!-- ... -->
                if xml[i..].starts_with("<!--") {
                    if let Some(end) = xml[i + 4..].find("-->") {
                        i += 4 + end + 3;
                        continue;
                    } else {
                        break;
                    }
                }
                // Processing instruction <? ... ?> or <! ... >
                if i + 1 < n && (bytes[i + 1] == b'?' || bytes[i + 1] == b'!') {
                    if let Some(end) = xml[i + 2..].find('>') {
                        i += 2 + end + 1;
                        continue;
                    } else {
                        break;
                    }
                }
                // Closing tag </name>
                if i + 1 < n && bytes[i + 1] == b'/' {
                    if let Some(end) = xml[i + 2..].find('>') {
                        let tag = xml[i + 2..i + 2 + end].trim();
                        state.end_element(tag);
                        i += 2 + end + 1;
                        continue;
                    } else {
                        break;
                    }
                }
                // Opening or self-closing tag
                let Some(end_rel) = xml[i + 1..].find('>') else {
                    break;
                };
                let inside = &xml[i + 1..i + 1 + end_rel];
                let self_closing = inside.ends_with('/');
                let inside = if self_closing {
                    &inside[..inside.len() - 1]
                } else {
                    inside
                };

                let mut pos = 0usize;
                let ib = inside.as_bytes();
                while pos < ib.len() && ib[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                let tag_start = pos;
                while pos < ib.len() && !ib[pos].is_ascii_whitespace() {
                    pos += 1;
                }
                let tag = &inside[tag_start..pos];

                let mut attrs: Vec<(&str, &str)> = Vec::new();
                while pos < ib.len() {
                    while pos < ib.len() && ib[pos].is_ascii_whitespace() {
                        pos += 1;
                    }
                    if pos >= ib.len() {
                        break;
                    }
                    let k_start = pos;
                    while pos < ib.len() && ib[pos] != b'=' && !ib[pos].is_ascii_whitespace() {
                        pos += 1;
                    }
                    let key = &inside[k_start..pos];
                    while pos < ib.len() && (ib[pos].is_ascii_whitespace() || ib[pos] == b'=') {
                        pos += 1;
                    }
                    if pos >= ib.len() {
                        break;
                    }
                    let quote = ib[pos];
                    if quote == b'"' || quote == b'\'' {
                        pos += 1;
                        let v_start = pos;
                        while pos < ib.len() && ib[pos] != quote {
                            pos += 1;
                        }
                        let val = &inside[v_start..pos];
                        if pos < ib.len() {
                            pos += 1;
                        }
                        attrs.push((key, val));
                    } else {
                        let v_start = pos;
                        while pos < ib.len() && !ib[pos].is_ascii_whitespace() {
                            pos += 1;
                        }
                        attrs.push((key, &inside[v_start..pos]));
                    }
                }

                state.start_element(tag, &attrs);
                if self_closing {
                    state.end_element(tag);
                }
                i += 1 + end_rel + 1;
            } else {
                let start = i;
                while i < n && bytes[i] != b'<' {
                    i += 1;
                }
                // Feed in tiny 5-byte chunks (mirroring Skia debug build slicing test!).
                let text = &xml[start..i];
                let mut off = 0usize;
                while off < text.len() {
                    let mut end = (off + 5).min(text.len());
                    while end < text.len() && !text.is_char_boundary(end) {
                        end += 1;
                    }
                    state.characters(&text[off..end]);
                    off = end;
                }
            }
        }
    }

    fn parse_xml_str(xml: &str, base_path: &str, is_fallback: bool) -> (i32, Vec<FontFamily>) {
        let mut families = Vec::new();
        let mut state = AndroidXmlParserState::new(&mut families, base_path, is_fallback);
        feed_xml(xml, &mut state);
        let ver = state.version();
        (ver, families)
    }

    fn parse_xml_file(
        filename: &str,
        base_path: &str,
        is_fallback: bool,
        families: &mut Vec<FontFamily>,
    ) -> i32 {
        let Ok(contents) = fs::read_to_string(filename) else {
            return -1;
        };
        let mut state = AndroidXmlParserState::new(families, base_path, is_fallback);
        feed_xml(&contents, &mut state);
        state.version()
    }

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "skia_rs_fontmgr_test_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    // ------------------------------------------------------------------------
    // Number / fixed-point / string tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_parse_non_negative_integer() {
        assert_eq!(parse_non_negative_integer_i32("0"), Some(0));
        assert_eq!(parse_non_negative_integer_i32("400"), Some(400));
        assert_eq!(parse_non_negative_integer_i32("2147483647"), Some(i32::MAX));
        assert_eq!(parse_non_negative_integer_i32("2147483648"), None);
        assert_eq!(parse_non_negative_integer_i32(""), None);
        assert_eq!(parse_non_negative_integer_i32("-1"), None);
        assert_eq!(parse_non_negative_integer_i32("12a"), None);
        assert_eq!(parse_non_negative_integer_i32(" 12"), None);
    }

    #[test]
    fn test_parse_fixed_matches_skia() {
        // Mirrors FontMgrAndroidParserTest.cpp::test_parse_fixed
        assert_eq!(parse_fixed::<16>("0"), Some(0));
        assert_eq!(parse_fixed::<16>("1.0"), Some(1 << 16));
        assert_eq!(parse_fixed::<16>("-1.0"), Some(-(1 << 16)));
        assert_eq!(parse_fixed::<16>("0.5"), Some(1 << 15));
        assert_eq!(parse_fixed::<16>(".5"), Some(1 << 15));
        assert_eq!(parse_fixed::<16>("-.5"), Some(-(1 << 15)));
        assert_eq!(parse_fixed::<16>("32767"), Some(32767 << 16));
        assert_eq!(parse_fixed::<16>("-32767"), Some(-(32767 << 16)));

        assert_eq!(parse_fixed::<27>("-17.1"), None);
        assert_eq!(parse_fixed::<16>("32768"), None);
        assert_eq!(parse_fixed::<16>(""), None);
        assert_eq!(parse_fixed::<16>("-"), None);
        assert_eq!(parse_fixed::<16>("."), None);
        assert_eq!(parse_fixed::<16>("123."), None);
        assert_eq!(parse_fixed::<16>("a"), None);
        assert_eq!(parse_fixed::<16>(".123a"), None);

        // Verify scalar conversion accuracy on typical axis values
        let f = parse_fixed::<16>("0.65").unwrap();
        let s = fixed_to_scalar(f);
        assert!((s - 0.65).abs() <= 1.0 / 65536.0);
    }

    #[test]
    fn test_parse_fixed_sweep_precision() {
        let eps = 1.0 / 65536.0;
        let mut f = -1.1_f64;
        while f < 1.1 {
            let s = format!("{f:.12}");
            let fix = parse_fixed::<16>(&s).expect("within range");
            let decoded = (fix as f64) * eps;
            assert!((f - decoded).abs() <= eps, "f={f}, decoded={decoded}");
            f += 0.013;
        }
    }

    #[test]
    fn test_trim_and_ascii_lc() {
        assert_eq!(trim_xml_whitespace(" \t\r\nRoboto.ttf\n\t "), "Roboto.ttf");
        assert_eq!(trim_xml_whitespace("   "), "");
        assert_eq!(ascii_to_lowercase("SaNs-SeRiF-123"), "sans-serif-123");
        assert_eq!(four_byte_tag(b'w', b'g', b'h', b't'), 0x7767_6874);
    }

    // ------------------------------------------------------------------------
    // Language (BCP-47) tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_language_parent_chain() {
        let lang = Language::new("zh-Hans-CN");
        let p1 = lang.get_parent();
        assert_eq!(p1.tag(), "zh-Hans");
        let p2 = p1.get_parent();
        assert_eq!(p2.tag(), "zh");
        let p3 = p2.get_parent();
        assert!(p3.is_empty());

        assert!(lang.matches_prefix("zh"));
        assert!(lang.matches_prefix("zh-Hans"));
        assert!(!lang.matches_prefix("ja"));
    }

    #[test]
    fn test_parse_space_separated_languages() {
        let langs = parse_space_separated_languages("  zh-Hans\tja\nko-KR  ");
        let tags: Vec<&str> = langs.iter().map(|l| l.tag()).collect();
        assert_eq!(tags, vec!["zh-Hans", "ja", "ko-KR"]);
        assert!(parse_space_separated_languages("   \n\t ").is_empty());
    }

    // ------------------------------------------------------------------------
    // CSS3 style matching tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_css3_width_priority() {
        let candidates = [
            FontStyle::new(WEIGHT_NORMAL, WIDTH_EXPANDED, SLANT_UPRIGHT),
            FontStyle::new(WEIGHT_BOLD, WIDTH_CONDENSED, SLANT_ITALIC),
            FontStyle::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_UPRIGHT),
        ];
        // Request condensed: candidate 1 wins despite wrong weight & slant because width has highest priority
        let idx = match_style_css3(
            FontStyle::new(WEIGHT_NORMAL, WIDTH_CONDENSED, SLANT_UPRIGHT),
            &candidates,
        );
        assert_eq!(idx, Some(1));

        // Request semi-condensed (<=5): prefers narrower (condensed=3) over normal(5)
        let idx2 = match_style_css3(
            FontStyle::new(WEIGHT_NORMAL, 4, SLANT_UPRIGHT),
            &[
                FontStyle::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_UPRIGHT),
                FontStyle::new(WEIGHT_NORMAL, WIDTH_CONDENSED, SLANT_UPRIGHT),
            ],
        );
        assert_eq!(idx2, Some(1));
    }

    #[test]
    fn test_css3_slant_and_weight_rules() {
        // Weight 400 prefers 500 before 300
        let idx = match_style_css3(
            FontStyle::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_UPRIGHT),
            &[
                FontStyle::new(WEIGHT_LIGHT, WIDTH_NORMAL, SLANT_UPRIGHT),
                FontStyle::new(WEIGHT_MEDIUM, WIDTH_NORMAL, SLANT_UPRIGHT),
            ],
        );
        assert_eq!(idx, Some(1));

        // Weight 500 prefers 400 before 600
        let idx = match_style_css3(
            FontStyle::new(WEIGHT_MEDIUM, WIDTH_NORMAL, SLANT_UPRIGHT),
            &[
                FontStyle::new(600, WIDTH_NORMAL, SLANT_UPRIGHT),
                FontStyle::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_UPRIGHT),
            ],
        );
        assert_eq!(idx, Some(1));

        // Weight < 400 prefers lighter before heavier
        let idx = match_style_css3(
            FontStyle::new(250, WIDTH_NORMAL, SLANT_UPRIGHT),
            &[
                FontStyle::new(WEIGHT_LIGHT, WIDTH_NORMAL, SLANT_UPRIGHT),
                FontStyle::new(WEIGHT_THIN, WIDTH_NORMAL, SLANT_UPRIGHT),
            ],
        );
        assert_eq!(idx, Some(1));

        // Weight > 500 prefers heavier before lighter
        let idx = match_style_css3(
            FontStyle::new(600, WIDTH_NORMAL, SLANT_UPRIGHT),
            &[
                FontStyle::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_UPRIGHT),
                FontStyle::new(WEIGHT_BLACK, WIDTH_NORMAL, SLANT_UPRIGHT),
            ],
        );
        assert_eq!(idx, Some(1));

        // Italic prefers Oblique over Upright
        let idx = match_style_css3(
            FontStyle::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_ITALIC),
            &[
                FontStyle::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_UPRIGHT),
                FontStyle::new(WEIGHT_NORMAL, WIDTH_NORMAL, SLANT_OBLIQUE),
            ],
        );
        assert_eq!(idx, Some(1));

        // Empty list returns None
        assert_eq!(match_style_css3(FontStyle::normal(), &[]), None);
    }

    // ------------------------------------------------------------------------
    // Android XML parser tests (LMP, JB, alias, family-list, fonts-modification, fallbackFor)
    // ------------------------------------------------------------------------

    #[test]
    fn test_lmp_parser_axes_aliases_fallback_for() {
        let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<familyset version="21">
    <family name="Sans-Serif">
        <font weight="400" style="normal">
            <axis tag="wght" stylevalue="1.0"/>
            <axis tag="wght" stylevalue="2.0"/>
            <axis tag="bad" stylevalue="1.0"/>
            Distortable.ttf
        </font>
        <font weight="700" style="italic">
            <axis tag="wght" stylevalue="1.6"/>
            Distortable-BoldItalic.ttf
        </font>
    </family>
    <alias name="Arial" to="SANS-SERIF" />
    <alias name="sans-serif-bold" to="sans-serif" weight="700" />
    <family lang="ja zh-Hans" variant="elegant">
        <font weight="400" style="normal" index="0">test.ttc</font>
        <font weight="700" style="normal" index="1" fallbackFor="sans-serif">test.ttc</font>
    </family>
    <unknown-tag><nested>ignored</nested></unknown-tag>
</familyset>"#;

        let (ver, families) = parse_xml_str(xml, "/fonts/", false);
        assert_eq!(ver, 21);
        assert_eq!(families.len(), 3);

        // Family 0: sans-serif + alias "arial"
        assert_eq!(families[0].names, vec!["sans-serif", "arial"]);
        assert!(!families[0].is_fallback_font);
        assert_eq!(families[0].fonts.len(), 2);
        assert_eq!(families[0].fonts[0].file_name, "Distortable.ttf");
        assert_eq!(families[0].fonts[0].weight, 400);
        assert_eq!(families[0].fonts[0].style, FontFileStyle::Normal);
        // Duplicate 'wght' and invalid 'bad' axis both rejected -> exactly 1 axis
        assert_eq!(families[0].fonts[0].variation_design_position.len(), 1);
        assert_eq!(
            families[0].fonts[0].variation_design_position[0].axis,
            four_byte_tag(b'w', b'g', b'h', b't')
        );
        assert!((families[0].fonts[0].variation_design_position[0].value - 1.0).abs() < 1e-5);

        // Family 1: weighted alias "sans-serif-bold"
        assert_eq!(families[1].names, vec!["sans-serif-bold"]);
        assert_eq!(families[1].fonts.len(), 1);
        assert_eq!(families[1].fonts[0].weight, 700);
        assert_eq!(families[1].fonts[0].style, FontFileStyle::Italic);

        // Family 2: unnamed fallback with fallbackFor sub-family
        assert!(families[2].is_fallback_font);
        assert_eq!(families[2].variant, FONT_VARIANT_ELEGANT);
        assert_eq!(families[2].languages.len(), 2);
        assert_eq!(families[2].languages[0].tag(), "ja");
        assert_eq!(families[2].languages[1].tag(), "zh-Hans");
        assert_eq!(families[2].fonts.len(), 1);
        assert_eq!(families[2].fonts[0].index, 0);
        assert_eq!(families[2].fallback_families.len(), 1);
        assert_eq!(families[2].fallback_families[0].0, "sans-serif");
        let fb = &families[2].fallback_families[0].1;
        assert_eq!(fb.fallback_for, "sans-serif");
        assert_eq!(fb.variant, FONT_VARIANT_ELEGANT);
        assert_eq!(fb.languages.len(), 2);
        assert_eq!(fb.fonts.len(), 1);
        assert_eq!(fb.fonts[0].weight, 700);
        assert_eq!(fb.fonts[0].index, 1);
    }

    #[test]
    fn test_lmp_family_list_and_fonts_modification() {
        let fl_xml = r#"<familyset version="21">
            <family-list name="LiSt-FaMiLy">
                <family><font weight="400" style="normal">ListFont.ttf</font></family>
                <family><font weight="700" style="italic">ListFontFallback.ttf</font></family>
            </family-list>
        </familyset>"#;
        let (_, fams) = parse_xml_str(fl_xml, "/p/", false);
        assert_eq!(fams.len(), 2);
        assert_eq!(fams[0].names, vec!["list-family"]);
        assert_eq!(fams[0].fonts[0].file_name, "ListFont.ttf");
        assert!(!fams[0].is_fallback_font);
        assert_eq!(fams[1].names, vec!["list-family"]);
        assert_eq!(fams[1].fonts[0].file_name, "ListFontFallback.ttf");
        assert!(!fams[1].is_fallback_font);

        let mod_xml = r#"<fonts-modification version="21">
            <family name="mod-family"><font weight="400" style="normal">ModFont.ttf</font></family>
        </fonts-modification>"#;
        let (ver, mod_fams) = parse_xml_str(mod_xml, "/p/", false);
        assert_eq!(ver, 21);
        assert_eq!(mod_fams.len(), 1);
        assert_eq!(mod_fams[0].names, vec!["mod-family"]);
        assert_eq!(mod_fams[0].fonts[0].file_name, "ModFont.ttf");
    }

    #[test]
    fn test_jb_legacy_parser_and_vendor_order() {
        let jb_xml = r#"<familyset>
            <family order="2">
                <nameset><name>Droid Sans</name><name>Sans-Serif</name></nameset>
                <fileset>
                    <file variant="compact" lang="ja" index="1">DroidSansJapanese.ttc</file>
                </fileset>
            </family>
        </familyset>"#;
        let (ver, fams) = parse_xml_str(jb_xml, "/system/fonts/", true);
        assert_eq!(ver, 0);
        assert_eq!(fams.len(), 1);
        assert_eq!(fams[0].order, 2);
        assert!(fams[0].is_fallback_font);
        assert_eq!(fams[0].names, vec!["droid sans", "sans-serif"]);
        assert_eq!(fams[0].variant, FONT_VARIANT_COMPACT);
        assert_eq!(fams[0].languages.len(), 1);
        assert_eq!(fams[0].languages[0].tag(), "ja");
        assert_eq!(fams[0].fonts[0].file_name, "DroidSansJapanese.ttc");
        assert_eq!(fams[0].fonts[0].index, 1);

        // Test vendor fallback mixin ordering
        let mk = |name: &str, order: i32| {
            let mut f = FontFamily::new("/", true);
            f.names.push(name.to_string());
            f.order = order;
            f
        };
        let mut fallback = vec![mk("sys0", -1), mk("sys1", -1), mk("sys2", -1)];
        let vendor = vec![
            mk("v_end", -1),
            mk("v_at_1", 1),
            mk("v_after_1", -1),
            mk("v_at_0", 0),
        ];
        mixin_vendor_fallback_families(&mut fallback, vendor);
        let names: Vec<&str> = fallback.iter().map(|f| f.names[0].as_str()).collect();
        assert_eq!(
            names,
            vec!["v_at_0", "sys0", "v_at_1", "v_after_1", "sys1", "sys2", "v_end"]
        );
    }

    #[test]
    fn test_parse_real_skia_android_resources() {
        let res_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../resources/android_fonts");
        if !res_root.exists() {
            return;
        }

        // pre_v17: 14 total, 10 fallbacks
        let mut pre_v17 = Vec::new();
        get_custom_font_families_with(
            &mut pre_v17,
            "/custom/font/path/",
            Some(res_root.join("pre_v17/system_fonts.xml").to_str().unwrap()),
            Some(res_root.join("pre_v17/fallback_fonts.xml").to_str().unwrap()),
            None,
            &mut parse_xml_file,
        );
        assert_eq!(pre_v17.len(), 14);
        assert_eq!(pre_v17.iter().filter(|f| f.is_fallback_font).count(), 10);
        assert_eq!(pre_v17[0].names.len(), 5);
        assert_eq!(pre_v17[0].names[0], "sans-serif");
        assert_eq!(pre_v17[0].fonts[0].file_name, "Roboto-Regular.ttf");

        // v17: 56 total, 46 fallbacks
        let mut v17 = Vec::new();
        get_custom_font_families_with(
            &mut v17,
            "/custom/font/path/",
            Some(res_root.join("v17/system_fonts.xml").to_str().unwrap()),
            Some(res_root.join("v17/fallback_fonts.xml").to_str().unwrap()),
            Some(res_root.join("v17").to_str().unwrap()),
            &mut parse_xml_file,
        );
        assert_eq!(v17.len(), 56);
        assert_eq!(v17.iter().filter(|f| f.is_fallback_font).count(), 46);
        assert_eq!(v17[0].names[0], "sans-serif");
        assert_eq!(v17[0].fonts[0].file_name, "Roboto-Regular.ttf");

        // v22: 54 total, 42 fallbacks
        let mut v22 = Vec::new();
        get_custom_font_families_with(
            &mut v22,
            "/custom/font/path/",
            Some(res_root.join("v22/fonts.xml").to_str().unwrap()),
            None,
            None,
            &mut parse_xml_file,
        );
        assert_eq!(v22.len(), 54);
        assert_eq!(v22.iter().filter(|f| f.is_fallback_font).count(), 42);
        assert_eq!(v22[0].names[0], "sans-serif");
        assert_eq!(v22[0].fonts[0].file_name, "Roboto-Thin.ttf");
    }

    #[test]
    fn test_system_font_orchestration() {
        assert_eq!(system_base_path(Some("/system")), "/system/fonts/");
        assert_eq!(system_base_path(None), "/fonts/");

        // Modern v21 path loads fonts.xml + product customization, skips legacy fallbacks
        let mut calls = Vec::new();
        let mut fams = Vec::new();
        get_system_font_families_with(&mut fams, Some("/system"), &mut |path, base, is_fb, out| {
            calls.push((path.to_string(), base.to_string(), is_fb));
            if path == LMP_SYSTEM_FONTS_FILE {
                out.push(FontFamily::new(base, false));
                21
            } else {
                -1
            }
        });
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, LMP_SYSTEM_FONTS_FILE);
        assert_eq!(calls[1].0, PRODUCT_CUSTOMIZATION_FILE);

        // Legacy fallback path tries fonts.xml -> system_fonts.xml -> fallback + vendor
        let mut legacy_calls = Vec::new();
        let mut legacy_fams = Vec::new();
        get_system_font_families_with(&mut legacy_fams, Some("/system"), &mut |path, _, _, _| {
            legacy_calls.push(path.to_string());
            if path == OLD_SYSTEM_FONTS_FILE {
                17
            } else {
                -1
            }
        });
        assert!(legacy_calls.contains(&LMP_SYSTEM_FONTS_FILE.to_string()));
        assert!(legacy_calls.contains(&OLD_SYSTEM_FONTS_FILE.to_string()));
        assert!(legacy_calls.contains(&FALLBACK_FONTS_FILE.to_string()));
        assert!(legacy_calls.contains(&VENDOR_FONTS_FILE.to_string()));
    }

    // ------------------------------------------------------------------------
    // Custom FontMgr + directory scanning tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_custom_catalog_and_defaults() {
        assert_eq!(pack_face_instance_index(2, 3), (3 << 16) + 2);

        let mut cat = CustomFontCatalog::new();
        let f_custom = cat.find_or_create_family("MyFont");
        cat.append_style(f_custom, FontStyle::normal());
        let f_arial = cat.find_or_create_family("Arial");
        cat.append_style(f_arial, FontStyle::normal());
        cat.append_style(f_arial, FontStyle::bold());
        // Duplicate lookup returns same index
        assert_eq!(cat.find_or_create_family("Arial"), f_arial);
        cat.finalize_default_family();

        assert_eq!(cat.count_families(), 2);
        assert_eq!(cat.default_family(), Some(f_arial));
        assert_eq!(cat.match_family(Some("Arial")), Some(f_arial));
        // Case-sensitive exact match like SkFontMgr_Custom
        assert_eq!(cat.match_family(Some("arial")), None);
        assert_eq!(
            cat.legacy_match_family_style(Some("Unknown"), FontStyle::bold()),
            Some((f_arial, 1))
        );

        // Empty-name family matches None (nullptr)
        let names = ["", "Other"];
        let counts = [1usize, 1usize];
        assert_eq!(find_custom_family_index(&names, None), Some(0));
        assert_eq!(pick_custom_default_family(&names, &counts), Some(0));
    }

    #[test]
    fn test_directory_scanning_and_locale_fallback_dir() {
        let root = make_temp_dir("dirscan");
        let sub = root.join("sub");
        let hidden = root.join(".hidden");
        fs::create_dir_all(&sub).unwrap();
        fs::create_dir_all(&hidden).unwrap();

        fs::write(root.join("a.ttf"), b"").unwrap();
        fs::write(root.join("b.otf"), b"").unwrap();
        fs::write(root.join("c.txt"), b"").unwrap();
        fs::write(sub.join("d.ttc"), b"").unwrap();
        fs::write(sub.join("e.pfb"), b"").unwrap();
        fs::write(hidden.join("secret.ttf"), b"").unwrap();

        let scanned = scan_directory_fonts(&root);
        let names: Vec<String> = scanned
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        // Exact suffix pass order: .ttf, .ttc, .otf, .pfb; skips .hidden and .txt
        assert_eq!(names, vec!["a.ttf", "d.ttc", "b.otf", "e.pfb"]);

        // Test legacy locale fallback file scanning
        fs::write(root.join("fallback_fonts-ja.xml"), b"").unwrap();
        fs::write(root.join("fallback_fonts-zh-Hans.xml"), b"").unwrap();
        fs::write(root.join("fallback_fonts-x.xml"), b"").unwrap(); // too short (< 2)
        fs::write(root.join("other.xml"), b"").unwrap();

        let mut locale_files = collect_locale_fallback_files(&root);
        locale_files.sort_by(|a, b| a.0.cmp(&b.0));
        let locales: Vec<&str> = locale_files.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(locales, vec!["ja", "zh-Hans"]);

        let _ = fs::remove_dir_all(&root);
    }

    // ------------------------------------------------------------------------
    // Android FontMgr indexing & 5-tier fallback character matching tests
    // ------------------------------------------------------------------------

    #[test]
    fn test_android_style_variant_and_use_order() {
        assert_eq!(
            resolve_android_face_style(FontStyle::normal(), 700, FontFileStyle::Italic),
            FontStyle::bold_italic()
        );
        assert_eq!(
            resolve_android_face_style(FontStyle::bold_italic(), 0, FontFileStyle::Auto),
            FontStyle::bold_italic()
        );
        assert_eq!(
            resolve_android_face_style(FontStyle::bold_italic(), 0, FontFileStyle::Normal),
            FontStyle::bold()
        );
        assert_eq!(
            resolve_android_variant(FONT_VARIANT_DEFAULT),
            FONT_VARIANT_COMPACT | FONT_VARIANT_ELEGANT
        );
        assert_eq!(
            resolve_android_variant(FONT_VARIANT_COMPACT),
            FONT_VARIANT_COMPACT
        );
        assert_eq!(format_fallback_name(10), "0a##fallback");
        assert_eq!(
            system_font_use_order(None),
            (false, true, false)
        );
        assert_eq!(
            system_font_use_order(Some(AndroidSystemFontUse::OnlyCustom)),
            (true, false, false)
        );
        assert_eq!(
            system_font_use_order(Some(AndroidSystemFontUse::PreferCustom)),
            (true, true, false)
        );
        assert_eq!(
            system_font_use_order(Some(AndroidSystemFontUse::PreferSystem)),
            (false, true, true)
        );
    }

    #[test]
    fn test_android_five_tier_character_fallback() {
        let mut idx = AndroidFontIndex::new();

        // Set 0: named "sans-serif" (face 10, normal, default variant, has 'A')
        let s0 = idx.begin_style_set("");
        idx.add_face(
            s0,
            AndroidFaceMeta {
                face_id: 10,
                style: FontStyle::normal(),
                languages: vec![],
                variant: resolve_android_variant(FONT_VARIANT_DEFAULT),
            },
        );
        idx.register_family(s0, &["sans-serif".to_string()], false, 0);

        // Set 1: generic fallback (face 20, normal, has '!')
        let s1 = idx.begin_style_set("");
        idx.add_face(
            s1,
            AndroidFaceMeta {
                face_id: 20,
                style: FontStyle::normal(),
                languages: vec![],
                variant: resolve_android_variant(FONT_VARIANT_DEFAULT),
            },
        );
        idx.register_family(s1, &[], true, 1);

        // Set 2: fallbackFor="sans-serif" (face 30, bold, has '!')
        let s2 = idx.begin_style_set("sans-serif");
        idx.add_face(
            s2,
            AndroidFaceMeta {
                face_id: 30,
                style: FontStyle::bold(),
                languages: vec![],
                variant: resolve_android_variant(FONT_VARIANT_DEFAULT),
            },
        );
        idx.register_family(s2, &[], true, 2);

        // Set 3: Japanese fallback (face 40, lang "ja", elegant)
        let s3 = idx.begin_style_set("");
        idx.add_face(
            s3,
            AndroidFaceMeta {
                face_id: 40,
                style: FontStyle::normal(),
                languages: vec![Language::new("ja")],
                variant: FONT_VARIANT_ELEGANT,
            },
        );
        idx.register_family(s3, &[], true, 3);

        // Set 4: Chinese fallback (face 50, lang "zh-Hans", compact only)
        let s4 = idx.begin_style_set("");
        idx.add_face(
            s4,
            AndroidFaceMeta {
                face_id: 50,
                style: FontStyle::normal(),
                languages: vec![Language::new("zh-Hans")],
                variant: FONT_VARIANT_COMPACT,
            },
        );
        idx.register_family(s4, &[], true, 4);

        idx.finalize_default_style_set();

        assert_eq!(idx.count_families(), 1);
        assert_eq!(idx.family_name(0), Some("sans-serif"));
        assert_eq!(idx.match_family("SANS-SERIF"), Some(s0));
        assert_eq!(idx.match_family("01##fallback"), Some(s1));
        assert_eq!(idx.default_style_set(), Some(s0));

        // Mirrors FontMgrAndroidSystemFallbackFor:
        // '!' is in both generic fallback (20) and fallbackFor="sans-serif" (30).
        // Tier 2 (fallbackFor="sans-serif") MUST beat Tier 3 (generic fallback)!
        let found = idx.match_family_style_character(
            Some("sans-serif"),
            FontStyle::normal(),
            &[],
            '!' as u32,
            |face_id, ch| ch == '!' as u32 && (face_id == 20 || face_id == 30),
        );
        assert_eq!(found, Some(30));

        // BCP-47 locale preference: bcp47[last] is highest priority; "ja-JP" falls back to "ja".
        let cjk = 0x4E00_u32;
        let found_ja = idx.match_family_style_character(
            Some("sans-serif"),
            FontStyle::normal(),
            &["zh-Hans", "ja-JP"],
            cjk,
            |face_id, ch| ch == cjk && (face_id == 40 || face_id == 50),
        );
        assert_eq!(found_ja, Some(40));

        // Compact-only face 50 is still found on the elegant=false pass when requested for zh-Hans-CN!
        let found_zh = idx.match_family_style_character(
            None,
            FontStyle::normal(),
            &["zh-Hans-CN"],
            cjk,
            |face_id, ch| ch == cjk && face_id == 50,
        );
        assert_eq!(found_zh, Some(50));
    }
}
