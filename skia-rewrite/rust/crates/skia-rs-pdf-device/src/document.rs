//! Safe Rust port of `src/pdf/SkPDFDocument.cpp`.

use skia_rs_pdf_core::{
    fxhash::FxHashMap,
    metadata::DateTime,
    types::{self, ByteSink},
};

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
    out.extend_from_slice(b"xref\n0 ");
    types::write_usize(out, obj_count);
    out.extend_from_slice(b"\n0000000000 65535 f \n");
    let mut line = *b"0000000000 00000 n \n";
    for &offset in offsets {
        debug_assert!(offset > 0);
        let mut n = offset as u32;
        for slot in line[..10].iter_mut().rev() {
            *slot = b'0' + (n % 10) as u8;
            n /= 10;
        }
        out.extend_from_slice(&line);
    }
    xref_file_offset
}

/// Formats `<ref_num> 0 obj\n` into any `ByteSink`.
#[inline]
pub fn format_begin_indirect_object_into<S: ByteSink + ?Sized>(ref_num: i32, out: &mut S) {
    types::write_int_into(out, ref_num);
    out.push_slice(b" 0 obj\n");
}

/// Formats `<ref_num> 0 obj\n`.
pub fn format_begin_indirect_object(ref_num: i32, out: &mut Vec<u8>) {
    format_begin_indirect_object_into(ref_num, out);
}

