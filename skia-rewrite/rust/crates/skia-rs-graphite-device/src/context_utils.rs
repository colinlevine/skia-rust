//! Safe Rust port of `src/gpu/graphite/ContextUtils.cpp`.

use skia_rs_geometry::IRect;
use skia_rs_gpu_shared::blend::BlendMode;
use skia_rs_gpu_shared::blend_formula::{get_blend_formula, get_lcd_blend_formula};
use skia_rs_graphite_core::texture_format::{texture_format_auto_clamps, TextureFormat};
use skia_rs_graphite_core::types::BackendApi;

/// Matches `skgpu::graphite::Coverage` (`src/gpu/graphite/Renderer.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Coverage {
    None = 0,
    SingleChannel = 1,
    Lcd = 2,
}

impl Coverage {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::None),
            1 => Some(Self::SingleChannel),
            2 => Some(Self::Lcd),
            _ => None,
        }
    }
}

/// Matches `skgpu::graphite::DstReadStrategy` (`src/gpu/graphite/ResourceTypes.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DstReadStrategy {
    NoneRequired = 0,
    TextureCopy = 1,
    TextureSample = 2,
    ReadFromInput = 3,
    FramebufferFetch = 4,
}

impl DstReadStrategy {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::NoneRequired),
            1 => Some(Self::TextureCopy),
            2 => Some(Self::TextureSample),
            3 => Some(Self::ReadFromInput),
            4 => Some(Self::FramebufferFetch),
            _ => None,
        }
    }
}

/// Matches `ComputeStep::ResourceType` (`src/gpu/graphite/compute/ComputeStep.h`).
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ComputeResourceType {
    UniformBuffer = 0,
    StorageBuffer = 1,
    ReadOnlyStorageBuffer = 2,
    IndirectBuffer = 3,
    WriteOnlyStorageTexture = 4,
    ReadOnlyTexture = 5,
    SampledTexture = 6,
}

impl ComputeResourceType {
    #[inline]
    pub const fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::UniformBuffer),
            1 => Some(Self::StorageBuffer),
            2 => Some(Self::ReadOnlyStorageBuffer),
            3 => Some(Self::IndirectBuffer),
            4 => Some(Self::WriteOnlyStorageTexture),
            5 => Some(Self::ReadOnlyTexture),
            6 => Some(Self::SampledTexture),
            _ => None,
        }
    }
}

/// Exact port of `CanUseHardwareBlending` in `src/gpu/graphite/ContextUtils.cpp`.
pub fn can_use_hardware_blending(
    dst_read_strategy: DstReadStrategy,
    supports_hardware_advanced_blending: bool,
    dual_source_blending_support: bool,
    target_format: TextureFormat,
    bm: BlendMode,
    coverage: Coverage,
) -> bool {
    const LAST_COEFF_MODE: BlendMode = BlendMode::Screen;
    let has_coverage = coverage != Coverage::None;
    let dst_is_fast = dst_read_strategy != DstReadStrategy::TextureCopy;

    if (coverage == Coverage::Lcd && bm != BlendMode::SrcOver)
        || (bm == BlendMode::Plus && (dst_is_fast || !texture_format_auto_clamps(target_format)))
        || (bm > LAST_COEFF_MODE && !supports_hardware_advanced_blending)
        || (bm <= LAST_COEFF_MODE
            && (if coverage == Coverage::Lcd {
                get_lcd_blend_formula(bm).has_secondary_output()
            } else {
                get_blend_formula(false, has_coverage, bm).has_secondary_output()
            })
            && !dual_source_blending_support)
    {
        return false;
    }
    true
}

/// Exact port of `CollectIntrinsicUniforms` in `src/gpu/graphite/ContextUtils.cpp`.
/// Returns `(viewport_uniform, dst_read_bounds_uniform)`.
pub fn collect_intrinsic_uniforms(
    ndc_y_axis_points_down: bool,
    viewport: IRect,
    dst_read_bounds: IRect,
) -> ([f32; 4], [f32; 4]) {
    let vp_w = viewport.width();
    let vp_h = viewport.height();
    let inv_two_w = 2.0f32 / (vp_w as f32);
    let mut inv_two_h = 2.0f32 / (vp_h as f32);
    if !ndc_y_axis_points_down {
        inv_two_h *= -1.0f32;
    }
    let vp_uniform = [viewport.left as f32, viewport.top as f32, inv_two_w, inv_two_h];

    let dst_w = dst_read_bounds.width();
    let dst_h = dst_read_bounds.height();
    let dst_uniform = [
        dst_read_bounds.left as f32,
        dst_read_bounds.top as f32,
        if dst_w != 0 { 1.0f32 / (dst_w as f32) } else { 0.0f32 },
        if dst_h != 0 { 1.0f32 / (dst_h as f32) } else { 0.0f32 },
    ];
    (vp_uniform, dst_uniform)
}

