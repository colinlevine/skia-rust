//! Safe Rust port of `GrContext_Base.cpp`, `GrContextThreadSafeProxy.cpp`,
//! `GrImageContext.cpp`, `GrRecordingContext.cpp`, `GrRecordingContextPriv.cpp`,
//! `GrDirectContext.cpp`, and `GrDirectContextPriv.cpp`.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU32, Ordering};

/// Sentinel invalid ID (`SK_InvalidGenID` / `SK_InvalidUniqueID` == 0).
pub const SK_INVALID_ID: u32 = 0;

/// Atomic counter for `GrContextThreadSafeProxy` context IDs.
static NEXT_THREAD_SAFE_PROXY_ID: AtomicU32 = AtomicU32::new(1);

/// Atomic counter for `GrDirectContext::DirectContextID`.
static NEXT_DIRECT_CONTEXT_ID: AtomicU32 = AtomicU32::new(1);

/// Generates the next non-zero context ID for `GrContextThreadSafeProxy`.
pub fn next_thread_safe_proxy_id() -> u32 {
    loop {
        let id = NEXT_THREAD_SAFE_PROXY_ID.fetch_add(1, Ordering::Relaxed);
        if id != SK_INVALID_ID {
            return id;
        }
    }
}

/// Generates the next non-zero ID for `GrDirectContext::DirectContextID::Next()`.
pub fn next_direct_context_id() -> u32 {
    loop {
        let id = NEXT_DIRECT_CONTEXT_ID.fetch_add(1, Ordering::Relaxed);
        if id != SK_INVALID_ID {
            return id;
        }
    }
}

/// Mirror of `GrBackendApi` enum discriminants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum BackendApi {
    OpenGL = 0,
    Vulkan = 1,
    Metal = 2,
    Direct3D = 3,
    Mock = 4,
    Unsupported = 5,
}

impl BackendApi {
    pub const fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::OpenGL,
            1 => Self::Vulkan,
            2 => Self::Metal,
            3 => Self::Direct3D,
            4 => Self::Mock,
            _ => Self::Unsupported,
        }
    }
}

/// Mirror of `GrContextOptions::Enable`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum ContextEnable {
    No = 0,
    Yes = 1,
    Default = 2,
}

impl ContextEnable {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            0 => Self::No,
            1 => Self::Yes,
            _ => Self::Default,
        }
    }
}

/// Bitmask for `GpuPathRenderers::kSmall` (`1 << 7`).
pub const GPU_PATH_RENDERERS_SMALL: u32 = 1 << 7;

/// Mirror of `SkAlphaType` discriminants needed by `GrRecordingContextPriv`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum AlphaType {
    Unknown = 0,
    Opaque = 1,
    Premul = 2,
    Unpremul = 3,
}

impl AlphaType {
    pub const fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::Opaque,
            2 => Self::Premul,
            3 => Self::Unpremul,
            _ => Self::Unknown,
        }
    }

    pub const fn is_premul_or_opaque(self) -> bool {
        matches!(self, Self::Premul | Self::Opaque)
    }
}

/// Inputs for the first validation phase of `GrContextThreadSafeProxy::createCharacterization`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharacterizationPreCheckInput {
    pub backend_format_valid: bool,
    pub format_backend: BackendApi,
    pub width: i32,
    pub height: i32,
    pub max_render_target_size: i32,
    pub mipmap_support: bool,
    pub requested_mipmapped: bool,
    pub will_use_gl_fbo0: bool,
    pub is_textureable: bool,
    pub vk_rt_supports_input_attachment: bool,
    pub for_vulkan_secondary_cb: bool,
}

/// Result of pre-caps validation in `createCharacterization`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CharacterizationPreCheckResult {
    pub valid: bool,
    pub effective_mipmapped: bool,
}

