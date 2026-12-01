//! C++/Rust FFI exports for Phase 4A Module P4.7 (`skia-rs-ganesh-glsl`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to
//! `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_glsl`.

use core::ffi::{c_char, c_void};
use core::slice;
use std::ffi::CStr;

use skia_rs_color::color_space_xform_steps::TfType;
use skia_rs_ganesh_glsl::blend;
use skia_rs_ganesh_glsl::fragment_processor::{self, ComposeDecision};
use skia_rs_ganesh_glsl::geometry_processor::{
    self, AttributeLayoutInput, FpCoordsDecision, FpTreeNode, LiftedVaryingPlan, SetTransformPlan,
};
use skia_rs_ganesh_glsl::processor_analysis::{
    self, ColorFPAnalysisState, ProcessorAnalysisColor, ProcessorAnalysisCoverage,
    ProcessorSetFinalizeInputs, ProcessorSetFinalizeResult,
};
use skia_rs_ganesh_glsl::program_builder;
use skia_rs_ganesh_glsl::program_pipeline;
use skia_rs_ganesh_glsl::shader_builder::{self, ColorGamutXformInput};
use skia_rs_ganesh_glsl::types::{
    ClipEdgeType, PMColor4f, SampleUsageKind, ShaderType, SkSLType, SurfaceOrigin, TextureType,
};
use skia_rs_ganesh_glsl::uniform_data::{self, RuntimeUniformDispatch, RuntimeUniformEntry};
use skia_rs_ganesh_glsl::uniform_varying::{self, Interpolation};
use skia_rs_ganesh_glsl::xfer_processor;
use skia_rs_gpu_shared::blend::{BlendEquation, BlendMode};
use skia_rs_gpu_shared::swizzle::Swizzle;

type BytesOutCb = extern "C" fn(*const u8, usize, *mut c_void);

#[inline]
unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

#[inline]
unsafe fn cstr_opt<'a>(p: *const c_char) -> Option<&'a str> {
    if p.is_null() {
        None
    } else {
        Some(CStr::from_ptr(p).to_str().unwrap_or(""))
    }
}

#[inline]
fn emit_bytes(s: &str, cb: Option<BytesOutCb>, ctx: *mut c_void) {
    if let Some(f) = cb {
        f(s.as_ptr(), s.len(), ctx);
    }
}

