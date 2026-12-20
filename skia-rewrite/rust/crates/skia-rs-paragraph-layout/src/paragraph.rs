//! Safe Rust port of `ParagraphImpl.cpp`: layout state machine, code-unit property
//! scanning, cluster table construction (with default-ignorable sub-cluster splitting),
//! letter/word spacing application, single-run line-break fast path, strut & empty
//! metrics, block binary search, grapheme/cluster boundary queries, word boundary,
//! line lookup, and UTF-16 range snapping.

use crate::code_unit_flags;
use crate::run::{
    add_letter_spaces_evenly_cluster, classify_cluster, for_each_cluster_in_text_order,
    shift_cluster_positions, ClusterClassification,
};
use crate::{
    little_round_paragraph, nearly_zero, next_utf8, sk_scalar_nearly_zero, text_height_behavior,
    IndexRange, InternalState, LineMetricsInternal, Point, TextAlign, TextDirection, EMPTY_INDEX,
    EMPTY_RANGE, SCALAR_NEARLY_ZERO,
};

/// Matches `operator*(const TextRange& a, const TextRange& b)` in `ParagraphImpl.cpp`.
#[inline]
pub fn text_range_mul(a: IndexRange, b: IndexRange) -> IndexRange {
    a.mul_intersect(b)
}

/// Output of `plan_layout_state`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutStatePlan {
    pub floor_width: f32,
    pub new_state: InternalState,
    pub set_width: Option<f32>,
}

/// Matches the initial state transition in `ParagraphImpl::layout(rawWidth)`.
pub fn plan_layout_state(
    raw_width: f32,
    apply_rounding_hack: bool,
    current_state: InternalState,
    lines_len: usize,
    first_line_has_ellipsis: bool,
    longest_line: f32,
    old_width: f32,
) -> LayoutStatePlan {
    let floor_width = if apply_rounding_hack {
        raw_width.floor()
    } else {
        raw_width
    };

    if (!raw_width.is_finite() || longest_line <= floor_width)
        && current_state >= InternalState::LineBroken
        && lines_len == 1
        && !first_line_has_ellipsis
    {
        LayoutStatePlan {
            floor_width,
            new_state: InternalState::Shaped,
            set_width: Some(floor_width),
        }
    } else if current_state >= InternalState::LineBroken && old_width != floor_width {
        LayoutStatePlan {
            floor_width,
            new_state: InternalState::Shaped,
            set_width: None,
        }
    } else {
        LayoutStatePlan {
            floor_width,
            new_state: current_state,
            set_width: None,
        }
    }
}

/// Output of `compute_empty_layout_result`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmptyLayoutResult {
    pub width: f32,
    pub height: f32,
    pub alphabetic_baseline: f32,
    pub ideographic_baseline: f32,
    pub longest_line: f32,
}

/// Matches the empty-text branch of `ParagraphImpl::layout`.
pub fn compute_empty_layout_result(
    floor_width: f32,
    empty_metrics: LineMetricsInternal,
    strut_metrics: LineMetricsInternal,
    strut_enabled: bool,
    force_strut_height: bool,
) -> EmptyLayoutResult {
    let height = if strut_enabled && force_strut_height {
        strut_metrics.height()
    } else {
        empty_metrics.height()
    };
    EmptyLayoutResult {
        width: floor_width,
        height,
        alphabetic_baseline: empty_metrics.alphabetic_baseline(),
        ideographic_baseline: empty_metrics.ideographic_baseline(),
        // Matches `FLT_MIN - FLT_MAX`
        longest_line: f32::MIN_POSITIVE - f32::MAX,
    }
}

/// Matches the trailing intrinsic-width adjustment in `ParagraphImpl::layout`.
pub fn finalize_layout_intrinsic_widths(
    mut min_intrinsic: f32,
    mut max_intrinsic: f32,
    apply_rounding_hack: bool,
    max_lines: usize,
    unlimited_lines: bool,
    ellipsized: bool,
) -> (f32, f32) {
    if apply_rounding_hack {
        min_intrinsic = little_round_paragraph(min_intrinsic);
        max_intrinsic = little_round_paragraph(max_intrinsic);
    }
    if max_lines == 1 || (unlimited_lines && ellipsized) {
        min_intrinsic = max_intrinsic;
    }
    if max_intrinsic < min_intrinsic {
        max_intrinsic = min_intrinsic;
    }
    (min_intrinsic, max_intrinsic)
}

/// Output of `scan_code_unit_properties`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeUnitScanSummary {
    pub trailing_spaces: usize,
    pub has_line_breaks: bool,
    pub has_whitespaces_inside: bool,
    pub has_default_ignorables: bool,
}

/// Matches the flag scan in `ParagraphImpl::computeCodeUnitProperties`.
pub fn scan_code_unit_properties(props: &[u32], text_len: usize) -> CodeUnitScanSummary {
    let mut trailing_spaces = text_len;
    let mut first_whitespace = EMPTY_INDEX;
    let mut has_line_breaks = false;
    let mut has_default_ignorables = false;

    for (i, &flags) in props.iter().enumerate() {
        if (flags & code_unit_flags::PART_OF_WHITE_SPACE_BREAK)
            == code_unit_flags::PART_OF_WHITE_SPACE_BREAK
        {
            if trailing_spaces == text_len {
                trailing_spaces = i;
            }
            if first_whitespace == EMPTY_INDEX {
                first_whitespace = i;
            }
        } else {
            trailing_spaces = text_len;
        }
        if (flags & code_unit_flags::HARD_LINE_BREAK_BEFORE)
            == code_unit_flags::HARD_LINE_BREAK_BEFORE
        {
            has_line_breaks = true;
        }
        if (flags & code_unit_flags::DEFAULT_IGNORABLE) != 0 {
            has_default_ignorables = true;
        }
    }

    let has_whitespaces_inside = first_whitespace < trailing_spaces;
    CodeUnitScanSummary {
        trailing_spaces,
        has_line_breaks,
        has_whitespaces_inside,
        has_default_ignorables,
    }
}

