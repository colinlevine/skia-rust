//! C++/Rust FFI exports for Phase 4B Module P4.22 (`skia-rs-graphite-render`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to
//! `#![forbid(unsafe_code)]` crate `skia-rs-graphite-render`.

use core::ffi::{c_char, c_void, CStr};
use core::slice;

use skia_rs_graphite_render::mesh_vertices::{
    self, MeshAttrSlice,
};
use skia_rs_graphite_render::renderer::{
    self, CapsStrategyInfo, ScissorQuery,
};
use skia_rs_graphite_render::shapes::{
    self, AnalyticRRectGeomKind, AnalyticRRectInput, CircularArcInput,
};
use skia_rs_graphite_render::sksl;
use skia_rs_graphite_render::tess;
use skia_rs_graphite_render::text;
use skia_rs_graphite_render::types::{
    get_coverage, FloatRect, IRect, Layout, MaskFormat, MeshAttrType, MeshMode, PaintCap,
    PathRendererStrategy, PixelGeometry, RenderStepId, SamplerBindingRequirements, SkSLType,
    VertexAttribType, VertexMode,
};

pub type FfiStringSink = extern "C" fn(data: *const u8, len: usize, ctx: *mut c_void);
pub type FfiEmitVertsSink =
    extern "C" fn(bytes: *const u8, byte_len: usize, vertex_count: usize, ctx: *mut c_void);
pub type FfiEmitPatchesSink = extern "C" fn(
    bytes: *const u8,
    byte_len: usize,
    patch_count: u32,
    vertex_count: u32,
    ctx: *mut c_void,
);

#[inline]
fn send_str(s: &str, sink: FfiStringSink, ctx: *mut c_void) {
    sink(s.as_ptr(), s.len(), ctx);
}

#[inline]
unsafe fn read_m44(ptr: *const f32) -> [f32; 16] {
    let mut out = [0.0_f32; 16];
    if !ptr.is_null() {
        out.copy_from_slice(slice::from_raw_parts(ptr, 16));
    }
    out
}

// ============================================================================
// 1. Renderer & RenderStep (`src/gpu/graphite/Renderer.cpp`)
// ============================================================================

#[repr(C)]
pub struct FfiUniformDesc {
    pub ty: u8,
    pub count: i32,
}

