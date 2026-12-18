//! C++/Objective-C++ FFI bindings for `skia-rs-graphite-mtl` (`P6B.12`):
//! All 14 Graphite Metal `.mm` files under `src/gpu/graphite/mtl/`.
//!
//! `unsafe` is strictly confined to this FFI boundary; all logic executes in
//! `#![forbid(unsafe_code)]` Rust inside `skia-rs-graphite-mtl`.
//!
//! Every `pub struct` / `pub enum` / `pub type` is prefixed with `GraphiteMtl*`
//! to guarantee zero global type collisions in `tools/gen_ffi_headers`.

use std::ffi::{c_char, CStr};
use std::slice;

use skia_rs_graphite_mtl::{
    caps::{self, GraphiteMtlCapsResolved, GraphiteMtlDeviceProbe as RustDeviceProbe},
    command_buffer,
    formats::{self, MtlTextureInfoSpec},
    pipelines,
    resources::{self, DepthStencilSpec, StencilFaceSpec},
    types::{
        AccessPattern, BlendCoeff, BlendEquation, CompareOp, FilterMode, LoadOp, MipmapMode,
        MtlCommandBufferStatus, MtlGpuFamily, MtlVertexStepFunction, PrimitiveType, SampleCount,
        StencilOp, StoreOp, TextureFormat, TileMode, UniformSlot, VertexAttribType,
        TEXTURE_FORMAT_COUNT,
    },
};

fn write_cstr_to_buf(s: &str, out_buf: *mut c_char, buf_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && buf_cap > 0 {
        let copy_len = bytes.len().min(buf_cap - 1);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf as *mut u8, copy_len);
            *out_buf.add(copy_len) = 0;
        }
    }
    bytes.len()
}

// ============================================================================
// 1. Pixel Formats & TextureInfo (`MtlGraphiteUtils.mm`, `MtlTextureInfo.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlTextureInfoSpec {
    pub sample_count: u8,
    pub mipmapped: bool,
    pub format: u32,
    pub usage: u32,
    pub storage_mode: u32,
    pub framebuffer_only: bool,
}

impl From<MtlTextureInfoSpec> for GraphiteMtlTextureInfoSpec {
    fn from(s: MtlTextureInfoSpec) -> Self {
        Self {
            sample_count: s.sample_count as u8,
            mipmapped: s.mipmapped,
            format: s.format,
            usage: s.usage,
            storage_mode: s.storage_mode,
            framebuffer_only: s.framebuffer_only,
        }
    }
}

