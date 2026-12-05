//! Safe Rust port of `ParagraphBuilderImpl.cpp` style stack, block range,
//! placeholder insertion, and finalization state machine.

use crate::IndexRange;

/// UTF-8 encoding of U+FFFC (Object Replacement Character) used for inline placeholders.
pub const PLACEHOLDER_UTF8: [u8; 3] = [0xEF, 0xBF, 0xBC];

/// Action returned by `end_run_action`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndRunAction {
    /// Block list is empty; nothing to do.
    None,
    /// Last block has zero length (`start == utf8_len`); pop it.
    PopLast,
    /// Extend last block's `end` to `utf8_len`.
    SetLastEnd(usize),
}

/// Plan for `ParagraphBuilderImpl::addPlaceholder(style, lastOne)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlaceholderAddPlan {
    pub call_end_run_if_needed: bool,
    pub blocks_before: IndexRange,
    pub text_before: IndexRange,
    pub placeholder_start: usize,
    pub emit_placeholder_glyph: bool,
}

/// Decides whether `pushStyle` should start a new styled block (`true`) or continue
/// the existing trailing block (`false`).
#[inline]
pub fn push_style_needs_new_block(
    blocks_empty: bool,
    last_block_end: usize,
    utf8_len: usize,
    same_as_last_style: bool,
) -> bool {
    !( !blocks_empty && last_block_end == utf8_len && same_as_last_style )
}

/// Computes the exact action for `ParagraphBuilderImpl::endRunIfNeeded()`.
#[inline]
pub fn end_run_action(
    blocks_empty: bool,
    last_block_start: usize,
    utf8_len: usize,
) -> EndRunAction {
    if blocks_empty {
        EndRunAction::None
    } else if last_block_start == utf8_len {
        EndRunAction::PopLast
    } else {
        EndRunAction::SetLastEnd(utf8_len)
    }
}

/// Computes the first step of `ParagraphBuilderImpl::addPlaceholder(style, lastOne)`:
/// whether to call `endRunIfNeeded()` first, and after that call (passing the updated
/// `blocks_len`), computes `blocks_before`, `text_before`, and `placeholder_start`.
#[inline]
pub fn placeholder_needs_end_run(utf8_len: usize, last_one: bool) -> bool {
    utf8_len > 0 && !last_one
}

/// Computes `blocks_before`, `text_before`, and whether to push/addText(U+FFFC)/pop.
/// Must be called after `endRunIfNeeded()` if `placeholder_needs_end_run` was true.
#[inline]
pub fn plan_placeholder_ranges(
    utf8_len: usize,
    blocks_len: usize,
    has_prev_placeholder: bool,
    prev_blocks_before_end: usize,
    prev_range_end: usize,
    last_one: bool,
) -> PlaceholderAddPlan {
    let blocks_before_start = if has_prev_placeholder {
        prev_blocks_before_end + 1
    } else {
        0
    };
    let text_before_start = if has_prev_placeholder {
        prev_range_end
    } else {
        0
    };
    PlaceholderAddPlan {
        call_end_run_if_needed: placeholder_needs_end_run(utf8_len, last_one),
        blocks_before: IndexRange::new(blocks_before_start, blocks_len),
        text_before: IndexRange::new(text_before_start, utf8_len),
        placeholder_start: utf8_len,
        emit_placeholder_glyph: !last_one,
    }
}

/// Decides whether `ParagraphBuilderImpl::finalize()` should call `endRunIfNeeded()`.
#[inline]
pub fn finalize_needs_end_run(utf8_len: usize) -> bool {
    utf8_len > 0
}

/// Self-contained safe Rust builder model mirroring `ParagraphBuilderImpl` for verification.
#[derive(Clone, Debug)]
pub struct BuilderModel<S: Clone + PartialEq> {
    pub utf8: Vec<u8>,
    pub default_style: S,
    pub style_stack: Vec<S>,
    pub blocks: Vec<(IndexRange, S)>,
    pub placeholders: Vec<(IndexRange, IndexRange, IndexRange, S)>,
}

impl<S: Clone + PartialEq> BuilderModel<S> {
    pub fn new(default_style: S) -> Self {
        let mut b = Self {
            utf8: Vec::new(),
            default_style,
            style_stack: Vec::new(),
            blocks: Vec::new(),
            placeholders: Vec::new(),
        };
        b.start_styled_block();
        b
    }

    pub fn peek_style(&self) -> &S {
        self.style_stack.last().unwrap_or(&self.default_style)
    }

