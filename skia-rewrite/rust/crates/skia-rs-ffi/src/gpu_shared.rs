//! C++/Rust FFI exports for Phase 4A Module P4.1 (`skia-rs-gpu-shared`).
//!
//! Thin `extern "C"` wrappers delegating all logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_gpu_shared`.

use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;

use skia_rs_color::color::Color4f;
use skia_rs_geometry::{IRect, ISize, Matrix, Point, Rect, Vector};
use skia_rs_gpu_shared::backing_fit;
use skia_rs_gpu_shared::blend::{self, BlendCoeff, BlendEquation, BlendMode};
use skia_rs_gpu_shared::blend_formula;
use skia_rs_gpu_shared::blur_utils;
use skia_rs_gpu_shared::data_utils::{self, TextureCompressionType};
use skia_rs_gpu_shared::dither_utils;
use skia_rs_gpu_shared::fixed_count_buffer_utils;
use skia_rs_gpu_shared::global_resource_stats;
use skia_rs_gpu_shared::gradient_bitmap;
use skia_rs_gpu_shared::mutable_texture_state::{BackendApi, MutableTextureStateMeta};
use skia_rs_gpu_shared::rectanizer_pow2::{self, Pow2Row, RectanizerPow2, MAX_EXPONENT};
use skia_rs_gpu_shared::rectanizer_skyline::{
    self, RectanizerSkyline, SkylineAddResult, SkylineSegment,
};
use skia_rs_gpu_shared::resource_key;
use skia_rs_gpu_shared::shader_error_handler;
use skia_rs_gpu_shared::sksl_to_backend;
use skia_rs_gpu_shared::swizzle::{Swizzle, SwizzlePipelineAction};
use skia_rs_gpu_shared::tessellation::{self, ChoppedPath};
use skia_rs_gpu_shared::tiled_texture_utils::{self, PlannedTile};

