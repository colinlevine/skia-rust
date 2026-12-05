//! All 14 SVG filter effect primitive calculations and mappings ported from
//! `SkSVGFeBlend.cpp`, `SkSVGFeColorMatrix.cpp`, `SkSVGFeComponentTransfer.cpp`,
//! `SkSVGFeComposite.cpp`, `SkSVGFeDisplacementMap.cpp`, `SkSVGFeFlood.cpp`,
//! `SkSVGFeGaussianBlur.cpp`, `SkSVGFeImage.cpp`, `SkSVGFeLightSource.cpp`,
//! `SkSVGFeLighting.cpp`, `SkSVGFeMerge.cpp`, `SkSVGFeMorphology.cpp`,
//! `SkSVGFeOffset.cpp`, and `SkSVGFeTurbulence.cpp`.

use crate::types::{
    color_set_a, degrees_to_radians, pin_f32, pin_i32, sk_float_round2int, ColorMatrix,
    FeBlendMode, FeColorMatrixType, FeCompositeOperator, FeFuncType, FeMorphologyOperator,
    FeTurbulenceType, FilterBlendMode, ObjectBoundingBoxUnits, Point3, IDENTITY_COLOR_MATRIX,
    SK_COLOR_BLACK, SK_COLOR_WHITE, SK_FLOAT_SQRT2, SK_LUM_COEFF_B, SK_LUM_COEFF_G, SK_LUM_COEFF_R,
};

// ============================================================================
// FeBlend
// ============================================================================

/// Maps `SkSVGFeBlend::Mode` to `FilterBlendMode`.
/// Matches `GetBlendMode` in `SkSVGFeBlend.cpp`.
#[inline]
pub const fn blend_mode_for_fe_blend(mode: FeBlendMode) -> FilterBlendMode {
    match mode {
        FeBlendMode::Normal => FilterBlendMode::SrcOver,
        FeBlendMode::Multiply => FilterBlendMode::Multiply,
        FeBlendMode::Screen => FilterBlendMode::Screen,
        FeBlendMode::Darken => FilterBlendMode::Darken,
        FeBlendMode::Lighten => FilterBlendMode::Lighten,
    }
}

// ============================================================================
// FeColorMatrix
// ============================================================================

/// Computes the saturation 4x5 color matrix matching `SkColorMatrix::setSaturation`.
pub fn make_saturate(s: f32) -> ColorMatrix {
    const HUE_R: f32 = 0.213;
    const HUE_G: f32 = 0.715;
    const HUE_B: f32 = 0.072;

    let r = HUE_R * (1.0 - s);
    let g = HUE_G * (1.0 - s);
    let b = HUE_B * (1.0 - s);

    [
        r + s,
        g,
        b,
        0.0,
        0.0,
        r,
        g + s,
        b,
        0.0,
        0.0,
        r,
        g,
        b + s,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
    ]
}

/// Computes the hue-rotate 4x5 color matrix matching `SkSVGFeColorMatrix::MakeHueRotate`.
pub fn make_hue_rotate(degrees: f32) -> ColorMatrix {
    let theta = degrees_to_radians(degrees);
    let c = theta.cos();
    let s = theta.sin();

    [
        0.213 + c * 0.787 + s * -0.213,
        0.715 + c * -0.715 + s * -0.715,
        0.072 + c * -0.072 + s * 0.928,
        0.0,
        0.0,
        0.213 + c * -0.213 + s * 0.143,
        0.715 + c * 0.285 + s * 0.140,
        0.072 + c * -0.072 + s * -0.283,
        0.0,
        0.0,
        0.213 + c * -0.213 + s * -0.787,
        0.715 + c * -0.715 + s * 0.715,
        0.072 + c * 0.928 + s * 0.072,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0.0,
    ]
}

/// Computes the luminance-to-alpha 4x5 color matrix matching
/// `SkSVGFeColorMatrix::MakeLuminanceToAlpha`.
#[inline]
pub const fn make_luminance_to_alpha() -> ColorMatrix {
    [
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        SK_LUM_COEFF_R,
        SK_LUM_COEFF_G,
        SK_LUM_COEFF_B,
        0.0,
        0.0,
    ]
}

/// Computes the 4x5 color matrix for `<feColorMatrix>`.
/// Matches `SkSVGFeColorMatrix::makeMatrixForType`.
pub fn make_color_matrix(matrix_type: FeColorMatrixType, values: &[f32]) -> ColorMatrix {
    if values.is_empty() && matrix_type != FeColorMatrixType::LuminanceToAlpha {
        return IDENTITY_COLOR_MATRIX;
    }

    match matrix_type {
        FeColorMatrixType::Matrix => {
            if values.len() < 20 {
                return IDENTITY_COLOR_MATRIX;
            }
            let mut m = [0.0_f32; 20];
            m.copy_from_slice(&values[..20]);
            m
        }
        FeColorMatrixType::Saturate => {
            let s = if !values.is_empty() { values[0] } else { 1.0 };
            make_saturate(s)
        }
        FeColorMatrixType::HueRotate => {
            let deg = if !values.is_empty() { values[0] } else { 0.0 };
            make_hue_rotate(deg)
        }
        FeColorMatrixType::LuminanceToAlpha => make_luminance_to_alpha(),
    }
}

