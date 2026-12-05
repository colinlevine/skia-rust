//! Safe Rust port of `modules/skplaintexteditor/src/editor.cpp`.
//!
//! Provides both:
//! - Zero-copy borrowed-view algorithms (`move_position`, `get_position`, `get_location`,
//!   `copy_range`, `selection_rects`, `compute_line_origins`, `plan_insert`, `plan_remove`)
//!   used across FFI by C++ `SkPlainTextEditor::Editor`.
//! - A complete self-contained [`EditorState`] for pure-Rust text editing and testing.

use std::cmp::Ordering;

use crate::geometry::{IPoint, IRect, Point, Rect, UNSET_RECT};
use crate::string_slice::StringSlice;
use crate::utf8::{
    align_column, count_byte, next_utf8, prev_utf8, split_lines_with_trailing_empty, valid_utf8,
};
use crate::word_boundaries::{word_left_index, word_right_index};

/// Logical text position matching `SkPlainTextEditor::Editor::TextPosition`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextPosition {
    pub text_byte_index: usize,
    pub paragraph_index: usize,
}

impl Default for TextPosition {
    #[inline]
    fn default() -> Self {
        Self {
            text_byte_index: usize::MAX,
            paragraph_index: usize::MAX,
        }
    }
}

impl TextPosition {
    #[inline]
    pub const fn new(text_byte_index: usize, paragraph_index: usize) -> Self {
        Self {
            text_byte_index,
            paragraph_index,
        }
    }
}

impl PartialOrd for TextPosition {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for TextPosition {
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        self.paragraph_index
            .cmp(&other.paragraph_index)
            .then_with(|| self.text_byte_index.cmp(&other.text_byte_index))
    }
}

/// Cursor movement command matching `SkPlainTextEditor::Editor::Movement`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum Movement {
    Nowhere = 0,
    Left = 1,
    Up = 2,
    Right = 3,
    Down = 4,
    Home = 5,
    End = 6,
    WordLeft = 7,
    WordRight = 8,
}

impl Movement {
    pub fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Nowhere),
            1 => Some(Self::Left),
            2 => Some(Self::Up),
            3 => Some(Self::Right),
            4 => Some(Self::Down),
            5 => Some(Self::Home),
            6 => Some(Self::End),
            7 => Some(Self::WordLeft),
            8 => Some(Self::WordRight),
            _ => None,
        }
    }
}

/// Borrowed read-only view of one paragraph (`Editor::TextLine`).
#[derive(Debug, Clone, Copy)]
pub struct LineView<'a> {
    pub text: &'a [u8],
    pub cursor_pos: &'a [Rect],
    pub line_end_offsets: &'a [usize],
    pub word_boundaries: &'a [u8],
    pub origin: IPoint,
    pub blob_bounds_round_out: Option<IRect>,
    pub height: i32,
}

/// Action plan returned by [`plan_remove`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovePlan {
    NoOp {
        result_pos: TextPosition,
    },
    SingleLine {
        paragraph_index: usize,
        offset: usize,
        length: usize,
        result_pos: TextPosition,
    },
    MultiLine {
        start_paragraph: usize,
        start_byte: usize,
        end_paragraph: usize,
        end_byte: usize,
        result_pos: TextPosition,
    },
}

/// Returns the smallest index `i` such that `list[i] > value` (or `list.len()` if none).
/// Matches `find_first_larger` (`std::upper_bound`) in `editor.cpp`.
#[inline]
pub fn find_first_larger(list: &[usize], value: usize) -> usize {
    list.partition_point(|&v| v <= value)
}

/// Finds the index in `b..e` whose `bounds[i].left` is closest to `x`.
/// Matches `find_closest_x` in `editor.cpp`.
pub fn find_closest_x(bounds: &[Rect], x: f32, b: usize, e: usize) -> usize {
    let end = e.min(bounds.len());
    if b >= end {
        return b;
    }
    let mut best_index = b;
    let mut best_diff = (bounds[best_index].left - x).abs();
    for i in (b + 1)..end {
        let d = (bounds[i].left - x).abs();
        if d < best_diff {
            best_diff = d;
            best_index = i;
        }
    }
    best_index
}

