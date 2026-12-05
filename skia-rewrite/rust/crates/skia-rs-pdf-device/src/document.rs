//! Safe Rust port of `src/pdf/SkPDFDocument.cpp`.

use std::fmt::Write as _;

use skia_rs_pdf_core::{metadata::DateTime, types};

/// Annotation key used by `SkPDF::SetNodeId` / `SkPDFGetElemIdKey`.
pub const ELEM_ID_KEY: &str = "PDF_Node_Key";

/// Exact 15-byte PDF header: `%PDF-1.4\n%\xD3\xEB\xE9\xE1\n`.
/// `\xD3\xEB\xE9\xE1` is `"Skia"` with the high bit set.
pub const PDF_HEADER: &[u8] = b"%PDF-1.4\n%\xD3\xEB\xE9\xE1\n";

/// Exact indirect object terminator.
pub const END_INDIRECT_OBJECT: &[u8] = b"\nendobj\n";

/// Maximum children per internal `/Pages` node (`kMaxNodeSize = 8`).
pub const PAGE_TREE_MAX_NODE_SIZE: usize = 8;

/// Returns the exact 3212-byte sRGB IEC61966-2.1 ICC profile (`SkSrgbIcm`).
pub fn srgb_icm_profile() -> &'static [u8] {
    &crate::srgb_icm::SRGB_ICM_PROFILE
}

/// Validates a NUL-terminated UTF-8 payload matching `ToValidUtf8String` in `SkPDFDocument.cpp`.
/// Returns `Some(slice_without_nul)` if valid, or `None` if empty, non-NUL-terminated, or invalid UTF-8.
pub fn validate_null_terminated_utf8(bytes: &[u8]) -> Option<&[u8]> {
    if bytes.is_empty() || *bytes.last().unwrap() != 0 {
        return None;
    }
    let content = &bytes[..bytes.len() - 1];
    let mut pos = 0usize;
    while pos < content.len() {
        if types::next_utf8(content, &mut pos) < 0 {
            return None;
        }
    }
    Some(content)
}

/// Exact port of `SkPDFOffsetMap`.
#[derive(Debug, Clone)]
pub struct OffsetMap {
    offsets: Vec<i32>,
    base_offset: usize,
}

impl Default for OffsetMap {
    fn default() -> Self {
        Self::new()
    }
}

impl OffsetMap {
    pub fn new() -> Self {
        Self {
            offsets: Vec::new(),
            base_offset: usize::MAX,
        }
    }

    pub fn mark_start_of_document(&mut self, bytes_written: usize) {
        self.base_offset = bytes_written;
    }

    pub fn mark_start_of_object(&mut self, reference_number: i32, bytes_written: usize) {
        debug_assert!(reference_number > 0);
        debug_assert!(bytes_written >= self.base_offset);
        let index = (reference_number - 1) as usize;
        if index >= self.offsets.len() {
            self.offsets.resize(index + 1, 0);
        }
        self.offsets[index] = (bytes_written - self.base_offset) as i32;
    }

    pub fn object_count(&self) -> i32 {
        (self.offsets.len() + 1) as i32
    }

    pub fn offsets(&self) -> &[i32] {
        &self.offsets
    }

    pub fn emit_cross_reference_table(&self, current_bytes_written: usize, out: &mut Vec<u8>) -> i32 {
        format_cross_reference_table(&self.offsets, self.base_offset, current_bytes_written, out)
    }
}

/// Formats the PDF `xref` table from an offset slice and returns `xRefFileOffset`.
pub fn format_cross_reference_table(
    offsets: &[i32],
    base_offset: usize,
    current_bytes_written: usize,
    out: &mut Vec<u8>,
) -> i32 {
    debug_assert!(current_bytes_written >= base_offset);
    let xref_file_offset = (current_bytes_written - base_offset) as i32;
    let obj_count = offsets.len() + 1;
    let mut header = String::with_capacity(48);
    let _ = write!(&mut header, "xref\n0 {}\n0000000000 65535 f \n", obj_count);
    out.extend_from_slice(header.as_bytes());
    let mut line = String::with_capacity(24);
    for &offset in offsets {
        debug_assert!(offset > 0);
        line.clear();
        let _ = write!(&mut line, "{:010} 00000 n \n", offset);
        out.extend_from_slice(line.as_bytes());
    }
    xref_file_offset
}

