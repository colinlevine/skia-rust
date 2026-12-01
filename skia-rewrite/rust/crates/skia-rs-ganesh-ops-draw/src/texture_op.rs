//! Safe Rust port of `src/gpu/ganesh/ops/TextureOp.cpp`.

use crate::ops_base::{can_upgrade_aa_on_merge, combined_quad_count_will_overflow, CombineResult};
use crate::{
    rect_contains_rect, rect_inset, scalar_fraction, scalar_is_int, MAX_NUM_AA_QUADS,
    MAX_NUM_NON_AA_QUADS,
};
use skia_rs_ganesh_geom::quad::{will_use_hairline, AAType, DrawQuad, Quad, QuadType, QUAD_AA_NONE};
use skia_rs_geometry::{Point, Rect};

/// Matches `GrTextureEffect::kLinearInset = skgpu::kLinearInset = 0.5f + 1.f / 512.f`.
pub const INSET_EPSILON: f32 = 1.0_f32 / 512.0_f32;
pub const LINEAR_INSET: f32 = 0.5_f32 + INSET_EPSILON;

/// Matches `kLargeRect` in `TextureOp.cpp`.
pub const LARGE_SUBSET_RECT: Rect = Rect::from_ltrb(-100000.0, -100000.0, 1000000.0, 1000000.0);

/// Matches `GrSamplerState::Filter` values.
pub const FILTER_NEAREST: u32 = 0;
pub const FILTER_LINEAR: u32 = 1;

/// Matches `axis_aligned_quad_size(const GrQuad& quad)` in `TextureOp.cpp`.
#[inline]
pub fn axis_aligned_quad_size(quad: &Quad) -> Point {
    let dw = (quad.x[2] - quad.x[0]).abs() + (quad.y[2] - quad.y[0]).abs();
    let dh = (quad.x[1] - quad.x[0]).abs() + (quad.y[1] - quad.y[0]).abs();
    Point::new(dw, dh)
}

/// Matches `NormalizationParams` in `TextureOp.cpp`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NormalizationParams {
    pub iw: f32,
    pub inv_h: f32,
    pub y_offset: f32,
}

/// Matches `proxy_normalization_params` in `TextureOp.cpp`.
#[inline]
pub fn proxy_normalization_params(
    width: i32,
    height: i32,
    is_rectangle_texture: bool,
    bottom_left_origin: bool,
) -> NormalizationParams {
    let (iw, ih, h) = if is_rectangle_texture {
        (1.0_f32, 1.0_f32, height as f32)
    } else {
        (1.0_f32 / (width as f32), 1.0_f32 / (height as f32), 1.0_f32)
    };
    if bottom_left_origin {
        NormalizationParams { iw, inv_h: -ih, y_offset: h }
    } else {
        NormalizationParams { iw, inv_h: ih, y_offset: 0.0 }
    }
}

/// Matches `normalize_and_inset_subset` in `TextureOp.cpp`.
pub fn normalize_and_inset_subset(
    filter: u32,
    params: NormalizationParams,
    subset_rect: Option<Rect>,
) -> Rect {
    let Some(subset) = subset_rect else {
        return LARGE_SUBSET_RECT;
    };
    let mut ltrb = [subset.left, subset.top, subset.right, subset.bottom];
    let flip_hi = [1.0_f32, 1.0, -1.0, -1.0];

    if filter == FILTER_NEAREST {
        for i in 0..4 {
            ltrb[i] = (ltrb[i] * flip_hi[i]).floor() * flip_hi[i];
        }
    }

    // Inset with pin to rect center
    let offsets = [LINEAR_INSET, LINEAR_INSET, -LINEAR_INSET, -LINEAR_INSET];
    for i in 0..4 {
        ltrb[i] += offsets[i];
    }
    let shuf = [ltrb[2], ltrb[3], ltrb[0], ltrb[1]];
    let mut mid = [0.0_f32; 4];
    for i in 0..4 {
        mid[i] = (shuf[i] + ltrb[i]) * 0.5;
    }
    for i in 0..4 {
        let a = ltrb[i] * flip_hi[i];
        let b = mid[i] * flip_hi[i];
        ltrb[i] = a.min(b) * flip_hi[i];
    }

    // Normalize and offset
    ltrb[0] = ltrb[0] * params.iw;
    ltrb[1] = ltrb[1] * params.inv_h + params.y_offset;
    ltrb[2] = ltrb[2] * params.iw;
    ltrb[3] = ltrb[3] * params.inv_h + params.y_offset;

    if params.inv_h < 0.0 {
        ltrb = [ltrb[0], ltrb[3], ltrb[2], ltrb[1]];
    }

    Rect::from_ltrb(ltrb[0], ltrb[1], ltrb[2], ltrb[3])
}

