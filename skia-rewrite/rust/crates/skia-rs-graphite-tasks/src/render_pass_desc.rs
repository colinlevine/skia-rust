//! Safe Rust port of `src/gpu/graphite/RenderPassDesc.cpp` and `RenderPassDesc.h`.

use skia_rs_gpu_shared::swizzle::Swizzle;

use crate::types::{
    depth_stencil_flags, DstReadStrategy, LoadOp, SampleCount, StoreOp, TEXTURE_FORMAT_UNSUPPORTED,
};

/// Mirror of `skgpu::graphite::AttachmentDesc` (packed 4 bytes matching `sizeof(uint32_t)`).
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct AttachmentDesc {
    pub format: u8,
    pub load_op: LoadOp,
    pub store_op: StoreOp,
    pub sample_count: SampleCount,
}

impl Default for AttachmentDesc {
    #[inline]
    fn default() -> Self {
        Self {
            format: TEXTURE_FORMAT_UNSUPPORTED,
            load_op: LoadOp::Discard,
            store_op: StoreOp::Discard,
            sample_count: SampleCount::S1,
        }
    }
}

impl PartialEq for AttachmentDesc {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        if self.format == TEXTURE_FORMAT_UNSUPPORTED && other.format == TEXTURE_FORMAT_UNSUPPORTED {
            return true;
        }
        self.format == other.format
            && self.load_op == other.load_op
            && self.store_op == other.store_op
            && self.sample_count == other.sample_count
    }
}

impl Eq for AttachmentDesc {}

impl AttachmentDesc {
    /// Exact port of `AttachmentDesc::isCompatible(const TextureInfo&) const`.
    #[inline]
    pub const fn is_compatible(&self, view_format: u8, sample_count: SampleCount) -> bool {
        self.format == view_format && self.sample_count as u8 == sample_count as u8
    }

    /// Exact port of `AttachmentDesc::toString() const`.
    pub fn to_string_with_name(&self, format_name: &str) -> String {
        if self.format == TEXTURE_FORMAT_UNSUPPORTED {
            "{}".to_string()
        } else {
            format!(
                "{{f: {} x{}, ops: {}->{}}}",
                format_name,
                self.sample_count as u32,
                self.load_op.as_str(),
                self.store_op.as_str(),
            )
        }
    }
}

/// Inputs from `Caps` and `TextureInfo` needed to construct a `RenderPassDesc`.
#[derive(Copy, Clone, Debug)]
pub struct RenderPassMakeParams {
    pub color_format: u8,
    pub target_sample_count: SampleCount,
    pub compatible_msaa_sample_count: SampleCount,
    pub msaa_render_to_single_sampled: bool,
    pub avoid_depth_mode: bool,
    pub load_op: LoadOp,
    pub store_op: StoreOp,
    pub depth_stencil_flags: u32,
    pub clear_color: [f32; 4],
    pub requires_msaa: bool,
    pub write_swizzle: Swizzle,
    pub dst_read_strategy: DstReadStrategy,
}

/// Mirror of `skgpu::graphite::RenderPassDesc`.
#[derive(Copy, Clone, Debug)]
pub struct RenderPassDesc {
    pub color_attachment: AttachmentDesc,
    pub color_resolve_attachment: AttachmentDesc,
    pub depth_stencil_attachment: AttachmentDesc,
    pub write_swizzle: Swizzle,
    pub sample_count: SampleCount,
    pub dst_read_strategy: DstReadStrategy,
    pub clear_color: [f32; 4],
    pub clear_depth: f32,
    pub clear_stencil: u32,
}

impl Default for RenderPassDesc {
    #[inline]
    fn default() -> Self {
        Self {
            color_attachment: AttachmentDesc::default(),
            color_resolve_attachment: AttachmentDesc::default(),
            depth_stencil_attachment: AttachmentDesc::default(),
            write_swizzle: Swizzle::RGBA(),
            sample_count: SampleCount::S1,
            dst_read_strategy: DstReadStrategy::NoneRequired,
            clear_color: [0.0, 0.0, 0.0, 0.0],
            clear_depth: 0.0,
            clear_stencil: 0,
        }
    }
}

