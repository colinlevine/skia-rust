//! C++/Rust FFI bindings for `skia-rs-ganesh-d3d-core` (`P6B.5`: 16 Ganesh Direct3D 12
//! core files: Caps, BackendSurface, BackendSemaphore, Attachment, Buffer, Texture,
//! TextureRenderTarget, TextureResource, CpuDescriptorManager, DescriptorHeap,
//! DescriptorTableManager, RootSignature, AMDMemoryAllocator, TypesMinimal, TypesPriv, Util).

use std::ffi::c_char;
use std::ptr;
use std::slice;

use skia_rs_ganesh_d3d_core::{
    caps::{
        self, D3dCapsDeviceInput, D3dCapsResolvedCore, D3dCapsState, TESTING_COMBINATIONS,
    },
    descriptors::{
        self, CpuDescriptorPoolState, CpuPoolAllocResult, GpuDescriptorTablePoolState,
        GpuTableAllocResult,
    },
    resource_state::{
        self, BufferCreationPlan, BufferMapPlan, ResourceTransitionPlan, Texture2dCreationPlan,
        TextureRenderTargetPlan,
    },
    root_signature::{self, DescriptorRangeSpec, RootParameterSpec, RootSignatureLayout},
    types::{
        self, BufferMapType, D3dTextureResourceInfoMeta, D3dTextureResourceSpec, GrAccessPattern,
        GrColorType, GrGpuBufferType, GrMipmapStatus, TextureCompressionType, DXGI_FORMATS,
        DXGI_FORMAT_UNKNOWN, GR_COLOR_TYPE_CNT, NUM_DXGI_FORMATS,
    },
};

// ============================================================================
// Owned UTF-16 buffer helper
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreUtf16Buf {
    pub ptr: *mut u16,
    pub len: usize,
    pub cap: usize,
}

