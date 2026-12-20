//! Clip stack diffing and `<clipPath>` emission matching `SkSVGDevice::syncClipStack`.

use crate::paint::emit_rect_attrs_to;
use crate::resource_bucket::{format_clip_id_buf, format_url_ref_buf};
use crate::xml_ops::{XmlEmitter, XmlOpList};

/// Result of diffing the current SVG `<g clip-path="...">` stack against a new `SkClipStack`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipStackDiff {
    /// Number of active `<g>` clip groups to close (pop from top).
    pub pop_count: usize,
    /// First index in the new bottom-to-top element list that must be emitted and pushed.
    pub push_start_index: usize,
}

/// Tracks active clip element generation IDs matching `SkSVGDevice::fClipStack`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ClipStackTracker {
    active_gen_ids: Vec<u32>,
}

impl ClipStackTracker {
    pub const fn new() -> Self {
        Self {
            active_gen_ids: Vec::new(),
        }
    }

    pub fn active_gen_ids(&self) -> &[u32] {
        &self.active_gen_ids
    }

    /// Computes how many active clip groups to pop and which suffix of `new_gen_ids` to push,
    /// updating internal state to match `new_gen_ids`.
    pub fn sync(&mut self, new_gen_ids: &[u32]) -> ClipStackDiff {
        let mut common = 0usize;
        let max_common = self.active_gen_ids.len().min(new_gen_ids.len());
        while common < max_common && self.active_gen_ids[common] == new_gen_ids[common] {
            common += 1;
        }

        let pop_count = self.active_gen_ids.len() - common;
        self.active_gen_ids.truncate(common);
        self.active_gen_ids.extend_from_slice(&new_gen_ids[common..]);

        ClipStackDiff {
            pop_count,
            push_start_index: common,
        }
    }

    pub fn clear(&mut self) {
        self.active_gen_ids.clear();
    }
}

/// Geometry payload for a single `<clipPath>` definition.
#[derive(Debug, Clone, PartialEq)]
pub enum ClipElementKind<'a> {
    Empty,
    Rect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    },
    RRect {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        rx: f32,
        ry: f32,
    },
    Path {
        d: &'a str,
        is_even_odd: bool,
    },
    Shader,
}

/// Zero-alloc `<clipPath id="cl_%x">...</clipPath>` emitter matching `define_clip`.
/// Writes `"url(#cl_%x)"` into `out_url` and returns its byte length.
pub fn emit_clip_path_def_to<E: XmlEmitter>(
    out: &mut E,
    gen_id: u32,
    kind: ClipElementKind<'_>,
    out_url: &mut [u8; 40],
) -> usize {
    let mut cid_buf = [0u8; 32];
    let cid_len = format_clip_id_buf(gen_id, &mut cid_buf);
    let cid = core::str::from_utf8(&cid_buf[..cid_len]).unwrap_or("");

    out.start_element("clipPath");
    out.attr_str_safe("id", cid);

    match kind {
        ClipElementKind::Empty => {
            out.start_element("rect");
            out.end_element();
        }
        ClipElementKind::Rect {
            x,
            y,
            width,
            height,
        } => {
            out.start_element("rect");
            emit_rect_attrs_to(out, x, y, width, height);
            out.end_element();
        }
        ClipElementKind::RRect {
            x,
            y,
            width,
            height,
            rx,
            ry,
        } => {
            out.start_element("rect");
            emit_rect_attrs_to(out, x, y, width, height);
            out.attr_scalar("rx", rx);
            out.attr_scalar("ry", ry);
            out.end_element();
        }
        ClipElementKind::Path { d, is_even_odd } => {
            out.start_element("path");
            out.attr_str("d", d);
            if is_even_odd {
                out.attr_str_safe("clip-rule", "evenodd");
            }
            out.end_element();
        }
        ClipElementKind::Shader => {
            // Shader clip emits an empty <clipPath id="cl_..."/> matching SkSVGDevice.cpp.
        }
    }

    out.end_element();

    format_url_ref_buf(&cid_buf[..cid_len], out_url)
}

/// Emits `<clipPath id="cl_%x">...</clipPath>` matching `define_clip` in `syncClipStack`.
/// Returns `"url(#cl_%x)"` for the subsequent `<g clip-path="...">`.
pub fn emit_clip_path_def_ops(
    ops: &mut XmlOpList,
    gen_id: u32,
    kind: ClipElementKind<'_>,
) -> String {
    let mut url_buf = [0u8; 40];
    let n = emit_clip_path_def_to(ops, gen_id, kind, &mut url_buf);
    String::from_utf8(url_buf[..n].to_vec()).unwrap_or_default()
}