/// Matches `normalize_src_quad` in `TextureOp.cpp`.
#[inline]
pub fn normalize_src_quad(params: NormalizationParams, src_quad: &mut Quad) {
    for i in 0..4 {
        src_quad.x[i] *= params.iw;
        src_quad.y[i] = src_quad.y[i] * params.inv_h + params.y_offset;
    }
}

/// Matches `safe_to_ignore_subset_rect` in `TextureOp.cpp`.
pub fn safe_to_ignore_subset_rect(
    aa_type: AAType,
    filter: u32,
    quad: &DrawQuad,
    subset_rect: Rect,
) -> bool {
    let local_bounds = quad.local.bounds();

    if aa_type == AAType::None
        && filter == FILTER_NEAREST
        && quad.device.quad_type == QuadType::AxisAligned
        && quad.local.quad_type == QuadType::AxisAligned
        && rect_contains_rect(subset_rect, local_bounds)
    {
        let loc_dx = quad.local.x[2] - quad.local.x[0];
        let loc_dy = quad.local.y[1] - quad.local.y[0];
        if loc_dx != 0.0 && loc_dy != 0.0 {
            let is_1to1 = |dev0: f32, dev_d: f32, loc0: f32, loc_d: f32| -> bool {
                (loc_d == dev_d && scalar_is_int(dev0 - loc0))
                    || (loc_d == -dev_d && scalar_is_int(dev0 + loc0))
            };

            let dev_dx = quad.device.x[2] - quad.device.x[0];
            let dev_dy = quad.device.y[1] - quad.device.y[0];
            if dev_dx != 0.0 && dev_dy != 0.0 {
                if is_1to1(quad.device.x[0], dev_dx, quad.local.x[0], loc_dx)
                    && is_1to1(quad.device.y[0], dev_dy, quad.local.y[0], loc_dy)
                {
                    return true;
                }
            } else {
                let dev_dx_rot = quad.device.x[1] - quad.device.x[0];
                let dev_dy_rot = quad.device.y[2] - quad.device.y[0];
                if dev_dx_rot != 0.0 && dev_dy_rot != 0.0
                    && is_1to1(quad.device.y[0], dev_dy_rot, quad.local.x[0], loc_dx)
                    && is_1to1(quad.device.x[0], dev_dx_rot, quad.local.y[0], loc_dy)
                {
                    return true;
                }
            }
        }
    }

    if aa_type == AAType::None {
        return rect_contains_rect(rect_inset(subset_rect, LINEAR_INSET, LINEAR_INSET), local_bounds);
    }

    if quad.device.quad_type == QuadType::AxisAligned
        && quad.local.quad_type == QuadType::AxisAligned
    {
        let dev_size = axis_aligned_quad_size(&quad.device);
        let loc_size = axis_aligned_quad_size(&quad.local);
        if dev_size.x > 0.0 && dev_size.y > 0.0 {
            let dev_aa_outset = if will_use_hairline(&quad.device, aa_type, quad.edge_flags) {
                1.0
            } else {
                0.5
            };
            let mut scale_x = loc_size.x / dev_size.x;
            let mut scale_y = loc_size.y / dev_size.y;
            if quad.local.x[2] == quad.local.x[0] {
                core::mem::swap(&mut scale_x, &mut scale_y);
            }
            let inset_x = LINEAR_INSET + dev_aa_outset * scale_x;
            let inset_y = LINEAR_INSET + dev_aa_outset * scale_y;
            return rect_contains_rect(rect_inset(subset_rect, inset_x, inset_y), local_bounds);
        }
    }

    false
}

/// Matches `skgpu::ganesh::FilterAndMipmapHaveNoEffect(srcQuad, dstQuad)`.
/// Returns `(must_filter, must_mipmap)` — note the Skia function name is historically inverted
/// relative to its return booleans (`true` means filter/mipmap HAS an effect).
pub fn filter_and_mipmap_have_no_effect(src_quad: &Quad, dst_quad: &Quad) -> (bool, bool) {
    if src_quad.quad_type != QuadType::AxisAligned || dst_quad.quad_type != QuadType::AxisAligned {
        return (true, true);
    }

    if let (Some(src_rect), Some(dst_rect)) = (src_quad.as_rect(), dst_quad.as_rect()) {
        let filter = src_rect.width() != dst_rect.width()
            || src_rect.height() != dst_rect.height()
            || scalar_fraction(src_rect.left) != scalar_fraction(dst_rect.left)
            || scalar_fraction(src_rect.top) != scalar_fraction(dst_rect.top);
        let mm = src_rect.width() > dst_rect.width() || src_rect.height() > dst_rect.height();
        return (filter, mm);
    }

    let src_size = axis_aligned_quad_size(src_quad);
    let dst_size = axis_aligned_quad_size(dst_quad);
    let filter = src_size != dst_size
        || !scalar_is_int(src_quad.x[0])
        || !scalar_is_int(src_quad.y[0])
        || !scalar_is_int(dst_quad.x[0])
        || !scalar_is_int(dst_quad.y[0]);
    let mm = src_size.x > dst_size.x || src_size.y > dst_size.y;
    (filter, mm)
}

