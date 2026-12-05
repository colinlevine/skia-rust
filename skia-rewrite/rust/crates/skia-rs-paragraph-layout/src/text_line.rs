//! Safe Rust port of `TextLine.cpp`: visual run ordering & shift initialization,
//! alignment & justification, ellipsis & soft-hyphen placement, `measureTextInsideOneRun`,
//! style-run grouping, `getRectsForRange`, `getRectsForPlaceholders`,
//! `getGlyphPositionAtCoordinate`, and `getMetrics`.

use crate::code_unit_flags;
use crate::paragraph::{
    count_surrounding_graphemes, find_next_glyph_cluster_boundary, find_next_grapheme_boundary,
    find_previous_glyph_cluster_boundary, find_previous_grapheme_boundary,
};
use crate::run::{
    cluster_size_from_char, cluster_size_to_char, run_calculate_width, run_position_x,
};
use crate::{
    compare_round, count_utf8, cpp_max_f32, cpp_min_f32, little_round_line, nearly_equal,
    nearly_zero, next_utf8, sk_scalar_floor_to_int, sk_scalar_nearly_equal, sk_scalar_nearly_zero,
    text_adjustment, Affinity, IndexRange, LineMetricStyle, LineMetricsInternal, Point, Rect,
    RectHeightStyle, RectWidthStyle, StyleType, TextAlign, TextDirection, EMPTY_INDEX, EMPTY_TEXT,
    SCALAR_NEARLY_ZERO,
};

/// Result of `TextLine::measureTextInsideOneRun`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipContextData {
    pub run_index: usize,
    /// `true` if `run` refers to the line's ellipsis/hyphen affix run rather than `runs[run_index]`.
    pub is_affix_run: bool,
    pub pos: usize,
    pub size: usize,
    pub text_shift: f32,
    pub clip: Rect,
    pub excluded_trailing_spaces: f32,
    pub clipping_needed: bool,
}

/// Output box from `getRectsForRange` / `getRectsForPlaceholders`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextBoxData {
    pub rect: Rect,
    pub direction: TextDirection,
}

/// Output of `getGlyphPositionAtCoordinate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PositionWithAffinityData {
    pub position: i32,
    pub affinity: Affinity,
}

/// Run metadata view used by `TextLine` algorithms.
#[derive(Clone, Copy, Debug)]
pub struct LineRunView<'a> {
    pub index: usize,
    pub text_range: IndexRange,
    pub cluster_range: IndexRange,
    pub cluster_start: usize,
    pub size: usize,
    pub advance: Point,
    pub offset: Point,
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub correct_ascent: f32,
    pub correct_descent: f32,
    pub correct_leading: f32,
    pub height_multiplier: f32,
    pub baseline_shift: f32,
    pub bidi_level: u8,
    pub is_ellipsis: bool,
    pub is_placeholder: bool,
    pub is_cursive_script: bool,
    pub positions: &'a [Point],
    pub just_shifts: &'a [Point],
    pub cluster_indexes: &'a [u32],
}

impl<'a> LineRunView<'a> {
    #[inline]
    pub fn left_to_right(&self) -> bool {
        self.bidi_level % 2 == 0
    }

    #[inline]
    pub fn text_direction(&self) -> TextDirection {
        if self.left_to_right() {
            TextDirection::Ltr
        } else {
            TextDirection::Rtl
        }
    }

    #[inline]
    pub fn effective_ascent(&self) -> f32 {
        self.ascent + self.baseline_shift
    }

    #[inline]
    pub fn effective_descent(&self) -> f32 {
        self.descent + self.baseline_shift
    }

    #[inline]
    pub fn effective_correct_ascent(&self) -> f32 {
        self.correct_ascent + self.baseline_shift
    }

    #[inline]
    pub fn effective_correct_descent(&self) -> f32 {
        self.correct_descent + self.baseline_shift
    }

    #[inline]
    pub fn calculate_height(
        &self,
        ascent_style: LineMetricStyle,
        descent_style: LineMetricStyle,
    ) -> f32 {
        let a = if ascent_style == LineMetricStyle::Typographic {
            self.effective_ascent()
        } else {
            self.effective_correct_ascent()
        };
        let d = if descent_style == LineMetricStyle::Typographic {
            self.effective_descent()
        } else {
            self.effective_correct_descent()
        };
        d - a
    }

    #[inline]
    pub fn position_x(&self, pos: usize) -> f32 {
        run_position_x(self.positions, Some(self.just_shifts), pos)
    }

    #[inline]
    pub fn calculate_width(&self, start: usize, end: usize) -> f32 {
        run_calculate_width(self.positions, Some(self.just_shifts), start, end)
    }

    #[inline]
    pub fn global_cluster_index(&self, pos: usize) -> usize {
        self.cluster_start + (self.cluster_indexes[pos] as usize)
    }
}

/// Cluster metadata view used by `TextLine` algorithms.
#[derive(Clone, Copy, Debug)]
pub struct LineClusterView {
    pub run_index: usize,
    pub text_range: IndexRange,
    pub start_pos: usize,
    pub end_pos: usize,
    pub width: f32,
    pub half_letter_spacing: f32,
    pub is_whitespace_break: bool,
    pub is_hard_break: bool,
    pub is_ideographic: bool,
    pub is_soft_hyphen: bool,
    pub is_zero_width_default_ignorable: bool,
}

/// Line state snapshot passed into `TextLine` functions.
#[derive(Clone, Copy, Debug)]
pub struct TextLineView<'a> {
    pub block_range: IndexRange,
    pub text_excluding_spaces: IndexRange,
    pub text: IndexRange,
    pub text_including_newlines: IndexRange,
    pub cluster_range: IndexRange,
    pub ghost_cluster_range: IndexRange,
    pub runs_in_visual_order: &'a [usize],
    pub advance: Point,
    pub offset: Point,
    pub shift: f32,
    pub width_with_spaces: f32,
    pub ellipsis_run: Option<LineRunView<'a>>,
    pub hyphen_run: Option<LineRunView<'a>>,
    pub sizes: LineMetricsInternal,
    pub max_run_metrics: LineMetricsInternal,
    pub ascent_style: LineMetricStyle,
    pub descent_style: LineMetricStyle,
    pub is_first_line: bool,
    pub is_last_line: bool,
    pub para_direction: TextDirection,
    pub para_align: TextAlign,
    pub apply_rounding_hack: bool,
    pub strut_enabled: bool,
    pub strut_font_size: f32,
    pub strut_metrics: LineMetricsInternal,
    pub max_width_with_trailing_spaces: f32,
    pub total_clusters_len: usize,
}

impl<'a> TextLineView<'a> {
    #[inline]
    pub fn width(&self) -> f32 {
        self.advance.x
            + self.ellipsis_run.map_or(0.0_f32, |r| r.advance.x)
            + self.hyphen_run.map_or(0.0_f32, |r| r.advance.x)
    }

    #[inline]
    pub fn height(&self) -> f32 {
        self.advance.y
    }

    #[inline]
    pub fn spaces_width(&self) -> f32 {
        self.width_with_spaces - self.width()
    }

    #[inline]
    pub fn effective_offset(&self) -> Point {
        Point::new(self.offset.x + self.shift, self.offset.y)
    }

    #[inline]
    pub fn baseline(&self) -> f32 {
        self.sizes.baseline()
    }
}

/// Matches `correctedBaseline = SkScalarFloorToScalar(baseline + baselineShift + 0.5)`.
#[inline]
pub fn corrected_baseline(line_baseline: f32, baseline_shift: f32) -> f32 {
    (((line_baseline + baseline_shift) as f64) + 0.5_f64).floor() as f32
}

/// Matches `TextLine::extendHeight`.
#[inline]
pub fn extend_height(clip: Rect, max_run_metrics_height: f32, line_height: f32) -> Rect {
    let mut r = clip;
    r.bottom += cpp_max_f32(max_run_metrics_height - line_height, 0.0_f32);
    r
}

/// Matches `TextLine::endsWithHardLineBreak()`.
#[inline]
pub fn ends_with_hard_line_break(
    ghost_cluster_range: IndexRange,
    last_ghost_is_hard_break: bool,
    has_ellipsis: bool,
    total_clusters_len: usize,
) -> bool {
    (ghost_cluster_range.width() > 0 && last_ghost_is_hard_break)
        || has_ellipsis
        || ghost_cluster_range.end == total_clusters_len.saturating_sub(1)
}

/// Output of `init_text_line` (for `TextLine::TextLine(...)`).
#[derive(Clone, Debug)]
pub struct TextLineInitResult {
    pub runs_in_visual_order: Vec<usize>,
    pub max_run_metrics: LineMetricsInternal,
    pub shift: f32,
}

/// Computes `fRunsInVisualOrder`, `fMaxRunMetrics`, and `fShift` for `TextLine::TextLine`.
/// `runs` covers `[first_run_index ..= end_run_index]` (indexed by `ri - first_run_index`),
/// and `clusters` covers `ghost_cluster_range` (indexed by `ci - cluster_base`).
pub fn init_text_line(
    first_run_index: usize,
    cluster_base: usize,
    logical_order: &[i32],
    runs: &[LineRunView<'_>],
    clusters: &[LineClusterView],
    cluster_range: IndexRange,
    ghost_cluster_range: IndexRange,
) -> TextLineInitResult {
    let mut max_run_metrics = LineMetricsInternal::default();
    for run in runs {
        max_run_metrics.add_other(LineMetricsInternal::from_adl(
            run.effective_correct_ascent(),
            run.effective_correct_descent(),
            run.leading,
        ));
    }

    let mut runs_in_visual_order = Vec::with_capacity(logical_order.len());
    for &idx in logical_order {
        runs_in_visual_order.push(first_run_index + (idx as usize));
    }

    let mut shift = 0.0_f32;
    if ghost_cluster_range.end > ghost_cluster_range.start {
        for ci in ghost_cluster_range.start..ghost_cluster_range.end {
            let c = &clusters[ci - cluster_base];
            let r = &runs[c.run_index - first_run_index];
            if !r.is_placeholder && !r.is_cursive_script && !c.is_zero_width_default_ignorable {
                shift += c.half_letter_spacing;
                break;
            }
        }
    }

    if shift > 0.0_f32 {
        for &ri in runs_in_visual_order.iter().rev() {
            let run = &runs[ri - first_run_index];
            let in_line = run.cluster_range.intersected(cluster_range);
            if run.is_placeholder {
                continue;
            }
            let mut right: Option<&LineClusterView> = None;
            let w = in_line.width();
            for i in 0..w {
                let ci = if run.left_to_right() {
                    in_line.end - 1 - i
                } else {
                    in_line.start + i
                };
                if !clusters[ci - cluster_base].is_zero_width_default_ignorable {
                    right = Some(&clusters[ci - cluster_base]);
                    break;
                }
            }
            if let Some(rc) = right {
                shift = cpp_min_f32(shift, cpp_max_f32(rc.half_letter_spacing, 0.0_f32));
                break;
            }
        }
    }

    TextLineInitResult {
        runs_in_visual_order,
        max_run_metrics,
        shift,
    }
}

/// Action returned by `plan_format_line`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FormatAction {
    Noop,
    SetShift(f32),
    Justify,
}

