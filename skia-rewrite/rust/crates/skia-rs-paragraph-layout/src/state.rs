//! Safe Rust-owned paragraph layout state (`ParagraphState`) eliminating per-call
//! C++ -> Rust repacking of runs, clusters, style block ranges, and text lines.

use crate::code_unit_flags;
use crate::paragraph::{
    self, BuildClusterRunInput, BuildClusterTableResult, CodeUnitScanSummary, SpacingBlockInput,
    SpacingClusterMut, SpacingRunMut,
};
use crate::run::{self, cluster_trimmed_width, run_position_x};
use crate::text_line::{
    self, ClipContextData, EllipsisPlan, JustifyResult, LineClusterView, LineMetricsSummary,
    LineRunView, PositionWithAffinityData, SingleRunStyleSegment, TextBoxData, TextLineInitResult,
    TextLineView,
};
use crate::text_wrapper::{self, WrapClusterInput, WrapConfig, WrapResult, WrapRunInput};
use crate::{
    IndexRange, LineMetricStyle, LineMetricsInternal, PlaceholderAlignment, Point, RectHeightStyle,
    RectWidthStyle, StyleType, TextAlign, TextBaseline, TextDirection, EMPTY_INDEX,
};

/// Owned shaped run stored inside `ParagraphState`.
#[derive(Clone, Debug)]
pub struct OwnedRun {
    pub index: usize,
    pub text_range: IndexRange,
    pub cluster_range: IndexRange,
    pub utf8_begin: usize,
    pub utf8_end: usize,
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
    pub font_size: f32,
    pub use_half_leading: bool,
    pub baseline_shift: f32,
    pub bidi_level: u8,
    pub is_ellipsis: bool,
    pub is_placeholder: bool,
    pub is_cursive_script: bool,
    pub placeholder_alignment: PlaceholderAlignment,
    pub placeholder_baseline: TextBaseline,
    pub placeholder_height: f32,
    pub placeholder_baseline_offset: f32,
    pub positions: Vec<Point>,
    pub just_shifts: Vec<Point>,
    pub cluster_indexes: Vec<u32>,
}

impl OwnedRun {
    #[inline]
    pub fn left_to_right(&self) -> bool {
        self.bidi_level % 2 == 0
    }

    #[inline]
    pub fn as_line_run_view(&self) -> LineRunView<'_> {
        LineRunView {
            index: self.index,
            text_range: self.text_range,
            cluster_range: self.cluster_range,
            cluster_start: self.cluster_start,
            size: self.size,
            advance: self.advance,
            offset: self.offset,
            ascent: self.ascent,
            descent: self.descent,
            leading: self.leading,
            correct_ascent: self.correct_ascent,
            correct_descent: self.correct_descent,
            correct_leading: self.correct_leading,
            height_multiplier: self.height_multiplier,
            baseline_shift: self.baseline_shift,
            bidi_level: self.bidi_level,
            is_ellipsis: self.is_ellipsis,
            is_placeholder: self.is_placeholder,
            is_cursive_script: self.is_cursive_script,
            positions: &self.positions,
            just_shifts: &self.just_shifts,
            cluster_indexes: &self.cluster_indexes,
        }
    }

    #[inline]
    pub fn as_wrap_run_input(&self) -> WrapRunInput {
        WrapRunInput {
            is_placeholder: self.is_placeholder,
            ascent: self.ascent,
            descent: self.descent,
            leading: self.leading,
            correct_ascent: self.correct_ascent,
            correct_descent: self.correct_descent,
            correct_leading: self.correct_leading,
            height_multiplier: self.height_multiplier,
            font_size: self.font_size,
            use_half_leading: self.use_half_leading,
            baseline_shift: self.baseline_shift,
            placeholder_alignment: self.placeholder_alignment,
            placeholder_baseline: self.placeholder_baseline,
            placeholder_height: self.placeholder_height,
            placeholder_baseline_offset: self.placeholder_baseline_offset,
        }
    }
}

