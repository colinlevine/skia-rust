//! Safe Rust port of `src/gpu/ganesh/glsl/GrGLSLBlend.cpp`.

use skia_rs_gpu_shared::blend::{get_reduced_blend_mode_info, BlendMode};

use crate::types::SkSLType;

/// Exact port of `GrGLSLBlend::BlendKey(SkBlendMode)`.
///
/// Must stay in sync with `skia_rs_gpu_shared::blend::get_reduced_blend_mode_info`.
#[inline]
pub const fn blend_key(mode: BlendMode) -> i32 {
    match mode {
        BlendMode::SrcOver
        | BlendMode::DstOver
        | BlendMode::SrcIn
        | BlendMode::DstIn
        | BlendMode::SrcOut
        | BlendMode::DstOut
        | BlendMode::SrcATop
        | BlendMode::DstATop
        | BlendMode::Xor => -1, // blend_porter_duff

        BlendMode::Hue | BlendMode::Saturation | BlendMode::Luminosity | BlendMode::Color => -2, // blend_hslc

        BlendMode::Overlay | BlendMode::HardLight => -3, // blend_overlay

        BlendMode::Darken | BlendMode::Lighten => -4, // blend_darken

        _ => mode as i32,
    }
}

/// Returns the `SkSLType` (`Half`..`Half4`) required for the blend uniform if `mode` uses
/// reduced-mode uniform data, or `None` if `mode` uses a dedicated SkSL function directly.
#[inline]
pub fn blend_uniform_type(mode: BlendMode) -> Option<SkSLType> {
    let info = get_reduced_blend_mode_info(mode);
    let n = info.uniform_data.len();
    if n == 0 {
        None
    } else {
        debug_assert!((1..=4).contains(&n));
        SkSLType::from_u8((SkSLType::Half as u8) + (n as u8) - 1)
    }
}

/// Returns the reduced-mode uniform float values for `mode` (0..=4 floats).
#[inline]
pub fn blend_uniform_data(mode: BlendMode) -> &'static [f32] {
    get_reduced_blend_mode_info(mode).uniform_data
}

/// Returns the SkSL blend function name for `mode` (from `GetReducedBlendModeInfo`).
#[inline]
pub fn blend_reduced_function_name(mode: BlendMode) -> &'static str {
    let cstr = get_reduced_blend_mode_info(mode).function_cstr;
    core::str::from_utf8(&cstr[..cstr.len() - 1]).unwrap_or("")
}

/// Formats `GrGLSLBlend::BlendExpression(...)` given an optional uniform variable name
/// (which MUST be `Some(...)` iff `blend_uniform_type(mode).is_some()`).
pub fn blend_expression(
    mode: BlendMode,
    src_color: &str,
    dst_color: &str,
    blend_uniform_name: Option<&str>,
) -> String {
    let func = blend_reduced_function_name(mode);
    match blend_uniform_name {
        None => format!("{func}({src_color}, {dst_color})"),
        Some(uni) => format!("{func}({uni}, {src_color}, {dst_color})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blend_keys_and_uniforms() {
        assert_eq!(blend_key(BlendMode::SrcOver), -1);
        assert_eq!(blend_key(BlendMode::Xor), -1);
        assert_eq!(blend_key(BlendMode::Hue), -2);
        assert_eq!(blend_key(BlendMode::Color), -2);
        assert_eq!(blend_key(BlendMode::Overlay), -3);
        assert_eq!(blend_key(BlendMode::HardLight), -3);
        assert_eq!(blend_key(BlendMode::Darken), -4);
        assert_eq!(blend_key(BlendMode::Lighten), -4);
        assert_eq!(blend_key(BlendMode::Clear), BlendMode::Clear as i32);
        assert_eq!(blend_key(BlendMode::Multiply), BlendMode::Multiply as i32);

        assert_eq!(blend_uniform_type(BlendMode::SrcOver), Some(SkSLType::Half4));
        assert_eq!(blend_uniform_type(BlendMode::Hue), Some(SkSLType::Half2));
        assert_eq!(blend_uniform_type(BlendMode::Overlay), Some(SkSLType::Half));
        assert_eq!(blend_uniform_type(BlendMode::Darken), Some(SkSLType::Half));
        assert_eq!(blend_uniform_type(BlendMode::Multiply), None);
        assert_eq!(blend_uniform_type(BlendMode::Clear), None);

        assert_eq!(
            blend_expression(BlendMode::Multiply, "src", "dst", None),
            "blend_multiply(src, dst)"
        );
        assert_eq!(
            blend_expression(BlendMode::SrcOver, "src", "dst", Some("uBlend_S0")),
            "blend_porter_duff(uBlend_S0, src, dst)"
        );
    }

    #[test]
    fn blend_uniform_data_lengths_match_types() {
        for i in 0..=BlendMode::LAST_MODE {
            let mode = BlendMode::from_i32(i).unwrap();
            let data = blend_uniform_data(mode);
            let ty = blend_uniform_type(mode);
            match data.len() {
                0 => assert_eq!(ty, None),
                1 => assert_eq!(ty, Some(SkSLType::Half)),
                2 => assert_eq!(ty, Some(SkSLType::Half2)),
                3 => assert_eq!(ty, Some(SkSLType::Half3)),
                4 => assert_eq!(ty, Some(SkSLType::Half4)),
                _ => panic!("unexpected uniform length"),
            }
        }
    }
}
