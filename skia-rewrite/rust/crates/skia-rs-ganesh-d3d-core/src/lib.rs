#![forbid(unsafe_code)]

//! Safe Rust core logic for Skia Ganesh Direct3D 12 (`P6B.5`).
//!
//! Replaces the 16 Ganesh D3D12 core C++ files:
//! - `GrD3DCaps.cpp`
//! - `GrD3DBackendSurface.cpp`
//! - `GrD3DBackendSemaphore.cpp`
//! - `GrD3DAttachment.cpp`
//! - `GrD3DBuffer.cpp`
//! - `GrD3DTexture.cpp`
//! - `GrD3DTextureRenderTarget.cpp`
//! - `GrD3DTextureResource.cpp`
//! - `GrD3DCpuDescriptorManager.cpp`
//! - `GrD3DDescriptorHeap.cpp`
//! - `GrD3DDescriptorTableManager.cpp`
//! - `GrD3DRootSignature.cpp`
//! - `GrD3DAMDMemoryAllocator.cpp`
//! - `GrD3DTypesMinimal.cpp`
//! - `GrD3DTypesPriv.cpp`
//! - `GrD3DUtil.cpp`

pub mod caps;
pub mod descriptors;
pub mod resource_state;
pub mod root_signature;
pub mod types;

#[cfg(test)]
mod tests {
    use super::caps::*;
    use super::descriptors::*;
    use super::resource_state::*;
    use super::root_signature::*;
    use super::types::*;

    #[test]
    fn dxgi_format_table_indices_and_metadata() {
        assert_eq!(DXGI_FORMATS.len(), NUM_DXGI_FORMATS);
        for (i, &fmt) in DXGI_FORMATS.iter().enumerate() {
            assert_eq!(dxgi_format_index(fmt), Some(i));
            assert!(dxgi_format_bytes_per_block(fmt) > 0);
            assert_ne!(dxgi_format_name(fmt), "Unknown");
        }
        assert_eq!(dxgi_format_index(DXGI_FORMAT_UNKNOWN), None);
        assert!(dxgi_format_is_compressed(DXGI_FORMAT_BC1_UNORM));
        assert!(!dxgi_format_is_compressed(DXGI_FORMAT_R8G8B8A8_UNORM));
        assert!(dxgi_format_is_srgb(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB));
        assert!(!dxgi_format_is_srgb(DXGI_FORMAT_R8G8B8A8_UNORM));
        assert_eq!(
            dxgi_format_compression_type(DXGI_FORMAT_BC1_UNORM),
            TextureCompressionType::Bc1Rgba8Unorm
        );
        assert_eq!(
            dxgi_format_compression_type(DXGI_FORMAT_R8G8B8A8_UNORM),
            TextureCompressionType::None
        );
        assert_eq!(dxgi_format_stencil_bits(DXGI_FORMAT_D24_UNORM_S8_UINT), 8);
        assert_eq!(dxgi_format_stencil_bits(DXGI_FORMAT_D32_FLOAT_S8X24_UINT), 8);
        assert_eq!(dxgi_format_stencil_bits(DXGI_FORMAT_R8G8B8A8_UNORM), 0);
        assert_eq!(dxgi_format_stencil_total_bits(DXGI_FORMAT_D24_UNORM_S8_UINT), 32);
        assert_eq!(dxgi_format_stencil_total_bits(DXGI_FORMAT_D32_FLOAT_S8X24_UINT), 64);
        assert_eq!(dxgi_format_channels(DXGI_FORMAT_B5G6R5_UNORM), COLOR_CHANNEL_RGB);
        assert_eq!(dxgi_format_channels(DXGI_FORMAT_R8_UNORM), COLOR_CHANNEL_RED);
        assert_eq!(dxgi_format_channels(DXGI_FORMAT_R8G8_UNORM), COLOR_CHANNEL_RG);
        assert_eq!(dxgi_format_channels(DXGI_FORMAT_R8G8B8A8_UNORM), COLOR_CHANNEL_RGBA);
        assert_eq!(dxgi_format_channels(DXGI_FORMAT_D24_UNORM_S8_UINT), 0);

        let desc_565 = dxgi_format_color_desc(DXGI_FORMAT_B5G6R5_UNORM);
        assert!(desc_565.is_valid);
        assert_eq!((desc_565.r_bits, desc_565.g_bits, desc_565.b_bits, desc_565.a_bits), (5, 6, 5, 0));
        assert_eq!(desc_565.encoding, ColorTypeEncoding::Unorm);

        let desc_srgb = dxgi_format_color_desc(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB);
        assert_eq!(desc_srgb.encoding, ColorTypeEncoding::SrgbUnorm);
        assert!(!dxgi_format_color_desc(DXGI_FORMAT_BC1_UNORM).is_valid);
        assert!(!dxgi_format_color_desc(DXGI_FORMAT_D24_UNORM_S8_UINT).is_valid);
    }

