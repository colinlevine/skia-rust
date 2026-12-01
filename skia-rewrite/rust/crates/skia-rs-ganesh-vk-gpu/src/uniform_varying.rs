//! Safe Rust port of `GrVkUniformHandler.cpp`, `GrVkVaryingHandler.cpp`, and
//! `GrVkPipelineStateDataManager.cpp`.
//!
//! Implements Vulkan std140/std430 uniform offset & size assignment, push-constant eligibility,
//! sampler & input-attachment layout qualifiers, varying location packing, and push-constant vs
//! UBO uniform data upload planning and std430 packing.

use crate::vk_constants::*;

/// Minimum padding reserved in push constants for the synthetic `sk_RTFlip` `float2` uniform.
pub const RT_FLIP_PUSH_CONSTANT_PAD: u32 = 8;

/// Maximum vertex-output / fragment-input varying locations required by Vulkan 1.0.
pub const MAX_VULKAN_VARYING_LOCATIONS: u32 = 64;

/// Returns the `(alignment - 1)` mask for `type_code` in std430 layout.
/// Matches `sksltype_to_alignment_mask()` in `GrVkUniformHandler.cpp` (Vulkan spec 14.5.4).
#[inline]
pub const fn sksl_type_to_alignment_mask(type_code: u8) -> Option<u32> {
    let Some(ty) = SkSLTypeCode::from_u8(type_code) else {
        return None;
    };
    match ty {
        SkSLTypeCode::Short | SkSLTypeCode::UShort => Some(0x1),
        SkSLTypeCode::Short2 | SkSLTypeCode::UShort2 => Some(0x3),
        SkSLTypeCode::Short3
        | SkSLTypeCode::Short4
        | SkSLTypeCode::UShort3
        | SkSLTypeCode::UShort4 => Some(0x7),
        SkSLTypeCode::Int | SkSLTypeCode::UInt => Some(0x3),
        SkSLTypeCode::Int2 | SkSLTypeCode::UInt2 => Some(0x7),
        SkSLTypeCode::Int3 | SkSLTypeCode::UInt3 | SkSLTypeCode::Int4 | SkSLTypeCode::UInt4 => {
            Some(0xF)
        }
        SkSLTypeCode::Half | SkSLTypeCode::Float => Some(0x3),
        SkSLTypeCode::Half2 | SkSLTypeCode::Float2 => Some(0x7),
        SkSLTypeCode::Half3
        | SkSLTypeCode::Float3
        | SkSLTypeCode::Half4
        | SkSLTypeCode::Float4 => Some(0xF),
        SkSLTypeCode::Half2x2 | SkSLTypeCode::Float2x2 => Some(0x7),
        SkSLTypeCode::Half3x3
        | SkSLTypeCode::Float3x3
        | SkSLTypeCode::Half4x4
        | SkSLTypeCode::Float4x4 => Some(0xF),
        _ => None,
    }
}

/// Returns the byte size of `type_code` in Vulkan buffers for the given `layout`
/// (`VK_LAYOUT_STD140` or `VK_LAYOUT_STD430`).
/// Matches `sksltype_to_vk_size()` in `GrVkUniformHandler.cpp`.
#[inline]
pub const fn sksl_type_to_vk_size(type_code: u8, layout: u32) -> Option<u32> {
    let Some(ty) = SkSLTypeCode::from_u8(type_code) else {
        return None;
    };
    match ty {
        SkSLTypeCode::Short | SkSLTypeCode::UShort => Some(2),
        SkSLTypeCode::Short2 | SkSLTypeCode::UShort2 => Some(4),
        SkSLTypeCode::Short3 | SkSLTypeCode::UShort3 => Some(6),
        SkSLTypeCode::Short4 | SkSLTypeCode::UShort4 => Some(8),
        SkSLTypeCode::Half | SkSLTypeCode::Float => Some(4),
        SkSLTypeCode::Half2 | SkSLTypeCode::Float2 => Some(8),
        SkSLTypeCode::Half3 | SkSLTypeCode::Float3 => Some(12),
        SkSLTypeCode::Half4 | SkSLTypeCode::Float4 => Some(16),
        SkSLTypeCode::Int | SkSLTypeCode::UInt => Some(4),
        SkSLTypeCode::Int2 | SkSLTypeCode::UInt2 => Some(8),
        SkSLTypeCode::Int3 | SkSLTypeCode::UInt3 => Some(12),
        SkSLTypeCode::Int4 | SkSLTypeCode::UInt4 => Some(16),
        SkSLTypeCode::Half2x2 | SkSLTypeCode::Float2x2 => {
            if layout == VK_LAYOUT_STD430 {
                Some(16)
            } else {
                Some(32)
            }
        }
        SkSLTypeCode::Half3x3 | SkSLTypeCode::Float3x3 => Some(48),
        SkSLTypeCode::Half4x4 | SkSLTypeCode::Float4x4 => Some(64),
        _ => None,
    }
}

