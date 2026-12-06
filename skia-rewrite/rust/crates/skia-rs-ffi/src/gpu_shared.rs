//! C++/Rust FFI exports for Phase 4A Module P4.1 (`skia-rs-gpu-shared`).
use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;

use skia_rs_color::color::Color4f;
use skia_rs_geometry::{IRect, ISize, Matrix, Point, Rect, SkiaRsPoint};
use skia_rs_gpu_shared::{
    backing_fit, blend::{self, BlendCoeff, BlendEquation, BlendMode}, blend_formula, blur_utils,
    data_utils::{self, TextureCompressionType},
    dither_utils, fixed_count_buffer_utils, global_resource_stats, gradient_bitmap,
    mutable_texture_state::{BackendApi, MutableTextureStateMeta}, rectanizer_pow2::{self, Pow2Row, MAX_EXPONENT},
    rectanizer_skyline::{self, SkylineAddResult, SkylineSegment},
    resource_key, shader_error_handler, sksl_to_backend, swizzle::{Swizzle, SwizzlePipelineAction},
    tessellation::{self, ChoppedPath}, tiled_texture_utils::{self, PlannedTile}, };
#[inline]
unsafe fn write_str_buf(s: &str, out_buf: *mut u8, out_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len().min(out_cap));
    }
    bytes.len()
}

