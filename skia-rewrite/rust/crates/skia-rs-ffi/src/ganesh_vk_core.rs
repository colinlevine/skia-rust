//! C++/Rust FFI exports for Phase 4A Module P4.14 (`skia-rs-ganesh-vk-core`).
//!
//! Thin `extern "C"` wrappers delegating all Ganesh Vulkan core logic to
//! `#![forbid(unsafe_code)]` crate `skia_rs_ganesh_vk_core`.

use core::ptr;
use core::slice;

use skia_rs_ganesh_core::types::TextureCompressionType;
use skia_rs_ganesh_vk_core::backend_surface::{self, MakeTexture2DResult};
use skia_rs_ganesh_vk_core::buffer::{
    self, GrAccessPattern, GrGpuBufferType, VkBufferCreatePlan,
};
use skia_rs_ganesh_vk_core::caps::{
    self, CanCopySurfaceInput, ProgramDescRenderPassPlan, SampleCountsResult,
    SupportedTransferColorType, TestingCombination, VkCapsInitInput, VkCapsResolved,
    VkColorTypeInfoSpec, K_VK_FORMATS, NUM_VK_FORMATS, TESTING_COMBINATIONS,
};
use skia_rs_ganesh_vk_core::descriptor::{self, DescriptorAllocStep, SemaphoreWrapPlan};
use skia_rs_ganesh_vk_core::image::{
    self, BuiltAttachmentsDescriptor, ImageLayoutTransitionPlan, ImageViewsPlan,
    InitImageInfoPlan, TextureImageUsagePlan,
};
use skia_rs_ganesh_vk_core::render_pass::{
    self, AttachmentDesc, AttachmentsDescriptor, FramebufferAttachmentsPlan, LoadFromResolve,
    LoadStoreOps, PlannedVkAttachmentDescription, RenderPassCreatePlan, RenderPassKeyWords,
};
use skia_rs_ganesh_vk_core::sampler::{
    self, SamplerMipmapMode, SamplerWrapMode, VkSamplerCreatePlan, YcbcrConversionKey,
};
use skia_rs_ganesh_vk_core::util::{self, VkImageSpecFields, VkSurfaceInfoFields};

