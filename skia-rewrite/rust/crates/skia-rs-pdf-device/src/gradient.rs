//! Safe Rust port of `src/pdf/SkPDFGradientShader.cpp`.

use skia_rs_pdf_core::utils;

use crate::shader::{TILE_MODE_CLAMP, TILE_MODE_DECAL, TILE_MODE_MIRROR, TILE_MODE_REPEAT};

/// Matches `SkShaderBase::GradientType` (`SK_ALL_GRADIENTS` order: Conical, Linear, Radial, Sweep).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum GradientType {
    None = 0,
    Conical = 1,
    Linear = 2,
    Radial = 3,
    Sweep = 4,
}

impl GradientType {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Conical,
            2 => Self::Linear,
            3 => Self::Radial,
            4 => Self::Sweep,
            _ => Self::None,
        }
    }
}

/// PDF ShadingType values (PDF32000 8.7.4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ShadingType {
    Function = 1,
    Axial = 2,
    Radial = 3,
}

/// Gradient description mirroring `SkShaderBase::GradientInfo`.
#[derive(Debug, Clone)]
pub struct GradientInfo<'a> {
    pub colors: &'a [[f32; 4]],
    pub offsets: &'a [f32],
    pub points: [[f32; 2]; 2],
    pub radii: [f32; 2],
    pub tile_mode: i32,
    pub premul_interp: bool,
}

#[inline]
fn append_color_component_f(value: f32, out: &mut Vec<u8>) {
    let (buf, len) = utils::color_to_decimal_f(value);
    out.extend_from_slice(&buf[..len]);
}

/// Exact port of `SkPoint::Length(dx, dy)`.
#[inline]
pub fn point_length(dx: f32, dy: f32) -> f32 {
    let mag2 = dx * dx + dy * dy;
    if mag2.is_finite() {
        mag2.sqrt()
    } else {
        let xx = dx as f64;
        let yy = dy as f64;
        (xx * xx + yy * yy).sqrt() as f32
    }
}

/// Exact port of `unit_to_points_matrix` in `SkPDFGradientShader.cpp`.
/// Returns 3x3 row-major matrix `[scaleX, skewX, transX, skewY, scaleY, transY, 0, 0, 1]`.
pub fn unit_to_points_matrix(pts: [[f32; 2]; 2]) -> [f32; 9] {
    let mut vx = pts[1][0] - pts[0][0];
    let mut vy = pts[1][1] - pts[0][1];
    let mag = point_length(vx, vy);
    let inv = if mag != 0.0 { 1.0 / mag } else { 0.0 };

    vx *= inv;
    vy *= inv;

    // setSinCos(vy, vx) -> [vx, -vy, 0; vy, vx, 0; 0, 0, 1]
    // preScale(mag, mag) -> [vx*mag, -vy*mag, 0; vy*mag, vx*mag, 0; 0, 0, 1]
    // postTranslate(pts[0][0], pts[0][1]) -> tx = pts[0][0], ty = pts[0][1]
    [
        vx * mag,
        -vy * mag,
        pts[0][0],
        vy * mag,
        vx * mag,
        pts[0][1],
        0.0,
        0.0,
        1.0,
    ]
}

/// Exact port of `FixUpRadius` in `SkPDFGradientShader.cpp`.
/// Adjusts touching circles slightly to match raster rendering.
pub fn fix_up_radius(p1: [f32; 2], r1: &mut f32, p2: [f32; 2], r2: &mut f32) {
    let distance = point_length(p1[0] - p2[0], p1[1] - p2[1]);
    let subtract_radii = (*r1 - *r2).abs();
    if (distance - subtract_radii).abs() < 0.002f32 {
        if *r1 > *r2 {
            *r1 += 0.002f32;
        } else {
            *r2 += 0.002f32;
        }
    }
}

/// Exact port of `split_perspective` in `SkPDFGradientShader.cpp`.
/// Finds `affine` and `perspective_inverse` such that `in_mat = affine * persp`.
/// Returns `None` if `p2` is nearly zero (`<= 1.0 / 4096.0`).
pub fn split_perspective(in_mat: &[f32; 9]) -> Option<([f32; 9], [f32; 9])> {
    const SK_SCALAR_NEARLY_ZERO: f32 = 1.0 / 4096.0;
    let p2 = in_mat[8];
    if p2.abs() <= SK_SCALAR_NEARLY_ZERO {
        return None;
    }
    let sx = in_mat[0];
    let kx = in_mat[1];
    let tx = in_mat[2];
    let ky = in_mat[3];
    let sy = in_mat[4];
    let ty = in_mat[5];
    let p0 = in_mat[6];
    let p1 = in_mat[7];

    let persp_inv = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, -p0 / p2, -p1 / p2, 1.0 / p2];
    let affine = [
        sx - p0 * tx / p2,
        kx - p1 * tx / p2,
        tx / p2,
        ky - p0 * ty / p2,
        sy - p1 * ty / p2,
        ty / p2,
        0.0,
        0.0,
        1.0,
    ];
    Some((affine, persp_inv))
}

