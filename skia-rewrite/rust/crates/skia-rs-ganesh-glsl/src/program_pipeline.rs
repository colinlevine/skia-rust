//! Safe Rust port of:
//! - `src/gpu/ganesh/GrProgramDesc.cpp`
//! - `src/gpu/ganesh/GrProgramInfo.cpp`
//! - `src/gpu/ganesh/GrPipeline.cpp`

use skia_rs_gpu_shared::swizzle::Swizzle;

use crate::types::{SampleUsageKind, TextureType};

pub const CLASS_ID_BITS: u32 = 8;
pub const SAMPLER_OR_IMAGE_TYPE_KEY_BITS: u32 = 4;
pub const COORD_TRANSFORM_KEY_BITS: u32 = 4;

/// Pipeline flag bits matching `GrPipeline::InputFlags` and `GrPipeline::Flags`.
pub mod pipeline_flags {
    pub const NONE: u8 = 0;
    pub const CONSERVATIVE_RASTER: u8 = 1 << 1;
    pub const WIREFRAME: u8 = 1 << 2;
    pub const SNAP_VERTICES_TO_PIXEL_CENTERS: u8 = 1 << 3;
    pub const HAS_STENCIL_CLIP: u8 = SNAP_VERTICES_TO_PIXEL_CENTERS << 1;
    pub const SCISSOR_TEST_ENABLED: u8 = SNAP_VERTICES_TO_PIXEL_CENTERS << 2;
}

/// Exact port of `texture_type_key(GrTextureType)` in `GrProgramDesc.cpp`.
#[inline]
pub fn texture_type_key(tex_type: TextureType) -> u16 {
    let val: u16 = match tex_type {
        TextureType::K2D => 0,
        TextureType::KExternal => 1,
        TextureType::KRectangle => 2,
        TextureType::KNone => panic!("Unexpected texture type kNone"),
    };
    debug_assert_eq!(val & ((1u16 << SAMPLER_OR_IMAGE_TYPE_KEY_BITS) - 1), val);
    val
}

/// Exact port of `sampler_key(GrTextureType, swizzle)` in `GrProgramDesc.cpp`.
#[inline]
pub fn sampler_key(tex_type: TextureType, swizzle: Swizzle) -> u32 {
    let sampler_type_key = texture_type_key(tex_type) as u32;
    let swizzle_key = swizzle.as_key() as u32;
    sampler_type_key | (swizzle_key << SAMPLER_OR_IMAGE_TYPE_KEY_BITS)
}

/// Exact port of `GrGeometryProcessor::ComputeCoordTransformsKey(const GrFragmentProcessor&)`.
#[inline]
pub const fn compute_coord_transforms_key(
    sample_kind: SampleUsageKind,
    has_perspective: bool,
) -> u32 {
    let mut key = (sample_kind as u32) << 1;
    if has_perspective {
        key |= 0b1;
    }
    key
}

/// Exact port of `GrPipeline` constructor flag combination.
#[inline]
pub const fn pipeline_init_flags(
    input_flags: u8,
    has_stencil_clip: bool,
    scissor_enabled: bool,
) -> u8 {
    let mut flags = input_flags;
    if has_stencil_clip {
        flags |= pipeline_flags::HAS_STENCIL_CLIP;
    }
    if scissor_enabled {
        flags |= pipeline_flags::SCISSOR_TEST_ENABLED;
    }
    flags
}

/// Exact port of `GrPipeline::genKey` flag masking (`kSnapVerticesToPixelCenters` is shader-only).
#[inline]
pub const fn pipeline_key_flags(flags: u8) -> u32 {
    (flags as u32) & !(pipeline_flags::SNAP_VERTICES_TO_PIXEL_CENTERS as u32)
}

/// Exact port of `GrPipeline::setDstTextureUniforms` scale & offset calculation.
#[inline]
pub fn pipeline_dst_texture_uniforms(
    tex_type: TextureType,
    width: i32,
    height: i32,
    offset_x: i32,
    offset_y: i32,
) -> [f32; 4] {
    let mut scale_x = 1.0f32;
    let mut scale_y = 1.0f32;
    if tex_type == TextureType::KRectangle {
        scale_x = height as f32;
    } else {
        scale_x /= width as f32;
        scale_y /= height as f32;
    }
    [offset_x as f32, offset_y as f32, scale_x, scale_y]
}

