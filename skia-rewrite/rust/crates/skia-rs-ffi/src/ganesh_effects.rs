//! C++/Rust FFI exports for Phase 4A Module P4.8 (`skia-rs-ganesh-effects`).
//!
//! Thin `extern "C"` wrappers prefixed `skia_rs_ganesh_effects_*` delegating all
//! algorithmic logic, shader codegen, key packing, sampling/tiling resolution,
//! analytic geometry, xfer analysis, and gradient colorizer/LRU cache logic to
//! `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_effects`.

use core::ffi::{c_char, c_void};
use core::slice;
use std::ffi::{CStr, CString};

use skia_rs_ganesh_effects::analytic_effects::{
    self, ClipEdgeType, OvalClassification, PerlinNoiseType, RRectDecision, RRectType,
    CONVEX_POLY_MAX_EDGES,
};
use skia_rs_ganesh_effects::bicubic_effect::{self, Clamp, Direction};
use skia_rs_ganesh_effects::geo_procs::{self, MaskFormat};
use skia_rs_ganesh_effects::gradients::{self, ColorizerPlan, GradientBitmapCache};
use skia_rs_ganesh_effects::simple_effects;
use skia_rs_ganesh_effects::texture_effect::{
    self, FilterMode, MipmapMode, SamplingInput, ShaderMode, TextureType, WrapMode,
};
use skia_rs_ganesh_effects::xfer_processors::{
    self, AnalysisCoverage, BlendEquationSupport, ClampType, RegionOp,
};
use skia_rs_ganesh_effects::yuv_to_rgb_effect::{self, YuvaLocation};
use skia_rs_gpu_shared::blend::BlendMode;
use skia_rs_gpu_shared::blend_formula::OutputType;

/// Callback invoked by Rust to deliver a generated UTF-8 string slice to C++.
pub type FfiStrCallback = extern "C" fn(ctx: *mut c_void, data: *const c_char, len: usize);

/// Callback invoked by Rust to ask C++ for a texture lookup or child FP invocation string.
pub type FfiInvokeCallback = extern "C" fn(
    ctx: *mut c_void,
    index: usize,
    arg: *const c_char,
    out_cb: FfiStrCallback,
    out_ctx: *mut c_void,
);

#[inline]
unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

#[inline]
unsafe fn opt_cstr_to_str<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        None
    } else {
        Some(CStr::from_ptr(p).to_str().unwrap_or(""))
    }
}

#[inline]
fn deliver_str(cb: Option<FfiStrCallback>, ctx: *mut c_void, s: &str) {
    if let Some(f) = cb {
        f(ctx, s.as_ptr() as *const c_char, s.len());
    }
}

extern "C" fn collect_string_cb(ctx: *mut c_void, data: *const c_char, len: usize) {
    if ctx.is_null() || data.is_null() || len == 0 {
        return;
    }
    unsafe {
        let out = &mut *(ctx as *mut String);
        let bytes = slice::from_raw_parts(data as *const u8, len);
        if let Ok(s) = core::str::from_utf8(bytes) {
            out.push_str(s);
        }
    }
}

unsafe fn call_invoke_cb(
    cb: Option<FfiInvokeCallback>,
    ctx: *mut c_void,
    index: usize,
    arg: &str,
) -> String {
    let mut out = String::new();
    if let Some(f) = cb {
        let c_arg = CString::new(arg).unwrap_or_else(|_| CString::new("").unwrap());
        f(
            ctx,
            index,
            c_arg.as_ptr(),
            collect_string_cb,
            (&mut out as *mut String) as *mut c_void,
        );
    }
    out
}

// ============================================================================
// 1. GrTextureEffect
// ============================================================================

#[repr(C)]
pub struct FfiTextureSamplingInput {
    pub texture_type: u8,
    pub is_fully_lazy: bool,
    pub backing_store_width: i32,
    pub backing_store_height: i32,
    pub mipmapped: bool,
    pub wrap_x: u8,
    pub wrap_y: u8,
    pub filter: u8,
    pub mipmap_mode: u8,
    pub is_aniso: bool,
    pub max_aniso: i32,
    pub subset: [f32; 4],
    pub has_domain: bool,
    pub domain: [f32; 4],
    pub border: [f32; 4],
    pub always_use_shader_tile_mode: bool,
    pub clamp_to_border_support: bool,
    pub npot_texture_tile_support: bool,
    pub linear_filter_inset: [f32; 2],
    pub inset_epsilon: f32,
}

#[repr(C)]
pub struct FfiTextureSamplingOutput {
    pub hw_wrap_x: u8,
    pub hw_wrap_y: u8,
    pub hw_filter: u8,
    pub hw_mipmap_mode: u8,
    pub hw_is_aniso: bool,
    pub hw_max_aniso: i32,
    pub shader_modes: [u16; 2],
    pub shader_subset: [f32; 4],
    pub shader_clamp: [f32; 4],
    pub border: [f32; 4],
    pub has_border_alpha: bool,
}