/// Formats `<ref_num> 0 obj\n`.
pub fn format_begin_indirect_object(ref_num: i32, out: &mut Vec<u8>) {
    types::write_int(out, ref_num);
    out.extend_from_slice(b" 0 obj\n");
}

/// Formats `\nstartxref\n<xref_file_offset>\n%%EOF\n`.
pub fn format_startxref_eof(xref_file_offset: i32, out: &mut Vec<u8>) {
    out.extend_from_slice(b"\nstartxref\n");
    let mut s = String::with_capacity(16);
    let _ = write!(&mut s, "{}", xref_file_offset);
    out.extend_from_slice(s.as_bytes());
    out.extend_from_slice(b"\n%%EOF\n");
}

/// Exact port of `SkPDFDocument::nextFontSubsetTag()`.
/// Generates six uppercase letters followed by `'+'` and advances `*counter` mod `26^6`.
pub fn next_font_subset_tag(counter: &mut u32) -> [u8; 7] {
    let mut tag = *counter;
    *counter = (*counter + 1) % 308_915_776u32;
    let mut out = [0u8; 7];
    for slot in &mut out[..6] {
        *slot = b'A' + (tag % 26) as u8;
        tag /= 26;
    }
    out[6] = b'+';
    out
}

/// Exact port of metadata clamping in `SkPDF::MakeDocument`.
#[inline]
pub fn normalize_metadata_params(raster_dpi: f32, encoding_quality: i32) -> (f32, i32) {
    let dpi = if raster_dpi <= 0.0 { 72.0 } else { raster_dpi };
    let quality = if encoding_quality < 0 { 0 } else { encoding_quality };
    (dpi, quality)
}

/// Matches `SkScalarRoundToInt(x)` (`sk_float_saturate2int(floor(x + 0.5f))`).
#[inline]
fn sk_scalar_round_to_int(x: f32) -> i32 {
    const MAX_S32: f32 = 2_147_483_520.0;
    const MIN_S32: f32 = -2_147_483_648.0;
    let r = (x + 0.5f32).floor().clamp(MIN_S32, MAX_S32);
    r as i32
}

/// Computed page device size and initial page transform for `SkPDFDocument::onBeginPage`.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct PageGeometry {
    pub page_width: i32,
    pub page_height: i32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub trans_x: f32,
    pub trans_y: f32,
}

/// Computes `pageSize` and `initialTransform` for `SkPDFDocument::onBeginPage`.
pub fn compute_page_geometry(
    width: f32,
    height: f32,
    raster_scale: f32,
    inv_raster_scale: f32,
) -> PageGeometry {
    let page_width = sk_scalar_round_to_int(width * raster_scale);
    let page_height = sk_scalar_round_to_int(height * raster_scale);
    PageGeometry {
        page_width,
        page_height,
        scale_x: inv_raster_scale,
        scale_y: -inv_raster_scale,
        trans_x: 0.0,
        trans_y: inv_raster_scale * (page_height as f32),
    }
}

/// Action in a bottom-up PDF page tree emission schedule matching `generate_page_tree`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageTreeNodeDesc {
    /// A leaf page (`index` into caller's `pages` array), emitted with `/Parent parent_ref`.
    EmitLeaf {
        leaf_index: usize,
        ref_num: i32,
        parent_ref: i32,
    },
    /// An internal `/Pages` dictionary node (or root when `parent_ref == 0`).
    EmitInternal {
        ref_num: i32,
        parent_ref: i32,
        descendant_count: i32,
        kids_refs: Vec<i32>,
    },
}