// ============================================================================
// FeComponentTransfer / FeFunc
// ============================================================================

/// Generates the 256-entry component transfer LUT for `SkSVGFeFunc::getTable`.
/// Returns `None` for `Identity` or invalid `tableValues` length (`< 2 || > 255`).
pub fn compute_fe_func_table(
    func_type: FeFuncType,
    slope: f32,
    intercept: f32,
    _amplitude: f32,
    exponent: f32,
    offset: f32,
    table_values: &[f32],
) -> Option<[u8; 256]> {
    match func_type {
        FeFuncType::Identity => None,
        FeFuncType::Linear => {
            let mut tbl = [0u8; 256];
            let intercept255 = intercept * 255.0;
            for (i, slot) in tbl.iter_mut().enumerate() {
                let v = sk_float_round2int(intercept255 + (i as f32) * slope);
                *slot = pin_i32(v, 0, 255) as u8;
            }
            Some(tbl)
        }
        FeFuncType::Gamma => {
            let mut tbl = [0u8; 256];
            // Matches SkSVGFeComponentTransfer.cpp: offset + pow(i * (1/255.f), exponent)
            for (i, slot) in tbl.iter_mut().enumerate() {
                let component = offset + ((i as f32) * (1.0 / 255.0_f32)).powf(exponent);
                let v = sk_float_round2int(component * 255.0);
                *slot = pin_i32(v, 0, 255) as u8;
            }
            Some(tbl)
        }
        FeFuncType::Table => lerp_from_table_values(table_values, |v0, v1, t| v0 + (v1 - v0) * t),
        FeFuncType::Discrete => lerp_from_table_values(table_values, |v0, _v1, _t| v0),
    }
}

fn lerp_from_table_values<F>(vals: &[f32], lerp_func: F) -> Option<[u8; 256]>
where
    F: Fn(f32, f32, f32) -> f32,
{
    if vals.len() < 2 || vals.len() > 255 {
        return None;
    }

    let n = vals.len() - 1;
    let mut tbl = [0u8; 256];

    for k in 0..n {
        let v0 = pin_f32(vals[k], 0.0, 1.0);
        let v1 = pin_f32(vals[k + 1], 0.0, 1.0);

        let c_start = k * 255 / n;
        let c_end = (k + 1) * 255 / n;
        debug_assert!(c_end <= 255);

        let denom = (c_end - c_start) as f32;
        for (ci, slot) in tbl.iter_mut().enumerate().take(c_end).skip(c_start) {
            let lerp_t = (ci - c_start) as f32 / denom;
            let component = lerp_func(v0, v1, lerp_t);
            *slot = sk_float_round2int(component * 255.0) as u8;
        }
    }

    tbl[255] = sk_float_round2int(255.0 * pin_f32(vals[n], 0.0, 1.0)) as u8;
    Some(tbl)
}

// ============================================================================
// FeComposite
// ============================================================================

/// Maps `SkSVGFeCompositeOperator` to `FilterBlendMode`.
/// Matches `SkSVGFeComposite::BlendModeForOperator`.
#[inline]
pub const fn blend_mode_for_fe_composite(op: FeCompositeOperator) -> FilterBlendMode {
    match op {
        FeCompositeOperator::Over => FilterBlendMode::SrcOver,
        FeCompositeOperator::In => FilterBlendMode::SrcIn,
        FeCompositeOperator::Out => FilterBlendMode::SrcOut,
        FeCompositeOperator::Atop => FilterBlendMode::SrcATop,
        FeCompositeOperator::Xor => FilterBlendMode::Xor,
        FeCompositeOperator::Arithmetic => FilterBlendMode::SrcOver,
    }
}

/// Returns `true` if `op` uses the arithmetic image filter instead of blend.
#[inline]
pub const fn is_arithmetic_composite(op: FeCompositeOperator) -> bool {
    matches!(op, FeCompositeOperator::Arithmetic)
}

// ============================================================================
// FeDisplacementMap
// ============================================================================

/// Resolves the `scale` attribute for `<feDisplacementMap>`.
/// Matches `SkSVGFeDisplacementMap::onMakeImageFilter`.
#[inline]
pub fn resolve_displacement_scale(
    scale: f32,
    primitive_units: ObjectBoundingBoxUnits,
    obb_scale_x: f32,
    obb_scale_y: f32,
) -> f32 {
    match primitive_units {
        ObjectBoundingBoxUnits::ObjectBoundingBox => {
            // SkSVGLengthContext({obb_scale_x, obb_scale_y})
            //   .resolve(SkSVGLength(scale, kPercentage), kOther)
            let rsqrt2: f32 = 1.0 / SK_FLOAT_SQRT2;
            let diag = rsqrt2 * (obb_scale_x * obb_scale_x + obb_scale_y * obb_scale_y).sqrt();
            scale * diag / 100.0
        }
        ObjectBoundingBoxUnits::UserSpaceOnUse => scale,
    }
}