/// Runs all format/backend/bounds checks of `GrContextThreadSafeProxy::createCharacterization`
/// before querying per-format caps methods.
pub const fn precheck_characterization(
    inp: CharacterizationPreCheckInput,
) -> CharacterizationPreCheckResult {
    if !inp.backend_format_valid {
        return CharacterizationPreCheckResult {
            valid: false,
            effective_mipmapped: false,
        };
    }

    if !matches!(inp.format_backend, BackendApi::OpenGL) && inp.will_use_gl_fbo0 {
        return CharacterizationPreCheckResult {
            valid: false,
            effective_mipmapped: false,
        };
    }

    if !matches!(inp.format_backend, BackendApi::Vulkan)
        && (inp.vk_rt_supports_input_attachment || inp.for_vulkan_secondary_cb)
    {
        return CharacterizationPreCheckResult {
            valid: false,
            effective_mipmapped: false,
        };
    }

    let effective_mipmapped = if inp.mipmap_support {
        inp.requested_mipmapped
    } else {
        false
    };

    if inp.width < 1
        || inp.width > inp.max_render_target_size
        || inp.height < 1
        || inp.height > inp.max_render_target_size
    {
        return CharacterizationPreCheckResult {
            valid: false,
            effective_mipmapped,
        };
    }

    if inp.will_use_gl_fbo0 && inp.is_textureable {
        return CharacterizationPreCheckResult {
            valid: false,
            effective_mipmapped,
        };
    }

    CharacterizationPreCheckResult {
        valid: true,
        effective_mipmapped,
    }
}

/// Post-caps validation of `GrContextThreadSafeProxy::createCharacterization`.
pub const fn postcheck_characterization(
    color_type_and_format_compatible: bool,
    format_renderable: bool,
    resolved_sample_cnt: i32,
    is_textureable: bool,
    format_texturable: bool,
    is_vulkan_backend: bool,
    vulkan_characterization_valid: bool,
) -> bool {
    if !color_type_and_format_compatible || !format_renderable || resolved_sample_cnt == 0 {
        return false;
    }
    if is_textureable && !format_texturable {
        return false;
    }
    if is_vulkan_backend && !vulkan_characterization_valid {
        return false;
    }
    true
}

/// Solved `GrRecordingContext::init()` configuration for `GrDrawingManager`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordingContextInitConfig {
    pub gpu_path_renderers_mask: u32,
    pub reduce_ops_task_splitting: bool,
}

/// Computes `PathRendererChain::Options::fGpuPathRenderers` and `reduceOpsTaskSplitting`
/// matching `GrRecordingContext::init()`.
pub const fn solve_recording_context_init(
    initial_gpu_path_renderers: u32,
    disable_distance_field_paths: bool,
    caps_avoid_reordering_render_tasks: bool,
    opt_reduce_ops_task_splitting: ContextEnable,
) -> RecordingContextInitConfig {
    let gpu_path_renderers_mask = if disable_distance_field_paths {
        initial_gpu_path_renderers & !GPU_PATH_RENDERERS_SMALL
    } else {
        initial_gpu_path_renderers
    };

    let reduce_ops_task_splitting = if caps_avoid_reordering_render_tasks {
        false
    } else {
        match opt_reduce_ops_task_splitting {
            ContextEnable::Yes => true,
            ContextEnable::No => false,
            ContextEnable::Default => true,
        }
    };

    RecordingContextInitConfig {
        gpu_path_renderers_mask,
        reduce_ops_task_splitting,
    }
}

/// Formats `GrRecordingContext::Stats::dump()`.
pub fn format_recording_context_stats(
    num_path_masks_generated: i32,
    num_path_mask_cache_hits: i32,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Num Path Masks Generated: {}", num_path_masks_generated);
    let _ = writeln!(out, "Num Path Mask Cache Hits: {}", num_path_mask_cache_hits);
    out
}