/// Decides whether to use PDF Type 2/3 stitch functions vs Type 1 PostScript function shading.
#[inline]
pub fn should_use_stitch_functions(
    grad_type: GradientType,
    tile_mode: i32,
    has_perspective: bool,
    premul_interp: bool,
) -> bool {
    matches!(
        grad_type,
        GradientType::Linear | GradientType::Radial | GradientType::Conical
    ) && (tile_mode == TILE_MODE_CLAMP || tile_mode == TILE_MODE_DECAL)
        && !has_perspective
        && !premul_interp
}

/// Exact port of `interpolate_color_code` in `SkPDFGradientShader.cpp`.
pub fn interpolate_color_code(
    range: f32,
    num_components: usize,
    prev_color: [f32; 4],
    cur_color: [f32; 4],
    out: &mut Vec<u8>,
) {
    debug_assert!(range != 0.0);
    debug_assert!(num_components == 3 || num_components == 4);

    let mut multiplier = [0.0f32; 4];
    for i in 0..num_components {
        multiplier[i] = (cur_color[i] - prev_color[i]) / range;
    }

    let mut dup_input = [false; 4];
    dup_input[num_components - 1] = false;
    for i in (0..num_components - 1).rev() {
        dup_input[i] = dup_input[i + 1] || multiplier[i + 1] != 0.0;
    }

    if !dup_input[0] && multiplier[0] == 0.0 {
        out.extend_from_slice(b"pop ");
    }

    for i in 0..num_components {
        if dup_input[i] && multiplier[i] != 0.0 {
            out.extend_from_slice(b"dup ");
        }

        if multiplier[i] == 0.0 {
            append_color_component_f(prev_color[i], out);
            out.push(b' ');
        } else {
            if multiplier[i] != 1.0 {
                utils::append_scalar(multiplier[i], out);
                out.extend_from_slice(b" mul ");
            }
            if prev_color[i] != 0.0 {
                append_color_component_f(prev_color[i], out);
                out.extend_from_slice(b" add ");
            }
        }

        if dup_input[i] {
            out.extend_from_slice(b"exch ");
        }
    }
}

/// Exact port of `unpremul` in `SkPDFGradientShader.cpp`.
pub fn emit_unpremul(out: &mut Vec<u8>) {
    out.extend_from_slice(
        b"dup abs 0.00001 lt{ pop pop pop pop 0 0 0 }{ dup 3 1 roll div 4 1 roll dup 3 1 roll div 4 1 roll div 3 1 roll} ifelse\n",
    );
}

/// Exact port of `write_gradient_ranges` in `SkPDFGradientShader.cpp`.
fn write_gradient_ranges(
    info: &GradientInfo<'_>,
    range_ends: &[usize],
    num_components: usize,
    top: bool,
    first: bool,
    out: &mut Vec<u8>,
) {
    debug_assert!(!range_ends.is_empty());

    let range_end_index = range_ends[range_ends.len() - 1];
    let range_end = info.offsets[range_end_index];

    if top {
        debug_assert!(first);
        out.extend_from_slice(b"dup dup 0 gt exch ");
        utils::append_scalar(range_end, out);
        out.extend_from_slice(b" le and {\n");
    } else if first {
        out.extend_from_slice(b"dup ");
        utils::append_scalar(range_end, out);
        out.extend_from_slice(b" le {\n");
    } else {
        out.extend_from_slice(b"{\n");
    }

    if range_ends.len() == 1 {
        let range_begin_index = range_end_index - 1;
        let range_begin = info.offsets[range_begin_index];
        utils::append_scalar(range_begin, out);
        out.extend_from_slice(b" sub ");
        interpolate_color_code(
            range_end - range_begin,
            num_components,
            info.colors[range_begin_index],
            info.colors[range_end_index],
            out,
        );
        out.push(b'\n');
    } else {
        let lo_count = range_ends.len() / 2;
        write_gradient_ranges(
            info,
            &range_ends[..lo_count],
            num_components,
            false,
            true,
            out,
        );
        write_gradient_ranges(
            info,
            &range_ends[lo_count..],
            num_components,
            false,
            false,
            out,
        );
    }

    if top {
        out.extend_from_slice(b"0} if\n");
    } else if first {
        out.push(b'}');
    } else {
        out.extend_from_slice(b"} ifelse\n");
    }
}

