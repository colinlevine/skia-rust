//! Pure safe Rust port of `src/gpu/graphite/vk/precompile/VulkanPrecompileShader.cpp`.

/// Plan for constructing a `PrecompileShaders::VulkanYCbCrImage` shader.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VulkanYcbcrPrecompilePlan {
    pub valid: bool,
    pub raw: bool,
    pub wrap_in_local_matrix: bool,
}

/// Exact port of `PrecompileShaders::VulkanYCbCrImage` validation & construction plan.
///
/// If `ycbcr_info_is_valid` is false, returns an invalid plan (caller returns `nullptr`).
/// Otherwise constructs a non-raw `PrecompileImageShader`, attaches the immutable sampler info
/// derived from `VulkanYcbcrConversion::ToImmutableSamplerInfo`, and wraps it in
/// `PrecompileShaders::LocalMatrix`.
#[inline]
pub const fn plan_vulkan_ycbcr_precompile_shader(
    ycbcr_info_is_valid: bool,
) -> VulkanYcbcrPrecompilePlan {
    if !ycbcr_info_is_valid {
        return VulkanYcbcrPrecompilePlan {
            valid: false,
            raw: false,
            wrap_in_local_matrix: false,
        };
    }
    VulkanYcbcrPrecompilePlan {
        valid: true,
        raw: false,
        wrap_in_local_matrix: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plan_vulkan_ycbcr_precompile_shader() {
        let invalid = plan_vulkan_ycbcr_precompile_shader(false);
        assert!(!invalid.valid);

        let valid = plan_vulkan_ycbcr_precompile_shader(true);
        assert!(valid.valid);
        assert!(!valid.raw);
        assert!(valid.wrap_in_local_matrix);
    }
}
