//! Safe Rust port of `TextWrapper.cpp` and `TextWrapper.h` (`LineBreakerWithLittleRounding`,
//! `TextStretch`, `lookAhead`, `moveForward`, `trimEndSpaces`, `trimStartSpaces`,
//! `getClustersTrimmedWidth`, and `breakTextIntoLines`).

use crate::run::{update_placeholder_metrics, PlaceholderRunMetrics};
use crate::{
    cpp_max_f32, sk_scalar_round_to_scalar, IndexRange, LineMetricStyle, LineMetricsInternal,
    PlaceholderAlignment, Point, TextAlign, TextBaseline, text_height_behavior, EMPTY_INDEX,
};

/// Matches `LineBreakerWithLittleRounding` in `TextWrapper.cpp`.
#[derive(Clone, Copy, Debug)]
pub struct LineBreakerWithLittleRounding {
    lower: f32,
    max_width: f32,
    upper: f32,
    apply_rounding_hack: bool,
}

impl LineBreakerWithLittleRounding {
    #[inline]
    pub fn new(max_width: f32, apply_rounding_hack: bool) -> Self {
        Self {
            lower: max_width - 0.25_f32,
            max_width,
            upper: max_width + 0.25_f32,
            apply_rounding_hack,
        }
    }

    #[inline]
    pub fn break_line(&self, width: f32) -> bool {
        if width < self.lower {
            return false;
        } else if width > self.upper {
            return true;
        }

        let val = width.abs();
        let rounded_width = if self.apply_rounding_hack {
            if val < 10000.0_f32 {
                sk_scalar_round_to_scalar(width * 100.0_f32) * (1.0_f32 / 100.0_f32)
            } else if val < 100000.0_f32 {
                sk_scalar_round_to_scalar(width * 10.0_f32) * (1.0_f32 / 10.0_f32)
            } else {
                width.floor()
            }
        } else if val < 10000.0_f32 {
            (width * 100.0_f32).floor() * (1.0_f32 / 100.0_f32)
        } else if val < 100000.0_f32 {
            (width * 10.0_f32).floor() * (1.0_f32 / 10.0_f32)
        } else {
            width.floor()
        };
        rounded_width > self.max_width
    }
}

/// Run metadata needed by `TextWrapper` (including placeholder update fields).
#[derive(Clone, Copy, Debug)]
pub struct WrapRunInput {
    pub is_placeholder: bool,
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
    pub placeholder_alignment: PlaceholderAlignment,
    pub placeholder_baseline: TextBaseline,
    pub placeholder_height: f32,
    pub placeholder_baseline_offset: f32,
}

impl WrapRunInput {
    #[inline]
    pub fn add_to_metrics(&self, metrics: &mut LineMetricsInternal) {
        metrics.add_run_values(
            self.correct_ascent + self.baseline_shift,
            self.correct_descent + self.baseline_shift,
            self.correct_leading,
            self.ascent + self.baseline_shift,
            self.descent + self.baseline_shift,
            self.leading,
        );
    }
}

/// Cluster metadata needed by `TextWrapper`.
#[derive(Clone, Copy, Debug)]
pub struct WrapClusterInput {
    pub run_index: usize,
    pub text_range: IndexRange,
    pub start_pos: usize,
    pub end_pos: usize,
    pub width: f32,
    /// `cluster.trimmedWidth(owner, cluster.endPos())` precomputed for non-placeholder runs.
    pub trimmed_width_end: f32,
    pub is_whitespace_break: bool,
    pub is_intra_word_break: bool,
    pub is_hard_break: bool,
    pub is_soft_break: bool,
    pub is_soft_hyphen: bool,
}

/// Configuration for `break_text_into_lines`.
#[derive(Clone, Copy, Debug)]
pub struct WrapConfig {
    pub max_width: f32,
    pub text_len: usize,
    pub max_lines: usize,
    pub effective_align: TextAlign,
    pub has_ellipsis: bool,
    pub has_soft_hyphen_string: bool,
    pub text_height_behavior: u32,
    pub apply_rounding_hack: bool,
    pub strut_enabled: bool,
    pub strut_force_height: bool,
    pub strut_metrics: LineMetricsInternal,
    pub empty_metrics: LineMetricsInternal,
    pub ignore_ellipsis_fix: bool,
    pub ignore_ellipsize_truncated_lines: bool,
}

/// Updated placeholder run metrics produced during wrapping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceholderRunUpdate {
    pub run_index: usize,
    pub endline_delta_baselines: f32,
    pub metrics: PlaceholderRunMetrics,
}

/// One wrapped line emitted by `break_text_into_lines`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrappedLine {
    pub text_excluding_spaces: IndexRange,
    pub text: IndexRange,
    pub text_including_newlines: IndexRange,
    pub clusters: IndexRange,
    pub clusters_with_ghosts: IndexRange,
    pub width_with_spaces: f32,
    pub start_pos: usize,
    pub end_pos: usize,
    pub offset: Point,
    pub advance: Point,
    pub metrics: LineMetricsInternal,
    pub add_ellipsis: bool,
    pub override_max_run_metrics: bool,
    pub max_run_metrics: LineMetricsInternal,
}

/// Complete output of `break_text_into_lines`.
#[derive(Clone, Debug)]
pub struct WrapResult {
    pub lines: Vec<WrappedLine>,
    pub placeholder_updates: Vec<PlaceholderRunUpdate>,
    pub height: f32,
    pub min_intrinsic_width: f32,
    pub max_intrinsic_width: f32,
    pub max_width_with_trailing_spaces: f32,
    pub exceeded_max_lines: bool,
    pub first_line_ascent_style: Option<LineMetricStyle>,
    pub last_line_descent_style: Option<LineMetricStyle>,
}