/// Exact port of `gradient_function_code` in `SkPDFGradientShader.cpp`.
pub fn gradient_function_code(info: &GradientInfo<'_>, out: &mut Vec<u8>) {
    let premul = info.premul_interp;
    let num_components = if premul { 4 } else { 3 };
    let color_count = info.colors.len();

    out.extend_from_slice(b"dup 0 le {pop ");
    append_color_component_f(info.colors[0][0], out);
    out.push(b' ');
    append_color_component_f(info.colors[0][1], out);
    out.push(b' ');
    append_color_component_f(info.colors[0][2], out);
    if num_components == 4 {
        out.push(b' ');
        append_color_component_f(info.colors[0][3], out);
    }
    out.extend_from_slice(b" 0} if\n");

    let mut range_ends = Vec::with_capacity(color_count);
    let eq_ignoring_alpha = |a: [f32; 4], b: [f32; 4]| -> bool {
        if premul {
            a == b
        } else {
            a[0] == b[0] && a[1] == b[1] && a[2] == b[2]
        }
    };
    for i in 1..color_count {
        let constant_color_both_sides = eq_ignoring_alpha(info.colors[i - 1], info.colors[i])
            && i != color_count - 1
            && eq_ignoring_alpha(info.colors[i], info.colors[i + 1]);
        let degenerate_range = info.offsets[i - 1] == info.offsets[i];
        if !degenerate_range && !constant_color_both_sides {
            range_ends.push(i);
        }
    }

    if !range_ends.is_empty() {
        write_gradient_ranges(info, &range_ends, num_components, true, true, out);
    }

    out.extend_from_slice(b"0 gt {");
    let last = info.colors[color_count - 1];
    append_color_component_f(last[0], out);
    out.push(b' ');
    append_color_component_f(last[1], out);
    out.push(b' ');
    append_color_component_f(last[2], out);
    if num_components == 4 {
        out.push(b' ');
        append_color_component_f(last[3], out);
    }
    out.extend_from_slice(b"} if\n");

    if premul {
        emit_unpremul(out);
    }
}

/// Exact port of stop normalization in `gradientStitchCode` (`SkPDFGradientShader.cpp`).
pub fn normalize_stitch_stops(
    in_colors: &[[f32; 4]],
    in_offsets: &[f32],
) -> (Vec<[f32; 4]>, Vec<f32>) {
    let mut color_count = in_colors.len();
    let mut colors = in_colors.to_vec();
    let mut offsets = in_offsets.to_vec();

    let mut i = 1usize;
    while i + 1 < color_count {
        if offsets[i - 1] > offsets[i] {
            offsets[i] = offsets[i - 1];
        }
        if offsets[i - 1] == offsets[i] && offsets[i] == offsets[i + 1] {
            color_count -= 1;
            colors.remove(i);
            offsets.remove(i);
        } else {
            i += 1;
        }
    }
    // Find coincident points and slightly move them over.
    let mut j = 1usize;
    while j + 1 < color_count {
        if offsets[j - 1] == offsets[j] {
            offsets[j] += 0.00001f32;
        }
        j += 1;
    }
    // Check if last 2 stops coincide (matches C++ loop exit value `i == colorCount - 1`).
    if color_count >= 2 && offsets[j - 1] == offsets[j] {
        offsets[j - 1] -= 0.00001f32;
    }
    (colors, offsets)
}

/// Exact port of `tileModeCode` in `SkPDFGradientShader.cpp`.
pub fn tile_mode_code(mode: i32, out: &mut Vec<u8>) {
    if mode == TILE_MODE_REPEAT {
        out.extend_from_slice(b"dup truncate sub\n");
        out.extend_from_slice(b"dup 0 le {1 add} if\n");
    } else if mode == TILE_MODE_MIRROR {
        out.extend_from_slice(
            b"abs dup truncate dup cvi 2 mod 0 gt 3 1 roll sub exch {1 exch sub} if\n",
        );
    }
}

