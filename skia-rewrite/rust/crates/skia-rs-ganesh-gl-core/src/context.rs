//! Safe Rust port of `src/gpu/ganesh/gl/GrGLContext.cpp`.

use crate::gl_constants::{GlslGeneration, GrGLRenderer, GrGLStandard, GR_GL_INVALID_VER};
use crate::util::{gl_get_glsl_generation, GrGLDriverInfo};

/// Inputs to `resolve_context_glsl_generation`, mirroring `GrGLContext::Make`.
#[repr(C)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ContextGlslAdjustInput {
    pub driver_info: GrGLDriverInfo,
    pub standard: u32,
    pub disable_driver_correctness_workarounds: bool,
    pub prefer_external_images_over_es3: bool,
    pub is_android: bool,
    pub android_api_version: i32,
    pub has_ext_oes_egl_image_external: bool,
    pub has_ext_oes_egl_image_external_essl3: bool,
}

/// Resolves the final `SkSL::GLSLGeneration` for a `GrGLContext` (including Android
/// Adreno 3xx, Android Emulator, and `fPreferExternalImagesOverES3` workarounds).
/// Returns `None` if version or GLSL version is invalid.
pub fn resolve_context_glsl_generation(input: &ContextGlslAdjustInput) -> Option<GlslGeneration> {
    if input.driver_info.version == GR_GL_INVALID_VER {
        return None;
    }

    let mut generation = gl_get_glsl_generation(&input.driver_info)?;

    if input.is_android {
        if !input.disable_driver_correctness_workarounds
            && input.driver_info.renderer == GrGLRenderer::Adreno3xx
            && input.android_api_version < 26
        {
            generation = GlslGeneration::G100ES;
        }

        if !input.disable_driver_correctness_workarounds
            && input.driver_info.renderer == GrGLRenderer::AndroidEmulator
        {
            generation = GlslGeneration::G100ES;
        }
    }

    let standard = GrGLStandard::from_u32(input.standard);
    if standard.is_gles()
        && input.prefer_external_images_over_es3
        && !input.disable_driver_correctness_workarounds
        && input.has_ext_oes_egl_image_external
        && generation >= GlslGeneration::G330
        && !input.has_ext_oes_egl_image_external_essl3
    {
        generation = GlslGeneration::G100ES;
    }

    Some(generation)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gl_constants::{gl_ver, glsl_ver};

    fn make_base_es3_input() -> ContextGlslAdjustInput {
        let mut info = GrGLDriverInfo::default();
        info.standard = GrGLStandard::Gles;
        info.version = gl_ver(3, 0);
        info.glsl_version = glsl_ver(3, 0);
        ContextGlslAdjustInput {
            driver_info: info,
            standard: GrGLStandard::Gles as u32,
            disable_driver_correctness_workarounds: false,
            prefer_external_images_over_es3: false,
            is_android: false,
            android_api_version: -1,
            has_ext_oes_egl_image_external: false,
            has_ext_oes_egl_image_external_essl3: false,
        }
    }

    #[test]
    fn test_adreno3xx_android_downgrade() {
        let mut inp = make_base_es3_input();
        inp.driver_info.renderer = GrGLRenderer::Adreno3xx;
        inp.is_android = true;
        inp.android_api_version = 25;
        assert_eq!(resolve_context_glsl_generation(&inp), Some(GlslGeneration::G100ES));

        inp.android_api_version = 26;
        assert_eq!(resolve_context_glsl_generation(&inp), Some(GlslGeneration::G300ES));

        inp.android_api_version = 24;
        inp.disable_driver_correctness_workarounds = true;
        assert_eq!(resolve_context_glsl_generation(&inp), Some(GlslGeneration::G300ES));
    }

    #[test]
    fn test_android_emulator_downgrade() {
        let mut inp = make_base_es3_input();
        inp.driver_info.renderer = GrGLRenderer::AndroidEmulator;
        inp.is_android = true;
        assert_eq!(resolve_context_glsl_generation(&inp), Some(GlslGeneration::G100ES));
    }

    #[test]
    fn test_prefer_external_images_over_es3() {
        let mut inp = make_base_es3_input();
        inp.prefer_external_images_over_es3 = true;
        inp.has_ext_oes_egl_image_external = true;
        inp.has_ext_oes_egl_image_external_essl3 = false;
        assert_eq!(resolve_context_glsl_generation(&inp), Some(GlslGeneration::G100ES));

        inp.has_ext_oes_egl_image_external_essl3 = true;
        assert_eq!(resolve_context_glsl_generation(&inp), Some(GlslGeneration::G300ES));
    }
}
