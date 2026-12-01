#![forbid(unsafe_code)]

//! Port of `src/text/gpu/SubRunContainer.cpp`.
//!
//! Covers all algorithmic logic for SubRun creation, deserialization validation,
//! glyph preparation (SDFT, DirectMask, TransformedMask, Path, Drawable),
//! multi-mask format run partitioning, safe bounding box reconstruction,
//! perspective conditioning, atlas dimension reduction, and path drawing setup.

use crate::{
    format_from_sk_glyph,
    glyph_vector::glyph_vector_size,
    sub_run_allocator::will_count_fit,
    sub_run_control::SK_SIDE_TOO_BIG_FOR_ATLAS,
    vertex_filler::valid_direct_position,
    GlyphAction, GlyphActionType, GlyphRect, GpuMaskFormat, PaintStyle, SubRunStreamTag,
};
use skia_rs_geometry::{
    matrix::{MTRANS_X, MTRANS_Y},
    scalar_nearly_zero, IPoint, Matrix, Point, Rect, SK_SCALAR_NEARLY_ZERO,
};
use skia_rs_text::{glyph::pack_glyph_id_point, FontEdging};

/// Maximum glyph coordinate magnitude matching `kMaxGlyphPositionCoord = 1e14f`.
pub const MAX_GLYPH_POSITION_COORD: f32 = 1e14_f32;

/// Maximum glyph side for bilerp-padded atlas subruns (`256 - 2 = 254`).
pub const MAX_BILERP_ATLAS_DIMENSION: f32 = SK_SIDE_TOO_BIG_FOR_ATLAS - 2.0;

/// Mirrors `valid_glyph_position(SkPoint pt)`.
#[inline]
pub fn valid_glyph_position(pt: Point) -> bool {
    pt.is_finite()
        && pt.x.abs() <= MAX_GLYPH_POSITION_COORD
        && pt.y.abs() <= MAX_GLYPH_POSITION_COORD
}

/// Mirrors `valid_creation_matrix(const SkMatrix& m)`.
#[inline]
pub fn valid_creation_matrix(m: &Matrix) -> bool {
    m.is_finite() && !m.has_perspective() && m.invert().is_some()
}

/// Mirrors `valid_direct_creation_matrix(const SkMatrix& m)`.
#[inline]
pub fn valid_direct_creation_matrix(m: &Matrix) -> bool {
    valid_creation_matrix(m) && valid_glyph_position(Point::new(m.mat[MTRANS_X], m.mat[MTRANS_Y]))
}

/// Mirrors `glyph_bounds(SkGlyphDigest digest, int inset, SkPoint origin)`.
#[inline]
pub fn glyph_bounds(digest_bounds: GlyphRect, inset: i32, origin: Point) -> GlyphRect {
    let f = inset as f32;
    digest_bounds.inset(f, f).offset_pt(origin)
}

/// Mirrors `glyph_bounds_from_left_top(SkGlyphDigest digest, int inset, SkPoint leftTop)`.
#[inline]
pub fn glyph_bounds_from_left_top(
    digest_bounds: GlyphRect,
    inset: i32,
    left_top: Point,
) -> GlyphRect {
    let b_lt = digest_bounds.left_top();
    let f = inset as f32;
    let offset = Point::new(left_top.x - b_lt.x - f, left_top.y - b_lt.y - f);
    glyph_bounds(digest_bounds, inset, offset)
}

/// Mirrors `SubRunContainer::AllocSizeHintFromBuffer` sanitization.
#[inline]
pub const fn sanitize_alloc_size_hint(hint: i32) -> i32 {
    if hint < 0 || (1 << 16) < hint {
        128
    } else {
        hint
    }
}

