//! C++/Rust FFI bindings for `skia-rs-svg-filters` (`P5.15`: all 17 SVG filter files in
//! `modules/svg/src/SkSVGFe*.cpp`, `SkSVGFilter.cpp`, and `SkSVGFilterContext.cpp`).

use std::slice;

use skia_rs_svg_filters::{
    context::{
        any_is_standard_input, colorspace_conversion, filter_needs_final_linear_to_srgb,
        paint_shader_base, resolve_fe_boundary_lengths, resolve_fe_colorspace,
        resolve_filter_subregion, resolve_input_action, source_alpha_color_matrix,
        subregion_lookup_kind,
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

// ============================================================================
// C-ABI structs
// ============================================================================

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
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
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
pub struct SkiaRsSvgFilterPoint3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl From<Point3> for SkiaRsSvgFilterPoint3 {
    #[inline]
    fn from(p: Point3) -> Self {
        Self {
            x: p.x,
            y: p.y,
            z: p.z,
        }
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
        Self {
            value: l.value,
            unit: l.unit as u8,
        }
    }
}

impl From<SkiaRsSvgFilterLength> for Length {
    #[inline]
    fn from(l: SkiaRsSvgFilterLength) -> Self {
        Self::new(l.value, LengthUnit::from_u8(l.unit))
    }
}

#[inline]
unsafe fn slice_from_raw<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(ptr, len) }
    }
}

