//! Safe Rust implementation of SkSG geometry nodes & effects:
//! - `GeometryNode`
//! - `Rect` / `RRect` / `Path` / `Plane`
//! - `Merge` (mode→PathOp mapping & OpBuilder/PathBuilder state machine)
//! - `GeometryEffect` (`TrimEffect`, `GeometryTransform`, `FillTypeOverride`,
//!   `DashEffect`, `RoundEffect`, `OffsetEffect`)
//! - `Text` alignment & bounds
//! - `Image` bounds & mask isolation check

use crate::math::{nearly_zero, Matrix3, Point, Rect};

// ============================================================================
// GeometryNode / Path / Plane
// ============================================================================

/// Bounds pre-check for `GeometryNode::contains(p)`.
#[inline]
pub fn geometry_bounds_contains(bounds: Rect, p: Point) -> bool {
    bounds.contains(p.x, p.y)
}

/// Matches `SkPathFillType` enum discriminants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PathFillType {
    Winding = 0,
    EvenOdd = 1,
    InverseWinding = 2,
    InverseEvenOdd = 3,
}

impl PathFillType {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Winding,
            1 => Self::EvenOdd,
            2 => Self::InverseWinding,
            _ => Self::InverseEvenOdd,
        }
    }

    /// Returns `true` for finite ("containing") fill types (`kWinding`, `kEvenOdd`).
    #[inline]
    pub const fn is_finite_fill(self) -> bool {
        matches!(self, Self::Winding | Self::EvenOdd)
    }
}

/// Computes `Path::onRevalidate` bounds:
/// finite fills use tight path bounds; inverse fills return `Rect::LARGE_S32`.
#[inline]
pub fn revalidate_path_bounds(fill_type: PathFillType, tight_bounds: Rect) -> Rect {
    if fill_type.is_finite_fill() {
        tight_bounds
    } else {
        Rect::LARGE_S32
    }
}

/// Bounds returned by `Plane::onRevalidate` (`SkRect::MakeLTRB(SK_ScalarMin, SK_ScalarMin, SK_ScalarMax, SK_ScalarMax)`).
#[inline]
pub const fn plane_bounds() -> Rect {
    Rect::LARGEST
}

// ============================================================================
// Merge
// ============================================================================

/// Matches `sksg::Merge::Mode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MergeMode {
    Merge = 0,
    Union = 1,
    Intersect = 2,
    Difference = 3,
    ReverseDifference = 4,
    Xor = 5,
}

impl MergeMode {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Merge,
            1 => Self::Union,
            2 => Self::Intersect,
            3 => Self::Difference,
            4 => Self::ReverseDifference,
            _ => Self::Xor,
        }
    }
}

/// Matches `SkPathOp` discriminants (`include/pathops/SkPathOps.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PathOp {
    Difference = 0,
    Intersect = 1,
    Union = 2,
    Xor = 3,
    ReverseDifference = 4,
}

/// Maps `sksg::Merge::Mode` to `SkPathOp` (`SkSGMerge.cpp` lines 51–68).
#[inline]
pub const fn merge_mode_to_path_op(mode: MergeMode) -> PathOp {
    match mode {
        MergeMode::Union => PathOp::Union,
        MergeMode::Intersect => PathOp::Intersect,
        MergeMode::Difference => PathOp::Difference,
        MergeMode::ReverseDifference => PathOp::ReverseDifference,
        MergeMode::Xor => PathOp::Xor,
        MergeMode::Merge => PathOp::Union,
    }
}

/// Action emitted by [`plan_merge_steps`] describing the exact sequence of
/// `SkPathBuilder` and `SkOpBuilder` operations in `Merge::onRevalidate`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeAction {
    /// Resolve current `SkOpBuilder` into `merger` (clearing `in_builder`).
    ResolveBuilderIntoMerger,
    /// Append path at index `rec_index` into `merger` (first sets fill type, rest `addPath`).
    AppendToMerger { rec_index: usize },
    /// Flush `merger.detach()` into `SkOpBuilder` with `PathOp::Union` (`in_builder = true`).
    FlushMergerIntoBuilder,
    /// Add path at index `rec_index` to `SkOpBuilder` with `op`.
    AddToBuilder { rec_index: usize, op: PathOp },
    /// Finalize from `SkOpBuilder::resolve().value_or(SkPath())`.
    FinishFromBuilder,
    /// Finalize from `merger.detach()`.
    FinishFromMerger,
}

/// Plans the exact execution sequence for `Merge::onRevalidate` (`SkSGMerge.cpp` lines 70–115).
pub fn plan_merge_steps(modes: &[MergeMode]) -> Vec<MergeAction> {
    let mut actions = Vec::with_capacity(modes.len() * 2 + 1);
    let mut in_builder = false;

    for (idx, &mode) in modes.iter().enumerate() {
        if mode == MergeMode::Merge {
            if in_builder {
                actions.push(MergeAction::ResolveBuilderIntoMerger);
                in_builder = false;
            }
            actions.push(MergeAction::AppendToMerger { rec_index: idx });
        } else {
            if !in_builder {
                actions.push(MergeAction::FlushMergerIntoBuilder);
                in_builder = true;
            }
            actions.push(MergeAction::AddToBuilder {
                rec_index: idx,
                op: merge_mode_to_path_op(mode),
            });
        }
    }

    if in_builder {
        actions.push(MergeAction::FinishFromBuilder);
    } else {
        actions.push(MergeAction::FinishFromMerger);
    }
    actions
}