/// Owned laid-out line stored inside `ParagraphState`.
#[derive(Clone, Debug)]
pub struct OwnedTextLine {
    pub block_range: IndexRange,
    pub text_excluding_spaces: IndexRange,
    pub text: IndexRange,
    pub text_including_newlines: IndexRange,
    pub cluster_range: IndexRange,
    pub ghost_cluster_range: IndexRange,
    pub runs_in_visual_order: Vec<usize>,
    pub advance: Point,
    pub offset: Point,
    pub shift: f32,
    pub width_with_spaces: f32,
    pub ellipsis_run: Option<OwnedRun>,
    pub hyphen_run: Option<OwnedRun>,
    pub sizes: LineMetricsInternal,
    pub max_run_metrics: LineMetricsInternal,
    pub ascent_style: LineMetricStyle,
    pub descent_style: LineMetricStyle,
}

/// Persistent Rust-owned layout state held behind an opaque pointer on `ParagraphImpl`.
#[derive(Clone, Debug)]
pub struct ParagraphState {
    pub text: Vec<u8>,
    pub block_ranges: Vec<IndexRange>,
    pub code_unit_props: Vec<u32>,
    pub clusters_from_cu: Vec<usize>,
    pub utf8_for_utf16: Vec<usize>,
    pub utf16_for_utf8: Vec<usize>,

    pub runs: Vec<OwnedRun>,
    pub clusters: Vec<LineClusterView>,
    pub cluster_intra_word: Vec<bool>,
    pub lines: Vec<OwnedTextLine>,

    pub para_direction: TextDirection,
    pub para_align: TextAlign,
    pub apply_rounding_hack: bool,
    pub strut_enabled: bool,
    pub strut_font_size: f32,
    pub strut_metrics: LineMetricsInternal,
    pub max_width_with_trailing_spaces: f32,
}

impl ParagraphState {
    pub fn new(
        block_ranges: Vec<IndexRange>,
        para_direction: TextDirection,
        para_align: TextAlign,
        apply_rounding_hack: bool,
        strut_enabled: bool,
        strut_font_size: f32,
    ) -> Self {
        Self {
            text: Vec::new(),
            block_ranges,
            code_unit_props: Vec::new(),
            clusters_from_cu: Vec::new(),
            utf8_for_utf16: Vec::new(),
            utf16_for_utf8: Vec::new(),
            runs: Vec::new(),
            clusters: Vec::new(),
            cluster_intra_word: Vec::new(),
            lines: Vec::new(),
            para_direction,
            para_align,
            apply_rounding_hack,
            strut_enabled,
            strut_font_size,
            strut_metrics: LineMetricsInternal::default(),
            max_width_with_trailing_spaces: 0.0,
        }
    }

    pub fn set_text_and_props(&mut self, text: &[u8], props: &[u32]) -> CodeUnitScanSummary {
        self.text.clear();
        self.text.extend_from_slice(text);
        self.code_unit_props.clear();
        self.code_unit_props.extend_from_slice(props);
        paragraph::scan_code_unit_properties(&self.code_unit_props, self.text.len())
    }

    pub fn set_utf16_mapping(&mut self, utf8_for_utf16: &[usize], utf16_for_utf8: &[usize]) {
        self.utf8_for_utf16.clear();
        self.utf8_for_utf16.extend_from_slice(utf8_for_utf16);
        self.utf16_for_utf8.clear();
        self.utf16_for_utf8.extend_from_slice(utf16_for_utf8);
    }

    pub fn clear_shaped(&mut self) {
        self.runs.clear();
        self.clusters.clear();
        self.cluster_intra_word.clear();
        self.clusters_from_cu.clear();
    }

    pub fn clear_lines(&mut self) {
        self.lines.clear();
    }

    pub fn reset_shifts(&mut self) {
        for r in &mut self.runs {
            r.just_shifts.clear();
        }
    }

    #[inline]
    fn is_soft_break(&self, cluster: &LineClusterView) -> bool {
        self.code_unit_props
            .get(cluster.text_range.end)
            .is_some_and(|&f| {
                (f & code_unit_flags::SOFT_LINE_BREAK_BEFORE)
                    == code_unit_flags::SOFT_LINE_BREAK_BEFORE
            })
    }