impl PartialEq for RenderPassDesc {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.write_swizzle == other.write_swizzle
            && self.clear_depth == other.clear_depth
            && self.clear_color == other.clear_color
            && self.color_attachment == other.color_attachment
            && self.color_resolve_attachment == other.color_resolve_attachment
            && self.depth_stencil_attachment == other.depth_stencil_attachment
            && self.dst_read_strategy == other.dst_read_strategy
    }
}

/// Computes the effective depth-stencil flags after MSAA promotion, matching `RenderPassDesc::Make`.
#[inline]
pub const fn effective_depth_stencil_flags(
    depth_stencil_flags: u32,
    color_attachment_samples: SampleCount,
    avoid_depth_mode: bool,
) -> u32 {
    if depth_stencil_flags != depth_stencil_flags::NONE
        && color_attachment_samples.as_u8() > SampleCount::S1.as_u8()
        && !avoid_depth_mode
    {
        depth_stencil_flags::DEPTH_STENCIL
    } else {
        depth_stencil_flags
    }
}

impl RenderPassDesc {
    /// Exact port of `RenderPassDesc::Make(...)`.
    /// `resolve_ds_format` is called with the effective `DepthStencilFlags` bitmask when non-zero
    /// to obtain the `TextureFormat` from `Caps::getDepthStencilFormat`.
    pub fn make<F>(params: RenderPassMakeParams, resolve_ds_format: F) -> Self
    where
        F: FnOnce(u32) -> u8,
    {
        debug_assert_eq!(params.store_op, StoreOp::Store);

        let mut desc = Self::default();
        desc.clear_color = params.write_swizzle.apply_to(params.clear_color);
        desc.clear_depth = 1.0;
        desc.clear_stencil = 0;
        desc.write_swizzle = params.write_swizzle;
        desc.dst_read_strategy = params.dst_read_strategy;

        desc.sample_count = if params.requires_msaa {
            params.compatible_msaa_sample_count
        } else {
            params.target_sample_count
        };

        let needs_msaa_color_attachment = desc.sample_count > SampleCount::S1
            && params.target_sample_count == SampleCount::S1
            && !params.msaa_render_to_single_sampled;

        if needs_msaa_color_attachment {
            desc.color_attachment = AttachmentDesc {
                format: params.color_format,
                load_op: if params.load_op != LoadOp::Clear {
                    LoadOp::Discard
                } else {
                    LoadOp::Clear
                },
                store_op: StoreOp::Discard,
                sample_count: desc.sample_count,
            };
            desc.color_resolve_attachment = AttachmentDesc {
                format: params.color_format,
                load_op: if params.load_op != LoadOp::Load {
                    LoadOp::Discard
                } else {
                    LoadOp::Load
                },
                store_op: params.store_op,
                sample_count: SampleCount::S1,
            };
        } else {
            debug_assert_eq!(
                desc.color_resolve_attachment.format,
                TEXTURE_FORMAT_UNSUPPORTED
            );
            desc.color_attachment = AttachmentDesc {
                format: params.color_format,
                load_op: params.load_op,
                store_op: params.store_op,
                sample_count: params.target_sample_count,
            };
        }

        if params.depth_stencil_flags != depth_stencil_flags::NONE {
            let eff_flags = effective_depth_stencil_flags(
                params.depth_stencil_flags,
                desc.color_attachment.sample_count,
                params.avoid_depth_mode,
            );
            let ds_format = resolve_ds_format(eff_flags);
            debug_assert_ne!(ds_format, TEXTURE_FORMAT_UNSUPPORTED);
            desc.depth_stencil_attachment = AttachmentDesc {
                format: ds_format,
                load_op: LoadOp::Clear,
                store_op: StoreOp::Discard,
                sample_count: desc.sample_count,
            };
        }

        desc
    }

