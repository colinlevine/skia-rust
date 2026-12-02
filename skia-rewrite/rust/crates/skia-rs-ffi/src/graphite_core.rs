//! C++/Rust FFI exports for Phase 4B Module P4.19 (`skia-rs-graphite-core`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_graphite_core`.

use core::ffi::{c_char, c_void};
use core::ptr;
use core::slice;
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use skia_rs_color::image_info::ColorType;
use skia_rs_geometry::ISize;
use skia_rs_gpu_shared::data_utils::TextureCompressionType;
use skia_rs_gpu_shared::swizzle::Swizzle;

use skia_rs_graphite_core::caps::{self, FormatSupport};
use skia_rs_graphite_core::descriptors::{
    self, YuvaPlaneBackendTextureDesc, YuvaPlaneTextureInfoDesc,
};
use skia_rs_graphite_core::global_cache::{self, GlobalCacheState, PipelineStats};
use skia_rs_graphite_core::proxy_cache;
use skia_rs_graphite_core::resource;
use skia_rs_graphite_core::resource_cache::{
    KeyWords, PurgedResourceInfo, ResourceCacheCounters, ResourceCacheState,
};
use skia_rs_graphite_core::scratch_resource_manager::ScratchResourceManagerState;
use skia_rs_graphite_core::shared_context;
use skia_rs_graphite_core::texture_format::{self, TextureFormat, TEXTURE_FORMAT_COUNT};
use skia_rs_graphite_core::texture_format_xfer::{self, ColorSpaceXformFlags};
use skia_rs_graphite_core::types::{BackendApi, Layout, Ownership, SampleCount, Shareable, Tiling};

// ============================================================================
// Helpers
// ============================================================================

