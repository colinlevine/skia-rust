#![forbid(unsafe_code)]

//! Algorithmic logic ported from `ClipStack.cpp`, `GrFixedClip.cpp`, and `StencilMaskHelper.cpp`.

use crate::{
    get_pixel_ibounds, irect_contains, is_pixel_aligned, ClipBoundsType, BOUNDS_TOLERANCE,
};
use skia_rs_geometry::{IRect, Rect};
use std::sync::atomic::{AtomicU32, Ordering};

/// Reserved ClipStack generation IDs matching `ClipStack.cpp`.
pub const CLIP_INVALID_GEN_ID: u32 = 0;
pub const CLIP_EMPTY_GEN_ID: u32 = 1;
pub const CLIP_WIDE_OPEN_GEN_ID: u32 = 2;
const FIRST_UNRESERVED_GEN_ID: u32 = 3;

static NEXT_CLIP_GEN_ID: AtomicU32 = AtomicU32::new(FIRST_UNRESERVED_GEN_ID);

/// Matches `ClipStack.cpp` `next_gen_id()`.
pub fn next_clip_gen_id() -> u32 {
    loop {
        let id = NEXT_CLIP_GEN_ID.fetch_add(1, Ordering::Relaxed);
        if id >= FIRST_UNRESERVED_GEN_ID {
            return id;
        }
    }
}

/// Matches `SkClipOp` (`kDifference = 0`, `kIntersect = 1`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipOp {
    Difference = 0,
    Intersect = 1,
}

/// Matches `GrClip::Effect`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipEffect {
    Clipped = 0,
    Unclipped = 1,
    ClippedOut = 2,
}

/// Matches `ClipStack.cpp` `ClipGeometry`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipGeometry {
    Empty = 0,
    AOnly = 1,
    BOnly = 2,
    Both = 3,
}

/// Matches `ClipStack::ClipState`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipState {
    Empty = 0,
    WideOpen = 1,
    DeviceRect = 2,
    DeviceRRect = 3,
    Complex = 4,
}

/// Matches `GrClipEdgeType`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClipEdgeType {
    FillBW = 0,
    FillAA = 1,
    InverseFillBW = 2,
    InverseFillAA = 3,
}

/// Matches `SkRegion::Op`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum RegionOp {
    Difference = 0,
    Intersect = 1,
    Union = 2,
    Xor = 3,
    ReverseDifference = 4,
    Replace = 5,
}

/// Matches `ClipStack.cpp` `get_clip_edge_type`.
#[inline]
pub const fn get_clip_edge_type(op: ClipOp, aa: bool) -> ClipEdgeType {
    match (op, aa) {
        (ClipOp::Intersect, true) => ClipEdgeType::FillAA,
        (ClipOp::Intersect, false) => ClipEdgeType::FillBW,
        (ClipOp::Difference, true) => ClipEdgeType::InverseFillAA,
        (ClipOp::Difference, false) => ClipEdgeType::InverseFillBW,
    }
}

/// Matches `ClipStack.cpp` `subtract(a, b, exact)`.
#[inline]
pub fn subtract_irect(a: IRect, b: IRect, exact: bool) -> IRect {
    let (diff, is_exact) = IRect::subtract(a, b);
    if is_exact || !exact {
        diff
    } else {
        a
    }
}

/// Matches `ClipStack.cpp` `get_clip_geometry(a, b)`.
pub fn get_clip_geometry(
    a_op: ClipOp,
    a_outer: IRect,
    b_op: ClipOp,
    b_outer: IRect,
    a_contains_b: bool,
    b_contains_a: bool,
) -> ClipGeometry {
    match (a_op, b_op) {
        (ClipOp::Intersect, ClipOp::Intersect) => {
            if !IRect::intersects(a_outer, b_outer) {
                ClipGeometry::Empty
            } else if b_contains_a {
                ClipGeometry::AOnly
            } else if a_contains_b {
                ClipGeometry::BOnly
            } else {
                ClipGeometry::Both
            }
        }
        (ClipOp::Intersect, ClipOp::Difference) => {
            if !IRect::intersects(a_outer, b_outer) {
                ClipGeometry::AOnly
            } else if b_contains_a {
                ClipGeometry::Empty
            } else {
                ClipGeometry::Both
            }
        }
        (ClipOp::Difference, ClipOp::Intersect) => {
            if !IRect::intersects(b_outer, a_outer) {
                ClipGeometry::BOnly
            } else if a_contains_b {
                ClipGeometry::Empty
            } else {
                ClipGeometry::Both
            }
        }
        (ClipOp::Difference, ClipOp::Difference) => {
            if a_contains_b {
                ClipGeometry::AOnly
            } else if b_contains_a {
                ClipGeometry::BOnly
            } else {
                ClipGeometry::Both
            }
        }
    }
}