    #[test]
    fn swizzle_keys_match_skia_encoding() {
        assert_eq!(SWIZZLE_RGBA, 0x3210);
        assert_eq!(SWIZZLE_RGB1, 0x5210);
        assert_eq!(SWIZZLE_000R, 0x0444);
        assert_eq!(SWIZZLE_A000, 0x4443);
        assert_eq!(SWIZZLE_RRR1, 0x5000);
        assert_eq!(SWIZZLE_ARGB, 0x2103);
        assert_eq!(SWIZZLE_GBAR, 0x0321);
    }

    #[test]
    fn caps_core_resolution_tiers_and_vendors() {
        let tier1_fl11 = D3dCapsDeviceInput {
            max_feature_level: D3D_FEATURE_LEVEL_11_0,
            vendor_id: D3D_VENDOR_QUALCOMM,
            resource_binding_tier: D3D12_RESOURCE_BINDING_TIER_1,
            conservative_rasterization_tier: 0,
            min_precision_support: 0,
            standard_swizzle_64kb_supported: false,
            programmable_sample_positions_tier: 0,
            disable_driver_correctness_workarounds: false,
        };
        let c1 = resolve_caps_core(&tier1_fl11);
        assert_eq!(c1.max_per_stage_srv, 128);
        assert_eq!(c1.max_per_stage_uav, 8);
        assert_eq!(c1.max_fragment_samplers, 16);
        assert!(!c1.prefer_flat_interpolation);
        assert!(c1.half_is_32_bits);
        assert!(!c1.conservative_raster_support);
        assert!(!c1.resolve_subresource_region_support);
        assert_eq!(c1.transfer_buffer_row_bytes_alignment, 256);

        let tier1_fl12 = D3dCapsDeviceInput {
            max_feature_level: D3D_FEATURE_LEVEL_12_0,
            vendor_id: D3D_VENDOR_NVIDIA,
            resource_binding_tier: D3D12_RESOURCE_BINDING_TIER_1,
            conservative_rasterization_tier: 1,
            min_precision_support: 1,
            standard_swizzle_64kb_supported: true,
            programmable_sample_positions_tier: 2,
            disable_driver_correctness_workarounds: false,
        };
        let c2 = resolve_caps_core(&tier1_fl12);
        assert_eq!(c2.max_per_stage_uav, 64);
        assert!(c2.prefer_flat_interpolation);
        assert!(!c2.half_is_32_bits);
        assert!(c2.conservative_raster_support);
        assert!(c2.standard_swizzle_layout_support);
        assert!(c2.resolve_subresource_region_support);

        let tier2 = D3dCapsDeviceInput {
            resource_binding_tier: D3D12_RESOURCE_BINDING_TIER_2,
            ..tier1_fl12
        };
        let c3 = resolve_caps_core(&tier2);
        assert_eq!(c3.max_per_stage_srv, 2032);
        assert_eq!(c3.max_per_stage_uav, 2032);
        assert_eq!(c3.max_fragment_samplers, 2032);
    }