/// Per-run input for `build_cluster_table`.
#[derive(Clone, Copy, Debug)]
pub struct BuildClusterRunInput<'a> {
    pub run_index: usize,
    pub is_placeholder: bool,
    pub left_to_right: bool,
    pub size: usize,
    pub text_range: IndexRange,
    pub utf8_begin: usize,
    pub utf8_end: usize,
    pub cluster_start: usize,
    pub advance_x: f32,
    pub cluster_indexes: &'a [u32],
    pub positions: &'a [Point],
    pub just_shifts: &'a [Point],
}

/// One cluster constructed by `build_cluster_table`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuiltCluster {
    pub run_index: usize,
    pub text_range: IndexRange,
    pub start_pos: usize,
    pub end_pos: usize,
    pub width: f32,
    pub half_letter_spacing: f32,
    pub classification: ClusterClassification,
    pub is_zero_width_default_ignorable: bool,
}

/// Output of `build_cluster_table`.
#[derive(Clone, Debug)]
pub struct BuildClusterTableResult {
    pub clusters: Vec<BuiltCluster>,
    pub run_cluster_ranges: Vec<IndexRange>,
    pub clusters_index_from_code_unit: Vec<usize>,
    pub max_intrinsic_width_delta: f32,
}

/// Complete safe Rust port of `ParagraphImpl::buildClusterTable()`.
pub fn build_cluster_table(
    text: &[u8],
    runs: &[BuildClusterRunInput<'_>],
    code_unit_props: &mut [u32],
    mut is_default_ignorable: impl FnMut(i32) -> bool,
) -> BuildClusterTableResult {
    let mut cluster_count = 1usize;
    for r in runs {
        cluster_count += if r.is_placeholder || r.size == 0 {
            1
        } else {
            r.size
        };
        code_unit_props[r.text_range.start] |=
            code_unit_flags::GRAPHEME_START | code_unit_flags::GLYPH_CLUSTER_START;
    }
    if let Some(last) = runs.last() {
        code_unit_props[last.text_range.end] |=
            code_unit_flags::GRAPHEME_START | code_unit_flags::GLYPH_CLUSTER_START;
    }

    let mut clusters = Vec::with_capacity(cluster_count);
    let mut run_cluster_ranges = Vec::with_capacity(runs.len());
    let mut clusters_index_from_code_unit = vec![EMPTY_INDEX; text.len() + 1];
    let mut max_intrinsic_width_delta = 0.0_f32;

    for r in runs {
        let run_start = clusters.len();
        if r.is_placeholder {
            for slot in &mut clusters_index_from_code_unit[r.text_range.start..r.text_range.end] {
                *slot = clusters.len();
            }
            let slice = &text[r.text_range.start..r.text_range.end];
            let cls = classify_cluster(slice, r.text_range, code_unit_props);
            clusters.push(BuiltCluster {
                run_index: r.run_index,
                text_range: r.text_range,
                start_pos: 0,
                end_pos: 1,
                width: r.advance_x,
                half_letter_spacing: 0.0_f32,
                classification: cls,
                is_zero_width_default_ignorable: false,
            });
            code_unit_props[r.text_range.start] |= code_unit_flags::SOFT_LINE_BREAK_BEFORE;
            code_unit_props[r.text_range.end] |= code_unit_flags::SOFT_LINE_BREAK_BEFORE;
        } else {
            for_each_cluster_in_text_order(
                r.size,
                r.left_to_right,
                r.text_range,
                r.utf8_begin,
                r.utf8_end,
                r.cluster_start,
                r.cluster_indexes,
                r.positions,
                Some(r.just_shifts),
                |span| {
                    if span.char_start >= span.char_end {
                        return;
                    }
                    let mut has_zero_width = false;
                    let mut has_visible = false;
                    if span.char_end - span.char_start == 1 && text[span.char_start] < 0x80 {
                        if is_default_ignorable(text[span.char_start] as i32) {
                            has_zero_width = true;
                        } else {
                            has_visible = true;
                        }
                    } else {
                        let mut pos = span.char_start;
                        while pos < span.char_end {
                            let u = next_utf8(&text[..span.char_end], &mut pos);
                            if u < 0 {
                                break;
                            }
                            if is_default_ignorable(u) {
                                has_zero_width = true;
                            } else {
                                has_visible = true;
                            }
                        }
                    }

                    if !has_zero_width || !has_visible {
                        let cid = clusters.len();
                        for slot in
                            &mut clusters_index_from_code_unit[span.char_start..span.char_end]
                        {
                            *slot = cid;
                        }
                        let tr = IndexRange::new(span.char_start, span.char_end);
                        let cls = classify_cluster(&text[tr.start..tr.end], tr, code_unit_props);
                        clusters.push(BuiltCluster {
                            run_index: r.run_index,
                            text_range: tr,
                            start_pos: span.glyph_start,
                            end_pos: span.glyph_end,
                            width: span.width,
                            half_letter_spacing: 0.0_f32,
                            classification: cls,
                            is_zero_width_default_ignorable: has_zero_width
                                && !has_visible
                                && sk_scalar_nearly_zero(span.width, SCALAR_NEARLY_ZERO),
                        });
                        code_unit_props[span.char_start] |= code_unit_flags::GLYPH_CLUSTER_START;
                        return;
                    }

                    // Split compound cluster into visible & zero-width grapheme segments
                    let mut sub_clusters: Vec<(IndexRange, bool)> = Vec::new();
                    let mut seg_start = span.char_start;
                    while seg_start < span.char_end {
                        let mut seg_end = seg_start + 1;
                        while seg_end < span.char_end
                            && (code_unit_props[seg_end] & code_unit_flags::GRAPHEME_START) == 0
                        {
                            seg_end += 1;
                        }

                        let mut seg_zero_width = true;
                        let mut seg_pos = seg_start;
                        while seg_pos < seg_end {
                            let u = next_utf8(&text[..seg_end], &mut seg_pos);
                            if u < 0 || !is_default_ignorable(u) {
                                seg_zero_width = false;
                                break;
                            }
                        }

                        if let Some(last_sub) = sub_clusters.last_mut() {
                            if last_sub.1 == seg_zero_width {
                                last_sub.0.end = seg_end;
                            } else {
                                sub_clusters
                                    .push((IndexRange::new(seg_start, seg_end), seg_zero_width));
                            }
                        } else {
                            sub_clusters
                                .push((IndexRange::new(seg_start, seg_end), seg_zero_width));
                        }
                        seg_start = seg_end;
                    }

                    let visible_count = sub_clusters.iter().filter(|s| !s.1).count();
                    let mut visible_emitted = false;
                    for (sub_range, is_zw) in sub_clusters {
                        let (g_start, g_end, sub_width) = if is_zw {
                            let g = if r.left_to_right {
                                if visible_emitted {
                                    span.glyph_end
                                } else {
                                    span.glyph_start
                                }
                            } else if visible_emitted {
                                span.glyph_start
                            } else {
                                span.glyph_end
                            };
                            (g, g, 0.0_f32)
                        } else {
                            visible_emitted = true;
                            let sw = if visible_count > 1 {
                                span.width / (visible_count as f32)
                            } else {
                                span.width
                            };
                            (span.glyph_start, span.glyph_end, sw)
                        };

                        let cid = clusters.len();
                        for slot in
                            &mut clusters_index_from_code_unit[sub_range.start..sub_range.end]
                        {
                            *slot = cid;
                        }
                        let cls = classify_cluster(
                            &text[sub_range.start..sub_range.end],
                            sub_range,
                            code_unit_props,
                        );
                        clusters.push(BuiltCluster {
                            run_index: r.run_index,
                            text_range: sub_range,
                            start_pos: g_start,
                            end_pos: g_end,
                            width: sub_width,
                            half_letter_spacing: 0.0_f32,
                            classification: cls,
                            is_zero_width_default_ignorable: is_zw,
                        });
                        code_unit_props[sub_range.start] |= code_unit_flags::GLYPH_CLUSTER_START;
                    }
                },
            );
        }

        code_unit_props[r.text_range.start] |= code_unit_flags::GLYPH_CLUSTER_START;
        run_cluster_ranges.push(IndexRange::new(run_start, clusters.len()));
        max_intrinsic_width_delta += r.advance_x;
    }

    // Sentinel cluster
    let sentinel_id = clusters.len();
    clusters_index_from_code_unit[text.len()] = sentinel_id;
    let sentinel_range = IndexRange::new(text.len(), text.len());
    let sentinel_cls = classify_cluster(&[], sentinel_range, code_unit_props);
    clusters.push(BuiltCluster {
        run_index: EMPTY_INDEX,
        text_range: sentinel_range,
        start_pos: 0,
        end_pos: 0,
        width: 0.0_f32,
        half_letter_spacing: 0.0_f32,
        classification: sentinel_cls,
        is_zero_width_default_ignorable: false,
    });

    // Invariant pass: no EMPTY_INDEX remains in clusters_index_from_code_unit
    let mut last_valid = 0usize;
    for slot in &mut clusters_index_from_code_unit {
        if *slot != EMPTY_INDEX {
            last_valid = *slot;
        } else {
            *slot = last_valid;
        }
    }

    BuildClusterTableResult {
        clusters,
        run_cluster_ranges,
        clusters_index_from_code_unit,
        max_intrinsic_width_delta,
    }
}

/// Block spacing attributes for `applySpacingAndBuildClusterTable`.
#[derive(Clone, Copy, Debug)]
pub struct SpacingBlockInput {
    pub range: IndexRange,
    pub letter_spacing: f32,
    pub word_spacing: f32,
}

/// Spacing strategy chosen by `classify_spacing_mode`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpacingMode {
    None,
    SimpleSingleRun { letter_spacing: f32 },
    Complex,
}

