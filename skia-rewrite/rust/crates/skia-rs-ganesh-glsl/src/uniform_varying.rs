//! Safe Rust port of:
//! - `src/gpu/ganesh/glsl/GrGLSLUniformHandler.cpp`
//! - `src/gpu/ganesh/glsl/GrGLSLVarying.cpp`
//! - `src/gpu/ganesh/GrSPIRVUniformHandler.cpp`
//! - `src/gpu/ganesh/GrSPIRVVaryingHandler.cpp`

use crate::types::SkSLType;

pub const GR_NO_MANGLE_PREFIX: &str = "sk_";
pub const SPIRV_UNIFORM_BINDING: i32 = 0;

/// Exact mirror of `GrGLSLVaryingHandler::Interpolation`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum Interpolation {
    Interpolated = 0,
    CanBeFlat = 1,
    MustBeFlat = 2,
}

impl Interpolation {
    #[inline]
    pub const fn from_i32(v: i32) -> Option<Self> {
        match v {
            0 => Some(Self::Interpolated),
            1 => Some(Self::CanBeFlat),
            2 => Some(Self::MustBeFlat),
            _ => None,
        }
    }
}

/// Exact port of `use_flat_interpolation` in `GrGLSLVarying.cpp`.
#[inline]
pub fn use_flat_interpolation(
    interpolation: Interpolation,
    prefer_flat_interpolation: bool,
    flat_interpolation_support: bool,
) -> bool {
    match interpolation {
        Interpolation::Interpolated => false,
        Interpolation::CanBeFlat => {
            debug_assert!(!prefer_flat_interpolation || flat_interpolation_support);
            prefer_flat_interpolation
        }
        Interpolation::MustBeFlat => {
            debug_assert!(flat_interpolation_support);
            true
        }
    }
}

/// Exact port of the modifier selection in `GrGLSLVaryingHandler::finalize()`.
#[inline]
pub fn varying_modifier<'a>(is_flat: bool, default_modifier: &'a str) -> &'a str {
    if is_flat {
        "flat"
    } else {
        default_modifier
    }
}

/// Exact port of `GrGLSLVaryingHandler::addPassThroughAttribute(...)` assignment statements.
pub fn format_pass_through_attribute(
    vs_out: &str,
    fs_in: &str,
    vs_var_name: &str,
    output_name: &str,
) -> (String, String) {
    (
        format!("{vs_out} = {vs_var_name};"),
        format!("{output_name} = {fs_in};"),
    )
}

/// Exact port of reverse-order uniform search in `GrGLSLUniformHandler::getUniformMapping`
/// and `GrGLSLUniformHandler::liftUniformToVertexShader`.
pub fn find_uniform_index_reverse(
    owners: &[usize],
    raw_names: &[&str],
    target_owner: usize,
    target_name: &str,
) -> Option<usize> {
    let n = owners.len().min(raw_names.len());
    for i in (0..n).rev() {
        if owners[i] == target_owner && raw_names[i] == target_name {
            return Some(i);
        }
    }
    None
}

// ============================================================================
// GrSPIRVUniformHandler
// ============================================================================

/// Exact port of `sksltype_to_alignment_mask` in `GrSPIRVUniformHandler.cpp`.
#[inline]
pub const fn sksltype_to_alignment_mask(ty: SkSLType) -> Option<u32> {
    match ty {
        SkSLType::Short | SkSLType::UShort => Some(0x1),
        SkSLType::Short2 | SkSLType::UShort2 => Some(0x3),
        SkSLType::Short3 | SkSLType::Short4 | SkSLType::UShort3 | SkSLType::UShort4 => Some(0x7),
        SkSLType::Int | SkSLType::UInt => Some(0x3),
        SkSLType::Int2 | SkSLType::UInt2 => Some(0x7),
        SkSLType::Int3 | SkSLType::UInt3 | SkSLType::Int4 | SkSLType::UInt4 => Some(0xF),
        SkSLType::Half | SkSLType::Float => Some(0x3),
        SkSLType::Half2 | SkSLType::Float2 => Some(0x7),
        SkSLType::Half3 | SkSLType::Float3 => Some(0xF),
        SkSLType::Half4 | SkSLType::Float4 => Some(0xF),
        SkSLType::Half2x2 | SkSLType::Float2x2 => Some(0x7),
        SkSLType::Half3x3 | SkSLType::Float3x3 => Some(0xF),
        SkSLType::Half4x4 | SkSLType::Float4x4 => Some(0xF),
        SkSLType::Void
        | SkSLType::Bool
        | SkSLType::Bool2
        | SkSLType::Bool3
        | SkSLType::Bool4
        | SkSLType::Texture2DSampler
        | SkSLType::TextureExternalSampler
        | SkSLType::Texture2DRectSampler
        | SkSLType::Texture2D
        | SkSLType::Sampler
        | SkSLType::Input => None,
    }
}

