//! Safe Rust port of `Run.cpp` plus `Cluster::Cluster` and `Run::calculateWidth`
//! (from `ParagraphImpl.cpp`).

use crate::code_unit_flags;
use crate::{
    cpp_min_f32, sk_double_floor2int, sk_scalar_nearly_zero, IndexRange, LineMetricsInternal,
    PlaceholderAlignment, Point, TextBaseline, EMPTY_INDEX, SCALAR_NEARLY_ZERO,
};

/// Result of `Run::calculateMetrics()`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunCorrectMetrics {
    pub correct_ascent: f32,
    pub correct_descent: f32,
    pub correct_leading: f32,
}

/// Result of `Run::updateMetrics()` for placeholder runs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaceholderRunMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub correct_ascent: f32,
    pub correct_descent: f32,
    pub correct_leading: f32,
}

/// Classification flags computed by `Cluster::Cluster(...)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClusterClassification {
    pub is_whitespace_break: bool,
    pub is_intra_word_break: bool,
    pub is_hard_break: bool,
    pub is_ideographic: bool,
    pub is_soft_hyphen: bool,
}

/// One cluster span yielded by `Run::iterateThroughClustersInTextOrder`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawClusterSpan {
    pub glyph_start: usize,
    pub glyph_end: usize,
    pub char_start: usize,
    pub char_end: usize,
    pub width: f32,
}

/// Four-byte tag helper matching `SkSetFourByteTag(a, b, c, d)`.
#[inline]
pub const fn four_byte_tag(a: u8, b: u8, c: u8, d: u8) -> u32 {
    ((a as u32) << 24) | ((b as u32) << 16) | ((c as u32) << 8) | (d as u32)
}

/// Matches `Run::commit`: returns `true` if any glyph offset has non-zero magnitude
/// (`-0.0` counts as zero).
#[inline]
pub fn has_nonzero_offsets(offsets: &[Point]) -> bool {
    let mut bits: u32 = 0;
    for o in offsets {
        bits |= o.x.to_bits() | o.y.to_bits();
    }
    (bits & 0x7fff_ffff) != 0
}

/// Matches `Run::calculateMetrics()`.
pub fn calculate_run_metrics(
    ascent: f32,
    descent: f32,
    leading: f32,
    height_multiplier: f32,
    font_size: f32,
    use_half_leading: bool,
) -> RunCorrectMetrics {
    // Note: C++ evaluates `fAscent - fLeading * 0.5` in double precision then converts to float.
    let mut correct_ascent = ((ascent as f64) - (leading as f64) * 0.5_f64) as f32;
    let mut correct_descent = ((descent as f64) + (leading as f64) * 0.5_f64) as f32;
    let correct_leading = 0.0_f32;

    if sk_scalar_nearly_zero(height_multiplier, SCALAR_NEARLY_ZERO) {
        return RunCorrectMetrics {
            correct_ascent,
            correct_descent,
            correct_leading,
        };
    }

    let run_height = height_multiplier * font_size;
    let font_intrinsic_height = correct_descent - correct_ascent;
    if use_half_leading {
        let extra_leading = (run_height - font_intrinsic_height) / 2.0_f32;
        correct_ascent -= extra_leading;
        correct_descent += extra_leading;
    } else {
        let multiplier = run_height / font_intrinsic_height;
        correct_ascent *= multiplier;
        correct_descent *= multiplier;
    }

    RunCorrectMetrics {
        correct_ascent,
        correct_descent,
        correct_leading,
    }
}

/// Matches `Run::copyTo` glyph position calculation.
pub fn compute_blob_positions(
    positions: &[Point],
    offsets: Option<&[Point]>,
    just_shifts: Option<&[Point]>,
    pos: usize,
    size: usize,
    out: &mut [Point],
) {
    let has_just = just_shifts.map_or(false, |j| !j.is_empty());
    for i in 0..size {
        let mut pt = positions[i + pos];
        if has_just {
            if let Some(j) = just_shifts {
                pt.x += j[i + pos].x;
            }
        }
        if let Some(offs) = offsets {
            pt.x += offs[i + pos].x;
            pt.y += offs[i + pos].y;
        }
        out[i] = pt;
    }
}