/// Exact port of `EmitSamplerLayout` in `src/gpu/graphite/ContextUtils.cpp`.
pub fn emit_sampler_layout(
    separate_texture_and_sampler_binding: bool,
    texture_sampler_set_idx: i32,
    binding: &mut i32,
) -> String {
    if separate_texture_and_sampler_binding {
        let sampler_index = *binding;
        *binding += 1;
        let texture_index = *binding;
        *binding += 1;
        format!(
            "layout(webgpu, set={}, sampler={}, texture={})",
            texture_sampler_set_idx, sampler_index, texture_index
        )
    } else {
        let sampler_index = *binding;
        *binding += 1;
        format!(
            "layout(set={}, binding={})",
            texture_sampler_set_idx, sampler_index
        )
    }
}

/// Exact port of `GetPipelineLabel` in `src/gpu/graphite/ContextUtils.cpp`.
pub fn get_pipeline_label(
    render_pass_label: &str,
    render_step_name: &str,
    paint_id_str: &str,
) -> String {
    let mut label = String::with_capacity(
        render_pass_label.len() + render_step_name.len() + paint_id_str.len() + 6,
    );
    label.push_str(render_pass_label);
    label.push_str(" + ");
    label.push_str(render_step_name);
    label.push_str(" + ");
    label.push_str(paint_id_str);
    label
}

/// Resource declaration descriptor passed to [`build_compute_sksl`].
#[derive(Clone, Debug)]
pub struct ComputeResourceDecl<'a> {
    pub resource_type: ComputeResourceType,
    pub sksl: &'a str,
}