    pub fn push_style(&mut self, style: S) {
        let needs_new = push_style_needs_new_block(
            self.blocks.is_empty(),
            self.blocks.last().map_or(0, |b| b.0.end),
            self.utf8.len(),
            self.blocks.last().map_or(false, |b| b.1 == style),
        );
        self.style_stack.push(style);
        if needs_new {
            self.start_styled_block();
        }
    }

    pub fn pop(&mut self) {
        self.style_stack.pop();
        self.start_styled_block();
    }

    pub fn add_text(&mut self, bytes: &[u8]) {
        self.utf8.extend_from_slice(bytes);
    }

    pub fn end_run_if_needed(&mut self) {
        let action = end_run_action(
            self.blocks.is_empty(),
            self.blocks.last().map_or(0, |b| b.0.start),
            self.utf8.len(),
        );
        match action {
            EndRunAction::None => {}
            EndRunAction::PopLast => {
                self.blocks.pop();
            }
            EndRunAction::SetLastEnd(end) => {
                if let Some(last) = self.blocks.last_mut() {
                    last.0.end = end;
                }
            }
        }
    }

    pub fn start_styled_block(&mut self) {
        self.end_run_if_needed();
        let pos = self.utf8.len();
        let style = self.peek_style().clone();
        self.blocks.push((IndexRange::new(pos, pos), style));
    }

    pub fn add_placeholder(&mut self, placeholder_style_marker: S, last_one: bool) {
        if placeholder_needs_end_run(self.utf8.len(), last_one) {
            self.end_run_if_needed();
        }
        let (has_prev, prev_b_end, prev_r_end) = match self.placeholders.last() {
            Some((r, b, _, _)) => (true, b.end, r.end),
            None => (false, 0, 0),
        };
        let plan = plan_placeholder_ranges(
            self.utf8.len(),
            self.blocks.len(),
            has_prev,
            prev_b_end,
            prev_r_end,
            last_one,
        );
        let top_style = self.peek_style().clone();
        if plan.emit_placeholder_glyph {
            self.push_style(placeholder_style_marker);
            self.add_text(&PLACEHOLDER_UTF8);
            self.pop();
        }
        let end = self.utf8.len();
        self.placeholders.push((
            IndexRange::new(plan.placeholder_start, end),
            plan.blocks_before,
            plan.text_before,
            top_style,
        ));
    }

    pub fn finalize(&mut self) {
        if finalize_needs_end_run(self.utf8.len()) {
            self.end_run_if_needed();
        }
    }

    pub fn reset(&mut self) {
        self.style_stack.clear();
        self.utf8.clear();
        self.blocks.clear();
        self.placeholders.clear();
        self.start_styled_block();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_push_pop_placeholder_finalize() {
        let mut b = BuilderModel::new(0u32);
        b.push_style(1);
        b.add_text(b"Hello ");
        b.push_style(2);
        b.add_text(b"world");
        b.pop();
        b.add_placeholder(99, false);
        b.add_text(b"!");
        b.finalize();
        b.add_placeholder(99, true);

        // "Hello " [0..6] style 1, "world" [6..11] style 2, U+FFFC [11..14] style 99, "!" [14..15] style 1
        assert_eq!(b.blocks.len(), 4);
        assert_eq!(b.blocks[0], (IndexRange::new(0, 6), 1));
        assert_eq!(b.blocks[1], (IndexRange::new(6, 11), 2));
        assert_eq!(b.blocks[2], (IndexRange::new(11, 14), 99));
        assert_eq!(b.blocks[3], (IndexRange::new(14, 15), 1));

        assert_eq!(b.placeholders.len(), 2);
        // First real placeholder
        assert_eq!(b.placeholders[0].0, IndexRange::new(11, 14));
        assert_eq!(b.placeholders[0].1, IndexRange::new(0, 2));
        assert_eq!(b.placeholders[0].2, IndexRange::new(0, 11));
        assert_eq!(b.placeholders[0].3, 1);
        // Final fake placeholder
        assert_eq!(b.placeholders[1].0, IndexRange::new(15, 15));
        assert_eq!(b.placeholders[1].1, IndexRange::new(3, 4));
        assert_eq!(b.placeholders[1].2, IndexRange::new(14, 15));

        b.reset();
        assert!(b.utf8.is_empty());
        assert_eq!(b.blocks.len(), 1);
        assert_eq!(b.blocks[0], (IndexRange::new(0, 0), 0));
    }

    #[test]
    fn push_same_style_merges() {
        let mut b = BuilderModel::new(0u32);
        b.push_style(1);
        b.add_text(b"a");
        b.end_run_if_needed();
        b.push_style(1);
        // Should continue without starting a new block since last.end == utf8.len() and style == 1
        assert_eq!(b.blocks.len(), 1);
    }
}
