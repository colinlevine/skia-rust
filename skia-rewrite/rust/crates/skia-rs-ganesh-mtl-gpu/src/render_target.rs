//! Safe Rust Metal render target framebuffer indexing and wrapping planner
//! (`GrMtlRenderTarget.mm`).

/// Number of orthogonal cached framebuffers: `(withResolve x withStencil)`.
pub const NUM_CACHED_FRAMEBUFFERS: usize = 4;

/// Maps `(has_resolve, has_stencil)` to a framebuffer cache index in `0..4`.
/// Mirrors `renderpass_features_to_index` in `GrMtlRenderTarget.mm`.
pub const fn renderpass_features_to_index(has_resolve: bool, has_stencil: bool) -> usize {
    let mut index = 0usize;
    if has_resolve {
        index += 1;
    }
    if has_stencil {
        index += 2;
    }
    index
}

/// Strategy for `GrMtlRenderTarget::MakeWrappedRenderTarget`.
#[repr(u32)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum WrappedRenderTargetMode {
    Invalid = 0,
    SingleSampled = 1,
    WrappedMsaa = 2,
    AllocateMsaaWithManualResolve = 3,
}

/// Complete plan for `GrMtlRenderTarget::MakeWrappedRenderTarget`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct WrappedRenderTargetPlan {
    pub mode: WrappedRenderTargetMode,
    pub requires_manual_msaa_resolve: bool,
    pub label_cstr: &'static [u8],
}

/// Plans wrapped render target creation matching `GrMtlRenderTarget::MakeWrappedRenderTarget`.
pub const fn plan_wrapped_render_target(
    sample_cnt: i32,
    texture_sample_count: i32,
    format_renderable: bool,
) -> WrappedRenderTargetPlan {
    if sample_cnt > 1 {
        if texture_sample_count == 1 {
            if !format_renderable {
                return WrappedRenderTargetPlan {
                    mode: WrappedRenderTargetMode::Invalid,
                    requires_manual_msaa_resolve: false,
                    label_cstr: b"\0",
                };
            }
            WrappedRenderTargetPlan {
                mode: WrappedRenderTargetMode::AllocateMsaaWithManualResolve,
                requires_manual_msaa_resolve: true,
                label_cstr: b"MakeWrappedRenderTargetWithOneTextureSampleCount\0",
            }
        } else {
            WrappedRenderTargetPlan {
                mode: WrappedRenderTargetMode::WrappedMsaa,
                requires_manual_msaa_resolve: false,
                label_cstr: b"MakeWrappedRenderTargetWithManySampleCount\0",
            }
        }
    } else {
        WrappedRenderTargetPlan {
            mode: WrappedRenderTargetMode::SingleSampled,
            requires_manual_msaa_resolve: false,
            label_cstr: b"MakeWrappedRenderTargetWithOneOrLessSampleCount\0",
        }
    }
}

/// Formats Metal texture debug labels for `GrMtlRenderTarget::onSetLabel`.
pub fn format_render_target_labels(label: &str, has_resolve: bool) -> (String, Option<String>) {
    if label.is_empty() {
        return (String::new(), None);
    }
    if has_resolve {
        (
            format!("_Skia_MSAA_{label}"),
            Some(format!("_Skia_Resolve_{label}")),
        )
    } else {
        (format!("_Skia_{label}"), None)
    }
}
