//! C++/Rust FFI exports for Phase 4B Module P4.22 (`skia-rs-graphite-render`).

use core::ffi::{c_char, c_void, CStr};
use core::slice;

use skia_rs_graphite_render::mesh_vertices::{self, MeshAttrSlice};
use skia_rs_graphite_render::renderer::{self, CapsStrategyInfo, ScissorQuery};
use skia_rs_graphite_render::shapes::{
    self, AnalyticRRectGeomKind, AnalyticRRectInput, CircularArcInput,
};
use skia_rs_graphite_render::types::{
    get_coverage, FloatRect, IRect, Layout, MaskFormat, MeshAttrType, MeshMode, PaintCap,
    PathRendererStrategy, PixelGeometry, RenderStepId, SamplerBindingRequirements, SkSLType,
    VertexAttribType, VertexMode,
};
use skia_rs_graphite_render::{sksl, tess, text};

pub type FfiStringSink = extern "C" fn(data: *const u8, len: usize, ctx: *mut c_void);
pub type FfiEmitVertsSink =
    extern "C" fn(bytes: *const u8, byte_len: usize, vertex_count: usize, ctx: *mut c_void);
pub type FfiEmitPatchesSink = extern "C" fn(
    bytes: *const u8, byte_len: usize, patch_count: u32, vertex_count: u32, ctx: *mut c_void,
);

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiFloat2 { pub v: [f32; 2] }
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiFloat4 { pub v: [f32; 4] }
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiU32x4 { pub v: [u32; 4] }

#[inline]
fn send_str(s: &str, sink: FfiStringSink, ctx: *mut c_void) { sink(s.as_ptr(), s.len(), ctx); }

#[inline]
unsafe fn read_m44(ptr: *const f32) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    if !ptr.is_null() { out.copy_from_slice(slice::from_raw_parts(ptr, 16)); }
    out
}

#[inline]
unsafe fn slice_or_empty<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 { &[] } else { slice::from_raw_parts(ptr, len) }
}

unsafe fn send_textures_sksl(
    separate: bool, set_idx: i32, next_binding_index: *mut i32,
    sink: FfiStringSink, ctx: *mut c_void,
    f: fn(SamplerBindingRequirements, &mut i32) -> String,
) {
    let reqs = SamplerBindingRequirements { separate_texture_and_sampler_binding: separate, texture_sampler_set_idx: set_idx };
    let mut idx = if next_binding_index.is_null() { 0 } else { *next_binding_index };
    let s = f(reqs, &mut idx);
    if !next_binding_index.is_null() { *next_binding_index = idx; }
    send_str(&s, sink, ctx);
}

unsafe fn collect_cstrs<'a>(ptrs: *const *const c_char, count: usize) -> Vec<&'a str> {
    slice_or_empty(ptrs, count)
        .iter()
        .filter(|p| !p.is_null())
        .filter_map(|&p| CStr::from_ptr(p).to_str().ok())
        .collect()
}

// ============================================================================
// 1. Renderer, RenderStep & RendererProvider
// ============================================================================

#[repr(C)]
pub struct FfiUniformDesc { pub ty: u8, pub count: i32 }