/// Result of `GrFixedClip::preApply`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct FixedClipPreApplyResult {
    pub effect: ClipEffect,
    pub is_rrect: bool,
    pub rect: Rect,
}

/// Matches `GrFixedClip::preApply`.
pub fn fixed_clip_pre_apply(
    scissor_enabled: bool,
    scissor_rect: IRect,
    window_rects_enabled: bool,
    draw_bounds: Rect,
    aa: bool,
) -> FixedClipPreApplyResult {
    let pixel_bounds = get_pixel_ibounds(draw_bounds, aa, ClipBoundsType::Exterior);
    if !IRect::intersects(scissor_rect, pixel_bounds) {
        return FixedClipPreApplyResult {
            effect: ClipEffect::ClippedOut,
            is_rrect: false,
            rect: Rect::default(),
        };
    }
    if window_rects_enabled {
        return FixedClipPreApplyResult {
            effect: ClipEffect::Clipped,
            is_rrect: false,
            rect: Rect::default(),
        };
    }
    if !scissor_enabled || irect_contains(scissor_rect, pixel_bounds) {
        return FixedClipPreApplyResult {
            effect: ClipEffect::Unclipped,
            is_rrect: false,
            rect: Rect::default(),
        };
    }
    FixedClipPreApplyResult {
        effect: ClipEffect::Clipped,
        is_rrect: true,
        rect: Rect {
            left: scissor_rect.left as f32,
            top: scissor_rect.top as f32,
            right: scissor_rect.right as f32,
            bottom: scissor_rect.bottom as f32,
        },
    }
}

/// Result of `GrFixedClip::apply`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct FixedClipApplyResult {
    pub effect: ClipEffect,
    pub set_scissor: bool,
    pub new_bounds: IRect,
    pub add_window_rects: bool,
}

/// Matches `GrFixedClip::apply`.
pub fn fixed_clip_apply(
    scissor_enabled: bool,
    scissor_rect: IRect,
    window_rects_enabled: bool,
    bounds: IRect,
) -> FixedClipApplyResult {
    if !IRect::intersects(scissor_rect, bounds) {
        return FixedClipApplyResult {
            effect: ClipEffect::ClippedOut,
            set_scissor: false,
            new_bounds: bounds,
            add_window_rects: false,
        };
    }
    let mut effect = ClipEffect::Unclipped;
    let mut set_scissor = false;
    let mut new_bounds = bounds;

    if scissor_enabled && !irect_contains(scissor_rect, bounds) {
        let mut inter = IRect::make_empty();
        if inter.intersect_pair(bounds, scissor_rect) {
            new_bounds = inter;
        }
        set_scissor = true;
        effect = ClipEffect::Clipped;
    }

    let add_window_rects = window_rects_enabled;
    if window_rects_enabled {
        effect = ClipEffect::Clipped;
    }

    FixedClipApplyResult {
        effect,
        set_scissor,
        new_bounds,
        add_window_rects,
    }
}

/// Matches `ClipStack::Draw` constructor bounds calculation.
pub fn compute_clip_draw_bounds(draw_bounds: Rect, aa: bool) -> (Rect, IRect) {
    let pixel_bounds = get_pixel_ibounds(draw_bounds, aa, ClipBoundsType::Exterior);
    let inset = draw_bounds.make_inset(BOUNDS_TOLERANCE, BOUNDS_TOLERANCE);
    let orig_bounds = if inset.is_empty() { draw_bounds } else { inset };
    (orig_bounds, pixel_bounds)
}

/// Result of simplifying a `RawElement`'s bounds and AA mode.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct ElementSimplifyBoundsResult {
    pub is_empty: bool,
    pub outer_f: Rect,
    pub outer_bounds: IRect,
    pub inner_bounds: IRect,
    pub final_aa: bool,
}

