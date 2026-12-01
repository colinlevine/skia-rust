//! Safe Rust port of `src/gpu/ganesh/GrShaderCaps.cpp`.

/// Matches `SkSL::ShaderCaps::AdvBlendEqInteraction`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum AdvBlendEqInteraction {
    NotSupported = 0,
    Automatic = 1,
    GeneralEnable = 2,
}

impl AdvBlendEqInteraction {
    pub const fn from_u32(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::NotSupported),
            1 => Some(Self::Automatic),
            2 => Some(Self::GeneralEnable),
            _ => None,
        }
    }

    pub const fn to_str(self) -> &'static str {
        match self {
            Self::NotSupported => "Not Supported",
            Self::Automatic => "Automatic",
            Self::GeneralEnable => "General Enable",
        }
    }
}

/// Subset of `GrContextOptions` relevant to `GrShaderCaps::applyOptionsOverrides`.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct ShaderCapsOptions {
    pub disable_driver_correctness_workarounds: bool,
    pub reduced_shader_variations: bool,
    pub suppress_dual_source_blending: bool,
    pub suppress_framebuffer_fetch: bool,
}

/// Snapshot of `GrShaderCaps` fields needed by `applyOptionsOverrides` and `dumpJSON`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShaderCapsState {
    pub shader_derivative_support: bool,
    pub dst_read_in_shader_support: bool,
    pub dual_source_blending_support: bool,
    pub integer_support: bool,
    pub nonsquare_matrix_support: bool,
    pub inverse_hyperbolic_support: bool,
    pub fb_fetch_support: bool,
    pub uses_precision_modifiers: bool,
    pub can_use_void_in_sequence_expressions: bool,
    pub can_use_min_and_abs_together: bool,
    pub can_use_fract_for_negative_values: bool,
    pub must_force_negated_atan_param_to_float: bool,
    pub must_force_negated_ldexp_param_to_multiply: bool,
    pub atan2_implemented_as_atan_y_over_x: bool,
    pub must_do_op_between_floor_and_abs: bool,
    pub requires_local_output_color_for_fb_fetch: bool,
    pub must_obfuscate_uniform_color: bool,
    pub must_guard_division_even_after_explicit_zero_check: bool,
    pub can_use_frag_coord: bool,
    pub rewrite_switch_statements: bool,
    pub must_write_to_frag_color: bool,
    pub no_default_precision_for_external_samplers: bool,
    pub rewrite_matrix_vector_multiply: bool,
    pub rewrite_matrix_comparisons: bool,
    pub perlin_noise_rounding_fix: bool,
    pub must_declare_fragment_front_facing: bool,
    pub cannot_use_relaxed_precision_on_image_sample: bool,
    pub flat_interpolation_support: bool,
    pub prefer_flat_interpolation: bool,
    pub no_perspective_interpolation_support: bool,
    pub sample_mask_support: bool,
    pub external_texture_support: bool,
    pub vertex_id_support: bool,
    pub infinity_support: bool,
    pub nonconstant_array_index_support: bool,
    pub bit_manipulation_support: bool,
    pub float_is_32_bits: bool,
    pub half_is_32_bits: bool,
    pub has_low_fragment_precision: bool,
    pub builtin_fma_support: bool,
    pub builtin_determinant_support: bool,
    pub reduced_shader_mode: bool,
    pub max_fragment_samplers: i32,
    pub adv_blend_eq_interaction: AdvBlendEqInteraction,
}

