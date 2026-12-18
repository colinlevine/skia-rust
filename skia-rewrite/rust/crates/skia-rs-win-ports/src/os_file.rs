//! Windows OS file, directory iteration, mmap/qread, logging, and executable path helpers.
//!
//! Ports logic from:
//! - `src/ports/SkOSFile_win.cpp`
//! - `src/ports/SkLog_win.cpp`
//! - `src/utils/SkGetExecutablePath_win.cpp`

/// `SkFILE_Flags` constants matching `src/core/SkOSFile.h`.
pub const SK_FILE_FLAG_READ: u32 = 0x01;
pub const SK_FILE_FLAG_WRITE: u32 = 0x02;

/// Win32 `FILE_ATTRIBUTE_DIRECTORY`.
pub const WIN32_FILE_ATTRIBUTE_DIRECTORY: u32 = 0x0000_0010;

/// Win32 `ERROR_HANDLE_EOF`.
pub const WIN32_ERROR_HANDLE_EOF: u32 = 38;

/// Maximum buffer size for `SkLogVAList` (`OutputDebugStringA`).
pub const SK_LOG_WIN_BUFFER_SIZE: usize = 2048;

/// Maps `SkFILE_Flags` to MSVC `_access` mode bits (`0` exist, `4` read, `2` write).
pub fn file_access_mode(flags: u32) -> i32 {
    let mut mode = 0;
    if (flags & SK_FILE_FLAG_READ) != 0 {
        mode |= 4;
    }
    if (flags & SK_FILE_FLAG_WRITE) != 0 {
        mode |= 2;
    }
    mode
}

/// Portable representation of Win32 `SkFILEID` for `sk_fidentical`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinFileId {
    pub volume: u64,
    pub lsb_size: u64,
    pub msb_size: u64,
}

impl WinFileId {
    /// Builds a `WinFileId` from `BY_HANDLE_FILE_INFORMATION` fields.
    pub fn from_handle_info(volume_serial: u32, file_index_low: u32, file_index_high: u32) -> Self {
        Self {
            volume: volume_serial as u64,
            lsb_size: (file_index_low as u64) + ((file_index_high as u64) << 32),
            msb_size: 0,
        }
    }

    /// Returns `true` if two `WinFileId`s identify the same underlying file.
    pub fn is_identical(&self, other: &Self) -> bool {
        self.lsb_size == other.lsb_size
            && self.msb_size == other.msb_size
            && self.volume == other.volume
    }
}

/// Validates a Win32 `LARGE_INTEGER` file size fits into `size_t` (non-negative and `<= max_usize`).
pub fn validate_mmap_file_size(file_size_quad: i64, max_usize: u64) -> Option<usize> {
    if file_size_quad < 0 {
        return None;
    }
    let u = file_size_quad as u64;
    if u > max_usize || u > (usize::MAX as u64) {
        return None;
    }
    Some(u as usize)
}

/// Splits a 64-bit file offset into Win32 `OVERLAPPED` `(Offset, OffsetHigh)`.
pub fn split_overlapped_offset(offset: u64) -> (u32, u32) {
    (offset as u32, (offset >> 32) as u32)
}

/// Clamps a `sk_qread` byte count to Win32 `DWORD` range.
pub fn clamp_qread_count(count: usize) -> u32 {
    if count > (u32::MAX as usize) {
        u32::MAX
    } else {
        count as u32
    }
}

/// Interprets the outcome of Win32 `ReadFile` for `sk_qread`.
pub fn interpret_qread_result(read_ok: bool, bytes_read: u32, last_error: u32) -> usize {
    if read_ok {
        bytes_read as usize
    } else if last_error == WIN32_ERROR_HANDLE_EOF {
        0
    } else {
        usize::MAX
    }
}

/// Builds a NUL-terminated UTF-16 wildcard search pattern for `FindFirstFileW`.
///
/// Exact match to `make_utf16_search_pattern` in `SkOSFile_win.cpp`:
/// e.g. `path = "C:/my_dir"`, `suffix = ".png"` -> `"C:/my_dir/*.png\0"`.
pub fn make_utf16_search_pattern(path: &[u8], suffix: &[u8]) -> Vec<u16> {
    let mut dst = Vec::with_capacity(path.len() + suffix.len() + 3);
    for &b in path {
        // Upstream casts `char` (signed on MSVC) to `uint16_t` via `static_cast<uint16_t>(*path++)`.
        // For ASCII/standard paths `b as u16` matches identically; preserve unsigned byte widening
        // for valid path bytes.
        dst.push((b as i8) as u16);
    }
    if !dst.is_empty() && *dst.last().unwrap() != ('/' as u16) {
        dst.push('/' as u16);
    }
    dst.push('*' as u16);
    for &b in suffix {
        dst.push((b as i8) as u16);
    }
    dst.push(0);
    dst
}

/// Returns `true` for the magic directories `"."` and `".."`.
pub fn is_magic_dir_utf16(dir: &[u16]) -> bool {
    if dir.is_empty() || dir[0] != ('.' as u16) {
        return false;
    }
    if dir.len() == 1 || dir[1] == 0 {
        return true;
    }
    dir[1] == ('.' as u16) && (dir.len() == 2 || dir[2] == 0)
}

