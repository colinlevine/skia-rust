//! C++/Rust FFI exports for Phase 4B Module P4.20 (`skia-rs-graphite-shaders`).
//!
//! Thin `extern "C"` boundary delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia-rs-graphite-shaders`.

use core::ffi::{c_char, c_void};
use core::slice;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use skia_rs_color::image_info::ColorType;
use skia_rs_gpu_shared::blend::BlendMode;
use skia_rs_gpu_shared::blend_formula::OutputType;
use skia_rs_sksl_core::type_shared::SkSLType;

use skia_rs_graphite_shaders::graphite_modules;
use skia_rs_graphite_shaders::key_context;
use skia_rs_graphite_shaders::key_helpers::{
    self, BlendModeSnippet, CsXformInput, CsXformStage, GradientType,
};
use skia_rs_graphite_shaders::paint_params;
use skia_rs_graphite_shaders::paint_params_key::{self, SnippetLookup};
use skia_rs_graphite_shaders::pipelines::{
    self, FxBuildHasher, PipelineManagerState, PipelinePriority,
};
use skia_rs_graphite_shaders::runtime_effect_dict::RuntimeEffectDictState;
use skia_rs_graphite_shaders::serialization_utils::{
    self, SerializedAttachmentDesc, SerializedPipelineDesc, SerializedRenderPassDesc,
};
use skia_rs_graphite_shaders::shader_code_dict::{self, ShaderSnippetDesc};
use skia_rs_graphite_shaders::shader_info;
use skia_rs_graphite_shaders::types::{
    known_rte_name, BackendApi, Coverage, DstReadStrategy, Layout, ResourceBindingRequirements,
    UniformSpec,
};