impl Default for ShaderCapsState {
    fn default() -> Self {
        Self {
            shader_derivative_support: false,
            dst_read_in_shader_support: false,
            dual_source_blending_support: false,
            integer_support: false,
            nonsquare_matrix_support: false,
            inverse_hyperbolic_support: false,
            fb_fetch_support: false,
            uses_precision_modifiers: false,
            can_use_void_in_sequence_expressions: true,
            can_use_min_and_abs_together: true,
            can_use_fract_for_negative_values: true,
            must_force_negated_atan_param_to_float: false,
            must_force_negated_ldexp_param_to_multiply: false,
            atan2_implemented_as_atan_y_over_x: false,
            must_do_op_between_floor_and_abs: false,
            requires_local_output_color_for_fb_fetch: false,
            must_obfuscate_uniform_color: false,
            must_guard_division_even_after_explicit_zero_check: false,
            can_use_frag_coord: true,
            rewrite_switch_statements: false,
            must_write_to_frag_color: false,
            no_default_precision_for_external_samplers: false,
            rewrite_matrix_vector_multiply: false,
            rewrite_matrix_comparisons: false,
            perlin_noise_rounding_fix: false,
            must_declare_fragment_front_facing: false,
            cannot_use_relaxed_precision_on_image_sample: false,
            flat_interpolation_support: false,
            prefer_flat_interpolation: false,
            no_perspective_interpolation_support: false,
            sample_mask_support: false,
            external_texture_support: false,
            vertex_id_support: false,
            infinity_support: false,
            nonconstant_array_index_support: false,
            bit_manipulation_support: false,
            float_is_32_bits: true,
            half_is_32_bits: false,
            has_low_fragment_precision: false,
            builtin_fma_support: true,
            builtin_determinant_support: true,
            reduced_shader_mode: false,
            max_fragment_samplers: 0,
            adv_blend_eq_interaction: AdvBlendEqInteraction::NotSupported,
        }
    }
}

/// JSON value entry emitted by `GrShaderCaps::dumpJSON`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JsonFieldValue {
    Bool(bool),
    S32(i32),
    HexU32(u32),
    Str(&'static str),
    OwnedString(String),
}

impl ShaderCapsState {
    /// Checks all driver-correctness-workaround invariants enforced when
    /// `fDisableDriverCorrectnessWorkarounds` is true.
    pub fn driver_correctness_workarounds_are_disabled(&self) -> bool {
        self.can_use_void_in_sequence_expressions
            && self.can_use_min_and_abs_together
            && self.can_use_fract_for_negative_values
            && !self.must_force_negated_atan_param_to_float
            && !self.must_force_negated_ldexp_param_to_multiply
            && !self.atan2_implemented_as_atan_y_over_x
            && !self.must_do_op_between_floor_and_abs
            && !self.requires_local_output_color_for_fb_fetch
            && !self.must_obfuscate_uniform_color
            && !self.must_guard_division_even_after_explicit_zero_check
            && self.can_use_frag_coord
            && !self.rewrite_switch_statements
            && !self.must_write_to_frag_color
            && !self.no_default_precision_for_external_samplers
            && !self.rewrite_matrix_vector_multiply
            && !self.rewrite_matrix_comparisons
            && !self.perlin_noise_rounding_fix
            && !self.must_declare_fragment_front_facing
            && !self.cannot_use_relaxed_precision_on_image_sample
    }

    /// Mirrors `GrShaderCaps::applyOptionsOverrides`.
    /// Returns `false` only if `disable_driver_correctness_workarounds` is set while a workaround
    /// is still enabled (corresponding to the debug `SkASSERT`s).
    pub fn apply_options_overrides(&mut self, opts: &ShaderCapsOptions, gpu_test_utils: bool) -> bool {
        let valid = !opts.disable_driver_correctness_workarounds
            || self.driver_correctness_workarounds_are_disabled();
        if opts.reduced_shader_variations {
            self.reduced_shader_mode = true;
        }
        if gpu_test_utils {
            if opts.suppress_dual_source_blending {
                self.dual_source_blending_support = false;
            }
            if opts.suppress_framebuffer_fetch {
                self.fb_fetch_support = false;
            }
        }
        valid
    }