    /// Populates `runs`, builds clusters + `clusters_from_cu` directly into `self`,
    /// and returns the `BuildClusterTableResult` so C++ can mirror `fClusters` without
    /// reclassifying clusters.
    pub fn build_cluster_table(
        &mut self,
        runs: Vec<OwnedRun>,
        is_default_ignorable: impl FnMut(i32) -> bool,
    ) -> BuildClusterTableResult {
        self.runs = runs;
        let run_inputs: Vec<BuildClusterRunInput<'_>> = self
            .runs
            .iter()
            .map(|r| BuildClusterRunInput {
                run_index: r.index,
                is_placeholder: r.is_placeholder,
                left_to_right: r.left_to_right(),
                size: r.size,
                text_range: r.text_range,
                utf8_begin: r.utf8_begin,
                utf8_end: r.utf8_end,
                cluster_start: r.cluster_start,
                advance_x: r.advance.x,
                cluster_indexes: &r.cluster_indexes,
                positions: &r.positions,
                just_shifts: &r.just_shifts,
            })
            .collect();

        let res = paragraph::build_cluster_table(
            &self.text,
            &run_inputs,
            &mut self.code_unit_props,
            is_default_ignorable,
        );

        self.clusters.clear();
        self.clusters.reserve(res.clusters.len());
        self.cluster_intra_word.clear();
        self.cluster_intra_word.reserve(res.clusters.len());
        for bc in &res.clusters {
            self.clusters.push(LineClusterView {
                run_index: bc.run_index,
                text_range: bc.text_range,
                start_pos: bc.start_pos,
                end_pos: bc.end_pos,
                width: bc.width,
                half_letter_spacing: bc.half_letter_spacing,
                is_whitespace_break: bc.classification.is_whitespace_break,
                is_hard_break: bc.classification.is_hard_break,
                is_ideographic: bc.classification.is_ideographic,
                is_soft_hyphen: bc.classification.is_soft_hyphen,
                is_zero_width_default_ignorable: bc.is_zero_width_default_ignorable,
            });
            self.cluster_intra_word
                .push(bc.classification.is_intra_word_break);
        }
        for (i, &range) in res.run_cluster_ranges.iter().enumerate() {
            if let Some(r) = self.runs.get_mut(i) {
                r.cluster_range = range;
            }
        }
        self.clusters_from_cu = res.clusters_index_from_code_unit.clone();
        res
    }

    /// Applies complex letter/word spacing directly onto owned `runs` and `clusters`.
    pub fn apply_complex_spacing(
        &mut self,
        blocks: &[SpacingBlockInput],
        letter_spacing_by_css_spec: bool,
    ) {
        let mut spacing_clusters: Vec<SpacingClusterMut> = self
            .clusters
            .iter()
            .map(|c| SpacingClusterMut {
                run_index: c.run_index,
                text_range: c.text_range,
                start_pos: c.start_pos,
                end_pos: c.end_pos,
                width: c.width,
                half_letter_spacing: c.half_letter_spacing,
                is_whitespace_break: c.is_whitespace_break,
                is_soft_break: self.is_soft_break(c),
                is_zero_width_default_ignorable: c.is_zero_width_default_ignorable,
            })
            .collect();

        let mut spacing_runs: Vec<SpacingRunMut<'_>> = self
            .runs
            .iter_mut()
            .map(|r| SpacingRunMut {
                is_placeholder: r.is_placeholder,
                left_to_right: r.bidi_level % 2 == 0,
                is_cursive_script: r.is_cursive_script,
                size: r.size,
                cluster_range: r.cluster_range,
                advance_x: r.advance.x,
                positions: &mut r.positions,
            })
            .collect();

        paragraph::apply_complex_spacing(
            &mut spacing_runs,
            &mut spacing_clusters,
            blocks,
            letter_spacing_by_css_spec,
        );

        let new_advances: Vec<f32> = spacing_runs.iter().map(|r| r.advance_x).collect();
        drop(spacing_runs);
        for (r, adv) in self.runs.iter_mut().zip(new_advances) {
            r.advance.x = adv;
        }
        for (dst, src) in self.clusters.iter_mut().zip(spacing_clusters.iter()) {
            dst.width = src.width;
            dst.half_letter_spacing = src.half_letter_spacing;
        }
    }