// ============================================================================
// FeFlood
// ============================================================================

/// Resolves flood color with opacity for `<feFlood>`.
/// Matches `SkSVGFeFlood::resolveFloodColor`.
#[inline]
pub fn resolve_flood_color(
    has_color: bool,
    has_opacity: bool,
    resolved_color: u32,
    flood_opacity: f32,
) -> u32 {
    if !has_color || !has_opacity {
        return SK_COLOR_BLACK;
    }
    let alpha = sk_float_round2int(flood_opacity * 255.0) as u32;
    color_set_a(resolved_color, alpha)
}

// ============================================================================
// FeGaussianBlur
// ============================================================================

/// Resolves `(sigmaX, sigmaY)` for `<feGaussianBlur>`.
/// Matches `SkSVGFeGaussianBlur::onMakeImageFilter`.
#[inline]
pub fn resolve_blur_sigma(
    std_dev_x: f32,
    std_dev_y: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
) -> (f32, f32) {
    (std_dev_x * obb_scale_x, std_dev_y * obb_scale_y)
}

// ============================================================================
// FeLightSource & FeLighting
// ============================================================================

/// Computes the unit direction vector for `<feDistantLight>`.
/// Matches `SkSVGFeDistantLight::computeDirection`.
pub fn compute_distant_light_direction(azimuth_deg: f32, elevation_deg: f32) -> Point3 {
    let azimuth_rad = degrees_to_radians(azimuth_deg);
    let elevation_rad = degrees_to_radians(elevation_deg);
    let sin_azimuth = azimuth_rad.sin();
    let cos_azimuth = azimuth_rad.cos();
    let sin_elevation = elevation_rad.sin();
    let cos_elevation = elevation_rad.cos();
    Point3::new(
        cos_azimuth * cos_elevation,
        sin_azimuth * cos_elevation,
        sin_elevation,
    )
}

/// Resolves `lighting-color` for `<feDiffuseLighting>` / `<feSpecularLighting>`.
/// Matches `SkSVGFeLighting::resolveLightingColor`.
#[inline]
pub const fn resolve_lighting_color(has_color: bool, resolved_color: u32) -> u32 {
    if !has_color {
        SK_COLOR_WHITE
    } else {
        resolved_color
    }
}

/// Resolves 3D light coordinates `(x, y, z)` in OBB / primitiveUnits space.
/// Matches `SkSVGFeLighting::resolveXYZ`.
pub fn resolve_lighting_xyz(
    x: f32,
    y: f32,
    z: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
    obb_offset_x: f32,
    obb_offset_y: f32,
) -> Point3 {
    let rx = x * obb_scale_x + obb_offset_x;
    let ry = y * obb_scale_y + obb_offset_y;
    // Matches SkSVGLengthContext({obbt.scale.x, obbt.scale.y})
    //   .resolve(SkSVGLength(z * 100.f, kPercentage), kOther)
    let rsqrt2: f32 = 1.0 / SK_FLOAT_SQRT2;
    let diag = rsqrt2 * (obb_scale_x * obb_scale_x + obb_scale_y * obb_scale_y).sqrt();
    let rz = (z * 100.0) * diag / 100.0;
    Point3::new(rx, ry, rz)
}

/// Resolves spot light cutoff cone angle (default 180 degrees).
#[inline]
pub const fn spot_light_cutoff_angle(limiting_cone_angle: Option<f32>) -> f32 {
    match limiting_cone_angle {
        Some(angle) => angle,
        None => 180.0,
    }
}

// ============================================================================
// FeMorphology
// ============================================================================

/// Resolves `(radiusX, radiusY)` for `<feMorphology>`.
/// Matches `SkSVGFeMorphology::onMakeImageFilter`.
#[inline]
pub fn resolve_morphology_radius(
    radius_x: f32,
    radius_y: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
) -> (f32, f32) {
    (radius_x * obb_scale_x, radius_y * obb_scale_y)
}

/// Returns `true` if the morphology operator is `Dilate`, `false` for `Erode`.
#[inline]
pub const fn morphology_is_dilate(op: FeMorphologyOperator) -> bool {
    matches!(op, FeMorphologyOperator::Dilate)
}

// ============================================================================
// FeOffset
// ============================================================================

/// Resolves `(dx, dy)` offset delta for `<feOffset>`.
/// Matches `SkSVGFeOffset::onMakeImageFilter`.
#[inline]
pub fn resolve_offset_delta(dx: f32, dy: f32, obb_scale_x: f32, obb_scale_y: f32) -> (f32, f32) {
    (dx * obb_scale_x, dy * obb_scale_y)
}

// ============================================================================
// FeTurbulence
// ============================================================================

/// Returns `true` for `FractalNoise`, `false` for `Turbulence`.
#[inline]
pub const fn turbulence_is_fractal_noise(ty: FeTurbulenceType) -> bool {
    matches!(ty, FeTurbulenceType::FractalNoise)
}
