//! Safe Rust implementation of `SkSL::Mangler` (`src/sksl/SkSLMangler.cpp`).

use std::fmt::Write as _;

/// Generates unique mangled identifiers avoiding collisions with an existing symbol table.
#[derive(Clone, Debug, Default)]
pub struct Mangler {
    counter: i32,
}

impl Mangler {
    pub const MAX_UNIQUE_NAME_LEN: usize = 256;

    #[inline]
    pub const fn new() -> Self {
        Self { counter: 0 }
    }

    #[inline]
    pub const fn with_counter(counter: i32) -> Self {
        Self { counter }
    }

    #[inline]
    pub const fn counter(&self) -> i32 {
        self.counter
    }

    #[inline]
    pub fn reset(&mut self) {
        self.counter = 0;
    }

    /// Strips `$` and existing mangler prefixes (`_<digits>_<rest>` or single leading `_`)
    /// matching `Mangler::uniqueName` in `src/sksl/SkSLMangler.cpp`.
    pub fn strip_prefix(mut base_name: &str) -> &str {
        if let Some(rest) = base_name.strip_prefix('$') {
            base_name = rest;
        }

        let bytes = base_name.as_bytes();
        if bytes.first() == Some(&b'_') {
            let mut offset = 1;
            while offset < bytes.len() && bytes[offset].is_ascii_digit() {
                offset += 1;
            }
            if offset > 1
                && offset + 1 < bytes.len()
                && bytes[offset] == b'_'
                && bytes[offset + 1] != 0
            {
                base_name = &base_name[offset + 1..];
            } else {
                base_name = &base_name[1..];
            }
        }
        base_name
    }

    /// Mangles `base_name` into a name unique according to `symbol_exists`, truncating to
    /// 256 bytes identically to `SkSL::Mangler::uniqueName`.
    pub fn unique_name<F>(&mut self, base_name: &str, mut symbol_exists: F) -> String
    where
        F: FnMut(&str) -> bool,
    {
        let stripped = Self::strip_prefix(base_name);
        let stripped_bytes = stripped.as_bytes();
        let mut buf = String::with_capacity(Self::MAX_UNIQUE_NAME_LEN);

        loop {
            buf.clear();
            let c = self.counter;
            self.counter = self.counter.wrapping_add(1);

            buf.push('_');
            let _ = write!(&mut buf, "{}_", c);

            let remaining = Self::MAX_UNIQUE_NAME_LEN.saturating_sub(buf.len());
            let copy_len = stripped_bytes.len().min(remaining);
            // Match C++ `memcpy(endPtr, baseName.data(), baseNameCopyLength)` byte truncation.
            // SkSL identifiers are ASCII, so `copy_len` is always on a UTF-8 char boundary for
            // valid SkSL identifiers; guard just in case non-ASCII bytes appear.
            let mut safe_len = copy_len;
            while safe_len > 0 && !stripped.is_char_boundary(safe_len) {
                safe_len -= 1;
            }
            buf.push_str(&stripped[..safe_len]);

            if !symbol_exists(&buf) {
                return buf;
            }
        }
    }
}