/// Matches the strategy selection in `ParagraphImpl::applySpacingAndBuildClusterTable`.
pub fn classify_spacing_mode(
    blocks: &[SpacingBlockInput],
    text_len: usize,
    runs_len: usize,
    has_whitespaces_inside: bool,
    letter_spacing_by_css_spec: bool,
    has_default_ignorables: bool,
) -> SpacingMode {
    let mut letter_spacing_styles = 0usize;
    let mut has_word_spacing = false;
    for b in blocks {
        if b.range.width() > 0 {
            if !sk_scalar_nearly_zero(b.letter_spacing, SCALAR_NEARLY_ZERO) {
                letter_spacing_styles += 1;
            }
            if !sk_scalar_nearly_zero(b.word_spacing, SCALAR_NEARLY_ZERO) {
                has_word_spacing = true;
            }
        }
    }
    if letter_spacing_styles == 0 && !has_word_spacing {
        return SpacingMode::None;
    }
    if letter_spacing_styles == 1
        && !has_word_spacing
        && blocks.len() == 1
        && blocks[0].range.width() == text_len
        && runs_len == 1
        && !(has_whitespaces_inside && letter_spacing_by_css_spec)
        && !has_default_ignorables
    {
        return SpacingMode::SimpleSingleRun {
            letter_spacing: blocks[0].letter_spacing,
        };
    }
    SpacingMode::Complex
}

