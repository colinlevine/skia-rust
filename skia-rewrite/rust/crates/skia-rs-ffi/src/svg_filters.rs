//! C++/Rust FFI bindings for `skia-rs-svg-filters` (`P5.15`: all 17 SVG filter files in
//! `modules/svg/src/SkSVGFe*.cpp`, `SkSVGFilter.cpp`, and `SkSVGFilterContext.cpp`).

use std::slice;

use skia_rs_svg_filters::{
    context::{
        colorspace_conversion, filter_needs_final_linear_to_srgb, paint_shader_base,
        resolve_fe_boundary_lengths, resolve_fe_colorspace, resolve_filter_subregion,
        resolve_input_action, source_alpha_color_matrix, subregion_lookup_kind,
    },
    parser::FilterAttrParser,
    primitives::{
        blend_mode_for_fe_blend, blend_mode_for_fe_composite, compute_distant_light_direction,
        compute_fe_func_table, is_arithmetic_composite, make_color_matrix, make_hue_rotate,
        make_luminance_to_alpha, make_saturate, morphology_is_dilate, resolve_blur_sigma,
        resolve_displacement_scale, resolve_flood_color, resolve_lighting_color,
        resolve_lighting_xyz, resolve_morphology_radius, resolve_offset_delta,
        spot_light_cutoff_angle, turbulence_is_fractal_noise,
    },
    types::{
        Colorspace, FeBlendMode, FeColorMatrixType, FeCompositeOperator, FeFuncType,
        FeInputTypeKind, FeMorphologyOperator, FeTurbulenceType, Length, LengthUnit,
        ObjectBoundingBoxUnits, Point3, Rect,
    },
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgFilterRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl From<Rect> for SkiaRsSvgFilterRect {
    #[inline]
    fn from(r: Rect) -> Self {
        Self { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
    }
}
impl From<SkiaRsSvgFilterRect> for Rect {
    #[inline]
    fn from(r: SkiaRsSvgFilterRect) -> Self {
        Self::from_ltrb(r.left, r.top, r.right, r.bottom)
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgFilterVec2 {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgFilterPoint3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl From<Point3> for SkiaRsSvgFilterPoint3 {
    #[inline]
    fn from(p: Point3) -> Self {
        Self { x: p.x, y: p.y, z: p.z }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgFilterLength {
    pub value: f32,
    pub unit: u8,
}

impl From<Length> for SkiaRsSvgFilterLength {
    #[inline]
    fn from(l: Length) -> Self {
        Self { value: l.value, unit: l.unit as u8 }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgFilterOptLength {
    pub has: bool,
    pub value: f32,
    pub unit: u8,
}

impl SkiaRsSvgFilterOptLength {
    #[inline]
    fn into_opt(self) -> Option<Length> {
        self.has.then(|| Length::new(self.value, LengthUnit::from_u8(self.unit)))
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct SkiaRsSvgFilterBoundaries {
    pub x: SkiaRsSvgFilterLength,
    pub y: SkiaRsSvgFilterLength,
    pub w: SkiaRsSvgFilterLength,
    pub h: SkiaRsSvgFilterLength,
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(ptr, len) }
    }
}

// ============================================================================
// Filter graph / context / subregion / colorspace FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_boundary_lengths(
    x: SkiaRsSvgFilterOptLength,
    y: SkiaRsSvgFilterOptLength,
    w: SkiaRsSvgFilterOptLength,
    h: SkiaRsSvgFilterOptLength,
) -> SkiaRsSvgFilterBoundaries {
    let (rx, ry, rw, rh) =
        resolve_fe_boundary_lengths(x.into_opt(), y.into_opt(), w.into_opt(), h.into_opt());
    SkiaRsSvgFilterBoundaries { x: rx.into(), y: ry.into(), w: rw.into(), h: rh.into() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_subregion(
    filter_effects_region: SkiaRsSvgFilterRect,
    kinds_ptr: *const u8,
    subregions_ptr: *const SkiaRsSvgFilterRect,
    count: usize,
    previous_result_is_source_graphic: bool,
    boundaries: SkiaRsSvgFilterRect,
    has_x: bool,
    has_y: bool,
    has_width: bool,
    has_height: bool,
) -> SkiaRsSvgFilterRect {
    let kinds: Vec<FeInputTypeKind> = unsafe { slice_from_raw(kinds_ptr, count) }
        .iter()
        .map(|&b| FeInputTypeKind::from_u8(b))
        .collect();
    let subregions: Vec<Rect> = unsafe { slice_from_raw(subregions_ptr, count) }
        .iter()
        .map(|&r| r.into())
        .collect();
    resolve_filter_subregion(
        filter_effects_region.into(),
        &kinds,
        &subregions,
        previous_result_is_source_graphic,
        boundaries.into(),
        has_x,
        has_y,
        has_width,
        has_height,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_fe_colorspace(inherited: u8) -> u8 {
    resolve_fe_colorspace(Colorspace::from_u8(inherited)) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_needs_final_linear_to_srgb(final_cs: u8) -> bool {
    filter_needs_final_linear_to_srgb(Colorspace::from_u8(final_cs))
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_colorspace_conversion(src: u8, dst: u8) -> u8 {
    colorspace_conversion(Colorspace::from_u8(src), Colorspace::from_u8(dst)) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_subregion_lookup_kind(input_kind: u8) -> u8 {
    subregion_lookup_kind(FeInputTypeKind::from_u8(input_kind)) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_input_action(input_kind: u8) -> u8 {
    resolve_input_action(FeInputTypeKind::from_u8(input_kind)) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_paint_shader_base(has_shader: bool, alpha: f32) -> u8 {
    paint_shader_base(has_shader, alpha) as u8
}

// ============================================================================
// Filter effect primitive FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_blend_mode_for_fe_blend(mode: u8) -> u8 {
    blend_mode_for_fe_blend(FeBlendMode::from_u8(mode)) as u8
}

/// Builds a 4x5 row-major color matrix:
/// - `kind` 0..=3: `make_color_matrix(FeColorMatrixType, values)`
/// - `kind` 4: `source_alpha_color_matrix()`
/// - `kind` 5: `make_saturate(values[0])`
/// - `kind` 6: `make_hue_rotate(values[0])`
/// - `kind` 7: `make_luminance_to_alpha()`
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_make_color_matrix(
    kind: u8,
    values_ptr: *const f32,
    count: usize,
    out_mat: *mut f32,
) {
    if out_mat.is_null() {
        return;
    }
    let vals = unsafe { slice_from_raw(values_ptr, count) };
    let mat = match kind {
        0..=3 => make_color_matrix(FeColorMatrixType::from_u8(kind), vals),
        4 => source_alpha_color_matrix(),
        5 => make_saturate(vals.first().copied().unwrap_or(1.0)),
        6 => make_hue_rotate(vals.first().copied().unwrap_or(0.0)),
        _ => make_luminance_to_alpha(),
    };
    unsafe { std::ptr::copy_nonoverlapping(mat.as_ptr(), out_mat, 20) };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_compute_fe_func_table(
    func_type: u8,
    slope: f32,
    intercept: f32,
    amplitude: f32,
    exponent: f32,
    offset: f32,
    table_values_ptr: *const f32,
    table_count: usize,
    out_lut: *mut u8,
) -> bool {
    let vals = unsafe { slice_from_raw(table_values_ptr, table_count) };
    match compute_fe_func_table(
        FeFuncType::from_u8(func_type),
        slope,
        intercept,
        amplitude,
        exponent,
        offset,
        vals,
    ) {
        Some(tbl) => {
            if !out_lut.is_null() {
                unsafe { std::ptr::copy_nonoverlapping(tbl.as_ptr(), out_lut, 256) };
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_blend_mode_for_fe_composite(op: u8) -> u8 {
    blend_mode_for_fe_composite(FeCompositeOperator::from_u8(op)) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_is_arithmetic_composite(op: u8) -> bool {
    is_arithmetic_composite(FeCompositeOperator::from_u8(op))
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_displacement_scale(
    scale: f32,
    primitive_units: u8,
    obb_scale_x: f32,
    obb_scale_y: f32,
) -> f32 {
    resolve_displacement_scale(
        scale,
        ObjectBoundingBoxUnits::from_u8(primitive_units),
        obb_scale_x,
        obb_scale_y,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_flood_color(
    has_color: bool,
    has_opacity: bool,
    resolved_color: u32,
    flood_opacity: f32,
) -> u32 {
    resolve_flood_color(has_color, has_opacity, resolved_color, flood_opacity)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_blur_sigma(
    std_dev_x: f32,
    std_dev_y: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
) -> SkiaRsSvgFilterVec2 {
    let (x, y) = resolve_blur_sigma(std_dev_x, std_dev_y, obb_scale_x, obb_scale_y);
    SkiaRsSvgFilterVec2 { x, y }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_compute_distant_light_direction(
    azimuth_deg: f32,
    elevation_deg: f32,
) -> SkiaRsSvgFilterPoint3 {
    compute_distant_light_direction(azimuth_deg, elevation_deg).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_lighting_color(
    has_color: bool,
    resolved_color: u32,
) -> u32 {
    resolve_lighting_color(has_color, resolved_color)
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_lighting_xyz(
    x: f32,
    y: f32,
    z: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
    obb_offset_x: f32,
    obb_offset_y: f32,
) -> SkiaRsSvgFilterPoint3 {
    resolve_lighting_xyz(x, y, z, obb_scale_x, obb_scale_y, obb_offset_x, obb_offset_y).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_spot_light_cutoff_angle(
    has_angle: bool,
    angle: f32,
) -> f32 {
    spot_light_cutoff_angle(has_angle.then_some(angle))
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_morphology_radius(
    rx: f32,
    ry: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
) -> SkiaRsSvgFilterVec2 {
    let (x, y) = resolve_morphology_radius(rx, ry, obb_scale_x, obb_scale_y);
    SkiaRsSvgFilterVec2 { x, y }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_morphology_is_dilate(op: u8) -> bool {
    morphology_is_dilate(FeMorphologyOperator::from_u8(op))
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_resolve_offset_delta(
    dx: f32,
    dy: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
) -> SkiaRsSvgFilterVec2 {
    let (x, y) = resolve_offset_delta(dx, dy, obb_scale_x, obb_scale_y);
    SkiaRsSvgFilterVec2 { x, y }
}

#[no_mangle]
pub extern "C" fn skia_rs_svg_filters_turbulence_is_fractal_noise(ty: u8) -> bool {
    turbulence_is_fractal_noise(FeTurbulenceType::from_u8(ty))
}

// ============================================================================
// Filter attribute parser FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_input_type(
    ptr: *const u8,
    len: usize,
    out_kind: *mut u8,
    out_ref_len: *mut usize,
    out_consumed: *mut usize,
) -> bool {
    let mut p = FilterAttrParser::new(unsafe { slice_from_raw(ptr, len) });
    let res = p.parse_fe_input_type();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some((kind, ref_id)) = res {
        if !out_kind.is_null() {
            unsafe { *out_kind = kind as u8 };
        }
        if !out_ref_len.is_null() {
            unsafe { *out_ref_len = ref_id.map_or(0, |s| s.len()) };
        }
        true
    } else {
        false
    }
}

/// Unified filter enum parser (`kind`: 0=FeBlendMode, 1=FeColorMatrixType, 2=FeFuncType,
/// 3=FeCompositeOperator, 4=ChannelSelector, 5=FeMorphologyOperator, 6=FeTurbulenceType).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_enum(
    kind: u8,
    ptr: *const u8,
    len: usize,
    out_val: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let mut p = FilterAttrParser::new(unsafe { slice_from_raw(ptr, len) });
    let res: Option<u8> = match kind {
        0 => p.parse_fe_blend_mode().map(|v| v as u8),
        1 => p.parse_fe_color_matrix_type().map(|v| v as u8),
        2 => p.parse_fe_func_type().map(|v| v as u8),
        3 => p.parse_fe_composite_operator().map(|v| v as u8),
        4 => p.parse_fe_channel_selector().map(|v| v as u8),
        5 => p.parse_fe_morphology_operator().map(|v| v as u8),
        6 => p.parse_fe_turbulence_type().map(|v| v as u8),
        _ => None,
    };
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some(v) = res {
        if !out_val.is_null() {
            unsafe { *out_val = v };
        }
        true
    } else {
        false
    }
}

/// Unified filter number-pair parser (`is_turbulence_freq = false` -> `parse_number_pair`,
/// `true` -> `parse_fe_turbulence_base_frequency`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_pair(
    is_turbulence_freq: bool,
    ptr: *const u8,
    len: usize,
    out_x: *mut f32,
    out_y: *mut f32,
    out_consumed: *mut usize,
) -> bool {
    let mut p = FilterAttrParser::new(unsafe { slice_from_raw(ptr, len) });
    let res = if is_turbulence_freq {
        p.parse_fe_turbulence_base_frequency()
    } else {
        p.parse_number_pair()
    };
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some((x, y)) = res {
        if !out_x.is_null() {
            unsafe { *out_x = x };
        }
        if !out_y.is_null() {
            unsafe { *out_y = y };
        }
        true
    } else {
        false
    }
}
