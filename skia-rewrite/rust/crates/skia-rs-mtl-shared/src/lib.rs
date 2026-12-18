#![forbid(unsafe_code)]
//! Safe Rust implementation of Skia's Apple Metal Shared & Ganesh Metal Core (`P6B.10`).
//!
//! Replaces 15 upstream `.mm` files:
//! - Shared Metal (`src/gpu/mtl/`): `MtlMemoryAllocatorImpl.mm`, `MtlUtils.mm`
//! - Ganesh Metal Core (`src/gpu/ganesh/mtl/`): `GrMtlCaps.mm`, `GrMtlBackendSurface.mm`,
//!   `GrMtlBackendSemaphore.mm`, `GrMtlAttachment.mm`, `GrMtlBuffer.mm`,
//!   `GrMtlDepthStencil.mm`, `GrMtlFramebuffer.mm`, `GrMtlSampler.mm`, `GrMtlSemaphore.mm`,
//!   `GrMtlTexture.mm`, `GrMtlTextureRenderTarget.mm`, `GrMtlTypesPriv.mm`, `GrMtlUtil.mm`
//!
//! Public types and tables are intentionally reusable by Wave 5 crates
//! (`skia-rs-ganesh-mtl-gpu` and `skia-rs-graphite-mtl`).

pub mod allocator;
pub mod caps;
pub mod depth_stencil;
pub mod formats;
pub mod resources;
pub mod sampler;
pub mod types;

#[cfg(test)]
mod tests {
    use super::*;
    use allocator::*;
    use caps::*;
    use depth_stencil::*;
    use formats::*;
    use resources::*;
    use sampler::*;
    use types::{
        color_channel_flags as ccf, mtl_pixel_format as pf, mtl_resource_options,
        mtl_texture_usage, GrColorFormatDesc, GrColorType, GrColorTypeEncoding, MtlCompareFunction,
        MtlErrorCode, MtlGpuFamily, MtlSamplerAddressMode, MtlSamplerMinMagFilter,
        MtlSamplerMipFilter, MtlStencilOperation, MtlStorageMode, MtlTextureSpec, MtlTextureType,
        SwizzleKey, TextureCompressionType,
    };

    #[test]
    fn pixel_format_shared_metadata_mac_and_ios() {
        // Compressed check
        assert!(mtl_format_is_compressed(pf::ETC2_RGB8, true));
        assert!(mtl_format_is_compressed(pf::ETC2_RGB8, false));
        assert!(mtl_format_is_compressed(pf::BC1_RGBA, true));
        assert!(!mtl_format_is_compressed(pf::BC1_RGBA, false));
        assert!(!mtl_format_is_compressed(pf::RGBA8_UNORM, true));

        // String names
        assert_eq!(mtl_format_to_str(pf::INVALID, true), "Invalid");
        assert_eq!(mtl_format_to_str(pf::RGBA8_UNORM, true), "RGBA8Unorm");
        assert_eq!(mtl_format_to_str(pf::BGRA8_UNORM, true), "BGRA8Unorm");
        assert_eq!(mtl_format_to_str(pf::B5G6R5_UNORM, true), "B5G6R5Unorm");
        assert_eq!(mtl_format_to_str(pf::ABGR4_UNORM, true), "ABGR4Unorm");
        assert_eq!(mtl_format_to_str(pf::ETC2_RGB8, false), "ETC2_RGB8");
        assert_eq!(mtl_format_to_str(pf::BC1_RGBA, true), "BC1_RGBA");
        assert_eq!(mtl_format_to_str(pf::BC1_RGBA, false), "Unknown");
        assert_eq!(mtl_format_to_str(pf::STENCIL8, true), "Stencil8");
        assert_eq!(mtl_format_to_str(9999, true), "Unknown");

        // Channels
        assert_eq!(mtl_format_channels(pf::RGBA8_UNORM, true), ccf::RGBA);
        assert_eq!(mtl_format_channels(pf::R8_UNORM, true), ccf::RED);
        assert_eq!(mtl_format_channels(pf::A8_UNORM, true), ccf::ALPHA);
        assert_eq!(mtl_format_channels(pf::RG8_UNORM, true), ccf::RG);
        assert_eq!(mtl_format_channels(pf::B5G6R5_UNORM, true), ccf::RGB);
        assert_eq!(mtl_format_channels(pf::ETC2_RGB8, true), ccf::RGB);
        assert_eq!(mtl_format_channels(pf::BC1_RGBA, true), ccf::RGBA);
        assert_eq!(mtl_format_channels(pf::BC1_RGBA, false), ccf::NONE);
        assert_eq!(mtl_format_channels(pf::STENCIL8, true), ccf::NONE);

        // Bytes per block
        assert_eq!(mtl_format_bytes_per_block(pf::INVALID, true), 0);
        assert_eq!(mtl_format_bytes_per_block(pf::R8_UNORM, true), 1);
        assert_eq!(mtl_format_bytes_per_block(pf::A8_UNORM, true), 1);
        assert_eq!(mtl_format_bytes_per_block(pf::B5G6R5_UNORM, true), 2);
        assert_eq!(mtl_format_bytes_per_block(pf::RGBA8_UNORM, true), 4);
        assert_eq!(mtl_format_bytes_per_block(pf::RGBA16_FLOAT, true), 8);
        assert_eq!(mtl_format_bytes_per_block(pf::ETC2_RGB8, true), 8);
        assert_eq!(mtl_format_bytes_per_block(pf::BC1_RGBA, true), 8);
        assert_eq!(mtl_format_bytes_per_block(pf::BC1_RGBA, false), 0);
        assert_eq!(mtl_format_bytes_per_block(pf::STENCIL8, true), 1);

        // Compression type
        assert_eq!(
            mtl_format_to_compression_type(pf::ETC2_RGB8, true),
            TextureCompressionType::Etc2Rgb8Unorm
        );
        assert_eq!(
            mtl_format_to_compression_type(pf::BC1_RGBA, true),
            TextureCompressionType::Bc1Rgba8Unorm
        );
        assert_eq!(
            mtl_format_to_compression_type(pf::BC1_RGBA, false),
            TextureCompressionType::None
        );
        assert_eq!(
            mtl_format_to_compression_type(pf::RGBA8_UNORM, true),
            TextureCompressionType::None
        );

        // Stencil bits, sRGB, BGRA8
        assert_eq!(mtl_format_stencil_bits(pf::STENCIL8), 8);
        assert_eq!(mtl_format_stencil_bits(pf::RGBA8_UNORM), 0);
        assert!(mtl_format_is_srgb(pf::RGBA8_UNORM_SRGB));
        assert!(mtl_format_is_srgb(pf::BGRA8_UNORM_SRGB));
        assert!(!mtl_format_is_srgb(pf::RGBA8_UNORM));
        assert!(mtl_format_is_bgra8(pf::BGRA8_UNORM));
        assert!(!mtl_format_is_bgra8(pf::RGBA8_UNORM));
    }