/// Matches `Run::positionX(pos)`.
#[inline]
pub fn run_position_x(positions: &[Point], just_shifts: Option<&[Point]>, pos: usize) -> f32 {
    let shift = match just_shifts {
        Some(j) if !j.is_empty() => j[pos].y,
        _ => 0.0_f32,
    };
    positions[pos].x + shift
}

/// Matches `Run::calculateWidth(start, end, clip)`.
#[inline]
pub fn run_calculate_width(
    positions: &[Point],
    just_shifts: Option<&[Point]>,
    start: usize,
    end: usize,
) -> f32 {
    let correction = match just_shifts {
        Some(j) if end > start && !j.is_empty() => j[end - 1].x - j[start].y,
        _ => 0.0_f32,
    };
    positions[end].x - positions[start].x + correction
}

/// Matches `Run::isCursiveScript()`.
#[inline]
pub fn is_cursive_script(script: u32) -> bool {
    matches!(
        script,
        x if x == four_byte_tag(b'A', b'r', b'a', b'b')
            || x == four_byte_tag(b'R', b'o', b'h', b'g')
            || x == four_byte_tag(b'M', b'a', b'n', b'd')
            || x == four_byte_tag(b'M', b'o', b'n', b'g')
            || x == four_byte_tag(b'N', b'k', b'o', b'o')
            || x == four_byte_tag(b'P', b'h', b'a', b'g')
            || x == four_byte_tag(b'S', b'y', b'r', b'c')
    )
}

/// Matches `Run::isResolved()`.
#[inline]
pub fn is_resolved(glyphs: &[u16]) -> bool {
    !glyphs.contains(&0)
}

/// Matches `Run::addLetterSpacesEvenly(SkScalar space)`.
pub fn add_letter_spaces_evenly_run(positions: &mut [Point], run_size: usize, space: f32) -> f32 {
    let mut shift = 0.0_f32;
    for i in 0..run_size {
        positions[i].x += shift;
        shift += space;
    }
    positions[run_size].x += shift;
    shift
}

/// Matches `Run::addLetterSpacesEvenly(SkScalar space, Cluster* cluster)`.
/// Returns `(shift, half_letter_spacing)`.
pub fn add_letter_spaces_evenly_cluster(
    positions: &mut [Point],
    run_size: usize,
    start_pos: usize,
    end_pos: usize,
    space: f32,
) -> (f32, f32) {
    let mut shift = 0.0_f32;
    for i in start_pos..end_pos {
        positions[i].x += shift;
        shift += space;
    }
    if run_size == end_pos {
        positions[end_pos].x += shift;
    }
    (shift, space / 2.0_f32)
}

/// Matches `Run::shift(const Cluster* cluster, SkScalar offset)`.
pub fn shift_cluster_positions(
    positions: &mut [Point],
    run_size: usize,
    start_pos: usize,
    end_pos: usize,
    offset: f32,
) {
    if offset == 0.0_f32 {
        return;
    }
    for i in start_pos..end_pos {
        positions[i].x += offset;
    }
    if run_size == end_pos && (end_pos > start_pos || run_size == 0) {
        positions[end_pos].x += offset;
    }
}

/// Matches `Run::findLimitingClusters(TextRange text)`.
pub fn find_limiting_clusters(
    text: IndexRange,
    run_text_range: IndexRange,
    run_cluster_range: IndexRange,
    left_to_right: bool,
    cluster_index_from_code_unit: &[usize],
) -> (bool, usize, usize) {
    if text.width() == 0 {
        if text.end > run_text_range.start {
            let idx = cluster_index_from_code_unit[text.end - 1];
            return (true, idx, idx);
        } else {
            return (false, 0, 0);
        }
    }

    if left_to_right {
        // Matches Run.cpp line 174: `clusterRange.start` is default-initialized to 0 before lookup.
        let found = 0usize != run_cluster_range.end;
        let start = cluster_index_from_code_unit[text.start];
        let end = cluster_index_from_code_unit[text.end - 1];
        (found, start, end)
    } else {
        let start = cluster_index_from_code_unit[text.end];
        let end = cluster_index_from_code_unit[text.start + 1];
        let found = end != run_cluster_range.start;
        (found, start, end)
    }
}