unsafe fn write_str_to_c(s: &str, out_buf: *mut u8, out_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

unsafe fn key_from_raw(words: *const u32, count: usize) -> KeyWords {
    if words.is_null() || count == 0 {
        KeyWords::default()
    } else {
        KeyWords::from_raw(slice::from_raw_parts(words, count))
    }
}

// ============================================================================
// 1. TextureFormat (`src/gpu/graphite/TextureFormat.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_name(format: u8) -> *const c_char {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_name_cstr(tf).as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_compression_type(format: u8) -> i32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_compression_type(tf) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_compression_type_to_texture_format(compression: i32) -> u8 {
    let ct = TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None);
    texture_format::compression_type_to_texture_format(ct) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_bytes_per_block(format: u8) -> i32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_bytes_per_block(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_channel_mask(format: u8) -> u32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_channel_mask(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_is_depth_or_stencil(format: u8) -> bool {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_is_depth_or_stencil(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_has_depth(format: u8) -> bool {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_has_depth(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_has_stencil(format: u8) -> bool {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_has_stencil(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_is_multiplanar(format: u8) -> bool {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_is_multiplanar(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_auto_clamps(format: u8) -> bool {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_auto_clamps(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_format_is_floating_point(format: u8) -> bool {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::texture_format_is_floating_point(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_read_swizzle_for_color_type(ct: i32, format: u8) -> u16 {
    let ct = ColorType::from_i32(ct).unwrap_or(ColorType::Unknown);
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::read_swizzle_for_color_type(ct, tf).as_key()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_write_swizzle_for_color_type(
    ct: i32,
    format: u8,
    out_key: *mut u16,
) -> bool {
    let ct = ColorType::from_i32(ct).unwrap_or(ColorType::Unknown);
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    match texture_format::write_swizzle_for_color_type(ct, tf) {
        Some(swz) => {
            if !out_key.is_null() {
                *out_key = swz.as_key();
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_preferred_texture_formats(
    ct: i32,
    out_len: *mut usize,
) -> *const u8 {
    let ct = ColorType::from_i32(ct).unwrap_or(ColorType::Unknown);
    let slice = texture_format::preferred_texture_formats(ct);
    if !out_len.is_null() {
        *out_len = slice.len();
    }
    if slice.is_empty() {
        ptr::null()
    } else {
        slice.as_ptr() as *const u8
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_texture_format_color_type_info(
    format: u8,
    out_ct: *mut i32,
    out_ops: *mut u8,
) {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let (ct, ops) = texture_format::texture_format_color_type_info(tf);
    if !out_ct.is_null() {
        *out_ct = ct as i32;
    }
    if !out_ops.is_null() {
        *out_ops = ops;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_are_color_type_and_format_compatible(
    ct: i32,
    format: u8,
) -> bool {
    let ct = ColorType::from_i32(ct).unwrap_or(ColorType::Unknown);
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    texture_format::are_color_type_and_format_compatible(ct, tf)
}

// ============================================================================
// 2. TextureFormatXferFn (`src/gpu/graphite/TextureFormatXferFn.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiColorSpaceXformFlags {
    pub unpremul: bool,
    pub linearize: bool,
    pub src_ootf: bool,
    pub gamut_transform: bool,
    pub dst_ootf: bool,
    pub encode: bool,
    pub premul: bool,
}

impl From<FfiColorSpaceXformFlags> for ColorSpaceXformFlags {
    fn from(f: FfiColorSpaceXformFlags) -> Self {
        Self {
            unpremul: f.unpremul,
            linearize: f.linearize,
            src_ootf: f.src_ootf,
            gamut_transform: f.gamut_transform,
            dst_ootf: f.dst_ootf,
            encode: f.encode,
            premul: f.premul,
        }
    }
}

impl From<ColorSpaceXformFlags> for FfiColorSpaceXformFlags {
    fn from(f: ColorSpaceXformFlags) -> Self {
        Self {
            unpremul: f.unpremul,
            linearize: f.linearize,
            src_ootf: f.src_ootf,
            gamut_transform: f.gamut_transform,
            dst_ootf: f.dst_ootf,
            encode: f.encode,
            premul: f.premul,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiXferPlan {
    pub format: u8,
    pub pre_ops: u8,
    pub post_ops: u8,
    pub is_cpu_to_gpu: bool,
    pub rp_mode: u8,
    pub rp_src_ct: i32,
    pub rp_dst_ct: i32,
    pub rp_src_bpp: i32,
    pub rp_dst_bpp: i32,
    pub rp_swizzle_key: u16,
    pub rp_luminance: bool,
    pub cs_flags: FfiColorSpaceXformFlags,
}

impl From<texture_format_xfer::XferPlan> for FfiXferPlan {
    fn from(p: texture_format_xfer::XferPlan) -> Self {
        Self {
            format: p.format as u8,
            pre_ops: p.pre_ops,
            post_ops: p.post_ops,
            is_cpu_to_gpu: p.is_cpu_to_gpu,
            rp_mode: p.rp_mode as u8,
            rp_src_ct: p.rp_src_ct as i32,
            rp_dst_ct: p.rp_dst_ct as i32,
            rp_src_bpp: p.rp_src_bpp,
            rp_dst_bpp: p.rp_dst_bpp,
            rp_swizzle_key: p.rp_swizzle.as_key(),
            rp_luminance: p.rp_luminance,
            cs_flags: p.cs_flags.into(),
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_xfer_plan_cpu_to_gpu(
    src_ct: i32,
    cs_flags: FfiColorSpaceXformFlags,
    dst_format: u8,
    dst_read_swizzle: u16,
    out_plan: *mut FfiXferPlan,
) -> bool {
    let ct = ColorType::from_i32(src_ct).unwrap_or(ColorType::Unknown);
    let tf = TextureFormat::from_u8(dst_format).unwrap_or(TextureFormat::Unsupported);
    match texture_format_xfer::plan_cpu_to_gpu(ct, cs_flags.into(), tf, Swizzle::from_key(dst_read_swizzle)) {
        Some(plan) => {
            if !out_plan.is_null() {
                *out_plan = plan.into();
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_xfer_plan_gpu_to_cpu(
    src_format: u8,
    src_read_swizzle: u16,
    cs_flags: FfiColorSpaceXformFlags,
    dst_ct: i32,
    out_plan: *mut FfiXferPlan,
) -> bool {
    let tf = TextureFormat::from_u8(src_format).unwrap_or(TextureFormat::Unsupported);
    let ct = ColorType::from_i32(dst_ct).unwrap_or(ColorType::Unknown);
    match texture_format_xfer::plan_gpu_to_cpu(tf, Swizzle::from_key(src_read_swizzle), cs_flags.into(), ct) {
        Some(plan) => {
            if !out_plan.is_null() {
                *out_plan = plan.into();
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_xfer_plan_identity(
    format: u8,
    out_plan: *mut FfiXferPlan,
) -> bool {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    match texture_format_xfer::plan_identity(tf) {
        Some(plan) => {
            if !out_plan.is_null() {
                *out_plan = plan.into();
            }
            true
        }
        None => false,
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct FfiRowInvokePlan {
    pub row_invoke_count: i32,
    pub adjusted_width: i32,
    pub adjusted_height: i32,
    pub src_stride_px: i32,
    pub dst_stride_px: i32,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_xfer_compute_row_invoke_plan(
    format: u8,
    pre_ops: u8,
    post_ops: u8,
    has_rp: bool,
    has_swizzler: bool,
    rp_is_empty: bool,
    rp_src_bpp: i32,
    rp_dst_bpp: i32,
    width: i32,
    height: i32,
    src_row_bytes: usize,
    dst_row_bytes: usize,
) -> FfiRowInvokePlan {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let p = texture_format_xfer::compute_row_invoke_plan(
        tf,
        pre_ops,
        post_ops,
        has_rp,
        has_swizzler,
        rp_is_empty,
        rp_src_bpp,
        rp_dst_bpp,
        width,
        height,
        src_row_bytes,
        dst_row_bytes,
    );
    FfiRowInvokePlan {
        row_invoke_count: p.row_invoke_count,
        adjusted_width: p.adjusted_width,
        adjusted_height: p.adjusted_height,
        src_stride_px: p.src_stride_px,
        dst_stride_px: p.dst_stride_px,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_xfer_run_row(
    format: u8,
    ops: u8,
    src: *const u8,
    dst: *mut u8,
    width: i32,
) {
    if width <= 0 || dst.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let w = width as usize;
    let (src_bpp, dst_bpp) = texture_format_xfer::xfer_row_bpps(tf, ops);
    let src_slice = if src_bpp == 0 || src.is_null() {
        &[]
    } else {
        slice::from_raw_parts(src, w * src_bpp)
    };
    let dst_slice = slice::from_raw_parts_mut(dst, w * dst_bpp);
    texture_format_xfer::run_xfer_row(tf, ops, src_slice, dst_slice, w);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_xfer_is_ignore_src_force_opaque(
    pre_ops: u8,
    post_ops: u8,
) -> bool {
    texture_format_xfer::is_ignore_src_force_opaque(pre_ops, post_ops)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_xfer_is_drop_or_pad_alpha(
    pre_ops: u8,
    post_ops: u8,
) -> bool {
    texture_format_xfer::is_drop_or_pad_alpha(pre_ops, post_ops)
}

// ============================================================================
// 3. Caps (`src/gpu/graphite/Caps.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_fallback_texture_limits(
    max_tex_size: i32,
    out_size: *mut i32,
    out_bytes: *mut i32,
) {
    let (sz, bytes) = caps::compute_fallback_texture_limits(max_tex_size);
    if !out_size.is_null() {
        *out_size = sz;
    }
    if !out_bytes.is_null() {
        *out_bytes = bytes;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_is_sample_count_supported(
    optimal_table: *const FormatSupport,
    format: u8,
    sample_count: u8,
) -> bool {
    if optimal_table.is_null() {
        return false;
    }
    let Some(tf) = TextureFormat::from_u8(format) else {
        return false;
    };
    let Some(sc) = SampleCount::from_u8(sample_count) else {
        return false;
    };
    let table: &[FormatSupport; TEXTURE_FORMAT_COUNT] =
        &*(optimal_table as *const [FormatSupport; TEXTURE_FORMAT_COUNT]);
    caps::is_sample_count_supported(table, tf, sc)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_get_depth_stencil_format(
    optimal_table: *const FormatSupport,
    avoid_msaa: bool,
    dss_flags: i32,
) -> u8 {
    if optimal_table.is_null() {
        return TextureFormat::Unsupported as u8;
    }
    let table: &[FormatSupport; TEXTURE_FORMAT_COUNT] =
        &*(optimal_table as *const [FormatSupport; TEXTURE_FORMAT_COUNT]);
    caps::get_depth_stencil_format(table, avoid_msaa, dss_flags) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_is_supported(
    table_ptr: *const FormatSupport,
    format: u8,
    tex_usage: u8,
    tiling: u8,
    sample_count: u8,
    is_protected: bool,
    test_usage: u8,
    allow_msaa: bool,
    allow_external: bool,
    allow_compressed: bool,
    allow_protected: bool,
) -> bool {
    if table_ptr.is_null() {
        return false;
    }
    let Some(tf) = TextureFormat::from_u8(format) else {
        return false;
    };
    let Some(tl) = Tiling::from_u8(tiling) else {
        return false;
    };
    let Some(sc) = SampleCount::from_u8(sample_count) else {
        return false;
    };
    let table: &caps::FormatSupportTable = &*(table_ptr as *const caps::FormatSupportTable);
    caps::is_supported(
        table,
        tf,
        tex_usage,
        tl,
        sc,
        is_protected,
        test_usage,
        allow_msaa,
        allow_external,
        allow_compressed,
        allow_protected,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_select_default_texture(
    optimal_table: *const FormatSupport,
    protected_support: bool,
    usage: u8,
    formats: *const u8,
    format_count: usize,
    sample_count: u8,
    is_protected: bool,
    discardable: bool,
    out_format: *mut u8,
    out_usage: *mut u8,
) -> bool {
    if optimal_table.is_null() || formats.is_null() || format_count == 0 {
        return false;
    }
    let Some(sc) = SampleCount::from_u8(sample_count) else {
        return false;
    };
    let table: &[FormatSupport; TEXTURE_FORMAT_COUNT] =
        &*(optimal_table as *const [FormatSupport; TEXTURE_FORMAT_COUNT]);
    let raw_fmts = slice::from_raw_parts(formats, format_count);
    let mut tf_buf = Vec::with_capacity(format_count);
    for &f in raw_fmts {
        tf_buf.push(TextureFormat::from_u8(f).unwrap_or(TextureFormat::Unsupported));
    }
    match caps::select_default_texture(
        table,
        protected_support,
        usage,
        &tf_buf,
        sc,
        is_protected,
        discardable,
    ) {
        Some(sel) => {
            if !out_format.is_null() {
                *out_format = sel.format as u8;
            }
            if !out_usage.is_null() {
                *out_usage = sel.usage;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_select_default_sampled_texture(
    optimal_table: *const FormatSupport,
    protected_support: bool,
    color_type: i32,
    is_protected: bool,
    renderable: bool,
    out_format: *mut u8,
    out_usage: *mut u8,
) -> bool {
    if optimal_table.is_null() {
        return false;
    }
    let ct = ColorType::from_i32(color_type).unwrap_or(ColorType::Unknown);
    let table: &[FormatSupport; TEXTURE_FORMAT_COUNT] =
        &*(optimal_table as *const [FormatSupport; TEXTURE_FORMAT_COUNT]);
    match caps::select_default_sampled_texture(table, protected_support, ct, is_protected, renderable)
    {
        Some(sel) => {
            if !out_format.is_null() {
                *out_format = sel.format as u8;
            }
            if !out_usage.is_null() {
                *out_usage = sel.usage;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_select_default_compressed_texture(
    optimal_table: *const FormatSupport,
    protected_support: bool,
    compression: i32,
    is_protected: bool,
    out_format: *mut u8,
    out_usage: *mut u8,
) -> bool {
    if optimal_table.is_null() {
        return false;
    }
    let c = TextureCompressionType::from_i32(compression).unwrap_or(TextureCompressionType::None);
    let table: &[FormatSupport; TEXTURE_FORMAT_COUNT] =
        &*(optimal_table as *const [FormatSupport; TEXTURE_FORMAT_COUNT]);
    match caps::select_default_compressed_texture(table, protected_support, c, is_protected) {
        Some(sel) => {
            if !out_format.is_null() {
                *out_format = sel.format as u8;
            }
            if !out_usage.is_null() {
                *out_usage = sel.usage;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_select_default_storage_texture(
    optimal_table: *const FormatSupport,
    protected_support: bool,
    color_type: i32,
    out_format: *mut u8,
    out_usage: *mut u8,
) -> bool {
    if optimal_table.is_null() {
        return false;
    }
    let ct = ColorType::from_i32(color_type).unwrap_or(ColorType::Unknown);
    let table: &[FormatSupport; TEXTURE_FORMAT_COUNT] =
        &*(optimal_table as *const [FormatSupport; TEXTURE_FORMAT_COUNT]);
    match caps::select_default_storage_texture(table, protected_support, ct) {
        Some(sel) => {
            if !out_format.is_null() {
                *out_format = sel.format as u8;
            }
            if !out_usage.is_null() {
                *out_usage = sel.usage;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_caps_get_compatible_msaa_sample_count(
    optimal_table: *const FormatSupport,
    avoid_msaa: bool,
    max_internal_sc: u8,
    format: u8,
    info_sc: u8,
) -> u8 {
    if optimal_table.is_null() {
        return SampleCount::K1 as u8;
    }
    let max_sc = SampleCount::from_u8(max_internal_sc).unwrap_or(SampleCount::K1);
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let sc = SampleCount::from_u8(info_sc).unwrap_or(SampleCount::K1);
    let table: &[FormatSupport; TEXTURE_FORMAT_COUNT] =
        &*(optimal_table as *const [FormatSupport; TEXTURE_FORMAT_COUNT]);
    caps::get_compatible_msaa_sample_count(table, avoid_msaa, max_sc, tf, sc) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_caps_get_dst_read_strategy(fb_fetch_support: bool) -> u8 {
    caps::get_dst_read_strategy(fb_fetch_support) as u8
}

// ============================================================================
// 4. Descriptors (TextureInfo, BackendTexture, BackendSemaphore, YUVA, Key)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_generate_resource_type(out_type: *mut u32) -> bool {
    match descriptors::generate_graphite_resource_type() {
        Some(t) => {
            if !out_type.is_null() {
                *out_type = t;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_info_base_compatible(
    lhs_backend: u32,
    lhs_sc: u8,
    lhs_mip: bool,
    rhs_backend: u32,
    rhs_sc: u8,
    rhs_mip: bool,
) -> u8 {
    let lb = BackendApi::from_u32(lhs_backend).unwrap_or(BackendApi::Unsupported);
    let rb = BackendApi::from_u32(rhs_backend).unwrap_or(BackendApi::Unsupported);
    let lsc = SampleCount::from_u8(lhs_sc).unwrap_or(SampleCount::K1);
    let rsc = SampleCount::from_u8(rhs_sc).unwrap_or(SampleCount::K1);
    descriptors::texture_info_base_compatible(lb, lsc, lhs_mip, rb, rsc, rhs_mip) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_texture_info_to_string(
    is_valid: bool,
    backend: u32,
    view_format: u8,
    backend_str: *const u8,
    backend_str_len: usize,
    sample_count: u8,
    mipmapped: bool,
    is_protected: bool,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let b = BackendApi::from_u32(backend).unwrap_or(BackendApi::Unsupported);
    let tf = TextureFormat::from_u8(view_format).unwrap_or(TextureFormat::Unsupported);
    let sc = SampleCount::from_u8(sample_count).unwrap_or(SampleCount::K1);
    let bstr = if backend_str.is_null() || backend_str_len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(backend_str, backend_str_len)).unwrap_or("")
    };
    let s = descriptors::format_texture_info_to_string(
        is_valid,
        b,
        tf,
        bstr,
        sc,
        mipmapped,
        is_protected,
    );
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_backend_texture_is_supported_api(backend: u32) -> bool {
    let b = BackendApi::from_u32(backend).unwrap_or(BackendApi::Unsupported);
    descriptors::is_supported_backend_texture_api(b)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_backend_texture_base_equal(
    lhs_valid: bool,
    rhs_valid: bool,
    lw: i32,
    lh: i32,
    rw: i32,
    rh: i32,
    info_equal: bool,
) -> bool {
    descriptors::backend_texture_base_equal(
        lhs_valid,
        rhs_valid,
        ISize { width: lw, height: lh },
        ISize { width: rw, height: rh },
        info_equal,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_backend_semaphore_supports_api(backend: u32) -> bool {
    let b = BackendApi::from_u32(backend).unwrap_or(BackendApi::Unsupported);
    descriptors::backend_semaphore_supports_api(b)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_yuva_validate_texture_infos(
    yuva_valid: bool,
    num_planes: i32,
    planes: *const YuvaPlaneTextureInfoDesc,
    planes_len: usize,
) -> bool {
    let slice = if planes.is_null() || planes_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(planes, planes_len)
    };
    descriptors::validate_yuva_texture_infos(yuva_valid, num_planes, slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_yuva_validate_backend_textures(
    yuva_valid: bool,
    num_planes: i32,
    planes: *const YuvaPlaneBackendTextureDesc,
    planes_len: usize,
) -> bool {
    let slice = if planes.is_null() || planes_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(planes, planes_len)
    };
    descriptors::validate_yuva_backend_textures(yuva_valid, num_planes, slice)
}

// ============================================================================
// 5. Resource, Texture, TextureProxy, Sampler
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_create_resource_unique_id() -> u32 {
    resource::create_resource_unique_id()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_should_dump_resource_memory(
    ownership: u8,
    budgeted: bool,
    gpu_memory_size: usize,
    is_texture: bool,
    dump_wrapped: bool,
    dump_unbudgeted: bool,
    dump_sizeless: bool,
) -> bool {
    let own = Ownership::from_u8(ownership).unwrap_or(Ownership::Owned);
    resource::should_dump_resource_memory(
        own,
        budgeted,
        gpu_memory_size,
        is_texture,
        dump_wrapped,
        dump_unbudgeted,
        dump_sizeless,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_format_resource_dump_name(
    unique_id: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let s = resource::format_resource_dump_name(unique_id);
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_initial_gpu_memory_size(
    is_transient: bool,
    computed_size: usize,
) -> usize {
    resource::texture_initial_gpu_memory_size(is_transient, computed_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_format_texture_dimensions(
    w: i32,
    h: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let s = resource::format_texture_dimensions(w, h);
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_proxy_info_and_size_valid(
    w: i32,
    h: i32,
    info_valid: bool,
    max_tex_size: i32,
) -> bool {
    resource::texture_proxy_info_and_size_valid(w, h, info_valid, max_tex_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_proxy_is_fully_lazy(w: i32, h: i32) -> bool {
    resource::texture_proxy_is_fully_lazy(w, h)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_texture_proxy_should_instantiate_on_make(
    budgeted: bool,
) -> bool {
    resource::texture_proxy_should_instantiate_on_make(budgeted)
}

// ============================================================================
// 6. ResourceCache (`src/gpu/graphite/ResourceCache.cpp`)
// ============================================================================

fn resource_cache_registry() -> &'static Mutex<HashMap<usize, Box<ResourceCacheState>>> {
    static REG: OnceLock<Mutex<HashMap<usize, Box<ResourceCacheState>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

struct ResourceCacheLease {
    key: usize,
    state: Option<Box<ResourceCacheState>>,
}

impl ResourceCacheLease {
    fn take(key: usize) -> Option<Self> {
        let mut map = resource_cache_registry().lock().unwrap();
        let state = map.remove(&key)?;
        Some(Self {
            key,
            state: Some(state),
        })
    }

    fn get_mut(&mut self) -> &mut ResourceCacheState {
        self.state.as_mut().unwrap()
    }
}

impl Drop for ResourceCacheLease {
    fn drop(&mut self) {
        if let Some(state) = self.state.take() {
            let mut map = resource_cache_registry().lock().unwrap();
            map.insert(self.key, state);
        }
    }
}

pub type FfiTokenUpdateFn = unsafe extern "C" fn(ctx: *mut c_void, handle: usize, new_token: u32);
pub type FfiPurgedCb =
    unsafe extern "C" fn(ctx: *mut c_void, info: FfiPurgedResourceInfo);

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiFindResourceResult {
    pub found: bool,
    pub handle: usize,
    pub removed_from_map: bool,
    pub budget_changed_to_no: bool,
    pub moved_out_of_purgeable: bool,
    pub new_shareable: u8,
    pub new_use_token: u32,
    pub gpu_memory_size: usize,
    pub is_protected: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiReturnedResourceResult {
    pub shareable_reset_to_no: bool,
    pub added_to_map: bool,
    pub budget_changed_to_yes: bool,
    pub old_gpu_memory_size: usize,
    pub new_gpu_memory_size: usize,
    pub size_changed: bool,
    pub budgeted_now: bool,
    pub is_protected: bool,
    pub new_use_token: u32,
    pub moved_to_purgeable: bool,
    pub purged_immediately: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FfiPurgedResourceInfo {
    pub handle: usize,
    pub gpu_memory_size: usize,
    pub is_protected: bool,
    pub was_in_purgeable_queue: bool,
    pub was_unbudgeted: bool,
}

impl From<PurgedResourceInfo> for FfiPurgedResourceInfo {
    fn from(p: PurgedResourceInfo) -> Self {
        Self {
            handle: p.handle,
            gpu_memory_size: p.gpu_memory_size,
            is_protected: p.is_protected,
            was_in_purgeable_queue: p.was_in_purgeable_queue,
            was_unbudgeted: p.was_unbudgeted,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_cache_create(cache_id: usize, max_bytes: usize) {
    let mut map = resource_cache_registry().lock().unwrap();
    map.insert(cache_id, Box::new(ResourceCacheState::new(max_bytes)));
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_cache_destroy(cache_id: usize) {
    let mut map = resource_cache_registry().lock().unwrap();
    map.remove(&cache_id);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_set_max_budget(
    cache_id: usize,
    max_bytes: usize,
    out_counters: *mut ResourceCacheCounters,
) {
    if let Some(mut lease) = ResourceCacheLease::take(cache_id) {
        let state = lease.get_mut();
        state.set_max_budget(max_bytes);
        if !out_counters.is_null() {
            *out_counters = state.counters();
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_insert_resource(
    cache_id: usize,
    handle: usize,
    key_words: *const u32,
    key_count: usize,
    gpu_memory_size: usize,
    is_protected: bool,
    budgeted: bool,
    shareable: u8,
    now_ns: u64,
    token_update_cb: Option<FfiTokenUpdateFn>,
    cb_ctx: *mut c_void,
    out_counters: *mut ResourceCacheCounters,
) -> u32 {
    let Some(mut lease) = ResourceCacheLease::take(cache_id) else {
        return 0;
    };
    let key = key_from_raw(key_words, key_count);
    let sh = Shareable::from_u8(shareable).unwrap_or(Shareable::No);
    let state = lease.get_mut();
    let (token, updates) = state.insert_resource(
        handle,
        key,
        gpu_memory_size,
        is_protected,
        budgeted,
        sh,
        now_ns,
    );
    if !out_counters.is_null() {
        *out_counters = state.counters();
    }
    drop(lease);
    if let Some(cb) = token_update_cb {
        for (h, t) in updates {
            cb(cb_ctx, h, t);
        }
    }
    token
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_find_and_ref_resource(
    cache_id: usize,
    key_words: *const u32,
    key_count: usize,
    budgeted: bool,
    shareable: u8,
    unavailable_handles: *const usize,
    unavailable_count: usize,
    has_unavailable: bool,
    token_update_cb: Option<FfiTokenUpdateFn>,
    cb_ctx: *mut c_void,
    out_counters: *mut ResourceCacheCounters,
) -> FfiFindResourceResult {
    let Some(mut lease) = ResourceCacheLease::take(cache_id) else {
        return FfiFindResourceResult::default();
    };
    let key = key_from_raw(key_words, key_count);
    let sh = Shareable::from_u8(shareable).unwrap_or(Shareable::No);
    let unavail_set = if has_unavailable {
        let mut s = HashSet::with_capacity(unavailable_count);
        if !unavailable_handles.is_null() && unavailable_count > 0 {
            for &h in slice::from_raw_parts(unavailable_handles, unavailable_count) {
                s.insert(h);
            }
        }
        Some(s)
    } else {
        None
    };

    let state = lease.get_mut();
    let (res, updates) = state.find_and_ref_resource(&key, budgeted, sh, unavail_set.as_ref());
    if !out_counters.is_null() {
        *out_counters = state.counters();
    }
    drop(lease);
    if let Some(cb) = token_update_cb {
        for (h, t) in updates {
            cb(cb_ctx, h, t);
        }
    }
    FfiFindResourceResult {
        found: res.found,
        handle: res.handle,
        removed_from_map: res.removed_from_map,
        budget_changed_to_no: res.budget_changed_to_no,
        moved_out_of_purgeable: res.moved_out_of_purgeable,
        new_shareable: res.new_shareable as u8,
        new_use_token: res.new_use_token,
        gpu_memory_size: res.gpu_memory_size,
        is_protected: res.is_protected,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_process_returned_resource(
    cache_id: usize,
    handle: usize,
    is_reusable: bool,
    is_purgeable: bool,
    new_gpu_memory_size: usize,
    delete_asap: bool,
    now_ns: u64,
    token_update_cb: Option<FfiTokenUpdateFn>,
    cb_ctx: *mut c_void,
    out_counters: *mut ResourceCacheCounters,
) -> FfiReturnedResourceResult {
    let Some(mut lease) = ResourceCacheLease::take(cache_id) else {
        return FfiReturnedResourceResult::default();
    };
    let state = lease.get_mut();
    let (res, updates) = state.process_returned_resource(
        handle,
        is_reusable,
        is_purgeable,
        new_gpu_memory_size,
        delete_asap,
        now_ns,
    );
    if !out_counters.is_null() {
        *out_counters = state.counters();
    }
    drop(lease);
    if let Some(cb) = token_update_cb {
        for (h, t) in updates {
            cb(cb_ctx, h, t);
        }
    }
    FfiReturnedResourceResult {
        shareable_reset_to_no: res.shareable_reset_to_no,
        added_to_map: res.added_to_map,
        budget_changed_to_yes: res.budget_changed_to_yes,
        old_gpu_memory_size: res.old_gpu_memory_size,
        new_gpu_memory_size: res.new_gpu_memory_size,
        size_changed: res.size_changed,
        budgeted_now: res.budgeted_now,
        is_protected: res.is_protected,
        new_use_token: res.new_use_token,
        moved_to_purgeable: res.moved_to_purgeable,
        purged_immediately: res.purged_immediately,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_purge_as_needed(
    cache_id: usize,
    purged_cb: Option<FfiPurgedCb>,
    cb_ctx: *mut c_void,
    out_counters: *mut ResourceCacheCounters,
) {
    let Some(mut lease) = ResourceCacheLease::take(cache_id) else {
        return;
    };
    let state = lease.get_mut();
    let purged = state.purge_as_needed();
    if !out_counters.is_null() {
        *out_counters = state.counters();
    }
    drop(lease);
    if let Some(cb) = purged_cb {
        for info in purged {
            cb(cb_ctx, info.into());
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_sorted_purgeable(
    cache_id: usize,
    out_handles: *mut usize,
    cap: usize,
) -> usize {
    let Some(mut lease) = ResourceCacheLease::take(cache_id) else {
        return 0;
    };
    let handles = lease.get_mut().sorted_purgeable_handles();
    if !out_handles.is_null() && cap > 0 {
        let n = handles.len().min(cap);
        ptr::copy_nonoverlapping(handles.as_ptr(), out_handles, n);
    }
    handles.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_purge_single_purgeable(
    cache_id: usize,
    handle: usize,
    out_info: *mut FfiPurgedResourceInfo,
    out_counters: *mut ResourceCacheCounters,
) -> bool {
    let Some(mut lease) = ResourceCacheLease::take(cache_id) else {
        return false;
    };
    let state = lease.get_mut();
    let info = state.purge_single_purgeable(handle);
    if !out_counters.is_null() {
        *out_counters = state.counters();
    }
    match info {
        Some(i) => {
            if !out_info.is_null() {
                *out_info = i.into();
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_shutdown(
    cache_id: usize,
    purged_cb: Option<FfiPurgedCb>,
    cb_ctx: *mut c_void,
    out_counters: *mut ResourceCacheCounters,
) {
    let Some(mut lease) = ResourceCacheLease::take(cache_id) else {
        return;
    };
    let state = lease.get_mut();
    let purged = state.shutdown();
    if !out_counters.is_null() {
        *out_counters = state.counters();
    }
    drop(lease);
    if let Some(cb) = purged_cb {
        for info in purged {
            cb(cb_ctx, info.into());
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_cache_counters(
    cache_id: usize,
    out_counters: *mut ResourceCacheCounters,
) {
    if out_counters.is_null() {
        return;
    }
    let map = resource_cache_registry().lock().unwrap();
    if let Some(state) = map.get(&cache_id) {
        *out_counters = state.counters();
    } else {
        *out_counters = ResourceCacheCounters::default();
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_cache_top_of_purgeable(cache_id: usize) -> usize {
    let map = resource_cache_registry().lock().unwrap();
    map.get(&cache_id)
        .and_then(|s| s.top_of_purgeable_queue())
        .unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_cache_in_purgeable(
    cache_id: usize,
    handle: usize,
) -> bool {
    let map = resource_cache_registry().lock().unwrap();
    map.get(&cache_id)
        .is_some_and(|s| s.in_purgeable_queue(handle))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_cache_overbudget(cache_id: usize) -> bool {
    let map = resource_cache_registry().lock().unwrap();
    map.get(&cache_id).is_some_and(|s| s.overbudget())
}

// ============================================================================
// 7. ScratchResourceManager (`src/gpu/graphite/ScratchResourceManager.cpp`)
// ============================================================================

fn scratch_registry() -> &'static Mutex<HashMap<usize, Box<ScratchResourceManagerState>>> {
    static REG: OnceLock<Mutex<HashMap<usize, Box<ScratchResourceManagerState>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_scratch_create(mgr_id: usize) {
    let mut map = scratch_registry().lock().unwrap();
    map.insert(mgr_id, Box::new(ScratchResourceManagerState::new()));
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_scratch_destroy(mgr_id: usize) {
    let mut map = scratch_registry().lock().unwrap();
    map.remove(&mgr_id);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_scratch_mark_unavailable(
    mgr_id: usize,
    tex_handle: usize,
) {
    let mut map = scratch_registry().lock().unwrap();
    if let Some(mgr) = map.get_mut(&mgr_id) {
        mgr.mark_unavailable(tex_handle);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_scratch_return_texture(mgr_id: usize, tex_handle: usize) {
    let mut map = scratch_registry().lock().unwrap();
    if let Some(mgr) = map.get_mut(&mgr_id) {
        mgr.return_texture(tex_handle);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_scratch_push_scope(mgr_id: usize) {
    let mut map = scratch_registry().lock().unwrap();
    if let Some(mgr) = map.get_mut(&mgr_id) {
        mgr.push_scope();
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_scratch_pop_scope(mgr_id: usize) {
    let mut map = scratch_registry().lock().unwrap();
    if let Some(mgr) = map.get_mut(&mgr_id) {
        mgr.pop_scope();
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_scratch_mark_in_use(
    mgr_id: usize,
    listener_handle: usize,
) {
    let mut map = scratch_registry().lock().unwrap();
    if let Some(mgr) = map.get_mut(&mgr_id) {
        mgr.mark_resource_in_use(listener_handle);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_scratch_peek_scope_listeners(
    mgr_id: usize,
    out_listeners: *mut usize,
    cap: usize,
) -> usize {
    let map = scratch_registry().lock().unwrap();
    let Some(mgr) = map.get(&mgr_id) else {
        return 0;
    };
    let listeners = mgr.peek_current_scope_listeners();
    if !out_listeners.is_null() && cap > 0 {
        let n = listeners.len().min(cap);
        ptr::copy_nonoverlapping(listeners.as_ptr(), out_listeners, n);
    }
    listeners.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_scratch_pop_consumed_listeners(
    mgr_id: usize,
    count: usize,
) {
    let mut map = scratch_registry().lock().unwrap();
    if let Some(mgr) = map.get_mut(&mgr_id) {
        mgr.pop_consumed_listeners(count);
    }
}

// ============================================================================
// 8. GlobalCache (`src/gpu/graphite/GlobalCache.cpp`)
// ============================================================================

fn global_cache_registry() -> &'static Mutex<HashMap<usize, Box<GlobalCacheState>>> {
    static REG: OnceLock<Mutex<HashMap<usize, Box<GlobalCacheState>>>> = OnceLock::new();
    REG.get_or_init(|| Mutex::new(HashMap::new()))
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_global_cache_create(gc_id: usize) {
    let mut map = global_cache_registry().lock().unwrap();
    map.insert(gc_id, Box::new(GlobalCacheState::new()));
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_global_cache_destroy(gc_id: usize) {
    let mut map = global_cache_registry().lock().unwrap();
    map.remove(&gc_id);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_global_cache_stats(gc_id: usize) -> PipelineStats {
    let map = global_cache_registry().lock().unwrap();
    map.get(&gc_id).map(|g| g.stats()).unwrap_or_default()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_global_cache_epoch(gc_id: usize) -> u16 {
    let map = global_cache_registry().lock().unwrap();
    map.get(&gc_id).map(|g| g.epoch()).unwrap_or(1)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_global_cache_force_next_epoch_overflow(gc_id: usize) {
    let mut map = global_cache_registry().lock().unwrap();
    if let Some(g) = map.get_mut(&gc_id) {
        g.force_next_epoch_overflow();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_global_cache_on_hit(
    gc_id: usize,
    for_precompile: bool,
    from_precompile: bool,
    was_used: bool,
    pipeline_epoch: u16,
    out_update_epoch: *mut bool,
    out_new_epoch: *mut u16,
    out_mark_used: *mut bool,
) {
    let mut map = global_cache_registry().lock().unwrap();
    if let Some(g) = map.get_mut(&gc_id) {
        let act = g.on_graphics_pipeline_hit(for_precompile, from_precompile, was_used, pipeline_epoch);
        if !out_update_epoch.is_null() {
            *out_update_epoch = act.update_epoch;
        }
        if !out_new_epoch.is_null() {
            *out_new_epoch = act.new_epoch;
        }
        if !out_mark_used.is_null() {
            *out_mark_used = act.mark_used_and_access_time;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_global_cache_on_miss(
    gc_id: usize,
    want_comp_id: bool,
    out_comp_id: *mut u32,
) {
    let mut map = global_cache_registry().lock().unwrap();
    if let Some(g) = map.get_mut(&gc_id) {
        if let Some(id) = g.on_graphics_pipeline_miss(want_comp_id) {
            if !out_comp_id.is_null() {
                *out_comp_id = id;
            }
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_global_cache_on_added(
    gc_id: usize,
    from_precompile: bool,
    out_mark_epoch: *mut u16,
    out_mark_used: *mut bool,
) {
    let mut map = global_cache_registry().lock().unwrap();
    if let Some(g) = map.get_mut(&gc_id) {
        let act = g.on_graphics_pipeline_added(from_precompile);
        if !out_mark_epoch.is_null() {
            *out_mark_epoch = act.mark_epoch;
        }
        if !out_mark_used.is_null() {
            *out_mark_used = act.mark_used_and_access_time;
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_global_cache_on_race(
    gc_id: usize,
    winner_from_precompile: bool,
    loser_from_precompile: bool,
) -> i32 {
    let mut map = global_cache_registry().lock().unwrap();
    if let Some(g) = map.get_mut(&gc_id) {
        g.on_graphics_pipeline_race(winner_from_precompile, loser_from_precompile) as i32
    } else {
        0
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_global_cache_on_log_purge(
    gc_id: usize,
    from_precompile: bool,
    was_used: bool,
) {
    let mut map = global_cache_registry().lock().unwrap();
    if let Some(g) = map.get_mut(&gc_id) {
        g.on_graphics_pipeline_log_purge(from_precompile, was_used);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_global_cache_on_purged(gc_id: usize) {
    let mut map = global_cache_registry().lock().unwrap();
    if let Some(g) = map.get_mut(&gc_id) {
        g.on_graphics_pipeline_purged();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_global_cache_report_cache_stats(
    gc_id: usize,
    out_uses: *mut u32,
    out_wrapped: *mut bool,
) {
    let mut map = global_cache_registry().lock().unwrap();
    if let Some(g) = map.get_mut(&gc_id) {
        let r = g.report_cache_stats();
        if !out_uses.is_null() {
            *out_uses = r.pipeline_uses_in_epoch;
        }
        if !out_wrapped.is_null() {
            *out_wrapped = r.epoch_wrapped;
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_global_cache_dynamic_samplers(
    supports_clamp_to_border: bool,
    out_descs: *mut u32,
    cap: usize,
) -> usize {
    let descs = global_cache::enumerate_dynamic_sampler_descs(supports_clamp_to_border);
    if !out_descs.is_null() && cap > 0 {
        let n = descs.len().min(cap);
        ptr::copy_nonoverlapping(descs.as_ptr(), out_descs, n);
    }
    descs.len()
}

// ============================================================================
// 9. ProxyCache, ResourceProvider, ThreadSafeResourceProvider, SharedContext
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_proxy_make_bitmap_key_words(
    gen_id: u32,
    ox: i32,
    oy: i32,
    w: i32,
    h: i32,
    out_words: *mut u32,
) {
    if out_words.is_null() {
        return;
    }
    let words = proxy_cache::make_bitmap_key_words(gen_id, ox, oy, w, h);
    ptr::copy_nonoverlapping(words.as_ptr(), out_words, 5);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_proxy_should_add_listener(pixel_ref_unique: bool) -> bool {
    proxy_cache::should_add_bitmap_listener(pixel_ref_unique)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_proxy_should_purge(
    has_resource: bool,
    last_access_ns: u64,
    has_purge_time: bool,
    purge_time_ns: u64,
) -> bool {
    proxy_cache::should_purge_proxy_resource(
        has_resource,
        last_access_ns,
        has_purge_time,
        purge_time_ns,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_shared_ctx_binding_layout(
    storage_support: bool,
    storage_layout: u8,
    uniform_layout: u8,
) -> u8 {
    let sl = Layout::from_u8(storage_layout).unwrap_or(Layout::Invalid);
    let ul = Layout::from_u8(uniform_layout).unwrap_or(Layout::Invalid);
    shared_context::get_binding_layout(storage_support, sl, ul) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_shared_ctx_is_protected(protected_support: bool) -> bool {
    shared_context::shared_context_is_protected(protected_support)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_core_provider_dimensions_valid(
    max_tex_size: i32,
    w: i32,
    h: i32,
) -> bool {
    shared_context::backend_texture_dimensions_valid(max_tex_size, w, h)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_core_provider_build_buffer_key_words(
    size: usize,
    buf_type: u32,
    access_pattern: u32,
    out_words: *mut u32,
) -> u16 {
    let words = shared_context::build_buffer_key_words(size, buf_type, access_pattern);
    let cnt = shared_context::BUFFER_KEY_DATA32_COUNT;
    if !out_words.is_null() {
        ptr::copy_nonoverlapping(words.as_ptr(), out_words, cnt as usize);
    }
    cnt
}