    /// Runs `TextWrapper::break_text_into_lines` directly from owned runs/clusters.
    pub fn wrap_lines(
        &mut self,
        cfg: WrapConfig,
        soft_hyphen_width: impl FnMut(usize) -> f32,
    ) -> WrapResult {
        let mut wrap_runs: Vec<WrapRunInput> =
            self.runs.iter().map(OwnedRun::as_wrap_run_input).collect();
        let wrap_clusters: Vec<WrapClusterInput> = self
            .clusters
            .iter()
            .enumerate()
            .map(|(idx, c)| {
                let trimmed_width_end = if let Some(r) = self.runs.get(c.run_index) {
                    if !r.is_placeholder {
                        let px_end = run_position_x(&r.positions, Some(&r.just_shifts), c.end_pos);
                        let px_start =
                            run_position_x(&r.positions, Some(&r.just_shifts), c.start_pos);
                        cluster_trimmed_width(px_end, px_start, c.width)
                    } else {
                        c.width
                    }
                } else {
                    c.width
                };
                WrapClusterInput {
                    run_index: c.run_index,
                    text_range: c.text_range,
                    start_pos: c.start_pos,
                    end_pos: c.end_pos,
                    width: c.width,
                    trimmed_width_end,
                    is_whitespace_break: c.is_whitespace_break,
                    is_intra_word_break: self.cluster_intra_word.get(idx).copied().unwrap_or(false),
                    is_hard_break: c.is_hard_break,
                    is_soft_break: self.is_soft_break(c),
                    is_soft_hyphen: c.is_soft_hyphen,
                }
            })
            .collect();

        let res = text_wrapper::break_text_into_lines(
            &mut wrap_runs,
            &wrap_clusters,
            &cfg,
            soft_hyphen_width,
        );

        // Apply placeholder run metric updates directly into owned runs.
        for upd in &res.placeholder_updates {
            if let Some(r) = self.runs.get_mut(upd.run_index) {
                r.ascent = upd.metrics.ascent;
                r.descent = upd.metrics.descent;
                r.leading = upd.metrics.leading;
                r.correct_ascent = upd.metrics.correct_ascent;
                r.correct_descent = upd.metrics.correct_descent;
                r.correct_leading = upd.metrics.correct_leading;
            }
        }
        if res.max_width_with_trailing_spaces > self.max_width_with_trailing_spaces {
            self.max_width_with_trailing_spaces = res.max_width_with_trailing_spaces;
        }
        res
    }

    #[allow(clippy::too_many_arguments)]
    pub fn add_line(
        &mut self,
        offset: Point,
        advance: Point,
        block_range: IndexRange,
        text_excluding_spaces: IndexRange,
        text: IndexRange,
        text_including_newlines: IndexRange,
        cluster_range: IndexRange,
        ghost_cluster_range: IndexRange,
        width_with_spaces: f32,
        sizes: LineMetricsInternal,
        first_run_index: usize,
        num_runs: usize,
        logical_order: &[i32],
    ) -> TextLineInitResult {
        let run_views: Vec<LineRunView<'_>> = self.runs
            [first_run_index..first_run_index + num_runs]
            .iter()
            .map(OwnedRun::as_line_run_view)
            .collect();
        let cluster_base = ghost_cluster_range.start;
        let cluster_slice = &self.clusters[ghost_cluster_range.start..ghost_cluster_range.end];

        let init = text_line::init_text_line(
            first_run_index,
            cluster_base,
            logical_order,
            &run_views,
            cluster_slice,
            cluster_range,
            ghost_cluster_range,
        );

        self.lines.push(OwnedTextLine {
            block_range,
            text_excluding_spaces,
            text,
            text_including_newlines,
            cluster_range,
            ghost_cluster_range,
            runs_in_visual_order: init.runs_in_visual_order.clone(),
            advance,
            offset,
            shift: init.shift,
            width_with_spaces,
            ellipsis_run: None,
            hyphen_run: None,
            sizes,
            max_run_metrics: init.max_run_metrics,
            ascent_style: LineMetricStyle::Css,
            descent_style: LineMetricStyle::Css,
        });
        init
    }