/// Output of `compute_aligned_offset()`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlignedOffsetResult {
    pub valid: bool,
    pub uniform_offset: u32,
    pub next_offset: u32,
}

/// Calculates the aligned offset for a uniform and advances `current_offset`.
/// Exact port of `get_aligned_offset()` in `GrVkUniformHandler.cpp`.
#[inline]
pub const fn compute_aligned_offset(
    current_offset: u32,
    type_code: u8,
    array_count: i32,
    layout: u32,
) -> AlignedOffsetResult {
    let Some(mut alignment_mask) = sksl_type_to_alignment_mask(type_code) else {
        return AlignedOffsetResult {
            valid: false,
            uniform_offset: 0,
            next_offset: current_offset,
        };
    };
    let Some(vk_size) = sksl_type_to_vk_size(type_code, layout) else {
        return AlignedOffsetResult {
            valid: false,
            uniform_offset: 0,
            next_offset: current_offset,
        };
    };

    let is_mat2 =
        type_code == (SkSLTypeCode::Float2x2 as u8) || type_code == (SkSLTypeCode::Half2x2 as u8);
    if layout == VK_LAYOUT_STD140 && (array_count != 0 || is_mat2) {
        alignment_mask = 0xF;
    }

    let mut offset_diff = current_offset & alignment_mask;
    if offset_diff != 0 {
        offset_diff = alignment_mask - offset_diff + 1;
    }
    let uniform_offset = current_offset + offset_diff;
    let next_offset = if array_count != 0 {
        let element_size = if vk_size > 16 { vk_size } else { 16 };
        uniform_offset + element_size * (array_count as u32)
    } else {
        uniform_offset + vk_size
    };

    AlignedOffsetResult {
        valid: true,
        uniform_offset,
        next_offset,
    }
}

/// Computes the offset for the synthetic `sk_RTFlip` (`float2`) uniform.
/// Matches `GrVkUniformHandler::getRTFlipOffset()`.
#[inline]
pub const fn compute_rt_flip_offset(
    std140_current_offset: u32,
    std430_current_offset: u32,
    use_push_constants: bool,
) -> u32 {
    let (layout, cur) = if use_push_constants {
        (VK_LAYOUT_STD430, std430_current_offset)
    } else {
        (VK_LAYOUT_STD140, std140_current_offset)
    };
    compute_aligned_offset(cur, SkSLTypeCode::Float2 as u8, 0, layout).uniform_offset
}

/// Decides whether uniforms fit in push constants.
/// Matches `GrVkUniformHandler::determineIfUsePushConstants()`.
#[inline]
pub const fn should_use_push_constants(
    std430_current_offset: u32,
    max_push_constants_size: u32,
) -> bool {
    std430_current_offset > 0
        && std430_current_offset.saturating_add(RT_FLIP_PUSH_CONSTANT_PAD)
            <= max_push_constants_size
}

/// Determines the prefix character (`b'u'` or `0`) for uniform name mangling.
/// Matches `GrVkUniformHandler::internalAddUniformArray()` (with `GR_NO_MANGLE_PREFIX = "sk_"`).
#[inline]
pub fn uniform_name_prefix(raw_name: &[u8]) -> u8 {
    if raw_name.first() == Some(&b'u') || raw_name.starts_with(b"sk_") {
        0
    } else {
        b'u'
    }
}

/// Formats the Vulkan layout qualifier for a combined image sampler.
pub fn format_sampler_layout_qualifier(binding_index: u32) -> String {
    format!("vulkan, set={}, binding={}", VK_SAMPLER_DESC_SET, binding_index)
}

/// Formats the Vulkan layout qualifier for the destination input attachment sampler.
pub fn format_input_sampler_layout_qualifier() -> String {
    format!(
        "vulkan, input_attachment_index={}, set={}, binding={}",
        VK_DST_INPUT_ATTACHMENT_INDEX, VK_INPUT_DESC_SET, VK_INPUT_BINDING
    )
}

/// Formats the uniform block declaration prefix (push constants vs UBO descriptor set).
pub fn format_uniform_block_header(use_push_constants: bool) -> String {
    if use_push_constants {
        "layout (vulkan, push_constant) ".to_string()
    } else {
        format!(
            "layout (vulkan, set={}, binding={}) ",
            VK_UNIFORM_BUFFER_DESC_SET, VK_UNIFORM_BINDING
        )
    }
}