/// Matches `ClipStack::RawElement::simplify` bounds & AA calculation for axis-aligned rects,
/// axis-aligned rrects, and general shapes.
pub fn simplify_element_bounds(
    mapped_outer: Rect,
    device_bounds: IRect,
    is_axis_aligned_rect: bool,
    has_rrect_inner: bool,
    rrect_inner: Rect,
    aa: bool,
    force_aa: bool,
) -> ElementSimplifyBoundsResult {
    let dev_f = Rect {
        left: device_bounds.left as f32,
        top: device_bounds.top as f32,
        right: device_bounds.right as f32,
        bottom: device_bounds.bottom as f32,
    };
    let mut outer = mapped_outer;
    if !outer.intersect(dev_f) {
        return ElementSimplifyBoundsResult {
            is_empty: true,
            outer_f: Rect::default(),
            outer_bounds: IRect::make_empty(),
            inner_bounds: IRect::make_empty(),
            final_aa: aa,
        };
    }

    let final_aa = if force_aa && !is_axis_aligned_rect {
        true
    } else {
        aa
    };

    let mut outer_bounds = get_pixel_ibounds(outer, final_aa, ClipBoundsType::Exterior);
    let mut inner_bounds = IRect::make_empty();

    if is_axis_aligned_rect {
        if !final_aa && outer.width() >= 1.0 && outer.height() >= 1.0 {
            outer_bounds = outer.round();
            inner_bounds = outer_bounds;
        } else {
            inner_bounds = get_pixel_ibounds(outer, final_aa, ClipBoundsType::Interior);
        }
    } else if has_rrect_inner {
        let mut inner_i = get_pixel_ibounds(rrect_inner, final_aa, ClipBoundsType::Interior);
        let mut inter = IRect::make_empty();
        if inter.intersect_pair(inner_i, device_bounds) {
            inner_i = inter;
        } else {
            inner_i = IRect::make_empty();
        }
        inner_bounds = inner_i;
    }

    ElementSimplifyBoundsResult {
        is_empty: outer_bounds.is_empty(),
        outer_f: outer,
        outer_bounds,
        inner_bounds,
        final_aa,
    }
}

/// Result of attempting to combine two intersect rect `RawElement`s.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CombineRectResult {
    CannotCombine = 0,
    CombinedEmpty = 1,
    Combined = 2,
}

/// Matches `ClipStack::RawElement::combine` for the rect+rect case.
pub fn combine_rect_elements(
    a_rect: Rect,
    a_aa: bool,
    a_is_identity: bool,
    b_rect: Rect,
    b_aa: bool,
    b_is_identity: bool,
    same_matrix: bool,
) -> (CombineRectResult, Rect, bool) {
    let mut final_aa = a_aa;
    let mut aa_match = a_aa == b_aa;
    if a_is_identity && b_is_identity && !aa_match {
        if is_pixel_aligned(a_rect) {
            final_aa = b_aa;
        } else if !is_pixel_aligned(b_rect) {
            return (CombineRectResult::CannotCombine, a_rect, a_aa);
        }
        aa_match = true;
    }

    if aa_match && same_matrix {
        let mut combined = a_rect;
        if !combined.intersect(b_rect) {
            return (CombineRectResult::CombinedEmpty, Rect::default(), final_aa);
        }
        return (CombineRectResult::Combined, combined, final_aa);
    }

    (CombineRectResult::CannotCombine, a_rect, a_aa)
}

/// Matches `ClipStack::SaveRecord::addElement` stack outer/inner bounds update for all 4 op pairs.
pub fn update_save_record_bounds(
    stack_op: ClipOp,
    stack_outer: IRect,
    stack_inner: IRect,
    elem_op: ClipOp,
    elem_outer: IRect,
    elem_inner: IRect,
) -> (IRect, IRect) {
    match (stack_op, elem_op) {
        (ClipOp::Intersect, ClipOp::Intersect) => {
            let mut new_outer = IRect::make_empty();
            new_outer.intersect_pair(stack_outer, elem_outer);
            let mut new_inner = IRect::make_empty();
            if !new_inner.intersect_pair(stack_inner, elem_inner) {
                new_inner = IRect::make_empty();
            }
            (new_outer, new_inner)
        }
        (ClipOp::Intersect, ClipOp::Difference) => {
            let new_outer = subtract_irect(stack_outer, elem_inner, true);
            let new_inner = subtract_irect(stack_inner, elem_outer, false);
            (new_outer, new_inner)
        }
        (ClipOp::Difference, ClipOp::Intersect) => {
            let new_outer = subtract_irect(elem_outer, stack_inner, true);
            let new_inner = subtract_irect(elem_inner, stack_outer, false);
            (new_outer, new_inner)
        }
        (ClipOp::Difference, ClipOp::Difference) => {
            let mut new_outer = stack_outer;
            new_outer.join(elem_outer);
            let elem_area = (elem_inner.width() as i64) * (elem_inner.height() as i64);
            let stack_area = (stack_inner.width() as i64) * (stack_inner.height() as i64);
            let new_inner = if elem_area > stack_area {
                elem_inner
            } else {
                stack_inner
            };
            (new_outer, new_inner)
        }
    }
}

