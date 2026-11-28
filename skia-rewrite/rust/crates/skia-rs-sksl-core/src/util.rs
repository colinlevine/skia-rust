//! Safe Rust implementation of `SkSL::ShaderCaps`, `ShaderCapsFactory`, and SkSL utility
//! functions (`src/sksl/SkSLUtil.h` & `src/sksl/SkSLUtil.cpp`).

use crate::builtin_types::BuiltinTypeId;
use crate::type_shared::SkSLType;

/// Discriminants matching `SkSL::GLSLGeneration` in `src/sksl/SkSLGLSL.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GlslGeneration {
    V110 = 0,
    V130 = 1,
    V140 = 2,
    V150 = 3,
    V330 = 4,
    V400 = 5,
    V420 = 6,
    V310Es = 7,
    V320Es = 8,
}

/// Discriminants matching `SkSL::Version` in `include/sksl/SkSLVersion.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SkSLVersion {
    V100 = 0,
    V300 = 1,
}

/// Discriminants matching `SkSL::ShaderCaps::AdvBlendEqInteraction` in `src/sksl/SkSLUtil.h`.
#[repr(i32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AdvBlendEqInteraction {
    NotSupported = 0,
    Automatic = 1,
    GeneralEnable = 2,
}

/// Safe Rust representation of `SkSL::ShaderCaps` fields & defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderCaps {
    pub float_is_32_bits: bool,
    pub glsl_generation: GlslGeneration,
    pub flat_interpolation_support: bool,
    pub uses_precision_modifiers: bool,
    pub dual_source_blending_support: bool,
    pub shader_derivative_support: bool,
    pub explicit_texture_lod_support: bool,
    pub integer_support: bool,
    pub nonsquare_matrix_support: bool,
    pub inverse_hyperbolic_support: bool,
    pub fb_fetch_support: bool,
    pub fb_fetch_needs_custom_output: bool,
    pub no_perspective_interpolation_support: bool,
    pub sample_mask_support: bool,
    pub external_texture_support: bool,
    pub subgroup_support: bool,
    pub subgroup_maximal_reconvergence: bool,
    pub infinity_support: bool,
    pub builtin_fma_support: bool,
    pub builtin_determinant_support: bool,
    pub can_use_void_in_sequence_expressions: bool,
    pub can_use_min_and_abs_together: bool,
    pub can_use_fract_for_negative_values: bool,
    pub must_force_negated_atan_param_to_float: bool,
    pub must_force_negated_ldexp_param_to_multiply: bool,
    pub atan2_implemented_as_atan_y_over_x: bool,
    pub must_do_op_between_floor_and_abs: bool,
    pub must_guard_division_even_after_explicit_zero_check: bool,
    pub can_use_frag_coord: bool,
    pub rewrite_switch_statements: bool,
    pub no_default_precision_for_external_samplers: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub rewrite_matrix_comparisons: bool,
    pub remove_const_from_function_parameters: bool,
    pub perlin_noise_rounding_fix: bool,
    pub must_declare_fragment_front_facing: bool,
    pub force_std430_array_layout: bool,
    pub cannot_use_relaxed_precision_on_image_sample: bool,
    pub vector_clamp_min_max_support: bool,
    pub version_decl_string: &'static str,
    pub shader_derivative_extension_string: Option<&'static str>,
    pub external_texture_extension_string: Option<&'static str>,
    pub second_external_texture_extension_string: Option<&'static str>,
    pub fb_fetch_color_name: Option<&'static str>,
    pub adv_blend_eq_interaction: AdvBlendEqInteraction,
}

impl Default for ShaderCaps {
    fn default() -> Self {
        Self {
            float_is_32_bits: true,
            glsl_generation: GlslGeneration::V330,
            flat_interpolation_support: false,
            uses_precision_modifiers: false,
            dual_source_blending_support: false,
            shader_derivative_support: false,
            explicit_texture_lod_support: false,
            integer_support: false,
            nonsquare_matrix_support: false,
            inverse_hyperbolic_support: false,
            fb_fetch_support: false,
            fb_fetch_needs_custom_output: false,
            no_perspective_interpolation_support: false,
            sample_mask_support: false,
            external_texture_support: false,
            subgroup_support: false,
            subgroup_maximal_reconvergence: false,
            infinity_support: false,
            builtin_fma_support: true,
            builtin_determinant_support: true,
            can_use_void_in_sequence_expressions: true,
            can_use_min_and_abs_together: true,
            can_use_fract_for_negative_values: true,
            must_force_negated_atan_param_to_float: false,
            must_force_negated_ldexp_param_to_multiply: false,
            atan2_implemented_as_atan_y_over_x: false,
            must_do_op_between_floor_and_abs: false,
            must_guard_division_even_after_explicit_zero_check: false,
            can_use_frag_coord: true,
            rewrite_switch_statements: false,
            no_default_precision_for_external_samplers: false,
            rewrite_matrix_vector_multiply: false,
            rewrite_matrix_comparisons: false,
            remove_const_from_function_parameters: false,
            perlin_noise_rounding_fix: false,
            must_declare_fragment_front_facing: false,
            force_std430_array_layout: false,
            cannot_use_relaxed_precision_on_image_sample: false,
            vector_clamp_min_max_support: true,
            version_decl_string: "",
            shader_derivative_extension_string: None,
            external_texture_extension_string: None,
            second_external_texture_extension_string: None,
            fb_fetch_color_name: None,
            adv_blend_eq_interaction: AdvBlendEqInteraction::NotSupported,
        }
    }
}