/// Exact port of `sksltype_to_size` in `GrSPIRVUniformHandler.cpp`.
#[inline]
pub const fn sksltype_to_size(ty: SkSLType) -> Option<u32> {
    match ty {
        SkSLType::Short | SkSLType::UShort => Some(2),
        SkSLType::Short2 | SkSLType::UShort2 => Some(4),
        SkSLType::Short3 | SkSLType::UShort3 => Some(6),
        SkSLType::Short4 | SkSLType::UShort4 => Some(8),
        SkSLType::Half | SkSLType::Float => Some(4),
        SkSLType::Half2 | SkSLType::Float2 => Some(8),
        SkSLType::Half3 | SkSLType::Float3 => Some(12),
        SkSLType::Half4 | SkSLType::Float4 => Some(16),
        SkSLType::Int | SkSLType::UInt => Some(4),
        SkSLType::Int2 | SkSLType::UInt2 => Some(8),
        SkSLType::Int3 | SkSLType::UInt3 => Some(12),
        SkSLType::Int4 | SkSLType::UInt4 => Some(16),
        SkSLType::Half2x2 | SkSLType::Float2x2 => Some(32), // 8 * sizeof(float) for std140
        SkSLType::Half3x3 | SkSLType::Float3x3 => Some(48), // 12 * sizeof(float)
        SkSLType::Half4x4 | SkSLType::Float4x4 => Some(64), // 16 * sizeof(float)
        SkSLType::Void
        | SkSLType::Bool
        | SkSLType::Bool2
        | SkSLType::Bool3
        | SkSLType::Bool4
        | SkSLType::Texture2DSampler
        | SkSLType::TextureExternalSampler
        | SkSLType::Texture2DRectSampler
        | SkSLType::Texture2D
        | SkSLType::Sampler
        | SkSLType::Input => None,
    }
}

/// Exact port of `get_ubo_offset` in `GrSPIRVUniformHandler.cpp` (std140 layout).
pub fn get_ubo_offset(current_offset: &mut u32, ty: SkSLType, array_count: i32) -> u32 {
    let mut alignment_mask = sksltype_to_alignment_mask(ty).expect("Unexpected SkSLType for UBO");
    if array_count != 0 || ty == SkSLType::Float2x2 || ty == SkSLType::Half2x2 {
        alignment_mask = 0xF;
    }
    let mut offset_diff = *current_offset & alignment_mask;
    if offset_diff != 0 {
        offset_diff = alignment_mask - offset_diff + 1;
    }
    let uniform_offset = *current_offset + offset_diff;
    let elem_size_raw = sksltype_to_size(ty).expect("Unexpected SkSLType for UBO size");
    if array_count != 0 {
        let element_size = elem_size_raw.max(16);
        debug_assert_eq!(element_size & 0xF, 0);
        *current_offset = uniform_offset + element_size * (array_count as u32);
    } else {
        *current_offset = uniform_offset + elem_size_raw;
    }
    uniform_offset
}

/// Exact port of `GrSPIRVUniformHandler::getRTFlipOffset()`.
#[inline]
pub fn get_rt_flip_offset(current_ubo_offset: u32) -> u32 {
    let mut off = current_ubo_offset;
    get_ubo_offset(&mut off, SkSLType::Float2, 0)
}

/// Determines the prefix (`b'u'` or `0`) for a uniform name in `GrSPIRVUniformHandler::internalAddUniformArray`.
#[inline]
pub fn spirv_uniform_name_prefix(name: &str) -> u8 {
    if name.starts_with('u') || name.starts_with(GR_NO_MANGLE_PREFIX) {
        0
    } else {
        b'u'
    }
}

/// Exact port of the uniform layout qualifier in `GrSPIRVUniformHandler::internalAddUniformArray`.
pub fn format_spirv_uniform_layout_qualifier(offset: u32) -> String {
    format!("offset = {offset}")
}

/// Exact port of the sampler layout qualifier in `GrSPIRVUniformHandler::addSampler`.
pub fn format_spirv_sampler_layout_qualifier(
    sampler_texture_descriptor_set: i32,
    sampler_index: i32,
) -> String {
    let binding = sampler_index * 2;
    format!(
        "direct3d, set = {}, sampler = {}, texture = {}",
        sampler_texture_descriptor_set,
        binding,
        binding + 1
    )
}

/// Exact port of the uniform buffer block wrapper in `GrSPIRVUniformHandler::appendUniformDecls`.
pub fn format_spirv_uniform_block(
    uniform_descriptor_set: i32,
    uniform_binding: i32,
    uniforms_body: &str,
) -> String {
    if uniforms_body.is_empty() {
        String::new()
    } else {
        format!(
            "layout (set = {uniform_descriptor_set}, binding = {uniform_binding}) uniform UniformBuffer\n{{\n{uniforms_body}\n}};\n"
        )
    }
}

// ============================================================================
// GrSPIRVVaryingHandler
// ============================================================================

