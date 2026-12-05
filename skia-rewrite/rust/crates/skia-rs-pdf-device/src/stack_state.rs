//! Safe Rust port of `src/pdf/SkPDFGraphicStackState.cpp`.

use skia_rs_pdf_core::utils;

/// Matches `SkClipStack::kWideOpenGenID`.
pub const WIDE_OPEN_GEN_ID: u32 = 2;

/// Matches `SkPDFGraphicStackState::kMaxStackDepth`.
pub const MAX_STACK_DEPTH: usize = 2;

/// Clip stack element device-space type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ClipElementType {
    Empty = 0,
    Rect = 1,
    Other = 2,
}

/// Summary of a clip stack element for `is_rect` fast-path evaluation.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct ClipRectElement {
    pub elem_type: i32,
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub is_replace_op: bool,
    pub is_intersect_op: bool,
}

/// Axis-aligned rectangle matching `SkRect`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl Rect {
    pub const ZERO: Self = Self {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    };

    #[inline]
    pub fn is_empty(&self) -> bool {
        !(self.left < self.right && self.top < self.bottom)
    }

    #[inline]
    pub fn intersect(self, other: Self) -> Option<Self> {
        if self.is_empty() || other.is_empty() {
            return None;
        }
        let l = self.left.max(other.left);
        let t = self.top.max(other.top);
        let r = self.right.min(other.right);
        let b = self.bottom.min(other.bottom);
        let res = Self {
            left: l,
            top: t,
            right: r,
            bottom: b,
        };
        if res.is_empty() {
            None
        } else {
            Some(res)
        }
    }
}

/// Exact port of `rect_intersect` in `SkPDFGraphicStackState.cpp`.
#[inline]
pub fn rect_intersect(u: Rect, v: Rect) -> Rect {
    if u.is_empty() || v.is_empty() {
        return Rect::ZERO;
    }
    u.intersect(v).unwrap_or(Rect::ZERO)
}

/// Exact port of `is_rect` in `SkPDFGraphicStackState.cpp`.
/// Tests whether a sequence of clip stack elements (in bottom-to-top order)
/// reduces to a simple rectangle clipped against `bounds`.
pub fn is_simple_rect_clip(elements: &[ClipRectElement], bounds: Rect) -> Option<Rect> {
    let mut current_clip = bounds;
    for el in elements {
        let element_rect = match el.elem_type {
            0 => Rect::ZERO, // kEmpty
            1 => Rect {
                left: el.left,
                top: el.top,
                right: el.right,
                bottom: el.bottom,
            },
            _ => return None,
        };
        if el.is_replace_op {
            current_clip = rect_intersect(bounds, element_rect);
        } else if el.is_intersect_op {
            current_clip = rect_intersect(current_clip, element_rect);
        } else {
            return None;
        }
    }
    Some(current_clip)
}

/// Exact port of `emit_pdf_color` in `SkPDFGraphicStackState.cpp`.
pub fn emit_pdf_color(r: f32, g: f32, b: f32, out: &mut Vec<u8>) {
    let (buf, len) = utils::color_to_decimal_f(r);
    out.extend_from_slice(&buf[..len]);
    out.push(b' ');
    let (buf, len) = utils::color_to_decimal_f(g);
    out.extend_from_slice(&buf[..len]);
    out.push(b' ');
    let (buf, len) = utils::color_to_decimal_f(b);
    out.extend_from_slice(&buf[..len]);
    out.push(b' ');
}

/// Appends the clip operator suffix (`"W* n\n"` for EvenOdd, `"W n\n"` otherwise).
/// `fill_type`: `1` = `SkPathFillType::kEvenOdd`, `0` = `kWinding`.
#[inline]
pub fn append_clip_op_for_fill_type(fill_type: u32, out: &mut Vec<u8>) {
    if fill_type == 1 {
        out.extend_from_slice(b"W* n\n");
    } else {
        out.extend_from_slice(b"W n\n");
    }
}