#[inline]
unsafe fn f32_slice_from_raw<'a>(ptr: *const f32, len: usize) -> &'a [f32] {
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
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_boundary_lengths(
    has_x: bool,
    x: SkiaRsSvgFilterLength,
    has_y: bool,
    y: SkiaRsSvgFilterLength,
    has_w: bool,
    w: SkiaRsSvgFilterLength,
    has_h: bool,
    h: SkiaRsSvgFilterLength,
    out_x: *mut SkiaRsSvgFilterLength,
    out_y: *mut SkiaRsSvgFilterLength,
    out_w: *mut SkiaRsSvgFilterLength,
    out_h: *mut SkiaRsSvgFilterLength,
) {
    let (rx, ry, rw, rh) = resolve_fe_boundary_lengths(
        if has_x { Some(x.into()) } else { None },
        if has_y { Some(y.into()) } else { None },
        if has_w { Some(w.into()) } else { None },
        if has_h { Some(h.into()) } else { None },
    );
    if !out_x.is_null() {
        unsafe { *out_x = rx.into() };
    }
    if !out_y.is_null() {
        unsafe { *out_y = ry.into() };
    }
    if !out_w.is_null() {
        unsafe { *out_w = rw.into() };
    }
    if !out_h.is_null() {
        unsafe { *out_h = rh.into() };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_any_is_standard_input(
    kinds_ptr: *const u8,
    count: usize,
    previous_result_is_source_graphic: bool,
) -> bool {
    let raw = unsafe { slice_from_raw(kinds_ptr, count) };
    let kinds: Vec<FeInputTypeKind> = raw.iter().map(|&b| FeInputTypeKind::from_u8(b)).collect();
    any_is_standard_input(&kinds, previous_result_is_source_graphic)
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
    let raw_kinds = unsafe { slice_from_raw(kinds_ptr, count) };
    let kinds: Vec<FeInputTypeKind> = raw_kinds
        .iter()
        .map(|&b| FeInputTypeKind::from_u8(b))
        .collect();
    let subregions: Vec<Rect> = if subregions_ptr.is_null() || count == 0 {
        Vec::new()
    } else {
        unsafe { slice::from_raw_parts(subregions_ptr, count) }
            .iter()
            .map(|&r| r.into())
            .collect()
    };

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
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_fe_colorspace(inherited: u8) -> u8 {
    resolve_fe_colorspace(Colorspace::from_u8(inherited)) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_needs_final_linear_to_srgb(final_cs: u8) -> bool {
    filter_needs_final_linear_to_srgb(Colorspace::from_u8(final_cs))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_colorspace_conversion(src: u8, dst: u8) -> u8 {
    colorspace_conversion(Colorspace::from_u8(src), Colorspace::from_u8(dst)) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_subregion_lookup_kind(input_kind: u8) -> u8 {
    subregion_lookup_kind(FeInputTypeKind::from_u8(input_kind)) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_input_action(input_kind: u8) -> u8 {
    resolve_input_action(FeInputTypeKind::from_u8(input_kind)) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_source_alpha_matrix(out_mat: *mut f32) {
    if !out_mat.is_null() {
        let mat = source_alpha_color_matrix();
        unsafe {
            std::ptr::copy_nonoverlapping(mat.as_ptr(), out_mat, 20);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_paint_shader_base(
    has_shader: bool,
    alpha: f32,
) -> u8 {
    paint_shader_base(has_shader, alpha) as u8
}

// ============================================================================
// Filter effect primitive FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_blend_mode_for_fe_blend(mode: u8) -> u8 {
    blend_mode_for_fe_blend(FeBlendMode::from_u8(mode)) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_make_color_matrix(
    matrix_type: u8,
    values_ptr: *const f32,
    count: usize,
    out_mat: *mut f32,
) {
    if !out_mat.is_null() {
        let vals = unsafe { f32_slice_from_raw(values_ptr, count) };
        let mat = make_color_matrix(FeColorMatrixType::from_u8(matrix_type), vals);
        unsafe {
            std::ptr::copy_nonoverlapping(mat.as_ptr(), out_mat, 20);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_make_saturate(s: f32, out_mat: *mut f32) {
    if !out_mat.is_null() {
        let mat = make_saturate(s);
        unsafe {
            std::ptr::copy_nonoverlapping(mat.as_ptr(), out_mat, 20);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_make_hue_rotate(degrees: f32, out_mat: *mut f32) {
    if !out_mat.is_null() {
        let mat = make_hue_rotate(degrees);
        unsafe {
            std::ptr::copy_nonoverlapping(mat.as_ptr(), out_mat, 20);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_make_luminance_to_alpha(out_mat: *mut f32) {
    if !out_mat.is_null() {
        let mat = make_luminance_to_alpha();
        unsafe {
            std::ptr::copy_nonoverlapping(mat.as_ptr(), out_mat, 20);
        }
    }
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
    let vals = unsafe { f32_slice_from_raw(table_values_ptr, table_count) };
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
                unsafe {
                    std::ptr::copy_nonoverlapping(tbl.as_ptr(), out_lut, 256);
                }
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_blend_mode_for_fe_composite(op: u8) -> u8 {
    blend_mode_for_fe_composite(FeCompositeOperator::from_u8(op)) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_is_arithmetic_composite(op: u8) -> bool {
    is_arithmetic_composite(FeCompositeOperator::from_u8(op))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_displacement_scale(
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
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_flood_color(
    has_color: bool,
    has_opacity: bool,
    resolved_color: u32,
    flood_opacity: f32,
) -> u32 {
    resolve_flood_color(has_color, has_opacity, resolved_color, flood_opacity)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_blur_sigma(
    std_dev_x: f32,
    std_dev_y: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (sx, sy) = resolve_blur_sigma(std_dev_x, std_dev_y, obb_scale_x, obb_scale_y);
    if !out_x.is_null() {
        unsafe { *out_x = sx };
    }
    if !out_y.is_null() {
        unsafe { *out_y = sy };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_compute_distant_light_direction(
    azimuth_deg: f32,
    elevation_deg: f32,
) -> SkiaRsSvgFilterPoint3 {
    compute_distant_light_direction(azimuth_deg, elevation_deg).into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_lighting_color(
    has_color: bool,
    resolved_color: u32,
) -> u32 {
    resolve_lighting_color(has_color, resolved_color)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_lighting_xyz(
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
pub unsafe extern "C" fn skia_rs_svg_filters_spot_light_cutoff_angle(
    has_angle: bool,
    angle: f32,
) -> f32 {
    spot_light_cutoff_angle(if has_angle { Some(angle) } else { None })
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_morphology_radius(
    rx: f32,
    ry: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (ox, oy) = resolve_morphology_radius(rx, ry, obb_scale_x, obb_scale_y);
    if !out_x.is_null() {
        unsafe { *out_x = ox };
    }
    if !out_y.is_null() {
        unsafe { *out_y = oy };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_morphology_is_dilate(op: u8) -> bool {
    morphology_is_dilate(FeMorphologyOperator::from_u8(op))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_resolve_offset_delta(
    dx: f32,
    dy: f32,
    obb_scale_x: f32,
    obb_scale_y: f32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let (ox, oy) = resolve_offset_delta(dx, dy, obb_scale_x, obb_scale_y);
    if !out_x.is_null() {
        unsafe { *out_x = ox };
    }
    if !out_y.is_null() {
        unsafe { *out_y = oy };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_turbulence_is_fractal_noise(ty: u8) -> bool {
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
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_blend_mode(
    ptr: *const u8,
    len: usize,
    out_mode: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_fe_blend_mode();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some(m) = res {
        if !out_mode.is_null() {
            unsafe { *out_mode = m as u8 };
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_color_matrix_type(
    ptr: *const u8,
    len: usize,
    out_type: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_fe_color_matrix_type();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some(t) = res {
        if !out_type.is_null() {
            unsafe { *out_type = t as u8 };
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_func_type(
    ptr: *const u8,
    len: usize,
    out_type: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_fe_func_type();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some(t) = res {
        if !out_type.is_null() {
            unsafe { *out_type = t as u8 };
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_composite_operator(
    ptr: *const u8,
    len: usize,
    out_op: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_fe_composite_operator();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some(op) = res {
        if !out_op.is_null() {
            unsafe { *out_op = op as u8 };
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_channel_selector(
    ptr: *const u8,
    len: usize,
    out_ch: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_fe_channel_selector();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some(ch) = res {
        if !out_ch.is_null() {
            unsafe { *out_ch = ch as u8 };
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_morphology_operator(
    ptr: *const u8,
    len: usize,
    out_op: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_fe_morphology_operator();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some(op) = res {
        if !out_op.is_null() {
            unsafe { *out_op = op as u8 };
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_turbulence_type(
    ptr: *const u8,
    len: usize,
    out_type: *mut u8,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_fe_turbulence_type();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some(t) = res {
        if !out_type.is_null() {
            unsafe { *out_type = t as u8 };
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_fe_turbulence_base_frequency(
    ptr: *const u8,
    len: usize,
    out_fx: *mut f32,
    out_fy: *mut f32,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_fe_turbulence_base_frequency();
    if !out_consumed.is_null() {
        unsafe { *out_consumed = p.pos() };
    }
    if let Some((fx, fy)) = res {
        if !out_fx.is_null() {
            unsafe { *out_fx = fx };
        }
        if !out_fy.is_null() {
            unsafe { *out_fy = fy };
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_svg_filters_parse_number_pair(
    ptr: *const u8,
    len: usize,
    out_x: *mut f32,
    out_y: *mut f32,
    out_consumed: *mut usize,
) -> bool {
    let bytes = unsafe { slice_from_raw(ptr, len) };
    let mut p = FilterAttrParser::new(bytes);
    let res = p.parse_number_pair();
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