#[derive(Clone, Copy, Debug)]
struct ClusterPos {
    cluster: Option<usize>,
    pos: usize,
}

impl Default for ClusterPos {
    fn default() -> Self {
        Self {
            cluster: None,
            pos: EMPTY_INDEX,
        }
    }
}

impl ClusterPos {
    #[inline]
    fn new(cluster: usize, pos: usize) -> Self {
        Self {
            cluster: Some(cluster),
            pos,
        }
    }

    #[inline]
    fn clean(&mut self) {
        self.cluster = None;
        self.pos = EMPTY_INDEX;
    }

    #[inline]
    fn move_dir(&mut self, up: bool, clusters: &[WrapClusterInput]) {
        if let Some(c) = self.cluster {
            if up {
                self.cluster = Some(c + 1);
                self.pos = 0;
            } else {
                let prev = c - 1;
                self.cluster = Some(prev);
                self.pos = clusters[prev].end_pos;
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct TextStretch {
    start: ClusterPos,
    end: ClusterPos,
    brk: ClusterPos,
    metrics: LineMetricsInternal,
    width: f32,
    width_with_ghost_spaces: f32,
}

impl TextStretch {
    fn from_range(
        runs: &[WrapRunInput],
        clusters: &[WrapClusterInput],
        s: usize,
        e: usize,
        force_strut: bool,
    ) -> Self {
        let mut metrics = LineMetricsInternal::new_clean(force_strut);
        let mut width = 0.0_f32;
        for c in s..=e {
            let ri = clusters[c].run_index;
            if ri < runs.len() {
                runs[ri].add_to_metrics(&mut metrics);
            }
            if c < e {
                width += clusters[c].width;
            }
        }
        Self {
            start: ClusterPos::new(s, 0),
            end: ClusterPos::new(e, clusters[e].end_pos),
            brk: ClusterPos::default(),
            metrics,
            width,
            width_with_ghost_spaces: width,
        }
    }

    #[inline]
    fn empty(&self) -> bool {
        self.start.cluster == self.end.cluster && self.end.pos == EMPTY_INDEX
    }

    #[inline]
    fn start_pos(&self) -> usize {
        self.start.pos
    }

    #[inline]
    fn end_pos(&self) -> usize {
        if self.empty() {
            self.start.pos
        } else {
            self.end.pos
        }
    }

    #[inline]
    fn end_of_cluster(&self, clusters: &[WrapClusterInput]) -> bool {
        self.end
            .cluster
            .map_or(false, |c| self.end.pos == clusters[c].end_pos)
    }

    #[inline]
    fn end_of_word(&self, clusters: &[WrapClusterInput]) -> bool {
        self.end_of_cluster(clusters)
            && self
                .end
                .cluster
                .map_or(false, |c| clusters[c].is_hard_break || clusters[c].is_soft_break)
    }

    fn extend_stretch(&mut self, other: &mut TextStretch) {
        self.metrics.add_other(other.metrics);
        self.end = other.end;
        self.width += other.width;
        other.clean();
    }

    fn extend_cluster(&mut self, runs: &[WrapRunInput], clusters: &[WrapClusterInput], idx: usize) {
        let c = &clusters[idx];
        if self.start.cluster.is_none() {
            self.start = ClusterPos::new(idx, c.start_pos);
        }
        self.end = ClusterPos::new(idx, c.end_pos);
        let r = &runs[c.run_index];
        if !c.is_hard_break && !r.is_placeholder {
            r.add_to_metrics(&mut self.metrics);
        }
        self.width += c.width;
    }

    fn start_from(
        &mut self,
        runs: &[WrapRunInput],
        clusters: &[WrapClusterInput],
        idx: usize,
        pos: usize,
    ) {
        self.start = ClusterPos::new(idx, pos);
        self.end = ClusterPos::new(idx, EMPTY_INDEX);
        let ri = clusters[idx].run_index;
        if ri < runs.len() && !runs[ri].is_placeholder {
            runs[ri].add_to_metrics(&mut self.metrics);
        }
        self.width = 0.0_f32;
    }

    #[inline]
    fn save_break(&mut self) {
        self.width_with_ghost_spaces = self.width;
        self.brk = self.end;
    }

    #[inline]
    fn restore_break(&mut self) {
        self.width = self.width_with_ghost_spaces;
        self.end = self.brk;
    }

    #[inline]
    fn shift_break(&mut self, clusters: &[WrapClusterInput]) {
        self.brk.move_dir(true, clusters);
    }

    fn trim_end_partial(&mut self, runs: &[WrapRunInput], clusters: &[WrapClusterInput]) {
        if let Some(end_idx) = self.end.cluster {
            let ri = clusters[end_idx].run_index;
            if ri < runs.len() && !runs[ri].is_placeholder && self.width > 0.0_f32 {
                // When width > 0, end.pos is always clusters[end_idx].end_pos.
                self.width -= clusters[end_idx].width - clusters[end_idx].trimmed_width_end;
            }
        }
    }

    fn trim_cluster(&mut self, clusters: &[WrapClusterInput], idx: usize) {
        debug_assert_eq!(self.end.cluster, Some(idx));
        if self.end.cluster > self.start.cluster {
            self.end.move_dir(false, clusters);
            self.width -= clusters[idx].width;
        } else {
            self.end.pos = EMPTY_INDEX;
            self.width = 0.0_f32;
        }
    }

    fn clean(&mut self) {
        self.start.clean();
        self.end.clean();
        self.width = 0.0_f32;
        self.metrics.clean();
    }
}

struct WrapperState {
    words: TextStretch,
    clusters_stretch: TextStretch,
    clip: TextStretch,
    end_line: TextStretch,
    line_number: usize,
    too_long_word: bool,
    too_long_cluster: bool,
    hard_line_break: bool,
    exceeded_max_lines: bool,
    height: f32,
    min_intrinsic_width: f32,
    max_intrinsic_width: f32,
    word_from: Option<usize>,
    word_end: Option<usize>,
    word_from_length: f32,
    word_length: f32,
}

impl WrapperState {
    fn new() -> Self {
        Self {
            words: TextStretch::default(),
            clusters_stretch: TextStretch::default(),
            clip: TextStretch::default(),
            end_line: TextStretch::default(),
            line_number: 1,
            too_long_word: false,
            too_long_cluster: false,
            hard_line_break: false,
            exceeded_max_lines: false,
            height: 0.0_f32,
            // Matches `std::numeric_limits<SkScalar>::min()` = FLT_MIN = f32::MIN_POSITIVE
            min_intrinsic_width: f32::MIN_POSITIVE,
            max_intrinsic_width: f32::MIN_POSITIVE,
            word_from: None,
            word_end: None,
            word_from_length: 0.0_f32,
            word_length: 0.0_f32,
        }
    }

    fn reset(&mut self) {
        self.words.clean();
        self.clusters_stretch.clean();
        self.clip.clean();
        self.too_long_cluster = false;
        self.too_long_word = false;
        self.hard_line_break = false;
    }

    fn get_clusters_trimmed_width(
        &self,
        runs: &[WrapRunInput],
        clusters: &[WrapClusterInput],
    ) -> f32 {
        let (Some(start_idx), Some(end_idx)) =
            (self.clusters_stretch.start.cluster, self.clusters_stretch.end.cluster)
        else {
            return 0.0_f32;
        };
        if end_idx < start_idx {
            return 0.0_f32;
        }
        let mut width = 0.0_f32;
        let mut trailing_spaces = true;
        let mut idx = end_idx;
        loop {
            let c = &clusters[idx];
            if !runs[c.run_index].is_placeholder {
                if trailing_spaces {
                    if !c.is_whitespace_break {
                        width += c.trimmed_width_end;
                        trailing_spaces = false;
                    }
                } else {
                    width += c.width;
                }
            }
            if idx == start_idx {
                break;
            }
            idx -= 1;
        }
        width
    }

    #[allow(clippy::too_many_arguments)]
    fn look_ahead(
        &mut self,
        runs: &[WrapRunInput],
        clusters: &[WrapClusterInput],
        max_width: f32,
        end_of_clusters: usize,
        text_len: usize,
        apply_rounding_hack: bool,
        has_soft_hyphen_string: bool,
        line_may_ellipsize: bool,
        soft_hyphen_width_fn: &mut impl FnMut(usize) -> f32,
    ) {
        self.reset();
        self.end_line.metrics.clean();
        let start_cluster = self.end_line.start.cluster.unwrap_or(0);
        let start_pos = self.end_line.start_pos();
        self.words.start_from(runs, clusters, start_cluster, start_pos);
        self.clusters_stretch
            .start_from(runs, clusters, start_cluster, start_pos);
        self.clip.start_from(runs, clusters, start_cluster, start_pos);

        let breaker = LineBreakerWithLittleRounding::new(max_width, apply_rounding_hack);
        let mut next_non_breaking_space: Option<usize> = None;
        let mut soft_hyphen_break_too_wide = false;
        let mut words_before_soft_hyphen = TextStretch::default();
        let mut broke_for_width = false;

        let mut compute_shy_width = |idx: usize| -> f32 {
            if !has_soft_hyphen_string
                || !clusters[idx].is_soft_hyphen
                || clusters[idx].text_range.end >= text_len
            {
                return 0.0_f32;
            }
            soft_hyphen_width_fn(idx)
        };

        let loop_start = self.end_line.end.cluster.unwrap_or(0);
        for cluster_idx in loop_start..end_of_clusters {
            let c = &clusters[cluster_idx];
            if c.is_hard_break {
                // Fall through to hard break handling below
            } else {
                let width = self.words.width + (self.clusters_stretch.width + c.width);
                if breaker.break_line(width) {
                    if c.is_whitespace_break {
                        self.clusters_stretch.extend_cluster(runs, clusters, cluster_idx);
                        let tw = self.get_clusters_trimmed_width(runs, clusters);
                        self.min_intrinsic_width = cpp_max_f32(self.min_intrinsic_width, tw);
                        self.words.extend_stretch(&mut self.clusters_stretch);
                        soft_hyphen_break_too_wide = false;
                        continue;
                    } else if runs[c.run_index].is_placeholder {
                        if !self.clusters_stretch.empty() {
                            let tw = self.get_clusters_trimmed_width(runs, clusters);
                            self.min_intrinsic_width = cpp_max_f32(self.min_intrinsic_width, tw);
                            self.words.extend_stretch(&mut self.clusters_stretch);
                            soft_hyphen_break_too_wide = false;
                        }
                        if c.width > max_width && self.words.empty() {
                            self.clusters_stretch.extend_cluster(runs, clusters, cluster_idx);
                            self.too_long_cluster = true;
                            self.too_long_word = true;
                        }
                        broke_for_width = true;
                        break;
                    }

                    // Walk further to see if there is a too long word, cluster or glyph
                    let mut next_word_length = self.clusters_stretch.width;
                    let mut next_short_word_length = next_word_length;
                    let mut next_word_hyphen_width = 0.0_f32;
                    let add_width = |length: f32, cw: f32| -> f32 {
                        if max_width == 0.0_f32 {
                            cpp_max_f32(length, cw)
                        } else {
                            length + cw
                        }
                    };

                    let mut same_word = self.word_end.is_some()
                        && self.words.empty()
                        && self.word_from.map_or(false, |wf| cluster_idx >= wf)
                        && self.word_end.map_or(false, |we| cluster_idx < we);
                    if same_word {
                        let mut wf = self.word_from.unwrap();
                        while wf < cluster_idx {
                            self.word_from_length =
                                add_width(self.word_from_length, clusters[wf].width);
                            wf += 1;
                        }
                        self.word_from = Some(wf);
                        same_word = next_word_length <= self.word_from_length
                            && add_width(next_word_length, c.width) > max_width;
                    }
                    if same_word {
                        next_word_length = self.word_length;
                    } else {
                        self.word_from = Some(cluster_idx);
                        self.word_from_length = next_word_length;
                    }

                    let mut reusable = true;
                    let mut further = if same_word {
                        end_of_clusters
                    } else {
                        cluster_idx
                    };
                    while further != end_of_clusters {
                        let fc = &clusters[further];
                        if fc.is_hard_break || fc.is_whitespace_break {
                            break;
                        }
                        if fc.is_soft_break && !fc.is_soft_hyphen {
                            break;
                        }
                        if runs[fc.run_index].is_placeholder {
                            break;
                        }

                        reusable &= !fc.is_intra_word_break && fc.width >= 0.0_f32;
                        if next_word_length > 0.0_f32
                            && next_word_length <= max_width
                            && fc.is_intra_word_break
                        {
                            next_non_breaking_space = Some(further);
                            next_short_word_length = next_word_length;
                        }

                        next_word_length = add_width(next_word_length, fc.width);
                        if max_width > 0.0_f32 && fc.is_soft_break {
                            next_word_hyphen_width = compute_shy_width(further);
                            break;
                        }
                        further += 1;
                    }
                    if !same_word {
                        self.word_end = if reusable { Some(further) } else { None };
                        self.word_length = next_word_length;
                    }
                    if next_word_length > max_width {
                        if let Some(nbsp_idx) = next_non_breaking_space {
                            let short_length = self.words.width + next_short_word_length;
                            if !breaker.break_line(short_length) {
                                let sc = self.clusters_stretch.start.cluster.unwrap_or(0);
                                let force_strut = self.clusters_stretch.metrics.force_strut;
                                self.clusters_stretch = TextStretch::from_range(
                                    runs,
                                    clusters,
                                    sc,
                                    nbsp_idx,
                                    force_strut,
                                );
                                self.min_intrinsic_width =
                                    cpp_max_f32(self.min_intrinsic_width, next_short_word_length);
                                self.words.extend_stretch(&mut self.clusters_stretch);
                                soft_hyphen_break_too_wide = false;
                            } else {
                                self.clusters_stretch.clean();
                            }
                            broke_for_width = true;
                            break;
                        }
                        self.min_intrinsic_width = cpp_max_f32(
                            self.min_intrinsic_width,
                            next_word_length + next_word_hyphen_width,
                        );
                        if self.clusters_stretch.end_pos().wrapping_sub(self.clusters_stretch.start_pos()) > 1
                            || self.words.empty()
                        {
                            self.too_long_word = true;
                        }
                    } else {
                        self.min_intrinsic_width = cpp_max_f32(
                            self.min_intrinsic_width,
                            next_word_length + next_word_hyphen_width,
                        );
                    }

                    if c.width > max_width && self.words.empty() && self.clusters_stretch.empty() {
                        self.clusters_stretch.extend_cluster(runs, clusters, cluster_idx);
                        self.too_long_cluster = true;
                        self.too_long_word = true;
                    }
                    broke_for_width = true;
                    break;
                }
            }

            if runs[c.run_index].is_placeholder {
                if !self.clusters_stretch.empty() {
                    let tw = self.get_clusters_trimmed_width(runs, clusters);
                    self.min_intrinsic_width = cpp_max_f32(self.min_intrinsic_width, tw);
                    self.words.extend_stretch(&mut self.clusters_stretch);
                }
                self.min_intrinsic_width = cpp_max_f32(self.min_intrinsic_width, c.width);
                self.words.extend_cluster(runs, clusters, cluster_idx);
                soft_hyphen_break_too_wide = false;
            } else {
                self.clusters_stretch.extend_cluster(runs, clusters, cluster_idx);

                if self.clusters_stretch.end_of_word(clusters) {
                    let hyphen_width = compute_shy_width(cluster_idx);
                    let tw = self.get_clusters_trimmed_width(runs, clusters);
                    self.min_intrinsic_width =
                        cpp_max_f32(self.min_intrinsic_width, tw + hyphen_width);
                    let too_wide = hyphen_width > 0.0_f32
                        && !line_may_ellipsize
                        && !self.words.empty()
                        && breaker.break_line(
                            self.words.width + self.clusters_stretch.width + hyphen_width,
                        );
                    if too_wide && !soft_hyphen_break_too_wide {
                        words_before_soft_hyphen = self.words;
                    }
                    soft_hyphen_break_too_wide = too_wide;
                    self.words.extend_stretch(&mut self.clusters_stretch);
                }
            }

            self.hard_line_break = c.is_hard_break;
            if self.hard_line_break {
                break;
            }
        }

        if broke_for_width && soft_hyphen_break_too_wide && !self.too_long_word {
            self.words = words_before_soft_hyphen;
            self.clusters_stretch.clean();
        }
    }

    fn move_forward(&mut self, has_ellipsis: bool, ignore_ellipsis_fix: bool) {
        if !self.words.empty() {
            self.end_line.extend_stretch(&mut self.words);
            let done = if ignore_ellipsis_fix {
                !self.too_long_word || has_ellipsis
            } else {
                !self.too_long_word && !has_ellipsis
            };
            if done {
                return;
            }
        }
        if !self.clusters_stretch.empty() {
            self.end_line.extend_stretch(&mut self.clusters_stretch);
            if !self.too_long_cluster {
                return;
            }
        }
        if !self.clip.empty() {
            self.end_line.metrics.add_other(self.clip.metrics);
        }
    }

    fn trim_end_spaces(&mut self, runs: &[WrapRunInput], clusters: &[WrapClusterInput]) {
        self.end_line.save_break();
        if let (Some(start_idx), Some(end_idx)) =
            (self.end_line.start.cluster, self.end_line.end.cluster)
        {
            if end_idx >= start_idx {
                let mut idx = end_idx;
                loop {
                    if !clusters[idx].is_whitespace_break {
                        break;
                    }
                    self.end_line.trim_cluster(clusters, idx);
                    if idx == start_idx {
                        break;
                    }
                    idx -= 1;
                }
            }
        }
        self.end_line.trim_end_partial(runs, clusters);
    }

    fn trim_start_spaces(
        &mut self,
        clusters: &[WrapClusterInput],
        end_of_clusters: usize,
    ) -> (usize, usize, f32) {
        let brk_idx = self.end_line.brk.cluster.unwrap_or(0);
        if self.hard_line_break {
            let mut width = self.end_line.width;
            let mut idx = self.end_line.end.cluster.unwrap_or(0) + 1;
            while idx < brk_idx && clusters[idx].is_whitespace_break {
                width += clusters[idx].width;
                idx += 1;
            }
            return (brk_idx + 1, 0, width);
        }

        let mut width = self.end_line.width_with_ghost_spaces;
        let mut idx = brk_idx + 1;
        while idx < end_of_clusters && clusters[idx].is_whitespace_break {
            width += clusters[idx].width;
            idx += 1;
        }

        if clusters[brk_idx].is_whitespace_break && brk_idx < end_of_clusters {
            self.end_line.shift_break(clusters);
        }

        (idx, 0, width)
    }
}

/// Complete safe Rust port of `TextWrapper::breakTextIntoLines`.
pub fn break_text_into_lines(
    runs: &mut [WrapRunInput],
    clusters: &[WrapClusterInput],
    config: &WrapConfig,
    mut soft_hyphen_width_fn: impl FnMut(usize) -> f32,
) -> WrapResult {
    let mut state = WrapperState::new();
    let mut lines = Vec::new();
    let mut placeholder_updates = Vec::new();
    let mut max_width_with_trailing_spaces = 0.0_f32;

    if clusters.is_empty() {
        return WrapResult {
            lines,
            placeholder_updates,
            height: 0.0,
            min_intrinsic_width: state.min_intrinsic_width,
            max_intrinsic_width: state.max_intrinsic_width,
            max_width_with_trailing_spaces,
            exceeded_max_lines: false,
            first_line_ascent_style: None,
            last_line_descent_style: None,
        };
    }

    let max_lines = config.max_lines;
    let unlimited_lines = max_lines == usize::MAX;
    let endless_line = !config.max_width.is_finite();
    let has_ellipsis = config.has_ellipsis;
    let disable_first_ascent =
        (config.text_height_behavior & text_height_behavior::DISABLE_FIRST_ASCENT) != 0;
    let disable_last_descent =
        (config.text_height_behavior & text_height_behavior::DISABLE_LAST_DESCENT) != 0;
    let mut first_line = true;

    let mut soft_line_max_intrinsic_width = 0.0_f32;
    state.end_line = TextStretch::from_range(runs, clusters, 0, 0, config.strut_force_height);
    let end = clusters.len() - 1;
    let mut max_run_metrics = LineMetricsInternal::default();
    let mut need_ellipsis = false;

    while state.end_line.end.cluster != Some(end) {
        let last_line = (has_ellipsis && unlimited_lines) || state.line_number >= max_lines;
        need_ellipsis = if config.ignore_ellipsize_truncated_lines {
            has_ellipsis && !endless_line && last_line
        } else {
            has_ellipsis
                && (!endless_line || (config.max_width > 0.0_f32 && !unlimited_lines))
                && last_line
        };

        state.look_ahead(
            runs,
            clusters,
            config.max_width,
            end,
            config.text_len,
            config.apply_rounding_hack,
            config.has_soft_hyphen_string,
            need_ellipsis,
            &mut soft_hyphen_width_fn,
        );

        state.move_forward(need_ellipsis, config.ignore_ellipsis_fix);
        // Matches: `needEllipsis &= fEndLine.endCluster() < end - 1;`
        // Note: in C++, `end - 1` when `end == 0` would be `start - 1`; guard with `end > 0`.
        need_ellipsis &= end > 0
            && state
                .end_line
                .end
                .cluster
                .map_or(false, |ec| ec < end - 1);

        state.trim_end_spaces(runs, clusters);

        let (start_line, pos, mut width_with_spaces) = state.trim_start_spaces(clusters, end);

        if need_ellipsis && !state.hard_line_break {
            state.end_line.restore_break();
            width_with_spaces = state.end_line.width_with_ghost_spaces;
        }

        if state.end_line.metrics.is_clean() {
            state.end_line.metrics = config.empty_metrics;
        }

        // Update placeholder runs on this line
        if let (Some(sc), Some(ec)) = (state.end_line.start.cluster, state.end_line.end.cluster) {
            if sc <= ec {
                let mut last_run: Option<usize> = None;
                for ci in sc..=ec {
                    let ri = clusters[ci].run_index;
                    let cur_run = if ri < runs.len() { Some(ri) } else { None };
                    if cur_run == last_run {
                        continue;
                    }
                    last_run = cur_run;
                    if let Some(r_idx) = cur_run {
                        if runs[r_idx].is_placeholder {
                            let endline_delta_baselines = state.end_line.metrics.delta_baselines();
                            let r = &mut runs[r_idx];
                            let updated = update_placeholder_metrics(
                                r.placeholder_alignment,
                                r.placeholder_baseline,
                                r.placeholder_height,
                                r.placeholder_baseline_offset,
                                r.ascent,
                                r.descent,
                                r.height_multiplier,
                                r.font_size,
                                r.use_half_leading,
                                r.baseline_shift,
                                &mut state.end_line.metrics,
                            );
                            r.ascent = updated.ascent;
                            r.descent = updated.descent;
                            r.leading = updated.leading;
                            r.correct_ascent = updated.correct_ascent;
                            r.correct_descent = updated.correct_descent;
                            r.correct_leading = updated.correct_leading;
                            placeholder_updates.push(PlaceholderRunUpdate {
                                run_index: r_idx,
                                endline_delta_baselines,
                                metrics: updated,
                            });
                        }
                    }
                }
            }
        }

        max_run_metrics = state.end_line.metrics;
        max_run_metrics.force_strut = false;

        let sc = state.end_line.start.cluster.unwrap_or(0);
        let ec = state.end_line.end.cluster.unwrap_or(0);
        let bc = state.end_line.brk.cluster.unwrap_or(0);

        let mut text_excluding_spaces =
            IndexRange::new(clusters[sc].text_range.start, clusters[ec].text_range.end);
        let mut text =
            IndexRange::new(clusters[sc].text_range.start, clusters[bc].text_range.start);
        let mut text_including_newlines = IndexRange::new(
            clusters[sc].text_range.start,
            clusters[start_line].text_range.start,
        );
        if start_line == end {
            text_including_newlines.end = config.text_len;
            text.end = config.text_len;
        }
        let mut line_clusters = IndexRange::new(sc, ec + 1);
        let clusters_with_ghosts = IndexRange::new(sc, start_line);

        if disable_first_ascent && first_line {
            state.end_line.metrics.ascent = state.end_line.metrics.raw_ascent;
        }
        if disable_last_descent && (last_line || (start_line == end && !state.hard_line_break)) {
            state.end_line.metrics.descent = state.end_line.metrics.raw_descent;
        }

        if config.strut_enabled {
            config
                .strut_metrics
                .update_line_metrics(&mut state.end_line.metrics);
        }

        let line_height = state.end_line.metrics.height();
        first_line = false;

        if state.end_line.empty() {
            text_excluding_spaces.end = text_excluding_spaces.start;
            line_clusters.end = line_clusters.start;
        }

        text.end = text.end.max(text_excluding_spaces.end);

        let add_ellipsis = if config.ignore_ellipsize_truncated_lines {
            need_ellipsis && !state.hard_line_break
        } else {
            need_ellipsis && (!state.hard_line_break || !unlimited_lines)
        };

        lines.push(WrappedLine {
            text_excluding_spaces,
            text,
            text_including_newlines,
            clusters: line_clusters,
            clusters_with_ghosts,
            width_with_spaces,
            start_pos: state.end_line.start_pos(),
            end_pos: state.end_line.end_pos(),
            offset: Point::new(0.0_f32, state.height),
            advance: Point::new(state.end_line.width, line_height),
            metrics: state.end_line.metrics,
            add_ellipsis,
            override_max_run_metrics: false,
            max_run_metrics: LineMetricsInternal::default(),
        });

        soft_line_max_intrinsic_width += width_with_spaces;
        state.max_intrinsic_width =
            cpp_max_f32(state.max_intrinsic_width, soft_line_max_intrinsic_width);
        if state.hard_line_break {
            soft_line_max_intrinsic_width = 0.0_f32;
        }

        state.height += line_height;
        if !state.hard_line_break || start_line != end {
            state.end_line.clean();
        }
        state.end_line.start_from(runs, clusters, start_line, pos);
        max_width_with_trailing_spaces =
            cpp_max_f32(max_width_with_trailing_spaces, width_with_spaces);

        if has_ellipsis && unlimited_lines {
            if !state.hard_line_break {
                break;
            }
        } else if last_line {
            state.hard_line_break = false;
            break;
        }

        state.line_number += 1;
    }

    // Scan remaining clusters after truncation for intrinsic widths and exceededMaxLines
    if let Some(mut c_idx) = state.end_line.end.cluster {
        let mut last_word_length = 0.0_f32;
        while c_idx != end || clusters[c_idx].end_pos < clusters[end].end_pos {
            state.exceeded_max_lines = true;
            let c = &clusters[c_idx];
            if c.is_hard_break {
                state.max_intrinsic_width =
                    cpp_max_f32(state.max_intrinsic_width, soft_line_max_intrinsic_width);
                soft_line_max_intrinsic_width = 0.0_f32;
                state.min_intrinsic_width =
                    cpp_max_f32(state.min_intrinsic_width, last_word_length);
                last_word_length = 0.0_f32;
            } else if c.is_whitespace_break {
                soft_line_max_intrinsic_width += c.width;
                state.min_intrinsic_width =
                    cpp_max_f32(state.min_intrinsic_width, last_word_length);
                last_word_length = 0.0_f32;
            } else if runs[c.run_index].is_placeholder {
                state.min_intrinsic_width =
                    cpp_max_f32(state.min_intrinsic_width, last_word_length);
                soft_line_max_intrinsic_width += c.width;
                state.min_intrinsic_width = cpp_max_f32(state.min_intrinsic_width, c.width);
                last_word_length = 0.0_f32;
            } else {
                soft_line_max_intrinsic_width += c.width;
                last_word_length += c.width;
                if c.is_soft_break {
                    let shy_w = if config.has_soft_hyphen_string
                        && c.is_soft_hyphen
                        && c.text_range.end < config.text_len
                    {
                        soft_hyphen_width_fn(c_idx)
                    } else {
                        0.0_f32
                    };
                    state.min_intrinsic_width =
                        cpp_max_f32(state.min_intrinsic_width, last_word_length + shy_w);
                    last_word_length = 0.0_f32;
                }
            }
            c_idx += 1;
        }
        state.min_intrinsic_width = cpp_max_f32(state.min_intrinsic_width, last_word_length);
        state.max_intrinsic_width =
            cpp_max_f32(state.max_intrinsic_width, soft_line_max_intrinsic_width);

        if lines.is_empty() {
            if disable_first_ascent {
                state.end_line.metrics.ascent = state.end_line.metrics.raw_ascent;
            }
            if disable_last_descent && !state.hard_line_break {
                state.end_line.metrics.descent = state.end_line.metrics.raw_descent;
            }
            state.height = cpp_max_f32(state.height, state.end_line.metrics.height());
        }
    }

    if state.hard_line_break {
        if disable_last_descent {
            state.end_line.metrics.descent = state.end_line.metrics.raw_descent;
        }
        if config.strut_enabled {
            config
                .strut_metrics
                .update_line_metrics(&mut state.end_line.metrics);
        }

        let bc = state.end_line.brk.cluster.unwrap_or(0);
        let ec = state.end_line.end.cluster.unwrap_or(0);
        let line_clusters = IndexRange::new(bc, ec);
        let line_height = state.end_line.metrics.height();
        lines.push(WrappedLine {
            text_excluding_spaces: clusters[bc].text_range,
            text: clusters[bc].text_range,
            text_including_newlines: clusters[ec].text_range,
            clusters: line_clusters,
            clusters_with_ghosts: line_clusters,
            width_with_spaces: 0.0_f32,
            start_pos: 0,
            end_pos: 0,
            offset: Point::new(0.0_f32, state.height),
            advance: Point::new(0.0_f32, line_height),
            metrics: state.end_line.metrics,
            add_ellipsis: need_ellipsis,
            override_max_run_metrics: true,
            max_run_metrics,
        });
        state.height += line_height;
    }

    let (first_line_ascent_style, last_line_descent_style) = if lines.is_empty() {
        (None, None)
    } else {
        (
            if disable_first_ascent {
                Some(LineMetricStyle::Typographic)
            } else {
                None
            },
            if disable_last_descent {
                Some(LineMetricStyle::Typographic)
            } else {
                None
            },
        )
    };

    WrapResult {
        lines,
        placeholder_updates,
        height: state.height,
        min_intrinsic_width: state.min_intrinsic_width,
        max_intrinsic_width: state.max_intrinsic_width,
        max_width_with_trailing_spaces,
        exceeded_max_lines: state.exceeded_max_lines,
        first_line_ascent_style,
        last_line_descent_style,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_run() -> WrapRunInput {
        WrapRunInput {
            is_placeholder: false,
            ascent: -10.0,
            descent: 4.0,
            leading: 0.0,
            correct_ascent: -10.0,
            correct_descent: 4.0,
            correct_leading: 0.0,
            height_multiplier: 0.0,
            font_size: 14.0,
            use_half_leading: false,
            baseline_shift: 0.0,
            placeholder_alignment: PlaceholderAlignment::Baseline,
            placeholder_baseline: TextBaseline::Alphabetic,
            placeholder_height: 0.0,
            placeholder_baseline_offset: 0.0,
        }
    }

    fn make_cluster(
        idx: usize,
        width: f32,
        ws: bool,
        soft: bool,
        hard: bool,
        shy: bool,
    ) -> WrapClusterInput {
        WrapClusterInput {
            run_index: 0,
            text_range: IndexRange::new(idx, idx + 1),
            start_pos: idx,
            end_pos: idx + 1,
            width,
            trimmed_width_end: width,
            is_whitespace_break: ws,
            is_intra_word_break: false,
            is_hard_break: hard,
            is_soft_break: soft,
            is_soft_hyphen: shy,
        }
    }

    fn sentinel(pos: usize) -> WrapClusterInput {
        WrapClusterInput {
            run_index: EMPTY_INDEX,
            text_range: IndexRange::new(pos, pos),
            start_pos: 0,
            end_pos: 0,
            width: 0.0,
            trimmed_width_end: 0.0,
            is_whitespace_break: false,
            is_intra_word_break: false,
            is_hard_break: false,
            is_soft_break: false,
            is_soft_hyphen: false,
        }
    }

    #[test]
    fn line_breaker_rounding_hack() {
        let b = LineBreakerWithLittleRounding::new(100.0, true);
        assert!(!b.break_line(99.5));
        assert!(!b.break_line(100.004));
        assert!(b.break_line(100.006));
        assert!(b.break_line(101.0));

        let b_no = LineBreakerWithLittleRounding::new(100.0, false);
        assert!(!b_no.break_line(100.009));
        assert!(b_no.break_line(100.011));
    }

    #[test]
    fn wrap_two_words_and_hard_break() {
        // "ab cd\n"
        let mut runs = [make_run()];
        let clusters = [
            make_cluster(0, 10.0, false, false, false, false), // 'a'
            make_cluster(1, 10.0, false, false, false, false), // 'b'
            make_cluster(2, 5.0, true, true, false, false),    // ' '
            make_cluster(3, 10.0, false, false, false, false), // 'c'
            make_cluster(4, 10.0, false, false, false, false), // 'd'
            make_cluster(5, 0.0, true, false, true, false),    // '\n'
            sentinel(6),
        ];
        let cfg = WrapConfig {
            max_width: 30.0,
            text_len: 6,
            max_lines: usize::MAX,
            effective_align: TextAlign::Left,
            has_ellipsis: false,
            has_soft_hyphen_string: false,
            text_height_behavior: 0,
            apply_rounding_hack: true,
            strut_enabled: false,
            strut_force_height: false,
            strut_metrics: LineMetricsInternal::default(),
            empty_metrics: LineMetricsInternal::from_adl(-10.0, 4.0, 0.0),
            ignore_ellipsis_fix: false,
            ignore_ellipsize_truncated_lines: false,
        };
        let res = break_text_into_lines(&mut runs, &clusters, &cfg, |_| 0.0);
        // Line 1: "ab" (width 20, with space 25)
        // Line 2: "cd" (width 20, hard break)
        // Line 3: empty line after trailing '\n'
        assert_eq!(res.lines.len(), 3);
        assert_eq!(res.lines[0].text_excluding_spaces, IndexRange::new(0, 2));
        assert_eq!(res.lines[0].advance.x, 20.0);
        assert_eq!(res.lines[1].text_excluding_spaces, IndexRange::new(3, 5));
        assert_eq!(res.lines[1].advance.x, 20.0);
        assert_eq!(res.lines[2].advance.x, 0.0);
        assert_eq!(res.height, 42.0);
        assert!(!res.exceeded_max_lines);
    }

    #[test]
    fn wrap_soft_hyphen_reservation() {
        // "a\u{00AD}b\u{00AD}c" where each letter is 10, soft hyphen is 0, drawn hyphen is 6.
        // maxWidth = 22: "a-" = 16 fits; "ab-" = 26 doesn't fit, so must fall back to "a-"!
        let mut runs = [make_run()];
        let clusters = [
            make_cluster(0, 10.0, false, false, false, false),
            make_cluster(1, 0.0, false, true, false, true),
            make_cluster(2, 10.0, false, false, false, false),
            make_cluster(3, 0.0, false, true, false, true),
            make_cluster(4, 10.0, false, true, false, false),
            sentinel(5),
        ];
        let cfg = WrapConfig {
            max_width: 22.0,
            text_len: 5,
            max_lines: usize::MAX,
            effective_align: TextAlign::Left,
            has_ellipsis: false,
            has_soft_hyphen_string: true,
            text_height_behavior: 0,
            apply_rounding_hack: true,
            strut_enabled: false,
            strut_force_height: false,
            strut_metrics: LineMetricsInternal::default(),
            empty_metrics: LineMetricsInternal::from_adl(-10.0, 4.0, 0.0),
            ignore_ellipsis_fix: false,
            ignore_ellipsize_truncated_lines: false,
        };
        let res = break_text_into_lines(&mut runs, &clusters, &cfg, |_| 6.0);
        assert_eq!(res.lines.len(), 2);
        // Line 1 breaks after first soft hyphen (clusters 0..2)
        assert_eq!(res.lines[0].clusters, IndexRange::new(0, 2));
        // Line 2 has "bc" (clusters 2..5)
        assert_eq!(res.lines[1].clusters, IndexRange::new(2, 5));
        assert_eq!(res.min_intrinsic_width, 16.0);
    }

    #[test]
    fn wrap_max_lines_and_exceeded() {
        let mut runs = [make_run()];
        let clusters = [
            make_cluster(0, 20.0, false, false, false, false),
            make_cluster(1, 5.0, true, true, false, false),
            make_cluster(2, 20.0, false, true, false, false),
            sentinel(3),
        ];
        let cfg = WrapConfig {
            max_width: 22.0,
            text_len: 3,
            max_lines: 1,
            effective_align: TextAlign::Left,
            has_ellipsis: true,
            has_soft_hyphen_string: false,
            text_height_behavior: 0,
            apply_rounding_hack: true,
            strut_enabled: false,
            strut_force_height: false,
            strut_metrics: LineMetricsInternal::default(),
            empty_metrics: LineMetricsInternal::from_adl(-10.0, 4.0, 0.0),
            ignore_ellipsis_fix: false,
            ignore_ellipsize_truncated_lines: false,
        };
        let res = break_text_into_lines(&mut runs, &clusters, &cfg, |_| 0.0);
        assert_eq!(res.lines.len(), 1);
        assert!(res.lines[0].add_ellipsis);
        assert!(res.exceeded_max_lines);
    }
}