/// Implements `Editor::move(Editor::Movement, Editor::TextPosition) const`.
pub fn move_position(lines: &[LineView<'_>], movement: Movement, mut pos: TextPosition) -> TextPosition {
    if lines.is_empty() {
        return TextPosition::new(0, 0);
    }

    // Fix possible bad input values.
    if pos.paragraph_index >= lines.len() {
        pos.paragraph_index = lines.len() - 1;
        pos.text_byte_index = lines[pos.paragraph_index].text.len();
    } else {
        pos.text_byte_index = align_column(lines[pos.paragraph_index].text, pos.text_byte_index);
    }

    match movement {
        Movement::Nowhere => {}
        Movement::Left => {
            if pos.text_byte_index == 0 {
                if pos.paragraph_index > 0 {
                    pos.paragraph_index -= 1;
                    pos.text_byte_index = lines[pos.paragraph_index].text.len();
                }
            } else {
                let text = lines[pos.paragraph_index].text;
                pos.text_byte_index = prev_utf8(text, pos.text_byte_index);
            }
        }
        Movement::Right => {
            if lines[pos.paragraph_index].text.len() == pos.text_byte_index {
                if pos.paragraph_index + 1 < lines.len() {
                    pos.paragraph_index += 1;
                    pos.text_byte_index = 0;
                }
            } else {
                let text = lines[pos.paragraph_index].text;
                pos.text_byte_index = next_utf8(text, pos.text_byte_index);
            }
        }
        Movement::Home => {
            let list = lines[pos.paragraph_index].line_end_offsets;
            let f = find_first_larger(list, pos.text_byte_index);
            pos.text_byte_index = if f > 0 { list[f - 1] } else { 0 };
        }
        Movement::End => {
            let list = lines[pos.paragraph_index].line_end_offsets;
            let f = find_first_larger(list, pos.text_byte_index);
            if f < list.len() {
                pos.text_byte_index = if list[f] > 0 { list[f] - 1 } else { 0 };
            } else {
                pos.text_byte_index = lines[pos.paragraph_index].text.len();
            }
        }
        Movement::Up => {
            let cur_line = &lines[pos.paragraph_index];
            let x = cur_line
                .cursor_pos
                .get(pos.text_byte_index)
                .map_or(0.0, |r| r.left);
            let list = cur_line.line_end_offsets;
            let f = find_first_larger(list, pos.text_byte_index);
            if f > 0 {
                let start = if f == 1 { 0 } else { list[f - 2] };
                pos.text_byte_index = find_closest_x(cur_line.cursor_pos, x, start, list[f - 1]);
            } else if pos.paragraph_index > 0 {
                pos.paragraph_index -= 1;
                let new_line = &lines[pos.paragraph_index];
                let r = new_line.line_end_offsets.len();
                if r > 0 {
                    pos.text_byte_index = find_closest_x(
                        new_line.cursor_pos,
                        x,
                        new_line.line_end_offsets[r - 1],
                        new_line.cursor_pos.len(),
                    );
                } else {
                    pos.text_byte_index =
                        find_closest_x(new_line.cursor_pos, x, 0, new_line.cursor_pos.len());
                }
            }
            pos.text_byte_index =
                align_column(lines[pos.paragraph_index].text, pos.text_byte_index);
        }
        Movement::Down => {
            let cur_line = &lines[pos.paragraph_index];
            let x = cur_line
                .cursor_pos
                .get(pos.text_byte_index)
                .map_or(0.0, |r| r.left);
            let list = cur_line.line_end_offsets;
            let f = find_first_larger(list, pos.text_byte_index);
            if f < list.len() {
                let bounds = cur_line.cursor_pos;
                let end = if f + 1 < list.len() {
                    list[f + 1]
                } else {
                    bounds.len()
                };
                pos.text_byte_index = find_closest_x(bounds, x, list[f], end);
            } else if pos.paragraph_index + 1 < lines.len() {
                pos.paragraph_index += 1;
                let next_line = &lines[pos.paragraph_index];
                let bounds = next_line.cursor_pos;
                let l2 = next_line.line_end_offsets;
                let end = if !l2.is_empty() { l2[0] } else { bounds.len() };
                pos.text_byte_index = find_closest_x(bounds, x, 0, end);
            } else {
                pos.text_byte_index = cur_line.text.len();
            }
            pos.text_byte_index =
                align_column(lines[pos.paragraph_index].text, pos.text_byte_index);
        }
        Movement::WordLeft => {
            if pos.text_byte_index == 0 {
                pos = move_position(lines, Movement::Left, pos);
            } else {
                let words = lines[pos.paragraph_index].word_boundaries;
                pos.text_byte_index = word_left_index(pos.text_byte_index, words);
            }
        }
        Movement::WordRight => {
            let text_len = lines[pos.paragraph_index].text.len();
            if pos.text_byte_index == text_len {
                pos = move_position(lines, Movement::Right, pos);
            } else {
                let words = lines[pos.paragraph_index].word_boundaries;
                pos.text_byte_index = word_right_index(pos.text_byte_index, text_len, words);
            }
        }
    }
    pos
}

/// Implements `Editor::getPosition(SkIPoint)` (assuming `reshapeAll()` has already run).
pub fn get_position(lines: &[LineView<'_>], width: i32, xy: IPoint) -> TextPosition {
    let mut approximate_position = TextPosition::default();
    for (j, line) in lines.iter().enumerate() {
        let bottom = if j + 1 < lines.len() {
            lines[j + 1].origin.y
        } else {
            i32::MAX
        };
        let mut line_rect = IRect::new(0, line.origin.y, width, bottom);
        if let Some(blob_rect) = line.blob_bounds_round_out {
            line_rect.join(blob_rect.offset(line.origin));
        }
        if !line_rect.contains(xy.x, xy.y) {
            continue;
        }
        let pt = Point::from_ipoint(xy.sub(line.origin));
        for (i, &rect) in line.cursor_pos.iter().enumerate() {
            if rect != UNSET_RECT && rect.contains(pt.x, pt.y) {
                return TextPosition::new(i, j);
            }
        }
        let col = if xy.x <= line.origin.x {
            0
        } else {
            line.text.len()
        };
        approximate_position = TextPosition::new(col, j);
    }
    approximate_position
}

/// Implements `Editor::getLocation(TextPosition)` (assuming `reshapeAll()` has already run).
pub fn get_location(lines: &[LineView<'_>], cursor: TextPosition) -> Rect {
    let cursor = move_position(lines, Movement::Nowhere, cursor);
    if !lines.is_empty() {
        let c_line = &lines[cursor.paragraph_index];
        let mut pos = Rect::ZERO;
        if cursor.text_byte_index < c_line.cursor_pos.len() {
            pos = c_line.cursor_pos[cursor.text_byte_index];
        }
        pos.right = pos.left + 1.0;
        pos.left -= 1.0;
        return pos.offset_ipoint(c_line.origin);
    }
    Rect::ZERO
}

/// Computes the byte length (and optionally fills `dst`) for `Editor::copy(pos1, pos2, dst)`.
pub fn copy_range(
    lines: &[LineView<'_>],
    pos1: TextPosition,
    pos2: TextPosition,
    mut dst: Option<&mut [u8]>,
) -> usize {
    let p1 = move_position(lines, Movement::Nowhere, pos1);
    let p2 = move_position(lines, Movement::Nowhere, pos2);
    let start = p1.min(p2);
    let end = p1.max(p2);
    if start == end || start.paragraph_index == lines.len() {
        return 0;
    }

    let mut written = 0usize;
    let mut append = |src: &[u8]| {
        if let Some(buf) = dst.as_deref_mut() {
            let end_idx = written + src.len();
            if end_idx <= buf.len() {
                buf[written..end_idx].copy_from_slice(src);
            }
        }
        written += src.len();
    };

    if start.paragraph_index == end.paragraph_index {
        let str_bytes = lines[start.paragraph_index].text;
        append(&str_bytes[start.text_byte_index..end.text_byte_index]);
        return written;
    }

    let first = lines[start.paragraph_index].text;
    let last = lines[end.paragraph_index].text;
    append(&first[start.text_byte_index..]);
    for line in &lines[(start.paragraph_index + 1)..end.paragraph_index] {
        append(b"\n");
        append(line.text);
    }
    append(b"\n");
    append(&last[..end.text_byte_index]);
    written
}

/// Computes the selection highlight rectangles for `Editor::paint`.
pub fn selection_rects(
    lines: &[LineView<'_>],
    sel_begin: TextPosition,
    sel_end: TextPosition,
) -> Vec<Rect> {
    let mut out = Vec::new();
    let mut pos = sel_begin.min(sel_end);
    let end = sel_begin.max(sel_end);
    while pos < end {
        if pos.paragraph_index >= lines.len() {
            break;
        }
        let l = &lines[pos.paragraph_index];
        if pos.text_byte_index < l.cursor_pos.len() {
            out.push(l.cursor_pos[pos.text_byte_index].offset_ipoint(l.origin));
        }
        let next = move_position(lines, Movement::Right, pos);
        if next <= pos {
            break;
        }
        pos = next;
    }
    out
}

/// Computes vertical line origins and total document height for `Editor::reshapeAll()`.
pub fn compute_line_origins(heights: &[i32]) -> (Vec<IPoint>, i32) {
    let mut origins = Vec::with_capacity(heights.len());
    let mut y = 0i32;
    for &h in heights {
        origins.push(IPoint::new(0, y));
        y = y.wrapping_add(h);
    }
    (origins, y)
}

/// Plans `Editor::remove(pos1, pos2)`.
pub fn plan_remove(lines: &[LineView<'_>], pos1: TextPosition, pos2: TextPosition) -> RemovePlan {
    let p1 = move_position(lines, Movement::Nowhere, pos1);
    let p2 = move_position(lines, Movement::Nowhere, pos2);
    let start = p1.min(p2);
    let end = p1.max(p2);
    if start == end || start.paragraph_index == lines.len() {
        return RemovePlan::NoOp { result_pos: start };
    }
    if start.paragraph_index == end.paragraph_index {
        RemovePlan::SingleLine {
            paragraph_index: start.paragraph_index,
            offset: start.text_byte_index,
            length: end.text_byte_index - start.text_byte_index,
            result_pos: start,
        }
    } else {
        RemovePlan::MultiLine {
            start_paragraph: start.paragraph_index,
            start_byte: start.text_byte_index,
            end_paragraph: end.paragraph_index,
            end_byte: end.text_byte_index,
            result_pos: start,
        }
    }
}

/// Pure-Rust paragraph state matching `Editor::TextLine`.
#[derive(Debug, Clone, Default)]
pub struct TextLineState {
    pub text: StringSlice,
    pub cursor_pos: Vec<Rect>,
    pub line_end_offsets: Vec<usize>,
    pub word_boundaries: Vec<u8>,
    pub origin: IPoint,
    pub blob_bounds_round_out: Option<IRect>,
    pub height: i32,
    pub shaped: bool,
}

impl TextLineState {
    pub fn new(text: StringSlice) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }

    pub fn mark_dirty(&mut self) {
        self.shaped = false;
        self.word_boundaries.clear();
        self.blob_bounds_round_out = None;
    }

    pub fn as_view(&self) -> LineView<'_> {
        LineView {
            text: self.text.as_bytes(),
            cursor_pos: &self.cursor_pos,
            line_end_offsets: &self.line_end_offsets,
            word_boundaries: &self.word_boundaries,
            origin: self.origin,
            blob_bounds_round_out: self.blob_bounds_round_out,
            height: self.height,
        }
    }
}

/// Complete pure-Rust editor state matching `SkPlainTextEditor::Editor`.
#[derive(Debug, Default)]
pub struct EditorState {
    pub lines: Vec<TextLineState>,
    pub width: i32,
    pub height: i32,
    pub needs_reshape: bool,
}

impl EditorState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_width(&mut self, w: i32) {
        if self.width != w {
            self.width = w;
            self.needs_reshape = true;
            for l in &mut self.lines {
                l.mark_dirty();
            }
        }
    }

    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, i: usize) -> Option<&[u8]> {
        self.lines.get(i).map(|l| l.text.as_bytes())
    }

    fn views(&self) -> Vec<LineView<'_>> {
        self.lines.iter().map(TextLineState::as_view).collect()
    }

    pub fn move_pos(&self, movement: Movement, pos: TextPosition) -> TextPosition {
        let views = self.views();
        move_position(&views, movement, pos)
    }

    pub fn get_position(&self, xy: IPoint) -> TextPosition {
        let views = self.views();
        get_position(&views, self.width, xy)
    }

    pub fn get_location(&self, cursor: TextPosition) -> Rect {
        let views = self.views();
        get_location(&views, cursor)
    }

    pub fn insert(&mut self, pos: TextPosition, utf8_text: &[u8]) -> TextPosition {
        if !valid_utf8(utf8_text) || utf8_text.is_empty() {
            return pos;
        }
        let pos = self.move_pos(Movement::Nowhere, pos);
        self.needs_reshape = true;
        if pos.paragraph_index < self.lines.len() {
            let line = &mut self.lines[pos.paragraph_index];
            line.text
                .insert(pos.text_byte_index, Some(utf8_text), utf8_text.len());
            line.mark_dirty();
        } else {
            debug_assert_eq!(pos.paragraph_index, self.lines.len());
            debug_assert_eq!(pos.text_byte_index, 0);
            self.lines
                .push(TextLineState::new(StringSlice::from_bytes(utf8_text)));
        }
        let new_pos = TextPosition::new(pos.text_byte_index + utf8_text.len(), pos.paragraph_index);
        let newline_count = count_byte(self.lines[new_pos.paragraph_index].text.as_bytes(), b'\n');
        if newline_count > 0 {
            let src = self.lines[new_pos.paragraph_index].text.take();
            let ranges = split_lines_with_trailing_empty(src.as_bytes());
            let insert_at = new_pos.paragraph_index + 1;
            self.lines.splice(
                insert_at..insert_at,
                (0..newline_count).map(|_| TextLineState::default()),
            );
            for (i, (start, len)) in ranges.into_iter().enumerate() {
                self.lines[new_pos.paragraph_index + i].text =
                    StringSlice::from_bytes(&src.as_bytes()[start..start + len]);
            }
        }
        new_pos
    }

    pub fn remove(&mut self, pos1: TextPosition, pos2: TextPosition) -> TextPosition {
        let plan = {
            let views = self.views();
            plan_remove(&views, pos1, pos2)
        };
        match plan {
            RemovePlan::NoOp { result_pos } => result_pos,
            RemovePlan::SingleLine {
                paragraph_index,
                offset,
                length,
                result_pos,
            } => {
                self.needs_reshape = true;
                self.lines[paragraph_index].text.remove(offset, length);
                self.lines[paragraph_index].mark_dirty();
                result_pos
            }
            RemovePlan::MultiLine {
                start_paragraph,
                start_byte,
                end_paragraph,
                end_byte,
                result_pos,
            } => {
                self.needs_reshape = true;
                let tail = self.lines[end_paragraph].text.as_bytes()[end_byte..].to_vec();
                let line = &mut self.lines[start_paragraph];
                let old_len = line.text.len();
                line.text.remove(start_byte, old_len - start_byte);
                line.text.insert(start_byte, Some(&tail), tail.len());
                line.mark_dirty();
                self.lines.drain((start_paragraph + 1)..=end_paragraph);
                result_pos
            }
        }
    }

    pub fn copy(&self, pos1: TextPosition, pos2: TextPosition) -> Vec<u8> {
        let views = self.views();
        let size = copy_range(&views, pos1, pos2, None);
        let mut out = vec![0u8; size];
        copy_range(&views, pos1, pos2, Some(&mut out));
        out
    }

    pub fn selection_rects(&self, sel_begin: TextPosition, sel_end: TextPosition) -> Vec<Rect> {
        let views = self.views();
        selection_rects(&views, sel_begin, sel_end)
    }

    /// Assigns vertical line origins from line heights and updates total height.
    pub fn layout_origins(&mut self) {
        let heights: Vec<i32> = self.lines.iter().map(|l| l.height).collect();
        let (origins, total_height) = compute_line_origins(&heights);
        for (line, origin) in self.lines.iter_mut().zip(origins) {
            line.origin = origin;
        }
        self.height = total_height;
        self.needs_reshape = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_mock_shaped_line(
        text: &str,
        char_width: f32,
        line_height: i32,
        wraps: &[usize],
        words: &[usize],
    ) -> TextLineState {
        let bytes = text.as_bytes();
        let mut cursor_pos = vec![UNSET_RECT; bytes.len() + 1];
        let mut line_idx = 0usize;
        let mut x = 0.0f32;
        let mut i = 0usize;
        while i < bytes.len() {
            if wraps.contains(&i) {
                line_idx += 1;
                x = 0.0;
            }
            let top = (line_idx as i32 * line_height) as f32;
            cursor_pos[i] = Rect::new(x, top, x + char_width, top + line_height as f32);
            x += char_width;
            i = next_utf8(bytes, i);
        }
        let final_top = (line_idx as i32 * line_height) as f32;
        cursor_pos[bytes.len()] = Rect::new(x, final_top, x + char_width, final_top + line_height as f32);

        let mut word_boundaries = vec![0u8; bytes.len()];
        for &w in words {
            if w < word_boundaries.len() {
                word_boundaries[w] = 1;
            }
        }
        TextLineState {
            text: StringSlice::from_bytes(bytes),
            cursor_pos,
            line_end_offsets: wraps.to_vec(),
            word_boundaries,
            origin: IPoint::ZERO,
            blob_bounds_round_out: None,
            height: ((line_idx + 1) as i32) * line_height,
            shaped: true,
        }
    }

    #[test]
    fn insert_newlines_remove_and_copy() {
        let mut ed = EditorState::new();
        // Invalid UTF-8 rejected
        let p = ed.insert(TextPosition::new(0, 0), &[0xFF, 0xFE]);
        assert_eq!(ed.line_count(), 0);
        assert_eq!(p, TextPosition::new(0, 0));

        // Insert multi-line text
        let p = ed.insert(TextPosition::new(0, 0), b"hello\nworld\nrust");
        assert_eq!(p, TextPosition::new(16, 0));
        assert_eq!(ed.line_count(), 3);
        assert_eq!(ed.line(0), Some(&b"hello"[..]));
        assert_eq!(ed.line(1), Some(&b"world"[..]));
        assert_eq!(ed.line(2), Some(&b"rust"[..]));

        // Copy across all 3 paragraphs (reversed endpoints test ordering too)
        let copied = ed.copy(TextPosition::new(2, 2), TextPosition::new(2, 0));
        assert_eq!(copied, b"llo\nworld\nru");

        // Remove across lines merges first and last paragraph
        let after = ed.remove(TextPosition::new(2, 0), TextPosition::new(2, 2));
        assert_eq!(after, TextPosition::new(2, 0));
        assert_eq!(ed.line_count(), 1);
        assert_eq!(ed.line(0), Some(&b"hest"[..]));

        // Trailing newline creates trailing empty paragraph
        ed.insert(TextPosition::new(4, 0), b"\n");
        assert_eq!(ed.line_count(), 2);
        assert_eq!(ed.line(0), Some(&b"hest"[..]));
        assert_eq!(ed.line(1), Some(&b""[..]));
    }

    #[test]
    fn cursor_movement_left_right_utf8_home_end_up_down_words() {
        let mut ed = EditorState::new();
        ed.width = 200;
        // Paragraph 0 wraps at byte offset 6: "hello " | "world"
        ed.lines.push(make_mock_shaped_line(
            "hello world",
            10.0,
            20,
            &[6],
            &[0, 5, 6],
        ));
        // Paragraph 1 has UTF-8: "aé中" (bytes: a=0, é=1..3, 中=3..6)
        ed.lines.push(make_mock_shaped_line(
            "aé中",
            10.0,
            20,
            &[],
            &[0, 1, 3],
        ));
        ed.layout_origins();
        assert_eq!(ed.height, 60);
        assert_eq!(ed.lines[0].origin, IPoint::new(0, 0));
        assert_eq!(ed.lines[1].origin, IPoint::new(0, 40));

        // UTF-8 Right/Left on paragraph 1
        assert_eq!(
            ed.move_pos(Movement::Right, TextPosition::new(0, 1)),
            TextPosition::new(1, 1)
        );
        assert_eq!(
            ed.move_pos(Movement::Right, TextPosition::new(1, 1)),
            TextPosition::new(3, 1)
        );
        assert_eq!(
            ed.move_pos(Movement::Right, TextPosition::new(3, 1)),
            TextPosition::new(6, 1)
        );
        assert_eq!(
            ed.move_pos(Movement::Left, TextPosition::new(6, 1)),
            TextPosition::new(3, 1)
        );
        assert_eq!(
            ed.move_pos(Movement::Left, TextPosition::new(3, 1)),
            TextPosition::new(1, 1)
        );
        // Crossing paragraph boundary left
        assert_eq!(
            ed.move_pos(Movement::Left, TextPosition::new(0, 1)),
            TextPosition::new(11, 0)
        );
        // Crossing paragraph boundary right
        assert_eq!(
            ed.move_pos(Movement::Right, TextPosition::new(11, 0)),
            TextPosition::new(0, 1)
        );

        // Home/End with wrapped line [6]
        assert_eq!(
            ed.move_pos(Movement::Home, TextPosition::new(3, 0)),
            TextPosition::new(0, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::End, TextPosition::new(3, 0)),
            TextPosition::new(5, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::Home, TextPosition::new(8, 0)),
            TextPosition::new(6, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::End, TextPosition::new(8, 0)),
            TextPosition::new(11, 0)
        );

        // Down from (2, 0) [x=20 on subline 0] -> subline 1 at offset 8 [x=20]
        assert_eq!(
            ed.move_pos(Movement::Down, TextPosition::new(2, 0)),
            TextPosition::new(8, 0)
        );
        // Down from (8, 0) [x=20 on subline 1] -> paragraph 1 at '中' (byte 3, x=20)
        assert_eq!(
            ed.move_pos(Movement::Down, TextPosition::new(8, 0)),
            TextPosition::new(3, 1)
        );
        // Up from (3, 1) [x=20] -> paragraph 0 subline 1 at byte 8 [x=20]
        assert_eq!(
            ed.move_pos(Movement::Up, TextPosition::new(3, 1)),
            TextPosition::new(8, 0)
        );
        // Up from (8, 0) -> paragraph 0 subline 0 at byte 2
        assert_eq!(
            ed.move_pos(Movement::Up, TextPosition::new(8, 0)),
            TextPosition::new(2, 0)
        );

        // WordRight / WordLeft
        assert_eq!(
            ed.move_pos(Movement::WordRight, TextPosition::new(0, 0)),
            TextPosition::new(5, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::WordRight, TextPosition::new(5, 0)),
            TextPosition::new(6, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::WordRight, TextPosition::new(6, 0)),
            TextPosition::new(11, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::WordRight, TextPosition::new(11, 0)),
            TextPosition::new(0, 1)
        );
        assert_eq!(
            ed.move_pos(Movement::WordLeft, TextPosition::new(0, 1)),
            TextPosition::new(11, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::WordLeft, TextPosition::new(11, 0)),
            TextPosition::new(6, 0)
        );
    }

    #[test]
    fn get_position_get_location_and_selection_rects() {
        let mut ed = EditorState::new();
        ed.width = 100;
        ed.lines
            .push(make_mock_shaped_line("abc", 10.0, 20, &[], &[0]));
        ed.lines
            .push(make_mock_shaped_line("de", 10.0, 20, &[], &[0]));
        ed.layout_origins();

        // Hit 'b' at (15, 5)
        assert_eq!(ed.get_position(IPoint::new(15, 5)), TextPosition::new(1, 0));
        // Hit 'e' on second line at (15, 25)
        assert_eq!(ed.get_position(IPoint::new(15, 25)), TextPosition::new(1, 1));
        // Hit to the right of 'e' on second line -> approximate end of line
        assert_eq!(ed.get_position(IPoint::new(80, 25)), TextPosition::new(2, 1));
        // Hit outside all lines -> default unset TextPosition
        assert_eq!(ed.get_position(IPoint::new(-5, -5)), TextPosition::default());

        // Cursor location at (1, 1) has left=10, top=0, bottom=20 shifted by origin (0, 20)
        // with 2px width [left-1, left+1] = [9, 11]
        assert_eq!(
            ed.get_location(TextPosition::new(1, 1)),
            Rect::new(9.0, 20.0, 11.0, 40.0)
        );

        // Selection from (1, 0) to (1, 1) covers 'b'(1,0), 'c'(2,0), eol(3,0), 'd'(0,1)
        let rects = ed.selection_rects(TextPosition::new(1, 0), TextPosition::new(1, 1));
        assert_eq!(rects.len(), 4);
        assert_eq!(rects[0], Rect::new(10.0, 0.0, 20.0, 20.0));
        assert_eq!(rects[3], Rect::new(0.0, 20.0, 10.0, 40.0));
    }
}
