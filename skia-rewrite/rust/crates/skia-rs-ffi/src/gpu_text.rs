//! FFI exports for `skia-rs-gpu-text` (Phase 4A.2: 13 files in `src/text/gpu/`).
use skia_rs_geometry::{IPoint, Matrix, Point, Rect, SkiaRsPoint};
use skia_rs_gpu_text::{
    distance_field_adjust_table, glyph_vector, remote_glyph_cache::{
        self, ReadFailureData, RemoteCachePlatform, StrikeDataReadState, StrikeServerTracker,
        TypefaceIdTranslationMap, WireReadError, }, sdf_mask_filter, slug::{self, SlugMakeValidation},
    strike_cache::{self, StrikePurgePlan}, sub_run_allocator::{self, BlockLayout},
    sub_run_container::{self, MaskFormatRun, SdftCreationMatrixResult},
    sub_run_control::{SdfFontSpec, SdftMatrixRange, SubRunControlParams}, text_blob::{self, TextBlobKey},
    text_blob_redraw_coordinator, vertex_filler::{self, BoundsAndDeviceMatrixResult, DeviceRectTransformResult},
    GlyphRect, GpuMaskFormat, };
use std::slice;

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiCanUseDirectResult {
    pub can_use_direct: bool, pub offset: SkiaRsPoint, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiGlyphRect {
    pub data: [f32; 4], }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiMaskFormatRun {
    pub start: usize, pub count: usize, pub format: i32, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiDirectMaskPreStep {
    pub status: u8, pub packed_glyph_id: u32, pub mapped_pos: SkiaRsPoint, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiGlyphPrepPostStep {
    pub outcome: u8, pub left_top: SkiaRsPoint, pub updated_bounding_rect: FfiGlyphRect, }
#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiTextBlobKey {
    pub unique_id: u32, pub canonical_color: u32, pub frame_width: f32, pub miter_limit: f32,
    pub pixel_geometry: u32, pub blur_sigma: f32, pub blur_style: i32, pub scaler_context_flags: u32,
    pub position_matrix: Matrix, pub has_some_direct_subruns: bool, pub has_blur: bool, pub style: u8, pub join: u8,
}

// DistanceFieldAdjustTable & SDFMaskFilter
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_build_distance_adjust_table(lut_data: *const u8, lut_len: usize,
    width: usize, height: usize, out_table: *mut f32,) {
    if out_table.is_null() || height == 0 { return; }
    let lut = if lut_data.is_null() || lut_len == 0 { None } else { Some(slice::from_raw_parts(lut_data, lut_len)) };
    distance_field_adjust_table::fill_distance_adjust_table(lut, width, height, slice::from_raw_parts_mut(out_table, height));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_sdf_validate_dst_size(src_format: u8, width: i32, height: i32) -> usize {
    sdf_mask_filter::validate_and_compute_dst_size(src_format, width, height).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_sdf_compute_fast_bounds(src: Rect) -> Rect {
    sdf_mask_filter::compute_fast_bounds(src)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_sdf_generate_mask(src_format: u8, dst: *mut u8, dst_len: usize,
    src: *const u8, src_len: usize, width: i32, height: i32, row_bytes: usize,) -> bool {
    !dst.is_null()
        && !src.is_null()
        && sdf_mask_filter::generate_sdf_mask(src_format, slice::from_raw_parts_mut(dst, dst_len),
            slice::from_raw_parts(src, src_len), width, height, row_bytes,)
}

// SubRunAllocator / BagOfBytes
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_bag_can_use_initial_block(block_start_addr: usize, block_size: usize,
    sizeof_block: usize, max_alignment: usize,) -> bool {
    sub_run_allocator::can_use_initial_block(block_start_addr, block_size, sizeof_block, max_alignment)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_bag_compute_block_layout(block_start_addr: usize, block_size: i32,
    sizeof_block: usize, max_alignment: usize,) -> BlockLayout {
    sub_run_allocator::compute_block_layout(block_start_addr, block_size, sizeof_block, max_alignment)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_bag_validate_aligned_bytes(size: i32, alignment: i32, max_alignment: i32,
) -> bool { sub_run_allocator::validate_aligned_bytes_args(size, alignment, max_alignment) }
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_bag_next_heap_block_size(requested_size: i32, next_fib_size: i32,
    alloc_alignment: i32, sizeof_block: i32, max_alignment: i32,) -> i32 {
    sub_run_allocator::compute_next_heap_block_size(requested_size, next_fib_size, alloc_alignment, sizeof_block,
        max_alignment,)
    .unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_bag_align_capacity(capacity: i32, alignment: i32) -> i32 {
    sub_run_allocator::align_capacity(capacity, alignment)
}

// SubRunControl & SDFTMatrixRange
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_min_sdft_range(use_sdft_for_small_text: bool, min_val: f32) -> f32 {
    skia_rs_gpu_text::sub_run_control::min_sdft_range(use_sdft_for_small_text, min_val)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_control_is_sdft(params: SubRunControlParams,
    approximate_device_text_size: f32, paint_style: u8, stroke_width: f32, has_mask_filter: bool,
    matrix_has_perspective: bool,) -> bool {
    params.is_sdft(approximate_device_text_size, paint_style, stroke_width, has_mask_filter, matrix_has_perspective)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_control_is_direct(params: SubRunControlParams,
    approximate_device_text_size: f32, paint_style: u8, stroke_width: f32, has_mask_filter: bool,
    matrix_has_perspective: bool, sdf_text_disabled: bool,) -> bool {
    params.is_direct(approximate_device_text_size, paint_style, stroke_width, has_mask_filter,
        matrix_has_perspective, sdf_text_disabled,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_control_get_sdf_font_spec(params: SubRunControlParams, text_size: f32,
    approximate_transformed_text_size: f32, is_mac: bool,) -> SdfFontSpec {
    params.compute_sdf_font_spec(text_size, approximate_transformed_text_size, is_mac)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_sdft_range_matrix_in_range(min_val: f32, max_val: f32,
    matrix: *const Matrix,) -> bool {
    !matrix.is_null() && SdftMatrixRange::new(min_val, max_val).matrix_in_range(&*matrix)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_sdft_range_is_valid(min_val: f32, max_val: f32) -> bool {
    SdftMatrixRange::new(min_val, max_val).is_valid()
}

// VertexFiller, GlyphVector, StrikeCache
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_vf_valid_direct_position(x: f32, y: f32) -> bool {
    vertex_filler::valid_direct_position(Point::new(x, y))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_vf_is_lcd(mask_format: i32) -> bool {
    GpuMaskFormat::from_i32(mask_format).map_or(false, vertex_filler::is_lcd)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_vf_can_use_direct(creation_matrix: *const Matrix,
    position_matrix: *const Matrix,) -> FfiCanUseDirectResult {
    if creation_matrix.is_null() || position_matrix.is_null() {
        return FfiCanUseDirectResult { can_use_direct: false, offset: SkiaRsPoint::default() };
    }
    let r = vertex_filler::can_use_direct(&*creation_matrix, &*position_matrix);
    FfiCanUseDirectResult { can_use_direct: r.can_use_direct, offset: SkiaRsPoint::from(r.offset) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_vf_view_difference(creation_matrix: *const Matrix,
    position_matrix: *const Matrix,) -> Matrix {
    if creation_matrix.is_null() || position_matrix.is_null() { return Matrix::identity(); }
    vertex_filler::view_difference(&*creation_matrix, &*position_matrix)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_vf_device_rect_and_check_transform(can_draw_direct: bool,
    creation_matrix: *const Matrix, creation_bounds: Rect, position_matrix: *const Matrix,
) -> DeviceRectTransformResult {
    if creation_matrix.is_null() || position_matrix.is_null() {
        return DeviceRectTransformResult { is_direct: false, device_rect: Rect::make_empty() };
    }
    vertex_filler::device_rect_and_check_transform(can_draw_direct, &*creation_matrix, creation_bounds, &*position_matrix)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_vf_bounds_and_device_matrix(can_draw_direct: bool,
    creation_matrix: *const Matrix, creation_bounds: Rect, local_to_device: *const Matrix, draw_origin: SkiaRsPoint,
    support_bilerp_atlas: bool,) -> BoundsAndDeviceMatrixResult {
    if creation_matrix.is_null() || local_to_device.is_null() {
        return BoundsAndDeviceMatrixResult { bounds: Rect::make_empty(), device_matrix: Matrix::identity() };
    }
    vertex_filler::bounds_and_device_matrix(can_draw_direct, &*creation_matrix, creation_bounds, &*local_to_device,
        Point::from(draw_origin), support_bilerp_atlas,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_glyph_vector_validate_deserial(glyph_count: i32, glyph_bytes_size: usize,
    buffer_available: usize,) -> bool {
    glyph_vector::validate_glyph_vector_deserial(glyph_count, glyph_bytes_size, buffer_available)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_strike_cache_purge_plan(total_memory_used: usize, cache_size_limit: usize,
    min_bytes_needed: usize, cache_count: i32, cache_count_limit: i32,) -> StrikePurgePlan {
    strike_cache::compute_purge_plan(total_memory_used, cache_size_limit, min_bytes_needed, cache_count, cache_count_limit)
}

// SubRunContainer
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_valid_glyph_position(x: f32, y: f32) -> bool {
    sub_run_container::valid_glyph_position(Point::new(x, y))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_valid_creation_matrix(m: *const Matrix) -> bool {
    !m.is_null() && sub_run_container::valid_creation_matrix(&*m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_valid_direct_creation_matrix(m: *const Matrix) -> bool {
    !m.is_null() && sub_run_container::valid_direct_creation_matrix(&*m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_sanitize_alloc_size_hint(hint: i32) -> i32 {
    sub_run_container::sanitize_alloc_size_hint(hint)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_estimate_alloc_size(total_glyph_count: usize, run_count: usize,
    align_of_direct_subrun: usize, align_of_point: usize, sizeof_direct_subrun: usize,
    sizeof_subrun_container: usize, sizeof_glyph_vector: usize, max_align: usize, glyph_bytes_size: usize,
) -> usize {
    sub_run_container::estimate_alloc_size(total_glyph_count, run_count, align_of_direct_subrun, align_of_point,
        sizeof_direct_subrun, sizeof_subrun_container, sizeof_glyph_vector, max_align, glyph_bytes_size,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_validate_points_count(glyph_count: u32) -> bool {
    sub_run_container::validate_points_count(glyph_count)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_validate_glyph_positions(pts: *const SkiaRsPoint, count: usize) -> bool {
    count == 0 || (!pts.is_null() && sub_run_container::validate_glyph_positions(slice::from_raw_parts(pts as *const Point, count)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_validate_direct_positions(pts: *const SkiaRsPoint, count: usize) -> bool {
    count == 0 || (!pts.is_null() && sub_run_container::validate_direct_positions(slice::from_raw_parts(pts as *const Point, count)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_validate_vf_header(mask_format_raw: i32, can_draw_direct: bool,
    action_type: u8, creation_matrix: *const Matrix,) -> bool {
    !creation_matrix.is_null()
        && sub_run_container::validate_vertex_filler_header(mask_format_raw, can_draw_direct, action_type, &*creation_matrix)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_reconstruct_safe_bounds(left_tops: *const SkiaRsPoint,
    digest_bounds: *const FfiGlyphRect, count: usize, inset: i32, out_rect: *mut Rect,) -> bool {
    if out_rect.is_null() { return false; }
    if count == 0 {
        *out_rect = Rect::make_empty();
        return true;
    }
    if left_tops.is_null() || digest_bounds.is_null() { return false; }
    match sub_run_container::reconstruct_safe_bounds(slice::from_raw_parts(left_tops as *const Point, count),
        slice::from_raw_parts(digest_bounds as *const GlyphRect, count), inset,) {
        Some(r) => { *out_rect = r; true }
        None => false, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_partition_multi_mask_format(formats: *const u8, count: usize,
    out_runs: *mut FfiMaskFormatRun, out_cap: usize,) -> usize {
    if formats.is_null() || count == 0 { return 0; }
    let runs = sub_run_container::partition_multi_mask_format(slice::from_raw_parts(formats, count));
    if !out_runs.is_null() && out_cap > 0 {
        let n = runs.len().min(out_cap);
        slice::from_raw_parts_mut(out_runs as *mut MaskFormatRun, n).copy_from_slice(&runs[..n]);
    }
    runs.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_validate_subrun_stream_tag(raw_tag: i32, sdf_text_disabled: bool) -> i32 {
    sub_run_container::validate_sub_run_stream_tag(raw_tag, sdf_text_disabled).map_or(0, |t| t as i32)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_has_some_aa(edging: u8) -> bool {
    sub_run_container::has_some_antialiasing(edging)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_can_enter_atlas_mask_path(paint_style: u8, stroke_width: f32,
    approximate_device_text_size: f32, max_mask_size: f32,) -> bool {
    sub_run_container::can_enter_atlas_mask_path(paint_style, stroke_width, approximate_device_text_size, max_mask_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_compute_sdft_creation_matrix(strike_to_source_scale: f32,
    matrix_range_is_valid: bool,) -> SdftCreationMatrixResult {
    sub_run_container::compute_sdft_creation_matrix(strike_to_source_scale, matrix_range_is_valid)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_condition_perspective_matrix(position_matrix: *const Matrix,
    source_bounds_center: SkiaRsPoint,) -> Matrix {
    if position_matrix.is_null() { return Matrix::identity(); }
    sub_run_container::condition_perspective_creation_matrix(&*position_matrix, Point::from(source_bounds_center))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_reduce_creation_matrix_for_atlas(creation_matrix: *mut Matrix,
    max_dimension: f32,) -> bool {
    !creation_matrix.is_null() && sub_run_container::reduce_creation_matrix_for_atlas(&mut *creation_matrix, max_dimension)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_path_submit_needs_exact_ctm(has_shader: bool, has_path_effect: bool,
    is_fill_or_hairline: bool, has_non_blur_mask_filter: bool,) -> bool {
    sub_run_container::path_submit_needs_exact_ctm(has_shader, has_path_effect, is_fill_or_hairline, has_non_blur_mask_filter)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_compute_strike_to_source_matrix(strike_to_source_scale: f32,
    draw_origin: SkiaRsPoint,) -> Matrix {
    sub_run_container::compute_strike_to_source_matrix(strike_to_source_scale, Point::from(draw_origin))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_scale_dash_intervals(src_intervals: *const f32, count: usize, phase: f32,
    strike_to_source_scale: f32, dst_intervals: *mut f32,) -> f32 {
    if src_intervals.is_null() || dst_intervals.is_null() || count == 0 { return phase / strike_to_source_scale; }
    sub_run_container::scale_dash_intervals(slice::from_raw_parts(src_intervals, count), phase,
        strike_to_source_scale, slice::from_raw_parts_mut(dst_intervals, count),)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_direct_mask_rounding_matrix(position_matrix: *const Matrix,
    half_sample_freq: SkiaRsPoint,) -> Matrix {
    if position_matrix.is_null() { return Matrix::identity(); }
    sub_run_container::direct_mask_rounding_matrix(&*position_matrix, Point::from(half_sample_freq))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_prepare_direct_mask_pre_step(glyph_id: u16, pos: SkiaRsPoint,
    position_matrix_with_rounding: *const Matrix, ignore_position_field_mask: IPoint,) -> FfiDirectMaskPreStep {
    if position_matrix_with_rounding.is_null() {
        return FfiDirectMaskPreStep { status: 0, packed_glyph_id: 0, mapped_pos: SkiaRsPoint::default() };
    }
    let r = sub_run_container::prepare_direct_mask_pre_step(glyph_id, Point::from(pos),
        &*position_matrix_with_rounding, ignore_position_field_mask,);
    FfiDirectMaskPreStep { status: r.status, packed_glyph_id: r.packed_glyph_id, mapped_pos: SkiaRsPoint::from(r.mapped_pos) }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_prepare_direct_mask_post_step(action: u8, digest_bounds: FfiGlyphRect,
    mapped_pos: SkiaRsPoint, bounding_rect: FfiGlyphRect,) -> FfiGlyphPrepPostStep {
    let r = sub_run_container::prepare_direct_mask_post_step(action, GlyphRect { data: digest_bounds.data },
        Point::from(mapped_pos), GlyphRect { data: bounding_rect.data },);
    FfiGlyphPrepPostStep {
        outcome: r.outcome, left_top: SkiaRsPoint::from(r.left_top),
        updated_bounding_rect: FfiGlyphRect { data: r.updated_bounding_rect.data }, }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_prepare_transformed_post_step(action: u8, digest_bounds: FfiGlyphRect,
    inset: i32, creation_matrix: *const Matrix, pos: SkiaRsPoint, bounding_rect: FfiGlyphRect,
) -> FfiGlyphPrepPostStep {
    if creation_matrix.is_null() {
        return FfiGlyphPrepPostStep {
            outcome: 0, left_top: SkiaRsPoint::default(), updated_bounding_rect: bounding_rect, };
    }
    let r = sub_run_container::prepare_transformed_glyph_post_step(action, GlyphRect { data: digest_bounds.data },
        inset, &*creation_matrix, Point::from(pos), GlyphRect { data: bounding_rect.data },);
    FfiGlyphPrepPostStep {
        outcome: r.outcome, left_top: SkiaRsPoint::from(r.left_top),
        updated_bounding_rect: FfiGlyphRect { data: r.updated_bounding_rect.data }, }
}

// Slug, TextBlob, Coordinator
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_slug_valid_bounds_and_origin(source_bounds: Rect, origin: SkiaRsPoint) -> bool {
    slug::valid_bounds_and_origin(source_bounds, Point::from(origin))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_slug_validate_make(view_matrix: *const Matrix, source_bounds: Rect,
    origin: SkiaRsPoint,) -> SlugMakeValidation {
    if view_matrix.is_null() {
        return SlugMakeValidation { valid: false, position_matrix: Matrix::identity() };
    }
    slug::validate_make_slug(&*view_matrix, source_bounds, Point::from(origin))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_slug_can_draw(initial_position_matrix: *const Matrix,
    draw_matrix: *const Matrix, origin: SkiaRsPoint, has_direct_mask_subruns: bool, support_bilerp_atlas: bool,
) -> bool {
    !initial_position_matrix.is_null()
        && !draw_matrix.is_null()
        && slug::can_draw(&*initial_position_matrix, &*draw_matrix, Point::from(origin), has_direct_mask_subruns,
            support_bilerp_atlas,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_blob_compute_canonical_color(luminance_color: u32, lcd: bool) -> u32 {
    text_blob::compute_canonical_color(luminance_color, lcd)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_blob_can_cache(glyph_run_list_can_cache: bool, has_path_effect: bool,
    has_mask_filter: bool, mask_filter_is_blur: bool,) -> bool {
    text_blob::can_cache_blob(glyph_run_list_can_cache, has_path_effect, has_mask_filter, mask_filter_is_blur)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_blob_make_key_position_matrix(draw_matrix: *const Matrix,
    has_some_direct_subruns: bool,) -> Matrix {
    if draw_matrix.is_null() { return Matrix::identity(); }
    text_blob::make_key_position_matrix(&*draw_matrix, has_some_direct_subruns)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_blob_keys_equal(a: *const FfiTextBlobKey, b: *const FfiTextBlobKey) -> bool {
    !a.is_null() && !b.is_null() && (*(a as *const TextBlobKey)).equals(&*(b as *const TextBlobKey))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_blob_can_reuse_preamble(subruns_empty: bool,
    initial_position: *const Matrix, position_matrix: *const Matrix, key_canonical_color: u32,
    initial_luminance: u32, paint_luminance: u32,) -> bool {
    !initial_position.is_null()
        && !position_matrix.is_null()
        && text_blob::can_reuse_preamble(subruns_empty, &*initial_position, &*position_matrix, key_canonical_color,
            initial_luminance, paint_luminance,)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_coordinator_should_post_purge(msg_context_id: u32, bus_unique_id: u32) -> bool {
    text_blob_redraw_coordinator::should_post_purge_message(msg_context_id, bus_unique_id)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_coordinator_position_matrix(view_matrix: *const Matrix,
    origin: SkiaRsPoint,) -> Matrix {
    if view_matrix.is_null() { return Matrix::identity(); }
    text_blob_redraw_coordinator::compute_position_matrix(&*view_matrix, Point::from(origin))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_coordinator_should_evict_lru(current_size: usize, size_budget: usize,
    lru_blob_token: usize, protected_blob_token: usize,) -> bool {
    text_blob_redraw_coordinator::should_evict_lru_blob(current_size, size_budget, lru_blob_token, protected_blob_token)
}

// SkChromeRemoteGlyphCache
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_analysis_control(platform: u8, dft_support: bool,
    use_device_independent_fonts: bool, dft_persp_support: bool,) -> SubRunControlParams {
    let plat = match platform {
        1 => RemoteCachePlatform::Android, 2 => RemoteCachePlatform::Mac, _ => RemoteCachePlatform::Default, };
    remote_glyph_cache::analysis_canvas_sub_run_control(plat, dft_support, use_device_independent_fonts, dft_persp_support)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_tracker_new() -> *mut StrikeServerTracker {
    Box::into_raw(Box::new(StrikeServerTracker::new()))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_tracker_free(ptr: *mut StrikeServerTracker) {
    if !ptr.is_null() { drop(Box::from_raw(ptr)); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_set_max_entries(ptr: *mut StrikeServerTracker, count: usize) {
    if let Some(t) = ptr.as_mut() { t.set_max_entries(count); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_register_typeface(ptr: *mut StrikeServerTracker, typeface_id: u32) -> bool {
    ptr.as_mut().map_or(false, |t| t.register_typeface(typeface_id))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_mark_pending(ptr: *mut StrikeServerTracker, strike_token: usize) {
    if let Some(t) = ptr.as_mut() { t.mark_strike_to_send(strike_token); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_is_pending(ptr: *const StrikeServerTracker, strike_token: usize) -> bool {
    ptr.as_ref().map_or(false, |t| t.is_strike_pending(strike_token))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_clear_pending(ptr: *mut StrikeServerTracker) {
    if let Some(t) = ptr.as_mut() { t.clear_pending_strikes(); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_is_over_max_entries(ptr: *const StrikeServerTracker, current_map_size: usize) -> bool {
    ptr.as_ref().map_or(false, |t| t.is_over_max_entries(current_map_size))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_server_should_evict(ptr: *const StrikeServerTracker,
    current_map_size: usize, strike_token: usize, handle_is_deleted: bool,) -> bool {
    ptr.as_ref().map_or(false, |t| t.should_evict_deleted_entry(current_map_size, strike_token, handle_is_deleted))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_has_data_to_write(strikes_with_pending_glyphs: usize, typefaces_to_send: usize) -> bool {
    remote_glyph_cache::has_strike_data_to_write(strikes_with_pending_glyphs, typefaces_to_send)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_read_state_new(memory_size: usize) -> *mut StrikeDataReadState {
    Box::into_raw(Box::new(StrikeDataReadState::new(memory_size)))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_read_state_free(ptr: *mut StrikeDataReadState) {
    if !ptr.is_null() { drop(Box::from_raw(ptr)); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_read_state_set_typeface(ptr: *mut StrikeDataReadState, idx: i32) {
    if let Some(s) = ptr.as_mut() { s.set_cur_typeface(idx); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_read_state_set_strike(ptr: *mut StrikeDataReadState, idx: i32) {
    if let Some(s) = ptr.as_mut() { s.set_cur_strike(idx); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_read_state_validate_u32(ptr: *mut StrikeDataReadState, value: u32,
    buf_valid: bool, err_code: u8,) -> bool {
    let Some(s) = ptr.as_mut() else { return false };
    let err = match err_code {
        2 => WireReadError::InvalidServerTypefaceId, 3 => WireReadError::InvalidDiscardableHandleId,
        _ => WireReadError::InvalidServerDescriptor, };
    s.validate_u32_field(value, buf_valid, err)
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_read_state_validate_bool(ptr: *mut StrikeDataReadState,
    value: bool, buf_valid: bool,) -> bool {
    ptr.as_mut().map_or(false, |s| s.validate_bool_field(value, buf_valid, WireReadError::InvalidFontMetricsFlag))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_read_state_validate_new_strike_metrics(
    ptr: *mut StrikeDataReadState, font_metrics_initialized: bool,) -> bool {
    ptr.as_mut().map_or(false, |s| s.validate_new_strike_has_metrics(font_metrics_initialized))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_read_state_build_failure(ptr: *mut StrikeDataReadState,
    bytes_read: usize,) -> ReadFailureData {
    let Some(st) = ptr.as_mut() else {
        return ReadFailureData { memory_size: 0, bytes_read, typeface_size: 0, strike_count: 0, glyph_images_count: 0, glyph_paths_count: 0 };
    };
    st.fail(st.last_error(), bytes_read)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_tf_map_new() -> *mut TypefaceIdTranslationMap {
    Box::into_raw(Box::new(TypefaceIdTranslationMap::new()))
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_tf_map_free(ptr: *mut TypefaceIdTranslationMap) {
    if !ptr.is_null() { drop(Box::from_raw(ptr)); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_tf_map_insert(ptr: *mut TypefaceIdTranslationMap, server_id: u32,
    client_id: u32,) {
    if let Some(m) = ptr.as_mut() { m.insert(server_id, client_id); }
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_gpu_text_remote_tf_map_translate(ptr: *const TypefaceIdTranslationMap,
    server_id: u32, out_client_id: *mut u32,) -> bool {
    let Some(cid) = ptr.as_ref().and_then(|m| m.translate(server_id)) else { return false };
    if !out_client_id.is_null() { *out_client_id = cid; }
    true
}