    #[test]
    fn format_desc_matches_upstream() {
        assert_eq!(
            mtl_format_desc(pf::RGBA8_UNORM, true),
            GrColorFormatDesc::make_rgba(8, GrColorTypeEncoding::Unorm)
        );
        assert_eq!(
            mtl_format_desc(pf::RGBA8_UNORM_SRGB, true),
            GrColorFormatDesc::make_rgba(8, GrColorTypeEncoding::SrgbUnorm)
        );
        assert_eq!(
            mtl_format_desc(pf::B5G6R5_UNORM, true),
            GrColorFormatDesc::make_rgb_3(5, 6, 5, GrColorTypeEncoding::Unorm)
        );
        assert_eq!(
            mtl_format_desc(pf::RGB10A2_UNORM, true),
            GrColorFormatDesc::make_rgba_rgb_a(10, 2, GrColorTypeEncoding::Unorm)
        );
        assert_eq!(
            mtl_format_desc(pf::RGBA16_FLOAT, true),
            GrColorFormatDesc::make_rgba(16, GrColorTypeEncoding::Float)
        );
        assert_eq!(
            mtl_format_desc(pf::A8_UNORM, true),
            GrColorFormatDesc::make_alpha(8, GrColorTypeEncoding::Unorm)
        );
        assert!(!mtl_format_desc(pf::ETC2_RGB8, true).is_valid());
        assert!(!mtl_format_desc(pf::BC1_RGBA, true).is_valid());
        assert!(!mtl_format_desc(pf::STENCIL8, true).is_valid());
    }

    #[test]
    fn format_table_indices_and_testing_combos() {
        assert_eq!(format_list(true).len(), 19);
        assert_eq!(format_list(false).len(), 18);
        assert_eq!(format_index(pf::RGBA8_UNORM, true), Some(0));
        assert_eq!(format_index(pf::BC1_RGBA, true), Some(15));
        assert_eq!(format_index(pf::BC1_RGBA, false), None);
        assert_eq!(format_index(pf::INVALID, true), Some(18));
        assert_eq!(format_index(pf::INVALID, false), Some(17));
        assert_eq!(testing_combinations(true).len(), 27);
        assert_eq!(testing_combinations(false).len(), 26);
    }

    #[test]
    fn swizzle_key_roundtrip() {
        assert_eq!(SwizzleKey::from_chars(['r', 'g', 'b', 'a']), SwizzleKey::RGBA);
        assert_eq!(SwizzleKey::from_chars(['r', 'g', 'b', '1']), SwizzleKey::RGB1);
        assert_eq!(
            SwizzleKey::from_chars(['0', '0', '0', 'r']),
            SwizzleKey::ZERO_ZERO_ZERO_R
        );
        assert_eq!(
            SwizzleKey::from_chars(['a', '0', '0', '0']),
            SwizzleKey::A_ZERO_ZERO_ZERO
        );
        assert_eq!(SwizzleKey::from_chars(['r', 'r', 'r', '1']), SwizzleKey::RRR1);
        assert_eq!(SwizzleKey::ZERO_ZERO_ZERO_R.to_chars(), ['0', '0', '0', 'r']);
        assert_eq!(SwizzleKey::A_ZERO_ZERO_ZERO.to_chars(), ['a', '0', '0', '0']);
    }

