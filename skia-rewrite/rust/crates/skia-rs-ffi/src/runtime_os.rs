//! C++/Rust FFI bindings for `skia-rs-runtime-os` (`P6A.3`).
//!
//! Covers:
//! - `src/core/SkATrace.cpp`
//! - `src/core/SkDebug.cpp`
//! - `src/core/SkLog.cpp`
//! - `src/ports/SkLog_stdio.cpp`
//! - `src/ports/SkOSFile_posix.cpp`
//! - `src/ports/SkOSFile_stdio.cpp`
//! - `src/ports/SkGlobalInitialization_default.cpp`
//! - `src/utils/SkOSPath.cpp`
//! - `src/utils/SkGetExecutablePath_linux.cpp`
//! - `src/utils/SkEventTracer.cpp`
//! - `src/utils/SkLogHandler.cpp`

use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr;
use std::slice;

use skia_rs_runtime_os::exec_path;
use skia_rs_runtime_os::global_init::{self, InitPhase, RegistrationGroup};
use skia_rs_runtime_os::logging::{self, LogPriority};
use skia_rs_runtime_os::os_file::{self, DirIter};
use skia_rs_runtime_os::os_path;
use skia_rs_runtime_os::trace;

// ============================================================================
// Owned byte buffer & opaque handles (all prefixed `RuntimeOs*`)
// ============================================================================

#[repr(C)]
pub struct RuntimeOsBytes {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl RuntimeOsBytes {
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

/// Opaque handle backing `SkOSFile::Iter`.
pub struct RuntimeOsDirIter {
    inner: DirIter,
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_free_bytes(buf: RuntimeOsBytes) {
    if !buf.ptr.is_null() && buf.cap > 0 {
        drop(Vec::from_raw_parts(buf.ptr, buf.len, buf.cap));
    }
}

#[inline]
unsafe fn cstr_bytes<'a>(ptr: *const c_char) -> Option<&'a [u8]> {
    if ptr.is_null() {
        None
    } else {
        Some(CStr::from_ptr(ptr).to_bytes())
    }
}

// ============================================================================
// Private C stdio / POSIX syscall declarations (hidden from gen_ffi_headers)
// ============================================================================

mod posix_sys {
    use std::ffi::{c_char, c_int, c_long, c_void};
    #[cfg(unix)]
    use std::fs::File;
    #[cfg(unix)]
    use std::mem::ManuallyDrop;
    #[cfg(unix)]
    use std::os::unix::fs::{FileExt, MetadataExt};
    #[cfg(unix)]
    use std::os::unix::io::FromRawFd;
    #[cfg(unix)]
    use std::ptr;

    #[cfg(unix)]
    use skia_rs_runtime_os::os_file;

    pub const SEEK_SET: c_int = 0;
    pub const SEEK_END: c_int = 2;

    #[cfg(unix)]
    pub const PROT_READ: c_int = 0x1;
    #[cfg(unix)]
    pub const MAP_PRIVATE: c_int = 0x02;
    #[cfg(unix)]
    pub const MAP_FAILED: *mut c_void = (!0usize) as *mut c_void;

    #[cfg(all(unix, target_os = "emscripten"))]
    pub type OffT = i64;
    #[cfg(all(unix, not(target_os = "emscripten")))]
    pub type OffT = c_long;

    extern "C" {
        pub fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
        pub fn fclose(stream: *mut c_void) -> c_int;
        pub fn ftell(stream: *mut c_void) -> c_long;
        pub fn fseek(stream: *mut c_void, offset: c_long, whence: c_int) -> c_int;
        pub fn fwrite(
            ptr: *const c_void,
            size: usize,
            nmemb: usize,
            stream: *mut c_void,
        ) -> usize;
        pub fn fflush(stream: *mut c_void) -> c_int;

        #[cfg(unix)]
        pub fn fileno(stream: *mut c_void) -> c_int;
        #[cfg(unix)]
        pub fn access(path: *const c_char, mode: c_int) -> c_int;
        #[cfg(unix)]
        pub fn mmap(
            addr: *mut c_void,
            length: usize,
            prot: c_int,
            flags: c_int,
            fd: c_int,
            offset: OffT,
        ) -> *mut c_void;
        #[cfg(unix)]
        pub fn munmap(addr: *mut c_void, length: usize) -> c_int;
    }

    #[cfg(all(unix, not(target_os = "android")))]
    pub unsafe fn fsync_fd(fd: c_int) {
        let file = ManuallyDrop::new(File::from_raw_fd(fd));
        let _ = file.sync_all();
    }

