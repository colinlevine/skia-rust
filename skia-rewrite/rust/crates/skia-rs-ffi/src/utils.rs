//! FFI exports for `skia-rs-utils` (Phase 6A.6):
//! - `camera` (`SkCamera.cpp`)
//! - `json_writer` (`SkJSONWriter.cpp`)
//! - `parse` (`SkParse.cpp`)
//! - `parse_color` (`SkParseColor.cpp`)
//! - `patch_utils` (`SkPatchUtils.cpp`)
//! - `poly_utils` (`SkPolyUtils.cpp`)
//! - `shader_utils` (`SkShaderUtils.cpp`)
//!
//! `unsafe` is strictly confined to this FFI boundary; all logic runs in
//! `#![forbid(unsafe_code)]` Rust inside `skia-rs-utils`.

use std::ffi::{c_char, c_void, CStr};
use std::ptr;
use std::slice;

use skia_rs_geometry::{matrix::UNKNOWN_MASK, M44, Matrix, Point, Rect, V3};
use skia_rs_utils::{
    camera::{self, Camera3D, Patch3D},
    json_writer, parse, parse_color, patch_utils,
    poly_utils::{self, PolyOutputAction},
    shader_utils,
};

// ===========================================================================
// Crate-prefixed #[repr(C)] FFI types (`Utils*`)
// ===========================================================================

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsPoint {
    pub x: f32,
    pub y: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsISize {
    pub width: i32,
    pub height: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsRect {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsV3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsM44 {
    pub mat: [f32; 16],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsMatrix {
    pub mat: [f32; 9],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsPatch3D {
    pub u: UtilsV3,
    pub v: UtilsV3,
    pub origin: UtilsV3,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsCamera3D {
    pub location: UtilsV3,
    pub axis: UtilsV3,
    pub zenith: UtilsV3,
    pub observer: UtilsV3,
    pub orientation: [f32; 9],
    pub need_to_update: bool,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsPMColor4f {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Default)]
pub struct UtilsPatchLodPlan {
    pub lod_x: i32,
    pub lod_y: i32,
    pub vertex_count: i32,
    pub index_count: i32,
}

#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UtilsPolyOutputAction {
    Unchanged = 0,
    Append = 1,
    Replace = 2,
}

// ===========================================================================
// Opaque heap wrappers returned to C++
// ===========================================================================

pub struct UtilsBytes(Vec<u8>);

pub struct UtilsPolyOffsetOut {
    success: bool,
    action: UtilsPolyOutputAction,
    points: Vec<UtilsPoint>,
    indices: Vec<i32>,
}

pub struct UtilsTriangulateOut {
    success: bool,
    indices: Vec<u16>,
}

// ===========================================================================
// Internal conversions
// ===========================================================================

#[inline]
fn pt_from_ffi(p: UtilsPoint) -> Point {
    Point::new(p.x, p.y)
}

#[inline]
fn pt_to_ffi(p: Point) -> UtilsPoint {
    UtilsPoint { x: p.x, y: p.y }
}

#[inline]
fn v3_from_ffi(v: UtilsV3) -> V3 {
    V3::new(v.x, v.y, v.z)
}

#[inline]
fn v3_to_ffi(v: V3) -> UtilsV3 {
    UtilsV3 {
        x: v.x,
        y: v.y,
        z: v.z,
    }
}

#[inline]
fn patch3d_from_ffi(p: UtilsPatch3D) -> Patch3D {
    Patch3D {
        u: v3_from_ffi(p.u),
        v: v3_from_ffi(p.v),
        origin: v3_from_ffi(p.origin),
    }
}

#[inline]
fn patch3d_to_ffi(p: Patch3D) -> UtilsPatch3D {
    UtilsPatch3D {
        u: v3_to_ffi(p.u),
        v: v3_to_ffi(p.v),
        origin: v3_to_ffi(p.origin),
    }
}

#[inline]
fn camera3d_from_ffi(c: UtilsCamera3D) -> Camera3D {
    Camera3D {
        location: v3_from_ffi(c.location),
        axis: v3_from_ffi(c.axis),
        zenith: v3_from_ffi(c.zenith),
        observer: v3_from_ffi(c.observer),
        orientation: c.orientation,
        need_to_update: c.need_to_update,
    }
}

#[inline]
fn camera3d_to_ffi(c: Camera3D) -> UtilsCamera3D {
    UtilsCamera3D {
        location: v3_to_ffi(c.location),
        axis: v3_to_ffi(c.axis),
        zenith: v3_to_ffi(c.zenith),
        observer: v3_to_ffi(c.observer),
        orientation: c.orientation,
        need_to_update: c.need_to_update,
    }
}

#[inline]
unsafe fn cstr_bytes<'a>(ptr: *const c_char) -> &'a [u8] {
    if ptr.is_null() {
        &[]
    } else {
        CStr::from_ptr(ptr).to_bytes()
    }
}

#[inline]
unsafe fn write_bytes_to_buf(src: &[u8], dst: *mut u8, cap: usize) -> usize {
    let n = src.len().min(cap);
    if !dst.is_null() && n > 0 {
        ptr::copy_nonoverlapping(src.as_ptr(), dst, n);
    }
    n
}

// ===========================================================================
// 0. Opaque UtilsBytes helpers
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_utils_bytes_data(b: *const UtilsBytes) -> *const u8 {
    if b.is_null() {
        return ptr::null();
    }
    unsafe { (*b).0.as_ptr() }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_bytes_len(b: *const UtilsBytes) -> usize {
    if b.is_null() {
        return 0;
    }
    unsafe { (*b).0.len() }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_bytes_free(b: *mut UtilsBytes) {
    if !b.is_null() {
        unsafe {
            drop(Box::from_raw(b));
        }
    }
}

// ===========================================================================
// 1. Camera (`SkCamera.cpp`)
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch3d_reset(patch: *mut UtilsPatch3D) {
    if patch.is_null() {
        return;
    }
    unsafe {
        *patch = patch3d_to_ffi(Patch3D::new());
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch3d_transform(
    src: *const UtilsPatch3D,
    m: *const UtilsM44,
    dst: *mut UtilsPatch3D,
) {
    if src.is_null() || m.is_null() || dst.is_null() {
        return;
    }
    unsafe {
        let p = patch3d_from_ffi(*src);
        let m44 = M44 { mat: (*m).mat };
        *dst = patch3d_to_ffi(p.transform(&m44));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch3d_dot_with(
    patch: *const UtilsPatch3D,
    dx: f32,
    dy: f32,
    dz: f32,
) -> f32 {
    if patch.is_null() {
        return 0.0;
    }
    unsafe { patch3d_from_ffi(*patch).dot_with(dx, dy, dz) }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_camera3d_reset(cam: *mut UtilsCamera3D) {
    if cam.is_null() {
        return;
    }
    unsafe {
        *cam = camera3d_to_ffi(Camera3D::new());
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_camera3d_do_update(cam: *mut UtilsCamera3D) {
    if cam.is_null() {
        return;
    }
    unsafe {
        let mut c = camera3d_from_ffi(*cam);
        c.do_update();
        *cam = camera3d_to_ffi(c);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_camera3d_patch_to_matrix(
    cam: *mut UtilsCamera3D,
    patch: *const UtilsPatch3D,
    out_mat9: *mut f32,
) {
    if cam.is_null() || patch.is_null() || out_mat9.is_null() {
        return;
    }
    unsafe {
        let mut c = camera3d_from_ffi(*cam);
        let p = patch3d_from_ffi(*patch);
        let m9 = c.patch_to_matrix(&p);
        *cam = camera3d_to_ffi(c);
        ptr::copy_nonoverlapping(m9.as_ptr(), out_mat9, 9);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_m44_pre_translate(m: *mut UtilsM44, x: f32, y: f32, z: f32) {
    if m.is_null() {
        return;
    }
    unsafe {
        let mut m44 = M44 { mat: (*m).mat };
        m44.pre_translate(x, y, z);
        (*m).mat = m44.mat;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_m44_pre_rotate_x(m: *mut UtilsM44, deg: f32) {
    if m.is_null() {
        return;
    }
    unsafe {
        let mut m44 = M44 { mat: (*m).mat };
        camera::m44_pre_rotate_x(&mut m44, deg);
        (*m).mat = m44.mat;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_m44_pre_rotate_y(m: *mut UtilsM44, deg: f32) {
    if m.is_null() {
        return;
    }
    unsafe {
        let mut m44 = M44 { mat: (*m).mat };
        camera::m44_pre_rotate_y(&mut m44, deg);
        (*m).mat = m44.mat;
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_m44_pre_rotate_z(m: *mut UtilsM44, deg: f32) {
    if m.is_null() {
        return;
    }
    unsafe {
        let mut m44 = M44 { mat: (*m).mat };
        camera::m44_pre_rotate_z(&mut m44, deg);
        (*m).mat = m44.mat;
    }
}

// ===========================================================================
// 2. JSONWriter (`SkJSONWriter.cpp`)
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_utils_json_format_s64(
    value: i64,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let s = json_writer::format_s64(value);
    unsafe { write_bytes_to_buf(s.as_bytes(), out_buf, cap) }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_json_format_u64(
    value: u64,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let s = json_writer::format_u64(value);
    unsafe { write_bytes_to_buf(s.as_bytes(), out_buf, cap) }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_json_format_hex_u64(
    value: u64,
    out_buf: *mut u8,
    cap: usize,
) -> usize {
    let s = json_writer::format_hex_u64(value);
    unsafe { write_bytes_to_buf(s.as_bytes(), out_buf, cap) }
}

// ===========================================================================
// 3 & 4. Parse & ParseColor (`SkParse.cpp`, `SkParseColor.cpp`)
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_count(str_ptr: *const c_char) -> i32 {
    let bytes = unsafe { cstr_bytes(str_ptr) };
    parse::count(bytes)
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_count_sep(str_ptr: *const c_char, sep: c_char) -> i32 {
    let bytes = unsafe { cstr_bytes(str_ptr) };
    parse::count_sep(bytes, sep as u8)
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_find_hex(
    str_ptr: *const c_char,
    value_out: *mut u32,
) -> *const c_char {
    if str_ptr.is_null() {
        return ptr::null();
    }
    let bytes = unsafe { cstr_bytes(str_ptr) };
    match parse::find_hex(bytes) {
        Some((v, off)) => {
            if !value_out.is_null() {
                unsafe {
                    *value_out = v;
                }
            }
            unsafe { str_ptr.add(off) }
        }
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_find_s32(
    str_ptr: *const c_char,
    value_out: *mut i32,
) -> *const c_char {
    if str_ptr.is_null() {
        return ptr::null();
    }
    let bytes = unsafe { cstr_bytes(str_ptr) };
    match parse::find_s32(bytes) {
        Some((v, off)) => {
            if !value_out.is_null() {
                unsafe {
                    *value_out = v;
                }
            }
            unsafe { str_ptr.add(off) }
        }
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_find_scalar(
    str_ptr: *const c_char,
    value_out: *mut f32,
) -> *const c_char {
    if str_ptr.is_null() {
        return ptr::null();
    }
    let bytes = unsafe { cstr_bytes(str_ptr) };
    match parse::find_scalar(bytes) {
        Some((v, off)) => {
            if !value_out.is_null() {
                unsafe {
                    *value_out = v;
                }
            }
            unsafe { str_ptr.add(off) }
        }
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_find_scalars(
    str_ptr: *const c_char,
    values_out: *mut f32,
    count: i32,
) -> *const c_char {
    if str_ptr.is_null() || count < 0 {
        return ptr::null();
    }
    let n = count as usize;
    let bytes = unsafe { cstr_bytes(str_ptr) };
    let out_slice = if values_out.is_null() || n == 0 {
        None
    } else {
        Some(unsafe { slice::from_raw_parts_mut(values_out, n) })
    };
    match parse::find_scalars(bytes, out_slice, n) {
        Some(off) => unsafe { str_ptr.add(off) },
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_find_bool(
    str_ptr: *const c_char,
    value_out: *mut bool,
) -> bool {
    if str_ptr.is_null() {
        return false;
    }
    let bytes = unsafe { cstr_bytes(str_ptr) };
    match parse::find_bool(bytes) {
        Some(v) => {
            if !value_out.is_null() {
                unsafe {
                    *value_out = v;
                }
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_find_list(
    target: *const c_char,
    list: *const c_char,
) -> i32 {
    if target.is_null() || list.is_null() {
        return -1;
    }
    let t = unsafe { cstr_bytes(target) };
    let l = unsafe { cstr_bytes(list) };
    parse::find_list(t, l)
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_find_named_color(
    name: *const c_char,
    len: usize,
    color_out: *mut u32,
) -> *const c_char {
    if name.is_null() {
        return ptr::null();
    }
    let bytes = if len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(name as *const u8, len) }
    };
    match parse_color::find_named_color(bytes) {
        Some(c) => {
            if !color_out.is_null() {
                unsafe {
                    *color_out = c;
                }
            }
            unsafe { name.add(len) }
        }
        None => ptr::null(),
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_parse_find_color(
    value: *const c_char,
    color_inout: *mut u32,
) -> *const c_char {
    if value.is_null() || color_inout.is_null() {
        return ptr::null();
    }
    let bytes = unsafe { cstr_bytes(value) };
    let old_color = unsafe { *color_inout };
    match parse_color::find_color(bytes, old_color) {
        Some((c, off)) => {
            unsafe {
                *color_inout = c;
                value.add(off)
            }
        }
        None => ptr::null(),
    }
}

// ===========================================================================
// 5. PatchUtils (`SkPatchUtils.cpp`)
// ===========================================================================

#[inline]
unsafe fn read_cubics(cubics: *const UtilsPoint) -> [Point; 12] {
    let s = slice::from_raw_parts(cubics, 12);
    let mut out = [Point::ZERO; 12];
    for i in 0..12 {
        out[i] = pt_from_ffi(s[i]);
    }
    out
}

#[inline]
unsafe fn write_cubic4(dst: *mut UtilsPoint, pts: [Point; 4]) {
    let out = slice::from_raw_parts_mut(dst, 4);
    for i in 0..4 {
        out[i] = pt_to_ffi(pts[i]);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch_get_top_cubic(
    cubics: *const UtilsPoint,
    out_pts: *mut UtilsPoint,
) {
    if cubics.is_null() || out_pts.is_null() {
        return;
    }
    unsafe {
        let c = read_cubics(cubics);
        write_cubic4(out_pts, patch_utils::get_top_cubic(&c));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch_get_bottom_cubic(
    cubics: *const UtilsPoint,
    out_pts: *mut UtilsPoint,
) {
    if cubics.is_null() || out_pts.is_null() {
        return;
    }
    unsafe {
        let c = read_cubics(cubics);
        write_cubic4(out_pts, patch_utils::get_bottom_cubic(&c));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch_get_left_cubic(
    cubics: *const UtilsPoint,
    out_pts: *mut UtilsPoint,
) {
    if cubics.is_null() || out_pts.is_null() {
        return;
    }
    unsafe {
        let c = read_cubics(cubics);
        write_cubic4(out_pts, patch_utils::get_left_cubic(&c));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch_get_right_cubic(
    cubics: *const UtilsPoint,
    out_pts: *mut UtilsPoint,
) {
    if cubics.is_null() || out_pts.is_null() {
        return;
    }
    unsafe {
        let c = read_cubics(cubics);
        write_cubic4(out_pts, patch_utils::get_right_cubic(&c));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch_get_level_of_detail(
    cubics: *const UtilsPoint,
    matrix: *const UtilsMatrix,
) -> UtilsISize {
    if cubics.is_null() || matrix.is_null() {
        return UtilsISize {
            width: 0,
            height: 0,
        };
    }
    unsafe {
        let c = read_cubics(cubics);
        let m = Matrix {
            mat: (*matrix).mat,
            type_mask: UNKNOWN_MASK,
        };
        let sz = patch_utils::get_level_of_detail(&c, &m);
        UtilsISize {
            width: sz.width,
            height: sz.height,
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch_compute_lod_plan(
    lod_x: i32,
    lod_y: i32,
    out_plan: *mut UtilsPatchLodPlan,
) -> bool {
    match patch_utils::compute_lod_plan(lod_x, lod_y) {
        Some(p) => {
            if !out_plan.is_null() {
                unsafe {
                    *out_plan = UtilsPatchLodPlan {
                        lod_x: p.lod_x,
                        lod_y: p.lod_y,
                        vertex_count: p.vertex_count,
                        index_count: p.index_count,
                    };
                }
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_patch_fill_mesh(
    cubics: *const UtilsPoint,
    corner_colors: *const UtilsPMColor4f,
    tex_coords: *const UtilsPoint,
    lod_x: i32,
    lod_y: i32,
    out_positions: *mut UtilsPoint,
    out_colors: *mut UtilsPMColor4f,
    out_tex_coords: *mut UtilsPoint,
    out_indices: *mut u16,
) {
    if cubics.is_null() || out_positions.is_null() || out_indices.is_null() || lod_x < 1 || lod_y < 1
    {
        return;
    }
    let vertex_count = ((lod_x as usize) + 1) * ((lod_y as usize) + 1);
    let index_count = (lod_x as usize) * (lod_y as usize) * 6;

    unsafe {
        let c = read_cubics(cubics);
        let cc_opt = if corner_colors.is_null() {
            None
        } else {
            let s = slice::from_raw_parts(corner_colors, 4);
            Some([
                [s[0].r, s[0].g, s[0].b, s[0].a],
                [s[1].r, s[1].g, s[1].b, s[1].a],
                [s[2].r, s[2].g, s[2].b, s[2].a],
                [s[3].r, s[3].g, s[3].b, s[3].a],
            ])
        };
        let tc_opt = if tex_coords.is_null() {
            None
        } else {
            let s = slice::from_raw_parts(tex_coords, 4);
            Some([
                pt_from_ffi(s[0]),
                pt_from_ffi(s[1]),
                pt_from_ffi(s[2]),
                pt_from_ffi(s[3]),
            ])
        };

        let mut pos_buf = vec![Point::ZERO; vertex_count];
        let mut col_buf = if !out_colors.is_null() && cc_opt.is_some() {
            Some(vec![[0.0_f32; 4]; vertex_count])
        } else {
            None
        };
        let mut tex_buf = if !out_tex_coords.is_null() && tc_opt.is_some() {
            Some(vec![Point::ZERO; vertex_count])
        } else {
            None
        };
        let idx_slice = slice::from_raw_parts_mut(out_indices, index_count);

        patch_utils::fill_patch_mesh(
            &c,
            cc_opt.as_ref(),
            tc_opt.as_ref(),
            lod_x,
            lod_y,
            &mut pos_buf,
            col_buf.as_deref_mut(),
            tex_buf.as_deref_mut(),
            idx_slice,
        );

        let dst_pos = slice::from_raw_parts_mut(out_positions, vertex_count);
        for i in 0..vertex_count {
            dst_pos[i] = pt_to_ffi(pos_buf[i]);
        }
        if let Some(cols) = col_buf {
            let dst_col = slice::from_raw_parts_mut(out_colors, vertex_count);
            for i in 0..vertex_count {
                dst_col[i] = UtilsPMColor4f {
                    r: cols[i][0],
                    g: cols[i][1],
                    b: cols[i][2],
                    a: cols[i][3],
                };
            }
        }
        if let Some(texs) = tex_buf {
            let dst_tex = slice::from_raw_parts_mut(out_tex_coords, vertex_count);
            for i in 0..vertex_count {
                dst_tex[i] = pt_to_ffi(texs[i]);
            }
        }
    }
}

// ===========================================================================
// 6. PolyUtils (`SkPolyUtils.cpp`)
// ===========================================================================

#[inline]
unsafe fn with_points<R>(
    verts: *const UtilsPoint,
    size: i32,
    f: impl FnOnce(&[Point]) -> R,
) -> R {
    if verts.is_null() || size <= 0 {
        return f(&[]);
    }
    let n = size as usize;
    let s = slice::from_raw_parts(verts, n);
    if n <= 64 {
        let mut stack_buf = [Point::ZERO; 64];
        for (dst, &src) in stack_buf[..n].iter_mut().zip(s.iter()) {
            *dst = pt_from_ffi(src);
        }
        f(&stack_buf[..n])
    } else {
        let heap_buf: Vec<Point> = s.iter().map(|&p| pt_from_ffi(p)).collect();
        f(&heap_buf)
    }
}

fn convert_poly_action(action: PolyOutputAction) -> UtilsPolyOutputAction {
    match action {
        PolyOutputAction::Unchanged => UtilsPolyOutputAction::Unchanged,
        PolyOutputAction::Append => UtilsPolyOutputAction::Append,
        PolyOutputAction::Replace => UtilsPolyOutputAction::Replace,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_get_winding(verts: *const UtilsPoint, size: i32) -> i32 {
    unsafe { with_points(verts, size, poly_utils::get_polygon_winding) }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_is_convex(verts: *const UtilsPoint, size: i32) -> bool {
    unsafe { with_points(verts, size, poly_utils::is_convex_polygon) }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_is_simple(verts: *const UtilsPoint, size: i32) -> bool {
    unsafe { with_points(verts, size, poly_utils::is_simple_polygon) }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_compute_radial_steps(
    v1: UtilsPoint,
    v2: UtilsPoint,
    offset: f32,
    rot_sin: *mut f32,
    rot_cos: *mut f32,
    n: *mut i32,
) -> bool {
    match poly_utils::compute_radial_steps(pt_from_ffi(v1), pt_from_ffi(v2), offset) {
        Some((s, c, steps)) => {
            unsafe {
                if !rot_sin.is_null() {
                    *rot_sin = s;
                }
                if !rot_cos.is_null() {
                    *rot_cos = c;
                }
                if !n.is_null() {
                    *n = steps;
                }
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_inset_convex(
    verts: *const UtilsPoint,
    size: i32,
    inset: f32,
) -> *mut UtilsPolyOffsetOut {
    let res = unsafe { with_points(verts, size, |pts| poly_utils::inset_convex_polygon(pts, inset)) };
    Box::into_raw(Box::new(UtilsPolyOffsetOut {
        success: res.success,
        action: convert_poly_action(res.action),
        points: res.points.into_iter().map(pt_to_ffi).collect(),
        indices: res.indices,
    }))
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_offset_simple(
    verts: *const UtilsPoint,
    size: i32,
    bounds: UtilsRect,
    offset: f32,
    want_indices: bool,
) -> *mut UtilsPolyOffsetOut {
    let rect = Rect::make_ltrb(bounds.left, bounds.top, bounds.right, bounds.bottom);
    let res = unsafe {
        with_points(verts, size, |pts| {
            poly_utils::offset_simple_polygon(pts, rect, offset, want_indices)
        })
    };
    Box::into_raw(Box::new(UtilsPolyOffsetOut {
        success: res.success,
        action: convert_poly_action(res.action),
        points: res.points.into_iter().map(pt_to_ffi).collect(),
        indices: res.indices,
    }))
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_offset_out_success(out: *const UtilsPolyOffsetOut) -> bool {
    if out.is_null() {
        return false;
    }
    unsafe { (*out).success }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_offset_out_action(
    out: *const UtilsPolyOffsetOut,
) -> UtilsPolyOutputAction {
    if out.is_null() {
        return UtilsPolyOutputAction::Unchanged;
    }
    unsafe { (*out).action }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_offset_out_points(
    out: *const UtilsPolyOffsetOut,
) -> *const UtilsPoint {
    if out.is_null() {
        return ptr::null();
    }
    unsafe { (*out).points.as_ptr() }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_offset_out_points_len(
    out: *const UtilsPolyOffsetOut,
) -> usize {
    if out.is_null() {
        return 0;
    }
    unsafe { (*out).points.len() }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_offset_out_indices(
    out: *const UtilsPolyOffsetOut,
) -> *const i32 {
    if out.is_null() {
        return ptr::null();
    }
    unsafe { (*out).indices.as_ptr() }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_offset_out_indices_len(
    out: *const UtilsPolyOffsetOut,
) -> usize {
    if out.is_null() {
        return 0;
    }
    unsafe { (*out).indices.len() }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_offset_out_free(out: *mut UtilsPolyOffsetOut) {
    if !out.is_null() {
        unsafe {
            drop(Box::from_raw(out));
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_triangulate(
    verts: *const UtilsPoint,
    index_map: *const u16,
    size: i32,
) -> *mut UtilsTriangulateOut {
    let map = if index_map.is_null() || size <= 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(index_map, size as usize) }
    };
    let (success, indices) = unsafe {
        with_points(verts, size, |pts| {
            poly_utils::triangulate_simple_polygon(pts, map)
        })
    };
    Box::into_raw(Box::new(UtilsTriangulateOut { success, indices }))
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_triangulate_out_success(
    out: *const UtilsTriangulateOut,
) -> bool {
    if out.is_null() {
        return false;
    }
    unsafe { (*out).success }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_triangulate_out_indices(
    out: *const UtilsTriangulateOut,
) -> *const u16 {
    if out.is_null() {
        return ptr::null();
    }
    unsafe { (*out).indices.as_ptr() }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_triangulate_out_indices_len(
    out: *const UtilsTriangulateOut,
) -> usize {
    if out.is_null() {
        return 0;
    }
    unsafe { (*out).indices.len() }
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_poly_triangulate_out_free(out: *mut UtilsTriangulateOut) {
    if !out.is_null() {
        unsafe {
            drop(Box::from_raw(out));
        }
    }
}

// ===========================================================================
// 7. ShaderUtils (`SkShaderUtils.cpp`)
// ===========================================================================

#[no_mangle]
pub extern "C" fn skia_rs_utils_shader_pretty_print(
    src: *const u8,
    len: usize,
) -> *mut UtilsBytes {
    let bytes = if src.is_null() || len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(src, len) }
    };
    let out = shader_utils::pretty_print_bytes(bytes);
    Box::into_raw(Box::new(UtilsBytes(out)))
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_shader_visit_lines(
    text: *const u8,
    len: usize,
    cb: extern "C" fn(i32, *const c_char, *mut c_void),
    ctx: *mut c_void,
) {
    let bytes = if text.is_null() || len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(text, len) }
    };
    let mut nul_buf = Vec::new();
    shader_utils::visit_line_by_line(bytes, |line_num, line| {
        nul_buf.clear();
        nul_buf.extend_from_slice(line);
        nul_buf.push(0);
        cb(line_num, nul_buf.as_ptr() as *const c_char, ctx);
    });
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_shader_spirv_as_hex_stream(
    spirv: *const u32,
    len: usize,
) -> *mut UtilsBytes {
    let words = if spirv.is_null() || len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(spirv, len) }
    };
    let s = shader_utils::spirv_as_hex_stream(words);
    Box::into_raw(Box::new(UtilsBytes(s.into_bytes())))
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_shader_build_error_message(
    shader: *const c_char,
    errors: *const c_char,
) -> *mut UtilsBytes {
    let s_bytes = unsafe { cstr_bytes(shader) };
    let e_bytes = unsafe { cstr_bytes(errors) };
    let out = shader_utils::build_shader_error_message(s_bytes, e_bytes);
    Box::into_raw(Box::new(UtilsBytes(out)))
}

#[no_mangle]
pub extern "C" fn skia_rs_utils_shader_banner_type_name(program_kind: i8) -> *const c_char {
    const VERTEX: &[u8] = b"Vertex\0";
    const FRAGMENT: &[u8] = b"Fragment\0";
    const UNKNOWN: &[u8] = b"Unknown\0";
    let bytes = match shader_utils::shader_banner_type_name(program_kind) {
        "Vertex" => VERTEX,
        "Fragment" => FRAGMENT,
        _ => UNKNOWN,
    };
    bytes.as_ptr() as *const c_char
}