/// Formats `\nstartxref\n<xref_file_offset>\n%%EOF\n`.
pub fn format_startxref_eof(xref_file_offset: i32, out: &mut Vec<u8>) {
    out.extend_from_slice(b"\nstartxref\n");
    types::write_int(out, xref_file_offset);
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

/// Stored link annotation for the current page (`SkPDFLink`).
#[derive(Debug, Clone)]
pub struct PdfLink {
    /// `1` = URL, `2` = NamedDestination.
    pub kind: i32,
    pub data: Vec<u8>,
    pub rect: [f32; 4],
    pub elem_id: i32,
}

/// Stored named destination (`SkPDFNamedDestination`).
#[derive(Debug, Clone)]
pub struct PdfNamedDest {
    pub name: Vec<u8>,
    pub x: f32,
    pub y: f32,
    pub page_ref: i32,
}

/// Rust-owned document state for `SkPDFDocument`: owns the offset map,
/// graphic state / gradient dedup caches, page list, link annotations,
/// named destinations, and PDF catalog/footer serialization.
#[derive(Default)]
pub struct PdfDocumentState {
    pub offset_map: OffsetMap,
    pub next_font_subset_tag: u32,
    pub fill_gs_map: FxHashMap<crate::graphic_state::FillGraphicState, i32>,
    pub stroke_gs_map: FxHashMap<crate::graphic_state::StrokeGraphicState, i32>,
    pub invert_function_ref: i32,
    pub no_smask_gs_ref: i32,
    pub gradient_pattern_map: FxHashMap<crate::gradient::GradientKey, i32>,
    pub pages: Vec<skia_rs_pdf_core::pdf_obj::PdfDict>,
    pub page_refs: Vec<i32>,
    pub current_page_links: Vec<PdfLink>,
    pub named_destinations: Vec<PdfNamedDest>,
}

impl PdfDocumentState {
    pub fn new() -> Self {
        Self {
            offset_map: OffsetMap::new(),
            next_font_subset_tag: 0,
            fill_gs_map: FxHashMap::default(),
            stroke_gs_map: FxHashMap::default(),
            invert_function_ref: -1,
            no_smask_gs_ref: -1,
            gradient_pattern_map: FxHashMap::default(),
            pages: Vec::new(),
            page_refs: Vec::new(),
            current_page_links: Vec::new(),
            named_destinations: Vec::new(),
        }
    }

    pub fn next_subset_tag(&mut self) -> [u8; 7] {
        next_font_subset_tag(&mut self.next_font_subset_tag)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get_graphic_state_for_paint(
        &mut self,
        style: i32,
        alpha: f32,
        stroke_width: f32,
        stroke_miter: f32,
        stroke_cap: u8,
        stroke_join: u8,
        blend_mode: i32,
        emit_raw_new: &mut dyn FnMut(&[u8]) -> i32,
    ) -> i32 {
        use crate::graphic_state::{
            build_graphic_state_spec, serialize_fill_gs_dict, serialize_stroke_gs_dict,
            FillGraphicState, GraphicStateSpec, StrokeGraphicState,
        };
        match build_graphic_state_spec(
            style,
            alpha,
            stroke_width,
            stroke_miter,
            stroke_cap,
            stroke_join,
            blend_mode,
        ) {
            GraphicStateSpec::Fill {
                alpha,
                blend_mode,
                blend_mode_name,
            } => {
                let key = FillGraphicState { alpha, blend_mode };
                if let Some(&r) = self.fill_gs_map.get(&key) {
                    return r;
                }
                let dict = serialize_fill_gs_dict(alpha, blend_mode_name);
                let r = emit_raw_new(&dict);
                self.fill_gs_map.insert(key, r);
                r
            }
            GraphicStateSpec::Stroke {
                alpha,
                line_cap,
                line_join,
                line_width,
                miter_limit,
                stroke_adjust,
                blend_mode,
                blend_mode_name,
            } => {
                let key = StrokeGraphicState {
                    stroke_width: line_width,
                    stroke_miter: miter_limit,
                    alpha,
                    stroke_cap,
                    stroke_join,
                    blend_mode,
                };
                if let Some(&r) = self.stroke_gs_map.get(&key) {
                    return r;
                }
                let dict = serialize_stroke_gs_dict(
                    alpha,
                    line_cap,
                    line_join,
                    line_width,
                    miter_limit,
                    stroke_adjust,
                    blend_mode_name,
                );
                let r = emit_raw_new(&dict);
                self.stroke_gs_map.insert(key, r);
                r
            }
        }
    }

    pub fn get_smask_graphic_state(
        &mut self,
        smask_ref: i32,
        invert: bool,
        smask_mode: i32,
        emit_raw_new: &mut dyn FnMut(&[u8]) -> i32,
        emit_stream: &mut dyn FnMut(&[u8], &[u8], bool) -> i32,
    ) -> i32 {
        use crate::graphic_state::{
            serialize_invert_function_dict, serialize_smask_gs_dict, PS_INVERT_FUNCTION,
        };
        let tr_ref = if invert {
            if self.invert_function_ref < 0 {
                let inv_dict = serialize_invert_function_dict();
                self.invert_function_ref = emit_stream(&inv_dict, PS_INVERT_FUNCTION, true);
            }
            Some(self.invert_function_ref)
        } else {
            None
        };
        let dict = serialize_smask_gs_dict(smask_ref, tr_ref, smask_mode);
        emit_raw_new(&dict)
    }

    pub fn get_no_smask_graphic_state(
        &mut self,
        emit_raw_new: &mut dyn FnMut(&[u8]) -> i32,
    ) -> i32 {
        if self.no_smask_gs_ref < 0 {
            let dict = crate::graphic_state::serialize_no_smask_gs_dict();
            self.no_smask_gs_ref = emit_raw_new(&dict);
        }
        self.no_smask_gs_ref
    }

    #[allow(clippy::too_many_arguments)]
    pub fn make_gradient_shader(
        &mut self,
        grad_type: crate::gradient::GradientType,
        colors: &[[f32; 4]],
        offsets: &[f32],
        points: [[f32; 2]; 2],
        radii: [f32; 2],
        tile_mode: i32,
        premul_interp: bool,
        canvas_transform: [f32; 9],
        shader_transform: [f32; 9],
        bbox: [i32; 4],
        is_shader_opaque: bool,
        rasterize_alpha_for_printing: bool,
        emit_raw_new: &mut dyn FnMut(&[u8]) -> i32,
        emit_stream: &mut dyn FnMut(&[u8], &[u8], bool) -> i32,
    ) -> i32 {
        struct DocGradEmitter<'a> {
            emit_raw_new: &'a mut dyn FnMut(&[u8]) -> i32,
            emit_stream: &'a mut dyn FnMut(&[u8], &[u8], bool) -> i32,
        }
        impl<'a> crate::gradient::GradientEmitter for DocGradEmitter<'a> {
            fn emit_raw_object(&mut self, bytes: &[u8]) -> i32 {
                (self.emit_raw_new)(bytes)
            }
            fn emit_stream(&mut self, dict_bytes: &[u8], payload: &[u8], compress: bool) -> i32 {
                (self.emit_stream)(dict_bytes, payload, compress)
            }
            fn emit_smask_gs(&mut self, smask_ref: i32, invert: bool, smask_mode: i32) -> i32 {
                debug_assert!(!invert);
                let dict =
                    crate::graphic_state::serialize_smask_gs_dict(smask_ref, None, smask_mode);
                (self.emit_raw_new)(&dict)
            }
        }
        let mut emitter = DocGradEmitter {
            emit_raw_new,
            emit_stream,
        };
        crate::gradient::make_gradient_shader_cached(
            &mut self.gradient_pattern_map,
            grad_type,
            colors,
            offsets,
            points,
            radii,
            tile_mode,
            premul_interp,
            canvas_transform,
            shader_transform,
            bbox,
            is_shader_opaque,
            rasterize_alpha_for_printing,
            &mut emitter,
        )
    }

    pub fn add_named_destination(&mut self, name: &[u8], x: f32, y: f32, page_ref: i32) {
        self.named_destinations.push(PdfNamedDest {
            name: name.to_vec(),
            x,
            y,
            page_ref,
        });
    }

    pub fn add_page_link(&mut self, kind: i32, data: &[u8], rect: [f32; 4], elem_id: i32) {
        self.current_page_links.push(PdfLink {
            kind,
            data: data.to_vec(),
            rect,
            elem_id,
        });
    }

    #[allow(clippy::too_many_arguments)]
    pub fn end_page(
        &mut self,
        media_w: f32,
        media_h: f32,
        resource_dict_raw: Vec<u8>,
        page_content: &[u8],
        struct_parents_key: i32,
        create_struct_parent_key: &mut dyn FnMut(i32, i32) -> i32,
        reserve_ref: &mut dyn FnMut() -> i32,
        emit_raw: &mut dyn FnMut(i32, &[u8]),
        emit_stream: &mut dyn FnMut(&[u8], &[u8], bool) -> i32,
    ) {
        use skia_rs_pdf_core::pdf_obj::{rect_array, PdfArray, PdfDict};
        let mut page = PdfDict::with_type("Page");
        page.insert_raw("Resources", resource_dict_raw);
        page.insert_array("MediaBox", rect_array(0.0, 0.0, media_w, media_h));

        if !self.current_page_links.is_empty() {
            let mut annots = PdfArray::with_capacity(self.current_page_links.len());
            let links = std::mem::take(&mut self.current_page_links);
            for link in links {
                let mut annot = PdfDict::with_type("Annot");
                annot.insert_name("Subtype", "Link");
                annot.insert_int("F", 4);
                let mut border = PdfArray::with_capacity(3);
                border.push_int(0);
                border.push_int(0);
                border.push_int(0);
                annot.insert_array("Border", border);
                annot.insert_array(
                    "Rect",
                    rect_array(link.rect[0], link.rect[1], link.rect[2], link.rect[3]),
                );
                let utf8 = validate_null_terminated_utf8(&link.data).unwrap_or(&[]);
                if link.kind == 1 {
                    let mut action = PdfDict::with_type("Action");
                    action.insert_name("S", "URI");
                    action.insert_byte_string("URI", utf8);
                    annot.insert_dict("A", action);
                } else if link.kind == 2 {
                    annot.insert_name_escaped("Dest", utf8);
                }
                let annot_ref = reserve_ref();
                if link.elem_id != 0 {
                    let key = create_struct_parent_key(link.elem_id, annot_ref);
                    if key >= 0 {
                        annot.insert_int("StructParent", key);
                    }
                }
                emit_raw(annot_ref, &annot.to_bytes());
                annots.push_ref(annot_ref);
            }
            page.insert_array("Annots", annots);
        }

        let contents_ref = emit_stream(&[], page_content, true);
        page.insert_ref("Contents", contents_ref);
        if struct_parents_key >= 0 {
            page.insert_int("StructParents", struct_parents_key);
        }
        page.insert_name("Tabs", "S");
        self.pages.push(page);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn close_emit_catalog(
        &mut self,
        is_pdfa: bool,
        xmp_ref: i32,
        has_title: bool,
        meta_lang: &[u8],
        emit_tags_and_outline: &mut dyn FnMut(&[i32]) -> (i32, i32, Vec<u8>),
        reserve_ref: &mut dyn FnMut() -> i32,
        emit_raw: &mut dyn FnMut(i32, &[u8]),
        emit_stream: &mut dyn FnMut(&[u8], &[u8], bool) -> i32,
    ) -> i32 {
        use skia_rs_pdf_core::pdf_obj::{PdfArray, PdfDict, PdfVal};
        if self.pages.is_empty() {
            return -1;
        }
        let mut catalog = PdfDict::with_type("Catalog");
        if is_pdfa {
            catalog.insert_ref("Metadata", xmp_ref);
            let mut icc_dict = PdfDict::with_capacity(2);
            icc_dict.insert_int("N", 3);
            let mut range = PdfArray::with_capacity(6);
            for v in [0, 1, 0, 1, 0, 1] {
                range.push_int(v);
            }
            icc_dict.insert_array("Range", range);
            let icc_ref = emit_stream(&icc_dict.to_bytes(), srgb_icm_profile(), true);

            let mut intent = PdfDict::with_type("OutputIntent");
            intent.insert_name("S", "GTS_PDFA1");
            intent.insert_text_string("RegistryName", b"http://www.color.org");
            intent.insert_text_string("OutputConditionIdentifier", b"Custom");
            intent.insert_text_string("Info", b"sRGB IEC61966-2.1");
            intent.insert_ref("DestOutputProfile", icc_ref);
            let mut intents = PdfArray::with_capacity(1);
            intents.push_dict(intent);
            catalog.insert_array("OutputIntents", intents);
        }

        let (nodes, pages_root_ref) = plan_page_tree(&self.page_refs, || reserve_ref());
        let mut pages = std::mem::take(&mut self.pages);
        for node in nodes {
            match node {
                PageTreeNodeDesc::EmitLeaf {
                    leaf_index,
                    ref_num,
                    parent_ref,
                } => {
                    pages[leaf_index].insert_ref("Parent", parent_ref);
                    emit_raw(ref_num, &pages[leaf_index].to_bytes());
                }
                PageTreeNodeDesc::EmitInternal {
                    ref_num,
                    parent_ref,
                    descendant_count,
                    kids_refs,
                } => {
                    let mut d = PdfDict::with_type("Pages");
                    d.insert_int("Count", descendant_count);
                    let mut kids = PdfArray::with_capacity(kids_refs.len());
                    for r in kids_refs {
                        kids.push_ref(r);
                    }
                    d.insert_array("Kids", kids);
                    if parent_ref != 0 {
                        d.insert_ref("Parent", parent_ref);
                    }
                    emit_raw(ref_num, &d.to_bytes());
                }
            }
        }
        catalog.insert_ref("Pages", pages_root_ref);

        if !self.named_destinations.is_empty() {
            let dests_list = std::mem::take(&mut self.named_destinations);
            let mut dests = PdfDict::with_capacity(dests_list.len());
            for dest in dests_list {
                let mut arr = PdfArray::with_capacity(5);
                arr.push_ref(dest.page_ref);
                arr.push_name_escaped(b"XYZ");
                arr.push_scalar(dest.x);
                arr.push_scalar(dest.y);
                arr.push_int(0);
                let utf8 = validate_null_terminated_utf8(&dest.name).unwrap_or(&[]);
                dests.insert_escaped_key(utf8, PdfVal::Array(arr));
            }
            let dests_ref = reserve_ref();
            emit_raw(dests_ref, &dests.to_bytes());
            catalog.insert_ref("Dests", dests_ref);
        }

        let (struct_tree_root_ref, outline_ref, root_lang) =
            emit_tags_and_outline(&self.page_refs);
        if struct_tree_root_ref >= 0 {
            let mut mark_info = PdfDict::with_type("MarkInfo");
            mark_info.insert_bool("Marked", true);
            catalog.insert_dict("MarkInfo", mark_info);
            catalog.insert_ref("StructTreeRoot", struct_tree_root_ref);
            if outline_ref >= 0 {
                catalog.insert_ref("Outlines", outline_ref);
            }
        }

        if has_title {
            let mut vp = PdfDict::with_type("ViewerPreferences");
            vp.insert_bool("DisplayDocTitle", true);
            catalog.insert_dict("ViewerPreferences", vp);
        }

        let lang = if !meta_lang.is_empty() {
            meta_lang
        } else {
            &root_lang
        };
        if !lang.is_empty() {
            catalog.insert_text_string("Lang", lang);
        }

        let catalog_ref = reserve_ref();
        emit_raw(catalog_ref, &catalog.to_bytes());
        catalog_ref
    }

    pub fn format_footer(
        &self,
        current_bytes_written: usize,
        info_dict_ref: i32,
        doc_catalog_ref: i32,
        uuid: Option<[u8; 16]>,
    ) -> Vec<u8> {
        use skia_rs_pdf_core::{metadata::make_pdf_id_bytes, pdf_obj::PdfDict};
        let mut out = Vec::with_capacity(128 + self.offset_map.offsets().len() * 20);
        let xref_offset = self
            .offset_map
            .emit_cross_reference_table(current_bytes_written, &mut out);
        let mut trailer = PdfDict::with_capacity(4);
        trailer.insert_int("Size", self.offset_map.object_count());
        trailer.insert_ref("Root", doc_catalog_ref);
        trailer.insert_ref("Info", info_dict_ref);
        if let Some(u) = uuid {
            trailer.insert_raw("ID", make_pdf_id_bytes(&u, &u));
        }
        out.extend_from_slice(b"trailer\n");
        trailer.emit(&mut out);
        format_startxref_eof(xref_offset, &mut out);
        out
    }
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