/// Exact port of `BuildComputeSkSL` in `src/gpu/graphite/ContextUtils.cpp`.
pub fn build_compute_sksl(
    local_size_x: u32,
    local_size_y: u32,
    local_size_z: u32,
    resources: &[ComputeResourceDecl<'_>],
    compute_sksl: &str,
    separate_texture_and_sampler_binding: bool,
    compute_uses_distinct_idx_ranges_for_textures: bool,
    backend: BackendApi,
) -> String {
    let mut sksl = format!(
        "layout(local_size_x={}, local_size_y={}, local_size_z={}) in;\n",
        local_size_x, local_size_y, local_size_z
    );

    let mut index: i32 = 0;
    let mut tex_idx: i32 = 0;

    for r in resources {
        match r.resource_type {
            ComputeResourceType::UniformBuffer => {
                sksl.push_str(&format!("layout(binding={}) uniform ", index));
                index += 1;
                sksl.push_str(r.sksl);
            }
            ComputeResourceType::StorageBuffer | ComputeResourceType::IndirectBuffer => {
                sksl.push_str(&format!("layout(binding={}) buffer ", index));
                index += 1;
                sksl.push_str(r.sksl);
            }
            ComputeResourceType::ReadOnlyStorageBuffer => {
                sksl.push_str(&format!("layout(binding={}) readonly buffer ", index));
                index += 1;
                sksl.push_str(r.sksl);
            }
            ComputeResourceType::WriteOnlyStorageTexture => {
                let b = if compute_uses_distinct_idx_ranges_for_textures {
                    let v = tex_idx;
                    tex_idx += 1;
                    v
                } else {
                    let v = index;
                    index += 1;
                    v
                };
                sksl.push_str(&format!("layout(binding={}, rgba8) writeonly texture2D ", b));
                sksl.push_str(r.sksl);
            }
            ComputeResourceType::ReadOnlyTexture => {
                let b = if compute_uses_distinct_idx_ranges_for_textures {
                    let v = tex_idx;
                    tex_idx += 1;
                    v
                } else {
                    let v = index;
                    index += 1;
                    v
                };
                sksl.push_str(&format!("layout(binding={}) readonly texture2D ", b));
                sksl.push_str(r.sksl);
            }
            ComputeResourceType::SampledTexture => {
                if backend == BackendApi::Metal {
                    debug_assert!(!separate_texture_and_sampler_binding);
                    let b = if compute_uses_distinct_idx_ranges_for_textures {
                        let v = tex_idx;
                        tex_idx += 1;
                        v
                    } else {
                        let v = index;
                        index += 1;
                        v
                    };
                    sksl.push_str(&format!("layout(metal, binding={}) ", b));
                } else if backend == BackendApi::Dawn {
                    debug_assert!(
                        separate_texture_and_sampler_binding
                            && !compute_uses_distinct_idx_ranges_for_textures
                    );
                    sksl.push_str(&format!(
                        "layout(webgpu, sampler={}, texture={}) ",
                        index,
                        index + 1
                    ));
                    index += 2;
                } else {
                    debug_assert!(
                        !separate_texture_and_sampler_binding
                            && !compute_uses_distinct_idx_ranges_for_textures
                    );
                    sksl.push_str(&format!("layout(binding={}) ", index));
                    index += 1;
                }
                sksl.push_str("sampler2D ");
                sksl.push_str(r.sksl);
            }
        }
        sksl.push_str(";\n");
    }

    sksl.push_str(compute_sksl);
    sksl
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hw_blending_rules() {
        // Simple SrcOver with single-channel coverage works without dual-source blending
        assert!(can_use_hardware_blending(
            DstReadStrategy::TextureCopy,
            false,
            false,
            TextureFormat::RGBA8,
            BlendMode::SrcOver,
            Coverage::SingleChannel,
        ));
        // LCD coverage with non-SrcOver is rejected
        assert!(!can_use_hardware_blending(
            DstReadStrategy::TextureCopy,
            true,
            true,
            TextureFormat::RGBA8,
            BlendMode::Src,
            Coverage::Lcd,
        ));
        // LCD coverage with SrcOver requires dual-source blending
        assert!(!can_use_hardware_blending(
            DstReadStrategy::TextureCopy,
            false,
            false,
            TextureFormat::RGBA8,
            BlendMode::SrcOver,
            Coverage::Lcd,
        ));
        assert!(can_use_hardware_blending(
            DstReadStrategy::TextureCopy,
            false,
            true,
            TextureFormat::RGBA8,
            BlendMode::SrcOver,
            Coverage::Lcd,
        ));
        // Plus with fast dst read prefers shader blending
        assert!(!can_use_hardware_blending(
            DstReadStrategy::FramebufferFetch,
            true,
            true,
            TextureFormat::RGBA8,
            BlendMode::Plus,
            Coverage::SingleChannel,
        ));
        // Plus with TextureCopy and auto-clamping RGBA8 allows HW blending
        assert!(can_use_hardware_blending(
            DstReadStrategy::TextureCopy,
            false,
            false,
            TextureFormat::RGBA8,
            BlendMode::Plus,
            Coverage::SingleChannel,
        ));
        // Plus with floating point (non-auto-clamping) rejects HW blending
        assert!(!can_use_hardware_blending(
            DstReadStrategy::TextureCopy,
            false,
            false,
            TextureFormat::RGBA16F,
            BlendMode::Plus,
            Coverage::SingleChannel,
        ));
        // Advanced blend mode depends on hardware advanced blending support
        assert!(!can_use_hardware_blending(
            DstReadStrategy::TextureCopy,
            false,
            true,
            TextureFormat::RGBA8,
            BlendMode::Multiply,
            Coverage::None,
        ));
        assert!(can_use_hardware_blending(
            DstReadStrategy::TextureCopy,
            true,
            true,
            TextureFormat::RGBA8,
            BlendMode::Multiply,
            Coverage::None,
        ));
    }

    #[test]
    fn intrinsic_uniforms_y_down_and_y_up() {
        let vp = IRect::from_ltrb(10, 20, 110, 220); // 100x200
        let dst = IRect::from_ltrb(0, 0, 50, 40);
        let (vp_u, dst_u) = collect_intrinsic_uniforms(true, vp, dst);
        assert_eq!(vp_u, [10.0, 20.0, 0.02, 0.01]);
        assert_eq!(dst_u, [0.0, 0.0, 0.02, 0.025]);

        let (vp_u_up, dst_empty) = collect_intrinsic_uniforms(false, vp, IRect::from_ltrb(5, 6, 5, 6));
        assert_eq!(vp_u_up, [10.0, 20.0, 0.02, -0.01]);
        assert_eq!(dst_empty, [5.0, 6.0, 0.0, 0.0]);
    }

    #[test]
    fn sampler_layout_and_pipeline_label() {
        let mut binding = 0;
        assert_eq!(
            emit_sampler_layout(true, 1, &mut binding),
            "layout(webgpu, set=1, sampler=0, texture=1)"
        );
        assert_eq!(binding, 2);
        assert_eq!(
            emit_sampler_layout(false, 2, &mut binding),
            "layout(set=2, binding=2)"
        );
        assert_eq!(binding, 3);

        assert_eq!(
            get_pipeline_label("RP", "AnalyticRRect", "SolidColor"),
            "RP + AnalyticRRect + SolidColor"
        );
    }

    #[test]
    fn build_compute_sksl_dawn_and_vulkan() {
        let decls = [
            ComputeResourceDecl {
                resource_type: ComputeResourceType::UniformBuffer,
                sksl: "Config { int n; }",
            },
            ComputeResourceDecl {
                resource_type: ComputeResourceType::SampledTexture,
                sksl: "srcTex",
            },
            ComputeResourceDecl {
                resource_type: ComputeResourceType::WriteOnlyStorageTexture,
                sksl: "dstTex",
            },
        ];
        let dawn = build_compute_sksl(8, 8, 1, &decls, "void main() {}", true, false, BackendApi::Dawn);
        assert!(dawn.contains("layout(local_size_x=8, local_size_y=8, local_size_z=1) in;\n"));
        assert!(dawn.contains("layout(binding=0) uniform Config { int n; };\n"));
        assert!(dawn.contains("layout(webgpu, sampler=1, texture=2) sampler2D srcTex;\n"));
        assert!(dawn.contains("layout(binding=3, rgba8) writeonly texture2D dstTex;\n"));
        assert!(dawn.ends_with("void main() {}"));

        let vk = build_compute_sksl(16, 1, 1, &decls, "void main() {}", false, false, BackendApi::Vulkan);
        assert!(vk.contains("layout(binding=1) sampler2D srcTex;\n"));
        assert!(vk.contains("layout(binding=2, rgba8) writeonly texture2D dstTex;\n"));
    }
}