#[repr(C)]
pub struct FfiTextureUniformPlan {
    pub need_border: bool,
    pub need_subset: bool,
    pub need_clamp: bool,
    pub need_idims: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_texture_get_shader_mode(
    wrap: u8,
    filter: u8,
    mm: u8,
) -> u16 {
    texture_effect::get_shader_mode(
        WrapMode::from_u8(wrap),
        FilterMode::from_u8(filter),
        MipmapMode::from_u8(mm),
    ) as u16
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_texture_mode_is_clamp_to_border(mode: u16) -> bool {
    texture_effect::shader_mode_is_clamp_to_border(ShaderMode::from_u16(mode))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_texture_mode_requires_unorm(mode: u16) -> bool {
    texture_effect::shader_mode_requires_unorm_coord(ShaderMode::from_u16(mode))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_texture_resolve_sampling(
    inp: *const FfiTextureSamplingInput,
    out: *mut FfiTextureSamplingOutput,
) {
    if inp.is_null() || out.is_null() {
        return;
    }
    let i = &*inp;
    let res = texture_effect::resolve_sampling(&SamplingInput {
        texture_type: TextureType::from_u8(i.texture_type),
        is_fully_lazy: i.is_fully_lazy,
        backing_store_width: i.backing_store_width,
        backing_store_height: i.backing_store_height,
        mipmapped: i.mipmapped,
        wrap_x: WrapMode::from_u8(i.wrap_x),
        wrap_y: WrapMode::from_u8(i.wrap_y),
        filter: FilterMode::from_u8(i.filter),
        mipmap_mode: MipmapMode::from_u8(i.mipmap_mode),
        is_aniso: i.is_aniso,
        max_aniso: i.max_aniso,
        subset: i.subset,
        has_domain: i.has_domain,
        domain: i.domain,
        border: i.border,
        always_use_shader_tile_mode: i.always_use_shader_tile_mode,
        clamp_to_border_support: i.clamp_to_border_support,
        npot_texture_tile_support: i.npot_texture_tile_support,
        linear_filter_inset: i.linear_filter_inset,
        inset_epsilon: i.inset_epsilon,
    });
    *out = FfiTextureSamplingOutput {
        hw_wrap_x: res.hw_wrap_x as u8,
        hw_wrap_y: res.hw_wrap_y as u8,
        hw_filter: res.hw_filter as u8,
        hw_mipmap_mode: res.hw_mipmap_mode as u8,
        hw_is_aniso: res.hw_is_aniso,
        hw_max_aniso: res.hw_max_aniso,
        shader_modes: [res.shader_modes[0] as u16, res.shader_modes[1] as u16],
        shader_subset: res.shader_subset,
        shader_clamp: res.shader_clamp,
        border: res.border,
        has_border_alpha: res.has_border_alpha,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_texture_matrix_should_normalize(
    texture_type: u8,
    mode0: u16,
    mode1: u16,
) -> bool {
    texture_effect::matrix_effect_should_normalize(
        TextureType::from_u8(texture_type),
        [ShaderMode::from_u16(mode0), ShaderMode::from_u16(mode1)],
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_texture_coord_adj_matrix(
    width: i32,
    height: i32,
    bottom_left_origin: bool,
    should_normalize: bool,
    out_m9: *mut f32,
) {
    if out_m9.is_null() {
        return;
    }
    let m = texture_effect::coord_adjustment_matrix(
        width,
        height,
        bottom_left_origin,
        should_normalize,
    );
    slice::from_raw_parts_mut(out_m9, 9).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_texture_transform_rect(
    rect_in: *const f32,
    width: f32,
    height: f32,
    bottom_left_origin: bool,
    normalize: bool,
    rect_out: *mut f32,
) {
    if rect_in.is_null() || rect_out.is_null() {
        return;
    }
    let s = slice::from_raw_parts(rect_in, 4);
    let r = texture_effect::transform_uniform_rect(
        [s[0], s[1], s[2], s[3]],
        width,
        height,
        bottom_left_origin,
        normalize,
    );
    slice::from_raw_parts_mut(rect_out, 4).copy_from_slice(&r);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_texture_uniform_plan(
    mode0: u16,
    mode1: u16,
    texture_type: u8,
    out: *mut FfiTextureUniformPlan,
) {
    if out.is_null() {
        return;
    }
    let p = texture_effect::compute_texture_uniform_plan(
        [ShaderMode::from_u16(mode0), ShaderMode::from_u16(mode1)],
        TextureType::from_u8(texture_type),
    );
    *out = FfiTextureUniformPlan {
        need_border: p.need_border,
        need_subset: p.need_subset,
        need_clamp: p.need_clamp,
        need_idims: p.need_idims,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_texture_emit_code(
    mode0: u16,
    mode1: u16,
    sample_coord: *const c_char,
    border_name: *const c_char,
    subset_name: *const c_char,
    clamp_name: *const c_char,
    idims_name: *const c_char,
    read_cb: Option<FfiInvokeCallback>,
    read_ctx: *mut c_void,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = texture_effect::emit_texture_shader_code(
        [ShaderMode::from_u16(mode0), ShaderMode::from_u16(mode1)],
        cstr_to_str(sample_coord),
        opt_cstr_to_str(border_name),
        opt_cstr_to_str(subset_name),
        opt_cstr_to_str(clamp_name),
        opt_cstr_to_str(idims_name),
        |coord| call_invoke_cb(read_cb, read_ctx, 0, coord),
    );
    deliver_str(out_cb, out_ctx, &code);
}

// ============================================================================
// 2. GrBicubicEffect
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_bicubic_pack_key(direction: u8, clamp: u8) -> u32 {
    bicubic_effect::pack_key(Direction::from_u8(direction), Clamp::from_u8(clamp))
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_bicubic_clamp_for_alpha(alpha_type: i32) -> u8 {
    bicubic_effect::clamp_for_alpha_type(alpha_type) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_bicubic_expand_domain(
    domain_in: *const f32,
    domain_out: *mut f32,
) {
    if domain_in.is_null() || domain_out.is_null() {
        return;
    }
    let s = slice::from_raw_parts(domain_in, 4);
    let r = bicubic_effect::expand_domain([s[0], s[1], s[2], s[3]]);
    slice::from_raw_parts_mut(domain_out, 4).copy_from_slice(&r);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_bicubic_resampler_matrix(
    b: f32,
    c: f32,
    out_m16: *mut f32,
) {
    if out_m16.is_null() {
        return;
    }
    let m = bicubic_effect::resampler_matrix_col_major(b, c);
    slice::from_raw_parts_mut(out_m16, 16).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_bicubic_emit_code(
    direction: u8,
    clamp: u8,
    sample_coord: *const c_char,
    coeffs_uni: *const c_char,
    invoke_cb: Option<FfiInvokeCallback>,
    invoke_ctx: *mut c_void,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = bicubic_effect::emit_bicubic_code(
        Direction::from_u8(direction),
        Clamp::from_u8(clamp),
        cstr_to_str(sample_coord),
        cstr_to_str(coeffs_uni),
        |coord| call_invoke_cb(invoke_cb, invoke_ctx, 0, coord),
    );
    deliver_str(out_cb, out_ctx, &code);
}

// ============================================================================
// 3. GrYUVtoRGBEffect
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiYuvaLocation {
    pub plane: i32,
    pub channel: u8,
}

#[repr(C)]
pub struct FfiYuvPlaneSetup {
    pub use_subset: bool,
    pub make_linear_with_snap: bool,
    pub scale_x: f32,
    pub scale_y: f32,
    pub plane_subset: [f32; 4],
    pub plane_domain: [f32; 4],
    pub has_domain: bool,
    pub snap_x: bool,
    pub snap_y: bool,
}

#[inline]
unsafe fn read_yuva_locs(p: *const FfiYuvaLocation) -> [YuvaLocation; 4] {
    if p.is_null() {
        return [YuvaLocation {
            plane: -1,
            channel: 0,
        }; 4];
    }
    let s = slice::from_raw_parts(p, 4);
    [
        YuvaLocation {
            plane: s[0].plane,
            channel: s[0].channel,
        },
        YuvaLocation {
            plane: s[1].plane,
            channel: s[1].channel,
        },
        YuvaLocation {
            plane: s[2].plane,
            channel: s[2].channel,
        },
        YuvaLocation {
            plane: s[3].plane,
            channel: s[3].channel,
        },
    ]
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_yuv_border_colors(
    yuv_cs: i32,
    locations: *const FfiYuvaLocation,
    out_borders_16: *mut f32,
) {
    if out_borders_16.is_null() {
        return;
    }
    let borders = yuv_to_rgb_effect::compute_border_colors(yuv_cs, read_yuva_locs(locations));
    let dst = slice::from_raw_parts_mut(out_borders_16, 16);
    for p in 0..4 {
        for c in 0..4 {
            dst[p * 4 + c] = borders[p][c];
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_yuv_plane_setup(
    image_w: i32,
    image_h: i32,
    view_w: i32,
    view_h: i32,
    ssx: i32,
    ssy: i32,
    wrap_x: u8,
    wrap_y: u8,
    filter: u8,
    packed_yuyv: bool,
    subset_ptr: *const f32,
    domain_ptr: *const f32,
    out: *mut FfiYuvPlaneSetup,
) {
    if out.is_null() {
        return;
    }
    let subset = if subset_ptr.is_null() {
        None
    } else {
        let s = slice::from_raw_parts(subset_ptr, 4);
        Some([s[0], s[1], s[2], s[3]])
    };
    let domain = if domain_ptr.is_null() {
        None
    } else {
        let s = slice::from_raw_parts(domain_ptr, 4);
        Some([s[0], s[1], s[2], s[3]])
    };
    let ps = yuv_to_rgb_effect::compute_plane_setup(
        image_w,
        image_h,
        view_w,
        view_h,
        ssx,
        ssy,
        WrapMode::from_u8(wrap_x),
        WrapMode::from_u8(wrap_y),
        FilterMode::from_u8(filter),
        packed_yuyv,
        subset,
        domain,
    );
    *out = FfiYuvPlaneSetup {
        use_subset: ps.use_subset,
        make_linear_with_snap: ps.make_linear_with_snap,
        scale_x: ps.scale_x,
        scale_y: ps.scale_y,
        plane_subset: ps.plane_subset,
        plane_domain: ps.plane_domain,
        has_domain: ps.has_domain,
        snap_x: ps.snap_x,
        snap_y: ps.snap_y,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_yuv_pack_key(
    locations: *const FfiYuvaLocation,
    yuv_cs: i32,
    snap0: bool,
    snap1: bool,
    packed_yuyv: bool,
    wrap0: u8,
    wrap1: u8,
) -> u32 {
    yuv_to_rgb_effect::pack_key(
        read_yuva_locs(locations),
        yuv_cs,
        [snap0, snap1],
        packed_yuyv,
        [WrapMode::from_u8(wrap0), WrapMode::from_u8(wrap1)],
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_yuv_color_space_uniforms(
    yuv_cs: i32,
    out_mtx9: *mut f32,
    out_trans3: *mut f32,
) {
    if out_mtx9.is_null() || out_trans3.is_null() {
        return;
    }
    let (m, t) = yuv_to_rgb_effect::compute_color_space_uniforms(yuv_cs);
    slice::from_raw_parts_mut(out_mtx9, 9).copy_from_slice(&m);
    slice::from_raw_parts_mut(out_trans3, 3).copy_from_slice(&t);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_yuv_extract_packed_matrix(
    sk_m9: *const f32,
    out_m9: *mut f32,
) {
    if sk_m9.is_null() || out_m9.is_null() {
        return;
    }
    let s = slice::from_raw_parts(sk_m9, 9);
    let m = yuv_to_rgb_effect::extract_packed_plane_matrix(&[
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], s[8],
    ]);
    slice::from_raw_parts_mut(out_m9, 9).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_yuv_dump_info(
    locations: *const FfiYuvaLocation,
    yuv_cs: i32,
    snap0: bool,
    snap1: bool,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let info = yuv_to_rgb_effect::format_dump_info(
        read_yuva_locs(locations),
        yuv_cs,
        [snap0, snap1],
    );
    deliver_str(out_cb, out_ctx, &info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_yuv_emit_code(
    num_planes: usize,
    locations: *const FfiYuvaLocation,
    yuv_cs: i32,
    snap0: bool,
    snap1: bool,
    packed_yuyv: bool,
    wrap0: u8,
    wrap1: u8,
    sample_coord: *const c_char,
    packed_subset_name: *const c_char,
    packed_plane_matrix_name: *const c_char,
    cs_matrix_name: *const c_char,
    cs_translate_name: *const c_char,
    invoke_cb: Option<FfiInvokeCallback>,
    invoke_ctx: *mut c_void,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = yuv_to_rgb_effect::emit_yuv_to_rgb_code(
        num_planes,
        read_yuva_locs(locations),
        yuv_cs,
        [snap0, snap1],
        packed_yuyv,
        [WrapMode::from_u8(wrap0), WrapMode::from_u8(wrap1)],
        cstr_to_str(sample_coord),
        opt_cstr_to_str(packed_subset_name),
        opt_cstr_to_str(packed_plane_matrix_name),
        opt_cstr_to_str(cs_matrix_name),
        opt_cstr_to_str(cs_translate_name),
        |plane_idx, coords| call_invoke_cb(invoke_cb, invoke_ctx, plane_idx, coords),
    );
    deliver_str(out_cb, out_ctx, &code);
}

// ============================================================================
// 4. Simple Effects (Matrix, ModulateAtlasCoverage, ColorTable, Blend, SkSLFP)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_matrix_can_collapse(
    child_has_perspective: bool,
    outer_has_perspective: bool,
) -> bool {
    simple_effects::matrix_effect_can_collapse(child_has_perspective, outer_has_perspective)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_matrix_compute_uniform(
    coord_adj9: *const f32,
    mtx9: *const f32,
    out9: *mut f32,
) {
    if coord_adj9.is_null() || mtx9.is_null() || out9.is_null() {
        return;
    }
    let a = slice::from_raw_parts(coord_adj9, 9);
    let b = slice::from_raw_parts(mtx9, 9);
    let r = simple_effects::matrix_effect_compute_uniform(
        &[a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], a[8]],
        &[b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8]],
    );
    slice::from_raw_parts_mut(out9, 9).copy_from_slice(&r);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_atlas_cov_key(flags: u32) -> u32 {
    simple_effects::modulate_atlas_key(flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_atlas_cov_invert_uniform(
    flags: u32,
    out2: *mut f32,
) {
    if out2.is_null() {
        return;
    }
    let u = simple_effects::modulate_atlas_invert_uniform(flags);
    slice::from_raw_parts_mut(out2, 2).copy_from_slice(&u);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_atlas_cov_emit_code(
    flags: u32,
    input_color: *const c_char,
    atlas_coverage: *const c_char,
    bounds_name: *const c_char,
    coverage_invert_name: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = simple_effects::emit_modulate_atlas_code(
        flags,
        cstr_to_str(input_color),
        cstr_to_str(atlas_coverage),
        opt_cstr_to_str(bounds_name),
        cstr_to_str(coverage_invert_name),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_color_table_emit_code(
    input_color: *const c_char,
    a_sample: *const c_char,
    r_sample: *const c_char,
    g_sample: *const c_char,
    b_sample: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = simple_effects::emit_color_table_code(
        cstr_to_str(input_color),
        cstr_to_str(a_sample),
        cstr_to_str(r_sample),
        cstr_to_str(g_sample),
        cstr_to_str(b_sample),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_blend_effective_share_logic(
    mode: i32,
    share_blend_logic: bool,
) -> bool {
    let bm = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    simple_effects::blend_effective_share_logic(bm, share_blend_logic)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_blend_opt_flags(
    has_src: bool,
    src_opt_flags: u32,
    src_const_out: bool,
    has_dst: bool,
    dst_opt_flags: u32,
    dst_const_out: bool,
    mode: i32,
) -> u32 {
    let bm = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    simple_effects::blend_opt_flags(
        has_src,
        src_opt_flags,
        src_const_out,
        has_dst,
        dst_opt_flags,
        dst_const_out,
        bm,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_blend_emit_builtin_code(
    mode: i32,
    src_color: *const c_char,
    dst_color: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let bm = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    let code = simple_effects::emit_blend_builtin_code(
        bm,
        cstr_to_str(src_color),
        cstr_to_str(dst_color),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_sksl_fp_opt_flags(
    opt_flags: u32,
    supports_const_output: bool,
) -> u32 {
    simple_effects::sksl_fp_opt_flags(opt_flags, supports_const_output)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_sksl_fp_format_specialized(
    gpu_type_str: *const c_char,
    is_float: bool,
    slots: usize,
    raw_bytes: *const u8,
    raw_len: usize,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let bytes = if raw_bytes.is_null() || raw_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(raw_bytes, raw_len)
    };
    let s = simple_effects::sksl_fp_format_specialized_uniform(
        cstr_to_str(gpu_type_str),
        is_float,
        slots,
        bytes,
    );
    deliver_str(out_cb, out_ctx, &s);
}

// ============================================================================
// 5. Analytic Effects (Oval, ConvexPoly, RRect, PerlinNoise2)
// ============================================================================

#[repr(C)]
pub struct FfiOvalResult {
    pub is_circle: bool,
    pub center_x: f32,
    pub center_y: f32,
    pub rx: f32,
    pub ry: f32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_oval_classify(
    rect4: *const f32,
    out: *mut FfiOvalResult,
) {
    if rect4.is_null() || out.is_null() {
        return;
    }
    let s = slice::from_raw_parts(rect4, 4);
    match analytic_effects::classify_oval([s[0], s[1], s[2], s[3]]) {
        OvalClassification::Circle {
            center_x,
            center_y,
            radius,
        } => {
            *out = FfiOvalResult {
                is_circle: true,
                center_x,
                center_y,
                rx: radius,
                ry: radius,
            };
        }
        OvalClassification::Ellipse {
            center_x,
            center_y,
            rx,
            ry,
        } => {
            *out = FfiOvalResult {
                is_circle: false,
                center_x,
                center_y,
                rx,
                ry,
            };
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_convex_poly_build_edges(
    seg_pts: *const f32, // 4 floats per segment: x0, y0, x1, y1
    seg_count: usize,
    is_ccw: bool,
    out_edges24: *mut f32,
) -> i32 {
    if out_edges24.is_null() {
        return -1;
    }
    let mut segs = Vec::with_capacity(seg_count);
    if !seg_pts.is_null() && seg_count > 0 {
        let raw = slice::from_raw_parts(seg_pts, seg_count * 4);
        for i in 0..seg_count {
            segs.push((
                [raw[i * 4], raw[i * 4 + 1]],
                [raw[i * 4 + 2], raw[i * 4 + 3]],
            ));
        }
    }
    let mut edges = [0.0f32; 3 * CONVEX_POLY_MAX_EDGES];
    match analytic_effects::convex_poly_edges_from_segments(&segs, is_ccw, &mut edges) {
        Some(n) => {
            slice::from_raw_parts_mut(out_edges24, 3 * CONVEX_POLY_MAX_EDGES)
                .copy_from_slice(&edges);
            n as i32
        }
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_convex_poly_outset(
    edges: *mut f32,
    edge_count: usize,
) {
    if edges.is_null() || edge_count == 0 {
        return;
    }
    let s = slice::from_raw_parts_mut(edges, edge_count * 3);
    analytic_effects::convex_poly_outset_edges(s, edge_count);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_convex_poly_key(edge_count: u32, edge_type: u32) -> u32 {
    analytic_effects::convex_poly_key(edge_count, ClipEdgeType::from_u32(edge_type))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_convex_poly_emit_code(
    edge_count: usize,
    edge_type: u32,
    edge_array_name: *const c_char,
    input_sample: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = analytic_effects::emit_convex_poly_code(
        edge_count,
        ClipEdgeType::from_u32(edge_type),
        cstr_to_str(edge_array_name),
        cstr_to_str(input_sample),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[repr(C)]
pub struct FfiRRectDecision {
    pub kind: i32, // 0=Fail, 1=Rect, 2=Oval, 3=Circular, 4=Elliptical
    pub corner_flags: u32,
    pub squashed_radii: bool,
    pub radii: [f32; 8],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_rrect_classify(
    rrect_type: i32,
    is_simple_circular: bool,
    radii8: *const f32,
    out: *mut FfiRRectDecision,
) {
    if radii8.is_null() || out.is_null() {
        return;
    }
    let r = slice::from_raw_parts(radii8, 8);
    let rad = [[r[0], r[1]], [r[2], r[3]], [r[4], r[5]], [r[6], r[7]]];
    match analytic_effects::classify_rrect(RRectType::from_i32(rrect_type), is_simple_circular, rad)
    {
        RRectDecision::Fail => {
            *out = FfiRRectDecision {
                kind: 0,
                corner_flags: 0,
                squashed_radii: false,
                radii: [0.0; 8],
            };
        }
        RRectDecision::Rect => {
            *out = FfiRRectDecision {
                kind: 1,
                corner_flags: 0,
                squashed_radii: false,
                radii: [0.0; 8],
            };
        }
        RRectDecision::Oval => {
            *out = FfiRRectDecision {
                kind: 2,
                corner_flags: 0,
                squashed_radii: false,
                radii: [0.0; 8],
            };
        }
        RRectDecision::Circular {
            corner_flags,
            squashed_radii,
            radii,
        } => {
            *out = FfiRRectDecision {
                kind: 3,
                corner_flags,
                squashed_radii,
                radii: [
                    radii[0][0],
                    radii[0][1],
                    radii[1][0],
                    radii[1][1],
                    radii[2][0],
                    radii[2][1],
                    radii[3][0],
                    radii[3][1],
                ],
            };
        }
        RRectDecision::Elliptical => {
            *out = FfiRRectDecision {
                kind: 4,
                corner_flags: 0,
                squashed_radii: false,
                radii: [0.0; 8],
            };
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_circular_rrect_key(
    corner_flags: u32,
    edge_type: u32,
) -> u32 {
    analytic_effects::circular_rrect_key(corner_flags, ClipEdgeType::from_u32(edge_type))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_circular_rrect_uniforms(
    bounds4: *const f32,
    radii8: *const f32,
    corner_flags: u32,
    out_rect4: *mut f32,
    out_rph2: *mut f32,
) {
    if bounds4.is_null() || radii8.is_null() || out_rect4.is_null() || out_rph2.is_null() {
        return;
    }
    let b = slice::from_raw_parts(bounds4, 4);
    let r = slice::from_raw_parts(radii8, 8);
    let (rect, rph) = analytic_effects::circular_rrect_uniforms(
        [b[0], b[1], b[2], b[3]],
        [[r[0], r[1]], [r[2], r[3]], [r[4], r[5]], [r[6], r[7]]],
        corner_flags,
    );
    slice::from_raw_parts_mut(out_rect4, 4).copy_from_slice(&rect);
    slice::from_raw_parts_mut(out_rph2, 2).copy_from_slice(&rph);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_circular_rrect_emit_code(
    corner_flags: u32,
    edge_type: u32,
    float_is_32_bits: bool,
    rect_name: *const c_char,
    radius_plus_half_name: *const c_char,
    input_sample: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = analytic_effects::emit_circular_rrect_code(
        corner_flags,
        ClipEdgeType::from_u32(edge_type),
        float_is_32_bits,
        cstr_to_str(rect_name),
        cstr_to_str(radius_plus_half_name),
        cstr_to_str(input_sample),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_elliptical_rrect_uses_scale(
    reduced_shader_mode: bool,
    float_is_32_bits: bool,
    ul_x: f32,
    ul_y: f32,
    lr_x: f32,
    lr_y: f32,
) -> bool {
    analytic_effects::elliptical_rrect_uses_scale(
        reduced_shader_mode,
        float_is_32_bits,
        [ul_x, ul_y],
        [lr_x, lr_y],
    )
}

#[repr(C)]
pub struct FfiEllipticalRRectUniforms {
    pub inner_rect: [f32; 4],
    pub inv_radii_sqd: [f32; 4],
    pub inv_radii_count: usize,
    pub has_scale: bool,
    pub scale: [f32; 2],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_elliptical_rrect_uniforms(
    rrect_type: i32,
    bounds4: *const f32,
    ul_x: f32,
    ul_y: f32,
    lr_x: f32,
    lr_y: f32,
    use_scale: bool,
    out: *mut FfiEllipticalRRectUniforms,
) {
    if bounds4.is_null() || out.is_null() {
        return;
    }
    let b = slice::from_raw_parts(bounds4, 4);
    let u = analytic_effects::elliptical_rrect_uniforms(
        RRectType::from_i32(rrect_type),
        [b[0], b[1], b[2], b[3]],
        [ul_x, ul_y],
        [lr_x, lr_y],
        use_scale,
    );
    *out = FfiEllipticalRRectUniforms {
        inner_rect: u.inner_rect,
        inv_radii_sqd: u.inv_radii_sqd,
        inv_radii_count: u.inv_radii_count,
        has_scale: u.has_scale,
        scale: u.scale,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_elliptical_rrect_emit_code(
    rrect_type: i32,
    edge_type: u32,
    rect_name: *const c_char,
    inv_radii_name: *const c_char,
    scale_name: *const c_char,
    input_sample: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = analytic_effects::emit_elliptical_rrect_code(
        RRectType::from_i32(rrect_type),
        ClipEdgeType::from_u32(edge_type),
        cstr_to_str(rect_name),
        cstr_to_str(inv_radii_name),
        opt_cstr_to_str(scale_name),
        cstr_to_str(input_sample),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_perlin_noise_key(
    num_octaves: i32,
    noise_type: i32,
    stitch_tiles: bool,
) -> u32 {
    analytic_effects::perlin_noise_key(
        num_octaves,
        PerlinNoiseType::from_i32(noise_type),
        stitch_tiles,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_perlin_noise_emit_helper(
    stitch_tiles: bool,
    perlin_rounding_fix: bool,
    sample_x: *const c_char,
    sample_y: *const c_char,
    sample_a: *const c_char,
    sample_b: *const c_char,
    sample_c: *const c_char,
    sample_d: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = analytic_effects::emit_perlin_noise_helper_body(
        stitch_tiles,
        perlin_rounding_fix,
        cstr_to_str(sample_x),
        cstr_to_str(sample_y),
        cstr_to_str(sample_a),
        cstr_to_str(sample_b),
        cstr_to_str(sample_c),
        cstr_to_str(sample_d),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_perlin_noise_emit_main(
    noise_type: i32,
    num_octaves: i32,
    stitch_tiles: bool,
    noise_func_name: *const c_char,
    sample_coord: *const c_char,
    base_freq_uni: *const c_char,
    stitch_data_uni: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = analytic_effects::emit_perlin_noise_main_code(
        PerlinNoiseType::from_i32(noise_type),
        num_octaves,
        stitch_tiles,
        cstr_to_str(noise_func_name),
        cstr_to_str(sample_coord),
        cstr_to_str(base_freq_uni),
        opt_cstr_to_str(stitch_data_uni),
    );
    deliver_str(out_cb, out_ctx, &code);
}

// ============================================================================
// 6. Geometry Processors (Bezier, BitmapText, DistanceField, Shadow)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_conic_base_key(
    coverage_scale: u8,
    uses_local_coords: bool,
) -> u32 {
    geo_procs::conic_effect_base_key(coverage_scale, uses_local_coords)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_quad_base_key(
    coverage_scale: u8,
    uses_local_coords: bool,
) -> u32 {
    geo_procs::quad_effect_base_key(coverage_scale, uses_local_coords)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_conic_emit_frag(
    v_fs_in: *const c_char,
    output_coverage: *const c_char,
    coverage_scale_uni: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_conic_frag_code(
        cstr_to_str(v_fs_in),
        cstr_to_str(output_coverage),
        opt_cstr_to_str(coverage_scale_uni),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_quad_emit_frag(
    v_fs_in: *const c_char,
    output_coverage: *const c_char,
    coverage_scale_uni: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_quad_frag_code(
        cstr_to_str(v_fs_in),
        cstr_to_str(output_coverage),
        opt_cstr_to_str(coverage_scale_uni),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_bitmap_text_has_vertex_color(format: i32) -> bool {
    geo_procs::bitmap_text_has_vertex_color(MaskFormat::from_i32(format))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_bitmap_text_emit_output(
    format: i32,
    output_color: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_bitmap_text_output_code(
        MaskFormat::from_i32(format),
        cstr_to_str(output_color),
        cstr_to_str(output_coverage),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_df_a8_key_word0(flags: u32, matrix_key: u32) -> u32 {
    geo_procs::df_a8_text_key_word0(flags, matrix_key)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_df_path_key_word0(
    flags: u32,
    matrix_key: u32,
    matrix_key_bits: u32,
    has_perspective: bool,
) -> u32 {
    geo_procs::df_path_key_word0(flags, matrix_key, matrix_key_bits, has_perspective)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_df_lcd_key_word0(flags: u32, matrix_key: u32) -> u32 {
    geo_procs::df_lcd_text_key_word0(flags, matrix_key)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_df_a8_emit_frag(
    flags: u32,
    avoid_dfdx: bool,
    st_fs_in: *const c_char,
    distance_adjust_uni: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_df_a8_frag_code(
        flags,
        avoid_dfdx,
        cstr_to_str(st_fs_in),
        opt_cstr_to_str(distance_adjust_uni),
        cstr_to_str(output_coverage),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_df_path_emit_frag(
    flags: u32,
    avoid_dfdx: bool,
    st_fs_in: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_df_path_frag_code(
        flags,
        avoid_dfdx,
        cstr_to_str(st_fs_in),
        cstr_to_str(output_coverage),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_df_lcd_emit_vert_delta(
    flags: u32,
    delta_vs_out: *const c_char,
    atlas_dims_inv_name: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_df_lcd_vert_delta(
        flags,
        cstr_to_str(delta_vs_out),
        cstr_to_str(atlas_dims_inv_name),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_df_lcd_emit_pre_lookup(
    flags: u32,
    avoid_dfdx: bool,
    uv_fs_in: *const c_char,
    st_fs_in: *const c_char,
    delta_fs_in: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_df_lcd_pre_lookup_code(
        flags,
        avoid_dfdx,
        cstr_to_str(uv_fs_in),
        cstr_to_str(st_fs_in),
        cstr_to_str(delta_fs_in),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_df_lcd_emit_post_lookup(
    flags: u32,
    distance_adjust_uni: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_df_lcd_post_lookup_code(
        flags,
        cstr_to_str(distance_adjust_uni),
        cstr_to_str(output_coverage),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_shadow_emit_frag(
    tex_lookup_expr: *const c_char,
    output_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = geo_procs::emit_rrect_shadow_frag_code(
        cstr_to_str(tex_lookup_expr),
        cstr_to_str(output_coverage),
    );
    deliver_str(out_cb, out_ctx, &code);
}

// ============================================================================
// 7. Xfer Processors (DisableColor, CoverageSetOp, CustomXfermode, PorterDuff)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_disable_color_emit(
    must_write_to_frag_color: bool,
    output_primary: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code =
        xfer_processors::emit_disable_color_code(must_write_to_frag_color, cstr_to_str(output_primary));
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_cov_set_op_blend_coeffs(
    region_op: i32,
    out_src: *mut u8,
    out_dst: *mut u8,
) {
    let (s, d) = xfer_processors::coverage_set_op_blend_coeffs(RegionOp::from_i32(region_op));
    if !out_src.is_null() {
        *out_src = s as u8;
    }
    if !out_dst.is_null() {
        *out_dst = d as u8;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_cov_set_op_emit(
    invert_coverage: bool,
    output_primary: *const c_char,
    input_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = xfer_processors::emit_coverage_set_op_code(
        invert_coverage,
        cstr_to_str(output_primary),
        cstr_to_str(input_coverage),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_custom_xfer_is_supported(mode: i32) -> bool {
    xfer_processors::custom_xfermode_is_supported(mode)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_custom_xfer_hw_eq(mode: i32) -> u8 {
    xfer_processors::custom_xfermode_hw_blend_equation(mode) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_custom_xfer_can_use_hw(
    advanced_blend_support: bool,
    coverage: i32,
    equation_disabled: bool,
) -> bool {
    xfer_processors::custom_xfermode_can_use_hw(
        advanced_blend_support,
        AnalysisCoverage::from_i32(coverage),
        equation_disabled,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_custom_xfer_barrier_type(
    has_hw_blend_eq: bool,
    advanced_coherent_support: bool,
) -> i32 {
    xfer_processors::custom_xfermode_barrier_type(has_hw_blend_eq, advanced_coherent_support) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_custom_xfer_analysis(
    blend_eq_support: i32,
    coverage: i32,
    equation_disabled: bool,
) -> u32 {
    xfer_processors::custom_xfermode_analysis_properties(
        BlendEquationSupport::from_i32(blend_eq_support),
        AnalysisCoverage::from_i32(coverage),
        equation_disabled,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_custom_xfer_emit_hw(
    output_primary: *const c_char,
    input_coverage: *const c_char,
    input_color: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = xfer_processors::emit_custom_xp_hw_code(
        cstr_to_str(output_primary),
        cstr_to_str(input_coverage),
        cstr_to_str(input_color),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[repr(C)]
pub struct FfiPorterDuffDecision {
    pub choice: i32,
    pub primary_output: u8,
    pub secondary_output: u8,
    pub equation: u8,
    pub src_coeff: u8,
    pub dst_coeff: u8,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_porter_duff_key(
    primary_output: u8,
    secondary_output: u8,
) -> u32 {
    let p = match primary_output {
        1 => OutputType::Coverage,
        2 => OutputType::Modulate,
        3 => OutputType::SAModulate,
        4 => OutputType::ISAModulate,
        5 => OutputType::ISCModulate,
        _ => OutputType::None,
    };
    let s = match secondary_output {
        1 => OutputType::Coverage,
        2 => OutputType::Modulate,
        3 => OutputType::SAModulate,
        4 => OutputType::ISAModulate,
        5 => OutputType::ISCModulate,
        _ => OutputType::None,
    };
    xfer_processors::porter_duff_key(p, s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_porter_duff_emit_output(
    output_type: u8,
    output: *const c_char,
    in_color: *const c_char,
    in_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let ot = match output_type {
        1 => OutputType::Coverage,
        2 => OutputType::Modulate,
        3 => OutputType::SAModulate,
        4 => OutputType::ISAModulate,
        5 => OutputType::ISCModulate,
        _ => OutputType::None,
    };
    let code = xfer_processors::emit_porter_duff_output_code(
        ot,
        cstr_to_str(output),
        cstr_to_str(in_color),
        cstr_to_str(in_coverage),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_pdlcd_emit(
    output_primary: *const c_char,
    alpha_uni: *const c_char,
    input_coverage: *const c_char,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let code = xfer_processors::emit_pdlcd_code(
        cstr_to_str(output_primary),
        cstr_to_str(alpha_uni),
        cstr_to_str(input_coverage),
    );
    deliver_str(out_cb, out_ctx, &code);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_pdlcd_params(
    pm4: *const f32,
    out_blend_const4: *mut f32,
    out_alpha: *mut f32,
) {
    if pm4.is_null() || out_blend_const4.is_null() || out_alpha.is_null() {
        return;
    }
    let s = slice::from_raw_parts(pm4, 4);
    let (bc, a) = xfer_processors::pdlcd_compute_params([s[0], s[1], s[2], s[3]]);
    slice::from_raw_parts_mut(out_blend_const4, 4).copy_from_slice(&bc);
    *out_alpha = a;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_porter_duff_select_xp(
    mode: i32,
    color_is_opaque: bool,
    color_is_constant: bool,
    coverage: i32,
    dual_source_blending: bool,
    dst_read_in_shader: bool,
    should_collapse_src_over: bool,
    clamp_type: i32,
    out: *mut FfiPorterDuffDecision,
) {
    if out.is_null() {
        return;
    }
    let bm = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    let d = xfer_processors::porter_duff_select_xp(
        bm,
        color_is_opaque,
        color_is_constant,
        AnalysisCoverage::from_i32(coverage),
        dual_source_blending,
        dst_read_in_shader,
        should_collapse_src_over,
        ClampType::from_i32(clamp_type),
    );
    *out = FfiPorterDuffDecision {
        choice: d.choice as i32,
        primary_output: d.formula.primary_output as u8,
        secondary_output: d.formula.secondary_output as u8,
        equation: d.formula.equation as u8,
        src_coeff: d.formula.src_coeff as u8,
        dst_coeff: d.formula.dst_coeff as u8,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_porter_duff_select_src_over(
    color_is_opaque: bool,
    color_is_constant: bool,
    coverage: i32,
    dual_source_blending: bool,
    dst_read_in_shader: bool,
    should_collapse_src_over: bool,
    out: *mut FfiPorterDuffDecision,
) {
    if out.is_null() {
        return;
    }
    let d = xfer_processors::porter_duff_select_src_over_xp(
        color_is_opaque,
        color_is_constant,
        AnalysisCoverage::from_i32(coverage),
        dual_source_blending,
        dst_read_in_shader,
        should_collapse_src_over,
    );
    *out = FfiPorterDuffDecision {
        choice: d.choice as i32,
        primary_output: d.formula.primary_output as u8,
        secondary_output: d.formula.secondary_output as u8,
        equation: d.formula.equation as u8,
        src_coeff: d.formula.src_coeff as u8,
        dst_coeff: d.formula.dst_coeff as u8,
    };
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_porter_duff_analysis(
    mode: i32,
    color_is_opaque: bool,
    color_is_constant: bool,
    coverage: i32,
    dual_source_blending: bool,
    dst_read_in_shader: bool,
    clamp_type: i32,
) -> u32 {
    let bm = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    xfer_processors::porter_duff_analysis_properties(
        bm,
        color_is_opaque,
        color_is_constant,
        AnalysisCoverage::from_i32(coverage),
        dual_source_blending,
        dst_read_in_shader,
        ClampType::from_i32(clamp_type),
    )
}

// ============================================================================
// 8. Gradients (GrGradientBitmapCache & GrGradientShader)
// ============================================================================

pub struct FfiGradientBitmapCache {
    inner: GradientBitmapCache,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_effects_grad_cache_new(
    max_entries: i32,
    resolution: i32,
) -> *mut FfiGradientBitmapCache {
    Box::into_raw(Box::new(FfiGradientBitmapCache {
        inner: GradientBitmapCache::new(max_entries.max(0) as usize, resolution),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_cache_free(
    cache: *mut FfiGradientBitmapCache,
) {
    if !cache.is_null() {
        drop(Box::from_raw(cache));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_cache_len(
    cache: *const FfiGradientBitmapCache,
) -> usize {
    if cache.is_null() {
        0
    } else {
        (*cache).inner.len()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_cache_find(
    cache: *mut FfiGradientBitmapCache,
    key: *const u8,
    key_len: usize,
    out_token: *mut u64,
) -> bool {
    if cache.is_null() || key.is_null() {
        return false;
    }
    let k = slice::from_raw_parts(key, key_len);
    if let Some(tok) = (*cache).inner.find(k) {
        if !out_token.is_null() {
            *out_token = tok;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_cache_add(
    cache: *mut FfiGradientBitmapCache,
    key: *const u8,
    key_len: usize,
    token: u64,
    out_evicted_token: *mut u64,
) -> bool {
    if cache.is_null() || key.is_null() {
        return false;
    }
    let k = slice::from_raw_parts(key, key_len);
    if let Some(evicted) = (*cache).inner.add(k, token) {
        if !out_evicted_token.is_null() {
            *out_evicted_token = evicted;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_cache_build_key(
    colors_flat: *const f32, // 4 * count floats
    positions: *const f32,   // count floats
    count: usize,
    alpha_type: i32,
    color_type: i32,
    in_premul: i32,
    interp_cs: i32,
    hue_method: i32,
    has_dst_cs: bool,
    dst_xyz_hash: u32,
    dst_tf_hash: u32,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    if colors_flat.is_null() || positions.is_null() || count == 0 {
        return;
    }
    let cf = slice::from_raw_parts(colors_flat, count * 4);
    let mut colors = Vec::with_capacity(count);
    for i in 0..count {
        colors.push([cf[i * 4], cf[i * 4 + 1], cf[i * 4 + 2], cf[i * 4 + 3]]);
    }
    let pos = slice::from_raw_parts(positions, count);
    let dst_hashes = if has_dst_cs {
        Some((dst_xyz_hash, dst_tf_hash))
    } else {
        None
    };
    let key = gradients::build_gradient_cache_key(
        &colors,
        pos,
        alpha_type,
        color_type,
        in_premul,
        interp_cs,
        hue_method,
        dst_hashes,
    );
    if let Some(f) = out_cb {
        f(out_ctx, key.as_ptr() as *const c_char, key.len());
    }
}

/// Result structure for `skia_rs_ganesh_effects_grad_select_colorizer`.
/// `kind`:
///   0 = TexturedFallback
///   1 = SingleInterval (`single_start`, `single_end`)
///   2 = DualInterval (`dual_scale`, `dual_bias`, `dual_threshold`)
///   3 = UnrolledBinary (`interval_count`, `thresholds1_7`, `thresholds9_13`, scales/biases written to out buffers)
///   4 = LoopingBinary (`interval_count`, scales/biases/thresholds written to out buffers)
///   5 = Buffered (`buffered_start_idx`, `buffered_count`, `buffered_loop_count`)
#[repr(C)]
pub struct FfiColorizerPlan {
    pub kind: i32,
    pub single_start: [f32; 4],
    pub single_end: [f32; 4],
    pub dual_scale: [[f32; 4]; 2],
    pub dual_bias: [[f32; 4]; 2],
    pub dual_threshold: f32,
    pub interval_count: usize,
    pub thresholds1_7: [f32; 4],
    pub thresholds9_13: [f32; 4],
    pub buffered_start_idx: usize,
    pub buffered_count: usize,
    pub buffered_loop_count: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_select_colorizer(
    colors_flat: *const f32,
    positions: *const f32,
    count: usize,
    float_is_32_bits: bool,
    nonconstant_array_index_support: bool,
    max_texture_size: i32,
    out_scales_flat: *mut f32,     // capacity >= 64 * 4 floats
    out_biases_flat: *mut f32,     // capacity >= 64 * 4 floats
    out_thresholds: *mut f32,      // capacity >= 64 floats
    out_plan: *mut FfiColorizerPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let mut plan_c = FfiColorizerPlan {
        kind: 0,
        single_start: [0.0; 4],
        single_end: [0.0; 4],
        dual_scale: [[0.0; 4]; 2],
        dual_bias: [[0.0; 4]; 2],
        dual_threshold: 0.0,
        interval_count: 0,
        thresholds1_7: [0.0; 4],
        thresholds9_13: [0.0; 4],
        buffered_start_idx: 0,
        buffered_count: 0,
        buffered_loop_count: 0,
    };
    if colors_flat.is_null() || positions.is_null() || count == 0 {
        *out_plan = plan_c;
        return;
    }

    let cf = slice::from_raw_parts(colors_flat, count * 4);
    let mut colors = Vec::with_capacity(count);
    for i in 0..count {
        colors.push([cf[i * 4], cf[i * 4 + 1], cf[i * 4 + 2], cf[i * 4 + 3]]);
    }
    let pos = slice::from_raw_parts(positions, count);

    match gradients::select_uniform_colorizer(
        &colors,
        pos,
        float_is_32_bits,
        nonconstant_array_index_support,
        max_texture_size,
    ) {
        ColorizerPlan::TexturedFallback => {
            plan_c.kind = 0;
        }
        ColorizerPlan::SingleInterval { start, end } => {
            plan_c.kind = 1;
            plan_c.single_start = start;
            plan_c.single_end = end;
        }
        ColorizerPlan::DualInterval {
            scale,
            bias,
            threshold,
        } => {
            plan_c.kind = 2;
            plan_c.dual_scale = scale;
            plan_c.dual_bias = bias;
            plan_c.dual_threshold = threshold;
        }
        ColorizerPlan::UnrolledBinary {
            interval_count,
            scales,
            biases,
            thresholds1_7,
            thresholds9_13,
        } => {
            plan_c.kind = 3;
            plan_c.interval_count = interval_count;
            plan_c.thresholds1_7 = thresholds1_7;
            plan_c.thresholds9_13 = thresholds9_13;
            if !out_scales_flat.is_null() && !out_biases_flat.is_null() {
                let s_dst = slice::from_raw_parts_mut(out_scales_flat, interval_count * 4);
                let b_dst = slice::from_raw_parts_mut(out_biases_flat, interval_count * 4);
                for i in 0..interval_count {
                    s_dst[i * 4..i * 4 + 4].copy_from_slice(&scales[i]);
                    b_dst[i * 4..i * 4 + 4].copy_from_slice(&biases[i]);
                }
            }
        }
        ColorizerPlan::LoopingBinary {
            interval_count,
            scales,
            biases,
            thresholds,
        } => {
            plan_c.kind = 4;
            plan_c.interval_count = interval_count;
            if !out_scales_flat.is_null() && !out_biases_flat.is_null() && !out_thresholds.is_null()
            {
                let s_dst = slice::from_raw_parts_mut(out_scales_flat, interval_count * 4);
                let b_dst = slice::from_raw_parts_mut(out_biases_flat, interval_count * 4);
                let t_dst = slice::from_raw_parts_mut(out_thresholds, interval_count);
                for i in 0..interval_count {
                    s_dst[i * 4..i * 4 + 4].copy_from_slice(&scales[i]);
                    b_dst[i * 4..i * 4 + 4].copy_from_slice(&biases[i]);
                    t_dst[i] = thresholds[i];
                }
            }
        }
        ColorizerPlan::Buffered {
            start_idx,
            count,
            loop_count,
        } => {
            plan_c.kind = 5;
            plan_c.buffered_start_idx = start_idx;
            plan_c.buffered_count = count;
            plan_c.buffered_loop_count = loop_count;
        }
    }
    *out_plan = plan_c;
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_all_opaque(
    colors_flat: *const f32,
    count: usize,
) -> bool {
    if colors_flat.is_null() || count == 0 {
        return true;
    }
    let cf = slice::from_raw_parts(colors_flat, count * 4);
    let mut colors = Vec::with_capacity(count);
    for i in 0..count {
        colors.push([cf[i * 4], cf[i * 4 + 1], cf[i * 4 + 2], cf[i * 4 + 3]]);
    }
    gradients::gradient_all_opaque(&colors)
}

#[repr(C)]
pub struct FfiInterpToDstPlan {
    pub need_exotic_cs_fp: bool,
    pub do_unpremul: bool,
    pub intermediate_alpha_type: i32,
    pub dst_alpha_type: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_interp_to_dst_plan(
    interp_color_space: i32,
    in_premul: bool,
    all_opaque: bool,
    out: *mut FfiInterpToDstPlan,
) {
    if out.is_null() {
        return;
    }
    let p = gradients::plan_interpolated_to_dst(interp_color_space, in_premul, all_opaque);
    *out = FfiInterpToDstPlan {
        need_exotic_cs_fp: p.need_exotic_cs_fp,
        do_unpremul: p.do_unpremul,
        intermediate_alpha_type: p.intermediate_alpha_type,
        dst_alpha_type: p.dst_alpha_type,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_emit_unrolled_sksl(
    interval_count: usize,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = gradients::emit_unrolled_colorizer_sksl(interval_count);
    deliver_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_emit_looping_sksl(
    interval_count: usize,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = gradients::emit_looping_colorizer_sksl(interval_count);
    deliver_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_emit_buffered_sksl(
    loop_count: i32,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = gradients::emit_buffered_colorizer_sksl(loop_count);
    deliver_str(out_cb, out_ctx, &s);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_effects_grad_static_sksl(
    which: i32,
    out_cb: Option<FfiStrCallback>,
    out_ctx: *mut c_void,
) {
    let s = match which {
        0 => gradients::SKSL_SINGLE_INTERVAL_COLORIZER,
        1 => gradients::SKSL_DUAL_INTERVAL_COLORIZER,
        2 => gradients::SKSL_CLAMPED_GRADIENT,
        3 => gradients::SKSL_TILED_GRADIENT,
        4 => gradients::SKSL_INTERPOLATED_TO_DST,
        5 => gradients::SKSL_LINEAR_LAYOUT,
        _ => "",
    };
    deliver_str(out_cb, out_ctx, s);
}