    #[test]
    fn gpu_family_detection_apple_silicon_mac_intel_and_ios() {
        // Apple Silicon M3 (Apple9 + Apple8 + Apple7 + Mac2)
        let probe_m3 = MtlDeviceProbe {
            family_mask: family_probe_bits::APPLE9
                | family_probe_bits::APPLE8
                | family_probe_bits::APPLE7
                | family_probe_bits::MAC2,
            sample_count_mask: sample_count_bits::SAMPLE_2 | sample_count_bits::SAMPLE_4,
            is_intel_name: false,
            os: MtlOsAvailability::modern_macos(),
            ..Default::default()
        };
        let r_m3 = detect_ganesh_gpu_family(&probe_m3);
        assert_eq!(r_m3.ganesh_family, GaneshMtlGpuFamily::Apple);
        assert_eq!(r_m3.group, 7);
        assert_eq!(r_m3.highest_mtl_family, Some(MtlGpuFamily::Apple9));

        // Intel Mac2
        let probe_intel = MtlDeviceProbe {
            family_mask: family_probe_bits::MAC2 | family_probe_bits::COMMON3,
            sample_count_mask: sample_count_bits::SAMPLE_2
                | sample_count_bits::SAMPLE_4
                | sample_count_bits::SAMPLE_8,
            is_intel_name: true,
            os: MtlOsAvailability::modern_macos(),
            ..Default::default()
        };
        let r_intel = detect_ganesh_gpu_family(&probe_intel);
        assert_eq!(r_intel.ganesh_family, GaneshMtlGpuFamily::MacIntel);
        assert_eq!(r_intel.group, 2);
        assert_eq!(r_intel.highest_mtl_family, Some(MtlGpuFamily::Mac2));
        assert!(r_intel.ganesh_family.is_mac());
        assert!(r_intel.ganesh_family.is_intel());

        // iOS Apple5
        let probe_ios = MtlDeviceProbe {
            family_mask: family_probe_bits::APPLE5 | family_probe_bits::APPLE4,
            sample_count_mask: sample_count_bits::SAMPLE_4,
            is_intel_name: false,
            os: MtlOsAvailability::modern_ios(),
            ..Default::default()
        };
        let r_ios = detect_ganesh_gpu_family(&probe_ios);
        assert_eq!(r_ios.ganesh_family, GaneshMtlGpuFamily::Apple);
        assert_eq!(r_ios.group, 5);
        assert_eq!(r_ios.highest_mtl_family, Some(MtlGpuFamily::Apple5));

        // Legacy fallback when < macOS 10.15
        let probe_legacy = MtlDeviceProbe {
            legacy_feature_set_matched: true,
            legacy_is_apple: false,
            legacy_group: 2,
            os: MtlOsAvailability {
                is_mac_build: true,
                avail_macos_10_15_ios_13: false,
                ..MtlOsAvailability::modern_macos()
            },
            ..Default::default()
        };
        let r_legacy = detect_ganesh_gpu_family(&probe_legacy);
        assert_eq!(r_legacy.ganesh_family, GaneshMtlGpuFamily::Mac);
        assert_eq!(r_legacy.group, 2);
    }