impl From<GraphiteMtlTextureInfoSpec> for MtlTextureInfoSpec {
    fn from(s: GraphiteMtlTextureInfoSpec) -> Self {
        Self {
            sample_count: SampleCount::from_u8(s.sample_count).unwrap_or(SampleCount::K1),
            mipmapped: s.mipmapped,
            format: s.format,
            usage: s.usage,
            storage_mode: s.storage_mode,
            framebuffer_only: s.framebuffer_only,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_pixel_format_to_texture_format(mtl_format: u32) -> u8 {
    formats::mtl_pixel_format_to_texture_format(mtl_format) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_texture_format_to_pixel_format(texture_format: u8) -> u32 {
    match TextureFormat::from_u8(texture_format) {
        Some(tf) => formats::texture_format_to_mtl_pixel_format(tf),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_pixel_format_support(
    gpu_family: i32,
    mtl_format: u32,
) -> u8 {
    match MtlGpuFamily::from_raw(gpu_family) {
        Some(fam) => formats::mtl_pixel_format_support(fam, mtl_format),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_texture_info_from_props(
    sample_count: u32,
    mipmap_level_count: u32,
    pixel_format: u32,
    usage: u32,
    storage_mode: u32,
    framebuffer_only: bool,
) -> GraphiteMtlTextureInfoSpec {
    MtlTextureInfoSpec::from_mtl_texture_props(
        sample_count,
        mipmap_level_count,
        pixel_format,
        usage,
        storage_mode,
        framebuffer_only,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_texture_info_view_format(mtl_format: u32) -> u8 {
    formats::mtl_pixel_format_to_texture_format(mtl_format) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_texture_info_is_compatible(
    a: *const GraphiteMtlTextureInfoSpec,
    b: *const GraphiteMtlTextureInfoSpec,
    require_exact: bool,
) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    let sa: MtlTextureInfoSpec = (*a).into();
    let sb: MtlTextureInfoSpec = (*b).into();
    sa.is_compatible(&sb, require_exact)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_texture_info_backend_string(
    spec: *const GraphiteMtlTextureInfoSpec,
    out_buf: *mut c_char,
    buf_cap: usize,
) -> usize {
    if spec.is_null() {
        return 0;
    }
    let s: MtlTextureInfoSpec = (*spec).into();
    let text = s.to_backend_string();
    write_cstr_to_buf(&text, out_buf, buf_cap)
}

// ============================================================================
// 2. MtlCaps (`MtlCaps.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlDeviceProbe {
    pub family_mask: u32,
    pub sample_count_mask: u8,
    pub max_buffer_length: u64,
    pub is_intel_name: bool,
    pub is_mac_build: bool,
    pub is_depth24_stencil8_supported: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlFormatSupport {
    pub usage_mask: u8,
    pub sample_count_mask: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlCapsSummary {
    pub valid: bool,
    pub gpu_family: i32,
    pub is_mac: bool,
    pub is_apple: bool,
    pub max_texture_size: i32,
    pub required_uniform_buffer_alignment: usize,
    pub required_storage_buffer_alignment: usize,
    pub required_transfer_buffer_alignment: usize,
    pub max_storage_buffer_bytes: i32,
    pub storage_buffer_support: bool,
    pub compute_support: bool,
    pub max_varyings: i32,
    pub clamp_to_border_support: bool,
    pub avoid_msaa: bool,
    pub dual_source_blending_support: bool,
    pub vector_clamp_min_max_support: bool,
    pub fb_fetch_support: bool,
    pub subgroup_support: bool,
    pub subgroup_maximal_reconvergence: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlTextureUsageResult {
    pub usage_mask: u8,
    pub tiling: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlExtractedGraphicsDescs {
    pub valid: bool,
    pub render_step_id: u32,
    pub paint_params_id: u32,
    pub color_format: u8,
    pub color_sample_count: u8,
    pub ds_format: u8,
    pub ds_sample_count: u8,
    pub write_swizzle_key: u16,
    pub has_resolve_attachment: bool,
    pub include_depth_stencil: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_caps_resolve(
    probe: *const GraphiteMtlDeviceProbe,
    out_summary: *mut GraphiteMtlCapsSummary,
    out_formats: *mut GraphiteMtlFormatSupport,
    format_count: usize,
) -> bool {
    if probe.is_null() || out_summary.is_null() {
        return false;
    }
    let p = *probe;
    let rust_probe = RustDeviceProbe {
        family_mask: p.family_mask,
        sample_count_mask: p.sample_count_mask,
        max_buffer_length: p.max_buffer_length,
        is_intel_name: p.is_intel_name,
        is_mac_build: p.is_mac_build,
        is_depth24_stencil8_supported: p.is_depth24_stencil8_supported,
    };
    let resolved = match GraphiteMtlCapsResolved::from_probe(&rust_probe) {
        Some(r) => r,
        None => {
            *out_summary = GraphiteMtlCapsSummary::default();
            return false;
        }
    };
    *out_summary = GraphiteMtlCapsSummary {
        valid: true,
        gpu_family: resolved.gpu_family as i32,
        is_mac: resolved.is_mac,
        is_apple: resolved.is_apple,
        max_texture_size: resolved.max_texture_size,
        required_uniform_buffer_alignment: resolved.required_uniform_buffer_alignment,
        required_storage_buffer_alignment: resolved.required_storage_buffer_alignment,
        required_transfer_buffer_alignment: resolved.required_transfer_buffer_alignment,
        max_storage_buffer_bytes: resolved.max_storage_buffer_bytes,
        storage_buffer_support: resolved.storage_buffer_support,
        compute_support: resolved.compute_support,
        max_varyings: resolved.max_varyings,
        clamp_to_border_support: resolved.clamp_to_border_support,
        avoid_msaa: resolved.avoid_msaa,
        dual_source_blending_support: resolved.dual_source_blending_support,
        vector_clamp_min_max_support: resolved.vector_clamp_min_max_support,
        fb_fetch_support: resolved.fb_fetch_support,
        subgroup_support: resolved.subgroup_support,
        subgroup_maximal_reconvergence: resolved.subgroup_maximal_reconvergence,
    };
    if !out_formats.is_null() {
        let count = format_count.min(TEXTURE_FORMAT_COUNT);
        let dst = slice::from_raw_parts_mut(out_formats, count);
        for (dst_slot, src_slot) in dst.iter_mut().zip(resolved.format_support.iter()) {
            *dst_slot = GraphiteMtlFormatSupport {
                usage_mask: src_slot.usage_mask,
                sample_count_mask: src_slot.sample_count_mask,
            };
        }
    }
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_caps_get_texture_usage(
    mtl_usage: u32,
    framebuffer_only: bool,
) -> GraphiteMtlTextureUsageResult {
    let (usage_mask, tiling) = caps::get_texture_usage(mtl_usage, framebuffer_only);
    GraphiteMtlTextureUsageResult {
        usage_mask,
        tiling: tiling as u8,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_caps_default_texture_info(
    usage_mask: u8,
    format: u8,
    sample_count: u8,
    mipmapped: bool,
    discardable: bool,
    is_apple: bool,
) -> GraphiteMtlTextureInfoSpec {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let sc = SampleCount::from_u8(sample_count).unwrap_or(SampleCount::K1);
    caps::default_texture_info(usage_mask, tf, sc, mipmapped, discardable, is_apple).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_caps_render_pass_desc_key(
    color_format: u8,
    color_samples: u8,
    ds_format: u8,
    ds_samples: u8,
) -> u32 {
    let cf = TextureFormat::from_u8(color_format).unwrap_or(TextureFormat::Unsupported);
    let cs = SampleCount::from_u8(color_samples).unwrap_or(SampleCount::K1);
    let df = TextureFormat::from_u8(ds_format).unwrap_or(TextureFormat::Unsupported);
    let ds = SampleCount::from_u8(ds_samples).unwrap_or(SampleCount::K1);
    caps::render_pass_desc_key(cf, cs, df, ds)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_caps_graphics_pipeline_key(
    render_step_id: u32,
    paint_params_id: u32,
    color_format: u8,
    color_samples: u8,
    ds_format: u8,
    ds_samples: u8,
    write_swizzle_key: u16,
    out_words: *mut u32,
) {
    if out_words.is_null() {
        return;
    }
    let cf = TextureFormat::from_u8(color_format).unwrap_or(TextureFormat::Unsupported);
    let cs = SampleCount::from_u8(color_samples).unwrap_or(SampleCount::K1);
    let df = TextureFormat::from_u8(ds_format).unwrap_or(TextureFormat::Unsupported);
    let ds = SampleCount::from_u8(ds_samples).unwrap_or(SampleCount::K1);
    let words = caps::make_graphics_pipeline_key_words(
        render_step_id,
        paint_params_id,
        cf,
        cs,
        df,
        ds,
        write_swizzle_key,
    );
    std::ptr::copy_nonoverlapping(words.as_ptr(), out_words, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_caps_extract_graphics_descs(
    raw_words: *const u32,
    avoid_msaa: bool,
    avoid_depth_mode: bool,
) -> GraphiteMtlExtractedGraphicsDescs {
    if raw_words.is_null() {
        return GraphiteMtlExtractedGraphicsDescs::default();
    }
    let mut words = [0u32; 4];
    std::ptr::copy_nonoverlapping(raw_words, words.as_mut_ptr(), 4);
    match caps::extract_graphics_descs(words, avoid_msaa, avoid_depth_mode) {
        Some(d) => GraphiteMtlExtractedGraphicsDescs {
            valid: true,
            render_step_id: d.render_step_id,
            paint_params_id: d.paint_params_id,
            color_format: d.color_format as u8,
            color_sample_count: d.color_sample_count as u8,
            ds_format: d.ds_format as u8,
            ds_sample_count: d.ds_sample_count as u8,
            write_swizzle_key: d.write_swizzle_key,
            has_resolve_attachment: d.has_resolve_attachment,
            include_depth_stencil: d.include_depth_stencil,
        },
        None => GraphiteMtlExtractedGraphicsDescs::default(),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_caps_build_texture_key(
    width: i32,
    height: i32,
    mtl_format: u64,
    sample_count: u8,
    mipmapped: bool,
    is_protected: bool,
    usage: u32,
    storage_mode: u32,
    framebuffer_only: bool,
    out_words: *mut u32,
) {
    if out_words.is_null() {
        return;
    }
    let sc = SampleCount::from_u8(sample_count).unwrap_or(SampleCount::K1);
    let words = caps::build_texture_key_words(
        width,
        height,
        mtl_format,
        sc,
        mipmapped,
        is_protected,
        usage,
        storage_mode,
        framebuffer_only,
    );
    std::ptr::copy_nonoverlapping(words.as_ptr(), out_words, 5);
}

// ============================================================================
// 3. Resources (`MtlBuffer.mm`, `MtlTexture.mm`, `MtlSampler.mm`, `MtlSharedContext.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlBufferPlan {
    pub should_allocate: bool,
    pub resource_options: u32,
    pub storage_mode: u32,
    pub reusable_requires_purgeable: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_plan_buffer(
    size: usize,
    access_pattern: u8,
    is_mac_build: bool,
    is_mac_gpu: bool,
) -> GraphiteMtlBufferPlan {
    let ap = AccessPattern::from_u8(access_pattern).unwrap_or(AccessPattern::GpuOnly);
    let plan = resources::plan_buffer_alloc(size, ap, is_mac_build, is_mac_gpu);
    GraphiteMtlBufferPlan {
        should_allocate: plan.should_allocate,
        resource_options: plan.resource_options,
        storage_mode: plan.storage_mode as u32,
        reusable_requires_purgeable: plan.reusable_requires_purgeable,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_buffer_can_map(storage_mode: u32) -> bool {
    resources::buffer_can_map(storage_mode)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_buffer_needs_did_modify_range(
    is_mac_build: bool,
    storage_mode: u32,
) -> bool {
    resources::buffer_needs_did_modify_range(is_mac_build, storage_mode)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlTexturePlan {
    pub valid: bool,
    pub texture_type: u32,
    pub pixel_format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mipmap_level_count: u32,
    pub sample_count: u32,
    pub array_length: u32,
    pub usage: u32,
    pub storage_mode: u32,
    pub is_transient: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_plan_texture(
    width: i32,
    height: i32,
    max_texture_size: i32,
    sample_count: u8,
    mipmapped: bool,
    pixel_format: u32,
    usage: u32,
    storage_mode: u32,
    framebuffer_only: bool,
    is_texturable: bool,
    is_renderable: bool,
    is_storage: bool,
) -> GraphiteMtlTexturePlan {
    let sc = SampleCount::from_u8(sample_count).unwrap_or(SampleCount::K1);
    let p = resources::plan_texture_descriptor(
        width,
        height,
        max_texture_size,
        sc,
        mipmapped,
        pixel_format,
        usage,
        storage_mode,
        framebuffer_only,
        is_texturable,
        is_renderable,
        is_storage,
    );
    GraphiteMtlTexturePlan {
        valid: p.valid,
        texture_type: p.texture_type as u32,
        pixel_format: p.pixel_format,
        width: p.width,
        height: p.height,
        depth: p.depth,
        mipmap_level_count: p.mipmap_level_count,
        sample_count: p.sample_count,
        array_length: p.array_length,
        usage: p.usage,
        storage_mode: p.storage_mode,
        is_transient: p.is_transient,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_texture_is_transient(storage_mode: u32) -> bool {
    resources::texture_is_transient(storage_mode)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlSamplerPlan {
    pub r_address_mode: u32,
    pub s_address_mode: u32,
    pub t_address_mode: u32,
    pub min_filter: u32,
    pub mag_filter: u32,
    pub mip_filter: u32,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub max_anisotropy: u32,
    pub normalized_coordinates: bool,
    pub compare_function: u32,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_plan_sampler(
    filter: u32,
    mipmap: u32,
    x_tile_mode: u32,
    y_tile_mode: u32,
    clamp_to_border_support: bool,
) -> GraphiteMtlSamplerPlan {
    let f = FilterMode::from_u32(filter).unwrap_or(FilterMode::Nearest);
    let m = MipmapMode::from_u32(mipmap).unwrap_or(MipmapMode::None);
    let xt = TileMode::from_u32(x_tile_mode).unwrap_or(TileMode::Clamp);
    let yt = TileMode::from_u32(y_tile_mode).unwrap_or(TileMode::Clamp);
    let p = resources::plan_graphite_sampler(f, m, xt, yt, clamp_to_border_support);
    GraphiteMtlSamplerPlan {
        r_address_mode: p.r_address_mode as u32,
        s_address_mode: p.s_address_mode as u32,
        t_address_mode: p.t_address_mode as u32,
        min_filter: p.min_filter as u32,
        mag_filter: p.mag_filter as u32,
        mip_filter: p.mip_filter as u32,
        lod_min_clamp: p.lod_min_clamp,
        lod_max_clamp: p.lod_max_clamp,
        max_anisotropy: p.max_anisotropy,
        normalized_coordinates: p.normalized_coordinates,
        compare_function: p.compare_function as u32,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_sampler_debug_label(
    x_tile_mode: u32,
    y_tile_mode: u32,
    filter: u32,
    mipmap: u32,
    out_buf: *mut c_char,
    buf_cap: usize,
) -> usize {
    let xt = TileMode::from_u32(x_tile_mode).unwrap_or(TileMode::Clamp);
    let yt = TileMode::from_u32(y_tile_mode).unwrap_or(TileMode::Clamp);
    let f = FilterMode::from_u32(filter).unwrap_or(FilterMode::Nearest);
    let m = MipmapMode::from_u32(mipmap).unwrap_or(MipmapMode::None);
    let label = resources::format_sampler_debug_label(xt, yt, f, m);
    write_cstr_to_buf(&label, out_buf, buf_cap)
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlStencilFaceSpec {
    pub stencil_fail_op: u8,
    pub depth_fail_op: u8,
    pub depth_stencil_pass_op: u8,
    pub compare_op: u8,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlDepthStencilSpec {
    pub depth_compare_op: u8,
    pub depth_write_enabled: bool,
    pub front_face: GraphiteMtlStencilFaceSpec,
    pub back_face: GraphiteMtlStencilFaceSpec,
    pub stencil_ref: u32,
    pub stencil_read_mask: u32,
    pub stencil_write_mask: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlStencilFacePlan {
    pub compare_function: u32,
    pub read_mask: u32,
    pub write_mask: u32,
    pub depth_stencil_pass_op: u32,
    pub depth_failure_op: u32,
    pub stencil_failure_op: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlDepthStencilPlan {
    pub depth_enabled: bool,
    pub depth_compare_function: u32,
    pub depth_write_enabled: bool,
    pub stencil_enabled: bool,
    pub front: GraphiteMtlStencilFacePlan,
    pub back: GraphiteMtlStencilFacePlan,
}

fn convert_face_spec(f: GraphiteMtlStencilFaceSpec) -> StencilFaceSpec {
    StencilFaceSpec {
        stencil_fail_op: StencilOp::from_u8(f.stencil_fail_op).unwrap_or(StencilOp::Keep),
        depth_fail_op: StencilOp::from_u8(f.depth_fail_op).unwrap_or(StencilOp::Keep),
        depth_stencil_pass_op: StencilOp::from_u8(f.depth_stencil_pass_op)
            .unwrap_or(StencilOp::Keep),
        compare_op: CompareOp::from_u8(f.compare_op).unwrap_or(CompareOp::Always),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_plan_depth_stencil(
    spec: *const GraphiteMtlDepthStencilSpec,
) -> GraphiteMtlDepthStencilPlan {
    if spec.is_null() {
        return GraphiteMtlDepthStencilPlan::default();
    }
    let s = *spec;
    let rust_spec = DepthStencilSpec {
        depth_compare_op: CompareOp::from_u8(s.depth_compare_op).unwrap_or(CompareOp::Always),
        depth_write_enabled: s.depth_write_enabled,
        front_face: convert_face_spec(s.front_face),
        back_face: convert_face_spec(s.back_face),
        stencil_ref: s.stencil_ref,
        stencil_read_mask: s.stencil_read_mask,
        stencil_write_mask: s.stencil_write_mask,
    };
    let p = resources::plan_depth_stencil_descriptor(&rust_spec);
    GraphiteMtlDepthStencilPlan {
        depth_enabled: p.depth_enabled,
        depth_compare_function: p.depth_compare_function as u32,
        depth_write_enabled: p.depth_write_enabled,
        stencil_enabled: p.stencil_enabled,
        front: GraphiteMtlStencilFacePlan {
            compare_function: p.front.compare_function as u32,
            read_mask: p.front.read_mask,
            write_mask: p.front.write_mask,
            depth_stencil_pass_op: p.front.depth_stencil_pass_op as u32,
            depth_failure_op: p.front.depth_failure_op as u32,
            stencil_failure_op: p.front.stencil_failure_op as u32,
        },
        back: GraphiteMtlStencilFacePlan {
            compare_function: p.back.compare_function as u32,
            read_mask: p.back.read_mask,
            write_mask: p.back.write_mask,
            depth_stencil_pass_op: p.back.depth_stencil_pass_op as u32,
            depth_failure_op: p.back.depth_failure_op as u32,
            stencil_failure_op: p.back.stencil_failure_op as u32,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_depth_stencil_label(
    label: *const c_char,
    depth_compare_op: u8,
    depth_write: bool,
    out_buf: *mut c_char,
    buf_cap: usize,
) -> usize {
    let label_str = if label.is_null() {
        ""
    } else {
        CStr::from_ptr(label).to_str().unwrap_or("")
    };
    let op = CompareOp::from_u8(depth_compare_op).unwrap_or(CompareOp::Always);
    let formatted = resources::format_depth_stencil_label(label_str, op, depth_write);
    write_cstr_to_buf(&formatted, out_buf, buf_cap)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_check_min_os_version(
    is_ios_build: bool,
    major_version: i32,
) -> bool {
    resources::check_min_os_version(is_ios_build, major_version)
}

// ============================================================================
// 4. Pipelines (`MtlGraphicsPipeline.mm`, `MtlComputePipeline.mm`, `MtlGraphiteUtils.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlVertexAttrPlan {
    pub attribute_index: u32,
    pub format_id: u32,
    pub offset: usize,
    pub buffer_index: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlVertexLayoutPlan {
    pub enabled: bool,
    pub buffer_index: u32,
    pub step_function: u32,
    pub step_rate: u32,
    pub stride: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlGraphicsAttachmentPlan {
    pub color_pixel_format: u32,
    pub blending_enabled: bool,
    pub source_rgb_blend_factor: u32,
    pub destination_rgb_blend_factor: u32,
    pub rgb_blend_operation: u32,
    pub source_alpha_blend_factor: u32,
    pub destination_alpha_blend_factor: u32,
    pub alpha_blend_operation: u32,
    pub write_mask: u32,
    pub raster_sample_count: u32,
    pub depth_attachment_pixel_format: u32,
    pub stencil_attachment_pixel_format: u32,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_language_version() -> u32 {
    pipelines::graphite_mtl_language_version()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_load_msaa_shader_source() -> *const c_char {
    pipelines::LOAD_MSAA_SHADER_MSL_BYTES.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_vertex_entry_point() -> *const c_char {
    pipelines::VERTEX_ENTRY_POINT_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_fragment_entry_point() -> *const c_char {
    pipelines::FRAGMENT_ENTRY_POINT_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_compute_entry_point() -> *const c_char {
    pipelines::COMPUTE_ENTRY_POINT_CSTR.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_mtl_plan_vertex_descriptor(
    append_step_func: u32,
    static_types: *const u8,
    static_count: usize,
    append_types: *const u8,
    append_count: usize,
    out_attrs: *mut GraphiteMtlVertexAttrPlan,
    out_attrs_cap: usize,
    out_static_layout: *mut GraphiteMtlVertexLayoutPlan,
    out_append_layout: *mut GraphiteMtlVertexLayoutPlan,
) -> usize {
    let step_fn = match append_step_func {
        1 => MtlVertexStepFunction::PerVertex,
        2 => MtlVertexStepFunction::PerInstance,
        _ => MtlVertexStepFunction::Constant,
    };

    let mut static_vec = Vec::with_capacity(static_count);
    if !static_types.is_null() && static_count > 0 {
        for &raw in slice::from_raw_parts(static_types, static_count) {
            if let Some(va) = VertexAttribType::from_u8(raw) {
                static_vec.push(va);
            }
        }
    }

    let mut append_vec = Vec::with_capacity(append_count);
    if !append_types.is_null() && append_count > 0 {
        for &raw in slice::from_raw_parts(append_types, append_count) {
            if let Some(va) = VertexAttribType::from_u8(raw) {
                append_vec.push(va);
            }
        }
    }

    let plan = pipelines::plan_vertex_descriptor(step_fn, &static_vec, &append_vec);
    if !out_static_layout.is_null() {
        *out_static_layout = GraphiteMtlVertexLayoutPlan {
            enabled: plan.static_layout.enabled,
            buffer_index: plan.static_layout.buffer_index,
            step_function: plan.static_layout.step_function as u32,
            step_rate: plan.static_layout.step_rate,
            stride: plan.static_layout.stride,
        };
    }
    if !out_append_layout.is_null() {
        *out_append_layout = GraphiteMtlVertexLayoutPlan {
            enabled: plan.append_layout.enabled,
            buffer_index: plan.append_layout.buffer_index,
            step_function: plan.append_layout.step_function as u32,
            step_rate: plan.append_layout.step_rate,
            stride: plan.append_layout.stride,
        };
    }
    if !out_attrs.is_null() && out_attrs_cap > 0 {
        let copy_len = plan.attributes.len().min(out_attrs_cap);
        let dst = slice::from_raw_parts_mut(out_attrs, copy_len);
        for (dst_slot, src_attr) in dst.iter_mut().zip(plan.attributes.iter()) {
            *dst_slot = GraphiteMtlVertexAttrPlan {
                attribute_index: src_attr.attribute_index,
                format_id: src_attr.format as u32,
                offset: src_attr.offset,
                buffer_index: src_attr.buffer_index,
            };
        }
    }
    plan.attributes.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_plan_graphics_attachments(
    color_format: u8,
    ds_format: u8,
    color_sample_count: u8,
    blend_eq: u8,
    src_coeff: u8,
    dst_coeff: u8,
    writes_color: bool,
) -> GraphiteMtlGraphicsAttachmentPlan {
    let cf = TextureFormat::from_u8(color_format).unwrap_or(TextureFormat::Unsupported);
    let df = TextureFormat::from_u8(ds_format).unwrap_or(TextureFormat::Unsupported);
    let sc = SampleCount::from_u8(color_sample_count).unwrap_or(SampleCount::K1);
    let eq = BlendEquation::from_u8(blend_eq).unwrap_or(BlendEquation::Add);
    let src = BlendCoeff::from_u8(src_coeff).unwrap_or(BlendCoeff::One);
    let dst = BlendCoeff::from_u8(dst_coeff).unwrap_or(BlendCoeff::Zero);
    let p = pipelines::plan_graphics_pipeline_attachments(cf, df, sc, eq, src, dst, writes_color);
    GraphiteMtlGraphicsAttachmentPlan {
        color_pixel_format: p.color_pixel_format,
        blending_enabled: p.blending_enabled,
        source_rgb_blend_factor: p.source_rgb_blend_factor as u32,
        destination_rgb_blend_factor: p.destination_rgb_blend_factor as u32,
        rgb_blend_operation: p.rgb_blend_operation as u32,
        source_alpha_blend_factor: p.source_alpha_blend_factor as u32,
        destination_alpha_blend_factor: p.destination_alpha_blend_factor as u32,
        alpha_blend_operation: p.alpha_blend_operation as u32,
        write_mask: p.write_mask,
        raster_sample_count: p.raster_sample_count,
        depth_attachment_pixel_format: p.depth_attachment_pixel_format,
        stencil_attachment_pixel_format: p.stencil_attachment_pixel_format,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_align_threadgroup_memory(size: usize) -> usize {
    pipelines::align_threadgroup_memory_length(size)
}

// ============================================================================
// 5. CommandBuffer & QueueManager (`MtlCommandBuffer.mm`, `MtlQueueManager.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlRenderPassPlan {
    pub has_color: bool,
    pub color_load_action: u32,
    pub color_store_action: u32,
    pub has_resolve: bool,
    pub load_msaa_from_resolve: bool,
    pub has_depth: bool,
    pub depth_load_action: u32,
    pub depth_store_action: u32,
    pub has_stencil: bool,
    pub stencil_load_action: u32,
    pub stencil_store_action: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct GraphiteMtlUniformBindPlan {
    pub bind_combined_buffer: bool,
    pub storage_action: u32,
    pub bind_storage_vertex: bool,
    pub bind_storage_fragment: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_plan_render_pass(
    has_color_texture: bool,
    color_load_op: u8,
    color_store_op: u8,
    has_resolve_texture: bool,
    resolve_load_op: u8,
    has_ds_texture: bool,
    ds_format: u8,
    ds_load_op: u8,
    ds_store_op: u8,
) -> GraphiteMtlRenderPassPlan {
    let cl = LoadOp::from_u8(color_load_op).unwrap_or(LoadOp::Load);
    let cs = StoreOp::from_u8(color_store_op).unwrap_or(StoreOp::Store);
    let rl = LoadOp::from_u8(resolve_load_op).unwrap_or(LoadOp::Discard);
    let df = TextureFormat::from_u8(ds_format).unwrap_or(TextureFormat::Unsupported);
    let dl = LoadOp::from_u8(ds_load_op).unwrap_or(LoadOp::Discard);
    let ds = StoreOp::from_u8(ds_store_op).unwrap_or(StoreOp::Discard);
    let p = command_buffer::plan_render_pass_attachments(
        has_color_texture,
        cl,
        cs,
        has_resolve_texture,
        rl,
        has_ds_texture,
        df,
        dl,
        ds,
    );
    GraphiteMtlRenderPassPlan {
        has_color: p.has_color,
        color_load_action: p.color_load_action as u32,
        color_store_action: p.color_store_action as u32,
        has_resolve: p.has_resolve,
        load_msaa_from_resolve: p.load_msaa_from_resolve,
        has_depth: p.has_depth,
        depth_load_action: p.depth_load_action as u32,
        depth_store_action: p.depth_store_action as u32,
        has_stencil: p.has_stencil,
        stencil_load_action: p.stencil_load_action as u32,
        stencil_store_action: p.stencil_store_action as u32,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_primitive_type(primitive_type: u8) -> u32 {
    let p = PrimitiveType::from_u8(primitive_type).unwrap_or(PrimitiveType::Triangles);
    command_buffer::primitive_type_to_mtl(p) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_uniform_slot_index(slot: u8) -> u32 {
    let s = UniformSlot::from_u8(slot).unwrap_or(UniformSlot::CombinedUniforms);
    command_buffer::uniform_slot_to_buffer_index(s)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_indexed_draw_offset(
    base_offset: usize,
    base_index: u32,
) -> usize {
    command_buffer::indexed_draw_byte_offset(base_offset, base_index)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_check_max_blit_width(width_in_pixels: i32) -> bool {
    command_buffer::check_max_blit_width(width_in_pixels)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_needs_sync_buffer_to_cpu(
    is_mac_build: bool,
    storage_mode: u32,
) -> bool {
    command_buffer::needs_sync_buffer_to_cpu(is_mac_build, storage_mode)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_plan_uniform_binds(
    has_combined_buffer: bool,
    pipeline_uses_storage_buffer: bool,
    pipeline_vs_uses_storage: bool,
    pipeline_fs_uses_storage: bool,
    has_storage_buffer: bool,
    has_storage_fallback_texture: bool,
) -> GraphiteMtlUniformBindPlan {
    let p = command_buffer::plan_uniform_buffer_bindings(
        has_combined_buffer,
        pipeline_uses_storage_buffer,
        pipeline_vs_uses_storage,
        pipeline_fs_uses_storage,
        has_storage_buffer,
        has_storage_fallback_texture,
    );
    GraphiteMtlUniformBindPlan {
        bind_combined_buffer: p.bind_combined_buffer,
        storage_action: p.storage_action as u32,
        bind_storage_vertex: p.bind_storage_vertex,
        bind_storage_fragment: p.bind_storage_fragment,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_cmdbuf_is_finished(status: u32) -> bool {
    let s = MtlCommandBufferStatus::from_u32(status).unwrap_or(MtlCommandBufferStatus::NotEnqueued);
    command_buffer::command_buffer_is_finished(s)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_cmdbuf_needs_wait(status: u32) -> bool {
    let s = MtlCommandBufferStatus::from_u32(status).unwrap_or(MtlCommandBufferStatus::NotEnqueued);
    command_buffer::command_buffer_needs_wait(s)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_mtl_cmdbuf_commit_ok(status: u32) -> bool {
    let s = MtlCommandBufferStatus::from_u32(status).unwrap_or(MtlCommandBufferStatus::Error);
    command_buffer::command_buffer_commit_ok(s)
}