// ============================================================================
// 1. Blend (`src/gpu/Blend.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_blend_func_name(mode: i32) -> *const c_char {
    match BlendMode::from_i32(mode) {
        Some(m) => blend::blend_func_name_cstr(m).as_ptr() as *const c_char,
        None => ptr::null(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_porter_duff_blend_constants(
    mode: i32,
    out_len: *mut usize,
) -> *const f32 {
    let slice = match BlendMode::from_i32(mode) {
        Some(m) => blend::get_porter_duff_blend_constants(m),
        None => &[],
    };
    if !out_len.is_null() {
        *out_len = slice.len();
    }
    if slice.is_empty() {
        ptr::null()
    } else {
        slice.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_reduced_blend_mode_info(
    mode: i32,
    out_func: *mut *const c_char,
    out_data: *mut *const f32,
    out_len: *mut usize,
) {
    if let Some(m) = BlendMode::from_i32(mode) {
        let info = blend::get_reduced_blend_mode_info(m);
        if !out_func.is_null() {
            *out_func = info.function_cstr.as_ptr() as *const c_char;
        }
        if !out_len.is_null() {
            *out_len = info.uniform_data.len();
        }
        if !out_data.is_null() {
            *out_data = if info.uniform_data.is_empty() {
                ptr::null()
            } else {
                info.uniform_data.as_ptr()
            };
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_blend_info_dump(
    writes_color: bool,
    equation: u8,
    src_blend: u8,
    dst_blend: u8,
    const_rgba: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let eq = BlendEquation::from_u8(equation).unwrap_or(BlendEquation::Illegal);
    let src = BlendCoeff::from_u8(src_blend).unwrap_or(BlendCoeff::Illegal);
    let dst = BlendCoeff::from_u8(dst_blend).unwrap_or(BlendCoeff::Illegal);
    let s = blend::dump_blend_info(writes_color, eq, src, dst, const_rgba);
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

// ============================================================================
// 2. BlendFormula (`src/gpu/BlendFormula.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBlendFormula {
    pub primary_output: u8,
    pub secondary_output: u8,
    pub equation: u8,
    pub src_coeff: u8,
    pub dst_coeff: u8,
    pub props: u8,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_get_blend_formula(
    is_opaque: bool,
    has_coverage: bool,
    xfermode: i32,
    out: *mut FfiBlendFormula,
) -> bool {
    let Some(mode) = BlendMode::from_i32(xfermode) else {
        return false;
    };
    if (xfermode as i32) > BlendMode::LAST_COEFF_MODE {
        return false;
    }
    let f = blend_formula::get_blend_formula(is_opaque, has_coverage, mode);
    if !out.is_null() {
        *out = FfiBlendFormula {
            primary_output: f.primary_output as u8,
            secondary_output: f.secondary_output as u8,
            equation: f.equation as u8,
            src_coeff: f.src_coeff as u8,
            dst_coeff: f.dst_coeff as u8,
            props: f.props,
        };
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_get_lcd_blend_formula(
    xfermode: i32,
    out: *mut FfiBlendFormula,
) -> bool {
    let Some(mode) = BlendMode::from_i32(xfermode) else {
        return false;
    };
    if (xfermode as i32) > BlendMode::LAST_COEFF_MODE {
        return false;
    }
    let f = blend_formula::get_lcd_blend_formula(mode);
    if !out.is_null() {
        *out = FfiBlendFormula {
            primary_output: f.primary_output as u8,
            secondary_output: f.secondary_output as u8,
            equation: f.equation as u8,
            src_coeff: f.src_coeff as u8,
            dst_coeff: f.dst_coeff as u8,
            props: f.props,
        };
    }
    true
}

// ============================================================================
// 3. BlurUtils (`src/gpu/BlurUtils.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compute_integral_table_width(six_sigma: f32) -> i32 {
    blur_utils::compute_integral_table_width(six_sigma)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_integral_table(dst: *mut u8, width: usize) {
    if dst.is_null() || width == 0 {
        return;
    }
    let slice = slice::from_raw_parts_mut(dst, width);
    blur_utils::fill_integral_table(slice);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_can_alloc_circle_profile(
    sigma: f32,
    profile_width: i32,
) -> bool {
    blur_utils::can_alloc_circle_profile(sigma, profile_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_circle_profile(
    sigma: f32,
    radius: f32,
    dst: *mut u8,
    profile_width: usize,
) -> bool {
    if dst.is_null() || profile_width == 0 {
        return false;
    }
    let slice = slice::from_raw_parts_mut(dst, profile_width);
    blur_utils::fill_circle_profile(sigma, radius, slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_half_plane_profile(dst: *mut u8, profile_width: usize) {
    if dst.is_null() || profile_width == 0 {
        return;
    }
    let slice = slice::from_raw_parts_mut(dst, profile_width);
    blur_utils::fill_half_plane_profile(slice);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_rrect_blur_mask(
    rrect_rect: Rect,
    radii: Vector,
    dimensions: ISize,
    sigma: f32,
    dst: *mut u8,
    row_bytes: usize,
) -> bool {
    if dst.is_null() || dimensions.width <= 0 || dimensions.height <= 0 {
        return false;
    }
    let total_bytes = row_bytes.saturating_mul(dimensions.height as usize);
    let slice = slice::from_raw_parts_mut(dst, total_bytes);
    blur_utils::fill_rrect_blur_mask(rrect_rect, radii, dimensions, sigma, slice, row_bytes)
}

// ============================================================================
// 4. DataUtils (`src/gpu/DataUtils.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_num_compressed_blocks(
    compression: i32,
    base_dimensions: ISize,
) -> usize {
    let ct = TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None);
    data_utils::num_compressed_blocks(ct, base_dimensions)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compressed_row_bytes(compression: i32, width: i32) -> usize {
    let ct = TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None);
    data_utils::compressed_row_bytes(ct, width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compressed_dimensions(
    compression: i32,
    base_dimensions: ISize,
) -> ISize {
    let ct = TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None);
    data_utils::compressed_dimensions(ct, base_dimensions)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compressed_dimensions_in_blocks(
    compression: i32,
    base_dimensions: ISize,
) -> ISize {
    let ct = TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None);
    data_utils::compressed_dimensions_in_blocks(ct, base_dimensions)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_in_compressed_data(
    compression: i32,
    dimensions: ISize,
    mipmapped: bool,
    dst: *mut u8,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) {
    if dst.is_null() {
        return;
    }
    let Some(ct) = TextureCompressionType::from_i32(compression) else {
        return;
    };
    let total = data_utils::total_compressed_data_size(ct, dimensions, mipmapped);
    if total == 0 {
        return;
    }
    let slice = slice::from_raw_parts_mut(dst, total);
    data_utils::fill_in_compressed_data(ct, dimensions, mipmapped, slice, Color4f::new(r, g, b, a));
}

// ============================================================================
// 5. DitherUtils (`src/gpu/DitherUtils.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_dither_range_for_config(dst_color_type: i32) -> f32 {
    dither_utils::dither_range_for_config(dst_color_type)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_dither_lut_ptr() -> *const u8 {
    dither_utils::DITHER_LUT.as_ptr()
}

// ============================================================================
// 6. GlobalResourceStats (`src/gpu/GlobalResourceStats.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiResourceStatsSnapshot {
    pub has_been_used: bool,
    pub total: usize,
    pub purgeable: usize,
    pub budgeted: usize,
    pub unbudgeted: usize,
    pub backend_tex: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_new_resource(
    is_protected: bool,
    size: usize,
    budgeted: bool,
) {
    global_resource_stats::singleton(is_protected).record_new_resource(size, budgeted);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_purge_resource(
    is_protected: bool,
    size: usize,
) {
    global_resource_stats::singleton(is_protected).record_purge_resource(size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_budget_change(
    is_protected: bool,
    size: usize,
    new_budget: bool,
) {
    global_resource_stats::singleton(is_protected).record_resource_budget_change(size, new_budget);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_updated_size(
    is_protected: bool,
    new_size: usize,
    old_size: usize,
    budgeted: bool,
) {
    global_resource_stats::singleton(is_protected)
        .record_resource_updated_size(new_size, old_size, budgeted);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_purgeable(is_protected: bool, size: usize) {
    global_resource_stats::singleton(is_protected).record_resource_purgeable(size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_nonpurgeable(is_protected: bool, size: usize) {
    global_resource_stats::singleton(is_protected).record_resource_nonpurgeable(size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_create_backend_texture(
    is_protected: bool,
    size: usize,
) {
    global_resource_stats::singleton(is_protected).record_create_backend_texture(size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_delete_backend_texture(
    is_protected: bool,
    size: usize,
) {
    global_resource_stats::singleton(is_protected).record_delete_backend_texture(size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_snapshot(
    is_protected: bool,
    out: *mut FfiResourceStatsSnapshot,
) {
    if out.is_null() {
        return;
    }
    let s = global_resource_stats::singleton(is_protected).snapshot();
    *out = FfiResourceStatsSnapshot {
        has_been_used: s.has_been_used,
        total: s.total,
        purgeable: s.purgeable,
        budgeted: s.budgeted,
        unbudgeted: s.unbudgeted,
        backend_tex: s.backend_tex,
    };
}

// ============================================================================
// 7. GradientBitmap (`src/gpu/GradientBitmap.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_encode_gradient_stop_to_half(
    offset: f32,
    out_mantissa: *mut f32,
    out_exponent: *mut f32,
) -> bool {
    match gradient_bitmap::encode_gradient_stop_to_half(offset) {
        Some((m, e)) => {
            if !out_mantissa.is_null() {
                *out_mantissa = m;
            }
            if !out_exponent.is_null() {
                *out_exponent = e;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_gradient_color_and_offset_rows(
    num_stops: usize,
    colors_rgba: *const [f32; 4],
    offsets: *const f32,
    row0_f16: *mut u16,
    row1_f16: *mut u16,
) -> bool {
    if num_stops == 0 || colors_rgba.is_null() || row0_f16.is_null() || row1_f16.is_null() {
        return false;
    }
    let colors = slice::from_raw_parts(colors_rgba, num_stops);
    let offs = if offsets.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(offsets, num_stops))
    };
    let r0 = slice::from_raw_parts_mut(row0_f16, num_stops * 4);
    let r1 = slice::from_raw_parts_mut(row1_f16, num_stops * 4);
    gradient_bitmap::fill_gradient_color_and_offset_rows(colors, offs, r0, r1)
}

// ============================================================================
// 8. MutableTextureState (`src/gpu/MutableTextureState.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_mutable_texture_state_plan_set(
    dst_backend: *mut u32,
    dst_is_valid: *mut bool,
    src_backend: u32,
    src_is_valid: bool,
) -> u8 {
    let mut dst = MutableTextureStateMeta {
        backend: BackendApi::from_u32(*dst_backend).unwrap_or(BackendApi::Unsupported),
        is_valid: *dst_is_valid,
    };
    let src = MutableTextureStateMeta {
        backend: BackendApi::from_u32(src_backend).unwrap_or(BackendApi::Unsupported),
        is_valid: src_is_valid,
    };
    let action = dst.apply_set(src);
    *dst_backend = dst.backend as u32;
    *dst_is_valid = dst.is_valid;
    action as u8
}

// ============================================================================
// 9. RectanizerPow2 (`src/gpu/RectanizerPow2.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_pow2_new(width: i32, height: i32) -> *mut c_void {
    Box::into_raw(Box::new(RectanizerPow2::new(width, height))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_pow2_free(ptr: *mut c_void) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr as *mut RectanizerPow2));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_pow2_reset(ptr: *mut c_void) {
    if !ptr.is_null() {
        (*(ptr as *mut RectanizerPow2)).reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_pow2_add_rect(
    ptr: *mut c_void,
    width: i32,
    height: i32,
    out_x: *mut i16,
    out_y: *mut i16,
) -> bool {
    if ptr.is_null() {
        return false;
    }
    match (*(ptr as *mut RectanizerPow2)).add_rect(width, height) {
        Some((x, y)) => {
            if !out_x.is_null() {
                *out_x = x;
            }
            if !out_y.is_null() {
                *out_y = y;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_pow2_percent_full(ptr: *const c_void) -> f32 {
    if ptr.is_null() {
        return 0.0;
    }
    (*(ptr as *const RectanizerPow2)).percent_full()
}

/// In-place `RectanizerPow2::addRect` synchronizing directly with C++ `RectanizerPow2` fields.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_pow2_add_rect_inplace(
    container_width: i32,
    container_height: i32,
    rows: *mut Pow2Row,
    next_strip_y: *mut i32,
    area_so_far: *mut i32,
    width: i32,
    height: i32,
    out_x: *mut i16,
    out_y: *mut i16,
) -> bool {
    if rows.is_null() || next_strip_y.is_null() || area_so_far.is_null() {
        return false;
    }
    let rows_arr = &mut *(rows as *mut [Pow2Row; MAX_EXPONENT]);
    match rectanizer_pow2::add_rect_in_place(
        container_width,
        container_height,
        rows_arr,
        &mut *next_strip_y,
        &mut *area_so_far,
        width,
        height,
    ) {
        Some((x, y)) => {
            if !out_x.is_null() {
                *out_x = x;
            }
            if !out_y.is_null() {
                *out_y = y;
            }
            true
        }
        None => false,
    }
}

// ============================================================================
// 10. RectanizerSkyline (`src/gpu/RectanizerSkyline.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_new(
    width: i32,
    height: i32,
) -> *mut c_void {
    Box::into_raw(Box::new(RectanizerSkyline::new(width, height))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_free(ptr: *mut c_void) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr as *mut RectanizerSkyline));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_reset(ptr: *mut c_void) {
    if !ptr.is_null() {
        (*(ptr as *mut RectanizerSkyline)).reset();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_add_rect(
    ptr: *mut c_void,
    width: i32,
    height: i32,
    out_x: *mut i16,
    out_y: *mut i16,
) -> bool {
    if ptr.is_null() {
        return false;
    }
    match (*(ptr as *mut RectanizerSkyline)).add_rect_status(width, height) {
        SkylineAddResult::Placed(x, y) => {
            if !out_x.is_null() {
                *out_x = x;
            }
            if !out_y.is_null() {
                *out_y = y;
            }
            true
        }
        SkylineAddResult::NoFit => {
            if !out_x.is_null() {
                *out_x = 0;
            }
            if !out_y.is_null() {
                *out_y = 0;
            }
            false
        }
        SkylineAddResult::OutOfBounds => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_percent_full(ptr: *const c_void) -> f32 {
    if ptr.is_null() {
        return 0.0;
    }
    (*(ptr as *const RectanizerSkyline)).percent_full()
}

/// In-place `RectanizerSkyline::rectangleFits` operating on C++ `fSkyline` slice.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_fits(
    segments: *const SkylineSegment,
    count: usize,
    container_width: i32,
    container_height: i32,
    skyline_index: usize,
    width: i32,
    height: i32,
    out_y: *mut i32,
) -> bool {
    if segments.is_null() || skyline_index >= count {
        return false;
    }
    let slice = slice::from_raw_parts(segments, count);
    match rectanizer_skyline::rectangle_fits(
        slice,
        container_width,
        container_height,
        skyline_index,
        width,
        height,
    ) {
        Some(y) => {
            if !out_y.is_null() {
                *out_y = y;
            }
            true
        }
        None => false,
    }
}

/// In-place `RectanizerSkyline::addSkylineLevel` writing updated segments into `out_segments`
/// (caller provides capacity `>= count + 1`). Returns new segment count.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_add_level(
    in_segments: *const SkylineSegment,
    in_count: usize,
    container_width: i32,
    container_height: i32,
    skyline_index: usize,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    out_segments: *mut SkylineSegment,
    out_cap: usize,
) -> usize {
    let mut vec = if in_segments.is_null() || in_count == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(in_segments, in_count).to_vec()
    };
    rectanizer_skyline::add_skyline_level(
        &mut vec,
        container_width,
        container_height,
        skyline_index,
        x,
        y,
        width,
        height,
    );
    if !out_segments.is_null() {
        let n = vec.len().min(out_cap);
        ptr::copy_nonoverlapping(vec.as_ptr(), out_segments, n);
    }
    vec.len()
}

/// In-place `RectanizerSkyline::addRect` synchronizing with C++ `fSkyline` and `fAreaSoFar`.
/// Returns: 0 = OutOfBounds (loc untouched), 1 = NoFit (loc zeroed), 2 = Placed.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_add_rect_inplace(
    in_segments: *const SkylineSegment,
    in_count: usize,
    container_width: i32,
    container_height: i32,
    area_so_far: *mut i32,
    width: i32,
    height: i32,
    out_segments: *mut SkylineSegment,
    out_cap: usize,
    out_count: *mut usize,
    out_x: *mut i16,
    out_y: *mut i16,
) -> u8 {
    let mut vec = if in_segments.is_null() || in_count == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(in_segments, in_count).to_vec()
    };
    let mut area = if area_so_far.is_null() { 0 } else { *area_so_far };
    let res = rectanizer_skyline::add_rect_on_vec(
        &mut vec,
        container_width,
        container_height,
        &mut area,
        width,
        height,
    );
    if !area_so_far.is_null() {
        *area_so_far = area;
    }
    match res {
        SkylineAddResult::OutOfBounds => 0,
        SkylineAddResult::NoFit => {
            if !out_x.is_null() {
                *out_x = 0;
            }
            if !out_y.is_null() {
                *out_y = 0;
            }
            1
        }
        SkylineAddResult::Placed(x, y) => {
            if !out_x.is_null() {
                *out_x = x;
            }
            if !out_y.is_null() {
                *out_y = y;
            }
            if !out_segments.is_null() {
                let n = vec.len().min(out_cap);
                ptr::copy_nonoverlapping(vec.as_ptr(), out_segments, n);
            }
            if !out_count.is_null() {
                *out_count = vec.len();
            }
            2
        }
    }
}

// ============================================================================
// 11. ResourceKey (`src/gpu/ResourceKey.cpp`)
// ============================================================================

/// Returns generated resource type (`1..=65535`), or `0` on overflow.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_generate_resource_type() -> u16 {
    resource_key::generate_resource_type().unwrap_or(0)
}

/// Returns generated unique-key domain (`1..=65535`), or `0` on overflow.
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_generate_unique_key_domain() -> u16 {
    resource_key::generate_domain().unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_resource_key_hash(data: *const u8, byte_len: usize) -> u32 {
    let bytes = if data.is_null() || byte_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, byte_len)
    };
    resource_key::resource_key_hash_bytes(bytes)
}

// ============================================================================
// 12. ShaderErrorHandler (`src/gpu/ShaderErrorHandler.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_build_shader_error_message(
    shader: *const u8,
    shader_len: usize,
    errors: *const u8,
    errors_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let s = if shader.is_null() || shader_len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(shader, shader_len)).unwrap_or("")
    };
    let e = if errors.is_null() || errors_len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(errors, errors_len)).unwrap_or("")
    };
    let msg = shader_error_handler::build_shader_error_message(s, e);
    let bytes = msg.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

// ============================================================================
// 13. SkBackingFit (`src/gpu/SkBackingFit.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_get_approx_size(size: ISize) -> ISize {
    backing_fit::get_approx_size(size)
}

// ============================================================================
// 14. SkSLToBackend (`src/gpu/SkSLToBackend.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBackendDebugPrintPlan {
    pub print_banner: bool,
    pub print_sksl: bool,
    pub print_post_compile_sksl: bool,
    pub print_backend_sl: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_sksl_to_backend_print_plan(
    compile_print_sksl: bool,
    compile_print_native: bool,
    has_backend_label: bool,
) -> FfiBackendDebugPrintPlan {
    let p = sksl_to_backend::BackendDebugPrintPlan::compute(
        compile_print_sksl,
        compile_print_native,
        has_backend_label,
    );
    FfiBackendDebugPrintPlan {
        print_banner: p.print_banner,
        print_sksl: p.print_sksl,
        print_post_compile_sksl: p.print_post_compile_sksl,
        print_backend_sl: p.print_backend_sl,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_spirv_as_hex_stream(
    words: *const u32,
    word_count: usize,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let slice = if words.is_null() || word_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(words, word_count)
    };
    let s = sksl_to_backend::spirv_as_hex_stream(slice);
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

// ============================================================================
// 15. Swizzle (`src/gpu/Swizzle.cpp`)
// ============================================================================

/// Returns pipeline action code:
///   0 = None, 1 = SwapRB, 2 = AlphaToGray, 3 = ForceOpaque,
///   4 = SwapRBThenForceOpaque, 5 = AlphaToRed, 6 = Generic (`*out_char_bits` set).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_swizzle_pipeline_action(
    key: u16,
    out_char_bits: *mut u32,
) -> u8 {
    match Swizzle::from_key(key).pipeline_action() {
        SwizzlePipelineAction::None => 0,
        SwizzlePipelineAction::SwapRB => 1,
        SwizzlePipelineAction::AlphaToGray => 2,
        SwizzlePipelineAction::ForceOpaque => 3,
        SwizzlePipelineAction::SwapRBThenForceOpaque => 4,
        SwizzlePipelineAction::AlphaToRed => 5,
        SwizzlePipelineAction::Generic(bits) => {
            if !out_char_bits.is_null() {
                *out_char_bits = bits;
            }
            6
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_swizzle_as_string(key: u16, out5: *mut u8) {
    if out5.is_null() {
        return;
    }
    let b = Swizzle::from_key(key).as_string_bytes();
    ptr::copy_nonoverlapping(b.as_ptr(), out5, 5);
}

// ============================================================================
// 16. TiledTextureUtils (`src/gpu/TiledTextureUtils.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_should_tile_image(
    conservative_clip_bounds: IRect,
    image_size: ISize,
    ctm: *const Matrix,
    src_to_dst: *const Matrix,
    src_opt: *const Rect,
    max_tile_size: i32,
    cache_size: usize,
    out_tile_size: *mut i32,
    out_clipped_subset: *mut IRect,
) -> bool {
    if ctm.is_null() || src_to_dst.is_null() {
        return false;
    }
    let src = if src_opt.is_null() {
        None
    } else {
        Some(*src_opt)
    };
    match tiled_texture_utils::should_tile_image(
        conservative_clip_bounds,
        image_size,
        &*ctm,
        &*src_to_dst,
        src,
        max_tile_size,
        cache_size,
    ) {
        Some((tile_size, subset)) => {
            if !out_tile_size.is_null() {
                *out_tile_size = tile_size;
            }
            if !out_clipped_subset.is_null() {
                *out_clipped_subset = subset;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_optimize_sample_area(
    image_size: ISize,
    orig_src_rect: Rect,
    orig_dst_rect: Rect,
    dst_clip_4: *const Point,
    out_src_rect: *mut Rect,
    out_dst_rect: *mut Rect,
    out_src_to_dst: *mut Matrix,
) -> i32 {
    let dst_clip = if dst_clip_4.is_null() {
        None
    } else {
        let s = slice::from_raw_parts(dst_clip_4, 4);
        Some([s[0], s[1], s[2], s[3]])
    };
    let (mode, src, dst, mat) =
        tiled_texture_utils::optimize_sample_area(image_size, orig_src_rect, orig_dst_rect, dst_clip);
    if !out_src_to_dst.is_null() && mode != tiled_texture_utils::ImageDrawMode::Skip {
        *out_src_to_dst = mat;
    }
    if mode != tiled_texture_utils::ImageDrawMode::Skip {
        if !out_src_rect.is_null() {
            *out_src_rect = src;
        }
        if !out_dst_rect.is_null() {
            *out_dst_rect = dst;
        }
    }
    mode as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_can_disable_mipmap(
    view_m: *const Matrix,
    local_m: *const Matrix,
    sharpen_mipmapped_textures: bool,
) -> bool {
    if view_m.is_null() || local_m.is_null() {
        return false;
    }
    tiled_texture_utils::can_disable_mipmap(&*view_m, &*local_m, sharpen_mipmapped_textures)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_clamped_outset_with_offset(
    i_rect: *mut IRect,
    outset: i32,
    offset: *mut Point,
    clamp: IRect,
) {
    if i_rect.is_null() || offset.is_null() {
        return;
    }
    tiled_texture_utils::clamped_outset_with_offset(&mut *i_rect, outset, &mut *offset, clamp);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compute_tile_filter_pad(
    use_cubic: bool,
    filter_is_linear: bool,
    is_aniso: bool,
) -> i32 {
    tiled_texture_utils::compute_tile_filter_pad(use_cubic, filter_is_linear, is_aniso)
}

/// Opaque handle holding a planned tile list (`Vec<PlannedTile>`).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_plan_tiled_image_draw(
    original_size: ISize,
    tile_size: i32,
    src_to_dst: *const Matrix,
    src_rect: Rect,
    clipped_src_irect: IRect,
    orig_aa_flags: u32,
    is_fast_constraint: bool,
    needs_filter_outset: bool,
    use_cubic: bool,
    out_count: *mut usize,
) -> *mut c_void {
    if src_to_dst.is_null() {
        if !out_count.is_null() {
            *out_count = 0;
        }
        return ptr::null_mut();
    }
    let tiles = tiled_texture_utils::plan_tiled_image_draw(
        original_size,
        tile_size,
        &*src_to_dst,
        src_rect,
        clipped_src_irect,
        orig_aa_flags,
        is_fast_constraint,
        needs_filter_outset,
        use_cubic,
    );
    if !out_count.is_null() {
        *out_count = tiles.len();
    }
    Box::into_raw(Box::new(tiles)) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_planned_tiles_data(ptr: *const c_void) -> *const PlannedTile {
    if ptr.is_null() {
        return ptr::null();
    }
    let tiles = &*(ptr as *const Vec<PlannedTile>);
    if tiles.is_empty() {
        ptr::null()
    } else {
        tiles.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_planned_tiles_free(ptr: *mut c_void) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr as *mut Vec<PlannedTile>));
    }
}

// ============================================================================
// 17. FixedCountBufferUtils (`src/gpu/tessellate/FixedCountBufferUtils.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_curves_vertex_buffer(
    out_floats: *mut f32,
    buffer_size_bytes: usize,
) -> usize {
    if out_floats.is_null() || buffer_size_bytes < 16 {
        return 0;
    }
    let cap = (buffer_size_bytes / 8) * 2;
    let slice = slice::from_raw_parts_mut(out_floats, cap);
    fixed_count_buffer_utils::write_curves_vertex_buffer(slice, buffer_size_bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_curves_index_buffer(
    out_indices: *mut u16,
    buffer_size_bytes: usize,
) -> usize {
    if out_indices.is_null() || buffer_size_bytes < 6 {
        return 0;
    }
    let cap = (buffer_size_bytes / 6) * 3;
    let slice = slice::from_raw_parts_mut(out_indices, cap);
    fixed_count_buffer_utils::write_curves_index_buffer(slice, buffer_size_bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_wedges_vertex_buffer(
    out_floats: *mut f32,
    buffer_size_bytes: usize,
) -> usize {
    if out_floats.is_null() || buffer_size_bytes < 24 {
        return 0;
    }
    let cap = (buffer_size_bytes / 8) * 2;
    let slice = slice::from_raw_parts_mut(out_floats, cap);
    fixed_count_buffer_utils::write_wedges_vertex_buffer(slice, buffer_size_bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_wedges_index_buffer(
    out_indices: *mut u16,
    buffer_size_bytes: usize,
) -> usize {
    if out_indices.is_null() || buffer_size_bytes < 12 {
        return 0;
    }
    let cap = (buffer_size_bytes / 6) * 3;
    let slice = slice::from_raw_parts_mut(out_indices, cap);
    fixed_count_buffer_utils::write_wedges_index_buffer(slice, buffer_size_bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_strokes_vertex_buffer(
    out_floats: *mut f32,
    buffer_size_bytes: usize,
) -> usize {
    if out_floats.is_null() || buffer_size_bytes < 8 {
        return 0;
    }
    let cap = (buffer_size_bytes / 8) * 2;
    let slice = slice::from_raw_parts_mut(out_floats, cap);
    fixed_count_buffer_utils::write_strokes_vertex_buffer(slice, buffer_size_bytes)
}

// ============================================================================
// 18. Tessellation (`src/gpu/tessellate/Tessellation.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_find_cubic_convex_180_chops(
    pts4: *const Point,
    out_t2: *mut f32,
    out_are_cusps: *mut bool,
) -> i32 {
    if pts4.is_null() || out_t2.is_null() || out_are_cusps.is_null() {
        return 0;
    }
    let pts = &*(pts4 as *const [Point; 4]);
    let (cnt, t, are_cusps) = tessellation::find_cubic_convex_180_chops(pts);
    *out_are_cusps = are_cusps;
    if cnt >= 1 {
        *out_t2 = t[0];
    }
    if cnt >= 2 {
        *out_t2.add(1) = t[1];
    }
    cnt
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_pre_chop_path_curves(
    tessellation_precision: f32,
    in_verbs: *const u8,
    in_verb_count: usize,
    in_pts: *const Point,
    in_pt_count: usize,
    in_weights: *const f32,
    in_weight_count: usize,
    matrix: *const Matrix,
    viewport: Rect,
) -> *mut c_void {
    let verbs = if in_verbs.is_null() || in_verb_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(in_verbs, in_verb_count)
    };
    let pts = if in_pts.is_null() || in_pt_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(in_pts, in_pt_count)
    };
    let weights = if in_weights.is_null() || in_weight_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(in_weights, in_weight_count)
    };
    let mat = if matrix.is_null() {
        Matrix::identity()
    } else {
        *matrix
    };
    let chopped = tessellation::pre_chop_path_curves(
        tessellation_precision,
        verbs,
        pts,
        weights,
        &mat,
        viewport,
    );
    Box::into_raw(Box::new(chopped)) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_chopped_path_get(
    ptr: *const c_void,
    out_verbs: *mut *const u8,
    out_verb_count: *mut usize,
    out_pts: *mut *const Point,
    out_pt_count: *mut usize,
    out_weights: *mut *const f32,
    out_weight_count: *mut usize,
) {
    if ptr.is_null() {
        return;
    }
    let cp = &*(ptr as *const ChoppedPath);
    if !out_verbs.is_null() {
        *out_verbs = if cp.verbs.is_empty() { ptr::null() } else { cp.verbs.as_ptr() };
    }
    if !out_verb_count.is_null() {
        *out_verb_count = cp.verbs.len();
    }
    if !out_pts.is_null() {
        *out_pts = if cp.pts.is_empty() { ptr::null() } else { cp.pts.as_ptr() };
    }
    if !out_pt_count.is_null() {
        *out_pt_count = cp.pts.len();
    }
    if !out_weights.is_null() {
        *out_weights = if cp.weights.is_empty() { ptr::null() } else { cp.weights.as_ptr() };
    }
    if !out_weight_count.is_null() {
        *out_weight_count = cp.weights.len();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_chopped_path_free(ptr: *mut c_void) {
    if !ptr.is_null() {
        drop(Box::from_raw(ptr as *mut ChoppedPath));
    }
}