/// Formats `GrRecordingContext::DMSAAStats::dump()`.
pub fn format_dmsaa_stats_dump(
    num_render_passes: i32,
    num_multisample_render_passes: i32,
    triggers: &[(&str, i32)],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "DMSAA Render Passes: {}", num_render_passes);
    let _ = writeln!(
        out,
        "DMSAA Multisample Render Passes: {}",
        num_multisample_render_passes
    );
    if !triggers.is_empty() {
        out.push_str("DMSAA Triggers:\n");
        for (name, count) in triggers {
            let _ = writeln!(out, "    {}: {}", name, count);
        }
    }
    out
}

/// SurfaceContext kind selected by `GrRecordingContextPriv::makeSC()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum SurfaceContextKind {
    None = 0,
    SurfaceContext = 1,
    SurfaceFillContext = 2,
    SurfaceDrawContext = 3,
}

/// Plans which `SurfaceContext` subclass to create in `GrRecordingContextPriv::makeSC`.
pub const fn plan_make_sc(
    abandoned: bool,
    is_render_target_proxy: bool,
    alpha_type: AlphaType,
) -> SurfaceContextKind {
    if abandoned {
        return SurfaceContextKind::None;
    }
    if !is_render_target_proxy {
        SurfaceContextKind::SurfaceContext
    } else if alpha_type.is_premul_or_opaque() {
        SurfaceContextKind::SurfaceDrawContext
    } else {
        SurfaceContextKind::SurfaceFillContext
    }
}

/// Whether `GrRecordingContextPriv::makeSFC*` delegates directly to `SurfaceDrawContext`.
pub const fn sfc_uses_draw_context(alpha_type: AlphaType) -> bool {
    alpha_type.is_premul_or_opaque()
}

/// Computes `GrDrawOpAtlas::AllowMultitexturing` in `GrDirectContext::init()`.
pub const fn allow_glyph_atlas_multitexturing(
    option_allow_multiple: ContextEnable,
    float_is_32_bits: bool,
    integer_support: bool,
) -> bool {
    if matches!(option_allow_multiple, ContextEnable::No) {
        return false;
    }
    float_is_32_bits || integer_support
}

/// Guard condition for `GrDirectContext::deleteBackendTexture`.
pub const fn should_delete_backend_texture(
    abandoned: bool,
    backend: BackendApi,
    backend_tex_valid: bool,
) -> bool {
    if !backend_tex_valid {
        return false;
    }
    if abandoned && !matches!(backend, BackendApi::Vulkan) {
        return false;
    }
    true
}

/// Guard condition for `GrDirectContext::resetGLTextureBindings`.
pub const fn should_reset_gl_texture_bindings(abandoned: bool, backend: BackendApi) -> bool {
    !abandoned && matches!(backend, BackendApi::OpenGL)
}

/// Guard condition for `GrDirectContext::syncAllOutstandingGpuWork`.
pub const fn should_sync_outstanding_gpu_work(
    has_gpu: bool,
    abandoned: bool,
    should_execute_while_abandoned: bool,
) -> bool {
    has_gpu && (!abandoned || should_execute_while_abandoned)
}

/// Validates mip level count for `GrDirectContext::updateBackendTexture(pixmaps)`.
pub const fn validate_update_backend_texture_levels(
    has_src_data: bool,
    num_levels: i32,
    has_mipmaps: bool,
    computed_mip_level_count: i32,
) -> bool {
    if !has_src_data || num_levels <= 0 {
        return false;
    }
    let expected = if has_mipmaps {
        computed_mip_level_count + 1
    } else {
        1
    };
    num_levels == expected
}

/// Plan for `GrDirectContextPriv::CallFlushInfoFailureProcs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlushFailureProcsPlan {
    pub call_submitted_proc_false: bool,
    pub call_finished_with_stats_proc: bool,
    pub call_finished_proc: bool,
}