    /// Exact port of `RenderPassDesc::toString() const`.
    pub fn to_string_with_names(
        &self,
        color_name: &str,
        resolve_name: &str,
        ds_name: &str,
    ) -> String {
        format!(
            "RP(color: {}, resolve: {}, ds: {}, samples: {}, swizzle: {}, clear: c({:.6},{:.6},{:.6},{:.6}), d({:.6}), s(0x{:02x}), dst read: {})",
            self.color_attachment.to_string_with_name(color_name),
            self.color_resolve_attachment.to_string_with_name(resolve_name),
            self.depth_stencil_attachment.to_string_with_name(ds_name),
            self.sample_count as u32,
            self.write_swizzle.as_string(),
            self.clear_color[0],
            self.clear_color[1],
            self.clear_color[2],
            self.clear_color[3],
            self.clear_depth,
            self.clear_stencil,
            self.dst_read_strategy as u32,
        )
    }

    /// Exact port of `RenderPassDesc::toPipelineLabel() const`.
    pub fn to_pipeline_label_with_names(&self, color_name: &str, ds_name: &str) -> String {
        debug_assert_ne!(self.color_attachment.format, TEXTURE_FORMAT_UNSUPPORTED);
        debug_assert!(
            self.color_resolve_attachment.format == TEXTURE_FORMAT_UNSUPPORTED
                || self.color_resolve_attachment.format == self.color_attachment.format
        );
        debug_assert!(
            self.color_resolve_attachment.format == TEXTURE_FORMAT_UNSUPPORTED
                || self.color_resolve_attachment.sample_count == SampleCount::S1
        );
        debug_assert!(
            self.color_attachment.sample_count == self.sample_count
                || (self.color_attachment.sample_count == SampleCount::S1
                    && self.sample_count > SampleCount::S1)
        );

        let ds_format_str = if self.depth_stencil_attachment.format != TEXTURE_FORMAT_UNSUPPORTED {
            ds_name
        } else {
            "{}"
        };

        let load_msaa_from_resolve = self.color_resolve_attachment.format
            != TEXTURE_FORMAT_UNSUPPORTED
            && self.color_resolve_attachment.load_op == LoadOp::Load;

        let color_load_str = if load_msaa_from_resolve {
            " w/ msaa load"
        } else {
            ""
        };

        let sample_count_str = if self.color_resolve_attachment.format == TEXTURE_FORMAT_UNSUPPORTED
            && self.sample_count == self.color_attachment.sample_count
        {
            format!("x{}", self.sample_count as u32)
        } else {
            format!("x{}->1", self.sample_count as u32)
        };

        format!(
            "RP(({}+{} {}).{}{})",
            color_name,
            ds_format_str,
            sample_count_str,
            self.write_swizzle.as_string(),
            color_load_str,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn attachment_equality_and_string() {
        let a = AttachmentDesc::default();
        let b = AttachmentDesc {
            format: TEXTURE_FORMAT_UNSUPPORTED,
            load_op: LoadOp::Clear,
            store_op: StoreOp::Store,
            sample_count: SampleCount::S4,
        };
        assert_eq!(a, b);
        assert_eq!(a.to_string_with_name("Unsupported"), "{}");

        let c = AttachmentDesc {
            format: 19, // kRGBA8
            load_op: LoadOp::Clear,
            store_op: StoreOp::Store,
            sample_count: SampleCount::S4,
        };
        assert!(c.is_compatible(19, SampleCount::S4));
        assert!(!c.is_compatible(19, SampleCount::S1));
        assert_eq!(
            c.to_string_with_name("RGBA8"),
            "{f: RGBA8 x4, ops: clear->store}"
        );
    }

    #[test]
    fn render_pass_desc_make_single_and_msaa() {
        let single = RenderPassDesc::make(
            RenderPassMakeParams {
                color_format: 19,
                target_sample_count: SampleCount::S1,
                compatible_msaa_sample_count: SampleCount::S4,
                msaa_render_to_single_sampled: false,
                avoid_depth_mode: false,
                load_op: LoadOp::Clear,
                store_op: StoreOp::Store,
                depth_stencil_flags: depth_stencil_flags::DEPTH,
                clear_color: [0.25, 0.5, 0.75, 1.0],
                requires_msaa: false,
                write_swizzle: Swizzle::BGRA(),
                dst_read_strategy: DstReadStrategy::TextureCopy,
            },
            |flags| {
                assert_eq!(flags, depth_stencil_flags::DEPTH);
                30 // D16
            },
        );
        assert_eq!(single.clear_color, [0.75, 0.5, 0.25, 1.0]);
        assert_eq!(single.clear_depth, 1.0);
        assert_eq!(single.clear_stencil, 0);
        assert_eq!(single.sample_count, SampleCount::S1);
        assert_eq!(
            single.color_resolve_attachment.format,
            TEXTURE_FORMAT_UNSUPPORTED
        );
        assert_eq!(single.depth_stencil_attachment.format, 30);
        assert_eq!(
            single.to_pipeline_label_with_names("RGBA8", "D16"),
            "RP((RGBA8+D16 x1).bgra)"
        );

        // Explicit MSAA + resolve + load
        let msaa = RenderPassDesc::make(
            RenderPassMakeParams {
                color_format: 19,
                target_sample_count: SampleCount::S1,
                compatible_msaa_sample_count: SampleCount::S4,
                msaa_render_to_single_sampled: false,
                avoid_depth_mode: false,
                load_op: LoadOp::Load,
                store_op: StoreOp::Store,
                depth_stencil_flags: depth_stencil_flags::DEPTH,
                clear_color: [0.0, 0.0, 0.0, 0.0],
                requires_msaa: true,
                write_swizzle: Swizzle::RGBA(),
                dst_read_strategy: DstReadStrategy::NoneRequired,
            },
            |flags| {
                // Promoted to depth-stencil for MSAA
                assert_eq!(flags, depth_stencil_flags::DEPTH_STENCIL);
                32
            },
        );
        assert_eq!(msaa.color_attachment.load_op, LoadOp::Discard);
        assert_eq!(msaa.color_attachment.store_op, StoreOp::Discard);
        assert_eq!(msaa.color_attachment.sample_count, SampleCount::S4);
        assert_eq!(msaa.color_resolve_attachment.load_op, LoadOp::Load);
        assert_eq!(msaa.color_resolve_attachment.store_op, StoreOp::Store);
        assert_eq!(msaa.color_resolve_attachment.sample_count, SampleCount::S1);
        assert_eq!(
            msaa.to_pipeline_label_with_names("RGBA8", "D24_S8"),
            "RP((RGBA8+D24_S8 x4->1).rgba w/ msaa load)"
        );
        assert!(msaa
            .to_string_with_names("RGBA8", "RGBA8", "D24_S8")
            .contains("s(0x00), dst read: 0)"));
    }

    #[test]
    fn render_pass_desc_msrtss() {
        let msrtss = RenderPassDesc::make(
            RenderPassMakeParams {
                color_format: 19,
                target_sample_count: SampleCount::S1,
                compatible_msaa_sample_count: SampleCount::S4,
                msaa_render_to_single_sampled: true,
                avoid_depth_mode: false,
                load_op: LoadOp::Load,
                store_op: StoreOp::Store,
                depth_stencil_flags: depth_stencil_flags::NONE,
                clear_color: [0.0; 4],
                requires_msaa: true,
                write_swizzle: Swizzle::RGBA(),
                dst_read_strategy: DstReadStrategy::NoneRequired,
            },
            |_| unreachable!(),
        );
        assert_eq!(
            msrtss.color_resolve_attachment.format,
            TEXTURE_FORMAT_UNSUPPORTED
        );
        assert_eq!(msrtss.color_attachment.sample_count, SampleCount::S1);
        assert_eq!(msrtss.sample_count, SampleCount::S4);
        assert_eq!(
            msrtss.to_pipeline_label_with_names("RGBA8", ""),
            "RP((RGBA8+{} x4->1).rgba)"
        );
    }
}