/// Exact port of `GrProgramInfo` constructor `fTargetHasVkResolveAttachmentWithInput`.
#[inline]
pub const fn program_info_has_vk_resolve_attachment_with_input(
    supports_vk_input_attachment: bool,
    target_num_samples: i32,
    is_texture_proxy: bool,
) -> bool {
    supports_vk_input_attachment
        && ((target_num_samples > 1 && is_texture_proxy) || target_num_samples == 1)
}

/// Exact port of `GrProgramInfo` constructor `fNumSamples` derivation.
#[inline]
pub const fn program_info_num_samples(
    target_num_samples: i32,
    uses_msaa_surface: bool,
    internal_multisample_count: i32,
) -> i32 {
    if target_num_samples == 1 && uses_msaa_surface {
        internal_multisample_count
    } else {
        target_num_samples
    }
}

/// Exact port of `GrProgramDesc::gen_xp_key` conditional stencil bit predicate.
#[inline]
pub const fn xp_key_needs_stencil_write_bit(
    will_read_dst_color: bool,
    uses_dst_texture: bool,
    uses_dst_input_attachment: bool,
) -> bool {
    will_read_dst_color && (uses_dst_texture || uses_dst_input_attachment)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampler_and_coord_keys() {
        assert_eq!(texture_type_key(TextureType::K2D), 0);
        assert_eq!(texture_type_key(TextureType::KExternal), 1);
        assert_eq!(texture_type_key(TextureType::KRectangle), 2);

        let sk = sampler_key(TextureType::KRectangle, Swizzle::RGBA());
        assert_eq!(sk, 2 | ((0x3210u32) << 4));

        assert_eq!(
            compute_coord_transforms_key(SampleUsageKind::UniformMatrix, true),
            (2 << 1) | 1
        );
        assert_eq!(
            compute_coord_transforms_key(SampleUsageKind::PassThrough, false),
            1 << 1
        );
    }

    #[test]
    fn pipeline_flags_and_dst_uniforms() {
        let f = pipeline_init_flags(
            pipeline_flags::WIREFRAME | pipeline_flags::SNAP_VERTICES_TO_PIXEL_CENTERS,
            true,
            true,
        );
        assert_eq!(
            f,
            pipeline_flags::WIREFRAME
                | pipeline_flags::SNAP_VERTICES_TO_PIXEL_CENTERS
                | pipeline_flags::HAS_STENCIL_CLIP
                | pipeline_flags::SCISSOR_TEST_ENABLED
        );
        assert_eq!(
            pipeline_key_flags(f),
            (pipeline_flags::WIREFRAME
                | pipeline_flags::HAS_STENCIL_CLIP
                | pipeline_flags::SCISSOR_TEST_ENABLED) as u32
        );

        let u2d = pipeline_dst_texture_uniforms(TextureType::K2D, 100, 200, 10, 20);
        assert_eq!(u2d, [10.0, 20.0, 0.01, 0.005]);

        let urect = pipeline_dst_texture_uniforms(TextureType::KRectangle, 100, 200, 5, 7);
        assert_eq!(urect, [5.0, 7.0, 200.0, 1.0]);
    }

    #[test]
    fn program_info_helpers() {
        assert_eq!(program_info_num_samples(1, true, 4), 4);
        assert_eq!(program_info_num_samples(1, false, 4), 1);
        assert_eq!(program_info_num_samples(4, true, 8), 4);

        assert!(program_info_has_vk_resolve_attachment_with_input(true, 1, false));
        assert!(program_info_has_vk_resolve_attachment_with_input(true, 4, true));
        assert!(!program_info_has_vk_resolve_attachment_with_input(true, 4, false));
        assert!(!program_info_has_vk_resolve_attachment_with_input(false, 1, true));
    }
}
