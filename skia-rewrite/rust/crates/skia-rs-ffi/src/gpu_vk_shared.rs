//! C++/Rust FFI exports for Phase 4A Module P4.3 (`skia-rs-gpu-vk-shared`).
//!
//! Thin `extern "C"` wrappers delegating all logic to `#![forbid(unsafe_code)]`
//! crate `skia_rs_gpu_vk_shared`.

use core::ffi::{c_char, c_void, CStr};
use core::ptr;
use core::slice;

use skia_rs_gpu_vk_shared::extensions::{self, VulkanExtensionInfo, VulkanExtensions};
use skia_rs_gpu_vk_shared::interface::{self, VkInterfaceExtFlags, VK_PROC_SLOT_COUNT};
use skia_rs_gpu_vk_shared::memory;
use skia_rs_gpu_vk_shared::mutable_texture_state::VulkanMutableTextureState;
use skia_rs_gpu_vk_shared::preferred_features::{
    self, AppFeatureNode, AppNodeAction, DestructorWarnings, PreferredFeaturesBuildConfig,
    SavedExtSelections, SkiaOwnedFeatureBools, EXT_MEMBER_COUNT, FEATURE_MEMBER_COUNT,
};
use skia_rs_gpu_vk_shared::utils::{
    self, DriverVersion, ResolvedApiVersions, ResolvedYcbcrFlags, DEVICE_LOST_NO_EXT_MSG,
    DEVICE_LOST_UNKNOWN_ERROR_MSG,
};
use skia_rs_gpu_vk_shared::vk_types::{
    BufferUsage, VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR,
    VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME, VK_EXT_LOAD_STORE_OP_NONE_EXT_CSTR,
    VK_EXT_LOAD_STORE_OP_NONE_EXT_NAME, VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR,
    VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME, VK_KHR_LOAD_STORE_OP_NONE_EXT_CSTR,
    VK_KHR_LOAD_STORE_OP_NONE_EXT_NAME,
};
use skia_rs_gpu_vk_shared::vma::{self, VmaAllocationPolicy, VmaAllocatorCreateConfig};

#[inline]
unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

#[inline]
unsafe fn cstr_to_bytes<'a>(p: *const c_char) -> &'a [u8] {
    if p.is_null() {
        &[]
    } else {
        CStr::from_ptr(p).to_bytes()
    }
}

#[inline]
unsafe fn write_bytes_to_buf(bytes: &[u8], out_buf: *mut u8, out_cap: usize) -> usize {
    if !out_buf.is_null() && out_cap > 0 {
        let to_copy = bytes.len().min(out_cap);
        ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, to_copy);
    }
    bytes.len()
}

// ============================================================================
// 1. VulkanExtensions (`src/gpu/vk/VulkanExtensions.cpp`)
// ============================================================================