#[repr(C)]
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
    out: *mut FfiRenderStepLayoutMetrics,
) {
    let lay = Layout::from_u8(layout).unwrap_or(Layout::Invalid);

    let mut u_vec = Vec::with_capacity(uniform_count);
    if !uniforms.is_null() && uniform_count > 0 {
        for u in slice::from_raw_parts(uniforms, uniform_count) {
            u_vec.push((SkSLType::from_u8(u.ty).unwrap_or(SkSLType::Void), u.count));
        }
    }

    let mut s_attrs = Vec::with_capacity(static_attr_count);
    if !static_attr_types.is_null() && static_attr_count > 0 {
        for &t in slice::from_raw_parts(static_attr_types, static_attr_count) {
            s_attrs.push(VertexAttribType::from_u8(t).unwrap_or(VertexAttribType::Float));
        }
    }

    let mut a_attrs = Vec::with_capacity(append_attr_count);
    if !append_attr_types.is_null() && append_attr_count > 0 {
        for &t in slice::from_raw_parts(append_attr_types, append_attr_count) {
            a_attrs.push(VertexAttribType::from_u8(t).unwrap_or(VertexAttribType::Float));
        }
    }

    let mut su_vec = Vec::with_capacity(storage_uniform_count);
    if !storage_uniforms.is_null() && storage_uniform_count > 0 {
        for u in slice::from_raw_parts(storage_uniforms, storage_uniform_count) {
            su_vec.push((SkSLType::from_u8(u.ty).unwrap_or(SkSLType::Void), u.count));
        }
    }

    let m = renderer::compute_render_step_layout_metrics(
        lay, flags, &u_vec, &s_attrs, &a_attrs, &su_vec,
    );
    if !out.is_null() {
        *out = FfiRenderStepLayoutMetrics {
            storage_buffer_stages: m.storage_buffer_stages,
            uniform_alignment: m.uniform_alignment,
            static_data_stride: m.static_data_stride,
            append_data_stride: m.append_data_stride,
            storage_uniform_stride: m.storage_uniform_stride,
            storage_uniform_alignment: m.storage_uniform_alignment,
        };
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
    q: *const FfiScissorQuery,
    out_rect: *mut [i32; 4],
) -> bool {
    if q.is_null() {
        return false;
    }
    let q = &*q;
    let query = ScissorQuery {
        flags: q.flags,
        reads_dst: q.reads_dst,
        is_inverted_shape: q.is_inverted_shape,
        params_scissor: IRect::new(
            q.params_scissor[0],
            q.params_scissor[1],
            q.params_scissor[2],
            q.params_scissor[3],
        ),
        draw_bounds: FloatRect::new(
            q.draw_bounds[0],
            q.draw_bounds[1],
            q.draw_bounds[2],
            q.draw_bounds[3],
        ),
        transformed_shape_bounds: FloatRect::new(
            q.transformed_shape_bounds[0],
            q.transformed_shape_bounds[1],
            q.transformed_shape_bounds[2],
            q.transformed_shape_bounds[3],
        ),
        current_scissor: IRect::new(
            q.current_scissor[0],
            q.current_scissor[1],
            q.current_scissor[2],
            q.current_scissor[3],
        ),
        device_bounds: IRect::new(
            q.device_bounds[0],
            q.device_bounds[1],
            q.device_bounds[2],
            q.device_bounds[3],
        ),
        dst_copy_bounds: IRect::new(
            q.dst_copy_bounds[0],
            q.dst_copy_bounds[1],
            q.dst_copy_bounds[2],
            q.dst_copy_bounds[3],
        ),
    };
    if let Some(r) = renderer::compute_render_step_scissor(&query) {
        if !out_rect.is_null() {
            *out_rect = [r.left, r.top, r.right, r.bottom];
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_step_get_coverage(flags: u32) -> u32 {
    get_coverage(flags) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_step_name(id: u32) -> *const c_char {
    let step_id = RenderStepId::from_u32(id).unwrap_or(RenderStepId::Invalid);
    step_id.name_nul().as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_step_is_valid_id(id: u32) -> bool {
    RenderStepId::is_valid_id(id)
}

// ============================================================================
// 2. RendererProvider (`src/gpu/graphite/RendererProvider.cpp`)
// ============================================================================

#[repr(C)]
pub struct FfiCapsStrategyInfo {
    pub min_path_size_for_msaa: i32,
    pub avoid_msaa: bool,
    pub compute_support: bool,
    pub vello_enabled: bool,
    pub sparse_strips_enabled: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_provider_is_supported(
    strategy: u32,
    caps: *const FfiCapsStrategyInfo,
) -> bool {
    let Some(strat) = PathRendererStrategy::from_u32(strategy) else {
        return false;
    };
    if caps.is_null() {
        return false;
    }
    let c = &*caps;
    let info = CapsStrategyInfo {
        min_path_size_for_msaa: c.min_path_size_for_msaa,
        avoid_msaa: c.avoid_msaa,
        compute_support: c.compute_support,
        vello_enabled: c.vello_enabled,
        sparse_strips_enabled: c.sparse_strips_enabled,
    };
    renderer::is_path_renderer_strategy_supported(strat, &info)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_provider_choose_strategy(
    caps: *const FfiCapsStrategyInfo,
    has_requested: bool,
    requested_strategy: u32,
) -> u32 {
    if caps.is_null() {
        return PathRendererStrategy::RasterAtlas as u32;
    }
    let c = &*caps;
    let info = CapsStrategyInfo {
        min_path_size_for_msaa: c.min_path_size_for_msaa,
        avoid_msaa: c.avoid_msaa,
        compute_support: c.compute_support,
        vello_enabled: c.vello_enabled,
        sparse_strips_enabled: c.sparse_strips_enabled,
    };
    let req = if has_requested {
        PathRendererStrategy::from_u32(requested_strategy)
    } else {
        None
    };
    renderer::choose_path_renderer_strategy(&info, req) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_provider_select_layout(
    use_storage_buffers: bool,
    storage_layout: u8,
    uniform_layout: u8,
) -> u8 {
    let s = Layout::from_u8(storage_layout).unwrap_or(Layout::Invalid);
    let u = Layout::from_u8(uniform_layout).unwrap_or(Layout::Invalid);
    renderer::select_renderer_layout(use_storage_buffers, s, u) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_provider_strategy_uses_vello(strategy: u32) -> bool {
    PathRendererStrategy::from_u32(strategy).is_some_and(renderer::strategy_uses_vello)
}

// ============================================================================
// 3. SkSL Codegen
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_blur_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::ANALYTIC_BLUR_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_blur_textures_sksl(
    separate: bool,
    set_idx: i32,
    next_binding_index: *mut i32,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let reqs = SamplerBindingRequirements {
        separate_texture_and_sampler_binding: separate,
        texture_sampler_set_idx: set_idx,
    };
    let mut idx = if next_binding_index.is_null() { 0 } else { *next_binding_index };
    let s = sksl::analytic_blur_textures_and_samplers_sksl(reqs, &mut idx);
    if !next_binding_index.is_null() {
        *next_binding_index = idx;
    }
    send_str(&s, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_blur_fragment_coverage_sksl() -> *const c_char {
    sksl::ANALYTIC_BLUR_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::ANALYTIC_RRECT_BLUR_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_textures_sksl(
    separate: bool,
    set_idx: i32,
    next_binding_index: *mut i32,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let reqs = SamplerBindingRequirements {
        separate_texture_and_sampler_binding: separate,
        texture_sampler_set_idx: set_idx,
    };
    let mut idx = if next_binding_index.is_null() { 0 } else { *next_binding_index };
    let s = sksl::analytic_rrect_blur_textures_and_samplers_sksl(reqs, &mut idx);
    if !next_binding_index.is_null() {
        *next_binding_index = idx;
    }
    send_str(&s, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_fragment_coverage_sksl(
) -> *const c_char {
    sksl::ANALYTIC_RRECT_BLUR_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_rrect_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::ANALYTIC_RRECT_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_rrect_fragment_coverage_sksl() -> *const c_char {
    sksl::ANALYTIC_RRECT_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::BITMAP_TEXT_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_bitmap_text_textures_sksl(
    separate: bool,
    set_idx: i32,
    next_binding_index: *mut i32,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let reqs = SamplerBindingRequirements {
        separate_texture_and_sampler_binding: separate,
        texture_sampler_set_idx: set_idx,
    };
    let mut idx = if next_binding_index.is_null() { 0 } else { *next_binding_index };
    let s = sksl::bitmap_text_textures_and_samplers_sksl(reqs, &mut idx);
    if !next_binding_index.is_null() {
        *next_binding_index = idx;
    }
    send_str(&s, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_fragment_color_sksl(
    disable_flat_interp: bool,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::bitmap_text_fragment_color_sksl(disable_flat_interp), sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_fragment_coverage_sksl(
    disable_flat_interp: bool,
) -> *const c_char {
    sksl::bitmap_text_fragment_coverage_sksl_nul(disable_flat_interp).as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_circular_arc_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::CIRCULAR_ARC_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_circular_arc_fragment_coverage_sksl() -> *const c_char {
    sksl::CIRCULAR_ARC_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_cover_bounds_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::COVER_BOUNDS_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_coverage_mask_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::COVERAGE_MASK_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_coverage_mask_textures_sksl(
    separate: bool,
    set_idx: i32,
    next_binding_index: *mut i32,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let reqs = SamplerBindingRequirements {
        separate_texture_and_sampler_binding: separate,
        texture_sampler_set_idx: set_idx,
    };
    let mut idx = if next_binding_index.is_null() { 0 } else { *next_binding_index };
    let s = sksl::coverage_mask_textures_and_samplers_sksl(reqs, &mut idx);
    if !next_binding_index.is_null() {
        *next_binding_index = idx;
    }
    send_str(&s, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_coverage_mask_fragment_coverage_sksl() -> *const c_char {
    sksl::COVERAGE_MASK_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_mesh_vertex_sksl(
    attr_names: *const *const c_char,
    attr_count: usize,
    varying_names: *const *const c_char,
    varying_count: usize,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let mut attrs = Vec::with_capacity(attr_count);
    if !attr_names.is_null() && attr_count > 0 {
        for &p in slice::from_raw_parts(attr_names, attr_count) {
            if !p.is_null() {
                if let Ok(s) = CStr::from_ptr(p).to_str() {
                    attrs.push(s);
                }
            }
        }
    }
    let mut varyings = Vec::with_capacity(varying_count);
    if !varying_names.is_null() && varying_count > 0 {
        for &p in slice::from_raw_parts(varying_names, varying_count) {
            if !p.is_null() {
                if let Ok(s) = CStr::from_ptr(p).to_str() {
                    varyings.push(s);
                }
            }
        }
    }
    let out = sksl::mesh_vertex_sksl(&attrs, &varyings);
    send_str(&out, sink, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_mesh_fragment_color_sksl(
    varying_names: *const *const c_char,
    varying_count: usize,
    has_colors: bool,
    needs_color_conversion: bool,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let mut varyings = Vec::with_capacity(varying_count);
    if !varying_names.is_null() && varying_count > 0 {
        for &p in slice::from_raw_parts(varying_names, varying_count) {
            if !p.is_null() {
                if let Ok(s) = CStr::from_ptr(p).to_str() {
                    varyings.push(s);
                }
            }
        }
    }
    let out = sksl::mesh_fragment_color_sksl(&varyings, has_colors, needs_color_conversion);
    send_str(&out, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_mesh_fs_local_coords_var() -> *const c_char {
    sksl::MESH_FS_LOCAL_COORDS_NAME_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_middle_out_fan_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::MIDDLE_OUT_FAN_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::PER_EDGE_AA_QUAD_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_fragment_coverage_sksl() -> *const c_char
{
    sksl::PER_EDGE_AA_QUAD_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_vertex_sksl(
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::SDF_TEXT_VERTEX_SKSL, sink, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_sdf_text_textures_sksl(
    separate: bool,
    set_idx: i32,
    next_binding_index: *mut i32,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let reqs = SamplerBindingRequirements {
        separate_texture_and_sampler_binding: separate,
        texture_sampler_set_idx: set_idx,
    };
    let mut idx = if next_binding_index.is_null() { 0 } else { *next_binding_index };
    let s = sksl::sdf_text_textures_and_samplers_sksl(reqs, &mut idx);
    if !next_binding_index.is_null() {
        *next_binding_index = idx;
    }
    send_str(&s, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_fragment_coverage_sksl() -> *const c_char {
    sksl::SDF_TEXT_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_sdf_text_lcd_fragment_coverage_sksl() -> *const c_char {
    sksl::SDF_TEXT_LCD_FRAGMENT_COVERAGE_SKSL_NUL.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_tess_curves_vertex_sksl(
    infinity_support: bool,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let s = sksl::tessellate_curves_vertex_sksl(infinity_support);
    send_str(&s, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_tess_strokes_vertex_sksl(
    infinity_support: bool,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let s = sksl::tessellate_strokes_vertex_sksl(infinity_support);
    send_str(&s, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_tess_wedges_vertex_sksl(
    infinity_support: bool,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    let s = sksl::tessellate_wedges_vertex_sksl(infinity_support);
    send_str(&s, sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_vertices_vertex_sksl(
    has_color: bool,
    has_tex_coords: bool,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::vertices_vertex_sksl(has_color, has_tex_coords), sink, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_vertices_fragment_color_sksl(
    has_color: bool,
    sink: FfiStringSink,
    ctx: *mut c_void,
) {
    send_str(sksl::vertices_fragment_color_sksl(has_color), sink, ctx);
}

// ============================================================================
// 4. Shapes / Blurs / Cover / Mask
// ============================================================================

#[repr(C)]
pub struct FfiAnalyticBlurVertex {
    pub x: f32,
    pub y: f32,
    pub ssbo_index: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_blur_vertices(
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    ssbo_index: u32,
    out6: *mut FfiAnalyticBlurVertex,
) {
    if out6.is_null() {
        return;
    }
    let verts = shapes::analytic_blur_vertices(FloatRect::new(left, top, right, bottom), ssbo_index);
    let dst = slice::from_raw_parts_mut(out6, 6);
    for (d, v) in dst.iter_mut().zip(verts.iter()) {
        *d = FfiAnalyticBlurVertex {
            x: v.x,
            y: v.y,
            ssbo_index: v.ssbo_index,
        };
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_analytic_blur_use_linear_filter(shape_type: i32) -> bool {
    shapes::analytic_blur_use_linear_filter(shape_type)
}

#[repr(C)]
pub struct FfiAnalyticRRectBlurVertex {
    pub grid_and_bevel: [i32; 4],
    pub cell_id: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_static_vertices(
    out104: *mut FfiAnalyticRRectBlurVertex,
) {
    if out104.is_null() {
        return;
    }
    let verts = shapes::analytic_rrect_blur_static_vertices();
    let dst = slice::from_raw_parts_mut(out104, shapes::ANALYTIC_RRECT_BLUR_VERTEX_COUNT);
    for (d, v) in dst.iter_mut().zip(verts.iter()) {
        *d = FfiAnalyticRRectBlurVertex {
            grid_and_bevel: v.grid_and_bevel,
            cell_id: v.cell_id,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_static_indices(
    out162: *mut u16,
) {
    if out162.is_null() {
        return;
    }
    let idx = shapes::analytic_rrect_blur_static_indices();
    slice::from_raw_parts_mut(out162, shapes::ANALYTIC_RRECT_BLUR_INDEX_COUNT).copy_from_slice(&idx);
}

#[repr(C)]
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
    rect_ltrb: *const f32,
    radii8: *const f32,
    draw_pad_x: f32,
    draw_pad_y: f32,
    is_circle_blur: bool,
    m16: *const f32,
    depth: f32,
    ssbo_index: u32,
    out: *mut FfiAnalyticRRectBlurInstance,
) {
    if rect_ltrb.is_null() || radii8.is_null() || out.is_null() {
        return;
    }
    let r = slice::from_raw_parts(rect_ltrb, 4);
    let rad = slice::from_raw_parts(radii8, 8);
    let m = read_m44(m16);
    let inst = shapes::analytic_rrect_blur_instance(
        FloatRect::new(r[0], r[1], r[2], r[3]),
        [[rad[0], rad[1]], [rad[2], rad[3]], [rad[4], rad[5]], [rad[6], rad[7]]],
        draw_pad_x,
        draw_pad_y,
        is_circle_blur,
        &m,
        depth,
        ssbo_index,
    );
    *out = FfiAnalyticRRectBlurInstance {
        x_bounds: inst.x_bounds,
        y_bounds: inst.y_bounds,
        corner_safe_bounds: inst.corner_safe_bounds,
        can_saturate_edge: inst.can_saturate_edge,
        mat: inst.mat,
        depth: inst.depth,
        ssbo_index: inst.ssbo_index,
    };
}

#[repr(C)]
pub struct FfiAnalyticRRectBlurUniforms {
    pub do_fast_path: f32,
    pub sqrt_half_over_sigma: [f32; 2],
    pub radii_arr: [[f32; 4]; 2],
    pub blur_radius: [f32; 2],
    pub circle_params: [f32; 2],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_blur_uniforms(
    rect_ltrb: *const f32,
    radii8: *const f32,
    local_sigma_x: f32,
    local_sigma_y: f32,
    is_circle_blur: bool,
    circle_param_x: f32,
    circle_param_y: f32,
    out: *mut FfiAnalyticRRectBlurUniforms,
) {
    if rect_ltrb.is_null() || radii8.is_null() || out.is_null() {
        return;
    }
    let r = slice::from_raw_parts(rect_ltrb, 4);
    let rad = slice::from_raw_parts(radii8, 8);
    let u = shapes::analytic_rrect_blur_uniforms(
        FloatRect::new(r[0], r[1], r[2], r[3]),
        [[rad[0], rad[1]], [rad[2], rad[3]], [rad[4], rad[5]], [rad[6], rad[7]]],
        [local_sigma_x, local_sigma_y],
        is_circle_blur,
        [circle_param_x, circle_param_y],
    );
    *out = FfiAnalyticRRectBlurUniforms {
        do_fast_path: u.do_fast_path,
        sqrt_half_over_sigma: u.sqrt_half_over_sigma,
        radii_arr: u.radii_arr,
        blur_radius: u.blur_radius,
        circle_params: u.circle_params,
    };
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
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_static_vertices(
    out36: *mut FfiAnalyticRRectVertex,
) {
    if out36.is_null() {
        return;
    }
    let verts = shapes::analytic_rrect_static_vertices();
    let dst = slice::from_raw_parts_mut(out36, shapes::ANALYTIC_RRECT_VERTEX_COUNT);
    for (d, v) in dst.iter_mut().zip(verts.iter()) {
        *d = FfiAnalyticRRectVertex {
            corner_id: v.corner_id,
            position: v.position,
            normal: v.normal,
            normal_scale: v.normal_scale,
            center_weight: v.center_weight,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_analytic_rrect_static_indices(out73: *mut u16) {
    if out73.is_null() {
        return;
    }
    let idx = shapes::analytic_rrect_static_indices();
    slice::from_raw_parts_mut(out73, shapes::ANALYTIC_RRECT_INDEX_COUNT).copy_from_slice(&idx);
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
    out: *mut FfiAnalyticRRectInstance,
) {
    if inp.is_null() || out.is_null() {
        return;
    }
    let i = &*inp;
    let kind = match i.kind {
        0 => AnalyticRRectGeomKind::EdgeAAQuad,
        1 => AnalyticRRectGeomKind::ShapeLine,
        2 => AnalyticRRectGeomKind::ShapeRect,
        _ => AnalyticRRectGeomKind::ShapeRRect,
    };
    let res = shapes::analytic_rrect_instance(&AnalyticRRectInput {
        kind,
        is_stroke: i.is_stroke,
        stroke_half_width: i.stroke_half_width,
        stroke_join_limit: i.stroke_join_limit,
        stroke_cap: PaintCap::from_u8(i.stroke_cap).unwrap_or(PaintCap::Butt),
        bounds: FloatRect::new(
            i.bounds_ltrb[0],
            i.bounds_ltrb[1],
            i.bounds_ltrb[2],
            i.bounds_ltrb[3],
        ),
        local_aa_radius: i.local_aa_radius,
        x_radii: i.x_radii,
        y_radii: i.y_radii,
        rrect_is_rect: i.rrect_is_rect,
        line: i.line,
        quad_is_rect: i.quad_is_rect,
        quad_edge_flags: i.quad_edge_flags,
        quad_xs: i.quad_xs,
        quad_ys: i.quad_ys,
        m: i.m,
        depth: i.depth,
        ssbo_index: i.ssbo_index,
    });
    *out = FfiAnalyticRRectInstance {
        x_radii_or_flags: res.x_radii_or_flags,
        radii_or_quad_xs: res.radii_or_quad_xs,
        ltrb_or_quad_ys: res.ltrb_or_quad_ys,
        center: res.center,
        depth: res.depth,
        ssbo_index: res.ssbo_index,
        mat: res.mat,
    };
}

#[repr(C)]
pub struct FfiPerEdgeAAQuadVertex {
    pub corner_id: u32,
    pub normal: [f32; 2],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_static_vertices(
    out16: *mut FfiPerEdgeAAQuadVertex,
) {
    if out16.is_null() {
        return;
    }
    let verts = shapes::per_edge_aa_quad_static_vertices();
    let dst = slice::from_raw_parts_mut(out16, shapes::PER_EDGE_AA_QUAD_VERTEX_COUNT);
    for (d, v) in dst.iter_mut().zip(verts.iter()) {
        *d = FfiPerEdgeAAQuadVertex {
            corner_id: v.corner_id,
            normal: v.normal,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_per_edge_aa_quad_static_indices(out29: *mut u16) {
    if out29.is_null() {
        return;
    }
    let idx = shapes::per_edge_aa_quad_static_indices();
    slice::from_raw_parts_mut(out29, shapes::PER_EDGE_AA_QUAD_INDEX_COUNT).copy_from_slice(&idx);
}

#[repr(C)]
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
    quad_is_rect: bool,
    edge_flags_mask: u8,
    quad_xs: *const f32,
    quad_ys: *const f32,
    m16: *const f32,
    depth: f32,
    ssbo_index: u32,
    out: *mut FfiPerEdgeAAQuadInstance,
) {
    if quad_xs.is_null() || quad_ys.is_null() || out.is_null() {
        return;
    }
    let xs: [f32; 4] = slice::from_raw_parts(quad_xs, 4).try_into().unwrap();
    let ys: [f32; 4] = slice::from_raw_parts(quad_ys, 4).try_into().unwrap();
    let m = read_m44(m16);
    let inst = shapes::per_edge_aa_quad_instance(
        quad_is_rect,
        edge_flags_mask,
        xs,
        ys,
        &m,
        depth,
        ssbo_index,
    );
    *out = FfiPerEdgeAAQuadInstance {
        edge_flags: inst.edge_flags,
        quad_xs: inst.quad_xs,
        quad_ys: inst.quad_ys,
        depth: inst.depth,
        ssbo_index: inst.ssbo_index,
        mat: inst.mat,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_circular_arc_static_vertices(
    out18x3: *mut f32,
) {
    if out18x3.is_null() {
        return;
    }
    let verts = shapes::circular_arc_static_vertices();
    let dst = slice::from_raw_parts_mut(out18x3, shapes::CIRCULAR_ARC_VERTEX_COUNT * 3);
    for (i, v) in verts.iter().enumerate() {
        dst[i * 3] = v[0];
        dst[i * 3 + 1] = v[1];
        dst[i * 3 + 2] = v[2];
    }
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
    out: *mut FfiCircularArcInstance,
) {
    if inp.is_null() || out.is_null() {
        return;
    }
    let i = &*inp;
    let res = shapes::circular_arc_instance(&CircularArcInput {
        oval: FloatRect::new(
            i.oval_ltrb[0],
            i.oval_ltrb[1],
            i.oval_ltrb[2],
            i.oval_ltrb[3],
        ),
        start_angle_deg: i.start_angle_deg,
        sweep_angle_deg: i.sweep_angle_deg,
        is_wedge: i.is_wedge,
        is_stroke: i.is_stroke,
        stroke_half_width: i.stroke_half_width,
        stroke_cap: PaintCap::from_u8(i.stroke_cap).unwrap_or(PaintCap::Butt),
        m: i.m,
        max_scale_factor: i.max_scale_factor,
        depth: i.depth,
        ssbo_index: i.ssbo_index,
    });
    *out = FfiCircularArcInstance {
        center_scales: res.center_scales,
        radii_and_flags: res.radii_and_flags,
        geo_clip_plane: res.geo_clip_plane,
        frag_clip_plane0: res.frag_clip_plane0,
        frag_clip_plane1: res.frag_clip_plane1,
        in_round_cap_pos: res.in_round_cap_pos,
        in_round_cap_radius: res.in_round_cap_radius,
        depth: res.depth,
        ssbo_index: res.ssbo_index,
        mat: res.mat,
    };
}

#[repr(C)]
pub struct FfiCoverBoundsInstance {
    pub bounds: [f32; 4],
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat: [f32; 9],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_cover_bounds_instance(
    is_inverted_shape: bool,
    scissor_ltrb: *const i32,
    styled_bounds_ltrb: *const f32,
    m16: *const f32,
    depth: f32,
    ssbo_index: u32,
    out: *mut FfiCoverBoundsInstance,
) {
    if scissor_ltrb.is_null() || styled_bounds_ltrb.is_null() || out.is_null() {
        return;
    }
    let sc = slice::from_raw_parts(scissor_ltrb, 4);
    let sb = slice::from_raw_parts(styled_bounds_ltrb, 4);
    let m = read_m44(m16);
    let res = shapes::cover_bounds_instance(
        is_inverted_shape,
        IRect::new(sc[0], sc[1], sc[2], sc[3]),
        FloatRect::new(sb[0], sb[1], sb[2], sb[3]),
        &m,
        depth,
        ssbo_index,
    );
    *out = FfiCoverBoundsInstance {
        bounds: res.bounds,
        depth: res.depth,
        ssbo_index: res.ssbo_index,
        mat: res.mat,
    };
}

#[repr(C)]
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
    mask_to_device_m16: *const f32,
    mask_bounds_ltrb: *const f32,
    draw_bounds_ltrb: *const f32,
    inverted: bool,
    tex_origin_x: i32,
    tex_origin_y: i32,
    proxy_w: i32,
    proxy_h: i32,
    local_to_device_m16: *const f32,
    depth: f32,
    ssbo_index: u32,
    out: *mut FfiCoverageMaskInstance,
) {
    if mask_bounds_ltrb.is_null() || draw_bounds_ltrb.is_null() || out.is_null() {
        return;
    }
    let m2d = read_m44(mask_to_device_m16);
    let l2d = read_m44(local_to_device_m16);
    let mb = slice::from_raw_parts(mask_bounds_ltrb, 4);
    let db = slice::from_raw_parts(draw_bounds_ltrb, 4);
    let res = shapes::coverage_mask_instance(
        &m2d,
        FloatRect::new(mb[0], mb[1], mb[2], mb[3]),
        FloatRect::new(db[0], db[1], db[2], db[3]),
        inverted,
        [tex_origin_x, tex_origin_y],
        [proxy_w, proxy_h],
        &l2d,
        depth,
        ssbo_index,
    );
    *out = FfiCoverageMaskInstance {
        draw_bounds: res.draw_bounds,
        mask_bounds_unorm16: res.mask_bounds_unorm16,
        device_origin: res.device_origin,
        depth: res.depth,
        ssbo_index: res.ssbo_index,
        mat: res.mat,
    };
}

#[repr(C)]
pub struct FfiCoverageMaskUniforms {
    pub mask_to_device_remainder_m33: [f32; 9],
    pub pixel_aligned: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_coverage_mask_uniforms(
    mask_to_device_m16: *const f32,
    proxy_w: i32,
    proxy_h: i32,
    out: *mut FfiCoverageMaskUniforms,
) {
    if out.is_null() {
        return;
    }
    let m2d = read_m44(mask_to_device_m16);
    let res = shapes::coverage_mask_uniforms(&m2d, [proxy_w, proxy_h]);
    *out = FfiCoverageMaskUniforms {
        mask_to_device_remainder_m33: res.mask_to_device_remainder_m33,
        pixel_aligned: res.pixel_aligned,
    };
}

// ============================================================================
// 5. Text RenderSteps
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_variant_id(mask_format: i32) -> u32 {
    let fmt = MaskFormat::from_i32(mask_format).unwrap_or(MaskFormat::A8);
    text::bitmap_text_variant_id(fmt) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_bitmap_text_flags(mask_format: i32) -> u32 {
    let fmt = MaskFormat::from_i32(mask_format).unwrap_or(MaskFormat::A8);
    text::bitmap_text_flags(fmt)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_text_atlas_dims_inv(
    width: i32,
    height: i32,
    out2: *mut f32,
) {
    if out2.is_null() {
        return;
    }
    let inv = text::text_atlas_dimensions_inv(width, height);
    let dst = slice::from_raw_parts_mut(out2, 2);
    dst[0] = inv[0];
    dst[1] = inv[1];
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_text_atlas_proxy_slots(
    num_proxies: u32,
    out4: *mut u32,
) {
    if out4.is_null() {
        return;
    }
    let slots = text::text_atlas_proxy_slots(num_proxies);
    slice::from_raw_parts_mut(out4, 4).copy_from_slice(&slots);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_sdf_text_gamma_params(
    gamma_adjustment: f32,
    use_gamma_correct: bool,
    out2: *mut f32,
) {
    if out2.is_null() {
        return;
    }
    let p = text::sdf_text_gamma_params(gamma_adjustment, use_gamma_correct);
    let dst = slice::from_raw_parts_mut(out2, 2);
    dst[0] = p[0];
    dst[1] = p[1];
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_sdf_text_lcd_pixel_delta(
    pixel_geom: u32,
    atlas_width: i32,
    atlas_height: i32,
    max_lcd_offset: f32,
    sdf_text_enabled: bool,
    out2: *mut f32,
) {
    if out2.is_null() {
        return;
    }
    let d = text::sdf_text_lcd_pixel_geometry_delta(
        PixelGeometry::from_u32(pixel_geom),
        atlas_width,
        atlas_height,
        max_lcd_offset,
        sdf_text_enabled,
    );
    let dst = slice::from_raw_parts_mut(out2, 2);
    dst[0] = d[0];
    dst[1] = d[1];
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_sdf_text_lcd_gamma_params(
    red_adj: f32,
    green_adj: f32,
    blue_adj: f32,
    use_gamma_correct: bool,
    out4: *mut f32,
) {
    if out4.is_null() {
        return;
    }
    let p = text::sdf_text_lcd_gamma_params(red_adj, green_adj, blue_adj, use_gamma_correct);
    slice::from_raw_parts_mut(out4, 4).copy_from_slice(&p);
}

// ============================================================================
// 6. Vertices & Mesh RenderSteps
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_vertices_variant_id(
    has_color: bool,
    has_tex_coords: bool,
) -> u32 {
    mesh_vertices::vertices_variant_id(has_color, has_tex_coords) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_render_vertices_attr_table_index(
    has_color: bool,
    has_tex_coords: bool,
) -> usize {
    mesh_vertices::vertices_attr_table_index(has_color, has_tex_coords)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_vertices_emit(
    mode: u32,
    has_color: bool,
    has_tex_coords: bool,
    positions_xy: *const f32,
    vertex_count: usize,
    indices: *const u16,
    index_count: usize,
    colors: *const u32,
    tex_coords_xy: *const f32,
    ssbo_index: u32,
    sink: FfiEmitVertsSink,
    ctx: *mut c_void,
) {
    let Some(v_mode) = VertexMode::from_u32(mode) else {
        return;
    };
    let pos_slice: &[[f32; 2]] = if positions_xy.is_null() || vertex_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(positions_xy as *const [f32; 2], vertex_count)
    };
    let idx_opt = if indices.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(indices, index_count))
    };
    let col_opt = if colors.is_null() || vertex_count == 0 {
        None
    } else {
        Some(slice::from_raw_parts(colors, vertex_count))
    };
    let tc_opt = if tex_coords_xy.is_null() || vertex_count == 0 {
        None
    } else {
        Some(slice::from_raw_parts(
            tex_coords_xy as *const [f32; 2],
            vertex_count,
        ))
    };

    let emitted = mesh_vertices::emit_vertices_render_step(
        v_mode,
        has_color,
        has_tex_coords,
        pos_slice,
        idx_opt,
        col_opt,
        tc_opt,
        ssbo_index,
    );
    sink(
        emitted.bytes.as_ptr(),
        emitted.bytes.len(),
        emitted.vertex_count,
        ctx,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_mesh_append_stride(
    base_stride: usize,
    attr_types: *const u32,
    attr_count: usize,
) -> usize {
    let mut types = Vec::with_capacity(attr_count);
    if !attr_types.is_null() && attr_count > 0 {
        for &t in slice::from_raw_parts(attr_types, attr_count) {
            if let Some(at) = MeshAttrType::from_u32(t) {
                types.push(at);
            }
        }
    }
    mesh_vertices::mesh_append_data_stride(base_stride, &types)
}

#[repr(C)]
pub struct FfiMeshAttrSlice {
    pub offset: usize,
    pub byte_size: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_mesh_emit(
    mode: u32,
    vertex_data: *const u8,
    vertex_data_len: usize,
    vertex_stride: usize,
    vertex_count: usize,
    indices: *const u16,
    index_count: usize,
    attrs: *const FfiMeshAttrSlice,
    attr_count: usize,
    ssbo_index: u32,
    sink: FfiEmitVertsSink,
    ctx: *mut c_void,
) {
    let m_mode = if mode == 0 {
        MeshMode::Triangles
    } else {
        MeshMode::TriangleStrip
    };
    let vb = if vertex_data.is_null() || vertex_data_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(vertex_data, vertex_data_len)
    };
    let idx_opt = if indices.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(indices, index_count))
    };
    let mut attr_vec = Vec::with_capacity(attr_count);
    if !attrs.is_null() && attr_count > 0 {
        for a in slice::from_raw_parts(attrs, attr_count) {
            attr_vec.push(MeshAttrSlice {
                offset: a.offset,
                byte_size: a.byte_size,
            });
        }
    }
    let emitted = mesh_vertices::emit_mesh_render_step(
        m_mode,
        vb,
        vertex_stride,
        vertex_count,
        idx_opt,
        &attr_vec,
        ssbo_index,
    );
    sink(
        emitted.bytes.as_ptr(),
        emitted.bytes.len(),
        emitted.vertex_count,
        ctx,
    );
}

// ============================================================================
// 7. Tessellation RenderSteps
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_middle_out_fan_emit(
    verbs: *const u8,
    verb_count: usize,
    pts_xy: *const f32,
    pt_count: usize,
    depth: f32,
    ssbo_index: u32,
    sink: FfiEmitVertsSink,
    ctx: *mut c_void,
) {
    let verb_slice = if verbs.is_null() || verb_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, verb_count)
    };
    let pt_slice: &[[f32; 2]] = if pts_xy.is_null() || pt_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(pts_xy as *const [f32; 2], pt_count)
    };
    let out = tess::tessellate_middle_out_fan(verb_slice, pt_slice, depth, ssbo_index);
    sink(out.bytes.as_ptr(), out.bytes.len(), out.vertex_count, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_tess_curves_emit(
    verbs: *const u8,
    verb_count: usize,
    pts_xy: *const f32,
    pt_count: usize,
    weights: *const f32,
    weight_count: usize,
    m16: *const f32,
    max_scale: f32,
    depth: f32,
    ssbo_index: u32,
    infinity_support: bool,
    sink: FfiEmitPatchesSink,
    ctx: *mut c_void,
) {
    let verb_slice = if verbs.is_null() || verb_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, verb_count)
    };
    let pt_slice: &[[f32; 2]] = if pts_xy.is_null() || pt_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(pts_xy as *const [f32; 2], pt_count)
    };
    let w_slice = if weights.is_null() || weight_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(weights, weight_count)
    };
    let m = read_m44(m16);
    let out = tess::tessellate_curves(
        verb_slice,
        pt_slice,
        w_slice,
        &m,
        max_scale,
        depth,
        ssbo_index,
        infinity_support,
    );
    sink(
        out.bytes.as_ptr(),
        out.bytes.len(),
        out.patch_count,
        out.vertex_count,
        ctx,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_tess_wedges_emit(
    verbs: *const u8,
    verb_count: usize,
    pts_xy: *const f32,
    pt_count: usize,
    weights: *const f32,
    weight_count: usize,
    m16: *const f32,
    max_scale: f32,
    depth: f32,
    ssbo_index: u32,
    infinity_support: bool,
    sink: FfiEmitPatchesSink,
    ctx: *mut c_void,
) {
    let verb_slice = if verbs.is_null() || verb_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, verb_count)
    };
    let pt_slice: &[[f32; 2]] = if pts_xy.is_null() || pt_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(pts_xy as *const [f32; 2], pt_count)
    };
    let w_slice = if weights.is_null() || weight_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(weights, weight_count)
    };
    let m = read_m44(m16);
    let out = tess::tessellate_wedges(
        verb_slice,
        pt_slice,
        w_slice,
        &m,
        max_scale,
        depth,
        ssbo_index,
        infinity_support,
    );
    sink(
        out.bytes.as_ptr(),
        out.bytes.len(),
        out.patch_count,
        out.vertex_count,
        ctx,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_tess_strokes_emit(
    verbs: *const u8,
    verb_count: usize,
    pts_xy: *const f32,
    pt_count: usize,
    weights: *const f32,
    weight_count: usize,
    m16: *const f32,
    max_scale: f32,
    stroke_half_width: f32,
    stroke_join_limit: f32,
    stroke_cap: u8,
    depth: f32,
    ssbo_index: u32,
    infinity_support: bool,
    sink: FfiEmitPatchesSink,
    ctx: *mut c_void,
) {
    let verb_slice = if verbs.is_null() || verb_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(verbs, verb_count)
    };
    let pt_slice: &[[f32; 2]] = if pts_xy.is_null() || pt_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(pts_xy as *const [f32; 2], pt_count)
    };
    let w_slice = if weights.is_null() || weight_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(weights, weight_count)
    };
    let m = read_m44(m16);
    let cap = PaintCap::from_u8(stroke_cap).unwrap_or(PaintCap::Butt);
    let out = tess::tessellate_strokes(
        verb_slice,
        pt_slice,
        w_slice,
        &m,
        max_scale,
        stroke_half_width,
        stroke_join_limit,
        cap,
        depth,
        ssbo_index,
        infinity_support,
    );
    sink(
        out.bytes.as_ptr(),
        out.bytes.len(),
        out.patch_count,
        out.vertex_count,
        ctx,
    );
}

#[repr(C)]
pub struct FfiTessellateStrokesUniforms {
    pub affine_matrix: [f32; 4],
    pub translate: [f32; 2],
    pub max_scale: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_render_tess_strokes_uniforms(
    m16: *const f32,
    max_scale: f32,
    out: *mut FfiTessellateStrokesUniforms,
) {
    if out.is_null() {
        return;
    }
    let m = read_m44(m16);
    let u = tess::tessellate_strokes_uniforms(&m, max_scale);
    *out = FfiTessellateStrokesUniforms {
        affine_matrix: u.affine_matrix,
        translate: u.translate,
        max_scale: u.max_scale,
    };
}
