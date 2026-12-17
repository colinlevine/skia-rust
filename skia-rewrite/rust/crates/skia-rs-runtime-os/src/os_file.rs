//! Pure-Rust logic for `src/ports/SkOSFile_posix.cpp` and
//! `src/ports/SkOSFile_stdio.cpp`.
//!
//! Provides safe filesystem operations (`is_dir`, `exists_path`, `mkdir`,
//! `DirIter`), `fopen` mode formatting, POSIX `access` mode computation,
//! `mmap` stat validation, and file-identity comparison.

use std::ffi::OsStr;
use std::fs::{self, ReadDir};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Matches `SkFILE_Flags::kRead_SkFILE_Flag`.
pub const FILE_FLAG_READ: u32 = 0x01;
/// Matches `SkFILE_Flags::kWrite_SkFILE_Flag`.
pub const FILE_FLAG_WRITE: u32 = 0x02;

/// POSIX `access(2)` constants (standard across Linux/macOS/BSD/Android).
pub const POSIX_F_OK: i32 = 0;
pub const POSIX_W_OK: i32 = 2;
pub const POSIX_R_OK: i32 = 4;

/// Builds the NUL-terminated C `fopen` permission string matching
/// `sk_fopen` in `src/ports/SkOSFile_stdio.cpp`.
///
/// - `0` -> `b"b\0\0\0"`
/// - `READ` -> `b"rb\0\0"`
/// - `WRITE` -> `b"wb\0\0"`
/// - `READ | WRITE` -> `b"rwb\0"`
pub fn fopen_mode(flags: u32) -> [u8; 4] {
    let mut perm = [0u8; 4];
    let mut idx = 0usize;
    if (flags & FILE_FLAG_READ) != 0 {
        perm[idx] = b'r';
        idx += 1;
    }
    if (flags & FILE_FLAG_WRITE) != 0 {
        perm[idx] = b'w';
        idx += 1;
    }
    perm[idx] = b'b';
    perm
}

/// Returns the NUL-stripped ASCII view of `fopen_mode(flags)`.
pub fn fopen_mode_str(flags: u32) -> &'static str {
    match (
        (flags & FILE_FLAG_READ) != 0,
        (flags & FILE_FLAG_WRITE) != 0,
    ) {
        (false, false) => "b",
        (true, false) => "rb",
        (false, true) => "wb",
        (true, true) => "rwb",
    }
}

/// Converts `SkFILE_Flags` to a POSIX `access(2)` mode bitmask.
pub fn posix_access_mode(flags: u32) -> i32 {
    let mut mode = POSIX_F_OK;
    if (flags & FILE_FLAG_READ) != 0 {
        mode |= POSIX_R_OK;
    }
    if (flags & FILE_FLAG_WRITE) != 0 {
        mode |= POSIX_W_OK;
    }
    mode
}

/// Converts raw OS path bytes into a `&Path` without lossy UTF-8 conversion on Unix.
#[cfg(unix)]
pub fn bytes_to_path(bytes: &[u8]) -> &Path {
    use std::os::unix::ffi::OsStrExt;
    Path::new(OsStr::from_bytes(bytes))
}