/// Matches `Run::updateMetrics(InternalLineMetrics* endlineMetrics)`.
#[allow(clippy::too_many_arguments)]
pub fn update_placeholder_metrics(
    alignment: PlaceholderAlignment,
    baseline: TextBaseline,
    height: f32,
    baseline_offset: f32,
    cur_ascent: f32,
    cur_descent: f32,
    height_multiplier: f32,
    font_size: f32,
    use_half_leading: bool,
    baseline_shift: f32,
    endline_metrics: &mut LineMetricsInternal,
) -> PlaceholderRunMetrics {
    let baseline_adjustment = match baseline {
        TextBaseline::Alphabetic => 0.0_f32,
        TextBaseline::Ideographic => endline_metrics.delta_baselines() / 2.0_f32,
    };

    let leading = 0.0_f32;
    let mut ascent = cur_ascent;
    let mut descent = cur_descent;

    match alignment {
        PlaceholderAlignment::Baseline => {
            ascent = baseline_adjustment - baseline_offset;
            descent = baseline_adjustment + height - baseline_offset;
        }
        PlaceholderAlignment::AboveBaseline => {
            ascent = baseline_adjustment - height;
            descent = baseline_adjustment;
        }
        PlaceholderAlignment::BelowBaseline => {
            ascent = baseline_adjustment;
            descent = baseline_adjustment + height;
        }
        PlaceholderAlignment::Top => {
            descent = height + ascent;
        }
        PlaceholderAlignment::Bottom => {
            ascent = descent - height;
        }
        PlaceholderAlignment::Middle => {
            // Exact C++ double-precision arithmetic from Run.cpp lines 330-332.
            let mid = (-(descent as f64) - (ascent as f64)) / 2.0_f64;
            descent = ((height as f64) / 2.0_f64 - mid) as f32;
            ascent = (-(height as f64) / 2.0_f64 - mid) as f32;
        }
    }

    let corr = calculate_run_metrics(
        ascent,
        descent,
        leading,
        height_multiplier,
        font_size,
        use_half_leading,
    );

    endline_metrics.add_run_values(
        corr.correct_ascent + baseline_shift,
        corr.correct_descent + baseline_shift,
        corr.correct_leading,
        ascent + baseline_shift,
        descent + baseline_shift,
        leading,
    );

    PlaceholderRunMetrics {
        ascent,
        descent,
        leading,
        correct_ascent: corr.correct_ascent,
        correct_descent: corr.correct_descent,
        correct_leading: corr.correct_leading,
    }
}

/// Matches `is_ascii_7bit_space` in `ParagraphImpl.cpp`.
#[inline]
pub fn is_ascii_7bit_space(c: u8) -> bool {
    const SPACE_MASK: u32 = (1 << 9) | (1 << 10) | (1 << 11) | (1 << 12) | (1 << 13);
    c == 32 || (c <= 31 && (SPACE_MASK & (1u32 << c)) != 0)
}

/// Matches `Cluster::Cluster(...)` flag classification in `ParagraphImpl.cpp`.
pub fn classify_cluster(
    text_slice: &[u8],
    text_range: IndexRange,
    code_unit_props: &[u32],
) -> ClusterClassification {
    let is_soft_hyphen = text_slice.len() == 2 && text_slice[0] == 0xC2 && text_slice[1] == 0xAD;
    let mut whitespace_break_len = 0usize;
    let mut intra_word_break_len = 0usize;
    let mut is_ideographic = false;

    if text_slice.len() == 1 && text_slice[0] <= 0x7F {
        if is_ascii_7bit_space(text_slice[0]) {
            whitespace_break_len += 1;
        }
    } else {
        for &props in &code_unit_props[text_range.start..text_range.end] {
            if (props & code_unit_flags::PART_OF_WHITE_SPACE_BREAK)
                == code_unit_flags::PART_OF_WHITE_SPACE_BREAK
            {
                whitespace_break_len += 1;
            }
            if (props & code_unit_flags::PART_OF_INTRA_WORD_BREAK)
                == code_unit_flags::PART_OF_INTRA_WORD_BREAK
            {
                intra_word_break_len += 1;
            }
            if (props & code_unit_flags::IDEOGRAPHIC) == code_unit_flags::IDEOGRAPHIC {
                is_ideographic = true;
            }
        }
    }

    let width = text_range.width();
    let is_whitespace_break = whitespace_break_len == width;
    let is_intra_word_break = intra_word_break_len == width;
    let is_hard_break = (code_unit_props[text_range.end]
        & code_unit_flags::HARD_LINE_BREAK_BEFORE)
        == code_unit_flags::HARD_LINE_BREAK_BEFORE;

    ClusterClassification {
        is_whitespace_break,
        is_intra_word_break,
        is_hard_break,
        is_ideographic,
        is_soft_hyphen,
    }
}