pub type BytesCallback = extern "C" fn(*mut c_void, *const u8, usize);
pub type Int32SpanCallback = extern "C" fn(*mut c_void, *const i32, usize);
pub type SamplerDescCallback = extern "C" fn(*mut c_void, u32, u32, u32);
pub type SnippetLookupCallback = extern "C" fn(
    *mut c_void,
    i32,
    *mut *const c_char,
    *mut i32,
    *mut bool,
) -> bool;
pub type IsUdKnownCallback = extern "C" fn(*mut c_void, i32) -> bool;
pub type FormatSamplerCallback = extern "C" fn(*mut c_void, u32, u64, BytesCallback, *mut c_void);

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiShaderStrSlice {
    pub ptr: *const u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiShaderVec2 {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiShaderVec4 {
    pub vals: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiDepthSettings {
    pub compare_op: u8,
    pub write_enabled: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiResolvedFinalBlend {
    pub blend_mode: i32,
    pub dst_read: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiFinalizedBlend {
    pub blend_mode: i32,
    pub dst_usage: u8,
    pub use_fixed: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiConicalParams {
    pub d_radius: f32,
    pub a: f32,
    pub inv_a: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiImageSnippetSel {
    pub snippet_id: u32,
    pub do_hw: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiAtlasClipUniforms {
    pub bounds: [f32; 4],
    pub offset: [f32; 2],
    pub inv_size: [f32; 2],
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiBlendModeClass {
    pub kind: u8,
    pub snippet: u32,
    pub coeffs: [f32; 4],
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiPmStats {
    pub found: i32,
    pub created: i32,
}

#[inline]
unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(ptr, len)).unwrap_or("")
    }
}

#[inline]
unsafe fn slice_from_raw<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
fn emit_str(s: &str, cb: BytesCallback, ctx: *mut c_void) {
    cb(ctx, s.as_ptr(), s.len());
}

struct CachedSnippetLookup {
    entries: HashMap<i32, (String, i32, bool)>,
    ctx: *mut c_void,
    lookup_cb: SnippetLookupCallback,
    is_ud_known_cb: IsUdKnownCallback,
}

impl CachedSnippetLookup {
    fn new(
        ctx: *mut c_void,
        lookup_cb: SnippetLookupCallback,
        is_ud_known_cb: IsUdKnownCallback,
    ) -> Self {
        Self {
            entries: HashMap::new(),
            ctx,
            lookup_cb,
            is_ud_known_cb,
        }
    }

    fn fetch_one(&mut self, w: i32) {
        if w < 0 || self.entries.contains_key(&w) {
            return;
        }
        let (mut name_ptr, mut num_children, mut stores_sampler) =
            (core::ptr::null::<c_char>(), 0i32, false);
        if (self.lookup_cb)(
            self.ctx,
            w,
            &mut name_ptr,
            &mut num_children,
            &mut stores_sampler,
        ) {
            let name = if name_ptr.is_null() {
                String::new()
            } else {
                unsafe { core::ffi::CStr::from_ptr(name_ptr) }
                    .to_string_lossy()
                    .into_owned()
            };
            self.entries.insert(w, (name, num_children, stores_sampler));
        }
    }

    fn populate_for_key(&mut self, key_data: &[i32]) {
        for &w in key_data {
            self.fetch_one(w);
        }
    }

    fn populate_for_serialized_blob(&mut self, data: &[u8]) {
        if data.len() < 20 {
            return;
        }
        let key_len = u32::from_ne_bytes([data[16], data[17], data[18], data[19]]) as usize;
        let Some(key_bytes) = key_len.checked_mul(4) else {
            return;
        };
        let end = 20usize.saturating_add(key_bytes).min(data.len());
        for chunk in data[20..end].chunks_exact(4) {
            self.fetch_one(i32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
        }
    }
}

impl SnippetLookup for CachedSnippetLookup {
    fn snippet_info(&self, id: i32) -> Option<(&str, i32, bool)> {
        self.entries
            .get(&id)
            .map(|(n, nc, ss)| (n.as_str(), *nc, *ss))
    }

    fn is_user_defined_known_rte(&self, id: i32) -> bool {
        (self.is_ud_known_cb)(self.ctx, id)
    }
}

// ============================================================================
// 1. SkSLGraphiteModules (MUST keep exact ABI for SkSLGraphiteModules_rust.cpp)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_load_modules(
    frag: *const u8,
    frag_len: usize,
    vert: *const u8,
    vert_len: usize,
) -> bool {
    graphite_modules::load_graphite_modules(
        str_from_raw(frag, frag_len),
        str_from_raw(vert, vert_len),
    )
}

// ============================================================================
// 2. RuntimeEffectDictionary
// ============================================================================

fn rte_dict_table() -> &'static Mutex<HashMap<usize, RuntimeEffectDictState, FxBuildHasher>> {
    static TABLE: OnceLock<Mutex<HashMap<usize, RuntimeEffectDictState, FxBuildHasher>>> =
        OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(HashMap::with_hasher(FxBuildHasher::default())))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_rte_dict_set_effect(
    dict_id: usize,
    snippet_id: i32,
    hash: u32,
) -> bool {
    rte_dict_table()
        .lock()
        .unwrap()
        .entry(dict_id)
        .or_default()
        .set_effect(snippet_id, hash)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_rte_dict_set_mesh_spec(
    dict_id: usize,
    snippet_id: i32,
    hash: u32,
) -> bool {
    rte_dict_table()
        .lock()
        .unwrap()
        .entry(dict_id)
        .or_default()
        .set_mesh_spec(snippet_id, hash)
}

// ============================================================================
// 3. ShaderCodeDictionary
// ============================================================================

fn builtin_table(legacy_linear_inset: bool) -> &'static Vec<ShaderSnippetDesc> {
    static DEFAULT: OnceLock<Vec<ShaderSnippetDesc>> = OnceLock::new();
    static LEGACY: OnceLock<Vec<ShaderSnippetDesc>> = OnceLock::new();
    if legacy_linear_inset {
        LEGACY.get_or_init(|| shader_code_dict::build_builtin_snippets(Layout::Std140, true))
    } else {
        DEFAULT.get_or_init(|| shader_code_dict::build_builtin_snippets(Layout::Std140, false))
    }
}

#[repr(C)]
pub struct RsBuiltinSnippetInfo {
    pub name: *const u8,
    pub name_len: usize,
    pub static_fn: *const u8,
    pub static_fn_len: usize,
    pub requirement_flags: u32,
    pub num_uniforms: usize,
    pub num_samplers: usize,
    pub num_children: i32,
    pub preamble_kind: u8,
    pub liftable_expr_kind: u8,
    pub liftable_expr_type: u32,
    pub liftable_expr_interpolation: i32,
}

#[repr(C)]
pub struct RsUniformDesc {
    pub name: *const u8,
    pub name_len: usize,
    pub sksl_type: i8,
    pub count: i32,
    pub is_paint_color: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_builtin_count() -> usize {
    builtin_table(false).len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_builtin_info(
    idx: usize,
    legacy_linear_inset: bool,
    out: *mut RsBuiltinSnippetInfo,
) -> bool {
    let Some(s) = builtin_table(legacy_linear_inset).get(idx) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let (sfn_ptr, sfn_len) = s
        .static_function_name
        .as_deref()
        .map_or((core::ptr::null(), 0), |f| (f.as_ptr(), f.len()));
    *out = RsBuiltinSnippetInfo {
        name: s.name.as_ptr(),
        name_len: s.name.len(),
        static_fn: sfn_ptr,
        static_fn_len: sfn_len,
        requirement_flags: s.requirement_flags,
        num_uniforms: s.uniforms.len(),
        num_samplers: s.textures_and_samplers.len(),
        num_children: s.num_children,
        preamble_kind: s.preamble_kind as u8,
        liftable_expr_kind: s.liftable_expr_kind as u8,
        liftable_expr_type: s.liftable_expr_type as u32,
        liftable_expr_interpolation: s.liftable_expr_interpolation as i32,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_builtin_uniform(
    snippet_idx: usize,
    uniform_idx: usize,
    out: *mut RsUniformDesc,
) -> bool {
    let Some(u) = builtin_table(false)
        .get(snippet_idx)
        .and_then(|s| s.uniforms.get(uniform_idx))
    else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    *out = RsUniformDesc {
        name: u.name.as_ptr(),
        name_len: u.name.len(),
        sksl_type: u.ty as i8,
        count: u.count,
        is_paint_color: u.is_paint_color,
    };
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_builtin_sampler(
    snippet_idx: usize,
    sampler_idx: usize,
) -> FfiShaderStrSlice {
    builtin_table(false)
        .get(snippet_idx)
        .and_then(|s| s.textures_and_samplers.get(sampler_idx))
        .map_or(FfiShaderStrSlice::default(), |t| FfiShaderStrSlice {
            ptr: t.as_ptr(),
            len: t.len(),
        })
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_uniform_type_to_sksl_type(
    raw_type: i32,
    flags: u32,
) -> i8 {
    shader_code_dict::uniform_type_to_sksl_type(raw_type, flags) as i8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_known_rte_name(stable_key: i32) -> FfiShaderStrSlice {
    known_rte_name(stable_key).map_or(FfiShaderStrSlice::default(), |n| FfiShaderStrSlice {
        ptr: n.as_ptr(),
        len: n.len(),
    })
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_rte_requirement_flags(
    allow_shader: bool,
    allow_color_filter: bool,
    allow_blender: bool,
    all_passthrough: bool,
) -> u32 {
    shader_code_dict::runtime_effect_requirement_flags(
        allow_shader,
        allow_color_filter,
        allow_blender,
        all_passthrough,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_mangle_name(
    base: *const u8,
    base_len: usize,
    suffix: i32,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    emit_str(
        &shader_code_dict::get_mangled_name(str_from_raw(base, base_len), suffix),
        out_cb,
        ctx,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_mangle_uniform(
    ssbo_idx: *const u8,
    ssbo_len: usize,
    name: *const u8,
    name_len: usize,
    is_paint_color: bool,
    suffix: i32,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let ssbo = (!ssbo_idx.is_null() && ssbo_len > 0).then(|| str_from_raw(ssbo_idx, ssbo_len));
    let mut u = UniformSpec::new(str_from_raw(name, name_len), SkSLType::Float4, 0);
    u.is_paint_color = is_paint_color;
    emit_str(
        &shader_code_dict::get_mangled_uniform_name(ssbo, &u, suffix),
        out_cb,
        ctx,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_expression_varying_name(
    name: *const u8,
    name_len: usize,
    key_index: i32,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let s = format!(
        "{}_Var",
        shader_code_dict::get_mangled_name(str_from_raw(name, name_len), key_index)
    );
    emit_str(&s, out_cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_emit_helper_decl(
    name: *const u8,
    name_len: usize,
    key_index: i32,
    required_flags: u32,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let helper_fn = shader_code_dict::get_mangled_name(str_from_raw(name, name_len), key_index);
    let mut params = Vec::with_capacity(4);
    shader_code_dict::append_defaults(&mut params, required_flags, None);
    let s = format!("half4 {}({})", helper_fn, shader_code_dict::stitch_csv(&params));
    emit_str(&s, out_cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_format_local_matrix_expr(
    upper: *const u8,
    upper_len: usize,
    trans: *const u8,
    trans_len: usize,
    frag_coord: *const u8,
    frag_len: usize,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let u = str_from_raw(upper, upper_len);
    let s = format!(
        "float2x2({u}.xy, {u}.zw)*{} + {}",
        str_from_raw(frag_coord, frag_len),
        str_from_raw(trans, trans_len),
    );
    emit_str(&s, out_cb, ctx);
}

// ============================================================================
// 4. PaintParamsKey
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_encode_data_size(size: i32) -> i32 {
    paint_params_key::encode_data_size(size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_key_is_serializable(
    key_data: *const i32,
    key_len: usize,
    lookup_cb: SnippetLookupCallback,
    is_ud_known_cb: IsUdKnownCallback,
    ctx: *mut c_void,
) -> bool {
    let data = slice_from_raw(key_data, key_len);
    let mut lookup = CachedSnippetLookup::new(ctx, lookup_cb, is_ud_known_cb);
    lookup.populate_for_key(data);
    paint_params_key::is_serializable(&lookup, data)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_key_to_string(
    key_data: *const i32,
    key_len: usize,
    indent: i32,
    lookup_cb: SnippetLookupCallback,
    is_ud_known_cb: IsUdKnownCallback,
    fmt_sampler_cb: FormatSamplerCallback,
    ctx: *mut c_void,
    out_cb: BytesCallback,
    out_ctx: *mut c_void,
) {
    let data = slice_from_raw(key_data, key_len);
    let mut lookup = CachedSnippetLookup::new(ctx, lookup_cb, is_ud_known_cb);
    lookup.populate_for_key(data);

    extern "C" fn capture_str(str_ctx: *mut c_void, ptr: *const u8, len: usize) {
        if !str_ctx.is_null() && !ptr.is_null() && len > 0 {
            unsafe { (&mut *(str_ctx as *mut String)).push_str(str_from_raw(ptr, len)) };
        }
    }

    let fmt_sampler = |info_bits: u32, fmt64: u64| -> Option<String> {
        let mut captured = String::new();
        fmt_sampler_cb(
            ctx,
            info_bits,
            fmt64,
            capture_str,
            (&mut captured as *mut String) as *mut c_void,
        );
        (!captured.is_empty()).then_some(captured)
    };

    if indent < 0 {
        emit_str(
            &paint_params_key::paint_params_key_to_string(&lookup, &fmt_sampler, data),
            out_cb,
            out_ctx,
        );
    } else {
        let (mut out, mut cur) = (String::new(), 0usize);
        while cur < data.len() {
            cur = paint_params_key::key_to_string_node(&lookup, &fmt_sampler, &mut out, data, cur, indent);
        }
        emit_str(&out, out_cb, out_ctx);
    }
}

// ============================================================================
// 5. ShaderInfo
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct RsBlendInfo {
    pub equation: u8,
    pub src_coeff: u8,
    pub dst_coeff: u8,
    pub writes_color: bool,
}

#[repr(C)]
pub struct RsBindingReqs {
    pub backend_api: u32,
    pub uniform_buffer_layout: u8,
    pub storage_buffer_layout: u8,
    pub separate_texture_and_sampler_binding: bool,
    pub use_push_constants_for_intrinsic_constants: bool,
    pub compute_uses_distinct_idx_ranges_for_textures: bool,
    pub uniforms_set_idx: i32,
    pub texture_sampler_set_idx: i32,
    pub input_attachment_set_idx: i32,
    pub intrinsic_buffer_binding: i32,
    pub combined_uniform_buffer_binding: i32,
    pub storage_buffer_binding: i32,
    pub max_fallback_texture_size: i32,
}

impl RsBindingReqs {
    fn to_rs(&self) -> ResourceBindingRequirements {
        ResourceBindingRequirements {
            backend_api: BackendApi::from_u32(self.backend_api).unwrap_or(BackendApi::Unsupported),
            uniform_buffer_layout: Layout::from_u8(self.uniform_buffer_layout)
                .unwrap_or(Layout::Invalid),
            storage_buffer_layout: Layout::from_u8(self.storage_buffer_layout)
                .unwrap_or(Layout::Invalid),
            separate_texture_and_sampler_binding: self.separate_texture_and_sampler_binding,
            use_push_constants_for_intrinsic_constants: self
                .use_push_constants_for_intrinsic_constants,
            compute_uses_distinct_idx_ranges_for_textures: self
                .compute_uses_distinct_idx_ranges_for_textures,
            uniforms_set_idx: self.uniforms_set_idx,
            texture_sampler_set_idx: self.texture_sampler_set_idx,
            input_attachment_set_idx: self.input_attachment_set_idx,
            intrinsic_buffer_binding: self.intrinsic_buffer_binding,
            combined_uniform_buffer_binding: self.combined_uniform_buffer_binding,
            storage_buffer_binding: self.storage_buffer_binding,
            max_fallback_texture_size: self.max_fallback_texture_size,
        }
    }
}

unsafe fn uniforms_from_raw(raw: *const RsUniformDesc, count: usize) -> Vec<UniformSpec> {
    slice_from_raw(raw, count)
        .iter()
        .map(|u| UniformSpec {
            name: str_from_raw(u.name, u.name_len).to_string(),
            ty: SkSLType::from_i8(u.sksl_type).unwrap_or(SkSLType::Void),
            count: u.count,
            is_paint_color: u.is_paint_color,
        })
        .collect()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_blend_info_for_mode(mode: i32) -> RsBlendInfo {
    let info = shader_info::blend_info_for_mode(BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver));
    RsBlendInfo {
        equation: info.equation as u8,
        src_coeff: info.src_coeff as u8,
        dst_coeff: info.dst_coeff as u8,
        writes_color: info.writes_color,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_compute_depth_settings(
    depth_stencil_format: u8,
    step_requires_depth: bool,
    step_performs_shading: bool,
) -> FfiDepthSettings {
    let ds = shader_info::compute_depth_settings(
        depth_stencil_format,
        step_requires_depth,
        step_performs_shading,
    );
    FfiDepthSettings {
        compare_op: ds.compare_op as u8,
        write_enabled: ds.write_enabled,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_resolve_final_blend(
    final_blend_snippet_id: i32,
    can_use_hw_blending: bool,
    initial_dst_read: u8,
) -> FfiResolvedFinalBlend {
    let init = DstReadStrategy::from_u8(initial_dst_read).unwrap_or(DstReadStrategy::NoneRequired);
    let (bm, dst_read) =
        shader_info::resolve_final_blend_and_dst_read(final_blend_snippet_id, can_use_hw_blending, init);
    FfiResolvedFinalBlend {
        blend_mode: bm as i32,
        dst_read: dst_read as u8,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_emit_intrinsic_constants(
    reqs: *const RsBindingReqs,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    if let Some(r) = reqs.as_ref() {
        emit_str(&shader_info::emit_intrinsic_constants(&r.to_rs()), out_cb, ctx);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_emit_uniform_header(
    set: i32,
    buffer_id: i32,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    emit_str(&shader_info::get_uniform_header(set, buffer_id), out_cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_emit_step_storage(
    reqs: *const RsBindingReqs,
    uniforms: *const RsUniformDesc,
    count: usize,
    is_ssbo: bool,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    if let Some(r) = reqs.as_ref() {
        let u = uniforms_from_raw(uniforms, count);
        let rs = r.to_rs();
        let s = if is_ssbo {
            shader_info::emit_step_storage_buffer(&rs, &u)
        } else {
            shader_info::emit_storage_fallback_texture(&rs, &u)
        };
        emit_str(&s, out_cb, ctx);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_emit_uniforms_from_ssbo(
    idx_var: *const u8,
    idx_len: usize,
    uniforms: *const RsUniformDesc,
    count: usize,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let u = uniforms_from_raw(uniforms, count);
    emit_str(
        &shader_info::emit_uniforms_from_storage_buffer(str_from_raw(idx_var, idx_len), &u),
        out_cb,
        ctx,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_append_sampler_descs(
    data: *const u32,
    len: usize,
    out_cb: SamplerDescCallback,
    ctx: *mut c_void,
) {
    let mut descs = Vec::new();
    shader_info::append_sampler_descs(slice_from_raw(data, len), &mut descs);
    for d in descs {
        out_cb(ctx, d.desc, d.format, d.external_format_msbs);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_emit_color_output(
    output_type: u8,
    out_color: *const u8,
    out_len: usize,
    in_color: *const u8,
    in_len: usize,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let ot = match output_type {
        1 => OutputType::Coverage,
        2 => OutputType::Modulate,
        3 => OutputType::SAModulate,
        4 => OutputType::ISAModulate,
        5 => OutputType::ISCModulate,
        _ => OutputType::None,
    };
    emit_str(
        &shader_info::emit_color_output(
            ot,
            str_from_raw(out_color, out_len),
            str_from_raw(in_color, in_len),
        ),
        out_cb,
        ctx,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_format_labels(
    step_name: *const u8,
    step_len: usize,
    paint_label: *const u8,
    paint_len: usize,
    rp_label: *const u8,
    rp_len: usize,
    needs_local_coords: bool,
    swizzle: *const u8,
    swizzle_len: usize,
    dst_read: u8,
    out_vs_cb: BytesCallback,
    out_fs_cb: BytesCallback,
    out_pipe_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let strat = DstReadStrategy::from_u8(dst_read).unwrap_or(DstReadStrategy::NoneRequired);
    let (vs, fs, pipe) = shader_info::format_shader_labels(
        str_from_raw(step_name, step_len),
        str_from_raw(paint_label, paint_len),
        str_from_raw(rp_label, rp_len),
        needs_local_coords,
        str_from_raw(swizzle, swizzle_len),
        strat,
    );
    emit_str(&vs, out_vs_cb, ctx);
    emit_str(&fs, out_fs_cb, ctx);
    emit_str(&pipe, out_pipe_cb, ctx);
}

// ============================================================================
// 6. PaintParams & KeyContext
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_should_dither(
    paint_dither: bool,
    dst_color_type: i32,
    has_image_shader: bool,
    has_shader: bool,
    shader_is_constant: bool,
) -> bool {
    paint_params::should_dither(
        paint_dither,
        ColorType::from_i32(dst_color_type).unwrap_or(ColorType::Unknown),
        has_image_shader,
        has_shader,
        shader_is_constant,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_effective_coverage(
    renderer_coverage: i32,
    has_analytic_clip: bool,
) -> i32 {
    paint_params::effective_coverage_for_dst_usage(
        Coverage::from_i32(renderer_coverage).unwrap_or(Coverage::None),
        has_analytic_clip,
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_get_dst_usage(
    has_final_blender: bool,
    final_blend_mode: i32,
    renderer_coverage: i32,
    has_analytic_clip: bool,
    can_use_hw_blending: bool,
) -> u8 {
    paint_params::get_dst_usage(
        has_final_blender,
        BlendMode::from_i32(final_blend_mode).unwrap_or(BlendMode::SrcOver),
        Coverage::from_i32(renderer_coverage).unwrap_or(Coverage::None),
        has_analytic_clip,
        can_use_hw_blending,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_finalize_blend_and_dst_usage(
    final_blend_mode: i32,
    base_dst_usage: u8,
    is_opaque: bool,
    key_gen_flags: u8,
) -> FfiFinalizedBlend {
    let bm = BlendMode::from_i32(final_blend_mode).unwrap_or(BlendMode::SrcOver);
    let dec =
        paint_params::finalize_blend_and_dst_usage(bm, base_dst_usage, is_opaque, key_gen_flags);
    FfiFinalizedBlend {
        blend_mode: dec.final_blend_mode as i32,
        dst_usage: dec.dst_usage,
        use_fixed: dec.use_fixed_blend_block,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_primitive_blend_is_opaque(
    has_mode: bool,
    prim_blend: i32,
    src_is_opaque: bool,
) -> bool {
    let bm = has_mode.then(|| BlendMode::from_i32(prim_blend)).flatten();
    paint_params::primitive_blend_is_opaque(bm, src_is_opaque)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_key_ctx_initial_flags(
    initial_flags: u8,
    has_half_int_precision: bool,
) -> u8 {
    key_context::compute_initial_key_gen_flags(initial_flags, has_half_int_precision)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_key_ctx_rte_child_flags(is_explicit: bool) -> u8 {
    key_context::runtime_effect_child_extra_flags(is_explicit)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_key_ctx_mesh_child_flags() -> u8 {
    key_context::mesh_spec_child_extra_flags()
}

// ============================================================================
// 7. KeyHelpers
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_select_gradient_snippet(
    grad_type: i32,
    num_stops: i32,
    use_storage_buffer: bool,
) -> u32 {
    key_helpers::select_gradient_snippet(
        GradientType::from_i32(grad_type).unwrap_or(GradientType::None),
        num_stops,
        use_storage_buffer,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_compute_conical_params(
    p0x: f32,
    p0y: f32,
    p1x: f32,
    p1y: f32,
    r0: f32,
    r1: f32,
) -> FfiConicalParams {
    let r = key_helpers::compute_conical_gradient_params([p0x, p0y], [p1x, p1y], r0, r1);
    FfiConicalParams {
        d_radius: r.d_radius,
        a: r.a,
        inv_a: r.inv_a,
    }
}

unsafe fn unpack_colors(colors: *const f32, num_stops: usize) -> Vec<[f32; 4]> {
    slice::from_raw_parts(colors, num_stops * 4)
        .chunks_exact(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pad_gradient_stops(
    colors: *const f32,
    offsets: *const f32,
    num_stops: usize,
    out_colors: *mut f32,
    out_offsets: *mut f32,
) {
    if colors.is_null() || out_colors.is_null() || out_offsets.is_null() || num_stops == 0 {
        return;
    }
    let c_vec = unpack_colors(colors, num_stops);
    let off_opt = (!offsets.is_null()).then(|| slice::from_raw_parts(offsets, num_stops));
    let (padded_c, padded_o) = key_helpers::pad_internal_gradient_stops(&c_vec, off_opt);
    let dst_c = slice::from_raw_parts_mut(out_colors, 32);
    for (dst, src) in dst_c.chunks_exact_mut(4).zip(padded_c.iter()) {
        dst.copy_from_slice(src);
    }
    slice::from_raw_parts_mut(out_offsets, 8).copy_from_slice(&padded_o);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pack_gradient_buffer(
    colors: *const f32,
    offsets: *const f32,
    num_stops: usize,
    dst: *mut f32,
) {
    if colors.is_null() || dst.is_null() || num_stops == 0 {
        return;
    }
    let c_vec = unpack_colors(colors, num_stops);
    let off_opt = (!offsets.is_null()).then(|| slice::from_raw_parts(offsets, num_stops));
    key_helpers::pack_gradient_buffer_data(
        &c_vec,
        off_opt,
        slice::from_raw_parts_mut(dst, num_stops * 5),
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_gradient_intermediate_premul(
    interp_cs: i32,
    in_premul: bool,
) -> bool {
    key_helpers::gradient_intermediate_is_premul(interp_cs, in_premul)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_select_image_snippet(
    use_cubic: bool,
    tile_x: i32,
    tile_y: i32,
    img_w: i32,
    img_h: i32,
    subset: FfiShaderVec4,
    clamp_to_border: bool,
) -> FfiImageSnippetSel {
    let (id, do_hw) = key_helpers::select_image_snippet(
        use_cubic,
        tile_x,
        tile_y,
        img_w,
        img_h,
        subset.vals,
        clamp_to_border,
    );
    FfiImageSnippetSel {
        snippet_id: id as u32,
        do_hw,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_clamp_subset_inset(
    subset: FfiShaderVec4,
    filter_mode: i32,
    legacy_inset: bool,
) -> FfiShaderVec4 {
    FfiShaderVec4 {
        vals: key_helpers::compute_clamp_subset_inset(subset.vals, filter_mode, legacy_inset),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_can_do_yuv_hw_tiling(
    tile_x: i32,
    tile_y: i32,
    img_w: i32,
    img_h: i32,
    uv_w: i32,
    uv_h: i32,
    subset: FfiShaderVec4,
    clamp_to_border: bool,
) -> bool {
    key_helpers::can_do_yuv_tiling_in_hw(
        tile_x,
        tile_y,
        img_w,
        img_h,
        uv_w,
        uv_h,
        subset.vals,
        clamp_to_border,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_select_yuv_snippet(
    packed: bool,
    use_cubic: bool,
    do_hw: bool,
    no_swizzle: bool,
) -> u32 {
    key_helpers::select_yuv_image_snippet(packed, use_cubic, do_hw, no_swizzle) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_encode_hw_yuv_inset(
    in_x: f32,
    in_y: f32,
    filter_mode: i32,
    subset: FfiShaderVec4,
    img_w: i32,
    img_h: i32,
    uv_w: i32,
    uv_h: i32,
) -> FfiShaderVec2 {
    let r = key_helpers::encode_hw_yuv_linear_filter_inset(
        [in_x, in_y],
        filter_mode,
        subset.vals,
        img_w,
        img_h,
        uv_w,
        uv_h,
    );
    FfiShaderVec2 { x: r[0], y: r[1] }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_yuv_subsample_linear_inset(
    subset: FfiShaderVec4,
    ssx: i32,
    ssy: i32,
    legacy_inset: bool,
) -> FfiShaderVec2 {
    let r = key_helpers::compute_yuv_subsample_linear_inset(subset.vals, ssx, ssy, legacy_inset);
    FfiShaderVec2 { x: r[0], y: r[1] }
}

#[repr(C)]
pub struct RsCsXformInput {
    pub is_alpha_only: bool,
    pub read_swizzle: [u8; 4],
    pub key_gen_flags: u8,
    pub unpremul: bool,
    pub linearize: bool,
    pub src_ootf_flag: bool,
    pub gamut_transform: bool,
    pub dst_ootf_flag: bool,
    pub encode: bool,
    pub premul: bool,
    pub src_tf_type: i32,
    pub src_tf: [f32; 7],
    pub dst_tf_inv_type: i32,
    pub dst_tf_inv: [f32; 7],
    pub src_ootf: [f32; 4],
    pub dst_ootf: [f32; 4],
    pub src_to_dst_matrix: [f32; 9],
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct RsCsXformStage {
    pub snippet_id: u32,
    pub mode: f32,
    pub v4: [f32; 4],
    pub v3_a: [f32; 3],
    pub v3_b: [f32; 3],
    pub gamut_row_major: [f32; 9],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_plan_csxform(
    input: *const RsCsXformInput,
    out_stages: *mut RsCsXformStage,
    max_stages: usize,
) -> usize {
    let Some(inp) = input.as_ref() else {
        return 0;
    };
    let rs_in = CsXformInput {
        is_alpha_only: inp.is_alpha_only,
        read_swizzle: inp.read_swizzle,
        key_gen_flags: inp.key_gen_flags,
        unpremul: inp.unpremul,
        linearize: inp.linearize,
        src_ootf_flag: inp.src_ootf_flag,
        gamut_transform: inp.gamut_transform,
        dst_ootf_flag: inp.dst_ootf_flag,
        encode: inp.encode,
        premul: inp.premul,
        src_tf_type: inp.src_tf_type,
        src_tf: inp.src_tf,
        dst_tf_inv_type: inp.dst_tf_inv_type,
        dst_tf_inv: inp.dst_tf_inv,
        src_ootf: inp.src_ootf,
        dst_ootf: inp.dst_ootf,
        src_to_dst_matrix: inp.src_to_dst_matrix,
    };
    let stages = key_helpers::plan_csxform_stages(&rs_in);
    let n = stages.len().min(max_stages);
    if !out_stages.is_null() {
        let dst = slice::from_raw_parts_mut(out_stages, n);
        for (slot, st) in dst.iter_mut().zip(stages.iter()) {
            let mut out = RsCsXformStage {
                snippet_id: st.snippet_id() as u32,
                ..Default::default()
            };
            match *st {
                CsXformStage::AlphaOnly { mode }
                | CsXformStage::PreAlpha { mode }
                | CsXformStage::PostAlpha { mode } => out.mode = mode,
                CsXformStage::SRGB { gabc, def } => {
                    out.v4 = gabc;
                    out.v3_b = def;
                }
                CsXformStage::PQ { abc, def } => {
                    out.v3_a = abc;
                    out.v3_b = def;
                }
                CsXformStage::HLG { ootf, abc, def } | CsXformStage::HLGInv { ootf, abc, def } => {
                    out.v4 = ootf;
                    out.v3_a = abc;
                    out.v3_b = def;
                }
                CsXformStage::Gamut { matrix_row_major } => out.gamut_row_major = matrix_row_major,
                CsXformStage::Unpremul | CsXformStage::ForceOpaque | CsXformStage::Premul => {}
            }
            *slot = out;
        }
    }
    stages.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_encode_analytic_clip_radii(
    radii: FfiShaderVec4,
    inverted: bool,
) -> FfiShaderVec4 {
    FfiShaderVec4 {
        vals: key_helpers::encode_analytic_clip_radii(radii.vals, inverted),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_compute_atlas_clip(
    mb_l: i32,
    mb_t: i32,
    mb_r: i32,
    mb_b: i32,
    op_x: i32,
    op_y: i32,
    ad_w: i32,
    ad_h: i32,
) -> FfiAtlasClipUniforms {
    let (bounds, offset, inv_size) =
        key_helpers::compute_atlas_clip_uniforms([mb_l, mb_t, mb_r, mb_b], [op_x, op_y], [ad_w, ad_h]);
    FfiAtlasClipUniforms {
        bounds,
        offset,
        inv_size,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_classify_blend_mode(mode: i32) -> FfiBlendModeClass {
    let bm = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    match key_helpers::classify_blend_mode_snippet(bm) {
        BlendModeSnippet::PorterDuff(coeffs) => FfiBlendModeClass {
            kind: 0,
            snippet: 0,
            coeffs,
        },
        BlendModeSnippet::Hslc(c) => FfiBlendModeClass {
            kind: 1,
            snippet: 0,
            coeffs: [c[0], c[1], 0.0, 0.0],
        },
        BlendModeSnippet::Fixed(id) => FfiBlendModeClass {
            kind: 2,
            snippet: id as u32,
            coeffs: [0.0; 4],
        },
    }
}

// ============================================================================
// 8. SerializationUtils
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct RsSerializedAttachment {
    pub format: u8,
    pub load_op: u8,
    pub store_op: u8,
    pub sample_count: u8,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct RsSerializedRP {
    pub color: RsSerializedAttachment,
    pub color_resolve: RsSerializedAttachment,
    pub depth_stencil: RsSerializedAttachment,
    pub write_swizzle_key: u16,
    pub sample_count: u8,
}

impl RsSerializedAttachment {
    fn to_rs(self) -> SerializedAttachmentDesc {
        SerializedAttachmentDesc {
            format: self.format,
            load_op: self.load_op,
            store_op: self.store_op,
            sample_count: self.sample_count,
        }
    }
    fn from_rs(a: SerializedAttachmentDesc) -> Self {
        Self {
            format: a.format,
            load_op: a.load_op,
            store_op: a.store_op,
            sample_count: a.sample_count,
        }
    }
}

impl RsSerializedRP {
    fn to_rs(self) -> SerializedRenderPassDesc {
        SerializedRenderPassDesc {
            color_attachment: self.color.to_rs(),
            color_resolve_attachment: self.color_resolve.to_rs(),
            depth_stencil_attachment: self.depth_stencil.to_rs(),
            write_swizzle_key: self.write_swizzle_key,
            sample_count: self.sample_count,
        }
    }
    fn from_rs(rp: SerializedRenderPassDesc) -> Self {
        Self {
            color: RsSerializedAttachment::from_rs(rp.color_attachment),
            color_resolve: RsSerializedAttachment::from_rs(rp.color_resolve_attachment),
            depth_stencil: RsSerializedAttachment::from_rs(rp.depth_stencil_attachment),
            write_swizzle_key: rp.write_swizzle_key,
            sample_count: rp.sample_count,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_serialize_pipeline_desc(
    render_step_id: u32,
    paint_key: *const i32,
    paint_key_len: usize,
    rp: *const RsSerializedRP,
    lookup_cb: SnippetLookupCallback,
    is_ud_known_cb: IsUdKnownCallback,
    lookup_ctx: *mut c_void,
    out_cb: BytesCallback,
    out_ctx: *mut c_void,
) -> bool {
    let Some(rp) = rp.as_ref() else {
        return false;
    };
    let key_slice = slice_from_raw(paint_key, paint_key_len);
    let mut lookup = CachedSnippetLookup::new(lookup_ctx, lookup_cb, is_ud_known_cb);
    lookup.populate_for_key(key_slice);
    let desc = SerializedPipelineDesc {
        render_step_id,
        paint_key: key_slice.to_vec(),
        render_pass: rp.to_rs(),
    };
    let Some(bytes) = serialization_utils::serialize_pipeline_desc(&lookup, &desc) else {
        return false;
    };
    out_cb(out_ctx, bytes.as_ptr(), bytes.len());
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_deserialize_pipeline_desc(
    data: *const u8,
    data_len: usize,
    lookup_cb: SnippetLookupCallback,
    is_ud_known_cb: IsUdKnownCallback,
    lookup_ctx: *mut c_void,
    out_step_id: *mut u32,
    out_rp: *mut RsSerializedRP,
    key_cb: Int32SpanCallback,
    key_ctx: *mut c_void,
) -> bool {
    if data.is_null() || data_len == 0 || out_step_id.is_null() || out_rp.is_null() {
        return false;
    }
    let slice = slice::from_raw_parts(data, data_len);
    let mut lookup = CachedSnippetLookup::new(lookup_ctx, lookup_cb, is_ud_known_cb);
    lookup.populate_for_serialized_blob(slice);
    let Some(desc) = serialization_utils::deserialize_pipeline_desc(&lookup, slice) else {
        return false;
    };
    *out_step_id = desc.render_step_id;
    *out_rp = RsSerializedRP::from_rs(desc.render_pass);
    if !desc.paint_key.is_empty() {
        key_cb(key_ctx, desc.paint_key.as_ptr(), desc.paint_key.len());
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_data_contains_ext_format(
    data: *const u8,
    data_len: usize,
    initial_ext: bool,
    lookup_cb: SnippetLookupCallback,
    is_ud_known_cb: IsUdKnownCallback,
    lookup_ctx: *mut c_void,
    out_contains_ext: *mut bool,
) -> bool {
    if data.is_null() || data_len == 0 || out_contains_ext.is_null() {
        return false;
    }
    let slice = slice::from_raw_parts(data, data_len);
    let mut lookup = CachedSnippetLookup::new(lookup_ctx, lookup_cb, is_ud_known_cb);
    lookup.populate_for_serialized_blob(slice);
    let Some(res) =
        serialization_utils::data_contains_external_format(&lookup, slice, initial_ext)
    else {
        return false;
    };
    *out_contains_ext = res;
    true
}

// ============================================================================
// 9. GraphicsPipeline & PipelineManager
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_format_pipeline_desc(
    step_name: *const u8,
    step_len: usize,
    key_str: *const u8,
    key_len: usize,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    emit_str(
        &pipelines::format_graphics_pipeline_desc(
            str_from_raw(step_name, step_len),
            str_from_raw(key_str, key_len),
        ),
        out_cb,
        ctx,
    );
}

fn pm_table() -> &'static Mutex<HashMap<usize, PipelineManagerState, FxBuildHasher>> {
    static TABLE: OnceLock<Mutex<HashMap<usize, PipelineManagerState, FxBuildHasher>>> =
        OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(HashMap::with_hasher(FxBuildHasher::default())))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_create(pm_id: usize, has_executor: bool) {
    pm_table()
        .lock()
        .unwrap()
        .insert(pm_id, PipelineManagerState::new(has_executor));
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_destroy(pm_id: usize) {
    pm_table().lock().unwrap().remove(&pm_id);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_priority_from_flags(flags: u8) -> i32 {
    PipelinePriority::from_creation_flags(flags) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_select_work_list(pm_id: usize, priority: i32) -> i32 {
    let prio = PipelinePriority::from_i32(priority).unwrap_or(PipelinePriority::High);
    pm_table()
        .lock()
        .unwrap()
        .get(&pm_id)
        .and_then(|mgr| mgr.select_work_list(prio))
        .unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_find_or_record_task(
    pm_id: usize,
    key: *const u32,
    key_len: usize,
) -> bool {
    pm_table()
        .lock()
        .unwrap()
        .entry(pm_id)
        .or_default()
        .find_existing_task(slice_from_raw(key, key_len))
        .is_some()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_insert_task(
    pm_id: usize,
    key: *const u32,
    key_len: usize,
    handle: u64,
) {
    pm_table()
        .lock()
        .unwrap()
        .entry(pm_id)
        .or_default()
        .insert_task(slice_from_raw(key, key_len), handle);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_mark_started(
    pm_id: usize,
    key: *const u32,
    key_len: usize,
) {
    if let Some(mgr) = pm_table().lock().unwrap().get_mut(&pm_id) {
        mgr.mark_task_started(slice_from_raw(key, key_len));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_remove_task(
    pm_id: usize,
    key: *const u32,
    key_len: usize,
) {
    if let Some(mgr) = pm_table().lock().unwrap().get_mut(&pm_id) {
        mgr.remove_task(slice_from_raw(key, key_len));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_detach_executor(pm_id: usize) {
    if let Some(mgr) = pm_table().lock().unwrap().get_mut(&pm_id) {
        mgr.detach_executor();
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_stats(pm_id: usize) -> FfiPmStats {
    let stats = pm_table()
        .lock()
        .unwrap()
        .get(&pm_id)
        .map(|m| m.stats())
        .unwrap_or_default();
    FfiPmStats {
        found: stats.num_preemptively_found_tasks,
        created: stats.num_tasks_created,
    }
}