/// Returns the number of Vulkan shader locations consumed by a varying of `type_code`.
/// Matches `sksltype_to_location_size()` in `GrVkVaryingHandler.cpp`.
#[inline]
pub const fn sksl_type_to_location_size(type_code: u8) -> Option<i32> {
    let Some(ty) = SkSLTypeCode::from_u8(type_code) else {
        return None;
    };
    let size = match ty {
        SkSLTypeCode::Void
        | SkSLTypeCode::Texture2DSampler
        | SkSLTypeCode::Sampler
        | SkSLTypeCode::Texture2D
        | SkSLTypeCode::Input
        | SkSLTypeCode::TextureExternalSampler
        | SkSLTypeCode::Texture2DRectSampler => 0,
        SkSLTypeCode::Float
        | SkSLTypeCode::Half
        | SkSLTypeCode::Float2
        | SkSLTypeCode::Half2
        | SkSLTypeCode::Float3
        | SkSLTypeCode::Half3
        | SkSLTypeCode::Float4
        | SkSLTypeCode::Half4
        | SkSLTypeCode::Int
        | SkSLTypeCode::Short
        | SkSLTypeCode::UInt
        | SkSLTypeCode::UShort
        | SkSLTypeCode::Int2
        | SkSLTypeCode::UInt2
        | SkSLTypeCode::Short2
        | SkSLTypeCode::UShort2
        | SkSLTypeCode::Int3
        | SkSLTypeCode::UInt3
        | SkSLTypeCode::Short3
        | SkSLTypeCode::UShort3
        | SkSLTypeCode::Int4
        | SkSLTypeCode::UInt4
        | SkSLTypeCode::Short4
        | SkSLTypeCode::UShort4
        | SkSLTypeCode::Bool
        | SkSLTypeCode::Bool2
        | SkSLTypeCode::Bool3
        | SkSLTypeCode::Bool4 => 1,
        SkSLTypeCode::Float2x2 | SkSLTypeCode::Half2x2 => 2,
        SkSLTypeCode::Float3x3 | SkSLTypeCode::Half3x3 => 3,
        SkSLTypeCode::Float4x4 | SkSLTypeCode::Half4x4 => 4,
    };
    Some(size)
}

/// Computes sequential Vulkan varying locations for an array of variables.
/// `array_counts[i] == 0` means non-array (`GrShaderVar::kNonArray`), otherwise element count.
/// Returns `(assigned_locations, total_locations_used)`.
pub fn assign_varying_locations(
    types: &[u8],
    array_counts: &[i32],
) -> Option<(Vec<u32>, u32)> {
    if types.len() != array_counts.len() {
        return None;
    }
    let mut locations = Vec::with_capacity(types.len());
    let mut location_index = 0u32;
    for (&ty, &arr) in types.iter().zip(array_counts.iter()) {
        locations.push(location_index);
        let elem_size = sksl_type_to_location_size(ty)?;
        if elem_size <= 0 {
            return None;
        }
        let num_elems = if arr > 0 { arr as u32 } else { 1 };
        location_index += (elem_size as u32) * num_elems;
    }
    Some((locations, location_index))
}

/// Selects the active uniform layout (`VK_LAYOUT_STD430` for push constants, else `VK_LAYOUT_STD140`).
#[inline]
pub const fn select_uniform_layout(use_push_constants: bool) -> u32 {
    if use_push_constants {
        VK_LAYOUT_STD430
    } else {
        VK_LAYOUT_STD140
    }
}

/// Upload action planned by `GrVkPipelineStateDataManager::uploadUniforms()`.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UniformUploadAction {
    /// `uniform_size == 0`: nothing to upload, return `(nullptr, true)`.
    SkipEmpty = 0,
    /// Push constants enabled: call `commandBuffer->pushConstants(...)` and clear `fUniformBuffer`.
    PushConstants = 1,
    /// UBO mode & dirty: allocate/upload new dynamic `kUniform` buffer and clear dirty flag.
    CreateUbo = 2,
    /// UBO mode & clean: reuse existing `fUniformBuffer`.
    ReuseUbo = 3,
}

#[inline]
pub const fn plan_uniform_upload(
    uniform_size: u32,
    use_push_constants: bool,
    uniforms_dirty: bool,
) -> UniformUploadAction {
    if uniform_size == 0 {
        UniformUploadAction::SkipEmpty
    } else if use_push_constants {
        UniformUploadAction::PushConstants
    } else if uniforms_dirty {
        UniformUploadAction::CreateUbo
    } else {
        UniformUploadAction::ReuseUbo
    }
}

/// Returns the byte count to copy for tightly-packed std430 push-constant writes
/// (`set1iv`/`set1fv` = 4B/elem, `set2iv`/`set2fv` = 8B/elem, `setMatrix2fv` = 16B/elem).
#[inline]
pub const fn std430_packed_copy_bytes(components_per_element: usize, array_count: usize) -> usize {
    components_per_element * 4 * array_count
}