/// Matches `Cluster::roundPos(SkScalar s)`.
#[inline]
pub fn cluster_round_pos(s: f32, width: f32, cluster_size: usize) -> usize {
    let ratio = ((s as f64) * 1.0_f64) / (width as f64);
    sk_double_floor2int(ratio * (cluster_size as f64)) as usize
}

/// Matches `Cluster::trimmedWidth(owner, pos)`.
#[inline]
pub fn cluster_trimmed_width(pos_x_pos: f32, pos_x_start: f32, cluster_width: f32) -> f32 {
    cpp_min_f32(pos_x_pos - pos_x_start, cluster_width)
}

/// Matches `Cluster::sizeToChar` weighted branch (when `fRunIndex != EMPTY_RUN && fWidth > 0`).
pub fn cluster_size_to_char_weighted(
    text: &[u8],
    code_unit_props: &[u32],
    text_range: IndexRange,
    cluster_width: f32,
    ch: usize,
    mut measure_utf8: impl FnMut(usize, usize) -> f32,
) -> f32 {
    if ch <= text_range.start || ch >= text_range.end {
        return 0.0_f32;
    }
    let mut prefix_width = 0.0_f32;
    let mut total_width = 0.0_f32;
    let mut pos = text_range.start;
    let end = text_range.end;
    while pos < end {
        let char_start = pos;
        let u = crate::next_utf8(&text[..end], &mut pos);
        if u < 0 {
            break;
        }
        if (code_unit_props[char_start] & code_unit_flags::GRAPHEME_START)
            != code_unit_flags::GRAPHEME_START
        {
            continue;
        }
        let w = measure_utf8(char_start, pos - char_start);
        if char_start < ch {
            prefix_width += w;
        }
        total_width += w;
    }
    if total_width > 0.0_f32 {
        (cluster_width as f64 * ((prefix_width / total_width) as f64)) as f32
    } else {
        0.0_f32
    }
}

/// Matches `Cluster::sizeToChar` proportional fallback branch.
#[inline]
pub fn cluster_size_to_char_fallback(
    text_range: IndexRange,
    cluster_width: f32,
    ch: usize,
) -> f32 {
    if ch <= text_range.start || ch >= text_range.end {
        return 0.0_f32;
    }
    let shift = ch - text_range.start;
    let ratio = (shift as f64) * 1.0_f64 / (text_range.width() as f64);
    ((cluster_width as f64) * ratio) as f32
}

/// Matches `Cluster::sizeToChar` full dispatch.
pub fn cluster_size_to_char(
    run_index: usize,
    text: &[u8],
    code_unit_props: &[u32],
    text_range: IndexRange,
    cluster_width: f32,
    ch: usize,
    measure_utf8: impl FnMut(usize, usize) -> f32,
) -> f32 {
    if ch <= text_range.start || ch >= text_range.end {
        return 0.0_f32;
    }
    if run_index != EMPTY_INDEX && cluster_width > 0.0_f32 {
        cluster_size_to_char_weighted(
            text,
            code_unit_props,
            text_range,
            cluster_width,
            ch,
            measure_utf8,
        )
    } else {
        cluster_size_to_char_fallback(text_range, cluster_width, ch)
    }
}

