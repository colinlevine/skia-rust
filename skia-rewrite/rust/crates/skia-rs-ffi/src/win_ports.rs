//! C++/Rust FFI bindings for `skia-rs-win-ports` (`P6B.3`):
//! - `SkOSFile_win`, `SkLog_win`, `SkGetExecutablePath_win`
//! - `src/utils/win/*` (`SkAutoCoInitialize`, `SkDWrite`, `SkDWriteFontFileStream`,
//!   `SkDWriteGeometrySink`, `SkHRESULT`, `SkIStream`)
//! - `SkImageGeneratorWIC`
//! - `SkFontHost_win` (GDI)
//! - `SkFontMgr_win_dw`, `SkScalerContext_win_dw`, `SkTypeface_win_dw` (DirectWrite)
//! - `GrGLMakeNativeInterface_win`, `GrGLMakeWinInterface` (WGL)

use std::ffi::c_char;
use std::ptr;
use std::slice;

use skia_rs_win_ports::{
    com::{self, DWriteGeometrySinkState, DWriteStreamState, IStreamSeekAction, IStreamState, PathCmd},
    dwrite::{self, DWriteAdvancedMetrics},
    dwrite_scaler::{
        self, ColrLinearPlan, ColrRadialPlan, ColrSweepPlan, DwFontMetrics, DwRawFontMetrics,
        DwRenderingConfig, DwRenderingConfigInput, GradientStop,
    },
    gdi_font,
    os_file::{self, OsFileIterState, WinFileId},
    utf, wgl,
    wic::{self, OutputWicFormat, WicGuid},
};

// ============================================================================
// Owned buffer & opaque handle helpers
// ============================================================================