    #[test]
    fn caps_format_table_and_queries() {
        let all_support = D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE
            | D3D12_FORMAT_SUPPORT1_RENDER_TARGET
            | D3D12_FORMAT_SUPPORT1_BLENDABLE
            | D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET
            | D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RESOLVE
            | D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW;
        let mut support1 = [all_support; NUM_DXGI_FORMATS];
        // BC1 is texturable only (not renderable)
        support1[dxgi_format_index(DXGI_FORMAT_BC1_UNORM).unwrap()] =
            D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE;
        let sample_masks = [0b01111u8; NUM_DXGI_FORMATS]; // 1, 2, 4, 8

        let caps = D3dCapsState::new(&D3dCapsDeviceInput::default(), &support1, &sample_masks, true);
        assert_eq!(caps.preferred_stencil_format, DXGI_FORMAT_D24_UNORM_S8_UINT);

        assert!(caps.is_format_texturable(DXGI_FORMAT_R8G8B8A8_UNORM));
        assert!(caps.is_format_texturable(DXGI_FORMAT_BC1_UNORM));
        assert!(caps.is_format_renderable(DXGI_FORMAT_R8G8B8A8_UNORM, 4));
        assert!(!caps.is_format_renderable(DXGI_FORMAT_R8G8B8A8_UNORM, 16));
        assert!(!caps.is_format_renderable(DXGI_FORMAT_BC1_UNORM, 1));
        assert!(caps.is_format_unordered_accessible(DXGI_FORMAT_R8G8B8A8_UNORM));
        assert!(!caps.is_format_unordered_accessible(DXGI_FORMAT_BC1_UNORM));

        assert_eq!(caps.get_render_target_sample_count(0, DXGI_FORMAT_R8G8B8A8_UNORM), 1);
        assert_eq!(caps.get_render_target_sample_count(3, DXGI_FORMAT_R8G8B8A8_UNORM), 4);
        assert_eq!(caps.get_render_target_sample_count(8, DXGI_FORMAT_R8G8B8A8_UNORM), 8);
        assert_eq!(caps.get_render_target_sample_count(16, DXGI_FORMAT_R8G8B8A8_UNORM), 0);
        assert_eq!(caps.max_render_target_sample_count(DXGI_FORMAT_R8G8B8A8_UNORM), 8);

        assert!(caps.is_format_as_color_type_renderable(
            GrColorType::Rgba8888,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            4
        ));
        assert!(!caps.is_format_as_color_type_renderable(
            GrColorType::Rgb888x,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1
        ));
        assert_eq!(
            caps.get_read_swizzle(DXGI_FORMAT_R8_UNORM, GrColorType::Alpha8),
            Some(SWIZZLE_000R)
        );
        assert_eq!(
            caps.get_write_swizzle(DXGI_FORMAT_R8_UNORM, GrColorType::Alpha8),
            Some(SWIZZLE_A000)
        );
        assert_eq!(
            caps.get_read_swizzle(DXGI_FORMAT_B4G4R4A4_UNORM, GrColorType::Abgr4444),
            Some(SWIZZLE_ARGB)
        );
        assert_eq!(
            caps.get_write_swizzle(DXGI_FORMAT_B4G4R4A4_UNORM, GrColorType::Abgr4444),
            Some(SWIZZLE_GBAR)
        );
        assert_eq!(
            caps.get_format_from_color_type(GrColorType::Rgba8888),
            DXGI_FORMAT_R8G8B8A8_UNORM
        );
        assert_eq!(
            caps.get_format_from_color_type(GrColorType::RgbaF32),
            DXGI_FORMAT_UNKNOWN
        );
        assert_eq!(
            caps.backend_format_from_compression_type(TextureCompressionType::Bc1Rgba8Unorm),
            DXGI_FORMAT_BC1_UNORM
        );
        assert_eq!(
            caps.backend_format_from_compression_type(TextureCompressionType::Etc2Rgb8Unorm),
            DXGI_FORMAT_UNKNOWN
        );
        assert_eq!(
            caps.supported_write_pixels_color_type(
                GrColorType::Rgba8888,
                DXGI_FORMAT_R8G8B8A8_UNORM
            ),
            (GrColorType::Rgba8888, 512)
        );
        assert_eq!(
            caps.supported_read_pixels_color_type(
                GrColorType::Rgba8888,
                DXGI_FORMAT_BC1_UNORM
            ),
            (GrColorType::Rgba8888, 0)
        );
        assert_eq!(TESTING_COMBINATIONS.len(), 24);
    }