/// Matches `TextLine::format(TextAlign align, SkScalar maxWidth)`.
#[inline]
pub fn plan_format_line(
    align: TextAlign,
    max_width: f32,
    line_width: f32,
    ends_with_hard_break: bool,
    para_direction: TextDirection,
) -> FormatAction {
    let delta = max_width - line_width;
    if delta <= 0.0_f32 {
        return FormatAction::Noop;
    }
    match align {
        TextAlign::Justify => {
            if !ends_with_hard_break {
                FormatAction::Justify
            } else if para_direction == TextDirection::Rtl {
                FormatAction::SetShift(delta)
            } else {
                FormatAction::Noop
            }
        }
        TextAlign::Right => FormatAction::SetShift(delta),
        TextAlign::Center => FormatAction::SetShift(delta / 2.0_f32),
        _ => FormatAction::Noop,
    }
}

/// Matches `TextLine::iterateThroughClustersInGlyphsOrder`.
/// `runs` starts at `run_base` (indexed by `r_idx - run_base`).
pub fn iterate_clusters_in_glyphs_order(
    runs_in_visual_order: &[usize],
    run_base: usize,
    runs: &[LineRunView<'_>],
    cluster_range: IndexRange,
    ghost_cluster_range: IndexRange,
    reversed: bool,
    include_ghosts: bool,
    mut visitor: impl FnMut(usize, usize, bool) -> bool,
) {
    let mut seq_index = 0usize;
    let run_count = runs_in_visual_order.len();
    for ri_step in 0..run_count {
        let r_idx = if !reversed {
            runs_in_visual_order[ri_step]
        } else {
            runs_in_visual_order[run_count - 1 - ri_step]
        };
        let run = &runs[r_idx - run_base];
        let mut trimmed_range = cluster_range.intersection(run.cluster_range);
        let trailed_range = ghost_cluster_range.intersection(run.cluster_range);
        if trailed_range.start >= trailed_range.end {
            continue;
        }
        trimmed_range.end = trimmed_range.end.max(trimmed_range.start);

        let forward = reversed != run.left_to_right();
        let count = trailed_range.end - trailed_range.start;
        for step in 0..count {
            let ci = if forward {
                trailed_range.start + step
            } else {
                trailed_range.end - 1 - step
            };
            let ghost = ci >= trimmed_range.end;
            if !include_ghosts && ghost {
                continue;
            }
            let cur_seq = seq_index;
            seq_index += 1;
            if !visitor(ci, cur_seq, ghost) {
                return;
            }
        }
    }
}

/// One justification shift assignment matching `TextLine::shiftCluster`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClusterShiftOp {
    pub run_index: usize,
    pub start_pos: usize,
    pub end_pos_inclusive_end: usize,
    pub shift: f32,
    pub prev_shift: f32,
}

/// Output of `justify_line`.
#[derive(Clone, Debug)]
pub struct JustifyResult {
    pub did_justify: bool,
    pub new_shift: Option<f32>,
    pub new_advance_x: f32,
    pub new_width_with_spaces: f32,
    pub ops: Vec<ClusterShiftOp>,
}

/// Complete safe Rust port of `TextLine::justify(SkScalar maxWidth)`.
/// `runs` starts at `run_base` and `clusters` starts at `cluster_base`.
#[allow(clippy::too_many_arguments)]
pub fn justify_line(
    mut max_width: f32,
    hyphen_advance_x: f32,
    line_advance_x: f32,
    line_width_with_spaces: f32,
    para_direction: TextDirection,
    runs_in_visual_order: &[usize],
    run_base: usize,
    runs: &[LineRunView<'_>],
    cluster_base: usize,
    clusters: &[LineClusterView],
    cluster_range: IndexRange,
    ghost_cluster_range: IndexRange,
) -> JustifyResult {
    max_width -= hyphen_advance_x;

    let mut whitespace_patches: i32 = 0;
    let mut text_len = 0.0_f32;
    let mut whitespace_len = 0.0_f32;
    let mut whitespace_patch = false;
    let mut leading_whitespaces = true;

    iterate_clusters_in_glyphs_order(
        runs_in_visual_order,
        run_base,
        runs,
        cluster_range,
        ghost_cluster_range,
        false,
        false,
        |ci, _, _| {
            let c = &clusters[ci - cluster_base];
            if c.is_soft_hyphen {
                // Soft hyphens do not split adjacent justification patches
            } else if c.is_whitespace_break {
                if !whitespace_patch && !leading_whitespaces {
                    whitespace_patches += 1;
                }
                whitespace_patch = !leading_whitespaces;
                whitespace_len += c.width;
            } else if c.is_ideographic {
                if !whitespace_patch && !leading_whitespaces {
                    whitespace_patches += 1;
                }
                whitespace_patch = true;
                leading_whitespaces = false;
                whitespace_patches += 1;
            } else {
                whitespace_patch = false;
                leading_whitespaces = false;
            }
            text_len += c.width;
            true
        },
    );

    if whitespace_patch {
        whitespace_patches -= 1;
    }
    if whitespace_patches == 0 {
        let new_shift = if para_direction == TextDirection::Rtl {
            Some(max_width - text_len)
        } else {
            None
        };
        return JustifyResult {
            did_justify: false,
            new_shift,
            new_advance_x: line_advance_x,
            new_width_with_spaces: line_width_with_spaces,
            ops: Vec::new(),
        };
    }

    let step = (max_width - text_len + whitespace_len) / (whitespace_patches as f32);
    let mut shift = 0.0_f32;
    let mut prev_shift = 0.0_f32;
    let ghost_shift = max_width - line_advance_x;
    whitespace_patch = false;
    leading_whitespaces = true;
    let mut ops = Vec::new();

    let push_shift = |ops: &mut Vec<ClusterShiftOp>,
                      c: &LineClusterView,
                      run_size: usize,
                      s: f32,
                      ps: f32| {
        let end = if c.end_pos == run_size {
            c.end_pos + 1
        } else {
            c.end_pos
        };
        ops.push(ClusterShiftOp {
            run_index: c.run_index,
            start_pos: c.start_pos,
            end_pos_inclusive_end: end,
            shift: s,
            prev_shift: ps,
        });
    };

    iterate_clusters_in_glyphs_order(
        runs_in_visual_order,
        run_base,
        runs,
        cluster_range,
        ghost_cluster_range,
        false,
        true,
        |ci, _, ghost| {
            let c = &clusters[ci - cluster_base];
            let run = &runs[c.run_index - run_base];
            if ghost {
                if run.left_to_right() {
                    push_shift(&mut ops, c, run.size, ghost_shift, ghost_shift);
                } else {
                    push_shift(&mut ops, c, run.size, shift, prev_shift);
                }
                return true;
            }

            if c.is_soft_hyphen {
                // Preserve patch state across soft hyphens
            } else if c.is_whitespace_break {
                if !whitespace_patch && !leading_whitespaces {
                    shift += step;
                    whitespace_patch = true;
                    whitespace_patches -= 1;
                }
                shift -= c.width;
            } else if c.is_ideographic {
                if !whitespace_patch && !leading_whitespaces {
                    shift += step;
                    whitespace_patches -= 1;
                }
                whitespace_patch = false;
                leading_whitespaces = false;
            } else {
                whitespace_patch = false;
                leading_whitespaces = false;
            }

            push_shift(&mut ops, c, run.size, shift, prev_shift);
            if !c.is_soft_hyphen {
                prev_shift = shift;
            }
            if !c.is_whitespace_break && c.is_ideographic {
                shift += step;
                whitespace_patch = true;
                whitespace_patches -= 1;
            }
            true
        },
    );

    if whitespace_patch && whitespace_patches < 0 {
        whitespace_patches += 1;
        shift -= step;
    }

    debug_assert!(nearly_equal(shift, max_width - text_len));
    debug_assert_eq!(whitespace_patches, 0);

    JustifyResult {
        did_justify: true,
        new_shift: None,
        new_advance_x: max_width,
        new_width_with_spaces: line_width_with_spaces + ghost_shift,
        ops,
    }
}

/// Output of `plan_ellipsis`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EllipsisPlan {
    pub hard_broken: bool,
    pub update_blocks_text_end: Option<usize>,
    pub found: bool,
    pub chosen_cluster_index: usize,
    /// The cluster index for which `shape_for_cluster` was invoked to produce the winning ellipsis.
    pub shaped_cluster_index: usize,
    pub new_advance_x: f32,
    pub new_cluster_end: usize,
    pub new_ghost_cluster_end: usize,
    pub new_text_end: usize,
    pub new_text_including_newlines_end: usize,
    pub new_text_excluding_spaces_end: usize,
    pub ellipsis_cluster_start: usize,
    pub set_width_with_spaces_to_line_width: bool,
}