/// Matches `ClipStack::getConservativeBounds`.
pub fn save_record_conservative_bounds(
    state: ClipState,
    stack_op: ClipOp,
    device_bounds: IRect,
    outer_bounds: IRect,
    inner_bounds: IRect,
) -> IRect {
    match state {
        ClipState::Empty => IRect::make_empty(),
        ClipState::WideOpen => device_bounds,
        _ => {
            if stack_op == ClipOp::Difference {
                subtract_irect(device_bounds, inner_bounds, true)
            } else {
                outer_bounds
            }
        }
    }
}

/// Matches `ClipStack::Mask` 5-word unique key layout.
#[inline]
pub const fn mask_key_words(gen_id: u32, draw_bounds: IRect) -> [u32; 5] {
    [
        gen_id,
        draw_bounds.left as u32,
        draw_bounds.right as u32,
        draw_bounds.top as u32,
        draw_bounds.bottom as u32,
    ]
}

/// Matches `ClipStack::Mask::appliesToDraw`.
#[inline]
pub fn mask_applies_to_draw(
    mask_gen_id: u32,
    mask_bounds: IRect,
    current_gen_id: u32,
    draw_bounds: IRect,
) -> bool {
    mask_gen_id == current_gen_id && irect_contains(mask_bounds, draw_bounds)
}

/// Matches `ClipStack.cpp` `draw_to_sw_mask` clear/alpha/invert policy.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct SwMaskElementPlan {
    pub clear_byte: u8,
    pub alpha_byte: u8,
    pub invert: bool,
}

pub const fn plan_sw_mask_element(op: ClipOp, clear_mask: bool) -> SwMaskElementPlan {
    let clear_byte = match op {
        ClipOp::Intersect => 0x00,
        ClipOp::Difference => 0xFF,
    };
    let (alpha_byte, invert) = match op {
        ClipOp::Intersect => {
            if clear_mask {
                (0xFF, false)
            } else {
                (0x00, true)
            }
        }
        ClipOp::Difference => (0x00, false),
    };
    SwMaskElementPlan {
        clear_byte,
        alpha_byte,
        invert,
    }
}

/// Matches `ClipStack.cpp` `render_stencil_mask` per-element `SkRegion::Op`.
#[inline]
pub const fn plan_stencil_mask_element(op: ClipOp, index: i32) -> RegionOp {
    match op {
        ClipOp::Intersect => {
            if index == 0 {
                RegionOp::Replace
            } else {
                RegionOp::Intersect
            }
        }
        ClipOp::Difference => RegionOp::Difference,
    }
}

/// Matches `ClipStack::apply` decision to use SW mask texture vs stencil buffer.
#[inline]
pub const fn should_use_sw_mask(
    num_samples: i32,
    can_use_dmsaa: bool,
    mask_requires_aa: bool,
    stencil_unavailable: bool,
) -> bool {
    (num_samples <= 1 && !can_use_dmsaa && mask_requires_aa) || stencil_unavailable
}

/// Computed texture-sampling geometry for `ClipStack::GetSWMaskFP`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SwMaskSamplingParams {
    pub translate_x: f32,
    pub translate_y: f32,
    pub subset: Rect,
    pub domain: Rect,
}

pub fn compute_sw_mask_sampling(mask_bounds: IRect, clip_bounds: IRect) -> SwMaskSamplingParams {
    let tx = -(mask_bounds.left as f32);
    let ty = -(mask_bounds.top as f32);
    let subset = Rect {
        left: (clip_bounds.left as f32) + tx,
        top: (clip_bounds.top as f32) + ty,
        right: (clip_bounds.right as f32) + tx,
        bottom: (clip_bounds.bottom as f32) + ty,
    };
    let domain = subset.make_inset(0.5, 0.5);
    SwMaskSamplingParams {
        translate_x: tx,
        translate_y: ty,
        subset,
        domain,
    }
}

