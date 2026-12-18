//! C++/Rust FFI bindings for `skia-rs-opt-backends` (`P6B.2`: 23 optional/experimental files).
//!
//! All `pub` types use the `OptBackends*` prefix to guarantee zero global name
//! collisions in `tools/gen_ffi_headers`.

use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr;
use std::slice;

use skia_rs_opt_backends::{
    codecs::{self, AvifGainmapRaw},
    fontations::{
        self, DesignCoordinate, OutlineFormatKind, PreparedRadialGradient, RawFontationsMetrics,
    },
    sksl_opt,
    sparse_strips::{
        self,
        flatten::{self, IRect, Point},
        AtlasPageSnapshot, FinalizeRunAction, RequestSpaceAction,
    },
    unicode_opt::{
        self, BidiRegion, ClientBreakIteratorState, ClientLineBreak, IcuRuntimeResolver,
        LibgraphemeBreakIteratorState,
    },
    vello::{
        self, VelloAaConfig, VelloBufferSizes, VelloDispatchInfo, VelloNativeShaderFormat,
        VelloPlanOp, VelloStepKind, WorkgroupCount,
    },
};

// ============================================================================
// Common FFI buffer helpers
// ============================================================================

#[repr(C)]
pub struct OptBackendsBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl OptBackendsBytes {
    fn from_vec(mut v: Vec<u8>) -> Self {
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
pub unsafe extern "C" fn skia_rs_opt_free_bytes(buf: OptBackendsBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct OptBackendsUsizeVec {
    pub ptr: *mut usize,
    pub len: usize,
    pub cap: usize,
}

impl OptBackendsUsizeVec {
    fn from_vec(mut v: Vec<usize>) -> Self {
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
pub unsafe extern "C" fn skia_rs_opt_free_usizes(buf: OptBackendsUsizeVec) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsPoint {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
pub struct OptBackendsPoints {
    pub ptr: *mut OptBackendsPoint,
    pub len: usize,
    pub cap: usize,
}

impl OptBackendsPoints {
    fn from_vec(mut v: Vec<OptBackendsPoint>) -> Self {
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
pub unsafe extern "C" fn skia_rs_opt_free_points(buf: OptBackendsPoints) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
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
unsafe fn cstr_to_str<'a>(p: *const c_char) -> &'a str {
    if p.is_null() {
        ""
    } else {
        CStr::from_ptr(p).to_str().unwrap_or("")
    }
}

// ============================================================================
// 1. Graphite Vello (`VelloComputeSteps`, `VelloRenderer`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsVelloResourceDesc {
    pub resource_type: i32,
    pub policy: i32,
    pub slot: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_step_resources(
    step_kind: i32,
    out_descs: *mut OptBackendsVelloResourceDesc,
    max_count: usize,
) -> usize {
    let Some(kind) = VelloStepKind::from_i32(step_kind) else {
        return 0;
    };
    let table = vello::step_resources(kind);
    if !out_descs.is_null() && max_count > 0 {
        let n = table.len().min(max_count);
        let dst = slice::from_raw_parts_mut(out_descs, n);
        for (i, d) in table.iter().take(n).enumerate() {
            dst[i] = OptBackendsVelloResourceDesc {
                resource_type: d.resource_type as i32,
                policy: d.policy as i32,
                slot: d.slot,
            };
        }
    }
    table.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_entry_point(
    native_format: i32,
    out_len: *mut usize,
) -> *const c_char {
    let ep: &[u8] = match native_format {
        0 => b"main\0",
        1 => b"main_\0",
        _ => b"\0",
    };
    if !out_len.is_null() {
        *out_len = ep.len() - 1;
    }
    let _ = vello::native_shader_entry_point(if native_format == 1 {
        VelloNativeShaderFormat::Msl
    } else {
        VelloNativeShaderFormat::Wgsl
    });
    ep.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_matrix_to_affine(m9: *const f32, out6: *mut f32) {
    if m9.is_null() || out6.is_null() {
        return;
    }
    let mut m = [0.0f32; 9];
    m.copy_from_slice(slice::from_raw_parts(m9, 9));
    let affine = vello::matrix_to_vello_affine(&m);
    slice::from_raw_parts_mut(out6, 6).copy_from_slice(&affine);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_color4f_to_rgba8(
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    out4: *mut u8,
) {
    if out4.is_null() {
        return;
    }
    let rgba = vello::color4f_to_rgba8(r, g, b, a);
    slice::from_raw_parts_mut(out4, 4).copy_from_slice(&rgba);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_map_fill_type(sk_fill_type: i32) -> i32 {
    vello::map_fill_type(sk_fill_type)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_conic_tolerance(max_scale_factor: f32) -> f32 {
    vello::conic_tolerance(max_scale_factor)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_clamp_dimensions(
    scene_empty: bool,
    param_w: u32,
    param_h: u32,
    target_w: i32,
    target_h: i32,
    out_w: *mut u32,
    out_h: *mut u32,
) -> bool {
    match vello::clamp_render_dimensions(scene_empty, param_w, param_h, target_w, target_h) {
        Some((w, h)) => {
            if !out_w.is_null() {
                *out_w = w;
            }
            if !out_h.is_null() {
                *out_h = h;
            }
            true
        }
        None => false,
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsVelloWg {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

impl From<OptBackendsVelloWg> for WorkgroupCount {
    fn from(w: OptBackendsVelloWg) -> Self {
        Self {
            x: w.x,
            y: w.y,
            z: w.z,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsVelloDispatchInfo {
    pub use_large_path_scan: bool,
    pub path_reduce: OptBackendsVelloWg,
    pub path_reduce2: OptBackendsVelloWg,
    pub path_scan1: OptBackendsVelloWg,
    pub path_scan: OptBackendsVelloWg,
    pub bbox_clear: OptBackendsVelloWg,
    pub flatten: OptBackendsVelloWg,
    pub draw_reduce: OptBackendsVelloWg,
    pub draw_leaf: OptBackendsVelloWg,
    pub clip_reduce: OptBackendsVelloWg,
    pub clip_leaf: OptBackendsVelloWg,
    pub binning: OptBackendsVelloWg,
    pub tile_alloc: OptBackendsVelloWg,
    pub path_count_setup: OptBackendsVelloWg,
    pub backdrop: OptBackendsVelloWg,
    pub coarse: OptBackendsVelloWg,
    pub path_tiling_setup: OptBackendsVelloWg,
    pub fine: OptBackendsVelloWg,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsVelloBufferSizes {
    pub bump_alloc: usize,
    pub path_monoids: usize,
    pub path_reduced: usize,
    pub path_reduced2: usize,
    pub path_reduced_scan: usize,
    pub path_bboxes: usize,
    pub lines: usize,
    pub draw_reduced: usize,
    pub draw_monoids: usize,
    pub bin_data: usize,
    pub clip_inps: usize,
    pub clip_bboxes: usize,
    pub clip_bics: usize,
    pub clip_els: usize,
    pub draw_bboxes: usize,
    pub bin_headers: usize,
    pub paths: usize,
    pub tiles: usize,
    pub indirect_count: usize,
    pub seg_counts: usize,
    pub segments: usize,
    pub ptcl: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsVelloPlanOp {
    /// `0=AllocScratch, 1=AllocIndirect, 2=ReleaseScratch, 3=DispatchDirect, 4=DispatchIndirect, 5=AssignOutputTexture`
    pub op_kind: i32,
    pub handle_id: u8,
    pub clear: bool,
    pub slot: i32,
    pub size: usize,
    pub step_kind: i32,
    pub wg_x: u32,
    pub wg_y: u32,
    pub wg_z: u32,
}

pub struct OptBackendsVelloPlan {
    ops: Vec<OptBackendsVelloPlanOp>,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_build_plan(
    dispatch: *const OptBackendsVelloDispatchInfo,
    sizes: *const OptBackendsVelloBufferSizes,
    aa_config: i32,
) -> *mut OptBackendsVelloPlan {
    if dispatch.is_null() || sizes.is_null() {
        return ptr::null_mut();
    }
    let d = *dispatch;
    let s = *sizes;
    let d_in = VelloDispatchInfo {
        use_large_path_scan: d.use_large_path_scan,
        path_reduce: d.path_reduce.into(),
        path_reduce2: d.path_reduce2.into(),
        path_scan1: d.path_scan1.into(),
        path_scan: d.path_scan.into(),
        bbox_clear: d.bbox_clear.into(),
        flatten: d.flatten.into(),
        draw_reduce: d.draw_reduce.into(),
        draw_leaf: d.draw_leaf.into(),
        clip_reduce: d.clip_reduce.into(),
        clip_leaf: d.clip_leaf.into(),
        binning: d.binning.into(),
        tile_alloc: d.tile_alloc.into(),
        path_count_setup: d.path_count_setup.into(),
        backdrop: d.backdrop.into(),
        coarse: d.coarse.into(),
        path_tiling_setup: d.path_tiling_setup.into(),
        fine: d.fine.into(),
    };
    let s_in = VelloBufferSizes {
        bump_alloc: s.bump_alloc,
        path_monoids: s.path_monoids,
        path_reduced: s.path_reduced,
        path_reduced2: s.path_reduced2,
        path_reduced_scan: s.path_reduced_scan,
        path_bboxes: s.path_bboxes,
        lines: s.lines,
        draw_reduced: s.draw_reduced,
        draw_monoids: s.draw_monoids,
        bin_data: s.bin_data,
        clip_inps: s.clip_inps,
        clip_bboxes: s.clip_bboxes,
        clip_bics: s.clip_bics,
        clip_els: s.clip_els,
        draw_bboxes: s.draw_bboxes,
        bin_headers: s.bin_headers,
        paths: s.paths,
        tiles: s.tiles,
        indirect_count: s.indirect_count,
        seg_counts: s.seg_counts,
        segments: s.segments,
        ptcl: s.ptcl,
    };
    let aa = match aa_config {
        1 => VelloAaConfig::Msaa16,
        2 => VelloAaConfig::Msaa8,
        _ => VelloAaConfig::AnalyticArea,
    };
    let plan = vello::build_vello_dispatch_plan(&d_in, &s_in, aa);
    let ops = plan
        .into_iter()
        .map(|op| match op {
            VelloPlanOp::AllocScratch {
                handle_id,
                slot,
                size,
                clear,
            } => OptBackendsVelloPlanOp {
                op_kind: 0,
                handle_id,
                clear,
                slot,
                size,
                step_kind: 0,
                wg_x: 0,
                wg_y: 0,
                wg_z: 0,
            },
            VelloPlanOp::AllocIndirect { slot, size } => OptBackendsVelloPlanOp {
                op_kind: 1,
                handle_id: 0,
                clear: true,
                slot,
                size,
                step_kind: 0,
                wg_x: 0,
                wg_y: 0,
                wg_z: 0,
            },
            VelloPlanOp::ReleaseScratch { handle_id } => OptBackendsVelloPlanOp {
                op_kind: 2,
                handle_id,
                clear: false,
                slot: 0,
                size: 0,
                step_kind: 0,
                wg_x: 0,
                wg_y: 0,
                wg_z: 0,
            },
            VelloPlanOp::DispatchDirect { step, wg } => OptBackendsVelloPlanOp {
                op_kind: 3,
                handle_id: 0,
                clear: false,
                slot: 0,
                size: 0,
                step_kind: step as i32,
                wg_x: wg.x,
                wg_y: wg.y,
                wg_z: wg.z,
            },
            VelloPlanOp::DispatchIndirect { step } => OptBackendsVelloPlanOp {
                op_kind: 4,
                handle_id: 0,
                clear: false,
                slot: 0,
                size: 0,
                step_kind: step as i32,
                wg_x: 0,
                wg_y: 0,
                wg_z: 0,
            },
            VelloPlanOp::AssignOutputTexture { slot } => OptBackendsVelloPlanOp {
                op_kind: 5,
                handle_id: 0,
                clear: false,
                slot,
                size: 0,
                step_kind: 0,
                wg_x: 0,
                wg_y: 0,
                wg_z: 0,
            },
        })
        .collect();
    Box::into_raw(Box::new(OptBackendsVelloPlan { ops }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_plan_destroy(plan: *mut OptBackendsVelloPlan) {
    if !plan.is_null() {
        drop(Box::from_raw(plan));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_plan_len(plan: *const OptBackendsVelloPlan) -> usize {
    plan.as_ref().map(|p| p.ops.len()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_vello_plan_get(
    plan: *const OptBackendsVelloPlan,
    index: usize,
    out_op: *mut OptBackendsVelloPlanOp,
) -> bool {
    let (Some(p), false) = (plan.as_ref(), out_op.is_null()) else {
        return false;
    };
    let Some(&op) = p.ops.get(index) else {
        return false;
    };
    *out_op = op;
    true
}

// ============================================================================
// 2. Graphite Sparse Strips
// ============================================================================

static ENDCAP_VERTEX_SKSL_Z: &[u8] = concat!(
    "float2 position = float2(sk_VertexID < 2 ? tileBounds.x : tileBounds.z,",
    "(sk_VertexID % 2) == 0 ? tileBounds.y : tileBounds.w);",
    "float2 rectCoordAttr = float2(sk_VertexID < 2 ? 0.0 : (tileBounds.z - tileBounds.x),",
    "(sk_VertexID % 2) == 0 ? 0.0 : (tileBounds.w - tileBounds.y));",
    "float4 devPosition = endcap_vertex_fn(position, rectCoordAttr, depth, mask, texPage, ",
    "maskIndex, texPageVarying, rectCoord);",
    "float3x3 invM = float3x3(mat0, mat1, mat2);",
    "float3 localCoords = invM * float3(position, 1.0);",
    "stepLocalCoords = localCoords.xy / localCoords.z;\0"
)
.as_bytes();

static ENDCAP_FRAG_SKSL_Z: &[u8] = concat!(
    "outputCoverage = endcap_coverage_fn(rectCoord,",
    "alpha_text_0,",
    "alpha_text_1,",
    "maskIndex,",
    "texPageVarying);\0"
)
.as_bytes();

static WIDETILE_VERTEX_SKSL_Z: &[u8] = concat!(
    "float2 position = float2(sk_VertexID < 2 ? tileBounds.x : tileBounds.z,",
    "(sk_VertexID % 2) == 0 ? tileBounds.y : tileBounds.w);",
    "float4 devPosition = float4(position, depth, 1.0);",
    "float3x3 invM = float3x3(mat0, mat1, mat2);",
    "float3 localCoords = invM * float3(position, 1.0);",
    "stepLocalCoords = localCoords.xy / localCoords.z;\0"
)
.as_bytes();

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_endcap_vertex_sksl() -> *const c_char {
    let _ = sparse_strips::ENDCAP_VERTEX_SKSL;
    ENDCAP_VERTEX_SKSL_Z.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_endcap_fragment_sksl() -> *const c_char {
    let _ = sparse_strips::ENDCAP_FRAGMENT_COVERAGE_SKSL;
    ENDCAP_FRAG_SKSL_Z.as_ptr() as *const c_char
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_widetile_vertex_sksl() -> *const c_char {
    let _ = sparse_strips::WIDETILE_VERTEX_SKSL;
    WIDETILE_VERTEX_SKSL_Z.as_ptr() as *const c_char
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsEndCapInstance {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
    pub depth: f32,
    pub ssbo_index: u32,
    pub alpha_index: u32,
    pub tex_page: u32,
    pub mat0: [f32; 3],
    pub mat1: [f32; 3],
    pub mat2: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsWideTileInstance {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
    pub depth: f32,
    pub ssbo_index: u32,
    pub mat0: [f32; 3],
    pub mat1: [f32; 3],
    pub mat2: [f32; 3],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_pack_endcap_instance(
    x: i32,
    y: i32,
    width: i32,
    depth: f32,
    ssbo_index: u32,
    alpha_index: u32,
    tex_page: u16,
    inv_m44: *const f32,
) -> OptBackendsEndCapInstance {
    let mut m = [0.0f32; 16];
    if !inv_m44.is_null() {
        m.copy_from_slice(slice::from_raw_parts(inv_m44, 16));
    }
    let inst = sparse_strips::pack_endcap_instance(
        x,
        y,
        width,
        depth,
        ssbo_index,
        alpha_index,
        tex_page,
        &m,
    );
    OptBackendsEndCapInstance {
        l: inst.l,
        t: inst.t,
        r: inst.r,
        b: inst.b,
        depth: inst.depth,
        ssbo_index: inst.ssbo_index,
        alpha_index: inst.alpha_index,
        tex_page: inst.tex_page,
        mat0: inst.mat0,
        mat1: inst.mat1,
        mat2: inst.mat2,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_pack_widetile_instance(
    x: i32,
    y: i32,
    width: i32,
    depth: f32,
    ssbo_index: u32,
    inv_m44: *const f32,
) -> OptBackendsWideTileInstance {
    let mut m = [0.0f32; 16];
    if !inv_m44.is_null() {
        m.copy_from_slice(slice::from_raw_parts(inv_m44, 16));
    }
    let inst = sparse_strips::pack_widetile_instance(x, y, width, depth, ssbo_index, &m);
    OptBackendsWideTileInstance {
        l: inst.l,
        t: inst.t,
        r: inst.r,
        b: inst.b,
        depth: inst.depth,
        ssbo_index: inst.ssbo_index,
        mat0: inst.mat0,
        mat1: inst.mat1,
        mat2: inst.mat2,
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsAtlasPageSnap {
    pub valid: bool,
    pub row_count: i32,
    pub capacity_bytes: i32,
    pub used_bytes: i32,
    pub uploaded_rows: i32,
    pub buffer_size: i32,
}

impl From<OptBackendsAtlasPageSnap> for AtlasPageSnapshot {
    fn from(s: OptBackendsAtlasPageSnap) -> Self {
        Self {
            valid: s.valid,
            row_count: s.row_count,
            capacity_bytes: s.capacity_bytes,
            used_bytes: s.used_bytes,
            uploaded_rows: s.uploaded_rows,
            buffer_size: s.buffer_size,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsRequestSpaceOut {
    /// `0=Invalid, 1=AppendNull, 2=CreateAndAppend, 3=AppendSlot, 4=SwitchToNullAndAppend`
    pub action: i32,
    pub slot: i32,
    pub min_bytes: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsFinalizeRunOut {
    /// `0=Failed, 1=CommitNull, 2=CommitInPlace, 3=SpillToNull, 4=SpillToNextSlot`
    pub action: i32,
    pub slot: i32,
    pub next_slot: i32,
    pub run_start_idx: i32,
    pub run_bytes_or_used: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsPageUploadPlan {
    pub needs_upload: bool,
    pub start_row: i32,
    pub total_used_rows: i32,
    pub pending_rows: i32,
    pub padded_size: i32,
    pub zero_pad_bytes: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_compute_new_page_rows(
    next_page_row_count: i32,
    min_required_bytes: i32,
    out_rows: *mut i32,
    out_next_rows: *mut i32,
) -> bool {
    match sparse_strips::compute_new_page_rows(next_page_row_count, min_required_bytes) {
        Some((rows, next)) => {
            if !out_rows.is_null() {
                *out_rows = rows;
            }
            if !out_next_rows.is_null() {
                *out_next_rows = next;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_plan_request_space(
    active_slot: i32,
    pages2: *const OptBackendsAtlasPageSnap,
    num_bytes: i32,
) -> OptBackendsRequestSpaceOut {
    if pages2.is_null() {
        return OptBackendsRequestSpaceOut {
            action: 0,
            slot: 0,
            min_bytes: 0,
        };
    }
    let s = slice::from_raw_parts(pages2, 2);
    let pages = [s[0].into(), s[1].into()];
    match sparse_strips::plan_request_alpha_space(active_slot, &pages, num_bytes) {
        RequestSpaceAction::Invalid => OptBackendsRequestSpaceOut {
            action: 0,
            slot: 0,
            min_bytes: 0,
        },
        RequestSpaceAction::AppendNull => OptBackendsRequestSpaceOut {
            action: 1,
            slot: sparse_strips::config::NULL_SLOT as i32,
            min_bytes: num_bytes,
        },
        RequestSpaceAction::CreateAndAppend { slot, min_bytes } => OptBackendsRequestSpaceOut {
            action: 2,
            slot,
            min_bytes,
        },
        RequestSpaceAction::AppendSlot { slot } => OptBackendsRequestSpaceOut {
            action: 3,
            slot,
            min_bytes: num_bytes,
        },
        RequestSpaceAction::SwitchToNullAndAppend => OptBackendsRequestSpaceOut {
            action: 4,
            slot: sparse_strips::config::NULL_SLOT as i32,
            min_bytes: num_bytes,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_plan_finalize_run(
    active_slot: i32,
    pages2: *const OptBackendsAtlasPageSnap,
    null_buffer_size: i32,
    null_buffer_used_bytes: i32,
) -> OptBackendsFinalizeRunOut {
    if pages2.is_null() {
        return OptBackendsFinalizeRunOut {
            action: 0,
            slot: 0,
            next_slot: 0,
            run_start_idx: 0,
            run_bytes_or_used: 0,
        };
    }
    let s = slice::from_raw_parts(pages2, 2);
    let pages = [s[0].into(), s[1].into()];
    match sparse_strips::plan_finalize_run(
        active_slot,
        &pages,
        null_buffer_size,
        null_buffer_used_bytes,
    ) {
        FinalizeRunAction::Failed => OptBackendsFinalizeRunOut {
            action: 0,
            slot: 0,
            next_slot: 0,
            run_start_idx: 0,
            run_bytes_or_used: 0,
        },
        FinalizeRunAction::CommitNull {
            run_start_idx,
            new_null_used,
        } => OptBackendsFinalizeRunOut {
            action: 1,
            slot: sparse_strips::config::NULL_SLOT as i32,
            next_slot: 0,
            run_start_idx,
            run_bytes_or_used: new_null_used,
        },
        FinalizeRunAction::CommitInPlace {
            slot,
            run_start_idx,
            new_used_bytes,
        } => OptBackendsFinalizeRunOut {
            action: 2,
            slot: slot as i32,
            next_slot: 0,
            run_start_idx,
            run_bytes_or_used: new_used_bytes,
        },
        FinalizeRunAction::SpillToNull {
            from_slot,
            run_start_idx,
            run_bytes,
        } => OptBackendsFinalizeRunOut {
            action: 3,
            slot: from_slot,
            next_slot: sparse_strips::config::NULL_SLOT as i32,
            run_start_idx,
            run_bytes_or_used: run_bytes,
        },
        FinalizeRunAction::SpillToNextSlot {
            from_slot,
            next_slot,
            run_start_idx,
            run_bytes,
        } => OptBackendsFinalizeRunOut {
            action: 4,
            slot: from_slot,
            next_slot,
            run_start_idx,
            run_bytes_or_used: run_bytes,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_plan_page_upload(
    page: *const OptBackendsAtlasPageSnap,
) -> OptBackendsPageUploadPlan {
    if page.is_null() {
        return OptBackendsPageUploadPlan {
            needs_upload: false,
            start_row: 0,
            total_used_rows: 0,
            pending_rows: 0,
            padded_size: 0,
            zero_pad_bytes: 0,
        };
    }
    let snap: AtlasPageSnapshot = (*page).into();
    let plan = sparse_strips::plan_page_upload(&snap);
    OptBackendsPageUploadPlan {
        needs_upload: plan.needs_upload,
        start_row: plan.start_row,
        total_used_rows: plan.total_used_rows,
        pending_rows: plan.pending_rows,
        padded_size: plan.padded_size,
        zero_pad_bytes: plan.zero_pad_bytes,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_select_slot_to_retire(
    valid0: bool,
    valid1: bool,
    active_slot: i32,
    last_gpu_slot: i32,
) -> i32 {
    sparse_strips::select_slot_to_retire([valid0, valid1], active_slot, last_gpu_slot)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_proxy_slot_sources(
    valid0: bool,
    valid1: bool,
    out_src0: *mut i32,
    out_src1: *mut i32,
) -> bool {
    match sparse_strips::compute_proxy_slot_sources([valid0, valid1]) {
        Some([s0, s1]) => {
            if !out_src0.is_null() {
                *out_src0 = s0;
            }
            if !out_src1.is_null() {
                *out_src1 = s1;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_compute_tile_clip(
    width: i32,
    height: i32,
    clip_l: i32,
    clip_t: i32,
    clip_r: i32,
    clip_b: i32,
    out_ltrb: *mut i32,
) -> bool {
    match sparse_strips::compute_tile_clip(width, height, clip_l, clip_t, clip_r, clip_b) {
        Some(rect) => {
            if !out_ltrb.is_null() {
                slice::from_raw_parts_mut(out_ltrb, 4).copy_from_slice(&rect);
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_winding_histogram_size(height: i32) -> i32 {
    sparse_strips::winding_histogram_size(height)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_ss_flatten_path(
    verbs: *const u8,
    verb_count: usize,
    points: *const OptBackendsPoint,
    point_count: usize,
    conic_weights: *const f32,
    weight_count: usize,
    ctm9: *const f32,
    is_identity: bool,
    clip_l: i32,
    clip_t: i32,
    clip_r: i32,
    clip_b: i32,
    should_cull: bool,
    should_simplify: bool,
) -> OptBackendsPoints {
    let v = slice_from_raw(verbs, verb_count);
    let raw_pts = slice_from_raw(points, point_count);
    let weights = slice_from_raw(conic_weights, weight_count);
    let pts: Vec<Point> = raw_pts.iter().map(|p| Point::new(p.x, p.y)).collect();
    let mut ctm = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    if !ctm9.is_null() {
        ctm.copy_from_slice(slice::from_raw_parts(ctm9, 9));
    }
    let clip = IRect {
        left: clip_l,
        top: clip_t,
        right: clip_r,
        bottom: clip_b,
    };
    let out = flatten::flatten_path(
        v,
        &pts,
        weights,
        &ctm,
        is_identity,
        clip,
        should_cull,
        should_simplify,
    );
    if out.is_empty() {
        return OptBackendsPoints::empty();
    }
    let ffi_pts: Vec<OptBackendsPoint> = out
        .into_iter()
        .map(|p| OptBackendsPoint { x: p.x, y: p.y })
        .collect();
    OptBackendsPoints::from_vec(ffi_pts)
}

// ============================================================================
// 3. SkSL Optional Codegen & Validators
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_sksl_read_module_file(
    exe_path: *const c_char,
    filename: *const c_char,
    out_contents: *mut OptBackendsBytes,
    out_err_path: *mut OptBackendsBytes,
) -> bool {
    if !out_contents.is_null() {
        *out_contents = OptBackendsBytes::empty();
    }
    if !out_err_path.is_null() {
        *out_err_path = OptBackendsBytes::empty();
    }
    let exe = cstr_to_str(exe_path);
    let file = cstr_to_str(filename);
    match sksl_opt::read_module_file(exe, file) {
        Ok(src) => {
            if !out_contents.is_null() {
                *out_contents = OptBackendsBytes::from_vec(src.into_bytes());
            }
            true
        }
        Err(err_path) => {
            if !out_err_path.is_null() {
                *out_err_path = OptBackendsBytes::from_vec(err_path.into_bytes());
            }
            false
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsHlslOptions {
    pub force_zero_initialized_variables: bool,
    pub shader_model: u32,
    pub point_coord_compat: bool,
    pub point_size_compat: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_sksl_hlsl_options() -> OptBackendsHlslOptions {
    let o = sksl_opt::HlslCompilerOptions::default();
    OptBackendsHlslOptions {
        force_zero_initialized_variables: o.force_zero_initialized_variables,
        shader_model: o.shader_model,
        point_coord_compat: o.point_coord_compat,
        point_size_compat: o.point_size_compat,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_sksl_format_spirv_line(
    message: *const c_char,
) -> OptBackendsBytes {
    let msg = cstr_to_str(message);
    OptBackendsBytes::from_vec(sksl_opt::format_spirv_validation_line(msg).into_bytes())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_sksl_combine_spirv_error(
    errors: *const c_char,
    disassembly: *const c_char,
) -> OptBackendsBytes {
    let err = cstr_to_str(errors);
    let dis = if disassembly.is_null() {
        None
    } else {
        Some(cstr_to_str(disassembly))
    };
    OptBackendsBytes::from_vec(sksl_opt::combine_spirv_error_and_disassembly(err, dis).into_bytes())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_sksl_wgsl_extensions(
    out_exts: *mut i32,
    max_count: usize,
) -> usize {
    let exts = sksl_opt::WGSL_DEFAULT_EXTENSIONS;
    if !out_exts.is_null() && max_count > 0 {
        let n = exts.len().min(max_count);
        let dst = slice::from_raw_parts_mut(out_exts, n);
        for (i, &e) in exts.iter().take(n).enumerate() {
            dst[i] = e as i32;
        }
    }
    exts.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_sksl_wgsl_features(
    subgroup_maximal_reconvergence: bool,
    out_feats: *mut i32,
    max_count: usize,
) -> usize {
    let feats = sksl_opt::wgsl_allowed_features(subgroup_maximal_reconvergence);
    if !out_feats.is_null() && max_count > 0 {
        let n = feats.len().min(max_count);
        let dst = slice::from_raw_parts_mut(out_feats, n);
        for (i, &f) in feats.iter().take(n).enumerate() {
            dst[i] = f as i32;
        }
    }
    feats.len()
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_sksl_format_wgsl_error(
    diag_plain: *const c_char,
    wgsl: *const u8,
    wgsl_len: usize,
    verbose: bool,
) -> OptBackendsBytes {
    let diag = cstr_to_str(diag_plain);
    let wgsl_bytes = slice_from_raw(wgsl, wgsl_len);
    let wgsl_str = std::str::from_utf8(wgsl_bytes).unwrap_or("");
    OptBackendsBytes::from_vec(sksl_opt::format_wgsl_error(diag, wgsl_str, verbose).into_bytes())
}

// ============================================================================
// 4. Optional Codecs (`SkCrabbyAvifCodec`, `SkJpegxlCodec`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsAvifGainmapRaw {
    pub base_hdr_headroom_n: u32,
    pub base_hdr_headroom_d: u32,
    pub alt_hdr_headroom_n: u32,
    pub alt_hdr_headroom_d: u32,
    pub gainmap_min_n: [i32; 3],
    pub gainmap_min_d: [u32; 3],
    pub gainmap_max_n: [i32; 3],
    pub gainmap_max_d: [u32; 3],
    pub gainmap_gamma_n: [u32; 3],
    pub gainmap_gamma_d: [u32; 3],
    pub base_offset_n: [i32; 3],
    pub base_offset_d: [u32; 3],
    pub alt_offset_n: [i32; 3],
    pub alt_offset_d: [u32; 3],
    pub use_base_color_space: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsAvifGainmapOut {
    pub display_ratio_sdr: f32,
    pub display_ratio_hdr: f32,
    pub base_is_hdr: bool,
    pub gainmap_ratio_min: [f32; 3],
    pub gainmap_ratio_max: [f32; 3],
    pub gainmap_gamma: [f32; 3],
    pub epsilon_sdr: [f32; 3],
    pub epsilon_hdr: [f32; 3],
    pub should_parse_alt_icc: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsAvifFormatPlan {
    pub mediacodec_p010: bool,
    pub rgb_depth: u32,
    pub rgb_format: i32,
    pub is_float: bool,
    pub alpha_premultiplied: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_avif_compute_origin(
    has_irot: bool,
    irot_angle: u8,
    has_imir: bool,
    imir_axis: u8,
) -> i32 {
    codecs::avif_compute_encoded_origin(has_irot, irot_angle, has_imir, imir_axis)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_avif_populate_gainmap(
    raw: *const OptBackendsAvifGainmapRaw,
    alt_icc: *const u8,
    alt_icc_len: usize,
    base_icc: *const u8,
    base_icc_len: usize,
    out: *mut OptBackendsAvifGainmapOut,
) -> bool {
    if raw.is_null() || out.is_null() {
        return false;
    }
    let r = *raw;
    let in_raw = AvifGainmapRaw {
        base_hdr_headroom_n: r.base_hdr_headroom_n,
        base_hdr_headroom_d: r.base_hdr_headroom_d,
        alt_hdr_headroom_n: r.alt_hdr_headroom_n,
        alt_hdr_headroom_d: r.alt_hdr_headroom_d,
        gainmap_min_n: r.gainmap_min_n,
        gainmap_min_d: r.gainmap_min_d,
        gainmap_max_n: r.gainmap_max_n,
        gainmap_max_d: r.gainmap_max_d,
        gainmap_gamma_n: r.gainmap_gamma_n,
        gainmap_gamma_d: r.gainmap_gamma_d,
        base_offset_n: r.base_offset_n,
        base_offset_d: r.base_offset_d,
        alt_offset_n: r.alt_offset_n,
        alt_offset_d: r.alt_offset_d,
        use_base_color_space: r.use_base_color_space,
    };
    let alt = slice_from_raw(alt_icc, alt_icc_len);
    let base = slice_from_raw(base_icc, base_icc_len);
    let Some(parsed) = codecs::avif_populate_gainmap(&in_raw, alt, base) else {
        return false;
    };
    *out = OptBackendsAvifGainmapOut {
        display_ratio_sdr: parsed.display_ratio_sdr,
        display_ratio_hdr: parsed.display_ratio_hdr,
        base_is_hdr: parsed.base_is_hdr,
        gainmap_ratio_min: parsed.gainmap_ratio_min,
        gainmap_ratio_max: parsed.gainmap_ratio_max,
        gainmap_gamma: parsed.gainmap_gamma,
        epsilon_sdr: parsed.epsilon_sdr,
        epsilon_hdr: parsed.epsilon_hdr,
        should_parse_alt_icc: parsed.should_parse_alt_icc,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_avif_encoded_color_alpha(
    alpha_present: bool,
    gainmap_only: bool,
    is_yuv400: bool,
    out_color: *mut i32,
    out_alpha: *mut i32,
) {
    let (c, a) = codecs::avif_encoded_color_alpha(alpha_present, gainmap_only, is_yuv400);
    if !out_color.is_null() {
        *out_color = c;
    }
    if !out_alpha.is_null() {
        *out_alpha = a;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_avif_should_use_cicp(
    has_icc: bool,
    transfer_characteristics: u16,
) -> bool {
    codecs::avif_should_use_cicp(has_icc, transfer_characteristics)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_avif_conversion_supported(
    dst_color_type: i32,
    encoded_is_gray: bool,
) -> bool {
    codecs::avif_conversion_supported(dst_color_type, encoded_is_gray)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_avif_plan_decode_format(
    dst_color_type: i32,
    dst_alpha_type: i32,
    out: *mut OptBackendsAvifFormatPlan,
) -> bool {
    if out.is_null() {
        return false;
    }
    let Some(plan) = codecs::avif_plan_decode_format(dst_color_type, dst_alpha_type) else {
        return false;
    };
    *out = OptBackendsAvifFormatPlan {
        mediacodec_p010: plan.mediacodec_p010,
        rgb_depth: plan.rgb_depth,
        rgb_format: plan.rgb_format,
        is_float: plan.is_float,
        alpha_premultiplied: plan.alpha_premultiplied,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_avif_repetition_count(raw: i32) -> i32 {
    codecs::avif_repetition_count(raw)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_avif_duration_ms(duration_sec: f64) -> i32 {
    codecs::avif_duration_ms(duration_sec)
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsJxlBasicInfoOut {
    pub width: i32,
    pub height: i32,
    pub encoded_color: i32,
    pub encoded_alpha: i32,
    pub bits_per_component: i32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_is_signature(data: *const u8, len: usize) -> bool {
    codecs::is_jxl_signature(slice_from_raw(data, len))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_parse_basic_info(
    xsize: u32,
    ysize: u32,
    alpha_bits: u32,
    num_color_channels: u32,
    bits_per_sample: u32,
    out: *mut OptBackendsJxlBasicInfoOut,
) -> bool {
    if out.is_null() {
        return false;
    }
    let Some(info) = codecs::jxl_parse_basic_info(
        xsize,
        ysize,
        alpha_bits,
        num_color_channels,
        bits_per_sample,
    ) else {
        return false;
    };
    *out = OptBackendsJxlBasicInfoOut {
        width: info.width,
        height: info.height,
        encoded_color: info.encoded_color,
        encoded_alpha: info.encoded_alpha,
        bits_per_component: info.bits_per_component,
    };
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_conversion_supported(
    dst_color_type: i32,
    src_is_opaque: bool,
    encoded_is_gray: bool,
    needs_color_xform: bool,
) -> bool {
    codecs::jxl_conversion_supported(
        dst_color_type,
        src_is_opaque,
        encoded_is_gray,
        needs_color_xform,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_use_half_float(
    dst_color_type: i32,
    has_color_xform: bool,
) -> bool {
    codecs::jxl_use_half_float_output(dst_color_type, has_color_xform)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_plan_frame_seek(
    last_processed: i32,
    requested: i32,
    out_need_rewind: *mut bool,
    out_skip: *mut u32,
) {
    let (rewind, skip) = codecs::jxl_plan_frame_seek(last_processed, requested);
    if !out_need_rewind.is_null() {
        *out_need_rewind = rewind;
    }
    if !out_skip.is_null() {
        *out_skip = skip;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_frame_duration_ms(
    duration: u32,
    tps_num: u32,
    tps_den: u32,
) -> i32 {
    codecs::jxl_frame_duration_ms(duration, tps_num, tps_den)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_repetition_count(
    have_animation: bool,
    num_loops: u32,
) -> i32 {
    codecs::jxl_repetition_count(have_animation, num_loops)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_clamp_callback_span(
    x: usize,
    y: usize,
    num_pixels: usize,
    width: usize,
    height: usize,
    out_clamped: *mut usize,
) -> bool {
    match codecs::jxl_clamp_callback_span(x, y, num_pixels, width, height) {
        Some(n) => {
            if !out_clamped.is_null() {
                *out_clamped = n;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_jxl_convert_row_chunk(
    dst_color_type: i32,
    premul: bool,
    src: *const u8,
    src_len: usize,
    dst: *mut u8,
    dst_len: usize,
    num_pixels: usize,
) -> bool {
    if src.is_null() || dst.is_null() {
        return false;
    }
    let src_slice = slice::from_raw_parts(src, src_len);
    let dst_slice = slice::from_raw_parts_mut(dst, dst_len);
    codecs::jxl_convert_row_chunk(dst_color_type, premul, src_slice, dst_slice, num_pixels)
}

// ============================================================================
// 5. Fontations (`SkTypeface_fontations`, `SkFontScanner_fontations`, `SkFontMgr_fontations_empty`)
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsFontationsHintingPlan {
    /// `0=None, 1=Mono, 2=Full`
    pub instance_kind: i32,
    pub do_light_hinting: bool,
    pub do_lcd_antialiasing: bool,
    pub lcd_orientation_vertical: bool,
    /// `0=ForceOff, 1=Fallback, 2=ForceForGlyf, 3=ForceForGlyfAndCff`
    pub auto_hinting_control: i32,
    pub do_linear_metrics: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsFontationsRawMetrics {
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
    pub avg_char_width: f32,
    pub max_char_width: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub x_height: f32,
    pub cap_height: f32,
    pub underline_position: f32,
    pub underline_thickness: f32,
    pub strikeout_position: f32,
    pub strikeout_thickness: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsFontationsConvMetrics {
    pub flags: u32,
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
    pub avg_char_width: f32,
    pub max_char_width: f32,
    pub x_min: f32,
    pub x_max: f32,
    pub x_height: f32,
    pub cap_height: f32,
    pub underline_thickness: f32,
    pub underline_position: f32,
    pub strikeout_thickness: f32,
    pub strikeout_position: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsFontationsAdvBits {
    pub flags: u8,
    pub font_type: u8,
    pub style: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsFontationsDesignCoord {
    pub axis: u32,
    pub value: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsFontationsColor4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

pub struct OptBackendsFontationsRadialPrepared {
    inner: PreparedRadialGradient,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_transform_to_skmatrix(
    xx: f32,
    xy: f32,
    yx: f32,
    yy: f32,
    dx: f32,
    dy: f32,
    out9: *mut f32,
) {
    if out9.is_null() {
        return;
    }
    let m = fontations::fontations_transform_to_skmatrix(xx, xy, yx, yy, dx, dy);
    slice::from_raw_parts_mut(out9, 9).copy_from_slice(&m);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_should_use_bitmap(
    has_outline_glyph: bool,
    has_alpha_mask: bool,
    has_png: bool,
    embedded_bitmap_enabled: bool,
    strike_ppem_y: f32,
    requested_scale_y: f32,
) -> bool {
    fontations::should_use_bitmap_glyph(
        has_outline_glyph,
        has_alpha_mask,
        has_png,
        embedded_bitmap_enabled,
        strike_ppem_y,
        requested_scale_y,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_filter_rec_hinting(
    hinting: u8,
    mask_format: u8,
    pre_skew_x: f32,
    p00: f32,
    p01: f32,
    p10: f32,
    p11: f32,
) -> u8 {
    fontations::filter_scaler_rec_hinting(hinting, mask_format, pre_skew_x, [[p00, p01], [p10, p11]])
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_resolve_hinting_plan(
    initial_linear_metrics: bool,
    force_autohinting: bool,
    is_android_framework: bool,
    outline_format: i32,
    hinting_reliant: bool,
    mask_format: u8,
    hinting: u8,
    lcd_vertical: bool,
) -> OptBackendsFontationsHintingPlan {
    let fmt = match outline_format {
        1 => OutlineFormatKind::Glyf,
        2 => OutlineFormatKind::Cff,
        3 => OutlineFormatKind::Cff2,
        _ => OutlineFormatKind::NoOutlines,
    };
    let p = fontations::resolve_hinting_plan(
        initial_linear_metrics,
        force_autohinting,
        is_android_framework,
        fmt,
        hinting_reliant,
        mask_format,
        hinting,
        lcd_vertical,
    );
    OptBackendsFontationsHintingPlan {
        instance_kind: p.instance_kind as i32,
        do_light_hinting: p.do_light_hinting,
        do_lcd_antialiasing: p.do_lcd_antialiasing,
        lcd_orientation_vertical: p.lcd_orientation_vertical,
        auto_hinting_control: p.auto_hinting_control as i32,
        do_linear_metrics: p.do_linear_metrics,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_resolve_glyph_advance(
    unhinted_advance: f32,
    has_adjusted_advance: bool,
    adjusted_advance: f32,
) -> f32 {
    fontations::resolve_glyph_advance(unhinted_advance, has_adjusted_advance, adjusted_advance)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_bitmap_glyph_matrix(
    remaining_m9: *const f32,
    scale_y: f32,
    upem: u16,
    ppem_y: f32,
    bearing_x: f32,
    bearing_y: f32,
    inner_bearing_x: f32,
    inner_bearing_y: f32,
    placement_origin_bottom_left: bool,
    bounds_height: f32,
    is_subpixel: bool,
    sub_x: f32,
    sub_y: f32,
    out_m9: *mut f32,
) {
    if remaining_m9.is_null() || out_m9.is_null() {
        return;
    }
    let mut rem = [0.0f32; 9];
    rem.copy_from_slice(slice::from_raw_parts(remaining_m9, 9));
    let res = fontations::compute_bitmap_glyph_matrix(
        rem,
        scale_y,
        upem,
        ppem_y,
        bearing_x,
        bearing_y,
        inner_bearing_x,
        inner_bearing_y,
        placement_origin_bottom_left,
        bounds_height,
        is_subpixel,
        sub_x,
        sub_y,
    );
    slice::from_raw_parts_mut(out_m9, 9).copy_from_slice(&res);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_convert_font_metrics(
    raw: *const OptBackendsFontationsRawMetrics,
    has_fvar: bool,
    has_h_height: bool,
    h_height: f32,
    has_x_height: bool,
    x_height: f32,
    out: *mut OptBackendsFontationsConvMetrics,
) {
    if raw.is_null() || out.is_null() {
        return;
    }
    let r = *raw;
    let m = RawFontationsMetrics {
        top: r.top,
        ascent: r.ascent,
        descent: r.descent,
        bottom: r.bottom,
        leading: r.leading,
        avg_char_width: r.avg_char_width,
        max_char_width: r.max_char_width,
        x_min: r.x_min,
        x_max: r.x_max,
        x_height: r.x_height,
        cap_height: r.cap_height,
        underline_position: r.underline_position,
        underline_thickness: r.underline_thickness,
        strikeout_position: r.strikeout_position,
        strikeout_thickness: r.strikeout_thickness,
    };
    let conv = fontations::convert_font_metrics(
        &m,
        has_fvar,
        if has_h_height { Some(h_height) } else { None },
        if has_x_height { Some(x_height) } else { None },
    );
    *out = OptBackendsFontationsConvMetrics {
        flags: conv.flags,
        top: conv.top,
        ascent: conv.ascent,
        descent: conv.descent,
        bottom: conv.bottom,
        leading: conv.leading,
        avg_char_width: conv.avg_char_width,
        max_char_width: conv.max_char_width,
        x_min: conv.x_min,
        x_max: conv.x_max,
        x_height: conv.x_height,
        cap_height: conv.cap_height,
        underline_thickness: conv.underline_thickness,
        underline_position: conv.underline_position,
        strikeout_thickness: conv.strikeout_thickness,
        strikeout_position: conv.strikeout_position,
    };
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_advanced_metrics_bits(
    is_embeddable: bool,
    is_subsettable: bool,
    has_fvar: bool,
    outline_format: i32,
    is_fixed_pitch: bool,
    is_italic: bool,
    is_serif: bool,
    is_script: bool,
) -> OptBackendsFontationsAdvBits {
    let fmt = match outline_format {
        1 => OutlineFormatKind::Glyf,
        2 => OutlineFormatKind::Cff,
        3 => OutlineFormatKind::Cff2,
        _ => OutlineFormatKind::NoOutlines,
    };
    let b = fontations::compute_advanced_metrics_bits(
        is_embeddable,
        is_subsettable,
        has_fvar,
        fmt,
        is_fixed_pitch,
        is_italic,
        is_serif,
        is_script,
    );
    OptBackendsFontationsAdvBits {
        flags: b.flags,
        font_type: b.font_type,
        style: b.style,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_fuse_variation_coords(
    base: *mut OptBackendsFontationsDesignCoord,
    base_len: usize,
    overrides: *const OptBackendsFontationsDesignCoord,
    override_len: usize,
) {
    if base.is_null() || base_len == 0 || overrides.is_null() || override_len == 0 {
        return;
    }
    let base_slice = slice::from_raw_parts_mut(base, base_len);
    let ov_slice = slice::from_raw_parts(overrides, override_len);
    let mut b_vec: Vec<DesignCoordinate> = base_slice
        .iter()
        .map(|c| DesignCoordinate {
            axis: c.axis,
            value: c.value,
        })
        .collect();
    let o_vec: Vec<DesignCoordinate> = ov_slice
        .iter()
        .map(|c| DesignCoordinate {
            axis: c.axis,
            value: c.value,
        })
        .collect();
    fontations::fuse_variation_coordinates(&mut b_vec, &o_vec);
    for (dst, src) in base_slice.iter_mut().zip(b_vec.iter()) {
        dst.value = src.value;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_scanner_num_faces(raw_num_fonts: u32) -> i32 {
    fontations::scanner_num_faces(raw_num_fonts)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_scanner_shifted_index(
    face_index: i32,
    instance_index: i32,
) -> u32 {
    fontations::scanner_shifted_index(face_index, instance_index)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_colr_blend_mode(composite_mode: u16) -> u8 {
    fontations::colr_to_sk_blend_mode(composite_mode)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_colr_tile_mode(extend_mode: u8) -> u8 {
    fontations::colr_to_sk_tile_mode(extend_mode)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_resolve_palette_color(
    palette: *const u32,
    palette_len: usize,
    foreground_color: u32,
    palette_index: u16,
    alpha: f32,
    out_rgba4: *mut f32,
) {
    if out_rgba4.is_null() {
        return;
    }
    let pal = slice_from_raw(palette, palette_len);
    let rgba = fontations::resolve_palette_color(pal, foreground_color, palette_index, alpha);
    slice::from_raw_parts_mut(out_rgba4, 4).copy_from_slice(&rgba);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_prepare_radial(
    start_x: f32,
    start_y: f32,
    start_r: f32,
    end_x: f32,
    end_y: f32,
    end_r: f32,
    tile_mode: u8,
    stops: *const f32,
    colors: *const OptBackendsFontationsColor4f,
    count: usize,
) -> *mut OptBackendsFontationsRadialPrepared {
    let s_vec = slice_from_raw(stops, count).to_vec();
    let c_vec: Vec<[f32; 4]> = slice_from_raw(colors, count)
        .iter()
        .map(|c| [c.r, c.g, c.b, c.a])
        .collect();
    let prepared = fontations::prepare_radial_gradient(
        [start_x, start_y],
        start_r,
        [end_x, end_y],
        end_r,
        tile_mode,
        s_vec,
        c_vec,
    );
    Box::into_raw(Box::new(OptBackendsFontationsRadialPrepared {
        inner: prepared,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_radial_destroy(
    p: *mut OptBackendsFontationsRadialPrepared,
) {
    if !p.is_null() {
        drop(Box::from_raw(p));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_radial_header(
    p: *const OptBackendsFontationsRadialPrepared,
    out_transparent_noop: *mut bool,
    out_start_x: *mut f32,
    out_start_y: *mut f32,
    out_start_r: *mut f32,
    out_end_x: *mut f32,
    out_end_y: *mut f32,
    out_end_r: *mut f32,
    out_stop_count: *mut usize,
) -> bool {
    let Some(r) = p.as_ref() else {
        return false;
    };
    if !out_transparent_noop.is_null() {
        *out_transparent_noop = r.inner.transparent_noop;
    }
    if !out_start_x.is_null() {
        *out_start_x = r.inner.start[0];
    }
    if !out_start_y.is_null() {
        *out_start_y = r.inner.start[1];
    }
    if !out_start_r.is_null() {
        *out_start_r = r.inner.start_radius;
    }
    if !out_end_x.is_null() {
        *out_end_x = r.inner.end[0];
    }
    if !out_end_y.is_null() {
        *out_end_y = r.inner.end[1];
    }
    if !out_end_r.is_null() {
        *out_end_r = r.inner.end_radius;
    }
    if !out_stop_count.is_null() {
        *out_stop_count = r.inner.stops.len();
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_fontations_radial_copy_stops(
    p: *const OptBackendsFontationsRadialPrepared,
    out_stops: *mut f32,
    out_colors: *mut OptBackendsFontationsColor4f,
    count: usize,
) {
    let Some(r) = p.as_ref() else {
        return;
    };
    let n = count.min(r.inner.stops.len()).min(r.inner.colors.len());
    if !out_stops.is_null() && n > 0 {
        slice::from_raw_parts_mut(out_stops, n).copy_from_slice(&r.inner.stops[..n]);
    }
    if !out_colors.is_null() && n > 0 {
        let dst = slice::from_raw_parts_mut(out_colors, n);
        for (i, c) in r.inner.colors.iter().take(n).enumerate() {
            dst[i] = OptBackendsFontationsColor4f {
                r: c[0],
                g: c[1],
                b: c[2],
                a: c[3],
            };
        }
    }
}

// ============================================================================
// 6. Optional SkUnicode backends
// ============================================================================

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsClientLineBreak {
    pub pos: usize,
    pub is_hard: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct OptBackendsBidiRegion {
    pub start: usize,
    pub end: usize,
    pub level: u8,
}

#[repr(C)]
pub struct OptBackendsBidiRegions {
    pub ptr: *mut OptBackendsBidiRegion,
    pub len: usize,
    pub cap: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_free_bidi_regions(buf: OptBackendsBidiRegions) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_compute_utf16_flags_hardcoded(
    utf16: *const u16,
    len: usize,
    out_flags: *mut u32,
) {
    if out_flags.is_null() {
        return;
    }
    let src = slice_from_raw(utf16, len);
    let flags = unicode_opt::compute_utf16_flags_hardcoded(src);
    slice::from_raw_parts_mut(out_flags, flags.len()).copy_from_slice(&flags);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_compute_utf8_flags_client(
    utf8: *mut u8,
    len: usize,
    replace_tabs: bool,
    lbs: *const OptBackendsClientLineBreak,
    lb_len: usize,
    gbs: *const usize,
    gb_len: usize,
    out_flags: *mut u32,
) {
    if out_flags.is_null() {
        return;
    }
    let text = if utf8.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(utf8, len)
    };
    let line_breaks: Vec<ClientLineBreak> = slice_from_raw(lbs, lb_len)
        .iter()
        .map(|lb| ClientLineBreak {
            pos: lb.pos,
            is_hard: lb.is_hard,
        })
        .collect();
    let grapheme_breaks = slice_from_raw(gbs, gb_len);
    let flags = unicode_opt::compute_utf8_flags_client(
        text,
        replace_tabs,
        &line_breaks,
        grapheme_breaks,
    );
    slice::from_raw_parts_mut(out_flags, flags.len()).copy_from_slice(&flags);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_compute_utf16_flags_client(
    utf16: *const u16,
    len: usize,
    lbs: *const OptBackendsClientLineBreak,
    lb_len: usize,
    gbs: *const usize,
    gb_len: usize,
    out_flags: *mut u32,
) {
    if out_flags.is_null() {
        return;
    }
    let text = slice_from_raw(utf16, len);
    let line_breaks: Vec<ClientLineBreak> = slice_from_raw(lbs, lb_len)
        .iter()
        .map(|lb| ClientLineBreak {
            pos: lb.pos,
            is_hard: lb.is_hard,
        })
        .collect();
    let grapheme_breaks = slice_from_raw(gbs, gb_len);
    let flags = unicode_opt::compute_utf16_flags_client(text, &line_breaks, grapheme_breaks);
    slice::from_raw_parts_mut(out_flags, flags.len()).copy_from_slice(&flags);
}

pub struct OptBackendsClientBreakIter {
    inner: ClientBreakIteratorState,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_client_break_create(
    lbs: *const OptBackendsClientLineBreak,
    lb_len: usize,
) -> *mut OptBackendsClientBreakIter {
    let line_breaks: Vec<ClientLineBreak> = slice_from_raw(lbs, lb_len)
        .iter()
        .map(|lb| ClientLineBreak {
            pos: lb.pos,
            is_hard: lb.is_hard,
        })
        .collect();
    Box::into_raw(Box::new(OptBackendsClientBreakIter {
        inner: ClientBreakIteratorState::new(line_breaks),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_client_break_destroy(
    it: *mut OptBackendsClientBreakIter,
) {
    if !it.is_null() {
        drop(Box::from_raw(it));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_client_break_set_range(
    it: *mut OptBackendsClientBreakIter,
    start: usize,
    len: usize,
) {
    if let Some(i) = it.as_mut() {
        i.inner.set_range(start, len);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_client_break_first(
    it: *mut OptBackendsClientBreakIter,
) -> i32 {
    it.as_mut().map(|i| i.inner.first()).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_client_break_current(
    it: *const OptBackendsClientBreakIter,
) -> i32 {
    it.as_ref().map(|i| i.inner.current()).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_client_break_next(
    it: *const OptBackendsClientBreakIter,
) -> i32 {
    it.as_ref().map(|i| i.inner.next()).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_client_break_status(
    it: *const OptBackendsClientBreakIter,
) -> i32 {
    it.as_ref().map(|i| i.inner.status()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_client_break_is_done(
    it: *const OptBackendsClientBreakIter,
) -> bool {
    it.as_ref().map(|i| i.inner.is_done()).unwrap_or(true)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_icu4x_is_hard_break(line_break_val: u8) -> bool {
    unicode_opt::icu4x_is_hard_break_prop(line_break_val)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_icu4x_extract_bidi_regions(
    levels: *const u8,
    len: usize,
) -> OptBackendsBidiRegions {
    let lvls = slice_from_raw(levels, len);
    let mut regions: Vec<OptBackendsBidiRegion> = unicode_opt::icu4x_extract_bidi_regions(lvls)
        .into_iter()
        .map(|r| OptBackendsBidiRegion {
            start: r.start,
            end: r.end,
            level: r.level,
        })
        .collect();
    let out = OptBackendsBidiRegions {
        ptr: regions.as_mut_ptr(),
        len: regions.len(),
        cap: regions.capacity(),
    };
    std::mem::forget(regions);
    out
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_icu4x_bidi_level_at(
    regions: *const OptBackendsBidiRegion,
    len: usize,
    pos: usize,
) -> u8 {
    let raw = slice_from_raw(regions, len);
    let regs: Vec<BidiRegion> = raw
        .iter()
        .map(|r| BidiRegion {
            start: r.start,
            end: r.end,
            level: r.level,
        })
        .collect();
    unicode_opt::icu4x_bidi_level_at(&regs, pos)
}

pub type OptBackendsIcu4xClassifyFn = Option<
    unsafe extern "C" fn(
        ctx: *mut c_void,
        unichar: i32,
        out_hard_break: *mut bool,
        out_space: *mut bool,
        out_whitespace: *mut bool,
        out_control: *mut bool,
    ),
>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_icu4x_mark_characters(
    utf8: *mut u8,
    len: usize,
    replace_tabs: bool,
    out_flags: *mut u32,
    ctx: *mut c_void,
    classify_cb: OptBackendsIcu4xClassifyFn,
) {
    let Some(cb) = classify_cb else {
        return;
    };
    if out_flags.is_null() {
        return;
    }
    let text = if utf8.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(utf8, len)
    };
    let flags = slice::from_raw_parts_mut(out_flags, len + 1);
    unicode_opt::icu4x_mark_characters_with(text, replace_tabs, flags, |cp| {
        let mut hb = false;
        let mut sp = false;
        let mut ws = false;
        let mut ctrl = false;
        cb(ctx, cp, &mut hb, &mut sp, &mut ws, &mut ctrl);
        (hb, sp, ws, ctrl)
    });
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_ends_hard_break(
    utf8: *const u8,
    len: usize,
    segment_start: usize,
    line_break_end: usize,
) -> bool {
    unicode_opt::libgrapheme_segment_ends_with_hard_break(
        slice_from_raw(utf8, len),
        segment_start,
        line_break_end,
    )
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_mark_characters(
    utf8: *mut u8,
    len: usize,
    replace_tabs: bool,
    out_flags: *mut u32,
) {
    if out_flags.is_null() {
        return;
    }
    let text = if utf8.is_null() || len == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(utf8, len)
    };
    let flags = slice::from_raw_parts_mut(out_flags, len + 1);
    unicode_opt::libgrapheme_mark_characters(text, replace_tabs, flags);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_map_words_to_utf16(
    utf8: *const u8,
    len: usize,
    utf8_breaks: *const usize,
    break_count: usize,
    out_utf16_breaks: *mut usize,
) -> bool {
    let Some(map) = unicode_opt::utf8_to_utf16_offset_map(slice_from_raw(utf8, len)) else {
        return false;
    };
    let breaks = slice_from_raw(utf8_breaks, break_count);
    if out_utf16_breaks.is_null() && break_count > 0 {
        return false;
    }
    let dst = if break_count == 0 {
        &mut []
    } else {
        slice::from_raw_parts_mut(out_utf16_breaks, break_count)
    };
    for (i, &b) in breaks.iter().enumerate() {
        let Some(&u16_pos) = map.get(&b) else {
            return false;
        };
        dst[i] = u16_pos;
    }
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_compute_utf8_words(
    utf8: *const u8,
    len: usize,
    line_breaks: *const usize,
    lb_count: usize,
) -> OptBackendsUsizeVec {
    let words = unicode_opt::libgrapheme_compute_utf8_words(
        slice_from_raw(utf8, len),
        slice_from_raw(line_breaks, lb_count),
    );
    if words.is_empty() {
        OptBackendsUsizeVec::empty()
    } else {
        OptBackendsUsizeVec::from_vec(words)
    }
}

pub struct OptBackendsLibgraphemeBreakIter {
    inner: LibgraphemeBreakIteratorState,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_break_create(
) -> *mut OptBackendsLibgraphemeBreakIter {
    Box::into_raw(Box::new(OptBackendsLibgraphemeBreakIter {
        inner: LibgraphemeBreakIteratorState::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_break_destroy(
    it: *mut OptBackendsLibgraphemeBreakIter,
) {
    if !it.is_null() {
        drop(Box::from_raw(it));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_break_reset(
    it: *mut OptBackendsLibgraphemeBreakIter,
    lbs: *const OptBackendsClientLineBreak,
    lb_len: usize,
) {
    if let Some(i) = it.as_mut() {
        let pairs: Vec<(usize, bool)> = slice_from_raw(lbs, lb_len)
            .iter()
            .map(|lb| (lb.pos, lb.is_hard))
            .collect();
        i.inner.reset_with_breaks(&pairs);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_break_first(
    it: *mut OptBackendsLibgraphemeBreakIter,
) -> i32 {
    it.as_mut().map(|i| i.inner.first()).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_break_current(
    it: *const OptBackendsLibgraphemeBreakIter,
) -> i32 {
    it.as_ref().map(|i| i.inner.current()).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_break_next(
    it: *mut OptBackendsLibgraphemeBreakIter,
) -> i32 {
    it.as_mut().map(|i| i.inner.next()).unwrap_or(-1)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_break_status(
    it: *const OptBackendsLibgraphemeBreakIter,
) -> i32 {
    it.as_ref().map(|i| i.inner.status()).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_libgrapheme_break_is_done(
    it: *const OptBackendsLibgraphemeBreakIter,
) -> bool {
    it.as_ref().map(|i| i.inner.is_done()).unwrap_or(true)
}

pub struct OptBackendsIcuRuntimeResolver {
    inner: IcuRuntimeResolver,
}

pub type OptBackendsIcuDlsymFn =
    Option<unsafe extern "C" fn(ctx: *mut c_void, symbol: *const c_char) -> *mut c_void>;

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_icu_runtime_create(
) -> *mut OptBackendsIcuRuntimeResolver {
    Box::into_raw(Box::new(OptBackendsIcuRuntimeResolver {
        inner: IcuRuntimeResolver::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_icu_runtime_destroy(
    r: *mut OptBackendsIcuRuntimeResolver,
) {
    if !r.is_null() {
        drop(Box::from_raw(r));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_icu_runtime_resolve(
    r: *mut OptBackendsIcuRuntimeResolver,
    base_name: *const c_char,
    required: bool,
    ctx: *mut c_void,
    dlsym_cb: OptBackendsIcuDlsymFn,
) -> *mut c_void {
    let (Some(resolver), Some(cb)) = (r.as_mut(), dlsym_cb) else {
        return ptr::null_mut();
    };
    let name = cstr_to_str(base_name);
    resolver
        .inner
        .resolve_symbol(name, required, |sym| {
            let Ok(cs) = CString::new(sym) else {
                return None;
            };
            let addr = cb(ctx, cs.as_ptr());
            if addr.is_null() {
                None
            } else {
                Some(addr)
            }
        })
        .unwrap_or(ptr::null_mut())
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_icu_runtime_is_complete(
    r: *const OptBackendsIcuRuntimeResolver,
    has_ubrk_clone: bool,
    has_ubrk_safe_clone: bool,
) -> bool {
    r.as_ref()
        .map(|res| res.inner.is_complete(has_ubrk_clone, has_ubrk_safe_clone))
        .unwrap_or(false)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_opt_unicode_bidi_subset_should_reorder(
    levels_count: i32,
    has_run_levels: bool,
) -> bool {
    unicode_opt::bidi_subset_should_reorder(levels_count, has_run_levels)
}
