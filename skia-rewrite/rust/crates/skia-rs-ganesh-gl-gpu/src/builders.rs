//! Safe Rust port of Ganesh GL shader & program builders:
//! - `src/gpu/ganesh/gl/builders/GrGLProgramBuilder.cpp`
//! - `src/gpu/ganesh/gl/builders/GrGLShaderStringBuilder.cpp`

/// Four-byte tag matching `SkSetFourByteTag('S', 'K', 'S', 'L')`.
pub const TAG_SKSL: u32 = u32::from_be_bytes(*b"SKSL");
/// Four-byte tag matching `SkSetFourByteTag('G', 'L', 'S', 'L')`.
pub const TAG_GLSL: u32 = u32::from_be_bytes(*b"GLSL");
/// Four-byte tag matching `SkSetFourByteTag('G', 'L', 'P', 'B')`.
pub const TAG_GLPB: u32 = u32::from_be_bytes(*b"GLPB");

/// Matches `SkSL::Program::Interface::RTFlip` bitflags.
pub const RT_FLIP_NONE: u8 = 0b0000_0000;
pub const RT_FLIP_FRAG_COORD: u8 = 0b0000_0001;
pub const RT_FLIP_CLOCKWISE: u8 = 0b0000_0010;
pub const RT_FLIP_DERIVATIVE: u8 = 0b0000_0100;

/// Exact port of `GrGLProgramBuilder::addInputVars`.
pub const fn should_add_rt_flip_uniform(rt_flip_uniform: u8, can_use_frag_coord: bool) -> bool {
    let mut use_rt_flip = rt_flip_uniform;
    if !can_use_frag_coord {
        use_rt_flip &= !RT_FLIP_FRAG_COORD;
    }
    use_rt_flip != RT_FLIP_NONE
}

/// Exact port of `GR_GL_PROGRAM_BINARY_RETRIEVABLE_HINT` condition in `GrGLProgramBuilder::finalize`.
pub const fn should_set_binary_retrievable_hint(
    program_binary_support: bool,
    program_parameter_support: bool,
    has_persistent_cache: bool,
    has_precompiled_program: bool,
) -> bool {
    program_binary_support
        && program_parameter_support
        && has_persistent_cache
        && !has_precompiled_program
}

/// Classification of persistent-cache shader entry tags in `GrGLProgramBuilder::finalize`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum PersistentCacheTagKind {
    Invalid = 0,
    ProgramBinary = 1,
    GlslSource = 2,
    SkslSource = 3,
}

pub const fn classify_persistent_cache_tag(tag: u32) -> PersistentCacheTagKind {
    match tag {
        TAG_GLPB => PersistentCacheTagKind::ProgramBinary,
        TAG_GLSL => PersistentCacheTagKind::GlslSource,
        TAG_SKSL => PersistentCacheTagKind::SkslSource,
        _ => PersistentCacheTagKind::Invalid,
    }
}

/// Validates whether a `GLPB` binary entry from the persistent cache can be passed to
/// `glProgramBinary`.
pub const fn can_load_program_binary(
    program_binary_support: bool,
    reader_valid: bool,
    length: i32,
    format_is_valid: bool,
) -> bool {
    program_binary_support && reader_valid && length > 0 && format_is_valid
}

/// Determines whether `GrGLProgramBuilder::finalize` should store the compiled program into the
/// persistent cache.
pub const fn should_store_in_persistent_cache(
    was_cached: bool,
    has_precompiled_program: bool,
    has_persistent_cache: bool,
) -> bool {
    !was_cached && !has_precompiled_program && has_persistent_cache
}

/// Determines whether `GrGLProgramBuilder::storeShaderInCache` writes a `GLPB` binary entry or a
/// source (`SKSL`/`GLSL`) entry.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CacheStoreKind {
    Skip = 0,
    ProgramBinary = 1,
    SourceGlsl = 2,
    SourceSksl = 3,
}

pub const fn plan_cache_store_kind(
    has_persistent_cache: bool,
    program_binary_support: bool,
    is_sksl: bool,
) -> CacheStoreKind {
    if !has_persistent_cache {
        CacheStoreKind::Skip
    } else if program_binary_support {
        CacheStoreKind::ProgramBinary
    } else if is_sksl {
        CacheStoreKind::SourceSksl
    } else {
        CacheStoreKind::SourceGlsl
    }
}

