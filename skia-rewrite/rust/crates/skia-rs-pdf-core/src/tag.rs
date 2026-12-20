//! Safe Rust port of `src/pdf/SkPDFTag.cpp`.
//!
//! Manages the tagged PDF structure element tree, parent tree (`/StructParent`
//! and `/StructParents`), marked-content identifiers (MCIDs), location
//! accumulation, cycle-safe used-node propagation, child `ContentSpan`
//! ordering, mode-page selection, 3-way `/K` merging, `/IDTree` sorting,
//! and both outline generators (`StructureElements` and `StructureElementHeaders`).

use crate::fxhash::FxHashMap;
use std::fmt::Write as _;

/// Sentinel indirect reference for a page's main content stream
/// (`SkPDFStructTree::kPageContentStreamRef = SkPDFIndirectReference{-2}`).
pub const PAGE_CONTENT_STREAM_REF: i32 = -2;

/// Outline generation mode matching `SkPDF::Metadata::Outline`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum OutlineMode {
    None = 0,
    StructureElementHeaders = 1,
    StructureElements = 2,
}

impl OutlineMode {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::StructureElementHeaders,
            2 => Self::StructureElements,
            _ => Self::None,
        }
    }
}

/// Formats an element identifier as a zero-padded byte string (`node%08d`),
/// matching `SkPDFStructElem::StringFromElemId`.
pub fn string_from_elem_id(elem_id: i32) -> String {
    let mut s = String::with_capacity(16);
    let _ = write!(&mut s, "node{:08}", elem_id);
    s
}

/// Returns header level `1..=6` if `struct_type` is `"H1"`..=`"H6"`.
pub fn parse_header_level(struct_type: &str) -> Option<i32> {
    let b = struct_type.as_bytes();
    if b.len() == 2 && b[0] == b'H' && (b'1'..=b'6').contains(&b[1]) {
        Some((b[1] - b'0') as i32)
    } else {
        None
    }
}

/// Page location (earliest page, leftmost x, uppermost PDF y-up).
#[derive(Debug, Clone, Copy)]
pub struct Location {
    pub x: f32,
    pub y: f32,
    pub page_index: u32,
}

impl Default for Location {
    fn default() -> Self {
        Self {
            x: f32::NAN,
            y: f32::NAN,
            page_index: 0,
        }
    }
}

impl Location {
    pub fn nan(page_index: u32) -> Self {
        Self {
            x: f32::NAN,
            y: f32::NAN,
            page_index,
        }
    }

    pub fn is_finite(&self) -> bool {
        self.x.is_finite() && self.y.is_finite()
    }