#[repr(C)]
pub struct WinPortsBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl WinPortsBytes {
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
pub unsafe extern "C" fn skia_rs_win_ports_free_bytes(buf: WinPortsBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct WinPortsU16Buf {
    pub ptr: *mut u16,
    pub len: usize,
    pub cap: usize,
}

impl WinPortsU16Buf {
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
pub unsafe extern "C" fn skia_rs_win_ports_free_u16_buf(buf: WinPortsU16Buf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct WinPortsPathCmd {
    /// 0=MoveTo, 1=LineTo, 2=QuadTo, 3=CubicTo, 4=Close
    pub verb: u8,
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
}

#[repr(C)]
pub struct WinPortsPathCmdBuf {
    pub ptr: *mut WinPortsPathCmd,
    pub len: usize,
    pub cap: usize,
}

impl WinPortsPathCmdBuf {
    fn from_cmds(cmds: Vec<PathCmd>) -> Self {
        let mut out_vec: Vec<WinPortsPathCmd> = cmds
            .into_iter()
            .map(|c| match c {
                PathCmd::MoveTo(x0, y0) => WinPortsPathCmd {
                    verb: 0,
                    x0,
                    y0,
                    x1: 0.0,
                    y1: 0.0,
                    x2: 0.0,
                    y2: 0.0,
                },
                PathCmd::LineTo(x0, y0) => WinPortsPathCmd {
                    verb: 1,
                    x0,
                    y0,
                    x1: 0.0,
                    y1: 0.0,
                    x2: 0.0,
                    y2: 0.0,
                },
                PathCmd::QuadTo(x0, y0, x1, y1) => WinPortsPathCmd {
                    verb: 2,
                    x0,
                    y0,
                    x1,
                    y1,
                    x2: 0.0,
                    y2: 0.0,
                },
                PathCmd::CubicTo(x0, y0, x1, y1, x2, y2) => WinPortsPathCmd {
                    verb: 3,
                    x0,
                    y0,
                    x1,
                    y1,
                    x2,
                    y2,
                },
                PathCmd::Close => WinPortsPathCmd {
                    verb: 4,
                    x0: 0.0,
                    y0: 0.0,
                    x1: 0.0,
                    y1: 0.0,
                    x2: 0.0,
                    y2: 0.0,
                },
            })
            .collect();
        let res = Self {
            ptr: out_vec.as_mut_ptr(),
            len: out_vec.len(),
            cap: out_vec.capacity(),
        };
        std::mem::forget(out_vec);
        res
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
pub unsafe extern "C" fn skia_rs_win_ports_free_path_cmds(buf: WinPortsPathCmdBuf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[inline]
unsafe fn slice_u8<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn slice_u16<'a>(ptr: *const u16, len: usize) -> &'a [u16] {
    if ptr.is_null() || len == 0 {
        &[]
    } else {
        slice::from_raw_parts(ptr, len)
    }
}

#[inline]
unsafe fn cstr_bytes<'a>(ptr: *const c_char) -> &'a [u8] {
    if ptr.is_null() {
        return &[];
    }
    let mut len = 0usize;
    while *ptr.add(len) != 0 {
        len += 1;
    }
    slice::from_raw_parts(ptr as *const u8, len)
}

#[inline]
unsafe fn lut_opt<'a>(ptr: *const u8) -> Option<&'a [u8; 256]> {
    if ptr.is_null() {
        None
    } else {
        slice::from_raw_parts(ptr, 256).try_into().ok()
    }
}

// ============================================================================
// 1. UTF / String / GUID Base64 Helpers
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_utf8_to_utf16_nul(
    utf8: *const c_char,
    out_buf: *mut WinPortsU16Buf,
) -> bool {
    if out_buf.is_null() {
        return false;
    }
    if utf8.is_null() {
        *out_buf = WinPortsU16Buf::empty();
        return false;
    }
    let bytes = cstr_bytes(utf8);
    *out_buf = WinPortsU16Buf::from_vec(utf::utf8_to_utf16_nul(bytes));
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_utf16_to_utf8(
    utf16: *const u16,
    len: i32,
    out_buf: *mut WinPortsBytes,
) -> bool {
    if out_buf.is_null() {
        return false;
    }
    if utf16.is_null() || len == 0 {
        *out_buf = WinPortsBytes::empty();
        return true;
    }
    let bytes = if len < 0 {
        let mut n = 0usize;
        while *utf16.add(n) != 0 {
            n += 1;
        }
        utf::utf16_to_utf8(slice::from_raw_parts(utf16, n))
    } else {
        utf::utf16_to_utf8(slice::from_raw_parts(utf16, len as usize))
    };
    *out_buf = WinPortsBytes::from_vec(bytes);
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_format_guid_b64(
    guid_16: *const u8,
    out_25: *mut c_char,
) -> bool {
    if guid_16.is_null() || out_25.is_null() {
        return false;
    }
    let mut arr = [0u8; 16];
    arr.copy_from_slice(slice::from_raw_parts(guid_16, 16));
    let encoded = utf::format_guid_b64(&arr);
    ptr::copy_nonoverlapping(encoded.as_ptr() as *const c_char, out_25, 25);
    true
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_cmap_entries_to_utf16(
    characters: *const u32,
    variations: *const u32,
    count: usize,
    out_buf: *mut WinPortsU16Buf,
) {
    if out_buf.is_null() {
        return;
    }
    if characters.is_null() || count == 0 {
        *out_buf = WinPortsU16Buf::empty();
        return;
    }
    let chars = slice::from_raw_parts(characters, count);
    let vars = if variations.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(variations, count))
    };
    let mut pairs = Vec::with_capacity(count);
    for i in 0..count {
        let v = vars.map(|s| s[i]).unwrap_or(0);
        pairs.push((chars[i], v));
    }
    *out_buf = WinPortsU16Buf::from_vec(utf::cmap_entries_to_utf16(&pairs));
}

// ============================================================================
// 2. OS File / Log / Executable Path (`SkOSFile_win`, `SkLog_win`, `SkGetExecutablePath_win`)
// ============================================================================

pub struct WinPortsOsFileIter(OsFileIterState);

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_file_access_mode(flags: u32) -> i32 {
    os_file::file_access_mode(flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_file_ids_identical(
    vol_a: u32,
    low_a: u32,
    high_a: u32,
    vol_b: u32,
    low_b: u32,
    high_b: u32,
) -> bool {
    let a = WinFileId::from_handle_info(vol_a, low_a, high_a);
    let b = WinFileId::from_handle_info(vol_b, low_b, high_b);
    a.is_identical(&b)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_validate_mmap_size(
    file_size_quad: i64,
    out_len: *mut usize,
) -> bool {
    if out_len.is_null() {
        return false;
    }
    match os_file::validate_mmap_file_size(file_size_quad, usize::MAX as u64) {
        Some(sz) => {
            *out_len = sz;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_qread_params(
    offset: u64,
    count: usize,
    out_off_low: *mut u32,
    out_off_high: *mut u32,
    out_dword_count: *mut u32,
) {
    let (lo, hi) = os_file::split_overlapped_offset(offset);
    if !out_off_low.is_null() {
        *out_off_low = lo;
    }
    if !out_off_high.is_null() {
        *out_off_high = hi;
    }
    if !out_dword_count.is_null() {
        *out_dword_count = os_file::clamp_qread_count(count);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_qread_interpret(
    read_ok: bool,
    bytes_read: u32,
    last_error: u32,
) -> usize {
    os_file::interpret_qread_result(read_ok, bytes_read, last_error)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_os_iter_create() -> *mut WinPortsOsFileIter {
    Box::into_raw(Box::new(WinPortsOsFileIter(OsFileIterState::new())))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_os_iter_destroy(iter: *mut WinPortsOsFileIter) {
    if !iter.is_null() {
        drop(Box::from_raw(iter));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_os_iter_reset(
    iter: *mut WinPortsOsFileIter,
    path: *const c_char,
    suffix: *const c_char,
) {
    if iter.is_null() {
        return;
    }
    (*iter).0.reset(cstr_bytes(path), cstr_bytes(suffix));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_os_iter_pattern(
    iter: *const WinPortsOsFileIter,
    out_len: *mut usize,
) -> *const u16 {
    if iter.is_null() {
        if !out_len.is_null() {
            *out_len = 0;
        }
        return ptr::null();
    }
    let pat = (*iter).0.pattern_utf16();
    if !out_len.is_null() {
        *out_len = pat.len();
    }
    if pat.is_empty() {
        ptr::null()
    } else {
        pat.as_ptr()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_os_iter_get_handle(
    iter: *const WinPortsOsFileIter,
) -> usize {
    if iter.is_null() {
        0
    } else {
        (*iter).0.handle_token()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_os_iter_set_handle(
    iter: *mut WinPortsOsFileIter,
    token: usize,
) {
    if !iter.is_null() {
        (*iter).0.set_handle_token(token);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_os_iter_accept_entry(
    file_attributes: u32,
    name_utf16: *const u16,
    get_dir: bool,
) -> bool {
    if name_utf16.is_null() {
        return false;
    }
    let mut len = 0usize;
    while len < 260 && *name_utf16.add(len) != 0 {
        len += 1;
    }
    os_file::should_accept_find_entry(file_attributes, slice::from_raw_parts(name_utf16, len), get_dir)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_sanitize_exec_path(
    buf: *const c_char,
    buf_cap: usize,
    returned_len: u32,
    out_bytes: *mut WinPortsBytes,
) {
    if out_bytes.is_null() {
        return;
    }
    let bytes = slice_u8(buf as *const u8, buf_cap);
    *out_bytes = WinPortsBytes::from_vec(os_file::sanitize_executable_path(bytes, returned_len));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_prepare_log_buffer(
    msg: *const c_char,
    msg_len: usize,
    out_bytes: *mut WinPortsBytes,
) {
    if out_bytes.is_null() {
        return;
    }
    let bytes = slice_u8(msg as *const u8, msg_len);
    *out_bytes = WinPortsBytes::from_vec(os_file::prepare_debug_log_buffer(bytes));
}

// ============================================================================
// 3. COM / HRESULT / IStream / DWrite Stream & Geometry Sink (`src/utils/win/*`)
// ============================================================================

pub struct WinPortsIStreamState(IStreamState);
pub struct WinPortsDWriteStreamState(DWriteStreamState);
pub struct WinPortsDWriteGeometrySink(DWriteGeometrySinkState);

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_co_init_succeeded(hr: i32) -> bool {
    com::co_init_succeeded(hr)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_co_init_should_uninit(hr: i32) -> bool {
    com::co_init_should_uninit(hr)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_proc_not_found_hr(last_error: u32) -> i32 {
    com::proc_not_found_hr(last_error)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_format_trace_hr(
    file: *const c_char,
    line: u32,
    hr: i32,
    msg: *const c_char,
    sys_error_text: *const c_char,
    out_bytes: *mut WinPortsBytes,
) {
    if out_bytes.is_null() {
        return;
    }
    let file_s = String::from_utf8_lossy(cstr_bytes(file));
    let msg_opt = if msg.is_null() {
        None
    } else {
        Some(String::from_utf8_lossy(cstr_bytes(msg)))
    };
    let sys_opt = if sys_error_text.is_null() {
        None
    } else {
        Some(String::from_utf8_lossy(cstr_bytes(sys_error_text)))
    };
    let formatted = com::format_trace_hr(
        &file_s,
        line,
        hr,
        msg_opt.as_deref(),
        sys_opt.as_deref(),
    );
    let mut bytes = formatted.into_bytes();
    bytes.push(0);
    *out_bytes = WinPortsBytes::from_vec(bytes);
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_istream_create() -> *mut WinPortsIStreamState {
    Box::into_raw(Box::new(WinPortsIStreamState(IStreamState::new())))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_istream_destroy(st: *mut WinPortsIStreamState) {
    if !st.is_null() {
        drop(Box::from_raw(st));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_istream_record_read(
    st: *mut WinPortsIStreamState,
    requested: u32,
    actual: u32,
) -> i32 {
    if st.is_null() {
        return com::HR_E_FAIL;
    }
    (*st).0.record_read(requested, actual)
}

#[repr(C)]
pub struct WinPortsIStreamSeekPlan {
    /// 0 = RewindAndSkip, 1 = SkipRelative, 2 = InvalidOrigin
    pub action: u32,
    pub skip_bytes: usize,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_istream_plan_seek(
    st: *const WinPortsIStreamState,
    distance: i64,
    origin: u32,
    stream_length: usize,
) -> WinPortsIStreamSeekPlan {
    if st.is_null() {
        return WinPortsIStreamSeekPlan {
            action: 2,
            skip_bytes: 0,
        };
    }
    match (*st).0.plan_seek(distance, origin, stream_length) {
        IStreamSeekAction::RewindAndSkip { skip_bytes } => WinPortsIStreamSeekPlan {
            action: 0,
            skip_bytes,
        },
        IStreamSeekAction::SkipRelative { skip_bytes } => WinPortsIStreamSeekPlan {
            action: 1,
            skip_bytes,
        },
        IStreamSeekAction::InvalidOrigin => WinPortsIStreamSeekPlan {
            action: 2,
            skip_bytes: 0,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_istream_finish_seek(
    st: *mut WinPortsIStreamState,
    origin: u32,
    rewind_ok: bool,
    requested_skip: usize,
    actual_skipped: usize,
    out_new_pos: *mut u64,
) -> i32 {
    if st.is_null() {
        return com::HR_E_FAIL;
    }
    let (hr, pos) = (*st)
        .0
        .finish_seek(origin, rewind_ok, requested_skip, actual_skipped);
    if !out_new_pos.is_null() {
        *out_new_pos = pos;
    }
    hr
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_istream_validate_stat(grf_stat_flag: u32) -> i32 {
    IStreamState::validate_stat_flags(grf_stat_flag)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_istream_read_step(
    io_location: *mut u64,
    requested: u32,
    actual: u32,
) -> i32 {
    if io_location.is_null() {
        return com::HR_E_FAIL;
    }
    let mut st = IStreamState::from_location(*io_location);
    let hr = st.record_read(requested, actual);
    *io_location = st.location();
    hr
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_istream_plan_seek_val(
    location: u64,
    distance: i64,
    origin: u32,
    stream_length: usize,
) -> WinPortsIStreamSeekPlan {
    let st = IStreamState::from_location(location);
    match st.plan_seek(distance, origin, stream_length) {
        IStreamSeekAction::RewindAndSkip { skip_bytes } => WinPortsIStreamSeekPlan {
            action: 0,
            skip_bytes,
        },
        IStreamSeekAction::SkipRelative { skip_bytes } => WinPortsIStreamSeekPlan {
            action: 1,
            skip_bytes,
        },
        IStreamSeekAction::InvalidOrigin => WinPortsIStreamSeekPlan {
            action: 2,
            skip_bytes: 0,
        },
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_istream_finish_seek_val(
    io_location: *mut u64,
    origin: u32,
    rewind_ok: bool,
    requested_skip: usize,
    actual_skipped: usize,
) -> i32 {
    if io_location.is_null() {
        return com::HR_E_FAIL;
    }
    let mut st = IStreamState::from_location(*io_location);
    let (hr, pos) = st.finish_seek(origin, rewind_ok, requested_skip, actual_skipped);
    *io_location = pos;
    hr
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_skip_val(
    io_pos: *mut usize,
    file_size: usize,
    size: usize,
) -> usize {
    if io_pos.is_null() {
        return 0;
    }
    let mut st = DWriteStreamState::from_pos(*io_pos);
    let skipped = st.skip(file_size, size);
    *io_pos = st.pos();
    skipped
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_fallback_read_val(
    pos: usize,
    file_size: usize,
    requested: usize,
    out_clamped: *mut usize,
) -> bool {
    if out_clamped.is_null() {
        return false;
    }
    let st = DWriteStreamState::from_pos(pos);
    match st.fallback_clamped_read_len(file_size, requested) {
        Some(len) => {
            *out_clamped = len;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_seek_val(
    io_pos: *mut usize,
    file_size: usize,
    position: usize,
) -> usize {
    if io_pos.is_null() {
        return 0;
    }
    let mut st = DWriteStreamState::from_pos(*io_pos);
    let pos = st.seek(file_size, position);
    *io_pos = pos;
    pos
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_move_val(
    io_pos: *mut usize,
    file_size: usize,
    offset: i64,
) -> usize {
    if io_pos.is_null() {
        return 0;
    }
    let mut st = DWriteStreamState::from_pos(*io_pos);
    let pos = st.move_offset(file_size, offset);
    *io_pos = pos;
    pos
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_geom_add_lines_val(
    io_started: *mut bool,
    io_cur_x: *mut f32,
    io_cur_y: *mut f32,
    xy_points: *const f32,
    point_count: usize,
    out_cmds: *mut WinPortsPathCmdBuf,
) {
    if out_cmds.is_null() {
        return;
    }
    if io_started.is_null()
        || io_cur_x.is_null()
        || io_cur_y.is_null()
        || xy_points.is_null()
        || point_count == 0
    {
        *out_cmds = WinPortsPathCmdBuf::empty();
        return;
    }
    let mut st = DWriteGeometrySinkState::from_parts(*io_started, *io_cur_x, *io_cur_y);
    let floats = slice::from_raw_parts(xy_points, point_count * 2);
    let mut pts = Vec::with_capacity(point_count);
    for i in 0..point_count {
        pts.push([floats[i * 2], floats[i * 2 + 1]]);
    }
    let mut cmds = Vec::with_capacity(point_count + 1);
    st.add_lines(&pts, &mut cmds);
    *io_started = st.started();
    let cur = st.current();
    *io_cur_x = cur[0];
    *io_cur_y = cur[1];
    *out_cmds = WinPortsPathCmdBuf::from_cmds(cmds);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_geom_add_beziers_val(
    io_started: *mut bool,
    io_cur_x: *mut f32,
    io_cur_y: *mut f32,
    bezier_floats: *const f32,
    bezier_count: usize,
    out_cmds: *mut WinPortsPathCmdBuf,
) {
    if out_cmds.is_null() {
        return;
    }
    if io_started.is_null()
        || io_cur_x.is_null()
        || io_cur_y.is_null()
        || bezier_floats.is_null()
        || bezier_count == 0
    {
        *out_cmds = WinPortsPathCmdBuf::empty();
        return;
    }
    let mut st = DWriteGeometrySinkState::from_parts(*io_started, *io_cur_x, *io_cur_y);
    let floats = slice::from_raw_parts(bezier_floats, bezier_count * 6);
    let mut segs = Vec::with_capacity(bezier_count);
    for i in 0..bezier_count {
        let base = i * 6;
        segs.push((
            [floats[base], floats[base + 1]],
            [floats[base + 2], floats[base + 3]],
            [floats[base + 4], floats[base + 5]],
        ));
    }
    let mut cmds = Vec::with_capacity(bezier_count + 1);
    st.add_beziers(&segs, &mut cmds);
    *io_started = st.started();
    let cur = st.current();
    *io_cur_x = cur[0];
    *io_cur_y = cur[1];
    *out_cmds = WinPortsPathCmdBuf::from_cmds(cmds);
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_stream_create() -> *mut WinPortsDWriteStreamState {
    Box::into_raw(Box::new(WinPortsDWriteStreamState(DWriteStreamState::new())))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_destroy(
    st: *mut WinPortsDWriteStreamState,
) {
    if !st.is_null() {
        drop(Box::from_raw(st));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_pos(
    st: *const WinPortsDWriteStreamState,
) -> usize {
    if st.is_null() {
        0
    } else {
        (*st).0.pos()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_rewind(st: *mut WinPortsDWriteStreamState) {
    if !st.is_null() {
        (*st).0.rewind();
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_skip(
    st: *mut WinPortsDWriteStreamState,
    file_size: usize,
    size: usize,
) -> usize {
    if st.is_null() {
        0
    } else {
        (*st).0.skip(file_size, size)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_record_read(
    st: *mut WinPortsDWriteStreamState,
    bytes_read: usize,
) {
    if !st.is_null() {
        (*st).0.record_read(bytes_read);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_fallback_read_len(
    st: *const WinPortsDWriteStreamState,
    file_size: usize,
    requested: usize,
    out_clamped: *mut usize,
) -> bool {
    if st.is_null() || out_clamped.is_null() {
        return false;
    }
    match (*st).0.fallback_clamped_read_len(file_size, requested) {
        Some(len) => {
            *out_clamped = len;
            true
        }
        None => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_seek(
    st: *mut WinPortsDWriteStreamState,
    file_size: usize,
    position: usize,
) -> usize {
    if st.is_null() {
        0
    } else {
        (*st).0.seek(file_size, position)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_stream_move(
    st: *mut WinPortsDWriteStreamState,
    file_size: usize,
    offset: i64,
) -> usize {
    if st.is_null() {
        0
    } else {
        (*st).0.move_offset(file_size, offset)
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_stream_validate_fragment(
    file_size: u64,
    file_offset: u64,
    fragment_size: u64,
) -> bool {
    DWriteStreamState::validate_fragment_bounds(
        file_size,
        file_offset,
        fragment_size,
        usize::MAX as u64,
    )
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_geom_sink_create() -> *mut WinPortsDWriteGeometrySink {
    Box::into_raw(Box::new(WinPortsDWriteGeometrySink(
        DWriteGeometrySinkState::new(),
    )))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_geom_sink_destroy(
    sink: *mut WinPortsDWriteGeometrySink,
) {
    if !sink.is_null() {
        drop(Box::from_raw(sink));
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_geom_fill_mode(d2d1_fill_mode: u32) -> i32 {
    match com::d2d1_fill_mode_to_sk(d2d1_fill_mode) {
        Some(v) => v as i32,
        None => -1,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_geom_begin_figure(
    sink: *mut WinPortsDWriteGeometrySink,
    start_x: f32,
    start_y: f32,
) {
    if !sink.is_null() {
        (*sink).0.begin_figure(start_x, start_y);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_geom_add_lines(
    sink: *mut WinPortsDWriteGeometrySink,
    xy_points: *const f32,
    point_count: usize,
    out_cmds: *mut WinPortsPathCmdBuf,
) {
    if out_cmds.is_null() {
        return;
    }
    if sink.is_null() || xy_points.is_null() || point_count == 0 {
        *out_cmds = WinPortsPathCmdBuf::empty();
        return;
    }
    let floats = slice::from_raw_parts(xy_points, point_count * 2);
    let mut pts = Vec::with_capacity(point_count);
    for i in 0..point_count {
        pts.push([floats[i * 2], floats[i * 2 + 1]]);
    }
    let mut cmds = Vec::with_capacity(point_count + 1);
    (*sink).0.add_lines(&pts, &mut cmds);
    *out_cmds = WinPortsPathCmdBuf::from_cmds(cmds);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_geom_add_beziers(
    sink: *mut WinPortsDWriteGeometrySink,
    bezier_floats: *const f32,
    bezier_count: usize,
    out_cmds: *mut WinPortsPathCmdBuf,
) {
    if out_cmds.is_null() {
        return;
    }
    if sink.is_null() || bezier_floats.is_null() || bezier_count == 0 {
        *out_cmds = WinPortsPathCmdBuf::empty();
        return;
    }
    let floats = slice::from_raw_parts(bezier_floats, bezier_count * 6);
    let mut segs = Vec::with_capacity(bezier_count);
    for i in 0..bezier_count {
        let base = i * 6;
        segs.push((
            [floats[base], floats[base + 1]],
            [floats[base + 2], floats[base + 3]],
            [floats[base + 4], floats[base + 5]],
        ));
    }
    let mut cmds = Vec::with_capacity(bezier_count + 1);
    (*sink).0.add_beziers(&segs, &mut cmds);
    *out_cmds = WinPortsPathCmdBuf::from_cmds(cmds);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_geom_end_figure(
    sink: *mut WinPortsDWriteGeometrySink,
    out_cmds: *mut WinPortsPathCmdBuf,
) {
    if out_cmds.is_null() {
        return;
    }
    if sink.is_null() {
        *out_cmds = WinPortsPathCmdBuf::empty();
        return;
    }
    let mut cmds = Vec::with_capacity(1);
    (*sink).0.end_figure(&mut cmds);
    *out_cmds = WinPortsPathCmdBuf::from_cmds(cmds);
}

// ============================================================================
// 4. WIC Image Generator (`SkImageGeneratorWIC`)
// ============================================================================

#[repr(C)]
pub struct WinPortsWicGuid {
    pub data1: u32,
    pub data2: u16,
    pub data3: u16,
    pub data4: [u8; 8],
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_wic_recommended_alpha_type(
    guid: *const WinPortsWicGuid,
) -> u32 {
    if guid.is_null() {
        return wic::SK_ALPHA_TYPE_PREMUL;
    }
    let g = &*guid;
    let w = WicGuid::new(g.data1, g.data2, g.data3, g.data4);
    wic::recommended_alpha_type(&w)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_wic_select_output_format(alpha_type: u32) -> u32 {
    match wic::select_output_wic_format(alpha_type) {
        OutputWicFormat::Pbgra32 => 0,
        OutputWicFormat::Bgra32 => 1,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_wic_validate_origin(
    query_succeeded: bool,
    vt: u16,
    ui_val: u16,
) -> u32 {
    wic::validate_encoded_origin(query_succeeded, vt, ui_val)
}

// ============================================================================
// 5. GDI Font Host (`SkFontHost_win`)
// ============================================================================

#[repr(C)]
pub struct WinPortsFontStyleOut {
    pub weight: i32,
    pub width: i32,
    pub slant: i32,
}

#[repr(C)]
pub struct WinPortsFilteredRecOut {
    pub mask_format: u8,
    pub flags: u32,
    pub hinting: u8,
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_style_from_logfont(
    weight: i32,
    italic: bool,
) -> WinPortsFontStyleOut {
    let (w, wd, sl) = gdi_font::style_from_logfont(weight, italic);
    WinPortsFontStyleOut {
        weight: w,
        width: wd,
        slant: sl,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_valid_logfont_for_enum(
    first_char: u16,
    charset: u8,
) -> bool {
    gdi_font::valid_logfont_for_enum(first_char, charset)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_is_fixed_pitch(tm_pitch_and_family: u8) -> bool {
    gdi_font::gdi_is_fixed_pitch(tm_pitch_and_family)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_can_be_lcd(tm_pitch_and_family: u8) -> bool {
    gdi_font::gdi_can_be_lcd(tm_pitch_and_family)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_classify_font_type(tm_pitch_and_family: u8) -> u32 {
    gdi_font::classify_gdi_font_type(tm_pitch_and_family) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_compute_quality(mask_format: u8, flags: u32) -> u8 {
    gdi_font::compute_gdi_quality(mask_format, flags)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_is_axis_aligned(
    pre_skew_x: f32,
    m00: f32,
    m01: f32,
    m10: f32,
    m11: f32,
) -> bool {
    gdi_font::is_axis_aligned(pre_skew_x, [[m00, m01], [m10, m11]])
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_need_skia_render(
    hinting: u8,
    mask_format: u8,
    axis_aligned: bool,
    enforce_rotated_aa: bool,
) -> bool {
    gdi_font::need_to_render_with_skia(hinting, mask_format, axis_aligned, enforce_rotated_aa)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_filter_rec(
    mask_format: u8,
    flags: u32,
    hinting: u8,
    can_be_lcd: bool,
) -> WinPortsFilteredRecOut {
    let (fmt, fl, h) = gdi_font::filter_gdi_rec(mask_format, flags, hinting, can_be_lcd);
    WinPortsFilteredRecOut {
        mask_format: fmt,
        flags: fl,
        hinting: h,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_align_to_32(n: i32) -> i32 {
    gdi_font::align_to_32(n)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_compute_text_size(scale_y: f32) -> f32 {
    gdi_font::compute_gdi_text_size(scale_y)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_build_gamma_table(gamma: f32, out_256: *mut u8) {
    if out_256.is_null() {
        return;
    }
    let table = gdi_font::build_power_table(gamma);
    ptr::copy_nonoverlapping(table.as_ptr(), out_256, 256);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_build_cleartype_table(
    contrast_level: u32,
    out_256: *mut u8,
) {
    if out_256.is_null() {
        return;
    }
    let table = gdi_font::inverse_gamma_table_cleartype(contrast_level);
    ptr::copy_nonoverlapping(table.as_ptr(), out_256, 256);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_apply_inverse_gamma(
    pixels: *mut u8,
    src_rb: usize,
    width: usize,
    height: usize,
    table_256: *const u8,
) {
    if pixels.is_null() || table_256.is_null() || width == 0 || height == 0 {
        return;
    }
    let Some(table) = lut_opt(table_256) else {
        return;
    };
    let total = height.saturating_mul(src_rb);
    let buf = slice::from_raw_parts_mut(pixels, total);
    gdi_font::apply_inverse_gamma_to_rgb_buffer(buf, src_rb, width, height, table);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_bw_flip_rows(
    src: *const u8,
    src_rb: usize,
    dst: *mut u8,
    dst_rb: usize,
    height: usize,
) {
    if src.is_null() || dst.is_null() || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, height.saturating_mul(src_rb));
    let d = slice::from_raw_parts_mut(dst, height.saturating_mul(dst_rb));
    gdi_font::gdi_bw_flip_rows(s, src_rb, d, dst_rb, height);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_rgb_to_a8(
    src: *const u8,
    src_rb: usize,
    width: usize,
    height: usize,
    dst: *mut u8,
    dst_rb: usize,
    preblend_g: *const u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, height.saturating_mul(src_rb));
    let d = slice::from_raw_parts_mut(dst, height.saturating_mul(dst_rb));
    gdi_font::gdi_rgb_to_a8(s, src_rb, width, height, d, dst_rb, lut_opt(preblend_g));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_rgb_to_lcd16(
    src: *const u8,
    src_rb: usize,
    width: usize,
    height: usize,
    dst: *mut u8,
    dst_rb: usize,
    preblend_r: *const u8,
    preblend_g: *const u8,
    preblend_b: *const u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, height.saturating_mul(src_rb));
    let d = slice::from_raw_parts_mut(dst, height.saturating_mul(dst_rb));
    let pre = match (lut_opt(preblend_r), lut_opt(preblend_g), lut_opt(preblend_b)) {
        (Some(r), Some(g), Some(b)) => Some((r, g, b)),
        _ => None,
    };
    gdi_font::gdi_rgb_to_lcd16(s, src_rb, width, height, d, dst_rb, pre);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_sanitize_bmp_glyphs(
    glyphs: *mut u16,
    count: usize,
    ox1f_hack: bool,
) {
    if glyphs.is_null() || count == 0 {
        return;
    }
    gdi_font::sanitize_bmp_glyphs(slice::from_raw_parts_mut(glyphs, count), ox1f_hack);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_decode_outline(
    glyphbuf: *const u8,
    total_size: usize,
    out_cmds: *mut WinPortsPathCmdBuf,
) {
    if out_cmds.is_null() {
        return;
    }
    let bytes = slice_u8(glyphbuf, total_size);
    *out_cmds = WinPortsPathCmdBuf::from_cmds(gdi_font::decode_gdi_glyph_outline(bytes));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_decode_outline_slight(
    unhinted_buf: *const u8,
    unhinted_size: usize,
    hinted_buf: *const u8,
    hinted_size: usize,
    out_cmds: *mut WinPortsPathCmdBuf,
) -> bool {
    if out_cmds.is_null() {
        return false;
    }
    let u = slice_u8(unhinted_buf, unhinted_size);
    let h = slice_u8(hinted_buf, hinted_size);
    match gdi_font::decode_gdi_glyph_outline_slight_hinted(u, h) {
        Some(cmds) => {
            *out_cmds = WinPortsPathCmdBuf::from_cmds(cmds);
            true
        }
        None => {
            *out_cmds = WinPortsPathCmdBuf::empty();
            false
        }
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_gdi_advanced_style(
    tm_pitch_and_family: u8,
    tm_italic: u8,
) -> u32 {
    gdi_font::gdi_advanced_style_flags(tm_pitch_and_family, tm_italic)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_gdi_compute_stem_v(
    abc_b_widths: *const i32,
    count: usize,
) -> i16 {
    if abc_b_widths.is_null() || count == 0 {
        return 0;
    }
    gdi_font::compute_stem_v(slice::from_raw_parts(abc_b_widths, count))
}

// ============================================================================
// 6. DirectWrite FontMgr & Typeface (`SkFontMgr_win_dw`, `SkTypeface_win_dw`)
// ============================================================================

#[repr(C)]
pub struct WinPortsAxisValue {
    pub tag: u32,
    pub value: f32,
}

#[repr(C)]
pub struct WinPortsColorF {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[repr(C)]
pub struct WinPortsPaletteOverride {
    pub index: u16,
    pub color: u32,
}

#[repr(C)]
pub struct WinPortsDWriteAdvancedOut {
    pub font_type: u8,
    pub is_supported_sfnt: bool,
    pub flags: u8,
    pub style: u32,
    pub italic_angle: i16,
    pub bbox_left: i32,
    pub bbox_top: i32,
    pub bbox_right: i32,
    pub bbox_bottom: i32,
    pub os2_fs_type_be: u16,
    pub has_ot_tables: bool,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_to_sk_font_style(
    weight: i32,
    stretch: i32,
    dw_style: i32,
    axes: *const WinPortsAxisValue,
    axis_count: usize,
) -> WinPortsFontStyleOut {
    let mut pairs = Vec::new();
    if !axes.is_null() && axis_count > 0 {
        let s = slice::from_raw_parts(axes, axis_count);
        pairs.reserve(axis_count);
        for a in s {
            pairs.push((a.tag, a.value));
        }
    }
    let (w, wd, sl) = dwrite::dwrite_to_sk_font_style(weight, stretch, dw_style, &pairs);
    WinPortsFontStyleOut {
        weight: w,
        width: wd,
        slant: sl,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_swap_tag(tag: u32) -> u32 {
    dwrite::swap_ot_tag(tag)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_convert_request_model(
    in_sk_axes: *const WinPortsAxisValue,
    count: usize,
    out_dw_axes: *mut WinPortsAxisValue,
) -> bool {
    if in_sk_axes.is_null() || out_dw_axes.is_null() || count == 0 {
        return false;
    }
    let src = slice::from_raw_parts(in_sk_axes, count);
    let dst = slice::from_raw_parts_mut(out_dw_axes, count);
    let pairs: Vec<(u32, f32)> = src.iter().map(|a| (a.tag, a.value)).collect();
    let (converted, italic_req) = dwrite::convert_request_model_to_dwrite(&pairs);
    for (i, (tag, value)) in converted.into_iter().enumerate() {
        dst[i] = WinPortsAxisValue { tag, value };
    }
    italic_req
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_merge_variation_axes(
    base_dw_axes: *mut WinPortsAxisValue,
    base_count: usize,
    req_sk_coords: *const WinPortsAxisValue,
    req_count: usize,
) {
    if base_dw_axes.is_null() || base_count == 0 || req_sk_coords.is_null() || req_count == 0 {
        return;
    }
    let base_slice = slice::from_raw_parts_mut(base_dw_axes, base_count);
    let req_slice = slice::from_raw_parts(req_sk_coords, req_count);
    let mut base_vec: Vec<(u32, f32)> = base_slice.iter().map(|a| (a.tag, a.value)).collect();
    let req_vec: Vec<(u32, f32)> = req_slice.iter().map(|a| (a.tag, a.value)).collect();
    dwrite::merge_variation_axes(&mut base_vec, &req_vec);
    for (i, (tag, value)) in base_vec.into_iter().enumerate() {
        base_slice[i] = WinPortsAxisValue { tag, value };
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_has_only_allowed_sims(actual: u32, allowed: u32) -> bool {
    dwrite::has_only_allowed_simulations(actual, allowed)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_allowed_sims(
    bold_opt: i8,
    oblique_opt: i8,
    default_val: bool,
) -> u32 {
    dwrite::compute_allowed_simulations(bold_opt, oblique_opt, default_val)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_apply_sim_overrides(
    original: u32,
    bold_opt: i8,
    oblique_opt: i8,
) -> u32 {
    dwrite::apply_simulation_overrides(original, bold_opt, oblique_opt)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_fallback1_sims(
    actual_sims: u32,
    allowed_sims: u32,
    dw_style: i32,
    italic_requested: bool,
    out_final_sims: *mut u32,
) -> bool {
    let (needs_recreate, final_sims) = dwrite::compute_fallback1_simulations(
        actual_sims,
        allowed_sims,
        dw_style,
        italic_requested,
    );
    if !out_final_sims.is_null() {
        *out_final_sims = final_sims;
    }
    needs_recreate
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_next_retry_style(
    weight: i32,
    slant: i32,
    actual_sims: u32,
    allowed_sims: u32,
    has_bitmap_strikes: bool,
    out_weight: *mut i32,
    out_slant: *mut i32,
) -> bool {
    match dwrite::next_simulation_retry_style(
        weight,
        slant,
        actual_sims,
        allowed_sims,
        has_bitmap_strikes,
    ) {
        Some((w, s)) => {
            if !out_weight.is_null() {
                *out_weight = w;
            }
            if !out_slant.is_null() {
                *out_slant = s;
            }
            true
        }
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_simulation_distance(
    bold_opt: i8,
    oblique_opt: i8,
    actual_sims: u32,
) -> u8 {
    dwrite::simulation_distance(bold_opt, oblique_opt, actual_sims)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_resolve_base_palette_index(
    requested_index: i32,
    dw_palette_count: u32,
) -> u32 {
    dwrite::resolve_base_palette_index(requested_index, dw_palette_count)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_resolve_palette(
    base_dw_entries: *const WinPortsColorF,
    entry_count: usize,
    overrides: *const WinPortsPaletteOverride,
    override_count: usize,
    out_sk_colors: *mut u32,
    out_dw_colors: *mut WinPortsColorF,
) {
    if base_dw_entries.is_null()
        || entry_count == 0
        || out_sk_colors.is_null()
        || out_dw_colors.is_null()
    {
        return;
    }
    let base_slice = slice::from_raw_parts(base_dw_entries, entry_count);
    let base_vec: Vec<[f32; 4]> = base_slice.iter().map(|c| [c.r, c.g, c.b, c.a]).collect();
    let ov_vec: Vec<(u16, u32)> = if overrides.is_null() || override_count == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(overrides, override_count)
            .iter()
            .map(|o| (o.index, o.color))
            .collect()
    };
    let (sk_pal, dw_pal) = dwrite::resolve_palette_entries(&base_vec, &ov_vec);
    ptr::copy_nonoverlapping(sk_pal.as_ptr(), out_sk_colors, entry_count);
    let out_dw = slice::from_raw_parts_mut(out_dw_colors, entry_count);
    for (i, c) in dw_pal.into_iter().enumerate() {
        out_dw[i] = WinPortsColorF {
            r: c[0],
            g: c[1],
            b: c[2],
            a: c[3],
        };
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_filter_rec(
    mask_format: u8,
    flags: u32,
    hinting: u8,
    has_factory2_and_face2: bool,
) -> WinPortsFilteredRecOut {
    let (fmt, fl, h) =
        dwrite::filter_dwrite_rec(mask_format, flags, hinting, has_factory2_and_face2);
    WinPortsFilteredRecOut {
        mask_format: fmt,
        flags: fl,
        hinting: h,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_is_sfnt_face_type(face_type: u32) -> bool {
    dwrite::is_sfnt_face_type(face_type)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_clamp_table_slice(
    table_size: usize,
    offset: usize,
    length: usize,
) -> usize {
    dwrite::clamp_table_slice(table_size, offset, length).unwrap_or(0)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_advanced_metrics(
    face_type: u32,
    simulations: u32,
    head_ptr: *const u8,
    head_len: usize,
    post_ptr: *const u8,
    post_len: usize,
    hhea_ptr: *const u8,
    hhea_len: usize,
    os2_ptr: *const u8,
    os2_len: usize,
    has_fvar: bool,
) -> WinPortsDWriteAdvancedOut {
    let head = if head_ptr.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(head_ptr, head_len))
    };
    let post = if post_ptr.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(post_ptr, post_len))
    };
    let hhea = if hhea_ptr.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(hhea_ptr, hhea_len))
    };
    let os2 = if os2_ptr.is_null() {
        None
    } else {
        Some(slice::from_raw_parts(os2_ptr, os2_len))
    };
    let m: DWriteAdvancedMetrics =
        dwrite::compute_dwrite_advanced_metrics(face_type, simulations, head, post, hhea, os2, has_fvar);
    WinPortsDWriteAdvancedOut {
        font_type: m.font_type,
        is_supported_sfnt: m.is_supported_sfnt,
        flags: m.flags,
        style: m.style,
        italic_angle: m.italic_angle,
        bbox_left: m.bbox_left,
        bbox_top: m.bbox_top,
        bbox_right: m.bbox_right,
        bbox_bottom: m.bbox_bottom,
        os2_fs_type_be: m.os2_fs_type_be,
        has_ot_tables: m.has_ot_tables,
    }
}

// ============================================================================
// 7. DirectWrite ScalerContext (`SkScalerContext_win_dw`)
// ============================================================================

#[repr(C)]
pub struct WinPortsDwRenderConfigIn {
    pub real_text_size: f32,
    pub mask_format: u8,
    pub flags: u32,
    pub hinting: u8,
    pub pre_skew_x: f32,
    pub post00: f32,
    pub post01: f32,
    pub post10: f32,
    pub post11: f32,
    pub is_linear_metrics: bool,
    pub has_factory2_and_face2: bool,
    pub has_cbdt: bool,
}

#[repr(C)]
pub struct WinPortsDwRenderConfigOut {
    pub text_size_render: f32,
    pub text_size_measure: f32,
    pub rendering_mode: u32,
    pub texture_type: u32,
    pub measuring_mode: u32,
    pub antialias_mode: u32,
    pub grid_fit_mode: u32,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_select_render_config(
    input: *const WinPortsDwRenderConfigIn,
    gasp_ptr: *const u8,
    gasp_len: usize,
    eblc_ptr: *const u8,
    eblc_len: usize,
    ebsc_ptr: *const u8,
    ebsc_len: usize,
    maxp_ptr: *const u8,
    maxp_len: usize,
) -> WinPortsDwRenderConfigOut {
    let inp = &*input;
    let cfg_in = DwRenderingConfigInput {
        real_text_size: inp.real_text_size,
        mask_format: inp.mask_format,
        flags: inp.flags,
        hinting: inp.hinting,
        pre_skew_x: inp.pre_skew_x,
        post_2x2: [[inp.post00, inp.post01], [inp.post10, inp.post11]],
        is_linear_metrics: inp.is_linear_metrics,
        has_factory2_and_face2: inp.has_factory2_and_face2,
        has_cbdt: inp.has_cbdt,
    };
    let gasp = (!gasp_ptr.is_null()).then(|| slice::from_raw_parts(gasp_ptr, gasp_len));
    let eblc = (!eblc_ptr.is_null()).then(|| slice::from_raw_parts(eblc_ptr, eblc_len));
    let ebsc = (!ebsc_ptr.is_null()).then(|| slice::from_raw_parts(ebsc_ptr, ebsc_len));
    let maxp = (!maxp_ptr.is_null()).then(|| slice::from_raw_parts(maxp_ptr, maxp_len));

    let out: DwRenderingConfig =
        dwrite_scaler::select_dw_rendering_config(&cfg_in, gasp, eblc, ebsc, maxp);
    WinPortsDwRenderConfigOut {
        text_size_render: out.text_size_render,
        text_size_measure: out.text_size_measure,
        rendering_mode: out.rendering_mode,
        texture_type: out.texture_type,
        measuring_mode: out.measuring_mode,
        antialias_mode: out.antialias_mode,
        grid_fit_mode: out.grid_fit_mode,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_compute_advance_x(
    text_size_measure: f32,
    advance_width: u32,
    design_units_per_em: u16,
    measuring_mode: u32,
) -> f32 {
    dwrite_scaler::compute_dw_advance_x(
        text_size_measure,
        advance_width,
        design_units_per_em,
        measuring_mode,
    )
}

#[repr(C)]
pub struct WinPortsDwRawFontMetrics {
    pub design_units_per_em: u16,
    pub ascent: u16,
    pub descent: u16,
    pub line_gap: i16,
    pub cap_height: u16,
    pub x_height: u16,
    pub underline_position: i16,
    pub underline_thickness: u16,
    pub strikethrough_position: i16,
    pub strikethrough_thickness: u16,
    pub has_variations: bool,
    pub has_metrics1_box: bool,
    pub glyph_box_left: i16,
    pub glyph_box_top: i16,
    pub glyph_box_right: i16,
    pub glyph_box_bottom: i16,
}

#[repr(C)]
pub struct WinPortsDwFontMetricsOut {
    pub flags: u32,
    pub top: f32,
    pub ascent: f32,
    pub descent: f32,
    pub bottom: f32,
    pub leading: f32,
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

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_compute_font_metrics(
    text_size_render: f32,
    raw: *const WinPortsDwRawFontMetrics,
    head_ptr: *const u8,
    head_len: usize,
) -> WinPortsDwFontMetricsOut {
    let r = &*raw;
    let raw_in = DwRawFontMetrics {
        design_units_per_em: r.design_units_per_em,
        ascent: r.ascent,
        descent: r.descent,
        line_gap: r.line_gap,
        cap_height: r.cap_height,
        x_height: r.x_height,
        underline_position: r.underline_position,
        underline_thickness: r.underline_thickness,
        strikethrough_position: r.strikethrough_position,
        strikethrough_thickness: r.strikethrough_thickness,
        has_variations: r.has_variations,
        has_metrics1_box: r.has_metrics1_box,
        glyph_box_left: r.glyph_box_left,
        glyph_box_top: r.glyph_box_top,
        glyph_box_right: r.glyph_box_right,
        glyph_box_bottom: r.glyph_box_bottom,
    };
    let head = (!head_ptr.is_null()).then(|| slice::from_raw_parts(head_ptr, head_len));
    let fm: DwFontMetrics = dwrite_scaler::compute_dw_font_metrics(text_size_render, &raw_in, head);
    WinPortsDwFontMetricsOut {
        flags: fm.flags,
        top: fm.top,
        ascent: fm.ascent,
        descent: fm.descent,
        bottom: fm.bottom,
        leading: fm.leading,
        max_char_width: fm.max_char_width,
        x_min: fm.x_min,
        x_max: fm.x_max,
        x_height: fm.x_height,
        cap_height: fm.cap_height,
        underline_thickness: fm.underline_thickness,
        underline_position: fm.underline_position,
        strikeout_thickness: fm.strikeout_thickness,
        strikeout_position: fm.strikeout_position,
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_bilevel_to_bw(
    src: *const u8,
    width: usize,
    height: usize,
    dst: *mut u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, width.saturating_mul(height));
    let dst_rb = (width + 7) >> 3;
    let d = slice::from_raw_parts_mut(dst, dst_rb.saturating_mul(height));
    dwrite_scaler::dw_bilevel_to_bw(s, width, height, d);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_grayscale_to_a8(
    src: *const u8,
    width: usize,
    height: usize,
    dst: *mut u8,
    dst_rb: usize,
    preblend_g: *const u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, width.saturating_mul(height));
    let d = slice::from_raw_parts_mut(dst, dst_rb.saturating_mul(height));
    dwrite_scaler::dw_grayscale_to_a8(s, width, height, d, dst_rb, lut_opt(preblend_g));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_rgb_to_a8(
    src: *const u8,
    width: usize,
    height: usize,
    dst: *mut u8,
    dst_rb: usize,
    preblend_g: *const u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, width.saturating_mul(height).saturating_mul(3));
    let d = slice::from_raw_parts_mut(dst, dst_rb.saturating_mul(height));
    dwrite_scaler::dw_rgb_to_a8(s, width, height, d, dst_rb, lut_opt(preblend_g));
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_rgb_to_lcd16(
    src: *const u8,
    width: usize,
    height: usize,
    dst: *mut u8,
    dst_rb: usize,
    is_rgb: bool,
    preblend_r: *const u8,
    preblend_g: *const u8,
    preblend_b: *const u8,
) {
    if src.is_null() || dst.is_null() || width == 0 || height == 0 {
        return;
    }
    let s = slice::from_raw_parts(src, width.saturating_mul(height).saturating_mul(3));
    let d = slice::from_raw_parts_mut(dst, dst_rb.saturating_mul(height));
    let pre = match (lut_opt(preblend_r), lut_opt(preblend_g), lut_opt(preblend_b)) {
        (Some(r), Some(g), Some(b)) => Some((r, g, b)),
        _ => None,
    };
    dwrite_scaler::dw_rgb_to_lcd16(s, width, height, d, dst_rb, is_rgb, pre);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_resolve_colr_v0_color(
    palette_index: u16,
    foreground_color: u32,
    palette: *const u32,
    palette_count: usize,
    out_valid: *mut bool,
) -> u32 {
    let pal = if palette.is_null() || palette_count == 0 {
        &[]
    } else {
        slice::from_raw_parts(palette, palette_count)
    };
    let (color, valid) = dwrite_scaler::resolve_colr_v0_color(palette_index, foreground_color, pal);
    if !out_valid.is_null() {
        *out_valid = valid;
    }
    color
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_extend_to_tile_mode(extend_mode: u32) -> u32 {
    dwrite_scaler::dw_extend_mode_to_tile_mode(extend_mode)
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_dw_composite_to_blend_mode(composite_mode: u32) -> u32 {
    dwrite_scaler::dw_composite_mode_to_blend_mode(composite_mode)
}

#[repr(C)]
pub struct WinPortsGradientStop {
    pub position: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[repr(C)]
pub struct WinPortsGradientStopBuf {
    pub ptr: *mut WinPortsGradientStop,
    pub len: usize,
    pub cap: usize,
}

impl WinPortsGradientStopBuf {
    fn from_stops(stops: Vec<GradientStop>) -> Self {
        let mut out: Vec<WinPortsGradientStop> = stops
            .into_iter()
            .map(|s| WinPortsGradientStop {
                position: s.position,
                r: s.color[0],
                g: s.color[1],
                b: s.color[2],
                a: s.color[3],
            })
            .collect();
        let res = Self {
            ptr: out.as_mut_ptr(),
            len: out.len(),
            cap: out.capacity(),
        };
        std::mem::forget(out);
        res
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
pub unsafe extern "C" fn skia_rs_win_ports_free_gradient_stops(buf: WinPortsGradientStopBuf) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[repr(C)]
pub struct WinPortsColrLinearOut {
    /// 0=Empty, 1=Solid, 2=Gradient
    pub kind: u32,
    pub solid: WinPortsColorF,
    pub p0x: f32,
    pub p0y: f32,
    pub p1x: f32,
    pub p1y: f32,
    pub tile_mode: u32,
    pub stops: WinPortsGradientStopBuf,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_prepare_colr_linear(
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    extend_mode: u32,
    in_stops: *const WinPortsGradientStop,
    stop_count: usize,
) -> WinPortsColrLinearOut {
    let stops: Vec<GradientStop> = if in_stops.is_null() || stop_count == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(in_stops, stop_count)
            .iter()
            .map(|s| GradientStop {
                position: s.position,
                color: [s.r, s.g, s.b, s.a],
            })
            .collect()
    };
    let zero_c = WinPortsColorF {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    match dwrite_scaler::prepare_colrv1_linear_gradient([x0, y0], [x1, y1], [x2, y2], extend_mode, stops)
    {
        ColrLinearPlan::Empty => WinPortsColrLinearOut {
            kind: 0,
            solid: zero_c,
            p0x: 0.0,
            p0y: 0.0,
            p1x: 0.0,
            p1y: 0.0,
            tile_mode: 0,
            stops: WinPortsGradientStopBuf::empty(),
        },
        ColrLinearPlan::Solid(c) => WinPortsColrLinearOut {
            kind: 1,
            solid: WinPortsColorF {
                r: c[0],
                g: c[1],
                b: c[2],
                a: c[3],
            },
            p0x: 0.0,
            p0y: 0.0,
            p1x: 0.0,
            p1y: 0.0,
            tile_mode: 0,
            stops: WinPortsGradientStopBuf::empty(),
        },
        ColrLinearPlan::Gradient {
            p0,
            p1,
            tile_mode,
            stops,
        } => WinPortsColrLinearOut {
            kind: 2,
            solid: zero_c,
            p0x: p0[0],
            p0y: p0[1],
            p1x: p1[0],
            p1y: p1[1],
            tile_mode,
            stops: WinPortsGradientStopBuf::from_stops(stops),
        },
    }
}

#[repr(C)]
pub struct WinPortsColrRadialOut {
    /// 0=Empty, 1=Solid, 2=Gradient
    pub kind: u32,
    pub solid: WinPortsColorF,
    pub start_x: f32,
    pub start_y: f32,
    pub start_radius: f32,
    pub end_x: f32,
    pub end_y: f32,
    pub end_radius: f32,
    pub tile_mode: u32,
    pub stops: WinPortsGradientStopBuf,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_prepare_colr_radial(
    x0: f32,
    y0: f32,
    r0: f32,
    x1: f32,
    y1: f32,
    r1: f32,
    extend_mode: u32,
    in_stops: *const WinPortsGradientStop,
    stop_count: usize,
) -> WinPortsColrRadialOut {
    let stops: Vec<GradientStop> = if in_stops.is_null() || stop_count == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(in_stops, stop_count)
            .iter()
            .map(|s| GradientStop {
                position: s.position,
                color: [s.r, s.g, s.b, s.a],
            })
            .collect()
    };
    let zero_c = WinPortsColorF {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    match dwrite_scaler::prepare_colrv1_radial_gradient([x0, y0], r0, [x1, y1], r1, extend_mode, stops)
    {
        ColrRadialPlan::Empty => WinPortsColrRadialOut {
            kind: 0,
            solid: zero_c,
            start_x: 0.0,
            start_y: 0.0,
            start_radius: 0.0,
            end_x: 0.0,
            end_y: 0.0,
            end_radius: 0.0,
            tile_mode: 0,
            stops: WinPortsGradientStopBuf::empty(),
        },
        ColrRadialPlan::Solid(c) => WinPortsColrRadialOut {
            kind: 1,
            solid: WinPortsColorF {
                r: c[0],
                g: c[1],
                b: c[2],
                a: c[3],
            },
            start_x: 0.0,
            start_y: 0.0,
            start_radius: 0.0,
            end_x: 0.0,
            end_y: 0.0,
            end_radius: 0.0,
            tile_mode: 0,
            stops: WinPortsGradientStopBuf::empty(),
        },
        ColrRadialPlan::Gradient {
            start,
            start_radius,
            end,
            end_radius,
            tile_mode,
            stops,
        } => WinPortsColrRadialOut {
            kind: 2,
            solid: zero_c,
            start_x: start[0],
            start_y: start[1],
            start_radius,
            end_x: end[0],
            end_y: end[1],
            end_radius,
            tile_mode,
            stops: WinPortsGradientStopBuf::from_stops(stops),
        },
    }
}

#[repr(C)]
pub struct WinPortsColrSweepOut {
    /// 0=Empty, 1=Solid, 2=Gradient
    pub kind: u32,
    pub solid: WinPortsColorF,
    pub center_x: f32,
    pub center_y: f32,
    pub start_angle: f32,
    pub end_angle: f32,
    pub tile_mode: u32,
    pub stops: WinPortsGradientStopBuf,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_dw_prepare_colr_sweep(
    cx: f32,
    cy: f32,
    start_angle: f32,
    end_angle: f32,
    extend_mode: u32,
    in_stops: *const WinPortsGradientStop,
    stop_count: usize,
) -> WinPortsColrSweepOut {
    let stops: Vec<GradientStop> = if in_stops.is_null() || stop_count == 0 {
        Vec::new()
    } else {
        slice::from_raw_parts(in_stops, stop_count)
            .iter()
            .map(|s| GradientStop {
                position: s.position,
                color: [s.r, s.g, s.b, s.a],
            })
            .collect()
    };
    let zero_c = WinPortsColorF {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    match dwrite_scaler::prepare_colrv1_sweep_gradient(
        [cx, cy],
        start_angle,
        end_angle,
        extend_mode,
        stops,
    ) {
        ColrSweepPlan::Empty => WinPortsColrSweepOut {
            kind: 0,
            solid: zero_c,
            center_x: 0.0,
            center_y: 0.0,
            start_angle: 0.0,
            end_angle: 0.0,
            tile_mode: 0,
            stops: WinPortsGradientStopBuf::empty(),
        },
        ColrSweepPlan::Solid(c) => WinPortsColrSweepOut {
            kind: 1,
            solid: WinPortsColorF {
                r: c[0],
                g: c[1],
                b: c[2],
                a: c[3],
            },
            center_x: 0.0,
            center_y: 0.0,
            start_angle: 0.0,
            end_angle: 0.0,
            tile_mode: 0,
            stops: WinPortsGradientStopBuf::empty(),
        },
        ColrSweepPlan::Gradient {
            center,
            start_angle,
            end_angle,
            tile_mode,
            stops,
        } => WinPortsColrSweepOut {
            kind: 2,
            solid: zero_c,
            center_x: center[0],
            center_y: center[1],
            start_angle,
            end_angle,
            tile_mode,
            stops: WinPortsGradientStopBuf::from_stops(stops),
        },
    }
}

// ============================================================================
// 8. WGL (`GrGLMakeNativeInterface_win`, `GrGLMakeWinInterface`)
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_wgl_native_supported(is_arm64: bool) -> bool {
    wgl::is_win_native_gl_supported(is_arm64)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_wgl_classify_version(version_str: *const c_char) -> u32 {
    if version_str.is_null() {
        return wgl::WglGlStandard::None as u32;
    }
    let s = String::from_utf8_lossy(cstr_bytes(version_str));
    wgl::classify_gl_version_string(&s) as u32
}

#[no_mangle]
pub extern "C" fn skia_rs_win_ports_wgl_is_valid_proc(addr: usize) -> bool {
    wgl::is_valid_wgl_proc_addr(addr)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_wgl_is_valid_symbol(name: *const c_char) -> bool {
    if name.is_null() {
        return false;
    }
    let s = String::from_utf8_lossy(cstr_bytes(name));
    wgl::is_valid_gl_symbol_name(&s)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_win_ports_utf16_nul_to_utf8(
    utf16: *const u16,
    max_units: usize,
    out_buf: *mut WinPortsBytes,
) {
    if out_buf.is_null() {
        return;
    }
    *out_buf = WinPortsBytes::from_vec(utf::utf16_nul_to_utf8(slice_u16(utf16, max_units)));
}