/// Writes tightly-packed 32-bit values into `dst` at `byte_offset` in std430 layout.
pub fn write_std430_u32_words(dst: &mut [u8], byte_offset: usize, words: &[u32]) -> bool {
    let byte_len = words.len() * 4;
    let Some(end) = byte_offset.checked_add(byte_len) else {
        return false;
    };
    if end > dst.len() {
        return false;
    }
    for (i, &w) in words.iter().enumerate() {
        let pos = byte_offset + i * 4;
        dst[pos..pos + 4].copy_from_slice(&w.to_ne_bytes());
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn std140_and_std430_offsets() {
        // Float at 0 -> offset 0, next 4
        let r0 = compute_aligned_offset(0, SkSLTypeCode::Float as u8, 0, VK_LAYOUT_STD140);
        assert_eq!((r0.uniform_offset, r0.next_offset), (0, 4));

        // Float2 at 4 -> aligned to 8, next 16
        let r1 = compute_aligned_offset(4, SkSLTypeCode::Float2 as u8, 0, VK_LAYOUT_STD140);
        assert_eq!((r1.uniform_offset, r1.next_offset), (8, 16));

        // Float2x2 at 4: std140 aligns to 16 and size 32 -> (16, 48); std430 aligns to 8 and size 16 -> (8, 24)
        let m140 = compute_aligned_offset(4, SkSLTypeCode::Float2x2 as u8, 0, VK_LAYOUT_STD140);
        assert_eq!((m140.uniform_offset, m140.next_offset), (16, 48));
        let m430 = compute_aligned_offset(4, SkSLTypeCode::Float2x2 as u8, 0, VK_LAYOUT_STD430);
        assert_eq!((m430.uniform_offset, m430.next_offset), (8, 24));

        // Float[3] array at 4: std140 aligns to 16, element size max(16, 4)=16 -> (16, 64)
        let arr140 = compute_aligned_offset(4, SkSLTypeCode::Float as u8, 3, VK_LAYOUT_STD140);
        assert_eq!((arr140.uniform_offset, arr140.next_offset), (16, 64));

        // Float[3] array at 4 in std430: aligns to 4, element size max(16, 4)=16 -> (4, 52)
        let arr430 = compute_aligned_offset(4, SkSLTypeCode::Float as u8, 3, VK_LAYOUT_STD430);
        assert_eq!((arr430.uniform_offset, arr430.next_offset), (4, 52));
    }

    #[test]
    fn push_constants_and_rt_flip_and_names() {
        assert!(!should_use_push_constants(0, 128));
        assert!(should_use_push_constants(120, 128));
        assert!(!should_use_push_constants(121, 128));

        assert_eq!(compute_rt_flip_offset(4, 4, true), 8);
        assert_eq!(compute_rt_flip_offset(12, 12, false), 16);

        assert_eq!(uniform_name_prefix(b"uColor"), 0);
        assert_eq!(uniform_name_prefix(b"sk_RTAdjust"), 0);
        assert_eq!(uniform_name_prefix(b"color"), b'u');

        assert_eq!(
            format_sampler_layout_qualifier(3),
            "vulkan, set=1, binding=3"
        );
        assert_eq!(
            format_input_sampler_layout_qualifier(),
            "vulkan, input_attachment_index=0, set=2, binding=0"
        );
        assert_eq!(
            format_uniform_block_header(true),
            "layout (vulkan, push_constant) "
        );
        assert_eq!(
            format_uniform_block_header(false),
            "layout (vulkan, set=0, binding=0) "
        );
    }

    #[test]
    fn varying_locations_and_upload_actions() {
        let types = [
            SkSLTypeCode::Float4 as u8,
            SkSLTypeCode::Float3x3 as u8,
            SkSLTypeCode::Half2 as u8,
            SkSLTypeCode::Float4x4 as u8,
        ];
        let counts = [0, 0, 2, 0];
        let (locs, total) = assign_varying_locations(&types, &counts).unwrap();
        assert_eq!(locs, vec![0, 1, 4, 6]);
        assert_eq!(total, 10);
        assert!(total <= MAX_VULKAN_VARYING_LOCATIONS);

        assert_eq!(plan_uniform_upload(0, true, true), UniformUploadAction::SkipEmpty);
        assert_eq!(plan_uniform_upload(32, true, false), UniformUploadAction::PushConstants);
        assert_eq!(plan_uniform_upload(32, false, true), UniformUploadAction::CreateUbo);
        assert_eq!(plan_uniform_upload(32, false, false), UniformUploadAction::ReuseUbo);

        let mut buf = [0u8; 16];
        assert!(write_std430_u32_words(&mut buf, 4, &[1u32, 2u32]));
        assert_eq!(u32::from_ne_bytes(buf[4..8].try_into().unwrap()), 1);
        assert_eq!(u32::from_ne_bytes(buf[8..12].try_into().unwrap()), 2);
    }
}