/// Plans the exact bottom-up page tree construction and emission order matching
/// `generate_page_tree` in `src/pdf/SkPDFDocument.cpp`.
/// Returns `(emitted_nodes_in_exact_order, root_ref)`.
pub fn plan_page_tree(
    page_refs: &[i32],
    mut reserve_ref: impl FnMut() -> i32,
) -> (Vec<PageTreeNodeDesc>, i32) {
    assert!(!page_refs.is_empty());

    #[derive(Clone)]
    enum Pending {
        Leaf {
            leaf_index: usize,
            ref_num: i32,
        },
        Internal {
            ref_num: i32,
            descendant_count: i32,
            kids_refs: Vec<i32>,
        },
    }

    impl Pending {
        fn ref_num(&self) -> i32 {
            match *self {
                Pending::Leaf { ref_num, .. } => ref_num,
                Pending::Internal { ref_num, .. } => ref_num,
            }
        }
        fn descendant_count(&self) -> i32 {
            match *self {
                Pending::Leaf { .. } => 1,
                Pending::Internal {
                    descendant_count, ..
                } => descendant_count,
            }
        }
    }

    let mut emitted = Vec::new();
    let mut current_layer: Vec<Pending> = page_refs
        .iter()
        .enumerate()
        .map(|(i, &r)| Pending::Leaf {
            leaf_index: i,
            ref_num: r,
        })
        .collect();

    loop {
        let n = current_layer.len();
        let result_len = (n - 1) / PAGE_TREE_MAX_NODE_SIZE + 1;
        let mut next_layer = Vec::with_capacity(result_len);
        let mut index = 0usize;

        for _ in 0..result_len {
            if n != 1 && index + 1 == n {
                next_layer.push(current_layer[index].clone());
                index += 1;
                continue;
            }
            let parent = reserve_ref();
            let mut kids_refs = Vec::with_capacity(PAGE_TREE_MAX_NODE_SIZE);
            let mut descendant_count = 0i32;
            for _ in 0..PAGE_TREE_MAX_NODE_SIZE {
                if index >= n {
                    break;
                }
                let node = &current_layer[index];
                index += 1;
                let node_ref = node.ref_num();
                descendant_count += node.descendant_count();
                match node {
                    Pending::Leaf { leaf_index, .. } => {
                        emitted.push(PageTreeNodeDesc::EmitLeaf {
                            leaf_index: *leaf_index,
                            ref_num: node_ref,
                            parent_ref: parent,
                        });
                    }
                    Pending::Internal {
                        descendant_count: dc,
                        kids_refs: kr,
                        ..
                    } => {
                        emitted.push(PageTreeNodeDesc::EmitInternal {
                            ref_num: node_ref,
                            parent_ref: parent,
                            descendant_count: *dc,
                            kids_refs: kr.clone(),
                        });
                    }
                }
                kids_refs.push(node_ref);
            }
            next_layer.push(Pending::Internal {
                ref_num: parent,
                descendant_count,
                kids_refs,
            });
        }

        current_layer = next_layer;
        if current_layer.len() <= 1 {
            break;
        }
    }

    let root = &current_layer[0];
    let root_ref = root.ref_num();
    match root {
        Pending::Internal {
            ref_num,
            descendant_count,
            kids_refs,
        } => {
            emitted.push(PageTreeNodeDesc::EmitInternal {
                ref_num: *ref_num,
                parent_ref: 0,
                descendant_count: *descendant_count,
                kids_refs: kids_refs.clone(),
            });
        }
        Pending::Leaf { .. } => unreachable!("root is always an internal Pages node"),
    }
    (emitted, root_ref)
}

