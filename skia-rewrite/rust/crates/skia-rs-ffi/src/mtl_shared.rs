//! C++/Objective-C++ FFI bindings for `skia-rs-mtl-shared` (`P6B.10`):
//! - Shared Metal (`src/gpu/mtl/`): `MtlMemoryAllocatorImpl`, `MtlUtils`
//! - Ganesh Metal Core (`src/gpu/ganesh/mtl/`): `GrMtlCaps`, `GrMtlBackendSurface`,
//!   `GrMtlBackendSemaphore`, `GrMtlAttachment`, `GrMtlBuffer`, `GrMtlDepthStencil`,
//!   `GrMtlFramebuffer`, `GrMtlSampler`, `GrMtlSemaphore`, `GrMtlTexture`,
//!   `GrMtlTextureRenderTarget`, `GrMtlTypesPriv`, `GrMtlUtil`
//!
//! `unsafe` is strictly confined to this FFI boundary; all logic executes in
//! `#![forbid(unsafe_code)]` Rust inside `skia-rs-mtl-shared`.

use std::ffi::c_char;
use std::slice;

use skia_rs_mtl_shared::{
    allocator::{MtlAllocPlan, MtlBufferAllocRequest, MtlMemoryAllocatorState, MtlTextureAllocRequest},
    caps::{
        self, GaneshMtlGpuFamily, IRect, MtlCapsResolved, MtlDeviceProbe, MtlOsAvailability,
    },
    depth_stencil::{self, StencilFaceInput},
    formats,
    resources::{self, GrAccessPattern, GrGpuBufferType},
    sampler::{self, SamplerFilter, SamplerMipmapMode, SamplerStateInput, SamplerWrapMode},
    types::{self, GrColorType, MtlTextureSpec, TextureCompressionType},
};