/// Exact port of `sksltype_to_location_size` in `GrSPIRVVaryingHandler.cpp`.
#[inline]
pub const fn sksltype_to_location_size(ty: SkSLType) -> i32 {
    match ty {
        SkSLType::Void
        | SkSLType::Texture2DSampler
        | SkSLType::TextureExternalSampler
        | SkSLType::Texture2DRectSampler
        | SkSLType::Texture2D
        | SkSLType::Sampler
        | SkSLType::Input => 0,

        SkSLType::Float
        | SkSLType::Half
        | SkSLType::Float2
        | SkSLType::Half2
        | SkSLType::Float3
        | SkSLType::Half3
        | SkSLType::Float4
        | SkSLType::Half4
        | SkSLType::Int
        | SkSLType::Short
        | SkSLType::UInt
        | SkSLType::UShort
        | SkSLType::Int2
        | SkSLType::UInt2
        | SkSLType::Short2
        | SkSLType::UShort2
        | SkSLType::Int3
        | SkSLType::UInt3
        | SkSLType::Short3
        | SkSLType::UShort3
        | SkSLType::Int4
        | SkSLType::UInt4
        | SkSLType::Short4
        | SkSLType::UShort4
        | SkSLType::Bool
        | SkSLType::Bool2
        | SkSLType::Bool3
        | SkSLType::Bool4 => 1,

        SkSLType::Float2x2 | SkSLType::Half2x2 => 2,
        SkSLType::Float3x3 | SkSLType::Half3x3 => 3,
        SkSLType::Float4x4 | SkSLType::Half4x4 => 4,
    }
}

/// Exact port of `finalize_helper` in `GrSPIRVVaryingHandler.cpp`.
/// Each input tuple is `(SkSLType, array_count)` where `array_count == 0` means non-array.
/// Returns the assigned `location` index for each variable in order.
pub fn assign_spirv_locations(vars: &[(SkSLType, i32)]) -> Vec<i32> {
    let mut locations = Vec::with_capacity(vars.len());
    let mut location_index = 0i32;
    for &(ty, array_count) in vars {
        locations.push(location_index);
        let element_size = sksltype_to_location_size(ty);
        debug_assert!(element_size > 0);
        let num_elements = if array_count != 0 { array_count } else { 1 };
        debug_assert!(num_elements > 0);
        location_index += element_size * num_elements;
    }
    locations
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spirv_ubo_std140_layout() {
        let mut off = 0u32;
        assert_eq!(get_ubo_offset(&mut off, SkSLType::Float, 0), 0);
        assert_eq!(off, 4);
        assert_eq!(get_ubo_offset(&mut off, SkSLType::Float2, 0), 8);
        assert_eq!(off, 16);
        assert_eq!(get_ubo_offset(&mut off, SkSLType::Float3, 0), 16);
        assert_eq!(off, 28);
        assert_eq!(get_ubo_offset(&mut off, SkSLType::Float, 0), 28);
        assert_eq!(off, 32);
        // Array of 2 floats: aligned to 16, element size 16 => 32..64
        assert_eq!(get_ubo_offset(&mut off, SkSLType::Float, 2), 32);
        assert_eq!(off, 64);
        // 3x3 matrix: aligned to 16, size 48 => 64..112
        assert_eq!(get_ubo_offset(&mut off, SkSLType::Float3x3, 0), 64);
        assert_eq!(off, 112);
        // RTFlip offset is float2 aligned to 8 => 112
        assert_eq!(get_rt_flip_offset(off), 112);
        assert_eq!(get_rt_flip_offset(4), 8);
    }

    #[test]
    fn spirv_uniform_naming_and_layout() {
        assert_eq!(spirv_uniform_name_prefix("Color"), b'u');
        assert_eq!(spirv_uniform_name_prefix("uColor"), 0);
        assert_eq!(spirv_uniform_name_prefix("sk_RTAdjust"), 0);
        assert_eq!(format_spirv_uniform_layout_qualifier(16), "offset = 16");
        assert_eq!(
            format_spirv_sampler_layout_qualifier(1, 2),
            "direct3d, set = 1, sampler = 4, texture = 5"
        );
    }

    #[test]
    fn spirv_varying_locations() {
        let locs = assign_spirv_locations(&[
            (SkSLType::Float2, 0),
            (SkSLType::Float3x3, 0),
            (SkSLType::Half4, 2),
            (SkSLType::Float4x4, 0),
        ]);
        assert_eq!(locs, vec![0, 1, 4, 6]);
    }

    #[test]
    fn flat_interpolation_and_reverse_search() {
        assert!(!use_flat_interpolation(Interpolation::Interpolated, true, true));
        assert!(use_flat_interpolation(Interpolation::CanBeFlat, true, true));
        assert!(!use_flat_interpolation(Interpolation::CanBeFlat, false, true));
        assert!(use_flat_interpolation(Interpolation::MustBeFlat, false, true));

        let owners = [10usize, 20, 10];
        let names = ["m", "m", "m"];
        assert_eq!(find_uniform_index_reverse(&owners, &names, 10, "m"), Some(2));
        assert_eq!(find_uniform_index_reverse(&owners, &names, 20, "m"), Some(1));
        assert_eq!(find_uniform_index_reverse(&owners, &names, 30, "m"), None);
    }
}