/// Mutable run view for `apply_complex_spacing`.
pub struct SpacingRunMut<'a> {
    pub is_placeholder: bool,
    pub left_to_right: bool,
    pub is_cursive_script: bool,
    pub size: usize,
    pub cluster_range: IndexRange,
    pub advance_x: f32,
    pub positions: &'a mut [Point],
}

/// Mutable cluster data for `apply_complex_spacing`.
#[derive(Clone, Copy, Debug)]
pub struct SpacingClusterMut {
    pub run_index: usize,
    pub text_range: IndexRange,
    pub start_pos: usize,
    pub end_pos: usize,
    pub width: f32,
    pub half_letter_spacing: f32,
    pub is_whitespace_break: bool,
    pub is_soft_break: bool,
    pub is_zero_width_default_ignorable: bool,
}

/// Complete safe Rust port of the complex spacing loop in `ParagraphImpl::applySpacingAndBuildClusterTable`.
pub fn apply_complex_spacing(
    runs: &mut [SpacingRunMut<'_>],
    clusters: &mut [SpacingClusterMut],
    blocks: &[SpacingBlockInput],
    letter_spacing_by_css_spec: bool,
) {
    let mut shift = 0.0_f32;
    let mut so_far_whitespaces_only = true;
    let mut word_spacing_pending = false;
    let mut last_space_cluster: Option<usize> = None;

    for run_idx in 0..runs.len() {
        if runs[run_idx].is_placeholder {
            continue;
        }
        let cr = runs[run_idx].cluster_range;
        let ltr = runs[run_idx].left_to_right;
        let is_cursive = runs[run_idx].is_cursive_script;
        let run_size = runs[run_idx].size;
        let count = cr.width();

        for step in 0..count {
            let ci = if ltr {
                cr.start + step
            } else {
                cr.end - step - 1
            };

            let c_start = clusters[ci].start_pos;
            let c_end = clusters[ci].end_pos;
            let c_tr_start = clusters[ci].text_range.start;
            let c_ws = clusters[ci].is_whitespace_break;
            let c_soft = clusters[ci].is_soft_break;
            let c_zw = clusters[ci].is_zero_width_default_ignorable;
            let c_run_idx = clusters[ci].run_index;

            shift_cluster_positions(runs[run_idx].positions, run_size, c_start, c_end, shift);

            // Synchronize style block
            let mut bi = 0usize;
            while bi < blocks.len() {
                let br = blocks[bi].range;
                if c_tr_start >= br.start && c_tr_start < br.end {
                    break;
                }
                bi += 1;
            }
            let block = blocks[bi];

            if block.word_spacing != 0.0_f32 {
                if c_ws && c_soft {
                    if !so_far_whitespaces_only {
                        last_space_cluster = Some(ci);
                        word_spacing_pending = true;
                    }
                } else if word_spacing_pending {
                    let spacing = block.word_spacing;
                    let lsc_idx = last_space_cluster.unwrap();
                    let lsc_run_idx = clusters[lsc_idx].run_index;
                    let lsc_end_pos = clusters[lsc_idx].end_pos;

                    if c_run_idx != lsc_run_idx {
                        runs[lsc_run_idx].advance_x += spacing;
                        clusters[lsc_idx].width += spacing;
                        runs[lsc_run_idx].positions[lsc_end_pos].x += spacing;
                    } else {
                        runs[run_idx].advance_x += spacing;
                        clusters[lsc_idx].width += spacing;
                        if (c_end - c_start) == 0 && c_end == run_size && run_size > 0 {
                            runs[run_idx].positions[lsc_end_pos].x += spacing;
                        }
                    }

                    shift_cluster_positions(
                        runs[run_idx].positions,
                        run_size,
                        c_start,
                        c_end,
                        spacing,
                    );
                    shift += spacing;
                    word_spacing_pending = false;
                }
            }

            if !sk_scalar_nearly_zero(block.letter_spacing, SCALAR_NEARLY_ZERO) && !c_zw {
                if !is_cursive || (c_ws && letter_spacing_by_css_spec) {
                    let (add_shift, half_ls) = add_letter_spaces_evenly_cluster(
                        runs[run_idx].positions,
                        run_size,
                        c_start,
                        c_end,
                        block.letter_spacing,
                    );
                    runs[run_idx].advance_x += add_shift;
                    clusters[ci].width += add_shift;
                    clusters[ci].half_letter_spacing = half_ls;
                    shift += add_shift;
                }
            }

            if so_far_whitespaces_only && !c_ws {
                so_far_whitespaces_only = false;
            }
        }
    }
}

/// Output of `single_run_fast_path_line`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SingleRunFastPathResult {
    pub advance: Point,
    pub text_excluding_spaces: IndexRange,
    pub text_range: IndexRange,
    pub cluster_range: IndexRange,
    pub cluster_range_with_ghosts: IndexRange,
    pub width_with_spaces: f32,
    pub metrics: LineMetricsInternal,
    pub longest_line: f32,
    pub max_intrinsic_width: f32,
    pub min_intrinsic_width: f32,
}

