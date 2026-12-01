#![forbid(unsafe_code)]

//! Algorithmic logic ported from `src/gpu/ganesh/surface/SkSurface_Ganesh.cpp`.

/// Matches `SkSurfaces::BackendHandleAccess`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BackendHandleAccess {
    FlushRead = 0,
    FlushWrite = 1,
    DiscardWrite = 2,
}

/// Returns `true` if `prepare_rt_for_external_access` must call `notifyContentWillChange`.
#[inline]
pub const fn external_access_notifies_content_change(access: BackendHandleAccess) -> bool {
    matches!(
        access,
        BackendHandleAccess::FlushWrite | BackendHandleAccess::DiscardWrite
    )
}

/// Strategy for `SkSurface_Ganesh::onNewImageSnapshot`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SurfaceSnapshotStrategy {
    /// Wrap the surface's proxy directly in a new `SkImage_Ganesh`.
    DirectView = 0,
    /// Create a dual-proxy volatile/stable `SkImage_Ganesh::MakeWithVolatileSrc`.
    VolatileDualProxy = 1,
    /// Copy the proxy (or subset) into a new exact proxy.
    Copy = 2,
}

/// Matches `SkSurface_Ganesh::onNewImageSnapshot` branching logic.
#[inline]
pub const fn plan_surface_snapshot(
    has_subset: bool,
    has_texture_proxy: bool,
    refs_wrapped_objects: bool,
) -> SurfaceSnapshotStrategy {
    if has_subset || !has_texture_proxy || refs_wrapped_objects {
        if !has_subset && has_texture_proxy {
            SurfaceSnapshotStrategy::VolatileDualProxy
        } else {
            SurfaceSnapshotStrategy::Copy
        }
    } else {
        SurfaceSnapshotStrategy::DirectView
    }
}

/// Action for `SkSurface_Ganesh::onCopyOnWrite`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SurfaceCopyOnWriteAction {
    None = 0,
    ReplaceBackingProxy = 1,
    Discard = 2,
}

/// Matches `SkSurface_Ganesh::onCopyOnWrite`.
#[inline]
pub const fn plan_surface_copy_on_write(
    surface_must_cow: bool,
    is_discard_mode: bool,
) -> SurfaceCopyOnWriteAction {
    if surface_must_cow {
        SurfaceCopyOnWriteAction::ReplaceBackingProxy
    } else if is_discard_mode {
        SurfaceCopyOnWriteAction::Discard
    } else {
        SurfaceCopyOnWriteAction::None
    }
}

/// Inputs for `SkSurface_Ganesh::onIsCompatible`.
#[derive(Copy, Clone, Debug)]
pub struct CharacterizationCompatInput {
    pub has_direct_context: bool,
    pub characterization_valid: bool,
    pub vk_secondary_cb_compatible: bool,
    pub surface_color_type_unknown: bool,
    pub char_is_textureable: bool,
    pub target_is_textureable: bool,
    pub char_is_mipmapped: bool,
    pub target_is_mipmapped: bool,
    pub char_uses_gl_fbo0: bool,
    pub target_uses_gl_fbo0: bool,
    pub char_sample_count: i32,
    pub target_sample_count: i32,
    pub context_matches: bool,
    pub char_cache_max_bytes: usize,
    pub target_cache_max_bytes: usize,
    pub origin_matches: bool,
    pub format_matches: bool,
    pub width_matches: bool,
    pub height_matches: bool,
    pub color_type_matches: bool,
    pub color_space_matches: bool,
    pub is_protected_matches: bool,
    pub surface_props_matches: bool,
}

/// Exact port of `SkSurface_Ganesh::onIsCompatible`.
pub const fn is_characterization_compatible(inp: &CharacterizationCompatInput) -> bool {
    if !inp.has_direct_context
        || !inp.characterization_valid
        || inp.vk_secondary_cb_compatible
        || inp.surface_color_type_unknown
    {
        return false;
    }

    if inp.char_is_textureable {
        if !inp.target_is_textureable {
            return false;
        }
        if inp.char_is_mipmapped && !inp.target_is_mipmapped {
            return false;
        }
    }

    if inp.char_uses_gl_fbo0 != inp.target_uses_gl_fbo0 {
        if !inp.char_uses_gl_fbo0 || inp.char_sample_count > 1 {
            return false;
        }
    }

    inp.context_matches
        && inp.char_cache_max_bytes <= inp.target_cache_max_bytes
        && inp.origin_matches
        && inp.format_matches
        && inp.width_matches
        && inp.height_matches
        && inp.color_type_matches
        && inp.char_sample_count == inp.target_sample_count
        && inp.color_space_matches
        && inp.is_protected_matches
        && inp.surface_props_matches
}

/// Validation result matching `SkSurface_Ganesh.cpp` `validate_backend_texture`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BackendTextureValidation {
    Ok = 0,
    InvalidTexture = 1,
    InvalidFormat = 2,
    IncompatibleColorTypeAndFormat = 3,
    NotRenderable = 4,
    NotTexturable = 5,
}