impl GaneshD3dCoreUtf16Buf {
    fn from_vec(mut v: Vec<u16>) -> Self {
        let out = Self {
            ptr: v.as_mut_ptr(),
            len: v.len(),
            cap: v.capacity(),
        };
        std::mem::forget(v);
        out
    }

    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_free_utf16(buf: GaneshD3dCoreUtf16Buf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

// ============================================================================
// 1. DXGI / Util / TypesPriv / TypesMinimal / BackendSurface / BackendSemaphore
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreColorFormatDesc {
    pub r_bits: i32,
    pub g_bits: i32,
    pub b_bits: i32,
    pub a_bits: i32,
    pub gray_bits: i32,
    pub encoding: i32,
    pub is_valid: bool,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreTextureResourceSpec {
    pub format: u32,
    pub sample_quality_pattern: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreSurfaceInfo {
    pub sample_count: u32,
    pub level_count: u32,
    pub is_protected: bool,
    pub format: u32,
    pub sample_quality_pattern: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreTextureResourceMeta {
    pub resource_ptr: usize,
    pub resource_state: u32,
    pub format: u32,
    pub sample_count: u32,
    pub level_count: u32,
    pub sample_quality_pattern: u32,
    pub is_protected: bool,
}

impl From<GaneshD3dCoreTextureResourceMeta> for D3dTextureResourceInfoMeta {
    fn from(m: GaneshD3dCoreTextureResourceMeta) -> Self {
        Self {
            resource_ptr: m.resource_ptr,
            resource_state: m.resource_state,
            format: m.format,
            sample_count: m.sample_count,
            level_count: m.level_count,
            sample_quality_pattern: m.sample_quality_pattern,
            is_protected: m.is_protected,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_is_compressed(dxgi_format: u32) -> bool {
    types::dxgi_format_is_compressed(dxgi_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_is_srgb(dxgi_format: u32) -> bool {
    types::dxgi_format_is_srgb(dxgi_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_compression_type(dxgi_format: u32) -> i32 {
    types::dxgi_format_compression_type(dxgi_format) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_channels(dxgi_format: u32) -> u32 {
    types::dxgi_format_channels(dxgi_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_bytes_per_block(dxgi_format: u32) -> usize {
    types::dxgi_format_bytes_per_block(dxgi_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_stencil_bits(dxgi_format: u32) -> i32 {
    types::dxgi_format_stencil_bits(dxgi_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_color_desc(
    dxgi_format: u32,
) -> GaneshD3dCoreColorFormatDesc {
    let d = types::dxgi_format_color_desc(dxgi_format);
    GaneshD3dCoreColorFormatDesc {
        r_bits: d.r_bits,
        g_bits: d.g_bits,
        b_bits: d.b_bits,
        a_bits: d.a_bits,
        gray_bits: d.gray_bits,
        encoding: d.encoding as i32,
        is_valid: d.is_valid,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_name(
    dxgi_format: u32,
    out_len: *mut usize,
) -> *const c_char {
    let s = types::dxgi_format_name(dxgi_format);
    if !out_len.is_null() {
        unsafe {
            *out_len = s.len();
        }
    }
    s.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_index(dxgi_format: u32) -> i32 {
    match types::dxgi_format_index(dxgi_format) {
        Some(idx) => idx as i32,
        None => -1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_dxgi_format_at(index: usize) -> u32 {
    DXGI_FORMATS.get(index).copied().unwrap_or(DXGI_FORMAT_UNKNOWN)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_spec_to_surface_info(
    spec: GaneshD3dCoreTextureResourceSpec,
    sample_count: u32,
    level_count: u32,
    is_protected: bool,
) -> GaneshD3dCoreSurfaceInfo {
    let info = types::texture_resource_spec_to_surface_info(
        D3dTextureResourceSpec {
            format: spec.format,
            sample_quality_pattern: spec.sample_quality_pattern,
        },
        sample_count,
        level_count,
        is_protected,
    );
    GaneshD3dCoreSurfaceInfo {
        sample_count: info.sample_count,
        level_count: info.level_count,
        is_protected: info.is_protected,
        format: info.format,
        sample_quality_pattern: info.sample_quality_pattern,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_backend_surface_equals(
    a: GaneshD3dCoreTextureResourceMeta,
    b: GaneshD3dCoreTextureResourceMeta,
    same_state_object: bool,
) -> bool {
    D3dTextureResourceInfoMeta::from(a)
        .equals_backend_surface(D3dTextureResourceInfoMeta::from(b), same_state_object)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_backend_texture_is_mipmapped(level_count: u32) -> bool {
    level_count > 1
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_backend_rt_sample_count(sample_count: u32) -> u32 {
    if sample_count > 1 {
        sample_count
    } else {
        1
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_utf8_to_utf16(
    utf8_ptr: *const u8,
    utf8_len: usize,
) -> GaneshD3dCoreUtf16Buf {
    if utf8_ptr.is_null() || utf8_len == 0 {
        return GaneshD3dCoreUtf16Buf::empty();
    }
    let bytes = slice::from_raw_parts(utf8_ptr, utf8_len);
    GaneshD3dCoreUtf16Buf::from_vec(types::utf8_bytes_to_utf16(bytes))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_format_skia_label_utf16(
    utf8_ptr: *const u8,
    utf8_len: usize,
) -> GaneshD3dCoreUtf16Buf {
    if utf8_ptr.is_null() || utf8_len == 0 {
        return GaneshD3dCoreUtf16Buf::empty();
    }
    let bytes = slice::from_raw_parts(utf8_ptr, utf8_len);
    GaneshD3dCoreUtf16Buf::from_vec(types::format_skia_d3d_label_utf16(bytes))
}

// ============================================================================
// 2. GrD3DCaps (`GrD3DCaps.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreCapsDeviceInput {
    pub max_feature_level: u32,
    pub vendor_id: u32,
    pub resource_binding_tier: u32,
    pub conservative_rasterization_tier: u32,
    pub min_precision_support: u32,
    pub standard_swizzle_64kb_supported: bool,
    pub programmable_sample_positions_tier: u32,
    pub disable_driver_correctness_workarounds: bool,
}

impl From<GaneshD3dCoreCapsDeviceInput> for D3dCapsDeviceInput {
    fn from(v: GaneshD3dCoreCapsDeviceInput) -> Self {
        Self {
            max_feature_level: v.max_feature_level,
            vendor_id: v.vendor_id,
            resource_binding_tier: v.resource_binding_tier,
            conservative_rasterization_tier: v.conservative_rasterization_tier,
            min_precision_support: v.min_precision_support,
            standard_swizzle_64kb_supported: v.standard_swizzle_64kb_supported,
            programmable_sample_positions_tier: v.programmable_sample_positions_tier,
            disable_driver_correctness_workarounds: v.disable_driver_correctness_workarounds,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreCapsResolvedCore {
    pub npot_texture_tile_support: bool,
    pub mipmap_support: bool,
    pub aniso_support: bool,
    pub reuse_scratch_textures: bool,
    pub gpu_tracing_support: bool,
    pub oversized_stencil_support: bool,
    pub draw_instanced_support: bool,
    pub native_draw_indirect_support: bool,
    pub semaphore_support: bool,
    pub backend_semaphore_support: bool,
    pub finished_proc_async_callback_support: bool,
    pub cross_context_texture_support: bool,
    pub half_float_vertex_attribute_support: bool,
    pub read_pixels_row_bytes_support: bool,
    pub write_pixels_row_bytes_support: bool,
    pub transfer_pixels_to_row_bytes_support: bool,
    pub transfer_from_buffer_to_texture_support: bool,
    pub transfer_from_surface_to_buffer_support: bool,
    pub transfer_from_buffer_to_buffer_support: bool,
    pub max_render_target_size: i32,
    pub max_preferred_render_target_size: i32,
    pub max_texture_size: i32,
    pub transfer_buffer_row_bytes_alignment: usize,
    pub dynamic_state_array_gp_texture_support: bool,
    pub max_vertex_attributes: i32,
    pub sample_locations_support: bool,
    pub conservative_raster_support: bool,
    pub wireframe_support: bool,
    pub buffer_map_threshold: usize,
    pub map_buffer_flags: u32,
    pub two_sided_stencil_refs_and_masks_must_match: bool,
    pub max_per_stage_srv: i32,
    pub max_per_stage_uav: i32,
    pub standard_swizzle_layout_support: bool,
    pub resolve_subresource_region_support: bool,
    pub flat_interpolation_support: bool,
    pub prefer_flat_interpolation: bool,
    pub sample_mask_support: bool,
    pub shader_derivative_support: bool,
    pub explicit_texture_lod_support: bool,
    pub dual_source_blending_support: bool,
    pub integer_support: bool,
    pub nonsquare_matrix_support: bool,
    pub inverse_hyperbolic_support: bool,
    pub vertex_id_support: bool,
    pub infinity_support: bool,
    pub nonconstant_array_index_support: bool,
    pub bit_manipulation_support: bool,
    pub float_is_32_bits: bool,
    pub half_is_32_bits: bool,
    pub max_fragment_samplers: i32,
}

impl From<D3dCapsResolvedCore> for GaneshD3dCoreCapsResolvedCore {
    fn from(c: D3dCapsResolvedCore) -> Self {
        Self {
            npot_texture_tile_support: c.npot_texture_tile_support,
            mipmap_support: c.mipmap_support,
            aniso_support: c.aniso_support,
            reuse_scratch_textures: c.reuse_scratch_textures,
            gpu_tracing_support: c.gpu_tracing_support,
            oversized_stencil_support: c.oversized_stencil_support,
            draw_instanced_support: c.draw_instanced_support,
            native_draw_indirect_support: c.native_draw_indirect_support,
            semaphore_support: c.semaphore_support,
            backend_semaphore_support: c.backend_semaphore_support,
            finished_proc_async_callback_support: c.finished_proc_async_callback_support,
            cross_context_texture_support: c.cross_context_texture_support,
            half_float_vertex_attribute_support: c.half_float_vertex_attribute_support,
            read_pixels_row_bytes_support: c.read_pixels_row_bytes_support,
            write_pixels_row_bytes_support: c.write_pixels_row_bytes_support,
            transfer_pixels_to_row_bytes_support: c.transfer_pixels_to_row_bytes_support,
            transfer_from_buffer_to_texture_support: c.transfer_from_buffer_to_texture_support,
            transfer_from_surface_to_buffer_support: c.transfer_from_surface_to_buffer_support,
            transfer_from_buffer_to_buffer_support: c.transfer_from_buffer_to_buffer_support,
            max_render_target_size: c.max_render_target_size,
            max_preferred_render_target_size: c.max_preferred_render_target_size,
            max_texture_size: c.max_texture_size,
            transfer_buffer_row_bytes_alignment: c.transfer_buffer_row_bytes_alignment,
            dynamic_state_array_gp_texture_support: c.dynamic_state_array_gp_texture_support,
            max_vertex_attributes: c.max_vertex_attributes,
            sample_locations_support: c.sample_locations_support,
            conservative_raster_support: c.conservative_raster_support,
            wireframe_support: c.wireframe_support,
            buffer_map_threshold: c.buffer_map_threshold,
            map_buffer_flags: c.map_buffer_flags,
            two_sided_stencil_refs_and_masks_must_match: c
                .two_sided_stencil_refs_and_masks_must_match,
            max_per_stage_srv: c.max_per_stage_srv,
            max_per_stage_uav: c.max_per_stage_uav,
            standard_swizzle_layout_support: c.standard_swizzle_layout_support,
            resolve_subresource_region_support: c.resolve_subresource_region_support,
            flat_interpolation_support: c.flat_interpolation_support,
            prefer_flat_interpolation: c.prefer_flat_interpolation,
            sample_mask_support: c.sample_mask_support,
            shader_derivative_support: c.shader_derivative_support,
            explicit_texture_lod_support: c.explicit_texture_lod_support,
            dual_source_blending_support: c.dual_source_blending_support,
            integer_support: c.integer_support,
            nonsquare_matrix_support: c.nonsquare_matrix_support,
            inverse_hyperbolic_support: c.inverse_hyperbolic_support,
            vertex_id_support: c.vertex_id_support,
            infinity_support: c.infinity_support,
            nonconstant_array_index_support: c.nonconstant_array_index_support,
            bit_manipulation_support: c.bit_manipulation_support,
            float_is_32_bits: c.float_is_32_bits,
            half_is_32_bits: c.half_is_32_bits,
            max_fragment_samplers: c.max_fragment_samplers,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreColorTypeInfo {
    pub color_type: i32,
    pub flags: u32,
    pub read_swizzle: u16,
    pub write_swizzle: u16,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreFormatColorTypeQuery {
    pub format_color_type: i32,
    pub count: u32,
    pub entries: [GaneshD3dCoreColorTypeInfo; 4],
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreSupportedTransfer {
    pub color_type: i32,
    pub offset_alignment: usize,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreTestingCombination {
    pub color_type: i32,
    pub dxgi_format: u32,
}

/// Opaque Rust-owned handle wrapping `D3dCapsState` for initialization and Wave 5 (`P6B.6`) reuse.
pub struct GaneshD3dCoreCapsState {
    inner: D3dCapsState,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_caps_state_create(
    device_input: *const GaneshD3dCoreCapsDeviceInput,
    format_support1: *const u32,
    sample_count_masks: *const u8,
    d24_s8_supported: bool,
) -> *mut GaneshD3dCoreCapsState {
    let input = if device_input.is_null() {
        D3dCapsDeviceInput::default()
    } else {
        (*device_input).into()
    };
    let mut sup = [0u32; NUM_DXGI_FORMATS];
    if !format_support1.is_null() {
        sup.copy_from_slice(slice::from_raw_parts(format_support1, NUM_DXGI_FORMATS));
    }
    let mut masks = [0u8; NUM_DXGI_FORMATS];
    if !sample_count_masks.is_null() {
        masks.copy_from_slice(slice::from_raw_parts(sample_count_masks, NUM_DXGI_FORMATS));
    }
    Box::into_raw(Box::new(GaneshD3dCoreCapsState {
        inner: D3dCapsState::new(&input, &sup, &masks, d24_s8_supported),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_caps_state_destroy(
    state: *mut GaneshD3dCoreCapsState,
) {
    if !state.is_null() {
        drop(Box::from_raw(state));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_caps_state_color_type_table(
    state: *const GaneshD3dCoreCapsState,
    out_formats: *mut u32,
    count: usize,
) {
    let Some(s) = state.as_ref() else {
        return;
    };
    if out_formats.is_null() {
        return;
    }
    let n = count.min(GR_COLOR_TYPE_CNT);
    let dst = slice::from_raw_parts_mut(out_formats, n);
    dst.copy_from_slice(&s.inner.color_type_to_format[..n]);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_caps_resolve_core(
    device_input: *const GaneshD3dCoreCapsDeviceInput,
) -> GaneshD3dCoreCapsResolvedCore {
    let input = if device_input.is_null() {
        D3dCapsDeviceInput::default()
    } else {
        (*device_input).into()
    };
    caps::resolve_caps_core(&input).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_init_format_flags(support1: u32) -> u16 {
    caps::init_format_flags(support1)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_format_supports_depth_stencil(
    support1: u32,
) -> bool {
    caps::format_supports_depth_stencil(support1)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_select_preferred_stencil(
    d24_s8_supported: bool,
) -> u32 {
    caps::select_preferred_stencil_format(d24_s8_supported)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_format_color_types(
    dxgi_format: u32,
    is_texturable: bool,
) -> GaneshD3dCoreFormatColorTypeQuery {
    let (format_ct, list) = caps::format_static_color_types(dxgi_format);
    let mut out = GaneshD3dCoreFormatColorTypeQuery {
        format_color_type: format_ct as i32,
        count: 0,
        entries: [GaneshD3dCoreColorTypeInfo {
            color_type: 0,
            flags: 0,
            read_swizzle: types::SWIZZLE_RGBA,
            write_swizzle: types::SWIZZLE_RGBA,
        }; 4],
    };
    if is_texturable {
        let n = list.len().min(4);
        out.count = n as u32;
        for (i, item) in list.iter().take(n).enumerate() {
            out.entries[i] = GaneshD3dCoreColorTypeInfo {
                color_type: item.color_type as i32,
                flags: item.flags,
                read_swizzle: item.read_swizzle,
                write_swizzle: item.write_swizzle,
            };
        }
    }
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_caps_resolve_rt_sample_count(
    requested_count: i32,
    sample_counts: *const i32,
    sample_count_len: usize,
) -> i32 {
    let slice = if sample_counts.is_null() || sample_count_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(sample_counts, sample_count_len)
    };
    caps::resolve_rt_sample_count(requested_count, slice)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_caps_max_rt_sample_count(
    sample_counts: *const i32,
    sample_count_len: usize,
) -> i32 {
    let slice = if sample_counts.is_null() || sample_count_len == 0 {
        &[]
    } else {
        slice::from_raw_parts(sample_counts, sample_count_len)
    };
    caps::max_rt_sample_count(slice)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_can_copy_texture(
    dst_format: u32,
    dst_sample_cnt: i32,
    src_format: u32,
    src_sample_cnt: i32,
) -> bool {
    caps::can_copy_texture(dst_format, dst_sample_cnt, src_format, src_sample_cnt)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_can_copy_as_resolve(
    dst_format: u32,
    dst_sample_cnt: i32,
    src_format: u32,
    src_sample_cnt: i32,
) -> bool {
    caps::can_copy_as_resolve(dst_format, dst_sample_cnt, src_format, src_sample_cnt)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_can_copy_surface(
    dst_w: i32,
    dst_h: i32,
    src_w: i32,
    src_h: i32,
    src_protected: bool,
    dst_protected: bool,
    dst_format: u32,
    dst_sample_cnt: i32,
    src_format: u32,
    src_sample_cnt: i32,
) -> bool {
    caps::can_copy_surface(
        dst_w,
        dst_h,
        src_w,
        src_h,
        src_protected,
        dst_protected,
        dst_format,
        dst_sample_cnt,
        src_format,
        src_sample_cnt,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_supported_write_pixels(
    surface_color_type: i32,
    dxgi_format: u32,
    is_compatible: bool,
) -> GaneshD3dCoreSupportedTransfer {
    let (ct, align) = caps::supported_write_pixels_for_format(
        GrColorType::from_i32(surface_color_type),
        dxgi_format,
        is_compatible,
    );
    GaneshD3dCoreSupportedTransfer {
        color_type: ct as i32,
        offset_alignment: align,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_supported_read_pixels(
    src_color_type: i32,
    dxgi_format: u32,
    is_compatible: bool,
) -> GaneshD3dCoreSupportedTransfer {
    let (ct, align) = caps::supported_read_pixels_for_format(
        GrColorType::from_i32(src_color_type),
        dxgi_format,
        is_compatible,
    );
    GaneshD3dCoreSupportedTransfer {
        color_type: ct as i32,
        offset_alignment: align,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_surface_supports_read_pixels(
    is_protected: bool,
    is_texture: bool,
    texture_dxgi_format: u32,
    is_render_target: bool,
    rt_num_samples: i32,
) -> i32 {
    caps::surface_supports_read_pixels(
        is_protected,
        is_texture,
        texture_dxgi_format,
        is_render_target,
        rt_num_samples,
    ) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_surface_supports_write_pixels(
    is_render_target: bool,
    rt_num_samples: i32,
    is_texture: bool,
) -> bool {
    caps::surface_supports_write_pixels(is_render_target, rt_num_samples, is_texture)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_format_from_compression(
    compression_type: i32,
    bc1_texturable: bool,
) -> u32 {
    match TextureCompressionType::from_i32(compression_type) {
        TextureCompressionType::Bc1Rgba8Unorm if bc1_texturable => types::DXGI_FORMAT_BC1_UNORM,
        _ => DXGI_FORMAT_UNKNOWN,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_compute_format_key(dxgi_format: u32) -> u64 {
    caps::compute_format_key(dxgi_format)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_testing_combinations_count() -> usize {
    TESTING_COMBINATIONS.len()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_caps_testing_combination_at(
    index: usize,
) -> GaneshD3dCoreTestingCombination {
    match TESTING_COMBINATIONS.get(index) {
        Some(&(ct, fmt)) => GaneshD3dCoreTestingCombination {
            color_type: ct as i32,
            dxgi_format: fmt,
        },
        None => GaneshD3dCoreTestingCombination {
            color_type: GrColorType::Unknown as i32,
            dxgi_format: DXGI_FORMAT_UNKNOWN,
        },
    }
}

// ============================================================================
// 3. Resource transitions, Buffer, Attachment, Texture, TextureRT, D3D12MA
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreTransitionPlan {
    pub needs_barrier: bool,
    pub state_before: u32,
    pub state_after: u32,
    pub subresource: u32,
}

impl From<ResourceTransitionPlan> for GaneshD3dCoreTransitionPlan {
    fn from(p: ResourceTransitionPlan) -> Self {
        Self {
            needs_barrier: p.needs_barrier,
            state_before: p.state_before,
            state_after: p.state_after,
            subresource: p.subresource,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreBufferCreationPlan {
    pub heap_type: u32,
    pub initial_state: u32,
    pub dimension: u32,
    pub alignment: u64,
    pub width: u64,
    pub height: u32,
    pub depth_or_array_size: u16,
    pub mip_levels: u16,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub layout: u32,
    pub flags: u32,
}

impl From<BufferCreationPlan> for GaneshD3dCoreBufferCreationPlan {
    fn from(p: BufferCreationPlan) -> Self {
        Self {
            heap_type: p.heap_type,
            initial_state: p.initial_state,
            dimension: p.dimension,
            alignment: p.alignment,
            width: p.width,
            height: p.height,
            depth_or_array_size: p.depth_or_array_size,
            mip_levels: p.mip_levels,
            format: p.format,
            sample_count: p.sample_count,
            sample_quality: p.sample_quality,
            layout: p.layout,
            flags: p.flags,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreBufferMapPlan {
    pub allow_operation: bool,
    pub use_staging: bool,
    pub range_begin: usize,
    pub range_end: usize,
}

impl From<BufferMapPlan> for GaneshD3dCoreBufferMapPlan {
    fn from(p: BufferMapPlan) -> Self {
        Self {
            allow_operation: p.allow_operation,
            use_staging: p.use_staging,
            range_begin: p.range_begin,
            range_end: p.range_end,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreTexture2dPlan {
    pub dimension: u32,
    pub alignment: u64,
    pub width: u64,
    pub height: u32,
    pub depth_or_array_size: u16,
    pub mip_levels: u16,
    pub format: u32,
    pub sample_count: u32,
    pub sample_quality: u32,
    pub layout: u32,
    pub flags: u32,
    pub initial_state: u32,
    pub clear_color: [f32; 4],
    pub clear_depth: f32,
    pub clear_stencil: u8,
}

impl From<Texture2dCreationPlan> for GaneshD3dCoreTexture2dPlan {
    fn from(p: Texture2dCreationPlan) -> Self {
        Self {
            dimension: p.dimension,
            alignment: p.alignment,
            width: p.width,
            height: p.height,
            depth_or_array_size: p.depth_or_array_size,
            mip_levels: p.mip_levels,
            format: p.format,
            sample_count: p.sample_count,
            sample_quality: p.sample_quality,
            layout: p.layout,
            flags: p.flags,
            initial_state: p.initial_state,
            clear_color: p.clear_color,
            clear_depth: p.clear_depth,
            clear_stencil: p.clear_stencil,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreTextureRtPlan {
    pub initial_state: u32,
    pub needs_msaa: bool,
    pub mipmap_status: i32,
    pub clear_color: [f32; 4],
    pub msaa_clear_color: [f32; 4],
}

impl From<TextureRenderTargetPlan> for GaneshD3dCoreTextureRtPlan {
    fn from(p: TextureRenderTargetPlan) -> Self {
        Self {
            initial_state: p.initial_state,
            needs_msaa: p.needs_msaa,
            mipmap_status: p.mipmap_status as i32,
            clear_color: p.clear_color,
            msaa_clear_color: p.msaa_clear_color,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_texture_transition(
    current_state: u32,
    new_state: u32,
    subresource: u32,
) -> GaneshD3dCoreTransitionPlan {
    resource_state::plan_texture_state_transition(current_state, new_state, subresource).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_buffer_transition(
    current_state: u32,
    new_state: u32,
) -> GaneshD3dCoreTransitionPlan {
    resource_state::plan_buffer_state_transition(current_state, new_state).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_buffer_creation(
    size: u64,
    intended_type: i32,
    access_pattern: i32,
) -> GaneshD3dCoreBufferCreationPlan {
    let buf_type = GrGpuBufferType::from_i32(intended_type).unwrap_or(GrGpuBufferType::Vertex);
    let access = GrAccessPattern::from_i32(access_pattern);
    resource_state::plan_buffer_creation(size, buf_type, access).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_buffer_map(
    access_pattern: i32,
    map_type: i32,
    offset: usize,
    size: usize,
) -> GaneshD3dCoreBufferMapPlan {
    resource_state::plan_buffer_map(
        GrAccessPattern::from_i32(access_pattern),
        BufferMapType::from_i32(map_type),
        offset,
        size,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_buffer_unmap(
    access_pattern: i32,
    map_type: i32,
    offset: usize,
    size: usize,
) -> GaneshD3dCoreBufferMapPlan {
    resource_state::plan_buffer_unmap(
        GrAccessPattern::from_i32(access_pattern),
        BufferMapType::from_i32(map_type),
        offset,
        size,
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_is_valid_buffer_type(intended_type: i32) -> bool {
    match GrGpuBufferType::from_i32(intended_type) {
        Some(t) => resource_state::is_valid_d3d_buffer_type(t),
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_validate_texture_init(
    width: u64,
    height: u32,
    mip_levels: u16,
    is_protected: bool,
) -> bool {
    resource_state::validate_texture_resource_init(width, height, mip_levels, is_protected)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_stencil_attachment(
    width: i32,
    height: i32,
    sample_cnt: i32,
    format: u32,
) -> GaneshD3dCoreTexture2dPlan {
    resource_state::plan_stencil_attachment(width, height, sample_cnt, format).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_msaa_texture(
    width: i32,
    height: i32,
    sample_cnt: i32,
    format: u32,
    clear_r: f32,
    clear_g: f32,
    clear_b: f32,
    clear_a: f32,
) -> GaneshD3dCoreTexture2dPlan {
    resource_state::plan_msaa_texture(
        width,
        height,
        sample_cnt,
        format,
        [clear_r, clear_g, clear_b, clear_a],
    )
    .into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_new_texture_rt(
    sample_cnt: i32,
    mipmap_status: i32,
) -> GaneshD3dCoreTextureRtPlan {
    let ms = match mipmap_status {
        1 => GrMipmapStatus::Dirty,
        2 => GrMipmapStatus::Valid,
        _ => GrMipmapStatus::NotAllocated,
    };
    resource_state::plan_new_texture_render_target(sample_cnt, ms).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_wrapped_texture_rt(
    level_count: u32,
    sample_cnt: i32,
) -> GaneshD3dCoreTextureRtPlan {
    resource_state::plan_wrapped_texture_render_target(level_count, sample_cnt).into()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_plan_wrapped_texture_mipmap(level_count: u32) -> i32 {
    resource_state::plan_wrapped_texture_mipmap_status(level_count) as i32
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_texture_rt_memory_samples(num_samples: i32) -> i32 {
    resource_state::compute_texture_rt_memory_samples(num_samples)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_d3d12ma_allocator_flags() -> u32 {
    resource_state::d3d12ma_default_allocator_flags()
}

// ============================================================================
// 4. Descriptors (`GrD3DDescriptorHeap`, `CpuDescriptorManager`, `TableManager`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreCbvDesc {
    pub buffer_location: u64,
    pub size_in_bytes: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreSrvTexture2dDesc {
    pub format: u32,
    pub view_dimension: u32,
    pub most_detailed_mip: u32,
    pub mip_levels: u32,
    pub shader_4_component_mapping: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreUavDescPlan {
    pub use_null_desc: bool,
    pub format: u32,
    pub view_dimension: u32,
    pub mip_slice: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreSamplerDesc {
    pub filter: u32,
    pub address_u: u32,
    pub address_v: u32,
    pub address_w: u32,
    pub mip_lod_bias: f32,
    pub max_anisotropy: u32,
    pub comparison_func: u32,
    pub border_color: [f32; 4],
    pub min_lod: f32,
    pub max_lod: f32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreCpuPoolGrowth {
    pub alloc_descriptors: u32,
    pub next_max_available: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreCpuSlotOut {
    pub allocated: bool,
    pub index: u32,
    pub cpu_ptr: usize,
    pub heap_id: u32,
    pub needed_descriptors: u32,
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreGpuTableAllocOut {
    pub allocated: bool,
    pub heap_id: u32,
    pub start_index: u32,
    pub was_unused: bool,
    pub needed_descriptors: u32,
}

pub struct GaneshD3dCoreCpuDescriptorPool {
    inner: CpuDescriptorPoolState,
}

pub struct GaneshD3dCoreGpuDescriptorTablePool {
    inner: GpuDescriptorTablePoolState,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_next_descriptor_heap_id() -> u32 {
    descriptors::next_descriptor_heap_unique_id()
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_cpu_handle_ptr(
    heap_start: usize,
    index: u32,
    increment_size: usize,
) -> usize {
    descriptors::cpu_handle_ptr(heap_start, index, increment_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_gpu_handle_ptr(
    heap_start: u64,
    index: u32,
    increment_size: usize,
) -> u64 {
    descriptors::gpu_handle_ptr(heap_start, index, increment_size)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_build_cbv_desc(
    buffer_gpu_va: u64,
    offset: usize,
    size: usize,
) -> GaneshD3dCoreCbvDesc {
    let d = descriptors::build_cbv_desc(buffer_gpu_va, offset, size);
    GaneshD3dCoreCbvDesc {
        buffer_location: d.buffer_location,
        size_in_bytes: d.size_in_bytes,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_build_srv_texture2d_desc(
    format: u32,
    most_detailed_mip: u32,
    mip_levels: u32,
) -> GaneshD3dCoreSrvTexture2dDesc {
    let d = descriptors::build_srv_texture2d_desc(format, most_detailed_mip, mip_levels);
    GaneshD3dCoreSrvTexture2dDesc {
        format: d.format,
        view_dimension: d.view_dimension,
        most_detailed_mip: d.most_detailed_mip,
        mip_levels: d.mip_levels,
        shader_4_component_mapping: d.shader_4_component_mapping,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_build_uav_desc_plan(
    dimension: u32,
    format: u32,
    mip_slice: u32,
) -> GaneshD3dCoreUavDescPlan {
    let d = descriptors::build_uav_desc_plan(dimension, format, mip_slice);
    GaneshD3dCoreUavDescPlan {
        use_null_desc: d.use_null_desc,
        format: d.format,
        view_dimension: d.view_dimension,
        mip_slice: d.mip_slice,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_build_sampler_desc(
    filter: u32,
    max_lod: f32,
    max_anisotropy: u32,
    address_u: u32,
    address_v: u32,
) -> GaneshD3dCoreSamplerDesc {
    let d = descriptors::build_sampler_desc(filter, max_lod, max_anisotropy, address_u, address_v);
    GaneshD3dCoreSamplerDesc {
        filter: d.filter,
        address_u: d.address_u,
        address_v: d.address_v,
        address_w: d.address_w,
        mip_lod_bias: d.mip_lod_bias,
        max_anisotropy: d.max_anisotropy,
        comparison_func: d.comparison_func,
        border_color: d.border_color,
        min_lod: d.min_lod,
        max_lod: d.max_lod,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_cpu_pool_initial_descriptors() -> u32 {
    descriptors::CPU_POOL_INITIAL_DESCRIPTORS
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_cpu_pool_next_growth(
    current_max_available: u32,
) -> GaneshD3dCoreCpuPoolGrowth {
    let (alloc_descriptors, next_max_available) =
        descriptors::cpu_pool_next_growth(current_max_available);
    GaneshD3dCoreCpuPoolGrowth {
        alloc_descriptors,
        next_max_available,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_gpu_table_pool_grow_count(current_count: u32) -> u32 {
    descriptors::gpu_table_pool_grow_count(current_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_gpu_table_pool_clamp_count(current_count: u32) -> u32 {
    descriptors::gpu_table_pool_clamp_count(current_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_gpu_table_pool_should_recycle(
    heap_descriptor_count: u32,
    current_descriptor_count: u32,
) -> bool {
    descriptors::gpu_table_pool_should_recycle(heap_descriptor_count, current_descriptor_count)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_cpu_pool_create(
    heap_type: u32,
) -> *mut GaneshD3dCoreCpuDescriptorPool {
    Box::into_raw(Box::new(GaneshD3dCoreCpuDescriptorPool {
        inner: CpuDescriptorPoolState::new(heap_type),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_cpu_pool_destroy(
    pool: *mut GaneshD3dCoreCpuDescriptorPool,
) {
    if !pool.is_null() {
        drop(Box::from_raw(pool));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_cpu_pool_try_allocate(
    pool: *mut GaneshD3dCoreCpuDescriptorPool,
) -> GaneshD3dCoreCpuSlotOut {
    let Some(p) = pool.as_mut() else {
        return GaneshD3dCoreCpuSlotOut {
            allocated: false,
            index: 0,
            cpu_ptr: 0,
            heap_id: 0,
            needed_descriptors: 0,
        };
    };
    match p.inner.try_allocate() {
        CpuPoolAllocResult::Allocated(slot) => GaneshD3dCoreCpuSlotOut {
            allocated: true,
            index: slot.index,
            cpu_ptr: slot.cpu_ptr,
            heap_id: slot.heap_id,
            needed_descriptors: 0,
        },
        CpuPoolAllocResult::NeedNewHeap { num_descriptors } => GaneshD3dCoreCpuSlotOut {
            allocated: false,
            index: 0,
            cpu_ptr: 0,
            heap_id: 0,
            needed_descriptors: num_descriptors,
        },
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_gpu_table_pool_create(
    heap_type: u32,
) -> *mut GaneshD3dCoreGpuDescriptorTablePool {
    Box::into_raw(Box::new(GaneshD3dCoreGpuDescriptorTablePool {
        inner: GpuDescriptorTablePoolState::new(heap_type),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_gpu_table_pool_destroy(
    pool: *mut GaneshD3dCoreGpuDescriptorTablePool,
) {
    if !pool.is_null() {
        drop(Box::from_raw(pool));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_gpu_table_pool_try_allocate(
    pool: *mut GaneshD3dCoreGpuDescriptorTablePool,
    count: u32,
) -> GaneshD3dCoreGpuTableAllocOut {
    let Some(p) = pool.as_mut() else {
        return GaneshD3dCoreGpuTableAllocOut {
            allocated: false,
            heap_id: 0,
            start_index: 0,
            was_unused: false,
            needed_descriptors: 0,
        };
    };
    match p.inner.try_allocate(count) {
        GpuTableAllocResult::Allocated {
            heap_id,
            start_index,
            was_unused,
        } => GaneshD3dCoreGpuTableAllocOut {
            allocated: true,
            heap_id,
            start_index,
            was_unused,
            needed_descriptors: 0,
        },
        GpuTableAllocResult::NeedNewHeap { descriptor_count } => GaneshD3dCoreGpuTableAllocOut {
            allocated: false,
            heap_id: 0,
            start_index: 0,
            was_unused: false,
            needed_descriptors: descriptor_count,
        },
    }
}

// ============================================================================
// 5. Root Signature (`GrD3DRootSignature.cpp`)
// ============================================================================

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreDescriptorRangeSpec {
    pub range_type: u32,
    pub num_descriptors: u32,
    pub base_shader_register: u32,
    pub register_space: u32,
    pub offset_in_descriptors_from_table_start: u32,
}

impl From<DescriptorRangeSpec> for GaneshD3dCoreDescriptorRangeSpec {
    fn from(r: DescriptorRangeSpec) -> Self {
        Self {
            range_type: r.range_type,
            num_descriptors: r.num_descriptors,
            base_shader_register: r.base_shader_register,
            register_space: r.register_space,
            offset_in_descriptors_from_table_start: r.offset_in_descriptors_from_table_start,
        }
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub struct GaneshD3dCoreRootParameterSpec {
    pub parameter_type: u32,
    pub shader_visibility: u32,
    pub cbv_shader_register: u32,
    pub cbv_register_space: u32,
    pub table_kind: u32,
    pub num_descriptor_ranges: u32,
}

impl From<RootParameterSpec> for GaneshD3dCoreRootParameterSpec {
    fn from(p: RootParameterSpec) -> Self {
        Self {
            parameter_type: p.parameter_type,
            shader_visibility: p.shader_visibility,
            cbv_shader_register: p.cbv_shader_register,
            cbv_register_space: p.cbv_register_space,
            table_kind: p.table_kind,
            num_descriptor_ranges: p.num_descriptor_ranges,
        }
    }
}

pub struct GaneshD3dCoreRootSignatureLayout {
    inner: RootSignatureLayout,
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_create(
    num_texture_samplers: i32,
    num_uavs: i32,
) -> *mut GaneshD3dCoreRootSignatureLayout {
    Box::into_raw(Box::new(GaneshD3dCoreRootSignatureLayout {
        inner: root_signature::build_root_signature_layout(num_texture_samplers, num_uavs),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_destroy(
    layout: *mut GaneshD3dCoreRootSignatureLayout,
) {
    if !layout.is_null() {
        drop(Box::from_raw(layout));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_param_count(
    layout: *const GaneshD3dCoreRootSignatureLayout,
) -> usize {
    layout.as_ref().map(|l| l.inner.parameters.len()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_param_at(
    layout: *const GaneshD3dCoreRootSignatureLayout,
    index: usize,
    out_param: *mut GaneshD3dCoreRootParameterSpec,
) -> bool {
    let (Some(l), false) = (layout.as_ref(), out_param.is_null()) else {
        return false;
    };
    let Some(&p) = l.inner.parameters.get(index) else {
        return false;
    };
    *out_param = p.into();
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_shader_view_range_count(
    layout: *const GaneshD3dCoreRootSignatureLayout,
) -> usize {
    layout
        .as_ref()
        .map(|l| l.inner.shader_view_ranges.len())
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_shader_view_range_at(
    layout: *const GaneshD3dCoreRootSignatureLayout,
    index: usize,
    out_range: *mut GaneshD3dCoreDescriptorRangeSpec,
) -> bool {
    let (Some(l), false) = (layout.as_ref(), out_range.is_null()) else {
        return false;
    };
    let Some(&r) = l.inner.shader_view_ranges.get(index) else {
        return false;
    };
    *out_range = r.into();
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_sampler_range_count(
    layout: *const GaneshD3dCoreRootSignatureLayout,
) -> usize {
    layout
        .as_ref()
        .map(|l| l.inner.sampler_ranges.len())
        .unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_sampler_range_at(
    layout: *const GaneshD3dCoreRootSignatureLayout,
    index: usize,
    out_range: *mut GaneshD3dCoreDescriptorRangeSpec,
) -> bool {
    let (Some(l), false) = (layout.as_ref(), out_range.is_null()) else {
        return false;
    };
    let Some(&r) = l.inner.sampler_ranges.get(index) else {
        return false;
    };
    *out_range = r.into();
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_ganesh_d3d_core_root_sig_layout_flags(
    layout: *const GaneshD3dCoreRootSignatureLayout,
) -> u32 {
    layout.as_ref().map(|l| l.inner.flags).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn skia_rs_ganesh_d3d_core_root_sig_is_compatible(
    stored_texture_samplers: i32,
    stored_uavs: i32,
    req_texture_samplers: i32,
    req_uavs: i32,
) -> bool {
    root_signature::root_signature_is_compatible(
        stored_texture_samplers,
        stored_uavs,
        req_texture_samplers,
        req_uavs,
    )
}