/// Exact port of `GrGLProgramBuilder::PrecompileProgram` tag filter.
pub const fn precompile_accepts_cache_tag(tag: u32) -> bool {
    tag == TAG_SKSL
}

/// Exact port of `GrGLCheckLinkStatus` shader-concatenation formatting in
/// `GrGLShaderStringBuilder.cpp`.
pub fn format_link_error_shaders(
    is_debug: bool,
    sksl_vs: Option<&str>,
    sksl_fs: Option<&str>,
    glsl_vs: Option<&str>,
    glsl_fs: Option<&str>,
) -> String {
    let mut out = String::new();
    let append_pair = |buf: &mut String, vs: &str, fs: &str| {
        if is_debug {
            buf.push_str("// Vertex SKSL\n");
            buf.push_str(vs);
            buf.push_str("\n// Fragment SKSL\n");
            buf.push_str(fs);
            buf.push('\n');
        } else {
            buf.push_str(vs);
            buf.push('\n');
            buf.push_str(fs);
            buf.push('\n');
        }
    };
    if let (Some(vs), Some(fs)) = (sksl_vs, sksl_fs) {
        append_pair(&mut out, vs, fs);
    }
    if let (Some(vs), Some(fs)) = (glsl_vs, glsl_fs) {
        append_pair(&mut out, vs, fs);
    }
    out
}

/// Fallback message used by `GrGLCheckLinkStatus` when the driver returns an empty info log.
pub const EMPTY_LINK_ERROR_LOG: &str = "link failed but did not provide an info log";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rt_flip_masking() {
        assert!(!should_add_rt_flip_uniform(RT_FLIP_NONE, true));
        assert!(should_add_rt_flip_uniform(RT_FLIP_FRAG_COORD, true));
        assert!(!should_add_rt_flip_uniform(RT_FLIP_FRAG_COORD, false));
        assert!(should_add_rt_flip_uniform(
            RT_FLIP_FRAG_COORD | RT_FLIP_CLOCKWISE,
            false
        ));
    }

    #[test]
    fn test_persistent_cache_tags_and_plans() {
        assert_eq!(
            classify_persistent_cache_tag(TAG_GLPB),
            PersistentCacheTagKind::ProgramBinary
        );
        assert_eq!(
            classify_persistent_cache_tag(TAG_GLSL),
            PersistentCacheTagKind::GlslSource
        );
        assert_eq!(
            classify_persistent_cache_tag(TAG_SKSL),
            PersistentCacheTagKind::SkslSource
        );
        assert_eq!(
            classify_persistent_cache_tag(0x1234_5678),
            PersistentCacheTagKind::Invalid
        );

        assert!(precompile_accepts_cache_tag(TAG_SKSL));
        assert!(!precompile_accepts_cache_tag(TAG_GLSL));
        assert!(!precompile_accepts_cache_tag(TAG_GLPB));

        assert!(should_set_binary_retrievable_hint(true, true, true, false));
        assert!(!should_set_binary_retrievable_hint(true, true, true, true));
        assert!(can_load_program_binary(true, true, 128, true));
        assert!(!can_load_program_binary(true, true, 0, true));

        assert_eq!(
            plan_cache_store_kind(true, true, false),
            CacheStoreKind::ProgramBinary
        );
        assert_eq!(
            plan_cache_store_kind(true, false, true),
            CacheStoreKind::SourceSksl
        );
        assert_eq!(
            plan_cache_store_kind(true, false, false),
            CacheStoreKind::SourceGlsl
        );
        assert_eq!(
            plan_cache_store_kind(false, true, false),
            CacheStoreKind::Skip
        );
    }

    #[test]
    fn test_format_link_error_shaders() {
        let dbg = format_link_error_shaders(true, Some("vs"), Some("fs"), None, None);
        assert_eq!(dbg, "// Vertex SKSL\nvs\n// Fragment SKSL\nfs\n");

        let rel = format_link_error_shaders(false, Some("vs1"), Some("fs1"), Some("vs2"), Some("fs2"));
        assert_eq!(rel, "vs1\nfs1\nvs2\nfs2\n");
    }
}