// ============================================================================
// 1. Shared Metal Pixel Format Utilities (`MtlUtils.mm`, `GrMtlUtil.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedColorFormatDesc {
    pub r_bits: i32,
    pub g_bits: i32,
    pub b_bits: i32,
    pub a_bits: i32,
    pub gray_bits: i32,
    pub encoding: u32,
    pub valid: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_is_compressed(
    mtl_format: u32,
    is_mac_build: bool,
) -> bool {
    formats::mtl_format_is_compressed(mtl_format, is_mac_build)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_to_string(
    mtl_format: u32,
    is_mac_build: bool,
) -> *const c_char {
    formats::mtl_format_to_cstr_bytes(mtl_format, is_mac_build).as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_channels(
    mtl_format: u32,
    is_mac_build: bool,
) -> u32 {
    formats::mtl_format_channels(mtl_format, is_mac_build)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_bytes_per_block(
    mtl_format: u32,
    is_mac_build: bool,
) -> usize {
    formats::mtl_format_bytes_per_block(mtl_format, is_mac_build)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_to_compression_type(
    mtl_format: u32,
    is_mac_build: bool,
) -> u32 {
    formats::mtl_format_to_compression_type(mtl_format, is_mac_build) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_stencil_bits(mtl_format: u32) -> i32 {
    formats::mtl_format_stencil_bits(mtl_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_is_srgb(mtl_format: u32) -> bool {
    formats::mtl_format_is_srgb(mtl_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_is_bgra8(mtl_format: u32) -> bool {
    formats::mtl_format_is_bgra8(mtl_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_desc(
    mtl_format: u32,
    is_mac_build: bool,
) -> MtlSharedColorFormatDesc {
    let d = formats::mtl_format_desc(mtl_format, is_mac_build);
    MtlSharedColorFormatDesc {
        r_bits: d.r_bits,
        g_bits: d.g_bits,
        b_bits: d.b_bits,
        a_bits: d.a_bits,
        gray_bits: d.gray_bits,
        encoding: d.encoding as u32,
        valid: d.is_valid(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_format_index(mtl_format: u32, is_mac_build: bool) -> i32 {
    match formats::format_index(mtl_format, is_mac_build) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

// ============================================================================
// 2. Shared Metal Memory Allocator (`MtlMemoryAllocatorImpl.mm`)
// ============================================================================

pub struct MtlSharedMemoryAllocator(MtlMemoryAllocatorState);

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedTextureAllocReq {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub array_length: u32,
    pub pixel_format: u32,
    pub usage: u32,
    pub storage_mode: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedAllocPlan {
    pub alloc_id: u64,
    pub strategy: u32,
    pub estimated_bytes: usize,
}

impl From<MtlAllocPlan> for MtlSharedAllocPlan {
    fn from(p: MtlAllocPlan) -> Self {
        Self {
            alloc_id: p.alloc_id,
            strategy: p.strategy as u32,
            estimated_bytes: p.estimated_bytes,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_allocator_create() -> *mut MtlSharedMemoryAllocator {
    Box::into_raw(Box::new(MtlSharedMemoryAllocator(
        MtlMemoryAllocatorState::new(),
    )))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mtl_shared_allocator_destroy(
    alloc: *mut MtlSharedMemoryAllocator,
) {
    if !alloc.is_null() {
        drop(Box::from_raw(alloc));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mtl_shared_allocator_plan_buffer(
    alloc: *mut MtlSharedMemoryAllocator,
    length: usize,
    resource_options: u64,
) -> MtlSharedAllocPlan {
    if alloc.is_null() {
        return MtlSharedAllocPlan::default();
    }
    let state = &mut (*alloc).0;
    state
        .plan_buffer_alloc(MtlBufferAllocRequest {
            length,
            resource_options,
        })
        .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mtl_shared_allocator_plan_texture(
    alloc: *mut MtlSharedMemoryAllocator,
    req: *const MtlSharedTextureAllocReq,
    is_mac_build: bool,
) -> MtlSharedAllocPlan {
    if alloc.is_null() || req.is_null() {
        return MtlSharedAllocPlan::default();
    }
    let state = &mut (*alloc).0;
    let r = &*req;
    state
        .plan_texture_alloc(
            MtlTextureAllocRequest {
                width: r.width,
                height: r.height,
                depth: r.depth,
                mip_level_count: r.mip_level_count,
                sample_count: r.sample_count,
                array_length: r.array_length,
                pixel_format: r.pixel_format,
                usage: r.usage,
                storage_mode: r.storage_mode,
            },
            is_mac_build,
        )
        .into()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mtl_shared_allocator_free_alloc(
    alloc: *mut MtlSharedMemoryAllocator,
    alloc_id: u64,
) -> bool {
    if alloc.is_null() {
        return false;
    }
    (*alloc).0.free_alloc(alloc_id)
}

// ============================================================================
// 3. Ganesh Metal Caps (`GrMtlCaps.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedDeviceProbe {
    pub family_mask: u32,
    pub sample_count_mask: u32,
    pub is_intel_name: bool,
    pub legacy_feature_set_matched: bool,
    pub legacy_is_apple: bool,
    pub legacy_group: i32,
    pub is_mac_build: bool,
    pub avail_macos_10_11_ios_9: bool,
    pub avail_macos_10_12: bool,
    pub avail_macos_10_12_ios_11: bool,
    pub avail_macos_10_13_ios_11: bool,
    pub avail_macos_10_14_ios_12: bool,
    pub avail_macos_10_15_ios_13: bool,
    pub avail_macos_11: bool,
    pub avail_macos_11_ios_8_tvos_9: bool,
    pub avail_ios_9_tvos_9: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedColorTypeInfo {
    pub color_type: u32,
    pub flags: u32,
    pub read_swizzle_key: u16,
    pub write_swizzle_key: u16,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedFormatInfo {
    pub mtl_format: u32,
    pub flags: u16,
    pub color_type_count: u16,
    pub color_type_infos: [MtlSharedColorTypeInfo; 3],
}

#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct MtlSharedCapsResolved {
    pub gpu_family: u32,
    pub family_group: i32,
    pub max_vertex_attributes: i32,
    pub perform_partial_clears_as_draws: bool,
    pub read_pixels_row_bytes_support: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub max_render_target_size: i32,
    pub max_preferred_render_target_size: i32,
    pub max_texture_size: i32,
    pub max_push_constants_size: usize,
    pub transfer_buffer_row_bytes_alignment: usize,
    pub transfer_from_buffer_to_buffer_alignment: usize,
    pub buffer_update_data_preserve_alignment: usize,
    pub buffers_are_initially_zero: bool,
    pub sample_counts: [i32; 4],
    pub sample_count_len: u32,
    pub clamp_to_border_support: bool,
    pub buffer_map_threshold: usize,
    pub oversized_stencil_support: bool,
    pub npot_texture_tile_support: bool,
    pub mipmap_support: bool,
    pub aniso_support: bool,
    pub reuse_scratch_textures: bool,
    pub transfer_from_buffer_to_texture_support: bool,
    pub transfer_from_surface_to_buffer_support: bool,
    pub transfer_from_buffer_to_buffer_support: bool,
    pub texture_barrier_support: bool,
    pub sample_locations_support: bool,
    pub draw_instanced_support: bool,
    pub native_draw_indirect_support: bool,
    pub gpu_tracing_support: bool,
    pub semaphore_support: bool,
    pub backend_semaphore_support: bool,
    pub finished_proc_async_callback_support: bool,
    pub cross_context_texture_support: bool,
    pub half_float_vertex_attribute_support: bool,
    pub dynamic_state_array_geometry_processor_texture_support: bool,
    pub store_and_multisample_resolve_support: bool,
    pub prefer_discardable_msaa_attachment: bool,
    pub preferred_stencil_format: u32,

    pub shader_flat_interpolation_support: bool,
    pub shader_prefer_flat_interpolation: bool,
    pub shader_derivative_support: bool,
    pub shader_explicit_texture_lod_support: bool,
    pub shader_dual_source_blending_support: bool,
    pub shader_vector_clamp_min_max_support: bool,
    pub shader_dst_read_in_shader_support: bool,
    pub shader_integer_support: bool,
    pub shader_nonsquare_matrix_support: bool,
    pub shader_inverse_hyperbolic_support: bool,
    pub shader_vertex_id_support: bool,
    pub shader_infinity_support: bool,
    pub shader_nonconstant_array_index_support: bool,
    pub shader_float_is_32_bits: bool,
    pub shader_half_is_32_bits: bool,
    pub shader_max_fragment_samplers: i32,

    pub format_table_len: u32,
    pub format_table: [MtlSharedFormatInfo; 19],
    pub color_type_to_format: [u32; 37],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedIRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl From<MtlSharedIRect> for IRect {
    fn from(r: MtlSharedIRect) -> Self {
        Self {
            left: r.left,
            top: r.top,
            right: r.right,
            bottom: r.bottom,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedTransferColorType {
    pub color_type: u32,
    pub offset_alignment: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedDstCopyRestrictions {
    pub must_copy_whole_src: bool,
    pub rects_must_match: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedTestingCombo {
    pub color_type: u32,
    pub mtl_format: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedProgramDescHeader {
    pub words: [u32; 4],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mtl_shared_caps_resolve(
    probe: *const MtlSharedDeviceProbe,
    out: *mut MtlSharedCapsResolved,
) -> bool {
    if probe.is_null() || out.is_null() {
        return false;
    }
    let p = &*probe;
    let rust_probe = MtlDeviceProbe {
        family_mask: p.family_mask,
        sample_count_mask: p.sample_count_mask,
        is_intel_name: p.is_intel_name,
        legacy_feature_set_matched: p.legacy_feature_set_matched,
        legacy_is_apple: p.legacy_is_apple,
        legacy_group: p.legacy_group,
        os: MtlOsAvailability {
            is_mac_build: p.is_mac_build,
            avail_macos_10_11_ios_9: p.avail_macos_10_11_ios_9,
            avail_macos_10_12: p.avail_macos_10_12,
            avail_macos_10_12_ios_11: p.avail_macos_10_12_ios_11,
            avail_macos_10_13_ios_11: p.avail_macos_10_13_ios_11,
            avail_macos_10_14_ios_12: p.avail_macos_10_14_ios_12,
            avail_macos_10_15_ios_13: p.avail_macos_10_15_ios_13,
            avail_macos_11: p.avail_macos_11,
            avail_macos_11_ios_8_tvos_9: p.avail_macos_11_ios_8_tvos_9,
            avail_ios_9_tvos_9: p.avail_ios_9_tvos_9,
        },
    };
    let resolved = MtlCapsResolved::from_probe(&rust_probe);

    let mut format_table = [MtlSharedFormatInfo::default(); 19];
    for i in 0..resolved.format_table_len.min(19) {
        let src = &resolved.format_table[i];
        let mut ct_infos = [MtlSharedColorTypeInfo::default(); 3];
        for j in 0..src.color_type_count.min(3) {
            let c = &src.color_type_infos[j];
            ct_infos[j] = MtlSharedColorTypeInfo {
                color_type: c.color_type as u32,
                flags: c.flags,
                read_swizzle_key: c.read_swizzle.0,
                write_swizzle_key: c.write_swizzle.0,
            };
        }
        format_table[i] = MtlSharedFormatInfo {
            mtl_format: src.mtl_format,
            flags: src.flags,
            color_type_count: src.color_type_count as u16,
            color_type_infos: ct_infos,
        };
    }

    *out = MtlSharedCapsResolved {
        gpu_family: resolved.gpu_family as u32,
        family_group: resolved.family_group,
        max_vertex_attributes: resolved.max_vertex_attributes,
        perform_partial_clears_as_draws: resolved.perform_partial_clears_as_draws,
        read_pixels_row_bytes_support: resolved.read_pixels_row_bytes_support,
        write_pixels_row_bytes_support: resolved.write_pixels_row_bytes_support,
        transfer_pixels_to_row_bytes_support: resolved.transfer_pixels_to_row_bytes_support,
        max_render_target_size: resolved.max_render_target_size,
        max_preferred_render_target_size: resolved.max_preferred_render_target_size,
        max_texture_size: resolved.max_texture_size,
        max_push_constants_size: resolved.max_push_constants_size,
        transfer_buffer_row_bytes_alignment: resolved.transfer_buffer_row_bytes_alignment,
        transfer_from_buffer_to_buffer_alignment: resolved.transfer_from_buffer_to_buffer_alignment,
        buffer_update_data_preserve_alignment: resolved.buffer_update_data_preserve_alignment,
        buffers_are_initially_zero: resolved.buffers_are_initially_zero,
        sample_counts: resolved.sample_counts,
        sample_count_len: resolved.sample_count_len as u32,
        clamp_to_border_support: resolved.clamp_to_border_support,
        buffer_map_threshold: resolved.buffer_map_threshold,
        oversized_stencil_support: resolved.oversized_stencil_support,
        npot_texture_tile_support: resolved.npot_texture_tile_support,
        mipmap_support: resolved.mipmap_support,
        aniso_support: resolved.aniso_support,
        reuse_scratch_textures: resolved.reuse_scratch_textures,
        transfer_from_buffer_to_texture_support: resolved.transfer_from_buffer_to_texture_support,
        transfer_from_surface_to_buffer_support: resolved.transfer_from_surface_to_buffer_support,
        transfer_from_buffer_to_buffer_support: resolved.transfer_from_buffer_to_buffer_support,
        texture_barrier_support: resolved.texture_barrier_support,
        sample_locations_support: resolved.sample_locations_support,
        draw_instanced_support: resolved.draw_instanced_support,
        native_draw_indirect_support: resolved.native_draw_indirect_support,
        gpu_tracing_support: resolved.gpu_tracing_support,
        semaphore_support: resolved.semaphore_support,
        backend_semaphore_support: resolved.backend_semaphore_support,
        finished_proc_async_callback_support: resolved.finished_proc_async_callback_support,
        cross_context_texture_support: resolved.cross_context_texture_support,
        half_float_vertex_attribute_support: resolved.half_float_vertex_attribute_support,
        dynamic_state_array_geometry_processor_texture_support: resolved
            .dynamic_state_array_geometry_processor_texture_support,
        store_and_multisample_resolve_support: resolved.store_and_multisample_resolve_support,
        prefer_discardable_msaa_attachment: resolved.prefer_discardable_msaa_attachment,
        preferred_stencil_format: resolved.preferred_stencil_format,

        shader_flat_interpolation_support: resolved.shader_flat_interpolation_support,
        shader_prefer_flat_interpolation: resolved.shader_prefer_flat_interpolation,
        shader_derivative_support: resolved.shader_derivative_support,
        shader_explicit_texture_lod_support: resolved.shader_explicit_texture_lod_support,
        shader_dual_source_blending_support: resolved.shader_dual_source_blending_support,
        shader_vector_clamp_min_max_support: resolved.shader_vector_clamp_min_max_support,
        shader_dst_read_in_shader_support: resolved.shader_dst_read_in_shader_support,
        shader_integer_support: resolved.shader_integer_support,
        shader_nonsquare_matrix_support: resolved.shader_nonsquare_matrix_support,
        shader_inverse_hyperbolic_support: resolved.shader_inverse_hyperbolic_support,
        shader_vertex_id_support: resolved.shader_vertex_id_support,
        shader_infinity_support: resolved.shader_infinity_support,
        shader_nonconstant_array_index_support: resolved.shader_nonconstant_array_index_support,
        shader_float_is_32_bits: resolved.shader_float_is_32_bits,
        shader_half_is_32_bits: resolved.shader_half_is_32_bits,
        shader_max_fragment_samplers: resolved.shader_max_fragment_samplers,

        format_table_len: resolved.format_table_len as u32,
        format_table,
        color_type_to_format: resolved.color_type_to_format,
    };
    true
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_can_copy_as_blit(
    dst_format: u32,
    dst_sample_count: i32,
    src_format: u32,
    src_sample_count: i32,
    src_rect: MtlSharedIRect,
    dst_x: i32,
    dst_y: i32,
    are_dst_src_same_obj: bool,
) -> bool {
    caps::can_copy_as_blit(
        dst_format,
        dst_sample_count,
        src_format,
        src_sample_count,
        src_rect.into(),
        dst_x,
        dst_y,
        are_dst_src_same_obj,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_can_copy_as_resolve(
    dst_format: u32,
    dst_sample_count: i32,
    src_format: u32,
    src_sample_count: i32,
    src_is_render_target: bool,
    src_width: i32,
    src_height: i32,
    src_rect: MtlSharedIRect,
    dst_x: i32,
    dst_y: i32,
    are_dst_src_same_obj: bool,
) -> bool {
    caps::can_copy_as_resolve(
        dst_format,
        dst_sample_count,
        src_format,
        src_sample_count,
        src_is_render_target,
        src_width,
        src_height,
        src_rect.into(),
        dst_x,
        dst_y,
        are_dst_src_same_obj,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_can_copy_surface(
    dst_format: u32,
    dst_sample_count: i32,
    dst_rect: MtlSharedIRect,
    src_format: u32,
    src_sample_count: i32,
    src_is_render_target: bool,
    src_width: i32,
    src_height: i32,
    src_rect: MtlSharedIRect,
    are_dst_src_same_obj: bool,
) -> bool {
    caps::can_copy_surface(
        dst_format,
        dst_sample_count,
        dst_rect.into(),
        src_format,
        src_sample_count,
        src_is_render_target,
        src_width,
        src_height,
        src_rect.into(),
        are_dst_src_same_obj,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_surface_supports_write_pixels(
    is_render_target: bool,
    rt_num_samples: i32,
    is_texture: bool,
) -> bool {
    caps::surface_supports_write_pixels(is_render_target, rt_num_samples, is_texture)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_surface_supports_read_pixels(
    has_texture: bool,
    tex_mtl_format: u32,
    is_mac_build: bool,
    has_render_target: bool,
    rt_num_samples: i32,
    rt_has_resolve_attachment: bool,
) -> u32 {
    caps::surface_supports_read_pixels(
        has_texture,
        tex_mtl_format,
        is_mac_build,
        has_render_target,
        rt_num_samples,
        rt_has_resolve_attachment,
    ) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_dst_copy_restrictions(
    is_render_target_proxy: bool,
    num_samples: i32,
) -> MtlSharedDstCopyRestrictions {
    let r = caps::dst_copy_restrictions(is_render_target_proxy, num_samples);
    MtlSharedDstCopyRestrictions {
        must_copy_whole_src: r.must_copy_whole_src,
        rects_must_match: r.rects_must_match,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_render_target_supports_discardable_msaa(
    has_resolve_attachment: bool,
    resolve_framebuffer_only: bool,
    num_samples: i32,
    prefer_discardable_msaa_attachment: bool,
) -> bool {
    caps::render_target_supports_discardable_msaa(
        has_resolve_attachment,
        resolve_framebuffer_only,
        num_samples,
        prefer_discardable_msaa_attachment,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_format_from_compression_type(
    compression_type: u32,
    is_mac_build: bool,
    is_mac_gpu: bool,
    is_apple_gpu: bool,
    avail_macos_11: bool,
) -> u32 {
    let Some(ct) = TextureCompressionType::from_u32(compression_type) else {
        return types::mtl_pixel_format::INVALID;
    };
    match ct {
        TextureCompressionType::None | TextureCompressionType::Bc1Rgb8Unorm => {
            types::mtl_pixel_format::INVALID
        }
        TextureCompressionType::Etc2Rgb8Unorm => {
            if avail_macos_11 && is_apple_gpu {
                types::mtl_pixel_format::ETC2_RGB8
            } else {
                types::mtl_pixel_format::INVALID
            }
        }
        TextureCompressionType::Bc1Rgba8Unorm => {
            if is_mac_build && is_mac_gpu {
                types::mtl_pixel_format::BC1_RGBA
            } else {
                types::mtl_pixel_format::INVALID
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_supported_write_pixels(
    surface_ct: u32,
    format_has_ct: bool,
) -> MtlSharedTransferColorType {
    if !format_has_ct {
        return MtlSharedTransferColorType {
            color_type: GrColorType::Unknown as u32,
            offset_alignment: 0,
        };
    }
    let Some(ct) = GrColorType::from_u32(surface_ct) else {
        return MtlSharedTransferColorType {
            color_type: GrColorType::Unknown as u32,
            offset_alignment: 0,
        };
    };
    MtlSharedTransferColorType {
        color_type: ct as u32,
        offset_alignment: ct.bytes_per_pixel(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_supported_read_pixels(
    src_ct: u32,
    src_mtl_format: u32,
    is_mac_build: bool,
    format_has_ct: bool,
) -> MtlSharedTransferColorType {
    let compression = formats::mtl_format_to_compression_type(src_mtl_format, is_mac_build);
    if compression != TextureCompressionType::None {
        if !is_mac_build {
            return MtlSharedTransferColorType {
                color_type: GrColorType::Unknown as u32,
                offset_alignment: 0,
            };
        }
        let ct = if compression.is_opaque() {
            GrColorType::Rgb888x
        } else {
            GrColorType::Rgba8888
        };
        return MtlSharedTransferColorType {
            color_type: ct as u32,
            offset_alignment: 0,
        };
    }
    skia_rs_mtl_shared_caps_supported_write_pixels(src_ct, format_has_ct)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_program_desc_header(
    mtl_format: u32,
    num_samples: u32,
    needs_stencil: bool,
    preferred_stencil_format: u32,
    is_stencil_enabled: bool,
) -> MtlSharedProgramDescHeader {
    MtlSharedProgramDescHeader {
        words: caps::program_desc_mtl_header_words(
            mtl_format,
            num_samples,
            needs_stencil,
            preferred_stencil_format,
            is_stencil_enabled,
        ),
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_mtl_shared_caps_extract_stencil_format(
    words: *const u32,
    word_count: usize,
) -> u32 {
    if words.is_null() || word_count == 0 {
        return types::mtl_pixel_format::INVALID;
    }
    let s = slice::from_raw_parts(words, word_count);
    caps::extract_stencil_pixel_format_from_desc(s)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_testing_combinations_count(is_mac_build: bool) -> usize {
    formats::testing_combinations(is_mac_build).len()
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_testing_combination_at(
    is_mac_build: bool,
    index: usize,
) -> MtlSharedTestingCombo {
    let list = formats::testing_combinations(is_mac_build);
    if index < list.len() {
        let c = list[index];
        MtlSharedTestingCombo {
            color_type: c.color_type as u32,
            mtl_format: c.mtl_format,
        }
    } else {
        MtlSharedTestingCombo::default()
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_caps_gpu_family_json_name(gpu_family: u32) -> *const c_char {
    let fam = match gpu_family {
        0 => GaneshMtlGpuFamily::Apple,
        1 => GaneshMtlGpuFamily::Mac,
        _ => GaneshMtlGpuFamily::MacIntel,
    };
    fam.dump_json_cstr_bytes().as_ptr() as *const c_char
}

// ============================================================================
// 4. Ganesh Metal DepthStencil (`GrMtlDepthStencil.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedStencilFaceInput {
    pub test: u16,
    pub pass_op: u8,
    pub fail_op: u8,
    pub test_mask: u16,
    pub write_mask: u16,
}

impl From<MtlSharedStencilFaceInput> for StencilFaceInput {
    fn from(f: MtlSharedStencilFaceInput) -> Self {
        Self {
            test: f.test,
            pass_op: f.pass_op,
            fail_op: f.fail_op,
            test_mask: f.test_mask,
            write_mask: f.write_mask,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedDepthStencilKeyFace {
    pub read_mask: u32,
    pub write_mask: u32,
    pub ops: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedDepthStencilKey {
    pub front: MtlSharedDepthStencilKeyFace,
    pub back: MtlSharedDepthStencilKeyFace,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedStencilDescPlan {
    pub compare_function: u32,
    pub read_mask: u32,
    pub write_mask: u32,
    pub depth_stencil_pass_op: u32,
    pub stencil_failure_op: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedDepthStencilPlan {
    pub enabled: bool,
    pub two_sided: bool,
    pub front: MtlSharedStencilDescPlan,
    pub back: MtlSharedStencilDescPlan,
    pub key: MtlSharedDepthStencilKey,
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_depth_stencil_key(
    is_disabled: bool,
    is_two_sided: bool,
    front: MtlSharedStencilFaceInput,
    back: MtlSharedStencilFaceInput,
) -> MtlSharedDepthStencilKey {
    let k = depth_stencil::generate_depth_stencil_key(
        is_disabled,
        is_two_sided,
        front.into(),
        back.into(),
    );
    MtlSharedDepthStencilKey {
        front: MtlSharedDepthStencilKeyFace {
            read_mask: k.front.read_mask,
            write_mask: k.front.write_mask,
            ops: k.front.ops,
        },
        back: MtlSharedDepthStencilKeyFace {
            read_mask: k.back.read_mask,
            write_mask: k.back.write_mask,
            ops: k.back.ops,
        },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_depth_stencil_plan(
    is_disabled: bool,
    is_two_sided: bool,
    front: MtlSharedStencilFaceInput,
    back: MtlSharedStencilFaceInput,
) -> MtlSharedDepthStencilPlan {
    let p = depth_stencil::plan_depth_stencil(is_disabled, is_two_sided, front.into(), back.into());
    MtlSharedDepthStencilPlan {
        enabled: p.enabled,
        two_sided: p.two_sided,
        front: MtlSharedStencilDescPlan {
            compare_function: p.front.compare_function as u32,
            read_mask: p.front.read_mask,
            write_mask: p.front.write_mask,
            depth_stencil_pass_op: p.front.depth_stencil_pass_op as u32,
            stencil_failure_op: p.front.stencil_failure_op as u32,
        },
        back: MtlSharedStencilDescPlan {
            compare_function: p.back.compare_function as u32,
            read_mask: p.back.read_mask,
            write_mask: p.back.write_mask,
            depth_stencil_pass_op: p.back.depth_stencil_pass_op as u32,
            stencil_failure_op: p.back.stencil_failure_op as u32,
        },
        key: MtlSharedDepthStencilKey {
            front: MtlSharedDepthStencilKeyFace {
                read_mask: p.key.front.read_mask,
                write_mask: p.key.front.write_mask,
                ops: p.key.front.ops,
            },
            back: MtlSharedDepthStencilKeyFace {
                read_mask: p.key.back.read_mask,
                write_mask: p.key.back.write_mask,
                ops: p.key.back.ops,
            },
        },
    }
}

// ============================================================================
// 5. Ganesh Metal Sampler (`GrMtlSampler.mm`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedSamplerInput {
    pub wrap_x: u8,
    pub wrap_y: u8,
    pub filter: u8,
    pub mipmap_mode: u8,
    pub max_aniso: i32,
}

impl From<MtlSharedSamplerInput> for SamplerStateInput {
    fn from(s: MtlSharedSamplerInput) -> Self {
        Self {
            wrap_x: SamplerWrapMode::from_u8(s.wrap_x).unwrap_or(SamplerWrapMode::Clamp),
            wrap_y: SamplerWrapMode::from_u8(s.wrap_y).unwrap_or(SamplerWrapMode::Clamp),
            filter: SamplerFilter::from_u8(s.filter).unwrap_or(SamplerFilter::Nearest),
            mipmap_mode: SamplerMipmapMode::from_u8(s.mipmap_mode)
                .unwrap_or(SamplerMipmapMode::None),
            max_aniso: s.max_aniso,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedSamplerPlan {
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
    pub key: u32,
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_sampler_key(input: MtlSharedSamplerInput) -> u32 {
    sampler::generate_sampler_key(input.into())
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_sampler_plan(
    input: MtlSharedSamplerInput,
    clamp_to_border_supported: bool,
) -> MtlSharedSamplerPlan {
    let p = sampler::plan_sampler_descriptor(input.into(), clamp_to_border_supported);
    MtlSharedSamplerPlan {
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
        key: p.key,
    }
}

// ============================================================================
// 6. Ganesh Metal Resources (`Attachment`, `Buffer`, `Texture`, `TypesPriv`, `Util`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedAttachmentUsagePlan {
    pub attachment_usages: u32,
    pub mtl_texture_usage: u32,
    pub mtl_storage_mode: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedAttachmentDescPlan {
    pub texture_type: u32,
    pub pixel_format: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub array_length: u32,
    pub usage: u32,
    pub storage_mode: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedBufferAllocPlan {
    pub is_dynamic: bool,
    pub resource_options: u32,
    pub aligned_size: usize,
    pub should_allocate: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedBufferTransferPlan {
    pub prefix_remainder: usize,
    pub aligned_dst_offset: usize,
    pub transfer_size: usize,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedTextureSpec {
    pub format: u32,
    pub usage: u32,
    pub storage_mode: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedSurfaceInfo {
    pub sample_count: u32,
    pub level_count: u32,
    pub is_protected: bool,
    pub format: u32,
    pub usage: u32,
    pub storage_mode: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct MtlSharedShaderCompilePlan {
    pub language_version: u32,
    pub fast_math_enabled: bool,
    pub timeout_ns: u64,
    pub timeout_ms: u64,
    pub timeout_error_code: i32,
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_plan_stencil_attachment(
    avail_macos_10_11_ios_9: bool,
) -> MtlSharedAttachmentUsagePlan {
    let p = resources::plan_stencil_attachment(avail_macos_10_11_ios_9);
    MtlSharedAttachmentUsagePlan {
        attachment_usages: p.attachment_usages,
        mtl_texture_usage: p.mtl_texture_usage,
        mtl_storage_mode: p.mtl_storage_mode,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_plan_msaa_attachment(
    avail_macos_10_11_ios_9: bool,
) -> MtlSharedAttachmentUsagePlan {
    let p = resources::plan_msaa_attachment(avail_macos_10_11_ios_9);
    MtlSharedAttachmentUsagePlan {
        attachment_usages: p.attachment_usages,
        mtl_texture_usage: p.mtl_texture_usage,
        mtl_storage_mode: p.mtl_storage_mode,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_plan_texture_attachment(
    renderable: bool,
    avail_macos_10_11_ios_9: bool,
) -> MtlSharedAttachmentUsagePlan {
    let p = resources::plan_texture_attachment(renderable, avail_macos_10_11_ios_9);
    MtlSharedAttachmentUsagePlan {
        attachment_usages: p.attachment_usages,
        mtl_texture_usage: p.mtl_texture_usage,
        mtl_storage_mode: p.mtl_storage_mode,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_plan_attachment_desc(
    width: i32,
    height: i32,
    sample_cnt: i32,
    pixel_format: u32,
    mip_levels: u32,
    mtl_texture_usage: u32,
    mtl_storage_mode: u32,
) -> MtlSharedAttachmentDescPlan {
    let p = resources::plan_attachment_descriptor(
        width,
        height,
        sample_cnt,
        pixel_format,
        mip_levels,
        mtl_texture_usage,
        mtl_storage_mode,
    );
    MtlSharedAttachmentDescPlan {
        texture_type: p.texture_type as u32,
        pixel_format: p.pixel_format,
        width: p.width,
        height: p.height,
        depth: p.depth,
        mip_level_count: p.mip_level_count,
        sample_count: p.sample_count,
        array_length: p.array_length,
        usage: p.usage,
        storage_mode: p.storage_mode,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_attachment_debug_label(
    attachment_usages: u32,
    sample_cnt: i32,
) -> *const c_char {
    resources::attachment_debug_label_cstr_bytes(attachment_usages, sample_cnt).as_ptr()
        as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_plan_buffer_alloc(
    size: usize,
    access_pattern: u32,
    is_mac_build: bool,
    is_mac_gpu: bool,
    min_buffer_alignment: usize,
    avail_macos_10_11_ios_9: bool,
) -> MtlSharedBufferAllocPlan {
    let pat = match access_pattern {
        0 => GrAccessPattern::Dynamic,
        1 => GrAccessPattern::Static,
        _ => GrAccessPattern::Stream,
    };
    let p = resources::plan_buffer_alloc(
        size,
        pat,
        is_mac_build,
        is_mac_gpu,
        min_buffer_alignment,
        avail_macos_10_11_ios_9,
    );
    MtlSharedBufferAllocPlan {
        is_dynamic: p.is_dynamic,
        resource_options: p.resource_options,
        aligned_size: p.aligned_size,
        should_allocate: p.should_allocate,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_plan_static_buffer_update(
    offset: usize,
    size: usize,
    transfer_alignment: usize,
) -> MtlSharedBufferTransferPlan {
    let p = resources::plan_static_buffer_update(offset, size, transfer_alignment);
    MtlSharedBufferTransferPlan {
        prefix_remainder: p.prefix_remainder,
        aligned_dst_offset: p.aligned_dst_offset,
        transfer_size: p.transfer_size,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_should_notify_buffer_modified(
    is_dynamic: bool,
    is_mac_build: bool,
    is_mac_gpu: bool,
    written_size: usize,
) -> bool {
    resources::should_notify_buffer_modified(is_dynamic, is_mac_build, is_mac_gpu, written_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_buffer_type_debug_label(buffer_type: u32) -> *const c_char {
    let bt = GrGpuBufferType::from_u32(buffer_type).unwrap_or(GrGpuBufferType::Vertex);
    bt.debug_label_cstr_bytes().as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_wrapped_texture_mipmap_status(mip_level_count: u32) -> u32 {
    resources::wrapped_texture_mipmap_status(mip_level_count) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_wrapped_texture_rt_mipmap_status(mip_level_count: u32) -> u32 {
    resources::wrapped_texture_rt_mipmap_status(mip_level_count) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_texture_spec_to_surface_info(
    spec: MtlSharedTextureSpec,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> MtlSharedSurfaceInfo {
    let info = types::texture_spec_to_surface_info(
        MtlTextureSpec {
            format: spec.format,
            usage: spec.usage,
            storage_mode: spec.storage_mode,
        },
        sample_count,
        level_count,
        is_protected,
    );
    MtlSharedSurfaceInfo {
        sample_count: info.sample_count,
        level_count: info.level_count,
        is_protected: info.is_protected,
        format: info.format,
        usage: info.usage,
        storage_mode: info.storage_mode,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_plan_shader_compile() -> MtlSharedShaderCompilePlan {
    let p = resources::plan_shader_compile();
    MtlSharedShaderCompilePlan {
        language_version: p.language_version,
        fast_math_enabled: p.fast_math_enabled,
        timeout_ns: p.timeout_ns,
        timeout_ms: p.timeout_ms,
        timeout_error_code: p.timeout_error_code as i32,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_mtl_shared_error_domain() -> *const c_char {
    resources::MTL_ERROR_DOMAIN_CSTR.as_ptr() as *const c_char
}