/// Matches the single-run fast path in `ParagraphImpl::breakShapedTextIntoLines`.
#[allow(clippy::too_many_arguments)]
pub fn single_run_fast_path_line(
    text_len: usize,
    trailing_spaces_text_idx: usize,
    run_advance_x: f32,
    run_ascent: f32,
    run_descent: f32,
    run_leading: f32,
    run_correct_ascent: f32,
    run_correct_descent: f32,
    run_correct_leading: f32,
    run_baseline_shift: f32,
    text_height_behavior: u32,
    strut_enabled: bool,
    strut_force_height: bool,
    strut_metrics: LineMetricsInternal,
    cluster_widths: &[f32],
    cluster_is_whitespace: &[bool],
) -> SingleRunFastPathResult {
    let mut advance_x = run_advance_x;
    let mut metrics = LineMetricsInternal::new_clean(strut_force_height);
    metrics.add_run_values(
        run_correct_ascent + run_baseline_shift,
        run_correct_descent + run_baseline_shift,
        run_correct_leading,
        run_ascent + run_baseline_shift,
        run_descent + run_baseline_shift,
        run_leading,
    );

    if (text_height_behavior & text_height_behavior::DISABLE_FIRST_ASCENT) != 0 {
        metrics.ascent = metrics.raw_ascent;
    }
    if (text_height_behavior & text_height_behavior::DISABLE_LAST_DESCENT) != 0 {
        metrics.descent = metrics.raw_descent;
    }
    if strut_enabled {
        strut_metrics.update_line_metrics(&mut metrics);
    }

    let mut trailing_spaces = cluster_widths.len();
    loop {
        trailing_spaces -= 1;
        if !cluster_is_whitespace[trailing_spaces] {
            trailing_spaces += 1;
            break;
        }
        advance_x -= cluster_widths[trailing_spaces];
        if trailing_spaces == 0 {
            break;
        }
    }

    let advance_y = metrics.height();
    let longest_line = if nearly_zero(advance_x) {
        run_advance_x
    } else {
        advance_x
    };

    SingleRunFastPathResult {
        advance: Point::new(advance_x, advance_y),
        text_excluding_spaces: IndexRange::new(0, trailing_spaces_text_idx),
        text_range: IndexRange::new(0, text_len),
        cluster_range: IndexRange::new(0, trailing_spaces),
        cluster_range_with_ghosts: IndexRange::new(0, cluster_widths.len() - 1),
        width_with_spaces: run_advance_x,
        metrics,
        longest_line,
        max_intrinsic_width: run_advance_x,
        min_intrinsic_width: advance_x,
    }
}

/// Matches `ParagraphImpl::formatLines` infinite-width check.
#[inline]
pub fn format_lines_should_clear(
    max_width: f32,
    effective_align: TextAlign,
    para_direction: TextDirection,
) -> bool {
    let is_left_aligned = effective_align == TextAlign::Left
        || (effective_align == TextAlign::Justify && para_direction == TextDirection::Ltr);
    !max_width.is_finite() && !is_left_aligned
}

/// Matches `ParagraphImpl::resolveStrut` metrics calculation once font metrics are obtained.
#[allow(clippy::too_many_arguments)]
pub fn resolve_strut_metrics(
    font_ascent: f32,
    font_descent: f32,
    font_leading: f32,
    strut_font_size: f32,
    strut_height: f32,
    strut_leading_param: f32,
    height_override: bool,
    half_leading: bool,
    force_strut_height: bool,
) -> LineMetricsInternal {
    let strut_leading = if strut_leading_param < 0.0_f32 {
        0.0_f32
    } else {
        strut_leading_param * strut_font_size
    };

    let mut result = if height_override {
        let (strut_ascent, strut_descent) = if half_leading {
            let occupied_height = font_descent - font_ascent;
            let mut flexible_height = strut_height * strut_font_size - occupied_height;
            flexible_height /= 2.0_f32;
            (font_ascent - flexible_height, font_descent + flexible_height)
        } else {
            let strut_metrics_height = font_descent - font_ascent + font_leading;
            let mult = if strut_metrics_height == 0.0_f32 {
                strut_height
            } else {
                strut_height * strut_font_size / strut_metrics_height
            };
            (font_ascent * mult, font_descent * mult)
        };
        LineMetricsInternal::from_all(
            strut_ascent,
            strut_descent,
            strut_leading,
            font_ascent,
            font_descent,
            font_leading,
        )
    } else {
        LineMetricsInternal::from_adl(font_ascent, font_descent, strut_leading)
    };
    result.force_strut = force_strut_height;
    result
}