// ============================================================================
// GeometryEffect: DashEffect & OffsetEffect
// ============================================================================

/// Normalizes dash intervals for `DashEffect::onRevalidateEffect`:
/// - Empty intervals -> `None`.
/// - Odd interval count -> repeated once to form an even-length sequence (SVG stroke-dasharray).
/// - Even interval count -> returned as-is.
///
/// Matches `SkSGGeometryEffect.cpp` lines 114–133.
pub fn normalize_dash_intervals(intervals: &[f32]) -> Option<Vec<f32>> {
    if intervals.is_empty() {
        return None;
    }
    if (intervals.len() & 1) != 0 {
        let mut out = Vec::with_capacity(intervals.len() * 2);
        out.extend_from_slice(intervals);
        out.extend_from_slice(intervals);
        Some(out)
    } else {
        Some(intervals.to_vec())
    }
}

/// Zero-allocation version of [`normalize_dash_intervals`] writing into `out`.
///
/// Returns the normalized length (`0` if `intervals` is empty). When `out` is
/// `Some`, copies the normalized intervals into `out[..norm_len]`.
#[inline]
pub fn normalize_dash_intervals_into(intervals: &[f32], out: Option<&mut [f32]>) -> usize {
    let n = intervals.len();
    if n == 0 {
        return 0;
    }
    let is_odd = (n & 1) != 0;
    let norm_len = if is_odd { n * 2 } else { n };
    if let Some(dst) = out {
        dst[..n].copy_from_slice(intervals);
        if is_odd {
            dst[n..norm_len].copy_from_slice(intervals);
        }
    }
    norm_len
}

/// Computed parameters for `OffsetEffect::onRevalidateEffect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OffsetPlan {
    /// Whether offset should be applied (`!SkScalarNearlyZero(offset)`).
    pub apply: bool,
    /// Stroke width (`abs_offset * 2.0`), clamped in device space.
    pub stroke_width: f32,
    /// PathOp to apply (`Union` if `offset > 0`, `Difference` otherwise).
    pub op: PathOp,
}

/// Maximum device-space offset (`kMaxDevOffset = 100000` in `SkSGGeometryEffect.cpp`).
pub const MAX_DEV_OFFSET: f32 = 100_000.0_f32;

/// Computes `OffsetEffect::onRevalidateEffect` clamped stroke width & PathOp.
///
/// Matches `SkSGGeometryEffect.cpp` lines 168–185 bit-for-bit.
pub fn plan_offset_effect(offset: f32, min_scale: f32) -> OffsetPlan {
    if nearly_zero(offset) {
        return OffsetPlan {
            apply: false,
            stroke_width: 0.0,
            op: PathOp::Union,
        };
    }

    let max_abs_offset = if min_scale < 0.0 {
        MAX_DEV_OFFSET
    } else {
        MAX_DEV_OFFSET / min_scale
    };
    let abs_offset = max_abs_offset.min(offset.abs());
    let op = if offset > 0.0 {
        PathOp::Union
    } else {
        PathOp::Difference
    };

    OffsetPlan {
        apply: true,
        stroke_width: abs_offset * 2.0,
        op,
    }
}

/// Convenience wrapper computing `OffsetPlan` directly from `ctm`.
pub fn plan_offset_effect_with_ctm(offset: f32, ctm: &Matrix3) -> OffsetPlan {
    plan_offset_effect(offset, ctm.min_scale())
}

// ============================================================================
// Text
// ============================================================================

/// Matches `SkTextUtils::Align`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum TextAlign {
    Left = 0,
    Center = 1,
    Right = 2,
}

impl TextAlign {
    #[inline]
    pub const fn from_u32(v: u32) -> Self {
        match v {
            1 => Self::Center,
            2 => Self::Right,
            _ => Self::Left,
        }
    }
}

/// Computes `Text::alignedPosition(advance)` (`SkSGText.cpp` lines 31–46).
#[inline]
pub fn text_aligned_position(position: Point, advance: f32, align: TextAlign) -> Point {
    let mut aligned = position;
    match align {
        TextAlign::Left => {}
        TextAlign::Center => aligned.offset(-advance / 2.0, 0.0),
        TextAlign::Right => aligned.offset(-advance, 0.0),
    }
    aligned
}

/// Computes `Text::onRevalidate` offset bounds from the blob bounds (`SkSGText.cpp` lines 68–71).
#[inline]
pub fn text_revalidate_bounds(position: Point, blob_bounds: Rect, align: TextAlign) -> Rect {
    let aligned_pos = text_aligned_position(position, blob_bounds.width(), align);
    blob_bounds.make_offset(aligned_pos.x, aligned_pos.y)
}

// ============================================================================
// Image
// ============================================================================

/// Computes `Image::onRevalidate` bounds from integer image dimensions (`SkSGImage.cpp` line 47).
#[inline]
pub fn image_bounds(has_image: bool, left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    if has_image {
        Rect::from_ltrb(left as f32, top as f32, right as f32, bottom as f32)
    } else {
        Rect::EMPTY
    }
}