    #[test]
    fn mtl_caps_apple_silicon_vs_intel_mac() {
        let probe_apple = MtlDeviceProbe {
            family_mask: family_probe_bits::APPLE7 | family_probe_bits::APPLE8,
            sample_count_mask: sample_count_bits::SAMPLE_2 | sample_count_bits::SAMPLE_4,
            is_intel_name: false,
            os: MtlOsAvailability::modern_macos(),
            ..Default::default()
        };
        let caps_apple = MtlCapsResolved::from_probe(&probe_apple);
        assert_eq!(caps_apple.max_render_target_size, 16384);
        assert_eq!(caps_apple.transfer_from_buffer_to_buffer_alignment, 1);
        assert_eq!(caps_apple.min_buffer_alignment(), 1);
        assert!(caps_apple.clamp_to_border_support);
        assert!(caps_apple.store_and_multisample_resolve_support);
        assert!(caps_apple.prefer_discardable_msaa_attachment);
        assert!(caps_apple.shader_vector_clamp_min_max_support);
        assert_eq!(caps_apple.sample_counts[..caps_apple.sample_count_len], [1, 2, 4]);
        // Apple GPU supports B5G6R5, ABGR4, ETC2, but NOT BC1
        assert!(caps_apple.is_format_texturable(pf::B5G6R5_UNORM));
        assert!(caps_apple.is_format_texturable(pf::ETC2_RGB8));
        assert!(!caps_apple.is_format_texturable(pf::BC1_RGBA));
        assert_eq!(
            caps_apple.format_from_compression_type(TextureCompressionType::Etc2Rgb8Unorm),
            pf::ETC2_RGB8
        );
        assert_eq!(
            caps_apple.format_from_compression_type(TextureCompressionType::Bc1Rgba8Unorm),
            pf::INVALID
        );
        // R16Unorm on Apple GPU is texturable + renderable (no MSAA) -> max sample count 1
        assert_eq!(caps_apple.max_render_target_sample_count(pf::R16_UNORM), 1);
        assert_eq!(caps_apple.get_render_target_sample_count(4, pf::R16_UNORM), 0);
        assert_eq!(caps_apple.get_render_target_sample_count(1, pf::R16_UNORM), 1);
        assert_eq!(caps_apple.get_render_target_sample_count(3, pf::RGBA8_UNORM), 4);
        assert_eq!(caps_apple.get_render_target_sample_count(8, pf::RGBA8_UNORM), 0);
        // Swizzles
        assert_eq!(
            caps_apple.read_swizzle(pf::R8_UNORM, GrColorType::Alpha8),
            Some(SwizzleKey::ZERO_ZERO_ZERO_R)
        );
        assert_eq!(
            caps_apple.write_swizzle(pf::R8_UNORM, GrColorType::Alpha8),
            Some(SwizzleKey::A_ZERO_ZERO_ZERO)
        );
        assert_eq!(
            caps_apple.read_swizzle(pf::R8_UNORM, GrColorType::Gray8),
            Some(SwizzleKey::RRR1)
        );
        assert_eq!(
            caps_apple.read_swizzle(pf::RGBA8_UNORM, GrColorType::Rgb888x),
            Some(SwizzleKey::RGB1)
        );
        // ColorType -> Format defaults
        assert_eq!(caps_apple.color_type_to_format[GrColorType::Alpha8 as usize], pf::R8_UNORM);
        assert_eq!(caps_apple.color_type_to_format[GrColorType::Bgr565 as usize], pf::B5G6R5_UNORM);
        assert_eq!(caps_apple.color_type_to_format[GrColorType::Rgba8888 as usize], pf::RGBA8_UNORM);

        // Intel Mac2
        let probe_intel = MtlDeviceProbe {
            family_mask: family_probe_bits::MAC2,
            sample_count_mask: sample_count_bits::SAMPLE_2
                | sample_count_bits::SAMPLE_4
                | sample_count_bits::SAMPLE_8,
            is_intel_name: true,
            os: MtlOsAvailability::modern_macos(),
            ..Default::default()
        };
        let caps_intel = MtlCapsResolved::from_probe(&probe_intel);
        assert_eq!(caps_intel.transfer_from_buffer_to_buffer_alignment, 4);
        assert_eq!(caps_intel.buffer_update_data_preserve_alignment, 4);
        assert_eq!(caps_intel.min_buffer_alignment(), 4);
        assert!(!caps_intel.shader_vector_clamp_min_max_support);
        assert!(!caps_intel.store_and_multisample_resolve_support);
        assert!(!caps_intel.prefer_discardable_msaa_attachment);
        assert!(caps_intel.is_format_texturable(pf::BC1_RGBA));
        assert!(!caps_intel.is_format_texturable(pf::ETC2_RGB8));
        assert_eq!(caps_intel.max_render_target_sample_count(pf::R16_UNORM), 8);
        assert_eq!(
            caps_intel.supported_read_pixels_color_type(GrColorType::Rgba8888, pf::BC1_RGBA),
            (GrColorType::Rgba8888, 0)
        );
        assert_eq!(
            caps_intel.supported_read_pixels_color_type(GrColorType::Rgb888x, pf::ETC2_RGB8),
            (GrColorType::Rgb888x, 0)
        );
    }

    #[test]
    fn caps_copy_blit_resolve_and_program_desc() {
        let r0 = IRect::make_xywh(0, 0, 64, 64);
        let r_overlap = IRect::make_xywh(32, 32, 64, 64);
        let r_disjoint = IRect::make_xywh(64, 0, 64, 64);

        // Same object overlapping blit rejected
        assert!(!can_copy_as_blit(
            pf::RGBA8_UNORM,
            1,
            pf::RGBA8_UNORM,
            1,
            r0,
            r_overlap.left,
            r_overlap.top,
            true
        ));
        // Same object disjoint blit allowed
        assert!(can_copy_as_blit(
            pf::RGBA8_UNORM,
            1,
            pf::RGBA8_UNORM,
            1,
            r0,
            r_disjoint.left,
            r_disjoint.top,
            true
        ));
        // Resolve copy: MSAA RT -> single-sample full surface
        assert!(can_copy_surface(
            pf::RGBA8_UNORM,
            1,
            r0,
            pf::RGBA8_UNORM,
            4,
            true,
            64,
            64,
            r0,
            false
        ));
        // Scaling copy rejected
        assert!(!can_copy_surface(
            pf::RGBA8_UNORM,
            1,
            IRect::make_xywh(0, 0, 32, 32),
            pf::RGBA8_UNORM,
            1,
            true,
            64,
            64,
            r0,
            false
        ));

        // Program desc stencil format extraction
        let header = program_desc_mtl_header_words(pf::RGBA8_UNORM, 4, true, pf::STENCIL8, true);
        assert_eq!(header, [pf::RGBA8_UNORM, 4, pf::STENCIL8, 1]);
        assert_eq!(extract_stencil_pixel_format_from_desc(&header), pf::STENCIL8);
        assert_eq!(extract_stencil_pixel_format_from_desc(&[70, 1]), pf::INVALID);
    }

