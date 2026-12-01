//! Safe Rust port of `src/gpu/ganesh/GrDriverBugWorkarounds.cpp`.

/// Matches `GrDriverBugWorkaroundType` in `include/gpu/ganesh/GrDriverBugWorkarounds.h`
/// and `GrDriverBugWorkaroundsAutogen.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum GrDriverBugWorkaroundType {
    DisableBlendEquationAdvanced = 0,
    DisableDiscardFramebuffer = 1,
    DisallowLargeInstancedDraw = 2,
    EnsurePreviousFramebufferNotDeleted = 3,
    FlushQueriesBeforeDeletingOrUnbindingFbo = 4,
    GlClearBroken = 5,
    MaxMsaaSampleCount4 = 6,
    PackParametersWorkaroundWithPackBuffer = 7,
    UnbindAttachmentsOnBoundRenderFboDelete = 8,
}

pub const NUMBER_OF_WORKAROUND_TYPES: usize = 9;

/// Safe Rust representation of `GrDriverBugWorkarounds`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct GrDriverBugWorkarounds {
    pub disable_blend_equation_advanced: bool,
    pub disable_discard_framebuffer: bool,
    pub disallow_large_instanced_draw: bool,
    pub ensure_previous_framebuffer_not_deleted: bool,
    pub flush_queries_before_deleting_or_unbinding_fbo: bool,
    pub gl_clear_broken: bool,
    pub max_msaa_sample_count_4: bool,
    pub pack_parameters_workaround_with_pack_buffer: bool,
    pub unbind_attachments_on_bound_render_fbo_delete: bool,
}

impl GrDriverBugWorkarounds {
    /// Construct from a slice of workaround IDs (matching `GrDriverBugWorkarounds(const std::vector<int>&)`).
    /// Returns `Err(bad_id)` if an unrecognized ID is encountered.
    pub fn from_ids(ids: &[i32]) -> Result<Self, i32> {
        let mut w = Self::default();
        for &id in ids {
            match id {
                0 => w.disable_blend_equation_advanced = true,
                1 => w.disable_discard_framebuffer = true,
                2 => w.disallow_large_instanced_draw = true,
                3 => w.ensure_previous_framebuffer_not_deleted = true,
                4 => w.flush_queries_before_deleting_or_unbinding_fbo = true,
                5 => w.gl_clear_broken = true,
                6 => w.max_msaa_sample_count_4 = true,
                7 => w.pack_parameters_workaround_with_pack_buffer = true,
                8 => w.unbind_attachments_on_bound_render_fbo_delete = true,
                other => return Err(other),
            }
        }
        Ok(w)
    }

    /// Turn on any workarounds enabled in `overrides` (bitwise OR, never turning any off).
    pub fn apply_overrides(&mut self, overrides: &Self) {
        self.disable_blend_equation_advanced |= overrides.disable_blend_equation_advanced;
        self.disable_discard_framebuffer |= overrides.disable_discard_framebuffer;
        self.disallow_large_instanced_draw |= overrides.disallow_large_instanced_draw;
        self.ensure_previous_framebuffer_not_deleted |=
            overrides.ensure_previous_framebuffer_not_deleted;
        self.flush_queries_before_deleting_or_unbinding_fbo |=
            overrides.flush_queries_before_deleting_or_unbinding_fbo;
        self.gl_clear_broken |= overrides.gl_clear_broken;
        self.max_msaa_sample_count_4 |= overrides.max_msaa_sample_count_4;
        self.pack_parameters_workaround_with_pack_buffer |=
            overrides.pack_parameters_workaround_with_pack_buffer;
        self.unbind_attachments_on_bound_render_fbo_delete |=
            overrides.unbind_attachments_on_bound_render_fbo_delete;
    }

    pub const fn to_mask(&self) -> u32 {
        (if self.disable_blend_equation_advanced { 1 << 0 } else { 0 })
            | (if self.disable_discard_framebuffer { 1 << 1 } else { 0 })
            | (if self.disallow_large_instanced_draw { 1 << 2 } else { 0 })
            | (if self.ensure_previous_framebuffer_not_deleted { 1 << 3 } else { 0 })
            | (if self.flush_queries_before_deleting_or_unbinding_fbo { 1 << 4 } else { 0 })
            | (if self.gl_clear_broken { 1 << 5 } else { 0 })
            | (if self.max_msaa_sample_count_4 { 1 << 6 } else { 0 })
            | (if self.pack_parameters_workaround_with_pack_buffer { 1 << 7 } else { 0 })
            | (if self.unbind_attachments_on_bound_render_fbo_delete { 1 << 8 } else { 0 })
    }

    pub const fn from_mask(mask: u32) -> Self {
        Self {
            disable_blend_equation_advanced: (mask & (1 << 0)) != 0,
            disable_discard_framebuffer: (mask & (1 << 1)) != 0,
            disallow_large_instanced_draw: (mask & (1 << 2)) != 0,
            ensure_previous_framebuffer_not_deleted: (mask & (1 << 3)) != 0,
            flush_queries_before_deleting_or_unbinding_fbo: (mask & (1 << 4)) != 0,
            gl_clear_broken: (mask & (1 << 5)) != 0,
            max_msaa_sample_count_4: (mask & (1 << 6)) != 0,
            pack_parameters_workaround_with_pack_buffer: (mask & (1 << 7)) != 0,
            unbind_attachments_on_bound_render_fbo_delete: (mask & (1 << 8)) != 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_ids_and_overrides() {
        let mut a = GrDriverBugWorkarounds::from_ids(&[0, 5, 8]).unwrap();
        assert!(a.disable_blend_equation_advanced);
        assert!(a.gl_clear_broken);
        assert!(a.unbind_attachments_on_bound_render_fbo_delete);
        assert!(!a.max_msaa_sample_count_4);

        let b = GrDriverBugWorkarounds::from_ids(&[2, 6]).unwrap();
        a.apply_overrides(&b);
        assert!(a.disable_blend_equation_advanced);
        assert!(a.disallow_large_instanced_draw);
        assert!(a.max_msaa_sample_count_4);

        let mask = a.to_mask();
        assert_eq!(GrDriverBugWorkarounds::from_mask(mask), a);
        assert_eq!(GrDriverBugWorkarounds::from_ids(&[99]), Err(99));
    }
}