/// Appends a simple rectangle clip (`<l> <t> <w> <h> re\nW* n\n`).
pub fn append_rect_clip(rect: Rect, out: &mut Vec<u8>) {
    utils::append_rectangle(rect.left, rect.top, rect.right, rect.bottom, out);
    out.extend_from_slice(b"W* n\n");
}

/// Exact representation of `SkPDFGraphicStackState::Entry`.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct StackEntry {
    /// 3x3 row-major matrix `[scaleX, skewX, transX, skewY, scaleY, transY, persp0, persp1, persp2]`.
    pub matrix: [f32; 9],
    pub clip_stack_gen_id: u32,
    pub color: [f32; 4],
    pub text_scale_x: f32,
    pub shader_index: i32,
    pub graphic_state_index: i32,
}

impl Default for StackEntry {
    fn default() -> Self {
        Self {
            matrix: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            clip_stack_gen_id: WIDE_OPEN_GEN_ID,
            color: [f32::NAN, f32::NAN, f32::NAN, f32::NAN],
            text_scale_x: 1.0,
            shader_index: -1,
            graphic_state_index: -1,
        }
    }
}

impl StackEntry {
    #[inline]
    pub fn matrix_is_identity(&self) -> bool {
        matrix_is_identity(&self.matrix)
    }
}

#[inline]
pub fn matrix_is_identity(m: &[f32; 9]) -> bool {
    m[0] == 1.0
        && m[1] == 0.0
        && m[2] == 0.0
        && m[3] == 0.0
        && m[4] == 1.0
        && m[5] == 0.0
        && m[6] == 0.0
        && m[7] == 0.0
        && m[8] == 1.0
}

#[inline]
pub fn matrix_eq(a: &[f32; 9], b: &[f32; 9]) -> bool {
    a[0] == b[0]
        && a[1] == b[1]
        && a[2] == b[2]
        && a[3] == b[3]
        && a[4] == b[4]
        && a[5] == b[5]
        && a[6] == b[6]
        && a[7] == b[7]
        && a[8] == b[8]
}

#[inline]
pub fn matrix_to_affine(m: &[f32; 9]) -> [f32; 6] {
    if m[6] != 0.0 || m[7] != 0.0 || m[8] != 1.0 {
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]
    } else {
        // SkMatrix::asAffine order: [kMScaleX, kMSkewY, kMSkewX, kMScaleY, kMTransX, kMTransY]
        [m[0], m[3], m[1], m[4], m[2], m[5]]
    }
}

/// Exact port of `SkPDFGraphicStackState`.
#[derive(Debug, Clone)]
pub struct GraphicStackState {
    pub entries: [StackEntry; MAX_STACK_DEPTH + 1],
    pub stack_depth: usize,
}

impl Default for GraphicStackState {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphicStackState {
    pub fn new() -> Self {
        Self {
            entries: [StackEntry::default(); MAX_STACK_DEPTH + 1],
            stack_depth: 0,
        }
    }

    #[inline]
    pub fn current_entry(&self) -> &StackEntry {
        &self.entries[self.stack_depth]
    }

    #[inline]
    pub fn current_entry_mut(&mut self) -> &mut StackEntry {
        &mut self.entries[self.stack_depth]
    }

    /// Exact port of `SkPDFGraphicStackState::push`.
    pub fn push(&mut self, out: &mut Vec<u8>) {
        debug_assert!(self.stack_depth < MAX_STACK_DEPTH);
        out.extend_from_slice(b"q\n");
        self.stack_depth += 1;
        self.entries[self.stack_depth] = self.entries[self.stack_depth - 1];
    }

    /// Exact port of `SkPDFGraphicStackState::pop`.
    pub fn pop(&mut self, out: &mut Vec<u8>) {
        debug_assert!(self.stack_depth > 0);
        out.extend_from_slice(b"Q\n");
        self.entries[self.stack_depth] = StackEntry::default();
        self.stack_depth -= 1;
    }