#[repr(C)]
#[derive(Default)]
pub struct FfiRenderStepLayoutMetrics {
    pub storage_buffer_stages: u8,
    pub uniform_alignment: i32,
    pub static_data_stride: usize,
    pub append_data_stride: usize,
    pub storage_uniform_stride: usize,
    pub storage_uniform_alignment: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_step_layout_metrics(
    layout: u8,
    flags: u32,
    uniforms: *const FfiUniformDesc,
    uniform_count: usize,
    static_attr_types: *const u8,
    static_attr_count: usize,
    append_attr_types: *const u8,
    append_attr_count: usize,
    storage_uniforms: *const FfiUniformDesc,
    storage_uniform_count: usize,
) -> FfiRenderStepLayoutMetrics {
    let to_u = |p, n| -> Vec<_> {
        slice_or_empty(p, n).iter().map(|u: &FfiUniformDesc| (SkSLType::from_u8(u.ty).unwrap_or(SkSLType::Void), u.count)).collect()
    };
    let to_a = |p, n| -> Vec<_> {
        slice_or_empty(p, n).iter().map(|&t| VertexAttribType::from_u8(t).unwrap_or(VertexAttribType::Float)).collect()
    };
    let m = renderer::compute_render_step_layout_metrics(
        Layout::from_u8(layout).unwrap_or(Layout::Invalid), flags,
        &to_u(uniforms, uniform_count), &to_a(static_attr_types, static_attr_count),
        &to_a(append_attr_types, append_attr_count), &to_u(storage_uniforms, storage_uniform_count),
    );
    FfiRenderStepLayoutMetrics {
        storage_buffer_stages: m.storage_buffer_stages,
        uniform_alignment: m.uniform_alignment,
        static_data_stride: m.static_data_stride,
        append_data_stride: m.append_data_stride,
        storage_uniform_stride: m.storage_uniform_stride,
        storage_uniform_alignment: m.storage_uniform_alignment,
    }
}

#[repr(C)]
pub struct FfiScissorQuery {
    pub flags: u32,
    pub reads_dst: bool,
    pub is_inverted_shape: bool,
    pub params_scissor: [i32; 4],
    pub draw_bounds: [f32; 4],
    pub transformed_shape_bounds: [f32; 4],
    pub current_scissor: [i32; 4],
    pub device_bounds: [i32; 4],
    pub dst_copy_bounds: [i32; 4],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_step_get_scissor(
    q: *const FfiScissorQuery, out_rect: *mut [i32; 4],
) -> bool {
    if q.is_null() { return false; }
    let q = &*q;
    let ir = |a: [i32; 4]| IRect::new(a[0], a[1], a[2], a[3]);
    let fr = |a: [f32; 4]| FloatRect::new(a[0], a[1], a[2], a[3]);
    let query = ScissorQuery {
        flags: q.flags, reads_dst: q.reads_dst, is_inverted_shape: q.is_inverted_shape,
        params_scissor: ir(q.params_scissor), draw_bounds: fr(q.draw_bounds),
        transformed_shape_bounds: fr(q.transformed_shape_bounds), current_scissor: ir(q.current_scissor),
        device_bounds: ir(q.device_bounds), dst_copy_bounds: ir(q.dst_copy_bounds),
    };
    if let Some(r) = renderer::compute_render_step_scissor(&query) {
        if !out_rect.is_null() { *out_rect = [r.left, r.top, r.right, r.bottom]; }
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_step_get_coverage(flags: u32) -> u32 { get_coverage(flags) as u32 }

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_step_name(id: u32) -> *const c_char {
    RenderStepId::from_u32(id).unwrap_or(RenderStepId::Invalid).name_nul().as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_step_is_valid_id(id: u32) -> bool { RenderStepId::is_valid_id(id) }

#[repr(C)]
pub struct FfiCapsStrategyInfo {
    pub min_path_size_for_msaa: i32,
    pub avoid_msaa: bool,
    pub compute_support: bool,
    pub vello_enabled: bool,
    pub sparse_strips_enabled: bool,
}

impl FfiCapsStrategyInfo {
    fn to_rs(&self) -> CapsStrategyInfo {
        CapsStrategyInfo {
            min_path_size_for_msaa: self.min_path_size_for_msaa,
            avoid_msaa: self.avoid_msaa,
            compute_support: self.compute_support,
            vello_enabled: self.vello_enabled,
            sparse_strips_enabled: self.sparse_strips_enabled,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_provider_is_supported(
    strategy: u32, caps: *const FfiCapsStrategyInfo,
) -> bool {
    let Some(strat) = PathRendererStrategy::from_u32(strategy) else { return false; };
    !caps.is_null() && renderer::is_path_renderer_strategy_supported(strat, &(*caps).to_rs())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_provider_choose_strategy(
    caps: *const FfiCapsStrategyInfo, has_requested: bool, requested_strategy: u32,
) -> u32 {
    if caps.is_null() { return PathRendererStrategy::RasterAtlas as u32; }
    let req = has_requested.then(|| PathRendererStrategy::from_u32(requested_strategy)).flatten();
    renderer::choose_path_renderer_strategy(&(*caps).to_rs(), req) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_provider_select_layout(
    use_storage_buffers: bool, storage_layout: u8, uniform_layout: u8,
) -> u8 {
    renderer::select_renderer_layout(
        use_storage_buffers,
        Layout::from_u8(storage_layout).unwrap_or(Layout::Invalid),
        Layout::from_u8(uniform_layout).unwrap_or(Layout::Invalid),
    ) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_provider_strategy_uses_vello(strategy: u32) -> bool {
    PathRendererStrategy::from_u32(strategy).is_some_and(renderer::strategy_uses_vello)
}

// ============================================================================
// 2. SkSL Codegen
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_blur_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::ANALYTIC_BLUR_VERTEX_SKSL, sink, ctx);
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_blur_textures_sksl(
    separate: bool, set_idx: i32, next_binding_index: *mut i32, sink: FfiStringSink, ctx: *mut c_void,
) { send_textures_sksl(separate, set_idx, next_binding_index, sink, ctx, sksl::analytic_blur_textures_and_samplers_sksl); }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_blur_fragment_coverage_sksl() -> *const c_char {
    sksl::ANALYTIC_BLUR_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::ANALYTIC_RRECT_BLUR_VERTEX_SKSL, sink, ctx);
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_textures_sksl(
    separate: bool, set_idx: i32, next_binding_index: *mut i32, sink: FfiStringSink, ctx: *mut c_void,
) { send_textures_sksl(separate, set_idx, next_binding_index, sink, ctx, sksl::analytic_rrect_blur_textures_and_samplers_sksl); }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_fragment_coverage_sksl() -> *const c_char {
    sksl::ANALYTIC_RRECT_BLUR_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_rrect_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::ANALYTIC_RRECT_VERTEX_SKSL, sink, ctx);
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_rrect_fragment_coverage_sksl() -> *const c_char {
    sksl::ANALYTIC_RRECT_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::BITMAP_TEXT_VERTEX_SKSL, sink, ctx);
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_bitmap_text_textures_sksl(
    separate: bool, set_idx: i32, next_binding_index: *mut i32, sink: FfiStringSink, ctx: *mut c_void,
) { send_textures_sksl(separate, set_idx, next_binding_index, sink, ctx, sksl::bitmap_text_textures_and_samplers_sksl); }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_fragment_color_sksl(
    disable_flat_interp: bool, sink: FfiStringSink, ctx: *mut c_void,
) { send_str(sksl::bitmap_text_fragment_color_sksl(disable_flat_interp), sink, ctx); }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_fragment_coverage_sksl(disable_flat_interp: bool) -> *const c_char {
    sksl::bitmap_text_fragment_coverage_sksl_nul(disable_flat_interp).as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_circular_arc_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::CIRCULAR_ARC_VERTEX_SKSL, sink, ctx);
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_circular_arc_fragment_coverage_sksl() -> *const c_char {
    sksl::CIRCULAR_ARC_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_cover_bounds_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::COVER_BOUNDS_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_coverage_mask_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::COVERAGE_MASK_VERTEX_SKSL, sink, ctx);
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_coverage_mask_textures_sksl(
    separate: bool, set_idx: i32, next_binding_index: *mut i32, sink: FfiStringSink, ctx: *mut c_void,
) { send_textures_sksl(separate, set_idx, next_binding_index, sink, ctx, sksl::coverage_mask_textures_and_samplers_sksl); }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_coverage_mask_fragment_coverage_sksl() -> *const c_char {
    sksl::COVERAGE_MASK_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_mesh_vertex_sksl(
    attr_names: *const *const c_char, attr_count: usize,
    varying_names: *const *const c_char, varying_count: usize,
    sink: FfiStringSink, ctx: *mut c_void,
) {
    let (a, v) = (collect_cstrs(attr_names, attr_count), collect_cstrs(varying_names, varying_count));
    send_str(&sksl::mesh_vertex_sksl(&a, &v), sink, ctx);
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_mesh_fragment_color_sksl(
    varying_names: *const *const c_char, varying_count: usize,
    has_colors: bool, needs_color_conversion: bool,
    sink: FfiStringSink, ctx: *mut c_void,
) {
    let v = collect_cstrs(varying_names, varying_count);
    send_str(&sksl::mesh_fragment_color_sksl(&v, has_colors, needs_color_conversion), sink, ctx);
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_mesh_fs_local_coords_var() -> *const c_char {
    sksl::MESH_FS_LOCAL_COORDS_NAME_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_middle_out_fan_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::MIDDLE_OUT_FAN_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::PER_EDGE_AA_QUAD_VERTEX_SKSL, sink, ctx);
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_fragment_coverage_sksl() -> *const c_char {
    sksl::PER_EDGE_AA_QUAD_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_vertex_sksl(sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::SDF_TEXT_VERTEX_SKSL, sink, ctx);
}
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_sdf_text_textures_sksl(
    separate: bool, set_idx: i32, next_binding_index: *mut i32, sink: FfiStringSink, ctx: *mut c_void,
) { send_textures_sksl(separate, set_idx, next_binding_index, sink, ctx, sksl::sdf_text_textures_and_samplers_sksl); }
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_fragment_coverage_sksl() -> *const c_char {
    sksl::SDF_TEXT_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_lcd_fragment_coverage_sksl() -> *const c_char {
    sksl::SDF_TEXT_LCD_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_tess_curves_vertex_sksl(infinity_support: bool, sink: FfiStringSink, ctx: *mut c_void) {
    send_str(&sksl::tessellate_curves_vertex_sksl(infinity_support), sink, ctx);
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_tess_strokes_vertex_sksl(infinity_support: bool, sink: FfiStringSink, ctx: *mut c_void) {
    send_str(&sksl::tessellate_strokes_vertex_sksl(infinity_support), sink, ctx);
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_tess_wedges_vertex_sksl(infinity_support: bool, sink: FfiStringSink, ctx: *mut c_void) {
    send_str(&sksl::tessellate_wedges_vertex_sksl(infinity_support), sink, ctx);
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_vertices_vertex_sksl(has_color: bool, has_tex_coords: bool, sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::vertices_vertex_sksl(has_color, has_tex_coords), sink, ctx);
}
#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_vertices_fragment_color_sksl(has_color: bool, sink: FfiStringSink, ctx: *mut c_void) {
    send_str(sksl::vertices_fragment_color_sksl(has_color), sink, ctx);
}

// ============================================================================
// 3. Shapes / Blurs / Cover / Mask
// ============================================================================

#[repr(C)]
pub struct FfiAnalyticBlurVertex { pub x: f32, pub y: f32, pub ssbo_index: u32 }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_blur_vertices(
    left: f32, top: f32, right: f32, bottom: f32, ssbo_index: u32, out6: *mut FfiAnalyticBlurVertex,
) {
    if out6.is_null() { return; }
    let verts = shapes::analytic_blur_vertices(FloatRect::new(left, top, right, bottom), ssbo_index);
    for (d, v) in slice::from_raw_parts_mut(out6, 6).iter_mut().zip(verts.iter()) {
        *d = FfiAnalyticBlurVertex { x: v.x, y: v.y, ssbo_index: v.ssbo_index };
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_blur_use_linear_filter(shape_type: i32) -> bool {
    shapes::analytic_blur_use_linear_filter(shape_type)
}

#[repr(C)]
pub struct FfiAnalyticRRectBlurVertex { pub grid_and_bevel: [i32; 4], pub cell_id: u32 }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_static_vertices(out104: *mut FfiAnalyticRRectBlurVertex) {
    if out104.is_null() { return; }
    let verts = shapes::analytic_rrect_blur_static_vertices();
    for (d, v) in slice::from_raw_parts_mut(out104, shapes::ANALYTIC_RRECT_BLUR_VERTEX_COUNT).iter_mut().zip(verts.iter()) {
        *d = FfiAnalyticRRectBlurVertex { grid_and_bevel: v.grid_and_bevel, cell_id: v.cell_id };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_static_indices(out162: *mut u16) {
    if !out162.is_null() {
        slice::from_raw_parts_mut(out162, shapes::ANALYTIC_RRECT_BLUR_INDEX_COUNT)
            .copy_from_slice(&shapes::analytic_rrect_blur_static_indices());
    }
}

#[repr(C)]
#[derive(Default)]
pub struct FfiAnalyticRRectBlurInstance {
    pub x_bounds: [f32; 6],
    pub y_bounds: [f32; 6],
    pub corner_safe_bounds: [f32; 4],
    pub can_saturate_edge: u32,
    pub mat: [f32; 9],
    pub depth: f32,
    pub ssbo_index: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_instance(
    rect_ltrb: *const f32, radii8: *const f32, draw_pad_x: f32, draw_pad_y: f32,
    is_circle_blur: bool, m16: *const f32, depth: f32, ssbo_index: u32,
) -> FfiAnalyticRRectBlurInstance {
    if rect_ltrb.is_null() || radii8.is_null() { return FfiAnalyticRRectBlurInstance::default(); }
    let r = slice::from_raw_parts(rect_ltrb, 4);
    let rad = slice::from_raw_parts(radii8, 8);
    let m = read_m44(m16);
    let i = shapes::analytic_rrect_blur_instance(
        FloatRect::new(r[0], r[1], r[2], r[3]),
        [[rad[0], rad[1]], [rad[2], rad[3]], [rad[4], rad[5]], [rad[6], rad[7]]],
        draw_pad_x, draw_pad_y, is_circle_blur, &m, depth, ssbo_index,
    );
    FfiAnalyticRRectBlurInstance {
        x_bounds: i.x_bounds, y_bounds: i.y_bounds, corner_safe_bounds: i.corner_safe_bounds,
        can_saturate_edge: i.can_saturate_edge, mat: i.mat, depth: i.depth, ssbo_index: i.ssbo_index,
    }
}

#[repr(C)]
#[derive(Default)]
pub struct FfiAnalyticRRectBlurUniforms {
    pub do_fast_path: f32,
    pub sqrt_half_over_sigma: [f32; 2],
    pub radii_arr: [[f32; 4]; 2],
    pub blur_radius: [f32; 2],
    pub circle_params: [f32; 2],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_uniforms(
    rect_ltrb: *const f32, radii8: *const f32, local_sigma_x: f32, local_sigma_y: f32,
    is_circle_blur: bool, circle_param_x: f32, circle_param_y: f32,
) -> FfiAnalyticRRectBlurUniforms {
    if rect_ltrb.is_null() || radii8.is_null() { return FfiAnalyticRRectBlurUniforms::default(); }
    let r = slice::from_raw_parts(rect_ltrb, 4);
    let rad = slice::from_raw_parts(radii8, 8);
    let u = shapes::analytic_rrect_blur_uniforms(
        FloatRect::new(r[0], r[1], r[2], r[3]),
        [[rad[0], rad[1]], [rad[2], rad[3]], [rad[4], rad[5]], [rad[6], rad[7]]],
        [local_sigma_x, local_sigma_y], is_circle_blur, [circle_param_x, circle_param_y],
    );
    FfiAnalyticRRectBlurUniforms {
        do_fast_path: u.do_fast_path, sqrt_half_over_sigma: u.sqrt_half_over_sigma,
        radii_arr: u.radii_arr, blur_radius: u.blur_radius, circle_params: u.circle_params,
    }
}

#[repr(C)]
pub struct FfiAnalyticRRectVertex {
    pub corner_id: u32,
    pub position: [f32; 2],
    pub normal: [f32; 2],
    pub normal_scale: f32,
    pub center_weight: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_static_vertices(out36: *mut FfiAnalyticRRectVertex) {
    if out36.is_null() { return; }
    let verts = shapes::analytic_rrect_static_vertices();
    for (d, v) in slice::from_raw_parts_mut(out36, shapes::ANALYTIC_RRECT_VERTEX_COUNT).iter_mut().zip(verts.iter()) {
        *d = FfiAnalyticRRectVertex {
            corner_id: v.corner_id, position: v.position, normal: v.normal,
            normal_scale: v.normal_scale, center_weight: v.center_weight,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_static_indices(out73: *mut u16) {
    if !out73.is_null() {
        slice::from_raw_parts_mut(out73, shapes::ANALYTIC_RRECT_INDEX_COUNT)
            .copy_from_slice(&shapes::analytic_rrect_static_indices());
    }
}

#[repr(C)]
pub struct FfiAnalyticRRectInput {
    pub kind: u32,
    pub is_stroke: bool,
    pub stroke_half_width: f32,
    pub stroke_join_limit: f32,
    pub stroke_cap: u8,
    pub bounds_ltrb: [f32; 4],
    pub local_aa_radius: f32,
    pub x_radii: [f32; 4],
    pub y_radii: [f32; 4],
    pub rrect_is_rect: bool,
    pub line: [f32; 4],
    pub quad_is_rect: bool,
    pub quad_edge_flags: u8,
    pub quad_xs: [f32; 4],
    pub quad_ys: [f32; 4],
    pub m: [f32; 16],
    pub depth: f32,
    pub ssbo_index: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct FfiAnalyticRRectInstance {
    pub x_radii_or_flags: [f32; 4],
    pub radii_or_quad_xs: [f32; 4],
    pub ltrb_or_quad_ys: [f32; 4],
    pub center: [f32; 4],
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_instance(
    inp: *const FfiAnalyticRRectInput,
) -> FfiAnalyticRRectInstance {
    if inp.is_null() { return FfiAnalyticRRectInstance::default(); }
    let i = &*inp;
    let kind = match i.kind {
        0 => AnalyticRRectGeomKind::EdgeAAQuad,
        1 => AnalyticRRectGeomKind::ShapeLine,
        2 => AnalyticRRectGeomKind::ShapeRect,
        _ => AnalyticRRectGeomKind::ShapeRRect,
    };
    let r = shapes::analytic_rrect_instance(&AnalyticRRectInput {
        kind, is_stroke: i.is_stroke, stroke_half_width: i.stroke_half_width,
        stroke_join_limit: i.stroke_join_limit, stroke_cap: PaintCap::from_u8(i.stroke_cap).unwrap_or(PaintCap::Butt),
        bounds: FloatRect::new(i.bounds_ltrb[0], i.bounds_ltrb[1], i.bounds_ltrb[2], i.bounds_ltrb[3]),
        local_aa_radius: i.local_aa_radius, x_radii: i.x_radii, y_radii: i.y_radii,
        rrect_is_rect: i.rrect_is_rect, line: i.line, quad_is_rect: i.quad_is_rect,
        quad_edge_flags: i.quad_edge_flags, quad_xs: i.quad_xs, quad_ys: i.quad_ys,
        m: i.m, depth: i.depth, ssbo_index: i.ssbo_index,
    });
    FfiAnalyticRRectInstance {
        x_radii_or_flags: r.x_radii_or_flags, radii_or_quad_xs: r.radii_or_quad_xs,
        ltrb_or_quad_ys: r.ltrb_or_quad_ys, center: r.center,
        depth: r.depth, ssbo_index: r.ssbo_index, mat: r.mat,
    }
}

#[repr(C)]
pub struct FfiPerEdgeAAQuadVertex { pub corner_id: u32, pub normal: [f32; 2] }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_static_vertices(out16: *mut FfiPerEdgeAAQuadVertex) {
    if out16.is_null() { return; }
    let verts = shapes::per_edge_aa_quad_static_vertices();
    for (d, v) in slice::from_raw_parts_mut(out16, shapes::PER_EDGE_AA_QUAD_VERTEX_COUNT).iter_mut().zip(verts.iter()) {
        *d = FfiPerEdgeAAQuadVertex { corner_id: v.corner_id, normal: v.normal };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_static_indices(out29: *mut u16) {
    if !out29.is_null() {
        slice::from_raw_parts_mut(out29, shapes::PER_EDGE_AA_QUAD_INDEX_COUNT)
            .copy_from_slice(&shapes::per_edge_aa_quad_static_indices());
    }
}

#[repr(C)]
#[derive(Default)]
pub struct FfiPerEdgeAAQuadInstance {
    pub edge_flags: [u8; 4],
    pub quad_xs: [f32; 4],
    pub quad_ys: [f32; 4],
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_instance(
    quad_is_rect: bool, edge_flags_mask: u8, quad_xs: *const f32, quad_ys: *const f32,
    m16: *const f32, depth: f32, ssbo_index: u32,
) -> FfiPerEdgeAAQuadInstance {
    if quad_xs.is_null() || quad_ys.is_null() { return FfiPerEdgeAAQuadInstance::default(); }
    let xs: [f32; 4] = slice::from_raw_parts(quad_xs, 4).try_into().unwrap();
    let ys: [f32; 4] = slice::from_raw_parts(quad_ys, 4).try_into().unwrap();
    let m = read_m44(m16);
    let i = shapes::per_edge_aa_quad_instance(quad_is_rect, edge_flags_mask, xs, ys, &m, depth, ssbo_index);
    FfiPerEdgeAAQuadInstance {
        edge_flags: i.edge_flags, quad_xs: i.quad_xs, quad_ys: i.quad_ys,
        depth: i.depth, ssbo_index: i.ssbo_index, mat: i.mat,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_circular_arc_static_vertices(out18x3: *mut f32) {
    if out18x3.is_null() { return; }
    let verts = shapes::circular_arc_static_vertices();
    let dst = slice::from_raw_parts_mut(out18x3, shapes::CIRCULAR_ARC_VERTEX_COUNT * 3);
    for (i, v) in verts.iter().enumerate() { dst[i * 3..i * 3 + 3].copy_from_slice(v); }
}

#[repr(C)]
pub struct FfiCircularArcInput {
    pub oval_ltrb: [f32; 4],
    pub start_angle_deg: f32,
    pub sweep_angle_deg: f32,
    pub is_wedge: bool,
    pub is_stroke: bool,
    pub stroke_half_width: f32,
    pub stroke_cap: u8,
    pub m: [f32; 16],
    pub max_scale_factor: f32,
    pub depth: f32,
    pub ssbo_index: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct FfiCircularArcInstance {
    pub center_scales: [f32; 4],
    pub radii_and_flags: [f32; 3],
    pub geo_clip_plane: [f32; 3],
    pub frag_clip_plane0: [f32; 3],
    pub frag_clip_plane1: [f32; 3],
    pub in_round_cap_pos: [f32; 4],
    pub in_round_cap_radius: f32,
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_circular_arc_instance(
    inp: *const FfiCircularArcInput,
) -> FfiCircularArcInstance {
    if inp.is_null() { return FfiCircularArcInstance::default(); }
    let i = &*inp;
    let r = shapes::circular_arc_instance(&CircularArcInput {
        oval: FloatRect::new(i.oval_ltrb[0], i.oval_ltrb[1], i.oval_ltrb[2], i.oval_ltrb[3]),
        start_angle_deg: i.start_angle_deg, sweep_angle_deg: i.sweep_angle_deg,
        is_wedge: i.is_wedge, is_stroke: i.is_stroke, stroke_half_width: i.stroke_half_width,
        stroke_cap: PaintCap::from_u8(i.stroke_cap).unwrap_or(PaintCap::Butt),
        m: i.m, max_scale_factor: i.max_scale_factor, depth: i.depth, ssbo_index: i.ssbo_index,
    });
    FfiCircularArcInstance {
        center_scales: r.center_scales, radii_and_flags: r.radii_and_flags,
        geo_clip_plane: r.geo_clip_plane, frag_clip_plane0: r.frag_clip_plane0,
        frag_clip_plane1: r.frag_clip_plane1, in_round_cap_pos: r.in_round_cap_pos,
        in_round_cap_radius: r.in_round_cap_radius, depth: r.depth, ssbo_index: r.ssbo_index, mat: r.mat,
    }
}

#[repr(C)]
#[derive(Default)]
pub struct FfiCoverBoundsInstance { pub bounds: [f32; 4], pub depth: f32, pub ssbo_index: u32, pub mat: [f32; 9] }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_cover_bounds_instance(
    is_inverted_shape: bool, scissor_ltrb: *const i32, styled_bounds_ltrb: *const f32,
    m16: *const f32, depth: f32, ssbo_index: u32,
) -> FfiCoverBoundsInstance {
    if scissor_ltrb.is_null() || styled_bounds_ltrb.is_null() { return FfiCoverBoundsInstance::default(); }
    let sc = slice::from_raw_parts(scissor_ltrb, 4);
    let sb = slice::from_raw_parts(styled_bounds_ltrb, 4);
    let m = read_m44(m16);
    let r = shapes::cover_bounds_instance(
        is_inverted_shape, IRect::new(sc[0], sc[1], sc[2], sc[3]),
        FloatRect::new(sb[0], sb[1], sb[2], sb[3]), &m, depth, ssbo_index,
    );
    FfiCoverBoundsInstance { bounds: r.bounds, depth: r.depth, ssbo_index: r.ssbo_index, mat: r.mat }
}

#[repr(C)]
#[derive(Default)]
pub struct FfiCoverageMaskInstance {
    pub draw_bounds: [f32; 4],
    pub mask_bounds_unorm16: [u16; 4],
    pub device_origin: [f32; 2],
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_coverage_mask_instance(
    mask_to_device_m16: *const f32, mask_bounds_ltrb: *const f32, draw_bounds_ltrb: *const f32,
    inverted: bool, tex_origin_x: i32, tex_origin_y: i32, proxy_w: i32, proxy_h: i32,
    local_to_device_m16: *const f32, depth: f32, ssbo_index: u32,
) -> FfiCoverageMaskInstance {
    if mask_bounds_ltrb.is_null() || draw_bounds_ltrb.is_null() { return FfiCoverageMaskInstance::default(); }
    let (m2d, l2d) = (read_m44(mask_to_device_m16), read_m44(local_to_device_m16));
    let mb = slice::from_raw_parts(mask_bounds_ltrb, 4);
    let db = slice::from_raw_parts(draw_bounds_ltrb, 4);
    let r = shapes::coverage_mask_instance(
        &m2d, FloatRect::new(mb[0], mb[1], mb[2], mb[3]), FloatRect::new(db[0], db[1], db[2], db[3]),
        inverted, [tex_origin_x, tex_origin_y], [proxy_w, proxy_h], &l2d, depth, ssbo_index,
    );
    FfiCoverageMaskInstance {
        draw_bounds: r.draw_bounds, mask_bounds_unorm16: r.mask_bounds_unorm16,
        device_origin: r.device_origin, depth: r.depth, ssbo_index: r.ssbo_index, mat: r.mat,
    }
}

#[repr(C)]
#[derive(Default)]
pub struct FfiCoverageMaskUniforms { pub mask_to_device_remainder_m33: [f32; 9], pub pixel_aligned: bool }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_coverage_mask_uniforms(
    mask_to_device_m16: *const f32, proxy_w: i32, proxy_h: i32,
) -> FfiCoverageMaskUniforms {
    let m2d = read_m44(mask_to_device_m16);
    let r = shapes::coverage_mask_uniforms(&m2d, [proxy_w, proxy_h]);
    FfiCoverageMaskUniforms { mask_to_device_remainder_m33: r.mask_to_device_remainder_m33, pixel_aligned: r.pixel_aligned }
}

// ============================================================================
// 4. Text RenderSteps
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_variant_id(mask_format: i32) -> u32 {
    text::bitmap_text_variant_id(MaskFormat::from_i32(mask_format).unwrap_or(MaskFormat::A8)) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_flags(mask_format: i32) -> u32 {
    text::bitmap_text_flags(MaskFormat::from_i32(mask_format).unwrap_or(MaskFormat::A8))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_text_atlas_dims_inv(width: i32, height: i32) -> FfiFloat2 {
    FfiFloat2 { v: text::text_atlas_dimensions_inv(width, height) }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_text_atlas_proxy_slots(num_proxies: u32) -> FfiU32x4 {
    FfiU32x4 { v: text::text_atlas_proxy_slots(num_proxies) }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_gamma_params(gamma_adjustment: f32, use_gamma_correct: bool) -> FfiFloat2 {
    FfiFloat2 { v: text::sdf_text_gamma_params(gamma_adjustment, use_gamma_correct) }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_lcd_pixel_delta(
    pixel_geom: u32, atlas_width: i32, atlas_height: i32, max_lcd_offset: f32, sdf_text_enabled: bool,
) -> FfiFloat2 {
    FfiFloat2 {
        v: text::sdf_text_lcd_pixel_geometry_delta(
            PixelGeometry::from_u32(pixel_geom), atlas_width, atlas_height, max_lcd_offset, sdf_text_enabled,
        ),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_lcd_gamma_params(
    red_adj: f32, green_adj: f32, blue_adj: f32, use_gamma_correct: bool,
) -> FfiFloat4 {
    FfiFloat4 { v: text::sdf_text_lcd_gamma_params(red_adj, green_adj, blue_adj, use_gamma_correct) }
}

// ============================================================================
// 5. Vertices, Mesh & Tessellation RenderSteps
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_vertices_variant_id(has_color: bool, has_tex_coords: bool) -> u32 {
    mesh_vertices::vertices_variant_id(has_color, has_tex_coords) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_vertices_attr_table_index(has_color: bool, has_tex_coords: bool) -> usize {
    mesh_vertices::vertices_attr_table_index(has_color, has_tex_coords)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_vertices_emit(
    mode: u32, has_color: bool, has_tex_coords: bool,
    positions_xy: *const f32, vertex_count: usize,
    indices: *const u16, index_count: usize,
    colors: *const u32, tex_coords_xy: *const f32,
    ssbo_index: u32, sink: FfiEmitVertsSink, ctx: *mut c_void,
) {
    let Some(v_mode) = VertexMode::from_u32(mode) else { return; };
    let pos = slice_or_empty(positions_xy as *const [f32; 2], vertex_count);
    let idx = (!indices.is_null()).then(|| slice::from_raw_parts(indices, index_count));
    let col = (!colors.is_null() && vertex_count > 0).then(|| slice::from_raw_parts(colors, vertex_count));
    let tc = (!tex_coords_xy.is_null() && vertex_count > 0).then(|| slice::from_raw_parts(tex_coords_xy as *const [f32; 2], vertex_count));
    let e = mesh_vertices::emit_vertices_render_step(v_mode, has_color, has_tex_coords, pos, idx, col, tc, ssbo_index);
    sink(e.bytes.as_ptr(), e.bytes.len(), e.vertex_count, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_mesh_append_stride(
    base_stride: usize, attr_types: *const u32, attr_count: usize,
) -> usize {
    let types: Vec<_> = slice_or_empty(attr_types, attr_count).iter().filter_map(|&t| MeshAttrType::from_u32(t)).collect();
    mesh_vertices::mesh_append_data_stride(base_stride, &types)
}

#[repr(C)]
pub struct FfiMeshAttrSlice { pub offset: usize, pub byte_size: usize }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_mesh_emit(
    mode: u32, vertex_data: *const u8, vertex_data_len: usize, vertex_stride: usize, vertex_count: usize,
    indices: *const u16, index_count: usize, attrs: *const FfiMeshAttrSlice, attr_count: usize,
    ssbo_index: u32, sink: FfiEmitVertsSink, ctx: *mut c_void,
) {
    let m_mode = if mode == 0 { MeshMode::Triangles } else { MeshMode::TriangleStrip };
    let vb = slice_or_empty(vertex_data, vertex_data_len);
    let idx = (!indices.is_null()).then(|| slice::from_raw_parts(indices, index_count));
    let attr_vec: Vec<_> = slice_or_empty(attrs, attr_count).iter()
        .map(|a| MeshAttrSlice { offset: a.offset, byte_size: a.byte_size }).collect();
    let e = mesh_vertices::emit_mesh_render_step(m_mode, vb, vertex_stride, vertex_count, idx, &attr_vec, ssbo_index);
    sink(e.bytes.as_ptr(), e.bytes.len(), e.vertex_count, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_middle_out_fan_emit(
    verbs: *const u8, verb_count: usize, pts_xy: *const f32, pt_count: usize,
    depth: f32, ssbo_index: u32, sink: FfiEmitVertsSink, ctx: *mut c_void,
) {
    let out = tess::tessellate_middle_out_fan(
        slice_or_empty(verbs, verb_count), slice_or_empty(pts_xy as *const [f32; 2], pt_count), depth, ssbo_index,
    );
    sink(out.bytes.as_ptr(), out.bytes.len(), out.vertex_count, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_tess_curves_emit(
    verbs: *const u8, verb_count: usize, pts_xy: *const f32, pt_count: usize,
    weights: *const f32, weight_count: usize, m16: *const f32, max_scale: f32,
    depth: f32, ssbo_index: u32, infinity_support: bool, sink: FfiEmitPatchesSink, ctx: *mut c_void,
) {
    let m = read_m44(m16);
    let out = tess::tessellate_curves(
        slice_or_empty(verbs, verb_count), slice_or_empty(pts_xy as *const [f32; 2], pt_count),
        slice_or_empty(weights, weight_count), &m, max_scale, depth, ssbo_index, infinity_support,
    );
    sink(out.bytes.as_ptr(), out.bytes.len(), out.patch_count, out.vertex_count, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_tess_wedges_emit(
    verbs: *const u8, verb_count: usize, pts_xy: *const f32, pt_count: usize,
    weights: *const f32, weight_count: usize, m16: *const f32, max_scale: f32,
    depth: f32, ssbo_index: u32, infinity_support: bool, sink: FfiEmitPatchesSink, ctx: *mut c_void,
) {
    let m = read_m44(m16);
    let out = tess::tessellate_wedges(
        slice_or_empty(verbs, verb_count), slice_or_empty(pts_xy as *const [f32; 2], pt_count),
        slice_or_empty(weights, weight_count), &m, max_scale, depth, ssbo_index, infinity_support,
    );
    sink(out.bytes.as_ptr(), out.bytes.len(), out.patch_count, out.vertex_count, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_tess_strokes_emit(
    verbs: *const u8, verb_count: usize, pts_xy: *const f32, pt_count: usize,
    weights: *const f32, weight_count: usize, m16: *const f32, max_scale: f32,
    stroke_half_width: f32, stroke_join_limit: f32, stroke_cap: u8,
    depth: f32, ssbo_index: u32, infinity_support: bool, sink: FfiEmitPatchesSink, ctx: *mut c_void,
) {
    let m = read_m44(m16);
    let cap = PaintCap::from_u8(stroke_cap).unwrap_or(PaintCap::Butt);
    let out = tess::tessellate_strokes(
        slice_or_empty(verbs, verb_count), slice_or_empty(pts_xy as *const [f32; 2], pt_count),
        slice_or_empty(weights, weight_count), &m, max_scale,
        stroke_half_width, stroke_join_limit, cap, depth, ssbo_index, infinity_support,
    );
    sink(out.bytes.as_ptr(), out.bytes.len(), out.patch_count, out.vertex_count, ctx);
}

#[repr(C)]
#[derive(Default)]
pub struct FfiTessellateStrokesUniforms { pub affine_matrix: [f32; 4], pub translate: [f32; 2], pub max_scale: f32 }

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_tess_strokes_uniforms(
    m16: *const f32, max_scale: f32,
) -> FfiTessellateStrokesUniforms {
    let m = read_m44(m16);
    let u = tess::tessellate_strokes_uniforms(&m, max_scale);
    FfiTessellateStrokesUniforms { affine_matrix: u.affine_matrix, translate: u.translate, max_scale: u.max_scale }
}