/// Exact port of `apply_perspective_to_coordinates` in `SkPDFGradientShader.cpp`.
pub fn apply_perspective_to_coordinates(persp_inv: &[f32; 9], out: &mut Vec<u8>) {
    let p0 = persp_inv[6];
    let p1 = persp_inv[7];
    let p2 = persp_inv[8];
    if p0 == 0.0 && p1 == 0.0 && p2 == 1.0 {
        return;
    }
    out.extend_from_slice(b" dup ");
    utils::append_scalar(p1, out);
    out.extend_from_slice(b" mul  2 index ");
    utils::append_scalar(p0, out);
    out.extend_from_slice(b" mul ");
    utils::append_scalar(p2, out);
    out.extend_from_slice(
        b" add add 3 1 roll 2 index div 3 1 roll exch div exch\n",
    );
}

/// Exact port of `linearCode` in `SkPDFGradientShader.cpp`.
pub fn linear_code(info: &GradientInfo<'_>, persp_inv: &[f32; 9], out: &mut Vec<u8>) {
    out.push(b'{');
    apply_perspective_to_coordinates(persp_inv, out);
    out.extend_from_slice(b"pop\n");
    tile_mode_code(info.tile_mode, out);
    gradient_function_code(info, out);
    out.push(b'}');
}

/// Exact port of `radialCode` in `SkPDFGradientShader.cpp`.
pub fn radial_code(info: &GradientInfo<'_>, persp_inv: &[f32; 9], out: &mut Vec<u8>) {
    out.push(b'{');
    apply_perspective_to_coordinates(persp_inv, out);
    out.extend_from_slice(b"dup mul exch dup mul add sqrt\n");
    tile_mode_code(info.tile_mode, out);
    gradient_function_code(info, out);
    out.push(b'}');
}

/// Exact port of `twoPointConicalCode` in `SkPDFGradientShader.cpp`.
pub fn two_point_conical_code(info: &GradientInfo<'_>, persp_inv: &[f32; 9], out: &mut Vec<u8>) {
    let dx = info.points[1][0] - info.points[0][0];
    let dy = info.points[1][1] - info.points[0][1];
    let r0 = info.radii[0];
    let dr = info.radii[1] - info.radii[0];
    let a = dx * dx + dy * dy - dr * dr;

    out.push(b'{');
    apply_perspective_to_coordinates(persp_inv, out);
    out.extend_from_slice(b"2 copy ");

    utils::append_scalar(dy, out);
    out.extend_from_slice(b" mul exch ");
    utils::append_scalar(dx, out);
    out.extend_from_slice(b" mul add ");
    utils::append_scalar(r0 * dr, out);
    out.extend_from_slice(b" add -2 mul dup dup mul\n");

    out.extend_from_slice(b"4 2 roll dup mul exch dup mul add ");
    utils::append_scalar(r0 * r0, out);
    out.extend_from_slice(b" sub dup 4 1 roll\n");

    if a == 0.0 {
        out.extend_from_slice(b"pop pop div neg dup ");
        utils::append_scalar(dr, out);
        out.extend_from_slice(b" mul ");
        utils::append_scalar(r0, out);
        out.extend_from_slice(b" add\n");
        out.extend_from_slice(b"0 lt {pop false} {true} ifelse\n");
    } else {
        utils::append_scalar(a * 4.0, out);
        out.extend_from_slice(b" mul sub dup\n");
        out.extend_from_slice(b"0 ge {\n");
        out.extend_from_slice(b"sqrt exch dup 0 lt {exch -1 mul} if");
        out.extend_from_slice(b" add -0.5 mul dup\n");
        utils::append_scalar(a, out);
        out.extend_from_slice(b" div\n");
        out.extend_from_slice(b"3 1 roll div\n");
        out.extend_from_slice(b"2 copy gt {exch} if\n");
        out.extend_from_slice(b"dup ");
        utils::append_scalar(dr, out);
        out.extend_from_slice(b" mul ");
        utils::append_scalar(r0, out);
        out.extend_from_slice(b" add\n");
        out.extend_from_slice(b" 0 gt {exch pop true}\n");
        out.extend_from_slice(b"{pop dup\n");
        utils::append_scalar(dr, out);
        out.extend_from_slice(b" mul ");
        utils::append_scalar(r0, out);
        out.extend_from_slice(b" add\n");
        out.extend_from_slice(b"0 le {pop false} {true} ifelse\n");
        out.extend_from_slice(b"} ifelse\n");
        out.extend_from_slice(b"} {pop pop pop false} ifelse\n");
    }

    out.push(b'{');
    tile_mode_code(info.tile_mode, out);
    gradient_function_code(info, out);
    out.extend_from_slice(b"} {0 0 0} ifelse }");
}