    /// Exact port of `SkPDFGraphicStackState::drainStack`.
    pub fn drain_stack(&mut self, out: &mut Vec<u8>) {
        while self.stack_depth > 0 {
            self.pop(out);
        }
    }

    /// Performs the stack popping/pushing portion of `SkPDFGraphicStackState::updateClip`.
    /// Returns `true` if the caller must now emit the new clip commands into `out`.
    pub fn update_clip_begin(&mut self, clip_stack_gen_id: u32, out: &mut Vec<u8>) -> bool {
        if clip_stack_gen_id == self.current_entry().clip_stack_gen_id {
            return false;
        }
        while self.stack_depth > 0 {
            self.pop(out);
            if clip_stack_gen_id == self.current_entry().clip_stack_gen_id {
                return false;
            }
        }
        debug_assert_eq!(self.current_entry().clip_stack_gen_id, WIDE_OPEN_GEN_ID);
        if clip_stack_gen_id != WIDE_OPEN_GEN_ID {
            self.push(out);
            self.current_entry_mut().clip_stack_gen_id = clip_stack_gen_id;
            return true;
        }
        false
    }

    /// Exact port of `SkPDFGraphicStackState::updateMatrix`.
    pub fn update_matrix(&mut self, matrix: &[f32; 9], out: &mut Vec<u8>) {
        if matrix_eq(matrix, &self.current_entry().matrix) {
            return;
        }
        if !self.current_entry().matrix_is_identity() {
            debug_assert!(self.stack_depth > 0);
            debug_assert_eq!(
                self.entries[self.stack_depth].clip_stack_gen_id,
                self.entries[self.stack_depth - 1].clip_stack_gen_id
            );
            self.pop(out);
            debug_assert!(self.current_entry().matrix_is_identity());
        }
        if matrix_is_identity(matrix) {
            return;
        }
        self.push(out);
        utils::append_transform(matrix_to_affine(matrix), out);
        self.current_entry_mut().matrix = *matrix;
    }

    /// Exact port of `SkPDFGraphicStackState::updateDrawingState`.
    pub fn update_drawing_state(&mut self, state: &StackEntry, out: &mut Vec<u8>) {
        // PDF treats a shader as a color, so we only set one or the other.
        if state.shader_index >= 0 {
            if state.shader_index != self.current_entry().shader_index {
                utils::apply_pattern(state.shader_index, out);
                self.current_entry_mut().shader_index = state.shader_index;
            }
        } else if state.color != self.current_entry().color
            || self.current_entry().shader_index >= 0
        {
            emit_pdf_color(state.color[0], state.color[1], state.color[2], out);
            out.extend_from_slice(b"RG ");
            emit_pdf_color(state.color[0], state.color[1], state.color[2], out);
            out.extend_from_slice(b"rg\n");
            self.current_entry_mut().color = state.color;
            self.current_entry_mut().shader_index = -1;
        }

        if state.graphic_state_index != self.current_entry().graphic_state_index {
            utils::apply_graphic_state(state.graphic_state_index, out);
            self.current_entry_mut().graphic_state_index = state.graphic_state_index;
        }

        if state.text_scale_x != 0.0 && state.text_scale_x != self.current_entry().text_scale_x {
            let pdf_scale = state.text_scale_x * 100.0;
            utils::append_scalar(pdf_scale, out);
            out.extend_from_slice(b" Tz\n");
            self.current_entry_mut().text_scale_x = state.text_scale_x;
        }
    }

    pub fn reset(&mut self) {
        self.entries = [StackEntry::default(); MAX_STACK_DEPTH + 1];
        self.stack_depth = 0;
    }