    /// Exact ordered JSON fields matching `GrShaderCaps::dumpJSON`.
    pub fn dump_json_fields(&self) -> Vec<(&'static str, JsonFieldValue)> {
        use JsonFieldValue::*;
        vec![
            ("Shader Derivative Support", Bool(self.shader_derivative_support)),
            ("Dst Read In Shader Support", Bool(self.dst_read_in_shader_support)),
            ("Dual Source Blending Support", Bool(self.dual_source_blending_support)),
            ("Integer Support", Bool(self.integer_support)),
            ("Nonsquare Matrix Support", Bool(self.nonsquare_matrix_support)),
            ("Inverse Hyperbolic Support", Bool(self.inverse_hyperbolic_support)),
            ("FB Fetch Support", Bool(self.fb_fetch_support)),
            ("Uses precision modifiers", Bool(self.uses_precision_modifiers)),
            (
                "Can use void-typed expressions in a sequence expression",
                Bool(self.can_use_void_in_sequence_expressions),
            ),
            ("Can use min() and abs() together", Bool(self.can_use_min_and_abs_together)),
            ("Can use fract() for negative values", Bool(self.can_use_fract_for_negative_values)),
            (
                "Must force negated atan param to float",
                Bool(self.must_force_negated_atan_param_to_float),
            ),
            (
                "Must force negated ldexp param to multiply",
                Bool(self.must_force_negated_ldexp_param_to_multiply),
            ),
            ("Must do op between floor and abs", Bool(self.must_do_op_between_floor_and_abs)),
            (
                "Must use local out color for FBFetch",
                Bool(self.requires_local_output_color_for_fb_fetch),
            ),
            ("Must obfuscate uniform color", Bool(self.must_obfuscate_uniform_color)),
            (
                "Must guard division even after explicit zero check",
                Bool(self.must_guard_division_even_after_explicit_zero_check),
            ),
            ("Can use gl_FragCoord", Bool(self.can_use_frag_coord)),
            ("Rewrite switch statements", Bool(self.rewrite_switch_statements)),
            ("Must write to sk_FragColor [workaround]", Bool(self.must_write_to_frag_color)),
            (
                "Don't add default precision statement for samplerExternalOES",
                Bool(self.no_default_precision_for_external_samplers),
            ),
            ("Rewrite matrix-vector multiply", Bool(self.rewrite_matrix_vector_multiply)),
            ("Rewrite matrix equality comparisons", Bool(self.rewrite_matrix_comparisons)),
            ("Rounding fix required for Perlin noise", Bool(self.perlin_noise_rounding_fix)),
            (
                "Must declare fragment front-facing",
                Bool(self.must_declare_fragment_front_facing),
            ),
            (
                "Cannot apply RelaxedPrecision to YCbCr sampling op",
                Bool(self.cannot_use_relaxed_precision_on_image_sample),
            ),
            ("Flat interpolation support", Bool(self.flat_interpolation_support)),
            ("Prefer flat interpolation", Bool(self.prefer_flat_interpolation)),
            (
                "No perspective interpolation support",
                Bool(self.no_perspective_interpolation_support),
            ),
            ("Sample mask support", Bool(self.sample_mask_support)),
            ("External texture support", Bool(self.external_texture_support)),
            ("sk_VertexID support", Bool(self.vertex_id_support)),
            ("Infinity support", Bool(self.infinity_support)),
            ("Non-constant array index support", Bool(self.nonconstant_array_index_support)),
            ("Bit manipulation support", Bool(self.bit_manipulation_support)),
            ("float == fp32", Bool(self.float_is_32_bits)),
            ("half == fp32", Bool(self.half_is_32_bits)),
            ("Has poor fragment precision", Bool(self.has_low_fragment_precision)),
            ("Builtin fma() support", Bool(self.builtin_fma_support)),
            ("Builtin determinant() support", Bool(self.builtin_determinant_support)),
            ("Max FS Samplers", S32(self.max_fragment_samplers)),
            (
                "Advanced blend equation interaction",
                Str(self.adv_blend_eq_interaction.to_str()),
            ),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shader_caps_overrides_and_json() {
        let mut caps = ShaderCapsState::default();
        caps.dual_source_blending_support = true;
        caps.fb_fetch_support = true;
        caps.max_fragment_samplers = 16;
        caps.adv_blend_eq_interaction = AdvBlendEqInteraction::GeneralEnable;

        let opts = ShaderCapsOptions {
            disable_driver_correctness_workarounds: true,
            reduced_shader_variations: true,
            suppress_dual_source_blending: true,
            suppress_framebuffer_fetch: true,
        };
        assert!(caps.apply_options_overrides(&opts, true));
        assert!(caps.reduced_shader_mode);
        assert!(!caps.dual_source_blending_support);
        assert!(!caps.fb_fetch_support);

        let fields = caps.dump_json_fields();
        assert_eq!(fields.len(), 42);
        assert_eq!(fields[40], ("Max FS Samplers", JsonFieldValue::S32(16)));
        assert_eq!(
            fields[41],
            ("Advanced blend equation interaction", JsonFieldValue::Str("General Enable"))
        );
    }
}
