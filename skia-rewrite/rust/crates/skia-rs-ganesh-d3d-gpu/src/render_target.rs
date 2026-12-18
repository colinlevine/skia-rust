//! Render target wrapping, program-desc key generation, memory sizing,
//! and UTF-16 debug label formatting (`GrD3DRenderTarget.cpp`).

use skia_rs_ganesh_d3d_core::types::utf8_bytes_to_utf16;

/// Plan produced for `GrD3DRenderTarget::MakeWrappedRenderTarget`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WrappedRenderTargetPlan {
    pub is_valid: bool,
    pub needs_msaa_surface: bool,
    pub msaa_clear_color: [f32; 4],
}

/// Validates and plans `GrD3DRenderTarget::MakeWrappedRenderTarget`.
pub const fn plan_wrapped_render_target(
    sample_cnt: i32,
    wrapped_texture_sample_cnt: i32,
) -> WrappedRenderTargetPlan {
    if sample_cnt < 1 || wrapped_texture_sample_cnt < 1 {
        return WrappedRenderTargetPlan {
            is_valid: false,
            needs_msaa_surface: false,
            msaa_clear_color: [0.0; 4],
        };
    }
    if sample_cnt != wrapped_texture_sample_cnt && wrapped_texture_sample_cnt != 1 {
        return WrappedRenderTargetPlan {
            is_valid: false,
            needs_msaa_surface: false,
            msaa_clear_color: [0.0; 4],
        };
    }
    let needs_msaa = sample_cnt != wrapped_texture_sample_cnt;
    WrappedRenderTargetPlan {
        is_valid: true,
        needs_msaa_surface: needs_msaa,
        // For wrapped MSAA surface upstream assumes clear to opaque white.
        msaa_clear_color: [1.0, 1.0, 1.0, 1.0],
    }
}

/// Generates the 4 32-bit key words added by `GrD3DRenderTarget::genKey`.
pub const fn gen_render_target_key(
    dxgi_format: u32,
    num_samples: u32,
    stencil_dxgi_format: u32,
    sample_quality_pattern: u32,
) -> [u32; 4] {
    [
        dxgi_format,
        num_samples,
        stencil_dxgi_format,
        sample_quality_pattern,
    ]
}

/// Computes the effective color sample count for `GrD3DRenderTarget::onGpuMemorySize`.
/// If `num_samples > 1`, adds 1 to account for the resolved image.
pub const fn compute_rt_memory_samples(num_samples: i32) -> i32 {
    if num_samples > 1 {
        num_samples + 1
    } else {
        num_samples
    }
}

/// Formats UTF-16 debug label(s) for `GrD3DRenderTarget::onSetLabel`.
///
/// - When `has_msaa == true`: returns `(L"_Skia_MSAA_<label>", L"_Skia_Resolve_<label>")`.
/// - When `has_msaa == false`: returns `(L"_Skia_<label>", empty)`.
pub fn format_render_target_labels_utf16(
    label_utf8: &[u8],
    has_msaa: bool,
) -> (Vec<u16>, Vec<u16>) {
    if label_utf8.is_empty() {
        return (Vec::new(), Vec::new());
    }
    let suffix = utf8_bytes_to_utf16(label_utf8);
    if has_msaa {
        let mut msaa: Vec<u16> = "_Skia_MSAA_".encode_utf16().collect();
        msaa.extend_from_slice(&suffix);
        let mut resolve: Vec<u16> = "_Skia_Resolve_".encode_utf16().collect();
        resolve.extend_from_slice(&suffix);
        (msaa, resolve)
    } else {
        let mut primary: Vec<u16> = "_Skia_".encode_utf16().collect();
        primary.extend_from_slice(&suffix);
        (primary, Vec::new())
    }
}