/// Decides whether a `WIN32_FIND_DATAW` entry matches the requested `get_dir` filter.
pub fn should_accept_find_entry(file_attributes: u32, name_utf16: &[u16], get_dir: bool) -> bool {
    let is_dir = (file_attributes & WIN32_FILE_ATTRIBUTE_DIRECTORY) != 0;
    if get_dir {
        is_dir && !is_magic_dir_utf16(name_utf16)
    } else {
        !is_dir
    }
}

/// Stateful search iterator helper owned by `SkOSFile::Iter`.
#[derive(Debug, Default)]
pub struct OsFileIterState {
    pattern_utf16: Vec<u16>,
    handle_token: usize,
}

impl OsFileIterState {
    pub fn new() -> Self {
        Self {
            pattern_utf16: Vec::new(),
            handle_token: 0,
        }
    }

    pub fn reset(&mut self, path: &[u8], suffix: &[u8]) {
        self.handle_token = 0;
        self.pattern_utf16 = make_utf16_search_pattern(path, suffix);
    }

    pub fn pattern_utf16(&self) -> &[u16] {
        &self.pattern_utf16
    }

    pub fn handle_token(&self) -> usize {
        self.handle_token
    }

    pub fn set_handle_token(&mut self, token: usize) {
        self.handle_token = token;
    }
}

/// Sanitizes an executable path returned by `GetModuleFileNameA`.
///
/// Returns an empty `Vec` if `returned_len == 0`, otherwise the bytes up to the first NUL
/// (bounded by `returned_len` and `buf.len()`).
pub fn sanitize_executable_path(buf: &[u8], returned_len: u32) -> Vec<u8> {
    if returned_len == 0 {
        return Vec::new();
    }
    let limit = (returned_len as usize).min(buf.len());
    let actual_len = buf[..limit].iter().position(|&b| b == 0).unwrap_or(limit);
    buf[..actual_len].to_vec()
}

/// Truncates a formatted log message to `SK_LOG_WIN_BUFFER_SIZE` bytes and appends NUL.
pub fn prepare_debug_log_buffer(msg: &[u8]) -> Vec<u8> {
    let take = msg.len().min(SK_LOG_WIN_BUFFER_SIZE);
    let mut out = Vec::with_capacity(take + 1);
    out.extend_from_slice(&msg[..take]);
    out.push(0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn access_mode_mapping() {
        assert_eq!(file_access_mode(0), 0);
        assert_eq!(file_access_mode(SK_FILE_FLAG_READ), 4);
        assert_eq!(file_access_mode(SK_FILE_FLAG_WRITE), 2);
        assert_eq!(file_access_mode(SK_FILE_FLAG_READ | SK_FILE_FLAG_WRITE), 6);
    }

    #[test]
    fn file_id_equality() {
        let a = WinFileId::from_handle_info(0x1234, 0xDEAD, 0xBEEF);
        let b = WinFileId::from_handle_info(0x1234, 0xDEAD, 0xBEEF);
        let c = WinFileId::from_handle_info(0x1234, 0xDEAD, 0xCAFE);
        assert!(a.is_identical(&b));
        assert!(!a.is_identical(&c));
    }

    #[test]
    fn search_pattern_builder() {
        let pat = make_utf16_search_pattern(b"C:/my_dir", b".png");
        let expected: Vec<u16> = "C:/my_dir/*.png\0".encode_utf16().collect();
        assert_eq!(pat, expected);

        let pat_slash = make_utf16_search_pattern(b"C:/my_dir/", b".png");
        assert_eq!(pat_slash, expected);

        let pat_empty = make_utf16_search_pattern(b"", b"");
        let expected_empty: Vec<u16> = "*\0".encode_utf16().collect();
        assert_eq!(pat_empty, expected_empty);
    }

    #[test]
    fn magic_dir_and_entry_filter() {
        let dot: Vec<u16> = ".\0".encode_utf16().collect();
        let dotdot: Vec<u16> = "..\0".encode_utf16().collect();
        let sub: Vec<u16> = "subdir\0".encode_utf16().collect();
        let file: Vec<u16> = "a.png\0".encode_utf16().collect();

        assert!(is_magic_dir_utf16(&dot));
        assert!(is_magic_dir_utf16(&dotdot));
        assert!(!is_magic_dir_utf16(&sub));

        assert!(!should_accept_find_entry(WIN32_FILE_ATTRIBUTE_DIRECTORY, &dot, true));
        assert!(!should_accept_find_entry(WIN32_FILE_ATTRIBUTE_DIRECTORY, &dotdot, true));
        assert!(should_accept_find_entry(WIN32_FILE_ATTRIBUTE_DIRECTORY, &sub, true));
        assert!(!should_accept_find_entry(0, &file, true));
        assert!(should_accept_find_entry(0, &file, false));
        assert!(!should_accept_find_entry(WIN32_FILE_ATTRIBUTE_DIRECTORY, &sub, false));
    }

    #[test]
    fn qread_and_mmap_helpers() {
        assert_eq!(validate_mmap_file_size(-1, u64::MAX), None);
        assert_eq!(validate_mmap_file_size(4096, u64::MAX), Some(4096));
        assert_eq!(split_overlapped_offset(0x0000_0005_1234_5678), (0x1234_5678, 5));
        assert_eq!(interpret_qread_result(true, 128, 0), 128);
        assert_eq!(interpret_qread_result(false, 0, WIN32_ERROR_HANDLE_EOF), 0);
        assert_eq!(interpret_qread_result(false, 0, 5), usize::MAX);
    }
}
