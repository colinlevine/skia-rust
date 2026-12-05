#![forbid(unsafe_code)]

//! Safe Rust implementation of Skia's `modules/skplaintexteditor` (`P5.12`).
//!
//! Covers all 4 Linux-active source files:
//! - [`string_slice`] (`stringslice.cpp`): 16-byte aligned modifiable byte slice.
//! - [`word_boundaries`] (`word_boundaries.cpp`): UTF-8 word-boundary mask construction and traversal.
//! - [`shape`] (`shape.cpp`): `RunHandler` state machine, line break offsets, glyph cluster
//!   selection boxes, and per-character cursor rectangles.
//! - [`editor`] (`editor.cpp`): `Editor` text storage, UTF-8/line splitting, cursor movement
//!   (`Left`/`Right`/`Up`/`Down`/`Home`/`End`/`WordLeft`/`WordRight`), hit testing,
//!   selection rectangles, copy, insert, and remove.

pub mod editor;
pub mod geometry;
pub mod shape;
pub mod string_slice;
pub mod utf8;
pub mod word_boundaries;

pub use editor::{
    copy_range, compute_line_origins, find_closest_x, find_first_larger, get_location,
    get_position, move_position, plan_remove, selection_rects, EditorState, LineView, Movement,
    RemovePlan, TextLineState, TextPosition,
};
pub use geometry::{IPoint, IRect, Point, Rect, UNSET_RECT};
pub use shape::{
    init_unset_glyph_bounds, selection_box, set_character_bounds, validate_shape_input,
    FontMetrics, RunBufferPrep, RunHandlerState, ShapeResultData,
};
pub use string_slice::{
    compute_insert_plan, insert_in_place, remove_in_place, round_capacity, StringSlice,
    CAPACITY_ALIGN, CAPACITY_ALIGN_BITS,
};
pub use utf8::{
    align_column, align_utf8, count_byte, count_utf8, is_utf8_continuation, next_utf8,
    next_utf8_codepoint_end, prev_utf8, readlines_stripped_ranges, split_lines_with_trailing_empty,
    utf8_byte_type, valid_utf8,
};
pub use word_boundaries::{
    build_word_boundary_mask, compute_utf8_word_boundaries, fill_word_boundary_mask,
    word_left_index, word_right_index,
};

#[cfg(test)]
mod integration_tests {
    use super::*;

    #[test]
    fn empty_editor_edge_cases() {
        let mut ed = EditorState::new();
        assert_eq!(
            ed.move_pos(Movement::Nowhere, TextPosition::default()),
            TextPosition::new(0, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::Left, TextPosition::new(5, 5)),
            TextPosition::new(0, 0)
        );
        assert_eq!(
            ed.move_pos(Movement::Right, TextPosition::new(0, 0)),
            TextPosition::new(0, 0)
        );
        assert_eq!(ed.get_location(TextPosition::new(0, 0)), Rect::ZERO);
        assert_eq!(ed.get_position(IPoint::new(0, 0)), TextPosition::default());
        assert!(ed
            .copy(TextPosition::new(0, 0), TextPosition::new(10, 10))
            .is_empty());
        assert_eq!(
            ed.remove(TextPosition::new(0, 0), TextPosition::new(10, 10)),
            TextPosition::new(0, 0)
        );
        assert!(ed
            .selection_rects(TextPosition::default(), TextPosition::default())
            .is_empty());
    }

    #[test]
    fn get_position_joins_blob_bounds() {
        let mut ed = EditorState::new();
        ed.width = 20;
        let mut line = TextLineState::new(StringSlice::from_str_bytes("abcd"));
        line.cursor_pos = vec![
            Rect::new(0.0, 0.0, 10.0, 15.0),
            Rect::new(10.0, 0.0, 20.0, 15.0),
            Rect::new(20.0, 0.0, 30.0, 15.0),
            Rect::new(30.0, 0.0, 40.0, 15.0),
            Rect::new(40.0, 0.0, 50.0, 15.0),
        ];
        line.height = 15;
        // Blob overflows fWidth=20 up to x=45
        line.blob_bounds_round_out = Some(IRect::new(0, 0, 45, 15));
        ed.lines.push(line);
        ed.layout_origins();

        // Point at x=35 is outside fWidth=20 but inside joined blob bounds
        assert_eq!(ed.get_position(IPoint::new(35, 5)), TextPosition::new(3, 0));
    }

    #[test]
    fn rtl_cluster_order_and_monotonic_line_breaks() {
        // RTL clusters: visual order [2, 0] for 3-byte string "abc"
        let text = b"abc";
        let mut cursors = init_unset_glyph_bounds(3);
        let positions = [Point::new(0.0, 10.0), Point::new(10.0, 10.0)];
        let advances = [10.0, 20.0];
        let clusters = [2u32, 0u32];
        set_character_bounds(
            text,
            3,
            &positions,
            &advances,
            &clusters,
            -10.0,
            2.0,
            &mut cursors,
        );
        // cluster 2 covers byte [2..3] -> box [0..10]
        assert_eq!(cursors[2], Rect::new(0.0, 0.0, 10.0, 12.0));
        // cluster 0 covers bytes [0..2] ("ab") -> split into [10..20] and [20..30]
        assert_eq!(cursors[0], Rect::new(10.0, 0.0, 20.0, 12.0));
        assert_eq!(cursors[1], Rect::new(20.0, 0.0, 30.0, 12.0));

        // Monotonic deduplication on commit_line
        let mut rh = RunHandlerState::new();
        let m = FontMetrics {
            ascent: -10.0,
            descent: 2.0,
            leading: 0.0,
        };
        rh.begin_line();
        rh.run_info(m);
        rh.commit_run_info();
        rh.prepare_run_buffer(1, 0, 3);
        let mut cl = [0u32];
        rh.commit_run_buffer(3, Point::new(10.0, 0.0), &mut cl);
        rh.commit_line();
        // Second empty commit_line at same text_offset must not duplicate offset
        rh.begin_line();
        rh.run_info(m);
        rh.commit_run_info();
        rh.commit_line();
        assert_eq!(rh.line_end_offsets(), &[3]);
        assert!(rh.finish_line_break_offsets().is_empty());
    }

    #[test]
    fn insert_at_unaligned_utf8_offset_aligns_cleanly() {
        let mut ed = EditorState::new();
        ed.insert(TextPosition::new(0, 0), "aé".as_bytes());
        // 'é' occupies bytes 1..3; inserting at unaligned byte 2 aligns to 1
        ed.insert(TextPosition::new(2, 0), b"X");
        assert_eq!(ed.line(0), Some("aXé".as_bytes()));
    }
}