    #[test]
    fn depth_stencil_descriptor_and_key() {
        // Disabled -> zeroed key
        let disabled = plan_depth_stencil(
            true,
            false,
            StencilFaceInput::default(),
            StencilFaceInput::default(),
        );
        assert!(!disabled.enabled);
        assert_eq!(disabled.key, MtlDepthStencilKey::default());

        // Single-sided mirrors front into back
        let face = StencilFaceInput {
            test: GrStencilTest::NotEqual as u16,
            pass_op: GrStencilOp::IncWrap as u8,
            fail_op: GrStencilOp::Replace as u8,
            test_mask: 0x0f,
            write_mask: 0xff,
        };
        let single = plan_depth_stencil(false, false, face, StencilFaceInput::default());
        assert!(single.enabled);
        assert!(!single.two_sided);
        assert_eq!(single.front.compare_function, MtlCompareFunction::NotEqual);
        assert_eq!(
            single.front.depth_stencil_pass_op,
            MtlStencilOperation::IncrementWrap
        );
        assert_eq!(single.front.stencil_failure_op, MtlStencilOperation::Replace);
        assert_eq!(single.front, single.back);
        assert_eq!(single.key.front, single.key.back);
        assert_eq!(single.key.front.read_mask, 0x0f);
        assert_eq!(single.key.front.write_mask, 0xff);
        assert_eq!(single.key.front.ops, 7 | (4 << 3) | (2 << 6));

        // Two-sided preserves distinct front and back
        let back = StencilFaceInput {
            test: GrStencilTest::Less as u16,
            pass_op: GrStencilOp::DecClamp as u8,
            fail_op: GrStencilOp::Zero as u8,
            test_mask: 0x33,
            write_mask: 0x55,
        };
        let two = plan_depth_stencil(false, true, face, back);
        assert!(two.two_sided);
        assert_ne!(two.key.front, two.key.back);
        assert_eq!(two.back.compare_function, MtlCompareFunction::Less);
        assert_eq!(
            two.back.depth_stencil_pass_op,
            MtlStencilOperation::DecrementClamp
        );
        assert_eq!(two.back.stencil_failure_op, MtlStencilOperation::Zero);
    }

    #[test]
    fn sampler_descriptor_and_key_match_skia_layout() {
        let input = SamplerStateInput {
            wrap_x: SamplerWrapMode::Repeat,
            wrap_y: SamplerWrapMode::ClampToBorder,
            filter: SamplerFilter::Linear,
            mipmap_mode: SamplerMipmapMode::Linear,
            max_aniso: 32,
        };
        let plan_mac = plan_sampler_descriptor(input, true);
        assert_eq!(plan_mac.r_address_mode, MtlSamplerAddressMode::ClampToEdge);
        assert_eq!(plan_mac.s_address_mode, MtlSamplerAddressMode::Repeat);
        assert_eq!(
            plan_mac.t_address_mode,
            MtlSamplerAddressMode::ClampToBorderColor
        );
        assert_eq!(plan_mac.min_filter, MtlSamplerMinMagFilter::Linear);
        assert_eq!(plan_mac.mag_filter, MtlSamplerMinMagFilter::Linear);
        assert_eq!(plan_mac.mip_filter, MtlSamplerMipFilter::Linear);
        assert_eq!(plan_mac.max_anisotropy, 16); // clamped to Metal max 16
        assert!(plan_mac.normalized_coordinates);
        assert_eq!(plan_mac.compare_function, MtlCompareFunction::Never);

        // Verify exact bit-packing of GrSamplerState::asKey(true)
        // wrapX=1 (bits 0..2), wrapY=3 (bits 2..4), maxAniso=32 (bits 4..15), filter=1 (bit 15), mip=2 (bits 16..18)
        let expected_key = 1u32 | (3u32 << 2) | (32u32 << 4) | (1u32 << 15) | (2u32 << 16);
        assert_eq!(plan_mac.key, expected_key);

        // Without clamp-to-border support (iOS), falls back to ClampToEdge
        let plan_ios = plan_sampler_descriptor(input, false);
        assert_eq!(plan_ios.t_address_mode, MtlSamplerAddressMode::ClampToEdge);
    }

    #[test]
    fn memory_allocator_lifecycle_and_texture_estimation() {
        let mut alloc = MtlMemoryAllocatorState::new();
        let b_plan = alloc.plan_buffer_alloc(MtlBufferAllocRequest {
            length: 4096,
            resource_options: mtl_resource_options::STORAGE_MODE_SHARED as u64,
        });
        assert_eq!(b_plan.strategy, MtlAllocStrategy::DedicatedDevice);
        assert_eq!(b_plan.estimated_bytes, 4096);

        let t_plan = alloc.plan_texture_alloc(
            MtlTextureAllocRequest {
                width: 64,
                height: 64,
                depth: 1,
                mip_level_count: 2,
                sample_count: 1,
                array_length: 1,
                pixel_format: pf::RGBA8_UNORM,
                usage: mtl_texture_usage::SHADER_READ,
                storage_mode: MtlStorageMode::Private as u32,
            },
            true,
        );
        // 64*64*4 + 32*32*4 = 16384 + 4096 = 20480
        assert_eq!(t_plan.estimated_bytes, 20480);
        let stats = alloc.stats();
        assert_eq!(stats.active_allocations, 2);
        assert_eq!(stats.active_bytes, 4096 + 20480);
        assert_eq!(stats.peak_bytes, 4096 + 20480);

        assert!(alloc.free_alloc(b_plan.alloc_id));
        assert!(!alloc.free_alloc(b_plan.alloc_id)); // double-free is a no-op
        assert_eq!(alloc.stats().active_allocations, 1);
        assert_eq!(alloc.stats().active_bytes, 20480);
        assert_eq!(alloc.stats().peak_bytes, 4096 + 20480);
    }