    #[inline]
    pub fn line_view(&self, line_idx: usize) -> TextLineView<'_> {
        let l = &self.lines[line_idx];
        TextLineView {
            block_range: l.block_range,
            text_excluding_spaces: l.text_excluding_spaces,
            text: l.text,
            text_including_newlines: l.text_including_newlines,
            cluster_range: l.cluster_range,
            ghost_cluster_range: l.ghost_cluster_range,
            runs_in_visual_order: &l.runs_in_visual_order,
            advance: l.advance,
            offset: l.offset,
            shift: l.shift,
            width_with_spaces: l.width_with_spaces,
            ellipsis_run: l.ellipsis_run.as_ref().map(OwnedRun::as_line_run_view),
            hyphen_run: l.hyphen_run.as_ref().map(OwnedRun::as_line_run_view),
            sizes: l.sizes,
            max_run_metrics: l.max_run_metrics,
            ascent_style: l.ascent_style,
            descent_style: l.descent_style,
            is_first_line: line_idx == 0,
            is_last_line: line_idx + 1 == self.lines.len(),
            para_direction: self.para_direction,
            para_align: self.para_align,
            apply_rounding_hack: self.apply_rounding_hack,
            strut_enabled: self.strut_enabled,
            strut_font_size: self.strut_font_size,
            strut_metrics: self.strut_metrics,
            max_width_with_trailing_spaces: self.max_width_with_trailing_spaces,
            total_clusters_len: self.clusters.len(),
        }
    }

    #[inline]
    fn build_run_views(&self) -> Vec<LineRunView<'_>> {
        self.runs.iter().map(OwnedRun::as_line_run_view).collect()
    }

    pub fn line_justify(&mut self, line_idx: usize, max_width: f32) -> JustifyResult {
        let l = &self.lines[line_idx];
        let hyphen_adv = l.hyphen_run.as_ref().map_or(0.0_f32, |h| h.advance.x);
        let run_views = self.build_run_views();
        let cluster_base = l.ghost_cluster_range.start;
        let cluster_slice = &self.clusters[l.ghost_cluster_range.start..l.ghost_cluster_range.end];
        let res = text_line::justify_line(
            max_width,
            hyphen_adv,
            l.advance.x,
            l.width_with_spaces,
            self.para_direction,
            &l.runs_in_visual_order,
            0,
            &run_views,
            cluster_base,
            cluster_slice,
            l.cluster_range,
            l.ghost_cluster_range,
        );
        if let Some(s) = res.new_shift {
            self.lines[line_idx].shift = s;
        }
        if res.did_justify {
            for op in &res.ops {
                if let Some(r) = self.runs.get_mut(op.run_index) {
                    if r.just_shifts.is_empty() {
                        r.just_shifts.resize(r.size + 1, Point::new(0.0, 0.0));
                    }
                    for pos in op.start_pos..op.end_pos_inclusive_end {
                        if let Some(slot) = r.just_shifts.get_mut(pos) {
                            *slot = Point::new(op.shift, op.prev_shift);
                        }
                    }
                }
            }
            self.lines[line_idx].width_with_spaces = res.new_width_with_spaces;
            self.lines[line_idx].advance.x = res.new_advance_x;
        }
        res
    }

    pub fn line_plan_ellipsis(
        &self,
        line_idx: usize,
        max_width: f32,
        ignore_ellipsize_truncated_lines: bool,
        shape_for_cluster: impl FnMut(usize) -> f32,
    ) -> EllipsisPlan {
        let l = &self.lines[line_idx];
        let cluster_base = l.ghost_cluster_range.start;
        let cluster_slice = &self.clusters[l.ghost_cluster_range.start..l.ghost_cluster_range.end];
        text_line::plan_ellipsis(
            max_width,
            l.advance.x,
            l.cluster_range,
            l.ghost_cluster_range,
            l.text,
            l.text_including_newlines,
            l.text_excluding_spaces,
            &self.text,
            cluster_base,
            cluster_slice,
            ignore_ellipsize_truncated_lines,
            shape_for_cluster,
        )
    }

    pub fn line_iterate_clusters_order(
        &self,
        line_idx: usize,
        reversed: bool,
        include_ghosts: bool,
        visitor: impl FnMut(usize, usize, bool) -> bool,
    ) {
        let l = &self.lines[line_idx];
        let run_views = self.build_run_views();
        text_line::iterate_clusters_in_glyphs_order(
            &l.runs_in_visual_order,
            0,
            &run_views,
            l.cluster_range,
            l.ghost_cluster_range,
            reversed,
            include_ghosts,
            visitor,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line_measure_run(
        &self,
        line_idx: usize,
        text_range: IndexRange,
        run_index: usize,
        affix_kind: u8,
        run_offset_in_line: f32,
        text_offset_in_run_in_line: f32,
        include_ghost_spaces: bool,
        adjustment: u32,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
    ) -> ClipContextData {
        let lv = self.line_view(line_idx);
        let (run_view, is_affix) = self.resolve_line_run_view(line_idx, run_index, affix_kind);
        text_line::measure_text_inside_one_run(
            &lv,
            text_range,
            &run_view,
            is_affix,
            run_offset_in_line,
            text_offset_in_run_in_line,
            include_ghost_spaces,
            adjustment,
            &self.text,
            &self.code_unit_props,
            &self.clusters,
            &self.clusters_from_cu,
            measure_utf8,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line_iterate_run_by_styles(
        &self,
        line_idx: usize,
        adjustment: u32,
        run_index: usize,
        affix_kind: u8,
        run_offset: f32,
        text_range: IndexRange,
        style_type: StyleType,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
        styles_match: impl FnMut(usize, usize) -> bool,
        visitor: impl FnMut(SingleRunStyleSegment),
    ) -> f32 {
        let lv = self.line_view(line_idx);
        let (run_view, is_affix) = self.resolve_line_run_view(line_idx, run_index, affix_kind);
        text_line::iterate_single_run_by_styles(
            &lv,
            adjustment,
            &run_view,
            is_affix,
            run_offset,
            text_range,
            style_type,
            &self.block_ranges,
            &self.text,
            &self.code_unit_props,
            &self.clusters,
            &self.clusters_from_cu,
            measure_utf8,
            styles_match,
            visitor,
        )
    }

    pub fn line_iterate_visual_runs(
        &self,
        line_idx: usize,
        including_ghost_spaces: bool,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
        mut visitor: impl FnMut(usize, u8, f32, IndexRange, &mut f32) -> bool,
    ) {
        let lv = self.line_view(line_idx);
        let run_views = self.build_run_views();
        let has_ellipsis = self.lines[line_idx].ellipsis_run.is_some();
        text_line::iterate_visual_runs(
            &lv,
            &run_views,
            including_ghost_spaces,
            &self.text,
            &self.code_unit_props,
            &self.clusters,
            &self.clusters_from_cu,
            measure_utf8,
            |run_v, is_affix, offset, tr, width| {
                let affix_kind = if is_affix {
                    if has_ellipsis { 1 } else { 2 }
                } else {
                    0
                };
                visitor(run_v.index, affix_kind, offset, tr, width)
            },
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn line_get_rects_for_range(
        &self,
        line_idx: usize,
        text_range: IndexRange,
        height_style: RectHeightStyle,
        width_style: RectWidthStyle,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
        same_font: impl FnMut(usize, bool, usize, bool) -> bool,
    ) -> Vec<TextBoxData> {
        let lv = self.line_view(line_idx);
        let run_views = self.build_run_views();
        let mut boxes = Vec::new();
        text_line::get_rects_for_range(
            &lv,
            text_range,
            height_style,
            width_style,
            &run_views,
            &self.block_ranges,
            &self.text,
            &self.code_unit_props,
            &self.clusters,
            &self.clusters_from_cu,
            &mut boxes,
            measure_utf8,
            same_font,
        );
        boxes
    }

    /// Complete `ParagraphImpl::getRectsForRange` across all intersecting lines in one call.
    #[allow(clippy::too_many_arguments)]
    pub fn para_get_rects_for_range(
        &self,
        start: u32,
        end: u32,
        height_style: RectHeightStyle,
        width_style: RectWidthStyle,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
        mut same_font: impl FnMut(usize, usize, bool, usize, bool) -> bool,
    ) -> Vec<TextBoxData> {
        let Some(text_range) = paragraph::map_utf16_range_for_rects(
            start,
            end,
            self.text.len(),
            &self.utf8_for_utf16,
            &self.code_unit_props,
        ) else {
            return Vec::new();
        };
        let run_views = self.build_run_views();
        let mut boxes = Vec::new();
        for line_idx in 0..self.lines.len() {
            let line_text = self.lines[line_idx].text_including_newlines;
            let intersect = line_text.mul_intersect(text_range);
            if intersect.empty() && line_text.start != text_range.start {
                continue;
            }
            let lv = self.line_view(line_idx);
            text_line::get_rects_for_range(
                &lv,
                intersect,
                height_style,
                width_style,
                &run_views,
                &self.block_ranges,
                &self.text,
                &self.code_unit_props,
                &self.clusters,
                &self.clusters_from_cu,
                &mut boxes,
                measure_utf8,
                |ra, a_aff, rb, b_aff| same_font(line_idx, ra, a_aff, rb, b_aff),
            );
        }
        boxes
    }

    pub fn line_get_glyph_pos(
        &self,
        line_idx: usize,
        dx: f32,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
    ) -> PositionWithAffinityData {
        let lv = self.line_view(line_idx);
        let run_views = self.build_run_views();
        text_line::get_glyph_position_at_coordinate(
            &lv,
            dx,
            &run_views,
            &self.block_ranges,
            &self.text,
            &self.code_unit_props,
            &self.clusters,
            &self.clusters_from_cu,
            &self.utf16_for_utf8,
            measure_utf8,
        )
    }

    pub fn para_get_glyph_pos_at_coord(
        &self,
        dx: f32,
        dy: f32,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
    ) -> PositionWithAffinityData {
        if let Some(last) = self.lines.len().checked_sub(1) {
            for (i, l) in self.lines.iter().enumerate() {
                if dy >= l.offset.y + l.advance.y && i != last {
                    continue;
                }
                return self.line_get_glyph_pos(i, dx, measure_utf8);
            }
        }
        PositionWithAffinityData {
            position: 0,
            affinity: crate::Affinity::Downstream,
        }
    }

    pub fn line_get_rects_for_placeholders(
        &self,
        line_idx: usize,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
    ) -> Vec<TextBoxData> {
        let lv = self.line_view(line_idx);
        let run_views = self.build_run_views();
        let mut boxes = Vec::new();
        text_line::get_rects_for_placeholders(
            &lv,
            &run_views,
            &self.text,
            &self.code_unit_props,
            &self.clusters,
            &self.clusters_from_cu,
            &mut boxes,
            measure_utf8,
        );
        boxes
    }

    pub fn para_get_rects_for_placeholders(
        &self,
        measure_utf8: &impl Fn(usize, usize, usize) -> f32,
    ) -> Vec<TextBoxData> {
        let run_views = self.build_run_views();
        let mut boxes = Vec::new();
        for line_idx in 0..self.lines.len() {
            let lv = self.line_view(line_idx);
            text_line::get_rects_for_placeholders(
                &lv,
                &run_views,
                &self.text,
                &self.code_unit_props,
                &self.clusters,
                &self.clusters_from_cu,
                &mut boxes,
                measure_utf8,
            );
        }
        boxes
    }

    pub fn line_metrics_summary(&self, line_idx: usize, hard_break: bool) -> LineMetricsSummary {
        let lv = self.line_view(line_idx);
        text_line::compute_line_metrics_summary(&lv, line_idx, hard_break, &self.utf16_for_utf8)
    }

    pub fn line_fast_blob_ctx(&self, line_idx: usize) -> ClipContextData {
        let lv = self.line_view(line_idx);
        let l = &self.lines[line_idx];
        let run = self.runs[l.runs_in_visual_order[0]].as_line_run_view();
        let start = &self.clusters[l.cluster_range.start];
        let end = &self.clusters[l.cluster_range.end - 1];
        text_line::build_fast_path_blob_context(&lv, &run, start, end)
    }

    pub fn find_all_blocks(&self, text_range: IndexRange) -> IndexRange {
        paragraph::find_all_blocks(&self.block_ranges, text_range)
    }

    pub fn affix_block(
        &self,
        block_range: IndexRange,
        cluster_text_range: IndexRange,
        ltr: bool,
    ) -> usize {
        text_line::affix_block(&self.block_ranges, block_range, cluster_text_range, ltr)
    }

    pub fn find_line_number_at(&self, code_unit_index: usize) -> i32 {
        if code_unit_index >= self.text.len() || self.lines.is_empty() {
            return -1;
        }
        let mut start_line = 0usize;
        let mut end_line = self.lines.len() - 1;
        if self.lines[end_line].text_including_newlines.end <= code_unit_index {
            return -1;
        }
        while end_line > start_line {
            let mid_line = (end_line + start_line) / 2;
            let mid_range = self.lines[mid_line].text_including_newlines;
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

    pub fn find_font_run_at(&self, code_unit_index: usize) -> usize {
        for (i, r) in self.runs.iter().enumerate() {
            if r.text_range.start <= code_unit_index && code_unit_index < r.text_range.end {
                return i;
            }
        }
        EMPTY_INDEX
    }

    pub fn single_run_fast_path_line(
        &self,
        trailing_spaces_text_idx: usize,
        text_height_behavior: u32,
        strut_enabled: bool,
        strut_force_height: bool,
        strut_metrics: LineMetricsInternal,
    ) -> paragraph::SingleRunFastPathResult {
        let r = &self.runs[0];
        let mut advance_x = r.advance.x;
        let mut metrics = LineMetricsInternal::new_clean(strut_force_height);
        metrics.add_run_values(
            r.correct_ascent + r.baseline_shift,
            r.correct_descent + r.baseline_shift,
            r.correct_leading,
            r.ascent + r.baseline_shift,
            r.descent + r.baseline_shift,
            r.leading,
        );
        if (text_height_behavior & crate::text_height_behavior::DISABLE_FIRST_ASCENT) != 0 {
            metrics.ascent = metrics.raw_ascent;
        }
        if (text_height_behavior & crate::text_height_behavior::DISABLE_LAST_DESCENT) != 0 {
            metrics.descent = metrics.raw_descent;
        }
        if strut_enabled {
            strut_metrics.update_line_metrics(&mut metrics);
        }

        let mut trailing_spaces = self.clusters.len();
        loop {
            trailing_spaces -= 1;
            let c = &self.clusters[trailing_spaces];
            if !c.is_whitespace_break {
                trailing_spaces += 1;
                break;
            }
            advance_x -= c.width;
            if trailing_spaces == 0 {
                break;
            }
        }

        let advance_y = metrics.height();
        let longest_line = if crate::nearly_zero(advance_x) {
            r.advance.x
        } else {
            advance_x
        };

        paragraph::SingleRunFastPathResult {
            advance: Point::new(advance_x, advance_y),
            text_excluding_spaces: IndexRange::new(0, trailing_spaces_text_idx),
            text_range: IndexRange::new(0, self.text.len()),
            cluster_range: IndexRange::new(0, trailing_spaces),
            cluster_range_with_ghosts: IndexRange::new(0, self.clusters.len() - 1),
            width_with_spaces: r.advance.x,
            metrics,
            longest_line,
            max_intrinsic_width: r.advance.x,
            min_intrinsic_width: advance_x,
        }
    }

    pub fn apply_single_run_letter_spacing(&mut self, space: f32) -> f32 {
        if let Some(r) = self.runs.first_mut() {
            if !r.is_cursive_script {
                let shift = run::add_letter_spaces_evenly_run(&mut r.positions, r.size, space);
                r.advance.x += shift;
                return shift;
            }
        }
        0.0
    }

    fn resolve_line_run_view(
        &self,
        line_idx: usize,
        run_index: usize,
        affix_kind: u8,
    ) -> (LineRunView<'_>, bool) {
        if affix_kind == 1 {
            if let Some(ell) = self.lines[line_idx].ellipsis_run.as_ref() {
                return (ell.as_line_run_view(), true);
            }
        } else if affix_kind == 2 {
            if let Some(hyp) = self.lines[line_idx].hyphen_run.as_ref() {
                return (hyp.as_line_run_view(), true);
            }
        }
        (self.runs[run_index].as_line_run_view(), false)
    }
}