/// Exact port of `sweepCode` in `SkPDFGradientShader.cpp`.
pub fn sweep_code(info: &GradientInfo<'_>, out: &mut Vec<u8>) {
    out.extend_from_slice(b"{exch atan 360 div\n");
    let bias = info.points[1][1];
    if bias != 0.0f32 {
        utils::append_scalar(bias, out);
        out.extend_from_slice(b" add\n");
    }
    let scale = info.points[1][0];
    if scale != 1.0f32 {
        utils::append_scalar(scale, out);
        out.extend_from_slice(b" mul\n");
    }
    tile_mode_code(info.tile_mode, out);
    gradient_function_code(info, out);
    out.push(b'}');
}

/// Emits the complete PostScript Type 4 function stream for a gradient.
pub fn emit_ps_gradient_code(
    grad_type: GradientType,
    info: &GradientInfo<'_>,
    persp_inv: &[f32; 9],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(512);
    match grad_type {
        GradientType::Linear => linear_code(info, persp_inv, &mut out),
        GradientType::Radial => radial_code(info, persp_inv, &mut out),
        GradientType::Conical => two_point_conical_code(info, persp_inv, &mut out),
        GradientType::Sweep => sweep_code(info, &mut out),
        GradientType::None => {}
    }
    out
}

/// Exact port of `create_pattern_fill_content` in `SkPDFGradientShader.cpp`.
pub fn create_pattern_fill_content(
    gs_index: i32,
    pattern_index: i32,
    bounds: [f32; 4],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    if gs_index >= 0 {
        utils::apply_graphic_state(gs_index, &mut out);
    }
    utils::apply_pattern(pattern_index, &mut out);
    utils::append_rectangle(bounds[0], bounds[1], bounds[2], bounds[3], &mut out);
    // SkPaint::kFill_Style (0), SkPathFillType::kEvenOdd (1)
    utils::paint_path(0, 1, &mut out);
    out
}

/// Returns whether any color stop has `alpha != 1.0` (`!color.isOpaque()`).
pub fn colors_have_alpha(colors: &[[f32; 4]]) -> bool {
    colors.iter().any(|c| c[3] != 1.0)
}