/// Complete safe Rust port of `TextLine::createEllipsis`.
/// `clusters` starts at `cluster_base` (typically `ghost_cluster_range.start`).
/// `shape_for_cluster(cluster_idx)` shapes/retrieves the ellipsis run for `cluster_idx`
/// and returns its `advance().fX`.
#[allow(clippy::too_many_arguments)]
pub fn plan_ellipsis(
    max_width: f32,
    initial_advance_x: f32,
    cluster_range: IndexRange,
    ghost_cluster_range: IndexRange,
    text_range: IndexRange,
    text_including_newlines: IndexRange,
    text_excluding_spaces: IndexRange,
    text: &[u8],
    cluster_base: usize,
    clusters: &[LineClusterView],
    ignore_ellipsize_truncated_lines: bool,
    mut shape_for_cluster: impl FnMut(usize) -> f32,
) -> EllipsisPlan {
    let mut width = initial_advance_x;
    let mut last_run = EMPTY_INDEX;
    let mut last_shaped_cluster = EMPTY_INDEX;
    let mut ellipsis_advance_x = 0.0_f32;
    let mut last_index = ghost_cluster_range.end;
    let mut hard_broken = false;
    let mut update_blocks_text_end = None;

    if !ignore_ellipsize_truncated_lines {
        hard_broken = ghost_cluster_range.width() > 0
            && clusters[ghost_cluster_range.end - 1 - cluster_base].is_hard_break;
        if hard_broken {
            last_index = ghost_cluster_range.end - 1;
            if last_index > cluster_range.end
                && text[clusters[last_index - 1 - cluster_base].text_range.start] == b'\r'
            {
                last_index -= 1;
            }
            for ci in cluster_range.end..last_index {
                width += clusters[ci - cluster_base].width;
            }
            let last_ci = if last_index > ghost_cluster_range.start {
                last_index - 1
            } else {
                last_index
            };
            update_blocks_text_end = Some(clusters[last_ci - cluster_base].text_range.end);
        }
    }

    let mut found = false;
    let mut chosen_cluster_index = 0usize;
    let mut shaped_cluster_index = 0usize;
    let mut new_advance_x = 0.0_f32;
    let mut new_cluster_end = cluster_range.start;
    let mut new_ghost_cluster_end = cluster_range.start;
    let mut new_text_end = text_range.start;
    let mut new_text_including_newlines_end = text_including_newlines.start;
    let mut new_text_excluding_spaces_end = text_excluding_spaces.start;
    let mut ellipsis_cluster_start = 0usize;

    let mut cluster_index = last_index;
    while cluster_index > ghost_cluster_range.start {
        let ci = cluster_index - 1;
        let cluster = &clusters[ci - cluster_base];
        if last_run != cluster.run_index {
            ellipsis_advance_x = shape_for_cluster(ci);
            last_shaped_cluster = ci;
            if ellipsis_advance_x > max_width {
                last_run = EMPTY_INDEX;
                cluster_index -= 1;
                continue;
            } else {
                last_run = cluster.run_index;
            }
        }
        if width + ellipsis_advance_x > max_width {
            width -= cluster.width;
            cluster_index -= 1;
            continue;
        }
        found = true;
        chosen_cluster_index = ci;
        shaped_cluster_index = last_shaped_cluster;
        new_advance_x = width;
        new_cluster_end = cluster_index;
        new_ghost_cluster_end = cluster_index;
        ellipsis_cluster_start = cluster.text_range.start;
        new_text_end = cluster.text_range.end;
        new_text_including_newlines_end = cluster.text_range.end;
        new_text_excluding_spaces_end = cluster.text_range.end;
        break;
    }

    if !ignore_ellipsize_truncated_lines && hard_broken && !found {
        let first_ci = ghost_cluster_range.start;
        let adv = shape_for_cluster(first_ci);
        if adv <= max_width {
            found = true;
            chosen_cluster_index = first_ci;
            shaped_cluster_index = first_ci;
            new_advance_x = 0.0_f32;
            ellipsis_cluster_start = clusters[first_ci - cluster_base].text_range.start;
            new_cluster_end = cluster_range.start;
            new_ghost_cluster_end = cluster_range.start;
            new_text_end = text_range.start;
            new_text_including_newlines_end = text_including_newlines.start;
            new_text_excluding_spaces_end = text_excluding_spaces.start;
        }
    }

    let set_width_with_spaces_to_line_width =
        !ignore_ellipsize_truncated_lines && hard_broken && found;

    EllipsisPlan {
        hard_broken,
        update_blocks_text_end,
        found,
        chosen_cluster_index,
        shaped_cluster_index,
        new_advance_x,
        new_cluster_end,
        new_ghost_cluster_end,
        new_text_end,
        new_text_including_newlines_end,
        new_text_excluding_spaces_end,
        ellipsis_cluster_start,
        set_width_with_spaces_to_line_width,
    }
}

/// Checks whether `TextLine::createSoftHyphen` should shape a hyphen for the line's last cluster.
#[inline]
pub fn should_create_soft_hyphen(
    has_ellipsis: bool,
    cluster_range: IndexRange,
    ghost_cluster_range: IndexRange,
    text_including_newlines_end: usize,
    text_len: usize,
    last_cluster_is_soft_hyphen: bool,
    hyphen_str_empty: bool,
) -> bool {
    !has_ellipsis
        && cluster_range.width() > 0
        && last_cluster_is_soft_hyphen
        && cluster_range.end == ghost_cluster_range.end
        && text_including_newlines_end < text_len
        && !hyphen_str_empty
}

/// Matches `TextLine::AffixBlock`.
pub fn affix_block(
    block_ranges: &[IndexRange],
    block_range: IndexRange,
    cluster_text_range: IndexRange,
    run_ltr: bool,
) -> usize {
    for i in block_range.start..block_range.end {
        let end = block_ranges[i].end;
        let matches = if run_ltr {
            cluster_text_range.end <= end
        } else {
            cluster_text_range.start <= end
        };
        if matches {
            return i;
        }
    }
    EMPTY_INDEX
}

/// Chooses the bidi level for `TextLine::ShapeString`.
#[inline]
pub fn choose_affix_bidi_level(
    run_bidi_level: u8,
    single_run_in_run_dir: bool,
    single_run_in_other_dir: bool,
) -> u8 {
    if !single_run_in_run_dir && single_run_in_other_dir {
        let ltr = run_bidi_level % 2 == 0;
        if ltr {
            1 // SkBidiIterator::kRTL
        } else {
            0 // SkBidiIterator::kLTR
        }
    } else {
        run_bidi_level
    }
}

/// Matches `shouldIsolateCluster` in `TextLine.cpp`.
#[inline]
fn should_isolate_cluster(code_unit_props: &[u32], cluster_range: IndexRange) -> bool {
    let mut graphemes = 0i32;
    for &p in &code_unit_props[cluster_range.start..cluster_range.end] {
        if (p & code_unit_flags::GRAPHEME_START) == code_unit_flags::GRAPHEME_START {
            graphemes += 1;
        }
    }
    graphemes <= 1
}

/// Matches `isolateClusterGlyphs` in `TextLine.cpp`.
fn isolate_cluster_glyphs(
    text: &[u8],
    run_ltr: bool,
    cluster: &LineClusterView,
    original_text_range: IndexRange,
    is_start: bool,
) -> (usize, usize) {
    let cluster_size = cluster.end_pos - cluster.start_pos;
    let slice = &text[cluster.text_range.start..cluster.text_range.end];
    let cp_count = count_utf8(slice);
    if cluster_size > 1 && cp_count >= 0 && cluster_size == (cp_count as usize) {
        let mut g0 = cluster.end_pos;
        let mut g1 = cluster.start_pos;
        let mut pos = cluster.text_range.start;
        let end_pos_utf8 = cluster.text_range.end;
        let mut k = 0usize;
        while pos < end_pos_utf8 {
            let idx = pos;
            next_utf8(&text[..end_pos_utf8], &mut pos);
            if idx >= original_text_range.start && idx < original_text_range.end {
                let g = if run_ltr {
                    cluster.start_pos + k
                } else {
                    cluster.end_pos - 1 - k
                };
                g0 = g0.min(g);
                g1 = g1.max(g + 1);
            }
            k += 1;
        }
        if g0 < g1 {
            return (g0, g1);
        }
    } else if cluster.text_range.start >= original_text_range.start {
        return (cluster.start_pos, cluster.end_pos);
    }
    let fallback = if is_start == run_ltr {
        cluster.end_pos
    } else {
        cluster.start_pos
    };
    (fallback, fallback)
}

