#![forbid(unsafe_code)]
//! Safe Rust implementation of Skia's Graphite Metal backend (`P6B.12`).
//!
//! Replaces all 14 upstream `.mm` files under `src/gpu/graphite/mtl/`:
//! - `MtlBackendSemaphore.mm`
//! - `MtlBackendTexture.mm`
//! - `MtlBuffer.mm`
//! - `MtlCaps.mm`
//! - `MtlCommandBuffer.mm`
//! - `MtlComputePipeline.mm`
//! - `MtlGraphicsPipeline.mm`
//! - `MtlGraphiteUtils.mm`
//! - `MtlQueueManager.mm`
//! - `MtlResourceProvider.mm`
//! - `MtlSampler.mm`
//! - `MtlSharedContext.mm`
//! - `MtlTexture.mm`
//! - `MtlTextureInfo.mm`
//!
//! Builds on `skia-rs-mtl-shared` (`P6B.10`) with zero external crates.io dependencies.

pub mod caps;
pub mod command_buffer;
pub mod formats;
pub mod pipelines;
pub mod resources;
pub mod types;

#[cfg(test)]
mod tests {
    use super::*;
    use caps::*;
    use command_buffer::*;
    use formats::*;
    use pipelines::*;
    use resources::*;
    use types::{
        mtl_color_write_mask, mtl_feature_flag as ff, mtl_pixel_format as pf,
        mtl_resource_options, mtl_texture_usage, pipeline_bindings, texture_usage, AccessPattern,
        BlendCoeff, BlendEquation, CompareOp, FilterMode, LoadOp, MipmapMode, MtlBlendFactor,
        MtlBlendOperation, MtlCommandBufferStatus, MtlCompareFunction, MtlGpuFamily, MtlLoadAction,
        MtlPrimitiveType, MtlSamplerAddressMode, MtlSamplerMinMagFilter, MtlSamplerMipFilter,
        MtlStencilOperation, MtlStorageMode, MtlStoreAction, MtlTextureType, MtlVertexFormatId,
        MtlVertexStepFunction, PrimitiveType, SampleCount, StencilOp, StoreOp, TextureFormat,
        TileMode, Tiling, UniformSlot, VertexAttribType, MTL_LANGUAGE_VERSION_2_3,
        TEXTURE_FORMAT_COUNT, VERTEX_ATTRIB_TYPE_COUNT,
    };

    #[test]
    fn bidirectional_pixel_format_mapping_roundtrips() {
        let mut mapped_count = 0usize;
        for i in 0..TEXTURE_FORMAT_COUNT {
            let tf = TextureFormat::from_u8(i as u8).unwrap();
            let mtl = texture_format_to_mtl_pixel_format(tf);
            if mtl != pf::INVALID {
                assert_eq!(mtl_pixel_format_to_texture_format(mtl), tf);
                mapped_count += 1;
            }
        }
        // Exactly 31 TextureFormat entries have direct MTLPixelFormat mappings
        assert_eq!(mapped_count, 31);
        assert_eq!(
            mtl_pixel_format_to_texture_format(pf::INVALID),
            TextureFormat::Unsupported
        );
        assert_eq!(
            mtl_pixel_format_to_texture_format(99999),
            TextureFormat::Unsupported
        );
        assert_eq!(
            texture_format_to_mtl_pixel_format(TextureFormat::External),
            pf::INVALID
        );
        assert_eq!(
            texture_format_to_mtl_pixel_format(TextureFormat::RGB8),
            pf::INVALID
        );
    }