    pub fn accumulate(&mut self, child: Location) {
        if !child.is_finite() {
            return;
        }
        if !self.is_finite() {
            *self = child;
            return;
        }
        if child.page_index < self.page_index {
            *self = child;
            return;
        }
        if child.page_index == self.page_index {
            if child.x < self.x {
                self.x = child.x;
            }
            if child.y > self.y {
                self.y = child.y;
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContentIndex {
    pub parent_id: i32,
    pub mcid: i32,
}

impl Default for ContentIndex {
    fn default() -> Self {
        Self {
            parent_id: -1,
            mcid: 0,
        }
    }
}

impl ContentIndex {
    pub fn valid(self) -> bool {
        self.parent_id >= 0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContentSpan {
    pub bounds: Option<(ContentIndex, ContentIndex)>,
}

impl ContentSpan {
    pub fn is_empty(&self) -> bool {
        self.bounds.is_none()
    }

    pub fn first(&self) -> ContentIndex {
        self.bounds.unwrap().0
    }

    pub fn last(&self) -> ContentIndex {
        self.bounds.unwrap().1
    }

    pub fn accumulate_index(&mut self, ci: ContentIndex) {
        if !ci.valid() {
            return;
        }
        match &mut self.bounds {
            None => self.bounds = Some((ci, ci)),
            Some((first, last)) => {
                if ci < *first {
                    *first = ci;
                }
                if *last < ci {
                    *last = ci;
                }
            }
        }
    }

    pub fn accumulate_span(&mut self, other: ContentSpan) {
        if let Some((f, l)) = other.bounds {
            self.accumulate_index(f);
            self.accumulate_index(l);
        }
    }
}

/// Adjusts overlapping child spans in reverse order so non-empty child spans
/// have monotonically non-decreasing `first` indices.
pub fn adjust_child_spans(spans: &mut [ContentSpan]) {
    if spans.len() <= 1 {
        return;
    }
    let mut min_first_after: Option<ContentIndex> = None;
    for span in spans.iter_mut().rev() {
        if span.is_empty() {
            continue;
        }
        match min_first_after {
            None => {
                min_first_after = Some(span.first());
            }
            Some(mfa) if span.first() <= mfa => {
                min_first_after = Some(span.first());
            }
            Some(mfa) => {
                span.accumulate_index(mfa);
            }
        }
    }
}

/// Finds the mode page among sorted marked-content page indices.
pub fn find_mode_page(sorted_pages: &[u32]) -> u32 {
    let mut longest_page = 0u32;
    let mut longest_run = 0usize;
    let mut current_run = 0usize;
    let mut current_page = 0u32;
    for &this_page in sorted_pages {
        if current_page != this_page {
            current_page = this_page;
            current_run = 0;
        }
        current_run += 1;
        if longest_run < current_run {
            longest_run = current_run;
            longest_page = current_page;
        }
    }
    longest_page
}

#[derive(Debug, Clone)]
pub struct MarkedContentInfo {
    pub location: Location,
    pub mcid: i32,
    pub struct_parents_key: i32,
}

#[derive(Debug, Clone, Copy)]
pub struct ContentItemInfo {
    pub page_index: u32,
    pub struct_parent_key: i32,
}

#[derive(Debug, Clone)]
pub struct StructElem {
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub marked_content: Vec<MarkedContentInfo>,
    pub content_items: Vec<ContentItemInfo>,
    pub elem_id: i32,
    pub want_title: bool,
    pub used: bool,
    pub used_in_id_tree: bool,
    pub struct_type: String,
    pub title: Vec<u8>,
    pub alt: Vec<u8>,
    pub lang: Vec<u8>,
    pub ref_num: i32,
    pub attribute_elem_ids: Vec<i32>,
    pub attributes_raw: Option<Vec<u8>>,
}

#[derive(Debug, Clone)]
pub enum ParentTreeEntry {
    Item {
        elem_idx: usize,
        content_item_ref: i32,
    },
    Stream {
        children: Vec<usize>,
        content_stream_ref: i32,
    },
}

/// One kid entry to emit in a `StructElem`'s `/K` array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmittedKid {
    ChildRef(i32),
    Mcid(i32),
    Mcr {
        /// `Some(page_index)` if different from `/Pg` mode page.
        page_index: Option<u32>,
        /// `Some(ref_num)` if non-page content stream (`ref_num >= 0`).
        stm_ref: Option<i32>,
        mcid: i32,
    },
    Objr {
        obj_ref: i32,
        page_index: u32,
    },
}

/// Data needed by the C++ bridge to emit one `/StructElem` PDF dictionary.
#[derive(Debug, Clone)]
pub struct EmittedStructElem<'a> {
    pub elem_idx: usize,
    pub self_ref: i32,
    pub parent_ref: i32,
    pub struct_type: &'a str,
    pub alt: &'a [u8],
    pub lang: &'a [u8],
    pub pg_page_index: Option<u32>,
    pub kids: Vec<EmittedKid>,
    pub attributes_raw: Option<&'a [u8]>,
    pub id_string: Option<String>,
}

/// Data needed by the C++ bridge to emit one outline entry dictionary.
#[derive(Debug, Clone)]
pub struct EmittedOutlineEntry {
    pub self_ref: i32,
    pub title: Vec<u8>,
    pub dest_page_index: Option<u32>,
    pub dest_x: f32,
    pub dest_y: f32,
    pub parent_ref: i32,
    pub se_ref: Option<i32>,
    pub prev_ref: Option<i32>,
    pub next_ref: Option<i32>,
    pub first_ref: Option<i32>,
    pub last_ref: Option<i32>,
    pub count: Option<usize>,
    pub se_before_parent: bool,
}

/// Callbacks for emitting a `StructTreeRoot` into `SkPDFDocument`.
pub trait StructTreeEmitter {
    fn reserve_ref(&mut self) -> i32;
    fn emit_struct_elem(&mut self, elem: &EmittedStructElem<'_>) -> i32;
    fn emit_mcid_array(&mut self, elem_refs: &[i32]) -> i32;
    fn emit_parent_tree(&mut self, nums: &[(i32, i32)]) -> i32;
    fn emit_id_tree(&mut self, sorted_entries: &[(String, i32)]) -> i32;
    fn emit_struct_tree_root(
        &mut self,
        root_ref: i32,
        root_elem_ref: i32,
        parent_tree_next_key: i32,
        parent_tree_ref: i32,
        id_tree_ref: Option<i32>,
    ) -> i32;
}

/// Callbacks for emitting a PDF `/Outlines` hierarchy into `SkPDFDocument`.
pub trait OutlineEmitter {
    fn reserve_ref(&mut self) -> i32;
    fn emit_outline_entry(&mut self, entry: &EmittedOutlineEntry);
    fn emit_outline_root(
        &mut self,
        outline_ref: i32,
        first_ref: i32,
        last_ref: i32,
        count: usize,
    ) -> i32;
}

/// Full safe-Rust PDF structure tree matching `SkPDFStructTree`.
pub struct StructTree {
    pub elems: Vec<StructElem>,
    pub root_idx: Option<usize>,
    pub elem_for_id: FxHashMap<i32, usize>,
    pub outline: OutlineMode,
    pub parent_tree: Vec<ParentTreeEntry>,
}

impl StructTree {
    pub fn new(outline: OutlineMode) -> Self {
        Self {
            elems: Vec::new(),
            root_idx: None,
            elem_for_id: FxHashMap::default(),
            outline,
            parent_tree: Vec::new(),
        }
    }

    /// Adds a `StructureElementNode` into the tree during construction (`SkPDFStructTree::move`).
    /// Returns `(elem_idx, want_title_for_children)`.
    #[allow(clippy::too_many_arguments)]
    pub fn add_elem(
        &mut self,
        parent_idx: Option<usize>,
        elem_id: i32,
        type_str: &str,
        alt: &[u8],
        lang: &[u8],
        attribute_elem_ids: &[i32],
        parent_want_title: bool,
    ) -> (usize, bool) {
        self.add_elem_with_attrs(
            parent_idx,
            elem_id,
            type_str,
            alt,
            lang,
            attribute_elem_ids,
            None,
            parent_want_title,
        )
    }

    /// Adds a `StructureElementNode` with optional pre-serialized `/A` attribute bytes.
    #[allow(clippy::too_many_arguments)]
    pub fn add_elem_with_attrs(
        &mut self,
        parent_idx: Option<usize>,
        elem_id: i32,
        type_str: &str,
        alt: &[u8],
        lang: &[u8],
        attribute_elem_ids: &[i32],
        attributes_raw: Option<Vec<u8>>,
        parent_want_title: bool,
    ) -> (usize, bool) {
        let want_title = parent_want_title
            || (self.outline == OutlineMode::StructureElementHeaders
                && parse_header_level(type_str).is_some());
        let struct_type = if type_str.is_empty() {
            "NonStruct".to_string()
        } else {
            type_str.to_string()
        };
        let idx = self.elems.len();
        self.elems.push(StructElem {
            parent: parent_idx,
            children: Vec::new(),
            marked_content: Vec::new(),
            content_items: Vec::new(),
            elem_id,
            want_title,
            used: false,
            used_in_id_tree: false,
            struct_type,
            title: Vec::new(),
            alt: alt.to_vec(),
            lang: lang.to_vec(),
            ref_num: -1,
            attribute_elem_ids: attribute_elem_ids.to_vec(),
            attributes_raw,
        });
        self.elem_for_id.insert(elem_id, idx);
        if let Some(p) = parent_idx {
            self.elems[p].children.push(idx);
        } else {
            self.root_idx = Some(idx);
        }
        (idx, want_title)
    }

    /// Marks `elem_idx`, its attribute targets (plus `used_in_id_tree`), and its
    /// ancestor chain as used. Cycle-safe.
    pub fn set_used(&mut self, elem_idx: usize) {
        if self.elems[elem_idx].used {
            return;
        }
        self.elems[elem_idx].used = true;
        let attr_ids = self.elems[elem_idx].attribute_elem_ids.clone();
        for id in attr_ids {
            if let Some(&target_idx) = self.elem_for_id.get(&id) {
                self.set_used(target_idx);
                self.elems[target_idx].used_in_id_tree = true;
            }
        }
        if let Some(parent_idx) = self.elems[elem_idx].parent {
            self.set_used(parent_idx);
        }
    }

    pub fn create_mark_for_elem_id(
        &mut self,
        elem_id: i32,
        page_index: u32,
        struct_parents_key: &mut i32,
    ) -> Option<(usize, usize)> {
        self.root_idx?;
        let elem_idx = *self.elem_for_id.get(&elem_id)?;

        if (self.parent_tree.len() as i32) <= *struct_parents_key {
            return None;
        }
        if *struct_parents_key < 0 {
            *struct_parents_key = self.parent_tree.len() as i32;
            self.parent_tree.push(ParentTreeEntry::Stream {
                children: Vec::new(),
                content_stream_ref: -1,
            });
        }
        let key_usize = *struct_parents_key as usize;
        if !matches!(self.parent_tree[key_usize], ParentTreeEntry::Stream { .. }) {
            return None;
        }

        self.set_used(elem_idx);

        let mcid = match &mut self.parent_tree[key_usize] {
            ParentTreeEntry::Stream { children, .. } => {
                let m = children.len() as i32;
                children.push(elem_idx);
                m
            }
            _ => unreachable!(),
        };

        let elem = &mut self.elems[elem_idx];
        elem.marked_content.push(MarkedContentInfo {
            location: Location::nan(page_index),
            mcid,
            struct_parents_key: *struct_parents_key,
        });
        let mark_idx = elem.marked_content.len() - 1;
        Some((elem_idx, mark_idx))
    }

    pub fn mark_mcid(&self, elem_idx: usize, mark_idx: usize) -> i32 {
        self.elems[elem_idx].marked_content[mark_idx].mcid
    }

    pub fn mark_elem_id(&self, elem_idx: usize) -> i32 {
        self.elems[elem_idx].elem_id
    }

    pub fn mark_struct_type(&self, elem_idx: usize) -> &str {
        &self.elems[elem_idx].struct_type
    }

    pub fn mark_accumulate(&mut self, elem_idx: usize, mark_idx: usize, x: f32, y: f32) {
        let loc = &mut self.elems[elem_idx].marked_content[mark_idx].location;
        let page = loc.page_index;
        loc.accumulate(Location {
            x,
            y,
            page_index: page,
        });
    }

    pub fn set_content_stream_ref(&mut self, key: i32, content_stream_ref: i32) {
        if key < 0 || (key as usize) >= self.parent_tree.len() {
            return;
        }
        if let ParentTreeEntry::Stream {
            content_stream_ref: r,
            ..
        } = &mut self.parent_tree[key as usize]
        {
            *r = content_stream_ref;
        }
    }

    pub fn get_content_stream_ref(&self, key: i32) -> i32 {
        if key < 0 || (key as usize) >= self.parent_tree.len() {
            return -1;
        }
        match self.parent_tree[key as usize] {
            ParentTreeEntry::Stream {
                content_stream_ref, ..
            } => content_stream_ref,
            ParentTreeEntry::Item { .. } => -1,
        }
    }

    pub fn create_struct_parent_key_for_elem_id(
        &mut self,
        elem_id: i32,
        page_index: u32,
        content_item_ref: i32,
    ) -> i32 {
        if self.root_idx.is_none() {
            return -1;
        }
        let elem_idx = match self.elem_for_id.get(&elem_id) {
            Some(&idx) => idx,
            None => return -1,
        };
        self.set_used(elem_idx);
        let key = self.parent_tree.len() as i32;
        self.elems[elem_idx].content_items.push(ContentItemInfo {
            page_index,
            struct_parent_key: key,
        });
        self.parent_tree.push(ParentTreeEntry::Item {
            elem_idx,
            content_item_ref,
        });
        key
    }

    pub fn get_content_item_ref(&self, key: i32) -> i32 {
        if key < 0 || (key as usize) >= self.parent_tree.len() {
            return -1;
        }
        match self.parent_tree[key as usize] {
            ParentTreeEntry::Item {
                content_item_ref, ..
            } => content_item_ref,
            ParentTreeEntry::Stream { .. } => -1,
        }
    }

    pub fn add_struct_elem_title(&mut self, elem_id: i32, title: &[u8]) {
        if self.root_idx.is_none() {
            return;
        }
        let elem_idx = match self.elem_for_id.get(&elem_id) {
            Some(&idx) => idx,
            None => return,
        };
        let elem = &mut self.elems[elem_idx];
        if elem.want_title {
            elem.title.extend_from_slice(title);
            if elem.title.len() > 1023 {
                elem.want_title = false;
            }
        }
    }

    pub fn root_language(&self) -> &[u8] {
        match self.root_idx {
            Some(idx) => &self.elems[idx].lang,
            None => &[],
        }
    }

    fn emit_struct_elem_recursive(
        &mut self,
        elem_idx: usize,
        parent_ref: i32,
        id_tree: &mut Vec<(i32, i32)>,
        emitter: &mut impl StructTreeEmitter,
    ) -> (i32, ContentSpan) {
        let f_ref = emitter.reserve_ref();
        self.elems[elem_idx].ref_num = f_ref;

        let children = self.elems[elem_idx].children.clone();
        let mut child_spans: Vec<(ContentSpan, i32)> = Vec::new();
        for child_idx in children {
            if self.elems[child_idx].used {
                let (cref, cspan) =
                    self.emit_struct_elem_recursive(child_idx, f_ref, id_tree, emitter);
                child_spans.push((cspan, cref));
            }
        }

        if child_spans.len() > 1 {
            let mut only_spans: Vec<ContentSpan> =
                child_spans.iter().map(|(s, _)| *s).collect();
            adjust_child_spans(&mut only_spans);
            for (dst, src) in child_spans.iter_mut().zip(only_spans.into_iter()) {
                dst.0 = src;
            }
        }

        let elem = &self.elems[elem_idx];
        let pg_page_index = if !elem.marked_content.is_empty() {
            let pages: Vec<u32> = elem
                .marked_content
                .iter()
                .map(|m| m.location.page_index)
                .collect();
            Some(find_mode_page(&pages))
        } else {
            None
        };
        let longest_page = pg_page_index.unwrap_or(0);

        let mut kids: Vec<EmittedKid> = Vec::new();
        let mut content_span = ContentSpan::default();

        let mut mc_idx = 0usize;
        let mut ci_idx = 0usize;
        let mut cs_idx = 0usize;
        let mc_len = elem.marked_content.len();
        let ci_len = elem.content_items.len();
        let cs_len = child_spans.len();

        while mc_idx < mc_len || ci_idx < ci_len || cs_idx < cs_len {
            let mci = if mc_idx < mc_len {
                ContentIndex {
                    parent_id: elem.marked_content[mc_idx].struct_parents_key,
                    mcid: elem.marked_content[mc_idx].mcid,
                }
            } else {
                ContentIndex::default()
            };
            let cii = if ci_idx < ci_len {
                ContentIndex {
                    parent_id: elem.content_items[ci_idx].struct_parent_key,
                    mcid: 0,
                }
            } else {
                ContentIndex::default()
            };

            if cs_idx < cs_len
                && (child_spans[cs_idx].0.is_empty()
                    || ((!mci.valid() || child_spans[cs_idx].0.first() <= mci)
                        && (!cii.valid() || child_spans[cs_idx].0.first() <= cii)))
            {
                kids.push(EmittedKid::ChildRef(child_spans[cs_idx].1));
                content_span.accumulate_span(child_spans[cs_idx].0);
                cs_idx += 1;
                continue;
            }

            if mci.valid() && (!cii.valid() || mci <= cii) {
                let info = &elem.marked_content[mc_idx];
                let content_stream_ref = self.get_content_stream_ref(info.struct_parents_key);
                if info.location.page_index == longest_page
                    && content_stream_ref == PAGE_CONTENT_STREAM_REF
                {
                    kids.push(EmittedKid::Mcid(info.mcid));
                    content_span.accumulate_index(mci);
                } else if content_stream_ref >= 0
                    || content_stream_ref == PAGE_CONTENT_STREAM_REF
                {
                    kids.push(EmittedKid::Mcr {
                        page_index: if info.location.page_index != longest_page {
                            Some(info.location.page_index)
                        } else {
                            None
                        },
                        stm_ref: if content_stream_ref >= 0 {
                            Some(content_stream_ref)
                        } else {
                            None
                        },
                        mcid: info.mcid,
                    });
                    content_span.accumulate_index(mci);
                }
                mc_idx += 1;
                continue;
            }

            if cii.valid() && (!mci.valid() || cii <= mci) {
                let info = elem.content_items[ci_idx];
                let obj_ref = self.get_content_item_ref(info.struct_parent_key);
                kids.push(EmittedKid::Objr {
                    obj_ref,
                    page_index: info.page_index,
                });
                content_span.accumulate_index(cii);
                ci_idx += 1;
                continue;
            }

            break;
        }

        let id_string = if elem.used_in_id_tree {
            id_tree.push((elem.elem_id, f_ref));
            Some(string_from_elem_id(elem.elem_id))
        } else {
            None
        };

        let emitted = EmittedStructElem {
            elem_idx,
            self_ref: f_ref,
            parent_ref,
            struct_type: &elem.struct_type,
            alt: &elem.alt,
            lang: &elem.lang,
            pg_page_index,
            kids,
            attributes_raw: elem.attributes_raw.as_deref(),
            id_string,
        };
        let returned_ref = emitter.emit_struct_elem(&emitted);
        (returned_ref, content_span)
    }

    /// Emits `/StructTreeRoot`, all used `/StructElem`s, `/ParentTree`, and `/IDTree`
    /// in the exact upstream object reservation and emission order.
    pub fn emit_struct_tree_root(&mut self, emitter: &mut impl StructTreeEmitter) -> i32 {
        let root_idx = match self.root_idx {
            Some(idx) if self.elems[idx].used => idx,
            _ => return -1,
        };

        let struct_tree_root_ref = emitter.reserve_ref();
        let mut id_tree: Vec<(i32, i32)> = Vec::new();
        let (root_elem_ref, _) =
            self.emit_struct_elem_recursive(root_idx, struct_tree_root_ref, &mut id_tree, emitter);

        let mut parent_tree_nums: Vec<(i32, i32)> = Vec::new();
        for (key, entry) in self.parent_tree.iter().enumerate() {
            let key_i32 = key as i32;
            match entry {
                ParentTreeEntry::Item { elem_idx, .. } => {
                    parent_tree_nums.push((key_i32, self.elems[*elem_idx].ref_num));
                }
                ParentTreeEntry::Stream {
                    children,
                    content_stream_ref,
                } => {
                    if *content_stream_ref >= 0 || *content_stream_ref == PAGE_CONTENT_STREAM_REF {
                        let refs: Vec<i32> =
                            children.iter().map(|&idx| self.elems[idx].ref_num).collect();
                        let arr_ref = emitter.emit_mcid_array(&refs);
                        parent_tree_nums.push((key_i32, arr_ref));
                    }
                }
            }
        }
        let parent_tree_ref = emitter.emit_parent_tree(&parent_tree_nums);

        let id_tree_ref = if !id_tree.is_empty() {
            id_tree.sort_by_key(|&(elem_id, _)| elem_id);
            let sorted: Vec<(String, i32)> = id_tree
                .into_iter()
                .map(|(eid, r)| (string_from_elem_id(eid), r))
                .collect();
            Some(emitter.emit_id_tree(&sorted))
        } else {
            None
        };

        emitter.emit_struct_tree_root(
            struct_tree_root_ref,
            root_elem_ref,
            self.parent_tree.len() as i32,
            parent_tree_ref,
            id_tree_ref,
        )
    }

    // ---- Header outline helpers ----

    fn create_header_content(&self, elem_idx: usize) -> (Vec<u8>, Location) {
        let elem = &self.elems[elem_idx];
        let mut text = if !elem.title.is_empty() {
            elem.title.clone()
        } else if !elem.alt.is_empty() {
            elem.alt.clone()
        } else {
            Vec::new()
        };
        let mut loc = Location::default();
        for m in &elem.marked_content {
            loc.accumulate(m.location);
        }
        for &child_idx in &elem.children {
            if self.elems[child_idx].used {
                let (ctext, cloc) = self.create_header_content(child_idx);
                text.extend_from_slice(&ctext);
                loc.accumulate(cloc);
            }
        }
        (text, loc)
    }

    fn build_header_outline_nodes(
        &self,
        elem_idx: usize,
        nodes: &mut Vec<HeaderNode>,
        stack: &mut Vec<usize>,
    ) {
        let elem = &self.elems[elem_idx];
        if let Some(level) = parse_header_level(&elem.struct_type) {
            while level <= nodes[*stack.last().unwrap()].header_level {
                stack.pop();
            }
            let (text, loc) = self.create_header_content(elem_idx);
            if !text.is_empty() {
                let new_idx = nodes.len();
                nodes.push(HeaderNode {
                    text,
                    location: loc,
                    header_level: level,
                    structure_ref: elem.ref_num,
                    ref_num: -1,
                    children: Vec::new(),
                    descendents_emitted: 0,
                });
                let parent_node = *stack.last().unwrap();
                nodes[parent_node].children.push(new_idx);
                stack.push(new_idx);
                return;
            }
        }
        for &child_idx in &elem.children {
            if self.elems[child_idx].used {
                self.build_header_outline_nodes(child_idx, nodes, stack);
            }
        }
    }

    // ---- StructElem outline helper ----

    fn emit_structelem_outline(
        &self,
        elem_idx: usize,
        parent_ref: i32,
        prev_sibling_ref: i32,
        self_ref: i32,
        next_sibling_ref: i32,
        emitter: &mut impl OutlineEmitter,
    ) -> (usize, Location) {
        let elem = &self.elems[elem_idx];
        let mut used_children: Vec<usize> = Vec::new();
        let mut child_refs: Vec<i32> = Vec::new();
        for &child_idx in &elem.children {
            if self.elems[child_idx].used {
                used_children.push(child_idx);
                child_refs.push(emitter.reserve_ref());
            }
        }

        let mut descendant_count = 0usize;
        let mut self_loc = Location::default();
        let mut prev_child_ref = -1i32;
        for (i, &child_idx) in used_children.iter().enumerate() {
            let curr_child_ref = child_refs[i];
            let next_child_ref = if i + 1 < child_refs.len() {
                child_refs[i + 1]
            } else {
                -1
            };
            let (cdesc, cloc) = self.emit_structelem_outline(
                child_idx,
                self_ref,
                prev_child_ref,
                curr_child_ref,
                next_child_ref,
                emitter,
            );
            descendant_count += cdesc;
            self_loc.accumulate(cloc);
            prev_child_ref = curr_child_ref;
        }

        let title = if !elem.title.is_empty() {
            elem.title.clone()
        } else if !elem.alt.is_empty() {
            elem.alt.clone()
        } else {
            elem.struct_type.as_bytes().to_vec()
        };

        let mut elem_loc = Location::default();
        for m in &elem.marked_content {
            elem_loc.accumulate(m.location);
        }
        let dest_loc = if elem_loc.is_finite() {
            self_loc.accumulate(elem_loc);
            Some(elem_loc)
        } else if self_loc.is_finite() {
            Some(self_loc)
        } else {
            None
        };

        let entry = EmittedOutlineEntry {
            self_ref,
            title,
            dest_page_index: dest_loc.map(|l| l.page_index),
            dest_x: dest_loc.map(|l| l.x).unwrap_or(0.0),
            dest_y: dest_loc.map(|l| l.y).unwrap_or(0.0),
            parent_ref,
            se_ref: if elem.ref_num >= 0 {
                Some(elem.ref_num)
            } else {
                None
            },
            prev_ref: if prev_sibling_ref >= 0 {
                Some(prev_sibling_ref)
            } else {
                None
            },
            next_ref: if next_sibling_ref >= 0 {
                Some(next_sibling_ref)
            } else {
                None
            },
            first_ref: child_refs.first().copied(),
            last_ref: child_refs.last().copied(),
            count: if !child_refs.is_empty() {
                Some(descendant_count)
            } else {
                None
            },
            se_before_parent: true,
        };
        emitter.emit_outline_entry(&entry);
        (descendant_count + 1, self_loc)
    }

    /// Emits the PDF `/Outlines` object if configured and non-empty.
    pub fn make_outline(&self, emitter: &mut impl OutlineEmitter) -> i32 {
        let root_idx = match self.root_idx {
            Some(idx) if self.elems[idx].used && self.outline != OutlineMode::None => idx,
            _ => return -1,
        };

        if self.outline == OutlineMode::StructureElements {
            let outline_ref = emitter.reserve_ref();
            let entry_ref = emitter.reserve_ref();
            let (desc_count, _) =
                self.emit_structelem_outline(root_idx, outline_ref, -1, entry_ref, -1, emitter);
            emitter.emit_outline_root(outline_ref, entry_ref, entry_ref, desc_count)
        } else {
            let mut nodes = vec![HeaderNode {
                text: Vec::new(),
                location: Location::default(),
                header_level: 0,
                structure_ref: -1,
                ref_num: -1,
                children: Vec::new(),
                descendents_emitted: 0,
            }];
            let mut stack = vec![0usize];
            self.build_header_outline_nodes(root_idx, &mut nodes, &mut stack);
            if nodes[0].children.is_empty() {
                return -1;
            }
            let outline_ref = emitter.reserve_ref();
            set_header_refs(&mut nodes, 0, outline_ref, emitter);
            emit_header_descendents(&mut nodes, 0, emitter);
            let first_ref = nodes[*nodes[0].children.first().unwrap()].ref_num;
            let last_ref = nodes[*nodes[0].children.last().unwrap()].ref_num;
            let count = nodes[0].descendents_emitted;
            emitter.emit_outline_root(outline_ref, first_ref, last_ref, count)
        }
    }

    /// Emits `/StructTreeRoot`, all used `/StructElem`s, `/ParentTree`, and `/IDTree`
    /// directly as serialized PDF object bytes via a single `emit_raw(ref_num, bytes)` callback.
    pub fn emit_struct_tree_root_raw(
        &mut self,
        page_refs: &[i32],
        reserve_ref: &mut dyn FnMut() -> i32,
        emit_raw: &mut dyn FnMut(i32, &[u8]),
    ) -> i32 {
        struct RawEmitter<'a> {
            page_refs: &'a [i32],
            reserve_ref: &'a mut dyn FnMut() -> i32,
            emit_raw: &'a mut dyn FnMut(i32, &[u8]),
        }
        impl<'a> RawEmitter<'a> {
            fn page_ref(&self, idx: u32) -> i32 {
                self.page_refs[idx as usize]
            }
            fn emit_new(&mut self, bytes: &[u8]) -> i32 {
                let r = (self.reserve_ref)();
                (self.emit_raw)(r, bytes);
                r
            }
        }
        impl<'a> StructTreeEmitter for RawEmitter<'a> {
            fn reserve_ref(&mut self) -> i32 {
                (self.reserve_ref)()
            }
            fn emit_struct_elem(&mut self, e: &EmittedStructElem<'_>) -> i32 {
                use crate::pdf_obj::{PdfArray, PdfDict};
                let mut dict = PdfDict::with_type("StructElem");
                dict.insert_name_escaped("S", e.struct_type.as_bytes());
                if !e.alt.is_empty() {
                    dict.insert_text_string("Alt", e.alt);
                }
                if !e.lang.is_empty() {
                    dict.insert_text_string("Lang", e.lang);
                }
                dict.insert_ref("P", e.parent_ref);
                if let Some(pg) = e.pg_page_index {
                    dict.insert_ref("Pg", self.page_ref(pg));
                }
                let mut kids = PdfArray::with_capacity(e.kids.len());
                for &k in &e.kids {
                    match k {
                        EmittedKid::ChildRef(r) => kids.push_ref(r),
                        EmittedKid::Mcid(m) => kids.push_int(m),
                        EmittedKid::Mcr {
                            page_index,
                            stm_ref,
                            mcid,
                        } => {
                            let mut mcr = PdfDict::with_type("MCR");
                            if let Some(pi) = page_index {
                                mcr.insert_ref("Pg", self.page_ref(pi));
                            }
                            if let Some(sr) = stm_ref {
                                mcr.insert_ref("Stm", sr);
                            }
                            mcr.insert_int("MCID", mcid);
                            kids.push_dict(mcr);
                        }
                        EmittedKid::Objr {
                            obj_ref,
                            page_index,
                        } => {
                            let mut objr = PdfDict::with_type("OBJR");
                            objr.insert_ref("Obj", obj_ref);
                            objr.insert_ref("Pg", self.page_ref(page_index));
                            kids.push_dict(objr);
                        }
                    }
                }
                dict.insert_optional_array("K", kids);
                if let Some(attrs) = e.attributes_raw {
                    dict.insert_raw("A", attrs.to_vec());
                }
                if let Some(ref id) = e.id_string {
                    dict.insert_byte_string("ID", id.as_bytes());
                }
                let bytes = dict.to_bytes();
                (self.emit_raw)(e.self_ref, &bytes);
                e.self_ref
            }
            fn emit_mcid_array(&mut self, elem_refs: &[i32]) -> i32 {
                use crate::pdf_obj::PdfArray;
                let mut arr = PdfArray::with_capacity(elem_refs.len());
                for &r in elem_refs {
                    arr.push_ref(r);
                }
                self.emit_new(&arr.to_bytes())
            }
            fn emit_parent_tree(&mut self, nums: &[(i32, i32)]) -> i32 {
                use crate::pdf_obj::{PdfArray, PdfDict};
                let mut parent_tree = PdfDict::with_type("ParentTree");
                let mut arr = PdfArray::with_capacity(nums.len() * 2);
                for &(k, r) in nums {
                    arr.push_int(k);
                    arr.push_ref(r);
                }
                parent_tree.insert_array("Nums", arr);
                self.emit_new(&parent_tree.to_bytes())
            }
            fn emit_id_tree(&mut self, sorted_entries: &[(String, i32)]) -> i32 {
                use crate::pdf_obj::{PdfArray, PdfDict};
                let mut leaf = PdfDict::new();
                let mut limits = PdfArray::with_capacity(2);
                limits.push_byte_string(sorted_entries[0].0.as_bytes());
                limits.push_byte_string(sorted_entries[sorted_entries.len() - 1].0.as_bytes());
                leaf.insert_array("Limits", limits);
                let mut names = PdfArray::with_capacity(sorted_entries.len() * 2);
                for (id, r) in sorted_entries {
                    names.push_byte_string(id.as_bytes());
                    names.push_ref(*r);
                }
                leaf.insert_array("Names", names);
                let leaf_ref = self.emit_new(&leaf.to_bytes());
                let mut kids = PdfArray::with_capacity(1);
                kids.push_ref(leaf_ref);
                let mut root = PdfDict::new();
                root.insert_array("Kids", kids);
                self.emit_new(&root.to_bytes())
            }
            fn emit_struct_tree_root(
                &mut self,
                root_ref: i32,
                root_elem_ref: i32,
                parent_tree_next_key: i32,
                parent_tree_ref: i32,
                id_tree_ref: Option<i32>,
            ) -> i32 {
                use crate::pdf_obj::PdfDict;
                let mut root = PdfDict::with_type("StructTreeRoot");
                root.insert_ref("K", root_elem_ref);
                root.insert_int("ParentTreeNextKey", parent_tree_next_key);
                root.insert_ref("ParentTree", parent_tree_ref);
                if let Some(id_ref) = id_tree_ref {
                    root.insert_ref("IDTree", id_ref);
                }
                let bytes = root.to_bytes();
                (self.emit_raw)(root_ref, &bytes);
                root_ref
            }
        }
        let mut emitter = RawEmitter {
            page_refs,
            reserve_ref,
            emit_raw,
        };
        self.emit_struct_tree_root(&mut emitter)
    }

    /// Emits the PDF `/Outlines` object directly as serialized PDF object bytes via
    /// a single `emit_raw(ref_num, bytes)` callback.
    pub fn make_outline_raw(
        &self,
        page_refs: &[i32],
        reserve_ref: &mut dyn FnMut() -> i32,
        emit_raw: &mut dyn FnMut(i32, &[u8]),
    ) -> i32 {
        struct RawOutline<'a> {
            page_refs: &'a [i32],
            reserve_ref: &'a mut dyn FnMut() -> i32,
            emit_raw: &'a mut dyn FnMut(i32, &[u8]),
        }
        impl<'a> OutlineEmitter for RawOutline<'a> {
            fn reserve_ref(&mut self) -> i32 {
                (self.reserve_ref)()
            }
            fn emit_outline_entry(&mut self, e: &EmittedOutlineEntry) {
                use crate::pdf_obj::{PdfArray, PdfDict};
                let mut entry = PdfDict::new();
                entry.insert_text_string("Title", &e.title);
                if let Some(pg) = e.dest_page_index {
                    let mut dest = PdfArray::with_capacity(5);
                    dest.push_ref(self.page_refs[pg as usize]);
                    dest.push_name_escaped(b"XYZ");
                    dest.push_scalar(e.dest_x);
                    dest.push_scalar(e.dest_y);
                    dest.push_int(0);
                    entry.insert_array("Dest", dest);
                }
                if e.se_before_parent {
                    if let Some(se) = e.se_ref {
                        entry.insert_ref("SE", se);
                    }
                    entry.insert_ref("Parent", e.parent_ref);
                } else {
                    entry.insert_ref("Parent", e.parent_ref);
                    if let Some(se) = e.se_ref {
                        entry.insert_ref("SE", se);
                    }
                }
                if let Some(prev) = e.prev_ref {
                    entry.insert_ref("Prev", prev);
                }
                if let Some(next) = e.next_ref {
                    entry.insert_ref("Next", next);
                }
                if let Some(count) = e.count {
                    entry.insert_ref("First", e.first_ref.unwrap());
                    entry.insert_ref("Last", e.last_ref.unwrap());
                    entry.insert_int("Count", count as i32);
                }
                let bytes = entry.to_bytes();
                (self.emit_raw)(e.self_ref, &bytes);
            }
            fn emit_outline_root(
                &mut self,
                outline_ref: i32,
                first_ref: i32,
                last_ref: i32,
                count: usize,
            ) -> i32 {
                use crate::pdf_obj::PdfDict;
                let mut outline = PdfDict::with_type("Outlines");
                outline.insert_ref("First", first_ref);
                outline.insert_ref("Last", last_ref);
                outline.insert_int("Count", count as i32);
                let bytes = outline.to_bytes();
                (self.emit_raw)(outline_ref, &bytes);
                outline_ref
            }
        }
        let mut emitter = RawOutline {
            page_refs,
            reserve_ref,
            emit_raw,
        };
        self.make_outline(&mut emitter)
    }
}

struct HeaderNode {
    text: Vec<u8>,
    location: Location,
    header_level: i32,
    structure_ref: i32,
    ref_num: i32,
    children: Vec<usize>,
    descendents_emitted: usize,
}

fn set_header_refs(
    nodes: &mut [HeaderNode],
    idx: usize,
    ref_num: i32,
    emitter: &mut impl OutlineEmitter,
) {
    nodes[idx].ref_num = ref_num;
    let children = nodes[idx].children.clone();
    for c in children {
        let cref = emitter.reserve_ref();
        set_header_refs(nodes, c, cref, emitter);
    }
}

fn emit_header_descendents(
    nodes: &mut [HeaderNode],
    idx: usize,
    emitter: &mut impl OutlineEmitter,
) {
    let parent_ref = nodes[idx].ref_num;
    let children = nodes[idx].children.clone();
    let mut emitted_total = children.len();
    for (i, &child_idx) in children.iter().enumerate() {
        emit_header_descendents(nodes, child_idx, emitter);
        emitted_total += nodes[child_idx].descendents_emitted;

        let child = &nodes[child_idx];
        let prev_ref = if i > 0 {
            Some(nodes[children[i - 1]].ref_num)
        } else {
            None
        };
        let next_ref = if i + 1 < children.len() {
            Some(nodes[children[i + 1]].ref_num)
        } else {
            None
        };
        let (first_ref, last_ref, count) = if !child.children.is_empty() {
            (
                Some(nodes[*child.children.first().unwrap()].ref_num),
                Some(nodes[*child.children.last().unwrap()].ref_num),
                Some(child.descendents_emitted),
            )
        } else {
            (None, None, None)
        };
        let entry = EmittedOutlineEntry {
            self_ref: child.ref_num,
            title: child.text.clone(),
            dest_page_index: Some(child.location.page_index),
            dest_x: child.location.x,
            dest_y: child.location.y,
            parent_ref,
            se_ref: if child.structure_ref >= 0 {
                Some(child.structure_ref)
            } else {
                None
            },
            prev_ref,
            next_ref,
            first_ref,
            last_ref,
            count,
            se_before_parent: false,
        };
        emitter.emit_outline_entry(&entry);
    }
    nodes[idx].descendents_emitted = emitted_total;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockEmitter {
        next_ref: i32,
        emitted_elems: Vec<(i32, String, Vec<EmittedKid>, Option<String>)>,
        parent_tree_nums: Vec<(i32, i32)>,
        id_tree: Vec<(String, i32)>,
        outline_entries: Vec<EmittedOutlineEntry>,
    }

    impl MockEmitter {
        fn new() -> Self {
            Self {
                next_ref: 10,
                emitted_elems: Vec::new(),
                parent_tree_nums: Vec::new(),
                id_tree: Vec::new(),
                outline_entries: Vec::new(),
            }
        }

        fn alloc_ref(&mut self) -> i32 {
            let r = self.next_ref;
            self.next_ref += 1;
            r
        }
    }

    impl StructTreeEmitter for MockEmitter {
        fn reserve_ref(&mut self) -> i32 {
            self.alloc_ref()
        }
        fn emit_struct_elem(&mut self, elem: &EmittedStructElem<'_>) -> i32 {
            self.emitted_elems.push((
                elem.self_ref,
                elem.struct_type.to_string(),
                elem.kids.clone(),
                elem.id_string.clone(),
            ));
            elem.self_ref
        }
        fn emit_mcid_array(&mut self, _elem_refs: &[i32]) -> i32 {
            self.alloc_ref()
        }
        fn emit_parent_tree(&mut self, nums: &[(i32, i32)]) -> i32 {
            self.parent_tree_nums = nums.to_vec();
            self.alloc_ref()
        }
        fn emit_id_tree(&mut self, sorted_entries: &[(String, i32)]) -> i32 {
            self.id_tree = sorted_entries.to_vec();
            self.alloc_ref()
        }
        fn emit_struct_tree_root(
            &mut self,
            root_ref: i32,
            _root_elem_ref: i32,
            _parent_tree_next_key: i32,
            _parent_tree_ref: i32,
            _id_tree_ref: Option<i32>,
        ) -> i32 {
            root_ref
        }
    }

    impl OutlineEmitter for MockEmitter {
        fn reserve_ref(&mut self) -> i32 {
            self.alloc_ref()
        }
        fn emit_outline_entry(&mut self, entry: &EmittedOutlineEntry) {
            self.outline_entries.push(entry.clone());
        }
        fn emit_outline_root(
            &mut self,
            outline_ref: i32,
            _first_ref: i32,
            _last_ref: i32,
            _count: usize,
        ) -> i32 {
            outline_ref
        }
    }

    #[test]
    fn test_string_from_elem_id() {
        assert_eq!(string_from_elem_id(0), "node00000000");
        assert_eq!(string_from_elem_id(42), "node00000042");
        assert_eq!(string_from_elem_id(12345678), "node12345678");
    }

    #[test]
    fn test_location_accumulate() {
        let mut loc = Location::default();
        assert!(!loc.is_finite());
        loc.accumulate(Location { x: 100.0, y: 200.0, page_index: 1 });
        assert_eq!((loc.x, loc.y, loc.page_index), (100.0, 200.0, 1));
        // Same page: min x, max y (PDF y-up)
        loc.accumulate(Location { x: 50.0, y: 250.0, page_index: 1 });
        assert_eq!((loc.x, loc.y, loc.page_index), (50.0, 250.0, 1));
        // Earlier page wins completely
        loc.accumulate(Location { x: 300.0, y: 10.0, page_index: 0 });
        assert_eq!((loc.x, loc.y, loc.page_index), (300.0, 10.0, 0));
    }

    #[test]
    fn test_struct_tree_emit_and_header_outline() {
        let mut tree = StructTree::new(OutlineMode::StructureElementHeaders);
        let (root_idx, wt_root) = tree.add_elem(None, 1, "Document", b"", b"en-US", &[], false);
        assert!(!wt_root);
        let (_h1_idx, wt_h1) = tree.add_elem(Some(root_idx), 2, "H1", b"", b"", &[], wt_root);
        assert!(wt_h1);
        let (_td_idx, _) = tree.add_elem(Some(root_idx), 3, "TD", b"", b"", &[2], wt_root);

        let mut page_key = -1;
        let (e_h1, m_h1) = tree.create_mark_for_elem_id(2, 0, &mut page_key).unwrap();
        assert_eq!(page_key, 0);
        assert_eq!(tree.mark_mcid(e_h1, m_h1), 0);
        tree.mark_accumulate(e_h1, m_h1, 72.0, 720.0);
        tree.add_struct_elem_title(2, b"Heading One");

        let (e_td, m_td) = tree.create_mark_for_elem_id(3, 0, &mut page_key).unwrap();
        assert_eq!(tree.mark_mcid(e_td, m_td), 1);
        tree.set_content_stream_ref(page_key, PAGE_CONTENT_STREAM_REF);

        let mut emitter = MockEmitter::new();
        let root_ref = tree.emit_struct_tree_root(&mut emitter);
        assert_eq!(root_ref, 10);
        // H1 was referenced by TD's attribute, so it must appear in IDTree!
        assert_eq!(emitter.id_tree.len(), 1);
        assert_eq!(emitter.id_tree[0].0, "node00000002");
        assert_eq!(tree.root_language(), b"en-US");

        let outline_ref = tree.make_outline(&mut emitter);
        assert!(outline_ref >= 0);
        assert_eq!(emitter.outline_entries.len(), 1);
        assert_eq!(emitter.outline_entries[0].title, b"Heading One");
        assert!(!emitter.outline_entries[0].se_before_parent);
    }

    #[test]
    fn test_structelem_outline_and_cycle_safe_used() {
        let mut tree = StructTree::new(OutlineMode::StructureElements);
        let (root_idx, _) = tree.add_elem(None, 1, "Document", b"", b"", &[], false);
        // Mutual attribute cycle between elem 2 and elem 3
        let (_a, _) = tree.add_elem(Some(root_idx), 2, "P", b"Alt A", b"", &[3], false);
        let (_b, _) = tree.add_elem(Some(root_idx), 3, "Link", b"", b"", &[2], false);

        let key = tree.create_struct_parent_key_for_elem_id(3, 0, 50);
        assert_eq!(key, 0);
        assert_eq!(tree.get_content_item_ref(key), 50);

        let mut emitter = MockEmitter::new();
        let root_ref = tree.emit_struct_tree_root(&mut emitter);
        assert!(root_ref >= 0);
        // Both 2 and 3 referenced by attributes -> both in IDTree sorted by elemId
        assert_eq!(emitter.id_tree.len(), 2);
        assert_eq!(emitter.id_tree[0].0, "node00000002");
        assert_eq!(emitter.id_tree[1].0, "node00000003");

        let outline_ref = tree.make_outline(&mut emitter);
        assert!(outline_ref >= 0);
        assert_eq!(emitter.outline_entries.len(), 3);
        assert!(emitter.outline_entries.iter().all(|e| e.se_before_parent));
    }

    #[test]
    fn test_adjust_child_spans_and_mode_page() {
        let mut s0 = ContentSpan::default();
        s0.accumulate_index(ContentIndex { parent_id: 2, mcid: 0 });
        let mut s1 = ContentSpan::default();
        s1.accumulate_index(ContentIndex { parent_id: 1, mcid: 0 });
        let mut spans = [s0, s1];
        adjust_child_spans(&mut spans);
        assert!(spans[0].first() <= spans[1].first());
        assert_eq!(find_mode_page(&[0, 0, 1, 1, 1, 2]), 1);
    }
}