/// Complete safe Rust port of `TextLine::measureTextInsideOneRun`.
#[allow(clippy::too_many_arguments)]
pub fn measure_text_inside_one_run(
    line: &TextLineView<'_>,
    mut text_range: IndexRange,
    run: &LineRunView<'_>,
    is_affix_run: bool,
    run_offset_in_line: f32,
    text_offset_in_run_in_line: f32,
    include_ghost_spaces: bool,
    adjustment: u32,
    text: &[u8],
    code_unit_props: &[u32],
    clusters: &[LineClusterView],
    clusters_index_from_code_unit: &[usize],
    measure_utf8: &impl Fn(usize, usize, usize) -> f32,
) -> ClipContextData {
    let mut result = ClipContextData {
        run_index: run.index,
        is_affix_run,
        pos: 0,
        size: run.size,
        text_shift: 0.0_f32,
        clip: Rect::empty(),
        excluded_trailing_spaces: 0.0_f32,
        clipping_needed: false,
    };

    if run.is_ellipsis {
        result.text_shift = run_offset_in_line;
        result.clip = Rect::from_xywh(
            run_offset_in_line,
            line.sizes.run_top(
                run.effective_ascent(),
                run.effective_correct_ascent(),
                line.ascent_style,
            ),
            run.advance.x,
            run.calculate_height(line.ascent_style, line.descent_style),
        );
        return result;
    } else if run.is_placeholder {
        result.text_shift = run_offset_in_line - run.position_x(0);
        if run.ascent.is_finite() {
            result.clip = Rect::from_xywh(
                run_offset_in_line,
                line.sizes.run_top(
                    run.effective_ascent(),
                    run.effective_correct_ascent(),
                    line.ascent_style,
                ),
                run.advance.x,
                run.calculate_height(line.ascent_style, line.descent_style),
            );
        } else {
            result.clip = Rect::from_xywh(run_offset_in_line, run.ascent, run.advance.x, 0.0_f32);
        }
        return result;
    } else if text_range.empty() {
        return result;
    }

    let original_text_range = text_range;
    let text_len = text.len();
    loop {
        let mut updated = IndexRange::new(
            find_previous_glyph_cluster_boundary(code_unit_props, text_range.start),
            find_next_glyph_cluster_boundary(code_unit_props, text_len, text_range.end),
        );
        if (adjustment & text_adjustment::GRAPHEME) == 0 {
            text_range = updated;
            break;
        }
        updated = IndexRange::new(
            find_previous_grapheme_boundary(code_unit_props, updated.start),
            find_next_grapheme_boundary(code_unit_props, text_len, updated.end),
        );
        if updated == text_range {
            break;
        }
        text_range = updated;
    }

    let mut start_idx = clusters_index_from_code_unit[text_range.start];
    let end_char = text_range.end - if text_range.width() == 0 { 0 } else { 1 };
    let mut end_idx = clusters_index_from_code_unit[end_char];

    if !run.left_to_right() {
        core::mem::swap(&mut start_idx, &mut end_idx);
    }

    let start_c = &clusters[start_idx];
    let end_c = &clusters[end_idx];

    result.pos = start_c.start_pos;
    let mut glyph_end = end_c.end_pos;
    if run.left_to_right() && end_c.is_hard_break {
        glyph_end = end_c.start_pos;
    } else if !run.left_to_right() && start_c.is_hard_break {
        result.pos = start_c.end_pos;
    }
    result.size = glyph_end - result.pos;
    let mut text_start_in_run = run.position_x(result.pos);
    let mut text_start_in_line = run_offset_in_line + text_offset_in_run_in_line;

    if !run.left_to_right() {
        core::mem::swap(&mut start_idx, &mut end_idx);
    }
    let start_c = &clusters[start_idx];
    let end_c = &clusters[end_idx];

    let run_top = line.sizes.run_top(
        run.effective_ascent(),
        run.effective_correct_ascent(),
        line.ascent_style,
    );
    let run_height = run.calculate_height(line.ascent_style, line.descent_style);

    result.clip = Rect::from_xywh(
        0.0_f32,
        run_top,
        run.calculate_width(result.pos, result.pos + result.size),
        run_height,
    );

    let mut left_correction = 0.0_f32;
    let mut right_correction = 0.0_f32;
    let start_split = original_text_range.start > start_c.text_range.start;
    let end_split = original_text_range.end < end_c.text_range.end;
    if start_split || end_split {
        let mut start_g0 = start_c.start_pos;
        let mut start_g1 = start_c.end_pos;
        let mut end_g0 = end_c.start_pos;
        let mut end_g1 = if end_c.is_hard_break {
            end_c.start_pos
        } else {
            end_c.end_pos
        };
        let mut isolated = false;

        if start_split {
            if should_isolate_cluster(code_unit_props, start_c.text_range) {
                let (g0, g1) = isolate_cluster_glyphs(
                    text,
                    run.left_to_right(),
                    start_c,
                    original_text_range,
                    true,
                );
                start_g0 = g0;
                start_g1 = g1;
                isolated = true;
            } else {
                let ri = start_c.run_index;
                left_correction = cluster_size_to_char(
                    ri,
                    text,
                    code_unit_props,
                    start_c.text_range,
                    start_c.width,
                    original_text_range.start,
                    |s, len| measure_utf8(ri, s, len),
                );
            }
        }
        if end_split {
            if start_idx == end_idx && isolated {
                end_g0 = start_g0;
                end_g1 = start_g1;
            } else if should_isolate_cluster(code_unit_props, end_c.text_range) {
                let (g0, g1) = isolate_cluster_glyphs(
                    text,
                    run.left_to_right(),
                    end_c,
                    original_text_range,
                    false,
                );
                end_g0 = g0;
                end_g1 = g1;
                isolated = true;
            } else {
                let ri = end_c.run_index;
                right_correction = cluster_size_from_char(
                    ri,
                    text,
                    code_unit_props,
                    end_c.text_range,
                    end_c.width,
                    original_text_range.end - 1,
                    |s, len| measure_utf8(ri, s, len),
                );
            }
        }

        if isolated {
            result.pos = if run.left_to_right() { start_g0 } else { end_g0 };
            let end_pos = if run.left_to_right() { end_g1 } else { start_g1 };
            result.size = if end_pos > result.pos {
                end_pos - result.pos
            } else {
                0
            };
            result.clip = Rect::from_xywh(
                0.0_f32,
                run_top,
                run.calculate_width(result.pos, result.pos + result.size),
                run_height,
            );
            text_start_in_run = run.position_x(result.pos);
        }
    }

    result.clipping_needed = left_correction != 0.0_f32 || right_correction != 0.0_f32;
    if run.left_to_right() {
        result.clip.left += left_correction;
        result.clip.right -= right_correction;
        text_start_in_line -= left_correction;
    } else {
        result.clip.right -= left_correction;
        result.clip.left += right_correction;
        text_start_in_line -= right_correction;
    }

    result.clip.offset(text_start_in_line, 0.0_f32);

    if compare_round(result.clip.right, line.advance.x, line.apply_rounding_hack) > 0
        && !include_ghost_spaces
        && line.para_direction == TextDirection::Ltr
    {
        result.excluded_trailing_spaces = cpp_max_f32(result.clip.right - line.advance.x, 0.0_f32);
        result.clipping_needed = true;
        result.clip.right = line.advance.x;
    }

    if result.clip.width() < 0.0_f32 {
        result.clip.right = result.clip.left;
    }

    result.text_shift = text_start_in_line - text_start_in_run;
    result
}

/// One style segment emitted by `iterate_single_run_by_styles`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SingleRunStyleSegment {
    pub text_range: IndexRange,
    /// `EMPTY_INDEX` when `style_type == StyleType::None` (default empty `TextStyle`).
    pub block_index: usize,
    pub context: ClipContextData,
}

/// Complete safe Rust port of `TextLine::iterateThroughSingleRunByStyles`.
#[allow(clippy::too_many_arguments)]
pub fn iterate_single_run_by_styles(
    line: &TextLineView<'_>,
    adjustment: u32,
    run: &LineRunView<'_>,
    is_affix_run: bool,
    run_offset: f32,
    text_range: IndexRange,
    style_type: StyleType,
    block_ranges: &[IndexRange],
    text: &[u8],
    code_unit_props: &[u32],
    clusters: &[LineClusterView],
    clusters_index_from_code_unit: &[usize],
    measure_utf8: &impl Fn(usize, usize, usize) -> f32,
    mut style_matches: impl FnMut(usize, usize) -> bool,
    mut visitor: impl FnMut(SingleRunStyleSegment),
) -> f32 {
    let correct_context = |tr: IndexRange, text_offset_in_run: f32| -> ClipContextData {
        let mut res = measure_text_inside_one_run(
            line,
            tr,
            run,
            is_affix_run,
            run_offset,
            text_offset_in_run,
            false,
            adjustment,
            text,
            code_unit_props,
            clusters,
            clusters_index_from_code_unit,
            measure_utf8,
        );
        if style_type == StyleType::Decorations {
            res.clip.top = line.sizes.run_top(
                run.effective_ascent(),
                run.effective_correct_ascent(),
                LineMetricStyle::Css,
            );
            res.clip.bottom =
                res.clip.top + run.calculate_height(LineMetricStyle::Css, LineMetricStyle::Css);
        }
        res
    };

    if run.is_ellipsis {
        let clip_context = correct_context(run.text_range, 0.0_f32);
        let test_range = IndexRange::new(
            run.cluster_start,
            run.cluster_start + run.text_range.width(),
        );
        for bi in line.block_range.start..line.block_range.end {
            let intersect = block_ranges[bi].intersected(test_range);
            if intersect.width() > 0 {
                visitor(SingleRunStyleSegment {
                    text_range: test_range,
                    block_index: bi,
                    context: clip_context,
                });
                return run.advance.x;
            }
        }
        return run.advance.x;
    }

    if style_type == StyleType::None {
        let clip_context = correct_context(text_range, 0.0_f32);
        if clip_context.clip.height() > 0.0_f32 || clip_context.clip.width() > 0.0_f32 {
            visitor(SingleRunStyleSegment {
                text_range,
                block_index: EMPTY_INDEX,
                context: clip_context,
            });
            return clip_context.clip.width();
        } else {
            return 0.0_f32;
        }
    }

    let mut start = EMPTY_INDEX;
    let mut size = 0usize;
    let mut prev_block: Option<usize> = None;
    let mut text_offset_in_run = 0.0_f32;

    let block_range_size = line.block_range.end - line.block_range.start;
    let mut index = 0usize;
    while index <= block_range_size {
        let mut intersect = EMPTY_TEXT;
        let mut cur_block: Option<usize> = None;
        if index < block_range_size {
            let bi = if run.left_to_right() {
                line.block_range.start + index
            } else {
                line.block_range.end - index - 1
            };
            intersect = block_ranges[bi].intersected(text_range);
            if intersect.width() == 0 {
                if start == EMPTY_INDEX {
                    index += 1;
                    continue;
                } else {
                    intersect = IndexRange::new(start, start + size);
                    index = line.block_range.end;
                }
            } else {
                cur_block = Some(bi);
                if start != EMPTY_INDEX && style_matches(bi, prev_block.unwrap()) {
                    size += intersect.width();
                    start = intersect.start.min(start);
                    index += 1;
                    continue;
                } else if start == EMPTY_INDEX {
                    prev_block = cur_block;
                    size = intersect.width();
                    start = intersect.start;
                    index += 1;
                    continue;
                }
            }
        } else if prev_block.is_some() {
            // Process the last style
        } else {
            break;
        }

        let run_style_text_range = IndexRange::new(start, start + size);
        let clip_context = correct_context(run_style_text_range, text_offset_in_run);
        text_offset_in_run += clip_context.clip.width();
        if clip_context.clip.height() == 0.0_f32 {
            index += 1;
            continue;
        }
        visitor(SingleRunStyleSegment {
            text_range: run_style_text_range,
            block_index: prev_block.unwrap(),
            context: clip_context,
        });

        prev_block = cur_block;
        start = intersect.start;
        size = intersect.width();
        index += 1;
    }

    text_offset_in_run
}

