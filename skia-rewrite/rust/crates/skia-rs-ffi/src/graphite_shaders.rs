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
use skia_rs_graphite_shaders::pipelines::{self, PipelineManagerState, PipelinePriority};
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

type BytesCallback = extern "C" fn(*mut c_void, *const u8, usize);
type Int32SpanCallback = extern "C" fn(*mut c_void, *const i32, usize);
type SamplerDescCallback = extern "C" fn(*mut c_void, u32, u32, u32);
type SnippetLookupCallback = extern "C" fn(
    *mut c_void,
    i32,
    *mut *const c_char,
    *mut i32,
    *mut bool,
) -> bool;
type IsUdKnownCallback = extern "C" fn(*mut c_void, i32) -> bool;
type FormatSamplerCallback = extern "C" fn(*mut c_void, u32, u64, BytesCallback, *mut c_void);

unsafe fn str_from_raw<'a>(ptr: *const u8, len: usize) -> &'a str {
    if ptr.is_null() || len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(ptr, len)).unwrap_or("")
    }
}

fn emit_str(s: &str, cb: BytesCallback, ctx: *mut c_void) {
    cb(ctx, s.as_ptr(), s.len());
}

// Helper that caches snippet names cleanly in safe Rust so `snippet_info` can return `&str`
// without lifetime issues.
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

    fn populate_for_key(&mut self, key_data: &[i32]) {
        for &w in key_data {
            if w >= 0 && !self.entries.contains_key(&w) {
                let mut name_ptr: *const c_char = core::ptr::null();
                let mut num_children: i32 = 0;
                let mut stores_sampler: bool = false;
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
                    self.entries
                        .insert(w, (name, num_children, stores_sampler));
                }
            }
        }
    }

    fn populate_for_serialized_blob(&mut self, data: &[u8]) {
        // Scan 4-byte aligned candidate snippet IDs from the key region of the serialized blob
        // (header: 8 magic + 4 version + 4 renderStepID + 4 keyLen = 20 bytes).
        if data.len() < 20 {
            return;
        }
        let key_len = u32::from_ne_bytes([data[16], data[17], data[18], data[19]]) as usize;
        let Some(key_bytes) = key_len.checked_mul(4) else {
            return;
        };
        let end = 20usize.saturating_add(key_bytes).min(data.len());
        let mut pos = 20;
        while pos + 4 <= end {
            let w = i32::from_ne_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]);
            if w >= 0 && !self.entries.contains_key(&w) {
                let mut name_ptr: *const c_char = core::ptr::null();
                let mut num_children: i32 = 0;
                let mut stores_sampler: bool = false;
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
                    self.entries
                        .insert(w, (name, num_children, stores_sampler));
                }
            }
            pos += 4;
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
// 1. SkSLGraphiteModules (`src/sksl/SkSLGraphiteModules.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_load_modules(
    frag: *const u8,
    frag_len: usize,
    vert: *const u8,
    vert_len: usize,
) -> bool {
    let f = str_from_raw(frag, frag_len);
    let v = str_from_raw(vert, vert_len);
    graphite_modules::load_graphite_modules(f, v)
}

// ============================================================================
// 2. RuntimeEffectDictionary (`src/gpu/graphite/RuntimeEffectDictionary.cpp`)
// ============================================================================