    #[test]
    fn resource_planners_attachment_buffer_surface_and_shader() {
        // Attachments
        let st = plan_stencil_attachment(true);
        assert_eq!(st.mtl_texture_usage, mtl_texture_usage::RENDER_TARGET);
        assert_eq!(st.mtl_storage_mode, MtlStorageMode::Private as u32);
        assert_eq!(
            attachment_debug_label_cstr_bytes(st.attachment_usages, 1),
            b"Stencil\0"
        );

        let tex_rt = plan_texture_attachment(true, true);
        assert_eq!(
            tex_rt.mtl_texture_usage,
            mtl_texture_usage::SHADER_READ | mtl_texture_usage::RENDER_TARGET
        );
        assert_eq!(
            attachment_debug_label_cstr_bytes(tex_rt.attachment_usages, 4),
            b"MSAA TextureRenderTarget\0"
        );

        let desc = plan_attachment_descriptor(128, 64, 4, pf::RGBA8_UNORM, 1, 5, 2);
        assert_eq!(desc.texture_type, MtlTextureType::Type2DMultisample);

        // Buffers
        let mac_dyn = plan_buffer_alloc(13, GrAccessPattern::Dynamic, true, true, 4, true);
        assert!(mac_dyn.is_dynamic);
        assert_eq!(mac_dyn.resource_options, mtl_resource_options::STORAGE_MODE_MANAGED);
        assert_eq!(mac_dyn.aligned_size, 16);
        assert!(should_notify_buffer_modified(true, true, true, 16));
        assert!(!should_notify_buffer_modified(true, true, false, 16));

        let apple_dyn = plan_buffer_alloc(13, GrAccessPattern::Stream, true, false, 1, true);
        assert_eq!(apple_dyn.resource_options, mtl_resource_options::STORAGE_MODE_SHARED);
        assert_eq!(apple_dyn.aligned_size, 13);

        let static_buf = plan_buffer_alloc(0, GrAccessPattern::Static, true, true, 4, true);
        assert!(!static_buf.is_dynamic);
        assert!(!static_buf.should_allocate);
        assert_eq!(static_buf.resource_options, mtl_resource_options::STORAGE_MODE_PRIVATE);

        let xfer = plan_static_buffer_update(6, 10, 4);
        assert_eq!(xfer.prefix_remainder, 2);
        assert_eq!(xfer.aligned_dst_offset, 4);
        assert_eq!(xfer.transfer_size, 12);

        // TextureSpec -> SurfaceInfo
        let spec = MtlTextureSpec {
            format: pf::RGBA8_UNORM,
            usage: mtl_texture_usage::SHADER_READ,
            storage_mode: MtlStorageMode::Private as u32,
        };
        let info = types::texture_spec_to_surface_info(spec, 4, 3, false);
        assert_eq!(info.sample_count, 4);
        assert_eq!(info.level_count, 3);
        assert_eq!(info.format, pf::RGBA8_UNORM);
        assert!(!info.is_protected);

        // Shader compile plan & label helper
        let sc = plan_shader_compile();
        assert_eq!(sc.timeout_ns, 1_000_000_000);
        assert_eq!(sc.timeout_ms, 1000);
        assert_eq!(sc.timeout_error_code, MtlErrorCode::Timeout);
        assert_eq!(format_skia_mtl_label("Foo"), "_Skia_Foo");
    }

    #[test]
    fn gpu_family_all_tiers_and_from_raw_roundtrip() {
        let all = [
            (1001, MtlGpuFamily::Apple1, true, false, false, 1),
            (1002, MtlGpuFamily::Apple2, true, false, false, 2),
            (1003, MtlGpuFamily::Apple3, true, false, false, 3),
            (1004, MtlGpuFamily::Apple4, true, false, false, 4),
            (1005, MtlGpuFamily::Apple5, true, false, false, 5),
            (1006, MtlGpuFamily::Apple6, true, false, false, 6),
            (1007, MtlGpuFamily::Apple7, true, false, false, 7),
            (1008, MtlGpuFamily::Apple8, true, false, false, 8),
            (1009, MtlGpuFamily::Apple9, true, false, false, 9),
            (2001, MtlGpuFamily::Mac1, false, true, false, 1),
            (2002, MtlGpuFamily::Mac2, false, true, false, 2),
            (3001, MtlGpuFamily::Common1, false, false, true, 1),
            (3002, MtlGpuFamily::Common2, false, false, true, 2),
            (3003, MtlGpuFamily::Common3, false, false, true, 3),
            (4001, MtlGpuFamily::MacCatalyst1, false, true, false, 1),
            (4002, MtlGpuFamily::MacCatalyst2, false, true, false, 2),
        ];
        for (raw, fam, is_apple, is_mac, is_common, grp) in all {
            assert_eq!(MtlGpuFamily::from_raw(raw), Some(fam));
            assert_eq!(fam.is_apple(), is_apple);
            assert_eq!(fam.is_mac(), is_mac);
            assert_eq!(fam.is_common(), is_common);
            assert_eq!(fam.group(), grp);
        }
        assert_eq!(MtlGpuFamily::from_raw(9999), None);
        assert_eq!(
            detect_highest_mtl_family(family_probe_bits::COMMON2 | family_probe_bits::COMMON1),
            Some(MtlGpuFamily::Common2)
        );
        assert_eq!(
            detect_highest_mtl_family(family_probe_bits::MAC_CATALYST1),
            Some(MtlGpuFamily::MacCatalyst1)
        );
        assert_eq!(detect_highest_mtl_family(0), None);
    }

