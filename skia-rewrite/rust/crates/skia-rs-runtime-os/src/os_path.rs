//! Pure-Rust port of `src/utils/SkOSPath.cpp`.
//!
//! Operates directly on raw OS path byte slices so behavior matches Skia's
//! `SkString` / `strrchr` implementation bit-for-bit, including non-UTF-8 paths
//! and empty / `NULL` inputs.

/// Default path separator for the current target platform.
#[cfg(windows)]
pub const DEFAULT_SEPARATOR: u8 = b'\\';

/// Default path separator for the current target platform.
#[cfg(not(windows))]
pub const DEFAULT_SEPARATOR: u8 = b'/';

/// Joins `root_path` and `relative_path` with `separator`, matching
/// `SkOSPath::Join(const char* rootPath, const char* relativePath)`.
///
/// - `None` is treated identically to an empty slice `b""`.
/// - If `root` is non-empty and does not already end with `separator`,
///   `separator` is appended before `relative`.
pub fn join(root_path: Option<&[u8]>, relative_path: Option<&[u8]>, separator: u8) -> Vec<u8> {
    let root = root_path.unwrap_or(&[]);
    let rel = relative_path.unwrap_or(&[]);

    let needs_sep = !root.is_empty() && *root.last().unwrap_or(&0) != separator;
    let mut out = Vec::with_capacity(root.len() + usize::from(needs_sep) + rel.len());
    out.extend_from_slice(root);
    if needs_sep {
        out.push(separator);
    }
    out.extend_from_slice(rel);
    out
}

/// Returns everything after the final `separator` in `full_path`, or all of
/// `full_path` if `separator` does not appear, matching
/// `SkOSPath::Basename(const char* fullPath)`.
///
/// Returns an empty slice when `full_path` is `None` or ends with `separator`.
pub fn basename<'a>(full_path: Option<&'a [u8]>, separator: u8) -> &'a [u8] {
    let Some(bytes) = full_path else {
        return &[];
    };
    match bytes.iter().rposition(|&b| b == separator) {
        Some(idx) => &bytes[idx + 1..],
        None => bytes,
    }
}

/// Returns the directory portion preceding the final `separator`, matching
/// `SkOSPath::Dirname(const char* fullPath)`.
///
/// - Returns empty slice if `full_path` is `None` or contains no `separator`.
/// - If the final `separator` is at index 0 (e.g. `"/file"` or `"/"`),
///   returns `&bytes[..1]` (i.e. `"/"`).
/// - Otherwise returns `&bytes[..idx]`.
pub fn dirname<'a>(full_path: Option<&'a [u8]>, separator: u8) -> &'a [u8] {
    let Some(bytes) = full_path else {
        return &[];
    };
    let Some(idx) = bytes.iter().rposition(|&b| b == separator) else {
        return &[];
    };
    if idx == 0 {
        &bytes[..1]
    } else {
        &bytes[..idx]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_dir_with_file(dir: &[u8], filename: &[u8], sep: u8) {
        assert!(!filename.contains(&sep));
        let full = join(Some(dir), Some(filename), sep);
        let expected_len = dir.len()
            + filename.len()
            + usize::from(!dir.is_empty() && dir.last() != Some(&sep));
        assert_eq!(full.len(), expected_len);

        let base = basename(Some(&full), sep);
        let dname = dirname(Some(&full), sep);
        assert_eq!(base, filename);

        let mut stripped = dir.to_vec();
        while stripped.len() > 2 && stripped.last() == Some(&sep) {
            stripped.pop();
        }
        // Note: matches Skia's OSPathTest.cpp where `dir = "dir/"` strips to `"dir"`
        // wait: in OSPathTest.cpp `strippedDir.size() > 2` holds for "dir/" (len 4 -> 3)
        // and does not strip "/" (len 1).
        assert_eq!(dname, stripped.as_slice());
        assert!(!base.contains(&sep));
        assert_eq!(basename(Some(filename), sep), filename);
    }

    #[test]
    fn mirrors_skia_ospath_test() {
        let sep = b'/';
        assert_dir_with_file(b"dir", b"file", sep);
        assert_dir_with_file(b"dir/", b"file", sep);
        assert_dir_with_file(b"dir/", b"", sep);
        assert_dir_with_file(b"", b"file", sep);
        assert_dir_with_file(b"dir/subDir", b"file", sep);
        assert_dir_with_file(b"/", b"file", sep);
        assert_dir_with_file(b"/", b"", sep);

        assert_eq!(basename(Some(b"dir/subDir/"), sep), b"");
        assert_eq!(basename(None, sep), b"");
        assert_eq!(dirname(None, sep), b"");
        assert_eq!(join(None, None, sep), b"");
    }

    #[test]
    fn null_and_empty_combinations() {
        assert_eq!(join(None, Some(b"abc"), b'/'), b"abc");
        assert_eq!(join(Some(b"abc"), None, b'/'), b"abc/");
        assert_eq!(join(Some(b"abc/"), None, b'/'), b"abc/");
        assert_eq!(join(Some(b""), Some(b""), b'/'), b"");
        assert_eq!(dirname(Some(b"plain"), b'/'), b"");
        assert_eq!(dirname(Some(b""), b'/'), b"");
        assert_eq!(dirname(Some(b"/a"), b'/'), b"/");
        assert_eq!(dirname(Some(b"/"), b'/'), b"/");
        assert_eq!(dirname(Some(b"/a/b/"), b'/'), b"/a/b");
        assert_eq!(dirname(Some(b"a/file"), b'/'), b"a");
        assert_eq!(dirname(Some(b"a/"), b'/'), b"a");
        assert_eq!(basename(Some(b"a/file"), b'/'), b"file");
        assert_eq!(basename(Some(b"a/"), b'/'), b"");
    }

    #[test]
    fn windows_separator_and_non_utf8_bytes() {
        assert_eq!(join(Some(b"C:\\foo"), Some(b"bar.txt"), b'\\'), b"C:\\foo\\bar.txt");
        assert_eq!(join(Some(b"C:\\foo\\"), Some(b"bar.txt"), b'\\'), b"C:\\foo\\bar.txt");
        assert_eq!(basename(Some(b"C:\\foo\\bar.txt"), b'\\'), b"bar.txt");
        assert_eq!(dirname(Some(b"C:\\foo\\bar.txt"), b'\\'), b"C:\\foo");

        let non_utf8 = b"/dir/\xff\xfe/file\x80.bin";
        assert_eq!(basename(Some(non_utf8), b'/'), b"file\x80.bin");
        assert_eq!(dirname(Some(non_utf8), b'/'), b"/dir/\xff\xfe");
    }
}