/// Mirrors `SubRunContainer::EstimateAllocSize`.
#[inline]
pub const fn estimate_alloc_size(
    total_glyph_count: usize,
    run_count: usize,
    align_of_direct_subrun: usize,
    align_of_point: usize,
    sizeof_direct_subrun: usize,
    sizeof_subrun_container: usize,
    sizeof_glyph_vector: usize,
    max_align: usize,
    glyph_bytes_size: usize,
) -> usize {
    let vertex_data_to_subrun_padding = align_of_direct_subrun.saturating_sub(align_of_point);
    total_glyph_count * std::mem::size_of::<Point>()
        + glyph_vector_size(
            sizeof_glyph_vector,
            max_align,
            glyph_bytes_size,
            total_glyph_count as i32,
        )
        + run_count * (sizeof_direct_subrun + vertex_data_to_subrun_padding)
        + sizeof_subrun_container
}

/// Validates the point count read in `make_points_from_buffer`.
#[inline]
pub const fn validate_points_count(glyph_count: u32) -> bool {
    glyph_count != 0
        && glyph_count <= i32::MAX as u32
        && will_count_fit(glyph_count as i32, std::mem::size_of::<Point>())
}

/// Validates every point in a deserialized glyph position array.
pub fn validate_glyph_positions(positions: &[Point]) -> bool {
    positions.iter().all(|&pt| valid_glyph_position(pt))
}

/// Validates every point in a deserialized direct-mask glyph position array.
pub fn validate_direct_positions(positions: &[Point]) -> bool {
    positions.iter().all(|&pt| valid_direct_position(pt))
}

/// Validates a `VertexFiller` deserialization header (`make_vertex_filler_from_buffer`).
#[inline]
pub fn validate_vertex_filler_header(
    mask_format_raw: i32,
    can_draw_direct: bool,
    action_type: u8,
    creation_matrix: &Matrix,
) -> bool {
    if GpuMaskFormat::from_i32(mask_format_raw).is_none() {
        return false;
    }
    if can_draw_direct != (action_type == GlyphActionType::DirectMask as u8) {
        return false;
    }
    if can_draw_direct {
        valid_direct_creation_matrix(creation_matrix)
    } else {
        valid_creation_matrix(creation_matrix)
    }
}

/// Mirrors `reconstruct_safe_bounds` given per-glyph `left_tops` and `digest_bounds`.
pub fn reconstruct_safe_bounds(
    left_tops: &[Point],
    digest_bounds: &[GlyphRect],
    inset: i32,
) -> Option<Rect> {
    if left_tops.len() != digest_bounds.len() {
        return None;
    }
    let mut bounding_rect = GlyphRect::empty_rect();
    for (&lt, &db) in left_tops.iter().zip(digest_bounds.iter()) {
        let gb = glyph_bounds_from_left_top(db, inset, lt);
        if !gb.rect().is_finite() {
            return None;
        }
        bounding_rect = bounding_rect.union(gb);
    }
    let rect = if bounding_rect.is_empty() {
        Rect::make_empty()
    } else {
        bounding_rect.rect()
    };
    if rect.is_finite() {
        Some(rect)
    } else {
        None
    }
}

/// A contiguous run of glyphs sharing the same GPU `MaskFormat`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct MaskFormatRun {
    pub start: usize,
    pub count: usize,
    pub format: GpuMaskFormat,
}

/// Mirrors `add_multi_mask_format` partitioning logic.
pub fn partition_multi_mask_format(sk_mask_formats: &[u8]) -> Vec<MaskFormatRun> {
    if sk_mask_formats.is_empty() {
        return Vec::new();
    }
    let mut runs = Vec::new();
    let mut cur_format = format_from_sk_glyph(sk_mask_formats[0]);
    let mut start = 0usize;
    for (i, &raw_fmt) in sk_mask_formats.iter().enumerate().skip(1) {
        let next_format = format_from_sk_glyph(raw_fmt);
        if cur_format != next_format {
            runs.push(MaskFormatRun {
                start,
                count: i - start,
                format: cur_format,
            });
            cur_format = next_format;
            start = i;
        }
    }
    runs.push(MaskFormatRun {
        start,
        count: sk_mask_formats.len() - start,
        format: cur_format,
    });
    runs
}