/// Matches `Cluster::sizeFromChar`.
pub fn cluster_size_from_char(
    run_index: usize,
    text: &[u8],
    code_unit_props: &[u32],
    text_range: IndexRange,
    cluster_width: f32,
    ch: usize,
    measure_utf8: impl FnMut(usize, usize) -> f32,
) -> f32 {
    if ch < text_range.start || ch + 1 >= text_range.end {
        return 0.0_f32;
    }
    cluster_width
        - cluster_size_to_char(
            run_index,
            text,
            code_unit_props,
            text_range,
            cluster_width,
            ch + 1,
            measure_utf8,
        )
}

/// Streaming zero-allocation port of `Run::iterateThroughClustersInTextOrder`.
#[allow(clippy::too_many_arguments)]
pub fn for_each_cluster_in_text_order(
    run_size: usize,
    left_to_right: bool,
    text_range: IndexRange,
    utf8_begin: usize,
    utf8_end: usize,
    cluster_start: usize,
    cluster_indexes: &[u32],
    positions: &[Point],
    just_shifts: Option<&[Point]>,
    mut emit: impl FnMut(RawClusterSpan),
) {
    if run_size == 0 {
        emit(RawClusterSpan {
            glyph_start: 0,
            glyph_end: 0,
            char_start: text_range.start,
            char_end: text_range.end,
            width: 0.0_f32,
        });
        return;
    }

    if left_to_right {
        let mut start = 0usize;
        let mut cluster = utf8_begin;
        for glyph in 1..=run_size {
            let next_cluster = cluster_indexes[glyph] as usize;
            if next_cluster <= cluster {
                continue;
            }
            emit(RawClusterSpan {
                glyph_start: start,
                glyph_end: glyph,
                char_start: cluster_start + cluster,
                char_end: cluster_start + next_cluster,
                width: run_calculate_width(positions, just_shifts, start, glyph),
            });
            start = glyph;
            cluster = next_cluster;
        }
    } else {
        let mut glyph = run_size;
        let mut cluster = utf8_begin;
        let mut start = (run_size as isize) - 1;
        while start >= 0 {
            let start_u = start as usize;
            let next_cluster = if start_u == 0 {
                utf8_end
            } else {
                cluster_indexes[start_u - 1] as usize
            };
            if next_cluster > cluster {
                emit(RawClusterSpan {
                    glyph_start: start_u,
                    glyph_end: glyph,
                    char_start: cluster_start + cluster,
                    char_end: cluster_start + next_cluster,
                    width: run_calculate_width(positions, just_shifts, start_u, glyph),
                });
                glyph = start_u;
                cluster = next_cluster;
            }
            start -= 1;
        }
    }
}