/// Complete safe Rust port of `TextLine::iterateThroughVisualRuns`.
#[allow(clippy::too_many_arguments)]
pub fn iterate_visual_runs<'a>(
    line: &TextLineView<'a>,
    runs: &'a [LineRunView<'a>],
    including_ghost_spaces: bool,
    text: &[u8],
    code_unit_props: &[u32],
    clusters: &[LineClusterView],
    clusters_index_from_code_unit: &[usize],
    measure_utf8: &impl Fn(usize, usize, usize) -> f32,
    mut visitor: impl FnMut(&LineRunView<'a>, bool, f32, IndexRange, &mut f32) -> bool,
) {
    let mut width = 0.0_f32;
    let mut run_offset = 0.0_f32;
    let mut total_width = 0.0_f32;
    let text_range = if including_ghost_spaces {
        line.text_including_newlines
    } else {
        line.text_excluding_spaces
    };

    if let Some(ref ell) = line.ellipsis_run {
        if line.para_direction == TextDirection::Rtl {
            run_offset = ell.offset.x;
            if !visitor(ell, true, run_offset, ell.text_range, &mut width) {
                return;
            }
        }
    }

    if let Some(ref hyp) = line.hyphen_run {
        if line.para_direction == TextDirection::Rtl {
            run_offset = hyp.offset.x;
            if !visitor(hyp, true, run_offset, hyp.text_range, &mut width) {
                return;
            }
        }
    }

    for &run_index in line.runs_in_visual_order {
        let run = &runs[run_index];
        let line_intersection = run.text_range.intersected(text_range);
        if line_intersection.width() == 0 && line.width() != 0.0_f32 {
            continue;
        }
        if !run.left_to_right() && run_offset == 0.0_f32 && including_ghost_spaces {
            let whitespaces = IndexRange::new(
                line.text_excluding_spaces.end,
                line.text_including_newlines.end,
            )
            .intersected(run.text_range);
            if whitespaces.width() > 0 {
                let ws_len = measure_text_inside_one_run(
                    line,
                    whitespaces,
                    run,
                    false,
                    run_offset,
                    0.0_f32,
                    true,
                    text_adjustment::GLYPH_CLUSTER,
                    text,
                    code_unit_props,
                    clusters,
                    clusters_index_from_code_unit,
                    measure_utf8,
                )
                .clip
                .width();
                run_offset -= ws_len;
            }
        }
        run_offset += width;
        total_width += width;
        if !visitor(run, false, run_offset, line_intersection, &mut width) {
            return;
        }
    }

    run_offset += width;
    total_width += width;

    if let Some(ref ell) = line.ellipsis_run {
        if line.para_direction == TextDirection::Ltr {
            if visitor(ell, true, run_offset, ell.text_range, &mut width) {
                total_width += width;
            }
        }
    }

    if let Some(ref hyp) = line.hyphen_run {
        if line.para_direction == TextDirection::Ltr {
            if visitor(hyp, true, run_offset, hyp.text_range, &mut width) {
                total_width += width;
            }
        }
    }
    let _ = total_width;
}

/// Complete safe Rust port of `TextLine::getRectsForRange`.
#[allow(clippy::too_many_arguments)]
pub fn get_rects_for_range<'a>(
    line: &TextLineView<'a>,
    text_range0: IndexRange,
    rect_height_style: RectHeightStyle,
    rect_width_style: RectWidthStyle,
    runs: &'a [LineRunView<'a>],
    block_ranges: &[IndexRange],
    text: &[u8],
    code_unit_props: &[u32],
    clusters: &[LineClusterView],
    clusters_index_from_code_unit: &[usize],
    boxes: &mut Vec<TextBoxData>,
    measure_utf8: &impl Fn(usize, usize, usize) -> f32,
    mut same_run_font: impl FnMut(usize, bool, usize, bool) -> bool,
) {
    let mut last_run: Option<(usize, bool)> = None;
    let start_box = boxes.len();
    let line_offset = line.effective_offset();
    let line_width = line.width();

    iterate_visual_runs(
        line,
        runs,
        true,
        text,
        code_unit_props,
        clusters,
        clusters_index_from_code_unit,
        measure_utf8,
        |run, is_affix_run, run_offset_in_line, run_text_range, run_width_in_line| {
            *run_width_in_line = iterate_single_run_by_styles(
                line,
                text_adjustment::GRAPHEME_GLUSTER,
                run,
                is_affix_run,
                run_offset_in_line,
                run_text_range,
                StyleType::None,
                block_ranges,
                text,
                code_unit_props,
                clusters,
                clusters_index_from_code_unit,
                measure_utf8,
                |_, _| false,
                |seg| {
                    let mut seg_range = seg.text_range;
                    if let Some(ref hyp) = line.hyphen_run {
                        if !run.is_ellipsis {
                            seg_range = seg_range.mul_intersect(IndexRange::new(
                                line.text_including_newlines.start,
                                hyp.cluster_start,
                            ));
                        }
                    }
                    let intersect = seg_range.mul_intersect(text_range0);
                    if intersect.empty() {
                        return;
                    }

                    let context = measure_text_inside_one_run(
                        line,
                        intersect,
                        run,
                        is_affix_run,
                        run_offset_in_line,
                        0.0_f32,
                        true,
                        text_adjustment::GRAPHEME_GLUSTER,
                        text,
                        code_unit_props,
                        clusters,
                        clusters_index_from_code_unit,
                        measure_utf8,
                    );
                    let mut clip = context.clip;
                    clip.offset(seg.context.text_shift - context.text_shift, 0.0_f32);

                    match rect_height_style {
                        RectHeightStyle::Max => {
                            clip.bottom = line.height();
                            clip.top = line.sizes.delta();
                        }
                        RectHeightStyle::IncludeLineSpacingTop => {
                            clip.bottom = line.height();
                            clip.top = line.sizes.delta();
                            let vertical_shift = line.sizes.raw_ascent - line.sizes.ascent;
                            if line.is_first_line {
                                clip.top += vertical_shift;
                            }
                        }
                        RectHeightStyle::IncludeLineSpacingMiddle => {
                            clip.bottom = line.height();
                            clip.top = line.sizes.delta();
                            let vertical_shift = line.sizes.raw_ascent - line.sizes.ascent;
                            let half = ((vertical_shift as f64) / 2.0_f64) as f32;
                            clip.offset(0.0_f32, half);
                            if line.is_first_line {
                                clip.top = ((clip.top as f64) + (vertical_shift as f64) / 2.0_f64) as f32;
                            }
                            if line.is_last_line {
                                clip.bottom = ((clip.bottom as f64) - (vertical_shift as f64) / 2.0_f64) as f32;
                            }
                        }
                        RectHeightStyle::IncludeLineSpacingBottom => {
                            clip.bottom = line.height();
                            clip.top = line.sizes.delta();
                            let vertical_shift = line.sizes.raw_ascent - line.sizes.ascent;
                            clip.offset(0.0_f32, vertical_shift);
                            if line.is_last_line {
                                clip.bottom -= vertical_shift;
                            }
                        }
                        RectHeightStyle::Strut => {
                            if line.strut_enabled && line.strut_font_size > 0.0_f32 {
                                let top = line.baseline();
                                clip.top = top + line.strut_metrics.ascent;
                                clip.bottom = top + line.strut_metrics.descent;
                            }
                        }
                        RectHeightStyle::Tight => {
                            if run.height_multiplier > 0.0_f32 {
                                let effective_baseline = line.baseline() + line.sizes.delta();
                                clip.top = effective_baseline + run.effective_ascent();
                                clip.bottom = effective_baseline + run.effective_descent();
                            }
                        }
                    }

                    let mut trailing_spaces = Rect::empty();
                    if line.text_excluding_spaces.end < line.text_including_newlines.end
                        && line.text_including_newlines.end == intersect.end
                        && line.text_excluding_spaces.end > intersect.start
                    {
                        let delta = line.spaces_width();
                        trailing_spaces = Rect::empty();
                        if line.para_align == TextAlign::Justify && line.is_last_line {
                            trailing_spaces = clip;
                            if run.left_to_right() {
                                trailing_spaces.left = line_width;
                                clip.right = line_width;
                            } else {
                                trailing_spaces.right = 0.0_f32;
                                clip.left = 0.0_f32;
                            }
                        } else if line.para_direction == TextDirection::Rtl && !run.left_to_right()
                        {
                            trailing_spaces = clip;
                            trailing_spaces.left = -delta;
                            trailing_spaces.right = 0.0_f32;
                            clip.left += delta;
                        } else if line.para_direction == TextDirection::Ltr && run.left_to_right() {
                            trailing_spaces = clip;
                            trailing_spaces.left = line_width;
                            trailing_spaces.right = trailing_spaces.left + delta;
                            clip.right -= delta;
                        }
                    }

                    clip.offset(line_offset.x, line_offset.y);
                    if trailing_spaces.width() > 0.0_f32 {
                        trailing_spaces.offset(line_offset.x, line_offset.y);
                    }

                    let mut try_merge = |boxes: &mut Vec<TextBoxData>, candidate: Rect| -> bool {
                        let mut merged = false;
                        if let (Some(last_box), Some((last_ri, last_is_affix))) =
                            (boxes.last_mut(), last_run)
                        {
                            let last_r = if last_is_affix {
                                line.ellipsis_run
                                    .as_ref()
                                    .or(line.hyphen_run.as_ref())
                                    .unwrap()
                            } else {
                                &runs[last_ri]
                            };
                            if run.left_to_right() == last_r.left_to_right()
                                && !last_r.is_placeholder
                                && !run.is_placeholder
                                && nearly_equal(last_r.height_multiplier, run.height_multiplier)
                                && same_run_font(last_ri, last_is_affix, run.index, is_affix_run)
                                && nearly_equal(last_box.rect.top, candidate.top)
                                && nearly_equal(last_box.rect.bottom, candidate.bottom)
                                && (nearly_equal(last_box.rect.left, candidate.right)
                                    || nearly_equal(last_box.rect.right, candidate.left))
                            {
                                last_box.rect.left = cpp_min_f32(last_box.rect.left, candidate.left);
                                last_box.rect.right =
                                    cpp_max_f32(last_box.rect.right, candidate.right);
                                merged = true;
                            }
                        }
                        last_run = Some((run.index, is_affix_run));
                        merged
                    };

                    if !try_merge(boxes, clip) {
                        boxes.push(TextBoxData {
                            rect: clip,
                            direction: run.text_direction(),
                        });
                    }
                    if !nearly_zero(trailing_spaces.width()) && !try_merge(boxes, trailing_spaces) {
                        boxes.push(TextBoxData {
                            rect: trailing_spaces,
                            direction: line.para_direction,
                        });
                    }

                    if rect_width_style == RectWidthStyle::Max && !line.is_last_line {
                        let line_start = line_offset.x;
                        let line_end = line_offset.x + line_width;
                        let mut left_b = boxes[start_box];
                        let mut right_b = *boxes.last().unwrap();
                        if left_b.rect.left > line_start && left_b.direction == TextDirection::Rtl {
                            left_b.rect.right = left_b.rect.left;
                            left_b.rect.left = 0.0_f32;
                            boxes.insert(start_box + 1, left_b);
                        }
                        if right_b.direction == TextDirection::Ltr
                            && right_b.rect.right >= line_end
                            && right_b.rect.right < line.max_width_with_trailing_spaces
                        {
                            right_b.rect.left = right_b.rect.right;
                            right_b.rect.right = line.max_width_with_trailing_spaces;
                            boxes.push(right_b);
                        }
                    }
                },
            );
            true
        },
    );

    if line.apply_rounding_hack {
        for b in &mut boxes[start_box..] {
            b.rect.left = little_round_line(b.rect.left);
            b.rect.right = little_round_line(b.rect.right);
            b.rect.top = little_round_line(b.rect.top);
            b.rect.bottom = little_round_line(b.rect.bottom);
        }
    }
}