/// Plans which callbacks `GrDirectContextPriv::CallFlushInfoFailureProcs` invokes.
pub const fn plan_flush_info_failure_procs(
    has_submitted_proc: bool,
    has_finished_with_stats_proc: bool,
    has_finished_proc: bool,
) -> FlushFailureProcsPlan {
    FlushFailureProcsPlan {
        call_submitted_proc_false: has_submitted_proc,
        call_finished_with_stats_proc: has_finished_with_stats_proc,
        call_finished_proc: !has_finished_with_stats_proc && has_finished_proc,
    }
}

/// Dimension of the PM<->UPM round-trip verification test texture (`GrDirectContextPriv.cpp`).
pub const PM_UPM_TEST_SIZE: usize = 256;

/// Exact SkSL source for `ToPremul` in `GrDirectContextPriv.cpp`.
pub const TO_PREMUL_SKSL: &str = "half4 main(half4 halfColor) {\
float4 color = float4(halfColor);\
color = floor(color * 255 + 0.5) / 255;\
color.rgb = floor(color.rgb * color.a * 255 + 0.5) / 255;\
return color;\
}";

/// Exact SkSL source for `ToUnpremul` in `GrDirectContextPriv.cpp`.
pub const TO_UNPREMUL_SKSL: &str = "half4 main(half4 halfColor) {\
float4 color = float4(halfColor);\
color = floor(color * 255 + 0.5) / 255;\
color.rgb = color.a <= 0 ? half3(0) : floor(color.rgb / color.a * 255 + 0.5) / 255;\
return color;\
}";

/// Fills a 256x256 RGBA8888 buffer with every possible premultiplied `(alpha, rgb)` pair
/// matching `test_for_preserving_PM_conversions()` in `GrDirectContextPriv.cpp`.
pub fn fill_pm_upm_test_pattern(dst: &mut [u32]) {
    let expected = PM_UPM_TEST_SIZE * PM_UPM_TEST_SIZE;
    if dst.len() < expected {
        return;
    }
    for y in 0..PM_UPM_TEST_SIZE {
        for x in 0..PM_UPM_TEST_SIZE {
            let c = x.min(y) as u8;
            let a = y as u8;
            // Little-endian byte order matching `uint8_t color[4] = {c, c, c, a}`.
            dst[PM_UPM_TEST_SIZE * y + x] = u32::from_ne_bytes([c, c, c, a]);
        }
    }
}