/// Input metadata for `TextureOpImpl::onCombineIfPossible` decision.
#[derive(Clone, Copy, Debug)]
pub struct TextureOpCombineParams {
    pub has_desc_a: bool,
    pub has_desc_b: bool,
    pub subset_a: bool,
    pub subset_b: bool,
    pub xform_equal: bool,
    pub aa_a: AAType,
    pub aa_b: AAType,
    pub chained_quads_a: i32,
    pub chained_quads_b: i32,
    pub saturate_a: bool,
    pub saturate_b: bool,
    pub filter_a: u32,
    pub filter_b: u32,
    pub mipmap_a: u32,
    pub mipmap_b: u32,
    pub swizzle_a: u16,
    pub swizzle_b: u16,
    pub proxy_count_a: u16,
    pub proxy_count_b: u16,
    pub same_first_proxy: bool,
    pub proxies_compatible_dynamic: bool,
    pub dynamic_state_array_support: bool,
}

/// Result of `texture_op_decide_combine`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureOpCombineDecision {
    pub result: CombineResult,
    pub upgrade_to_coverage_aa: bool,
}

/// Matches `TextureOpImpl::onCombineIfPossible`.
pub fn texture_op_decide_combine(p: &TextureOpCombineParams) -> TextureOpCombineDecision {
    let cannot = TextureOpCombineDecision {
        result: CombineResult::CannotCombine,
        upgrade_to_coverage_aa: false,
    };

    if p.has_desc_a || p.has_desc_b {
        return cannot;
    }
    if p.subset_a != p.subset_b {
        return cannot;
    }
    if !p.xform_equal {
        return cannot;
    }

    let mut upgrade = false;
    if p.aa_a != p.aa_b {
        if !can_upgrade_aa_on_merge(p.aa_a, p.aa_b) {
            return cannot;
        }
        upgrade = true;
    }

    if combined_quad_count_will_overflow(p.aa_a, upgrade, p.chained_quads_a + p.chained_quads_b) {
        return cannot;
    }

    if p.saturate_a != p.saturate_b
        || p.filter_a != p.filter_b
        || p.mipmap_a != p.mipmap_b
        || p.swizzle_a != p.swizzle_b
    {
        return cannot;
    }

    if p.proxy_count_a > 1 || p.proxy_count_b > 1 || !p.same_first_proxy {
        if p.proxies_compatible_dynamic && p.dynamic_state_array_support && p.aa_a == p.aa_b {
            return TextureOpCombineDecision {
                result: CombineResult::MayChain,
                upgrade_to_coverage_aa: false,
            };
        }
        return cannot;
    }

    TextureOpCombineDecision {
        result: CombineResult::Merged,
        upgrade_to_coverage_aa: upgrade,
    }
}