/// Validates a deserialized `SubRunStreamTag`.
#[inline]
pub const fn validate_sub_run_stream_tag(raw_tag: i32, sdf_text_disabled: bool) -> Option<SubRunStreamTag> {
    if sdf_text_disabled {
        // When SK_DISABLE_SDF_TEXT is defined, kSDFTStreamTag is omitted from the C++ enum:
        // 1=DirectMask, 2=TransformMask, 3=Path, 4=Drawable.
        match raw_tag {
            1 => Some(SubRunStreamTag::DirectMask),
            2 => Some(SubRunStreamTag::TransformMask),
            3 => Some(SubRunStreamTag::Path),
            4 => Some(SubRunStreamTag::Drawable),
            _ => None,
        }
    } else {
        match raw_tag {
            1 => Some(SubRunStreamTag::DirectMask),
            2 => Some(SubRunStreamTag::Sdft),
            3 => Some(SubRunStreamTag::TransformMask),
            4 => Some(SubRunStreamTag::Path),
            5 => Some(SubRunStreamTag::Drawable),
            _ => None,
        }
    }
}

/// Mirrors `AtlasSubRun::IsBigEnough(const SkMatrix& matrix)`.
#[inline]
pub fn is_big_enough(matrix: &Matrix) -> bool {
    matrix.get_max_scale() >= 1.0
}

/// Mirrors `has_some_antialiasing(const SkFont& font)`.
#[inline]
pub const fn has_some_antialiasing(edging: u8) -> bool {
    edging == FontEdging::AntiAlias as u8 || edging == FontEdging::SubpixelAntiAlias as u8
}

/// Mirrors the atlas-mask entry condition in `SubRunContainer::MakeInAlloc`.
#[inline]
pub fn can_enter_atlas_mask_path(
    paint_style: u8,
    stroke_width: f32,
    approximate_device_text_size: f32,
    max_mask_size: f32,
) -> bool {
    (paint_style != PaintStyle::Stroke as u8 || stroke_width != 0.0)
        && approximate_device_text_size < max_mask_size
}

/// Result of computing SDFT creation matrix & validity check.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SdftCreationMatrixResult {
    pub valid: bool,
    pub creation_matrix: Matrix,
}

/// Mirrors SDFT `creationMatrix` setup & validation in `SubRunContainer::MakeInAlloc`.
#[inline]
pub fn compute_sdft_creation_matrix(
    strike_to_source_scale: f32,
    matrix_range_is_valid: bool,
) -> SdftCreationMatrixResult {
    let creation_scale = 1.0_f32 / strike_to_source_scale;
    let creation_matrix = Matrix::scale_translate(creation_scale, creation_scale, 0.0, 0.0);
    let valid = !scalar_nearly_zero(strike_to_source_scale, SK_SCALAR_NEARLY_ZERO)
        && matrix_range_is_valid
        && valid_creation_matrix(&creation_matrix);
    SdftCreationMatrixResult {
        valid,
        creation_matrix,
    }
}

/// Mirrors perspective conditioning of `creationMatrix` for `TransformedMaskSubRun`
/// ("drawing of last resort") in `SubRunContainer::MakeInAlloc:1721-1736`.
pub fn condition_perspective_creation_matrix(
    position_matrix: &Matrix,
    source_bounds_center: Point,
) -> Matrix {
    if !position_matrix.has_perspective() {
        return *position_matrix;
    }
    let max_area_scale = position_matrix.differential_area_scale(source_bounds_center);
    let perspective_factor = if max_area_scale.is_finite()
        && !scalar_nearly_zero(max_area_scale, SK_SCALAR_NEARLY_ZERO)
    {
        max_area_scale.sqrt()
    } else {
        1.0
    };
    Matrix::scale_translate(perspective_factor, perspective_factor, 0.0, 0.0)
}