/// Premultiplies `colors` in-place matching `make_key` in `SkPDFGradientShader.cpp`.
/// Returns `true` if any stop had `alpha != 1.0` (so `premul_interp` stays true).
pub fn premul_colors_in_place(colors: &mut [[f32; 4]]) -> bool {
    let mut changed = false;
    for c in colors.iter_mut() {
        let a = c[3];
        if a != 1.0 {
            changed = true;
        }
        c[0] *= a;
        c[1] *= a;
        c[2] *= a;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_linear_ps_code_repeat_two_stops() {
        let colors = [[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0]];
        let offsets = [0.0, 1.0];
        let info = GradientInfo {
            colors: &colors,
            offsets: &offsets,
            points: [[0.0, 0.0], [100.0, 0.0]],
            radii: [0.0, 0.0],
            tile_mode: TILE_MODE_REPEAT,
            premul_interp: false,
        };
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let code = String::from_utf8(emit_ps_gradient_code(GradientType::Linear, &info, &id)).unwrap();
        assert_eq!(
            code,
            "{pop\n\
dup truncate sub\n\
dup 0 le {1 add} if\n\
dup 0 le {pop 0 0 0 0} if\n\
dup dup 0 gt exch 1 le and {\n\
0 sub dup exch dup exch \n\
0} if\n\
0 gt {1 1 1} if\n\
}"
        );
    }

    #[test]
    fn test_premul_linear_ps_code_emits_unpremul() {
        let colors = [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 0.0]];
        let offsets = [0.0, 1.0];
        let info = GradientInfo {
            colors: &colors,
            offsets: &offsets,
            points: [[0.0, 0.0], [1.0, 0.0]],
            radii: [0.0, 0.0],
            tile_mode: TILE_MODE_CLAMP,
            premul_interp: true,
        };
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let code = String::from_utf8(emit_ps_gradient_code(GradientType::Linear, &info, &id)).unwrap();
        assert!(code.contains("dup abs 0.00001 lt{ pop pop pop pop 0 0 0 }"));
        assert!(code.contains("dup 0 le {pop 1 0 0 1 0} if\n"));
        assert!(code.contains("0 gt {0 0 0 0} if\n"));
    }

    #[test]
    fn test_normalize_stitch_stops_coincident_and_unsorted() {
        let colors = [
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 1.0, 0.0, 1.0],
            [1.0, 1.0, 1.0, 1.0],
        ];
        // Three coincident stops at 0.5 -> middle one removed, remaining split by 0.00001
        let offsets = [0.0, 0.5, 0.5, 0.5, 1.0];
        let (out_c, out_o) = normalize_stitch_stops(&colors, &offsets);
        assert_eq!(out_c.len(), 4);
        assert_eq!(out_o.len(), 4);
        assert_eq!(out_o[0], 0.0);
        assert_eq!(out_o[1], 0.5);
        assert!((out_o[2] - 0.50001).abs() < 1e-7);
        assert_eq!(out_o[3], 1.0);
    }

    #[test]
    fn test_normalize_stitch_stops_last_two_coincide() {
        let colors = [
            [1.0, 0.0, 0.0, 1.0],
            [0.0, 1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
        ];
        let offsets = [0.0, 1.0, 1.0];
        let (_, out_o) = normalize_stitch_stops(&colors, &offsets);
        assert!((out_o[1] - 0.99999).abs() < 1e-7);
        assert_eq!(out_o[2], 1.0);
    }

    #[test]
    fn test_radial_sweep_conical_mirror_ps_code() {
        let colors = [[1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]];
        let offsets = [0.0, 1.0];
        let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

        let radial_info = GradientInfo {
            colors: &colors,
            offsets: &offsets,
            points: [[0.0, 0.0], [10.0, 0.0]],
            radii: [10.0, 0.0],
            tile_mode: TILE_MODE_MIRROR,
            premul_interp: false,
        };
        let radial = String::from_utf8(emit_ps_gradient_code(GradientType::Radial, &radial_info, &id)).unwrap();
        assert!(radial.starts_with("{dup mul exch dup mul add sqrt\nabs dup truncate dup cvi 2 mod 0 gt"));

        let sweep_info = GradientInfo {
            colors: &colors,
            offsets: &offsets,
            points: [[0.0, 0.0], [2.0, 0.25]],
            radii: [0.0, 0.0],
            tile_mode: TILE_MODE_CLAMP,
            premul_interp: false,
        };
        let sweep = String::from_utf8(emit_ps_gradient_code(GradientType::Sweep, &sweep_info, &id)).unwrap();
        assert!(sweep.starts_with("{exch atan 360 div\n.25 add\n2 mul\n"));

        // Conical with a == 0 (dx=0, dy=0, r0=0, r1=0 -> a=0)
        let conical_linear = GradientInfo {
            colors: &colors,
            offsets: &offsets,
            points: [[0.0, 0.0], [5.0, 0.0]],
            radii: [0.0, 5.0],
            tile_mode: TILE_MODE_CLAMP,
            premul_interp: false,
        };
        let conical = String::from_utf8(emit_ps_gradient_code(GradientType::Conical, &conical_linear, &id)).unwrap();
        assert!(conical.contains("pop pop div neg dup "));
        assert!(conical.ends_with("} {0 0 0} ifelse }"));
    }

    #[test]
    fn test_split_perspective_and_fix_up_radius() {
        let m = [2.0, 0.0, 10.0, 0.0, 2.0, 20.0, 0.01, 0.02, 2.0];
        let (affine, pinv) = split_perspective(&m).unwrap();
        assert_eq!(affine[6], 0.0);
        assert_eq!(affine[7], 0.0);
        assert_eq!(affine[8], 1.0);
        assert!((pinv[8] - 0.5).abs() < 1e-6);

        let mut r1 = 10.0f32;
        let mut r2 = 20.0f32;
        fix_up_radius([0.0, 0.0], &mut r1, [10.0, 0.0], &mut r2);
        assert!((r2 - 20.002).abs() < 1e-6);
    }

    #[test]
    fn test_pattern_fill_content() {
        let bytes = create_pattern_fill_content(5, 9, [0.0, 0.0, 100.0, 200.0]);
        assert_eq!(
            String::from_utf8(bytes).unwrap(),
            "/G5 gs\n/Pattern CS/Pattern cs/P9 SCN/P9 scn\n0 0 100 200 re\nf*\n"
        );
    }
}
