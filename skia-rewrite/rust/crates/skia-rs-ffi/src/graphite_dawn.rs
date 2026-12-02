//! C++/Rust FFI exports for Phase 4B Module P4.27 (`skia-rs-graphite-dawn`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_graphite_dawn`.

use core::ptr;
use core::slice;

use skia_rs_graphite_core::texture_format::{TextureFormat, TEXTURE_FORMAT_COUNT};
use skia_rs_graphite_dawn::caps::{
    self, DawnCapsInitOutput, DawnDeviceCapsInput, DawnFormatSupportEntry, DawnShaderCapsOutput,
    DawnTextureUsageResult, ExtractedDawnGraphicsDescs, TextureResourceKeyWords,
};
use skia_rs_graphite_dawn::command_queue::{
    self, DawnEmulateLoadMsaaPlan, DawnErrorScopePopState, DawnIRect, DawnPassTimestampsPlan,
    DawnRenderPassInput, DawnRenderPassPlan, DawnStatsQueryEndPlan, DawnStatsQueryStartPlan,
    DawnSyncUniformBuffersPlan, DawnTexSamplerBindEntry,
};
use skia_rs_graphite_dawn::formats::{self, ShaderCompilationMessage};
use skia_rs_graphite_dawn::pipelines::{
    self, DawnComputeBglEntryPlan, DawnGraphicsPipelineInput, DawnGraphicsPipelinePlan,
    DawnVertexAttributePlan,
};
use skia_rs_graphite_dawn::resources::{
    self, DawnBlitEncodePlan, DawnBufferCreatePlan, DawnNullBufferPlan, DawnNullTexturePlan,
    DawnSamplerCreatePlan, DawnSingleTextureSamplerBglPlan, DawnTextureCreatePlan,
    DawnTextureViewsPlan, DawnUniformBglPlan, IntrinsicConstantsTracker, IntrinsicLookupResult,
};
use skia_rs_graphite_dawn::texture_info::{self, DawnTextureInfoData};
use skia_rs_graphite_dawn::ycbcr::{self, ImmutableSamplerInfoData, YcbcrVkDescriptor};

// ============================================================================
// Helper
// ============================================================================

unsafe fn write_str_to_c(s: &str, out_buf: *mut u8, out_cap: usize) -> usize {
    let bytes = s.as_bytes();
    if !out_buf.is_null() && out_cap > 0 {
        let n = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, n);
    }
    bytes.len()
}