/// Mirrors one step of the atlas dimension reduction loop in `SubRunContainer::MakeInAlloc:1764-1774`.
/// Returns `true` if `creation_matrix` was scaled down and another gauging pass is required.
#[inline]
pub fn reduce_creation_matrix_for_atlas(creation_matrix: &mut Matrix, max_dimension: f32) -> bool {
    if MAX_BILERP_ATLAS_DIMENSION < max_dimension {
        let reduction_factor = MAX_BILERP_ATLAS_DIMENSION / max_dimension;
        creation_matrix.post_scale(reduction_factor, reduction_factor);
        true
    } else {
        false
    }
}

/// Mirrors `needsExactCTM` calculation in `PathOpSubmitter::submitDraws`.
#[inline]
pub const fn path_submit_needs_exact_ctm(
    has_shader: bool,
    has_path_effect: bool,
    is_fill_or_hairline: bool,
    has_non_blur_mask_filter: bool,
) -> bool {
    has_shader || has_path_effect || !is_fill_or_hairline || has_non_blur_mask_filter
}

/// Computes `strikeToSource` matrix for `PathOpSubmitter` and `DrawableOpSubmitter`.
#[inline]
pub fn compute_strike_to_source_matrix(strike_to_source_scale: f32, draw_origin: Point) -> Matrix {
    let mut m = Matrix::scale_translate(strike_to_source_scale, strike_to_source_scale, 0.0, 0.0);
    m.post_translate(draw_origin.x, draw_origin.y);
    m
}

/// Scales dash intervals and phase by `1 / strike_to_source_scale` for SDFT strikes.
pub fn scale_dash_intervals(
    src_intervals: &[f32],
    phase: f32,
    strike_to_source_scale: f32,
    dst_intervals: &mut [f32],
) -> f32 {
    for (dst, &src) in dst_intervals.iter_mut().zip(src_intervals.iter()) {
        *dst = src / strike_to_source_scale;
    }
    phase / strike_to_source_scale
}

/// Pre-digest step result for direct mask glyph preparation.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DirectMaskPreStep {
    /// 0 = drop (non-finite pos), 1 = reject (non-finite mappedPos), 2 = lookup digest
    pub status: u8,
    pub packed_glyph_id: u32,
    pub mapped_pos: Point,
}

/// Computes `positionMatrixWithRounding = positionMatrix.postTranslate(halfSampleFreq)`.
#[inline]
pub fn direct_mask_rounding_matrix(position_matrix: &Matrix, half_sample_freq: Point) -> Matrix {
    let mut m = *position_matrix;
    m.post_translate(half_sample_freq.x, half_sample_freq.y);
    m
}

/// Pre-digest step for one glyph in `prepare_for_direct_mask_drawing`.
#[inline]
pub fn prepare_direct_mask_pre_step(
    glyph_id: u16,
    pos: Point,
    position_matrix_with_rounding: &Matrix,
    ignore_position_field_mask: IPoint,
) -> DirectMaskPreStep {
    if !pos.is_finite() {
        return DirectMaskPreStep {
            status: 0,
            packed_glyph_id: 0,
            mapped_pos: Point::new(0.0, 0.0),
        };
    }
    let mut mapped = [pos];
    position_matrix_with_rounding.map_points_in_place(&mut mapped);
    let mapped_pos = mapped[0];
    if !mapped_pos.is_finite() {
        return DirectMaskPreStep {
            status: 1,
            packed_glyph_id: 0,
            mapped_pos,
        };
    }
    let packed_glyph_id = pack_glyph_id_point(glyph_id, mapped_pos, ignore_position_field_mask);
    DirectMaskPreStep {
        status: 2,
        packed_glyph_id,
        mapped_pos,
    }
}

/// Outcome of accepting/rejecting/dropping a single glyph during preparation.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GlyphPrepOutcome {
    Drop = 0,
    Accept = 1,
    Reject = 2,
}

/// Post-digest step result for direct mask, transformed mask, or SDFT glyph preparation.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct GlyphPrepPostStep {
    pub outcome: u8,
    pub left_top: Point,
    pub updated_bounding_rect: GlyphRect,
}

