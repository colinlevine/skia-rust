//! FFI exports for `skia-rs-ganesh-atlas-text` (Phase 4A.11: 8 files in `src/gpu/ganesh/`).

use skia_rs_ganesh_atlas_text::{
    atlas_manager::{self, GlyphPackPlan},
    atlas_text_op::{
        self, ClipCalcResult, CombineCheckInput, FinalizeSetup, MaskType, PreClipSummary,
        SdfParameters, VertexBatchLimits,
    },
    atlas_types::{self, IRect16, PlotUploadPrep, Token},
    draw_op_atlas::{
        self, CompactEviction, CompactPlotMeta, DrawOpAtlasConfig, EvictionDecision,
    },
    dynamic_atlas::{self, DynamicAtlasNode, GrowthStep, RectanizerAlgorithm},
    glyph_data,
    sw_mask_helper::{self, ShapeKind, SwMaskInitPlan, SwMaskPaintConfig},
    text_strike,
};
use skia_rs_geometry::{IPoint, IRect, ISize, Matrix, Point, Rect, Vector};
use skia_rs_gpu_text::GpuMaskFormat;
use std::slice;

// ============================================================================
// GrAtlasTypes (GrPlot)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_plot_join_dirty_and_offset(
    dirty_rect: *mut IRect,
    loc_x: i16,
    loc_y: i16,
    width: i32,
    height: i32,
    offset_x: i16,
    offset_y: i16,
    out_rect16: *mut IRect16,
) {
    if dirty_rect.is_null() || out_rect16.is_null() {
        return;
    }
    *out_rect16 = atlas_types::plot_join_dirty_and_offset_rect(
        &mut *dirty_rect,
        loc_x,
        loc_y,
        width,
        height,
        offset_x,
        offset_y,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_plot_data_byte_offset(
    atlas_x: i32,
    atlas_y: i32,
    offset_x: i16,
    offset_y: i16,
    plot_width: i32,
    plot_height: i32,
    bpp: usize,
    out_offset: *mut usize,
) -> bool {
    if out_offset.is_null() {
        return false;
    }
    match atlas_types::plot_data_byte_offset(
        atlas_x,
        atlas_y,
        offset_x,
        offset_y,
        plot_width,
        plot_height,
        bpp,
    ) {
        Some(off) => {
            *out_offset = off;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_plot_copy_sub_image(
    dst_plot_bytes: *mut u8,
    dst_plot_len: usize,
    dst_byte_offset: usize,
    plot_row_bytes: usize,
    src_image: *const u8,
    src_image_len: usize,
    width: i32,
    height: i32,
    bpp: usize,
    bgra_is_native: bool,
) {
    if dst_plot_bytes.is_null() || src_image.is_null() || width <= 0 || height <= 0 {
        return;
    }
    let dst = slice::from_raw_parts_mut(dst_plot_bytes, dst_plot_len);
    let src = slice::from_raw_parts(src_image, src_image_len);
    atlas_types::plot_copy_sub_image(
        dst,
        dst_byte_offset,
        plot_row_bytes,
        src,
        width,
        height,
        bpp,
        bgra_is_native,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_plot_prepare_for_upload(
    has_data: bool,
    dirty_rect: *mut IRect,
    offset_x: i16,
    offset_y: i16,
    plot_width: i32,
    bpp: usize,
    out_prep: *mut PlotUploadPrep,
) {
    if dirty_rect.is_null() || out_prep.is_null() {
        return;
    }
    let prep = atlas_types::plot_prepare_for_upload(
        has_data,
        *dirty_rect,
        offset_x,
        offset_y,
        plot_width,
        bpp,
    );
    *dirty_rect = prep.aligned_dirty_rect;
    *out_prep = prep;
}

// ============================================================================
// GrDrawOpAtlas & GrDrawOpAtlasConfig
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_config_init(
    max_texture_size: i32,
    max_bytes: usize,
    out: *mut DrawOpAtlasConfig,
) {
    if out.is_null() {
        return;
    }
    *out = DrawOpAtlasConfig::new(max_texture_size, max_bytes);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_config_atlas_dims(
    cfg: *const DrawOpAtlasConfig,
    mask_format: i32,
    out: *mut ISize,
) {
    if cfg.is_null() || out.is_null() {
        return;
    }
    let mf = GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8);
    *out = (*cfg).atlas_dimensions(mf);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_config_plot_dims(
    cfg: *const DrawOpAtlasConfig,
    mask_format: i32,
    out: *mut ISize,
) {
    if cfg.is_null() || out.is_null() {
        return;
    }
    let mf = GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8);
    *out = (*cfg).plot_dimensions(mf);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_validate_locator(
    texture_width: i32,
    texture_height: i32,
    plot_width: i32,
    plot_height: i32,
    plot_index: u32,
    top_left_x: i32,
    top_left_y: i32,
) -> bool {
    draw_op_atlas::validate_atlas_locator(
        texture_width,
        texture_height,
        plot_width,
        plot_height,
        plot_index,
        IPoint {
            x: top_left_x,
            y: top_left_y,
        },
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_compute_num_plots(
    texture_width: i32,
    texture_height: i32,
    plot_width: i32,
    plot_height: i32,
) -> u32 {
    draw_op_atlas::compute_num_plots(texture_width, texture_height, plot_width, plot_height)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_select_eviction(
    num_active_pages: u32,
    max_pages: u32,
    tail_last_use_tokens: *const u64,
    next_flush_token: u64,
    next_draw_token: u64,
    out: *mut EvictionDecision,
) {
    if out.is_null() {
        return;
    }
    let mut tokens = [Token::INVALID; atlas_types::MAX_MULTITEXTURE_PAGES];
    let n = (num_active_pages as usize).min(atlas_types::MAX_MULTITEXTURE_PAGES);
    if !tail_last_use_tokens.is_null() && n > 0 {
        let raw = slice::from_raw_parts(tail_last_use_tokens, n);
        for i in 0..n {
            tokens[i] = Token::new(raw[i]);
        }
    }
    *out = draw_op_atlas::select_eviction_action(
        num_active_pages,
        max_pages,
        &tokens[..n],
        Token::new(next_flush_token),
        Token::new(next_draw_token),
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_compute_compaction(
    num_active_pages: u32,
    num_plots_per_page: u32,
    prev_flush_token: u64,
    start_token: u64,
    flushes_since_last_use: i32,
    plots_in_lru_order: *mut CompactPlotMeta,
    plot_count: usize,
    out_evictions: *mut CompactEviction,
    max_evictions: usize,
    out_eviction_count: *mut usize,
    out_new_flushes_since_last_use: *mut i32,
    out_deactivate_last_page: *mut bool,
) {
    if out_eviction_count.is_null()
        || out_new_flushes_since_last_use.is_null()
        || out_deactivate_last_page.is_null()
    {
        return;
    }
    let plots = if plots_in_lru_order.is_null() || plot_count == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(plots_in_lru_order, plot_count)
    };
    let plan = draw_op_atlas::compute_compaction_plan(
        num_active_pages,
        num_plots_per_page,
        Token::new(prev_flush_token),
        Token::new(start_token),
        flushes_since_last_use,
        plots,
    );
    let count = plan.evictions.len().min(max_evictions);
    if !out_evictions.is_null() && count > 0 {
        let dst = slice::from_raw_parts_mut(out_evictions, count);
        dst.copy_from_slice(&plan.evictions[..count]);
    }
    *out_eviction_count = count;
    *out_new_flushes_since_last_use = plan.new_flushes_since_last_use;
    *out_deactivate_last_page = plan.deactivate_last_page;
}

// ============================================================================
// GrDynamicAtlas
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_dynamic_reset_dims(
    initial_w: i32,
    initial_h: i32,
    max_atlas_size: i32,
    out: *mut ISize,
) {
    if out.is_null() {
        return;
    }
    *out = dynamic_atlas::compute_reset_dims(initial_w, initial_h, max_atlas_size);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_dynamic_next_pow2(value: i32) -> i32 {
    dynamic_atlas::next_pow2(value)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_dynamic_growth_step(
    width: i32,
    height: i32,
    max_atlas_size: i32,
    out: *mut GrowthStep,
) {
    if out.is_null() {
        return;
    }
    *out = dynamic_atlas::compute_growth_step(width, height, max_atlas_size);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_dynamic_node_new(
    algorithm: i32,
    l: i32,
    t: i32,
    r: i32,
    b: i32,
) -> *mut DynamicAtlasNode {
    let algo = RectanizerAlgorithm::from_i32(algorithm);
    Box::into_raw(Box::new(DynamicAtlasNode::new(algo, l, t, r, b)))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_dynamic_node_free(node: *mut DynamicAtlasNode) {
    if !node.is_null() {
        drop(Box::from_raw(node));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_dynamic_node_add_rect(
    node: *mut DynamicAtlasNode,
    w: i32,
    h: i32,
    out_x: *mut i16,
    out_y: *mut i16,
) -> bool {
    if node.is_null() || out_x.is_null() || out_y.is_null() {
        return false;
    }
    match (*node).add_rect(w, h) {
        Some((x, y)) => {
            *out_x = x;
            *out_y = y;
            true
        }
        None => false,
    }
}

// ============================================================================
// GrSWMaskHelper
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_sw_mask_init_plan(
    result_bounds: *const IRect,
    out: *mut SwMaskInitPlan,
) {
    if result_bounds.is_null() || out.is_null() {
        return;
    }
    *out = sw_mask_helper::compute_init_plan(*result_bounds);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_sw_mask_translate_matrix(
    matrix: *const Matrix,
    tx: f32,
    ty: f32,
    out: *mut Matrix,
) {
    if matrix.is_null() || out.is_null() {
        return;
    }
    *out = sw_mask_helper::compute_translated_matrix(&*matrix, Vector::new(tx, ty));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_sw_mask_paint_config(
    aa: bool,
    alpha: u8,
    out: *mut SwMaskPaintConfig,
) {
    if out.is_null() {
        return;
    }
    *out = sw_mask_helper::compute_paint_config(aa, alpha);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_sw_mask_classify_shape(
    shape_kind: u8,
    inverted: bool,
    alpha: u8,
) -> u8 {
    let kind = match shape_kind {
        0 => ShapeKind::Empty,
        1 => ShapeKind::Point,
        2 => ShapeKind::Rect,
        3 => ShapeKind::RRect,
        4 => ShapeKind::Path,
        5 => ShapeKind::Arc,
        6 => ShapeKind::Line,
        _ => ShapeKind::Path,
    };
    sw_mask_helper::classify_shape_draw(kind, inverted, alpha) as u8
}

// ============================================================================
// AtlasTextOp
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_text_op_mask_type(mask_format: i32) -> u32 {
    let mf = GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8);
    MaskType::from_mask_format(mf) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_text_op_position_matrix(
    draw_matrix: *const Matrix,
    origin_x: f32,
    origin_y: f32,
    out: *mut Matrix,
) {
    if draw_matrix.is_null() || out.is_null() {
        return;
    }
    *out = atlas_text_op::position_matrix(&*draw_matrix, Point::new(origin_x, origin_y));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_text_op_calculate_clip(
    pre_clip: *const PreClipSummary,
    device_bounds: *const Rect,
    glyph_bounds: *const Rect,
    out: *mut ClipCalcResult,
) {
    if pre_clip.is_null() || device_bounds.is_null() || glyph_bounds.is_null() || out.is_null() {
        return;
    }
    *out = atlas_text_op::calculate_clip(*pre_clip, *device_bounds, *glyph_bounds);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_text_op_calculate_sdf_params(
    view_diff: *const Matrix,
    pixel_geometry: i32,
    is_linearly_blended: bool,
    use_lcd_text: bool,
    is_anti_aliased: bool,
    out: *mut SdfParameters,
) {
    if view_diff.is_null() || out.is_null() {
        return;
    }
    *out = atlas_text_op::calculate_sdf_parameters(
        &*view_diff,
        pixel_geometry,
        is_linearly_blended,
        use_lcd_text,
        is_anti_aliased,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_text_op_finalize_setup(
    mask_type: u32,
    out: *mut FinalizeSetup,
) {
    if out.is_null() {
        return;
    }
    let mt = MaskType::from_u32(mask_type).unwrap_or(MaskType::GrayscaleCoverage);
    *out = atlas_text_op::compute_finalize_setup(mt);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_text_op_can_combine(
    input: *const CombineCheckInput,
) -> bool {
    if input.is_null() {
        return false;
    }
    atlas_text_op::can_combine_ops(&*input)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_text_op_use_linear_filter(
    needs_glyph_transform: bool,
    atlas_supports_bilerp: bool,
    glyph_src_padding: i32,
) -> bool {
    atlas_text_op::bitmap_text_use_linear_filter(
        needs_glyph_transform,
        atlas_supports_bilerp,
        glyph_src_padding,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_text_op_batch_limits(
    vertex_stride: i32,
    default_buffer_size: i32,
    out: *mut VertexBatchLimits,
) {
    if out.is_null() {
        return;
    }
    *out = atlas_text_op::compute_vertex_batch_limits(vertex_stride, default_buffer_size);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_text_op_max_glyphs_per_draw(
    index_buffer_bytes: usize,
) -> i32 {
    atlas_text_op::compute_max_glyphs_per_draw(index_buffer_bytes)
}

// ============================================================================
// GlyphData
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_glyph_data_vertex_stride(
    mask_format: i32,
    has_perspective: bool,
) -> usize {
    let mf = GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8);
    glyph_data::vertex_stride(mf, has_perspective)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_glyph_data_should_update_gen(
    success: bool,
    begin: i32,
    placed: i32,
    total: i32,
) -> bool {
    glyph_data::should_update_atlas_generation(success, begin, placed, total)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_glyph_data_fill_direct(
    uvs: *const [u16; 4],
    top_lefts: *const Point,
    count: usize,
    mask_format: i32,
    color: u32,
    origin_x: f32,
    origin_y: f32,
    has_clip: bool,
    clip: *const IRect,
    out_bytes: *mut u8,
    out_len: usize,
) {
    if count == 0 || uvs.is_null() || top_lefts.is_null() || out_bytes.is_null() {
        return;
    }
    let uvs_slice = slice::from_raw_parts(uvs, count);
    let tls_slice = slice::from_raw_parts(top_lefts, count);
    let out_slice = slice::from_raw_parts_mut(out_bytes, out_len);
    let mf = GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8);
    let clip_opt = if has_clip && !clip.is_null() {
        Some(*clip)
    } else {
        None
    };
    glyph_data::fill_direct_vertices(
        uvs_slice,
        tls_slice,
        mf,
        color,
        Vector::new(origin_x, origin_y),
        clip_opt,
        out_slice,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_glyph_data_fill_2d(
    uvs: *const [u16; 4],
    top_lefts: *const Point,
    count: usize,
    mask_format: i32,
    color: u32,
    view_diff: *const Matrix,
    out_bytes: *mut u8,
    out_len: usize,
) {
    if count == 0
        || uvs.is_null()
        || top_lefts.is_null()
        || view_diff.is_null()
        || out_bytes.is_null()
    {
        return;
    }
    let uvs_slice = slice::from_raw_parts(uvs, count);
    let tls_slice = slice::from_raw_parts(top_lefts, count);
    let out_slice = slice::from_raw_parts_mut(out_bytes, out_len);
    let mf = GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8);
    glyph_data::fill_transformed_2d_vertices(
        uvs_slice,
        tls_slice,
        mf,
        color,
        &*view_diff,
        out_slice,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_glyph_data_fill_3d(
    uvs: *const [u16; 4],
    top_lefts: *const Point,
    count: usize,
    mask_format: i32,
    color: u32,
    view_diff: *const Matrix,
    out_bytes: *mut u8,
    out_len: usize,
) {
    if count == 0
        || uvs.is_null()
        || top_lefts.is_null()
        || view_diff.is_null()
        || out_bytes.is_null()
    {
        return;
    }
    let uvs_slice = slice::from_raw_parts(uvs, count);
    let tls_slice = slice::from_raw_parts(top_lefts, count);
    let out_slice = slice::from_raw_parts_mut(out_bytes, out_len);
    let mf = GpuMaskFormat::from_i32(mask_format).unwrap_or(GpuMaskFormat::A8);
    glyph_data::fill_transformed_3d_vertices(
        uvs_slice,
        tls_slice,
        mf,
        color,
        &*view_diff,
        out_slice,
    );
}

// ============================================================================
// GrAtlasManager
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_manager_plan_glyph_pack(
    glyph_w: i32,
    glyph_h: i32,
    src_padding: i32,
    is_sdf: bool,
    expected_mask_format: i32,
    out: *mut GlyphPackPlan,
) {
    if out.is_null() {
        return;
    }
    let mf = GpuMaskFormat::from_i32(expected_mask_format).unwrap_or(GpuMaskFormat::A8);
    *out = atlas_manager::plan_glyph_pack(glyph_w, glyph_h, src_padding, is_sdf, mf);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_atlas_manager_pack_padded_glyph(
    src: *const u8,
    src_len: usize,
    glyph_w: i32,
    glyph_h: i32,
    src_row_bytes: usize,
    src_sk_mask_format: u8,
    expected_mask_format: i32,
    plan: *const GlyphPackPlan,
    dst_full: *mut u8,
    dst_full_len: usize,
    bgra_is_native: bool,
) -> bool {
    if src.is_null() || plan.is_null() || dst_full.is_null() {
        return false;
    }
    let src_slice = slice::from_raw_parts(src, src_len);
    let dst_slice = slice::from_raw_parts_mut(dst_full, dst_full_len);
    let mf = GpuMaskFormat::from_i32(expected_mask_format).unwrap_or(GpuMaskFormat::A8);
    atlas_manager::pack_padded_glyph_image(
        src_slice,
        glyph_w,
        glyph_h,
        src_row_bytes,
        src_sk_mask_format,
        mf,
        &*plan,
        dst_slice,
        bgra_is_native,
    )
}

// ============================================================================
// TextStrike
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_atlas_text_strike_hash_key(raw_id: u32) -> u32 {
    text_strike::hash_packed_gpu_glyph_id(raw_id)
}