/// Matches `Run::iterateThroughClustersInTextOrder`.
#[allow(clippy::too_many_arguments)]
pub fn iterate_clusters_in_text_order(
    run_size: usize,
    left_to_right: bool,
    text_range: IndexRange,
    utf8_begin: usize,
    utf8_end: usize,
    cluster_start: usize,
    cluster_indexes: &[u32],
    positions: &[Point],
    just_shifts: Option<&[Point]>,
) -> Vec<RawClusterSpan> {
    let mut out = Vec::new();
    for_each_cluster_in_text_order(
        run_size,
        left_to_right,
        text_range,
        utf8_begin,
        utf8_end,
        cluster_start,
        cluster_indexes,
        positions,
        just_shifts,
        |span| out.push(span),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_scaling_and_half_leading() {
        // No height multiplier
        let m0 = calculate_run_metrics(-10.0, 4.0, 2.0, 0.0, 14.0, false);
        assert_eq!(m0.correct_ascent, -11.0);
        assert_eq!(m0.correct_descent, 5.0);
        assert_eq!(m0.correct_leading, 0.0);

        // Scaled height
        let m1 = calculate_run_metrics(-10.0, 4.0, 2.0, 2.0, 16.0, false);
        // intrinsic = 16, run_height = 32 -> multiplier = 2
        assert_eq!(m1.correct_ascent, -22.0);
        assert_eq!(m1.correct_descent, 10.0);

        // Half leading
        let m2 = calculate_run_metrics(-10.0, 4.0, 2.0, 2.0, 16.0, true);
        // extra = (32 - 16)/2 = 8 -> ascent = -19, descent = 13
        assert_eq!(m2.correct_ascent, -19.0);
        assert_eq!(m2.correct_descent, 13.0);
    }

    #[test]
    fn offsets_and_cursive_scripts() {
        assert!(!has_nonzero_offsets(&[
            Point::new(0.0, -0.0),
            Point::new(-0.0, 0.0)
        ]));
        assert!(has_nonzero_offsets(&[
            Point::new(0.0, 0.0),
            Point::new(0.0, 0.25)
        ]));
        assert!(is_cursive_script(four_byte_tag(b'A', b'r', b'a', b'b')));
        assert!(is_cursive_script(four_byte_tag(b'S', b'y', b'r', b'c')));
        assert!(!is_cursive_script(four_byte_tag(b'L', b'a', b't', b'n')));
    }

    #[test]
    fn placeholder_metrics_alignments() {
        let mut lm = LineMetricsInternal::from_adl(-10.0, 4.0, 0.0);
        let r = update_placeholder_metrics(
            PlaceholderAlignment::AboveBaseline,
            TextBaseline::Alphabetic,
            20.0,
            0.0,
            -10.0,
            4.0,
            0.0,
            14.0,
            false,
            0.0,
            &mut lm,
        );
        assert_eq!(r.ascent, -20.0);
        assert_eq!(r.descent, 0.0);
        assert_eq!(lm.ascent, -20.0);
        assert_eq!(lm.descent, 4.0);
    }

    #[test]
    fn cluster_classification_and_ligature_split() {
        let props = [
            code_unit_flags::GRAPHEME_START,
            code_unit_flags::GRAPHEME_START,
            code_unit_flags::GRAPHEME_START,
            code_unit_flags::HARD_LINE_BREAK_BEFORE,
        ];
        let cls = classify_cluster(b" ", IndexRange::new(0, 1), &[0, 0]);
        assert!(cls.is_whitespace_break);
        assert!(!cls.is_soft_hyphen);

        let shy = classify_cluster(&[0xC2, 0xAD], IndexRange::new(0, 2), &[0, 0, 0]);
        assert!(shy.is_soft_hyphen);

        // Proportional ligature "ffi" with widths 3, 3, 2 (total 8) inside cluster width 16
        let w = cluster_size_to_char(
            0,
            b"ffi",
            &props,
            IndexRange::new(0, 3),
            16.0,
            2,
            |start, _len| if start < 2 { 3.0 } else { 2.0 },
        );
        assert_eq!(w, 12.0);
    }

    #[test]
    fn iterate_clusters_ltr_and_rtl() {
        let pos = [
            Point::new(0.0, 0.0),
            Point::new(5.0, 0.0),
            Point::new(12.0, 0.0),
        ];
        // LTR: glyphs 0 (char 0), 1 (char 1), end (char 2)
        let ltr = iterate_clusters_in_text_order(
            2,
            true,
            IndexRange::new(0, 2),
            0,
            2,
            0,
            &[0, 1, 2],
            &pos,
            None,
        );
        assert_eq!(ltr.len(), 2);
        assert_eq!(ltr[0].width, 5.0);
        assert_eq!(ltr[1].width, 7.0);

        // RTL: glyph 0 (char 1), glyph 1 (char 0), end (char 0)
        let rtl = iterate_clusters_in_text_order(
            2,
            false,
            IndexRange::new(0, 2),
            0,
            2,
            0,
            &[1, 0, 0],
            &pos,
            None,
        );
        assert_eq!(rtl.len(), 2);
        // Logical order: char [0..1) is glyph [1..2) width 7; char [1..2) is glyph [0..1) width 5
        assert_eq!(rtl[0].char_start, 0);
        assert_eq!(rtl[0].char_end, 1);
        assert_eq!(rtl[0].glyph_start, 1);
        assert_eq!(rtl[0].glyph_end, 2);
        assert_eq!(rtl[0].width, 7.0);
        assert_eq!(rtl[1].char_start, 1);
        assert_eq!(rtl[1].char_end, 2);
        assert_eq!(rtl[1].glyph_start, 0);
        assert_eq!(rtl[1].glyph_end, 1);
        assert_eq!(rtl[1].width, 5.0);
    }
}