// ============================================================================
// 1. Util & TypesPriv (`GrVkUtil.cpp`, `GrVkTypesPriv.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_format_is_supported(vk_format: u32) -> bool {
    util::gr_vk_format_is_supported(vk_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_shader_stage_to_sksl_kind(stage: u32) -> i8 {
    util::vk_shader_stage_to_sksl_kind(stage)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_spirv_word_count_to_byte_size(
    word_count: usize,
) -> usize {
    util::spirv_word_count_to_byte_size(word_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_image_spec_to_surface_info(
    spec: VkImageSpecFields,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> VkSurfaceInfoFields {
    util::image_spec_to_surface_info(spec, sample_count, level_count, is_protected)
}

// ============================================================================
// 2. BackendSurface (`GrVkBackendSurface.cpp`, `GrVkBackendSemaphore.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_format_to_compression_type(vk_format: u32) -> u32 {
    backend_surface::vk_format_to_compression_type(vk_format) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_ycbcr_backend_format_texture_type(
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    will_use_drm_format_modifiers: bool,
) -> u32 {
    backend_surface::ycbcr_backend_format_texture_type(
        ycbcr_is_valid,
        ycbcr_has_external_format,
        will_use_drm_format_modifiers,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_image_info_to_texture_type(
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    image_tiling: u32,
) -> u32 {
    backend_surface::image_info_to_texture_type(
        ycbcr_is_valid,
        ycbcr_has_external_format,
        image_tiling,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_apply_default_tex_rt_usage_flags(flags: u32) -> u32 {
    backend_surface::apply_default_tex_rt_usage_flags(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_apply_default_rt_usage_flags(flags: u32) -> u32 {
    backend_surface::apply_default_rt_usage_flags(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_backend_format_make_texture_2d(
    vk_format: u32,
    ycbcr_is_valid: bool,
) -> MakeTexture2DResult {
    backend_surface::backend_format_make_texture_2d(vk_format, ycbcr_is_valid)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_backend_rt_sample_count(sample_count: u32) -> u32 {
    backend_surface::backend_rt_sample_count(sample_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_image_tiling_uses_drm_modifier(
    image_tiling: u32,
) -> bool {
    backend_surface::image_tiling_uses_drm_modifier(image_tiling)
}

// ============================================================================
// 3. Caps (`GrVkCaps.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_get_vk_formats(
    out_formats: *mut u32,
    cap: usize,
) -> usize {
    if !out_formats.is_null() && cap > 0 {
        let to_copy = K_VK_FORMATS.len().min(cap);
        ptr::copy_nonoverlapping(K_VK_FORMATS.as_ptr(), out_formats, to_copy);
    }
    K_VK_FORMATS.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_vk_format_table_index(vk_format: u32) -> i32 {
    match caps::vk_format_table_index(vk_format) {
        Some(i) => i as i32,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_get_intel_gpu_type(device_id: u32) -> u32 {
    caps::get_intel_gpu_type(device_id) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_scan_memory_type_lazy_support(
    property_flags: *const u32,
    count: usize,
    out_has_lazy: *mut bool,
    out_has_lazy_protected: *mut bool,
) {
    let slice = if count > 0 && !property_flags.is_null() {
        slice::from_raw_parts(property_flags, count)
    } else {
        &[]
    };
    let (lazy, lazy_prot) = caps::scan_memory_type_lazy_support(slice);
    if !out_has_lazy.is_null() {
        *out_has_lazy = lazy;
    }
    if !out_has_lazy_protected.is_null() {
        *out_has_lazy_protected = lazy_prot;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_resolve_vk_caps(
    input: *const VkCapsInitInput,
    out: *mut VkCapsResolved,
) {
    if input.is_null() || out.is_null() {
        return;
    }
    *out = caps::resolve_vk_caps(&*input);
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_init_format_flags(vk_flags: u32) -> u16 {
    caps::init_format_flags(vk_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_filter_sample_counts(
    vk_sample_count_flags: u32,
    vendor_id: u32,
    device_id: u32,
    allow_msaa_on_imagination: bool,
    allow_msaa_on_new_intel: bool,
) -> SampleCountsResult {
    caps::filter_sample_counts(
        vk_sample_count_flags,
        vendor_id,
        device_id,
        allow_msaa_on_imagination,
        allow_msaa_on_new_intel,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_stencil_format_features_supported(
    optimal_tiling_features: u32,
) -> bool {
    caps::stencil_format_features_supported(optimal_tiling_features)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_select_preferred_stencil_format(
    s8_supported: bool,
    d24s8_supported: bool,
) -> u32 {
    caps::select_preferred_stencil_format(s8_supported, d24s8_supported)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_format_is_srgb(vk_format: u32) -> bool {
    caps::format_is_srgb(vk_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_format_should_init(
    vk_format: u32,
    supports_ycbcr: bool,
    supports_rgba10x6: bool,
) -> bool {
    caps::format_should_init(vk_format, supports_ycbcr, supports_rgba10x6)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_format_color_type_infos(
    vk_format: u32,
    out_infos: *mut VkColorTypeInfoSpec,
    cap: usize,
) -> usize {
    let infos = caps::format_color_type_infos(vk_format);
    if !out_infos.is_null() && cap > 0 {
        let to_copy = infos.len().min(cap);
        ptr::copy_nonoverlapping(infos.as_ptr(), out_infos, to_copy);
    }
    infos.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_build_color_type_to_format_table(
    format_is_texturable: *const bool,
    count: usize,
    out_table: *mut u32,
    out_cap: usize,
) -> usize {
    let mut texturable = [false; NUM_VK_FORMATS];
    if !format_is_texturable.is_null() {
        let n = count.min(NUM_VK_FORMATS);
        let src = slice::from_raw_parts(format_is_texturable, n);
        texturable[..n].copy_from_slice(src);
    }
    let table = caps::build_color_type_to_format_table(&texturable);
    if !out_table.is_null() && out_cap > 0 {
        let to_copy = table.len().min(out_cap);
        ptr::copy_nonoverlapping(table.as_ptr(), out_table, to_copy);
    }
    table.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_copy_image(
    dst_format: u32,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_format: u32,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    caps::can_copy_image(
        dst_format,
        dst_sample_cnt,
        dst_has_ycbcr,
        src_format,
        src_sample_cnt,
        src_has_ycbcr,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_copy_as_blit(
    dst_can_be_blit_dst: bool,
    src_can_be_blit_src: bool,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    caps::can_copy_as_blit(
        dst_can_be_blit_dst,
        src_can_be_blit_src,
        dst_sample_cnt,
        dst_has_ycbcr,
        src_sample_cnt,
        src_has_ycbcr,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_copy_as_resolve(
    dst_format: u32,
    dst_sample_cnt: i32,
    dst_has_ycbcr: bool,
    src_format: u32,
    src_sample_cnt: i32,
    src_has_ycbcr: bool,
) -> bool {
    caps::can_copy_as_resolve(
        dst_format,
        dst_sample_cnt,
        dst_has_ycbcr,
        src_format,
        src_sample_cnt,
        src_has_ycbcr,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_can_copy_surface(
    input: *const CanCopySurfaceInput,
) -> bool {
    if input.is_null() {
        return false;
    }
    caps::can_copy_surface(&*input)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_resolve_rt_sample_count(
    requested_count: i32,
    counts: *const i32,
    len: usize,
) -> i32 {
    let slice = if len > 0 && !counts.is_null() {
        slice::from_raw_parts(counts, len)
    } else {
        &[]
    };
    caps::resolve_render_target_sample_count(requested_count, slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_max_rt_sample_count(
    counts: *const i32,
    len: usize,
) -> i32 {
    let slice = if len > 0 && !counts.is_null() {
        slice::from_raw_parts(counts, len)
    } else {
        &[]
    };
    caps::max_render_target_sample_count(slice)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_supported_write_pixels_color_type(
    surface_color_type: u32,
    vk_format: u32,
    is_external: bool,
    format_is_texturable: bool,
) -> SupportedTransferColorType {
    caps::supported_write_pixels_color_type(
        surface_color_type,
        vk_format,
        is_external,
        format_is_texturable,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_supported_read_pixels_color_type(
    src_color_type: u32,
    vk_format: u32,
    compression: u32,
    format_is_texturable: bool,
) -> SupportedTransferColorType {
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    caps::supported_read_pixels_color_type(src_color_type, vk_format, comp, format_is_texturable)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_surface_supports_read_pixels(
    is_protected: bool,
    is_texture: bool,
    has_texture_image: bool,
    tex_has_valid_ycbcr: bool,
    tex_vk_format: u32,
    is_render_target: bool,
    rt_num_samples: i32,
) -> u32 {
    caps::surface_supports_read_pixels(
        is_protected,
        is_texture,
        has_texture_image,
        tex_has_valid_ycbcr,
        tex_vk_format,
        is_render_target,
        rt_num_samples,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_surface_supports_write_pixels(
    is_render_target: bool,
    rt_num_samples: i32,
    is_texture: bool,
    has_texture_image: bool,
    tex_has_valid_ycbcr: bool,
) -> bool {
    caps::surface_supports_write_pixels(
        is_render_target,
        rt_num_samples,
        is_texture,
        has_texture_image,
        tex_has_valid_ycbcr,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_are_color_type_and_format_compatible(
    color_type: u32,
    vk_format: u32,
    ycbcr_is_valid: bool,
    ycbcr_has_external_format: bool,
    format_is_texturable: bool,
) -> bool {
    caps::are_color_type_and_format_compatible(
        color_type,
        vk_format,
        ycbcr_is_valid,
        ycbcr_has_external_format,
        format_is_texturable,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_compression_type_to_vk_format(
    compression: u32,
    etc2_texturable: bool,
    bc1_rgb_texturable: bool,
    bc1_rgba_texturable: bool,
) -> u32 {
    let comp = TextureCompressionType::from_u32(compression).unwrap_or(TextureCompressionType::None);
    caps::compression_type_to_vk_format(
        comp,
        etc2_texturable,
        bc1_rgb_texturable,
        bc1_rgba_texturable,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_dst_sample_flags_for_proxy(
    num_samples: i32,
    is_texture_proxy: bool,
    supports_vk_input_attachment: bool,
) -> u32 {
    caps::dst_sample_flags_for_proxy(num_samples, is_texture_proxy, supports_vk_input_attachment)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_supports_dynamic_msaa(
    supports_discardable_msaa_for_dmsaa: bool,
    supports_vk_input_attachment: bool,
    num_samples: i32,
) -> bool {
    caps::supports_dynamic_msaa(
        supports_discardable_msaa_for_dmsaa,
        supports_vk_input_attachment,
        num_samples,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_rt_supports_discardable_msaa(
    has_resolve_attachment: bool,
    resolve_supports_input_attachment: bool,
    rt_num_samples: i32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> bool {
    caps::render_target_supports_discardable_msaa(
        has_resolve_attachment,
        resolve_supports_input_attachment,
        rt_num_samples,
        prefer_discardable_msaa,
        supports_discardable_msaa_for_dmsaa,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_program_info_uses_discardable_msaa(
    target_has_vk_resolve_with_input: bool,
    program_num_samples: i32,
    target_num_samples: i32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> bool {
    caps::program_info_will_use_discardable_msaa(
        target_has_vk_resolve_with_input,
        program_num_samples,
        target_num_samples,
        prefer_discardable_msaa,
        supports_discardable_msaa_for_dmsaa,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_program_desc_rp(
    render_pass_barriers: u32,
    target_has_vk_resolve_with_input: bool,
    program_num_samples: i32,
    target_num_samples: i32,
    color_load_op: u32,
    override_flags: u32,
    prefer_discardable_msaa: bool,
    supports_discardable_msaa_for_dmsaa: bool,
) -> ProgramDescRenderPassPlan {
    caps::plan_program_desc_render_pass(
        render_pass_barriers,
        target_has_vk_resolve_with_input,
        program_num_samples,
        target_num_samples,
        color_load_op,
        override_flags,
        prefer_discardable_msaa,
        supports_discardable_msaa_for_dmsaa,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_fragment_uniform_binding() -> i32 {
    caps::fragment_uniform_binding()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_fragment_uniform_set() -> i32 {
    caps::fragment_uniform_set()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_push_constant_stage_flags() -> u32 {
    caps::push_constant_stage_flags()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_testing_combinations(
    out: *mut TestingCombination,
    cap: usize,
) -> usize {
    if !out.is_null() && cap > 0 {
        let to_copy = TESTING_COMBINATIONS.len().min(cap);
        ptr::copy_nonoverlapping(TESTING_COMBINATIONS.as_ptr(), out, to_copy);
    }
    TESTING_COMBINATIONS.len()
}

// ============================================================================
// 4. Buffer (`GrVkBuffer.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_buffer_create(
    buffer_type: u32,
    access_pattern: u32,
    protected_context: bool,
    gpu_only_buffers_more_performant: bool,
) -> VkBufferCreatePlan {
    let bt = GrGpuBufferType::from_u32(buffer_type).unwrap_or(GrGpuBufferType::Vertex);
    let ap = GrAccessPattern::from_u32(access_pattern).unwrap_or(GrAccessPattern::Dynamic);
    buffer::plan_vk_buffer_create(bt, ap, protected_context, gpu_only_buffers_more_performant)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_use_cmd_update_buffer(
    offset: usize,
    size: usize,
    avoid_update_buffers: bool,
) -> bool {
    buffer::can_use_vk_cmd_update_buffer(offset, size, avoid_update_buffers)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_buffer_map_read_size(
    is_read_map: bool,
    buffer_size: usize,
) -> usize {
    buffer::buffer_map_read_size(is_read_map, buffer_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_buffer_unmap_flush_size(
    is_write_discard: bool,
    buffer_size: usize,
) -> usize {
    buffer::buffer_unmap_flush_size(is_write_discard, buffer_size)
}

// ============================================================================
// 5. Image / ImageView / Texture / RenderTarget / TextureRenderTarget
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_stencil_image_usage_flags() -> u32 {
    image::stencil_image_usage_flags()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_msaa_image_usage_flags(memoryless: bool) -> u32 {
    image::msaa_image_usage_flags(memoryless)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_texture_image_usage_plan(
    renderable: bool,
) -> TextureImageUsagePlan {
    image::texture_image_usage_plan(renderable)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_image_views(
    attachment_usages: u8,
) -> ImageViewsPlan {
    image::plan_image_views(attachment_usages)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_image_view_aspect_mask(is_stencil_type: bool) -> u32 {
    image::image_view_aspect_mask(is_stencil_type)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_init_image_info(
    width: u32,
    height: u32,
    samples: u32,
    image_tiling: u32,
    usage_flags: u32,
    desc_is_protected: bool,
    gpu_protected_context: bool,
    caps_supports_protected_content: bool,
) -> InitImageInfoPlan {
    image::plan_init_image_info(
        width,
        height,
        samples,
        image_tiling,
        usage_flags,
        desc_is_protected,
        gpu_protected_context,
        caps_supports_protected_content,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_layout_to_pipeline_src_stage_flags(layout: u32) -> u32 {
    image::layout_to_pipeline_src_stage_flags(layout)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_layout_to_src_access_mask(layout: u32) -> u32 {
    image::layout_to_src_access_mask(layout)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_vk_format_to_aspect_flags(vk_format: u32) -> u32 {
    image::vk_format_to_aspect_flags(vk_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_solve_image_layout_transition(
    sharing_mode: u32,
    gpu_queue_index: u32,
    current_layout: u32,
    new_layout: u32,
    current_queue_index: u32,
    new_queue_family_index: u32,
    vk_format: u32,
) -> ImageLayoutTransitionPlan {
    image::solve_image_layout_transition(
        sharing_mode,
        gpu_queue_index,
        current_layout,
        new_layout,
        current_queue_index,
        new_queue_family_index,
        vk_format,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_prepare_for_present_layout(
    current_layout: u32,
    initial_queue_family: u32,
    supports_swapchain: bool,
) -> u32 {
    image::prepare_for_present_layout(current_layout, initial_queue_family, supports_swapchain)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_renderpass_features_to_index(
    has_resolve: bool,
    has_stencil: bool,
    self_dep_flags: u32,
    load_from_resolve: u32,
) -> i32 {
    let lfr = LoadFromResolve::from_u32(load_from_resolve).unwrap_or(LoadFromResolve::No);
    image::renderpass_features_to_index(has_resolve, has_stencil, self_dep_flags, lfr) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_wrapped_rt_sample_count_valid(
    requested_sample_cnt: i32,
    wrapped_sample_cnt: i32,
) -> bool {
    image::wrapped_rt_sample_count_valid(requested_sample_cnt, wrapped_sample_cnt)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_can_attempt_stencil_attachment(
    use_msaa_surface: bool,
    rt_num_samples: i32,
    supports_discardable_msaa_for_dmsaa: bool,
    color_supports_input_attachment: bool,
    wraps_secondary_cb: bool,
) -> bool {
    image::can_attempt_stencil_attachment(
        use_msaa_surface,
        rt_num_samples,
        supports_discardable_msaa_for_dmsaa,
        color_supports_input_attachment,
        wraps_secondary_cb,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_build_attachments_descriptor(
    color_format: u32,
    color_samples: i32,
    with_resolve: bool,
    with_stencil: bool,
    stencil_format: u32,
    stencil_samples: i32,
) -> BuiltAttachmentsDescriptor {
    image::build_attachments_descriptor(
        color_format,
        color_samples,
        with_resolve,
        with_stencil,
        stencil_format,
        stencil_samples,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_wrapped_texture_rt_usage_flags(
    vk_image_usage_flags: u32,
) -> u8 {
    image::wrapped_texture_rt_usage_flags(vk_image_usage_flags)
}

// ============================================================================
// 6. RenderPass & Framebuffer (`GrVkRenderPass.cpp`, `GrVkFramebuffer.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_setup_vk_attachment_description(
    desc: *const AttachmentDesc,
    start_layout: u32,
    end_layout: u32,
    out: *mut PlannedVkAttachmentDescription,
) -> bool {
    if desc.is_null() || out.is_null() {
        return false;
    }
    match render_pass::setup_vk_attachment_description(&*desc, start_layout, end_layout) {
        Some(planned) => {
            *out = planned;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_simple_rp_color_ops(
    load_from_resolve: u32,
) -> LoadStoreOps {
    let lfr = LoadFromResolve::from_u32(load_from_resolve).unwrap_or(LoadFromResolve::No);
    render_pass::simple_render_pass_color_ops(lfr)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_plan_render_pass_create(
    attachment_flags: u32,
    desc: *const AttachmentsDescriptor,
    color_op: LoadStoreOps,
    resolve_op: LoadStoreOps,
    stencil_op: LoadStoreOps,
    self_dep_flags: u32,
    load_from_resolve: u32,
    out: *mut RenderPassCreatePlan,
) -> bool {
    if desc.is_null() || out.is_null() {
        return false;
    }
    let lfr = LoadFromResolve::from_u32(load_from_resolve).unwrap_or(LoadFromResolve::No);
    match render_pass::plan_render_pass_create(
        attachment_flags,
        *desc,
        color_op,
        resolve_op,
        stencil_op,
        self_dep_flags,
        lfr,
    ) {
        Some(plan) => {
            *out = plan;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_color_attachment_index(
    attachment_flags: u32,
    stored_color_attachment_index: u32,
    out_index: *mut u32,
) -> bool {
    let (has, idx) = render_pass::render_pass_color_attachment_index(
        attachment_flags,
        stored_color_attachment_index,
    );
    if !out_index.is_null() {
        *out_index = idx;
    }
    has
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_stencil_attachment_index(
    attachment_flags: u32,
    out_index: *mut u32,
) -> bool {
    let (has, idx) = render_pass::render_pass_stencil_attachment_index(attachment_flags);
    if !out_index.is_null() {
        *out_index = idx;
    }
    has
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_is_compatible(
    lhs_desc: *const AttachmentsDescriptor,
    lhs_flags: u32,
    lhs_self_dep: u32,
    lhs_load_from_resolve: u32,
    rhs_desc: *const AttachmentsDescriptor,
    rhs_flags: u32,
    rhs_self_dep: u32,
    rhs_load_from_resolve: u32,
) -> bool {
    if lhs_desc.is_null() || rhs_desc.is_null() {
        return false;
    }
    let lhs_lfr = LoadFromResolve::from_u32(lhs_load_from_resolve).unwrap_or(LoadFromResolve::No);
    let rhs_lfr = LoadFromResolve::from_u32(rhs_load_from_resolve).unwrap_or(LoadFromResolve::No);
    render_pass::render_pass_is_compatible(
        &*lhs_desc,
        lhs_flags,
        lhs_self_dep,
        lhs_lfr,
        &*rhs_desc,
        rhs_flags,
        rhs_self_dep,
        rhs_lfr,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_equal_load_store_ops(
    attachment_flags: u32,
    desc: *const AttachmentsDescriptor,
    color_ops: LoadStoreOps,
    resolve_ops: LoadStoreOps,
    stencil_ops: LoadStoreOps,
) -> bool {
    if desc.is_null() {
        return false;
    }
    render_pass::render_pass_equal_load_store_ops(
        attachment_flags,
        &*desc,
        color_ops,
        resolve_ops,
        stencil_ops,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_rp_gen_key(
    attachment_flags: u32,
    desc: *const AttachmentsDescriptor,
    self_dep_flags: u32,
    load_from_resolve: u32,
    external_render_pass: u64,
) -> RenderPassKeyWords {
    let default_desc = AttachmentsDescriptor::new();
    let d = if desc.is_null() { &default_desc } else { &*desc };
    let lfr = LoadFromResolve::from_u32(load_from_resolve).unwrap_or(LoadFromResolve::No);
    render_pass::render_pass_gen_key(
        attachment_flags,
        d,
        self_dep_flags,
        lfr,
        external_render_pass,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_framebuffer_attachments(
    has_resolve: bool,
    has_stencil: bool,
) -> FramebufferAttachmentsPlan {
    render_pass::plan_framebuffer_attachments(has_resolve, has_stencil)
}

// ============================================================================
// 7. Sampler & SamplerYcbcrConversion (`GrVkSampler.cpp`, `GrVkSamplerYcbcrConversion.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_sampler_create(
    filter_mode: u32,
    mipmap_mode: u8,
    wrap_x: u8,
    wrap_y: u8,
    is_aniso: bool,
    max_aniso: i32,
    caps_max_sampler_anisotropy: f32,
    use_mipmaps: bool,
    has_ycbcr_conversion: bool,
    has_required_ycbcr_filter: bool,
    required_ycbcr_filter: u32,
) -> VkSamplerCreatePlan {
    let mm = SamplerMipmapMode::from_u8(mipmap_mode).unwrap_or(SamplerMipmapMode::None);
    let wx = SamplerWrapMode::from_u8(wrap_x).unwrap_or(SamplerWrapMode::Clamp);
    let wy = SamplerWrapMode::from_u8(wrap_y).unwrap_or(SamplerWrapMode::Clamp);
    sampler::plan_vk_sampler_create(
        filter_mode,
        mm,
        wx,
        wy,
        is_aniso,
        max_aniso,
        caps_max_sampler_anisotropy,
        use_mipmaps,
        has_ycbcr_conversion,
        has_required_ycbcr_filter,
        required_ycbcr_filter,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_generate_ycbcr_conversion_key(
    vk_format: u32,
    external_format: u64,
    model: u32,
    range: u32,
    x_chroma_offset: u32,
    y_chroma_offset: u32,
    chroma_filter: u32,
    force_explicit_reconstruction: u32,
    comp_r: u32,
    comp_g: u32,
    comp_b: u32,
    comp_a: u32,
) -> YcbcrConversionKey {
    sampler::generate_ycbcr_conversion_key(
        vk_format,
        external_format,
        model,
        range,
        x_chroma_offset,
        y_chroma_offset,
        chroma_filter,
        force_explicit_reconstruction,
        comp_r,
        comp_g,
        comp_b,
        comp_a,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_next_sampler_unique_id() -> u32 {
    sampler::next_sampler_unique_id()
}

// ============================================================================
// 8. Semaphore & Descriptors (`GrVkSemaphore.cpp`, `GrVkDescriptor*.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_plan_semaphore_wrap(
    wrap_type: u32,
    ownership: u32,
) -> SemaphoreWrapPlan {
    descriptor::plan_semaphore_wrap(wrap_type, ownership)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_descriptor_pool_is_compatible(
    pool_type: u32,
    pool_count: u32,
    req_type: u32,
    req_count: u32,
) -> bool {
    descriptor::descriptor_pool_is_compatible(pool_type, pool_count, req_type, req_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_visibility_to_vk_stage_flags(visibility: u32) -> u32 {
    descriptor::visibility_to_vk_stage_flags(visibility)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_compute_descriptor_count_per_set(
    descriptor_type: u32,
    has_immutable_sampler: *const bool,
    count: usize,
    ycbcr_combined_image_sampler_descriptor_count: u32,
) -> u32 {
    let slice = if count > 0 && !has_immutable_sampler.is_null() {
        slice::from_raw_parts(has_immutable_sampler, count)
    } else {
        &[]
    };
    descriptor::compute_descriptor_count_per_set(
        descriptor_type,
        slice,
        ycbcr_combined_image_sampler_descriptor_count,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_advance_descriptor_pool_count(
    max_descriptors: u32,
    current_descriptor_count: u32,
    desc_count_per_set: u32,
    has_pool: bool,
) -> DescriptorAllocStep {
    descriptor::advance_descriptor_pool_count(
        max_descriptors,
        current_descriptor_count,
        desc_count_per_set,
        has_pool,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_should_leak_descriptor_pool_on_error(
    must_leak_on_error: bool,
    vk_result: i32,
) -> bool {
    descriptor::should_leak_descriptor_pool_on_alloc_error(must_leak_on_error, vk_result)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_vk_core_descriptor_manager_is_zero_sampler(
    desc_type: u32,
    binding_visibilities_len: usize,
) -> bool {
    descriptor::descriptor_manager_is_zero_sampler(desc_type, binding_visibilities_len)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_vk_core_descriptor_manager_is_compatible(
    manager_desc_type: u32,
    req_desc_type: u32,
    manager_visibilities: *const u32,
    manager_sampler_ptrs: *const usize,
    manager_len: usize,
    req_visibilities: *const u32,
    req_sampler_ptrs: *const usize,
    req_len: usize,
) -> bool {
    let mgr_vis = if manager_len > 0 && !manager_visibilities.is_null() {
        slice::from_raw_parts(manager_visibilities, manager_len)
    } else {
        &[]
    };
    let mgr_samp = if manager_len > 0 && !manager_sampler_ptrs.is_null() {
        slice::from_raw_parts(manager_sampler_ptrs, manager_len)
    } else {
        &[]
    };
    let req_vis = if req_len > 0 && !req_visibilities.is_null() {
        slice::from_raw_parts(req_visibilities, req_len)
    } else {
        &[]
    };
    let req_samp = if req_len > 0 && !req_sampler_ptrs.is_null() {
        slice::from_raw_parts(req_sampler_ptrs, req_len)
    } else {
        &[]
    };
    descriptor::descriptor_manager_is_compatible(
        manager_desc_type,
        req_desc_type,
        mgr_vis,
        mgr_samp,
        req_vis,
        req_samp,
    )
}