/// Complete safe Rust port of `TextLine::getGlyphPositionAtCoordinate`.
#[allow(clippy::too_many_arguments)]
pub fn get_glyph_position_at_coordinate<'a>(
    line: &TextLineView<'a>,
    dx: f32,
    runs: &'a [LineRunView<'a>],
    block_ranges: &[IndexRange],
    text: &[u8],
    code_unit_props: &[u32],
    clusters: &[LineClusterView],
    clusters_index_from_code_unit: &[usize],
    utf16_index_for_utf8: &[usize],
    measure_utf8: &impl Fn(usize, usize, usize) -> f32,
) -> PositionWithAffinityData {
    if (sk_scalar_nearly_zero(line.width(), SCALAR_NEARLY_ZERO)
        && sk_scalar_nearly_zero(line.spaces_width(), SCALAR_NEARLY_ZERO))
        || (line.ellipsis_run.is_some() && line.cluster_range.width() == 0)
    {
        let utf16_idx = utf16_index_for_utf8[line.text_excluding_spaces.end];
        return PositionWithAffinityData {
            position: utf16_idx as i32,
            affinity: Affinity::Downstream,
        };
    }

    let mut result = PositionWithAffinityData {
        position: 0,
        affinity: Affinity::Downstream,
    };
    let line_offset_x = line.effective_offset().x;

    iterate_visual_runs(
        line,
        runs,
        true,
        text,
        code_unit_props,
        clusters,
        clusters_index_from_code_unit,
        measure_utf8,
        |run, is_affix_run, run_offset_in_line, run_text_range, run_width_in_line| {
            if run.is_ellipsis {
                *run_width_in_line = run.advance.x;
                if line.para_direction == TextDirection::Ltr
                    || dx <= line_offset_x + run_offset_in_line + run.advance.x
                {
                    let utf16_idx = utf16_index_for_utf8[line.text.end];
                    result = PositionWithAffinityData {
                        position: utf16_idx as i32,
                        affinity: if utf16_idx > 0 {
                            Affinity::Upstream
                        } else {
                            Affinity::Downstream
                        },
                    };
                    return false;
                }
                return true;
            }

            let mut keep_looking = true;
            *run_width_in_line = iterate_single_run_by_styles(
                line,
                text_adjustment::GRAPHEME_GLUSTER,
                run,
                is_affix_run,
                run_offset_in_line,
                run_text_range,
                StyleType::None,
                block_ranges,
                text,
                code_unit_props,
                clusters,
                clusters_index_from_code_unit,
                measure_utf8,
                |_, _| false,
                |seg| {
                    let mut context = seg.context;
                    if run.left_to_right() {
                        context.clip.right += context.excluded_trailing_spaces;
                    }
                    context.clip.offset(line_offset_x, 0.0_f32);

                    if sk_scalar_nearly_equal(context.clip.right, dx, 0.01_f32) {
                        context.clip.right = dx;
                    }

                    if dx <= context.clip.left {
                        let utf16_idx =
                            utf16_index_for_utf8[run.global_cluster_index(context.pos)];
                        if run.left_to_right() {
                            result = PositionWithAffinityData {
                                position: utf16_idx as i32,
                                affinity: Affinity::Downstream,
                            };
                            keep_looking = false;
                        } else {
                            result = PositionWithAffinityData {
                                position: (utf16_idx + 1) as i32,
                                affinity: Affinity::Upstream,
                            };
                            keep_looking = context.size == 0
                                || (context.pos != 0
                                    && !clusters[clusters_index_from_code_unit
                                        [run.global_cluster_index(context.pos - 1)]]
                                        .is_hard_break);
                        }
                        return;
                    }

                    if dx >= context.clip.right {
                        let utf16_idx = utf16_index_for_utf8
                            [run.global_cluster_index(context.pos + context.size)];
                        if run.left_to_right() {
                            result = PositionWithAffinityData {
                                position: utf16_idx as i32,
                                affinity: Affinity::Upstream,
                            };
                        } else {
                            result = PositionWithAffinityData {
                                position: utf16_idx as i32,
                                affinity: Affinity::Downstream,
                            };
                        }
                        return;
                    }

                    let mut found = context.pos;
                    for idx in context.pos..(context.pos + context.size) {
                        let mut end = run.position_x(idx) + context.text_shift + line_offset_x;
                        if line.apply_rounding_hack {
                            end = little_round_line(end);
                        }
                        if end > dx {
                            break;
                        } else if end == dx && !run.left_to_right() {
                            found = idx;
                            break;
                        }
                        found = idx;
                    }

                    let glypheme_pos_left =
                        run.position_x(found) + context.text_shift + line_offset_x;
                    let glyphemes_width = run.calculate_width(found, found + 1);

                    let cluster_index8 = run.global_cluster_index(found);
                    let cluster_end8 = run.global_cluster_index(found + 1);
                    let graphemes = count_surrounding_graphemes(
                        code_unit_props,
                        text.len(),
                        IndexRange::new(cluster_index8, cluster_end8),
                    );

                    let center = glypheme_pos_left + glyphemes_width / 2.0_f32;
                    if graphemes.len() > 1 {
                        let avg_w = glyphemes_width / (graphemes.len() as f32);
                        let delta = dx - glypheme_pos_left;
                        let mut gi = if sk_scalar_nearly_zero(avg_w, SCALAR_NEARLY_ZERO) {
                            0
                        } else {
                            sk_scalar_floor_to_int(delta / avg_w)
                        };
                        gi = gi.clamp(0, (graphemes.len() as i32) - 1);
                        let g_center =
                            glypheme_pos_left + (gi as f32) * avg_w + avg_w / 2.0_f32;
                        let g_utf8 = graphemes[gi as usize];
                        if (dx < g_center) == run.left_to_right() {
                            result = PositionWithAffinityData {
                                position: utf16_index_for_utf8[g_utf8] as i32,
                                affinity: Affinity::Downstream,
                            };
                        } else {
                            result = PositionWithAffinityData {
                                position: utf16_index_for_utf8[g_utf8 + 1] as i32,
                                affinity: Affinity::Upstream,
                            };
                        }
                    } else if (dx < center) == run.left_to_right() {
                        result = PositionWithAffinityData {
                            position: utf16_index_for_utf8[cluster_index8] as i32,
                            affinity: Affinity::Downstream,
                        };
                    } else {
                        let utf16_idx = if run.left_to_right() {
                            utf16_index_for_utf8[cluster_end8]
                        } else {
                            utf16_index_for_utf8[cluster_index8] + 1
                        };
                        result = PositionWithAffinityData {
                            position: utf16_idx as i32,
                            affinity: Affinity::Upstream,
                        };
                    }
                    keep_looking = false;
                },
            );
            keep_looking
        },
    );

    result
}