/// Identifies each static `GrUserStencilSettings` table entry in `StencilMaskHelper.cpp`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum StencilPassId {
    None = 0,
    UserToClipDiff = 1,
    UserToClipIsect = 2,
    UserToClipUnion = 3,
    UserToClipXorPass0 = 4,
    UserToClipRDiffPass0 = 5,
    UserToClipReplace = 6,
    InvUserToClipUnionPass0 = 7,
    InvUserToClipXorPass0 = 8,
    InvUserToClipRDiffPass0 = 9,
    InvUserToClipReplace = 10,
    ZeroUserBits = 11,
    DirectDiffClip = 12,
    DirectUnionClip = 13,
    DirectXorClip = 14,
    DirectReplaceClip = 15,
}

/// Result of `StencilMaskHelper.cpp` `get_stencil_passes`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct StencilPassPlan {
    pub draw_direct_to_clip: bool,
    pub pass_count: u8,
    pub passes: [StencilPassId; 2],
}

/// Exact port of `StencilMaskHelper.cpp` `get_stencil_passes`.
pub fn get_stencil_passes(
    op: RegionOp,
    no_restriction_stencil_support: bool,
    fill_inverted: bool,
) -> StencilPassPlan {
    if no_restriction_stencil_support && !fill_inverted {
        let direct = match op {
            RegionOp::Difference => StencilPassId::DirectDiffClip,
            RegionOp::Union => StencilPassId::DirectUnionClip,
            RegionOp::Xor => StencilPassId::DirectXorClip,
            RegionOp::Replace => StencilPassId::DirectReplaceClip,
            RegionOp::Intersect | RegionOp::ReverseDifference => StencilPassId::None,
        };
        if direct != StencilPassId::None {
            return StencilPassPlan {
                draw_direct_to_clip: true,
                pass_count: 1,
                passes: [direct, StencilPassId::None],
            };
        }
    }

    let (p0, p1) = if !fill_inverted {
        match op {
            RegionOp::Difference => (StencilPassId::UserToClipDiff, StencilPassId::None),
            RegionOp::Intersect => (StencilPassId::UserToClipIsect, StencilPassId::None),
            RegionOp::Union => (StencilPassId::UserToClipUnion, StencilPassId::None),
            RegionOp::Xor => (StencilPassId::UserToClipXorPass0, StencilPassId::ZeroUserBits),
            RegionOp::ReverseDifference => (
                StencilPassId::UserToClipRDiffPass0,
                StencilPassId::ZeroUserBits,
            ),
            RegionOp::Replace => (StencilPassId::UserToClipReplace, StencilPassId::None),
        }
    } else {
        match op {
            RegionOp::Difference => (StencilPassId::UserToClipIsect, StencilPassId::None),
            RegionOp::Intersect => (StencilPassId::UserToClipDiff, StencilPassId::None),
            RegionOp::Union => (
                StencilPassId::InvUserToClipUnionPass0,
                StencilPassId::ZeroUserBits,
            ),
            RegionOp::Xor => (
                StencilPassId::InvUserToClipXorPass0,
                StencilPassId::ZeroUserBits,
            ),
            RegionOp::ReverseDifference => (
                StencilPassId::InvUserToClipRDiffPass0,
                StencilPassId::ZeroUserBits,
            ),
            RegionOp::Replace => (StencilPassId::InvUserToClipReplace, StencilPassId::None),
        }
    };

    let pass_count = if p1 != StencilPassId::None { 2 } else { 1 };
    StencilPassPlan {
        draw_direct_to_clip: false,
        pass_count,
        passes: [p0, p1],
    }
}