    #[test]
    fn caps_tier_thresholds_apple2_vs_apple3_and_mac1_vs_mac2() {
        // Apple2 on iOS: 8192 max RT size, no instancing, no store+resolve, RGB10A2 not renderable
        let probe_a2 = MtlDeviceProbe {
            family_mask: family_probe_bits::APPLE2 | family_probe_bits::APPLE1,
            sample_count_mask: sample_count_bits::SAMPLE_4,
            os: MtlOsAvailability::modern_ios(),
            ..Default::default()
        };
        let caps_a2 = MtlCapsResolved::from_probe(&probe_a2);
        assert_eq!(caps_a2.gpu_family, GaneshMtlGpuFamily::Apple);
        assert_eq!(caps_a2.family_group, 2);
        assert_eq!(caps_a2.max_render_target_size, 8192);
        assert!(!caps_a2.draw_instanced_support);
        assert!(!caps_a2.native_draw_indirect_support);
        assert!(!caps_a2.store_and_multisample_resolve_support);
        assert!(caps_a2.prefer_discardable_msaa_attachment);
        assert!(!caps_a2.clamp_to_border_support);
        assert!(caps_a2.is_format_texturable(pf::RGB10A2_UNORM));
        assert!(!caps_a2.is_format_renderable(pf::RGB10A2_UNORM, 1));
        // iOS compressed read-pixels returns kUnknown (skbug.com/40041169)
        assert_eq!(
            caps_a2.supported_read_pixels_color_type(GrColorType::Rgb888x, pf::ETC2_RGB8),
            (GrColorType::Unknown, 0)
        );

        // Apple3 on iOS: 16384 max RT size, instancing + store+resolve enabled, RGB10A2 renderable
        let probe_a3 = MtlDeviceProbe {
            family_mask: family_probe_bits::APPLE3 | family_probe_bits::APPLE2,
            sample_count_mask: sample_count_bits::SAMPLE_4,
            os: MtlOsAvailability::modern_ios(),
            ..Default::default()
        };
        let caps_a3 = MtlCapsResolved::from_probe(&probe_a3);
        assert_eq!(caps_a3.family_group, 3);
        assert_eq!(caps_a3.max_render_target_size, 16384);
        assert!(caps_a3.draw_instanced_support);
        assert!(caps_a3.store_and_multisample_resolve_support);
        assert!(caps_a3.is_format_renderable(pf::RGB10A2_UNORM, 4));

        // Mac1: BGR10A2 is texturable only (not renderable)
        let probe_m1 = MtlDeviceProbe {
            family_mask: family_probe_bits::MAC1,
            sample_count_mask: sample_count_bits::SAMPLE_4,
            os: MtlOsAvailability::modern_macos(),
            ..Default::default()
        };
        let caps_m1 = MtlCapsResolved::from_probe(&probe_m1);
        assert_eq!(caps_m1.gpu_family, GaneshMtlGpuFamily::Mac);
        assert_eq!(caps_m1.family_group, 1);
        assert!(caps_m1.is_format_texturable(pf::BGR10A2_UNORM));
        assert!(!caps_m1.is_format_renderable(pf::BGR10A2_UNORM, 1));
        assert_eq!(caps_m1.gpu_family.dump_json_cstr_bytes(), b"Mac\0");
        assert_eq!(GaneshMtlGpuFamily::Apple.dump_json_cstr_bytes(), b"Apple\0");
        assert_eq!(GaneshMtlGpuFamily::MacIntel.dump_json_cstr_bytes(), b"unknown\0");
    }

    #[test]
    fn caps_surface_read_write_dst_copy_and_discardable_msaa() {
        assert!(surface_supports_write_pixels(false, 1, true));
        assert!(surface_supports_write_pixels(true, 1, true));
        assert!(!surface_supports_write_pixels(true, 4, true));
        assert!(!surface_supports_write_pixels(true, 1, false));

        assert_eq!(
            surface_supports_read_pixels(true, pf::ETC2_RGB8, true, false, 1, false),
            SurfaceReadPixelsSupport::CopyToTexture2D
        );
        assert_eq!(
            surface_supports_read_pixels(false, 0, true, true, 4, false),
            SurfaceReadPixelsSupport::CopyToTexture2D
        );
        assert_eq!(
            surface_supports_read_pixels(false, 0, true, true, 4, true),
            SurfaceReadPixelsSupport::Supported
        );
        assert_eq!(
            surface_supports_read_pixels(true, pf::RGBA8_UNORM, true, false, 1, false),
            SurfaceReadPixelsSupport::Supported
        );

        let r1 = dst_copy_restrictions(true, 1);
        assert!(!r1.must_copy_whole_src && !r1.rects_must_match);
        let r4 = dst_copy_restrictions(true, 4);
        assert!(r4.must_copy_whole_src && r4.rects_must_match);

        assert!(render_target_supports_discardable_msaa(true, false, 4, true));
        assert!(!render_target_supports_discardable_msaa(true, true, 4, true));
        assert!(!render_target_supports_discardable_msaa(false, false, 4, true));
        assert!(!render_target_supports_discardable_msaa(true, false, 1, true));
        assert!(!render_target_supports_discardable_msaa(true, false, 4, false));
    }

