//! Safe Rust implementation for `src/gpu/ganesh/vk/GrVkSecondaryCBDrawContext.cpp`.
//!
//! Ports all validation, creation policy, flush result combination, characterization
//! parameters, and full 17-condition DDL `isCompatible` logic into pure safe Rust.

/// Creation policy constants for `GrVkSecondaryCBDrawContext::Make`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkSecondaryCBCreatePolicy {
    pub sample_count: i32,
    pub use_allocator: bool,
    pub wraps_vk_secondary_cb: bool,
    /// `kTopLeft_GrSurfaceOrigin` = 0.
    pub surface_origin_top_left: bool,
    /// `Device::InitContents::kUninit`.
    pub init_contents_uninit: bool,
}

pub const VK_SECONDARY_CB_CREATE_POLICY: VkSecondaryCBCreatePolicy = VkSecondaryCBCreatePolicy {
    sample_count: 1,
    use_allocator: false,
    wraps_vk_secondary_cb: true,
    surface_origin_top_left: true,
    init_contents_uninit: true,
};

/// Pre-render-target validation for `GrVkSecondaryCBDrawContext::Make`.
pub const fn validate_make_context(
    has_recording_context: bool,
    is_vulkan_backend: bool,
    proxy_provider_abandoned: bool,
    has_resource_provider: bool,
) -> bool {
    has_recording_context && is_vulkan_backend && !proxy_provider_abandoned && has_resource_provider
}

/// Post-render-target validation for `GrVkSecondaryCBDrawContext::Make`.
pub const fn validate_make_target(
    has_render_target: bool,
    is_format_renderable: bool,
) -> bool {
    has_render_target && is_format_renderable
}

/// Result of `GrVkSecondaryCBDrawContext::flush()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkSecondaryCBFlushResult {
    pub success: bool,
    pub semaphores_submitted: bool,
}

/// Combines `flushSurface` and `submit` results matching `GrVkSecondaryCBDrawContext::flush`.
pub const fn combine_flush_result(
    has_direct_context: bool,
    flush_success: bool,
    flush_semaphores_submitted: bool,
    submit_success: bool,
) -> VkSecondaryCBFlushResult {
    if !has_direct_context {
        return VkSecondaryCBFlushResult {
            success: false,
            semaphores_submitted: false,
        };
    }
    VkSecondaryCBFlushResult {
        success: flush_success && submit_success,
        semaphores_submitted: flush_semaphores_submitted,
    }
}

/// Characterization flags produced by `GrVkSecondaryCBDrawContext::characterize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkSecondaryCBCharFlags {
    pub textureable: bool,
    pub mipmapped: bool,
    pub uses_gl_fbo0: bool,
    pub vk_rt_supports_input_attachment: bool,
    pub vulkan_secondary_cb_compatible: bool,
}

/// Validates inputs to `GrVkSecondaryCBDrawContext::characterize` and returns its fixed flags.
pub const fn characterize_flags(
    has_direct_context: bool,
    is_unknown_color_type: bool,
) -> Option<VkSecondaryCBCharFlags> {
    if !has_direct_context || is_unknown_color_type {
        return None;
    }
    Some(VkSecondaryCBCharFlags {
        textureable: false,
        mipmapped: false,
        uses_gl_fbo0: false,
        vk_rt_supports_input_attachment: false,
        vulkan_secondary_cb_compatible: true,
    })
}

/// All fields compared by `GrVkSecondaryCBDrawContext::isCompatible`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VkSecondaryCBCompatInput {
    pub has_direct_context: bool,
    pub char_is_valid: bool,
    pub char_vk_secondary_cb_compatible: bool,
    pub char_is_textureable: bool,
    pub char_uses_gl_fbo0: bool,
    pub device_is_unknown_color_type: bool,
    pub char_has_context_info: bool,
    pub char_context_matches: bool,
    pub char_cache_max_resource_bytes: usize,
    pub device_max_resource_bytes: usize,
    pub char_origin: i32,
    pub device_origin: i32,
    pub backend_format_matches: bool,
    pub char_width: i32,
    pub device_width: i32,
    pub char_height: i32,
    pub device_height: i32,
    pub char_color_type: i32,
    pub device_color_type: i32,
    pub char_sample_count: i32,
    pub device_sample_count: i32,
    pub color_space_equals: bool,
    pub char_is_protected: bool,
    pub device_is_protected: bool,
    pub surface_props_equals: bool,
}

/// Evaluates all 17 compatibility predicates in `GrVkSecondaryCBDrawContext::isCompatible`.
pub const fn is_compatible(input: &VkSecondaryCBCompatInput) -> bool {
    if !input.has_direct_context {
        return false;
    }
    if !input.char_is_valid {
        return false;
    }
    if !input.char_vk_secondary_cb_compatible {
        return false;
    }
    if input.char_is_textureable {
        return false;
    }
    if input.char_uses_gl_fbo0 {
        return false;
    }
    if input.device_is_unknown_color_type {
        return false;
    }

    input.char_has_context_info
        && input.char_context_matches
        && input.char_cache_max_resource_bytes <= input.device_max_resource_bytes
        && input.char_origin == input.device_origin
        && input.backend_format_matches
        && input.char_width == input.device_width
        && input.char_height == input.device_height
        && input.char_color_type == input.device_color_type
        && input.char_sample_count == input.device_sample_count
        && input.color_space_equals
        && input.char_is_protected == input.device_is_protected
        && input.surface_props_equals
}