    pub fn update_matrix_and_drawing_state(
        &mut self,
        matrix: &[f32; 9],
        state: &StackEntry,
        out: &mut Vec<u8>,
    ) {
        self.update_matrix(matrix, out);
        self.update_drawing_state(state, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_push_pop_drain() {
        let mut s = GraphicStackState::new();
        let mut out = Vec::new();
        s.push(&mut out);
        assert_eq!(s.stack_depth, 1);
        s.push(&mut out);
        assert_eq!(s.stack_depth, 2);
        s.drain_stack(&mut out);
        assert_eq!(s.stack_depth, 0);
        assert_eq!(out, b"q\nq\nQ\nQ\n");
    }

    #[test]
    fn test_update_clip_and_matrix_order() {
        let mut s = GraphicStackState::new();
        let mut out = Vec::new();

        // Apply clip gen 5
        assert!(s.update_clip_begin(5, &mut out));
        append_rect_clip(
            Rect {
                left: 0.0,
                top: 0.0,
                right: 100.0,
                bottom: 50.0,
            },
            &mut out,
        );
        assert_eq!(s.stack_depth, 1);

        // Apply translation matrix (10, 20)
        let m1 = [1.0, 0.0, 10.0, 0.0, 1.0, 20.0, 0.0, 0.0, 1.0];
        s.update_matrix(&m1, &mut out);
        assert_eq!(s.stack_depth, 2);

        // Same clip gen 5 is a no-op
        assert!(!s.update_clip_begin(5, &mut out));

        // Update matrix to scale (2, 3) pops previous matrix and pushes new
        let m2 = [2.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 1.0];
        s.update_matrix(&m2, &mut out);
        assert_eq!(s.stack_depth, 2);

        // Reset clip to wide open drains both matrix and clip
        assert!(!s.update_clip_begin(WIDE_OPEN_GEN_ID, &mut out));
        assert_eq!(s.stack_depth, 0);

        let text = String::from_utf8(out).unwrap();
        assert_eq!(
            text,
            "q\n0 0 100 50 re\nW* n\nq\n1 0 0 1 10 20 cm\nQ\nq\n2 0 0 3 0 0 cm\nQ\nQ\n"
        );
    }

    #[test]
    fn test_update_drawing_state_color_shader_gs_text_scale() {
        let mut s = GraphicStackState::new();
        let mut out = Vec::new();

        let mut e = StackEntry::default();
        e.color = [1.0, 0.5, 0.0, 1.0];
        e.graphic_state_index = 4;
        e.text_scale_x = 1.5;
        s.update_drawing_state(&e, &mut out);

        // Repeating same state emits nothing
        let len_after_first = out.len();
        s.update_drawing_state(&e, &mut out);
        assert_eq!(out.len(), len_after_first);

        // Switch to shader 7, keep gs 4, text_scale_x 0 (don't care)
        let mut e2 = e;
        e2.shader_index = 7;
        e2.text_scale_x = 0.0;
        s.update_drawing_state(&e2, &mut out);

        // Switch back to same color -> must re-emit color because shader was active!
        s.update_drawing_state(&e, &mut out);

        let text = String::from_utf8(out).unwrap();
        assert_eq!(
            text,
            "1 .5 0 RG 1 .5 0 rg\n/G4 gs\n150 Tz\n/Pattern CS/Pattern cs/P7 SCN/P7 scn\n1 .5 0 RG 1 .5 0 rg\n"
        );
    }

    #[test]
    fn test_is_simple_rect_clip() {
        let bounds = Rect {
            left: -1.0,
            top: -1.0,
            right: 101.0,
            bottom: 101.0,
        };
        let elems = [
            ClipRectElement {
                elem_type: 1,
                left: 10.0,
                top: 20.0,
                right: 80.0,
                bottom: 90.0,
                is_replace_op: false,
                is_intersect_op: true,
            },
            ClipRectElement {
                elem_type: 1,
                left: 50.0,
                top: 0.0,
                right: 120.0,
                bottom: 60.0,
                is_replace_op: false,
                is_intersect_op: true,
            },
        ];
        assert_eq!(
            is_simple_rect_clip(&elems, bounds),
            Some(Rect {
                left: 50.0,
                top: 20.0,
                right: 80.0,
                bottom: 60.0,
            })
        );
    }
}