// ============================================================================
// 1. GrGLSLBlend
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_blend_key(mode: i32) -> i32 {
    let m = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    blend::blend_key(m)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_blend_uniform_type(
    mode: i32,
    out_sksl_type: *mut u8,
) -> bool {
    let m = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    match blend::blend_uniform_type(m) {
        Some(t) => {
            if !out_sksl_type.is_null() {
                *out_sksl_type = t as u8;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_blend_uniform_data(
    mode: i32,
    out_vals: *mut f32,
) -> usize {
    let m = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    let data = blend::blend_uniform_data(m);
    if !out_vals.is_null() && !data.is_empty() {
        let dst = slice::from_raw_parts_mut(out_vals, data.len());
        dst.copy_from_slice(data);
    }
    data.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_blend_expression(
    mode: i32,
    src_color: *const c_char,
    dst_color: *const c_char,
    blend_uni_name: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let m = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    let expr = blend::blend_expression(
        m,
        cstr_to_str(src_color),
        cstr_to_str(dst_color),
        cstr_opt(blend_uni_name),
    );
    emit_bytes(&expr, cb, ctx);
}

// ============================================================================
// 2. GrGLSLShaderBuilder / GrGLSLFragmentShaderBuilder / GrGLSLVertexGeoBuilder
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_add_feature(
    mask: *mut u32,
    feature_bit: u32,
    ext_name: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) -> bool {
    if mask.is_null() {
        return false;
    }
    match shader_builder::add_feature(&mut *mask, feature_bit, cstr_to_str(ext_name)) {
        Some(line) => {
            emit_bytes(&line, cb, ctx);
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_compile_layout_qualifiers(
    in_params: *const *const c_char,
    in_count: usize,
    out_params: *const *const c_char,
    out_count: usize,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let mut ins = Vec::with_capacity(in_count);
    if !in_params.is_null() && in_count > 0 {
        for &p in slice::from_raw_parts(in_params, in_count) {
            ins.push(cstr_to_str(p));
        }
    }
    let mut outs = Vec::with_capacity(out_count);
    if !out_params.is_null() && out_count > 0 {
        for &p in slice::from_raw_parts(out_params, out_count) {
            outs.push(cstr_to_str(p));
        }
    }
    let res = shader_builder::compile_layout_qualifiers(&ins, &outs);
    emit_bytes(&res, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_format_function_decl(
    return_type: u8,
    mangled_name: *const c_char,
    arg_decls: *const *const c_char,
    arg_count: usize,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let ty = SkSLType::from_u8(return_type).unwrap_or(SkSLType::Void);
    let mut args = Vec::with_capacity(arg_count);
    if !arg_decls.is_null() && arg_count > 0 {
        for &p in slice::from_raw_parts(arg_decls, arg_count) {
            args.push(cstr_to_str(p));
        }
    }
    let decl = shader_builder::format_function_decl(ty, cstr_to_str(mangled_name), &args);
    emit_bytes(&decl, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_format_texture_lookup(
    sampler: *const c_char,
    coord: *const c_char,
    swizzle_key: u16,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = shader_builder::format_texture_lookup(
        cstr_to_str(sampler),
        cstr_to_str(coord),
        Swizzle::from_key(swizzle_key),
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_format_input_load(
    input: *const c_char,
    swizzle_key: u16,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = shader_builder::format_input_load(cstr_to_str(input), Swizzle::from_key(swizzle_key));
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_format_texture_lookup_and_blend(
    dst: *const c_char,
    mode: i32,
    xformed_lookup: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let m = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    let s = shader_builder::format_texture_lookup_and_blend(
        cstr_opt(dst),
        m,
        cstr_to_str(xformed_lookup),
    );
    emit_bytes(&s, cb, ctx);
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiColorGamutXformInput {
    pub apply_unpremul: bool,
    pub apply_src_tf: bool,
    pub src_tf_type: i32,
    pub src_tf_uniform: *const c_char,
    pub src_tf_mangled: *const c_char,
    pub apply_dst_tf: bool,
    pub dst_tf_type: i32,
    pub dst_tf_uniform: *const c_char,
    pub dst_tf_mangled: *const c_char,
    pub apply_src_ootf: bool,
    pub src_ootf_uniform: *const c_char,
    pub src_ootf_mangled: *const c_char,
    pub apply_dst_ootf: bool,
    pub dst_ootf_uniform: *const c_char,
    pub dst_ootf_mangled: *const c_char,
    pub apply_gamut_xform: bool,
    pub gamut_xform_uniform: *const c_char,
    pub gamut_xform_mangled: *const c_char,
    pub apply_premul: bool,
    pub wrapper_mangled: *const c_char,
    pub src_color: *const c_char,
}

type EmitHelperFuncCb = extern "C" fn(
    ret_type: u8,
    mangled_name: *const u8,
    mangled_len: usize,
    arg_name: *const u8,
    arg_name_len: usize,
    arg_type: u8,
    body: *const u8,
    body_len: usize,
    ctx: *mut c_void,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_emit_color_gamut_xform(
    input: *const FfiColorGamutXformInput,
    func_cb: Option<EmitHelperFuncCb>,
    call_cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    if input.is_null() {
        return;
    }
    let inp = &*input;
    let spec = ColorGamutXformInput {
        apply_unpremul: inp.apply_unpremul,
        apply_src_tf: inp.apply_src_tf,
        src_tf_type: TfType::from_i32(inp.src_tf_type),
        src_tf_uniform: cstr_to_str(inp.src_tf_uniform),
        src_tf_mangled: cstr_to_str(inp.src_tf_mangled),
        apply_dst_tf: inp.apply_dst_tf,
        dst_tf_type: TfType::from_i32(inp.dst_tf_type),
        dst_tf_uniform: cstr_to_str(inp.dst_tf_uniform),
        dst_tf_mangled: cstr_to_str(inp.dst_tf_mangled),
        apply_src_ootf: inp.apply_src_ootf,
        src_ootf_uniform: cstr_to_str(inp.src_ootf_uniform),
        src_ootf_mangled: cstr_to_str(inp.src_ootf_mangled),
        apply_dst_ootf: inp.apply_dst_ootf,
        dst_ootf_uniform: cstr_to_str(inp.dst_ootf_uniform),
        dst_ootf_mangled: cstr_to_str(inp.dst_ootf_mangled),
        apply_gamut_xform: inp.apply_gamut_xform,
        gamut_xform_uniform: cstr_to_str(inp.gamut_xform_uniform),
        gamut_xform_mangled: cstr_to_str(inp.gamut_xform_mangled),
        apply_premul: inp.apply_premul,
        wrapper_mangled: cstr_to_str(inp.wrapper_mangled),
        src_color: cstr_to_str(inp.src_color),
    };
    let res = shader_builder::emit_color_gamut_xform(&spec);
    if let Some(fcb) = func_cb {
        for f in &res.functions {
            fcb(
                f.return_type as u8,
                f.mangled_name.as_ptr(),
                f.mangled_name.len(),
                f.arg_name.as_ptr(),
                f.arg_name.len(),
                f.arg_type as u8,
                f.body.as_ptr(),
                f.body.len(),
                ctx,
            );
        }
    }
    emit_bytes(&res.call_expr, call_cb, ctx);
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiDstColorPlan {
    pub add_fb_fetch_feature: bool,
    pub set_primary_color_is_in_out: bool,
    pub use_last_frag_color: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_dst_color_plan(
    fb_fetch_support: bool,
    fb_fetch_needs_custom_output: bool,
    out_plan: *mut FfiDstColorPlan,
    code_cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let plan = shader_builder::dst_color_plan(fb_fetch_support, fb_fetch_needs_custom_output);
    if !out_plan.is_null() {
        *out_plan = FfiDstColorPlan {
            add_fb_fetch_feature: plan.add_fb_fetch_feature,
            set_primary_color_is_in_out: plan.set_primary_color_is_in_out,
            use_last_frag_color: plan.returned_name == "sk_LastFragColor",
        };
    }
    if let Some(code) = &plan.emit_code {
        emit_bytes(code, code_cb, ctx);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_should_enable_adv_blend_eq(
    equation: u8,
    must_enable_adv_blend_eqs: bool,
) -> bool {
    let eq = BlendEquation::from_u8(equation).unwrap_or(BlendEquation::Screen);
    shader_builder::should_enable_advanced_blend_equation(eq, must_enable_adv_blend_eqs)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_emit_normalized_sk_position(
    dev_pos: *const c_char,
    dev_pos_type: u8,
    snap_to_pixel_centers: bool,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let ty = SkSLType::from_u8(dev_pos_type).unwrap_or(SkSLType::Float2);
    let code = shader_builder::emit_normalized_sk_position(
        cstr_to_str(dev_pos),
        ty,
        snap_to_pixel_centers,
    );
    emit_bytes(&code, cb, ctx);
}

// ============================================================================
// 3. GrGLSLProgramBuilder
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_mangle_suffix(
    stage_index: i32,
    substage_indices: *const i32,
    substage_count: usize,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let subs = if substage_indices.is_null() || substage_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(substage_indices, substage_count)
    };
    let s = program_builder::get_mangle_suffix(stage_index, subs);
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_name_variable(
    prefix: u8,
    name: *const c_char,
    mangle: bool,
    stage_index: i32,
    substage_indices: *const i32,
    substage_count: usize,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let subs = if substage_indices.is_null() || substage_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(substage_indices, substage_count)
    };
    let s = program_builder::name_variable(prefix, cstr_to_str(name), mangle, stage_index, subs);
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_invoke_fp(
    func_name: *const c_char,
    is_blend_function: bool,
    has_coords_param: bool,
    input_color: *const c_char,
    dest_color: *const c_char,
    coords: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = program_builder::invoke_fp(
        cstr_to_str(func_name),
        is_blend_function,
        has_coords_param,
        cstr_to_str(input_color),
        cstr_to_str(dest_color),
        cstr_to_str(coords),
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_emit_dst_texture_coords(
    tex_type: i32,
    origin: i32,
    coords_uni_name: *const c_char,
    debug_comment: bool,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let tt = TextureType::from_i32(tex_type).unwrap_or(TextureType::K2D);
    let orig = SurfaceOrigin::from_i32(origin).unwrap_or(SurfaceOrigin::TopLeft);
    let s = program_builder::emit_dst_texture_coord_code(
        tt,
        orig,
        cstr_to_str(coords_uni_name),
        debug_comment,
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_check_sampler_counts(
    num_fragment_samplers: i32,
    max_fragment_samplers: i32,
) -> bool {
    program_builder::check_sampler_counts(num_fragment_samplers, max_fragment_samplers)
}

// ============================================================================
// 4. Uniform / Varying Handlers (GLSL & SPIR-V)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_use_flat_interpolation(
    interpolation: i32,
    prefer_flat: bool,
    flat_support: bool,
) -> bool {
    let interp = Interpolation::from_i32(interpolation).unwrap_or(Interpolation::Interpolated);
    uniform_varying::use_flat_interpolation(interp, prefer_flat, flat_support)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_spirv_get_ubo_offset(
    current_offset: *mut u32,
    sksl_type: u8,
    array_count: i32,
) -> u32 {
    if current_offset.is_null() {
        return 0;
    }
    let ty = SkSLType::from_u8(sksl_type).unwrap_or(SkSLType::Float);
    uniform_varying::get_ubo_offset(&mut *current_offset, ty, array_count)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_spirv_get_rt_flip_offset(current_offset: u32) -> u32 {
    uniform_varying::get_rt_flip_offset(current_offset)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_spirv_uniform_prefix(name: *const c_char) -> u8 {
    uniform_varying::spirv_uniform_name_prefix(cstr_to_str(name))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_spirv_sampler_layout(
    descriptor_set: i32,
    sampler_index: i32,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = uniform_varying::format_spirv_sampler_layout_qualifier(descriptor_set, sampler_index);
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_spirv_uniform_block(
    descriptor_set: i32,
    binding: i32,
    body: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = uniform_varying::format_spirv_uniform_block(descriptor_set, binding, cstr_to_str(body));
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_spirv_assign_locations(
    types: *const u8,
    array_counts: *const i32,
    count: usize,
    out_locations: *mut i32,
) {
    if types.is_null() || array_counts.is_null() || out_locations.is_null() || count == 0 {
        return;
    }
    let ts = slice::from_raw_parts(types, count);
    let acs = slice::from_raw_parts(array_counts, count);
    let mut pairs = Vec::with_capacity(count);
    for i in 0..count {
        pairs.push((SkSLType::from_u8(ts[i]).unwrap_or(SkSLType::Float), acs[i]));
    }
    let locs = uniform_varying::assign_spirv_locations(&pairs);
    let out = slice::from_raw_parts_mut(out_locations, count);
    out.copy_from_slice(&locs);
}

// ============================================================================
// 5. UniformDataManager / GrGLSLProgramDataManager
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_sk_matrix_to_col_major(
    m9_in: *const f32,
    m9_out: *mut f32,
) {
    if m9_in.is_null() || m9_out.is_null() {
        return;
    }
    let inp: [f32; 9] = slice::from_raw_parts(m9_in, 9).try_into().unwrap();
    let out = uniform_data::sk_matrix_to_col_major_3x3(&inp);
    slice::from_raw_parts_mut(m9_out, 9).copy_from_slice(&out);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_copy_uniforms(
    dest: *mut u8,
    src: *const u8,
    num_uniforms: i32,
    uniform_type: u8,
    write_16bit: bool,
) -> i32 {
    if dest.is_null() || src.is_null() || num_uniforms <= 0 {
        return 4;
    }
    let n = num_uniforms as usize;
    let ty = SkSLType::from_u8(uniform_type).unwrap_or(SkSLType::Float);
    let elem_bytes = if write_16bit && (ty.is_half_float_type() || ty.is_short_int_type()) {
        2
    } else {
        4
    };
    let dst_slice = slice::from_raw_parts_mut(dest, n * elem_bytes);
    let src_slice = slice::from_raw_parts(src, n * 4);
    uniform_data::copy_uniforms(dst_slice, src_slice, n, ty, write_16bit) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_write_uniform_array(
    dest: *mut u8,
    src: *const u8,
    n: i32,
    array_count: i32,
    uniform_type: u8,
    write_16bit: bool,
) {
    if dest.is_null() || src.is_null() || n <= 0 || array_count <= 0 {
        return;
    }
    let nu = n as usize;
    let ac = array_count as usize;
    let ty = SkSLType::from_u8(uniform_type).unwrap_or(SkSLType::Float);
    let elem_bytes = if write_16bit && (ty.is_half_float_type() || ty.is_short_int_type()) {
        2
    } else {
        4
    };
    let dst_bytes = ac * 4 * elem_bytes;
    let src_bytes = ac * nu * 4;
    let dst_slice = slice::from_raw_parts_mut(dest, dst_bytes);
    let src_slice = slice::from_raw_parts(src, src_bytes);
    uniform_data::write_uniform_array(dst_slice, src_slice, nu, ac, ty, write_16bit);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_write_uniform_matrices(
    dest: *mut u8,
    src: *const u8,
    n: i32,
    array_count: i32,
    uniform_type: u8,
    write_16bit: bool,
) {
    if dest.is_null() || src.is_null() || array_count <= 0 || !(n == 2 || n == 3 || n == 4) {
        return;
    }
    let nu = n as usize;
    let ac = array_count as usize;
    let ty = SkSLType::from_u8(uniform_type).unwrap_or(SkSLType::Float4x4);
    let elem_bytes = if write_16bit && (ty.is_half_float_type() || ty.is_short_int_type()) {
        2
    } else {
        4
    };
    let dst_bytes = ac * nu * 4 * elem_bytes;
    let src_bytes = ac * nu * nu * 4;
    let dst_slice = slice::from_raw_parts_mut(dest, dst_bytes);
    let src_slice = slice::from_raw_parts(src, src_bytes);
    uniform_data::write_uniform_matrices(dst_slice, src_slice, nu, ac, ty, write_16bit);
}

type RuntimeUniformDispatchCb = extern "C" fn(*const RuntimeUniformDispatch, usize, *mut c_void);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_plan_runtime_uniforms(
    entries: *const RuntimeUniformEntry,
    entry_count: usize,
    specialized: *const bool,
    specialized_count: usize,
    cb: Option<RuntimeUniformDispatchCb>,
    ctx: *mut c_void,
) {
    let es = if entries.is_null() || entry_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(entries, entry_count)
    };
    let sp = if specialized.is_null() || specialized_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(specialized, specialized_count)
    };
    let plan = uniform_data::plan_runtime_effect_uniforms(es, sp);
    if let Some(f) = cb {
        f(plan.as_ptr(), plan.len(), ctx);
    }
}

// ============================================================================
// 6. ProcessorAnalysis / ProcessorSet / Paint
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_color_fp_analysis_init(
    input: ProcessorAnalysisColor,
) -> ColorFPAnalysisState {
    ColorFPAnalysisState::new(input)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_color_fp_analysis_step_const(
    state: *mut ColorFPAnalysisState,
    new_output: PMColor4f,
) {
    if !state.is_null() {
        (*state).step_constant_output(new_output);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_color_fp_analysis_step_non_const(
    state: *mut ColorFPAnalysisState,
    preserves_opaque: bool,
    compat_with_caa: bool,
    uses_sample_coords: bool,
    will_read_dst_color: bool,
) {
    if !state.is_null() {
        (*state).step_non_constant(
            preserves_opaque,
            compat_with_caa,
            uses_sample_coords,
            will_read_dst_color,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_color_fp_analysis_requires_dst_tex(
    will_read_dst_color: bool,
    dst_read_in_shader_support: bool,
) -> bool {
    will_read_dst_color && !dst_read_in_shader_support
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_compute_output_coverage(
    coverage_input: i32,
    has_coverage_fp: bool,
    has_clip_fp: bool,
) -> i32 {
    let cov = ProcessorAnalysisCoverage::from_i32(coverage_input)
        .unwrap_or(ProcessorAnalysisCoverage::None);
    processor_analysis::compute_output_coverage(cov, has_coverage_fp, has_clip_fp) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_finalize_processor_set(
    inputs: *const ProcessorSetFinalizeInputs,
    out_result: *mut ProcessorSetFinalizeResult,
) {
    if inputs.is_null() || out_result.is_null() {
        return;
    }
    *out_result = processor_analysis::finalize_processor_set_analysis(&*inputs);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_dump_processor_set(
    color_fp_dump: *const c_char,
    coverage_fp_dump: *const c_char,
    is_finalized: bool,
    xp_name: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = processor_analysis::format_processor_set_dump(
        cstr_opt(color_fp_dump),
        cstr_opt(coverage_fp_dump),
        is_finalized,
        cstr_opt(xp_name),
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_paint_is_constant_blended_color(
    is_clear_xp: bool,
    is_src_xp: bool,
    is_null_xp: bool,
    has_color_fp: bool,
    paint_color: PMColor4f,
    out_color: *mut PMColor4f,
) -> bool {
    match processor_analysis::paint_is_constant_blended_color(
        is_clear_xp,
        is_src_xp,
        is_null_xp,
        has_color_fp,
        paint_color,
    ) {
        Some(c) => {
            if !out_color.is_null() {
                *out_color = c;
            }
            true
        }
        None => false,
    }
}

// ============================================================================
// 7. ProgramDesc / ProgramInfo / Pipeline
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_sampler_key(tex_type: i32, swizzle_key: u16) -> u32 {
    let tt = TextureType::from_i32(tex_type).unwrap_or(TextureType::K2D);
    program_pipeline::sampler_key(tt, Swizzle::from_key(swizzle_key))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_coord_transforms_key(
    sample_kind: i32,
    has_perspective: bool,
) -> u32 {
    let sk = SampleUsageKind::from_i32(sample_kind).unwrap_or(SampleUsageKind::None);
    program_pipeline::compute_coord_transforms_key(sk, has_perspective)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_pipeline_init_flags(
    input_flags: u8,
    has_stencil_clip: bool,
    scissor_enabled: bool,
) -> u8 {
    program_pipeline::pipeline_init_flags(input_flags, has_stencil_clip, scissor_enabled)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_pipeline_key_flags(flags: u8) -> u32 {
    program_pipeline::pipeline_key_flags(flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_pipeline_dst_texture_uniforms(
    tex_type: i32,
    width: i32,
    height: i32,
    offset_x: i32,
    offset_y: i32,
    out_v4: *mut f32,
) {
    if out_v4.is_null() {
        return;
    }
    let tt = TextureType::from_i32(tex_type).unwrap_or(TextureType::K2D);
    let u = program_pipeline::pipeline_dst_texture_uniforms(tt, width, height, offset_x, offset_y);
    slice::from_raw_parts_mut(out_v4, 4).copy_from_slice(&u);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_program_info_num_samples(
    target_num_samples: i32,
    uses_msaa_surface: bool,
    internal_msaa_count: i32,
) -> i32 {
    program_pipeline::program_info_num_samples(
        target_num_samples,
        uses_msaa_surface,
        internal_msaa_count,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_program_info_has_vk_resolve(
    supports_vk_input: bool,
    target_num_samples: i32,
    is_texture_proxy: bool,
) -> bool {
    program_pipeline::program_info_has_vk_resolve_attachment_with_input(
        supports_vk_input,
        target_num_samples,
        is_texture_proxy,
    )
}

// ============================================================================
// 8. GeometryProcessor / DefaultGeoProcFactory
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_attr_implicit_layout(
    attrs: *const AttributeLayoutInput,
    count: usize,
    out_count: *mut i32,
    out_stride: *mut usize,
) {
    let slice_a = if attrs.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(attrs, count)
    };
    let (c, s) = geometry_processor::compute_implicit_attribute_layout(slice_a);
    if !out_count.is_null() {
        *out_count = c;
    }
    if !out_stride.is_null() {
        *out_stride = s;
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiAttrKeyEntry {
    pub cpu_type: u8,
    pub gpu_type: u8,
    pub offset: u16,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_attr_key_entries(
    attrs: *const AttributeLayoutInput,
    count: usize,
    out_entries: *mut FfiAttrKeyEntry,
) {
    if attrs.is_null() || out_entries.is_null() || count == 0 {
        return;
    }
    let slice_a = slice::from_raw_parts(attrs, count);
    let entries = geometry_processor::compute_attribute_key_entries(slice_a);
    let out = slice::from_raw_parts_mut(out_entries, count);
    for (i, (c, g, o)) in entries.into_iter().enumerate() {
        out[i] = FfiAttrKeyEntry {
            cpu_type: c,
            gpu_type: g,
            offset: o,
        };
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_setup_uniform_color(
    output_name: *const c_char,
    var_name: *const c_char,
    must_obfuscate: bool,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = geometry_processor::emit_setup_uniform_color(
        cstr_to_str(output_name),
        cstr_to_str(var_name),
        must_obfuscate,
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_plan_set_transform(
    uniform_valid: bool,
    has_prev: bool,
    prev_m9: *const f32,
    matrix_m9: *const f32,
    is_scale_translate: bool,
    reduced_shader_mode: bool,
    out_v4: *mut f32,
) -> i32 {
    if matrix_m9.is_null() {
        return 0;
    }
    let m9: [f32; 9] = slice::from_raw_parts(matrix_m9, 9).try_into().unwrap();
    let prev: Option<[f32; 9]> = if has_prev && !prev_m9.is_null() {
        Some(slice::from_raw_parts(prev_m9, 9).try_into().unwrap())
    } else {
        None
    };
    match geometry_processor::plan_set_transform(
        uniform_valid,
        prev.as_ref(),
        &m9,
        is_scale_translate,
        reduced_shader_mode,
    ) {
        SetTransformPlan::NoOp => 0,
        SetTransformPlan::Set4fv(v4) => {
            if !out_v4.is_null() {
                slice::from_raw_parts_mut(out_v4, 4).copy_from_slice(&v4);
            }
            1
        }
        SetTransformPlan::SetSkMatrix => 2,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_plan_vertex_position_uniform(
    is_identity: bool,
    is_scale_translate: bool,
    reduced_shader_mode: bool,
    out_uniform_type: *mut u8,
) -> bool {
    match geometry_processor::plan_vertex_position_uniform(
        is_identity,
        is_scale_translate,
        reduced_shader_mode,
    ) {
        Some(ty) => {
            if !out_uniform_type.is_null() {
                *out_uniform_type = ty as u8;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_emit_vertex_position(
    in_pos_type: u8,
    in_pos_name: *const c_char,
    out_name: *const c_char,
    mangled_matrix_name: *const c_char,
    is_identity: bool,
    is_scale_translate: bool,
    has_perspective: bool,
    reduced_shader_mode: bool,
    nonsquare_matrix_support: bool,
    out_pos_type: *mut u8,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let ty = SkSLType::from_u8(in_pos_type).unwrap_or(SkSLType::Float2);
    let res = geometry_processor::emit_vertex_position_code(
        ty,
        cstr_to_str(in_pos_name),
        cstr_to_str(out_name),
        cstr_opt(mangled_matrix_name),
        is_identity,
        is_scale_translate,
        has_perspective,
        reduced_shader_mode,
        nonsquare_matrix_support,
    );
    if !out_pos_type.is_null() {
        *out_pos_type = res.out_type as u8;
    }
    emit_bytes(&res.code, cb, ctx);
}

type CollectTransformsCb = extern "C" fn(
    needs_base_local_coord: bool,
    decisions: *const FpCoordsDecision,
    decision_count: usize,
    lifted: *const LiftedVaryingPlan,
    lifted_count: usize,
    ctx: *mut c_void,
);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_solve_collect_transforms(
    nodes: *const FpTreeNode,
    node_count: usize,
    roots: *const usize,
    root_count: usize,
    child_offsets: *const usize,
    child_indices: *const usize,
    child_total: usize,
    local_coords_shader: i32,
    local_coords_type: u8,
    position_type: u8,
    cb: Option<CollectTransformsCb>,
    ctx: *mut c_void,
) {
    let node_slice = if nodes.is_null() || node_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(nodes, node_count)
    };
    let root_slice = if roots.is_null() || root_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(roots, root_count)
    };
    let mut children = Vec::with_capacity(node_count);
    if !child_offsets.is_null() && node_count > 0 {
        let offsets = slice::from_raw_parts(child_offsets, node_count + 1);
        let flat = if child_indices.is_null() || child_total == 0 {
            &[]
        } else {
            slice::from_raw_parts(child_indices, child_total)
        };
        for i in 0..node_count {
            let start = offsets[i];
            let end = offsets[i + 1].min(flat.len());
            children.push(flat[start..end].to_vec());
        }
    } else {
        children.resize_with(node_count, Vec::new);
    }

    let plan = geometry_processor::solve_collect_transforms(
        node_slice,
        root_slice,
        &children,
        ShaderType::from_i32(local_coords_shader).unwrap_or(ShaderType::Vertex),
        SkSLType::from_u8(local_coords_type).unwrap_or(SkSLType::Void),
        SkSLType::from_u8(position_type).unwrap_or(SkSLType::Void),
    );
    if let Some(f) = cb {
        f(
            plan.needs_base_local_coord_varying,
            plan.decisions.as_ptr(),
            plan.decisions.len(),
            plan.lifted_varyings.as_ptr(),
            plan.lifted_varyings.len(),
            ctx,
        );
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_emit_single_transform_code(
    varying_vs_out: *const c_char,
    varying_type: u8,
    transform_expr: *const c_char,
    input_coords_name: *const c_char,
    input_coords_type: u8,
    nonsquare_matrix_support: bool,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = geometry_processor::emit_single_transform_code(
        cstr_to_str(varying_vs_out),
        SkSLType::from_u8(varying_type).unwrap_or(SkSLType::Float2),
        cstr_to_str(transform_expr),
        cstr_to_str(input_coords_name),
        SkSLType::from_u8(input_coords_type).unwrap_or(SkSLType::Float2),
        nonsquare_matrix_support,
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_default_gp_flags(
    color_type: i32,
    coverage_type: i32,
    local_coords_type: i32,
    out_flags: *mut u32,
    out_local_coords_will_be_read: *mut bool,
) {
    let (flags, reads_lc) =
        geometry_processor::compute_default_gp_flags(color_type, coverage_type, local_coords_type);
    if !out_flags.is_null() {
        *out_flags = flags;
    }
    if !out_local_coords_will_be_read.is_null() {
        *out_local_coords_will_be_read = reads_lc;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_default_gp_key_base(
    flags: u32,
    coverage: u8,
    local_coords_will_be_read: bool,
    has_explicit_local_coords: bool,
    out_uses_local_matrix: *mut bool,
) -> u32 {
    let (key, uses_lm) = geometry_processor::default_gp_key_base(
        flags,
        coverage,
        local_coords_will_be_read,
        has_explicit_local_coords,
    );
    if !out_uses_local_matrix.is_null() {
        *out_uses_local_matrix = uses_lm;
    }
    key
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_default_gp_device_space_matrix(
    local_coords_type: i32,
    view_matrix_9: *const f32,
    has_local_matrix: bool,
    local_matrix_9: *const f32,
    out_inverse_9: *mut f32,
) -> bool {
    if view_matrix_9.is_null() || out_inverse_9.is_null() {
        return false;
    }
    let vm: [f32; 9] = slice::from_raw_parts(view_matrix_9, 9).try_into().unwrap();
    let lm: Option<[f32; 9]> = if has_local_matrix && !local_matrix_9.is_null() {
        Some(slice::from_raw_parts(local_matrix_9, 9).try_into().unwrap())
    } else {
        None
    };
    match geometry_processor::compute_device_space_local_matrix(
        local_coords_type,
        &vm,
        lm.as_ref(),
    ) {
        Some(inv) => {
            slice::from_raw_parts_mut(out_inverse_9, 9).copy_from_slice(&inv);
            true
        }
        None => false,
    }
}

// ============================================================================
// 9. XferProcessor
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_xp_postprocess_props(
    props: u32,
    coverage: i32,
    dst_read_in_shader_support: bool,
) -> u32 {
    let cov =
        ProcessorAnalysisCoverage::from_i32(coverage).unwrap_or(ProcessorAnalysisCoverage::None);
    xfer_processor::postprocess_xp_analysis_properties(props, cov, dst_read_in_shader_support)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_xp_adjust_lcd_coverage(
    src_coverage: *const c_char,
    is_lcd: bool,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    if let Some(s) = xfer_processor::emit_adjust_for_lcd_coverage(cstr_opt(src_coverage), is_lcd) {
        emit_bytes(&s, cb, ctx);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_xp_dst_read_discard(
    has_dst_tex_sampler: bool,
    input_coverage: *const c_char,
    does_write_stencil: bool,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    if let Some(s) = xfer_processor::emit_dst_read_zero_coverage_discard(
        has_dst_tex_sampler,
        cstr_opt(input_coverage),
        does_write_stencil,
    ) {
        emit_bytes(&s, cb, ctx);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_xp_write_swizzle(
    swizzle_key: u16,
    out_color: *const c_char,
    out_color_secondary: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = xfer_processor::emit_write_swizzle(
        Swizzle::from_key(swizzle_key),
        cstr_to_str(out_color),
        cstr_opt(out_color_secondary),
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_xp_default_coverage_modulation(
    src_coverage: *const c_char,
    dst_color: *const c_char,
    out_color: *const c_char,
    is_lcd: bool,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = xfer_processor::emit_default_coverage_modulation(
        cstr_opt(src_coverage),
        cstr_to_str(dst_color),
        cstr_to_str(out_color),
        is_lcd,
    );
    emit_bytes(&s, cb, ctx);
}

// ============================================================================
// 10. FragmentProcessor / FragmentProcessors / ProcessorUnitTest
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_fp_propagate_child_flags(
    parent_flags: u32,
    child_will_read_dst: bool,
    child_uses_coords: bool,
    sample_kind: i32,
) -> u32 {
    let sk = SampleUsageKind::from_i32(sample_kind).unwrap_or(SampleUsageKind::None);
    fragment_processor::propagate_register_child_flags(
        parent_flags,
        child_will_read_dst,
        child_uses_coords,
        sk,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_fp_invoke_child(
    child_func_name: *const c_char,
    child_is_blend: bool,
    child_has_coords: bool,
    input_color: *const c_char,
    dest_color: *const c_char,
    parent_is_blend: bool,
    parent_dest_color: *const c_char,
    sksl_coords: *const u8,
    sksl_coords_len: usize,
    args_sample_coord: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let coords_sv = if sksl_coords.is_null() || sksl_coords_len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(sksl_coords, sksl_coords_len)).unwrap_or("")
    };
    let s = fragment_processor::format_invoke_child(
        cstr_to_str(child_func_name),
        child_is_blend,
        child_has_coords,
        cstr_to_str(input_color),
        cstr_opt(dest_color),
        parent_is_blend,
        cstr_to_str(parent_dest_color),
        coords_sv,
        cstr_to_str(args_sample_coord),
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_fp_invoke_child_with_matrix(
    child_func_name: *const c_char,
    child_is_blend: bool,
    child_has_coords: bool,
    child_has_perspective: bool,
    nonsquare_matrix_support: bool,
    matrix_name: *const c_char,
    input_color: *const c_char,
    dest_color: *const c_char,
    parent_is_blend: bool,
    parent_dest_color: *const c_char,
    args_sample_coord: *const c_char,
    cb: Option<BytesOutCb>,
    ctx: *mut c_void,
) {
    let s = fragment_processor::format_invoke_child_with_matrix(
        cstr_to_str(child_func_name),
        child_is_blend,
        child_has_coords,
        child_has_perspective,
        nonsquare_matrix_support,
        cstr_to_str(matrix_name),
        cstr_to_str(input_color),
        cstr_opt(dest_color),
        parent_is_blend,
        cstr_to_str(parent_dest_color),
        cstr_to_str(args_sample_coord),
    );
    emit_bytes(&s, cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_fp_compose_decision(leading_to_eliminate: i32) -> i32 {
    fragment_processor::compose_decision(leading_to_eliminate) as i32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_fp_split_color_matrix(
    matrix20: *const f32,
    out_m44: *mut f32,
    out_v4: *mut f32,
) {
    if matrix20.is_null() || out_m44.is_null() || out_v4.is_null() {
        return;
    }
    let m20: [f32; 20] = slice::from_raw_parts(matrix20, 20).try_into().unwrap();
    let (m44, v4) = fragment_processor::split_color_matrix_20(&m20);
    slice::from_raw_parts_mut(out_m44, 16).copy_from_slice(&m44);
    slice::from_raw_parts_mut(out_v4, 4).copy_from_slice(&v4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_fp_rect_uniform(
    edge_type: i32,
    rect4: *const f32,
    out_rect4: *mut f32,
) {
    if rect4.is_null() || out_rect4.is_null() {
        return;
    }
    let et = ClipEdgeType::from_i32(edge_type).unwrap_or(ClipEdgeType::FillBW);
    let r: [f32; 4] = slice::from_raw_parts(rect4, 4).try_into().unwrap();
    let out = fragment_processor::rect_fp_uniform(et, r);
    slice::from_raw_parts_mut(out_rect4, 4).copy_from_slice(&out);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_fp_circle_uniform(
    edge_type: i32,
    cx: f32,
    cy: f32,
    radius: f32,
    out_circle4: *mut f32,
) -> bool {
    let et = ClipEdgeType::from_i32(edge_type).unwrap_or(ClipEdgeType::FillBW);
    match fragment_processor::circle_fp_uniform(et, [cx, cy], radius) {
        Some(v) => {
            if !out_circle4.is_null() {
                slice::from_raw_parts_mut(out_circle4, 4).copy_from_slice(&v);
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_fp_ellipse_uniforms(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    float_is_32bits: bool,
    out_ellipse4: *mut f32,
    out_scale2: *mut f32,
) -> bool {
    match fragment_processor::ellipse_fp_uniforms([cx, cy], [rx, ry], float_is_32bits) {
        Some((e, s)) => {
            if !out_ellipse4.is_null() {
                slice::from_raw_parts_mut(out_ellipse4, 4).copy_from_slice(&e);
            }
            if !out_scale2.is_null() {
                slice::from_raw_parts_mut(out_scale2, 2).copy_from_slice(&s);
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_conical_strip_r0_sq(
    start_radius: f32,
    center_x1: f32,
) -> f32 {
    fragment_processor::conical_strip_r0_squared(start_radius, center_x1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_conical_radial_params(
    start_radius: f32,
    diff_radius: f32,
    cx: f32,
    cy: f32,
    out_r0: *mut f32,
    out_length_scale: *mut f32,
    out_m9: *mut f32,
) {
    let (r0, ls, m9) =
        fragment_processor::conical_radial_params(start_radius, diff_radius, [cx, cy]);
    if !out_r0.is_null() {
        *out_r0 = r0;
    }
    if !out_length_scale.is_null() {
        *out_length_scale = ls;
    }
    if !out_m9.is_null() {
        slice::from_raw_parts_mut(out_m9, 9).copy_from_slice(&m9);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_conical_focal_derived(
    focal_x: f32,
    r1: f32,
    out_is_radius_increasing: *mut bool,
    out_inv_r1: *mut f32,
) {
    let (inc, inv_r1) = fragment_processor::conical_focal_derived(focal_x, r1);
    if !out_is_radius_increasing.is_null() {
        *out_is_radius_increasing = inc;
    }
    if !out_inv_r1.is_null() {
        *out_inv_r1 = inv_r1;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_image_needs_subset(
    img_w: i32,
    img_h: i32,
    subset4: *const f32,
) -> bool {
    if subset4.is_null() {
        return false;
    }
    let s: [f32; 4] = slice::from_raw_parts(subset4, 4).try_into().unwrap();
    fragment_processor::image_shader_needs_subset(img_w, img_h, s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_glsl_select_alpha_only_view(
    is_alpha_flags: *const bool,
    count: usize,
    pick: usize,
) -> i32 {
    if is_alpha_flags.is_null() || count == 0 {
        return -1;
    }
    let flags = slice::from_raw_parts(is_alpha_flags, count);
    match fragment_processor::select_alpha_only_view_index(flags, pick) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

// Keep ComposeDecision imported & checked for ABI stability.
const _: i32 = ComposeDecision::ComposeBoth as i32;