    #[test]
    fn metal_feature_set_tables_match_apple_spec_and_inheritance() {
        // Apple2 baseline
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple2, pf::A8_UNORM),
            ff::FILTER
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple2, pf::RGBA8_UNORM),
            ff::ALL
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple2, pf::BC1_RGBA),
            ff::NOT_AVAILABLE
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple2, pf::BGRA10_XR),
            ff::NOT_AVAILABLE
        );

        // Apple3 upgrades A8, adds XR formats & depth/stencil resolve
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple3, pf::A8_UNORM),
            ff::ALL
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple3, pf::BGRA10_XR),
            ff::ALL
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple3, pf::BGR10_XR),
            ff::ALL
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple3, pf::DEPTH32_FLOAT_STENCIL8),
            ff::MSAA | ff::RESOLVE
        );

        // Apple4 adds Resolve to 16-bit unorm formats
        assert_ne!(
            mtl_pixel_format_support(MtlGpuFamily::Apple4, pf::R16_UNORM) & ff::RESOLVE,
            0
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple3, pf::R16_UNORM) & ff::RESOLVE,
            0
        );

        // Apple6 adds Sparse to all Color formats + ETC2
        assert_ne!(
            mtl_pixel_format_support(MtlGpuFamily::Apple6, pf::RGBA8_UNORM) & ff::SPARSE,
            0
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple6, pf::ETC2_RGB8),
            ff::FILTER | ff::SPARSE
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple6, pf::DEPTH32_FLOAT) & ff::SPARSE,
            0
        );

        // Apple7 adds Sparse to Depth16/Depth32F/Stencil8 and MSAA to RGBA32Float
        assert_ne!(
            mtl_pixel_format_support(MtlGpuFamily::Apple7, pf::DEPTH32_FLOAT) & ff::SPARSE,
            0
        );
        assert_ne!(
            mtl_pixel_format_support(MtlGpuFamily::Apple7, pf::RGBA32_FLOAT) & ff::MSAA,
            0
        );

        // Apple9 adds Filter+Resolve to 32F floats, BC1 Filter+Sparse, Depth32F Filter
        assert_ne!(
            mtl_pixel_format_support(MtlGpuFamily::Apple9, pf::R32_FLOAT) & ff::FILTER,
            0
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Apple9, pf::BC1_RGBA),
            ff::FILTER | ff::SPARSE
        );
        assert_ne!(
            mtl_pixel_format_support(MtlGpuFamily::Apple9, pf::DEPTH32_FLOAT) & ff::FILTER,
            0
        );

        // Mac2 distinct table: BC1 supported, ETC2/B5G6R5/Stencil8/XR unsupported, D24S8 supported
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Mac2, pf::BC1_RGBA),
            ff::FILTER
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Mac2, pf::ETC2_RGB8),
            ff::NOT_AVAILABLE
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Mac2, pf::B5G6R5_UNORM),
            ff::NOT_AVAILABLE
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Mac2, pf::STENCIL8),
            ff::NOT_AVAILABLE
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Mac2, pf::DEPTH24_UNORM_STENCIL8),
            ff::FILTER | ff::MSAA | ff::RESOLVE
        );
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Mac2, pf::RGBA8_UNORM_SRGB),
            ff::FILTER | ff::COLOR | ff::MSAA | ff::RESOLVE | ff::BLEND
        );

        // Unsupported family returns NotAvailable
        assert_eq!(
            mtl_pixel_format_support(MtlGpuFamily::Common1, pf::RGBA8_UNORM),
            ff::NOT_AVAILABLE
        );
    }

    #[test]
    fn texture_info_props_compatibility_and_backend_string() {
        let info = MtlTextureInfoSpec::from_mtl_texture_props(
            4,
            5,
            pf::RGBA8_UNORM,
            mtl_texture_usage::SHADER_READ | mtl_texture_usage::RENDER_TARGET,
            MtlStorageMode::Private as u32,
            false,
        );
        assert_eq!(info.sample_count, SampleCount::K4);
        assert!(info.mipmapped);
        assert_eq!(info.view_format(), TextureFormat::RGBA8);
        assert_eq!(
            info.to_backend_string(),
            "usage=0x0005,storageMode=2,framebufferOnly=0"
        );

        let exact_match = info;
        assert!(info.is_compatible(&exact_match, true));
        assert!(info.is_compatible(&exact_match, false));

        // Superset usage in `that` is compatible when require_exact=false, incompatible when true
        let mut superset = info;
        superset.usage |= mtl_texture_usage::SHADER_WRITE;
        assert!(info.is_compatible(&superset, false));
        assert!(!info.is_compatible(&superset, true));

        // Subset usage in `that` is incompatible either way
        let mut subset = info;
        subset.usage = mtl_texture_usage::SHADER_READ;
        assert!(!info.is_compatible(&subset, false));
        assert!(!info.is_compatible(&subset, true));

        // Different framebufferOnly or storageMode fails
        let mut fb_only = info;
        fb_only.framebuffer_only = true;
        assert!(!info.is_compatible(&fb_only, false));
    }

    #[test]
    fn caps_resolution_apple_silicon_intel_mac_and_ios() {
        // Apple Silicon M2 (Apple8 + Apple7 + Mac2) on macOS
        let probe_m2 = GraphiteMtlDeviceProbe {
            family_mask: graphite_family_bits::APPLE8
                | graphite_family_bits::APPLE7
                | graphite_family_bits::MAC2,
            sample_count_mask: sample_count_mask::K2 | sample_count_mask::K4,
            max_buffer_length: 1024 * 1024 * 1024,
            is_intel_name: false,
            is_mac_build: true,
            is_depth24_stencil8_supported: false,
        };
        let caps_m2 = GraphiteMtlCapsResolved::from_probe(&probe_m2).unwrap();
        assert_eq!(caps_m2.gpu_family, MtlGpuFamily::Apple8);
        assert!(caps_m2.is_apple);
        assert!(!caps_m2.is_mac);
        assert_eq!(caps_m2.max_texture_size, 16384);
        assert_eq!(caps_m2.required_uniform_buffer_alignment, 16);
        assert_eq!(caps_m2.required_storage_buffer_alignment, 16);
        assert_eq!(caps_m2.required_transfer_buffer_alignment, 1);
        assert_eq!(caps_m2.max_storage_buffer_bytes, 128 * 1024 * 1024);
        assert_eq!(caps_m2.max_varyings, 31);
        assert!(caps_m2.clamp_to_border_support);
        assert!(!caps_m2.avoid_msaa);
        assert!(caps_m2.dual_source_blending_support);
        assert!(caps_m2.vector_clamp_min_max_support);
        assert!(caps_m2.fb_fetch_support);
        assert!(caps_m2.subgroup_support);
        assert!(caps_m2.subgroup_maximal_reconvergence);

        let rgba8 = caps_m2.format_support[TextureFormat::RGBA8 as usize];
        assert_eq!(
            rgba8.usage_mask,
            texture_usage::READ
                | texture_usage::COPY_SRC
                | texture_usage::COPY_DST
                | texture_usage::SAMPLE
                | texture_usage::STORAGE
                | texture_usage::RENDER
        );
        assert_eq!(
            rgba8.sample_count_mask,
            sample_count_mask::K1 | sample_count_mask::K2 | sample_count_mask::K4
        );
        // ETC2 compressed format excludes CopySrc
        let etc2 = caps_m2.format_support[TextureFormat::RGB8Etc2 as usize];
        assert_eq!(
            etc2.usage_mask,
            texture_usage::READ | texture_usage::COPY_DST | texture_usage::SAMPLE
        );
        assert_eq!(etc2.sample_count_mask, sample_count_mask::K1);

        // Intel Mac2
        let probe_intel = GraphiteMtlDeviceProbe {
            family_mask: graphite_family_bits::MAC2,
            sample_count_mask: sample_count_mask::K2
                | sample_count_mask::K4
                | sample_count_mask::K8,
            max_buffer_length: 64 * 1024 * 1024,
            is_intel_name: true,
            is_mac_build: true,
            is_depth24_stencil8_supported: false,
        };
        let caps_intel = GraphiteMtlCapsResolved::from_probe(&probe_intel).unwrap();
        assert_eq!(caps_intel.gpu_family, MtlGpuFamily::Mac2);
        assert!(caps_intel.is_mac);
        assert!(!caps_intel.is_apple);
        assert_eq!(caps_intel.required_uniform_buffer_alignment, 256);
        assert_eq!(caps_intel.required_transfer_buffer_alignment, 4);
        assert_eq!(caps_intel.max_storage_buffer_bytes, 64 * 1024 * 1024);
        assert!(caps_intel.avoid_msaa);
        assert!(!caps_intel.vector_clamp_min_max_support);
        assert!(!caps_intel.fb_fetch_support);
        assert!(!caps_intel.subgroup_support);
        // Intel avoids MSAA -> deviceSampleCounts is only K1
        assert_eq!(
            caps_intel.format_support[TextureFormat::RGBA8 as usize].sample_count_mask,
            sample_count_mask::K1
        );
        // Depth24Stencil8 disabled when device reports unsupported
        assert_eq!(
            caps_intel.format_support[TextureFormat::D24S8 as usize].usage_mask,
            0
        );

        // Legacy iOS Apple2: 8192 max texture, 15 max varyings, no clamp-to-border, no subgroups
        let probe_ios = GraphiteMtlDeviceProbe {
            family_mask: graphite_family_bits::APPLE2,
            sample_count_mask: sample_count_mask::K4,
            max_buffer_length: 256 * 1024 * 1024,
            is_intel_name: false,
            is_mac_build: false,
            is_depth24_stencil8_supported: false,
        };
        let caps_ios = GraphiteMtlCapsResolved::from_probe(&probe_ios).unwrap();
        assert_eq!(caps_ios.gpu_family, MtlGpuFamily::Apple2);
        assert_eq!(caps_ios.max_texture_size, 8192);
        assert_eq!(caps_ios.max_varyings, 15);
        assert!(!caps_ios.clamp_to_border_support);
        assert!(!caps_ios.subgroup_support);
        assert!(caps_ios.fb_fetch_support);

        // Empty mask returns None
        assert!(GraphiteMtlCapsResolved::from_probe(&GraphiteMtlDeviceProbe::default()).is_none());
    }

    #[test]
    fn caps_texture_usage_default_info_and_keys() {
        // Framebuffer-only blocks everything except Render
        let (u_fb, t_fb) = get_texture_usage(
            mtl_texture_usage::RENDER_TARGET | mtl_texture_usage::SHADER_READ,
            true,
        );
        assert_eq!(u_fb, texture_usage::RENDER);
        assert_eq!(t_fb, Tiling::Optimal);

        let (u_full, _) = get_texture_usage(
            mtl_texture_usage::RENDER_TARGET
                | mtl_texture_usage::SHADER_READ
                | mtl_texture_usage::SHADER_WRITE,
            false,
        );
        assert_eq!(
            u_full,
            texture_usage::RENDER
                | texture_usage::READ
                | texture_usage::SAMPLE
                | texture_usage::STORAGE
                | texture_usage::COPY_SRC
                | texture_usage::COPY_DST
        );

        // Default texture info: discardable render target on Apple silicon -> Memoryless
        let ti_apple = default_texture_info(
            texture_usage::RENDER,
            TextureFormat::RGBA8,
            SampleCount::K4,
            false,
            true,
            true,
        );
        assert_eq!(ti_apple.format, pf::RGBA8_UNORM);
        assert_eq!(ti_apple.usage, mtl_texture_usage::RENDER_TARGET);
        assert_eq!(ti_apple.storage_mode, MtlStorageMode::Memoryless as u32);

        // Same on Mac2 -> stays Private
        let ti_mac = default_texture_info(
            texture_usage::RENDER,
            TextureFormat::RGBA8,
            SampleCount::K4,
            false,
            true,
            false,
        );
        assert_eq!(ti_mac.storage_mode, MtlStorageMode::Private as u32);

        // Pipeline key roundtrip
        let words = make_graphics_pipeline_key_words(
            7,
            42,
            TextureFormat::BGRA8,
            SampleCount::K4,
            TextureFormat::D32FS8,
            SampleCount::K4,
            0x3210,
        );
        let decoded = extract_graphics_descs(words, false, false).unwrap();
        assert_eq!(decoded.render_step_id, 7);
        assert_eq!(decoded.paint_params_id, 42);
        assert_eq!(decoded.color_format, TextureFormat::BGRA8);
        assert_eq!(decoded.color_sample_count, SampleCount::K4);
        assert_eq!(decoded.ds_format, TextureFormat::D32FS8);
        assert_eq!(decoded.ds_sample_count, SampleCount::K4);
        assert_eq!(decoded.write_swizzle_key, 0x3210);
        assert!(decoded.has_resolve_attachment);
        assert!(decoded.include_depth_stencil);

        // Rejected when avoid_msaa or avoid_depth_mode is set
        assert!(extract_graphics_descs(words, true, false).is_none());
        assert!(extract_graphics_descs(words, false, true).is_none());

        // Texture key bit packing
        let tk = build_texture_key_words(
            256,
            128,
            pf::RGBA8_UNORM as u64,
            SampleCount::K4,
            true,
            false,
            mtl_texture_usage::SHADER_READ | mtl_texture_usage::RENDER_TARGET,
            MtlStorageMode::Private as u32,
            false,
        );
        assert_eq!(tk[0], 256);
        assert_eq!(tk[1], 128);
        assert_eq!(tk[2], pf::RGBA8_UNORM);
        assert_eq!(tk[3], 0);
        // samplesKey(4)=2 << 0 | mip(1) << 3 | prot(0) << 4 | usage(5) << 5 | storage(2) << 10 | fb(0) << 12
        assert_eq!(tk[4], 2 | (1 << 3) | (5 << 5) | (2 << 10));
    }

    #[test]
    fn buffer_texture_sampler_and_depth_stencil_planners() {
        // Buffers
        assert!(!plan_buffer_alloc(0, AccessPattern::HostVisible, true, true).should_allocate);
        let b_mac = plan_buffer_alloc(128, AccessPattern::HostVisible, true, true);
        assert_eq!(b_mac.resource_options, mtl_resource_options::STORAGE_MODE_MANAGED);
        assert!(b_mac.reusable_requires_purgeable);
        assert!(buffer_can_map(b_mac.storage_mode as u32));
        assert!(buffer_needs_did_modify_range(true, b_mac.storage_mode as u32));

        let b_apple = plan_buffer_alloc(128, AccessPattern::HostVisible, true, false);
        assert_eq!(b_apple.resource_options, mtl_resource_options::STORAGE_MODE_SHARED);
        assert!(!buffer_needs_did_modify_range(true, b_apple.storage_mode as u32));

        let b_gpu = plan_buffer_alloc(128, AccessPattern::GpuOnly, true, true);
        assert_eq!(b_gpu.resource_options, mtl_resource_options::STORAGE_MODE_PRIVATE);
        assert!(!b_gpu.reusable_requires_purgeable);
        assert!(!buffer_can_map(b_gpu.storage_mode as u32));

        // Textures
        assert_eq!(compute_mipmap_level_count(256, 128, true), 9);
        assert_eq!(compute_mipmap_level_count(256, 128, false), 1);
        assert_eq!(compute_mipmap_level_count(1, 1, true), 1);

        let tex = plan_texture_descriptor(
            64,
            64,
            16384,
            SampleCount::K4,
            false,
            pf::RGBA8_UNORM,
            mtl_texture_usage::RENDER_TARGET,
            MtlStorageMode::Memoryless as u32,
            false,
            true,
            true,
            false,
        );
        assert!(tex.valid);
        assert_eq!(tex.texture_type, MtlTextureType::Type2DMultisample);
        assert!(tex.is_transient);
        assert_eq!(tex.mipmap_level_count, 1);

        // Oversized or unsupported usage rejected
        assert!(
            !plan_texture_descriptor(
                32768,
                64,
                16384,
                SampleCount::K1,
                false,
                pf::RGBA8_UNORM,
                mtl_texture_usage::SHADER_READ,
                MtlStorageMode::Private as u32,
                false,
                true,
                true,
                true,
            )
            .valid
        );
        assert!(
            !plan_texture_descriptor(
                64,
                64,
                16384,
                SampleCount::K1,
                false,
                pf::RGBA8_UNORM,
                mtl_texture_usage::SHADER_WRITE,
                MtlStorageMode::Private as u32,
                false,
                true,
                true,
                false,
            )
            .valid
        );

        // Samplers
        let samp = plan_graphite_sampler(
            FilterMode::Linear,
            MipmapMode::Nearest,
            TileMode::Repeat,
            TileMode::Decal,
            true,
        );
        assert_eq!(samp.r_address_mode, MtlSamplerAddressMode::ClampToEdge);
        assert_eq!(samp.s_address_mode, MtlSamplerAddressMode::Repeat);
        assert_eq!(samp.t_address_mode, MtlSamplerAddressMode::ClampToBorderColor);
        assert_eq!(samp.min_filter, MtlSamplerMinMagFilter::Linear);
        assert_eq!(samp.mag_filter, MtlSamplerMinMagFilter::Linear);
        assert_eq!(samp.mip_filter, MtlSamplerMipFilter::Nearest);
        assert_eq!(samp.max_anisotropy, 1);
        assert_eq!(samp.compare_function, MtlCompareFunction::Never);
        assert_eq!(
            format_sampler_debug_label(
                TileMode::Repeat,
                TileMode::Decal,
                FilterMode::Linear,
                MipmapMode::Nearest
            ),
            "XRepeatYDecalLinearMipNearest"
        );

        // Depth-stencil 25-entry precreated catalog
        let catalog = precreated_depth_stencil_specs();
        assert_eq!(catalog.len(), 25);
        assert_eq!(catalog[0].1, "direct");
        assert_eq!(catalog[24].1, "ignore");
        assert!(!catalog[24].0.depth_enabled());
        assert!(!catalog[24].0.stencil_enabled());

        let winding = &catalog[1];
        assert_eq!(winding.1, "winding-stencil");
        let plan = plan_depth_stencil_descriptor(&winding.0);
        assert!(plan.depth_enabled);
        assert!(plan.depth_write_enabled);
        assert_eq!(plan.depth_compare_function, MtlCompareFunction::Less);
        assert!(plan.stencil_enabled);
        assert_eq!(plan.front.depth_stencil_pass_op, MtlStencilOperation::IncrementWrap);
        assert_eq!(plan.back.depth_stencil_pass_op, MtlStencilOperation::DecrementWrap);
        assert_eq!(
            format_depth_stencil_label(winding.1, winding.0.depth_compare_op, winding.0.depth_write_enabled),
            "winding-stencil(test:<,write:T)"
        );

        // Minimum OS checks
        assert!(check_min_os_version(false, 12));
        assert!(!check_min_os_version(false, 11));
        assert!(check_min_os_version(true, 15));
        assert!(!check_min_os_version(true, 14));
    }

    #[test]
    fn graphics_and_compute_pipeline_planning() {
        // Every VertexAttribType maps to a non-Invalid MtlVertexFormatId
        for i in 0..VERTEX_ATTRIB_TYPE_COUNT {
            let va = VertexAttribType::from_u8(i as u8).unwrap();
            assert_ne!(
                attribute_type_to_mtl_vertex_format(va),
                MtlVertexFormatId::Invalid
            );
            assert!(va.size_align4() >= va.size_bytes());
            assert_eq!(va.size_align4() % 4, 0);
        }

        // Vertex descriptor layout: static (PerVertex @ slot 2) + append (PerInstance @ slot 3)
        let vd = plan_vertex_descriptor(
            MtlVertexStepFunction::PerInstance,
            &[VertexAttribType::Float2, VertexAttribType::UByteNorm],
            &[VertexAttribType::Float4, VertexAttribType::Half2],
        );
        assert_eq!(vd.attributes.len(), 4);
        assert_eq!(vd.attributes[0].offset, 0);
        assert_eq!(
            vd.attributes[0].buffer_index,
            pipeline_bindings::STATIC_DATA_BUFFER_INDEX
        );
        assert_eq!(vd.attributes[1].offset, 8);
        assert_eq!(vd.static_layout.enabled, true);
        assert_eq!(vd.static_layout.stride, 12); // 8 + align4(1)=4
        assert_eq!(vd.static_layout.step_function, MtlVertexStepFunction::PerVertex);

        assert_eq!(vd.attributes[2].offset, 0);
        assert_eq!(
            vd.attributes[2].buffer_index,
            pipeline_bindings::APPEND_DATA_BUFFER_INDEX
        );
        assert_eq!(vd.attributes[3].offset, 16);
        assert_eq!(vd.append_layout.enabled, true);
        assert_eq!(vd.append_layout.stride, 20); // 16 + 4
        assert_eq!(
            vd.append_layout.step_function,
            MtlVertexStepFunction::PerInstance
        );

        // Blend disabled for kSrc (Add, One, Zero)
        let src_plan = plan_graphics_pipeline_attachments(
            TextureFormat::RGBA8,
            TextureFormat::D32FS8,
            SampleCount::K4,
            BlendEquation::Add,
            BlendCoeff::One,
            BlendCoeff::Zero,
            true,
        );
        assert!(!src_plan.blending_enabled);
        assert_eq!(src_plan.color_pixel_format, pf::RGBA8_UNORM);
        assert_eq!(src_plan.depth_attachment_pixel_format, pf::DEPTH32_FLOAT_STENCIL8);
        assert_eq!(src_plan.stencil_attachment_pixel_format, pf::DEPTH32_FLOAT_STENCIL8);
        assert_eq!(src_plan.raster_sample_count, 4);
        assert_eq!(src_plan.write_mask, mtl_color_write_mask::ALL);

        // Blend enabled for SrcOver (Add, One, ISA) with stencil-only DS and no color write
        let over_plan = plan_graphics_pipeline_attachments(
            TextureFormat::BGRA8,
            TextureFormat::S8,
            SampleCount::K1,
            BlendEquation::Add,
            BlendCoeff::One,
            BlendCoeff::ISA,
            false,
        );
        assert!(over_plan.blending_enabled);
        assert_eq!(over_plan.source_rgb_blend_factor, MtlBlendFactor::One);
        assert_eq!(
            over_plan.destination_rgb_blend_factor,
            MtlBlendFactor::OneMinusSourceAlpha
        );
        assert_eq!(over_plan.rgb_blend_operation, MtlBlendOperation::Add);
        assert_eq!(over_plan.depth_attachment_pixel_format, pf::INVALID);
        assert_eq!(over_plan.stencil_attachment_pixel_format, pf::STENCIL8);
        assert_eq!(over_plan.write_mask, mtl_color_write_mask::NONE);

        // Language version, embedded shader, and threadgroup alignment
        assert_eq!(graphite_mtl_language_version(), MTL_LANGUAGE_VERSION_2_3);
        assert!(LOAD_MSAA_SHADER_MSL_BYTES.ends_with(b"\0"));
        assert_eq!(align_threadgroup_memory_length(0), 0);
        assert_eq!(align_threadgroup_memory_length(1), 16);
        assert_eq!(align_threadgroup_memory_length(16), 16);
        assert_eq!(align_threadgroup_memory_length(17), 32);
    }

    #[test]
    fn command_buffer_and_queue_manager_state_machine() {
        // Render pass with MSAA resolve and LoadOp::Load on resolve triggers load_msaa_from_resolve
        let rp = plan_render_pass_attachments(
            true,
            LoadOp::Discard,
            StoreOp::Discard,
            true,
            LoadOp::Load,
            true,
            TextureFormat::D32FS8,
            LoadOp::Clear,
            StoreOp::Discard,
        );
        assert!(rp.has_color);
        assert_eq!(rp.color_load_action, MtlLoadAction::DontCare);
        assert_eq!(rp.color_store_action, MtlStoreAction::MultisampleResolve);
        assert!(rp.has_resolve);
        assert!(rp.load_msaa_from_resolve);
        assert!(rp.has_depth);
        assert!(rp.has_stencil);
        assert_eq!(rp.depth_load_action, MtlLoadAction::Clear);
        assert_eq!(rp.stencil_store_action, MtlStoreAction::DontCare);

        // Primitives, uniform slots, index offset, blit width, sync
        assert_eq!(primitive_type_to_mtl(PrimitiveType::Triangles), MtlPrimitiveType::Triangle);
        assert_eq!(
            primitive_type_to_mtl(PrimitiveType::TriangleStrip),
            MtlPrimitiveType::TriangleStrip
        );
        assert_eq!(primitive_type_to_mtl(PrimitiveType::Points), MtlPrimitiveType::Point);
        assert_eq!(
            uniform_slot_to_buffer_index(UniformSlot::CombinedUniforms),
            pipeline_bindings::COMBINED_UNIFORM_INDEX
        );
        assert_eq!(
            uniform_slot_to_buffer_index(UniformSlot::Storage),
            pipeline_bindings::STORAGE_BUFFER_INDEX
        );
        assert_eq!(indexed_draw_byte_offset(64, 10), 84);
        assert!(check_max_blit_width(32767));
        assert!(!check_max_blit_width(32768));
        assert!(needs_sync_buffer_to_cpu(true, MtlStorageMode::Managed as u32));
        assert!(!needs_sync_buffer_to_cpu(false, MtlStorageMode::Managed as u32));
        assert!(!needs_sync_buffer_to_cpu(true, MtlStorageMode::Shared as u32));

        // Uniform binding decision tree
        let ub_buf = plan_uniform_buffer_bindings(true, true, true, false, true, false);
        assert!(ub_buf.bind_combined_buffer);
        assert_eq!(ub_buf.storage_action, StorageSlotBindAction::BindBuffer);
        assert!(ub_buf.bind_storage_vertex);
        assert!(!ub_buf.bind_storage_fragment);

        let ub_tex = plan_uniform_buffer_bindings(false, true, false, true, false, true);
        assert_eq!(ub_tex.storage_action, StorageSlotBindAction::BindFallbackTexture);
        assert!(ub_tex.bind_storage_fragment);

        let ub_clr = plan_uniform_buffer_bindings(false, true, true, true, false, false);
        assert_eq!(ub_clr.storage_action, StorageSlotBindAction::ClearTexture);

        // Command buffer status helpers
        assert!(command_buffer_is_finished(MtlCommandBufferStatus::Completed));
        assert!(command_buffer_is_finished(MtlCommandBufferStatus::Error));
        assert!(!command_buffer_is_finished(MtlCommandBufferStatus::Committed));
        assert!(command_buffer_needs_wait(MtlCommandBufferStatus::Scheduled));
        assert!(command_buffer_needs_wait(MtlCommandBufferStatus::Committed));
        assert!(!command_buffer_needs_wait(MtlCommandBufferStatus::Completed));
        assert!(command_buffer_commit_ok(MtlCommandBufferStatus::Committed));
        assert!(!command_buffer_commit_ok(MtlCommandBufferStatus::Error));

        // State machine transitions
        let mut cb = MtlCommandBufferState::new();
        cb.begin_blit_encoder();
        cb.record_blit_op();
        assert_eq!(cb.active_encoder, ActiveEncoderKind::Blit);
        cb.end_blit_encoder();
        cb.begin_render_pass();
        assert_eq!(cb.active_encoder, ActiveEncoderKind::Render);
        cb.draw_is_offscreen = true;
        cb.end_render_pass();
        assert!(!cb.draw_is_offscreen);
        cb.begin_compute_pass();
        cb.end_compute_pass();
        cb.mark_committed();
        assert!(cb.committed);
        assert_eq!(cb.render_pass_count, 1);
        assert_eq!(cb.compute_pass_count, 1);
        assert_eq!(cb.blit_op_count, 1);
        cb.reset();
        assert!(!cb.committed);

        // Queue manager state
        let mut qm = MtlQueueManagerState::new();
        qm.on_new_command_buffer();
        qm.on_submit_result(true);
        qm.on_submit_result(false);
        qm.set_capture_active(true);
        assert_eq!(qm.created_command_buffers, 1);
        assert_eq!(qm.submitted_command_buffers, 1);
        assert_eq!(qm.failed_commits, 1);
        assert!(qm.capture_active);
    }

    #[test]
    fn compare_op_stencil_op_and_blend_exhaustive_mappings() {
        let compare_pairs = [
            (CompareOp::Always, MtlCompareFunction::Always, "T"),
            (CompareOp::Never, MtlCompareFunction::Never, "F"),
            (CompareOp::Greater, MtlCompareFunction::Greater, ">"),
            (CompareOp::GEqual, MtlCompareFunction::GreaterEqual, ">="),
            (CompareOp::Less, MtlCompareFunction::Less, "<"),
            (CompareOp::LEqual, MtlCompareFunction::LessEqual, "<="),
            (CompareOp::Equal, MtlCompareFunction::Equal, "=="),
            (CompareOp::NotEqual, MtlCompareFunction::NotEqual, "!="),
        ];
        for (op, expected_mtl, expected_name) in compare_pairs {
            assert_eq!(compare_op_to_mtl(op), expected_mtl);
            assert_eq!(compare_op_name(op), expected_name);
        }

        let stencil_pairs = [
            (StencilOp::Keep, MtlStencilOperation::Keep),
            (StencilOp::Zero, MtlStencilOperation::Zero),
            (StencilOp::Replace, MtlStencilOperation::Replace),
            (StencilOp::Invert, MtlStencilOperation::Invert),
            (StencilOp::IncWrap, MtlStencilOperation::IncrementWrap),
            (StencilOp::DecWrap, MtlStencilOperation::DecrementWrap),
            (StencilOp::IncClamp, MtlStencilOperation::IncrementClamp),
            (StencilOp::DecClamp, MtlStencilOperation::DecrementClamp),
        ];
        for (op, expected_mtl) in stencil_pairs {
            assert_eq!(stencil_op_to_mtl(op), expected_mtl);
        }

        let blend_coeff_pairs = [
            (BlendCoeff::Zero, MtlBlendFactor::Zero),
            (BlendCoeff::One, MtlBlendFactor::One),
            (BlendCoeff::SC, MtlBlendFactor::SourceColor),
            (BlendCoeff::ISC, MtlBlendFactor::OneMinusSourceColor),
            (BlendCoeff::DC, MtlBlendFactor::DestinationColor),
            (BlendCoeff::IDC, MtlBlendFactor::OneMinusDestinationColor),
            (BlendCoeff::SA, MtlBlendFactor::SourceAlpha),
            (BlendCoeff::ISA, MtlBlendFactor::OneMinusSourceAlpha),
            (BlendCoeff::DA, MtlBlendFactor::DestinationAlpha),
            (BlendCoeff::IDA, MtlBlendFactor::OneMinusDestinationAlpha),
            (BlendCoeff::ConstC, MtlBlendFactor::BlendColor),
            (BlendCoeff::IConstC, MtlBlendFactor::OneMinusBlendColor),
            (BlendCoeff::S2C, MtlBlendFactor::Source1Color),
            (BlendCoeff::IS2C, MtlBlendFactor::OneMinusSource1Color),
            (BlendCoeff::S2A, MtlBlendFactor::Source1Alpha),
            (BlendCoeff::IS2A, MtlBlendFactor::OneMinusSource1Alpha),
            (BlendCoeff::Illegal, MtlBlendFactor::Zero),
        ];
        for (c, expected) in blend_coeff_pairs {
            assert_eq!(blend_coeff_to_mtl(c), expected);
        }

        assert_eq!(blend_equation_to_mtl(BlendEquation::Add), Some(MtlBlendOperation::Add));
        assert_eq!(
            blend_equation_to_mtl(BlendEquation::Subtract),
            Some(MtlBlendOperation::Subtract)
        );
        assert_eq!(
            blend_equation_to_mtl(BlendEquation::ReverseSubtract),
            Some(MtlBlendOperation::ReverseSubtract)
        );
        assert_eq!(blend_equation_to_mtl(BlendEquation::Screen), None);
        assert_eq!(blend_equation_to_mtl(BlendEquation::Illegal), None);
    }

    #[test]
    fn sample_count_and_texture_format_properties() {
        assert_eq!(SampleCount::to_sample_count(0), SampleCount::K1);
        assert_eq!(SampleCount::to_sample_count(1), SampleCount::K1);
        assert_eq!(SampleCount::to_sample_count(3), SampleCount::K2);
        assert_eq!(SampleCount::to_sample_count(4), SampleCount::K4);
        assert_eq!(SampleCount::to_sample_count(7), SampleCount::K4);
        assert_eq!(SampleCount::to_sample_count(8), SampleCount::K8);
        assert_eq!(SampleCount::to_sample_count(32), SampleCount::K16);
        for sc in [
            SampleCount::K1,
            SampleCount::K2,
            SampleCount::K4,
            SampleCount::K8,
            SampleCount::K16,
        ] {
            assert_eq!(SampleCount::from_key_bits(sc.to_key_bits()), Some(sc));
        }

        assert!(TextureFormat::D32FS8.has_depth());
        assert!(TextureFormat::D32FS8.has_stencil());
        assert!(TextureFormat::D32FS8.is_depth_or_stencil());
        assert!(TextureFormat::D16.has_depth());
        assert!(!TextureFormat::D16.has_stencil());
        assert!(!TextureFormat::S8.has_depth());
        assert!(TextureFormat::S8.has_stencil());
        assert!(!TextureFormat::RGBA8.is_depth_or_stencil());
        assert!(TextureFormat::RGB8Etc2.is_compressed());
        assert!(TextureFormat::RGBA8Bc1.is_compressed());
        assert!(!TextureFormat::RGBA8.is_compressed());
    }
}
