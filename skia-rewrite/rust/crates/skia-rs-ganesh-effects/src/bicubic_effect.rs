//! Safe Rust port of `src/gpu/ganesh/effects/GrBicubicEffect.cpp`.

use std::fmt::Write;
use skia_rs_shaders::image_shader::cubic_resampler_matrix;

/// Matches `GrBicubicEffect::Direction`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Direction {
    X = 0,
    Y = 1,
    XY = 2,
}

impl Direction {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::X,
            1 => Self::Y,
            _ => Self::XY,
        }
    }
}

/// Matches `GrBicubicEffect::Clamp`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Clamp {
    Unpremul = 0,
    Premul = 1,
}

impl Clamp {
    #[inline]
    pub const fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Premul,
            _ => Self::Unpremul,
        }
    }
}

/// Exact port of `GrBicubicEffect::onAddToKey`.
#[inline]
pub const fn pack_key(direction: Direction, clamp: Clamp) -> u32 {
    (direction as u32) | ((clamp as u32) << 2)
}

/// Exact port of `GrBicubicEffect::MakeSubset` domain expansion.
/// Note: Matches the exact field order in C++ `GrBicubicEffect.cpp` lines 185-190:
/// `{ lowerBound(domain.fLeft), upperBound(domain.fRight), lowerBound(domain.fTop), upperBound(domain.fBottom) }`.
#[inline]
pub fn expand_domain(domain: [f32; 4]) -> [f32; 4] {
    let lower_bound = |x: f32| (x - 1.5).floor() + 0.5;
    let upper_bound = |x: f32| (x + 1.5).floor() - 0.5;
    [
        lower_bound(domain[0]),
        upper_bound(domain[2]),
        lower_bound(domain[1]),
        upper_bound(domain[3]),
    ]
}

/// Computes the 16-float column-major 4x4 cubic resampler matrix for `GrBicubicEffect::Impl::onSetData`.
pub fn resampler_matrix_col_major(b: f32, c: f32) -> [f32; 16] {
    let m = cubic_resampler_matrix(b, c);
    m.mat
}

/// Computes the clamp mode from `SkAlphaType` (`kPremul_SkAlphaType == 2`).
#[inline]
pub const fn clamp_for_alpha_type(alpha_type: i32) -> Clamp {
    if alpha_type == 2 {
        Clamp::Premul
    } else {
        Clamp::Unpremul
    }
}

/// Generates the exact SkSL/GLSL code for `GrBicubicEffect::Impl::emitCode`.
/// `invoke_child` receives the coordinate expression string and returns the child invocation string.
pub fn emit_bicubic_code<F>(
    direction: Direction,
    clamp: Clamp,
    sample_coord: &str,
    coeffs_uni: &str,
    mut invoke_child: F,
) -> String
where
    F: FnMut(&str) -> String,
{
    let mut code = String::with_capacity(1024);

    if direction == Direction::XY {
        let _ = write!(code, "float2 coord = {sample_coord} - float2(0.5);");
        code.push_str("half2 f = half2(fract(coord));");
        code.push_str("coord += 0.5 - f;");
        let _ = write!(
            code,
            "half4 wx = {coeffs_uni} * half4(1.0, f.x, f.x * f.x, f.x * f.x * f.x);"
        );
        let _ = write!(
            code,
            "half4 wy = {coeffs_uni} * half4(1.0, f.y, f.y * f.y, f.y * f.y * f.y);"
        );
        code.push_str("half4 rowColors[4];");
        for y in 0..4i32 {
            for x in 0..4i32 {
                let coord = format!("coord + float2({}, {})", x - 1, y - 1);
                let child_str = invoke_child(&coord);
                let _ = write!(code, "rowColors[{x}] = {child_str};");
            }
            let _ = write!(
                code,
                "half4 s{y} = wx.x * rowColors[0] + wx.y * rowColors[1] + wx.z * rowColors[2] + wx.w * rowColors[3];"
            );
        }
        code.push_str("half4 bicubicColor = wy.x * s0 + wy.y * s1 + wy.z * s2 + wy.w * s3;");
    } else {
        let d = if direction == Direction::X { "x" } else { "y" };
        let _ = write!(code, "float coord = {sample_coord}.{d} - 0.5;");
        code.push_str("half f = half(fract(coord));");
        code.push_str("coord += 0.5 - f;");
        code.push_str("half f2 = f * f;");
        let _ = write!(code, "half4 w = {coeffs_uni} * half4(1.0, f, f2, f2 * f);");
        code.push_str("half4 c[4];");
        for i in 0..4i32 {
            let coord = if direction == Direction::X {
                format!("float2(coord + {}, {sample_coord}.y)", i - 1)
            } else {
                format!("float2({sample_coord}.x, coord + {})", i - 1)
            };
            let child_str = invoke_child(&coord);
            let _ = write!(code, "c[{i}] = {child_str};");
        }
        code.push_str("half4 bicubicColor = c[0] * w.x + c[1] * w.y + c[2] * w.z + c[3] * w.w;");
    }

    match clamp {
        Clamp::Unpremul => {
            code.push_str("bicubicColor = saturate(bicubicColor);");
        }
        Clamp::Premul => {
            code.push_str("bicubicColor.a = saturate(bicubicColor.a);");
            code.push_str(
                "bicubicColor.rgb = max(half3(0.0), min(bicubicColor.rgb, bicubicColor.aaa));",
            );
        }
    }
    code.push_str("return bicubicColor;");
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bicubic_key_and_domain() {
        assert_eq!(pack_key(Direction::X, Clamp::Unpremul), 0);
        assert_eq!(pack_key(Direction::Y, Clamp::Premul), 5);
        assert_eq!(pack_key(Direction::XY, Clamp::Premul), 6);

        let d = expand_domain([2.0, 3.0, 10.0, 12.0]);
        assert_eq!(d, [0.5, 10.5, 1.5, 12.5]);
    }

    #[test]
    fn bicubic_codegen_all_directions() {
        let mut count = 0;
        let xy = emit_bicubic_code(Direction::XY, Clamp::Premul, "p", "uC", |c| {
            count += 1;
            format!("sample({c})")
        });
        assert_eq!(count, 16);
        assert!(xy.contains("bicubicColor.rgb = max(half3(0.0)"));

        let mut cx = 0;
        let x = emit_bicubic_code(Direction::X, Clamp::Unpremul, "p", "uC", |c| {
            cx += 1;
            format!("sample({c})")
        });
        assert_eq!(cx, 4);
        assert!(x.contains("bicubicColor = saturate(bicubicColor);"));
    }
}