#[inline]
pub const fn validate_backend_texture_for_surface(
    tex_valid: bool,
    format_valid: bool,
    ct_and_format_compatible: bool,
    format_renderable: bool,
    require_texturable: bool,
    format_texturable: bool,
) -> BackendTextureValidation {
    if !tex_valid {
        return BackendTextureValidation::InvalidTexture;
    }
    if !format_valid {
        return BackendTextureValidation::InvalidFormat;
    }
    if !ct_and_format_compatible {
        return BackendTextureValidation::IncompatibleColorTypeAndFormat;
    }
    if !format_renderable {
        return BackendTextureValidation::NotRenderable;
    }
    if require_texturable && !format_texturable {
        return BackendTextureValidation::NotTexturable;
    }
    BackendTextureValidation::Ok
}

/// Matches `SkSurface_Ganesh.cpp` `validate_backend_render_target`.
#[inline]
pub const fn validate_backend_render_target_for_surface(
    ct_and_format_compatible: bool,
    format_renderable: bool,
    stencil_bits: i32,
) -> bool {
    if !ct_and_format_compatible || !format_renderable {
        return false;
    }
    stencil_bits == 0 || stencil_bits == 8 || stencil_bits == 16
}

/// Matches `SkSurfaces::RenderTarget(rContext, characterization, budgeted)` pre-validation.
#[inline]
pub const fn can_create_surface_from_characterization(
    has_context: bool,
    char_valid: bool,
    uses_gl_fbo0: bool,
    vk_secondary_cb_compatible: bool,
) -> bool {
    has_context && char_valid && !uses_gl_fbo0 && !vk_secondary_cb_compatible
}

/// Matches `SkSurfaces::RenderTarget` sample count clamping and mipmap capability normalization.
#[inline]
pub const fn normalize_render_target_params(
    sample_count: i32,
    should_create_with_mips: bool,
    caps_mipmap_support: bool,
) -> (i32, bool) {
    let sc = if sample_count < 1 { 1 } else { sample_count };
    let mipmapped = should_create_with_mips && caps_mipmap_support;
    (sc, mipmapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_snapshot_and_cow_plans() {
        assert_eq!(
            plan_surface_snapshot(false, true, false),
            SurfaceSnapshotStrategy::DirectView
        );
        assert_eq!(
            plan_surface_snapshot(false, true, true),
            SurfaceSnapshotStrategy::VolatileDualProxy
        );
        assert_eq!(
            plan_surface_snapshot(true, true, false),
            SurfaceSnapshotStrategy::Copy
        );
        assert_eq!(
            plan_surface_snapshot(false, false, false),
            SurfaceSnapshotStrategy::Copy
        );

        assert_eq!(
            plan_surface_copy_on_write(true, false),
            SurfaceCopyOnWriteAction::ReplaceBackingProxy
        );
        assert_eq!(
            plan_surface_copy_on_write(false, true),
            SurfaceCopyOnWriteAction::Discard
        );
        assert_eq!(
            plan_surface_copy_on_write(false, false),
            SurfaceCopyOnWriteAction::None
        );
    }

    #[test]
    fn test_characterization_compat() {
        let base = CharacterizationCompatInput {
            has_direct_context: true,
            characterization_valid: true,
            vk_secondary_cb_compatible: false,
            surface_color_type_unknown: false,
            char_is_textureable: true,
            target_is_textureable: true,
            char_is_mipmapped: false,
            target_is_mipmapped: true,
            char_uses_gl_fbo0: false,
            target_uses_gl_fbo0: false,
            char_sample_count: 1,
            target_sample_count: 1,
            context_matches: true,
            char_cache_max_bytes: 1024,
            target_cache_max_bytes: 2048,
            origin_matches: true,
            format_matches: true,
            width_matches: true,
            height_matches: true,
            color_type_matches: true,
            color_space_matches: true,
            is_protected_matches: true,
            surface_props_matches: true,
        };
        assert!(is_characterization_compatible(&base));

        // FBO0 characterization with sampleCount == 1 can replay on non-FBO0 target
        let mut fbo0_ok = base;
        fbo0_ok.char_uses_gl_fbo0 = true;
        fbo0_ok.target_uses_gl_fbo0 = false;
        assert!(is_characterization_compatible(&fbo0_ok));

        // FBO0 characterization with sampleCount > 1 cannot replay on non-FBO0 target
        let mut fbo0_msaa = fbo0_ok;
        fbo0_msaa.char_sample_count = 4;
        fbo0_msaa.target_sample_count = 4;
        assert!(!is_characterization_compatible(&fbo0_msaa));

        // Non-FBO0 characterization cannot replay on FBO0 target
        let mut non_fbo0_on_fbo0 = base;
        non_fbo0_on_fbo0.char_uses_gl_fbo0 = false;
        non_fbo0_on_fbo0.target_uses_gl_fbo0 = true;
        assert!(!is_characterization_compatible(&non_fbo0_on_fbo0));
    }

    #[test]
    fn test_backend_validation() {
        assert_eq!(
            validate_backend_texture_for_surface(true, true, true, true, true, true),
            BackendTextureValidation::Ok
        );
        assert_eq!(
            validate_backend_texture_for_surface(true, true, true, true, true, false),
            BackendTextureValidation::NotTexturable
        );
        assert!(validate_backend_render_target_for_surface(true, true, 0));
        assert!(validate_backend_render_target_for_surface(true, true, 8));
        assert!(validate_backend_render_target_for_surface(true, true, 16));
        assert!(!validate_backend_render_target_for_surface(true, true, 24));
    }
}