impl ShaderCaps {
    /// Matches `ShaderCapsFactory::MakeShaderCaps()` in `src/sksl/SkSLUtil.cpp`.
    pub fn make_shader_caps(standalone_or_no_ganesh: bool) -> Self {
        let mut caps = Self::default();
        if standalone_or_no_ganesh {
            caps.shader_derivative_support = true;
            caps.explicit_texture_lod_support = true;
            caps.flat_interpolation_support = true;
            caps.no_perspective_interpolation_support = true;
            caps.sample_mask_support = true;
            caps.external_texture_support = true;
        }
        caps
    }

    /// Matches `ShaderCapsFactory::Default()` in `src/sksl/SkSLUtil.h`.
    pub fn factory_default(standalone_or_no_ganesh: bool) -> Self {
        let mut caps = Self::make_shader_caps(standalone_or_no_ganesh);
        caps.version_decl_string = "#version 400";
        caps.shader_derivative_support = true;
        caps
    }

    #[inline]
    pub const fn must_enable_adv_blend_eqs(&self) -> bool {
        (self.adv_blend_eq_interaction as i32) >= (AdvBlendEqInteraction::GeneralEnable as i32)
    }

    #[inline]
    pub const fn must_declare_fragment_shader_output(&self) -> bool {
        (self.glsl_generation as i32) > (GlslGeneration::V110 as i32)
    }

    #[inline]
    pub const fn supported_sksl_version(&self) -> SkSLVersion {
        if self.shader_derivative_support
            && self.nonsquare_matrix_support
            && self.integer_support
            && (self.glsl_generation as i32) >= (GlslGeneration::V330 as i32)
        {
            SkSLVersion::V300
        } else {
            SkSLVersion::V100
        }
    }

    #[inline]
    pub const fn supports_distance_field_text(&self) -> bool {
        self.shader_derivative_support
    }
}

/// Maps a `BuiltinTypeId` to its corresponding `SkSLType`, matching `SkSL::type_to_sksltype`
/// in `src/sksl/SkSLUtil.cpp`.
pub const fn builtin_type_to_sksl_type(id: BuiltinTypeId) -> Option<SkSLType> {
    match id {
        BuiltinTypeId::Void => Some(SkSLType::Void),
        BuiltinTypeId::Bool => Some(SkSLType::Bool),
        BuiltinTypeId::Bool2 => Some(SkSLType::Bool2),
        BuiltinTypeId::Bool3 => Some(SkSLType::Bool3),
        BuiltinTypeId::Bool4 => Some(SkSLType::Bool4),
        BuiltinTypeId::Short => Some(SkSLType::Short),
        BuiltinTypeId::Short2 => Some(SkSLType::Short2),
        BuiltinTypeId::Short3 => Some(SkSLType::Short3),
        BuiltinTypeId::Short4 => Some(SkSLType::Short4),
        BuiltinTypeId::UShort => Some(SkSLType::UShort),
        BuiltinTypeId::UShort2 => Some(SkSLType::UShort2),
        BuiltinTypeId::UShort3 => Some(SkSLType::UShort3),
        BuiltinTypeId::UShort4 => Some(SkSLType::UShort4),
        BuiltinTypeId::Float => Some(SkSLType::Float),
        BuiltinTypeId::Float2 => Some(SkSLType::Float2),
        BuiltinTypeId::Float3 => Some(SkSLType::Float3),
        BuiltinTypeId::Float4 => Some(SkSLType::Float4),
        BuiltinTypeId::Float2x2 => Some(SkSLType::Float2x2),
        BuiltinTypeId::Float3x3 => Some(SkSLType::Float3x3),
        BuiltinTypeId::Float4x4 => Some(SkSLType::Float4x4),
        BuiltinTypeId::Half => Some(SkSLType::Half),
        BuiltinTypeId::Half2 => Some(SkSLType::Half2),
        BuiltinTypeId::Half3 => Some(SkSLType::Half3),
        BuiltinTypeId::Half4 => Some(SkSLType::Half4),
        BuiltinTypeId::Half2x2 => Some(SkSLType::Half2x2),
        BuiltinTypeId::Half3x3 => Some(SkSLType::Half3x3),
        BuiltinTypeId::Half4x4 => Some(SkSLType::Half4x4),
        BuiltinTypeId::Int => Some(SkSLType::Int),
        BuiltinTypeId::Int2 => Some(SkSLType::Int2),
        BuiltinTypeId::Int3 => Some(SkSLType::Int3),
        BuiltinTypeId::Int4 => Some(SkSLType::Int4),
        BuiltinTypeId::UInt => Some(SkSLType::UInt),
        BuiltinTypeId::UInt2 => Some(SkSLType::UInt2),
        BuiltinTypeId::UInt3 => Some(SkSLType::UInt3),
        BuiltinTypeId::UInt4 => Some(SkSLType::UInt4),
        _ => None,
    }
}