/// Converts raw OS path bytes into a `PathBuf` on non-Unix platforms.
#[cfg(not(unix))]
pub fn bytes_to_path_owned(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

/// Converts an `&OsStr` into raw OS bytes.
#[cfg(unix)]
pub fn os_str_to_bytes(s: &OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    s.as_bytes().to_vec()
}

/// Converts an `&OsStr` into UTF-8 bytes on non-Unix platforms.
#[cfg(not(unix))]
pub fn os_str_to_bytes(s: &OsStr) -> Vec<u8> {
    s.to_string_lossy().as_bytes().to_vec()
}

/// Returns `true` if `path` exists and resolves (following symlinks) to a
/// directory, matching `sk_isdir` in `src/ports/SkOSFile_stdio.cpp`.
pub fn is_dir(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

/// Safe pure-Rust existence check for `sk_exists`.
///
/// When `flags == 0`, checks `fs::metadata(path).is_ok()` (follows symlinks,
/// matching `access(path, F_OK)`). When read/write flags are requested without
/// invoking POSIX `access(2)`, checks Unix mode bits or readonly attribute.
pub fn exists_path(path: &Path, flags: u32) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if flags == 0 {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = meta.permissions().mode();
        if (flags & FILE_FLAG_READ) != 0 && (mode & 0o444) == 0 {
            return false;
        }
        if (flags & FILE_FLAG_WRITE) != 0 && (mode & 0o222) == 0 {
            return false;
        }
        true
    }
    #[cfg(not(unix))]
    {
        if (flags & FILE_FLAG_WRITE) != 0 && meta.permissions().readonly() {
            return false;
        }
        true
    }
}

/// Creates a single directory level at `path`, matching `sk_mkdir` in
/// `src/ports/SkOSFile_stdio.cpp`:
///
/// - If `path` is already a directory, returns `true`.
/// - If `path` already exists as a non-directory, writes diagnostic to `stderr`
///   and returns `false`.
/// - Otherwise creates the directory via `fs::create_dir` (0o777 masked by
///   umask on Unix), writing an error message to `stderr` on failure.
pub fn mkdir(path: &Path) -> bool {
    mkdir_with_err_writer(path, &mut io::stderr())
}

/// Same as [`mkdir`] but writes diagnostics to `err_out` (used by unit tests).
pub fn mkdir_with_err_writer<W: Write>(path: &Path, err_out: &mut W) -> bool {
    if is_dir(path) {
        return true;
    }
    if exists_path(path, 0) {
        let _ = writeln!(
            err_out,
            "sk_mkdir: path '{}' already exists but is not a directory",
            path.display()
        );
        return false;
    }
    match fs::create_dir(path) {
        Ok(()) => true,
        Err(e) => {
            let _ = writeln!(err_out, "mkdir() failed with error: : {e}");
            false
        }
    }
}

/// Returns `true` if `suffix` is empty or `name` ends with `suffix`, matching
/// `issuffixfor` in `src/ports/SkOSFile_posix.cpp`.
#[inline]
pub fn is_suffix_for(suffix: &[u8], name: &[u8]) -> bool {
    name.len() >= suffix.len() && &name[name.len() - suffix.len()..] == suffix
}

/// Validates metadata from `fstat` prior to `mmap`, matching `sk_fdmmap` in
/// `src/ports/SkOSFile_posix.cpp`.
///
/// Returns `Some(file_size)` iff `is_regular_file` is true and `file_len` fits
/// in `usize`.
#[inline]
pub fn validate_mmap_file(is_regular_file: bool, file_len: u64) -> Option<usize> {
    if !is_regular_file {
        return None;
    }
    usize::try_from(file_len).ok()
}

/// Compares `(dev, ino)` pairs for `sk_fidentical`.
#[inline]
pub fn file_ids_equal(dev_a: u64, ino_a: u64, dev_b: u64, ino_b: u64) -> bool {
    ino_a == ino_b && dev_a == dev_b
}

/// Formats the debug diagnostic printed by `sk_fopen` when a write open fails.
pub fn format_fopen_write_error(path: &[u8], flags: u32, errno: i32, err_msg: &str) -> String {
    let path_str = String::from_utf8_lossy(path);
    let perm = fopen_mode_str(flags);
    format!(
        "sk_fopen: fopen(\"{path_str}\", \"{perm}\") returned nullptr (errno:{errno}): {err_msg}\n"
    )
}

/// Safe Rust directory iterator matching `SkOSFile::Iter` in
/// `src/ports/SkOSFile_posix.cpp`.
///
/// Key behavioral parity details:
/// - Uses `fs::metadata` (i.e. `stat(2)`, following symlinks) just like
///   `SkOSFile_posix.cpp`, so symlinks to files/directories are classified by
///   their targets and broken symlinks are skipped.
/// - When `get_dir == true`, emits `.` and `..` in addition to child
///   directories (matching POSIX `readdir(3)` + `stat(2)`), ignoring `suffix`.
/// - When `get_dir == false`, emits non-directory entries whose filename ends
///   with `suffix` (empty suffix matches all files).
pub struct DirIter {
    read_dir: Option<ReadDir>,
    base_path: PathBuf,
    suffix: Vec<u8>,
    /// Emits `"."` (2), then `".."` (1), then delegates to `read_dir` (0) when
    /// iterating directories (`get_dir == true`).
    pending_dots: u8,
}

impl Default for DirIter {
    fn default() -> Self {
        Self::new()
    }
}

impl DirIter {
    /// Creates an empty, uninitialized iterator (equivalent to `SkOSFile::Iter()`).
    pub fn new() -> Self {
        Self {
            read_dir: None,
            base_path: PathBuf::new(),
            suffix: Vec::new(),
            pending_dots: 0,
        }
    }

    /// Creates an iterator initialized for `path` and optional `suffix`.
    pub fn with_path(path: Option<&Path>, suffix: Option<&[u8]>) -> Self {
        let mut iter = Self::new();
        iter.reset(path, suffix);
        iter
    }

    /// Resets the iterator to scan `path` with optional `suffix`, matching
    /// `SkOSFile::Iter::reset(const char path[], const char suffix[])`.
    pub fn reset(&mut self, path: Option<&Path>, suffix: Option<&[u8]>) {
        self.read_dir = None;
        self.pending_dots = 0;

        match path {
            Some(p) => {
                self.base_path = p.to_path_buf();
                if let Ok(rd) = fs::read_dir(p) {
                    self.read_dir = Some(rd);
                    self.pending_dots = 2;
                }
                self.suffix = suffix.map(|s| s.to_vec()).unwrap_or_default();
            }
            None => {
                self.base_path.clear();
                self.suffix.clear();
            }
        }
    }

    /// Advances to the next matching entry and returns its raw filename bytes.
    pub fn next_entry(&mut self, get_dir: bool) -> Option<Vec<u8>> {
        let rd = self.read_dir.as_mut()?;

        if get_dir {
            if self.pending_dots == 2 {
                self.pending_dots = 1;
                return Some(b".".to_vec());
            }
            if self.pending_dots == 1 {
                self.pending_dots = 0;
                return Some(b"..".to_vec());
            }
        }

        for entry_res in rd.by_ref() {
            let Ok(entry) = entry_res else {
                continue;
            };
            let entry_path = entry.path();
            let Ok(meta) = fs::metadata(&entry_path) else {
                continue;
            };
            let name_bytes = os_str_to_bytes(&entry.file_name());
            if get_dir {
                if meta.is_dir() {
                    return Some(name_bytes);
                }
            } else if !meta.is_dir() && is_suffix_for(&self.suffix, &name_bytes) {
                return Some(name_bytes);
            }
        }
        None
    }

    /// Returns the currently configured base path.
    pub fn base_path(&self) -> &Path {
        &self.base_path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn make_temp_dir(tag: &str) -> PathBuf {
        let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "skia_rs_runtime_os_test_{}_{}_{}",
            std::process::id(),
            tag,
            id
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn fopen_mode_matches_upstream() {
        assert_eq!(fopen_mode(0), [b'b', 0, 0, 0]);
        assert_eq!(fopen_mode(FILE_FLAG_READ), [b'r', b'b', 0, 0]);
        assert_eq!(fopen_mode(FILE_FLAG_WRITE), [b'w', b'b', 0, 0]);
        assert_eq!(
            fopen_mode(FILE_FLAG_READ | FILE_FLAG_WRITE),
            [b'r', b'w', b'b', 0]
        );
        assert_eq!(fopen_mode_str(0), "b");
        assert_eq!(fopen_mode_str(FILE_FLAG_READ), "rb");
        assert_eq!(fopen_mode_str(FILE_FLAG_WRITE), "wb");
        assert_eq!(fopen_mode_str(FILE_FLAG_READ | FILE_FLAG_WRITE), "rwb");
    }

    #[test]
    fn posix_access_mode_flags() {
        assert_eq!(posix_access_mode(0), POSIX_F_OK);
        assert_eq!(posix_access_mode(FILE_FLAG_READ), POSIX_R_OK);
        assert_eq!(posix_access_mode(FILE_FLAG_WRITE), POSIX_W_OK);
        assert_eq!(
            posix_access_mode(FILE_FLAG_READ | FILE_FLAG_WRITE),
            POSIX_R_OK | POSIX_W_OK
        );
    }

    #[test]
    fn suffix_matching_edge_cases() {
        assert!(is_suffix_for(b"", b"anything.txt"));
        assert!(is_suffix_for(b"", b""));
        assert!(is_suffix_for(b".png", b"image.png"));
        assert!(is_suffix_for(b".png", b".png"));
        assert!(!is_suffix_for(b".png", b"png"));
        assert!(!is_suffix_for(b".png", b"image.PNG"));
        assert!(!is_suffix_for(b"longer_suffix", b"short"));
    }

    #[test]
    fn mmap_and_file_id_helpers() {
        assert_eq!(validate_mmap_file(false, 1024), None);
        assert_eq!(validate_mmap_file(true, 0), Some(0));
        assert_eq!(validate_mmap_file(true, 4096), Some(4096));

        assert!(file_ids_equal(1, 42, 1, 42));
        assert!(!file_ids_equal(1, 42, 1, 43));
        assert!(!file_ids_equal(1, 42, 2, 42));
    }

    #[test]
    fn mkdir_isdir_exists_behavior() {
        let root = make_temp_dir("mkdir");
        let sub = root.join("child_dir");
        let file = root.join("regular.txt");
        fs::write(&file, b"hello").unwrap();

        assert!(is_dir(&root));
        assert!(!is_dir(&sub));
        assert!(!is_dir(&file));
        assert!(exists_path(&file, 0));
        assert!(exists_path(&file, FILE_FLAG_READ));
        assert!(!exists_path(&sub, 0));

        // Create new directory -> true, no stderr output.
        let mut err = Vec::new();
        assert!(mkdir_with_err_writer(&sub, &mut err));
        assert!(err.is_empty());
        assert!(is_dir(&sub));

        // Re-creating existing directory -> true, no stderr output.
        assert!(mkdir_with_err_writer(&sub, &mut err));
        assert!(err.is_empty());

        // Path exists as non-directory -> false, diagnostic emitted.
        assert!(!mkdir_with_err_writer(&file, &mut err));
        let msg = String::from_utf8(err).unwrap();
        assert!(msg.contains("already exists but is not a directory"));

        // Missing parent directory -> false, perror-style diagnostic emitted.
        let nested = root.join("no_such_parent").join("leaf");
        let mut err2 = Vec::new();
        assert!(!mkdir_with_err_writer(&nested, &mut err2));
        let msg2 = String::from_utf8(err2).unwrap();
        assert!(msg2.contains("mkdir() failed with error:"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dir_iter_files_suffix_dirs_and_reset() {
        let root = make_temp_dir("iter");
        fs::write(root.join("a.png"), b"1").unwrap();
        fs::write(root.join("b.png"), b"2").unwrap();
        fs::write(root.join("c.txt"), b"3").unwrap();
        fs::create_dir(root.join("sub1")).unwrap();
        fs::create_dir(root.join("sub2")).unwrap();

        // Uninitialized iter returns None.
        let mut iter = DirIter::new();
        assert_eq!(iter.next_entry(false), None);
        assert_eq!(iter.next_entry(true), None);

        // Filter by ".png".
        iter.reset(Some(&root), Some(b".png"));
        let mut pngs = BTreeSet::new();
        while let Some(name) = iter.next_entry(false) {
            pngs.insert(String::from_utf8(name).unwrap());
        }
        assert_eq!(
            pngs,
            BTreeSet::from(["a.png".to_string(), "b.png".to_string()])
        );

        // All files (no suffix).
        iter.reset(Some(&root), None);
        let mut all_files = BTreeSet::new();
        while let Some(name) = iter.next_entry(false) {
            all_files.insert(String::from_utf8(name).unwrap());
        }
        assert_eq!(
            all_files,
            BTreeSet::from([
                "a.png".to_string(),
                "b.png".to_string(),
                "c.txt".to_string()
            ])
        );

        // Directories (includes "." and ".." like POSIX readdir + stat).
        iter.reset(Some(&root), Some(b".ignored"));
        let mut dirs = BTreeSet::new();
        while let Some(name) = iter.next_entry(true) {
            dirs.insert(String::from_utf8(name).unwrap());
        }
        assert_eq!(
            dirs,
            BTreeSet::from([
                ".".to_string(),
                "..".to_string(),
                "sub1".to_string(),
                "sub2".to_string(),
            ])
        );

        // Reset with None clears iterator.
        iter.reset(None, None);
        assert_eq!(iter.next_entry(false), None);

        // Reset with nonexistent path returns None.
        let missing = root.join("does_not_exist");
        iter.reset(Some(&missing), None);
        assert_eq!(iter.next_entry(false), None);
        assert_eq!(iter.next_entry(true), None);

        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn dir_iter_follows_symlinks_and_skips_broken_symlinks() {
        use std::os::unix::fs::symlink;

        let root = make_temp_dir("symlinks");
        let target_file = root.join("real.skp");
        let target_dir = root.join("real_dir");
        fs::write(&target_file, b"data").unwrap();
        fs::create_dir(&target_dir).unwrap();

        let scan_dir = root.join("scan");
        fs::create_dir(&scan_dir).unwrap();
        symlink(&target_file, scan_dir.join("link_file.skp")).unwrap();
        symlink(&target_dir, scan_dir.join("link_dir")).unwrap();
        symlink(root.join("nonexistent_target"), scan_dir.join("broken.skp")).unwrap();

        let mut iter = DirIter::with_path(Some(&scan_dir), Some(b".skp"));
        let mut files = BTreeSet::new();
        while let Some(name) = iter.next_entry(false) {
            files.insert(String::from_utf8(name).unwrap());
        }
        assert_eq!(files, BTreeSet::from(["link_file.skp".to_string()]));

        iter.reset(Some(&scan_dir), None);
        let mut dirs = BTreeSet::new();
        while let Some(name) = iter.next_entry(true) {
            dirs.insert(String::from_utf8(name).unwrap());
        }
        assert_eq!(
            dirs,
            BTreeSet::from([
                ".".to_string(),
                "..".to_string(),
                "link_dir".to_string(),
            ])
        );

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn format_fopen_error_matches_skia_format() {
        let msg = format_fopen_write_error(b"/nope/out.png", FILE_FLAG_WRITE, 2, "No such file");
        assert_eq!(
            msg,
            "sk_fopen: fopen(\"/nope/out.png\", \"wb\") returned nullptr (errno:2): No such file\n"
        );
    }
}