/// Matches `StencilMaskHelper.cpp` `supported_aa`.
#[inline]
pub const fn supported_stencil_aa(num_samples: i32, can_use_dmsaa: bool) -> bool {
    num_samples > 1 || can_use_dmsaa
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clip_geometry_matrix() {
        let a = IRect::make_ltrb(0, 0, 100, 100);
        let b_disjoint = IRect::make_ltrb(100, 0, 200, 100);
        let b_overlap = IRect::make_ltrb(50, 50, 150, 150);

        assert_eq!(
            get_clip_geometry(ClipOp::Intersect, a, ClipOp::Intersect, b_disjoint, false, false),
            ClipGeometry::Empty
        );
        assert_eq!(
            get_clip_geometry(ClipOp::Intersect, a, ClipOp::Intersect, b_overlap, true, false),
            ClipGeometry::BOnly
        );
        assert_eq!(
            get_clip_geometry(ClipOp::Intersect, a, ClipOp::Difference, b_disjoint, false, false),
            ClipGeometry::AOnly
        );
        assert_eq!(
            get_clip_geometry(ClipOp::Intersect, a, ClipOp::Difference, b_overlap, false, true),
            ClipGeometry::Empty
        );
        assert_eq!(
            get_clip_geometry(ClipOp::Difference, a, ClipOp::Difference, b_overlap, true, false),
            ClipGeometry::AOnly
        );
    }

    #[test]
    fn test_fixed_clip() {
        let scissor = IRect::make_ltrb(10, 10, 50, 50);
        let pre_out = fixed_clip_pre_apply(
            true,
            scissor,
            false,
            Rect {
                left: 60.0,
                top: 60.0,
                right: 70.0,
                bottom: 70.0,
            },
            true,
        );
        assert_eq!(pre_out.effect, ClipEffect::ClippedOut);

        let pre_in = fixed_clip_pre_apply(
            true,
            scissor,
            false,
            Rect {
                left: 15.0,
                top: 15.0,
                right: 40.0,
                bottom: 40.0,
            },
            true,
        );
        assert_eq!(pre_in.effect, ClipEffect::Unclipped);

        let pre_part = fixed_clip_pre_apply(
            true,
            scissor,
            false,
            Rect {
                left: 0.0,
                top: 0.0,
                right: 30.0,
                bottom: 30.0,
            },
            true,
        );
        assert_eq!(pre_part.effect, ClipEffect::Clipped);
        assert!(pre_part.is_rrect);

        let app = fixed_clip_apply(true, scissor, true, IRect::make_ltrb(0, 0, 30, 30));
        assert_eq!(app.effect, ClipEffect::Clipped);
        assert!(app.set_scissor);
        assert!(app.add_window_rects);
        assert_eq!(app.new_bounds, IRect::make_ltrb(10, 10, 30, 30));
    }

    #[test]
    fn test_stencil_passes() {
        let p_direct = get_stencil_passes(RegionOp::Difference, true, false);
        assert!(p_direct.draw_direct_to_clip);
        assert_eq!(p_direct.pass_count, 1);
        assert_eq!(p_direct.passes[0], StencilPassId::DirectDiffClip);

        let p_isect = get_stencil_passes(RegionOp::Intersect, true, false);
        assert!(!p_isect.draw_direct_to_clip);
        assert_eq!(p_isect.pass_count, 1);
        assert_eq!(p_isect.passes[0], StencilPassId::UserToClipIsect);

        let p_xor = get_stencil_passes(RegionOp::Xor, false, true);
        assert!(!p_xor.draw_direct_to_clip);
        assert_eq!(p_xor.pass_count, 2);
        assert_eq!(p_xor.passes[0], StencilPassId::InvUserToClipXorPass0);
        assert_eq!(p_xor.passes[1], StencilPassId::ZeroUserBits);
    }

    #[test]
    fn test_save_record_bounds_and_combine() {
        let (o, i) = update_save_record_bounds(
            ClipOp::Intersect,
            IRect::make_ltrb(0, 0, 100, 100),
            IRect::make_ltrb(10, 10, 90, 90),
            ClipOp::Intersect,
            IRect::make_ltrb(20, 20, 120, 120),
            IRect::make_ltrb(25, 25, 115, 115),
        );
        assert_eq!(o, IRect::make_ltrb(20, 20, 100, 100));
        assert_eq!(i, IRect::make_ltrb(25, 25, 90, 90));

        // Pixel-aligned rect A with non-AA combines with fractional AA rect B, taking B's AA
        let (res, combined, aa) = combine_rect_elements(
            Rect {
                left: 0.0,
                top: 0.0,
                right: 100.0,
                bottom: 100.0,
            },
            false,
            true,
            Rect {
                left: 10.5,
                top: 10.5,
                right: 50.5,
                bottom: 50.5,
            },
            true,
            true,
            true,
        );
        assert_eq!(res, CombineRectResult::Combined);
        assert!(aa);
        assert_eq!(combined.left, 10.5);
    }

    #[test]
    fn test_gen_id_monotonic() {
        let a = next_clip_gen_id();
        let b = next_clip_gen_id();
        assert!(a >= 3);
        assert!(b > a);
    }
}
