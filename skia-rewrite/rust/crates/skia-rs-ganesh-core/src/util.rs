//! Safe Rust port of `src/gpu/ganesh/GrUtil.cpp` and `src/gpu/ganesh/GrBackendUtils.cpp`.

use crate::types::TextureCompressionType;
use skia_rs_geometry::{Matrix, Vector};

/// Matches `GrIntelGpuFamily` in `src/gpu/ganesh/GrUtil.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrIntelGpuFamily {
    Unknown = 0,
    SandyBridge = 1,
    IvyBridge = 2,
    ValleyView = 3,
    Haswell = 4,
    CherryView = 5,
    Broadwell = 6,
    ApolloLake = 7,
    SkyLake = 8,
    GeminiLake = 9,
    KabyLake = 10,
    CoffeeLake = 11,
    IceLake = 12,
}

/// Exact port of `GrGetIntelGpuFamily` in `src/gpu/ganesh/GrUtil.cpp`.
pub const fn get_intel_gpu_family(device_id: u32) -> GrIntelGpuFamily {
    let masked_id = device_id & 0xFF00;
    match masked_id {
        0x0100 => match device_id & 0xFFF0 {
            0x0100 | 0x0110 | 0x0120 => GrIntelGpuFamily::SandyBridge,
            0x0150 => {
                if device_id == 0x0155 || device_id == 0x0157 {
                    GrIntelGpuFamily::ValleyView
                } else if device_id == 0x0152 || device_id == 0x015A {
                    GrIntelGpuFamily::IvyBridge
                } else {
                    GrIntelGpuFamily::Unknown
                }
            }
            0x0160 => GrIntelGpuFamily::IvyBridge,
            _ => GrIntelGpuFamily::Unknown,
        },
        0x0F00 => GrIntelGpuFamily::ValleyView,
        0x0400 | 0x0A00 | 0x0D00 => GrIntelGpuFamily::Haswell,
        0x2200 => GrIntelGpuFamily::CherryView,
        0x1600 => GrIntelGpuFamily::Broadwell,
        0x5A00 => GrIntelGpuFamily::ApolloLake,
        0x1900 => GrIntelGpuFamily::SkyLake,
        0x3100 => GrIntelGpuFamily::GeminiLake,
        0x5900 => GrIntelGpuFamily::KabyLake,
        0x3E00 => GrIntelGpuFamily::CoffeeLake,
        0x8A00 => GrIntelGpuFamily::IceLake,
        _ => GrIntelGpuFamily::Unknown,
    }
}

/// Matches `SkStrokeRec::Style`.
pub const STROKE_STYLE_HAIRLINE: i32 = 0;
pub const STROKE_STYLE_FILL: i32 = 1;
pub const STROKE_STYLE_STROKE: i32 = 2;
pub const STROKE_STYLE_STROKE_AND_FILL: i32 = 3;

#[inline]
fn fast_len(v: Vector) -> f32 {
    let mut x = v.x.abs();
    let mut y = v.y.abs();
    if x < y {
        core::mem::swap(&mut x, &mut y);
    }
    x + (y / 2.0_f32)
}

#[inline]
fn float_midpoint(a: f32, b: f32) -> f32 {
    0.5_f32 * (a + b)
}

/// Exact port of `skcpu::DrawTreatAAStrokeAsHairline`.
pub fn draw_treat_aa_stroke_as_hairline(stroke_width: f32, matrix: &Matrix) -> Option<f32> {
    if !(stroke_width > 0.0) || matrix.has_perspective() {
        return None;
    }
    let src = [
        Vector { x: stroke_width, y: 0.0 },
        Vector { x: 0.0, y: stroke_width },
    ];
    let mut dst = [Vector::default(); 2];
    matrix.map_vectors(&mut dst, &src);
    let len0 = fast_len(dst[0]);
    let len1 = fast_len(dst[1]);
    if len0 <= 1.0_f32 && len1 <= 1.0_f32 {
        Some(float_midpoint(len0, len1))
    } else {
        None
    }
}

/// Exact port of `GrIsStrokeHairlineOrEquivalent` in `src/gpu/ganesh/GrUtil.cpp`.
/// Returns `Some(coverage)` if stroke can be treated as a hairline, `None` otherwise.
pub fn is_stroke_hairline_or_equivalent(
    has_path_effect: bool,
    stroke_style: i32,
    stroke_width: f32,
    matrix: &Matrix,
) -> Option<f32> {
    if has_path_effect {
        return None;
    }
    if stroke_style == STROKE_STYLE_HAIRLINE {
        return Some(1.0_f32);
    }
    if stroke_style == STROKE_STYLE_STROKE {
        draw_treat_aa_stroke_as_hairline(stroke_width, matrix)
    } else {
        None
    }
}

/// Exact port of `GrBackendFormatBytesPerPixel` in `src/gpu/ganesh/GrBackendUtils.cpp`.
pub const fn backend_format_bytes_per_pixel(
    compression: TextureCompressionType,
    bytes_per_block: usize,
) -> usize {
    if !matches!(compression, TextureCompressionType::None) {
        0
    } else {
        bytes_per_block
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intel_gpu_families() {
        assert_eq!(get_intel_gpu_family(0x0102), GrIntelGpuFamily::SandyBridge);
        assert_eq!(get_intel_gpu_family(0x0155), GrIntelGpuFamily::ValleyView);
        assert_eq!(get_intel_gpu_family(0x0152), GrIntelGpuFamily::IvyBridge);
        assert_eq!(get_intel_gpu_family(0x0151), GrIntelGpuFamily::Unknown);
        assert_eq!(get_intel_gpu_family(0x0166), GrIntelGpuFamily::IvyBridge);
        assert_eq!(get_intel_gpu_family(0x0412), GrIntelGpuFamily::Haswell);
        assert_eq!(get_intel_gpu_family(0x1912), GrIntelGpuFamily::SkyLake);
        assert_eq!(get_intel_gpu_family(0x5916), GrIntelGpuFamily::KabyLake);
        assert_eq!(get_intel_gpu_family(0x3E92), GrIntelGpuFamily::CoffeeLake);
        assert_eq!(get_intel_gpu_family(0x8A52), GrIntelGpuFamily::IceLake);
        assert_eq!(get_intel_gpu_family(0xFFFF), GrIntelGpuFamily::Unknown);
    }

    #[test]
    fn hairline_equivalent_rules() {
        let id = Matrix::identity();
        assert_eq!(
            is_stroke_hairline_or_equivalent(true, STROKE_STYLE_HAIRLINE, 0.0, &id),
            None
        );
        assert_eq!(
            is_stroke_hairline_or_equivalent(false, STROKE_STYLE_HAIRLINE, 0.0, &id),
            Some(1.0)
        );
        assert_eq!(
            is_stroke_hairline_or_equivalent(false, STROKE_STYLE_STROKE, 0.5, &id),
            Some(0.5)
        );
        assert_eq!(
            is_stroke_hairline_or_equivalent(false, STROKE_STYLE_STROKE, 2.0, &id),
            None
        );
        assert_eq!(
            is_stroke_hairline_or_equivalent(false, STROKE_STYLE_FILL, 0.5, &id),
            None
        );
    }

    #[test]
    fn backend_format_bpp_rules() {
        assert_eq!(
            backend_format_bytes_per_pixel(TextureCompressionType::None, 4),
            4
        );
        assert_eq!(
            backend_format_bytes_per_pixel(TextureCompressionType::Etc2Rgb8Unorm, 8),
            0
        );
    }
}