// ============================================================================
// 1. Formats, YCbCr & Shader Compilation (`DawnGraphiteUtils.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_format_to_texture_format(wgpu_format: u32) -> u8 {
    formats::dawn_format_to_texture_format(wgpu_format) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_texture_format_to_dawn_format(format: u8) -> u32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    formats::texture_format_to_dawn_format(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_texture_format_support(
    feature_bits: u32,
    wgpu_format: u32,
) -> u32 {
    formats::dawn_texture_format_support(feature_bits, wgpu_format)
}

#[repr(C)]
pub struct FfiShaderCompilationMessage {
    pub msg_type: u32,
    pub line_num: u64,
    pub line_pos: u64,
    pub message_ptr: *const u8,
    pub message_len: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_check_shader_compilation(
    messages: *const FfiShaderCompilationMessage,
    count: usize,
    out_err_buf: *mut u8,
    out_err_cap: usize,
    out_err_len: *mut usize,
) -> u8 {
    let slice_in = if messages.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(messages, count)
    };
    let mut parsed = Vec::with_capacity(slice_in.len());
    for m in slice_in {
        let msg_str = if m.message_ptr.is_null() || m.message_len == 0 {
            ""
        } else {
            let bytes = slice::from_raw_parts(m.message_ptr, m.message_len);
            core::str::from_utf8(bytes).unwrap_or("")
        };
        parsed.push(ShaderCompilationMessage {
            msg_type: m.msg_type,
            line_num: m.line_num,
            line_pos: m.line_pos,
            message: msg_str,
        });
    }
    match formats::check_shader_compilation_messages(&parsed) {
        Ok(()) => {
            if !out_err_len.is_null() {
                *out_err_len = 0;
            }
            1
        }
        Err(err) => {
            let written = write_str_to_c(&err, out_err_buf, out_err_cap);
            if !out_err_len.is_null() {
                *out_err_len = written;
            }
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_are_equivalent(
    a: *const YcbcrVkDescriptor,
    b: *const YcbcrVkDescriptor,
) -> u8 {
    if a.is_null() || b.is_null() {
        return 0;
    }
    ycbcr::descriptors_are_equivalent(&*a, &*b) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_is_valid(
    desc: *const YcbcrVkDescriptor,
) -> u8 {
    if desc.is_null() {
        return 0;
    }
    ycbcr::descriptor_is_valid(&*desc) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_uses_external_format(
    desc: *const YcbcrVkDescriptor,
) -> u8 {
    if desc.is_null() {
        return 0;
    }
    ycbcr::descriptor_uses_external_format(&*desc) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_to_immutable_sampler_info(
    desc: *const YcbcrVkDescriptor,
    out: *mut ImmutableSamplerInfoData,
) {
    if desc.is_null() || out.is_null() {
        return;
    }
    *out = ycbcr::descriptor_to_immutable_sampler_info(&*desc);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_ycbcr_from_immutable_sampler_info(
    info: ImmutableSamplerInfoData,
    out: *mut YcbcrVkDescriptor,
) {
    if out.is_null() {
        return;
    }
    *out = ycbcr::descriptor_from_immutable_sampler_info(info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_format_immutable_sampler_info(
    info: ImmutableSamplerInfoData,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    let s = ycbcr::format_immutable_sampler_info(info);
    write_str_to_c(&s, out_buf, out_cap)
}

// ============================================================================
// 2. TextureInfo & BackendTexture (`DawnTextureInfo.cpp`, `DawnBackendTexture.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_info_from_props(
    sample_count_raw: u32,
    mip_level_count: u32,
    format: u32,
    usage: u64,
    out: *mut DawnTextureInfoData,
) {
    if out.is_null() {
        return;
    }
    *out = texture_info::info_from_wgpu_texture_props(
        sample_count_raw,
        mip_level_count,
        format,
        usage,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_info_view_format(
    info: *const DawnTextureInfoData,
) -> u8 {
    if info.is_null() {
        return TextureFormat::Unsupported as u8;
    }
    texture_info::view_texture_format(&*info) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_info_to_backend_string(
    info: *const DawnTextureInfoData,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if info.is_null() {
        return 0;
    }
    let s = texture_info::to_backend_string(&*info);
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_texture_info_is_compatible(
    lhs: *const DawnTextureInfoData,
    rhs: *const DawnTextureInfoData,
    require_exact: u8,
) -> u8 {
    if lhs.is_null() || rhs.is_null() {
        return 0;
    }
    texture_info::is_compatible(&*lhs, &*rhs, require_exact != 0) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_strip_copy_usage(usage: u64) -> u64 {
    texture_info::strip_copy_usage(usage)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_is_valid_plane_aspect(aspect: u32) -> u8 {
    texture_info::is_valid_plane_aspect(aspect) as u8
}

// ============================================================================
// 3. Caps (`DawnCaps.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_init(
    input: *const DawnDeviceCapsInput,
    out: *mut DawnCapsInitOutput,
) {
    if input.is_null() || out.is_null() {
        return;
    }
    *out = caps::compute_caps_init(&*input);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_shader_caps_init(
    input: *const DawnDeviceCapsInput,
    out: *mut DawnShaderCapsOutput,
) {
    if input.is_null() || out.is_null() {
        return;
    }
    *out = caps::compute_shader_caps(&*input);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_init_format_table(
    feature_bits: u32,
    msaa_rtss: u8,
    out_entries: *mut DawnFormatSupportEntry,
    out_count: usize,
) {
    if out_entries.is_null() || out_count < TEXTURE_FORMAT_COUNT {
        return;
    }
    let table = caps::compute_format_table(feature_bits, msaa_rtss != 0);
    ptr::copy_nonoverlapping(table.as_ptr(), out_entries, TEXTURE_FORMAT_COUNT);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_get_texture_usage(
    info: *const DawnTextureInfoData,
    view_tf: u8,
    msaa_rtss: u8,
    out: *mut DawnTextureUsageResult,
) {
    if info.is_null() || out.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(view_tf).unwrap_or(TextureFormat::Unsupported);
    *out = caps::get_texture_usage(&*info, tf, msaa_rtss != 0);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_get_default_texture_info(
    usage: u8,
    format: u8,
    sample_count: u8,
    mipmapped: u8,
    discardable: u8,
    supported_transient_usage: u64,
    emulate_load_store_resolve: u8,
    out: *mut DawnTextureInfoData,
) {
    if out.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    *out = caps::get_default_texture_info(
        usage,
        tf,
        sample_count,
        mipmapped,
        discardable != 0,
        supported_transient_usage,
        emulate_load_store_resolve != 0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_get_depth_attachment_dims(
    dawn_format: u32,
    dawn_aspect: u32,
    color_w: i32,
    color_h: i32,
    out_w: *mut i32,
    out_h: *mut i32,
) {
    let (w, h) = caps::get_depth_attachment_dimensions(dawn_format, dawn_aspect, color_w, color_h);
    if !out_w.is_null() {
        *out_w = w;
    }
    if !out_h.is_null() {
        *out_h = h;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_caps_get_rp_desc_key(
    color_format: u8,
    color_sample_count: u8,
    ds_format: u8,
    ds_sample_count: u8,
    resolve_format: u8,
    resolve_load_op: u8,
    load_op_affects_msaa: u8,
    additional_flag: u8,
) -> u32 {
    caps::get_render_pass_desc_key_for_pipeline(
        color_format,
        color_sample_count,
        ds_format,
        ds_sample_count,
        resolve_format,
        resolve_load_op,
        load_op_affects_msaa != 0,
        additional_flag != 0,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_make_graphics_pipeline_key(
    render_step_id: u32,
    paint_params_id: u32,
    color_format: u8,
    color_sample_count: u8,
    ds_format: u8,
    ds_sample_count: u8,
    resolve_format: u8,
    resolve_load_op: u8,
    load_op_affects_msaa: u8,
    write_swizzle_key: u16,
    out_words: *mut u32,
) {
    if out_words.is_null() {
        return;
    }
    let words = caps::make_graphics_pipeline_key_words(
        render_step_id,
        paint_params_id,
        color_format,
        color_sample_count,
        ds_format,
        ds_sample_count,
        resolve_format,
        resolve_load_op,
        load_op_affects_msaa != 0,
        write_swizzle_key,
    );
    ptr::copy_nonoverlapping(words.as_ptr(), out_words, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_extract_graphics_descs(
    raw_key_data: *const u32,
    avoid_msaa: u8,
    avoid_depth_mode: u8,
    dst_read_strategy: u8,
    out: *mut ExtractedDawnGraphicsDescs,
) {
    if raw_key_data.is_null() || out.is_null() {
        return;
    }
    let words = [
        *raw_key_data.add(0),
        *raw_key_data.add(1),
        *raw_key_data.add(2),
        *raw_key_data.add(3),
    ];
    *out = caps::extract_graphics_descs(
        words,
        avoid_msaa != 0,
        avoid_depth_mode != 0,
        dst_read_strategy,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_caps_build_texture_key(
    width: i32,
    height: i32,
    info: *const DawnTextureInfoData,
    out: *mut TextureResourceKeyWords,
) {
    if info.is_null() || out.is_null() {
        return;
    }
    *out = caps::build_key_for_texture(width, height, &*info);
}

// ============================================================================
// 4. Resources: Buffer, Texture, Sampler, SharedContext, ResourceProvider
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_buffer_create(
    size: usize,
    buffer_type: i32,
    access_pattern: u8,
    draw_buffer_can_be_mapped: u8,
    out: *mut DawnBufferCreatePlan,
) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_buffer_create(
        size,
        buffer_type,
        access_pattern,
        draw_buffer_can_be_mapped != 0,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_is_buffer_map_succeeded(status: u32) -> u8 {
    resources::is_buffer_map_succeeded(status) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_buffer_map_error_name(
    status: u32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    match resources::buffer_map_error_status_name(status) {
        Some(name) => write_str_to_c(name, out_buf, out_cap),
        None => 0,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_is_buffer_unmappable(map_state: u32) -> u8 {
    resources::is_buffer_unmappable(map_state) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_buffer_async_map_mode(usage: u64) -> u64 {
    resources::buffer_async_map_mode(usage)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_texture_create(
    width: i32,
    height: i32,
    max_texture_size: i32,
    info: *const DawnTextureInfoData,
    is_texturable: u8,
    is_readable: u8,
    is_renderable: u8,
    is_storage: u8,
    out: *mut DawnTextureCreatePlan,
) {
    if info.is_null() || out.is_null() {
        return;
    }
    *out = resources::plan_texture_create(
        width,
        height,
        max_texture_size,
        &*info,
        is_texturable != 0,
        is_readable != 0,
        is_renderable != 0,
        is_storage != 0,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_has_transient_usage(usage: u64) -> u8 {
    resources::has_transient_usage(usage) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_texture_views(
    info: *const DawnTextureInfoData,
    out: *mut DawnTextureViewsPlan,
) {
    if info.is_null() || out.is_null() {
        return;
    }
    *out = resources::plan_texture_views(&*info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_format_texture_view_labels(
    label_ptr: *const u8,
    label_len: usize,
    same_view: u8,
    out_sample_buf: *mut u8,
    out_sample_cap: usize,
    out_sample_len: *mut usize,
    out_render_buf: *mut u8,
    out_render_cap: usize,
    out_render_len: *mut usize,
) {
    let label = if label_ptr.is_null() || label_len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(label_ptr, label_len)).unwrap_or("")
    };
    let (sample_lbl, render_lbl) = resources::format_texture_view_labels(label, same_view != 0);
    let s_len = write_str_to_c(&sample_lbl, out_sample_buf, out_sample_cap);
    let r_len = write_str_to_c(&render_lbl, out_render_buf, out_render_cap);
    if !out_sample_len.is_null() {
        *out_sample_len = s_len;
    }
    if !out_render_len.is_null() {
        *out_render_len = r_len;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_derive_discardable_msaa_load_info(
    msaa_info: *const DawnTextureInfoData,
    out: *mut DawnTextureInfoData,
) {
    if msaa_info.is_null() || out.is_null() {
        return;
    }
    *out = resources::derive_discardable_msaa_load_texture_info(&*msaa_info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_sampler_create(
    tile_x: u32,
    tile_y: u32,
    filter: u32,
    mipmap: u32,
    is_immutable: u8,
    immutable_info: ImmutableSamplerInfoData,
    set_backend_labels: u8,
    out_plan: *mut DawnSamplerCreatePlan,
    out_label_buf: *mut u8,
    out_label_cap: usize,
) -> usize {
    let (plan, label) = resources::plan_sampler_create(
        tile_x,
        tile_y,
        filter,
        mipmap,
        is_immutable != 0,
        immutable_info,
        set_backend_labels != 0,
    );
    if !out_plan.is_null() {
        *out_plan = plan;
    }
    write_str_to_c(&label, out_label_buf, out_label_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_noop_fragment_wgsl(
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    write_str_to_c(resources::NOOP_FRAGMENT_WGSL, out_buf, out_cap)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_uniform_bgls(
    storage_buffer_support: u8,
    out: *mut DawnUniformBglPlan,
) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_uniform_buffers_bind_group_layouts(storage_buffer_support != 0);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_single_tex_sampler_bgl(
    out: *mut DawnSingleTextureSamplerBglPlan,
) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_single_texture_sampler_bind_group_layout();
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_align_buffer_binding_size(size: u32) -> u32 {
    resources::align_buffer_binding_size(size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_null_buffer(out: *mut DawnNullBufferPlan) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_null_buffer();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_null_texture(out: *mut DawnNullTexturePlan) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_null_texture();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_generate_blit_wgsl(
    src_sample_count: u8,
    out_wgsl_buf: *mut u8,
    out_wgsl_cap: usize,
    out_wgsl_len: *mut usize,
    out_entry_buf: *mut u8,
    out_entry_cap: usize,
    out_entry_len: *mut usize,
) {
    let (wgsl, fs_entry) = resources::generate_blit_with_draw_wgsl(src_sample_count);
    let w_len = write_str_to_c(&wgsl, out_wgsl_buf, out_wgsl_cap);
    let e_len = write_str_to_c(fs_entry, out_entry_buf, out_entry_cap);
    if !out_wgsl_len.is_null() {
        *out_wgsl_len = w_len;
    }
    if !out_entry_len.is_null() {
        *out_entry_len = e_len;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_blit_encode(
    src_is_msaa: u8,
    src_offset_x: i32,
    src_offset_y: i32,
    dst_left: i32,
    dst_top: i32,
    dst_right: i32,
    dst_bottom: i32,
    out: *mut DawnBlitEncodePlan,
) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_blit_encode(
        src_is_msaa != 0,
        src_offset_x,
        src_offset_y,
        dst_left,
        dst_top,
        dst_right,
        dst_bottom,
    );
}

// ============================================================================
// 4b. IntrinsicConstantsTracker opaque FFI handle
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_new() -> *mut IntrinsicConstantsTracker {
    Box::into_raw(Box::new(IntrinsicConstantsTracker::new()))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_destroy(
    tracker: *mut IntrinsicConstantsTracker,
) {
    if !tracker.is_null() {
        drop(Box::from_raw(tracker));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_lookup_or_prepare(
    tracker: *mut IntrinsicConstantsTracker,
    data_ptr: *const u8,
    data_len: usize,
    uniform_alignment: usize,
    now_ns: u64,
    out: *mut IntrinsicLookupResult,
) {
    if tracker.is_null() || out.is_null() {
        return;
    }
    let data = if data_ptr.is_null() || data_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data_ptr, data_len)
    };
    *out = (*tracker).lookup_or_prepare(data, uniform_alignment, now_ns);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_commit_new(
    tracker: *mut IntrinsicConstantsTracker,
    data_ptr: *const u8,
    data_len: usize,
    now_ns: u64,
) -> u64 {
    if tracker.is_null() {
        return 0;
    }
    let data = if data_ptr.is_null() || data_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(data_ptr, data_len)
    };
    (*tracker).commit_new_buffer(data, now_ns)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_purge(
    tracker: *mut IntrinsicConstantsTracker,
    purge_time_ns: u64,
    has_quit_time: u8,
    quit_time_ns: u64,
    now_ns: u64,
    out_ids: *mut u64,
    out_cap: usize,
) -> usize {
    if tracker.is_null() {
        return 0;
    }
    let purged =
        (*tracker).purge_not_used_since(purge_time_ns, has_quit_time != 0, quit_time_ns, now_ns);
    if !out_ids.is_null() && out_cap > 0 {
        let n = purged.len().min(out_cap);
        ptr::copy_nonoverlapping(purged.as_ptr(), out_ids, n);
    }
    purged.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_release_pending(
    tracker: *mut IntrinsicConstantsTracker,
    out_ids: *mut u64,
    out_cap: usize,
) -> usize {
    if tracker.is_null() {
        return 0;
    }
    let released = (*tracker).release_pending();
    if !out_ids.is_null() && out_cap > 0 {
        let n = released.len().min(out_cap);
        ptr::copy_nonoverlapping(released.as_ptr(), out_ids, n);
    }
    released.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_intrinsic_tracker_clear_all(
    tracker: *mut IntrinsicConstantsTracker,
    out_ids: *mut u64,
    out_cap: usize,
) -> usize {
    if tracker.is_null() {
        return 0;
    }
    let all = (*tracker).clear_all();
    if !out_ids.is_null() && out_cap > 0 {
        let n = all.len().min(out_cap);
        ptr::copy_nonoverlapping(all.as_ptr(), out_ids, n);
    }
    all.len()
}

// ============================================================================
// 5. Pipelines (`DawnGraphicsPipeline.cpp`, `DawnComputePipeline.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_build_vertex_attributes(
    cpu_types: *const u8,
    align4_sizes: *const u32,
    count: usize,
    shader_location_offset: u32,
    out_attrs: *mut DawnVertexAttributePlan,
    out_cap: usize,
) -> u64 {
    if cpu_types.is_null() || align4_sizes.is_null() || count == 0 {
        return 0;
    }
    let types_slice = slice::from_raw_parts(cpu_types, count);
    let sizes_slice = slice::from_raw_parts(align4_sizes, count);
    let mut vec = Vec::new();
    let stride =
        pipelines::build_vertex_attributes(types_slice, sizes_slice, shader_location_offset, &mut vec);
    if !out_attrs.is_null() && out_cap > 0 {
        let n = vec.len().min(out_cap);
        ptr::copy_nonoverlapping(vec.as_ptr(), out_attrs, n);
    }
    stride
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_graphics_pipeline(
    input: *const DawnGraphicsPipelineInput,
    out: *mut DawnGraphicsPipelinePlan,
) {
    if input.is_null() || out.is_null() {
        return;
    }
    *out = pipelines::plan_graphics_pipeline(&*input);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_check_async_pipeline_failed(
    has_async_info: u8,
    finished: u8,
    has_pipeline: u8,
    err_ptr: *const u8,
    err_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> u8 {
    let err_str = if err_ptr.is_null() || err_len == 0 {
        ""
    } else {
        core::str::from_utf8(slice::from_raw_parts(err_ptr, err_len)).unwrap_or("")
    };
    match pipelines::check_async_compilation_failed(
        has_async_info != 0,
        finished != 0,
        has_pipeline != 0,
        err_str,
    ) {
        Some(msg) => {
            let len = write_str_to_c(msg, out_buf, out_cap);
            if !out_len.is_null() {
                *out_len = len;
            }
            1
        }
        None => {
            if !out_len.is_null() {
                *out_len = 0;
            }
            0
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_compute_bgl(
    resource_types: *const u8,
    storage_formats: *const u32,
    count: usize,
    out_entries: *mut DawnComputeBglEntryPlan,
    out_cap: usize,
) -> usize {
    if resource_types.is_null() || count == 0 {
        return 0;
    }
    let types_slice = slice::from_raw_parts(resource_types, count);
    let fmts_slice = if storage_formats.is_null() {
        &[]
    } else {
        slice::from_raw_parts(storage_formats, count)
    };
    let entries = pipelines::plan_compute_bind_group_layout(types_slice, fmts_slice);
    if !out_entries.is_null() && out_cap > 0 {
        let n = entries.len().min(out_cap);
        ptr::copy_nonoverlapping(entries.as_ptr(), out_entries, n);
    }
    entries.len()
}

// ============================================================================
// 6. CommandBuffer, QueueManager, AsyncWait, ErrorChecker
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_decide_yield_and_check(
    has_tick: u8,
    currently_signaled: u8,
) -> u8 {
    command_queue::decide_yield_and_check(has_tick != 0, currently_signaled != 0) as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_error_scope_pop_init(
    state: *mut DawnErrorScopePopState,
) {
    if state.is_null() {
        return;
    }
    *state = DawnErrorScopePopState::new();
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_error_scope_on_popped(
    state: *mut DawnErrorScopePopState,
    wgpu_error_type: u32,
    out_scope_name_buf: *mut u8,
    out_scope_name_cap: usize,
) -> usize {
    if state.is_null() {
        return 0;
    }
    match (*state).on_scope_popped(wgpu_error_type) {
        Some(name) => write_str_to_c(name, out_scope_name_buf, out_scope_name_cap),
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_stats_query_start(
    has_stats_query: u8,
    draw_buffer_can_be_mapped: u8,
    supports_cb_timestamps: u8,
    out: *mut DawnStatsQueryStartPlan,
) {
    if out.is_null() {
        return;
    }
    *out = command_queue::plan_stats_query_start(
        has_stats_query != 0,
        draw_buffer_can_be_mapped != 0,
        supports_cb_timestamps != 0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_stats_query_end(
    supports_cb_timestamps: u8,
    wrote_first_pass: u8,
    has_xfer_buffer: u8,
    buffer_maps_are_async: u8,
    out: *mut DawnStatsQueryEndPlan,
) {
    if out.is_null() {
        return;
    }
    *out = command_queue::plan_stats_query_end(
        supports_cb_timestamps != 0,
        wrote_first_pass != 0,
        has_xfer_buffer != 0,
        buffer_maps_are_async != 0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_compute_elapsed_time(
    start_ts: u64,
    end_ts: u64,
    out_elapsed: *mut u64,
) -> u8 {
    match command_queue::compute_elapsed_time_stats(start_ts, end_ts) {
        Some(v) => {
            if !out_elapsed.is_null() {
                *out_elapsed = v;
            }
            1
        }
        None => 0,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_pass_timestamps(
    supports_cb_timestamps: u8,
    has_timestamp_query_buffer: u8,
    wrote_first_pass: u8,
    out: *mut DawnPassTimestampsPlan,
) {
    if out.is_null() {
        return;
    }
    *out = command_queue::plan_pass_timestamps(
        supports_cb_timestamps != 0,
        has_timestamp_query_buffer != 0,
        wrote_first_pass != 0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_render_pass(
    input: *const DawnRenderPassInput,
    out: *mut DawnRenderPassPlan,
) {
    if input.is_null() || out.is_null() {
        return;
    }
    *out = command_queue::plan_render_pass(&*input);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_emulate_load_msaa(
    intended_color_load_op: u32,
    resolve_load_op: u8,
    render_area_bounds: DawnIRect,
    resolve_offset_x: i32,
    resolve_offset_y: i32,
    msaa_w: i32,
    msaa_h: i32,
    resolve_w: i32,
    resolve_h: i32,
    out: *mut DawnEmulateLoadMsaaPlan,
) {
    if out.is_null() {
        return;
    }
    *out = command_queue::plan_emulate_load_msaa(
        intended_color_load_op,
        resolve_load_op,
        render_area_bounds,
        resolve_offset_x,
        resolve_offset_y,
        msaa_w,
        msaa_h,
        resolve_w,
        resolve_h,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_uniform_slot_to_index(slot: u8) -> u32 {
    command_queue::uniform_slot_to_buffer_index(slot)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_dawn_bind_pipeline_needs_dst_copy(
    dst_read_strategy: u8,
    num_frag_tex_samplers: i32,
) -> u8 {
    command_queue::bind_pipeline_needs_immediate_dst_copy(dst_read_strategy, num_frag_tex_samplers)
        as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_sync_uniform_buffers(
    use_push_constants: u8,
    use_storage_buffers: u8,
    pipeline_uses_storage: u8,
    pipeline_has_combined_uniforms: u8,
    has_bound_0: u8,
    has_bound_1: u8,
    has_bound_2: u8,
    offset_0: u32,
    offset_1: u32,
    offset_2: u32,
    has_storage_fallback_texture: u8,
    out: *mut DawnSyncUniformBuffersPlan,
) {
    if out.is_null() {
        return;
    }
    *out = command_queue::plan_sync_uniform_buffers(
        use_push_constants != 0,
        use_storage_buffers != 0,
        pipeline_uses_storage != 0,
        pipeline_has_combined_uniforms != 0,
        [has_bound_0 != 0, has_bound_1 != 0, has_bound_2 != 0],
        [offset_0, offset_1, offset_2],
        has_storage_fallback_texture != 0,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_dawn_plan_bind_textures_and_samplers(
    num_cmd_tex_samplers: i32,
    dst_read_strategy: u8,
    is_static_sampler: *const u8,
    is_static_len: usize,
    out_use_fast_path: *mut u8,
    out_entries: *mut DawnTexSamplerBindEntry,
    out_cap: usize,
) -> usize {
    let static_slice = if is_static_sampler.is_null() || is_static_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(is_static_sampler, is_static_len)
    };
    let (fast, entries) = command_queue::plan_bind_textures_and_samplers(
        num_cmd_tex_samplers,
        dst_read_strategy,
        static_slice,
    );
    if !out_use_fast_path.is_null() {
        *out_use_fast_path = fast as u8;
    }
    if !out_entries.is_null() && out_cap > 0 {
        let n = entries.len().min(out_cap);
        ptr::copy_nonoverlapping(entries.as_ptr(), out_entries, n);
    }
    entries.len()
}
