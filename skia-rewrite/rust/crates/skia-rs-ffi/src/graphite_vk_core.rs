//! C++/Rust FFI exports for Phase 4B Module P4.25 (`skia-rs-graphite-vk-core`).
//!
//! Thin `extern "C"` wrappers delegating all algorithmic logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_graphite_vk_core`.

use core::ptr;
use core::slice;

use skia_rs_graphite_core::texture_format::TextureFormat;
use skia_rs_graphite_core::types::Tiling;
use skia_rs_graphite_vk_core::caps::{
    self, EnabledFeaturesData, ExtractedGraphicsDescs, FormatSupportPair, PhysicalDeviceCapsInput,
    SampleCountsFilterResult, TextureResourceKeyWords, TextureSupportQueryPlan,
    TextureUsageAndTiling, VulkanCapsInitOutput,
};
use skia_rs_graphite_vk_core::render_pass::{self, VulkanRenderPassPlan};
use skia_rs_graphite_vk_core::resources::{
    self, BufferAccessBarrierPlan, HostUploadCopyRegionPlan, SyncPipelineDataPlan,
    VulkanBufferCreatePlan, VulkanImageCreatePlan, VulkanImageViewPlan, VulkanSamplerCreatePlan,
};
use skia_rs_graphite_vk_core::texture_info::{self, VulkanTextureInfoData};
use skia_rs_graphite_vk_core::utils::{
    self, DescriptorDataInput, DescriptorLayoutBindingPlan, ImageMemoryBarrierPlan,
    RenderPassCoreDesc,
};
use skia_rs_graphite_vk_core::vk_constants::{
    AccessPattern, BlendEquationSupport, BufferType, DescriptorType, FilterMode, ImageViewUsage,
    MipmapMode, TileMode, VK_UUID_SIZE,
};
use skia_rs_graphite_vk_core::ycbcr::{self, ImmutableSamplerInfoData, YcbcrConversionInfo};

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
// 1. VulkanGraphiteUtils (`src/gpu/graphite/vk/VulkanGraphiteUtils.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_vk_format_to_texture_format(vk_format: u32) -> u8 {
    utils::vk_format_to_texture_format(vk_format) as u8
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_texture_format_to_vk_format(format: u8) -> u32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    utils::texture_format_to_vk_format(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_get_vk_image_aspect_flags(format: u8) -> u32 {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    utils::get_vk_image_aspect_flags(tf)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_ds_type_to_vk_ds(ds_type: u8) -> u32 {
    let dt = DescriptorType::from_u8(ds_type).unwrap_or(DescriptorType::UniformBuffer);
    utils::ds_type_enum_to_vk_ds(dt)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_pipeline_stage_to_vk_shader_stage(
    stage_flags: u8,
) -> u32 {
    utils::pipeline_stage_flags_to_vk_shader_stage_flags(stage_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_pipeline_stage_to_vk_pipeline_stage(
    stage_flags: u8,
) -> u32 {
    utils::pipeline_stage_flags_to_vk_pipeline_stage_flags(stage_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_image_layout_to_src_stage(
    layout: u32,
    shader_read_only_src_stage_mask: u32,
) -> u32 {
    utils::vk_image_layout_to_pipeline_src_stage_flags(layout, shader_read_only_src_stage_mask)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_image_layout_to_src_access(
    layout: u32,
    usage_flags: u32,
) -> u32 {
    utils::vk_image_layout_to_src_access_mask(layout, usage_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_image_memory_barrier(
    shared_context_queue_index: u32,
    sharing_mode: u32,
    image_usage_flags: u32,
    aspect_mask: u32,
    current_layout: u32,
    current_queue_index: u32,
    new_layout: u32,
    dst_access_mask: u32,
    new_queue_family_index: u32,
    out_plan: *mut ImageMemoryBarrierPlan,
) {
    if out_plan.is_null() {
        return;
    }
    *out_plan = utils::plan_image_memory_barrier(
        shared_context_queue_index,
        sharing_mode,
        image_usage_flags,
        aspect_mask,
        current_layout,
        current_queue_index,
        new_layout,
        dst_access_mask,
        new_queue_family_index,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_rp_will_load_msaa_from_resolve(
    desc: *const RenderPassCoreDesc,
) -> bool {
    if desc.is_null() {
        return false;
    }
    utils::render_pass_desc_will_load_msaa_from_resolve(&*desc)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_rp_will_implicitly_load_msaa(
    desc: *const RenderPassCoreDesc,
) -> bool {
    if desc.is_null() {
        return false;
    }
    utils::render_pass_desc_will_implicitly_load_msaa(&*desc)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_make_pipeline_compatible_rp(
    desc: *const RenderPassCoreDesc,
    out_desc: *mut RenderPassCoreDesc,
) {
    if desc.is_null() || out_desc.is_null() {
        return;
    }
    *out_desc = utils::make_pipeline_compatible_render_pass(&*desc);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_descriptor_set_layout_bindings(
    descriptors: *const DescriptorDataInput,
    count: usize,
    out_plans: *mut DescriptorLayoutBindingPlan,
    out_cap: usize,
) -> usize {
    let slice = if descriptors.is_null() || count == 0 {
        &[]
    } else {
        slice::from_raw_parts(descriptors, count)
    };
    let planned = utils::plan_descriptor_set_layout_bindings(slice);
    if !out_plans.is_null() && out_cap > 0 {
        let n = planned.len().min(out_cap);
        ptr::copy_nonoverlapping(planned.as_ptr(), out_plans, n);
    }
    planned.len()
}

// ============================================================================
// 2. VulkanYcbcrConversion (`src/gpu/graphite/vk/VulkanYcbcrConversion.cpp`)
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_ycbcr_to_immutable_sampler_info(
    info: *const YcbcrConversionInfo,
    out_info: *mut ImmutableSamplerInfoData,
) {
    if info.is_null() || out_info.is_null() {
        return;
    }
    *out_info = ycbcr::to_immutable_sampler_info(&*info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_ycbcr_from_immutable_sampler_info(
    info: ImmutableSamplerInfoData,
    out_info: *mut YcbcrConversionInfo,
) {
    if out_info.is_null() {
        return;
    }
    *out_info = ycbcr::from_immutable_sampler_info(info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_ycbcr_info_to_string(
    info: *const YcbcrConversionInfo,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if info.is_null() {
        return 0;
    }
    let s = ycbcr::info_to_string(&*info);
    write_str_to_c(&s, out_buf, out_cap)
}

// ============================================================================
// 3. VulkanTextureInfo / BackendTexture / BackendSemaphore
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_texture_info_view_format(
    info: *const VulkanTextureInfoData,
) -> u8 {
    if info.is_null() {
        return TextureFormat::Unsupported as u8;
    }
    (*info).view_format() as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_texture_info_is_compatible(
    lhs: *const VulkanTextureInfoData,
    rhs: *const VulkanTextureInfoData,
    require_exact: bool,
) -> bool {
    if lhs.is_null() || rhs.is_null() {
        return false;
    }
    (*lhs).is_compatible(&*rhs, require_exact)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_texture_info_to_backend_string(
    info: *const VulkanTextureInfoData,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if info.is_null() {
        return 0;
    }
    let s = (*info).to_backend_string();
    write_str_to_c(&s, out_buf, out_cap)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_is_valid_vulkan_backend(
    is_valid: bool,
    backend_api: u32,
) -> bool {
    texture_info::is_valid_vulkan_backend(is_valid, backend_api)
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_backend_texture_handles_equal(
    lhs_image: u64,
    rhs_image: u64,
) -> bool {
    texture_info::backend_texture_handles_equal(lhs_image, rhs_image)
}

// ============================================================================
// 4. VulkanCaps (`src/gpu/graphite/vk/VulkanCaps.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_fallback_driver_id(
    vendor_id: u32,
    is_windows: bool,
) -> u32 {
    caps::fallback_driver_id_for_vendor(vendor_id, is_windows)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_compute_caps_init(
    input: *const PhysicalDeviceCapsInput,
    features: *const EnabledFeaturesData,
    memory_type_flags: *const u32,
    memory_type_count: usize,
    out: *mut VulkanCapsInitOutput,
) {
    if input.is_null() || features.is_null() || out.is_null() {
        return;
    }
    let mem_slice = if memory_type_flags.is_null() || memory_type_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(memory_type_flags, memory_type_count)
    };
    *out = caps::compute_vulkan_caps_init(&*input, &*features, mem_slice);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_is_format_disabled_in_table(
    format: u8,
    protected_support: bool,
    vendor_id: u32,
    format_rgba10x6_without_ycbcr: bool,
) -> bool {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    caps::is_format_disabled_in_table(
        tf,
        protected_support,
        vendor_id,
        format_rgba10x6_without_ycbcr,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_texture_support_queries(
    format: u8,
    tiling: u8,
    feature_flags: u32,
    supports_host_image_copy: bool,
    out_plan: *mut TextureSupportQueryPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let tl = Tiling::from_u8(tiling).unwrap_or(Tiling::Optimal);
    *out_plan =
        caps::plan_texture_support_queries(tf, tl, feature_flags, supports_host_image_copy);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_filter_supported_sample_counts(
    base_result: i32,
    raw_sample_counts: u32,
    avoid_msaa: bool,
    msrtss_support: bool,
    msrtss_query_performed: bool,
    msrtss_result: i32,
    msrtss_sample_counts: u32,
    out: *mut SampleCountsFilterResult,
) {
    if out.is_null() {
        return;
    }
    *out = caps::filter_supported_sample_counts(
        base_result,
        raw_sample_counts,
        avoid_msaa,
        msrtss_support,
        msrtss_query_performed,
        msrtss_result,
        msrtss_sample_counts,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_compute_texture_support(
    format: u8,
    tiling: u8,
    feature_flags: u32,
    queried_optimal_sample_counts: u8,
    queried_efficient_host_copy: bool,
    msrtss_support: bool,
    out: *mut FormatSupportPair,
) {
    if out.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let tl = Tiling::from_u8(tiling).unwrap_or(Tiling::Optimal);
    *out = caps::compute_texture_support(
        tf,
        tl,
        feature_flags,
        queried_optimal_sample_counts,
        queried_efficient_host_copy,
        msrtss_support,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_texture_usage(
    vk_info: *const VulkanTextureInfoData,
    msrtss_support: bool,
    out: *mut TextureUsageAndTiling,
) {
    if vk_info.is_null() || out.is_null() {
        return;
    }
    *out = caps::get_texture_usage(&*vk_info, msrtss_support);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_build_default_texture_info(
    usage: u8,
    format: u8,
    sample_count: u8,
    mipmapped: bool,
    is_protected: bool,
    discardable: bool,
    supports_memoryless_attachments: bool,
    out: *mut VulkanTextureInfoData,
) {
    if out.is_null() {
        return;
    }
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    *out = caps::build_default_texture_info(
        usage,
        tf,
        sample_count,
        mipmapped,
        is_protected,
        discardable,
        supports_memoryless_attachments,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_get_dst_read_strategy() -> u8 {
    caps::get_dst_read_strategy() as u8
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_immutable_sampler_info(
    vk_info: *const VulkanTextureInfoData,
    out: *mut ImmutableSamplerInfoData,
) {
    if vk_info.is_null() || out.is_null() {
        return;
    }
    *out = caps::get_immutable_sampler_info(&*vk_info);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_encode_graphics_pipeline_key(
    render_step_id: u32,
    paint_params_id: u32,
    render_pass_desc: *const RenderPassCoreDesc,
    out_words: *mut u32,
) {
    if render_pass_desc.is_null() || out_words.is_null() {
        return;
    }
    let words = caps::encode_graphics_pipeline_key(
        render_step_id,
        paint_params_id,
        &*render_pass_desc,
    );
    ptr::copy_nonoverlapping(words.as_ptr(), out_words, 4);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_decode_graphics_pipeline_key(
    raw_words: *const u32,
    dst_read_strategy: u8,
    avoid_msaa: bool,
    avoid_depth_mode: bool,
    out: *mut ExtractedGraphicsDescs,
) {
    if raw_words.is_null() || out.is_null() {
        return;
    }
    let key = [
        *raw_words,
        *raw_words.add(1),
        *raw_words.add(2),
        *raw_words.add(3),
    ];
    *out = caps::decode_graphics_pipeline_key(
        &key,
        dst_read_strategy,
        avoid_msaa,
        avoid_depth_mode,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_build_texture_resource_key(
    width: i32,
    height: i32,
    vk_info: *const VulkanTextureInfoData,
    out: *mut TextureResourceKeyWords,
) {
    if vk_info.is_null() || out.is_null() {
        return;
    }
    *out = caps::build_texture_resource_key(width, height, &*vk_info);
}

// ============================================================================
// 5. VulkanRenderPass & VulkanFramebuffer
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_get_render_pass_key(
    desc: *const RenderPassCoreDesc,
    compatible_for_pipeline_key: bool,
) -> u32 {
    if desc.is_null() {
        return 0;
    }
    render_pass::get_render_pass_key(&*desc, compatible_for_pipeline_key)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_extract_render_pass_desc(
    key: u32,
    write_swizzle_key: u16,
    dst_read_strategy: u8,
    out_desc: *mut RenderPassCoreDesc,
) {
    if out_desc.is_null() {
        return;
    }
    *out_desc = render_pass::extract_render_pass_desc(key, write_swizzle_key, dst_read_strategy);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_render_pass(
    desc: *const RenderPassCoreDesc,
    supports_roaa: bool,
    blend_eq_support: u8,
    out_plan: *mut VulkanRenderPassPlan,
) {
    if desc.is_null() || out_plan.is_null() {
        return;
    }
    let blend = match blend_eq_support {
        1 => BlendEquationSupport::AdvancedNoncoherent,
        2 => BlendEquationSupport::AdvancedCoherent,
        _ => BlendEquationSupport::Basic,
    };
    *out_plan = render_pass::plan_vulkan_render_pass(&*desc, supports_roaa, blend);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_framebuffer_is_compatible(
    stored_load_msaa_from_resolve: bool,
    desc: *const RenderPassCoreDesc,
    has_stored_msaa: bool,
    stored_msaa_uid: u32,
    has_query_msaa: bool,
    query_msaa_uid: u32,
    has_stored_ds: bool,
    stored_ds_uid: u32,
    has_query_ds: bool,
    query_ds_uid: u32,
) -> bool {
    if desc.is_null() {
        return false;
    }
    render_pass::framebuffer_is_compatible(
        stored_load_msaa_from_resolve,
        &*desc,
        has_stored_msaa,
        stored_msaa_uid,
        has_query_msaa,
        query_msaa_uid,
        has_stored_ds,
        stored_ds_uid,
        has_query_ds,
        query_ds_uid,
    )
}

// ============================================================================
// 6. VulkanBuffer / VulkanTexture / VulkanImageView / VulkanSampler / SharedContext
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_buffer_create(
    size: usize,
    buffer_type: i32,
    access_pattern: u8,
    context_is_protected: bool,
    gpu_only_buffers_more_performant: bool,
    out: *mut VulkanBufferCreatePlan,
) {
    if out.is_null() {
        return;
    }
    let bt = BufferType::from_i32(buffer_type).unwrap_or(BufferType::Vertex);
    let ap = AccessPattern::from_u8(access_pattern).unwrap_or(AccessPattern::GpuOnly);
    *out = resources::plan_vulkan_buffer_create(
        size,
        bt,
        ap,
        context_is_protected,
        gpu_only_buffers_more_performant,
    );
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_buffer_access_barrier(
    current_access: u32,
    dst_access: u32,
    out: *mut BufferAccessBarrierPlan,
) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_buffer_access_barrier(current_access, dst_access);
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_compute_mip_level_count(
    width: i32,
    height: i32,
    mipmapped: bool,
) -> u32 {
    resources::compute_mip_level_count(width, height, mipmapped)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_image_create(
    width: i32,
    height: i32,
    max_texture_size: i32,
    info_is_protected: bool,
    caps_protected_support: bool,
    image_tiling: u32,
    sample_count: u8,
    mipmapped: bool,
    image_usage_flags: u32,
    should_always_use_dedicated_memory: bool,
    out: *mut VulkanImageCreatePlan,
) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_vulkan_image_create(
        width,
        height,
        max_texture_size,
        info_is_protected,
        caps_protected_support,
        image_tiling,
        sample_count,
        mipmapped,
        image_usage_flags,
        should_always_use_dedicated_memory,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_texture_can_upload_on_host(
    image_usage_flags: u32,
    is_shareable: bool,
    is_busy_on_gpu: bool,
    current_layout: u32,
) -> bool {
    resources::texture_can_upload_on_host(
        image_usage_flags,
        is_shareable,
        is_busy_on_gpu,
        current_layout,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_texture_supports_input_attachment_usage(
    image_usage_flags: u32,
) -> bool {
    resources::texture_supports_input_attachment_usage(image_usage_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_host_upload_copy_regions(
    format: u8,
    dst_x: i32,
    dst_y: i32,
    dst_width: i32,
    dst_height: i32,
    row_bytes: *const usize,
    mip_count: usize,
    bytes_per_block: i32,
    out_regions: *mut HostUploadCopyRegionPlan,
    out_cap: usize,
) -> usize {
    let tf = TextureFormat::from_u8(format).unwrap_or(TextureFormat::Unsupported);
    let rb_slice = if row_bytes.is_null() || mip_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(row_bytes, mip_count)
    };
    let regions = resources::plan_host_upload_copy_regions(
        tf,
        dst_x,
        dst_y,
        dst_width,
        dst_height,
        rb_slice,
        bytes_per_block,
    );
    if !out_regions.is_null() && out_cap > 0 {
        let n = regions.len().min(out_cap);
        ptr::copy_nonoverlapping(regions.as_ptr(), out_regions, n);
    }
    regions.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_image_view(
    vk_format: u32,
    usage: u32,
    requested_mip_levels: u32,
    out: *mut VulkanImageViewPlan,
) {
    if out.is_null() {
        return;
    }
    let u = ImageViewUsage::from_u32(usage).unwrap_or(ImageViewUsage::ShaderInput);
    *out = resources::plan_vulkan_image_view(vk_format, u, requested_mip_levels);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_sampler_create(
    filter_mode: u32,
    mipmap_mode: u32,
    tile_mode_x: u32,
    tile_mode_y: u32,
    has_required_ycbcr_filter: bool,
    required_ycbcr_filter: u32,
    out: *mut VulkanSamplerCreatePlan,
) {
    if out.is_null() {
        return;
    }
    let fm = FilterMode::from_u32(filter_mode).unwrap_or(FilterMode::Nearest);
    let mm = MipmapMode::from_u32(mipmap_mode).unwrap_or(MipmapMode::None);
    let tx = TileMode::from_u32(tile_mode_x).unwrap_or(TileMode::Clamp);
    let ty = TileMode::from_u32(tile_mode_y).unwrap_or(TileMode::Clamp);
    *out = resources::plan_vulkan_sampler_create(
        fm,
        mm,
        tx,
        ty,
        has_required_ycbcr_filter,
        required_ycbcr_filter,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_validate_shared_context_handles(
    has_instance: bool,
    has_phys_device: bool,
    has_device: bool,
    has_queue: bool,
    has_get_proc: bool,
) -> u32 {
    resources::validate_shared_context_handles(
        has_instance,
        has_phys_device,
        has_device,
        has_queue,
        has_get_proc,
    ) as u32
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_pipeline_cache_has_v1_header(
    data: *const u8,
    len: usize,
) -> bool {
    if data.is_null() || len == 0 {
        return false;
    }
    resources::pipeline_cache_has_v1_header(slice::from_raw_parts(data, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_validate_pipeline_cache_v1_header(
    data: *const u8,
    len: usize,
    vendor_id: u32,
    device_id: u32,
    uuid: *const u8,
) -> bool {
    if data.is_null() || len == 0 || uuid.is_null() {
        return false;
    }
    let uuid_slice = slice::from_raw_parts(uuid, VK_UUID_SIZE);
    let mut uuid_arr = [0u8; VK_UUID_SIZE];
    uuid_arr.copy_from_slice(uuid_slice);
    resources::validate_pipeline_cache_v1_header(
        slice::from_raw_parts(data, len),
        vendor_id,
        device_id,
        &uuid_arr,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_graphite_vk_core_plan_sync_pipeline_data(
    supports_cache_control: bool,
    last_known_size: usize,
    orig_data_size: usize,
    max_size: usize,
    out: *mut SyncPipelineDataPlan,
) {
    if out.is_null() {
        return;
    }
    *out = resources::plan_sync_pipeline_data(
        supports_cache_control,
        last_known_size,
        orig_data_size,
        max_size,
    );
}

#[no_mangle]
pub extern "C" fn skia_rs_graphite_vk_core_classify_vk_result(vk_result: i32) -> u32 {
    resources::classify_vk_result(vk_result) as u32
}