/// Computes the next clump `(clump_size, clump_aa)` for `TextureOp::AddTextureSetOps`
/// (`BatchSizeLimiter` logic).
pub fn texture_set_next_clump(
    aa_type: AAType,
    view_has_persp: bool,
    pre_view_has_persp: &[bool],
    entry_aa_flags: &[u32],
) -> (usize, AAType) {
    let num_left = pre_view_has_persp.len();
    if aa_type == AAType::None || aa_type == AAType::Msaa {
        let mut conservative = 0i32;
        for (i, &pre_persp) in pre_view_has_persp.iter().enumerate() {
            conservative += if view_has_persp || pre_persp { 2 } else { 1 };
            if conservative > MAX_NUM_NON_AA_QUADS {
                return (i, aa_type);
            }
        }
        return (num_left, aa_type);
    }

    // Coverage AA with potential downgrade to None
    let mut running_aa = AAType::None;
    let mut conservative = 0i32;
    for i in 0..num_left {
        conservative += if view_has_persp || pre_view_has_persp[i] { 2 } else { 1 };
        if entry_aa_flags[i] != QUAD_AA_NONE || running_aa == AAType::Coverage {
            if conservative > MAX_NUM_AA_QUADS {
                return (i, running_aa);
            }
            running_aa = AAType::Coverage;
        } else if running_aa == AAType::None && conservative > MAX_NUM_NON_AA_QUADS {
            return (i, AAType::None);
        }
    }
    (num_left, running_aa)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_filter_and_mipmap_have_no_effect() {
        let q1 = Quad::from_rect(&Rect::from_ltrb(0.0, 0.0, 64.0, 64.0));
        let q2 = Quad::from_rect(&Rect::from_ltrb(10.0, 20.0, 74.0, 84.0));
        assert_eq!(filter_and_mipmap_have_no_effect(&q1, &q2), (false, false));

        // Subpixel offset -> filter needed, no mipmap
        let q3 = Quad::from_rect(&Rect::from_ltrb(10.5, 20.0, 74.5, 84.0));
        assert_eq!(filter_and_mipmap_have_no_effect(&q1, &q3), (true, false));

        // Downscale -> both filter and mipmap needed
        let q4 = Quad::from_rect(&Rect::from_ltrb(0.0, 0.0, 32.0, 32.0));
        assert_eq!(filter_and_mipmap_have_no_effect(&q1, &q4), (true, true));
    }

    #[test]
    fn test_normalize_and_inset_subset_origins() {
        let params_tl = proxy_normalization_params(100, 200, false, false);
        let r = normalize_and_inset_subset(
            FILTER_LINEAR,
            params_tl,
            Some(Rect::from_ltrb(10.0, 20.0, 50.0, 80.0)),
        );
        assert!((r.left - (10.0 + LINEAR_INSET) / 100.0).abs() < 1e-6);
        assert!((r.top - (20.0 + LINEAR_INSET) / 200.0).abs() < 1e-6);
        assert!((r.right - (50.0 - LINEAR_INSET) / 100.0).abs() < 1e-6);
        assert!((r.bottom - (80.0 - LINEAR_INSET) / 200.0).abs() < 1e-6);

        let params_bl = proxy_normalization_params(100, 200, false, true);
        let r_bl = normalize_and_inset_subset(
            FILTER_LINEAR,
            params_bl,
            Some(Rect::from_ltrb(10.0, 20.0, 50.0, 80.0)),
        );
        assert!(r_bl.top < r_bl.bottom);
        assert!((r_bl.top - (1.0 - (80.0 - LINEAR_INSET) / 200.0)).abs() < 1e-6);
        assert!((r_bl.bottom - (1.0 - (20.0 + LINEAR_INSET) / 200.0)).abs() < 1e-6);
    }

    #[test]
    fn test_safe_to_ignore_subset() {
        let dq = DrawQuad {
            device: Quad::from_rect(&Rect::from_ltrb(10.0, 10.0, 20.0, 20.0)),
            local: Quad::from_rect(&Rect::from_ltrb(0.0, 0.0, 10.0, 10.0)),
            edge_flags: QUAD_AA_NONE,
        };
        assert!(safe_to_ignore_subset_rect(
            AAType::None,
            FILTER_NEAREST,
            &dq,
            Rect::from_ltrb(0.0, 0.0, 10.0, 10.0)
        ));
        assert!(!safe_to_ignore_subset_rect(
            AAType::None,
            FILTER_LINEAR,
            &dq,
            Rect::from_ltrb(0.0, 0.0, 10.0, 10.0)
        ));
        assert!(safe_to_ignore_subset_rect(
            AAType::None,
            FILTER_LINEAR,
            &dq,
            Rect::from_ltrb(-1.0, -1.0, 11.0, 11.0)
        ));
    }

    #[test]
    fn test_texture_op_combine_upgrade_and_chain() {
        let base = TextureOpCombineParams {
            has_desc_a: false,
            has_desc_b: false,
            subset_a: false,
            subset_b: false,
            xform_equal: true,
            aa_a: AAType::None,
            aa_b: AAType::Coverage,
            chained_quads_a: 10,
            chained_quads_b: 5,
            saturate_a: false,
            saturate_b: false,
            filter_a: FILTER_LINEAR,
            filter_b: FILTER_LINEAR,
            mipmap_a: 0,
            mipmap_b: 0,
            swizzle_a: 0,
            swizzle_b: 0,
            proxy_count_a: 1,
            proxy_count_b: 1,
            same_first_proxy: true,
            proxies_compatible_dynamic: true,
            dynamic_state_array_support: true,
        };
        let dec = texture_op_decide_combine(&base);
        assert_eq!(dec.result, CombineResult::Merged);
        assert!(dec.upgrade_to_coverage_aa);

        let mut chain_case = base;
        chain_case.aa_b = AAType::None;
        chain_case.same_first_proxy = false;
        let dec2 = texture_op_decide_combine(&chain_case);
        assert_eq!(dec2.result, CombineResult::MayChain);
    }

    #[test]
    fn test_texture_set_clumping() {
        let persp = vec![false; 600];
        let mut flags = vec![QUAD_AA_NONE; 600];
        flags[10] = 0b1111;
        let (size, aa) = texture_set_next_clump(AAType::Coverage, false, &persp, &flags);
        assert_eq!(size, MAX_NUM_AA_QUADS as usize);
        assert_eq!(aa, AAType::Coverage);
    }
}