pub type VkExtEmitCb =
    extern "C" fn(ctx: *mut c_void, name: *const c_char, name_len: usize, spec_version: u32);

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_extensions_merge(
    existing_names: *const *const c_char,
    existing_versions: *const u32,
    existing_count: usize,
    inst_names: *const *const c_char,
    inst_count: usize,
    dev_names: *const *const c_char,
    dev_count: usize,
    emit_cb: Option<VkExtEmitCb>,
    emit_ctx: *mut c_void,
) {
    let mut existing_entries = Vec::with_capacity(existing_count);
    if existing_count > 0 && !existing_names.is_null() && !existing_versions.is_null() {
        let names = slice::from_raw_parts(existing_names, existing_count);
        let versions = slice::from_raw_parts(existing_versions, existing_count);
        for i in 0..existing_count {
            existing_entries.push(VulkanExtensionInfo::with_version(
                cstr_to_str(names[i]),
                versions[i],
            ));
        }
    }

    let mut table = VulkanExtensions::from_entries(existing_entries);

    let inst_slice: &[*const c_char] = if inst_count > 0 && !inst_names.is_null() {
        slice::from_raw_parts(inst_names, inst_count)
    } else {
        &[]
    };
    let dev_slice: &[*const c_char] = if dev_count > 0 && !dev_names.is_null() {
        slice::from_raw_parts(dev_names, dev_count)
    } else {
        &[]
    };

    table.merge_extension_names(
        inst_slice.iter().map(|&p| cstr_to_str(p)),
        dev_slice.iter().map(|&p| cstr_to_str(p)),
    );

    if let Some(cb) = emit_cb {
        for entry in table.entries() {
            cb(
                emit_ctx,
                entry.name.as_ptr() as *const c_char,
                entry.name.len(),
                entry.spec_version,
            );
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_extensions_apply_spec_versions(
    sorted_names: *const *const c_char,
    out_versions: *mut u32,
    count: usize,
    avail_names: *const *const c_char,
    avail_versions: *const u32,
    avail_count: usize,
) {
    if count == 0
        || avail_count == 0
        || sorted_names.is_null()
        || out_versions.is_null()
        || avail_names.is_null()
        || avail_versions.is_null()
    {
        return;
    }

    let sorted_ptrs = slice::from_raw_parts(sorted_names, count);
    let sorted_bytes: Vec<&[u8]> = sorted_ptrs.iter().map(|&p| cstr_to_bytes(p)).collect();
    let versions_out = slice::from_raw_parts_mut(out_versions, count);
    let avail_ptrs = slice::from_raw_parts(avail_names, avail_count);
    let avail_vers = slice::from_raw_parts(avail_versions, avail_count);

    for i in 0..avail_count {
        let target = cstr_to_bytes(avail_ptrs[i]);
        if let Some(idx) = extensions::find_sorted_extension(&sorted_bytes, target) {
            versions_out[idx] = avail_vers[i];
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_extensions_has_extension(
    sorted_names: *const *const c_char,
    sorted_versions: *const u32,
    count: usize,
    ext_name: *const c_char,
    min_version: u32,
) -> bool {
    if count == 0 || sorted_names.is_null() || sorted_versions.is_null() || ext_name.is_null() {
        return false;
    }
    let name_ptrs = slice::from_raw_parts(sorted_names, count);
    let versions = slice::from_raw_parts(sorted_versions, count);
    let entries: Vec<(&[u8], u32)> = name_ptrs
        .iter()
        .zip(versions.iter())
        .map(|(&p, &v)| (cstr_to_bytes(p), v))
        .collect();
    let target = cstr_to_bytes(ext_name);
    extensions::has_sorted_extension(&entries, target, min_version)
}

// ============================================================================
// 2. VulkanInterface (`src/gpu/vk/VulkanInterface.cpp`)
// ============================================================================

#[repr(C)]
pub struct FfiVkProcRequest {
    pub slot: u16,
    pub scope: u8,
    pub _pad: u8,
    pub name: *const c_char,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_interface_build_proc_plan(
    instance_version: u32,
    physical_device_version: u32,
    ext_flags: *const VkInterfaceExtFlags,
    is_android: bool,
    out_reqs: *mut FfiVkProcRequest,
    out_cap: usize,
) -> usize {
    let flags = if ext_flags.is_null() {
        VkInterfaceExtFlags::default()
    } else {
        *ext_flags
    };
    let plan = interface::build_proc_load_plan(
        instance_version,
        physical_device_version,
        flags,
        is_android,
    );
    if !out_reqs.is_null() && out_cap > 0 {
        let count = plan.len().min(out_cap);
        let out_slice = slice::from_raw_parts_mut(out_reqs, count);
        for (dst, req) in out_slice.iter_mut().zip(plan.iter()) {
            *dst = FfiVkProcRequest {
                slot: req.slot as u16,
                scope: req.scope as u8,
                _pad: 0,
                name: req.name_cstr.as_ptr() as *const c_char,
            };
        }
    }
    plan.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_interface_validate(
    instance_version: u32,
    physical_device_version: u32,
    ext_flags: *const VkInterfaceExtFlags,
    is_android: bool,
    loaded_slots: *const bool,
    loaded_count: usize,
    out_missing_slot: *mut i32,
) -> bool {
    let flags = if ext_flags.is_null() {
        VkInterfaceExtFlags::default()
    } else {
        *ext_flags
    };
    let mut slots = [false; VK_PROC_SLOT_COUNT];
    if !loaded_slots.is_null() && loaded_count > 0 {
        let n = loaded_count.min(VK_PROC_SLOT_COUNT);
        let src = slice::from_raw_parts(loaded_slots, n);
        slots[..n].copy_from_slice(src);
    }
    match interface::validate_interface(
        instance_version,
        physical_device_version,
        flags,
        is_android,
        &slots,
    ) {
        Ok(()) => {
            if !out_missing_slot.is_null() {
                *out_missing_slot = -1;
            }
            true
        }
        Err(slot) => {
            if !out_missing_slot.is_null() {
                *out_missing_slot = slot as i32;
            }
            false
        }
    }
}

// ============================================================================
// 3. VulkanMemory (`src/gpu/vk/VulkanMemory.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_vk_memory_alloc_buffer_flags(
    usage: u32,
    is_protected: bool,
    should_persistently_map_cpu_to_gpu: bool,
) -> u32 {
    let usage = BufferUsage::from_u32(usage).unwrap_or(BufferUsage::GpuOnly);
    memory::alloc_buffer_memory_flags(usage, is_protected, should_persistently_map_cpu_to_gpu)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_memory_alloc_image_flags(
    is_protected: bool,
    force_dedicated_memory: bool,
    use_lazy_allocation: bool,
) -> u32 {
    memory::alloc_image_memory_flags(is_protected, force_dedicated_memory, use_lazy_allocation)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_memory_is_mappable(alloc_flags: u32) -> bool {
    memory::is_alloc_mappable(alloc_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_memory_is_noncoherent(alloc_flags: u32) -> bool {
    memory::is_alloc_noncoherent(alloc_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_memory_non_coherent_range(
    alloc_offset: u64,
    alloc_size: u64,
    alloc_flags: u32,
    offset: u64,
    size: u64,
    alignment: u64,
    out_offset: *mut u64,
    out_size: *mut u64,
) {
    let range = memory::compute_non_coherent_mapped_memory_range(
        alloc_offset,
        alloc_size,
        alloc_flags,
        offset,
        size,
        alignment,
    );
    if !out_offset.is_null() {
        *out_offset = range.offset;
    }
    if !out_size.is_null() {
        *out_size = range.size;
    }
}

// ============================================================================
// 4. VulkanMutableTextureState (`src/gpu/vk/VulkanMutableTextureState.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_vk_mutable_texture_state_init(
    image_layout: i32,
    queue_family_index: u32,
) -> VulkanMutableTextureState {
    VulkanMutableTextureState::new(image_layout, queue_family_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_mutable_texture_state_get_layout(
    state: *const VulkanMutableTextureState,
) -> i32 {
    if state.is_null() {
        0
    } else {
        (*state).image_layout()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_mutable_texture_state_set_layout(
    state: *mut VulkanMutableTextureState,
    layout: i32,
) {
    if !state.is_null() {
        (*state).set_image_layout(layout);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_mutable_texture_state_get_queue_family(
    state: *const VulkanMutableTextureState,
) -> u32 {
    if state.is_null() {
        0
    } else {
        (*state).queue_family_index()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_mutable_texture_state_set_queue_family(
    state: *mut VulkanMutableTextureState,
    queue_family_index: u32,
) {
    if !state.is_null() {
        (*state).set_queue_family_index(queue_family_index);
    }
}

// ============================================================================
// 5. VulkanUtilsPriv (`src/gpu/vk/VulkanUtilsPriv.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_vk_parse_driver_version(
    driver_id: u32,
    driver_version: u32,
) -> DriverVersion {
    utils::parse_vulkan_driver_version(driver_id, driver_version)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_resolve_make_interface_versions(
    raw_instance_version: u32,
    raw_phys_dev_version: u32,
    max_api_version: u32,
) -> ResolvedApiVersions {
    utils::resolve_make_interface_versions(
        raw_instance_version,
        raw_phys_dev_version,
        max_api_version,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_resolve_ycbcr_conversion_flags(
    format: u32,
    x_chroma_offset: u32,
    y_chroma_offset: u32,
    chroma_filter: u32,
    force_explicit_reconstruction: u32,
    format_features: u32,
) -> ResolvedYcbcrFlags {
    utils::resolve_ycbcr_conversion_flags(
        format,
        x_chroma_offset,
        y_chroma_offset,
        chroma_filter,
        force_explicit_reconstruction,
        format_features,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_ycbcr_required_sampler_filter(
    chroma_filter: u32,
    sampler_filter_must_match_chroma_filter: bool,
    supports_linear_filter: bool,
    out_filter: *mut u32,
) -> bool {
    match utils::ycbcr_required_sampler_filter(
        chroma_filter,
        sampler_filter_must_match_chroma_filter,
        supports_linear_filter,
    ) {
        Some(f) => {
            if !out_filter.is_null() {
                *out_filter = f;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_ahb_ycbcr_chroma_filter(format_features: u32) -> u32 {
    utils::ahb_ycbcr_chroma_filter(format_features)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_ahb_select_memory_type(
    memory_type_bits: u32,
    memory_type_property_flags: *const u32,
    memory_type_count: usize,
    out_type_index: *mut u32,
) -> bool {
    let props = if !memory_type_property_flags.is_null() && memory_type_count > 0 {
        slice::from_raw_parts(memory_type_property_flags, memory_type_count)
    } else {
        &[]
    };
    match utils::select_ahb_memory_type_index(memory_type_bits, props) {
        Some(idx) => {
            if !out_type_index.is_null() {
                *out_type_index = idx;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_device_lost_message(
    kind: u32,
    vk_result: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    match kind {
        0 => write_bytes_to_buf(DEVICE_LOST_UNKNOWN_ERROR_MSG.as_bytes(), out_buf, out_cap),
        1 => write_bytes_to_buf(DEVICE_LOST_NO_EXT_MSG.as_bytes(), out_buf, out_cap),
        2 => {
            let msg = utils::format_device_fault_count_error(vk_result);
            write_bytes_to_buf(msg.as_bytes(), out_buf, out_cap)
        }
        3 => {
            let msg = utils::format_device_fault_info_error(vk_result);
            write_bytes_to_buf(msg.as_bytes(), out_buf, out_cap)
        }
        _ => 0,
    }
}

// ============================================================================
// 6. VulkanPreferredFeatures (`src/gpu/vk/VulkanPreferredFeatures.cpp`)
// ============================================================================

#[repr(C)]
pub struct FfiQueryFeaturesPlan {
    pub set_stypes: [u32; FEATURE_MEMBER_COUNT],
    pub set_ext_cstrs: [*const c_char; EXT_MEMBER_COUNT],
    pub chain_to_query: [bool; FEATURE_MEMBER_COUNT],
}

#[repr(C)]
pub struct FfiAppFeatureNode {
    pub stype: u32,
    pub is_skia_owned_vulkan_struct: bool,
    pub bools_ptr: *const u32,
    pub bools_len: usize,
}

#[repr(C)]
pub struct FfiSkiaOwnedFeatureBools {
    pub vulkan11: [u32; 12],
    pub vulkan12: [u32; 47],
    pub vulkan13: [u32; 15],
    pub vulkan14: [u32; 21],
    pub rasterization_order: [u32; 3],
    pub extended_dynamic_state2: [u32; 3],
    pub subgroup_size_control: [u32; 2],
}

#[repr(C)]
pub struct FfiSavedExtSelections {
    pub rasterization_order_ext: *const c_char,
    pub driver_properties_ext: bool,
    pub create_renderpass2_ext: bool,
    pub load_store_op_none_ext: *const c_char,
    pub conservative_rasterization_ext: bool,
    pub external_memory_ahardware_buffer_ext: bool,
    pub pipeline_library_ext: bool,
    pub copy_commands2_ext: bool,
    pub format_feature_flags2_ext: bool,
    pub depth_stencil_resolve_ext: bool,
    pub queue_family_foreign_ext: bool,
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_preferred_features_is_valid_api_version(api_version: u32) -> bool {
    preferred_features::is_valid_api_version(api_version)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_preferred_features_check_destructor(
    has_added_inst: bool,
    has_added_query: bool,
    has_added_enable: bool,
) -> DestructorWarnings {
    preferred_features::check_destructor_warnings(has_added_inst, has_added_query, has_added_enable)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_preferred_features_stype_bool_count(stype: u32) -> usize {
    preferred_features::stype_bool_count(stype)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_preferred_features_plan_query(
    api_version: u32,
    avail_ext_names: *const *const c_char,
    avail_ext_count: usize,
    existing_app_stypes: *const u32,
    existing_app_stype_count: usize,
    cfg: *const PreferredFeaturesBuildConfig,
    out_plan: *mut FfiQueryFeaturesPlan,
) {
    if out_plan.is_null() {
        return;
    }
    let build_cfg = if cfg.is_null() {
        PreferredFeaturesBuildConfig::default()
    } else {
        *cfg
    };
    let avail_ptrs = if avail_ext_count > 0 && !avail_ext_names.is_null() {
        slice::from_raw_parts(avail_ext_names, avail_ext_count)
    } else {
        &[]
    };
    let stypes = if existing_app_stype_count > 0 && !existing_app_stypes.is_null() {
        slice::from_raw_parts(existing_app_stypes, existing_app_stype_count)
    } else {
        &[]
    };

    let plan = preferred_features::plan_features_to_query(
        api_version,
        avail_ptrs.iter().map(|&p| cstr_to_str(p)),
        stypes,
        build_cfg,
    );

    let mut ext_ptrs = [ptr::null::<c_char>(); EXT_MEMBER_COUNT];
    for (dst, src) in ext_ptrs.iter_mut().zip(plan.set_ext_cstrs.iter()) {
        if let Some(cstr) = src {
            *dst = cstr.as_ptr() as *const c_char;
        }
    }

    *out_plan = FfiQueryFeaturesPlan {
        set_stypes: plan.set_stypes,
        set_ext_cstrs: ext_ptrs,
        chain_to_query: plan.chain_to_query,
    };
}

unsafe fn match_saved_raster_ext(p: *const c_char) -> Option<&'static [u8]> {
    if p.is_null() {
        return None;
    }
    match cstr_to_str(p) {
        VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME => {
            Some(VK_ARM_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR)
        }
        VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_NAME => {
            Some(VK_EXT_RASTERIZATION_ORDER_ATTACHMENT_ACCESS_EXT_CSTR)
        }
        _ => None,
    }
}

unsafe fn match_saved_load_store_ext(p: *const c_char) -> Option<&'static [u8]> {
    if p.is_null() {
        return None;
    }
    match cstr_to_str(p) {
        VK_KHR_LOAD_STORE_OP_NONE_EXT_NAME => Some(VK_KHR_LOAD_STORE_OP_NONE_EXT_CSTR),
        VK_EXT_LOAD_STORE_OP_NONE_EXT_NAME => Some(VK_EXT_LOAD_STORE_OP_NONE_EXT_CSTR),
        _ => None,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_preferred_features_plan_enable(
    api_version: u32,
    member_stypes: *const u32,
    saved_exts: *const FfiSavedExtSelections,
    existing_app_exts: *const *const c_char,
    existing_app_ext_count: usize,
    app_nodes: *const FfiAppFeatureNode,
    app_node_count: usize,
    skia_bools_io: *mut FfiSkiaOwnedFeatureBools,
    is_android: bool,
    out_ext_cstrs: *mut *const c_char,
    out_ext_cap: usize,
    out_ext_count: *mut usize,
    out_node_actions: *mut AppNodeAction,
    out_node_cap: usize,
    out_append_skia_members: *mut bool,
) {
    if member_stypes.is_null() || saved_exts.is_null() || skia_bools_io.is_null() {
        return;
    }

    let mut stypes_arr = [0u32; FEATURE_MEMBER_COUNT];
    stypes_arr.copy_from_slice(slice::from_raw_parts(member_stypes, FEATURE_MEMBER_COUNT));

    let ffi_saved = &*saved_exts;
    let saved = SavedExtSelections {
        rasterization_order_ext: match_saved_raster_ext(ffi_saved.rasterization_order_ext),
        driver_properties_ext: ffi_saved.driver_properties_ext,
        create_renderpass2_ext: ffi_saved.create_renderpass2_ext,
        load_store_op_none_ext: match_saved_load_store_ext(ffi_saved.load_store_op_none_ext),
        conservative_rasterization_ext: ffi_saved.conservative_rasterization_ext,
        external_memory_ahardware_buffer_ext: ffi_saved.external_memory_ahardware_buffer_ext,
        pipeline_library_ext: ffi_saved.pipeline_library_ext,
        copy_commands2_ext: ffi_saved.copy_commands2_ext,
        format_feature_flags2_ext: ffi_saved.format_feature_flags2_ext,
        depth_stencil_resolve_ext: ffi_saved.depth_stencil_resolve_ext,
        queue_family_foreign_ext: ffi_saved.queue_family_foreign_ext,
    };

    let app_ext_ptrs = if existing_app_ext_count > 0 && !existing_app_exts.is_null() {
        slice::from_raw_parts(existing_app_exts, existing_app_ext_count)
    } else {
        &[]
    };

    let ffi_nodes = if app_node_count > 0 && !app_nodes.is_null() {
        slice::from_raw_parts(app_nodes, app_node_count)
    } else {
        &[]
    };
    let rust_nodes: Vec<AppFeatureNode<'_>> = ffi_nodes
        .iter()
        .map(|n| {
            let bools = if n.bools_len > 0 && !n.bools_ptr.is_null() {
                slice::from_raw_parts(n.bools_ptr, n.bools_len)
            } else {
                &[]
            };
            AppFeatureNode {
                stype: n.stype,
                is_skia_owned_vulkan_struct: n.is_skia_owned_vulkan_struct,
                bools,
            }
        })
        .collect();

    let mut skia_bools = SkiaOwnedFeatureBools {
        vulkan11: (*skia_bools_io).vulkan11,
        vulkan12: (*skia_bools_io).vulkan12,
        vulkan13: (*skia_bools_io).vulkan13,
        vulkan14: (*skia_bools_io).vulkan14,
        rasterization_order: (*skia_bools_io).rasterization_order,
        extended_dynamic_state2: (*skia_bools_io).extended_dynamic_state2,
        subgroup_size_control: (*skia_bools_io).subgroup_size_control,
    };

    let plan = preferred_features::plan_features_to_enable(
        api_version,
        &stypes_arr,
        &saved,
        app_ext_ptrs.iter().map(|&p| cstr_to_str(p)),
        &rust_nodes,
        &mut skia_bools,
        is_android,
    );

    (*skia_bools_io).vulkan11 = skia_bools.vulkan11;
    (*skia_bools_io).vulkan12 = skia_bools.vulkan12;
    (*skia_bools_io).vulkan13 = skia_bools.vulkan13;
    (*skia_bools_io).vulkan14 = skia_bools.vulkan14;
    (*skia_bools_io).rasterization_order = skia_bools.rasterization_order;
    (*skia_bools_io).extended_dynamic_state2 = skia_bools.extended_dynamic_state2;
    (*skia_bools_io).subgroup_size_control = skia_bools.subgroup_size_control;

    if !out_ext_count.is_null() {
        *out_ext_count = plan.extensions_to_append.len();
    }
    if !out_ext_cstrs.is_null() && out_ext_cap > 0 {
        let n = plan.extensions_to_append.len().min(out_ext_cap);
        let dst = slice::from_raw_parts_mut(out_ext_cstrs, n);
        for (slot, cstr) in dst.iter_mut().zip(plan.extensions_to_append.iter()) {
            *slot = cstr.as_ptr() as *const c_char;
        }
    }

    if !out_node_actions.is_null() && out_node_cap > 0 {
        let n = plan.node_actions.len().min(out_node_cap);
        let dst = slice::from_raw_parts_mut(out_node_actions, n);
        dst.copy_from_slice(&plan.node_actions[..n]);
    }

    if !out_append_skia_members.is_null() {
        let dst = slice::from_raw_parts_mut(out_append_skia_members, FEATURE_MEMBER_COUNT);
        dst.copy_from_slice(&plan.append_skia_members);
    }
}

// ============================================================================
// 7. VulkanAMDMemoryAllocator (`src/gpu/vk/vulkanmemoryallocator/VulkanAMDMemoryAllocator.cpp`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_vk_vma_allocator_create_config(
    thread_safe: bool,
) -> VmaAllocatorCreateConfig {
    vma::compute_allocator_create_config(thread_safe)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_vma_image_alloc_policy(
    allocation_property_flags: u32,
) -> VmaAllocationPolicy {
    vma::compute_image_allocation_policy(allocation_property_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_vma_buffer_alloc_policy(
    usage: u32,
    allocation_property_flags: u32,
) -> VmaAllocationPolicy {
    let usage = BufferUsage::from_u32(usage).unwrap_or(BufferUsage::GpuOnly);
    vma::compute_buffer_allocation_policy(usage, allocation_property_flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_vk_vma_vulkan_alloc_flags(vk_mem_property_flags: u32) -> u32 {
    vma::compute_vulkan_alloc_flags(vk_mem_property_flags)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_vk_vma_total_allocated_and_used(
    heap_block_bytes: *const u64,
    heap_allocation_bytes: *const u64,
    heap_count: usize,
    out_total_alloc: *mut u64,
    out_total_used: *mut u64,
) {
    let (blocks, allocs) =
        if heap_count > 0 && !heap_block_bytes.is_null() && !heap_allocation_bytes.is_null() {
            (
                slice::from_raw_parts(heap_block_bytes, heap_count),
                slice::from_raw_parts(heap_allocation_bytes, heap_count),
            )
        } else {
            (&[][..], &[][..])
        };
    let (total_alloc, total_used) = vma::compute_total_allocated_and_used_memory(blocks, allocs);
    if !out_total_alloc.is_null() {
        *out_total_alloc = total_alloc;
    }
    if !out_total_used.is_null() {
        *out_total_used = total_used;
    }
}