// 1. Blend & BlendFormula
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiBlendFormula {
    pub primary_output: u8, pub secondary_output: u8, pub equation: u8, pub src_coeff: u8, pub dst_coeff: u8,
    pub props: u8, }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_blend_func_name(mode: i32) -> *const c_char {
    BlendMode::from_i32(mode)
        .map(|m| blend::blend_func_name_cstr(m).as_ptr() as *const c_char)
        .unwrap_or(ptr::null())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_porter_duff_blend_constants(mode: i32, out_len: *mut usize,) -> *const f32 {
    let s = BlendMode::from_i32(mode).map_or(&[][..], blend::get_porter_duff_blend_constants);
    if !out_len.is_null() { *out_len = s.len(); }
    if s.is_empty() { ptr::null() } else { s.as_ptr() }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_reduced_blend_mode_info(mode: i32, out_func: *mut *const c_char,
    out_data: *mut *const f32, out_len: *mut usize,) {
    if let Some(m) = BlendMode::from_i32(mode) {
        let info = blend::get_reduced_blend_mode_info(m);
        if !out_func.is_null() { *out_func = info.function_cstr.as_ptr() as *const c_char; }
        if !out_len.is_null() { *out_len = info.uniform_data.len(); }
        if !out_data.is_null() {
            *out_data = if info.uniform_data.is_empty() {
                ptr::null()
            } else { info.uniform_data.as_ptr() };
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_blend_info_dump(writes_color: bool, equation: u8, src_blend: u8, dst_blend: u8,
    const_rgba: u32, out_buf: *mut u8, out_cap: usize,) -> usize {
    let s = blend::dump_blend_info(writes_color, BlendEquation::from_u8(equation).unwrap_or(BlendEquation::Illegal),
        BlendCoeff::from_u8(src_blend).unwrap_or(BlendCoeff::Illegal),
        BlendCoeff::from_u8(dst_blend).unwrap_or(BlendCoeff::Illegal), const_rgba,);
    write_str_buf(&s, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_get_blend_formula(is_opaque: bool, has_coverage: bool, xfermode: i32,
    out: *mut FfiBlendFormula,) -> bool {
    let Some(mode) = BlendMode::from_i32(xfermode) else { return false };
    if xfermode > BlendMode::LAST_COEFF_MODE { return false; }
    let f = blend_formula::get_blend_formula(is_opaque, has_coverage, mode);
    if !out.is_null() {
        *out = FfiBlendFormula {
            primary_output: f.primary_output as u8, secondary_output: f.secondary_output as u8,
            equation: f.equation as u8, src_coeff: f.src_coeff as u8, dst_coeff: f.dst_coeff as u8, props: f.props,
        };
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_get_lcd_blend_formula(xfermode: i32, out: *mut FfiBlendFormula,) -> bool {
    let Some(mode) = BlendMode::from_i32(xfermode) else { return false };
    if xfermode > BlendMode::LAST_COEFF_MODE { return false; }
    let f = blend_formula::get_lcd_blend_formula(mode);
    if !out.is_null() {
        *out = FfiBlendFormula {
            primary_output: f.primary_output as u8, secondary_output: f.secondary_output as u8,
            equation: f.equation as u8, src_coeff: f.src_coeff as u8, dst_coeff: f.dst_coeff as u8, props: f.props,
        };
    }
    true
}

// 2. BlurUtils, DataUtils, DitherUtils
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compute_integral_table_width(six_sigma: f32) -> i32 {
    blur_utils::compute_integral_table_width(six_sigma)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_integral_table(dst: *mut u8, width: usize) {
    if !dst.is_null() && width > 0 { blur_utils::fill_integral_table(slice::from_raw_parts_mut(dst, width)); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_can_alloc_circle_profile(sigma: f32, profile_width: i32) -> bool {
    blur_utils::can_alloc_circle_profile(sigma, profile_width)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_circle_profile(sigma: f32, radius: f32, dst: *mut u8,
    profile_width: usize,) -> bool {
    if dst.is_null() || profile_width == 0 { return false; }
    blur_utils::fill_circle_profile(sigma, radius, slice::from_raw_parts_mut(dst, profile_width))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_half_plane_profile(dst: *mut u8, profile_width: usize) {
    if !dst.is_null() && profile_width > 0 {
        blur_utils::fill_half_plane_profile(slice::from_raw_parts_mut(dst, profile_width));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_rrect_blur_mask(rrect_rect: Rect, radii: SkiaRsPoint, dimensions: ISize,
    sigma: f32, dst: *mut u8, row_bytes: usize,) -> bool {
    if dst.is_null() || dimensions.width <= 0 || dimensions.height <= 0 { return false; }
    let slice = slice::from_raw_parts_mut(dst, row_bytes.saturating_mul(dimensions.height as usize));
    blur_utils::fill_rrect_blur_mask(rrect_rect, Point::from(radii), dimensions, sigma, slice, row_bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_num_compressed_blocks(compression: i32, base_dimensions: ISize) -> usize {
    data_utils::num_compressed_blocks(
        TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None), base_dimensions,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compressed_row_bytes(compression: i32, width: i32) -> usize {
    data_utils::compressed_row_bytes(
        TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None), width,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compressed_dimensions(compression: i32, base_dimensions: ISize) -> ISize {
    data_utils::compressed_dimensions(
        TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None), base_dimensions,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compressed_dimensions_in_blocks(compression: i32, base_dimensions: ISize,
) -> ISize {
    data_utils::compressed_dimensions_in_blocks(
        TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None), base_dimensions,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_in_compressed_data(compression: i32, dimensions: ISize, mipmapped: bool,
    dst: *mut u8, r: f32, g: f32, b: f32, a: f32,) {
    if dst.is_null() { return; }
    let Some(ct) = TextureCompressionType::from_i32(compression) else { return };
    let total = data_utils::total_compressed_data_size(ct, dimensions, mipmapped);
    if total > 0 {
        data_utils::fill_in_compressed_data(ct, dimensions, mipmapped, slice::from_raw_parts_mut(dst, total),
            Color4f::new(r, g, b, a),);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_dither_range_for_config(dst_color_type: i32) -> f32 {
    dither_utils::dither_range_for_config(dst_color_type)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_dither_lut_ptr() -> *const u8 { dither_utils::DITHER_LUT.as_ptr() }
// 3. GlobalResourceStats, GradientBitmap, MutableTextureState
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiResourceStatsSnapshot {
    pub has_been_used: bool, pub total: usize, pub purgeable: usize, pub budgeted: usize, pub unbudgeted: usize,
    pub backend_tex: usize, }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_new_resource(is_protected: bool, size: usize, budgeted: bool) {
    global_resource_stats::singleton(is_protected).record_new_resource(size, budgeted);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_purge_resource(is_protected: bool, size: usize) {
    global_resource_stats::singleton(is_protected).record_purge_resource(size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_budget_change(is_protected: bool, size: usize, new_budget: bool) {
    global_resource_stats::singleton(is_protected).record_resource_budget_change(size, new_budget);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_updated_size(is_protected: bool, new_size: usize, old_size: usize,
    budgeted: bool,) {
    global_resource_stats::singleton(is_protected).record_resource_updated_size(new_size, old_size, budgeted);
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
pub unsafe extern "C" fn skia_rs_gpu_stats_record_create_backend_texture(is_protected: bool, size: usize) {
    global_resource_stats::singleton(is_protected).record_create_backend_texture(size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_record_delete_backend_texture(is_protected: bool, size: usize) {
    global_resource_stats::singleton(is_protected).record_delete_backend_texture(size);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_stats_snapshot(is_protected: bool) -> FfiResourceStatsSnapshot {
    let s = global_resource_stats::singleton(is_protected).snapshot();
    FfiResourceStatsSnapshot {
        has_been_used: s.has_been_used, total: s.total, purgeable: s.purgeable, budgeted: s.budgeted,
        unbudgeted: s.unbudgeted, backend_tex: s.backend_tex, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_encode_gradient_stop_to_half(offset: f32, out_mantissa: *mut f32,
    out_exponent: *mut f32,) -> bool {
    let Some((m, e)) = gradient_bitmap::encode_gradient_stop_to_half(offset) else { return false };
    if !out_mantissa.is_null() { *out_mantissa = m; }
    if !out_exponent.is_null() { *out_exponent = e; }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_fill_gradient_color_and_offset_rows(num_stops: usize,
    colors_rgba: *const [f32; 4], offsets: *const f32, row0_f16: *mut u16, row1_f16: *mut u16,) -> bool {
    if num_stops == 0 || colors_rgba.is_null() || row0_f16.is_null() || row1_f16.is_null() { return false; }
    let offs = if offsets.is_null() { None } else { Some(slice::from_raw_parts(offsets, num_stops)) };
    gradient_bitmap::fill_gradient_color_and_offset_rows(slice::from_raw_parts(colors_rgba, num_stops), offs,
        slice::from_raw_parts_mut(row0_f16, num_stops * 4), slice::from_raw_parts_mut(row1_f16, num_stops * 4),)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_mutable_texture_state_plan_set(dst_backend: *mut u32, dst_is_valid: *mut bool,
    src_backend: u32, src_is_valid: bool,) -> u8 {
    let mut dst = MutableTextureStateMeta {
        backend: BackendApi::from_u32(*dst_backend).unwrap_or(BackendApi::Unsupported), is_valid: *dst_is_valid, };
    let src = MutableTextureStateMeta {
        backend: BackendApi::from_u32(src_backend).unwrap_or(BackendApi::Unsupported), is_valid: src_is_valid, };
    let action = dst.apply_set(src);
    *dst_backend = dst.backend as u32;
    *dst_is_valid = dst.is_valid;
    action as u8
}

// 4. RectanizerPow2 & RectanizerSkyline (in-place zero-copy on C++ storage)
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_pow2_add_rect_inplace(container_width: i32, container_height: i32,
    rows: *mut Pow2Row, next_strip_y: *mut i32, area_so_far: *mut i32, width: i32, height: i32, out_x: *mut i16,
    out_y: *mut i16,) -> bool {
    if rows.is_null() || next_strip_y.is_null() || area_so_far.is_null() { return false; }
    let rows_arr = &mut *(rows as *mut [Pow2Row; MAX_EXPONENT]);
    match rectanizer_pow2::add_rect_in_place(container_width, container_height, rows_arr, &mut *next_strip_y,
        &mut *area_so_far, width, height,) {
        Some((x, y)) => {
            if !out_x.is_null() { *out_x = x; }
            if !out_y.is_null() { *out_y = y; }
            true
        }
        None => false, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_fits(segments: *const SkylineSegment, count: usize,
    container_width: i32, container_height: i32, skyline_index: usize, width: i32, height: i32, out_y: *mut i32,
) -> bool {
    if segments.is_null() || skyline_index >= count { return false; }
    match rectanizer_skyline::rectangle_fits(slice::from_raw_parts(segments, count), container_width,
        container_height, skyline_index, width, height,) {
        Some(y) => {
            if !out_y.is_null() { *out_y = y; }
            true
        }
        None => false, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_add_level(in_segments: *const SkylineSegment,
    in_count: usize, container_width: i32, container_height: i32, skyline_index: usize, x: i32, y: i32, width: i32,
    height: i32, out_segments: *mut SkylineSegment, out_cap: usize,) -> usize {
    let mut vec = if in_segments.is_null() || in_count == 0 {
        Vec::new()
    } else { slice::from_raw_parts(in_segments, in_count).to_vec() };
    rectanizer_skyline::add_skyline_level(&mut vec, container_width, container_height, skyline_index, x, y, width,
        height,);
    if !out_segments.is_null() { ptr::copy_nonoverlapping(vec.as_ptr(), out_segments, vec.len().min(out_cap)); }
    vec.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_rectanizer_skyline_add_rect_inplace(in_segments: *const SkylineSegment,
    in_count: usize, container_width: i32, container_height: i32, area_so_far: *mut i32, width: i32, height: i32,
    out_segments: *mut SkylineSegment, out_cap: usize, out_count: *mut usize, out_x: *mut i16, out_y: *mut i16,
) -> u8 {
    let mut vec = if in_segments.is_null() || in_count == 0 {
        Vec::new()
    } else { slice::from_raw_parts(in_segments, in_count).to_vec() };
    let mut area = if area_so_far.is_null() { 0 } else { *area_so_far };
    let res = rectanizer_skyline::add_rect_on_vec(&mut vec, container_width, container_height, &mut area, width,
        height,);
    if !area_so_far.is_null() { *area_so_far = area; }
    match res {
        SkylineAddResult::OutOfBounds => 0, SkylineAddResult::NoFit => {
            if !out_x.is_null() { *out_x = 0; }
            if !out_y.is_null() { *out_y = 0; }
            1
        }
        SkylineAddResult::Placed(x, y) => {
            if !out_x.is_null() { *out_x = x; }
            if !out_y.is_null() { *out_y = y; }
            if !out_segments.is_null() {
                ptr::copy_nonoverlapping(vec.as_ptr(), out_segments, vec.len().min(out_cap));
            }
            if !out_count.is_null() { *out_count = vec.len(); }
            2
        }
    }
}

// 5. ResourceKey, ShaderErrorHandler, BackingFit, SkSLToBackend, Swizzle
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_generate_resource_type() -> u16 {
    resource_key::generate_resource_type().unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_generate_unique_key_domain() -> u16 {
    resource_key::generate_domain().unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_resource_key_hash(data: *const u8, byte_len: usize) -> u32 {
    let bytes = if data.is_null() || byte_len == 0 { &[] } else { slice::from_raw_parts(data, byte_len) };
    resource_key::resource_key_hash_bytes(bytes)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_build_shader_error_message(shader: *const u8, shader_len: usize,
    errors: *const u8, errors_len: usize, out_buf: *mut u8, out_cap: usize,) -> usize {
    let s = if shader.is_null() || shader_len == 0 {
        ""
    } else { core::str::from_utf8(slice::from_raw_parts(shader, shader_len)).unwrap_or("") };
    let e = if errors.is_null() || errors_len == 0 {
        ""
    } else { core::str::from_utf8(slice::from_raw_parts(errors, errors_len)).unwrap_or("") };
    write_str_buf(&shader_error_handler::build_shader_error_message(s, e), out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_get_approx_size(size: ISize) -> ISize { backing_fit::get_approx_size(size) }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiBackendDebugPrintPlan {
    pub print_banner: bool, pub print_sksl: bool, pub print_post_compile_sksl: bool, pub print_backend_sl: bool, }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_sksl_to_backend_print_plan(compile_print_sksl: bool,
    compile_print_native: bool, has_backend_label: bool,) -> FfiBackendDebugPrintPlan {
    let p = sksl_to_backend::BackendDebugPrintPlan::compute(compile_print_sksl, compile_print_native,
        has_backend_label,);
    FfiBackendDebugPrintPlan {
        print_banner: p.print_banner, print_sksl: p.print_sksl, print_post_compile_sksl: p.print_post_compile_sksl,
        print_backend_sl: p.print_backend_sl, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_spirv_as_hex_stream(words: *const u32, word_count: usize, out_buf: *mut u8,
    out_cap: usize,) -> usize {
    let s = if words.is_null() || word_count == 0 { &[] } else { slice::from_raw_parts(words, word_count) };
    write_str_buf(&sksl_to_backend::spirv_as_hex_stream(s), out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_swizzle_pipeline_action(key: u16, out_char_bits: *mut u32) -> u8 {
    match Swizzle::from_key(key).pipeline_action() {
        SwizzlePipelineAction::None => 0, SwizzlePipelineAction::SwapRB => 1,
        SwizzlePipelineAction::AlphaToGray => 2, SwizzlePipelineAction::ForceOpaque => 3,
        SwizzlePipelineAction::SwapRBThenForceOpaque => 4, SwizzlePipelineAction::AlphaToRed => 5,
        SwizzlePipelineAction::Generic(bits) => {
            if !out_char_bits.is_null() { *out_char_bits = bits; }
            6
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_swizzle_as_string(key: u16, out5: *mut u8) {
    if !out5.is_null() {
        let b = Swizzle::from_key(key).as_string_bytes();
        ptr::copy_nonoverlapping(b.as_ptr(), out5, 5);
    }
}

// 6. TiledTextureUtils
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiPlannedTile {
    pub tile_subset: IRect, pub local_src_rect: Rect, pub dst_rect: Rect, pub aa_flags: u32, }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_should_tile_image(conservative_clip_bounds: IRect, image_size: ISize,
    ctm: *const Matrix, src_to_dst: *const Matrix, src_opt: *const Rect, max_tile_size: i32, cache_size: usize,
    out_tile_size: *mut i32, out_clipped_subset: *mut IRect,) -> bool {
    if ctm.is_null() || src_to_dst.is_null() { return false; }
    let src = if src_opt.is_null() { None } else { Some(*src_opt) };
    match tiled_texture_utils::should_tile_image(conservative_clip_bounds, image_size, &*ctm, &*src_to_dst, src,
        max_tile_size, cache_size,) {
        Some((tile_size, subset)) => {
            if !out_tile_size.is_null() { *out_tile_size = tile_size; }
            if !out_clipped_subset.is_null() { *out_clipped_subset = subset; }
            true
        }
        None => false, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_optimize_sample_area(image_size: ISize, orig_src_rect: Rect,
    orig_dst_rect: Rect, dst_clip_4: *const SkiaRsPoint, out_src_rect: *mut Rect, out_dst_rect: *mut Rect,
    out_src_to_dst: *mut Matrix,) -> i32 {
    let dst_clip = if dst_clip_4.is_null() {
        None
    } else {
        let s = slice::from_raw_parts(dst_clip_4 as *const Point, 4);
        Some([s[0], s[1], s[2], s[3]])
    };
    let (mode, src, dst, mat) =
        tiled_texture_utils::optimize_sample_area(image_size, orig_src_rect, orig_dst_rect, dst_clip);
    if mode != tiled_texture_utils::ImageDrawMode::Skip {
        if !out_src_to_dst.is_null() { *out_src_to_dst = mat; }
        if !out_src_rect.is_null() { *out_src_rect = src; }
        if !out_dst_rect.is_null() { *out_dst_rect = dst; }
    }
    mode as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_can_disable_mipmap(view_m: *const Matrix, local_m: *const Matrix,
    sharpen_mipmapped_textures: bool,) -> bool {
    !view_m.is_null()
        && !local_m.is_null()
        && tiled_texture_utils::can_disable_mipmap(&*view_m, &*local_m, sharpen_mipmapped_textures)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_clamped_outset_with_offset(i_rect: *mut IRect, outset: i32,
    offset: *mut SkiaRsPoint, clamp: IRect,) {
    if !i_rect.is_null() && !offset.is_null() {
        let mut pt = Point::from(*offset);
        tiled_texture_utils::clamped_outset_with_offset(&mut *i_rect, outset, &mut pt, clamp);
        *offset = SkiaRsPoint::from(pt);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_compute_tile_filter_pad(use_cubic: bool, filter_is_linear: bool,
    is_aniso: bool,) -> i32 { tiled_texture_utils::compute_tile_filter_pad(use_cubic, filter_is_linear, is_aniso) }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_plan_tiled_image_draw(original_size: ISize, tile_size: i32,
    src_to_dst: *const Matrix, src_rect: Rect, clipped_src_irect: IRect, orig_aa_flags: u32,
    is_fast_constraint: bool, needs_filter_outset: bool, use_cubic: bool, out_count: *mut usize,) -> *mut c_void {
    if src_to_dst.is_null() {
        if !out_count.is_null() { *out_count = 0; }
        return ptr::null_mut();
    }
    let tiles = tiled_texture_utils::plan_tiled_image_draw(original_size, tile_size, &*src_to_dst, src_rect,
        clipped_src_irect, orig_aa_flags, is_fast_constraint, needs_filter_outset, use_cubic,);
    if !out_count.is_null() { *out_count = tiles.len(); }
    Box::into_raw(Box::new(tiles)) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_planned_tiles_data(ptr: *const c_void) -> *const FfiPlannedTile {
    if ptr.is_null() { return ptr::null(); }
    let tiles = &*(ptr as *const Vec<PlannedTile>);
    if tiles.is_empty() { ptr::null() } else { tiles.as_ptr() as *const FfiPlannedTile }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_planned_tiles_free(ptr: *mut c_void) {
    if !ptr.is_null() { drop(Box::from_raw(ptr as *mut Vec<PlannedTile>)); }
}

// 7. FixedCountBufferUtils & Tessellation
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_curves_vertex_buffer(out_floats: *mut f32, buffer_size_bytes: usize,
) -> usize {
    if out_floats.is_null() || buffer_size_bytes < 16 { return 0; }
    fixed_count_buffer_utils::write_curves_vertex_buffer(
        slice::from_raw_parts_mut(out_floats, (buffer_size_bytes / 8) * 2), buffer_size_bytes,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_curves_index_buffer(out_indices: *mut u16, buffer_size_bytes: usize,
) -> usize {
    if out_indices.is_null() || buffer_size_bytes < 6 { return 0; }
    fixed_count_buffer_utils::write_curves_index_buffer(
        slice::from_raw_parts_mut(out_indices, (buffer_size_bytes / 6) * 3), buffer_size_bytes,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_wedges_vertex_buffer(out_floats: *mut f32, buffer_size_bytes: usize,
) -> usize {
    if out_floats.is_null() || buffer_size_bytes < 24 { return 0; }
    fixed_count_buffer_utils::write_wedges_vertex_buffer(
        slice::from_raw_parts_mut(out_floats, (buffer_size_bytes / 8) * 2), buffer_size_bytes,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_wedges_index_buffer(out_indices: *mut u16, buffer_size_bytes: usize,
) -> usize {
    if out_indices.is_null() || buffer_size_bytes < 12 { return 0; }
    fixed_count_buffer_utils::write_wedges_index_buffer(
        slice::from_raw_parts_mut(out_indices, (buffer_size_bytes / 6) * 3), buffer_size_bytes,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_write_strokes_vertex_buffer(out_floats: *mut f32,
    buffer_size_bytes: usize,) -> usize {
    if out_floats.is_null() || buffer_size_bytes < 8 { return 0; }
    fixed_count_buffer_utils::write_strokes_vertex_buffer(
        slice::from_raw_parts_mut(out_floats, (buffer_size_bytes / 8) * 2), buffer_size_bytes,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_find_cubic_convex_180_chops(pts4: *const SkiaRsPoint, out_t2: *mut f32,
    out_are_cusps: *mut bool,) -> i32 {
    if pts4.is_null() || out_t2.is_null() || out_are_cusps.is_null() { return 0; }
    let (cnt, t, are_cusps) = tessellation::find_cubic_convex_180_chops(&*(pts4 as *const [Point; 4]));
    *out_are_cusps = are_cusps;
    if cnt >= 1 { *out_t2 = t[0]; }
    if cnt >= 2 { *out_t2.add(1) = t[1]; }
    cnt
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_pre_chop_path_curves(tessellation_precision: f32, in_verbs: *const u8,
    in_verb_count: usize, in_pts: *const SkiaRsPoint, in_pt_count: usize, in_weights: *const f32,
    in_weight_count: usize, matrix: *const Matrix, viewport: Rect,) -> *mut c_void {
    let verbs = if in_verbs.is_null() || in_verb_count == 0 { &[] } else { slice::from_raw_parts(in_verbs, in_verb_count) };
    let pts = if in_pts.is_null() || in_pt_count == 0 { &[] } else { slice::from_raw_parts(in_pts as *const Point, in_pt_count) };
    let weights = if in_weights.is_null() || in_weight_count == 0 { &[] } else { slice::from_raw_parts(in_weights, in_weight_count) };
    let mat = if matrix.is_null() { Matrix::identity() } else { *matrix };
    Box::into_raw(Box::new(tessellation::pre_chop_path_curves(tessellation_precision, verbs, pts, weights, &mat,
        viewport,))) as *mut c_void
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_chopped_path_get(ptr: *const c_void, out_verbs: *mut *const u8,
    out_verb_count: *mut usize, out_pts: *mut *const SkiaRsPoint, out_pt_count: *mut usize,
    out_weights: *mut *const f32, out_weight_count: *mut usize,) {
    if ptr.is_null() { return; }
    let cp = &*(ptr as *const ChoppedPath);
    if !out_verbs.is_null() { *out_verbs = if cp.verbs.is_empty() { ptr::null() } else { cp.verbs.as_ptr() }; }
    if !out_verb_count.is_null() { *out_verb_count = cp.verbs.len(); }
    if !out_pts.is_null() { *out_pts = if cp.pts.is_empty() { ptr::null() } else { cp.pts.as_ptr() as *const SkiaRsPoint }; }
    if !out_pt_count.is_null() { *out_pt_count = cp.pts.len(); }
    if !out_weights.is_null() { *out_weights = if cp.weights.is_empty() { ptr::null() } else { cp.weights.as_ptr() }; }
    if !out_weight_count.is_null() { *out_weight_count = cp.weights.len(); }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_tess_chopped_path_free(ptr: *mut c_void) {
    if !ptr.is_null() { drop(Box::from_raw(ptr as *mut ChoppedPath)); }
}