    #[test]
    fn copy_and_read_write_surface_rules() {
        assert!(can_copy_texture(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            0
        ));
        assert!(!can_copy_texture(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            4
        ));
        assert!(can_copy_as_resolve(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            4
        ));
        assert!(!can_copy_as_resolve(
            DXGI_FORMAT_R8G8B8A8_UNORM,
            4,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            4
        ));
        assert!(can_copy_surface(
            64,
            64,
            64,
            64,
            false,
            false,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            4
        ));
        // Scaling copy forbidden
        assert!(!can_copy_surface(
            64,
            64,
            32,
            32,
            false,
            false,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1
        ));
        // Protected -> unprotected forbidden
        assert!(!can_copy_surface(
            64,
            64,
            64,
            64,
            true,
            false,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1,
            DXGI_FORMAT_R8G8B8A8_UNORM,
            1
        ));

        assert_eq!(
            surface_supports_read_pixels(true, true, DXGI_FORMAT_R8G8B8A8_UNORM, false, 1),
            SurfaceReadPixelsSupport::Unsupported
        );
        assert_eq!(
            surface_supports_read_pixels(false, true, DXGI_FORMAT_BC1_UNORM, false, 1),
            SurfaceReadPixelsSupport::CopyToTexture2D
        );
        assert_eq!(
            surface_supports_read_pixels(false, false, DXGI_FORMAT_R8G8B8A8_UNORM, true, 4),
            SurfaceReadPixelsSupport::CopyToTexture2D
        );
        assert_eq!(
            surface_supports_read_pixels(false, false, DXGI_FORMAT_R8G8B8A8_UNORM, true, 1),
            SurfaceReadPixelsSupport::Supported
        );
        assert!(!surface_supports_write_pixels(true, 4, true));
        assert!(!surface_supports_write_pixels(true, 1, false));
        assert!(surface_supports_write_pixels(true, 1, true));
        assert!(surface_supports_write_pixels(false, 4, false));
    }

    #[test]
    fn resource_transitions_and_buffer_planning() {
        let t_noop = plan_texture_state_transition(
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
        );
        assert!(!t_noop.needs_barrier);

        let t_go = plan_texture_state_transition(
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
            2,
        );
        assert!(t_go.needs_barrier);
        assert_eq!(t_go.state_before, D3D12_RESOURCE_STATE_COPY_DEST);
        assert_eq!(t_go.state_after, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE);
        assert_eq!(t_go.subresource, 2);

        // Upload heap (GENERIC_READ) never transitions
        let b_upload = plan_buffer_state_transition(
            D3D12_RESOURCE_STATE_GENERIC_READ,
            D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
        );
        assert!(!b_upload.needs_barrier);

        // Default heap transitions
        let b_default = plan_buffer_state_transition(
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_VERTEX_AND_CONSTANT_BUFFER,
        );
        assert!(b_default.needs_barrier);

        let static_buf = plan_buffer_creation(1024, GrGpuBufferType::Vertex, GrAccessPattern::Static);
        assert_eq!(static_buf.heap_type, D3D12_HEAP_TYPE_DEFAULT);
        assert_eq!(static_buf.initial_state, D3D12_RESOURCE_STATE_COPY_DEST);

        let readback_buf =
            plan_buffer_creation(512, GrGpuBufferType::XferGpuToCpu, GrAccessPattern::Dynamic);
        assert_eq!(readback_buf.heap_type, D3D12_HEAP_TYPE_READBACK);
        assert_eq!(readback_buf.initial_state, D3D12_RESOURCE_STATE_COPY_DEST);

        let upload_buf =
            plan_buffer_creation(512, GrGpuBufferType::Index, GrAccessPattern::Dynamic);
        assert_eq!(upload_buf.heap_type, D3D12_HEAP_TYPE_UPLOAD);
        assert_eq!(upload_buf.initial_state, D3D12_RESOURCE_STATE_GENERIC_READ);

        let static_read_map =
            plan_buffer_map(GrAccessPattern::Static, BufferMapType::Read, 0, 128);
        assert!(!static_read_map.allow_operation);
        let static_write_map =
            plan_buffer_map(GrAccessPattern::Static, BufferMapType::WriteDiscard, 16, 128);
        assert!(static_write_map.allow_operation && static_write_map.use_staging);

        let dyn_write_map =
            plan_buffer_map(GrAccessPattern::Dynamic, BufferMapType::WriteDiscard, 16, 128);
        assert_eq!((dyn_write_map.range_begin, dyn_write_map.range_end), (16, 16));
        let dyn_write_unmap =
            plan_buffer_unmap(GrAccessPattern::Dynamic, BufferMapType::WriteDiscard, 16, 128);
        assert_eq!((dyn_write_unmap.range_begin, dyn_write_unmap.range_end), (16, 144));

        assert!(is_valid_d3d_buffer_type(GrGpuBufferType::Vertex));
        assert!(!is_valid_d3d_buffer_type(GrGpuBufferType::Uniform));
    }