/// Matches `ParagraphImpl::computeEmptyMetrics` once font metrics are obtained.
#[allow(clippy::too_many_arguments)]
pub fn compute_empty_metrics(
    font_ascent: f32,
    font_descent: f32,
    font_leading: f32,
    empty_paragraph: bool,
    style_font_size: f32,
    style_height: f32,
    style_height_override: bool,
    style_half_leading: bool,
    text_height_behavior: u32,
    strut_enabled: bool,
    force_strut_height: bool,
    strut_metrics: LineMetricsInternal,
) -> LineMetricsInternal {
    let mut empty = LineMetricsInternal::from_adl(font_ascent, font_descent, font_leading);
    empty.force_strut = force_strut_height;

    if !force_strut_height && style_height_override {
        let intrinsic_height = empty.height();
        let strut_height = style_height * style_font_size;
        if style_half_leading {
            empty.update(
                empty.ascent,
                empty.descent,
                empty.leading + strut_height - intrinsic_height,
            );
        } else {
            let mult = strut_height / intrinsic_height;
            empty.update(empty.ascent * mult, empty.descent * mult, empty.leading * mult);
        }
    }

    if empty_paragraph {
        let disable_first =
            (text_height_behavior & text_height_behavior::DISABLE_FIRST_ASCENT)
                == text_height_behavior::DISABLE_FIRST_ASCENT;
        let disable_last =
            (text_height_behavior & text_height_behavior::DISABLE_LAST_DESCENT)
                == text_height_behavior::DISABLE_LAST_DESCENT;
        empty.update(
            if disable_first {
                empty.raw_ascent
            } else {
                empty.ascent
            },
            if disable_last {
                empty.raw_descent
            } else {
                empty.descent
            },
            empty.leading,
        );
    }

    if strut_enabled {
        strut_metrics.update_line_metrics(&mut empty);
    }

    empty
}

/// Matches `ParagraphImpl::findAllBlocks(TextRange textRange)`.
pub fn find_all_blocks(block_ranges: &[IndexRange], text_range: IndexRange) -> IndexRange {
    let first = block_ranges.partition_point(|b| b.end <= text_range.start);
    let mut last = first;
    while last < block_ranges.len() && block_ranges[last].start < text_range.end {
        last += 1;
    }
    if first == last {
        EMPTY_RANGE
    } else {
        IndexRange::new(first, last)
    }
}

/// Matches `ParagraphImpl::countSurroundingGraphemes`.
pub fn count_surrounding_graphemes(
    code_unit_props: &[u32],
    text_len: usize,
    text_range: IndexRange,
) -> Vec<usize> {
    let range = text_range.intersection(IndexRange::new(0, text_len));
    let mut graphemes = Vec::new();
    if (code_unit_props[range.start] & code_unit_flags::GRAPHEME_START) == 0 {
        graphemes.push(range.start);
    }
    for idx in range.start..range.end {
        if (code_unit_props[idx] & code_unit_flags::GRAPHEME_START) != 0 {
            graphemes.push(idx);
        }
    }
    graphemes
}

/// Matches `ParagraphImpl::findPreviousGraphemeBoundary`.
#[inline]
pub fn find_previous_grapheme_boundary(code_unit_props: &[u32], mut utf8: usize) -> usize {
    while utf8 > 0 && (code_unit_props[utf8] & code_unit_flags::GRAPHEME_START) == 0 {
        utf8 -= 1;
    }
    utf8
}

/// Matches `ParagraphImpl::findNextGraphemeBoundary`.
#[inline]
pub fn find_next_grapheme_boundary(
    code_unit_props: &[u32],
    text_len: usize,
    mut utf8: usize,
) -> usize {
    while utf8 < text_len && (code_unit_props[utf8] & code_unit_flags::GRAPHEME_START) == 0 {
        utf8 += 1;
    }
    utf8
}

/// Matches `ParagraphImpl::findNextGlyphClusterBoundary`.
#[inline]
pub fn find_next_glyph_cluster_boundary(
    code_unit_props: &[u32],
    text_len: usize,
    mut utf8: usize,
) -> usize {
    while utf8 < text_len && (code_unit_props[utf8] & code_unit_flags::GLYPH_CLUSTER_START) == 0 {
        utf8 += 1;
    }
    utf8
}

/// Matches `ParagraphImpl::findPreviousGlyphClusterBoundary`.
#[inline]
pub fn find_previous_glyph_cluster_boundary(code_unit_props: &[u32], mut utf8: usize) -> usize {
    while utf8 > 0 && (code_unit_props[utf8] & code_unit_flags::GLYPH_CLUSTER_START) == 0 {
        utf8 -= 1;
    }
    utf8
}

/// Maps a UTF-16 `[start, end)` query range in `ParagraphImpl::getRectsForRange` to a snapped UTF-8 range.
/// Returns `None` if the query is invalid / produces no boxes.
pub fn map_utf16_range_for_rects(
    start: u32,
    end: u32,
    text_len: usize,
    utf8_for_utf16: &[usize],
    code_unit_props: &[u32],
) -> Option<IndexRange> {
    let start_u = start as usize;
    let end_u = end as usize;
    if start_u >= end_u || start_u > utf8_for_utf16.len() || end_u == 0 {
        return None;
    }
    let mut text = IndexRange::new(text_len, text_len);
    if start_u < utf8_for_utf16.len() {
        let mut utf8 = utf8_for_utf16[start_u];
        if start_u > 0 && utf8_for_utf16[start_u - 1] == utf8 {
            utf8 = utf8_for_utf16[start_u + 1];
        }
        text.start = find_next_grapheme_boundary(code_unit_props, text_len, utf8);
    }
    if end_u < utf8_for_utf16.len() {
        let utf8 = find_previous_grapheme_boundary(code_unit_props, utf8_for_utf16[end_u]);
        text.end = utf8;
    }
    Some(text)
}