/// Post-digest step for `prepare_for_direct_mask_drawing`.
#[inline]
pub fn prepare_direct_mask_post_step(
    action: u8,
    digest_bounds: GlyphRect,
    mapped_pos: Point,
    bounding_rect: GlyphRect,
) -> GlyphPrepPostStep {
    if action == GlyphAction::Accept as u8 {
        let rounded_pos = Point::new(mapped_pos.x.floor(), mapped_pos.y.floor());
        let gb = glyph_bounds(digest_bounds, 0, rounded_pos);
        if !valid_direct_position(gb.left_top()) || !gb.rect().is_finite() {
            return GlyphPrepPostStep {
                outcome: GlyphPrepOutcome::Reject as u8,
                left_top: Point::new(0.0, 0.0),
                updated_bounding_rect: bounding_rect,
            };
        }
        GlyphPrepPostStep {
            outcome: GlyphPrepOutcome::Accept as u8,
            left_top: gb.left_top(),
            updated_bounding_rect: bounding_rect.union(gb),
        }
    } else if action == GlyphAction::Reject as u8 {
        GlyphPrepPostStep {
            outcome: GlyphPrepOutcome::Reject as u8,
            left_top: Point::new(0.0, 0.0),
            updated_bounding_rect: bounding_rect,
        }
    } else {
        GlyphPrepPostStep {
            outcome: GlyphPrepOutcome::Drop as u8,
            left_top: Point::new(0.0, 0.0),
            updated_bounding_rect: bounding_rect,
        }
    }
}