/// Verifies the lower-triangle (`0 <= y < 256`, `0 <= x <= y`) round-trip equality of
/// `first_read` and `second_read` matching `test_for_preserving_PM_conversions()`.
pub fn verify_pm_upm_round_trip(first_read: &[u32], second_read: &[u32]) -> bool {
    let expected = PM_UPM_TEST_SIZE * PM_UPM_TEST_SIZE;
    if first_read.len() < expected || second_read.len() < expected {
        return false;
    }
    for y in 0..PM_UPM_TEST_SIZE {
        for x in 0..=y {
            let idx = PM_UPM_TEST_SIZE * y + x;
            if first_read[idx] != second_read[idx] {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_ids_nonzero() {
        let a = next_thread_safe_proxy_id();
        let b = next_thread_safe_proxy_id();
        assert_ne!(a, 0);
        assert_ne!(b, 0);
        assert_ne!(a, b);

        let c = next_direct_context_id();
        let d = next_direct_context_id();
        assert_ne!(c, 0);
        assert_ne!(d, 0);
        assert_ne!(c, d);
    }

    #[test]
    fn characterization_validation_rules() {
        let base = CharacterizationPreCheckInput {
            backend_format_valid: true,
            format_backend: BackendApi::OpenGL,
            width: 64,
            height: 64,
            max_render_target_size: 4096,
            mipmap_support: false,
            requested_mipmapped: true,
            will_use_gl_fbo0: true,
            is_textureable: false,
            vk_rt_supports_input_attachment: false,
            for_vulkan_secondary_cb: false,
        };
        let r = precheck_characterization(base);
        assert!(r.valid);
        assert!(!r.effective_mipmapped); // downgraded due to !mipmap_support

        // GL FBO0 rejected on Vulkan
        let bad_fbo0 = CharacterizationPreCheckInput {
            format_backend: BackendApi::Vulkan,
            ..base
        };
        assert!(!precheck_characterization(bad_fbo0).valid);

        // GL FBO0 + textureable rejected
        let bad_combo = CharacterizationPreCheckInput {
            is_textureable: true,
            ..base
        };
        assert!(!precheck_characterization(bad_combo).valid);

        // Vulkan input attachment rejected on OpenGL
        let bad_vk = CharacterizationPreCheckInput {
            will_use_gl_fbo0: false,
            vk_rt_supports_input_attachment: true,
            ..base
        };
        assert!(!precheck_characterization(bad_vk).valid);
    }

    #[test]
    fn recording_context_init_solver() {
        let cfg = solve_recording_context_init(0x1FF, true, false, ContextEnable::Default);
        assert_eq!(cfg.gpu_path_renderers_mask, 0x1FF & !(1 << 7));
        assert!(cfg.reduce_ops_task_splitting);

        let cfg_avoid = solve_recording_context_init(0x1FF, false, true, ContextEnable::Yes);
        assert!(!cfg_avoid.reduce_ops_task_splitting);

        let cfg_no = solve_recording_context_init(0x1FF, false, false, ContextEnable::No);
        assert!(!cfg_no.reduce_ops_task_splitting);
    }

    #[test]
    fn direct_context_guards() {
        assert!(allow_glyph_atlas_multitexturing(ContextEnable::Default, true, false));
        assert!(!allow_glyph_atlas_multitexturing(ContextEnable::Default, false, false));
        assert!(!allow_glyph_atlas_multitexturing(ContextEnable::No, true, true));

        // Vulkan deletes backend textures even when abandoned; OpenGL does not.
        assert!(should_delete_backend_texture(true, BackendApi::Vulkan, true));
        assert!(!should_delete_backend_texture(true, BackendApi::OpenGL, true));
        assert!(!should_delete_backend_texture(false, BackendApi::Vulkan, false));

        assert!(validate_update_backend_texture_levels(true, 1, false, 0));
        assert!(!validate_update_backend_texture_levels(true, 2, false, 0));
        assert!(validate_update_backend_texture_levels(true, 5, true, 4));
    }

    #[test]
    fn pm_upm_test_pattern_and_verification() {
        let mut buf = vec![0u32; PM_UPM_TEST_SIZE * PM_UPM_TEST_SIZE];
        fill_pm_upm_test_pattern(&mut buf);

        // At (x=10, y=20): rgb=10, a=20
        let p = buf[20 * 256 + 10].to_ne_bytes();
        assert_eq!(p, [10, 10, 10, 20]);
        // At (x=50, y=20): rgb=min(50,20)=20, a=20
        let p2 = buf[20 * 256 + 50].to_ne_bytes();
        assert_eq!(p2, [20, 20, 20, 20]);

        let mut second = buf.clone();
        assert!(verify_pm_upm_round_trip(&buf, &second));

        // Mutating upper triangle (x > y) is ignored by the verifier (matches Skia's x <= y).
        second[10 * 256 + 20] ^= 1;
        assert!(verify_pm_upm_round_trip(&buf, &second));

        // Mutating lower triangle (x <= y) fails verification.
        second[20 * 256 + 10] ^= 1;
        assert!(!verify_pm_upm_round_trip(&buf, &second));
    }

    #[test]
    fn flush_failure_procs_plan_priority() {
        let p = plan_flush_info_failure_procs(true, true, true);
        assert!(p.call_submitted_proc_false);
        assert!(p.call_finished_with_stats_proc);
        assert!(!p.call_finished_proc); // stats proc suppresses finished proc

        let p2 = plan_flush_info_failure_procs(false, false, true);
        assert!(!p2.call_submitted_proc_false);
        assert!(!p2.call_finished_with_stats_proc);
        assert!(p2.call_finished_proc);
    }
}