/// Validates preconditions for `GrVkSecondaryCBDrawContext::draw`.
pub const fn can_draw_ddl(
    has_ddl: bool,
    ddl_is_compatible: bool,
    has_direct_context: bool,
) -> bool {
    has_ddl && ddl_is_compatible && has_direct_context
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_compat_input() -> VkSecondaryCBCompatInput {
        VkSecondaryCBCompatInput {
            has_direct_context: true,
            char_is_valid: true,
            char_vk_secondary_cb_compatible: true,
            char_is_textureable: false,
            char_uses_gl_fbo0: false,
            device_is_unknown_color_type: false,
            char_has_context_info: true,
            char_context_matches: true,
            char_cache_max_resource_bytes: 1024,
            device_max_resource_bytes: 4096,
            char_origin: 0,
            device_origin: 0,
            backend_format_matches: true,
            char_width: 640,
            device_width: 640,
            char_height: 480,
            device_height: 480,
            char_color_type: 4,
            device_color_type: 4,
            char_sample_count: 1,
            device_sample_count: 1,
            color_space_equals: true,
            char_is_protected: false,
            device_is_protected: false,
            surface_props_equals: true,
        }
    }

    #[test]
    fn make_validation_and_policy() {
        assert_eq!(VK_SECONDARY_CB_CREATE_POLICY.sample_count, 1);
        assert!(!VK_SECONDARY_CB_CREATE_POLICY.use_allocator);
        assert!(VK_SECONDARY_CB_CREATE_POLICY.wraps_vk_secondary_cb);
        assert!(VK_SECONDARY_CB_CREATE_POLICY.surface_origin_top_left);
        assert!(VK_SECONDARY_CB_CREATE_POLICY.init_contents_uninit);

        assert!(validate_make_context(true, true, false, true));
        assert!(!validate_make_context(false, true, false, true));
        assert!(!validate_make_context(true, false, false, true));
        assert!(!validate_make_context(true, true, true, true));
        assert!(!validate_make_context(true, true, false, false));

        assert!(validate_make_target(true, true));
        assert!(!validate_make_target(false, true));
        assert!(!validate_make_target(true, false));
    }

    #[test]
    fn flush_combination() {
        assert_eq!(
            combine_flush_result(false, true, true, true),
            VkSecondaryCBFlushResult {
                success: false,
                semaphores_submitted: false
            }
        );
        assert_eq!(
            combine_flush_result(true, true, true, true),
            VkSecondaryCBFlushResult {
                success: true,
                semaphores_submitted: true
            }
        );
        assert_eq!(
            combine_flush_result(true, true, true, false),
            VkSecondaryCBFlushResult {
                success: false,
                semaphores_submitted: true
            }
        );
        assert_eq!(
            combine_flush_result(true, false, false, true),
            VkSecondaryCBFlushResult {
                success: false,
                semaphores_submitted: false
            }
        );
    }

    #[test]
    fn characterize_flags_validation() {
        assert_eq!(characterize_flags(false, false), None);
        assert_eq!(characterize_flags(true, true), None);
        let flags = characterize_flags(true, false).expect("valid characterize");
        assert!(!flags.textureable);
        assert!(!flags.mipmapped);
        assert!(!flags.uses_gl_fbo0);
        assert!(!flags.vk_rt_supports_input_attachment);
        assert!(flags.vulkan_secondary_cb_compatible);
    }

    #[test]
    fn is_compatible_checks_every_condition() {
        let base = valid_compat_input();
        assert!(is_compatible(&base));

        // Exact cache limit match is allowed (<=)
        let mut exact_cache = base;
        exact_cache.char_cache_max_resource_bytes = exact_cache.device_max_resource_bytes;
        assert!(is_compatible(&exact_cache));

        // Each single failure makes it incompatible:
        let mutations: Vec<Box<dyn Fn(&mut VkSecondaryCBCompatInput)>> = vec![
            Box::new(|x| x.has_direct_context = false),
            Box::new(|x| x.char_is_valid = false),
            Box::new(|x| x.char_vk_secondary_cb_compatible = false),
            Box::new(|x| x.char_is_textureable = true),
            Box::new(|x| x.char_uses_gl_fbo0 = true),
            Box::new(|x| x.device_is_unknown_color_type = true),
            Box::new(|x| x.char_has_context_info = false),
            Box::new(|x| x.char_context_matches = false),
            Box::new(|x| x.char_cache_max_resource_bytes = x.device_max_resource_bytes + 1),
            Box::new(|x| x.char_origin = 1),
            Box::new(|x| x.backend_format_matches = false),
            Box::new(|x| x.char_width = 641),
            Box::new(|x| x.char_height = 481),
            Box::new(|x| x.char_color_type = 5),
            Box::new(|x| x.char_sample_count = 4),
            Box::new(|x| x.color_space_equals = false),
            Box::new(|x| x.char_is_protected = true),
            Box::new(|x| x.surface_props_equals = false),
        ];

        for (idx, mutate) in mutations.iter().enumerate() {
            let mut m = base;
            mutate(&mut m);
            assert!(!is_compatible(&m), "mutation {idx} should fail compatibility");
        }
    }

    #[test]
    fn draw_preconditions() {
        assert!(can_draw_ddl(true, true, true));
        assert!(!can_draw_ddl(false, true, true));
        assert!(!can_draw_ddl(true, false, true));
        assert!(!can_draw_ddl(true, true, false));
    }
}