/// Selects the line index for `ParagraphImpl::getGlyphPositionAtCoordinate(dx, dy)`.
/// Each entry in `line_y_and_height` is `(offset_y, height)`.
pub fn select_line_for_y(line_y_and_height: &[(f32, f32)], dy: f32) -> Option<usize> {
    let last = line_y_and_height.len().checked_sub(1)?;
    for (i, &(offset_y, height)) in line_y_and_height.iter().enumerate() {
        if dy >= offset_y + height && i != last {
            continue;
        }
        return Some(i);
    }
    None
}

/// Matches `ParagraphImpl::getWordBoundary(unsigned offset)`.
pub fn find_word_boundary(words: &[usize], offset: u32) -> IndexRange {
    let off = offset as usize;
    let mut start = 0i32;
    let mut end = 0i32;
    for &word in words {
        if word <= off {
            start = word as i32;
            end = word as i32;
        } else {
            end = word as i32;
            break;
        }
    }
    IndexRange::new(start as u32 as usize, end as u32 as usize)
}

/// Matches `ParagraphImpl::getLineNumberAt(TextIndex codeUnitIndex)`.
pub fn find_line_number_at(
    line_text_with_newlines: &[IndexRange],
    text_len: usize,
    code_unit_index: usize,
) -> i32 {
    if code_unit_index >= text_len || line_text_with_newlines.is_empty() {
        return -1;
    }
    let mut start_line = 0usize;
    let mut end_line = line_text_with_newlines.len() - 1;
    if line_text_with_newlines[end_line].end <= code_unit_index {
        return -1;
    }

    while end_line > start_line {
        let mid_line = (end_line + start_line) / 2;
        let mid_range = line_text_with_newlines[mid_line];
        if code_unit_index < mid_range.start {
            end_line = mid_line - 1;
        } else if mid_range.end <= code_unit_index {
            start_line = mid_line + 1;
        } else {
            return mid_line as i32;
        }
    }
    start_line as i32
}

/// Matches `ParagraphImpl::getFontAt` run search.
pub fn find_font_run_at(run_text_ranges: &[IndexRange], code_unit_index: usize) -> Option<usize> {
    for (i, r) in run_text_ranges.iter().enumerate() {
        if r.start <= code_unit_index && code_unit_index < r.end {
            return Some(i);
        }
    }
    None
}

/// Invalidation flags for `ParagraphImpl::setState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateInvalidation {
    pub clear_runs_and_clusters: bool,
    pub clear_lines: bool,
    pub clear_picture: bool,
}