/// Post-digest step for `prepare_for_SDFT_drawing` (inset = 2) and
/// `prepare_for_mask_drawing` (inset = 0).
#[inline]
pub fn prepare_transformed_glyph_post_step(
    action: u8,
    digest_bounds: GlyphRect,
    inset: i32,
    creation_matrix: &Matrix,
    pos: Point,
    bounding_rect: GlyphRect,
) -> GlyphPrepPostStep {
    if action == GlyphAction::Accept as u8 {
        let mut mapped = [pos];
        creation_matrix.map_points_in_place(&mut mapped);
        let mapped_pos = mapped[0];
        if !mapped_pos.is_finite() {
            return GlyphPrepPostStep {
                outcome: GlyphPrepOutcome::Reject as u8,
                left_top: Point::new(0.0, 0.0),
                updated_bounding_rect: bounding_rect,
            };
        }
        let gb = glyph_bounds(digest_bounds, inset, mapped_pos);
        if !gb.rect().is_finite() || !valid_glyph_position(gb.left_top()) {
            return GlyphPrepPostStep {
                outcome: GlyphPrepOutcome::Reject as u8,
                left_top: Point::new(0.0, 0.0),
                updated_bounding_rect: bounding_rect,
            };
        }
        GlyphPrepPostStep {
            outcome: GlyphPrepOutcome::Accept as u8,
            left_top: gb.left_top(),
            updated_bounding_rect: bounding_rect.union(gb),
        }
    } else if action == GlyphAction::Reject as u8 {
        GlyphPrepPostStep {
            outcome: GlyphPrepOutcome::Reject as u8,
            left_top: Point::new(0.0, 0.0),
            updated_bounding_rect: bounding_rect,
        }
    } else {
        GlyphPrepPostStep {
            outcome: GlyphPrepOutcome::Drop as u8,
            left_top: Point::new(0.0, 0.0),
            updated_bounding_rect: bounding_rect,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use skia_rs_text::MaskFormat as SkMaskFormat;

    #[test]
    fn sanitize_hint_and_stream_tags() {
        assert_eq!(sanitize_alloc_size_hint(-1), 128);
        assert_eq!(sanitize_alloc_size_hint((1 << 16) + 1), 128);
        assert_eq!(sanitize_alloc_size_hint(4096), 4096);

        assert_eq!(validate_sub_run_stream_tag(0, false), None);
        assert_eq!(
            validate_sub_run_stream_tag(2, false),
            Some(SubRunStreamTag::Sdft)
        );
        assert_eq!(
            validate_sub_run_stream_tag(2, true),
            Some(SubRunStreamTag::TransformMask)
        );
        assert_eq!(validate_sub_run_stream_tag(6, false), None);
    }

    #[test]
    fn partition_multi_mask_format_splits_runs() {
        let formats = [
            SkMaskFormat::A8 as u8,
            SkMaskFormat::BW as u8, // maps to A8 -> merged!
            SkMaskFormat::ARGB32 as u8,
            SkMaskFormat::LCD16 as u8,
            SkMaskFormat::LCD16 as u8,
            SkMaskFormat::SDF as u8, // maps to A8
        ];
        let runs = partition_multi_mask_format(&formats);
        assert_eq!(
            runs,
            vec![
                MaskFormatRun {
                    start: 0,
                    count: 2,
                    format: GpuMaskFormat::A8
                },
                MaskFormatRun {
                    start: 2,
                    count: 1,
                    format: GpuMaskFormat::Argb
                },
                MaskFormatRun {
                    start: 3,
                    count: 2,
                    format: GpuMaskFormat::A565
                },
                MaskFormatRun {
                    start: 5,
                    count: 1,
                    format: GpuMaskFormat::A8
                },
            ]
        );
    }

    #[test]
    fn reconstruct_safe_bounds_unions_glyphs() {
        let lt = [Point::new(10.0, 20.0), Point::new(25.0, 18.0)];
        let db = [
            GlyphRect::new(0.0, -10.0, 8.0, 2.0),
            GlyphRect::new(1.0, -12.0, 11.0, 0.0),
        ];
        let rect = reconstruct_safe_bounds(&lt, &db, 0).unwrap();
        // Glyph 0: leftTop=(10,20), size=(8,12) -> [10, 20, 18, 32]
        // Glyph 1: leftTop=(25,18), size=(10,12) -> [25, 18, 35, 30]
        assert_eq!(rect, Rect::from_ltrb(10.0, 18.0, 35.0, 32.0));
    }

    #[test]
    fn creation_matrix_validation_and_atlas_reduction() {
        let mut singular = Matrix::identity();
        singular.set_scale(0.0, 1.0);
        assert!(!valid_creation_matrix(&singular));

        let mut persp = Matrix::identity();
        persp.mat[6] = 0.01;
        persp.type_mask = 0x80; // UNKNOWN
        assert!(!valid_creation_matrix(&persp));

        let mut m = Matrix::scale_translate(2.0, 2.0, 0.0, 0.0);
        assert!(reduce_creation_matrix_for_atlas(&mut m, 508.0));
        assert!((m.mat[skia_rs_geometry::matrix::MSCALE_X] - 1.0).abs() < 1e-6);
        assert!(!reduce_creation_matrix_for_atlas(&mut m, 254.0));
    }

    #[test]
    fn direct_mask_prep_steps() {
        let pos_mat = Matrix::identity();
        let rounding = direct_mask_rounding_matrix(&pos_mat, Point::new(0.5, 0.5));
        let pre =
            prepare_direct_mask_pre_step(65, Point::new(10.2, 20.3), &rounding, IPoint { x: 0, y: 0 });
        assert_eq!(pre.status, 2);
        let post = prepare_direct_mask_post_step(
            GlyphAction::Accept as u8,
            GlyphRect::new(1.0, -8.0, 7.0, 2.0),
            pre.mapped_pos,
            GlyphRect::empty_rect(),
        );
        assert_eq!(post.outcome, GlyphPrepOutcome::Accept as u8);
        // floor(10.7)=10, floor(20.8)=20 -> leftTop = (10+1, 20-8) = (11, 12)
        assert_eq!(post.left_top, Point::new(11.0, 12.0));
        assert_eq!(
            post.updated_bounding_rect.rect(),
            Rect::from_ltrb(11.0, 12.0, 17.0, 22.0)
        );
    }
}
