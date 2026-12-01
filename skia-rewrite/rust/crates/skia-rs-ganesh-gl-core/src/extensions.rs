//! Safe Rust port of `src/gpu/ganesh/gl/GrGLExtensions.cpp`.

use crate::gl_constants::{gl_ver, GrGLStandard, GrGLVersion};

/// Splits a space-separated extension string identically to `eat_space_sep_strings`.
pub fn parse_space_sep_strings<'a>(input: &'a str, out: &mut Vec<String>) {
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let start = i;
        while i < bytes.len() && bytes[i] != b' ' {
            i += 1;
        }
        out.push(input[start..i].to_owned());
    }
}

/// Returns whether indexed extension queries (`glGetStringi`) should be used for
/// the given GL standard and parsed version, matching `GrGLExtensions::init`.
#[inline]
pub const fn should_use_indexed_extensions(standard: GrGLStandard, version: GrGLVersion) -> bool {
    match standard {
        GrGLStandard::Gl | GrGLStandard::Gles => version >= gl_ver(3, 0),
        GrGLStandard::WebGl => version >= gl_ver(2, 0),
        GrGLStandard::None => false,
    }
}

/// Safe Rust representation of `GrGLExtensions`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GlExtensions {
    initialized: bool,
    strings: Vec<String>,
}

impl GlExtensions {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_sorted_strings(initialized: bool, mut strings: Vec<String>) -> Self {
        strings.sort();
        Self {
            initialized,
            strings,
        }
    }

    /// Initializes extensions from an optional non-indexed GL extension string,
    /// an optional indexed list of GL extensions, and an optional EGL extension string.
    pub fn init_from_parts(
        &mut self,
        indexed_gl_exts: Option<&[&str]>,
        space_sep_gl_exts: Option<&str>,
        space_sep_egl_exts: Option<&str>,
    ) {
        self.initialized = false;
        self.strings.clear();

        if let Some(indexed) = indexed_gl_exts {
            self.strings.reserve(indexed.len());
            for ext in indexed {
                self.strings.push((*ext).to_owned());
            }
        } else if let Some(gl_str) = space_sep_gl_exts {
            parse_space_sep_strings(gl_str, &mut self.strings);
        }

        if let Some(egl_str) = space_sep_egl_exts {
            parse_space_sep_strings(egl_str, &mut self.strings);
        }

        if !self.strings.is_empty() {
            self.strings.sort();
        }
        self.initialized = true;
    }

    #[inline]
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    #[inline]
    pub fn strings(&self) -> &[String] {
        &self.strings
    }

    #[inline]
    pub fn reset(&mut self) {
        self.strings.clear();
    }

    /// Binary search matching `GrGLExtensions::has`.
    pub fn has(&self, ext: &str) -> bool {
        self.strings.binary_search_by(|s| s.as_str().cmp(ext)).is_ok()
    }

    /// Removes `ext` if present, matching `GrGLExtensions::remove`.
    pub fn remove(&mut self, ext: &str) -> bool {
        match self.strings.binary_search_by(|s| s.as_str().cmp(ext)) {
            Ok(idx) => {
                self.strings.remove(idx);
                true
            }
            Err(_) => false,
        }
    }

    /// Adds `ext` in sorted order if not already present, matching `GrGLExtensions::add`.
    pub fn add(&mut self, ext: &str) {
        if let Err(idx) = self.strings.binary_search_by(|s| s.as_str().cmp(ext)) {
            self.strings.insert(idx, ext.to_owned());
        }
    }
}

/// Helper to search a sorted slice of `&str` (used by FFI over C++ `TArray<SkString>`).
#[inline]
pub fn find_extension_sorted(sorted: &[&str], ext: &str) -> Option<usize> {
    sorted.binary_search(&ext).ok()
}

/// Helper returning sorted insertion index if absent, or `None` if already present.
#[inline]
pub fn find_extension_insert_pos(sorted: &[&str], ext: &str) -> Option<usize> {
    match sorted.binary_search(&ext) {
        Ok(_) => None,
        Err(pos) => Some(pos),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_space_sep_strings() {
        let mut out = Vec::new();
        parse_space_sep_strings("  GL_EXT_a   GL_ARB_b GL_OES_c  ", &mut out);
        assert_eq!(out, vec!["GL_EXT_a", "GL_ARB_b", "GL_OES_c"]);

        let mut empty = Vec::new();
        parse_space_sep_strings("   ", &mut empty);
        assert!(empty.is_empty());
    }

    #[test]
    fn test_should_use_indexed() {
        assert!(!should_use_indexed_extensions(GrGLStandard::Gl, gl_ver(2, 1)));
        assert!(should_use_indexed_extensions(GrGLStandard::Gl, gl_ver(3, 0)));
        assert!(!should_use_indexed_extensions(GrGLStandard::Gles, gl_ver(2, 0)));
        assert!(should_use_indexed_extensions(GrGLStandard::Gles, gl_ver(3, 0)));
        assert!(!should_use_indexed_extensions(GrGLStandard::WebGl, gl_ver(1, 0)));
        assert!(should_use_indexed_extensions(GrGLStandard::WebGl, gl_ver(2, 0)));
        assert!(!should_use_indexed_extensions(GrGLStandard::None, gl_ver(4, 6)));
    }

    #[test]
    fn test_extensions_crud() {
        let mut exts = GlExtensions::new();
        assert!(!exts.is_initialized());
        exts.init_from_parts(
            None,
            Some("GL_Z_ext GL_A_ext GL_M_ext"),
            Some("EGL_KHR_image"),
        );
        assert!(exts.is_initialized());
        assert!(exts.has("GL_A_ext"));
        assert!(exts.has("EGL_KHR_image"));
        assert!(!exts.has("GL_B_ext"));

        exts.add("GL_B_ext");
        exts.add("GL_B_ext"); // no duplicate
        assert_eq!(exts.strings().len(), 5);
        assert!(exts.has("GL_B_ext"));

        assert!(exts.remove("GL_M_ext"));
        assert!(!exts.remove("GL_M_ext"));
        assert!(!exts.has("GL_M_ext"));
    }
}
