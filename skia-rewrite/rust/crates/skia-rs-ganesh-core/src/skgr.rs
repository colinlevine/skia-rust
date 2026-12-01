//! Safe Rust port of `src/gpu/ganesh/SkGr.cpp`.

use crate::color_space_xform::xform_apply;
use crate::types::{GrClampType, GrColorType};
use skia_rs_color::color_space_xform_steps::ColorSpaceXformSteps;

/// Matches `SkBlendMode::kDst` (2).
pub const SK_BLEND_MODE_DST: i32 = 2;
/// Matches `SkBlendMode::kSrcOver` (3).
pub const SK_BLEND_MODE_SRC_OVER: i32 = 3;

/// Exact SkSL shader source embedded in `make_dither_effect` in `src/gpu/ganesh/SkGr.cpp`.
pub const DITHER_EFFECT_SKSL: &str = concat!(
    "uniform half range;",
    "uniform shader inputFP;",
    "uniform shader table;",
    "half4 main(float2 xy) {",
    "half4 color = inputFP.eval(xy);",
    "half value = table.eval(sk_FragCoord.xy).a - 0.5;",
    "return half4(clamp(color.rgb + value * range, 0.0, color.a), color.a);",
    "}"
);

/// Null-terminated SkSL shader source for direct C FFI consumption.
pub const DITHER_EFFECT_SKSL_CSTR: &[u8] = concat!(
    "uniform half range;",
    "uniform shader inputFP;",
    "uniform shader table;",
    "half4 main(float2 xy) {",
    "half4 color = inputFP.eval(xy);",
    "half value = table.eval(sk_FragCoord.xy).a - 0.5;",
    "return half4(clamp(color.rgb + value * range, 0.0, color.a), color.a);",
    "}\0"
)
.as_bytes();

/// Exact 5-word payload for `GrMakeKeyFromImageID`.
#[inline]
pub const fn make_key_from_image_id_words(
    image_id: u32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
) -> [u32; 5] {
    [image_id, left as u32, top as u32, right as u32, bottom as u32]
}

/// Exact port of `adjust_mipmapped` in `SkGr.cpp`.
#[inline]
pub const fn adjust_mipmapped(
    requested_mipped: bool,
    caps_mipmap_support: bool,
    width: i32,
    height: i32,
) -> bool {
    let area = (width as i64) * (height as i64);
    if !caps_mipmap_support || area <= 1 {
        false
    } else {
        requested_mipped
    }
}

/// Exact port of `choose_bmp_texture_colortype` in `SkGr.cpp`.
#[inline]
pub const fn choose_bmp_texture_colortype(
    src_ct: GrColorType,
    default_format_valid: bool,
) -> GrColorType {
    if default_format_valid {
        src_ct
    } else {
        GrColorType::Rgba8888
    }
}

/// Exact port of `SkColor4f::FromColor(SkColor)`.
#[inline]
pub fn sk_color_to_color4f(c: u32) -> [f32; 4] {
    const INV_255: f32 = 1.0 / 255.0;
    let a = ((c >> 24) & 0xFF) as f32 * INV_255;
    let r = ((c >> 16) & 0xFF) as f32 * INV_255;
    let g = ((c >> 8) & 0xFF) as f32 * INV_255;
    let b = (c & 0xFF) as f32 * INV_255;
    [r, g, b, a]
}

/// Exact port of `SkColor4fPrepForDst`.
#[inline]
pub fn color4f_prep_for_dst(
    color: [f32; 4],
    xform_steps: Option<&ColorSpaceXformSteps>,
) -> [f32; 4] {
    match xform_steps {
        Some(steps) => xform_apply(steps, color),
        None => color,
    }
}

/// Exact port of `SkColorToPMColor4f`.
#[inline]
pub fn sk_color_to_pm_color4f(
    c: u32,
    xform_steps: Option<&ColorSpaceXformSteps>,
) -> [f32; 4] {
    let color = color4f_prep_for_dst(sk_color_to_color4f(c), xform_steps);
    let a = color[3];
    [color[0] * a, color[1] * a, color[2] * a, a]
}

/// Exact port of `blender_requires_shader` in `SkGr.cpp`.
/// Pass `as_blend_mode = None` for custom blenders, or `Some(mode_int)` for blend mode blenders.
#[inline]
pub const fn blender_requires_shader(as_blend_mode: Option<i32>) -> bool {
    match as_blend_mode {
        None => true,
        Some(m) => m != SK_BLEND_MODE_DST,
    }
}

/// Exact port of `SkTPin(c, 0.f, 1.f)` clamping for manual clamp color types in `skpaint_to_grpaint_impl`.
#[inline]
pub fn clamp_pm_color4f(c: [f32; 4]) -> [f32; 4] {
    let pin = |v: f32| {
        if v < 0.0 {
            0.0
        } else if v > 1.0 {
            1.0
        } else {
            v
        }
    };
    [pin(c[0]), pin(c[1]), pin(c[2]), pin(c[3])]
}

/// Returns whether manual output clamping is required for `dst_ct`.
#[inline]
pub const fn needs_manual_clamp(dst_ct: GrColorType) -> bool {
    matches!(dst_ct.clamp_type(), GrClampType::Manual)
}

/// Returns whether dither effect should be built (skip if range == 0, no inputFP, or caps avoids dithering).
#[inline]
pub fn should_apply_dither_effect(has_input_fp: bool, range: f32, avoid_dithering: bool) -> bool {
    has_input_fp && range != 0.0 && !avoid_dithering
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skgr_helpers() {
        assert_eq!(
            make_key_from_image_id_words(9, -1, 2, 10, 20),
            [9, (-1i32) as u32, 2, 10, 20]
        );
        assert!(!adjust_mipmapped(true, false, 64, 64));
        assert!(!adjust_mipmapped(true, true, 1, 1));
        assert!(adjust_mipmapped(true, true, 2, 1));
        assert_eq!(
            choose_bmp_texture_colortype(GrColorType::Alpha8, true),
            GrColorType::Alpha8
        );
        assert_eq!(
            choose_bmp_texture_colortype(GrColorType::Alpha8, false),
            GrColorType::Rgba8888
        );
        assert!(blender_requires_shader(None));
        assert!(!blender_requires_shader(Some(SK_BLEND_MODE_DST)));
        assert!(blender_requires_shader(Some(SK_BLEND_MODE_SRC_OVER)));
        assert!(needs_manual_clamp(GrColorType::RgbaF16Clamped));
        assert!(!needs_manual_clamp(GrColorType::Rgba8888));
        assert_eq!(clamp_pm_color4f([-0.5, 0.25, 1.5, 1.0]), [0.0, 0.25, 1.0, 1.0]);

        let pm = sk_color_to_pm_color4f(0x80FF0000, None);
        assert!((pm[3] - 128.0 / 255.0).abs() < 1e-6);
        assert!((pm[0] - pm[3]).abs() < 1e-6);
        assert_eq!(pm[1], 0.0);
    }
}