    #[cfg(unix)]
    pub unsafe fn fds_identical(fd_a: c_int, fd_b: c_int) -> bool {
        let fa = ManuallyDrop::new(File::from_raw_fd(fd_a));
        let fb = ManuallyDrop::new(File::from_raw_fd(fd_b));
        let (Ok(ma), Ok(mb)) = (fa.metadata(), fb.metadata()) else {
            return false;
        };
        os_file::file_ids_equal(ma.dev(), ma.ino(), mb.dev(), mb.ino())
    }

    #[cfg(unix)]
    pub unsafe fn fdmmap(fd: c_int, out_size: *mut usize) -> *mut c_void {
        let file = ManuallyDrop::new(File::from_raw_fd(fd));
        let Ok(meta) = file.metadata() else {
            return ptr::null_mut();
        };
        let Some(file_size) = os_file::validate_mmap_file(meta.is_file(), meta.len()) else {
            return ptr::null_mut();
        };
        let addr = mmap(ptr::null_mut(), file_size, PROT_READ, MAP_PRIVATE, fd, 0);
        if addr == MAP_FAILED {
            return ptr::null_mut();
        }
        *out_size = file_size;
        addr
    }

    #[cfg(unix)]
    pub unsafe fn pread_fd(fd: c_int, buf: &mut [u8], offset: u64) -> usize {
        let file = ManuallyDrop::new(File::from_raw_fd(fd));
        match file.read_at(buf, offset) {
            Ok(n) => n,
            Err(_) => usize::MAX,
        }
    }
}

// ============================================================================
// `src/utils/SkOSPath.cpp` FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_path_join(
    root_path: *const c_char,
    relative_path: *const c_char,
    separator: u8,
    out: *mut RuntimeOsBytes,
) {
    if out.is_null() {
        return;
    }
    let joined = os_path::join(cstr_bytes(root_path), cstr_bytes(relative_path), separator);
    *out = RuntimeOsBytes::from_vec(joined);
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_path_basename(
    full_path: *const c_char,
    separator: u8,
    out: *mut RuntimeOsBytes,
) {
    if out.is_null() {
        return;
    }
    let base = os_path::basename(cstr_bytes(full_path), separator);
    *out = RuntimeOsBytes::from_vec(base.to_vec());
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_path_dirname(
    full_path: *const c_char,
    separator: u8,
    out: *mut RuntimeOsBytes,
) {
    if out.is_null() {
        return;
    }
    let dir = os_path::dirname(cstr_bytes(full_path), separator);
    *out = RuntimeOsBytes::from_vec(dir.to_vec());
}

// ============================================================================
// `src/utils/SkGetExecutablePath_linux.cpp` FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_get_executable_path(out: *mut RuntimeOsBytes) {
    if out.is_null() {
        return;
    }
    *out = RuntimeOsBytes::from_vec(exec_path::executable_path());
}

// ============================================================================
// `src/ports/SkOSFile_stdio.cpp` & `src/ports/SkOSFile_posix.cpp` FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fopen(
    path: *const c_char,
    flags: u32,
    log_on_write_error: bool,
) -> *mut c_void {
    if path.is_null() {
        return ptr::null_mut();
    }
    let mode = os_file::fopen_mode(flags);
    let file = posix_sys::fopen(path, mode.as_ptr() as *const c_char);
    if file.is_null() && log_on_write_error && (flags & os_file::FILE_FLAG_WRITE) != 0 {
        let err = std::io::Error::last_os_error();
        let errno = err.raw_os_error().unwrap_or(0);
        let path_bytes = CStr::from_ptr(path).to_bytes();
        let msg = os_file::format_fopen_write_error(path_bytes, flags, errno, &err.to_string());
        logging::write_log_stderr(LogPriority::Debug, msg.as_bytes());
    }
    file
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fclose(file: *mut c_void) {
    if !file.is_null() {
        posix_sys::fclose(file);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fgetsize(file: *mut c_void) -> usize {
    if file.is_null() {
        return 0;
    }
    let curr = posix_sys::ftell(file);
    if curr < 0 {
        return 0;
    }
    posix_sys::fseek(file, 0, posix_sys::SEEK_END);
    let mut size = posix_sys::ftell(file);
    if size < 0 {
        size = 0;
    }
    posix_sys::fseek(file, curr, posix_sys::SEEK_SET);
    size as usize
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fwrite(
    buffer: *const c_void,
    byte_count: usize,
    file: *mut c_void,
) -> usize {
    if file.is_null() || byte_count == 0 || buffer.is_null() {
        return 0;
    }
    posix_sys::fwrite(buffer, 1, byte_count, file)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fflush(file: *mut c_void) {
    if !file.is_null() {
        posix_sys::fflush(file);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fsync(file: *mut c_void) {
    #[cfg(all(unix, not(target_os = "android")))]
    {
        if !file.is_null() {
            let fd = posix_sys::fileno(file);
            if fd >= 0 {
                posix_sys::fsync_fd(fd);
            }
        }
    }
    #[cfg(not(all(unix, not(target_os = "android"))))]
    {
        let _ = file;
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_ftell(file: *mut c_void) -> usize {
    if file.is_null() {
        return 0;
    }
    let curr = posix_sys::ftell(file);
    if curr < 0 {
        0
    } else {
        curr as usize
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fileno(file: *mut c_void) -> c_int {
    if file.is_null() {
        return -1;
    }
    #[cfg(unix)]
    {
        posix_sys::fileno(file)
    }
    #[cfg(not(unix))]
    {
        -1
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fidentical(a: *mut c_void, b: *mut c_void) -> bool {
    if a.is_null() || b.is_null() {
        return false;
    }
    #[cfg(unix)]
    {
        let fd_a = posix_sys::fileno(a);
        let fd_b = posix_sys::fileno(b);
        if fd_a < 0 || fd_b < 0 {
            return false;
        }
        posix_sys::fds_identical(fd_a, fd_b)
    }
    #[cfg(not(unix))]
    {
        false
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fdmmap(
    fd: c_int,
    out_size: *mut usize,
) -> *mut c_void {
    if fd < 0 || out_size.is_null() {
        return ptr::null_mut();
    }
    #[cfg(unix)]
    {
        posix_sys::fdmmap(fd, out_size)
    }
    #[cfg(not(unix))]
    {
        ptr::null_mut()
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fmmap(
    file: *mut c_void,
    out_size: *mut usize,
) -> *mut c_void {
    let fd = skia_rs_runtime_os_fileno(file);
    if fd < 0 {
        return ptr::null_mut();
    }
    skia_rs_runtime_os_fdmmap(fd, out_size)
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_fmunmap(addr: *const c_void, length: usize) {
    #[cfg(unix)]
    {
        if !addr.is_null() {
            posix_sys::munmap(addr as *mut c_void, length);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (addr, length);
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_qread(
    file: *mut c_void,
    buffer: *mut c_void,
    count: usize,
    offset: usize,
) -> usize {
    let fd = skia_rs_runtime_os_fileno(file);
    if fd < 0 {
        return usize::MAX;
    }
    if count == 0 {
        return 0;
    }
    if buffer.is_null() {
        return usize::MAX;
    }
    #[cfg(unix)]
    {
        let Ok(offset_i64) = i64::try_from(offset) else {
            return usize::MAX;
        };
        let buf = slice::from_raw_parts_mut(buffer as *mut u8, count);
        posix_sys::pread_fd(fd, buf, offset_i64 as u64)
    }
    #[cfg(not(unix))]
    {
        let _ = offset;
        usize::MAX
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_exists(path: *const c_char, flags: u32) -> bool {
    if path.is_null() {
        return false;
    }
    #[cfg(unix)]
    {
        let mode = os_file::posix_access_mode(flags);
        posix_sys::access(path, mode) == 0
    }
    #[cfg(not(unix))]
    {
        let bytes = CStr::from_ptr(path).to_bytes();
        let p = os_file::bytes_to_path_owned(bytes);
        os_file::exists_path(&p, flags)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_isdir(path: *const c_char) -> bool {
    if path.is_null() {
        return false;
    }
    let bytes = CStr::from_ptr(path).to_bytes();
    #[cfg(unix)]
    {
        os_file::is_dir(os_file::bytes_to_path(bytes))
    }
    #[cfg(not(unix))]
    {
        let p = os_file::bytes_to_path_owned(bytes);
        os_file::is_dir(&p)
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_mkdir(path: *const c_char) -> bool {
    if path.is_null() {
        return false;
    }
    let bytes = CStr::from_ptr(path).to_bytes();
    #[cfg(unix)]
    {
        os_file::mkdir(os_file::bytes_to_path(bytes))
    }
    #[cfg(not(unix))]
    {
        let p = os_file::bytes_to_path_owned(bytes);
        os_file::mkdir(&p)
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_dir_iter_create() -> *mut RuntimeOsDirIter {
    Box::into_raw(Box::new(RuntimeOsDirIter {
        inner: DirIter::new(),
    }))
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_dir_iter_destroy(iter: *mut RuntimeOsDirIter) {
    if !iter.is_null() {
        drop(Box::from_raw(iter));
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_dir_iter_reset(
    iter: *mut RuntimeOsDirIter,
    path: *const c_char,
    suffix: *const c_char,
) {
    if iter.is_null() {
        return;
    }
    let suffix_bytes = cstr_bytes(suffix);
    match cstr_bytes(path) {
        Some(path_bytes) => {
            #[cfg(unix)]
            {
                (*iter)
                    .inner
                    .reset(Some(os_file::bytes_to_path(path_bytes)), suffix_bytes);
            }
            #[cfg(not(unix))]
            {
                let owned = os_file::bytes_to_path_owned(path_bytes);
                (*iter).inner.reset(Some(&owned), suffix_bytes);
            }
        }
        None => {
            (*iter).inner.reset(None, None);
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_dir_iter_next(
    iter: *mut RuntimeOsDirIter,
    get_dir: bool,
    out_name: *mut RuntimeOsBytes,
) -> bool {
    if iter.is_null() {
        if !out_name.is_null() {
            *out_name = RuntimeOsBytes::empty();
        }
        return false;
    }
    match (*iter).inner.next_entry(get_dir) {
        Some(entry_name) => {
            if !out_name.is_null() {
                *out_name = RuntimeOsBytes::from_vec(entry_name);
            }
            true
        }
        None => {
            if !out_name.is_null() {
                *out_name = RuntimeOsBytes::empty();
            }
            false
        }
    }
}

// ============================================================================
// Logging & `SkLogHandler` FFI
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn skia_rs_runtime_os_log_write(
    priority: i32,
    data: *const c_char,
    len: usize,
) {
    if data.is_null() || len == 0 {
        return;
    }
    let prio = LogPriority::from_i32(priority);
    let bytes = slice::from_raw_parts(data as *const u8, len);
    logging::write_log_stderr(prio, bytes);
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_log_handler_set_instance(handler: *mut c_void) -> bool {
    logging::GLOBAL_LOG_HANDLER.set_instance(handler as usize)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_log_handler_get_instance() -> *mut c_void {
    logging::GLOBAL_LOG_HANDLER.get_instance() as *mut c_void
}

// ============================================================================
// `SkEventTracer` & `SkATrace` FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_event_tracer_set_instance(tracer: *mut c_void) -> bool {
    trace::GLOBAL_EVENT_TRACER.set_instance(tracer as usize)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_event_tracer_get_instance() -> *mut c_void {
    trace::GLOBAL_EVENT_TRACER.get_instance() as *mut c_void
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_default_tracer_category_enabled_flag() -> *const u8 {
    &trace::DEFAULT_CATEGORY_ENABLED_FLAG as *const u8
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_default_tracer_category_group_name() -> *const c_char {
    trace::DEFAULT_CATEGORY_GROUP_NAME.as_ptr() as *const c_char
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_atrace_add_event_actions(
    is_enabled: bool,
    phase: u8,
) -> u8 {
    trace::atrace_add_event_actions(is_enabled, phase)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_atrace_should_end_section(is_enabled: bool) -> bool {
    trace::atrace_should_end_section(is_enabled)
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_atrace_category_enabled_flag() -> *const u8 {
    &trace::ATRACE_CATEGORY_ENABLED_FLAG as *const u8
}

// ============================================================================
// `SkGlobalInitialization_default.cpp` FFI
// ============================================================================

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_global_init_begin(phase: u8) -> bool {
    match InitPhase::from_u8(phase) {
        Some(p) => global_init::GLOBAL_INIT_TRACKER.begin_phase(p),
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_global_init_record_group(group: u8) {
    if let Some(g) = RegistrationGroup::from_u8(group) {
        global_init::GLOBAL_INIT_TRACKER.record_group(g);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_global_init_finish(phase: u8) {
    if let Some(p) = InitPhase::from_u8(phase) {
        global_init::GLOBAL_INIT_TRACKER.finish_phase(p);
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_global_init_is_done(phase: u8) -> bool {
    match InitPhase::from_u8(phase) {
        Some(p) => global_init::GLOBAL_INIT_TRACKER.is_phase_done(p),
        None => false,
    }
}

#[no_mangle]
pub extern "C" fn skia_rs_runtime_os_global_init_completed_groups() -> u32 {
    global_init::GLOBAL_INIT_TRACKER.completed_groups_mask()
}