/// Formats `DateTime` as ISO-8601 (`YYYY-MM-DDTHH:mm:SS+HH:mm`).
pub fn format_iso8601(dt: DateTime) -> String {
    dt.to_iso8601()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_header_and_srgb_profile() {
        assert_eq!(PDF_HEADER.len(), 15);
        assert_eq!(PDF_HEADER[10] & 0x7F, b'S');
        assert_eq!(PDF_HEADER[11] & 0x7F, b'k');
        assert_eq!(PDF_HEADER[12] & 0x7F, b'i');
        assert_eq!(PDF_HEADER[13] & 0x7F, b'a');
        assert_eq!(srgb_icm_profile().len(), 3212);
    }

    #[test]
    fn test_offset_map_and_xref_formatting() {
        let mut map = OffsetMap::new();
        map.mark_start_of_document(100);
        map.mark_start_of_object(1, 115);
        map.mark_start_of_object(3, 350);
        map.mark_start_of_object(2, 200);
        assert_eq!(map.object_count(), 4);

        let mut out = Vec::new();
        let xref_offset = map.emit_cross_reference_table(500, &mut out);
        assert_eq!(xref_offset, 400);
        format_startxref_eof(xref_offset, &mut out);

        assert_eq!(
            String::from_utf8(out).unwrap(),
            "xref\n0 4\n\
0000000000 65535 f \n\
0000000015 00000 n \n\
0000000100 00000 n \n\
0000000250 00000 n \n\
\nstartxref\n400\n%%EOF\n"
        );
    }

    #[test]
    fn test_font_subset_tags() {
        let mut counter = 0u32;
        assert_eq!(&next_font_subset_tag(&mut counter), b"AAAAAA+");
        assert_eq!(&next_font_subset_tag(&mut counter), b"BAAAAA+");
        let mut c2 = 26u32;
        assert_eq!(&next_font_subset_tag(&mut c2), b"ABAAAA+");
    }

    #[test]
    fn test_validate_null_terminated_utf8() {
        assert_eq!(validate_null_terminated_utf8(b""), None);
        assert_eq!(validate_null_terminated_utf8(b"abc"), None);
        assert_eq!(validate_null_terminated_utf8(b"\xFF\0"), None);
        assert_eq!(validate_null_terminated_utf8(b"hello\0"), Some(&b"hello"[..]));
        assert_eq!(validate_null_terminated_utf8(b"\0"), Some(&b""[..]));
    }

    #[test]
    fn test_page_tree_single_and_multi_layer() {
        // 1 page
        let mut next = 10;
        let (nodes, root) = plan_page_tree(&[2], || {
            let r = next;
            next += 1;
            r
        });
        assert_eq!(root, 10);
        assert_eq!(nodes.len(), 2);
        assert_eq!(
            nodes[0],
            PageTreeNodeDesc::EmitLeaf {
                leaf_index: 0,
                ref_num: 2,
                parent_ref: 10
            }
        );
        assert_eq!(
            nodes[1],
            PageTreeNodeDesc::EmitInternal {
                ref_num: 10,
                parent_ref: 0,
                descendant_count: 1,
                kids_refs: vec![2],
            }
        );

        // 9 pages -> first 8 under node 100, 9th carried up directly to root 101!
        let mut next2 = 100;
        let page_refs: Vec<i32> = (1..=9).collect();
        let (nodes9, root9) = plan_page_tree(&page_refs, || {
            let r = next2;
            next2 += 1;
            r
        });
        assert_eq!(root9, 101);
        // 8 leaves + 1 internal (100) + 1 carried leaf (9) + 1 root (101) = 11 emissions
        assert_eq!(nodes9.len(), 11);
        assert_eq!(
            nodes9[10],
            PageTreeNodeDesc::EmitInternal {
                ref_num: 101,
                parent_ref: 0,
                descendant_count: 9,
                kids_refs: vec![100, 9],
            }
        );
    }

    #[test]
    fn test_iso8601_and_page_geometry() {
        let dt = DateTime {
            time_zone_minutes: -300,
            year: 2026,
            month: 12,
            day_of_week: 6,
            day: 5,
            hour: 10,
            minute: 30,
            second: 45,
        };
        assert_eq!(format_iso8601(dt), "2026-12-05T10:30:45-05:00");

        let g = compute_page_geometry(612.0, 792.0, 1.0, 1.0);
        assert_eq!(g.page_width, 612);
        assert_eq!(g.page_height, 792);
        assert_eq!(g.scale_x, 1.0);
        assert_eq!(g.scale_y, -1.0);
        assert_eq!(g.trans_y, 792.0);
    }
}