/// Complete safe Rust port of `TextLine::getRectsForPlaceholders`.
#[allow(clippy::too_many_arguments)]
pub fn get_rects_for_placeholders<'a>(
    line: &TextLineView<'a>,
    runs: &'a [LineRunView<'a>],
    text: &[u8],
    code_unit_props: &[u32],
    clusters: &[LineClusterView],
    clusters_index_from_code_unit: &[usize],
    boxes: &mut Vec<TextBoxData>,
    measure_utf8: &impl Fn(usize, usize, usize) -> f32,
) {
    let mut placeholders: Vec<(usize, TextBoxData)> = Vec::new();
    let line_offset = line.effective_offset();

    iterate_visual_runs(
        line,
        runs,
        true,
        text,
        code_unit_props,
        clusters,
        clusters_index_from_code_unit,
        measure_utf8,
        |run, is_affix_run, run_offset, text_range, width| {
            let context = measure_text_inside_one_run(
                line,
                text_range,
                run,
                is_affix_run,
                run_offset,
                0.0_f32,
                true,
                text_adjustment::GRAPHEME_GLUSTER,
                text,
                code_unit_props,
                clusters,
                clusters_index_from_code_unit,
                measure_utf8,
            );
            *width = context.clip.width();

            if text_range.width() == 0 || !run.is_placeholder {
                return true;
            }

            let mut clip = context.clip;
            clip.offset(line_offset.x, line_offset.y);
            if line.apply_rounding_hack {
                clip.left = little_round_line(clip.left);
                clip.right = little_round_line(clip.right);
                clip.top = little_round_line(clip.top);
                clip.bottom = little_round_line(clip.bottom);
            }
            placeholders.push((
                run.text_range.start,
                TextBoxData {
                    rect: clip,
                    direction: run.text_direction(),
                },
            ));
            true
        },
    );

    placeholders.sort_by_key(|(start, _)| *start);
    for (_, b) in placeholders {
        boxes.push(b);
    }
}

/// Scalar metrics fields for `TextLine::getMetrics()`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineMetricsSummary {
    pub start_index: usize,
    pub end_excluding_whitespaces: usize,
    pub end_index: usize,
    pub end_including_newline: usize,
    pub hard_break: bool,
    pub ascent: f64,
    pub descent: f64,
    pub unscaled_ascent: f64,
    pub height: f64,
    pub width: f64,
    pub left: f64,
    pub baseline: f64,
    pub line_number: usize,
}

/// Computes the numeric fields of `TextLine::getMetrics()`.
pub fn compute_line_metrics_summary(
    line: &TextLineView<'_>,
    line_number: usize,
    hard_break: bool,
    utf16_index_for_utf8: &[usize],
) -> LineMetricsSummary {
    let mut height = line.advance.y;
    let mut width = line.advance.x;
    if line.apply_rounding_hack {
        height = little_round_line(height);
        width = little_round_line(width);
    }
    let off = line.effective_offset();
    LineMetricsSummary {
        start_index: utf16_index_for_utf8[line.text_excluding_spaces.start],
        end_excluding_whitespaces: utf16_index_for_utf8[line.text_excluding_spaces.end],
        end_index: utf16_index_for_utf8[line.text.end],
        end_including_newline: utf16_index_for_utf8[line.text_including_newlines.end],
        hard_break,
        ascent: -(line.max_run_metrics.ascent as f64),
        descent: line.max_run_metrics.descent as f64,
        unscaled_ascent: -(line.max_run_metrics.ascent as f64),
        height: height as f64,
        width: width as f64,
        left: off.x as f64,
        baseline: (off.y + line.height() - line.sizes.descent) as f64,
        line_number,
    }
}