/// Matches `ParagraphImpl::setState`.
pub fn plan_set_state(old_state: InternalState, new_state: InternalState) -> StateInvalidation {
    if old_state <= new_state {
        return StateInvalidation {
            clear_runs_and_clusters: false,
            clear_lines: false,
            clear_picture: false,
        };
    }
    match new_state {
        InternalState::Unknown | InternalState::Indexed => StateInvalidation {
            clear_runs_and_clusters: true,
            clear_lines: true,
            clear_picture: true,
        },
        InternalState::Shaped => StateInvalidation {
            clear_runs_and_clusters: false,
            clear_lines: true,
            clear_picture: true,
        },
        InternalState::LineBroken => StateInvalidation {
            clear_runs_and_clusters: false,
            clear_lines: false,
            clear_picture: true,
        },
        InternalState::Formatted | InternalState::Drawn => StateInvalidation {
            clear_runs_and_clusters: false,
            clear_lines: false,
            clear_picture: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_all_blocks_binary_search() {
        let blocks = [
            IndexRange::new(0, 5),
            IndexRange::new(5, 10),
            IndexRange::new(10, 15),
        ];
        assert_eq!(find_all_blocks(&blocks, IndexRange::new(3, 12)), IndexRange::new(0, 3));
        assert_eq!(find_all_blocks(&blocks, IndexRange::new(5, 10)), IndexRange::new(1, 2));
        assert_eq!(find_all_blocks(&blocks, IndexRange::new(20, 25)), EMPTY_RANGE);
    }

    #[test]
    fn line_number_and_word_boundary() {
        let lines = [
            IndexRange::new(0, 5),
            IndexRange::new(5, 10),
            IndexRange::new(10, 14),
        ];
        assert_eq!(find_line_number_at(&lines, 14, 0), 0);
        assert_eq!(find_line_number_at(&lines, 14, 4), 0);
        assert_eq!(find_line_number_at(&lines, 14, 5), 1);
        assert_eq!(find_line_number_at(&lines, 14, 13), 2);
        assert_eq!(find_line_number_at(&lines, 14, 14), -1);

        let words = [0, 5, 6, 11];
        assert_eq!(find_word_boundary(&words, 0), IndexRange::new(0, 5));
        assert_eq!(find_word_boundary(&words, 5), IndexRange::new(5, 6));
        assert_eq!(find_word_boundary(&words, 7), IndexRange::new(6, 11));
        assert_eq!(find_word_boundary(&words, 11), IndexRange::new(11, 11));
    }

    #[test]
    fn strut_and_empty_metrics() {
        let strut = resolve_strut_metrics(-10.0, 4.0, 2.0, 16.0, 2.0, 0.5, true, false, false);
        // strut_metrics_height = 4 - (-10) + 2 = 16; mult = 2*16/16 = 2 -> ascent=-20, descent=8, leading=8
        assert_eq!(strut.ascent, -20.0);
        assert_eq!(strut.descent, 8.0);
        assert_eq!(strut.leading, 8.0);
        assert_eq!(strut.raw_ascent, -10.0);
        assert_eq!(strut.raw_descent, 4.0);

        let empty = compute_empty_metrics(
            -10.0,
            4.0,
            0.0,
            true,
            14.0,
            2.0,
            true,
            true,
            0,
            false,
            false,
            LineMetricsInternal::default(),
        );
        // intrinsic = 14, target = 28 -> leading = 14
        assert_eq!(empty.leading, 14.0);
        assert_eq!(empty.height(), 28.0);
    }

    #[test]
    fn build_cluster_table_splits_default_ignorables() {
        // "a\u{200B}b" -> 5 bytes: 'a'(0), ZWSP(1..4), 'b'(4)
        let text = "a\u{200B}b".as_bytes();
        let mut props = vec![0u32; text.len() + 1];
        props[0] = code_unit_flags::GRAPHEME_START;
        props[1] = code_unit_flags::GRAPHEME_START | code_unit_flags::DEFAULT_IGNORABLE;
        props[4] = code_unit_flags::GRAPHEME_START;
        props[5] = code_unit_flags::GRAPHEME_START;

        // Single compound glyph cluster covering all 5 bytes (width 20)
        let positions = [Point::new(0.0, 0.0), Point::new(20.0, 0.0)];
        let cidx = [0u32, 5];
        let run = BuildClusterRunInput {
            run_index: 0,
            is_placeholder: false,
            left_to_right: true,
            size: 1,
            text_range: IndexRange::new(0, 5),
            utf8_begin: 0,
            utf8_end: 5,
            cluster_start: 0,
            advance_x: 20.0,
            cluster_indexes: &cidx,
            positions: &positions,
            just_shifts: &[],
        };
        let res = build_cluster_table(text, &[run], &mut props, |u| u == 0x200B);
        // 3 sub-clusters ('a', ZWSP, 'b') + 1 sentinel = 4
        assert_eq!(res.clusters.len(), 4);
        assert_eq!(res.clusters[0].text_range, IndexRange::new(0, 1));
        assert_eq!(res.clusters[0].width, 10.0);
        assert!(!res.clusters[0].is_zero_width_default_ignorable);

        assert_eq!(res.clusters[1].text_range, IndexRange::new(1, 4));
        assert_eq!(res.clusters[1].width, 0.0);
        assert!(res.clusters[1].is_zero_width_default_ignorable);

        assert_eq!(res.clusters[2].text_range, IndexRange::new(4, 5));
        assert_eq!(res.clusters[2].width, 10.0);
        assert!(!res.clusters[2].is_zero_width_default_ignorable);
    }

    #[test]
    fn complex_spacing_word_and_letter() {
        // "a b" -> 3 clusters in 1 LTR run
        let mut positions = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(15.0, 0.0),
            Point::new(25.0, 0.0),
        ];
        let mut runs = [SpacingRunMut {
            is_placeholder: false,
            left_to_right: true,
            is_cursive_script: false,
            size: 3,
            cluster_range: IndexRange::new(0, 3),
            advance_x: 25.0,
            positions: &mut positions,
        }];
        let mut clusters = [
            SpacingClusterMut {
                run_index: 0,
                text_range: IndexRange::new(0, 1),
                start_pos: 0,
                end_pos: 1,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_soft_break: false,
                is_zero_width_default_ignorable: false,
            },
            SpacingClusterMut {
                run_index: 0,
                text_range: IndexRange::new(1, 2),
                start_pos: 1,
                end_pos: 2,
                width: 5.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: true,
                is_soft_break: true,
                is_zero_width_default_ignorable: false,
            },
            SpacingClusterMut {
                run_index: 0,
                text_range: IndexRange::new(2, 3),
                start_pos: 2,
                end_pos: 3,
                width: 10.0,
                half_letter_spacing: 0.0,
                is_whitespace_break: false,
                is_soft_break: false,
                is_zero_width_default_ignorable: false,
            },
        ];
        let blocks = [SpacingBlockInput {
            range: IndexRange::new(0, 3),
            letter_spacing: 2.0,
            word_spacing: 4.0,
        }];
        apply_complex_spacing(&mut runs, &mut clusters, &blocks, false);
        // 'a': +2 letter -> w=12, pos[0]=0
        // ' ': shifted by 2 -> pos[1]=12, +2 letter -> w=7, word_spacing pending
        // 'b': shifted by 4 (prev), +4 word spacing applied to ' ' (w=11) and 'b' shifted +4 -> pos[2]=23, +2 letter -> w=12, pos[3]=35
        assert_eq!(clusters[0].width, 12.0);
        assert_eq!(clusters[1].width, 11.0);
        assert_eq!(clusters[2].width, 12.0);
        assert_eq!(runs[0].advance_x, 35.0);
        assert_eq!(runs[0].positions[0].x, 0.0);
        assert_eq!(runs[0].positions[1].x, 12.0);
        assert_eq!(runs[0].positions[2].x, 23.0);
        assert_eq!(runs[0].positions[3].x, 35.0);
    }
}