    #[test]
    fn cpu_and_gpu_descriptor_pools() {
        let id1 = next_descriptor_heap_unique_id();
        let id2 = next_descriptor_heap_unique_id();
        assert_ne!(id1, 0);
        assert_ne!(id2, 0);
        assert_ne!(id1, id2);

        let mut cpu_pool = CpuDescriptorPoolState::new(D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
        cpu_pool.add_initial_heap(10, 0x1000, 32, 2);
        let a = match cpu_pool.try_allocate() {
            CpuPoolAllocResult::Allocated(s) => s,
            _ => panic!("expected slot 0"),
        };
        assert_eq!((a.index, a.cpu_ptr, a.heap_id), (0, 0x1000, 10));
        let b = match cpu_pool.try_allocate() {
            CpuPoolAllocResult::Allocated(s) => s,
            _ => panic!("expected slot 1"),
        };
        assert_eq!((b.index, b.cpu_ptr), (1, 0x1020));
        assert_eq!(
            cpu_pool.try_allocate(),
            CpuPoolAllocResult::NeedNewHeap {
                num_descriptors: 32
            }
        );
        let c = cpu_pool
            .add_grown_heap_and_allocate(11, 0x2000, 32, 32)
            .unwrap();
        assert_eq!((c.index, c.heap_id), (0, 11));
        assert_eq!(cpu_pool.max_available_descriptors(), 64);

        // Release slot 0 of heap 10 and confirm reuse
        assert!(cpu_pool.release(0x1000, 10));
        assert!(!cpu_pool.release(0x1000, 10)); // double free rejected
        let reused = match cpu_pool.try_allocate() {
            CpuPoolAllocResult::Allocated(s) => s,
            _ => panic!("expected reused slot"),
        };
        assert_eq!((reused.index, reused.heap_id), (0, 10));

        // GPU table pool
        let mut gpu_pool = GpuDescriptorTablePoolState::new(D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER);
        gpu_pool.push_heap(100, 256);
        assert_eq!(
            gpu_pool.try_allocate(10),
            GpuTableAllocResult::Allocated {
                heap_id: 100,
                start_index: 0,
                was_unused: true
            }
        );
        assert_eq!(
            gpu_pool.try_allocate(250),
            GpuTableAllocResult::NeedNewHeap {
                descriptor_count: 512
            }
        );
        gpu_pool.push_heap(101, 512);
        // Old 256-sized heap is purged on recycle because current size is 512
        assert!(!gpu_pool.recycle(100, 256));
        assert!(gpu_pool.recycle(102, 512));
        // Growth caps at 2048
        assert_eq!(gpu_table_pool_grow_count(1024), 2048);
        assert_eq!(gpu_table_pool_grow_count(2048), 2048);
    }

    #[test]
    fn root_signature_layout_and_compatibility() {
        // CBV only
        let l0 = build_root_signature_layout(0, 0);
        assert_eq!(l0.parameters.len(), 1);
        assert!(l0.shader_view_ranges.is_empty());
        assert!(l0.sampler_ranges.is_empty());

        // 2 texture samplers + 3 UAVs
        let l1 = build_root_signature_layout(2, 3);
        assert_eq!(l1.parameters.len(), 3);
        assert_eq!(l1.parameters[0].parameter_type, D3D12_ROOT_PARAMETER_TYPE_CBV);
        assert_eq!(
            l1.parameters[1].parameter_type,
            D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE
        );
        assert_eq!(l1.parameters[1].num_descriptor_ranges, 3); // 2 SRVs + 1 UAV range
        assert_eq!(l1.parameters[2].num_descriptor_ranges, 2); // 2 samplers

        assert_eq!(l1.sampler_ranges[0].base_shader_register, 0);
        assert_eq!(l1.shader_view_ranges[0].base_shader_register, 1);
        assert_eq!(l1.sampler_ranges[1].base_shader_register, 2);
        assert_eq!(l1.shader_view_ranges[1].base_shader_register, 3);
        assert_eq!(l1.shader_view_ranges[2].range_type, D3D12_DESCRIPTOR_RANGE_TYPE_UAV);
        assert_eq!(l1.shader_view_ranges[2].num_descriptors, 3);
        assert_eq!(l1.shader_view_ranges[2].base_shader_register, 4);

        // UAVs only (no texture samplers): 2 parameters (CBV + ShaderView table)
        let l2 = build_root_signature_layout(0, 1);
        assert_eq!(l2.parameters.len(), 2);
        assert_eq!(l2.shader_view_ranges.len(), 1);
        assert_eq!(l2.shader_view_ranges[0].base_shader_register, 0);

        assert!(root_signature_is_compatible(2, 3, 2, 3));
        assert!(!root_signature_is_compatible(2, 3, 2, 2));
    }

    #[test]
    fn types_priv_minimal_and_utf16_labels() {
        let spec = D3dTextureResourceSpec {
            format: DXGI_FORMAT_R8G8B8A8_UNORM,
            sample_quality_pattern: 0,
        };
        let surf = texture_resource_spec_to_surface_info(spec, 4, 3, false);
        assert_eq!(surf.format, DXGI_FORMAT_R8G8B8A8_UNORM);
        assert_eq!(surf.sample_count, 4);
        assert_eq!(surf.level_count, 3);
        assert!(!surf.is_protected);

        let tracker = D3dResourceStateTracker::new(D3D12_RESOURCE_STATE_COMMON);
        assert_eq!(tracker.get(), D3D12_RESOURCE_STATE_COMMON);
        tracker.set(D3D12_RESOURCE_STATE_RENDER_TARGET);
        assert_eq!(tracker.get(), D3D12_RESOURCE_STATE_RENDER_TARGET);

        let meta_a = D3dTextureResourceInfoMeta {
            resource_ptr: 0x1234,
            resource_state: D3D12_RESOURCE_STATE_COMMON,
            format: DXGI_FORMAT_R8G8B8A8_UNORM,
            sample_count: 1,
            level_count: 4,
            sample_quality_pattern: DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN,
            is_protected: false,
        };
        let snapped = meta_a.snap_with_state(tracker.get());
        assert_eq!(snapped.resource_state, D3D12_RESOURCE_STATE_RENDER_TARGET);
        assert!(meta_a.equals_backend_surface(snapped, true));
        assert!(!meta_a.equals_backend_surface(snapped, false));
        assert!(meta_a.is_mipmapped());
        assert_eq!(meta_a.clamped_rt_sample_count(), 1);

        assert!(utf8_bytes_to_utf16(b"").is_empty());
        assert_eq!(
            utf8_bytes_to_utf16("Aé😀".as_bytes()),
            "Aé😀".encode_utf16().collect::<Vec<u16>>()
        );
        assert_eq!(
            format_skia_d3d_label_utf16(b"Buf"),
            "_Skia_Buf".encode_utf16().collect::<Vec<u16>>()
        );
        assert!(format_skia_d3d_label_utf16(b"").is_empty());

        assert_eq!(compute_texture_rt_memory_samples(1), 1);
        assert_eq!(compute_texture_rt_memory_samples(4), 5);
        assert_eq!(plan_wrapped_texture_mipmap_status(1), GrMipmapStatus::NotAllocated);
        assert_eq!(plan_wrapped_texture_mipmap_status(5), GrMipmapStatus::Valid);
        assert_eq!(
            plan_wrapped_texture_render_target(5, 4).mipmap_status,
            GrMipmapStatus::Dirty
        );
        assert_eq!(
            plan_new_texture_render_target(4, GrMipmapStatus::NotAllocated).initial_state,
            D3D12_RESOURCE_STATE_RESOLVE_DEST
        );
        assert_eq!(
            plan_new_texture_render_target(1, GrMipmapStatus::NotAllocated).initial_state,
            D3D12_RESOURCE_STATE_RENDER_TARGET
        );
    }

    #[test]
    fn all_15_dxgi_formats_and_23_color_type_mappings() {
        let full_support = D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE
            | D3D12_FORMAT_SUPPORT1_RENDER_TARGET
            | D3D12_FORMAT_SUPPORT1_BLENDABLE
            | D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RENDERTARGET
            | D3D12_FORMAT_SUPPORT1_MULTISAMPLE_RESOLVE
            | D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW;
        let support1 = [full_support; NUM_DXGI_FORMATS];
        let masks = [0b11111u8; NUM_DXGI_FORMATS]; // 1, 2, 4, 8, 16
        let caps = D3dCapsState::new(&D3dCapsDeviceInput::default(), &support1, &masks, false);

        // Fallback stencil format when D24S8 is unsupported
        assert_eq!(caps.preferred_stencil_format, DXGI_FORMAT_D32_FLOAT_S8X24_UINT);

        // Every preferred color type maps to its expected DXGI format and is compatible
        for &(ct, expected_fmt) in &COLOR_TYPE_PREFERRED_FORMATS {
            assert_eq!(caps.get_format_from_color_type(ct), expected_fmt);
            assert!(caps.are_color_type_and_format_compatible(ct, expected_fmt));
            assert!(caps.get_read_swizzle(expected_fmt, ct).is_some());
            assert!(caps.get_write_swizzle(expected_fmt, ct).is_some());
        }

        // Max sample count is 16 for every renderable format
        for &fmt in &DXGI_FORMATS {
            assert_eq!(caps.max_render_target_sample_count(fmt), 16);
            assert_eq!(caps.get_render_target_sample_count(12, fmt), 16);
            assert_eq!(caps.get_render_target_sample_count(32, fmt), 0);
            assert_eq!(compute_format_key(fmt), fmt as u64);
        }

        // Non-texturable format clears color_type_infos and cannot be renderable
        let render_only = D3D12_FORMAT_SUPPORT1_RENDER_TARGET | D3D12_FORMAT_SUPPORT1_BLENDABLE;
        assert_eq!(init_format_flags(render_only), 0);
    }

    #[test]
    fn cpu_descriptor_free_list_multi_word_and_bounds() {
        let mut fl = CpuDescriptorHeapFreeList::new(77, 0x10000, 16, 130);
        assert_eq!(fl.free_count(), 130);
        assert!(fl.can_allocate());
        assert!(fl.owns_handle(77));
        assert!(!fl.owns_handle(78));

        // Allocate across 3 u64 words (0..130)
        for expected_idx in 0..130u32 {
            let slot = fl.allocate().expect("slot should be available");
            assert_eq!(slot.index, expected_idx);
            assert_eq!(slot.cpu_ptr, 0x10000 + (expected_idx as usize) * 16);
            assert_eq!(slot.heap_id, 77);
        }
        assert!(!fl.can_allocate());
        assert!(fl.allocate().is_none());

        // Free slot in word 1 (index 65) and word 2 (index 129)
        assert!(fl.free_handle(0x10000 + 65 * 16, 77));
        assert!(fl.free_handle(0x10000 + 129 * 16, 77));
        assert_eq!(fl.free_count(), 2);
        // Unaligned / out-of-range / wrong heap frees rejected
        assert!(!fl.free_handle(0x10000 + 3, 77));
        assert!(!fl.free_handle(0x10000 + 130 * 16, 77));
        assert!(!fl.free_handle(0x10000 + 65 * 16, 78));

        // Re-allocating picks lowest free slot first (65, then 129)
        assert_eq!(fl.allocate().unwrap().index, 65);
        assert_eq!(fl.allocate().unwrap().index, 129);
        assert!(fl.allocate().is_none());
    }

    #[test]
    fn descriptor_view_builders_and_gpu_pool_prep_for_submit() {
        let cbv = build_cbv_desc(0x8000_0000, 256, 512);
        assert_eq!(cbv.buffer_location, 0x8000_0100);
        assert_eq!(cbv.size_in_bytes, 512);

        let srv = build_srv_texture2d_desc(DXGI_FORMAT_R8G8B8A8_UNORM, 1, 4);
        assert_eq!(srv.view_dimension, D3D12_SRV_DIMENSION_TEXTURE2D);
        assert_eq!(srv.shader_4_component_mapping, D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING);
        assert_eq!((srv.most_detailed_mip, srv.mip_levels), (1, 4));

        let uav_buf = build_uav_desc_plan(D3D12_RESOURCE_DIMENSION_BUFFER, DXGI_FORMAT_UNKNOWN, 0);
        assert!(uav_buf.use_null_desc);
        let uav_tex =
            build_uav_desc_plan(D3D12_RESOURCE_DIMENSION_TEXTURE2D, DXGI_FORMAT_R8G8B8A8_UNORM, 2);
        assert!(!uav_tex.use_null_desc);
        assert_eq!(uav_tex.view_dimension, D3D12_UAV_DIMENSION_TEXTURE2D);
        assert_eq!(uav_tex.mip_slice, 2);

        let samp = build_sampler_desc(0x15, 16.0, 4, 1, 2);
        assert_eq!(samp.address_w, D3D12_TEXTURE_ADDRESS_MODE_CLAMP);
        assert_eq!(samp.comparison_func, D3D12_COMPARISON_FUNC_ALWAYS);
        assert_eq!(samp.border_color, [0.0; 4]);
        assert_eq!((samp.min_lod, samp.max_lod, samp.max_anisotropy), (0.0, 16.0, 4));

        // prep_for_submit keeps unused heap, pops used heap and requests new one if empty
        let mut gpu_pool = GpuDescriptorTablePoolState::new(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
        gpu_pool.push_heap(1, 256);
        assert_eq!(gpu_pool.prep_for_submit(), None); // unused -> kept
        assert_eq!(
            gpu_pool.try_allocate(8),
            GpuTableAllocResult::Allocated {
                heap_id: 1,
                start_index: 0,
                was_unused: true
            }
        );
        assert_eq!(gpu_pool.prep_for_submit(), Some(256)); // used -> popped, needs replacement
    }

    #[test]
    fn stencil_msaa_and_texture_init_validation() {
        assert!(!validate_texture_resource_init(0, 64, 1, false));
        assert!(!validate_texture_resource_init(64, 0, 1, false));
        assert!(!validate_texture_resource_init(64, 64, 0, false));
        assert!(!validate_texture_resource_init(64, 64, 1, true));
        assert!(validate_texture_resource_init(64, 64, 1, false));

        let stencil = plan_stencil_attachment(512, 256, 4, DXGI_FORMAT_D24_UNORM_S8_UINT);
        assert_eq!(stencil.dimension, D3D12_RESOURCE_DIMENSION_TEXTURE2D);
        assert_eq!((stencil.width, stencil.height, stencil.sample_count), (512, 256, 4));
        assert_eq!(stencil.flags, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL);
        assert_eq!(stencil.initial_state, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        assert_eq!(stencil.sample_quality, DXGI_STANDARD_MULTISAMPLE_QUALITY_PATTERN);

        let msaa = plan_msaa_texture(128, 128, 8, DXGI_FORMAT_R8G8B8A8_UNORM, [1.0, 0.5, 0.25, 1.0]);
        assert_eq!(msaa.flags, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET);
        assert_eq!(msaa.initial_state, D3D12_RESOURCE_STATE_RENDER_TARGET);
        assert_eq!(msaa.clear_color, [1.0, 0.5, 0.25, 1.0]);

        let present = plan_prepare_for_present(D3D12_RESOURCE_STATE_RENDER_TARGET);
        assert!(present.needs_barrier);
        assert_eq!(present.state_after, D3D12_RESOURCE_STATE_PRESENT);
        assert_eq!(d3d12ma_default_allocator_flags(), D3D12MA_ALLOCATOR_FLAG_SINGLETHREADED);
        assert_eq!(d3d12ma_default_allocation_flags(), 0);
    }
}