fn rte_dict_table() -> &'static Mutex<HashMap<usize, RuntimeEffectDictState>> {
    static TABLE: OnceLock<Mutex<HashMap<usize, RuntimeEffectDictState>>> = OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_rte_dict_create(dict_id: usize) {
    let mut table = rte_dict_table().lock().unwrap();
    table.insert(dict_id, RuntimeEffectDictState::new());
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_rte_dict_destroy(dict_id: usize) {
    let mut table = rte_dict_table().lock().unwrap();
    table.remove(&dict_id);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_rte_dict_set_effect(
    dict_id: usize,
    snippet_id: i32,
    hash: u32,
) -> bool {
    let mut table = rte_dict_table().lock().unwrap();
    let entry = table.entry(dict_id).or_default();
    entry.set_effect(snippet_id, hash)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_rte_dict_set_mesh_spec(
    dict_id: usize,
    snippet_id: i32,
    hash: u32,
) -> bool {
    let mut table = rte_dict_table().lock().unwrap();
    let entry = table.entry(dict_id).or_default();
    entry.set_mesh_spec(snippet_id, hash)
}

// ============================================================================
// 3. ShaderCodeDictionary (`src/gpu/graphite/ShaderCodeDictionary.cpp`)
// ============================================================================

fn builtin_table_default() -> &'static Vec<ShaderSnippetDesc> {
    static TABLE: OnceLock<Vec<ShaderSnippetDesc>> = OnceLock::new();
    TABLE.get_or_init(|| shader_code_dict::build_builtin_snippets(Layout::Std140, false))
}

fn builtin_table_legacy() -> &'static Vec<ShaderSnippetDesc> {
    static TABLE: OnceLock<Vec<ShaderSnippetDesc>> = OnceLock::new();
    TABLE.get_or_init(|| shader_code_dict::build_builtin_snippets(Layout::Std140, true))
}

fn builtin_table(legacy_linear_inset: bool) -> &'static Vec<ShaderSnippetDesc> {
    if legacy_linear_inset {
        builtin_table_legacy()
    } else {
        builtin_table_default()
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
    builtin_table_default().len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_builtin_info(
    idx: usize,
    legacy_linear_inset: bool,
    out: *mut RsBuiltinSnippetInfo,
) -> bool {
    let table = builtin_table(legacy_linear_inset);
    let Some(s) = table.get(idx) else {
        return false;
    };
    if out.is_null() {
        return false;
    }
    let (sfn_ptr, sfn_len) = match &s.static_function_name {
        Some(f) => (f.as_ptr(), f.len()),
        None => (core::ptr::null(), 0),
    };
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
    let Some(s) = builtin_table_default().get(snippet_idx) else {
        return false;
    };
    let Some(u) = s.uniforms.get(uniform_idx) else {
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
pub unsafe extern "C" fn skia_rs_graphite_shaders_builtin_sampler(
    snippet_idx: usize,
    sampler_idx: usize,
    out_ptr: *mut *const u8,
    out_len: *mut usize,
) -> bool {
    let Some(s) = builtin_table_default().get(snippet_idx) else {
        return false;
    };
    let Some(tex) = s.textures_and_samplers.get(sampler_idx) else {
        return false;
    };
    if !out_ptr.is_null() {
        *out_ptr = tex.as_ptr();
    }
    if !out_len.is_null() {
        *out_len = tex.len();
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_uniform_type_to_sksl_type(
    raw_type: i32,
    flags: u32,
) -> i8 {
    shader_code_dict::uniform_type_to_sksl_type(raw_type, flags) as i8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_known_rte_name(
    stable_key: i32,
    out_ptr: *mut *const u8,
    out_len: *mut usize,
) -> bool {
    let Some(name) = known_rte_name(stable_key) else {
        return false;
    };
    if !out_ptr.is_null() {
        *out_ptr = name.as_ptr();
    }
    if !out_len.is_null() {
        *out_len = name.len();
    }
    true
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
    let s = shader_code_dict::get_mangled_name(str_from_raw(base, base_len), suffix);
    emit_str(&s, out_cb, ctx);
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
    let ssbo = if ssbo_idx.is_null() || ssbo_len == 0 {
        None
    } else {
        Some(str_from_raw(ssbo_idx, ssbo_len))
    };
    let mut u = UniformSpec::new(str_from_raw(name, name_len), SkSLType::Float4, 0);
    u.is_paint_color = is_paint_color;
    let s = shader_code_dict::get_mangled_uniform_name(ssbo, &u, suffix);
    emit_str(&s, out_cb, ctx);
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
    let s = format!(
        "half4 {}({})",
        helper_fn,
        shader_code_dict::stitch_csv(&params)
    );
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
    let t = str_from_raw(trans, trans_len);
    let fc = str_from_raw(frag_coord, frag_len);
    let s = format!("float2x2({}.xy, {}.zw)*{} + {}", u, u, fc, t);
    emit_str(&s, out_cb, ctx);
}

// ============================================================================
// 4. PaintParamsKey (`src/gpu/graphite/PaintParamsKey.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_encode_data_size(size: i32) -> i32 {
    paint_params_key::encode_data_size(size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_format_base64_data(
    data: *const i32,
    count: usize,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let slice = if data.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, count)
    };
    let s = paint_params_key::format_as_base64(slice);
    emit_str(&s, out_cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_key_is_serializable(
    key_data: *const i32,
    key_len: usize,
    lookup_cb: SnippetLookupCallback,
    is_ud_known_cb: IsUdKnownCallback,
    ctx: *mut c_void,
) -> bool {
    let data = if key_data.is_null() || key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(key_data, key_len)
    };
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
    let data = if key_data.is_null() || key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(key_data, key_len)
    };
    let mut lookup = CachedSnippetLookup::new(ctx, lookup_cb, is_ud_known_cb);
    lookup.populate_for_key(data);

    extern "C" fn capture_str(str_ctx: *mut c_void, ptr: *const u8, len: usize) {
        if str_ctx.is_null() || ptr.is_null() || len == 0 {
            return;
        }
        let target = unsafe { &mut *(str_ctx as *mut String) };
        let s = unsafe { str_from_raw(ptr, len) };
        target.push_str(s);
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
        if captured.is_empty() {
            None
        } else {
            Some(captured)
        }
    };

    if indent < 0 {
        let s = paint_params_key::paint_params_key_to_string(&lookup, &fmt_sampler, data);
        emit_str(&s, out_cb, out_ctx);
    } else {
        let mut out = String::new();
        let mut cur = 0usize;
        while cur < data.len() {
            cur = paint_params_key::key_to_string_node(
                &lookup,
                &fmt_sampler,
                &mut out,
                data,
                cur,
                indent,
            );
        }
        emit_str(&out, out_cb, out_ctx);
    }
}

// ============================================================================
// 5. ShaderInfo (`src/gpu/graphite/ShaderInfo.cpp`)
// ============================================================================

#[repr(C)]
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
    if raw.is_null() || count == 0 {
        return Vec::new();
    }
    let slice = slice::from_raw_parts(raw, count);
    slice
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
pub unsafe extern "C" fn skia_rs_graphite_shaders_blend_info_for_mode(
    mode: i32,
    out: *mut RsBlendInfo,
) {
    if out.is_null() {
        return;
    }
    let bm = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    let info = shader_info::blend_info_for_mode(bm);
    *out = RsBlendInfo {
        equation: info.equation as u8,
        src_coeff: info.src_coeff as u8,
        dst_coeff: info.dst_coeff as u8,
        writes_color: info.writes_color,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_compute_depth_settings(
    depth_stencil_format: u8,
    step_requires_depth: bool,
    step_performs_shading: bool,
    out_compare_op: *mut u8,
    out_write_enabled: *mut bool,
) {
    let ds = shader_info::compute_depth_settings(
        depth_stencil_format,
        step_requires_depth,
        step_performs_shading,
    );
    if !out_compare_op.is_null() {
        *out_compare_op = ds.compare_op as u8;
    }
    if !out_write_enabled.is_null() {
        *out_write_enabled = ds.write_enabled;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_resolve_final_blend(
    final_blend_snippet_id: i32,
    can_use_hw_blending: bool,
    initial_dst_read: u8,
    out_blend_mode: *mut i32,
    out_dst_read: *mut u8,
) {
    let init = DstReadStrategy::from_u8(initial_dst_read).unwrap_or(DstReadStrategy::NoneRequired);
    let (bm, dst_read) =
        shader_info::resolve_final_blend_and_dst_read(final_blend_snippet_id, can_use_hw_blending, init);
    if !out_blend_mode.is_null() {
        *out_blend_mode = bm as i32;
    }
    if !out_dst_read.is_null() {
        *out_dst_read = dst_read as u8;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_emit_intrinsic_constants(
    reqs: *const RsBindingReqs,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    if reqs.is_null() {
        return;
    }
    let s = shader_info::emit_intrinsic_constants(&(*reqs).to_rs());
    emit_str(&s, out_cb, ctx);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_emit_uniform_header(
    set: i32,
    buffer_id: i32,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    let s = shader_info::get_uniform_header(set, buffer_id);
    emit_str(&s, out_cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_emit_step_storage_buffer(
    reqs: *const RsBindingReqs,
    uniforms: *const RsUniformDesc,
    count: usize,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    if reqs.is_null() {
        return;
    }
    let u = uniforms_from_raw(uniforms, count);
    let s = shader_info::emit_step_storage_buffer(&(*reqs).to_rs(), &u);
    emit_str(&s, out_cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_emit_storage_fallback_texture(
    reqs: *const RsBindingReqs,
    uniforms: *const RsUniformDesc,
    count: usize,
    out_cb: BytesCallback,
    ctx: *mut c_void,
) {
    if reqs.is_null() {
        return;
    }
    let u = uniforms_from_raw(uniforms, count);
    let s = shader_info::emit_storage_fallback_texture(&(*reqs).to_rs(), &u);
    emit_str(&s, out_cb, ctx);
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
    let s = shader_info::emit_uniforms_from_storage_buffer(str_from_raw(idx_var, idx_len), &u);
    emit_str(&s, out_cb, ctx);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_append_sampler_descs(
    data: *const u32,
    len: usize,
    out_cb: SamplerDescCallback,
    ctx: *mut c_void,
) {
    let slice = if data.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data, len)
    };
    let mut descs = Vec::new();
    shader_info::append_sampler_descs(slice, &mut descs);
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
        0 => OutputType::None,
        1 => OutputType::Coverage,
        2 => OutputType::Modulate,
        3 => OutputType::SAModulate,
        4 => OutputType::ISAModulate,
        5 => OutputType::ISCModulate,
        _ => OutputType::None,
    };
    let s = shader_info::emit_color_output(
        ot,
        str_from_raw(out_color, out_len),
        str_from_raw(in_color, in_len),
    );
    emit_str(&s, out_cb, ctx);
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
// 6. PaintParams & KeyContext (`PaintParams.cpp`, `KeyContext.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_should_dither(
    paint_dither: bool,
    dst_color_type: i32,
    has_image_shader: bool,
    has_shader: bool,
    shader_is_constant: bool,
) -> bool {
    let ct = ColorType::from_i32(dst_color_type).unwrap_or(ColorType::Unknown);
    paint_params::should_dither(
        paint_dither,
        ct,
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
    let cov = Coverage::from_i32(renderer_coverage).unwrap_or(Coverage::None);
    paint_params::effective_coverage_for_dst_usage(cov, has_analytic_clip) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_get_dst_usage(
    has_final_blender: bool,
    final_blend_mode: i32,
    renderer_coverage: i32,
    has_analytic_clip: bool,
    can_use_hw_blending: bool,
) -> u8 {
    let bm = BlendMode::from_i32(final_blend_mode).unwrap_or(BlendMode::SrcOver);
    let cov = Coverage::from_i32(renderer_coverage).unwrap_or(Coverage::None);
    paint_params::get_dst_usage(
        has_final_blender,
        bm,
        cov,
        has_analytic_clip,
        can_use_hw_blending,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_finalize_blend_and_dst_usage(
    final_blend_mode: i32,
    base_dst_usage: u8,
    is_opaque: bool,
    key_gen_flags: u8,
    out_blend_mode: *mut i32,
    out_dst_usage: *mut u8,
    out_use_fixed: *mut bool,
) {
    let bm = BlendMode::from_i32(final_blend_mode).unwrap_or(BlendMode::SrcOver);
    let dec =
        paint_params::finalize_blend_and_dst_usage(bm, base_dst_usage, is_opaque, key_gen_flags);
    if !out_blend_mode.is_null() {
        *out_blend_mode = dec.final_blend_mode as i32;
    }
    if !out_dst_usage.is_null() {
        *out_dst_usage = dec.dst_usage;
    }
    if !out_use_fixed.is_null() {
        *out_use_fixed = dec.use_fixed_blend_block;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_primitive_blend_is_opaque(
    has_mode: bool,
    prim_blend: i32,
    src_is_opaque: bool,
) -> bool {
    let bm = if has_mode {
        BlendMode::from_i32(prim_blend)
    } else {
        None
    };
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
// 7. KeyHelpers (`src/gpu/graphite/KeyHelpers.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_select_gradient_snippet(
    grad_type: i32,
    num_stops: i32,
    use_storage_buffer: bool,
) -> u32 {
    let gt = GradientType::from_i32(grad_type).unwrap_or(GradientType::None);
    key_helpers::select_gradient_snippet(gt, num_stops, use_storage_buffer) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_compute_conical_params(
    p0x: f32,
    p0y: f32,
    p1x: f32,
    p1y: f32,
    r0: f32,
    r1: f32,
    out_d_radius: *mut f32,
    out_a: *mut f32,
    out_inv_a: *mut f32,
) {
    let res = key_helpers::compute_conical_gradient_params([p0x, p0y], [p1x, p1y], r0, r1);
    if !out_d_radius.is_null() {
        *out_d_radius = res.d_radius;
    }
    if !out_a.is_null() {
        *out_a = res.a;
    }
    if !out_inv_a.is_null() {
        *out_inv_a = res.inv_a;
    }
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
    let raw_c = slice::from_raw_parts(colors, num_stops * 4);
    let mut c_vec = Vec::with_capacity(num_stops);
    for i in 0..num_stops {
        c_vec.push([
            raw_c[i * 4],
            raw_c[i * 4 + 1],
            raw_c[i * 4 + 2],
            raw_c[i * 4 + 3],
        ]);
    }
    let off_opt = if offsets.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(offsets, num_stops))
    };
    let (padded_c, padded_o) = key_helpers::pad_internal_gradient_stops(&c_vec, off_opt);
    let dst_c = slice::from_raw_parts_mut(out_colors, 32);
    for i in 0..8 {
        dst_c[i * 4] = padded_c[i][0];
        dst_c[i * 4 + 1] = padded_c[i][1];
        dst_c[i * 4 + 2] = padded_c[i][2];
        dst_c[i * 4 + 3] = padded_c[i][3];
    }
    let dst_o = slice::from_raw_parts_mut(out_offsets, 8);
    dst_o.copy_from_slice(&padded_o);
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
    let raw_c = slice::from_raw_parts(colors, num_stops * 4);
    let mut c_vec = Vec::with_capacity(num_stops);
    for i in 0..num_stops {
        c_vec.push([
            raw_c[i * 4],
            raw_c[i * 4 + 1],
            raw_c[i * 4 + 2],
            raw_c[i * 4 + 3],
        ]);
    }
    let off_opt = if offsets.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(offsets, num_stops))
    };
    let out = slice::from_raw_parts_mut(dst, num_stops * 5);
    key_helpers::pack_gradient_buffer_data(&c_vec, off_opt, out);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_gradient_intermediate_premul(
    interp_cs: i32,
    in_premul: bool,
) -> bool {
    key_helpers::gradient_intermediate_is_premul(interp_cs, in_premul)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_select_image_snippet(
    use_cubic: bool,
    tile_x: i32,
    tile_y: i32,
    img_w: i32,
    img_h: i32,
    subset: *const f32,
    clamp_to_border: bool,
    out_do_hw: *mut bool,
) -> u32 {
    let sub = if subset.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(subset, 4);
        [s[0], s[1], s[2], s[3]]
    };
    let (id, do_hw) = key_helpers::select_image_snippet(
        use_cubic,
        tile_x,
        tile_y,
        img_w,
        img_h,
        sub,
        clamp_to_border,
    );
    if !out_do_hw.is_null() {
        *out_do_hw = do_hw;
    }
    id as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_clamp_subset_inset(
    subset: *const f32,
    filter_mode: i32,
    legacy_inset: bool,
    out_rect: *mut f32,
) {
    if subset.is_null() || out_rect.is_null() {
        return;
    }
    let s = slice::from_raw_parts(subset, 4);
    let r = key_helpers::compute_clamp_subset_inset([s[0], s[1], s[2], s[3]], filter_mode, legacy_inset);
    slice::from_raw_parts_mut(out_rect, 4).copy_from_slice(&r);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_can_do_yuv_hw_tiling(
    tile_x: i32,
    tile_y: i32,
    img_w: i32,
    img_h: i32,
    uv_w: i32,
    uv_h: i32,
    subset: *const f32,
    clamp_to_border: bool,
) -> bool {
    let sub = if subset.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(subset, 4);
        [s[0], s[1], s[2], s[3]]
    };
    key_helpers::can_do_yuv_tiling_in_hw(
        tile_x,
        tile_y,
        img_w,
        img_h,
        uv_w,
        uv_h,
        sub,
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
pub unsafe extern "C" fn skia_rs_graphite_shaders_encode_hw_yuv_inset(
    in_x: f32,
    in_y: f32,
    filter_mode: i32,
    subset: *const f32,
    img_w: i32,
    img_h: i32,
    uv_w: i32,
    uv_h: i32,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let sub = if subset.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(subset, 4);
        [s[0], s[1], s[2], s[3]]
    };
    let r = key_helpers::encode_hw_yuv_linear_filter_inset(
        [in_x, in_y],
        filter_mode,
        sub,
        img_w,
        img_h,
        uv_w,
        uv_h,
    );
    if !out_x.is_null() {
        *out_x = r[0];
    }
    if !out_y.is_null() {
        *out_y = r[1];
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_yuv_subsample_linear_inset(
    subset: *const f32,
    ssx: i32,
    ssy: i32,
    legacy_inset: bool,
    out_x: *mut f32,
    out_y: *mut f32,
) {
    let sub = if subset.is_null() {
        [0.0; 4]
    } else {
        let s = slice::from_raw_parts(subset, 4);
        [s[0], s[1], s[2], s[3]]
    };
    let r = key_helpers::compute_yuv_subsample_linear_inset(sub, ssx, ssy, legacy_inset);
    if !out_x.is_null() {
        *out_x = r[0];
    }
    if !out_y.is_null() {
        *out_y = r[1];
    }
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
    if input.is_null() {
        return 0;
    }
    let inp = &*input;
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
        for (i, st) in stages.iter().take(n).enumerate() {
            let mut out = RsCsXformStage {
                snippet_id: st.snippet_id() as u32,
                mode: 0.0,
                v4: [0.0; 4],
                v3_a: [0.0; 3],
                v3_b: [0.0; 3],
                gamut_row_major: [0.0; 9],
            };
            match *st {
                CsXformStage::AlphaOnly { mode }
                | CsXformStage::PreAlpha { mode }
                | CsXformStage::PostAlpha { mode } => {
                    out.mode = mode;
                }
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
                CsXformStage::Gamut { matrix_row_major } => {
                    out.gamut_row_major = matrix_row_major;
                }
                CsXformStage::Unpremul | CsXformStage::ForceOpaque | CsXformStage::Premul => {}
            }
            dst[i] = out;
        }
    }
    stages.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_encode_analytic_clip_radii(
    radii: *const f32,
    inverted: bool,
    out: *mut f32,
) {
    if radii.is_null() || out.is_null() {
        return;
    }
    let r = slice::from_raw_parts(radii, 4);
    let res = key_helpers::encode_analytic_clip_radii([r[0], r[1], r[2], r[3]], inverted);
    slice::from_raw_parts_mut(out, 4).copy_from_slice(&res);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_compute_atlas_clip(
    mask_bounds: *const i32,
    out_pos: *const i32,
    atlas_dims: *const i32,
    out_bounds: *mut f32,
    out_offset: *mut f32,
    out_inv_size: *mut f32,
) {
    if mask_bounds.is_null()
        || out_pos.is_null()
        || atlas_dims.is_null()
        || out_bounds.is_null()
        || out_offset.is_null()
        || out_inv_size.is_null()
    {
        return;
    }
    let mb = slice::from_raw_parts(mask_bounds, 4);
    let op = slice::from_raw_parts(out_pos, 2);
    let ad = slice::from_raw_parts(atlas_dims, 2);
    let (b, off, inv) = key_helpers::compute_atlas_clip_uniforms(
        [mb[0], mb[1], mb[2], mb[3]],
        [op[0], op[1]],
        [ad[0], ad[1]],
    );
    slice::from_raw_parts_mut(out_bounds, 4).copy_from_slice(&b);
    slice::from_raw_parts_mut(out_offset, 2).copy_from_slice(&off);
    slice::from_raw_parts_mut(out_inv_size, 2).copy_from_slice(&inv);
}

/// Classifies `SkBlendMode` for `AddBlendMode`:
/// `out_kind`: 0=PorterDuff (4 floats), 1=HSLC (2 floats), 2=Fixed (snippet ID).
#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_classify_blend_mode(
    mode: i32,
    out_kind: *mut u8,
    out_snippet: *mut u32,
    out_coeffs: *mut f32,
) {
    let bm = BlendMode::from_i32(mode).unwrap_or(BlendMode::SrcOver);
    match key_helpers::classify_blend_mode_snippet(bm) {
        BlendModeSnippet::PorterDuff(c) => {
            if !out_kind.is_null() {
                *out_kind = 0;
            }
            if !out_coeffs.is_null() {
                slice::from_raw_parts_mut(out_coeffs, 4).copy_from_slice(&c);
            }
        }
        BlendModeSnippet::Hslc(c) => {
            if !out_kind.is_null() {
                *out_kind = 1;
            }
            if !out_coeffs.is_null() {
                slice::from_raw_parts_mut(out_coeffs, 2).copy_from_slice(&c);
            }
        }
        BlendModeSnippet::Fixed(id) => {
            if !out_kind.is_null() {
                *out_kind = 2;
            }
            if !out_snippet.is_null() {
                *out_snippet = id as u32;
            }
        }
    }
}

// ============================================================================
// 8. SerializationUtils (`src/gpu/graphite/SerializationUtils.cpp`)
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

impl RsSerializedRP {
    fn to_rs(self) -> SerializedRenderPassDesc {
        SerializedRenderPassDesc {
            color_attachment: SerializedAttachmentDesc {
                format: self.color.format,
                load_op: self.color.load_op,
                store_op: self.color.store_op,
                sample_count: self.color.sample_count,
            },
            color_resolve_attachment: SerializedAttachmentDesc {
                format: self.color_resolve.format,
                load_op: self.color_resolve.load_op,
                store_op: self.color_resolve.store_op,
                sample_count: self.color_resolve.sample_count,
            },
            depth_stencil_attachment: SerializedAttachmentDesc {
                format: self.depth_stencil.format,
                load_op: self.depth_stencil.load_op,
                store_op: self.depth_stencil.store_op,
                sample_count: self.depth_stencil.sample_count,
            },
            write_swizzle_key: self.write_swizzle_key,
            sample_count: self.sample_count,
        }
    }

    fn from_rs(rp: SerializedRenderPassDesc) -> Self {
        Self {
            color: RsSerializedAttachment {
                format: rp.color_attachment.format,
                load_op: rp.color_attachment.load_op,
                store_op: rp.color_attachment.store_op,
                sample_count: rp.color_attachment.sample_count,
            },
            color_resolve: RsSerializedAttachment {
                format: rp.color_resolve_attachment.format,
                load_op: rp.color_resolve_attachment.load_op,
                store_op: rp.color_resolve_attachment.store_op,
                sample_count: rp.color_resolve_attachment.sample_count,
            },
            depth_stencil: RsSerializedAttachment {
                format: rp.depth_stencil_attachment.format,
                load_op: rp.depth_stencil_attachment.load_op,
                store_op: rp.depth_stencil_attachment.store_op,
                sample_count: rp.depth_stencil_attachment.sample_count,
            },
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
    if rp.is_null() {
        return false;
    }
    let key_slice = if paint_key.is_null() || paint_key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(paint_key, paint_key_len)
    };
    let mut lookup = CachedSnippetLookup::new(lookup_ctx, lookup_cb, is_ud_known_cb);
    lookup.populate_for_key(key_slice);

    let desc = SerializedPipelineDesc {
        render_step_id,
        paint_key: key_slice.to_vec(),
        render_pass: (*rp).to_rs(),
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
// 9. GraphicsPipeline & PipelineManager (`GraphicsPipeline.cpp`, `PipelineManager.cpp`)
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
    let s = pipelines::format_graphics_pipeline_desc(
        str_from_raw(step_name, step_len),
        str_from_raw(key_str, key_len),
    );
    emit_str(&s, out_cb, ctx);
}

fn pm_table() -> &'static Mutex<HashMap<usize, PipelineManagerState>> {
    static TABLE: OnceLock<Mutex<HashMap<usize, PipelineManagerState>>> = OnceLock::new();
    TABLE.get_or_init(|| Mutex::new(HashMap::new()))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_create(pm_id: usize, has_executor: bool) {
    let mut table = pm_table().lock().unwrap();
    table.insert(pm_id, PipelineManagerState::new(has_executor));
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_destroy(pm_id: usize) {
    let mut table = pm_table().lock().unwrap();
    table.remove(&pm_id);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_priority_from_flags(flags: u8) -> i32 {
    PipelinePriority::from_creation_flags(flags) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_select_work_list(
    pm_id: usize,
    priority: i32,
) -> i32 {
    let table = pm_table().lock().unwrap();
    let Some(mgr) = table.get(&pm_id) else {
        return -1;
    };
    let prio = PipelinePriority::from_i32(priority).unwrap_or(PipelinePriority::High);
    mgr.select_work_list(prio).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_find_or_record_task(
    pm_id: usize,
    key: *const u32,
    key_len: usize,
    out_handle: *mut u64,
) -> bool {
    let k = if key.is_null() || key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(key, key_len)
    };
    let mut table = pm_table().lock().unwrap();
    let mgr = table.entry(pm_id).or_default();
    if let Some(h) = mgr.find_existing_task(k) {
        if !out_handle.is_null() {
            *out_handle = h;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_insert_task(
    pm_id: usize,
    key: *const u32,
    key_len: usize,
    handle: u64,
) {
    let k = if key.is_null() || key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(key, key_len)
    };
    let mut table = pm_table().lock().unwrap();
    let mgr = table.entry(pm_id).or_default();
    mgr.insert_task(k, handle);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_mark_started(
    pm_id: usize,
    key: *const u32,
    key_len: usize,
) {
    let k = if key.is_null() || key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(key, key_len)
    };
    let mut table = pm_table().lock().unwrap();
    if let Some(mgr) = table.get_mut(&pm_id) {
        mgr.mark_task_started(k);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_remove_task(
    pm_id: usize,
    key: *const u32,
    key_len: usize,
) {
    let k = if key.is_null() || key_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(key, key_len)
    };
    let mut table = pm_table().lock().unwrap();
    if let Some(mgr) = table.get_mut(&pm_id) {
        mgr.remove_task(k);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_get_work(
    pm_id: usize,
    incl_in_progress: bool,
    out_handle: *mut u64,
) -> bool {
    let table = pm_table().lock().unwrap();
    let Some(mgr) = table.get(&pm_id) else {
        return false;
    };
    if let Some(h) = mgr.get_work(incl_in_progress) {
        if !out_handle.is_null() {
            *out_handle = h;
        }
        true
    } else {
        false
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_shaders_pm_detach_executor(pm_id: usize) {
    let mut table = pm_table().lock().unwrap();
    if let Some(mgr) = table.get_mut(&pm_id) {
        mgr.detach_executor();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_shaders_pm_stats(
    pm_id: usize,
    out_found: *mut i32,
    out_created: *mut i32,
) {
    let table = pm_table().lock().unwrap();
    let stats = table.get(&pm_id).map(|m| m.stats()).unwrap_or_default();
    if !out_found.is_null() {
        *out_found = stats.num_preemptively_found_tasks;
    }
    if !out_created.is_null() {
        *out_created = stats.num_tasks_created;
    }
}