/// Fast-path `ClipContext` computation for `TextLine::ensureTextBlobCachePopulated`.
pub fn build_fast_path_blob_context(
    line: &TextLineView<'_>,
    run: &LineRunView<'_>,
    start_cluster: &LineClusterView,
    end_cluster: &LineClusterView,
) -> ClipContextData {
    let clip = Rect::from_xywh(
        0.0_f32,
        line.sizes.run_top(
            run.effective_ascent(),
            run.effective_correct_ascent(),
            line.ascent_style,
        ),
        line.advance.x,
        run.calculate_height(line.ascent_style, line.descent_style),
    );
    let (g_start, g_end) = if run.left_to_right() {
        (
            start_cluster.start_pos,
            if end_cluster.is_hard_break {
                end_cluster.start_pos
            } else {
                end_cluster.end_pos
            },
        )
    } else {
        (
            end_cluster.start_pos,
            if start_cluster.is_hard_break {
                start_cluster.start_pos
            } else {
                start_cluster.end_pos
            },
        )
    };
    ClipContextData {
        run_index: run.index,
        is_affix_run: false,
        pos: g_start,
        size: g_end - g_start,
        text_shift: -run.position_x(g_start),
        clip,
        excluded_trailing_spaces: 0.0_f32,
        clipping_needed: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn simple_run<'a>(
        positions: &'a [Point],
        just: &'a [Point],
        clusters: &'a [u32],
        text_len: usize,
        cluster_count: usize,
        bidi: u8,
    ) -> LineRunView<'a> {
        LineRunView {
            index: 0,
            text_range: IndexRange::new(0, text_len),
            cluster_range: IndexRange::new(0, cluster_count),
            cluster_start: 0,
            size: positions.len() - 1,
            advance: Point::new(positions.last().unwrap().x, 14.0),
            offset: Point::new(0.0, 0.0),
            ascent: -10.0,
            descent: 4.0,
            leading: 0.0,
            correct_ascent: -10.0,
            correct_descent: 4.0,
            correct_leading: 0.0,
            height_multiplier: 0.0,
            baseline_shift: 0.0,
            bidi_level: bidi,
            is_ellipsis: false,
            is_placeholder: false,
            is_cursive_script: false,
            positions,
            just_shifts: just,
            cluster_indexes: clusters,
        }
    }

    #[test]
    fn justify_two_words() {
        // "a b" -> clusters: 'a'(10), ' '(5), 'b'(10), total = 25, max_width = 45 -> step = 25
        let positions = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(15.0, 0.0),
            Point::new(25.0, 0.0),
        ];
        let cidx = [0u32, 1, 2, 3];
        let run = simple_run(&positions, &[], &cidx, 3, 3, 0);
        let clusters = [
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(0, 1),
                start_pos: 0,
                end_pos: 1,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(1, 2),
                start_pos: 1,
                end_pos: 2,
                width: 5.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: true,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(2, 3),
                start_pos: 2,
                end_pos: 3,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
        ];
        let res = justify_line(
            45.0,
            0.0,
            25.0,
            25.0,
            TextDirection::Ltr,
            &[0],
            0,
            &[run],
            0,
            &clusters,
            IndexRange::new(0, 3),
            IndexRange::new(0, 3),
        );
        assert!(res.did_justify);
        assert_eq!(res.new_advance_x, 45.0);
        assert_eq!(res.ops.len(), 3);
        // 'a': shift 0, prev 0; ' ': shift 20 (step 25 - width 5), prev 0; 'b': shift 20, prev 20
        assert_eq!(res.ops[0].shift, 0.0);
        assert_eq!(res.ops[1].shift, 20.0);
        assert_eq!(res.ops[2].shift, 20.0);
        assert_eq!(res.ops[2].prev_shift, 20.0);
        // 'b' reaches run.size() so end_pos_inclusive_end == 4
        assert_eq!(res.ops[2].end_pos_inclusive_end, 4);
    }

    #[test]
    fn ellipsis_truncation_and_hit_test() {
        let text = b"abcd";
        let positions = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(20.0, 0.0),
            Point::new(30.0, 0.0),
            Point::new(40.0, 0.0),
        ];
        let cidx = [0u32, 1, 2, 3, 4];
        let run = simple_run(&positions, &[], &cidx, 4, 4, 0);
        let clusters: Vec<LineClusterView> = (0..4)
            .map(|i| LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(i, i + 1),
                start_pos: i,
                end_pos: i + 1,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            })
            .collect();

        // maxWidth=28, ellipsis width=8 -> fits 2 clusters (20 + 8 <= 28)
        let plan = plan_ellipsis(
            28.0,
            40.0,
            IndexRange::new(0, 4),
            IndexRange::new(0, 4),
            IndexRange::new(0, 4),
            IndexRange::new(0, 4),
            IndexRange::new(0, 4),
            text,
            0,
            &clusters,
            false,
            |_| 8.0,
        );
        assert!(plan.found);
        assert_eq!(plan.new_cluster_end, 2);
        assert_eq!(plan.new_advance_x, 20.0);
        assert_eq!(plan.new_text_end, 2);

        // Hit test at x=12 (inside 'b' [10..20], left of midpoint 15 -> pos 1 Downstream)
        let props = [
            code_unit_flags::GRAPHEME_START | code_unit_flags::GLYPH_CLUSTER_START,
            code_unit_flags::GRAPHEME_START | code_unit_flags::GLYPH_CLUSTER_START,
            code_unit_flags::GRAPHEME_START | code_unit_flags::GLYPH_CLUSTER_START,
            code_unit_flags::GRAPHEME_START | code_unit_flags::GLYPH_CLUSTER_START,
            code_unit_flags::GRAPHEME_START | code_unit_flags::GLYPH_CLUSTER_START,
        ];
        let c_from_cu = [0, 1, 2, 3, 4];
        let utf16 = [0, 1, 2, 3, 4];
        let line = TextLineView {
            block_range: IndexRange::new(0, 1),
            text_excluding_spaces: IndexRange::new(0, 4),
            text: IndexRange::new(0, 4),
            text_including_newlines: IndexRange::new(0, 4),
            cluster_range: IndexRange::new(0, 4),
            ghost_cluster_range: IndexRange::new(0, 4),
            runs_in_visual_order: &[0],
            advance: Point::new(40.0, 14.0),
            offset: Point::new(0.0, 0.0),
            shift: 0.0,
            width_with_spaces: 40.0,
            ellipsis_run: None,
            hyphen_run: None,
            sizes: LineMetricsInternal::from_adl(-10.0, 4.0, 0.0),
            max_run_metrics: LineMetricsInternal::from_adl(-10.0, 4.0, 0.0),
            ascent_style: LineMetricStyle::Css,
            descent_style: LineMetricStyle::Css,
            is_first_line: true,
            is_last_line: true,
            para_direction: TextDirection::Ltr,
            para_align: TextAlign::Left,
            apply_rounding_hack: true,
            strut_enabled: false,
            strut_font_size: 14.0,
            strut_metrics: LineMetricsInternal::default(),
            max_width_with_trailing_spaces: 40.0,
            total_clusters_len: 5,
        };
        let hit1 = get_glyph_position_at_coordinate(
            &line,
            12.0,
            &[run],
            &[IndexRange::new(0, 4)],
            text,
            &props,
            &clusters,
            &c_from_cu,
            &utf16,
            &|_, _, _| 10.0,
        );
        assert_eq!(hit1, PositionWithAffinityData { position: 1, affinity: Affinity::Downstream });

        let hit2 = get_glyph_position_at_coordinate(
            &line,
            18.0,
            &[run],
            &[IndexRange::new(0, 4)],
            text,
            &props,
            &clusters,
            &c_from_cu,
            &utf16,
            &|_, _, _| 10.0,
        );
        assert_eq!(hit2, PositionWithAffinityData { position: 2, affinity: Affinity::Upstream });

        // Range rects for "bc" [1..3)
        let mut boxes = Vec::new();
        get_rects_for_range(
            &line,
            IndexRange::new(1, 3),
            RectHeightStyle::Tight,
            RectWidthStyle::Tight,
            &[run],
            &[IndexRange::new(0, 4)],
            text,
            &props,
            &clusters,
            &c_from_cu,
            &mut boxes,
            &|_, _, _| 10.0,
            |_, _, _, _| true,
        );
        assert_eq!(boxes.len(), 1);
        assert_eq!(boxes[0].rect.left, 10.0);
        assert_eq!(boxes[0].rect.right, 30.0);
    }

    #[test]
    fn format_and_affix_helpers() {
        assert_eq!(
            plan_format_line(TextAlign::Center, 100.0, 40.0, false, TextDirection::Ltr),
            FormatAction::SetShift(30.0)
        );
        assert_eq!(
            plan_format_line(TextAlign::Right, 100.0, 40.0, false, TextDirection::Ltr),
            FormatAction::SetShift(60.0)
        );
        assert_eq!(
            plan_format_line(TextAlign::Justify, 100.0, 40.0, false, TextDirection::Ltr),
            FormatAction::Justify
        );
        assert_eq!(
            plan_format_line(TextAlign::Justify, 100.0, 40.0, true, TextDirection::Rtl),
            FormatAction::SetShift(60.0)
        );
        assert_eq!(choose_affix_bidi_level(1, false, true), 0);
        assert_eq!(choose_affix_bidi_level(0, false, true), 1);
        assert_eq!(choose_affix_bidi_level(1, true, true), 1);
    }

    #[test]
    fn justify_ideographic_and_soft_hyphen() {
        // Two ideographs separated by a soft hyphen: [ideo(10), shy(0), ideo(10)], maxWidth=30
        // Only 1 patch between the two ideographs -> step = 10
        let positions = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(20.0, 0.0),
        ];
        let cidx = [0u32, 3, 5, 8];
        let run = simple_run(&positions, &[], &cidx, 8, 3, 0);
        let clusters = [
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(0, 3),
                start_pos: 0,
                end_pos: 1,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: true,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(3, 5),
                start_pos: 1,
                end_pos: 2,
                width: 0.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: true,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(5, 8),
                start_pos: 2,
                end_pos: 3,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: true,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
        ];
        let res = justify_line(
            30.0,
            0.0,
            20.0,
            20.0,
            TextDirection::Ltr,
            &[0],
            0,
            &[run],
            0,
            &clusters,
            IndexRange::new(0, 3),
            IndexRange::new(0, 3),
        );
        assert!(res.did_justify);
        assert_eq!(res.new_advance_x, 30.0);
        assert_eq!(res.ops[0].shift, 0.0);
        assert_eq!(res.ops[1].shift, 10.0);
        assert_eq!(res.ops[1].prev_shift, 0.0);
        // Second ideograph keeps prev_shift=0 because soft hyphen did not advance prev_shift
        assert_eq!(res.ops[2].shift, 10.0);
        assert_eq!(res.ops[2].prev_shift, 0.0);
    }

    #[test]
    fn hard_broken_ellipsis_with_crlf_and_spaces() {
        // "ab \r\n" -> clusters: 'a'(10), 'b'(10), ' '(5), '\r'(0), '\n'(0, hard)
        let text = b"ab \r\n";
        let clusters = [
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(0, 1),
                start_pos: 0,
                end_pos: 1,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(1, 2),
                start_pos: 1,
                end_pos: 2,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(2, 3),
                start_pos: 2,
                end_pos: 3,
                width: 5.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: true,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(3, 4),
                start_pos: 3,
                end_pos: 4,
                width: 0.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: true,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(4, 5),
                start_pos: 4,
                end_pos: 5,
                width: 0.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: true,
                is_hard_break: true,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
        ];
        // Line trimmed clusters = 0..2 (width 20), ghost = 0..5.
        // maxWidth = 30, ellipsis = 8 -> keeps 'a','b',' ' (20+5+8=33 > 30, drops ' ' -> 20+8=28 <= 30)
        let plan = plan_ellipsis(
            30.0,
            20.0,
            IndexRange::new(0, 2),
            IndexRange::new(0, 5),
            IndexRange::new(0, 3),
            IndexRange::new(0, 5),
            IndexRange::new(0, 2),
            text,
            0,
            &clusters,
            false,
            |_| 8.0,
        );
        assert!(plan.hard_broken);
        assert!(plan.found);
        assert_eq!(plan.new_cluster_end, 2);
        assert_eq!(plan.new_advance_x, 20.0);
        assert!(plan.set_width_with_spaces_to_line_width);
    }

    #[test]
    fn rtl_visual_reordering_and_placeholder_sort() {
        let pos0 = [Point::new(0.0, 0.0), Point::new(10.0, 0.0)];
        let pos1 = [Point::new(10.0, 0.0), Point::new(20.0, 0.0)];
        let cidx0 = [0u32, 3];
        let cidx1 = [0u32, 3];
        let r0 = LineRunView {
            index: 0,
            text_range: IndexRange::new(0, 3),
            cluster_range: IndexRange::new(0, 1),
            cluster_start: 0,
            size: 1,
            advance: Point::new(10.0, 10.0),
            offset: Point::new(0.0, 0.0),
            ascent: -10.0,
            descent: 0.0,
            leading: 0.0,
            correct_ascent: -10.0,
            correct_descent: 0.0,
            correct_leading: 0.0,
            height_multiplier: 0.0,
            baseline_shift: 0.0,
            bidi_level: 1,
            is_ellipsis: false,
            is_placeholder: true,
            is_cursive_script: false,
            positions: &pos0,
            just_shifts: &[],
            cluster_indexes: &cidx0,
        };
        let r1 = LineRunView {
            index: 1,
            text_range: IndexRange::new(3, 6),
            cluster_range: IndexRange::new(1, 2),
            cluster_start: 3,
            size: 1,
            advance: Point::new(10.0, 10.0),
            offset: Point::new(10.0, 0.0),
            ascent: -10.0,
            descent: 0.0,
            leading: 0.0,
            correct_ascent: -10.0,
            correct_descent: 0.0,
            correct_leading: 0.0,
            height_multiplier: 0.0,
            baseline_shift: 0.0,
            bidi_level: 1,
            is_ellipsis: false,
            is_placeholder: true,
            is_cursive_script: false,
            positions: &pos1,
            just_shifts: &[],
            cluster_indexes: &cidx1,
        };
        let runs = [r0, r1];
        let clusters = [
            LineClusterView {
                run_index: 0,
                text_range: IndexRange::new(0, 3),
                start_pos: 0,
                end_pos: 1,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
            LineClusterView {
                run_index: 1,
                text_range: IndexRange::new(3, 6),
                start_pos: 0,
                end_pos: 1,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_hard_break: false,
                is_ideographic: false,
                is_soft_hyphen: false,
                is_zero_width_default_ignorable: false,
            },
        ];
        // Visual order is reversed: run 1 at x=0..10, run 0 at x=10..20
        let init = init_text_line(0, 0, &[1, 0], &runs, &clusters, IndexRange::new(0, 2), IndexRange::new(0, 2));
        assert_eq!(init.runs_in_visual_order, vec![1, 0]);
        let line = TextLineView {
            block_range: IndexRange::new(0, 2),
            text_excluding_spaces: IndexRange::new(0, 6),
            text: IndexRange::new(0, 6),
            text_including_newlines: IndexRange::new(0, 6),
            cluster_range: IndexRange::new(0, 2),
            ghost_cluster_range: IndexRange::new(0, 2),
            runs_in_visual_order: &init.runs_in_visual_order,
            advance: Point::new(20.0, 10.0),
            offset: Point::new(0.0, 0.0),
            shift: 0.0,
            width_with_spaces: 20.0,
            ellipsis_run: None,
            hyphen_run: None,
            sizes: LineMetricsInternal::from_adl(-10.0, 0.0, 0.0),
            max_run_metrics: init.max_run_metrics,
            ascent_style: LineMetricStyle::Css,
            descent_style: LineMetricStyle::Css,
            is_first_line: true,
            is_last_line: true,
            para_direction: TextDirection::Rtl,
            para_align: TextAlign::Right,
            apply_rounding_hack: true,
            strut_enabled: false,
            strut_font_size: 14.0,
            strut_metrics: LineMetricsInternal::default(),
            max_width_with_trailing_spaces: 20.0,
            total_clusters_len: 3,
        };
        let mut boxes = Vec::new();
        let props = [code_unit_flags::GRAPHEME_START | code_unit_flags::GLYPH_CLUSTER_START; 7];
        let c_from_cu = [0, 0, 0, 1, 1, 1, 2];
        get_rects_for_placeholders(
            &line,
            &runs,
            b"\xEF\xBF\xBC\xEF\xBF\xBC",
            &props,
            &clusters,
            &c_from_cu,
            &mut boxes,
            &|_, _, _| 10.0,
        );
        // Returned in logical order: run 0 (at x=10..20) first, run 1 (at x=0..10) second!
        assert_eq!(boxes.len(), 2);
        assert_eq!(boxes[0].rect.left, 10.0);
        assert_eq!(boxes[0].rect.right, 20.0);
        assert_eq!(boxes[1].rect.left, 0.0);
        assert_eq!(boxes[1].rect.right, 10.0);
    }
}