    #[test]
    fn stencil_all_ops_and_tests_mapped() {
        let ops = [
            (GrStencilOp::Keep, MtlStencilOperation::Keep),
            (GrStencilOp::Zero, MtlStencilOperation::Zero),
            (GrStencilOp::Replace, MtlStencilOperation::Replace),
            (GrStencilOp::Invert, MtlStencilOperation::Invert),
            (GrStencilOp::IncWrap, MtlStencilOperation::IncrementWrap),
            (GrStencilOp::DecWrap, MtlStencilOperation::DecrementWrap),
            (GrStencilOp::IncClamp, MtlStencilOperation::IncrementClamp),
            (GrStencilOp::DecClamp, MtlStencilOperation::DecrementClamp),
        ];
        for (g, m) in ops {
            assert_eq!(stencil_op_to_mtl(g), m);
        }
        let tests = [
            (GrStencilTest::Always, MtlCompareFunction::Always),
            (GrStencilTest::Never, MtlCompareFunction::Never),
            (GrStencilTest::Greater, MtlCompareFunction::Greater),
            (GrStencilTest::GEqual, MtlCompareFunction::GreaterEqual),
            (GrStencilTest::Less, MtlCompareFunction::Less),
            (GrStencilTest::LEqual, MtlCompareFunction::LessEqual),
            (GrStencilTest::Equal, MtlCompareFunction::Equal),
            (GrStencilTest::NotEqual, MtlCompareFunction::NotEqual),
        ];
        for (g, m) in tests {
            assert_eq!(stencil_test_to_mtl(g), m);
        }
    }

    #[test]
    fn sampler_aniso_clamping_and_all_wrap_and_mip_modes() {
        assert_eq!(
            wrap_mode_to_mtl_address(SamplerWrapMode::Clamp, true),
            MtlSamplerAddressMode::ClampToEdge
        );
        assert_eq!(
            wrap_mode_to_mtl_address(SamplerWrapMode::Repeat, true),
            MtlSamplerAddressMode::Repeat
        );
        assert_eq!(
            wrap_mode_to_mtl_address(SamplerWrapMode::MirrorRepeat, true),
            MtlSamplerAddressMode::MirrorRepeat
        );
        assert_eq!(
            wrap_mode_to_mtl_address(SamplerWrapMode::ClampToBorder, true),
            MtlSamplerAddressMode::ClampToBorderColor
        );
        assert_eq!(
            wrap_mode_to_mtl_address(SamplerWrapMode::ClampToBorder, false),
            MtlSamplerAddressMode::ClampToEdge
        );
        assert_eq!(
            mipmap_mode_to_mtl(SamplerMipmapMode::None),
            MtlSamplerMipFilter::NotMipmapped
        );
        assert_eq!(
            mipmap_mode_to_mtl(SamplerMipmapMode::Nearest),
            MtlSamplerMipFilter::Nearest
        );
        assert_eq!(
            mipmap_mode_to_mtl(SamplerMipmapMode::Linear),
            MtlSamplerMipFilter::Linear
        );

        let zero_aniso = plan_sampler_descriptor(
            SamplerStateInput {
                wrap_x: SamplerWrapMode::Clamp,
                wrap_y: SamplerWrapMode::Clamp,
                filter: SamplerFilter::Nearest,
                mipmap_mode: SamplerMipmapMode::None,
                max_aniso: 0,
            },
            true,
        );
        assert_eq!(zero_aniso.max_anisotropy, 1);
    }

    #[test]
    fn allocator_compressed_texture_estimation_and_all_buffer_labels() {
        // 10x10 ETC2_RGB8 -> 3x3 blocks * 8 bytes = 72 bytes
        let bytes = estimate_texture_bytes(
            &MtlTextureAllocRequest {
                width: 10,
                height: 10,
                depth: 1,
                mip_level_count: 1,
                sample_count: 1,
                array_length: 1,
                pixel_format: pf::ETC2_RGB8,
                usage: mtl_texture_usage::SHADER_READ,
                storage_mode: MtlStorageMode::Private as u32,
            },
            true,
        );
        assert_eq!(bytes, 72);

        assert_eq!(GrGpuBufferType::Vertex.debug_label_cstr_bytes(), b"Vertex\0");
        assert_eq!(GrGpuBufferType::Index.debug_label_cstr_bytes(), b"Index\0");
        assert_eq!(
            GrGpuBufferType::DrawIndirect.debug_label_cstr_bytes(),
            b"Indirect\0"
        );
        assert_eq!(
            GrGpuBufferType::XferCpuToGpu.debug_label_cstr_bytes(),
            b"Xfer CPU to GPU\0"
        );
        assert_eq!(
            GrGpuBufferType::XferGpuToCpu.debug_label_cstr_bytes(),
            b"Xfer GPU to CPU\0"
        );
        assert_eq!(GrGpuBufferType::Uniform.debug_label_cstr_bytes(), b"Uniform\0");

        // Verify all 37 GrColorType discriminants round-trip
        for i in 0..types::GR_COLOR_TYPE_COUNT as u32 {
            let ct = GrColorType::from_u32(i).expect("valid GrColorType");
            if i == 0 {
                assert_eq!(ct.bytes_per_pixel(), 0);
            } else {
                assert!(ct.bytes_per_pixel() > 0);
            }
        }
        assert_eq!(GrColorType::from_u32(37), None);
    }
}
